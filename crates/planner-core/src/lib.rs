//! Allocation state for a passive tree: which nodes are taken, shortest paths
//! to new nodes, and refund rules that keep the allocation connected to the
//! class start.

use std::collections::VecDeque;
use std::fmt;

use tree_data::{NodeIdx, PassiveTree};

const NONE: NodeIdx = NodeIdx::MAX;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefundError {
    NotAllocated,
    IsStart,
    /// Refunding would disconnect these other allocated nodes from the start.
    WouldOrphan(Vec<NodeIdx>),
}

impl fmt::Display for RefundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RefundError::NotAllocated => write!(f, "node is not allocated"),
            RefundError::IsStart => write!(f, "the class start cannot be refunded"),
            RefundError::WouldOrphan(n) => write!(f, "refunding would disconnect {} node(s)", n.len()),
        }
    }
}

impl std::error::Error for RefundError {}

#[derive(Debug, Clone)]
pub struct Allocation {
    start: NodeIdx,
    allocated: Vec<bool>,
    count: usize,
    /// Selected ascendancy id (e.g. "Monk3") and its start node.
    ascendancy: Option<(String, NodeIdx)>,
}

impl Allocation {
    /// Fresh allocation containing only the class start `start`.
    pub fn new(tree: &PassiveTree, start: NodeIdx) -> Self {
        let mut allocated = vec![false; tree.nodes.len()];
        allocated[start as usize] = true;
        Self { start, allocated, count: 1, ascendancy: None }
    }

    /// Selected ascendancy id, if any.
    pub fn ascendancy(&self) -> Option<&str> {
        self.ascendancy.as_ref().map(|(id, _)| id.as_str())
    }

    /// Switch ascendancy: refunds every ascendancy node, then allocates the
    /// start node of the new ascendancy (free, like the class start).
    pub fn set_ascendancy(&mut self, tree: &PassiveTree, id: Option<&str>) {
        let asc_nodes: Vec<NodeIdx> =
            self.iter().filter(|&n| tree.node(n).ascendancy.is_some()).collect();
        self.remove(&asc_nodes);
        self.ascendancy = id.and_then(|id| Some((id.to_owned(), tree.ascendancy_start(id)?)));
        if let Some((_, start)) = &self.ascendancy {
            self.allocated[*start as usize] = true;
            self.count += 1;
        }
    }

    /// Points spent as `(main tree, ascendancy)`. Class and ascendancy
    /// starts are free.
    pub fn points(&self, tree: &PassiveTree) -> (usize, usize) {
        let (mut main, mut asc) = (0, 0);
        for n in self.iter() {
            let node = tree.node(n);
            if node.flags.is_class_start() || node.flags.ascendancy_start {
                continue;
            }
            if node.ascendancy.is_some() { asc += 1 } else { main += 1 }
        }
        (main, asc)
    }

    fn is_root(&self, node: NodeIdx) -> bool {
        node == self.start || self.ascendancy.as_ref().is_some_and(|(_, s)| *s == node)
    }

    pub fn start(&self) -> NodeIdx {
        self.start
    }

    pub fn is_allocated(&self, node: NodeIdx) -> bool {
        self.allocated[node as usize]
    }

    /// Number of allocated nodes, including the (free) class start.
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Passive points spent (the class start is free).
    pub fn points_spent(&self) -> usize {
        self.count - 1
    }

