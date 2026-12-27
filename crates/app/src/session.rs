//! Autosave and restore: the work in progress is kept in one versioned JSON file,
//! `%APPDATA%\Ariadne\session.json` (next to the agent token), and loaded at start-up.
//!
//! Saved: the build (class, ascendancy, nodes by GGG node id so a tree update does not break
//! the file, attribute choices, weapon sets), the levelling order with its markers and
//! follow-along progress, the Compare target, the build "Undo reset" brings back, hidden nodes,
//! hide rules, tag filter, show-hidden and search-fade, which panels are open and their order, the Share name
//! and format, the imported character (gear and skills), the sell list, and the camera. Window and panel sizes are kept by eframe in
//! `session.window.ron`.
//! Not saved on purpose: "Allow agent control" (security), the search text, and text typed
//! into import boxes.
//!
//! Cost model: per frame only [`PlannerApp::autosave_tick`], which compares a few numbers. The
//! state is serialised once, [`DEBOUNCE`] after the last change and at most [`MAX_WAIT`] after
//! the first, and written on a background thread, so the disk never stalls a frame.
//!
//! Nothing is lost silently:
//! - the file is synced to disk and swapped in whole, so a crash never leaves half a file;
//! - `session.backup.json` is the session as of the last good start, used if the file is damaged;
//! - two windows at once: the build the other one saved is moved to `session.other.json` before
//!   it is overwritten, and Settings offers to switch to it;
//! - a session that does not fully fit the loaded tree is copied to `session.skipped.json`, and
//!   never overwritten when the real tree data is missing.
//!
//! The web build has no file system; autosave is compiled out there (the I/O half is native only).

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::time::Duration;

use build_codec::build_file::WeaponSetScheme;
use planner_core::{AllocMode, Allocation, Attribute, PointBudget};
use serde::{Deserialize, Serialize};
use tree_data::{NodeIdx, NodeKind, PassiveTree};
use web_time::Instant;

use crate::PlannerApp;
use crate::levelling::SavedLevelling;
use crate::presets::Preset;

/// File format version. A file with any other value is set aside as `session.bad.json`.
pub const VERSION: u32 = 1;
/// Quiet time after the last change before the file is written.
pub const DEBOUNCE: Duration = Duration::from_secs(1);
/// Longest a change waits while more changes keep coming (panning, dragging).
pub const MAX_WAIT: Duration = Duration::from_secs(3);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

/// One build, by names and GGG node ids.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SavedBuild {
    /// Class name (stable across tree updates, unlike the class index).
    pub class: String,
    /// Ascendancy id such as "Monk3".
    pub ascendancy: Option<String>,
    /// Globally allocated nodes (class and ascendancy starts excluded).
    pub nodes: Vec<u32>,
    /// Nodes held only by weapon set 1, 2, 3.
    #[serde(default)]
    pub weapon_sets: Vec<Vec<u32>>,
    /// Choices on "+5 to any Attribute" nodes: (node id, "Strength" | "Dexterity" | "Intelligence").
    #[serde(default)]
    pub attributes: Vec<(u32, String)>,
    /// Attribute given to newly allocated attribute nodes.
    #[serde(default)]
    pub default_attribute: Option<String>,
}

