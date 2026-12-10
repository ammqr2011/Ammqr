// SPDX-License-Identifier: GPL-3.0-only

//! macOS Sequoia Dark Vibrancy Glass & Anti-Aliased SDF Graphics Primitives (`1280x720` HD).
//!
//! Precomputes a genuine dual-pass blurred backdrop (`blur_bg`) from the live
//! obsidian-gold silk wallpaper so every frosted window, `Vault` vibrancy sidebar,
//! `Pulse` palette, and floating `Deck` dock composites true backdrop glass at 60 FPS!

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
pub const FB_LEN: usize = WIDTH * HEIGHT * 4;

/// 27 sculpted 64x64 RGBA app icons packed into a `576x192` (`9x3`) sprite atlas:
/// `[0..6: Core 6 Apps, 6: Atrium Launcher, 7..27: 20 Sovereign First-Party Apps]`.
pub const ICON_TILE: usize = 64;
pub const ICON_COLS: usize = 9;
pub const ICON_ROWS: usize = 3;
pub const ICON_COUNT: usize = ICON_COLS * ICON_ROWS;
pub const ICON_ATLAS_W: usize = ICON_TILE * ICON_COLS;
pub const ICON_ATLAS_H: usize = ICON_TILE * ICON_ROWS;
pub const ICON_ATLAS_LEN: usize = ICON_ATLAS_W * ICON_ATLAS_H * 4;

/// Analytical serene macOS Sequoia / Windows 11 Fluent Midnight Slate & Cobalt-Silver Silk wallpaper.
#[allow(dead_code)]
pub fn synthesize_silk_wallpaper(dst: &mut [u8; FB_LEN]) {
    let mut x_sin = [0.0f32; WIDTH];
    let mut x_cos = [0.0f32; WIDTH];
    for x in 0..WIDTH {
        let xf = (x as f32) / (WIDTH as f32);
        x_sin[x] = (xf * 4.4 - 0.6).sin();
        x_cos[x] = (xf * 2.8 + 0.9).cos();
    }

    for y in 0..HEIGHT {
        let yf = (y as f32) / (HEIGHT as f32);
        let row_off = y * WIDTH * 4;
        for x in 0..WIDTH {
            let xf = (x as f32) / (WIDTH as f32);
            // Calm sweeping dark-slate & midnight-sapphire Fluent Bloom ribbons
            let wave1 = 0.54 + 0.18 * x_sin[x] - 0.10 * xf;
            let wave2 = 0.30 - 0.14 * x_cos[x] + 0.14 * xf;

            let d1 = (yf - wave1).abs();
            let d2 = (yf - wave2).abs();

            let fold1 = (1.0 - (d1 * 3.0).min(1.0)).powi(2);
            let fold2 = (1.0 - (d2 * 2.6).min(1.0)).powi(2);
            let bloom = (1.0 - (((xf - 0.52).powi(2) * 1.4 + (yf - 0.44).powi(2) * 1.8).sqrt() * 1.35).min(1.0)).powi(2);
            let sheen = (1.0 - (d1 * 9.5).min(1.0)).powi(3) * 0.42;

            let r = (12.0 + fold2 * 16.0 + fold1 * 18.0 + bloom * 18.0 + sheen * 44.0).clamp(0.0, 255.0) as u8;
            let g = (13.0 + fold2 * 19.0 + fold1 * 24.0 + bloom * 28.0 + sheen * 64.0).clamp(0.0, 255.0) as u8;
            let b = (18.0 + fold2 * 28.0 + fold1 * 42.0 + bloom * 56.0 + sheen * 102.0).clamp(0.0, 255.0) as u8;

            let off = row_off + x * 4;
            dst[off] = r;
            dst[off + 1] = g;
            dst[off + 2] = b;
            dst[off + 3] = 255;
        }
    }
}

/// Computes a smooth 2-pass separable box blur (radius 12) for real backdrop vibrancy glass.
pub fn compute_blurred_backdrop(src: &[u8; FB_LEN], dst: &mut [u8; FB_LEN]) {
    const R: usize = 12;
    const WIN: u32 = (2 * R + 1) as u32;
    let mut tmp = vec![0u8; FB_LEN];

    // Horizontal pass
    for y in 0..HEIGHT {
        let row = y * WIDTH * 4;
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        for dx in 0..=R {
            let off = row + dx * 4;
            let weight = if dx == 0 { (R + 1) as u32 } else { 1 };
            sr += (src[off] as u32) * weight;
            sg += (src[off + 1] as u32) * weight;
            sb += (src[off + 2] as u32) * weight;
        }
        for x in 0..WIDTH {
            let out = row + x * 4;
            tmp[out] = (sr / WIN) as u8;
            tmp[out + 1] = (sg / WIN) as u8;
            tmp[out + 2] = (sb / WIN) as u8;
            tmp[out + 3] = 255;

            let left_x = x.saturating_sub(R);
            let right_x = (x + R + 1).min(WIDTH - 1);
            let lo = row + left_x * 4;
            let ro = row + right_x * 4;
            sr = (sr + (src[ro] as u32)).saturating_sub(src[lo] as u32);
            sg = (sg + (src[ro + 1] as u32)).saturating_sub(src[lo + 1] as u32);
            sb = (sb + (src[ro + 2] as u32)).saturating_sub(src[lo + 2] as u32);
        }
    }

    // Vertical pass
    for x in 0..WIDTH {
        let col = x * 4;
        let mut sr = 0u32;
        let mut sg = 0u32;
        let mut sb = 0u32;
        for dy in 0..=R {
            let off = dy * WIDTH * 4 + col;
            let weight = if dy == 0 { (R + 1) as u32 } else { 1 };
            sr += (tmp[off] as u32) * weight;
            sg += (tmp[off + 1] as u32) * weight;
            sb += (tmp[off + 2] as u32) * weight;
        }
        for y in 0..HEIGHT {
            let out = y * WIDTH * 4 + col;
            dst[out] = (sr / WIN) as u8;
            dst[out + 1] = (sg / WIN) as u8;
            dst[out + 2] = (sb / WIN) as u8;
            dst[out + 3] = 255;

            let top_y = y.saturating_sub(R);
            let bot_y = (y + R + 1).min(HEIGHT - 1);
            let to = top_y * WIDTH * 4 + col;
            let bo = bot_y * WIDTH * 4 + col;
            sr = (sr + (tmp[bo] as u32)).saturating_sub(tmp[to] as u32);
            sg = (sg + (tmp[bo + 1] as u32)).saturating_sub(tmp[to + 1] as u32);
            sb = (sb + (tmp[bo + 2] as u32)).saturating_sub(tmp[to + 2] as u32);
        }
    }
}

/// Signed distance to a rounded rectangle centered at `(cx, cy)` with half-extents `(hx, hy)` and corner radius `r`.
#[inline]
fn rounded_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn blend_px(fb: &mut [u8; FB_LEN], off: usize, sr: u32, sg: u32, sb: u32, alpha: u32) {
    if alpha == 0 {
        return;
    }
    if alpha >= 255 {
        fb[off] = sr as u8;
        fb[off + 1] = sg as u8;
        fb[off + 2] = sb as u8;
        fb[off + 3] = 255;
        return;
    }
    let inv = 255 - alpha;
    fb[off] = ((sr * alpha + (fb[off] as u32) * inv) / 255) as u8;
    fb[off + 1] = ((sg * alpha + (fb[off + 1] as u32) * inv) / 255) as u8;
    fb[off + 2] = ((sb * alpha + (fb[off + 2] as u32) * inv) / 255) as u8;
    fb[off + 3] = 255;
}

pub fn fill_rect_alpha(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, h: i32, rgb: u32, alpha: u8) {
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let a = alpha as u32;
    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;
    for py in y0..y1 {
        let row = py * WIDTH * 4;
        for px in x0..x1 {
            blend_px(fb, row + px * 4, sr, sg, sb, a);
        }
    }
}

/// Draws a soft multi-step ambient drop shadow beneath a floating rounded surface.
pub fn draw_soft_shadow(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, h: i32, radius: f32) {
    let spread = 24i32;
    let sy = y + 12;
    let x0 = (x - spread).max(0) as usize;
    let y0 = (sy - spread).max(0) as usize;
    let x1 = (x + w + spread).min(WIDTH as i32).max(0) as usize;
    let y1 = (sy + h + spread).min(HEIGHT as i32).max(0) as usize;

    let cx = x as f32 + w as f32 * 0.5;
    let cy = sy as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;

    let ix0 = (x + 14).max(0) as usize;
    let iy0 = (y + 14).max(0) as usize;
    let ix1 = (x + w - 14).max(0) as usize;
    let iy1 = (y + h - 14).max(0) as usize;

    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        let in_y = py >= iy0 && py < iy1;
        for px in x0..x1 {
            if in_y && px >= ix0 && px < ix1 {
                continue;
            }
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, radius);
            if d < 24.0 {
                let norm = (1.0 - (d.max(0.0) / 24.0)).powi(2);
                let a = (norm * 135.0) as u32;
                if a > 0 {
                    let off = row + px * 4;
                    let inv = 255 - a;
                    fb[off] = ((fb[off] as u32 * inv) / 255) as u8;
                    fb[off + 1] = ((fb[off + 1] as u32 * inv) / 255) as u8;
                    fb[off + 2] = ((fb[off + 2] as u32 * inv) / 255) as u8;
                }
            }
        }
    }
}

/// Draws a compact calibrated drop shadow beneath small floating pills, tooltips & widgets.
#[allow(clippy::too_many_arguments)]
pub fn draw_subtle_shadow(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    spread: i32,
    dy: i32,
    max_alpha: f32,
) {
    let sp = spread.max(2);
    let sy = y + dy;
    let x0 = (x - sp).max(0) as usize;
    let y0 = (sy - sp).max(0) as usize;
    let x1 = (x + w + sp).min(WIDTH as i32).max(0) as usize;
    let y1 = (sy + h + sp).min(HEIGHT as i32).max(0) as usize;

    let cx = x as f32 + w as f32 * 0.5;
    let cy = sy as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let sp_f = sp as f32;

    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        for px in x0..x1 {
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, radius);
            if d < sp_f {
                let norm = (1.0 - (d.max(0.0) / sp_f)).powi(2);
                let a = (norm * max_alpha) as u32;
                if a > 0 {
                    let off = row + px * 4;
                    let inv = 255 - a.min(255);
                    fb[off] = ((fb[off] as u32 * inv) / 255) as u8;
                    fb[off + 1] = ((fb[off + 1] as u32 * inv) / 255) as u8;
                    fb[off + 2] = ((fb[off + 2] as u32 * inv) / 255) as u8;
                }
            }
        }
    }
}

/// Canonical OS tactile slider (`8px` recessed track + inner rim + glossed accent fill + shadowed elevated white thumb with accent pip).
#[allow(clippy::too_many_arguments)]
pub fn draw_tactile_slider(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    pct: f32,
    y0: i32,
    y1: i32,
    control_track: u32,
    card_border: u32,
    accent: u32,
    is_light: bool,
) {
    if y + 20 <= y0 || y >= y1 {
        return;
    }
    let p = pct.clamp(0.0, 1.0);
    fill_rounded_rect_y_clip(fb, x, y + 5, w, 8, 4.0, control_track, 255, y0, y1);
    draw_rounded_border_y_clip(
        fb,
        x,
        y + 5,
        w,
        8,
        4.0,
        if is_light { 0x94A3B8 } else { card_border },
        if is_light { 165 } else { 48 },
        y0,
        y1,
    );
    let kx = x + 9 + (((w - 18).max(1) as f32) * p).round() as i32;
    if p > 0.004 {
        let fw = (kx - x + 2).clamp(8, w);
        fill_rounded_rect_y_clip(fb, x, y + 5, fw, 8, 4.0, accent, 255, y0, y1);
        if fw > 12 && y + 6 >= y0 && y + 6 < y1 {
            fill_rect_alpha(fb, x + 4, y + 6, (fw - 8).max(1), 1, 0xFFFFFF, 52);
        }
    }
    let kxf = kx as f32;
    let kyf = (y + 9) as f32;
    fill_aa_circle_y_clip(fb, kxf, kyf + 1.2, 9.3, 0x000000, if is_light { 46 } else { 96 }, y0, y1);
    fill_aa_circle_y_clip(fb, kxf, kyf, 8.8, if is_light { 0x94A3B8 } else { 0x090D16 }, 175, y0, y1);
    fill_aa_circle_y_clip(fb, kxf, kyf, 7.9, 0xFFFFFF, 255, y0, y1);
    fill_aa_circle_y_clip(fb, kxf, kyf, 2.8, if p > 0.004 { accent } else { 0x94A3B8 }, 238, y0, y1);
}

#[inline]
pub fn slider_pct_for_track(lx: i32, track_x: i32, track_w: i32) -> f32 {
    let eff_w = (track_w - 18).max(1) as f32;
    (((lx - (track_x + 9)) as f32) / eff_w).clamp(0.0, 1.0)
}

/// Draws an anti-aliased rounded rectangle filled with `rgb` at `alpha`.
#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_rect(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    rgb: u32,
    alpha: u8,
) {
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let base_a = alpha as f32;

    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;

    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);

    let pad = (r.ceil() as usize) + 2;
    let ix0 = x0.saturating_add(pad).min(x1);
    let ix1 = x1.saturating_sub(pad).max(ix0);
    let iy0 = y0.saturating_add(pad).min(y1);
    let iy1 = y1.saturating_sub(pad).max(iy0);

    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        let in_y = py >= iy0 && py < iy1;
        for px in x0..x1 {
            if in_y && px >= ix0 && px < ix1 {
                blend_px(fb, row + px * 4, sr, sg, sb, alpha as u32);
                continue;
            }
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let a = (cov * base_a) as u32;
                blend_px(fb, row + px * 4, sr, sg, sb, a);
            }
        }
    }
}

/// Stack-allocated backdrop snapshot for the bottom-left and bottom-right rounded corner patches
/// of a window (`24×24` max corner radius). Restoring after drawing full-bleed canvases guarantees
/// ZERO square 90° pixel bleed outside rounded window frames (e.g. Atlas viewport & DevTools!).
pub struct BottomCornerBackdrop {
    wx: i32,
    wy: i32,
    ww: i32,
    wh: i32,
    rad: f32,
    patch: usize,
    bl: [u8; 24 * 24 * 4],
    br: [u8; 24 * 24 * 4],
}

impl BottomCornerBackdrop {
    pub fn capture(fb: &[u8; FB_LEN], wx: i32, wy: i32, ww: i32, wh: i32, radius: f32) -> Self {
        let patch = ((radius.ceil() as usize) + 2).min(24);
        let mut bl = [0u8; 24 * 24 * 4];
        let mut br = [0u8; 24 * 24 * 4];
        let y0 = wy + wh - (patch as i32);
        let rx0 = wx + ww - (patch as i32);
        for row in 0..patch {
            let py = y0 + (row as i32);
            if py < 0 || py >= HEIGHT as i32 {
                continue;
            }
            let fb_row = (py as usize) * WIDTH * 4;
            for col in 0..patch {
                let lpx = wx + (col as i32);
                if lpx >= 0 && lpx < WIDTH as i32 {
                    let s = fb_row + (lpx as usize) * 4;
                    let d = (row * 24 + col) * 4;
                    bl[d..d + 4].copy_from_slice(&fb[s..s + 4]);
                }
                let rpx = rx0 + (col as i32);
                if rpx >= 0 && rpx < WIDTH as i32 {
                    let s = fb_row + (rpx as usize) * 4;
                    let d = (row * 24 + col) * 4;
                    br[d..d + 4].copy_from_slice(&fb[s..s + 4]);
                }
            }
        }
        Self { wx, wy, ww, wh, rad: radius.clamp(0.0, 22.0), patch, bl, br }
    }

