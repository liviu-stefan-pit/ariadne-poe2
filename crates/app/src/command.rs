//! The command layer: every user action on the planner is one [`Command`], run by
//! [`PlannerApp::apply`].
//!
//! The UI (buttons, menus, clicks, keys) and the agent API both go through `apply`, so the two
//! can never drift apart. Commands run only when something happens, never per frame.

use std::collections::HashSet;

use build_codec::character::Character;
use planner_core::Attribute;
use tree_data::NodeIdx;

use crate::PlannerApp;
use crate::character::Tab;
use crate::sell::Price;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Pick a class (by class index). Starts a new, empty tree for it.
    SetClass(u32),
    /// Pick an ascendancy of the current class by id, or none.
    SetAscendancy(Option<String>),
    /// Allocate a node and the shortest path to it.
    Allocate(NodeIdx),
    /// Refund a node and everything only it connects.
    Refund(NodeIdx),
    /// Choose the attribute of an allocated "+5 to any Attribute" node.
    SetAttribute(NodeIdx, Attribute),
    /// Hide or unhide a node, or its whole group.
    SetHidden {
        node: NodeIdx,
        group: bool,
        hidden: bool,
    },
    UnhideAll,
    /// Draw hidden nodes as faint ghosts that can be hovered and clicked.
    SetShowHidden(bool),
    /// Highlight nodes matching a search; an empty query clears the search.
    SetSearch(String),
    /// Tag filter: bit `i` selects `focus::TAGS[i]`; `hide` hides non-matches instead of fading.
    SetTags {
        mask: u32,
        hide: bool,
    },
    /// Fade everything that does not match the search.
    SetFadeSearch(bool),
    /// Move the camera to a node.
    FocusNode(NodeIdx),
    /// Fit the whole tree in view.
    FitView,
    /// Import a build: share code, PoB XML, `.build` JSON or tree URL text.
    Import(String),
    /// Import a character (gear, skills, tree) from a Path of Building 2 code. Its tree becomes
    /// the Compare target, or replaces the current one.
    ImportCharacter {
        text: String,
        replace_tree: bool,
    },
    /// Add an item to the sell list, from the text the game copies with Ctrl+C.
    AddSellItem(String),
    RemoveSellItem(u32),
    ClearSellItems,
    /// Propose a price for an item in the sell list.
    SetSellPrice(u32, Price),
    /// Clear the tree back to the class start. One step can be undone with [`Command::UndoReset`].
    Reset,
    /// Bring back the build from before the last Reset.
    UndoReset,
    /// Defaults for everything that is saved: build, filters, settings, camera.
    StartFresh,
}

impl Command {
    /// Commands that can change the allocation (their outcome lists what changed).
    fn changes_allocation(&self) -> bool {
        matches!(
            self,
            Command::SetClass(_)
                | Command::SetAscendancy(_)
                | Command::Allocate(_)
                | Command::Refund(_)
                | Command::Import(_)
                | Command::ImportCharacter { .. }
                | Command::Reset
                | Command::UndoReset
                | Command::StartFresh
        )
    }

    /// The node the command acts on, if any.
    fn node(&self) -> Option<NodeIdx> {
        match *self {
            Command::Allocate(n)
            | Command::Refund(n)
            | Command::SetAttribute(n, _)
            | Command::FocusNode(n)
            | Command::SetHidden { node: n, .. } => Some(n),
            _ => None,
        }
    }
}

/// What a command did.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Outcome {
    /// Nodes newly allocated, in tree order.
    pub added: Vec<NodeIdx>,
    /// Nodes no longer allocated, in tree order.
    pub removed: Vec<NodeIdx>,
    /// A short note (import report, "already allocated", ...); may be empty.
    pub message: String,
}

