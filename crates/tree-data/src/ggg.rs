//! Loader for GGG's official PoE2 passive tree export
//! (`github.com/grindinggear/poe2-skilltree-export`: `data.json` + `assets/`).
//!
//! The export gives explicit node positions and arc centres, so no orbit
//! constants are needed for layout; [`Constants::poe2`] is still attached for
//! implicit same-orbit arcs.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::Deserialize;

use crate::loader::{LoadError, TreeSource};
use crate::raw::{
    AscendancyDef, ClassDef, Connection, Constants, NodeFlags, NodeId, PointGrants, RawGroup,
    RawNode, RawTree, SkillOverride,
};

/// Reads `<dir>/data.json` of a local clone of the export.
pub struct GggExportSource {
    pub dir: PathBuf,
}

impl TreeSource for GggExportSource {
    fn describe(&self) -> String {
        format!("GGG export {}", self.dir.display())
    }

    fn load_raw(&self) -> Result<RawTree, LoadError> {
        let bytes = std::fs::read(self.dir.join("data.json"))?;
        parse(&bytes)
    }
}

#[derive(Deserialize)]
struct Data {
    #[serde(default)]
    classes: Vec<GClass>,
    groups: HashMap<String, GGroup>,
    nodes: HashMap<String, GNode>,
    #[serde(default, rename = "skillOverrides")]
    skill_overrides: HashMap<String, GOverride>,
}

#[derive(Deserialize)]
struct GOverride {
    #[serde(default)]
    name: String,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    stats: Vec<String>,
}

