//! Where the picture is on screen, and drawing it there straight from its pixels.
use crate::canvas::{Pixels, Px};
use crate::shell::raster::{Drawing, Rows};
use egui::*;
use std::sync::Arc;

/// Side of the squares that show through clear parts, in window pixels.
const CHECK: i32 = 8;
/// Shrinking reads at most this many picture pixels each way per window pixel.
const MAX_SAMPLES: usize = 4;

/// Maps between picture pixels and the screen. One picture pixel at 100% is one pixel
/// of the monitor, whatever Windows' scaling, so screenshots stay sharp.
#[derive(Clone, Copy)]
pub struct View {
    /// Window pixel of the picture's top left corner.
    pub origin: (i32, i32),
    pub zoom: f32,
    /// Window pixels per egui point.
    pub scale: f32,
}

impl View {
    pub fn to_picture(self, p: Pos2) -> (f32, f32) {
        let at = |v: f32, o: i32| (v * self.scale - o as f32) / self.zoom;
        (at(p.x, self.origin.0), at(p.y, self.origin.1))
    }

    pub fn to_screen(self, x: f32, y: f32) -> Pos2 {
        let at = |v: f32, o: i32| (v * self.zoom + o as f32) / self.scale;
        pos2(at(x, self.origin.0), at(y, self.origin.1))
    }

    /// Points per picture pixel.
    pub fn unit(self) -> f32 {
        self.zoom / self.scale
    }

    pub fn rect(self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_max(self.to_screen(x, y), self.to_screen(x + w, y + h))
    }
}

pub fn show(painter: &Painter, view: View, pic: &Pixels) {
    let pic = pic.clone();
    let rect = view.rect(0.0, 0.0, pic.w as f32, pic.h as f32);
    let draw = Drawing(Box::new(move |rows: &mut Rows| paint(rows, view, &pic)));
    painter.with_clip_rect(rect.intersect(painter.clip_rect())).add(epaint::PaintCallback { rect, callback: Arc::new(draw) });
}

fn paint(rows: &mut Rows, view: View, pic: &Pixels) {
    let step = 1.0 / view.zoom;
    // Picture pixels under window pixel `v`: from the first up to the second.
    let under = |v: i32, side: usize| {
        let from = (v as f32 * step).clamp(0.0, side as f32 - 1.0);
        let to = (from + step).min(side as f32);
        (from as usize, (to as usize).max(from as usize + 1))
    };
    rows.each(|y, x0, out| {
        let (sy0, sy1) = under(y - view.origin.1, pic.h);
        for (i, d) in out.iter_mut().enumerate() {
            let x = x0 + i as i32;
            let (sx0, sx1) = under(x - view.origin.0, pic.w);
            let p = if sx1 - sx0 == 1 && sy1 - sy0 == 1 { pic.px[sy0 * pic.w + sx0] } else { average(pic, sx0..sx1, sy0..sy1) };
            *d = over_checks(p, x, y);
        }
    });
}

fn average(pic: &Pixels, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> Px {
    let (mut sum, mut n) = ([0u32; 4], 0);
    for y in ys.clone().step_by(ys.len().div_ceil(MAX_SAMPLES)) {
        for x in xs.clone().step_by(xs.len().div_ceil(MAX_SAMPLES)) {
            let p = pic.px[y * pic.w + x];
            let a = p[3] as u32;
            sum = [sum[0] + p[0] as u32 * a, sum[1] + p[1] as u32 * a, sum[2] + p[2] as u32 * a, sum[3] + a];
            n += 1;
        }
    }
    let a = sum[3].max(1);
    [(sum[0] / a) as u8, (sum[1] / a) as u8, (sum[2] / a) as u8, (sum[3] / n) as u8]
}

fn over_checks(p: Px, x: i32, y: i32) -> u32 {
    let a = p[3] as u32;
    let back = if a == 255 || (x / CHECK + y / CHECK) % 2 == 0 { 0xcc } else { 0xff };
    let c = |v: u8| (v as u32 * a + back * (255 - a) + 127) / 255;
    c(p[0]) << 16 | c(p[1]) << 8 | c(p[2])
}
