//! Drives the whole window without a screen: real frames, made-up input, made-up time.
mod inbox;
mod paint;
mod text;

use super::*;
use std::fs;
use std::path::Path;

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn new_app(ctx: &Context, data: PathBuf) -> App {
    let (post, inbox) = inbox(ctx);
    App::new(ctx, 0, Settings::default(), data, post, inbox)
}

struct Rig {
    ctx: Context,
    app: App,
    dir: TempDir,
    time: f64,
    width: f32,
}

impl Rig {
    fn new(name: &str) -> Rig {
        let dir = std::env::temp_dir().join(format!("docopen-app-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ctx = Context::default();
        let app = new_app(&ctx, dir.join("data"));
        let mut rig = Rig { ctx, app, dir: TempDir(dir), time: 1.0, width: 900.0 };
        rig.frame(vec![]);
        rig
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.time += 0.1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(self.width, 600.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        self.ctx.run_ui(input, |ui| app.show(ui)).textures_delta.clear();
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
        self.frame(vec![]); // focus changes land one frame later
    }

    fn type_text(&mut self, s: &str) {
        self.frame(vec![Event::Text(s.into())]);
        self.frame(vec![]);
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.dir.0.join(name);
        fs::write(&p, bytes).unwrap();
        p
    }

    fn open(&mut self, p: &Path) {
        self.app.open(p);
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn selection(&self) -> std::ops::Range<usize> {
        let Doc::Text(ed, _) = &self.app.tabs[0].doc else { panic!("a picture") };
        ed.selection()
    }

    fn text(&self) -> &str {
        match &self.app.tabs[self.app.active].doc {
            Doc::Text(ed, _) => ed.buf.text(),
            Doc::Picture(_) => panic!("a picture"),
        }
    }
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::COMMAND;
