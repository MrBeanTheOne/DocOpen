//! Where text is: finding positions, scrolling, and painting highlights and the caret.
use super::Editor;
use egui::text::{CCursor, CharIndex};
use egui::text_selection::visuals::paint_text_cursor;
use egui::*;
use std::sync::Arc;

/// Where text goes this frame.
pub struct View {
    pub rect: Rect,
    pub wrap_width: f32,
}

impl Editor {
    pub(super) fn galley(&self, ui: &Ui, v: &View, line: usize) -> Arc<Galley> {
        let text = self.buf.text()[self.buf.line(line)].to_owned();
        let mut job = text::LayoutJob::simple(text, self.font.clone(), Color32::PLACEHOLDER, v.wrap_width);
        job.sections.iter_mut().for_each(|s| s.format.line_height = Some(self.row_height()));
        ui.painter().layout_job(job)
    }

    pub(super) fn row_height(&self) -> f32 {
        (self.font.size * 1.4).round()
    }

    pub(super) fn height(&self, ui: &Ui, v: &View, line: usize) -> f32 {
        self.galley(ui, v, line).size().y
    }

    pub(super) fn to_ccursor(&self, line: usize, pos: usize, row_end: bool) -> CCursor {
        let r = self.buf.line(line);
        let index = self.buf.text()[r.start..pos.clamp(r.start, r.end)].chars().count();
        CCursor { index: CharIndex(index), prefer_next_row: !row_end }
    }

    pub(super) fn to_byte(&self, line: usize, c: CCursor) -> usize {
        let r = self.buf.line(line);
        let s = &self.buf.text()[r.clone()];
        let at = r.start + s.char_indices().nth(c.index.0).map_or(s.len(), |(i, _)| i);
        // Never stop inside an emoji or an accented letter.
        if at == r.start || at == r.end { at } else { self.buf.next(self.buf.prev(at)).min(at).max(self.buf.prev(self.buf.next(at))) }
    }

    /// Caret line and its rectangle relative to that line's top left corner.
    pub(super) fn caret(&self, ui: &Ui, v: &View) -> (usize, Rect) {
        let line = self.buf.line_of(self.cursor);
        let g = self.galley(ui, v, line);
        (line, g.pos_from_cursor(self.to_ccursor(line, self.cursor, self.row_end)))
    }

    /// Puts the caret at a point given relative to a line's top left corner.
    pub(super) fn place(&mut self, ui: &Ui, v: &View, line: usize, p: Vec2, keep_anchor: bool) {
        let c = self.galley(ui, v, line).cursor_from_pos(p);
        let goal = self.goal_x;
        self.move_to(self.to_byte(line, c), keep_anchor);
        self.row_end = !c.prefer_next_row;
        self.goal_x = goal;
    }

    pub(super) fn click(&mut self, ui: &Ui, v: &View, p: Pos2, keep_anchor: bool) {
        let mut y = v.rect.top() - self.off;
        let mut line = self.top;
        loop {
            let h = self.height(ui, v, line);
            if p.y < y + h || line + 1 == self.buf.line_count() {
                break;
            }
            y += h;
            line += 1;
        }
        self.goal_x = None;
        self.place(ui, v, line, vec2(p.x - v.rect.left() + self.left, (p.y - y).max(0.0)), keep_anchor);
    }

    pub(super) fn move_rows(&mut self, ui: &Ui, v: &View, rows: i32, keep_anchor: bool) {
        let (mut line, caret) = self.caret(ui, v);
        let x = self.goal_x.unwrap_or(caret.center().x);
        let mut y = caret.center().y;
        for _ in 0..rows.abs() {
            let g = self.galley(ui, v, line);
            let row = g.rows.iter().position(|r| y < r.max_y()).unwrap_or(g.rows.len() - 1);
            let target = if rows > 0 { row + 1 } else { row.wrapping_sub(1) };
            if let Some(r) = g.rows.get(target) {
                y = (r.min_y() + r.max_y()) / 2.0;
            } else if rows > 0 && line + 1 < self.buf.line_count() {
                line += 1;
                let r = &self.galley(ui, v, line).rows[0];
                y = (r.min_y() + r.max_y()) / 2.0;
            } else if rows < 0 && line > 0 {
                line -= 1;
                let g = self.galley(ui, v, line);
                let r = &g.rows[g.rows.len() - 1];
                y = (r.min_y() + r.max_y()) / 2.0;
            } else {
                // Already on the first or last row: go to the very start or end.
                return self.move_to(if rows > 0 { self.buf.len() } else { 0 }, keep_anchor);
            }
        }
        self.goal_x = Some(x);
        self.place(ui, v, line, vec2(x, y), keep_anchor);
    }

    pub(super) fn scroll_by(&mut self, ui: &Ui, v: &View, dy: f32) {
        self.off += dy;
        while self.off < 0.0 && self.top > 0 {
            self.top -= 1;
            self.off += self.height(ui, v, self.top);
        }
        self.off = self.off.max(0.0);
        loop {
            let h = self.height(ui, v, self.top);
            if self.off < h || self.top + 1 >= self.buf.line_count() {
                break;
            }
            self.off -= h;
            self.top += 1;
        }
        self.clamp(ui, v);
    }

    /// The scroll position that shows the last line at the bottom.
    pub(super) fn bottom(&self, ui: &Ui, v: &View) -> (usize, f32) {
        let mut room = v.rect.height();
        for line in (0..self.buf.line_count()).rev() {
            room -= self.height(ui, v, line);
            if room <= 0.0 {
                return (line, -room);
            }
        }
        (0, 0.0)
    }

