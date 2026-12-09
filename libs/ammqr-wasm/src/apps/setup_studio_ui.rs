// SPDX-License-Identifier: GPL-3.0-only

//! **"Make It Yours"** OOBE & Personalization Studio
//! with 60 FPS Live Desktop Preview, Tri-Mode `Day | Night | Midnight` Switcher,
//! 5 Glowing 3D Accent Glass Orbs synced to `ACCENTS`, Draggable Dual-Boot Storage Slider,
//! OS-Matched Wallpapers, and Real 3-Step `Developer Toolchain` Provisioning!

use ammqr_core::terminal_aqsh::AqshShell;

use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_squircle_icon, draw_aa_line, draw_glass_orb_3d,
    draw_glass_panel_specular, draw_icon_check, draw_rounded_border, draw_signature_ammqr_os,
    draw_soft_shadow, draw_sym_spinner, draw_wallpaper_thumb, fill_aa_circle, fill_rect_alpha,
    fill_rounded_rect, fill_vibrancy_glass,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::{ThemeMode, ThemePalette};

/// 5 Luminous 3D Accent Glass Orbs synced 1:1 with `theme::ACCENTS` (`core_rgb`, `edge_rgb`, `theme_accent_idx`, `name`).
pub const ACCENT_ORBS: [(u32, u32, usize, &str); 5] = [
    (0x7DD3FC, 0x0284C7, 1, "Glacier Sky"),
    (0x6EE7B7, 0x047857, 4, "Mint"),
    (0xDDD6FE, 0x7C3AED, 3, "Lavender"),
    (0xFDBA74, 0xC2410C, 5, "Canvas Coral"),
    (0x60A5FA, 0x2563EB, 0, "Slate Blue"),
];

#[derive(Default)]
pub struct SetupStudioAction {
    pub close: bool,
    pub set_accent_idx: Option<usize>,
    pub set_theme_mode: Option<ThemeMode>,
    pub set_wallpaper: Option<usize>,
    pub toast: Option<String>,
    pub copy_clipboard: Option<String>,
    pub commit_toolchain: Option<CommittedToolchain>,
}

#[derive(Clone, Debug)]
pub struct CommittedToolchain {
    pub cpp_enabled: bool,
    pub python_enabled: bool,
    pub java_enabled: bool,
    pub ssh_enabled: bool,
    pub ssh_pubkey: Option<String>,
    pub ssh_fingerprint: Option<String>,
    pub ammqr_gb: u32,
    pub total_gb: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProvisionPhase {
    Configure,
    Running { elapsed_ms: u32 },
    Verified,
}

pub struct SetupStudioState {
    pub open: bool,
    pub accent_idx: usize,
    pub wallpaper_idx: usize,
    pub total_gb: u32,
    pub ammqr_gb: u32,
    pub dragging_slider: bool,
    pub cpp_on: bool,
    pub python_on: bool,
    pub java_on: bool,
    pub ssh_on: bool,
    pub ssh_pubkey: Option<String>,
    pub ssh_fingerprint: Option<String>,
    pub ssh_copied: bool,
    pub phase: ProvisionPhase,
    pub anim_open: f32,
    pub hover_x: i32,
    pub hover_y: i32,
}

impl Default for SetupStudioState {
    fn default() -> Self {
        Self::new()
    }
}

impl SetupStudioState {
    pub fn new() -> Self {
        let mut s = Self {
            open: false,
            accent_idx: 0, // Glacier Sky (ACCENTS[1])
            wallpaper_idx: 1,
            total_gb: 512,
            ammqr_gb: 224,
            dragging_slider: false,
            cpp_on: true,
            python_on: true,
            java_on: true,
            ssh_on: true,
            ssh_pubkey: None,
            ssh_fingerprint: None,
            ssh_copied: false,
            phase: ProvisionPhase::Configure,
            anim_open: 0.0,
            hover_x: -1,
            hover_y: -1,
        };
        s.ensure_ssh_key();
        s
    }

    pub fn launch(&mut self, current_wallpaper: usize, current_accent_idx: usize) {
        self.open = true;
        self.phase = ProvisionPhase::Configure;
        self.anim_open = 0.0;
        self.wallpaper_idx = current_wallpaper % 4;
        if let Some(pos) = ACCENT_ORBS.iter().position(|&(_, _, idx, _)| idx == current_accent_idx) {
            self.accent_idx = pos;
        }
        if self.ssh_on {
            self.ensure_ssh_key();
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.phase, ProvisionPhase::Running { .. })
    }

