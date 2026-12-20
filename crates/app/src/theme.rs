//! Global dark theme: colours, rounding and spacing only, set once at startup.
//! Nothing here runs per frame, and no custom font is embedded (startup stays
//! as fast as with egui's built-in one).

use eframe::egui::{
    self, Color32, CornerRadius, Margin, Shadow, Stroke, SystemTheme, Vec2, ViewportCommand,
};

const BG: Color32 = Color32::from_rgb(14, 16, 20); // panels, near the tree backdrop
const SURFACE: Color32 = Color32::from_rgb(24, 27, 33); // menus, popups, windows
const WIDGET: Color32 = Color32::from_rgb(33, 37, 45); // idle buttons and inputs
const WIDGET_HOVER: Color32 = Color32::from_rgb(45, 51, 61);
const WIDGET_ACTIVE: Color32 = Color32::from_rgb(56, 64, 76);
const BORDER: Color32 = Color32::from_rgb(42, 47, 56);
const TEXT: Color32 = Color32::from_rgb(214, 218, 224);
const TEXT_STRONG: Color32 = Color32::from_rgb(244, 246, 248);
/// Same family as the search highlight, `view::Colors::SEARCH` (#8FE3A8).
const ACCENT: Color32 = Color32::from_rgb(143, 227, 168);

pub fn apply(ctx: &egui::Context) {
    // Dark Windows title bar (winit maps this to DWM's immersive dark mode).
    ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.all_styles_mut(|style| {
        let r = CornerRadius::same(6);
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = SURFACE;
        v.extreme_bg_color = Color32::from_rgb(10, 12, 15); // text inputs
        v.faint_bg_color = Color32::from_rgb(20, 23, 28);
        v.window_stroke = Stroke::new(1.0, BORDER);
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(8);
        v.window_shadow = Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(110),
        };
        v.popup_shadow = v.window_shadow;
        v.hyperlink_color = ACCENT;
        v.selection.bg_fill = ACCENT.gamma_multiply(0.28);
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = BG;
        w.noninteractive.weak_bg_fill = BG;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER); // separators, frames
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.noninteractive.corner_radius = r;
        for (s, fill, fg) in [
            (&mut w.inactive, WIDGET, TEXT),
            (&mut w.hovered, WIDGET_HOVER, TEXT_STRONG),
            (&mut w.active, WIDGET_ACTIVE, TEXT_STRONG),
            (&mut w.open, WIDGET_HOVER, TEXT_STRONG),
        ] {
            s.bg_fill = fill;
            s.weak_bg_fill = fill;
            s.fg_stroke = Stroke::new(1.0, fg);
            s.corner_radius = r;
            s.expansion = 0.0;
        }
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.hovered.bg_stroke = Stroke::new(1.0, ACCENT.gamma_multiply(0.55));
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.open.bg_stroke = Stroke::new(1.0, BORDER);

        let sp = &mut style.spacing;
        sp.item_spacing = Vec2::new(8.0, 6.0);
        sp.button_padding = Vec2::new(10.0, 4.0);
        sp.menu_margin = Margin::same(6);
        sp.window_margin = Margin::same(10);
        sp.interact_size.y = 24.0;
    });
}