    pub(super) fn clamp(&mut self, ui: &Ui, v: &View) -> (usize, f32) {
        let end = self.bottom(ui, v);
        if (self.top, self.off) > end {
            (self.top, self.off) = end;
        }
        end
    }

    pub(super) fn reveal_caret(&mut self, ui: &Ui, v: &View) {
        let (line, caret) = self.caret(ui, v);
        if self.wrap {
            self.left = 0.0;
        } else {
            let w = v.rect.width();
            self.left = self.left.clamp((caret.right() + 2.0 - w).max(0.0), caret.left().max(0.0));
        }
        if (line, caret.top()) < (self.top, self.off) {
            // Just above: scroll the least possible. Far above: bring it to the middle.
            let near = self.top - line < 3;
            (self.top, self.off) = (line, caret.top());
            return if near { self.clamp(ui, v); } else { self.scroll_by(ui, v, -v.rect.height() / 2.0) };
        }
        let mut y = -self.off;
        for l in self.top..line {
            y += self.height(ui, v, l);
            if y > v.rect.height() * 2.0 {
                (self.top, self.off) = (line, caret.top());
                return self.scroll_by(ui, v, -v.rect.height() / 2.0);
            }
        }
        let below = y + caret.bottom() - v.rect.height();
        if below > 0.0 {
            self.scroll_by(ui, v, below);
        }
    }

    pub(super) fn scrollbar(&mut self, ui: &Ui, v: &View, track: Rect, id: Id) {
        let (end_line, end_off) = self.clamp(ui, v);
        if (end_line, end_off) == (0, 0.0) {
            return;
        }
        let part = |s: &Self, line, off: f32| line as f32 + off / s.height(ui, v, line).max(1.0);
        let end = part(self, end_line, end_off);
        let shown = self.buf.line_count() as f32 - end;
        let size = (track.height() * shown / self.buf.line_count() as f32).clamp(28.0_f32.min(track.height()), track.height());
        let free = track.height() - size;
        let r = ui.interact(track, id, Sense::click_and_drag());
        if let Some(p) = r.interact_pointer_pos() {
            let at = ((p.y - track.top() - size / 2.0) / free.max(1.0)).clamp(0.0, 1.0) * end;
            self.top = at as usize;
            self.off = at.fract() * self.height(ui, v, self.top);
            self.clamp(ui, v);
        }
        let y = track.top() + free * (part(self, self.top, self.off) / end).min(1.0);
        let color = if r.hovered() || r.dragged() { ui.visuals().widgets.hovered.fg_stroke.color } else { ui.visuals().weak_text_color() };
        let thumb = Rect::from_min_size(pos2(track.left() + 3.0, y), vec2(track.width() - 6.0, size));
        ui.painter().rect_filled(thumb, 3.0, color.gamma_multiply(0.5));
    }

    /// Fills the part of a line that `span` covers.
    pub(super) fn highlight(&self, ui: &Ui, line: usize, g: &Galley, origin: Pos2, span: &std::ops::Range<usize>, color: Color32) {
        let from = self.to_ccursor(line, span.start, false).index.0;
        let to = self.to_ccursor(line, span.end, false).index.0;
        let past_end = span.end > self.buf.line(line).end;
        let mut first = 0;
        for (n, row) in g.rows.iter().enumerate() {
            let count = row.char_count_excluding_newline().0;
            let (a, b) = (from.clamp(first, first + count) - first, to.clamp(first, first + count) - first);
            // A selected line ending shows as a small tail.
            let tail = if past_end && n + 1 == g.rows.len() { row.height() * 0.4 } else { 0.0 };
            if b > a || tail > 0.0 {
                let (x0, x1) = (row.pos.x + row.x_offset(CharIndex(a)), row.pos.x + row.x_offset(CharIndex(b)) + tail);
                let area = Rect::from_min_max(pos2(x0, row.min_y()), pos2(x1, row.max_y()));
                ui.painter().rect_filled(area.translate(origin.to_vec2()), 0.0, color);
            }
            first += count;
        }
    }

    pub(super) fn paint_caret(&self, ui: &Ui, v: &View, now: f64, id: Id) {
        let (line, caret) = self.caret(ui, v);
        if line < self.top {
            return;
        }
        let mut y = v.rect.top() - self.off;
        for l in self.top..line {
            y += self.height(ui, v, l);
            if y > v.rect.bottom() {
                return;
            }
        }
        let mut caret = caret.translate(vec2(v.rect.left() - self.left, y));
        if !self.preedit.is_empty() {
            let g = ui.painter().layout_no_wrap(self.preedit.clone(), self.font.clone(), ui.visuals().strong_text_color());
            let area = Rect::from_min_size(caret.min, g.size());
            ui.painter().rect_filled(area, 0.0, ui.visuals().extreme_bg_color);
            ui.painter().hline(area.x_range(), area.bottom(), ui.visuals().text_cursor.stroke);
            ui.painter().galley(area.min, g, Color32::PLACEHOLDER);
            caret = caret.translate(vec2(area.width(), 0.0));
        }
        paint_text_cursor(ui, ui.painter(), caret, now - self.last_input);
        if ui.memory(|m| m.owns_ime_events(id)) {
            ui.output_mut(|o| {
                o.ime = Some(output::IMEOutput {
                    purpose: IMEPurpose::Normal,
                    rect: v.rect,
                    cursor_rect: caret,
                    should_interrupt_composition: false,
                })
            });
        }
    }
}
