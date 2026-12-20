//! The calculation pipeline: character base stats, passive/item/skill modifiers, attributes, defences,
//! then the main skill's hit damage, speed, accuracy, crit and DPS against the configured enemy.
//!
//! The steps and their rounding follow Path of Building PoE2 (CalcSetup, CalcPerform, CalcDefence,
//! CalcOffence) for the subset of mechanics listed in `docs/calc-feasibility.md`. Anything outside that
//! subset is reported in [`Output::unsupported`] rather than silently ignored.

use std::collections::BTreeMap;

use crate::data::{Class, DAMAGE_TYPES, GameData};
use crate::item::{Item, WeaponData, parse_item};
use crate::modifier::{Cfg, Kind, Mod, ModDb, Name, Query, Tag, round, round_to};
use crate::skill::{ActiveSkill, build_skill, parse_gem_line};

/// Names the pipeline adds modifiers under; they must exist even if no data file mentions them.
const ENGINE_NAMES: &[&str] = &[
    "Str",
    "Dex",
    "Int",
    "Life",
    "Mana",
    "Spirit",
    "Evasion",
    "Armour",
    "EnergyShield",
    "Accuracy",
    "CritMultiplier",
    "CritChanceCap",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "FireResistMax",
    "ColdResistMax",
    "LightningResistMax",
    "ChaosResistMax",
    "Damage",
    "SkillData",
];

pub(crate) fn intern_engine_names(names: &mut crate::data::Names) {
    for n in ENGINE_NAMES {
        names.intern(n);
    }
}

/// What to calculate: a character as the planner knows it.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct Character {
    pub class: String,
    pub level: u32,
    /// Every allocated passive node (the full path, including the class start).
    pub nodes: Vec<u32>,
    /// Equipped items in PoB's text format. The first weapon is the main hand.
    #[serde(default)]
    pub items: Vec<String>,
    /// The main skill as "Gem Name level/quality".
    pub skill: String,
}

/// The enemy and other assumptions. `Default` matches PoB's defaults: a Pinnacle boss (level 82,
/// 50% elemental resistances), resistance penalty -60%.
#[derive(Debug, Clone)]
pub struct Config {
    pub enemy_level: usize,
    pub enemy_resist: [f64; 4],
    pub enemy_evasion: Option<f64>,
    pub enemy_armour: Option<f64>,
    pub resistance_penalty: f64,
    /// Conditions the enemy is under. PoB's default "Pinnacle boss" sets RareOrUnique and PinnacleBoss.
    pub enemy_conditions: Vec<String>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            enemy_level: 82,
            enemy_resist: [50.0, 50.0, 50.0, 0.0],
            enemy_evasion: None,
            enemy_armour: None,
            resistance_penalty: -60.0,
            enemy_conditions: vec!["RareOrUnique".into(), "PinnacleBoss".into()],
        }
    }
}

/// A character with its text parsed and its skill built: the part that doesn't change while the tree
/// is edited, so recomputes (e.g. "node power" over many candidate nodes) only redo the numbers.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub class: Class,
    pub level: u32,
    pub nodes: Vec<u32>,
    pub items: Vec<Item>,
    pub skill: ActiveSkill,
    pub unsupported: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Output {
    pub values: BTreeMap<&'static str, f64>,
    /// Modifiers, item lines and mechanics the engine left out. Empty means every input was modelled.
    pub unsupported: Vec<String>,
    /// Modifier names (with kind) present on the character that no calculation read: effects the engine
    /// doesn't model yet. Some are harmless for the outputs here (e.g. projectile count), but a planner
    /// must show them as "not calculated" rather than as zero.
    pub unread: Vec<String>,
}

impl Output {
    pub fn get(&self, k: &str) -> f64 {
        self.values.get(k).copied().unwrap_or(0.0)
    }
}

