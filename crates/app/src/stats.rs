//! Stats panel and hover stat change.
//!
//! Node stat text is parsed once at startup into interned template ids
//! ([`tree_data::stats`]). Totals are a flat `Vec<f64>` indexed by template id,
//! rebuilt only when the allocation (or active weapon set) changes. The hover
//! delta is computed once per hovered-node change by the caller and cached here.

use std::collections::{BTreeMap, HashMap};

use egui::{Color32, RichText};
use planner_core::{AllocMode, Allocation};
use tree_data::stats::{StatKey, format_stat, parse_stat};
use tree_data::{NodeIdx, PassiveTree};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    Attributes,
    Offence,
    Defence,
    Other,
}

const GROUPS: [(Group, &str); 4] = [
    (Group::Attributes, "Attributes"),
    (Group::Offence, "Offence"),
    (Group::Defence, "Defence"),
    (Group::Other, "Other"),
];

fn classify(key: &str) -> Group {
    let k = key.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| k.contains(w));
    if has(&["strength", "dexterity", "intelligence", "attribute"]) {
        Group::Attributes
    } else if has(&[
        "armour",
        "evasion",
        "energy shield",
        "resistance",
        "block",
        "life",
        "mana",
        "ward",
        "stun",
        "recoup",
        "thorns",
        "deflect",
        "suppress",
        "regenerat",
        "flask",
        "charm",
        "taken",
    ]) {
        Group::Defence
    } else if has(&[
        "damage",
        "critical",
        "attack",
        "cast",
        "accuracy",
        "penetrat",
        "projectile",
        "area of effect",
        "speed",
        "ignite",
        "freeze",
        "shock",
        "chill",
        "buildup",
        "minion",
        "skill",
        "duration",
        "pierce",
    ]) {
        Group::Offence
    } else {
        Group::Other
    }
}

/// Per-tree, immutable: node stats as interned (template id, value) pairs.
pub struct StatIndex {
    keys: Vec<StatKey>,
    groups: Vec<Group>,
    /// Lines with no number: counted, not summed.
    literal: Vec<bool>,
    node_stats: Vec<Vec<(u32, f64)>>,
    /// Template ids of the "+# to any Attribute" lines.
    any_attr: Vec<bool>,
    /// Template id of "+# to <attribute>" per [`Attribute`] (Str, Dex, Int).
    attr_ids: [u32; 3],
}

impl StatIndex {
    pub fn new(tree: &PassiveTree) -> Self {
        let mut ids: HashMap<StatKey, u32> = HashMap::new();
        let mut keys = Vec::new();
        let mut literal = Vec::new();
        let mut node_stats = Vec::with_capacity(tree.nodes.len());
        for node in &tree.nodes {
            let mut v = Vec::with_capacity(node.stats.len());
            for line in &node.stats {
                let p = parse_stat(line);
                let id = *ids.entry(p.key.clone()).or_insert_with(|| {
                    keys.push(p.key.clone());
                    literal.push(p.value.is_none());
                    (keys.len() - 1) as u32
                });
                v.push((id, p.value.unwrap_or(1.0)));
            }
            node_stats.push(v);
        }
        let mut attr_ids = [0u32; 3];
        for (slot, name) in attr_ids
            .iter_mut()
            .zip(["Strength", "Dexterity", "Intelligence"])
        {
            let key = parse_stat(&format!("+5 to {name}")).key;
            *slot = *ids.entry(key.clone()).or_insert_with(|| {
                keys.push(key);
                literal.push(false);
                (keys.len() - 1) as u32
            });
        }
        let any_attr = keys
            .iter()
            .map(|k| k.to_ascii_lowercase().contains("to any attribute"))
            .collect();
        let groups = keys.iter().map(|k| classify(k)).collect();
        Self {
            keys,
            groups,
            literal,
            node_stats,
            any_attr,
            attr_ids,
        }
    }

    fn display(&self, id: u32, value: f64) -> String {
        let key = &self.keys[id as usize];
        if self.literal[id as usize] {
            if value > 1.5 {
                format!("{key}  ×{}", value.round())
            } else {
                key.clone()
            }
        } else {
            format_stat(key, value)
        }
    }
}

/// Cached hover change: display text and gain/loss flag of each line.
#[derive(Default)]
pub struct Delta {
    pub lines: Vec<(String, bool)>, // (text, is_gain)
}

pub struct StatsPanel {
    pub open: bool,
    query: String,
    index: StatIndex,
    totals: Vec<f64>,
    built_for: Option<(u64, AllocMode)>,
    active: AllocMode,
    pub delta: Delta,
}

impl StatsPanel {
    pub fn new(tree: &PassiveTree) -> Self {
        let index = StatIndex::new(tree);
        let n = index.keys.len();
        Self {
            open: false,
            query: String::new(),
            index,
            totals: vec![0.0; n],
            built_for: None,
            active: AllocMode::Global,
            delta: Delta::default(),
        }
    }

    /// Re-sum totals if the allocation version or active weapon set changed.
    pub fn update(&mut self, alloc: &Allocation, version: u64) {
        let key = (version, alloc.mode());
        if self.built_for == Some(key) {
            return;
        }
        self.built_for = Some(key);
        self.active = alloc.mode();
        self.totals.fill(0.0);
        for n in alloc.iter().filter(|&n| alloc.is_active(n)) {
            for &(id, v) in &self.index.node_stats[n as usize] {
                let id = match alloc.attribute(n) {
                    Some(a) if self.index.any_attr[id as usize] => self.index.attr_ids[a as usize],
                    _ => id,
                };
                self.totals[id as usize] += v;
            }
        }
    }

