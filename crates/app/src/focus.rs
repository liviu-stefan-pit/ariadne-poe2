//! Focus mode: fade or hide nodes the user will never use.
//!
//! The result is one flag byte per node ([`Focus::look`]) that the tree view
//! reads while painting and hit testing. Allocated nodes are always shown by
//! the view, and pathing ignores all of this.

use std::collections::HashMap;

use tree_data::{NodeIdx, PassiveTree};

use crate::search::{Search, SearchIndex};

/// Drawn dim.
pub const FADED: u8 = 1;
/// Not drawn and not hoverable.
pub const HIDDEN: u8 = 2;

/// Theme tags: (label, keywords matched in lowercase node text).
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
    dirty: bool,
    search_version: u64,
}

impl Focus {
    pub fn new(tree: &PassiveTree) -> Self {
        let by_id: HashMap<u32, usize> = tree.groups.iter().enumerate().map(|(i, g)| (g.id, i)).collect();
        let n = tree.nodes.len();
        Self {
            hidden: vec![false; n],
            hidden_count: 0,
            tags: 0,
            hide_by_tag: false,
            fade_search: true,
            group_of: tree.nodes.iter().map(|nd| by_id.get(&nd.group).copied().unwrap_or(usize::MAX)).collect(),
            groups: tree.groups.iter().map(|g| g.nodes.clone()).collect(),
            matched: vec![false; n],
            look: Look { nodes: vec![0; n], edges: vec![0; tree.edges.len()], rings: Vec::new() },
            dirty: true,
            search_version: u64::MAX,
        }
    }

    /// Hide a node (or its whole group); if it is already hidden, unhide.
    pub fn toggle_hidden(&mut self, n: NodeIdx, whole_group: bool) {
        let target = !self.hidden[n as usize];
        let g = self.group_of[n as usize];
        let members: &[NodeIdx] = if whole_group && g != usize::MAX { &self.groups[g] } else { std::slice::from_ref(&n) };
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

    pub fn clear_hidden(&mut self) {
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
            if self.hidden[i] {
                f = HIDDEN;
            } else if self.tags != 0 && index.tags(i as NodeIdx) & self.tags == 0 {
                f = if self.hide_by_tag { HIDDEN } else { FADED };
            } else if searching && self.fade_search && !self.matched[i] {
                f = FADED;
            }
            if self.matched[i] && f & HIDDEN == 0 {
                self.look.rings.push(i as NodeIdx);
            }
            self.look.nodes[i] = f;
        }
        for (e, out) in tree.edges.iter().zip(&mut self.look.edges) {
            *out = (self.look.nodes[e.a as usize] | self.look.nodes[e.b as usize]) & (FADED | HIDDEN);
        }
    }

    /// Focus-mode controls for the toolbar.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        changed |= ui.checkbox(&mut self.fade_search, "Fade non-matches").changed();
        let label = if self.tags == 0 { "Themes".to_owned() } else { format!("Themes ({})", self.tags.count_ones()) };
        ui.menu_button(label, |ui| {
            for (i, (name, _)) in TAGS.iter().enumerate() {
                let mut on = self.tags & (1 << i) != 0;
                if ui.checkbox(&mut on, *name).changed() {
                    self.tags ^= 1 << i;
                    changed = true;
                }
            }
            ui.separator();
            changed |= ui.checkbox(&mut self.hide_by_tag, "Hide instead of fade").changed();
            if ui.button("Clear themes").clicked() {
                self.tags = 0;
                changed = true;
            }
        });
        let hidden = format!("Unhide all ({})", self.hidden_count);
        if ui.add_enabled(self.hidden_count > 0, egui::Button::new(hidden)).clicked() {
            self.clear_hidden();
        }
        ui.label(egui::RichText::new("Alt+click hides a node, Alt+Shift+click its group").weak().small());
        self.dirty |= changed;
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
