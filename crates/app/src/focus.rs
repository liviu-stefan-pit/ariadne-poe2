//! Focus mode: fade or hide nodes the user will never use.
//!
//! The result is one flag byte per node ([`Focus::look`]) that the tree view
//! reads while painting and hit testing. Allocated nodes are always shown by
//! the view, and pathing ignores all of this.

use std::collections::HashMap;

use tree_data::{NodeIdx, NodeKind, PassiveTree};

use crate::command::Command;
use crate::presets::{self, Preset};
use crate::rules::{self, ALL_KINDS, KEYSTONE, NOTABLE, Rule, RuleSpec, SMALL};
use crate::search::{Search, SearchIndex};

/// Drawn dim.
pub const FADED: u8 = 1;
/// Not drawn and not hoverable.
pub const HIDDEN: u8 = 2;
/// Drawn only slightly dim (search non-matches).
pub const SOFT: u8 = 4;

/// Tags: (label, keywords matched in lowercase node text).
pub const TAGS: &[(&str, &[&str])] = &[
    ("Minion", &["minion", "companion", "spectre", "reviv"]),
    ("Fire", &["fire", "ignite", "burn"]),
    ("Cold", &["cold", "freeze", "chill", "frozen"]),
    ("Lightning", &["lightning", "shock"]),
    ("Chaos", &["chaos", "poison"]),
    ("Physical", &["physical", "bleed"]),
    ("Crit", &["critical"]),
    ("Attack", &["attack", "melee", "projectile"]),
    ("Spell", &["spell", "cast"]),
    ("Life", &["life"]),
    ("Mana", &["mana"]),
    ("Energy Shield", &["energy shield"]),
    ("Evasion", &["evasion"]),
    ("Armour", &["armour"]),
];

/// Bitmask of the [`TAGS`] present in already-lowercased text.
pub fn tags_of(text: &str) -> u32 {
    let mut mask = 0;
    for (i, (_, words)) in TAGS.iter().enumerate() {
        if words.iter().any(|w| text.contains(w)) {
            mask |= 1 << i;
        }
    }
    mask
}

/// What the tree view needs per frame, rebuilt only when filters or search change.
#[derive(Default)]
pub struct Look {
    /// Per node: [`FADED`], [`HIDDEN`].
    pub nodes: Vec<u8>,
    /// Per edge: [`FADED`] / [`HIDDEN`] if either endpoint has it.
    pub edges: Vec<u8>,
    /// Search hits that are not hidden (drawn with a ring).
    pub rings: Vec<NodeIdx>,
    /// Draw hidden nodes as faint ghosts that can be hovered and clicked.
    pub show_hidden: bool,
}

pub struct Focus {
    hidden: Vec<bool>,
    hidden_count: usize,
    tags: u32,
    /// Tag filter hides non-matching nodes instead of fading them.
    hide_by_tag: bool,
    /// Fade everything that does not match the current search.
    fade_search: bool,
    group_of: Vec<usize>,
    groups: Vec<Vec<NodeIdx>>,
    matched: Vec<bool>,
    pub look: Look,
    /// Bumped on every change worth saving (autosave watches it; the Filters panel edits
    /// rules without going through `Command`).
    pub rev: u64,
    dirty: bool,
    search_version: u64,
    rules: Vec<Rule>,
    /// Union of enabled rules per node ([`FADED`] / [`HIDDEN`] bits).
    rule_flags: Vec<u8>,
    /// Per node: which rule scope it belongs to (0 = never matched).
    kind_bit: Vec<u8>,
    pub panel_open: bool,
    message: String,
    preset_name: String,
    load_path: String,
    saved: Vec<String>,
}

impl Focus {
    pub fn new(tree: &PassiveTree) -> Self {
        let by_id: HashMap<u32, usize> = tree
            .groups
            .iter()
            .enumerate()
            .map(|(i, g)| (g.id, i))
            .collect();
        let n = tree.nodes.len();
        Self {
            hidden: vec![false; n],
            hidden_count: 0,
            tags: 0,
            hide_by_tag: false,
            fade_search: true,
            group_of: tree
                .nodes
                .iter()
                .map(|nd| by_id.get(&nd.group).copied().unwrap_or(usize::MAX))
                .collect(),
            groups: tree.groups.iter().map(|g| g.nodes.clone()).collect(),
            matched: vec![false; n],
            look: Look {
                nodes: vec![0; n],
                edges: vec![0; tree.edges.len()],
                rings: Vec::new(),
                show_hidden: false,
            },
            rev: 0,
            dirty: true,
            search_version: u64::MAX,
            rules: Vec::new(),
            rule_flags: vec![0; n],
            kind_bit: tree
                .nodes
                .iter()
                .map(|nd| match nd.kind() {
                    NodeKind::Normal | NodeKind::Attribute | NodeKind::AscendancyNormal => SMALL,
                    NodeKind::Notable | NodeKind::AscendancyNotable | NodeKind::JewelSocket => {
                        NOTABLE
                    }
                    NodeKind::Keystone => KEYSTONE,
                    _ => 0,
                })
                .collect(),
            panel_open: false,
            message: String::new(),
            preset_name: String::new(),
            load_path: String::new(),
            saved: list_saved(),
        }
    }

