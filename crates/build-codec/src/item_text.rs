//! Reads the text the game puts on the clipboard for the item under the mouse: Ctrl+C, or
//! Ctrl+Alt+C, which adds a `{ Prefix Modifier "..." (Tier: 1) }` line above each modifier and the
//! possible range after each roll. English game client only.

use crate::character::{Item, ModKind, ModLine, Rarity};

/// Longer text is not an item.
const MAX_LEN: usize = 16 * 1024;

/// The item in `text`, or `None` if this is not text copied from the game.
pub fn parse(text: &str) -> Option<Item> {
    let text = text.trim();
    if text.len() > MAX_LEN || !(text.starts_with("Item Class:") || text.starts_with("Rarity:")) {
        return None;
    }
    let mut sections = text.split("--------").map(|s| {
        s.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
    });

    let mut item = Item::default();
    let mut names = Vec::new();
    let mut rarity = None;
    for line in sections.next()? {
        if let Some(r) = line.strip_prefix("Rarity:") {
            rarity = Some(r.trim());
        } else if let Some(class) = line.strip_prefix("Item Class:") {
            item.properties.push(("Type".into(), class.trim().into()));
        } else if !line.starts_with("You cannot use this item") {
            names.push(line);
        }
    }
    item.rarity = match rarity? {
        "Magic" => Rarity::Magic,
        "Rare" => Rarity::Rare,
        "Unique" => Rarity::Unique,
        _ => Rarity::Normal,
    };
    item.name = (*names.first()?).to_owned();
    item.base = names.get(1).map_or(String::new(), |s| (*s).to_owned());

    let has_mods = item.rarity != Rarity::Normal;
    // Everything up to the item level is "label: value"; modifiers come after it.
    let mut after_level = false;
    // Only one section holds unmarked modifiers; later ones are flavour or help text.
    let mut done = !has_mods;
    for lines in sections {
        let Some(&first) = lines.first() else {
            continue;
        };
        if is_state(first) {
            // Without this, the help text of an unidentified item would pass as modifiers.
            done |= first.starts_with("Unidentified");
            item.states.extend(lines.iter().map(|l| (*l).to_owned()));
        } else if first.starts_with("Note:") {
            // The item's current price tag, e.g. "~b/o 10 divine".
            push_property(&mut item, first);
        } else if first.starts_with("Item Level:") {
            after_level = true;
            push_property(&mut item, first);
        } else if first.starts_with("Grants Skill:") {
            for l in lines {
                push_property(&mut item, l);
            }
        } else if lines.iter().any(|l| l.starts_with('{')) {
            read_marked(&mut item, &lines);
            done |= item.mods.iter().any(|m| m.kind != ModKind::Implicit);
        } else if lines.iter().all(|l| tagged(l).1.is_some()) {
            for l in lines {
                push_mod(&mut item, l, ModKind::Explicit);
            }
        } else if !after_level {
            for l in lines {
                push_property(&mut item, l);
            }
        } else if !done {
            done = true;
            for l in lines {
                push_mod(&mut item, l, ModKind::Explicit);
            }
        }
    }
    Some(item)
}

fn is_state(line: &str) -> bool {
    const STATES: [&str; 7] = [
        "Corrupted",
        "Twice Corrupted",
        "Mirrored",
        "Sanctified",
        "Unidentified",
        "Fractured Item",
        "Desecrated Item",
    ];
    STATES.contains(&line) || line.starts_with("Unidentified (")
}

fn push_property(item: &mut Item, line: &str) {
    if let Some((label, value)) = line.split_once(':') {
        let value = value
            .replace(" (augmented)", "")
            .replace(" (unmet)", "")
            .trim()
            .to_owned();
        item.properties.push((label.trim().into(), value));
    }
}

/// A section with a `{ ... }` line above each modifier.
fn read_marked(item: &mut Item, lines: &[&str]) {
    let mut kind = ModKind::Explicit;
    for l in lines {
        if l.starts_with('{') {
            kind = [
                ("Implicit ", ModKind::Implicit),
                ("Crafted ", ModKind::Crafted),
                ("Fractured ", ModKind::Fractured),
                ("Desecrated ", ModKind::Desecrated),
            ]
            .into_iter()
            .find(|(word, _)| l.trim_start_matches(['{', ' ']).starts_with(word))
            .map_or(ModKind::Explicit, |(_, k)| k);
        } else {
            push_mod(item, l, kind);
        }
    }
}

fn push_mod(item: &mut Item, line: &str, kind: ModKind) {
    let (text, tag) = tagged(line);
    item.mods.push(ModLine {
        kind: tag.unwrap_or(kind),
        text: without_ranges(text),
    });
}