    pub fn restore_mask(&self, fb: &mut [u8; FB_LEN]) {
        if self.rad < 0.5 {
            return;
        }
        let cx = self.wx as f32 + self.ww as f32 * 0.5;
        let cy = self.wy as f32 + self.wh as f32 * 0.5;
        let hx = self.ww as f32 * 0.5;
        let hy = self.wh as f32 * 0.5;
        let r = self.rad.min(hx).min(hy);
        let y0 = self.wy + self.wh - (self.patch as i32);
        let rx0 = self.wx + self.ww - (self.patch as i32);
        for row in 0..self.patch {
            let py = y0 + (row as i32);
            if py < 0 || py >= HEIGHT as i32 {
                continue;
            }
            let pf_y = py as f32 + 0.5;
            let fb_row = (py as usize) * WIDTH * 4;
            for col in 0..self.patch {
                for &(px, is_left) in &[(self.wx + (col as i32), true), (rx0 + (col as i32), false)] {
                    if px < 0 || px >= WIDTH as i32 {
                        continue;
                    }
                    let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
                    if d > -0.5 {
                        let cov_in = (0.5 - d).clamp(0.0, 1.0);
                        let bg_a = ((1.0 - cov_in) * 255.0) as u32;
                        if bg_a > 0 {
                            let s = (row * 24 + col) * 4;
                            let src = if is_left { &self.bl[s..s + 4] } else { &self.br[s..s + 4] };
                            let off = fb_row + (px as usize) * 4;
                            if bg_a >= 254 {
                                fb[off..off + 4].copy_from_slice(src);
                            } else {
                                let inv = 255 - bg_a;
                                fb[off] = ((src[0] as u32 * bg_a + fb[off] as u32 * inv) / 255) as u8;
                                fb[off + 1] = ((src[1] as u32 * bg_a + fb[off + 1] as u32 * inv) / 255) as u8;
                                fb[off + 2] = ((src[2] as u32 * bg_a + fb[off + 2] as u32 * inv) / 255) as u8;
                                fb[off + 3] = 255;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Draws a single-pass rectangle with square top corners and anti-aliased bottom rounded corners.
/// Prevents double-alpha seam bands when filling full-bleed canvases below a header bar (e.g. Terminal).
#[allow(clippy::too_many_arguments)]
pub fn fill_bottom_rounded_rect(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    rgb: u32,
    alpha: u8,
) {
    if w <= 0 || h <= 0 || alpha == 0 {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let base_a = alpha as f32;

    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;

    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.max(0.0).min(hx).min(hy);
    let corner_y_start = ((y + h) as f32 - r - 2.0).max(y as f32) as usize;

    for py in y0..y1 {
        let row = py * WIDTH * 4;
        if py < corner_y_start || r < 0.5 {
            for px in x0..x1 {
                blend_px(fb, row + px * 4, sr, sg, sb, alpha as u32);
            }
            continue;
        }
        let pf_y = py as f32 + 0.5;
        for px in x0..x1 {
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let a = (cov * base_a) as u32;
                blend_px(fb, row + px * 4, sr, sg, sb, a);
            }
        }
    }
}

/// Draws a genuine frosted glass rounded surface (`Slate × Canvas × Forest × HitOS`):
/// composites the pre-blurred backdrop with the caller's exact semantic `tint_rgb` and `tint_alpha`,
/// subtle vertical sheen + ordered 2x2 Bayer dithering + crisp `1px` specular top hairline.
#[allow(clippy::too_many_arguments)]
pub fn fill_vibrancy_glass(
    fb: &mut [u8; FB_LEN],
    blur_bg: &[u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    tint_rgb: u32,
    tint_alpha: u8,
    rim_rgb: u32,
    rim_alpha: u8,
) {
    let raw_r = ((tint_rgb >> 16) & 0xFF) as i32;
    let raw_g = ((tint_rgb >> 8) & 0xFF) as i32;
    let raw_b = (tint_rgb & 0xFF) as i32;
    let is_light_tint = (raw_r + raw_g + raw_b) > 380;
    // Ultra-subtle ambient glass gradient (top slightly brighter for natural skylight refraction)
    let (top_r, top_g, top_b, bot_r, bot_g, bot_b) = if is_light_tint {
        (
            (raw_r + 4).min(255),
            (raw_g + 4).min(255),
            (raw_b + 4).min(255),
            (raw_r - 6).max(0),
            (raw_g - 5).max(0),
            (raw_b - 3).max(0),
        )
    } else {
        (
            (raw_r + 5).min(255),
            (raw_g + 6).min(255),
            (raw_b + 8).min(255),
            (raw_r - 3).max(0),
            (raw_g - 3).max(0),
            (raw_b - 2).max(0),
        )
    };
    let ta = tint_alpha as u32;
    let inv_t = 255 - ta;

    let rr_in = (rim_rgb >> 16) & 0xFF;
    let rg_in = (rim_rgb >> 8) & 0xFF;
    let rb_in = rim_rgb & 0xFF;
    let ra_base = rim_alpha as u32;

    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;

    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);
    let h_div = (h - 1).max(1) as f32;

    let pad = (r.ceil() as usize) + 3;
    let ix0 = x0.saturating_add(pad).min(x1);
    let ix1 = x1.saturating_sub(pad).max(ix0);
    let iy0 = y0.saturating_add(pad).min(y1);
    let iy1 = y1.saturating_sub(pad).max(iy0);

    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        let ly = (py as i32 - y).max(0);
        let ty = (ly as f32 / h_div).clamp(0.0, 1.0);
        let gr_base = top_r + ((bot_r - top_r) as f32 * ty) as i32;
        let gg_base = top_g + ((bot_g - top_g) as f32 * ty) as i32;
        let gb_base = top_b + ((bot_b - top_b) as f32 * ty) as i32;
        let is_top_edge = ly <= 1;
        let in_y = py >= iy0 && py < iy1;

        for px in x0..x1 {
            let off = row + px * 4;
            let dither = (((px & 1) + ((py & 1) << 1)) as i32 - 1) >> 1;
            let tr = (gr_base + dither).clamp(0, 255) as u32;
            let tg = (gg_base + dither).clamp(0, 255) as u32;
            let tb = (gb_base + dither).clamp(0, 255) as u32;

            if in_y && px >= ix0 && px < ix1 {
                fb[off] = ((tr * ta + (blur_bg[off] as u32) * inv_t) / 255) as u8;
                fb[off + 1] = ((tg * ta + (blur_bg[off + 1] as u32) * inv_t) / 255) as u8;
                fb[off + 2] = ((tb * ta + (blur_bg[off + 2] as u32) * inv_t) / 255) as u8;
                fb[off + 3] = 255;
                continue;
            }
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
            if d < 0.75 {
                let mut gr = (tr * ta + (blur_bg[off] as u32) * inv_t) / 255;
                let mut gg = (tg * ta + (blur_bg[off + 1] as u32) * inv_t) / 255;
                let mut gb = (tb * ta + (blur_bg[off + 2] as u32) * inv_t) / 255;

                // Subtle 1px specular glass border (slightly brighter along top bevel)
                if d > -1.25 && ra_base > 0 {
                    let rim_a = if is_top_edge {
                        (ra_base * 135 / 100).min(230)
                    } else {
                        ra_base
                    };
                    let inv_r = 255 - rim_a;
                    gr = (rr_in * rim_a + gr * inv_r) / 255;
                    gg = (rg_in * rim_a + gg * inv_r) / 255;
                    gb = (rb_in * rim_a + gb * inv_r) / 255;
                }

                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(fb, off, gr, gg, gb, (cov * 255.0) as u32);
            }
        }
    }
}

/// Single-pass left-rounded frosted vibrancy panel (`[r, 0, 0, r]`) — zero double-alpha right seam stripe and zero `22px` Fluid corner notch!
#[allow(clippy::too_many_arguments)]
pub fn fill_vibrancy_glass_left_rounded(
    fb: &mut [u8; FB_LEN],
    blur_bg: &[u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    tint_rgb: u32,
    tint_alpha: u8,
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let tr = (tint_rgb >> 16) & 0xFF;
    let tg = (tint_rgb >> 8) & 0xFF;
    let tb = tint_rgb & 0xFF;
    let ta = tint_alpha as u32;
    let inv_t = 255 - ta;

    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;

    // Extend virtual SDF right edge by `+r` so only left corners are rounded and right seam at `x + w` is razor-straight!
    let r = radius.min(w as f32 * 0.5).min(h as f32 * 0.5);
    let virt_w = w as f32 + r + 2.0;
    let cx = x as f32 + virt_w * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = virt_w * 0.5;
    let hy = h as f32 * 0.5;
    let pad = (r.ceil() as usize) + 2;
    let ix0 = x0.saturating_add(pad).min(x1);
    let iy0 = y0.saturating_add(pad).min(y1);
    let iy1 = y1.saturating_sub(pad).max(iy0);

    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        let in_y = py >= iy0 && py < iy1;
        for px in x0..x1 {
            let off = row + px * 4;
            let gr = (tr * ta + (blur_bg[off] as u32) * inv_t) / 255;
            let gg = (tg * ta + (blur_bg[off + 1] as u32) * inv_t) / 255;
            let gb = (tb * ta + (blur_bg[off + 2] as u32) * inv_t) / 255;
            if in_y || px >= ix0 {
                fb[off] = gr as u8;
                fb[off + 1] = gg as u8;
                fb[off + 2] = gb as u8;
                fb[off + 3] = 255;
                continue;
            }
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(fb, off, gr, gg, gb, (cov * 255.0) as u32);
            }
        }
    }
}

/// Anti-aliased filled circle strictly clipped vertically to `[clip_y0, clip_y1)` (prevents header bleed-through on scroll!).
#[allow(clippy::too_many_arguments)]
pub fn fill_aa_circle_y_clip(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    r: f32,
    rgb: u32,
    alpha: u8,
    clip_y0: i32,
    clip_y1: i32,
) {
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let base_a = alpha as f32;
    let x0 = ((cx - r - 1.5).floor() as i32).max(0) as usize;
    let y0 = ((cy - r - 1.5).floor() as i32).max(clip_y0.max(0)) as usize;
    let x1 = ((cx + r + 1.5).ceil() as i32).min(WIDTH as i32).max(0) as usize;
    let y1 = ((cy + r + 1.5).ceil() as i32).min(clip_y1.min(HEIGHT as i32)).max(0) as usize;
    if y1 <= y0 || x1 <= x0 {
        return;
    }
    for py in y0..y1 {
        let dy = py as f32 + 0.5 - cy;
        let row = py * WIDTH * 4;
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            let cov = (r + 0.5 - dist).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_px(fb, row + px * 4, sr, sg, sb, (cov * base_a) as u32);
            }
        }
    }
}

/// Draws a crisp anti-aliased `1px` rounded outline ring.
#[allow(clippy::too_many_arguments)]
pub fn draw_rounded_border(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    rgb: u32,
    alpha: u8,
) {
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let base_a = alpha as f32;

    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;

    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);

    let pad = (r.ceil() as usize) + 2;
    let ix0 = x0.saturating_add(pad).min(x1);
    let ix1 = x1.saturating_sub(pad).max(ix0);
    let iy0 = y0.saturating_add(pad).min(y1);
    let iy1 = y1.saturating_sub(pad).max(iy0);

    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        let in_y = py >= iy0 && py < iy1;
        for px in x0..x1 {
            if in_y && px >= ix0 && px < ix1 {
                continue;
            }
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
            let ring = 1.0 - (d + 0.5).abs();
            if ring > 0.0 {
                blend_px(fb, row + px * 4, sr, sg, sb, (ring * base_a) as u32);
            }
        }
    }
}

/// Draws a smooth anti-aliased circle (used for macOS traffic lights, avatars, badges).
pub fn fill_aa_circle(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, radius: f32, rgb: u32, alpha: u8) {
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let base_a = alpha as f32;

    let x0 = ((cx - radius - 2.0).floor() as i32).max(0) as usize;
    let y0 = ((cy - radius - 2.0).floor() as i32).max(0) as usize;
    let x1 = ((cx + radius + 2.0).ceil() as i32).min(WIDTH as i32).max(0) as usize;
    let y1 = ((cy + radius + 2.0).ceil() as i32).min(HEIGHT as i32).max(0) as usize;

    for py in y0..y1 {
        let dy = (py as f32 + 0.5) - cy;
        let row = py * WIDTH * 4;
        for px in x0..x1 {
            let dx = (px as f32 + 0.5) - cx;
            let d = (dx * dx + dy * dy).sqrt() - radius;
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(fb, row + px * 4, sr, sg, sb, (cov * base_a) as u32);
            }
        }
    }
}

/// Draws the minimalist engraved geometric Ammqr diamond mark (`◈`) cleanly with anti-aliasing.
pub fn draw_ammqr_diamond(fb: &mut [u8; FB_LEN], cx: i32, cy: i32, r: i32, rgb: u32) {
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let rf = r as f32;
    for dy in -r - 1..=r + 1 {
        let py = cy + dy;
        if py < 0 || py >= HEIGHT as i32 {
            continue;
        }
        let row = (py as usize) * WIDTH * 4;
        for dx in -r - 1..=r + 1 {
            let px = cx + dx;
            if px < 0 || px >= WIDTH as i32 {
                continue;
            }
            let manhattan = (dx.abs() + dy.abs()) as f32;
            // Outer diamond stroke + inner solid core
            let outer_ring = (1.35 - (manhattan - rf).abs()).clamp(0.0, 1.0);
            let inner_core = (rf * 0.36 - manhattan).clamp(0.0, 1.0);
            let cov = outer_ring.max(inner_core);
            if cov > 0.0 {
                blend_px(fb, row + (px as usize) * 4, sr, sg, sb, (cov * 255.0) as u32);
            }
        }
    }
}

/// Draws a luminous Glacier Blue (`#0A84FF` / `#38BDF8`) folder with frosted Crystal White (`#F8FAFC`) glass pocket.
pub fn draw_folder_icon(fb: &mut [u8; FB_LEN], x: i32, y: i32, silver: bool) {
    draw_folder_icon_scaled(fb, x, y, 64, silver);
}

/// Draws a crisp high-contrast dark-glass document sheet icon with Crystal White (`#F8FAFC`) accent lines.
pub fn draw_file_icon(fb: &mut [u8; FB_LEN], x: i32, y: i32, accent: u32) {
    draw_file_icon_scaled(fb, x, y, 64, accent);
}

/// Draws a scalable macOS/Fluent folder icon:
/// `silver = true` renders brushed titanium-platinum (`Games`), `silver = false` renders rich Glacier Blue (`Projects`).
pub fn draw_folder_icon_scaled(fb: &mut [u8; FB_LEN], x: i32, y: i32, sz: i32, silver: bool) {
    let (back_top, back_mid, pocket, sheen, rim, border) = if silver {
        (0x94A3B8u32, 0x64748Bu32, 0xE2E8F0u32, 0xFFFFFFu32, 0xFFFFFFu32, 0x94A3B8u32)
    } else {
        (0x38BDF8u32, 0x1D4ED8u32, 0xD8F1FFu32, 0xF0F9FFu32, 0xFFFFFFu32, 0x60A5FAu32)
    };
    let s = (sz as f32) / 64.0;
    let sc = |v: f32| (v * s).round() as i32;
    let r = (7.5 * s).max(4.0);
    let fy = y + ((sz - sc(52.0)) / 2).max(0);
    // Clean neutral soft ambient drop shadow (zero colored glow bleed!)
    fill_rounded_rect(fb, x + sc(2.0), fy + sc(22.0), sc(60.0), sc(31.0), r, 0x050912, 46);
    // Back folder flap + rounded tab
    fill_rounded_rect(fb, x, fy + sc(3.0), sc(26.0), sc(15.0), (4.5 * s).max(2.5), back_top, 255);
    fill_rounded_rect(fb, x, fy + sc(8.0), sz, sc(41.0), r, back_mid, 255);
    // Crisp white inner document sheet peeking between flaps
    fill_rounded_rect(fb, x + sc(8.0), fy + sc(11.0), (sz - sc(16.0)).max(8), sc(14.0).max(5), (3.0 * s).max(1.5), 0xF8FAFC, 238);
    // Translucent frosted front pocket
    fill_rounded_rect(fb, x, fy + sc(16.0), sz, sc(35.0), r, pocket, 212);
    fill_rounded_rect(fb, x + sc(2.0), fy + sc(17.0), (sz - sc(4.0)).max(8), sc(14.0).max(4), r * 0.65, sheen, 118);
    // Crisp 1px top specular lip + clean border
    fill_rounded_rect(fb, x + sc(4.0), fy + sc(16.0), (sz - sc(8.0)).max(8), 2, 1.0, rim, 225);
    draw_rounded_border(fb, x, fy + sc(16.0), sz, sc(35.0), r, border, 185);
}

/// Helper: paints a folded triangular dog-ear crease in the top-right corner of a document icon.
#[allow(clippy::too_many_arguments)]
fn draw_doc_folded_ear(fb: &mut [u8; FB_LEN], fx: i32, fy: i32, fw: i32, ear: i32, fold_bg: u32, crease_col: u32) {
    let ex0 = fx + fw - ear;
    let ey0 = fy;
    // Triangle fold (lower-left half of ear square)
    for dy in 0..ear {
        let py = ey0 + dy;
        if py < 0 || py >= HEIGHT as i32 {
            continue;
        }
        let span = (dy + 1).min(ear);
        for dx in 0..span {
            let px = ex0 + dx;
            if px >= 0 && px < WIDTH as i32 {
                let di = (py as usize * WIDTH + px as usize) * 4;
                blend_px(fb, di, (fold_bg >> 16) & 0xFF, (fold_bg >> 8) & 0xFF, fold_bg & 0xFF, 235);
            }
        }
    }
    draw_aa_line(fb, ex0 as f32, ey0 as f32, (ex0 + ear - 1) as f32, (ey0 + ear - 1) as f32, 0.75, crease_col, 215);
    draw_aa_line(fb, ex0 as f32, ey0 as f32, ex0 as f32, (ey0 + ear - 1) as f32, 0.7, crease_col, 175);
    draw_aa_line(fb, ex0 as f32, (ey0 + ear - 1) as f32, (ex0 + ear - 1) as f32, (ey0 + ear - 1) as f32, 0.7, crease_col, 175);
}

/// Draws a scalable Tri-Mode folded-corner document icon (`Day` crisp porcelain sheet / `Night` frosted slate).
pub fn draw_file_icon_scaled_themed(fb: &mut [u8; FB_LEN], x: i32, y: i32, sz: i32, accent: u32, is_light: bool) {
    let s = (sz as f32) / 64.0;
    let sc = |v: f32| (v * s).round() as i32;
    let fw = sc(46.0).max(26);
    let fh = sc(56.0).max(32);
    let fx = x + (sz - fw) / 2;
    let fy = y + (sz - fh) / 2;
    let r = (7.0 * s).max(3.5);
    let hdr_col = if accent == 0 { if is_light { 0x2563EB } else { 0x38BDF8 } } else { accent };
    let ear = sc(13.0).max(7);
    if is_light {
        fill_rounded_rect(fb, fx + 1, fy + 3, fw, fh, r, 0x0F172A, 34);
        fill_rounded_rect(fb, fx, fy, fw, fh, r, 0xFFFFFF, 254);
        draw_rounded_border(fb, fx, fy, fw, fh, r, 0x94A3B8, 175);
        draw_doc_folded_ear(fb, fx, fy, fw, ear, 0xE2E8F0, 0x94A3B8);
        fill_rounded_rect(fb, fx + sc(8.0), fy + sc(16.0), (fw / 2).max(10), 3, 1.5, hdr_col, 248);
        fill_rounded_rect(fb, fx + sc(8.0), fy + sc(25.0), (fw - sc(16.0)).max(12), 2, 1.0, 0x475569, 210);
        fill_rounded_rect(fb, fx + sc(8.0), fy + sc(32.0), (fw - sc(22.0)).max(10), 2, 1.0, 0x64748B, 185);
        fill_rounded_rect(fb, fx + sc(8.0), fy + sc(39.0), (fw - sc(18.0)).max(10), 2, 1.0, 0x94A3B8, 170);
        fill_rounded_rect(fb, fx + sc(8.0), fy + sc(45.0), (fw - sc(26.0)).max(8), 2, 1.0, 0xCBD5E1, 170);
    } else {
        draw_file_icon_scaled(fb, x, y, sz, accent);
    }
}

/// Draws a scalable frosted-slate folded-corner document icon (`Design Notes.md`, code files).
pub fn draw_file_icon_scaled(fb: &mut [u8; FB_LEN], x: i32, y: i32, sz: i32, accent: u32) {
    let s = (sz as f32) / 64.0;
    let sc = |v: f32| (v * s).round() as i32;
    let fw = sc(46.0).max(26);
    let fh = sc(56.0).max(32);
    let fx = x + (sz - fw) / 2;
    let fy = y + (sz - fh) / 2;
    let r = (7.0 * s).max(3.5);
    let hdr_col = if accent == 0 { 0x38BDF8 } else { accent };
    let ear = sc(13.0).max(7);
    fill_rounded_rect(fb, fx + 1, fy + 3, fw, fh, r, 0x050912, 68);
    fill_rounded_rect(fb, fx, fy, fw, fh, r, 0x162236, 242);
    fill_rounded_rect(fb, fx + 1, fy + 1, (fw - 2).max(8), fh / 2, r * 0.85, 0x94A3B8, 22);
    draw_rounded_border(fb, fx, fy, fw, fh, r, 0x94A3B8, 145);
    draw_doc_folded_ear(fb, fx, fy, fw, ear, 0x334155, 0x94A3B8);
    fill_rounded_rect(fb, fx + sc(8.0), fy + sc(16.0), (fw / 2).max(10), 3, 1.5, hdr_col, 250);
    fill_rounded_rect(fb, fx + sc(8.0), fy + sc(25.0), (fw - sc(16.0)).max(12), 2, 1.0, 0xF1F5F9, 225);
    fill_rounded_rect(fb, fx + sc(8.0), fy + sc(32.0), (fw - sc(22.0)).max(10), 2, 1.0, 0xCBD5E1, 185);
    fill_rounded_rect(fb, fx + sc(8.0), fy + sc(39.0), (fw - sc(18.0)).max(10), 2, 1.0, 0x94A3B8, 160);
    fill_rounded_rect(fb, fx + sc(8.0), fy + sc(45.0), (fw - sc(26.0)).max(8), 2, 1.0, 0x64748B, 140);
}

/// Draws a sleek translucent frosted circular shortcut badge tucked cleanly in the bottom-left corner.
pub fn draw_shortcut_arrow_badge(fb: &mut [u8; FB_LEN], x: i32, y: i32, sz: i32) {
    let rad = ((sz as f32) * 0.135).clamp(5.8, 8.2);
    let cx = x as f32 + rad + 1.5;
    let cy = (y + sz) as f32 - rad - 1.5;
    fill_aa_circle(fb, cx, cy + 0.8, rad + 1.0, 0x050912, 72);
    fill_aa_circle(fb, cx, cy, rad, 0xF8FAFC, 242);
    draw_ring_glow(fb, cx, cy, rad, 0.9, 0x64748B, 180);
    let d = rad * 0.40;
    draw_aa_line(fb, cx - d, cy + d, cx + d, cy - d, 0.85, 0x0F172A, 245);
    draw_aa_line(fb, cx + d - 2.8, cy - d, cx + d, cy - d, 0.8, 0x0F172A, 245);
    draw_aa_line(fb, cx + d, cy - d, cx + d, cy - d + 2.8, 0.8, 0x0F172A, 245);
}

/// Draws a bespoke 86%-scale WinRAR / Windows `.exe` belted 3-band archive package icon!
pub fn draw_win_exe_icon(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    sz: i32,
    _accent: u32,
    is_shortcut: bool,
) {
    let s = (sz as f32) / 52.0;
    let bw = (42.0 * s).round().max(16.0) as i32;
    let bh = (12.0 * s).round().max(5.0) as i32;
    let gap = (2.0 * s).round().max(1.0) as i32;
    let total_h = bh * 3 + gap * 2;
    let bx = x + (sz - bw) / 2;
    let by = y + (sz - total_h) / 2;
    let r = (3.5 * s).max(2.0);
    // Clean neutral soft drop shadow
    fill_rounded_rect(fb, bx + 1, by + 3, bw, total_h, r * 1.4, 0x050912, 54);
    // 3 stacked rich jewel-toned archive volumes (Violet, Sapphire, Emerald)
    let bands = [
        (0x7C3AEDu32, 0xA78BFAu32),
        (0x2563EBu32, 0x60A5FAu32),
        (0x059669u32, 0x34D399u32),
    ];
    for (i, &(base, hi)) in bands.iter().enumerate() {
        let ry = by + (i as i32) * (bh + gap);
        fill_rounded_rect(fb, bx, ry, bw, bh, r, base, 255);
        fill_rounded_rect(fb, bx + 2, ry + 1, (bw - 4).max(4), (bh / 3).max(2), r * 0.6, hi, 115);
        // Spine paper edge on right
        fill_rounded_rect(fb, bx + bw - (6.0 * s).max(3.0) as i32, ry + 2, (4.0 * s).max(2.0) as i32, (bh - 4).max(2), 1.0, 0xF8FAFC, 210);
        draw_rounded_border(fb, bx, ry, bw, bh, r, 0xFFFFFF, 72);
    }
    // Vertical metallic leather/gold compression belt + buckle centered across all 3 volumes
    let strap_w = (9.0 * s).round().max(4.0) as i32;
    let sx = x + (sz - strap_w) / 2;
    fill_rounded_rect(fb, sx, by - 1, strap_w, total_h + 2, 2.0, 0xB45309, 255);
    fill_rounded_rect(fb, sx + 1, by, (strap_w - 2).max(2), total_h, 1.5, 0xF59E0B, 255);
    let bkl_h = (11.0 * s).round().max(5.0) as i32;
    let bkl_y = by + (total_h - bkl_h) / 2;
    fill_rounded_rect(fb, sx - 2, bkl_y, strap_w + 4, bkl_h, 2.2, 0xFDE68A, 255);
    draw_rounded_border(fb, sx - 2, bkl_y, strap_w + 4, bkl_h, 2.2, 0x92400E, 210);
    fill_rounded_rect(fb, sx + 1, bkl_y + 3, (strap_w - 2).max(2), (bkl_h - 6).max(2), 1.0, 0x1E293B, 220);

    if is_shortcut {
        draw_shortcut_arrow_badge(fb, x, y, sz);
    }
}

/// Draws a crisp Tri-Mode (`Day` / `Night` / `Midnight`) rounded checkbox (`16x16`) with WCAG checkmark.
#[allow(clippy::too_many_arguments)]
pub fn draw_checkbox_themed(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    checked: bool,
    accent: u32,
    ink_on_accent: u32,
    input_bg: u32,
    card_border: u32,
    card_border_alpha: u8,
) {
    fill_rounded_rect(
        fb,
        x,
        y,
        16,
        16,
        4.5,
        if checked { accent } else { input_bg },
        250,
    );
    draw_rounded_border(
        fb,
        x,
        y,
        16,
        16,
        4.5,
        if checked { accent } else { card_border },
        if checked { 215 } else { card_border_alpha.max(110) },
    );
    if checked {
        draw_icon_check(fb, (x + 3) as f32, (y + 3) as f32, ink_on_accent, 255);
    }
}

/// Draws a crisp macOS Sequoia rounded checkbox (`16x16`) with checkmark when `checked`.
#[allow(dead_code)]
pub fn draw_checkbox(fb: &mut [u8; FB_LEN], x: i32, y: i32, checked: bool, accent: u32) {
    fill_rounded_rect(
        fb,
        x,
        y,
        16,
        16,
        4.5,
        if checked { accent } else { 0x22222C },
        248,
    );
    draw_rounded_border(
        fb,
        x,
        y,
        16,
        16,
        4.5,
        if checked { accent } else { 0xFFFFFF },
        if checked { 190 } else { 42 },
    );
    if checked {
        draw_icon_check(fb, (x + 3) as f32, (y + 3) as f32, 0x09090B, 255);
    }
}

/// Draws an anti-aliased capsule line segment from `(x0, y0)` to `(x1, y1)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_aa_line(
    fb: &mut [u8; FB_LEN],
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
    rgb: u32,
    alpha: u8,
) {
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let base_a = alpha as f32;

    let pad = radius + 2.0;
    let min_x = (x0.min(x1) - pad).floor().max(0.0) as usize;
    let max_x = (x0.max(x1) + pad).ceil().min(WIDTH as f32) as usize;
    let min_y = (y0.min(y1) - pad).floor().max(0.0) as usize;
    let max_y = (y0.max(y1) + pad).ceil().min(HEIGHT as f32) as usize;

    let vx = x1 - x0;
    let vy = y1 - y0;
    let len_sq = vx * vx + vy * vy;

    for py in min_y..max_y {
        let pfy = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        for px in min_x..max_x {
            let pfx = px as f32 + 0.5;
            let t = if len_sq > 1e-4 {
                (((pfx - x0) * vx + (pfy - y0) * vy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cx = x0 + t * vx;
            let cy = y0 + t * vy;
            let d = ((pfx - cx) * (pfx - cx) + (pfy - cy) * (pfy - cy)).sqrt() - radius;
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(fb, row + px * 4, sr, sg, sb, (cov * base_a) as u32);
            }
        }
    }
}

/// Draws a sculpted **12:1 Crystal White (`#F8FAFC`) + Glacier Blue (`#0A84FF` & `#38BDF8`) + Brushed Platinum**
/// app squircle (`22.5%` radius). When `atlas_ready` is true and the v3 icon atlas slot is populated,
/// performs high-precision bilinear sprite blitting with crisp SDF anti-aliased squircle edges;
/// otherwise renders crisp high-contrast procedural Crystal White + Glacier Blue vector icons (ZERO dull grey, ZERO orange!).
/// Renders a vibrant **Windows 11 Fluent Design Freeform Layered Acrylic** application icon:
/// - ZERO dark grey squircle boxes or rectangular cages!
/// - When `atlas_ready` is true and the `v4` freeform alpha sprite is populated, composites with
///   **premultiplied-alpha bilinear filtering** (zero dark edge halos, zero aliasing) + soft colored ambient shadow.
/// - When `atlas_ready` is false, renders crisp freeform multi-layer cobalt/sky/cyan/turquoise (`#1D4ED8`,
///   `#0EA5E9`, `#06B6D4`, `#2DD4BF`) + frosted acrylic glass (`rgba(240,249,255,0.72)`) vector silhouettes!
#[allow(clippy::too_many_arguments)]
pub fn blit_squircle_icon(
    fb: &mut [u8; FB_LEN],
    dst_x: i32,
    dst_y: i32,
    dst_sz: i32,
    _radius: f32,
    atlas: &[u8; ICON_ATLAS_LEN],
    icon_idx: usize,
    atlas_ready: bool,
    _rim_rgb: u32,
    _rim_alpha: u8,
) {
    if dst_sz <= 0 || icon_idx >= ICON_COUNT {
        return;
    }

    let x0 = dst_x.max(0) as usize;
    let y0 = dst_y.max(0) as usize;
    let x1 = (dst_x + dst_sz).min(WIDTH as i32).max(0) as usize;
    let y1 = (dst_y + dst_sz).min(HEIGHT as i32).max(0) as usize;

    let szf = dst_sz as f32;
    let cx = dst_x as f32 + szf * 0.5;
    let cy = dst_y as f32 + szf * 0.5;

    // 0. Always render our signature 4x MSAA Fluent Terminal (`cmd`) icon directly matching the launch film:
    //    midnight-sapphire plate + bright electric-cyan -> azure (`#00E5FF -> #0A84FF`) header bar
    //    with `- □ ×` micro controls + glowing turquoise `>_` prompt!
    if icon_idx == 0 {
        draw_terminal_fluent_icon(fb, dst_x, dst_y, dst_sz);
        return;
    }

    // 1. Freeform Windows 11 Fluent v4 RGBA Atlas (multi-point alpha probe handles open-center icons like `Code`!)
    if atlas_ready {
        let tile_col = icon_idx % ICON_COLS;
        let tile_row = icon_idx / ICON_COLS;
        let tx0 = tile_col * ICON_TILE;
        let ty0 = tile_row * ICON_TILE;
        let populated = [
            (32usize, 32usize),
            (18, 32),
            (46, 32),
            (32, 18),
            (32, 46),
            (22, 22),
            (42, 42),
        ]
        .iter()
        .any(|&(px, py)| atlas[((ty0 + py) * ICON_ATLAS_W + (tx0 + px)) * 4 + 3] > 80);

        if populated {
            // NOTE: Atlas PNGs already carry soft drop shadows; avoid double-dark halo mud!
            let max_s = (ICON_TILE - 1) as f32;
            for py in y0..y1 {
                let pfy = py as f32 + 0.5;
                let row = py * WIDTH * 4;
                let v = (((pfy - dst_y as f32) / szf).clamp(0.0, 1.0)) * max_s;
                let sy0 = (v.floor() as usize).min(ICON_TILE - 1);
                let sy1 = (sy0 + 1).min(ICON_TILE - 1);
                let fy = v - sy0 as f32;
                let row0 = (ty0 + sy0) * ICON_ATLAS_W;
                let row1 = (ty0 + sy1) * ICON_ATLAS_W;

                for px in x0..x1 {
                    let pfx = px as f32 + 0.5;
                    let u = (((pfx - dst_x as f32) / szf).clamp(0.0, 1.0)) * max_s;
                    let sx0 = (u.floor() as usize).min(ICON_TILE - 1);
                    let sx1 = (sx0 + 1).min(ICON_TILE - 1);
                    let fx = u - sx0 as f32;

                    let o00 = (row0 + tx0 + sx0) * 4;
                    let o10 = (row0 + tx0 + sx1) * 4;
                    let o01 = (row1 + tx0 + sx0) * 4;
                    let o11 = (row1 + tx0 + sx1) * 4;

                    let w00 = (1.0 - fx) * (1.0 - fy);
                    let w10 = fx * (1.0 - fy);
                    let w01 = (1.0 - fx) * fy;
                    let w11 = fx * fy;

                    // Premultiplied-alpha bilinear interpolation: zero dark fringes along transparent edges!
                    let a00 = atlas[o00 + 3] as f32;
                    let a10 = atlas[o10 + 3] as f32;
                    let a01 = atlas[o01 + 3] as f32;
                    let a11 = atlas[o11 + 3] as f32;

                    let wa00 = w00 * a00;
                    let wa10 = w10 * a10;
                    let wa01 = w01 * a01;
                    let wa11 = w11 * a11;
                    let sum_a = wa00 + wa10 + wa01 + wa11;

                    if sum_a > 1.0 {
                        let inv_a = 1.0 / sum_a;
                        let sr = ((atlas[o00] as f32 * wa00
                            + atlas[o10] as f32 * wa10
                            + atlas[o01] as f32 * wa01
                            + atlas[o11] as f32 * wa11)
                            * inv_a)
                            .clamp(0.0, 255.0) as u32;
                        let sg = ((atlas[o00 + 1] as f32 * wa00
                            + atlas[o10 + 1] as f32 * wa10
                            + atlas[o01 + 1] as f32 * wa01
                            + atlas[o11 + 1] as f32 * wa11)
                            * inv_a)
                            .clamp(0.0, 255.0) as u32;
                        let sb = ((atlas[o00 + 2] as f32 * wa00
                            + atlas[o10 + 2] as f32 * wa10
                            + atlas[o01 + 2] as f32 * wa01
                            + atlas[o11 + 2] as f32 * wa11)
                            * inv_a)
                            .clamp(0.0, 255.0) as u32;
                        let a = sum_a.clamp(0.0, 255.0) as u32;
                        blend_px(fb, row + px * 4, sr, sg, sb, a);
                    }
                }
            }
            return;
        }
    }

    // 2. Harmonized Chromatic macOS-Sequoia Vector Icon Suite (`40/48` unified safe-area grid, ZERO placeholder diamonds!)
    let sc = (szf / 48.0).max(0.32);
    let sw = (1.15 * sc).clamp(0.75, 2.0);
    let sq = (40.0 * sc).round().max(12.0) as i32;
    let sqx = (cx - sq as f32 * 0.5).round() as i32;
    let sqy = (cy - sq as f32 * 0.5).round() as i32;
    let sqr = (9.2 * sc).max(3.2);
    let cobalt = 0x2563EBu32;
    let sky = 0x0EA5E9u32;
    let aqua = 0x2DD4BFu32;
    let white = 0xFFFFFFu32;

    // Single subtle neutral ambient contact shadow (ZERO cyan halo leak!)
    if dst_sz >= 22 {
        fill_rounded_rect(fb, sqx + 1, sqy + (2.5 * sc).round().max(1.0) as i32, sq, sq, sqr, 0x050912, 34);
    }

    match icon_idx {
        // 0: Terminal (handled above by `draw_terminal_fluent_icon`, fallback kept clean)
        0 => {
            draw_terminal_fluent_icon(fb, dst_x, dst_y, dst_sz);
        }
        // 1: Files — Glacier Blue sculpted folder
        1 => {
            draw_folder_icon_scaled(fb, dst_x + (2.0 * sc) as i32, dst_y + (2.0 * sc) as i32, (dst_sz - (4.0 * sc) as i32).max(10), false);
        }
        // 2 & 19: Settings — Brushed Titanium-Slate squircle + machined 8-tooth silver precision gear
        2 | 19 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x64748B, 0x334155, 255, 0xE2E8F0, 120);
            for k in 0..8 {
                let ang = (k as f32) * (std::f32::consts::TAU / 8.0);
                let x0g = cx + ang.cos() * 7.5 * sc;
                let y0g = cy + ang.sin() * 7.5 * sc;
                let x1g = cx + ang.cos() * 13.6 * sc;
                let y1g = cy + ang.sin() * 13.6 * sc;
                draw_aa_line(fb, x0g, y0g, x1g, y1g, (2.2 * sc).max(1.1), 0xE2E8F0, 252);
            }
            fill_aa_circle(fb, cx, cy, 10.6 * sc, 0xCBD5E1, 255);
            fill_aa_circle(fb, cx, cy - 0.8 * sc, 9.6 * sc, 0xF8FAFC, 215);
            fill_aa_circle(fb, cx, cy, 5.4 * sc, 0x334155, 255);
            draw_ring_glow(fb, cx, cy, 5.6 * sc, 1.1 * sc, 0x94A3B8, 220);
        }
        // 3: Store — Rich Royal Cobalt shopping bag + smooth arched handle + centered Ammqr diamond
        3 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x3B82F6, 0x1D4ED8, 255, 0x93C5FD, 155);
            // Smooth thick white arched bag handle
            let hw = (14.0 * sc).round().max(6.0) as i32;
            let hy = (cy - 13.5 * sc).round() as i32;
            let hx = (cx - hw as f32 * 0.5).round() as i32;
            draw_rounded_border(fb, hx, hy, hw, (12.0 * sc).round().max(5.0) as i32, hw as f32 * 0.5, white, 245);
            // Crisp translucent front pocket + white Ammqr diamond emblem
            let bw = (26.0 * sc).round().max(9.0) as i32;
            let bh = (21.0 * sc).round().max(8.0) as i32;
            let bx = (cx - bw as f32 * 0.5).round() as i32;
            let by = (cy - 6.0 * sc).round() as i32;
            fill_rounded_rect(fb, bx, by, bw, bh, (4.5 * sc).max(2.0), 0xFFFFFF, 54);
            draw_rounded_border(fb, bx, by, bw, bh, (4.5 * sc).max(2.0), white, 210);
            draw_sym_diamond(fb, cx, cy + 4.5 * sc, 5.2 * sc, white, 255);
        }
        // 4, 5, 18: Activity — Deep Carbon-Emerald squircle + glowing Emerald ECG pulse
        4 | 5 | 18 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x0F2922, 0x071412, 255, 0x34D399, 145);
            draw_aa_line(fb, cx - 16.0 * sc, cy, cx - 6.8 * sc, cy, sw * 1.25, 0x34D399, 255);
            draw_aa_line(fb, cx - 6.8 * sc, cy, cx - 2.8 * sc, cy - 11.2 * sc, sw * 1.35, 0x6EE7B7, 255);
            draw_aa_line(fb, cx - 2.8 * sc, cy - 11.2 * sc, cx + 2.8 * sc, cy + 10.5 * sc, sw * 1.35, 0x34D399, 255);
            draw_aa_line(fb, cx + 2.8 * sc, cy + 10.5 * sc, cx + 7.0 * sc, cy, sw * 1.25, 0x34D399, 255);
            draw_aa_line(fb, cx + 7.0 * sc, cy, cx + 16.0 * sc, cy, sw * 1.25, 0x10B981, 240);
        }
        // 6: Atrium (`Applications`) — Frosted Graphite/Glass squircle with vibrant 3x3 chromatic app grid
        6 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x1E293B, 0x0F172A, 255, 0x94A3B8, 150);
            let cols = [
                0x38BDF8u32, 0xF43F5E, 0xF59E0B,
                0x34D399,    0x8B5CF6, 0x0EA5E9,
                0xFB923C,    0x10B981, 0x60A5FA,
            ];
            let dot = (6.5 * sc).round().max(3.0) as i32;
            let step = (9.5 * sc).round().max(4.0) as i32;
            let gx0 = (cx - step as f32 - dot as f32 * 0.5).round() as i32;
            let gy0 = (cy - step as f32 - dot as f32 * 0.5).round() as i32;
            for (i, &c) in cols.iter().enumerate() {
                let gx = gx0 + (i as i32 % 3) * step;
                let gy = gy0 + (i as i32 / 3) * step;
                fill_rounded_rect(fb, gx, gy, dot, dot, (2.0 * sc).max(1.0), c, 252);
            }
        }
        // 7: Notes — Warm Ivory Sheet + Rich Amber-Gold Header + Day-Safe Slate Rim (NEVER dissolves on Day!)
        7 => {
            fill_rounded_rect(fb, sqx, sqy, sq, sq, sqr, 0xFFFDF7, 255);
            let hdr_h = (11.5 * sc).round().max(4.0) as i32;
            fill_rounded_rect(fb, sqx, sqy, sq, hdr_h, sqr, 0xF59E0B, 255);
            fill_rect_alpha(fb, sqx, sqy + hdr_h - (3.0 * sc).max(1.0) as i32, sq, (3.0 * sc).max(1.0) as i32, 0xD97706, 255);
            draw_rounded_border(fb, sqx, sqy, sq, sq, sqr, 0x94A3B8, 175);
            for ly in [1.0f32, 6.2, 11.4] {
                let rw = if ly > 10.0 { 14.0 } else { 22.0 };
                draw_aa_line(fb, cx - 11.0 * sc, cy + ly * sc, cx - 11.0 * sc + rw * sc, cy + ly * sc, sw * 0.9, 0x94A3B8, 225);
            }
        }
        // 8: Calculator — Anodized Carbon Graphite squircle + crisp display + warm Orange operator keys
        8 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x334155, 0x0F172A, 255, 0x94A3B8, 145);
            let pad = (5.0 * sc).round().max(2.0) as i32;
            fill_rounded_rect(fb, sqx + pad, sqy + pad, (sq - pad * 2).max(6), (8.0 * sc).round().max(3.0) as i32, 2.5, 0x475569, 255);
            let ks = (6.8 * sc).round().max(3.0) as i32;
            let kg = (2.8 * sc).round().max(1.0) as i32;
            for r_i in 0..3 {
                for c_i in 0..3 {
                    let kx = sqx + pad + c_i * (ks + kg);
                    let ky = sqy + pad + (10.5 * sc).round().max(4.0) as i32 + r_i * (ks + kg);
                    let col = if c_i == 2 { 0xF97316 } else if r_i == 0 { 0x94A3B8 } else { 0xE2E8F0 };
                    fill_rounded_rect(fb, kx, ky, ks, ks, 2.0, col, 252);
                }
            }
        }
        // 9: Clock (`Chronos`) — Sculpted Obsidian Watch Case + Pure Porcelain Dial + 12 Batons + Coral Second Hand!
        9 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x1E293B, 0x0B1120, 255, 0x94A3B8, 155);
            let dr = 15.2 * sc;
            fill_aa_circle(fb, cx, cy, dr, 0xF8FAFC, 255);
            draw_ring_glow(fb, cx, cy, dr, 1.0 * sc, 0xCBD5E1, 210);
            for k in 0..12 {
                let ang = (k as f32) * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
                let r_in = if k % 3 == 0 { 10.6 * sc } else { 12.0 * sc };
                let r_out = 13.6 * sc;
                draw_aa_line(
                    fb,
                    cx + ang.cos() * r_in,
                    cy + ang.sin() * r_in,
                    cx + ang.cos() * r_out,
                    cy + ang.sin() * r_out,
                    if k % 3 == 0 { sw * 0.95 } else { sw * 0.65 },
                    0x334155,
                    235,
                );
            }
            // Classic watchmaker 10:10 hands + warm coral-orange sweeping second hand
            draw_aa_line(fb, cx, cy, cx - 6.2 * sc, cy - 3.8 * sc, sw * 1.45, 0x0F172A, 255);
            draw_aa_line(fb, cx, cy, cx + 7.8 * sc, cy - 6.8 * sc, sw * 1.15, 0x0F172A, 255);
            draw_aa_line(fb, cx, cy, cx + 2.5 * sc, cy + 10.5 * sc, sw * 0.72, 0xF97316, 255);
            fill_aa_circle(fb, cx, cy, (2.0 * sc).max(1.2), 0xF97316, 255);
        }
        // 10 & 21: Preview — Crisp Sunset Photo Frame + Overlapping Frosted Optical Magnifier Loupe
        10 | 21 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x38BDF8, 0x1E3A8A, 255, 0xBAE6FD, 155);
            // Warm golden sun & layered mountain ridge
            fill_aa_circle(fb, cx - 7.5 * sc, cy - 7.5 * sc, 4.5 * sc, 0xFDE047, 250);
            fill_rounded_rect(fb, sqx + 2, (cy + 5.0 * sc) as i32, sq - 4, (sqy + sq - (cy + 5.0 * sc) as i32 - 2).max(4), 4.0 * sc, 0x0F172A, 210);
            // Crisp optical loupe lens + diagonal handle
            draw_aa_line(fb, cx + 6.5 * sc, cy + 6.5 * sc, cx + 14.5 * sc, cy + 14.5 * sc, sw * 2.1, 0xE2E8F0, 255);
            fill_aa_circle(fb, cx + 2.0 * sc, cy + 1.0 * sc, 9.2 * sc, 0xF0F9FF, 168);
            draw_ring_glow(fb, cx + 2.0 * sc, cy + 1.0 * sc, 9.2 * sc, 1.4 * sc, white, 248);
        }
        // 11: Reminders — Pure Porcelain Squircle + Coral/Amber/Emerald Dots + Emerald Check Badge
        11 => {
            fill_rounded_rect(fb, sqx, sqy, sq, sq, sqr, 0xFFFFFF, 255);
            draw_rounded_border(fb, sqx, sqy, sq, sq, sqr, 0x94A3B8, 175);
            let rows = [(-9.0f32, 0xF43F5Eu32), (0.0, 0xF59E0B), (9.0, 0x10B981)];
            for &(ly, col) in &rows {
                fill_aa_circle(fb, cx - 10.5 * sc, cy + ly * sc, 3.0 * sc, col, 255);
                draw_aa_line(fb, cx - 4.5 * sc, cy + ly * sc, cx + 12.0 * sc, cy + ly * sc, sw * 1.05, 0x64748B, 225);
            }
        }
        // 12 & 13: Code — Deep Midnight-Indigo Squircle + Luminous Cyan `<` / White `/` / Violet `>` (Day-Safe!)
        12 | 13 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x312E81, 0x1E1B4B, 255, 0x818CF8, 155);
            let bw = (sw * 1.9).clamp(1.2, 3.2);
            draw_aa_line(fb, cx - 6.0 * sc, cy - 8.5 * sc, cx - 13.5 * sc, cy, bw, 0x38BDF8, 255);
            draw_aa_line(fb, cx - 13.5 * sc, cy, cx - 6.0 * sc, cy + 8.5 * sc, bw, 0x38BDF8, 255);
            draw_aa_line(fb, cx + 2.6 * sc, cy - 10.0 * sc, cx - 2.6 * sc, cy + 10.0 * sc, bw * 0.85, 0xF8FAFC, 235);
            draw_aa_line(fb, cx + 6.0 * sc, cy - 8.5 * sc, cx + 13.5 * sc, cy, bw, 0xA78BFA, 255);
            draw_aa_line(fb, cx + 13.5 * sc, cy, cx + 6.0 * sc, cy + 8.5 * sc, bw, 0xA78BFA, 255);
        }
        // 14: Inspector (`HexLab`) — Deep Slate-Teal Squircle with crisp Hex Matrix bars
        14 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x134E4A, 0x0F172A, 255, 0x2DD4BF, 150);
            for r_i in 0..3 {
                let ry = cy - 9.0 * sc + (r_i as f32) * 9.0 * sc;
                draw_aa_line(fb, cx - 12.0 * sc, ry, cx - 3.0 * sc, ry, sw * 1.4, aqua, 252);
                draw_aa_line(fb, cx + 2.0 * sc, ry, cx + 12.0 * sc, ry, sw * 1.4, if r_i == 1 { 0xF59E0B } else { 0xE2E8F0 }, 240);
            }
        }
        // 15: Requests (`ApiBench`) — Deep Indigo-Amber Squircle + Bi-Directional HTTP Arrows
        15 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x1E3A8A, 0x0F172A, 255, 0x60A5FA, 150);
            draw_aa_line(fb, cx - 11.0 * sc, cy - 5.0 * sc, cx + 11.0 * sc, cy - 5.0 * sc, sw * 1.4, 0x38BDF8, 255);
            draw_aa_line(fb, cx + 6.0 * sc, cy - 10.0 * sc, cx + 11.0 * sc, cy - 5.0 * sc, sw * 1.4, 0x38BDF8, 255);
            draw_aa_line(fb, cx + 6.0 * sc, cy, cx + 11.0 * sc, cy - 5.0 * sc, sw * 1.4, 0x38BDF8, 255);
            draw_aa_line(fb, cx + 11.0 * sc, cy + 6.0 * sc, cx - 11.0 * sc, cy + 6.0 * sc, sw * 1.4, 0x34D399, 255);
            draw_aa_line(fb, cx - 6.0 * sc, cy + 1.0 * sc, cx - 11.0 * sc, cy + 6.0 * sc, sw * 1.4, 0x34D399, 255);
            draw_aa_line(fb, cx - 6.0 * sc, cy + 11.0 * sc, cx - 11.0 * sc, cy + 6.0 * sc, sw * 1.4, 0x34D399, 255);
        }
        // 16: Tables (`SqlVault`) — Crisp Emerald-Teal Header Bar + Pure Porcelain 3×3 Data Sheet Grid!
        16 => {
            fill_rounded_rect(fb, sqx, sqy, sq, sq, sqr, 0xFFFFFF, 255);
            let hdr_h = (11.5 * sc).round().max(4.0) as i32;
            fill_rounded_rect(fb, sqx, sqy, sq, hdr_h, sqr, 0x10B981, 255);
            fill_rect_alpha(fb, sqx, sqy + hdr_h - (3.0 * sc).max(1.0) as i32, sq, (3.0 * sc).max(1.0) as i32, 0x059669, 255);
            // Soft mint accent highlight row
            fill_rect_alpha(fb, sqx + 2, sqy + hdr_h + (8.0 * sc) as i32, sq - 4, (8.0 * sc).max(3.0) as i32, 0xD1FAE5, 220);
            // Crisp 3x3 grid dividers
            for g in [1, 2] {
                let gx = sqx + (sq * g) / 3;
                fill_rect_alpha(fb, gx, sqy + hdr_h, 1, (sq - hdr_h - 2).max(4), 0xCBD5E1, 225);
                let gy = sqy + hdr_h + ((sq - hdr_h) * g) / 3;
                fill_rect_alpha(fb, sqx + 2, gy, (sq - 4).max(4), 1, 0xCBD5E1, 225);
            }
            draw_rounded_border(fb, sqx, sqy, sq, sq, sqr, 0x059669, 175);
        }
        // 17: Passwords (`Keyring`) — Deep Obsidian Vault Squircle + Sculpted Gold Key
        17 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x1E293B, 0x0F172A, 255, 0xF59E0B, 145);
            draw_ring_glow(fb, cx - 6.0 * sc, cy, 6.0 * sc, 1.8 * sc, 0xFBBF24, 255);
            draw_aa_line(fb, cx, cy, cx + 13.0 * sc, cy, sw * 1.6, 0xFBBF24, 255);
            draw_aa_line(fb, cx + 8.0 * sc, cy, cx + 8.0 * sc, cy + 5.0 * sc, sw * 1.4, 0xF59E0B, 255);
            draw_aa_line(fb, cx + 12.0 * sc, cy, cx + 12.0 * sc, cy + 4.0 * sc, sw * 1.4, 0xF59E0B, 255);
        }
        // 20: Atlas — Machined Silver Outer Bezel + Cerulean Dial + Cardinal Ticks + Coral/White Tapered Needle!
        20 => {
            fill_aa_circle(fb, cx, cy, 19.4 * sc, 0xE2E8F0, 255);
            draw_ring_glow(fb, cx, cy, 19.4 * sc, 1.1 * sc, 0x64748B, 170);
            fill_aa_circle(fb, cx, cy, 16.0 * sc, cobalt, 255);
            fill_aa_circle(fb, cx - 3.0 * sc, cy - 3.0 * sc, 12.2 * sc, sky, 175);
            for k in 0..4 {
                let ang = (k as f32) * std::f32::consts::FRAC_PI_2;
                draw_aa_line(
                    fb,
                    cx + ang.cos() * 11.5 * sc,
                    cy + ang.sin() * 11.5 * sc,
                    cx + ang.cos() * 14.5 * sc,
                    cy + ang.sin() * 14.5 * sc,
                    sw * 0.85,
                    white,
                    215,
                );
            }
            // Tapered coral-red north tip & pure-white south tip
            draw_aa_line(fb, cx, cy, cx + 9.2 * sc, cy - 9.2 * sc, sw * 2.1, 0xEF4444, 255);
            draw_aa_line(fb, cx, cy, cx + 10.2 * sc, cy - 10.2 * sc, sw * 1.0, 0xFCA5A5, 240);
            draw_aa_line(fb, cx, cy, cx - 9.2 * sc, cy + 9.2 * sc, sw * 2.1, white, 255);
            fill_aa_circle(fb, cx, cy, (2.5 * sc).max(1.4), 0xE2E8F0, 255);
        }
        // 22: Canvas (`CanvasStudio`) — Warm Studio Linen Squircle + 4 Vivid Pigment Wells + Diagonal Stylus!
        22 => {
            fill_rounded_rect(fb, sqx, sqy, sq, sq, sqr, 0xFFFBEB, 255);
            draw_rounded_border(fb, sqx, sqy, sq, sq, sqr, 0x94A3B8, 175);
            let wells = [
                (-9.5f32, -8.5f32, 0xF43F5Eu32),
                (-0.5f32, -11.0f32, 0xF59E0B),
                (-11.0f32, 1.5f32, 0x10B981),
                (-4.5f32, 9.5f32, 0x8B5CF6),
            ];
            for &(ox, oy, col) in &wells {
                fill_aa_circle(fb, cx + ox * sc, cy + oy * sc, 4.2 * sc, col, 255);
            }
            // Diagonal brushed-graphite studio stylus with rose tip
            draw_aa_line(fb, cx + 12.5 * sc, cy - 11.5 * sc, cx + 2.5 * sc, cy + 5.5 * sc, sw * 2.4, 0x334155, 255);
            draw_aa_line(fb, cx + 2.5 * sc, cy + 5.5 * sc, cx - 0.5 * sc, cy + 10.5 * sc, sw * 1.4, 0xF43F5E, 255);
        }
        // 23: Music (`SonataAudio`) — Vibrant Crimson-Rose Gradient Squircle + Crisp Pure-White Soundwaves!
        23 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0xFB7185, 0xBE123C, 255, 0xFDA4AF, 165);
            for (bi, &hp) in [3.5f32, 8.0, 5.2, 11.0, 6.8, 9.0, 4.0].iter().enumerate() {
                let bx = cx - 10.5 * sc + (bi as f32) * 3.5 * sc;
                draw_aa_line(fb, bx, cy - hp * sc, bx, cy + hp * sc, (1.15 * sc).max(0.75), white, 252);
            }
        }
        // 24: Disks (`DiskCraft`) — Brushed Anodized Aluminum NVMe Drive Enclosure + Emerald LED
        24 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x94A3B8, 0x475569, 255, 0xE2E8F0, 155);
            fill_rounded_rect(fb, sqx + (5.0 * sc) as i32, (cy + 5.0 * sc) as i32, sq - (10.0 * sc) as i32, (8.0 * sc).max(4.0) as i32, 2.5, 0x1E293B, 240);
            fill_aa_circle(fb, cx + 9.0 * sc, cy + 9.0 * sc, 2.2 * sc, 0x34D399, 255);
        }
        // 25: Clipboard (`ClipVault`) — Warm Slate Clipboard + Metallic Top Clip + Ruled Paper
        25 => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0x475569, 0x1E293B, 255, 0xCBD5E1, 145);
            fill_rounded_rect(fb, sqx + (6.0 * sc) as i32, sqy + (8.0 * sc) as i32, sq - (12.0 * sc) as i32, sq - (13.0 * sc) as i32, 3.5 * sc, 0xF8FAFC, 252);
            fill_rounded_rect(fb, (cx - 7.0 * sc) as i32, sqy + (3.0 * sc) as i32, (14.0 * sc) as i32, (6.0 * sc).max(3.0) as i32, 2.5, 0xF59E0B, 255);
            for ly in [0.0f32, 5.5, 10.5] {
                draw_aa_line(fb, cx - 8.0 * sc, cy + ly * sc, cx + 8.0 * sc, cy + ly * sc, sw * 0.85, 0x94A3B8, 220);
            }
        }
        // 26 & fallback: Archive (`ArchiveBox`) — Warm Amber-Bronze Parcel Squircle + Metallic Zipper Seam
        _ => {
            draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, 0xF59E0B, 0xB45309, 255, 0xFDE68A, 155);
            fill_rect_alpha(fb, (cx - 2.0 * sc) as i32, sqy + 2, (4.0 * sc).max(2.0) as i32, sq - 4, 0x451A03, 185);
            for zi in 0..5 {
                let zy = sqy + (6.0 * sc) as i32 + (zi as f32 * 6.2 * sc) as i32;
                let off = if zi % 2 == 0 { -2.5 } else { 0.5 };
                fill_rect_alpha(fb, (cx + off * sc) as i32, zy, (3.0 * sc).max(2.0) as i32, 2, 0xFEF3C7, 240);
            }
        }
    }
}

