// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Lightweight `#![no_std]` 2D pixel `Canvas`, `Rect`, `isqrt`, and alpha-blend
//! primitives backing `prism3d` and `vector_font` (`0 unsafe`).

use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(&self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(&self) -> i32 {
        self.y + self.h
    }

    pub const fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && py >= self.y && px < self.right() && py < self.bottom()
    }

    pub fn intersect(&self, o: &Rect) -> Option<Rect> {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        (r > x && b > y).then(|| Rect::new(x, y, r - x, b - y))
    }
}

/// Pure integer square root (used by `vector_font` analytic SDF evaluator).
pub fn isqrt(n: u32) -> u32 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

/// Alpha-blends two `0xRRGGBB` pixels (`t = 0` -> `a`, `t = 255` -> `b`).
#[inline]
pub fn mix(a: u32, b: u32, t: u32) -> u32 {
    let t = t.min(255);
    let inv = 255 - t;
    let r = (((a >> 16) & 0xFF) * inv + ((b >> 16) & 0xFF) * t) / 255;
    let g = (((a >> 8) & 0xFF) * inv + ((b >> 8) & 0xFF) * t) / 255;
    let bl = ((a & 0xFF) * inv + (b & 0xFF) * t) / 255;
    (r << 16) | (g << 8) | bl
}

/// Offscreen `0xRRGGBB` pixel canvas with clipping, alpha blending, and Bresenham lines.
#[derive(Clone, Debug)]
pub struct Canvas {
    pub w: i32,
    pub h: i32,
    pub ox: i32,
    pub oy: i32,
    pub px: Vec<u32>,
    clip: Rect,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self {
        let w = w.max(1);
        let h = h.max(1);
        Self {
            w,
            h,
            ox: 0,
            oy: 0,
            px: vec![0; (w * h) as usize],
            clip: Rect::new(0, 0, w, h),
        }
    }

    pub fn bounds(&self) -> Rect {
        Rect::new(self.ox, self.oy, self.w, self.h)
    }

    pub fn clip(&self) -> Rect {
        self.clip
    }

    pub fn set_clip(&mut self, r: Rect) {
        self.clip = r.intersect(&self.bounds()).unwrap_or_default();
    }

    #[inline]
    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        self.clip
            .contains(x, y)
            .then(|| ((y - self.oy) * self.w + (x - self.ox)) as usize)
    }

    #[inline]
    pub fn put(&mut self, x: i32, y: i32, c: u32) {
        if let Some(i) = self.idx(x, y) {
            self.px[i] = c;
        }
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, c: u32, a: u32) {
        if a == 0 {
            return;
        }
        if let Some(i) = self.idx(x, y) {
            self.px[i] = if a >= 255 { c } else { mix(self.px[i], c, a) };
        }
    }

    pub fn line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, c: u32, _thickness: i32) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.put(x0, y0, c);
            if x0 == x1 && y0 == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    pub fn non_zero_pixels(&self) -> usize {
        self.px.iter().filter(|&&p| p != 0).count()
    }
}
