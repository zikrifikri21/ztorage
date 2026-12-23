//! Search and filtering: the filter row and its popups, active-filter chips, the status sentence, the empty state, and
//! the small text helpers that show search hits.
use crate::{
    app::*,
    files::{Act, ROW_H},
    icons::icon,
    theme::Palette,
    ui::{self, Kind},
};
use chrono::{Datelike, Local, NaiveDate};
use egui::{
    Align, Align2, Button, Color32, FontId, Frame, Layout, Painter, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2, pos2,
    text::{LayoutJob, TextFormat},
    vec2,
};
use std::sync::Arc;

const CATS: [(&str, &str); 6] =
    [("document", "Documents"), ("image", "Images"), ("video", "Videos"), ("audio", "Audio"), ("archive", "Archives"), ("code", "Code")];
const SIZES: [(SizeFilter, &str); 5] = [
    (SizeFilter::Any, "Any size"),
    (SizeFilter::Small, "Under 1 MB"),
    (SizeFilter::Medium, "1 MB – 16 MB"),
    (SizeFilter::Large, "16 MB – 128 MB"),
    (SizeFilter::Huge, "Over 128 MB"),
];

/// 2194036 -> "2,194,036"
fn num(n: u64) -> String {
    let d = n.to_string();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Byte range of the first case-insensitive occurrence of `q` in `name`.
fn hit(name: &str, q: &str) -> Option<(usize, usize)> {
    let q: Vec<char> = q.chars().flat_map(char::to_lowercase).collect();
    if q.is_empty() {
        return None;
    }
    name.char_indices().find_map(|(start, _)| {
        let mut want = q.iter();
        let mut next = want.next();
        for (i, c) in name[start..].char_indices() {
            for l in c.to_lowercase() {
                if next != Some(&l) {
                    return None;
                }
                next = want.next();
            }
            if next.is_none() {
                return Some((start, start + i + c.len_utf8()));
            }
        }
        None
    })
}

/// Lower is better: the whole name, then a name that starts with the query, then one that merely contains it.
pub fn relevance(name: &str, q: &str) -> u8 {
    let name = name.to_lowercase();
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&name);
    if stem == q || name == q {
        0
    } else if name.starts_with(q) {
        1
    } else {
        2
    }
}

