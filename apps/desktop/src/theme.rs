//! Colors, fonts and egui styling. Brand blue comes from the logo (#13ABF6); it is only used for graphics because it
//! is 2.57:1 on white. Text, buttons and links use darker/lighter shades of the same hue that pass WCAG 2.2 AA,
//! which `cargo test` verifies (see `palette_meets_wcag_aa`).
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub card: Color32,
    pub popover: Color32,
    pub foreground: Color32,
    pub secondary: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub sidebar: Color32,
    pub border: Color32,
    pub primary: Color32,
    pub primary_fg: Color32,
    pub muted_fg: Color32,
    pub control: Color32,
    pub destructive: Color32,
    pub destructive_fg: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub dark: bool,
}

const fn hex(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

pub const LIGHT: Palette = Palette {
    background: hex(0xFFFFFF),
    card: hex(0xFFFFFF),
    popover: hex(0xFFFFFF),
    foreground: hex(0x0E1B25),
    secondary: hex(0xE9F5FB),
    muted: hex(0xF1F6F8),
    accent: hex(0xD9F0FC),
    sidebar: hex(0xF4F8FA),
    border: hex(0xD9E3E8),
    primary: hex(0x046CA4),
    primary_fg: hex(0xFFFFFF),
    muted_fg: hex(0x536A77),
    control: hex(0x748D9A),
    destructive: hex(0xC91D2B),
    destructive_fg: hex(0xFFFFFF),
    success: hex(0x0D7541),
    warning: hex(0x945900),
    dark: false,
};

pub const DARK: Palette = Palette {
    background: hex(0x09131B),
    card: hex(0x0E1B25),
    popover: hex(0x11202C),
    foreground: hex(0xEBF4FA),
    secondary: hex(0x1E303E),
    muted: hex(0x192834),
    accent: hex(0x1F4051),
    sidebar: hex(0x0B1822),
    border: hex(0x243542),
    primary: hex(0x38B6FA),
    primary_fg: hex(0x05111A),
    muted_fg: hex(0x9CAFBA),
    control: hex(0x637883),
    destructive: hex(0xFF8A93),
    destructive_fg: hex(0x1D0709),
    success: hex(0x23C574),
    warning: hex(0xEA9E06),
    dark: true,
};

pub fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

pub const SEMIBOLD: &str = "semibold";

pub fn semibold() -> FontFamily {
    FontFamily::Name(SEMIBOLD.into())
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut f = FontDefinitions::default();
    f.font_data.insert("jakarta".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/PlusJakartaSans-Regular.ttf"))));
    f.font_data
        .insert("jakarta-semibold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/PlusJakartaSans-SemiBold.ttf"))));
    // Plus Jakarta Sans first; egui's bundled fonts stay behind it for symbols and anything the subset lacks.
    f.families.entry(FontFamily::Proportional).or_default().insert(0, "jakarta".into());
    let mut semi = vec!["jakarta-semibold".to_string()];
    semi.extend(f.families.get(&FontFamily::Proportional).cloned().unwrap_or_default().into_iter().skip(1));
    f.families.insert(semibold(), semi);
    ctx.set_fonts(f);
}

pub fn apply(ctx: &egui::Context, p: &Palette) {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    let r = CornerRadius::same(8);
    v.panel_fill = p.background;
    v.window_fill = p.popover;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = p.background; // text inputs
    v.faint_bg_color = p.muted;
    v.hyperlink_color = p.primary;
    v.selection.bg_fill = p.accent;
    v.selection.stroke = Stroke::new(1.0, p.primary);
    v.override_text_color = Some(p.foreground);
    v.error_fg_color = p.destructive;
    v.warn_fg_color = p.warning;
    v.window_shadow.color = Color32::from_black_alpha(if p.dark { 120 } else { 40 });
    v.popup_shadow.color = v.window_shadow.color;

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.card;
    w.noninteractive.weak_bg_fill = p.card;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.foreground);
    for (s, fill) in [(&mut w.inactive, p.card), (&mut w.hovered, p.accent), (&mut w.active, p.accent), (&mut w.open, p.accent)] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::new(1.0, p.control);
        s.fg_stroke = Stroke::new(1.0, p.foreground);
        s.corner_radius = r;
    }
    w.noninteractive.corner_radius = r;
    w.hovered.bg_stroke = Stroke::new(1.0, p.primary);
    w.active.bg_stroke = Stroke::new(1.5, p.primary);
    let theme = if p.dark { egui::Theme::Dark } else { egui::Theme::Light };
    ctx.set_theme(theme); // pin the theme so the OS setting cannot swap our visuals back
    ctx.set_visuals_of(theme, v);

    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, FontId::new(24.0, semibold())),
            (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(12.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(12.5, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(14.0, 7.0);
        s.spacing.interact_size.y = 34.0;
        s.spacing.scroll.bar_width = 8.0;
        s.spacing.scroll.floating = true;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lum(c: Color32) -> f64 {
        let f = |v: u8| {
            let s = v as f64 / 255.0;
            if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    fn ratio(a: Color32, b: Color32) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn palette_meets_wcag_aa() {
        for p in [LIGHT, DARK] {
            let text = [
                (p.foreground, p.background),
                (p.foreground, p.card),
                (p.foreground, p.sidebar),
                (p.foreground, p.muted),
                (p.foreground, p.accent),
                (p.primary, p.background),
                (p.primary, p.card),
                (p.primary_fg, p.primary),
                (p.muted_fg, p.background),
                (p.muted_fg, p.card),
                (p.muted_fg, p.sidebar),
                (p.muted_fg, p.muted),
                (p.muted_fg, p.accent),
                (p.destructive, p.background),
                (p.destructive_fg, p.destructive),
                (p.success, p.background),
                (p.warning, p.background),
            ];
            for (fg, bg) in text {
                assert!(ratio(fg, bg) >= 4.5, "text {fg:?} on {bg:?} = {:.2}", ratio(fg, bg));
            }
            // borders of inputs/checkboxes and the focus ring must reach 3:1 (WCAG 1.4.11)
            for (fg, bg) in [(p.control, p.background), (p.control, p.card), (p.primary, p.background)] {
                assert!(ratio(fg, bg) >= 3.0, "ui {fg:?} on {bg:?} = {:.2}", ratio(fg, bg));
            }
        }
    }
}