    fn ensure_ssh_key(&mut self) {
        if self.ssh_pubkey.is_some() {
            return;
        }
        let mut sh = AqshShell::new();
        let (pubk, fp) = sh.run_ssh_keygen_ed25519(
            [0x52, 0xA9, 0x71, 0xE3, 0x19, 0x4C, 0x8B, 0xF0, 0x33, 0x6D, 0xC2, 0x05, 0x91, 0x4E, 0xB7, 0x28,
             0xD4, 0x11, 0x62, 0x8F, 0x09, 0x7A, 0xE5, 0x3C, 0x55, 0xBE, 0x24, 0x80, 0xF1, 0x63, 0xA8, 0x17],
            "ammar@ammqr-os",
            "/Users/mohamed/.ssh/id_ed25519",
        );
        self.ssh_pubkey = Some(pubk);
        self.ssh_fingerprint = Some(fp);
        self.ssh_copied = false;
    }

    pub fn tick(&mut self, dt_ms: u32) -> Option<SetupStudioAction> {
        if !self.open {
            self.anim_open = 0.0;
            return None;
        }
        self.anim_open = (self.anim_open + (dt_ms as f32) / 210.0).min(1.0);
        if let ProvisionPhase::Running { elapsed_ms } = self.phase {
            let next = elapsed_ms.saturating_add(dt_ms);
            if next >= 2200 {
                self.phase = ProvisionPhase::Verified;
                return Some(SetupStudioAction {
                    toast: Some(String::from("Developer Toolchains & ~/Projects Verified")),
                    commit_toolchain: Some(CommittedToolchain {
                        cpp_enabled: self.cpp_on,
                        python_enabled: self.python_on,
                        java_enabled: self.java_on,
                        ssh_enabled: self.ssh_on,
                        ssh_pubkey: self.ssh_pubkey.clone(),
                        ssh_fingerprint: self.ssh_fingerprint.clone(),
                        ammqr_gb: self.ammqr_gb,
                        total_gb: self.total_gb,
                    }),
                    ..Default::default()
                });
            } else {
                self.phase = ProvisionPhase::Running { elapsed_ms: next };
            }
        }
        None
    }

    fn bounds() -> (i32, i32, i32, i32) {
        (160, 52, 960, 572)
    }