// ============================================================================
// 1.5px Monochrome SF Symbols / Segoe Fluent Line Icon Library (`v3.8.0-fluent`)
// ============================================================================

/// Clean `1.4px` SF-Symbol 3-arc Wi-Fi glyph (`11px` tall, optically centered on `cy`).
pub fn draw_sym_wifi(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    let base_y = cy + 4.4;
    fill_aa_circle(fb, cx, base_y, 1.3, rgb, alpha);
    for (rad, a) in [
        (3.6f32, alpha),
        (6.4f32, (alpha as u32 * 92 / 100) as u8),
        (9.2f32, (alpha as u32 * 82 / 100) as u8),
    ] {
        let mut prev = None;
        for step in 0..=10 {
            let ang = -std::f32::consts::PI * 0.76 + (step as f32 / 10.0) * (std::f32::consts::PI * 0.52);
            let px = cx + ang.cos() * rad;
            let py = base_y + ang.sin() * rad;
            if let Some((lx, ly)) = prev {
                draw_aa_line(fb, lx, ly, px, py, 0.72, rgb, a);
            }
            prev = Some((px, py));
        }
    }
}

/// Clean `1.4px` monochrome Wi-Fi Off symbol with diagonal slash.
pub fn draw_sym_wifi_off(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_sym_wifi(fb, cx, cy, rgb, (alpha as u32 * 45 / 100) as u8);
    draw_aa_line(fb, cx - 6.0, cy - 5.0, cx + 6.0, cy + 5.0, 0.82, rgb, alpha);
}

