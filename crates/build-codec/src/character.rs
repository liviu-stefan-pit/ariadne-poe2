//! A character's gear, jewels and skill gems, as read from a Path of Building PoE2 save.
//!
//! [`Character`] itself knows nothing about where it came from, so another source (GGG's API, once it
//! accepts new apps) can fill the same type. Text only: nothing here calculates stats.
//!
//! PoB keeps a rolled modifier as its range plus where the roll landed
//! (`{range:0.5}+(30-40) to maximum Life`) and leaves jewellery quality out of the text, so both are
//! worked out here to show the numbers the game shows.

use serde::{Deserialize, Serialize};

use crate::{Error, Result, pob};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Character {
    pub level: u32,
    pub class: String,
    pub ascendancy: String,
    /// Equipped items by PoB slot name ("Weapon 1", "Weapon 1 Swap", "Ring 2", "Flask 1", ...).
    pub gear: Vec<(String, Item)>,
    /// Jewels socketed in the passive tree.
    pub jewels: Vec<Item>,
    pub skills: Vec<SkillGroup>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rarity {
    #[default]
    Normal,
    Magic,
    Rare,
    Unique,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub rarity: Rarity,
    pub name: String,
    /// Empty for normal and magic items, whose name already contains the base.
    pub base: String,
    /// (label, value) such as ("Armour", "595").
    pub properties: Vec<(String, String)>,
    /// One entry per rune socket; `None` is an empty socket.
    pub runes: Vec<Option<String>>,
    pub mods: Vec<ModLine>,
    /// "Corrupted", "Mirrored", ...
    pub states: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModKind {
    Rune,
    Enchant,
    Implicit,
    #[default]
    Explicit,
    Crafted,
    Fractured,
    Desecrated,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModLine {
    pub kind: ModKind,
    pub text: String,
}

/// One skill with its support gems.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillGroup {
    /// The skill gem; more than one for a meta gem with skills inside.
    pub skills: Vec<Gem>,
    pub supports: Vec<Gem>,
    pub enabled: bool,
    /// Comes with an item or weapon instead of being a gem the player socketed.
    pub granted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Gem {
    pub name: String,
    pub level: u32,
    pub quality: u32,
}

type Node<'a> = roxmltree::Node<'a, 'a>;

impl Character {
    pub fn is_empty(&self) -> bool {
        self.gear.is_empty() && self.jewels.is_empty() && self.skills.is_empty()
    }

    /// From a PoB share code or its XML.
    pub fn from_pob(text: &str) -> Result<Self> {
        let text = text.trim().trim_start_matches('\u{feff}');
        if text.starts_with('<') {
            Self::from_xml(text)
        } else {
            Self::from_xml(&pob::decode_code(text)?)
        }
    }

    fn from_xml(xml: &str) -> Result<Self> {
        let doc = roxmltree::Document::parse(xml)?;
        let root = doc.root_element();
        let section = |tag: &str| root.children().find(|n| n.has_tag_name(tag));
        let build = section("Build").ok_or(Error::Format("no <Build> in the code".into()))?;
        let known = |a: &str| {
            build
                .attribute(a)
                .filter(|v| *v != "None")
                .unwrap_or("")
                .to_owned()
        };
        let mut out = Character {
            level: number(&build, "level"),
            class: known("className"),
            ascendancy: known("ascendClassName"),
            ..Default::default()
        };

        if let Some(items) = section("Items") {
            let item = |id: Option<&str>| {
                let id = id.filter(|id| *id != "0")?;
                items
                    .children()
                    .find(|n| n.has_tag_name("Item") && n.attribute("id") == Some(id))
                    .and_then(|n| parse_item(&text_of(&n)))
            };
            if let Some(set) = active(&items, "ItemSet", "activeItemSet") {
                out.gear = set
                    .children()
                    .filter(|n| n.has_tag_name("Slot"))
                    .filter_map(|s| {
                        Some((
                            s.attribute("name")?.to_owned(),
                            item(s.attribute("itemId"))?,
                        ))
                    })
                    .collect();
            }
            // Jewels belong to the active tree; the item list also holds unused ones.
            out.jewels = section("Tree")
                .and_then(|t| {
                    let i = number(&t, "activeSpec").saturating_sub(1) as usize;
                    t.children().filter(|n| n.has_tag_name("Spec")).nth(i)
                })
                .into_iter()
                .flat_map(|s| s.descendants())
                .filter(|n| n.has_tag_name("Socket"))
                .filter_map(|s| item(s.attribute("itemId")))
                .collect();
        }

        if let Some(skills) = section("Skills") {
            // Old saves have no <SkillSet>: the skills sit directly in <Skills>.
            let set = active(&skills, "SkillSet", "activeSkillSet").unwrap_or(skills);
            out.skills = set
                .children()
                .filter(|n| n.has_tag_name("Skill") && n.attribute("removed") != Some("true"))
                .map(parse_skill)
                .filter(|g| !(g.skills.is_empty() && g.supports.is_empty()))
                .collect();
        }
        Ok(out)
    }
}

/// The child set whose id is named by `attr`, else the first one.
fn active<'a>(parent: &Node<'a>, tag: &str, attr: &str) -> Option<Node<'a>> {
    let mut sets = parent.children().filter(|n| n.has_tag_name(tag));
    let first = sets.next()?;
    let id = parent.attribute(attr);
    Some(
        std::iter::once(first)
            .chain(sets)
            .find(|n| n.attribute("id") == id)
            .unwrap_or(first),
    )
}

/// All text directly inside a node (child elements such as `<ModRange>` can split it).
fn text_of(n: &Node) -> String {
    n.children().filter_map(|c| c.text()).collect()
}

fn number(n: &Node, attr: &str) -> u32 {
    n.attribute(attr).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn parse_skill(n: Node) -> SkillGroup {
    let mut g = SkillGroup {
        enabled: n.attribute("enabled") != Some("false"),
        granted: n.attribute("source").is_some_and(|s| !s.is_empty()),
        ..Default::default()
    };
    for gem in n.children().filter(|c| c.has_tag_name("Gem")) {
        let name = gem.attribute("nameSpec").unwrap_or("").trim();
        if name.is_empty() {
            continue;
        }
        let is_support = gem
            .attribute("gemId")
            .is_some_and(|id| id.contains("/SupportGem"))
            || gem
                .attribute("skillId")
                .is_some_and(|id| id.starts_with("Support"));
        let list = if is_support {
            &mut g.supports
        } else {
            &mut g.skills
        };
        list.push(Gem {
            name: name.to_owned(),
            level: number(&gem, "level"),
            quality: number(&gem, "quality"),
        });
    }
    g
}

/// Header lines worth showing: PoB's key and our label.
const PROPERTIES: &[(&str, &str)] = &[
    ("Quality", "Quality"),
    ("Armour", "Armour"),
    ("Evasion", "Evasion"),
    ("Energy Shield", "Energy Shield"),
    ("Runic Ward", "Runic Ward"),
    ("Spirit", "Spirit"),
    ("Radius", "Radius"),
    ("Limited to", "Limited to"),
    ("Item Level", "Item level"),
    ("LevelReq", "Requires level"),
];

const STATES: &[&str] = &["Corrupted", "Twice Corrupted", "Mirrored", "Sanctified"];

/// Catalysts and the modifier tags they strengthen (PoB `Item.lua`, `catalystTags`).
const CATALYSTS: &[(&str, &[&str])] = &[
    ("Flesh", &["life"]),
    ("Neural", &["mana"]),
    (
        "Carapace",
        &["defences", "armour", "evasion", "energy_shield"],
    ),
    ("Uul-Netol's", &["physical"]),
    ("Xoph's", &["fire"]),
    ("Tul's", &["cold"]),
    ("Esh's", &["lightning"]),
    ("Chayula's", &["chaos"]),
    ("Reaver", &["attack"]),
    ("Sibilant", &["caster"]),
    ("Skittering", &["speed"]),
    ("Adaptive", &["attribute"]),
    ("Necrotic", &["minion"]),
];

fn parse_item(raw: &str) -> Option<Item> {
    let mut lines = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();
    let rarity = match lines.next()?.strip_prefix("Rarity:")?.trim() {
        "NORMAL" => Rarity::Normal,
        "MAGIC" => Rarity::Magic,
        "RARE" => Rarity::Rare,
        _ => Rarity::Unique, // UNIQUE and RELIC
    };
    let mut item = Item {
        rarity,
        name: lines.next()?.to_owned(),
        ..Default::default()
    };
    if matches!(rarity, Rarity::Rare | Rarity::Unique)
        && let Some(base) = lines.next_if(|l| !l.contains(": "))
    {
        item.base = base.to_owned();
    }

    // Header, up to "Implicits: n".
    let mut implicits = 0usize;
    let mut catalyst = None;
    let mut catalyst_quality = 20.0;
    // Alternative versions of a unique: which are picked, and a pick per group.
    let mut variants: Vec<&str> = Vec::new();
    let mut version = None;
    let mut groups: Vec<(&str, &str)> = Vec::new();
    for line in lines.by_ref() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key {
            "Implicits" => {
                implicits = value.parse().unwrap_or(0);
                break;
            }
            "Rune" => item.runes.push((value != "None").then(|| value.to_owned())),
            "Catalyst" => catalyst = CATALYSTS.iter().find(|(name, _)| *name == value),
            "CatalystQuality" => catalyst_quality = value.parse().unwrap_or(20.0),
            "Selected Version" => version = Some(value),
            "Selected Variant Group" => groups.extend(value.split_once('=')),
            k if k == "Selected Variant" || k.starts_with("Selected Alt Variant") => {
                variants.push(value);
            }
            _ => {
                if let Some((_, label)) = PROPERTIES.iter().find(|(k, _)| *k == key)
                    && value != "0"
                {
                    let percent = if key == "Quality" { "%" } else { "" };
                    item.properties
                        .push(((*label).to_owned(), format!("{value}{percent}")));
                }
            }
        }
    }
    if let Some((name, _)) = catalyst {
        item.properties.push((
            "Quality".into(),
            format!("{catalyst_quality}% ({name} Catalyst)"),
        ));
    }

    for (i, line) in lines.enumerate() {
        if STATES.contains(&line) {
            item.states.push(line.to_owned());
            continue;
        }
        let (tags, text) = split_tags(line);
        let value = |k: &str| tags.iter().find(|(key, _)| *key == k).map(|(_, v)| *v);
        let has = |k: &str| value(k).is_some();
        // Leave out lines of versions that aren't the picked one.
        let lists = |k: &str, wanted: &[&str]| {
            value(k).is_none_or(|v| {
                wanted.is_empty() || v.split(',').any(|id| wanted.contains(&id.trim()))
            })
        };
        let picked: Vec<&str> = match value("group") {
            Some(g) => groups
                .iter()
                .filter(|(id, _)| *id == g)
                .map(|(_, v)| *v)
                .collect(),
            None => variants.clone(),
        };
        if !lists("variant", &picked) || !lists("version", version.as_slice()) || has("disabled") {
            continue;
        }
        let kind = if has("rune") {
            ModKind::Rune
        } else if has("enchant") {
            ModKind::Enchant
        } else if i < implicits {
            ModKind::Implicit
        } else if has("fractured") {
            ModKind::Fractured
        } else if has("desecrated") {
            ModKind::Desecrated
        } else if has("crafted") {
            ModKind::Crafted
        } else {
            ModKind::Explicit
        };
        let ranges: Vec<f64> = value("range")
            .unwrap_or("")
            .split(',')
            .filter_map(|r| r.trim().parse().ok())
            .collect();
        let boosted = !has("unscalable")
            && catalyst.is_some_and(|(_, boosts)| {
                value("tags").is_some_and(|t| t.split(',').any(|t| boosts.contains(&t)))
            });
        let scale = if boosted {
            1.0 + catalyst_quality / 100.0
        } else {
            1.0
        };
        item.mods.push(ModLine {
            kind,
            text: roll(text, &ranges, scale),
        });
    }
    Some(item)
}

/// Split PoB's leading `{key:value}` / `{flag}` tags from a modifier line.
fn split_tags(mut line: &str) -> (Vec<(&str, &str)>, &str) {
    let mut tags = Vec::new();
    while let Some((tag, rest)) = line.strip_prefix('{').and_then(|l| l.split_once('}')) {
        tags.push(tag.split_once(':').unwrap_or((tag, "")));
        line = rest;
    }
    (tags, line)
}

/// Replace each `(min-max)` by its rolled value, then apply jewellery quality to the numbers.
fn roll(text: &str, ranges: &[f64], scale: f64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut rolls = ranges.iter().copied();
    while let Some(start) = rest.find('(') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let parsed = after.split_once(')').and_then(|(inside, tail)| {
            // The separator is the first '-' that isn't the sign of the first number.
            let dash = inside.get(1..)?.find('-')? + 1;
            let (a, b) = (&inside[..dash], &inside[dash + 1..]);
            Some((a, b, a.parse::<f64>().ok()?, b.parse::<f64>().ok()?, tail))
        });
        if let Some((a, b, min, max, tail)) = parsed {
            let at = rolls.next().or(ranges.last().copied()).unwrap_or(0.5);
            // The game shows rolls of fractional ranges with up to two decimals.
            let digits = if a.contains('.') || b.contains('.') {
                2
            } else {
                0
            };
            out.push_str(&trim_number(min + at * (max - min), digits, f64::round));
            rest = tail;
        } else {
            out.push('(');
            rest = after;
        }
    }
    out.push_str(rest);
    if scale == 1.0 {
        out
    } else {
        scaled(&out, scale)
    }
}

