//! The file list: toolbar, filters, virtualized table, marquee selection, drag-move and OS drag-and-drop.
use crate::{
    app::*,
    icons::icon,
    ui::{self, Kind},
};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use egui::{
    Align, Align2, Area, Color32, FontId, Frame, Id, Layout, Margin, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    Ui, Vec2, pos2, vec2,
};

const ROW_H: f32 = 42.0;
const CHECK_W: f32 = 40.0;
const SIZE_W: f32 = 110.0;
const WHEN_W: f32 = 190.0;

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| c == ',' || c.is_whitespace())
        .map(|t| t.trim_start_matches('.').to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn day_start(d: NaiveDate) -> i64 {
    Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|x| x.timestamp()).unwrap_or(i64::MIN)
}

enum Act {
    NewFolder,
    UploadFiles,
    UploadDir,
    Refresh,
    Download,
    Rename,
    Delete,
    ClearSel,
    Deep,
    ClearFilters,
    Sort(SortKey),
    Stop,
    Back,
}

fn text_galley(ui: &Ui, text: &str, font: FontId, color: Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap.max_width = max_w.max(8.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    ui.painter().layout_job(job)
}

fn checkbox(ui: &Ui, p: &crate::theme::Palette, center: Pos2, state: Option<bool>, partial: bool) {
    let r = Rect::from_center_size(center, Vec2::splat(16.0));
    let on = state == Some(true) || partial;
    ui.painter().rect(
        r,
        4.0,
        if on { p.primary } else { p.card },
        Stroke::new(1.0, if on { p.primary } else { p.control }),
        StrokeKind::Inside,
    );
    if partial {
        ui.painter().line_segment([center - vec2(4.0, 0.0), center + vec2(4.0, 0.0)], Stroke::new(2.0, p.primary_fg));
    } else if on {
        icon("check", 12.0, p.primary_fg).paint_at(ui, Rect::from_center_size(center, Vec2::splat(12.0)));
    }
}

fn menu_item(ui: &mut Ui, p: &crate::theme::Palette, ico: &str, label: &str, shortcut: &str, enabled: bool, danger: bool) -> bool {
    let fg = if danger { p.destructive } else { p.foreground };
    let mut b = egui::Button::image_and_text(icon(ico, 16.0, fg), RichText::new(label).color(fg))
        .frame_when_inactive(false)
        .min_size(vec2(200.0, 30.0));
    if !shortcut.is_empty() {
        b = b.shortcut_text(RichText::new(shortcut).color(p.muted_fg).size(12.0));
    }
    let r = ui.add_enabled(enabled, b);
    if r.clicked() {
        ui.close();
        return true;
    }
    false
}

impl App {
    pub fn rebuild_view(&mut self) {
        self.view_dirty = false;
        let q = self.f_name.to_lowercase();
        let types = tokens(&self.f_type);
        let group = |w: &str| types.iter().any(|t| t == w || *t == format!("{w}s"));
        let (from, to) = (self.f_from.map(day_start), self.f_to.or(self.f_from).map(|d| day_start(d) + 86_400 - 1));
        let (smin, smax) = match self.f_size {
            SizeFilter::Any => (0, u64::MAX),
            SizeFilter::Small => (0, 1 << 20),
            SizeFilter::Medium => (1 << 20, 100 << 20),
            SizeFilter::Large => (100 << 20, u64::MAX),
        };
        let by_meta = from.is_some() || self.f_size != SizeFilter::Any; // folders carry no size/date, so these filters hide them
        let mut v: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if !e.name.to_lowercase().contains(&q) {
                    return false;
                }
                if !types.is_empty()
                    && !(if e.is_dir { group("folder") } else { types.contains(&ext_of(&e.name)) || group(kind_of(&e.name)) })
                {
                    return false;
                }
                if by_meta {
                    if e.is_dir {
                        return false;
                    }
                    if let (Some(a), Some(b)) = (from, to)
                        && !e.modified.is_some_and(|t| t >= a && t <= b)
                    {
                        return false;
                    }
                    if e.size < smin || e.size >= smax {
                        return false;
                    }
                }
                true
            })
            .map(|(i, _)| i)
            .collect();
        let (key, asc, ents) = (self.sort_key, self.sort_asc, &self.entries);
        v.sort_by(|&a, &b| {
            let (a, b) = (&ents[a], &ents[b]);
            let o = match key {
                SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Modified => a.modified.cmp(&b.modified),
            };
            b.is_dir.cmp(&a.is_dir).then(if asc { o } else { o.reverse() }) // folders stay on top
        });
        self.view = v;
    }

    fn filters_active(&self) -> bool {
        !self.f_name.is_empty() || !self.f_type.is_empty() || self.f_from.is_some() || self.f_size != SizeFilter::Any
    }

    pub fn files_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut acts: Vec<Act> = vec![];
        self.row_rects.clear();
        Frame::new().inner_margin(Margin::same(PAGE_PAD as i8)).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
            self.toolbar(ui, &mut acts);
            self.filter_row(ui, &mut acts);
            self.status_line(ui, &mut acts);
            if let Some((title, msg)) = self.error.clone() {
                Frame::new().stroke(Stroke::new(1.0, p.destructive)).corner_radius(10).inner_margin(Margin::symmetric(14, 10)).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.add(icon("circle-alert", 18.0, p.destructive));
                            ui.vertical(|ui| {
                                ui.label(ui::strong(title).color(p.destructive));
                                ui.label(ui::muted(&p, msg));
                            });
                        });
                    },
                );
            }
            self.table(ui, &mut acts);
        });
        for a in acts {
            match a {
                Act::NewFolder => self.ask_new_folder(),
                Act::UploadFiles => self.pick(Pick::Files),
                Act::UploadDir => self.pick(Pick::Folders),
                Act::Refresh => self.refresh(),
                Act::Download => {
                    if !self.sel.is_empty() {
                        self.pick(Pick::DownloadTo)
                    }
                }
                Act::Rename => self.ask_rename(),
                Act::Delete => self.ask_delete(),
                Act::ClearSel => self.sel.clear(),
                Act::Deep => self.deep_search(),
                Act::ClearFilters => {
                    self.f_name.clear();
                    self.f_type.clear();
                    self.f_size = SizeFilter::Any;
                    self.f_from = None;
                    self.f_to = None;
                    self.cal_pending = false;
                    self.view_dirty = true;
                }
                Act::Sort(k) => {
                    self.sort_asc = if self.sort_key == k { !self.sort_asc } else { true };
                    self.sort_key = k;
                    self.view_dirty = true;
                }
                Act::Stop => self.stop_search(),
                Act::Back => self.refresh_force(),
            }
        }
    }

    fn refresh_force(&mut self) {
        if let Some(c) = &self.cur {
            let (id, path) = (c.id.clone(), c.path.clone());
            self.browse(&id, &path);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        ui.horizontal(|ui| {
            // "New" menu button: plus, label, chevron
            let galley = ui.painter().layout_no_wrap("New".into(), FontId::proportional(14.0), p.primary_fg);
            let (rect, r) = ui.allocate_exact_size(vec2(galley.size().x + 74.0, 36.0), Sense::click());
            ui.painter().rect_filled(rect, 8.0, p.primary);
            icon("plus", 16.0, p.primary_fg)
                .paint_at(ui, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0)));
            ui.painter().galley(pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0), galley.clone(), p.primary_fg);
            icon("chevron-down", 14.0, p.primary_fg)
                .paint_at(ui, Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), Vec2::splat(14.0)));
            let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
            egui::Popup::menu(&r).show(|ui| {
                if menu_item(ui, &p, "folder-plus", "New folder", "", true, false) {
                    acts.push(Act::NewFolder);
                }
                if menu_item(ui, &p, "upload", "Upload files…", "", true, false) {
                    acts.push(Act::UploadFiles);
                }
                if menu_item(ui, &p, "folder-up", "Upload folder…", "", true, false) {
                    acts.push(Act::UploadDir);
                }
            });
            if ui::icon_button(ui, &p, Kind::Outline, "refresh", "Refresh").clicked() {
                acts.push(Act::Refresh);
            }
            if !self.sel.is_empty() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui::button(ui, &p, Kind::Ghost, None, "Clear").clicked() {
                        acts.push(Act::ClearSel);
                    }
                    if ui::button(ui, &p, Kind::Destructive, Some("trash-2"), "Delete").clicked() {
                        acts.push(Act::Delete);
                    }
                    if ui
                        .add_enabled(
                            self.sel.len() == 1,
                            egui::Button::image_and_text(icon("pencil", 16.0, p.foreground), RichText::new("Rename").color(p.foreground))
                                .corner_radius(8),
                        )
                        .clicked()
                    {
                        acts.push(Act::Rename);
                    }
                    if ui::button(ui, &p, Kind::Outline, Some("download"), "Download").clicked() {
                        acts.push(Act::Download);
                    }
                    ui::badge(ui, &p, &format!("{} selected", self.sel.len()));
                });
            }
        });
    }

    fn filter_row(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        ui.horizontal_wrapped(|ui| {
            // Type, with suggestions made of the extensions actually present in this folder
            let before = self.f_type.clone();
            let te = ui::field(ui, &p, "Type", &mut self.f_type, "e.g. php, sh, pdf", 176.0, false);
            if self.f_type != before {
                self.view_dirty = true;
            }
            if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                acts.push(Act::Deep);
            }
            self.type_suggestions(ui.ctx(), &te);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new("Modified").size(12.0).color(p.muted_fg));
                self.date_filter(ui);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new("Size").size(12.0).color(p.muted_fg));
                let label = match self.f_size {
                    SizeFilter::Any => "Any",
                    SizeFilter::Small => "Under 1 MB",
                    SizeFilter::Medium => "1–100 MB",
                    SizeFilter::Large => "Over 100 MB",
                };
                let before = self.f_size;
                egui::ComboBox::from_id_salt("size").selected_text(label).width(120.0).show_ui(ui, |ui| {
                    for (v, t) in [
                        (SizeFilter::Any, "Any"),
                        (SizeFilter::Small, "Under 1 MB"),
                        (SizeFilter::Medium, "1–100 MB"),
                        (SizeFilter::Large, "Over 100 MB"),
                    ] {
                        ui.selectable_value(&mut self.f_size, v, t);
                    }
                });
                if self.f_size != before {
                    self.view_dirty = true;
                }
            });
            ui.vertical(|ui| {
                ui.add_space(20.0); // lines the buttons up with the inputs, which have a label above them
                ui.horizontal(|ui| {
                    if ui::button(ui, &p, Kind::Outline, Some("search"), "Search all subfolders")
                        .on_hover_text("Scan every folder below this one for the name / type (Enter does the same)")
                        .clicked()
                    {
                        acts.push(Act::Deep);
                    }
                    if ui::button(ui, &p, Kind::Ghost, None, "Clear").clicked() {
                        acts.push(Act::ClearFilters);
                    }
                });
            });
        });
    }

    fn type_suggestions(&mut self, ctx: &egui::Context, te: &egui::Response) {
        let p = self.palette;
        let id = Id::unique("type_pop");
        let open: bool = ctx.data(|d| d.get_temp(id).unwrap_or(false));
        let open = if te.gained_focus() || te.changed() {
            true
        } else if ctx.input(|i| i.pointer.any_pressed())
            && !te.contains_pointer()
            && !ctx.data(|d| d.get_temp::<bool>(id.with("inside")).unwrap_or(false))
        {
            false
        } else {
            open
        };
        ctx.data_mut(|d| d.insert_temp(id, open));
        if !open || self.exts.is_empty() {
            return;
        }
        let last = self.f_type.rsplit(|c: char| c == ',' || c.is_whitespace()).next().unwrap_or("").trim_start_matches('.').to_lowercase();
        let mut list: Vec<(&String, &usize)> = self.exts.iter().filter(|(x, _)| x.starts_with(&last) && **x != last).collect();
        list.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        if list.is_empty() {
            return;
        }
        let mut pick: Option<String> = None;
        let inside =
            Area::new(id.with("area")).order(Order::Foreground).fixed_pos(te.rect.left_bottom() + vec2(0.0, 4.0)).show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(176.0);
                    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for (x, n) in list.iter().take(40) {
                            let r = ui.add(
                                egui::Button::new(RichText::new(format!("{x}   {}", plural(**n, "file"))).color(p.foreground))
                                    .frame(false)
                                    .min_size(vec2(160.0, 26.0)),
                            );
                            if r.clicked() {
                                pick = Some((*x).clone());
                            }
                        }
                    });
                });
            });
        ctx.data_mut(|d| d.insert_temp(id.with("inside"), inside.response.contains_pointer()));
        if let Some(x) = pick {
            let cut = self.f_type.rfind(|c: char| c == ',' || c.is_whitespace()).map(|i| i + 1).unwrap_or(0);
            self.f_type.truncate(cut);
            self.f_type.push_str(&x);
            self.view_dirty = true;
            ctx.data_mut(|d| d.insert_temp(id, false));
        }
    }

    fn date_filter(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let label = match (self.f_from, self.f_to) {
            (None, _) => "Any date".to_string(),
            (Some(a), None) => a.format("%b %-d").to_string(),
            (Some(a), Some(b)) if a == b => a.format("%b %-d, %Y").to_string(),
            (Some(a), Some(b)) => format!("{} – {}", a.format("%b %-d"), b.format("%b %-d, %Y")),
        };
        let color = if self.f_from.is_none() { p.muted_fg } else { p.foreground };
        let galley = ui.painter().layout_no_wrap(label, FontId::proportional(14.0), color);
        let (rect, r) = ui.allocate_exact_size(vec2((galley.size().x + 52.0).max(116.0), 36.0), Sense::click());
        ui.painter().rect(rect, 8.0, p.card, Stroke::new(1.0, if r.hovered() { p.primary } else { p.control }), StrokeKind::Inside);
        icon("calendar", 16.0, p.foreground)
            .paint_at(ui, Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0)));
        ui.painter().galley(pos2(rect.left() + 36.0, rect.center().y - galley.size().y / 2.0), galley, color);
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::from_toggle_button_response(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let today = Local::now().date_naive();
            ui.horizontal(|ui| {
                for (t, days) in [("Today", 0), ("Last 7 days", 6), ("Last 30 days", 29)] {
                    if ui::button(ui, &p, Kind::Ghost, None, t).clicked() {
                        self.f_from = Some(today - chrono::Duration::days(days));
                        self.f_to = Some(today);
                        self.cal_pending = false;
                        self.cal_month = today.with_day(1).unwrap();
                        self.view_dirty = true;
                    }
                }
            });
            ui.horizontal_top(|ui| {
                let m1 = self.cal_month;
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
                    self.cal_month = step(self.cal_month, -1);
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
                        self.cal_month = step(self.cal_month, 1);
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
        let (a, b) = (self.f_from, self.f_to.or(self.f_from));
        for week in 0..6 {
            ui.horizontal(|ui| {
                for dow in 0..7 {
                    let day = first + chrono::Duration::days(week * 7 + dow - lead);
                    let (r, resp) = ui.allocate_exact_size(cell, Sense::click());
                    if day.month() != first.month() {
                        continue;
                    }
                    let end = Some(day) == a || Some(day) == b;
                    let inside = matches!((a, b), (Some(x), Some(y)) if day >= x && day <= y);
                    let pr = r.shrink2(vec2(0.0, 1.0));
                    let (fill, fg) = if end {
                        (p.primary, p.primary_fg)
                    } else if inside {
                        (p.accent, p.foreground)
                    } else if resp.hovered() {
                        (p.muted, p.foreground)
                    } else {
                        (Color32::TRANSPARENT, p.foreground)
                    };
                    ui.painter().rect_filled(pr, 6.0, fill);
                    if day == today && !end {
                        ui.painter().rect_stroke(pr, 6.0, Stroke::new(1.0, p.control), StrokeKind::Inside);
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, day.day().to_string(), FontId::proportional(13.0), fg);
                    if resp.clicked() {
                        if self.cal_pending {
                            let s = self.f_from.unwrap_or(day);
                            (self.f_from, self.f_to) = (Some(s.min(day)), Some(s.max(day)));
                            self.cal_pending = false;
                        } else {
                            (self.f_from, self.f_to) = (Some(day), None);
                            self.cal_pending = true;
                        }
                        self.view_dirty = true;
                    }
                }
            });
        }
    }

    fn status_line(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        let shown = self.view.len();
        let hit = if self.filters_active() { format!(" · {shown} match") } else { String::new() };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.set_min_height(24.0);
            let small = |t: String| RichText::new(t).size(13.0).color(p.muted_fg);
            if !self.note.is_empty() {
                ui.label(small(self.note.clone()));
            } else if self.in_search {
                if self.searching {
                    ui.add(egui::Spinner::new().size(14.0).color(p.primary));
                    ui.label(small(format!("Searching all subfolders…  scanned {} · found {}{hit}", self.scanned, self.entries.len())));
                    if ui.link(RichText::new("Stop").size(13.0).color(p.primary)).clicked() {
                        acts.push(Act::Stop);
                    }
                } else {
                    ui.label(small(format!("Search finished  scanned {} · found {}{hit}", self.scanned, self.entries.len())));
                }
                if ui.link(RichText::new("Back to folder").size(13.0).color(p.primary)).clicked() {
                    acts.push(Act::Back);
                }
            } else if self.loading {
                ui.add(egui::Spinner::new().size(14.0).color(p.primary));
                ui.label(small(format!("Loading… {} so far{hit}", plural(self.entries.len(), "item"))));
            } else {
                ui.label(small(format!("{}{hit}", plural(self.entries.len(), "item"))));
            }
        });
    }

    fn table(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let h = ui.available_height().max(160.0);
        let n = self.view.len();
        let sel_count = self.view.iter().filter(|&&i| self.sel.contains(&self.entries[i].path)).count();
        let outer = Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(12).show(ui, |ui| {
            ui.set_height(h - 2.0);
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let w = ui.available_width();
            // header
            let (hr, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            let name_x = hr.left() + CHECK_W;
            let size_x = hr.right() - WHEN_W - SIZE_W;
            let when_x = hr.right() - WHEN_W;
            let hid = ui.scope_id().with("hdr");
            let all = ui.interact(Rect::from_min_size(hr.min, vec2(CHECK_W, 40.0)), hid.with("all"), Sense::click());
            checkbox(ui, &p, pos2(hr.left() + 20.0, hr.center().y), Some(n > 0 && sel_count == n), sel_count > 0 && sel_count < n);
            if all.clicked() {
                if sel_count == n {
                    self.sel.clear();
                } else {
                    self.sel = self.view.iter().map(|&i| self.entries[i].path.clone()).collect();
                }
            }
            for (k, label, x0, x1, right) in [
                (SortKey::Name, "Name", name_x, size_x, false),
                (SortKey::Size, "Size", size_x, when_x, true),
                (SortKey::Modified, "Modified", when_x, hr.right(), false),
            ] {
                let r = ui
                    .interact(Rect::from_min_max(pos2(x0, hr.top()), pos2(x1, hr.bottom())), hid.with(label), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), p.muted_fg);
                let gx = if right { x1 - 16.0 - g.size().x } else { x0 + 8.0 };
                let arrow = self.sort_key == k;
                let gw = g.size().x;
                ui.painter().galley(pos2(gx, hr.center().y - g.size().y / 2.0), g, p.muted_fg);
                if arrow {
                    icon(if self.sort_asc { "chevron-up" } else { "chevron-down" }, 12.0, p.muted_fg)
                        .paint_at(ui, Rect::from_center_size(pos2(gx + gw + 10.0, hr.center().y), Vec2::splat(12.0)));
                }
                if r.clicked() {
                    acts.push(Act::Sort(k));
                }
            }
            ui.painter().hline(hr.x_range(), hr.bottom(), Stroke::new(1.0, p.border));

            if n == 0 {
                if !self.loading && !self.searching {
                    let rect = ui.available_rect_before_wrap();
                    let (title, desc) = if !self.entries.is_empty() {
                        ("No matches", "")
                    } else if self.in_search {
                        ("Nothing found", "")
                    } else {
                        ("This folder is empty", "Drop files or folders here, or use New.")
                    };
                    ui.painter().rect_filled(
                        Rect::from_center_size(pos2(rect.center().x, rect.top() + 70.0), Vec2::splat(48.0)),
                        12.0,
                        p.muted,
                    );
                    icon("folder", 24.0, p.muted_fg)
                        .paint_at(ui, Rect::from_center_size(pos2(rect.center().x, rect.top() + 70.0), Vec2::splat(24.0)));
                    ui.painter().text(
                        pos2(rect.center().x, rect.top() + 112.0),
                        Align2::CENTER_CENTER,
                        title,
                        FontId::new(16.0, crate::theme::semibold()),
                        p.foreground,
                    );
                    ui.painter().text(
                        pos2(rect.center().x, rect.top() + 136.0),
                        Align2::CENTER_CENTER,
                        desc,
                        FontId::proportional(14.0),
                        p.muted_fg,
                    );
                }
                return None;
            }

            let mut sa = ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(y) = self.scroll_set.take() {
                sa = sa.vertical_scroll_offset(y);
            }
            let rows_h = ui.available_height();
            let _ = rows_h;
            let out = sa.show_rows(ui, ROW_H, n, |ui, range| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let pos = ctx.input(|i| i.pointer.hover_pos());
                for idx in range {
                    let e = &self.entries[self.view[idx]];
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                    let on = self.sel.contains(&e.path);
                    let drop = self.drop_target.as_deref() == Some(to_abs(&e.path).as_str());
                    if drop {
                        ui.painter().rect(rect.shrink(1.0), 0.0, p.accent, Stroke::new(2.0, p.primary), StrokeKind::Inside);
                    } else if on {
                        ui.painter().rect_filled(rect, 0.0, p.accent);
                    } else if pos.is_some_and(|q| rect.contains(q)) && self.drag.is_none() {
                        ui.painter().rect_filled(rect, 0.0, p.muted.gamma_multiply(0.7));
                    }
                    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0, p.border));
                    checkbox(ui, &p, pos2(rect.left() + 20.0, rect.center().y), Some(on), false);
                    let ix = rect.left() + CHECK_W + 8.0;
                    icon(if e.is_dir { "folder" } else { icon_for(&e.name) }, 18.0, p.muted_fg)
                        .paint_at(ui, Rect::from_center_size(pos2(ix + 9.0, rect.center().y), Vec2::splat(18.0)));
                    let nw = (size_x - (ix + 28.0) - 12.0).max(40.0);
                    let g = text_galley(ui, &e.name, FontId::proportional(14.0), p.foreground, nw);
                    if self.in_search {
                        let sub = text_galley(ui, &format!("/{}", dir_of(&e.path)), FontId::proportional(12.0), p.muted_fg, nw);
                        let total = g.size().y + sub.size().y;
                        ui.painter().galley(pos2(ix + 28.0, rect.center().y - total / 2.0), g.clone(), p.foreground);
                        ui.painter().galley(pos2(ix + 28.0, rect.center().y - total / 2.0 + g.size().y), sub, p.muted_fg);
                    } else {
                        ui.painter().galley(pos2(ix + 28.0, rect.center().y - g.size().y / 2.0), g.clone(), p.foreground);
                    }
                    if !e.is_dir {
                        let s = text_galley(ui, &fmt_size(e.size), FontId::proportional(14.0), p.muted_fg, SIZE_W - 16.0);
                        ui.painter().galley(pos2(when_x - 16.0 - s.size().x, rect.center().y - s.size().y / 2.0), s, p.muted_fg);
                    }
                    let d = text_galley(ui, &fmt_date(e.modified), FontId::proportional(14.0), p.muted_fg, WHEN_W - 16.0);
                    ui.painter().galley(pos2(when_x + 8.0, rect.center().y - d.size().y / 2.0), d, p.muted_fg);
                    self.row_rects.push((e.path.clone(), e.is_dir, rect));
                }
            });
            Some((out.inner_rect, out.state.clamped_offset().y, name_x))
        });
        let Some((inner, off, name_x)) = outer.inner else {
            return;
        };
        self.table_input(ui, inner, off, name_x, acts);
    }

    /// Everything pointer-driven in the table: select, shift/ctrl select, double-click, marquee, drag-move, context menu.
    fn table_input(&mut self, ui: &mut Ui, inner: Rect, off: f32, name_x: f32, acts: &mut Vec<Act>) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let mut hit = inner;
        hit.max.x -= 14.0; // leave the scrollbar alone
        let r = ui.interact(hit, Id::unique("table_hit"), Sense::click_and_drag());
        let n = self.view.len();
        let row_at = |pos: Pos2| -> Option<usize> {
            let i = ((pos.y - inner.top() + off) / ROW_H).floor();
            (i >= 0.0 && (i as usize) < n && inner.contains(pos)).then_some(i as usize)
        };
        let path_at = |s: &App, i: usize| s.entries[s.view[i]].path.clone();
        let mods = ctx.input(|i| i.modifiers);

        if (r.clicked() || r.secondary_clicked())
            && let Some(pos) = r.interact_pointer_pos()
        {
            match row_at(pos) {
                Some(i) => {
                    let path = path_at(self, i);
                    if r.secondary_clicked() {
                        if !self.sel.contains(&path) {
                            self.sel = [path.clone()].into();
                            self.anchor = Some(path);
                        }
                    } else if pos.x - inner.left() < CHECK_W {
                        if !self.sel.remove(&path) {
                            self.sel.insert(path.clone());
                        }
                        self.anchor = Some(path);
                    } else if mods.shift && self.anchor.is_some() {
                        let a = self.view.iter().position(|&k| Some(&self.entries[k].path) == self.anchor.as_ref());
                        if let Some(a) = a {
                            let (lo, hi) = (a.min(i), a.max(i));
                            self.sel = (lo..=hi).map(|k| path_at(self, k)).collect();
                        }
                    } else if mods.command {
                        if !self.sel.remove(&path) {
                            self.sel.insert(path.clone());
                        }
                        self.anchor = Some(path);
                    } else {
                        self.sel = [path.clone()].into();
                        self.anchor = Some(path);
                    }
                }
                None if r.secondary_clicked() || !mods.command => self.sel.clear(),
                None => {}
            }
        }
        if r.double_clicked()
            && let Some(i) = r.interact_pointer_pos().and_then(row_at)
        {
            let e = self.entries[self.view[i]].clone();
            self.open_entry(e);
            return;
        }

        if r.drag_started_by(egui::PointerButton::Primary)
            && let Some(o) = ctx.input(|i| i.pointer.press_origin())
        {
            let on_name = row_at(o).is_some_and(|i| {
                let e = &self.entries[self.view[i]];
                let tw = ui.painter().layout_no_wrap(e.name.clone(), FontId::proportional(14.0), p.foreground).size().x;
                o.x >= name_x && o.x <= name_x + 8.0 + 28.0 + tw
            });
            if on_name && !mods.command && !mods.shift {
                let i = row_at(o).unwrap();
                let path = path_at(self, i);
                if !self.sel.contains(&path) {
                    self.sel = [path.clone()].into();
                    self.anchor = Some(path);
                }
                self.drag = Some(Drag { kind: DragKind::Move });
            } else if !on_name {
                self.drag = Some(Drag {
                    kind: DragKind::Box {
                        start: o,
                        start_scroll: off,
                        base: if mods.command { self.sel.clone() } else { Default::default() },
                    },
                });
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.drag.is_some() {
            self.drag = None;
            self.drop_target = None;
        }
        if r.dragged()
            && let (Some(d), Some(pos)) = (&self.drag, ctx.input(|i| i.pointer.interact_pos()))
        {
            ctx.request_repaint();
            match &d.kind {
                DragKind::Move => {
                    let target = self.crumb_rects.iter().find(|(_, rc)| rc.contains(pos)).map(|(path, _)| path.clone()).or_else(|| {
                        row_at(pos)
                            .filter(|&i| self.entries[self.view[i]].is_dir && !self.sel.contains(&path_at(self, i)))
                            .map(|i| to_abs(&path_at(self, i)))
                    });
                    self.drop_target = target;
                    let label = plural(self.sel.len(), "item");
                    let g = ui.painter().layout_no_wrap(label, FontId::new(12.0, crate::theme::semibold()), p.primary_fg);
                    let rc = Rect::from_min_size(pos + vec2(14.0, 14.0), g.size() + vec2(20.0, 10.0));
                    let lp = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("ghost")));
                    lp.rect_filled(rc, 6.0, p.primary);
                    lp.galley(rc.min + vec2(10.0, 5.0), g, p.primary_fg);
                }
                DragKind::Box { start, start_scroll, base } => {
                    // autoscroll near the edges, keeping the start point glued to the content
                    if pos.y < inner.top() + 40.0 {
                        self.scroll_set = Some((off - 14.0).max(0.0));
                    } else if pos.y > inner.bottom() - 40.0 {
                        self.scroll_set = Some(off + 14.0);
                    }
                    let y0 = start.y - inner.top() + start_scroll;
                    let y1 = pos.y - inner.top() + off;
                    let (lo, hi) = (y0.min(y1), y0.max(y1));
                    let (a, b) = ((lo / ROW_H).floor().max(0.0) as usize, (hi / ROW_H).floor().max(0.0) as usize);
                    let mut sel = base.clone();
                    for k in a..=b.min(n.saturating_sub(1)) {
                        if k < n {
                            sel.insert(path_at(self, k));
                        }
                    }
                    self.sel = sel;
                    let rc = Rect::from_two_pos(pos2(start.x, inner.top() + y0 - off), pos);
                    let lp = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("marquee")));
                    lp.rect(rc, 0.0, p.primary.gamma_multiply(0.14), Stroke::new(1.0, p.primary), StrokeKind::Inside);
                }
            }
        }
        if r.drag_stopped() {
            if let Some(Drag { kind: DragKind::Move }) = self.drag.take()
                && let Some(t) = self.drop_target.take()
            {
                self.move_to(&t);
            }
            self.drop_target = None;
        }

        // right-click menu
        egui::Popup::context_menu(&r).show(|ui| {
            let (one, any) = (self.sel.len() == 1, !self.sel.is_empty());
            if menu_item(ui, &p, "eye", "Open", "", one, false) {
                let e = self.selected().remove(0);
                self.open_entry(e);
            }
            if menu_item(ui, &p, "download", "Download", "", any, false) {
                acts.push(Act::Download);
            }
            if menu_item(ui, &p, "pencil", "Rename", "F2", one, false) {
                acts.push(Act::Rename);
            }
            if menu_item(ui, &p, "trash-2", "Delete", "Del", any, true) {
                acts.push(Act::Delete);
            }
            ui.separator();
            if menu_item(ui, &p, "folder-plus", "New folder", "", true, false) {
                acts.push(Act::NewFolder);
            }
            if menu_item(ui, &p, "upload", "Upload files…", "", true, false) {
                acts.push(Act::UploadFiles);
            }
            if menu_item(ui, &p, "folder-up", "Upload folder…", "", true, false) {
                acts.push(Act::UploadDir);
            }
        });
    }

    /// Files dropped from the OS file manager (files and folders) upload into the current folder.
    pub fn drop_overlay(&mut self, ctx: &egui::Context) {
        let p = self.palette;
        let (hover, dropped) = ctx
            .input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>()));
        if hover {
            let rc = ctx.content_rect().shrink(12.0);
            let lp = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("dz")));
            lp.rect_filled(rc, 12.0, p.background.gamma_multiply(0.85));
            let pts = [rc.left_top(), rc.right_top(), rc.right_bottom(), rc.left_bottom(), rc.left_top()];
            lp.extend(egui::Shape::dashed_line(&pts, Stroke::new(2.0, p.primary), 10.0, 6.0));
            let text = if self.cur.is_some() { "Drop files or folders to upload here" } else { "Open a storage first" };
            lp.text(rc.center(), Align2::CENTER_CENTER, text, FontId::new(16.0, crate::theme::semibold()), p.foreground);
        }
        if !dropped.is_empty() {
            match &self.cur {
                Some(c) => {
                    let dest = c.path.clone();
                    self.start_upload(dropped, dest);
                }
                None => {
                    self.toast(ToastKind::Info, "Open a storage first", "Then drop files or folders onto its list.");
                }
            }
        }
    }
}