/// Clean `1.4px` SF-Symbol filled speaker + smooth curved sound arcs (zero jagged `<` chevrons!).
pub fn draw_sym_sound(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    // Solid crisp speaker silhouette
    fill_rounded_rect(fb, (cx - 6.2).round() as i32, (cy - 2.2).round() as i32, 4, 5, 1.0, rgb, alpha);
    for dy in -5i32..=5 {
        let frac = 1.0 - (dy.abs() as f32) / 5.4;
        let x0 = cx - 3.2 + (1.0 - frac) * 3.2;
        draw_aa_line(fb, x0, cy + dy as f32, cx + 0.3, cy + dy as f32, 0.7, rgb, alpha);
    }
    // Smooth 6-segment circular sound waves
    for (rad, a) in [(3.6f32, alpha), (6.4f32, (alpha as u32 * 82 / 100) as u8)] {
        let mut prev = None;
        for step in 0..=6 {
            let ang = -0.68 + (step as f32 / 6.0) * 1.36;
            let px = cx + 0.6 + ang.cos() * rad;
            let py = cy + ang.sin() * rad;
            if let Some((lx, ly)) = prev {
                draw_aa_line(fb, lx, ly, px, py, 0.72, rgb, a);
            }
            prev = Some((px, py));
        }
    }
}

/// Clean `1.5px` monochrome muted speaker symbol with crisp `x` / slash.
pub fn draw_sym_sound_muted(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    let dim_a = (alpha as u32 * 60 / 100) as u8;
    draw_aa_line(fb, cx - 6.0, cy - 2.0, cx - 3.2, cy - 2.0, 0.78, rgb, dim_a);
    draw_aa_line(fb, cx - 6.0, cy + 2.0, cx - 3.2, cy + 2.0, 0.78, rgb, dim_a);
    draw_aa_line(fb, cx - 6.0, cy - 2.0, cx - 6.0, cy + 2.0, 0.78, rgb, dim_a);
    draw_aa_line(fb, cx - 3.2, cy - 2.0, cx + 0.5, cy - 5.2, 0.78, rgb, dim_a);
    draw_aa_line(fb, cx - 3.2, cy + 2.0, cx + 0.5, cy + 5.2, 0.78, rgb, dim_a);
    draw_aa_line(fb, cx + 0.5, cy - 5.2, cx + 0.5, cy + 5.2, 0.78, rgb, dim_a);
    draw_aa_line(fb, cx + 2.6, cy - 2.8, cx + 6.6, cy + 2.8, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + 6.6, cy - 2.8, cx + 2.6, cy + 2.8, 0.85, rgb, alpha);
}

/// Clean compact media playback symbols (`prev`, `next`, `play`, `pause`).
pub fn draw_sym_media_prev(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 4.0, cy - 4.0, cx - 4.0, cy + 4.0, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + 3.5, cy - 4.0, cx - 2.0, cy, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 2.0, cy, cx + 3.5, cy + 4.0, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + 3.5, cy - 4.0, cx + 3.5, cy + 4.0, 0.85, rgb, alpha);
}

pub fn draw_sym_media_next(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx + 4.0, cy - 4.0, cx + 4.0, cy + 4.0, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 3.5, cy - 4.0, cx + 2.0, cy, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + 2.0, cy, cx - 3.5, cy + 4.0, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 3.5, cy - 4.0, cx - 3.5, cy + 4.0, 0.85, rgb, alpha);
}

pub fn draw_sym_media_play(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    for dy in -5i32..=5 {
        let frac = 1.0 - (dy.abs() as f32) / 5.2;
        let x1 = cx - 3.0 + (frac * 7.5);
        draw_aa_line(fb, cx - 3.0, cy + dy as f32, x1, cy + dy as f32, 0.75, rgb, alpha);
    }
}

pub fn draw_sym_media_pause(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    fill_rounded_rect(fb, (cx - 4.0) as i32, (cy - 5.0) as i32, 3, 10, 1.0, rgb, alpha);
    fill_rounded_rect(fb, (cx + 1.5) as i32, (cy - 5.0) as i32, 3, 10, 1.0, rgb, alpha);
}

/// Clean `1.4px` SF-Symbol battery with rounded cap & semantic low-charge warning colors.
pub fn draw_sym_battery(fb: &mut [u8; FB_LEN], x: i32, y: i32, pct: u8, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, x, y, 21, 11, 3.0, rgb, (alpha as u32 * 86 / 100) as u8);
    fill_rounded_rect(fb, x + 21, y + 3, 2, 5, 1.0, rgb, (alpha as u32 * 78 / 100) as u8);
    let fill_w = (((15 * (pct.min(100) as i32)) + 50) / 100).clamp(2, 15);
    let fill_col = if pct <= 15 {
        0xEF4444
    } else if pct <= 25 {
        0xF59E0B
    } else {
        rgb
    };
    fill_rounded_rect(fb, x + 3, y + 3, fill_w, 5, 1.4, fill_col, alpha);
}

/// Razor-sharp `1.3px` dual-rail Control Center sliders glyph (zero muddy 1x-DPI blobs!).
pub fn draw_sym_sliders(fb: &mut [u8; FB_LEN], x: i32, y: i32, rgb: u32, alpha: u8) {
    let xf = x as f32;
    let y1 = y as f32 + 3.5;
    let y2 = y as f32 + 10.0;
    draw_aa_line(fb, xf + 1.0, y1, xf + 13.0, y1, 0.72, rgb, (alpha as u32 * 78 / 100) as u8);
    fill_aa_circle(fb, xf + 10.2, y1, 2.5, rgb, alpha);
    draw_aa_line(fb, xf + 1.0, y2, xf + 13.0, y2, 0.72, rgb, (alpha as u32 * 78 / 100) as u8);
    fill_aa_circle(fb, xf + 3.8, y2, 2.5, rgb, alpha);
}

/// Clean `1.5px` monochrome left chevron `<`.
pub fn draw_sym_chevron_left(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx + 2.5, cy - 4.5, cx - 2.5, cy, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 2.5, cy, cx + 2.5, cy + 4.5, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome right chevron `>`.
pub fn draw_sym_chevron_right(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 2.5, cy - 4.5, cx + 2.5, cy, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 2.5, cy, cx - 2.5, cy + 4.5, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome down chevron `v` (for dropdown pills).
pub fn draw_sym_chevron_down(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 3.6, cy - 1.8, cx, cy + 2.0, 0.78, rgb, alpha);
    draw_aa_line(fb, cx, cy + 2.0, cx + 3.6, cy - 1.8, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome 2x2 grid icon.
pub fn draw_sym_grid(fb: &mut [u8; FB_LEN], x: i32, y: i32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, x, y, 5, 5, 1.2, rgb, alpha);
    draw_rounded_border(fb, x + 7, y, 5, 5, 1.2, rgb, alpha);
    draw_rounded_border(fb, x, y + 7, 5, 5, 1.2, rgb, alpha);
    draw_rounded_border(fb, x + 7, y + 7, 5, 5, 1.2, rgb, alpha);
}

/// Clean `1.5px` monochrome list lines icon.
pub fn draw_sym_list(fb: &mut [u8; FB_LEN], x: i32, y: i32, rgb: u32, alpha: u8) {
    for row in [2, 6, 10] {
        draw_aa_line(fb, (x + 1) as f32, (y + row) as f32, (x + 12) as f32, (y + row) as f32, 0.78, rgb, alpha);
    }
}

/// Clean `1.5px` monochrome Applications (`square.grid.2x2`) symbol.
pub fn draw_sym_apps(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_sym_grid(fb, (cx - 6.0) as i32, (cy - 6.0) as i32, rgb, alpha);
}

/// Clean `1.5px` monochrome Desktop (`display`) symbol.
pub fn draw_sym_desktop(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 7.0) as i32, (cy - 5.5) as i32, 14, 10, 2.0, rgb, alpha);
    draw_aa_line(fb, cx - 3.5, cy + 6.5, cx + 3.5, cy + 6.5, 0.78, rgb, alpha);
    draw_aa_line(fb, cx, cy + 4.5, cx, cy + 6.5, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome Document outline symbol.
pub fn draw_sym_doc(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 5.5) as i32, (cy - 7.0) as i32, 11, 14, 2.0, rgb, alpha);
    draw_aa_line(fb, cx - 2.8, cy - 2.0, cx + 2.8, cy - 2.0, 0.72, rgb, alpha);
    draw_aa_line(fb, cx - 2.8, cy + 1.8, cx + 2.2, cy + 1.8, 0.72, rgb, alpha);
}

/// Clean `1.5px` monochrome Downloads (`arrow.down.circle`) symbol.
pub fn draw_sym_download(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 6.5) as i32, (cy - 6.5) as i32, 13, 13, 6.5, rgb, alpha);
    draw_aa_line(fb, cx, cy - 3.5, cx, cy + 3.2, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 2.8, cy + 0.6, cx, cy + 3.4, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 2.8, cy + 0.6, cx, cy + 3.4, 0.78, rgb, alpha);
}

/// Clean scalable monochrome Trash can symbol (with optional full-paper indicator!).
#[allow(clippy::too_many_arguments)]
pub fn draw_sym_trash_scaled(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    scale: f32,
    rgb: u32,
    accent: u32,
    alpha: u8,
    has_items: bool,
) {
    let s = scale.clamp(0.8, 2.0);
    let sw = (0.78 * s).clamp(0.75, 1.35);
    if has_items {
        fill_rounded_rect(
            fb,
            (cx - 3.4 * s) as i32,
            (cy - 3.0 * s) as i32,
            (6.8 * s).round().max(4.0) as i32,
            (8.6 * s).round().max(5.0) as i32,
            1.6 * s,
            accent,
            68,
        );
    }
    draw_aa_line(fb, cx - 6.0 * s, cy - 4.2 * s, cx + 6.0 * s, cy - 4.2 * s, sw, rgb, alpha);
    draw_aa_line(fb, cx - 2.2 * s, cy - 6.0 * s, cx + 2.2 * s, cy - 6.0 * s, sw, rgb, alpha);
    draw_aa_line(fb, cx - 2.2 * s, cy - 6.0 * s, cx - 2.2 * s, cy - 4.2 * s, sw, rgb, alpha);
    draw_aa_line(fb, cx + 2.2 * s, cy - 6.0 * s, cx + 2.2 * s, cy - 4.2 * s, sw, rgb, alpha);
    draw_rounded_border(
        fb,
        (cx - 4.6 * s) as i32,
        (cy - 4.0 * s) as i32,
        (9.2 * s).round().max(6.0) as i32,
        (11.0 * s).round().max(7.0) as i32,
        1.8 * s,
        rgb,
        alpha,
    );
    draw_aa_line(fb, cx - 1.6 * s, cy - 1.2 * s, cx - 1.6 * s, cy + 4.2 * s, sw * 0.88, rgb, alpha);
    draw_aa_line(fb, cx + 1.6 * s, cy - 1.2 * s, cx + 1.6 * s, cy + 4.2 * s, sw * 0.88, rgb, alpha);
}

/// Sculpted macOS-grade frosted-titanium Dock Trash basket (replaces sterile 1px wireframe!).
pub fn draw_dock_trash_icon(fb: &mut [u8; FB_LEN], ix: i32, iy: i32, sz: i32, has_items: bool, is_light: bool) {
    let szf = sz as f32;
    let cx = ix as f32 + szf * 0.5;
    let cy = iy as f32 + szf * 0.5;
    let sc = (szf / 48.0).max(0.45);
    let sq = (40.0 * sc).round().max(16.0) as i32;
    let sqx = (cx - sq as f32 * 0.5).round() as i32;
    let sqy = (cy - sq as f32 * 0.5).round() as i32;
    let sqr = (9.2 * sc).max(4.0);
    // Clean neutral contact shadow + frosted titanium squircle backdrop
    fill_rounded_rect(fb, sqx + 1, sqy + (2.5 * sc).round().max(1.0) as i32, sq, sq, sqr, 0x050912, if is_light { 30 } else { 48 });
    let (top_c, bot_c, bdr_c) = if is_light {
        (0xF1F5F9u32, 0xCBD5E1u32, 0x94A3B8u32)
    } else {
        (0x334155u32, 0x1E293Bu32, 0x94A3B8u32)
    };
    draw_glass_panel_specular(fb, sqx, sqy, sq, sq, sqr, top_c, bot_c, 250, bdr_c, 165);
    // Optional crumpled white paper sheets peeking inside basket when non-empty
    let rim_y = cy - 9.0 * sc;
    if has_items {
        fill_aa_circle(fb, cx - 4.2 * sc, rim_y + 2.5 * sc, 5.2 * sc, 0xFFFFFF, 235);
        fill_aa_circle(fb, cx + 3.8 * sc, rim_y + 1.8 * sc, 4.8 * sc, 0xE2E8F0, 235);
        fill_aa_circle(fb, cx, rim_y + 3.2 * sc, 4.5 * sc, 0xF8FAFC, 240);
    }
    // Tapered translucent metallic basket silhouette
    let top_w = 11.5 * sc;
    let bot_w = 8.4 * sc;
    let top_y = (rim_y + 1.5 * sc).round() as i32;
    let bot_y = (cy + 13.5 * sc).round() as i32;
    let span_y = (bot_y - top_y).max(1) as f32;
    let (body_c, rib_c, rim_c) = if is_light {
        (0x94A3B8u32, 0x475569u32, 0x64748Bu32)
    } else {
        (0x94A3B8u32, 0xE2E8F0u32, 0xCBD5E1u32)
    };
    for py in top_y..=bot_y {
        if py < 0 || py >= HEIGHT as i32 {
            continue;
        }
        let t = (py - top_y) as f32 / span_y;
        let hw = top_w + (bot_w - top_w) * t;
        let x0 = (cx - hw).round() as i32;
        let x1 = (cx + hw).round() as i32;
        fill_rect_alpha(fb, x0, py, (x1 - x0).max(1), 1, body_c, if is_light { 170 } else { 112 });
    }
    // Sculpted side edges, bottom base, and metallic top oval rim
    draw_aa_line(fb, cx - top_w, top_y as f32, cx - bot_w, bot_y as f32, (1.1 * sc).max(0.75), rim_c, 230);
    draw_aa_line(fb, cx + top_w, top_y as f32, cx + bot_w, bot_y as f32, (1.1 * sc).max(0.75), rim_c, 230);
    draw_aa_line(fb, cx - bot_w, bot_y as f32, cx + bot_w, bot_y as f32, (1.1 * sc).max(0.75), rim_c, 230);
    // 3 vertical mesh ribs tapering neatly inside the basket
    for &f in &[-0.45f32, 0.0, 0.45] {
        draw_aa_line(
            fb,
            cx + top_w * f,
            (top_y + 3) as f32,
            cx + bot_w * f,
            (bot_y - 2) as f32,
            (0.85 * sc).max(0.65),
            rib_c,
            185,
        );
    }
    // Crisp brushed metallic top lip
    fill_rounded_rect(
        fb,
        (cx - top_w - 1.5 * sc).round() as i32,
        (rim_y - 0.5 * sc).round() as i32,
        ((top_w + 1.5 * sc) * 2.0).round() as i32,
        (3.4 * sc).round().max(2.0) as i32,
        1.7 * sc,
        if is_light { 0x64748B } else { 0xCBD5E1 },
        245,
    );
}

/// Clean `1.5px` monochrome Trash can outline symbol.
pub fn draw_sym_trash(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_sym_trash_scaled(fb, cx, cy, 1.0, rgb, rgb, alpha, false);
}

/// Clean `1.5px` monochrome Apple Notes `square.and.pencil` symbol.
pub fn draw_sym_new_note(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 6.0, cy - 5.0, cx + 0.5, cy - 5.0, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 6.0, cy - 5.0, cx - 6.0, cy + 6.0, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 6.0, cy + 6.0, cx + 5.0, cy + 6.0, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 5.0, cy + 6.0, cx + 5.0, cy - 0.5, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 1.5, cy + 1.5, cx + 6.2, cy - 6.2, 0.82, rgb, alpha);
}

/// Clean `1.5px` monochrome Checklist symbol.
pub fn draw_sym_checklist(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 6.0, cy - 3.0, cx - 4.2, cy - 1.2, 0.75, rgb, alpha);
    draw_aa_line(fb, cx - 4.2, cy - 1.2, cx - 1.8, cy - 4.5, 0.75, rgb, alpha);
    draw_aa_line(fb, cx + 0.5, cy - 2.8, cx + 6.5, cy - 2.8, 0.78, rgb, alpha);
    draw_rounded_border(fb, (cx - 6.0) as i32, (cy + 1.0) as i32, 4, 4, 1.0, rgb, alpha);
    draw_aa_line(fb, cx + 0.5, cy + 3.0, cx + 6.5, cy + 3.0, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome Sun / Display Brightness symbol.
pub fn draw_sym_display(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 3.5) as i32, (cy - 3.5) as i32, 7, 7, 3.5, rgb, alpha);
    for k in 0..8 {
        let ang = (k as f32) * std::f32::consts::FRAC_PI_4;
        draw_aa_line(
            fb,
            cx + ang.cos() * 5.2,
            cy + ang.sin() * 5.2,
            cx + ang.cos() * 7.0,
            cy + ang.sin() * 7.0,
            0.72,
            rgb,
            alpha,
        );
    }
}

/// Clean `1.5px` monochrome Bluetooth rune symbol.
pub fn draw_sym_bluetooth(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx, cy - 6.5, cx, cy + 6.5, 0.78, rgb, alpha);
    draw_aa_line(fb, cx, cy - 6.5, cx + 4.2, cy - 3.0, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 4.2, cy - 3.0, cx - 4.0, cy + 3.0, 0.78, rgb, alpha);
    draw_aa_line(fb, cx, cy + 6.5, cx + 4.2, cy + 3.0, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 4.2, cy + 3.0, cx - 4.0, cy - 3.0, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome Shield outline symbol.
pub fn draw_sym_shield(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_sym_shield_scaled(fb, cx, cy, 6.8, 0.78, rgb, alpha);
}

fn draw_sym_shield_scaled(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    r: f32,
    sw: f32,
    rgb: u32,
    alpha: u8,
) {
    let pts = [
        (cx, cy - r),
        (cx + r * 0.82, cy - r * 0.56),
        (cx + r * 0.76, cy + r * 0.28),
        (cx, cy + r),
        (cx - r * 0.76, cy + r * 0.28),
        (cx - r * 0.82, cy - r * 0.56),
    ];
    for i in 0..6 {
        let a = pts[i];
        let b = pts[(i + 1) % 6];
        draw_aa_line(fb, a.0, a.1, b.0, b.1, sw, rgb, alpha);
    }
}

/// Clean `1.5px` monochrome circular update / refresh arrow (`arrow.triangle.2.circlepath`).
pub fn draw_sym_refresh(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    let r = 5.8f32;
    let mut prev = None;
    for step in 0..=14 {
        let ang = -std::f32::consts::FRAC_PI_2 + (step as f32 / 14.0) * (std::f32::consts::TAU * 0.78);
        let px = cx + ang.cos() * r;
        let py = cy + ang.sin() * r;
        if let Some((lx, ly)) = prev {
            draw_aa_line(fb, lx, ly, px, py, 0.78, rgb, alpha);
        }
        prev = Some((px, py));
    }
    draw_aa_line(fb, cx + 1.2, cy - 6.0, cx + 4.4, cy - 5.2, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 4.4, cy - 5.2, cx + 3.2, cy - 2.0, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome Appearance (`circle.lefthalf.filled`) symbol.
pub fn draw_sym_palette(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 6.0) as i32, (cy - 6.0) as i32, 12, 12, 6.0, rgb, alpha);
    draw_aa_line(fb, cx, cy - 5.5, cx, cy + 5.5, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 2.4, cy - 3.6, cx - 2.4, cy + 3.6, 1.3, rgb, (alpha as u32 * 70 / 100) as u8);
}

/// Clean `1.5px` monochrome General / Settings gear ring symbol.
pub fn draw_sym_general(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_sym_general_scaled(fb, cx, cy, 6.2, 0.78, rgb, alpha);
}

fn draw_sym_general_scaled(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    r: f32,
    sw: f32,
    rgb: u32,
    alpha: u8,
) {
    let outer = (r * 1.45).round().max(6.0) as i32;
    draw_rounded_border(
        fb,
        (cx - outer as f32 * 0.5) as i32,
        (cy - outer as f32 * 0.5) as i32,
        outer,
        outer,
        outer as f32 * 0.5,
        rgb,
        alpha,
    );
    let inner = (r * 0.65).round().max(3.0) as i32;
    draw_rounded_border(
        fb,
        (cx - inner as f32 * 0.5) as i32,
        (cy - inner as f32 * 0.5) as i32,
        inner,
        inner,
        inner as f32 * 0.5,
        rgb,
        alpha,
    );
    for k in 0..8 {
        let ang = (k as f32) * std::f32::consts::FRAC_PI_4;
        draw_aa_line(
            fb,
            cx + ang.cos() * (r * 0.76),
            cy + ang.sin() * (r * 0.76),
            cx + ang.cos() * r,
            cy + ang.sin() * r,
            sw * 1.05,
            rgb,
            alpha,
        );
    }
}

/// Clean `1.5px` monochrome Pulse / Activity waveform symbol.
#[allow(dead_code)]
pub fn draw_sym_pulse(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 6.5, cy + 0.5, cx - 3.0, cy + 0.5, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 3.0, cy + 0.5, cx - 1.2, cy - 4.8, 0.78, rgb, alpha);
    draw_aa_line(fb, cx - 1.2, cy - 4.8, cx + 1.4, cy + 4.8, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 1.4, cy + 4.8, cx + 3.2, cy + 0.5, 0.78, rgb, alpha);
    draw_aa_line(fb, cx + 3.2, cy + 0.5, cx + 6.5, cy + 0.5, 0.78, rgb, alpha);
}

/// Ultra-refined thin circular macOS/Windows 11 spinning progress ring (for Software Update checking).
pub fn draw_sym_spinner(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, r: f32, tick_ms: u64, rgb: u32) {
    let base_ang = ((tick_ms % 1000) as f32 / 1000.0) * std::f32::consts::TAU;
    let segs = 20usize;
    let sweep = std::f32::consts::TAU * 0.72;
    let mut prev = None;
    for i in 0..=segs {
        let t = i as f32 / segs as f32;
        let ang = base_ang + t * sweep;
        let px = cx + ang.cos() * r;
        let py = cy + ang.sin() * r;
        if let Some((lx, ly)) = prev {
            let a = (25.0 + t * 230.0) as u8;
            draw_aa_line(fb, lx, ly, px, py, 1.05, rgb, a);
        }
        prev = Some((px, py));
    }
}

/// Clean `1.5px` monochrome Miller Columns (3 vertical panes) view icon.
pub fn draw_sym_columns(fb: &mut [u8; FB_LEN], x: i32, y: i32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, x, y, 13, 12, 2.0, rgb, alpha);
    fill_rect_alpha(fb, x + 4, y + 1, 1, 10, rgb, alpha);
    fill_rect_alpha(fb, x + 8, y + 1, 1, 10, rgb, alpha);
}

/// Clean `1.5px` monochrome Gallery View (stage + bottom filmstrip) icon.
pub fn draw_sym_gallery(fb: &mut [u8; FB_LEN], x: i32, y: i32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, x, y, 13, 8, 1.8, rgb, alpha);
    fill_rect_alpha(fb, x + 1, y + 10, 3, 2, rgb, alpha);
    fill_rect_alpha(fb, x + 5, y + 10, 3, 2, rgb, alpha);
    fill_rect_alpha(fb, x + 9, y + 10, 3, 2, rgb, alpha);
}

/// Clean `1.5px` monochrome Recents clock icon.
pub fn draw_sym_clock_sm(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 5.5) as i32, (cy - 5.5) as i32, 11, 11, 5.5, rgb, alpha);
    draw_aa_line(fb, cx, cy, cx, cy - 3.2, 0.78, rgb, alpha);
    draw_aa_line(fb, cx, cy, cx + 2.6, cy + 1.4, 0.78, rgb, alpha);
}

/// Clean `1.5px` monochrome Disk / Drive icon for `Locations`.
pub fn draw_sym_drive(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 6.0) as i32, (cy - 4.0) as i32, 12, 8, 2.0, rgb, alpha);
    fill_aa_circle(fb, cx + 3.0, cy + 0.5, 1.1, rgb, alpha);
}

/// Clean `1.5px` monochrome Remote Server / SFTP globe icon for `Locations`.
pub fn draw_sym_server(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 5.5) as i32, (cy - 5.5) as i32, 11, 11, 5.5, rgb, alpha);
    draw_aa_line(fb, cx - 5.0, cy, cx + 5.0, cy, 0.72, rgb, alpha);
    draw_aa_line(fb, cx, cy - 5.0, cx, cy + 5.0, 0.72, rgb, alpha);
}