/// Cut out of the middle, so that the start and the extension stay readable.
pub fn middle(g: &Painter, s: &str, font: &FontId, max_w: f32) -> String {
    let fits = |t: &str| g.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x <= max_w;
    if fits(s) {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let ext = s.rsplit_once('.').map(|(_, e)| e.chars().count() + 4).unwrap_or(0);
    let cut = |k: usize| {
        let tail = (k / 2).max(ext.min(k));
        chars[..k - tail].iter().chain(['…'].iter()).chain(chars[chars.len() - tail..].iter()).collect::<String>()
    };
    let (mut lo, mut hi) = (1, chars.len() - 1);
    while lo < hi {
        let k = (lo + hi).div_ceil(2);
        if fits(&cut(k)) {
            lo = k;
        } else {
            hi = k - 1;
        }
    }
    cut(lo)
}

/// A file name on one line, cut in the middle, with the part that matched the query in bold.
pub fn name_galley(g: &Painter, name: &str, q: &str, size: f32, color: Color32, max_w: f32) -> Arc<egui::Galley> {
    let plain = FontId::proportional(size);
    let bold = FontId::new(size, crate::theme::semibold());
    // bold runs a little wider than the text it was measured with
    let shown = middle(g, name, &plain, if q.is_empty() { max_w } else { max_w * 0.95 });
    let mut job = LayoutJob::default();
    let mut add = |t: &str, font: &FontId| job.append(t, 0.0, TextFormat::simple(font.clone(), color));
    match hit(&shown, q) {
        Some((a, b)) => {
            add(&shown[..a], &plain);
            add(&shown[a..b], &bold);
            add(&shown[b..], &plain);
        }
        None => add(&shown, &plain),
    }
    g.layout_job(job)
}

/// Turns the path of a search hit into the full folder that holds it.
pub struct Places {
    base: String,
    cur: String,
}

impl Places {
    pub fn of(&self, path: &str) -> String {
        let dir = dir_of(path);
        let rel = dir.strip_prefix(&self.cur).unwrap_or(dir).trim_start_matches('/');
        let sep = if self.base.contains('\\') { "\\" } else { "/" };
        if rel.is_empty() {
            self.base.clone()
        } else {
            format!("{}{sep}{}", self.base.trim_end_matches(['\\', '/']), rel.replace('/', sep))
        }
    }
}

/// A filter control: icon, current value, chevron. An active one is outlined in the accent colour.
fn drop_button(ui: &mut Ui, p: &Palette, ico: &str, label: &str, active: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(14.0), p.foreground);
    let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 66.0, 36.0), Sense::click());
    let line = if active || r.hovered() { p.primary } else { p.control };
    ui.painter().rect(rect, 8.0, if active { p.accent } else { p.card }, Stroke::new(1.0, line), StrokeKind::Inside);
    let at = |x: f32, s: f32| Rect::from_center_size(pos2(x, rect.center().y), Vec2::splat(s));
    icon(ico, 16.0, p.foreground).paint_at(ui, at(rect.left() + 20.0, 16.0));
    ui.painter().galley(pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0), galley, p.foreground);
    icon("chevron-down", 14.0, p.foreground).paint_at(ui, at(rect.right() - 16.0, 14.0));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn date_label(from: Option<NaiveDate>, to: Option<NaiveDate>) -> String {
    let full = |d: NaiveDate| d.format("%-d %b %Y").to_string();
    match (from, to) {
        (None, _) => "Any time".into(),
        (Some(a), None) => full(a),
        (Some(a), Some(b)) if a == b => full(a),
        (Some(a), Some(b)) if (a.year(), a.month()) == (b.year(), b.month()) => format!("{}–{}", a.day(), full(b)),
        (Some(a), Some(b)) if a.year() == b.year() => format!("{} – {}", a.format("%-d %b"), full(b)),
        (Some(a), Some(b)) => format!("{} – {}", full(a), full(b)),
    }
}

fn type_label(t: &str) -> String {
    CATS.iter().find(|(k, _)| *k == t).map(|(_, l)| l.to_string()).unwrap_or_else(|| t.to_uppercase())
}

impl App {
    pub(crate) fn cards_on(&self) -> bool {
        if self.p.in_search { self.p.search_cards } else { self.settings.cards }
    }