pub fn prepare(data: &GameData, ch: &Character) -> Result<Prepared, String> {
    let class = data
        .classes
        .get(&ch.class)
        .ok_or_else(|| format!("unknown class {}", ch.class))?
        .clone();
    let items = ch
        .items
        .iter()
        .map(|t| parse_item(data, t))
        .collect::<Result<Vec<_>, _>>()?;
    let weapon = items.iter().find_map(|i| i.weapon.as_ref());
    let gems = ch
        .skill
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(parse_gem_line)
        .collect::<Result<Vec<_>, _>>()?;
    let skill = build_skill(data, &gems, weapon)?;
    let mut unsupported: Vec<String> = items
        .iter()
        .flat_map(|i| i.unsupported.iter().cloned())
        .collect();
    unsupported.extend(skill.unsupported.iter().cloned());
    for id in &ch.nodes {
        if let Some(node) = data.nodes.get(id) {
            for m in &node.mods {
                if let Some(why) = m.unsupported() {
                    unsupported.push(format!(
                        "node {id} {}: {} ({why})",
                        node.name,
                        data.names.str(m.name)
                    ));
                }
            }
        }
    }
    Ok(Prepared {
        class,
        level: ch.level,
        nodes: ch.nodes.clone(),
        items,
        skill,
        unsupported,
    })
}

/// Resolve names, dropping ones no data mentions (they can't have modifiers).
fn names(data: &GameData, list: &[&str]) -> Vec<Name> {
    list.iter().filter_map(|s| data.names.get(s)).collect()
}

const ELEMENTAL: [bool; 5] = [false, true, true, true, false];
const TYPE_FLAG: [u32; 5] = [0x01, 0x02, 0x04, 0x08, 0x10];

/// PoB's damageStatsForTypes: "Damage", then each type (and "Elemental") the flags include.
fn damage_stat_names(data: &GameData, type_flags: u32) -> Vec<Name> {
    let mut list = vec!["Damage"];
    for (name, flag) in [
        ("PhysicalDamage", 0x01),
        ("LightningDamage", 0x02),
        ("ColdDamage", 0x04),
        ("FireDamage", 0x08),
        ("ElementalDamage", 0x0E),
        ("ChaosDamage", 0x10),
    ] {
        if type_flags & flag != 0 {
            list.push(name);
        }
    }
    names(data, &list)
}

pub fn calculate(data: &GameData, p: &Prepared, config: &Config) -> Output {
    calculate_with(data, p, config, &[])
}

