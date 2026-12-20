//! Autosave and restore: the work in progress is kept in one versioned JSON file,
//! `%APPDATA%\Ariadne\session.json` (next to the agent token), and loaded at start-up.
//!
//! Saved: class and ascendancy, allocated nodes (by GGG node id, so a tree update does not
//! break the file), attribute choices, weapon-set allocations, hidden nodes, hide rules, tag
//! filter, show-hidden and search-fade, the node-suggestions setting, and the camera.
//! Not saved on purpose: "Allow agent control" (security) and the search text.
//!
//! Cost model: nothing here runs per frame except [`Autosave::tick`], which compares a few
//! numbers. The file is serialised and written once, [`DEBOUNCE`] after the last change.
//! Two app instances at once: the last writer wins (no locking).
//!
//! The web build has no file system; autosave is compiled out there (the I/O half is native only).

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::time::Duration;

use planner_core::{AllocMode, Allocation, Attribute, PointBudget};
use serde::{Deserialize, Serialize};
use tree_data::{NodeIdx, NodeKind, PassiveTree};
use web_time::Instant;

use crate::PlannerApp;
use crate::presets::Preset;

/// File format version. A file with any other value is set aside as `session.bad.json`.
pub const VERSION: u32 = 1;
/// Quiet time after the last change before the file is written.
pub const DEBOUNCE: Duration = Duration::from_secs(1);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Session {
    pub version: u32,
    /// Class name (stable across tree updates, unlike the class index).
    pub class: String,
    /// Ascendancy id such as "Monk3".
    pub ascendancy: Option<String>,
    /// Globally allocated nodes, by GGG node id (class and ascendancy starts excluded).
    pub nodes: Vec<u32>,
    /// Nodes held only by weapon set 1, 2, 3 (by GGG node id).
    #[serde(default)]
    pub weapon_sets: Vec<Vec<u32>>,
    /// Choices on "+5 to any Attribute" nodes: (node id, "Strength" | "Dexterity" | "Intelligence").
    #[serde(default)]
    pub attributes: Vec<(u32, String)>,
    /// Attribute given to newly allocated attribute nodes.
    #[serde(default)]
    pub default_attribute: Option<String>,
    /// Hide rules, manually hidden nodes and tag filter, in the same shape as a filter preset.
    #[serde(default)]
    pub filters: Preset,
    #[serde(default)]
    pub show_hidden: bool,
    #[serde(default = "yes")]
    pub fade_search: bool,
    #[serde(default)]
    pub node_suggestions: bool,
    pub camera: Option<Camera>,
}

fn yes() -> bool {
    true
}

fn attr_name(a: Attribute) -> &'static str {
    match a {
        Attribute::Strength => "Strength",
        Attribute::Dexterity => "Dexterity",
        Attribute::Intelligence => "Intelligence",
    }
}

fn attr_from(s: &str) -> Option<Attribute> {
    match s {
        "Strength" => Some(Attribute::Strength),
        "Dexterity" => Some(Attribute::Dexterity),
        "Intelligence" => Some(Attribute::Intelligence),
        _ => None,
    }
}

