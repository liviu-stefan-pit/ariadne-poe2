//! Import, export and sharing of builds: PoB codes (copy/paste), build files, the game's `.build`.
//!
//! Everything here runs on a user action only; nothing is computed per frame while the window is
//! closed. There is no server of our own: sharing is copy/paste or files. Links are fetched only
//! when the user presses "Import" on a pasted link (desktop only).

use std::collections::HashSet;

use build_codec::{
    Allocation as Codec, AttributeOverrides, NodeHash,
    build_file::{Build, WeaponSetScheme},
    idmap::IdMap,
    pob::{PobBuild, PobSpec},
    tree_url::TreeUrlV6,
};
use egui::RichText;
use planner_core::{AllocMode, Allocation, Attribute, PointBudget};
use tree_data::{NodeIdx, PassiveTree};

#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

/// Folder holding GGG's `data.json`, set by the native entry point (needed for `.build` string ids).
#[cfg(not(target_arch = "wasm32"))]
pub static DATA_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();

pub const WEAPON_SET_NOTE: &str = "Weapon-set numbering in .build is unverified: GGG's docs say 0-2, \
Path of Building writes 1-3. Ariadne writes 1-3 like Path of Building until this is tested in game.";

/// A finished import, to be installed by the app.
pub struct Imported {
    pub alloc: Allocation,
    pub class: u32,
}

/// What an import could not place.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub applied: usize,
    /// Node ids that do not exist in the loaded tree.
    pub missing: Vec<String>,
    /// Nodes that exist but cannot be reached from the class start.
    pub unreachable: usize,
    pub notes: Vec<String>,
}

impl Report {
    pub fn summary(&self) -> String {
        let mut s = format!("Imported {} nodes.", self.applied);
        if !self.missing.is_empty() {
            let shown: Vec<_> = self.missing.iter().take(8).cloned().collect();
            s += &format!(
                " {} not in this tree version ({}{}).",
                self.missing.len(),
                shown.join(", "),
                if self.missing.len() > 8 { ", …" } else { "" }
            );
        }
        if self.unreachable > 0 {
            s += &format!(" {} unreachable and skipped.", self.unreachable);
        }
        for n in &self.notes {
            s += &format!(" {n}");
        }
        s
    }
}

// ---------------------------------------------------------------- export

fn tree_class_ids(tree: &PassiveTree, alloc: &Allocation) -> (usize, usize) {
    let class = alloc.class() as usize;
    let asc = alloc
        .ascendancy()
        .and_then(|id| {
            tree.classes
                .get(class)?
                .ascendancies
                .iter()
                .position(|a| a.id == id)
        })
        .map_or(0, |i| i + 1);
    (class, asc)
}

/// Format-neutral allocation (node hashes) of the app state.
pub fn to_codec(tree: &PassiveTree, alloc: &Allocation) -> Codec {
    let mut out = Codec::default();
    let a = &mut out.attributes;
    for n in alloc.iter() {
        if n == alloc.start() {
            continue;
        }
        let hash: NodeHash = tree.node(n).id;
        if alloc.is_global(n) {
            out.global.push(hash);
        }
        for k in alloc.weapon_sets_of(n) {
            if let Some(v) = out.weapon_sets.get_mut(usize::from(k).wrapping_sub(1)) {
                v.push(hash);
            }
        }
        match alloc.attribute(n) {
            Some(Attribute::Strength) => a.strength.push(hash),
            Some(Attribute::Dexterity) => a.dexterity.push(hash),
            Some(Attribute::Intelligence) => a.intelligence.push(hash),
            None => {}
        }
    }
    out
}

pub fn to_spec(tree: &PassiveTree, alloc: &Allocation, title: &str) -> PobSpec {
    let (class_id, ascend_class_id) = tree_class_ids(tree, alloc);
    let c = to_codec(tree, alloc);
    PobSpec {
        title: Some(title.to_owned()),
        tree_version: None,
        class_id,
        ascend_class_id,
        ascendancy_id: alloc.ascendancy().map(str::to_owned),
        nodes: c.global,
        weapon_sets: c.weapon_sets,
        attributes: c.attributes,
        ..Default::default()
    }
}

pub fn export_code(tree: &PassiveTree, alloc: &Allocation, title: &str) -> Result<String, String> {
    PobBuild::from_spec(to_spec(tree, alloc, title))
        .to_code()
        .map_err(|e| e.to_string())
}

