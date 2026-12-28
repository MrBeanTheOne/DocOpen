//! Documents: opening, saving, closing, and keeping recovery copies.
use super::{App, Dialog};
use crate::editor::Editor;
use crate::canvas::Pixels;
use crate::file::{self, Encoding};
use crate::paint::Paint;
use crate::picture::{self, Meta};
use crate::state::{Recovered, same_path};
use egui::Context;
use raw_window_handle::HasWindowHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const SNAPSHOT_SECS: f64 = 30.0;
const MAX_FILE: u64 = 100 * 1024 * 1024;

/// Size and time of a file when we last read or wrote it.
type Stamp = (u64, Option<SystemTime>);

fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()))
}

/// What a tab holds.
pub enum Doc {
    Text(Box<Editor>, Encoding),
    Picture(Box<Paint>),
}

pub struct Tab {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub title: String,
    pub doc: Doc,
    disk: Option<Stamp>,
}

impl Tab {
    pub fn dirty(&self) -> bool {
        match &self.doc {
            Doc::Text(ed, _) => ed.buf.is_dirty(),
            Doc::Picture(p) => p.is_dirty(),
        }
    }

    /// Goes up with every change.
    fn rev(&self) -> u64 {
        match &self.doc {
            Doc::Text(ed, _) => ed.buf.rev,
            Doc::Picture(p) => p.canvas.rev,
        }
    }

    pub fn editor(&mut self) -> Option<&mut Editor> {
        if let Doc::Text(ed, _) = &mut self.doc { Some(ed) } else { None }
    }

    /// Never named, never typed in: an opened file may take its place.
    pub fn pristine(&self) -> bool {
        self.path.is_none() && !self.dirty() && matches!(&self.doc, Doc::Text(ed, _) if ed.buf.is_empty())
    }

    pub fn hover(&self) -> String {
        self.path.as_ref().map_or("Not saved yet".into(), |p| p.display().to_string())
    }
}

impl App {
    pub(super) fn add_tab(&mut self, path: Option<PathBuf>, title: String, doc: Doc) {
        let disk = path.as_deref().and_then(stamp);
        let tab = Tab { id: self.next_id, path, title, doc, disk };
        self.next_id += 1;
        if self.tabs.get(self.active).is_some_and(Tab::pristine) {
            self.tabs[self.active] = tab;
        } else {
            self.tabs.push(tab);
            self.active = self.tabs.len() - 1;
        }
        self.focus_editor = true;
        self.reveal_tab = true;
    }

    pub(super) fn new_tab(&mut self) {
        self.add_tab(None, "Untitled".into(), Doc::Text(Box::new(Editor::new(String::new())), Encoding::Utf8));
    }

    /// An image tab with nothing on disk yet.
    pub(super) fn new_picture(&mut self, title: &str, pic: Pixels, unsaved: bool) {
        let mut paint = Paint::new(pic, Meta::default(), false);
        if unsaved {
            paint.canvas.mark_unsaved();
        }
        self.add_tab(None, title.into(), Doc::Picture(Box::new(paint)));
    }

    pub fn open_all(&mut self, files: Vec<String>) {
        files.into_iter().filter(|f| !f.is_empty()).for_each(|f| self.open(Path::new(&f)));
    }

