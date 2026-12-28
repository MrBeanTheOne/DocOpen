//! Turning and mirroring a whole picture.
use super::Pixels;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Turn {
    Right,
    Left,
    FlipAcross,
    FlipDown,
}

impl Turn {
    pub fn back(self) -> Turn {
        match self {
            Turn::Right => Turn::Left,
            Turn::Left => Turn::Right,
            flip => flip,
        }
    }
}

pub fn turned(p: &Pixels, turn: Turn) -> Pixels {
    let (w, h) = match turn {
        Turn::Right | Turn::Left => (p.h, p.w),
        _ => (p.w, p.h),
    };
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        out.extend((0..w).map(|x| {
            let (sx, sy) = match turn {
                Turn::Right => (y, p.h - 1 - x),
                Turn::Left => (p.w - 1 - y, x),
                Turn::FlipAcross => (p.w - 1 - x, y),
                Turn::FlipDown => (x, p.h - 1 - y),
            };
            p.px[sy * p.w + sx]
        }));
    }
    Pixels::new(w, h, out)
}
