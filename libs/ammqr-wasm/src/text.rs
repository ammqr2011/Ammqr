// SPDX-License-Identifier: GPL-3.0-only

//! Flagship Hinted & Subpixel TrueType Vector Font Engine (`swash`) for Ammqr OS:
//! - Full Unicode + Turkish (`ğĞşŞıİçÇöÖüÜ₺`) geometric UI sans (**Plus Jakarta Sans**
//!   Regular/Medium/SemiBold), full Latin-Extended **Inter v4.0** (Regular/Medium/SemiBold —
//!   zero missing Turkish glyphs!), and **JetBrains Mono** (Regular/Medium).
//! - Native TrueType bytecode hinting (`fpgm`/`prep`/`cvt`/`gasp`) via `swash::scale::Scaler`.
//! - **HiDPI Physical-Pixel Rasterization** (`eff_px * dpr`) + **4-Phase Horizontal Subpixel
//!   Positioning (`0.00 / 0.25 / 0.50 / 0.75`)** + **LCD RGB Subpixel AA** at `1×` DPI!
//! - Real OpenType **`GPOS` PairPos (Format 1 & Format 2)** kerning engine.
//! - Asymmetric CoreText/DirectWrite gamma + stem-darkening calibration (`γ = 1.45` zero-bloom
//!   light-on-dark; `γ = 1.9` + `+14%` stem-darkening dark-on-light).
//! - O(1) flat ASCII glyph cache (`[Option<CachedGlyph>; 128]`) with bounded eviction.

use std::collections::HashMap;

use swash::scale::{Render, ScaleContext, Source, StrikeWith};
use swash::zeno::{Format, Vector};
use swash::FontRef;

use crate::gfx::{div255, dpr, phys_h, phys_w, view_h, view_w};

