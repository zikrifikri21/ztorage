//! The file list: toolbar, filters, virtualized table, marquee selection, drag-move and OS drag-and-drop.
use crate::{
    app::*,
    explorer::Cmd,
    filters::{middle, name_galley, relevance},
    icons::icon,
    local::shell,
    ui::{self, Kind},
};
use chrono::{Local, NaiveDate, TimeZone};
use egui::{
    Align, Align2, Color32, FontId, Frame, Id, Layout, Margin, Order, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};

pub(crate) const ROW_H: f32 = 42.0;
const CHECK_W: f32 = 40.0;
const SIZE_W: f32 = 110.0;
const WHEN_W: f32 = 190.0;

fn day_start(d: NaiveDate) -> i64 {
    Local.from_local_datetime(&d.and_hms_opt(0, 0, 0).unwrap()).earliest().map(|x| x.timestamp()).unwrap_or(i64::MIN)
}

pub(crate) enum Act {
    NewFolder,
    UploadFiles,
    UploadDir,
    Refresh,
    Download,
    Rename,
    Delete,
    ClearSel,
    Deep,
    Rescan,
    WholeDrive,
    Reveal(String),
    ClearFilters,
    Sort(SortKey),
    Stop,
    Back,
    Do(Cmd),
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

pub(crate) fn menu_item(
    ui: &mut Ui,
    p: &crate::theme::Palette,
    ico: &str,
    label: &str,
    shortcut: &str,
    enabled: bool,
    danger: bool,
) -> bool {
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
        self.p.view_dirty = false;
        let q = self.p.f.name.to_lowercase();
        let types = self.p.f.types();
        let group = |w: &str| types.iter().any(|t| t == w || *t == format!("{w}s"));
        let (from, to) = (self.p.f.from.map(day_start), self.p.f.to.or(self.p.f.from).map(|d| day_start(d) + 86_400 - 1));
        let (smin, smax) = match self.p.f.size {
            SizeFilter::Any => (0, u64::MAX),
            SizeFilter::Small => (0, 1 << 20),
            SizeFilter::Medium => (1 << 20, 16 << 20),
            SizeFilter::Large => (16 << 20, (128 << 20) + 1),
            SizeFilter::Huge => ((128 << 20) + 1, u64::MAX),
        };
        let by_meta = from.is_some() || self.p.f.size != SizeFilter::Any; // folders carry no size/date, so these filters hide them
        let mut v: Vec<usize> = self
            .p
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
        let (key, asc, ents, search) = (self.p.sort_key, self.p.sort_asc, &self.p.entries, self.p.in_search);
        let q = q.trim();
        v.sort_by(|&a, &b| {
            let (a, b) = (&ents[a], &ents[b]);
            let o = match key {
                SortKey::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortKey::Size => a.size.cmp(&b.size),
                SortKey::Modified => a.modified.cmp(&b.modified),
                SortKey::Location => dir_of(&a.path).to_lowercase().cmp(&dir_of(&b.path).to_lowercase()),
                SortKey::Relevance => relevance(&a.name, q).cmp(&relevance(&b.name, q)).then(b.modified.cmp(&a.modified)),
            };
            let o = if asc { o } else { o.reverse() };
            // folders stay on top, except among search results where the best match leads
            if search { o } else { b.is_dir.cmp(&a.is_dir).then(o) }
        });
        self.p.view = v;
    }

