// SPDX-License-Identifier: GPL-3.0-only

//! Media & Creative Applications:
//! - `Photos`: Clean gallery & desktop accent preview
//! - `Canvas`: Interactive freehand drawing studio
//! - `Music`: Calm ambient player with live spectrum visualizer

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_rgba_canvas, blit_squircle_icon, draw_bar_spectrum,
    draw_rounded_border, fill_aa_circle, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::widgets::{
    AZURE, BLOCK_BG, CRIMSON, DEEP_BG, DIM, INK, MUTED, VERDIGRIS, accent_fg, draw_app_header,
    draw_neutral_btn, draw_pill_btn,
};

pub const CANVAS_W: usize = 520;
pub const CANVAS_H: usize = 332;
pub const CANVAS_X_OFF: i32 = 228;
pub const CANVAS_Y_OFF: i32 = 96;

pub struct MediaCreativeState {
    pub gallery_idx: usize,
    pub canvas_px: Vec<u8>,
    pub canvas_drawing: bool,
    pub brush_color_idx: usize,
    pub brush_radius: i32,
    pub audio_playing: bool,
    pub audio_track: usize,
    pub audio_volume: u32,
    pub spectrum_bars: [f32; 24],
}

impl MediaCreativeState {
    pub fn new() -> Self {
        let mut st = Self {
            gallery_idx: 0,
            canvas_px: vec![0u8; CANVAS_W * CANVAS_H * 4],
            canvas_drawing: false,
            brush_color_idx: 0,
            brush_radius: 4,
            audio_playing: true,
            audio_track: 0,
            audio_volume: 74,
            spectrum_bars: [0.22; 24],
        };
        st.clear_canvas();
        for i in 0..120 {
            let t = (i as f32) * 0.052;
            let px = (CANVAS_W as f32 * 0.5 + 130.0 * t.sin()) as i32;
            let py = (CANVAS_H as f32 * 0.5 + 62.0 * (2.0 * t).sin()) as i32;
            st.stamp_brush(px, py, 3, if i > 80 { VERDIGRIS } else { AZURE });
        }
        st
    }

    pub fn clear_canvas(&mut self) {
        let (chunks, _) = self.canvas_px.as_chunks_mut::<4>();
        for chunk in chunks {
            chunk[0] = 17;
            chunk[1] = 17;
            chunk[2] = 21;
            chunk[3] = 255;
        }
    }

    fn brush_rgb(&self) -> u32 {
        match self.brush_color_idx {
            1 => VERDIGRIS,
            2 => CRIMSON,
            3 => 0xC89B54,
            4 => INK,
            _ => AZURE,
        }
    }

    pub fn stamp_brush(&mut self, cx: i32, cy: i32, r: i32, rgb: u32) {
        let sr = ((rgb >> 16) & 0xFF) as u8;
        let sg = ((rgb >> 8) & 0xFF) as u8;
        let sb = (rgb & 0xFF) as u8;
        for dy in -r..=r {
            let py = cy + dy;
            if py < 0 || py >= CANVAS_H as i32 {
                continue;
            }
            for dx in -r..=r {
                if dx * dx + dy * dy > r * r {
                    continue;
                }
                let px = cx + dx;
                if px < 0 || px >= CANVAS_W as i32 {
                    continue;
                }
                let off = ((py as usize) * CANVAS_W + (px as usize)) * 4;
                self.canvas_px[off] = sr;
                self.canvas_px[off + 1] = sg;
                self.canvas_px[off + 2] = sb;
                self.canvas_px[off + 3] = 255;
            }
        }
    }

