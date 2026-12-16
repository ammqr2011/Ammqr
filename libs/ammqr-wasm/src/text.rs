// SPDX-License-Identifier: GPL-3.0-only

//! Flagship Anti-Aliased TrueType Vector Font Engine for Ammqr OS:
//! - Full Unicode + Turkish (`ğĞşŞıİçÇöÖüÜ`) + Arrows (`→←↑↓‹›·…—`) geometric UI sans
//!   (**Plus Jakarta Sans** Regular/Medium/SemiBold) & **JetBrains Mono** (Regular/Medium),
//!   plus optional **Inter** alternate UI family selectable live in Appearance Settings.
//! - Real OpenType **`GPOS` PairPos (Format 1 & Format 2)** kerning engine (`fontdue` only
//!   reads legacy `kern`, so we parse real `GPOS` kerning adjustments directly from the TTF).
//! - **Linear-Light Gamma Blending LUT (`γ = 1.9`)** with subtle adaptive stem darkening for
//!   razor-sharp CoreText/FreeType-grade text on both Light (`Day`) and Dark (`Night`/`Midnight`).
//! - Real `horizontal_line_metrics` baselines, global UI typography scale, and Y-axis scissor clipping.

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};

use crate::gfx::{FB_LEN, HEIGHT, WIDTH};

static JAKARTA_REG: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-Regular.ttf");
static JAKARTA_MED: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-Medium.ttf");
static JAKARTA_SEMI: &[u8] = include_bytes!("../assets/fonts/PlusJakartaSans-SemiBold.ttf");
static INTER_REG: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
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

struct CachedGlyph {
    metrics: Metrics,
    bitmap: Vec<u8>,
    healed_reason: Option<&'static str>,
}

// =============================================================================
// REAL OPENTYPE `GPOS` PAIRPOS KERNING TABLE (FORMAT 1 + FORMAT 2)
// =============================================================================

struct GposKernTable {
    bytes: &'static [u8],
    gpos_off: usize,
    subtables: Vec<(usize, u16)>, // (absolute offset of PairPos subtable, format 1 or 2)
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

