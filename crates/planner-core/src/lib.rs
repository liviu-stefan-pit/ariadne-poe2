//! Allocation state for a PoE2 passive tree: class and ascendancy choice,
//! global and weapon-set allocations, attribute choices, point budgets,
//! shortest paths to new nodes and refunds that keep everything connected.
//!
//! Rules follow Path of Building PoE2's `PassiveSpec` (see
//! `research_notes/PoE2 passive tree data sources/tree_geometry_rendering.md`):
//!
//! - Paths never enter a class or ascendancy start, a mastery, or another
//!   ascendancy, and never cross between an ascendancy and the main tree.
//! - A node with an unlock constraint needs all its constraint nodes allocated.
//! - Keystones, jewel sockets and ascendancy nodes are always global; in a
//!   weapon-set mode paths may not use them unless already allocated.
//! - Weapon-set nodes path from global nodes plus that set's own nodes.
//! - Refunding removes every node that loses its connection (or its unlock).

mod budget;
pub mod diff;
pub mod order;
pub mod suggest;

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::Arc;

pub use budget::{
    MAX_ASCENDANCY_POINTS, MAX_WEAPON_SETS, PointBudget, PointKind, Points, QUEST_POINTS_BY_LEVEL,
};
use tree_data::{Node, NodeIdx, PassiveTree, SkillOverride};

/// Whether allocating `node` spends a point. Class and ascendancy starts and
/// nodes GGG marks `isFree` (the game's `FreeAllocate`, e.g. Blood Mage
/// "Sanguimancy", Smith of Kitava "Smith's Masterwork") cost nothing; Path of
/// Building counts them the same way.
pub fn costs_point(node: &Node) -> bool {
    !(node.flags.is_class_start() || node.flags.ascendancy_start || node.flags.free)
}

const NONE: NodeIdx = NodeIdx::MAX;
const GLOBAL: u8 = 1;

/// Where new allocations go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AllocMode {
    /// The shared tree (always active).
    #[default]
    Global,
    /// Weapon set 1..=3: active only while that weapon set is equipped.
    WeaponSet(u8),
}

impl AllocMode {
    fn bit(self) -> u8 {
        match self {
            AllocMode::Global => GLOBAL,
            AllocMode::WeaponSet(k) => 1 << k,
        }
    }

    /// Bits of the nodes usable in this mode: global plus its own set.
    fn usable_bits(self) -> u8 {
        GLOBAL | self.bit()
    }
}

/// Choice on a "+5 to any Attribute" node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Attribute {
    #[default]
    Strength,
    Dexterity,
    Intelligence,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocError {
    /// No path in the current mode (walls, other ascendancy, unlock
    /// constraint, or a global-only node while in a weapon-set mode).
    Unreachable,
    /// The path is valid but costs more than the pool has left.
    OverBudget(PointKind),
}

impl fmt::Display for AllocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AllocError::Unreachable => write!(f, "node cannot be reached"),
            AllocError::OverBudget(PointKind::Passive) => write!(f, "not enough passive points"),
            AllocError::OverBudget(PointKind::Ascendancy) => {
                write!(f, "not enough ascendancy points")
            }
            AllocError::OverBudget(PointKind::WeaponSet(k)) => {
                write!(f, "not enough weapon set {k} points")
            }
        }
    }
}

impl std::error::Error for AllocError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefundError {
    NotAllocated,
    IsStart,
    /// A global node cannot be refunded from a weapon-set mode.
    IsGlobal,
    /// Refunding would disconnect these other allocated nodes from the start.
    WouldOrphan(Vec<NodeIdx>),
}

impl fmt::Display for RefundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RefundError::NotAllocated => write!(f, "node is not allocated"),
            RefundError::IsStart => write!(f, "the class start cannot be refunded"),
            RefundError::IsGlobal => write!(f, "global nodes are refunded from the global mode"),
            RefundError::WouldOrphan(n) => {
                write!(f, "refunding would disconnect {} node(s)", n.len())
            }
        }
    }
}

impl std::error::Error for RefundError {}

