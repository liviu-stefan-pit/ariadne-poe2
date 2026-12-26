//! Tree canvas: camera, spatial index, culling, painting and hit testing.
//!
//! Two painters share the camera and culling:
//! - [`TreeView::paint_art`] draws GGG's art (textured meshes, one per
//!   texture per layer, so egui does no tessellation work);
//! - [`TreeView::paint_vector`] draws circles and lines; used for the
//!   synthetic tree and while art is still loading.

use egui::epaint::Vertex;
use egui::{
    Color32, Mesh, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, TextureId, Ui, pos2, vec2,
};
use planner_core::Allocation;
use rstar::primitives::GeomWithData;
use rstar::{AABB, RTree};
use tree_data::geometry::point_on_circle;
use tree_data::{EdgeShape, NodeIdx, NodeKind, PassiveTree, Pos};

use crate::art::{Art, Sprite, WORLD_PER_PX};
use crate::focus::{FADED, HIDDEN, Look, SOFT};

type IndexedPoint = GeomWithData<[f32; 2], NodeIdx>;

/// Per-node overlay for the hover preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mark {
    #[default]
    None,
    /// Would be allocated by a left click.
    Path,
    /// Would be removed by a right click.
    Refund,
}

/// Tint for nodes and edges faded by focus mode.
const DIM: Color32 = Color32::from_rgb(80, 80, 88);
/// Light tint for search non-matches: the tree stays clearly readable.
const SOFT_DIM: Color32 = Color32::from_rgb(175, 175, 182);

pub struct Palette;

impl Palette {
    pub const BG: Color32 = Color32::from_rgb(12, 13, 17);
    pub const ALLOCATED: Color32 = Color32::from_rgb(232, 182, 64);
    pub const PATH: Color32 = Color32::from_rgb(90, 200, 235);
    pub const REFUND: Color32 = Color32::from_rgb(220, 70, 60);
    pub const PATHABLE: Color32 = Color32::from_rgb(190, 190, 200);
    pub const UNALLOCATED: Color32 = Color32::from_rgb(78, 80, 92);
    pub const BLOCKED: Color32 = Color32::from_rgb(70, 50, 90);
    pub const EDGE: Color32 = Color32::from_rgb(52, 54, 64);
    pub const EDGE_PATHABLE: Color32 = Color32::from_rgb(110, 112, 125);
    pub const HOVER: Color32 = Color32::WHITE;
    /// Search highlight: soft light green (#8FE3A8).
    pub const SEARCH: [u8; 3] = [143, 227, 168];
}

/// Node radius in world units (vector style and hit testing).
pub fn world_radius(kind: NodeKind) -> f32 {
    match kind {
        NodeKind::Normal | NodeKind::Attribute | NodeKind::AscendancyNormal => 50.0,
        NodeKind::Notable | NodeKind::JewelSocket | NodeKind::AscendancyNotable => 76.0,
        NodeKind::Keystone => 108.0,
        NodeKind::AscendancyStart => 45.0,
        NodeKind::ClassStart => 120.0,
        NodeKind::Mastery => 0.0,
    }
}

/// Large art drawn under the tree: ascendancy backgrounds and the central circle.
pub struct Backdrop {
    pub atlas: String,
    pub key: String,
    pub center: Pos,
    /// Ascendancy id this art belongs to (dimmed unless selected).
    pub ascendancy: Option<String>,
    /// Clockwise rotation in radians (PoE angle convention).
    pub rotation: f32,
}

/// Sprite keys resolved once per node, so painting does no string formatting.
struct NodeKeys {
    icon_active: Option<String>,
    icon_inactive: Option<String>,
    frames: [String; 3],
    effect_active: Option<String>,
    effect_inactive: Option<String>,
    /// Resolved on first use (zoom-independent): icon active/inactive, frame states.
    icon_res: [Option<Res>; 2],
    frame_res: [Option<Res>; 3],
}

/// A sprite's UV and size, cached per node.
type Res = (Rect, egui::Vec2);

/// Cached lookup; `None` results are retried (art may still be loading).
fn resolve(slot: &mut Option<Res>, art: &Art, atlas: &str, key: Option<&str>) -> Option<Res> {
    if slot.is_none() {
        *slot = art.frame_data(atlas, key?);
    }
    *slot
}

impl NodeKeys {
    fn new(n: &tree_data::Node) -> Self {
        let kind = n.kind();
        let cat = match kind {
            NodeKind::Keystone => "keystone",
            NodeKind::Notable | NodeKind::AscendancyNotable => "notable",
            _ => "normal",
        };
        Self {
            icon_active: n.icon.as_ref().map(|i| format!("{cat}Active:{i}")),
            icon_inactive: n.icon.as_ref().map(|i| format!("{cat}Inactive:{i}")),
            frames: [0, 1, 2].map(|s| frame_key(kind, n.flags.blighted, s)),
            effect_active: n
                .effect_image
                .as_ref()
                .map(|i| format!("masteryEffectActive:{i}")),
            effect_inactive: n
                .effect_image
                .as_ref()
                .map(|i| format!("masteryEffectInactive:{i}")),
            icon_res: [None; 2],
            frame_res: [None; 3],
        }
    }
}

