//! Runtime passive tree: dense node indices, precomputed positions, adjacency
//! and edge geometry. Built once from a [`RawTree`].

use std::collections::{HashMap, HashSet};

use crate::geometry::{EdgeShape, Pos, node_position, orbit_radius};
use crate::raw::{
    ClassDef, Connection, Constants, GroupId, NodeFlags, NodeId, PointGrants, RawTree,
    SkillOverride,
};

/// Dense index into [`PassiveTree::nodes`]. All hot-path code uses these.
pub type NodeIdx = u32;

#[derive(Debug, Clone)]
pub struct Node {
    pub id: NodeId,
    pub name: String,
    pub icon: Option<String>,
    pub stats: Vec<String>,
    pub group: GroupId,
    pub orbit: u32,
    pub orbit_index: u32,
    pub flags: NodeFlags,
    pub ascendancy: Option<String>,
    pub effect_image: Option<String>,
    pub pos: Pos,
    pub grants: PointGrants,
    /// Nodes that must all be allocated before this one can be.
    pub unlock: Vec<NodeIdx>,
}

impl Node {
    pub fn kind(&self) -> NodeKind {
        let f = &self.flags;
        if f.is_class_start() {
            NodeKind::ClassStart
        } else if f.mastery {
            NodeKind::Mastery
        } else if f.ascendancy_start {
            NodeKind::AscendancyStart
        } else if self.ascendancy.is_some() {
            if f.notable || f.multiple_choice {
                NodeKind::AscendancyNotable
            } else {
                NodeKind::AscendancyNormal
            }
        } else if f.keystone {
            NodeKind::Keystone
        } else if f.jewel_socket {
            NodeKind::JewelSocket
        } else if f.notable {
            NodeKind::Notable
        } else if f.attribute {
            NodeKind::Attribute
        } else {
            NodeKind::Normal
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Normal,
    Attribute,
    Notable,
    Keystone,
    JewelSocket,
    ClassStart,
    /// Decorative group-centre art; never allocated.
    Mastery,
    AscendancyStart,
    AscendancyNormal,
    AscendancyNotable,
}

#[derive(Debug, Clone)]
pub struct Group {
    pub id: GroupId,
    pub pos: Pos,
    pub orbits: Vec<u32>,
    pub nodes: Vec<NodeIdx>,
}

#[derive(Debug, Clone, Copy)]
pub struct Edge {
    pub a: NodeIdx,
    pub b: NodeIdx,
    pub shape: EdgeShape,
    /// Part of the graph but not drawn (class starts, masteries, hidden
    /// connections, links between the main tree and an ascendancy).
    pub hidden: bool,
}

#[derive(Debug, Clone)]
pub struct PassiveTree {
    pub version: String,
    pub constants: Constants,
    pub classes: Vec<ClassDef>,
    pub nodes: Vec<Node>,
    pub groups: Vec<Group>,
    /// Undirected adjacency in dense indices, sorted and deduplicated.
    pub adjacency: Vec<Vec<NodeIdx>>,
    /// One entry per undirected connection.
    pub edges: Vec<Edge>,
    pub skill_overrides: Vec<SkillOverride>,
    /// Problems found while building (dangling connections, missing groups...).
    pub warnings: Vec<String>,
    id_to_idx: HashMap<NodeId, NodeIdx>,
    /// Per class: node -> index into `skill_overrides`.
    class_overrides: Vec<HashMap<NodeIdx, usize>>,
}

impl PassiveTree {
    pub fn build(raw: RawTree) -> Self {
        let mut warnings = Vec::new();
        let mut groups: Vec<Group> = raw
            .groups
            .iter()
            .map(|g| Group {
                id: g.id,
                pos: Pos::new(g.x, g.y),
                orbits: g.orbits.clone(),
                nodes: Vec::new(),
            })
            .collect();
        let group_idx: HashMap<GroupId, usize> =
            groups.iter().enumerate().map(|(i, g)| (g.id, i)).collect();

        let mut nodes = Vec::with_capacity(raw.nodes.len());
        let mut id_to_idx = HashMap::with_capacity(raw.nodes.len());
        let mut raw_conns = Vec::with_capacity(raw.nodes.len());
        let mut raw_unlock = Vec::with_capacity(raw.nodes.len());
        for rn in raw.nodes {
            let Some(gi) = rn.group.and_then(|g| group_idx.get(&g).copied()) else {
                warnings.push(format!("node {} has no (known) group; skipped", rn.id));
                continue;
            };
            if id_to_idx.contains_key(&rn.id) {
                warnings.push(format!("duplicate node id {}; later one skipped", rn.id));
                continue;
            }
            let idx = nodes.len() as NodeIdx;
            id_to_idx.insert(rn.id, idx);
            groups[gi].nodes.push(idx);
            let pos = match rn.pos {
                Some([x, y]) => Pos::new(x, y),
                None => node_position(&raw.constants, groups[gi].pos, rn.orbit, rn.orbit_index),
            };
            raw_conns.push(rn.connections);
            raw_unlock.push(rn.unlock);
            nodes.push(Node {
                id: rn.id,
                name: rn.name,
                icon: rn.icon,
                stats: rn.stats,
                group: groups[gi].id,
                orbit: rn.orbit,
                orbit_index: rn.orbit_index,
                flags: rn.flags,
                ascendancy: rn.ascendancy,
                effect_image: rn.effect_image,
                pos,
                grants: rn.grants,
                unlock: Vec::new(),
            });
        }

        let mut adjacency = vec![Vec::new(); nodes.len()];
        let mut edges = Vec::new();
        let mut seen = HashSet::new();
        for (a, conns) in raw_conns.iter().enumerate() {
            let a = a as NodeIdx;
            for c in conns {
                let Some(&b) = id_to_idx.get(&c.id) else {
                    warnings.push(format!(
                        "node {} connects to unknown node {}",
                        nodes[a as usize].id, c.id
                    ));
                    continue;
                };
                if a == b || !seen.insert((a.min(b), a.max(b))) {
                    continue;
                }
                adjacency[a as usize].push(b);
                adjacency[b as usize].push(a);
                let (na, nb) = (&nodes[a as usize], &nodes[b as usize]);
                let shape = edge_shape(&raw.constants, na, nb, &groups[group_idx[&na.group]], c);
                edges.push(Edge {
                    a,
                    b,
                    shape,
                    hidden: edge_hidden(na, nb),
                });
            }
        }
        for adj in &mut adjacency {
            adj.sort_unstable();
        }
        for (node, ids) in nodes.iter_mut().zip(raw_unlock) {
            node.unlock = ids
                .iter()
                .filter_map(|id| id_to_idx.get(id).copied())
                .collect();
        }
        let override_idx: HashMap<NodeId, usize> = raw
            .skill_overrides
            .iter()
            .enumerate()
            .map(|(i, o)| (o.id, i))
            .collect();
        let class_overrides = raw
            .classes
            .iter()
            .map(|c| {
                c.override_pairs
                    .iter()
                    .filter_map(|[base, ov]| Some((*id_to_idx.get(base)?, *override_idx.get(ov)?)))
                    .collect()
            })
            .collect();

        Self {
            version: raw.version,
            constants: raw.constants,
            classes: raw.classes,
            nodes,
            groups,
            adjacency,
            edges,
            skill_overrides: raw.skill_overrides,
            class_overrides,
            warnings,
            id_to_idx,
        }
    }

    pub fn idx_of(&self, id: NodeId) -> Option<NodeIdx> {
        self.id_to_idx.get(&id).copied()
    }

    pub fn node(&self, idx: NodeIdx) -> &Node {
        &self.nodes[idx as usize]
    }

    pub fn neighbors(&self, idx: NodeIdx) -> &[NodeIdx] {
        &self.adjacency[idx as usize]
    }

    /// Start node of class `class` (index into [`Self::classes`]).
    pub fn class_start(&self, class: u32) -> Option<NodeIdx> {
        self.nodes
            .iter()
            .position(|n| n.flags.class_start.contains(&class))
            .map(|i| i as NodeIdx)
    }

    /// Every class that has a start node, as `(class index, node)`, sorted by class.
    pub fn class_starts(&self) -> Vec<(u32, NodeIdx)> {
        let mut out: Vec<(u32, NodeIdx)> = self
            .nodes
            .iter()
            .enumerate()
            .flat_map(|(i, n)| n.flags.class_start.iter().map(move |&c| (c, i as NodeIdx)))
            .collect();
        out.sort_unstable();
        out
    }

    /// Class-specific display data replacing `node`'s while `class` is selected.
    pub fn class_override(&self, class: u32, node: NodeIdx) -> Option<&SkillOverride> {
        let i = *self.class_overrides.get(class as usize)?.get(&node)?;
        self.skill_overrides.get(i)
    }

    /// Index of the class that lists ascendancy `id`.
    pub fn class_of_ascendancy(&self, id: &str) -> Option<u32> {
        self.classes
            .iter()
            .position(|c| c.ascendancies.iter().any(|a| a.id == id))
            .map(|i| i as u32)
    }

    /// Start node of the ascendancy with data id `id` (e.g. "Monk3").
    pub fn ascendancy_start(&self, id: &str) -> Option<NodeIdx> {
        self.nodes
            .iter()
            .position(|n| n.flags.ascendancy_start && n.ascendancy.as_deref() == Some(id))
            .map(|i| i as NodeIdx)
    }

    /// Axis-aligned bounds `(min, max)` of all node positions.
    pub fn bounds(&self) -> (Pos, Pos) {
        let mut min = Pos::new(f32::INFINITY, f32::INFINITY);
        let mut max = Pos::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
        for n in &self.nodes {
            min.x = min.x.min(n.pos.x);
            min.y = min.y.min(n.pos.y);
            max.x = max.x.max(n.pos.x);
            max.y = max.y.max(n.pos.y);
        }
        if self.nodes.is_empty() {
            (Pos::default(), Pos::default())
        } else {
            (min, max)
        }
    }
}

/// Drawing rules from the research notes (matches Path of Building PoE2).
fn edge_hidden(a: &Node, b: &Node) -> bool {
    let hide = |n: &Node| n.flags.is_class_start() || n.flags.mastery || n.flags.hide_connection;
    hide(a) || hide(b) || a.ascendancy != b.ascendancy
}

fn edge_shape(k: &Constants, na: &Node, nb: &Node, group_a: &Group, c: &Connection) -> EdgeShape {
    if let Some([cx, cy]) = c.arc_center {
        let center = Pos::new(cx, cy);
        let radius = (center.dist(na.pos) + center.dist(nb.pos)) / 2.0;
        return EdgeShape::arc_on_circle(center, radius, na.pos, nb.pos);
    }
    if c.straight {
        return EdgeShape::Line;
    }
    if c.orbit != 0 {
        let r = orbit_radius(k, c.orbit.unsigned_abs());
        return EdgeShape::arc_through(na.pos, nb.pos, r, c.orbit.signum() as f32);
    }
    if na.group == nb.group && na.orbit == nb.orbit && na.orbit > 0 {
        return EdgeShape::arc_on_circle(group_a.pos, orbit_radius(k, na.orbit), na.pos, nb.pos);
    }
    EdgeShape::Line
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::raw::{RawGroup, RawNode};

    fn node(id: NodeId, group: GroupId, orbit: u32, index: u32, to: &[NodeId]) -> RawNode {
        RawNode {
            id,
            name: format!("n{id}"),
            group: Some(group),
            orbit,
            orbit_index: index,
            connections: to.iter().map(|&id| Connection::to(id)).collect(),
            ..Default::default()
        }
    }

    fn small() -> PassiveTree {
        let mut straight = node(13, 1, 2, 12, &[]);
        straight.connections.push(Connection {
            id: 11,
            straight: true,
            ..Default::default()
        });
        PassiveTree::build(RawTree {
            constants: Constants::poe2(),
            groups: vec![
                RawGroup {
                    id: 1,
                    x: 0.0,
                    y: 0.0,
                    orbits: vec![0, 2],
                },
                RawGroup {
                    id: 2,
                    x: 1000.0,
                    y: 0.0,
                    orbits: vec![0],
                },
            ],
            nodes: vec![
                node(10, 1, 0, 0, &[11]),
                node(11, 1, 2, 0, &[12, 10]), // listed both ways: must dedupe
                node(12, 1, 2, 6, &[20]),     // 90 degrees on orbit 2 (24 slots)
                straight,                     // same orbit as 11 but forced straight
                node(20, 2, 0, 0, &[99]),     // dangling connection
                RawNode {
                    id: 30,
                    group: None,
                    ..Default::default()
                },
            ],
            ..Default::default()
        })
    }

    #[test]
    fn adjacency_is_symmetric_and_deduplicated() {
        let t = small();
        assert_eq!(t.nodes.len(), 5);
        let i = |id| t.idx_of(id).unwrap();
        assert_eq!(t.neighbors(i(10)), &[i(11)]);
        assert_eq!(t.neighbors(i(11)), &[i(10), i(12), i(13)]);
        assert_eq!(t.neighbors(i(20)), &[i(12)]);
        assert_eq!(t.edges.len(), 4);
        for (a, adj) in t.adjacency.iter().enumerate() {
            for &b in adj {
                assert!(t.neighbors(b).contains(&(a as NodeIdx)));
            }
        }
        assert_eq!(t.warnings.len(), 2, "{:?}", t.warnings); // missing group + dangling
        assert!(t.idx_of(30).is_none());
    }

    #[test]
    fn positions_and_edge_shapes() {
        let t = small();
        let n12 = t.node(t.idx_of(12).unwrap());
        assert!((n12.pos.x - 162.0).abs() < 1e-3 && n12.pos.y.abs() < 1e-3);
        let shape_of = |a, b| {
            let (a, b) = (t.idx_of(a).unwrap(), t.idx_of(b).unwrap());
            t.edges
                .iter()
                .find(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a))
                .unwrap()
                .shape
        };
        assert!(matches!(shape_of(11, 12), EdgeShape::Arc { radius, .. } if radius == 162.0));
        assert_eq!(shape_of(10, 11), EdgeShape::Line); // different orbits
        assert_eq!(shape_of(12, 20), EdgeShape::Line); // different groups
        assert_eq!(shape_of(13, 11), EdgeShape::Line); // forced straight
    }

    #[test]
    fn explicit_position_and_arc_centre() {
        let t = PassiveTree::build(RawTree {
            groups: vec![RawGroup {
                id: 1,
                ..Default::default()
            }],
            nodes: vec![
                RawNode {
                    id: 1,
                    group: Some(1),
                    pos: Some([100.0, 0.0]),
                    connections: vec![Connection {
                        id: 2,
                        arc_center: Some([0.0, 0.0]),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
                RawNode {
                    id: 2,
                    group: Some(1),
                    pos: Some([0.0, 100.0]),
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        assert_eq!(t.node(0).pos, Pos::new(100.0, 0.0));
        match t.edges[0].shape {
            EdgeShape::Arc {
                center,
                radius,
                sweep,
                ..
            } => {
                assert_eq!(center, Pos::new(0.0, 0.0));
                assert!((radius - 100.0).abs() < 1e-3);
                assert!((sweep.abs() - std::f32::consts::FRAC_PI_2).abs() < 1e-3);
            }
            EdgeShape::Line => panic!("expected arc"),
        }
    }

    #[test]
    fn hidden_edge_rules() {
        let mk = |id, flags: NodeFlags, asc: Option<&str>, to: &[NodeId]| RawNode {
            id,
            group: Some(1),
            flags,
            ascendancy: asc.map(str::to_owned),
            connections: to.iter().map(|&i| Connection::to(i)).collect(),
            ..Default::default()
        };
        let start = NodeFlags {
            class_start: vec![0],
            ..Default::default()
        };
        let t = PassiveTree::build(RawTree {
            groups: vec![RawGroup {
                id: 1,
                ..Default::default()
            }],
            nodes: vec![
                mk(1, start, None, &[2, 4]),
                mk(2, NodeFlags::default(), None, &[3]),
                mk(3, NodeFlags::default(), None, &[]),
                mk(
                    4,
                    NodeFlags {
                        ascendancy_start: true,
                        ..Default::default()
                    },
                    Some("A1"),
                    &[5],
                ),
                mk(5, NodeFlags::default(), Some("A1"), &[]),
            ],
            ..Default::default()
        });
        let hidden = |a, b| {
            let (a, b) = (t.idx_of(a).unwrap(), t.idx_of(b).unwrap());
            t.edges
                .iter()
                .find(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a))
                .unwrap()
                .hidden
        };
        assert!(hidden(1, 2), "class start edges are hidden");
        assert!(hidden(1, 4), "main tree to ascendancy is hidden");
        assert!(!hidden(2, 3));
        assert!(!hidden(4, 5), "inside one ascendancy is drawn");
    }
}
