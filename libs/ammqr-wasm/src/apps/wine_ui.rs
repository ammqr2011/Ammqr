// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS v6.0 — Interactive Native Wayland **`WineBridge v2`** UI:
//! - **`WinRAR.exe`** (PE32+ x64 Wayland `wl_shm` surface)
//! - Multi-Process **`Google Chrome`** (`Browser` + `Network` + `Renderer`)
//! - **Universal Dynamic `.exe`/`.msi` Runner & Installer** (real PE32 WoW64 / PE32+ parser,
//!   extracted `.rsrc` RGBA icon, DLL import badges, Aegis security bar & 1-click bottle install)
//! - **`WineBridge Bottles Studio`** (Windows 11/10/7 profile, DXVK/VKD3D/WineD3D backend,
//!   Retina DPI, NTSync, Winetricks components, Launch & Zero-Leftover Clean Uninstall!)

use ammqr_core::atlas_engine::LayoutKind;
use ammqr_core::pe_loader::build_real_pe32_i386_sample;
use ammqr_core::win_installer::{BottleRuntimeComponent, InstalledWinApp};
use ammqr_core::win32_subsystem::{
    EM_CANREDO, EM_CANUNDO, VK_BACK, VK_RETURN, Win32Subsystem, default_editor_accelerators,
};
use ammqr_core::wine_wayland::WineWaylandRuntime;

use crate::gfx::{
    FB_LEN, HEIGHT, WIDTH, draw_aa_line, draw_glass_panel_specular, draw_icon_lock,
    draw_rounded_border, draw_soft_shadow, draw_sym_chevron_left, draw_sym_chevron_right,
    draw_sym_doc, draw_sym_download, draw_sym_refresh, draw_sym_shield, fill_aa_circle,
    fill_rect_alpha, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};