/// The game's `.build` JSON. Needs string ids from `ids`.
pub fn export_dot_build(
    tree: &PassiveTree,
    alloc: &Allocation,
    ids: &IdMap,
    name: &str,
    scheme: WeaponSetScheme,
) -> Result<(String, usize), String> {
    let mut b = Build {
        name: name.to_owned(),
        ascendancy: alloc.ascendancy().map(str::to_owned),
        ..Default::default()
    };
    let missing = b.set_passives(&to_codec(tree, alloc), ids, scheme);
    Ok((b.to_json().map_err(|e| e.to_string())?, missing.len()))
}

// ---------------------------------------------------------------- import

/// Rebuild an allocation from codec data. `class`/`asc` select the class; nodes are added in
/// connected order so that every valid build restores exactly.
pub fn restore(
    tree: &PassiveTree,
    class: u32,
    asc: Option<&str>,
    data: &Codec,
    base: &Allocation,
) -> (Allocation, Report) {
    let mut report = Report::default();
    let mut alloc = Allocation::for_class(tree, class)
        .or_else(|| Allocation::for_class(tree, base.class()))
        .unwrap_or_else(|| base.clone());
    if let Some(id) = asc
        && !alloc.set_ascendancy(tree, Some(id))
    {
        report.notes.push(format!("Unknown ascendancy {id}."));
    }
    let budget = *base.budget();
    alloc.set_budget(PointBudget {
        passive: 1000,
        ascendancy: 1000,
        weapon_set: 1000,
        weapon_sets: 3,
    });
    let default_attr = base.default_attribute();

    let resolve = |hashes: &[NodeHash], report: &mut Report| -> Vec<NodeIdx> {
        let mut seen = HashSet::new();
        hashes
            .iter()
            .filter_map(|&h| {
                let idx = tree.idx_of(h);
                if idx.is_none() {
                    report.missing.push(h.to_string());
                }
                idx
            })
            .filter(|n| seen.insert(*n))
            .collect()
    };
    let place = |alloc: &mut Allocation, mode: AllocMode, nodes: Vec<NodeIdx>, r: &mut Report| {
        alloc.set_mode(mode);
        let done = |a: &Allocation, n: NodeIdx| match mode {
            AllocMode::Global => a.is_global(n),
            AllocMode::WeaponSet(_) => a.is_active(n),
        };
        let mut pending: Vec<NodeIdx> = nodes.into_iter().filter(|&n| !done(alloc, n)).collect();
        while !pending.is_empty() {
            // Prefer nodes touching the allocation (single-step); otherwise let pathing add links.
            let pos = pending
                .iter()
                .position(|&n| tree.neighbors(n).iter().any(|&m| alloc.is_active(m)))
                .unwrap_or(0);
            let n = pending.swap_remove(pos);
            match alloc.try_allocate(tree, n) {
                Ok(_) => r.applied += 1,
                Err(_) => r.unreachable += 1,
            }
            pending.retain(|&m| !done(alloc, m));
        }
    };

    let global = resolve(&data.global, &mut report);
    place(&mut alloc, AllocMode::Global, global, &mut report);
    for (i, set) in data.weapon_sets.iter().enumerate() {
        if set.is_empty() {
            continue;
        }
        let nodes = resolve(set, &mut report);
        place(
            &mut alloc,
            AllocMode::WeaponSet(i as u8 + 1),
            nodes,
            &mut report,
        );
    }
    alloc.set_mode(AllocMode::Global);

    let AttributeOverrides {
        strength,
        dexterity,
        intelligence,
    } = &data.attributes;
    for (hashes, attr) in [
        (strength, Attribute::Strength),
        (dexterity, Attribute::Dexterity),
        (intelligence, Attribute::Intelligence),
    ] {
        for idx in hashes.iter().filter_map(|&h| tree.idx_of(h)) {
            alloc.set_attribute(tree, idx, attr);
        }
    }
    alloc.set_default_attribute(default_attr);
    alloc.set_budget(budget);
    report.missing.sort_unstable();
    report.missing.dedup();
    (alloc, report)
}