/// Below this zoom node icons are skipped (frames alone carry the look).
const ICON_MIN_ZOOM: f32 = 0.04;

/// Below this zoom plain small nodes are not drawn unless active.
const SMALL_MIN_ZOOM: f32 = 0.03;

const LINE_KEYS: [&str; 3] = [
    "line:LineConnectorNormal",
    "line:LineConnectorIntermediate",
    "line:LineConnectorActive",
];

#[derive(Debug, Default, Clone, Copy)]
pub struct DrawStats {
    pub nodes: usize,
    pub edges: usize,
    pub paint_ms: f32,
}

pub enum Event {
    Allocate(NodeIdx),
    /// Right-click on a node: open its context menu.
    Menu(NodeIdx),
    /// Alt+click: hide the node (or, with Shift, its group).
    Hide(NodeIdx, bool),
}

pub struct TreeView {
    index: RTree<IndexedPoint>,
    radii: Vec<f32>,
    /// World-space bounding boxes of edges: `[min_x, min_y, max_x, max_y]`.
    edge_bounds: Vec<[f32; 4]>,
    /// Mastery nodes with the other members of their group.
    masteries: Vec<(NodeIdx, Vec<NodeIdx>)>,
    keys: Vec<NodeKeys>,
    /// Per node: 0 for the main tree, else 1 + index into `asc_ids`. All
    /// ascendancies share the centre, so only the selected one is shown.
    asc: Vec<u16>,
    asc_ids: Vec<String>,
    /// `asc` value of the selected ascendancy this frame (0 = none).
    asc_sel: u16,
    /// Reused every frame to avoid allocating.
    visible_buf: Vec<NodeIdx>,
    /// Camera: world point at the canvas center, and pixels per world unit.
    center: Pos,
    zoom: f32,
    needs_fit: bool,
    pub hovered: Option<NodeIdx>,
    pub stats: DrawStats,
}

/// Per-frame camera + culling state shared by both painters.
struct Frame {
    rect: Rect,
    center: Pos,
    zoom: f32,
    view: [f32; 4],
}

impl Frame {
    fn to_screen(&self, p: Pos) -> Pos2 {
        self.rect.center()
            + vec2(
                (p.x - self.center.x) * self.zoom,
                (p.y - self.center.y) * self.zoom,
            )
    }

    fn visible(&self, bb: [f32; 4]) -> bool {
        !(bb[2] < self.view[0]
            || bb[0] > self.view[2]
            || bb[3] < self.view[1]
            || bb[1] > self.view[3])
    }

    fn visible_around(&self, p: Pos, half: f32) -> bool {
        self.visible([p.x - half, p.y - half, p.x + half, p.y + half])
    }
}

/// Layered textured meshes; each layer keeps one mesh per texture.
#[derive(Default)]
struct Layer {
    meshes: Vec<Mesh>,
}

impl Layer {
    fn mesh(&mut self, tex: TextureId) -> &mut Mesh {
        if let Some(i) = self.meshes.iter().position(|m| m.texture_id == tex) {
            return &mut self.meshes[i];
        }
        self.meshes.push(Mesh::with_texture(tex));
        self.meshes.last_mut().expect("just pushed")
    }

    fn sprite(&mut self, s: Sprite, center: Pos2, size: egui::Vec2, tint: Color32) {
        self.mesh(s.tex)
            .add_rect_with_uv(Rect::from_center_size(center, size), s.uv, tint);
    }

    /// Arbitrary quad: corners in order with matching UVs.
    fn quad(&mut self, tex: TextureId, pts: [Pos2; 4], uvs: [Pos2; 4], tint: Color32) {
        let m = self.mesh(tex);
        let base = m.vertices.len() as u32;
        for (pos, uv) in pts.into_iter().zip(uvs) {
            m.vertices.push(Vertex {
                pos,
                uv,
                color: tint,
            });
        }
        m.add_triangle(base, base + 1, base + 2);
        m.add_triangle(base, base + 2, base + 3);
    }

    fn paint(self, painter: &Painter) {
        painter.extend(
            self.meshes
                .into_iter()
                .filter(|m| !m.is_empty())
                .map(Shape::mesh),
        );
    }
}

