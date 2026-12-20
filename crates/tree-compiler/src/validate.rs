//! Sanity checks on a loaded tree and on the raw export JSON.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::Value;
use tree_data::geometry::{Pos, node_position};
use tree_data::{NodeId, RawTree};

/// Max distance (world units) between GGG's x/y and our orbit-math position.
pub const POS_TOLERANCE: f32 = 8.0;

/// A node whose GGG position disagrees with the orbit math.
#[derive(Debug, Clone, PartialEq)]
pub struct PosIssue {
    pub id: NodeId,
    pub distance: f32,
}

/// Recompute each node's position from its group, orbit and slot, and return
/// those more than `tolerance` away from the position the export gives.
pub fn check_positions(tree: &RawTree, tolerance: f32) -> Vec<PosIssue> {
    let groups: HashMap<_, _> = tree
        .groups
        .iter()
        .map(|g| (g.id, Pos::new(g.x, g.y)))
        .collect();
    let mut issues = Vec::new();
    for n in &tree.nodes {
        let (Some(g), Some([x, y])) = (n.group.and_then(|g| groups.get(&g)), n.pos) else {
            continue;
        };
        let calc = node_position(&tree.constants, *g, n.orbit, n.orbit_index);
        let distance = calc.dist(Pos::new(x, y));
        if distance > tolerance {
            issues.push(PosIssue { id: n.id, distance });
        }
    }
    issues
}

/// Connections pointing at nodes that do not exist (after the loader's filtering).
pub fn dangling_edges(tree: &RawTree) -> Vec<(NodeId, NodeId)> {
    let ids: HashSet<NodeId> = tree.nodes.iter().map(|n| n.id).collect();
    tree.nodes
        .iter()
        .flat_map(|n| n.connections.iter().map(move |c| (n.id, c.id)))
        .filter(|(_, b)| !ids.contains(b))
        .collect()
}

/// Node keys the loader reads or that we know are irrelevant for planning.
const KNOWN_NODE_KEYS: &[&str] = &[
    "name",
    "icon",
    "stats",
    "group",
    "orbit",
    "orbitIndex",
    "x",
    "y",
    "out",
    "in",
    "connections",
    "isNotable",
    "isKeystone",
    "isJewelSocket",
    "isGenericAttribute",
    "isMastery",
    "isAscendancyStart",
    "hideConnection",
    "isBlighted",
    "isMultipleChoice",
    "isMultipleChoiceOption",
    "ascendancyId",
    "classStartIndex",
    "activeEffectImage",
    // present in the export, deliberately ignored
    "skill",
    "recipe",
    "grantedStrength",
    "grantedDexterity",
    "grantedIntelligence",
    "reminderText",
    "flavourText",
    "isProxy",
    "expansionJewel",
    "isSwitchable",
    "unlockConstraint",
    "id",
    "edges",
    "grantedPassivePoints",
    "grantedSkill",
    "multipleChoiceParent",
    "passivePointsGranted",
    "weaponPassivePointsGranted",
    "isFree",
    "isMultipleChoiceVariant",
    "variantEffects",
    "isOnlyImage",
    "inactiveIcon",
    "activeIcon",
    "isFreeAllocate",
    "keystonesInRadius",
];
const KNOWN_TOP_KEYS: &[&str] = &[
    "tree",
    "classes",
    "groups",
    "nodes",
    "edges",
    "skillOverrides",
    "jewelSlots",
    "min_x",
    "min_y",
    "max_x",
    "max_y",
];

/// Keys in the raw JSON that neither the loader nor this tool knows, with counts.
pub fn unknown_fields(root: &Value) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    let Some(obj) = root.as_object() else {
        return out;
    };
    for k in obj.keys().filter(|k| !KNOWN_TOP_KEYS.contains(&k.as_str())) {
        *out.entry(format!("<top>.{k}")).or_insert(0) += 1;
    }
    if let Some(nodes) = obj.get("nodes").and_then(Value::as_object) {
        for n in nodes.values().filter_map(Value::as_object) {
            for k in n.keys().filter(|k| !KNOWN_NODE_KEYS.contains(&k.as_str())) {
                *out.entry(format!("node.{k}")).or_insert(0) += 1;
            }
        }
    }
    out
}

/// Top-level scalars (`tree`, `min_x`...) that define the coordinate frame.
pub fn meta(root: &Value) -> BTreeMap<String, Value> {
    ["tree", "min_x", "min_y", "max_x", "max_y", "scale"]
        .iter()
        .filter_map(|k| root.get(*k).map(|v| (k.to_string(), v.clone())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_data::{RawGroup, RawNode};

    fn node(id: u32, orbit: u32, idx: u32, pos: [f32; 2]) -> RawNode {
        RawNode {
            id,
            group: Some(1),
            orbit,
            orbit_index: idx,
            pos: Some(pos),
            ..Default::default()
        }
    }

    #[test]
    fn flags_only_nodes_off_the_orbit_math() {
        let tree = RawTree {
            groups: vec![RawGroup {
                id: 1,
                x: 1000.0,
                y: 1000.0,
                orbits: vec![],
            }],
            nodes: vec![
                node(1, 2, 0, [1000.0, 838.0]),  // exact: radius 162, straight up
                node(2, 2, 6, [1165.0, 1000.0]), // 3 units off: tolerated (24 slots, slot 6 = 90 deg)
                node(3, 2, 6, [1200.0, 1000.0]), // 38 units off
                RawNode {
                    id: 4,
                    group: Some(1),
                    pos: None,
                    ..Default::default()
                }, // no pos: skipped
            ],
            ..Default::default()
        };
        let issues = check_positions(&tree, POS_TOLERANCE);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].id, 3);
        assert!((issues[0].distance - 38.0).abs() < 0.5);
    }
}