    pub fn tick(&mut self, tick_ms: u64) {
        let t = (tick_ms as f32) * 0.0045;
        let vol = (self.audio_volume as f32) / 100.0;
        for (i, bar) in self.spectrum_bars.iter_mut().enumerate() {
            if self.audio_playing {
                let fi = i as f32;
                let track_freq = 1.0 + (self.audio_track as f32) * 0.35;
                let v = 0.22
                    + 0.42 * (t * track_freq + fi * 0.42).sin().abs()
                    + 0.24 * (t * 1.9 - fi * 0.28).cos().abs();
                *bar = (v * vol).clamp(0.08, 0.96);
            } else {
                *bar += (0.08 - *bar) * 0.12;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_prism_gallery(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::PrismGallery.icon_idx(), "Preview", "", MUTED, acc);

        let items = [
            ("Blue Accent", "Default desktop accent theme", AppId::Vault.icon_idx(), 0usize),
            ("Graphite", "Neutral monochrome accent theme", AppId::Settings.icon_idx(), 1),
            ("Sage", "Calm green desktop accent theme", AppId::Monitor.icon_idx(), 2),
            ("Gold", "Warm gold desktop accent theme", AppId::CodexNotes.icon_idx(), 3),
            ("Studio", "Dark glass icon set preview", AppId::CanvasStudio.icon_idx(), 0),
            ("Audio", "Clean acoustic disc preview", AppId::SonataAudio.icon_idx(), 1),
        ];
        let (title, sub, icon_slot, _) = items[self.gallery_idx.min(items.len() - 1)];

        fill_rounded_rect(fb, wx + 24, wy + 56, ww - 48, 280, 14.0, BLOCK_BG, 236);
        draw_rounded_border(fb, wx + 24, wy + 56, ww - 48, 280, 14.0, 0xFFFFFF, 18);
        blit_squircle_icon(fb, wx + 66, wy + 102, 184, 34.0, atlas, icon_slot, atlas_ready, 0xFFFFFF, 34);

        text.draw(fb, FontKind::SansRegular, 11, wx + 286, wy + 108, "Gallery", MUTED, 230);
        text.draw(fb, FontKind::SansSemiBold, 22, wx + 286, wy + 130, title, INK, 255);
        text.draw(fb, FontKind::SansRegular, 12, wx + 286, wy + 164, sub, MUTED, 230);
        draw_pill_btn(fb, text, wx + 286, wy + 224, 176, 36, "Use Accent Color", acc, p_fg, None);

        let tw = 112;
        for (i, (t, _, islot, _)) in items.iter().enumerate() {
            let tx = wx + 24 + (i as i32) * (tw + 14);
            let ty = wy + 354;
            let active = i == self.gallery_idx;
            fill_rounded_rect(fb, tx, ty, tw, wh - 372, 10.0, if active { 0xFFFFFF } else { BLOCK_BG }, if active { 24 } else { 220 });
            draw_rounded_border(fb, tx, ty, tw, wh - 372, 10.0, 0xFFFFFF, if active { 36 } else { 18 });
            blit_squircle_icon(fb, tx + 24, ty + 14, 64, 14.0, atlas, *islot, atlas_ready, 0xFFFFFF, 34);
            let short = t.split_whitespace().next().unwrap_or(t);
            let sw = text.measure(FontKind::SansRegular, 11, short);
            text.draw(fb, FontKind::SansRegular, 11, tx + (tw - sw) / 2, ty + 88, short, INK, 245);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_canvas_studio(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::CanvasStudio.icon_idx(), "Canvas", "", MUTED, acc);

        fill_rounded_rect(fb, wx + 20, wy + 54, 192, wh - 74, 12.0, BLOCK_BG, 234);
        draw_rounded_border(fb, wx + 20, wy + 54, 192, wh - 74, 12.0, 0xFFFFFF, 18);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 34, wy + 68, "Colors", MUTED, 235);

        let pigments = [
            ("Blue", AZURE),
            ("Green", VERDIGRIS),
            ("Red", CRIMSON),
            ("Gold", 0xC89B54u32),
            ("White", INK),
        ];
        for (pi, (name, col)) in pigments.iter().enumerate() {
            let py = wy + 94 + (pi as i32) * 38;
            let active = pi == self.brush_color_idx;
            fill_rounded_rect(fb, wx + 30, py, 172, 32, 8.0, if active { 0xFFFFFF } else { DEEP_BG }, if active { 22 } else { 220 });
            fill_aa_circle(fb, (wx + 48) as f32, (py + 16) as f32, 7.5, *col, 255);
            text.draw(fb, FontKind::SansRegular, 12, wx + 66, py + 9, name, INK, 245);
        }

        text.draw(fb, FontKind::SansSemiBold, 11, wx + 34, wy + 298, "Brush Size", MUTED, 230);
        for (bi, (lbl, rad)) in [("Fine", 2), ("Med", 4), ("Bold", 8)].iter().enumerate() {
            let active = self.brush_radius == *rad;
            draw_pill_btn(fb, text, wx + 30 + (bi as i32) * 58, wy + 320, 52, 30, lbl, if active { acc } else { DEEP_BG }, if active { p_fg } else { INK }, None);
        }
        draw_neutral_btn(fb, text, wx + 30, wy + 372, 172, 34, "Clear Canvas", false);
        text.draw(fb, FontKind::SansRegular, 11, wx + 34, wy + 422, "Click and drag to sketch", DIM, 220);

        text.draw(fb, FontKind::SansRegular, 11, wx + CANVAS_X_OFF, wy + 68, "Untitled Sketch", MUTED, 225);
        blit_rgba_canvas(fb, wx + CANVAS_X_OFF, wy + CANVAS_Y_OFF, CANVAS_W, CANVAS_H, &self.canvas_px);
        draw_rounded_border(fb, wx + CANVAS_X_OFF, wy + CANVAS_Y_OFF, CANVAS_W as i32, CANVAS_H as i32, 6.0, 0xFFFFFF, 22);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_sonata_audio(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::SonataAudio.icon_idx(), "Music", "", MUTED, acc);

        fill_rounded_rect(fb, wx + 24, wy + 56, ww - 48, 176, 13.0, BLOCK_BG, 236);
        draw_rounded_border(fb, wx + 24, wy + 56, ww - 48, 176, 13.0, 0xFFFFFF, 18);
        let status = if self.audio_playing { "Now Playing" } else { "Paused" };
        text.draw(fb, FontKind::SansRegular, 11, wx + 40, wy + 68, status, MUTED, 235);
        draw_bar_spectrum(fb, wx + 40, wy + 94, ww - 80, 122, &self.spectrum_bars, acc_hi, acc);

        draw_pill_btn(fb, text, wx + 24, wy + 246, 136, 36, if self.audio_playing { "Pause" } else { "Play" }, acc, p_fg, None);
        draw_neutral_btn(fb, text, wx + 172, wy + 246, 68, 36, "Vol -", false);
        draw_neutral_btn(fb, text, wx + 248, wy + 246, 68, 36, "Vol +", false);
        text.draw(fb, FontKind::SansRegular, 11, wx + 336, wy + 248, &format!("Volume {}%", self.audio_volume), MUTED, 235);
        fill_rounded_rect(fb, wx + 336, wy + 270, ww - 360, 8, 4.0, DEEP_BG, 245);
        fill_rounded_rect(fb, wx + 336, wy + 270, ((ww - 360) * (self.audio_volume as i32)) / 100, 8, 4.0, acc, 245);

        let tracks = [
            ("Midnight Piano", "Ambient acoustic loop", "04:18"),
            ("Rain on Glass", "Soft rain for reading and writing", "05:02"),
            ("Warm Tape Loop", "Minimal analog focus ambience", "06:40"),
        ];
        for (ti, (name, sub, dur)) in tracks.iter().enumerate() {
            let ty = wy + 302 + (ti as i32) * 58;
            let active = ti == self.audio_track;
            fill_rounded_rect(fb, wx + 24, ty, ww - 48, 50, 10.0, if active { 0xFFFFFF } else { BLOCK_BG }, if active { 22 } else { 230 });
            draw_rounded_border(fb, wx + 24, ty, ww - 48, 50, 10.0, 0xFFFFFF, if active { 30 } else { 16 });
            text.draw(fb, FontKind::SansSemiBold, 13, wx + 40, ty + 8, name, INK, 250);
            text.draw(fb, FontKind::SansRegular, 11, wx + 40, ty + 28, sub, MUTED, 222);
            text.draw(fb, FontKind::SansRegular, 11, wx + ww - 76, ty + 18, dur, MUTED, 230);
        }
        let _ = wh;
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32) -> (Option<String>, Option<usize>) {
        match app {
            AppId::PrismGallery => {
                if (222..=264).contains(&ry) && (286..=462).contains(&rx) {
                    let accents = [0usize, 1, 2, 3, 0, 1];
                    let a = accents[self.gallery_idx.min(5)];
                    return (Some("Accent color updated".into()), Some(a));
                }
                if ry >= 354 {
                    let idx = ((rx - 24) / 126).clamp(0, 5) as usize;
                    self.gallery_idx = idx;
                }
            }
            AppId::CanvasStudio => {
                if (30..=202).contains(&rx) {
                    if (94..=284).contains(&ry) {
                        let pi = ((ry - 94) / 38) as usize;
                        if pi < 5 {
                            self.brush_color_idx = pi;
                        }
                    } else if (320..=352).contains(&ry) {
                        let bi = ((rx - 30) / 58) as usize;
                        self.brush_radius = match bi {
                            0 => 2,
                            1 => 4,
                            _ => 8,
                        };
                    } else if (372..=408).contains(&ry) {
                        self.clear_canvas();
                        return (Some("Canvas cleared".into()), None);
                    }
                } else if rx >= CANVAS_X_OFF
                    && rx < CANVAS_X_OFF + CANVAS_W as i32
                    && ry >= CANVAS_Y_OFF
                    && ry < CANVAS_Y_OFF + CANVAS_H as i32
                {
                    self.canvas_drawing = true;
                    let col = self.brush_rgb();
                    self.stamp_brush(rx - CANVAS_X_OFF, ry - CANVAS_Y_OFF, self.brush_radius, col);
                }
            }
            AppId::SonataAudio => {
                if (244..=286).contains(&ry) {
                    if (24..=160).contains(&rx) {
                        self.audio_playing = !self.audio_playing;
                        return (None, None);
                    } else if (172..=240).contains(&rx) {
                        self.audio_volume = self.audio_volume.saturating_sub(10);
                    } else if (248..=316).contains(&rx) {
                        self.audio_volume = (self.audio_volume + 10).min(100);
                    }
                } else if (302..=476).contains(&ry) {
                    let ti = ((ry - 302) / 58) as usize;
                    if ti < 3 {
                        self.audio_track = ti;
                        self.audio_playing = true;
                    }
                }
            }
            _ => {}
        }
        (None, None)
    }

    pub fn on_mouse_move(&mut self, rx: i32, ry: i32) {
        if self.canvas_drawing
            && rx >= CANVAS_X_OFF
            && rx < CANVAS_X_OFF + CANVAS_W as i32
            && ry >= CANVAS_Y_OFF
            && ry < CANVAS_Y_OFF + CANVAS_H as i32
        {
            let col = self.brush_rgb();
            self.stamp_brush(rx - CANVAS_X_OFF, ry - CANVAS_Y_OFF, self.brush_radius, col);
        }
    }

    pub fn on_mouse_up(&mut self) {
        self.canvas_drawing = false;
    }
}
