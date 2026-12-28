//! The native window: feeds input to egui, draws the result on the CPU, and sleeps in
//! between. Does for one window what eframe would, without a graphics driver.
pub mod raster;

use crate::gdi::Dib;
use egui::{Context, RawInput, Ui, ViewportBuilder, ViewportCommand, ViewportEvent, ViewportId, ViewportInfo};
use egui_winit::winit::application::ApplicationHandler;
use egui_winit::winit::event::WindowEvent;
use egui_winit::winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use egui_winit::winit::window::{Window, WindowId};
use egui_winit::{ActionRequested, accesskit_winit};
use raster::Raster;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// What the shell runs.
pub trait Content {
    fn frame(&mut self, ui: &mut Ui);
    /// Sees all input before egui does.
    fn input(&mut self, _ctx: &Context, _input: &mut RawInput) {}
    /// The window closed normally.
    fn exit(&mut self) {}
}

enum Wake {
    Repaint(Instant),
    Access(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for Wake {
    fn from(e: accesskit_winit::Event) -> Self {
        Wake::Access(e)
    }
}

/// Opens the window and stays in it until it closes. `make` gets the egui context and
/// the window handle. A window built with `visible(false)` waits for `ViewportCommand::Visible`.
pub fn run<C: Content>(ctx: Context, window: ViewportBuilder, make: impl FnOnce(&Context, isize) -> C) {
    let events = EventLoop::with_user_event().build().expect("event loop");
    let proxy = events.create_proxy();
    let mut runner = Runner { start: Some((ctx, window, make)), proxy, shell: None };
    events.run_app(&mut runner).expect("event loop");
}

struct Runner<C, M> {
    start: Option<(Context, ViewportBuilder, M)>,
    proxy: EventLoopProxy<Wake>,
    shell: Option<Shell<C>>,
}

struct Shell<C> {
    content: C,
    ctx: Context,
    window: Window,
    hwnd: isize,
    input: egui_winit::State,
    info: ViewportInfo,
    raster: Raster,
    dib: Option<Dib>,
    /// When the next frame is due, if one is wanted at all.
    next: Option<Instant>,
    last: Instant,
}

impl<C: Content, M: FnOnce(&Context, isize) -> C> ApplicationHandler<Wake> for Runner<C, M> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        let Some((ctx, builder, make)) = self.start.take() else { return };
        let visible = builder.visible.unwrap_or(true);
        ctx.set_embed_viewports(true);
        ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        // Shown only once there is something in it.
        let window = egui_winit::create_window(&ctx, events, &builder.with_visible(false)).expect("window");
        let hwnd = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
            _ => unreachable!("not a Windows window"),
        };
        let scale = window.scale_factor() as f32;
        let mut input = egui_winit::State::new(ctx.clone(), ViewportId::ROOT, events, Some(scale), window.theme(), None);
        input.init_accesskit(events, &window, self.proxy.clone());
        let proxy = self.proxy.clone();
        ctx.set_request_repaint_callback(move |r| {
            if let Some(when) = Instant::now().checked_add(r.delay) {
                let _ = proxy.send_event(Wake::Repaint(when));
            }
        });
        let content = make(&ctx, hwnd);
        let now = Instant::now();
        let mut shell =
            Shell { content, ctx, window, hwnd, input, info: Default::default(), raster: Default::default(), dib: None, next: None, last: now };
        shell.frame(events);
        if visible {
            shell.window.set_visible(true);
            shell.present();
        }
        self.shell = Some(shell);
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(s) = &mut self.shell else { return };
        match &event {
            // Windows lost part of the picture; the last frame is still right.
            WindowEvent::RedrawRequested => return s.present(),
            WindowEvent::CloseRequested => {
                s.info.events.push(ViewportEvent::Close);
                s.wake(Instant::now());
            }
            _ => {}
        }
        if s.input.on_window_event(&s.window, &event).repaint {
            s.wake(Instant::now());
        }
        // Dragging an edge runs inside Windows' own loop, so this can't wait for ours.
        if matches!(event, WindowEvent::Resized(_)) {
            s.frame(events);
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, wake: Wake) {
        let Some(s) = &mut self.shell else { return };
        match wake {
            Wake::Repaint(when) => s.wake(when),
            Wake::Access(e) => {
                match e.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => s.ctx.enable_accesskit(),
                    accesskit_winit::WindowEvent::ActionRequested(r) => s.input.on_accesskit_action_request(r),
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => s.ctx.disable_accesskit(),
                }
                s.wake(Instant::now());
            }
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let Some(s) = &mut self.shell else { return };
        if s.due().is_some_and(|t| t <= Instant::now()) {
            s.frame(events);
        }
        events.set_control_flow(s.due().map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(s) = &mut self.shell {
            s.content.exit();
        }
    }
}

impl<C: Content> Shell<C> {
    fn wake(&mut self, when: Instant) {
        self.next = Some(self.next.map_or(when, |n| n.min(when)));
    }

