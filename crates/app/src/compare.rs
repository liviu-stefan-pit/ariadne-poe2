//! Compare and respec: the current tree against a target build (PoB code or a
//! snapshot). The diff is recomputed only when either side changes; every frame
//! just draws the cached node lists.

use egui::{Color32, Context, Pos2, Rect, RichText, Stroke};
use planner_core::{
    AllocMode, Allocation, PointBudget,
    diff::{Diff, ScopeDiff},
};
use tree_data::{NodeIdx, PassiveTree};

use crate::view::{Palette, TreeView};

/// Soft red for refund (a lighter sibling of `Palette::REFUND`).
const REFUND_RGB: [u8; 3] = [240, 120, 110];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    All,
    Global,
    WeaponSet(u8),
    Ascendancy,
}

pub struct Compare {
    pub open: bool,
    code: String,
    target: Option<Allocation>,
    target_name: String,
    message: String,
    diff: Option<Diff>,
    /// `alloc_version` the cached diff was computed for; `u64::MAX` = stale.
    diff_for: u64,
    scope: Scope,
    /// Bumped when the target changes (autosave watches it).
    rev: u64,
}

impl Default for Compare {
    fn default() -> Self {
        Self {
            open: false,
            code: String::new(),
            target: None,
            target_name: String::new(),
            message: String::new(),
            diff: None,
            diff_for: u64::MAX,
            scope: Scope::All,
            rev: 0,
        }
    }
}

impl Compare {
    /// The target build and its name, for the autosave.
    pub fn target(&self) -> Option<(&Allocation, &str)> {
        self.target.as_ref().map(|t| (t, self.target_name.as_str()))
    }

    /// Bring back a saved panel.
    pub fn load(&mut self, open: bool, target: Option<(Allocation, String)>) {
        let (target, target_name) = target.unzip();
        *self = Self {
            open,
            target,
            target_name: target_name.unwrap_or_default(),
            rev: self.rev + 1,
            ..Self::default()
        };
    }

    /// Changes whenever the panel is opened, closed or given another target.
    pub fn fingerprint(&self) -> (bool, u64) {
        (self.open, self.rev)
    }

    pub fn toggle(&mut self, ui: &mut egui::Ui) {
        ui.toggle_value(&mut self.open, "Compare");
    }

