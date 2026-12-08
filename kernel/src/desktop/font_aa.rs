// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Anti-Aliased TrueType Vector Font Engine for Bare-Metal UEFI GOP (`0 unsafe`, `#![no_std]`).
//!
//! Embeds open-licensed full Unicode + Turkish **`Plus Jakarta Sans`** (Regular & SemiBold)
//! and **`JetBrains Mono`** directly into the safe kernel, rasterizing smooth 8-bit anti-aliased
//! glyphs via `ab_glyph` with exact `ascent` baselines, kerning, and γ=2.0 linear-light blending.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont};

static SANS_REG: &[u8] = include_bytes!("../../../libs/ammqr-wasm/assets/fonts/PlusJakartaSans-Regular.ttf");
static SANS_SEMI: &[u8] = include_bytes!("../../../libs/ammqr-wasm/assets/fonts/PlusJakartaSans-SemiBold.ttf");
static MONO_REG: &[u8] = include_bytes!("../../../libs/ammqr-wasm/assets/fonts/JetBrainsMono-Regular.ttf");

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AaFontKind {
    SansRegular,
    SansSemiBold,
    MonoRegular,
}

struct CachedGlyph {
    gid: GlyphId,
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

impl Default for KernelTextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl KernelTextEngine {
    pub fn new() -> Self {
        Self {
            sans_reg: FontRef::try_from_slice(SANS_REG).expect("Plus Jakarta Sans Regular TTF"),
            sans_semi: FontRef::try_from_slice(SANS_SEMI).expect("Plus Jakarta Sans SemiBold TTF"),
            mono_reg: FontRef::try_from_slice(MONO_REG).expect("JetBrains Mono Regular TTF"),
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
            let scale = PxScale::from(size_px as f32);
            let font = self.font(kind);
            let scaled = font.as_scaled(scale);
            let gid = scaled.glyph_id(ch);
            let advance = scaled.h_advance(gid);
            let q = gid.with_scale(scale);
            let cached = if let Some(og) = font.outline_glyph(q) {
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
                    gid,
                    w,
                    h,
                    x_off: bb.min.x as i32,
                    y_off: bb.min.y as i32,
                    advance,
                    mask,
                }
            } else {
                CachedGlyph {
                    gid,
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
        let scale = PxScale::from(size_px as f32);
        let mut adv = 0.0f32;
        let mut prev: Option<GlyphId> = None;
        for ch in text.chars() {
            let (gid, g_adv) = {
                let g = self.glyph(kind, size_px, ch);
                (g.gid, g.advance)
            };
            if let Some(p) = prev {
                adv += self.font(kind).as_scaled(scale).kern(p, gid);
            }
            adv += g_adv;
            prev = Some(gid);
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
        let scale = PxScale::from(size_px as f32);
        let ascent = self.font(kind).as_scaled(scale).ascent();
        let baseline = y + (ascent * 0.94 + 0.5) as i32;
        let mut cursor_x = x as f32;
        let mut prev: Option<GlyphId> = None;
        for ch in text.chars() {
            let gid = self.glyph(kind, size_px, ch).gid;
            if let Some(p) = prev {
                cursor_x += self.font(kind).as_scaled(scale).kern(p, gid);
            }
            let g = self.glyph(kind, size_px, ch);
            let gx = (cursor_x + 0.5) as i32 + g.x_off;
            let gy = baseline + g.y_off;
            if g.w > 0 && g.h > 0 {
                ammqr_hal::fb_blend_alpha_mask(gx, gy, g.w, g.h, rgb, alpha, &g.mask);
            }
            cursor_x += g.advance;
            prev = Some(gid);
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
