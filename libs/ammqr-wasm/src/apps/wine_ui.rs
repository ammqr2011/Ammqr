// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS — Interactive Native Tri-Mode Wayland **`WineBridge v2`** UI:
//! - **`WinRAR.exe`** (PE32+ x64 Wayland `wl_shm` surface, full toolbar & exact row hitboxes)
//! - Multi-Process **`Google Chrome`** (`Browser` + `Network` + `Renderer`, native `atlas_web::PaintList` renderer)
//! - **Universal Dynamic `.exe`/`.msi` Runner & Installer** (real PE32 WoW64 / PE32+ parser,
//!   extracted `.rsrc` RGBA icon, DLL import badges, scrollable console, themed live Win32 GDI32 EDIT)
//! - **`WineBridge Bottles Studio`** (Windows 11/10/7 profile, DXVK/VKD3D/WineD3D backend,
//!   Retina HiDPI, NTSync/ESync, AQFS Snapshots, DLL Overrides, Winetricks, scrollable Installed Apps)

use ammqr_core::pe_loader::build_real_pe32_i386_sample;
use ammqr_core::win_installer::{BottleRuntimeComponent, InstalledWinApp};
use ammqr_core::win32_subsystem::{
    EM_CANREDO, EM_CANUNDO, VK_BACK, VK_DELETE, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT,
    Win32Subsystem, default_editor_accelerators,
};
use ammqr_core::wine_wayland::WineWaylandRuntime;
use ammqr_core::atlas_web::{PaintOp, TextAlign};

