//! Modal dialogs (name prompt, confirm, connect), the file preview, and toasts.
use crate::{
    app::*,
    core::{self, Entry},
    icons::icon,
    ui::{self, Kind},
};
use egui::{Align, Align2, Area, Frame, Id, Layout, Margin, Modal, Order, RichText, Stroke, Ui, vec2};

const MB: u64 = 1024 * 1024;
const MAX_IMAGE: u64 = 20 * MB; // ponytail: the whole file is decoded in memory; tile or downscale if bigger previews are needed
const MAX_TEXT: u64 = 256 * 1024;
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"];
const TEXT_EXT: &[&str] = &[
    "txt", "md", "csv", "tsv", "json", "log", "xml", "yml", "yaml", "toml", "ini", "conf", "html", "htm", "css", "js", "jsx", "ts", "tsx",
    "rs", "py", "go", "java", "c", "h", "cpp", "sh", "sql", "rb", "php", "svelte", "vue",
];

fn dialog_frame(p: &crate::theme::Palette) -> Frame {
    Frame::new().fill(p.popover).stroke(Stroke::new(1.0, p.border)).corner_radius(14).inner_margin(Margin::same(24)).shadow(egui::Shadow {
        offset: [0, 8],
        blur: 28,
        spread: 0,
        color: egui::Color32::from_black_alpha(70),
    })
}

enum Outcome {
    None,
    Close,
    Submit,
}