/// Clean `1.5px` monochrome macOS Eject (`⏏`) symbol.
pub fn draw_sym_eject(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 4.0, cy + 0.5, cx, cy - 3.8, 0.85, rgb, alpha);
    draw_aa_line(fb, cx, cy - 3.8, cx + 4.0, cy + 0.5, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 4.0, cy + 0.5, cx + 4.0, cy + 0.5, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 4.0, cy + 3.4, cx + 4.0, cy + 3.4, 0.95, rgb, alpha);
}

/// Clean `1.5px` monochrome Smart Folder (gear-badge folder) icon.
pub fn draw_sym_smart_folder(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 6.0) as i32, (cy - 4.0) as i32, 12, 9, 2.0, rgb, alpha);
    draw_aa_line(fb, cx - 5.5, cy - 4.0, cx - 1.5, cy - 4.0, 0.9, rgb, alpha);
    draw_rounded_border(fb, (cx - 2.0) as i32, (cy - 1.0) as i32, 4, 4, 2.0, rgb, alpha);
}

/// Minimal `18px` macOS Finder circular Progress Pie shown in the top toolbar ONLY while transfers run!
pub fn draw_progress_pie(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, r: f32, pct: u8, rgb: u32) {
    let d = (r * 2.0).round() as i32;
    draw_rounded_border(fb, (cx - r) as i32, (cy - r) as i32, d, d, r, rgb, 195);
    let sweep = (pct.min(100) as f32 / 100.0) * std::f32::consts::TAU;
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let inner_r = (r - 2.2).max(2.0);
    let x0 = (cx - inner_r - 1.0).floor().max(0.0) as usize;
    let y0 = (cy - inner_r - 1.0).floor().max(0.0) as usize;
    let x1 = (cx + inner_r + 1.0).ceil().min(WIDTH as f32) as usize;
    let y1 = (cy + inner_r + 1.0).ceil().min(HEIGHT as f32) as usize;
    for py in y0..y1 {
        let dy = py as f32 + 0.5 - cy;
        let row = py * WIDTH * 4;
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist <= inner_r {
                // Angle starting at 12 o'clock clockwise
                let mut ang = dx.atan2(-dy);
                if ang < 0.0 {
                    ang += std::f32::consts::TAU;
                }
                if ang <= sweep {
                    let cov = ((inner_r - dist + 0.5).clamp(0.0, 1.0) * 235.0) as u32;
                    blend_px(fb, row + px * 4, sr, sg, sb, cov);
                }
            }
        }
    }
}

/// Clean `1.5px` monochrome Keyboard & Mouse icon for Settings sidebar.
pub fn draw_sym_keyboard(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 6.5) as i32, (cy - 4.0) as i32, 13, 8, 2.0, rgb, alpha);
    fill_aa_circle(fb, cx - 3.5, cy - 1.2, 0.85, rgb, alpha);
    fill_aa_circle(fb, cx, cy - 1.2, 0.85, rgb, alpha);
    fill_aa_circle(fb, cx + 3.5, cy - 1.2, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 3.5, cy + 1.6, cx + 3.5, cy + 1.6, 0.85, rgb, alpha);
}

/// Clean `1.5px` monochrome Power / Energy bolt icon for Settings sidebar.
pub fn draw_sym_bolt(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx + 1.0, cy - 5.5, cx - 3.2, cy + 0.4, 0.88, rgb, alpha);
    draw_aa_line(fb, cx - 3.2, cy + 0.4, cx + 0.8, cy + 0.4, 0.88, rgb, alpha);
    draw_aa_line(fb, cx + 0.8, cy + 0.4, cx - 1.2, cy + 5.5, 0.88, rgb, alpha);
    draw_aa_line(fb, cx - 1.2, cy + 5.5, cx + 3.2, cy - 0.5, 0.88, rgb, alpha);
}

/// Clean `1.5px` monochrome User Silhouette inside ring for signed-out Ammqr Account card.
pub fn draw_sym_user(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 2.6) as i32, (cy - 5.2) as i32, 6, 6, 3.0, rgb, alpha);
    draw_aa_line(fb, cx - 5.0, cy + 5.2, cx - 3.0, cy + 2.4, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 3.0, cy + 2.4, cx + 3.0, cy + 2.4, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + 3.0, cy + 2.4, cx + 5.0, cy + 5.2, 0.85, rgb, alpha);
}

/// Clean `1.5px` monochrome Search magnifying glass for Settings pill input.
pub fn draw_sym_search_sm(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 4.8) as i32, (cy - 4.8) as i32, 9, 9, 4.5, rgb, alpha);
    draw_aa_line(fb, cx + 2.4, cy + 2.4, cx + 5.4, cy + 5.4, 0.9, rgb, alpha);
}

/// Crisp geometric Diamond (`◈`) vector glyph — zero tofu boxes in any font.
pub fn draw_sym_diamond(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, r: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx, cy - r, cx + r, cy, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + r, cy, cx, cy + r, 0.85, rgb, alpha);
    draw_aa_line(fb, cx, cy + r, cx - r, cy, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - r, cy, cx, cy - r, 0.85, rgb, alpha);
    fill_aa_circle(fb, cx, cy, (r * 0.34).max(1.2), rgb, alpha);
}

/// Ribbon-less True Metallic Precision Engineering Seal (`0..12`: Gold, Silver, Titanium!).
#[allow(clippy::too_many_arguments)]
pub fn draw_sym_signet_seal_themed(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    r: f32,
    variant: u8,
    metal_rgb: u32,
    unlocked: bool,
    _accent_rgb: u32,
    is_light: bool,
) {
    let d = (r * 2.0).round() as i32;
    let ox = (cx - r).round() as i32;
    let oy = (cy - r).round() as i32;
    // Detect metallic tier from true RGB (Gold = warm amber-gold, Silver = cool white-platinum, Titanium = gunmetal blue-steel)
    let is_gold = ((metal_rgb >> 16) & 0xFF) > 0xC8 && (metal_rgb & 0xFF) < 0x80;
    let is_silver = ((metal_rgb >> 16) & 0xFF) > 0xC0 && (metal_rgb & 0xFF) > 0xC0;

    if unlocked {
        // Soft ground contact shadow
        fill_aa_circle(fb, cx, cy + 1.5, r + 0.6, 0x000000, if is_light { 34 } else { 85 });
        let (bezel_col, enamel_col, sheen_col, rim_hi, crest_col) = if is_gold {
            (0xE2B54B, 0x261B0A, 0xF59E0B, 0xFEF3C7, 0xFDE68A)
        } else if is_silver {
            (0xCBD5E1, 0x1A2332, 0x94A3B8, 0xFFFFFF, 0xF8FAFC)
        } else {
            (0x7C93B0, 0x121A26, 0x64748B, 0xCBD5E1, 0xDCE7F5)
        };
        // Sculpted metallic outer bezel + deep enamel core + metallic top gleam + inner fillet ring
        fill_aa_circle(fb, cx, cy, r, bezel_col, 255);
        fill_aa_circle(fb, cx, cy, (r - 2.6).max(4.0), enamel_col, 255);
        fill_aa_circle(fb, cx, cy - r * 0.22, (r * 0.62).max(3.0), sheen_col, if is_gold { 58 } else { 44 });
        draw_ring_glow(fb, cx, cy, r - 0.6, 1.1, rim_hi, 210);
        draw_ring_glow(fb, cx, cy, (r - 3.2).max(3.5), 1.0, bezel_col, 195);
        let _ = (ox, oy, d, crest_col);
    } else if is_light {
        fill_aa_circle(fb, cx, cy, r, 0xE2E8F0, 235);
        draw_ring_glow(fb, cx, cy, r - 0.6, 1.0, 0x94A3B8, 130);
    } else {
        fill_aa_circle(fb, cx, cy, r, 0x1A1F2B, 225);
        draw_ring_glow(fb, cx, cy, r - 0.6, 1.0, 0x64748B, 68);
    }

    let ink = if unlocked {
        if is_gold { 0xFDE68A } else if is_silver { 0xF8FAFC } else { 0xD8E5F4 }
    } else if is_light {
        0x64748B
    } else {
        0x7C889B
    };
    let a: u8 = if unlocked { 252 } else { 165 };
    let s = r * 0.46;
    match variant % 12 {
        0 => {
            // First Light: 4-point star + radiant core
            draw_aa_line(fb, cx, cy - s, cx, cy + s, 0.9, ink, a);
            draw_aa_line(fb, cx - s, cy, cx + s, cy, 0.9, ink, a);
            draw_aa_line(fb, cx - s * 0.56, cy - s * 0.56, cx + s * 0.56, cy + s * 0.56, 0.75, ink, a);
            draw_aa_line(fb, cx + s * 0.56, cy - s * 0.56, cx - s * 0.56, cy + s * 0.56, 0.75, ink, a);
            fill_aa_circle(fb, cx, cy, s * 0.26, ink, a);
        }
        1 => {
            // Bare-Metal Sovereign: monolith diamond + inner pillar
            draw_sym_diamond(fb, cx, cy, s, ink, a);
            draw_aa_line(fb, cx, cy - s * 0.68, cx, cy + s * 0.68, 0.85, ink, a);
        }
        2 => {
            // Alchemist: authentic dual upright + inverted transmutation triangles
            draw_aa_line(fb, cx, cy - s * 0.95, cx + s * 0.84, cy + s * 0.55, 0.85, ink, a);
            draw_aa_line(fb, cx + s * 0.84, cy + s * 0.55, cx - s * 0.84, cy + s * 0.55, 0.85, ink, a);
            draw_aa_line(fb, cx - s * 0.84, cy + s * 0.55, cx, cy - s * 0.95, 0.85, ink, a);
            draw_aa_line(fb, cx - s * 0.62, cy - s * 0.34, cx + s * 0.62, cy - s * 0.34, 0.75, ink, a);
            draw_aa_line(fb, cx - s * 0.62, cy - s * 0.34, cx, cy + s * 0.78, 0.75, ink, a);
            draw_aa_line(fb, cx + s * 0.62, cy - s * 0.34, cx, cy + s * 0.78, 0.75, ink, a);
        }
        3 => {
            // Bridge Builder: Roman arch span + keystone
            draw_aa_line(fb, cx - s, cy + s * 0.55, cx + s, cy + s * 0.55, 0.9, ink, a);
            draw_aa_line(fb, cx - s * 0.85, cy + s * 0.55, cx - s * 0.5, cy - s * 0.45, 0.85, ink, a);
            draw_aa_line(fb, cx - s * 0.5, cy - s * 0.45, cx + s * 0.5, cy - s * 0.45, 0.85, ink, a);
            draw_aa_line(fb, cx + s * 0.5, cy - s * 0.45, cx + s * 0.85, cy + s * 0.55, 0.85, ink, a);
            draw_aa_line(fb, cx, cy - s * 0.45, cx, cy + s * 0.55, 0.78, ink, a);
        }
        4 => {
            // Timekeeper: geometric hourglass
            draw_aa_line(fb, cx - s * 0.75, cy - s * 0.8, cx + s * 0.75, cy - s * 0.8, 0.9, ink, a);
            draw_aa_line(fb, cx - s * 0.75, cy + s * 0.8, cx + s * 0.75, cy + s * 0.8, 0.9, ink, a);
            draw_aa_line(fb, cx - s * 0.7, cy - s * 0.8, cx + s * 0.7, cy + s * 0.8, 0.85, ink, a);
            draw_aa_line(fb, cx + s * 0.7, cy - s * 0.8, cx - s * 0.7, cy + s * 0.8, 0.85, ink, a);
        }
        5 => {
            // Remote Navigator: crisp centered orbital compass meridian
            draw_ring_glow(fb, cx, cy, s * 0.82, 1.0, ink, a);
            draw_aa_line(fb, cx - s, cy, cx + s, cy, 0.78, ink, a);
            draw_aa_line(fb, cx, cy - s, cx, cy + s, 0.78, ink, a);
            fill_aa_circle(fb, cx + s * 0.42, cy - s * 0.42, 1.8, ink, a);
        }
        6 => {
            // Artisan: complete 3D isometric cube prism (outer hex + all 3 inner Y-ridges!)
            draw_aa_line(fb, cx, cy - s, cx + s * 0.85, cy - s * 0.42, 0.85, ink, a);
            draw_aa_line(fb, cx + s * 0.85, cy - s * 0.42, cx + s * 0.85, cy + s * 0.48, 0.85, ink, a);
            draw_aa_line(fb, cx + s * 0.85, cy + s * 0.48, cx, cy + s, 0.85, ink, a);
            draw_aa_line(fb, cx, cy + s, cx - s * 0.85, cy + s * 0.48, 0.85, ink, a);
            draw_aa_line(fb, cx - s * 0.85, cy + s * 0.48, cx - s * 0.85, cy - s * 0.42, 0.85, ink, a);
            draw_aa_line(fb, cx - s * 0.85, cy - s * 0.42, cx, cy - s, 0.85, ink, a);
            draw_aa_line(fb, cx - s * 0.85, cy - s * 0.42, cx, cy + 0.4, 0.78, ink, a);
            draw_aa_line(fb, cx + s * 0.85, cy - s * 0.42, cx, cy + 0.4, 0.78, ink, a);
            draw_aa_line(fb, cx, cy + 0.4, cx, cy + s, 0.78, ink, a);
        }
        7 => {
            // Lean Purist: minimalist concentric precision rings + pure core (zero prohibited-sign look!)
            draw_ring_glow(fb, cx, cy, s * 0.84, 1.05, ink, a);
            draw_ring_glow(fb, cx, cy, s * 0.44, 0.9, ink, a);
            fill_aa_circle(fb, cx, cy, s * 0.16, ink, a);
        }
        8 => {
            // Iron Stability: classical Roman shield + vertical spine
            draw_aa_line(fb, cx - s * 0.75, cy - s * 0.7, cx + s * 0.75, cy - s * 0.7, 0.9, ink, a);
            draw_aa_line(fb, cx - s * 0.75, cy - s * 0.7, cx - s * 0.65, cy + s * 0.2, 0.85, ink, a);
            draw_aa_line(fb, cx + s * 0.75, cy - s * 0.7, cx + s * 0.65, cy + s * 0.2, 0.85, ink, a);
            draw_aa_line(fb, cx - s * 0.65, cy + s * 0.2, cx, cy + s * 0.9, 0.9, ink, a);
            draw_aa_line(fb, cx + s * 0.65, cy + s * 0.2, cx, cy + s * 0.9, 0.9, ink, a);
            draw_aa_line(fb, cx, cy - s * 0.5, cx, cy + s * 0.6, 0.78, ink, a);
        }
        9 => {
            // Vanguard: forward double-chevron spearhead
            draw_aa_line(fb, cx - s * 0.75, cy + s * 0.25, cx, cy - s * 0.75, 0.9, ink, a);
            draw_aa_line(fb, cx + s * 0.75, cy + s * 0.25, cx, cy - s * 0.75, 0.9, ink, a);
            draw_aa_line(fb, cx - s * 0.55, cy + s * 0.75, cx, cy + s * 0.05, 0.85, ink, a);
            draw_aa_line(fb, cx + s * 0.55, cy + s * 0.75, cx, cy + s * 0.05, 0.85, ink, a);
        }
        10 => {
            // Open Beacon: radiant lighthouse tower + 3 beacon beams
            draw_aa_line(fb, cx, cy - s * 0.1, cx, cy + s * 0.85, 0.95, ink, a);
            draw_aa_line(fb, cx - s * 0.5, cy + s * 0.85, cx + s * 0.5, cy + s * 0.85, 0.9, ink, a);
            fill_aa_circle(fb, cx, cy - s * 0.35, s * 0.26, ink, a);
            draw_aa_line(fb, cx - s * 0.9, cy - s * 0.6, cx - s * 0.45, cy - s * 0.4, 0.8, ink, a);
            draw_aa_line(fb, cx + s * 0.9, cy - s * 0.6, cx + s * 0.45, cy - s * 0.4, 0.8, ink, a);
            draw_aa_line(fb, cx, cy - s * 1.0, cx, cy - s * 0.68, 0.8, ink, a);
        }
        _ => {
            // Founding Citizen (MMXXVI): imperial twin-diamond laurel seal
            draw_sym_diamond(fb, cx, cy, s * 0.92, ink, a);
            draw_sym_diamond(fb, cx, cy, s * 0.48, ink, a);
        }
    }
}

/// Centered Theme-Harmonized Circular Emblem for `Settings -> Software Update` (with proportional arc & status badge!).
#[allow(clippy::too_many_arguments)]
pub fn draw_software_update_emblem_themed(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    r: f32,
    tick_ms: u64,
    spinning: bool,
    accent: u32,
    is_light: bool,
) {
    // Soft ambient elevation shadow
    fill_aa_circle(fb, cx, cy + 2.0, r + 1.0, 0x000000, if is_light { 24 } else { 78 });
    // Brushed frosted medallion + subtle accent glow ring
    fill_aa_circle(fb, cx, cy, r, if is_light { 0xFFFFFF } else { 0x1E2532 }, 252);
    fill_aa_circle(fb, cx, cy, r * 0.85, if is_light { 0xF4F7FB } else { 0x121823 }, 255);
    draw_ring_glow(fb, cx, cy, r * 0.86, 1.5, accent, 190);
    // Clean proportional orbital refresh arc (40 segments, matched arrow color & subtle wings!)
    let ar = r * 0.42;
    let base_ang = if spinning {
        ((tick_ms % 900) as f32 / 900.0) * std::f32::consts::TAU
    } else {
        -0.45
    };
    let start_a = base_ang;
    let sweep = 4.75;
    let segs = 40usize;
    let arc_col = if spinning { accent } else if is_light { 0x0F172A } else { 0xF8FAFC };
    for i in 0..segs {
        let t0 = start_a + (i as f32 / segs as f32) * sweep;
        let t1 = start_a + ((i + 1) as f32 / segs as f32) * sweep;
        draw_aa_line(
            fb,
            cx + t0.cos() * ar,
            cy + t0.sin() * ar,
            cx + t1.cos() * ar,
            cy + t1.sin() * ar,
            1.35,
            arc_col,
            242,
        );
    }
    let tip_a = start_a + sweep;
    let tx = cx + tip_a.cos() * ar;
    let ty = cy + tip_a.sin() * ar;
    let tang_x = -tip_a.sin();
    let tang_y = tip_a.cos();
    let norm_x = tip_a.cos();
    let norm_y = tip_a.sin();
    let back_x = tx - tang_x * 4.4;
    let back_y = ty - tang_y * 4.4;
    draw_aa_line(fb, tx, ty, back_x + norm_x * 3.1, back_y + norm_y * 3.1, 1.35, arc_col, 248);
    draw_aa_line(fb, tx, ty, back_x - norm_x * 3.1, back_y - norm_y * 3.1, 1.35, arc_col, 248);
    // Subtle emerald verified check badge on lower-right rim when idle
    if !spinning {
        let bx = cx + r * 0.66;
        let by = cy + r * 0.66;
        fill_aa_circle(fb, bx, by, 8.5, if is_light { 0xFFFFFF } else { 0x161D2A }, 255);
        fill_aa_circle(fb, bx, by, 6.8, 0x22C55E, 255);
        draw_aa_line(fb, bx - 3.0, by + 0.3, bx - 0.8, by + 2.6, 1.15, 0xFFFFFF, 255);
        draw_aa_line(fb, bx - 0.8, by + 2.6, bx + 3.2, by - 2.2, 1.15, 0xFFFFFF, 255);
    }
}

/// Crisp Bluetooth device medallion glyph (`0=Headphones, 1=Keyboard, 2=Mouse, 3=Speaker`).
#[allow(dead_code)]
pub fn draw_sym_bt_device(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, dev_kind: u8, rgb: u32, alpha: u8) {
    match dev_kind {
        0 => {
            // Studio Headphones: curved headband arch + twin earcups
            let r = 5.4f32;
            for s in 0..10 {
                let a0 = std::f32::consts::PI + (s as f32 / 10.0) * std::f32::consts::PI;
                let a1 = std::f32::consts::PI + ((s + 1) as f32 / 10.0) * std::f32::consts::PI;
                draw_aa_line(fb, cx + a0.cos() * r, cy + a0.sin() * r, cx + a1.cos() * r, cy + a1.sin() * r, 0.95, rgb, alpha);
            }
            fill_rounded_rect(fb, (cx - 6.8).round() as i32, (cy - 0.5).round() as i32, 3, 6, 1.4, rgb, alpha);
            fill_rounded_rect(fb, (cx + 4.0).round() as i32, (cy - 0.5).round() as i32, 3, 6, 1.4, rgb, alpha);
        }
        1 => draw_sym_keyboard(fb, cx, cy, rgb, alpha),
        2 => {
            // Precision Mouse: sleek rounded body + scroll wheel tick
            draw_rounded_border(fb, (cx - 4.0).round() as i32, (cy - 6.0).round() as i32, 8, 12, 4.0, rgb, alpha);
            draw_aa_line(fb, cx, cy - 3.6, cx, cy - 1.2, 0.95, rgb, alpha);
        }
        _ => {
            // Wireless Speaker: rounded cabinet + twin driver circles
            draw_rounded_border(fb, (cx - 4.5).round() as i32, (cy - 6.0).round() as i32, 9, 12, 2.2, rgb, alpha);
            fill_aa_circle(fb, cx, cy - 2.6, 1.2, rgb, alpha);
            draw_ring_glow(fb, cx, cy + 2.2, 2.2, 0.9, rgb, alpha);
        }
    }
}

/// Crisp anti-aliased `1.4px` SF-Symbol magnifying glass search glyph (matched ring & handle weight!).
pub fn draw_icon_search(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, r: f32, rgb: u32, alpha: u8) {
    let lx = cx - 0.8;
    let ly = cy - 0.8;
    draw_ring_glow(fb, lx, ly, r, 1.35, rgb, alpha);
    let h0 = r * 0.72;
    let h1 = r * 1.46;
    draw_aa_line(fb, lx + h0, ly + h0, lx + h1, ly + h1, 0.82, rgb, alpha);
}

/// Crisp 16x13 vector folder glyph for sidebars and list rows.
pub fn draw_icon_folder_sm(fb: &mut [u8; FB_LEN], x: i32, y: i32, rgb: u32, alpha: u8) {
    fill_rounded_rect(fb, x, y, 7, 4, 1.5, rgb, alpha);
    fill_rounded_rect(fb, x, y + 3, 16, 10, 2.5, rgb, alpha);
    fill_rounded_rect(fb, x + 1, y + 5, 14, 1, 0.5, 0xFFFFFF, 70);
}

/// Crisp 13x15 vector file document glyph.
pub fn draw_icon_file_sm(fb: &mut [u8; FB_LEN], x: i32, y: i32, accent: u32, alpha: u8) {
    fill_rounded_rect(fb, x, y, 13, 15, 2.5, 0x26262F, alpha);
    draw_rounded_border(fb, x, y, 13, 15, 2.5, accent, alpha);
    fill_rect_alpha(fb, x + 3, y + 5, 7, 1, accent, alpha);
    fill_rect_alpha(fb, x + 3, y + 8, 6, 1, 0xD0CCC4, 190);
    fill_rect_alpha(fb, x + 3, y + 11, 5, 1, 0x9C9890, 170);
}

/// Crisp 15x15 vector package cube glyph for `.deb`/`.rpm`/`.aqp` rows.
pub fn draw_icon_pkg_sm(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    let r = 6.5;
    let top = (cx, cy - r);
    let bot = (cx, cy + r);
    let tl = (cx - r * 0.88, cy - r * 0.44);
    let tr = (cx + r * 0.88, cy - r * 0.44);
    let bl = (cx - r * 0.88, cy + r * 0.44);
    let br = (cx + r * 0.88, cy + r * 0.44);
    draw_aa_line(fb, top.0, top.1, tr.0, tr.1, 0.95, rgb, alpha);
    draw_aa_line(fb, tr.0, tr.1, br.0, br.1, 0.95, rgb, alpha);
    draw_aa_line(fb, br.0, br.1, bot.0, bot.1, 0.95, rgb, alpha);
    draw_aa_line(fb, bot.0, bot.1, bl.0, bl.1, 0.95, rgb, alpha);
    draw_aa_line(fb, bl.0, bl.1, tl.0, tl.1, 0.95, rgb, alpha);
    draw_aa_line(fb, tl.0, tl.1, top.0, top.1, 0.95, rgb, alpha);
    draw_aa_line(fb, tl.0, tl.1, cx, cy, 0.85, rgb, 180);
    draw_aa_line(fb, tr.0, tr.1, cx, cy, 0.85, rgb, 180);
    draw_aa_line(fb, cx, cy, bot.0, bot.1, 0.9, rgb, 210);
}

/// Crisp vector hexagonal security shield with inner telemetry check/pulse accent.
pub fn draw_icon_shield_sm(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, r: f32, rim: u32, pulse: u32) {
    let pts = [
        (cx, cy - r),
        (cx + r * 0.86, cy - r * 0.48),
        (cx + r * 0.86, cy + r * 0.48),
        (cx, cy + r),
        (cx - r * 0.86, cy + r * 0.48),
        (cx - r * 0.86, cy - r * 0.48),
    ];
    for i in 0..6 {
        let a = pts[i];
        let b = pts[(i + 1) % 6];
        draw_aa_line(fb, a.0, a.1, b.0, b.1, 1.05, rim, 240);
    }
    draw_aa_line(fb, cx - r * 0.48, cy, cx - r * 0.16, cy, 0.95, pulse, 240);
    draw_aa_line(fb, cx - r * 0.16, cy, cx, cy - r * 0.42, 0.95, pulse, 240);
    draw_aa_line(fb, cx, cy - r * 0.42, cx + r * 0.18, cy + r * 0.34, 0.95, pulse, 240);
    draw_aa_line(fb, cx + r * 0.18, cy + r * 0.34, cx + r * 0.48, cy, 0.95, pulse, 240);
}