    /// Cache the stat change of `nodes` (`gain` = allocating, else refunding).
    /// Call once per hovered-node or allocation change.
    pub fn set_delta(&mut self, nodes: &[NodeIdx], gain: bool) {
        let mut sum: BTreeMap<u32, f64> = BTreeMap::new();
        for &n in nodes {
            for &(id, v) in &self.index.node_stats[n as usize] {
                *sum.entry(id).or_default() += v;
            }
        }
        // Stat text carries its own sign ("+10 to Dexterity"), so gains get
        // no marker (was "+ +10"); refunds keep a minus marker.
        let mark = if gain { "" } else { "− " };
        let mut lines: Vec<(String, bool)> = sum
            .into_iter()
            .map(|(id, v)| (format!("{mark}{}", self.index.display(id, v)), gain))
            .collect();
        lines.sort();
        self.delta = Delta { lines };
    }

    /// Totals as display lines grouped like the Stats panel: (group title, sorted lines).
    /// Call [`Self::update`] first. Used by the agent API.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn total_lines(&self) -> Vec<(&'static str, Vec<String>)> {
        GROUPS
            .iter()
            .filter_map(|&(group, title)| {
                let mut rows: Vec<String> = (0..self.index.keys.len() as u32)
                    .filter(|&id| {
                        self.index.groups[id as usize] == group && self.totals[id as usize] != 0.0
                    })
                    .map(|id| self.index.display(id, self.totals[id as usize]))
                    .collect();
                rows.sort();
                (!rows.is_empty()).then_some((title, rows))
            })
            .collect()
    }

    pub fn clear_delta(&mut self) {
        self.delta.lines.clear();
    }

    pub fn toggle(&mut self, ui: &mut egui::Ui) {
        ui.toggle_value(&mut self.open, "Stats");
    }

    pub fn side_panel(&mut self, ui: &mut egui::Ui) {
        if !self.open {
            return;
        }
        egui::Panel::right("stats")
            .default_size(340.0)
            .show(ui, |ui| {
                ui.heading("Stats");
                let set = match self.active {
                    AllocMode::Global => "global tree".to_owned(),
                    AllocMode::WeaponSet(k) => format!("global + weapon set {k}"),
                };
                ui.label(RichText::new(format!("Showing: {set}")).weak().small());
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Search stats…")
                        .desired_width(f32::INFINITY),
                );
                let q = self.query.to_ascii_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (group, title) in GROUPS {
                        let mut rows: Vec<(String, u32)> = (0..self.index.keys.len() as u32)
                            .filter(|&id| {
                                self.index.groups[id as usize] == group
                                    && self.totals[id as usize] != 0.0
                                    && (q.is_empty()
                                        || self.index.keys[id as usize]
                                            .to_ascii_lowercase()
                                            .contains(&q))
                            })
                            .map(|id| (self.index.display(id, self.totals[id as usize]), id))
                            .collect();
                        if rows.is_empty() {
                            continue;
                        }
                        rows.sort();
                        egui::CollapsingHeader::new(
                            RichText::new(format!("{title} ({})", rows.len())).strong(),
                        )
                        .default_open(true)
                        .show(ui, |ui| {
                            for (text, _) in rows {
                                ui.label(
                                    RichText::new(text).color(Color32::from_rgb(140, 160, 230)),
                                );
                            }
                        });
                    }
                });
            });
    }
}

/// Draw the cached hover change inside the node tooltip.
pub fn delta_ui(ui: &mut egui::Ui, delta: &Delta) {
    if delta.lines.is_empty() {
        return;
    }
    ui.separator();
    for (text, gain) in &delta.lines {
        let c = if *gain {
            Color32::from_rgb(130, 215, 130)
        } else {
            Color32::from_rgb(235, 120, 120)
        };
        ui.label(RichText::new(text).color(c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use planner_core::Attribute;

    #[test]
    fn chosen_attribute_counts_as_that_attribute() {
        let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
        let mut alloc = Allocation::new(&tree, 0);
        let node = (0..tree.nodes.len() as NodeIdx)
            .filter(|&n| tree.node(n).flags.attribute)
            .find(|&n| alloc.try_allocate(&tree, n).is_ok())
            .expect("a reachable attribute node");
        let mut panel = StatsPanel::new(&tree);
        let mut total = |alloc: &Allocation, v: u64, key: &str| {
            panel.update(alloc, v);
            let id = panel.index.keys.iter().position(|k| k == key).expect(key);
            panel.totals[id]
        };
        assert!(alloc.set_attribute(&tree, node, Attribute::Strength));
        let (dex0, str0) = (
            total(&alloc, 1, "+# to Dexterity"),
            total(&alloc, 1, "+# to Strength"),
        );
        assert!(alloc.set_attribute(&tree, node, Attribute::Dexterity));
        assert_eq!(total(&alloc, 2, "+# to Dexterity"), dex0 + 5.0);
        assert_eq!(total(&alloc, 2, "+# to Strength"), str0 - 5.0);
        assert_eq!(total(&alloc, 2, "+# to any Attribute"), 0.0);
    }
}
