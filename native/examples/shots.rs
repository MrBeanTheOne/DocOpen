//! Looks at the real window: runs it off-screen, plays a script, saves PNGs.
//!   shots <output folder> [theme] [width]   (the clicks are meant for the usual width, 900)
use docopen::{app::{App, Message, Post, inbox}, shell, shell::Content, state::Settings};
use egui::*;
use std::path::PathBuf;

/// Picture to take afterwards ("" for none) and the input before it. "open" opens the files.
type Step = (&'static str, Vec<Event>);

struct Shots {
    app: App,
    steps: std::vec::IntoIter<Step>,
    now: Option<(&'static str, usize)>,
    out: PathBuf,
    width: f32,
    open: Option<Vec<String>>,
    post: Post,
}

impl Content for Shots {
    fn input(&mut self, ctx: &Context, input: &mut RawInput) {
        input.events.clear(); // the user's own mouse stays out of it
        // The same pictures on every monitor, whatever its scaling.
        let scale = input.viewport().native_pixels_per_point.unwrap_or(1.0);
        if ctx.zoom_factor() != 1.0 / scale {
            ctx.set_zoom_factor(1.0 / scale);
        }
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(self.width, 600.0)));
        match &mut self.now {
            Some((_, wait)) if *wait > 0 => *wait -= 1,
            Some((name, _)) => {
                let shoot = !name.is_empty();
                if shoot {
                    let path = self.out.join(format!("{name}.png"));
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(move |img| {
                        let rgba: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                        image::save_buffer(path, &rgba, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ColorType::Rgba8).unwrap();
                    })));
                }
                self.now = shoot.then_some(("", 4)); // the picture is taken a few frames later
            }
            None => match self.steps.next() {
                Some(("open", _)) => {
                    self.post.send(Message::Open(self.open.take().unwrap()));
                    self.now = Some(("", 12));
                }
                Some(("open picture", _)) => {
                    self.post.send(Message::Open(vec![self.out.join("files/photo.png").display().to_string()]));
                    self.now = Some(("", 12));
                }
                Some((name, events)) => {
                    input.events = events;
                    self.now = Some((name, if name.is_empty() { 12 } else { 40 })); // dialogs fade in
                }
                None => std::process::exit(0),
            },
        }
        input.focused = true;
        ctx.request_repaint();
    }

    fn frame(&mut self, ui: &mut Ui) {
        self.app.frame(ui);
    }
}

fn key(key: Key, modifiers: Modifiers) -> Vec<Event> {
    vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
}

fn text(s: &str) -> Vec<Event> {
    vec![Event::Text(s.into())]
}

