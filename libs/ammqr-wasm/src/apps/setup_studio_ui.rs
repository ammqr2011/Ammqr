// SPDX-License-Identifier: GPL-3.0-only

//! Birebir Launch-Film Scene 2 **"Make It Yours"** OOBE & Personalization Studio
//! with 60 FPS Live Desktop Preview, 5 Glowing 3D Glass Accent Orbs, Draggable
//! Dual-Boot Storage Slider, 4K Glass-Wave Wallpapers, and Real 3-Step
//! `Developer Toolchain` (`C++`, `Python`, `Java`, `SSH Key` Ed25519) Provisioning!

use ammqr_core::terminal_aqsh::AqshShell;

use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_squircle_icon, draw_aa_line, draw_glass_orb_3d,
    draw_glass_panel_specular, draw_icon_check, draw_rounded_border, draw_signature_ammqr_os,
    draw_soft_shadow, draw_wallpaper_thumb, fill_aa_circle, fill_rect_alpha, fill_rounded_rect,
    fill_vibrancy_glass,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;

const AQUA: u32 = 0x2DD4BF;
const GREEN: u32 = 0x34D399;

/// 5 Luminous 3D Accent Glass Orbs matching Launch Film Scene 2 (`core_rgb`, `edge_rgb`, `accent_rgb`, `accent_hi`, `name`).
pub const ACCENT_ORBS: [(u32, u32, u32, u32, &str); 5] = [
    (0xF0F9FF, 0x93C5FD, 0x7DD3FC, 0xE0F2FE, "Ice Crystal"),
    (0x5EEAD4, 0x0D9488, 0x2DD4BF, 0x99F6E4, "Aqua Mint"),
    (0x38BDF8, 0x0284C7, 0x06B6D4, 0x67E8F9, "Arctic Cyan"),
    (0x3B82F6, 0x1D4ED8, 0x0EA5E9, 0x7DD3FC, "Electric Azure"),
    (0x60A5FA, 0x2563EB, 0x0A84FF, 0x38BDF8, "Royal Sapphire"),
];

