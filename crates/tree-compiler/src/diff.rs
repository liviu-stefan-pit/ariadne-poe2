//! Diff of two loaded trees, rendered as a short markdown changelog.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

use tree_data::{NodeId, RawNode, RawTree};

#[derive(Default)]
pub struct TreeDiff {
    pub nodes_added: Vec<NodeId>,
    pub nodes_removed: Vec<NodeId>,
    pub stats_changed: Vec<NodeId>,
    pub renamed: Vec<NodeId>,
    pub moved: Vec<NodeId>,
    pub flags_changed: Vec<NodeId>,
    pub groups_added: Vec<u32>,
    pub groups_removed: Vec<u32>,
    pub groups_changed: Vec<u32>,
    pub edges_added: usize,
    pub edges_removed: usize,
}

impl TreeDiff {
    /// Nodes with any change (added/removed/modified).
    pub fn nodes_touched(&self) -> usize {
        let mut s: BTreeSet<NodeId> = BTreeSet::new();
        for v in [
            &self.nodes_added,
            &self.nodes_removed,
            &self.stats_changed,
            &self.renamed,
            &self.moved,
            &self.flags_changed,
        ] {
            s.extend(v.iter());
        }
        s.len()
    }
}

fn edges(t: &RawTree) -> BTreeSet<(NodeId, NodeId)> {
    t.nodes
        .iter()
        .flat_map(|n| {
            n.connections
                .iter()
                .map(move |c| (n.id.min(c.id), n.id.max(c.id)))
        })
        .collect()
}

fn moved(a: &RawNode, b: &RawNode) -> bool {
    match (a.pos, b.pos) {
        (Some(p), Some(q)) => (p[0] - q[0]).abs() > 0.5 || (p[1] - q[1]).abs() > 0.5,
        (p, q) => p.is_some() != q.is_some(),
    }
}

pub fn diff(old: &RawTree, new: &RawTree) -> TreeDiff {
    let mut d = TreeDiff::default();
    let om: HashMap<_, _> = old.nodes.iter().map(|n| (n.id, n)).collect();
    let nm: HashMap<_, _> = new.nodes.iter().map(|n| (n.id, n)).collect();
    for n in &new.nodes {
        match om.get(&n.id) {
            None => d.nodes_added.push(n.id),
            Some(o) => {
                if o.stats != n.stats {
                    d.stats_changed.push(n.id);
                }
                if o.name != n.name {
                    d.renamed.push(n.id);
                }
                if moved(o, n) {
                    d.moved.push(n.id);
                }
                if o.flags != n.flags || o.ascendancy != n.ascendancy {
                    d.flags_changed.push(n.id);
                }
            }
        }
    }
    d.nodes_removed = old
        .nodes
        .iter()
        .filter(|n| !nm.contains_key(&n.id))
        .map(|n| n.id)
        .collect();

    let og: HashMap<_, _> = old.groups.iter().map(|g| (g.id, g)).collect();
    let ng: HashMap<_, _> = new.groups.iter().map(|g| (g.id, g)).collect();
    for g in &new.groups {
        match og.get(&g.id) {
            None => d.groups_added.push(g.id),
            Some(o)
                if (o.x - g.x).abs() > 0.5 || (o.y - g.y).abs() > 0.5 || o.orbits != g.orbits =>
            {
                d.groups_changed.push(g.id)
            }
            _ => {}
        }
    }
    d.groups_removed = old
        .groups
        .iter()
        .filter(|g| !ng.contains_key(&g.id))
        .map(|g| g.id)
        .collect();

    let (oe, ne) = (edges(old), edges(new));
    d.edges_added = ne.difference(&oe).count();
    d.edges_removed = oe.difference(&ne).count();
    d
}

fn list(out: &mut String, title: &str, ids: &[NodeId], tree: &RawTree, limit: usize) {
    if ids.is_empty() {
        return;
    }
    let names: HashMap<_, _> = tree.nodes.iter().map(|n| (n.id, n.name.as_str())).collect();
    let _ = writeln!(out, "\n### {title} ({})\n", ids.len());
    for id in ids.iter().take(limit) {
        let _ = writeln!(out, "- {} ({id})", names.get(id).copied().unwrap_or("?"));
    }
    if ids.len() > limit {
        let _ = writeln!(out, "- ... and {} more", ids.len() - limit);
    }
}

/// Short markdown changelog. `old_tree` supplies names for removed nodes.
pub fn changelog(from: &str, to: &str, d: &TreeDiff, old: &RawTree, new: &RawTree) -> String {
    let mut s = format!("# Passive tree {from} -> {to}\n\n");
    let _ = writeln!(
        s,
        "- nodes: {} -> {} (+{} / -{}), {} touched in total",
        old.nodes.len(),
        new.nodes.len(),
        d.nodes_added.len(),
        d.nodes_removed.len(),
        d.nodes_touched()
    );
    let _ = writeln!(
        s,
        "- stats changed on {} nodes, renamed {}, moved {}, flags/ascendancy changed {}",
        d.stats_changed.len(),
        d.renamed.len(),
        d.moved.len(),
        d.flags_changed.len()
    );
    let _ = writeln!(
        s,
        "- groups: +{} / -{} / ~{}",
        d.groups_added.len(),
        d.groups_removed.len(),
        d.groups_changed.len()
    );
    let _ = writeln!(s, "- edges: +{} / -{}", d.edges_added, d.edges_removed);
    list(&mut s, "Added nodes", &d.nodes_added, new, 40);
    list(&mut s, "Removed nodes", &d.nodes_removed, old, 40);
    list(&mut s, "Changed stats", &d.stats_changed, new, 40);
    list(&mut s, "Renamed", &d.renamed, new, 20);
    s
}
