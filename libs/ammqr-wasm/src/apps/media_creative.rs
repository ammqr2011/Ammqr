// SPDX-License-Identifier: GPL-3.0-only

//! Media & Creative Applications (Native Tri-Mode `Day` / `Night` / `Midnight` `&ThemePalette`):
//! - `Photos`: Responsive gallery & real system accent picker
//! - `Canvas`: Smooth line-interpolated drawing studio with Eraser, Undo, Light/Dark paper & clipped blit
//! - `Music`: Shared 4-track ambient player with live spectrum, tactile volume slider & track sync

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_rgba_canvas_clipped, blit_squircle_icon, draw_bar_spectrum_themed,
    draw_rounded_border, draw_tactile_slider, fill_aa_circle, fill_rounded_rect,
    slider_pct_for_track,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{
    AZURE, CRIMSON, VERDIGRIS, accent_fg, draw_app_header_themed, draw_neutral_btn_themed,
    draw_pill_btn,
};

pub const CANVAS_W: usize = 520;
pub const CANVAS_H: usize = 332;
pub const CANVAS_X_OFF: i32 = 228;
pub const CANVAS_Y_OFF: i32 = 96;

/// Single source of truth for Music (`SonataAudio`) & Control Center Now Playing tracks!
pub const SONATA_TRACKS: [(&str, &str, &str); 4] = [
    ("Obsidian Nocturne", "Ammqr Sound · Ambient", "04:18"),
    ("Glacier Drift", "Rain on Glass · Focus", "05:02"),
    ("Nordic Horizon", "Warm Analog Ambience", "06:40"),
    ("Midnight Pulse", "Deep Synth · Study", "04:55"),
];