impl PlannerApp {
    /// Run one user action. Errors are short, user-facing sentences. On an error the top bar
    /// shows it too (imports report in the Share window instead).
    pub fn apply(&mut self, cmd: Command) -> Result<Outcome, String> {
        if let Some(n) = cmd.node()
            && n as usize >= self.tree.nodes.len()
        {
            return Err(format!("No node with index {n}."));
        }
        let before: Option<HashSet<NodeIdx>> = cmd
            .changes_allocation()
            .then(|| self.alloc.iter().collect());
        let is_import = matches!(cmd, Command::Import(_) | Command::ImportCharacter { .. });
        // Only agents set prices, and they get the error as their answer.
        let is_agent_only = matches!(cmd, Command::SetSellPrice(..));
        let clears_status = matches!(
            cmd,
            Command::Allocate(_) | Command::Refund(_) | Command::AddSellItem(_)
        );
        // Everything but the search text is part of the saved session.
        let persists = !matches!(cmd, Command::SetSearch(_));
        // Any build change after a Reset means the user moved on: no undo any more.
        if matches!(
            cmd,
            Command::SetClass(_)
                | Command::SetAscendancy(_)
                | Command::Allocate(_)
                | Command::Refund(_)
                | Command::SetAttribute(..)
                | Command::Import(_)
                | Command::ImportCharacter {
                    replace_tree: true,
                    ..
                }
        ) {
            self.reset_undo = None;
        }
        let result = self.run(cmd);
        if persists {
            self.autosave.mark();
        }
        match &result {
            Ok(_) if clears_status => self.status.clear(),
            Err(e) if !is_import && !is_agent_only => self.status.clone_from(e),
            _ => {}
        }
        let mut out = result?;
        if let Some(before) = before {
            let after: HashSet<NodeIdx> = self.alloc.iter().collect();
            out.added = after.difference(&before).copied().collect();
            out.removed = before.difference(&after).copied().collect();
            out.added.sort_unstable();
            out.removed.sort_unstable();
        }
        Ok(out)
    }

    /// [`Self::apply`] for UI callers: errors are already shown in the top bar.
    pub fn act(&mut self, cmd: Command) {
        let _ = self.apply(cmd);
    }

    fn run(&mut self, cmd: Command) -> Result<Outcome, String> {
        let mut out = Outcome::default();
        match cmd {
            Command::SetClass(class) => {
                if !self.classes.iter().any(|(c, _)| *c == class) {
                    return Err(format!("No class with index {class}."));
                }
                self.set_class(class);
            }
            Command::SetAscendancy(id) => {
                if let Some(id) = &id
                    && self.tree.class_of_ascendancy(id) != Some(self.class)
                {
                    return Err(format!(
                        "Ascendancy '{id}' does not belong to the current class."
                    ));
                }
                self.alloc.set_ascendancy(&self.tree, id.as_deref());
                self.alloc_version += 1;
            }
            Command::Allocate(n) => {
                if self.alloc.is_allocated(n) {
                    out.message = "Already allocated.".into();
                    return Ok(out);
                }
                let r = self.alloc.try_allocate(&self.tree, n);
                self.alloc_version += 1;
                r.map_err(|e| e.to_string())?;
            }
            Command::Refund(n) => {
                if !self.alloc.is_allocated(n) {
                    return Err("That node is not allocated.".into());
                }
                if self.alloc.refund_cascade(&self.tree, n).is_empty() {
                    out.message = "Nothing to refund (start node).".into();
                }
                self.alloc_version += 1;
            }
            Command::SetAttribute(n, a) => {
                if !self.alloc.is_allocated(n) || !self.tree.node(n).flags.attribute {
                    return Err("Only allocated '+5 to any Attribute' nodes take a choice.".into());
                }
                if self.alloc.set_attribute(&self.tree, n, a) {
                    self.alloc_version += 1;
                }
            }
            Command::SetHidden {
                node,
                group,
                hidden,
            } => self.focus.set_hidden(node, group, hidden),
            Command::UnhideAll => self.focus.clear_hidden(),
            Command::SetShowHidden(on) => self.focus.look.show_hidden = on,
            Command::SetSearch(q) => self.search.set_query(&self.tree, &self.search_index, &q),
            Command::SetTags { mask, hide } => self.focus.set_tags(mask, hide),
            Command::SetFadeSearch(on) => self.focus.set_fade_search(on),
            Command::FocusNode(n) => {
                self.tab = Tab::Tree;
                self.view.focus(self.tree.node(n).pos);
            }
            Command::FitView => {
                self.tab = Tab::Tree;
                self.view.fit();
            }
            Command::Import(text) => {
                let (imp, report) = self.share.import(&self.tree, &self.alloc, &text)?;
                out.message = report.summary();
                self.apply_import(imp);
            }
            Command::ImportCharacter { text, replace_tree } => {
                let r = self.import_character(&text, replace_tree);
                self.character
                    .imported(r.as_ref().map(|_| ()).map_err(Clone::clone));
                out.message = r?;
            }
            Command::AddSellItem(text) => self.sell.add(&text)?,
            Command::RemoveSellItem(id) => self.sell.remove(id)?,
            Command::ClearSellItems => self.sell.clear(),
            Command::SetSellPrice(id, price) => self.sell.set_price(id, price)?,
            Command::Reset => {
                // Not when already empty: a second click must not wipe the undo.
                if self.alloc.len() > 1 {
                    self.reset_undo = Some((self.class, self.alloc.clone()));
                }
                self.set_class(self.class);
            }
            Command::UndoReset => {
                let (class, alloc) = self.reset_undo.take().ok_or("Nothing to undo.")?;
                self.class = class;
                self.alloc = alloc;
                self.alloc_version += 1;
            }
            Command::StartFresh => {
                self.reset_undo = None;
                self.search.set_query(&self.tree, &self.search_index, "");
                self.focus = crate::focus::Focus::new(&self.tree);
                self.settings.node_suggestions = false;
                self.settings.suggestions_on_top = false;
                self.stats.open = false;
                self.levelling = Default::default();
                self.compare = Default::default();
                self.character = Default::default();
                self.sell = Default::default();
                if let Some(&(class, _)) = self.classes.first() {
                    self.set_class(class);
                }
                self.view.fit();
            }
        }
        Ok(out)
    }
}