    /// Floating panel. Returns a node to jump to when a list row is clicked.
    pub fn ui(
        &mut self,
        ctx: &Context,
        tree: &PassiveTree,
        alloc: &Allocation,
        alloc_version: u64,
    ) -> Option<NodeIdx> {
        if !self.open {
            return None;
        }
        if self.diff_for != alloc_version {
            self.diff = self.target.as_ref().map(|t| Diff::new(tree, alloc, t));
            self.diff_for = alloc_version;
        }
        let mut jump = None;
        let mut open = self.open;
        egui::Window::new("Compare and respec")
            .open(&mut open)
            .default_width(340.0)
            .constrain_to(crate::theme::below_toolbar(ctx))
            .show(ctx, |ui| {
                ui.label(
                    RichText::new(
                        "From the current tree to the target build. Red: refund, green: allocate.",
                    )
                    .weak()
                    .small(),
                );
                ui.add(
                    egui::TextEdit::multiline(&mut self.code)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text("Paste a Path of Building code"),
                );
                ui.horizontal(|ui| {
                    if ui.button("Load target").clicked() {
                        match load_target(tree, &self.code) {
                            Ok((a, skipped)) => {
                                self.target = Some(a);
                                self.target_name = "PoB code".into();
                                self.rev += 1;
                                self.message = if skipped > 0 {
                                    format!("{skipped} nodes could not be placed")
                                } else {
                                    String::new()
                                };
                                self.diff_for = u64::MAX;
                            }
                            Err(e) => self.message = e,
                        }
                    }
                    if ui
                        .button("Snapshot current as target")
                        .on_hover_text("Keep this tree as the target, then edit the current one")
                        .clicked()
                    {
                        self.target = Some(alloc.clone());
                        self.target_name = "snapshot".into();
                        self.rev += 1;
                        self.message.clear();
                        self.diff_for = u64::MAX;
                    }
                    if self.target.is_some() && ui.button("Clear").clicked() {
                        self.target = None;
                        self.diff = None;
                        self.rev += 1;
                    }
                });
                if !self.message.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &self.message);
                }
                let Some(d) = &self.diff else {
                    return;
                };
                ui.separator();
                ui.label(
                    RichText::new(format!(
                        "Target: {} · refund {} · allocate {} · unchanged {}",
                        self.target_name,
                        d.refund_count(),
                        d.allocate_count(),
                        d.any.unchanged.len()
                    ))
                    .strong(),
                );
                // TODO(respec cost): show gold once `Diff::respec_gold` knows it.
                if let Some(g) = d.respec_gold() {
                    ui.label(format!("Respec cost: {g} gold"));
                }
                ui.horizontal_wrapped(|ui| {
                    let tab =
                        |ui: &mut egui::Ui, s: &mut Scope, v: Scope, name: &str, sd: &ScopeDiff| {
                            let n = sd.refund.len() + sd.allocate.len();
                            ui.selectable_value(s, v, format!("{name} ({n})"));
                        };
                    tab(ui, &mut self.scope, Scope::All, "All", &d.any);
                    tab(ui, &mut self.scope, Scope::Global, "Global", &d.scopes[0]);
                    for k in 1..=3u8 {
                        tab(
                            ui,
                            &mut self.scope,
                            Scope::WeaponSet(k),
                            &format!("Set {k}"),
                            &d.scopes[k as usize],
                        );
                    }
                    tab(
                        ui,
                        &mut self.scope,
                        Scope::Ascendancy,
                        "Ascendancy",
                        &d.ascendancy,
                    );
                });
                let sd = match self.scope {
                    Scope::All => &d.any,
                    Scope::Global => &d.scopes[0],
                    Scope::WeaponSet(k) => &d.scopes[k as usize],
                    Scope::Ascendancy => &d.ascendancy,
                };
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        for (title, list, rgb) in [
                            ("Refund", &sd.refund, REFUND_RGB),
                            ("Allocate", &sd.allocate, Palette::SEARCH),
                        ] {
                            let col = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                            ui.label(
                                RichText::new(format!("{title} ({})", list.len()))
                                    .color(col)
                                    .strong(),
                            );
                            for &n in list {
                                let name = &tree.node(n).name;
                                let name = if name.is_empty() { "(unnamed)" } else { name };
                                if ui.link(RichText::new(name).color(col)).clicked() {
                                    jump = Some(n);
                                }
                            }
                        }
                    });
            });
        self.open = open;
        jump
    }

    /// Soft red/green halos on the nodes the respec touches.
    pub fn overlay(
        &self,
        painter: &egui::Painter,
        view: &TreeView,
        tree: &PassiveTree,
        rect: Rect,
    ) {
        let Some(d) = self.diff.as_ref().filter(|_| self.open) else {
            return;
        };
        let vis = rect.expand(40.0);
        for (list, rgb) in [
            (&d.any.refund, REFUND_RGB),
            (&d.any.allocate, Palette::SEARCH),
        ] {
            for &n in list {
                let c: Pos2 = view.screen_pos(rect, tree.node(n).pos);
                if vis.contains(c) {
                    halo(painter, c, view.node_radius_px(n), rgb);
                }
            }
        }
    }
}

fn halo(painter: &egui::Painter, c: Pos2, r: f32, rgb: [u8; 3]) {
    let col = |a| Color32::from_rgba_unmultiplied(rgb[0], rgb[1], rgb[2], a);
    painter.circle_filled(c, r + 2.0, col(60));
    painter.circle_stroke(c, r + 6.0, Stroke::new(7.0, col(48)));
    painter.circle_stroke(c, r + 3.0, Stroke::new(2.0, col(200)));
}

/// Build the target allocation from a PoB code. Returns it with the number of
/// nodes that could not be placed (not on this tree or unreachable).
fn load_target(tree: &PassiveTree, code: &str) -> Result<(Allocation, usize), String> {
    let build = build_codec::pob::PobBuild::from_code(code.trim()).map_err(|e| e.to_string())?;
    let spec = build.active().ok_or("no passive spec in this build")?;
    let class = spec.class_id as u32;
    let mut a = Allocation::for_class(tree, class).ok_or("class not in this tree")?;
    if let Some(asc) = spec
        .ascend_class_id
        .checked_sub(1)
        .and_then(|i| tree.classes.get(class as usize)?.ascendancies.get(i))
    {
        a.set_ascendancy(tree, Some(&asc.id));
    }
    // The target is someone else's build: don't enforce our point budget on it.
    a.set_budget(PointBudget {
        passive: 1000,
        ascendancy: 1000,
        weapon_set: 1000,
        weapon_sets: 3,
    });
    let mut skipped = 0;
    let mut place = |a: &mut Allocation, nodes: &[u32]| {
        for &h in nodes {
            let Some(n) = tree.idx_of(h) else {
                skipped += 1;
                continue;
            };
            if !a.is_allocated(n) && a.try_allocate(tree, n).is_err() {
                skipped += 1;
            }
        }
    };
    place(&mut a, &spec.nodes);
    for (k, nodes) in spec.weapon_sets.iter().enumerate() {
        a.set_mode(AllocMode::WeaponSet(k as u8 + 1));
        place(&mut a, nodes);
    }
    a.set_mode(AllocMode::Global);
    Ok((a, skipped))
}