/// Calculate with extra passive nodes allocated on top of the prepared ones (for node power).
pub fn calculate_with(
    data: &GameData,
    p: &Prepared,
    config: &Config,
    extra_nodes: &[u32],
) -> Output {
    let c = &data.constants;
    let n = |s: &str| data.n(s);
    let mut out = Output {
        unsupported: p.unsupported.clone(),
        ..Default::default()
    };
    let mut db = ModDb::new();
    db.multipliers.insert("Level".into(), p.level as f64);
    db.enemy_conditions = config
        .enemy_conditions
        .iter()
        .map(|c| c.as_str().into())
        .collect();

    // Character base (CalcSetup.initModDB and the base stat block).
    let level_tag = |base: f64| {
        vec![Tag::Multiplier {
            var: "Level".into(),
            div: 1.0,
            base,
            limit: None,
        }]
    };
    db.add(Mod::new(n("Str"), Kind::Base, p.class.base_str));
    db.add(Mod::new(n("Dex"), Kind::Base, p.class.base_dex));
    db.add(Mod::new(n("Int"), Kind::Base, p.class.base_int));
    db.add(Mod::new(n("Life"), Kind::Base, c.life_per_level).with_tags(level_tag(16.0)));
    db.add(Mod::new(n("Mana"), Kind::Base, c.mana_per_level).with_tags(level_tag(30.0)));
    db.add(Mod::new(n("Evasion"), Kind::Base, c.base_evasion));
    db.add(
        Mod::new(n("Accuracy"), Kind::Base, c.accuracy_per_level)
            .with_tags(level_tag(-c.accuracy_per_level)),
    );
    db.add(Mod::new(n("CritMultiplier"), Kind::Base, c.base_crit_bonus));
    db.add(Mod::new(n("CritChanceCap"), Kind::Base, 100.0));
    for r in ["Fire", "Cold", "Lightning"] {
        db.add(Mod::new(
            n(&format!("{r}Resist")),
            Kind::Base,
            config.resistance_penalty,
        ));
    }
    db.add(Mod::new(n("ChaosResist"), Kind::Base, 0.0));
    for r in ["Fire", "Cold", "Lightning", "Chaos"] {
        db.add(Mod::new(
            n(&format!("{r}ResistMax")),
            Kind::Base,
            c.base_max_resist,
        ));
    }

    // Passives.
    for id in p.nodes.iter().chain(extra_nodes) {
        let Some(node) = data.nodes.get(id) else {
            continue;
        };
        let mods = if node.mods.is_empty() {
            node.attribute_options
                .first()
                .map(Vec::as_slice)
                .unwrap_or(&[])
        } else {
            &node.mods
        };
        for m in mods {
            match m.unsupported() {
                None => db.add(m.clone()),
                // Prepared nodes were already reported by `prepare`.
                Some(why) if extra_nodes.contains(id) => out.unsupported.push(format!(
                    "node {id} {}: {} ({why})",
                    node.name,
                    data.names.str(m.name)
                )),
                Some(_) => {}
            }
        }
    }

    // Items.
    let mut weapon: Option<&WeaponData> = None;
    for item in &p.items {
        for m in &item.global_mods {
            db.add(m.clone());
        }
        if let Some(a) = &item.armour {
            for (name, v) in [
                ("Armour", a.armour),
                ("Evasion", a.evasion),
                ("EnergyShield", a.energy_shield),
            ] {
                if v != 0.0 {
                    db.add(Mod::new(n(name), Kind::Base, v));
                }
            }
        }
        if weapon.is_none() {
            weapon = item.weapon.as_ref();
        }
    }

    // Combat conditions PoB assumes from the main skill being used (CalcPerform, combat mode).
    let sf = &p.skill.flags;
    if !["trap", "mine", "totem"].iter().any(|f| sf.contains(*f)) {
        if sf.contains("attack") {
            db.conditions.insert("AttackedRecently".into());
        } else if sf.contains("spell") {
            db.conditions.insert("CastSpellRecently".into());
        }
        if sf.contains("hit") {
            db.conditions.insert("HitRecently".into());
            if sf.contains("spell") {
                db.conditions.insert("HitSpellRecently".into());
            }
        }
    }

    // Attributes and their bonuses (CalcPerform).
    for stat in ["Str", "Dex", "Int"] {
        let v = {
            let dbs = [&db];
            let q = Query::new(&dbs, &data.names);
            round(q.val(None, n(stat))).max(0.0)
        };
        db.stats.insert(stat.into(), v);
        out.values.insert(stat_key(stat), v);
    }
    let (str_, dex, int) = (db.stats["Str"], db.stats["Dex"], db.stats["Int"]);
    db.stats
        .insert("LowestAttribute".into(), str_.min(dex).min(int));
    db.add(Mod::new(n("Life"), Kind::Base, str_ * 2.0));
    db.add(Mod::new(
        n("Accuracy"),
        Kind::Base,
        dex * c.accuracy_per_dex,
    ));
    db.add(Mod::new(n("Mana"), Kind::Base, int * 2.0));

    // Defences (CalcDefence).
    let defence = {
        let dbs = [&db];
        let q = Query::new(&dbs, &data.names);
        let mut d: Vec<(&'static str, f64)> = Vec::new();
        for stat in ["Life", "Mana", "Spirit"] {
            d.push((stat_key(stat), round(q.val(None, n(stat))).max(0.0)));
        }
        // Defences also take the combined names (CalcDefence's resourceList). PoB applies increases per
        // item slot; with only global increases that is the same sum.
        for (stat, base_names, mod_names) in [
            (
                "Armour",
                &["Armour", "ArmourAndEvasion"][..],
                &["Armour", "ArmourAndEvasion", "Defences"][..],
            ),
            (
                "Evasion",
                &["Evasion", "ArmourAndEvasion"],
                &["Evasion", "ArmourAndEvasion", "Defences"],
            ),
            (
                "EnergyShield",
                &["EnergyShield"],
                &["EnergyShield", "Defences"],
            ),
        ] {
            let base = q.sum(Kind::Base, None, &names(data, base_names));
            let v = base * q.modifier(None, &names(data, mod_names));
            d.push((stat_key(stat), round(v).max(0.0)));
        }
        for r in ["Fire", "Cold", "Lightning", "Chaos"] {
            let total = if r == "Chaos" {
                q.sum(Kind::Base, None, &names(data, &["ChaosResist"]))
            } else {
                q.sum(
                    Kind::Base,
                    None,
                    &names(data, &[&format!("{r}Resist"), "ElementalResist"]),
                )
            };
            let max = q.sum(
                Kind::Base,
                None,
                &names(data, &[&format!("{r}ResistMax"), "ElementalResistMax"]),
            );
            d.push((stat_key(&format!("{r}Resist")), total.min(max)));
        }
        d
    };
    for (k, v) in defence {
        db.stats.insert(k.into(), v);
        out.values.insert(k, v);
    }

    offence(data, p, config, &db, weapon, &mut out);
    out
}

/// Static output keys.
fn stat_key(s: &str) -> &'static str {
    const KEYS: &[&str] = &[
        "Str",
        "Dex",
        "Int",
        "Life",
        "Mana",
        "EnergyShield",
        "Evasion",
        "Armour",
        "Spirit",
        "FireResist",
        "ColdResist",
        "LightningResist",
        "ChaosResist",
    ];
    KEYS.iter()
        .find(|k| **k == s)
        .copied()
        .expect("unknown output key")
}