impl App {
    pub fn dialogs(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let mut close = false;
        let mut submit = false;
        if let Some(d) = &mut self.dialog {
            let resp = Modal::new(Id::unique("dialog")).frame(dialog_frame(&p)).show(ctx, |ui| {
                ui.set_width(if matches!(d, Dialog::Connect) { 440.0 } else { 400.0 });
                ui.spacing_mut().item_spacing.y = 10.0;
                let out = match d {
                    Dialog::Prompt { title, value, ok, error, first, .. } => {
                        ui.label(ui::strong(title.as_str()).size(18.0));
                        let te = ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).margin(Margin::symmetric(10, 8)));
                        if *first {
                            te.request_focus();
                            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), te.id) {
                                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(0),
                                    egui::text::CCursor::new(value.chars().count()),
                                )));
                                st.store(ui.ctx(), te.id);
                            }
                            *first = false;
                        }
                        if !error.is_empty() {
                            ui.label(RichText::new(error.as_str()).color(p.destructive).size(13.0));
                        }
                        let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let mut out = Outcome::None;
                        ui::right_row(ui, |ui| {
                            if ui::button(ui, &p, Kind::Primary, None, ok).clicked() || enter {
                                out = Outcome::Submit;
                            }
                            if ui::button(ui, &p, Kind::Outline, None, "Cancel").clicked() {
                                out = Outcome::Close;
                            }
                        });
                        out
                    }
                    Dialog::Confirm { title, desc, label, .. } => {
                        ui.label(ui::strong(title.as_str()).size(18.0));
                        ui.label(ui::muted(&p, desc.as_str()));
                        ui.add_space(6.0);
                        let mut out = Outcome::None;
                        ui::right_row(ui, |ui| {
                            if ui::button(ui, &p, Kind::Destructive, None, label).clicked() {
                                out = Outcome::Submit;
                            }
                            if ui::button(ui, &p, Kind::Outline, None, "Cancel").clicked() {
                                out = Outcome::Close;
                            }
                        });
                        out
                    }
                    Dialog::Connect => connect_form(ui, &p, &mut self.form, &self.presets),
                };
                match out {
                    Outcome::Close => close = true,
                    Outcome::Submit => submit = true,
                    Outcome::None => {}
                }
            });
            if resp.should_close() && !self.form.busy {
                close = true;
            }
        }
        if close {
            self.dialog = None;
        } else if submit {
            self.submit_dialog();
        }
        self.preview_modal(ctx);
    }

    fn submit_dialog(&mut self) {
        match self.dialog.take() {
            Some(Dialog::Prompt { title, value, ok, rename, .. }) => {
                let v = value.trim().to_string();
                if v.is_empty() || v.contains(['/', '\\']) || v == "." || v == ".." {
                    self.dialog =
                        Some(Dialog::Prompt { title, value, ok, error: "Enter a name without slashes.".into(), rename, first: false });
                    return;
                }
                match rename {
                    Some(e) if v != e.name => self.rename(e, v),
                    Some(_) => {}
                    None => self.create_folder(v),
                }
            }
            Some(Dialog::Confirm { action, .. }) => match action {
                ConfirmAction::Delete(items, forever) => self.delete(items, forever),
                ConfirmAction::RemoveConn(id) => {
                    let _ = core::remove_connection(&id);
                    self.conns.retain(|c| c.id != id);
                    self.ops.remove(&id);
                    self.go_home();
                }
            },
            Some(Dialog::Connect) => {
                let name_ok = !self.form.name.trim().is_empty();
                let p = &self.presets[self.form.kind];
                let missing =
                    p.fields.iter().any(|f| self.form.values.get(f.key).map(|v| v.trim().is_empty()).unwrap_or(f.value.is_empty()));
                self.dialog = Some(Dialog::Connect);
                if p.id == "gdrive" {
                    self.connect(); // the name defaults to the account's email, and connect() checks the credentials itself
                } else if !name_ok || missing {
                    self.form.error = "Fill in every field.".into();
                } else {
                    self.connect();
                }
            }
            None => {}
        }
    }

    // ---- preview ---------------------------------------------------------------------------------------------------
    pub fn open_preview(&mut self, e: Entry) {
        let ext = ext_of(&e.name);
        let Some(c) = &self.p.cur else { return };
        let id = c.id.clone();
        let (body, limit) = if IMAGE_EXT.contains(&ext.as_str()) {
            if e.size > MAX_IMAGE {
                (PreviewBody::Note(format!("Too large to preview ({}; limit {}).", fmt_size(e.size), fmt_size(MAX_IMAGE))), 0)
            } else {
                (PreviewBody::Loading, e.size)
            }
        } else if TEXT_EXT.contains(&ext.as_str()) {
            if e.size == 0 { (PreviewBody::Note("Empty file.".into()), 0) } else { (PreviewBody::Loading, e.size.min(MAX_TEXT)) }
        } else if matches!(kind_of(&e.name), "video" | "audio") || ext == "pdf" {
            (PreviewBody::External, 0)
        } else {
            (PreviewBody::Note("No preview for this file type.".into()), 0)
        };
        let loading = matches!(body, PreviewBody::Loading);
        self.preview = Some(PreviewState { entry: e.clone(), body });
        if !loading {
            return;
        }
        let Ok((op, _)) = self.op_pub(&id) else {
            return;
        };
        let (sink, path) = (self.sink(), e.path.clone());
        self.rt.spawn(async move {
            let res = core::read_file(&op, &path, limit).await;
            sink.send(Msg::Preview { path, res });
        });
    }

    pub fn preview_loaded(&mut self, path: &str, res: Result<Vec<u8>, String>) {
        let Some(pv) = &mut self.preview else { return };
        if pv.entry.path != path {
            return;
        }
        pv.body = match res {
            Err(e) => PreviewBody::Note(e),
            Ok(bytes) if IMAGE_EXT.contains(&ext_of(&pv.entry.name).as_str()) => PreviewBody::Image(bytes.into()),
            Ok(bytes) => {
                let mut s = String::from_utf8_lossy(&bytes).into_owned();
                if pv.entry.size > MAX_TEXT {
                    s.push_str(&format!("\n\n… showing the first {} of {}", fmt_size(MAX_TEXT), fmt_size(pv.entry.size)));
                }
                PreviewBody::Text(s)
            }
        };
    }

    fn preview_modal(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let Some(pv) = &self.preview else { return };
        let (name, meta, uri) = (pv.entry.name.clone(), fmt_size(pv.entry.size), format!("bytes://preview/{}", pv.entry.path));
        let screen = ctx.content_rect();
        let (w, h) = ((screen.width() * 0.94).min(960.0), (screen.height() * 0.9).min(736.0));
        let mut external: Option<Entry> = None;
        let mut close = false;
        let resp = Modal::new(Id::unique("preview")).frame(dialog_frame(&p)).show(ctx, |ui| {
            ui.set_width(w - 48.0);
            ui.set_height(h - 48.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(ui::strong(&name).size(18.0)).truncate());
                    ui.label(ui::muted(&p, meta));
                });
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    if ui::icon_button(ui, &p, Kind::Ghost, "x", "Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            let avail = ui.available_size();
            Frame::new().fill(p.muted).corner_radius(10).show(ui, |ui| {
                ui.set_min_size(avail - vec2(0.0, 2.0));
                ui.set_max_size(avail);
                match &self.preview.as_ref().unwrap().body {
                    PreviewBody::Loading => note(ui, &p, "Loading…"),
                    PreviewBody::Note(t) => note(ui, &p, t),
                    PreviewBody::Image(bytes) => {
                        ui.centered_and_justified(|ui| {
                            ui.add(
                                egui::Image::from_bytes(uri.clone(), egui::load::Bytes::from(bytes.clone()))
                                    .max_size(avail)
                                    .shrink_to_fit(),
                            );
                        });
                    }
                    PreviewBody::Text(t) => {
                        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                            Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
                                ui.add(egui::Label::new(RichText::new(t).monospace().color(p.foreground)).selectable(true));
                            });
                        });
                    }
                    PreviewBody::External => {
                        ui.vertical_centered(|ui| {
                            ui.add_space(avail.y / 2.0 - 40.0);
                            ui.label(ui::muted(&p, "Videos, audio and PDFs open in your default app."));
                            if ui::button(ui, &p, Kind::Primary, Some("eye"), "Open with default app").clicked() {
                                external = Some(self.preview.as_ref().unwrap().entry.clone());
                            }
                        });
                    }
                }
            });
        });
        if resp.should_close() || close {
            ctx.forget_image(&uri);
            self.preview = None;
        }
        if let Some(e) = external {
            self.preview = None;
            self.open_external(e);
        }
    }

    // ---- toasts ----------------------------------------------------------------------------------------------------
    pub fn toasts_view(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        if self.toasts.is_empty() {
            return;
        }
        let mut cancel: Option<u64> = None;
        Area::new(Id::unique("toasts")).order(Order::Tooltip).anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -16.0)).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for t in &self.toasts {
                Frame::new()
                    .fill(p.popover)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(10)
                    .inner_margin(Margin::same(14))
                    .shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: egui::Color32::from_black_alpha(60) })
                    .show(ui, |ui| {
                        ui.set_width(330.0);
                        ui.horizontal_top(|ui| {
                            let c = warn_color(&p, t.kind);
                            match t.kind {
                                ToastKind::Loading => {
                                    ui.add(egui::Spinner::new().size(18.0).color(c));
                                }
                                k => {
                                    let name = match k {
                                        ToastKind::Success => "circle-check",
                                        ToastKind::Warning => "triangle-alert",
                                        ToastKind::Error => "circle-alert",
                                        _ => "info",
                                    };
                                    ui.add(icon(name, 18.0, c));
                                }
                            }
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.label(ui::strong(&t.title));
                                if !t.desc.is_empty() {
                                    ui.label(RichText::new(&t.desc).size(13.0).color(p.muted_fg));
                                }
                                if t.cancellable && ui::button(ui, &p, Kind::Outline, None, "Cancel").clicked() {
                                    cancel = Some(t.id);
                                }
                            });
                        });
                    });
            }
        });
        if let Some(id) = cancel {
            if let Some(job) = self.jobs.get(&id) {
                job.store(true, std::sync::atomic::Ordering::Relaxed);
            } else {
                self.cancelled.insert(id);
                core::cancel_transfer();
            }
        }
    }
}

