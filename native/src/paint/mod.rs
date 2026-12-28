//! An image tab: the picture, what is selected, and how it is shown.
mod select;
mod text;
mod tools;
mod view;

use crate::canvas::{Area, CLEAR, Canvas, Ink, Pixels, Px, WHITE};
use crate::picture::Meta;
use crate::theme::Palette;
use egui::*;
use select::Floating;
pub use select::pixels;
pub use text::FONTS;
use text::{Look, TextBox};
use tools::Drag;
use view::View;

const ZOOM: std::ops::RangeInclusive<f32> = 0.05..=32.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Select,
    Brush,
    Eraser,
    Picker,
    Text,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Fill,
}

/// The key that takes each tool in hand.
pub const TOOL_KEYS: [(Tool, Key); 10] = [
    (Tool::Select, Key::S), (Tool::Brush, Key::B), (Tool::Eraser, Key::E), (Tool::Picker, Key::I), (Tool::Fill, Key::F),
    (Tool::Text, Key::T), (Tool::Line, Key::L), (Tool::Arrow, Key::A), (Tool::Rect, Key::R), (Tool::Ellipse, Key::O),
];

pub const MAX_SIZE: f32 = 200.0;

/// The colours that are always there.
pub const SWATCHES: [Px; 16] = [
    [0, 0, 0, 255], [90, 96, 108, 255], [160, 166, 178, 255], [255, 255, 255, 255],
    [220, 38, 38, 255], [249, 115, 22, 255], [234, 179, 8, 255], [34, 197, 94, 255],
    [20, 184, 166, 255], [59, 130, 246, 255], [37, 63, 175, 255], [110, 98, 242, 255],
    [168, 85, 247, 255], [232, 69, 139, 255], [120, 72, 40, 255], [250, 204, 170, 255],
];

/// The tool in hand and its settings; shared by all image tabs.
pub struct Tools {
    pub tool: Tool,
    pub color: Px,
    /// Colours used that aren't swatches, latest first.
    pub recent: Vec<Px>,
    pub size: f32,
    pub filled: bool,
    pub tolerance: u8,
    pub font: usize,
    pub text_size: f32,
}

impl Default for Tools {
    fn default() -> Self {
        Tools { tool: Tool::Brush, color: [0x3b, 0x82, 0xf6, 255], recent: vec![], size: 4.0, filled: false, tolerance: 32, font: 0, text_size: 28.0 }
    }
}

impl Tools {
    /// Notes that the colour was really used.
    fn remember(&mut self) {
        let c = self.color;
        if !SWATCHES.contains(&c) {
            self.recent.retain(|r| *r != c);
            self.recent.insert(0, c);
            self.recent.truncate(8);
        }
    }
}

pub struct Paint {
    pub canvas: Canvas,
    pub meta: Meta,
    /// The file can't hold clear pixels (JPEG): erasing means white.
    pub opaque: bool,
    selection: Option<Area>,
    /// Pasted or picked-up pixels that are still being placed.
    floating: Option<Floating>,
    text: Option<TextBox>,
    drag: Drag,
    /// None fits the window.
    zoom: Option<f32>,
    /// Picture position in the middle of the window.
    center: (f32, f32),
    /// Zoom of the last frame, for display.
    pub shown_zoom: f32,
}