/// Per-node facts the hot loops need, computed once per tree so pathing does
/// no string compares.
#[derive(Debug, Clone, Copy)]
struct NodeInfo {
    /// 0 = main tree, otherwise 1 + index of the node's ascendancy.
    side: u16,
    flags: u8,
}

/// Never entered by a path: class starts, ascendancy starts, masteries.
const WALL: u8 = 1;
/// Keystones, jewel sockets and ascendancy nodes: never in a weapon set.
const GLOBAL_ONLY: u8 = 2;
const HAS_UNLOCK: u8 = 4;
const NO_SIDE: u16 = u16::MAX;

fn node_info(tree: &PassiveTree) -> Arc<[NodeInfo]> {
    let mut sides: HashMap<&str, u16> = HashMap::new();
    tree.nodes
        .iter()
        .map(|n| {
            let side = n.ascendancy.as_deref().map_or(0, |a| {
                let next = sides.len() as u16 + 1;
                *sides.entry(a).or_insert(next)
            });
            let f = &n.flags;
            let mut flags = 0;
            if f.is_class_start() || f.ascendancy_start || f.mastery {
                flags |= WALL;
            }
            if n.ascendancy.is_some() || f.keystone || f.jewel_socket {
                flags |= GLOBAL_ONLY;
            }
            if !n.unlock.is_empty() {
                flags |= HAS_UNLOCK;
            }
            NodeInfo { side, flags }
        })
        .collect()
}

/// Reusable search buffers: no allocation per query once warmed up.
#[derive(Debug, Clone, Default)]
struct Scratch {
    /// `stamp[n] == generation` marks `n` as visited in the current search.
    stamp: Vec<u32>,
    generation: u32,
    prev: Vec<NodeIdx>,
    queue: VecDeque<NodeIdx>,
    stack: Vec<NodeIdx>,
}

impl Scratch {
    /// Start a new search over `len` nodes with nothing visited.
    fn begin(&mut self, len: usize) {
        if self.stamp.len() != len {
            self.stamp = vec![0; len];
            self.prev = vec![NONE; len];
            self.generation = 0;
        }
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.stamp.fill(0);
            self.generation = 1;
        }
        self.queue.clear();
        self.stack.clear();
    }

    fn visit(&mut self, n: NodeIdx) -> bool {
        let s = &mut self.stamp[n as usize];
        let fresh = *s != self.generation;
        *s = self.generation;
        fresh
    }

    fn seen(&self, n: NodeIdx) -> bool {
        self.stamp[n as usize] == self.generation
    }
}

#[derive(Debug, Clone)]
pub struct Allocation {
    class: u32,
    start: NodeIdx,
    /// Selected ascendancy id (e.g. "Monk3") and its start node.
    ascendancy: Option<(String, NodeIdx)>,
    /// `NodeInfo::side` of the selected ascendancy, or `NO_SIDE`.
    asc_side: u16,
    /// Per node: bit 0 = global, bit k = weapon set k. Global nodes have no
    /// set bits; a node may sit in several weapon sets at once.
    masks: Vec<u8>,
    attributes: BTreeMap<NodeIdx, Attribute>,
    default_attribute: Attribute,
    mode: AllocMode,
    budget: PointBudget,
    info: Arc<[NodeInfo]>,
    scratch: RefCell<Scratch>,
}

impl Allocation {
    /// Fresh allocation containing only the class start `start`. The class is
    /// the first one starting there.
    pub fn new(tree: &PassiveTree, start: NodeIdx) -> Self {
        let class = tree
            .node(start)
            .flags
            .class_start
            .first()
            .copied()
            .unwrap_or(0);
        Self::fresh(tree, class, start, PointBudget::default())
    }

    /// Fresh allocation for class `class` (index into `tree.classes`).
    pub fn for_class(tree: &PassiveTree, class: u32) -> Option<Self> {
        Some(Self::fresh(
            tree,
            class,
            tree.class_start(class)?,
            PointBudget::default(),
        ))
    }

    fn fresh(tree: &PassiveTree, class: u32, start: NodeIdx, budget: PointBudget) -> Self {
        let mut masks = vec![0; tree.nodes.len()];
        masks[start as usize] = GLOBAL;
        Self {
            class,
            start,
            ascendancy: None,
            asc_side: NO_SIDE,
            masks,
            attributes: BTreeMap::new(),
            default_attribute: Attribute::default(),
            mode: AllocMode::Global,
            budget,
            info: node_info(tree),
            scratch: RefCell::default(),
        }
    }