fn note(ui: &mut Ui, p: &crate::theme::Palette, text: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.label(ui::muted(p, text));
    });
}

fn connect_form(ui: &mut Ui, p: &crate::theme::Palette, form: &mut ConnectForm, presets: &[Preset]) -> Outcome {
    ui.label(ui::strong("Connect storage").size(18.0));
    ui.label(ui::muted(p, "Keys are saved in your operating system's keychain."));
    ui.add_space(4.0);
    ui.label(RichText::new("Provider").size(12.0).color(p.muted_fg));
    let before = form.kind;
    egui::ComboBox::from_id_salt("provider").height(280.0).selected_text(presets[form.kind].label).width(ui.available_width()).show_ui(
        ui,
        |ui| {
            for (i, pr) in presets.iter().enumerate() {
                ui.selectable_value(&mut form.kind, i, pr.label);
            }
        },
    );
    if form.kind != before {
        form.values.clear();
    }
    let google = presets[form.kind].id == "gdrive";
    ui::field(ui, p, "Name", &mut form.name, if google { "Defaults to the account's email" } else { "" }, ui.available_width(), false);
    if google && form.has_google {
        ui.label(ui::muted(p, "Using your saved Google credentials. You pick the account in your browser."));
        if ui::button(ui, p, Kind::Ghost, None, "Use different credentials").clicked() {
            form.has_google = false;
        }
    } else {
        if google {
            ui.label(ui::muted(p, "Saved once, then reused for every Google account. Create an OAuth client of type “Desktop app” in Google Cloud Console and enable the Drive API."));
        }
        for f in &presets[form.kind].fields {
            let v = form.values.entry(f.key.to_string()).or_insert_with(|| f.value.to_string());
            ui::field(ui, p, f.label, v, f.hint, ui.available_width(), f.secret);
        }
    }
    if !form.error.is_empty() {
        ui.label(RichText::new(&form.error).color(p.destructive).size(13.0));
    }
    let mut out = Outcome::None;
    ui.add_space(6.0);
    ui::right_row(ui, |ui| {
        ui.add_enabled_ui(!form.busy, |ui| {
            let label = match (form.busy, google) {
                (true, true) => "Waiting for browser…",
                (true, false) => "Connecting…",
                (false, true) => "Sign in with Google",
                (false, false) => "Connect",
            };
            if ui::button(ui, p, Kind::Primary, None, label).clicked() {
                out = Outcome::Submit;
            }
            if ui::button(ui, p, Kind::Outline, None, "Cancel").clicked() {
                out = Outcome::Close;
            }
        });
    });
    out
}
