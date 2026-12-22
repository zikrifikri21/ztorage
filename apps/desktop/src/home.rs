//! Overview page: your connected storage as cards.
use crate::{
    app::*,
    explorer::is_pc,
    icons::icon,
    ui::{self, Kind},
};
use egui::{Align, FontId, Frame, Layout, Margin, RichText, ScrollArea, Sense, Ui, Vec2, pos2, vec2};

impl App {
    /// A split panel with no storage open yet: just pick one.
    pub fn pane_home(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut open = None;
        Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(ui::strong("Choose a storage").size(16.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.close_button(ui));
            });
            ui.add_space(6.0);
            ScrollArea::vertical().show(ui, |ui| {
                for c in &self.conns {
                    if ui::button(ui, &p, Kind::Outline, Some(storage_icon(c)), &c.name).clicked() {
                        open = Some(c.id.clone());
                    }
                }
                if self.conns.is_empty() {
                    ui.label(ui::muted(&p, "No storage connected yet."));
                }
            });
        });
        if let Some(id) = open {
            self.browse(&id, "/");
        }
    }

    pub fn home_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(PAGE_PAD as i8)).show(ui, |ui| {
                ui.set_max_width(ui.available_width().min(1232.0));
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new("Your storage").font(FontId::new(24.0, crate::theme::semibold())));
                        ui.label(ui::muted(&p, "This computer and your cloud storage in one place."));
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if ui::button(ui, &p, Kind::Primary, Some("plus"), "Connect storage").clicked() {
                            self.open_connect();
                        }
                    });
                });
                ui.add_space(12.0);
                let gap = 16.0;
                let cols = (((ui.available_width() + gap) / (272.0 + gap)).floor() as usize).max(1);
                let w = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;
                let mut open = None;
                let mut remove = None;
                let (pc, saved): (Vec<_>, Vec<_>) = self.conns.iter().cloned().partition(|c| is_pc(&c.id));
                if !pc.is_empty() {
                    ui.label(ui::strong("This PC").size(16.0));
                }
                let rows = pc.chunks(cols).map(|r| (false, r)).chain(saved.chunks(cols).map(|r| (true, r)));
                let mut heading = false;
                for (cloud, row) in rows {
                    if cloud && !heading {
                        heading = true;
                        ui.add_space(8.0);
                        ui.label(ui::strong("Connected storage").size(16.0));
                    }
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for c in row {
                            let label = match c.kind.as_str() {
                                "pc-folder" => "Folder".to_string(),
                                "pc-drive" | "pc-other" => match self.free.get(&c.id) {
                                    Some(&(free, total)) => format!("{} free of {}", fmt_size(free), fmt_size(total)),
                                    None => "Drive".to_string(),
                                },
                                kind => self.presets.iter().find(|x| x.id == kind).map(|x| x.label).unwrap_or("").to_string(),
                            };
                            ui.allocate_ui(vec2(w, 0.0), |ui| {
                                // The drag area is registered BEFORE the card content so the buttons inside sit on top of it
                                // (registered after, it swallowed their clicks); it uses last frame's card rect.
                                let key = ui.scope_id().with(("home_card", &c.id));
                                let prev: Option<egui::Rect> = ui.data(|d| d.get_temp(key));
                                let d = prev.map(|r| ui.interact(r, key, Sense::drag()));
                                let fr = card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(w - 42.0);
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.set_width(w - 42.0 - 52.0);
                                                ui.spacing_mut().item_spacing.y = 4.0;
                                                ui.add(egui::Label::new(ui::strong(&c.name).size(16.0)).truncate());
                                                ui.label(ui::muted(&p, label.as_str()));
                                            });
                                            let (r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                                            ui.painter().circle_filled(r.center(), 18.0, p.muted);
                                            ui.put(
                                                egui::Rect::from_center_size(r.center(), Vec2::splat(20.0)),
                                                crate::icons::icon("grip", 20.0, p.foreground),
                                            );
                                        });
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if ui::button(ui, &p, Kind::Outline, None, "Browse files").clicked() {
                                                open = Some(c.id.clone());
                                            }
                                            if cloud
                                                && ui::icon_button(ui, &p, Kind::Ghost, "trash-2", &format!("Remove {}", c.name)).clicked()
                                            {
                                                remove = Some(c.clone());
                                            }
                                        });
                                    });
                                });
                                ui.data_mut(|d| d.insert_temp(key, fr.response.rect));
                                // drag the card to split; right-click for the menu
                                if d.as_ref().is_some_and(|d| d.hovered())
                                    && self.card_drag.is_none()
                                    && ui.ctx().output(|o| o.cursor_icon) == egui::CursorIcon::Default
                                {
                                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                                }
                                if self.card_drag.as_deref() == Some(c.id.as_str()) {
                                    // the card being carried stays behind as a faded slot
                                    let k = ui.ctx().animate_bool_with_time(key.with("lift"), true, 0.15);
                                    ui.painter().rect_filled(fr.response.rect, 12.0, p.background.gamma_multiply(0.55 * k));
                                }
                                if d.is_some_and(|d| crate::split::drag_moved(&d)) {
                                    self.card_drag.get_or_insert_with(|| c.id.clone());
                                }
                                if let Some(pos) = ui.input(|i| {
                                    i.pointer.button_clicked(egui::PointerButton::Secondary).then(|| i.pointer.interact_pos()).flatten()
                                }) && fr.response.rect.contains(pos)
                                {
                                    self.card_menu = Some((c.id.clone(), pos));
                                }
                            });
                        }
                    });
                }
                if let Some(id) = open {
                    self.browse(&id, "/");
                }
                if saved.is_empty() {
                    ui.add_space(8.0);
                    self.empty_state(ui);
                }
                if let Some(c) = remove {
                    self.dialog = Some(Dialog::Confirm {
                        title: format!("Remove “{}”?", c.name),
                        desc: "Your files stay where they are; only the saved connection and its keys are deleted.".into(),
                        label: "Remove".into(),
                        action: ConfirmAction::RemoveConn(c.id),
                    });
                }
            });
        });
    }

    /// Right-click menu of a storage card in Overview.
    pub fn card_menu_view(&mut self, ctx: &egui::Context) {
        let Some((id, pos)) = self.card_menu.clone() else { return };
        let (mut pick, mut close) = (0, false);
        let area = egui::Area::new(egui::Id::unique("card_menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(190.0);
                if ui.add(egui::Button::new("Open").frame(false).min_size(vec2(190.0, 28.0))).clicked() {
                    pick = 1;
                }
                let can = self.panes.len() < MAX_PANES;
                if ui.add_enabled(can, egui::Button::new("Open in split panel").frame(false).min_size(vec2(190.0, 28.0))).clicked() {
                    pick = 2;
                }
            });
        });
        if ctx.input(|i| i.pointer.any_pressed()) && !area.response.contains_pointer() || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        match pick {
            1 => self.open_in(self.active, &id),
            2 => self.open_in_new_panel(&id),
            _ => {}
        }
        if pick > 0 || close {
            self.card_menu = None;
        }
    }

    fn empty_state(&mut self, ui: &mut Ui) {
        let p = self.palette;
        card_frame(&p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                let (r, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                ui.painter().rect_filled(r, 12.0, p.muted);
                icon("cloud-server", 24.0, p.muted_fg).paint_at(ui, egui::Rect::from_center_size(r.center(), Vec2::splat(24.0)));
                ui.label(ui::strong("No storage connected yet").size(16.0));
                ui.label(ui::muted(&p, "Connect S3, DigitalOcean Spaces, Google Drive, Dropbox or a local folder."));
                ui.add_space(4.0);
                if ui::button(ui, &p, Kind::Primary, None, "Connect storage").clicked() {
                    self.open_connect();
                }
                ui.add_space(40.0);
            });
        });
        let _ = pos2(0.0, 0.0);
    }
}