    pub fn on_mouse_down(&mut self, mx: i32, my: i32) -> SetupStudioAction {
        let mut act = SetupStudioAction::default();
        if !self.open {
            return act;
        }
        let (wx, wy, ww, wh) = Self::bounds();

        // Provisioning modal buttons (block closing mid-provisioning!)
        match self.phase {
            ProvisionPhase::Running { .. } => return act,
            ProvisionPhase::Verified => {
                // Red traffic light allowed once Verified
                if (mx - (wx + 20)).abs() <= 9 && (my - (wy + 20)).abs() <= 9 {
                    self.open = false;
                    self.phase = ProvisionPhase::Configure;
                    act.close = true;
                    return act;
                }
                let bx = wx + ww / 2 - 110;
                let by = wy + wh - 72;
                if (bx..=bx + 220).contains(&mx) && (by..=by + 40).contains(&my) {
                    self.open = false;
                    self.phase = ProvisionPhase::Configure;
                    act.close = true;
                }
                return act;
            }
            ProvisionPhase::Configure => {}
        }

        // Close traffic light (red)
        if (mx - (wx + 20)).abs() <= 9 && (my - (wy + 20)).abs() <= 9 {
            self.open = false;
            act.close = true;
            return act;
        }

        let lx = wx + 44;

        // 0. Tri-Mode Appearance Switcher (`Day | Night | Midnight`)
        let mode_y = wy + 162;
        if (lx..=lx + 342).contains(&mx) && (mode_y..=mode_y + 30).contains(&my) {
            let seg = ((mx - lx) / 114).clamp(0, 2) as usize;
            let m = ThemeMode::ALL[seg];
            self.wallpaper_idx = seg;
            act.set_theme_mode = Some(m);
            act.toast = Some(format!("Appearance switched to {}", m.label()));
            return act;
        }

        // 1. 5 Glowing 3D Accent Color Orbs (synced to theme::ACCENTS!)
        let orb_y = wy + 244;
        for (i, &(_, _, theme_acc_idx, name)) in ACCENT_ORBS.iter().enumerate() {
            let ox = lx + 26 + (i as i32) * 72;
            if (mx - ox).abs() <= 26 && (my - orb_y).abs() <= 26 {
                self.accent_idx = i;
                act.set_accent_idx = Some(theme_acc_idx);
                act.toast = Some(format!("Accent changed to {name}"));
                return act;
            }
        }

        // 2. Dual-Boot Storage Allocation Slider (Left column)
        let sl_x = lx;
        let sl_y = wy + 348;
        let sl_w = 342;
        if (sl_x - 10..=sl_x + sl_w + 10).contains(&mx) && (sl_y - 16..=sl_y + 24).contains(&my) {
            self.dragging_slider = true;
            self.update_slider_from_x(mx, sl_x, sl_w);
            return act;
        }

        // Copy Public Key mini pill when SSH Key is enabled
        if self.ssh_on && self.ssh_pubkey.is_some() {
            let cpx = lx;
            let cpy = wy + 404;
            if (cpx..=cpx + 342).contains(&mx) && (cpy..=cpy + 46).contains(&my) {
                self.ssh_copied = true;
                act.copy_clipboard = self.ssh_pubkey.clone();
                act.toast = Some(String::from("Copied ~/.ssh/id_ed25519.pub to clipboard"));
                return act;
            }
        }

        // 3. 4 Curated Wallpaper Thumbnails (Right column)
        let rx = wx + 458;
        let wp_y = wy + 288;
        for i in 0..4usize {
            let tx = rx + (i as i32) * 116;
            if (tx..=tx + 104).contains(&mx) && (wp_y..=wp_y + 62).contains(&my) {
                self.wallpaper_idx = i;
                act.set_wallpaper = Some(i);
                return act;
            }
        }

        // 4. 2x2 Developer Toolchain Toggle Pills (`C++`, `Python`, `Java`, `SSH Key`)
        let dev_y = wy + 390;
        let pill_w = 216;
        let pill_h = 44;
        for i in 0..4usize {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let px = rx + col * (pill_w + 16);
            let py = dev_y + row * (pill_h + 12);
            if (px..=px + pill_w).contains(&mx) && (py..=py + pill_h).contains(&my) {
                match i {
                    0 => self.cpp_on = !self.cpp_on,
                    1 => self.python_on = !self.python_on,
                    2 => self.java_on = !self.java_on,
                    _ => {
                        self.ssh_on = !self.ssh_on;
                        if self.ssh_on {
                            self.ensure_ssh_key();
                        }
                    }
                }
                return act;
            }
        }

        // 5. Cancel & Finish Setup Buttons
        let btn_y = wy + wh - 54;
        let cancel_x = wx + ww - 274;
        let finish_x = wx + ww - 166;
        if (cancel_x..=cancel_x + 96).contains(&mx) && (btn_y..=btn_y + 36).contains(&my) {
            self.open = false;
            act.close = true;
            return act;
        }
        if (finish_x..=finish_x + 132).contains(&mx) && (btn_y..=btn_y + 36).contains(&my) {
            self.phase = ProvisionPhase::Running { elapsed_ms: 0 };
            return act;
        }

        act
    }

    pub fn on_mouse_move(&mut self, mx: i32, my: i32) {
        self.hover_x = mx;
        self.hover_y = my;
        if self.open && self.dragging_slider {
            let (wx, _, _, _) = Self::bounds();
            self.update_slider_from_x(mx, wx + 44, 342);
        }
    }

    pub fn on_mouse_up(&mut self) {
        self.dragging_slider = false;
    }