    pub fn files_view(&mut self, ui: &mut Ui) {
        let p = self.palette;
        let mut acts: Vec<Act> = vec![];
        let pad = if self.panes.len() > 1 { 12 } else { PAGE_PAD as i8 };
        if self.p.view_dirty {
            self.rebuild_view();
        }
        Frame::new().inner_margin(Margin::same(pad)).show(ui, |ui| {
            let w0 = ui.available_width();
            ui.spacing_mut().item_spacing = vec2(8.0, 10.0);
            if self.panes.len() > 1 {
                ui.horizontal(|ui| {
                    self.breadcrumb(ui); // each panel has its own clickable path
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.close_button(ui));
                });
                ui.set_max_width(w0);
            }
            self.toolbar(ui, &mut acts);
            self.filter_row(ui, &mut acts);
            ui.set_max_width(w0); // egui widens a Ui when a row overflows; keep everything below inside the panel
            self.status_line(ui, &mut acts);
            if let Some((title, msg)) = self.p.error.clone() {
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
            if self.cards_on() {
                self.cards(ui, &mut acts);
            } else {
                self.table(ui, &mut acts);
            }
        });
        for a in acts {
            match a {
                Act::NewFolder => self.ask_new_folder(),
                Act::UploadFiles => self.pick(Pick::Files),
                Act::UploadDir => self.pick(Pick::Folders),
                Act::Refresh => self.refresh(),
                Act::Download => {
                    if !self.p.sel.is_empty() {
                        self.pick(Pick::DownloadTo)
                    }
                }
                Act::Rename => self.ask_rename(),
                Act::Delete => self.ask_delete(false),
                Act::Do(c) => self.command(c),
                Act::ClearSel => self.p.sel.clear(),
                Act::Deep => self.deep_search(),
                Act::Rescan => {
                    if self.p.in_search {
                        if self.p.f.name.trim().is_empty() && self.p.f.types().is_empty() {
                            self.refresh_force(); // nothing left to search for
                        } else {
                            self.deep_search();
                        }
                    }
                }
                Act::WholeDrive => self.search_whole_drive(),
                Act::Reveal(path) => self.reveal(&path),
                Act::ClearFilters => {
                    self.p.f.reset();
                    // among search results the name is the search itself, not one of the filters
                    if self.p.in_search {
                        self.p.f.name = self.p.query.clone();
                    }
                    self.p.view_dirty = true;
                }
                Act::Sort(k) => {
                    self.p.sort_asc = if self.p.sort_key == k { !self.p.sort_asc } else { true };
                    self.p.sort_key = k;
                    self.p.view_dirty = true;
                }
                Act::Stop => self.stop_search(),
                Act::Back => self.refresh_force(),
            }
        }
    }

    fn refresh_force(&mut self) {
        if let Some(c) = &self.p.cur {
            let (id, path) = (c.id.clone(), c.path.clone());
            self.browse(&id, &path);
        }
    }

