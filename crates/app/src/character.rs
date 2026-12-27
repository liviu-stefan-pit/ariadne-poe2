//! The imported character: the "Import character" window and the Gear and Skills tabs.
//!
//! View only. The data comes from Path of Building 2 codes ([`build_codec::character`]), as GGG does
//! not accept new apps for its sign-in. Nothing here runs while the Tree tab is shown and the window
//! is closed.

use build_codec::character::{Character, Gem, Item, ModKind, Rarity, SkillGroup};
use egui::{Color32, FontId, RichText, text::LayoutJob, text::TextFormat};

use crate::share::{self, Fetching};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Tree,
    Gear,
    Skills,
    Sell,
}

/// What the import window asks the app to do.
pub struct Import {
    pub text: String,
    pub replace_tree: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Pick {
    Gear(usize),
    Jewel(usize),
}

#[derive(Default)]
pub struct CharacterView {
    pub character: Option<Character>,
    picked: Option<Pick>,
    /// Weapon set shown in the Gear tab, 0-based.
    weapon_set: usize,
    pub window: bool,
    input: String,
    replace_tree: bool,
    fetching: Option<Fetching>,
    message: String,
}

const WEAPON_SLOTS: [[&str; 2]; 3] = [
    ["Weapon 1", "Weapon 2"],
    ["Weapon 1 Swap", "Weapon 2 Swap"],
    ["Weapon 1 Set 3", "Weapon 2 Set 3"],
];
/// Slots laid out by hand in [`CharacterView::gear`]; any other slot goes in a row of its own.
const BODY_SLOTS: [&str; 9] = [
    "Helmet",
    "Amulet",
    "Body Armour",
    "Ring 1",
    "Ring 2",
    "Gloves",
    "Belt",
    "Boots",
    "Ring 3",
];

const CELL: egui::Vec2 = egui::vec2(210.0, 64.0);
pub const DIM: Color32 = Color32::from_rgb(140, 147, 158);
const ERROR: Color32 = Color32::LIGHT_RED;

pub fn rarity_color(r: Rarity) -> Color32 {
    match r {
        Rarity::Normal => Color32::from_rgb(214, 218, 224),
        Rarity::Magic => Color32::from_rgb(146, 146, 255),
        Rarity::Rare => Color32::from_rgb(250, 240, 120),
        Rarity::Unique => Color32::from_rgb(222, 136, 72),
    }
}

fn mod_color(k: ModKind) -> Color32 {
    match k {
        ModKind::Rune | ModKind::Enchant => Color32::from_rgb(130, 200, 255),
        ModKind::Implicit | ModKind::Explicit => Color32::from_rgb(150, 156, 250),
        ModKind::Crafted => Color32::from_rgb(184, 218, 242),
        ModKind::Fractured => Color32::from_rgb(200, 178, 120),
        ModKind::Desecrated => Color32::from_rgb(140, 210, 140),
    }
}

impl CharacterView {
    pub fn set(&mut self, c: Option<Character>) {
        // Start on the weapon (or the first item), so the details panel is not empty.
        self.picked = c.as_ref().filter(|c| !c.gear.is_empty()).map(|c| {
            let weapon = c.gear.iter().position(|(s, _)| s == WEAPON_SLOTS[0][0]);
            Pick::Gear(weapon.unwrap_or(0))
        });
        self.character = c;
        self.weapon_set = 0;
    }

    /// "Level 72 Pathfinder", or nothing without a character.
    pub fn title(&self) -> Option<String> {
        let c = self.character.as_ref()?;
        let name = if c.ascendancy.is_empty() {
            &c.class
        } else {
            &c.ascendancy
        };
        Some(format!("Level {} {name}", c.level))
    }

    pub fn import_button(&mut self, ui: &mut egui::Ui) {
        ui.toggle_value(&mut self.window, "Import character")
            .on_hover_text("Bring in your character's gear, gems and passive tree");
    }