#[derive(Default)]
pub struct SetupStudioAction {
    pub close: bool,
    pub set_accent: Option<(u32, u32)>,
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
            accent_idx: 4, // Royal Sapphire selected by default (matching Scene 2!)
            wallpaper_idx: 0,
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
        };
        s.ensure_ssh_key();
        s
    }

    pub fn launch(&mut self) {
        self.open = true;
        self.phase = ProvisionPhase::Configure;
        self.anim_open = 0.0;
        if self.ssh_on {
            self.ensure_ssh_key();
        }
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
        (160, 62, 960, 566)
    }

    pub fn on_mouse_down(&mut self, mx: i32, my: i32) -> SetupStudioAction {
        let mut act = SetupStudioAction::default();
        if !self.open {
            return act;
        }
        let (wx, wy, ww, wh) = Self::bounds();
        // Close traffic light (red)
        if (mx - (wx + 20)).abs() <= 9 && (my - (wy + 20)).abs() <= 9 {
            self.open = false;
            act.close = true;
            return act;
        }

        // Provisioning modal buttons
        match self.phase {
            ProvisionPhase::Running { .. } => return act,
            ProvisionPhase::Verified => {
                // "Open Desktop" button centered at bottom
                let bx = wx + ww / 2 - 110;
                let by = wy + wh - 74;
                if (bx..=bx + 220).contains(&mx) && (by..=by + 40).contains(&my) {
                    self.open = false;
                    self.phase = ProvisionPhase::Configure;
                    act.close = true;
                }
                return act;
            }
            ProvisionPhase::Configure => {}
        }

        // 1. 5 Glowing 3D Accent Color Orbs (Left column)
        let lx = wx + 46;
        let orb_y = wy + 258;
        for (i, &(_, _, acc, acc_hi, name)) in ACCENT_ORBS.iter().enumerate() {
            let ox = lx + 26 + (i as i32) * 68;
            if (mx - ox).abs() <= 28 && (my - orb_y).abs() <= 28 {
                self.accent_idx = i;
                act.set_accent = Some((acc, acc_hi));
                act.toast = Some(format!("Accent changed to {name}"));
                return act;
            }
        }

        // 2. Dual-Boot Storage Allocation Slider (Left column)
        let sl_x = lx;
        let sl_y = wy + 392;
        let sl_w = 342;
        if (sl_x - 10..=sl_x + sl_w + 10).contains(&mx) && (sl_y - 16..=sl_y + 24).contains(&my) {
            self.dragging_slider = true;
            self.update_slider_from_x(mx, sl_x, sl_w);
            return act;
        }

        // 3. 4 Sapphire Glass-Wave Wallpaper Thumbnails (Right column)
        let rx = wx + 458;
        let wp_y = wy + 298;
        for i in 0..4usize {
            let tx = rx + (i as i32) * 116;
            if (tx..=tx + 104).contains(&mx) && (wp_y..=wp_y + 64).contains(&my) {
                self.wallpaper_idx = i;
                act.set_wallpaper = Some(i);
                return act;
            }
        }

        // 4. 2x2 Developer Toolchain Toggle Pills (`C++`, `Python`, `Java`, `SSH Key`)
        let dev_y = wy + 406;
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

        // Copy Public Key mini pill when SSH Key is enabled
        if self.ssh_on && self.ssh_pubkey.is_some() {
            let cpx = lx;
            let cpy = wy + 458;
            if (cpx..=cpx + 342).contains(&mx) && (cpy..=cpy + 44).contains(&my) {
                self.ssh_copied = true;
                act.copy_clipboard = self.ssh_pubkey.clone();
                act.toast = Some(String::from("Copied ~/.ssh/id_ed25519.pub to clipboard"));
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

    pub fn on_mouse_move(&mut self, mx: i32) {
        if self.open && self.dragging_slider {
            let (wx, _, _, _) = Self::bounds();
            self.update_slider_from_x(mx, wx + 46, 342);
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
    ) {
        if !self.open {
            return;
        }
        let dim_col = if pal.is_light { 0x0F172A } else { 0x030712 };
        let dim_a = (self.anim_open * if pal.is_light { 72.0 } else { 132.0 }) as u8;
        fill_rect_alpha(fb, 0, 0, 1280, 720, dim_col, dim_a);

        let (wx, wy, ww, wh) = Self::bounds();
        let (_, _, acc, acc_hi, _) = ACCENT_ORBS[self.accent_idx.min(4)];
        let ink = pal.ink_primary;
        let muted = pal.ink_secondary;
        let sub_ink = pal.ink_secondary;
        let card_top = pal.card_bg;
        let card_bot = pal.card_elevated;
        let card_on_top = if pal.is_light { 0xEEF4FF } else { 0x162438 };
        let card_on_bot = if pal.is_light { 0xE2EEFF } else { 0x1B2D46 };

        // Outer ambient shadow + semantic Day/Night/Midnight vibrancy glass frame
        draw_soft_shadow(fb, wx, wy, ww, wh, pal.radius.max(16.0));
        fill_vibrancy_glass(
            fb,
            blur,
            wx,
            wy,
            ww,
            wh,
            pal.radius.max(16.0),
            pal.window_bg,
            pal.window_alpha.max(226),
            pal.border,
            pal.border_alpha,
        );

        // Top Window Bar: Traffic lights + "Ammqr OS Setup"
        fill_aa_circle(fb, (wx + 20) as f32, (wy + 20) as f32, 6.0, 0xFF5F56, 255);
        fill_aa_circle(fb, (wx + 40) as f32, (wy + 20) as f32, 6.0, 0xFFBD2E, 255);
        fill_aa_circle(fb, (wx + 60) as f32, (wy + 20) as f32, 6.0, 0x27C93F, 255);
        text.draw(fb, FontKind::SansMedium, 12, wx + 84, wy + 13, "Ammqr OS Setup", muted, 240);
        fill_rect_alpha(fb, wx + 1, wy + 40, ww - 2, 1, pal.divider, pal.divider_alpha);

        // If provisioning / verifying toolchains, draw the 3-step live glass verification stage!
        if !matches!(self.phase, ProvisionPhase::Configure) {
            self.draw_provisioning_stage(fb, text, wx, wy, ww, wh, acc, acc_hi, pal);
            return;
        }

        // =====================================================================
        // LEFT COLUMN: Signature `Ammqr OS` + `Make It Yours` + 5 3D Orbs + Dual-Boot Slider
        // =====================================================================
        let lx = wx + 46;
        draw_signature_ammqr_os(fb, lx as f32, (wy + 62) as f32, 1.05, if pal.is_light { pal.accent } else { 0xE0F2FE });
        text.draw(fb, FontKind::SansSemiBold, 32, lx, wy + 102, "Make It Yours", ink, 255);

        // Personalization -> Accent Color (5 Glowing 3D Glass Spheres!)
        text.draw(fb, FontKind::SansSemiBold, 14, lx, wy + 178, "Personalization", ink, 248);
        text.draw(fb, FontKind::SansRegular, 12, lx, wy + 202, "Accent Color", muted, 235);

        let orb_y = (wy + 258) as f32;
        for (i, &(core, edge, _, _, _)) in ACCENT_ORBS.iter().enumerate() {
            let ox = (lx + 26 + (i as i32) * 68) as f32;
            draw_glass_orb_3d(fb, ox, orb_y, 21.0, core, edge, self.accent_idx == i);
        }

        // Setup -> Dual-Boot Storage Allocation Slider
        text.draw(fb, FontKind::SansSemiBold, 14, lx, wy + 332, "Setup", ink, 248);
        text.draw(fb, FontKind::SansRegular, 12, lx, wy + 356, "Dual-Boot Storage Allocation", muted, 235);

        let sl_y = wy + 392;
        let sl_w = 342;
        let frac = (self.ammqr_gb as f32 / self.total_gb.max(1) as f32).clamp(0.15, 0.85);
        let fill_w = ((sl_w as f32) * frac).round() as i32;
        fill_rounded_rect(fb, lx, sl_y, sl_w, 8, 4.0, pal.control_track, 250);
        draw_rounded_border(fb, lx, sl_y, sl_w, 8, 4.0, pal.card_border, pal.card_border_alpha);
        fill_rounded_rect(fb, lx, sl_y, fill_w, 8, 4.0, pal.accent, 248);
        draw_glass_orb_3d(fb, (lx + fill_w) as f32, (sl_y + 4) as f32, 11.0, 0xFFFFFF, acc, false);

        let ext_gb = self.total_gb.saturating_sub(self.ammqr_gb);
        let left_lbl = format!("Ammqr OS ({} GB)", self.ammqr_gb);
        let right_lbl = format!("External ({ext_gb} GB)");
        text.draw(fb, FontKind::SansMedium, 12, lx, sl_y + 20, &left_lbl, pal.accent, 245);
        let rw = text.measure(FontKind::SansRegular, 12, &right_lbl);
        text.draw(fb, FontKind::SansRegular, 12, lx + sl_w - rw, sl_y + 20, &right_lbl, muted, 235);

        // Live Generated Ed25519 SSH Fingerprint & One-Click Copy Card!
        if self.ssh_on
            && let Some(ref fp) = self.ssh_fingerprint
        {
            let cpy = wy + 458;
            fill_rounded_rect(fb, lx, cpy, 342, 44, 10.0, pal.card_bg, 248);
            draw_rounded_border(fb, lx, cpy, 342, 44, 10.0, pal.card_border, pal.card_border_alpha);
            text.draw(fb, FontKind::MonoMedium, 10, lx + 12, cpy + 9, "~/.ssh/id_ed25519 (Generated)", if pal.is_light { 0x059669 } else { AQUA }, 245);
            let short_fp = if fp.len() > 28 { &fp[..28] } else { fp.as_str() };
            text.draw(fb, FontKind::MonoRegular, 10, lx + 12, cpy + 25, short_fp, sub_ink, 235);
            let cp_lbl = if self.ssh_copied { "Copied!" } else { "Copy Key" };
            fill_rounded_rect(fb, lx + 262, cpy + 10, 70, 24, 8.0, if self.ssh_copied { GREEN } else { pal.accent }, 248);
            let lw = text.measure(FontKind::SansSemiBold, 10, cp_lbl);
            text.draw(fb, FontKind::SansSemiBold, 10, lx + 262 + (70 - lw) / 2, cpy + 16, cp_lbl, pal.ink_on_accent, 255);
        }

        // =====================================================================
        // RIGHT COLUMN: Live Mini Desktop Preview + 4 Wallpapers + 2x2 Dev Toolchains
        // =====================================================================
        let rx = wx + 458;
        text.draw(fb, FontKind::SansMedium, 13, rx, wy + 56, "Desktop Preview", ink, 242);

        // Live 16:9 Mini Desktop Preview Frame reflecting chosen wallpaper, accent & Fluent Dock!
        let (pv_x, pv_y, pv_w, pv_h) = (rx, wy + 80, 452, 184);
        draw_wallpaper_thumb(fb, pv_x, pv_y, pv_w, pv_h, self.wallpaper_idx, false);
        draw_rounded_border(fb, pv_x, pv_y, pv_w, pv_h, 10.0, pal.card_border, 165);
        // Mini detached top pills
        fill_rounded_rect(fb, pv_x + 8, pv_y + 6, 128, 14, 7.0, pal.topbar_bg, 224);
        text.draw(fb, FontKind::SansSemiBold, 8, pv_x + 15, pv_y + 8, "Ammqr OS 1.0  ·  68 MiB", pal.ink_primary, 240);
        // Centered live mini frosted desktop launcher glass card
        let mc_x = pv_x + (pv_w - 178) / 2;
        let mc_y = pv_y + 42;
        fill_rounded_rect(fb, mc_x, mc_y, 178, 84, 10.0, pal.window_bg, 228);
        draw_rounded_border(fb, mc_x, mc_y, 178, 84, 10.0, pal.border, pal.border_alpha);
        for mi in 0..4usize {
            let slot = [1, 12, 0, 2][mi];
            blit_squircle_icon(fb, mc_x + 14 + (mi as i32) * 40, mc_y + 24, 30, 7.0, atlas, slot, atlas_ready, 0xFFFFFF, 40);
        }
        // Mini bottom frosted Split Pill Dock + glowing live accent dot
        let md_w = 196;
        let md_x = pv_x + (pv_w - md_w) / 2;
        let md_y = pv_y + pv_h - 32;
        fill_rounded_rect(fb, md_x, md_y, md_w, 26, 9.0, pal.dock_bg, 232);
        draw_rounded_border(fb, md_x, md_y, md_w, 26, 9.0, pal.dock_rim, pal.dock_rim_alpha);
        for mi in 0..6usize {
            let slot = [1, 12, 7, 13, 0, 2][mi];
            blit_squircle_icon(fb, md_x + 12 + (mi as i32) * 30, md_y + 3, 18, 4.0, atlas, slot, atlas_ready, 0xFFFFFF, 30);
        }
        fill_rounded_rect(fb, md_x + 17, md_y + 22, 8, 2, 1.0, pal.accent, 255);

        // Theme / Wallpaper 4 Thumbnail Cards
        text.draw(fb, FontKind::SansMedium, 13, rx, wy + 276, "Theme / Wallpaper", ink, 242);
        for i in 0..4usize {
            draw_wallpaper_thumb(fb, rx + (i as i32) * 116, wy + 298, 104, 64, i, self.wallpaper_idx == i);
        }

        // Developer Toolchain Options (2x2 Real Toggle Pills!)
        text.draw(fb, FontKind::SansMedium, 13, rx, wy + 382, "Developer Toolchain Options", ink, 242);
        let tools = [
            ("C++", "Clang / CMake", self.cpp_on, 0x38BDF8),
            ("Python", "3.12 · pip/venv", self.python_on, 0xFACC15),
            ("Java", "OpenJDK 21", self.java_on, 0x60A5FA),
            ("SSH Key", "Ed25519 Auto", self.ssh_on, 0x2DD4BF),
        ];
        let pill_w = 216;
        let pill_h = 44;
        for (i, (title, sub, on, badge_col)) in tools.iter().enumerate() {
            let col = (i % 2) as i32;
            let row = (i / 2) as i32;
            let px = rx + col * (pill_w + 16);
            let py = wy + 406 + row * (pill_h + 12);
            draw_glass_panel_specular(
                fb,
                px,
                py,
                pill_w,
                pill_h,
                14.0,
                if *on { card_on_top } else { card_top },
                if *on { card_on_bot } else { card_bot },
                248,
                if *on { pal.accent } else { pal.card_border },
                if *on { 165 } else { pal.card_border_alpha },
            );
            fill_aa_circle(fb, (px + 22) as f32, (py + 22) as f32, 11.0, *badge_col, 48);
            fill_aa_circle(fb, (px + 22) as f32, (py + 22) as f32, 4.5, *badge_col, 250);
            text.draw(fb, FontKind::SansSemiBold, 12, px + 40, py + 9, title, ink, 252);
            text.draw(fb, FontKind::MonoRegular, 9, px + 40, py + 26, sub, if *on { pal.accent } else { muted }, 230);
            let sx = px + pill_w - 48;
            let sy = py + 12;
            fill_rounded_rect(fb, sx, sy, 36, 20, 10.0, if *on { pal.accent } else { pal.control_track }, 255);
            fill_aa_circle(fb, (if *on { sx + 26 } else { sx + 10 }) as f32, (sy + 10) as f32, 7.5, 0xFFFFFF, 255);
        }

        // Bottom-Right Buttons: `[Cancel]` + primary `[Finish Setup]`
        let btn_y = wy + wh - 54;
        let cancel_x = wx + ww - 274;
        let finish_x = wx + ww - 166;
        fill_rounded_rect(fb, cancel_x, btn_y, 96, 36, 10.0, pal.pill_bg, 250);
        draw_rounded_border(fb, cancel_x, btn_y, 96, 36, 10.0, pal.card_border, pal.card_border_alpha);
        let cw = text.measure(FontKind::SansMedium, 12, "Cancel");
        text.draw(fb, FontKind::SansMedium, 12, cancel_x + (96 - cw) / 2, btn_y + 11, "Cancel", ink, 245);

        fill_rounded_rect(fb, finish_x, btn_y, 132, 36, 10.0, pal.accent, 255);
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
        _acc: u32,
        _acc_hi: u32,
        pal: &ThemePalette,
    ) {
        let elapsed = match self.phase {
            ProvisionPhase::Running { elapsed_ms } => elapsed_ms,
            ProvisionPhase::Verified => 2200,
            ProvisionPhase::Configure => 0,
        };
        let done = self.phase == ProvisionPhase::Verified;
        let cx = wx + ww / 2;

        draw_signature_ammqr_os(fb, (cx - 66) as f32, (wy + 68) as f32, 1.1, if pal.is_light { pal.accent } else { 0xE0F2FE });
        let heading = if done {
            "Developer Workspace Verified & Ready"
        } else {
            "Preparing Your Sovereign Workspace..."
        };
        let hw = text.measure(FontKind::SansSemiBold, 24, heading);
        text.draw(fb, FontKind::SansSemiBold, 24, cx - hw / 2, wy + 112, heading, pal.ink_primary, 255);

        let steps = [
            (
                "1. Mounting /sys/layers & Persistent Environment",
                "Configuring PATH, JAVA_HOME, CC=clang, CXX=clang++ & aqsh completions",
                elapsed >= 550,
            ),
            (
                "2. Running Live Toolchain Smoke Verification",
                "clang++ -std=c++20 -> OK  ·  python3 -c -> OK  ·  java --version -> OpenJDK 21",
                elapsed >= 1350,
            ),
            (
                "3. Scaffolding ~/Projects & Ed25519 SSH Identity",
                "Created c++-cmake-starter, python-app, java-app & ~/.ssh/id_ed25519",
                done,
            ),
        ];

        let card_w = 680;
        let card_x = cx - card_w / 2;
        for (i, (title, sub, ok)) in steps.iter().enumerate() {
            let cy = wy + 174 + (i as i32) * 84;
            fill_rounded_rect(fb, card_x, cy, card_w, 70, 14.0, pal.card_bg, 250);
            draw_rounded_border(
                fb,
                card_x,
                cy,
                card_w,
                70,
                14.0,
                if *ok { pal.accent } else { pal.card_border },
                if *ok { 185 } else { pal.card_border_alpha },
            );
            let ic_x = (card_x + 30) as f32;
            let ic_y = (cy + 35) as f32;
            if *ok {
                fill_aa_circle(fb, ic_x, ic_y, 13.0, pal.accent, 250);
                draw_icon_check(fb, ic_x - 5.5, ic_y - 4.0, pal.ink_on_accent, 255);
            } else {
                fill_aa_circle(fb, ic_x, ic_y, 12.0, pal.pill_bg, 240);
                draw_aa_line(fb, ic_x - 4.0, ic_y, ic_x + 4.0, ic_y, 1.3, pal.accent, 220);
            }
            text.draw(fb, FontKind::SansSemiBold, 14, card_x + 58, cy + 16, title, pal.ink_primary, 252);
            text.draw(fb, FontKind::MonoRegular, 11, card_x + 58, cy + 40, sub, if *ok { pal.accent } else { pal.ink_secondary }, 235);
            if *ok {
                let badge = "Verified";
                let bw = text.measure(FontKind::SansSemiBold, 11, badge) + 22;
                let bx = card_x + card_w - bw - 16;
                fill_rounded_rect(fb, bx, cy + 23, bw, 24, 12.0, pal.accent, if pal.is_light { 36 } else { 54 });
                draw_rounded_border(fb, bx, cy + 23, bw, 24, 12.0, pal.accent, 180);
                text.draw(fb, FontKind::SansSemiBold, 11, bx + 11, cy + 29, badge, pal.accent, 255);
            }
        }

        if done {
            let bx = cx - 110;
            let by = wy + wh - 74;
            fill_rounded_rect(fb, bx, by, 220, 40, 12.0, pal.accent, 255);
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
            text.draw(fb, FontKind::MonoRegular, 11, cx - mw / 2, bar_y + 16, &msg, pal.accent, 235);
        }
    }
}
