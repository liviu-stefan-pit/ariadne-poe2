//! Active skills: gem level -> stats -> modifiers and skill data, through PoB's stat maps (data, not code),
//! and the skill's flags and keywords that decide which modifiers apply.

use std::collections::{HashMap, HashSet};

use crate::data::{GameData, Skill, SkillLevel, StatSet};
use crate::item::WeaponData;
use crate::modifier::{Cfg, Kind, Mod, round};

#[derive(Debug, Clone)]
pub struct GemSpec {
    pub name: String,
    pub level: usize,
    pub quality: f64,
}

/// "Lightning Arrow 20/0  1" (PoB's socket-group paste format: name, level/quality, count).
pub fn parse_gem_line(line: &str) -> Result<GemSpec, String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let pos = words
        .iter()
        .position(|w| w.contains('/') && w.split('/').all(|p| p.parse::<f64>().is_ok()))
        .ok_or_else(|| format!("no level/quality in {line:?}"))?;
    let mut lq = words[pos].split('/');
    let level = lq.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let quality = lq.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    Ok(GemSpec {
        name: words[..pos].join(" "),
        level,
        quality,
    })
}

/// A skill ready for the offence pass: its modifiers, data and flags.
#[derive(Debug, Clone)]
pub struct ActiveSkill {
    pub id: String,
    pub name: String,
    pub flags: HashSet<String>,
    pub cfg: Cfg,
    pub mods: Vec<Mod>,
    pub data: HashMap<String, f64>,
    pub level: SkillLevel,
    pub cast_time: f64,
    pub unsupported: Vec<String>,
}

impl ActiveSkill {
    pub fn is_attack(&self) -> bool {
        self.flags.contains("attack")
    }
    pub fn data(&self, k: &str) -> Option<f64> {
        self.data.get(k).copied()
    }
}

/// PoB's `calcLib.buildSkillInstanceStats` for one stat set.
fn instance_stats(
    data: &GameData,
    skill: &Skill,
    set: &StatSet,
    gem: &GemSpec,
    unsupported: &mut Vec<String>,
) -> Vec<(String, f64)> {
    let mut stats: Vec<(String, f64)> = Vec::new();
    let add = |stats: &mut Vec<(String, f64)>, k: &str, v: f64| match stats
        .iter_mut()
        .find(|(s, _)| s == k)
    {
        Some(e) => e.1 += v,
        None => stats.push((k.to_string(), v)),
    };
    let _ = skill;
    let level = set.levels.get(gem.level - 1).or_else(|| set.levels.first());
    if let Some(level) = level {
        for (i, stat) in set.stats.iter().enumerate() {
            let raw = level.values.get(i).copied().flatten();
            let value = match (raw, level.interpolation.get(i).copied().unwrap_or(1)) {
                (None, _) => 1.0,
                (Some(v), 1) => v,
                (Some(v), 3) => {
                    let eff = data.constants.skill_damage_base_effectiveness
                        * set.base_effectiveness
                        * (1.0 + set.incremental_effectiveness * (level.actor_level - 1.0))
                        * (1.0 + set.damage_incremental_effectiveness)
                            .powf(level.actor_level - 1.0);
                    round(eff * v)
                }
                (Some(v), other) => {
                    unsupported.push(format!("stat {stat}: interpolation {other}"));
                    v
                }
            };
            add(&mut stats, stat, value);
        }
    }
    for (stat, v) in &set.constant_stats {
        add(&mut stats, stat, *v);
    }
    stats
}

