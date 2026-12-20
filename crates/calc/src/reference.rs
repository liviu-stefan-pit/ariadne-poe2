//! Reference builds checked against headless Path of Building (`tools/pob-oracle`).
//!
//! A reference build is a spec file (`tools/pob-oracle/builds/*.json`) plus the oracle's results for it
//! (`data/pob-export/oracle.jsonl`, written by `oracle.lua spec`), which also give the full list of
//! allocated nodes after PoB pathed the spec's target nodes.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::calc::{Character, Config, Prepared, calculate, calculate_with};
use crate::data::GameData;

#[derive(Debug, Clone, Deserialize)]
pub struct Spec {
    pub name: String,
    pub class: String,
    pub level: u32,
    #[serde(default)]
    pub items: Vec<String>,
    pub skills: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OracleResult {
    pub name: String,
    pub skill: String,
    pub outputs: BTreeMap<String, f64>,
    pub allocated: Vec<u32>,
}

/// Outputs compared against PoB. EHP is not: the engine doesn't model it (see the feasibility report).
pub const COMPARED: &[&str] = &[
    "TotalDPS",
    "AverageHit",
    "Speed",
    "HitChance",
    "CritChance",
    "CritMultiplier",
    "PhysicalMin",
    "PhysicalMax",
    "LightningMin",
    "LightningMax",
    "ColdMin",
    "ColdMax",
    "FireMin",
    "FireMax",
    "ChaosMin",
    "ChaosMax",
    "Life",
    "Mana",
    "EnergyShield",
    "Evasion",
    "Armour",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "Str",
    "Dex",
    "Int",
];

pub struct Reference {
    pub spec: Spec,
    pub oracle: OracleResult,
}

impl Reference {
    pub fn character(&self) -> Character {
        Character {
            class: self.spec.class.clone(),
            level: self.spec.level,
            nodes: self.oracle.allocated.clone(),
            items: self.spec.items.clone(),
            skill: self.spec.skills[0].clone(),
        }
    }
}

/// Load every spec in `builds_dir` that has an oracle result.
pub fn load_references(builds_dir: &Path, oracle_jsonl: &Path) -> Result<Vec<Reference>, String> {
    let text = std::fs::read_to_string(oracle_jsonl)
        .map_err(|e| format!("{}: {e}", oracle_jsonl.display()))?;
    let mut oracle: BTreeMap<String, OracleResult> = BTreeMap::new();
    for line in text
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}'))
        .filter(|l| l.starts_with('{'))
    {
        let r: OracleResult =
            serde_json::from_str(line).map_err(|e| format!("oracle line: {e}"))?;
        oracle.insert(r.name.clone(), r);
    }
    let mut files: Vec<_> = std::fs::read_dir(builds_dir)
        .map_err(|e| format!("{}: {e}", builds_dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let spec: Spec =
            serde_json::from_str(&std::fs::read_to_string(&f).map_err(|e| e.to_string())?)
                .map_err(|e| format!("{}: {e}", f.display()))?;
        if let Some(o) = oracle.remove(&spec.name) {
            out.push(Reference { spec, oracle: o });
        }
    }
    Ok(out)
}

/// Relative difference in percent; equal zeros are 0.
pub fn diff_pct(ours: f64, pob: f64) -> f64 {
    if ours == pob {
        0.0
    } else if pob == 0.0 {
        100.0
    } else {
        (ours - pob).abs() / pob.abs() * 100.0
    }
}

/// Node power checked against PoB: each unallocated passive node added on its own to a reference build.
#[derive(Debug, Default)]
pub struct PowerReport {
    pub total: usize,
    /// Every compared output within 0.5% of PoB.
    pub matched: usize,
    /// Off by more than 0.5%, but the engine reported the node as (partly) not modelled.
    pub flagged: usize,
    /// Off by more than 0.5% with nothing reported: wrong numbers presented as right. Must be empty.
    pub silent: Vec<PowerMiss>,
    /// Per node type ("Normal", "Notable", "Keystone", "Ascendancy"): (total, matched).
    pub by_kind: BTreeMap<String, (usize, usize)>,
    /// Why flagged nodes were flagged, with counts.
    pub reasons: BTreeMap<String, usize>,
}

#[derive(Debug)]
pub struct PowerMiss {
    pub node: u32,
    pub diff_pct: f64,
    pub what: String,
}

/// Compare node power with PoB's (`oracle.lua power` output, one JSON line per node). None when the file
/// doesn't exist.
pub fn check_node_power(
    data: &GameData,
    prepared: &Prepared,
    config: &Config,
    pob_power: &Path,
) -> Option<PowerReport> {
    #[derive(Deserialize)]
    struct Line {
        node: u32,
        #[serde(rename = "type")]
        kind: String,
        #[serde(default)]
        outputs: BTreeMap<String, f64>,
    }
    let text = std::fs::read_to_string(pob_power).ok()?;
    let base = calculate(data, prepared, config);
    let mut r = PowerReport::default();
    for line in text
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}'))
        .filter(|l| l.starts_with('{'))
    {
        let Ok(l) = serde_json::from_str::<Line>(line) else {
            continue;
        };
        if l.node == 0 || l.outputs.is_empty() {
            continue;
        }
        let out = calculate_with(data, prepared, config, &[l.node]);
        let mut worst = (0.0f64, String::new());
        for k in COMPARED {
            let Some(&pob) = l.outputs.get(*k) else {
                continue;
            };
            let d = diff_pct(out.get(k), pob);
            if d > worst.0 {
                worst = (d, format!("{k}: PoB {pob:.2}, ours {:.2}", out.get(k)));
            }
        }
        r.total += 1;
        let kind = r.by_kind.entry(l.kind).or_default();
        kind.0 += 1;
        if worst.0 <= 0.5 {
            r.matched += 1;
            kind.1 += 1;
            continue;
        }
        let mut why: Vec<String> = out
            .unread
            .iter()
            .filter(|u| !base.unread.contains(u))
            .cloned()
            .collect();
        why.extend(
            out.unsupported
                .iter()
                .skip(base.unsupported.len())
                .map(|u| {
                    // "node <id> <name>: <stat> (<reason>)" -> "<stat> (<reason>)"
                    u.split_once(": ")
                        .map(|(_, r)| r.to_string())
                        .unwrap_or_else(|| u.clone())
                }),
        );
        if why.is_empty() {
            r.silent.push(PowerMiss {
                node: l.node,
                diff_pct: worst.0,
                what: worst.1,
            });
        } else {
            r.flagged += 1;
            for w in why {
                *r.reasons.entry(w).or_default() += 1;
            }
        }
    }
    Some(r)
}
