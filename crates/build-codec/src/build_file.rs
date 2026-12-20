//! GGG in-game Build Planner `.build` JSON ("Version: 1 (Experimental)", PoE2 only).
//!
//! Passives use string ids (`strength89`); use [`crate::idmap::IdMap`] to translate to numeric hashes.
//!
//! **Open question — `weapon_set` base.** GGG documents `weapon_set` as 0–2; PoB2 writes its allocMode
//! (0 = global, 1–3 = sets). [`WeaponSetScheme`] makes this configurable; the default is PoB's, and it
//! must be tested in-game before relying on it. Attribute choices are only expressible as hover text
//! (`additional_text: "Allocate Strength"`), which is what PoB2 does too.

use crate::{Allocation, AttributeOverrides, NodeHash, Result, idmap::IdMap};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WeaponSetScheme {
    /// `weapon_set` = PoB allocMode: absent/0 = global, 1..=3 = set N.
    #[default]
    PobAllocMode,
    /// GGG docs reading: absent = global, `weapon_set` 0..=2 = set N+1 (so only two sets).
    GggZeroBased,
}

impl WeaponSetScheme {
    fn encode(self, set: usize) -> Option<u8> {
        match self {
            Self::PobAllocMode => Some(set as u8 + 1),
            Self::GggZeroBased => Some(set as u8),
        }
    }
    fn decode(self, v: Option<u8>) -> Option<usize> {
        match (self, v) {
            (_, None) | (Self::PobAllocMode, Some(0)) => None,
            (Self::PobAllocMode, Some(n)) => Some(usize::from(n) - 1),
            (Self::GggZeroBased, Some(n)) => Some(usize::from(n)),
        }
        .filter(|s| *s < 3)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum BuildPassive {
    Id(String),
    Detailed(PassiveDetail),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PassiveDetail {
    pub id: String,
    /// Shape not documented in our notes; kept opaque.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level_interval: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weapon_set: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_text: Option<String>,
}

impl BuildPassive {
    pub fn id(&self) -> &str {
        match self {
            Self::Id(s) => s,
            Self::Detailed(d) => &d.id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Build {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// e.g. `Warrior1`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ascendancy: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passives: Vec<BuildPassive>,
    /// Skills / inventory slots are not modelled; kept as opaque JSON for round-trip.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inventory_slots: Vec<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

type AttrSel = fn(&mut AttributeOverrides) -> &mut Vec<NodeHash>;
const ATTR: [(&str, AttrSel); 3] = [
    ("Strength", |a| &mut a.strength),
    ("Dexterity", |a| &mut a.dexterity),
    ("Intelligence", |a| &mut a.intelligence),
];

impl Build {
    pub fn from_json(s: &str) -> Result<Self> {
        Ok(serde_json::from_str(s)?)
    }
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Build the passive list from an allocation. Returns node hashes with no string id in `ids`.
    pub fn set_passives(
        &mut self,
        alloc: &Allocation,
        ids: &IdMap,
        scheme: WeaponSetScheme,
    ) -> Vec<NodeHash> {
        let mut missing = Vec::new();
        let mut out = Vec::new();
        let mut a = alloc.attributes.clone();
        let mut push = |h: NodeHash, set: Option<usize>, out: &mut Vec<BuildPassive>| {
            let Some(id) = ids.string_id(h) else {
                return missing.push(h);
            };
            let text = ATTR
                .iter()
                .find(|(_, f)| f(&mut a).contains(&h))
                .map(|(n, _)| format!("Allocate {n}"));
            let weapon_set = set.and_then(|s| scheme.encode(s));
            out.push(if weapon_set.is_none() && text.is_none() {
                BuildPassive::Id(id.to_owned())
            } else {
                BuildPassive::Detailed(PassiveDetail {
                    id: id.to_owned(),
                    level_interval: None,
                    weapon_set,
                    additional_text: text,
                })
            });
        };
        alloc.global.iter().for_each(|&h| push(h, None, &mut out));
        for (i, w) in alloc.weapon_sets.iter().enumerate() {
            w.iter().for_each(|&h| push(h, Some(i), &mut out));
        }
        self.passives = out;
        missing
    }

    /// Write level windows onto passives already in the build. `intervals` maps node hash to
    /// `[min_level, max_level]`.
    ///
    /// **Assumption:** GGG's `level_interval` is not documented in our notes; we write a two-element JSON
    /// array `[min, max]` of player levels. Nodes without an entry are left as they are. Verify in-game.
    pub fn set_level_intervals(
        &mut self,
        ids: &IdMap,
        intervals: &std::collections::HashMap<NodeHash, [u8; 2]>,
    ) {
        for p in &mut self.passives {
            let Some(iv) = ids.hash(p.id()).and_then(|h| intervals.get(&h)) else {
                continue;
            };
            let value = Value::from(vec![iv[0], iv[1]]);
            match p {
                BuildPassive::Detailed(d) => d.level_interval = Some(value),
                BuildPassive::Id(id) => {
                    *p = BuildPassive::Detailed(PassiveDetail {
                        id: std::mem::take(id),
                        level_interval: Some(value),
                        weapon_set: None,
                        additional_text: None,
                    })
                }
            }
        }
    }

    /// Resolve passives to an [`Allocation`]. Returns string ids unknown to `ids`.
    pub fn allocation(&self, ids: &IdMap, scheme: WeaponSetScheme) -> (Allocation, Vec<String>) {
        let (mut alloc, mut unknown) = (Allocation::default(), Vec::new());
        for p in &self.passives {
            let Some(h) = ids.hash(p.id()) else {
                unknown.push(p.id().to_owned());
                continue;
            };
            let (set, text) = match p {
                BuildPassive::Id(_) => (None, None),
                BuildPassive::Detailed(d) => {
                    (scheme.decode(d.weapon_set), d.additional_text.as_deref())
                }
            };
            match set {
                Some(s) => alloc.weapon_sets[s].push(h),
                None => alloc.global.push(h),
            }
            if let Some(t) = text
                && let Some((_, f)) = ATTR.iter().find(|(n, _)| t.contains(n))
            {
                f(&mut alloc.attributes).push(h);
            }
        }
        (alloc, unknown)
    }
}
