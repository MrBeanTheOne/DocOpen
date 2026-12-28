//! Everything that asks or tells the user something on top of the window.
use super::App;
use super::docs::{Doc, Tab};
use super::widgets::{choice, primary_button, slider, switch_row};
use crate::canvas::{Pixels, WHITE};
use crate::picture::MAX_SIDE;
use crate::{autostart, snip};
use crate::state::Recovered;
use crate::theme::{self, Palette};
use crate::update;
use egui::*;

pub enum Dialog {
    /// Unsaved work in these tabs, which are about to close (and the app too, if `quit`).
    Unsaved { closing: Vec<u64>, quit: bool },
    /// Another program changed the file since this tab read it.
    Changed(u64),
    Recover(Vec<Recovered>),
    Error(String),
    Settings,
    /// Size of a new picture, or a new size for the one in this tab.
    Size { of: Option<u64>, w: usize, h: usize },
}

impl App {
    pub(super) fn dialogs(&mut self, ctx: &Context, pal: &Palette, accent: Color32) {
        let Some(dialog) = self.dialog.take() else { return };
        let primary = |ui: &mut Ui, text: &str| primary_button(ui, text, accent);
        let modal = Modal::new(Id::unique("dialog")).frame(Frame::window(&ctx.global_style()).inner_margin(20));
        // Each arm returns the dialog to keep showing, if any.
        let next = match dialog {
            Dialog::Error(text) => {
                let mut ok = false;
                let r = modal.show(ctx, |ui| {
                    ui.set_max_width(440.0);
                    ui.label(&text);
                    ui.add_space(12.0);
                    ok = primary(ui, "OK") || ui.input(|i| i.key_pressed(Key::Enter));
                });
                (!ok && !r.should_close()).then_some(Dialog::Error(text))
            }
            Dialog::Unsaved { closing, quit } => {
                let dirty: Vec<(u64, String)> =
                    self.tabs.iter().filter(|t| closing.contains(&t.id) && t.dirty()).map(|t| (t.id, t.title.clone())).collect();
                let (mut save, mut discard, mut cancel) = (false, false, false);
                let r = modal.show(ctx, |ui| {
                    ui.set_max_width(440.0);
                    if let [(_, title)] = &dirty[..] {
                        ui.heading(format!("Save changes to {title}?"));
                    } else {
                        ui.heading(format!("Save changes to {} files?", dirty.len()));
                        ui.add_space(4.0);
                        for (_, title) in &dirty {
                            ui.label(RichText::new(title).color(pal.muted));
                        }
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        save = primary(ui, if dirty.len() == 1 { "Save" } else { "Save all" }) || ui.input(|i| i.key_pressed(Key::Enter));
                        discard = ui.button("Don't save").clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                });
                if save {
                    // Stops at the first one that isn't saved; whatever went wrong is on screen then.
                    if dirty.iter().all(|(id, _)| self.save(ctx, *id, false, false)) {
                        self.close(&closing, quit);
                    }
                    self.dialog.take()
                } else if discard {
                    self.close(&closing, quit);
                    None
                } else {
                    (!cancel && !r.should_close()).then_some(Dialog::Unsaved { closing, quit })
                }
            }
            Dialog::Changed(id) => {
                let title = self.tabs.iter().find(|t| t.id == id).map_or("", |t| &t.title).to_owned();
                let (mut over, mut load, mut cancel) = (false, false, false);
                let r = modal.show(ctx, |ui| {
                    ui.set_max_width(440.0);
                    ui.heading(format!("{title} changed on disk"));
                    ui.add_space(4.0);
                    ui.label("Something else changed this file after you opened it. Saving replaces that version with yours.");
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        cancel = primary(ui, "Cancel");
                        over = ui.button("Replace it").clicked();
                        load = ui.button("Load it, drop my changes").clicked();
                    });
                });
                if over {
                    self.save(ctx, id, false, true);
                    self.dialog.take()
                } else if load {
                    if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                        self.reload(i);
                    }
                    self.dialog.take()
                } else {
                    (!cancel && !r.should_close()).then_some(Dialog::Changed(id))
                }
            }
            Dialog::Recover(docs) => {
                let (mut yes, mut no) = (false, false);
                modal.show(ctx, |ui| {
                    ui.set_max_width(440.0);
                    ui.heading("Restore unsaved work?");
                    ui.add_space(4.0);
                    ui.label("DocOpen didn't close normally last time. It kept these:");
                    for d in &docs {
                        let place = d.path.as_ref().map_or(String::new(), |p| p.display().to_string());
                        ui.label(RichText::new(&d.title).color(pal.muted)).on_hover_text(place);
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        yes = primary(ui, "Restore");
                        no = ui.button("Discard").clicked();
                    });
                });
                if yes {
                    self.restore(docs);
                    None
                } else if no {
                    self.recovery.clear();
                    None
                } else {
                    Some(Dialog::Recover(docs)) // no easy way out by accident
                }
            }
            Dialog::Size { of, mut w, mut h } => {
                let (mut ok, mut cancel) = (false, false);
                let r = modal.show(ctx, |ui| {
                    ui.heading(if of.is_some() { "Canvas size" } else { "New picture" });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let rest = &mut ui.visuals_mut().widgets.inactive;
                        (rest.weak_bg_fill, rest.bg_stroke) = (pal.bg, Stroke::new(1.0, pal.border_strong));
                        for (gap, label, side) in [(0.0, "Width", &mut w), (8.0, "Height", &mut h)] {
                            ui.add_space(gap);
                            let label = ui.label(RichText::new(label).color(pal.muted));
                            ui.add(DragValue::new(side).range(1..=MAX_SIDE).suffix(" px")).labelled_by(label.id);
                        }
                    });
                    if of.is_some() {
                        ui.add_space(4.0);
                        ui.label(RichText::new("The picture stays at the top left.").color(pal.muted));
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        // Enter in a number field only finishes the number.
                        let typing = ui.memory(|m| m.focused().is_some());
                        ok = primary(ui, if of.is_some() { "Resize" } else { "Create" }) || !typing && ui.input(|i| i.key_pressed(Key::Enter));
                        cancel = ui.button("Cancel").clicked();
                    });
                });
                if ok {
                    match of.and_then(|id| self.tabs.iter_mut().find(|t| t.id == id)) {
                        Some(Tab { doc: Doc::Picture(p), .. }) => p.reshape(ctx, &self.tools, |c, new| c.resize(w, h, new)),
                        _ => self.new_picture("Untitled image", Pixels::filled(w, h, WHITE), false),
                    }
                    None
                } else {
                    (!cancel && !r.should_close()).then_some(Dialog::Size { of, w, h })
                }
            }
            Dialog::Settings => {
                let mut done = false;
                let r = modal.show(ctx, |ui| {
                    ui.set_width(440.0);
                    self.settings_ui(ui, pal);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        done = primary(ui, "Done");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(format!("DocOpen {}", update::VERSION)).size(12.0).color(pal.faint));
                        });
                    });
                });
                let open = !done && !r.should_close();
                if !open {
                    self.settings.save(&self.data);
                }
                open.then_some(Dialog::Settings)
            }
        };
        if next.is_none() {
            self.focus_editor = true;
        }
        self.dialog = next;
    }

    pub(super) fn settings_ui(&mut self, ui: &mut Ui, pal: &Palette) {
        let s = &mut self.settings;
        ui.heading("Settings");
        ui.add_space(8.0);
        ui.label(RichText::new("Theme").color(pal.muted));
        let accent = theme::accent(&s.accent);
        if let Some(id) = choice(ui, s.theme.as_str(), &theme::THEMES, pal, accent) {
            s.theme = id.into();
        }
        ui.add_space(8.0);
        ui.label(RichText::new("Accent").color(pal.muted));
        ui.horizontal(|ui| {
            for (hex, label) in theme::ACCENTS {
                let (rect, r) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                let on = s.accent == hex;
                r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
                ui.painter().circle_filled(rect.center(), 9.0, theme::accent(hex));
                if on || r.hovered() || r.has_focus() {
                    ui.painter().circle_stroke(rect.center(), 12.5, Stroke::new(1.5, if on { pal.text } else { pal.muted }));
                }
                if r.on_hover_text(label).clicked() {
                    s.accent = hex.into();
                }
            }
        });
        ui.add_space(8.0);
        ui.label(RichText::new("Text size").color(pal.muted));
        ui.spacing_mut().slider_width = 180.0;
        slider(ui, &mut s.font_size, 8.0..=48.0, false, " pt", pal, accent);
        ui.add_space(10.0);
        switch_row(ui, &mut s.word_wrap, "Word wrap", "", pal, accent);
        let why = format!("Keeps {} working for screenshots", snip::HOTKEY);
        switch_row(ui, &mut s.keep_in_tray, "Stay next to the clock when the window closes", &why, pal, accent);
        let was = autostart::on();
        let mut start = was;
        switch_row(ui, &mut start, "Start with Windows", "Only the icon next to the clock, no window", pal, accent);
        if start != was {
            autostart::set(start);
        }
        if update::possible() {
            switch_row(ui, &mut s.check_updates, "Look for updates once a day", "On GitHub; nothing is installed before you say so", pal, accent);
        }
    }
}