impl TreeView {
    pub fn new(tree: &PassiveTree) -> Self {
        let points = tree
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| !n.flags.mastery)
            .map(|(i, n)| IndexedPoint::new([n.pos.x, n.pos.y], i as NodeIdx))
            .collect();
        let radii = tree.nodes.iter().map(|n| world_radius(n.kind())).collect();
        let edge_bounds = tree
            .edges
            .iter()
            .map(|e| {
                let (a, b) = (tree.node(e.a).pos, tree.node(e.b).pos);
                let mut bb = [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)];
                if let EdgeShape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } = e.shape
                {
                    for k in 0..=16 {
                        let p = point_on_circle(center, radius, start + sweep * k as f32 / 16.0);
                        bb = [
                            bb[0].min(p.x),
                            bb[1].min(p.y),
                            bb[2].max(p.x),
                            bb[3].max(p.y),
                        ];
                    }
                }
                bb
            })
            .collect();
        let group_members: std::collections::HashMap<u32, &[NodeIdx]> = tree
            .groups
            .iter()
            .map(|g| (g.id, g.nodes.as_slice()))
            .collect();
        let masteries = tree
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.effect_image.is_some())
            .map(|(i, n)| {
                let others = group_members.get(&n.group).copied().unwrap_or_default();
                (
                    i as NodeIdx,
                    others
                        .iter()
                        .copied()
                        .filter(|&m| m != i as NodeIdx)
                        .collect(),
                )
            })
            .collect();
        let mut asc_ids: Vec<String> = Vec::new();
        let asc = tree
            .nodes
            .iter()
            .map(|n| match &n.ascendancy {
                None => 0,
                Some(a) => match asc_ids.iter().position(|x| x == a) {
                    Some(k) => k as u16 + 1,
                    None => {
                        asc_ids.push(a.clone());
                        asc_ids.len() as u16
                    }
                },
            })
            .collect();
        Self {
            index: RTree::bulk_load(points),
            asc,
            asc_ids,
            asc_sel: 0,
            radii,
            edge_bounds,
            masteries,
            keys: tree.nodes.iter().map(NodeKeys::new).collect(),
            visible_buf: Vec::new(),
            center: Pos::default(),
            zoom: 0.05,
            needs_fit: true,
            hovered: None,
            stats: DrawStats::default(),
        }
    }

    pub fn fit(&mut self) {
        self.needs_fit = true;
    }

    /// Hidden by focus mode (allocated nodes are never hidden).
    fn is_hidden(look: &Look, alloc: &Allocation, i: NodeIdx) -> bool {
        look.nodes[i as usize] & HIDDEN != 0 && !alloc.is_allocated(i) && !look.show_hidden
    }

    /// Node of an ascendancy other than the selected one: not drawn or hit.
    fn off_asc(&self, i: NodeIdx) -> bool {
        let a = self.asc[i as usize];
        a != 0 && a != self.asc_sel
    }

    pub fn focus(&mut self, p: Pos) {
        self.center = p;
        self.zoom = self.zoom.max(0.12);
    }

    /// Restore a saved camera; the view no longer fits itself on the first frame.
    pub fn set_camera(&mut self, x: f32, y: f32, zoom: f32) {
        self.center = Pos { x, y };
        self.zoom = zoom;
        self.needs_fit = false;
    }

    pub fn center(&self) -> Pos {
        self.center
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Screen position of a world point inside the view `rect` (for overlays).
    pub fn screen_pos(&self, rect: Rect, p: Pos) -> Pos2 {
        rect.center()
            + vec2(
                (p.x - self.center.x) * self.zoom,
                (p.y - self.center.y) * self.zoom,
            )
    }

    /// On-screen radius of node `i`.
    pub fn node_radius_px(&self, i: NodeIdx) -> f32 {
        (self.radii[i as usize] * self.zoom).max(3.0)
    }

    fn to_world(&self, rect: Rect, s: Pos2) -> Pos {
        let d = (s - rect.center()) / self.zoom;
        Pos::new(self.center.x + d.x, self.center.y + d.y)
    }

    fn fit_to(&mut self, tree: &PassiveTree, rect: Rect) {
        let (min, max) = tree.bounds();
        let size = vec2(max.x - min.x, max.y - min.y).max(vec2(1.0, 1.0));
        self.center = Pos::new((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);
        self.zoom = (rect.width() / size.x).min(rect.height() / size.y) * 0.95;
    }

    /// Handle input and paint. `marks` and `look` are indexed by node.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        tree: &PassiveTree,
        alloc: &Allocation,
        marks: &[Mark],
        look: &Look,
        art: &Art,
        backdrops: &[Backdrop],
    ) -> (Response, Option<Event>) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = response.rect;
        if self.needs_fit && rect.width() > 1.0 {
            self.fit_to(tree, rect);
            self.needs_fit = false;
        }
        self.asc_sel = alloc
            .ascendancy()
            .and_then(|a| self.asc_ids.iter().position(|x| x == a))
            .map_or(0, |k| k as u16 + 1);

        // --- camera input ---
        if response.dragged() {
            let d = response.drag_delta() / self.zoom;
            self.center.x -= d.x;
            self.center.y -= d.y;
        }
        if let Some(cursor) = response.hover_pos() {
            let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            let factor = (scroll * 0.0018).exp() * pinch;
            if (factor - 1.0).abs() > 1e-4 {
                let before = self.to_world(rect, cursor);
                self.zoom = (self.zoom * factor).clamp(0.01, 2.0);
                let after = self.to_world(rect, cursor);
                self.center.x += before.x - after.x;
                self.center.y += before.y - after.y;
            }
        }

        // --- hit testing ---
        self.hovered = response.hover_pos().and_then(|cursor| {
            if response.dragged() {
                return None;
            }
            let w = self.to_world(rect, cursor);
            let hit = self
                .index
                .nearest_neighbor_iter([w.x, w.y])
                .filter(|h| !self.off_asc(h.data))
                .take(6)
                .find(|h| !Self::is_hidden(look, alloc, h.data))?;
            let i = hit.data;
            let p = hit.geom();
            let dist = ((p[0] - w.x).powi(2) + (p[1] - w.y).powi(2)).sqrt();
            let reach = self.radii[i as usize].max(7.0 / self.zoom);
            (dist <= reach).then_some(i)
        });
        // The keys held at the click itself: by the time the frame is drawn, a quick Alt+click
        // may already have let go of Alt, and it would allocate instead of hide.
        let (alt, shift) = ui.input(|i| {
            let at_click = i.events.iter().rev().find_map(|e| match e {
                egui::Event::PointerButton {
                    pressed: false,
                    modifiers,
                    ..
                } => Some(*modifiers),
                _ => None,
            });
            let m = at_click.unwrap_or(i.modifiers);
            (m.alt, m.shift)
        });
        let event = match self.hovered {
            Some(n) if response.clicked() && alt => Some(Event::Hide(n, shift)),
            Some(n) if response.clicked() => Some(Event::Allocate(n)),
            Some(n) if response.secondary_clicked() => Some(Event::Menu(n)),
            _ => None,
        };

        // --- painting ---
        let t0 = web_time::Instant::now();
        let margin = 1600.0; // largest sprite half-size (ascendancy backgrounds)
        let wmin = self.to_world(rect, rect.min);
        let wmax = self.to_world(rect, rect.max);
        let frame = Frame {
            rect,
            center: self.center,
            zoom: self.zoom,
            view: [
                wmin.x - margin,
                wmin.y - margin,
                wmax.x + margin,
                wmax.y + margin,
            ],
        };
        painter.rect_filled(rect, 0.0, Palette::BG);
        if art.has("frame") && art.has("line") && art.has("skills") {
            self.paint_art(&painter, &frame, tree, alloc, marks, look, art, backdrops);
        } else {
            self.paint_vector(&painter, &frame, tree, alloc, marks, look);
        }
        self.stats.paint_ms = t0.elapsed().as_secs_f32() * 1000.0;
        (response, event)
    }

    fn visible_nodes(&self, f: &Frame) -> impl Iterator<Item = NodeIdx> + '_ {
        let env = AABB::from_corners([f.view[0], f.view[1]], [f.view[2], f.view[3]]);
        self.index.locate_in_envelope(env).map(|p| p.data)
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_art(
        &mut self,
        painter: &Painter,
        f: &Frame,
        tree: &PassiveTree,
        alloc: &Allocation,
        marks: &[Mark],
        look: &Look,
        art: &Art,
        backdrops: &[Backdrop],
    ) {
        let z = f.zoom;
        let white = Color32::WHITE;

        // 1. tiled background
        if let Some(tex) = art.texture("background", z) {
            let tile = 128.0 * WORLD_PER_PX;
            let w0 = Pos::new(
                f.center.x - f.rect.width() / 2.0 / z,
                f.center.y - f.rect.height() / 2.0 / z,
            );
            let uv = Rect::from_min_max(
                pos2(w0.x / tile, w0.y / tile),
                pos2(
                    w0.x / tile + f.rect.width() / z / tile,
                    w0.y / tile + f.rect.height() / z / tile,
                ),
            );
            let mut m = Mesh::with_texture(tex);
            m.add_rect_with_uv(f.rect, uv, Color32::from_gray(150));
            painter.add(Shape::mesh(m));
        }

        // 2. backdrops (ascendancy art, central circle)
        let mut back = Layer::default();
        for b in backdrops {
            let Some(s) = art.sprite(&b.atlas, &b.key, z) else {
                continue;
            };
            if !f.visible_around(b.center, s.size.x / 2.0) {
                continue;
            }
            let tint = match &b.ascendancy {
                Some(a) if alloc.ascendancy() != Some(a.as_str()) => Color32::from_gray(90),
                _ => white,
            };
            if b.rotation == 0.0 {
                back.sprite(s, f.to_screen(b.center), s.size * z, tint);
            } else {
                let (sin, cos) = b.rotation.sin_cos();
                let h = s.size / 2.0;
                let corner = |x: f32, y: f32| {
                    f.to_screen(Pos::new(
                        b.center.x + x * cos - y * sin,
                        b.center.y + x * sin + y * cos,
                    ))
                };
                let pts = [
                    corner(-h.x, -h.y),
                    corner(h.x, -h.y),
                    corner(h.x, h.y),
                    corner(-h.x, h.y),
                ];
                let uvs = [
                    s.uv.left_top(),
                    s.uv.right_top(),
                    s.uv.right_bottom(),
                    s.uv.left_bottom(),
                ];
                back.quad(s.tex, pts, uvs, tint);
            }
        }
        back.paint(painter);

        // 3. mastery / group-centre patterns
        let mut masteries = Layer::default();
        for (i, others) in &self.masteries {
            let n = tree.node(*i);
            let k = &self.keys[*i as usize];
            if self.off_asc(*i) || !f.visible_around(n.pos, 300.0) {
                continue;
            }
            let lit = others.iter().any(|&m| alloc.is_allocated(m));
            let sprite = if lit {
                k.effect_active
                    .as_deref()
                    .and_then(|key| art.sprite("mastery-effect-active", key, z))
            } else {
                k.effect_inactive
                    .as_deref()
                    .and_then(|key| art.sprite("mastery-effect-disabled", key, z))
            };
            if let Some(s) = sprite {
                masteries.sprite(s, f.to_screen(n.pos), s.size * z, white);
            }
        }
        masteries.paint(painter);

        // 4. connectors
        let mut lines = Layer::default();
        let mut edges_drawn = 0;
        let strips = [0, 1, 2].map(|s| art.sprite("line", LINE_KEYS[s], z));
        for ((e, bb), &le) in tree.edges.iter().zip(&self.edge_bounds).zip(&look.edges) {
            if e.hidden
                || !f.visible(*bb)
                || self.off_asc(e.a)
                || self.off_asc(e.b)
                || (le & HIDDEN != 0
                    && (Self::is_hidden(look, alloc, e.a) || Self::is_hidden(look, alloc, e.b)))
            {
                continue;
            }
            edges_drawn += 1;
            let (aa, ab) = (alloc.is_allocated(e.a), alloc.is_allocated(e.b));
            let (ma, mb) = (marks[e.a as usize], marks[e.b as usize]);
            let faded = le & FADED != 0 && !(aa && ab);
            let soft = le & SOFT != 0 && !(aa && ab);
            let ghost = look.show_hidden && le & HIDDEN != 0 && !(aa && ab);
            let (state, tint) = if ghost {
                (0, Color32::from_white_alpha(22))
            } else if faded {
                (0, DIM)
            } else if soft
                && ma != Mark::Path
                && mb != Mark::Path
                && ma != Mark::Refund
                && mb != Mark::Refund
            {
                (0, SOFT_DIM)
            } else if ma == Mark::Refund || mb == Mark::Refund {
                (2, Palette::REFUND)
            } else if aa && ab {
                (2, white)
            } else if (ma == Mark::Path || aa) && (mb == Mark::Path || ab) {
                (1, white)
            } else {
                (0, white)
            };
            let Some(strip) = strips[state] else { continue };
            let half_w = strip.size.y / 2.0;
            let (pa, pb) = (tree.node(e.a).pos, tree.node(e.b).pos);
            match e.shape {
                EdgeShape::Line => straight_line(&mut lines, f, strip, pa, pb, half_w, tint),
                EdgeShape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => arc_line(
                    &mut lines, f, strip, center, radius, start, sweep, half_w, tint,
                ),
            }
        }
        lines.paint(painter);

        // 5. nodes: icon, then frame
        let mut icons = Layer::default();
        let mut frames = Layer::default();
        let mut nodes_drawn = 0;
        let tex = ["skills", "skills-disabled", "frame"].map(|a| art.texture(a, z));
        let mut visible = std::mem::take(&mut self.visible_buf);
        visible.clear();
        visible.extend(self.visible_nodes(f));
        for &i in &visible {
            let n = tree.node(i);
            let kind = n.kind();
            if kind == NodeKind::ClassStart || self.off_asc(i) || Self::is_hidden(look, alloc, i) {
                continue;
            }
            nodes_drawn += 1;
            let mark = marks[i as usize];
            let allocated = alloc.is_allocated(i);
            let state = if allocated || mark == Mark::Refund {
                2
            } else if mark == Mark::Path || alloc.is_pathable(tree, i) || self.hovered == Some(i) {
                1
            } else {
                0
            };
            // LOD: unallocated small nodes are about a pixel wide when zoomed out;
            // the connectors already show them.
            if z < SMALL_MIN_ZOOM
                && state == 0
                && matches!(
                    kind,
                    NodeKind::Normal | NodeKind::Attribute | NodeKind::AscendancyNormal
                )
            {
                continue;
            }
            // Allocated nodes a filter would hide stay, dimmed and outlined.
            let held = allocated && look.nodes[i as usize] & HIDDEN != 0;
            let faded = look.nodes[i as usize] & FADED != 0 && !allocated && mark == Mark::None;
            let soft = look.nodes[i as usize] & SOFT != 0 && !allocated && mark == Mark::None;
            let ghost = look.show_hidden && look.nodes[i as usize] & HIDDEN != 0 && !allocated;
            let tint = if ghost {
                Color32::from_white_alpha(70)
            } else if mark == Mark::Refund {
                Palette::REFUND
            } else if faded {
                DIM
            } else if soft {
                SOFT_DIM
            } else if held {
                Color32::from_gray(150)
            } else {
                white
            };
            let c = f.to_screen(n.pos);
            if ghost {
                painter.circle_stroke(
                    c,
                    self.radii[i as usize] * z + 2.0,
                    Stroke::new(1.2, Color32::from_rgb(110, 130, 170)),
                );
            }
            if held {
                painter.circle_stroke(
                    c,
                    self.radii[i as usize] * z + 3.0,
                    Stroke::new(1.5, Color32::from_rgb(120, 150, 220)),
                );
            }

            let k = &mut self.keys[i as usize];
            // LOD: icons are a few pixels wide when the whole tree is in view.
            let icon = if z < ICON_MIN_ZOOM {
                None
            } else if state > 0 {
                resolve(&mut k.icon_res[0], art, "skills", k.icon_active.as_deref()).zip(tex[0])
            } else {
                resolve(
                    &mut k.icon_res[1],
                    art,
                    "skills-disabled",
                    k.icon_inactive.as_deref(),
                )
                .zip(tex[1])
            };
            if let Some(((uv, size), tex)) = icon {
                icons.sprite(Sprite { tex, uv, size }, c, size * z, tint);
            }
            let key = Some(k.frames[state as usize].as_str());
            if let Some(((uv, size), tex)) =
                resolve(&mut k.frame_res[state as usize], art, "frame", key).zip(tex[2])
            {
                frames.sprite(Sprite { tex, uv, size }, c, size * z, tint);
                self.radii[i as usize] = size.x * 0.42;
            }
        }
        self.visible_buf = visible;
        icons.paint(painter);
        frames.paint(painter);
        if z >= ICON_MIN_ZOOM {
            for &i in &self.visible_buf {
                let Some(a) = alloc.attribute(i).filter(|_| alloc.is_allocated(i)) else {
                    continue;
                };
                let col = match a {
                    planner_core::Attribute::Strength => Color32::from_rgb(220, 70, 60),
                    planner_core::Attribute::Dexterity => Color32::from_rgb(80, 200, 100),
                    planner_core::Attribute::Intelligence => Color32::from_rgb(90, 140, 240),
                };
                let r = self.radii[i as usize] * z;
                let c = f.to_screen(tree.node(i).pos) + egui::vec2(r * 0.7, -r * 0.7);
                let dot = (r * 0.25).max(2.5);
                painter.circle_filled(c, dot, col);
                painter.circle_stroke(c, dot, Stroke::new(1.0, Color32::from_black_alpha(200)));
            }
        }

        for &i in &look.rings {
            let p = tree.node(i).pos;
            if !self.off_asc(i) && f.visible_around(p, 200.0) {
                search_ring(painter, f.to_screen(p), self.radii[i as usize] * z);
            }
        }
        if let Some(h) = self.hovered {
            let c = f.to_screen(tree.node(h).pos);
            let r = self.radii[h as usize] * z;
            painter.circle_stroke(c, r + 2.0, Stroke::new(2.0, Color32::from_white_alpha(180)));
        }
        self.stats.nodes = nodes_drawn;
        self.stats.edges = edges_drawn;
    }

    fn paint_vector(
        &mut self,
        painter: &Painter,
        f: &Frame,
        tree: &PassiveTree,
        alloc: &Allocation,
        marks: &[Mark],
        look: &Look,
    ) {
        let px = |world: f32, min_px: f32| (world * f.zoom).max(min_px);
        let mut dim = Vec::new();
        let mut lit = Vec::new();
        let mut edges_drawn = 0;
        for ((e, bb), &le) in tree.edges.iter().zip(&self.edge_bounds).zip(&look.edges) {
            if e.hidden
                || !f.visible(*bb)
                || self.off_asc(e.a)
                || self.off_asc(e.b)
                || (le & HIDDEN != 0
                    && (Self::is_hidden(look, alloc, e.a) || Self::is_hidden(look, alloc, e.b)))
            {
                continue;
            }
            edges_drawn += 1;
            let (aa, ab) = (alloc.is_allocated(e.a), alloc.is_allocated(e.b));
            let (ma, mb) = (marks[e.a as usize], marks[e.b as usize]);
            let faded = le & FADED != 0 && !(aa && ab);
            let soft = le & SOFT != 0 && !(aa && ab);
            let ghost = look.show_hidden && le & HIDDEN != 0 && !(aa && ab);
            let (color, width, bucket) = if ghost {
                (Color32::from_gray(24), px(4.0, 1.0), &mut dim)
            } else if faded {
                (Color32::from_gray(30), px(6.0, 1.0), &mut dim)
            } else if soft && ma == Mark::None && mb == Mark::None {
                (Palette::EDGE.gamma_multiply(0.7), px(6.0, 1.0), &mut dim)
            } else if ma == Mark::Refund || mb == Mark::Refund {
                (Palette::REFUND, px(10.0, 2.0), &mut lit)
            } else if (ma == Mark::Path || aa) && (mb == Mark::Path || ab) && !(aa && ab) {
                (Palette::PATH, px(10.0, 2.0), &mut lit)
            } else if aa && ab {
                (Palette::ALLOCATED, px(10.0, 2.0), &mut lit)
            } else if aa || ab {
                (Palette::EDGE_PATHABLE, px(6.0, 1.0), &mut dim)
            } else {
                (Palette::EDGE, px(6.0, 1.0), &mut dim)
            };
            let stroke = Stroke::new(width, color);
            let pa = f.to_screen(tree.node(e.a).pos);
            let pb = f.to_screen(tree.node(e.b).pos);
            match e.shape {
                EdgeShape::Line => bucket.push(Shape::line_segment([pa, pb], stroke)),
                EdgeShape::Arc {
                    center,
                    radius,
                    start,
                    sweep,
                } => {
                    let n = ((sweep.abs() * radius * f.zoom / 6.0) as usize).clamp(2, 64);
                    let pts = (0..=n)
                        .map(|k| {
                            f.to_screen(point_on_circle(
                                center,
                                radius,
                                start + sweep * k as f32 / n as f32,
                            ))
                        })
                        .collect();
                    bucket.push(Shape::line(pts, stroke));
                }
            }
        }
        painter.extend(dim);
        painter.extend(lit);

        let mut nodes_drawn = 0;
        let mut shapes = Vec::new();
        for i in self.visible_nodes(f) {
            if self.off_asc(i) || Self::is_hidden(look, alloc, i) {
                continue;
            }
            nodes_drawn += 1;
            let node = tree.node(i);
            let kind = node.kind();
            let c = f.to_screen(node.pos);
            let r = px(world_radius(kind) * 0.45, 1.5);
            let fill = match marks[i as usize] {
                Mark::Path => Palette::PATH,
                Mark::Refund => Palette::REFUND,
                Mark::None if alloc.is_allocated(i) => Palette::ALLOCATED,
                Mark::None if !alloc.traversable(tree, i) => Palette::BLOCKED,
                Mark::None if alloc.is_pathable(tree, i) => Palette::PATHABLE,
                Mark::None => Palette::UNALLOCATED,
            };
            let plain = marks[i as usize] == Mark::None && !alloc.is_allocated(i);
            let ghost =
                look.show_hidden && look.nodes[i as usize] & HIDDEN != 0 && !alloc.is_allocated(i);
            let fill = if ghost {
                fill.gamma_multiply(0.25)
            } else if look.nodes[i as usize] & FADED != 0 && plain {
                fill.gamma_multiply(0.3)
            } else if look.nodes[i as usize] & SOFT != 0 && plain {
                fill.gamma_multiply(0.7)
            } else {
                fill
            };
            shapes.push(Shape::circle_filled(c, r, fill));
            if ghost {
                shapes.push(Shape::circle_stroke(
                    c,
                    r + 2.0,
                    Stroke::new(1.2, Color32::from_rgb(110, 130, 170)),
                ));
            }
            if look.rings.binary_search(&i).is_ok() {
                search_ring(painter, c, r);
            }
            let ring = match kind {
                NodeKind::Notable | NodeKind::JewelSocket | NodeKind::AscendancyNotable => {
                    Some(Color32::from_rgb(150, 130, 90))
                }
                NodeKind::Keystone | NodeKind::ClassStart => Some(Color32::from_rgb(200, 170, 110)),
                _ => None,
            };
            if let Some(ring) = ring.filter(|_| r > 3.0) {
                shapes.push(Shape::circle_stroke(
                    c,
                    r,
                    Stroke::new((r * 0.18).max(1.0), ring),
                ));
            }
            if self.hovered == Some(i) {
                shapes.push(Shape::circle_stroke(
                    c,
                    r + 2.0,
                    Stroke::new(2.0, Palette::HOVER),
                ));
            }
        }
        painter.extend(shapes);
        self.stats.nodes = nodes_drawn;
        self.stats.edges = edges_drawn;
    }
}