fn button(x: f32, y: f32, pressed: bool) -> Event {
    Event::PointerButton { pos: pos2(x, y), button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

fn over(x: f32, y: f32) -> Vec<Event> {
    vec![Event::PointerMoved(pos2(x, y))]
}

fn right_click(x: f32, y: f32) -> Vec<Event> {
    let b = |pressed| Event::PointerButton { pos: pos2(x, y), button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    vec![Event::PointerMoved(pos2(x, y)), b(true), b(false)]
}

fn press(x: f32, y: f32) -> Vec<Event> {
    vec![Event::PointerMoved(pos2(x, y)), button(x, y, true)]
}

fn release(x: f32, y: f32) -> Vec<Event> {
    vec![button(x, y, false)]
}

fn click(x: f32, y: f32) -> Vec<Event> {
    [press(x, y), release(x, y)].concat()
}

/// Something to look at: colours, fine detail, and a clear corner.
fn photo(path: &std::path::Path) {
    image::RgbaImage::from_fn(1600, 1000, |x, y| {
        let line = (x / 4 + y / 4) % 25 == 0;
        let alpha = if x > 1300 && y < 250 { 0 } else { 255 };
        image::Rgba([(x * 255 / 1600) as u8, (y * 255 / 1000) as u8, if line { 255 } else { 90 }, alpha])
    })
    .save(path)
    .unwrap();
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output folder"));
    let files = out.join("files");
    std::fs::create_dir_all(&files).unwrap();
    let mut settings = Settings { theme: std::env::args().nth(2).unwrap_or("dark".into()), ..Default::default() };
    let body = "# Release notes\n\nThe notepad opens files ready to edit, and keeps line endings as they were.\n\n- Tabs, find & replace, word wrap\n- Accents and symbols: é è ç ñ ü — “quotes” ✓ → ☃ 日本語 한국어 🎉\n\n".to_owned()
        + &"A longer paragraph that has to wrap, because a notepad is mostly used for prose and prose does not care how wide the window is. ".repeat(4)
        + "\n\n\tindented with a tab\n" + &(1..60).map(|i| format!("line {i}\n")).collect::<String>();
    for name in ["notes.md", "server.log", "config.json", "a very long file name that needs shortening.txt", "todo.txt"] {
        std::fs::write(files.join(name), &body).unwrap();
        settings.add_recent(&files.join(name));
    }
    photo(&files.join("photo.png"));
    let open: Vec<String> = ["server.log", "config.json", "a very long file name that needs shortening.txt", "notes.md"]
        .iter().map(|n| files.join(n).display().to_string()).collect();
    let (ctrl, none) = (Modifiers::COMMAND, Modifiers::NONE);
    let ctx = Context::default();
    let (post, inbox) = inbox(&ctx);
    let steps: Vec<Step> = vec![
        ("1-empty", vec![]),
        ("open", vec![]),
        ("2-text", key(Key::ArrowDown, Modifiers::SHIFT)),
        ("", text("typed ")),
        ("", key(Key::H, ctrl)),
        ("3-find", text("the")),
        ("", key(Key::Escape, none)),
        ("", click(881.0, 20.0)),
        ("4-menu", over(760.0, 85.0)),
        ("4-recent", over(760.0, 128.0)),
        ("", key(Key::Escape, none)),
        ("5-unsaved", key(Key::W, ctrl)),
        ("", key(Key::Escape, none)),
        ("", click(881.0, 20.0)),
        ("6-settings", click(760.0, 263.0)),
        ("", key(Key::Escape, none)),
        ("", right_click(60.0, 24.0)),
        ("6-tab-menu", over(120.0, 82.0)),
        ("", key(Key::Escape, none)),
        ("open picture", vec![]),
        ("7-picture", vec![]),
        ("", click(24.0, 102.0)), // Select
        ("", press(250.0, 200.0)),
        ("", vec![Event::PointerMoved(pos2(420.0, 330.0))]),
        ("", release(420.0, 330.0)),
        ("8-select", vec![]),
        ("", click(24.0, 282.0)), // Text
        ("", click(500.0, 300.0)),
        ("", text("Hello, picture")),
        ("9-text", vec![]),
        ("", click(200.0, 560.0)),
        ("", click(24.0, 354.0)), // Arrow
        ("", press(620.0, 200.0)),
        ("", over(500.0, 280.0)),
        ("", release(500.0, 280.0)),
        ("", click(24.0, 390.0)), // Rectangle
        ("", press(480.0, 380.0)),
        ("", vec![Event::PointerMoved(pos2(700.0, 480.0))]),
        ("", release(700.0, 480.0)),
        ("9-row", over(24.0, 354.0)),
        ("10-color", click(24.0, 472.0)),
        ("", key(Key::Escape, none)),
        ("11-size", key(Key::N, Modifiers::COMMAND | Modifiers::SHIFT)),
        ("", key(Key::Escape, none)),
        ("", click(837.0, 20.0)),
        ("12-snip-menu", over(760.0, 85.0)),
        ("", key(Key::Escape, none)),
        ("", click(24.0, 282.0)), // Text
        ("13-text-row", vec![]),
        ("", click(70.0, 60.0)),
        ("13-fonts", over(70.0, 125.0)),
        ("", key(Key::Escape, none)),
        ("", click(626.0, 60.0)),
        ("14-zoom", over(640.0, 125.0)),
        ("", key(Key::Escape, none)),
        ("", click(858.0, 60.0)),
        ("15-picture-menu", over(840.0, 125.0)),
        ("", key(Key::Escape, none)),
        ("", key(Key::Tab, ctrl)), // the tabs scroll along
        ("", vec![]),
        ("", vec![]),
        ("16-first-tab", vec![]),
    ];
    let window = ViewportBuilder::default().with_title("DocOpen shots").with_inner_size([900.0, 600.0])
        .with_position([200.0, 6000.0]).with_active(false).with_taskbar(false);
    let data = out.join("data");
    shell::run(ctx, window, move |ctx, hwnd| Shots {
        app: App::new(ctx, hwnd, settings, data, post.clone(), inbox),
        steps: steps.into_iter(),
        now: Some(("", 12)),
        out,
        width: std::env::args().nth(3).and_then(|w| w.parse().ok()).unwrap_or(900.0),
        open: Some(open),
        post,
    });
}