fn class_from_ids(tree: &PassiveTree, class_id: usize, asc_id: usize) -> (u32, Option<String>) {
    let asc = asc_id
        .checked_sub(1)
        .and_then(|i| tree.classes.get(class_id)?.ascendancies.get(i))
        .map(|a| a.id.clone());
    (class_id as u32, asc)
}

/// Import from pasted/opened text: PoB code, PoB XML, `.build` JSON, or tree URL.
pub fn import_text(
    tree: &PassiveTree,
    base: &Allocation,
    ids: Option<&IdMap>,
    scheme: WeaponSetScheme,
    text: &str,
) -> Result<(Imported, Report), String> {
    let text = text.trim().trim_start_matches('\u{feff}');
    if text.is_empty() {
        return Err("Nothing to import.".into());
    }
    let (class, asc, data, notes): (u32, Option<String>, Codec, Vec<String>) =
        if text.starts_with('{') {
            let b = Build::from_json(text).map_err(|e| format!("Not a valid .build file: {e}"))?;
            let ids = ids.ok_or("Importing .build needs the GGG data.json (not loaded).")?;
            let (data, unknown) = b.allocation(ids, scheme);
            let (class, asc) = match b
                .ascendancy
                .as_deref()
                .and_then(|a| tree.class_of_ascendancy(a).map(|c| (c, a)))
            {
                Some((c, a)) => (c, Some(a.to_owned())),
                None => (base.class(), None),
            };
            let mut notes = Vec::new();
            if asc.is_none() {
                notes.push("No ascendancy in the file; kept the current class.".into());
            }
            return finish(tree, base, class, asc, data, unknown, notes);
        } else if text.starts_with('<') {
            let b = PobBuild::from_xml(text.to_owned()).map_err(|e| e.to_string())?;
            pob_spec(tree, &b)?
        } else if text.contains("passive-skill-tree") || TreeUrlV6::decode(text).is_ok() {
            let u = TreeUrlV6::decode(text).map_err(|e| e.to_string())?;
            let (c, a) = class_from_ids(
                tree,
                usize::from(u.class_id),
                usize::from(u.ascend_class_id),
            );
            let data = Codec {
                global: u.nodes.iter().map(|&n| NodeHash::from(n)).collect(),
                ..Default::default()
            };
            (
                c,
                a,
                data,
                vec!["Tree URLs carry no weapon sets or attribute choices.".into()],
            )
        } else {
            let b = PobBuild::from_code(text).map_err(|e| format!("Not a build code: {e}"))?;
            pob_spec(tree, &b)?
        };
    finish(tree, base, class, asc, data, Vec::new(), notes)
}

fn pob_spec(
    tree: &PassiveTree,
    b: &PobBuild,
) -> Result<(u32, Option<String>, Codec, Vec<String>), String> {
    let spec = b.active().ok_or("The build contains no passive tree.")?;
    let (class, by_index) = class_from_ids(tree, spec.class_id, spec.ascend_class_id);
    let asc = spec
        .ascendancy_id
        .clone()
        .filter(|a| tree.class_of_ascendancy(a) == Some(class))
        .or(by_index);
    let mut notes = Vec::new();
    if spec.class_id >= tree.classes.len() {
        notes.push(format!("Unknown class id {}.", spec.class_id));
    }
    if b.specs.len() > 1 {
        notes.push(format!(
            "Took the active tree of {} in the build.",
            b.specs.len()
        ));
    }
    Ok((class, asc, spec.allocation(), notes))
}

fn finish(
    tree: &PassiveTree,
    base: &Allocation,
    class: u32,
    asc: Option<String>,
    data: Codec,
    unknown_ids: Vec<String>,
    notes: Vec<String>,
) -> Result<(Imported, Report), String> {
    let (alloc, mut report) = restore(tree, class, asc.as_deref(), &data, base);
    report.missing.extend(unknown_ids);
    report.notes.extend(notes);
    let class = alloc.class();
    Ok((Imported { alloc, class }, report))
}

