//! Tree canvas: camera, spatial index, culling, painting and hit testing.

use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, vec2};
use planner_core::Allocation;
use rstar::primitives::GeomWithData;
use rstar::{AABB, RTree};
use tree_data::geometry::point_on_circle;
use tree_data::{EdgeShape, NodeIdx, NodeKind, PassiveTree, Pos};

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
}

/// Node radius in world units.
pub fn world_radius(kind: NodeKind) -> f32 {
    match kind {
        NodeKind::Normal | NodeKind::Attribute => 22.0,
        NodeKind::Notable => 34.0,
        NodeKind::JewelSocket => 32.0,
        NodeKind::Keystone => 48.0,
        NodeKind::AscendancyStart => 30.0,
        NodeKind::ClassStart => 60.0,
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DrawStats {
    pub nodes: usize,
    pub edges: usize,
    pub paint_ms: f32,
}

pub enum Event {
    Allocate(NodeIdx),
    Refund(NodeIdx),
}

pub struct TreeView {
    index: RTree<IndexedPoint>,
    radii: Vec<f32>,
    /// World-space bounding boxes of edges: `[min_x, min_y, max_x, max_y]`.
    edge_bounds: Vec<[f32; 4]>,
    /// Camera: world point at the canvas center, and pixels per world unit.
    center: Pos,
    zoom: f32,
    needs_fit: bool,
    pub hovered: Option<NodeIdx>,
    pub stats: DrawStats,
}

impl TreeView {
    pub fn new(tree: &PassiveTree) -> Self {
        let points = tree
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| IndexedPoint::new([n.pos.x, n.pos.y], i as NodeIdx))
            .collect();
        let radii = tree.nodes.iter().map(|n| world_radius(n.kind())).collect();
        let edge_bounds = tree
            .edges
            .iter()
            .map(|e| {
                let (a, b) = (tree.node(e.a).pos, tree.node(e.b).pos);
                let mut bb = [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)];
                if let EdgeShape::Arc { center, radius, start, sweep } = e.shape {
                    for k in 0..=16 {
                        let p = point_on_circle(center, radius, start + sweep * k as f32 / 16.0);
                        bb = [bb[0].min(p.x), bb[1].min(p.y), bb[2].max(p.x), bb[3].max(p.y)];
                    }
                }
                bb
            })
            .collect();
        Self {
            index: RTree::bulk_load(points),
            radii,
            edge_bounds,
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

    pub fn focus(&mut self, p: Pos) {
        self.center = p;
        self.zoom = self.zoom.max(0.25);
    }

    fn to_screen(&self, rect: Rect, p: Pos) -> Pos2 {
        rect.center() + vec2((p.x - self.center.x) * self.zoom, (p.y - self.center.y) * self.zoom)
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

    /// Handle input and paint. `marks` is indexed by node.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        tree: &PassiveTree,
        alloc: &Allocation,
        marks: &[Mark],
    ) -> (Response, Option<Event>) {
        let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
        let rect = response.rect;
        if self.needs_fit && rect.width() > 1.0 {
            self.fit_to(tree, rect);
            self.needs_fit = false;
        }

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
                self.zoom = (self.zoom * factor).clamp(0.01, 4.0);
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
            let hit = self.index.nearest_neighbor([w.x, w.y])?;
            let i = hit.data;
            let p = hit.geom();
            let dist = ((p[0] - w.x).powi(2) + (p[1] - w.y).powi(2)).sqrt();
            let reach = self.radii[i as usize].max(7.0 / self.zoom);
            (dist <= reach).then_some(i)
        });
        let event = match self.hovered {
            Some(n) if response.clicked() => Some(Event::Allocate(n)),
            Some(n) if response.secondary_clicked() => Some(Event::Refund(n)),
            _ => None,
        };

        // --- painting ---
        let t0 = std::time::Instant::now();
        painter.rect_filled(rect, 0.0, Palette::BG);
        let margin = 60.0 / self.zoom.min(1.0);
        let wmin = self.to_world(rect, rect.min);
        let wmax = self.to_world(rect, rect.max);
        let (vx0, vy0, vx1, vy1) = (wmin.x - margin, wmin.y - margin, wmax.x + margin, wmax.y + margin);

        let px = |world: f32, min_px: f32| (world * self.zoom).max(min_px);
        let mut dim = Vec::new();
        let mut lit = Vec::new();
        let mut edges_drawn = 0;
        for (e, bb) in tree.edges.iter().zip(&self.edge_bounds) {
            if bb[2] < vx0 || bb[0] > vx1 || bb[3] < vy0 || bb[1] > vy1 {
                continue;
            }
            edges_drawn += 1;
            let (aa, ab) = (alloc.is_allocated(e.a), alloc.is_allocated(e.b));
            let (ma, mb) = (marks[e.a as usize], marks[e.b as usize]);
            let (color, width, bucket) = if ma == Mark::Refund || mb == Mark::Refund {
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
            let pa = self.to_screen(rect, tree.node(e.a).pos);
            let pb = self.to_screen(rect, tree.node(e.b).pos);
            match e.shape {
                EdgeShape::Line => bucket.push(Shape::line_segment([pa, pb], stroke)),
                EdgeShape::Arc { center, radius, start, sweep } => {
                    let screen_len = sweep.abs() * radius * self.zoom;
                    let n = ((screen_len / 6.0) as usize).clamp(2, 64);
                    let pts = (0..=n)
                        .map(|k| {
                            let a = start + sweep * k as f32 / n as f32;
                            self.to_screen(rect, point_on_circle(center, radius, a))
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
        let env = AABB::from_corners([vx0, vy0], [vx1, vy1]);
        for item in self.index.locate_in_envelope(env) {
            let i = item.data;
            nodes_drawn += 1;
            let node = tree.node(i);
            let kind = node.kind();
            let c = self.to_screen(rect, node.pos);
            let r = px(self.radii[i as usize], 1.5);
            let fill = match marks[i as usize] {
                Mark::Path => Palette::PATH,
                Mark::Refund => Palette::REFUND,
                Mark::None if alloc.is_allocated(i) => Palette::ALLOCATED,
                Mark::None if !alloc.traversable(tree, i) => Palette::BLOCKED,
                Mark::None if alloc.is_pathable(tree, i) => Palette::PATHABLE,
                Mark::None => Palette::UNALLOCATED,
            };
            shapes.push(Shape::circle_filled(c, r, fill));
            let ring = match kind {
                NodeKind::Notable | NodeKind::JewelSocket => Some(Color32::from_rgb(150, 130, 90)),
                NodeKind::Keystone | NodeKind::ClassStart => Some(Color32::from_rgb(200, 170, 110)),
                _ => None,
            };
            if let Some(ring) = ring.filter(|_| r > 3.0) {
                shapes.push(Shape::circle_stroke(c, r, Stroke::new((r * 0.18).max(1.0), ring)));
            }
            if self.hovered == Some(i) {
                shapes.push(Shape::circle_stroke(c, r + 2.0, Stroke::new(2.0, Palette::HOVER)));
            }
        }
        painter.extend(shapes);

        self.stats = DrawStats {
            nodes: nodes_drawn,
            edges: edges_drawn,
            paint_ms: t0.elapsed().as_secs_f32() * 1000.0,
        };
        (response, event)
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }
}
