// SPDX-License-Identifier: GPL-3.0-only

//! Anti-aliased TrueType vector font rasterizer & glyph cache powered by `fontdue`,
//! embedding open-licensed Inter (UI sans-serif) and IBM Plex Mono (terminal & metrics).

use std::collections::HashMap;

use fontdue::{Font, FontSettings, Metrics};

use crate::gfx::{FB_LEN, HEIGHT, WIDTH};

static INTER_REG: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
static INTER_SEMI: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
static MONO_REG: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf");
static MONO_MED: &[u8] = include_bytes!("../assets/fonts/IBMPlexMono-Medium.ttf");

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontKind {
    SansRegular,
    SansSemiBold,
    MonoRegular,
    MonoMedium,
}

struct CachedGlyph {
    metrics: Metrics,
    bitmap: Vec<u8>,
}

pub struct TextEngine {
    sans_reg: Font,
    sans_semi: Font,
    mono_reg: Font,
    mono_med: Font,
    cache: HashMap<(FontKind, u16, char), CachedGlyph>,
}

impl TextEngine {
    pub fn new() -> Self {
        let settings = FontSettings {
            scale: 40.0,
            ..FontSettings::default()
        };
        Self {
            sans_reg: Font::from_bytes(INTER_REG, settings).expect("Inter Regular TTF"),
            sans_semi: Font::from_bytes(INTER_SEMI, settings).expect("Inter SemiBold TTF"),
            mono_reg: Font::from_bytes(MONO_REG, settings).expect("IBM Plex Mono Regular TTF"),
            mono_med: Font::from_bytes(MONO_MED, settings).expect("IBM Plex Mono Medium TTF"),
            cache: HashMap::with_capacity(512),
        }
    }

    fn font(&self, kind: FontKind) -> &Font {
        match kind {
            FontKind::SansRegular => &self.sans_reg,
            FontKind::SansSemiBold => &self.sans_semi,
            FontKind::MonoRegular => &self.mono_reg,
            FontKind::MonoMedium => &self.mono_med,
        }
    }

