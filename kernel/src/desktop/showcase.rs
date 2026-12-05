// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Bare-Metal `1920×1080` UEFI GOP Showcase Renderer (`v5.2.0-prism-cinematic`).
//!
//! Renders all 8 real Ammqr OS 1.0 scenes straight into the UEFI GOP framebuffer
//! with zero `unsafe`, anti-aliased TrueType typography (`Inter` + `IBM Plex Mono`),
//! continuous volumetric obsidian-sapphire silk-wave lighting, `135°` specular glass
//! refraction rims, 3D radial-lit accent spheres, calligraphic vector signature, and
//! glowing bidirectional `#00F0FF` oscilloscope telemetry:
//!   [1] 01-desktop-fluent      — Clean 1080p desktop, Fluent Dock, ~/Desktop shortcuts
//!   [2] 02-installer-disk      — Graphical Installer, Dual-Boot disk bar & VaultCrypt
//!   [3] 03-oobe-personalize    — "Make It Yours" Setup Studio + 5 3D Orbs + Ed25519 + Live Preview
//!   [4] 04-terminal-ssh-split  — Split `aqsh` + glowing `btop++` Oscilloscope + 68 MiB / 0.7s pills
//!   [5] 05-files-miller-sftp   — 3-column Miller Columns Files + live `SFTP Connected` badge
//!   [6] 06-atlas-live-web      — Atlas Web Browser with Google Search & Zero-Telemetry shield
//!   [7] 07-settings-ecosystem  — Glacier-Blue SettingsKit, Privacy 0B & Ammqr ID 3D Seals
//!   [8] 08-compatibility-apps  — Standalone Cinematic `Activity` Oscilloscope + `Code` + Orb/WineBridge

use super::font_aa::{AaFontKind, KernelTextEngine};
use super::{DirectGopCanvas, FLUENT_ICON_NAMES};

const C_INK: u32 = 0xF8FAFC;
const C_ICE: u32 = 0xE0F2FE;
const C_MUTED: u32 = 0x94A3B8;
const C_DIM: u32 = 0x64748B;
const C_GLACIER: u32 = 0x0A84FF;
const C_CYAN: u32 = 0x38BDF8;
const C_NEON: u32 = 0x00F0FF;
const C_AQUA: u32 = 0x2DD4BF;
const C_GREEN: u32 = 0x34D399;
const C_AMBER: u32 = 0xFBBF24;
const C_CRIMSON: u32 = 0xFF453A;
const C_RIM_TL: u32 = 0xBAE6FD;
const C_RIM_BR: u32 = 0x1D4ED8;

#[allow(clippy::too_many_arguments)]
fn glass_panel(
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    radius: usize,
    top_rgb: u32,
    bot_rgb: u32,
    alpha: u8,
    rim_tl: u32,
    rim_br: u32,
    rim_alpha: u8,
) {
    ammqr_hal::fb_fill_glass_specular(
        x as u32,
        y as u32,
        w as u32,
        h as u32,
        radius as u32,
        top_rgb,
        bot_rgb,
        alpha,
        rim_tl,
        rim_br,
        rim_alpha,
    );
}

/// Renders the continuous volumetric crossing obsidian-sapphire silk wave wallpaper.
fn draw_aurora_wallpaper(surf: &mut DirectGopCanvas) {
    ammqr_hal::fb_fill_silk_wallpaper(0, 0, surf.width as u32, surf.height as u32, 0, 0);
}

/// Draws the flowing silver-ice calligraphic Bezier **`Ammqr OS`** wordmark
/// directly onto the UEFI GOP framebuffer using anti-aliased capsules + cyan glow.
fn draw_signature_ammqr_os_gop(x: i32, y: i32, scale_pct: i32, rgb: u32) {
    type QStroke = ((i32, i32), (i32, i32), (i32, i32), i32);
    // Coordinates in 10x virtual units (width ~1150, height ~300 at scale_pct=100 -> 115x30 px)
    let strokes: &[QStroke] = &[
        // Flowing calligraphic 'A'
        ((20, 225), (95, 50), (165, 22), 18),
        ((165, 22), (162, 125), (178, 218), 18),
        ((32, 152), (122, 120), (225, 134), 14),
        // Connected cursive 'm'
        ((232, 192), (258, 108), (288, 182), 15),
        ((288, 182), (318, 108), (348, 182), 15),
        ((348, 182), (378, 112), (402, 186), 15),
        // Connected cursive 'm'
        ((402, 186), (432, 108), (462, 182), 15),
        ((462, 182), (492, 108), (522, 182), 15),
        ((522, 182), (552, 112), (576, 186), 15),
        // Cursive 'q'
        ((672, 126), (582, 112), (612, 186), 15),
        ((612, 186), (672, 196), (676, 120), 15),
        ((676, 120), (652, 254), (632, 278), 16),
        ((632, 278), (678, 246), (718, 180), 13),
        // Cursive 'r'
        ((718, 180), (735, 115), (762, 122), 14),
        ((762, 122), (788, 128), (802, 186), 14),
        // Crisp spaced 'O'
        ((948, 54), (866, 56), (864, 146), 17),
        ((864, 146), (862, 224), (942, 220), 17),
        ((942, 220), (1016, 214), (1014, 134), 17),
        ((1014, 134), (1012, 54), (948, 54), 17),
        // Crisp spaced 'S'
        ((1142, 72), (1066, 38), (1058, 104), 17),
        ((1058, 104), (1054, 146), (1142, 146), 17),
        ((1142, 146), (1162, 214), (1062, 220), 17),
    ];

    let steps = 8i32;
    for &((x0, y0), (cx, cy), (x1, y1), hw) in strokes {
        let mut px = x + (x0 * scale_pct) / 1000;
        let mut py = y + (y0 * scale_pct) / 1000;
        let glow_hw = ((hw * scale_pct) / 100).max(16);
        let core_hw = ((hw * scale_pct) / 180).max(9);
        for s in 1..=steps {
            let t = s;
            let inv = steps - s;
            let qx = (inv * inv * x0 + 2 * inv * t * cx + t * t * x1) / (steps * steps);
            let qy = (inv * inv * y0 + 2 * inv * t * cy + t * t * y1) / (steps * steps);
            let nx = x + (qx * scale_pct) / 1000;
            let ny = y + (qy * scale_pct) / 1000;
            ammqr_hal::fb_draw_aa_line(px, py, nx, ny, glow_hw, C_CYAN, 42);
            ammqr_hal::fb_draw_aa_line(px, py, nx, ny, core_hw, rgb, 245);
            px = nx;
            py = ny;
        }
    }
}

/// Draws the Launch-Film exact **Terminal (`>_`)** icon directly on UEFI GOP:
/// deep midnight-sapphire rounded glass body, electric cyan-to-azure top header bar
/// with `- □ ×` window dots, and glowing turquoise `>_` prompt!
fn draw_terminal_fluent_gop(surf: &mut DirectGopCanvas, x: usize, y: usize, sz: usize) {
    let rad = (sz * 22 / 100).max(6);
    // Soft ambient shadow & midnight glass shell
    surf.fill_rounded(x + 2, y + 4, sz, sz, rad, 0x02050D, 155);
    glass_panel(x, y, sz, sz, rad, 0x091529, 0x050C18, 250, 0x7DD3FC, 0x1D4ED8, 145);

    // Bright electric-cyan -> azure top header strip
    let hdr_h = (sz * 27 / 100).max(8);
    glass_panel(
        x + 2,
        y + 2,
        sz.saturating_sub(4),
        hdr_h,
        rad.saturating_sub(2).max(4),
        0x00E5FF,
        0x0A84FF,
        250,
        0xE0F2FE,
        0x38BDF8,
        150,
    );
    // Square off bottom edge of header strip so it sits flush with dark terminal body
    if hdr_h >= 6 {
        surf.fill_rect(x + 2, y + 2 + hdr_h / 2, sz.saturating_sub(4), hdr_h - hdr_h / 2, 0x0A84FF);
    }

    // Left subtle cyan title pill + right crisp `- □ ×` micro controls
    let pill_w = (sz * 20 / 100).max(5);
    let pill_h = (sz / 16).max(2);
    surf.fill_rounded(x + sz * 12 / 100, y + 2 + hdr_h / 2 - pill_h / 2, pill_w, pill_h, 2, 0xE0F2FE, 225);
    if sz >= 36 {
        let cy = (y + 2 + hdr_h / 2) as i32;
        let rx0 = (x + sz - sz * 32 / 100) as i32;
        let sp = (sz * 9 / 100).max(4) as i32;
        let r = (sz / 26).max(2) as i32;
        ammqr_hal::fb_draw_aa_line(rx0 - r, cy, rx0 + r, cy, 8, 0x07182E, 230);
        surf.draw_rounded_border((rx0 + sp - r) as usize, (cy - r) as usize, (r * 2) as usize, (r * 2) as usize, 1, 0x07182E, 230);
        let xx = rx0 + sp * 2;
        ammqr_hal::fb_draw_aa_line(xx - r, cy - r, xx + r, cy + r, 8, 0x07182E, 235);
        ammqr_hal::fb_draw_aa_line(xx + r, cy - r, xx - r, cy + r, 8, 0x07182E, 235);
    }

    // Glowing turquoise `>_` prompt inside terminal body
    let body_y = y + hdr_h + 2;
    let body_h = sz.saturating_sub(hdr_h + 4);
    let mid_y = (body_y + body_h / 2) as i32;
    let gx0 = (x + sz * 21 / 100) as i32;
    let gx1 = (x + sz * 43 / 100) as i32;
    let arm = ((body_h * 25) / 100).max(4) as i32;
    let stroke = ((sz as i32) * 28 / 100).clamp(12, 34);
    let glow_s = (stroke * 18) / 10;

    // Outer neon cyan halo
    ammqr_hal::fb_draw_aa_line(gx0, mid_y - arm, gx1, mid_y, glow_s, C_NEON, 65);
    ammqr_hal::fb_draw_aa_line(gx1, mid_y, gx0, mid_y + arm, glow_s, C_NEON, 65);
    // Crisp luminous white-cyan `>`
    ammqr_hal::fb_draw_aa_line(gx0, mid_y - arm, gx1, mid_y, stroke, 0xE0F2FE, 255);
    ammqr_hal::fb_draw_aa_line(gx1, mid_y, gx0, mid_y + arm, stroke, 0xE0F2FE, 255);

    // Underscore `_` bar
    let ux0 = (x + sz * 50 / 100) as i32;
    let ux1 = (x + sz * 76 / 100) as i32;
    let uy = mid_y + arm;
    ammqr_hal::fb_draw_aa_line(ux0, uy, ux1, uy, glow_s, C_NEON, 65);
    ammqr_hal::fb_draw_aa_line(ux0, uy, ux1, uy, stroke, 0x7DD3FC, 255);
}

/// Draws a Windows-11 Fluent layered acrylic sapphire folder directly onto UEFI GOP!
fn draw_folder_fluent_gop(surf: &mut DirectGopCanvas, x: usize, y: usize, sz: usize) {
    let fw = sz;
    let fh = (sz * 82) / 100;
    let fy = y + (sz - fh) / 2;
    let r = (sz / 9).max(4);
    // Drop shadow
    surf.fill_rounded(x + 2, fy + 5, fw, fh, r, 0x020612, 140);
    // Rear folder tab + dark cobalt back plate
    surf.fill_rounded(x + 2, fy, (fw * 44) / 100, (fh * 28) / 100, r, 0x1D4ED8, 250);
    glass_panel(x, fy + (fh * 10) / 100, fw, (fh * 84) / 100, r, 0x1E40AF, 0x0F2557, 250, 0x60A5FA, 0x1E3A8A, 120);
    // Peeking luminous white document sheet
    surf.fill_rounded(x + (fw * 10) / 100, fy + (fh * 19) / 100, (fw * 80) / 100, (fh * 30) / 100, (r / 2).max(2), 0xE0F2FE, 235);
    // Front translucent frosted-glass acrylic pocket
    let front_y = fy + (fh * 28) / 100;
    let front_h = fh.saturating_sub((fh * 28) / 100);
    glass_panel(x, front_y, fw, front_h, r, 0x60A5FA, 0x0A84FF, 224, 0xE0F2FE, 0x2563EB, 175);
}

/// Draws a sleek translucent circular shortcut badge with anti-aliased arrow (ZERO square white box!).
fn draw_shortcut_badge_gop(cx: i32, cy: i32, r: i32) {
    let sz = (r * 2) as usize;
    let x = (cx - r).max(0) as usize;
    let y = (cy - r).max(0) as usize;
    glass_panel(x, y, sz, sz, r as usize, 0x0F2340, 0x071224, 235, 0xBAE6FD, 0x38BDF8, 200);
    let d = (r * 42) / 100;
    ammqr_hal::fb_draw_aa_line(cx - d, cy + d, cx + d, cy - d, 11, C_INK, 250);
    ammqr_hal::fb_draw_aa_line(cx + d, cy - d, cx, cy - d, 11, C_INK, 250);
    ammqr_hal::fb_draw_aa_line(cx + d, cy - d, cx + d, cy, 11, C_INK, 250);
}

