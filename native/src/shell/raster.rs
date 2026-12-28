//! Draws egui's output on the CPU. A GPU driver would cost some 200 MB of memory in
//! this process; a notepad's worth of triangles does not need one.
//!
//! Colours are blended in gamma space with premultiplied alpha, as egui expects.
use egui::epaint::{ClippedPrimitive, ImageData, ImageDelta, Primitive, Vertex};
use egui::{Color32, Mesh, Pos2, Rect, TextureId, pos2};
use std::collections::HashMap;

/// Fewer pixels than this per thread are not worth starting one for.
const PIXELS_PER_THREAD: usize = 400_000;
const MAX_THREADS: usize = 8;

/// Something that paints its own pixels, put on screen with `PaintCallback`. Called once
/// per band of rows, from several threads.
pub struct Drawing(pub Box<dyn Fn(&mut Rows) + Send + Sync>);

/// The rows and columns a `Drawing` may fill, in window pixels.
pub struct Rows<'a, 'b> {
    band: &'a mut Band<'b>,
    clip: Clip,
}

impl Rows<'_, '_> {
    /// Calls `f` with each row's y, the x of its first pixel, and its pixels (0x00RRGGBB).
    pub fn each(&mut self, mut f: impl FnMut(i32, i32, &mut [u32])) {
        let c = self.clip;
        (c.y0..c.y1).for_each(|y| f(y, c.x0, self.band.span(y, c.x0, c.x1)));
    }
}

struct Texture {
    w: usize,
    h: usize,
    px: Vec<Color32>,
}

#[derive(Default)]
pub struct Raster {
    textures: HashMap<TextureId, Texture>,
}

impl Raster {
    pub fn set_texture(&mut self, id: TextureId, delta: &ImageDelta) {
        let ImageData::Color(img) = &delta.image;
        let [w, h] = img.resolution();
        match (delta.pos, self.textures.get_mut(&id)) {
            (Some([x, y]), Some(t)) => {
                for (row, src) in img.pixels().chunks_exact(w).enumerate() {
                    let at = (y + row) * t.w + x;
                    t.px[at..at + w].copy_from_slice(src);
                }
            }
            _ => drop(self.textures.insert(id, Texture { w, h, px: img.pixels().to_vec() })),
        }
    }

    pub fn free_texture(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }

    /// Fills `out` (0x00RRGGBB, `width` per row) with one frame.
    pub fn paint(&self, out: &mut [u32], width: usize, scale: f32, frame: &[ClippedPrimitive]) {
        let threads = (out.len() / PIXELS_PER_THREAD).clamp(1, MAX_THREADS);
        let rows = (out.len() / width).div_ceil(threads);
        let band = |i: usize, px| {
            let mut b = Band { px, width, top: (i * rows) as i32 };
            b.px.fill(0);
            frame.iter().for_each(|p| self.primitive(&mut b, p, scale));
        };
        std::thread::scope(|s| {
            let mut bands = out.chunks_mut(rows * width).enumerate();
            let first = bands.next();
            for (i, px) in bands {
                s.spawn(move || band(i, px));
            }
            if let Some((i, px)) = first {
                band(i, px);
            }
        });
    }

    fn primitive(&self, b: &mut Band, p: &ClippedPrimitive, scale: f32) {
        let clip = b.clip(p.clip_rect, scale);
        if clip.is_empty() {
            return;
        }
        match &p.primitive {
            Primitive::Mesh(mesh) => {
                if let Some(t) = self.textures.get(&mesh.texture_id) {
                    b.mesh(mesh, t, clip, scale);
                }
            }
            Primitive::Clear(r) => {
                let r = b.clip(r.intersect(p.clip_rect), scale);
                (r.y0..r.y1).for_each(|y| b.span(y, r.x0, r.x1).fill(0));
            }
            Primitive::Callback(c) => {
                if let Some(d) = c.callback.downcast_ref::<Drawing>() {
                    (d.0)(&mut Rows { band: b, clip });
                }
            }
        }
    }
}

/// Pixel rectangle: from the first of each pair up to, not including, the second.
#[derive(Clone, Copy)]
struct Clip {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Clip {
    fn is_empty(&self) -> bool {
        self.x0 >= self.x1 || self.y0 >= self.y1
    }
}

/// A run of whole rows of the output, drawn by one thread.
struct Band<'a> {
    px: &'a mut [u32],
    width: usize,
    top: i32,
}

