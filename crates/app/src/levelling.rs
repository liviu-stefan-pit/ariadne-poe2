//! Levelling order UI: step numbers on the tree, a side list to reorder and
//! mark level breakpoints, and a follow-along highlight of the next nodes.
//!
//! Logic lives in `planner_core::order`. Per frame this only walks the
//! allocated nodes (a few hundred at most), skips off-screen ones, and paints
//! cached text, so it costs nothing when closed and little when open.

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::Galley;
use egui::{Color32, FontId, Painter, Pos2, Rect, RichText, Stroke, Ui, vec2};
use planner_core::Allocation;
use planner_core::order::{Breakpoint, Order, Track};
use serde::{Deserialize, Serialize};
use tree_data::{NodeIdx, PassiveTree, Pos};

/// Badges are only drawn at least this zoomed in (pixels per world unit).
const MIN_ZOOM: f32 = 0.1;
const ACCENT: Color32 = Color32::from_rgb(143, 227, 168);

/// What the autosave keeps (see `session`). Nodes are GGG node ids.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct SavedLevelling {
    pub open: bool,
    pub order: Vec<u32>,
    pub ascendancy_order: Vec<u32>,
    /// (level, how many nodes are taken by then).
    pub markers: Vec<(u8, usize)>,
    pub follow: bool,
    pub taken: usize,
    pub ahead: usize,
}

pub struct Levelling {
    pub open: bool,
    order: Order,
    /// Bumped when the user edits the order or its markers (autosave watches it).
    rev: u64,
    synced: u64,
    /// Click-sequencing: the next free slot per track, while active.
    sequencing: Option<[usize; 2]>,
    follow: bool,
    taken: usize,
    ahead: usize,
    status: String,
    /// Cached badge text: main track first, then ascendancy.
    badges: Vec<Arc<Galley>>,
    badges_ppp: f32,
    badges_dirty: bool,
}

impl Default for Levelling {
    fn default() -> Self {
        Self {
            open: false,
            order: Order::default(),
            rev: 0,
            synced: u64::MAX,
            sequencing: None,
            follow: false,
            taken: 0,
            ahead: 3,
            status: String::new(),
            badges: Vec::new(),
            badges_ppp: 0.0,
            badges_dirty: true,
        }
    }
}

fn slot(track: Track) -> usize {
    usize::from(track == Track::Asc)
}

impl Levelling {
    /// Level windows for the `.build` export, keyed by node id (the hash used
    /// by `build_codec`): feed to `Build::set_level_intervals`.
    #[allow(dead_code)] // called by the export UI (import-export package)
    pub fn level_intervals(&self, tree: &PassiveTree) -> HashMap<u32, [u8; 2]> {
        self.order
            .intervals()
            .map(|(n, iv)| (tree.node(n).id, iv))
            .collect()
    }

    pub fn save(&self, tree: &PassiveTree) -> SavedLevelling {
        let ids = |t| {
            self.order
                .nodes(t)
                .iter()
                .map(|&n| tree.node(n).id)
                .collect()
        };
        SavedLevelling {
            open: self.open,
            order: ids(Track::Main),
            ascendancy_order: ids(Track::Asc),
            markers: self
                .order
                .breakpoints()
                .iter()
                .map(|b| (b.level, b.after))
                .collect(),
            follow: self.follow,
            taken: self.taken,
            ahead: self.ahead,
        }
    }

    /// Bring back a saved order for the (already restored) allocation.
    pub fn load(&mut self, tree: &PassiveTree, alloc: &Allocation, s: &SavedLevelling) {
        let nodes = |ids: &[u32]| ids.iter().filter_map(|&id| tree.idx_of(id)).collect();
        let marks = s
            .markers
            .iter()
            .map(|&(level, after)| Breakpoint { level, after })
            .collect();
        let order = Order::restore(
            tree,
            alloc,
            nodes(&s.order),
            nodes(&s.ascendancy_order),
            marks,
        );
        let fresh = Self::default();
        *self = Self {
            open: s.open,
            follow: s.follow,
            taken: s.taken.min(order.nodes(Track::Main).len()),
            ahead: if s.ahead == 0 {
                fresh.ahead
            } else {
                s.ahead.min(12)
            },
            order,
            ..fresh
        };
    }

    /// Changes whenever something [`Self::save`] keeps was changed in this panel.
    pub fn fingerprint(&self) -> (bool, bool, usize, usize, u64) {
        (self.open, self.follow, self.taken, self.ahead, self.rev)
    }