    /// Tag filter (bit `i` = `TAGS[i]`); `hide` hides non-matches instead of fading them.
    pub fn set_tags(&mut self, mask: u32, hide: bool) {
        self.rev += 1;
        self.tags = mask & ((1 << TAGS.len()) - 1);
        self.hide_by_tag = hide;
        self.dirty = true;
    }

    /// Current tag filter: (mask, hide instead of fade). Used by the agent API.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn tags(&self) -> (u32, bool) {
        (self.tags, self.hide_by_tag)
    }

    pub fn fade_search(&self) -> bool {
        self.fade_search
    }

    pub fn set_fade_search(&mut self, on: bool) {
        self.rev += 1;
        self.fade_search = on;
        self.dirty = true;
    }

    /// Hide or unhide a node, or its whole group.
    pub fn set_hidden(&mut self, n: NodeIdx, whole_group: bool, target: bool) {
        self.rev += 1;
        let g = self.group_of[n as usize];
        let members: &[NodeIdx] = if whole_group && g != usize::MAX {
            &self.groups[g]
        } else {
            std::slice::from_ref(&n)
        };
        for &m in members {
            if self.hidden[m as usize] != target {
                self.hidden[m as usize] = target;
                if target {
                    self.hidden_count += 1;
                } else {
                    self.hidden_count -= 1;
                }
            }
        }
        self.dirty = true;
    }

    pub fn is_manually_hidden(&self, n: NodeIdx) -> bool {
        self.hidden[n as usize]
    }

    pub fn hidden_count(&self) -> usize {
        self.hidden_count
    }

    pub fn clear_hidden(&mut self) {
        self.rev += 1;
        self.hidden.iter_mut().for_each(|h| *h = false);
        self.hidden_count = 0;
        self.dirty = true;
    }

    /// Recompute `look` if anything changed since the last call.
    pub fn update(&mut self, tree: &PassiveTree, search: &Search, index: &SearchIndex) {
        if !self.dirty && self.search_version == search.version {
            return;
        }
        self.search_version = search.version;
        self.dirty = false;
        self.matched.iter_mut().for_each(|m| *m = false);
        for &i in &search.results {
            self.matched[i as usize] = true;
        }
        let searching = search.is_active();
        self.look.rings.clear();
        for i in 0..self.look.nodes.len() {
            let mut f = 0;
            let rf = self.rule_flags[i];
            if self.hidden[i] || rf & HIDDEN != 0 {
                f = HIDDEN;
            } else if rf & FADED != 0 {
                f = FADED;
            } else if self.tags != 0 && index.tags(i as NodeIdx) & self.tags == 0 {
                f = if self.hide_by_tag { HIDDEN } else { FADED };
            } else if searching && self.fade_search && !self.matched[i] {
                f = SOFT;
            }
            if self.matched[i] && f & HIDDEN == 0 {
                self.look.rings.push(i as NodeIdx);
            }
            self.look.nodes[i] = f;
        }
        for (e, out) in tree.edges.iter().zip(&mut self.look.edges) {
            *out = (self.look.nodes[e.a as usize] | self.look.nodes[e.b as usize])
                & (FADED | HIDDEN | SOFT);
        }
    }

    /// Re-evaluate one rule against all nodes (only when its text or scope changed).
    fn eval_rule(&mut self, i: usize, index: &SearchIndex) {
        let Self {
            rules, kind_bit, ..
        } = self;
        let rule = &mut rules[i];
        rule.hits = match &rule.expr {
            Ok(e) => (0..kind_bit.len())
                .filter(|&n| kind_bit[n] & rule.scope != 0 && e.eval(index.hay(n as NodeIdx)))
                .count(),
            Err(_) => 0,
        };
    }

    /// Rebuild the per-node union of enabled rules.
    fn rebuild_rule_flags(&mut self, index: &SearchIndex) {
        self.rev += 1;
        self.rule_flags.iter_mut().for_each(|f| *f = 0);
        for r in self.rules.iter().filter(|r| r.enabled) {
            let Ok(e) = &r.expr else { continue };
            let bit = if r.fade { FADED } else { HIDDEN };
            for n in 0..self.kind_bit.len() {
                if self.kind_bit[n] & r.scope != 0 && e.eval(index.hay(n as NodeIdx)) {
                    self.rule_flags[n] |= bit;
                }
            }
        }
        self.dirty = true;
    }

    fn rules_changed(&mut self, index: &SearchIndex, changed: Option<usize>) {
        if let Some(i) = changed {
            self.eval_rule(i, index);
        }
        self.rebuild_rule_flags(index);
    }

    pub fn to_preset(&self, tree: &PassiveTree, name: &str) -> Preset {
        Preset {
            name: name.to_owned(),
            rules: self.rules.iter().map(RuleSpec::from_rule).collect(),
            hidden: (0..self.hidden.len())
                .filter(|&i| self.hidden[i])
                .map(|i| tree.nodes[i].id)
                .collect(),
            tags: TAGS
                .iter()
                .enumerate()
                .filter(|(i, _)| self.tags & (1 << i) != 0)
                .map(|(_, t)| t.0.to_owned())
                .collect(),
            hide_by_tag: self.hide_by_tag,
        }
    }

    /// Load saved filters (session restore). Returns how many hidden nodes no longer exist.
    pub fn import(&mut self, tree: &PassiveTree, index: &SearchIndex, p: &Preset) -> usize {
        let missing = p
            .hidden
            .iter()
            .filter(|&&id| tree.idx_of(id).is_none())
            .count();
        self.apply_preset(tree, index, p);
        self.message.clear();
        missing
    }

    fn apply_preset(&mut self, tree: &PassiveTree, index: &SearchIndex, p: &Preset) {
        self.rules = p.rules.iter().map(RuleSpec::to_rule).collect();
        for i in 0..self.rules.len() {
            self.eval_rule(i, index);
        }
        self.hidden.iter_mut().for_each(|h| *h = false);
        let mut missing = Vec::new();
        for &id in &p.hidden {
            match tree.idx_of(id) {
                Some(i) => self.hidden[i as usize] = true,
                None => missing.push(id),
            }
        }
        self.hidden_count = self.hidden.iter().filter(|h| **h).count();
        self.tags = TAGS
            .iter()
            .enumerate()
            .filter(|(_, t)| p.tags.iter().any(|n| n == t.0))
            .fold(0, |m, (i, _)| m | 1 << i);
        self.hide_by_tag = p.hide_by_tag;
        self.message = if missing.is_empty() {
            format!("Loaded \"{}\"", p.name)
        } else {
            format!(
                "Loaded \"{}\"; {} hidden node(s) no longer exist: {:?}",
                p.name,
                missing.len(),
                missing
            )
        };
        self.rebuild_rule_flags(index);
    }

    /// Left panel with hide rules and presets (shown via the toolbar's Filters button).
    pub fn side_panel(&mut self, ui: &mut egui::Ui, tree: &PassiveTree, index: &SearchIndex) {
        if !self.panel_open {
            return;
        }
        egui::Panel::left("filters").default_size(340.0).show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Hide rules");
                ui.label(
                    egui::RichText::new("Words match node name and stats. Combine with AND, OR, NOT and ( ). Example: mana AND NOT regeneration")
                        .weak()
                        .small(),
                );
                let mut remove = None;
                let mut changed = None;
                let mut toggled = false;
                for (i, r) in self.rules.iter_mut().enumerate() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        toggled |= ui.checkbox(&mut r.enabled, "").changed();
                        let edit = egui::TextEdit::singleline(&mut r.text).desired_width(200.0).hint_text("flask OR charm");
                        if ui.add(edit).changed() {
                            r.expr = rules::parse(&r.text);
                            changed = Some(i);
                        }
                        if ui.small_button("x").on_hover_text("Delete rule").clicked() {
                            remove = Some(i);
                        }
                    });
                    ui.horizontal(|ui| {
                        for (bit, name) in [(SMALL, "Small"), (NOTABLE, "Notable"), (KEYSTONE, "Keystone")] {
                            let mut on = r.scope & bit != 0;
                            if ui.selectable_label(on, name).clicked() {
                                on = !on;
                                r.scope = if on { r.scope | bit } else { r.scope & !bit };
                                changed = Some(i);
                            }
                        }
                        toggled |= ui.checkbox(&mut r.fade, "Fade").on_hover_text("Fade instead of hide").changed();
                    });
                    match &r.expr {
                        Err(e) => ui.colored_label(egui::Color32::LIGHT_RED, e),
                        Ok(_) => ui.label(egui::RichText::new(format!("{} node(s)", r.hits)).weak()),
                    };
                }
                if let Some(i) = remove {
                    self.rules.remove(i);
                    self.rules_changed(index, None);
                } else if let Some(i) = changed {
                    self.rules_changed(index, Some(i));
                } else if toggled {
                    self.rules_changed(index, None);
                }
                if ui.button("+ Add rule").clicked() {
                    self.rules.push(Rule::new("", true, false, ALL_KINDS));
                    self.rev += 1;
                }
                ui.separator();
                ui.label(format!("Manually hidden nodes: {} (Alt+click a node)", self.hidden_count));
                ui.label(egui::RichText::new("Allocated nodes are never hidden; they get an outline.").weak().small());

                ui.add_space(8.0);
                ui.heading("Presets");
                let mut load: Option<Preset> = None;
                for p in presets::builtins() {
                    if ui.button(&p.name).clicked() {
                        load = Some(p);
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    if !self.saved.is_empty() {
                        ui.label(egui::RichText::new("Saved").weak());
                    }
                    for path in &self.saved {
                        let label = std::path::Path::new(path).file_name().map_or_else(String::new, |n| n.to_string_lossy().replace(presets::EXT, ""));
                        if ui.button(label).clicked() {
                            match presets::files::load(std::path::Path::new(path)) {
                                Ok(p) => load = Some(p),
                                Err(e) => self.message = format!("Load failed: {e}"),
                            }
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.preset_name).desired_width(170.0).hint_text("preset name"));
                        if ui.add_enabled(!self.preset_name.trim().is_empty(), egui::Button::new("Save")).clicked() {
                            let p = self.to_preset(tree, self.preset_name.trim());
                            self.message = match presets::files::save(&p) {
                                Ok(path) => format!("Saved {}", path.display()),
                                Err(e) => format!("Save failed: {e}"),
                            };
                            self.saved = list_saved();
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.load_path).desired_width(170.0).hint_text("path to .ariadne-filter.json"));
                        if ui.add_enabled(!self.load_path.trim().is_empty(), egui::Button::new("Load")).clicked() {
                            match presets::files::load(std::path::Path::new(self.load_path.trim())) {
                                Ok(p) => load = Some(p),
                                Err(e) => self.message = format!("Load failed: {e}"),
                            }
                        }
                    });
                }
                if let Some(p) = load {
                    self.apply_preset(tree, index, &p);
                }
                if !self.message.is_empty() {
                    ui.label(egui::RichText::new(&self.message).small());
                }
            });
        });
    }

    /// Focus-mode controls for the toolbar. Planner actions go to `cmds`.
    pub fn ui(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Command>) {
        let mut fade = self.fade_search;
        if ui.checkbox(&mut fade, "Fade non-matches").changed() {
            cmds.push(Command::SetFadeSearch(fade));
        }
        let label = if self.tags == 0 {
            "Tags".to_owned()
        } else {
            format!("Tags ({})", self.tags.count_ones())
        };
        let (tags, hide) = (self.tags, self.hide_by_tag);
        ui.menu_button(label, |ui| {
            for (i, (name, _)) in TAGS.iter().enumerate() {
                let mut on = tags & (1 << i) != 0;
                if ui.checkbox(&mut on, *name).changed() {
                    cmds.push(Command::SetTags {
                        mask: tags ^ (1 << i),
                        hide,
                    });
                }
            }
            ui.separator();
            let mut h = hide;
            if ui.checkbox(&mut h, "Hide instead of fade").changed() {
                cmds.push(Command::SetTags {
                    mask: tags,
                    hide: h,
                });
            }
            if ui.button("Clear tags").clicked() {
                cmds.push(Command::SetTags { mask: 0, hide });
            }
        });
        // Opening the Filters panel is a view toggle, not a planner action.
        ui.toggle_value(&mut self.panel_open, "Filters");
        let mut show = self.look.show_hidden;
        if ui
            .checkbox(&mut show, "Show hidden")
            .on_hover_text("Draw hidden nodes as ghosts so they can be unhidden (H)")
            .changed()
        {
            cmds.push(Command::SetShowHidden(show));
        }
        let hidden = format!("Unhide all ({})", self.hidden_count);
        if ui
            .add_enabled(self.hidden_count > 0, egui::Button::new(hidden))
            .clicked()
        {
            cmds.push(Command::UnhideAll);
        }
    }
}

/// Saved preset paths (newest first); empty on the web.
fn list_saved() -> Vec<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        presets::files::list()
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect()
    }
    #[cfg(target_arch = "wasm32")]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_derive_from_keywords() {
        let m = tags_of("minions deal 10% increased cold damage\n+8 to energy shield");
        let has = |name: &str| m & (1 << TAGS.iter().position(|t| t.0 == name).unwrap()) != 0;
        assert!(has("Minion") && has("Cold") && has("Energy Shield"));
        assert!(!has("Fire") && !has("Evasion"));
    }
}