/// Thin green ring just outside the node frame; constant 1.5 px at every zoom.
fn search_ring(painter: &Painter, c: Pos2, r: f32) {
    let [r8, g8, b8] = Palette::SEARCH;
    painter.circle_stroke(c, r + 1.5, Stroke::new(1.5, Color32::from_rgb(r8, g8, b8)));
}

/// Frame sprite for a node kind and state (0 unallocated, 1 can allocate, 2 allocated).
fn frame_key(kind: NodeKind, blighted: bool, state: u8) -> String {
    let triple = |base: &str| {
        let s = ["Unallocated", "CanAllocate", "Allocated"][state as usize];
        format!("frame:{base}{s}")
    };
    match kind {
        NodeKind::Normal | NodeKind::Attribute => {
            format!(
                "frame:{}",
                [
                    "PSSkillFrame",
                    "PSSkillFrameHighlighted",
                    "PSSkillFrameActive"
                ][state as usize]
            )
        }
        NodeKind::Notable if blighted => triple("BlightedNotableFrame"),
        NodeKind::Notable => triple("NotableFrame"),
        NodeKind::Keystone => triple("KeystoneFrame"),
        NodeKind::JewelSocket => triple("JewelFrame"),
        NodeKind::AscendancyNormal => triple("AscendancyFrameNormal"),
        NodeKind::AscendancyNotable => triple("AscendancyFrameNotable"),
        NodeKind::AscendancyStart => "frame:AscendancyStartNode".to_owned(),
        NodeKind::ClassStart | NodeKind::Mastery => String::new(),
    }
}

