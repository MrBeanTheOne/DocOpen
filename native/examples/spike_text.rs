//! Spike (a): cost of one frame with a 10 MB log in the editor.
//!   spike_text [MB] [stock]    headless timing; "stock" measures egui's own TextEdit
use docopen::editor;
use egui::{self, Event, Key, Modifiers, RawInput, Rect, pos2, vec2};
use std::time::Instant;

/// A maximised window on a wide monitor.
const W: usize = 3440;
const H: usize = 1400;

fn log(mb: usize) -> String {
    let (mut text, mut i) = (String::new(), 0u64);
    while text.len() < mb * 1_000_000 {
        text.push_str(&format!("2026-12-24 11:{:02}:{:02}.{:03} INFO  [worker-{}] request {i} handled in {} ms\n",
            i / 60 % 60, i % 60, i % 1000, i % 16, i * 7 % 950));
        i += 1;
    }
    text
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut text = log(args.first().and_then(|s| s.parse().ok()).unwrap_or(10));
    let mode = args.get(1).map_or("", |s| s);
    let id = egui::Id::unique("editor");
    let ctx = egui::Context::default();
    let t = Instant::now();
    let mut ed = editor::Editor::new(if mode == "stock" { String::new() } else { text.clone() });
    println!("load {:?}", t.elapsed());
    ctx.memory_mut(|m| m.request_focus(id));
    let mut time = 0.0;
    let (mut raster, mut pixels) = (docopen::shell::raster::Raster::default(), vec![0u32; W * H]);
    let mut frame = |label: &str, events: &dyn Fn(usize) -> Vec<Event>| {
        let (mut ms, mut draw) = (vec![], vec![]);
        for n in 0..30 {
            time += 1.0 / 60.0;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(W as f32, H as f32))),
                time: Some(time),
                events: events(n),
                ..Default::default()
            };
            let t = Instant::now();
            let out = ctx.run_ui(input, |ui| {
                if mode == "stock" {
                    egui::ScrollArea::both().show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(&mut text).id(id).code_editor().desired_width(f32::INFINITY));
                    });
                } else {
                    ed.show(ui, id, &[]);
                }
            });
            let shapes = ctx.tessellate(out.shapes, out.pixels_per_point);
            ms.push(t.elapsed().as_secs_f64() * 1e3);
            let mut textures = out.textures_delta;
            textures.set.drain().for_each(|(id, deltas)| deltas.iter().for_each(|d| raster.set_texture(id, d)));
            textures.clear();
            let t = Instant::now();
            raster.paint(&mut pixels, W, out.pixels_per_point, &shapes);
            draw.push(t.elapsed().as_secs_f64() * 1e3);
        }
        let first = ms[0];
        ms.sort_by(f64::total_cmp);
        draw.sort_by(f64::total_cmp);
        println!("{label:<16} first {first:>8.2} ms   median {:>7.2} ms   worst {:>8.2} ms   drawing {:>6.2} ms", ms[15], ms[29], draw[15]);
    };
    let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let wheel = |y| vec![Event::PointerMoved(pos2(600.0, 400.0)), Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, y), phase: egui::TouchPhase::Move,
        modifiers: Default::default(), source: egui::MouseWheelSource::Wheel }];
    frame("idle", &|_| vec![]);
    frame("type at start", &|_| vec![Event::Text("x".into())]);
    frame("enter", &|_| vec![key(Key::Enter, Modifiers::NONE)]);
    frame("wheel", &|_| wheel(-5.0));
    frame("page down", &|_| vec![key(Key::PageDown, Modifiers::NONE)]);
    frame("jump end/start", &|n| vec![key(if n % 2 == 0 { Key::End } else { Key::Home }, Modifiers::COMMAND)]);
    frame("select all", &|_| vec![key(Key::A, Modifiers::COMMAND)]);
    frame("undo", &|_| vec![key(Key::Z, Modifiers::COMMAND)]);
}