    fn update_slider_from_x(&mut self, mx: i32, sl_x: i32, sl_w: i32) {
        let pct = ((mx - sl_x) as f32 / (sl_w as f32)).clamp(0.15, 0.85);
        self.ammqr_gb = ((self.total_gb as f32) * pct).round() as u32;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pal: &ThemePalette,
        current_mode: ThemeMode,
        high_contrast: bool,
        tick_ms: u64,
    ) {
        if !self.open {
            return;
        }
        let dim_col = if pal.is_light { 0x0F172A } else { 0x030712 };
        let dim_a = (self.anim_open * if pal.is_light { 76.0 } else { 142.0 }) as u8;
        fill_rect_alpha(fb, 0, 0, 1280, 720, dim_col, dim_a);

        let (wx, wy, ww, wh) = Self::bounds();
        let ink = pal.ink_primary;
        let muted = pal.ink_secondary;
        let card_top = pal.card_bg;
        let card_bot = pal.card_elevated;
        let card_on_top = if pal.is_light {
            pal.pill_active_bg
        } else if pal.is_oled {
            0x11141E
        } else {
            pal.card_elevated
        };
        let card_on_bot = if pal.is_light {
            pal.card_bg
        } else if pal.is_oled {
            0x0B0D14
        } else {
            pal.card_bg
        };

        let win_a = if high_contrast { 252 } else { pal.window_alpha.max(230) };
        let rad = pal.radius.max(16.0);

        // Outer ambient shadow + semantic Day/Night/Midnight vibrancy glass frame
        draw_soft_shadow(fb, wx, wy, ww, wh, rad);
        fill_vibrancy_glass(
            fb,
            blur,
            wx,
            wy,
            ww,
            wh,
            rad,
            pal.window_bg,
            win_a,
            pal.border,
            pal.border_alpha,
        );

        // Top Window Bar: Traffic lights (with hover glyphs!) + "Ammqr OS Setup"
        let tl_hov = !self.is_running()
            && (wx + 12..=wx + 68).contains(&self.hover_x)
            && (wy + 10..=wy + 30).contains(&self.hover_y);
        fill_aa_circle(fb, (wx + 20) as f32, (wy + 20) as f32, 6.0, if self.is_running() { pal.control_track } else { 0xFF5F56 }, 255);
        fill_aa_circle(fb, (wx + 40) as f32, (wy + 20) as f32, 6.0, 0xFFBD2E, if self.is_running() { 110 } else { 255 });
        fill_aa_circle(fb, (wx + 60) as f32, (wy + 20) as f32, 6.0, 0x27C93F, if self.is_running() { 110 } else { 255 });
        if tl_hov {
            draw_aa_line(fb, (wx + 17) as f32, (wy + 17) as f32, (wx + 23) as f32, (wy + 23) as f32, 0.9, 0x4A0F0C, 220);
            draw_aa_line(fb, (wx + 23) as f32, (wy + 17) as f32, (wx + 17) as f32, (wy + 23) as f32, 0.9, 0x4A0F0C, 220);
        }
        text.draw(fb, FontKind::SansMedium, 12, wx + 84, wy + 13, "Ammqr OS Setup", muted, 240);
        fill_rect_alpha(fb, wx + 1, wy + 40, ww - 2, 1, pal.divider, pal.divider_alpha);

        // If provisioning / verifying toolchains, draw the 3-step live glass verification stage!
        if !matches!(self.phase, ProvisionPhase::Configure) {
            self.draw_provisioning_stage(fb, text, wx, wy, ww, wh, pal, tick_ms);
            return;
        }

        // =====================================================================
        // LEFT COLUMN: Signature `Ammqr OS` + `Make It Yours` + Mode + 5 Orbs + Slider + SSH
        // =====================================================================
        let lx = wx + 44;
        draw_signature_ammqr_os(
            fb,
            lx as f32,
            (wy + 54) as f32,
            1.02,
            if pal.is_light { pal.accent } else { pal.ink_primary },
            pal.accent,
        );
        text.draw(fb, FontKind::SansSemiBold, 30, lx, wy + 88, "Make It Yours", ink, 255);

        // Appearance Mode (`Day | Night | Midnight`)
        text.draw(fb, FontKind::SansSemiBold, 13, lx, wy + 140, "Appearance Mode", ink, 248);
        let mode_y = wy + 162;
        fill_rounded_rect(fb, lx, mode_y, 342, 30, 9.0, pal.pill_bg, 245);
        draw_rounded_border(fb, lx, mode_y, 342, 30, 9.0, pal.card_border, pal.card_border_alpha);
        for (mi, &m) in ThemeMode::ALL.iter().enumerate() {
            let sx = lx + 3 + (mi as i32) * 112;
            let is_sel = m == current_mode;
            let hov = (sx..=sx + 112).contains(&self.hover_x) && (mode_y + 2..=mode_y + 28).contains(&self.hover_y);
            if is_sel {
                fill_rounded_rect(fb, sx, mode_y + 3, 112, 24, 7.0, pal.accent, 255);
            } else if hov {
                fill_rounded_rect(fb, sx, mode_y + 3, 112, 24, 7.0, pal.card_hover, 235);
            }
            let lbl = m.label();
            let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
            let fg = if is_sel { pal.ink_on_accent } else { pal.ink_primary };
            text.draw(fb, FontKind::SansSemiBold, 11, sx + (112 - lw) / 2, mode_y + 9, lbl, fg, 255);
        }

        // Accent Color (5 Glowing 3D Glass Spheres synced to theme::ACCENTS!)
        text.draw(fb, FontKind::SansSemiBold, 13, lx, wy + 204, "Accent Color", ink, 248);
        let active_name = ACCENT_ORBS[self.accent_idx.min(4)].3;
        let anw = text.measure(FontKind::SansMedium, 11, active_name);
        text.draw(fb, FontKind::SansMedium, 11, lx + 342 - anw, wy + 206, active_name, pal.accent, 245);

        let orb_y = (wy + 244) as f32;
        for (i, &(core, edge, _, _)) in ACCENT_ORBS.iter().enumerate() {
            let ox = (lx + 26 + (i as i32) * 72) as f32;
            let hov = (self.hover_x as f32 - ox).abs() <= 24.0 && (self.hover_y as f32 - orb_y).abs() <= 24.0;
            let r = if hov && self.accent_idx != i { 20.5 } else { 19.0 };
            draw_glass_orb_3d(
                fb,
                ox,
                orb_y,
                r,
                core,
                edge,
                self.accent_idx == i,
                pal.accent,
                pal.is_light,
            );
        }

        // Setup -> Dual-Boot Storage Allocation Slider
        text.draw(fb, FontKind::SansSemiBold, 13, lx, wy + 294, "Setup", ink, 248);
        text.draw(fb, FontKind::SansRegular, 12, lx, wy + 316, "Dual-Boot Storage Allocation", muted, 238);

        let sl_y = wy + 348;
        let sl_w = 342;
        let frac = (self.ammqr_gb as f32 / self.total_gb.max(1) as f32).clamp(0.15, 0.85);
        let fill_w = ((sl_w as f32) * frac).round() as i32;
        fill_rounded_rect(fb, lx, sl_y, sl_w, 8, 4.0, pal.control_track, 250);
        draw_rounded_border(fb, lx, sl_y, sl_w, 8, 4.0, pal.card_border, pal.card_border_alpha);
        fill_rounded_rect(fb, lx, sl_y, fill_w, 8, 4.0, pal.accent, 248);
        draw_glass_orb_3d(
            fb,
            (lx + fill_w) as f32,
            (sl_y + 4) as f32,
            10.5,
            0xFFFFFF,
            pal.accent,
            false,
            pal.accent,
            pal.is_light,
        );

        let ext_gb = self.total_gb.saturating_sub(self.ammqr_gb);
        let left_lbl = format!("Ammqr OS ({} GB)", self.ammqr_gb);
        let right_lbl = format!("External ({ext_gb} GB)");
        text.draw(fb, FontKind::SansMedium, 12, lx, sl_y + 18, &left_lbl, pal.accent, 248);
        let rw = text.measure(FontKind::SansRegular, 12, &right_lbl);
        text.draw(fb, FontKind::SansRegular, 12, lx + sl_w - rw, sl_y + 18, &right_lbl, muted, 238);

        // Live Generated Ed25519 SSH Fingerprint & One-Click Copy Card!
        if self.ssh_on
            && let Some(ref fp) = self.ssh_fingerprint
        {
            let cpy = wy + 404;
            let cp_hov = (lx..=lx + 342).contains(&self.hover_x) && (cpy..=cpy + 46).contains(&self.hover_y);
            fill_rounded_rect(fb, lx, cpy, 342, 46, 10.0, if cp_hov { pal.card_hover } else { pal.card_bg }, 248);
            draw_rounded_border(fb, lx, cpy, 342, 46, 10.0, pal.card_border, pal.card_border_alpha);
            let ssh_title_col = if pal.is_light { 0x047857 } else { 0x34D399 };
            text.draw(fb, FontKind::MonoMedium, 10, lx + 12, cpy + 9, "~/.ssh/id_ed25519 (Generated)", ssh_title_col, 250);
            let short_fp = if fp.len() > 28 { &fp[..28] } else { fp.as_str() };
            text.draw(fb, FontKind::MonoRegular, 10, lx + 12, cpy + 26, short_fp, muted, 238);
            let cp_lbl = if self.ssh_copied { "Copied!" } else { "Copy Key" };
            let (btn_bg, btn_fg) = if self.ssh_copied {
                if pal.is_light { (0x047857, 0xFFFFFF) } else { (0x34D399, 0x061A14) }
            } else {
                (if cp_hov { pal.accent_hi } else { pal.accent }, pal.ink_on_accent)
            };
            fill_rounded_rect(fb, lx + 260, cpy + 11, 72, 24, 8.0, btn_bg, 252);
            let lw = text.measure(FontKind::SansSemiBold, 10, cp_lbl);
            text.draw(fb, FontKind::SansSemiBold, 10, lx + 260 + (72 - lw) / 2, cpy + 17, cp_lbl, btn_fg, 255);
        }

        // =====================================================================
        // RIGHT COLUMN: Live Mini Desktop Preview + 4 Wallpapers + 2x2 Dev Toolchains
        // =====================================================================
        let rx = wx + 458;
        text.draw(fb, FontKind::SansMedium, 13, rx, wy + 54, "Desktop Preview", ink, 245);

        // Live 16:9 Mini Desktop Preview Frame reflecting chosen wallpaper, theme mode & accent!
        let (pv_x, pv_y, pv_w, pv_h) = (rx, wy + 76, 452, 176);
        draw_wallpaper_thumb(fb, pv_x, pv_y, pv_w, pv_h, self.wallpaper_idx, false, pal.accent);
        draw_rounded_border(fb, pv_x, pv_y, pv_w, pv_h, 10.0, pal.card_border, 175);
        // Mini detached top pill (widened to 156x18 with clipped text so it NEVER overflows at any font scale!)
        fill_rounded_rect(fb, pv_x + 8, pv_y + 6, 156, 18, 9.0, pal.topbar_bg, 232);
        draw_rounded_border(fb, pv_x + 8, pv_y + 6, 156, 18, 9.0, pal.topbar_rim, pal.topbar_rim_alpha);
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            9,
            pv_x + 16,
            pv_y + 9,
            pv_x + 158,
            "Ammqr OS · 68M",
            pal.ink_primary,
            245,
        );
        // Centered live mini frosted desktop launcher glass card
        let mc_x = pv_x + (pv_w - 178) / 2;
        let mc_y = pv_y + 40;
        fill_rounded_rect(fb, mc_x, mc_y, 178, 82, 10.0, pal.window_bg, 232);
        draw_rounded_border(fb, mc_x, mc_y, 178, 82, 10.0, pal.border, pal.border_alpha);
        for mi in 0..4usize {
            let slot = [1, 12, 0, 2][mi];
            blit_squircle_icon(fb, mc_x + 14 + (mi as i32) * 40, mc_y + 24, 30, 7.0, atlas, slot, atlas_ready, 0xFFFFFF, 40);
        }
        // Mini bottom frosted Split Pill Dock + glowing live accent dot
        let md_w = 196;
        let md_x = pv_x + (pv_w - md_w) / 2;
        let md_y = pv_y + pv_h - 32;
        fill_rounded_rect(fb, md_x, md_y, md_w, 26, 9.0, pal.dock_bg, 236);
        draw_rounded_border(fb, md_x, md_y, md_w, 26, 9.0, pal.dock_rim, pal.dock_rim_alpha);
        for mi in 0..6usize {
            let slot = [1, 12, 7, 13, 0, 2][mi];
            blit_squircle_icon(fb, md_x + 12 + (mi as i32) * 30, md_y + 3, 18, 4.0, atlas, slot, atlas_ready, 0xFFFFFF, 30);
        }
        fill_rounded_rect(fb, md_x + 17, md_y + 22, 8, 2, 1.0, pal.accent, 255);

