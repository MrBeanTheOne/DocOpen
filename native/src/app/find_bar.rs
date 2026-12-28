//! The find and replace bar.
use super::App;
use super::widgets::{icon_button, name};
use crate::find::find_all;
use crate::theme::{Palette, icons};
use egui::*;
use std::ops::Range;

#[derive(Default)]
pub struct Find {
    pub query: String,
    pub with: String,
    pub replacing: bool,
    match_case: bool,
    pub focus: bool,
    pub hits: Vec<Range<usize>>,
    /// What `hits` were computed from: tab, text revision, query, match case.
    from: (u64, u64, String, bool),
}

impl App {
    /// Brings the hits up to date; true when they were stale.
    pub(super) fn refresh_hits(&mut self) -> bool {
        let (Some(f), t) = (&mut self.find, &mut self.tabs[self.active]) else { return false };
        let id = t.id;
        let Some(ed) = t.editor() else { return false };
        let from = (id, ed.buf.rev, f.query.clone(), f.match_case);
        if f.from == from {
            return false;
        }
        f.hits = find_all(ed.buf.text(), &f.query, f.match_case);
        f.from = from;
        true
    }

    /// Selects the next or previous hit, around the end if needed.
    pub(super) fn step(&mut self, forward: bool) {
        self.refresh_hits();
        let Some(f) = &self.find else { return };
        let Some(ed) = self.tabs[self.active].editor() else { return };
        let sel = ed.selection();
        let hit = if forward {
            f.hits.get(f.hits.partition_point(|h| h.start < sel.end.max(sel.start + 1).min(ed.buf.len()))).or(f.hits.first())
        } else {
            f.hits[..f.hits.partition_point(|h| h.end <= sel.start)].last().or(f.hits.last())
        };
        if let Some(h) = hit.cloned() {
            ed.select(h);
        }
    }

    pub(super) fn replace_one(&mut self) {
        self.refresh_hits();
        let Some(f) = &self.find else { return };
        let Some(ed) = self.tabs[self.active].editor() else { return };
        let sel = ed.selection();
        if f.hits.binary_search_by_key(&sel.start, |h| h.start).is_ok_and(|i| f.hits[i] == sel) {
            ed.replace(sel, &f.with.clone());
        }
        self.step_from_caret();
    }

    /// The first hit at or after the caret.
    pub(super) fn step_from_caret(&mut self) {
        self.refresh_hits();
        let Some(f) = &self.find else { return };
        let Some(ed) = self.tabs[self.active].editor() else { return };
        let at = ed.selection().start;
        if let Some(h) = f.hits.get(f.hits.partition_point(|h| h.start < at)).or(f.hits.first()).cloned() {
            ed.select(h);
        }
    }

    pub(super) fn replace_all(&mut self) {
        self.refresh_hits();
        let Some(f) = &self.find else { return };
        let (Some(first), Some(last)) = (f.hits.first(), f.hits.last()) else { return };
        let Some(ed) = self.tabs[self.active].editor() else { return };
        // One edit from the first hit to the last, so one Undo takes it all back.
        let (mut out, mut at) = (String::new(), first.start);
        for h in &f.hits {
            out.push_str(&ed.buf.text()[at..h.start]);
            out.push_str(&f.with);
            at = h.end;
        }
        ed.replace(first.start..last.end, &out);
        let n = f.hits.len();
        self.toast = Some((format!("Replaced {n} {}", if n == 1 { "match" } else { "matches" }), 0.0));
    }

    pub(super) fn find_bar(&mut self, ui: &mut Ui, pal: &Palette) {
        ui.painter().rect_filled(ui.max_rect(), 0.0, pal.bg);
        ui.painter().hline(ui.max_rect().x_range(), ui.max_rect().bottom(), Stroke::new(1.0, pal.border));
        let stale = self.refresh_hits();
        let Some(sel) = self.tabs[self.active].editor().map(|e| e.selection()) else { return };
        let Some(f) = &mut self.find else { return };
        let (mut next, mut prev, mut one, mut all, mut close, mut typed) = (false, false, false, false, false, false);
        let enter = |ui: &Ui, r: &Response| r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.scope_builder(UiBuilder::new().max_rect(ui.max_rect().shrink2(vec2(10.0, 0.0))).layout(Layout::left_to_right(Align::Center)), |ui| {
            let field = |ui: &mut Ui, text: &mut String, hint: &str| {
                name(&ui.add(TextEdit::singleline(text).hint_text(hint).desired_width(190.0).background_color(pal.button)), hint)
            };
            let q = field(ui, &mut f.query, "Find");
            if std::mem::take(&mut f.focus) {
                q.request_focus();
                if let Some(mut s) = TextEdit::load_state(ui.ctx(), q.id) {
                    s.cursor.set_char_range(Some(text_selection::CCursorRange::two(
                        text::CCursor::new(0),
                        text::CCursor::new(f.query.chars().count()),
                    )));
                    s.store(ui.ctx(), q.id);
                }
            }
            typed = q.changed();
            if enter(ui, &q) {
                if ui.input(|i| i.modifiers.shift) { prev = true } else { next = true }
                q.request_focus();
            }
            let count = match f.hits.binary_search_by_key(&sel.start, |h| h.start) {
                _ if f.query.is_empty() => String::new(),
                _ if f.hits.is_empty() => "No matches".into(),
                Ok(i) if f.hits[i] == sel => format!("{} of {}", i + 1, f.hits.len()),
                _ => format!("{} found", f.hits.len()),
            };
            ui.add_sized([84.0, 20.0], Label::new(RichText::new(count).color(pal.muted)));
            prev |= name(&ui.add(icon_button(icons::UP)), "Previous match").on_hover_text("Previous (Shift+F3)").clicked();
            next |= name(&ui.add(icon_button(icons::DOWN)), "Next match").on_hover_text("Next (F3)").clicked();
            typed |= ui.toggle_value(&mut f.match_case, "Aa").on_hover_text("Match case").changed();
            if f.replacing {
                ui.add_space(8.0);
                let w = field(ui, &mut f.with, "Replace with");
                if enter(ui, &w) {
                    one = true;
                    w.request_focus();
                }
                one |= ui.button("Replace").clicked();
                all = ui.button("All").on_hover_text("Replace every match").clicked();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close = name(&ui.add(icon_button(icons::CLOSE)), "Close find").on_hover_text("Close (Esc)").clicked();
            });
        });
        if typed || stale && self.find.as_ref().is_some_and(|f| f.from.2.is_empty()) {
            self.step_from_caret();
        }
        if next {
            self.step(true);
        }
        if prev {
            self.step(false);
        }
        if one {
            self.replace_one();
        }
        if all {
            self.replace_all();
        }
        if close {
            self.find = None;
            self.focus_editor = true;
        }
    }
}