    /// The import worked, or why it did not.
    pub fn imported(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.window = false;
                self.input.clear();
                self.message.clear();
            }
            Err(e) => self.message = e,
        }
    }

    /// The import window; returns a code to import.
    pub fn import_window(&mut self, ctx: &egui::Context) -> Option<Import> {
        if !self.window {
            return None;
        }
        let mut text = None;
        if let Some(rx) = &self.fetching {
            use std::sync::mpsc::TryRecvError;
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                done => {
                    self.fetching = None;
                    match done {
                        Ok(Ok(code)) => text = Some(code),
                        Ok(Err(e)) => self.message = e,
                        Err(_) => self.message = "The download stopped. Try again.".into(),
                    }
                }
            }
        }
        let mut open = true;
        egui::Window::new("Import character")
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .default_pos(ctx.content_rect().right_top() + egui::vec2(-490.0, 70.0))
            .constrain_to(crate::theme::below_toolbar(ctx))
            .show(ctx, |ui| {
                if let Some(t) = self.import_body(ui) {
                    text = Some(t);
                }
            });
        self.window = open;
        text.map(|text| Import {
            text,
            replace_tree: self.replace_tree,
        })
    }

    fn import_body(&mut self, ui: &mut egui::Ui) -> Option<String> {
        let mut text = None;
        ui.label("Paste a Path of Building 2 code or a build link:");
        ui.add(
            egui::TextEdit::multiline(&mut self.input)
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        ui.label(RichText::new("Where to get the code").strong());
        ui.hyperlink_to(
            "Path of Building 2 (free program, works for every character)",
            "https://pathofbuilding.community/",
        );
        ui.label(
            "1. Open Import/Export Build and press Authorize with Path of Exile.\n\
             2. Choose your character. Press Passive Tree and Jewels, then Items and Skills.\n\
             3. Press Generate, then Copy.",
        );
        ui.add_space(4.0);
        ui.hyperlink_to(
            "poe.ninja (nothing to install)",
            "https://poe.ninja/poe2/builds",
        );
        ui.label(
            "Open your character's page and copy its Path of Building code. Only characters \
             listed there have a page.",
        );
        ui.separator();
        ui.label(RichText::new("The character's passive tree").strong());
        ui.radio_value(
            &mut self.replace_tree,
            false,
            "Keep my tree and open the character's in Compare",
        );
        ui.radio_value(
            &mut self.replace_tree,
            true,
            "Replace my tree with the character's",
        );
        ui.separator();
        ui.horizontal(|ui| {
            let busy = self.fetching.is_some();
            let ready = !busy && !self.input.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new("Import")).clicked() {
                self.message.clear();
                let input = self.input.trim();
                if share::is_link(input) {
                    match share::fetch_link(input) {
                        Ok(rx) => self.fetching = Some(rx),
                        Err(e) => self.message = e,
                    }
                } else {
                    text = Some(input.to_owned());
                }
            }
            if busy {
                ui.spinner();
            }
        });
        if !self.message.is_empty() {
            ui.add(egui::Label::new(RichText::new(&self.message).color(ERROR)).wrap());
        }
        text
    }

    /// The Gear or Skills tab.
    pub fn page(&mut self, ui: &mut egui::Ui, tab: Tab) {
        let Some(c) = &self.character else {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.35);
                ui.heading("No character yet");
                ui.label("Import your character to see its gear and skills here.");
                ui.add_space(8.0);
                if ui.button("Import character").clicked() {
                    self.window = true;
                }
            });
            return;
        };
        if tab == Tab::Skills {
            egui::CentralPanel::default().show(ui, |ui| skills(ui, &c.skills));
            return;
        }
        egui::Panel::right("item_details")
            .default_size(380.0)
            .show(ui, |ui| {
                let item = match self.picked {
                    Some(Pick::Gear(i)) => c.gear.get(i).map(|(_, item)| item),
                    Some(Pick::Jewel(i)) => c.jewels.get(i),
                    None => None,
                };
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| match item {
                        Some(item) => details(ui, item),
                        None => {
                            ui.add_space(8.0);
                            ui.label(RichText::new("Click an item to see its details.").color(DIM));
                        }
                    });
            });
        let (mut picked, mut set) = (self.picked, self.weapon_set);
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::both()
                .auto_shrink(false)
                .show(ui, |ui| gear(ui, c, &mut picked, &mut set));
        });
        (self.picked, self.weapon_set) = (picked, set);
    }
}

