//! Split view: a responsive grid of panels, plus snap-style drag of a storage card onto a layout.
use crate::app::*;
use egui::{Align2, Color32, FontId, Id, LayerId, Order, Pos2, Rect, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};

/// Panel rectangles for `n` panels wanting `pref` columns in `area`. Too narrow → fewer columns (4 in a row becomes 2×2),
/// too short → fewer rows. Returns the rects of the panels that fit; the last row shares its width equally.
pub fn grid(area: Rect, n: usize, pref: usize, min_w: f32, min_h: f32) -> Vec<Rect> {
    let fit_c = ((area.width() / min_w.max(1.0)).floor() as usize).max(1);
    let fit_r = ((area.height() / min_h.max(1.0)).floor() as usize).max(1);
    let mut cols = pref.min(fit_c).min(n).max(1);
    if n.div_ceil(cols) > fit_r {
        cols = fit_c.min(n); // wider instead of taller
    }
    let shown = n.min(cols * fit_r);
    let rows = shown.div_ceil(cols);
    (0..shown)
        .map(|k| {
            let (r, c) = (k / cols, k % cols);
            let in_row = cols.min(shown - r * cols);
            let (w, h) = (area.width() / in_row as f32, area.height() / rows as f32);
            Rect::from_min_size(pos2(area.left() + c as f32 * w, area.top() + r as f32 * h), vec2(w, h))
        })
        .collect()
}

/// True once a press on `r` has moved far enough to be a drag; a plain click must never count as one.
pub fn drag_moved(r: &egui::Response) -> bool {
    r.dragged_by(egui::PointerButton::Primary)
        && r.ctx.input(|i| i.pointer.press_origin().zip(i.pointer.latest_pos()).is_some_and(|(a, b)| a.distance(b) > 10.0))
}

/// (panels, columns) offered while dragging a storage card.
const SNAPS: [(usize, usize); 4] = [(2, 2), (3, 3), (4, 4), (4, 2)];

impl App {
    /// How many panels fit in a window of this size.
    pub fn capacity(&self, area: Rect) -> usize {
        grid(area, MAX_PANES, MAX_PANES, MIN_PANE_W, MIN_PANE_H).len()
    }

    pub fn set_layout(&mut self, n: usize, cols: usize) {
        self.max_cols = cols;
        self.set_panes(n);
    }

    pub fn open_in(&mut self, k: usize, id: &str) {
        self.page = Page::Browse;
        let id = id.to_string();
        self.visit(k, |a| a.browse(&id, "/"));
        self.set_active(k);
    }

    pub fn open_in_new_panel(&mut self, id: &str) {
        let n = self.panes.len();
        if n < MAX_PANES {
            self.set_layout(n + 1, n + 1);
            self.open_in(n, id);
        } else {
            self.open_in(self.active, id);
        }
    }

