//! Source-format-independent, serializable description of a passive tree.
//!
//! Every loader (GGG's official export, our own JSON, the synthetic generator,
//! later possibly a game-file extractor) produces a [`RawTree`]. It is then
//! turned into a [`crate::PassiveTree`] with positions, adjacency and edge
//! geometry precomputed.
//!
//! The JSON produced by `serde_json::to_string(&RawTree)` is our canonical
//! interchange format (see [`crate::loader::JsonFileSource`]).

use serde::{Deserialize, Serialize};

/// Stable node identifier as used by the game data (the "skill hash").
pub type NodeId = u32;
/// Group identifier as used by the source data.
pub type GroupId = u32;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RawTree {
    /// Free-form version string of the data (e.g. game patch "1.0.0").
    #[serde(default)]
    pub version: String,
    pub constants: Constants,
    #[serde(default)]
    pub classes: Vec<ClassDef>,
    pub groups: Vec<RawGroup>,
    pub nodes: Vec<RawNode>,
    /// Replacement name/icon/stats for nodes near shared class starts, keyed
    /// by [`SkillOverride::id`] and selected per class via
    /// [`ClassDef::override_pairs`].
    #[serde(default)]
    pub skill_overrides: Vec<SkillOverride>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ClassDef {
    pub name: String,
    #[serde(default)]
    pub ascendancies: Vec<AscendancyDef>,
    /// Starting Strength, Dexterity, Intelligence.
    #[serde(default)]
    pub base_attributes: [u32; 3],
    /// `[base node, override]`: while this class is selected, node `base` is
    /// shown with the [`SkillOverride`] whose id is `override` (GGG
    /// `overridePairs`).
    #[serde(default)]
    pub override_pairs: Vec<[NodeId; 2]>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AscendancyDef {
    /// Data id, e.g. "Monk3"; matches [`RawNode::ascendancy`].
    pub id: String,
    /// Display name, e.g. "Acolyte of Chayula".
    pub name: String,
    /// Vector from the ascendancy start node to the centre of the
    /// ascendancy's background art.
    #[serde(default)]
    pub offset: [f32; 2],
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RawGroup {
    pub id: GroupId,
    pub x: f32,
    pub y: f32,
    /// Orbits used by nodes of this group (informational).
    #[serde(default)]
    pub orbits: Vec<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct NodeFlags {
    pub notable: bool,
    pub keystone: bool,
    pub jewel_socket: bool,
    /// PoE2 "+5 to any attribute" nodes.
    pub attribute: bool,
    /// Group-centre art (PoE2 "mastery"): drawn as decoration, never allocated.
    pub mastery: bool,
    pub ascendancy_start: bool,
    /// Edges touching this node are not drawn.
    pub hide_connection: bool,
    pub blighted: bool,
    pub multiple_choice: bool,
    /// Costs no passive point (GGG `isFree`).
    pub free: bool,
    /// Indices into [`RawTree::classes`] of the classes starting here (PoE2
    /// shares start nodes between pairs of classes).
    pub class_start: Vec<u32>,
}

impl NodeFlags {
    pub fn is_class_start(&self) -> bool {
        !self.class_start.is_empty()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RawNode {
    pub id: NodeId,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub stats: Vec<String>,
    /// Nodes without a group cannot be positioned and are skipped (with a warning).
    pub group: Option<GroupId>,
    #[serde(default)]
    pub orbit: u32,
    #[serde(default)]
    pub orbit_index: u32,
    /// Explicit world position. When absent, computed from group + orbit.
    #[serde(default)]
    pub pos: Option<[f32; 2]>,
    #[serde(default)]
    pub connections: Vec<Connection>,
    #[serde(default)]
    pub flags: NodeFlags,
    /// Id of the ascendancy this node belongs to, if any (e.g. "Monk3").
    #[serde(default)]
    pub ascendancy: Option<String>,
    /// Background art drawn behind a mastery / group-centre node.
    #[serde(default)]
    pub effect_image: Option<String>,
    /// Point-budget changes while the node is allocated.
    #[serde(default)]
    pub grants: PointGrants,
    /// Nodes that must all be allocated before this one can be (GGG
    /// `unlockConstraint.nodes`).
    #[serde(default)]
    pub unlock: Vec<NodeId>,
}

/// Changes to the point budgets granted by an allocated node, e.g. Oracle
/// "Passive Point" (+1 passive) or Witchhunter "Weapon Master" (-100 passive,
/// +100 weapon set).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PointGrants {
    pub passive: i32,
    pub weapon_set: i32,
}

/// Class-specific replacement of a node's display data.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct SkillOverride {
    pub id: NodeId,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub stats: Vec<String>,
}

/// An (undirected) connection to another node, plus how to draw it.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Connection {
    pub id: NodeId,
    /// Path of Building style curvature hint: non-zero = arc of radius
    /// `orbit_radii[|orbit|]`, the sign picking the side. `0` = default rule
    /// (arc on the group circle when both nodes share group and orbit,
    /// straight otherwise).
    #[serde(default)]
    pub orbit: i32,
    /// Explicit arc centre (GGG export `orbitX`/`orbitY`). Takes precedence
    /// over `orbit`.
    #[serde(default)]
    pub arc_center: Option<[f32; 2]>,
    /// Force a straight line even if both nodes share group and orbit.
    #[serde(default)]
    pub straight: bool,
}

impl Connection {
    pub fn to(id: NodeId) -> Self {
        Self {
            id,
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Constants {
    /// Radius of each orbit, in world units. `orbit_radii[0]` is normally 0.
    pub orbit_radii: Vec<f32>,
    /// Number of node slots on each orbit.
    pub skills_per_orbit: Vec<u32>,
    /// Optional explicit angle tables (radians, clockwise from "up"), one per
    /// orbit. An empty or missing table means slots are evenly spaced.
    #[serde(default)]
    pub orbit_angles: Vec<Vec<f32>>,
}

impl Default for Constants {
    fn default() -> Self {
        Self::poe2()
    }
}

impl Constants {
    /// PoE2 orbit layout (from Path of Building PoE2's tree data; GGG's export
    /// does not publish it). Angles are evenly spaced.
    pub fn poe2() -> Self {
        Self {
            orbit_radii: vec![
                0.0, 82.0, 162.0, 335.0, 493.0, 662.0, 846.0, 251.0, 1080.0, 1322.0,
            ],
            skills_per_orbit: vec![1, 12, 24, 24, 72, 72, 72, 24, 72, 144],
            orbit_angles: Vec::new(),
        }
    }

    /// PoE1-style layout: 16- and 40-slot orbits snap to multiples of 30°/45°
    /// and 10°/45°. Used by the synthetic generator.
    pub fn poe_style() -> Self {
        let orbit_radii = vec![0.0, 82.0, 162.0, 335.0, 493.0, 662.0, 846.0];
        let skills_per_orbit = vec![1, 6, 16, 16, 40, 72, 72];
        let orbit_angles = skills_per_orbit
            .iter()
            .map(|&n| special_angle_table(n).unwrap_or_default())
            .collect();
        Self {
            orbit_radii,
            skills_per_orbit,
            orbit_angles,
        }
    }
}

/// The non-uniform angle tables PoE1 uses for 16 and 40 slot orbits, in radians.
pub fn special_angle_table(slots: u32) -> Option<Vec<f32>> {
    let deg: &[f32] = match slots {
        16 => &[
            0., 30., 45., 60., 90., 120., 135., 150., 180., 210., 225., 240., 270., 300., 315.,
            330.,
        ],
        40 => &[
            0., 10., 20., 30., 40., 45., 50., 60., 70., 80., 90., 100., 110., 120., 130., 135.,
            140., 150., 160., 170., 180., 190., 200., 210., 220., 225., 230., 240., 250., 260.,
            270., 280., 290., 300., 310., 315., 320., 330., 340., 350.,
        ],
        _ => return None,
    };
    Some(deg.iter().map(|d| d.to_radians()).collect())
}