fn gear(ui: &mut egui::Ui, c: &Character, picked: &mut Option<Pick>, set: &mut usize) {
    if c.gear.is_empty() && c.jewels.is_empty() {
        ui.label("This code has no gear in it.");
        return;
    }
    let find = |slot: &str| c.gear.iter().position(|(s, _)| s == slot);
    let has_set = |k: usize| WEAPON_SLOTS[k].iter().any(|s| find(s).is_some());
    let slot = |ui: &mut egui::Ui, picked: &mut Option<Pick>, slot: &str, label: &str| {
        let i = find(slot);
        let item = i.map(|i| &c.gear[i].1);
        cell(ui, label, item, i.map(Pick::Gear), picked);
    };

    if has_set(1) || has_set(2) {
        ui.horizontal(|ui| {
            for k in (0..3).filter(|&k| k < 2 || has_set(k)) {
                ui.selectable_value(set, k, format!("Weapon set {}", k + 1));
            }
        });
    }
    let weapons = WEAPON_SLOTS[*set];
    egui::Grid::new("gear").num_columns(3).show(ui, |ui| {
        slot(ui, picked, weapons[0], "Weapon");
        slot(ui, picked, "Helmet", "Helmet");
        slot(ui, picked, weapons[1], "Off hand");
        ui.end_row();
        slot(ui, picked, "Gloves", "Gloves");
        slot(ui, picked, "Body Armour", "Body armour");
        slot(ui, picked, "Amulet", "Amulet");
        ui.end_row();
        slot(ui, picked, "Ring 1", "Left ring");
        slot(ui, picked, "Belt", "Belt");
        slot(ui, picked, "Ring 2", "Right ring");
        ui.end_row();
        if find("Ring 3").is_some() {
            slot(ui, picked, "Ring 3", "Third ring");
        } else {
            ui.label("");
        }
        slot(ui, picked, "Boots", "Boots");
        ui.end_row();
    });

    let mut row = |title: &str, wanted: &dyn Fn(&str) -> bool| {
        let mut items = (0..c.gear.len())
            .filter(|&i| wanted(&c.gear[i].0))
            .peekable();
        if items.peek().is_none() {
            return;
        }
        ui.add_space(8.0);
        ui.label(RichText::new(title).strong());
        ui.horizontal_wrapped(|ui| {
            for i in items {
                let (name, item) = &c.gear[i];
                cell(ui, name, Some(item), Some(Pick::Gear(i)), picked);
            }
        });
    };
    let flask = |s: &str| s.starts_with("Flask");
    let charm = |s: &str| s.starts_with("Charm");
    row("Flasks", &flask);
    row("Charms", &charm);
    row("Other", &|s| {
        !flask(s)
            && !charm(s)
            && !BODY_SLOTS.contains(&s)
            && !WEAPON_SLOTS.iter().flatten().any(|w| *w == s)
    });
    if !c.jewels.is_empty() {
        ui.add_space(8.0);
        ui.label(RichText::new("Jewels in the passive tree").strong());
        ui.horizontal_wrapped(|ui| {
            for (i, item) in c.jewels.iter().enumerate() {
                cell(ui, "Jewel", Some(item), Some(Pick::Jewel(i)), picked);
            }
        });
    }
}

/// One slot: its label, and the item's name and base.
fn cell(
    ui: &mut egui::Ui,
    label: &str,
    item: Option<&Item>,
    pick: Option<Pick>,
    picked: &mut Option<Pick>,
) {
    let mut job = LayoutJob {
        halign: egui::Align::Center,
        ..Default::default()
    };
    let mut add = |text: &str, size: f32, color: Color32| {
        job.append(
            text,
            0.0,
            TextFormat::simple(FontId::proportional(size), color),
        );
    };
    add(label, 11.0, DIM);
    match item {
        Some(item) => {
            add("\n", 11.0, DIM);
            add(&item.name, 14.0, rarity_color(item.rarity));
            if !item.base.is_empty() {
                add("\n", 11.0, DIM);
                add(&item.base, 11.5, DIM);
            }
        }
        None => add("\nEmpty", 13.0, DIM.gamma_multiply(0.6)),
    }
    let button = egui::Button::new(job)
        .wrap()
        .selected(pick.is_some() && pick == *picked);
    let enabled = pick.is_some();
    let clicked = ui
        .add_enabled_ui(enabled, |ui| ui.add_sized(CELL, button).clicked())
        .inner;
    if clicked {
        *picked = pick;
    }
}

