//! Game data for the calculator, loaded from the JSON files `tools/pob-oracle/export.lua` writes from a
//! local Path of Building clone. That data is game-derived and unlicensed, so it is never committed:
//! point [`GameData::load`] at the export folder.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Map, Value};

use crate::modifier::{Kind, Mod, Name, Tag};

/// String interner for modifier names. Frozen after loading: queries for a name the data never
/// mentions simply find nothing.
#[derive(Default, Debug, Clone)]
pub struct Names {
    ids: HashMap<Box<str>, Name>,
    strings: Vec<Box<str>>,
}

impl Names {
    pub fn intern(&mut self, s: &str) -> Name {
        if let Some(&n) = self.ids.get(s) {
            return n;
        }
        let n = Name(self.strings.len() as u32);
        self.strings.push(s.into());
        self.ids.insert(s.into(), n);
        n
    }
    pub fn get(&self, s: &str) -> Option<Name> {
        self.ids.get(s).copied()
    }
    pub fn str(&self, n: Name) -> &str {
        &self.strings[n.0 as usize]
    }
}

#[derive(Debug)]
pub enum LoadError {
    Io(String, std::io::Error),
    Json(String, serde_json::Error),
    Missing(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Io(p, e) => write!(f, "{p}: {e}"),
            LoadError::Json(p, e) => write!(f, "{p}: {e}"),
            LoadError::Missing(s) => write!(f, "missing {s}"),
        }
    }
}
impl std::error::Error for LoadError {}

#[derive(Debug, Clone)]
pub struct Class {
    pub base_str: f64,
    pub base_dex: f64,
    pub base_int: f64,
}

#[derive(Debug, Clone, Default)]
pub struct WeaponBase {
    /// Min/max per damage type, in [`DAMAGE_TYPES`] order.
    pub min: [f64; 5],
    pub max: [f64; 5],
    pub crit_chance: f64,
    pub attack_rate: f64,
}

#[derive(Debug, Clone, Default)]
pub struct ArmourBase {
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
}

#[derive(Debug, Clone)]
pub struct ItemBase {
    pub item_type: String,
    pub quality: f64,
    pub weapon: Option<WeaponBase>,
    pub armour: Option<ArmourBase>,
}

/// How one skill stat turns into modifiers: each modifier's value is
/// `value` if set, else `stat * mult / div + base`.
#[derive(Debug, Clone, Default)]
pub struct StatMapEntry {
    pub mods: Vec<Mod>,
    pub mult: f64,
    pub div: f64,
    pub base: f64,
    pub value: Option<f64>,
    pub skill_flag: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SkillLevel {
    pub base_multiplier: Option<f64>,
    pub crit_chance: Option<f64>,
    pub damage_multiplier: Option<f64>,
    pub attack_speed_multiplier: Option<f64>,
    pub additional_attack_time: Option<f64>,
    pub level_requirement: f64,
    /// Level fields the engine doesn't model but that change damage; reported when used.
    pub unsupported: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct StatSetLevel {
    /// Value of `stats[i]`, if the level gives one (otherwise the stat counts as 1).
    pub values: Vec<Option<f64>>,
    pub interpolation: Vec<u8>,
    pub actor_level: f64,
    pub extra: SkillLevel,
}

#[derive(Debug, Clone, Default)]
pub struct StatSet {
    pub label: String,
    pub base_effectiveness: f64,
    pub incremental_effectiveness: f64,
    pub damage_incremental_effectiveness: f64,
    pub base_flags: Vec<String>,
    pub constant_stats: Vec<(String, f64)>,
    pub stats: Vec<String>,
    pub levels: Vec<StatSetLevel>,
    pub stat_map: HashMap<String, StatMapEntry>,
    pub base_mods: Vec<Mod>,
}

#[derive(Debug, Clone, Default)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub cast_time: f64,
    pub skill_types: Vec<u32>,
    pub weapon_types: Vec<String>,
    pub levels: Vec<SkillLevel>,
    pub stat_sets: Vec<StatSet>,
    pub stat_map: HashMap<String, StatMapEntry>,
    pub base_mods: Vec<Mod>,
    pub support: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub name: String,
    pub mods: Vec<Mod>,
    /// For attribute nodes: the modifiers of each choice (PoB's default is the first, Strength).
    pub attribute_options: Vec<Vec<Mod>>,
}

#[derive(Debug, Clone)]
pub struct Line {
    pub mods: Vec<Mod>,
    pub parsed: bool,
}

/// Numbers from PoB's data tables the pipeline uses.
#[derive(Debug, Clone, Default)]
pub struct Constants {
    pub life_per_level: f64,
    pub mana_per_level: f64,
    pub accuracy_per_level: f64,
    pub base_evasion: f64,
    pub base_crit_bonus: f64,
    pub base_max_resist: f64,
    pub accuracy_per_dex: f64,
    pub armour_ratio: f64,
    pub enemy_phys_reduction_cap: f64,
    pub neg_armour_bonus_cap: f64,
    pub enemy_max_resist: f64,
    pub max_resist_cap: f64,
    pub resist_floor: f64,
    pub monster_evasion: Vec<f64>,
    pub monster_armour: Vec<f64>,
    pub pinnacle_evasion_mean: f64,
    pub pinnacle_armour_mean: f64,
    pub skill_damage_base_effectiveness: f64,
}

/// PoB's weaponTypeInfo: the modifier flag a weapon type sets, and its class.
#[derive(Debug, Clone)]
pub struct WeaponType {
    pub flag: String,
    pub one_hand: bool,
    pub melee: bool,
}

pub const DAMAGE_TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];