/// Map a share-site link to the URL serving the raw code. `None` = not a known share site.
/// The download addresses are the ones Path of Building uses (`BuildSiteTools.lua`), and its
/// `pob2://site/id` links (the "Open in Path of Building" buttons) work too.
pub fn raw_url(link: &str) -> Option<String> {
    let link = link.trim();
    let (site, id) = if let Some(rest) = link.strip_prefix("pob2://") {
        let (site, id) = rest.split_once('/')?;
        (site.to_ascii_lowercase(), id)
    } else {
        let rest = link.strip_prefix("https://")?;
        let rest = rest.strip_prefix("www.").unwrap_or(rest);
        let (host, path) = rest.split_once('/')?;
        let path = path.split(['?', '#']).next()?.trim_end_matches('/');
        let site = match host {
            "pobb.in" => "pobbin",
            "pob.codes" => "pobcodes",
            "poe.ninja" | "poe2.ninja" if path.contains("pob/") => "poeninja",
            "maxroll.gg" if path.contains("pob/") => "maxroll",
            "poe2db.tw" if path.contains("pob/") => "poe2db",
            _ => return None,
        };
        (site.to_owned(), path.rsplit('/').next()?)
    };
    if id.is_empty() {
        return None;
    }
    match site.as_str() {
        "pobbin" => Some(format!("https://pobb.in/pob/{id}")),
        "pobcodes" => Some(format!("https://api.pob.codes/{id}/raw")),
        "poeninja" => Some(format!("https://poe.ninja/poe2/pob/raw/{id}")),
        "maxroll" => Some(format!("https://maxroll.gg/poe2/api/pob/{id}")),
        "poe2db" => Some(format!("https://poe2db.tw/pob/{id}/raw")),
        _ => None,
    }
}

/// Download the code behind a share link in the background.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fetch_link(link: &str) -> Result<Fetching, String> {
    let url =
        raw_url(link).ok_or("Unknown share site. Open the link, copy its code and paste that.")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(fetch(&url));
    });
    Ok(rx)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn fetch_link(_link: &str) -> Result<Fetching, String> {
    Err("Opening links is desktop only; paste the code instead.".into())
}

