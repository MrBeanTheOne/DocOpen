//! The notepad's text area. egui's own TextEdit lays out the whole file every frame
//! (140 ms per keystroke at 10 MB), so this one only ever touches the visible lines.
//!
//! The scroll position is a line number plus an offset into that line. Nothing needs
//! the height of the whole document, which makes word wrap as cheap as no wrap.
mod input;
mod view;

use crate::buffer::Buffer;
use view::View;
use egui::*;

/// Lines the text up with the first tab's title.
pub const PAD: f32 = 22.0;
const BAR: f32 = 12.0;

pub struct Editor {
    pub buf: Buffer,
    pub cursor: usize,
    /// Other end of the selection; equal to `cursor` when nothing is selected.
    pub anchor: usize,
    pub wrap: bool,
    pub font: FontId,
    /// First visible line and how far it is scrolled off the top, in points.
    top: usize,
    off: f32,
    left: f32,
    /// Caret shows at the end of a wrapped row instead of the start of the next one.
    row_end: bool,
    /// Column that Up/Down try to keep.
    goal_x: Option<f32>,
    /// Text an input method is still composing. Not in the buffer yet.
    preedit: String,
    reveal: bool,
    last_input: f64,
}

impl Editor {
    pub fn new(text: String) -> Self {
        Editor {
            buf: Buffer::new(text),
            cursor: 0,
            anchor: 0,
            wrap: true,
            font: FontId::monospace(14.0),
            top: 0,
            off: 0.0,
            left: 0.0,
            row_end: false,
            goal_x: None,
            preedit: String::new(),
            reveal: false,
            last_input: 0.0,
        }
    }

    pub fn selection(&self) -> std::ops::Range<usize> {
        self.cursor.min(self.anchor)..self.cursor.max(self.anchor)
    }

    pub fn selected(&self) -> &str {
        &self.buf.text()[self.selection()]
    }

    /// Selects a range and scrolls it into view.
    pub fn select(&mut self, range: std::ops::Range<usize>) {
        self.anchor = range.start;
        self.move_to(range.end, true);
        self.buf.seal();
    }

    /// Replaces the selection. Line breaks in `new` become the file's own kind.
    pub fn insert(&mut self, new: &str) {
        let new = if new.contains(['\r', '\n']) {
            new.replace("\r\n", "\n").replace('\r', "\n").replace('\n', self.buf.eol())
        } else {
            new.to_owned()
        };
        let r = self.selection();
        let end = r.start + new.len();
        self.buf.edit(r, &new, (self.anchor, self.cursor));
        self.move_to(end, false);
    }

    /// Replaces a range with exactly this text and leaves the caret after it.
    pub fn replace(&mut self, range: std::ops::Range<usize>, new: &str) {
        let end = range.start + new.len();
        self.buf.seal();
        self.buf.edit(range, new, (self.anchor, self.cursor));
        self.buf.seal();
        self.move_to(end, false);
    }

    pub fn select_all(&mut self) {
        self.buf.seal();
        (self.anchor, self.cursor) = (0, self.buf.len());
    }

    fn delete(&mut self, to: usize) {
        if self.selection().is_empty() {
            let r = self.cursor.min(to)..self.cursor.max(to);
            let start = r.start;
            self.buf.edit(r, "", (self.anchor, self.cursor));
            self.move_to(start, false);
        } else {
            self.insert("");
        }
    }

    pub fn undo(&mut self) {
        let sel = self.buf.undo();
        self.restore(sel);
    }

    pub fn redo(&mut self) {
        let sel = self.buf.redo();
        self.restore(sel);
    }

    fn restore(&mut self, sel: Option<(usize, usize)>) {
        if let Some((anchor, cursor)) = sel {
            self.move_to(cursor, false);
            self.anchor = anchor;
        }
    }

    fn move_to(&mut self, pos: usize, keep_anchor: bool) {
        self.cursor = pos;
        if !keep_anchor {
            self.anchor = pos;
        }
        self.row_end = false;
        self.goal_x = None;
        self.reveal = true;
    }

    /// Fills the available space. `marks` are search hits to highlight, in order.
    pub fn show(&mut self, ui: &mut Ui, id: Id, marks: &[std::ops::Range<usize>]) -> Response {
        let area = ui.available_rect_before_wrap();
        ui.advance_cursor_after_rect(area);
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let track = area.with_min_x(area.right() - BAR);
        let rect = Rect::from_min_max(area.min + vec2(PAD, 0.0), pos2(track.left(), area.bottom()));
        let v = View { rect, wrap_width: if self.wrap { rect.width().max(40.0) } else { f32::INFINITY } };

        let r = ui.interact(area.with_max_x(track.left()), id, Sense::click_and_drag());
        let now = ui.input(|i| i.time);
        let before = (self.cursor, self.anchor, self.buf.len());

        self.mouse(ui, &v, &r);
        let focused = r.has_focus();
        if focused {
            ui.memory_mut(|m| m.set_focus_lock_filter(id, input::KEYS));
            self.keys(ui, &v);
        }
        if before != (self.cursor, self.anchor, self.buf.len()) {
            self.last_input = now;
        }
        if std::mem::take(&mut self.reveal) {
            self.reveal_caret(ui, &v);
        }
        self.scrollbar(ui, &v, track, id.with("bar"));

        let (sel, visuals) = (self.selection(), ui.visuals().clone());
        let mut widest = 0.0_f32;
        let mut y = rect.top() - self.off;
        let mut line = self.top;
        while y < rect.bottom() && line < self.buf.line_count() {
            let g = self.galley(ui, &v, line);
            let origin = pos2(rect.left() - self.left, y);
            let range = self.buf.line(line);
            let first_mark = marks.partition_point(|m| m.end <= range.start);
            for m in marks[first_mark..].iter().take_while(|m| m.start < range.end) {
                self.highlight(ui, line, &g, origin, m, visuals.warn_fg_color.gamma_multiply(0.35));
            }
            if !sel.is_empty() && sel.start <= range.end && sel.end > range.start {
                self.highlight(ui, line, &g, origin, &sel, visuals.selection.bg_fill);
            }
            widest = widest.max(g.size().x);
            y += g.size().y;
            ui.painter().galley(origin, g, visuals.text_color());
            line += 1;
        }
        self.left = self.left.clamp(0.0, if self.wrap { 0.0 } else { (widest + PAD - rect.width()).max(0.0) });

        if focused {
            self.paint_caret(ui, &v, now, id);
        }
        r.widget_info(|| {
            // Screen readers get the current line, not 10 MB of text.
            let line = &self.buf.text()[self.buf.line(self.buf.line_of(self.cursor))];
            WidgetInfo::text_edit(true, line, line, "Text")
        });
        r
    }
}