    // ----- class, ascendancy, mode, budget -----

    pub fn class(&self) -> u32 {
        self.class
    }

    /// Switch class. A class sharing the current start keeps the allocation
    /// (dropping an ascendancy of the old class); any other class starts over.
    /// Returns false if the class has no start node.
    pub fn set_class(&mut self, tree: &PassiveTree, class: u32) -> bool {
        let Some(start) = tree.class_start(class) else {
            return false;
        };
        if start != self.start {
            *self = Self::fresh(tree, class, start, self.budget);
            return true;
        }
        self.class = class;
        if let Some(id) = self.ascendancy().map(str::to_owned)
            && tree.class_of_ascendancy(&id) != Some(class)
        {
            self.set_ascendancy(tree, None);
        }
        true
    }

    /// Selected ascendancy id, if any.
    pub fn ascendancy(&self) -> Option<&str> {
        self.ascendancy.as_ref().map(|(id, _)| id.as_str())
    }

    /// Switch ascendancy: refunds every ascendancy node (and whatever depended
    /// on them), then allocates the new ascendancy's start (free). Picking an
    /// ascendancy also picks its class, which resets the tree if that class
    /// starts elsewhere. Returns false (and changes nothing) for an unknown id.
    pub fn set_ascendancy(&mut self, tree: &PassiveTree, id: Option<&str>) -> bool {
        if self.ascendancy() == id {
            return true;
        }
        let new = match id {
            None => None,
            Some(id) => {
                let (Some(class), Some(start)) =
                    (tree.class_of_ascendancy(id), tree.ascendancy_start(id))
                else {
                    return false;
                };
                Some((class, id.to_owned(), start))
            }
        };
        if let Some((class, ..)) = &new
            && *class != self.class
        {
            self.set_class(tree, *class);
        }
        for (i, n) in tree.nodes.iter().enumerate() {
            if n.ascendancy.is_some() {
                self.masks[i] = 0;
            }
        }
        self.ascendancy = new.map(|(_, id, start)| {
            self.masks[start as usize] = GLOBAL;
            (id, start)
        });
        self.asc_side = self
            .ascendancy
            .as_ref()
            .map_or(NO_SIDE, |(_, s)| self.info[*s as usize].side);
        self.prune(tree);
        true
    }

    pub fn mode(&self) -> AllocMode {
        self.mode
    }

    /// Change where new allocations go. False if the weapon set is not
    /// available under the current budget.
    pub fn set_mode(&mut self, mode: AllocMode) -> bool {
        if let AllocMode::WeaponSet(k) = mode
            && !(1..=self.budget.weapon_sets.min(MAX_WEAPON_SETS)).contains(&k)
        {
            return false;
        }
        self.mode = mode;
        true
    }

    pub fn budget(&self) -> &PointBudget {
        &self.budget
    }

    /// Change the limits. Existing allocations are kept even if they no
    /// longer fit ([`Points::over_budget`] reports it).
    pub fn set_budget(&mut self, budget: PointBudget) {
        self.budget = budget;
        if let AllocMode::WeaponSet(k) = self.mode
            && k > budget.weapon_sets
        {
            self.mode = AllocMode::Global;
        }
    }

