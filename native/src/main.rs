#![windows_subsystem = "windows"]
use docopen::app::{App, Message, inbox};
use docopen::instance::{Claim, claim};
use docopen::{APP, shell, snip, state, tray, update};
use egui::{Context, IconData, ViewportBuilder};

fn main() {
    let mut args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    snip::init_dpi();
    match args.first() {
        Some(a) if a == "--tray" => return tray::run(),
        Some(a) if a.starts_with("--") => {}
        // Absolute, because the window that opens them may have another working directory.
        _ => args = args.iter().filter_map(|a| Some(std::path::absolute(a).ok()?.to_string_lossy().into_owned())).collect(),
    }
    let server = match claim(APP, &args) {
        Claim::First(server) => Some(server),
        Claim::Delivered => return,
        Claim::Stuck => None,
    };
    let message = Message::parse(args);
    if matches!(message, Message::Quit) {
        return tray::stop(); // no window is open
    }
    let hidden = matches!(message, Message::Snip(_));
    let ctx = Context::default();
    let (post, inbox) = inbox(&ctx);
    post.send(message);
    if let Some(server) = server {
        let post = post.clone();
        server.listen(move |args| post.send(Message::parse(args)));
    }
    tray::start();

    let data = state::data_dir();
    let settings = state::Settings::load(&data);
    let icon = image::load_from_memory(include_bytes!("../assets/icon.ico")).expect("icon").into_rgba8();
    let window = ViewportBuilder::default()
        .with_title("DocOpen")
        .with_icon(IconData { width: icon.width(), height: icon.height(), rgba: icon.into_raw() })
        .with_inner_size(settings.window.unwrap_or([1000.0, 720.0]))
        .with_maximized(settings.maximized)
        .with_min_inner_size([460.0, 260.0])
        .with_visible(!hidden);
    shell::run(ctx, window, |ctx, hwnd| {
        if settings.check_updates {
            let post = post.clone();
            update::check(false, move |state| post.send(Message::Update(state)));
        }
        let app = App::new(ctx, hwnd, settings, data, post, inbox);
        if hidden { app.hidden() } else { app }
    });
}