/// First pixel whose centre is at or after `v`. Shapes that share an edge therefore
/// never both draw a pixel, nor leave one out.
fn first(v: f32) -> i32 {
    (v - 0.5).ceil() as i32
}

impl Band<'_> {
    fn clip(&self, r: Rect, scale: f32) -> Clip {
        let px = |v: f32| (v * scale).round() as i32;
        let bottom = self.top + (self.px.len() / self.width) as i32;
        Clip { x0: px(r.min.x).max(0), y0: px(r.min.y).max(self.top), x1: px(r.max.x).min(self.width as i32), y1: px(r.max.y).min(bottom) }
    }

    fn span(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let row = (y - self.top) as usize * self.width;
        &mut self.px[row + x0 as usize..row + x1.max(x0) as usize]
    }

    fn mesh(&mut self, mesh: &Mesh, t: &Texture, clip: Clip, scale: f32) {
        let at = |i: u32| {
            let v = mesh.vertices[i as usize];
            Vertex { pos: pos2(v.pos.x * scale, v.pos.y * scale), ..v }
        };
        let mut rest = &mesh.indices[..];
        while let [a, b, c, tail @ ..] = rest {
            // Letters, images and plain rectangles come as two triangles forming an upright box.
            if let [d, e, f, after @ ..] = tail && (c, b) == (d, e) {
                let (lt, rt, lb, rb) = (at(*a), at(*b), at(*c), at(*f));
                let upright = lt.pos.y == rt.pos.y && lb.pos.y == rb.pos.y && lt.pos.x == lb.pos.x && rt.pos.x == rb.pos.x;
                let plain = lt.color == rt.color && lt.color == lb.color && lt.color == rb.color;
                let straight = lt.uv.y == rt.uv.y && lt.uv.x == lb.uv.x && rb.uv == pos2(rt.uv.x, lb.uv.y);
                if upright && plain && straight && lt.pos.x <= rb.pos.x && lt.pos.y <= rb.pos.y {
                    self.rect(&lt, &rb, t, clip);
                    rest = after;
                    continue;
                }
            }
            self.triangle([at(*a), at(*b), at(*c)], t, clip);
            rest = tail;
        }
    }

    fn rect(&mut self, lt: &Vertex, rb: &Vertex, t: &Texture, clip: Clip) {
        let (x0, x1) = (first(lt.pos.x).max(clip.x0), first(rb.pos.x).min(clip.x1));
        let (y0, y1) = (first(lt.pos.y).max(clip.y0), first(rb.pos.y).min(clip.y1));
        if lt.uv == rb.uv {
            let c = tint(t.nearest(lt.uv), lt.color);
            return (y0..y1).for_each(|y| fill(self.span(y, x0, x1), c));
        }
        // Texels per pixel, and the texel at the centre of pixel 0.
        let size = pos2(t.w as f32, t.h as f32);
        let du = (rb.uv.x - lt.uv.x) * size.x / (rb.pos.x - lt.pos.x);
        let dv = (rb.uv.y - lt.uv.y) * size.y / (rb.pos.y - lt.pos.y);
        let u0 = lt.uv.x * size.x + (0.5 - lt.pos.x) * du;
        let v0 = lt.uv.y * size.y + (0.5 - lt.pos.y) * dv;
        let centred = |v: f32| (v.fract() - 0.5).abs() < 0.02;
        let one_to_one = (du - 1.0).abs() < 1e-3 && (dv - 1.0).abs() < 1e-3 && centred(u0 + x0 as f32) && centred(v0 + y0 as f32);
        for y in y0..y1 {
            let v = v0 + y as f32 * dv;
            if one_to_one && x0 < x1 {
                let from = (v as usize).min(t.h - 1) * t.w + (u0 + x0 as f32) as usize;
                let texels = &t.px[from..(from + (x1 - x0) as usize).min(t.px.len())];
                for (d, s) in self.span(y, x0, x1).iter_mut().zip(texels) {
                    if *s != Color32::TRANSPARENT {
                        *d = blend(*d, tint(*s, lt.color));
                    }
                }
            } else {
                for (i, d) in self.span(y, x0, x1).iter_mut().enumerate() {
                    *d = blend(*d, tint(t.linear(u0 + (x0 + i as i32) as f32 * du, v), lt.color));
                }
            }
        }
    }

    fn triangle(&mut self, v: [Vertex; 3], t: &Texture, clip: Clip) {
        let [a, b, c] = v.map(|v| v.pos);
        let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        let y0 = first(a.y.min(b.y).min(c.y)).max(clip.y0);
        let y1 = first(a.y.max(b.y).max(c.y)).min(clip.y1);
        let flat_uv = v[0].uv == v[1].uv && v[0].uv == v[2].uv;
        let flat = flat_uv && v[0].color == v[1].color && v[0].color == v[2].color;
        let texel = t.nearest(v[0].uv);
        // Everything that varies over the triangle: value at `a`, change per pixel right and down.
        let [ca, cb, cc] = v.map(|v| {
            let [r, g, b, a] = v.color.to_array().map(f32::from);
            [r, g, b, a, v.uv.x * t.w as f32, v.uv.y * t.h as f32]
        });
        let dx: [f32; 6] = std::array::from_fn(|i| ((cb[i] - ca[i]) * (c.y - a.y) - (cc[i] - ca[i]) * (b.y - a.y)) / area);
        let dy: [f32; 6] = std::array::from_fn(|i| ((cc[i] - ca[i]) * (b.x - a.x) - (cb[i] - ca[i]) * (c.x - a.x)) / area);
        for y in y0..y1 {
            let yc = y as f32 + 0.5;
            let (mut l, mut r) = (f32::INFINITY, f32::NEG_INFINITY);
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if let Some(x) = crossing(p, q, yc) {
                    (l, r) = (l.min(x), r.max(x));
                }
            }
            if l > r {
                continue;
            }
            let (x0, x1) = (first(l).max(clip.x0), first(r).min(clip.x1));
            if x0 >= x1 {
                continue;
            }
            if flat {
                fill(self.span(y, x0, x1), tint(texel, v[0].color));
                continue;
            }
            let (ox, oy) = (x0 as f32 + 0.5 - a.x, yc - a.y);
            let mut at: [f32; 6] = std::array::from_fn(|i| ca[i] + ox * dx[i] + oy * dy[i]);
            for d in self.span(y, x0, x1) {
                let [r, g, b, a] = [at[0], at[1], at[2], at[3]].map(|c| (c + 0.5) as u8); // `as` clamps
                let color = Color32::from_rgba_premultiplied(r, g, b, a);
                let texel = if flat_uv { texel } else { t.linear(at[4], at[5]) };
                *d = blend(*d, tint(texel, color));
                at.iter_mut().zip(dx).for_each(|(v, d)| *v += d);
            }
        }
    }
}

