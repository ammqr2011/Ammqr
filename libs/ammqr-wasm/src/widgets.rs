// SPDX-License-Identifier: GPL-3.0-only

//! Reusable macOS Sequoia + Windows 11 Fluent PrismUI Widgets shared across all 26 Ammqr OS apps.

use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_squircle_icon, draw_rounded_border, fill_aa_circle,
    fill_rect_alpha, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;

pub const INK: u32 = 0xF4F4F6;
pub const MUTED: u32 = 0x8E8E93;
pub const VERDIGRIS: u32 = 0x30D158;
pub const CRIMSON: u32 = 0xFF453A;
pub const AZURE: u32 = 0x0A84FF;
pub const NEUTRAL_BTN: u32 = 0x2A2A32;

/// Returns crisp WCAG-AA (>= 4.5:1) readable label color on any accent fill using
/// true sRGB relative luminance (`L > 0.179` -> obsidian ink `#071320`, else `#FFFFFF`).
pub fn accent_fg(accent: u32) -> u32 {
    fn lin(c: u32) -> f32 {
        let s = (c as f32) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    let r = lin((accent >> 16) & 0xFF);
    let g = lin((accent >> 8) & 0xFF);
    let b = lin(accent & 0xFF);
    let rel_lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if rel_lum > 0.179 { 0x071320 } else { 0xFFFFFF }
}

/// Calm macOS Sequoia window titlebar (`42px`): matte icon + clean title + `1px` subtle hairline.
#[allow(clippy::too_many_arguments, dead_code)]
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

/// Native Tri-Mode window header (`42px`): matte app icon + crisp title + semantic `1px` divider.
#[allow(clippy::too_many_arguments)]
pub fn draw_app_header_themed(
    fb: &mut [u8; FB_LEN],
    text: &mut TextEngine,
    atlas: &[u8; ICON_ATLAS_LEN],
    atlas_ready: bool,
    pal: &ThemePalette,
    wx: i32,
    wy: i32,
    ww: i32,
    icon_idx: usize,
    title: &str,
) {
    blit_squircle_icon(fb, wx + 84, wy + 12, 18, 4.5, atlas, icon_idx, atlas_ready, pal.card_border, 40);
    text.draw_clipped(
        fb,
        FontKind::SansSemiBold,
        13,
        wx + 110,
        wy + 14,
        wx + ww - 24,
        title,
        pal.ink_primary,
        252,
    );
    fill_rect_alpha(fb, wx + 1, wy + 41, ww - 2, 1, pal.divider, pal.divider_alpha);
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

/// Theme-aware calm secondary button — renders crisply across Day, Night, and Midnight palettes.
#[allow(clippy::too_many_arguments)]
pub fn draw_neutral_btn_themed(
    fb: &mut [u8; FB_LEN],
    text: &mut TextEngine,
    pal: &ThemePalette,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    label: &str,
    hovered: bool,
) {
    let fill = if hovered { pal.card_hover } else { pal.pill_bg };
    let border = if hovered { pal.border } else { pal.card_border };
    let border_a = if hovered {
        pal.border_alpha.max(46)
    } else {
        pal.card_border_alpha.max(26)
    };
    fill_rounded_rect(fb, x, y, w, h, 8.0, fill, if pal.is_light { 246 } else { 236 });
    draw_rounded_border(fb, x, y, w, h, 8.0, border, border_a);
    let lw = text.measure(FontKind::SansMedium, 12, label);
    text.draw_clipped(
        fb,
        FontKind::SansMedium,
        12,
        x + ((w - lw) / 2).max(6),
        y + (h - 14) / 2,
        x + w - 6,
        label,
        pal.ink_primary,
        248,
    );
}

/// Clean macOS Sequoia segmented tab track (neutral capsule track + subtle elevated active segment).
#[allow(clippy::too_many_arguments, dead_code)]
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

/// Native Tri-Mode segmented tab control with hover feedback and elevated active capsule.
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_pills_themed(
    fb: &mut [u8; FB_LEN],
    text: &mut TextEngine,
    pal: &ThemePalette,
    x: i32,
    y: i32,
    tab_w: i32,
    gap: i32,
    labels: &[&str],
    active: Option<usize>,
    mx: i32,
    my: i32,
) {
    let total_w = (labels.len() as i32) * tab_w + ((labels.len().saturating_sub(1)) as i32) * gap + 6;
    fill_rounded_rect(fb, x - 3, y - 2, total_w, 30, 9.0, pal.pill_bg, 244);
    draw_rounded_border(fb, x - 3, y - 2, total_w, 30, 9.0, pal.card_border, pal.card_border_alpha);
    for (i, lbl) in labels.iter().enumerate() {
        let tx = x + (i as i32) * (tab_w + gap);
        let is_act = active == Some(i);
        let hov = (tx..=tx + tab_w).contains(&mx) && (y..=y + 26).contains(&my);
        if is_act {
            fill_rounded_rect(fb, tx, y + 1, tab_w, 24, 6.5, pal.card_bg, 252);
            draw_rounded_border(fb, tx, y + 1, tab_w, 24, 6.5, pal.card_border, pal.card_border_alpha);
        } else if hov {
            fill_rounded_rect(fb, tx, y + 1, tab_w, 24, 6.5, pal.card_hover, 190);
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
            if is_act { pal.ink_primary } else { pal.ink_secondary },
            if is_act { 255 } else { 232 },
        );
    }
}

/// Authentic macOS Sequoia toggle switch pill (`38x22`) with crisp pure-white circular thumb.
#[allow(dead_code)]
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

/// Native Tri-Mode toggle switch pill (`38x22`) with calibrated Day/Night/Midnight off-track contrast.
pub fn draw_toggle_themed(fb: &mut [u8; FB_LEN], pal: &ThemePalette, x: i32, y: i32, on: bool, on_color: u32) {
    fill_rounded_rect(
        fb,
        x,
        y,
        38,
        22,
        11.0,
        if on { on_color } else { pal.control_track },
        250,
    );
    draw_rounded_border(
        fb,
        x,
        y,
        38,
        22,
        11.0,
        if on { on_color } else { pal.card_border },
        if on { 160 } else { pal.card_border_alpha },
    );
    let kx = if on { x + 27 } else { x + 11 };
    fill_aa_circle(fb, kx as f32, (y + 11) as f32 + 0.9, 8.4, 0x050508, if pal.is_light { 42 } else { 70 });
    fill_aa_circle(fb, kx as f32, (y + 11) as f32, 8.0, 0xFFFFFF, 255);
}
