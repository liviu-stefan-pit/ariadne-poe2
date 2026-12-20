//! Levelling order: the sequence in which allocated nodes are taken.
//!
//! Two tracks: the passive tree ([`Track::Main`]) and the ascendancy
//! ([`Track::Asc`]), because ascendancy points come from a separate source.
//! Both lists are always *valid*: every node is adjacent to its track's root
//! or to a node earlier in the same list, so a node never comes before the
//! path that connects it. [`Order::sync`] keeps that true across allocation
//! changes (refunds included); [`Order::move_to`] refuses moves that break it.
//!
//! Level breakpoints are markers between list positions: "by level 20, have
//! taken the first `after` nodes". They map to `.build` `level_interval`s
//! (see [`Order::level_interval`]).

use tree_data::{NodeIdx, PassiveTree};

use crate::Allocation;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Main,
    Asc,
}

/// "By `level`, the first `after` nodes of the main track are taken."
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breakpoint {
    pub level: u8,
    pub after: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Order {
    main: Vec<NodeIdx>,
    asc: Vec<NodeIdx>,
    /// Sorted by `after`.
    marks: Vec<Breakpoint>,
}

fn track_of(tree: &PassiveTree, n: NodeIdx) -> Track {
    if tree.node(n).ascendancy.is_some() {
        Track::Asc
    } else {
        Track::Main
    }
}

fn is_root(tree: &PassiveTree, n: NodeIdx) -> bool {
    let f = &tree.node(n).flags;
    f.is_class_start() || f.ascendancy_start
}

fn root_of(tree: &PassiveTree, alloc: &Allocation, track: Track) -> Option<NodeIdx> {
    match track {
        Track::Main => Some(alloc.start()),
        Track::Asc => alloc.ascendancy().and_then(|id| tree.ascendancy_start(id)),
    }
}

/// Every node adjacent to `root` or to an earlier node.
fn valid(tree: &PassiveTree, root: Option<NodeIdx>, list: &[NodeIdx]) -> bool {
    let mut placed = vec![false; tree.nodes.len()];
    if let Some(r) = root {
        placed[r as usize] = true;
    }
    for &n in list {
        if !tree.neighbors(n).iter().any(|&m| placed[m as usize]) {
            return false;
        }
        placed[n as usize] = true;
    }
    true
}

/// Stable topological sort: keeps the given order where it is valid, defers
/// nodes whose connection comes later, appends anything unconnected last.
fn settle(tree: &PassiveTree, root: Option<NodeIdx>, list: &mut Vec<NodeIdx>) {
    let mut placed = vec![false; tree.nodes.len()];
    if let Some(r) = root {
        placed[r as usize] = true;
    }
    let mut rest = std::mem::take(list);
    while !rest.is_empty() {
        let before = rest.len();
        rest.retain(|&n| {
            if tree.neighbors(n).iter().any(|&m| placed[m as usize]) {
                placed[n as usize] = true;
                list.push(n);
                false
            } else {
                true
            }
        });
        if rest.len() == before {
            list.append(&mut rest);
        }
    }
}

impl Order {
    pub fn nodes(&self, track: Track) -> &[NodeIdx] {
        match track {
            Track::Main => &self.main,
            Track::Asc => &self.asc,
        }
    }

    fn list_mut(&mut self, track: Track) -> &mut Vec<NodeIdx> {
        match track {
            Track::Main => &mut self.main,
            Track::Asc => &mut self.asc,
        }
    }

    pub fn breakpoints(&self) -> &[Breakpoint] {
        &self.marks
    }

    /// Rebuild a saved order. Nodes that are not allocated are dropped, allocated ones that
    /// are missing are appended, and the result is always valid (see [`Self::sync`]).
    pub fn restore(
        tree: &PassiveTree,
        alloc: &Allocation,
        main: Vec<NodeIdx>,
        asc: Vec<NodeIdx>,
        mut marks: Vec<Breakpoint>,
    ) -> Self {
        marks.sort_by_key(|m| m.after);
        let mut order = Self { main, asc, marks };
        for track in [Track::Main, Track::Asc] {
            let mut seen = vec![false; tree.nodes.len()];
            order
                .list_mut(track)
                .retain(|&n| !std::mem::replace(&mut seen[n as usize], true));
        }
        order.sync(tree, alloc);
        order
    }

    /// Bring the order in line with `alloc`: drop refunded nodes, append new
    /// ones in path order, and repair anything a refund left out of order.
    pub fn sync(&mut self, tree: &PassiveTree, alloc: &Allocation) {
        for track in [Track::Main, Track::Asc] {
            let root = root_of(tree, alloc, track);
            let keep = |n: NodeIdx| {
                alloc.is_allocated(n) && !is_root(tree, n) && track_of(tree, n) == track
            };
            let mut removed_before = Vec::new();
            let list = self.list_mut(track);
            let mut i = 0;
            list.retain(|&n| {
                let k = keep(n);
                if !k {
                    removed_before.push(i);
                }
                i += 1;
                k
            });
            if track == Track::Main {
                // Markers follow the nodes they sit behind.
                for m in &mut self.marks {
                    let gone = removed_before.iter().filter(|&&r| r < m.after).count();
                    m.after -= gone;
                }
            }
            let list = self.list_mut(track);
            let have = list.len();
            for n in alloc.iter() {
                if keep(n) && !list.contains(&n) {
                    list.push(n);
                }
            }
            if list.len() != have || !valid(tree, root, list) {
                settle(tree, root, list);
            }
        }
        let len = self.main.len();
        for m in &mut self.marks {
            m.after = m.after.min(len);
        }
    }

    /// Move the node at `from` so it ends up at index `to`. Returns false (and
    /// changes nothing) if the result would put a node before its connection.
    pub fn move_to(
        &mut self,
        tree: &PassiveTree,
        alloc: &Allocation,
        track: Track,
        from: usize,
        to: usize,
    ) -> bool {
        let root = root_of(tree, alloc, track);
        let list = self.list_mut(track);
        if from >= list.len() || to >= list.len() {
            return false;
        }
        if from == to {
            return true;
        }
        let mut next = list.clone();
        let n = next.remove(from);
        next.insert(to, n);
        if !valid(tree, root, &next) {
            return false;
        }
        *list = next;
        true
    }

    /// Sequencing by clicks: put `node`, preceded by whatever still-unplaced
    /// nodes connect it, at index `at` (everything before `at` counts as
    /// already placed). Returns how many nodes were placed (0 if `node` is
    /// not in the list or is already before `at`).
    pub fn place(
        &mut self,
        tree: &PassiveTree,
        alloc: &Allocation,
        track: Track,
        node: NodeIdx,
        at: usize,
    ) -> usize {
        let root = root_of(tree, alloc, track);
        let list = self.list_mut(track);
        let Some(pos) = list.iter().position(|&n| n == node) else {
            return 0;
        };
        if pos < at {
            return 0;
        }
        let placed = |n: NodeIdx| Some(n) == root || list[..at].contains(&n);
        // BFS from `node` through unplaced nodes to the placed set.
        let mut seen: Vec<(NodeIdx, usize)> = vec![(node, usize::MAX)];
        let mut head = 0;
        let mut found = None;
        while head < seen.len() {
            let (n, _) = seen[head];
            if tree.neighbors(n).iter().any(|&m| placed(m)) {
                found = Some(head);
                break;
            }
            for &m in tree.neighbors(n) {
                if list[at..].contains(&m) && !seen.iter().any(|s| s.0 == m) {
                    seen.push((m, head));
                }
            }
            head += 1;
        }
        let Some(mut i) = found else { return 0 };
        // Walk from the connected end back to `node`: that is placement order.
        let mut path = Vec::new();
        while i != usize::MAX {
            path.push(seen[i].0);
            i = seen[i].1;
        }
        list.retain(|n| !path.contains(n));
        let count = path.len();
        list.splice(at..at, path);
        count
    }

    // ----- breakpoints -----

    /// Add "by level `level`, the first `after` nodes taken". Keeps the list
    /// sorted by position; markers at the same position keep insertion order.
    pub fn add_breakpoint(&mut self, after: usize, level: u8) {
        let after = after.min(self.main.len());
        let at = self.marks.partition_point(|m| m.after <= after);
        self.marks.insert(at, Breakpoint { level, after });
    }

    pub fn remove_breakpoint(&mut self, i: usize) {
        if i < self.marks.len() {
            self.marks.remove(i);
        }
    }

    pub fn set_level(&mut self, i: usize, level: u8) {
        if let Some(m) = self.marks.get_mut(i) {
            m.level = level;
        }
    }

    /// Level window for the main-track node at `idx`: from the previous
    /// breakpoint's level (1 at the start) to the next one's. `None` after
    /// the last breakpoint. Ascendancy nodes have no level window.
    pub fn level_interval(&self, idx: usize) -> Option<[u8; 2]> {
        let k = self.marks.partition_point(|m| m.after <= idx);
        let hi = self.marks.get(k)?.level;
        let lo = if k == 0 { 1 } else { self.marks[k - 1].level };
        Some([lo.min(hi), hi])
    }

    /// `(node, [min, max])` for every main-track node inside a level window.
    pub fn intervals(&self) -> impl Iterator<Item = (NodeIdx, [u8; 2])> + '_ {
        self.main
            .iter()
            .enumerate()
            .filter_map(|(i, &n)| self.level_interval(i).map(|iv| (n, iv)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_data::{Connection, NodeFlags, RawGroup, RawNode, RawTree};

    /// Start 1; ring 1-2-3-4 and 1-5-4 would be ambiguous, so use a diamond:
    /// 1 - 2 - 4, 1 - 3 - 4, 4 - 5.
    fn diamond() -> PassiveTree {
        let edges = [(1, 2), (1, 3), (2, 4), (3, 4), (4, 5)];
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

    fn idx(tree: &PassiveTree, id: u32) -> NodeIdx {
        tree.nodes.iter().position(|n| n.id == id).unwrap() as NodeIdx
    }

    #[test]
    fn order_stays_valid_after_refund() {
        let tree = diamond();
        let mut alloc = Allocation::new(&tree, idx(&tree, 1));
        let (n2, n3, n4, n5) = (idx(&tree, 2), idx(&tree, 3), idx(&tree, 4), idx(&tree, 5));
        alloc.try_allocate(&tree, n2).unwrap();
        alloc.try_allocate(&tree, n4).unwrap();
        alloc.try_allocate(&tree, n3).unwrap();
        alloc.try_allocate(&tree, n5).unwrap();
        let mut order = Order::default();
        order.sync(&tree, &alloc);
        // 4 hangs off 2 and 3, which come first: it cannot jump ahead of them.
        assert!(!order.move_to(&tree, &alloc, Track::Main, 2, 0));
        // Taking 4 before 3 is fine (2 connects it); then 3 follows.
        assert!(order.move_to(&tree, &alloc, Track::Main, 1, 2));
        assert_eq!(order.nodes(Track::Main), &[n2, n4, n3, n5]);
        order.add_breakpoint(3, 12);
        // Refunding 2 leaves 4 held only by 3, which now comes later: repaired.
        alloc.refund_cascade(&tree, n2);
        order.sync(&tree, &alloc);
        let list = order.nodes(Track::Main);
        assert_eq!(list, &[n3, n4, n5]);
        assert!(valid(&tree, Some(alloc.start()), list));
        assert!(order.breakpoints()[0].after <= list.len());
    }
}
