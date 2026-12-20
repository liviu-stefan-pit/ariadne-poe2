//! Deterministic synthetic tree generator: groups on concentric rings around a
//! set of class starts, with multi-orbit groups, arcs and inter-group links.
//! Used until real PoE2 data is wired in, and for stress tests.

use std::f32::consts::TAU;

use crate::geometry::{Pos, node_position};
use crate::loader::{LoadError, TreeSource};
use crate::raw::{ClassDef, Connection, Constants, NodeFlags, NodeId, RawGroup, RawNode, RawTree};

#[derive(Debug, Clone, Copy)]
pub struct SyntheticParams {
    /// Number of rings of groups around the class starts. 8 gives ~5000 nodes.
    pub rings: u32,
    pub classes: u32,
    pub ring_spacing: f32,
    pub group_spacing: f32,
    pub seed: u64,
}

impl Default for SyntheticParams {
    fn default() -> Self {
        Self {
            rings: 8,
            classes: 6,
            ring_spacing: 1500.0,
            group_spacing: 1400.0,
            seed: 0x5eed,
        }
    }
}

pub struct SyntheticSource(pub SyntheticParams);

impl TreeSource for SyntheticSource {
    fn describe(&self) -> String {
        format!(
            "synthetic tree ({} rings, seed {:#x})",
            self.0.rings, self.0.seed
        )
    }

    fn load_raw(&self) -> Result<RawTree, LoadError> {
        Ok(generate(&self.0))
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[(self.next() % xs.len() as u64) as usize]
    }
}

const SMALL_STATS: &[&str] = &[
    "+8 to Strength",
    "+8 to Dexterity",
    "+8 to Intelligence",
    "10% increased Spell Damage",
    "10% increased Attack Speed",
    "+12 to maximum Life",
    "15% increased Armour",
    "15% increased Evasion Rating",
    "10% increased Critical Hit Chance",
    "8% increased Area of Effect",
];
const NOTABLE_STATS: &[&str] = &[
    "25% increased Spell Damage\n5% increased Cast Speed",
    "20% increased Attack Damage\n+20 to Accuracy Rating",
    "30% increased Armour\n+20 to maximum Life",
    "25% increased Critical Damage Bonus",
    "Regenerate 1% of maximum Life per second",
    "15% increased Skill Effect Duration\n10% increased Area of Effect",
];

struct Builder {
    constants: Constants,
    rng: Rng,
    groups: Vec<RawGroup>,
    nodes: Vec<RawNode>,
    /// Node indices per group, parallel to `groups`.
    members: Vec<Vec<usize>>,
}

impl Builder {
    fn add_group(&mut self, pos: Pos, orbits: Vec<u32>) -> usize {
        let id = self.groups.len() as u32 + 1;
        self.groups.push(RawGroup {
            id,
            x: pos.x,
            y: pos.y,
            orbits,
        });
        self.members.push(Vec::new());
        self.groups.len() - 1
    }

    fn add_node(&mut self, group: usize, orbit: u32, orbit_index: u32, flags: NodeFlags) -> usize {
        let id = 10_000 + self.nodes.len() as NodeId;
        let (name, stats) = if flags.is_class_start() {
            ("Class Start".to_owned(), vec![])
        } else if flags.keystone {
            (
                format!("Keystone {id}"),
                vec!["Your hits can't be evaded\nYou have no critical hits".to_owned()],
            )
        } else if flags.jewel_socket {
            ("Jewel Socket".to_owned(), vec![])
        } else if flags.notable {
            let s = self.rng.pick(NOTABLE_STATS);
            (
                format!("Notable {id}"),
                s.lines().map(str::to_owned).collect(),
            )
        } else if flags.attribute {
            (
                "Attribute".to_owned(),
                vec!["+5 to any Attribute".to_owned()],
            )
        } else {
            let s = self.rng.pick(SMALL_STATS);
            (
                s.split(" to ").last().unwrap_or(s).to_owned(),
                vec![s.to_owned()],
            )
        };
        self.nodes.push(RawNode {
            id,
            name,
            icon: None,
            stats,
            group: Some(self.groups[group].id),
            orbit,
            orbit_index,
            connections: Vec::new(),
            flags,
            ascendancy: None,
            pos: None,
            effect_image: None,
            ..Default::default()
        });
        self.members[group].push(self.nodes.len() - 1);
        self.nodes.len() - 1
    }

    fn connect(&mut self, a: usize, b: usize) {
        let id = self.nodes[b].id;
        self.nodes[a].connections.push(Connection::to(id));
    }

    fn pos_of(&self, n: usize) -> Pos {
        let rn = &self.nodes[n];
        // group ids are assigned as index + 1
        let g = &self.groups[rn.group.expect("synthetic nodes always have a group") as usize - 1];
        node_position(
            &self.constants,
            Pos::new(g.x, g.y),
            rn.orbit,
            rn.orbit_index,
        )
    }

    /// Node of `group` closest to `target`.
    fn closest_in(&self, group: usize, target: Pos, positions: &[Pos]) -> usize {
        *self.members[group]
            .iter()
            .min_by(|&&a, &&b| {
                positions[a]
                    .dist(target)
                    .total_cmp(&positions[b].dist(target))
            })
            .expect("groups are never empty")
    }

    /// `count` nodes evenly spread over `orbit`, chained by arcs.
    fn ring(&mut self, group: usize, orbit: u32, count: u32, closed: bool) -> Vec<usize> {
        let slots = self.constants.skills_per_orbit[orbit as usize];
        let ids: Vec<usize> = (0..count)
            .map(|j| {
                let idx = ((j * slots) as f32 / count as f32).round() as u32 % slots;
                let attribute = self.rng.f() < 0.2;
                self.add_node(
                    group,
                    orbit,
                    idx,
                    NodeFlags {
                        attribute,
                        ..Default::default()
                    },
                )
            })
            .collect();
        for w in ids.windows(2) {
            self.connect(w[0], w[1]);
        }
        if closed && ids.len() > 2 {
            self.connect(ids[ids.len() - 1], ids[0]);
        }
        ids
    }
}