/// Where an edge passes the height `y`. Takes the ends in a fixed order, so both
/// triangles along an edge get exactly the same answer.
fn crossing(p: Pos2, q: Pos2, y: f32) -> Option<f32> {
    let (p, q) = if (p.y, p.x) <= (q.y, q.x) { (p, q) } else { (q, p) };
    (p.y <= y && y < q.y).then(|| p.x + (y - p.y) * (q.x - p.x) / (q.y - p.y))
}

impl Texture {
    fn nearest(&self, uv: Pos2) -> Color32 {
        self.texel((uv.x * self.w as f32) as i32, (uv.y * self.h as f32) as i32)
    }

    fn texel(&self, x: i32, y: i32) -> Color32 {
        self.px[y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize]
    }

    /// Smooth between the four nearest texels; `u` and `v` in texels.
    fn linear(&self, u: f32, v: f32) -> Color32 {
        let (u, v) = (u - 0.5, v - 0.5);
        let (x, y) = (u.floor(), v.floor());
        let mix = |a: Color32, b: Color32, t: f32| a.lerp_to_gamma(b, t);
        let (x, y, fx, fy) = (x as i32, y as i32, u - x, v - y);
        let upper = mix(self.texel(x, y), self.texel(x + 1, y), fx);
        let lower = mix(self.texel(x, y + 1), self.texel(x + 1, y + 1), fx);
        mix(upper, lower, fy)
    }
}

fn tint(texel: Color32, color: Color32) -> Color32 {
    if texel == Color32::WHITE { color } else { texel * color }
}