impl Paint {
    pub fn new(pic: Pixels, meta: Meta, opaque: bool) -> Self {
        let center = (pic.w as f32 / 2.0, pic.h as f32 / 2.0);
        Paint {
            canvas: Canvas::new(pic),
            meta,
            opaque,
            selection: None,
            floating: None,
            text: None,
            drag: Drag::None,
            zoom: None,
            center,
            shown_zoom: 1.0,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.canvas.is_dirty() || self.text.as_ref().is_some_and(|t| !t.text.is_empty())
    }

    /// What is left where something is taken away.
    fn blank(&self) -> Ink {
        if self.opaque { Ink::Color(WHITE) } else { Ink::Erase }
    }

    fn new_area(&self) -> Px {
        if self.opaque { WHITE } else { CLEAR }
    }

    /// Finishes whatever is in progress, so the canvas is what the user sees.
    pub fn settle(&mut self, ctx: &Context, tools: &Tools) {
        self.finish_drag();
        if let Some(t) = self.text.take() {
            t.draw(ctx, &mut self.canvas, &look(tools));
        }
        self.floating = None;
        self.canvas.commit();
    }

    /// Just written to a file; what is on screen now matches it.
    pub fn saved_as(&mut self, jpeg: bool) {
        self.opaque = jpeg;
        if jpeg {
            self.canvas.flatten();
        }
        self.canvas.mark_saved();
    }

    // --- whole picture ---

    /// Runs something that changes the picture's shape, and shows all of it again.
    pub fn reshape(&mut self, ctx: &Context, tools: &Tools, f: impl FnOnce(&mut Canvas, Px)) {
        self.settle(ctx, tools);
        self.selection = None;
        let before = (self.canvas.pixels().w, self.canvas.pixels().h);
        let new = self.new_area();
        f(&mut self.canvas, new);
        let after = (self.canvas.pixels().w, self.canvas.pixels().h);
        if before != after {
            self.zoom = None;
            self.center = (after.0 as f32 / 2.0, after.1 as f32 / 2.0);
        }
    }

    pub fn undo(&mut self, ctx: &Context, tools: &Tools) {
        if self.text.take().is_some() || self.floating.is_some() {
            // Not in the history yet: just drop it.
            self.floating = None;
            self.selection = None;
            self.canvas.rollback();
        } else {
            self.reshape(ctx, tools, |c, _| c.undo());
        }
    }

    pub fn clear(&mut self, ctx: &Context, tools: &Tools) {
        self.reshape(ctx, tools, |c, _| c.fill(c.pixels().bounds(), Ink::Color(WHITE)));
        self.canvas.commit();
    }

    // --- one frame ---

    pub fn fit(&mut self) {
        self.zoom = None;
    }

    pub fn zoom_to(&mut self, zoom: f32) {
        self.zoom = Some(zoom.clamp(*ZOOM.start(), *ZOOM.end()));
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom_to(self.shown_zoom * factor);
    }

    /// Takes a tool in hand, finishing what the last one was doing.
    pub fn take(&mut self, ctx: &Context, tools: &mut Tools, tool: Tool) {
        if tools.tool != tool {
            self.settle(ctx, tools);
            tools.tool = tool;
        }
    }

    /// Works out where the picture goes, and applies zooming and scrolling.
    fn place(&mut self, ui: &Ui, area: Rect, r: &Response) -> View {
        let scale = ui.pixels_per_point();
        let (w, h) = (self.canvas.pixels().w as f32, self.canvas.pixels().h as f32);
        let room = (area.size() - vec2(48.0, 48.0)).max(vec2(16.0, 16.0)) * scale;
        let fit = (room.x / w).min(room.y / h).clamp(*ZOOM.start(), 1.0);
        let mut zoom = self.zoom.unwrap_or(fit);
        if r.contains_pointer() {
            let (factor, wheel) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta()));
            if factor != 1.0 && let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                // What is under the pointer stays there.
                let next = (zoom * factor).clamp(*ZOOM.start(), *ZOOM.end());
                let d = (p - area.center()) * scale * (1.0 / zoom - 1.0 / next);
                self.center = (self.center.0 + d.x, self.center.1 + d.y);
                (zoom, self.zoom) = (next, Some(next));
            } else if wheel != Vec2::ZERO {
                self.pan(wheel, scale, zoom);
            }
            if ui.input(|i| i.pointer.middle_down()) {
                self.pan(ui.input(|i| i.pointer.delta()), scale, zoom);
                ui.set_cursor_icon(CursorIcon::Grabbing);
            }
        }
        // Fits: centred. Larger: no further than its edges, plus a little air.
        let hold = |c: f32, side: f32, room: f32| {
            let half = room / zoom / 2.0;
            if side <= half * 2.0 { side / 2.0 } else { c.clamp(half, side - half) }
        };
        self.center = (hold(self.center.0, w, room.x), hold(self.center.1, h, room.y));
        let origin = |mid: f32, c: f32| (mid * scale - c * zoom).round() as i32;
        self.shown_zoom = zoom;
        View { origin: (origin(area.center().x, self.center.0), origin(area.center().y, self.center.1)), zoom, scale }
    }

    fn pan(&mut self, by: Vec2, scale: f32, zoom: f32) {
        self.center = (self.center.0 - by.x * scale / zoom, self.center.1 - by.y * scale / zoom);
    }

    pub fn show(&mut self, ui: &mut Ui, id: Id, tools: &mut Tools, pal: &Palette, accent: Color32) -> Response {
        let area = ui.max_rect();
        ui.set_clip_rect(area.intersect(ui.clip_rect()));
        let r = ui.interact(area, id, Sense::click_and_drag());
        let view = self.place(ui, area, &r);
        if r.has_focus() {
            let keep = EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true };
            ui.memory_mut(|m| m.set_focus_lock_filter(id, keep));
            self.keys(ui, view, area, tools);
        }
        self.pointer(ui, &r, view, tools);

        ui.painter().rect_filled(area, 0.0, pal.bar);
        view::show(ui.painter(), view, self.canvas.pixels());
        let (w, h) = (self.canvas.pixels().w as f32, self.canvas.pixels().h as f32);
        let line = Stroke::new(1.0, pal.border_strong);
        ui.painter().rect_stroke(view.rect(0.0, 0.0, w, h), 0.0, line, StrokeKind::Outside);
        self.overlays(ui, &r, view, tools, pal, accent);

        if let Some(mut t) = self.text.take() {
            let left = t.show(ui, id.with("text"), view, w as usize, &look(tools), accent);
            let cancel = left && ui.input(|i| i.key_pressed(Key::Escape));
            if left && !cancel {
                t.draw(ui.ctx(), &mut self.canvas, &look(tools));
                self.canvas.commit();
            }
            if left {
                r.request_focus();
            } else {
                self.text = Some(t);
            }
        }
        r.widget_info(|| WidgetInfo::labeled(Role::Image, true, format!("Picture, {w} by {h} pixels")));
        r
    }
}

fn look(tools: &Tools) -> Look {
    Look { font: tools.font, size: tools.text_size, color: tools.color }
}