/// Turn one stat set's stats into skill modifiers, skill data and flags (PoB `mergeStatSet`).
#[allow(clippy::too_many_arguments)]
fn merge_stat_set(
    data: &GameData,
    skill: &Skill,
    set: &StatSet,
    gem: &GemSpec,
    flags: &mut HashSet<String>,
    mods: &mut Vec<Mod>,
    sdata: &mut HashMap<String, f64>,
    unsupported: &mut Vec<String>,
) {
    let skill_data = data.names.get("SkillData");
    for (stat, value) in instance_stats(data, skill, set, gem, unsupported) {
        let entry = set
            .stat_map
            .get(&stat)
            .or_else(|| skill.stat_map.get(&stat))
            .or_else(|| data.stat_map.get(&stat));
        let Some(entry) = entry else { continue };
        if value != 0.0
            && let Some(f) = &entry.skill_flag
        {
            flags.insert(f.clone());
        }
        let v = entry
            .value
            .unwrap_or(value * entry.mult / entry.div + entry.base);
        for m in &entry.mods {
            if m.kind == Kind::List && Some(m.name) == skill_data {
                if let Some(k) = &m.key {
                    sdata.insert(k.to_string(), v);
                }
                continue;
            }
            if let Some(why) = m.unsupported() {
                unsupported.push(format!("{} stat {stat} ({why})", skill.name));
                continue;
            }
            let mut m = m.clone();
            m.value = v;
            mods.push(m);
        }
    }
    mods.extend(set.base_mods.iter().cloned());
    mods.extend(skill.base_mods.iter().cloned());
}

