//! Items from PoB's raw text format: base lookup, modifier lines through the exported line dictionary,
//! and the local weapon/armour modifiers that change the item's own numbers (PoB `Item:BuildModList`).

use crate::data::{DAMAGE_TYPES, GameData, ItemBase};
use crate::modifier::{Kind, Mod, Tag, round, round_to};

/// A weapon's own numbers after its local modifiers.
#[derive(Debug, Clone, Default)]
pub struct WeaponData {
    pub item_type: String,
    pub min: [f64; 5],
    pub max: [f64; 5],
    pub attack_rate: f64,
    pub crit_chance: f64,
}

#[derive(Debug, Clone, Default)]
pub struct ArmourData {
    pub armour: f64,
    pub evasion: f64,
    pub energy_shield: f64,
}

#[derive(Debug, Clone)]
pub struct Item {
    pub base_name: String,
    pub base: ItemBase,
    pub quality: f64,
    pub weapon: Option<WeaponData>,
    pub armour: Option<ArmourData>,
    /// Modifiers that apply to the character (everything not consumed as local).
    pub global_mods: Vec<Mod>,
    /// Lines the modifier dictionary doesn't know or the engine can't evaluate.
    pub unsupported: Vec<String>,
}

fn is_meta(line: &str) -> bool {
    const META: &[&str] = &[
        "Rarity:",
        "Quality:",
        "Implicits:",
        "Item Level:",
        "LevelReq:",
        "Sockets:",
        "Unique ID:",
        "Requires ",
        "Corrupted",
        "Mirrored",
    ];
    META.iter().any(|m| line.starts_with(m))
}

/// Parse an item in PoB's text format (the format its "Create custom" box and spec files use).
pub fn parse_item(data: &GameData, raw: &str) -> Result<Item, String> {
    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let rarity = lines
        .first()
        .and_then(|l| l.strip_prefix("Rarity:"))
        .map(|r| r.trim().to_ascii_uppercase())
        .ok_or("item text must start with Rarity:")?;
    let (base_name, mut rest) = match rarity.as_str() {
        "RARE" | "UNIQUE" => (lines.get(2).copied().ok_or("missing base line")?, 3),
        "NORMAL" => (lines.get(1).copied().ok_or("missing base line")?, 2),
        other => {
            return Err(format!(
                "rarity {other} not supported (magic item names embed affixes)"
            ));
        }
    };
    let base = data
        .bases
        .get(base_name)
        .ok_or_else(|| format!("unknown base {base_name:?}"))?
        .clone();
    let mut quality = 0.0;
    let mut mod_lines = Vec::new();
    while rest < lines.len() {
        let line = lines[rest];
        rest += 1;
        if let Some(q) = line.strip_prefix("Quality:") {
            quality = q
                .trim()
                .trim_start_matches('+')
                .trim_end_matches('%')
                .parse()
                .unwrap_or(0.0);
        } else if !is_meta(line) {
            // Strip PoB's "{tags}" prefixes.
            let mut l = line;
            while l.starts_with('{') {
                match l.find('}') {
                    Some(i) => l = &l[i + 1..],
                    None => break,
                }
            }
            mod_lines.push(l.to_string());
        }
    }

    let mut mods = Vec::new();
    let mut unsupported = Vec::new();
    for line in &mod_lines {
        match data.lines.get(line) {
            Some(parsed) if parsed.parsed => {
                for m in &parsed.mods {
                    if let Some(why) = m.unsupported() {
                        unsupported.push(format!("{line} ({why})"));
                    } else {
                        mods.push(m.clone());
                    }
                }
            }
            Some(_) => unsupported.push(format!("{line} (PoB can't parse it either)")),
            None => unsupported.push(format!("{line} (not in the exported line dictionary)")),
        }
    }

    let mut item = Item {
        base_name: base_name.to_string(),
        base,
        quality,
        weapon: None,
        armour: None,
        global_mods: Vec::new(),
        unsupported,
    };
    apply_locals(data, &mut item, mods);
    Ok(item)
}