/// Textured straight connector. The strip texture is uniform along its
/// length, so long lines are split into strip-length pieces.
fn straight_line(
    layer: &mut Layer,
    f: &Frame,
    strip: Sprite,
    a: Pos,
    b: Pos,
    half_w: f32,
    tint: Color32,
) {
    let len = a.dist(b);
    if len < 1.0 {
        return;
    }
    let (dx, dy) = ((b.x - a.x) / len, (b.y - a.y) / len);
    let (nx, ny) = (-dy * half_w, dx * half_w);
    let pieces = (len / strip.size.x).ceil().max(1.0) as usize;
    for k in 0..pieces {
        let t0 = len * k as f32 / pieces as f32;
        let t1 = len * (k + 1) as f32 / pieces as f32;
        let p0 = Pos::new(a.x + dx * t0, a.y + dy * t0);
        let p1 = Pos::new(a.x + dx * t1, a.y + dy * t1);
        let u1 = strip.uv.min.x + strip.uv.width() * ((t1 - t0) / strip.size.x);
        let pts = [
            f.to_screen(Pos::new(p0.x + nx, p0.y + ny)),
            f.to_screen(Pos::new(p1.x + nx, p1.y + ny)),
            f.to_screen(Pos::new(p1.x - nx, p1.y - ny)),
            f.to_screen(Pos::new(p0.x - nx, p0.y - ny)),
        ];
        let uvs = [
            pos2(strip.uv.min.x, strip.uv.min.y),
            pos2(u1, strip.uv.min.y),
            pos2(u1, strip.uv.max.y),
            pos2(strip.uv.min.x, strip.uv.max.y),
        ];
        layer.quad(strip.tex, pts, uvs, tint);
    }
}

