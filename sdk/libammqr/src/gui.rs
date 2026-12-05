// SPDX-License-Identifier: GPL-3.0-only

//! Windows on the Prism desktop. A program draws into its own pixel buffer
//! (0xRRGGBB) and presents it; Prism shows it in the program's window.

use alloc::vec;
use alloc::vec::Vec;

use noto_sans_mono_bitmap::{FontWeight, RasterHeight, get_raster, get_raster_width};

use crate::sys;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Key(u8),
    Click { x: i32, y: i32, button: u32 },
}

/// A window with its own pixel buffer.
pub struct Window {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Window {
    /// Creates the program's window. Fails when there is no desktop.
    pub fn new(title: &str, width: usize, height: usize) -> Result<Window, i64> {
        let r = sys::syscall4(
            sys::WINDOW_CREATE,
            width as u64,
            height as u64,
            title.as_ptr() as u64,
            title.len() as u64,
        );
        if r < 0 {
            return Err(r);
        }
        Ok(Window {
            width,
            height,
            pixels: vec![0; width * height],
        })
    }

    /// Shows the current pixels.
    pub fn present(&self) {
        sys::syscall2(
            sys::WINDOW_PRESENT,
            self.pixels.as_ptr() as u64,
            self.pixels.len() as u64,
        );
    }

    pub fn clear(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    pub fn put(&mut self, x: i32, y: i32, color: u32) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.pixels[y as usize * self.width + x as usize] = color;
        }
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        for yy in y.max(0)..(y + h).min(self.height as i32) {
            for xx in x.max(0)..(x + w).min(self.width as i32) {
                self.pixels[yy as usize * self.width + xx as usize] = color;
            }
        }
    }

    pub fn outline_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        self.fill_rect(x, y, w, 1, color);
        self.fill_rect(x, y + h - 1, w, 1, color);
        self.fill_rect(x, y, 1, h, color);
        self.fill_rect(x + w - 1, y, 1, h, color);
    }

    pub fn line(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, color: u32) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        loop {
            self.put(x0, y0, color);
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

    pub fn button(&mut self, x: i32, y: i32, w: i32, h: i32, label: &str, active: bool) {
        let bg = if active { 0x141413 } else { 0xffffff };
        let bd = if active { 0x141413 } else { 0xd8d8d2 };
        let fg = if active { 0xffffff } else { 0x141413 };
        self.fill_rect(x, y, w, h, bg);
        self.outline_rect(x, y, w, h, bd);
        let tw = label.len() as i32 * 8;
        self.text(x + (w - tw) / 2, y + (h - 16) / 2, label, fg);
    }

    /// Alpha-blends `color` over the existing pixel at `(x, y)` with `alpha` in `0..=255`.
    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, color: u32, alpha: u32) {
        if alpha == 0 || x < 0 || y < 0 || (x as usize) >= self.width || (y as usize) >= self.height
        {
            return;
        }
        let idx = y as usize * self.width + x as usize;
        if alpha >= 255 {
            self.pixels[idx] = color;
            return;
        }
        let bg = self.pixels[idx];
        let inv = 255 - alpha;
        let r = ((((bg >> 16) & 0xff) * inv + ((color >> 16) & 0xff) * alpha) / 255) << 16;
        let g = ((((bg >> 8) & 0xff) * inv + ((color >> 8) & 0xff) * alpha) / 255) << 8;
        let b = ((bg & 0xff) * inv + (color & 0xff) * alpha) / 255;
        self.pixels[idx] = r | g | b;
    }

    /// A filled circle.
    pub fn circle(&mut self, cx: i32, cy: i32, r: i32, color: u32) {
        for dy in -r..=r {
            for dx in -r..=r {
                if dx * dx + dy * dy <= r * r {
                    self.put(cx + dx, cy + dy, color);
                }
            }
        }
    }

    /// Draws anti-aliased text (16 px font) with its top-left corner at (x, y).
    pub fn text(&mut self, x: i32, y: i32, text: &str, color: u32) {
        let w = get_raster_width(FontWeight::Regular, RasterHeight::Size16) as i32;
        for (i, ch) in text.chars().enumerate() {
            let Some(r) = get_raster(ch, FontWeight::Regular, RasterHeight::Size16) else {
                continue;
            };
            for (dy, row) in r.rows().enumerate() {
                for (dx, &a) in row.iter().enumerate() {
                    if a > 0 {
                        self.blend(x + i as i32 * w + dx as i32, y + dy as i32, color, a as u32);
                    }
                }
            }
        }
    }
}

/// The next input event for the program's window, if any.
pub fn poll_event() -> Option<Event> {
    let mut raw = [0u32; 4];
    if sys::syscall1(sys::POLL_EVENT, raw.as_mut_ptr() as u64) != 1 {
        return None;
    }
    match raw[0] {
        1 => Some(Event::Key(raw[3] as u8)),
        2 => Some(Event::Click {
            x: raw[1] as i32,
            y: raw[2] as i32,
            button: raw[3],
        }),
        _ => None,
    }
}