impl Session {
    pub fn capture(app: &PlannerApp) -> Self {
        let (tree, alloc) = (&app.tree, &app.alloc);
        let id = |n: NodeIdx| tree.node(n).id;
        let roots = |n: NodeIdx| {
            n == alloc.start()
                || matches!(
                    tree.node(n).kind(),
                    NodeKind::ClassStart | NodeKind::AscendancyStart
                )
        };
        let mut nodes = Vec::new();
        let mut weapon_sets: Vec<Vec<u32>> = vec![Vec::new(); 3];
        for n in alloc.iter().filter(|&n| !roots(n)) {
            if alloc.is_global(n) {
                nodes.push(id(n));
            } else {
                for k in alloc.weapon_sets_of(n) {
                    weapon_sets[k as usize - 1].push(id(n));
                }
            }
        }
        if weapon_sets.iter().all(Vec::is_empty) {
            weapon_sets.clear();
        }
        let (cx, cy) = (app.view.center().x, app.view.center().y);
        Self {
            version: VERSION,
            class: tree
                .classes
                .get(app.class as usize)
                .map_or_else(String::new, |c| c.name.clone()),
            ascendancy: alloc.ascendancy().map(str::to_owned),
            nodes,
            weapon_sets,
            attributes: alloc
                .attributes()
                .map(|(n, a)| (id(n), attr_name(a).to_owned()))
                .collect(),
            default_attribute: Some(attr_name(alloc.default_attribute()).to_owned()),
            filters: app.focus.to_preset(tree, ""),
            show_hidden: app.focus.look.show_hidden,
            fade_search: app.focus.fade_search(),
            node_suggestions: app.settings.node_suggestions,
            camera: Some(Camera {
                x: cx,
                y: cy,
                zoom: app.view.zoom(),
            }),
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Parse a saved file; a wrong version is an error, like bad JSON.
    pub fn from_json(text: &str) -> Result<Self, String> {
        let s: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if s.version != VERSION {
            return Err(format!(
                "session version {} (this app reads {VERSION})",
                s.version
            ));
        }
        Ok(s)
    }
}

/// Place `wanted` in the allocation's current mode. A node is added only when it touches
/// what is already allocated, so the result is exactly the saved set, never a different
/// shortest path. Returns how many nodes could not be placed.
fn place(tree: &PassiveTree, alloc: &mut Allocation, wanted: &[NodeIdx]) -> usize {
    let mut pending: Vec<NodeIdx> = wanted
        .iter()
        .copied()
        .filter(|&n| !alloc.is_active(n))
        .collect();
    loop {
        let before = pending.len();
        pending.retain(|&n| {
            let touches = tree.neighbors(n).iter().any(|&m| alloc.is_active(m));
            !(touches && alloc.try_allocate(tree, n).is_ok())
        });
        if pending.is_empty() || pending.len() == before {
            return pending.len();
        }
    }
}

impl PlannerApp {
    /// Apply a saved session. Unknown or unreachable node ids are skipped; the number
    /// skipped is returned as a short status message (empty when everything fit).
    pub fn restore(&mut self, s: &Session) -> String {
        let mut skipped = 0usize;
        let tree = &self.tree;
        let class = self
            .classes
            .iter()
            .map(|(c, _)| *c)
            .find(|&c| tree.classes.get(c as usize).is_some_and(|d| d.name == s.class));
        if let Some(class) = class
            && let Some(mut alloc) = Allocation::for_class(tree, class)
        {
            let budget = *alloc.budget();
            // Whatever was saved fits again, even if the budget rules changed.
            alloc.set_budget(PointBudget {
                passive: 10_000,
                ascendancy: 10_000,
                weapon_set: 10_000,
                weapon_sets: 3,
            });
            if let Some(a) = &s.ascendancy
                && !alloc.set_ascendancy(tree, Some(a))
            {
                skipped += 1;
            }
            let idx = |ids: &[u32], skipped: &mut usize| -> Vec<NodeIdx> {
                ids.iter()
                    .filter_map(|&id| {
                        let n = tree.idx_of(id);
                        *skipped += usize::from(n.is_none());
                        n
                    })
                    .collect()
            };
            skipped += place(tree, &mut alloc, &idx(&s.nodes, &mut skipped));
            for (k, ids) in s.weapon_sets.iter().take(3).enumerate() {
                if alloc.set_mode(AllocMode::WeaponSet(k as u8 + 1)) {
                    skipped += place(tree, &mut alloc, &idx(ids, &mut skipped));
                }
            }
            alloc.set_mode(AllocMode::Global);
            for (id, name) in &s.attributes {
                match (tree.idx_of(*id), attr_from(name)) {
                    (Some(n), Some(a)) => {
                        alloc.set_attribute(tree, n, a);
                    }
                    _ => skipped += 1,
                }
            }
            if let Some(a) = s.default_attribute.as_deref().and_then(attr_from) {
                alloc.set_default_attribute(a);
            }
            alloc.set_budget(budget);
            self.class = class;
            self.alloc = alloc;
            self.alloc_version += 1;
        } else {
            skipped += 1;
        }
        skipped += self.focus.import(&self.tree, &self.search_index, &s.filters);
        self.focus.look.show_hidden = s.show_hidden;
        self.focus.set_fade_search(s.fade_search);
        self.settings.node_suggestions = s.node_suggestions;
        if let Some(c) = &s.camera
            && c.x.is_finite()
            && c.y.is_finite()
            && c.zoom.is_finite()
            && c.zoom > 0.0
        {
            self.view.set_camera(c.x, c.y, c.zoom);
        }
        if skipped == 0 {
            String::new()
        } else {
            format!("Restored your last session; {skipped} saved item(s) no longer exist and were skipped.")
        }
    }
}

/// Debounced autosave state. Cheap to poll every frame.
pub struct Autosave {
    /// Time of the last change not yet written.
    dirty_at: Option<Instant>,
    /// Last camera / settings / filter revision seen, to notice changes made outside `apply`.
    camera: (f32, f32, f32),
    suggestions: bool,
    focus_rev: u64,
    /// False for benchmarks and tests: nothing is read or written.
    pub enabled: bool,
}

impl Default for Autosave {
    fn default() -> Self {
        Self {
            dirty_at: None,
            camera: (f32::NAN, 0.0, 0.0),
            suggestions: false,
            focus_rev: 0,
            enabled: false,
        }
    }
}

impl Autosave {
    /// Something worth saving changed.
    pub fn mark(&mut self) {
        if self.enabled {
            self.dirty_at = Some(Instant::now());
        }
    }

    #[cfg(test)]
    pub fn is_dirty(&self) -> bool {
        self.dirty_at.is_some()
    }

    /// Where a debounced save is due, if any: the time left until it is.
    fn due_in(&self, now: Instant) -> Option<Duration> {
        let t = self.dirty_at?;
        Some(DEBOUNCE.saturating_sub(now.duration_since(t)))
    }
}

impl PlannerApp {
    /// Per frame: notice changes made outside `apply` (camera drags, the Settings checkbox,
    /// the Filters panel), then write the file once the debounce has passed. When nothing
    /// changed this is a handful of comparisons and no I/O.
    pub fn autosave_tick(&mut self, ctx: &egui::Context) {
        let a = &mut self.autosave;
        if !a.enabled {
            return;
        }
        let cam = (
            self.view.center().x,
            self.view.center().y,
            self.view.zoom(),
        );
        if cam != a.camera {
            // The very first frame only records the starting camera.
            let first = a.camera.0.is_nan();
            a.camera = cam;
            if !first {
                a.mark();
            }
        }
        if self.settings.node_suggestions != a.suggestions {
            a.suggestions = self.settings.node_suggestions;
            a.mark();
        }
        if self.focus.rev != a.focus_rev {
            a.focus_rev = self.focus.rev;
            a.mark();
        }
        match a.due_in(Instant::now()) {
            None => {}
            Some(left) if left.is_zero() => self.save_session(),
            Some(left) => ctx.request_repaint_after(left),
        }
    }

    /// Write the session now if there are unsaved changes (also called on exit).
    pub fn flush_session(&mut self) {
        if self.autosave.enabled && self.autosave.dirty_at.is_some() {
            self.save_session();
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_session(&mut self) {
        self.autosave.dirty_at = None;
        if let Some(path) = files::path() {
            let json = Session::capture(self).to_json();
            if let Err(e) = files::write_atomic(&path, &json) {
                eprintln!("session: could not save {}: {e}", path.display());
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn save_session(&mut self) {
        self.autosave.dirty_at = None;
    }

    /// Load the saved session, if any. Never fails: a bad file is set aside and the app
    /// starts fresh. Turns autosave on.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_session(&mut self) {
        self.autosave.enabled = true;
        let Some(path) = files::path() else { return };
        match files::load(&path) {
            Ok(None) => {}
            Ok(Some(s)) => self.status = self.restore(&s),
            Err(e) => {
                eprintln!("session: {}: {e}", path.display());
                self.status =
                    "Your saved session could not be read; starting fresh (kept as session.bad.json)."
                        .into();
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub mod files {
    use std::path::{Path, PathBuf};

    use super::Session;

    /// `%APPDATA%\Ariadne\session.json`, the folder of the agent token. The environment
    /// variable `ARIADNE_SESSION_FILE` overrides it (tests, the smoke script).
    pub fn path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("ARIADNE_SESSION_FILE") {
            return Some(PathBuf::from(p));
        }
        Some(dirs::config_dir()?.join("Ariadne").join("session.json"))
    }

    /// Temp file, then rename: a crash mid-write never leaves a half-written session.
    pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    }

    /// `Ok(None)`: no file. `Err`: the file was unreadable, unparsable or of another version
    /// and has been renamed to `session.bad.json` next to it.
    pub fn load(path: &Path) -> Result<Option<Session>, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        };
        match Session::from_json(&text) {
            Ok(s) => Ok(Some(s)),
            Err(e) => {
                let _ = std::fs::rename(path, path.with_file_name("session.bad.json"));
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::command::tests::app;

    fn neighbour(app: &PlannerApp) -> NodeIdx {
        app.alloc
            .iter()
            .flat_map(|n| app.tree.neighbors(n).iter().copied())
            .find(|&m| !app.alloc.is_allocated(m) && app.alloc.path_to(&app.tree, m).is_some())
            .expect("a reachable neighbour")
    }

    #[test]
    fn session_round_trips_through_json() {
        let mut a = app();
        for _ in 0..4 {
            let n = neighbour(&a);
            a.apply(Command::Allocate(n)).unwrap();
        }
        // Attribute choice, if the tree has an attribute node.
        let attr = (0..a.tree.nodes.len() as NodeIdx).find(|&m| {
            a.tree.node(m).flags.attribute
                && !a.alloc.is_allocated(m)
                && a.alloc.path_to(&a.tree, m).is_some()
        });
        if let Some(m) = attr {
            a.apply(Command::Allocate(m)).unwrap();
            a.apply(Command::SetAttribute(m, Attribute::Intelligence))
                .unwrap();
        }
        let hid = neighbour(&a);
        a.apply(Command::SetHidden {
            node: hid,
            group: false,
            hidden: true,
        })
        .unwrap();
        a.apply(Command::SetTags {
            mask: 0b101,
            hide: true,
        })
        .unwrap();
        a.apply(Command::SetShowHidden(true)).unwrap();
        a.apply(Command::SetFadeSearch(false)).unwrap();
        a.settings.node_suggestions = true;
        a.view.set_camera(123.0, -45.0, 0.5);
        // A weapon-set node, placed through the same layer API the importer uses.
        a.alloc.set_budget(PointBudget {
            passive: 100,
            ascendancy: 10,
            weapon_set: 10,
            weapon_sets: 2,
        });
        a.alloc.set_mode(AllocMode::WeaponSet(1));
        let ws = neighbour(&a);
        a.alloc.try_allocate(&a.tree, ws).unwrap();
        a.alloc.set_mode(AllocMode::Global);

        let json = Session::capture(&a).to_json();
        let back = Session::from_json(&json).unwrap();
        assert_eq!(back, Session::capture(&a));

        let mut b = app();
        let msg = b.restore(&back);
        assert_eq!(msg, "");
        let ids = |x: &PlannerApp| {
            let mut v: Vec<u32> = x.alloc.iter().map(|n| x.tree.node(n).id).collect();
            v.sort_unstable();
            v
        };
        assert_eq!(ids(&a), ids(&b));
        assert_eq!(
            b.alloc.weapon_sets_of(ws).collect::<Vec<_>>(),
            a.alloc.weapon_sets_of(ws).collect::<Vec<_>>()
        );
        assert!(b.focus.is_manually_hidden(hid));
        assert_eq!(b.focus.tags(), (0b101, true));
        assert!(b.focus.look.show_hidden && !b.focus.fade_search());
        assert!(b.settings.node_suggestions);
        assert_eq!((b.view.center().x, b.view.zoom()), (123.0, 0.5));
        if let Some(m) = attr {
            assert_eq!(b.alloc.attribute(m), Some(Attribute::Intelligence));
        }
        assert_eq!(Session::capture(&b), back);
    }

    #[test]
    fn unknown_nodes_are_skipped_not_fatal() {
        let mut a = app();
        let n = neighbour(&a);
        a.apply(Command::Allocate(n)).unwrap();
        let mut s = Session::capture(&a);
        s.nodes.push(u32::MAX - 1);
        s.filters.hidden.push(u32::MAX - 2);
        let mut b = app();
        let msg = b.restore(&s);
        assert!(msg.contains("2 saved item"), "{msg}");
        assert!(b.alloc.is_allocated(n));
    }

    #[test]
    fn restore_survives_a_changed_tree() {
        use tree_data::synthetic::{self, SyntheticParams};
        let build = |rings| {
            let p = SyntheticParams { rings, ..Default::default() };
            let tree = PassiveTree::build(synthetic::generate(&p));
            PlannerApp::new(tree, crate::art::Art::empty(), "t".into(), 0.0)
        };
        let mut old = build(SyntheticParams::default().rings);
        let far = (0..old.tree.nodes.len() as NodeIdx)
            .filter_map(|m| Some((m, old.alloc.path_to(&old.tree, m)?.len())))
            .max_by_key(|&(_, l)| l)
            .unwrap()
            .0;
        old.apply(Command::Allocate(far)).unwrap();
        let saved = Session::capture(&old);

        // "A newer tree": smaller, so some saved ids no longer exist.
        let mut new = build(SyntheticParams::default().rings.saturating_sub(2).max(1));
        let missing = saved.nodes.iter().filter(|&&id| new.tree.idx_of(id).is_none()).count();
        let msg = new.restore(&saved);
        assert_eq!(msg.is_empty(), missing == 0, "{msg}");
        // Everything restored comes from the file; everything known and reachable is kept.
        for n in new.alloc.iter() {
            let id = new.tree.node(n).id;
            assert!(saved.nodes.contains(&id) || n == new.alloc.start());
        }
        assert!(!new.alloc.is_empty());
    }

    #[test]
    fn bad_or_old_files_fall_back_to_a_fresh_start() {
        let dir = std::env::temp_dir().join(format!("ariadne-session-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("session.json");
        // No file: fresh start, no error.
        assert!(files::load(&path).unwrap().is_none());

        let good = Session::capture(&app());
        for bad in [
            "not json at all".to_owned(),
            "{}".to_owned(),
            good.to_json().replace("\"version\": 1", "\"version\": 999"),
        ] {
            files::write_atomic(&path, &bad).unwrap();
            assert!(files::load(&path).is_err(), "{bad}");
            assert!(!path.exists(), "the bad file is moved away");
            assert_eq!(std::fs::read_to_string(dir.join("session.bad.json")).unwrap(), bad);
        }
        // A good file loads, and writing leaves no temp file behind.
        files::write_atomic(&path, &good.to_json()).unwrap();
        assert_eq!(files::load(&path).unwrap(), Some(good));
        assert!(!dir.join("session.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autosave_is_debounced_and_idle_frames_do_nothing() {
        let mut a = Autosave {
            enabled: true,
            ..Default::default()
        };
        assert!(a.due_in(Instant::now()).is_none(), "nothing changed: nothing due");
        a.mark();
        let left = a.due_in(Instant::now()).unwrap();
        assert!(left > Duration::from_millis(500) && left <= DEBOUNCE);
        assert!(a.due_in(Instant::now() + DEBOUNCE).unwrap().is_zero());
        // Disabled (benchmark, tests): never dirty.
        let mut off = Autosave::default();
        off.mark();
        assert!(!off.is_dirty());
    }
}
