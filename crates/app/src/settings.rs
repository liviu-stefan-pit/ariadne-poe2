//! Settings window (gear button).
//!
//! `node_suggestions` and `agent_off` are saved with the session (see `session.rs`).

#[derive(Default)]
pub struct Settings {
    open: bool,
    /// Optional node suggestions (package O), toggled from the toolbar. Off by default.
    pub node_suggestions: bool,
    /// Suggestions above Stats when both are open.
    pub suggestions_on_top: bool,
    /// "Allow agent control" unticked (desktop; on by default, so the off state is saved).
    pub agent_off: bool,
    confirm_fresh: bool,
}

/// What the user asked for in the Settings window.
pub enum Action {
    StartFresh,
    /// Swap with the build another Ariadne window saved.
    SwitchToOther,
}

impl Settings {
    pub fn button(&mut self, ui: &mut egui::Ui) {
        // Plain text: the default egui font has no gear glyph (drew a box).
        ui.toggle_value(&mut self.open, "Settings");
    }

    /// `extra` draws sections owned elsewhere (the agent API on desktop).
    /// `other` describes the build another Ariadne window saved, if there is one.
    pub fn window(
        &mut self,
        ctx: &egui::Context,
        other: Option<&str>,
        extra: impl FnOnce(&mut egui::Ui),
    ) -> Option<Action> {
        let mut open = self.open;
        let mut action = None;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_max_width(400.0);
                extra(ui);
                ui.separator();
                if let Some(other) = other {
                    ui.strong("Build from another window");
                    ui.label(
                        egui::RichText::new(format!(
                            "Two Ariadne windows were open with different builds. This one is \
                             kept too: {other}."
                        ))
                        .small(),
                    );
                    if ui
                        .button("Switch to that build")
                        .on_hover_text(
                            "The current build is kept here instead; switch back any time.",
                        )
                        .clicked()
                    {
                        action = Some(Action::SwitchToOther);
                    }
                    ui.separator();
                }
                if self.confirm_fresh {
                    ui.label("Reset the build, levelling order, compare target, filters, settings and view?");
                    ui.horizontal(|ui| {
                        if ui.button("Start fresh").clicked() {
                            action = Some(Action::StartFresh);
                            self.confirm_fresh = false;
                        }
                        if ui.button("Cancel").clicked() {
                            self.confirm_fresh = false;
                        }
                    });
                } else if ui
                    .button("Start fresh…")
                    .on_hover_text(
                        "Back to defaults: build, levelling order, compare target, hidden nodes, \
                         filters, settings, camera. \
                         The downloaded tree data stays.",
                    )
                    .clicked()
                {
                    self.confirm_fresh = true;
                }
            });
        self.open = open;
        action
    }
}