/// The Compare panel.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SavedCompare {
    pub open: bool,
    pub target: Option<SavedBuild>,
    pub target_name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Session {
    pub version: u32,
    #[serde(flatten)]
    pub build: SavedBuild,
    #[serde(default)]
    pub levelling: SavedLevelling,
    #[serde(default)]
    pub compare: SavedCompare,
    /// The build "Undo reset" brings back.
    #[serde(default)]
    pub reset_undo: Option<SavedBuild>,
    /// Hide rules, manually hidden nodes and tag filter, in the same shape as a filter preset.
    #[serde(default)]
    pub filters: Preset,
    #[serde(default)]
    pub show_hidden: bool,
    #[serde(default = "yes")]
    pub fade_search: bool,
    #[serde(default)]
    pub node_suggestions: bool,
    #[serde(default)]
    pub stats_open: bool,
    #[serde(default)]
    pub suggestions_on_top: bool,
    /// "Allow agent control" unticked in Settings.
    #[serde(default)]
    pub agent_off: bool,
    #[serde(default)]
    pub filters_open: bool,
    /// Build name in the Share window.
    #[serde(default)]
    pub share_name: Option<String>,
    /// `.build` export numbers weapon sets 0-2 (GGG docs) instead of 1-3.
    #[serde(default)]
    pub zero_based_weapon_sets: bool,
    pub camera: Option<Camera>,
    /// The imported character shown in the Gear and Skills tabs.
    #[serde(default)]
    pub character: Option<build_codec::character::Character>,
    /// The Sell tab.
    #[serde(default)]
    pub sell: Vec<crate::sell::SellItem>,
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

impl SavedBuild {
    pub fn capture(tree: &PassiveTree, class: u32, alloc: &Allocation) -> Self {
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
        Self {
            class: tree
                .classes
                .get(class as usize)
                .map_or_else(String::new, |c| c.name.clone()),
            ascendancy: alloc.ascendancy().map(str::to_owned),
            nodes,
            weapon_sets,
            attributes: alloc
                .attributes()
                .map(|(n, a)| (id(n), attr_name(a).to_owned()))
                .collect(),
            default_attribute: Some(attr_name(alloc.default_attribute()).to_owned()),
        }
    }

    /// Rebuild the allocation: class index, allocation, and how many saved items did not fit.
    /// `None` if the class is not one of `classes` (index, name).
    fn rebuild(
        &self,
        tree: &PassiveTree,
        classes: &[(u32, String)],
    ) -> Option<(u32, Allocation, usize)> {
        let class = classes.iter().map(|(c, _)| *c).find(|&c| {
            tree.classes
                .get(c as usize)
                .is_some_and(|d| d.name == self.class)
        })?;
        let mut alloc = Allocation::for_class(tree, class)?;
        let mut skipped = 0usize;
        let budget = *alloc.budget();
        // Whatever was saved fits again, even if the budget rules changed.
        alloc.set_budget(PointBudget {
            passive: 10_000,
            ascendancy: 10_000,
            weapon_set: 10_000,
            weapon_sets: 3,
        });
        if let Some(a) = &self.ascendancy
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
        let nodes = idx(&self.nodes, &mut skipped);
        skipped += place(tree, &mut alloc, &nodes);
        for (k, ids) in self.weapon_sets.iter().take(3).enumerate() {
            if alloc.set_mode(AllocMode::WeaponSet(k as u8 + 1)) {
                let nodes = idx(ids, &mut skipped);
                skipped += place(tree, &mut alloc, &nodes);
            }
        }
        alloc.set_mode(AllocMode::Global);
        for (id, name) in &self.attributes {
            match (tree.idx_of(*id), attr_from(name)) {
                (Some(n), Some(a)) => {
                    alloc.set_attribute(tree, n, a);
                }
                _ => skipped += 1,
            }
        }
        if let Some(a) = self.default_attribute.as_deref().and_then(attr_from) {
            alloc.set_default_attribute(a);
        }
        alloc.set_budget(budget);
        Some((class, alloc, skipped))
    }

    fn node_count(&self) -> usize {
        self.nodes.len() + self.weapon_sets.iter().map(Vec::len).sum::<usize>()
    }
}

impl Session {
    pub fn capture(app: &PlannerApp) -> Self {
        let tree = &app.tree;
        let target = app.compare.target();
        Self {
            version: VERSION,
            build: SavedBuild::capture(tree, app.class, &app.alloc),
            levelling: app.levelling.save(tree),
            compare: SavedCompare {
                open: app.compare.fingerprint().0,
                target: target.map(|(t, _)| SavedBuild::capture(tree, t.class(), t)),
                target_name: target.map_or_else(String::new, |(_, name)| name.to_owned()),
            },
            reset_undo: app
                .reset_undo
                .as_ref()
                .map(|(class, a)| SavedBuild::capture(tree, *class, a)),
            filters: app.focus.to_preset(tree, ""),
            show_hidden: app.focus.look.show_hidden,
            fade_search: app.focus.fade_search(),
            node_suggestions: app.settings.node_suggestions,
            stats_open: app.stats.open,
            suggestions_on_top: app.settings.suggestions_on_top,
            agent_off: app.settings.agent_off,
            filters_open: app.focus.panel_open,
            share_name: Some(app.share.name.clone()),
            zero_based_weapon_sets: app.share.scheme == WeaponSetScheme::GggZeroBased,
            camera: Some(Camera {
                x: app.view.center().x,
                y: app.view.center().y,
                zoom: app.view.zoom(),
            }),
            character: app.character.character.clone(),
            sell: app.sell.items().to_vec(),
        }
    }

    /// "Huntress, 45 nodes".
    fn label(&self) -> String {
        format!("{}, {} nodes", self.build.class, self.build.node_count())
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
        match s.build.rebuild(&self.tree, &self.classes) {
            Some((class, alloc, n)) => {
                self.class = class;
                self.alloc = alloc;
                self.alloc_version += 1;
                skipped += n;
            }
            None => skipped += 1,
        }
        self.character.set(s.character.clone());
        self.sell.load(&s.sell);
        self.levelling.load(&self.tree, &self.alloc, &s.levelling);
        let target = s
            .compare
            .target
            .as_ref()
            .and_then(|b| b.rebuild(&self.tree, &self.classes))
            .map(|(_, a, _)| (a, s.compare.target_name.clone()));
        self.compare.load(s.compare.open, target);
        self.reset_undo = s
            .reset_undo
            .as_ref()
            .and_then(|b| b.rebuild(&self.tree, &self.classes))
            .map(|(class, a, _)| (class, a));
        self.stats.open = s.stats_open;
        self.settings.suggestions_on_top = s.suggestions_on_top;
        self.settings.agent_off = s.agent_off;
        self.focus.panel_open = s.filters_open;
        if let Some(name) = &s.share_name {
            self.share.name.clone_from(name);
        }
        self.share.scheme = if s.zero_based_weapon_sets {
            WeaponSetScheme::GggZeroBased
        } else {
            WeaponSetScheme::PobAllocMode
        };
        skipped += self
            .focus
            .import(&self.tree, &self.search_index, &s.filters);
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
            format!(
                "Restored your last session; {skipped} saved item(s) no longer exist and were skipped."
            )
        }
    }
}