/// conversion[from][to] fractions and the unconverted share per type (PoB CalcOffence).
fn conversion_table(data: &GameData, q: &Query, cfg: &Cfg) -> ([[f64; 5]; 5], [f64; 5]) {
    let process = |from: usize, skill: bool| -> ([f64; 5], f64) {
        let f = DAMAGE_TYPES[from];
        let mut conv = [0.0; 5];
        let mut total = 0.0;
        for (to, t) in DAMAGE_TYPES.iter().enumerate() {
            let list: Vec<String> = if skill {
                vec![
                    format!("SkillDamageConvertTo{t}"),
                    format!("Skill{f}DamageConvertTo{t}"),
                ]
            } else {
                let mut l = vec![
                    format!("DamageConvertTo{t}"),
                    format!("{f}DamageConvertTo{t}"),
                ];
                if ELEMENTAL[from] {
                    l.push(format!("ElementalDamageConvertTo{t}"));
                }
                if f != "Chaos" {
                    l.push(format!("NonChaosDamageConvertTo{t}"));
                }
                l
            };
            let refs: Vec<&str> = list.iter().map(String::as_str).collect();
            let v = q.sum(Kind::Base, Some(cfg), &names(data, &refs)).max(0.0);
            conv[to] = v / 100.0;
            total += v;
        }
        if total > 100.0 {
            let factor = 100.0 / total;
            for v in &mut conv {
                *v *= factor;
            }
            total = 100.0;
        }
        (conv, total)
    };
    let mut table = [[0.0; 5]; 5];
    let mut mult = [1.0; 5];
    for from in 0..5 {
        let (conv, total) = process(from, true);
        table[from] = conv;
        mult[from] = 1.0 - (total / 100.0).min(1.0);
    }
    for from in 0..5 {
        // Global conversion of the unconverted part, and of what the skill converted into.
        let mut new_row = table[from];
        let mut new_mult = mult[from];
        if mult[from] > 0.0 {
            let (g, gt) = process(from, false);
            if gt > 0.0 {
                new_mult = mult[from] * (1.0 - gt / 100.0);
                for to in 0..5 {
                    new_row[to] += mult[from] * g[to];
                }
            }
        }
        for to in 0..5 {
            let amount = table[from][to];
            if amount > 0.0 {
                let (g, gt) = process(to, false);
                if gt > 0.0 {
                    new_row[to] -= amount - amount * (1.0 - gt / 100.0);
                    for t2 in 0..5 {
                        new_row[t2] += amount * g[t2];
                    }
                }
            }
        }
        let _ = new_mult;
        // The game stores each final destination as a whole percent.
        let mut converted = 0.0;
        for v in &mut new_row {
            let pct = round(*v * 100.0);
            *v = pct / 100.0;
            converted += pct;
        }
        table[from] = new_row;
        mult[from] = 1.0 - (converted / 100.0).min(1.0);
    }
    (table, mult)
}