    pub fn iter(&self) -> impl Iterator<Item = NodeIdx> + '_ {
        self.allocated.iter().enumerate().filter(|(_, a)| **a).map(|(i, _)| i as NodeIdx)
    }

    /// Whether paths may go through `node`. Other classes' starts are walls,
    /// masteries are decoration, and only the selected ascendancy is open.
    /// TODO: unlock constraints, weapon-set-only nodes.
    pub fn traversable(&self, tree: &PassiveTree, node: NodeIdx) -> bool {
        let n = tree.node(node);
        if (n.flags.is_class_start() && node != self.start) || n.flags.mastery {
            return false;
        }
        match &n.ascendancy {
            None => true,
            Some(a) => !n.flags.ascendancy_start && self.ascendancy() == Some(a.as_str()),
        }
    }

    /// Unallocated, traversable and adjacent to the allocation.
    pub fn is_pathable(&self, tree: &PassiveTree, node: NodeIdx) -> bool {
        !self.is_allocated(node)
            && self.traversable(tree, node)
            && tree.neighbors(node).iter().any(|&n| self.is_allocated(n))
    }

    /// Shortest list of nodes to allocate so that `target` becomes allocated,
    /// ordered outward from the current allocation and ending at `target`.
    /// `Some(empty)` if already allocated, `None` if unreachable.
    pub fn path_to(&self, tree: &PassiveTree, target: NodeIdx) -> Option<Vec<NodeIdx>> {
        if self.is_allocated(target) {
            return Some(Vec::new());
        }
        if !self.traversable(tree, target) {
            return None;
        }
        let mut prev = vec![NONE; tree.nodes.len()];
        let mut queue: VecDeque<NodeIdx> = self.iter().collect();
        let mut visited = self.allocated.clone();
        while let Some(cur) = queue.pop_front() {
            for &next in tree.neighbors(cur) {
                if visited[next as usize] || !self.traversable(tree, next) {
                    continue;
                }
                visited[next as usize] = true;
                prev[next as usize] = cur;
                if next == target {
                    let mut path = vec![target];
                    let mut at = cur;
                    while !self.is_allocated(at) {
                        path.push(at);
                        at = prev[at as usize];
                    }
                    path.reverse();
                    return Some(path);
                }
                queue.push_back(next);
            }
        }
        None
    }

    /// Allocate `target` along the shortest path. Returns the newly allocated
    /// nodes, or `None` if unreachable.
    pub fn allocate_path(&mut self, tree: &PassiveTree, target: NodeIdx) -> Option<Vec<NodeIdx>> {
        let path = self.path_to(tree, target)?;
        for &n in &path {
            self.allocated[n as usize] = true;
        }
        self.count += path.len();
        Some(path)
    }

    /// Nodes that would be removed if `node` were refunded: `node` itself plus
    /// every allocated node that would lose its connection to the start.
    /// Empty if `node` is not allocated or is the start.
    pub fn refund_set(&self, tree: &PassiveTree, node: NodeIdx) -> Vec<NodeIdx> {
        if !self.is_allocated(node) || self.is_root(node) {
            return Vec::new();
        }
        let mut reached = vec![false; tree.nodes.len()];
        reached[self.start as usize] = true;
        reached[node as usize] = true; // treat as removed
        let mut stack = vec![self.start];
        while let Some(cur) = stack.pop() {
            for &next in tree.neighbors(cur) {
                if self.is_allocated(next) && !reached[next as usize] {
                    reached[next as usize] = true;
                    stack.push(next);
                }
            }
        }
        let mut out = vec![node];
        out.extend(self.iter().filter(|&n| !reached[n as usize]));
        out
    }

    /// True if `node` can be removed on its own without disconnecting anything.
    pub fn can_refund(&self, tree: &PassiveTree, node: NodeIdx) -> bool {
        self.refund_set(tree, node).len() == 1
    }

    /// Strict refund: fails if anything else would be disconnected.
    pub fn refund(&mut self, tree: &PassiveTree, node: NodeIdx) -> Result<(), RefundError> {
        if self.is_root(node) {
            return Err(RefundError::IsStart);
        }
        if !self.is_allocated(node) {
            return Err(RefundError::NotAllocated);
        }
        let set = self.refund_set(tree, node);
        if set.len() > 1 {
            return Err(RefundError::WouldOrphan(set[1..].to_vec()));
        }
        self.remove(&set);
        Ok(())
    }

    /// Path of Building style refund: removes `node` and everything that
    /// depended on it. Returns the removed nodes.
    pub fn refund_cascade(&mut self, tree: &PassiveTree, node: NodeIdx) -> Vec<NodeIdx> {
        let set = self.refund_set(tree, node);
        self.remove(&set);
        set
    }

    fn remove(&mut self, nodes: &[NodeIdx]) {
        for &n in nodes {
            if std::mem::take(&mut self.allocated[n as usize]) {
                self.count -= 1;
            }
        }
    }

    /// Every allocated node is reachable from the start through allocated nodes.
    pub fn is_connected(&self, tree: &PassiveTree) -> bool {
        let mut reached = vec![false; tree.nodes.len()];
        reached[self.start as usize] = true;
        let mut stack = vec![self.start];
        let mut n = 1;
        while let Some(cur) = stack.pop() {
            for &next in tree.neighbors(cur) {
                if self.is_allocated(next) && !reached[next as usize] {
                    reached[next as usize] = true;
                    n += 1;
                    stack.push(next);
                }
            }
        }
        n == self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_data::{Connection, NodeFlags, NodeId, RawGroup, RawNode, RawTree, SyntheticParams};

    /// Graph (ids):
    ///
    /// ```text
    ///   1(start A) - 2 - 3 - 4
    ///                |       |
    ///                5 - 6 - 7 - 8(start B) - 9
    /// ```
    fn graph() -> PassiveTree {
        let edges: &[(NodeId, NodeId)] =
            &[(1, 2), (2, 3), (3, 4), (2, 5), (5, 6), (6, 7), (4, 7), (7, 8), (8, 9)];
        let nodes = (1..=9)
            .map(|id| RawNode {
                id,
                group: Some(1),
                connections: edges
                    .iter()
                    .filter(|e| e.0 == id)
                    .map(|e| Connection::to(e.1))
                    .collect(),
                flags: NodeFlags {
                    class_start: match id {
                        1 => vec![0],
                        8 => vec![1],
                        _ => vec![],
                    },
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();
        PassiveTree::build(RawTree {
            groups: vec![RawGroup { id: 1, ..Default::default() }],
            nodes,
            ..Default::default()
        })
    }

    fn ids(t: &PassiveTree, idx: &[NodeIdx]) -> Vec<NodeId> {
        idx.iter().map(|&i| t.node(i).id).collect()
    }

    fn i(t: &PassiveTree, id: NodeId) -> NodeIdx {
        t.idx_of(id).unwrap()
    }

    #[test]
    fn shortest_path_from_start() {
        let t = graph();
        let a = Allocation::new(&t, i(&t, 1));
        assert_eq!(ids(&t, &a.path_to(&t, i(&t, 4)).unwrap()), [2, 3, 4]);
        assert_eq!(a.path_to(&t, i(&t, 7)).unwrap().len(), 4); // 2-3-4-7 or 2-5-6-7
        assert_eq!(a.path_to(&t, i(&t, 1)).unwrap(), Vec::<NodeIdx>::new());
    }

    #[test]
    fn other_class_start_is_a_wall() {
        let t = graph();
        let a = Allocation::new(&t, i(&t, 1));
        assert!(a.path_to(&t, i(&t, 8)).is_none());
        assert!(a.path_to(&t, i(&t, 9)).is_none(), "9 is only reachable through start B");
    }

    #[test]
    fn path_starts_from_nearest_allocated_node() {
        let t = graph();
        let mut a = Allocation::new(&t, i(&t, 1));
        a.allocate_path(&t, i(&t, 4)).unwrap();
        assert_eq!(a.points_spent(), 3);
        assert_eq!(ids(&t, &a.path_to(&t, i(&t, 7)).unwrap()), [7]);
        assert_eq!(ids(&t, &a.path_to(&t, i(&t, 6)).unwrap()).len(), 2);
        assert!(a.is_pathable(&t, i(&t, 5)) && !a.is_pathable(&t, i(&t, 6)));
    }

    #[test]
    fn refund_keeps_connectivity() {
        let t = graph();
        let mut a = Allocation::new(&t, i(&t, 1));
        a.allocate_path(&t, i(&t, 4)).unwrap(); // 1 2 3 4
        assert_eq!(a.refund(&t, i(&t, 1)), Err(RefundError::IsStart));
        assert_eq!(a.refund(&t, i(&t, 6)), Err(RefundError::NotAllocated));
        let err = a.refund(&t, i(&t, 2)).unwrap_err();
        assert!(matches!(&err, RefundError::WouldOrphan(n) if ids(&t, n) == [3, 4]));
        assert!(a.can_refund(&t, i(&t, 4)));
        a.refund(&t, i(&t, 4)).unwrap();
        assert_eq!(a.len(), 3);
        assert!(a.is_connected(&t));
    }

    #[test]
    fn cycle_makes_inner_nodes_refundable() {
        let t = graph();
        let mut a = Allocation::new(&t, i(&t, 1));
        a.allocate_path(&t, i(&t, 4)).unwrap();
        a.allocate_path(&t, i(&t, 7)).unwrap();
        a.allocate_path(&t, i(&t, 5)).unwrap();
        a.allocate_path(&t, i(&t, 6)).unwrap(); // full loop 2-3-4-7-6-5-2
        assert!(a.can_refund(&t, i(&t, 3)));
        assert!(a.can_refund(&t, i(&t, 6)));
        assert!(!a.can_refund(&t, i(&t, 2)), "2 is the only link to the start");
    }

    #[test]
    fn cascade_refund_removes_dependents() {
        let t = graph();
        let mut a = Allocation::new(&t, i(&t, 1));
        a.allocate_path(&t, i(&t, 7)).unwrap();
        let removed = a.refund_cascade(&t, i(&t, 2));
        assert_eq!(removed.len(), 4);
        assert_eq!(a.len(), 1);
        assert!(a.is_connected(&t));
    }

    #[test]
    fn synthetic_tree_reaches_far_nodes() {
        let t = PassiveTree::build(tree_data::synthetic::generate(&SyntheticParams::default()));
        let start = t.class_start(0).unwrap();
        let mut a = Allocation::new(&t, start);
        // pick the farthest node that is not a class start
        let far = (0..t.nodes.len() as NodeIdx)
            .filter(|&n| a.traversable(&t, n))
            .max_by(|&x, &y| {
                let d = |n: NodeIdx| t.node(n).pos.dist(t.node(start).pos);
                d(x).total_cmp(&d(y))
            })
            .unwrap();
        let path = a.allocate_path(&t, far).expect("far node reachable");
        assert!(path.len() > 10);
        assert!(a.is_connected(&t));
        for w in path.windows(2) {
            assert!(t.neighbors(w[0]).contains(&w[1]), "path must follow edges");
        }
    }
}
