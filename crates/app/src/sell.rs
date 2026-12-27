//! The Sell tab: items the player copied in the game with Ctrl+C, and the price an AI agent
//! (through the `get_sell_items` and `set_item_price` tools) proposes for each.
//!
//! Ariadne itself looks up no prices and never touches the game. While "Collect items" is on it
//! reads the clipboard once after each copy (GGG allows one read per key press, with the player
//! aware of it) and keeps only text that is an item. It is off at every start.

use build_codec::character::Item;
use egui::{Color32, RichText};
use serde::{Deserialize, Serialize};

use crate::character::{DIM, details, rarity_color};
use crate::command::Command;

/// More than a full stash tab and inventory.
const MAX_ITEMS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Confidence {
    High,
    Medium,
    Low,
}

/// A proposed price. Free text, as prices come in many currencies ("12 divine").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub suggested: String,
    /// Asking prices of similar items.
    #[serde(default)]
    pub similar: Vec<String>,
    pub confidence: Confidence,
    /// Why this price.
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SellItem {
    pub id: u32,
    /// Exactly what the game copied; it holds more than `item` does (modifier tiers, ranges).
    pub text: String,
    #[serde(default)]
    pub price: Option<Price>,
    /// Read from `text`.
    #[serde(skip)]
    pub item: Item,
}

#[derive(Default)]
pub struct Sell {
    items: Vec<SellItem>,
    next_id: u32,
    picked: Option<u32>,
    /// What the last copy or paste did.
    notice: String,
    /// "Clear list" was pressed once.
    clearing: bool,
    #[cfg(windows)]
    watcher: Option<clipboard::Watcher>,
}

impl Sell {
    pub fn items(&self) -> &[SellItem] {
        &self.items
    }