/// Split off the "(rune)", "(implicit)", ... at the end of a modifier.
fn tagged(line: &str) -> (&str, Option<ModKind>) {
    // "Players are Cursed with ... — Unscalable Value"
    let line = line
        .strip_suffix("Unscalable Value")
        .map_or(line, |l| {
            l.trim_end().trim_end_matches(|c: char| !c.is_ascii())
        })
        .trim_end();
    for (tag, kind) in [
        ("(rune)", ModKind::Rune),
        ("(enchant)", ModKind::Enchant),
        ("(implicit)", ModKind::Implicit),
        ("(crafted)", ModKind::Crafted),
        ("(fractured)", ModKind::Fractured),
        ("(desecrated)", ModKind::Desecrated),
    ] {
        if let Some(rest) = line.strip_suffix(tag) {
            return (rest.trim_end(), Some(kind));
        }
    }
    (line, None)
}

/// "+143(124-151) to Evasion Rating" -> "+143 to Evasion Rating".
fn without_ranges(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let after = &rest[open + 1..];
        let close = after.find(')');
        let is_range = close.is_some_and(|c| {
            let inside = &after[..c];
            inside == "..."
                || (inside.contains('-')
                    && inside
                        .chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | '+' | ',')))
        });
        if let Some(c) = close.filter(|_| is_range) {
            out += &rest[..open];
            rest = &after[c + 1..];
        } else {
            out += &rest[..=open];
            rest = after;
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    const RARE: &str = "Item Class: Crossbows\r\nRarity: Rare\r\nDragon Core\r\nSiege Crossbow\r\n--------\r\nQuality: +29% (augmented)\r\nAttacks per Second: 2.07 (augmented)\r\n--------\r\nRequires: Level 79, 89 (unmet) Str, 89 Dex\r\n--------\r\nSockets: S S \r\n--------\r\nItem Level: 82\r\n--------\r\n36% increased Physical Damage (rune)\r\n--------\r\n{ Implicit Modifier }\r\nGrenade Skills Fire an additional Projectile\r\n--------\r\n{ Prefix Modifier \"Merciless\" (Tier: 1) \u{2014} Damage }\r\n173(170-179)% increased Physical Damage\r\n{ Prefix Modifier \"Flaring\" (Tier: 1) }\r\nAdds 54(37-55) to 94(63-94) Physical Damage (desecrated)\r\n{ Fractured Suffix Modifier \"of Infamy\" }\r\n25(23-25)% increased Attack Speed\r\n--------\r\nFractured Item\r\n--------\r\nNote: ~b/o 10 divine\r\n";

    #[test]
    fn reads_the_detailed_text() {
        let i = parse(RARE).unwrap();
        assert_eq!(
            (i.name.as_str(), i.base.as_str()),
            ("Dragon Core", "Siege Crossbow")
        );
        assert_eq!(i.rarity, Rarity::Rare);
        let mods: Vec<_> = i.mods.iter().map(|m| (m.kind, m.text.as_str())).collect();
        assert_eq!(
            mods,
            [
                (ModKind::Rune, "36% increased Physical Damage"),
                (
                    ModKind::Implicit,
                    "Grenade Skills Fire an additional Projectile"
                ),
                (ModKind::Explicit, "173% increased Physical Damage"),
                (ModKind::Desecrated, "Adds 54 to 94 Physical Damage"),
                (ModKind::Fractured, "25% increased Attack Speed"),
            ]
        );
        assert_eq!(i.states, ["Fractured Item"]);
        let p = |label: &str| {
            i.properties
                .iter()
                .find(|p| p.0 == label)
                .map(|p| p.1.as_str())
        };
        assert_eq!(p("Requires"), Some("Level 79, 89 Str, 89 Dex"));
        assert_eq!(p("Item Level"), Some("82"));
        assert_eq!(p("Note"), Some("~b/o 10 divine"));
    }

    #[test]
    fn reads_the_simple_text() {
        let ring = "Item Class: Rings\nRarity: Unique\nThe Ring\nGold Ring\n--------\nItem Level: 79\n--------\n+8 to Spirit (implicit)\n--------\n+12 to Strength\n20% increased Rarity of Items found (crafted)\n--------\nFlavour (text)\n--------\nCorrupted";
        let i = parse(ring).unwrap();
        let mods: Vec<_> = i.mods.iter().map(|m| (m.kind, m.text.as_str())).collect();
        assert_eq!(
            mods,
            [
                (ModKind::Implicit, "+8 to Spirit"),
                (ModKind::Explicit, "+12 to Strength"),
                (ModKind::Crafted, "20% increased Rarity of Items found"),
            ]
        );
        assert_eq!(i.states, ["Corrupted"]);

        // Help text is not a modifier.
        for t in [
            "Item Class: Rings\nRarity: Magic\nSapphire Ring\n--------\nItem Level: 54\n--------\nUnidentified (Tier 4)\n--------\nHelp",
            "Item Class: Stackable Currency\nRarity: Currency\nExalted Orb\n--------\nStack Size: 5/20\n--------\nAugments a Rare item",
        ] {
            assert!(parse(t).unwrap().mods.is_empty());
        }
        for t in [
            "",
            "hello",
            "Rarity:",
            "Item Class: Rings",
            "https://example.com",
        ] {
            assert!(parse(t).is_none(), "{t}");
        }
    }
}
