//! The selection: marking, moving, cutting, copying, pasting.
use super::{Paint, Tools};
use crate::canvas::{Area, Ink, Pixels};
use egui::{ColorImage, Context};

/// Pixels lifted off the canvas or pasted. They belong to the canvas' unfinished step, so
/// they can be moved again and again without leaving holes.
pub struct Floating {
    px: Pixels,
    at: (i32, i32),
    /// Where they were taken from; nothing for pasted ones.
    hole: Option<Area>,
}

impl Paint {
    pub fn has_selection(&self) -> bool {
        self.selection.is_some()
    }

    pub fn select_all(&mut self, ctx: &Context, tools: &Tools) {
        self.settle(ctx, tools);
        self.selection = Some(self.canvas.pixels().bounds());
    }

    pub(super) fn deselect(&mut self) {
        if self.floating.take().is_some() {
            self.canvas.commit();
        }
        self.selection = None;
    }

    /// Marks the area between two corners.
    pub(super) fn mark(&mut self, a: (f32, f32), b: (f32, f32)) {
        let (x, y) = (a.0.min(b.0).floor() as i32, a.1.min(b.1).floor() as i32);
        let area = Area { x, y, w: a.0.max(b.0).ceil() as i32 - x, h: a.1.max(b.1).ceil() as i32 - y };
        let area = area.meet(self.canvas.pixels().bounds());
        // A click that barely moved isn't a selection.
        self.selection = (area.w >= 2 && area.h >= 2).then_some(area);
    }

    /// Picks the selected pixels up, unless they already float.
    pub(super) fn lift(&mut self) {
        if let (None, Some(a)) = (&self.floating, self.selection) {
            self.canvas.commit();
            self.floating = Some(Floating { px: self.canvas.pixels().copy(a), at: (a.x, a.y), hole: Some(a) });
        }
    }

    pub(super) fn floating_at(&self) -> Option<(i32, i32)> {
        self.floating.as_ref().map(|f| f.at)
    }

    pub(super) fn float_to(&mut self, at: (i32, i32)) {
        let blank = self.blank();
        let Some(f) = &mut self.floating else { return };
        // Keep a corner in reach, so it can't be lost outside.
        let b = self.canvas.pixels().bounds();
        let (w, h) = (f.px.w as i32, f.px.h as i32);
        f.at = (at.0.clamp(4 - w, b.w - 4), at.1.clamp(4 - h, b.h - 4));
        self.canvas.rollback();
        if let Some(hole) = f.hole {
            self.canvas.fill(hole, blank);
        }
        self.canvas.stamp(f.at, &f.px);
        self.selection = Some(Area { x: f.at.0, y: f.at.1, w, h });
    }

    /// Removes the selected pixels.
    pub fn delete(&mut self) {
        let blank = self.blank();
        if let Some(f) = self.floating.take() {
            self.canvas.rollback();
            if let Some(hole) = f.hole {
                self.canvas.fill(hole, blank);
            }
        } else if let Some(a) = self.selection {
            self.canvas.fill(a, blank);
        }
        self.canvas.commit();
        self.selection = None;
    }

    pub fn crop(&mut self, ctx: &Context, tools: &Tools) {
        if let Some(a) = self.selection {
            self.reshape(ctx, tools, |c, _| c.crop(a));
        }
    }

    /// Copies the selection, or everything when nothing is selected.
    pub fn copy(&self, ctx: &Context) {
        let pic = self.canvas.pixels();
        let part = match (&self.floating, self.selection) {
            (Some(f), _) => f.px.clone(),
            (_, Some(a)) => pic.copy(a),
            _ => pic.clone(),
        };
        ctx.copy_image(ColorImage::from_rgba_unmultiplied([part.w, part.h], part.px.as_flattened()));
    }

    /// Pastes as something that can still be moved. `near` is where the user is looking.
    pub fn paste(&mut self, ctx: &Context, tools: &Tools, image: &ColorImage, near: (i32, i32)) {
        self.settle(ctx, tools);
        let px = pixels(image);
        let (w, h) = (self.canvas.pixels().w, self.canvas.pixels().h);
        if px.w > w || px.h > h {
            // Make room rather than lose part of it.
            let (w, h) = (w.max(px.w), h.max(px.h));
            self.reshape(ctx, tools, |c, new| c.resize(w, h, new));
        }
        let b = self.canvas.pixels().bounds();
        let at = (near.0.clamp(0, b.w - px.w as i32), near.1.clamp(0, b.h - px.h as i32));
        self.floating = Some(Floating { px, at, hole: None });
        self.float_to(at);
    }

    pub(super) fn ink(&self, tools: &Tools) -> Ink {
        if tools.tool == super::Tool::Eraser { self.blank() } else { Ink::Color(tools.color) }
    }
}

pub fn pixels(image: &ColorImage) -> Pixels {
    let [w, h] = image.resolution();
    Pixels::new(w, h, image.pixels().iter().map(|c| c.to_srgba_unmultiplied()).collect())
}