    /// Class-specific name/icon/stats to show for `node`, if the selected
    /// class overrides it.
    pub fn node_override<'t>(
        &self,
        tree: &'t PassiveTree,
        node: NodeIdx,
    ) -> Option<&'t SkillOverride> {
        tree.class_override(self.class, node)
    }

    // ----- queries -----

    pub fn start(&self) -> NodeIdx {
        self.start
    }

    fn is_root(&self, node: NodeIdx) -> bool {
        node == self.start || self.ascendancy.as_ref().is_some_and(|(_, s)| *s == node)
    }

    /// Allocated anywhere: globally or in any weapon set.
    pub fn is_allocated(&self, node: NodeIdx) -> bool {
        self.masks[node as usize] != 0
    }

    pub fn is_global(&self, node: NodeIdx) -> bool {
        self.masks[node as usize] & GLOBAL != 0
    }

    /// Weapon sets (1..=3) holding `node`; empty for global nodes.
    pub fn weapon_sets_of(&self, node: NodeIdx) -> impl Iterator<Item = u8> + '_ {
        let m = self.masks[node as usize];
        (1..=MAX_WEAPON_SETS).filter(move |k| m & (1 << k) != 0)
    }

    /// Allocated for the current mode: global, or in the current weapon set.
    pub fn is_active(&self, node: NodeIdx) -> bool {
        self.masks[node as usize] & self.mode.usable_bits() != 0
    }

    /// Number of allocated nodes (anywhere), including the free starts.
    pub fn len(&self) -> usize {
        self.masks.iter().filter(|&&m| m != 0).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every node allocated anywhere.
    pub fn iter(&self) -> impl Iterator<Item = NodeIdx> + '_ {
        self.masks
            .iter()
            .enumerate()
            .filter(|(_, m)| **m != 0)
            .map(|(i, _)| i as NodeIdx)
    }

    /// Points spent and available, with node grants applied. Starts and
    /// `free` nodes cost nothing.
    pub fn points(&self, tree: &PassiveTree) -> Points {
        Self::count(tree, &self.masks, &self.budget)
    }

    fn count(tree: &PassiveTree, masks: &[u8], budget: &PointBudget) -> Points {
        let (mut main, mut asc, mut sets) = (0, 0, [0; 3]);
        let (mut grant_passive, mut grant_weapon) = (0, 0);
        for (i, &m) in masks.iter().enumerate() {
            if m == 0 {
                continue;
            }
            let node = &tree.nodes[i];
            if m & GLOBAL != 0 {
                grant_passive += node.grants.passive;
                grant_weapon += node.grants.weapon_set;
            }
            if !costs_point(node) {
                continue;
            }
            if node.ascendancy.is_some() {
                asc += i32::from(m & GLOBAL != 0);
                continue;
            }
            main += i32::from(m & GLOBAL != 0);
            for (k, s) in sets.iter_mut().enumerate() {
                *s += i32::from(m & (2 << k) != 0);
            }
        }
        Points {
            passive_spent: main + sets.iter().max().copied().unwrap_or(0),
            passive_max: budget.passive as i32 + grant_passive,
            ascendancy_spent: asc,
            ascendancy_max: budget.ascendancy as i32,
            weapon_set_spent: sets,
            weapon_set_max: budget.weapon_set as i32 + grant_weapon,
        }
    }

    // ----- attributes -----

    /// Chosen attribute of an allocated "+5 to any Attribute" node.
    pub fn attribute(&self, node: NodeIdx) -> Option<Attribute> {
        self.attributes.get(&node).copied()
    }

    /// Choose the attribute of an allocated attribute node; it also becomes
    /// the default for attribute nodes allocated later. False if `node` is
    /// not an allocated attribute node.
    pub fn set_attribute(&mut self, tree: &PassiveTree, node: NodeIdx, attr: Attribute) -> bool {
        if !self.is_allocated(node) || !tree.node(node).flags.attribute {
            return false;
        }
        self.attributes.insert(node, attr);
        self.default_attribute = attr;
        true
    }

    /// Attribute given to newly allocated attribute nodes.
    pub fn default_attribute(&self) -> Attribute {
        self.default_attribute
    }

    pub fn set_default_attribute(&mut self, attr: Attribute) {
        self.default_attribute = attr;
    }

    /// Every allocated attribute node and its choice.
    pub fn attributes(&self) -> impl Iterator<Item = (NodeIdx, Attribute)> + '_ {
        self.attributes.iter().map(|(&n, &a)| (n, a))
    }

    // ----- pathing -----

    /// Whether paths in the current mode may go through `node`.
    #[inline]
    pub fn traversable(&self, tree: &PassiveTree, node: NodeIdx) -> bool {
        let info = self.info[node as usize];
        if info.flags & WALL != 0 {
            return node == self.start;
        }
        if info.side != 0 && info.side != self.asc_side {
            return false;
        }
        if info.flags & GLOBAL_ONLY != 0
            && self.mode != AllocMode::Global
            && self.masks[node as usize] & GLOBAL == 0
        {
            return false;
        }
        info.flags & HAS_UNLOCK == 0
            || tree
                .node(node)
                .unlock
                .iter()
                .all(|&u| self.masks[u as usize] & self.mode.usable_bits() != 0)
    }

    /// Not yet active, traversable, and next to an active node.
    pub fn is_pathable(&self, tree: &PassiveTree, node: NodeIdx) -> bool {
        !self.is_active(node)
            && self.traversable(tree, node)
            && tree
                .neighbors(node)
                .iter()
                .any(|&n| self.is_active(n) && self.same_side(n, node))
    }

    #[inline]
    fn same_side(&self, a: NodeIdx, b: NodeIdx) -> bool {
        self.info[a as usize].side == self.info[b as usize].side
    }

    /// Shortest list of nodes to allocate in the current mode so that
    /// `target` becomes active, ordered outward from the allocation and
    /// ending at `target`. `Some(empty)` if already active, `None` if
    /// unreachable. Ignores the budget.
    pub fn path_to(&self, tree: &PassiveTree, target: NodeIdx) -> Option<Vec<NodeIdx>> {
        if self.is_active(target) {
            return Some(Vec::new());
        }
        if !self.traversable(tree, target) {
            return None;
        }
        let mut scratch = self.scratch.borrow_mut();
        let s = &mut *scratch;
        s.begin(self.masks.len());
        let usable = self.mode.usable_bits();
        let side = self.info[target as usize].side;
        for (n, &m) in self.masks.iter().enumerate() {
            // Only the target's side (main tree or its ascendancy) can lead there.
            if m & usable != 0 && self.info[n].side == side {
                s.visit(n as NodeIdx);
                s.queue.push_back(n as NodeIdx);
            }
        }
        while let Some(cur) = s.queue.pop_front() {
            for &next in tree.neighbors(cur) {
                if s.seen(next) || !self.same_side(cur, next) || !self.traversable(tree, next) {
                    continue;
                }
                s.visit(next);
                s.prev[next as usize] = cur;
                if next == target {
                    let mut path = vec![target];
                    let mut at = cur;
                    while self.masks[at as usize] & usable == 0 {
                        path.push(at);
                        at = s.prev[at as usize];
                    }
                    path.reverse();
                    return Some(path);
                }
                s.queue.push_back(next);
            }
        }
        None
    }

    /// Allocate `target` in the current mode along the shortest path, if the
    /// budget allows. Returns the newly allocated nodes. Attribute nodes on
    /// the path get the default attribute.
    pub fn try_allocate(
        &mut self,
        tree: &PassiveTree,
        target: NodeIdx,
    ) -> Result<Vec<NodeIdx>, AllocError> {
        let path = self.path_to(tree, target).ok_or(AllocError::Unreachable)?;
        let mut masks = self.masks.clone();
        for &n in &path {
            let m = &mut masks[n as usize];
            // Going global absorbs any weapon-set copies of the node.
            *m = if self.mode == AllocMode::Global {
                GLOBAL
            } else {
                *m | self.mode.bit()
            };
        }
        let before = self.points(tree);
        let after = Self::count(tree, &masks, &self.budget);
        if let Some(kind) = after.over_budget() {
            // Only refuse if this allocation made that pool worse.
            let worse = match kind {
                PointKind::Passive => after.passive_spent > before.passive_spent,
                PointKind::Ascendancy => after.ascendancy_spent > before.ascendancy_spent,
                PointKind::WeaponSet(k) => {
                    after.weapon_set_spent[k as usize - 1] > before.weapon_set_spent[k as usize - 1]
                }
            };
            if worse {
                return Err(AllocError::OverBudget(kind));
            }
        }
        self.masks = masks;
        for &n in &path {
            if tree.node(n).flags.attribute {
                self.attributes.entry(n).or_insert(self.default_attribute);
            }
        }
        Ok(path)
    }

    /// [`Self::try_allocate`] without the reason for failure.
    pub fn allocate_path(&mut self, tree: &PassiveTree, target: NodeIdx) -> Option<Vec<NodeIdx>> {
        self.try_allocate(tree, target).ok()
    }

    // ----- refunds -----

    /// Allocation masks after refunding `node` in the current mode and
    /// dropping whatever that orphans. In global mode the node is
    /// removed everywhere; in a weapon-set mode only from that set.
    fn after_refund(&self, tree: &PassiveTree, node: NodeIdx) -> Result<Vec<u8>, RefundError> {
        if self.is_root(node) {
            return Err(RefundError::IsStart);
        }
        let m = self.masks[node as usize];
        let mut masks = self.masks.clone();
        match self.mode {
            AllocMode::Global if m != 0 => masks[node as usize] = 0,
            AllocMode::WeaponSet(_) if m & GLOBAL != 0 => return Err(RefundError::IsGlobal),
            AllocMode::WeaponSet(_) if m & self.mode.bit() != 0 => {
                masks[node as usize] &= !self.mode.bit()
            }
            _ => return Err(RefundError::NotAllocated),
        }
        self.prune_masks(tree, &mut masks);
        Ok(masks)
    }

    fn changed(&self, after: &[u8], first: NodeIdx) -> Vec<NodeIdx> {
        let mut out = vec![first];
        out.extend(
            (0..after.len() as NodeIdx)
                .filter(|&n| n != first && after[n as usize] != self.masks[n as usize]),
        );
        out
    }

    /// Nodes that would lose an allocation if `node` were refunded in the
    /// current mode: `node` itself first, then everything that would lose its
    /// connection or unlock. Empty if there is nothing to refund.
    pub fn refund_set(&self, tree: &PassiveTree, node: NodeIdx) -> Vec<NodeIdx> {
        match self.after_refund(tree, node) {
            Ok(after) => self.changed(&after, node),
            Err(_) => Vec::new(),
        }
    }

    /// True if `node` can be removed on its own without disconnecting anything.
    pub fn can_refund(&self, tree: &PassiveTree, node: NodeIdx) -> bool {
        self.refund_set(tree, node).len() == 1
    }

    /// Strict refund: fails if anything else would be removed too.
    pub fn refund(&mut self, tree: &PassiveTree, node: NodeIdx) -> Result<(), RefundError> {
        let after = self.after_refund(tree, node)?;
        let set = self.changed(&after, node);
        if set.len() > 1 {
            return Err(RefundError::WouldOrphan(set[1..].to_vec()));
        }
        self.apply(after);
        Ok(())
    }

    /// Path of Building style refund: removes `node` and everything that
    /// depended on it. Returns the affected nodes (empty if nothing to refund).
    pub fn refund_cascade(&mut self, tree: &PassiveTree, node: NodeIdx) -> Vec<NodeIdx> {
        let Ok(after) = self.after_refund(tree, node) else {
            return Vec::new();
        };
        let set = self.changed(&after, node);
        self.apply(after);
        set
    }

    fn apply(&mut self, masks: Vec<u8>) {
        self.masks = masks;
        self.attributes.retain(|&n, _| self.masks[n as usize] != 0);
    }

    fn roots(&self) -> [NodeIdx; 2] {
        [
            self.start,
            self.ascendancy.as_ref().map_or(self.start, |(_, s)| *s),
        ]
    }

    /// Drop everything that is no longer connected or unlocked.
    fn prune(&mut self, tree: &PassiveTree) {
        let mut masks = std::mem::take(&mut self.masks);
        self.prune_masks(tree, &mut masks);
        self.apply(masks);
    }

    /// Every allocation is connected to a start through nodes usable in its
    /// own mode, and every unlock constraint holds.
    pub fn is_connected(&self, tree: &PassiveTree) -> bool {
        let mut masks = self.masks.clone();
        self.prune_masks(tree, &mut masks);
        masks == self.masks
    }

    /// Clear every allocation bit that is not reachable from the starts within
    /// its layer (global, or global + one weapon set) or whose unlock
    /// constraint no longer holds. Repeats until stable, since removing an
    /// unlock source can orphan more nodes. Paths never cross between the
    /// main tree and an ascendancy (the ascendancy start is a root).
    fn prune_masks(&self, tree: &PassiveTree, masks: &mut [u8]) {
        let mut scratch = self.scratch.borrow_mut();
        let s = &mut *scratch;
        let used = masks.iter().fold(0, |acc, m| acc | m);
        loop {
            let mut changed = false;
            for layer in [GLOBAL, 2, 4, 8] {
                if used & layer == 0 {
                    continue;
                }
                let usable = GLOBAL | layer;
                s.begin(masks.len());
                for r in self.roots() {
                    if s.visit(r) {
                        s.stack.push(r);
                    }
                }
                while let Some(cur) = s.stack.pop() {
                    for &next in tree.neighbors(cur) {
                        let n = next as usize;
                        if s.seen(next) || masks[n] & usable == 0 || !self.same_side(cur, next) {
                            continue;
                        }
                        if self.info[n].flags & HAS_UNLOCK != 0
                            && !tree.nodes[n]
                                .unlock
                                .iter()
                                .all(|&u| masks[u as usize] & usable != 0)
                        {
                            continue;
                        }
                        s.visit(next);
                        s.stack.push(next);
                    }
                }
                for (n, m) in masks.iter_mut().enumerate() {
                    if *m & layer != 0 && !s.seen(n as NodeIdx) {
                        *m &= !layer;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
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
        let edges: &[(NodeId, NodeId)] = &[
            (1, 2),
            (2, 3),
            (3, 4),
            (2, 5),
            (5, 6),
            (6, 7),
            (4, 7),
            (7, 8),
            (8, 9),
        ];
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
                    keystone: id == 4,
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

    fn ids(t: &PassiveTree, idx: &[NodeIdx]) -> Vec<NodeId> {
        idx.iter().map(|&i| t.node(i).id).collect()
    }

    fn i(t: &PassiveTree, id: NodeId) -> NodeIdx {
        t.idx_of(id).unwrap()
    }

    #[test]
    fn shortest_path_and_walls() {
        let t = graph();
        let a = Allocation::new(&t, i(&t, 1));
        assert_eq!(ids(&t, &a.path_to(&t, i(&t, 4)).unwrap()), [2, 3, 4]);
        assert_eq!(a.path_to(&t, i(&t, 7)).unwrap().len(), 4); // 2-3-4-7 or 2-5-6-7
        assert_eq!(a.path_to(&t, i(&t, 1)).unwrap(), Vec::<NodeIdx>::new());
        assert!(
            a.path_to(&t, i(&t, 8)).is_none(),
            "other class start is a wall"
        );
        assert!(
            a.path_to(&t, i(&t, 9)).is_none(),
            "9 is only reachable through start B"
        );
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
        a.refund(&t, i(&t, 4)).unwrap();
        assert_eq!(a.len(), 3);
        assert!(a.is_connected(&t));

        // A loop makes inner nodes refundable; the cascade drops dependents.
        a.allocate_path(&t, i(&t, 4)).unwrap();
        a.allocate_path(&t, i(&t, 7)).unwrap();
        a.allocate_path(&t, i(&t, 6)).unwrap();
        a.allocate_path(&t, i(&t, 5)).unwrap(); // 2-3-4-7-6-5-2
        assert!(a.can_refund(&t, i(&t, 3)) && a.can_refund(&t, i(&t, 6)));
        assert!(
            !a.can_refund(&t, i(&t, 2)),
            "2 is the only link to the start"
        );
        assert_eq!(a.refund_cascade(&t, i(&t, 2)).len(), 6);
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn weapon_sets_overlay_global_tree() {
        let t = graph();
        let mut a = Allocation::new(&t, i(&t, 1));
        a.allocate_path(&t, i(&t, 2)).unwrap();
        assert!(a.set_mode(AllocMode::WeaponSet(1)));
        assert!(
            !a.set_mode(AllocMode::WeaponSet(3)),
            "third set needs budget.weapon_sets = 3"
        );
        assert!(
            a.path_to(&t, i(&t, 4)).is_none(),
            "keystone 4 is global-only"
        );
        assert_eq!(ids(&t, &a.allocate_path(&t, i(&t, 6)).unwrap()), [5, 6]);
        assert!(a.set_mode(AllocMode::WeaponSet(2)));
        assert_eq!(
            ids(&t, &a.allocate_path(&t, i(&t, 5)).unwrap()),
            [5],
            "set 1 nodes are not usable in set 2"
        );
        assert_eq!(a.weapon_sets_of(i(&t, 5)).collect::<Vec<_>>(), [1, 2]);
        let p = a.points(&t);
        assert_eq!((p.passive_spent, p.weapon_set_spent), (1 + 2, [2, 1, 0]));

        // Refunding the shared global node cascades through every set.
        assert_eq!(a.refund(&t, i(&t, 2)), Err(RefundError::IsGlobal));
        a.set_mode(AllocMode::Global);
        assert_eq!(ids(&t, &a.refund_cascade(&t, i(&t, 2))), [2, 5, 6]);
        assert_eq!(a.len(), 1);
    }

    #[test]
    fn synthetic_tree_reaches_far_nodes() {
        let t = PassiveTree::build(tree_data::synthetic::generate(&SyntheticParams::default()));
        let start = t.class_start(0).unwrap();
        let mut a = Allocation::new(&t, start);
        a.set_budget(PointBudget {
            passive: 10_000,
            ..PointBudget::default()
        });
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

    /// Class 0 starts at 1 (main tree 1 - 2). Its ascendancy "A1" starts at 10
    /// and is drawn in the centre: 10 - 11 - 13, and 10 - 12 where 12 is free
    /// (GGG `isFree`).
    fn asc_tree() -> PassiveTree {
        let node = |id: NodeId, conns: &[NodeId], asc: bool, flags: NodeFlags| RawNode {
            id,
            group: Some(1),
            pos: Some([id as f32 * 100.0, 0.0]),
            connections: conns.iter().map(|&c| Connection::to(c)).collect(),
            ascendancy: asc.then(|| "A1".to_owned()),
            flags,
            ..Default::default()
        };
        let mut t = PassiveTree::build(RawTree {
            classes: vec![tree_data::ClassDef {
                name: "C".into(),
                ascendancies: vec![tree_data::AscendancyDef {
                    id: "A1".into(),
                    name: "Asc".into(),
                    offset: [0.0, 500.0],
                }],
                ..Default::default()
            }],
            groups: vec![RawGroup {
                id: 1,
                ..Default::default()
            }],
            nodes: vec![
                node(
                    1,
                    &[2],
                    false,
                    NodeFlags {
                        class_start: vec![0],
                        ..Default::default()
                    },
                ),
                node(2, &[], false, NodeFlags::default()),
                node(
                    10,
                    &[11, 12],
                    true,
                    NodeFlags {
                        ascendancy_start: true,
                        ..Default::default()
                    },
                ),
                node(11, &[13], true, NodeFlags::default()),
                node(
                    12,
                    &[],
                    true,
                    NodeFlags {
                        free: true,
                        notable: true,
                        ..Default::default()
                    },
                ),
                node(13, &[], true, NodeFlags::default()),
            ],
            ..Default::default()
        });
        // As the app does: positions move, the graph must not care.
        t.center_ascendancies();
        t
    }

    #[test]
    fn ascendancy_points_count_and_budget() {
        let t = asc_tree();
        let mut a = Allocation::new(&t, i(&t, 1));
        a.set_budget(PointBudget {
            passive: 10,
            ascendancy: 1,
            ..PointBudget::default()
        });
        assert!(a.set_ascendancy(&t, Some("A1")));
        assert_eq!(a.points(&t).ascendancy_spent, 0, "the start is free");

        a.try_allocate(&t, i(&t, 11)).unwrap();
        let p = a.points(&t);
        assert_eq!((p.ascendancy_spent, p.passive_spent), (1, 0));

        // A free node costs nothing, even with the pool full.
        a.try_allocate(&t, i(&t, 12)).unwrap();
        assert_eq!(a.points(&t).ascendancy_spent, 1);
        assert!(!costs_point(t.node(i(&t, 12))));

        assert_eq!(
            a.try_allocate(&t, i(&t, 13)),
            Err(AllocError::OverBudget(PointKind::Ascendancy))
        );
        a.try_allocate(&t, i(&t, 2)).unwrap();
        assert_eq!(a.points(&t).passive_spent, 1, "main tree uses its own pool");
    }
}
