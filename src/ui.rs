//! Small widgets that give egui the look of the old interface: button variants, labelled fields, badges.
use crate::{icons::icon, theme::Palette};
use egui::{Align2, Button, CornerRadius, FontId, Margin, Response, RichText, Sense, Stroke, TextEdit, Ui, Vec2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Primary,
    Outline,
    Ghost,
    Destructive,
}

/// Button with an optional Hugeicon in front of the label.
pub fn button(ui: &mut Ui, p: &Palette, kind: Kind, ico: Option<&str>, label: &str) -> Response {
    let fg = match kind {
        Kind::Primary => p.primary_fg,
        Kind::Destructive => p.destructive_fg,
        _ => p.foreground,
    };
    let text = RichText::new(label).color(fg);
    let mut b = match ico {
        Some(i) => Button::image_and_text(icon(i, 16.0, fg), text),
        None => Button::new(text),
    };
    b = styled(b, p, kind);
    ui.add(b).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn styled<'a>(b: Button<'a>, p: &Palette, kind: Kind) -> Button<'a> {
    let b = b.corner_radius(CornerRadius::same(8)).min_size(vec2(0.0, 36.0));
    match kind {
        Kind::Primary => b.fill(p.primary).stroke(Stroke::NONE),
        Kind::Destructive => b.fill(p.destructive).stroke(Stroke::NONE),
        Kind::Outline => b,
        Kind::Ghost => b.frame_when_inactive(false),
    }
}

/// Square icon-only button (the accessible name goes in the tooltip).
pub fn icon_button(ui: &mut Ui, p: &Palette, kind: Kind, ico: &str, tip: &str) -> Response {
    let fg = if kind == Kind::Primary { p.primary_fg } else { p.foreground };
    let b = styled(Button::image(icon(ico, 16.0, fg)).min_size(Vec2::splat(34.0)), p, kind);
    ui.add(b).on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Label above a single-line input, as in the filter row.
pub fn field(ui: &mut Ui, p: &Palette, label: &str, text: &mut String, hint: &str, width: f32, password: bool) -> Response {
    let mut r = None;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.label(RichText::new(label).size(12.0).color(p.muted_fg));
        r = Some(
            ui.add(
                TextEdit::singleline(text)
                    .hint_text(RichText::new(hint).color(p.muted_fg))
                    .desired_width(width)
                    .password(password)
                    .margin(Margin::symmetric(10, 8))
                    .font(FontId::proportional(14.0)),
            ),
        );
    });
    r.unwrap()
}

/// Small rounded status chip ("3 selected").
pub fn badge(ui: &mut Ui, p: &Palette, text: &str) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(12.0), p.foreground);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(16.0, 8.0), Sense::hover());
    ui.painter().rect_filled(rect, 999.0, p.secondary);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(12.0), p.foreground);
}

/// Keyboard hint like "Ctrl K".
pub fn kbd(ui: &mut Ui, p: &Palette, text: &str) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(11.0), p.muted_fg);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(12.0, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 5.0, p.muted);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(11.0), p.muted_fg);
}

pub fn muted(p: &Palette, text: impl Into<String>) -> RichText {
    RichText::new(text.into()).color(p.muted_fg)
}

pub fn strong(text: impl Into<String>) -> RichText {
    RichText::new(text.into()).family(crate::theme::semibold())
}

/// Right-aligned button row at the bottom of a dialog (fixed height, so the row does not claim the whole dialog).
pub fn right_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), egui::Layout::right_to_left(egui::Align::Center), add);
}