    pub fn panes_view(&mut self, ui: &mut Ui) {
        let area = ui.max_rect();
        let rects = grid(area, self.panes.len(), self.max_cols, MIN_PANE_W, MIN_PANE_H);
        if self.active >= rects.len() {
            self.set_active(rects.len() - 1);
        }
        if self.dialog.is_none()
            && self.card_drag.is_none()
            && let Some(pos) = ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten())
            && let Some(j) = self.pane_rects.iter().position(|r| r.contains(pos))
        {
            self.set_active(j);
        }
        self.pane_rects = rects.clone();
        let p = self.palette;
        let split = self.panes.len() > 1;
        for (i, r) in rects.iter().enumerate() {
            // every panel is its own Ui with its own id, so each keeps its own scroll position
            ui.scope_builder(UiBuilder::new().max_rect(*r).id_salt(("pane", i)), |col| {
                col.shrink_clip_rect(*r);
                self.visit(i, |a| {
                    a.tab_bar(col);
                    if a.p.cur.is_some() {
                        a.files_view(col)
                    } else if split {
                        a.pane_home(col)
                    } else {
                        a.home_view(col)
                    }
                });
            });
        }
        if split {
            let painter = ui.painter();
            for (i, r) in rects.iter().enumerate() {
                // one line between neighbours, not a box around each panel (that doubled every shared edge)
                if r.left() > area.left() + 1.0 {
                    painter.vline(r.left(), r.y_range(), Stroke::new(1.0, p.border));
                }
                if r.top() > area.top() + 1.0 {
                    painter.hline(r.x_range(), r.top(), Stroke::new(1.0, p.border));
                }
                if i == self.active {
                    painter.hline(r.x_range(), r.top() + 1.5, Stroke::new(3.0, p.primary));
                }
            }
        }
        if matches!(self.drag, Some(Drag { kind: DragKind::Move }))
            && let Some(pos) = ui.input(|i| i.pointer.latest_pos())
            && let Some(j) = rects.iter().position(|r| r.contains(pos))
            && j != self.active
        {
            let lp = ui.ctx().layer_painter(LayerId::new(Order::Foreground, Id::unique("copy_hint")));
            lp.rect(rects[j].shrink(4.0), 8.0, p.primary.gamma_multiply(0.08), Stroke::new(2.0, p.primary), StrokeKind::Inside);
        }
        if let Some(i) = self.close_req.take() {
            self.close_pane(i);
        }
        self.snap_drag(ui.ctx(), area, &rects);
    }

    /// While a storage card is dragged: a palette of layouts at the top (like Windows snap layouts) and the panels themselves
    /// are drop targets. The preview shows where the storage will land.
    fn snap_drag(&mut self, ctx: &egui::Context, area: Rect, rects: &[Rect]) {
        let Some(id) = self.card_drag.clone() else {
            ctx.animate_bool_with_time(Id::NULL.with("snap_in"), false, 0.0);
            return;
        };
        let p = self.palette;
        let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) else { return };
        ctx.request_repaint();
        let lp = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("snap")));
        let (tw, th, gap) = (84.0, 56.0, 10.0);
        let total = SNAPS.len() as f32 * tw + (SNAPS.len() as f32 + 1.0) * gap;
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        let k = ctx.animate_bool_with_time(Id::NULL.with("snap_in"), true, 0.18); // 0 → 1 while the layout bar slides down
        let ease = 1.0 - (1.0 - k).powi(3);
        let bar =
            Rect::from_min_size(pos2(area.center().x - total / 2.0, area.top() + 12.0 - (1.0 - ease) * 24.0), vec2(total, th + gap * 2.0));
        lp.rect(bar, 12.0, p.card.gamma_multiply(ease), Stroke::new(1.0, p.border.gamma_multiply(ease)), StrokeKind::Inside);
        let mut target: Option<(usize, usize, usize, Rect)> = None; // panels, cols, cell, preview rect
        for (t, &(n, cols)) in SNAPS.iter().enumerate() {
            let thumb = Rect::from_min_size(pos2(bar.left() + gap + t as f32 * (tw + gap), bar.top() + gap), vec2(tw, th));
            for (k, c) in grid(thumb, n, cols, 1.0, 1.0).iter().enumerate() {
                let hot = c.contains(pos);
                if hot {
                    target = Some((n, cols, k, grid(area, n, cols, MIN_PANE_W, MIN_PANE_H).get(k).copied().unwrap_or(area)));
                }
                lp.rect_filled(c.shrink(2.0), 4.0, if hot { p.primary } else { p.muted });
            }
        }
        let over_pane = rects.iter().position(|r| r.contains(pos)).filter(|_| self.panes.len() > 1 && !bar.contains(pos));
        if target.is_none()
            && let Some(j) = over_pane
        {
            target = Some((self.panes.len(), self.max_cols, j, rects[j]));
        }
        if target.is_none() && self.panes.len() == 1 && area.contains(pos) && !bar.contains(pos) {
            // like snapping a window to a screen edge: left half or right half
            let k = (pos.x > area.center().x) as usize;
            target = Some((2, 2, k, grid(area, 2, 2, MIN_PANE_W, MIN_PANE_H).get(k).copied().unwrap_or(area)));
        }
        if let Some((.., prev)) = target {
            lp.rect(prev.shrink(6.0), 12.0, p.primary.gamma_multiply(0.12), Stroke::new(2.0, p.primary), StrokeKind::Inside);
        }
        let name = self.conns.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
        // the carried card: grows in under the pointer, tilted toward the motion, with a soft shadow
        let sway = ctx.animate_value_with_time(Id::NULL.with("ghost_sway"), ctx.input(|i| i.pointer.delta().x).clamp(-24.0, 24.0), 0.12);
        let g = lp.layout_no_wrap(name, FontId::new(13.0, crate::theme::semibold()), p.foreground);
        let size = vec2((g.size().x + 64.0).max(150.0), 52.0) * (0.85 + 0.15 * ease);
        let rc = Rect::from_center_size(pos + vec2(sway * 0.8, 6.0), size);
        for (grow, a) in [(10.0, 10u8), (6.0, 16), (3.0, 24)] {
            lp.rect_filled(rc.translate(vec2(0.0, 6.0)).expand(grow), 14.0 + grow, Color32::from_black_alpha(a));
        }
        lp.rect(rc, 12.0, p.card, Stroke::new(2.0, p.primary), StrokeKind::Inside);
        for (dx, dy) in [(-3.5, -6.0), (3.5, -6.0), (-3.5, 0.0), (3.5, 0.0), (-3.5, 6.0), (3.5, 6.0)] {
            lp.circle_filled(rc.left_center() + vec2(18.0 + dx, dy), 1.6, p.muted_fg);
        }
        lp.galley(pos2(rc.left() + 36.0, rc.center().y - g.size().y / 2.0), g, p.foreground);
        if target.is_none() {
            lp.text(
                Pos2::new(area.center().x, bar.bottom() + 14.0),
                Align2::CENTER_TOP,
                "Drop on a layout to split",
                FontId::proportional(12.0),
                p.muted_fg,
            );
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.card_drag = None;
        } else if ctx.input(|i| i.pointer.any_released()) {
            self.card_drag = None;
            if let Some((n, cols, k, _)) = target {
                self.set_layout(n, cols);
                self.open_in(k, &id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn area(w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h))
    }
    #[test]
    fn four_in_a_row_wraps_to_two_by_two() {
        let wide = grid(area(1700.0, 800.0), 4, 4, 380.0, 300.0);
        assert!(wide.len() == 4 && wide.iter().all(|r| r.top() == 0.0), "one row when wide");
        let narrow = grid(area(900.0, 800.0), 4, 4, 380.0, 300.0);
        assert!(narrow.len() == 4 && narrow[2].top() == 400.0 && narrow[0].width() == 450.0, "2x2 when narrow");
    }
    #[test]
    fn last_row_fills_the_width_and_tiny_windows_drop_panels() {
        let three = grid(area(900.0, 800.0), 3, 2, 380.0, 300.0);
        assert!(three[2].width() == 900.0);
        assert_eq!(grid(area(500.0, 400.0), 4, 4, 380.0, 300.0).len(), 1);
    }
}
