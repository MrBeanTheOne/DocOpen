//! What the keyboard and mouse do in the editor.
use super::Editor;
use super::view::View;
use egui::*;

/// Keys the editor keeps for itself instead of moving the focus.
pub const KEYS: EventFilter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false };

impl Editor {
    pub(super) fn mouse(&mut self, ui: &Ui, v: &View, r: &Response) {
        if r.hovered() {
            ui.set_cursor_icon(CursorIcon::Text);
        }
        if r.contains_pointer() {
            let d = ui.input(|i| i.smooth_scroll_delta());
            self.left -= d.x;
            if d.y != 0.0 {
                self.scroll_by(ui, v, -d.y);
            }
        }
        if let Some(p) = r.interact_pointer_pos() {
            let shift = ui.input(|i| i.modifiers.shift);
            let left_down = ui.input(|i| i.pointer.primary_down());
            if ui.input(|i| i.pointer.primary_pressed()) {
                r.request_focus();
                self.buf.seal();
                self.click(ui, v, p, shift);
                self.reveal = false;
            } else if ui.input(|i| i.pointer.secondary_pressed()) {
                r.request_focus();
                let sel = self.selection();
                let old = (self.anchor, self.cursor, self.row_end);
                self.click(ui, v, p, false);
                self.reveal = false;
                if (sel.start..=sel.end).contains(&self.cursor) {
                    (self.anchor, self.cursor, self.row_end) = old; // keep it for the menu
                }
            } else if r.double_clicked() {
                let w = self.buf.word_at(self.cursor);
                (self.anchor, self.cursor) = (w.start, w.end);
            } else if r.triple_clicked() {
                let line = self.buf.line_of(self.cursor);
                self.anchor = self.buf.line(line).start;
                self.cursor = if line + 1 < self.buf.line_count() { self.buf.line(line + 1).start } else { self.buf.len() };
            } else if left_down && r.dragged() {
                // Past an edge: keep scrolling while the button is held.
                let over = (p.y - v.rect.bottom()).max(0.0) + (p.y - v.rect.top()).min(0.0);
                if over != 0.0 {
                    self.scroll_by(ui, v, over * 0.3);
                    ui.request_repaint();
                }
                self.click(ui, v, p, true);
                self.reveal = !self.wrap;
            }
        }
    }

    pub(super) fn keys(&mut self, ui: &Ui, v: &View) {
        for event in ui.input(|i| i.filtered_events(&KEYS)) {
            match event {
                Event::Copy if self.cursor != self.anchor => ui.copy_text(self.selected().to_owned()),
                Event::Cut if self.cursor != self.anchor => {
                    ui.copy_text(self.selected().to_owned());
                    self.buf.seal();
                    self.insert("");
                }
                Event::Paste(s) => {
                    self.buf.seal();
                    self.insert(&s);
                    self.buf.seal();
                }
                Event::Text(s) if !s.contains(['\r', '\n']) => self.insert(&s),
                Event::Ime(ImeEvent::Preedit { text, .. }) => self.preedit = text,
                Event::Ime(ImeEvent::Commit(s)) => {
                    self.preedit.clear();
                    if !s.is_empty() && !s.contains(['\r', '\n']) {
                        self.insert(&s);
                    }
                }
                Event::Key { key, pressed: true, modifiers, .. } => self.key(ui, v, key, modifiers),
                _ => {}
            }
        }
    }

    pub(super) fn key(&mut self, ui: &Ui, v: &View, key: Key, m: Modifiers) {
        let (shift, ctrl) = (m.shift, m.command);
        if m.alt {
            return;
        }
        let page = ((v.rect.height() / self.row_height()) as i32 - 1).max(1);
        let moved = |s: &mut Self, to| {
            s.buf.seal();
            s.move_to(to, shift);
        };
        match key {
            Key::ArrowLeft if ctrl => moved(self, self.buf.prev_word(self.cursor)),
            Key::ArrowRight if ctrl => moved(self, self.buf.next_word(self.cursor)),
            // Without Shift, an arrow first collapses the selection to that side.
            Key::ArrowLeft if !shift && self.cursor != self.anchor => moved(self, self.selection().start),
            Key::ArrowRight if !shift && self.cursor != self.anchor => moved(self, self.selection().end),
            Key::ArrowLeft => moved(self, self.buf.prev(self.cursor)),
            Key::ArrowRight => moved(self, self.buf.next(self.cursor)),
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => {
                self.buf.seal();
                let down = matches!(key, Key::ArrowDown | Key::PageDown);
                let rows = if matches!(key, Key::ArrowUp | Key::ArrowDown) { 1 } else { page };
                let sign = if down { 1 } else { -1 };
                if ctrl {
                    self.scroll_by(ui, v, (sign * rows) as f32 * self.row_height());
                } else {
                    self.move_rows(ui, v, sign * rows, shift);
                }
            }
            Key::Home if ctrl => moved(self, 0),
            Key::End if ctrl => moved(self, self.buf.len()),
            Key::Home | Key::End => {
                self.buf.seal();
                let line = self.buf.line_of(self.cursor);
                let g = self.galley(ui, v, line);
                let c = self.to_ccursor(line, self.cursor, self.row_end);
                let to = if key == Key::Home { g.cursor_begin_of_row(&c) } else { g.cursor_end_of_row(&c) };
                self.move_to(self.to_byte(line, to), shift);
                self.row_end = key == Key::End;
            }
            Key::Backspace => self.delete(if ctrl { self.buf.prev_word(self.cursor) } else { self.buf.prev(self.cursor) }),
            Key::Delete if !shift => self.delete(if ctrl { self.buf.next_word(self.cursor) } else { self.buf.next(self.cursor) }),
            Key::Enter if !ctrl => self.insert("\n"),
            Key::Tab if !ctrl && !shift => self.insert("\t"),
            Key::A if ctrl && !shift => self.select_all(),
            Key::Z if ctrl && shift => self.redo(),
            Key::Y if ctrl => self.redo(),
            Key::Z if ctrl => self.undo(),
            _ => {}
        }
    }
}
