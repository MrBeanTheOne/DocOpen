//! What the user can ask for, by button, menu or key.
use super::docs::{Doc, Parent, Tab};
use super::{App, Dialog, Message};
use crate::snip::Mode;
use crate::state::{self, Settings};
use crate::update;
use egui::*;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

/// Things a click can ask for; carried out after the frame is drawn.
pub enum Act {
    New,
    NewPicture,
    OpenDialog,
    Open(PathBuf),
    Activate(usize),
    Close(usize),
    CloseOthers(usize),
    /// From one place in the row to another.
    MoveTab(usize, usize),
    CopyPath(usize),
    /// Shows the file in its folder.
    Reveal(usize),
    Save,
    SaveAs,
    Find(bool),
    PictureSize,
    /// The selection, or the whole picture.
    CopyPicture,
    Snip(Mode),
    Settings,
    ClearRecent,
    CheckUpdate,
    /// Closes everything and installs what was downloaded.
    Update,
}

impl App {
    pub(super) fn run(&mut self, ctx: &Context, act: Act) {
        match act {
            Act::New => {
                // The empty tab is already the new document.
                if let Some(i) = self.tabs.iter().position(Tab::pristine) { self.activate(i) } else { self.new_tab() }
            }
            Act::NewPicture => self.dialog = Some(Dialog::Size { of: None, w: 1280, h: 720 }),
            Act::PictureSize => {
                if let Tab { id, doc: Doc::Picture(p), .. } = &self.tabs[self.active] {
                    let pic = p.canvas.pixels();
                    self.dialog = Some(Dialog::Size { of: Some(*id), w: pic.w, h: pic.h });
                }
            }
            Act::OpenDialog => {
                let mut d = rfd::FileDialog::new().set_parent(&Parent(self.hwnd));
                if let Some(folder) = self.tabs[self.active].path.as_deref().and_then(Path::parent) {
                    d = d.set_directory(folder);
                }
                let files = d
                    .add_filter("All files", &["*"])
                    .add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "bmp", "webp", "ico"])
                    .add_filter("Text", &["txt", "log", "md", "markdown", "json", "csv", "ini", "cfg", "conf", "yaml", "yml", "xml", "toml"])
                    .pick_files();
                files.into_iter().flatten().for_each(|f| self.open(&f));
            }
            Act::Open(path) => self.open(&path),
            Act::Activate(i) => self.activate(i),
            Act::Close(i) => self.request_close(vec![self.tabs[i].id], false),
            Act::CloseOthers(i) => {
                let keep = self.tabs[i].id;
                self.activate(i);
                self.request_close(self.tabs.iter().map(|t| t.id).filter(|id| *id != keep).collect(), false);
            }
            Act::MoveTab(from, to) => {
                let current = self.tabs[self.active].id;
                let tab = self.tabs.remove(from);
                self.tabs.insert(to, tab);
                self.active = self.tabs.iter().position(|t| t.id == current).unwrap_or(0);
            }
            Act::CopyPath(i) => {
                if let Some(path) = &self.tabs[i].path {
                    ctx.copy_text(path.display().to_string());
                    self.toast = Some(("Path copied.".into(), 0.0));
                }
            }
            Act::Reveal(i) => {
                if let Some(path) = &self.tabs[i].path {
                    // Explorer has its own idea of quoting; a path can't contain quotes.
                    let explorer = Path::new(&std::env::var_os("WINDIR").unwrap_or("C:\\Windows".into())).join("explorer.exe");
                    let _ = std::process::Command::new(explorer).raw_arg(format!("/select,\"{}\"", path.display())).spawn();
                }
            }
            Act::CopyPicture => {
                if let Doc::Picture(p) = &mut self.tabs[self.active].doc {
                    if !p.has_selection() {
                        p.settle(ctx, &self.tools); // the text being typed is part of it
                    }
                    p.copy(ctx);
                    self.focus_editor = true;
                    self.toast = Some(("Copied to the clipboard.".into(), 0.0));
                }
            }
            Act::Save => {
                self.save(ctx, self.tabs[self.active].id, false, false);
            }
            Act::SaveAs => {
                self.save(ctx, self.tabs[self.active].id, true, false);
            }
            Act::Find(replacing) => {
                let Some(ed) = self.tabs[self.active].editor() else { return };
                let mut f = self.find.take().unwrap_or_default();
                let sel = ed.selected();
                if !sel.is_empty() && !sel.contains('\n') {
                    f.query = sel.to_owned();
                }
                f.replacing = replacing;
                f.focus = true;
                self.find = Some(f);
            }
            Act::Snip(mode) => {
                let secs = state::snip_delay(&self.data);
                if secs > 0 {
                    self.toast = Some((format!("Screenshot in {secs} seconds."), 0.0));
                }
                self.post.send(Message::Snip(mode));
            }
            Act::Settings => self.dialog = Some(Dialog::Settings),
            Act::CheckUpdate => {
                self.update_asked = true;
                let post = self.post.clone();
                update::check(true, move |state| post.send(Message::Update(state)));
            }
            Act::Update => {
                (self.quit_tray, self.updating) = (true, true);
                self.request_quit();
            }
            Act::ClearRecent => {
                self.settings.recent.clear();
                self.settings.save(&self.data);
            }
        }
    }

    pub(super) fn shortcuts(&mut self, ctx: &Context, acts: &mut Vec<Act>) {
        const CTRL: Modifiers = Modifiers::COMMAND;
        const CTRL_SHIFT: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        let pressed = |m, k| ctx.input_mut(|i| i.consume_key(m, k));
        // Usually the tray has this one, even while the window is in front.
        if pressed(Modifiers::COMMAND.plus(Modifiers::ALT), Key::S) {
            acts.push(Act::Snip(Mode::Region));
        }
        // The longer combination first: Ctrl+S also matches while Shift is down.
        if pressed(CTRL_SHIFT, Key::S) {
            acts.push(Act::SaveAs);
        }
        if pressed(CTRL, Key::S) {
            acts.push(Act::Save);
        }
        if pressed(CTRL, Key::O) {
            acts.push(Act::OpenDialog);
        }
        if pressed(CTRL_SHIFT, Key::N) {
            acts.push(Act::NewPicture);
        }
        if pressed(CTRL, Key::N) || pressed(CTRL, Key::T) {
            acts.push(Act::New);
        }
        if pressed(CTRL, Key::W) {
            acts.push(Act::Close(self.active));
        }
        let n = self.tabs.len();
        if pressed(CTRL_SHIFT, Key::Tab) {
            acts.push(Act::Activate((self.active + n - 1) % n));
        }
        if pressed(CTRL, Key::Tab) {
            acts.push(Act::Activate((self.active + 1) % n));
        }
        if let Doc::Picture(p) = &mut self.tabs[self.active].doc {
            if pressed(CTRL, Key::Plus) || pressed(CTRL, Key::Equals) {
                p.zoom_by(1.25);
            }
            if pressed(CTRL, Key::Minus) {
                p.zoom_by(0.8);
            }
            return; // the rest is for text
        }
        if pressed(CTRL, Key::F) {
            acts.push(Act::Find(false));
        }
        if pressed(CTRL, Key::H) {
            acts.push(Act::Find(true));
        }
        if self.find.is_some() {
            if pressed(Modifiers::NONE, Key::Escape) {
                self.find = None;
                self.focus_editor = true;
            } else if pressed(Modifiers::SHIFT, Key::F3) {
                self.step(false);
            } else if pressed(Modifiers::NONE, Key::F3) {
                self.step(true);
            }
        }
        if pressed(Modifiers::ALT, Key::Z) {
            self.settings.word_wrap ^= true;
        }
        let mut size = self.settings.font_size;
        if pressed(CTRL, Key::Plus) || pressed(CTRL, Key::Equals) {
            size += 1.0;
        }
        if pressed(CTRL, Key::Minus) {
            size -= 1.0;
        }
        if pressed(CTRL, Key::Num0) {
            size = Settings::default().font_size;
        }
        size *= ctx.input(|i| i.zoom_delta()); // Ctrl+scroll
        self.settings.font_size = size.clamp(8.0, 48.0);
    }

}