    fn toolbar(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        ui.horizontal(|ui| {
            if !self.p.in_search {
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
                    if self.local_dir().is_some() && menu_item(ui, &p, "file", "Paste", "Ctrl V", true, false) {
                        acts.push(Act::Do(Cmd::Paste));
                    }
                });
            }
            if self.p.in_search {
                if ui::button(ui, &p, Kind::Outline, Some("refresh"), "Search again").clicked() {
                    acts.push(Act::Deep);
                }
            } else if ui::icon_button(ui, &p, Kind::Outline, "refresh", "Refresh").clicked() {
                acts.push(Act::Refresh);
            }
            self.view_switch(ui);
            if !self.p.sel.is_empty() {
                let narrow = ui.available_width() < 520.0;
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // narrow panels get icon-only buttons so nothing overlaps
                    let one = self.p.sel.len() == 1;
                    let b = |ui: &mut Ui, kind: Kind, ico: &str, label: &str, on: bool| {
                        let r = if narrow {
                            ui.add_enabled(
                                on,
                                egui::Button::image(icon(
                                    ico,
                                    16.0,
                                    if kind == Kind::Destructive { p.destructive_fg } else { p.foreground },
                                ))
                                .min_size(vec2(34.0, 34.0))
                                .corner_radius(8)
                                .fill(if kind == Kind::Destructive {
                                    p.destructive
                                } else {
                                    Color32::TRANSPARENT
                                }),
                            )
                            .on_hover_text(label)
                        } else {
                            ui.add_enabled(
                                on,
                                egui::Button::image_and_text(
                                    icon(ico, 16.0, if kind == Kind::Destructive { p.destructive_fg } else { p.foreground }),
                                    RichText::new(label).color(if kind == Kind::Destructive { p.destructive_fg } else { p.foreground }),
                                )
                                .corner_radius(8)
                                .min_size(vec2(0.0, 36.0))
                                .fill(if kind == Kind::Destructive {
                                    p.destructive
                                } else {
                                    Color32::TRANSPARENT
                                }),
                            )
                        };
                        r.clicked()
                    };
                    if b(ui, Kind::Ghost, "x", "Clear", true) {
                        acts.push(Act::ClearSel);
                    }
                    if b(ui, Kind::Destructive, "trash-2", "Delete", true) {
                        acts.push(Act::Delete);
                    }
                    if b(ui, Kind::Outline, "pencil", "Rename", one) {
                        acts.push(Act::Rename);
                    }
                    if b(ui, Kind::Outline, "download", "Download", true) {
                        acts.push(Act::Download);
                    }
                    ui::badge(ui, &p, &format!("{} selected", self.p.sel.len()));
                });
            }
        });
    }

    fn table(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let h = ui.available_height().max(160.0);
        let n = self.p.view.len();
        let search = self.p.in_search;
        let q = self.p.f.name.trim().to_string();
        let places = self.places();
        let mut loc_w = 0.0;
        let sel_count = self.p.view.iter().filter(|&&i| self.p.sel.contains(&self.p.entries[i].path)).count();
        let outer = Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.border)).corner_radius(12).show(ui, |ui| {
            ui.set_height(h - 2.0);
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let w = ui.available_width();
            // narrow panels drop the Modified, then the Size, column so the name keeps room
            let when_w = if w < 640.0 {
                0.0
            } else if search {
                120.0
            } else {
                WHEN_W
            };
            let size_w = if w < 430.0 {
                0.0
            } else if search {
                90.0
            } else {
                SIZE_W
            };
            if search && w >= 560.0 {
                loc_w = (w * 0.28).min(360.0);
            }
            // header
            let (hr, _) = ui.allocate_exact_size(vec2(w, 40.0), Sense::hover());
            let name_x = hr.left() + CHECK_W;
            let size_x = hr.right() - when_w - size_w;
            let loc_x = size_x - loc_w;
            let when_x = hr.right() - when_w;
            let hid = ui.scope_id().with("hdr");
            let all = ui.interact(Rect::from_min_size(hr.min, vec2(CHECK_W, 40.0)), hid.with("all"), Sense::click());
            checkbox(ui, &p, pos2(hr.left() + 20.0, hr.center().y), Some(n > 0 && sel_count == n), sel_count > 0 && sel_count < n);
            if all.clicked() {
                if sel_count == n {
                    self.p.sel.clear();
                } else {
                    self.p.sel = self.p.view.iter().map(|&i| self.p.entries[i].path.clone()).collect();
                }
            }
            for (k, label, x0, x1, right) in [
                (SortKey::Name, "Name", name_x, loc_x, false),
                (SortKey::Location, "Location", loc_x, size_x, false),
                (SortKey::Size, "Size", size_x, when_x, true),
                (SortKey::Modified, "Modified", when_x, hr.right(), false),
            ] {
                if x1 - x0 <= 0.0 {
                    continue;
                }
                let r = ui
                    .interact(Rect::from_min_max(pos2(x0, hr.top()), pos2(x1, hr.bottom())), hid.with(label), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), p.muted_fg);
                let gx = if right { x1 - 16.0 - g.size().x } else { x0 + 8.0 };
                let arrow = self.p.sort_key == k;
                let gw = g.size().x;
                ui.painter().galley(pos2(gx, hr.center().y - g.size().y / 2.0), g, p.muted_fg);
                if arrow {
                    icon(if self.p.sort_asc { "chevron-up" } else { "chevron-down" }, 12.0, p.muted_fg)
                        .paint_at(ui, Rect::from_center_size(pos2(gx + gw + 10.0, hr.center().y), Vec2::splat(12.0)));
                }
                if r.clicked() {
                    acts.push(Act::Sort(k));
                }
            }
            ui.painter().hline(hr.x_range(), hr.bottom(), Stroke::new(1.0, p.border));

            if n == 0 {
                self.list_empty(ui, acts);
                return None;
            }

            let mut sa = ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(y) = self.p.scroll_set.take() {
                sa = sa.vertical_scroll_offset(y);
            }
            let local_dir = self.local_dir();
            let out = sa.show_rows(ui, ROW_H, n, |ui, range| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let pos = ctx.input(|i| i.pointer.hover_pos());
                for idx in range {
                    let e = &self.p.entries[self.p.view[idx]].clone();
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                    let on = self.p.sel.contains(&e.path);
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
                    let mark = Rect::from_center_size(pos2(ix + 9.0, rect.center().y), Vec2::splat(18.0));
                    // local images, videos and PDFs show their picture instead of the icon (cloud keeps the icon)
                    let pic = local_dir.as_deref().filter(|_| !e.is_dir && ui.is_rect_visible(rect)).and_then(|d| self.thumb(d, e));
                    if let Some(t) = pic {
                        let s = t.resolution_vec2();
                        let fit = s * (24.0 / s.x.max(s.y));
                        ui.painter().image(
                            t.id(),
                            Rect::from_center_size(mark.center(), fit),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else {
                        icon(if e.is_dir { "folder" } else { icon_for(&e.name) }, 18.0, p.muted_fg).paint_at(ui, mark);
                    }
                    let nw = (loc_x - (ix + 28.0) - 12.0).max(40.0);
                    let g = name_galley(ui.painter(), &e.name, &q, 14.0, p.foreground, nw);
                    if search && loc_w == 0.0 {
                        // too narrow for a column: the location goes under the name
                        let sub = text_galley(ui, &places.of(&e.path), FontId::proportional(12.0), p.muted_fg, nw);
                        let total = g.size().y + sub.size().y;
                        ui.painter().galley(pos2(ix + 28.0, rect.center().y - total / 2.0), g.clone(), p.foreground);
                        ui.painter().galley(pos2(ix + 28.0, rect.center().y - total / 2.0 + g.size().y), sub, p.muted_fg);
                    } else {
                        ui.painter().galley(pos2(ix + 28.0, rect.center().y - g.size().y / 2.0), g.clone(), p.foreground);
                    }
                    if loc_w > 0.0 {
                        let font = FontId::proportional(13.0);
                        let t = middle(ui.painter(), &places.of(&e.path), &font, loc_w - 16.0);
                        let l = ui.painter().layout_no_wrap(t, font, p.muted_fg);
                        ui.painter().galley(pos2(loc_x + 8.0, rect.center().y - l.size().y / 2.0), l, p.muted_fg);
                    }
                    if !e.is_dir && size_w > 0.0 {
                        let s = text_galley(ui, &fmt_size(e.size), FontId::proportional(14.0), p.muted_fg, size_w - 16.0);
                        ui.painter().galley(pos2(when_x - 16.0 - s.size().x, rect.center().y - s.size().y / 2.0), s, p.muted_fg);
                    }
                    if when_w > 0.0 {
                        let when = fmt_date(e.modified);
                        let when = if search { when.rsplit_once(", ").map_or(when.as_str(), |(d, _)| d) } else { &when };
                        let d = text_galley(ui, when, FontId::proportional(14.0), p.muted_fg, when_w - 16.0);
                        ui.painter().galley(pos2(when_x + 8.0, rect.center().y - d.size().y / 2.0), d, p.muted_fg);
                    }
                }
            });
            let off = out.state.clamped_offset().y;
            (self.p.off, self.p.view_h) = (off, out.inner_rect.height());
            let loc = (loc_w > 0.0).then_some((loc_x, loc_x + loc_w));
            Some((out.inner_rect, off, name_x, loc))
        });
        let Some((inner, off, name_x, loc)) = outer.inner else {
            return;
        };
        self.table_input(ui, inner, off, name_x, loc, acts);
    }

    /// Everything pointer-driven in the table: select, shift/ctrl select, double-click, marquee, drag-move, context menu.
    #[allow(clippy::too_many_arguments)]
    fn table_input(&mut self, ui: &mut Ui, inner: Rect, off: f32, name_x: f32, loc: Option<(f32, f32)>, acts: &mut Vec<Act>) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let mut hit = inner;
        hit.max.x -= 14.0; // leave the scrollbar alone
        let r = ui.interact(hit, Id::unique("table_hit"), Sense::click_and_drag());
        let n = self.p.view.len();
        let row_at = |pos: Pos2| -> Option<usize> {
            let i = ((pos.y - inner.top() + off) / ROW_H).floor();
            (i >= 0.0 && (i as usize) < n && inner.contains(pos)).then_some(i as usize)
        };
        let path_at = |s: &App, i: usize| s.p.entries[s.p.view[i]].path.clone();
        let mods = ctx.input(|i| i.modifiers);

        // the Location column is a link to the folder that holds the file
        if let Some((x0, x1)) = loc
            && let Some(pos) = r.hover_pos()
            && pos.x >= x0
            && pos.x < x1
            && let Some(i) = row_at(pos)
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if r.clicked() {
                acts.push(Act::Reveal(path_at(self, i)));
                return;
            }
        }
        if (r.clicked() || r.secondary_clicked())
            && let Some(pos) = r.interact_pointer_pos()
        {
            match row_at(pos) {
                Some(i) => {
                    let path = path_at(self, i);
                    if r.secondary_clicked() {
                        if !self.p.sel.contains(&path) {
                            self.p.sel = [path.clone()].into();
                            self.p.anchor = Some(path);
                        }
                    } else if pos.x - inner.left() < CHECK_W {
                        if !self.p.sel.remove(&path) {
                            self.p.sel.insert(path.clone());
                        }
                        self.p.anchor = Some(path);
                    } else if mods.shift && self.p.anchor.is_some() {
                        let a = self.p.view.iter().position(|&k| Some(&self.p.entries[k].path) == self.p.anchor.as_ref());
                        if let Some(a) = a {
                            let (lo, hi) = (a.min(i), a.max(i));
                            self.p.sel = (lo..=hi).map(|k| path_at(self, k)).collect();
                        }
                    } else if mods.command {
                        if !self.p.sel.remove(&path) {
                            self.p.sel.insert(path.clone());
                        }
                        self.p.anchor = Some(path);
                    } else {
                        self.p.sel = [path.clone()].into();
                        self.p.anchor = Some(path);
                    }
                }
                None if r.secondary_clicked() || !mods.command => self.p.sel.clear(),
                None => {}
            }
        }
        if r.middle_clicked()
            && let Some(i) = r.interact_pointer_pos().and_then(row_at)
            && self.p.entries[self.p.view[i]].is_dir
            && let Some(id) = self.p.cur.as_ref().map(|c| c.id.clone())
        {
            let path = to_abs(&path_at(self, i));
            self.new_tab(Some((id, path)), false);
            return;
        }
        if r.double_clicked()
            && let Some(i) = r.interact_pointer_pos().and_then(row_at)
        {
            let e = self.p.entries[self.p.view[i]].clone();
            self.open_entry(e);
            return;
        }

        if r.drag_started_by(egui::PointerButton::Primary)
            && let Some(o) = ctx.input(|i| i.pointer.press_origin())
        {
            let on_name = row_at(o).is_some_and(|i| {
                let e = &self.p.entries[self.p.view[i]];
                let tw = ui.painter().layout_no_wrap(e.name.clone(), FontId::proportional(14.0), p.foreground).size().x;
                o.x >= name_x && o.x <= name_x + 8.0 + 28.0 + tw
            });
            if on_name && !mods.command && !mods.shift {
                let i = row_at(o).unwrap();
                let path = path_at(self, i);
                if !self.p.sel.contains(&path) {
                    self.p.sel = [path.clone()].into();
                    self.p.anchor = Some(path);
                }
                self.drag = Some(Drag { kind: DragKind::Move });
            } else if !on_name {
                self.drag = Some(Drag {
                    kind: DragKind::Box {
                        start: o,
                        start_scroll: off,
                        base: if mods.command { self.p.sel.clone() } else { Default::default() },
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
                            .filter(|&i| self.p.entries[self.p.view[i]].is_dir && !self.p.sel.contains(&path_at(self, i)))
                            .map(|i| to_abs(&path_at(self, i)))
                    });
                    self.drop_target = target;
                    self.drag_ghost(&ctx, pos);
                }
                DragKind::Box { start, start_scroll, base } => {
                    // autoscroll near the edges, keeping the start point glued to the content
                    if pos.y < inner.top() + 40.0 {
                        self.p.scroll_set = Some((off - 14.0).max(0.0));
                    } else if pos.y > inner.bottom() - 40.0 {
                        self.p.scroll_set = Some(off + 14.0);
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
                    self.p.sel = sel;
                    let rc = Rect::from_two_pos(pos2(start.x, inner.top() + y0 - off), pos);
                    let lp = ctx.layer_painter(egui::LayerId::new(Order::Foreground, Id::unique("marquee")));
                    lp.rect(rc, 0.0, p.primary.gamma_multiply(0.14), Stroke::new(1.0, p.primary), StrokeKind::Inside);
                }
            }
        }
        if r.drag_stopped() {
            if matches!(self.drag, Some(Drag { kind: DragKind::Move }))
                && let Some(pos) = ctx.input(|i| i.pointer.latest_pos())
            {
                self.finish_move(pos);
            }
            self.drag = None;
            self.drop_target = None;
        }

        // right-click menu
        self.ctx_menu(&r, acts);

        if let Some(i) = r.hover_pos().and_then(row_at)
            && self.drag.is_none()
            && !egui::Popup::is_any_open(&ctx)
        {
            let e = self.p.entries[self.p.view[i]].clone();
            let tip = if self.p.in_search { format!("{}\n{}", e.name, self.places().of(&e.path)) } else { e.name };
            r.on_hover_text_at_pointer(tip);
        }
    }

    pub(crate) fn ctx_menu(&mut self, r: &egui::Response, acts: &mut Vec<Act>) {
        let p = self.palette;
        let local = self.local_dir().is_some();
        // Shift+right-click goes straight to the menu of Windows
        if local && r.secondary_clicked() && r.ctx.input(|i| i.modifiers.shift) {
            acts.push(Act::Do(Cmd::More));
            return;
        }
        egui::Popup::context_menu(r).show(|ui| {
            let (one, any) = (self.p.sel.len() == 1, !self.p.sel.is_empty());
            let dir = one && self.p.entries.iter().any(|e| e.is_dir && self.p.sel.contains(&e.path));
            let zip = self.p.sel.iter().any(|s| ext_of(s) == "zip");
            // actions run after the list is drawn: opening a folder here would pull the rows from under the caller
            let mut item = |ui: &mut Ui, ico: &str, label: &str, key: &str, on: bool, act: Act| {
                if menu_item(ui, &p, ico, label, key, on, matches!(act, Act::Delete)) {
                    acts.push(act);
                }
            };
            // as tall as the window allows, so the popup moves up instead of squeezing the list
            let tall = (ui.ctx().content_rect().height() - 40.0).max(200.0);
            ScrollArea::vertical().max_height(tall).min_scrolled_height(tall).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                item(ui, "eye", "Open", "Enter", one, Act::Do(Cmd::Open));
                if local {
                    if dir {
                        item(ui, "plus", "Open in new tab", "", true, Act::Do(Cmd::NewTab));
                    } else {
                        item(ui, "file", "Open with…", "", one, Act::Do(Cmd::OpenWith));
                        item(ui, "search", "Preview", "", one, Act::Do(Cmd::Preview));
                    }
                    ui.separator();
                    item(ui, "file", "Cut", "Ctrl X", any, Act::Do(Cmd::Cut));
                    item(ui, "file", "Copy", "Ctrl C", any, Act::Do(Cmd::Copy));
                    item(ui, "file", "Paste", "Ctrl V", true, Act::Do(Cmd::Paste));
                }
                item(ui, "download", "Download", "", any, Act::Download);
                item(ui, "pencil", "Rename", "F2", one, Act::Rename);
                item(ui, "trash-2", "Delete", "Del", any, Act::Delete);
                ui.separator();
                item(ui, "folder-plus", "New folder", "", true, Act::NewFolder);
                if local {
                    item(ui, "file-zip", "Compress to ZIP", "", any, Act::Do(Cmd::Compress));
                    if zip {
                        item(ui, "folder-up", "Extract here", "", true, Act::Do(Cmd::Extract));
                    }
                    ui.separator();
                    item(ui, "file", "Copy as path", "", true, Act::Do(Cmd::CopyPath));
                    item(
                        ui,
                        "folder",
                        if cfg!(target_os = "macos") { "Show in Finder" } else { "Show in Explorer" },
                        "",
                        true,
                        Act::Do(Cmd::Reveal),
                    );
                    item(ui, "columns", "Open terminal here", "", true, Act::Do(Cmd::Terminal));
                    item(ui, "info", "Properties", "", true, Act::Do(Cmd::Properties));
                    if cfg!(windows) {
                        item(ui, "sliders", "More options (Windows)", "Shift+R-click", true, Act::Do(Cmd::More));
                    }
                } else {
                    item(ui, "upload", "Upload files…", "", true, Act::UploadFiles);
                    item(ui, "folder-up", "Upload folder…", "", true, Act::UploadDir);
                }
            });
        });
    }

    pub(crate) fn drag_ghost(&self, ctx: &egui::Context, pos: Pos2) {
        let p = self.palette;
        let copy = self.pane_rects.iter().position(|r| r.contains(pos)).is_some_and(|j| j != self.active);
        let label = format!("{} {}", if copy { "Copy" } else { "Move" }, plural(self.p.sel.len(), "item"));
        let lp = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("ghost")));
        let g = lp.layout_no_wrap(label, FontId::new(12.0, crate::theme::semibold()), p.primary_fg);
        let rc = Rect::from_min_size(pos + vec2(14.0, 14.0), g.size() + vec2(20.0, 10.0));
        lp.rect_filled(rc, 6.0, p.primary);
        lp.galley(rc.min + vec2(10.0, 5.0), g, p.primary_fg);
    }

    /// Drag released at `pos`: onto another panel copies there, onto a folder or breadcrumb moves inside this storage.
    pub(crate) fn finish_move(&mut self, pos: Pos2) {
        let target = self.drop_target.take();
        self.drag = None;
        match self.pane_rects.iter().position(|r| r.contains(pos)) {
            Some(j) if j != self.active => self.copy_to_pane(j),
            _ => {
                if let Some(t) = target {
                    self.move_to(&t);
                }
            }
        }
    }

    /// Files dropped from the OS file manager (files and folders) upload into the current folder.
    pub fn drop_overlay(&mut self, ctx: &egui::Context) {
        if self.page == Page::Devices {
            return self.devices_drop(ctx);
        }
        let p = self.palette;
        let (hover, dropped) = ctx
            .input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect::<Vec<_>>()));
        if hover {
            let rc = ctx.content_rect().shrink(12.0);
            let lp = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, Id::unique("dz")));
            lp.rect_filled(rc, 12.0, p.background.gamma_multiply(0.85));
            let pts = [rc.left_top(), rc.right_top(), rc.right_bottom(), rc.left_bottom(), rc.left_top()];
            lp.extend(egui::Shape::dashed_line(&pts, Stroke::new(2.0, p.primary), 10.0, 6.0));
            let text = if self.p.cur.is_some() { "Drop files or folders to upload here" } else { "Open a storage first" };
            lp.text(rc.center(), Align2::CENTER_CENTER, text, FontId::new(16.0, crate::theme::semibold()), p.foreground);
        }
        if !dropped.is_empty() {
            // no pointer events arrive while another program drags over us, so ask Windows where the drop happened
            let at = shell::cursor_in_window()
                .map(|(x, y)| pos2(x as f32, y as f32) / ctx.pixels_per_point())
                .or_else(|| ctx.input(|i| i.pointer.latest_pos()));
            if let Some(j) = at.and_then(|pos| self.pane_rects.iter().position(|r| r.contains(pos))) {
                self.set_active(j);
            }
            if let Some(dest) = self.local_dir() {
                return self.drop_local(dest, dropped);
            }
            match &self.p.cur {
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
