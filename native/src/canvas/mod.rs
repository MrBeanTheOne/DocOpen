//! The picture being painted: its pixels, and undo. No UI in here.
//!
//! Everything drawn first saves the 64 × 64 tiles it touches. Those tiles are the undo
//! step, and also what a drag in progress goes back to before it draws itself again.
mod draw;
mod ops;

pub use draw::Ink;
pub use ops::Turn;

use std::collections::HashMap;
use std::sync::Arc;

/// Red, green, blue, alpha; not premultiplied, so untouched pixels never change.
pub type Px = [u8; 4];
pub const WHITE: Px = [255; 4];
pub const CLEAR: Px = [0; 4];

const TILE: usize = 64;
/// Undo gives up its oldest steps beyond this many bytes.
const UNDO_BYTES: usize = 256 << 20;

#[derive(Clone, PartialEq, Debug)]
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    /// Shared with the frame being drawn, so showing the picture needs no copy.
    pub px: Arc<Vec<Px>>,
}

impl Pixels {
    pub fn new(w: usize, h: usize, px: Vec<Px>) -> Self {
        assert_eq!(px.len(), w * h);
        Pixels { w, h, px: Arc::new(px) }
    }

    pub fn filled(w: usize, h: usize, c: Px) -> Self {
        Pixels::new(w, h, vec![c; w * h])
    }

    pub fn bounds(&self) -> Area {
        Area { x: 0, y: 0, w: self.w as i32, h: self.h as i32 }
    }

    /// The part inside the picture.
    pub fn copy(&self, a: Area) -> Pixels {
        let a = a.meet(self.bounds());
        let rows = (a.y..a.y + a.h).flat_map(|y| self.row(y, a.x, a.w).iter().copied());
        Pixels::new(a.w as usize, a.h as usize, rows.collect())
    }

    fn row(&self, y: i32, x: i32, w: i32) -> &[Px] {
        let at = y as usize * self.w + x as usize;
        &self.px[at..at + w as usize]
    }

    /// Cut or extended at the right and bottom.
    fn resized(&self, w: usize, h: usize, new: Px) -> Pixels {
        let mut out = vec![new; w * h];
        let n = w.min(self.w);
        for (to, from) in out.chunks_exact_mut(w).zip(self.px.chunks_exact(self.w)) {
            to[..n].copy_from_slice(&from[..n]);
        }
        Pixels::new(w, h, out)
    }
}

/// A rectangle of pixels; may lie outside the picture.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    pub fn meet(self, o: Area) -> Area {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let (r, b) = ((self.x + self.w).min(o.x + o.w), (self.y + self.h).min(o.y + o.h));
        Area { x, y, w: (r - x).max(0), h: (b - y).max(0) }
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x as f32 && y >= self.y as f32 && x < (self.x + self.w) as f32 && y < (self.y + self.h) as f32
    }
}

/// A tile the current step has touched.
struct Open {
    before: Vec<Px>,
    /// How much of the ink each pixel has so far. Going over the same place twice in
    /// one stroke takes the larger value, so soft edges stay soft.
    cover: Vec<u8>,
}

enum Step {
    Tiles(Vec<(usize, Vec<Px>)>),
    /// Costs nothing to remember: it is undone by turning back.
    Turn(Turn),
    Whole(Pixels),
}

impl Step {
    fn bytes(&self) -> usize {
        match self {
            Step::Tiles(t) => t.iter().map(|(_, px)| px.len() * 4).sum(),
            Step::Turn(_) => 0,
            Step::Whole(p) => p.px.len() * 4,
        }
    }
}

pub struct Canvas {
    pic: Pixels,
    open: HashMap<usize, Open>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Undo depth at the last save; None when that state can't be reached any more.
    saved: Option<usize>,
    /// Goes up with every finished change.
    pub rev: u64,
}

impl Canvas {
    pub fn new(pic: Pixels) -> Self {
        Canvas { pic, open: HashMap::new(), undo: vec![], redo: vec![], saved: Some(0), rev: 0 }
    }

    pub fn pixels(&self) -> &Pixels {
        &self.pic
    }

    pub fn is_dirty(&self) -> bool {
        self.saved != Some(self.undo.len()) || !self.open.is_empty()
    }

    pub fn mark_saved(&mut self) {
        self.saved = Some(self.undo.len());
    }

    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    // --- tiles ---