/// State that changes outside `Command`s (panel toggles, the Filters, Levelling and Compare
/// panels), compared once per frame to notice changes worth saving.
#[derive(Clone, Copy, PartialEq, Default)]
struct Watched {
    suggestions: bool,
    suggestions_on_top: bool,
    agent_off: bool,
    stats: bool,
    filters: bool,
    focus_rev: u64,
    levelling: (bool, bool, usize, usize, u64),
    compare: (bool, u64),
    scheme: WeaponSetScheme,
}

/// Debounced autosave state. Cheap to poll every frame.
pub struct Autosave {
    /// Time of the first and of the last change not yet written.
    dirty: Option<(Instant, Instant)>,
    /// Last state seen, to notice changes made outside `apply`.
    camera: (f32, f32, f32),
    watched: Watched,
    share_name: String,
    /// False for benchmarks and tests: nothing is read or written.
    pub enabled: bool,
    #[cfg(not(target_arch = "wasm32"))]
    writer: files::Writer,
    /// A different build saved by another Ariadne window, and its label for Settings.
    other: Option<(Session, String)>,
}

impl Default for Autosave {
    fn default() -> Self {
        Self {
            dirty: None,
            camera: (f32::NAN, 0.0, 0.0),
            watched: Watched::default(),
            share_name: String::new(),
            enabled: false,
            #[cfg(not(target_arch = "wasm32"))]
            writer: Default::default(),
            other: None,
        }
    }
}

