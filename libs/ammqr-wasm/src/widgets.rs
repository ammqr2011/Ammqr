// SPDX-License-Identifier: GPL-3.0-only

//! Reusable macOS Sequoia + Windows 11 Fluent PrismUI Widgets shared across all 26 Ammqr OS apps.

use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_squircle_icon, draw_rounded_border, fill_aa_circle,
    fill_rect_alpha, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};

pub const INK: u32 = 0xF4F4F6;
pub const MUTED: u32 = 0x8E8E93;
pub const DIM: u32 = 0x68686F;
pub const VERDIGRIS: u32 = 0x30D158;
pub const CRIMSON: u32 = 0xFF453A;
pub const AZURE: u32 = 0x0A84FF;
pub const BLOCK_BG: u32 = 0x1C1C21;
pub const DEEP_BG: u32 = 0x111115;
pub const NEUTRAL_BTN: u32 = 0x2A2A32;

/// Returns crisp readable button label color (`#FFFFFF` on blue/crimson, dark ink on bright accents).
pub fn accent_fg(accent: u32) -> u32 {
    let r = (accent >> 16) & 0xFF;
    let g = (accent >> 8) & 0xFF;
    let b = accent & 0xFF;
    let lum = (r * 299 + g * 587 + b * 114) / 1000;
    if lum > 158 { 0x0B0B0E } else { 0xFFFFFF }
}

/// Calm macOS Sequoia window titlebar (`42px`): matte icon + clean title + `1px` subtle hairline.
/// Zero shouting `ALL-CAPS` colored status badges!
#[allow(clippy::too_many_arguments)]
pub fn draw_app_header(
    fb: &mut [u8; FB_LEN],
    text: &mut TextEngine,
    atlas: &[u8; ICON_ATLAS_LEN],
    atlas_ready: bool,
    wx: i32,
    wy: i32,
    ww: i32,
    icon_idx: usize,
    title: &str,
    _badge: &str,
    _badge_col: u32,
    _accent: u32,
) {
    blit_squircle_icon(fb, wx + 84, wy + 12, 18, 4.5, atlas, icon_idx, atlas_ready, 0xFFFFFF, 26);
    text.draw_clipped(
        fb,
        FontKind::SansSemiBold,
        13,
        wx + 110,
        wy + 14,
        wx + ww - 24,
        title,
        INK,
        246,
    );
    fill_rect_alpha(fb, wx + 1, wy + 41, ww - 2, 1, 0xFFFFFF, 18);
}

/// Crisp interactive pill button (`radius=8px`) with centered medium label.
#[allow(clippy::too_many_arguments)]
pub fn draw_pill_btn(
    fb: &mut [u8; FB_LEN],
    text: &mut TextEngine,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    bg: u32,
    fg: u32,
    border_col: Option<u32>,
) {
    fill_rounded_rect(fb, x, y, w, h, 8.0, bg, 245);
    if let Some(bc) = border_col {
        draw_rounded_border(fb, x, y, w, h, 8.0, bc, 26);
    }
    let lw = text.measure(FontKind::SansSemiBold, 12, label);
    text.draw_clipped(
        fb,
        FontKind::SansSemiBold,
        12,
        x + ((w - lw) / 2).max(8),
        y + (h - 14) / 2,
        x + w - 6,
        label,
        fg,
        252,
    );
}

/// Calm neutral translucent button (secondary action — preserves Single Primary Button rule).
#[allow(clippy::too_many_arguments)]
pub fn draw_neutral_btn(
    fb: &mut [u8; FB_LEN],
    text: &mut TextEngine,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    hovered: bool,
) {
    fill_rounded_rect(
        fb,
        x,
        y,
        w,
        h,
        8.0,
        if hovered { 0x353540 } else { NEUTRAL_BTN },
        238,
    );
    draw_rounded_border(fb, x, y, w, h, 8.0, 0xFFFFFF, if hovered { 34 } else { 20 });
    let lw = text.measure(FontKind::SansRegular, 12, label);
    text.draw_clipped(
        fb,
        FontKind::SansRegular,
        12,
        x + ((w - lw) / 2).max(8),
        y + (h - 14) / 2,
        x + w - 6,
        label,
        INK,
        245,
    );
}

/// Clean macOS Sequoia segmented tab track (neutral capsule track + subtle elevated active segment).
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_pills(
    fb: &mut [u8; FB_LEN],
    text: &mut TextEngine,
    x: i32,
    y: i32,
    tab_w: i32,
    gap: i32,
    labels: &[&str],
    active: usize,
    _accent: u32,
) {
    let total_w = (labels.len() as i32) * tab_w + ((labels.len().saturating_sub(1)) as i32) * gap + 6;
    fill_rounded_rect(fb, x - 3, y - 2, total_w, 30, 8.0, 0x1A1A20, 232);
    draw_rounded_border(fb, x - 3, y - 2, total_w, 30, 8.0, 0xFFFFFF, 16);
    for (i, lbl) in labels.iter().enumerate() {
        let tx = x + (i as i32) * (tab_w + gap);
        let is_act = i == active;
        if is_act {
            fill_rounded_rect(fb, tx, y + 1, tab_w, 24, 6.0, 0x303039, 250);
            draw_rounded_border(fb, tx, y + 1, tab_w, 24, 6.0, 0xFFFFFF, 26);
        }
        let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            11,
            tx + ((tab_w - lw) / 2).max(6),
            y + 6,
            tx + tab_w - 4,
            lbl,
            if is_act { INK } else { MUTED },
            if is_act { 252 } else { 220 },
        );
    }
}

/// Authentic macOS Sequoia toggle switch pill (`38x22`) with crisp pure-white circular thumb.
pub fn draw_toggle(fb: &mut [u8; FB_LEN], x: i32, y: i32, on: bool, accent: u32) {
    fill_rounded_rect(
        fb,
        x,
        y,
        38,
        22,
        11.0,
        if on { accent } else { 0x36363F },
        250,
    );
    draw_rounded_border(
        fb,
        x,
        y,
        38,
        22,
        11.0,
        0xFFFFFF,
        if on { 28 } else { 18 },
    );
    let kx = if on { x + 27 } else { x + 11 };
    fill_aa_circle(fb, kx as f32, (y + 11) as f32 + 0.8, 8.3, 0x050508, 64);
    fill_aa_circle(fb, kx as f32, (y + 11) as f32, 8.0, 0xFFFFFF, 255);
}