    /// Replace the list with a saved one.
    pub fn load(&mut self, saved: &[SellItem]) {
        self.items = saved
            .iter()
            .filter_map(|s| {
                let item = build_codec::item_text::parse(&s.text)?;
                Some(SellItem { item, ..s.clone() })
            })
            .collect();
        // Never reuse a number: an agent may still hold the old one.
        let max = self.items.iter().map(|i| i.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(max);
        self.picked = self.items.last().map(|i| i.id);
    }

    pub fn add(&mut self, text: &str) -> Result<(), String> {
        self.clearing = false;
        let text = text.trim();
        let item = build_codec::item_text::parse(text).ok_or(
            "This is not an item copied from the game (only the English game text is supported).",
        )?;
        self.notice = if let Some(old) = self.items.iter().find(|i| i.text == text) {
            self.picked = Some(old.id);
            format!("{} is already in the list", item.name)
        } else if self.items.len() >= MAX_ITEMS {
            return Err(format!("The list is full ({MAX_ITEMS} items)."));
        } else {
            self.next_id += 1;
            self.picked = Some(self.next_id);
            let name = item.name.clone();
            self.items.push(SellItem {
                id: self.next_id,
                text: text.to_owned(),
                price: None,
                item,
            });
            format!("Added {name}")
        };
        Ok(())
    }

    pub fn remove(&mut self, id: u32) -> Result<(), String> {
        let i = self.index(id)?;
        self.items.remove(i);
        self.notice.clear();
        Ok(())
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.notice.clear();
        self.clearing = false;
    }

    pub fn set_price(&mut self, id: u32, price: Price) -> Result<(), String> {
        let i = self.index(id)?;
        self.items[i].price = Some(price);
        Ok(())
    }

    fn index(&self, id: u32) -> Result<usize, String> {
        self.items
            .iter()
            .position(|i| i.id == id)
            .ok_or_else(|| format!("No item with id {id} in the sell list."))
    }

    pub fn collecting(&self) -> bool {
        #[cfg(windows)]
        return self.watcher.is_some();
        #[cfg(not(windows))]
        false
    }

    #[cfg(windows)]
    fn set_collecting(&mut self, on: bool, ctx: &egui::Context) {
        self.notice.clear();
        self.watcher = on.then(|| clipboard::Watcher::start(ctx.clone()));
    }

    /// Per frame: items copied since the last one. Without collecting this does nothing.
    pub fn poll(&mut self, cmds: &mut Vec<Command>) {
        #[cfg(windows)]
        if let Some(w) = &self.watcher {
            cmds.extend(w.items.try_iter().map(Command::AddSellItem));
        }
        #[cfg(not(windows))]
        let _ = cmds;
    }

    /// The tab name, with a mark while the clipboard is being read.
    pub fn tab_name(&self) -> String {
        let on = if self.collecting() {
            " • collecting"
        } else {
            ""
        };
        match self.items.len() {
            0 => format!("Sell{on}"),
            n => format!("Sell ({n}){on}"),
        }
    }

    pub fn page(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Command>) {
        if !ui.ctx().egui_wants_keyboard_input() {
            ui.input(|i| {
                for e in &i.events {
                    if let egui::Event::Paste(text) = e {
                        cmds.push(Command::AddSellItem(text.clone()));
                    }
                }
            });
        }
        egui::Panel::right("sell_details")
            .default_size(380.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| self.side(ui));
            });
        egui::CentralPanel::default().show(ui, |ui| {
            self.controls(ui, cmds);
            ui.separator();
            egui::ScrollArea::both()
                .auto_shrink(false)
                .show(ui, |ui| self.table(ui, cmds));
        });
    }

    fn side(&self, ui: &mut egui::Ui) {
        let Some(i) = self.items.iter().find(|i| Some(i.id) == self.picked) else {
            ui.add_space(8.0);
            ui.label(RichText::new("Click an item to see its details.").color(DIM));
            return;
        };
        details(ui, &i.item);
        if let Some(p) = &i.price {
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new(format!("Suggested price: {}", p.suggested)).strong());
            if !p.note.is_empty() {
                ui.add(egui::Label::new(&p.note).wrap());
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Command>) {
        ui.horizontal_wrapped(|ui| {
            #[cfg(windows)]
            {
                let on = self.collecting();
                let (name, tip) = if on {
                    ("Stop collecting", "Stop reading the clipboard")
                } else {
                    (
                        "Collect items",
                        "While this is on, Ariadne reads what you copy and keeps the items. \
                         Anything else you copy is ignored.",
                    )
                };
                let button = egui::Button::new(name).selected(on);
                if ui.add(button).on_hover_text(tip).clicked() {
                    self.set_collecting(!on, ui.ctx());
                }
                if on {
                    ui.label("In the game, point at an item and press Ctrl+C.");
                }
            }
            if !self.items.is_empty() {
                let name = if self.clearing {
                    "Remove all items?"
                } else {
                    "Clear list"
                };
                if ui.button(name).clicked() {
                    if self.clearing {
                        cmds.push(Command::ClearSellItems);
                    }
                    self.clearing = !self.clearing;
                }
                if self.clearing && ui.button("Keep them").clicked() {
                    self.clearing = false;
                }
            }
            if !self.notice.is_empty() {
                ui.label(RichText::new(&self.notice).color(Color32::LIGHT_GREEN));
            }
        });
    }

    fn table(&mut self, ui: &mut egui::Ui, cmds: &mut Vec<Command>) {
        if self.items.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new("Get prices for the items you want to sell").strong());
            #[cfg(windows)]
            ui.label("1. Press \"Collect items\" above.");
            #[cfg(windows)]
            ui.label(
                "2. In the game, point at each item in your inventory or stash and press Ctrl+C.",
            );
            #[cfg(not(windows))]
            ui.label("In the game, point at an item and press Ctrl+C, then press Ctrl+V here.");
            ui.label("Then ask your AI assistant, such as Claude: \"price my items\".");
            ui.add_space(8.0);
            let tip =
                "Ctrl+Alt+C copies more detail (how good each roll is), which helps with prices.";
            ui.label(RichText::new(tip).color(DIM));
            return;
        }
        let mut picked = self.picked;
        egui::Grid::new("sell")
            .num_columns(5)
            .striped(true)
            .spacing([24.0, 8.0])
            .show(ui, |ui| {
                for title in ["Item", "Suggested", "Similar items", "Sure?", ""] {
                    ui.label(RichText::new(title).color(DIM));
                }
                ui.end_row();
                for i in &self.items {
                    let name = RichText::new(&i.item.name).color(rarity_color(i.item.rarity));
                    ui.horizontal(|ui| {
                        if ui.selectable_label(picked == Some(i.id), name).clicked() {
                            picked = Some(i.id);
                        }
                        ui.label(RichText::new(&i.item.base).color(DIM));
                    });
                    if let Some(p) = &i.price {
                        ui.label(RichText::new(&p.suggested).strong());
                        ui.label(p.similar.join(", "));
                        let (text, color) = match p.confidence {
                            Confidence::High => ("High", Color32::LIGHT_GREEN),
                            Confidence::Medium => ("Medium", Color32::from_rgb(230, 200, 110)),
                            Confidence::Low => ("Low", Color32::from_rgb(230, 140, 100)),
                        };
                        ui.label(RichText::new(text).color(color));
                    } else {
                        ui.label(RichText::new("not priced yet").color(DIM));
                        ui.label("");
                        ui.label("");
                    }
                    if ui.small_button("Remove").clicked() {
                        cmds.push(Command::RemoveSellItem(i.id));
                    }
                    ui.end_row();
                }
            });
        self.picked = picked;
    }
}