impl Autosave {
    /// Something worth saving changed.
    pub fn mark(&mut self) {
        if self.enabled {
            let now = Instant::now();
            self.dirty = Some((self.dirty.map_or(now, |d| d.0), now));
        }
    }

    #[cfg(test)]
    pub fn is_dirty(&self) -> bool {
        self.dirty.is_some()
    }

    /// Where a debounced save is due, if any: the time left until it is.
    fn due_in(&self, now: Instant) -> Option<Duration> {
        let (first, last) = self.dirty?;
        let quiet = DEBOUNCE.saturating_sub(now.duration_since(last));
        Some(quiet.min(MAX_WAIT.saturating_sub(now.duration_since(first))))
    }

    /// The build another window saved, e.g. "Huntress, 45 nodes".
    pub fn other_label(&self) -> Option<&str> {
        self.other.as_ref().map(|(_, l)| l.as_str())
    }

    fn set_other(&mut self, other: Option<Session>) {
        self.other = other.map(|s| {
            let label = s.label();
            (s, label)
        });
    }
}

impl PlannerApp {
    fn watched(&self) -> Watched {
        Watched {
            suggestions: self.settings.node_suggestions,
            suggestions_on_top: self.settings.suggestions_on_top,
            agent_off: self.settings.agent_off,
            stats: self.stats.open,
            filters: self.focus.panel_open,
            focus_rev: self.focus.rev,
            levelling: self.levelling.fingerprint(),
            compare: self.compare.fingerprint(),
            scheme: self.share.scheme,
        }
    }

