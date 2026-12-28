//! What reaches the window from outside: other launches, the tray, finished screenshots.
use super::{Act, App, Dialog, Tab};
use crate::canvas::Pixels;
use crate::snip::{self, Mode, Shot};
use crate::state;
use crate::update::{self, State};
use egui::{ColorImage, Context, ViewportCommand};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

pub enum Message {
    /// Files to open; none just brings the window up.
    Open(Vec<String>),
    New,
    NewPicture,
    /// Never gets as far as the window: `Post::send` starts it on the spot.
    Snip(Mode),
    /// A finished screenshot, or None when it was cancelled.
    Shot(Option<Shot>),
    /// How far looking for a new version has come.
    Update(State),
    /// Close the window and the tray.
    Quit,
}

impl Message {
    /// The command line of this launch or a later one.
    pub fn parse(args: Vec<String>) -> Message {
        let mode = |word: &String| snip::MODES.iter().find(|m| m.1 == word);
        match args.first().map_or("", |a| a) {
            "--new" => Message::New,
            "--new-picture" => Message::NewPicture,
            "--quit" => Message::Quit,
            "--snip" => Message::Snip(args.get(1).and_then(mode).unwrap_or(&snip::MODES[0]).0),
            other if other.starts_with("--") => Message::Open(vec![]),
            _ => Message::Open(args),
        }
    }
}

/// The sending end; any thread may have one.
#[derive(Clone)]
pub struct Post {
    ctx: Context,
    tx: Sender<Message>,
}

impl Post {
    pub fn send(&self, message: Message) {
        if let Message::Snip(mode) = message {
            // Not left to the window, which stands still while a file dialog is open.
            let post = self.clone();
            let delay = Duration::from_secs(state::snip_delay(&state::data_dir()));
            return snip::start(mode, delay, move |shot| post.send(Message::Shot(shot)));
        }
        let _ = self.tx.send(message);
        self.ctx.request_repaint();
    }
}

pub fn inbox(ctx: &Context) -> (Post, Receiver<Message>) {
    let (tx, rx) = channel();
    (Post { ctx: ctx.clone(), tx }, rx)
}

impl App {
    /// For a launch that is only about a screenshot: no window until there is one to show.
    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    pub(super) fn receive(&mut self, ctx: &Context) {
        while let Ok(message) = self.inbox.try_recv() {
            match message {
                Message::Open(files) => self.open_all(files),
                Message::New => self.run(ctx, Act::New),
                Message::NewPicture if self.dialog.is_none() => self.run(ctx, Act::NewPicture),
                Message::NewPicture => {} // an open question comes first
                Message::Snip(_) => continue,
                Message::Update(state) => {
                    if self.update_asked && let Some(text) = match &state {
                        State::Current => Some(format!("DocOpen {} is the newest version.", update::VERSION)),
                        State::Failed(why) => Some(format!("Couldn't check for updates. {why}")),
                        _ => None,
                    } {
                        self.toast = Some((text, 0.0));
                        self.update_asked = false;
                    }
                    self.update = state;
                    continue;
                }
                Message::Shot(None) => {
                    self.quitting |= self.hidden;
                    continue;
                }
                Message::Shot(Some(shot)) => self.add_shot(ctx, shot),
                Message::Quit => {
                    self.quit_tray = true;
                    self.request_quit();
                    if self.quitting {
                        continue;
                    }
                }
            }
            if std::mem::take(&mut self.hidden) {
                ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            }
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    fn add_shot(&mut self, ctx: &Context, shot: Shot) {
        let (w, h) = (shot.w as usize, shot.h as usize);
        let px = shot.to_rgba();
        drop(shot);
        ctx.copy_image(ColorImage::from_rgba_unmultiplied([w, h], px.as_flattened()));
        self.new_picture(&format!("Screenshot {}", time_stamp()), Pixels::new(w, h, px), true);
        self.toast = Some(("Screenshot copied to the clipboard.".into(), 0.0));
    }

    /// Closes everything, asking first about unsaved work.
    pub(super) fn request_quit(&mut self) {
        // The offer to restore earlier work needs an answer before anything else is asked.
        if !self.tabs.iter().any(Tab::dirty) {
            self.quitting = true;
        } else if !matches!(self.dialog, Some(Dialog::Recover(_))) {
            self.request_close(self.tabs.iter().map(|t| t.id).collect(), true);
        }
    }
}

/// Now, in a form that can be part of a file name.
fn time_stamp() -> String {
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{}-{:02}-{:02} {:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}