#[cfg(windows)]
mod clipboard {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    /// Waits for copies on its own thread until dropped. Between copies it only asks Windows for
    /// the clipboard's change counter, which reads no content.
    pub struct Watcher {
        pub items: Receiver<String>,
        stop: Arc<AtomicBool>,
    }

    impl Watcher {
        pub fn start(ctx: egui::Context) -> Self {
            let (tx, items) = channel();
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            // What was copied before collecting started stays unread.
            let mut last = clipboard_win::raw::seq_num();
            std::thread::spawn(move || {
                while !stopped.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(60));
                    let now = clipboard_win::raw::seq_num();
                    if now == last {
                        continue;
                    }
                    last = now;
                    // Retries while another program holds the clipboard.
                    let Ok(text) = clipboard_win::get_clipboard_string() else {
                        continue;
                    };
                    if build_codec::item_text::parse(&text).is_some() {
                        if tx.send(text).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            });
            Self { items, stop }
        }
    }

    impl Drop for Watcher {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Uses the real clipboard (and puts its text back), so it only runs when asked for:
    /// `cargo test -p app collects -- --ignored`
    #[test]
    #[ignore = "writes to the real clipboard"]
    fn collects_copied_items_only_while_switched_on() {
        let before = clipboard_win::get_clipboard_string().ok();
        let copy = |text: &str| {
            clipboard_win::set_clipboard_string(text).unwrap();
            std::thread::sleep(Duration::from_millis(200));
        };
        let ring = |n: u32| {
            format!("Item Class: Rings\r\nRarity: Magic\r\nRing {n}\r\n--------\r\nItem Level: 1")
        };

        let ctx = egui::Context::default();
        let mut sell = Sell::default();
        let mut cmds = Vec::new();
        let press_button = |sell: &mut Sell, cmds: &mut Vec<Command>| {
            let pos = egui::pos2(40.0, 20.0);
            for pressed in [None, Some(true), Some(false)] {
                let mut events = vec![egui::Event::PointerMoved(pos)];
                events.extend(pressed.map(|pressed| egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }));
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 800.0),
                    )),
                    events,
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| sell.page(ui, cmds))
                    .textures_delta
                    .clear();
            }
        };

        copy(&ring(1));
        press_button(&mut sell, &mut cmds);
        assert!(sell.collecting());
        std::thread::sleep(Duration::from_millis(200));
        copy(&ring(2));
        copy("something private");
        copy(&ring(3));
        sell.poll(&mut cmds);
        press_button(&mut sell, &mut cmds);
        assert!(!sell.collecting());
        copy(&ring(4));
        sell.poll(&mut cmds);

        if let Some(text) = before {
            clipboard_win::set_clipboard_string(&text).unwrap();
        }
        let want = [2, 3].map(|n| Command::AddSellItem(ring(n)));
        assert_eq!(cmds, want);
    }
}