impl PlannerApp {
    fn import_character(&mut self, text: &str, replace_tree: bool) -> Result<String, String> {
        let c = Character::from_pob(text).map_err(
            |_| "This is not a Path of Building 2 code. Copy the whole code and try again.",
        )?;
        if c.is_empty() {
            return Err(
                "This code has no gear or skills in it. In Path of Building 2, import \
                        \"Items and Skills\" first."
                    .into(),
            );
        }
        let tree =
            crate::share::import_text(&self.tree, &self.alloc, None, Default::default(), text);
        let mut message = String::new();
        self.character.set(Some(c));
        match tree {
            Ok((imp, report)) => {
                message = report.summary();
                if replace_tree {
                    self.apply_import(imp);
                } else {
                    let name = self.character.title().unwrap_or_default();
                    self.compare.load(true, Some((imp.alloc, name)));
                }
            }
            // The gear is still worth showing.
            Err(e) => self.status = format!("The character's tree could not be read: {e}"),
        }
        self.tab = Tab::Gear;
        Ok(message)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::art::Art;
    use tree_data::PassiveTree;

    /// A headless app on the synthetic tree.
    pub fn app() -> PlannerApp {
        let tree = PassiveTree::build(tree_data::synthetic::generate(&Default::default()));
        PlannerApp::new(tree, Art::empty(), "test".into(), 0.0)
    }

    /// An unallocated node one step from the allocation.
    fn neighbour(app: &PlannerApp) -> NodeIdx {
        app.alloc
            .iter()
            .flat_map(|n| app.tree.neighbors(n).iter().copied())
            .find(|&m| !app.alloc.is_allocated(m) && app.alloc.path_to(&app.tree, m).is_some())
            .expect("a reachable neighbour")
    }

    #[test]
    fn allocate_and_refund_report_changes() {
        let mut app = app();
        let n = neighbour(&app);
        let v = app.alloc_version;
        let out = app.apply(Command::Allocate(n)).unwrap();
        assert!(out.added.contains(&n) && out.removed.is_empty());
        assert!(app.alloc.is_allocated(n));
        assert!(app.alloc_version > v);

        let again = app.apply(Command::Allocate(n)).unwrap();
        assert!(again.added.is_empty() && !again.message.is_empty());

        let out = app.apply(Command::Refund(n)).unwrap();
        assert!(out.removed.contains(&n) && out.added.is_empty());
        assert!(!app.alloc.is_allocated(n));
        assert!(app.apply(Command::Refund(n)).is_err());
        assert!(!app.status.is_empty(), "errors reach the top bar");
    }

    #[test]
    fn allocate_far_node_takes_the_path() {
        let mut app = app();
        let start = app.alloc.start();
        let far = (0..app.tree.nodes.len() as NodeIdx)
            .filter(|&m| m != start)
            .filter_map(|m| Some((m, app.alloc.path_to(&app.tree, m)?.len())))
            .find(|&(_, len)| len >= 3)
            .expect("a node a few steps away")
            .0;
        let out = app.apply(Command::Allocate(far)).unwrap();
        assert!(out.added.len() >= 3 && out.added.contains(&far));
    }

    #[test]
    fn attribute_choice_only_on_allocated_attribute_nodes() {
        let mut app = app();
        let Some(attr) = (0..app.tree.nodes.len() as NodeIdx).find(|&m| {
            app.tree.node(m).flags.attribute && app.alloc.path_to(&app.tree, m).is_some()
        }) else {
            return; // the synthetic tree has no attribute nodes
        };
        assert!(
            app.apply(Command::SetAttribute(attr, Attribute::Intelligence))
                .is_err()
        );
        app.apply(Command::Allocate(attr)).unwrap();
        app.apply(Command::SetAttribute(attr, Attribute::Intelligence))
            .unwrap();
        assert_eq!(app.alloc.attribute(attr), Some(Attribute::Intelligence));
    }

    #[test]
    fn hide_unhide_and_show_hidden() {
        let mut app = app();
        let n = neighbour(&app);
        let hide = |hidden| Command::SetHidden {
            node: n,
            group: false,
            hidden,
        };
        app.apply(hide(true)).unwrap();
        assert!(app.focus.is_manually_hidden(n));
        assert_eq!(app.focus.hidden_count(), 1);
        // Idempotent: hiding twice does not unhide.
        app.apply(hide(true)).unwrap();
        assert!(app.focus.is_manually_hidden(n));
        app.apply(hide(false)).unwrap();
        assert_eq!(app.focus.hidden_count(), 0);

        app.apply(Command::SetHidden {
            node: n,
            group: true,
            hidden: true,
        })
        .unwrap();
        assert!(app.focus.hidden_count() >= 1);
        app.apply(Command::UnhideAll).unwrap();
        assert_eq!(app.focus.hidden_count(), 0);

        app.apply(Command::SetShowHidden(true)).unwrap();
        assert!(app.focus.look.show_hidden);
    }

    #[test]
    fn search_and_reset() {
        let mut app = app();
        let name = app
            .tree
            .nodes
            .iter()
            .find(|n| !n.name.is_empty())
            .unwrap()
            .name
            .clone();
        app.apply(Command::SetSearch(name)).unwrap();
        assert!(app.search.is_active() && !app.search.results.is_empty());
        app.apply(Command::SetSearch(String::new())).unwrap();
        assert!(!app.search.is_active() && app.search.results.is_empty());

        let n = neighbour(&app);
        app.apply(Command::Allocate(n)).unwrap();
        let out = app.apply(Command::Reset).unwrap();
        assert!(out.removed.contains(&n));
        assert_eq!(app.alloc.len(), 1);
    }

    #[test]
    fn reset_can_be_undone_once_and_start_fresh_clears_everything() {
        let mut app = app();
        let n = neighbour(&app);
        app.apply(Command::Allocate(n)).unwrap();
        app.apply(Command::Reset).unwrap();
        assert_eq!(app.alloc.len(), 1);
        // A second Reset on the empty tree keeps the undo.
        app.apply(Command::Reset).unwrap();
        app.apply(Command::UndoReset).unwrap();
        assert!(app.alloc.is_allocated(n));
        assert!(app.apply(Command::UndoReset).is_err());

        app.apply(Command::SetHidden {
            node: n,
            group: false,
            hidden: true,
        })
        .unwrap();
        app.apply(Command::SetShowHidden(true)).unwrap();
        app.settings.node_suggestions = true;
        app.apply(Command::StartFresh).unwrap();
        assert_eq!(app.alloc.len(), 1);
        assert_eq!(app.focus.hidden_count(), 0);
        assert!(!app.focus.look.show_hidden && !app.settings.node_suggestions);
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        let mut app = app();
        assert!(app.apply(Command::Allocate(u32::MAX)).is_err());
        assert!(app.apply(Command::SetClass(9999)).is_err());
        assert!(
            app.apply(Command::SetAscendancy(Some("nope".into())))
                .is_err()
        );
        assert!(app.apply(Command::Import("garbage".into())).is_err());
    }

    #[test]
    fn export_then_import_round_trips() {
        let mut app = app();
        let n = neighbour(&app);
        app.apply(Command::Allocate(n)).unwrap();
        let code = crate::share::export_code(&app.tree, &app.alloc, "t").unwrap();
        app.apply(Command::Reset).unwrap();
        let out = app.apply(Command::Import(code)).unwrap();
        assert!(out.added.contains(&n), "{out:?}");
        assert!(app.alloc.is_allocated(n));
    }

    #[test]
    fn sell_list_adds_prices_and_survives_a_restart() {
        use crate::sell::{Confidence, Price};
        let mut app = app();
        let ring = |n: u32| {
            Command::AddSellItem(format!(
                "Item Class: Rings\r\nRarity: Magic\r\nRing {n}\r\n--------\r\nItem Level: {n}\r\n"
            ))
        };
        for n in [1, 2, 2] {
            app.apply(ring(n)).unwrap();
        }
        assert_eq!(app.sell.items().len(), 2, "the same item is added once");
        assert!(
            app.apply(Command::AddSellItem("my password".into()))
                .is_err()
        );

        let price = Price {
            suggested: "12 divine".into(),
            similar: vec!["10 divine".into()],
            confidence: Confidence::High,
            note: String::new(),
        };
        let id = app.sell.items()[1].id;
        app.apply(Command::SetSellPrice(id, price)).unwrap();

        let json = crate::session::Session::capture(&app).to_json();
        let mut other = self::app();
        other.restore(&crate::session::Session::from_json(&json).unwrap());
        assert_eq!(other.sell.items(), app.sell.items());

        // A removed item's number is not given to the next one.
        app.apply(Command::RemoveSellItem(id)).unwrap();
        app.apply(ring(3)).unwrap();
        assert!(app.sell.items().iter().all(|i| i.id != id));
    }

    #[test]
    fn importing_a_character_keeps_the_plan_unless_asked() {
        let mut app = app();
        let n = neighbour(&app);
        app.apply(Command::Allocate(n)).unwrap();
        let text = r#"<PathOfBuilding2><Build className="Ranger" level="7"/><Skills><Skill enabled="true"><Gem nameSpec="Leap Slam" level="7"/></Skill></Skills><Tree><Spec classId="0" nodes=""/></Tree></PathOfBuilding2>"#;
        let import = |replace_tree| Command::ImportCharacter {
            text: text.into(),
            replace_tree,
        };
        app.apply(import(false)).unwrap();
        assert!(app.alloc.is_allocated(n), "the plan is untouched");
        assert!(app.compare.target().is_some() && app.tab == Tab::Gear);

        // Saved and restored with the session.
        let json = crate::session::Session::capture(&app).to_json();
        let mut other = self::app();
        other.restore(&crate::session::Session::from_json(&json).unwrap());
        assert_eq!(other.character.character, app.character.character);

        app.apply(import(true)).unwrap();
        assert!(!app.alloc.is_allocated(n));

        let bad = Command::ImportCharacter {
            text: "nonsense".into(),
            replace_tree: true,
        };
        assert!(app.apply(bad).is_err());
        assert!(
            app.character.character.is_some(),
            "a bad code changes nothing"
        );
    }
}