    /// List / grid as one segmented control. Search results keep a choice of their own and start as a list.
    pub(crate) fn view_switch(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let on = self.cards_on();
        Frame::new().stroke(Stroke::new(1.0, p.control)).corner_radius(8).inner_margin(1).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                for (cards, ico, tip) in [(false, "list", "List view"), (true, "layout-grid", "Grid view")] {
                    let fill = if on == cards { p.accent } else { Color32::TRANSPARENT };
                    let b = Button::image(icon(ico, 16.0, p.foreground)).min_size(vec2(34.0, 32.0)).corner_radius(7).fill(fill);
                    if ui.add(b.stroke(Stroke::NONE)).on_hover_text(tip).clicked() && on != cards {
                        if self.p.in_search {
                            self.p.search_cards = cards;
                        } else {
                            self.settings.cards = cards;
                            crate::core::save_settings(&self.settings);
                        }
                    }
                }
            });
        });
    }

    pub(crate) fn filter_row(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        ui.horizontal_wrapped(|ui| {
            self.type_filter(ui, acts);
            self.date_filter(ui);
            self.size_filter(ui);
            // in search results the toolbar has "Search again" instead
            if !self.p.in_search
                && ui::button(ui, &self.palette, Kind::Outline, Some("search"), "Search subfolders")
                    .on_hover_text("Search this folder and everything below it (Enter in the search box does the same)")
                    .clicked()
            {
                acts.push(Act::Deep);
            }
        });
        self.filter_chips(ui, acts);
    }

    fn type_filter(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        let types = self.p.f.types();
        let label = match types.as_slice() {
            [] => "All types".to_string(),
            [one] => type_label(one),
            [first, rest @ ..] => format!("{} +{}", type_label(first), rest.len()),
        };
        let r = drop_button(ui, &p, "file", &label, !types.is_empty());
        egui::Popup::from_toggle_button_response(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(220.0);
            for (key, name) in CATS {
                let mut on = self.p.f.cats.contains(&key);
                let exts = KIND_EXT.iter().find(|(k, _)| *k == key).map(|(_, x)| x.join(", ")).unwrap_or_default();
                if ui.checkbox(&mut on, name).on_hover_text(exts).changed() {
                    if on {
                        self.p.f.cats.push(key);
                    } else {
                        self.p.f.cats.retain(|c| *c != key);
                    }
                    self.p.view_dirty = true;
                    acts.push(Act::Rescan);
                }
            }
            ui.add_space(6.0);
            let te = ui::field(ui, &p, "Other extensions", &mut self.p.f.kind, "php, sh", 200.0, false);
            if te.changed() {
                self.p.view_dirty = true;
            }
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                acts.push(Act::Deep);
            }
        });
    }

    fn size_filter(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let label = SIZES.iter().find(|(v, _)| *v == self.p.f.size).map(|(_, l)| *l).unwrap_or_default();
        let r = drop_button(ui, &p, "sliders", label, self.p.f.size != SizeFilter::Any);
        egui::Popup::menu(&r).show(|ui| {
            for (v, t) in SIZES {
                let tick = if self.p.f.size == v { p.foreground } else { Color32::TRANSPARENT };
                let b = Button::image_and_text(icon("check", 16.0, tick), RichText::new(t).color(p.foreground))
                    .frame_when_inactive(false)
                    .min_size(vec2(180.0, 30.0));
                if ui.add(b).clicked() {
                    self.p.f.size = v;
                    self.p.view_dirty = true;
                    ui.close();
                }
            }
        });
    }

    fn date_filter(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let label = date_label(self.p.f.from, self.p.f.to);
        let r = drop_button(ui, &p, "calendar", &label, self.p.f.from.is_some());
        egui::Popup::from_toggle_button_response(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let today = Local::now().date_naive();
            ui.horizontal(|ui| {
                let ago = |d: i64| Some(today - chrono::Duration::days(d));
                let presets = [
                    ("Any time", None),
                    ("Today", ago(0)),
                    ("Last 7 days", ago(6)),
                    ("Last 30 days", ago(29)),
                    ("This year", NaiveDate::from_ymd_opt(today.year(), 1, 1)),
                ];
                for (t, from) in presets {
                    if ui::button(ui, &p, Kind::Ghost, None, t).clicked() {
                        (self.p.f.from, self.p.f.to) = (from, from.map(|_| today));
                        self.p.f.cal_pending = false;
                        self.p.f.cal_month = month_before(today);
                        self.p.view_dirty = true;
                    }
                }
            });
            ui.horizontal_top(|ui| {
                let m1 = self.p.f.cal_month;
                let m2 = if m1.month() == 12 {
                    NaiveDate::from_ymd_opt(m1.year() + 1, 1, 1)
                } else {
                    NaiveDate::from_ymd_opt(m1.year(), m1.month() + 1, 1)
                }
                .unwrap();
                for (i, m) in [m1, m2].into_iter().enumerate() {
                    ui.vertical(|ui| self.month_grid(ui, m, i == 0, i == 1));
                }
            });
            ui.label(RichText::new("Click the start date, then the end date.").size(13.0).color(p.muted_fg));
        });
    }

    fn month_grid(&mut self, ui: &mut Ui, first: NaiveDate, prev: bool, next: bool) {
        let p = self.palette;
        ui.horizontal(|ui| {
            ui.set_width(7.0 * 34.0);
            let step = |d: NaiveDate, by: i32| {
                let m0 = d.year() * 12 + d.month0() as i32 + by;
                NaiveDate::from_ymd_opt(m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1, 1).unwrap()
            };
            if prev {
                if ui::icon_button(ui, &p, Kind::Ghost, "chevron-left", "Previous month").clicked() {
                    self.p.f.cal_month = step(self.p.f.cal_month, -1);
                }
            } else {
                ui.add_space(42.0);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(((7.0f32 * 34.0 - 84.0) / 2.0 - 70.0).max(0.0));
                ui.label(ui::strong(first.format("%B %Y").to_string()));
            });
            if next {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui::icon_button(ui, &p, Kind::Ghost, "chevron-right", "Next month").clicked() {
                        self.p.f.cal_month = step(self.p.f.cal_month, 1);
                    }
                });
            }
        });
        let cell = vec2(34.0, 30.0);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.horizontal(|ui| {
            for d in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] {
                let (r, _) = ui.allocate_exact_size(cell, Sense::hover());
                ui.painter().text(r.center(), Align2::CENTER_CENTER, d, FontId::proportional(12.0), p.muted_fg);
            }
        });
        let lead = first.weekday().num_days_from_sunday() as i64;
        let today = Local::now().date_naive();
        let (a, b) = (self.p.f.from, self.p.f.to.or(self.p.f.from));
        for week in 0..6 {
            ui.horizontal(|ui| {
                for dow in 0..7 {
                    let day = first + chrono::Duration::days(week * 7 + dow - lead);
                    let (r, resp) = ui.allocate_exact_size(cell, Sense::click());
                    if day.month() != first.month() {
                        continue;
                    }
                    let future = day > today;
                    let end = Some(day) == a || Some(day) == b;
                    let inside = matches!((a, b), (Some(x), Some(y)) if day >= x && day <= y);
                    let pr = r.shrink2(vec2(0.0, 1.0));
                    let (fill, fg) = if end {
                        (p.primary, p.primary_fg)
                    } else if inside {
                        (p.accent, p.foreground)
                    } else if resp.hovered() && !future {
                        (p.muted, p.foreground)
                    } else {
                        (Color32::TRANSPARENT, p.foreground)
                    };
                    ui.painter().rect_filled(pr, 6.0, fill);
                    if day == today && !end {
                        ui.painter().rect_stroke(pr, 6.0, Stroke::new(1.0, p.control), StrokeKind::Inside);
                    }
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        day.day().to_string(),
                        FontId::proportional(13.0),
                        if future { p.muted_fg.gamma_multiply(0.45) } else { fg },
                    );
                    if resp.clicked() && !future {
                        if self.p.f.cal_pending {
                            let s = self.p.f.from.unwrap_or(day);
                            (self.p.f.from, self.p.f.to) = (Some(s.min(day)), Some(s.max(day)));
                            self.p.f.cal_pending = false;
                        } else {
                            (self.p.f.from, self.p.f.to) = (Some(day), None);
                            self.p.f.cal_pending = true;
                        }
                        self.p.view_dirty = true;
                    }
                }
            });
        }
    }

    /// One removable chip per active filter, and nothing at all when there is none.
    fn filter_chips(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        let types = self.p.f.types();
        let (dated, sized) = (self.p.f.from.is_some(), self.p.f.size != SizeFilter::Any);
        if types.is_empty() && !dated && !sized {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let chip = |ui: &mut Ui, text: &str| {
                let b = Button::new(RichText::new(format!("{text}   ×")).size(13.0).color(p.foreground));
                ui.add(b.corner_radius(16).fill(p.secondary).stroke(Stroke::NONE)).on_hover_text("Remove this filter").clicked()
            };
            for t in &types {
                if chip(ui, &type_label(t)) {
                    self.p.f.cats.retain(|c| c != t);
                    let typed: Vec<String> = self
                        .p
                        .f
                        .kind
                        .split(|c: char| c == ',' || c.is_whitespace())
                        .filter(|x| !x.is_empty() && !x.trim_start_matches('.').eq_ignore_ascii_case(t))
                        .map(String::from)
                        .collect();
                    self.p.f.kind = typed.join(", ");
                    self.p.view_dirty = true;
                    acts.push(Act::Rescan);
                }
            }
            if dated && chip(ui, &date_label(self.p.f.from, self.p.f.to)) {
                (self.p.f.from, self.p.f.to, self.p.f.cal_pending) = (None, None, false);
                self.p.view_dirty = true;
            }
            if sized && chip(ui, SIZES.iter().find(|(v, _)| *v == self.p.f.size).map(|(_, l)| *l).unwrap_or_default()) {
                self.p.f.size = SizeFilter::Any;
                self.p.view_dirty = true;
            }
            if ui::button(ui, &p, Kind::Ghost, None, "Clear all").clicked() {
                acts.push(Act::ClearFilters);
                acts.push(Act::Rescan);
            }
        });
    }

    /// One readable sentence about what is on screen.
    pub(crate) fn status_line(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        let (found, shown) = (self.p.entries.len() as u64, self.p.view.len() as u64);
        let filtered = if self.p.f.active() && shown != found { format!(" · {} match the filters", num(shown)) } else { String::new() };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.set_min_height(24.0);
            let small = |t: String| RichText::new(t).size(13.0).color(p.muted_fg);
            let link = |ui: &mut Ui, t: &str| ui.link(RichText::new(t).size(13.0).color(p.primary)).clicked();
            if !self.p.note.is_empty() {
                ui.label(small(self.p.note.clone()));
            } else if self.p.in_search {
                let wanted = if self.p.query.is_empty() { String::new() } else { format!(" for “{}”", self.p.query) };
                let types = self.p.f.types();
                let mut extra = String::new();
                if !types.is_empty() {
                    extra += " · files only";
                }
                if self.p.f.from.is_some() || self.p.f.size != SizeFilter::Any {
                    extra += " · date and size filters hide folders";
                }
                if let Some(n) = self.p.stopped_at {
                    extra += &format!(" · stopped at {} results, narrow the search", num(n as u64));
                }
                if self.p.searching {
                    ui.add(egui::Spinner::new().size(14.0).color(p.primary));
                    ui.label(small(format!(
                        "Searching {}{wanted} · {} scanned · {} found{filtered}{extra}",
                        self.p.searched,
                        num(self.p.scanned),
                        num(found)
                    )));
                    if link(ui, "Cancel") {
                        acts.push(Act::Stop);
                    }
                } else {
                    let results = if found == 1 { "result" } else { "results" };
                    ui.label(small(format!(
                        "{} {results}{wanted} in {} · {} files scanned · {:.1} s{filtered}{extra}",
                        num(found),
                        self.p.searched,
                        num(self.p.scanned),
                        self.p.took
                    )));
                }
                if link(ui, "Back to folder") {
                    acts.push(Act::Back);
                }
            } else {
                let items = format!("{} {}", num(found), if found == 1 { "item" } else { "items" });
                if self.p.loading {
                    ui.add(egui::Spinner::new().size(14.0).color(p.primary));
                    ui.label(small(format!("Loading… {items} so far{filtered}")));
                } else {
                    ui.label(small(format!("{items}{filtered}")));
                }
            }
        });
    }

    /// Shown instead of the list when there is nothing to show.
    pub(crate) fn list_empty(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        if self.p.loading || self.p.searching {
            return;
        }
        let p = self.palette;
        // registered before the buttons below, so they keep their clicks; right-click offers New folder, Paste…
        if !self.p.in_search {
            let bg = ui.interact(ui.available_rect_before_wrap(), ui.scope_id().with("list_empty_bg"), egui::Sense::click());
            self.ctx_menu(&bg, acts);
        }
        let filtered = !self.p.f.types().is_empty() || self.p.f.from.is_some() || self.p.f.size != SizeFilter::Any;
        let nested = self.p.cur.as_ref().is_some_and(|c| !trim_slash(&c.path).is_empty());
        let (title, hint) = if self.p.in_search {
            let what = if self.p.query.is_empty() { "No files".into() } else { format!("No files matching “{}”", self.p.query) };
            let with = if filtered { " with these filters" } else { "" };
            (format!("{what} in {}{with}", self.p.searched), "")
        } else if !self.p.entries.is_empty() {
            ("Nothing here matches".to_string(), "")
        } else {
            ("This folder is empty".to_string(), "Drop files or folders here, or use New.")
        };
        ui.vertical_centered(|ui| {
            ui.add_space(48.0);
            ui.add(icon("folder", 32.0, p.muted_fg));
            ui.add_space(8.0);
            ui.label(ui::strong(title).size(16.0).color(p.foreground));
            if !hint.is_empty() {
                ui.label(ui::muted(&p, hint));
            }
            ui.add_space(8.0);
            if self.p.f.active() && ui::button(ui, &p, Kind::Outline, None, "Clear filters").clicked() {
                acts.push(Act::ClearFilters);
                acts.push(Act::Rescan);
            }
            if self.p.in_search && nested && ui::button(ui, &p, Kind::Outline, Some("search"), "Search the whole drive").clicked() {
                acts.push(Act::WholeDrive);
            }
        });
    }

    pub(crate) fn places(&mut self) -> Places {
        let cur = self.p.cur.as_ref().map(|c| trim_slash(&c.path).to_string()).unwrap_or_default();
        Places { base: self.location(), cur }
    }

    pub(crate) fn search_whole_drive(&mut self) {
        let Some(id) = self.p.cur.as_ref().map(|c| c.id.clone()) else { return };
        let filters = std::mem::take(&mut self.p.f);
        self.browse(&id, "/");
        self.p.f = filters;
        self.deep_search();
    }

    /// Open the folder that holds `path` and select it there.
    pub(crate) fn reveal(&mut self, path: &str) {
        let Some(id) = self.p.cur.as_ref().map(|c| c.id.clone()) else { return };
        self.browse(&id, &to_abs(dir_of(path)));
        self.p.sel = [path.to_string()].into();
        self.p.anchor = Some(path.to_string());
        self.p.reveal = Some(path.to_string());
    }

    /// Scroll the list just enough to show row `i`.
    pub(crate) fn scroll_to(&mut self, i: Option<usize>) {
        let Some(i) = i else { return };
        let y = i as f32 * ROW_H;
        if y < self.p.off {
            self.p.scroll_set = Some(y);
        } else if y + ROW_H > self.p.off + self.p.view_h {
            self.p.scroll_set = Some((y + ROW_H - self.p.view_h.max(ROW_H * 6.0)).max(0.0));
        }
    }

    pub(crate) fn move_selection(&mut self, step: isize) {
        let n = self.p.view.len();
        if n == 0 {
            return;
        }
        let at = self
            .p
            .view
            .iter()
            .position(|&i| Some(&self.p.entries[i].path) == self.p.anchor.as_ref() && self.p.sel.contains(&self.p.entries[i].path));
        let next = match at {
            Some(a) => a.saturating_add_signed(step).min(n - 1),
            None => 0,
        };
        let path = self.p.entries[self.p.view[next]].path.clone();
        self.p.sel = [path.clone()].into();
        self.p.anchor = Some(path);
        self.scroll_to(Some(next));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_helpers() {
        assert_eq!((num(5), num(1000), num(2_194_036)), ("5".into(), "1,000".into(), "2,194,036".into()));
        assert_eq!(hit("Tugas 2 Yuda.pdf", "2 yuda"), Some((6, 12)));
        assert_eq!(hit("é-ÉTÉ.txt", "été"), Some((3, 8)));
        assert_eq!(hit("abc", "abcd"), None);
        assert!(relevance("yuda.pdf", "yuda") < relevance("yuda 2.pdf", "yuda"));
        assert!(relevance("yuda 2.pdf", "yuda") < relevance("tugas yuda.pdf", "yuda"));
    }

    #[test]
    fn places_join_the_search_folder_and_the_hit() {
        let p = Places { base: "C:\\".into(), cur: String::new() };
        assert_eq!((p.of("a.txt"), p.of("u/docs/a.txt")), ("C:\\".into(), "C:\\u\\docs".into()));
        let p = Places { base: "s3/photos".into(), cur: "photos".into() };
        assert_eq!(p.of("photos/2026/a.jpg"), "s3/photos/2026");
    }
}
