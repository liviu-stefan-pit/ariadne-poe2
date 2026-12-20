//! Diff of two [`Allocation`]s: what a respec from `from` to `to` refunds,
//! allocates and keeps. Pure logic, computed once per change (never per frame).

use tree_data::{NodeIdx, PassiveTree};

use crate::Allocation;

/// Nodes of one scope, ascending by node index.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScopeDiff {
    /// In `from` only: refund.
    pub refund: Vec<NodeIdx>,
    /// In `to` only: allocate.
    pub allocate: Vec<NodeIdx>,
    /// In both.
    pub unchanged: Vec<NodeIdx>,
}

impl ScopeDiff {
    pub fn is_same(&self) -> bool {
        self.refund.is_empty() && self.allocate.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Diff {
    /// Main-tree nodes held globally (index 0) or in weapon set 1..=3 (index 1..=3).
    pub scopes: [ScopeDiff; 4],
    /// Ascendancy nodes (always global).
    pub ascendancy: ScopeDiff,
    /// Every node allocated anywhere, in any scope; drives the tree overlay.
    pub any: ScopeDiff,
    /// Per node, for O(1) overlay lookup: 0 none, 1 refund, 2 allocate, 3 unchanged.
    pub state: Vec<u8>,
}

pub const NONE: u8 = 0;
pub const REFUND: u8 = 1;
pub const ALLOCATE: u8 = 2;
pub const UNCHANGED: u8 = 3;

impl Diff {
    /// Free nodes (class and ascendancy starts, `free` nodes) are ignored.
    pub fn new(tree: &PassiveTree, from: &Allocation, to: &Allocation) -> Self {
        let mut d = Diff {
            state: vec![NONE; tree.nodes.len()],
            ..Default::default()
        };
        for (i, node) in tree.nodes.iter().enumerate() {
            let n = i as NodeIdx;
            if node.flags.free || node.flags.is_class_start() || node.flags.ascendancy_start {
                continue;
            }
            let (a, b) = (from.is_allocated(n), to.is_allocated(n));
            if !a && !b {
                continue;
            }
            let (kind, push): (u8, fn(&mut ScopeDiff, NodeIdx)) = match (a, b) {
                (true, false) => (REFUND, |s, n| s.refund.push(n)),
                (false, true) => (ALLOCATE, |s, n| s.allocate.push(n)),
                _ => (UNCHANGED, |s, n| s.unchanged.push(n)),
            };
            d.state[i] = kind;
            push(&mut d.any, n);
            if node.ascendancy.is_some() {
                let (a, b) = (from.is_global(n), to.is_global(n));
                push_scope(&mut d.ascendancy, n, a, b);
                continue;
            }
            push_scope(&mut d.scopes[0], n, from.is_global(n), to.is_global(n));
            for k in 1..=3u8 {
                let has = |al: &Allocation| al.weapon_sets_of(n).any(|s| s == k);
                push_scope(&mut d.scopes[k as usize], n, has(from), has(to));
            }
        }
        d
    }

    /// Passive points freed by the respec (every refunded node costs one).
    pub fn refund_count(&self) -> usize {
        self.any.refund.len()
    }

    pub fn allocate_count(&self) -> usize {
        self.any.allocate.len()
    }

    /// TODO(respec cost): gold per refunded point is not known from any
    /// source yet; wire it in here when it is.
    pub fn respec_gold(&self) -> Option<u64> {
        None
    }
}

fn push_scope(s: &mut ScopeDiff, n: NodeIdx, a: bool, b: bool) {
    match (a, b) {
        (true, false) => s.refund.push(n),
        (false, true) => s.allocate.push(n),
        (true, true) => s.unchanged.push(n),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AllocMode;
    use tree_data::{Connection, NodeFlags, RawGroup, RawNode, RawTree};

    /// Chain 1(start) - 2 - 3 - 4 plus branch 2 - 5.
    fn tree() -> PassiveTree {
        let edges = [(1, 2), (2, 3), (3, 4), (2, 5)];
        let nodes = (1..=5)
            .map(|id| RawNode {
                id,
                group: Some(1),
                connections: edges
                    .iter()
                    .filter(|e| e.0 == id)
                    .map(|e| Connection::to(e.1))
                    .collect(),
                flags: NodeFlags {
                    class_start: if id == 1 { vec![0] } else { vec![] },
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();
        PassiveTree::build(RawTree {
            groups: vec![RawGroup {
                id: 1,
                ..Default::default()
            }],
            nodes,
            ..Default::default()
        })
    }

    #[test]
    fn diff_splits_refund_allocate_unchanged() {
        let t = tree();
        let i = |id| t.idx_of(id).unwrap();
        let mut a = Allocation::new(&t, i(1));
        a.allocate_path(&t, i(4)).unwrap(); // 2 3 4
        let mut b = Allocation::new(&t, i(1));
        b.allocate_path(&t, i(3)).unwrap(); // 2 3
        b.allocate_path(&t, i(5)).unwrap(); // 5
        b.set_mode(AllocMode::WeaponSet(1));
        // 3 is global in b; weapon set 1 holds nothing extra here.
        let d = Diff::new(&t, &a, &b);
        assert_eq!(d.any.refund, [i(4)]);
        assert_eq!(d.any.allocate, [i(5)]);
        assert_eq!(d.any.unchanged, [i(2), i(3)]);
        assert_eq!(d.scopes[0].refund, [i(4)]);
        assert!(d.scopes[1].is_same());
        assert_eq!(d.state[i(4) as usize], REFUND);
        assert_eq!(d.state[i(1) as usize], NONE, "free start ignored");
        assert_eq!((d.refund_count(), d.allocate_count()), (1, 1));
        assert!(Diff::new(&t, &a, &a).any.is_same());
    }
}