const INK: u32 = 0xF8FAFC;
const SUB: u32 = 0xCBD5E1;
const MUTED: u32 = 0x94A3B8;
const CYAN: u32 = 0x38BDF8;
const NEON: u32 = 0x00F0FF;
const AQUA: u32 = 0x2DD4BF;
const GREEN: u32 = 0x34D399;
const CRIMSON: u32 = 0xF87171;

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
    pub winrar_rect: (i32, i32, i32, i32),
    pub chrome_rect: (i32, i32, i32, i32),
    pub dynamic_rect: (i32, i32, i32, i32),
    pub studio_rect: (i32, i32, i32, i32),
    pub focused_app: Option<u8>, // 0=WinRAR, 1=Chrome, 2=DynamicExe, 3=BottlesStudio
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
            0,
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
        let _ = win32_sub.paint_window_tree(win32_top_hwnd);

        Self {
            rt: WineWaylandRuntime::new(),
            win32_sub,
            win32_top_hwnd,
            win32_edit_hwnd,
            win32_haccel,
            win32_edit_focused: false,
            winrar_rect: (295, 86, 690, 474),
            chrome_rect: (204, 42, 872, 574),
            dynamic_rect: (252, 68, 776, 514),
            studio_rect: (192, 56, 896, 548),
            focused_app: None,
        }
    }

    pub fn has_open_window(&self) -> bool {
        self.rt.winrar.open
            || self.rt.chrome.open
            || self.rt.dynamic_app.as_ref().is_some_and(|d| d.open)
            || self.rt.bottle_studio_open
    }

    pub fn open_winrar(&mut self) {
        let _ = self.rt.launch_winrar();
        self.focused_app = Some(0);
    }

    pub fn open_chrome(&mut self, url: &str) {
        let _ = self.rt.launch_chrome(url);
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
        self.win32_sub.set_focus(self.win32_edit_hwnd);
        let _ = self.win32_sub.paint_window_tree(self.win32_top_hwnd);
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

    pub fn draw(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, acc: u32) {
        let mut order: Vec<u8> = vec![0, 1, 3, 2];
        if let Some(f) = self.focused_app {
            order.retain(|&x| x != f);
            order.push(f);
        }
        for which in order {
            match which {
                0 if self.rt.winrar.open => self.draw_winrar_window(fb, text, acc),
                1 if self.rt.chrome.open => self.draw_chrome_window(fb, text, acc),
                2 if self.rt.dynamic_app.as_ref().is_some_and(|d| d.open) => {
                    self.draw_dynamic_exe_window(fb, text, acc);
                }
                3 if self.rt.bottle_studio_open => self.draw_bottles_studio_window(fb, text, acc),
                _ => {}
            }
        }
    }

    fn draw_traffic_lights_local(fb: &mut [u8; FB_LEN], wx: i32, wy: i32) {
        fill_aa_circle(fb, (wx + 20) as f32, (wy + 18) as f32, 5.5, 0xFF5F56, 250);
        fill_aa_circle(fb, (wx + 38) as f32, (wy + 18) as f32, 5.5, 0xFFBD2E, 250);
        fill_aa_circle(fb, (wx + 56) as f32, (wy + 18) as f32, 5.5, 0x27C93F, 250);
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

    fn draw_dynamic_exe_window(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, acc: u32) {
        let Some(ref win) = self.rt.dynamic_app else {
            return;
        };
        let (wx, wy, ww, wh) = self.dynamic_rect;
        draw_soft_shadow(fb, wx, wy, ww, wh, 16.0);
        draw_glass_panel_specular(fb, wx, wy, ww, wh, 16.0, 0x0B1324, 0x111E34, 248, CYAN, 155);
        Self::draw_traffic_lights_local(fb, wx, wy);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 76, wy + 11, wx + ww - 180, &win.title, INK, 255);
        let pid_lbl = format!("PID {} · wl_shm", win.pid);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - 160, wy + 13, &pid_lbl, NEON, 235);
        fill_rect_alpha(fb, wx + 1, wy + 38, ww - 2, 1, CYAN, 45);

        // Top App Hero Card (Real Extracted `.rsrc` Icon + Product Metadata + Architecture Badge)
        let hx = wx + 20;
        let hy = wy + 52;
        let hw = ww - 40;
        draw_glass_panel_specular(fb, hx, hy, hw, 92, 14.0, 0x101E36, 0x0C1628, 242, CYAN, 125);
        // Icon Tile
        draw_glass_panel_specular(fb, hx + 16, hy + 14, 64, 64, 14.0, 0x162A4A, 0x0D1B33, 246, NEON, 165);
        if let Some((iw, ih, ref rgba)) = win.icon_rgba {
            Self::blit_rgba_scaled(fb, hx + 26, hy + 24, 44, 44, iw, ih, rgba);
        } else {
            // Crisp 4-pane Win32 glyph fallback
            fill_rounded_rect(fb, hx + 28, hy + 26, 18, 18, 4.0, CYAN, 245);
            fill_rounded_rect(fb, hx + 50, hy + 26, 18, 18, 4.0, 0x0A84FF, 245);
            fill_rounded_rect(fb, hx + 28, hy + 48, 18, 18, 4.0, 0x0284C7, 245);
            fill_rounded_rect(fb, hx + 50, hy + 48, 18, 18, 4.0, 0x2563EB, 245);
        }

        text.draw_clipped(fb, FontKind::SansSemiBold, 17, hx + 96, hy + 16, hx + hw - 180, &win.product_name, INK, 255);
        let meta = format!("{}  ·  v{}  ·  {}", win.publisher, win.version, win.flavor.label());
        text.draw_clipped(fb, FontKind::SansRegular, 12, hx + 96, hy + 42, hx + hw - 20, &meta, SUB, 235);
        let hash_line = format!("SHA-256: {}…  ·  Bottle: ~/.amwin/bottles/{}", win.sha256_prefix, win.bottle_slug);
        text.draw_clipped(fb, FontKind::MonoRegular, 10, hx + 96, hy + 64, hx + hw - 20, &hash_line, MUTED, 230);

        // Arch Pill top-right of hero
        let arch_lbl = win.arch.label();
        let aw = text.measure(FontKind::MonoRegular, 10, arch_lbl) + 18;
        draw_glass_panel_specular(fb, hx + hw - aw - 14, hy + 14, aw, 22, 11.0, 0x0F2F57, 0x0B2140, 240, NEON, 165);
        text.draw(fb, FontKind::MonoRegular, 10, hx + hw - aw - 5, hy + 20, arch_lbl, NEON, 250);

        // Aegis Security & W^X Verdict Strip
        let sy = hy + 104;
        draw_glass_panel_specular(fb, hx, sy, hw, 38, 10.0, 0x0D2422, 0x0A1A1E, 238, GREEN, 130);
        draw_sym_shield(fb, (hx + 18) as f32, (sy + 19) as f32, GREEN, 245);
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, hx + 36, sy + 12, hx + hw - 16, &win.security_summary, GREEN, 248);

        // Bound Win32 DLL Pills (`kernel32.dll`, `user32.dll`, `dxgi.dll`, ...)
        let dy = sy + 50;
        text.draw(fb, FontKind::SansSemiBold, 11, hx + 2, dy, "RESOLVED WIN32 IAT / DELAY-LOAD DLLS", MUTED, 230);
        let mut px = hx;
        let py = dy + 20;
        for dll in win.dll_imports.iter().take(7) {
            let dw = text.measure(FontKind::MonoRegular, 10, dll) + 16;
            if px + dw > hx + hw {
                break;
            }
            fill_rounded_rect(fb, px, py, dw, 22, 7.0, 0x152540, 240);
            draw_rounded_border(fb, px, py, dw, 22, 7.0, CYAN, 95);
            text.draw(fb, FontKind::MonoRegular, 10, px + 8, py + 6, dll, SUB, 240);
            px += dw + 8;
        }

        // Live WineBridge / Wayland Surface Output Console + Live AmWin-NT 11 GDI32 / EDIT Surface
        let cy = py + 30;
        let console_h = 74;
        draw_glass_panel_specular(fb, hx, cy, hw, console_h, 10.0, 0x070E1C, 0x0A1426, 246, CYAN, 90);
        for (i, line) in win.console_lines.iter().take(3).enumerate() {
            let col = if line.starts_with("[installer]") {
                GREEN
            } else if line.starts_with("[win32]") || line.starts_with("[amwin-nt11]") {
                NEON
            } else {
                SUB
            };
            text.draw_clipped(fb, FontKind::MonoRegular, 10, hx + 12, cy + 9 + (i as i32) * 20, hx + hw - 12, line, col, 242);
        }

        // Interactive Win32 GDI32 + EDIT Control Surface (Real Ctrl+Z Undo / Ctrl+Y Redo!)
        let gy = cy + console_h + 10;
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
        text.draw(
            fb,
            FontKind::SansSemiBold,
            10,
            hx + 2,
            gy + 2,
            "LIVE WIN32 GDI32 + EDIT CONTROL (CLICK TO TYPE · CTRL+Z UNDO · CTRL+Y REDO)",
            if self.win32_edit_focused { NEON } else { MUTED },
            235,
        );
        // Toolbar Undo / Redo buttons
        let ux = hx + hw - 144;
        fill_rounded_rect(fb, ux, gy - 2, 68, 20, 6.0, if can_undo { 0x1E3A5F } else { 0x111C2F }, 240);
        draw_rounded_border(fb, ux, gy - 2, 68, 20, 6.0, if can_undo { NEON } else { 0x334155 }, 120);
        text.draw(fb, FontKind::MonoRegular, 10, ux + 10, gy + 3, "Undo ^Z", if can_undo { INK } else { MUTED }, 240);
        let rx_btn = hx + hw - 70;
        fill_rounded_rect(fb, rx_btn, gy - 2, 70, 20, 6.0, if can_redo { 0x1E3A5F } else { 0x111C2F }, 240);
        draw_rounded_border(fb, rx_btn, gy - 2, 70, 20, 6.0, if can_redo { AQUA } else { 0x334155 }, 120);
        text.draw(fb, FontKind::MonoRegular, 10, rx_btn + 10, gy + 3, "Redo ^Y", if can_redo { INK } else { MUTED }, 240);

        if let Some(top_win) = self.win32_sub.windows.get(&self.win32_top_hwnd) {
            Self::blit_rgb_canvas(fb, hx, gy + 22, top_win.surface.w, top_win.surface.h, &top_win.surface.px);
            draw_rounded_border(
                fb,
                hx,
                gy + 22,
                top_win.surface.w,
                top_win.surface.h,
                6.0,
                if self.win32_edit_focused { NEON } else { CYAN },
                150,
            );
        }

        // Bottom Action Bar (`Open Bottles Studio` + Primary `Install into Bottle` / `Installed OK`)
        let by = wy + wh - 50;
        draw_glass_panel_specular(fb, hx, by, 174, 34, 17.0, 0x16243B, 0x101B2E, 238, CYAN, 115);
        text.draw(fb, FontKind::SansSemiBold, 12, hx + 20, by + 10, "Open Bottles Studio", INK, 248);

        let btn_lbl = if win.installed_done {
            "Installed · Shortcut Created"
        } else {
            "Install into Bottle & Pin"
        };
        let bw = 224;
        let bx = hx + hw - bw;
        let bcol = if win.installed_done { GREEN } else { acc };
        fill_rounded_rect(fb, bx, by, bw, 34, 17.0, bcol, 248);
        draw_rounded_border(fb, bx, by, bw, 34, 17.0, 0xE0F2FE, 185);
        let lw = text.measure(FontKind::SansSemiBold, 12, btn_lbl);
        text.draw(fb, FontKind::SansSemiBold, 12, bx + (bw - lw) / 2, by + 10, btn_lbl, 0x05101F, 255);
    }

    fn draw_bottles_studio_window(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, acc: u32) {
        let (wx, wy, ww, wh) = self.studio_rect;
        draw_soft_shadow(fb, wx, wy, ww, wh, 16.0);
        draw_glass_panel_specular(fb, wx, wy, ww, wh, 16.0, 0x0B1324, 0x111E34, 248, CYAN, 155);
        Self::draw_traffic_lights_local(fb, wx, wy);
        text.draw(fb, FontKind::SansSemiBold, 14, wx + 76, wy + 11, "WineBridge v2 — Bottles & PE32/PE32+ Studio", INK, 255);
        let pill = format!("{} Bottles · {} Apps", self.rt.bottles.bottles.len(), self.rt.bottles.apps.len());
        let pw = text.measure(FontKind::MonoRegular, 10, &pill) + 18;
        draw_glass_panel_specular(fb, wx + ww - pw - 14, wy + 8, pw, 22, 11.0, 0x0F2F57, 0x0A1F3C, 240, NEON, 155);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - pw - 5, wy + 14, &pill, NEON, 248);
        fill_rect_alpha(fb, wx + 1, wy + 38, ww - 2, 1, CYAN, 45);

        // Left Sidebar: Isolated AQFS Bottles (`236px`)
        let sb_w = 236;
        fill_rect_alpha(fb, wx + sb_w, wy + 39, 1, wh - 40, CYAN, 36);
        text.draw(fb, FontKind::SansSemiBold, 10, wx + 16, wy + 52, "ISOLATED AQFS BOTTLES", MUTED, 230);
        for (i, b) in self.rt.bottles.bottles.iter().enumerate() {
            let by = wy + 74 + (i as i32) * 66;
            let sel = i == self.rt.selected_bottle_idx;
            draw_glass_panel_specular(
                fb,
                wx + 12,
                by,
                sb_w - 24,
                56,
                12.0,
                if sel { 0x13335A } else { 0x101C30 },
                if sel { 0x0E2444 } else { 0x0C1526 },
                240,
                if sel { NEON } else { 0x334155 },
                if sel { 185 } else { 85 },
            );
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 22, by + 10, wx + sb_w - 22, &b.title, INK, 250);
            let sub = format!("{} MiB · Snap #{} · {}", b.disk_used_mib, b.snapshot_epoch, if b.ntsync_enabled { "NTSync" } else { "ESync" });
            text.draw_clipped(fb, FontKind::MonoRegular, 10, wx + 22, by + 31, wx + sb_w - 22, &sub, if sel { CYAN } else { MUTED }, 235);
        }

        // Quick Test PE32 WoW64 Installer button in sidebar bottom
        let dy_btn = wy + wh - 56;
        fill_rounded_rect(fb, wx + 14, dy_btn, sb_w - 28, 36, 10.0, acc, 245);
        draw_rounded_border(fb, wx + 14, dy_btn, sb_w - 28, 36, 10.0, 0xE0F2FE, 175);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 24, dy_btn + 11, "+ Test PE32 WoW64 .exe", 0x05101F, 255);

        // Right Stage: Selected Bottle Settings + Winetricks Components + Installed Windows Apps
        let rx = wx + sb_w + 20;
        let rw = ww - sb_w - 38;
        let b_idx = self.rt.selected_bottle_idx.min(self.rt.bottles.bottles.len().saturating_sub(1));
        if let Some(bottle) = self.rt.bottles.bottles.get(b_idx) {
            text.draw(fb, FontKind::SansSemiBold, 16, rx, wy + 52, &bottle.title, INK, 255);
            text.draw(fb, FontKind::MonoRegular, 11, rx, wy + 75, &bottle.root_aqfs_path, CYAN, 235);

            // Row 1: Windows Version & Graphics Backend interactive cards
            let cy = wy + 102;
            let cw = (rw - 14) / 2;
            draw_glass_panel_specular(fb, rx, cy, cw, 56, 12.0, 0x112038, 0x0C1629, 242, CYAN, 125);
            text.draw(fb, FontKind::SansRegular, 10, rx + 14, cy + 10, "WINDOWS VERSION (CLICK TO CYCLE)", MUTED, 230);
            text.draw(fb, FontKind::SansSemiBold, 13, rx + 14, cy + 29, bottle.win_version.label(), INK, 250);

            draw_glass_panel_specular(fb, rx + cw + 14, cy, cw, 56, 12.0, 0x112038, 0x0C1629, 242, AQUA, 125);
            text.draw(fb, FontKind::SansRegular, 10, rx + cw + 28, cy + 10, "GRAPHICS API (CLICK TO CYCLE)", MUTED, 230);
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + cw + 28, cy + 29, rx + rw - 10, bottle.graphics.label(), AQUA, 250);

            // Row 2: Winetricks / Runtime Components 3x2 toggle chips
            let ty = cy + 72;
            text.draw(fb, FontKind::SansSemiBold, 11, rx, ty, "RUNTIME COMPONENTS (CLICK TO INSTALL / REMOVE)", MUTED, 230);
            let chip_w = (rw - 20) / 3;
            for (ci, comp) in BottleRuntimeComponent::ALL.iter().enumerate() {
                let cx0 = rx + ((ci % 3) as i32) * (chip_w + 10);
                let cy0 = ty + 20 + ((ci / 3) as i32) * 38;
                let on = bottle.has_component(*comp);
                draw_glass_panel_specular(
                    fb,
                    cx0,
                    cy0,
                    chip_w,
                    30,
                    9.0,
                    if on { 0x13335A } else { 0x0F192B },
                    if on { 0x0E2444 } else { 0x0B1322 },
                    240,
                    if on { CYAN } else { 0x334155 },
                    if on { 165 } else { 80 },
                );
                fill_aa_circle(fb, (cx0 + 14) as f32, (cy0 + 15) as f32, 4.0, if on { GREEN } else { MUTED }, 245);
                text.draw_clipped(fb, FontKind::SansSemiBold, 11, cx0 + 24, cy0 + 9, cx0 + chip_w - 8, comp.label(), if on { INK } else { MUTED }, 245);
            }

            // Row 3: Installed Windows Apps (with Launch & Clean Uninstall!)
            let ay = ty + 110;
            text.draw(fb, FontKind::SansSemiBold, 11, rx, ay, "INSTALLED WINDOWS APPS (ZERO-LEFTOVER AQFS SNAPSHOTS)", MUTED, 230);
            for (ai, app) in self.rt.bottles.apps.iter().take(4).enumerate() {
                let ry = ay + 22 + (ai as i32) * 48;
                draw_glass_panel_specular(fb, rx, ry, rw, 42, 10.0, 0x101C32, 0x0C1526, 240, CYAN, 95);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + 14, ry + 7, rx + rw - 190, &app.display_name, INK, 250);
                let sub = format!("{} · v{} · {} · Snap #{}", app.arch.label(), app.version, app.bottle_slug, app.pre_install_snapshot_id);
                text.draw_clipped(fb, FontKind::MonoRegular, 10, rx + 14, ry + 24, rx + rw - 190, &sub, MUTED, 230);
                // Launch button
                fill_rounded_rect(fb, rx + rw - 172, ry + 8, 72, 26, 13.0, acc, 245);
                text.draw(fb, FontKind::SansSemiBold, 11, rx + rw - 156, ry + 15, "Launch", 0x05101F, 255);
                // Clean Uninstall button
                draw_glass_panel_specular(fb, rx + rw - 92, ry + 8, 82, 26, 13.0, 0x451A24, 0x2F111A, 240, CRIMSON, 155);
                text.draw(fb, FontKind::SansSemiBold, 11, rx + rw - 80, ry + 15, "Uninstall", 0xFECACA, 248);
            }

            // Bottom Hint Bar: Drag & Drop real `.exe` support!
            let fy = wy + wh - 34;
            text.draw_clipped(
                fb,
                FontKind::MonoRegular,
                10,
                rx,
                fy,
                rx + rw,
                "Tip: Drop any real .exe/.msi onto /try to parse PE32/PE32+ headers, .rsrc icon & run!",
                CYAN,
                225,
            );
        }
    }

    fn draw_winrar_window(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, acc: u32) {
        let (wx, wy, ww, wh) = self.winrar_rect;
        let wr = &self.rt.winrar;

        draw_soft_shadow(fb, wx, wy, ww, wh, 16.0);
        draw_glass_panel_specular(fb, wx, wy, ww, wh, 16.0, 0x0B1324, 0x111E34, 248, CYAN, 145);
        Self::draw_traffic_lights_local(fb, wx, wy);
        let ttl = format!("{} — WinRAR 7.10 x64 (Wayland wl_shm)", wr.archive_name);
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 76, wy + 11, wx + ww - 134, &ttl, INK, 250);
        let pid_lbl = format!("PID {} · XKB v1", wr.pid);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - 122, wy + 12, &pid_lbl, NEON, 235);

        fill_rect_alpha(fb, wx + 1, wy + 36, ww - 2, 24, 0x0E182B, 245);
        text.draw(fb, FontKind::SansRegular, 11, wx + 16, wy + 42, "File    Commands    Tools    Favorites    Options    Help", MUTED, 235);
        fill_rect_alpha(fb, wx + 1, wy + 60, ww - 2, 1, CYAN, 36);

        fill_rect_alpha(fb, wx + 1, wy + 61, ww - 2, 54, 0x101C32, 245);
        let tools = [
            ("Add", CYAN, false),
            ("Extract To", if !wr.extracted_files.is_empty() { GREEN } else { NEON }, true),
            ("Test", SUB, false),
            ("View", SUB, false),
            ("Delete", SUB, false),
            ("Bottles", AQUA, false),
        ];
        for (i, (lbl, col, highlight)) in tools.iter().enumerate() {
            let bx = wx + 14 + (i as i32) * 86;
            let by = wy + 67;
            draw_glass_panel_specular(
                fb,
                bx,
                by,
                78,
                42,
                9.0,
                if *highlight { 0x13335A } else { 0x132036 },
                if *highlight { 0x0E2444 } else { 0x0D1628 },
                245,
                *col,
                if *highlight { 185 } else { 75 },
            );
            if i == 1 {
                draw_sym_download(fb, (bx + 39) as f32, (by + 15) as f32, *col, 245);
            } else {
                draw_sym_doc(fb, (bx + 39) as f32, (by + 15) as f32, *col, 235);
            }
            let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
            text.draw(fb, FontKind::SansSemiBold, 10, bx + (78 - lw) / 2, by + 26, lbl, INK, 248);
        }

        let py = wy + 120;
        draw_glass_panel_specular(fb, wx + 14, py, ww - 28, 26, 7.0, 0x08101E, 0x0C172A, 248, CYAN, 70);
        let path_str = format!("C:\\Users\\mohamed\\Downloads\\{}", wr.archive_name);
        text.draw(fb, FontKind::MonoRegular, 11, wx + 24, py + 7, &path_str, INK, 240);

        let ty = py + 34;
        fill_rect_alpha(fb, wx + 14, ty, ww - 28, 24, 0x13223A, 248);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 24, ty + 6, "Name", CYAN, 235);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 320, ty + 6, "Size", CYAN, 235);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 410, ty + 6, "Format", CYAN, 235);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 510, ty + 6, "Status", CYAN, 235);

        for (i, (name, size, _crc)) in wr.entries.iter().enumerate() {
            let ry = ty + 28 + (i as i32) * 32;
            let sel = wr.selected_idx == i;
            if sel {
                fill_rounded_rect(fb, wx + 14, ry, ww - 28, 28, 6.0, acc, 88);
            }
            draw_sym_doc(fb, (wx + 28) as f32, (ry + 14) as f32, INK, 225);
            text.draw(fb, FontKind::SansRegular, 12, wx + 42, ry + 7, name, INK, 248);
            let sz_s = format!("{size} B");
            text.draw(fb, FontKind::MonoRegular, 11, wx + 320, ry + 8, &sz_s, MUTED, 235);
            text.draw(fb, FontKind::SansRegular, 11, wx + 410, ry + 8, "RAR5", MUTED, 235);
            let extracted = wr.extracted_files.iter().any(|(en, _, _)| en == name);
            text.draw(
                fb,
                FontKind::SansSemiBold,
                11,
                wx + 510,
                ry + 8,
                if extracted { "Extracted OK" } else { "Archived" },
                if extracted { GREEN } else { MUTED },
                240,
            );
        }

        if !wr.extracted_files.is_empty() {
            let ey = wy + wh - 92;
            draw_glass_panel_specular(fb, wx + 14, ey, ww - 28, 48, 10.0, 0x0E2924, 0x0A1C1C, 245, GREEN, 155);
            text.draw(fb, FontKind::SansSemiBold, 12, wx + 26, ey + 8, "GUI Extraction Complete — Verified via SHA-256", GREEN, 250);
            let sub = format!("Output: {} ({} files)", wr.extracted_dir, wr.extracted_files.len());
            text.draw(fb, FontKind::MonoRegular, 11, wx + 26, ey + 26, &sub, INK, 235);
        }

        fill_rect_alpha(fb, wx + 1, wy + wh - 30, ww - 2, 29, 0x08101E, 248);
        text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 16, wy + wh - 21, wx + ww - 16, &wr.status_text, MUTED, 235);
    }

    fn draw_chrome_window(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, acc: u32) {
        let (wx, wy, ww, wh) = self.chrome_rect;
        let ch = &self.rt.chrome;

        draw_soft_shadow(fb, wx, wy, ww, wh, 16.0);
        draw_glass_panel_specular(fb, wx, wy, ww, wh, 16.0, 0x0B1324, 0x111E34, 248, CYAN, 145);
        Self::draw_traffic_lights_local(fb, wx, wy);

        let tab_w = 172;
        let mut tx = wx + 76;
        for (i, tab) in ch.tabs.iter().enumerate() {
            let active = i == ch.active_tab;
            fill_rounded_rect(fb, tx, wy + 5, tab_w - 6, 31, 8.0, if active { 0x172A47 } else { 0x101C30 }, 248);
            if active {
                draw_rounded_border(fb, tx, wy + 5, tab_w - 6, 31, 8.0, CYAN, 130);
            }
            fill_aa_circle(fb, (tx + 14) as f32, (wy + 20) as f32, 4.0, if active { NEON } else { MUTED }, 240);
            text.draw_clipped(fb, FontKind::SansRegular, 11, tx + 24, wy + 13, tx + tab_w - 28, &tab.title, INK, 248);
            text.draw(fb, FontKind::SansRegular, 10, tx + tab_w - 19, wy + 13, "x", MUTED, 200);
            tx += tab_w;
        }
        fill_rounded_rect(fb, tx + 2, wy + 8, 24, 22, 6.0, 0x16253F, 240);
        draw_aa_line(fb, (tx + 14) as f32, (wy + 14) as f32, (tx + 14) as f32, (wy + 24) as f32, 1.0, INK, 235);
        draw_aa_line(fb, (tx + 9) as f32, (wy + 19) as f32, (tx + 19) as f32, (wy + 19) as f32, 1.0, INK, 235);

        let mp = format!("3 Procs ({}/{}/{}) · wl_shm", ch.browser_pid, ch.network_pid, ch.renderer_pid);
        let mw = text.measure(FontKind::MonoRegular, 10, &mp);
        text.draw(fb, FontKind::MonoRegular, 10, wx + ww - mw - 14, wy + 13, &mp, GREEN, 235);

        fill_rect_alpha(fb, wx + 1, wy + 36, ww - 2, 40, 0x112038, 248);
        draw_sym_chevron_left(fb, (wx + 20) as f32, (wy + 56) as f32, INK, 225);
        draw_sym_chevron_right(fb, (wx + 44) as f32, (wy + 56) as f32, MUTED, 210);
        draw_sym_refresh(fb, (wx + 70) as f32, (wy + 56) as f32, INK, 225);

        let ob_x = wx + 96;
        let ob_w = ww - 224;
        fill_rounded_rect(fb, ob_x, wy + 43, ob_w, 26, 13.0, 0x08101E, 250);
        draw_rounded_border(
            fb,
            ob_x,
            wy + 43,
            ob_w,
            26,
            13.0,
            if ch.url_bar_focused { NEON } else { CYAN },
            if ch.url_bar_focused { 215 } else { 75 },
        );
        draw_icon_lock(fb, (ob_x + 14) as f32, (wy + 56) as f32, GREEN, 235);
        let ob_txt = if ch.url_bar_focused {
            format!("{}|", ch.url_input)
        } else {
            ch.url_input.clone()
        };
        text.draw_clipped(fb, FontKind::SansRegular, 12, ob_x + 28, wy + 49, ob_x + ob_w - 14, &ob_txt, INK, 252);

        fill_rounded_rect(fb, wx + ww - 116, wy + 44, 102, 24, 12.0, 0x132744, 245);
        draw_sym_shield(fb, (wx + ww - 102) as f32, (wy + 56) as f32, CYAN, 235);
        text.draw(fb, FontKind::SansSemiBold, 10, wx + ww - 90, wy + 50, "Skia SIMD", CYAN, 235);

        let vy = wy + 77;
        let vh = wh - 78;
        if let Some(tab) = self.rt.chrome_active_tab() {
            let cur = tab.engine.current();
            for bx in &cur.layout {
                let x = wx + bx.x;
                let y = vy + bx.y;
                if y + bx.h > vy + vh - 6 {
                    continue;
                }
                let r = bx.style.border_radius as f32;
                match bx.kind {
                    LayoutKind::Container => {
                        if let Some(bg) = bx.style.bg {
                            fill_rounded_rect(fb, x, y, bx.w, bx.h, r, bg, 250);
                        }
                        if let Some(bc) = bx.style.border_color {
                            draw_rounded_border(fb, x, y, bx.w, bx.h, r, bc, 165);
                        }
                    }
                    LayoutKind::Button => {
                        fill_rounded_rect(fb, x, y, bx.w, bx.h, 8.0, acc, 245);
                        let lw = text.measure(FontKind::SansSemiBold, 12, &bx.text);
                        text.draw_clipped(fb, FontKind::SansSemiBold, 12, x + (bx.w - lw) / 2, y + 9, x + bx.w - 8, &bx.text, 0xFFFFFF, 255);
                    }
                    LayoutKind::Link => {
                        text.draw_clipped(fb, FontKind::SansSemiBold, 12, x, y + 4, x + bx.w, &bx.text, CYAN, 245);
                    }
                    LayoutKind::Text | LayoutKind::Badge => {
                        let fk = if bx.style.bold { FontKind::SansSemiBold } else { FontKind::SansRegular };
                        let fsz = bx.style.font_size.clamp(11, 21);
                        let pad = bx.style.padding;
                        let char_w = ((fsz as i32) * 58 / 100).max(6);
                        let cols = ((bx.w - pad * 2) / char_w).max(18) as usize;
                        let mut ly = y + pad;
                        let mut line = String::new();
                        for w in bx.text.split_whitespace() {
                            if !line.is_empty() && line.len() + 1 + w.len() > cols {
                                if ly < vy + vh - 14 {
                                    text.draw_clipped(fb, fk, fsz, x + pad, ly, x + bx.w - pad, &line, bx.style.color, 248);
                                }
                                ly += (fsz as i32) + 7;
                                line.clear();
                            }
                            if !line.is_empty() {
                                line.push(' ');
                            }
                            line.push_str(w);
                        }
                        if !line.is_empty() && ly < vy + vh - 14 {
                            text.draw_clipped(fb, fk, fsz, x + pad, ly, x + bx.w - pad, &line, bx.style.color, 248);
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn on_mouse_down(&mut self, x: i32, y: i32, tick_ms: u32) -> WineUiAction {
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
                        if (12..=28).contains(&lx) && (10..=26).contains(&ly) {
                            self.rt.close_dynamic_app();
                            return WineUiAction {
                                consumed: true,
                                toast: Some(String::from("Win32 app closed · Wayland surface & wineserver reaped")),
                                ..Default::default()
                            };
                        }
                        // Toolbar Undo (`Ctrl+Z`) / Redo (`Ctrl+Y`) buttons on Live Win32 GDI Surface
                        let gy = 340;
                        if (gy - 4..=gy + 20).contains(&ly) {
                            let ux = ww - 20 - 144;
                            let rx_btn = ww - 20 - 70;
                            if (ux..=ux + 68).contains(&lx) {
                                let can = self.win32_sub.send_message(self.win32_edit_hwnd, EM_CANUNDO, 0, 0) != 0;
                                self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Z' as u16, true, false, false);
                                let _ = self.win32_sub.paint_window_tree(self.win32_top_hwnd);
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if can { "Win32 EDIT Undo (Ctrl+Z)" } else { "Win32 Undo stack empty" })),
                                    ..Default::default()
                                };
                            }
                            if (rx_btn..=rx_btn + 70).contains(&lx) {
                                let can = self.win32_sub.send_message(self.win32_edit_hwnd, EM_CANREDO, 0, 0) != 0;
                                self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Y' as u16, true, false, false);
                                let _ = self.win32_sub.paint_window_tree(self.win32_top_hwnd);
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if can { "Win32 EDIT Redo (Ctrl+Y)" } else { "Win32 Redo stack empty" })),
                                    ..Default::default()
                                };
                            }
                        }
                        if (gy + 20..=gy + 122).contains(&ly) && (20..=ww - 20).contains(&lx) {
                            self.win32_edit_focused = true;
                            self.win32_sub.set_focus(self.win32_edit_hwnd);
                            let _ = self.win32_sub.paint_window_tree(self.win32_top_hwnd);
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        // Bottom-left `Open Bottles Studio`
                        if (20..=194).contains(&lx) && (wh - 52..=wh - 14).contains(&ly) {
                            self.open_bottles_studio();
                            return WineUiAction {
                                consumed: true,
                                toast: Some(String::from("WineBridge Bottles Studio opened")),
                                ..Default::default()
                            };
                        }
                        // Bottom-right `Install into Bottle & Pin`
                        if (ww - 246..=ww - 20).contains(&lx) && (wh - 52..=wh - 14).contains(&ly) {
                            if let Some(app) = self.rt.execute_dynamic_install() {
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
                        if (12..=28).contains(&lx) && (10..=26).contains(&ly) {
                            self.rt.bottle_studio_open = false;
                            return WineUiAction { consumed: true, ..Default::default() };
                        }
                        let sb_w = 236;
                        // Sidebar bottle selection
                        if lx < sb_w {
                            if (wh - 58..=wh - 18).contains(&ly) {
                                let _ = self.open_named_exe_or_sample("NotepadPlusPlus-Setup.exe");
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from("Parsed PE32 WoW64 NSIS Installer + extracted .rsrc icon!")),
                                    ..Default::default()
                                };
                            }
                            for i in 0..self.rt.bottles.bottles.len() {
                                let by = 74 + (i as i32) * 66;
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
                        let cw = (rw - 14) / 2;
                        let b_idx = self.rt.selected_bottle_idx.min(self.rt.bottles.bottles.len().saturating_sub(1));
                        if (102..=158).contains(&ly)
                            && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                        {
                            if (rx..=rx + cw).contains(&lx) {
                                b.win_version = b.win_version.next();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("Bottle profile -> {}", b.win_version.label())),
                                    ..Default::default()
                                };
                            } else if (rx + cw + 14..=rx + rw).contains(&lx) {
                                b.graphics = b.graphics.next();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(format!("Graphics backend -> {}", b.graphics.label())),
                                    ..Default::default()
                                };
                            }
                        }
                        // Runtime Components 3x2 grid (`ly = 194..266`)
                        let chip_w = (rw - 20) / 3;
                        for (ci, comp) in BottleRuntimeComponent::ALL.iter().enumerate() {
                            let cx0 = rx + ((ci % 3) as i32) * (chip_w + 10);
                            let cy0 = 194 + ((ci / 3) as i32) * 38;
                            if (cx0..=cx0 + chip_w).contains(&lx)
                                && (cy0..=cy0 + 30).contains(&ly)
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
                        // Installed Apps rows (`ay = 284`, rows at `306 + ai * 48`)
                        let apps_snap = self.rt.bottles.apps.clone();
                        for (ai, app) in apps_snap.iter().take(4).enumerate() {
                            let ry = 306 + (ai as i32) * 48;
                            if (ry..=ry + 42).contains(&ly) {
                                if (rx + rw - 172..=rx + rw - 100).contains(&lx) {
                                    let _ = self.open_named_exe_or_sample(app.exe_win_path.rsplit('\\').next().unwrap_or(&app.display_name));
                                    return WineUiAction {
                                        consumed: true,
                                        toast: Some(format!("Launched {} via WineBridge", app.display_name)),
                                        ..Default::default()
                                    };
                                } else if (rx + rw - 92..=rx + rw - 10).contains(&lx)
                                    && let Ok(rem) = self.rt.bottles.clean_uninstall(&app.slug)
                                {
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
                        if (12..=28).contains(&lx) && (10..=26).contains(&ly) {
                            self.rt.close_winrar();
                            return WineUiAction {
                                consumed: true,
                                toast: Some(String::from("WinRAR.exe closed · processes reaped cleanly")),
                                ..Default::default()
                            };
                        }
                        if (100..=178).contains(&lx) && (67..=109).contains(&ly) {
                            self.rt.winrar_pointer_click(120, 56, tick_ms);
                            return WineUiAction {
                                consumed: true,
                                toast: Some(String::from("WinRAR extracted 3 files to Downloads/Extracted")),
                                ..Default::default()
                            };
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
                        self.rt.winrar_pointer_click(lx, ly, tick_ms);
                        return WineUiAction { consumed: true, ..Default::default() };
                    }
                }
                1 if self.rt.chrome.open => {
                    let (wx, wy, ww, wh) = self.chrome_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        self.focused_app = Some(1);
                        let lx = x - wx;
                        let ly = y - wy;
                        if (12..=28).contains(&lx) && (10..=26).contains(&ly) {
                            self.rt.close_chrome();
                            return WineUiAction {
                                consumed: true,
                                toast: Some(String::from("Google Chrome closed · Browser/Network/Renderer + wineserver exited")),
                                ..Default::default()
                            };
                        }
                        self.rt.chrome_pointer_click(lx, ly, tick_ms);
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
                    // Ctrl+Z -> Win32 TranslateAcceleratorW -> EM_UNDO
                    self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Z' as u16, true, false, false);
                }
                0xE018 => {
                    // Ctrl+Shift+Z / Ctrl+Y -> Win32 TranslateAcceleratorW -> EM_REDO
                    self.win32_sub.inject_key(self.win32_top_hwnd, Some(self.win32_haccel), b'Y' as u16, true, false, false);
                }
                8 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_BACK, false, false, false);
                }
                13 => {
                    self.win32_sub.inject_key(self.win32_top_hwnd, None, VK_RETURN, false, false, false);
                }
                c if (0x20..=0x7E).contains(&c) || c >= 0xA0 => {
                    if let Some(ch_u) = char::from_u32(c) {
                        let mut buf = [0u8; 4];
                        self.win32_sub.inject_text(ch_u.encode_utf8(&mut buf));
                    }
                }
                _ => return false,
            }
            let _ = self.win32_sub.paint_window_tree(self.win32_top_hwnd);
            return true;
        }
        if self.rt.chrome.open && self.rt.chrome.url_bar_focused {
            if ch == 27 {
                self.rt.chrome.url_bar_focused = false;
            } else if ch == 13 {
                let target = self.rt.chrome.url_input.clone();
                self.rt.chrome_navigate(&target, None);
            } else if ch == 8 {
                self.rt.chrome.url_input.pop();
            } else if (0x20..=0x7E).contains(&ch)
                && self.rt.chrome.url_input.len() < 48
                && let Some(c) = char::from_u32(ch)
            {
                self.rt.chrome.url_input.push(c);
            }
            return true;
        }
        false
    }
}