/// Crisp padlock vector glyph.
pub fn draw_icon_lock(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_rounded_border(fb, (cx - 3.5) as i32, (cy - 6.5) as i32, 7, 7, 3.0, rgb, alpha);
    fill_rounded_rect(fb, (cx - 5.0) as i32, (cy - 1.0) as i32, 10, 8, 2.0, rgb, alpha);
    fill_aa_circle(fb, cx, cy + 3.0, 1.2, 0x141418, 255);
}

/// Delegates to the clean `1.5px` monochrome Wi-Fi symbol.
pub fn draw_icon_wifi(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_sym_wifi(fb, cx, cy, rgb, alpha);
}

/// Crisp checkmark glyph.
pub fn draw_icon_check(fb: &mut [u8; FB_LEN], x: f32, y: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, x, y + 3.5, x + 3.2, y + 6.8, 1.1, rgb, alpha);
    draw_aa_line(fb, x + 3.2, y + 6.8, x + 9.2, y + 0.6, 1.1, rgb, alpha);
}

/// Crisp live animated area sparkline / oscilloscope graph.
#[allow(clippy::too_many_arguments)]
pub fn draw_sparkline(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    samples: &[f32],
    stroke_rgb: u32,
    fill_rgb: u32,
) {
    if samples.len() < 2 || w <= 4 || h <= 4 {
        return;
    }
    // Subtle horizontal grid lines
    fill_rect_alpha(fb, x, y + h / 3, w, 1, 0xFFFFFF, 12);
    fill_rect_alpha(fb, x, y + (h * 2) / 3, w, 1, 0xFFFFFF, 12);

    let n = samples.len();
    let step = (w as f32) / ((n - 1) as f32);
    // Soft vertical area fill columns
    for col in 0..w {
        let pos = (col as f32) / step;
        let i0 = (pos.floor() as usize).min(n - 1);
        let i1 = (i0 + 1).min(n - 1);
        let frac = pos - i0 as f32;
        let val = (samples[i0] * (1.0 - frac) + samples[i1] * frac).clamp(0.0, 1.0);
        let top_y = y + ((1.0 - val) * (h as f32)) as i32;
        let col_h = (y + h - top_y).max(0);
        if col_h > 0 {
            fill_rect_alpha(fb, x + col, top_y, 1, col_h, fill_rgb, 34);
        }
    }
    // Anti-aliased glowing trace line
    for i in 0..(n - 1) {
        let x0 = x as f32 + (i as f32) * step;
        let y0 = y as f32 + (1.0 - samples[i].clamp(0.0, 1.0)) * (h as f32);
        let x1 = x as f32 + ((i + 1) as f32) * step;
        let y1 = y as f32 + (1.0 - samples[i + 1].clamp(0.0, 1.0)) * (h as f32);
        draw_aa_line(fb, x0, y0, x1, y1, 1.35, stroke_rgb, 245);
    }
}