    /// Per frame: notice changes made outside `apply`, then save once the debounce has passed
    /// (at once when the window loses focus). When nothing changed this is a handful of
    /// comparisons and no I/O.
    pub fn autosave_tick(&mut self, ctx: &egui::Context) {
        if !self.autosave.enabled {
            return;
        }
        let watched = self.watched();
        let a = &mut self.autosave;
        let cam = (self.view.center().x, self.view.center().y, self.view.zoom());
        if cam != a.camera {
            // The very first frame only records the starting camera.
            let first = a.camera.0.is_nan();
            a.camera = cam;
            if !first {
                a.mark();
            }
        }
        if watched != a.watched {
            a.watched = watched;
            a.mark();
        }
        if self.share.name != a.share_name {
            a.share_name.clone_from(&self.share.name);
            a.mark();
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_writer();
        let leaving = || {
            ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::WindowFocused(false)))
            })
        };
        match self.autosave.due_in(Instant::now()) {
            None => {}
            Some(left) if left.is_zero() || leaving() => self.save_session(Some(ctx)),
            Some(left) => ctx.request_repaint_after(left),
        }
    }

    /// Write the session now if there are unsaved changes, and wait until it is on disk
    /// (called on exit).
    pub fn flush_session(&mut self) {
        if self.autosave.enabled && self.autosave.dirty.is_some() {
            self.save_session(None);
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.autosave.writer.wait();
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_session(&mut self, ctx: Option<&egui::Context>) {
        self.autosave.dirty = None;
        if let Some(path) = files::path() {
            let session = Session::capture(self);
            self.autosave.writer.save(path, session, ctx.cloned());
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn save_session(&mut self, _: Option<&egui::Context>) {
        self.autosave.dirty = None;
    }

    /// Show what the writer thread reported.
    #[cfg(not(target_arch = "wasm32"))]
    fn poll_writer(&mut self) {
        match self.autosave.writer.take_report() {
            None => {}
            Some(files::Report::Failed(e)) => {
                self.status = format!("Could not save your work: {e}. Trying again.");
                self.autosave.mark();
            }
            Some(files::Report::Recovered) => self.status.clear(),
            Some(files::Report::Other(s)) => {
                if self.autosave.other.is_none() {
                    self.status =
                        "Another Ariadne window saved a different build. Both are kept: see Settings."
                            .into();
                }
                self.autosave.set_other(Some(*s));
            }
        }
    }

    /// Restore; if something does not fit the tree, say so and keep the full session in a file.
    /// Returns true when everything fitted.
    #[cfg(not(target_arch = "wasm32"))]
    fn restore_or_keep_copy(&mut self, s: &Session, path: &std::path::Path) -> bool {
        let msg = self.restore(s);
        if msg.is_empty() {
            return true;
        }
        let kept = path.with_extension("skipped.json");
        self.status = match files::write_atomic(&kept, &s.to_json()) {
            Ok(()) => format!("{msg} A full copy is in {}.", kept.display()),
            Err(e) => format!("{msg} Could not keep a full copy: {e}"),
        };
        false
    }

    /// Swap the current session with the one another window saved.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn switch_to_other(&mut self) {
        if let Some(path) = files::path() {
            self.switch_to_other_at(&path);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn switch_to_other_at(&mut self, path: &std::path::Path) {
        let Some((other, label)) = self.autosave.other.take() else {
            return;
        };
        let current = Session::capture(self);
        // Keep the current one on disk first, so closing at any moment loses neither.
        if let Err(e) = files::write_atomic(&files::other(path), &current.to_json()) {
            self.status = format!("Could not keep the current build: {e}");
            self.autosave.other = Some((other, label));
            return;
        }
        self.status.clear();
        self.restore_or_keep_copy(&other, path);
        self.autosave.set_other(Some(current));
        self.autosave.mark();
    }

    #[cfg(target_arch = "wasm32")]
    pub fn switch_to_other(&mut self) {}

    /// Load the saved session, if any. Never fails: a damaged file is set aside and the backup
    /// is used. Turns autosave on.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_session(&mut self) {
        if let Some(path) = files::path() {
            self.load_session_from(&path);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn load_session_from(&mut self, path: &std::path::Path) {
        self.autosave.enabled = true;
        self.autosave.writer.seen(path);
        self.autosave
            .set_other(files::load(&files::other(path)).ok().flatten());
        let backup = path.with_extension("backup.json");
        let (session, note) = match files::load(path) {
            Ok(s) => (s, ""),
            Err(e) => {
                eprintln!("session: {}: {e}", path.display());
                match files::load(&backup) {
                    Ok(Some(b)) => (
                        Some(b),
                        "Your last save was damaged, so an earlier backup was restored.",
                    ),
                    _ => (
                        None,
                        "Your saved session could not be read; starting fresh (kept as session.bad.json).",
                    ),
                }
            }
        };
        self.status = note.into();
        if let Some(s) = session {
            let known = self.classes.iter().any(|(_, name)| *name == s.build.class);
            let real_tree = self.tree.classes.iter().any(|c| !c.ascendancies.is_empty());
            if !known && !real_tree && s.build.node_count() > 0 {
                // The game data is missing: this stand-in tree must not replace the real build.
                self.autosave.enabled = false;
                self.status = "The game's tree data is missing. Your saved build is untouched, \
                               and changes made now are not saved."
                    .into();
                return;
            }
            if self.restore_or_keep_copy(&s, path) && note.is_empty() && s.build.node_count() > 0 {
                let _ = files::write_atomic(&backup, &s.to_json());
            }
        }
        self.autosave.watched = self.watched();
        self.autosave.share_name.clone_from(&self.share.name);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub mod files {
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use super::Session;

    /// What a background save has to tell the user.
    pub enum Report {
        Failed(String),
        /// Saving works again after a failure.
        Recovered,
        /// Another window had saved this session; it was moved to [`other`].
        Other(Box<Session>),
    }

    #[derive(Default)]
    struct Shared {
        /// The file's text as this window last read or wrote it. Anything else on disk was
        /// written by another window.
        known: Option<String>,
        report: Option<Report>,
        failing: bool,
    }

    /// Writes sessions on a background thread, one at a time and in order.
    #[derive(Default)]
    pub struct Writer {
        shared: Arc<Mutex<Shared>>,
        job: Option<std::thread::JoinHandle<()>>,
    }

    impl Writer {
        /// Note the file as it is now, before loading it.
        pub fn seen(&self, path: &Path) {
            let text = std::fs::read_to_string(path).ok();
            self.shared.lock().unwrap_or_else(|e| e.into_inner()).known = text;
        }

        /// Saves are at least a debounce apart, so the previous one is normally long done.
        pub fn save(&mut self, path: PathBuf, session: Session, ctx: Option<egui::Context>) {
            self.wait();
            let shared = Arc::clone(&self.shared);
            self.job = Some(std::thread::spawn(move || {
                let mut sh = shared.lock().unwrap_or_else(|e| e.into_inner());
                let mut report = save_over(&path, &session, &mut sh.known);
                let failed = matches!(report, Some(Report::Failed(_)));
                if sh.failing && report.is_none() {
                    report = Some(Report::Recovered);
                }
                sh.failing = failed;
                if report.is_some() {
                    sh.report = report;
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                }
            }));
        }

        /// Block until the last save is on disk.
        pub fn wait(&mut self) {
            if let Some(job) = self.job.take() {
                let _ = job.join();
            }
        }

        /// The latest report, once. Never waits for a save in progress.
        pub fn take_report(&self) -> Option<Report> {
            self.shared.try_lock().ok()?.report.take()
        }
    }

    /// Where a build saved by another window is kept.
    pub fn other(path: &Path) -> PathBuf {
        path.with_extension("other.json")
    }

    /// Replace the file, but first move aside a different build that another window saved.
    pub fn save_over(path: &Path, session: &Session, known: &mut Option<String>) -> Option<Report> {
        let mut report = None;
        if let Ok(disk) = std::fs::read_to_string(path)
            && known.as_ref() != Some(&disk)
            && let Ok(theirs) = Session::from_json(&disk)
            && theirs.build != session.build
            && theirs.build.node_count() > 0
        {
            if let Err(e) = write_atomic(&other(path), &disk) {
                return Some(Report::Failed(e.to_string()));
            }
            report = Some(Report::Other(Box::new(theirs)));
        }
        let text = session.to_json();
        if let Err(e) = write_atomic(path, &text) {
            eprintln!("session: could not save {}: {e}", path.display());
            return Some(Report::Failed(e.to_string()));
        }
        *known = Some(text);
        report
    }

    /// `%APPDATA%\Ariadne\session.json`, the folder of the agent token. The environment
    /// variable `ARIADNE_SESSION_FILE` overrides it (tests, the smoke script).
    pub fn path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("ARIADNE_SESSION_FILE") {
            return Some(PathBuf::from(p));
        }
        Some(dirs::config_dir()?.join("Ariadne").join("session.json"))
    }

    /// Temp file, synced to disk, then swapped in: a crash or power cut mid-write never leaves
    /// a half-written session.
    pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Per process, so two windows saving at once never share a temp file.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".{}.tmp", std::process::id()));
        let tmp = PathBuf::from(tmp);
        let write = || {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            drop(f);
            // Windows refuses the swap while a virus scanner or another window reads the file.
            let mut tries = 0;
            loop {
                match std::fs::rename(&tmp, path) {
                    Err(_) if tries < 5 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(20));
                    }
                    r => return r,
                }
            }
        };
        write().inspect_err(|_| {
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
                let _ = std::fs::rename(path, path.with_extension("bad.json"));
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
        // Every frame does this before saving.
        a.levelling.sync(&a.tree, &a.alloc, a.alloc_version);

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
        s.build.nodes.push(u32::MAX - 1);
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
            let p = SyntheticParams {
                rings,
                ..Default::default()
            };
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
        let missing = saved
            .build
            .nodes
            .iter()
            .filter(|&&id| new.tree.idx_of(id).is_none())
            .count();
        let msg = new.restore(&saved);
        assert_eq!(msg.is_empty(), missing == 0, "{msg}");
        // Everything restored comes from the file; everything known and reachable is kept.
        for n in new.alloc.iter() {
            let id = new.tree.node(n).id;
            assert!(saved.build.nodes.contains(&id) || n == new.alloc.start());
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
            assert_eq!(
                std::fs::read_to_string(dir.join("session.bad.json")).unwrap(),
                bad
            );
        }
        // A good file loads, and writing leaves no temp file behind.
        files::write_atomic(&path, &good.to_json()).unwrap();
        assert_eq!(files::load(&path).unwrap(), Some(good));
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autosave_is_debounced_and_idle_frames_do_nothing() {
        let mut a = Autosave {
            enabled: true,
            ..Default::default()
        };
        assert!(
            a.due_in(Instant::now()).is_none(),
            "nothing changed: nothing due"
        );
        a.mark();
        let left = a.due_in(Instant::now()).unwrap();
        assert!(left > Duration::from_millis(500) && left <= DEBOUNCE);
        assert!(a.due_in(Instant::now() + DEBOUNCE).unwrap().is_zero());
        // Changes that never pause (panning) are still saved, MAX_WAIT after the first.
        let now = Instant::now() + MAX_WAIT;
        a.dirty = a.dirty.map(|(first, _)| (first, now));
        assert!(a.due_in(now).unwrap().is_zero());
        // Disabled (benchmark, tests): never dirty.
        let mut off = Autosave::default();
        off.mark();
        assert!(!off.is_dirty());
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ariadne-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn grow(a: &mut PlannerApp, n: usize) {
        for _ in 0..n {
            let m = neighbour(a);
            a.apply(Command::Allocate(m)).unwrap();
        }
        a.levelling.sync(&a.tree, &a.alloc, a.alloc_version);
    }

    /// Levelling order, Compare target, Undo reset, open panels and Share settings come back.
    #[test]
    fn everything_else_the_user_made_comes_back() {
        let mut a = app();
        grow(&mut a, 3);
        a.apply(Command::Reset).unwrap();
        let undo = a.reset_undo.clone().unwrap().1;
        let undo_len = undo.len();
        a.compare.load(true, Some((undo, "mine".into())));
        // A valid order that is not the default one: highest neighbour first.
        let mut taken = Vec::new();
        for _ in 0..6 {
            let m = a
                .alloc
                .iter()
                .flat_map(|n| a.tree.neighbors(n).iter().copied())
                .filter(|&m| !a.alloc.is_allocated(m) && a.alloc.path_to(&a.tree, m).is_some())
                .max()
                .unwrap();
            a.alloc.try_allocate(&a.tree, m).unwrap();
            taken.push(a.tree.node(m).id);
        }
        a.alloc_version += 1;
        let wanted = SavedLevelling {
            open: true,
            order: taken.clone(),
            ascendancy_order: vec![],
            markers: vec![(12, 2), (30, 5)],
            follow: true,
            taken: 4,
            ahead: 7,
        };
        a.levelling.load(&a.tree, &a.alloc, &wanted);
        a.stats.open = true;
        a.settings.suggestions_on_top = true;
        a.focus.panel_open = true;
        a.share.name = "Spear lady".into();
        a.share.scheme = WeaponSetScheme::GggZeroBased;

        let saved = Session::from_json(&Session::capture(&a).to_json()).unwrap();
        let mut b = app();
        assert_eq!(b.restore(&saved), "");
        // The first frame syncs the order with the allocation: it must not be reshuffled.
        b.levelling.sync(&b.tree, &b.alloc, b.alloc_version);
        assert_eq!(b.levelling.save(&b.tree), wanted);
        assert_eq!(
            b.compare.target().map(|(t, n)| (t.len(), n)),
            Some((undo_len, "mine"))
        );
        assert!(b.stats.open && b.focus.panel_open);
        assert_eq!(b.share.name, "Spear lady");
        assert_eq!(Session::capture(&b), saved);
        b.apply(Command::UndoReset).unwrap();
        assert_eq!(b.alloc.len(), undo_len);
    }

    /// A file from before these fields existed still loads.
    #[test]
    fn files_from_the_first_version_still_load() {
        let mut a = app();
        grow(&mut a, 2);
        let full: serde_json::Value =
            serde_json::from_str(&Session::capture(&a).to_json()).unwrap();
        let mut old = full.as_object().unwrap().clone();
        for k in [
            "levelling",
            "compare",
            "reset_undo",
            "stats_open",
            "suggestions_on_top",
            "filters_open",
            "share_name",
            "zero_based_weapon_sets",
        ] {
            assert!(old.remove(k).is_some(), "{k}");
        }
        let s = Session::from_json(&serde_json::to_string(&old).unwrap()).unwrap();
        let mut b = app();
        assert_eq!(b.restore(&s), "");
        assert_eq!(b.alloc.len(), a.alloc.len());
        assert_eq!(b.share.name, "My build");
    }

    /// Two windows: the last save wins the file, but the other build is kept and can be opened.
    #[test]
    fn another_windows_build_is_never_overwritten() {
        let dir = temp_dir("two-windows");
        let path = dir.join("session.json");
        let (mut a, mut b) = (app(), app());
        grow(&mut a, 2);
        grow(&mut b, 5);
        let (sa, sb) = (Session::capture(&a), Session::capture(&b));
        let (mut ka, mut kb) = (None, None);
        assert!(files::save_over(&path, &sa, &mut ka).is_none());
        assert!(
            files::save_over(&path, &sa, &mut ka).is_none(),
            "own file: nothing to report"
        );
        let Some(files::Report::Other(theirs)) = files::save_over(&path, &sb, &mut kb) else {
            panic!("the first window's build was overwritten silently");
        };
        assert_eq!(files::load(&path).unwrap(), Some(sb.clone()));
        assert_eq!(files::load(&files::other(&path)).unwrap(), Some(sa.clone()));
        // Settings > Switch: both builds trade places, and it can be undone.
        b.autosave.set_other(Some(*theirs));
        b.switch_to_other_at(&path);
        assert_eq!(b.alloc.len(), a.alloc.len());
        assert_eq!(
            files::load(&files::other(&path)).unwrap().unwrap().build,
            sb.build
        );
        b.switch_to_other_at(&path);
        assert_eq!(Session::capture(&b).build, sb.build);
        // A build that does not fully fit the tree is kept whole in a file.
        let mut odd = sa;
        odd.build.nodes.push(u32::MAX - 1);
        b.autosave.set_other(Some(odd.clone()));
        b.switch_to_other_at(&path);
        let kept = files::load(&path.with_extension("skipped.json")).unwrap();
        assert_eq!(kept, Some(odd));
        assert!(b.status.contains("full copy"), "{}", b.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_backup() {
        let dir = temp_dir("backup");
        let path = dir.join("session.json");
        let mut a = app();
        grow(&mut a, 3);
        files::write_atomic(&path, &Session::capture(&a).to_json()).unwrap();
        // A good start makes the backup; then the file is damaged.
        app().load_session_from(&path);
        std::fs::write(&path, "{ \"version\": 1, \"cla").unwrap();
        let mut b = app();
        b.load_session_from(&path);
        assert_eq!(b.alloc.len(), a.alloc.len());
        assert!(b.status.contains("backup"), "{}", b.status);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_tree_data_never_overwrites_the_real_build() {
        let dir = temp_dir("no-data");
        let path = dir.join("session.json");
        let mut a = app();
        grow(&mut a, 2);
        let mut s = Session::capture(&a);
        s.build.class = "Huntress".into(); // not a class of the stand-in tree
        files::write_atomic(&path, &s.to_json()).unwrap();
        let mut b = app();
        b.load_session_from(&path);
        grow(&mut b, 1);
        assert!(
            !b.autosave.enabled && !b.autosave.is_dirty(),
            "{}",
            b.status
        );
        assert_eq!(files::load(&path).unwrap(), Some(s));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
