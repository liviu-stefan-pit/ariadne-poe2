//! Node suggestions UI: toggled from the toolbar (off by default), a small list panel and
//! dashed green rings on the suggested nodes.
//!
//! Suggestions are recomputed only when the allocation version changes (and
//! on enabling); nothing is computed per frame. The scoring lives in
//! `planner_core::suggest`.

use egui::{Color32, Pos2, Rect, RichText, Stroke};
use planner_core::Allocation;
use planner_core::suggest::{HeuristicScorer, Suggestions, suggest};
use tree_data::{NodeIdx, PassiveTree};
use web_time::Instant;

use crate::view::{Palette, TreeView};

const SHOWN: usize = 6;

/// What the user asked for in the list.
pub enum Action {
    Jump(NodeIdx),
    /// Allocate the node's path.
    Allocate(NodeIdx),
    /// Close the panel.
    Close,
}

#[derive(Default)]
pub struct Suggest {
    open: bool,
    /// Built on first enable (it parses every node's stats once).
    scorer: Option<HeuristicScorer>,
    result: Suggestions,
    /// Allocation version the result was computed for.
    for_version: Option<u64>,
    ms: f32,
    hovered: Option<NodeIdx>,
}

impl Suggest {
    /// Driven by the toolbar button; disabling drops all results.
    pub fn set_enabled(&mut self, on: bool) {
        self.open = on;
    }

    /// Recompute if enabled and the allocation changed.
    pub fn update(&mut self, tree: &PassiveTree, alloc: &Allocation, version: u64) {
        if !self.open {
            // Drop stale results so re-enabling recomputes.
            self.for_version = None;
            return;
        }
        if self.for_version == Some(version) {
            return;
        }
        let t0 = Instant::now();
        let scorer = self
            .scorer
            .get_or_insert_with(|| HeuristicScorer::new(tree));
        self.result = suggest(tree, alloc, scorer, SHOWN);
        self.ms = t0.elapsed().as_secs_f32() * 1000.0;
        self.for_version = Some(version);
    }

    /// Suggestions on demand (agent API), whether or not the panel is enabled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn compute(&mut self, tree: &PassiveTree, alloc: &Allocation, count: usize) -> Suggestions {
        let scorer = self
            .scorer
            .get_or_insert_with(|| HeuristicScorer::new(tree));
        suggest(tree, alloc, scorer, count)
    }

    /// The panel's contents; the caller provides the panel (see `PlannerApp::side_column`).
    pub fn contents(&mut self, ui: &mut egui::Ui, tree: &PassiveTree) -> Option<Action> {
        self.hovered = None;
        let mut action = None;
        if crate::panel_header(ui, "Suggestions") {
            action = Some(Action::Close);
        }
        egui::ScrollArea::vertical()
            .id_salt("suggestions")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.label(
                    RichText::new(
                        "Fits your build's themes per point spent. It says a node fits, not that it is strongest. Keystones are never suggested.",
                    )
                    .weak()
                    .small(),
                );
                if let Some(note) = &self.result.note {
                    ui.label(RichText::new(note).italics());
                }
                for s in &self.result.items {
                    let node = tree.node(s.node);
                    let resp = ui
                        .group(|ui| {
                            ui.label(RichText::new(&node.name).strong());
                            ui.label(RichText::new(&s.reason).small());
                            ui.horizontal(|ui| {
                                if ui.small_button("Show").clicked() {
                                    action = Some(Action::Jump(s.node));
                                }
                                if ui
                                    .small_button(format!("Allocate ({})", s.cost))
                                    .clicked()
                                {
                                    action = Some(Action::Allocate(s.node));
                                }
                            });
                        })
                        .response;
                    if resp.hovered() {
                        self.hovered = Some(s.node);
                    }
                }
                if self.for_version.is_some() {
                    ui.label(RichText::new(format!("{:.2} ms", self.ms)).weak().small());
                }
            });
        action
    }

    /// Dashed green rings on the suggested nodes (search hits get solid halos).
    pub fn overlay(
        &self,
        painter: &egui::Painter,
        view: &TreeView,
        tree: &PassiveTree,
        rect: Rect,
    ) {
        if !self.open {
            return;
        }
        let vis = rect.expand(40.0);
        for s in &self.result.items {
            let c = view.screen_pos(rect, tree.node(s.node).pos);
            if vis.contains(c) {
                let strong = self.hovered == Some(s.node);
                dashed_ring(painter, c, view.node_radius_px(s.node) + 5.0, strong);
            }
        }
    }
}

fn dashed_ring(painter: &egui::Painter, c: Pos2, r: f32, strong: bool) {
    let [r8, g8, b8] = Palette::SEARCH;
    let col = Color32::from_rgba_unmultiplied(r8, g8, b8, if strong { 255 } else { 190 });
    let stroke = Stroke::new(if strong { 2.5 } else { 1.8 }, col);
    const DASHES: usize = 12;
    for k in 0..DASHES {
        let a0 = std::f32::consts::TAU * k as f32 / DASHES as f32;
        let span = std::f32::consts::TAU / DASHES as f32 * 0.55;
        let pts: Vec<Pos2> = (0..=3)
            .map(|j| {
                let a = a0 + span * j as f32 / 3.0;
                c + egui::vec2(a.cos(), a.sin()) * r
            })
            .collect();
        painter.add(egui::Shape::line(pts, stroke));
    }
}