/// Draws a folded frosted-glass document icon (`Design Notes.md` / source files).
fn draw_doc_folded_gop(surf: &mut DirectGopCanvas, x: usize, y: usize, sz: usize) {
    let dw = (sz * 76) / 100;
    let dx = x + (sz - dw) / 2;
    let r = (sz / 10).max(4);
    surf.fill_rounded(dx + 2, y + 4, dw, sz, r, 0x020612, 130);
    glass_panel(dx, y, dw, sz, r, 0x162944, 0x0C182B, 236, 0xBAE6FD, 0x2563EB, 165);
    // Folded top-right translucent corner accent
    let fold = (dw * 28) / 100;
    surf.fill_rounded(dx + dw - fold - 1, y + 1, fold, fold, 3, 0x38BDF8, 125);
    // Crisp glowing document text lines
    let lx = dx + (dw * 16) / 100;
    let lw = (dw * 68) / 100;
    let l_h = (sz / 18).max(2);
    surf.fill_rounded(lx, y + (sz * 28) / 100, (lw * 55) / 100, l_h + 1, 2, C_CYAN, 235);
    for i in 0..4usize {
        let ly = y + (sz * 44) / 100 + i * (sz * 11 / 100).max(4);
        let w_i = if i == 3 { (lw * 62) / 100 } else { lw };
        surf.fill_rounded(lx, ly, w_i, l_h, 2, 0xCBD5E1, 185);
    }
}

/// Draws a crisp anti-aliased checkmark centered at `(cx, cy)`.
fn draw_checkmark_gop(cx: i32, cy: i32, r: i32, rgb: u32) {
    let hw = (r * 16 / 10).clamp(12, 32);
    let x0 = cx - (r * 45) / 100;
    let y0 = cy + (r * 4) / 100;
    let xm = cx - (r * 10) / 100;
    let ym = cy + (r * 40) / 100;
    let x1 = cx + (r * 48) / 100;
    let y1 = cy - (r * 36) / 100;
    ammqr_hal::fb_draw_aa_line(x0, y0, xm, ym, hw, rgb, 255);
    ammqr_hal::fb_draw_aa_line(xm, ym, x1, y1, hw, rgb, 255);
}

/// Draws our studio-grade **Glowing Bidirectional `#00F0FF` Acoustic Oscilloscope Wave**
/// over a crisp `1px` dark navy grid (matching Launch Film Scene 3!).
fn draw_oscilloscope_gop(
    surf: &mut DirectGopCanvas,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    seed: usize,
) {
    // Deep sapphire oscilloscope chamber with specular rim
    glass_panel(x, y, w, h, 14, 0x061020, 0x0A182D, 248, 0x38BDF8, 0x0EA5E9, 130);

    // Subtle 1px dark-navy scientific grid
    let cols = 12usize;
    let rows = 6usize;
    for c in 1..cols {
        let gx = x + (w * c) / cols;
        surf.fill_rect(gx, y + 6, 1, h.saturating_sub(12), 0x11243D);
    }
    for r in 1..rows {
        let gy = y + (h * r) / rows;
        surf.fill_rect(x + 6, gy, w.saturating_sub(12), 1, 0x11243D);
    }
    // Center reference axis
    let mid_y = (y + h / 2) as i32;
    surf.fill_rect(x + 10, mid_y as usize, w.saturating_sub(20), 1, 0x1B3B60);

    // Pre-shaped high-resolution symmetric acoustic envelope (pure integer harmonic modulation)
    const SAMPLES: usize = 84;
    let pad = 16usize;
    let span = w.saturating_sub(pad * 2).max(16);
    let max_amp = ((h as i32) * 39) / 100;
    let mut amps = [0i32; SAMPLES];
    // Smooth periodic triangle-wave LUT for zero-float harmonic synthesis
    let wave_fn = |k: usize| -> i32 {
        let m = k % 64;
        if m < 16 {
            m as i32 * 16
        } else if m < 48 {
            256 - ((m - 16) as i32 * 16)
        } else {
            -256 + ((m - 48) as i32 * 16)
        }
    };
    for (i, slot) in amps.iter_mut().enumerate() {
        // Taper gracefully near left/right edges like an acoustic voiceprint
        let edge_dist = i.min(SAMPLES - 1 - i) as i32;
        let env = (edge_dist * 256 / 14).clamp(18, 256);
        let h1 = wave_fn(i * 3 + seed * 5).abs();
        let h2 = wave_fn(i * 7 + seed * 11 + 13).abs();
        let h3 = wave_fn(i * 2 + 7).abs();
        let raw = (h1 * 48 + h2 * 36 + h3 * 34) / 118; // 0..256
        let boosted = (raw * 88 / 100 + 30).min(256);
        *slot = (max_amp * env * boosted) / (256 * 256);
    }

    // Pass 1: Vertical glowing cyan harmonic ribs inside the symmetric envelope
    for (i, &amp) in amps.iter().enumerate() {
        let px = (x + pad + (i * span) / (SAMPLES - 1)) as i32;
        let a = amp.max(3);
        ammqr_hal::fb_draw_aa_line(px, mid_y - a, px, mid_y + a, 16, 0x0284C7, 78);
        ammqr_hal::fb_draw_aa_line(px, mid_y - (a * 82) / 100, px, mid_y + (a * 82) / 100, 9, C_NEON, 165);
        ammqr_hal::fb_draw_aa_line(px, mid_y - (a * 42) / 100, px, mid_y + (a * 42) / 100, 7, 0xE0F2FE, 215);
    }

    // Pass 2: Smooth luminous upper & lower glowing contour curves
    for i in 0..(SAMPLES - 1) {
        let x0 = (x + pad + (i * span) / (SAMPLES - 1)) as i32;
        let x1 = (x + pad + ((i + 1) * span) / (SAMPLES - 1)) as i32;
        let a0 = amps[i].max(3);
        let a1 = amps[i + 1].max(3);
        // Wide outer turquoise halo
        ammqr_hal::fb_draw_aa_line(x0, mid_y - a0, x1, mid_y - a1, 34, 0x0EA5E9, 55);
        ammqr_hal::fb_draw_aa_line(x0, mid_y + a0, x1, mid_y + a1, 34, 0x0EA5E9, 55);
        // Vivid #00F0FF contour
        ammqr_hal::fb_draw_aa_line(x0, mid_y - a0, x1, mid_y - a1, 17, C_NEON, 240);
        ammqr_hal::fb_draw_aa_line(x0, mid_y + a0, x1, mid_y + a1, 17, C_NEON, 240);
        // Razor-crisp ice-white core
        ammqr_hal::fb_draw_aa_line(x0, mid_y - a0, x1, mid_y - a1, 8, 0xF0F9FF, 225);
        ammqr_hal::fb_draw_aa_line(x0, mid_y + a0, x1, mid_y + a1, 8, 0xF0F9FF, 225);
    }
}

/// Blends either our procedural vector Launch-Film icons (`Files` slot 0, `Terminal` slot 4)
/// or the embedded RGBA Fluent icon for any slot `0..12`.
fn draw_app_icon_gop(surf: &mut DirectGopCanvas, idx: usize, x: usize, y: usize, sz: usize) {
    match idx {
        0 => draw_folder_fluent_gop(surf, x, y, sz),
        4 => draw_terminal_fluent_gop(surf, x, y, sz),
        _ => surf.blend_fluent_icon(idx, x, y, sz),
    }
}

fn draw_top_menu_bar(
    surf: &mut DirectGopCanvas,
    tx: &mut KernelTextEngine,
    app_name: &str,
    capsule_text: &str,
) {
    let w = surf.width;
    let bar_h = 38usize;
    glass_panel(0, 0, w, bar_h, 0, 0x070E1A, 0x0A1324, 228, 0x38BDF8, 0x1E3A5F, 55);

    // Ammqr crystalline diamond mark + app menu
    surf.fill_rounded(18, 10, 18, 18, 5, C_GLACIER, 245);
    surf.fill_rounded(23, 15, 8, 8, 2, C_ICE, 255);
    tx.draw(AaFontKind::SansSemiBold, 15, 48, 10, app_name, C_INK, 252);
    let app_w = tx.measure(AaFontKind::SansSemiBold, 15, app_name) as usize;
    let menu_x = (48 + app_w + 26) as i32;
    tx.draw(
        AaFontKind::SansRegular,
        14,
        menu_x,
        11,
        "File     Edit     View     Go     Window     Help",
        C_MUTED,
        235,
    );

    // Centered luminous Horizon Signal Capsule
    let cap_tw = tx.measure(AaFontKind::SansSemiBold, 13, capsule_text) as usize;
    let cap_w = (cap_tw + 44).max(280);
    let cap_x = w.saturating_sub(cap_w) / 2;
    glass_panel(cap_x, 6, cap_w, 26, 13, 0x0E1D34, 0x0A1526, 238, C_CYAN, C_GLACIER, 145);
    surf.fill_rounded(cap_x + 12, 15, 8, 8, 4, C_GREEN, 255);
    tx.draw(
        AaFontKind::SansSemiBold,
        13,
        (cap_x + 28) as i32,
        11,
        capsule_text,
        C_ICE,
        250,
    );

    // Right system status telemetry
    let right = "68 MiB RAM   ·   1.4% CPU   ·   TLS 1.3   ·   Fri 09:41";
    let rw = tx.measure(AaFontKind::SansRegular, 13, right) as usize;
    let rx = w.saturating_sub(rw + 22) as i32;
    tx.draw(AaFontKind::SansRegular, 13, rx, 11, right, 0xCBD5E1, 235);
}

fn draw_fluent_dock(surf: &mut DirectGopCanvas, active_idx: usize) {
    let w = surf.width;
    let h = surf.height;
    let count = 12usize;
    let slot = if w >= 1600 { 78usize } else { 62usize };
    let icon_sz = if w >= 1600 { 56usize } else { 44usize };
    let dock_w = count * slot + 42;
    let dock_h = if w >= 1600 { 84usize } else { 68usize };
    let dx = w.saturating_sub(dock_w) / 2;
    let dy = h.saturating_sub(dock_h + 16);

    surf.fill_rounded(dx + 6, dy + 10, dock_w, dock_h, 26, 0x01040B, 175);
    glass_panel(dx, dy, dock_w, dock_h, 26, 0x0E1B30, 0x081120, 224, C_RIM_TL, C_RIM_BR, 125);

    for i in 0..count {
        let cx = dx + 21 + i * slot + slot / 2;
        let sz = if i == active_idx { icon_sz + 6 } else { icon_sz };
        let ix = cx.saturating_sub(sz / 2);
        let iy = dy + (dock_h - 17).saturating_sub(sz);
        if i == active_idx {
            ammqr_hal::fb_fill_radial_orb(
                cx as i32,
                (iy + sz / 2) as i32,
                (sz / 2) as i32,
                0x38BDF8,
                0x0A84FF,
                0x0EA5E9,
                38,
            );
        }
        draw_app_icon_gop(surf, i, ix, iy, sz);
        if i == active_idx {
            surf.fill_rounded(cx.saturating_sub(11), dy + dock_h - 9, 22, 4, 2, C_NEON, 255);
        }
    }
}

