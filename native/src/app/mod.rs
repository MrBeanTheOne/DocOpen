//! The window. This file holds its state and the frame loop; each part of the window
//! has its own file.
mod actions;
mod colors;
mod dialogs;
mod docs;
mod document;
mod find_bar;
mod inbox;
mod paint_bar;
mod start;
mod tabs;
#[cfg(test)]
mod tests;
mod top_bar;
mod widgets;

use crate::paint::{Tools, pixels};
use crate::state::{Recovery, Settings};
use crate::theme::{self, BAR_HEIGHT, Palette};
use crate::{shell, snip, tray, update};
use actions::Act;
use dialogs::Dialog;
use docs::{Doc, Tab};
use egui::*;
use find_bar::Find;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

pub use inbox::{Message, Post, inbox};

pub struct App {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    /// Paint tools, the same in every image tab.
    tools: Tools,
    settings: Settings,
    data: PathBuf,
    recovery: Recovery,
    post: Post,
    inbox: Receiver<Message>,
    dialog: Option<Dialog>,
    find: Option<Find>,
    toast: Option<(String, f64)>,
    focus_editor: bool,
    reveal_tab: bool,
    /// Unsaved tabs and revisions in the last recovery copy.
    snapshot: Vec<(u64, u64)>,
    snapshot_at: f64,
    themed: Option<(String, String, bool)>,
    hwnd: isize,
    /// Not shown yet.
    hidden: bool,
    quitting: bool,
    /// The tray goes too when the window closes.
    quit_tray: bool,
    /// And the new version is installed.
    updating: bool,
    update: update::State,
    /// The user wants to hear the outcome.
    update_asked: bool,
}

impl App {
    pub fn new(ctx: &Context, hwnd: isize, settings: Settings, data: PathBuf, post: Post, inbox: Receiver<Message>) -> Self {
        snip::OWN_WINDOW.store(hwnd, std::sync::atomic::Ordering::SeqCst);
        theme::install_fonts(ctx);
        ctx.options_mut(|o| o.zoom_with_keyboard = false); // Ctrl +/- sizes the text instead
        let recovery = Recovery::new(&data);
        let left_over = recovery.read();
        let mut app = App {
            tabs: vec![],
            active: 0,
            next_id: 1,
            tools: Tools::default(),
            settings,
            data,
            recovery,
            post,
            inbox,
            dialog: (!left_over.is_empty()).then_some(Dialog::Recover(left_over)),
            find: None,
            toast: None,
            focus_editor: true,
            reveal_tab: false,
            snapshot: vec![],
            snapshot_at: 0.0,
            themed: None,
            hwnd,
            hidden: false,
            quitting: false,
            quit_tray: false,
            updating: false,
            update: Default::default(),
            update_asked: false,
        };
        app.new_tab();
        app
    }

    fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.receive(&ctx);
        for f in ctx.input(|i| i.raw.dropped_files.clone()) {
            self.open(f.path());
        }
        let pal = self.apply_theme(&ctx);
        let accent = theme::accent(&self.settings.accent);

        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            self.request_quit();
            if !self.quitting {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
        }

        let mut acts = vec![];
        if self.dialog.is_none() {
            self.shortcuts(&ctx, &mut acts);
        }

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, pal.bg);
        let bar = full.with_max_y(full.top() + BAR_HEIGHT);
        self.top_bar(&mut ui.new_child(UiBuilder::new().max_rect(bar)), pal, accent, &mut acts);
        let mut body = full.with_min_y(bar.bottom());
        let picture = matches!(self.tabs[self.active].doc, Doc::Picture(_));
        if self.find.is_some() && !picture {
            let row = body.with_max_y(body.top() + BAR_HEIGHT);
            body.min.y = row.bottom();
            self.find_bar(&mut ui.new_child(UiBuilder::new().max_rect(row)), pal);
        }
        if picture {
            self.picture(&mut ui.new_child(UiBuilder::new().max_rect(body)), pal, accent, &mut acts);
        } else {
            // A copied image pasted into a text tab opens in a tab of its own.
            let pasted = ctx.input(|i| i.events.iter().find_map(|e| if let Event::PasteImage(p) = e { Some(p.clone()) } else { None }));
            self.document(&mut ui.new_child(UiBuilder::new().max_rect(body.with_min_y(body.top() + 6.0))), pal, &mut acts);
            if let (Some(image), None) = (pasted, &self.dialog) {
                self.new_picture("Untitled image", pixels(&image), true);
            }
        }
        acts.into_iter().for_each(|a| self.run(&ctx, a));

        self.dialogs(&ctx, pal, accent);
        self.show_toast(&ctx, pal, now);
        self.snapshot(&ctx, now);
        if self.quitting {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if self.dialog.is_none() {
            (self.quit_tray, self.updating) = (false, false); // the user chose to stay
        }
    }

    fn apply_theme(&mut self, ctx: &Context) -> &'static Palette {
        let system_dark = ctx.input(|i| i.raw.system_theme) != Some(Theme::Light);
        let pal = theme::palette(&self.settings.theme, system_dark);
        let want = (self.settings.theme.clone(), self.settings.accent.clone(), system_dark);
        if self.themed.as_ref() != Some(&want) {
            theme::apply(ctx, pal, theme::accent(&self.settings.accent));
            if self.hwnd != 0 {
                theme::color_caption(self.hwnd, pal);
            }
            self.themed = Some(want);
        }
        pal
    }
}

impl shell::Content for App {
    fn frame(&mut self, ui: &mut Ui) {
        self.show(ui);
        ui.input(|i| {
            let v = i.viewport();
            if v.maximized == Some(true) || v.minimized == Some(true) {
                self.settings.maximized = v.maximized == Some(true);
            } else if let Some(r) = v.inner_rect {
                (self.settings.maximized, self.settings.window) = (false, Some([r.width(), r.height()]));
            }
        });
    }

    fn exit(&mut self) {
        self.settings.save(&self.data);
        // An unanswered recovery offer stays for next time.
        if !matches!(self.dialog, Some(Dialog::Recover(_))) {
            self.recovery.clear();
        }
        if self.quit_tray || !self.settings.keep_in_tray {
            tray::stop();
        }
        if self.updating {
            update::install();
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let docs = self.unsaved();
            if !docs.is_empty() {
                let _ = self.recovery.write(&docs, true);
            }
        }
    }
}