pub fn details(ui: &mut egui::Ui, item: &Item) {
    let line = |ui: &mut egui::Ui, text: RichText| {
        ui.add(egui::Label::new(text).wrap());
    };
    line(
        ui,
        RichText::new(&item.name)
            .size(18.0)
            .strong()
            .color(rarity_color(item.rarity)),
    );
    if !item.base.is_empty() {
        line(ui, RichText::new(&item.base).color(DIM));
    }
    ui.separator();
    for (label, value) in &item.properties {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{label}:")).color(DIM));
            ui.label(value);
        });
    }
    if !item.runes.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new("Sockets").strong());
        for rune in &item.runes {
            match rune {
                Some(r) => ui.label(format!("• {r}")),
                None => ui.label(RichText::new("• Empty").color(DIM)),
            };
        }
    }
    let mut last = None;
    for m in &item.mods {
        // A heading where a new kind of modifier starts; plain ones only need a line.
        if last != Some(m.kind) {
            ui.add_space(4.0);
            if last.is_some() || !item.properties.is_empty() {
                ui.separator();
            }
            let title = match m.kind {
                ModKind::Rune => "From runes",
                ModKind::Enchant => "Enchantment",
                ModKind::Implicit => "Implicit",
                ModKind::Explicit => "Modifiers",
                ModKind::Crafted => "Crafted",
                ModKind::Fractured => "Fractured",
                ModKind::Desecrated => "Desecrated",
            };
            ui.label(RichText::new(title).small().color(DIM));
            last = Some(m.kind);
        }
        line(ui, RichText::new(&m.text).color(mod_color(m.kind)));
    }
    for s in &item.states {
        ui.add_space(4.0);
        ui.label(RichText::new(s).color(Color32::from_rgb(230, 90, 80)));
    }
}

fn skills(ui: &mut egui::Ui, groups: &[SkillGroup]) {
    if groups.is_empty() {
        ui.label("This code has no skill gems in it.");
        return;
    }
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let columns = ((ui.available_width() / 330.0) as usize).clamp(1, 5);
            ui.columns(columns, |cols| {
                // The player's own gems first, then skills that come with items.
                let own = groups.iter().filter(|g| !g.granted);
                let all = own.chain(groups.iter().filter(|g| g.granted));
                for (i, g) in all.enumerate() {
                    skill_card(&mut cols[i % columns], g);
                }
            });
        });
}

fn skill_card(ui: &mut egui::Ui, g: &SkillGroup) {
    let gem_text = |gem: &Gem| {
        let mut s = format!("Level {}", gem.level);
        if gem.quality > 0 {
            s += &format!(", {}% quality", gem.quality);
        }
        s
    };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        for gem in &g.skills {
            ui.label(RichText::new(&gem.name).size(15.0).strong());
            ui.label(RichText::new(gem_text(gem)).small().color(DIM));
        }
        if g.granted {
            ui.label(RichText::new("Comes with an item").small().color(DIM));
        }
        if !g.enabled {
            ui.label(RichText::new("Turned off").small().color(ERROR));
        }
        if !g.supports.is_empty() {
            ui.separator();
        }
        for gem in &g.supports {
            ui.label(RichText::new(&gem.name).color(mod_color(ModKind::Enchant)));
        }
    });
    ui.add_space(4.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicking_an_item_shows_it() {
        let item = |slot: &str| {
            format!(
                r#"<Item id="{0}">Rarity: NORMAL
Item {0}
</Item>"#,
                slot.len()
            )
        };
        let xml = format!(
            r#"<PathOfBuilding2><Build className="Ranger" level="7"/><Items activeItemSet="1">{}{}<ItemSet id="1"><Slot name="Helmet" itemId="6"/><Slot name="Weapon 1" itemId="8"/></ItemSet></Items></PathOfBuilding2>"#,
            item("Helmet"),
            item("Weapon 1")
        );
        let c = Character::from_pob(&xml).unwrap();
        let at = |slot| Some(Pick::Gear(c.gear.iter().position(|g| g.0 == slot).unwrap()));
        let (weapon, helmet) = (at("Weapon 1"), at("Helmet"));
        let mut view = CharacterView::default();
        view.set(Some(c));
        assert!(view.picked == weapon, "starts on the weapon");

        let ctx = egui::Context::default();
        let mut frame = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run_ui(input, |ui| view.page(ui, Tab::Gear))
                .textures_delta
                .clear();
        };
        frame(vec![]);
        // The middle column of the first row.
        let pos = egui::pos2(CELL[0] * 1.5 + 20.0, CELL[1] / 2.0 + 10.0);
        for pressed in [true, false] {
            frame(vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        assert!(view.picked == helmet);
    }
}
