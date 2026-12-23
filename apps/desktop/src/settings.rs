//! Settings page: how the card view looks.
use crate::{app::*, cards, core, local::shell, theme::Palette, ui, update::State};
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
                    ui.label(ui::muted(&p, "How folders and files are laid out."));
                    ui.add_space(4.0);
                    row(ui, &p, "Layout", "List is compact, cards show thumbnails.", |ui| {
                        ui.selectable_value(&mut self.settings.cards, true, "Cards");
                        ui.selectable_value(&mut self.settings.cards, false, "List");
                    });
                    row(ui, &p, "Card size", "Width of a card in card view.", |ui| {
                        ui.spacing_mut().slider_width = 200.0;
                        ui.add(Slider::new(&mut self.settings.card_w, 80.0..=260.0).suffix(" px"));
                    });
                    row(ui, &p, "Hover lift", "How far a card rises under the pointer.", |ui| {
                        ui.spacing_mut().slider_width = 200.0;
                        ui.add(Slider::new(&mut self.settings.lift, 0.0..=80.0).suffix(" px"));
                    });
                    row(ui, &p, "Folder color", "Tint of folder icons.", |ui| {
                        if ui::button(ui, &p, ui::Kind::Ghost, None, "Reset").clicked() {
                            self.settings = Settings { cards: self.settings.cards, ..Settings::default() };
                        }
                        ui.color_edit_button_srgb(&mut self.settings.folder);
                    });
                    ui.add_space(4.0);
                    ui.separator();
                    ui.label(ui::muted(&p, "Preview"));
                    cards::paint_sample(ui, &p, &self.settings);
                });
                ui.add_space(16.0);
                card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(ui::strong("Device transfer").size(16.0));
                    row(ui, &p, "Receive folder", &self.receive_dir().display().to_string(), |ui| {
                        if ui::button(ui, &p, ui::Kind::Outline, Some("folder"), "Change…").clicked()
                            && let Some(d) = rfd::FileDialog::new().pick_folder()
                        {
                            self.settings.receive = d.display().to_string();
                            if let Some(b) = &self.dev.backend {
                                b.set_download_dir(d);
                            }
                        }
                    });
                });
                ui.add_space(16.0);
                card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(ui::strong("Updates").size(16.0));
                    let (hint, label, rel) = match &self.upd {
                        State::Available(r) => (
                            format!("Version {} is available.", r.version),
                            if cfg!(windows) { "Update now" } else { "Download" },
                            Some(r.clone()),
                        ),
                        State::Installing => ("Installing, Ztorage will restart…".into(), "", None),
                        State::Checking => ("Checking…".into(), "", None),
                        State::UpToDate => ("You have the latest version.".into(), "Check again", None),
                        State::Idle => ("Looks for a newer release on GitHub.".into(), "Check for updates", None),
                    };
                    row(ui, &p, &format!("Ztorage {}", crate::update::VERSION), &hint, |ui| {
                        if !label.is_empty() && ui::button(ui, &p, ui::Kind::Outline, None, label).clicked() {
                            match rel {
                                Some(r) => self.install_update(r),
                                None => self.check_updates(true),
                            }
                        }
                    });
                });
                if cfg!(windows) {
                    ui.add_space(16.0);
                    card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(ui::strong("Windows").size(16.0));
                        let mut on = *self.default_handler.get_or_insert_with(shell::is_default_folder_handler);
                        if ui.checkbox(&mut on, "Open folders with Ztorage").changed() {
                            if let Err(e) = shell::set_default_folder_handler(on) {
                                self.toast(ToastKind::Error, "Couldn't change the setting", e);
                            }
                            self.default_handler = None;
                        }
                        ui.label(ui::muted(&p, "Folders and drives you double-click open here (for your user account only)."));
                    });
                }
            });
        });
        let s = &self.settings;
        let changed = s.cards != before.cards
            || s.card_w != before.card_w
            || s.lift != before.lift
            || s.folder != before.folder
            || s.receive != before.receive;
        if (changed && !ui.input(|i| i.pointer.any_down())) || ui.input(|i| i.pointer.any_released()) {
            core::save_settings(&self.settings);
        }
    }
}

/// One settings line: title and hint on the left, the control on the right.
fn row(ui: &mut Ui, p: &Palette, title: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    ui.separator();
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(ui::strong(title).size(14.0));
            ui.label(ui::muted(p, hint));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
    });
}
