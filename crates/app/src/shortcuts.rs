//! Shortcuts window (F1 or the "?" button). One const table lists every control;
//! add new shortcuts here.

/// (section, [(keys, what it does)])
pub const SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "Tree",
        &[
            ("Left-click a node", "Allocate it (and the path to it)"),
            (
                "Right-click a node",
                "Open the node menu: allocate, refund, attribute, hide",
            ),
            ("Drag", "Pan the view"),
            ("Mouse wheel / pinch", "Zoom at the cursor"),
            ("Fit button", "Fit the whole tree in view"),
        ],
    ),
    (
        "Search",
        &[
            ("Ctrl+F", "Focus the search box"),
            ("Typing", "Highlights matches; the view does not move"),
            ("Enter / Down", "Jump to the next match"),
            ("Shift+Enter / Up", "Jump to the previous match"),
            ("Esc", "Clear the search"),
        ],
    ),
    (
        "Hiding",
        &[
            ("Alt+click", "Hide or unhide a node"),
            ("Alt+Shift+click", "Hide or unhide a node's whole group"),
            ("H", "Show or hide ghosts of hidden nodes"),
            ("Right-click a ghost", "Unhide node / group"),
        ],
    ),
    (
        "Build",
        &[
            ("Reset button", "Clear the tree (one step can be undone)"),
            ("Ctrl+Z", "Undo the last Reset"),
            (
                "Settings > Start fresh",
                "Defaults for build, filters, settings, camera",
            ),
        ],
    ),
    (
        "Panels",
        &[
            (
                "Drag a panel title",
                "Swap Stats and Suggestions (or use the arrow)",
            ),
            ("Drag the divider", "Change how tall each panel is"),
        ],
    ),
    ("Help", &[("F1", "Show or close this window")]),
];

#[derive(Default)]
pub struct Shortcuts {
    pub open: bool,
}

impl Shortcuts {
    pub fn button(&mut self, ui: &mut egui::Ui) {
        ui.toggle_value(&mut self.open, "Shortcuts (F1)")
            .on_hover_text("Mouse and keyboard controls (F1)");
    }

    pub fn window(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
            self.open = !self.open;
        }
        let mut open = self.open;
        egui::Window::new("Shortcuts")
            .open(&mut open)
            .constrain_to(crate::theme::below_toolbar(ctx))
            .collapsible(false)
            .resizable(false)
            // The list is taller than a small app window.
            .vscroll(true)
            .show(ctx, |ui| {
                for (title, rows) in SECTIONS {
                    ui.strong(*title);
                    egui::Grid::new(*title).num_columns(2).show(ui, |ui| {
                        for (keys, what) in *rows {
                            ui.monospace(*keys);
                            ui.label(*what);
                            ui.end_row();
                        }
                    });
                    ui.add_space(4.0);
                }
            });
        self.open = open;
    }
}
