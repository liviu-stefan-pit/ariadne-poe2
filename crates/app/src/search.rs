//! Node search: a lowercase index built once, plus the search box state.

use egui::{Key, Modifiers};
use tree_data::{NodeIdx, PassiveTree};

use crate::command::Command;
use crate::focus::tags_of;

/// Lowercased `name + stats` per node, and the theme tags derived from it.
pub struct SearchIndex {
    hay: Vec<String>,
    tags: Vec<u32>,
}

impl SearchIndex {
    pub fn new(tree: &PassiveTree) -> Self {
        let hay: Vec<String> = tree
            .nodes
            .iter()
            .map(|n| {
                let mut s = n.name.to_lowercase();
                for st in &n.stats {
                    s.push('\n');
                    s.push_str(&st.to_lowercase());
                }
                s
            })
            .collect();
        let tags = hay.iter().map(|h| tags_of(h)).collect();
        Self { hay, tags }
    }

    /// Lowercased `name\nstat\nstat…` of a node.
    pub fn hay(&self, i: NodeIdx) -> &str {
        &self.hay[i as usize]
    }

    pub fn tags(&self, i: NodeIdx) -> u32 {
        self.tags[i as usize]
    }

    /// Nodes whose name or stats contain every whitespace-separated word of
    /// `query` (case-insensitive). Empty query matches nothing.
    pub fn matches(&self, tree: &PassiveTree, query: &str) -> Vec<NodeIdx> {
        let q = query.to_lowercase();
        let terms: Vec<&str> = q.split_whitespace().collect();
        if terms.is_empty() {
            return Vec::new();
        }
        self.hay
            .iter()
            .enumerate()
            .filter(|(i, h)| {
                tree.nodes[*i].name.len() + tree.nodes[*i].stats.len() > 0
                    && matches_terms(h, &terms)
            })
            .map(|(i, _)| i as NodeIdx)
            .collect()
    }
}

/// True when `hay` contains every term (all terms already lowercase).
pub fn matches_terms(hay: &str, terms: &[&str]) -> bool {
    terms.iter().all(|t| hay.contains(t))
}

/// Space kept free for "no matches" or "12 / 345" at the right end of the search box.
const COUNT_WIDTH: i8 = 70;

/// Search box state. `version` bumps whenever `results` changes.
#[derive(Default)]
pub struct Search {
    pub query: String,
    pub results: Vec<NodeIdx>,
    pub cursor: usize,
    pub version: u64,
    applied: String,
    /// True once an explicit Enter/arrow jumped to `results[cursor]`.
    jumped: bool,
    want_focus: bool,
}

impl Search {
    pub fn is_active(&self) -> bool {
        !self.applied.trim().is_empty()
    }

    /// Set the query and recompute the hits (the search box and the agent API both use this).
    pub fn set_query(&mut self, tree: &PassiveTree, index: &SearchIndex, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
        }
        if self.query != self.applied {
            self.applied.clone_from(&self.query);
            self.results = index.matches(tree, &self.query);
            self.cursor = 0;
            self.jumped = false;
            self.version += 1;
            // Typing only highlights; the camera never moves.
        }
    }

    /// Draws the search box. Query changes and camera jumps go to `cmds`.
    pub fn ui(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Command>) {
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.want_focus = true;
        }
        ui.label("Search");
        let edit = egui::TextEdit::singleline(&mut self.query)
            .hint_text("e.g. cold damage")
            // Room on the right for the match count.
            .margin(egui::Margin {
                left: 10,
                right: COUNT_WIDTH,
                top: 4,
                bottom: 4,
            })
            .desired_width(240.0);
        let resp = ui.add(edit);
        if std::mem::take(&mut self.want_focus) {
            resp.request_focus();
            // Select all so typing replaces the previous query.
            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(0),
                    egui::text::CCursor::new(self.query.chars().count()),
                )));
                st.store(ui.ctx(), resp.id);
            }
        }
        // Results are current unless the text changed this frame.
        let fresh = self.query == self.applied;
        // egui itself drops the focus on Enter and Esc, in the same frame.
        if resp.has_focus() || resp.lost_focus() {
            let (enter, shift, down, up, esc) = ui.input(|i| {
                (
                    i.key_pressed(Key::Enter),
                    i.modifiers.shift,
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::Escape),
                )
            });
            if esc {
                self.query.clear();
                resp.surrender_focus();
            } else if enter {
                // Stay in the box: the next Enter goes to the next match, Esc clears.
                resp.request_focus();
            }
            let n = self.results.len();
            if fresh && n > 0 {
                let step = if down || (enter && !shift) {
                    Some(1)
                } else if up || (enter && shift) {
                    Some(n - 1)
                } else {
                    None
                };
                if let Some(s) = step {
                    // The first press shows the current hit; later ones advance.
                    if self.jumped {
                        self.cursor = (self.cursor + s) % n;
                    }
                    self.jumped = true;
                    cmds.push(Command::FocusNode(self.results[self.cursor]));
                }
            }
        }
        if ui.button("Clear").on_hover_text("Clear search").clicked() {
            self.query.clear();
        }
        if self.query != self.applied {
            cmds.push(Command::SetSearch(self.query.clone()));
        }
        // Inside the box, so the toolbar does not shift when it appears.
        if self.is_active() {
            let n = self.results.len();
            let text = if n == 0 {
                "no matches".to_owned()
            } else {
                format!("{} / {n}", self.cursor + 1)
            };
            ui.painter().text(
                resp.rect.right_center() - egui::vec2(8.0, 0.0),
                egui::Align2::RIGHT_CENTER,
                text,
                egui::TextStyle::Small.resolve(ui.style()),
                ui.visuals().weak_text_color(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_terms_must_match_case_insensitively() {
        let hay = "frostbite\n10% increased cold damage\n+5% to critical hit chance";
        assert!(matches_terms(hay, &["cold", "critical"]));
        assert!(!matches_terms(hay, &["cold", "fire"]));
        assert!(matches_terms(hay, &["frostbite"]));
    }

    #[test]
    fn index_lowercases_and_skips_empty_query() {
        use tree_data::PassiveTree;
        let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
        let idx = SearchIndex::new(&tree);
        assert!(idx.matches(&tree, "   ").is_empty());
        let name = tree
            .nodes
            .iter()
            .find(|n| !n.name.is_empty())
            .expect("a named node")
            .name
            .clone();
        let upper = name.to_uppercase();
        assert!(!idx.matches(&tree, &upper).is_empty());
    }
}