/// Draws a sculpted obsidian-and-gold analog horology watch dial (used by `Chronos`).
#[allow(clippy::too_many_arguments, dead_code)]
pub fn draw_analog_clock_face(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    r: f32,
    hours: f32,
    minutes: f32,
    seconds: f32,
    accent: u32,
) {
    fill_aa_circle(fb, cx, cy, r + 3.0, accent, 175);
    fill_aa_circle(fb, cx, cy, r, 0x0F0F15, 250);
    // 12 minimalist baton hour markers
    for k in 0..12 {
        let ang = (k as f32) * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
        let inner = if k % 3 == 0 { r * 0.72 } else { r * 0.82 };
        let outer = r * 0.90;
        let col = if k % 3 == 0 { accent } else { 0x9C9890 };
        draw_aa_line(
            fb,
            cx + ang.cos() * inner,
            cy + ang.sin() * inner,
            cx + ang.cos() * outer,
            cy + ang.sin() * outer,
            if k % 3 == 0 { 1.4 } else { 0.9 },
            col,
            235,
        );
    }
    let h_ang = ((hours % 12.0) / 12.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let m_ang = ((minutes % 60.0) / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let s_ang = ((seconds % 60.0) / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    draw_aa_line(fb, cx, cy, cx + h_ang.cos() * (r * 0.50), cy + h_ang.sin() * (r * 0.50), 2.3, 0xF2EFEA, 250);
    draw_aa_line(fb, cx, cy, cx + m_ang.cos() * (r * 0.72), cy + m_ang.sin() * (r * 0.72), 1.6, accent, 250);
    draw_aa_line(fb, cx, cy, cx + s_ang.cos() * (r * 0.78), cy + s_ang.sin() * (r * 0.78), 0.9, 0x73B885, 250);
    fill_aa_circle(fb, cx, cy, 3.2, accent, 255);
}

/// Native Tri-Mode analog watch dial for `Clock` (`Chronos`).
#[allow(clippy::too_many_arguments)]
pub fn draw_analog_clock_face_themed(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    r: f32,
    hours: f32,
    minutes: f32,
    seconds: f32,
    pal: &crate::theme::ThemePalette,
) {
    let dial_bg = if pal.is_light {
        0xFFFFFF
    } else if pal.is_oled {
        0x07090F
    } else {
        0x111520
    };
    let rim_col = if pal.is_light { pal.card_border } else { pal.accent };
    let rim_a = if pal.is_light { 215 } else { 155 };
    fill_aa_circle(fb, cx, cy, r + 2.5, rim_col, rim_a);
    fill_aa_circle(fb, cx, cy, r, dial_bg, 252);
    for k in 0..12 {
        let ang = (k as f32) * (std::f32::consts::TAU / 12.0) - std::f32::consts::FRAC_PI_2;
        let inner = if k % 3 == 0 { r * 0.72 } else { r * 0.82 };
        let outer = r * 0.90;
        let col = if k % 3 == 0 { pal.accent } else { pal.ink_tertiary };
        draw_aa_line(
            fb,
            cx + ang.cos() * inner,
            cy + ang.sin() * inner,
            cx + ang.cos() * outer,
            cy + ang.sin() * outer,
            if k % 3 == 0 { 1.5 } else { 0.95 },
            col,
            235,
        );
    }
    let h_ang = ((hours % 12.0) / 12.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let m_ang = ((minutes % 60.0) / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    let s_ang = ((seconds % 60.0) / 60.0) * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
    draw_aa_line(fb, cx, cy, cx + h_ang.cos() * (r * 0.50), cy + h_ang.sin() * (r * 0.50), 2.4, pal.ink_primary, 252);
    draw_aa_line(fb, cx, cy, cx + m_ang.cos() * (r * 0.72), cy + m_ang.sin() * (r * 0.72), 1.7, pal.accent, 252);
    draw_aa_line(fb, cx, cy, cx + s_ang.cos() * (r * 0.78), cy + s_ang.sin() * (r * 0.78), 0.95, pal.status_green, 250);
    fill_aa_circle(fb, cx, cy, 3.4, pal.accent, 255);
}

/// Draws a live animated bar FFT audio spectrum (used by `Sonata Audio`).
#[allow(clippy::too_many_arguments, dead_code)]
pub fn draw_bar_spectrum(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    bars: &[f32],
    gold: u32,
    emerald: u32,
) {
    if bars.is_empty() || w <= 8 || h <= 8 {
        return;
    }
    let n = bars.len() as i32;
    let slot = (w / n).max(4);
    let bw = (slot - 4).max(2);
    for (i, &amp) in bars.iter().enumerate() {
        let bh = ((amp.clamp(0.04, 1.0)) * (h as f32)) as i32;
        let bx = x + (i as i32) * slot + 2;
        let by = y + h - bh;
        let col = if i >= (bars.len() * 2) / 3 {
            emerald
        } else if i >= bars.len() / 3 {
            gold
        } else {
            0x9AA0AE
        };
        fill_rounded_rect(fb, bx, by, bw, bh, 2.0, col, 240);
    }
}

/// Native Tri-Mode bar FFT spectrum for `Music` (`SonataAudio`).
#[allow(clippy::too_many_arguments)]
pub fn draw_bar_spectrum_themed(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    bars: &[f32],
    pal: &crate::theme::ThemePalette,
) {
    if bars.is_empty() || w <= 8 || h <= 8 {
        return;
    }
    let n = bars.len() as i32;
    let slot = (w / n).max(4);
    let bw = (slot - 4).max(2);
    let low_col = if pal.is_light { 0x94A3B8 } else { pal.ink_tertiary };
    for (i, &amp) in bars.iter().enumerate() {
        let bh = ((amp.clamp(0.05, 1.0)) * (h as f32)) as i32;
        let bx = x + (i as i32) * slot + 2;
        let by = y + h - bh;
        let col = if i >= (bars.len() * 2) / 3 {
            pal.accent
        } else if i >= bars.len() / 3 {
            pal.accent_hi
        } else {
            low_col
        };
        fill_rounded_rect(fb, bx, by, bw, bh, 2.5, col, 240);
    }
}

/// Blits an interactive RGBA pixel buffer (used by `Canvas Studio`) clipped strictly inside `(max_x, max_y)`!
#[allow(clippy::too_many_arguments)]
pub fn blit_rgba_canvas_clipped(
    fb: &mut [u8; FB_LEN],
    dst_x: i32,
    dst_y: i32,
    cw: usize,
    ch: usize,
    pixels: &[u8],
    max_x: i32,
    max_y: i32,
) {
    if pixels.len() < cw * ch * 4 {
        return;
    }
    let lim_x = max_x.min(WIDTH as i32);
    let lim_y = max_y.min(HEIGHT as i32);
    for sy in 0..ch {
        let py = dst_y + sy as i32;
        if py < 0 || py >= lim_y {
            continue;
        }
        let dst_row = (py as usize) * WIDTH * 4;
        let src_row = sy * cw * 4;
        for sx in 0..cw {
            let px = dst_x + sx as i32;
            if px < 0 || px >= lim_x {
                continue;
            }
            let so = src_row + sx * 4;
            let doff = dst_row + (px as usize) * 4;
            fb[doff] = pixels[so];
            fb[doff + 1] = pixels[so + 1];
            fb[doff + 2] = pixels[so + 2];
            fb[doff + 3] = 255;
        }
    }
}

/// Blits an interactive RGBA pixel buffer (used by `Canvas Studio`) clipped cleanly inside `(dst_x, dst_y)`.
#[allow(dead_code)]
pub fn blit_rgba_canvas(
    fb: &mut [u8; FB_LEN],
    dst_x: i32,
    dst_y: i32,
    cw: usize,
    ch: usize,
    pixels: &[u8],
) {
    if pixels.len() < cw * ch * 4 {
        return;
    }
    for sy in 0..ch {
        let py = dst_y + sy as i32;
        if py < 0 || py >= HEIGHT as i32 {
            continue;
        }
        let dst_row = (py as usize) * WIDTH * 4;
        let src_row = sy * cw * 4;
        for sx in 0..cw {
            let px = dst_x + sx as i32;
            if px < 0 || px >= WIDTH as i32 {
                continue;
            }
            let so = src_row + sx * 4;
            let doff = dst_row + (px as usize) * 4;
            fb[doff] = pixels[so];
            fb[doff + 1] = pixels[so + 1];
            fb[doff + 2] = pixels[so + 2];
            fb[doff + 3] = 255;
        }
    }
}

/// Draws a soft anti-aliased glowing ring (used for Dock launch & genie absorb ripples).
pub fn draw_ring_glow(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    rgb: u32,
    alpha: u8,
) {
    if alpha == 0 || radius <= 1.0 {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let pad = (radius + thickness + 2.0).ceil() as i32;
    let x0 = (cx as i32 - pad).max(0) as usize;
    let y0 = (cy as i32 - pad).max(0) as usize;
    let x1 = (cx as i32 + pad + 1).min(WIDTH as i32).max(0) as usize;
    let y1 = (cy as i32 + pad + 1).min(HEIGHT as i32).max(0) as usize;
    let half_t = (thickness * 0.5).max(0.6);
    let base_a = alpha as f32;

    for py in y0..y1 {
        let dy = py as f32 + 0.5 - cy;
        let row = py * WIDTH * 4;
        for px in x0..x1 {
            let dx = px as f32 + 0.5 - cx;
            let dist = ((dx * dx + dy * dy).sqrt() - radius).abs();
            if dist < half_t + 1.2 {
                let cov = (1.0 - ((dist - half_t).max(0.0) / 1.2)).clamp(0.0, 1.0);
                let a = (base_a * cov) as u32;
                if a > 0 {
                    blend_px(fb, row + px * 4, sr, sg, sb, a);
                }
            }
        }
    }
}

#[inline]
fn smoothstep01(x: f32) -> f32 {
    let c = x.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

/// Composites a captured window RGBA snapshot using authentic macOS Genie / Spring-Scale animation.
///
/// `mode`:
/// - `0`: `OpenFromDock` (spring-genie emerge from Dock icon)
/// - `1`: `MinimizeGenie` (classic 2-phase macOS Genie S-curve funnel into Dock icon)
/// - `2`: `CloseToDock` (macOS Sequoia genie-scale shrink + fade into Dock icon)
#[allow(clippy::too_many_arguments)]
pub fn blit_genie_window(
    fb: &mut [u8; FB_LEN],
    snap: &[u8],
    snap_w: usize,
    snap_h: usize,
    rect: (i32, i32, i32, i32),
    dock_cx: f32,
    dock_cy: f32,
    progress: f32,
    mode: u8,
    accent_rgb: u32,
    radius: f32,
) {
    if snap_w < 4 || snap_h < 4 || snap.len() < snap_w * snap_h * 4 {
        return;
    }
    let p = progress.clamp(0.0, 1.0);
    let wx = rect.0 as f32;
    let wy = rect.1 as f32;
    let ww = rect.2 as f32;
    let wh = rect.3 as f32;
    let half_dock = 20.0f32;

    let (cur_top, cur_bot, base_lx, base_rx, t_pinch, global_alpha, full_funnel) = match mode {
        1 => {
            // Classic 2-phase macOS Genie Funnel into Dock
            let tp = smoothstep01(p / 0.42);
            let tb = smoothstep01(p / 0.56);
            let tt = smoothstep01((p - 0.14) / 0.86);
            let top = wy + (dock_cy - 6.0 - wy) * tt;
            let bot = (wy + wh) + (dock_cy + 8.0 - (wy + wh)) * tb;
            let ga = if p > 0.80 {
                (1.0 - (p - 0.80) / 0.20).clamp(0.0, 1.0)
            } else {
                1.0
            };
            (top, bot, wx, wx + ww, tp, ga, true)
        }
        2 => {
            // macOS Sequoia Genie-Scale Close into Dock
            let e = smoothstep01(p);
            let tp = smoothstep01(p / 0.65) * 0.72;
            let scale = 1.0 - 0.84 * e;
            let cx = (wx + ww * 0.5) + (dock_cx - (wx + ww * 0.5)) * (e * e * 0.88 + e * 0.12);
            let cy = (wy + wh * 0.5) + (dock_cy - 10.0 - (wy + wh * 0.5)) * (e * e * 0.78 + e * 0.22);
            let top = cy - wh * scale * 0.5;
            let bot = cy + wh * scale * 0.5;
            let ga = (1.0 - p * p).clamp(0.0, 1.0);
            (top, bot, cx - ww * scale * 0.5, cx + ww * scale * 0.5, tp, ga, false)
        }
        _ => {
            // Reverse macOS Spring-Genie Emerge from Dock
            let inv = 1.0 - p;
            let ease = 1.0 - inv * inv * inv;
            let spring = ease + 0.028 * (p * std::f32::consts::PI).sin() * (1.0 - p * 0.4);
            let scale = (0.16 + 0.84 * spring).clamp(0.16, 1.025);
            let cx = dock_cx + (wx + ww * 0.5 - dock_cx) * ease;
            let cy = (dock_cy - 12.0) + (wy + wh * 0.5 - (dock_cy - 12.0)) * ease;
            let top = cy - wh * scale * 0.5;
            let bot = cy + wh * scale * 0.5;
            let tp = (1.0 - ease) * (1.0 - ease) * 0.65;
            let ga = (p / 0.30).clamp(0.0, 1.0);
            (top, bot, cx - ww * scale * 0.5, cx + ww * scale * 0.5, tp, ga, false)
        }
    };

    if global_alpha <= 0.01 || cur_bot <= cur_top + 1.0 {
        return;
    }

    let y0 = (cur_top.floor() as i32).max(0) as usize;
    let y1 = (cur_bot.ceil() as i32).min(HEIGHT as i32).max(0) as usize;
    let span_y = (cur_bot - cur_top).max(1.0);
    let sw_f = snap_w as f32;
    let sh_f = snap_h as f32;
    let hx = sw_f * 0.5;
    let hy = sh_f * 0.5;
    let ar = (accent_rgb >> 16) & 0xFF;
    let ag = (accent_rgb >> 8) & 0xFF;
    let ab = accent_rgb & 0xFF;

    for py in y0..y1 {
        let py_f = py as f32 + 0.5;
        let v = ((py_f - cur_top) / span_y).clamp(0.0, 1.0);
        let s = if full_funnel {
            let fy = ((py_f - wy) / (dock_cy - wy).max(1.0)).clamp(0.0, 1.0);
            (fy * fy * (3.0 - 2.0 * fy)) * t_pinch
        } else {
            (v * v * (3.0 - 2.0 * v)) * t_pinch
        };

        let lx = base_lx + (dock_cx - half_dock - base_lx) * s;
        let rx = base_rx + (dock_cx + half_dock - base_rx) * s;
        let span_x = rx - lx;
        if span_x <= 1.0 {
            continue;
        }

        let x0 = (lx.floor() as i32).max(0) as usize;
        let x1 = (rx.ceil() as i32).min(WIDTH as i32).max(0) as usize;
        let sy_f = v * (sh_f - 1.0);
        let sy = (sy_f as usize).min(snap_h - 1);
        let src_row = sy * snap_w * 4;
        let dst_row = py * WIDTH * 4;
        let inv_span_x = 1.0 / span_x;

        for px in x0..x1 {
            let px_f = px as f32 + 0.5;
            let u = ((px_f - lx) * inv_span_x).clamp(0.0, 1.0);
            let sx_f = u * (sw_f - 1.0);
            let sx = (sx_f as usize).min(snap_w - 1);

            let mut cov = global_alpha;
            // Anti-aliased horizontal genie edge feathering
            let edge_l = (px_f - lx).clamp(0.0, 1.2) / 1.2;
            let edge_r = (rx - px_f).clamp(0.0, 1.2) / 1.2;
            cov *= edge_l.min(edge_r);

            // Preserve crisp rounded window corners matching current `pal.radius` (`Sharp`/`Smooth`/`Fluid`)!
            let corner_band = (radius.ceil() as usize).saturating_add(2).max(10);
            if (sy < corner_band || sy + corner_band >= snap_h)
                && (sx < corner_band || sx + corner_band >= snap_w)
            {
                let d = rounded_rect_sdf(sx_f, sy_f, hx, hy, hx, hy, radius.clamp(6.0, 22.0));
                if d >= 0.8 {
                    continue;
                }
                if d > -0.8 {
                    cov *= (0.5 - d / 1.6).clamp(0.0, 1.0);
                }
            }

            let a = (cov * 255.0) as u32;
            if a == 0 {
                continue;
            }
            let so = src_row + sx * 4;
            let mut r = snap[so] as u32;
            let mut g = snap[so + 1] as u32;
            let mut b = snap[so + 2] as u32;

            // Subtle obsidian-gold light glint along the curving genie edges
            if t_pinch > 0.08 && (px_f - lx < 1.8 || rx - px_f < 1.8) {
                let rim = ((t_pinch * 0.55) * 255.0) as u32;
                let inv_r = 255 - rim;
                r = (r * inv_r + ar * rim) / 255;
                g = (g * inv_r + ag * rim) / 255;
                b = (b * inv_r + ab * rim) / 255;
            }
            blend_px(fb, dst_row + px * 4, r, g, b, a);
        }
    }
}

/// Renders a harmonized `40/48` carbon-obsidian macOS-Sequoia Terminal squircle icon:
/// zero neon aura bleed, zero illegible `-ox` micro smear, crisp luminous emerald `>` + white `_` prompt!
pub fn draw_terminal_fluent_icon(fb: &mut [u8; FB_LEN], dst_x: i32, dst_y: i32, dst_sz: i32) {
    if dst_sz < 10 {
        return;
    }
    let szf = dst_sz as f32;
    let cx = dst_x as f32 + szf * 0.5;
    let cy = dst_y as f32 + szf * 0.5;
    let sc = (szf / 48.0).max(0.28);
    let sq = (40.0 * sc).round().max(12.0) as i32;
    let x = (cx - sq as f32 * 0.5).round() as i32;
    let y = (cy - sq as f32 * 0.5).round() as i32;
    let rad = (9.2 * sc).max(3.2);
    let bar_h = (9.5 * sc).round().max(3.0) as i32;

    // Clean neutral ambient contact shadow (ZERO neon cyan halo leak!)
    if dst_sz >= 22 {
        fill_rounded_rect(fb, x + 1, y + (2.5 * sc).round().max(1.0) as i32, sq, sq, rad, 0x050912, 38);
    }

    // Deep carbon-obsidian squircle body with brushed titanium bevel
    draw_glass_panel_specular(fb, x, y, sq, sq, rad, 0x1E293B, 0x0B0F19, 255, 0x94A3B8, 145);

    // Subtle graphite header bar + hairline divider
    fill_rounded_rect(fb, x + 1, y + 1, (sq - 2).max(4), bar_h, (rad - 1.0).max(2.0), 0x334155, 215);
    fill_rect_alpha(fb, x + 1, y + bar_h, (sq - 2).max(4), 1, 0xFFFFFF, 26);

    // Crisp subtle muted traffic dots ONLY when large enough to stay razor sharp (`dst_sz >= 36`)
    if dst_sz >= 36 {
        let dy = y as f32 + bar_h as f32 * 0.54;
        let dr = (1.55 * sc).clamp(1.1, 2.2);
        fill_aa_circle(fb, x as f32 + 6.5 * sc, dy, dr, 0xFB7185, 230);
        fill_aa_circle(fb, x as f32 + 11.2 * sc, dy, dr, 0xFBBF24, 230);
        fill_aa_circle(fb, x as f32 + 15.9 * sc, dy, dr, 0x34D399, 230);
    }

    // Razor-sharp luminous emerald `>` + pure-white `_` prompt
    let sw = (1.65 * sc).clamp(0.85, 2.6);
    let gx0 = x as f32 + 8.5 * sc;
    let gx1 = x as f32 + 16.5 * sc;
    let gy0 = y as f32 + 17.0 * sc;
    let gy_mid = y as f32 + 22.8 * sc;
    let gy1 = y as f32 + 28.6 * sc;
    draw_aa_line(fb, gx0, gy0, gx1, gy_mid, sw, 0x34D399, 255);
    draw_aa_line(fb, gx1, gy_mid, gx0, gy1, sw, 0x34D399, 255);
    draw_aa_line(fb, gx1 + 3.0 * sc, gy1, gx1 + 12.8 * sc, gy1, sw, 0xF8FAFC, 255);
}

/// Renders a multi-stop vertical gradient glass card with Bayer dithering and `1px` diagonal
/// `135deg` sapphire-white-cyan specular refraction rim (zero flat grey boxes!).
#[allow(clippy::too_many_arguments)]
pub fn draw_glass_panel_specular(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    top_rgb: u32,
    bot_rgb: u32,
    alpha: u8,
    rim_rgb: u32,
    rim_alpha: u8,
) {
    if w <= 1 || h <= 1 || alpha == 0 {
        return;
    }
    let tr0 = ((top_rgb >> 16) & 0xFF) as f32;
    let tg0 = ((top_rgb >> 8) & 0xFF) as f32;
    let tb0 = (top_rgb & 0xFF) as f32;
    let br0 = ((bot_rgb >> 16) & 0xFF) as f32;
    let bg0 = ((bot_rgb >> 8) & 0xFF) as f32;
    let bb0 = (bot_rgb & 0xFF) as f32;
    let rr = ((rim_rgb >> 16) & 0xFF) as f32;
    let rg = ((rim_rgb >> 8) & 0xFF) as f32;
    let rb = (rim_rgb & 0xFF) as f32;

    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;
    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);
    let h_div = (h - 1).max(1) as f32;
    let diag_div = (w + h - 2).max(1) as f32;
    let base_a = alpha as f32;
    let rim_a_f = rim_alpha as f32;

    for py in y0..y1 {
        let pfy = py as f32 + 0.5;
        let ly = (py as i32 - y).max(0);
        let ty = (ly as f32 / h_div).clamp(0.0, 1.0);
        let row = py * WIDTH * 4;
        let gr = tr0 + (br0 - tr0) * ty;
        let gg = tg0 + (bg0 - tg0) * ty;
        let gb = tb0 + (bb0 - tb0) * ty;
        for px in x0..x1 {
            let pfx = px as f32 + 0.5;
            let d = rounded_rect_sdf(pfx, pfy, cx, cy, hx, hy, r);
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let dither = (((px & 1) + ((py & 1) << 1)) as f32 - 1.5) * 0.4;
                let mut sr = (gr + dither).clamp(0.0, 255.0) as u32;
                let mut sg = (gg + dither).clamp(0.0, 255.0) as u32;
                let mut sb = (gb + dither).clamp(0.0, 255.0) as u32;
                let mut a = (cov * base_a) as u32;

                if d > -1.45 && rim_alpha > 0 {
                    let lx = (px as i32 - x).max(0);
                    let diag = ((lx + ly) as f32 / diag_div).clamp(0.0, 1.0);
                    let edge_boost = if diag < 0.35 { 1.35 } else { 0.85 - diag * 0.25 };
                    let ra = (rim_a_f * edge_boost).clamp(0.0, 240.0) as u32;
                    let inv = 255 - ra;
                    sr = ((rr as u32) * ra + sr * inv) / 255;
                    sg = ((rg as u32) * ra + sg * inv) / 255;
                    sb = ((rb as u32) * ra + sb * inv) / 255;
                    a = a.max((cov * (ra as f32)) as u32);
                }
                blend_px(fb, row + px * 4, sr, sg, sb, a);
            }
        }
    }
}

/// Renders a 4x-quality radial-shaded 3D glass Accent Color sphere with outer radial bloom,
/// top-left glossy crescent reflection, Fresnel rim, and optional selection halo + crisp `✓`!
#[allow(clippy::too_many_arguments)]
pub fn draw_glass_orb_3d(
    fb: &mut [u8; FB_LEN],
    cx: f32,
    cy: f32,
    radius: f32,
    core_rgb: u32,
    edge_rgb: u32,
    selected: bool,
    ring_rgb: u32,
    light_surface: bool,
) {
    let cr = ((core_rgb >> 16) & 0xFF) as f32;
    let cg = ((core_rgb >> 8) & 0xFF) as f32;
    let cb = (core_rgb & 0xFF) as f32;
    let er = ((edge_rgb >> 16) & 0xFF) as f32;
    let eg = ((edge_rgb >> 8) & 0xFF) as f32;
    let eb = (edge_rgb & 0xFF) as f32;

    let glow_r = radius * (if selected { 1.85 } else { 1.5 });
    let x0 = ((cx - glow_r - 2.0).floor() as i32).max(0) as usize;
    let y0 = ((cy - glow_r - 2.0).floor() as i32).max(0) as usize;
    let x1 = ((cx + glow_r + 2.0).ceil() as i32).min(WIDTH as i32).max(0) as usize;
    let y1 = ((cy + glow_r + 2.0).ceil() as i32).min(HEIGHT as i32).max(0) as usize;

    let lx = cx - radius * 0.34;
    let ly = cy - radius * 0.36;

    for py in y0..y1 {
        let pfy = py as f32 + 0.5;
        let dy = pfy - cy;
        let row = py * WIDTH * 4;
        for px in x0..x1 {
            let pfx = px as f32 + 0.5;
            let dx = pfx - cx;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist >= glow_r {
                continue;
            }
            if dist > radius + 0.75 {
                let t = ((glow_r - dist) / (glow_r - radius).max(1.0)).clamp(0.0, 1.0);
                let halo_a = (t * t * (if selected { 130.0 } else { 72.0 })) as u32;
                if halo_a > 0 {
                    blend_px(fb, row + px * 4, cr as u32, cg as u32, cb as u32, halo_a);
                }
                continue;
            }
            let cov = (radius + 0.5 - dist).clamp(0.0, 1.0);
            let sdx = pfx - lx;
            let sdy = pfy - ly;
            let sdist = (sdx * sdx + sdy * sdy).sqrt();
            let shade = (sdist / (radius * 1.65)).clamp(0.0, 1.0);
            let mut r = cr + (er - cr) * shade;
            let mut g = cg + (eg - cg) * shade;
            let mut b = cb + (eb - cb) * shade;
            // Top-left glossy specular glass highlight
            if sdist < radius * 0.48 {
                let sp = (1.0 - sdist / (radius * 0.48)).powi(2) * 185.0;
                r = (r + sp).min(255.0);
                g = (g + sp).min(255.0);
                b = (b + sp).min(255.0);
            }
            // Fresnel glass rim glow
            if dist > radius * 0.80 {
                let fr = ((dist - radius * 0.80) / (radius * 0.20)).clamp(0.0, 1.0) * 115.0;
                r = (r + fr).min(255.0);
                g = (g + fr).min(255.0);
                b = (b + fr).min(255.0);
            }
            blend_px(fb, row + px * 4, r as u32, g as u32, b as u32, (cov * 255.0) as u32);
        }
    }

    if light_surface {
        // Subtle crisp outline so bright/translucent orbs never blend into porcelain Day glass
        draw_ring_glow(fb, cx, cy, radius + 0.5, 0.9, 0x0F172A, 42);
    }
    if selected {
        draw_ring_glow(fb, cx, cy, radius + 4.2, 1.8, ring_rgb, 240);
        // Crisp centered checkmark using WCAG relative luminance against orb core
        let dark_ink = (cr * 0.299 + cg * 0.587 + cb * 0.114) > 165.0;
        let chk_col = if dark_ink { 0x071320 } else { 0xFFFFFF };
        let s = radius * 0.36;
        draw_aa_line(fb, cx - s * 0.9, cy + s * 0.05, cx - s * 0.15, cy + s * 0.85, 1.4, chk_col, 255);
        draw_aa_line(fb, cx - s * 0.15, cy + s * 0.85, cx + s * 1.0, cy - s * 0.72, 1.4, chk_col, 255);
    }
}

/// Evaluates & draws a smooth quadratic Bezier calligraphic stroke with variable pressure width.
#[allow(clippy::too_many_arguments)]
fn draw_calligraphic_quad(
    fb: &mut [u8; FB_LEN],
    ox: f32,
    oy: f32,
    sc: f32,
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    w0: f32,
    w1: f32,
    rgb: u32,
    alpha: u8,
) {
    let steps = 14usize;
    let mut lx = ox + p0.0 * sc;
    let mut ly = oy + p0.1 * sc;
    for i in 1..=steps {
        let t = (i as f32) / (steps as f32);
        let u = 1.0 - t;
        let nx = ox + (u * u * p0.0 + 2.0 * u * t * p1.0 + t * t * p2.0) * sc;
        let ny = oy + (u * u * p0.1 + 2.0 * u * t * p1.1 + t * t * p2.1) * sc;
        let w = (w0 + (w1 - w0) * t) * sc;
        draw_aa_line(fb, lx, ly, nx, ny, w.max(0.55), rgb, alpha);
        lx = nx;
        ly = ny;
    }
}

/// Draws the flowing silver-ice calligraphic Bezier vector **`Ammqr OS`** signature wordmark
/// (matching the exact top-left handwritten signature in Launch Film Scene 2!).
pub fn draw_signature_ammqr_os(fb: &mut [u8; FB_LEN], x: f32, y: f32, scale: f32, rgb: u32, glow_rgb: u32) {
    // Subtle cyan glow underneath signature strokes
    type QuadStroke = ((f32, f32), (f32, f32), (f32, f32), f32, f32);
    let strokes: &[QuadStroke] = &[
        // Flowing calligraphic 'A'
        ((2.0, 22.0), (10.0, 4.0), (16.5, 2.0), 0.85, 1.15),
        ((16.5, 2.0), (16.0, 12.0), (17.5, 21.5), 1.15, 0.85),
        ((3.5, 15.0), (12.5, 12.0), (22.5, 13.5), 0.75, 0.65),
        // Connected cursive 'm'
        ((23.0, 19.0), (25.5, 10.5), (28.5, 18.0), 0.8, 0.8),
        ((28.5, 18.0), (31.5, 10.5), (34.5, 18.0), 0.8, 0.8),
        ((34.5, 18.0), (37.5, 11.0), (40.0, 18.5), 0.8, 0.8),
        // Connected cursive 'm'
        ((40.0, 18.5), (43.0, 10.5), (46.0, 18.0), 0.8, 0.8),
        ((46.0, 18.0), (49.0, 10.5), (52.0, 18.0), 0.8, 0.8),
        ((52.0, 18.0), (55.0, 11.0), (57.5, 18.5), 0.8, 0.8),
        // Cursive 'q' (oval + graceful descender loop)
        ((67.0, 12.5), (58.0, 11.0), (61.0, 18.5), 0.8, 0.85),
        ((61.0, 18.5), (67.0, 19.5), (67.5, 12.0), 0.85, 0.9),
        ((67.5, 12.0), (65.0, 24.5), (63.5, 27.0), 0.9, 0.7),
        ((63.5, 27.0), (67.0, 24.0), (70.0, 18.5), 0.65, 0.7),
        // Crisp cursive 'r' (stem + clean arched shoulder so "Ammqr OS" reads effortlessly!)
        ((71.5, 19.0), (73.0, 14.5), (74.0, 11.5), 0.8, 0.9),
        ((74.0, 11.5), (77.5, 10.5), (81.5, 12.5), 0.9, 0.75),
        ((81.5, 12.5), (82.5, 16.5), (85.0, 18.5), 0.75, 0.7),
        // Space + Flowing 'O'
        ((101.0, 4.5), (90.0, 3.0), (89.5, 14.5), 0.9, 1.05),
        ((89.5, 14.5), (90.5, 23.0), (101.5, 19.5), 1.05, 0.9),
        ((101.5, 19.5), (108.0, 14.0), (101.0, 4.5), 0.9, 0.75),
        // Flowing 'S'
        ((120.5, 5.5), (112.0, 2.5), (111.5, 10.0), 0.85, 0.95),
        ((111.5, 10.0), (113.0, 14.0), (120.0, 15.5), 0.95, 1.0),
        ((120.0, 15.5), (121.0, 22.5), (110.5, 21.5), 1.0, 0.75),
    ];
    for &(p0, p1, p2, w0, w1) in strokes {
        draw_calligraphic_quad(fb, x, y, scale, p0, p1, p2, w0 * 1.9, w1 * 1.9, glow_rgb, 40);
    }
    for &(p0, p1, p2, w0, w1) in strokes {
        draw_calligraphic_quad(fb, x, y, scale, p0, p1, p2, w0, w1, rgb, 245);
    }
}

/// Renders the signature Scene-3 **glowing bidirectional turquoise-sapphire acoustic/oscilloscope
/// CPU waveform** over a crisp dark navy telemetry grid (`1px rgba(56,189,248,0.08)`):
/// `#00F0FF` bright center trace + mirrored sapphire/aqua vertical bloom envelope!
#[allow(clippy::too_many_arguments, dead_code)]
pub fn draw_oscilloscope_wave(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    samples: &[f32],
    phase_ms: u64,
    accent: u32,
) {
    if samples.len() < 4 || w <= 12 || h <= 16 {
        return;
    }
    // Deep midnight telemetry surface
    draw_glass_panel_specular(fb, x, y, w, h, 10.0, 0x07101E, 0x0A1629, 245, 0x38BDF8, 92);

    // Precision 1px dark navy telemetry grid (`rgba(56,189,248,0.08)`)
    let gx_step = (w / 10).max(24);
    let mut gx = x + gx_step;
    while gx < x + w - 4 {
        fill_rect_alpha(fb, gx, y + 2, 1, h - 4, 0x38BDF8, 22);
        gx += gx_step;
    }
    let gy_step = (h / 4).max(16);
    let mut gy = y + gy_step;
    while gy < y + h - 4 {
        fill_rect_alpha(fb, x + 2, gy, w - 4, 1, 0x38BDF8, 22);
        gy += gy_step;
    }

    let mid_y = y + h / 2;
    let max_amp = ((h / 2) - 8).max(8) as f32;
    let n = samples.len();
    let phase = (phase_ms as f32) * 0.0042;
    let inner_x = x + 6;
    let inner_w = (w - 12).max(4);

    // Subtle horizontal zero-axis glow line
    fill_rect_alpha(fb, inner_x, mid_y, inner_w, 1, 0x00F0FF, 72);

    // Mirrored vertical oscilloscope bars + glowing `#00F0FF` acoustic harmonic envelope
    let mut prev_top: Option<(f32, f32)> = None;
    let mut prev_bot: Option<(f32, f32)> = None;
    for col in (0..inner_w).step_by(2) {
        let u = (col as f32) / (inner_w as f32);
        let idx_f = u * ((n - 1) as f32);
        let i0 = (idx_f.floor() as usize).min(n - 1);
        let i1 = (i0 + 1).min(n - 1);
        let frac = idx_f - i0 as f32;
        let base_s = samples[i0] * (1.0 - frac) + samples[i1] * frac;

        // Multi-harmonic acoustic envelope peaking smoothly in the active center
        let window = (u * std::f32::consts::PI).sin().powf(0.65);
        let carrier = (u * 38.0 + phase).sin().abs() * 0.62
            + (u * 82.0 - phase * 1.4).sin().abs() * 0.38;
        let amp = ((0.14 + base_s * 0.86) * (0.35 + 0.65 * carrier) * window).clamp(0.06, 0.96);
        let half_h = (amp * max_amp).round() as i32;

        let px = inner_x + col;
        if half_h > 1 {
            // Outer sapphire vertical bloom glow
            fill_rect_alpha(fb, px, mid_y - half_h - 3, 2, (half_h + 3) * 2, accent, 38);
            // Mid turquoise-cyan glowing fill
            fill_rect_alpha(fb, px, mid_y - half_h, 1, half_h * 2, 0x00E5FF, 165);
            // Bright inner core spine
            let core_h = (half_h * 45) / 100;
            if core_h > 0 {
                fill_rect_alpha(fb, px, mid_y - core_h, 1, core_h * 2, 0xE0F2FE, 215);
            }
        }
        let top_pt = (px as f32, (mid_y - half_h) as f32);
        let bot_pt = (px as f32, (mid_y + half_h) as f32);
        if col % 4 == 0 {
            if let Some((ptx, pty)) = prev_top {
                draw_aa_line(fb, ptx, pty, top_pt.0, top_pt.1, 0.9, 0x00F0FF, 220);
            }
            if let Some((pbx, pby)) = prev_bot {
                draw_aa_line(fb, pbx, pby, bot_pt.0, bot_pt.1, 0.9, 0x38BDF8, 170);
            }
            prev_top = Some(top_pt);
            prev_bot = Some(bot_pt);
        }
    }
}

/// Native Tri-Mode (`Day` / `Night` / `Midnight`) bidirectional oscilloscope waveform.
/// Reserves `top_inset` pixels at the top so header badges never collide with waveform peaks,
/// and adapts background, grid, bloom, and core spine luminance natively without pixel inversion.
#[allow(clippy::too_many_arguments)]
pub fn draw_oscilloscope_wave_themed(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    samples: &[f32],
    phase_ms: u64,
    pal: &crate::theme::ThemePalette,
    top_inset: i32,
    wave_tint: u32,
) {
    if samples.len() < 4 || w <= 16 || h <= 24 {
        return;
    }
    let rad = pal.card_radius.min(12.0);
    if pal.is_light {
        fill_rounded_rect(fb, x, y, w, h, rad, pal.card_bg, 248);
        draw_rounded_border(fb, x, y, w, h, rad, pal.card_border, pal.card_border_alpha);
    } else if pal.is_oled {
        draw_glass_panel_specular(fb, x, y, w, h, rad, 0x060910, 0x090D18, 250, wave_tint, 78);
    } else {
        draw_glass_panel_specular(fb, x, y, w, h, rad, 0x0B1322, 0x0F1A2E, 244, wave_tint, 84);
    }

    let plot_top = y + top_inset.clamp(6, (h / 3).max(6));
    let plot_bot = y + h - 8;
    let plot_h = (plot_bot - plot_top).max(16);

    // Subtle telemetry grid restricted cleanly inside the rounded panel
    let (grid_col, grid_a) = if pal.is_light {
        (0x94A3B8, 42u8)
    } else {
        (wave_tint, 24u8)
    };
    let gx_step = (w / 10).max(24);
    let mut gx = x + gx_step;
    while gx < x + w - 6 {
        fill_rect_alpha(fb, gx, plot_top, 1, plot_h, grid_col, grid_a);
        gx += gx_step;
    }
    let gy_step = (plot_h / 4).max(14);
    let mut gy = plot_top + gy_step;
    while gy < plot_bot - 2 {
        fill_rect_alpha(fb, x + 6, gy, w - 12, 1, grid_col, grid_a);
        gy += gy_step;
    }

    let mid_y = plot_top + plot_h / 2;
    let max_amp = ((plot_h / 2) - 4).max(6) as f32;
    let n = samples.len();
    let phase = (phase_ms as f32) * 0.0042;
    let inner_x = x + 8;
    let inner_w = (w - 16).max(4);

    // Subtle horizontal zero-axis line
    fill_rect_alpha(fb, inner_x, mid_y, inner_w, 1, wave_tint, if pal.is_light { 75 } else { 80 });

    let (bloom_a, bar_col, bar_a, core_col, core_a, top_line_col, bot_line_col) = if pal.is_light {
        (30u8, wave_tint, 130u8, wave_tint, 210u8, wave_tint, pal.accent_hi)
    } else {
        (36u8, wave_tint, 160u8, 0xE0F2FE, 215u8, 0x7DD3FC, wave_tint)
    };

    let mut prev_top: Option<(f32, f32)> = None;
    let mut prev_bot: Option<(f32, f32)> = None;
    for col in (0..inner_w).step_by(2) {
        let u = (col as f32) / (inner_w as f32);
        let idx_f = u * ((n - 1) as f32);
        let i0 = (idx_f.floor() as usize).min(n - 1);
        let i1 = (i0 + 1).min(n - 1);
        let frac = idx_f - i0 as f32;
        let base_s = samples[i0] * (1.0 - frac) + samples[i1] * frac;

        let window = (u * std::f32::consts::PI).sin().powf(0.65);
        let carrier = (u * 38.0 + phase).sin().abs() * 0.62
            + (u * 82.0 - phase * 1.4).sin().abs() * 0.38;
        let amp = ((0.14 + base_s * 0.86) * (0.35 + 0.65 * carrier) * window).clamp(0.06, 0.94);
        let half_h = (amp * max_amp).round() as i32;

        let px = inner_x + col;
        if half_h > 1 {
            fill_rect_alpha(fb, px, mid_y - half_h - 2, 2, (half_h + 2) * 2, wave_tint, bloom_a);
            fill_rect_alpha(fb, px, mid_y - half_h, 1, half_h * 2, bar_col, bar_a);
            let core_h = (half_h * 44) / 100;
            if core_h > 0 {
                fill_rect_alpha(fb, px, mid_y - core_h, 1, core_h * 2, core_col, core_a);
            }
        }
        let top_pt = (px as f32, (mid_y - half_h) as f32);
        let bot_pt = (px as f32, (mid_y + half_h) as f32);
        if col % 4 == 0 {
            if let Some((ptx, pty)) = prev_top {
                draw_aa_line(fb, ptx, pty, top_pt.0, top_pt.1, 0.9, top_line_col, 225);
            }
            if let Some((pbx, pby)) = prev_bot {
                draw_aa_line(fb, pbx, pby, bot_pt.0, bot_pt.1, 0.9, bot_line_col, 175);
            }
            prev_top = Some(top_pt);
            prev_bot = Some(bot_pt);
        }
    }
}

/// Renders one of the 4 rounded `12px` volumetric sapphire silk-wave wallpaper thumbnail cards (`idx = 0..4`).
#[allow(clippy::too_many_arguments)]
pub fn draw_wallpaper_thumb(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    idx: usize,
    selected: bool,
    ring_rgb: u32,
) {
    // Matches OS_THEMES[0..4] faithfully: 0=Day Glacier Sky, 1=Night Slate Sapphire, 2=Midnight OLED Violet, 3=Forest Emerald
    let (r0, g0, b0, r1, g1, b1, rib_r, rib_g, rib_b) = match idx % 4 {
        0 => (59.0f32, 130.0, 196.0, 102.0, 199.0, 218.0, 217.0f32, 240.0, 250.0), // Day Glacier Sky
        1 => (22.0, 29.0, 43.0, 42.0, 57.0, 80.0, 78.0, 119.0, 168.0),             // Night Slate Sapphire
        2 => (6.0, 7.0, 12.0, 22.0, 20.0, 38.0, 139.0, 111.0, 232.0),              // Midnight OLED Violet
        _ => (0.0, 46.0, 46.0, 10.0, 94.0, 88.0, 103.0, 232.0, 181.0),             // Forest Emerald Teal
    };
    if selected {
        fill_rounded_rect(fb, x - 3, y - 3, w + 6, h + 6, 13.0, ring_rgb, 68);
    }
    let rad = 10.0f32.min((w as f32) * 0.5).min((h as f32) * 0.5);
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = (x + w).min(WIDTH as i32);
    let y1 = (y + h).min(HEIGHT as i32);
    let wf = (w.max(1)) as f32;
    let hf = (h.max(1)) as f32;

    for py in y0..y1 {
        let ly = (py - y) as f32;
        let ny = ly / hf;
        let cy_off = if ly < rad {
            rad - ly
        } else if ly > hf - rad {
            ly - (hf - rad)
        } else {
            0.0
        };
        let row = (py as usize) * WIDTH * 4;
        for px in x0..x1 {
            let lx = (px - x) as f32;
            let cx_off = if lx < rad {
                rad - lx
            } else if lx > wf - rad {
                lx - (wf - rad)
            } else {
                0.0
            };
            let cov = if cx_off == 0.0 || cy_off == 0.0 {
                1.0
            } else {
                let d = (cx_off * cx_off + cy_off * cy_off).sqrt();
                (rad + 0.5 - d).clamp(0.0, 1.0)
            };
            if cov <= 0.0 {
                continue;
            }
            let nx = lx / wf;
            let diag = (nx * 0.55 + ny * 0.45).clamp(0.0, 1.0);
            let wave1 = (nx * 4.4 + ny * 1.9).sin() * 0.17;
            let dist1 = ((ny - (0.58 - nx * 0.28 + wave1)).abs() * 5.0).min(1.0);
            let glow1 = (1.0 - dist1).powi(3);
            let dist2 = ((ny - (0.34 + nx * 0.22 - wave1 * 0.65)).abs() * 6.0).min(1.0);
            let glow2 = (1.0 - dist2).powi(3) * 0.65;
            let g_sum = (glow1 + glow2).min(1.25);

            let sr = (r0 + (r1 - r0) * diag + rib_r * g_sum * 0.68).clamp(0.0, 255.0) as u32;
            let sg = (g0 + (g1 - g0) * diag + rib_g * g_sum * 0.68).clamp(0.0, 255.0) as u32;
            let sb = (b0 + (b1 - b0) * diag + rib_b * g_sum * 0.74).clamp(0.0, 255.0) as u32;
            let a = (cov * 255.0).round() as u32;
            let off = row + (px as usize) * 4;
            if a >= 254 {
                fb[off] = sr as u8;
                fb[off + 1] = sg as u8;
                fb[off + 2] = sb as u8;
                fb[off + 3] = 255;
            } else {
                let inv = 255 - a;
                fb[off] = ((sr * a + fb[off] as u32 * inv) / 255) as u8;
                fb[off + 1] = ((sg * a + fb[off + 1] as u32 * inv) / 255) as u8;
                fb[off + 2] = ((sb * a + fb[off + 2] as u32 * inv) / 255) as u8;
                fb[off + 3] = 255;
            }
        }
    }
    draw_rounded_border(
        fb,
        x,
        y,
        w,
        h,
        10.0,
        if selected { ring_rgb } else { 0x94A3B8 },
        if selected { 248 } else { 96 },
    );
}

/// Renders a crisp rounded rectangle strictly clipped vertically to `[y_min, y_max)` for scrolling views.
#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_rect_y_clip(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    rgb: u32,
    alpha: u8,
    y_min: i32,
    y_max: i32,
) {
    if alpha == 0 || w <= 0 || h <= 0 || y + h <= y_min || y >= y_max {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let x0 = x.max(0);
    let x1 = (x + w).min(WIDTH as i32);
    let y0 = y.max(y_min).max(0);
    let y1 = (y + h).min(y_max).min(HEIGHT as i32);
    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);
    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = (py as usize) * WIDTH * 4;
        for px in x0..x1 {
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                let a = ((cov * alpha as f32) + 0.5) as u32;
                blend_px(fb, row + (px as usize) * 4, sr, sg, sb, a);
            }
        }
    }
}

/// Draws a crisp `1px` rounded outline ring clipped vertically to `[y_min, y_max)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_rounded_border_y_clip(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    rgb: u32,
    alpha: u8,
    y_min: i32,
    y_max: i32,
) {
    if alpha == 0 || w <= 2 || h <= 2 || y + h <= y_min || y >= y_max {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let x0 = x.max(0);
    let x1 = (x + w).min(WIDTH as i32);
    let y0 = y.max(y_min).max(0);
    let y1 = (y + h).min(y_max).min(HEIGHT as i32);
    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);
    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = (py as usize) * WIDTH * 4;
        for px in x0..x1 {
            let d = rounded_rect_sdf(px as f32 + 0.5, pf_y, cx, cy, hx, hy, r);
            if d > -1.35 && d < 0.75 {
                let edge = 1.0 - ((d + 0.35).abs() / 1.05).clamp(0.0, 1.0);
                let a = ((edge * alpha as f32) + 0.5) as u32;
                blend_px(fb, row + (px as usize) * 4, sr, sg, sb, a);
            }
        }
    }
}

