//! Settings page: how the card view looks.
use crate::{app::*, cards, core, ui};
use egui::{Frame, Margin, RichText, ScrollArea, Slider, Ui};

impl App {
    pub fn settings_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let before = self.settings.clone();
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(PAGE_PAD as i8)).show(ui, |ui| {
                ui.set_max_width(640.0);
                ui.label(RichText::new("Settings").size(24.0).font(egui::FontId::new(24.0, crate::theme::semibold())));
                ui.label(ui::muted(&p, "Changes are saved automatically."));
                ui.add_space(16.0);
                card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 12.0;
                    ui.label(ui::strong("File view").size(16.0));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.settings.cards, false, "List");
                        ui.selectable_value(&mut self.settings.cards, true, "Cards");
                    });
                    ui.add_space(4.0);
                    ui.label(ui::strong("Card size").size(14.0));
                    ui.add(Slider::new(&mut self.settings.card_w, 140.0..=260.0).suffix(" px"));
                    ui.label(ui::strong("Hover lift").size(14.0));
                    ui.add(Slider::new(&mut self.settings.lift, 0.0..=45.0).suffix(" px"));
                    ui.label(ui::strong("Folder color").size(14.0));
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgb(&mut self.settings.folder);
                        if ui::button(ui, &p, ui::Kind::Ghost, None, "Reset").clicked() {
                            self.settings = Settings { cards: self.settings.cards, ..Settings::default() };
                        }
                    });
                    ui.add_space(8.0);
                    cards::paint_sample(ui, &p, &self.settings);
                });
            });
        });
        let s = &self.settings;
        let changed = s.cards != before.cards || s.card_w != before.card_w || s.lift != before.lift || s.folder != before.folder;
        if (changed && !ui.input(|i| i.pointer.any_down())) || ui.input(|i| i.pointer.any_released()) {
            core::save_settings(&self.settings);
        }
    }
}