/// Build the active skill from a socket group (active gem first, then supports), given the main-hand
/// weapon (for attack flags).
pub fn build_skill(
    data: &GameData,
    gems: &[GemSpec],
    weapon: Option<&WeaponData>,
) -> Result<ActiveSkill, String> {
    let gem = gems.first().ok_or("empty socket group")?;
    let id = data
        .gems
        .get(&gem.name)
        .ok_or_else(|| format!("unknown gem {:?}", gem.name))?;
    let skill = data
        .skills
        .get(id)
        .ok_or_else(|| format!("no skill data for {id}"))?;
    let set = skill.stat_sets.first().ok_or("skill has no stat set")?;
    let mut unsupported = Vec::new();
    if gem.quality > 0.0 {
        unsupported.push("gem quality".to_string());
    }
    if skill.stat_sets.len() > 1 {
        // PoB also merges the other sets' global effects; none of the supported skills has one that matters.
        unsupported.push(format!(
            "{} other stat sets ignored (only the first is used)",
            skill.stat_sets.len() - 1
        ));
    }

    // Level data: the skill's level merged with the stat set's level (the set wins).
    let mut level = skill.levels.get(gem.level - 1).cloned().unwrap_or_default();
    if let Some(sl) = set.levels.get(gem.level - 1) {
        let e = &sl.extra;
        level.base_multiplier = e.base_multiplier.or(level.base_multiplier);
        level.crit_chance = e.crit_chance.or(level.crit_chance);
        level.damage_multiplier = e.damage_multiplier.or(level.damage_multiplier);
        level.attack_speed_multiplier = e.attack_speed_multiplier.or(level.attack_speed_multiplier);
        level.additional_attack_time = e.additional_attack_time.or(level.additional_attack_time);
        level.unsupported.extend(e.unsupported.iter().cloned());
    }
    unsupported.extend(
        level
            .unsupported
            .iter()
            .map(|f| format!("skill level field {f}")),
    );

    let mut flags: HashSet<String> = set.base_flags.iter().cloned().collect();
    let mut mods: Vec<Mod> = Vec::new();
    let mut sdata: HashMap<String, f64> = HashMap::new();
    merge_stat_set(
        data,
        skill,
        set,
        gem,
        &mut flags,
        &mut mods,
        &mut sdata,
        &mut unsupported,
    );

    // Supports: their stats become modifiers on the supported skill. Compatibility (which skill types a
    // support can apply to) is not checked; the spec is trusted.
    for sup in &gems[1..] {
        let sid = data
            .gems
            .get(&sup.name)
            .ok_or_else(|| format!("unknown gem {:?}", sup.name))?;
        let sskill = data
            .skills
            .get(sid)
            .ok_or_else(|| format!("no skill data for {sid}"))?;
        if !sskill.support {
            return Err(format!(
                "{} is not a support gem (one active skill per group)",
                sup.name
            ));
        }
        let sset = sskill.stat_sets.first().ok_or("support has no stat set")?;
        merge_stat_set(
            data,
            sskill,
            sset,
            sup,
            &mut flags,
            &mut mods,
            &mut sdata,
            &mut unsupported,
        );
        if let Some(l) = sskill.levels.get(sup.level - 1) {
            if let Some(dm) = l.damage_multiplier {
                mods.push(
                    Mod::new(data.n("Damage"), Kind::More, dm)
                        .with_flags(data.mod_flag("Attack"), 0),
                );
            }
            unsupported.extend(
                l.unsupported
                    .iter()
                    .map(|f| format!("{} level field {f}", sskill.name)),
            );
        }
    }

    let has_type = |name: &str| {
        data.skill_type(name)
            .is_some_and(|t| skill.skill_types.contains(&t))
    };
    if !flags.contains("hit")
        && (has_type("Attack") || has_type("Damage") || has_type("Projectile"))
    {
        flags.insert("hit".into());
    }
    if let Some(dm) = level.damage_multiplier {
        mods.push(
            Mod::new(data.n("Damage"), Kind::More, dm).with_flags(data.mod_flag("Attack"), 0),
        );
    }
    if let Some(c) = level.crit_chance {
        sdata.insert("CritChance".into(), c);
    }
    if let Some(a) = level.attack_speed_multiplier {
        sdata.insert("attackSpeedMultiplier".into(), a);
    }
    if let Some(a) = level.additional_attack_time {
        sdata.insert("additionalAttackTime".into(), a);
    }

    // Modifier flags (PoB CalcActiveSkill).
    let mf = |s: &str| data.mod_flag(s);
    let kf = |s: &str| data.keyword_flag(s);
    let mut mod_flags = 0u64;
    let attack = flags.contains("attack");
    if flags.contains("hit") {
        mod_flags |= mf("Hit");
    }
    if attack {
        mod_flags |= mf("Attack");
    } else {
        mod_flags |= mf("Cast");
        if flags.contains("spell") {
            mod_flags |= mf("Spell");
        }
    }
    if flags.contains("melee") {
        mod_flags |= mf("Melee");
    } else if flags.contains("projectile") {
        mod_flags |= mf("Projectile");
    }
    if flags.contains("area") {
        mod_flags |= mf("Area");
    }
    let mut weapon_flags = 0u64;
    if attack {
        let w = weapon.ok_or("attack skill without a weapon (unarmed attacks not supported)")?;
        if !skill.weapon_types.is_empty() && !skill.weapon_types.contains(&w.item_type) {
            return Err(format!(
                "{} can't be used with a {}",
                skill.name, w.item_type
            ));
        }
        let info = data
            .weapon_types
            .get(&w.item_type)
            .ok_or_else(|| format!("unknown weapon type {}", w.item_type))?;
        weapon_flags = mf(&info.flag) | mf("Weapon");
        weapon_flags |= if info.one_hand {
            mf("Weapon1H")
        } else {
            mf("Weapon2H")
        };
        weapon_flags |= if info.melee {
            mf("WeaponMelee")
        } else {
            mf("WeaponRanged")
        };
    }

    let mut keyword_flags = 0u32;
    if flags.contains("hit") {
        keyword_flags |= kf("Hit");
    }
    for (ty, kw) in [
        ("Aura", "Aura"),
        ("AppliesCurse", "Curse"),
        ("Warcry", "Warcry"),
        ("Movement", "Movement"),
        ("Vaal", "Vaal"),
        ("Lightning", "Lightning"),
        ("Cold", "Cold"),
        ("Fire", "Fire"),
        ("Chaos", "Chaos"),
        ("Physical", "Physical"),
        ("Attack", "Attack"),
    ] {
        if has_type(ty) {
            keyword_flags |= kf(kw);
        }
    }
    if weapon_flags & mf("Bow") != 0 {
        keyword_flags |= kf("Bow");
    }
    if flags.contains("arrow") {
        keyword_flags |= kf("Arrow");
    }
    if has_type("Spell") && !flags.contains("cast") {
        keyword_flags |= kf("Spell");
    }
    for unsupported_flag in ["totem", "trap", "mine", "minion", "brand"] {
        if flags.contains(unsupported_flag) {
            unsupported.push(format!("{unsupported_flag} skills"));
        }
    }

    let cfg = Cfg {
        flags: mod_flags | weapon_flags,
        keyword_flags,
        skill_cond: Vec::new(),
        skill_types: skill.skill_types.clone(),
    };
    Ok(ActiveSkill {
        id: id.clone(),
        name: skill.name.clone(),
        flags,
        cfg,
        mods,
        data: sdata,
        level,
        cast_time: skill.cast_time,
        unsupported,
    })
}
