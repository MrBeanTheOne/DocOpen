//! The document area: the editor, where the caret is, passing notices.
use super::widgets::{context_menu, divider, item};
use super::{Act, App};
use crate::editor::PAD;
use crate::theme::{Palette, icons};
use egui::*;

impl App {
    pub(super) fn document(&mut self, ui: &mut Ui, pal: &Palette, acts: &mut Vec<Act>) {
        let t = &mut self.tabs[self.active];
        let id = Id::unique(("editor", t.id));
        let untitled = t.path.is_none();
        let Some(ed) = t.editor() else { return };
        ed.wrap = self.settings.word_wrap;
        ed.font = FontId::monospace(self.settings.font_size);
        if self.focus_editor {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let marks = self.find.as_ref().map_or(&[][..], |f| &f.hits);
        let foot = ui.max_rect().with_min_y(ui.max_rect().bottom() - 24.0);
        let area = ui.max_rect().with_max_y(foot.top());
        let r = ed.show(&mut ui.new_child(UiBuilder::new().max_rect(area)), id, marks);
        // A dialog that just closed still blocks the focus for a frame: ask until it sticks.
        if self.focus_editor && ui.memory(|m| m.has_focus(id)) {
            self.focus_editor = false;
        } else if self.focus_editor {
            ui.request_repaint();
        }
        context_menu(&r, |ui| {
            ui.set_min_width(200.0);
            let some = !ed.selection().is_empty();
            for (on, glyph, text, keys, cmd) in [
                (some, icons::CUT, "Cut", "Ctrl+X", ViewportCommand::RequestCut),
                (some, icons::COPY, "Copy", "Ctrl+C", ViewportCommand::RequestCopy),
                (true, icons::PASTE, "Paste", "Ctrl+V", ViewportCommand::RequestPaste),
            ] {
                ui.add_enabled_ui(on, |ui| {
                    if item(ui, glyph, text, keys) {
                        ui.memory_mut(|m| m.request_focus(id));
                        ui.send_viewport_cmd(cmd);
                    }
                });
            }
            divider(ui);
            if item(ui, ' ', "Select all", "Ctrl+A") {
                ed.select_all();
            }
        });
        if untitled && ed.buf.is_empty() {
            return self.start_page(ui, area, pal, acts);
        }
        let (line, column) = ed.buf.line_and_column(ed.cursor);
        let mut place = format!("Line {line}, column {column}");
        // Counting tens of megabytes would be felt in every frame.
        if (1..1 << 20).contains(&ed.selected().len()) {
            place = format!("{} selected     {place}", ed.selected().chars().count());
        }
        let at = foot.right_center() - vec2(PAD, 0.0);
        ui.painter().text(at, Align2::RIGHT_CENTER, place, FontId::proportional(12.0), pal.faint);
    }

    pub(super) fn show_toast(&mut self, ctx: &Context, pal: &Palette, now: f64) {
        let Some((text, since)) = &mut self.toast else { return };
        if *since == 0.0 {
            *since = now;
        }
        let left = *since + 5.0 - now;
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        Area::new(Id::unique("toast")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0)).interactable(false).show(ctx, |ui| {
            Frame::new().fill(pal.raised).stroke(Stroke::new(1.0, pal.border_strong)).corner_radius(8).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.label(text.as_str());
            });
        });
    }
}
