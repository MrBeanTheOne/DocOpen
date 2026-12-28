//! What the mouse and keyboard do to the picture, tool by tool.
use super::text::TextBox;
use super::view::View;
use super::{MAX_SIZE, Paint, TOOL_KEYS, Tool, Tools};
use crate::picture::MAX_SIDE;
use crate::theme::Palette;
use egui::*;

type Point = (f32, f32);

/// What the held mouse button is doing. Points are in picture pixels.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Drag {
    None,
    Stroke { last: Point },
    Shape { from: Point, to: Point },
    Mark { from: Point },
    /// Pointer position within the floating pixels.
    Move { grip: Point },
    /// A text box opens here once the click is complete; sooner, it would lose the keyboard.
    Write { at: Point },
    /// The corner handle: the size the picture will get.
    Size { w: usize, h: usize },
}

impl Paint {
    pub(super) fn finish_drag(&mut self) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Stroke { .. } | Drag::Shape { .. } => self.canvas.commit(),
            _ => {}
        }
    }

    fn cancel_drag(&mut self) {
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Stroke { .. } | Drag::Shape { .. } => self.canvas.rollback(),
            _ => {}
        }
    }

    /// The handle that sizes the canvas, on the outside of its corner.
    fn corner(&self, view: View) -> Rect {
        let p = self.canvas.pixels();
        Rect::from_min_size(view.to_screen(p.w as f32, p.h as f32), vec2(9.0, 9.0))
    }

    /// Close enough to the handle, but never a pixel of the picture: those are for painting.
    fn on_corner(&self, view: View, p: Pos2) -> bool {
        let at = view.to_picture(p);
        self.corner(view).expand(5.0).contains(p) && !self.canvas.pixels().bounds().contains(at.0, at.1)
    }

    pub(super) fn pointer(&mut self, ui: &Ui, r: &Response, view: View, tools: &mut Tools) {
        let (pressed, down) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
        // A quick tap on a touchpad comes and goes within one frame.
        let ours = r.is_pointer_button_down_on() || r.clicked() || r.drag_stopped();
        if pressed && ours && let Some(p) = r.interact_pointer_pos() {
            r.request_focus();
            // The click that leaves a text box only does that.
            if self.text.is_none() {
                self.press(ui, view, p, tools);
            }
        }
        if self.drag == Drag::None {
            return;
        }
        // Every position since the last frame, so fast strokes stay round.
        let moves: Vec<Pos2> = ui.input(|i| i.events.iter().filter_map(|e| if let Event::PointerMoved(p) = e { Some(*p) } else { None }).collect());
        let shift = ui.input(|i| i.modifiers.shift);
        if matches!(self.drag, Drag::Stroke { .. }) {
            moves.iter().for_each(|&p| self.stroke(view.to_picture(p), tools));
        } else if let Some(p) = moves.last().copied().or(ui.input(|i| i.pointer.latest_pos())) {
            self.drag_to(view.to_picture(p), shift, tools);
        }
        if !down {
            self.finish_drag_at_release(ui.ctx(), tools);
        }
    }

    fn press(&mut self, ui: &Ui, view: View, p: Pos2, tools: &mut Tools) {
        let at = view.to_picture(p);
        if self.on_corner(view, p) {
            self.settle(ui.ctx(), tools);
            let pic = self.canvas.pixels();
            self.drag = Drag::Size { w: pic.w, h: pic.h };
            return;
        }
        if tools.tool == Tool::Select {
            if self.selection.is_some_and(|a| a.contains(at.0, at.1)) {
                self.lift();
                let o = self.floating_at().unwrap_or_default();
                self.drag = Drag::Move { grip: (at.0 - o.0 as f32, at.1 - o.1 as f32) };
            } else {
                self.deselect();
                self.drag = Drag::Mark { from: at };
            }
            return;
        }
        self.deselect();
        let (x, y) = (at.0.floor() as i32, at.1.floor() as i32);
        let inside = self.canvas.pixels().bounds().contains(at.0, at.1);
        match tools.tool {
            Tool::Brush | Tool::Eraser => {
                self.drag = Drag::Stroke { last: at };
                self.stroke(at, tools);
            }
            Tool::Line | Tool::Arrow | Tool::Rect | Tool::Ellipse => self.drag = Drag::Shape { from: at, to: at },
            Tool::Fill => {
                self.canvas.flood(x, y, self.ink(tools), tools.tolerance);
                self.canvas.commit();
            }
            Tool::Picker if inside => {
                let p = self.canvas.pixels();
                let c = p.px[y as usize * p.w + x as usize];
                tools.color = [c[0], c[1], c[2], 255];
                tools.tool = Tool::Brush; // picking a colour is for using it
                return;
            }
            Tool::Text if inside => self.drag = Drag::Write { at },
            _ => return,
        }
        if tools.tool != Tool::Eraser {
            tools.remember();
        }
    }

    fn stroke(&mut self, to: Point, tools: &Tools) {
        if let Drag::Stroke { last } = &mut self.drag {
            let from = std::mem::replace(last, to);
            self.canvas.line(from, to, tools.size, self.ink(tools));
        }
    }

    fn drag_to(&mut self, p: Point, shift: bool, tools: &Tools) {
        match self.drag {
            Drag::Shape { from, to } => {
                let p = if shift { constrained(tools.tool, from, p) } else { p };
                if p == to {
                    return;
                }
                self.drag = Drag::Shape { from, to: p };
                self.canvas.rollback();
                let ink = self.ink(tools);
                match tools.tool {
                    Tool::Line => self.canvas.line(from, p, tools.size, ink),
                    Tool::Arrow => self.canvas.arrow(from, p, tools.size, ink),
                    Tool::Ellipse => self.canvas.ellipse(from, p, tools.size, ink, tools.filled),
                    _ => self.canvas.rect(from, p, tools.size, ink, tools.filled),
                }
            }
            Drag::Mark { from } => self.mark(from, p),
            Drag::Move { grip } => {
                let at = ((p.0 - grip.0).round() as i32, (p.1 - grip.1).round() as i32);
                if self.floating_at() != Some(at) {
                    self.float_to(at);
                }
            }
            Drag::Size { .. } => {
                let side = |v: f32| (v.round() as usize).clamp(1, MAX_SIDE);
                self.drag = Drag::Size { w: side(p.0), h: side(p.1) };
            }
            Drag::Stroke { .. } | Drag::Write { .. } | Drag::None => {}
        }
    }

    fn finish_drag_at_release(&mut self, ctx: &Context, tools: &Tools) {
        match self.drag {
            Drag::Size { w, h } => {
                self.drag = Drag::None;
                self.reshape(ctx, tools, |c, new| c.resize(w, h, new));
            }
            Drag::Write { at } => {
                self.drag = Drag::None;
                self.text = Some(TextBox { at, text: String::new(), focus: true });
            }
            _ => self.finish_drag(),
        }
    }

    pub(super) fn keys(&mut self, ui: &Ui, view: View, area: Rect, tools: &mut Tools) {
        let ctx = ui.ctx();
        for event in ui.input(|i| i.events.clone()) {
            match event {
                Event::Copy => self.copy(ctx),
                Event::Cut if self.has_selection() => {
                    self.copy(ctx);
                    self.delete();
                }
                Event::PasteImage(image) => {
                    let corner = view.to_picture(area.min + vec2(24.0, 24.0));
                    self.paste(ctx, tools, &image, (corner.0.ceil() as i32, corner.1.ceil() as i32));
                    tools.tool = Tool::Select; // ready to be moved into place
                }
                Event::Key { key, pressed: true, modifiers: m, .. } => match key {
                    Key::Escape if self.drag != Drag::None => self.cancel_drag(),
                    Key::Escape => self.deselect(),
                    Key::Delete | Key::Backspace if self.has_selection() => self.delete(),
                    Key::A if m.command => {
                        self.select_all(ctx, tools);
                        tools.tool = Tool::Select;
                    }
                    Key::Z if m.command && m.shift => self.reshape(ctx, tools, |c, _| c.redo()),
                    Key::Y if m.command => self.reshape(ctx, tools, |c, _| c.redo()),
                    Key::Z if m.command => self.undo(ctx, tools),
                    Key::Num0 if m.command => self.fit(),
                    Key::Num1 if m.command => self.zoom_to(1.0),
                    Key::OpenBracket => tools.size = (tools.size / 1.25).min(tools.size - 1.0).round().max(1.0),
                    Key::CloseBracket => tools.size = (tools.size * 1.25).max(tools.size + 1.0).round().min(MAX_SIZE),
                    Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if self.has_selection() => {
                        let n = if m.shift { 10 } else { 1 };
                        let (dx, dy) = match key {
                            Key::ArrowLeft => (-n, 0),
                            Key::ArrowRight => (n, 0),
                            Key::ArrowUp => (0, -n),
                            _ => (0, n),
                        };
                        self.lift();
                        if let Some((x, y)) = self.floating_at() {
                            self.float_to((x + dx, y + dy));
                        }
                    }
                    _ if m.is_none() && self.drag == Drag::None => {
                        if let Some((tool, _)) = TOOL_KEYS.iter().find(|t| t.1 == key) {
                            self.take(ctx, tools, *tool);
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    /// Everything on top of the picture that isn't part of it.
    pub(super) fn overlays(&self, ui: &Ui, r: &Response, view: View, tools: &Tools, pal: &Palette, accent: Color32) {
        let painter = ui.painter();
        if let Some(a) = self.selection {
            let b = view.rect(a.x as f32, a.y as f32, a.w as f32, a.h as f32);
            painter.rect_stroke(b, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);
            let ring = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
            painter.extend(Shape::dashed_line(&ring, Stroke::new(1.0, Color32::BLACK), 4.0, 4.0));
        }
        painter.rect(self.corner(view), 0.0, pal.raised, Stroke::new(1.0, pal.muted), StrokeKind::Inside);
        if let Drag::Size { w, h } = self.drag {
            let b = view.rect(0.0, 0.0, w as f32, h as f32);
            painter.rect_stroke(b, 0.0, Stroke::new(1.0, accent), StrokeKind::Outside);
            painter.text(b.right_bottom() + vec2(8.0, 14.0), Align2::LEFT_TOP, format!("{w} × {h}"), FontId::proportional(12.0), pal.text);
        }

        let Some(p) = r.hover_pos() else { return };
        let at = view.to_picture(p);
        let over_selection = tools.tool == Tool::Select && self.selection.is_some_and(|a| a.contains(at.0, at.1));
        if self.on_corner(view, p) || matches!(self.drag, Drag::Size { .. }) {
            ui.set_cursor_icon(CursorIcon::ResizeNwSe);
        } else if over_selection || matches!(self.drag, Drag::Move { .. }) {
            ui.set_cursor_icon(CursorIcon::Move);
        } else if self.text.is_none() {
            ui.set_cursor_icon(if tools.tool == Tool::Text { CursorIcon::Text } else { CursorIcon::Crosshair });
        }
        // The tip of the brush, at its real size.
        let radius = tools.size * view.unit() / 2.0;
        if matches!(tools.tool, Tool::Brush | Tool::Eraser) && radius > 3.0 {
            painter.circle_stroke(p, radius, Stroke::new(1.0, Color32::from_black_alpha(140)));
            painter.circle_stroke(p, radius + 1.0, Stroke::new(1.0, Color32::from_white_alpha(140)));
        }
    }
}

/// Shift: lines snap to 45° steps, boxes become square and ellipses round.
fn constrained(tool: Tool, from: Point, to: Point) -> Point {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    if matches!(tool, Tool::Line | Tool::Arrow) {
        let step = std::f32::consts::FRAC_PI_4;
        let (s, c) = ((dy.atan2(dx) / step).round() * step).sin_cos();
        let len = dx.hypot(dy);
        return (from.0 + c * len, from.1 + s * len);
    }
    let side = dx.abs().min(dy.abs());
    (from.0 + side.copysign(dx), from.1 + side.copysign(dy))
}
