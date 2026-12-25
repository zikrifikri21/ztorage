//! Devices page: pair phones and other computers, send files over the local network, receive with consent.
//! The transfer engine (`ztorage-link`) sits behind `Backend`, so the page compiles and its helpers are testable without it.
use crate::{app::*, ui};
use egui::{Align2, Color32, FontId, Frame, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, vec2};
use std::{
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Device {
    pub fp: String,
    pub name: String,
    pub online: bool,
}

/// Mirror of the link engine's events.
pub enum Ev {
    Offered { id: u64, from: String, files: Vec<String>, total: u64 },
    Progress { done: u64, total: u64, file: String, speed_bps: u64 },
    FileFinished,
    Finished,
    Failed(String),
    Cancelled,
    Reconnecting(u32),
}

pub trait Backend: Send + Sync {
    /// (`ztorage://pair?...` uri, 6-digit code); `wifi` = hotspot (ssid, password) the scanner should join first.
    fn invite(&self, wifi: Option<(String, String)>) -> (String, String);
    fn pair(&self, uri: &str) -> Result<String, String>;
    fn devices(&self) -> Vec<Device>;
    /// Starts a transfer and returns its handle.
    fn send(&self, fp: &str, paths: Vec<PathBuf>) -> u64;
    fn respond(&self, offer: u64, accept: bool);
    fn cancel(&self, handle: u64);
    /// Events since the last call.
    fn events(&self) -> Vec<Ev>;
    fn set_download_dir(&self, dir: PathBuf);
}

pub struct Offer {
    id: u64,
    from: String,
    files: Vec<String>,
    total: u64,
}
pub struct Prog {
    handle: Option<u64>,
    peer: String,
    receiving: bool,
    done: u64,
    total: u64,
    file: String,
    speed: u64,
}

#[derive(Default)]
pub struct State {
    pub backend: Option<Arc<dyn Backend>>,
    devices: Vec<Device>,
    polled: Option<Instant>,
    invite: Option<(String, String)>,
    invite_wifi: Option<(String, String)>,
    invite_at: Option<Instant>,
    hotspot_asked: Option<Instant>,
    show_pair: bool,
    paste: String,
    pairing: Option<mpsc::Receiver<Result<String, String>>>,
    hotspot: Option<mpsc::Receiver<Result<(String, String), String>>>,
    offer: Option<Offer>,
    prog: Option<Prog>,
    cards: Vec<(String, Rect)>,
}

/// Quiet-zone-free QR modules: (side length, row-major dark flags).
pub fn qr_cells(uri: &str) -> (usize, Vec<bool>) {
    match qrcode::QrCode::new(uri.as_bytes()) {
        Ok(q) => (q.width(), q.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect()),
        Err(_) => (0, vec![]),
    }
}

pub fn fmt_speed(bps: u64) -> String {
    format!("{}/s", fmt_size(bps))
}

impl App {
    /// Start (or re-confirm) this PC's hotspot on a worker thread; `link_tick` picks up the result.
    fn start_hotspot(&mut self) {
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(crate::local::hotspot::credentials());
            ctx.request_repaint();
        });
        (self.dev.hotspot, self.dev.hotspot_asked) = (Some(rx), Some(Instant::now()));
    }

    pub fn receive_dir(&self) -> PathBuf {
        let s = &self.settings.receive;
        if s.is_empty() { dirs::download_dir().unwrap_or_default().join("Ztorage") } else { PathBuf::from(s) }
    }

    /// Per frame: drain engine events, refresh the device list, ask consent, report results.
    pub fn link_tick(&mut self) {
        let Some(b) = self.dev.backend.clone() else { return };
        for e in b.events() {
            match e {
                Ev::Offered { id, from, files, total } => {
                    self.dev.offer = Some(Offer { id, from, files, total });
                    self.page = Page::Devices;
                }
                Ev::Progress { done, total, file, speed_bps } => {
                    let pr = self.dev.prog.get_or_insert(Prog {
                        handle: None,
                        peer: String::new(),
                        receiving: true,
                        done: 0,
                        total: 0,
                        file: String::new(),
                        speed: 0,
                    });
                    (pr.done, pr.total, pr.file, pr.speed) = (done, total, file, speed_bps);
                }
                Ev::FileFinished => {}
                Ev::Finished => {
                    if let Some(pr) = self.dev.prog.take() {
                        let t = if pr.receiving { "Received" } else { "Sent" };
                        self.toast(ToastKind::Success, t, format!("{} transferred.", fmt_size(pr.total)));
                    }
                }
                Ev::Failed(m) => {
                    self.dev.prog = None;
                    self.toast(ToastKind::Error, "Transfer failed", m);
                }
                Ev::Reconnecting(n) => {
                    if n <= 1 {
                        self.toast(ToastKind::Info, "Connection lost", "Reconnecting; the transfer resumes by itself.");
                    }
                }
                Ev::Cancelled => {
                    self.dev.prog = None;
                    self.toast(ToastKind::Info, "Transfer cancelled", "");
                }
            }
        }
        if self.dev.polled.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.dev.devices = b.devices();
            self.dev.polled = Some(Instant::now());
        }
        // an invite dies after 10 minutes in the engine; the QR on screen must not outlive it
        if self.dev.show_pair && self.dev.invite_at.is_some_and(|t| t.elapsed() > Duration::from_secs(300)) {
            self.dev.invite = Some(b.invite(self.dev.invite_wifi.clone()));
            self.dev.invite_at = Some(Instant::now());
        }
        // a QR that carries the hotspot is useless once the hotspot is off: while it is on screen, ask Windows again now and then
        if self.dev.show_pair
            && self.dev.invite_wifi.is_some()
            && self.dev.hotspot.is_none()
            && self.dev.hotspot_asked.is_none_or(|t| t.elapsed() > Duration::from_secs(60))
        {
            self.start_hotspot();
        }
        if let Some(rx) = &self.dev.hotspot
            && let Ok(r) = rx.try_recv()
        {
            self.dev.hotspot = None;
            match r {
                Ok(w) => {
                    // same hotspot as before: keep the QR the other device may be scanning
                    if self.dev.invite_wifi.as_ref() != Some(&w) {
                        self.dev.invite = Some(b.invite(Some(w.clone())));
                        (self.dev.invite_wifi, self.dev.invite_at) = (Some(w), Some(Instant::now()));
                    }
                }
                Err(e) => {
                    self.toast(ToastKind::Error, "Hotspot unavailable", e);
                }
            }
        }
        if let Some(rx) = &self.dev.pairing
            && let Ok(r) = rx.try_recv()
        {
            self.dev.pairing = None;
            match r {
                Ok(name) => {
                    self.dev.show_pair = false;
                    self.dev.paste.clear();
                    self.dev.polled = None;
                    self.toast(ToastKind::Success, "Device paired", name);
                }
                Err(e) => {
                    self.toast(ToastKind::Error, "Couldn't pair", e);
                }
            }
        }
        self.ctx.request_repaint_after(Duration::from_millis(if self.dev.prog.is_some() { 33 } else { 500 }));
    }

    fn send_to(&mut self, fp: &str, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.dev.prog.is_some() {
            return;
        }
        let Some(b) = self.dev.backend.clone() else { return };
        let peer = self.dev.devices.iter().find(|d| d.fp == fp).map(|d| d.name.clone()).unwrap_or_default();
        let handle = b.send(fp, paths);
        self.dev.prog = Some(Prog { handle: Some(handle), peer, receiving: false, done: 0, total: 0, file: String::new(), speed: 0 });
    }

    /// Files dropped from the OS: onto the device card under the pointer, or the only online device.
    pub fn devices_drop(&mut self, ctx: &egui::Context) {
        let (dropped, pos) =
            ctx.input(|i| (i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>(), i.pointer.latest_pos()));
        let hit = pos.and_then(|p| self.dev.cards.iter().find(|(_, r)| r.contains(p)).map(|(f, _)| f.clone()));
        let online: Vec<_> = self.dev.devices.iter().filter(|d| d.online).collect();
        let target = hit.or_else(|| (online.len() == 1).then(|| online[0].fp.clone()));
        match target {
            Some(fp) => self.send_to(&fp, dropped),
            None if !dropped.is_empty() => {
                self.toast(ToastKind::Info, "Pick a device", "Drop the files onto an online device.");
            }
            None => {}
        }
    }

    pub fn devices_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        self.dev.cards.clear();
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(PAGE_PAD as i8)).show(ui, |ui| {
                ui.set_max_width(640.0);
                ui.label(RichText::new("Devices").size(24.0).font(FontId::new(24.0, crate::theme::semibold())));
                ui.label(ui::muted(&p, "Send files to phones and other computers on your network. Nothing goes through the cloud."));
                ui.add_space(16.0);
                let Some(b) = self.dev.backend.clone() else {
                    card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(ui::muted(&p, "Device transfer isn't available in this build."));
                    });
                    return;
                };
                self.offer_card(ui, &b);
                self.progress_card(ui, &b);
                card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(ui::strong("Paired devices").size(16.0));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui::button(ui, &p, ui::Kind::Primary, Some("plus"), "Pair a device").clicked() {
                                self.dev.show_pair = !self.dev.show_pair;
                                if self.dev.show_pair {
                                    self.dev.invite = Some(b.invite(None));
                                    (self.dev.invite_wifi, self.dev.invite_at) = (None, Some(Instant::now()));
                                }
                            }
                        });
                    });
                    ui.add_space(8.0);
                    if self.dev.devices.is_empty() {
                        ui.label(ui::muted(&p, "No devices yet. Pair one to start sending."));
                    }
                    for d in self.dev.devices.clone() {
                        self.device_row(ui, &p, &d);
                    }
                });
                if self.dev.show_pair {
                    ui.add_space(16.0);
                    self.pair_card(ui, &b);
                }
            });
        });
    }

    fn device_row(&mut self, ui: &mut Ui, p: &crate::theme::Palette, d: &Device) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
        let hover = ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) && ui.rect_contains_pointer(rect);
        ui.painter().rect(
            rect,
            10.0,
            if hover { p.accent } else { p.secondary },
            Stroke::new(if hover { 1.5 } else { 0.0 }, p.primary),
            egui::StrokeKind::Inside,
        );
        crate::icons::icon("smartphone", 20.0, p.foreground)
            .paint_at(ui, Rect::from_center_size(Pos2::new(rect.left() + 26.0, rect.center().y), vec2(20.0, 20.0)));
        let dot = if d.online { p.success } else { p.muted_fg };
        ui.painter().circle_filled(Pos2::new(rect.left() + 52.0, rect.center().y + 7.0), 4.0, dot);
        ui.painter().text(
            Pos2::new(rect.left() + 66.0, rect.center().y - 8.0),
            Align2::LEFT_CENTER,
            &d.name,
            FontId::new(14.0, crate::theme::semibold()),
            p.foreground,
        );
        let sub = if d.online { "Online" } else { "Offline" };
        ui.painter().text(
            Pos2::new(rect.left() + 66.0, rect.center().y + 9.0),
            Align2::LEFT_CENTER,
            sub,
            FontId::proportional(12.0),
            p.muted_fg,
        );
        let btn = Rect::from_center_size(Pos2::new(rect.right() - 76.0, rect.center().y), vec2(130.0, 36.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(btn), |ui| {
            ui.add_enabled_ui(d.online && self.dev.prog.is_none(), |ui| {
                if ui::button(ui, p, ui::Kind::Outline, Some("upload"), "Send files…").clicked()
                    && let Some(files) = rfd::FileDialog::new().pick_files()
                {
                    self.send_to(&d.fp, files);
                }
            });
        });
        self.dev.cards.push((d.fp.clone(), rect));
        ui.add_space(6.0);
    }

    fn pair_card(&mut self, ui: &mut Ui, b: &Arc<dyn Backend>) {
        let p = self.palette;
        card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(ui::strong("Pair a device").size(16.0));
            ui.label(ui::muted(&p, "On the other device open Devices and scan this code, or paste the invite link below."));
            ui.add_space(8.0);
            let hot = self.dev.invite_wifi.is_some() || self.dev.hotspot.is_some();
            if cfg!(windows) {
                // two ways to connect: the active one is filled, the other is an outline
                ui.horizontal(|ui| {
                    let kind = |on: bool| if on { ui::Kind::Primary } else { ui::Kind::Outline };
                    if ui::button(ui, &p, kind(!hot), None, "Same Wi-Fi").clicked() && hot {
                        self.dev.invite = Some(b.invite(None));
                        (self.dev.invite_wifi, self.dev.invite_at, self.dev.hotspot) = (None, Some(Instant::now()), None);
                    }
                    let label = if self.dev.hotspot.is_some() && self.dev.invite_wifi.is_none() { "Starting hotspot…" } else { "This PC's hotspot" };
                    if ui::button(ui, &p, kind(hot), None, label).clicked() && !hot {
                        self.start_hotspot();
                    }
                });
                ui.add_space(4.0);
            }
            match (&self.dev.invite_wifi, hot) {
                (Some((ssid, _)), _) => {
                    ui.horizontal(|ui| {
                        ui::badge(ui, &p, "Hotspot on");
                        ui.label(ui::muted(&p, ssid.as_str()));
                    });
                    ui.label(ui::muted(
                        &p,
                        "Scanning joins the other device to this PC's hotspot, then pairs. It turns off by itself when nobody is connected.\nFaster: turn on the phone's hotspot, connect this PC to it, then use Same Wi-Fi.",
                    ));
                }
                (None, true) => {
                    ui.label(ui::muted(&p, "Turning the hotspot on…"));
                }
                (None, false) => {
                    ui.label(ui::muted(&p, "Both devices must be on the same Wi-Fi."));
                }
            }
            ui.add_space(6.0);
            if let Some((uri, code)) = self.dev.invite.clone() {
                let (n, cells) = qr_cells(&uri);
                if n > 0 {
                    let quiet = 2.0;
                    let m = 5.0;
                    let side = (n as f32 + quiet * 2.0) * m;
                    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                    ui.painter().rect_filled(rect, 10.0, Color32::WHITE);
                    for y in 0..n {
                        for x in 0..n {
                            if cells[y * n + x] {
                                let o = rect.min + vec2((x as f32 + quiet) * m, (y as f32 + quiet) * m);
                                ui.painter().rect_filled(Rect::from_min_size(o, vec2(m, m)), 0.0, Color32::BLACK);
                            }
                        }
                    }
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(ui::muted(&p, "Code"));
                    ui.label(RichText::new(&code).size(22.0).monospace().color(p.foreground));
                    if ui::button(ui, &p, ui::Kind::Ghost, None, "Copy link").clicked() {
                        ui.ctx().copy_text(uri);
                    }
                });
            }
            ui.add_space(8.0);
            ui.separator();
            ui::field(ui, &p, "Invite link from the other device", &mut self.dev.paste, "ztorage://pair?…", ui.available_width(), false);
            let busy = self.dev.pairing.is_some();
            ui.add_enabled_ui(!busy && !self.dev.paste.trim().is_empty(), |ui| {
                if ui::button(ui, &p, ui::Kind::Primary, None, if busy { "Pairing…" } else { "Pair" }).clicked() {
                    let (tx, rx) = mpsc::channel();
                    let (b, uri, ctx) = (b.clone(), self.dev.paste.trim().to_string(), self.ctx.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(b.pair(&uri));
                        ctx.request_repaint();
                    });
                    self.dev.pairing = Some(rx);
                }
            });
        });
        ui.add_space(0.0);
    }

    fn offer_card(&mut self, ui: &mut Ui, b: &Arc<dyn Backend>) {
        let p = self.palette;
        let Some(o) = &self.dev.offer else { return };
        let (id, text) = (o.id, format!("{} wants to send {} file(s), {}", o.from, o.files.len(), fmt_size(o.total)));
        let names = o.files.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
        let mut answer = None;
        card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(ui::strong(text).size(15.0));
            ui.label(ui::muted(&p, names));
            ui.label(ui::muted(&p, format!("Saved to {}", self.receive_dir().display())));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui::button(ui, &p, ui::Kind::Primary, Some("check"), "Accept").clicked() {
                    answer = Some(true);
                }
                if ui::button(ui, &p, ui::Kind::Ghost, None, "Decline").clicked() {
                    answer = Some(false);
                }
            });
        });
        ui.add_space(16.0);
        if let Some(a) = answer {
            b.respond(id, a);
            self.dev.offer = None;
            if a {
                self.dev.prog =
                    Some(Prog { handle: None, peer: String::new(), receiving: true, done: 0, total: 0, file: String::new(), speed: 0 });
            }
        }
    }

    fn progress_card(&mut self, ui: &mut Ui, b: &Arc<dyn Backend>) {
        let p = self.palette;
        let Some(pr) = &self.dev.prog else { return };
        let frac = if pr.total == 0 { 0.0 } else { (pr.done as f32 / pr.total as f32).clamp(0.0, 1.0) };
        let (file, speed, handle) = (pr.file.clone(), pr.speed, pr.handle);
        let title = if pr.receiving { "Receiving files".to_string() } else { format!("Sending to {}", pr.peer) };
        let mut cancel = false;
        card_frame(&p).inner_margin(Margin::same(20)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                bubble(ui, &p, frac);
                ui.vertical(|ui| {
                    ui.label(ui::strong(title).size(16.0));
                    ui.label(ui::muted(&p, if file.is_empty() { "Waiting…".into() } else { file }));
                    ui.label(ui::muted(&p, format!("{:.0}%  ·  {}", frac * 100.0, fmt_speed(speed))));
                    ui.add_space(4.0);
                    if ui::button(ui, &p, ui::Kind::Outline, Some("x"), "Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        });
        ui.add_space(16.0);
        if cancel && let Some(h) = handle {
            b.cancel(h);
        }
    }
}

/// Round gauge: a wave fills it from the bottom up to `frac`.
fn bubble(ui: &mut Ui, p: &crate::theme::Palette, frac: f32) {
    let r = 46.0;
    let (rect, _) = ui.allocate_exact_size(vec2(r * 2.0 + 8.0, r * 2.0 + 8.0), Sense::hover());
    let (c, t) = (rect.center(), ui.input(|i| i.time) as f32);
    let level = c.y + r - frac * 2.0 * r;
    let w = ui.painter();
    w.circle_filled(c, r, p.secondary);
    let mut x = -r;
    while x < r {
        let half = (r * r - x * x).max(0.0).sqrt();
        let top = (level + 3.0 * (x * 0.12 + t * 3.0).sin()).max(c.y - half);
        if top < c.y + half {
            w.rect_filled(
                Rect::from_min_max(Pos2::new(c.x + x, top), Pos2::new(c.x + x + 2.0, c.y + half)),
                0.0,
                p.primary.gamma_multiply(0.85),
            );
        }
        x += 2.0;
    }
    w.circle_stroke(c, r, Stroke::new(2.0, p.primary));
    w.text(c, Align2::CENTER_CENTER, format!("{:.0}%", frac * 100.0), FontId::new(18.0, crate::theme::semibold()), p.foreground);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_matrix_matches_uri_length() {
        let (n, cells) = qr_cells("ztorage://pair?n=Phone&fp=abcdef&s=0123456789abcdef");
        assert!(n >= 21 && (n - 21) % 4 == 0);
        assert_eq!(cells.len(), n * n);
        assert!(cells[0] && cells[n - 1] && cells[(n - 1) * n]); // finder corners
        let (m, _) = qr_cells(&"x".repeat(300));
        assert!(m > n);
    }
}