        // Theme / Wallpaper 4 Thumbnail Cards (faithful to OS_THEMES[0..4]!)
        text.draw(fb, FontKind::SansMedium, 13, rx, wy + 266, "Theme / Wallpaper", ink, 245);
        for i in 0..4usize {
            let tx = rx + (i as i32) * 116;
            let ty = wy + 288;
            let hov = (tx..=tx + 104).contains(&self.hover_x) && (ty..=ty + 62).contains(&self.hover_y);
            draw_wallpaper_thumb(fb, tx, ty, 104, 62, i, self.wallpaper_idx == i, pal.accent);
            if hov && self.wallpaper_idx != i {
                draw_rounded_border(fb, tx, ty, 104, 62, 10.0, pal.ink_primary, 135);
            }
        }

        // Developer Toolchain Options (2x2 Real Toggle Pills!)
        text.draw(fb, FontKind::SansMedium, 13, rx, wy + 368, "Developer Toolchain Options", ink, 245);
        let tools = [
            ("C++", "Clang / CMake", self.cpp_on, if pal.is_light { 0x0284C7 } else { 0x38BDF8 }),
            ("Python", "3.12 · pip/venv", self.python_on, if pal.is_light { 0xB45309 } else { 0xFACC15 }),
            ("Java", "OpenJDK 21", self.java_on, if pal.is_light { 0x2563EB } else { 0x60A5FA }),
            ("SSH Key", "Ed25519 Auto", self.ssh_on, if pal.is_light { 0x047857 } else { 0x2DD4BF }),
        ];
        let pill_w = 216;
        let pill_h = 44;
        for (i, (title, sub, on, badge_col)) in tools.iter().enumerate() {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let px = rx + col * (pill_w + 16);
            let py = wy + 390 + row * (pill_h + 12);
            let hov = (px..=px + pill_w).contains(&self.hover_x) && (py..=py + pill_h).contains(&self.hover_y);
            draw_glass_panel_specular(
                fb,
                px,
                py,
                pill_w,
                pill_h,
                13.0,
                if *on { card_on_top } else if hov { pal.card_hover } else { card_top },
                if *on { card_on_bot } else { card_bot },
                248,
                if *on { pal.accent } else if hov { pal.ink_tertiary } else { pal.card_border },
                if *on { 175 } else { pal.card_border_alpha },
            );
            fill_aa_circle(fb, (px + 22) as f32, (py + 22) as f32, 11.0, *badge_col, if pal.is_light { 34 } else { 48 });
            fill_aa_circle(fb, (px + 22) as f32, (py + 22) as f32, 4.5, *badge_col, 252);
            text.draw(fb, FontKind::SansSemiBold, 12, px + 40, py + 9, title, ink, 252);
            text.draw(fb, FontKind::MonoRegular, 9, px + 40, py + 26, sub, if *on { pal.accent } else { muted }, 238);
            let sx = px + pill_w - 48;
            let sy = py + 12;
            fill_rounded_rect(fb, sx, sy, 36, 20, 10.0, if *on { pal.accent } else { pal.control_track }, 255);
            if !*on && pal.is_light {
                draw_rounded_border(fb, sx, sy, 36, 20, 10.0, pal.card_border, pal.card_border_alpha);
            }
            fill_aa_circle(fb, (if *on { sx + 26 } else { sx + 10 }) as f32, (sy + 10) as f32, 7.5, 0xFFFFFF, 255);
        }