    /// Follow the allocation; cheap when nothing changed.
    pub fn sync(&mut self, tree: &PassiveTree, alloc: &Allocation, version: u64) {
        if self.synced == version {
            return;
        }
        self.synced = version;
        self.order.sync(tree, alloc);
        self.taken = self.taken.min(self.order.nodes(Track::Main).len());
        self.badges_dirty = true;
    }

    /// Toggle button for the top bar.
    pub fn toggle(&mut self, ui: &mut Ui) {
        ui.toggle_value(&mut self.open, "Levelling order");
    }

    /// In sequencing mode a click on an allocated node places it next instead
    /// of allocating. Returns true if the click was used.
    pub fn click(&mut self, tree: &PassiveTree, alloc: &Allocation, n: NodeIdx) -> bool {
        let Some(mut next) = self.sequencing.filter(|_| self.open) else {
            return false;
        };
        if !alloc.is_allocated(n) {
            return false;
        }
        let track = if tree.node(n).ascendancy.is_some() {
            Track::Asc
        } else {
            Track::Main
        };
        let placed = self.order.place(tree, alloc, track, n, next[slot(track)]);
        next[slot(track)] += placed;
        self.rev += 1;
        self.sequencing = Some(next);
        self.badges_dirty = true;
        true
    }

    pub fn side_panel(&mut self, ui: &mut Ui, tree: &PassiveTree, alloc: &Allocation) {
        if !self.open {
            return;
        }
        egui::Panel::right("levelling")
            .default_size(260.0)
            .show(ui, |ui| {
                ui.heading("Levelling order");
                ui.label(
                    RichText::new(
                        "Drag rows to reorder. A node can't come before the path that connects it.",
                    )
                    .weak()
                    .small(),
                );
                ui.horizontal(|ui| {
                    let mut seq = self.sequencing.is_some();
                    if ui
                        .toggle_value(&mut seq, "Click in order")
                        .on_hover_text(
                            "Click allocated nodes on the tree in the order you want them",
                        )
                        .changed()
                    {
                        self.sequencing = seq.then_some([0, 0]);
                    }
                    if ui.button("Add level marker").clicked() {
                        let after = if self.follow {
                            self.taken
                        } else {
                            self.order.nodes(Track::Main).len()
                        };
                        let level = self
                            .order
                            .breakpoints()
                            .last()
                            .map_or(10, |b| b.level.saturating_add(5).min(100));
                        self.order.add_breakpoint(after, level);
                        self.rev += 1;
                    }
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.follow, "Follow along");
                    if self.follow {
                        ui.add(
                            egui::DragValue::new(&mut self.ahead)
                                .range(1..=12)
                                .prefix("next "),
                        );
                    }
                });
                let total = self.order.nodes(Track::Main).len();
                if self.follow {
                    ui.horizontal(|ui| {
                        if ui.button("Back").clicked() {
                            self.taken = self.taken.saturating_sub(1);
                        }
                        ui.label(format!("{} / {total} taken", self.taken));
                        if ui.button("Next").clicked() {
                            self.taken = (self.taken + 1).min(total);
                        }
                    });
                }
                if !self.status.is_empty() {
                    ui.colored_label(Color32::from_rgb(220, 120, 100), &self.status);
                }
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    self.list(ui, tree, alloc, Track::Main);
                    if !self.order.nodes(Track::Asc).is_empty() {
                        ui.separator();
                        ui.label(RichText::new("Ascendancy").strong());
                        self.list(ui, tree, alloc, Track::Asc);
                    }
                });
            });
    }

    fn list(&mut self, ui: &mut Ui, tree: &PassiveTree, alloc: &Allocation, track: Track) {
        let is_asc = track == Track::Asc;
        let len = self.order.nodes(track).len();
        let mut moved: Option<(usize, usize)> = None;
        let mut remove = None;
        let mut level_edit = None;
        let mut mark = 0;
        for i in 0..=len {
            if !is_asc {
                while let Some(&b) = self.order.breakpoints().get(mark).filter(|b| b.after == i) {
                    let mut lv = b.level;
                    ui.horizontal(|ui| {
                        ui.colored_label(ACCENT, "by level");
                        if ui
                            .add(egui::DragValue::new(&mut lv).range(1..=100))
                            .changed()
                        {
                            level_edit = Some((mark, lv));
                        }
                        if ui
                            .small_button("x")
                            .on_hover_text("Remove this level marker")
                            .clicked()
                        {
                            remove = Some(mark);
                        }
                    });
                    mark += 1;
                }
            }
            let Some(&n) = self.order.nodes(track).get(i) else {
                break;
            };
            let id = ui.scope_id().with((is_asc, n));
            let done = !is_asc && self.follow && i < self.taken;
            let text = RichText::new(format!("{}. {}", i + 1, tree.node(n).name));
            let text = if done { text.weak() } else { text };
            let row = ui
                .dnd_drag_source(id, (is_asc, i), |ui| ui.label(text))
                .response;
            if row.dnd_hover_payload::<(bool, usize)>().is_some() {
                ui.painter()
                    .hline(row.rect.x_range(), row.rect.top(), Stroke::new(2.0, ACCENT));
            }
            if let Some(p) = row
                .dnd_release_payload::<(bool, usize)>()
                .filter(|p| p.0 == is_asc)
            {
                moved = Some((p.1, i));
            }
        }
        if let Some((m, lv)) = level_edit {
            self.order.set_level(m, lv);
            self.rev += 1;
        }
        if let Some(m) = remove {
            self.order.remove_breakpoint(m);
            self.rev += 1;
        }
        if let Some((from, to)) = moved {
            if self.order.move_to(tree, alloc, track, from, to) {
                self.status.clear();
                self.badges_dirty = true;
                self.rev += 1;
            } else {
                self.status = "Can't move a node before its connection".into();
            }
        }
    }

    fn rebuild_badges(&mut self, painter: &Painter) {
        let font = FontId::proportional(11.0);
        self.badges.clear();
        for (track, prefix) in [(Track::Main, ""), (Track::Asc, "A")] {
            for i in 0..self.order.nodes(track).len() {
                self.badges.push(painter.layout_no_wrap(
                    format!("{prefix}{}", i + 1),
                    font.clone(),
                    Color32::WHITE,
                ));
            }
        }
        self.badges_ppp = painter.ctx().pixels_per_point();
        self.badges_dirty = false;
    }

    /// Step numbers and the follow-along ring. `center`/`zoom` are the tree
    /// camera. Off-screen nodes are skipped before any painting.
    pub fn paint(
        &mut self,
        painter: &Painter,
        rect: Rect,
        center: Pos,
        zoom: f32,
        tree: &PassiveTree,
    ) {
        if !self.open {
            return;
        }
        let to_screen =
            |p: Pos| rect.center() + vec2((p.x - center.x) * zoom, (p.y - center.y) * zoom);
        let cull = rect.expand(24.0);
        if zoom >= MIN_ZOOM
            && (self.badges_dirty || self.badges_ppp != painter.ctx().pixels_per_point())
        {
            self.rebuild_badges(painter);
        }
        let main = self.order.nodes(Track::Main);

        if self.follow {
            let end = (self.taken + self.ahead).min(main.len());
            for (k, &n) in main[self.taken.min(end)..end].iter().enumerate() {
                let c = to_screen(tree.node(n).pos);
                if cull.contains(c) {
                    let w = if k == 0 { 3.0 } else { 1.5 };
                    painter.circle_stroke(c, 16.0 + w, Stroke::new(w, ACCENT));
                }
            }
        }

        if zoom < MIN_ZOOM {
            return;
        }
        let main_len = main.len();
        let mut offset = 0;
        for track in [Track::Main, Track::Asc] {
            for (i, &n) in self.order.nodes(track).iter().enumerate() {
                let c = to_screen(tree.node(n).pos);
                if !cull.contains(c) {
                    continue;
                }
                let Some(g) = self.badges.get(offset + i) else {
                    continue;
                };
                let done = track == Track::Main && self.follow && i < self.taken;
                let at = c + vec2(11.0, -11.0);
                let r = g.size().x.max(g.size().y) * 0.5 + 3.0;
                let fill = if done {
                    Color32::from_gray(50)
                } else {
                    Color32::from_rgb(20, 40, 28)
                };
                painter.circle(at, r, fill, Stroke::new(1.0, ACCENT));
                painter.galley(
                    Pos2::new(at.x - g.size().x * 0.5, at.y - g.size().y * 0.5),
                    g.clone(),
                    Color32::WHITE,
                );
            }
            offset = main_len;
        }
    }
}