/// Pasted text that is a link rather than a code.
pub(crate) fn is_link(text: &str) -> bool {
    text.starts_with("http") || text.starts_with("pob2://")
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn fetch(url: &str) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(concat!("Ariadne/", env!("CARGO_PKG_VERSION")))
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let mut body = agent
        .get(url)
        .call()
        .map_err(|e| format!("Fetch failed: {e}"))?
        .into_body();
    body.read_to_string()
        .map_err(|e| format!("Fetch failed: {e}"))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn default_build_dir() -> std::path::PathBuf {
    dirs::document_dir()
        .unwrap_or_default()
        .join("My Games")
        .join("Path of Exile 2")
        .join("BuildPlanner")
}

// ---------------------------------------------------------------- UI

pub(crate) type Fetching = std::sync::mpsc::Receiver<Result<String, String>>;

pub struct Share {
    pub open: bool,
    pub name: String,
    input: String,
    pub scheme: WeaponSetScheme,
    message: String,
    error: bool,
    ids: Option<IdMap>,
    ids_tried: bool,
    fetching: Option<Fetching>,
}

impl Default for Share {
    fn default() -> Self {
        Self {
            open: false,
            name: "My build".into(),
            input: String::new(),
            scheme: WeaponSetScheme::default(),
            message: String::new(),
            error: false,
            ids: None,
            ids_tried: false,
            fetching: None,
        }
    }
}

impl Share {
    fn say(&mut self, error: bool, msg: impl Into<String>) {
        self.error = error;
        self.message = msg.into();
    }

    fn id_map(&mut self) -> Option<&IdMap> {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.ids_tried {
            self.ids_tried = true;
            let dir = DATA_DIR
                .get()
                .cloned()
                .unwrap_or_else(|| crate::DEFAULT_DATA_DIR.into());
            self.ids = std::fs::read_to_string(dir.join("data.json"))
                .ok()
                .and_then(|s| IdMap::from_data_json(&s).ok());
        }
        self.ids.as_ref()
    }

    /// Import pasted, fetched or opened text; the Share window shows the report or error.
    /// Called by `Command::Import`, so the UI and the agent API import the same way.
    pub fn import(
        &mut self,
        tree: &PassiveTree,
        alloc: &Allocation,
        text: &str,
    ) -> Result<(Imported, Report), String> {
        let scheme = self.scheme;
        let needs_ids = text.trim_start().starts_with('{');
        let ids = if needs_ids {
            self.id_map().cloned()
        } else {
            None
        };
        let r = import_text(tree, alloc, ids.as_ref(), scheme, text);
        match &r {
            Ok((_, report)) => self.say(false, report.summary()),
            Err(e) => self.say(true, e.clone()),
        }
        r
    }

    /// Draw the window if open; returns build text to import (run as `Command::Import`).
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        tree: &PassiveTree,
        alloc: &Allocation,
    ) -> Option<String> {
        if !self.open {
            return None;
        }
        let mut result = None;
        if let Some(rx) = &self.fetching {
            match rx.try_recv() {
                Ok(Ok(text)) => {
                    self.fetching = None;
                    result = Some(text);
                }
                Ok(Err(e)) => {
                    self.fetching = None;
                    self.say(true, e);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(_) => self.fetching = None,
            }
        }
        let mut open = self.open;
        egui::Window::new("Share builds")
            .open(&mut open)
            .constrain_to(crate::theme::below_toolbar(ctx))
            .default_width(460.0)
            .show(ctx, |ui| {
                if let Some(i) = self.body(ui, ctx, tree, alloc) {
                    result = Some(i);
                }
            });
        self.open = open;
        result
    }

    fn body(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        tree: &PassiveTree,
        alloc: &Allocation,
    ) -> Option<String> {
        let mut result = None;
        ui.label(RichText::new("Export").strong());
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut self.name);
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button("Copy share code")
                .on_hover_text("Path of Building compatible code")
                .clicked()
            {
                match export_code(tree, alloc, &self.name) {
                    Ok(code) => {
                        ctx.copy_text(code);
                        self.say(false, "Share code copied to the clipboard.");
                    }
                    Err(e) => self.say(true, e),
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                if ui.button("Save build…").clicked() {
                    self.save_build(tree, alloc);
                }
                if ui
                    .button("Export .build for the game")
                    .on_hover_text(format!(
                        "Default folder: Documents/My Games/Path of Exile 2/BuildPlanner\n\n{WEAPON_SET_NOTE}"
                    ))
                    .clicked()
                {
                    self.save_dot_build(tree, alloc);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("weapon_set numbering in .build:")
                .on_hover_text(WEAPON_SET_NOTE);
            for (s, label) in [
                (WeaponSetScheme::PobAllocMode, "1-3 (PoB)"),
                (WeaponSetScheme::GggZeroBased, "0-2 (GGG docs)"),
            ] {
                ui.selectable_value(&mut self.scheme, s, label)
                    .on_hover_text(WEAPON_SET_NOTE);
            }
        });
        ui.separator();
        ui.label(RichText::new("Import").strong());
        ui.label("Paste a share code, a .build, or a link (pobb.in, pob.codes, poe.ninja, Maxroll, poe2db):");
        ui.add(
            egui::TextEdit::multiline(&mut self.input)
                .desired_rows(4)
                .desired_width(f32::INFINITY),
        );
        ui.horizontal_wrapped(|ui| {
            let busy = self.fetching.is_some();
            if ui
                .add_enabled(
                    !busy && !self.input.trim().is_empty(),
                    egui::Button::new("Import"),
                )
                .clicked()
            {
                let text = self.input.trim().to_owned();
                if is_link(&text) {
                    self.start_fetch(&text);
                } else {
                    result = Some(text);
                }
            }
            if busy {
                ui.spinner();
            }
            #[cfg(not(target_arch = "wasm32"))]
            if ui.button("Open file…").clicked()
                && let Some(i) = self.open_file()
            {
                result = Some(i);
            }
        });
        if !self.message.is_empty() {
            let color = if self.error {
                egui::Color32::LIGHT_RED
            } else {
                egui::Color32::LIGHT_GREEN
            };
            ui.add(egui::Label::new(RichText::new(&self.message).color(color)).wrap());
        }
        result
    }

    fn start_fetch(&mut self, link: &str) {
        match fetch_link(link) {
            Ok(rx) => {
                self.fetching = Some(rx);
                self.say(false, "Fetching…");
            }
            Err(e) => self.say(true, e),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_build(&mut self, tree: &PassiveTree, alloc: &Allocation) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("{}.txt", self.name))
            .add_filter("Ariadne build (share code)", &["txt", "ariadne"])
            .save_file()
        else {
            return;
        };
        let r = export_code(tree, alloc, &self.name)
            .and_then(|c| std::fs::write(&path, c).map_err(|e| e.to_string()));
        match r {
            Ok(()) => self.say(false, format!("Saved {}", path.display())),
            Err(e) => self.say(true, e),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn save_dot_build(&mut self, tree: &PassiveTree, alloc: &Allocation) {
        let dir = default_build_dir();
        let _ = std::fs::create_dir_all(&dir);
        let Some(path) = rfd::FileDialog::new()
            .set_directory(&dir)
            .set_file_name(format!("{}.build", self.name))
            .add_filter("PoE2 build", &["build"])
            .save_file()
        else {
            return;
        };
        let scheme = self.scheme;
        let name = self.name.clone();
        let Some(ids) = self.id_map() else {
            self.say(
                true,
                "Needs the GGG data.json (data/upstream/poe2-skilltree-export).",
            );
            return;
        };
        let r = export_dot_build(tree, alloc, ids, &name, scheme).and_then(|(json, missing)| {
            std::fs::write(&path, json).map_err(|e| e.to_string())?;
            Ok(missing)
        });
        match r {
            Ok(0) => self.say(false, format!("Saved {}", path.display())),
            Ok(m) => self.say(
                false,
                format!(
                    "Saved {} ({m} nodes without a game id skipped)",
                    path.display()
                ),
            ),
            Err(e) => self.say(true, e),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_file(&mut self) -> Option<String> {
        let path = rfd::FileDialog::new()
            .set_directory(default_build_dir())
            .add_filter("Builds", &["txt", "ariadne", "build", "xml", "json"])
            .pick_file()?;
        match std::fs::read_to_string(&path) {
            Ok(text) => Some(text),
            Err(e) => {
                self.say(true, format!("{}: {e}", path.display()));
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tree_data::{GggExportSource, TreeSource};

    type Sig = (
        u32,
        Option<String>,
        BTreeMap<u32, Vec<u8>>,
        Vec<(u32, Attribute)>,
    );

    fn real_tree() -> Option<(PassiveTree, IdMap)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../data/upstream/poe2-skilltree-export");
        let json = std::fs::read_to_string(dir.join("data.json")).ok()?;
        let tree = tree_data::load(&GggExportSource { dir } as &dyn TreeSource).ok()?;
        Some((tree, IdMap::from_data_json(&json).ok()?))
    }

    fn signature(tree: &PassiveTree, a: &Allocation) -> Sig {
        let nodes = a
            .iter()
            .map(|n| {
                let mut v: Vec<u8> = a.weapon_sets_of(n).collect();
                if a.is_global(n) {
                    v.insert(0, 0);
                }
                (tree.node(n).id, v)
            })
            .collect();
        let attrs = a
            .attributes()
            .map(|(n, at)| (tree.node(n).id, at))
            .collect();
        (a.class(), a.ascendancy().map(str::to_owned), nodes, attrs)
    }

    #[test]
    fn round_trip_pob_code_and_dot_build() {
        let Some((tree, ids)) = real_tree() else {
            eprintln!("skipped: GGG export not present");
            return;
        };
        let class = tree.class_starts().into_iter().map(|(c, _)| c).find(|&c| {
            tree.classes
                .get(c as usize)
                .is_some_and(|d| !d.ascendancies.is_empty())
        });
        let mut a = Allocation::for_class(&tree, class.unwrap()).unwrap();
        let asc = tree.classes[a.class() as usize].ascendancies[0].id.clone();
        assert!(a.set_ascendancy(&tree, Some(&asc)));
        // Grow the allocation by walking outward from the start.
        let mut frontier = vec![a.start()];
        let mut targets = Vec::new();
        let mut seen: HashSet<NodeIdx> = frontier.iter().copied().collect();
        while let Some(n) = frontier.pop() {
            for &m in tree.neighbors(n) {
                if targets.len() < 25 && tree.node(m).ascendancy.is_none() && seen.insert(m) {
                    targets.push(m);
                    frontier.insert(0, m);
                }
            }
        }
        for &t in &targets {
            let _ = a.try_allocate(&tree, t);
        }
        a.set_mode(AllocMode::WeaponSet(1));
        let ext = (0..tree.nodes.len() as u32).find(|&i| {
            tree.node(i).ascendancy.is_none()
                && !a.is_allocated(i)
                && a.path_to(&tree, i).is_some_and(|p| p.len() == 1)
        });
        assert!(a.try_allocate(&tree, ext.unwrap()).is_ok());
        a.set_mode(AllocMode::Global);
        let attr_node = a.iter().find(|&n| tree.node(n).flags.attribute);
        if let Some(attr) = attr_node {
            a.set_attribute(&tree, attr, Attribute::Intelligence);
        }
        assert!(a.len() > 5, "test build should be non-trivial");

        let code = export_code(&tree, &a, "t").unwrap();
        let blank = Allocation::for_class(&tree, 0).unwrap();
        let (imp, report) =
            import_text(&tree, &blank, None, WeaponSetScheme::default(), &code).unwrap();
        assert!(
            report.missing.is_empty() && report.unreachable == 0,
            "{report:?}"
        );
        assert_eq!(signature(&tree, &a), signature(&tree, &imp.alloc));

        let (json, missing) =
            export_dot_build(&tree, &a, &ids, "t", WeaponSetScheme::default()).unwrap();
        assert_eq!(missing, 0);
        let (imp, report) =
            import_text(&tree, &blank, Some(&ids), WeaponSetScheme::default(), &json).unwrap();
        assert!(report.unreachable == 0, "{report:?}");
        assert_eq!(signature(&tree, &a), signature(&tree, &imp.alloc));
    }

    #[test]
    fn unknown_nodes_are_reported_not_fatal() {
        let Some((tree, _)) = real_tree() else { return };
        let blank = Allocation::for_class(&tree, 0).unwrap();
        let spec = PobSpec {
            nodes: vec![4_000_000_001],
            ..Default::default()
        };
        let code = PobBuild::from_spec(spec).to_code().unwrap();
        let (_, r) = import_text(&tree, &blank, None, WeaponSetScheme::default(), &code).unwrap();
        assert_eq!(r.missing, vec!["4000000001".to_owned()]);
    }

    #[test]
    fn share_links() {
        for (link, raw) in [
            ("https://pobb.in/abc/", "https://pobb.in/pob/abc"),
            ("https://pob.codes/b/xyz", "https://api.pob.codes/xyz/raw"),
            (
                "https://poe.ninja/poe2/pob/1f",
                "https://poe.ninja/poe2/pob/raw/1f",
            ),
            (
                "https://maxroll.gg/poe2/pob/k1",
                "https://maxroll.gg/poe2/api/pob/k1",
            ),
            ("https://poe2db.tw/pob/q", "https://poe2db.tw/pob/q/raw"),
            (
                "pob2://poeninja/overview/code?account=A-1&name=B",
                "https://poe.ninja/poe2/pob/raw/overview/code?account=A-1&name=B",
            ),
        ] {
            assert_eq!(raw_url(link).as_deref(), Some(raw));
        }
        assert!(raw_url("https://evil.example/abc").is_none());
        assert!(raw_url("https://poe.ninja/poe2/builds/x/character/a/b").is_none());
    }

    /// The shape PoB2 writes: released-only ascendancy index, weapon-set nodes also in `nodes`,
    /// attribute choices inside `<Overrides>`.
    #[test]
    fn imports_a_genuine_pob2_spec() {
        let Some((tree, _)) = real_tree() else { return };
        let blank = Allocation::for_class(&tree, 0).unwrap();
        let xml = r#"<PathOfBuilding2><Tree activeSpec="1"><Spec ascendClassId="2" ascendancyInternalId="Ranger3" classId="2" nodes="1140,1583,13828,15507,18882,21280,28268,29941,30047,48401,50459,61104,61312"><WeaponSet1 nodes="61104"/><Overrides><AttributeOverride dexNodes="1140" intNodes="" strNodes="15507,18882"/></Overrides></Spec></Tree></PathOfBuilding2>"#;
        let (imp, report) =
            import_text(&tree, &blank, None, WeaponSetScheme::default(), xml).unwrap();
        assert!(
            report.missing.is_empty() && report.unreachable == 0,
            "{report:?}"
        );
        let a = &imp.alloc;
        let at = |id| tree.idx_of(id).unwrap();
        assert_eq!(a.ascendancy(), Some("Ranger3"));
        assert!(!a.is_global(at(61104)));
        assert_eq!(a.weapon_sets_of(at(61104)).collect::<Vec<_>>(), [1]);
        assert_eq!(a.attribute(at(1140)), Some(Attribute::Dexterity));
    }
}
