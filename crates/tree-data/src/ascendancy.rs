//! Display placement of ascendancy sub-trees.
//!
//! GGG's export places every ascendancy around the outer edge of the tree. The
//! game client instead shows only the chosen ascendancy, inside the central
//! class circle: its background art (centred at start node + `offset`) replaces
//! the class portrait, with the nodes on top at their usual relative positions.
//! [`PassiveTree::center_ascendancies`] moves each ascendancy there by one
//! translation (no scaling: the art is the same size as the class portrait, so
//! it already fills the circle). Node ids and the graph are unchanged; only
//! positions move. All ascendancies then overlap, so the view draws and
//! hit-tests only the selected one.

use std::collections::HashMap;

use crate::geometry::{EdgeShape, Pos};
use crate::tree::PassiveTree;

impl PassiveTree {
    /// Centre of the central class circle: the mean of the class start nodes
    /// (GGG places them on a ring around it), or the origin if there are none.
    pub fn center(&self) -> Pos {
        let starts = self.class_starts();
        if starts.is_empty() {
            return Pos::default();
        }
        let (sx, sy) = starts.iter().fold((0.0, 0.0), |(x, y), &(_, n)| {
            (x + self.node(n).pos.x, y + self.node(n).pos.y)
        });
        let k = starts.len() as f32;
        Pos::new(sx / k, sy / k)
    }

    /// Translate every ascendancy so the centre of its background art lands on
    /// [`Self::center`]. Moves the nodes, the groups that hold only that
    /// ascendancy's nodes, and the arcs between its nodes. Idempotent.
    pub fn center_ascendancies(&mut self) {
        let center = self.center();
        let mut shift: HashMap<String, Pos> = HashMap::new();
        for asc in self.classes.iter().flat_map(|c| &c.ascendancies) {
            let Some(start) = self.ascendancy_start(&asc.id) else {
                continue;
            };
            let p = self.node(start).pos;
            let d = Pos::new(
                center.x - (p.x + asc.offset[0]),
                center.y - (p.y + asc.offset[1]),
            );
            if d.x != 0.0 || d.y != 0.0 {
                shift.insert(asc.id.clone(), d);
            }
        }
        if shift.is_empty() {
            return;
        }
        let delta = |a: &Option<String>| a.as_deref().and_then(|a| shift.get(a)).copied();
        let moved: Vec<Option<Pos>> = self.nodes.iter().map(|n| delta(&n.ascendancy)).collect();
        for (n, d) in self.nodes.iter_mut().zip(&moved) {
            if let Some(d) = d {
                n.pos = Pos::new(n.pos.x + d.x, n.pos.y + d.y);
            }
        }
        for g in &mut self.groups {
            let mut ds = g.nodes.iter().map(|&i| moved[i as usize]);
            let Some(Some(d)) = ds.next() else { continue };
            if ds.all(|o| o.is_some_and(|o| o.x == d.x && o.y == d.y)) {
                g.pos = Pos::new(g.pos.x + d.x, g.pos.y + d.y);
            }
        }
        for e in &mut self.edges {
            let (Some(da), Some(db)) = (moved[e.a as usize], moved[e.b as usize]) else {
                continue;
            };
            if da.x != db.x || da.y != db.y {
                continue;
            }
            if let EdgeShape::Arc { center, .. } = &mut e.shape {
                *center = Pos::new(center.x + da.x, center.y + da.y);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Pos;
    use crate::raw::{AscendancyDef, ClassDef, NodeFlags, RawGroup, RawNode, RawTree};
    use crate::tree::PassiveTree;

    fn node(id: u32, group: u32, pos: [f32; 2], asc: Option<&str>, flags: NodeFlags) -> RawNode {
        RawNode {
            id,
            group: Some(group),
            pos: Some(pos),
            ascendancy: asc.map(str::to_owned),
            flags,
            ..RawNode::default()
        }
    }

    #[test]
    fn selected_ascendancy_lands_in_tree_center() {
        let class_start = |c: u32| NodeFlags {
            class_start: vec![c],
            ..NodeFlags::default()
        };
        let asc_start = NodeFlags {
            ascendancy_start: true,
            ..NodeFlags::default()
        };
        let raw = RawTree {
            classes: vec![ClassDef {
                name: "Monk".into(),
                ascendancies: vec![AscendancyDef {
                    id: "Monk3".into(),
                    name: "Acolyte of Chayula".into(),
                    offset: [0.0, 1332.0],
                }],
                ..ClassDef::default()
            }],
            groups: vec![
                RawGroup {
                    id: 1,
                    x: 0.0,
                    y: 0.0,
                    ..RawGroup::default()
                },
                RawGroup {
                    id: 2,
                    x: 9000.0,
                    y: 4000.0,
                    ..RawGroup::default()
                },
            ],
            nodes: vec![
                node(1, 1, [-100.0, 0.0], None, class_start(0)),
                node(2, 1, [100.0, 0.0], None, class_start(1)),
                node(10, 2, [9000.0, 4000.0], Some("Monk3"), asc_start),
                node(11, 2, [9100.0, 4050.0], Some("Monk3"), NodeFlags::default()),
            ],
            ..RawTree::default()
        };
        let mut t = PassiveTree::build(raw);
        t.center_ascendancies();
        let c = t.center();
        let start = t.ascendancy_start("Monk3").unwrap();
        // The art centre (start + offset) lands on the tree centre, so the
        // start node sits on the rim of the class circle, as in the game.
        let s = t.node(start).pos;
        assert!(s.dist(Pos::new(c.x, c.y - 1332.0)) < 1e-3, "start at {s:?}");
        let other = t.idx_of(11).unwrap();
        assert!((t.node(other).pos.x - (s.x + 100.0)).abs() < 1e-3);
        assert!((t.node(other).pos.y - (s.y + 50.0)).abs() < 1e-3);
        let g = t.groups.iter().find(|g| g.id == 2).unwrap();
        assert!(g.pos.dist(s) < 1e-3, "group moves with its nodes");
        // Main-tree nodes stay put; a second call changes nothing.
        assert_eq!(t.node(t.idx_of(1).unwrap()).pos.x, -100.0);
        t.center_ascendancies();
        assert!(t.node(start).pos.dist(s) < 1e-3);
    }
}