/// Textured arc: a strip of quads following the circle, sampling the
/// connector texture's cross-section (the orbit sprites share that profile).
#[allow(clippy::too_many_arguments)]
fn arc_line(
    layer: &mut Layer,
    f: &Frame,
    strip: Sprite,
    center: Pos,
    radius: f32,
    start: f32,
    sweep: f32,
    half_w: f32,
    tint: Color32,
) {
    let screen_len = sweep.abs() * radius * f.zoom;
    let n = ((screen_len / 8.0) as usize).clamp(1, 48);
    let u = strip.uv.center().x;
    let (inner, outer) = (radius - half_w, radius + half_w);
    let mut prev: Option<(Pos2, Pos2)> = None;
    for k in 0..=n {
        let a = start + sweep * k as f32 / n as f32;
        let pi = f.to_screen(point_on_circle(center, inner, a));
        let po = f.to_screen(point_on_circle(center, outer, a));
        if let Some((qi, qo)) = prev {
            layer.quad(
                strip.tex,
                [qo, po, pi, qi],
                [
                    pos2(u, strip.uv.min.y),
                    pos2(u, strip.uv.min.y),
                    pos2(u, strip.uv.max.y),
                    pos2(u, strip.uv.max.y),
                ],
                tint,
            );
        }
        prev = Some((pi, po));
    }
}