    pub fn open(&mut self, path: &Path) {
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_deref().is_some_and(|p| same_path(p, path))) {
            self.activate(i);
            let t = &self.tabs[i];
            if t.dirty() || stamp(path) == t.disk {
                return;
            }
            // Unchanged here but newer on disk: read it again.
            return self.reload(i);
        }
        match read(path) {
            Ok(doc) => {
                let title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                self.add_tab(Some(path.to_owned()), title, doc);
                self.settings.add_recent(path);
            }
            Err(why) => {
                if !path.exists() {
                    self.settings.forget(path);
                }
                self.error(format!("Couldn't open {}.\n\n{why}", path.display()));
            }
        }
        self.settings.save(&self.data);
    }

    pub(super) fn reload(&mut self, i: usize) {
        let Some(path) = self.tabs[i].path.clone() else { return };
        match read(&path) {
            Ok(mut doc) => {
                let t = &mut self.tabs[i];
                if let (Doc::Text(new, _), Some(old)) = (&mut doc, t.editor()) {
                    let at = new.buf.text().floor_char_boundary(old.cursor.min(new.buf.len()));
                    new.select(at..at);
                }
                (t.doc, t.disk) = (doc, stamp(&path));
            }
            Err(why) => self.error(format!("Couldn't open {}.\n\n{why}", path.display())),
        }
    }

    /// Asks for a file name. None when cancelled.
    fn ask_where(&self, i: usize) -> Option<PathBuf> {
        let t = &self.tabs[i];
        let mut d = rfd::FileDialog::new().set_parent(&Parent(self.hwnd));
        if let Some(folder) = t.path.as_deref().and_then(Path::parent) {
            d = d.set_directory(folder);
        }
        let d = match (&t.doc, &t.path) {
            (Doc::Text(..), Some(_)) => d.set_file_name(t.title.clone()).add_filter("Text", &["txt"]).add_filter("All files", &["*"]),
            (Doc::Text(..), None) => d.set_file_name("Untitled.txt").add_filter("Text", &["txt"]).add_filter("All files", &["*"]),
            (Doc::Picture(_), path) => {
                let stem = path.as_deref().and_then(Path::file_stem).map_or(t.title.as_str().into(), |s| s.to_string_lossy());
                let (png, jpeg) = (("PNG image", &["png"][..]), ("JPEG image", &["jpg", "jpeg"][..]));
                let is_jpeg = path.as_deref().is_some_and(picture::is_jpeg);
                let (first, second) = if is_jpeg { (jpeg, png) } else { (png, jpeg) };
                d.set_file_name(format!("{stem}.{}", first.1[0])).add_filter(first.0, first.1).add_filter(second.0, second.1)
            }
        };
        d.save_file()
    }

    /// False when nothing was written: cancelled, refused or failed.
    pub(super) fn save(&mut self, ctx: &Context, id: u64, ask_where: bool, overwrite: bool) -> bool {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return false };
        if let Doc::Picture(p) = &mut self.tabs[i].doc {
            p.settle(ctx, &self.tools);
        }
        let picture = matches!(self.tabs[i].doc, Doc::Picture(_));
        let old = self.tabs[i].path.clone();
        let path = match &old {
            // Formats we only read are saved as something else, never overwritten.
            Some(p) if !ask_where && (!picture || picture::can_write(p)) => p.clone(),
            _ => {
                self.activate(i); // show what is being asked about
                let Some(p) = self.ask_where(i) else { return false };
                p
            }
        };
        if picture && !picture::can_write(&path) {
            self.error(format!("Couldn't save {}.\n\nPictures are saved as PNG or JPEG.", path.display()));
            return false;
        }
        let same = old.as_deref().is_some_and(|p| same_path(p, &path));
        if !same && self.tabs.iter().any(|t| t.path.as_deref().is_some_and(|p| same_path(p, &path))) {
            self.error(format!("{} is open in another tab. Close it there first.", path.display()));
            return false;
        }
        // Compare with the disk only now: a file that keeps growing is caught at the last moment.
        let moved_on = |t: &Tab, p: &Path| stamp(p).is_some_and(|s| Some(s) != t.disk);
        if same && !overwrite && moved_on(&self.tabs[i], &path) {
            self.activate(i);
            self.dialog = Some(Dialog::Changed(id));
            return false;
        }
        // Packing a JPEG again loses quality, so an unchanged picture is left or copied as it is.
        let t = &self.tabs[i];
        let unchanged = picture && !t.dirty() && old.as_deref().is_some_and(|o| picture::is_jpeg(o) == picture::is_jpeg(&path) && picture::can_write(o) && !moved_on(t, o));
        if unchanged && same {
            return true;
        }
        let bytes = if unchanged { std::fs::read(old.as_deref().unwrap_or(&path)).map_err(|e| e.to_string()) } else { self.contents(i, &path) };
        if let Err(e) = bytes.and_then(|b| file::write(&path, &b).map_err(|e| e.to_string())) {
            self.toast = None;
            let what = if picture { "picture" } else { "text" };
            self.error(format!("Couldn't save {}.\n\n{e}\n\nYour {what} is still here, and the file on disk is unchanged.", path.display()));
            return false;
        }
        let t = &mut self.tabs[i];
        match &mut t.doc {
            Doc::Text(ed, _) => ed.buf.mark_saved(),
            Doc::Picture(p) => p.saved_as(picture::is_jpeg(&path)),
        }
        t.title = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        t.disk = stamp(&path);
        t.path = Some(path.clone());
        self.settings.add_recent(&path);
        self.settings.save(&self.data);
        true
    }

    /// The bytes to write for a tab.
    fn contents(&mut self, i: usize, path: &Path) -> Result<Vec<u8>, String> {
        match &mut self.tabs[i].doc {
            Doc::Picture(p) => picture::encode(p.canvas.pixels(), &p.meta, picture::is_jpeg(path)),
            Doc::Text(ed, encoding) => Ok(file::encode(ed.buf.text(), *encoding).unwrap_or_else(|| {
                *encoding = Encoding::Utf8;
                self.toast = Some(("Saved as UTF-8: the old encoding can't hold every character in the text.".into(), 0.0));
                ed.buf.text().as_bytes().to_vec()
            })),
        }
    }

    pub(super) fn error(&mut self, text: String) {
        // Several files can fail at once; show all of them.
        self.dialog = Some(Dialog::Error(match self.dialog.take() {
            Some(Dialog::Error(earlier)) => format!("{earlier}\n\n{text}"),
            Some(Dialog::Recover(docs)) => return self.dialog = Some(Dialog::Recover(docs)),
            _ => text,
        }));
    }

    pub(super) fn activate(&mut self, i: usize) {
        self.active = i;
        self.focus_editor = true;
        self.reveal_tab = true;
    }

    /// Closes tabs, asking first when that would lose work.
    pub(super) fn request_close(&mut self, closing: Vec<u64>, quit: bool) {
        match self.tabs.iter().position(|t| closing.contains(&t.id) && t.dirty()) {
            Some(i) => {
                self.activate(i);
                self.dialog = Some(Dialog::Unsaved { closing, quit });
            }
            None => self.close(&closing, quit),
        }
    }

    pub(super) fn close(&mut self, closing: &[u64], quit: bool) {
        if quit {
            self.quitting = true;
            return;
        }
        let current = self.tabs[self.active].id;
        let before = self.tabs[..self.active].iter().filter(|t| closing.contains(&t.id)).count();
        self.tabs.retain(|t| !closing.contains(&t.id));
        if self.tabs.is_empty() {
            self.active = 0;
            return self.new_tab();
        }
        let i = self.tabs.iter().position(|t| t.id == current).unwrap_or((self.active - before).min(self.tabs.len() - 1));
        self.activate(i);
    }

    pub(super) fn unsaved(&self) -> Vec<Recovered> {
        let keep = |t: &Tab| {
            let (encoding, bytes) = match &t.doc {
                Doc::Text(ed, enc) => (Some(*enc), ed.buf.text().as_bytes().to_vec()),
                Doc::Picture(p) => (None, picture::encode_fast(p.canvas.pixels(), &p.meta)),
            };
            Recovered::new(t.id, t.path.clone(), t.title.clone(), encoding, bytes)
        };
        self.tabs.iter().filter(|t| t.dirty()).map(keep).collect()
    }

    pub(super) fn snapshot(&mut self, ctx: &Context, now: f64) {
        if matches!(self.dialog, Some(Dialog::Recover(_))) {
            return; // the previous copy is still waiting for an answer
        }
        let key: Vec<_> = self.tabs.iter().filter(|t| t.dirty()).map(|t| (t.id, t.rev())).collect();
        if key == self.snapshot {
            self.snapshot_at = now;
            return;
        }
        let left = SNAPSHOT_SECS - (now - self.snapshot_at);
        if left > 0.0 && !key.is_empty() {
            return ctx.request_repaint_after(Duration::from_secs_f64(left));
        }
        self.snapshot = key;
        self.snapshot_at = now;
        if self.snapshot.is_empty() {
            self.recovery.clear();
        } else if let Err(e) = self.recovery.write(&self.unsaved(), false) {
            self.toast = Some((format!("Couldn't keep a recovery copy: {e}"), 0.0));
        }
    }

    pub(super) fn restore(&mut self, docs: Vec<Recovered>) {
        for d in docs {
            let doc = match d.encoding {
                Some(encoding) => {
                    let mut ed = Editor::new(String::from_utf8_lossy(&d.bytes).into_owned());
                    ed.buf.mark_unsaved();
                    Doc::Text(Box::new(ed), encoding)
                }
                None => match picture::decode(&d.bytes) {
                    Ok((pic, meta)) => {
                        let mut p = Paint::new(pic, meta, d.path.as_deref().is_some_and(picture::is_jpeg));
                        p.canvas.mark_unsaved();
                        Doc::Picture(Box::new(p))
                    }
                    Err(why) => {
                        self.error(format!("Couldn't restore {}.\n\n{why}", d.title));
                        continue;
                    }
                },
            };
            self.add_tab(d.path, d.title, doc);
            // Unknown whether the file changed since, so saving asks before replacing it.
            self.tabs[self.active].disk = None;
        }
    }
}

fn read(path: &Path) -> Result<Doc, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_FILE {
        return Err(format!("It is {} MB; the limit is {} MB.", len >> 20, MAX_FILE >> 20));
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if picture::is_picture(path) {
        let (pic, meta) = picture::decode(&bytes)?;
        return Ok(Doc::Picture(Box::new(Paint::new(pic, meta, picture::is_jpeg(path)))));
    }
    let head = &bytes[..bytes.len().min(65536)];
    let utf16 = head.starts_with(&[0xff, 0xfe]) || head.starts_with(&[0xfe, 0xff]);
    if head.starts_with(b"%PDF") || head.contains(&0) && !utf16 {
        return Err("DocOpen opens text files and pictures.".into());
    }
    let (text, encoding) = file::decode(bytes);
    Ok(Doc::Text(Box::new(Editor::new(text)), encoding))
}

/// Our window as the owner of a file dialog.
pub struct Parent(pub isize);

impl HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let h = std::num::NonZeroIsize::new(self.0).ok_or(raw_window_handle::HandleError::Unavailable)?;
        // SAFETY: the window lives as long as the app that shows the dialog.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw_window_handle::Win32WindowHandle::new(h).into()) })
    }
}

impl raw_window_handle::HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}