/// Multiply every number in the line, rounding towards zero like the game does.
fn scaled(text: &str, scale: f64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let mut end = tail
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(tail.len());
        if tail[..end].ends_with('.') {
            end -= 1; // a full stop, not a decimal point
        }
        let number = &tail[..end];
        match number.parse::<f64>() {
            // The tiny nudge keeps e.g. 25 * 1.2 from landing just under 30.
            Ok(v) => out.push_str(&trim_number(v * scale + 1e-9, decimals(number), f64::floor)),
            Err(_) => out.push_str(number),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn decimals(number: &str) -> i32 {
    number.split_once('.').map_or(0, |(_, d)| d.len() as i32)
}

fn trim_number(v: f64, digits: i32, round: fn(f64) -> f64) -> String {
    let p = 10f64.powi(digits);
    format!("{}", round(v * p) / p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut down from a save written by PoB2 itself.
    const XML: &str = r#"<PathOfBuilding2>
<Build ascendClassName="Pathfinder" className="Ranger" level="72"/>
<Items activeItemSet="2">
<Item id="1">
Rarity: RARE
Victory Locket
Gold Amulet
Unique ID: 0a4c
Crafted: true
Prefix: {desecrated}{range:0.895}IncreasedLife7
Catalyst: Flesh
CatalystQuality: 20
Item Level: 79
LevelReq: 60
Implicits: 2
{enchant}Allocates Spiked Shield
{tags:drop}{range:0.5}(12-20)% increased Rarity of Items found
{tags:resource,life}{prefix}{desecrated}{range:0.894737}+(100-119) to maximum Life
{tags:attack}{suffix}+3 to Level of all Melee Skills
Corrupted
<ModRange id="1" range="0.5"/>
</Item>
<Item id="2">
Rarity: NORMAL
Exceptional Ornate Plate
Armour: 595
Quality: 20
Sockets: S S
Rune: Greater Storm Rune
Rune: None
LevelReq: 70
Implicits: 1
{enchant}{rune}+18% to Lightning Resistance
</Item>
<Item id="3">
Rarity: UNIQUE
Heart of the Well
Diamond
Limited to: 1
Implicits: 0
{desecrated}{range:0.833333}Gain (9-15)% of Damage as Extra Fire Damage
</Item>
<Item id="4">
Rarity: MAGIC
Unused Ring of Nothing
Implicits: 0
</Item>
<ItemSet id="1"><Slot itemId="4" name="Ring 1"/></ItemSet>
<ItemSet id="2"><Slot itemId="1" name="Amulet"/><Slot itemId="2" name="Body Armour"/><Slot itemId="0" name="Belt"/></ItemSet>
</Items>
<Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true">
<Gem gemId="Metadata/Items/Gems/SkillGemLeapSlam" skillId="LeapSlamPlayer" level="7" nameSpec="Leap Slam" quality="5"/>
<Gem gemId="Metadata/Items/Gems/SupportGemMartialTempoTwo" level="1" nameSpec="Rapid Attacks II" quality="0"/>
</Skill>
<Skill enabled="false" source="Default Attack"><Gem level="20" nameSpec="Mace Strike" quality="0"/></Skill>
<Skill enabled="true" removed="true"><Gem level="20" nameSpec="Gone" quality="0"/></Skill>
</SkillSet></Skills>
<Tree activeSpec="1"><Spec><Sockets><Socket itemId="3" nodeId="60735"/></Sockets></Spec></Tree>
</PathOfBuilding2>"#;

    #[test]
    fn reads_gear_jewels_and_skills() {
        let c = Character::from_pob(XML).unwrap();
        assert_eq!((c.level, c.ascendancy.as_str()), (72, "Pathfinder"));
        let slots: Vec<_> = c.gear.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(slots, ["Amulet", "Body Armour"], "the active set only");

        let amulet = &c.gear[0].1;
        assert_eq!(
            (amulet.rarity, amulet.base.as_str()),
            (Rarity::Rare, "Gold Amulet")
        );
        let mods: Vec<_> = amulet
            .mods
            .iter()
            .map(|m| (m.kind, m.text.as_str()))
            .collect();
        assert_eq!(
            mods,
            [
                (ModKind::Enchant, "Allocates Spiked Shield"),
                (ModKind::Implicit, "16% increased Rarity of Items found"),
                // Rolled 117, then 20% life quality.
                (ModKind::Desecrated, "+140 to maximum Life"),
                (ModKind::Explicit, "+3 to Level of all Melee Skills"),
            ]
        );
        assert_eq!(amulet.states, ["Corrupted"]);

        let plate = &c.gear[1].1;
        assert_eq!(plate.runes, [Some("Greater Storm Rune".to_owned()), None]);
        assert!(plate.properties.contains(&("Armour".into(), "595".into())));
        assert_eq!(plate.mods[0].kind, ModKind::Rune);

        assert_eq!(c.jewels.len(), 1);
        assert_eq!(
            c.jewels[0].mods[0].text,
            "Gain 14% of Damage as Extra Fire Damage"
        );

        assert_eq!(c.skills.len(), 2);
        assert_eq!(c.skills[0].skills[0].quality, 5);
        assert_eq!(c.skills[0].supports[0].name, "Rapid Attacks II");
        assert!(c.skills[1].granted && !c.skills[1].enabled);
    }

    #[test]
    fn rolls_and_odd_text() {
        assert_eq!(
            roll("Adds (1-3) to (10-20) Damage", &[0.5, 1.0], 1.0),
            "Adds 2 to 20 Damage"
        );
        assert_eq!(
            roll("Regenerate (1.5-2.5)% of Life", &[0.83], 1.0),
            "Regenerate 2.33% of Life"
        );
        assert_eq!(
            roll("(-10--5)% to Fire (not a range)", &[0.0], 1.0),
            "-10% to Fire (not a range)"
        );
        assert_eq!(
            scaled("5% increased. Every 2 seconds.", 1.2),
            "6% increased. Every 2 seconds."
        );
        assert!(parse_item("Rarity: RARE").is_none());
        assert!(Character::from_pob("not a code").is_err());
    }
}
