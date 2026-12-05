// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Anti-Aliased TrueType Vector Font Engine for Bare-Metal UEFI GOP (`0 unsafe`, `#![no_std]`).
//!
//! Embeds open-licensed `Inter Regular`, `Inter SemiBold`, and `IBM Plex Mono Regular`
//! directly into the safe kernel and rasterizes smooth 8-bit anti-aliased glyphs via
//! `ab_glyph` (`#![no_std]` + `alloc` + `libm`) onto the 1920×1080 UEFI GOP framebuffer.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};

static INTER_REG: &[u8] = include_bytes!("../../../libs/ammqr-wasm/assets/fonts/Inter-Regular.ttf");
static INTER_SEMI: &[u8] = include_bytes!("../../../libs/ammqr-wasm/assets/fonts/Inter-SemiBold.ttf");
static MONO_REG: &[u8] = include_bytes!("../../../libs/ammqr-wasm/assets/fonts/IBMPlexMono-Regular.ttf");

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AaFontKind {
    SansRegular,
    SansSemiBold,
    MonoRegular,
}

struct CachedGlyph {
    w: usize,
    h: usize,
    x_off: i32,
    y_off: i32,
    advance: f32,
    mask: Vec<u8>,
}

pub struct KernelTextEngine {
    sans_reg: FontRef<'static>,
    sans_semi: FontRef<'static>,
    mono_reg: FontRef<'static>,
    cache: BTreeMap<(AaFontKind, u16, char), CachedGlyph>,
}

impl KernelTextEngine {
    pub fn new() -> Self {
        Self {
            sans_reg: FontRef::try_from_slice(INTER_REG).expect("Inter Regular TTF"),
            sans_semi: FontRef::try_from_slice(INTER_SEMI).expect("Inter SemiBold TTF"),
            mono_reg: FontRef::try_from_slice(MONO_REG).expect("IBM Plex Mono TTF"),
            cache: BTreeMap::new(),
        }
    }

    fn font(&self, kind: AaFontKind) -> &FontRef<'static> {
        match kind {
            AaFontKind::SansRegular => &self.sans_reg,
            AaFontKind::SansSemiBold => &self.sans_semi,
            AaFontKind::MonoRegular => &self.mono_reg,
        }
    }

    fn glyph(&mut self, kind: AaFontKind, size_px: u16, ch: char) -> &CachedGlyph {
        let key = (kind, size_px, ch);
        if !self.cache.contains_key(&key) {
            let scaled = self.font(kind).as_scaled(PxScale::from((size_px as f32) * 1.18));
            let gid = scaled.glyph_id(ch);
            let advance = scaled.h_advance(gid);
            let q = gid.with_scale(PxScale::from((size_px as f32) * 1.18));
            let cached = if let Some(og) = self.font(kind).outline_glyph(q) {
                let bb = og.px_bounds();
                let w = ((bb.max.x - bb.min.x) as i32).max(0) as usize;
                let h = ((bb.max.y - bb.min.y) as i32).max(0) as usize;
                let mut mask = vec![0u8; w * h];
                if w > 0 && h > 0 {
                    og.draw(|gx, gy, cov| {
                        let idx = (gy as usize) * w + (gx as usize);
                        if idx < mask.len() {
                            let c = (cov * 255.0 + 0.5) as i32;
                            mask[idx] = c.clamp(0, 255) as u8;
                        }
                    });
                }
                CachedGlyph {
                    w,
                    h,
                    x_off: bb.min.x as i32,
                    y_off: bb.min.y as i32,
                    advance,
                    mask,
                }
            } else {
                CachedGlyph {
                    w: 0,
                    h: 0,
                    x_off: 0,
                    y_off: 0,
                    advance,
                    mask: Vec::new(),
                }
            };
            self.cache.insert(key, cached);
        }
        self.cache.get(&key).expect("glyph cached")
    }

    pub fn measure(&mut self, kind: AaFontKind, size_px: u16, text: &str) -> i32 {
        let mut adv = 0.0f32;
        for ch in text.chars() {
            let g = self.glyph(kind, size_px, ch);
            adv += g.advance;
        }
        (adv + 0.5) as i32
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        kind: AaFontKind,
        size_px: u16,
        x: i32,
        y: i32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        let baseline = y + ((size_px as i32) * 86) / 100;
        let mut cursor_x = x as f32;
        for ch in text.chars() {
            let g = self.glyph(kind, size_px, ch);
            let gx = (cursor_x + 0.5) as i32 + g.x_off;
            let gy = baseline + g.y_off;
            if g.w > 0 && g.h > 0 {
                ammqr_hal::fb_blend_alpha_mask(gx, gy, g.w, g.h, rgb, alpha, &g.mask);
            }
            cursor_x += g.advance;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_centered(
        &mut self,
        kind: AaFontKind,
        size_px: u16,
        cx: i32,
        y: i32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        let w = self.measure(kind, size_px, text);
        self.draw(kind, size_px, cx - w / 2, y, text, rgb, alpha);
    }
}