    /// No faster than the monitor: a gaming mouse reports 1000 moves a second.
    fn due(&self) -> Option<Instant> {
        let hz = self.info.monitor_refresh_rate.unwrap_or(60.0).clamp(30.0, 240.0);
        self.next.map(|n| n.max(self.last + Duration::from_secs_f32(1.0 / hz)))
    }

    /// One round of input, app, and picture. Minimised, it still runs, just without the
    /// picture: files arrive from other launches, and recovery copies are due.
    fn frame(&mut self, events: &ActiveEventLoop) {
        self.next = None;
        self.last = Instant::now();
        egui_winit::update_viewport_info(&mut self.info, &self.ctx, &self.window, false);
        let mut input = self.input.take_egui_input(&self.window);
        input.viewports.insert(ViewportId::ROOT, self.info.clone());
        self.info.events.clear();
        let closing = input.viewport().close_requested();
        self.content.input(&self.ctx, &mut input);

        let mut out = self.ctx.run_ui(input, |ui| self.content.frame(ui));
        self.input.handle_platform_output(&self.window, out.platform_output);
        for (id, deltas) in out.textures_delta.set.drain() {
            deltas.iter().for_each(|d| self.raster.set_texture(id, d));
        }
        let size = self.window.inner_size();
        if size.width > 0 && size.height > 0 {
            let (w, h) = (size.width as i32, size.height as i32);
            if self.dib.as_ref().is_none_or(|d| (d.w, d.h) != (w, h)) {
                self.dib = None; // free the old one first
                self.dib = Dib::new(w, h);
            }
            if let Some(dib) = &mut self.dib {
                let shapes = self.ctx.tessellate(out.shapes, out.pixels_per_point);
                self.raster.paint(dib.pixels(), w as usize, out.pixels_per_point, &shapes);
            }
            self.present();
        }
        out.textures_delta.free.drain().for_each(|id| self.raster.free_texture(id));

        let commands = out.viewport_output.remove(&ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
        if closing && !commands.contains(&ViewportCommand::CancelClose) {
            return events.exit();
        }
        let mut actions = vec![];
        egui_winit::process_viewport_commands(&self.ctx, &mut self.info, commands, &self.window, &mut actions);
        actions.into_iter().for_each(|a| self.act(a));
        if !self.info.events.is_empty() || !self.input.egui_input().events.is_empty() {
            self.wake(Instant::now());
        }
    }

    fn present(&self) {
        if let Some(dib) = &self.dib {
            dib.present(self.hwnd);
        }
    }

    fn act(&mut self, action: ActionRequested) {
        let event = match action {
            ActionRequested::Cut => egui::Event::Cut,
            ActionRequested::Copy => egui::Event::Copy,
            ActionRequested::Paste => match (self.input.clipboard_text(), self.input.clipboard_image()) {
                (Some(text), _) if !text.is_empty() => egui::Event::Paste(text),
                (_, Some(image)) => egui::Event::PasteImage(Arc::new(image)),
                _ => return,
            },
            ActionRequested::Screenshot(callback) => {
                if let Some(dib) = &mut self.dib {
                    let size = [dib.w as usize, dib.h as usize];
                    let rgb = |p: &u32| egui::Color32::from_rgb((p >> 16) as u8, (p >> 8) as u8, *p as u8);
                    let image = egui::ColorImage::new(size, dib.pixels().iter().map(rgb).collect::<Vec<_>>());
                    callback.complete(Arc::new(image));
                }
                return;
            }
            ActionRequested::PaintWhileHidden => return,
        };
        self.input.egui_input_mut().events.push(event);
    }
}