fn gain_table(data: &GameData, q: &Query, cfg: &Cfg) -> [[f64; 5]; 5] {
    let mut table = [[0.0; 5]; 5];
    for (from, f) in DAMAGE_TYPES.iter().enumerate() {
        for (to, t) in DAMAGE_TYPES.iter().enumerate() {
            let mut global = vec![
                format!("DamageAs{t}"),
                format!("DamageGainAs{t}"),
                format!("{f}DamageAs{t}"),
                format!("{f}DamageGainAs{t}"),
            ];
            let mut skill = vec![
                format!("SkillDamageGainAs{t}"),
                format!("Skill{f}DamageGainAs{t}"),
            ];
            if ELEMENTAL[from] {
                global.push(format!("ElementalDamageAs{t}"));
                global.push(format!("ElementalDamageGainAs{t}"));
                skill.push(format!("SkillElementalDamageGainAs{t}"));
            }
            if *f != "Chaos" {
                global.push(format!("NonChaosDamageAs{t}"));
                global.push(format!("NonChaosDamageGainAs{t}"));
                skill.push(format!("SkillNonChaosDamageGainAs{t}"));
            }
            let sum = |l: &Vec<String>| {
                let refs: Vec<&str> = l.iter().map(String::as_str).collect();
                q.sum(Kind::Base, Some(cfg), &names(data, &refs)).max(0.0)
            };
            table[from][to] = (sum(&global) + sum(&skill)) / 100.0;
        }
    }
    table
}