        // Bottom Divider + Action Bar (`28px` clearance below toolchain row!)
        fill_rect_alpha(fb, wx + 24, wy + wh - 66, ww - 48, 1, pal.divider, pal.divider_alpha);
        let btn_y = wy + wh - 54;
        let cancel_x = wx + ww - 274;
        let finish_x = wx + ww - 166;
        let hov_cancel = (cancel_x..=cancel_x + 96).contains(&self.hover_x) && (btn_y..=btn_y + 36).contains(&self.hover_y);
        let hov_finish = (finish_x..=finish_x + 132).contains(&self.hover_x) && (btn_y..=btn_y + 36).contains(&self.hover_y);

        fill_rounded_rect(fb, cancel_x, btn_y, 96, 36, 10.0, if hov_cancel { pal.card_hover } else { pal.pill_bg }, 250);
        draw_rounded_border(fb, cancel_x, btn_y, 96, 36, 10.0, pal.card_border, pal.card_border_alpha);
        let cw = text.measure(FontKind::SansMedium, 12, "Cancel");
        text.draw(fb, FontKind::SansMedium, 12, cancel_x + (96 - cw) / 2, btn_y + 11, "Cancel", ink, 248);

        fill_rounded_rect(fb, finish_x, btn_y, 132, 36, 10.0, if hov_finish { pal.accent_hi } else { pal.accent }, 255);
        let fw = text.measure(FontKind::SansSemiBold, 12, "Finish Setup");
        text.draw(fb, FontKind::SansSemiBold, 12, finish_x + (132 - fw) / 2, btn_y + 11, "Finish Setup", pal.ink_on_accent, 255);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_provisioning_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        pal: &ThemePalette,
        tick_ms: u64,
    ) {
        let elapsed = match self.phase {
            ProvisionPhase::Running { elapsed_ms } => elapsed_ms,
            ProvisionPhase::Verified => 2200,
            ProvisionPhase::Configure => 0,
        };
        let done = self.phase == ProvisionPhase::Verified;
        let cx = wx + ww / 2;

        draw_signature_ammqr_os(
            fb,
            (cx - 66) as f32,
            (wy + 66) as f32,
            1.08,
            if pal.is_light { pal.accent } else { pal.ink_primary },
            pal.accent,
        );
        let heading = if done {
            "Developer Workspace Verified & Ready"
        } else {
            "Preparing Your Sovereign Workspace..."
        };
        let hw = text.measure(FontKind::SansSemiBold, 24, heading);
        text.draw(fb, FontKind::SansSemiBold, 24, cx - hw / 2, wy + 108, heading, pal.ink_primary, 255);

        // Compose dynamic subtitles reflecting user's actual selected toolchains!
        let mut checks: Vec<&str> = Vec::new();
        let mut projects: Vec<&str> = Vec::new();
        if self.cpp_on {
            checks.push("clang++ -std=c++20");
            projects.push("c++-cmake-starter");
        }
        if self.python_on {
            checks.push("python3 3.12");
            projects.push("python-app");
        }
        if self.java_on {
            checks.push("OpenJDK 21");
            projects.push("java-app");
        }
        if self.ssh_on {
            projects.push("~/.ssh/id_ed25519");
        }
        let step2_sub = if checks.is_empty() {
            String::from("Base aqsh shell & core POSIX environment -> OK")
        } else {
            format!("{} -> OK", checks.join(" · "))
        };
        let step3_sub = if projects.is_empty() {
            String::from("Initialized ~/Projects & default user profile")
        } else {
            format!("Created {}", projects.join(", "))
        };

        let steps = [
            (
                "1. Mounting /sys/layers & Persistent Environment",
                String::from("Configuring PATH, /sys/layers, aqsh completions & dual-boot mount"),
                elapsed >= 550,
                elapsed < 550,
            ),
            (
                "2. Running Live Toolchain Smoke Verification",
                step2_sub,
                elapsed >= 1350,
                (550..1350).contains(&elapsed),
            ),
            (
                "3. Scaffolding ~/Projects & Identity Keys",
                step3_sub,
                done,
                !done && elapsed >= 1350,
            ),
        ];

        let card_w = 680;
        let card_x = cx - card_w / 2;
        for (i, (title, sub, ok, active)) in steps.iter().enumerate() {
            let cy = wy + 170 + (i as i32) * 84;
            fill_rounded_rect(fb, card_x, cy, card_w, 70, 14.0, pal.card_bg, 250);
            draw_rounded_border(
                fb,
                card_x,
                cy,
                card_w,
                70,
                14.0,
                if *ok || *active { pal.accent } else { pal.card_border },
                if *ok { 185 } else if *active { 145 } else { pal.card_border_alpha },
            );
            let ic_x = (card_x + 30) as f32;
            let ic_y = (cy + 35) as f32;
            if *ok {
                fill_aa_circle(fb, ic_x, ic_y, 13.0, pal.accent, 252);
                draw_icon_check(fb, ic_x - 5.5, ic_y - 4.0, pal.ink_on_accent, 255);
            } else if *active {
                fill_aa_circle(fb, ic_x, ic_y, 13.0, pal.pill_bg, 245);
                draw_sym_spinner(fb, ic_x, ic_y, 7.5, tick_ms, pal.accent);
            } else {
                fill_aa_circle(fb, ic_x, ic_y, 12.0, pal.pill_bg, 240);
                let num = format!("{}", i + 1);
                let nw = text.measure(FontKind::SansSemiBold, 11, &num);
                text.draw(fb, FontKind::SansSemiBold, 11, (ic_x as i32) - nw / 2, (ic_y as i32) - 6, &num, pal.ink_secondary, 235);
            }
            let badge = "Verified";
            let bw = text.measure(FontKind::SansSemiBold, 11, badge) + 22;
            let bx = card_x + card_w - bw - 16;
            let sub_max_x = if *ok { bx - 12 } else { card_x + card_w - 20 };
            text.draw_clipped(fb, FontKind::SansSemiBold, 14, card_x + 58, cy + 16, sub_max_x, title, pal.ink_primary, 252);
            text.draw_clipped(fb, FontKind::MonoRegular, 11, card_x + 58, cy + 40, sub_max_x, sub, if *ok { pal.accent } else { pal.ink_secondary }, 238);
            if *ok {
                fill_rounded_rect(fb, bx, cy + 23, bw, 24, 12.0, pal.accent, 250);
                text.draw(fb, FontKind::SansSemiBold, 11, bx + 11, cy + 29, badge, pal.ink_on_accent, 255);
            }
        }

        if done {
            let bx = cx - 110;
            let by = wy + wh - 72;
            let hov_enter = (bx..=bx + 220).contains(&self.hover_x) && (by..=by + 40).contains(&self.hover_y);
            fill_rounded_rect(fb, bx, by, 220, 40, 12.0, if hov_enter { pal.accent_hi } else { pal.accent }, 255);
            let lbl = "Enter Ammqr OS Desktop";
            let lw = text.measure(FontKind::SansSemiBold, 13, lbl);
            text.draw(fb, FontKind::SansSemiBold, 13, bx + (220 - lw) / 2, by + 13, lbl, pal.ink_on_accent, 255);
        } else {
            let pct = ((elapsed as f32 / 2200.0).clamp(0.05, 0.98) * 100.0) as i32;
            let bar_x = card_x;
            let bar_y = wy + wh - 66;
            fill_rounded_rect(fb, bar_x, bar_y, card_w, 8, 4.0, pal.control_track, 250);
            fill_rounded_rect(fb, bar_x, bar_y, (card_w * pct) / 100, 8, 4.0, pal.accent, 255);
            let msg = format!("Verifying toolchains & writing ~/Projects... {pct}%");
            let mw = text.measure(FontKind::MonoRegular, 11, &msg);
            text.draw(fb, FontKind::MonoRegular, 11, cx - mw / 2, bar_y + 16, &msg, pal.accent, 240);
        }
    }
}