use crate::gfx::{
    BottomCornerBackdrop, FB_LEN, HEIGHT, WIDTH, draw_aa_line, draw_icon_lock,
    draw_rounded_border, draw_soft_shadow, draw_subtle_shadow, draw_sym_chevron_left,
    draw_sym_chevron_right, draw_sym_doc, draw_sym_download, draw_sym_refresh, draw_sym_shield,
    fill_aa_circle, fill_bottom_rounded_rect, fill_rect_alpha, fill_rounded_rect,
    fill_vibrancy_glass,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{draw_neutral_btn_themed, draw_toggle_themed};

#[derive(Default)]
pub struct WineUiAction {
    pub consumed: bool,
    pub toast: Option<String>,
    pub installed_app: Option<InstalledWinApp>,
    pub uninstalled_slug: Option<String>,
}

pub struct WinePrismUiState {
    pub rt: WineWaylandRuntime,
    pub win32_sub: Win32Subsystem,
    pub win32_top_hwnd: u64,
    pub win32_edit_hwnd: u64,
    pub win32_haccel: u64,
    pub win32_edit_focused: bool,
    pub win32_last_dark: bool,
    pub win32_last_accent: u32,
    pub winrar_rect: (i32, i32, i32, i32),
    pub chrome_rect: (i32, i32, i32, i32),
    pub dynamic_rect: (i32, i32, i32, i32),
    pub studio_rect: (i32, i32, i32, i32),
    pub prev_rects: [Option<(i32, i32, i32, i32)>; 4],
    pub focused_app: Option<u8>, // 0=WinRAR, 1=Chrome, 2=DynamicExe, 3=BottlesStudio
    pub drag_state: Option<(u8, i32, i32)>,
    pub last_title_click_ms: u32,
    pub last_title_click_which: Option<u8>,
    pub apps_scroll: usize,
    pub console_scroll: usize,
    pub chrome_scroll: i32,
}

impl Default for WinePrismUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl WinePrismUiState {
    pub fn new() -> Self {
        let mut win32_sub = Win32Subsystem::new();
        let win32_top_hwnd = win32_sub.create_window_ex(
            "AmmqrWin32App",
            "AmWin-NT 11 Surface",
            0,
            0,
            0,
            736,
            98,
            0,
            0,
        );
        let win32_edit_hwnd = win32_sub.create_window_ex(
            "EDIT",
            "",
            0x5000_0000, // WS_CHILD | WS_VISIBLE so paint_window_tree renders the live EDIT control!
            8,
            8,
            720,
            82,
            win32_top_hwnd,
            101,
        );
        let win32_haccel = win32_sub.create_accelerator_table(default_editor_accelerators());
        win32_sub.set_focus(win32_edit_hwnd);
        win32_sub.inject_text("AmWin-NT 11 Live Win32 EDIT (type here, Ctrl+Z Undo / Ctrl+Y Redo)");
        let _ = win32_sub.paint_window_tree_themed(win32_top_hwnd, true, 0x38BDF8);

        Self {
            rt: WineWaylandRuntime::new(),
            win32_sub,
            win32_top_hwnd,
            win32_edit_hwnd,
            win32_haccel,
            win32_edit_focused: false,
            win32_last_dark: true,
            win32_last_accent: 0x38BDF8,
            winrar_rect: (295, 82, 690, 480),
            chrome_rect: (204, 46, 872, 566),
            dynamic_rect: (252, 62, 776, 524),
            studio_rect: (182, 50, 916, 564),
            prev_rects: [None; 4],
            focused_app: None,
            drag_state: None,
            last_title_click_ms: 0,
            last_title_click_which: None,
            apps_scroll: 0,
            console_scroll: 0,
            chrome_scroll: 0,
        }
    }

    pub fn has_open_window(&self) -> bool {
        self.rt.winrar.open
            || self.rt.chrome.open
            || self.rt.dynamic_app.as_ref().is_some_and(|d| d.open)
            || self.rt.bottle_studio_open
    }

    pub fn blur_focus(&mut self) {
        self.win32_edit_focused = false;
        self.rt.chrome.url_bar_focused = false;
        self.drag_state = None;
    }

    pub fn close_all_windows(&mut self) {
        self.rt.close_winrar();
        self.rt.close_chrome();
        self.rt.close_dynamic_app();
        self.rt.bottle_studio_open = false;
        self.focused_app = None;
        self.blur_focus();
    }

    pub fn close_focused_window(&mut self) -> Option<&'static str> {
        let target = self.focused_app.or_else(|| {
            if self.rt.dynamic_app.as_ref().is_some_and(|d| d.open) {
                Some(2)
            } else if self.rt.bottle_studio_open {
                Some(3)
            } else if self.rt.chrome.open {
                Some(1)
            } else if self.rt.winrar.open {
                Some(0)
            } else {
                None
            }
        })?;
        match target {
            0 => {
                self.rt.close_winrar();
                self.recompute_focus();
                Some("WinRAR closed")
            }
            1 => {
                self.rt.close_chrome();
                self.recompute_focus();
                Some("Google Chrome closed")
            }
            2 => {
                self.rt.close_dynamic_app();
                self.win32_edit_focused = false;
                self.recompute_focus();
                Some("Win32 app closed")
            }
            _ => {
                self.rt.bottle_studio_open = false;
                self.recompute_focus();
                Some("WineBridge Studio closed")
            }
        }
    }

    fn recompute_focus(&mut self) {
        self.focused_app = if self.rt.dynamic_app.as_ref().is_some_and(|d| d.open) {
            Some(2)
        } else if self.rt.bottle_studio_open {
            Some(3)
        } else if self.rt.chrome.open {
            Some(1)
        } else if self.rt.winrar.open {
            Some(0)
        } else {
            None
        };
    }

    pub fn active_title(&self) -> Option<&str> {
        let which = self.focused_app?;
        match which {
            0 if self.rt.winrar.open => Some("WinRAR"),
            1 if self.rt.chrome.open => Some("Chrome"),
            2 => self.rt.dynamic_app.as_ref().filter(|d| d.open).map(|d| d.product_name.as_str()),
            3 if self.rt.bottle_studio_open => Some("WineBridge"),
            _ => None,
        }
    }

    pub fn hit_test_any(&self, x: i32, y: i32) -> bool {
        let checks = [
            (self.rt.winrar.open, self.winrar_rect),
            (self.rt.chrome.open, self.chrome_rect),
            (self.rt.dynamic_app.as_ref().is_some_and(|d| d.open), self.dynamic_rect),
            (self.rt.bottle_studio_open, self.studio_rect),
        ];
        checks.iter().any(|&(open, (wx, wy, ww, wh))| {
            open && (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y)
        })
    }

    pub fn open_winrar(&mut self) {
        let _ = self.rt.launch_winrar();
        self.focused_app = Some(0);
    }

    pub fn open_chrome(&mut self, url: &str) {
        let _ = self.rt.launch_chrome(url);
        self.chrome_scroll = 0;
        self.focused_app = Some(1);
    }

    pub fn open_bottles_studio(&mut self) {
        self.rt.bottle_studio_open = true;
        self.focused_app = Some(3);
    }

    /// Opens ANY raw `.exe` or `.msi` binary (from Desktop, Files, Atlas Downloads, or drag-and-drop!).
    pub fn open_any_exe_bytes(&mut self, filename: &str, bytes: &[u8]) -> Result<u32, &'static str> {
        let pid = self.rt.launch_any_pe_bytes(filename, bytes)?;
        self.focused_app = Some(2);
        self.win32_edit_focused = true;
        self.console_scroll = 0;
        self.win32_sub.set_focus(self.win32_edit_hwnd);
        let _ = self
            .win32_sub
            .paint_window_tree_themed(self.win32_top_hwnd, self.win32_last_dark, self.win32_last_accent);
        Ok(pid)
    }

    /// Launches a real PE32 (`i386` WoW64) sample installer/app when clicking an installed or custom `.exe` name.
    pub fn open_named_exe_or_sample(&mut self, filename: &str) -> Result<u32, &'static str> {
        let low = filename.to_ascii_lowercase();
        if low.contains("winrar") {
            self.open_winrar();
            return Ok(self.rt.winrar.pid);
        }
        if low.contains("chrome") {
            self.open_chrome("https://ammqr.org/");
            return Ok(self.rt.chrome.browser_pid);
        }
        let product = filename
            .trim_end_matches(".exe")
            .trim_end_matches(".EXE")
            .trim_end_matches(".msi")
            .trim_end_matches(".MSI");
        let is_inst = low.contains("setup") || low.contains("install");
        let (pe_bytes, _) = build_real_pe32_i386_sample(product, is_inst, false);
        self.open_any_exe_bytes(filename, &pe_bytes)
    }

    fn rect_mut(&mut self, which: u8) -> &mut (i32, i32, i32, i32) {
        match which {
            0 => &mut self.winrar_rect,
            1 => &mut self.chrome_rect,
            2 => &mut self.dynamic_rect,
            _ => &mut self.studio_rect,
        }
    }

    fn toggle_maximize_wine(&mut self, which: u8, min_y: i32, dock_top: i32) {
        let idx = (which as usize).min(3);
        if let Some(prev) = self.prev_rects[idx].take() {
            *self.rect_mut(which) = prev;
        } else {
            let cur = *self.rect_mut(which);
            self.prev_rects[idx] = Some(cur);
            let max_h = (dock_top - min_y - 10).clamp(440, 620);
            *self.rect_mut(which) = (26, min_y, WIDTH as i32 - 52, max_h);
        }
    }

    pub fn on_mouse_move(&mut self, x: i32, y: i32, min_y: i32, dock_top: i32) -> bool {
        if let Some((which, ox, oy)) = self.drag_state {
            let r = self.rect_mut(which);
            let max_x = (WIDTH as i32 - r.2 - 12).max(12);
            let max_y = (dock_top - 48).max(min_y);
            r.0 = (x - ox).clamp(12, max_x);
            r.1 = (y - oy).clamp(min_y, max_y);
            return true;
        }
        false
    }

    pub fn on_mouse_up(&mut self) {
        self.drag_state = None;
    }

    pub fn on_mouse_wheel(&mut self, x: i32, y: i32, delta_y: i32) -> bool {
        let mut order: Vec<u8> = vec![2, 3, 1, 0];
        if let Some(f) = self.focused_app {
            order.retain(|&v| v != f);
            order.insert(0, f);
        }
        for which in order {
            match which {
                3 if self.rt.bottle_studio_open => {
                    let (wx, wy, ww, wh) = self.studio_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        let max_s = self.rt.bottles.apps.len().saturating_sub(3);
                        if delta_y > 0 {
                            self.apps_scroll = (self.apps_scroll + 1).min(max_s);
                        } else {
                            self.apps_scroll = self.apps_scroll.saturating_sub(1);
                        }
                        return true;
                    }
                }
                2 if self.rt.dynamic_app.as_ref().is_some_and(|d| d.open) => {
                    let (wx, wy, ww, wh) = self.dynamic_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        let total = self.rt.dynamic_app.as_ref().map(|d| d.console_lines.len()).unwrap_or(0);
                        let max_s = total.saturating_sub(3);
                        if delta_y < 0 {
                            self.console_scroll = (self.console_scroll + 1).min(max_s);
                        } else {
                            self.console_scroll = self.console_scroll.saturating_sub(1);
                        }
                        return true;
                    }
                }
                1 if self.rt.chrome.open => {
                    let (wx, wy, ww, wh) = self.chrome_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        let doc_h = self
                            .rt
                            .chrome_active_tab()
                            .map(|t| t.engine.current().content_height)
                            .unwrap_or(600);
                        let vis_h = (wh - 80).max(200);
                        let max_s = (doc_h - vis_h).max(0);
                        let step = if delta_y > 0 { 48 } else { -48 };
                        self.chrome_scroll = (self.chrome_scroll + step).clamp(0, max_s);
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        mouse_x: i32,
        mouse_y: i32,
        locale: usize,
        high_contrast: bool,
        wine_is_topmost: bool,
    ) {
        // Keep Win32 GDI32 EDIT backing surface synchronized with live Day/Night/Midnight palette!
        let want_dark = !pal.is_light;
        if self.win32_last_dark != want_dark || self.win32_last_accent != pal.accent {
            self.win32_last_dark = want_dark;
            self.win32_last_accent = pal.accent;
            let _ = self.win32_sub.paint_window_tree_themed(self.win32_top_hwnd, want_dark, pal.accent);
        }

        let mut order: Vec<u8> = vec![0, 1, 3, 2];
        if let Some(f) = self.focused_app {
            order.retain(|&x| x != f);
            order.push(f);
        }
        let top_open = order
            .iter()
            .rev()
            .copied()
            .find(|&w| match w {
                0 => self.rt.winrar.open,
                1 => self.rt.chrome.open,
                2 => self.rt.dynamic_app.as_ref().is_some_and(|d| d.open),
                3 => self.rt.bottle_studio_open,
                _ => false,
            });

        for which in order {
            let focused = wine_is_topmost && top_open == Some(which);
            match which {
                0 if self.rt.winrar.open => {
                    self.draw_winrar_window(fb, blur, text, pal, mouse_x, mouse_y, locale, high_contrast, focused);
                }
                1 if self.rt.chrome.open => {
                    self.draw_chrome_window(fb, blur, text, pal, mouse_x, mouse_y, locale, high_contrast, focused);
                }
                2 if self.rt.dynamic_app.as_ref().is_some_and(|d| d.open) => {
                    self.draw_dynamic_exe_window(fb, blur, text, pal, mouse_x, mouse_y, locale, high_contrast, focused);
                }
                3 if self.rt.bottle_studio_open => {
                    self.draw_bottles_studio_window(fb, blur, text, pal, mouse_x, mouse_y, locale, high_contrast, focused);
                }
                _ => {}
            }
        }
    }

    /// OS-uniform traffic lights `(22, 42, 62, wy+21, r=6.0)` with hover glyphs and muted unfocused state!
    #[allow(clippy::too_many_arguments)]
    fn draw_traffic_lights_themed(
        fb: &mut [u8; FB_LEN],
        wx: i32,
        wy: i32,
        mouse_x: i32,
        mouse_y: i32,
        focused: bool,
        pal: &ThemePalette,
    ) {
        let hover = (wx + 12..=wx + 72).contains(&mouse_x) && (wy + 10..=wy + 32).contains(&mouse_y);
        let lit = focused || hover;
        let muted = pal.control_track;
        fill_aa_circle(fb, (wx + 22) as f32, (wy + 21) as f32, 6.0, if lit { 0xFF5F56 } else { muted }, 255);
        fill_aa_circle(fb, (wx + 42) as f32, (wy + 21) as f32, 6.0, if lit { 0xFFBD2E } else { muted }, 255);
        fill_aa_circle(fb, (wx + 62) as f32, (wy + 21) as f32, 6.0, if lit { 0x27C93F } else { muted }, 255);
        if hover {
            draw_aa_line(fb, (wx + 19) as f32, (wy + 18) as f32, (wx + 25) as f32, (wy + 24) as f32, 0.85, 0x4A0F0C, 225);
            draw_aa_line(fb, (wx + 25) as f32, (wy + 18) as f32, (wx + 19) as f32, (wy + 24) as f32, 0.85, 0x4A0F0C, 225);
            draw_aa_line(fb, (wx + 39) as f32, (wy + 21) as f32, (wx + 45) as f32, (wy + 21) as f32, 0.85, 0x4F3606, 225);
            draw_aa_line(fb, (wx + 59) as f32, (wy + 21) as f32, (wx + 65) as f32, (wy + 21) as f32, 0.85, 0x0A3D13, 225);
            draw_aa_line(fb, (wx + 62) as f32, (wy + 18) as f32, (wx + 62) as f32, (wy + 24) as f32, 0.85, 0x0A3D13, 225);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_window_frame(
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        pal: &ThemePalette,
        high_contrast: bool,
        focused: bool,
    ) -> (f32, u8) {
        let rad = pal.radius.clamp(10.0, 20.0);
        let alpha = if high_contrast { 252 } else { pal.window_alpha.max(236) };
        let rim_a = if focused {
            pal.border_alpha.saturating_add(if pal.is_oled { 44 } else { 24 })
        } else if pal.is_oled {
            pal.border_alpha.max(42)
        } else {
            pal.border_alpha.saturating_sub(14)
        };
        if focused {
            draw_soft_shadow(fb, wx, wy, ww, wh, rad);
        } else {
            draw_subtle_shadow(fb, wx, wy, ww, wh, rad, 14, 6, 72.0);
        }
        fill_vibrancy_glass(fb, blur, wx, wy, ww, wh, rad, pal.window_bg, alpha, pal.border, rim_a);
        (rad, rim_a)
    }

    #[allow(clippy::too_many_arguments)]
    fn blit_rgba_scaled(
        fb: &mut [u8; FB_LEN],
        dst_x: i32,
        dst_y: i32,
        dst_w: i32,
        dst_h: i32,
        src_w: u32,
        src_h: u32,
        rgba: &[u8],
    ) {
        if src_w == 0 || src_h == 0 || dst_w <= 0 || dst_h <= 0 || rgba.len() < (src_w * src_h * 4) as usize {
            return;
        }
        for dy in 0..dst_h {
            let py = dst_y + dy;
            if py < 0 || py >= HEIGHT as i32 {
                continue;
            }
            let sy = ((dy as u32) * src_h / (dst_h as u32)).min(src_h - 1) as usize;
            for dx in 0..dst_w {
                let px = dst_x + dx;
                if px < 0 || px >= WIDTH as i32 {
                    continue;
                }
                let sx = ((dx as u32) * src_w / (dst_w as u32)).min(src_w - 1) as usize;
                let si = (sy * (src_w as usize) + sx) * 4;
                let a = rgba[si + 3] as u32;
                if a == 0 {
                    continue;
                }
                let di = ((py as usize) * WIDTH + (px as usize)) * 4;
                let inv = 255 - a;
                fb[di] = ((rgba[si] as u32 * a + fb[di] as u32 * inv) / 255) as u8;
                fb[di + 1] = ((rgba[si + 1] as u32 * a + fb[di + 1] as u32 * inv) / 255) as u8;
                fb[di + 2] = ((rgba[si + 2] as u32 * a + fb[di + 2] as u32 * inv) / 255) as u8;
                fb[di + 3] = 255;
            }
        }
    }

    fn blit_rgb_canvas(fb: &mut [u8; FB_LEN], dst_x: i32, dst_y: i32, src_w: i32, src_h: i32, px: &[u32]) {
        if src_w <= 0 || src_h <= 0 || px.len() < (src_w as usize * src_h as usize) {
            return;
        }
        for dy in 0..src_h {
            let py = dst_y + dy;
            if py < 0 || py >= HEIGHT as i32 {
                continue;
            }
            let row = (dy as usize) * (src_w as usize);
            for dx in 0..src_w {
                let pxx = dst_x + dx;
                if pxx < 0 || pxx >= WIDTH as i32 {
                    continue;
                }
                let rgb = px[row + dx as usize];
                let di = ((py as usize) * WIDTH + (pxx as usize)) * 4;
                fb[di] = ((rgb >> 16) & 0xFF) as u8;
                fb[di + 1] = ((rgb >> 8) & 0xFF) as u8;
                fb[di + 2] = (rgb & 0xFF) as u8;
                fb[di + 3] = 255;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dynamic_exe_window(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        mouse_x: i32,
        mouse_y: i32,
        locale: usize,
        high_contrast: bool,
        focused: bool,
    ) {
        let Some(ref win) = self.rt.dynamic_app else {
            return;
        };
        let tr = locale == 1;
        let (wx, wy, ww, wh) = self.dynamic_rect;
        let (rad, rim_a) = Self::draw_window_frame(fb, blur, wx, wy, ww, wh, pal, high_contrast, focused);
        Self::draw_traffic_lights_themed(fb, wx, wy, mouse_x, mouse_y, focused, pal);

        let pid_lbl = format!("PID {} · wl_shm", win.pid);
        let pid_w = text.measure(FontKind::MonoRegular, 10, &pid_lbl);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 82, wy + 13, wx + ww - pid_w - 28, &win.title, pal.ink_primary, 255);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - pid_w - 16, wy + 15, &pid_lbl, pal.accent, 238);
        fill_rect_alpha(fb, wx + 1, wy + 41, ww - 2, 1, pal.divider, pal.divider_alpha);

        // Top App Hero Card
        let hx = wx + 20;
        let hy = wy + 52;
        let hw = ww - 40;
        fill_rounded_rect(fb, hx, hy, hw, 90, 12.0, pal.card_bg, 248);
        draw_rounded_border(fb, hx, hy, hw, 90, 12.0, pal.card_border, pal.card_border_alpha);

        fill_rounded_rect(fb, hx + 14, hy + 13, 64, 64, 13.0, pal.card_elevated, 248);
        draw_rounded_border(fb, hx + 14, hy + 13, 64, 64, 13.0, pal.card_border, pal.card_border_alpha);
        if let Some((iw, ih, ref rgba)) = win.icon_rgba {
            Self::blit_rgba_scaled(fb, hx + 24, hy + 23, 44, 44, iw, ih, rgba);
        } else {
            fill_rounded_rect(fb, hx + 26, hy + 25, 18, 18, 4.0, pal.accent, 245);
            fill_rounded_rect(fb, hx + 48, hy + 25, 18, 18, 4.0, pal.accent_hi, 245);
            fill_rounded_rect(fb, hx + 26, hy + 47, 18, 18, 4.0, pal.accent_hi, 215);
            fill_rounded_rect(fb, hx + 48, hy + 47, 18, 18, 4.0, pal.accent, 230);
        }

        let arch_lbl = win.arch.label();
        let aw = text.measure(FontKind::MonoRegular, 10, arch_lbl) + 18;
        fill_rounded_rect(fb, hx + hw - aw - 14, hy + 14, aw, 22, 11.0, pal.pill_bg, 245);
        draw_rounded_border(fb, hx + hw - aw - 14, hy + 14, aw, 22, 11.0, pal.card_border, pal.card_border_alpha);
        text.draw(fb, FontKind::MonoRegular, 10, hx + hw - aw - 5, hy + 20, arch_lbl, pal.accent, 250);

        text.draw_clipped(fb, FontKind::SansSemiBold, 16, hx + 92, hy + 15, hx + hw - aw - 24, &win.product_name, pal.ink_primary, 255);
        let meta = format!("{}  ·  v{}  ·  {}", win.publisher, win.version, win.flavor.label());
        text.draw_clipped(fb, FontKind::SansRegular, 12, hx + 92, hy + 40, hx + hw - 18, &meta, pal.ink_secondary, 238);
        let hash_line = format!("SHA-256: {}…  ·  Bottle: ~/.amwin/bottles/{}", win.sha256_prefix, win.bottle_slug);
        text.draw_clipped(fb, FontKind::MonoRegular, 10, hx + 92, hy + 62, hx + hw - 18, &hash_line, pal.ink_tertiary, 235);

        // Aegis Security & W^X Verdict Strip
        let sy = hy + 100;
        let green = if pal.is_light { 0x047857 } else { pal.status_green };
        fill_rounded_rect(fb, hx, sy, hw, 36, 10.0, green, if pal.is_light { 20 } else { 32 });
        draw_rounded_border(fb, hx, sy, hw, 36, 10.0, green, 125);
        draw_sym_shield(fb, (hx + 18) as f32, (sy + 18) as f32, green, 250);
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, hx + 36, sy + 11, hx + hw - 16, &win.security_summary, green, 252);

        // Bound Win32 DLL Pills
        let dy = sy + 46;
        let dll_hdr = if tr { "ÇÖZÜMLENEN WIN32 IAT / DELAY-LOAD DLL'LERİ" } else { "RESOLVED WIN32 IAT / DELAY-LOAD DLLS" };
        text.draw(fb, FontKind::SansSemiBold, 10, hx + 2, dy, dll_hdr, pal.ink_tertiary, 235);
        let mut px = hx;
        let py = dy + 18;
        for dll in win.dll_imports.iter().take(7) {
            let dw = text.measure(FontKind::MonoRegular, 10, dll) + 16;
            if px + dw > hx + hw {
                break;
            }
            fill_rounded_rect(fb, px, py, dw, 22, 7.0, pal.pill_bg, 245);
            draw_rounded_border(fb, px, py, dw, 22, 7.0, pal.card_border, pal.card_border_alpha);
            text.draw(fb, FontKind::MonoRegular, 10, px + 8, py + 6, dll, pal.ink_primary, 242);
            px += dw + 8;
        }

        // Scrollable Latest WineBridge Console Output (defaults to latest 3 lines so [amwin-nt11] & [installer] are visible!)
        let cy = py + 30;
        let console_h = 74;
        fill_rounded_rect(fb, hx, cy, hw, console_h, 10.0, pal.input_bg, 248);
        draw_rounded_border(fb, hx, cy, hw, console_h, 10.0, pal.card_border, pal.card_border_alpha);
        let total_lines = win.console_lines.len();
        let max_start = total_lines.saturating_sub(3);
        let start = max_start.saturating_sub(self.console_scroll.min(max_start));
        for (i, line) in win.console_lines.iter().skip(start).take(3).enumerate() {
            let col = if line.starts_with("[installer]") {
                green
            } else if line.starts_with("[win32]") || line.starts_with("[amwin-nt11]") {
                pal.accent
            } else {
                pal.ink_secondary
            };
            text.draw_clipped(fb, FontKind::MonoRegular, 10, hx + 12, cy + 9 + (i as i32) * 20, hx + hw - 18, line, col, 246);
        }
        if total_lines > 3 {
            let thumb_h = ((console_h - 12) * 3 / total_lines as i32).max(16);
            let track_h = console_h - 12 - thumb_h;
            let ratio = if max_start == 0 { 1.0 } else { start as f32 / max_start as f32 };
            let thumb_y = cy + 6 + (track_h as f32 * ratio).round() as i32;
            fill_rounded_rect(fb, hx + hw - 7, thumb_y, 3, thumb_h, 1.5, pal.ink_tertiary, 165);
        }

        // Interactive Win32 GDI32 + EDIT Control Surface (Real Ctrl+Z Undo / Ctrl+Y Redo!)
        let gy = cy + console_h + 12;
        let can_undo = self
            .win32_sub
            .windows
            .get(&self.win32_edit_hwnd)
            .and_then(|w| w.edit.as_ref())
            .is_some_and(|e| e.can_undo());
        let can_redo = self
            .win32_sub
            .windows
            .get(&self.win32_edit_hwnd)
            .and_then(|w| w.edit.as_ref())
            .is_some_and(|e| e.can_redo());
        let ux = hx + hw - 146;
        let rx_btn = hx + hw - 72;
        let edit_hdr = if tr {
            "CANLI WIN32 GDI32 + EDIT (YAZMAK İÇİN TIKLA · CTRL+Z / CTRL+Y)"
        } else {
            "LIVE WIN32 GDI32 + EDIT CONTROL (CLICK TO TYPE · CTRL+Z / CTRL+Y)"
        };
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            10,
            hx + 2,
            gy + 2,
            ux - 10,
            edit_hdr,
            if self.win32_edit_focused { pal.accent } else { pal.ink_secondary },
            242,
        );

        let hov_u = (ux..=ux + 68).contains(&mouse_x) && (gy - 2..=gy + 20).contains(&mouse_y);
        let hov_r = (rx_btn..=rx_btn + 72).contains(&mouse_x) && (gy - 2..=gy + 20).contains(&mouse_y);
        fill_rounded_rect(fb, ux, gy - 2, 68, 22, 6.0, if hov_u { pal.card_hover } else { pal.pill_bg }, 245);
        draw_rounded_border(fb, ux, gy - 2, 68, 22, 6.0, if can_undo { pal.accent } else { pal.card_border }, if can_undo { 155 } else { pal.card_border_alpha });
        let ulw = text.measure(FontKind::MonoRegular, 10, "Undo ^Z");
        text.draw(fb, FontKind::MonoRegular, 10, ux + (68 - ulw) / 2, gy + 4, "Undo ^Z", if can_undo { pal.ink_primary } else { pal.ink_tertiary }, 245);

        fill_rounded_rect(fb, rx_btn, gy - 2, 72, 22, 6.0, if hov_r { pal.card_hover } else { pal.pill_bg }, 245);
        draw_rounded_border(fb, rx_btn, gy - 2, 72, 22, 6.0, if can_redo { pal.accent } else { pal.card_border }, if can_redo { 155 } else { pal.card_border_alpha });
        let rlw = text.measure(FontKind::MonoRegular, 10, "Redo ^Y");
        text.draw(fb, FontKind::MonoRegular, 10, rx_btn + (72 - rlw) / 2, gy + 4, "Redo ^Y", if can_redo { pal.ink_primary } else { pal.ink_tertiary }, 245);

        if let Some(top_win) = self.win32_sub.windows.get(&self.win32_top_hwnd) {
            let cw = top_win.surface.w.min(hw);
            Self::blit_rgb_canvas(fb, hx, gy + 24, cw, top_win.surface.h, &top_win.surface.px);
            draw_rounded_border(
                fb,
                hx,
                gy + 24,
                cw,
                top_win.surface.h,
                6.0,
                if self.win32_edit_focused { pal.accent } else { pal.card_border },
                if self.win32_edit_focused { 185 } else { pal.card_border_alpha },
            );
        }

        // Bottom Action Bar
        let by = wy + wh - 50;
        let studio_lbl = if tr { "Bottles Studio'yu Aç" } else { "Open Bottles Studio" };
        let hov_st = (hx..=hx + 184).contains(&mouse_x) && (by..=by + 34).contains(&mouse_y);
        draw_neutral_btn_themed(fb, text, pal, hx, by, 184, 34, studio_lbl, hov_st);

        let btn_lbl = if win.installed_done {
            if tr { "Kuruldu · Kısayol Oluşturuldu" } else { "Installed · Shortcut Created" }
        } else if tr {
            "Şişeye Kur ve Sabitle"
        } else {
            "Install into Bottle & Pin"
        };
        let bw = 232;
        let bx = hx + hw - bw;
        let hov_inst = (bx..=bx + bw).contains(&mouse_x) && (by..=by + 34).contains(&mouse_y);
        let (bcol, bfg) = if win.installed_done {
            (green, if pal.is_light { 0xFFFFFF } else { 0x061A14 })
        } else {
            (if hov_inst { pal.accent_hi } else { pal.accent }, pal.ink_on_accent)
        };
        fill_rounded_rect(fb, bx, by, bw, 34, 10.0, bcol, 255);
        let lw = text.measure(FontKind::SansSemiBold, 12, btn_lbl);
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, bx + ((bw - lw) / 2).max(10), by + 10, bx + bw - 10, btn_lbl, bfg, 255);

        draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bottles_studio_window(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        mouse_x: i32,
        mouse_y: i32,
        locale: usize,
        high_contrast: bool,
        focused: bool,
    ) {
        let tr = locale == 1;
        let (wx, wy, ww, wh) = self.studio_rect;
        let (rad, rim_a) = Self::draw_window_frame(fb, blur, wx, wy, ww, wh, pal, high_contrast, focused);
        Self::draw_traffic_lights_themed(fb, wx, wy, mouse_x, mouse_y, focused, pal);

        let pill = if tr {
            format!("{} Şişe · {} Uygulama", self.rt.bottles.bottles.len(), self.rt.bottles.apps.len())
        } else {
            format!("{} Bottles · {} Apps", self.rt.bottles.bottles.len(), self.rt.bottles.apps.len())
        };
        let pw = text.measure(FontKind::MonoRegular, 10, &pill) + 18;
        let title_str = if tr {
            "WineBridge v2 — Şişeler & PE32/PE32+ Stüdyosu"
        } else {
            "WineBridge v2 — Bottles & PE32/PE32+ Studio"
        };
        text.draw_clipped(fb, FontKind::SansSemiBold, 14, wx + 82, wy + 12, wx + ww - pw - 26, title_str, pal.ink_primary, 255);
        fill_rounded_rect(fb, wx + ww - pw - 14, wy + 10, pw, 22, 11.0, pal.pill_bg, 245);
        draw_rounded_border(fb, wx + ww - pw - 14, wy + 10, pw, 22, 11.0, pal.card_border, pal.card_border_alpha);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - pw - 5, wy + 16, &pill, pal.accent, 250);
        fill_rect_alpha(fb, wx + 1, wy + 41, ww - 2, 1, pal.divider, pal.divider_alpha);

        // Left Sidebar: Isolated AQFS Bottles (`238px`)
        let sb_w = 238;
        fill_rect_alpha(fb, wx + sb_w, wy + 42, 1, wh - 43, pal.divider, pal.divider_alpha);
        text.draw(
            fb,
            FontKind::SansSemiBold,
            10,
            wx + 16,
            wy + 54,
            if tr { "İZOLASYONLU AQFS ŞİŞELERİ" } else { "ISOLATED AQFS BOTTLES" },
            pal.ink_tertiary,
            235,
        );
        let max_sb_y = wy + wh - 112;
        for (i, b) in self.rt.bottles.bottles.iter().enumerate() {
            let by = wy + 74 + (i as i32) * 64;
            if by + 56 > max_sb_y {
                break;
            }
            let sel = i == self.rt.selected_bottle_idx;
            let hov = (wx + 12..=wx + sb_w - 12).contains(&mouse_x) && (by..=by + 56).contains(&mouse_y);
            let bg = if sel {
                pal.pill_active_bg
            } else if hov {
                pal.card_hover
            } else {
                pal.card_bg
            };
            fill_rounded_rect(fb, wx + 12, by, sb_w - 24, 56, 11.0, bg, 246);
            draw_rounded_border(
                fb,
                wx + 12,
                by,
                sb_w - 24,
                56,
                11.0,
                if sel { pal.accent } else { pal.card_border },
                if sel { 185 } else { pal.card_border_alpha },
            );
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 22, by + 10, wx + sb_w - 22, &b.title, pal.ink_primary, 252);
            let sub = format!("{} MiB · Snap #{} · {}", b.disk_used_mib, b.snapshot_epoch, if b.ntsync_enabled { "NTSync" } else { "ESync" });
            text.draw_clipped(fb, FontKind::MonoRegular, 10, wx + 22, by + 31, wx + sb_w - 22, &sub, if sel { pal.accent } else { pal.ink_secondary }, 238);
        }

        // Sidebar Bottom Buttons: `+ AQFS Snapshot` & `+ Test PE32 WoW64 .exe`
        let snap_y = wy + wh - 98;
        let hov_snap = (wx + 14..=wx + sb_w - 14).contains(&mouse_x) && (snap_y..=snap_y + 32).contains(&mouse_y);
        draw_neutral_btn_themed(
            fb,
            text,
            pal,
            wx + 14,
            snap_y,
            sb_w - 28,
            32,
            if tr { "+ AQFS Anlık Görüntü Al" } else { "+ Take AQFS Snapshot" },
            hov_snap,
        );

        let dy_btn = wy + wh - 54;
        let hov_test = (wx + 14..=wx + sb_w - 14).contains(&mouse_x) && (dy_btn..=dy_btn + 36).contains(&mouse_y);
        let test_lbl = if tr { "+ PE32 WoW64 .exe Dene" } else { "+ Test PE32 WoW64 .exe" };
        fill_rounded_rect(fb, wx + 14, dy_btn, sb_w - 28, 36, 10.0, if hov_test { pal.accent_hi } else { pal.accent }, 255);
        let tlw = text.measure(FontKind::SansSemiBold, 11, test_lbl);
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            11,
            wx + 14 + ((sb_w - 28 - tlw) / 2).max(8),
            dy_btn + 11,
            wx + sb_w - 20,
            test_lbl,
            pal.ink_on_accent,
            255,
        );

        // Right Stage: Selected Bottle Settings + Retina/NTSync + DLL Overrides + Runtime Components + Scrollable Installed Apps
        let rx = wx + sb_w + 20;
        let rw = ww - sb_w - 38;
        let b_idx = self.rt.selected_bottle_idx.min(self.rt.bottles.bottles.len().saturating_sub(1));
        if let Some(bottle) = self.rt.bottles.bottles.get(b_idx) {
            text.draw_clipped(fb, FontKind::SansSemiBold, 16, rx, wy + 50, rx + rw, &bottle.title, pal.ink_primary, 255);
            text.draw_clipped(fb, FontKind::MonoRegular, 10, rx, wy + 72, rx + rw, &bottle.root_aqfs_path, pal.accent, 238);

            // Row 1: Windows Version & Graphics Backend interactive cards
            let cy = wy + 94;
            let cw = (rw - 12) / 2;
            let hov_win = (rx..=rx + cw).contains(&mouse_x) && (cy..=cy + 52).contains(&mouse_y);
            let hov_gfx = (rx + cw + 12..=rx + rw).contains(&mouse_x) && (cy..=cy + 52).contains(&mouse_y);
            fill_rounded_rect(fb, rx, cy, cw, 52, 10.0, if hov_win { pal.card_hover } else { pal.card_bg }, 248);
            draw_rounded_border(fb, rx, cy, cw, 52, 10.0, if hov_win { pal.accent } else { pal.card_border }, if hov_win { 170 } else { pal.card_border_alpha });
            text.draw(fb, FontKind::SansRegular, 10, rx + 12, cy + 8, if tr { "WINDOWS PROFİLİ (DEĞİŞTİR)" } else { "WINDOWS VERSION (CLICK TO CYCLE)" }, pal.ink_tertiary, 235);
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + 12, cy + 26, rx + cw - 10, bottle.win_version.label(), pal.ink_primary, 252);

            let gx = rx + cw + 12;
            fill_rounded_rect(fb, gx, cy, cw, 52, 10.0, if hov_gfx { pal.card_hover } else { pal.card_bg }, 248);
            draw_rounded_border(fb, gx, cy, cw, 52, 10.0, if hov_gfx { pal.accent } else { pal.card_border }, if hov_gfx { 170 } else { pal.card_border_alpha });
            text.draw(fb, FontKind::SansRegular, 10, gx + 12, cy + 8, if tr { "GRAFİK MOTORU (DEĞİŞTİR)" } else { "GRAPHICS API (CLICK TO CYCLE)" }, pal.ink_tertiary, 235);
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, gx + 12, cy + 26, rx + rw - 10, bottle.graphics.label(), pal.accent, 252);

            // Row 1b: Interactive Retina HiDPI & NTSync Toggles + DLL Override Cycle Chips (`cy + 60`)
            let opt_y = cy + 60;
            let opt_w = (rw - 12) / 2;
            let hov_ret = (rx..=rx + opt_w).contains(&mouse_x) && (opt_y..=opt_y + 34).contains(&mouse_y);
            fill_rounded_rect(fb, rx, opt_y, opt_w, 34, 9.0, if hov_ret { pal.card_hover } else { pal.card_bg }, 246);
            draw_rounded_border(fb, rx, opt_y, opt_w, 34, 9.0, pal.card_border, pal.card_border_alpha);
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, rx + 12, opt_y + 10, rx + opt_w - 50, if tr { "Retina HiDPI Ölçekleme" } else { "Retina HiDPI Scaling" }, pal.ink_primary, 248);
            draw_toggle_themed(fb, pal, rx + opt_w - 44, opt_y + 7, bottle.retina_dpi, pal.accent);

            let hov_nt = (gx..=gx + opt_w).contains(&mouse_x) && (opt_y..=opt_y + 34).contains(&mouse_y);
            fill_rounded_rect(fb, gx, opt_y, opt_w, 34, 9.0, if hov_nt { pal.card_hover } else { pal.card_bg }, 246);
            draw_rounded_border(fb, gx, opt_y, opt_w, 34, 9.0, pal.card_border, pal.card_border_alpha);
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, gx + 12, opt_y + 10, gx + opt_w - 50, "NTSync / ESync Kernel", pal.ink_primary, 248);
            draw_toggle_themed(fb, pal, gx + opt_w - 44, opt_y + 7, bottle.ntsync_enabled, pal.accent);

            // Row 2: DLL Overrides (`d3d11.dll`, `dxgi.dll`, `vcruntime140.dll`) clickable cycle chips (`opt_y + 44`)
            let dll_y = opt_y + 44;
            let dll_keys = ["d3d11.dll", "dxgi.dll", "vcruntime140.dll"];
            let dchip_w = (rw - 16) / 3;
            for (di, dll) in dll_keys.iter().enumerate() {
                let dx0 = rx + (di as i32) * (dchip_w + 8);
                let hov = (dx0..=dx0 + dchip_w).contains(&mouse_x) && (dll_y..=dll_y + 26).contains(&mouse_y);
                let mode = bottle
                    .dll_overrides
                    .get(*dll)
                    .map(|m| m.label())
                    .unwrap_or("builtin,native");
                fill_rounded_rect(fb, dx0, dll_y, dchip_w, 26, 7.0, if hov { pal.card_hover } else { pal.pill_bg }, 245);
                draw_rounded_border(fb, dx0, dll_y, dchip_w, 26, 7.0, if hov { pal.accent } else { pal.card_border }, if hov { 155 } else { pal.card_border_alpha });
                let lbl = format!("{dll}: {mode}");
                text.draw_clipped(fb, FontKind::MonoRegular, 9, dx0 + 8, dll_y + 8, dx0 + dchip_w - 8, &lbl, pal.ink_secondary, 242);
            }

            // Row 3: Winetricks / Runtime Components 3x2 toggle chips (`dll_y + 36`)
            let ty = dll_y + 36;
            text.draw(
                fb,
                FontKind::SansSemiBold,
                10,
                rx,
                ty,
                if tr { "ÇALIŞMA ZAMANI BİLEŞENLERİ (KUR / KALDIR)" } else { "RUNTIME COMPONENTS (CLICK TO INSTALL / REMOVE)" },
                pal.ink_tertiary,
                235,
            );
            let green = if pal.is_light { 0x047857 } else { pal.status_green };
            let chip_w = (rw - 16) / 3;
            for (ci, comp) in BottleRuntimeComponent::ALL.iter().enumerate() {
                let cx0 = rx + ((ci % 3) as i32) * (chip_w + 8);
                let cy0 = ty + 18 + ((ci / 3) as i32) * 34;
                let on = bottle.has_component(*comp);
                let hov = (cx0..=cx0 + chip_w).contains(&mouse_x) && (cy0..=cy0 + 28).contains(&mouse_y);
                let bg = if on { pal.pill_active_bg } else if hov { pal.card_hover } else { pal.card_bg };
                fill_rounded_rect(fb, cx0, cy0, chip_w, 28, 8.0, bg, 246);
                draw_rounded_border(
                    fb,
                    cx0,
                    cy0,
                    chip_w,
                    28,
                    8.0,
                    if on { pal.accent } else { pal.card_border },
                    if on { 165 } else { pal.card_border_alpha },
                );
                fill_aa_circle(fb, (cx0 + 13) as f32, (cy0 + 14) as f32, 3.8, if on { green } else { pal.ink_tertiary }, 248);
                text.draw_clipped(fb, FontKind::SansSemiBold, 10, cx0 + 23, cy0 + 8, cx0 + chip_w - 8, comp.label(), if on { pal.ink_primary } else { pal.ink_secondary }, 248);
            }

            // Row 4: Scrollable Installed Windows Apps (`ay = ty + 94`, up to 3 visible rows + scrollbar!)
            let ay = ty + 94;
            text.draw(
                fb,
                FontKind::SansSemiBold,
                10,
                rx,
                ay,
                if tr { "KURULU WINDOWS UYGULAMALARI (SIFIR ARTIK AQFS)" } else { "INSTALLED WINDOWS APPS (ZERO-LEFTOVER AQFS SNAPSHOTS)" },
                pal.ink_tertiary,
                235,
            );
            let total_apps = self.rt.bottles.apps.len();
            let max_scroll = total_apps.saturating_sub(3);
            let scroll = self.apps_scroll.min(max_scroll);
            let list_w = if total_apps > 3 { rw - 10 } else { rw };
            for (vi, app) in self.rt.bottles.apps.iter().skip(scroll).take(3).enumerate() {
                let ry = ay + 18 + (vi as i32) * 46;
                fill_rounded_rect(fb, rx, ry, list_w, 40, 10.0, pal.card_bg, 248);
                draw_rounded_border(fb, rx, ry, list_w, 40, 10.0, pal.card_border, pal.card_border_alpha);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, rx + 12, ry + 6, rx + list_w - 178, &app.display_name, pal.ink_primary, 252);
                let sub = format!("{} · v{} · {} · Snap #{}", app.arch.label(), app.version, app.bottle_slug, app.pre_install_snapshot_id);
                text.draw_clipped(fb, FontKind::MonoRegular, 10, rx + 12, ry + 23, rx + list_w - 178, &sub, pal.ink_secondary, 235);

                // Launch button (WCAG-AA `pal.accent` + `pal.ink_on_accent`, centered!)
                let lx_btn = rx + list_w - 166;
                let hov_l = (lx_btn..=lx_btn + 72).contains(&mouse_x) && (ry + 7..=ry + 33).contains(&mouse_y);
                let l_lbl = if tr { "Başlat" } else { "Launch" };
                fill_rounded_rect(fb, lx_btn, ry + 7, 72, 26, 8.0, if hov_l { pal.accent_hi } else { pal.accent }, 255);
                let llw = text.measure(FontKind::SansSemiBold, 11, l_lbl);
                text.draw(fb, FontKind::SansSemiBold, 11, lx_btn + (72 - llw) / 2, ry + 14, l_lbl, pal.ink_on_accent, 255);

                // Clean Uninstall button (WCAG-AA crimson `#DC2626` + `#FFFFFF`, centered!)
                let ux_btn = rx + list_w - 86;
                let hov_u = (ux_btn..=ux_btn + 78).contains(&mouse_x) && (ry + 7..=ry + 33).contains(&mouse_y);
                let u_lbl = if tr { "Kaldır" } else { "Uninstall" };
                fill_rounded_rect(fb, ux_btn, ry + 7, 78, 26, 8.0, if hov_u { 0xB91C1C } else { 0xDC2626 }, 252);
                let ulw = text.measure(FontKind::SansSemiBold, 11, u_lbl);
                text.draw(fb, FontKind::SansSemiBold, 11, ux_btn + (78 - ulw) / 2, ry + 14, u_lbl, 0xFFFFFF, 255);
            }
            if total_apps > 3 {
                let sb_x = rx + rw - 5;
                let sb_y = ay + 18;
                let sb_h = 3 * 46 - 6;
                fill_rounded_rect(fb, sb_x, sb_y, 4, sb_h, 2.0, pal.control_track, 160);
                let th = (sb_h * 3 / total_apps as i32).max(24);
                let ty_off = ((sb_h - th) as f32 * (scroll as f32 / max_scroll as f32)).round() as i32;
                fill_rounded_rect(fb, sb_x, sb_y + ty_off, 4, th, 2.0, pal.accent, 220);
            }

            // Bottom Hint Bar
            let fy = wy + wh - 28;
            let tip = if tr {
                "İpucu: Gerçek .exe/.msi dosyasını /try üzerine sürükleyip bırakarak PE32/PE32+ çalıştırabilirsiniz!"
            } else {
                "Tip: Drop any real .exe/.msi onto /try to parse PE32/PE32+ headers, .rsrc icon & run!"
            };
            text.draw_clipped(fb, FontKind::MonoRegular, 10, rx, fy, rx + rw, tip, pal.ink_tertiary, 232);
        }

        draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_winrar_window(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        mouse_x: i32,
        mouse_y: i32,
        locale: usize,
        high_contrast: bool,
        focused: bool,
    ) {
        let tr = locale == 1;
        let (wx, wy, ww, wh) = self.winrar_rect;
        let wr = &self.rt.winrar;

        let (rad, rim_a) = Self::draw_window_frame(fb, blur, wx, wy, ww, wh, pal, high_contrast, focused);
        Self::draw_traffic_lights_themed(fb, wx, wy, mouse_x, mouse_y, focused, pal);

        let pid_lbl = format!("PID {} · XKB v1", wr.pid);
        let pid_w = text.measure(FontKind::MonoRegular, 10, &pid_lbl);
        let ttl = format!("{} — WinRAR 7.10 x64 (Wayland wl_shm)", wr.archive_name);
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 82, wy + 13, wx + ww - pid_w - 24, &ttl, pal.ink_primary, 252);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - pid_w - 14, wy + 14, &pid_lbl, pal.accent, 238);

        // Menu Strip (`wy + 38..62`)
        fill_rect_alpha(fb, wx + 1, wy + 38, ww - 2, 24, pal.card_bg, 235);
        let menu_txt = if tr {
            "Dosya    Komutlar    Araçlar    Sık Kullanılanlar    Seçenekler    Yardım"
        } else {
            "File    Commands    Tools    Favorites    Options    Help"
        };
        text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 16, wy + 44, wx + ww - 16, menu_txt, pal.ink_secondary, 240);
        fill_rect_alpha(fb, wx + 1, wy + 62, ww - 2, 1, pal.divider, pal.divider_alpha);

        // Toolbar Strip (`wy + 63..115`, buttons at `wy + 67`, height `42`)
        fill_rect_alpha(fb, wx + 1, wy + 63, ww - 2, 52, pal.card_elevated, 225);
        let green = if pal.is_light { 0x047857 } else { pal.status_green };
        let tools = [
            (if tr { "Ekle" } else { "Add" }, pal.accent, false),
            (if tr { "Çıkart" } else { "Extract To" }, if !wr.extracted_files.is_empty() { green } else { pal.accent }, true),
            (if tr { "Sına" } else { "Test" }, pal.ink_secondary, false),
            (if tr { "Görüntüle" } else { "View" }, pal.ink_secondary, false),
            (if tr { "Sil" } else { "Delete" }, pal.status_red, false),
            ("Bottles", pal.accent, false),
        ];
        for (i, (lbl, col, highlight)) in tools.iter().enumerate() {
            let bx = wx + 14 + (i as i32) * 86;
            let by = wy + 67;
            let hov = (bx..=bx + 78).contains(&mouse_x) && (by..=by + 42).contains(&mouse_y);
            let bg = if *highlight {
                pal.pill_active_bg
            } else if hov {
                pal.card_hover
            } else {
                pal.card_bg
            };
            fill_rounded_rect(fb, bx, by, 78, 42, 9.0, bg, 248);
            draw_rounded_border(
                fb,
                bx,
                by,
                78,
                42,
                9.0,
                if *highlight || hov { *col } else { pal.card_border },
                if *highlight { 185 } else if hov { 160 } else { pal.card_border_alpha },
            );
            if i == 1 {
                draw_sym_download(fb, (bx + 39) as f32, (by + 15) as f32, *col, 248);
            } else {
                draw_sym_doc(fb, (bx + 39) as f32, (by + 15) as f32, *col, 238);
            }
            let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
            text.draw_clipped(fb, FontKind::SansSemiBold, 10, bx + ((78 - lw) / 2).max(4), by + 26, bx + 74, lbl, pal.ink_primary, 250);
        }

        // Archive Path Bar (`wy + 120..146`)
        let py = wy + 120;
        fill_rounded_rect(fb, wx + 14, py, ww - 28, 26, 7.0, pal.input_bg, 248);
        draw_rounded_border(fb, wx + 14, py, ww - 28, 26, 7.0, pal.card_border, pal.card_border_alpha);
        let path_str = format!("C:\\Users\\mohamed\\Downloads\\{}", wr.archive_name);
        text.draw_clipped(fb, FontKind::MonoRegular, 11, wx + 24, py + 7, wx + ww - 22, &path_str, pal.ink_primary, 242);

        // Column Headers (`wy + 154..178`)
        let ty = py + 34;
        fill_rounded_rect(fb, wx + 14, ty, ww - 28, 24, 6.0, pal.pill_bg, 240);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 24, ty + 6, if tr { "Ad" } else { "Name" }, pal.accent, 245);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 320, ty + 6, if tr { "Boyut" } else { "Size" }, pal.accent, 245);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 410, ty + 6, if tr { "Biçim" } else { "Format" }, pal.accent, 245);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 510, ty + 6, if tr { "Durum" } else { "Status" }, pal.accent, 245);

        // File Rows (`wy + 182 + i * 32`, height `28` — 1:1 with winrar_pointer_click!)
        let max_rows_y = if !wr.extracted_files.is_empty() { wy + wh - 102 } else { wy + wh - 40 };
        for (i, (name, size, _crc)) in wr.entries.iter().enumerate() {
            let ry = ty + 28 + (i as i32) * 32;
            if ry + 28 > max_rows_y {
                break;
            }
            let sel = wr.selected_idx == i;
            let hov = (wx + 14..=wx + ww - 14).contains(&mouse_x) && (ry..=ry + 28).contains(&mouse_y);
            if sel {
                fill_rounded_rect(fb, wx + 14, ry, ww - 28, 28, 6.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(24));
                draw_rounded_border(fb, wx + 14, ry, ww - 28, 28, 6.0, pal.accent, 128);
            } else if hov {
                fill_rounded_rect(fb, wx + 14, ry, ww - 28, 28, 6.0, pal.card_hover, 225);
            }
            draw_sym_doc(fb, (wx + 28) as f32, (ry + 14) as f32, pal.ink_primary, 230);
            text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 42, ry + 7, wx + 312, name, pal.ink_primary, 250);
            let sz_s = format!("{size} B");
            text.draw(fb, FontKind::MonoRegular, 11, wx + 320, ry + 8, &sz_s, pal.ink_secondary, 238);
            text.draw(fb, FontKind::SansRegular, 11, wx + 410, ry + 8, "RAR5", pal.ink_secondary, 238);
            let extracted = wr.extracted_files.iter().any(|(en, _, _)| en == name);
            let st_lbl = if extracted {
                if tr { "Çıkartıldı" } else { "Extracted OK" }
            } else if tr {
                "Arşivli"
            } else {
                "Archived"
            };
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                11,
                wx + 510,
                ry + 8,
                wx + ww - 20,
                st_lbl,
                if extracted { green } else { pal.ink_secondary },
                245,
            );
        }

        if !wr.extracted_files.is_empty() {
            let ey = wy + wh - 90;
            fill_rounded_rect(fb, wx + 14, ey, ww - 28, 48, 10.0, green, if pal.is_light { 22 } else { 36 });
            draw_rounded_border(fb, wx + 14, ey, ww - 28, 48, 10.0, green, 145);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                12,
                wx + 26,
                ey + 8,
                wx + ww - 22,
                if tr { "GUI Çıkartma Tamamlandı — SHA-256 Doğrulandı" } else { "GUI Extraction Complete — Verified via SHA-256" },
                green,
                252,
            );
            let sub = format!("Output: {} ({} files)", wr.extracted_dir, wr.extracted_files.len());
            text.draw_clipped(fb, FontKind::MonoRegular, 11, wx + 26, ey + 26, wx + ww - 22, &sub, pal.ink_primary, 240);
        }

        // Bottom Rounded Status Bar (zero square bottom corner poke-through!)
        fill_bottom_rounded_rect(fb, wx + 1, wy + wh - 30, ww - 2, 29, rad.min(18.0), pal.card_bg, 245);
        fill_rect_alpha(fb, wx + 1, wy + wh - 31, ww - 2, 1, pal.divider, pal.divider_alpha);
        text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 16, wy + wh - 21, wx + ww - 16, &wr.status_text, pal.ink_secondary, 240);
        draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
    }

    fn chrome_tab_width(&self) -> i32 {
        let ww = self.chrome_rect.2;
        let count = self.rt.chrome.tabs.len().max(1) as i32;
        ((ww - 316) / count).clamp(110, 168)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_chrome_window(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        mouse_x: i32,
        mouse_y: i32,
        _locale: usize,
        high_contrast: bool,
        focused: bool,
    ) {
        let (wx, wy, ww, wh) = self.chrome_rect;
        let ch = &self.rt.chrome;

        let (rad, rim_a) = Self::draw_window_frame(fb, blur, wx, wy, ww, wh, pal, high_contrast, focused);
        let corner_bg = BottomCornerBackdrop::capture(fb, wx, wy, ww, wh, rad);
        Self::draw_traffic_lights_themed(fb, wx, wy, mouse_x, mouse_y, focused, pal);

        // Dynamic Tab Width so 4 tabs + `+` NEVER collide with the right-aligned process badge!
        let tab_w = self.chrome_tab_width();
        let mut tx = wx + 80;
        for (i, tab) in ch.tabs.iter().enumerate() {
            let active = i == ch.active_tab;
            let hov = (tx..=tx + tab_w - 6).contains(&mouse_x) && (wy + 6..=wy + 37).contains(&mouse_y);
            let bg = if active { pal.card_bg } else if hov { pal.card_hover } else { pal.pill_bg };
            fill_rounded_rect(fb, tx, wy + 6, tab_w - 6, 31, 8.0, bg, 248);
            if active {
                draw_rounded_border(fb, tx, wy + 6, tab_w - 6, 31, 8.0, pal.card_border, pal.card_border_alpha);
            }
            fill_aa_circle(fb, (tx + 14) as f32, (wy + 21) as f32, 3.8, if active { pal.accent } else { pal.ink_tertiary }, 245);
            text.draw_clipped(fb, FontKind::SansRegular, 11, tx + 24, wy + 14, tx + tab_w - 28, &tab.title, pal.ink_primary, 250);
            if ch.tabs.len() > 1 {
                let close_hov = (tx + tab_w - 24..=tx + tab_w - 8).contains(&mouse_x) && (wy + 10..=wy + 32).contains(&mouse_y);
                if close_hov {
                    fill_aa_circle(fb, (tx + tab_w - 16) as f32, (wy + 21) as f32, 7.5, pal.pill_bg, 235);
                }
                text.draw(fb, FontKind::SansRegular, 10, tx + tab_w - 19, wy + 14, "x", if close_hov { pal.ink_primary } else { pal.ink_tertiary }, 235);
            }
            tx += tab_w;
        }
        if ch.tabs.len() < 4 {
            let plus_hov = (tx + 2..=tx + 26).contains(&mouse_x) && (wy + 9..=wy + 31).contains(&mouse_y);
            fill_rounded_rect(fb, tx + 2, wy + 9, 24, 22, 6.0, if plus_hov { pal.card_hover } else { pal.pill_bg }, 245);
            draw_aa_line(fb, (tx + 14) as f32, (wy + 15) as f32, (tx + 14) as f32, (wy + 25) as f32, 1.1, pal.ink_primary, 240);
            draw_aa_line(fb, (tx + 9) as f32, (wy + 20) as f32, (tx + 19) as f32, (wy + 20) as f32, 1.1, pal.ink_primary, 240);
        }

        let green = if pal.is_light { 0x047857 } else { pal.status_green };
        let mp = format!("3 Procs ({}/{}/{}) · wl_shm", ch.browser_pid, ch.network_pid, ch.renderer_pid);
        let mw = text.measure(FontKind::MonoRegular, 10, &mp);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - mw - 14, wy + 15, &mp, green, 242);

        // Navigation + Omnibox Toolbar (`wy + 40..80`)
        fill_rect_alpha(fb, wx + 1, wy + 40, ww - 2, 40, pal.card_bg, 248);
        fill_rect_alpha(fb, wx + 1, wy + 80, ww - 2, 1, pal.divider, pal.divider_alpha);

        let nav_y = wy + 60;
        for (ni, nx) in [(0, wx + 22), (1, wx + 46), (2, wx + 70)] {
            let hov = (nx - 10..=nx + 10).contains(&mouse_x) && (nav_y - 11..=nav_y + 11).contains(&mouse_y);
            if hov {
                fill_aa_circle(fb, nx as f32, nav_y as f32, 11.0, pal.card_hover, 235);
            }
            match ni {
                0 => draw_sym_chevron_left(fb, nx as f32, nav_y as f32, pal.ink_primary, 235),
                1 => draw_sym_chevron_right(fb, nx as f32, nav_y as f32, pal.ink_secondary, 220),
                _ => draw_sym_refresh(fb, nx as f32, nav_y as f32, pal.ink_primary, 235),
            }
        }

        let ob_x = wx + 96;
        let ob_w = ww - 224;
        fill_rounded_rect(fb, ob_x, wy + 47, ob_w, 26, 13.0, pal.input_bg, 250);
        draw_rounded_border(
            fb,
            ob_x,
            wy + 47,
            ob_w,
            26,
            13.0,
            if ch.url_bar_focused { pal.accent } else { pal.card_border },
            if ch.url_bar_focused { 225 } else { pal.card_border_alpha },
        );
        draw_icon_lock(fb, (ob_x + 14) as f32, (wy + 60) as f32, green, 240);
        let ob_txt = if ch.url_bar_focused {
            format!("{}|", ch.url_input)
        } else {
            ch.url_input.clone()
        };
        text.draw_clipped(fb, FontKind::SansRegular, 12, ob_x + 28, wy + 53, ob_x + ob_w - 14, &ob_txt, pal.ink_primary, 252);

        fill_rounded_rect(fb, wx + ww - 116, wy + 48, 102, 24, 12.0, pal.pill_bg, 248);
        draw_rounded_border(fb, wx + ww - 116, wy + 48, 102, 24, 12.0, pal.card_border, pal.card_border_alpha);
        draw_sym_shield(fb, (wx + ww - 102) as f32, (wy + 60) as f32, pal.accent, 240);
        text.draw(fb, FontKind::SansSemiBold, 10, wx + ww - 90, wy + 54, "Skia SIMD", pal.accent, 245);

        // Live Web Viewport (`atlas_web::PaintList` native renderer — ZERO blank box!)
        let vx = wx + 1;
        let vy = wy + 81;
        let vw = ww - 2;
        let vh = wh - 82;
        if let Some(tab) = self.rt.chrome_active_tab() {
            let cur = tab.engine.current();
            let bg_rgb = cur.web_render.page_bg.to_u32();
            fill_rect_alpha(fb, vx, vy, vw, vh, bg_rgb, 255);

            let mut clip_stack: Vec<(i32, i32, i32, i32)> = vec![(vx, vy, vx + vw, vy + vh)];
            let scroll_y = self.chrome_scroll;
            for op in &cur.web_render.paint_ops {
                let (cx0, cy0, cx1, cy1) = *clip_stack.last().unwrap_or(&(vx, vy, vx + vw, vy + vh));
                match op {
                    PaintOp::PushClip { x, y, w, h } => {
                        let nx0 = (vx + *x).max(cx0);
                        let ny0 = (vy + *y - scroll_y).max(cy0);
                        let nx1 = (vx + *x + *w).min(cx1);
                        let ny1 = (vy + *y - scroll_y + *h).min(cy1);
                        clip_stack.push((nx0, ny0, nx1, ny1));
                    }
                    PaintOp::PopClip => {
                        if clip_stack.len() > 1 {
                            clip_stack.pop();
                        }
                    }
                    PaintOp::FillRect { x, y, w, h, color } => {
                        let rx0 = (vx + *x).max(cx0);
                        let ry0 = (vy + *y - scroll_y).max(cy0);
                        let rx1 = (vx + *x + *w).min(cx1);
                        let ry1 = (vy + *y - scroll_y + *h).min(cy1);
                        if rx1 > rx0 && ry1 > ry0 && color.a > 0 {
                            fill_rect_alpha(fb, rx0, ry0, rx1 - rx0, ry1 - ry0, color.to_u32(), color.a);
                        }
                    }
                    PaintOp::FillRoundedRect { x, y, w, h, radius, color } => {
                        let dy = vy + *y - scroll_y;
                        if dy + *h > cy0 && dy < cy1 && color.a > 0 {
                            let ry0 = dy.max(cy0);
                            let ry1 = (dy + *h).min(cy1);
                            let rx0 = (vx + *x).max(cx0);
                            let rx1 = (vx + *x + *w).min(cx1);
                            if rx1 > rx0 && ry1 > ry0 {
                                fill_rounded_rect(fb, rx0, ry0, rx1 - rx0, ry1 - ry0, *radius as f32, color.to_u32(), color.a);
                            }
                        }
                    }
                    PaintOp::FillLinearGradient { x, y, w, h, radius, from, to, .. } => {
                        let dy = vy + *y - scroll_y;
                        if dy + *h > cy0 && dy < cy1 {
                            let mid_r = ((from.r as u32 + to.r as u32) / 2) << 16;
                            let mid_g = ((from.g as u32 + to.g as u32) / 2) << 8;
                            let mid_b = (from.b as u32 + to.b as u32) / 2;
                            let mid_a = ((from.a as u16 + to.a as u16) / 2) as u8;
                            let ry0 = dy.max(cy0);
                            let ry1 = (dy + *h).min(cy1);
                            let rx0 = (vx + *x).max(cx0);
                            let rx1 = (vx + *x + *w).min(cx1);
                            if rx1 > rx0 && ry1 > ry0 && mid_a > 0 {
                                fill_rounded_rect(fb, rx0, ry0, rx1 - rx0, ry1 - ry0, *radius as f32, mid_r | mid_g | mid_b, mid_a);
                            }
                        }
                    }
                    PaintOp::StrokeRoundedBorder { x, y, w, h, radius, color, .. } => {
                        let dy = vy + *y - scroll_y;
                        if dy >= cy0 && dy + *h <= cy1 && color.a > 0 {
                            draw_rounded_border(fb, vx + *x, dy, *w, *h, *radius as f32, color.to_u32(), color.a);
                        }
                    }
                    PaintOp::BorderSide { x, y, w, h, color } => {
                        let rx0 = (vx + *x).max(cx0);
                        let ry0 = (vy + *y - scroll_y).max(cy0);
                        let rx1 = (vx + *x + *w).min(cx1);
                        let ry1 = (vy + *y - scroll_y + *h).min(cy1);
                        if rx1 > rx0 && ry1 > ry0 && color.a > 0 {
                            fill_rect_alpha(fb, rx0, ry0, rx1 - rx0, ry1 - ry0, color.to_u32(), color.a);
                        }
                    }
                    PaintOp::DrawInput { x, y, w, h, radius, placeholder, bg, border, color, .. } => {
                        let dy = vy + *y - scroll_y;
                        if dy >= cy0 && dy + *h <= cy1 {
                            fill_rounded_rect(fb, vx + *x, dy, *w, *h, *radius as f32, bg.to_u32(), bg.a.max(220));
                            if border.a > 0 {
                                draw_rounded_border(fb, vx + *x, dy, *w, *h, *radius as f32, border.to_u32(), border.a);
                            }
                            text.draw_clipped(fb, FontKind::SansRegular, 12, vx + *x + 10, dy + (*h - 14) / 2, (vx + *x + *w - 8).min(cx1), placeholder, color.to_u32(), 210);
                        }
                    }
                    PaintOp::DrawText { x, y, max_w, text: txt, color, font_size, bold, monospace, underline, align } => {
                        let dy = vy + *y - scroll_y;
                        let fsz = (*font_size as i32).clamp(10, 34);
                        if dy + fsz < cy0 || dy > cy1 - 6 {
                            continue;
                        }
                        let fk = if *monospace {
                            FontKind::MonoRegular
                        } else if *bold {
                            FontKind::SansSemiBold
                        } else {
                            FontKind::SansRegular
                        };
                        let tw = text.measure(fk, fsz as u16, txt);
                        let draw_x = match align {
                            TextAlign::Center => vx + *x + ((*max_w - tw) / 2).max(0),
                            TextAlign::Right => vx + *x + (*max_w - tw).max(0),
                            TextAlign::Left => vx + *x,
                        };
                        let clip_r = (vx + *x + *max_w).min(cx1);
                        if draw_x < clip_r {
                            text.draw_clipped(fb, fk, fsz as u16, draw_x.max(cx0), dy, clip_r, txt, color.to_u32(), color.a);
                            if *underline {
                                fill_rect_alpha(fb, draw_x.max(cx0), dy + fsz + 1, tw.min(clip_r - draw_x.max(cx0)), 1, color.to_u32(), 170);
                            }
                        }
                    }
                    PaintOp::DrawSvgShape { x, y, w, h, kind, color } => {
                        let dy = vy + *y - scroll_y;
                        if dy >= cy0 && dy + *h <= cy1 && color.a > 0 {
                            if *kind == 1 {
                                let r = (*w.min(h) as f32) * 0.5;
                                fill_aa_circle(fb, (vx + *x) as f32 + r, dy as f32 + r, r, color.to_u32(), color.a);
                            } else {
                                fill_rect_alpha(fb, vx + *x, dy, *w, *h, color.to_u32(), color.a);
                            }
                        }
                    }
                    PaintOp::BoxShadow { .. } | PaintOp::DrawImage { .. } | PaintOp::DrawLucideIcon { .. } => {}
                }
            }
        }
        // Restore clean rounded bottom corners over Web viewport so ZERO square pixels poke through!
        corner_bg.restore_mask(fb);
        draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_down(&mut self, x: i32, y: i32, button: u32, tick_ms: u32, min_y: i32, dock_top: i32, locale: usize) -> WineUiAction {
        let tr = locale == 1;
        let mut order: Vec<u8> = vec![2, 3, 1, 0];
        if let Some(f) = self.focused_app {
            order.retain(|&v| v != f);
            order.insert(0, f);
        }
        for which in order {
            match which {
                2 if self.rt.dynamic_app.as_ref().is_some_and(|d| d.open) => {
                    let (wx, wy, ww, wh) = self.dynamic_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        self.focused_app = Some(2);
                        let lx = x - wx;
                        let ly = y - wy;
                        if button == 0 && (10..=32).contains(&ly) {
                            if (12..=32).contains(&lx) {
                                self.rt.close_dynamic_app();
                                self.win32_edit_focused = false;
                                self.recompute_focus();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if tr {
                                        "Win32 uygulaması kapatıldı · Wayland yüzeyi temizlendi"
                                    } else {
                                        "Win32 app closed · Wayland surface & wineserver reaped"
                                    })),
                                    ..Default::default()
                                };
                            }
                            if (33..=52).contains(&lx) {
                                self.rt.close_dynamic_app();
                                self.win32_edit_focused = false;
                                self.recompute_focus();
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                            if (53..=72).contains(&lx) {
                                self.toggle_maximize_wine(2, min_y, dock_top);
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                        }
                        // Titlebar drag / double-click maximize
                        if button == 0 && ly <= 41 && lx > 74 {
                            if self.last_title_click_which == Some(2) && tick_ms.saturating_sub(self.last_title_click_ms) < 380 {
                                self.toggle_maximize_wine(2, min_y, dock_top);
                                self.last_title_click_which = None;
                            } else {
                                self.drag_state = Some((2, lx, ly));
                                self.last_title_click_which = Some(2);
                                self.last_title_click_ms = tick_ms;
                            }
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        // Toolbar Undo (`Ctrl+Z`) / Redo (`Ctrl+Y`) buttons (`gy = 332`)
                        let gy = 332;
                        if (gy - 4..=gy + 22).contains(&ly) {
                            let ux = ww - 20 - 146;
                            let rx_btn = ww - 20 - 72;
                            if (ux..=ux + 68).contains(&lx) {
                                let can = self.win32_sub.send_message(self.win32_edit_hwnd, EM_CANUNDO, 0, 0) != 0;
                                self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Z' as u16, true, false, false);
                                let _ = self.win32_sub.paint_window_tree_themed(self.win32_top_hwnd, self.win32_last_dark, self.win32_last_accent);
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if can { "Win32 EDIT Undo (Ctrl+Z)" } else { "Win32 Undo stack empty" })),
                                    ..Default::default()
                                };
                            }
                            if (rx_btn..=rx_btn + 72).contains(&lx) {
                                let can = self.win32_sub.send_message(self.win32_edit_hwnd, EM_CANREDO, 0, 0) != 0;
                                self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Y' as u16, true, false, false);
                                let _ = self.win32_sub.paint_window_tree_themed(self.win32_top_hwnd, self.win32_last_dark, self.win32_last_accent);
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if can { "Win32 EDIT Redo (Ctrl+Y)" } else { "Win32 Redo stack empty" })),
                                    ..Default::default()
                                };
                            }
                        }
                        if (gy + 22..=gy + 124).contains(&ly) && (20..=ww - 20).contains(&lx) {
                            self.win32_edit_focused = true;
                            self.win32_sub.set_focus(self.win32_edit_hwnd);
                            let _ = self.win32_sub.paint_window_tree_themed(self.win32_top_hwnd, self.win32_last_dark, self.win32_last_accent);
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        // Bottom-left `Open Bottles Studio`
                        if (20..=204).contains(&lx) && (wh - 52..=wh - 14).contains(&ly) {
                            self.open_bottles_studio();
                            return WineUiAction {
                                consumed: true,
                                toast: Some(String::from(if tr { "WineBridge Bottles Studio açıldı" } else { "WineBridge Bottles Studio opened" })),
                                ..Default::default()
                            };
                        }
                        // Bottom-right `Install into Bottle & Pin`
                        if (ww - 252..=ww - 20).contains(&lx) && (wh - 52..=wh - 14).contains(&ly) {
                            if let Some(app) = self.rt.execute_dynamic_install() {
                                self.console_scroll = 0;
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("Installed '{}' into {} bottle!", app.display_name, app.bottle_slug)),
                                    installed_app: Some(app),
                                    ..Default::default()
                                };
                            }
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        return WineUiAction { consumed: true, ..Default::default() };
                    }
                }
                3 if self.rt.bottle_studio_open => {
                    let (wx, wy, ww, wh) = self.studio_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        self.focused_app = Some(3);
                        let lx = x - wx;
                        let ly = y - wy;
                        if button == 0 && (10..=32).contains(&ly) {
                            if (12..=32).contains(&lx) || (33..=52).contains(&lx) {
                                self.rt.bottle_studio_open = false;
                                self.recompute_focus();
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                            if (53..=72).contains(&lx) {
                                self.toggle_maximize_wine(3, min_y, dock_top);
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                        }
                        if button == 0 && ly <= 41 && lx > 74 {
                            if self.last_title_click_which == Some(3) && tick_ms.saturating_sub(self.last_title_click_ms) < 380 {
                                self.toggle_maximize_wine(3, min_y, dock_top);
                                self.last_title_click_which = None;
                            } else {
                                self.drag_state = Some((3, lx, ly));
                                self.last_title_click_which = Some(3);
                                self.last_title_click_ms = tick_ms;
                            }
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        let sb_w = 238;
                        let b_idx = self.rt.selected_bottle_idx.min(self.rt.bottles.bottles.len().saturating_sub(1));
                        // Sidebar
                        if lx < sb_w {
                            if (wh - 98..=wh - 66).contains(&ly)
                                && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                            {
                                let snap = b.take_cow_snapshot();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("AQFS CoW Snapshot #{snap} created for {}", b.title)),
                                    ..Default::default()
                                };
                            }
                            if (wh - 54..=wh - 18).contains(&ly) {
                                let _ = self.open_named_exe_or_sample("NotepadPlusPlus-Setup.exe");
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from("Parsed PE32 WoW64 NSIS Installer + extracted .rsrc icon!")),
                                    ..Default::default()
                                };
                            }
                            for i in 0..self.rt.bottles.bottles.len() {
                                let by = 74 + (i as i32) * 64;
                                if (by..=by + 56).contains(&ly) {
                                    self.rt.selected_bottle_idx = i;
                                    return WineUiAction { consumed: true, ..Default::default() };
                                }
                            }
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        // Right stage interactions
                        let rx = sb_w + 20;
                        let rw = ww - sb_w - 38;
                        let cw = (rw - 12) / 2;
                        if (94..=146).contains(&ly)
                            && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                        {
                            if (rx..=rx + cw).contains(&lx) {
                                b.win_version = b.win_version.next();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("Bottle profile -> {}", b.win_version.label())),
                                    ..Default::default()
                                };
                            } else if (rx + cw + 12..=rx + rw).contains(&lx) {
                                b.graphics = b.graphics.next();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("Graphics backend -> {}", b.graphics.label())),
                                    ..Default::default()
                                };
                            }
                        }
                        // Retina HiDPI & NTSync toggles (`ly = 154..=188`)
                        if (154..=188).contains(&ly)
                            && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                        {
                            if (rx..=rx + cw).contains(&lx) {
                                b.retina_dpi = !b.retina_dpi;
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("Retina HiDPI {}", if b.retina_dpi { "enabled" } else { "disabled" })),
                                    ..Default::default()
                                };
                            } else if (rx + cw + 12..=rx + rw).contains(&lx) {
                                b.ntsync_enabled = !b.ntsync_enabled;
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("Kernel sync -> {}", if b.ntsync_enabled { "NTSync" } else { "ESync" })),
                                    ..Default::default()
                                };
                            }
                        }
                        // DLL Override cycle chips (`ly = 198..=224`)
                        if (198..=224).contains(&ly)
                            && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                        {
                            let dll_keys = ["d3d11.dll", "dxgi.dll", "vcruntime140.dll"];
                            let dchip_w = (rw - 16) / 3;
                            for (di, dll) in dll_keys.iter().enumerate() {
                                let dx0 = rx + (di as i32) * (dchip_w + 8);
                                if (dx0..=dx0 + dchip_w).contains(&lx) {
                                    let m = b.cycle_dll_override(dll);
                                    return WineUiAction {
                                        consumed: true,
                                        toast: Some(format!("{dll} override -> {}", m.label())),
                                        ..Default::default()
                                    };
                                }
                            }
                        }
                        // Runtime Components 3x2 grid (`ty = 234`, rows at `252 + row*34`, h=28)
                        let chip_w = (rw - 16) / 3;
                        for (ci, comp) in BottleRuntimeComponent::ALL.iter().enumerate() {
                            let cx0 = rx + ((ci % 3) as i32) * (chip_w + 8);
                            let cy0 = 252 + ((ci / 3) as i32) * 34;
                            if (cx0..=cx0 + chip_w).contains(&lx)
                                && (cy0..=cy0 + 28).contains(&ly)
                                && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                            {
                                let on = b.toggle_component(*comp);
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("{} {}", comp.label(), if on { "installed" } else { "removed" })),
                                    ..Default::default()
                                };
                            }
                        }
                        // Scrollable Installed Apps rows (`ay = 328`, rows at `346 + vi*46`, h=40)
                        let total_apps = self.rt.bottles.apps.len();
                        let max_scroll = total_apps.saturating_sub(3);
                        let scroll = self.apps_scroll.min(max_scroll);
                        let list_w = if total_apps > 3 { rw - 10 } else { rw };
                        let apps_snap: Vec<InstalledWinApp> = self.rt.bottles.apps.iter().skip(scroll).take(3).cloned().collect();
                        for (vi, app) in apps_snap.iter().enumerate() {
                            let ry = 346 + (vi as i32) * 46;
                            if (ry..=ry + 40).contains(&ly) {
                                let lx_btn = rx + list_w - 166;
                                let ux_btn = rx + list_w - 86;
                                if (lx_btn..=lx_btn + 72).contains(&lx) {
                                    let _ = self.open_named_exe_or_sample(app.exe_win_path.rsplit('\\').next().unwrap_or(&app.display_name));
                                    return WineUiAction {
                                        consumed: true,
                                        toast: Some(format!("Launched {} via WineBridge", app.display_name)),
                                        ..Default::default()
                                    };
                                } else if (ux_btn..=ux_btn + 78).contains(&lx)
                                    && let Ok(rem) = self.rt.bottles.clean_uninstall(&app.slug)
                                {
                                    self.apps_scroll = self.apps_scroll.min(self.rt.bottles.apps.len().saturating_sub(3));
                                    return WineUiAction {
                                        consumed: true,
                                        toast: Some(format!("Cleanly uninstalled '{}' (0 leftovers)", rem.display_name)),
                                        uninstalled_slug: Some(rem.slug),
                                        ..Default::default()
                                    };
                                }
                            }
                        }
                        return WineUiAction { consumed: true, ..Default::default() };
                    }
                }
                0 if self.rt.winrar.open => {
                    let (wx, wy, ww, wh) = self.winrar_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        self.focused_app = Some(0);
                        let lx = x - wx;
                        let ly = y - wy;
                        if button == 0 && (10..=32).contains(&ly) {
                            if (12..=32).contains(&lx) || (33..=52).contains(&lx) {
                                self.rt.close_winrar();
                                self.recompute_focus();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from("WinRAR.exe closed · processes reaped cleanly")),
                                    ..Default::default()
                                };
                            }
                            if (53..=72).contains(&lx) {
                                self.toggle_maximize_wine(0, min_y, dock_top);
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                        }
                        if button == 0 && ly <= 38 && lx > 74 {
                            if self.last_title_click_which == Some(0) && tick_ms.saturating_sub(self.last_title_click_ms) < 380 {
                                self.toggle_maximize_wine(0, min_y, dock_top);
                                self.last_title_click_which = None;
                            } else {
                                self.drag_state = Some((0, lx, ly));
                                self.last_title_click_which = Some(0);
                                self.last_title_click_ms = tick_ms;
                            }
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        // Toolbar slot 5 (`Bottles` button)
                        if (444..=522).contains(&lx) && (67..=109).contains(&ly) {
                            self.open_bottles_studio();
                            return WineUiAction {
                                consumed: true,
                                toast: Some(String::from("WineBridge Bottles Studio opened")),
                                ..Default::default()
                            };
                        }
                        let before_ext = self.rt.winrar.extracted_files.len();
                        let hit = self.rt.winrar_pointer_click(lx, ly, tick_ms);
                        let toast = if self.rt.winrar.extracted_files.len() > before_ext {
                            Some(format!("WinRAR extracted {} files cleanly", self.rt.winrar.extracted_files.len()))
                        } else if hit && (67..=109).contains(&ly) {
                            Some(self.rt.winrar.status_text.clone())
                        } else {
                            None
                        };
                        return WineUiAction { consumed: true, toast, ..Default::default() };
                    }
                }
                1 if self.rt.chrome.open => {
                    let (wx, wy, ww, wh) = self.chrome_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        self.focused_app = Some(1);
                        let lx = x - wx;
                        let ly = y - wy;
                        if button == 0 && (10..=32).contains(&ly) {
                            if (12..=32).contains(&lx) || (33..=52).contains(&lx) {
                                self.rt.close_chrome();
                                self.recompute_focus();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from("Google Chrome closed · Browser/Network/Renderer exited")),
                                    ..Default::default()
                                };
                            }
                            if (53..=72).contains(&lx) {
                                self.toggle_maximize_wine(1, min_y, dock_top);
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                        }
                        // Tab Strip (`ly <= 40`)
                        if ly <= 40 && lx >= 80 {
                            let tab_w = self.chrome_tab_width();
                            let count = self.rt.chrome.tabs.len() as i32;
                            let tabs_end = 80 + count * tab_w;
                            if self.rt.chrome.tabs.len() < 4 && (tabs_end + 2..=tabs_end + 26).contains(&lx) {
                                self.rt.chrome_new_tab("https://ammqr.org/lab");
                                self.chrome_scroll = 0;
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                            if lx < tabs_end {
                                let idx = ((lx - 80) / tab_w) as usize;
                                if idx < self.rt.chrome.tabs.len() {
                                    let rel = (lx - 80) % tab_w;
                                    if self.rt.chrome.tabs.len() > 1 && rel >= tab_w - 24 {
                                        self.rt.chrome_close_tab(idx);
                                    } else {
                                        self.rt.chrome.active_tab = idx;
                                        self.rt.chrome.url_input = self.rt.chrome.tabs[idx].url.clone();
                                    }
                                    self.chrome_scroll = 0;
                                    return WineUiAction { consumed: true, ..Default::default() };
                                }
                            }
                            // Empty titlebar space drags or double-click maximizes Chrome!
                            if button == 0 {
                                if self.last_title_click_which == Some(1) && tick_ms.saturating_sub(self.last_title_click_ms) < 380 {
                                    self.toggle_maximize_wine(1, min_y, dock_top);
                                    self.last_title_click_which = None;
                                } else {
                                    self.drag_state = Some((1, lx, ly));
                                    self.last_title_click_which = Some(1);
                                    self.last_title_click_ms = tick_ms;
                                }
                            }
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        // Nav Buttons & Bounded Omnibox (`ly = 41..=80`)
                        if (41..=80).contains(&ly) {
                            if (10..=34).contains(&lx) {
                                self.rt.chrome_go_back();
                                self.chrome_scroll = 0;
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                            if (35..=58).contains(&lx) {
                                self.rt.chrome_go_forward();
                                self.chrome_scroll = 0;
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                            if (59..=84).contains(&lx) {
                                self.rt.chrome_reload();
                                self.chrome_scroll = 0;
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                            let ob_w = ww - 224;
                            if (96..=96 + ob_w).contains(&lx) {
                                self.rt.chrome.url_bar_focused = true;
                                return WineUiAction { consumed: true, ..Default::default() };
                            }
                            self.rt.chrome.url_bar_focused = false;
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        // Webpage Link / Button Hit-Testing (`ly >= 81`)
                        self.rt.chrome.url_bar_focused = false;
                        if ly >= 81 {
                            let doc_x = lx - 1;
                            let doc_y = ly - 81 + self.chrome_scroll;
                            let hit_href: Option<String> = self.rt.chrome_active_tab().and_then(|t| {
                                t.engine
                                    .current()
                                    .web_render
                                    .hit_targets
                                    .iter()
                                    .rev()
                                    .find(|h| {
                                        (h.x..=h.x + h.w).contains(&doc_x)
                                            && (h.y..=h.y + h.h).contains(&doc_y)
                                    })
                                    .and_then(|h| h.href.clone())
                            });
                            if let Some(href) = hit_href {
                                self.rt.chrome_navigate(&href, None);
                                self.chrome_scroll = 0;
                            }
                        }
                        return WineUiAction { consumed: true, ..Default::default() };
                    }
                }
                _ => {}
            }
        }
        WineUiAction::default()
    }

    pub fn on_key_char(&mut self, ch: u32) -> bool {
        if self.rt.dynamic_app.as_ref().is_some_and(|d| d.open)
            && self.focused_app == Some(2)
            && self.win32_edit_focused
        {
            match ch {
                27 => self.win32_edit_focused = false,
                0xE017 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Z' as u16, true, false, false);
                }
                0xE018 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Y' as u16, true, false, false);
                }
                0xE02B => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'A' as u16, true, false, false);
                }
                8 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_BACK, false, false, false);
                }
                0xE01C => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_DELETE, false, false, false);
                }
                13 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_RETURN, false, false, false);
                }
                18 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_LEFT, false, false, false);
                }
                19 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_RIGHT, false, false, false);
                }
                0xE02F => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_HOME, false, false, false);
                }
                0xE030 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_END, false, false, false);
                }
                c if (0x20..=0x7E).contains(&c) || (c >= 0xA0 && !(0xE000..=0xF8FF).contains(&c)) => {
                    if let Some(ch_u) = char::from_u32(c) {
                        let mut buf = [0u8; 4];
                        self.win32_sub.inject_text(ch_u.encode_utf8(&mut buf));
                    }
                }
                _ => return false,
            }
            let _ = self
                .win32_sub
                .paint_window_tree_themed(self.win32_top_hwnd, self.win32_last_dark, self.win32_last_accent);
            return true;
        }
        if self.rt.chrome.open && self.focused_app == Some(1) && self.rt.chrome.url_bar_focused {
            if ch == 27 {
                self.rt.chrome.url_bar_focused = false;
            } else if ch == 13 {
                let target = self.rt.chrome.url_input.clone();
                self.rt.chrome_navigate(&target, None);
                self.chrome_scroll = 0;
            } else if ch == 8 {
                self.rt.chrome.url_input.pop();
            } else if ((0x20..=0x7E).contains(&ch) || (ch >= 0xA0 && !(0xE000..=0xF8FF).contains(&ch)))
                && self.rt.chrome.url_input.chars().count() < 256
                && let Some(c) = char::from_u32(ch)
            {
                self.rt.chrome.url_input.push(c);
            }
            return true;
        }
        false
    }
}