/// PoB's `calcLocal`: sum and remove untagged, keyword-less modifiers of exactly this name/kind/flags.
fn take_local(
    mods: &mut Vec<Mod>,
    name: Option<crate::modifier::Name>,
    kind: Kind,
    flags: u64,
) -> f64 {
    let Some(name) = name else { return 0.0 };
    let mut total = 0.0;
    mods.retain(|m| {
        let local = m.name == name
            && m.kind == kind
            && m.flags == flags
            && m.keyword_flags == 0
            && m.tags.is_empty();
        if local {
            total += m.value;
        }
        !local
    });
    total
}

fn apply_locals(data: &GameData, item: &mut Item, mut mods: Vec<Mod>) {
    let n = |s: &str| data.names.get(s);
    let attack = data.mod_flag("Attack");
    if let Some(wb) = item.base.weapon.clone() {
        let speed_inc = take_local(&mut mods, n("Speed"), Kind::Inc, attack);
        let mut w = WeaponData {
            item_type: item.base.item_type.clone(),
            attack_rate: round_to(wb.attack_rate * (1.0 + speed_inc / 100.0), 2),
            ..Default::default()
        };
        let local_ele = take_local(&mut mods, n("LocalElementalDamage"), Kind::Inc, 0);
        for (i, t) in DAMAGE_TYPES.iter().enumerate() {
            let mut min = wb.min[i] + take_local(&mut mods, n(&format!("{t}Min")), Kind::Base, 0);
            let mut max = wb.max[i] + take_local(&mut mods, n(&format!("{t}Max")), Kind::Base, 0);
            match *t {
                "Physical" => {
                    let inc = take_local(&mut mods, n("PhysicalDamage"), Kind::Inc, 0);
                    let scale = (1.0 + inc / 100.0) * (1.0 + item.quality / 100.0);
                    min = round(min * scale);
                    max = round(max * scale);
                }
                "Chaos" => {}
                _ => {
                    let inc = take_local(&mut mods, n(&format!("Local{t}Damage")), Kind::Inc, 0)
                        + local_ele;
                    min = round(min * (1.0 + inc / 100.0));
                    max = round(max * (1.0 + inc / 100.0));
                }
            }
            if min > 0.0 && max > 0.0 {
                w.min[i] = min;
                w.max[i] = max;
            }
        }
        let crit_base = take_local(&mut mods, n("CritChance"), Kind::Base, 0);
        let crit_inc = take_local(&mut mods, n("CritChance"), Kind::Inc, 0);
        w.crit_chance = round_to((wb.crit_chance + crit_base) * (1.0 + crit_inc / 100.0), 2);
        // Accuracy and critical damage bonus on a weapon apply to attacks with that weapon only.
        let attack_kw = data.keyword_flag("Attack");
        for m in &mut mods {
            let local_name = n("Accuracy") == Some(m.name) || n("CritMultiplier") == Some(m.name);
            if local_name
                && m.flags == 0
                && (m.keyword_flags == 0 || m.keyword_flags == attack_kw)
                && m.tags.is_empty()
            {
                m.tags = std::sync::Arc::from(vec![Tag::Condition {
                    var: "MainHandAttack".into(),
                    neg: false,
                }]);
            }
        }
        item.weapon = Some(w);
    } else if let Some(ab) = item.base.armour.clone() {
        let defences_inc = take_local(&mut mods, n("Defences"), Kind::Inc, 0);
        let q = 1.0 + item.quality / 100.0;
        let mut one = |name: &str, base: f64| {
            let flat = base + take_local(&mut mods, n(name), Kind::Base, 0);
            let inc = take_local(&mut mods, n(name), Kind::Inc, 0);
            round(flat * (1.0 + (inc + defences_inc) / 100.0) * q)
        };
        let armour = ArmourData {
            armour: one("Armour", ab.armour),
            evasion: one("Evasion", ab.evasion),
            energy_shield: one("EnergyShield", ab.energy_shield),
        };
        for hybrid in [
            "ArmourAndEvasion",
            "EvasionAndEnergyShield",
            "ArmourAndEnergyShield",
        ] {
            for kind in [Kind::Base, Kind::Inc] {
                if take_local(&mut mods, n(hybrid), kind, 0) != 0.0 {
                    item.unsupported.push(format!("local {hybrid} modifier"));
                }
            }
        }
        item.armour = Some(armour);
    }
    item.global_mods = mods;
}