    fn rasterize_glyph(&self, kind: FontKind, size_px: u16, ch: char) -> CachedGlyph {
        let font = self.font(kind);
        if font.lookup_glyph_index(ch) != 0 {
            let (metrics, bitmap) = font.rasterize(ch, size_px as f32);
            return CachedGlyph { metrics, bitmap };
        }
        // Synthesize crisp native diacritics for Turkish & Latin Extended letters missing from subset TTF!
        let synth = match ch {
            'ğ' => Some(('g', 1u8)), // 1 = breve above
            'Ğ' => Some(('G', 1u8)),
            'ş' => Some(('s', 2u8)), // 2 = cedilla below
            'Ş' => Some(('S', 2u8)),
            'ç' => Some(('c', 2u8)),
            'Ç' => Some(('C', 2u8)),
            'ı' => Some(('i', 3u8)), // 3 = dotless i
            'İ' => Some(('I', 4u8)), // 4 = dot above
            'ö' => Some(('o', 5u8)), // 5 = diaeresis/umlaut
            'Ö' => Some(('O', 5u8)),
            'ü' => Some(('u', 5u8)),
            'Ü' => Some(('U', 5u8)),
            'â' => Some(('a', 6u8)), // 6 = circumflex
            'Â' => Some(('A', 6u8)),
            'î' => Some(('i', 6u8)),
            'û' => Some(('u', 6u8)),
            _ => None,
        };
        let Some((base, mark)) = synth else {
            let (metrics, bitmap) = font.rasterize(ch, size_px as f32);
            return CachedGlyph { metrics, bitmap };
        };
        let (mut m, mut bm) = font.rasterize(base, size_px as f32);
        let bw = m.width;
        let bh = m.height;
        if bw == 0 || bh == 0 {
            return CachedGlyph { metrics: m, bitmap: bm };
        }
        match mark {
            3 => {
                // Dotless `ı`: strip the top dot rows of lowercase `i` cleanly
                let cut = ((bh as f32) * 0.34).ceil() as usize;
                for row in 0..cut.min(bh) {
                    for col in 0..bw {
                        bm[row * bw + col] = 0;
                    }
                }
                CachedGlyph { metrics: m, bitmap: bm }
            }
            1 | 4 | 5 | 6 => {
                // Diacritic above base glyph: prepend `pad_top` rows cleanly
                let pad_top = ((size_px as f32) * 0.28).ceil().clamp(3.0, 7.0) as usize;
                let nh = bh + pad_top;
                let mut out = vec![0u8; bw * nh];
                out[pad_top * bw..].copy_from_slice(&bm);
                let cx = bw / 2;
                let set_px = |buf: &mut [u8], x: usize, y: usize, v: u8| {
                    if x < bw && y < nh {
                        let idx = y * bw + x;
                        buf[idx] = buf[idx].max(v);
                    }
                };
                match mark {
                    1 => {
                        // Crisp curved breve (`˘`) for `ğ` / `Ğ`
                        let y_bot = pad_top.saturating_sub(2);
                        let y_top = y_bot.saturating_sub(1);
                        set_px(&mut out, cx, y_bot, 240);
                        if cx > 0 {
                            set_px(&mut out, cx - 1, y_bot, 225);
                        }
                        if cx + 1 < bw {
                            set_px(&mut out, cx + 1, y_bot, 225);
                        }
                        if cx >= 2 {
                            set_px(&mut out, cx - 2, y_top, 215);
                        }
                        if cx + 2 < bw {
                            set_px(&mut out, cx + 2, y_top, 215);
                        }
                    }
                    4 => {
                        // Crisp dot above for `İ`
                        let dy = pad_top.saturating_sub(2);
                        set_px(&mut out, cx, dy, 245);
                        if cx > 0 {
                            set_px(&mut out, cx - 1, dy, 160);
                        }
                        if dy > 0 {
                            set_px(&mut out, cx, dy - 1, 210);
                        }
                    }
                    5 => {
                        // Crisp diaeresis (`¨`) for `ö`/`ü`
                        let dy = pad_top.saturating_sub(2);
                        let lx = cx.saturating_sub(2);
                        let rx = (cx + 1).min(bw.saturating_sub(1));
                        set_px(&mut out, lx, dy, 240);
                        set_px(&mut out, rx, dy, 240);
                        if dy > 0 {
                            set_px(&mut out, lx, dy - 1, 180);
                            set_px(&mut out, rx, dy - 1, 180);
                        }
                    }
                    _ => {
                        // Circumflex (`^`)
                        let yb = pad_top.saturating_sub(2);
                        let yt = yb.saturating_sub(1);
                        set_px(&mut out, cx, yt, 240);
                        if cx > 0 {
                            set_px(&mut out, cx - 1, yb, 220);
                        }
                        if cx + 1 < bw {
                            set_px(&mut out, cx + 1, yb, 220);
                        }
                    }
                }
                m.height = nh;
                CachedGlyph { metrics: m, bitmap: out }
            }
            2 => {
                // Crisp cedilla below (`¸`) for `ş`/`Ş`/`ç`/`Ç`
                let pad_bot = ((size_px as f32) * 0.24).ceil().clamp(3.0, 5.0) as usize;
                let nh = bh + pad_bot;
                let mut out = vec![0u8; bw * nh];
                out[..bh * bw].copy_from_slice(&bm);
                let cx = bw / 2;
                let y0 = bh;
                let set_px = |buf: &mut [u8], x: usize, y: usize, v: u8| {
                    if x < bw && y < nh {
                        let idx = y * bw + x;
                        buf[idx] = buf[idx].max(v);
                    }
                };
                set_px(&mut out, cx, y0, 225);
                if y0 + 1 < nh {
                    set_px(&mut out, cx, y0 + 1, 235);
                    if cx + 1 < bw {
                        set_px(&mut out, cx + 1, y0 + 1, 210);
                    }
                }
                if y0 + 2 < nh {
                    set_px(&mut out, cx, y0 + 2, 230);
                    if cx > 0 {
                        set_px(&mut out, cx - 1, y0 + 2, 190);
                    }
                }
                m.height = nh;
                m.ymin -= pad_bot as i32;
                CachedGlyph { metrics: m, bitmap: out }
            }
            _ => CachedGlyph { metrics: m, bitmap: bm },
        }
    }