pub fn generate(p: &SyntheticParams) -> RawTree {
    let mut b = Builder {
        constants: Constants::poe_style(),
        rng: Rng(p.seed),
        groups: Vec::new(),
        nodes: Vec::new(),
        members: Vec::new(),
    };

    // Ring 0: class starts.
    let mut rings: Vec<Vec<usize>> = vec![Vec::new()];
    for c in 0..p.classes {
        let a = TAU * c as f32 / p.classes as f32;
        let g = b.add_group(polar(p.ring_spacing, a), vec![0]);
        b.add_node(
            g,
            0,
            0,
            NodeFlags {
                class_start: vec![c],
                ..Default::default()
            },
        );
        rings[0].push(g);
    }

    for r in 1..=p.rings {
        let radius = p.ring_spacing * (r + 1) as f32;
        let count = ((TAU * radius / p.group_spacing) as u32).max(p.classes);
        let offset = b.rng.f() * TAU;
        let mut ring = Vec::with_capacity(count as usize);
        for i in 0..count {
            let a = offset + TAU * i as f32 / count as f32;
            let jitter = (b.rng.f() - 0.5) * p.ring_spacing * 0.25;
            let pos = polar(radius + jitter, a);
            let roll = b.rng.f();
            let g = if roll < 0.08 {
                let g = b.add_group(pos, vec![0]);
                let kind = b.rng.f();
                let flags = NodeFlags {
                    keystone: kind < 0.4,
                    jewel_socket: (0.4..0.8).contains(&kind),
                    notable: kind >= 0.8,
                    ..Default::default()
                };
                b.add_node(g, 0, 0, flags);
                g
            } else if roll < 0.45 {
                let g = b.add_group(pos, vec![0, 2]);
                let center = b.add_node(
                    g,
                    0,
                    0,
                    NodeFlags {
                        notable: true,
                        ..Default::default()
                    },
                );
                let closed = b.rng.f() < 0.5;
                let ring_nodes = b.ring(g, 2, 8, closed);
                b.connect(center, ring_nodes[0]);
                g
            } else {
                let g = b.add_group(pos, vec![3, 4]);
                let closed = b.rng.f() < 0.5;
                let inner = b.ring(g, 3, 8, closed);
                let outer = b.ring(g, 4, 16, true);
                // two radial spokes; inner slot j sits at the same angle as outer slot 2j
                for j in [0usize, 4] {
                    b.connect(inner[j], outer[2 * j]);
                }
                let k = (b.rng.next() % outer.len() as u64) as usize;
                b.nodes[outer[k]].flags.notable = true;
                b.nodes[outer[k]].flags.attribute = false;
                g
            };
            ring.push(g);
        }
        rings.push(ring);
    }

    // Inter-group links. Positions are needed for "closest node" queries.
    let positions: Vec<Pos> = (0..b.nodes.len()).map(|n| b.pos_of(n)).collect();
    let gpos = |b: &Builder, g: usize| Pos::new(b.groups[g].x, b.groups[g].y);
    let link = |b: &mut Builder, ga: usize, gb: usize| {
        let na = b.closest_in(ga, gpos(b, gb), &positions);
        let nb = b.closest_in(gb, gpos(b, ga), &positions);
        b.connect(na, nb);
    };
    for r in 1..rings.len() {
        let ring = rings[r].clone();
        for (i, &g) in ring.iter().enumerate() {
            link(&mut b, g, ring[(i + 1) % ring.len()]);
            let mut inner = rings[r - 1].clone();
            let here = gpos(&b, g);
            inner.sort_by(|&x, &y| gpos(&b, x).dist(here).total_cmp(&gpos(&b, y).dist(here)));
            link(&mut b, g, inner[0]);
            if r > 1 && b.rng.f() < 0.3 {
                link(&mut b, g, inner[1]);
            }
        }
    }

    RawTree {
        version: "synthetic".into(),
        constants: b.constants,
        classes: (0..p.classes)
            .map(|c| ClassDef {
                name: format!("Synthetic Class {}", (b'A' + c as u8) as char),
                ascendancies: vec![],
                ..Default::default()
            })
            .collect(),
        groups: b.groups,
        nodes: b.nodes,
        ..Default::default()
    }
}

fn polar(r: f32, a: f32) -> Pos {
    Pos::new(r * a.sin(), -r * a.cos())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::PassiveTree;

    #[test]
    fn default_is_about_5000_nodes_and_connected() {
        let tree = PassiveTree::build(generate(&SyntheticParams::default()));
        assert!(tree.warnings.is_empty(), "{:?}", tree.warnings);
        let n = tree.nodes.len();
        assert!((4000..7000).contains(&n), "{n} nodes");
        assert_eq!(tree.class_starts().len(), 6);

        let mut seen = vec![false; n];
        let mut stack = vec![0u32];
        seen[0] = true;
        while let Some(i) = stack.pop() {
            for &j in tree.neighbors(i) {
                if !seen[j as usize] {
                    seen[j as usize] = true;
                    stack.push(j);
                }
            }
        }
        assert!(seen.iter().all(|&s| s), "synthetic tree must be connected");
    }

    #[test]
    fn deterministic() {
        let p = SyntheticParams {
            rings: 3,
            ..Default::default()
        };
        assert_eq!(generate(&p), generate(&p));
    }
}