fn draw_desktop_shortcuts(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    // Sleek freeform Desktop column on the left (matching WASM & Launch Film!)
    let items: [(&str, u8, bool); 5] = [
        ("Projects", 0, false),
        ("Games", 0, false),
        ("Chrome", 1, true),
        ("WinRAR.exe", 2, true),
        ("Design Notes.md", 3, false),
    ];
    let x = 42usize;
    for (row, &(label, kind, is_shortcut)) in items.iter().enumerate() {
        let y = 70 + row * 124;
        let sz = 68usize;
        match kind {
            0 => draw_folder_fluent_gop(surf, x + 16, y, sz),
            1 => surf.blend_fluent_icon(1, x + 16, y, sz),
            2 => {
                // Fluent 4-tile Windows compatibility emblem for WinRAR.exe
                let bx = x + 22;
                let by = y + 6;
                surf.fill_rounded(bx, by, 26, 26, 6, 0x38BDF8, 250);
                surf.fill_rounded(bx + 30, by, 26, 26, 6, 0x0A84FF, 250);
                surf.fill_rounded(bx, by + 30, 26, 26, 6, 0x0284C7, 250);
                surf.fill_rounded(bx + 30, by + 30, 26, 26, 6, 0x2563EB, 250);
            }
            _ => draw_doc_folded_gop(surf, x + 16, y, sz),
        }
        if is_shortcut {
            draw_shortcut_badge_gop((x + 26) as i32, (y + sz - 10) as i32, 11);
        }
        let lw = tx.measure(AaFontKind::SansSemiBold, 13, label) as usize;
        let cx = (x + 50) as i32;
        surf.fill_rounded(
            (cx - (lw as i32) / 2 - 9).max(8) as usize,
            y + sz + 8,
            lw + 18,
            22,
            8,
            0x050C18,
            195,
        );
        tx.draw_centered(AaFontKind::SansSemiBold, 13, cx, y as i32 + sz as i32 + 11, label, C_INK, 248);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_window_chrome(
    surf: &mut DirectGopCanvas,
    tx: &mut KernelTextEngine,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    title: &str,
    badge: &str,
) {
    // Deep ambient drop shadow + 135deg specular refraction frosted-glass frame
    surf.fill_rounded(x + 10, y + 14, w, h, 20, 0x01040A, 175);
    glass_panel(x, y, w, h, 20, 0x0D1728, 0x09111F, 244, C_RIM_TL, C_RIM_BR, 128);
    // Crisp hairline titlebar divider
    surf.fill_rect(x + 2, y + 48, w.saturating_sub(4), 1, 0x1E3350);
    // macOS/Prism traffic lights
    surf.fill_rounded(x + 20, y + 18, 13, 13, 6, 0xFF5F56, 255);
    surf.fill_rounded(x + 41, y + 18, 13, 13, 6, 0xFFBD2E, 255);
    surf.fill_rounded(x + 62, y + 18, 13, 13, 6, 0x27C93F, 255);
    tx.draw(AaFontKind::SansSemiBold, 16, (x + 92) as i32, (y + 14) as i32, title, C_INK, 252);
    if !badge.is_empty() {
        let bw = tx.measure(AaFontKind::SansSemiBold, 12, badge) as usize + 26;
        let bx = x + w.saturating_sub(bw + 18);
        glass_panel(bx, y + 11, bw, 26, 13, 0x0E2B52, 0x0A1F3D, 235, C_CYAN, C_GLACIER, 175);
        tx.draw(AaFontKind::SansSemiBold, 12, (bx + 13) as i32, (y + 16) as i32, badge, C_ICE, 250);
    }
}

fn draw_toggle(surf: &mut DirectGopCanvas, x: usize, y: usize, on: bool) {
    if on {
        glass_panel(x, y, 48, 26, 13, C_CYAN, C_GLACIER, 250, C_ICE, C_CYAN, 180);
    } else {
        glass_panel(x, y, 48, 26, 13, 0x1E293B, 0x0F172A, 245, 0x64748B, 0x334155, 110);
    }
    let kx = if on { x + 25 } else { x + 3 };
    surf.fill_rounded(kx, y + 3, 20, 20, 10, C_INK, 255);
}

#[allow(clippy::too_many_arguments)]
fn draw_pill_btn(
    tx: &mut KernelTextEngine,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    label: &str,
    primary: bool,
) {
    if primary {
        glass_panel(x, y, w, h, h / 2, 0x38BDF8, 0x0A84FF, 252, C_ICE, C_CYAN, 220);
        tx.draw_centered(
            AaFontKind::SansSemiBold,
            14,
            (x + w / 2) as i32,
            (y + h.saturating_sub(17) / 2) as i32,
            label,
            0x041020,
            255,
        );
    } else {
        glass_panel(x, y, w, h, h / 2, 0x16243A, 0x0E192A, 238, 0x7DD3FC, 0x334155, 125);
        tx.draw_centered(
            AaFontKind::SansSemiBold,
            14,
            (x + w / 2) as i32,
            (y + h.saturating_sub(17) / 2) as i32,
            label,
            C_ICE,
            245,
        );
    }
}

// =============================================================================
// SCENE 1: 01-desktop-fluent
// =============================================================================
fn scene_01_desktop_fluent(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Ammqr OS", "Ammqr OS 1.0  ·  LeanCore Framekernel  ·  0 Unsafe");
    draw_desktop_shortcuts(surf, tx);

    // Floating Frosted-Glass Telemetry Hero Card (calligraphic signature + 3 glowing metric capsules)
    let wx = 200usize;
    let wy = 98usize;
    let ww = 660usize;
    let wh = 264usize;
    surf.fill_rounded(wx + 8, wy + 12, ww, wh, 24, 0x01050C, 155);
    glass_panel(wx, wy, ww, wh, 24, 0x0F1C32, 0x0A1324, 228, C_RIM_TL, C_RIM_BR, 145);
    draw_signature_ammqr_os_gop((wx + 34) as i32, (wy + 24) as i32, 130, 0xE2F1FF);
    tx.draw(
        AaFontKind::SansRegular,
        15,
        (wx + 206) as i32,
        (wy + 34) as i32,
        "Sovereign Rust Framekernel  ·  x86_64 & ARM64",
        C_CYAN,
        245,
    );

    let metrics = [
        ("Idle RAM", "68 MiB", C_NEON),
        ("Cold Boot", "0.7 s", C_AQUA),
        ("Telemetry", "0 Bytes", C_GREEN),
    ];
    for (i, (k, v, col)) in metrics.iter().enumerate() {
        let mx = wx + 30 + i * 204;
        let my = wy + 96;
        glass_panel(mx, my, 188, 102, 18, 0x0E2038, 0x0A1527, 238, *col, 0x1E3A5F, 145);
        tx.draw(AaFontKind::SansSemiBold, 32, (mx + 20) as i32, (my + 20) as i32, v, C_INK, 255);
        tx.draw(AaFontKind::SansRegular, 14, (mx + 20) as i32, (my + 66) as i32, k, *col, 240);
    }
    tx.draw(
        AaFontKind::SansRegular,
        13,
        (wx + 34) as i32,
        (wy + 222) as i32,
        "AQFS CoW Snapshots Active  ·  47/47 Dual-Arch Hardware Gates Verified",
        C_MUTED,
        235,
    );

    // Compact Frosted-Glass Live Signal Widget on right of hero
    let sx = wx + ww + 28;
    let sw = surf.width.saturating_sub(sx + 80);
    if sw >= 420 {
        surf.fill_rounded(sx + 8, wy + 12, sw, wh, 24, 0x01050C, 155);
        glass_panel(sx, wy, sw, wh, 24, 0x0F1C32, 0x0A1324, 228, C_RIM_TL, C_RIM_BR, 140);
        tx.draw(AaFontKind::SansSemiBold, 16, (sx + 26) as i32, (wy + 22) as i32, "Prism Compositor · 60 FPS Live Signal", C_INK, 250);
        tx.draw(AaFontKind::MonoRegular, 13, (sx + sw - 122) as i32, (wy + 24) as i32, "EEVDF 1.4%", C_NEON, 245);
        draw_oscilloscope_gop(surf, sx + 22, wy + 56, sw - 44, 154, 3);
        tx.draw(
            AaFontKind::MonoRegular,
            12,
            (sx + 26) as i32,
            (wy + 224) as i32,
            "PCID TLB 99.4%   ·   AqRing 0-Syscall IPC   ·   Wayland Native",
            C_MUTED,
            235,
        );
    }

    // Floating `Applications` Specular Glass Launcher Strip showing all 12 Fluent Icons!
    let ax = 200usize;
    let ay = 398usize;
    let aw = surf.width.saturating_sub(280);
    let ah = 510usize;
    draw_window_chrome(surf, tx, ax, ay, aw, ah, "Files — Applications", "12 Fluent Apps");
    let cols = 6usize;
    let cell_w = (aw - 64) / cols;
    for (i, name) in FLUENT_ICON_NAMES.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = ax + 32 + col * cell_w + cell_w / 2;
        let iy = ay + 86 + row * 196;
        let sz = 86usize;
        let ix = cx.saturating_sub(sz / 2);
        ammqr_hal::fb_fill_radial_orb(
            cx as i32,
            (iy + sz / 2) as i32,
            46,
            0x38BDF8,
            0x0A84FF,
            0x0EA5E9,
            28,
        );
        draw_app_icon_gop(surf, i, ix, iy, sz);
        tx.draw_centered(AaFontKind::SansSemiBold, 14, cx as i32, (iy + sz + 16) as i32, name, C_INK, 248);
    }

    draw_fluent_dock(surf, 0);
}

// =============================================================================
// SCENE 2: 02-installer-disk
// =============================================================================
fn scene_02_installer_disk(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Installer", "UEFI Live Environment  ·  Dual-Boot Safe");

    let ww = 1560usize.min(surf.width.saturating_sub(120));
    let wh = 864usize.min(surf.height.saturating_sub(160));
    let wx = surf.width.saturating_sub(ww) / 2;
    let wy = 64usize;
    draw_window_chrome(surf, tx, wx, wy, ww, wh, "Ammqr OS Installer Studio", "Non-Destructive GPT");

    // Left Step Rail
    let rail_w = 310usize;
    glass_panel(wx + 2, wy + 50, rail_w, wh.saturating_sub(52), 16, 0x101C30, 0x0B1424, 236, C_CYAN, 0x1E3A5F, 65);
    surf.blend_fluent_icon(6, wx + 28, wy + 76, 56);
    tx.draw(AaFontKind::SansSemiBold, 20, (wx + 98) as i32, (wy + 80) as i32, "Ammqr OS 1.0", C_INK, 255);
    tx.draw(AaFontKind::SansRegular, 13, (wx + 98) as i32, (wy + 108) as i32, "Live UEFI Installer", C_CYAN, 240);

    let steps = [
        ("1. Welcome", "Try live or install to disk", false),
        ("2. Disk & Dual-Boot", "Visual partition studio", true),
        ("3. VaultCrypt", "Full-disk encryption & key", false),
        ("4. Installing", "Streaming AQFS image", false),
        ("5. Complete", "Reboot into Ammqr OS", false),
    ];
    for (i, (t, s, active)) in steps.iter().enumerate() {
        let sy = wy + 168 + i * 78;
        if *active {
            glass_panel(wx + 16, sy, rail_w - 30, 62, 14, 0x112E55, 0x0B203D, 242, C_CYAN, C_GLACIER, 185);
        }
        tx.draw(AaFontKind::SansSemiBold, 15, (wx + 32) as i32, (sy + 12) as i32, t, if *active { C_INK } else { C_MUTED }, 250);
        tx.draw(AaFontKind::SansRegular, 12, (wx + 32) as i32, (sy + 35) as i32, s, if *active { C_CYAN } else { C_DIM }, 235);
    }

    draw_pill_btn(tx, wx + 24, wy + wh - 66, 260, 42, "Try Ammqr OS Live", false);

    // Main Content Area
    let sx = wx + rail_w + 38;
    let sw = ww.saturating_sub(rail_w + 76);
    tx.draw(AaFontKind::SansSemiBold, 30, sx as i32, (wy + 72) as i32, "Visual Disk & Dual-Boot Studio", C_INK, 255);
    tx.draw(
        AaFontKind::SansRegular,
        14,
        sx as i32,
        (wy + 112) as i32,
        "Detected nvme0n1 (512 GB GPT) — Windows 11 Boot Manager preserved cleanly without data loss.",
        C_MUTED,
        240,
    );

    // 3 Mode Cards
    let modes = [
        ("Install Alongside", "Shrink safely & keep Windows 11", true),
        ("Clean Install", "Full-disk AQFS + instant snapshots", false),
        ("Advanced GPT", "Custom EFI, AQFS & zRAM swap", false),
    ];
    let mw = (sw - 36) / 3;
    for (i, (t, sub, sel)) in modes.iter().enumerate() {
        let mx = sx + i * (mw + 18);
        let my = wy + 148;
        glass_panel(
            mx,
            my,
            mw,
            92,
            16,
            if *sel { 0x122D52 } else { 0x111E33 },
            if *sel { 0x0B1E38 } else { 0x0C1526 },
            242,
            if *sel { C_CYAN } else { 0x475569 },
            0x1E3A5F,
            if *sel { 200 } else { 85 },
        );
        tx.draw(AaFontKind::SansSemiBold, 17, (mx + 20) as i32, (my + 22) as i32, t, C_INK, 255);
        tx.draw(AaFontKind::SansRegular, 13, (mx + 20) as i32, (my + 52) as i32, sub, if *sel { C_CYAN } else { C_MUTED }, 240);
    }

    // Dual-Boot Partition Allocation Bar + Glowing 3D Divider Handle
    let by = wy + 264;
    glass_panel(sx, by, sw, 188, 18, 0x111E33, 0x0B1424, 242, 0x7DD3FC, 0x1E3A5F, 110);
    tx.draw(AaFontKind::SansSemiBold, 17, (sx + 24) as i32, (by + 20) as i32, "Storage Allocation — Drag Divider to Resize", C_INK, 252);
    tx.draw(AaFontKind::MonoRegular, 13, (sx + sw - 210) as i32, (by + 23) as i32, "nvme0n1  ·  512 GB SSD", C_CYAN, 245);

    let bar_x = sx + 24;
    let bar_y = by + 64;
    let bar_w = sw - 48;
    let bar_h = 48usize;
    let esp_w = 56usize;
    let win_w = ((bar_w - esp_w) * 60) / 100;
    let amq_w = bar_w.saturating_sub(esp_w + win_w + 14);

    glass_panel(bar_x, bar_y, esp_w, bar_h, 10, 0x475569, 0x334155, 250, 0xCBD5E1, 0x475569, 130);
    tx.draw_centered(AaFontKind::SansSemiBold, 12, (bar_x + esp_w / 2) as i32, (bar_y + 16) as i32, "EFI", C_INK, 250);

    glass_panel(bar_x + esp_w + 6, bar_y, win_w, bar_h, 12, 0x2563EB, 0x1D4ED8, 240, 0x93C5FD, 0x1E40AF, 155);
    tx.draw(AaFontKind::SansSemiBold, 15, (bar_x + esp_w + 26) as i32, (bar_y + 15) as i32, "Windows 11 (NTFS) — 332 GB Preserved", C_INK, 252);

    let kx = bar_x + esp_w + win_w + 10;
    let ax = kx + 8;
    glass_panel(ax, bar_y, amq_w, bar_h, 12, 0x38BDF8, 0x0A84FF, 250, C_ICE, C_CYAN, 210);
    tx.draw(AaFontKind::SansSemiBold, 15, (ax + 22) as i32, (bar_y + 15) as i32, "Ammqr OS (AQFS) — 180 GB", 0x041020, 255);

    // 3D Glowing Glass Divider Orb
    ammqr_hal::fb_fill_radial_orb(kx as i32, (bar_y + bar_h / 2) as i32, 16, 0xFFFFFF, 0x38BDF8, 0x00F0FF, 255);

    tx.draw(AaFontKind::MonoRegular, 13, bar_x as i32, (by + 132) as i32, "EFI System: 512 MB (Reused)   ·   Windows 11: 332 GB (Safe)   ·   Ammqr AQFS: 180 GB (Zstd + CoW)", C_MUTED, 235);
    tx.draw(AaFontKind::MonoRegular, 13, bar_x as i32, (by + 156) as i32, "UEFI Entry: \\EFI\\AMMQR\\BOOTX64.EFI registered cleanly via efibootmgr", C_GREEN, 245);

    // VaultCrypt Card
    let vy = by + 208;
    glass_panel(sx, vy, sw, 134, 18, 0x111E33, 0x0B1424, 242, C_CYAN, 0x1E3A5F, 120);
    tx.draw(AaFontKind::SansSemiBold, 17, (sx + 24) as i32, (vy + 20) as i32, "Encrypt Disk with VaultCrypt (PBKDF2-HMAC-SHA256 + AES-256)", C_INK, 252);
    draw_toggle(surf, sx + sw - 74, vy + 18, true);
    tx.draw(AaFontKind::MonoRegular, 16, (sx + 24) as i32, (vy + 58) as i32, "Recovery Key:   AQRK-94F2-C8A1-7E0B-55D9-30AB", C_CYAN, 250);
    tx.draw(AaFontKind::SansRegular, 13, (sx + 24) as i32, (vy + 94) as i32, "Zero backdoors. Keys remain 100% on your local silicon with hardware TPM2 sealing.", C_MUTED, 235);

    // Live Copy Progress Card
    let py = vy + 154;
    glass_panel(sx, py, sw, 124, 18, 0x10223A, 0x0A1628, 246, C_CYAN, C_GLACIER, 135);
    tx.draw(AaFontKind::SansSemiBold, 16, (sx + 24) as i32, (py + 18) as i32, "Installing Ammqr OS 1.0  —  68%   ·   640 MB/s   ·   ETA 00:05", C_INK, 252);
    surf.fill_rounded(sx + 24, py + 52, sw - 48, 14, 7, 0x08101E, 255);
    glass_panel(sx + 24, py + 52, ((sw - 48) * 68) / 100, 14, 7, C_NEON, C_GLACIER, 255, C_ICE, C_CYAN, 180);
    tx.draw(AaFontKind::SansRegular, 14, (sx + 24) as i32, (py + 82) as i32, "Slide 4/5: Instant AQFS Snapshots — roll back any system update in under 1 second.", C_AQUA, 245);

    draw_pill_btn(tx, sx + sw - 224, wy + wh - 66, 206, 42, "Install Ammqr OS", true);
    draw_fluent_dock(surf, 6);
}

// =============================================================================
// SCENE 3: 03-oobe-personalize (Launch-Film Scene 2 "Make It Yours" Exact Match!)
// =============================================================================
fn scene_03_oobe_personalize(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Setup Studio", "Make It Yours  ·  Personalization & Dev Toolchains");

    let ww = 1520usize.min(surf.width.saturating_sub(140));
    let wh = 860usize.min(surf.height.saturating_sub(160));
    let wx = surf.width.saturating_sub(ww) / 2;
    let wy = 64usize;
    draw_window_chrome(surf, tx, wx, wy, ww, wh, "Ammqr OS Setup", "Offline Ready");

    // =========================================================================
    // LEFT COLUMN: Calligraphic `Ammqr OS` + "Make It Yours" + 5 3D Orbs + Slider + Ed25519
    // =========================================================================
    let lx = wx + 66;
    draw_signature_ammqr_os_gop(lx as i32, (wy + 82) as i32, 165, 0xE2F1FF);
    tx.draw(AaFontKind::SansSemiBold, 46, lx as i32, (wy + 138) as i32, "Make It Yours", C_INK, 255);

    tx.draw(AaFontKind::SansSemiBold, 20, lx as i32, (wy + 236) as i32, "Personalization", C_INK, 248);
    tx.draw(AaFontKind::SansRegular, 15, lx as i32, (wy + 266) as i32, "Accent Color", C_MUTED, 235);

    // 5 Glowing 3D Glass Spheres (`fb_fill_radial_orb`!)
    let orbs: [(u32, u32, u32, bool); 5] = [
        (0xF8FAFC, 0x94A3B8, 0xE0F2FE, false),
        (0x6EE7B7, 0x0D9488, 0x2DD4BF, false),
        (0x7DD3FC, 0x0284C7, 0x38BDF8, false),
        (0x60A5FA, 0x1D4ED8, 0x3B82F6, false),
        (0x38BDF8, 0x1E40AF, 0x0A84FF, true),
    ];
    let orb_cy = (wy + 344) as i32;
    for (i, &(core, edge, glow, sel)) in orbs.iter().enumerate() {
        let ox = (lx + 38 + i * 108) as i32;
        if sel {
            // Crisp glowing outer ring halo
            ammqr_hal::fb_fill_radial_orb(ox, orb_cy, 44, 0x38BDF8, 0x0A84FF, 0x00F0FF, 85);
            surf.draw_rounded_border((ox - 39) as usize, (orb_cy - 39) as usize, 78, 78, 39, C_INK, 245);
        }
        ammqr_hal::fb_fill_radial_orb(ox, orb_cy, 30, core, edge, glow, 255);
        if sel {
            draw_checkmark_gop(ox, orb_cy, 19, C_INK);
        }
    }

    // Dual-Boot Storage Allocation Glowing Slider
    let sl_y = wy + 448;
    tx.draw(AaFontKind::SansSemiBold, 20, lx as i32, sl_y as i32, "Setup", C_INK, 248);
    tx.draw(AaFontKind::SansRegular, 15, lx as i32, (sl_y + 30) as i32, "Dual-Boot Storage Allocation", C_MUTED, 235);

    let sl_w = 536usize;
    let track_y = sl_y + 74;
    surf.fill_rounded(lx, track_y, sl_w, 12, 6, 0x0B1526, 255);
    surf.draw_rounded_border(lx, track_y, sl_w, 12, 6, 0x38BDF8, 85);
    let fill_w = (sl_w * 224) / 512;
    glass_panel(lx, track_y, fill_w, 12, 6, C_NEON, C_GLACIER, 255, C_ICE, C_CYAN, 180);
    ammqr_hal::fb_fill_radial_orb((lx + fill_w) as i32, (track_y + 6) as i32, 16, 0xFFFFFF, 0x38BDF8, 0x00F0FF, 255);

    tx.draw(AaFontKind::SansRegular, 15, lx as i32, (track_y + 28) as i32, "Ammqr OS (224 GB)", 0xBAE6FD, 245);
    let ext_lbl = "External (288 GB)";
    let ew = tx.measure(AaFontKind::SansRegular, 15, ext_lbl) as usize;
    tx.draw(AaFontKind::SansRegular, 15, (lx + sl_w - ew) as i32, (track_y + 28) as i32, ext_lbl, C_MUTED, 235);

    // Live Generated Ed25519 SSH Key Specular Card
    let ky = sl_y + 158;
    glass_panel(lx, ky, sl_w, 76, 16, 0x0F1F38, 0x0A1527, 242, C_CYAN, C_GLACIER, 145);
    tx.draw(AaFontKind::MonoRegular, 14, (lx + 20) as i32, (ky + 14) as i32, "~/.ssh/id_ed25519 (Generated)", C_AQUA, 250);
    tx.draw(AaFontKind::MonoRegular, 13, (lx + 20) as i32, (ky + 42) as i32, "SHA256:a3c9611d461acfa70d990b1e2", 0xCBD5E1, 235);
    draw_pill_btn(tx, lx + sl_w - 124, ky + 19, 108, 38, "Copy Key", true);

    // =========================================================================
    // RIGHT COLUMN: Live 16:9 Desktop Preview + 4 Glass-Wave Wallpapers + 2x2 Dev Toolchains
    // =========================================================================
    let rx = wx + 706;
    let rw = ww.saturating_sub(770);
    tx.draw(AaFontKind::SansSemiBold, 17, rx as i32, (wy + 88) as i32, "Desktop Preview", C_ICE, 240);

    let py = wy + 122;
    let ph = 326usize;
    // Live silky volumetric wallpaper preview inside 16:9 rounded frame!
    ammqr_hal::fb_fill_silk_wallpaper(rx as u32, py as u32, rw as u32, ph as u32, 18, 0);
    surf.draw_rounded_border(rx, py, rw, ph, 18, C_RIM_TL, 165);
    // Mini Horizon topbar
    surf.fill_rounded(rx + 2, py + 2, rw - 4, 24, 10, 0x060D19, 225);
    tx.draw(AaFontKind::SansSemiBold, 12, (rx + 18) as i32, (py + 7) as i32, "Ammqr OS 1.0  ·  68 MiB", C_ICE, 245);
    // Centered mini glass app card with 4 sharp icons (including new Terminal >_!)
    let mcw = 320usize;
    let mch = 136usize;
    let mcx = rx + (rw - mcw) / 2;
    let mcy = py + 74;
    glass_panel(mcx, mcy, mcw, mch, 16, 0x0F2038, 0x0A1527, 220, C_RIM_TL, C_CYAN, 155);
    let mini_icons = [0usize, 3, 4, 6];
    for (i, &ic) in mini_icons.iter().enumerate() {
        draw_app_icon_gop(surf, ic, mcx + 28 + i * 70, mcy + 40, 52);
    }
    // Mini specular Dock inside preview
    let mdw = 290usize;
    let mdx = rx + (rw - mdw) / 2;
    let mdy = py + ph - 50;
    glass_panel(mdx, mdy, mdw, 38, 14, 0x0E1D34, 0x091322, 232, C_RIM_TL, C_GLACIER, 140);
    for (i, &ic) in [0usize, 1, 2, 3, 4, 6].iter().enumerate() {
        draw_app_icon_gop(surf, ic, mdx + 22 + i * 44, mdy + 6, 26);
    }

    // 4 Theme / Wallpaper Volumetric Silk Preview Cards
    let wy_wp = py + ph + 28;
    tx.draw(AaFontKind::SansSemiBold, 17, rx as i32, wy_wp as i32, "Theme / Wallpaper", C_ICE, 240);
    let tile_w = (rw - 48) / 4;
    for i in 0..4usize {
        let tx0 = rx + i * (tile_w + 16);
        let ty0 = wy_wp + 32;
        ammqr_hal::fb_fill_silk_wallpaper(tx0 as u32, ty0 as u32, tile_w as u32, 88, 14, i as u8);
        surf.draw_rounded_border(
            tx0,
            ty0,
            tile_w,
            88,
            14,
            if i == 0 { C_CYAN } else { 0x64748B },
            if i == 0 { 245 } else { 115 },
        );
    }

    // 2x2 Developer Toolchain Options Cards
    let dy_dev = wy_wp + 144;
    tx.draw(AaFontKind::SansSemiBold, 17, rx as i32, dy_dev as i32, "Developer Toolchain Options", C_ICE, 240);
    let tools = [
        ("C++", "Clang 19 / CMake", 0x38BDF8),
        ("Python", "3.12 · pip / venv", 0xFBBF24),
        ("Java", "OpenJDK 21 LTS", 0x60A5FA),
        ("SSH Key", "Ed25519 Auto", 0x2DD4BF),
    ];
    let cw2 = (rw - 18) / 2;
    for (i, (title, sub, dot)) in tools.iter().enumerate() {
        let tx0 = rx + (i % 2) * (cw2 + 18);
        let ty0 = dy_dev + 32 + (i / 2) * 68;
        glass_panel(tx0, ty0, cw2, 56, 28, 0x0F1F38, 0x0A1527, 242, C_CYAN, 0x1E3A5F, 130);
        ammqr_hal::fb_fill_radial_orb((tx0 + 28) as i32, (ty0 + 28) as i32, 13, C_ICE, *dot, *dot, 245);
        tx.draw(AaFontKind::SansSemiBold, 15, (tx0 + 52) as i32, (ty0 + 10) as i32, title, C_INK, 252);
        tx.draw(AaFontKind::MonoRegular, 12, (tx0 + 52) as i32, (ty0 + 31) as i32, sub, C_MUTED, 235);
        draw_toggle(surf, tx0 + cw2 - 64, ty0 + 15, true);
    }

    // Bottom Actions (`Cancel` + luminous `Finish Setup`)
    draw_pill_btn(tx, rx + rw - 356, wy + wh - 66, 146, 44, "Cancel", false);
    draw_pill_btn(tx, rx + rw - 196, wy + wh - 66, 196, 44, "Finish Setup", true);

    draw_fluent_dock(surf, 6);
}

// =============================================================================
// SCENE 4: 04-terminal-ssh-split (Launch-Film Scene 3 Split aqsh + btop++ Oscilloscope!)
// =============================================================================
fn scene_04_terminal_ssh_split(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Terminal", "aqsh 5.2  ·  Split btop++ Oscilloscope  ·  SSH Ed25519");

    let ww = 1720usize.min(surf.width.saturating_sub(80));
    let wh = 876usize.min(surf.height.saturating_sub(150));
    let wx = surf.width.saturating_sub(ww) / 2;
    let wy = 56usize;
    draw_window_chrome(
        surf,
        tx,
        wx,
        wy,
        ww,
        wh,
        "Terminal  —  aqsh   [Tab 1: ssh ammqr-vds]   [Tab 2: btop++]",
        "btop Split Active",
    );

    let split_x = wx + (ww * 53) / 100;
    surf.fill_rect(split_x, wy + 50, 2, wh.saturating_sub(52), 0x1E3A5F);

    // LEFT PANE: Syntax-highlighted `aqsh` + real SSH + CMake Ninja + clickable links + ghost autosuggest
    let lx = (wx + 28) as i32;
    let mut ly = (wy + 72) as i32;
    let lines: [(&str, u32, u16); 22] = [
        ("ammar@ammqr ~/Projects/Ammqr (main) [ssh:vds] >", C_CYAN, 15),
        ("ssh -i ~/.ssh/id_ed25519 root@5.175.201.185", C_INK, 15),
        ("Host key ED25519 SHA256:n7Ki5buB05X9QT5 verified (known_hosts OK)", C_GREEN, 13),
        ("Linux server1.ammqr.com 6.12.0-264.20.1.el10_3.x86_64 GNU/Linux", C_MUTED, 13),
        ("uid=0(root) gid=0(root) groups=0(root),963(docker)", C_MUTED, 13),
        ("", C_INK, 12),
        ("ammar@ammqr ~/Projects/Ammqr (main) >", C_CYAN, 15),
        ("cmake -B build -G Ninja && cmake --build build --config Release", C_INK, 14),
        ("-- The CXX compiler identification is Clang 19.1.0", C_MUTED, 13),
        ("-- Configuring done (0.14s)  ·  Generating done (0.02s)", C_MUTED, 13),
        ("[1/4] Building CXX object kernel_bridge.cpp.o", C_AQUA, 13),
        ("[2/4] Building CXX object aqfs_journal.cpp.o", C_AQUA, 13),
        ("[3/4] Building CXX object wayland_shm.cpp.o", C_AQUA, 13),
        ("[4/4] Linking CXX executable ammqr_cpp20_demo  ->  CPP20_CMAKE_OK", C_GREEN, 13),
        ("", C_INK, 12),
        ("Clickable Hyperlinks Detected (Cmd+Click):", C_AMBER, 13),
        ("  https://ammqr.org/docs                 -> Open in Atlas", C_CYAN, 13),
        ("  kernel/src/desktop/mod.rs:42:5         -> Open in Code", C_CYAN, 13),
        ("", C_INK, 12),
        ("ammar@ammqr ~/Projects/Ammqr (main) [84ms] >", C_CYAN, 15),
        ("GHOST_PROMPT", C_INK, 16),
        ("Ctrl+R Fuzzy History:  * cmake --build build --config Release (score 98)", C_MUTED, 13),
    ];
    for &(txt, col, sz) in &lines {
        if txt == "GHOST_PROMPT" {
            tx.draw(AaFontKind::MonoRegular, 16, lx, ly, "git", C_AQUA, 255);
            tx.draw(AaFontKind::MonoRegular, 16, lx + 42, ly, "push", C_INK, 255);
            tx.draw(AaFontKind::MonoRegular, 16, lx + 94, ly, "ori", C_CYAN, 255);
            surf.fill_rect((lx + 126) as usize, (ly + 1) as usize, 9, 18, C_NEON);
            tx.draw(AaFontKind::MonoRegular, 16, lx + 138, ly, "gin main --tags   [Tab]", C_DIM, 235);
        } else if !txt.is_empty() {
            tx.draw(AaFontKind::MonoRegular, sz, lx, ly, txt, col, 248);
        }
        ly += if sz >= 15 { 31 } else if txt.is_empty() { 16 } else { 25 };
    }

    // RIGHT PANE: `btop++` Glowing Bidirectional `#00F0FF` Oscilloscope + 8-Core + Process Matrix + 68 MiB / 0.7s Pills
    let rx = split_x + 24;
    let rw = (wx + ww).saturating_sub(rx + 24);
    let ry = wy + 66;
    tx.draw(AaFontKind::MonoRegular, 16, rx as i32, ry as i32, "btop++  ·  LeanCore EEVDF  ·  up 04:18:22", C_CYAN, 250);
    tx.draw(AaFontKind::MonoRegular, 15, (rx + rw - 110) as i32, ry as i32, "CPU  3.4%", C_NEON, 255);

    // Large Glowing Bidirectional `#00F0FF` Acoustic Oscilloscope Wave!
    draw_oscilloscope_gop(surf, rx, ry + 30, rw, 224, 5);
    tx.draw(AaFontKind::MonoRegular, 12, (rx + 16) as i32, (ry + 40) as i32, "OSCILLOSCOPE · EEVDF 60HZ", C_MUTED, 235);
    tx.draw(AaFontKind::MonoRegular, 12, (rx + rw - 120) as i32, (ry + 40) as i32, "PCID 99.4%", C_NEON, 245);

    // 8-Core EEVDF Bars (2 columns x 4 rows)
    let cy_cores = ry + 272;
    glass_panel(rx, cy_cores, rw, 134, 14, 0x0B1628, 0x081120, 242, 0x38BDF8, 0x1E3A5F, 95);
    tx.draw(AaFontKind::MonoRegular, 12, (rx + 18) as i32, (cy_cores + 12) as i32, "CORES 0..7  ·  3.80 GHz PCID + ASID", C_CYAN, 240);
    let loads = [16usize, 24, 21, 18, 28, 32, 19, 25];
    let col_w = (rw - 52) / 2;
    for r in 0..4usize {
        for side in 0..2usize {
            let c = side * 4 + r;
            let cx0 = rx + 18 + side * (col_w + 18);
            let cy0 = cy_cores + 38 + r * 22;
            let lbl = alloc::format!("C{c}");
            tx.draw(AaFontKind::MonoRegular, 13, cx0 as i32, cy0 as i32, &lbl, 0x7DD3FC, 240);
            let bx = cx0 + 30;
            let bw = col_w.saturating_sub(78);
            surf.fill_rounded(bx, cy0 + 4, bw, 8, 4, 0x13223A, 255);
            surf.fill_rounded(bx, cy0 + 4, (bw * loads[c]) / 100, 8, 4, if loads[c] > 26 { C_NEON } else { C_CYAN }, 250);
            let pct = alloc::format!("{:2}%", loads[c]);
            tx.draw(AaFontKind::MonoRegular, 13, (bx + bw + 8) as i32, cy0 as i32, &pct, 0xBAE6FD, 240);
        }
    }

    // Live Memory & Process Table
    let py_top = cy_cores + 150;
    glass_panel(rx, py_top, rw, 210, 14, 0x0B1628, 0x081120, 242, 0x38BDF8, 0x1E3A5F, 95);
    tx.draw(AaFontKind::MonoRegular, 13, (rx + 18) as i32, (py_top + 14) as i32, "MEMORY: 68 MiB / 16384 MiB (0.4%)   ·   zRAM LZ4 83x", C_GREEN, 250);
    surf.fill_rounded(rx + 18, py_top + 38, rw - 36, 10, 5, 0x13223A, 255);
    surf.fill_rounded(rx + 18, py_top + 38, 64, 10, 5, C_GREEN, 255);

    let procs = [
        ("PID", "PROGRAM", "CPU%", "MEM", "STATE", C_CYAN),
        ("0001", "prism-compositor", "0.7%", "28.4M", "60 FPS", C_INK),
        ("0012", "aqfs-cowd", "0.2%", "11.2M", "CoW OK", C_INK),
        ("0024", "netfsd-ssh2", "0.3%", " 8.6M", "SFTP", C_AQUA),
        ("0048", "aqsh-terminal", "0.4%", "12.1M", "ACTIVE", C_INK),
        ("0091", "btop-elf64", "0.3%", " 7.7M", "LIVE", C_NEON),
    ];
    for (i, &(pid, prog, cpu, mem, st, col)) in procs.iter().enumerate() {
        let py_i = (py_top + 60 + i * 24) as i32;
        tx.draw(AaFontKind::MonoRegular, 13, (rx + 18) as i32, py_i, pid, col, 240);
        tx.draw(AaFontKind::MonoRegular, 13, (rx + 84) as i32, py_i, prog, col, 245);
        tx.draw(AaFontKind::MonoRegular, 13, (rx + rw - 240) as i32, py_i, cpu, if i == 0 { C_CYAN } else { C_NEON }, 245);
        tx.draw(AaFontKind::MonoRegular, 13, (rx + rw - 170) as i32, py_i, mem, col, 240);
        tx.draw(AaFontKind::MonoRegular, 13, (rx + rw - 92) as i32, py_i, st, if i == 0 { C_CYAN } else { C_GREEN }, 245);
    }

    // Two Floating 3D Specular Glass Metric Capsules (`68 MiB` & `0.7s`) matching Launch Film Scene 3!
    let cy_cap = wy + wh - 114;
    let cap_w = (rw - 24) / 2;
    glass_panel(rx, cy_cap, cap_w, 92, 46, 0x0F223D, 0x091629, 246, C_NEON, C_GLACIER, 210);
    tx.draw(AaFontKind::SansSemiBold, 34, (rx + 36) as i32, (cy_cap + 16) as i32, "68 MiB", C_INK, 255);
    tx.draw(AaFontKind::SansRegular, 14, (rx + 38) as i32, (cy_cap + 58) as i32, "Idle RAM Footprint", C_CYAN, 245);

    let cx2 = rx + cap_w + 24;
    glass_panel(cx2, cy_cap, cap_w, 92, 46, 0x0E2438, 0x081626, 246, C_AQUA, C_GLACIER, 210);
    tx.draw(AaFontKind::SansSemiBold, 34, (cx2 + 36) as i32, (cy_cap + 16) as i32, "0.7 s", C_INK, 255);
    tx.draw(AaFontKind::SansRegular, 14, (cx2 + 38) as i32, (cy_cap + 58) as i32, "Cold UEFI Boot", C_AQUA, 245);

    draw_fluent_dock(surf, 4);
}

// =============================================================================
// SCENE 5: 05-files-miller-sftp (Launch-Film Scene 4 Miller Columns + SFTP Connected!)
// =============================================================================
fn scene_05_files_miller_sftp(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Files", "netfsd SFTP Mount  ·  root@5.175.201.185  ·  Miller Columns");

    let ww = 1660usize.min(surf.width.saturating_sub(100));
    let wh = 860usize.min(surf.height.saturating_sub(160));
    let wx = surf.width.saturating_sub(ww) / 2;
    let wy = 64usize;
    draw_window_chrome(
        surf,
        tx,
        wx,
        wy,
        ww,
        wh,
        "Files  —  sftp://root@5.175.201.185/Projects/Ammqr",
        "SFTP Connected",
    );

    // Sidebar (`280px`)
    let sb_w = 280usize;
    glass_panel(wx + 2, wy + 50, sb_w, wh.saturating_sub(52), 16, 0x101C30, 0x0A1322, 238, C_CYAN, 0x1E3A5F, 65);

    tx.draw(AaFontKind::SansSemiBold, 12, (wx + 26) as i32, (wy + 70) as i32, "FAVORITES", C_DIM, 235);
    let favs = ["Applications", "Desktop", "Documents", "Downloads", "Projects"];
    for (i, item) in favs.iter().enumerate() {
        let fy = wy + 98 + i * 44;
        if i == 4 {
            glass_panel(wx + 16, fy - 6, sb_w - 30, 36, 10, 0x13325C, 0x0C2240, 242, C_CYAN, C_GLACIER, 165);
        }
        draw_folder_fluent_gop(surf, wx + 28, fy + 2, 20);
        tx.draw(AaFontKind::SansSemiBold, 14, (wx + 58) as i32, (fy + 3) as i32, item, if i == 4 { C_INK } else { C_MUTED }, 248);
    }

    tx.draw(AaFontKind::SansSemiBold, 12, (wx + 26) as i32, (wy + 340) as i32, "REMOTE MOUNTS (NETFSD)", C_DIM, 235);
    // Glowing SFTP Connected Card!
    glass_panel(wx + 16, wy + 366, sb_w - 30, 92, 16, 0x12325E, 0x0B2142, 248, C_NEON, C_GLACIER, 215);
    surf.fill_rounded(wx + 30, wy + 384, 10, 10, 5, C_GREEN, 255);
    tx.draw(AaFontKind::SansSemiBold, 16, (wx + 48) as i32, (wy + 379) as i32, "SFTP Connected", C_INK, 255);
    tx.draw(AaFontKind::MonoRegular, 13, (wx + 30) as i32, (wy + 408) as i32, "root@5.175.201.185:22", C_ICE, 245);
    tx.draw(AaFontKind::MonoRegular, 11, (wx + 30) as i32, (wy + 432) as i32, "ChaCha20-Poly1305 · Ed25519", C_AQUA, 240);

    tx.draw(AaFontKind::SansSemiBold, 12, (wx + 26) as i32, (wy + 488) as i32, "LOCATIONS", C_DIM, 235);
    tx.draw(AaFontKind::SansSemiBold, 14, (wx + 28) as i32, (wy + 514) as i32, "Ammqr HD (AQFS CoW)", C_INK, 245);
    tx.draw(AaFontKind::SansRegular, 13, (wx + 28) as i32, (wy + 538) as i32, "142 GB available of 256 GB", C_MUTED, 235);

    // Sub-toolbar inside Files stage
    let st_x = wx + sb_w + 4;
    let st_w = ww.saturating_sub(sb_w + 6);
    surf.fill_rect(st_x, wy + 100, st_w, 1, 0x1E3350);
    tx.draw(AaFontKind::SansSemiBold, 15, (st_x + 24) as i32, (wy + 66) as i32, "<   >     Projects  /  Ammqr  /  kernel  /  src", C_INK, 248);
    draw_pill_btn(tx, st_x + st_w - 310, wy + 58, 140, 32, "Miller Columns", true);
    draw_pill_btn(tx, st_x + st_w - 156, wy + 58, 138, 32, "Space: Preview", false);

    // 3 Miller Columns + Quick Look Inspector Column
    let col_w = st_w / 4;
    let cy = wy + 101;
    let ch = wh.saturating_sub(103);
    for c in 1..4usize {
        surf.fill_rect(st_x + c * col_w, cy, 1, ch, 0x1E3350);
    }

    let c1 = [
        ("Ammqr", true, true),
        ("HyperFrames", true, false),
        ("arduino-blink", true, false),
        ("devkit-cpp", true, false),
        ("README.md", false, false),
        ("deploy.sh", false, false),
    ];
    let c2 = [
        ("kernel", true, true),
        ("libs", true, false),
        ("xtask", true, false),
        ("tools", true, false),
        ("web-ammqr-org", true, false),
        ("Cargo.toml", false, false),
    ];
    let c3 = [
        ("desktop", true, false),
        ("linux_exec", true, false),
        ("mod.rs", false, true),
        ("sched.rs", false, false),
        ("net.rs", false, false),
        ("main.rs", false, false),
    ];
    for (ci, items) in [&c1[..], &c2[..], &c3[..]].iter().enumerate() {
        let cx = st_x + ci * col_w;
        for (ri, (name, is_dir, sel)) in items.iter().enumerate() {
            let ry = cy + 20 + ri * 52;
            if *sel {
                glass_panel(cx + 12, ry - 5, col_w - 24, 40, 10, 0x133460, 0x0D2445, 245, C_CYAN, C_GLACIER, 185);
            }
            if *is_dir {
                draw_folder_fluent_gop(surf, cx + 24, ry + 3, 24);
            } else {
                draw_doc_folded_gop(surf, cx + 24, ry + 3, 24);
            }
            tx.draw(
                AaFontKind::SansSemiBold,
                14,
                (cx + 58) as i32,
                (ry + 6) as i32,
                name,
                if *sel { C_INK } else { 0xCBD5E1 },
                248,
            );
            if *is_dir {
                tx.draw(AaFontKind::SansSemiBold, 14, (cx + col_w - 30) as i32, (ry + 6) as i32, ">", C_MUTED, 235);
            }
        }
    }

    // Column 4: Live Quick Look Inspector
    let px = st_x + 3 * col_w + 22;
    let pw = col_w.saturating_sub(44);
    glass_panel(px, cy + 22, pw, 182, 18, 0x0B1526, 0x08101E, 245, C_CYAN, 0x1E3A5F, 135);
    surf.blend_fluent_icon(3, px + pw.saturating_sub(92) / 2, cy + 66, 92);
    tx.draw(AaFontKind::SansSemiBold, 20, (px + 6) as i32, (cy + 222) as i32, "mod.rs", C_INK, 255);
    tx.draw(AaFontKind::MonoRegular, 13, (px + 6) as i32, (cy + 252) as i32, "Rust Source  ·  44.2 KB", C_CYAN, 245);
    tx.draw(AaFontKind::SansRegular, 13, (px + 6) as i32, (cy + 290) as i32, "Location:  sftp://ammqr-vds", C_MUTED, 235);
    tx.draw(AaFontKind::MonoRegular, 13, (px + 6) as i32, (cy + 316) as i32, "Safety:    #![forbid(unsafe)]", C_GREEN, 245);
    tx.draw(AaFontKind::SansRegular, 13, (px + 6) as i32, (cy + 342) as i32, "Snapshot:  AQFS Immutable CoW", C_AQUA, 240);
    draw_pill_btn(tx, px + 4, cy + 392, pw.saturating_sub(8), 40, "Open in Code Editor", true);
    draw_pill_btn(tx, px + 4, cy + 444, pw.saturating_sub(8), 40, "Quick Look [Space]", false);

    draw_fluent_dock(surf, 0);
}

// =============================================================================
// SCENE 6: 06-atlas-live-web (Safari + Edge `Atlas v2` Split View & DevTools REPL)
// =============================================================================
fn scene_06_atlas_live_web(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Atlas v2", "Safari + Edge Engine  ·  TLS 1.3 + QUIC  ·  Zero Trackers");

    let ww = 1696usize.min(surf.width.saturating_sub(84));
    let wh = 876usize.min(surf.height.saturating_sub(148));
    let wx = surf.width.saturating_sub(ww) / 2;
    let wy = 56usize;
    draw_window_chrome(surf, tx, wx, wy, ww, wh, "Atlas v2  —  Split View · Privacy Shield · AtlasJsV2", "Personal Workspace");

    // 1. Horizontal Top Tab Strip (`Ammqr Dev` Tab Group + 2 Live Tabs + `+`)
    let tby = wy + 48;
    glass_panel(wx + 20, tby, 118, 30, 12, 0x0E2F54, 0x0A213D, 245, C_CYAN, C_GLACIER, 175);
    tx.draw_centered(AaFontKind::SansSemiBold, 12, (wx + 79) as i32, (tby + 7) as i32, "Ammqr Dev", C_CYAN, 252);

    glass_panel(wx + 148, tby, 248, 30, 12, 0x152E52, 0x0F223D, 250, C_NEON, C_CYAN, 185);
    surf.fill_rounded(wx + 162, tby + 11, 8, 8, 4, C_NEON, 255);
    tx.draw(AaFontKind::SansSemiBold, 13, (wx + 178) as i32, (tby + 7) as i32, "Ammqr OS — Google Search", C_INK, 255);

    glass_panel(wx + 404, tby, 236, 30, 12, 0x101C30, 0x0B1525, 235, 0x334155, 0x1E293B, 115);
    surf.fill_rounded(wx + 418, tby + 11, 8, 8, 4, C_AQUA, 245);
    tx.draw(AaFontKind::SansRegular, 13, (wx + 434) as i32, (tby + 7) as i32, "Atlas v2 · JS & CSS3 Lab", C_MUTED, 240);

    glass_panel(wx + 648, tby, 32, 30, 12, 0x132238, 0x0D1829, 235, 0x475569, 0x1E293B, 110);
    tx.draw_centered(AaFontKind::SansSemiBold, 15, (wx + 664) as i32, (tby + 6) as i32, "+", C_INK, 245);

    // 2. Navigation Toolbar + Smart Omnibox + Safari/Edge Controls
    let ty = tby + 38;
    glass_panel(wx + 20, ty, 38, 34, 10, 0x16243A, 0x0E192A, 240, 0x7DD3FC, 0x334155, 110);
    tx.draw_centered(AaFontKind::SansSemiBold, 15, (wx + 39) as i32, (ty + 7) as i32, "<", C_INK, 250);
    glass_panel(wx + 64, ty, 38, 34, 10, 0x16243A, 0x0E192A, 240, 0x475569, 0x334155, 90);
    tx.draw_centered(AaFontKind::SansSemiBold, 15, (wx + 83) as i32, (ty + 7) as i32, ">", C_MUTED, 230);

    let url_w = ww.saturating_sub(556);
    let url_x = wx + 114;
    glass_panel(url_x, ty, url_w, 34, 17, 0x0B1526, 0x08101E, 248, C_CYAN, C_GLACIER, 155);
    surf.fill_rounded(url_x + 16, ty + 10, 14, 14, 7, C_GREEN, 255);
    tx.draw(AaFontKind::MonoRegular, 14, (url_x + 42) as i32, (ty + 8) as i32, "https://www.google.com/search?q=Ammqr+OS  ·  TLS 1.3 HSTS", C_INK, 250);

    let rx_btn = url_x + url_w + 14;
    draw_pill_btn(tx, rx_btn, ty + 1, 108, 32, "Split View", true);
    draw_pill_btn(tx, rx_btn + 116, ty + 1, 102, 32, "Shield ON", false);
    draw_pill_btn(tx, rx_btn + 226, ty + 1, 98, 32, "VaultPass", false);
    draw_pill_btn(tx, rx_btn + 332, ty + 1, 90, 32, "</> REPL", true);

    // 3. Bookmarks Bar
    let bmy = ty + 42;
    let bms = ["Ammqr OS", "Google", "GitHub", "Wikipedia", "JS & CSS3 Lab", "WineBridge Docs"];
    for (i, bm) in bms.iter().enumerate() {
        let bx = wx + 22 + i * 138;
        surf.fill_rounded(bx, bmy, 128, 24, 10, 0x101E34, 235);
        surf.fill_rounded(bx + 10, bmy + 8, 7, 7, 3, C_CYAN, 250);
        tx.draw(AaFontKind::SansRegular, 12, (bx + 24) as i32, (bmy + 5) as i32, bm, C_INK, 240);
    }
    tx.draw(AaFontKind::MonoRegular, 12, (wx + ww - 270) as i32, (bmy + 5) as i32, "Reading   ·   History   ·   Extensions", C_MUTED, 235);

    // 4. Live Split View Content Area (Left: Google Search, Right: Privacy Shield + AtlasJsV2 DevTools REPL!)
    let px = wx + 18;
    let py = bmy + 32;
    let pw = ww - 36;
    let ph = wh.saturating_sub(py - wy + 18);
    let left_w = (pw * 58) / 100;
    let right_x = px + left_w + 14;
    let right_w = pw.saturating_sub(left_w + 14);

    // Left Split Pane: Crisp Google Search Viewport
    surf.fill_rounded(px, py, left_w, ph, 14, 0xF8FAFC, 255);
    let gx = px + 32;
    let gy = py + 20;
    let g_cols: [(&str, u32); 6] = [
        ("G", 0x4285F4), ("o", 0xEA4335), ("o", 0xFBBC05),
        ("g", 0x4285F4), ("l", 0x34A853), ("e", 0xEA4335),
    ];
    let mut lx_g = gx as i32;
    for &(ch, col) in &g_cols {
        tx.draw(AaFontKind::SansSemiBold, 30, lx_g, gy as i32, ch, col, 255);
        lx_g += tx.measure(AaFontKind::SansSemiBold, 30, ch);
    }
    surf.fill_rounded(gx + 136, gy, left_w.saturating_sub(200), 38, 19, 0xFFFFFF, 255);
    surf.draw_rounded_border(gx + 136, gy, left_w.saturating_sub(200), 38, 19, 0xCBD5E1, 255);
    tx.draw(AaFontKind::SansSemiBold, 15, (gx + 158) as i32, (gy + 10) as i32, "Ammqr OS", 0x0F172A, 255);
    surf.fill_rect(px + 18, gy + 54, left_w - 36, 1, 0xE2E8F0);

    let results = [
        (
            "https://ammqr.org",
            "Ammqr OS 1.0 — Sovereign Rust Framekernel OS",
            "68 MiB idle RAM, 0.7s cold UEFI boot, 0 unsafe in kernel/src, AQFS CoW snapshots,",
            "WineBridge v2 Bottles (PE32 WoW64 + PE32+ + MSI) & Safari/Edge Atlas v2 browser.",
        ),
        (
            "https://ammqr.org/try",
            "Try Ammqr OS Live in Browser (1280×720 Rust WASM)",
            "Drop any real Windows .exe / .msi into browser RAM to parse PE headers & .rsrc icons,",
            "or explore Split View, Vertical Tabs, Privacy Shield & AtlasJsV2 Console live.",
        ),
        (
            "https://github.com/ammqr/ammqr-os",
            "ammqr-os / leancore — 48/48 Bare-Metal QEMU Gates",
            "Dual-arch x86_64 & AArch64 verified: EEVDF, PCID, AqRing IPC, live TLS 1.3 + QUIC,",
            "EasyList/HSTS Shield, CHIPS Cookie Isolation & zero-leftover WineBridge Bottles.",
        ),
    ];
    for (i, (url, title, d1, d2)) in results.iter().enumerate() {
        let ry = gy + 72 + i * 176;
        let cw = left_w - 64;
        surf.fill_rounded(gx, ry, cw, 156, 14, 0xFFFFFF, 255);
        surf.draw_rounded_border(gx, ry, cw, 156, 14, 0xE2E8F0, 255);
        tx.draw(AaFontKind::MonoRegular, 13, (gx + 20) as i32, (ry + 16) as i32, url, 0x059669, 255);
        tx.draw(AaFontKind::SansSemiBold, 20, (gx + 20) as i32, (ry + 40) as i32, title, 0x1A0DAB, 255);
        tx.draw(AaFontKind::SansRegular, 14, (gx + 20) as i32, (ry + 78) as i32, d1, 0x334155, 255);
        tx.draw(AaFontKind::SansRegular, 14, (gx + 20) as i32, (ry + 104) as i32, d2, 0x334155, 255);
    }

    // Right Split Pane (Top): Privacy Shield + CHIPS + VaultPass Summary
    let top_rh = 304usize;
    glass_panel(right_x, py, right_w, top_rh, 14, 0x0D1A30, 0x091324, 248, C_CYAN, C_GLACIER, 165);
    tx.draw(AaFontKind::SansSemiBold, 18, (right_x + 22) as i32, (py + 18) as i32, "Atlas v2 · Privacy Shield & Security", C_INK, 255);
    glass_panel(right_x + 20, py + 54, right_w - 40, 56, 12, 0x0F2B28, 0x0A1F1D, 245, C_GREEN, 0x059669, 165);
    tx.draw(AaFontKind::SansSemiBold, 15, (right_x + 36) as i32, (py + 64) as i32, "Tracking Prevention: Balanced (EasyList + EasyPrivacy)", C_GREEN, 252);
    tx.draw(AaFontKind::MonoRegular, 12, (right_x + 36) as i32, (py + 88) as i32, "3 Trackers Blocked  ·  HTTPS-Only HSTS Active  ·  Sec-GPC: 1", C_MUTED, 238);

    let shield_rows = [
        ("Cookie Isolation", "CHIPS Partitioned + InPrivate RAM Wipe", C_CYAN),
        ("HTTP Cache & Net", "RFC 9111 ETag/304  ·  DoH + WebSocket", C_AQUA),
        ("VaultPass Autofill", "PBKDF2 Local Vault (0 Cloud Sync)", C_INK),
        ("MV3 Extensions", "Shield Pro ON  ·  Glacier Dark Reader ON", C_GREEN),
    ];
    for (i, &(k, v, col)) in shield_rows.iter().enumerate() {
        let sy = (py + 128 + i * 40) as i32;
        tx.draw(AaFontKind::SansSemiBold, 13, (right_x + 22) as i32, sy, k, C_MUTED, 240);
        tx.draw(AaFontKind::MonoRegular, 13, (right_x + 178) as i32, sy, v, col, 248);
    }

    // Right Split Pane (Bottom): 5-Tab DevTools Console REPL (`AtlasJsV2`)
    let dev_y = py + top_rh + 14;
    let dev_h = ph.saturating_sub(top_rh + 14);
    glass_panel(right_x, dev_y, right_w, dev_h, 14, 0x09111F, 0x060C17, 250, C_NEON, 0x1E3A5F, 165);
    let dtabs = ["Elements", "Console", "Network", "Application", "Security"];
    for (i, dt) in dtabs.iter().enumerate() {
        let tx0 = right_x + 18 + i * 110;
        if i == 1 {
            surf.fill_rounded(tx0, dev_y + 12, 96, 26, 8, 0x15345B, 250);
            tx.draw_centered(AaFontKind::SansSemiBold, 13, (tx0 + 48) as i32, (dev_y + 17) as i32, dt, C_NEON, 255);
        } else {
            tx.draw_centered(AaFontKind::SansRegular, 13, (tx0 + 48) as i32, (dev_y + 17) as i32, dt, C_MUTED, 235);
        }
    }
    surf.fill_rect(right_x + 16, dev_y + 46, right_w - 32, 1, 0x1E3350);

    let repl_lines = [
        ("> function mul(a, b) { return a * b; }; mul(21, 2)", C_INK),
        ("<- 42   (AtlasJsV2 · 0.04ms · Watchdog 50k steps)", C_AQUA),
        ("> document.querySelector('#status').textContent", C_INK),
        ("<- \"48/48 Dual-Arch Gates PASS · HTTP/3 QUIC Ready\"", C_GREEN),
        ("> fetch('/api/v1/atlas/fetch') -> TLS 1.3 + SSRF Guard", C_INK),
        ("<- 200 OK · 0 Trackers · Download: Notepad++-Setup.exe", C_CYAN),
    ];
    for (i, &(line, col)) in repl_lines.iter().enumerate() {
        tx.draw(AaFontKind::MonoRegular, 13, (right_x + 22) as i32, (dev_y + 62 + i * 32) as i32, line, col, 248);
    }
    glass_panel(right_x + 18, dev_y + dev_h - 46, right_w - 36, 32, 8, 0x0E1B31, 0x0A1424, 245, C_CYAN, C_GLACIER, 155);
    tx.draw(AaFontKind::MonoRegular, 13, (right_x + 30) as i32, (dev_y + dev_h - 38) as i32, "> document.title|", C_NEON, 252);

    draw_fluent_dock(surf, 1);
}

// =============================================================================
// SCENE 7: 07-settings-ecosystem (Glacier-Blue SettingsKit + 3D Seals)
// =============================================================================
fn scene_07_settings_ecosystem(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Settings", "Ammqr ID  ·  0 Bytes Telemetry  ·  8/12 Seals Unlocked");

    let ww = 1600usize.min(surf.width.saturating_sub(100));
    let wh = 860usize.min(surf.height.saturating_sub(160));
    let wx = surf.width.saturating_sub(ww) / 2;
    let wy = 64usize;
    draw_window_chrome(surf, tx, wx, wy, ww, wh, "Settings  —  Privacy, Update & Ammqr ID", "Glacier Edition");

    let sb_w = 320usize;
    glass_panel(wx + 2, wy + 50, sb_w, wh.saturating_sub(52), 16, 0x101C30, 0x0A1322, 238, C_CYAN, 0x1E3A5F, 65);

    glass_panel(wx + 18, wy + 68, sb_w - 36, 38, 12, 0x0B1526, 0x08101E, 245, 0x475569, 0x1E3A5F, 100);
    tx.draw(AaFontKind::SansRegular, 14, (wx + 34) as i32, (wy + 78) as i32, "Search Settings...", C_DIM, 235);

    glass_panel(wx + 18, wy + 120, sb_w - 36, 78, 16, 0x132642, 0x0D1B30, 244, C_CYAN, C_GLACIER, 145);
    ammqr_hal::fb_fill_radial_orb((wx + 56) as i32, (wy + 159) as i32, 24, 0x7DD3FC, 0x0A84FF, 0x38BDF8, 255);
    tx.draw_centered(AaFontKind::SansSemiBold, 20, (wx + 56) as i32, (wy + 146) as i32, "A", 0x041020, 255);
    tx.draw(AaFontKind::SansSemiBold, 17, (wx + 94) as i32, (wy + 136) as i32, "Ammar", C_INK, 255);
    tx.draw(AaFontKind::SansRegular, 13, (wx + 94) as i32, (wy + 162) as i32, "@ammar  ·  8 Seals", C_CYAN, 240);

    let cats = [
        ("Wi-Fi", false),
        ("Network", false),
        ("Bluetooth", false),
        ("General & Setup Studio", false),
        ("Appearance", false),
        ("Displays", false),
        ("Sound", false),
        ("Privacy & Security", true),
        ("Software Update", false),
        ("Ammqr ID & Seals", false),
    ];
    for (i, (c, act)) in cats.iter().enumerate() {
        let cy = wy + 216 + i * 52;
        if *act {
            glass_panel(wx + 16, cy - 5, sb_w - 32, 40, 12, 0x133460, 0x0D2445, 245, C_CYAN, C_GLACIER, 180);
        }
        tx.draw(AaFontKind::SansSemiBold, 15, (wx + 32) as i32, (cy + 6) as i32, c, if *act { C_INK } else { C_MUTED }, 248);
    }

    let sx = wx + sb_w + 36;
    let sw = ww.saturating_sub(sb_w + 72);

    // Card 1: Software Update
    glass_panel(sx, wy + 70, sw, 146, 18, 0x111E33, 0x0B1424, 244, C_CYAN, 0x1E3A5F, 135);
    surf.blend_fluent_icon(6, sx + 26, wy + 100, 84);
    tx.draw(AaFontKind::SansSemiBold, 22, (sx + 132) as i32, (wy + 96) as i32, "Ammqr OS 1.0  —  Up to Date", C_INK, 255);
    tx.draw(AaFontKind::SansRegular, 14, (sx + 132) as i32, (wy + 130) as i32, "Atomic Slot A Verified (Ed25519 + Anti-Rollback OK)", C_GREEN, 248);
    tx.draw(AaFontKind::SansRegular, 14, (sx + 132) as i32, (wy + 156) as i32, "Automatic Updates: On   ·   Channel: Stable 1.0", C_MUTED, 235);
    draw_pill_btn(tx, sx + sw - 216, wy + 118, 192, 44, "Check for Updates", true);

    // Card 2: Privacy & Security
    let py = wy + 236;
    glass_panel(sx, py, sw, 290, 18, 0x111E33, 0x0B1424, 244, 0x7DD3FC, 0x1E3A5F, 110);
    tx.draw(AaFontKind::SansSemiBold, 18, (sx + 24) as i32, (py + 20) as i32, "Privacy & Security  —  Zero-Trust Sovereignty", C_CYAN, 252);

    let rows = [
        ("VaultCrypt Disk Encryption", "PBKDF2-HMAC-SHA256 + Hardware TPM2 Seal", true),
        ("Packet Firewall & Aegis Shield", "Zero unauthorized incoming ports open", true),
        ("Immutable AQFS Snapshots", "Instant atomic rollback on every boot", true),
        ("Analytics & Telemetry Pool", "0 Bytes default — 100% opt-in only", false),
    ];
    for (i, (t, s, on)) in rows.iter().enumerate() {
        let ry = py + 60 + i * 56;
        if i > 0 {
            surf.fill_rect(sx + 20, ry - 8, sw - 40, 1, 0x1E3350);
        }
        tx.draw(AaFontKind::SansSemiBold, 15, (sx + 24) as i32, (ry + 2) as i32, t, C_INK, 250);
        tx.draw(AaFontKind::SansRegular, 13, (sx + 24) as i32, (ry + 24) as i32, s, if *on { C_MUTED } else { C_GREEN }, 240);
        draw_toggle(surf, sx + sw - 72, ry + 8, *on);
    }

    // Card 3: 3D Backlit Platinum-Sapphire Achievements & Seals
    let ay = py + 312;
    glass_panel(sx, ay, sw, 224, 18, 0x111E33, 0x0B1424, 244, C_CYAN, 0x1E3A5F, 125);
    tx.draw(AaFontKind::SansSemiBold, 18, (sx + 24) as i32, (ay + 20) as i32, "Ammqr ID  —  Achievements & Seals (8 of 12 Unlocked)", C_INK, 252);

    let seals = [
        ("First Light", 0xE0F2FE, 0x0A84FF, 0x38BDF8),
        ("Bare Metal", 0xF8FAFC, 0x0284C7, 0x00F0FF),
        ("Alchemist", 0xBAE6FD, 0x2563EB, 0x60A5FA),
        ("Bridge Builder", 0x99F6E4, 0x0D9488, 0x2DD4BF),
        ("Timekeeper", 0xE0F2FE, 0x0369A1, 0x38BDF8),
    ];
    let slot_w = (sw - 48) / seals.len();
    for (i, &(name, core, edge, glow)) in seals.iter().enumerate() {
        let cx = (sx + 24 + i * slot_w + slot_w / 2) as i32;
        let cy_m = (ay + 114) as i32;
        surf.draw_rounded_border((cx - 46) as usize, (cy_m - 46) as usize, 92, 92, 46, C_RIM_TL, 185);
        ammqr_hal::fb_fill_radial_orb(cx, cy_m, 38, core, edge, glow, 255);
        draw_checkmark_gop(cx, cy_m, 20, 0x041020);
        tx.draw_centered(AaFontKind::SansSemiBold, 14, cx, cy_m + 58, name, C_INK, 248);
    }

    draw_fluent_dock(surf, 6);
}

// =============================================================================
// SCENE 8: 08-compatibility-apps (Standalone Cinematic `Activity` Oscilloscope + `Code` + Orb/WineBridge)
// =============================================================================
fn scene_08_compatibility_apps(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine) {
    draw_aurora_wallpaper(surf);
    draw_top_menu_bar(surf, tx, "Activity & Code", "Universal Compatibility  ·  Activity Oscilloscope  ·  Native + Linux + Win32");

    // Window 1 (Left): Standalone Cinematic `Activity` (Task Manager) with Glowing Bidirectional Oscilloscope!
    let w1x = 46usize;
    let w1y = 58usize;
    let w1w = 920usize.min(surf.width / 2 - 36);
    let w1h = 872usize.min(surf.height.saturating_sub(154));
    draw_window_chrome(surf, tx, w1x, w1y, w1w, w1h, "Activity", "CPU · Memory · Disk · Network");

    // Large Glowing Bidirectional Oscilloscope Wave + 4 Frosted Metric Capsules
    let osc_w = (w1w * 56) / 100;
    draw_oscilloscope_gop(surf, w1x + 22, w1y + 66, osc_w, 212, 9);
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + 36) as i32, (w1y + 78) as i32, "OSCILLOSCOPE · EEVDF 60HZ", C_MUTED, 235);
    tx.draw(AaFontKind::MonoRegular, 13, (w1x + osc_w - 64) as i32, (w1y + 78) as i32, "3.4% LOAD", C_NEON, 250);

    let mx0 = w1x + 22 + osc_w + 16;
    let mw2 = ((w1w - 60 - osc_w) / 2).max(120);
    let cards = [
        ("68 MiB", "Idle RAM", C_NEON),
        ("0.7 s", "Cold Boot", C_AQUA),
        ("3.4%", "CPU Load", C_CYAN),
        ("16.6 ms", "60 FPS Frame", 0x818CF8),
    ];
    for (i, &(val, lbl, col)) in cards.iter().enumerate() {
        let cx = mx0 + (i % 2) * (mw2 + 12);
        let cy = w1y + 66 + (i / 2) * 112;
        glass_panel(cx, cy, mw2, 100, 18, 0x0F2038, 0x0A1527, 245, col, 0x1E3A5F, 165);
        tx.draw(AaFontKind::SansSemiBold, 28, (cx + 16) as i32, (cy + 18) as i32, val, C_INK, 255);
        tx.draw(AaFontKind::SansRegular, 13, (cx + 16) as i32, (cy + 62) as i32, lbl, col, 245);
    }

    // Cores 0..7 + Memory Matrix side-by-side
    let mid_y = w1y + 296;
    let half_w = (w1w - 60) / 2;
    glass_panel(w1x + 22, mid_y, half_w, 152, 16, 0x0C172A, 0x081120, 242, 0x38BDF8, 0x1E3A5F, 105);
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + 38) as i32, (mid_y + 14) as i32, "CORES 0..7 · 3.80 GHz PCID", C_CYAN, 240);
    let core_loads = [19usize, 27, 25, 16, 28, 32, 18, 27];
    let cw_c = (half_w - 42) / 2;
    for r in 0..4usize {
        for side in 0..2usize {
            let c = side * 4 + r;
            let cx0 = w1x + 38 + side * (cw_c + 12);
            let cy0 = mid_y + 42 + r * 25;
            let lbl = alloc::format!("C{c}");
            tx.draw(AaFontKind::MonoRegular, 12, cx0 as i32, cy0 as i32, &lbl, 0x7DD3FC, 235);
            let bx = cx0 + 24;
            let bw = cw_c.saturating_sub(62);
            surf.fill_rounded(bx, cy0 + 4, bw, 7, 3, 0x13223A, 255);
            surf.fill_rounded(bx, cy0 + 4, (bw * core_loads[c]) / 100, 7, 3, C_CYAN, 245);
            let pct = alloc::format!("{:2}%", core_loads[c]);
            tx.draw(AaFontKind::MonoRegular, 12, (bx + bw + 6) as i32, cy0 as i32, &pct, 0xBAE6FD, 235);
        }
    }

    let rmx = w1x + 38 + half_w;
    glass_panel(rmx, mid_y, half_w, 152, 16, 0x0C172A, 0x081120, 242, 0x2DD4BF, 0x1E3A5F, 105);
    tx.draw(AaFontKind::MonoRegular, 12, (rmx + 16) as i32, (mid_y + 14) as i32, "MEMORY MATRIX & I/O", C_AQUA, 245);
    let mem_rows = [
        ("Kernel Frame", "4.2 MiB", C_CYAN),
        ("App Memory", "31.4 MiB", C_GLACIER),
        ("Compressed zRAM", "14.8 MiB", C_AQUA),
        ("AQFS Cache", "17.6 MiB", C_GREEN),
    ];
    for (i, &(k, v, col)) in mem_rows.iter().enumerate() {
        let my_i = (mid_y + 42 + i * 25) as i32;
        surf.fill_rounded(rmx + 16, (my_i + 4) as usize, 7, 7, 3, col, 250);
        tx.draw(AaFontKind::SansRegular, 13, (rmx + 32) as i32, my_i, k, C_MUTED, 240);
        tx.draw(AaFontKind::MonoRegular, 13, (rmx + half_w - 86) as i32, my_i, v, C_INK, 248);
    }

    // Live Process Table inside Activity
    let pt_y = mid_y + 168;
    let pt_h = w1h.saturating_sub(pt_y - w1y + 72);
    glass_panel(w1x + 22, pt_y, w1w - 44, pt_h, 16, 0x0C172A, 0x081120, 244, 0x38BDF8, 0x1E3A5F, 110);
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + 40) as i32, (pt_y + 14) as i32, "PROCESS", C_MUTED, 235);
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + w1w - 340) as i32, (pt_y + 14) as i32, "PID", C_MUTED, 235);
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + w1w - 266) as i32, (pt_y + 14) as i32, "CPU%", C_NEON, 245);
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + w1w - 186) as i32, (pt_y + 14) as i32, "RAM", C_MUTED, 235);
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + w1w - 104) as i32, (pt_y + 14) as i32, "I/O", C_MUTED, 235);
    surf.fill_rect(w1x + 34, pt_y + 36, w1w - 68, 1, 0x1E3350);

    let act_procs = [
        ("Atlas Web Engine", "118", "1.2%", "11.8M", "0.9 MB/s", false),
        ("Code — Blink.ino", "134", "0.9%", " 8.5M", "0.1 MB/s", false),
        ("Prism Compositor", "004", "0.7%", "18.4M", "0.2 MB/s", false),
        ("Files (SFTP Mount)", "104", "0.4%", " 9.6M", "0.4 MB/s", true),
        ("Terminal (aqsh)", "142", "0.2%", " 5.2M", "0.1 MB/s", false),
    ];
    for (i, &(name, pid, cpu, ram, io, sel)) in act_procs.iter().enumerate() {
        let ry = pt_y + 46 + i * 42;
        if sel {
            glass_panel(w1x + 32, ry - 4, w1w - 64, 34, 10, 0x133460, 0x0C2240, 244, C_CYAN, C_GLACIER, 175);
        }
        tx.draw(AaFontKind::SansSemiBold, 14, (w1x + 42) as i32, (ry + 4) as i32, name, C_INK, 250);
        tx.draw(AaFontKind::MonoRegular, 13, (w1x + w1w - 340) as i32, (ry + 5) as i32, pid, C_MUTED, 235);
        tx.draw(AaFontKind::MonoRegular, 13, (w1x + w1w - 266) as i32, (ry + 5) as i32, cpu, if i == 0 { C_NEON } else { C_INK }, 248);
        tx.draw(AaFontKind::MonoRegular, 13, (w1x + w1w - 186) as i32, (ry + 5) as i32, ram, C_INK, 240);
        tx.draw(AaFontKind::MonoRegular, 13, (w1x + w1w - 104) as i32, (ry + 5) as i32, io, C_AQUA, 240);
    }

    // Bottom Activity action bar
    tx.draw(AaFontKind::MonoRegular, 12, (w1x + 26) as i32, (w1y + w1h - 42) as i32, "8 processes  ·  68.0 MiB active  ·  48/48 hardware gates PASS", C_MUTED, 235);
    glass_panel(w1x + w1w - 294, w1y + w1h - 52, 128, 36, 18, 0x4C131C, 0x2D0A10, 245, C_CRIMSON, 0x991B1B, 175);
    tx.draw_centered(AaFontKind::SansSemiBold, 13, (w1x + w1w - 230) as i32, (w1y + w1h - 41) as i32, "End Process", 0xFCA5A5, 252);
    draw_pill_btn(tx, w1x + w1w - 154, w1y + w1h - 52, 132, 36, "Inspect PID", false);

    // Window 2 (Top-Right): `Code — Blink.ino` (Arduino / C++20 / OpenJDK 21 / Python 3.12)
    let w2x = w1x + w1w + 26;
    let w2w = surf.width.saturating_sub(w2x + 46);
    let w2h = 446usize;
    draw_window_chrome(surf, tx, w2x, w1y, w2w, w2h, "Code  —  Blink.ino", "C++20 · Rust · Arduino");
    let code_lines = [
        ("01  // Ammqr OS Universal DevStack (C++20 + OpenJDK 21 + Python 3.12)", C_DIM),
        ("02  #include <Arduino.h>", C_CYAN),
        ("03  void setup() {", C_AQUA),
        ("04      pinMode(LED_BUILTIN, OUTPUT);", C_INK),
        ("05      Serial.begin(115200);   // /dev/ttyUSB0 CH340 ready", C_GREEN),
        ("06  }", C_AQUA),
        ("07  void loop() {", C_AQUA),
        ("08      digitalWrite(LED_BUILTIN, HIGH); delay(500);", C_INK),
        ("09      digitalWrite(LED_BUILTIN, LOW);  delay(500);", C_AMBER),
        ("10  }", C_AQUA),
    ];
    for (i, &(line, col)) in code_lines.iter().enumerate() {
        tx.draw(AaFontKind::MonoRegular, 14, (w2x + 24) as i32, (w1y + 66 + i * 24) as i32, line, col, 248);
    }
    glass_panel(w2x + 18, w1y + 318, w2w - 36, 110, 12, 0x08111F, 0x060C17, 248, C_GREEN, 0x1E3A5F, 110);
    tx.draw(AaFontKind::MonoRegular, 12, (w2x + 32) as i32, (w1y + 330) as i32, "[OK] clang++ -std=c++20 / CMake Ninja   -> ammqr_cpp20_demo (exit 0)", C_GREEN, 245);
    tx.draw(AaFontKind::MonoRegular, 12, (w2x + 32) as i32, (w1y + 354) as i32, "[OK] OpenJDK 21 + Python 3.12 + SQLite  -> Verified natively", C_GREEN, 245);
    tx.draw(AaFontKind::MonoRegular, 12, (w2x + 32) as i32, (w1y + 378) as i32, "[OK] arduino-cli avr-gcc /dev/ttyUSB0   -> Blink.ino.hex ready", C_AQUA, 245);

    // Window 3 (Bottom-Right): WineBridge v2 Bottles (PE32 WoW64 / PE32+ / MSI / DXVK) & Orb Alchemy
    let w3y = w1y + w2h + 24;
    let w3h = w1h.saturating_sub(w2h + 24);
    draw_window_chrome(surf, tx, w2x, w3y, w2w, w3h, "WineBridge v2 Bottles & Orb Alchemy", "Zero VM Overhead");
    let apps = [
        ("Notepad++ (PE32 WoW64)", "Bottle: productivity  ·  .rsrc Icon + NSIS", "Installed", 0),
        ("Arduino IDE (.msi OLE2)", "AQFS Snapshot #2  ·  Clean Uninstall Ready", "Verified", 3),
        ("WinRAR 7.10 (PE32+ x64)", "DXVK 2.5 Vulkan  ·  Wayland SHM + NTSync", "Running", 4),
        ("Google Chrome 158 (ELF64)", "Orb Alchemy Linux  ·  ld-linux-x86-64.so.2", "Running", 1),
    ];
    for (i, &(title, sub, st, ic)) in apps.iter().enumerate() {
        let ay = w3y + 62 + i * 82;
        glass_panel(w2x + 18, ay, w2w - 36, 70, 14, 0x122238, 0x0C1728, 244, C_CYAN, 0x1E3A5F, 115);
        draw_app_icon_gop(surf, ic, w2x + 32, ay + 11, 48);
        tx.draw(AaFontKind::SansSemiBold, 16, (w2x + 96) as i32, (ay + 14) as i32, title, C_INK, 252);
        tx.draw(AaFontKind::SansRegular, 13, (w2x + 96) as i32, (ay + 40) as i32, sub, C_MUTED, 238);
        draw_pill_btn(tx, w2x + w2w - 148, ay + 19, 112, 32, st, i < 2);
    }

    draw_fluent_dock(surf, 7);
}

/// Dispatches any of the 8 bare-metal `1920×1080` UEFI GOP showcase scenes (`scene_id` = `1..=8`).
pub fn render_showcase_scene(surf: &mut DirectGopCanvas, tx: &mut KernelTextEngine, scene_id: u8) {
    match scene_id {
        2 => scene_02_installer_disk(surf, tx),
        3 => scene_03_oobe_personalize(surf, tx),
        4 => scene_04_terminal_ssh_split(surf, tx),
        5 => scene_05_files_miller_sftp(surf, tx),
        6 => scene_06_atlas_live_web(surf, tx),
        7 => scene_07_settings_ecosystem(surf, tx),
        8 => scene_08_compatibility_apps(surf, tx),
        _ => scene_01_desktop_fluent(surf, tx),
    }
}