fn fill(span: &mut [u32], c: Color32) {
    if c.a() == 255 {
        span.fill(pack(c));
    } else if c != Color32::TRANSPARENT {
        span.iter_mut().for_each(|d| *d = blend(*d, c));
    }
}

pub fn pack(c: Color32) -> u32 {
    (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32
}

/// `over`: what is there, dimmed by the new colour's alpha, plus the new colour.
fn blend(dst: u32, c: Color32) -> u32 {
    let keep = 255 - c.a() as u32;
    // Two channels at a time; the rounding makes x * 255 / 255 exact.
    let dim = |v: u32| {
        let v = v * keep + 0x0080_0080;
        ((v + ((v >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff
    };
    let rb = dim(dst & 0x00ff_00ff) + ((c.r() as u32) << 16 | c.b() as u32);
    let g = dim((dst >> 8) & 0xff) + c.g() as u32;
    // Glowing colours (alpha below their own channels) can go over the top.
    let over = |v: u32| v.min(255);
    over(rb >> 16) << 16 | over(g) << 8 | over(rb & 0xffff)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::epaint::ColorImage;
    use egui::{TextureOptions, vec2};

    fn raster() -> Raster {
        let mut r = Raster::default();
        let img = ColorImage::new([4, 1], vec![Color32::WHITE, Color32::RED, Color32::from_rgba_premultiplied(0, 64, 0, 128), Color32::TRANSPARENT]);
        r.set_texture(TextureId::default(), &ImageDelta::full(img, TextureOptions::LINEAR));
        r
    }

    fn paint(w: usize, h: usize, mesh: Mesh) -> Vec<u32> {
        let mut out = vec![0; w * h];
        let clip_rect = Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32));
        raster().paint(&mut out, w, 1.0, &[ClippedPrimitive { clip_rect, primitive: Primitive::Mesh(mesh) }]);
        out
    }

    #[test]
    fn neighbours_neither_overlap_nor_leave_gaps() {
        // A see-through fan of uneven triangles: a pixel drawn twice or never would stand out.
        let c = Color32::from_rgba_premultiplied(50, 50, 50, 100);
        let mut m = Mesh::default();
        let rim = [(0.0, 0.0), (31.7, 0.0), (64.0, 0.0), (64.0, 40.3), (64.0, 64.0), (20.1, 64.0), (0.0, 64.0), (0.0, 13.3)];
        m.colored_vertex(pos2(23.4, 31.9), c);
        rim.iter().for_each(|&(x, y)| m.colored_vertex(pos2(x, y), c));
        (0..8).for_each(|i| m.add_triangle(0, 1 + i, 1 + (i + 1) % 8));
        assert!(paint(64, 64, m).iter().all(|&p| p == 0x32_3232));
    }

    #[test]
    fn bands_draw_what_one_thread_would() {
        let (w, h) = (1200, 1000); // enough for several threads
        let mut m = Mesh::default();
        for (x, y, c) in [(3.0, 5.0, Color32::RED), (1190.0, 420.5, Color32::GREEN), (77.7, 990.0, Color32::from_rgba_premultiplied(0, 0, 90, 90))] {
            m.colored_vertex(pos2(x, y), c);
        }
        m.add_triangle(0, 1, 2);
        let many = paint(w, h, m.clone());
        let mut one = vec![0; w * h];
        let clip = Clip { x0: 0, y0: 0, x1: w as i32, y1: h as i32 };
        let r = raster();
        Band { px: &mut one, width: w, top: 0 }.mesh(&m, &r.textures[&TextureId::default()], clip, 1.0);
        assert!(many == one && many.iter().any(|&p| p != 0));
    }

    #[test]
    fn textures_and_blending() {
        let mut m = Mesh::default();
        m.add_colored_rect(Rect::from_min_size(Pos2::ZERO, vec2(4.0, 1.0)), Color32::WHITE);
        m.add_rect_with_uv(Rect::from_min_size(Pos2::ZERO, vec2(4.0, 1.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        assert_eq!(paint(4, 1, m), [0xff_ffff, 0xff_0000, 0x7f_bf7f, 0xff_ffff]);
        assert_eq!(blend(0x10_2030, Color32::TRANSPARENT), 0x10_2030);
        assert_eq!(blend(0xff_ffff, Color32::from_rgba_premultiplied(200, 200, 200, 0)), 0xff_ffff);
    }
}