pub struct GameData {
    pub names: Names,
    pub mod_flags: HashMap<String, u64>,
    pub keyword_flags: HashMap<String, u32>,
    pub skill_types: HashMap<String, u32>,
    pub constants: Constants,
    pub weapon_types: HashMap<String, WeaponType>,
    pub classes: HashMap<String, Class>,
    pub bases: HashMap<String, ItemBase>,
    /// Gem name -> granted effect (skill) id.
    pub gems: HashMap<String, String>,
    pub skills: HashMap<String, Skill>,
    pub stat_map: HashMap<String, StatMapEntry>,
    pub nodes: HashMap<u32, Node>,
    pub lines: HashMap<String, Line>,
}

fn read(dir: &Path, file: &str) -> Result<Value, LoadError> {
    let p = dir.join(file);
    let text =
        std::fs::read_to_string(&p).map_err(|e| LoadError::Io(p.display().to_string(), e))?;
    serde_json::from_str(&text).map_err(|e| LoadError::Json(p.display().to_string(), e))
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}
fn get_num(o: &Value, k: &str) -> Option<f64> {
    o.get(k).and_then(num)
}
fn obj(v: &Value) -> &Map<String, Value> {
    static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    v.as_object().unwrap_or_else(|| EMPTY.get_or_init(Map::new))
}
fn arr(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// A JSON object or array of levels, as a list indexed from level 1.
fn level_list(v: Option<&Value>) -> Vec<&Value> {
    match v {
        Some(Value::Array(a)) => a.iter().collect(),
        Some(Value::Object(o)) => {
            let mut pairs: Vec<(usize, &Value)> = o
                .iter()
                .filter_map(|(k, v)| k.parse().ok().map(|i| (i, v)))
                .collect();
            pairs.sort_by_key(|p| p.0);
            let len = pairs.last().map(|p| p.0).unwrap_or(0);
            let mut out = vec![&Value::Null; len];
            for (i, v) in pairs {
                out[i - 1] = v;
            }
            out
        }
        _ => Vec::new(),
    }
}

impl GameData {
    pub fn load(dir: impl AsRef<Path>) -> Result<GameData, LoadError> {
        let dir = dir.as_ref();
        let mut names = Names::default();

        let enums = read(dir, "enums.json")?;
        let to_map_u64 = |v: &Value| -> HashMap<String, u64> {
            obj(v)
                .iter()
                .filter_map(|(k, v)| num(v).map(|n| (k.clone(), n as u64)))
                .collect()
        };
        let mod_flags = to_map_u64(&enums["ModFlag"]);
        let keyword_flags = to_map_u64(&enums["KeywordFlag"])
            .into_iter()
            .map(|(k, v)| (k, v as u32))
            .collect();
        let skill_types: HashMap<String, u32> = to_map_u64(&enums["SkillType"])
            .into_iter()
            .map(|(k, v)| (k, v as u32))
            .collect();

        let c = read(dir, "constants.json")?;
        let cc = &c["characterConstants"];
        let misc = &c["misc"];
        let need =
            |o: &Value, k: &str| get_num(o, k).ok_or_else(|| LoadError::Missing(k.to_string()));
        let table = |k: &str| arr(c.get(k)).iter().filter_map(num).collect::<Vec<f64>>();
        let constants = Constants {
            life_per_level: need(cc, "life_per_level")?,
            mana_per_level: need(cc, "mana_per_level")?,
            accuracy_per_level: need(cc, "accuracy_rating_per_level")?,
            base_evasion: need(cc, "base_evasion_rating")?,
            base_crit_bonus: need(cc, "base_critical_hit_damage_bonus")?,
            base_max_resist: need(cc, "base_maximum_all_resistances_%")?,
            accuracy_per_dex: need(misc, "AccuracyPerDexBase")?,
            armour_ratio: need(misc, "ArmourRatio")?,
            enemy_phys_reduction_cap: need(misc, "EnemyPhysicalDamageReductionCap")?,
            neg_armour_bonus_cap: need(misc, "NegArmourDmgBonusCap")?,
            enemy_max_resist: need(misc, "EnemyMaxResist")?,
            max_resist_cap: need(misc, "MaxResistCap")?,
            resist_floor: need(misc, "ResistFloor")?,
            monster_evasion: table("monsterEvasionTable"),
            monster_armour: table("monsterArmourTable"),
            pinnacle_evasion_mean: need(&c["bossStats"], "PinnacleEvasionMean")?,
            pinnacle_armour_mean: need(&c["bossStats"], "PinnacleArmourMean")?,
            skill_damage_base_effectiveness: need(
                &c["gameConstants"],
                "SkillDamageBaseEffectiveness",
            )?,
        };
        let weapon_types = obj(&c["weaponTypeInfo"])
            .iter()
            .map(|(k, v)| {
                let t = WeaponType {
                    flag: v["flag"].as_str().unwrap_or("").to_string(),
                    one_hand: v["oneHand"].as_bool().unwrap_or(false),
                    melee: v["melee"].as_bool().unwrap_or(false),
                };
                (k.clone(), t)
            })
            .collect();

        let classes = obj(&read(dir, "classes.json")?)
            .iter()
            .map(|(k, v)| {
                let class = Class {
                    base_str: get_num(v, "base_str").unwrap_or(0.0),
                    base_dex: get_num(v, "base_dex").unwrap_or(0.0),
                    base_int: get_num(v, "base_int").unwrap_or(0.0),
                };
                (k.clone(), class)
            })
            .collect();

        let bases = obj(&read(dir, "bases.json")?)
            .iter()
            .map(|(k, v)| {
                let weapon = v.get("weapon").map(|w| {
                    let mut wb = WeaponBase {
                        crit_chance: get_num(w, "CritChanceBase").unwrap_or(0.0),
                        attack_rate: get_num(w, "AttackRateBase").unwrap_or(1.0),
                        ..Default::default()
                    };
                    for (i, t) in DAMAGE_TYPES.iter().enumerate() {
                        wb.min[i] = get_num(w, &format!("{t}Min")).unwrap_or(0.0);
                        wb.max[i] = get_num(w, &format!("{t}Max")).unwrap_or(0.0);
                    }
                    wb
                });
                let armour = v.get("armour").map(|a| ArmourBase {
                    armour: get_num(a, "Armour").unwrap_or(0.0),
                    evasion: get_num(a, "Evasion").unwrap_or(0.0),
                    energy_shield: get_num(a, "EnergyShield").unwrap_or(0.0),
                });
                let base = ItemBase {
                    item_type: v["type"].as_str().unwrap_or("").to_string(),
                    quality: get_num(v, "quality").unwrap_or(0.0),
                    weapon,
                    armour,
                };
                (k.clone(), base)
            })
            .collect();

        let gems = obj(&read(dir, "gems.json")?)
            .iter()
            .filter_map(|(k, v)| {
                v["grantedEffectId"]
                    .as_str()
                    .map(|id| (k.clone(), id.to_string()))
            })
            .collect();

        let stat_map = obj(&read(dir, "statmap.json")?)
            .iter()
            .map(|(k, v)| (k.clone(), stat_map_entry(v, &mut names)))
            .collect();

        let skills = obj(&read(dir, "skills.json")?)
            .iter()
            .map(|(id, v)| (id.clone(), skill(id, v, &mut names)))
            .collect();

        let nodes = obj(&read(dir, "nodes.json")?)
            .iter()
            .filter_map(|(k, v)| {
                let id: u32 = k.parse().ok()?;
                let node = Node {
                    name: v["name"].as_str().unwrap_or("").to_string(),
                    mods: mod_list(v.get("mods"), &mut names),
                    attribute_options: arr(v.get("attributeOptions"))
                        .iter()
                        .map(|o| mod_list(o.get("mods"), &mut names))
                        .collect(),
                };
                Some((id, node))
            })
            .collect();

        let lines = obj(&read(dir, "lines.json")?)
            .iter()
            .map(|(k, v)| {
                let line = Line {
                    mods: mod_list(v.get("mods"), &mut names),
                    parsed: v.get("unparsed").is_none(),
                };
                (k.clone(), line)
            })
            .collect();

        // Names the pipeline queries that the data might not mention.
        crate::calc::intern_engine_names(&mut names);

        Ok(GameData {
            names,
            mod_flags,
            keyword_flags,
            skill_types,
            constants,
            weapon_types,
            classes,
            bases,
            gems,
            skills,
            stat_map,
            nodes,
            lines,
        })
    }

    pub fn n(&self, s: &str) -> Name {
        self.names
            .get(s)
            .unwrap_or_else(|| panic!("modifier name {s:?} not interned"))
    }
    pub fn mod_flag(&self, s: &str) -> u64 {
        self.mod_flags.get(s).copied().unwrap_or(0)
    }
    pub fn keyword_flag(&self, s: &str) -> u32 {
        self.keyword_flags.get(s).copied().unwrap_or(0)
    }
    pub fn skill_type(&self, s: &str) -> Option<u32> {
        self.skill_types.get(s).copied()
    }
}

fn mod_list(v: Option<&Value>, names: &mut Names) -> Vec<Mod> {
    arr(v).iter().filter_map(|m| parse_mod(m, names)).collect()
}

/// A PoB modifier as exported. A missing value (a skill stat map template) becomes NaN, to be filled in.
pub fn parse_mod(v: &Value, names: &mut Names) -> Option<Mod> {
    let name = names.intern(v["name"].as_str()?);
    let kind = Kind::parse(v["type"].as_str()?);
    let (value, key) = match v.get("value") {
        Some(Value::Object(o)) => (
            o.get("value").and_then(num).unwrap_or(f64::NAN),
            o.get("key").and_then(Value::as_str).map(Arc::<str>::from),
        ),
        Some(x) => (num(x).unwrap_or(f64::NAN), None),
        None => (f64::NAN, None),
    };
    let tags = arr(v.get("tags")).iter().map(parse_tag).collect::<Vec<_>>();
    let mut m = Mod::new(name, kind, value)
        .with_flags(
            get_num(v, "flags").unwrap_or(0.0) as u64,
            get_num(v, "keywordFlags").unwrap_or(0.0) as u32,
        )
        .with_tags(tags);
    m.key = key;
    if kind == Kind::List && m.key.is_none() {
        m.kind = Kind::Other;
    }
    Some(m)
}

fn parse_tag(t: &Value) -> Tag {
    let ty = t["type"].as_str().unwrap_or("?");
    let has_any = |ks: &[&str]| ks.iter().any(|k| t.get(*k).is_some());
    let unsupported = || Tag::Unsupported(format!("{ty} {t}").into());
    match ty {
        "Multiplier"
            if !has_any(&[
                "varList",
                "actor",
                "limitVar",
                "divVar",
                "limitTotal",
                "limitNegTotal",
                "invert",
            ]) =>
        {
            match t["var"].as_str() {
                Some(var) => Tag::Multiplier {
                    var: var.into(),
                    div: get_num(t, "div").unwrap_or(1.0),
                    base: get_num(t, "base").unwrap_or(0.0),
                    limit: get_num(t, "limit"),
                },
                None => unsupported(),
            }
        }
        "PerStat" if !has_any(&["statList", "actor", "limitVar", "divVar", "limitTotal"]) => {
            match t["stat"].as_str() {
                Some(stat) => Tag::PerStat {
                    stat: stat.into(),
                    div: get_num(t, "div").unwrap_or(1.0),
                    base: get_num(t, "base").unwrap_or(0.0),
                    limit: get_num(t, "limit"),
                },
                None => unsupported(),
            }
        }
        "Condition" if !has_any(&["varList"]) => match t["var"].as_str() {
            Some(var) => Tag::Condition {
                var: var.into(),
                neg: t["neg"].as_bool().unwrap_or(false),
            },
            None => unsupported(),
        },
        "ActorCondition" if t["actor"].as_str() == Some("enemy") && !has_any(&["neg"]) => {
            let vars: Vec<Box<str>> = match (t["var"].as_str(), t["varList"].as_array()) {
                (Some(v), _) => vec![v.into()],
                (None, Some(list)) => list
                    .iter()
                    .filter_map(|v| v.as_str())
                    .map(Into::into)
                    .collect(),
                _ => Vec::new(),
            };
            if vars.is_empty() {
                unsupported()
            } else {
                Tag::EnemyCondition { vars }
            }
        }
        "SkillType" => match get_num(t, "skillType") {
            Some(id) => Tag::SkillType {
                id: id as u32,
                neg: t["neg"].as_bool().unwrap_or(false),
            },
            None => unsupported(),
        },
        "Global" => Tag::Global,
        _ => unsupported(),
    }
}

fn stat_map_entry(v: &Value, names: &mut Names) -> StatMapEntry {
    StatMapEntry {
        mods: mod_list(v.get("mods"), names),
        mult: get_num(v, "mult").unwrap_or(1.0),
        div: get_num(v, "div").unwrap_or(1.0),
        base: get_num(v, "base").unwrap_or(0.0),
        value: get_num(v, "value"),
        skill_flag: v["skillFlag"].as_str().map(str::to_string),
    }
}

fn stat_map(v: Option<&Value>, names: &mut Names) -> HashMap<String, StatMapEntry> {
    v.map(obj)
        .into_iter()
        .flatten()
        .filter(|(k, _)| !k.starts_with('_'))
        .map(|(k, v)| (k.clone(), stat_map_entry(v, names)))
        .collect()
}

/// Level fields that change damage or speed and that the engine doesn't model yet.
const UNMODELLED_LEVEL_FIELDS: &[&str] = &["attackTime", "damageEffectiveness", "castTimeOverride"];

fn skill_level(v: &Value) -> SkillLevel {
    SkillLevel {
        base_multiplier: get_num(v, "baseMultiplier"),
        crit_chance: get_num(v, "critChance"),
        damage_multiplier: get_num(v, "damageMultiplier"),
        attack_speed_multiplier: get_num(v, "attackSpeedMultiplier"),
        additional_attack_time: get_num(v, "additionalAttackTime"),
        level_requirement: get_num(v, "levelRequirement").unwrap_or(0.0),
        unsupported: UNMODELLED_LEVEL_FIELDS
            .iter()
            .filter(|k| v.get(**k).is_some())
            .map(|k| k.to_string())
            .collect(),
    }
}

fn skill(id: &str, v: &Value, names: &mut Names) -> Skill {
    let stat_sets = arr(v.get("statSets"))
        .iter()
        .map(|s| StatSet {
            label: s["label"].as_str().unwrap_or("").to_string(),
            base_effectiveness: get_num(s, "baseEffectiveness").unwrap_or(1.0),
            incremental_effectiveness: get_num(s, "incrementalEffectiveness").unwrap_or(0.0),
            damage_incremental_effectiveness: get_num(s, "damageIncrementalEffectiveness")
                .unwrap_or(0.0),
            base_flags: obj(&s["baseFlags"])
                .iter()
                .filter(|(_, v)| v.as_bool() == Some(true))
                .map(|(k, _)| k.clone())
                .collect(),
            constant_stats: arr(s.get("constantStats"))
                .iter()
                .filter_map(|p| Some((p[0].as_str()?.to_string(), num(&p[1]).unwrap_or(0.0))))
                .collect(),
            stats: arr(s.get("stats"))
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            levels: level_list(s.get("levels"))
                .into_iter()
                .map(|l| {
                    let o = obj(l);
                    let count = o
                        .keys()
                        .filter_map(|k| k.parse::<usize>().ok())
                        .max()
                        .unwrap_or(0);
                    StatSetLevel {
                        values: (1..=count)
                            .map(|i| o.get(&i.to_string()).and_then(num))
                            .collect(),
                        interpolation: arr(l.get("statInterpolation"))
                            .iter()
                            .map(|x| num(x).unwrap_or(1.0) as u8)
                            .collect(),
                        actor_level: get_num(l, "actorLevel").unwrap_or(1.0),
                        extra: skill_level(l),
                    }
                })
                .collect(),
            stat_map: stat_map(s.get("statMap"), names),
            base_mods: mod_list(s.get("baseMods"), names),
        })
        .collect();
    Skill {
        id: id.to_string(),
        name: v["name"].as_str().unwrap_or("").to_string(),
        cast_time: get_num(v, "castTime").unwrap_or(1.0),
        skill_types: obj(&v["skillTypes"])
            .iter()
            .filter(|(_, v)| v.as_bool() == Some(true))
            .filter_map(|(k, _)| k.parse().ok())
            .collect(),
        weapon_types: obj(&v["weaponTypes"]).keys().cloned().collect(),
        levels: level_list(v.get("levels"))
            .into_iter()
            .map(skill_level)
            .collect(),
        stat_sets,
        stat_map: stat_map(v.get("statMap"), names),
        base_mods: mod_list(v.get("baseMods"), names),
        support: v["support"].as_bool().unwrap_or(false),
    }
}
