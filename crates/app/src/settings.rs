//! Settings window (gear button). Everything here is opt-in and off by default.
//!
//! `node_suggestions` is saved with the session (see `session.rs`).

#[derive(Default)]
pub struct Settings {
    open: bool,
    /// Optional node suggestions (package O). Off by default.
    pub node_suggestions: bool,
    confirm_fresh: bool,
}

impl Settings {
    pub fn button(&mut self, ui: &mut egui::Ui) {
        // Plain text: the default egui font has no gear glyph (drew a box).
        ui.toggle_value(&mut self.open, "Settings");
    }

    /// `extra` draws sections owned elsewhere (the agent API on desktop).
    /// Returns true when the user confirmed "Start fresh".
    pub fn window(&mut self, ctx: &egui::Context, extra: impl FnOnce(&mut egui::Ui)) -> bool {
        let mut open = self.open;
        let mut fresh = false;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.checkbox(&mut self.node_suggestions, "Enable node suggestions")
                    .on_hover_text("Lists nodes that fit your build's themes. Off by default.");
                extra(ui);
                ui.separator();
                if self.confirm_fresh {
                    ui.label("Reset the build, hidden nodes, filters, settings and view?");
                    ui.horizontal(|ui| {
                        if ui.button("Start fresh").clicked() {
                            fresh = true;
                            self.confirm_fresh = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_fresh = false;
                        }
                    });
                } else if ui
                    .button("Start fresh…")
                    .on_hover_text(
                        "Back to defaults: build, hidden nodes, filters, settings, camera. \
                         The downloaded tree data stays.",
                    )
                    .clicked()
                {
                    self.confirm_fresh = true;
                }
            });
        self.open = open;
        fresh
    }
}
