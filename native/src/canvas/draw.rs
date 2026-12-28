//! Putting ink on the canvas. Every shape is a question: how much of this pixel does it
//! cover? One function does the rest.
use super::{Area, Canvas, Open, Pixels, Px, TILE};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub enum Ink {
    Color(Px),
    /// Makes pixels see-through.
    Erase,
}

type Point = (f32, f32);

impl Canvas {
    /// Applies ink where `cover` (0 to 1, asked at pixel centres) says so. Below 0 it may
    /// tell how far away the shape is, in pixels; tiles too far off are then skipped.
    pub fn draw(&mut self, area: Area, ink: Ink, cover: impl Fn(f32, f32) -> f32) {
        let area = area.meet(self.pic.bounds());
        let tiles: Vec<_> = self.tiles_in(area).into_iter().map(|i| (i, self.tile_area(i))).collect();
        let w = self.pic.w;
        let px = Arc::make_mut(&mut self.pic.px);
        for (index, t) in tiles {
            if cover(t.x as f32 + t.w as f32 / 2.0, t.y as f32 + t.h as f32 / 2.0) < -(TILE as f32) {
                continue; // even the corners are out of reach
            }
            let part = t.meet(area);
            let mut tile = self.open.remove(&index);
            for y in part.y..part.y + part.h {
                for x in part.x..part.x + part.w {
                    let c = (cover(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    if c == 0 {
                        continue;
                    }
                    let tile = tile.get_or_insert_with(|| open(px, w, t));
                    let i = ((y - t.y) * t.w + x - t.x) as usize;
                    if c > tile.cover[i] {
                        tile.cover[i] = c;
                        px[y as usize * w + x as usize] = mix(tile.before[i], ink, c);
                    }
                }
            }
            if let Some(tile) = tile {
                self.open.insert(index, tile);
            }
        }
    }

    pub fn fill(&mut self, area: Area, ink: Ink) {
        self.draw(area, ink, |_, _| 1.0);
    }

    /// Lays a picture over what is there now.
    pub fn stamp(&mut self, at: (i32, i32), top: &Pixels) {
        let area = Area { x: at.0, y: at.1, w: top.w as i32, h: top.h as i32 }.meet(self.pic.bounds());
        for index in self.tiles_in(area) {
            let t = self.tile_area(index);
            self.open.entry(index).or_insert_with(|| open(&self.pic.px, self.pic.w, t));
        }
        let px = Arc::make_mut(&mut self.pic.px);
        for y in area.y..area.y + area.h {
            let to = y as usize * self.pic.w + area.x as usize;
            let from = top.row(y - at.1, area.x - at.0, area.w);
            for (d, s) in px[to..to + area.w as usize].iter_mut().zip(from) {
                *d = mix(*d, Ink::Color([s[0], s[1], s[2], 255]), s[3]);
            }
        }
    }

    /// A round-ended line, `size` wide. A dot when both ends are the same.
    pub fn line(&mut self, a: Point, b: Point, size: f32, ink: Ink) {
        let r = size / 2.0;
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len2 = dx * dx + dy * dy;
        self.draw(around(a, b, r), ink, |x, y| {
            let (px, py) = (x - a.0, y - a.1);
            let t = if len2 > 0.0 { ((px * dx + py * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            r + 0.5 - length(px - t * dx, py - t * dy)
        });
    }

    /// A line with a solid head, its tip at `b`.
    pub fn arrow(&mut self, a: Point, b: Point, size: f32, ink: Ink) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = length(dx, dy);
        if len < 1.0 {
            return self.line(a, b, size, ink);
        }
        let (ux, uy) = (dx / len, dy / len);
        let head = (size * 4.0 + 10.0).min(len);
        let neck = (b.0 - ux * head, b.1 - uy * head);
        self.line(a, neck, size, ink);
        let half = head * 0.42;
        let corners = [b, (neck.0 - uy * half, neck.1 + ux * half), (neck.0 + uy * half, neck.1 - ux * half)];
        self.draw(around(a, b, half), ink, |x, y| {
            // How far inside the nearest side; negative is outside.
            let side = |i: usize| {
                let (p, q) = (corners[i], corners[(i + 1) % 3]);
                let (sx, sy) = (q.0 - p.0, q.1 - p.1);
                (sx * (y - p.1) - sy * (x - p.0)) / length(sx, sy).max(1e-6)
            };
            side(0).min(side(1)).min(side(2)) + 0.5
        });
    }

    pub fn rect(&mut self, a: Point, b: Point, size: f32, ink: Ink, filled: bool) {
        let (l, r, t, m) = (a.0.min(b.0), a.0.max(b.0), a.1.min(b.1), a.1.max(b.1));
        if filled {
            // The share of the pixel inside, side by side: exact for upright edges.
            let inside = |v: f32, from: f32, to: f32| (v + 0.5).min(to) - (v - 0.5).max(from);
            return self.draw(around(a, b, 0.0), ink, |x, y| inside(x, l, r).max(0.0) * inside(y, t, m).max(0.0));
        }
        for (p, q) in [((l, t), (r, t)), ((r, t), (r, m)), ((r, m), (l, m)), ((l, m), (l, t))] {
            self.line(p, q, size, ink);
        }
    }

    /// The ellipse that fits the box from `a` to `b`.
    pub fn ellipse(&mut self, a: Point, b: Point, size: f32, ink: Ink, filled: bool) {
        let (cx, cy) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let (rx, ry) = ((b.0 - a.0).abs() / 2.0, (b.1 - a.1).abs() / 2.0);
        if filled {
            let (rx, ry) = (rx.max(0.5), ry.max(0.5));
            return self.draw(around(a, b, 1.0), ink, |x, y| {
                // Distance to the edge, near enough close to it: value over steepness.
                let (u, v) = ((x - cx) / rx, (y - cy) / ry);
                let d = length(u, v);
                let steep = length(u / rx, v / ry) / d.max(1e-6);
                (0.5 - (d - 1.0) / steep.max(1e-6)).max(0.0)
            });
        }
        // Short straight pieces, close enough together not to show.
        let n = ((rx + ry).sqrt() * 6.0).clamp(12.0, 720.0) as usize;
        let at = |i: usize| {
            let (s, c) = (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
            (cx + rx * c, cy + ry * s)
        };
        (0..n).for_each(|i| self.line(at(i), at((i + 1) % n), size, ink));
    }

    /// Colours the connected area whose pixels are within `tolerance` of the one at (x, y).
    pub fn flood(&mut self, x: i32, y: i32, ink: Ink, tolerance: u8) {
        let b = self.pic.bounds();
        if !b.contains(x as f32, y as f32) {
            return;
        }
        let (w, h) = (self.pic.w, self.pic.h);
        let target = self.pic.px[y as usize * w + x as usize];
        let same = |i: usize| self.pic.px[i].iter().zip(target).all(|(a, b)| a.abs_diff(b) <= tolerance);
        let mut hit = vec![false; w * h];
        let mut todo = vec![(x as usize, y as usize)];
        let (mut l, mut r, mut t, mut m) = (x, x, y, y);
        while let Some((x, y)) = todo.pop() {
            let row = y * w;
            if hit[row + x] || !same(row + x) {
                continue;
            }
            // Take the whole run at once, then look for new runs above and below it.
            let mut from = x;
            while from > 0 && !hit[row + from - 1] && same(row + from - 1) {
                from -= 1;
            }
            let mut to = x;
            while to + 1 < w && !hit[row + to + 1] && same(row + to + 1) {
                to += 1;
            }
            hit[row + from..=row + to].fill(true);
            (l, r, t, m) = (l.min(from as i32), r.max(to as i32), t.min(y as i32), m.max(y as i32));
            for near in [y.checked_sub(1), (y + 1 < h).then_some(y + 1)].into_iter().flatten() {
                let mut inside = false;
                for x in from..=to {
                    let open = !hit[near * w + x] && same(near * w + x);
                    if open && !inside {
                        todo.push((x, near));
                    }
                    inside = open;
                }
            }
        }
        let area = Area { x: l, y: t, w: r - l + 1, h: m - t + 1 };
        self.draw(area, ink, |x, y| hit[y as usize * w + x as usize] as u8 as f32);
    }
}

fn open(px: &[Px], w: usize, a: Area) -> Open {
    let rows = px.chunks_exact(w).skip(a.y as usize).take(a.h as usize);
    let before: Vec<Px> = rows.flat_map(|row| &row[a.x as usize..(a.x + a.w) as usize]).copied().collect();
    Open { cover: vec![0; before.len()], before }
}

/// Much faster than `hypot`, which guards against sizes no picture has.
fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// Pixels within `r` of the box from `a` to `b`.
fn around(a: Point, b: Point, r: f32) -> Area {
    let (x, y) = ((a.0.min(b.0) - r - 1.0).floor() as i32, (a.1.min(b.1) - r - 1.0).floor() as i32);
    let (right, bottom) = ((a.0.max(b.0) + r + 1.0).ceil() as i32, (a.1.max(b.1) + r + 1.0).ceil() as i32);
    Area { x, y, w: right - x, h: bottom - y }
}

/// Ink over a pixel, `cover` of 255 strong.
fn mix(under: Px, ink: Ink, cover: u8) -> Px {
    let c = cover as u32;
    match ink {
        Ink::Erase => [under[0], under[1], under[2], (under[3] as u32 * (255 - c)).div_ceil(255) as u8],
        Ink::Color(top) if c == 255 => top,
        Ink::Color(_) if c == 0 => under,
        Ink::Color(top) => {
            let (over, below) = (c * 255, under[3] as u32 * (255 - c));
            let all = over + below; // new alpha, times 255
            let blend = |t: u8, u: u8| ((t as u32 * over + u as u32 * below + all / 2) / all) as u8;
            [blend(top[0], under[0]), blend(top[1], under[1]), blend(top[2], under[2]), ((all + 127) / 255) as u8]
        }
    }
}