    fn get_or_rasterize(&mut self, kind: FontKind, size_px: u16, ch: char) -> &CachedGlyph {
        let key = (kind, size_px, ch);
        if !self.cache.contains_key(&key) {
            let g = self.rasterize_glyph(kind, size_px, ch);
            self.cache.insert(key, g);
        }
        self.cache.get(&key).expect("glyph cached")
    }

    pub fn measure(&mut self, kind: FontKind, size_px: u16, text: &str) -> i32 {
        let mut w = 0.0f32;
        for ch in text.chars() {
            let g = self.get_or_rasterize(kind, size_px, ch);
            w += g.metrics.advance_width;
        }
        w.ceil() as i32
    }

    /// Draws anti-aliased text where `y` is the top edge of the line box.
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

    /// Draws anti-aliased text clipped strictly to `max_x` (prevents overflow outside cards/windows).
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
        let sr = (rgb >> 16) & 0xFF;
        let sg = (rgb >> 8) & 0xFF;
        let sb = rgb & 0xFF;
        let baseline = y + ((size_px as f32) * 0.80) as i32;
        let mut pen_x = x as f32;

        let cell_w = ((size_px as f32) * 0.60).round().max(6.0) as i32;
        let cell_h = size_px as i32;

        for ch in text.chars() {
            let cp = ch as u32;
            if (0x2800..=0x28FF).contains(&cp)
                || (0x2500..=0x259F).contains(&cp)
            {
                let cx = pen_x.round() as i32;
                if cx >= max_x {
                    break;
                }
                draw_procedural_tui_glyph(
                    fb, cx, y, cell_w, cell_h, max_x, cp, sr, sg, sb, alpha,
                );
                pen_x += cell_w as f32;
                continue;
            }
            let key = (kind, size_px, ch);
            if !self.cache.contains_key(&key) {
                let g = self.rasterize_glyph(kind, size_px, ch);
                self.cache.insert(key, g);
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
                for row in 0..gh {
                    let py = gy + row as i32;
                    if py < 0 || py >= HEIGHT as i32 {
                        continue;
                    }
                    let row_off = row * gw;
                    let fb_row = (py as usize) * WIDTH * 4;
                    for col in 0..gw {
                        let px = gx + col as i32;
                        if px < 0 || px >= max_x || px >= WIDTH as i32 {
                            continue;
                        }
                        let cov = glyph.bitmap[row_off + col] as u32;
                        if cov == 0 {
                            continue;
                        }
                        let a = (cov * (alpha as u32)) / 255;
                        let inv = 255 - a;
                        let off = fb_row + (px as usize) * 4;
                        fb[off] = ((sr * a + (fb[off] as u32) * inv) / 255) as u8;
                        fb[off + 1] = ((sg * a + (fb[off + 1] as u32) * inv) / 255) as u8;
                        fb[off + 2] = ((sb * a + (fb[off + 2] as u32) * inv) / 255) as u8;
                        fb[off + 3] = 255;
                    }
                }
            }
            pen_x += glyph.metrics.advance_width;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn blend_px(fb: &mut [u8; FB_LEN], x: i32, y: i32, max_x: i32, sr: u32, sg: u32, sb: u32, alpha: u32) {
    if x < 0 || x >= max_x || x >= WIDTH as i32 || y < 0 || y >= HEIGHT as i32 || alpha == 0 {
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
fn fill_tui_box(fb: &mut [u8; FB_LEN], x0: i32, y0: i32, w: i32, h: i32, max_x: i32, sr: u32, sg: u32, sb: u32, a: u32) {
    for py in y0..y0 + h {
        for px in x0..x0 + w {
            blend_px(fb, px, py, max_x, sr, sg, sb, a);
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
    cp: u32,
    sr: u32,
    sg: u32,
    sb: u32,
    alpha: u8,
) {
    let a = alpha as u32;
    // 1. Unicode Braille Patterns U+2800..=U+28FF (exact 2x4 dot bitmask)
    if (0x2800..=0x28FF).contains(&cp) {
        let bits = (cp - 0x2800) as u8;
        let dx = (cw / 2).max(2);
        let dy = (ch / 4).max(2);
        let dot_w = (dx - 1).max(2);
        let dot_h = (dy - 1).max(2);
        // Standard Unicode Braille dot indices:
        // col 0: bits 0,1,2,6 | col 1: bits 3,4,5,7
        const MAP: [(u8, i32, i32); 8] = [
            (0x01, 0, 0), (0x02, 0, 1), (0x04, 0, 2), (0x40, 0, 3),
            (0x08, 1, 0), (0x10, 1, 1), (0x20, 1, 2), (0x80, 1, 3),
        ];
        for (mask, col, row) in MAP {
            if (bits & mask) != 0 {
                fill_tui_box(fb, cx + col * dx + 1, cy + row * dy + 1, dot_w, dot_h, max_x, sr, sg, sb, a);
            }
        }
        return;
    }

    // 2. Block Elements U+2580..=U+259F
    if (0x2580..=0x259F).contains(&cp) {
        match cp {
            0x2580 => fill_tui_box(fb, cx, cy, cw, ch / 2, max_x, sr, sg, sb, a), // ▀
            0x2581..=0x2588 => {
                let frac = (cp - 0x2580) as i32; // 1..=8
                let bh = ((ch * frac) / 8).max(1);
                fill_tui_box(fb, cx, cy + ch - bh, cw, bh, max_x, sr, sg, sb, a);
            }
            0x2589..=0x258F => {
                let frac = (0x2590 - cp) as i32; // 7..=1
                let bw = ((cw * frac) / 8).max(1);
                fill_tui_box(fb, cx, cy, bw, ch, max_x, sr, sg, sb, a);
            }
            0x2591 => fill_tui_box(fb, cx, cy, cw, ch, max_x, sr, sg, sb, a / 4), // ░
            0x2592 => fill_tui_box(fb, cx, cy, cw, ch, max_x, sr, sg, sb, a / 2), // ▒
            0x2593 => fill_tui_box(fb, cx, cy, cw, ch, max_x, sr, sg, sb, (a * 3) / 4), // ▓
            _ => fill_tui_box(fb, cx, cy, cw, ch, max_x, sr, sg, sb, a),
        }
        return;
    }

    // 3. Box Drawing U+2500..=U+257F (seamless cell-edge strokes)
    let mx = cx + cw / 2;
    let my = cy + ch / 2;
    let (left, right, up, down) = match cp {
        0x2500 | 0x2501 | 0x2550 => (true, true, false, false), // ─ ━ ═
        0x2502 | 0x2503 | 0x2551 => (false, false, true, true), // │ ┃ ║
        0x250C | 0x250F | 0x2554 | 0x256D => (false, true, false, true), // ┌ ┏ ╔ ╭
        0x2510 | 0x2513 | 0x2557 | 0x256E => (true, false, false, true), // ┐ ┓ ╗ ╮
        0x2514 | 0x2517 | 0x255A | 0x2570 => (false, true, true, false), // └ ┗ ╚ ╰
        0x2518 | 0x251B | 0x255D | 0x256F => (true, false, true, false), // ┘ ┛ ╝ ╯
        0x251C | 0x2523 | 0x2560 => (false, true, true, true), // ├ ┣ ╠
        0x2524 | 0x252B | 0x2563 => (true, false, true, true), // ┤ ┫ ╣
        0x252C | 0x2533 | 0x2566 => (true, true, false, true), // ┬ ┳ ╦
        0x2534 | 0x253B | 0x2569 => (true, true, true, false), // ┴ ┻ ╩
        0x253C | 0x254B | 0x256C => (true, true, true, true),  // ┼ ╋ ╬
        _ => (true, true, false, false),
    };
    if left {
        fill_tui_box(fb, cx, my, cw / 2 + 1, 1, max_x, sr, sg, sb, a);
    }
    if right {
        fill_tui_box(fb, mx, my, cw - cw / 2, 1, max_x, sr, sg, sb, a);
    }
    if up {
        fill_tui_box(fb, mx, cy, 1, ch / 2 + 1, max_x, sr, sg, sb, a);
    }
    if down {
        fill_tui_box(fb, mx, my, 1, ch - ch / 2, max_x, sr, sg, sb, a);
    }
}
