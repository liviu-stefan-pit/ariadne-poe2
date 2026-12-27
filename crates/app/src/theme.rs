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

/// Floating windows stay in here: under the toolbar, also when it wraps onto a second row, so they
/// never cover the button that closes them. Applies to remembered positions too.
pub fn below_toolbar(ctx: &egui::Context) -> egui::Rect {
    let r = ctx.content_rect();
    r.with_min_y((r.top() + 124.0).min(r.bottom()))
}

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

/// Give the title bar the panel colour. `SetTheme` in [`apply`] alone is not enough: when Windows
/// itself is in light mode, a settings change makes winit fall back to a light bar.
#[cfg(windows)]
pub fn dark_title_bar(cc: &eframe::CreationContext<'_>) {
    use eframe::wgpu::rwh::{HasWindowHandle as _, RawWindowHandle};

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const u32, size: u32) -> i32;
    }
    const USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const CAPTION_COLOR: u32 = 35;
    const TEXT_COLOR: u32 = 36;

    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return;
    };
    let colorref = |c: Color32| u32::from_le_bytes([c.r(), c.g(), c.b(), 0]);
    for (attr, value) in [
        (USE_IMMERSIVE_DARK_MODE, 1),
        // Windows 11 only; Windows 10 refuses these two and keeps its own dark colours.
        (CAPTION_COLOR, colorref(BG)),
        (TEXT_COLOR, colorref(TEXT)),
    ] {
        // SAFETY: `h` is this app's live window, and `value` is a u32 of the size passed.
        unsafe { DwmSetWindowAttribute(h.hwnd.get(), attr, &value, 4) };
    }
}