    fn tile_area(&self, index: usize) -> Area {
        let across = self.pic.w.div_ceil(TILE);
        let (x, y) = (index % across * TILE, index / across * TILE);
        Area { x: x as i32, y: y as i32, w: TILE as i32, h: TILE as i32 }.meet(self.pic.bounds())
    }

    fn tiles_in(&self, a: Area) -> Vec<usize> {
        let a = a.meet(self.pic.bounds());
        if a.is_empty() {
            return vec![];
        }
        let across = self.pic.w.div_ceil(TILE);
        let t = |v: i32| v as usize / TILE;
        (t(a.y)..=t(a.y + a.h - 1)).flat_map(|ty| (t(a.x)..=t(a.x + a.w - 1)).map(move |tx| ty * across + tx)).collect()
    }

    /// Exchanges a tile's pixels with `other`.
    fn swap_tile(pic: &mut Pixels, a: Area, other: &mut [Px]) {
        let px = Arc::make_mut(&mut pic.px);
        for (row, saved) in other.chunks_exact_mut(a.w as usize).enumerate() {
            let at = (a.y as usize + row) * pic.w + a.x as usize;
            px[at..at + a.w as usize].swap_with_slice(saved);
        }
    }

    // --- steps ---

    /// Puts back what the unfinished step has changed.
    pub fn rollback(&mut self) {
        for (index, mut t) in std::mem::take(&mut self.open) {
            let a = self.tile_area(index);
            Self::swap_tile(&mut self.pic, a, &mut t.before);
        }
    }

    /// Everything drawn since the last commit becomes one undo step.
    pub fn commit(&mut self) {
        if !self.open.is_empty() {
            let tiles = std::mem::take(&mut self.open).into_iter().map(|(i, t)| (i, t.before)).collect();
            self.push(Step::Tiles(tiles));
        }
    }

    fn push(&mut self, step: Step) {
        self.rev += 1;
        self.redo.clear();
        if self.saved.is_some_and(|s| s > self.undo.len()) {
            self.saved = None; // the saved state was in the redo list we just dropped
        }
        self.undo.push(step);
        let mut bytes: usize = self.undo.iter().map(Step::bytes).sum();
        while bytes > UNDO_BYTES && self.undo.len() > 1 {
            bytes -= self.undo.remove(0).bytes();
            self.saved = self.saved.and_then(|s| s.checked_sub(1));
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        self.rollback();
        if let Some(step) = self.undo.pop() {
            let back = self.apply(step);
            self.redo.push(back);
        }
    }

    pub fn redo(&mut self) {
        self.rollback();
        if let Some(step) = self.redo.pop() {
            let back = self.apply(step);
            self.undo.push(back);
        }
    }

    /// Carries out a step and returns the one that takes it back.
    fn apply(&mut self, step: Step) -> Step {
        self.rev += 1;
        match step {
            Step::Tiles(mut tiles) => {
                for (index, px) in &mut tiles {
                    let a = self.tile_area(*index);
                    Self::swap_tile(&mut self.pic, a, px);
                }
                Step::Tiles(tiles)
            }
            Step::Turn(t) => {
                self.pic = ops::turned(&self.pic, t);
                Step::Turn(t.back())
            }
            Step::Whole(p) => Step::Whole(std::mem::replace(&mut self.pic, p)),
        }
    }

    pub fn turn(&mut self, t: Turn) {
        self.commit();
        let back = self.apply(Step::Turn(t));
        self.push(back);
    }

    /// Cuts or extends at the right and bottom.
    pub fn resize(&mut self, w: usize, h: usize, new: Px) {
        self.commit();
        if (w, h) != (self.pic.w, self.pic.h) {
            let pic = self.pic.resized(w, h, new);
            self.replace(pic);
        }
    }

    pub fn crop(&mut self, a: Area) {
        self.commit();
        let a = a.meet(self.pic.bounds());
        if !a.is_empty() && a != self.pic.bounds() {
            self.replace(self.pic.copy(a));
        }
    }

    /// Puts white behind clear parts.
    pub fn flatten(&mut self) {
        self.commit();
        if self.pic.px.iter().any(|p| p[3] != 255) {
            let mut c = Canvas::new(Pixels::filled(self.pic.w, self.pic.h, WHITE));
            c.stamp((0, 0), &self.pic);
            self.replace(c.pic);
        }
    }

    fn replace(&mut self, pic: Pixels) {
        let old = std::mem::replace(&mut self.pic, pic);
        self.push(Step::Whole(old));
    }
}

#[cfg(test)]
mod tests;