pub struct MediaCreativeState {
    pub gallery_idx: usize,
    pub canvas_px: Vec<u8>,
    pub canvas_undo: Vec<Vec<u8>>,
    pub canvas_drawing: bool,
    pub last_canvas_pos: Option<(i32, i32)>,
    pub canvas_light_paper: bool,
    pub brush_color_idx: usize, // 0=Blue, 1=Green, 2=Red, 3=Gold, 4=Ink/White, 5=Eraser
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
            canvas_undo: Vec::new(),
            canvas_drawing: false,
            last_canvas_pos: None,
            canvas_light_paper: true,
            brush_color_idx: 0,
            brush_radius: 4,
            audio_playing: true,
            audio_track: 0,
            audio_volume: 74,
            spectrum_bars: [0.22; 24],
        };
        st.clear_canvas();
        // Smooth connected infinity ribbon starter sketch
        let mut prev: Option<(i32, i32)> = None;
        for i in 0..=140 {
            let t = (i as f32) * (std::f32::consts::TAU / 140.0);
            let px = (CANVAS_W as f32 * 0.5 + 132.0 * t.sin()) as i32;
            let py = (CANVAS_H as f32 * 0.5 + 62.0 * (2.0 * t).sin()) as i32;
            let col = if i > 92 { VERDIGRIS } else { AZURE };
            if let Some((lx, ly)) = prev {
                st.stamp_line(lx, ly, px, py, 3, col);
            } else {
                st.stamp_brush(px, py, 3, col);
            }
            prev = Some((px, py));
        }
        st
    }

    pub fn clear_canvas(&mut self) {
        let (r, g, b) = if self.canvas_light_paper { (252, 253, 255) } else { (17, 20, 28) };
        let (chunks, _) = self.canvas_px.as_chunks_mut::<4>();
        for chunk in chunks {
            chunk[0] = r;
            chunk[1] = g;
            chunk[2] = b;
            chunk[3] = 255;
        }
    }

    pub fn push_canvas_undo(&mut self) {
        self.canvas_undo.push(self.canvas_px.clone());
        if self.canvas_undo.len() > 12 {
            self.canvas_undo.remove(0);
        }
    }

    pub fn undo_canvas(&mut self) -> bool {
        if let Some(prev) = self.canvas_undo.pop() {
            self.canvas_px = prev;
            return true;
        }
        false
    }

    fn brush_rgb(&self) -> u32 {
        match self.brush_color_idx {
            1 => VERDIGRIS,
            2 => CRIMSON,
            3 => 0xD97706,
            4 => if self.canvas_light_paper { 0x0F172A } else { 0xF4F4F6 },
            5 => if self.canvas_light_paper { 0xFCFDFF } else { 0x11141C },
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

    /// Interpolates continuous strokes between `(x0, y0)` and `(x1, y1)` so fast drawing never breaks into dots!
    fn stamp_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, r: i32, rgb: u32) {
        let dx = (x1 - x0) as f32;
        let dy = (y1 - y0) as f32;
        let steps = dx.hypot(dy).ceil().max(1.0) as i32;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let px = (x0 as f32 + dx * t).round() as i32;
            let py = (y0 as f32 + dy * t).round() as i32;
            self.stamp_brush(px, py, r, rgb);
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
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::PrismGallery.icon_idx(), "Photos");

        let items = [
            ("Slate Blue", "Crisp flagship sapphire accent", AppId::Vault.icon_idx(), 0usize),
            ("Graphite", "Calm monochrome slate accent", AppId::Settings.icon_idx(), 7),
            ("Mint", "Fresh botanical emerald accent", AppId::Monitor.icon_idx(), 4),
            ("Canvas Coral", "Warm studio amber accent", AppId::CodexNotes.icon_idx(), 5),
            ("Glacier Sky", "Luminous cyan glass accent", AppId::CanvasStudio.icon_idx(), 1),
            ("Lavender", "Soft OLED violet accent", AppId::SonataAudio.icon_idx(), 3),
        ];
        let (title, sub, icon_slot, _) = items[self.gallery_idx.min(items.len() - 1)];

        let hero_h = (wh - 204).clamp(180, 276);
        fill_rounded_rect(fb, wx + 24, wy + 56, ww - 48, hero_h, 14.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 24, wy + 56, ww - 48, hero_h, 14.0, pal.card_border, pal.card_border_alpha);
        let icon_sz = (hero_h - 84).clamp(112, 180);
        let icon_y = wy + 56 + (hero_h - icon_sz) / 2;
        blit_squircle_icon(fb, wx + 56, icon_y, icon_sz, 28.0, atlas, icon_slot, atlas_ready, pal.card_border, 46);

        let info_x = wx + 56 + icon_sz + 32;
        let info_clip = wx + ww - 36;
        text.draw_clipped(fb, FontKind::SansRegular, 11, info_x, wy + 96, info_clip, "Gallery · Accent Preview", pal.ink_secondary, 236);
        text.draw_clipped(fb, FontKind::SansSemiBold, 22, info_x, wy + 118, info_clip, title, pal.ink_primary, 255);
        text.draw_clipped(fb, FontKind::SansRegular, 12, info_x, wy + 152, info_clip, sub, pal.ink_secondary, 236);
        draw_pill_btn(fb, text, info_x, wy + 196, 176, 36, "Use Accent Color", pal.accent, p_fg, None);

        let ty = wy + 56 + hero_h + 16;
        let th = (wy + wh - 18 - ty).clamp(88, 126);
        let gap = 12;
        let tw = ((ww - 48 - 5 * gap) / 6).max(64);
        for (i, (t, _, islot, _)) in items.iter().enumerate() {
            let tx = wx + 24 + (i as i32) * (tw + gap);
            let active = i == self.gallery_idx;
            let hov = (tx..=tx + tw).contains(&mx) && (ty..=ty + th).contains(&my);
            fill_rounded_rect(
                fb,
                tx,
                ty,
                tw,
                th,
                10.0,
                if active { pal.pill_active_bg } else if hov { pal.card_hover } else { pal.card_bg },
                244,
            );
            draw_rounded_border(
                fb,
                tx,
                ty,
                tw,
                th,
                10.0,
                if active { pal.accent } else { pal.card_border },
                if active { 165 } else { pal.card_border_alpha },
            );
            let thumb_sz = (tw - 28).clamp(40, 60);
            blit_squircle_icon(fb, tx + (tw - thumb_sz) / 2, ty + 12, thumb_sz, 12.0, atlas, *islot, atlas_ready, pal.card_border, 42);
            let short = t.split_whitespace().next().unwrap_or(t);
            let sw = text.measure(FontKind::SansMedium, 11, short);
            text.draw_clipped(fb, FontKind::SansMedium, 11, tx + ((tw - sw) / 2).max(4), ty + th - 24, tx + tw - 4, short, pal.ink_primary, 248);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_canvas_studio(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::CanvasStudio.icon_idx(), "Canvas");

        fill_rounded_rect(fb, wx + 18, wy + 54, 194, wh - 70, 12.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 18, wy + 54, 194, wh - 70, 12.0, pal.card_border, pal.card_border_alpha);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 32, wy + 66, "Tools & Pigments", pal.ink_secondary, 238);

        let ink_swatch = if self.canvas_light_paper { 0x0F172A } else { 0xF4F4F6 };
        let eraser_swatch = if self.canvas_light_paper { 0xE2E8F0 } else { 0x334155 };
        let pigments = [
            ("Blue", AZURE),
            ("Green", VERDIGRIS),
            ("Red", CRIMSON),
            ("Amber", 0xD97706u32),
            (if self.canvas_light_paper { "Ink" } else { "White" }, ink_swatch),
            ("Eraser", eraser_swatch),
        ];
        for (pi, (name, col)) in pigments.iter().enumerate() {
            let py = wy + 88 + (pi as i32) * 32;
            let active = pi == self.brush_color_idx;
            let hov = (wx + 28..=wx + 202).contains(&mx) && (py..=py + 28).contains(&my);
            fill_rounded_rect(
                fb,
                wx + 28,
                py,
                174,
                28,
                7.0,
                if active { pal.pill_active_bg } else if hov { pal.card_hover } else { pal.card_elevated },
                244,
            );
            if active {
                draw_rounded_border(fb, wx + 28, py, 174, 28, 7.0, pal.accent, 145);
            }
            fill_aa_circle(fb, (wx + 44) as f32, (py + 14) as f32, 6.5, *col, 255);
            draw_rounded_border(fb, wx + 37, py + 7, 14, 14, 7.0, pal.card_border, 120);
            text.draw(fb, FontKind::SansRegular, 12, wx + 60, py + 7, name, pal.ink_primary, 248);
        }

        text.draw(fb, FontKind::SansSemiBold, 11, wx + 32, wy + 288, "Brush Size", pal.ink_secondary, 236);
        for (bi, (lbl, rad)) in [("Fine", 2), ("Med", 4), ("Bold", 8)].iter().enumerate() {
            let bx = wx + 28 + (bi as i32) * 59;
            let active = self.brush_radius == *rad;
            let hov = (bx..=bx + 54).contains(&mx) && (wy + 308..=wy + 336).contains(&my);
            if active {
                draw_pill_btn(fb, text, bx, wy + 308, 54, 28, lbl, pal.accent, p_fg, None);
            } else {
                draw_neutral_btn_themed(fb, text, pal, bx, wy + 308, 54, 28, lbl, hov);
            }
        }

        // Row: `Undo` + `Paper` toggle, then `Clear Canvas`
        let u_hov = (wx + 28..=wx + 112).contains(&mx) && (wy + 346..=wy + 376).contains(&my);
        let p_hov = (wx + 118..=wx + 202).contains(&mx) && (wy + 346..=wy + 376).contains(&my);
        let c_hov = (wx + 28..=wx + 202).contains(&mx) && (wy + 384..=wy + 414).contains(&my);
        draw_neutral_btn_themed(fb, text, pal, wx + 28, wy + 346, 84, 30, "Undo", u_hov);
        draw_neutral_btn_themed(fb, text, pal, wx + 118, wy + 346, 84, 30, if self.canvas_light_paper { "Dark" } else { "Light" }, p_hov);
        draw_neutral_btn_themed(fb, text, pal, wx + 28, wy + 384, 174, 30, "Clear Canvas", c_hov);
        if wh >= 452 {
            text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 32, wy + 422, wx + 206, "Drag to draw · Ctrl+Z undo", pal.ink_tertiary, 224);
        }

        text.draw_clipped(fb, FontKind::SansMedium, 11, wx + CANVAS_X_OFF, wy + 68, wx + ww - 20, "Untitled Sketch", pal.ink_secondary, 236);
        let max_x = wx + ww - 16;
        let max_y = wy + wh - 16;
        let vis_w = (CANVAS_W as i32).min(max_x - (wx + CANVAS_X_OFF)).max(0);
        let vis_h = (CANVAS_H as i32).min(max_y - (wy + CANVAS_Y_OFF)).max(0);
        blit_rgba_canvas_clipped(fb, wx + CANVAS_X_OFF, wy + CANVAS_Y_OFF, CANVAS_W, CANVAS_H, &self.canvas_px, max_x, max_y);
        if vis_w > 4 && vis_h > 4 {
            draw_rounded_border(fb, wx + CANVAS_X_OFF, wy + CANVAS_Y_OFF, vis_w, vis_h, 6.0, pal.card_border, pal.card_border_alpha);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_sonata_audio(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::SonataAudio.icon_idx(), "Music");

        let (cur_name, cur_sub, _) = SONATA_TRACKS[self.audio_track % SONATA_TRACKS.len()];
        fill_rounded_rect(fb, wx + 24, wy + 56, ww - 48, 168, 13.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 24, wy + 56, ww - 48, 168, 13.0, pal.card_border, pal.card_border_alpha);
        let status = if self.audio_playing { format!("Now Playing · {cur_name}") } else { format!("Paused · {cur_name}") };
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 40, wy + 68, wx + ww - 40, &status, pal.ink_primary, 248);
        text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 40, wy + 84, wx + ww - 40, cur_sub, pal.ink_secondary, 224);
        draw_bar_spectrum_themed(fb, wx + 40, wy + 104, ww - 80, 108, &self.spectrum_bars, pal);

        // Transport Controls (`Prev`, `Play/Pause`, `Next`) + Tactile Clickable Volume Slider!
        let pr_hov = (wx + 24..=wx + 66).contains(&mx) && (wy + 236..=wy + 272).contains(&my);
        let nx_hov = (wx + 190..=wx + 232).contains(&mx) && (wy + 236..=wy + 272).contains(&my);
        draw_neutral_btn_themed(fb, text, pal, wx + 24, wy + 236, 42, 36, "|<", pr_hov);
        draw_pill_btn(fb, text, wx + 74, wy + 236, 108, 36, if self.audio_playing { "Pause" } else { "Play" }, pal.accent, p_fg, None);
        draw_neutral_btn_themed(fb, text, pal, wx + 190, wy + 236, 42, 36, ">|", nx_hov);

        let vol_x = wx + 252;
        let vol_w = (ww - 280).max(120);
        text.draw_clipped(fb, FontKind::SansSemiBold, 11, vol_x, wy + 236, wx + ww - 24, &format!("Volume {}%", self.audio_volume), pal.ink_secondary, 240);
        let track_y = wy + 260;
        draw_tactile_slider(
            fb,
            vol_x,
            track_y,
            vol_w,
            (self.audio_volume as f32 / 100.0).clamp(0.0, 1.0),
            wy,
            wy + wh,
            pal.control_track,
            pal.card_border,
            pal.accent,
            pal.is_light,
        );

        let mut ty = wy + 290;
        for (ti, (name, sub, dur)) in SONATA_TRACKS.iter().enumerate() {
            if ty + 46 > wy + wh - 12 {
                break;
            }
            let active = ti == self.audio_track % SONATA_TRACKS.len();
            let hov = (wx + 24..=wx + ww - 24).contains(&mx) && (ty..=ty + 46).contains(&my);
            fill_rounded_rect(
                fb,
                wx + 24,
                ty,
                ww - 48,
                46,
                10.0,
                if active { pal.pill_active_bg } else if hov { pal.card_hover } else { pal.card_bg },
                244,
            );
            draw_rounded_border(
                fb,
                wx + 24,
                ty,
                ww - 48,
                46,
                10.0,
                if active { pal.accent } else { pal.card_border },
                if active { 155 } else { pal.card_border_alpha },
            );
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 40, ty + 7, wx + ww - 84, name, pal.ink_primary, 252);
            text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 40, ty + 25, wx + ww - 84, sub, pal.ink_secondary, 228);
            text.draw(fb, FontKind::MonoRegular, 11, wx + ww - 76, ty + 16, dur, if active { pal.accent } else { pal.ink_secondary }, 240);
            ty += 52;
        }
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, wh: i32) -> (Option<String>, Option<usize>, Option<u8>) {
        match app {
            AppId::PrismGallery => {
                let hero_h = (wh - 204).clamp(180, 276);
                let icon_sz = (hero_h - 84).clamp(112, 180);
                let info_x = 56 + icon_sz + 32;
                if (194..=234).contains(&ry) && (info_x..=info_x + 176).contains(&rx) {
                    let accents = [0usize, 7, 4, 5, 1, 3];
                    let a = accents[self.gallery_idx.min(5)];
                    return (Some("System accent color updated".into()), Some(a), None);
                }
                let ty = 56 + hero_h + 16;
                let th = (wh - 18 - ty).clamp(88, 126);
                let gap = 12;
                let tw = ((ww - 48 - 5 * gap) / 6).max(64);
                if (ty..=ty + th).contains(&ry) && rx >= 24 {
                    let stride = tw + gap;
                    let idx = ((rx - 24) / stride) as usize;
                    let local_x = (rx - 24) % stride;
                    if idx < 6 && local_x <= tw {
                        self.gallery_idx = idx;
                    }
                }
            }
            AppId::CanvasStudio => {
                if (28..=202).contains(&rx) {
                    if (88..280).contains(&ry) {
                        let pi = ((ry - 88) / 32) as usize;
                        if pi < 6 {
                            self.brush_color_idx = pi;
                        }
                    } else if (308..=338).contains(&ry) {
                        let bi = ((rx - 28) / 59) as usize;
                        self.brush_radius = match bi {
                            0 => 2,
                            1 => 4,
                            _ => 8,
                        };
                    } else if (346..=376).contains(&ry) {
                        if rx <= 112 {
                            if self.undo_canvas() {
                                return (Some("Undid last stroke".into()), None, None);
                            }
                        } else if rx >= 118 {
                            self.push_canvas_undo();
                            self.canvas_light_paper = !self.canvas_light_paper;
                            self.clear_canvas();
                            return (Some(if self.canvas_light_paper { "Light paper enabled".into() } else { "Dark paper enabled".into() }), None, None);
                        }
                    } else if (384..=414).contains(&ry) {
                        self.push_canvas_undo();
                        self.clear_canvas();
                        return (Some("Canvas cleared".into()), None, None);
                    }
                } else if rx >= CANVAS_X_OFF
                    && rx < (CANVAS_X_OFF + CANVAS_W as i32).min(ww - 16)
                    && ry >= CANVAS_Y_OFF
                    && ry < (CANVAS_Y_OFF + CANVAS_H as i32).min(wh - 16)
                {
                    self.push_canvas_undo();
                    self.canvas_drawing = true;
                    let cx = rx - CANVAS_X_OFF;
                    let cy = ry - CANVAS_Y_OFF;
                    self.last_canvas_pos = Some((cx, cy));
                    let col = self.brush_rgb();
                    self.stamp_brush(cx, cy, self.brush_radius, col);
                }
            }
            AppId::SonataAudio => {
                if (234..=276).contains(&ry) {
                    if (24..=66).contains(&rx) {
                        self.audio_track = if self.audio_track == 0 { SONATA_TRACKS.len() - 1 } else { self.audio_track - 1 };
                        self.audio_playing = true;
                    } else if (74..=182).contains(&rx) {
                        self.audio_playing = !self.audio_playing;
                    } else if (190..=232).contains(&rx) {
                        self.audio_track = (self.audio_track + 1) % SONATA_TRACKS.len();
                        self.audio_playing = true;
                    } else if rx >= 244 && rx <= ww - 20 {
                        let vol_w = (ww - 280).max(120);
                        let p = slider_pct_for_track(rx, 252, vol_w);
                        let v = (p * 100.0).round().clamp(0.0, 100.0) as u8;
                        self.audio_volume = v as u32;
                        return (None, None, Some(v));
                    }
                } else if ry >= 290 && ry < wh - 12 && (24..=ww - 24).contains(&rx) {
                    let ti = ((ry - 290) / 52) as usize;
                    let local_y = (ry - 290) % 52;
                    if ti < SONATA_TRACKS.len() && local_y <= 46 {
                        self.audio_track = ti;
                        self.audio_playing = true;
                    }
                }
            }
            _ => {}
        }
        (None, None, None)
    }

    pub fn on_mouse_move(&mut self, rx: i32, ry: i32) {
        if self.canvas_drawing
            && rx >= CANVAS_X_OFF
            && rx < CANVAS_X_OFF + CANVAS_W as i32
            && ry >= CANVAS_Y_OFF
            && ry < CANVAS_Y_OFF + CANVAS_H as i32
        {
            let cx = rx - CANVAS_X_OFF;
            let cy = ry - CANVAS_Y_OFF;
            let col = self.brush_rgb();
            if let Some((lx, ly)) = self.last_canvas_pos {
                self.stamp_line(lx, ly, cx, cy, self.brush_radius, col);
            } else {
                self.stamp_brush(cx, cy, self.brush_radius, col);
            }
            self.last_canvas_pos = Some((cx, cy));
        } else if self.canvas_drawing {
            self.last_canvas_pos = None;
        }
    }

    pub fn on_mouse_up(&mut self) {
        self.canvas_drawing = false;
        self.last_canvas_pos = None;
    }
}