    /// Returns horizontal kerning delta in pixels for `(g1, g2)` at `size_px`.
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
// LINEAR-LIGHT GAMMA LUT (γ = 1.9) FOR RAZOR-SHARP GLYPH BLENDING
// =============================================================================

struct GammaLut {
    srgb_to_lin: [u16; 256], // 0..=4095
    lin_to_srgb: [u8; 4096], // 0..=255
}

impl GammaLut {
    fn new() -> Self {
        let mut srgb_to_lin = [0u16; 256];
        let mut lin_to_srgb = [0u8; 4096];
        for (i, slot) in srgb_to_lin.iter_mut().enumerate() {
            let x = (i as f32) / 255.0;
            *slot = (x.powf(1.9) * 4095.0 + 0.5).clamp(0.0, 4095.0) as u16;
        }
        for (i, slot) in lin_to_srgb.iter_mut().enumerate() {
            let x = (i as f32) / 4095.0;
            *slot = (x.powf(1.0 / 1.9) * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
        }
        Self { srgb_to_lin, lin_to_srgb }
    }
}

pub struct TextEngine {
    jakarta_reg: Font,
    jakarta_med: Font,
    jakarta_semi: Font,
    inter_reg: Font,
    inter_semi: Font,
    mono_reg: Font,
    mono_med: Font,
    gpos_jakarta_reg: GposKernTable,
    gpos_jakarta_med: GposKernTable,
    gpos_jakarta_semi: GposKernTable,
    gpos_inter_reg: GposKernTable,
    gpos_inter_semi: GposKernTable,
    lut: GammaLut,
    pub family: FontFamily,
    pub scale_mode: u8, // 0 = Compact (0.96x), 1 = Balanced (1.06x), 2 = Large (1.16x)
    pub auto_heal_glyphs: bool,
    pub healed_glyph_count: u32,
    pub healed_glyph_samples: Vec<(u32, &'static str)>,
    audit_active: bool,
    pub viewport_healed_count: u32,
    pub viewport_healed_samples: Vec<(u32, &'static str)>,
    clip_y_min: i32,
    clip_y_max: i32,
    cache: HashMap<(FontFamily, FontKind, u16, char), CachedGlyph>,
    kern_cache: HashMap<(FontFamily, FontKind, u16, char, char), f32>,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEngine {
    pub fn new() -> Self {
        let settings = FontSettings {
            scale: 44.0,
            ..FontSettings::default()
        };
        let jakarta_reg = Font::from_bytes(JAKARTA_REG, settings).expect("PlusJakartaSans Regular");
        let jakarta_med = Font::from_bytes(JAKARTA_MED, settings).expect("PlusJakartaSans Medium");
        let jakarta_semi = Font::from_bytes(JAKARTA_SEMI, settings).expect("PlusJakartaSans SemiBold");
        let inter_reg = Font::from_bytes(INTER_REG, settings).expect("Inter Regular");
        let inter_semi = Font::from_bytes(INTER_SEMI, settings).expect("Inter SemiBold");
        let mono_reg = Font::from_bytes(JBMONO_REG, settings).expect("JetBrains Mono Regular");
        let mono_med = Font::from_bytes(JBMONO_MED, settings).expect("JetBrains Mono Medium");

        let gpos_jakarta_reg = GposKernTable::parse(JAKARTA_REG, jakarta_reg.units_per_em());
        let gpos_jakarta_med = GposKernTable::parse(JAKARTA_MED, jakarta_med.units_per_em());
        let gpos_jakarta_semi = GposKernTable::parse(JAKARTA_SEMI, jakarta_semi.units_per_em());
        let gpos_inter_reg = GposKernTable::parse(INTER_REG, inter_reg.units_per_em());
        let gpos_inter_semi = GposKernTable::parse(INTER_SEMI, inter_semi.units_per_em());

        Self {
            jakarta_reg,
            jakarta_med,
            jakarta_semi,
            inter_reg,
            inter_semi,
            mono_reg,
            mono_med,
            gpos_jakarta_reg,
            gpos_jakarta_med,
            gpos_jakarta_semi,
            gpos_inter_reg,
            gpos_inter_semi,
            lut: GammaLut::new(),
            family: FontFamily::PlusJakartaSans,
            scale_mode: 1, // Balanced crisp modern OS scale
            auto_heal_glyphs: true,
            healed_glyph_count: 0,
            healed_glyph_samples: Vec::new(),
            audit_active: false,
            viewport_healed_count: 0,
            viewport_healed_samples: Vec::new(),
            clip_y_min: 0,
            clip_y_max: HEIGHT as i32,
            cache: HashMap::with_capacity(1024),
            kern_cache: HashMap::with_capacity(512),
        }
    }

    pub fn set_font_family(&mut self, family: FontFamily) {
        self.family = family;
    }

    pub fn set_scale_mode(&mut self, mode: u8) {
        self.scale_mode = mode.min(2);
    }

    /// Constrains vertical text drawing to `[y_min, y_max)` for scrollable cards & panels.
    pub fn set_clip_y(&mut self, y_min: i32, y_max: i32) {
        self.clip_y_min = y_min.clamp(0, HEIGHT as i32);
        self.clip_y_max = y_max.clamp(self.clip_y_min, HEIGHT as i32);
    }

    pub fn clear_clip_y(&mut self) {
        self.clip_y_min = 0;
        self.clip_y_max = HEIGHT as i32;
    }

    #[inline]
    fn effective_px(&self, kind: FontKind, size_px: u16) -> u16 {
        // Keep Web fonts (Inter CSS px), Mono & large Display headings exact 1:1 with layout!
        if matches!(
            kind,
            FontKind::WebSansRegular | FontKind::WebSansBold | FontKind::MonoRegular | FontKind::MonoMedium
        ) || size_px >= 28
        {
            return size_px.max(9);
        }
        let mult = match self.scale_mode {
            0 => 0.96f32,
            2 => 1.13f32,
            _ => 1.05f32,
        };
        let scaled = ((size_px as f32) * mult).round() as u16;
        // Lift cramped legacy 9-10px micro text gently to legible 11px floor on Balanced/Large
        if self.scale_mode >= 1 && size_px <= 10 {
            scaled.max(11)
        } else {
            scaled.max(9)
        }
    }

    fn font(&self, kind: FontKind) -> &Font {
        match (self.family, kind) {
            (_, FontKind::WebSansRegular) => &self.inter_reg,
            (_, FontKind::WebSansBold) => &self.inter_semi,
            (FontFamily::PlusJakartaSans, FontKind::SansRegular) => &self.jakarta_reg,
            (FontFamily::PlusJakartaSans, FontKind::SansMedium) => &self.jakarta_med,
            (FontFamily::PlusJakartaSans, FontKind::SansSemiBold) => &self.jakarta_semi,
            (FontFamily::Inter, FontKind::SansRegular) => &self.inter_reg,
            (FontFamily::Inter, FontKind::SansMedium) => &self.inter_reg,
            (FontFamily::Inter, FontKind::SansSemiBold) => &self.inter_semi,
            (_, FontKind::MonoRegular) => &self.mono_reg,
            (_, FontKind::MonoMedium) => &self.mono_med,
        }
    }

    fn gpos(&self, kind: FontKind) -> Option<&GposKernTable> {
        match (self.family, kind) {
            (_, FontKind::WebSansRegular) => Some(&self.gpos_inter_reg),
            (_, FontKind::WebSansBold) => Some(&self.gpos_inter_semi),
            (FontFamily::PlusJakartaSans, FontKind::SansRegular) => Some(&self.gpos_jakarta_reg),
            (FontFamily::PlusJakartaSans, FontKind::SansMedium) => Some(&self.gpos_jakarta_med),
            (FontFamily::PlusJakartaSans, FontKind::SansSemiBold) => Some(&self.gpos_jakarta_semi),
            (FontFamily::Inter, FontKind::SansRegular) => Some(&self.gpos_inter_reg),
            (FontFamily::Inter, FontKind::SansMedium) => Some(&self.gpos_inter_reg),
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
        let font = self.font(kind);
        let mut k = font.horizontal_kern(prev, cur, eff_px as f32).unwrap_or(0.0);
        if k == 0.0
            && let Some(gpos) = self.gpos(kind)
        {
            let g1 = font.lookup_glyph_index(prev);
            let g2 = font.lookup_glyph_index(cur);
            k = gpos.kern_px(g1, g2, eff_px as f32);
        }
        if self.kern_cache.len() < 4096 {
            self.kern_cache.insert(key, k);
        }
        k
    }

    pub fn set_auto_heal_glyphs(&mut self, on: bool) {
        if self.auto_heal_glyphs != on {
            self.auto_heal_glyphs = on;
            self.cache.clear();
            self.reset_glyph_diagnostics();
        }
    }

    pub fn reset_glyph_diagnostics(&mut self) {
        self.healed_glyph_count = 0;
        self.healed_glyph_samples.clear();
        self.viewport_healed_count = 0;
        self.viewport_healed_samples.clear();
    }

    /// Starts a clean per-viewport glyph heal audit pass (prevents stale cross-site counts in Render Doctor!).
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

    /// Normalizes invisible format codepoints / typographic punctuation / emojis so `.notdef` `?` boxes NEVER appear.
    #[inline]
    fn normalize_char(ch: char) -> Option<char> {
        let cp = ch as u32;
        // Strip zero-width, BOM, soft hyphen, bidi controls, and emoji variation selectors cleanly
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

    fn rasterize_glyph(&mut self, kind: FontKind, eff_px: u16, ch: char) -> CachedGlyph {
        let font = self.font(kind);
        if font.lookup_glyph_index(ch) != 0 {
            let (metrics, bitmap) = font.rasterize(ch, eff_px as f32);
            return CachedGlyph { metrics, bitmap, healed_reason: None };
        }
        // Fallback 1: Plus Jakarta Sans (full Turkish + Latin-Ext + arrows; match Inter Regular weight on SansMedium!)
        let jakarta_fb = match kind {
            FontKind::SansSemiBold | FontKind::WebSansBold => &self.jakarta_semi,
            FontKind::SansMedium if self.family == FontFamily::Inter => &self.jakarta_reg,
            FontKind::SansMedium => &self.jakarta_med,
            FontKind::MonoRegular => &self.mono_reg,
            FontKind::MonoMedium => &self.mono_med,
            FontKind::SansRegular | FontKind::WebSansRegular => &self.jakarta_reg,
        };
        if jakarta_fb.lookup_glyph_index(ch) != 0 {
            let (metrics, bitmap) = jakarta_fb.rasterize(ch, eff_px as f32);
            return CachedGlyph { metrics, bitmap, healed_reason: None };
        }
        // Fallback 2: JetBrains Mono (1,372 glyphs — natively includes ✓, ✕, Cyrillic, Greek, math, arrows!)
        let mono_fb = if matches!(
            kind,
            FontKind::SansSemiBold | FontKind::WebSansBold | FontKind::SansMedium | FontKind::MonoMedium
        ) {
            &self.mono_med
        } else {
            &self.mono_reg
        };
        if mono_fb.lookup_glyph_index(ch) != 0 {
            let (metrics, bitmap) = mono_fb.rasterize(ch, eff_px as f32);
            self.record_healed_glyph(ch as u32, "JetBrainsMono fallback");
            return CachedGlyph { metrics, bitmap, healed_reason: Some("JetBrainsMono fallback") };
        }
        // Fallback 3: Auto-Heal unmapped symbols/emojis cleanly (NEVER draw ugly `.notdef` `?` boxes!)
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
                if self.mono_reg.lookup_glyph_index(rep) != 0 {
                    let (metrics, bitmap) = self.mono_reg.rasterize(rep, eff_px as f32);
                    return CachedGlyph { metrics, bitmap, healed_reason: Some(why) };
                }
                let (metrics, bitmap) = self.jakarta_reg.rasterize('·', eff_px as f32);
                return CachedGlyph { metrics, bitmap, healed_reason: Some(why) };
            }
            // Any remaining unknown script glyph -> subtle clean middle-dot rather than `.notdef` `?`
            self.record_healed_glyph(ch as u32, "Safe glyph heal");
            let (metrics, bitmap) = self.jakarta_reg.rasterize('·', eff_px as f32);
            return CachedGlyph { metrics, bitmap, healed_reason: Some("Safe glyph heal") };
        }
        let (metrics, bitmap) = self.font(kind).rasterize(ch, eff_px as f32);
        CachedGlyph { metrics, bitmap, healed_reason: None }
    }

    fn get_or_rasterize(&mut self, kind: FontKind, eff_px: u16, ch: char) -> &CachedGlyph {
        let key = (self.family, kind, eff_px, ch);
        if !self.cache.contains_key(&key) {
            let g = self.rasterize_glyph(kind, eff_px, ch);
            self.cache.insert(key, g);
        }
        self.cache.get(&key).expect("glyph cached")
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
            let raw_adv = self.get_or_rasterize(kind, eff_px, ch).metrics.advance_width;
            let adv = if ch == ' ' && !matches!(kind, FontKind::MonoRegular | FontKind::MonoMedium) {
                raw_adv.max((eff_px as f32) * 0.28)
            } else {
                raw_adv
            };
            w += adv;
            prev = Some(ch);
        }
        w.ceil().max(0.0) as i32
    }

    /// Draws crisp gamma-correct anti-aliased text where `y` is the top edge of the line box.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        fb: &mut [u8; FB_LEN],
        kind: FontKind,
        size_px: u16,
        x: i32,
        y: i32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        self.draw_clipped(fb, kind, size_px, x, y, WIDTH as i32, text, rgb, alpha);
    }

    /// Draws crisp gamma-correct anti-aliased text clipped strictly to `max_x` and active `clip_y`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_clipped(
        &mut self,
        fb: &mut [u8; FB_LEN],
        kind: FontKind,
        size_px: u16,
        x: i32,
        y: i32,
        max_x: i32,
        text: &str,
        rgb: u32,
        alpha: u8,
    ) {
        if alpha == 0 || text.is_empty() {
            return;
        }
        let eff_px = self.effective_px(kind, size_px);
        let sr = ((rgb >> 16) & 0xFF) as usize;
        let sg = ((rgb >> 8) & 0xFF) as usize;
        let sb = (rgb & 0xFF) as usize;

        // Precompute source linear channels + subtle stem-darkening factor for crisp small-size legibility
        let sl_r = self.lut.srgb_to_lin[sr] as u32;
        let sl_g = self.lut.srgb_to_lin[sg] as u32;
        let sl_b = self.lut.srgb_to_lin[sb] as u32;
        let is_light_ink = (sr * 77 + sg * 150 + sb * 29) > 135 * 256;

        // Real font ascent baseline (aligned cleanly to original line box height!)
        let ascent = self
            .font(kind)
            .horizontal_line_metrics(eff_px as f32)
            .map(|lm| lm.ascent)
            .unwrap_or((eff_px as f32) * 0.80);
        let baseline = y + (ascent * 0.94).round() as i32;
        let mut pen_x = x as f32;

        let cell_w = ((eff_px as f32) * 0.60).round().max(6.0) as i32;
        let cell_h = eff_px as i32;
        let y_min = self.clip_y_min;
        let y_max = self.clip_y_max;
        let mut prev_ch: Option<char> = None;

        for raw_ch in text.chars() {
            let Some(ch) = Self::normalize_char(raw_ch) else {
                continue;
            };
            let cp = ch as u32;
            if (0x2800..=0x28FF).contains(&cp) || (0x2500..=0x259F).contains(&cp) {
                let cx = pen_x.round() as i32;
                if cx >= max_x {
                    break;
                }
                draw_procedural_tui_glyph(
                    fb, cx, y, cell_w, cell_h, max_x, y_min, y_max, cp, sr as u32, sg as u32, sb as u32, alpha,
                );
                pen_x += cell_w as f32;
                prev_ch = None;
                continue;
            }
            if let Some(p) = prev_ch {
                pen_x += self.kern_pair(kind, eff_px, p, ch);
            }
            prev_ch = Some(ch);

            let key = (self.family, kind, eff_px, ch);
            if !self.cache.contains_key(&key) {
                let g = self.rasterize_glyph(kind, eff_px, ch);
                self.cache.insert(key, g);
            }
            if let Some(reason) = self.cache.get(&key).and_then(|g| g.healed_reason) {
                self.record_viewport_heal(ch as u32, reason);
            }
            let glyph = self.cache.get(&key).expect("glyph cached");
            let gx = pen_x.round() as i32 + glyph.metrics.xmin;
            let gy = baseline - (glyph.metrics.height as i32) - glyph.metrics.ymin;

            if gx >= max_x {
                break;
            }

            let gw = glyph.metrics.width;
            let gh = glyph.metrics.height;
            if gw > 0 && gh > 0 {
                let s2l = &self.lut.srgb_to_lin;
                let l2s = &self.lut.lin_to_srgb;
                for row in 0..gh {
                    let py = gy + row as i32;
                    if py < y_min || py >= y_max {
                        continue;
                    }
                    let row_off = row * gw;
                    let fb_row = (py as usize) * WIDTH * 4;
                    for col in 0..gw {
                        let px = gx + col as i32;
                        if px < 0 || px >= max_x || px >= WIDTH as i32 {
                            continue;
                        }
                        let raw_cov = glyph.bitmap[row_off + col] as u32;
                        if raw_cov == 0 {
                            continue;
                        }
                        // Subtle stem darkening (+9% mid-tone weight for dark-on-light, +6% for light-on-dark)
                        let boosted = if eff_px <= 16 {
                            let boost = if is_light_ink { 18u32 } else { 26u32 };
                            (raw_cov + ((255 - raw_cov) * raw_cov * boost) / (255 * 255)).min(255)
                        } else {
                            raw_cov
                        };
                        let a = (boosted * (alpha as u32)) / 255;
                        let inv = 255 - a;
                        let off = fb_row + (px as usize) * 4;
                        let dl_r = s2l[fb[off] as usize] as u32;
                        let dl_g = s2l[fb[off + 1] as usize] as u32;
                        let dl_b = s2l[fb[off + 2] as usize] as u32;
                        let out_r = ((sl_r * a + dl_r * inv) / 255).min(4095) as usize;
                        let out_g = ((sl_g * a + dl_g * inv) / 255).min(4095) as usize;
                        let out_b = ((sl_b * a + dl_b * inv) / 255).min(4095) as usize;
                        fb[off] = l2s[out_r];
                        fb[off + 1] = l2s[out_g];
                        fb[off + 2] = l2s[out_b];
                        fb[off + 3] = 255;
                    }
                }
            }
            let raw_adv = glyph.metrics.advance_width;
            pen_x += if ch == ' ' && !matches!(kind, FontKind::MonoRegular | FontKind::MonoMedium) {
                raw_adv.max((eff_px as f32) * 0.28)
            } else {
                raw_adv
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_px(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    max_x: i32,
    y_min: i32,
    y_max: i32,
    sr: u32,
    sg: u32,
    sb: u32,
    alpha: u32,
) {
    if x < 0 || x >= max_x || x >= WIDTH as i32 || y < y_min || y >= y_max || alpha == 0 {
        return;
    }
    let inv = 255 - alpha;
    let off = ((y as usize) * WIDTH + (x as usize)) * 4;
    fb[off] = ((sr * alpha + (fb[off] as u32) * inv) / 255) as u8;
    fb[off + 1] = ((sg * alpha + (fb[off + 1] as u32) * inv) / 255) as u8;
    fb[off + 2] = ((sb * alpha + (fb[off + 2] as u32) * inv) / 255) as u8;
    fb[off + 3] = 255;
}

#[allow(clippy::too_many_arguments)]
fn fill_tui_box(
    fb: &mut [u8; FB_LEN],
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
    for py in y0..y0 + h {
        for px in x0..x0 + w {
            blend_px(fb, px, py, max_x, y_min, y_max, sr, sg, sb, a);
        }
    }
}

/// Pixel-crisp procedural vector renderer for Unicode Braille Patterns (`U+2800`–`U+28FF`),
/// Box Drawing (`U+2500`–`U+257F`), and Block Elements (`U+2580`–`U+259F`) used by `btop`.
#[allow(clippy::too_many_arguments)]
fn draw_procedural_tui_glyph(
    fb: &mut [u8; FB_LEN],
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
                fill_tui_box(fb, cx + col * dx + 1, cy + row * dy + 1, dot_w, dot_h, max_x, y_min, y_max, sr, sg, sb, a);
            }
        }
        return;
    }

    if (0x2580..=0x259F).contains(&cp) {
        match cp {
            0x2580 => fill_tui_box(fb, cx, cy, cw, ch / 2, max_x, y_min, y_max, sr, sg, sb, a),
            0x2581..=0x2588 => {
                let frac = (cp - 0x2580) as i32;
                let bh = ((ch * frac) / 8).max(1);
                fill_tui_box(fb, cx, cy + ch - bh, cw, bh, max_x, y_min, y_max, sr, sg, sb, a);
            }
            0x2589..=0x258F => {
                let frac = (0x2590 - cp) as i32;
                let bw = ((cw * frac) / 8).max(1);
                fill_tui_box(fb, cx, cy, bw, ch, max_x, y_min, y_max, sr, sg, sb, a);
            }
            0x2591 => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, a / 4),
            0x2592 => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, a / 2),
            0x2593 => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, (a * 3) / 4),
            _ => fill_tui_box(fb, cx, cy, cw, ch, max_x, y_min, y_max, sr, sg, sb, a),
        }
        return;
    }

    let mx = cx + cw / 2;
    let my = cy + ch / 2;
    let (left, right, up, down) = match cp {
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
    if left {
        fill_tui_box(fb, cx, my, cw / 2 + 1, 1, max_x, y_min, y_max, sr, sg, sb, a);
    }
    if right {
        fill_tui_box(fb, mx, my, cw - cw / 2, 1, max_x, y_min, y_max, sr, sg, sb, a);
    }
    if up {
        fill_tui_box(fb, mx, cy, 1, ch / 2 + 1, max_x, y_min, y_max, sr, sg, sb, a);
    }
    if down {
        fill_tui_box(fb, mx, my, 1, ch - ch / 2, max_x, y_min, y_max, sr, sg, sb, a);
    }
}
