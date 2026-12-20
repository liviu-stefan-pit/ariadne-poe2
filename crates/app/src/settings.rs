//! Settings window (gear button). Everything here is opt-in and off by default.
//!
//! TODO: persist across runs once eframe's `persistence` feature is enabled
//! (derive serde on [`Settings`] and save/load it through `eframe::Storage`).

#[derive(Default)]
pub struct Settings {
    open: bool,
    /// Optional node suggestions (package O). Off by default.
    pub node_suggestions: bool,
}

impl Settings {
    pub fn button(&mut self, ui: &mut egui::Ui) {
        // Plain text: the default egui font has no gear glyph (drew a box).
        ui.toggle_value(&mut self.open, "Settings");
    }

    pub fn window(&mut self, ctx: &egui::Context) {
        let mut open = self.open;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.checkbox(&mut self.node_suggestions, "Enable node suggestions")
                    .on_hover_text("Lists nodes that fit your build's themes. Off by default.");
            });
        self.open = open;
    }
}
