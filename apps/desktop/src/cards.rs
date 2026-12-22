//! Card view: folders drawn as stacks of papers inside a folder, files as tiles.
use crate::{app::*, files::Act, theme::Palette};
use egui::{
    Align2, Color32, CornerRadius, FontId, Galley, Painter, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use std::sync::Arc;

pub fn ext_color(name: &str) -> Color32 {
    let c = |h: u32| Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8);
    match ext_of(name).as_str() {
        "pdf" => c(0xe5484d),
        "doc" | "docx" => c(0x2b6cd4),
        "xls" | "xlsx" | "csv" => c(0x1f9d55),
        "ppt" | "pptx" => c(0xe8743b),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" => c(0xd6409f),
        "zip" | "rar" | "7z" | "tar" | "gz" => c(0xc8961e),
        "mp4" | "mkv" | "mov" | "avi" => c(0x0ea5a4),
        "mp3" | "wav" | "flac" => c(0x8b5cf6),
        "apk" => c(0x2fb36d),
        "php" | "js" | "ts" | "rs" | "py" | "sh" | "sql" | "html" | "css" | "json" => c(0x7a5cd6),
        _ => c(0x7b8794),
    }
}

fn text(painter: &Painter, s: &str, font: FontId, color: Color32, max_w: f32) -> Arc<Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_string(), font, color);
    job.wrap.max_width = max_w.max(8.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

/// How one card is drawn: hover amount `t` (0..1), how far things lift, and whether it is selected / a drop target.
#[derive(Clone, Copy)]
pub struct Look {
    pub t: f32,
    pub lift: f32,
    pub sel: bool,
    pub drop: bool,
    /// Papers peeking out of a folder: 0 (empty) to 3, from a quick look inside.
    pub papers: usize,
}

/// A folder: back panel, three papers that fan out with `t` (0..1, hover), front panel with the name.
pub fn paint_folder(g: &Painter, r: Rect, l: Look, color: Color32, name: &str, sub: &str, p: &Palette) {
    let Look { t, lift, sel, drop, papers } = l;
    let (w, h) = (r.width(), r.height());
    // The back panel stops short of the bottom: the front panel covers its lower part, so no sliver of the back colour
    // shows around the front's rounded bottom corners.
    let back = Rect::from_min_max(pos2(r.left(), r.top() + h * 0.09), pos2(r.right(), r.bottom() - 16.0));
    let back_r = CornerRadius { nw: 4, ne: 14, sw: 0, se: 0 };
    g.rect_filled(
        Rect::from_min_size(pos2(r.left(), back.top() - back.height() * 0.1), vec2(w * 0.4, back.height() * 0.14)),
        CornerRadius { nw: 9, ne: 9, sw: 0, se: 0 },
        color,
    );
    g.rect_filled(back, back_r, color);

    let (pw, ph) = (w * 0.64, h * 0.60);
    let base = pos2(r.left() + w * 0.16 + pw / 2.0, r.top() + h * 0.15 + ph / 2.0);
    let lerp = |a: f32, b: f32| a + (b - a) * t;
    // (dx%, dy_rest%, dy_hover_px, angle_rest°, angle_hover°, dx_hover%)
    for (i, (dx0, dy0, dx1, dy1, a0, a1)) in [
        (-0.08, 0.06 * ph, -0.18, -0.7 * lift, -7.0f32, -13.0f32),
        (0.0, 0.0, 0.0, -lift, 0.0, 0.0),
        (0.10, 0.04 * ph, 0.20, -0.6 * lift, 6.0, 12.0),
    ]
    .into_iter()
    .enumerate()
    {
        if papers < [2, 1, 3][i] {
            continue; // one paper in the middle, two with the left one, three with the right one
        }
        let c = base + vec2(lerp(dx0, dx1) * pw, lerp(dy0, dy1));
        let (s, co) = lerp(a0, a1).to_radians().sin_cos();
        let tf = |v: Vec2| c + vec2(v.x * co - v.y * s, v.x * s + v.y * co);
        let (hw, hh) = (pw / 2.0, ph / 2.0);
        let quad = |off: Vec2| vec![tf(vec2(-hw, -hh) + off), tf(vec2(hw, -hh) + off), tf(vec2(hw, hh) + off), tf(vec2(-hw, hh) + off)];
        g.add(Shape::convex_polygon(quad(vec2(0.0, 2.0)), Color32::from_black_alpha(35), Stroke::NONE));
        g.add(Shape::convex_polygon(quad(Vec2::ZERO), Color32::WHITE, Stroke::NONE));
        let line = Color32::from_gray(225);
        g.line_segment([tf(vec2(-hw + 10.0, -hh + 22.0)), tf(vec2(hw * 0.3, -hh + 22.0))], Stroke::new(3.0, line));
        g.line_segment([tf(vec2(-hw + 10.0, -hh + 31.0)), tf(vec2(-hw * 0.1, -hh + 31.0))], Stroke::new(3.0, line));
    }

    let front = Rect::from_min_max(pos2(r.left(), r.bottom() - h * 0.64), r.right_bottom());
    let fc = color.lerp_to_gamma(Color32::WHITE, 0.22);
    g.rect_filled(front, 14, fc);
    g.hline(front.shrink2(vec2(10.0, 0.0)).x_range(), front.top() + 0.5, Stroke::new(1.0, Color32::from_white_alpha(120)));
    let ng = text(g, name, FontId::new(15.0, crate::theme::semibold()), Color32::WHITE, w - 28.0);
    if sub.is_empty() {
        // smallest card size: just the folder's title
        g.galley(pos2(front.left() + 14.0, front.bottom() - 12.0 - ng.size().y), ng.clone(), Color32::WHITE);
    } else {
        let sg = text(g, sub, FontId::proportional(12.5), Color32::from_white_alpha(225), w - 28.0);
        g.galley(pos2(front.left() + 14.0, front.bottom() - 12.0 - sg.size().y - 2.0 - ng.size().y), ng.clone(), Color32::WHITE);
        g.galley(pos2(front.left() + 14.0, front.bottom() - 12.0 - sg.size().y), sg, Color32::WHITE);
    }
    if sel || drop {
        g.rect_stroke(
            r.expand(6.0),
            18.0,
            Stroke::new(3.0, if drop { p.primary } else { p.primary.gamma_multiply(0.55) }),
            StrokeKind::Outside,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_file(g: &Painter, r: Rect, l: Look, name: &str, q: &str, sub: &str, p: &Palette, thumb: Option<egui::TextureHandle>) {
    let Look { t, lift, sel, .. } = l;
    let r = r.translate(vec2(0.0, -lift * 0.35 * t));
    if t > 0.0 {
        g.rect_filled(r.translate(vec2(0.0, 8.0)).expand(-4.0), 14, Color32::from_black_alpha((26.0 * t) as u8));
    }
    g.rect(r, 14, p.card, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let badge = Rect::from_center_size(pos2(r.center().x, r.top() + r.height() * 0.36), vec2(52.0, 28.0));
    g.rect_filled(badge, 8, ext_color(name));
    let ext = ext_of(name);
    g.text(
        badge.center(),
        Align2::CENTER_CENTER,
        if ext.is_empty() { "file".into() } else { ext.chars().take(4).collect::<String>().to_uppercase() },
        FontId::new(12.0, crate::theme::semibold()),
        Color32::WHITE,
    );
    if let Some(t) = thumb {
        // over the badge, filling the part of the tile above the name
        let area = Rect::from_min_max(r.min + vec2(8.0, 8.0), pos2(r.right() - 8.0, r.top() + r.height() * 0.62 - 4.0));
        let size = t.resolution_vec2();
        let fit = size * (area.width() / size.x).min(area.height() / size.y);
        g.rect_filled(area, 6, p.card);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        g.image(t.id(), Rect::from_center_size(area.center(), fit), uv, Color32::WHITE);
    }
    let ng = crate::filters::name_galley(g, name, q, 14.0, p.foreground, r.width() - 24.0);
    let small = FontId::proportional(12.5);
    let sg = text(g, &crate::filters::middle(g, sub, &small, r.width() - 24.0), small.clone(), p.muted_fg, r.width() - 24.0);
    g.galley(pos2(r.center().x - ng.size().x / 2.0, r.top() + r.height() * 0.62), ng.clone(), p.foreground);
    g.galley(pos2(r.center().x - sg.size().x / 2.0, r.top() + r.height() * 0.62 + ng.size().y + 2.0), sg, p.muted_fg);
    if sel {
        g.rect_stroke(r.expand(3.0), 16.0, Stroke::new(3.0, p.primary.gamma_multiply(0.55)), StrokeKind::Outside);
    }
}

/// Used by the settings preview.
pub fn paint_sample(ui: &mut Ui, p: &Palette, s: &Settings) {
    let w = s.card_w;
    let (rect, r) = ui.allocate_exact_size(vec2(w + 40.0, w * 0.82 + s.lift + 30.0), Sense::hover());
    let t = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.18);
    let c = Rect::from_min_size(pos2(rect.left() + 20.0, rect.top() + s.lift + 10.0), vec2(w, w * 0.82));
    let color = Color32::from_rgb(s.folder[0], s.folder[1], s.folder[2]);
    paint_folder(ui.painter(), c, Look { t, lift: s.lift, sel: false, drop: false, papers: 3 }, color, "Sample folder", "Hover me", p);
}

impl App {
    pub(crate) fn cards(&mut self, ui: &mut Ui, acts: &mut Vec<Act>) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let n = self.p.view.len();
        if n == 0 {
            self.list_empty(ui, acts);
            return;
        }
        let (cw, lift) = (self.settings.card_w, self.settings.lift);
        let ch = cw * 0.82;
        let color = Color32::from_rgb(self.settings.folder[0], self.settings.folder[1], self.settings.folder[2]);
        let (gap, row_h) = (16.0, ch + lift + 28.0);
        let cols = (((ui.available_width() + gap) / (cw + gap)).floor() as usize).max(1);
        let rows = n.div_ceil(cols);
        let dragging = self.drag.is_some();
        let conn = self.p.cur.as_ref().map(|c| c.id.clone()).unwrap_or_default();
        let local = self.local_dir();
        let (q, places) = (self.p.f.name.trim().to_string(), self.places());
        let mut need: Vec<(String, String)> = vec![]; // folders whose contents we haven't peeked at yet
        let mut hits: Vec<(usize, Rect, egui::Response)> = vec![];
        let mut sa = ScrollArea::vertical().auto_shrink([false, false]);
        if let Some(y) = self.p.scroll_set.take() {
            sa = sa.vertical_scroll_offset(y);
        }
        ui.spacing_mut().item_spacing = Vec2::ZERO; // rows are exactly row_h apart, which the marquee relies on
        let mut back = None; // the empty space around the cards
        let out = sa.show_rows(ui, row_h, rows, |ui, range| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let cell = (ui.available_width() / cols as f32).max(cw);
            // registered before the cards so they stay on top of it
            let mut empty = ui.clip_rect();
            empty.max.x -= 14.0; // leave the scrollbar alone
            back = Some((ui.interact(empty, ui.scope_id().with("cards_empty"), Sense::click_and_drag()), ui.max_rect().left(), cell));
            for row in range {
                let (rr, _) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                for col in 0..cols {
                    let vi = row * cols + col;
                    if vi >= n {
                        break;
                    }
                    let e = self.p.entries[self.p.view[vi]].clone();
                    let r =
                        Rect::from_min_size(pos2(rr.left() + col as f32 * cell + (cell - cw) / 2.0, rr.top() + lift + 10.0), vec2(cw, ch));
                    let resp = ui.interact(r, ui.scope_id().with(("card", &e.path)), Sense::click_and_drag());
                    let t = ctx.animate_bool_with_time(resp.id.with("hover"), resp.hovered() && !dragging, 0.18);
                    let sel = self.p.sel.contains(&e.path);
                    if e.is_dir {
                        let drop = self.drop_target.as_deref() == Some(to_abs(&e.path).as_str());
                        let key = format!("{conn}|{}", e.path);
                        let seen = self.peek.get(&key).copied();
                        if seen.is_none() && !self.peeking.contains(&key) && !need.iter().any(|(k, _)| *k == key) {
                            need.push((key, e.path.clone()));
                        }
                        let sub = if self.p.in_search {
                            format!("/{}", dir_of(&e.path))
                        } else if seen == Some(0) {
                            "Empty".into()
                        } else if self.settings.card_w <= 80.5 {
                            String::new() // at the smallest card size only the title shows
                        } else {
                            "Folder".into()
                        };
                        paint_folder(ui.painter(), r, Look { t, lift, sel, drop, papers: seen.unwrap_or(0) }, color, &e.name, &sub, &p);
                    } else {
                        let thumb = local.as_deref().filter(|_| ui.is_rect_visible(r)).and_then(|d| self.thumb(d, &e));
                        let sub = if self.p.in_search { places.of(&e.path) } else { fmt_size(e.size) };
                        paint_file(ui.painter(), r, Look { t, lift, sel, drop: false, papers: 0 }, &e.name, &q, &sub, &p, thumb);
                    }
                    let resp = if self.p.in_search && !dragging {
                        resp.on_hover_text(format!("{}\n{}", e.name, places.of(&e.path)))
                    } else {
                        resp
                    };
                    hits.push((vi, r, resp));
                }
            }
        });

        if let Some((bg, left, cell)) = back {
            // content coordinates of a card: independent of scrolling, so the marquee also covers rows out of view
            let card = |vi: usize| {
                let (row, col) = (vi / cols, vi % cols);
                Rect::from_min_size(pos2(col as f32 * cell + (cell - cw) / 2.0, row as f32 * row_h + lift + 10.0), vec2(cw, ch))
            };
            self.cards_empty_input(ui, &bg, out.inner_rect, out.state.clamped_offset().y, left, card, acts);
        }

        if !need.is_empty()
            && let Ok((op, _)) = self.op_pub(&conn)
        {
            for (key, path) in need {
                self.peeking.insert(key.clone());
                let (sink, op) = (self.sink(), op.clone());
                self.rt.spawn(async move {
                    let n = crate::core::peek(&op, &path).await;
                    sink.send(Msg::Peek { key, n });
                });
            }
        }
        let mods = ctx.input(|i| i.modifiers);
        let path_at = |s: &App, i: usize| s.p.entries[s.p.view[i]].path.clone();
        for (vi, _, r) in &hits {
            let path = path_at(self, *vi);
            if r.secondary_clicked() && !self.p.sel.contains(&path) {
                self.p.sel = [path.clone()].into();
                self.p.anchor = Some(path.clone());
            } else if r.clicked() {
                if mods.shift && self.p.anchor.is_some() {
                    let a = self.p.view.iter().position(|&k| Some(&self.p.entries[k].path) == self.p.anchor.as_ref());
                    if let Some(a) = a {
                        let (lo, hi) = (a.min(*vi), a.max(*vi));
                        self.p.sel = (lo..=hi).map(|k| path_at(self, k)).collect();
                    }
                } else if mods.command {
                    if !self.p.sel.remove(&path) {
                        self.p.sel.insert(path.clone());
                    }
                    self.p.anchor = Some(path.clone());
                } else {
                    self.p.sel = [path.clone()].into();
                    self.p.anchor = Some(path.clone());
                }
            }
            if r.middle_clicked() && self.p.entries[self.p.view[*vi]].is_dir {
                self.new_tab(Some((conn.clone(), to_abs(&path))), false);
                return;
            }
            if r.double_clicked() {
                let e = self.p.entries[self.p.view[*vi]].clone();
                self.open_entry(e);
                return;
            }
            if r.drag_started_by(egui::PointerButton::Primary) {
                if !self.p.sel.contains(&path) {
                    self.p.sel = [path.clone()].into();
                    self.p.anchor = Some(path);
                }
                self.drag = Some(Drag { kind: DragKind::Move });
            }
            if r.dragged()
                && matches!(self.drag, Some(Drag { kind: DragKind::Move }))
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            {
                ctx.request_repaint();
                self.drop_target = self.crumb_rects.iter().find(|(_, rc)| rc.contains(pos)).map(|(p, _)| p.clone()).or_else(|| {
                    hits.iter()
                        .find(|(k, rc, _)| {
                            rc.contains(pos) && self.p.entries[self.p.view[*k]].is_dir && !self.p.sel.contains(&path_at(self, *k))
                        })
                        .map(|(k, _, _)| to_abs(&path_at(self, *k)))
                });
                self.drag_ghost(&ctx, pos);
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
            self.ctx_menu(r, acts);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.drag.is_some() {
            self.drag = None;
            self.drop_target = None;
        }
    }

    /// Empty space in card view: click away clears the selection, dragging draws a selection box, right-click opens the menu.
    #[allow(clippy::too_many_arguments)]
    fn cards_empty_input(
        &mut self,
        ui: &mut Ui,
        bg: &egui::Response,
        view: Rect,
        off: f32,
        left: f32,
        card: impl Fn(usize) -> Rect,
        acts: &mut Vec<Act>,
    ) {
        let p = self.palette;
        let ctx = ui.ctx().clone();
        let mods = ctx.input(|i| i.modifiers);
        if bg.secondary_clicked() || (bg.clicked() && !mods.command && !mods.shift) {
            self.p.sel.clear();
        }
        if bg.drag_started_by(egui::PointerButton::Primary)
            && let Some(start) = ctx.input(|i| i.pointer.press_origin())
        {
            let base = if mods.command || mods.shift { self.p.sel.clone() } else { Default::default() };
            self.drag = Some(Drag { kind: DragKind::Box { start, start_scroll: off, base } });
        }
        if bg.dragged()
            && let Some(Drag { kind: DragKind::Box { start, start_scroll, base } }) = &self.drag
            && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
        {
            ctx.request_repaint();
            // autoscroll near the edges, keeping the start point glued to the content
            if pos.y < view.top() + 40.0 {
                self.p.scroll_set = Some((off - 14.0).max(0.0));
            } else if pos.y > view.bottom() - 40.0 {
                self.p.scroll_set = Some(off + 14.0);
            }
            let origin = vec2(left, view.top() - off);
            let area = Rect::from_two_pos(pos2(start.x, start.y + start_scroll - off), pos);
            let in_content = Rect::from_two_pos(pos2(start.x, start.y + start_scroll) - vec2(left, view.top()), pos - origin);
            let mut sel = base.clone();
            for (vi, &i) in self.p.view.iter().enumerate() {
                if card(vi).intersects(in_content) {
                    sel.insert(self.p.entries[i].path.clone());
                }
            }
            self.p.sel = sel;
            let lp = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("marquee"))).with_clip_rect(view);
            lp.rect(area, 0.0, p.primary.gamma_multiply(0.14), egui::Stroke::new(1.0, p.primary), egui::StrokeKind::Inside);
        }
        if bg.drag_stopped() {
            self.drag = None;
        }
        self.ctx_menu(bg, acts);
    }
}