static JAKARTA_REG: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-Regular.ttf");
static JAKARTA_MED: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-Medium.ttf");
static JAKARTA_SEMI: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-SemiBold.ttf");
static INTER_REG: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
static INTER_MED: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
static INTER_SEMI: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
static JBMONO_REG: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
static JBMONO_MED: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FontFamily {
    PlusJakartaSans = 0,
    Inter = 1,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FontKind {
    SansRegular,
    SansMedium,
    SansSemiBold,
    WebSansRegular,
    WebSansBold,
    MonoRegular,
    MonoMedium,
}

#[derive(Clone)]
struct CachedGlyph {
    width: usize,
    height: usize,
    left: i32,
    top: i32,
    advance_logical: f32,
    is_subpixel: bool,
    bitmap: Vec<u8>,
    healed_reason: Option<&'static str>,
}

struct AsciiBucket {
    glyphs: Box<[Option<CachedGlyph>; 128]>,
}

impl AsciiBucket {
    fn new() -> Self {
        Self {
            glyphs: Box::new(std::array::from_fn(|_| None)),
        }
    }
}

// =============================================================================
// REAL OPENTYPE `GPOS` PAIRPOS KERNING TABLE (FORMAT 1 + FORMAT 2)
// =============================================================================

struct GposKernTable {
    bytes: &'static [u8],
    gpos_off: usize,
    subtables: Vec<(usize, u16)>,
    upem: f32,
}

impl GposKernTable {
    fn parse(bytes: &'static [u8], upem: f32) -> Self {
        let mut table = Self {
            bytes,
            gpos_off: 0,
            subtables: Vec::new(),
            upem: upem.max(1.0),
        };
        if bytes.len() < 12 {
            return table;
        }
        let num_tables = u16::from_be_bytes([bytes[4], bytes[5]]) as usize;
        let mut gpos_off = 0usize;
        let mut gpos_len = 0usize;
        for i in 0..num_tables {
            let rec = 12 + i * 16;
            if rec + 16 > bytes.len() {
                break;
            }
            if &bytes[rec..rec + 4] == b"GPOS" {
                gpos_off = u32::from_be_bytes([bytes[rec + 8], bytes[rec + 9], bytes[rec + 10], bytes[rec + 11]]) as usize;
                gpos_len = u32::from_be_bytes([bytes[rec + 12], bytes[rec + 13], bytes[rec + 14], bytes[rec + 15]]) as usize;
                break;
            }
        }
        if gpos_off == 0 || gpos_off + 10 > bytes.len() || gpos_off + gpos_len > bytes.len() {
            return table;
        }
        table.gpos_off = gpos_off;
        let lookup_list_rel = Self::ru16(bytes, gpos_off + 8) as usize;
        let ll = gpos_off + lookup_list_rel;
        if ll + 2 > bytes.len() {
            return table;
        }
        let lookup_count = Self::ru16(bytes, ll) as usize;
        for li in 0..lookup_count.min(64) {
            let l_rel = Self::ru16(bytes, ll + 2 + li * 2) as usize;
            let lo = ll + l_rel;
            if lo + 6 > bytes.len() {
                continue;
            }
            let ltype = Self::ru16(bytes, lo);
            let scount = Self::ru16(bytes, lo + 4) as usize;
            for si in 0..scount.min(32) {
                let s_rel = Self::ru16(bytes, lo + 6 + si * 2) as usize;
                let mut so = lo + s_rel;
                let mut eff_type = ltype;
                if ltype == 9 && so + 8 <= bytes.len() {
                    eff_type = Self::ru16(bytes, so + 2);
                    let ext_off = Self::ru32(bytes, so + 4) as usize;
                    so = so.saturating_add(ext_off);
                }
                if eff_type == 2 && so + 10 <= bytes.len() {
                    let fmt = Self::ru16(bytes, so);
                    if fmt == 1 || fmt == 2 {
                        table.subtables.push((so, fmt));
                    }
                }
            }
        }
        table
    }

    #[inline]
    fn ru16(b: &[u8], off: usize) -> u16 {
        if off + 2 <= b.len() {
            u16::from_be_bytes([b[off], b[off + 1]])
        } else {
            0
        }
    }

    #[inline]
    fn ri16(b: &[u8], off: usize) -> i16 {
        if off + 2 <= b.len() {
            i16::from_be_bytes([b[off], b[off + 1]])
        } else {
            0
        }
    }

    #[inline]
    fn ru32(b: &[u8], off: usize) -> u32 {
        if off + 4 <= b.len() {
            u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
        } else {
            0
        }
    }

    #[inline]
    fn value_record_size(vfmt: u16) -> usize {
        (vfmt.count_ones() as usize) * 2
    }

    #[inline]
    fn read_x_advance(b: &[u8], off: usize, vfmt: u16) -> i16 {
        if (vfmt & 0x0004) == 0 {
            return 0;
        }
        let mut idx = 0usize;
        if (vfmt & 0x0001) != 0 {
            idx += 2;
        }
        if (vfmt & 0x0002) != 0 {
            idx += 2;
        }
        Self::ri16(b, off + idx)
    }

    fn coverage_index(&self, cov_off: usize, gid: u16) -> Option<usize> {
        let b = self.bytes;
        if cov_off + 4 > b.len() {
            return None;
        }
        let fmt = Self::ru16(b, cov_off);
        let count = Self::ru16(b, cov_off + 2) as usize;
        if fmt == 1 {
            let mut lo = 0usize;
            let mut hi = count;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let g = Self::ru16(b, cov_off + 4 + mid * 2);
                if g == gid {
                    return Some(mid);
                } else if g < gid {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            None
        } else if fmt == 2 {
            let mut lo = 0usize;
            let mut hi = count;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let rec = cov_off + 4 + mid * 6;
                let start_g = Self::ru16(b, rec);
                let end_g = Self::ru16(b, rec + 2);
                if gid < start_g {
                    hi = mid;
                } else if gid > end_g {
                    lo = mid + 1;
                } else {
                    let start_cov = Self::ru16(b, rec + 4) as usize;
                    return Some(start_cov + (gid - start_g) as usize);
                }
            }
            None
        } else {
            None
        }
    }

    fn class_of(&self, cls_off: usize, gid: u16) -> usize {
        let b = self.bytes;
        if cls_off + 6 > b.len() {
            return 0;
        }
        let fmt = Self::ru16(b, cls_off);
        if fmt == 1 {
            let start_g = Self::ru16(b, cls_off + 2);
            let count = Self::ru16(b, cls_off + 4);
            if gid >= start_g && (gid - start_g) < count {
                Self::ru16(b, cls_off + 6 + ((gid - start_g) as usize) * 2) as usize
            } else {
                0
            }
        } else if fmt == 2 {
            let count = Self::ru16(b, cls_off + 2) as usize;
            let mut lo = 0usize;
            let mut hi = count;
            while lo < hi {
                let mid = (lo + hi) / 2;
                let rec = cls_off + 4 + mid * 6;
                let start_g = Self::ru16(b, rec);
                let end_g = Self::ru16(b, rec + 2);
                if gid < start_g {
                    hi = mid;
                } else if gid > end_g {
                    lo = mid + 1;
                } else {
                    return Self::ru16(b, rec + 4) as usize;
                }
            }
            0
        } else {
            0
        }
    }

    fn kern_px(&self, g1: u16, g2: u16, size_px: f32) -> f32 {
        if self.gpos_off == 0 || g1 == 0 || g2 == 0 {
            return 0.0;
        }
        let b = self.bytes;
        for &(so, fmt) in &self.subtables {
            let cov_off = so + Self::ru16(b, so + 2) as usize;
            let Some(cov_idx) = self.coverage_index(cov_off, g1) else {
                continue;
            };
            let vfmt1 = Self::ru16(b, so + 4);
            let vfmt2 = Self::ru16(b, so + 6);
            let vs1 = Self::value_record_size(vfmt1);
            let vs2 = Self::value_record_size(vfmt2);
            if fmt == 1 {
                let psc = Self::ru16(b, so + 8) as usize;
                if cov_idx >= psc {
                    continue;
                }
                let ps_off = so + Self::ru16(b, so + 10 + cov_idx * 2) as usize;
                if ps_off + 2 > b.len() {
                    continue;
                }
                let pvr_count = Self::ru16(b, ps_off) as usize;
                let stride = 2 + vs1 + vs2;
                let mut lo = 0usize;
                let mut hi = pvr_count;
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let rec = ps_off + 2 + mid * stride;
                    let sec = Self::ru16(b, rec);
                    if sec == g2 {
                        let dx = Self::read_x_advance(b, rec + 2, vfmt1);
                        if dx != 0 {
                            return (dx as f32) * size_px / self.upem;
                        }
                        break;
                    } else if sec < g2 {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
            } else if fmt == 2 && so + 16 <= b.len() {
                let cd1_off = so + Self::ru16(b, so + 8) as usize;
                let cd2_off = so + Self::ru16(b, so + 10) as usize;
                let c1_cnt = Self::ru16(b, so + 12) as usize;
                let c2_cnt = Self::ru16(b, so + 14) as usize;
                let c1 = self.class_of(cd1_off, g1);
                let c2 = self.class_of(cd2_off, g2);
                if c1 < c1_cnt && c2 < c2_cnt {
                    let rec_size = vs1 + vs2;
                    let cell = so + 16 + (c1 * c2_cnt + c2) * rec_size;
                    let dx = Self::read_x_advance(b, cell, vfmt1);
                    if dx != 0 {
                        return (dx as f32) * size_px / self.upem;
                    }
                }
            }
        }
        0.0
    }
}

// =============================================================================
// ASYMMETRIC GAMMA LUTS (DARK-ON-LIGHT γ=1.9 vs LIGHT-ON-DARK γ=1.45)
// =============================================================================

struct GammaLuts {
    // Dark-on-light (Day theme): linear-light γ = 1.9 + stem darkening -> crisp rich dark stems
    dol_s2l: [u16; 256],
    dol_l2s: [u8; 4096],
    // Light-on-dark (Night / Midnight): gentler γ = 1.45, zero bloat -> razor-sharp white glyphs!
    lod_s2l: [u16; 256],
    lod_l2s: [u8; 4096],
}

impl GammaLuts {
    fn new() -> Self {
        let mut dol_s2l = [0u16; 256];
        let mut dol_l2s = [0u8; 4096];
        let mut lod_s2l = [0u16; 256];
        let mut lod_l2s = [0u8; 4096];
        for i in 0..256 {
            let x = (i as f32) / 255.0;
            dol_s2l[i] = (x.powf(1.9) * 4095.0 + 0.5).clamp(0.0, 4095.0) as u16;
            lod_s2l[i] = (x.powf(1.45) * 4095.0 + 0.5).clamp(0.0, 4095.0) as u16;
        }
        for i in 0..4096 {
            let x = (i as f32) / 4095.0;
            dol_l2s[i] = (x.powf(1.0 / 1.9) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            lod_l2s[i] = (x.powf(1.0 / 1.45) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        Self { dol_s2l, dol_l2s, lod_s2l, lod_l2s }
    }
}

type BucketKey = (FontFamily, FontKind, u16, u8, bool); // (family, kind, phys_px_x4, phase 0..3, subpixel)

pub struct TextEngine {
    scaler_ctx: ScaleContext,
    gpos_jakarta_reg: GposKernTable,
    gpos_jakarta_med: GposKernTable,
    gpos_jakarta_semi: GposKernTable,
    gpos_inter_reg: GposKernTable,
    gpos_inter_med: GposKernTable,
    gpos_inter_semi: GposKernTable,
    #[allow(dead_code)]
    lut: GammaLuts,
    pub family: FontFamily,
    pub scale_mode: u8, // 0 = Compact (0.96x), 1 = Balanced (1.05x), 2 = Large (1.13x)
    pub auto_heal_glyphs: bool,
    pub healed_glyph_count: u32,
    pub healed_glyph_samples: Vec<(u32, &'static str)>,
    audit_active: bool,
    pub viewport_healed_count: u32,
    pub viewport_healed_samples: Vec<(u32, &'static str)>,
    clip_y_min: i32,
    clip_y_max: i32,
    ascii_cache: HashMap<BucketKey, AsciiBucket>,
    unicode_cache: HashMap<(BucketKey, char), CachedGlyph>,
    kern_cache: HashMap<(FontFamily, FontKind, u16, char, char), f32>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    #[inline]
    fn font_ref(bytes: &'static [u8]) -> FontRef<'static> {
        FontRef::from_index(bytes, 0).expect("valid embedded TTF")
    }

    pub fn new() -> Self {
        let gpos_jakarta_reg = GposKernTable::parse(JAKARTA_REG, Self::font_ref(JAKARTA_REG).metrics(&[]).units_per_em as f32);
        let gpos_jakarta_med = GposKernTable::parse(JAKARTA_MED, Self::font_ref(JAKARTA_MED).metrics(&[]).units_per_em as f32);
        let gpos_jakarta_semi = GposKernTable::parse(JAKARTA_SEMI, Self::font_ref(JAKARTA_SEMI).metrics(&[]).units_per_em as f32);
        let gpos_inter_reg = GposKernTable::parse(INTER_REG, Self::font_ref(INTER_REG).metrics(&[]).units_per_em as f32);
        let gpos_inter_med = GposKernTable::parse(INTER_MED, Self::font_ref(INTER_MED).metrics(&[]).units_per_em as f32);
        let gpos_inter_semi = GposKernTable::parse(INTER_SEMI, Self::font_ref(INTER_SEMI).metrics(&[]).units_per_em as f32);

        Self {
            scaler_ctx: ScaleContext::new(),
            gpos_jakarta_reg,
            gpos_jakarta_med,
            gpos_jakarta_semi,
            gpos_inter_reg,
            gpos_inter_med,
            gpos_inter_semi,
            lut: GammaLuts::new(),
            family: FontFamily::PlusJakartaSans,
            scale_mode: 1,
            auto_heal_glyphs: true,
            healed_glyph_count: 0,
            healed_glyph_samples: Vec::new(),
            audit_active: false,
            viewport_healed_count: 0,
            viewport_healed_samples: Vec::new(),
            clip_y_min: 0,
            clip_y_max: view_h() as i32,
            ascii_cache: HashMap::with_capacity(48),
            unicode_cache: HashMap::with_capacity(512),
            kern_cache: HashMap::with_capacity(512),
        }
    }

    pub fn set_font_family(&mut self, family: FontFamily) {
        self.family = family;
    }

    pub fn set_scale_mode(&mut self, mode: u8) {
        self.scale_mode = mode.min(2);
    }

    pub fn clear_caches(&mut self) {
        self.ascii_cache.clear();
        self.unicode_cache.clear();
    }

    /// Constrains vertical text drawing to logical `[y_min, y_max)` for scrollable cards & panels.
    pub fn set_clip_y(&mut self, y_min: i32, y_max: i32) {
        let vh = view_h() as i32;
        self.clip_y_min = y_min.clamp(0, vh);
        self.clip_y_max = y_max.clamp(self.clip_y_min, vh);
    }

    pub fn clear_clip_y(&mut self) {
        self.clip_y_min = 0;
        self.clip_y_max = view_h() as i32;
    }

    #[inline]
    fn effective_px(&self, kind: FontKind, size_px: u16) -> u16 {
        if matches!(
            kind,
            FontKind::WebSansRegular | FontKind::WebSansBold | FontKind::MonoRegular | FontKind::MonoMedium
        ) || size_px >= 28
        {
            return size_px.max(10);
        }
        let mult = match self.scale_mode {
            0 => 0.96f32,
            2 => 1.13f32,
            _ => 1.05f32,
        };
        let scaled = ((size_px as f32) * mult).round() as u16;
        if self.scale_mode >= 1 && size_px <= 11 {
            scaled.max(11)
        } else {
            scaled.max(10)
        }
    }

    #[inline]
    fn font_bytes(&self, kind: FontKind) -> &'static [u8] {
        match (self.family, kind) {
            (_, FontKind::WebSansRegular) => INTER_REG,
            (_, FontKind::WebSansBold) => INTER_SEMI,
            (FontFamily::PlusJakartaSans, FontKind::SansRegular) => JAKARTA_REG,
            (FontFamily::PlusJakartaSans, FontKind::SansMedium) => JAKARTA_MED,
            (FontFamily::PlusJakartaSans, FontKind::SansSemiBold) => JAKARTA_SEMI,
            (FontFamily::Inter, FontKind::SansRegular) => INTER_REG,
            (FontFamily::Inter, FontKind::SansMedium) => INTER_MED,
            (FontFamily::Inter, FontKind::SansSemiBold) => INTER_SEMI,
            (_, FontKind::MonoRegular) => JBMONO_REG,
            (_, FontKind::MonoMedium) => JBMONO_MED,
        }
    }

    #[inline]
    fn gpos(&self, kind: FontKind) -> Option<&GposKernTable> {
        match (self.family, kind) {
            (_, FontKind::WebSansRegular) => Some(&self.gpos_inter_reg),
            (_, FontKind::WebSansBold) => Some(&self.gpos_inter_semi),
            (FontFamily::PlusJakartaSans, FontKind::SansRegular) => Some(&self.gpos_jakarta_reg),
            (FontFamily::PlusJakartaSans, FontKind::SansMedium) => Some(&self.gpos_jakarta_med),
            (FontFamily::PlusJakartaSans, FontKind::SansSemiBold) => Some(&self.gpos_jakarta_semi),
            (FontFamily::Inter, FontKind::SansRegular) => Some(&self.gpos_inter_reg),
            (FontFamily::Inter, FontKind::SansMedium) => Some(&self.gpos_inter_med),
            (FontFamily::Inter, FontKind::SansSemiBold) => Some(&self.gpos_inter_semi),
            _ => None,
        }
    }

    fn kern_pair(&mut self, kind: FontKind, eff_px: u16, prev: char, cur: char) -> f32 {
        if matches!(kind, FontKind::MonoRegular | FontKind::MonoMedium) {
            return 0.0;
        }
        let key = (self.family, kind, eff_px, prev, cur);
        if let Some(&k) = self.kern_cache.get(&key) {
            return k;
        }
        let fref = Self::font_ref(self.font_bytes(kind));
        let cm = fref.charmap();
        let g1 = cm.map(prev);
        let g2 = cm.map(cur);
        let k = if let Some(gpos) = self.gpos(kind) {
            gpos.kern_px(g1, g2, eff_px as f32)
        } else {
            0.0
        };
        if self.kern_cache.len() < 4096 {
            self.kern_cache.insert(key, k);
        }
        k
    }

    pub fn set_auto_heal_glyphs(&mut self, on: bool) {
        if self.auto_heal_glyphs != on {
            self.auto_heal_glyphs = on;
            self.clear_caches();
            self.reset_glyph_diagnostics();
        }
    }

    pub fn reset_glyph_diagnostics(&mut self) {
        self.healed_glyph_count = 0;
        self.healed_glyph_samples.clear();
        self.viewport_healed_count = 0;
        self.viewport_healed_samples.clear();
    }

    pub fn begin_viewport_glyph_audit(&mut self) {
        self.audit_active = true;
        self.viewport_healed_count = 0;
        self.viewport_healed_samples.clear();
    }

    pub fn end_viewport_glyph_audit(&mut self) {
        self.audit_active = false;
    }

    fn record_viewport_heal(&mut self, cp: u32, strategy: &'static str) {
        if !self.audit_active {
            return;
        }
        self.viewport_healed_count = self.viewport_healed_count.saturating_add(1);
        if self.viewport_healed_samples.len() < 16 && !self.viewport_healed_samples.iter().any(|(c, _)| *c == cp) {
            self.viewport_healed_samples.push((cp, strategy));
        }
    }

    fn record_healed_glyph(&mut self, cp: u32, strategy: &'static str) {
        self.healed_glyph_count = self.healed_glyph_count.saturating_add(1);
        if self.healed_glyph_samples.len() < 16 && !self.healed_glyph_samples.iter().any(|(c, _)| *c == cp) {
            self.healed_glyph_samples.push((cp, strategy));
        }
    }

    #[inline]
    fn normalize_char(ch: char) -> Option<char> {
        let cp = ch as u32;
        if matches!(
            cp,
            0x00AD | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0xFE00..=0xFE0F | 0xFEFF
        ) {
            return None;
        }
        Some(match ch {
            '\u{00A0}' | '\u{2002}'..='\u{200A}' | '\u{202F}' | '\u{205F}' => ' ',
            '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2212}' => '-',
            '\u{2013}' => '-',
            '\u{2018}' | '\u{2019}' | '\u{201A}' => '\'',
            '\u{201C}' | '\u{201D}' | '\u{201E}' => '"',
            '\u{FF08}' => '(',
            '\u{FF09}' => ')',
            '\u{FF0C}' => ',',
            '\u{FF1A}' => ':',
            '\u{2714}' => '✓',
            '\u{2716}' | '\u{2717}' | '\u{2718}' => '✕',
            '\u{25CF}' | '\u{2023}' => '•',
            '\u{2605}' | '\u{2B50}' => '★',
            '\u{2606}' => '☆',
            '\u{FFFD}' => '·',
            other => other,
        })
    }

    fn resolve_font_and_gid(&mut self, kind: FontKind, ch: char) -> (&'static [u8], u16, Option<&'static str>) {
        let primary = self.font_bytes(kind);
        let gid = Self::font_ref(primary).charmap().map(ch);
        if gid != 0 {
            return (primary, gid, None);
        }
        let jakarta_fb = match kind {
            FontKind::SansSemiBold | FontKind::WebSansBold => JAKARTA_SEMI,
            FontKind::SansMedium => JAKARTA_MED,
            FontKind::MonoRegular => JBMONO_REG,
            FontKind::MonoMedium => JBMONO_MED,
            FontKind::SansRegular | FontKind::WebSansRegular => JAKARTA_REG,
        };
        let jgid = Self::font_ref(jakarta_fb).charmap().map(ch);
        if jgid != 0 {
            return (jakarta_fb, jgid, None);
        }
        let mono_fb = if matches!(
            kind,
            FontKind::SansSemiBold | FontKind::WebSansBold | FontKind::SansMedium | FontKind::MonoMedium
        ) {
            JBMONO_MED
        } else {
            JBMONO_REG
        };
        let mgid = Self::font_ref(mono_fb).charmap().map(ch);
        if mgid != 0 {
            self.record_healed_glyph(ch as u32, "JetBrainsMono fallback");
            return (mono_fb, mgid, Some("JetBrainsMono fallback"));
        }
        if self.auto_heal_glyphs {
            let healed = match ch as u32 {
                0x1F50D | 0x1F50E => Some(('○', "Search icon heal")),
                0x1F512 | 0x1F513 => Some(('▪', "Lock icon heal")),
                0x1F30D..=0x1F310 => Some(('◎', "Globe icon heal")),
                0x1F4DE | 0x260E => Some(('☎', "Phone icon heal")),
                0x2709 | 0x1F4E7 => Some(('✉', "Mail icon heal")),
                0x26A1 | 0x1F680 | 0x2728 => Some(('✦', "Spark icon heal")),
                0x1F4C5 | 0x1F550..=0x1F567 => Some(('◷', "Time icon heal")),
                0x1F600..=0x1FAFF => Some(('•', "Emoji safe dot")),
                _ => None,
            };
            if let Some((rep, why)) = healed {
                self.record_healed_glyph(ch as u32, why);
                let rg = Self::font_ref(JBMONO_REG).charmap().map(rep);
                if rg != 0 {
                    return (JBMONO_REG, rg, Some(why));
                }
                return (JAKARTA_REG, Self::font_ref(JAKARTA_REG).charmap().map('·'), Some(why));
            }
            self.record_healed_glyph(ch as u32, "Safe glyph heal");
            return (JAKARTA_REG, Self::font_ref(JAKARTA_REG).charmap().map('·'), Some("Safe glyph heal"));
        }
        (primary, 0, None)
    }

    fn rasterize_glyph(
        &mut self,
        kind: FontKind,
        eff_px: u16,
        phys_px: f32,
        phase: u8,
        subpixel: bool,
        ch: char,
    ) -> CachedGlyph {
        let (bytes, gid, healed_reason) = self.resolve_font_and_gid(kind, ch);
        let fref = Self::font_ref(bytes);
        let advance_logical = fref.glyph_metrics(&[]).scale(eff_px as f32).advance_width(gid);

        let sub_x = (phase as f32) * 0.25;
        let mut scaler = self
            .scaler_ctx
            .builder(fref)
            .size(phys_px)
            .hint(true)
            .build();

        let fmt = if subpixel { Format::Subpixel } else { Format::Alpha };
        let img_opt = Render::new(&[
            Source::ColorOutline(0),
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::Outline,
        ])
        .format(fmt)
        .offset(Vector::new(sub_x, 0.0))
        .render(&mut scaler, gid);

        if let Some(img) = img_opt {
            CachedGlyph {
                width: img.placement.width as usize,
                height: img.placement.height as usize,
                left: img.placement.left,
                top: img.placement.top,
                advance_logical,
                is_subpixel: subpixel && img.content == swash::scale::image::Content::SubpixelMask,
                bitmap: img.data,
                healed_reason,
            }
        } else {
            CachedGlyph {
                width: 0,
                height: 0,
                left: 0,
                top: 0,
                advance_logical,
                is_subpixel: false,
                bitmap: Vec::new(),
                healed_reason,
            }
        }
    }

    fn get_or_rasterize(
        &mut self,
        kind: FontKind,
        eff_px: u16,
        phys_px: f32,
        phase: u8,
        subpixel: bool,
        ch: char,
    ) -> &CachedGlyph {
        let phys_x4 = (phys_px * 4.0).round().clamp(16.0, 4096.0) as u16;
        let bkey: BucketKey = (self.family, kind, phys_x4, phase, subpixel);
        let cp = ch as usize;
        if cp < 128 {
            if self.ascii_cache.len() > 64 && !self.ascii_cache.contains_key(&bkey) {
                self.ascii_cache.clear();
            }
            let needs_insert = self
                .ascii_cache
                .get(&bkey)
                .and_then(|b| b.glyphs[cp].as_ref())
                .is_none();
            if needs_insert {
                let g = self.rasterize_glyph(kind, eff_px, phys_px, phase, subpixel, ch);
                self.ascii_cache.entry(bkey).or_insert_with(AsciiBucket::new).glyphs[cp] = Some(g);
            }
            return self.ascii_cache.get(&bkey).unwrap().glyphs[cp].as_ref().unwrap();
        }
        if self.unicode_cache.len() > 2048 && !self.unicode_cache.contains_key(&(bkey, ch)) {
            self.unicode_cache.clear();
        }
        let ukey = (bkey, ch);
        if !self.unicode_cache.contains_key(&ukey) {
            let g = self.rasterize_glyph(kind, eff_px, phys_px, phase, subpixel, ch);
            self.unicode_cache.insert(ukey, g);
        }
        self.unicode_cache.get(&ukey).expect("glyph cached")
    }

    pub fn measure(&mut self, kind: FontKind, size_px: u16, text: &str) -> i32 {
        let eff_px = self.effective_px(kind, size_px);
        let mut w = 0.0f32;
        let mut prev: Option<char> = None;
        for raw_ch in text.chars() {
            let Some(ch) = Self::normalize_char(raw_ch) else {
                continue;
            };
            if let Some(p) = prev {
                w += self.kern_pair(kind, eff_px, p, ch);
            }
            let raw_adv = self.measure_char_advance(kind, eff_px, ch);
            w += raw_adv;
            prev = Some(ch);
        }
        w.ceil().max(0.0) as i32
    }

    /// Returns logical byte offset closest to horizontal offset `target_x` inside `text` (for mouse-click caret & selection!).
    #[allow(dead_code)]
    pub fn byte_index_at_x(&mut self, kind: FontKind, size_px: u16, text: &str, target_x: i32) -> usize {
        if target_x <= 0 || text.is_empty() {
            return 0;
        }
        let eff_px = self.effective_px(kind, size_px);
        let target = target_x as f32;
        let mut w = 0.0f32;
        let mut prev: Option<char> = None;
        for (bi, raw_ch) in text.char_indices() {
            let Some(ch) = Self::normalize_char(raw_ch) else {
                continue;
            };
            if let Some(p) = prev {
                w += self.kern_pair(kind, eff_px, p, ch);
            }
            let adv = self.measure_char_advance(kind, eff_px, ch);
            if target < w + adv * 0.5 {
                return bi;
            }
            w += adv;
            prev = Some(ch);
        }
        text.len()
    }

    #[inline]
    fn measure_char_advance(&self, kind: FontKind, eff_px: u16, ch: char) -> f32 {
        let primary = self.font_bytes(kind);
        let fref = Self::font_ref(primary);
        let mut gid = fref.charmap().map(ch);
        let adv = if gid != 0 {
            fref.glyph_metrics(&[]).scale(eff_px as f32).advance_width(gid)
        } else {
            let jf = Self::font_ref(match kind {
                FontKind::SansSemiBold | FontKind::WebSansBold => JAKARTA_SEMI,
                FontKind::SansMedium => JAKARTA_MED,
                FontKind::MonoRegular => JBMONO_REG,
                FontKind::MonoMedium => JBMONO_MED,
                FontKind::SansRegular | FontKind::WebSansRegular => JAKARTA_REG,
            });
            gid = jf.charmap().map(ch);
            if gid != 0 {
                jf.glyph_metrics(&[]).scale(eff_px as f32).advance_width(gid)
            } else {
                let mf = Self::font_ref(JBMONO_REG);
                let mg = mf.charmap().map(ch);
                if mg != 0 {
                    mf.glyph_metrics(&[]).scale(eff_px as f32).advance_width(mg)
                } else {
                    (eff_px as f32) * 0.55
                }
            }
        };
        if ch == ' ' && !matches!(kind, FontKind::MonoRegular | FontKind::MonoMedium) {
            adv.max((eff_px as f32) * 0.28)
        } else {
            adv
        }
    }

    /// Draws crisp hinted & subpixel anti-aliased text where `y` is the top edge of the line box (logical pixels).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        fb: &mut [u8],
        kind: FontKind,
        size_px: u16,
        x: i32,
        y: i32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        self.draw_clipped(fb, kind, size_px, x, y, view_w() as i32, text, rgb, alpha);
    }

    /// Draws crisp hinted & subpixel anti-aliased text clipped strictly to logical `max_x` and active `clip_y`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_clipped(
        &mut self,
        fb: &mut [u8],
        kind: FontKind,
        size_px: u16,
        x: i32,
        y: i32,
        max_x: i32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        if alpha == 0 || text.is_empty() || x >= max_x {
            return;
        }
        let d = dpr();
        let pw = phys_w();
        let ph = phys_h();
        let eff_px = self.effective_px(kind, size_px);
        let phys_px = (eff_px as f32) * d;
        // LCD RGB subpixel AA on 1x displays for crisp stems; pure HiDPI hinted alpha on Retina (dpr > 1.15)
        let use_subpixel = d <= 1.15 && eff_px <= 24;

        let sr = ((rgb >> 16) & 0xFF) as usize;
        let sg = ((rgb >> 8) & 0xFF) as usize;
        let sb = (rgb & 0xFF) as usize;
        let is_light_ink = (sr * 77 + sg * 150 + sb * 29) > 135 * 256;

        let fref = Self::font_ref(self.font_bytes(kind));
        let ascent_logical = fref.metrics(&[]).scale(eff_px as f32).ascent;
        let baseline_phys = ((y as f32 + ascent_logical * 0.96) * d).round() as i32;

        let max_x_phys = ((max_x as f32) * d).round().min(pw as f32) as i32;
        let y_min_phys = ((self.clip_y_min as f32) * d).floor().max(0.0) as i32;
        let y_max_phys = ((self.clip_y_max as f32) * d).ceil().min(ph as f32) as i32;

        let mut pen_x = x as f32;
        let cell_w = ((eff_px as f32) * 0.60).round().max(6.0) as i32;
        let cell_h = eff_px as i32;
        let mut prev_ch: Option<char> = None;

        for raw_ch in text.chars() {
            let Some(ch) = Self::normalize_char(raw_ch) else {
                continue;
            };
            let cp = ch as u32;
            if (0x2800..=0x28FF).contains(&cp) || (0x2500..=0x259F).contains(&cp) {
                let cx_l = pen_x.round() as i32;
                if cx_l >= max_x {
                    break;
                }
                draw_procedural_tui_glyph(
                    fb,
                    cx_l,
                    y,
                    cell_w,
                    cell_h,
                    max_x,
                    self.clip_y_min,
                    self.clip_y_max,
                    cp,
                    sr as u32,
                    sg as u32,
                    sb as u32,
                    alpha,
                );
                pen_x += cell_w as f32;
                prev_ch = None;
                continue;
            }
            if let Some(p) = prev_ch {
                pen_x += self.kern_pair(kind, eff_px, p, ch);
            }
            prev_ch = Some(ch);

            let pen_phys = pen_x * d;
            let pen_floor = pen_phys.floor();
            let phase = (((pen_phys - pen_floor) * 4.0) as u8).min(3);

            let (healed_opt, adv_logical) = {
                let g = self.get_or_rasterize(kind, eff_px, phys_px, phase, use_subpixel, ch);
                (g.healed_reason, g.advance_logical)
            };
            if let Some(reason) = healed_opt {
                self.record_viewport_heal(ch as u32, reason);
            }
            let glyph = self.get_or_rasterize(kind, eff_px, phys_px, phase, use_subpixel, ch);
            let gx = (pen_floor as i32) + glyph.left;
            let gy = baseline_phys - glyph.top;

            if gx >= max_x_phys {
                break;
            }

            let gw = glyph.width;
            let gh = glyph.height;
            if gw > 0 && gh > 0 {
                // Borrow `glyph` bitmap & flags cleanly without conflicting with `&mut self`!
                static SHARED_LUT: std::sync::OnceLock<GammaLuts> = std::sync::OnceLock::new();
                let lut = SHARED_LUT.get_or_init(GammaLuts::new);
                let (s2l, l2s) = if is_light_ink {
                    (&lut.lod_s2l, &lut.lod_l2s)
                } else {
                    (&lut.dol_s2l, &lut.dol_l2s)
                };
                let sl_r = s2l[sr] as u32;
                let sl_g = s2l[sg] as u32;
                let sl_b = s2l[sb] as u32;
                let alpha_u32 = alpha as u32;
                // Asymmetric stem darkening: +14% for dark-on-light (Day), 0% for light-on-dark (Night/Midnight zero halo!)
                let darken_dol = !is_light_ink && eff_px <= 18;

                if glyph.is_subpixel && glyph.bitmap.len() >= gw * gh * 4 {
                    for row in 0..gh {
                        let py = gy + row as i32;
                        if py < y_min_phys || py >= y_max_phys {
                            continue;
                        }
                        let row_off = row * gw * 4;
                        let fb_row = (py as usize) * pw * 4;
                        for col in 0..gw {
                            let px = gx + col as i32;
                            if px < 0 || px >= max_x_phys {
                                continue;
                            }
                            let bo = row_off + col * 4;
                            let mut cr = glyph.bitmap[bo] as u32;
                            let mut cg = glyph.bitmap[bo + 1] as u32;
                            let mut cb = glyph.bitmap[bo + 2] as u32;
                            if (cr | cg | cb) == 0 {
                                continue;
                            }
                            if darken_dol {
                                cr = (cr + div255(div255((255 - cr) * cr) * 38)).min(255);
                                cg = (cg + div255(div255((255 - cg) * cg) * 38)).min(255);
                                cb = (cb + div255(div255((255 - cb) * cb) * 38)).min(255);
                            }
                            let ar = if alpha == 255 { cr } else { div255(cr * alpha_u32) };
                            let ag = if alpha == 255 { cg } else { div255(cg * alpha_u32) };
                            let ab = if alpha == 255 { cb } else { div255(cb * alpha_u32) };
                            let off = fb_row + (px as usize) * 4;
                            if off + 3 >= fb.len() {
                                continue;
                            }
                            let dl_r = s2l[fb[off] as usize] as u32;
                            let dl_g = s2l[fb[off + 1] as usize] as u32;
                            let dl_b = s2l[fb[off + 2] as usize] as u32;
                            let out_r = div255(sl_r * ar + dl_r * (255 - ar)).min(4095) as usize;
                            let out_g = div255(sl_g * ag + dl_g * (255 - ag)).min(4095) as usize;
                            let out_b = div255(sl_b * ab + dl_b * (255 - ab)).min(4095) as usize;
                            fb[off] = l2s[out_r];
                            fb[off + 1] = l2s[out_g];
                            fb[off + 2] = l2s[out_b];
                            fb[off + 3] = 255;
                        }
                    }
                } else if glyph.bitmap.len() >= gw * gh {
                    for row in 0..gh {
                        let py = gy + row as i32;
                        if py < y_min_phys || py >= y_max_phys {
                            continue;
                        }
                        let row_off = row * gw;
                        let fb_row = (py as usize) * pw * 4;
                        for col in 0..gw {
                            let px = gx + col as i32;
                            if px < 0 || px >= max_x_phys {
                                continue;
                            }
                            let raw_cov = glyph.bitmap[row_off + col] as u32;
                            if raw_cov == 0 {
                                continue;
                            }
                            let boosted = if darken_dol {
                                (raw_cov + div255(div255((255 - raw_cov) * raw_cov) * 38)).min(255)
                            } else {
                                raw_cov
                            };
                            let a = if alpha == 255 { boosted } else { div255(boosted * alpha_u32) };
                            let inv = 255 - a;
                            let off = fb_row + (px as usize) * 4;
                            if off + 3 >= fb.len() {
                                continue;
                            }
                            let dl_r = s2l[fb[off] as usize] as u32;
                            let dl_g = s2l[fb[off + 1] as usize] as u32;
                            let dl_b = s2l[fb[off + 2] as usize] as u32;
                            let out_r = div255(sl_r * a + dl_r * inv).min(4095) as usize;
                            let out_g = div255(sl_g * a + dl_g * inv).min(4095) as usize;
                            let out_b = div255(sl_b * a + dl_b * inv).min(4095) as usize;
                            fb[off] = l2s[out_r];
                            fb[off + 1] = l2s[out_g];
                            fb[off + 2] = l2s[out_b];
                            fb[off + 3] = 255;
                        }
                    }
                }
            }

            pen_x += if ch == ' ' && !matches!(kind, FontKind::MonoRegular | FontKind::MonoMedium) {
                adv_logical.max((eff_px as f32) * 0.28)
            } else {
                adv_logical
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_tui_box(
    fb: &mut [u8],
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    max_x: i32,
    y_min: i32,
    y_max: i32,
    sr: u32,
    sg: u32,
    sb: u32,
    a: u32,
) {
    let cx0 = x0.max(0);
    let cy0 = y0.max(y_min).max(0);
    let cx1 = (x0 + w).min(max_x);
    let cy1 = (y0 + h).min(y_max);
    if cx1 <= cx0 || cy1 <= cy0 || a == 0 {
        return;
    }
    let rgb = (sr << 16) | (sg << 8) | sb;
    crate::gfx::fill_rect_alpha(fb, cx0, cy0, cx1 - cx0, cy1 - cy0, rgb, a.min(255) as u8);
}

/// Pixel-crisp procedural vector renderer for Unicode Braille Patterns (`U+2800`–`U+28FF`),
/// Box Drawing (`U+2500`–`U+257F`), and Block Elements (`U+2580`–`U+259F`).
#[allow(clippy::too_many_arguments)]
fn draw_procedural_tui_glyph(
    fb: &mut [u8],
    cx: i32,
    cy: i32,
    cw: i32,
    ch: i32,
    max_x: i32,
    y_min: i32,
    y_max: i32,
    cp: u32,
    sr: u32,
    sg: u32,
    sb: u32,
    alpha: u8,
) {
    let a = alpha as u32;
    if (0x2800..=0x28FF).contains(&cp) {
        let bits = (cp - 0x2800) as u8;
        let dx = (cw / 2).max(2);
        let dy = (ch / 4).max(2);
        let dot_w = (dx - 1).max(2);
        let dot_h = (dy - 1).max(2);
        const MAP: [(u8, i32, i32); 8] = [
            (0x01, 0, 0),
            (0x02, 0, 1),
            (0x04, 0, 2),
            (0x40, 0, 3),
            (0x08, 1, 0),
            (0x10, 1, 1),
            (0x20, 1, 2),
            (0x80, 1, 3),
        ];
        for (mask, col, row) in MAP {
            if (bits & mask) != 0 {
                fill_tui_box(fb, cx + col * dx, cy + row * dy, dot_w, dot_h, max_x, y_min, y_max, sr, sg, sb, a);
            }
        }
        return;
    }
    if (0x2580..=0x259F).contains(&cp) {
        match cp {
            0x2588 => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, a),
            0x2580 => fill_tui_box(fb, cx, cy, cw, ch / 2, max_x, y_min, y_max, sr, sg, sb, a),
            0x2584 => fill_tui_box(fb, cx, cy + ch / 2, cw, ch - ch / 2, max_x, y_min, y_max, sr, sg, sb, a),
            0x2581..=0x2587 => {
                let frac = (cp - 0x2580) as i32;
                let bh = ((ch * frac) / 8).max(1);
                fill_tui_box(fb, cx, cy + ch - bh, cw, bh, max_x, y_min, y_max, sr, sg, sb, a);
            }
            0x2591 => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, a / 4),
            0x2592 => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, a / 2),
            0x2593 => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, (a * 3) / 4),
            _ => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, a),
        }
        return;
    }
    // Box Drawing (U+2500..=U+257F)
    let mx = cx + cw / 2;
    let my = cy + ch / 2;
    let th = 1;
    let (l, r, u, d) = match cp {
        0x2500 | 0x2501 | 0x2550 => (true, true, false, false),
        0x2502 | 0x2503 | 0x2551 => (false, false, true, true),
        0x250C | 0x250F | 0x2554 | 0x256D => (false, true, false, true),
        0x2510 | 0x2513 | 0x2557 | 0x256E => (true, false, false, true),
        0x2514 | 0x2517 | 0x255A | 0x2570 => (false, true, true, false),
        0x2518 | 0x251B | 0x255D | 0x256F => (true, false, true, false),
        0x251C | 0x2523 | 0x2560 => (false, true, true, true),
        0x2524 | 0x252B | 0x2563 => (true, false, true, true),
        0x252C | 0x2533 | 0x2566 => (true, true, false, true),
        0x2534 | 0x253B | 0x2569 => (true, true, true, false),
        0x253C | 0x254B | 0x256C => (true, true, true, true),
        _ => (true, true, false, false),
    };
    if l {
        fill_tui_box(fb, cx, my, mx - cx + th, th, max_x, y_min, y_max, sr, sg, sb, a);
    }
    if r {
        fill_tui_box(fb, mx, my, cx + cw - mx, th, max_x, y_min, y_max, sr, sg, sb, a);
    }
    if u {
        fill_tui_box(fb, mx, cy, th, my - cy + th, max_x, y_min, y_max, sr, sg, sb, a);
    }
    if d {
        fill_tui_box(fb, mx, my, th, cy + ch - my, max_x, y_min, y_max, sr, sg, sb, a);
    }
}