/// Renders a miniature Slate-style smooth gradient + luminous sphere swatch card for the 2×6 Themes grid!
#[allow(clippy::too_many_arguments)]
pub fn draw_theme_swatch_gradient(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    top_rgb: u32,
    bot_rgb: u32,
    orb_rgb: u32,
    y_min: i32,
    y_max: i32,
) {
    if w <= 2 || h <= 2 || y + h <= y_min || y >= y_max {
        return;
    }
    let tr = ((top_rgb >> 16) & 0xFF) as f32;
    let tg = ((top_rgb >> 8) & 0xFF) as f32;
    let tb = (top_rgb & 0xFF) as f32;
    let br = ((bot_rgb >> 16) & 0xFF) as f32;
    let bg = ((bot_rgb >> 8) & 0xFF) as f32;
    let bb = (bot_rgb & 0xFF) as f32;
    let or = ((orb_rgb >> 16) & 0xFF) as f32;
    let og = ((orb_rgb >> 8) & 0xFF) as f32;
    let ob = (orb_rgb & 0xFF) as f32;

    let x0 = x.max(0);
    let x1 = (x + w).min(WIDTH as i32);
    let y0 = y.max(y_min).max(0);
    let y1 = (y + h).min(y_max).min(HEIGHT as i32);
    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;

    for py in y0..y1 {
        let ny = (py - y) as f32 / hf;
        let row = (py as usize) * WIDTH * 4;
        for px in x0..x1 {
            let d = rounded_rect_sdf(px as f32 + 0.5, py as f32 + 0.5, cx, cy, hx, hy, r);
            if d >= 0.75 {
                continue;
            }
            let nx = (px - x) as f32 / wf;
            let t = (nx * 0.42 + ny * 0.58).clamp(0.0, 1.0);
            // Soft radial luminous orb bloom (Slate Desktop One spherical highlight)
            let dx = (nx - 0.68) * 1.35;
            let dy = ny - 0.34;
            let dist = (dx * dx + dy * dy).sqrt();
            let orb = (1.0 - (dist * 1.45).min(1.0)).powi(2) * 0.52;
            let rr = ((tr + (br - tr) * t) * (1.0 - orb) + or * orb).clamp(0.0, 255.0) as u32;
            let rg = ((tg + (bg - tg) * t) * (1.0 - orb) + og * orb).clamp(0.0, 255.0) as u32;
            let rb = ((tb + (bb - tb) * t) * (1.0 - orb) + ob * orb).clamp(0.0, 255.0) as u32;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            blend_px(fb, row + (px as usize) * 4, rr, rg, rb, (cov * 255.0) as u32);
        }
    }
}

/// Applies real-time **Night Warmth** (amber color-temperature shift) and **Display Brightness**
/// (`45..=100%`) directly to the composited framebuffer in pure integer arithmetic (`< 0.8 ms`).
pub fn apply_display_postprocess(fb: &mut [u8; FB_LEN], night_warmth: bool, brightness_pct: u8) {
    let br = brightness_pct.clamp(45, 100) as u32;
    if !night_warmth && br >= 100 {
        return;
    }
    let rm = (br * 256) / 100;
    let gm = if night_warmth { (br * 232) / 100 } else { rm };
    let bm = if night_warmth { (br * 194) / 100 } else { rm };
    for px in fb.as_chunks_mut::<4>().0 {
        px[0] = (((px[0] as u32) * rm) >> 8).min(255) as u8;
        px[1] = (((px[1] as u32) * gm) >> 8).min(255) as u8;
        px[2] = (((px[2] as u32) * bm) >> 8).min(255) as u8;
    }
}

/// Synthesizes one of 12 curated Behance-inspired OS wallpapers directly into `dst`:
/// - `0`: **Slate Day** (3D luminous cerulean-sky floating glass spheres — Slate Desktop One)
/// - `1`: **Slate Night** (Deep cool graphite with luminous slate-sapphire glass spheres)
/// - `2`: **Midnight OLED** (Pure `#05060A` obsidian canvas with delicate HitOS lavender horizon bloom)
/// - `3`: **Forest OS** (Deep `#002E2E` emerald silk waves with subtle lime-teal crest)
/// - `4`: **Canvas Botanical** (Warm apricot-peach canvas with sculptural terracotta bloom)
/// - `5`: **HitOS Porcelain** (Soft `#F4F3FA` luminous light with floating pastel lavender spheres)
/// - `6..11`: **Nord**, **Ocean**, **Sunset**, **Canvas Sage**, **Blush Rose**, **Monochrome Studio**
pub fn synthesize_wallpaper_preset(preset: usize, dst: &mut [u8; FB_LEN]) {
    let p = preset % 12;
    // Mode flag: 0 = Slate 3D Luminous Spheres, 1 = Forest/Silk Flowing Waves, 2 = Canvas Botanical Bloom
    let style: u8 = match p {
        0 | 1 | 5 | 7 | 10 => 0, // Sculptural 3D luminous glass spheres (Slate / HitOS)
        4 | 8 => 2,              // Warm organic radial botanical / horizon bloom (Canvas / Sunset)
        _ => 1,                  // Flowing silk emerald / obsidian / nord / sage ribbons (Forest / Midnight)
    };
    let (r0, g0, b0, r1, g1, b1, a_r, a_g, a_b, h_r, h_g, h_b): (
        f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32, f32,
    ) = match p {
        // 0: Slate Day — exact cerulean/sky fluid 3D spheres from Slate Desktop One!
        0 => (46.0, 126.0, 194.0, 74.0, 168.0, 214.0, 186.0, 232.0, 248.0, 242.0, 250.0, 255.0),
        // 1: Slate Night — calm cool slate with soft glass spheres
        1 => (14.0, 20.0, 32.0, 26.0, 38.0, 58.0, 56.0, 108.0, 174.0, 134.0, 196.0, 248.0),
        // 2: Midnight OLED — deep pure black with delicate HitOS lavender silk wave
        2 => (4.0, 5.0, 9.0, 12.0, 11.0, 22.0, 94.0, 72.0, 184.0, 184.0, 165.0, 255.0),
        // 3: Forest OS — authentic `#002E2E -> #005450` emerald silk waves!
        3 => (0.0, 34.0, 36.0, 4.0, 68.0, 66.0, 18.0, 128.0, 118.0, 140.0, 232.0, 186.0),
        // 4: Canvas OS Botanical — warm apricot-peach with coral-crimson sculptural petals!
        4 => (224.0, 168.0, 144.0, 242.0, 196.0, 174.0, 198.0, 68.0, 46.0, 255.0, 228.0, 212.0),
        // 5: HitOS Porcelain — airy `#F4F3FA` luminous light with soft pastel lavender spheres
        5 => (234.0, 230.0, 250.0, 212.0, 202.0, 248.0, 158.0, 134.0, 246.0, 255.0, 252.0, 255.0),
        // 6: Nord — polar slate aurora
        6 => (22.0, 29.0, 42.0, 38.0, 54.0, 72.0, 78.0, 146.0, 168.0, 168.0, 224.0, 238.0),
        // 7: Ocean — deep Pacific sapphire glass spheres
        7 => (10.0, 28.0, 66.0, 22.0, 68.0, 142.0, 58.0, 146.0, 242.0, 182.0, 228.0, 255.0),
        // 8: Sunset — twilight violet-plum fading to warm amber coral horizon
        8 => (34.0, 22.0, 52.0, 162.0, 74.0, 96.0, 246.0, 142.0, 98.0, 255.0, 218.0, 164.0),
        // 9: Canvas Sage — spatial dark botanical sage-teal
        9 => (14.0, 26.0, 24.0, 28.0, 52.0, 46.0, 54.0, 122.0, 104.0, 152.0, 224.0, 198.0),
        // 10: Blush Rose — luminous soft porcelain rose spheres
        10 => (248.0, 224.0, 234.0, 242.0, 184.0, 208.0, 236.0, 118.0, 162.0, 255.0, 244.0, 248.0),
        // 11: Studio Monochrome — architectural brushed titanium
        _ => (18.0, 20.0, 24.0, 38.0, 42.0, 50.0, 92.0, 102.0, 118.0, 198.0, 208.0, 222.0),
    };

    for py in 0..HEIGHT {
        let ny = py as f32 / HEIGHT as f32;
        let row = py * WIDTH * 4;
        for px in 0..WIDTH {
            let nx = px as f32 / WIDTH as f32;
            let diag = (nx * 0.52 + ny * 0.48).clamp(0.0, 1.0);
            let mut r = r0 + (r1 - r0) * diag;
            let mut g = g0 + (g1 - g0) * diag;
            let mut b = b0 + (b1 - b0) * diag;

            match style {
                0 => {
                    // Sculptural 3D floating glass spheres with Fresnel rim (Slate Desktop One!)
                    // Sphere 1: Large bottom-center luminous dome
                    let d1x = (nx - 0.44) * 1.77;
                    let d1y = ny - 0.88;
                    let dist1 = (d1x * d1x + d1y * d1y).sqrt();
                    if dist1 < 0.68 {
                        let u = dist1 / 0.68;
                        let rim = u.powi(3) * 0.62;
                        let dome = (1.0 - u * u).max(0.0).sqrt() * 0.28;
                        let mix = (rim + dome).clamp(0.0, 0.78);
                        r = r * (1.0 - mix) + h_r * mix;
                        g = g * (1.0 - mix) + h_g * mix;
                        b = b * (1.0 - mix) + h_b * mix;
                    }
                    // Sphere 2: Upper-right cyan/accent glass orb
                    let d2x = (nx - 0.84) * 1.77;
                    let d2y = ny - 0.22;
                    let dist2 = (d2x * d2x + d2y * d2y).sqrt();
                    if dist2 < 0.48 {
                        let u = dist2 / 0.48;
                        let rim = u.powi(3) * 0.55;
                        let core = (1.0 - u).powi(2) * 0.35;
                        let mix = (rim + core).clamp(0.0, 0.72);
                        r = r * (1.0 - mix) + a_r * mix;
                        g = g * (1.0 - mix) + a_g * mix;
                        b = b * (1.0 - mix) + a_b * mix;
                    }
                    // Sphere 3: Soft bokeh orb upper-left
                    let d3x = (nx - 0.16) * 1.77;
                    let d3y = ny - 0.42;
                    let dist3 = (d3x * d3x + d3y * d3y).sqrt();
                    let bokeh = (1.0 - (dist3 / 0.32).min(1.0)).powi(2) * 0.26;
                    r = r * (1.0 - bokeh) + a_r * bokeh;
                    g = g * (1.0 - bokeh) + a_g * bokeh;
                    b = b * (1.0 - bokeh) + a_b * bokeh;
                }
                2 => {
                    // Sculptural organic botanical / warm horizon radial blooms (Canvas OS / Sunset!)
                    let d1x = (nx - 0.28) * 1.5;
                    let d1y = ny - 0.42;
                    let b1 = (1.0 - ((d1x * d1x + d1y * d1y).sqrt() / 0.46).min(1.0)).powi(2) * 0.58;
                    let d2x = (nx - 0.66) * 1.45;
                    let d2y = ny - 0.60;
                    let b2 = (1.0 - ((d2x * d2x + d2y * d2y).sqrt() / 0.52).min(1.0)).powi(2) * 0.54;
                    let hi = (1.0 - (((nx - 0.52) * 1.2).hypot(ny - 0.26) / 0.65).min(1.0)).powi(2) * 0.32;
                    let bm = (b1 + b2).clamp(0.0, 0.76);
                    r = r * (1.0 - bm) + a_r * bm + (h_r - r) * hi;
                    g = g * (1.0 - bm) + a_g * bm + (h_g - g) * hi;
                    b = b * (1.0 - bm) + a_b * bm + (h_b - b) * hi;
                }
                _ => {
                    // Flowing multi-layer volumetric silk waves (Forest OS / Midnight / Nord / Sage!)
                    let wave1 = (nx * 3.8 + ny * 1.4).sin() * 0.15;
                    let dist1 = ((ny - (0.58 - nx * 0.26 + wave1)).abs() * 4.4).min(1.0);
                    let glow1 = (1.0 - dist1).powi(3);
                    let dist2 = ((ny - (0.30 + nx * 0.20 - wave1 * 0.8)).abs() * 5.6).min(1.0);
                    let glow2 = (1.0 - dist2).powi(3) * 0.62;
                    let crest = (1.0 - ((ny - (0.57 - nx * 0.26 + wave1)).abs() * 14.0).min(1.0)).powi(2) * 0.28;
                    let w_mix = (glow1 * 0.55 + glow2 * 0.45).clamp(0.0, 0.82);
                    r = r + (a_r - r) * w_mix + (h_r - r) * crest;
                    g = g + (a_g - g) * w_mix + (h_g - g) * crest;
                    b = b + (a_b - b) * w_mix + (h_b - b) * crest;
                }
            }

            let dither = (((px & 1) + ((py & 1) << 1)) as f32 - 1.5) * 0.45;
            let off = row + px * 4;
            dst[off] = (r + dither).clamp(0.0, 255.0) as u8;
            dst[off + 1] = (g + dither).clamp(0.0, 255.0) as u8;
            dst[off + 2] = (b + dither).clamp(0.0, 255.0) as u8;
            dst[off + 3] = 255;
        }
    }
}

/// Synthesizes the default luminous **Slate Day** light wallpaper (delegating to preset `0`).
#[allow(dead_code)]
pub fn synthesize_light_wallpaper(dst: &mut [u8; FB_LEN]) {
    synthesize_wallpaper_preset(0, dst);
}

/// Anti-aliased rounded rectangle filled with a smooth diagonal/horizontal gradient (`rgb_a -> rgb_b`)
/// plus a crisp `1px` top specular refraction gleam (used for Calculator's `#0A84FF -> #06B6D4` `=` key).
#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_gradient_rect(
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: f32,
    rgb_a: u32,
    rgb_b: u32,
    alpha: u8,
    top_gleam_alpha: u8,
) {
    if w <= 0 || h <= 0 || alpha == 0 {
        return;
    }
    let ar = ((rgb_a >> 16) & 0xFF) as f32;
    let ag = ((rgb_a >> 8) & 0xFF) as f32;
    let ab = (rgb_a & 0xFF) as f32;
    let br = ((rgb_b >> 16) & 0xFF) as f32;
    let bg = ((rgb_b >> 8) & 0xFF) as f32;
    let bb = (rgb_b & 0xFF) as f32;
    let base_a = alpha as f32;

    let x0 = x.max(0) as usize;
    let y0 = y.max(0) as usize;
    let x1 = (x + w).min(WIDTH as i32).max(0) as usize;
    let y1 = (y + h).min(HEIGHT as i32).max(0) as usize;

    let cx = x as f32 + w as f32 * 0.5;
    let cy = y as f32 + h as f32 * 0.5;
    let hx = w as f32 * 0.5;
    let hy = h as f32 * 0.5;
    let r = radius.min(hx).min(hy);
    let inv_w = 1.0 / (w.max(1) as f32);
    let inv_h = 1.0 / (h.max(1) as f32);

    for py in y0..y1 {
        let pf_y = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        let ty = ((py as i32 - y) as f32 * inv_h).clamp(0.0, 1.0);
        let is_top = (py as i32 - y) == 1;
        for px in x0..x1 {
            let pf_x = px as f32 + 0.5;
            let d = rounded_rect_sdf(pf_x, pf_y, cx, cy, hx, hy, r);
            if d < 0.75 {
                let tx = ((px as i32 - x) as f32 * inv_w).clamp(0.0, 1.0);
                let t = (tx * 0.78 + ty * 0.22).clamp(0.0, 1.0);
                let mut sr = (ar + (br - ar) * t).round().clamp(0.0, 255.0) as u32;
                let mut sg = (ag + (bg - ag) * t).round().clamp(0.0, 255.0) as u32;
                let mut sb = (ab + (bb - ab) * t).round().clamp(0.0, 255.0) as u32;
                if is_top && d < -1.0 && top_gleam_alpha > 0 {
                    let ga = top_gleam_alpha as u32;
                    let inv_g = 255 - ga;
                    sr = (255 * ga + sr * inv_g) / 255;
                    sg = (255 * ga + sg * inv_g) / 255;
                    sb = (255 * ga + sb * inv_g) / 255;
                }
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(fb, row + px * 4, sr, sg, sb, (cov * base_a) as u32);
            }
        }
    }
}

/// Anti-aliased line segment strictly clipped to `[clip_x0..clip_x1, clip_y0..clip_y1)` (used for 60 FPS function plotting).
#[allow(clippy::too_many_arguments)]
pub fn draw_aa_line_clipped(
    fb: &mut [u8; FB_LEN],
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
    rgb: u32,
    alpha: u8,
    clip_x0: i32,
    clip_y0: i32,
    clip_x1: i32,
    clip_y1: i32,
) {
    let cx0 = clip_x0.max(0);
    let cy0 = clip_y0.max(0);
    let cx1 = clip_x1.min(WIDTH as i32);
    let cy1 = clip_y1.min(HEIGHT as i32);
    if cx1 <= cx0 || cy1 <= cy0 || alpha == 0 {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let base_a = alpha as f32;

    let pad = radius + 2.0;
    let min_x = ((x0.min(x1) - pad).floor() as i32).max(cx0) as usize;
    let max_x = ((x0.max(x1) + pad).ceil() as i32).min(cx1).max(min_x as i32) as usize;
    let min_y = ((y0.min(y1) - pad).floor() as i32).max(cy0) as usize;
    let max_y = ((y0.max(y1) + pad).ceil() as i32).min(cy1).max(min_y as i32) as usize;

    let vx = x1 - x0;
    let vy = y1 - y0;
    let len_sq = vx * vx + vy * vy;

    for py in min_y..max_y {
        let pfy = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        for px in min_x..max_x {
            let pfx = px as f32 + 0.5;
            let t = if len_sq > 1e-4 {
                (((pfx - x0) * vx + (pfy - y0) * vy) / len_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cx = x0 + t * vx;
            let cy = y0 + t * vy;
            let d = ((pfx - cx) * (pfx - cx) + (pfy - cy) * (pfy - cy)).sqrt() - radius;
            if d < 0.75 {
                let cov = (0.5 - d).clamp(0.0, 1.0);
                blend_px(fb, row + px * 4, sr, sg, sb, (cov * base_a) as u32);
            }
        }
    }
}

/// Blits a real arbitrary `(src_w × src_h)` RGBA bitmap (e.g. an extracted PE `.rsrc` `RT_ICON` DIB)
/// into a smooth anti-aliased squircle `(dst_x, dst_y, dst_sz, dst_sz)` with premultiplied-alpha
/// bilinear filtering and a crisp `1px` specular glass rim.
#[allow(clippy::too_many_arguments)]
pub fn blit_rgba_squircle_icon(
    fb: &mut [u8; FB_LEN],
    src_rgba: &[u8],
    src_w: u32,
    src_h: u32,
    dst_x: i32,
    dst_y: i32,
    dst_sz: i32,
    rim_rgb: u32,
    rim_alpha: u8,
) {
    if dst_sz <= 0 || src_w == 0 || src_h == 0 {
        return;
    }
    let expected = (src_w as usize).saturating_mul(src_h as usize).saturating_mul(4);
    if src_rgba.len() < expected {
        return;
    }
    if dst_sz >= 28 {
        draw_subtle_shadow(fb, dst_x + 1, dst_y + 1, dst_sz - 2, dst_sz - 2, (dst_sz as f32) * 0.22, 6, 2, 54.0);
    }
    let x0 = dst_x.max(0) as usize;
    let y0 = dst_y.max(0) as usize;
    let x1 = (dst_x + dst_sz).min(WIDTH as i32).max(0) as usize;
    let y1 = (dst_y + dst_sz).min(HEIGHT as i32).max(0) as usize;

    let szf = dst_sz as f32;
    let cx = dst_x as f32 + szf * 0.5;
    let cy = dst_y as f32 + szf * 0.5;
    let half = szf * 0.5;
    let rad = (szf * 0.22).clamp(3.5, 16.0);
    let max_sx = (src_w - 1) as f32;
    let max_sy = (src_h - 1) as f32;
    let sw = src_w as usize;

    for py in y0..y1 {
        let pfy = py as f32 + 0.5;
        let row = py * WIDTH * 4;
        let v = (((pfy - dst_y as f32) / szf).clamp(0.0, 1.0)) * max_sy;
        let sy0 = (v.floor() as usize).min(sw.max(src_h as usize) - 1).min(src_h as usize - 1);
        let sy1 = (sy0 + 1).min(src_h as usize - 1);
        let fy = v - sy0 as f32;

        for px in x0..x1 {
            let pfx = px as f32 + 0.5;
            let d = rounded_rect_sdf(pfx, pfy, cx, cy, half, half, rad);
            if d >= 0.75 {
                continue;
            }
            let mask_cov = (0.5 - d).clamp(0.0, 1.0);
            let u = (((pfx - dst_x as f32) / szf).clamp(0.0, 1.0)) * max_sx;
            let sx0 = (u.floor() as usize).min(sw - 1);
            let sx1 = (sx0 + 1).min(sw - 1);
            let fx = u - sx0 as f32;

            let sample = |sx: usize, sy: usize| -> (f32, f32, f32, f32) {
                let off = (sy * sw + sx) * 4;
                let a = src_rgba[off + 3] as f32 / 255.0;
                (
                    src_rgba[off] as f32 * a,
                    src_rgba[off + 1] as f32 * a,
                    src_rgba[off + 2] as f32 * a,
                    a,
                )
            };
            let p00 = sample(sx0, sy0);
            let p10 = sample(sx1, sy0);
            let p01 = sample(sx0, sy1);
            let p11 = sample(sx1, sy1);

            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;

            let pa = p00.3 * w00 + p10.3 * w10 + p01.3 * w01 + p11.3 * w11;
            if pa > 0.004 {
                let pr = ((p00.0 * w00 + p10.0 * w10 + p01.0 * w01 + p11.0 * w11) / pa).clamp(0.0, 255.0) as u32;
                let pg = ((p00.1 * w00 + p10.1 * w10 + p01.1 * w01 + p11.1 * w11) / pa).clamp(0.0, 255.0) as u32;
                let pb = ((p00.2 * w00 + p10.2 * w10 + p01.2 * w01 + p11.2 * w11) / pa).clamp(0.0, 255.0) as u32;
                let eff_a = (pa * mask_cov * 255.0).round().clamp(0.0, 255.0) as u32;
                blend_px(fb, row + px * 4, pr, pg, pb, eff_a);
            }
        }
    }
    if rim_alpha > 0 {
        draw_rounded_border(fb, dst_x, dst_y, dst_sz, dst_sz, rad, rim_rgb, rim_alpha);
    }
}

/// Crisp anti-aliased vector Backspace keycap symbol (`⌫`) — zero missing-glyph fallback boxes.
pub fn draw_sym_backspace(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    let tip_x = cx - 7.5;
    let shoulder_x = cx - 3.2;
    let right_x = cx + 7.2;
    let top_y = cy - 5.0;
    let bot_y = cy + 5.0;
    draw_aa_line(fb, tip_x, cy, shoulder_x, top_y, 0.85, rgb, alpha);
    draw_aa_line(fb, tip_x, cy, shoulder_x, bot_y, 0.85, rgb, alpha);
    draw_aa_line(fb, shoulder_x, top_y, right_x, top_y, 0.85, rgb, alpha);
    draw_aa_line(fb, shoulder_x, bot_y, right_x, bot_y, 0.85, rgb, alpha);
    draw_aa_line(fb, right_x, top_y, right_x, bot_y, 0.85, rgb, alpha);
    let x_cx = cx + 1.8;
    draw_aa_line(fb, x_cx - 2.2, cy - 2.2, x_cx + 2.2, cy + 2.2, 0.85, rgb, alpha);
    draw_aa_line(fb, x_cx + 2.2, cy - 2.2, x_cx - 2.2, cy + 2.2, 0.85, rgb, alpha);
}

/// Crisp anti-aliased vector Copy sheets symbol (`12×12`).
pub fn draw_sym_copy(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    let x = cx.round() as i32;
    let y = cy.round() as i32;
    draw_rounded_border(fb, x - 5, y - 5, 8, 9, 2.0, rgb, (alpha as u32 * 72 / 100) as u8);
    draw_rounded_border(fb, x - 2, y - 3, 8, 9, 2.0, rgb, alpha);
}

/// Crisp anti-aliased horizontal swap symbol (`⇄`) for Unit Converter.
pub fn draw_sym_swap_h(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, rgb: u32, alpha: u8) {
    draw_aa_line(fb, cx - 5.5, cy - 2.5, cx + 5.0, cy - 2.5, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + 2.5, cy - 4.8, cx + 5.2, cy - 2.5, 0.85, rgb, alpha);
    draw_aa_line(fb, cx + 2.5, cy - 0.2, cx + 5.2, cy - 2.5, 0.85, rgb, alpha);

    draw_aa_line(fb, cx + 5.5, cy + 2.5, cx - 5.0, cy + 2.5, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 2.5, cy + 0.2, cx - 5.2, cy + 2.5, 0.85, rgb, alpha);
    draw_aa_line(fb, cx - 2.5, cy + 4.8, cx - 5.2, cy + 2.5, 0.85, rgb, alpha);
}