fn offence(
    data: &GameData,
    p: &Prepared,
    config: &Config,
    db: &ModDb,
    weapon: Option<&WeaponData>,
    out: &mut Output,
) {
    let c = &data.constants;
    let skill = &p.skill;
    let mut skill_db = ModDb::new();
    for m in &skill.mods {
        skill_db.add(m.clone());
    }
    let dbs = [db, &skill_db];
    let q = Query::new(&dbs, &data.names);
    let nm = |l: &[&str]| names(data, l);
    let attack = skill.is_attack();
    let mut cfg = skill.cfg.clone();
    if attack {
        cfg.skill_cond.push("MainHandAttack");
    }
    let cfg = &cfg;

    // Flags and mechanics outside the supported subset: say so instead of guessing.
    for (name, what) in [
        ("LuckyHits", "lucky hits"),
        ("CritLucky", "lucky critical hits"),
        ("BifurcateCrit", "bifurcating critical hits"),
    ] {
        if q.flag(Some(cfg), &nm(&[name])) {
            out.unsupported.push(what.to_string());
        }
    }
    for (name, what) in [
        ("DoubleDamageChance", "chance to deal double damage"),
        ("TripleDamageChance", "chance to deal triple damage"),
        ("QuantityMultiplier", "quantity multiplier"),
    ] {
        if q.sum(Kind::Base, Some(cfg), &nm(&[name])) != 0.0 {
            out.unsupported.push(what.to_string());
        }
    }

    let (conv, conv_mult) = conversion_table(data, &q, cfg);
    let gain = gain_table(data, &q, cfg);

    // Damage source: the weapon for attacks, the skill's own base damage for spells.
    let (src_min, src_max, src_crit, attack_rate) = if attack {
        let Some(w) = weapon else {
            out.unsupported.push("attack without weapon".into());
            return;
        };
        (w.min, w.max, w.crit_chance, w.attack_rate)
    } else {
        let mut mn = [0.0; 5];
        let mut mx = [0.0; 5];
        for (i, t) in DAMAGE_TYPES.iter().enumerate() {
            mn[i] = skill.data(&format!("{t}Min")).unwrap_or(0.0);
            mx[i] = skill.data(&format!("{t}Max")).unwrap_or(0.0);
        }
        (mn, mx, 0.0, 0.0)
    };
    let base_crit = skill.data("CritChance").unwrap_or(src_crit);

    // Accuracy and chance to hit.
    let hit_chance = if attack {
        let acc_base = q.sum(Kind::Base, Some(cfg), &nm(&["Accuracy"]));
        let acc_inc = q.sum(Kind::Inc, Some(cfg), &nm(&["Accuracy"]));
        let acc_more = q.more(Some(cfg), &nm(&["Accuracy"]));
        let accuracy = (acc_base * (1.0 + acc_inc / 100.0) * acc_more)
            .floor()
            .max(0.0);
        out.values.insert("Accuracy", accuracy);
        let vs_names = nm(&["Accuracy", "AccuracyVsEnemy"]);
        let vs_base = q.sum(Kind::Base, Some(cfg), &vs_names);
        let vs_inc = q.sum(Kind::Inc, Some(cfg), &vs_names);
        let vs_more = q.more(Some(cfg), &vs_names);
        let mut vs = (vs_base * (1.0 + vs_inc / 100.0) * vs_more)
            .floor()
            .max(0.0);
        // Distance penalty: zero at PoB's default (no configured enemy distance).
        let distance = q.multiplier("enemyDistance", None) / 10.0;
        let capped = (distance * 10.0).clamp(20.0, 90.0);
        let mod_value = (90.0 * q.modifier(Some(cfg), &nm(&["AccuracyPenalty"]))).floor();
        let penalty = 1.0 - (capped - 20.0) / 70.0 * mod_value / 100.0;
        if !q.flag(Some(cfg), &nm(&["NoAccuracyDistancePenalty"])) {
            vs = (vs * penalty).floor();
        }
        let enemy_evasion = round(config.enemy_evasion.unwrap_or_else(|| {
            round(
                table_at(&c.monster_evasion, config.enemy_level) * c.pinnacle_evasion_mean / 100.0,
            )
        }))
        .max(0.0);
        if q.flag(Some(cfg), &nm(&["CannotBeEvaded"])) {
            100.0
        } else {
            let raw = vs * 1.25 / (vs + enemy_evasion * 0.3) * 100.0;
            round(raw).clamp(5.0, 100.0) * q.modifier(Some(cfg), &nm(&["HitChance"]))
        }
    } else {
        100.0
    };
    out.values.insert("HitChance", hit_chance);

    // Speed.
    let speed_names = nm(&["Speed"]);
    let base_time = if attack {
        let mult = skill.data("attackSpeedMultiplier").unwrap_or(0.0)
            + skill.data("attackSpeedFinal").unwrap_or(0.0);
        let rate = attack_rate * (1.0 + mult / 100.0);
        // Some skills add a flat amount to the weapon's attack time; the skill's speed multiplier applies to it.
        let additional = skill.data("additionalAttackTime").unwrap_or(0.0) / (1.0 + mult / 100.0);
        (1.0 / rate + additional + q.sum(Kind::Base, Some(cfg), &speed_names))
            * q.modifier(Some(cfg), &nm(&["SkillAttackTime"]))
    } else {
        skill.data("castTimeOverride").unwrap_or(skill.cast_time)
            + q.sum(Kind::Base, Some(cfg), &speed_names)
    };
    let inc = q.sum(Kind::Inc, Some(cfg), &speed_names);
    let more = q.more(Some(cfg), &speed_names);
    let mut speed = 1.0
        / (base_time / round_to((1.0 + inc / 100.0) * more, 2)
            + q.sum(
                Kind::Base,
                Some(cfg),
                &nm(&["TotalAttackTime", "TotalCastTime"]),
            ));
    if !attack {
        // Self-cast: action speed (no slows modelled, so this is the "increased action speed" sum).
        speed *= 1.0 + q.sum(Kind::Inc, None, &nm(&["ActionSpeed"])) / 100.0;
    }
    out.values.insert("Speed", speed);

    // Critical hits.
    let crit_names = nm(&["CritChance"]);
    let crit_override = q.override_value(Some(cfg), &crit_names);
    let pre_crit = match crit_override {
        Some(v) => v,
        None => {
            let base = q.sum(Kind::Base, Some(cfg), &crit_names);
            let inc = q.sum(Kind::Inc, Some(cfg), &crit_names);
            let more = q.more(Some(cfg), &crit_names);
            let cap = q.sum(Kind::Base, Some(cfg), &nm(&["CritChanceCap"]));
            round_to((base_crit + base) * (1.0 + inc / 100.0) * more, 2)
                .min(cap)
                .max(0.0)
        }
    };
    let never_crit = q.flag(Some(cfg), &nm(&["NeverCrit"]));
    let crit_chance = if never_crit {
        0.0
    } else {
        pre_crit * hit_chance / 100.0
    };
    out.values.insert("CritChance", crit_chance);
    let cm_names = nm(&["CritMultiplier"]);
    let crit_multi = if never_crit {
        0.0
    } else if q.flag(Some(cfg), &nm(&["NoCritMultiplier"])) {
        1.0
    } else {
        let extra = q.sum(Kind::Base, Some(cfg), &cm_names) / 100.0
            * (1.0 + q.sum(Kind::Inc, Some(cfg), &cm_names) / 100.0)
            * q.more(Some(cfg), &cm_names);
        1.0 + q
            .override_value(Some(cfg), &cm_names)
            .map(|v| v / 100.0)
            .unwrap_or(extra)
    };
    out.values.insert("CritMultiplier", crit_multi);

    // Base damage per type, then conversion and gains.
    let base_multiplier = skill
        .level
        .base_multiplier
        .or(skill.data("baseMultiplier"))
        .unwrap_or(1.0);
    let mut base_min = [0.0; 5];
    let mut base_max = [0.0; 5];
    for (i, t) in DAMAGE_TYPES.iter().enumerate() {
        let added_min = q.sum(Kind::Base, Some(cfg), &nm(&[&format!("{t}Min")]));
        let added_max = q.sum(Kind::Base, Some(cfg), &nm(&[&format!("{t}Max")]));
        let added_mult = q.modifier(Some(cfg), &nm(&[&format!("Added{t}Damage"), "AddedDamage"]));
        base_min[i] = (src_min[i] + added_min * added_mult) * base_multiplier;
        base_max[i] = (src_max[i] + added_max * added_mult) * base_multiplier;
    }
    let converted =
        |base: &[f64; 5], to: usize| (0..5).map(|from| base[from] * conv[from][to]).sum::<f64>();
    let mut summed_min = [0.0; 5];
    let mut summed_max = [0.0; 5];
    for to in 0..5 {
        let mut gained_min = 0.0;
        let mut gained_max = 0.0;
        for from in 0..5 {
            let g = gain[from][to];
            if g > 0.0 {
                gained_min += (base_min[from] * conv_mult[from] + converted(&base_min, from)) * g;
                gained_max += (base_max[from] * conv_mult[from] + converted(&base_max, from)) * g;
            }
        }
        summed_min[to] = base_min[to] * conv_mult[to] + converted(&base_min, to) + gained_min;
        summed_max[to] = base_max[to] * conv_mult[to] + converted(&base_max, to) + gained_max;
    }

    // Hit damage per type, for the critical pass and the normal pass, after enemy mitigation.
    let enemy_armour = config.enemy_armour.unwrap_or_else(|| {
        round(table_at(&c.monster_armour, config.enemy_level) * c.pinnacle_armour_mean / 100.0)
    });
    let crit_cfg = cfg.with_cond("CriticalStrike");
    let mut hit_avg_total = 0.0;
    let mut crit_avg_total = 0.0;
    let can_deal_any = !q.flag(Some(cfg), &nm(&["DealNoDamage"]));
    for (pass, pcfg) in [(1, &crit_cfg), (2, cfg)] {
        for (i, t) in DAMAGE_TYPES.iter().enumerate() {
            let can_deal = can_deal_any && !q.flag(Some(cfg), &nm(&[&format!("DealNo{t}")]));
            if !skill.flags.contains("hit")
                || !can_deal
                || (summed_min[i] == 0.0 && summed_max[i] == 0.0)
            {
                if pass == 2 {
                    out.values.insert(type_key(i, "Min"), 0.0);
                    out.values.insert(type_key(i, "Max"), 0.0);
                }
                continue;
            }
            let dnames = damage_stat_names(data, TYPE_FLAG[i]);
            let inc = 1.0 + q.sum(Kind::Inc, Some(pcfg), &dnames) / 100.0;
            let more = q.more(Some(pcfg), &dnames);
            let more_min = q.more(Some(pcfg), &nm(&[&format!("Min{t}Damage")]));
            let more_max = q.more(Some(pcfg), &nm(&[&format!("Max{t}Damage")]));
            let mut min = round(summed_min[i] * inc * more * more_min);
            let mut max = round(summed_max[i] * inc * more * more_max);
            if pass == 1 {
                min *= crit_multi;
                max *= crit_multi;
            }
            let avg = (min + max) / 2.0;
            // Enemy mitigation.
            let taken_names = nm(&["DamageTaken", &format!("{t}DamageTaken")]);
            let _ = taken_names; // enemy modifiers come from config only, none set by default
            let resist = if i == 0 {
                let reduction = if enemy_armour == 0.0 && avg == 0.0 {
                    0.0
                } else {
                    enemy_armour / (enemy_armour + avg * c.armour_ratio) * 100.0
                };
                let extra = q.sum(
                    Kind::Base,
                    Some(cfg),
                    &nm(&["EnemyPhysicalDamageReduction"]),
                );
                (extra + reduction).clamp(-c.neg_armour_bonus_cap, c.enemy_phys_reduction_cap)
            } else {
                let res_index = match *t {
                    "Fire" => 0,
                    "Cold" => 1,
                    "Lightning" => 2,
                    _ => 3,
                };
                let raw = config.enemy_resist[res_index];
                let max_res = raw.clamp(c.enemy_max_resist, c.max_resist_cap);
                let resist = raw.min(max_res).max(c.resist_floor);
                let (pen, min_pen) = if ELEMENTAL[i] {
                    (
                        q.sum(
                            Kind::Base,
                            Some(cfg),
                            &nm(&[&format!("{t}Penetration"), "ElementalPenetration"]),
                        ),
                        q.sum(
                            Kind::Base,
                            Some(cfg),
                            &nm(&[
                                &format!("{t}PenetrationMinimum"),
                                "ElementalPenetrationMinimum",
                            ]),
                        ),
                    )
                } else {
                    (
                        q.sum(Kind::Base, Some(cfg), &nm(&["ChaosPenetration"])),
                        0.0,
                    )
                };
                if resist > min_pen {
                    (resist - pen).max(min_pen)
                } else {
                    resist
                }
            };
            let eff = 1.0 - resist / 100.0;
            if pass == 1 {
                crit_avg_total += avg * eff;
            } else {
                hit_avg_total += avg * eff;
                out.values.insert(type_key(i, "Min"), min * eff);
                out.values.insert(type_key(i, "Max"), max * eff);
            }
        }
    }

    let average_hit =
        hit_avg_total * (1.0 - crit_chance / 100.0) + crit_avg_total * crit_chance / 100.0;
    let average_damage = average_hit * hit_chance / 100.0;
    let dps_mult = q.modifier(Some(cfg), &nm(&["DPS"]));
    let total_dps = average_damage * speed * dps_mult;
    out.values.insert("AverageHit", average_hit);
    out.values.insert("AverageDamage", average_damage);
    out.values.insert("TotalDPS", total_dps);
    // No damage over time or ailments are modelled, so the combined figure is the hit DPS.
    out.values.insert("CombinedDPS", total_dps);

    let mut unread: Vec<String> = dbs
        .iter()
        .flat_map(|d| d.unread())
        .filter(|m| m.unsupported().is_none())
        .map(|m| format!("{} {:?}", data.names.str(m.name), m.kind))
        .collect();
    unread.sort();
    unread.dedup();
    out.unread = unread;
}

fn type_key(i: usize, suffix: &str) -> &'static str {
    const MIN: [&str; 5] = [
        "PhysicalMin",
        "LightningMin",
        "ColdMin",
        "FireMin",
        "ChaosMin",
    ];
    const MAX: [&str; 5] = [
        "PhysicalMax",
        "LightningMax",
        "ColdMax",
        "FireMax",
        "ChaosMax",
    ];
    if suffix == "Min" { MIN[i] } else { MAX[i] }
}

/// PoB's 1-based level tables.
fn table_at(t: &[f64], level: usize) -> f64 {
    t.get(level.saturating_sub(1)).copied().unwrap_or(0.0)
}