#[derive(Deserialize)]
struct GClass {
    name: String,
    #[serde(default)]
    ascendancies: Vec<GAscendancy>,
    #[serde(default)]
    base_str: u32,
    #[serde(default)]
    base_dex: u32,
    #[serde(default)]
    base_int: u32,
    /// `{"base id": override id}`, or `[]` when empty.
    #[serde(default, rename = "overridePairs")]
    override_pairs: Option<serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GAscendancy {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    offset_x: f32,
    #[serde(default)]
    offset_y: f32,
}

#[derive(Deserialize)]
struct GGroup {
    x: f32,
    y: f32,
    #[serde(default)]
    orbits: Vec<u32>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct GNode {
    name: String,
    icon: Option<String>,
    stats: Vec<String>,
    group: Option<u32>,
    orbit: u32,
    orbit_index: u32,
    x: Option<f32>,
    y: Option<f32>,
    out: Vec<String>,
    #[serde(rename = "in")]
    in_: Vec<String>,
    connections: Vec<GConnection>,
    is_notable: bool,
    is_keystone: bool,
    is_jewel_socket: bool,
    is_generic_attribute: bool,
    is_mastery: bool,
    is_ascendancy_start: bool,
    hide_connection: bool,
    is_blighted: bool,
    is_multiple_choice: bool,
    is_multiple_choice_option: bool,
    ascendancy_id: Option<String>,
    class_start_index: Option<serde_json::Value>,
    active_effect_image: Option<String>,
    is_free: bool,
    granted_passive_points: i32,
    passive_points_granted: i32,
    weapon_passive_points_granted: i32,
    unlock_constraint: Option<GUnlock>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct GUnlock {
    nodes: Vec<NodeId>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GConnection {
    to: String,
    #[serde(default)]
    orbit: i32,
    orbit_x: Option<f32>,
    orbit_y: Option<f32>,
}

pub fn parse(bytes: &[u8]) -> Result<RawTree, LoadError> {
    let data: Data = serde_json::from_slice(bytes).map_err(|e| LoadError::Parse(e.to_string()))?;

    // Unreleased ascendancy slots still ship node layouts: ones with a null
    // name (e.g. "Ranger2") and ones no class lists (e.g. "Templar1"). The
    // game does not show them, so keep only named, listed ascendancies.
    let released: std::collections::HashSet<&str> = data
        .classes
        .iter()
        .flat_map(|c| &c.ascendancies)
        .filter(|a| a.name.as_deref().is_some_and(|n| !n.is_empty()))
        .map(|a| a.id.as_str())
        .collect();
    let dropped: std::collections::HashSet<NodeId> = data
        .nodes
        .iter()
        .filter(|(_, n)| {
            n.ascendancy_id.as_deref().is_some_and(|a| !released.contains(a))
                // "Sinister Jewel Sockets" (ids `voices_jewel_slot*`): unconnected
                // blighted sockets that only a special jewel reveals. The game
                // doesn't draw them on the normal tree.
                || (n.is_blighted && n.is_jewel_socket && n.out.is_empty() && n.in_.is_empty())
        })
        .filter_map(|(k, _)| k.parse().ok())
        .collect();

    // Drawing info for each undirected pair, from whichever side lists it.
    let mut shapes: HashMap<(NodeId, NodeId), Connection> = HashMap::new();
    for (key, n) in &data.nodes {
        let Ok(a) = key.parse::<NodeId>() else {
            continue;
        };
        for c in &n.connections {
            let Ok(b) = c.to.parse::<NodeId>() else {
                continue;
            };
            let conn = match (c.orbit, c.orbit_x, c.orbit_y) {
                (0, _, _) => Connection {
                    id: b,
                    straight: true,
                    ..Default::default()
                },
                (_, Some(x), Some(y)) => Connection {
                    id: b,
                    arc_center: Some([x, y]),
                    ..Default::default()
                },
                (o, _, _) => Connection {
                    id: b,
                    orbit: o,
                    ..Default::default()
                },
            };
            shapes.insert((a.min(b), a.max(b)), conn);
        }
    }

    let mut nodes = Vec::with_capacity(data.nodes.len());
    for (key, n) in data.nodes {
        // skips the synthetic "root" entry
        let Ok(id) = key.parse::<NodeId>() else {
            continue;
        };
        if dropped.contains(&id) {
            continue;
        }
        let mut connections = Vec::with_capacity(n.out.len() + n.in_.len());
        for other in n.out.iter().chain(&n.in_) {
            let Ok(b) = other.parse::<NodeId>() else {
                continue;
            };
            if dropped.contains(&b) {
                continue;
            }
            let mut c = shapes
                .get(&(id.min(b), id.max(b)))
                .copied()
                .unwrap_or_default();
            c.id = b;
            connections.push(c);
        }
        let class_start = match &n.class_start_index {
            Some(serde_json::Value::Array(v)) => v
                .iter()
                .filter_map(|x| x.as_u64())
                .map(|x| x as u32)
                .collect(),
            Some(serde_json::Value::Number(x)) => {
                x.as_u64().map(|x| vec![x as u32]).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        nodes.push(RawNode {
            id,
            name: clean_markup(&n.name),
            icon: n.icon,
            stats: n
                .stats
                .iter()
                .flat_map(|s| s.lines().map(clean_markup).collect::<Vec<_>>())
                .collect(),
            group: n.group,
            orbit: n.orbit,
            orbit_index: n.orbit_index,
            pos: n.x.zip(n.y).map(|(x, y)| [x, y]),
            connections,
            flags: NodeFlags {
                notable: n.is_notable,
                keystone: n.is_keystone,
                jewel_socket: n.is_jewel_socket,
                attribute: n.is_generic_attribute,
                mastery: n.is_mastery,
                ascendancy_start: n.is_ascendancy_start,
                hide_connection: n.hide_connection,
                blighted: n.is_blighted,
                multiple_choice: n.is_multiple_choice || n.is_multiple_choice_option,
                free: n.is_free,
                class_start,
            },
            ascendancy: n.ascendancy_id,
            effect_image: n.active_effect_image,
            grants: PointGrants {
                passive: n.granted_passive_points + n.passive_points_granted,
                weapon_set: n.weapon_passive_points_granted,
            },
            unlock: n.unlock_constraint.map(|u| u.nodes).unwrap_or_default(),
        });
    }
    // HashMap order is random; keep the tree deterministic.
    nodes.sort_unstable_by_key(|n| n.id);

    let mut groups: Vec<RawGroup> = data
        .groups
        .into_iter()
        .filter_map(|(k, g)| {
            Some(RawGroup {
                id: k.parse().ok()?,
                x: g.x,
                y: g.y,
                orbits: g.orbits,
            })
        })
        .collect();
    groups.sort_unstable_by_key(|g| g.id);

    let classes = data
        .classes
        .into_iter()
        .map(|c| ClassDef {
            base_attributes: [c.base_str, c.base_dex, c.base_int],
            override_pairs: match &c.override_pairs {
                Some(serde_json::Value::Object(m)) => m
                    .iter()
                    .filter_map(|(k, v)| Some([k.parse().ok()?, u32::try_from(v.as_u64()?).ok()?]))
                    .collect(),
                _ => Vec::new(),
            },
            name: c.name,
            ascendancies: c
                .ascendancies
                .into_iter()
                .map(|a| AscendancyDef {
                    name: a.name.unwrap_or_default(),
                    id: a.id,
                    offset: [a.offset_x, a.offset_y],
                })
                .collect(),
        })
        .collect();

    let mut skill_overrides: Vec<SkillOverride> = data
        .skill_overrides
        .into_iter()
        .filter_map(|(k, o)| {
            Some(SkillOverride {
                id: k.parse().ok()?,
                name: clean_markup(&o.name),
                icon: o.icon,
                stats: o
                    .stats
                    .iter()
                    .flat_map(|s| s.lines().map(clean_markup).collect::<Vec<_>>())
                    .collect(),
            })
        })
        .collect();
    skill_overrides.sort_unstable_by_key(|o| o.id);

    Ok(RawTree {
        version: "GGG export".into(),
        constants: Constants::poe2(),
        classes,
        groups,
        nodes,
        skill_overrides,
    })
}

/// `"[EnergyShield|Energy Shield] does [Melee]"` -> `"Energy Shield does Melee"`,
/// and `"Grants Skill: <underline>{Life Remnants}"` -> `"Grants Skill: Life Remnants"`.
pub fn clean_markup(s: &str) -> String {
    let s = strip_style_tags(s);
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find(']') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let inner = &rest[open + 1..open + close];
        out.push_str(inner.rsplit('|').next().unwrap_or(inner));
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out
}

/// `<tag>{text}` -> `text` (GGG styling such as `<underline>` and `<i>`;
/// nesting allowed). Anything else, including a lone `<`, is kept.
fn strip_style_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let tag_len = after
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(after.len());
        let mut depth = 1;
        let end = (tag_len > 0 && after[tag_len..].starts_with(">{"))
            .then(|| {
                after[tag_len + 2..].char_indices().find_map(|(i, c)| {
                    match c {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    (depth == 0).then_some(i)
                })
            })
            .flatten();
        match end {
            Some(end) => {
                let body = &after[tag_len + 2..];
                out.push_str(&strip_style_tags(&body[..end]));
                rest = &body[end + 1..];
            }
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::EdgeShape;
    use crate::tree::PassiveTree;

    const SAMPLE: &str = r#"{
        "tree": "Default",
        "classes": [{"name": "Monk", "ascendancies": [{"id": "Monk3", "name": "Acolyte of Chayula", "offsetX": -1154, "offsetY": 666}]}],
        "groups": {"1": {"x": 0, "y": 0, "orbits": [0, 2]}, "2": {"x": 5000, "y": 0, "orbits": [9]}},
        "nodes": {
            "root": {"group": 0, "out": ["10"], "in": []},
            "10": {"skill": 10, "name": "START", "classStartIndex": [4, 10], "group": 1, "x": 0, "y": 0, "out": ["11", "74"], "in": []},
            "11": {"skill": 11, "name": "A", "stats": ["+5 to any [Attributes|Attribute]"], "isGenericAttribute": true,
                   "group": 1, "orbit": 2, "orbitIndex": 0, "x": 0, "y": -162,
                   "connections": [{"to": "12", "orbit": 2, "orbitX": 0, "orbitY": 0}], "out": ["12"], "in": ["10"]},
            "12": {"skill": 12, "name": "B", "group": 1, "orbit": 2, "orbitIndex": 6, "x": 162, "y": 0,
                   "connections": [{"to": "13", "orbit": 0}], "out": ["13"], "in": ["11"]},
            "13": {"skill": 13, "name": "C", "group": 1, "orbit": 2, "orbitIndex": 12, "x": 0, "y": 162, "out": [], "in": ["12"]},
            "74": {"skill": 74, "name": "Acolyte of Chayula", "ascendancyId": "Monk3", "isAscendancyStart": true,
                   "group": 2, "orbit": 9, "orbitIndex": 0, "x": 5000, "y": -1322, "out": [], "in": ["10"]}
        }
    }"#;

    #[test]
    fn parses_ggg_shape() {
        let raw = parse(SAMPLE.as_bytes()).unwrap();
        assert_eq!(raw.nodes.len(), 5, "root is skipped");
        let tree = PassiveTree::build(raw);
        assert!(tree.warnings.is_empty(), "{:?}", tree.warnings);
        let i = |id| tree.idx_of(id).unwrap();
        assert_eq!(tree.class_start(4), Some(i(10)));
        assert_eq!(tree.class_start(10), Some(i(10)));
        assert_eq!(tree.ascendancy_start("Monk3"), Some(i(74)));
        assert_eq!(tree.node(i(11)).stats, ["+5 to any Attribute"]);
        assert_eq!(tree.classes[0].ascendancies[0].offset, [-1154.0, 666.0]);
        assert_eq!(tree.node(i(12)).pos.x, 162.0);

        let edge = |a, b| {
            let (a, b) = (i(a), i(b));
            *tree
                .edges
                .iter()
                .find(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a))
                .unwrap()
        };
        assert!(
            matches!(edge(11, 12).shape, EdgeShape::Arc { radius, .. } if (radius - 162.0).abs() < 1e-3)
        );
        assert_eq!(
            edge(12, 13).shape,
            EdgeShape::Line,
            "orbit 0 connection forces a straight line"
        );
        assert!(edge(10, 11).hidden && edge(10, 74).hidden && !edge(11, 12).hidden);
    }

    #[test]
    fn markup() {
        assert_eq!(
            clean_markup("[EnergyShield|Energy Shield] and [Melee] x"),
            "Energy Shield and Melee x"
        );
        assert_eq!(clean_markup("no tags"), "no tags");
        assert_eq!(
            clean_markup("Grants Skill: <underline>{Life Remnants}"),
            "Grants Skill: Life Remnants"
        );
        assert_eq!(
            clean_markup("<i>{a <underline>{[Fire|fire]} b} and 1 < 2"),
            "a fire b and 1 < 2"
        );
    }
}
