// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS — Sleek Frosted-Glass **`Bottles`** Management Studio & Dual-Tier Live Runner Window.
//!
//! Reference architecture: `github.com/bottlesdevs/Bottles` (`Software`, `Gaming`, `Sandbox`
//! templates, `Run Executable...`, `Installed Programs`, `DLL Overrides & Dependencies`,
//! `Snapshot / Reset Bottle`, `Task Manager / Kill Processes`).
//!
//! - Zero filename/URL whitelists, zero synthetic sample PEs, zero fake WinRAR/Chrome windows,
//!   and zero fake Win32 EDIT demo boxes.
//! - Uses **one shared layout struct** (`StudioLayout` / `RunnerLayout`) between `draw_*` and
//!   `on_mouse_down` so hit-testing and rendering can never drift (fixes audit D12).
//! - Exposes exact inner `client_rect` coordinates (`client_rect()`) so `TryLive.tsx` overlays the
//!   live interactive **Tier A WASM x86 (`v86`)** or **Tier B Server Wine64 WebSocket** canvas
//!   pixel-for-pixel inside the movable/resizable Prism window.

use ammqr_core::pe_loader::{IconRgba, PeArch, PeGuardBlock};
use ammqr_core::win_installer::{
    BottleEnvironment, BottleRuntimeComponent, InstalledWinApp, WineBottle, json_escape_str,
};
use ammqr_core::wine_wayland::{RunnerBridgeStatus, WineProcRole, WineWaylandRuntime};

use crate::gfx::{blit_rgba_squircle_icon, draw_aa_line, draw_rounded_border, draw_soft_shadow, draw_subtle_shadow, draw_sym_doc, draw_sym_refresh, draw_sym_shield, fill_aa_circle, fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{draw_neutral_btn_themed, draw_toggle_themed};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UiRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl UiRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && px <= self.x + self.w
            && py >= self.y
            && py <= self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudioTab {
    Overview = 0,
    InstalledPrograms = 1,
    DllsAndDeps = 2,
    TaskManager = 3,
}

impl StudioTab {
    #[allow(dead_code)]
    pub const ALL: [Self; 4] = [
        Self::Overview,
        Self::InstalledPrograms,
        Self::DllsAndDeps,
        Self::TaskManager,
    ];

    pub fn label(self, tr: bool) -> &'static str {
        match (self, tr) {
            (Self::Overview, false) => "Overview",
            (Self::Overview, true) => "Genel Bakış",
            (Self::InstalledPrograms, false) => "Programs",
            (Self::InstalledPrograms, true) => "Programlar",
            (Self::DllsAndDeps, false) => "DLLs & Deps",
            (Self::DllsAndDeps, true) => "DLL & Bileşen",
            (Self::TaskManager, false) => "Processes",
            (Self::TaskManager, true) => "İşlemler",
        }
    }
}

/// Real magic-byte verified PE/MSI candidate discovered in `FilesEngine` (e.g. `~/Downloads`).
#[derive(Clone, Debug)]
pub struct VfsExeCandidate {
    pub node_id: u32,
    pub filename: String,
    #[allow(dead_code)]
    pub location_label: String,
    pub size_bytes: u64,
    pub arch: PeArch,
    pub icon_rgba: Option<IconRgba>,
}

#[derive(Default)]
pub struct WineUiAction {
    pub consumed: bool,
    pub toast: Option<String>,
    pub launch_vfs_node: Option<u32>,
    pub launch_installed_slug: Option<String>,
    pub installed_app: Option<InstalledWinApp>,
    pub uninstalled_app: Option<InstalledWinApp>,
    pub reset_removed_apps: Vec<InstalledWinApp>,
    pub blocked_security: Option<PeGuardBlock>,
}

/// Single source of truth for EVERY interactive element inside `Bottles` Management Studio!
struct StudioLayout {
    close_btn: UiRect,
    min_btn: UiRect,
    max_btn: UiRect,
    title_drag: UiRect,
    sidebar_w: i32,
    bottle_rows: Vec<(usize, UiRect)>,
    template_pills: [(BottleEnvironment, UiRect); 3],
    sidebar_run_btn: UiRect,
    tabs: [(StudioTab, UiRect); 4],
    // Overview tab controls
    hero_run_btn: UiRect,
    vfs_rows: Vec<(u32, UiRect)>,
    win_ver_card: UiRect,
    gfx_card: UiRect,
    retina_card: UiRect,
    ntsync_card: UiRect,
    snap_btn: UiRect,
    reset_btn: UiRect,
    // Installed Programs tab controls
    app_rows: Vec<(String, UiRect, UiRect, UiRect)>, // (slug, card, launch_btn, uninstall_btn)
    // DLLs & Deps tab controls
    dll_chips: Vec<(&'static str, UiRect)>,
    comp_chips: Vec<(BottleRuntimeComponent, UiRect)>,
    // Task Manager tab controls
    kill_all_btn: UiRect,
    proc_rows: Vec<(u32, UiRect, Option<UiRect>)>, // (pid, row_rect, kill_btn)
}

/// Single source of truth for EVERY interactive element inside the `Bottles` Live Runner window!
struct RunnerLayout {
    close_btn: UiRect,
    min_btn: UiRect,
    max_btn: UiRect,
    title_drag: UiRect,
    bottles_btn: UiRect,
    register_btn: Option<UiRect>,
    kill_btn: UiRect,
    info_strip: UiRect,
    /// Exact client canvas rectangle exported via `wasm_bottle_client_rect_x/y/w/h()`.
    client_rect: UiRect,
}

const WIN_RUNNER: u8 = 2;
const WIN_STUDIO: u8 = 3;

pub struct WinePrismUiState {
    pub rt: WineWaylandRuntime,
    pub dynamic_rect: (i32, i32, i32, i32),
    pub studio_rect: (i32, i32, i32, i32),
    pub prev_runner_rect: Option<(i32, i32, i32, i32)>,
    pub prev_studio_rect: Option<(i32, i32, i32, i32)>,
    pub focused_app: Option<u8>,
    pub drag_state: Option<(u8, i32, i32)>,
    #[allow(clippy::type_complexity)]
    pub resize_state: Option<(u8, u8, i32, i32, (i32, i32, i32, i32))>, // (which, edge_mask 1=L 2=R 4=T 8=B, sx, sy, orig_rect)
    pub runner_minimized: bool,
    pub runner_user_dragged: bool,
    pub runner_remote_resizable: bool,
    pub last_title_click_ms: u32,
    pub last_title_click_which: Option<u8>,
    pub studio_tab: StudioTab,
    pub vfs_candidates: Vec<VfsExeCandidate>,
    pub show_exe_picker: bool,
    pub apps_scroll: usize,
    pub console_scroll: usize,
}

impl Default for WinePrismUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl WinePrismUiState {
    pub fn new() -> Self {
        Self {
            rt: WineWaylandRuntime::new(),
            dynamic_rect: (212, 54, 856, 548),
            studio_rect: (172, 48, 936, 568),
            prev_runner_rect: None,
            prev_studio_rect: None,
            focused_app: None,
            drag_state: None,
            resize_state: None,
            runner_minimized: false,
            runner_user_dragged: false,
            runner_remote_resizable: true,
            last_title_click_ms: 0,
            last_title_click_which: None,
            studio_tab: StudioTab::Overview,
            vfs_candidates: Vec::new(),
            show_exe_picker: false,
            apps_scroll: 0,
            console_scroll: 0,
        }
    }

    pub fn sync_vfs_candidates(&mut self, list: Vec<VfsExeCandidate>) {
        self.vfs_candidates = list;
    }

    pub fn runner_is_open(&self) -> bool {
        !self.runner_minimized && self.rt.dynamic_app.as_ref().is_some_and(|d| d.open)
    }

    pub fn runner_is_alive(&self) -> bool {
        self.rt.dynamic_app.as_ref().is_some_and(|d| d.open)
    }

    pub fn restore_runner(&mut self) {
        if self.runner_is_alive() {
            self.runner_minimized = false;
            self.focused_app = Some(WIN_RUNNER);
        }
    }

    pub fn has_open_window(&self) -> bool {
        self.runner_is_open() || self.rt.bottle_studio_open
    }

    /// Exact client viewport `(x, y, w, h)` of the frosted `Bottles` Runner window for
    /// `TryLive.tsx` to overlay Tier A (`v86` WASM x86) or Tier B (`Wine64` WebSocket) canvas.
    pub fn runner_client_rect(&self) -> UiRect {
        if !self.runner_is_open() {
            return UiRect::default();
        }
        self.compute_runner_layout().client_rect
    }

    pub fn runner_is_topmost_within_wine(&self) -> bool {
        self.runner_is_open()
            && (!self.rt.bottle_studio_open || self.focused_app == Some(WIN_RUNNER))
    }

    pub fn focus_runner(&mut self) {
        if self.runner_is_alive() {
            self.runner_minimized = false;
            self.focused_app = Some(WIN_RUNNER);
        }
    }

    pub fn is_seamless_mode(&self) -> bool {
        self.rt.dynamic_app.as_ref().is_some_and(|w| {
            matches!(
                w.bridge_status,
                RunnerBridgeStatus::Connecting
                    | RunnerBridgeStatus::LiveWine64Stream { .. }
                    | RunnerBridgeStatus::LiveWasmX86 { .. }
            )
        })
    }

    /// Snaps the native Ammqr OS Prism frame tightly around the real Win32 window's rootless bounds
    /// (e.g. 444x205 for 7-Zip Setup, 458x444 for PuTTY, 760x500 for 7-Zip File Manager) with zero
    /// black Xvfb box or duplicate Windows/Openbox titlebar!
    pub fn sync_remote_window_geom(
        &mut self,
        win_w: i32,
        win_h: i32,
        title: &str,
        resizable: bool,
        min_y: i32,
        dock_top: i32,
    ) {
        self.runner_remote_resizable = resizable;
        if let Some(ref mut win) = self.rt.dynamic_app {
            let clean = title.trim();
            if !clean.is_empty() {
                win.title = clean.to_string();
            }
        }
        if win_w >= 120 && win_h >= 80 && self.resize_state.is_none() {
            let max_w = (crate::gfx::view_w() as i32 - 40).max(480);
            let max_h = (dock_top - min_y - 12).clamp(260, 628);
            let target_w = (win_w + 4).clamp(320, max_w);
            let target_h = (win_h + 42).clamp(180, max_h);
            let (cur_x, cur_y, cur_w, cur_h) = self.dynamic_rect;
            if (cur_w - target_w).abs() > 3 || (cur_h - target_h).abs() > 3 {
                let nx = if self.runner_user_dragged {
                    cur_x.clamp(16, (crate::gfx::view_w() as i32 - target_w - 16).max(16))
                } else {
                    ((crate::gfx::view_w() as i32 - target_w) / 2).clamp(16, (crate::gfx::view_w() as i32 - target_w - 16).max(16))
                };
                let ny = if self.runner_user_dragged {
                    cur_y.clamp(min_y + 4, (dock_top - target_h - 8).max(min_y + 4))
                } else {
                    (min_y + ((dock_top - min_y - target_h) / 2).max(10))
                        .clamp(min_y + 4, (dock_top - target_h - 8).max(min_y + 4))
                };
                self.dynamic_rect = (nx, ny, target_w, target_h);
            }
        }
    }

    pub fn close_runner_from_host(&mut self) {
        if let Some(win) = self.rt.dynamic_app.take() {
            self.rt.wineserver.terminate_pid(win.pid);
        }
        self.runner_user_dragged = false;
        self.resize_state = None;
        self.recompute_focus();
    }

    pub fn blur_focus(&mut self) {
        self.drag_state = None;
        self.resize_state = None;
    }

    pub fn close_all_windows(&mut self) {
        self.rt.close_dynamic_app();
        self.rt.bottle_studio_open = false;
        self.show_exe_picker = false;
        self.focused_app = None;
        self.blur_focus();
    }

    pub fn close_focused_window(&mut self) -> Option<&'static str> {
        let target = self.focused_app.or_else(|| {
            if self.runner_is_open() {
                Some(WIN_RUNNER)
            } else if self.rt.bottle_studio_open {
                Some(WIN_STUDIO)
            } else {
                None
            }
        })?;
        match target {
            WIN_RUNNER => {
                self.rt.close_dynamic_app();
                self.recompute_focus();
                Some("Bottle runner closed")
            }
            _ => {
                self.rt.bottle_studio_open = false;
                self.show_exe_picker = false;
                self.recompute_focus();
                Some("Bottles closed")
            }
        }
    }

    fn recompute_focus(&mut self) {
        self.focused_app = if self.runner_is_open() {
            Some(WIN_RUNNER)
        } else if self.rt.bottle_studio_open {
            Some(WIN_STUDIO)
        } else {
            None
        };
    }

    pub fn active_title(&self) -> Option<&str> {
        match self.focused_app? {
            WIN_RUNNER => self
                .rt
                .dynamic_app
                .as_ref()
                .filter(|d| d.open)
                .map(|d| d.product_name.as_str()),
            WIN_STUDIO if self.rt.bottle_studio_open => Some("Bottles"),
            _ => None,
        }
    }

    pub fn hit_test_any(&self, x: i32, y: i32) -> bool {
        let checks = [
            (self.runner_is_open(), self.dynamic_rect),
            (self.rt.bottle_studio_open, self.studio_rect),
        ];
        checks.iter().any(|&(open, (wx, wy, ww, wh))| {
            open && (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y)
        })
    }

    pub fn open_bottles_studio(&mut self) {
        self.rt.bottle_studio_open = true;
        self.focused_app = Some(WIN_STUDIO);
    }

    pub fn selected_bottle_slug(&self) -> String {
        let idx = self
            .rt
            .selected_bottle_idx
            .min(self.rt.bottles.bottles.len().saturating_sub(1));
        self.rt
            .bottles
            .bottles
            .get(idx)
            .map(|b| b.slug.clone())
            .unwrap_or_else(|| String::from("software"))
    }

    /// Validates, parses, and stages a real PE32/PE32+/MSI binary buffer inside the Runner window.
    pub fn open_exe_bytes_checked(
        &mut self,
        filename: &str,
        bytes: &[u8],
        bottle_override: Option<&str>,
    ) -> Result<u32, PeGuardBlock> {
        let pid = self
            .rt
            .launch_pe_bytes_in_bottle(filename, bytes, bottle_override)?;
        self.focused_app = Some(WIN_RUNNER);
        self.console_scroll = 0;
        Ok(pid)
    }

    /// Backwards-compatible helper returning `Result<u32, &'static str>`.
    pub fn open_any_exe_bytes(&mut self, filename: &str, bytes: &[u8]) -> Result<u32, &'static str> {
        self.open_exe_bytes_checked(filename, bytes, None)
            .map_err(|_| "Blocked or invalid PE/MSI binary")
    }

    /// Opens a seamless rootless Wine64 runner window immediately for a server-streamed URL installer
    /// (e.g., 250 MiB Visual Studio Code via `POST /api/v1/bottle/sessions/from-url`) using ZERO browser RAM!
    pub fn open_remote_url_runner(&mut self, display_name: &str, filename: &str) {
        let bottle_slug = self.selected_bottle_slug();
        let pid = self
            .rt
            .wineserver
            .spawn_bottle_process(&bottle_slug, filename, "x64", 128);
        self.rt.jail.bind_pid(&bottle_slug, pid);
        self.rt.dynamic_app = Some(ammqr_core::wine_wayland::DynamicWin32Window {
            open: true,
            pid,
            title: format!("{display_name} — Wine64 Bottle"),
            exe_filename: filename.to_string(),
            installed_win_path: None,
            bottle_slug,
            arch: ammqr_core::pe_loader::PeArch::X86_64,
            flavor: ammqr_core::pe_loader::ExeFlavor::NativeGui,
            product_name: display_name.to_string(),
            publisher: String::from("Official Upstream (Direct Bottle Stream)"),
            version: String::from("Latest"),
            entry_rva: 0,
            section_count: 0,
            file_size: 0,
            sha256_prefix: String::from("streamed"),
            dll_imports: Vec::new(),
            security_summary: String::from("Direct server-side Wine64 Bottle stream (0 MiB browser RAM)"),
            icon_rgba: None,
            console_lines: vec![
                format!("[bottles] Streaming '{filename}' directly into Wine64 Bottle..."),
                String::from("[bridge] Connecting live 60 FPS rootless window stream..."),
            ],
            pending_install: None,
            installed_done: false,
            bridge_status: RunnerBridgeStatus::Connecting,
        });
        self.runner_minimized = false;
        self.focused_app = Some(WIN_RUNNER);
        self.console_scroll = 0;
    }

    /// Opens an already-registered Bottle program by `slug` / `display_name` / `exe_win_path`.
    pub fn open_installed_bottle_app(&mut self, query: &str) -> Result<u32, &'static str> {
        let pid = self.rt.launch_installed_app(query)?;
        self.focused_app = Some(WIN_RUNNER);
        self.console_scroll = 0;
        Ok(pid)
    }

    #[allow(dead_code)]
    pub fn set_bridge_status(&mut self, code: u32, fps: u32) {
        if let Some(ref mut win) = self.rt.dynamic_app {
            win.bridge_status = RunnerBridgeStatus::from_host_code(code, fps);
        }
    }

    fn toggle_maximize_wine(&mut self, which: u8, min_y: i32, dock_top: i32) {
        let max_h = (dock_top - min_y - 10).clamp(440, 624);
        let full = (24, min_y, crate::gfx::view_w() as i32 - 48, max_h);
        if which == WIN_RUNNER {
            if let Some(prev) = self.prev_runner_rect.take() {
                self.dynamic_rect = prev;
            } else {
                self.prev_runner_rect = Some(self.dynamic_rect);
                self.dynamic_rect = full;
            }
        } else if let Some(prev) = self.prev_studio_rect.take() {
            self.studio_rect = prev;
        } else {
            self.prev_studio_rect = Some(self.studio_rect);
            self.studio_rect = full;
        }
    }

    pub fn on_mouse_move(&mut self, x: i32, y: i32, min_y: i32, dock_top: i32) -> bool {
        if let Some((which, mask, sx, sy, (ox, oy, ow, oh))) = self.resize_state {
            let vw = crate::gfx::view_w() as i32;
            let dx = x - sx;
            let dy = y - sy;
            let (min_w, min_h) = if which == WIN_RUNNER { (320, 200) } else { (680, 420) };
            let mut nx = ox;
            let mut ny = oy;
            let mut nw = ow;
            let mut nh = oh;
            if (mask & 2) != 0 {
                nw = (ow + dx).clamp(min_w, (vw - ox - 10).max(min_w));
            }
            if (mask & 1) != 0 {
                let max_dx = ow - min_w;
                let clamped_dx = dx.clamp(10 - ox, max_dx);
                nx = ox + clamped_dx;
                nw = ow - clamped_dx;
            }
            if (mask & 8) != 0 {
                nh = (oh + dy).clamp(min_h, (dock_top - oy - 8).max(min_h));
            }
            if (mask & 4) != 0 {
                let max_dy = oh - min_h;
                let clamped_dy = dy.clamp(min_y - oy, max_dy);
                ny = oy + clamped_dy;
                nh = oh - clamped_dy;
            }
            if which == WIN_RUNNER {
                self.dynamic_rect = (nx, ny, nw, nh);
            } else {
                self.studio_rect = (nx, ny, nw, nh);
            }
            return true;
        }
        if let Some((which, ox, oy)) = self.drag_state {
            let r = if which == WIN_RUNNER {
                self.runner_user_dragged = true;
                &mut self.dynamic_rect
            } else {
                &mut self.studio_rect
            };
            let max_x = (crate::gfx::view_w() as i32 - r.2 - 12).max(12);
            let max_y = (dock_top - 48).max(min_y);
            r.0 = (x - ox).clamp(12, max_x);
            r.1 = (y - oy).clamp(min_y, max_y);
            return true;
        }
        false
    }

    pub fn on_mouse_up(&mut self) {
        self.drag_state = None;
        self.resize_state = None;
    }

    pub fn on_mouse_wheel(&mut self, x: i32, y: i32, delta_y: i32) -> bool {
        let mut order: Vec<u8> = vec![WIN_RUNNER, WIN_STUDIO];
        if let Some(f) = self.focused_app {
            order.retain(|&v| v != f);
            order.insert(0, f);
        }
        for which in order {
            match which {
                WIN_STUDIO if self.rt.bottle_studio_open => {
                    let (wx, wy, ww, wh) = self.studio_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        let max_s = self.rt.bottles.apps.len().saturating_sub(5);
                        if delta_y > 0 {
                            self.apps_scroll = (self.apps_scroll + 1).min(max_s);
                        } else {
                            self.apps_scroll = self.apps_scroll.saturating_sub(1);
                        }
                        return true;
                    }
                }
                WIN_RUNNER if self.runner_is_open() => {
                    let (wx, wy, ww, wh) = self.dynamic_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        let total = self
                            .rt
                            .dynamic_app
                            .as_ref()
                            .map(|d| d.console_lines.len())
                            .unwrap_or(0);
                        let max_s = total.saturating_sub(4);
                        if delta_y < 0 {
                            self.console_scroll = (self.console_scroll + 1).min(max_s);
                        } else {
                            self.console_scroll = self.console_scroll.saturating_sub(1);
                        }
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }

    pub fn on_key_char(&mut self, ch: u32) -> bool {
        if ch == 27 && self.show_exe_picker {
            self.show_exe_picker = false;
            return true;
        }
        false
    }

    // =========================================================================
    // SHARED GEOMETRY LAYOUT BUILDERS (ZERO DRAW/HIT-TEST MISMATCH)
    // =========================================================================

    fn compute_runner_layout(&self) -> RunnerLayout {
        let (wx, wy, ww, wh) = self.dynamic_rect;
        let seamless = self.is_seamless_mode();
        let has_register = !seamless
            && self
                .rt
                .dynamic_app
                .as_ref()
                .is_some_and(|d| d.pending_install.is_some() && !d.installed_done);

        let (kill_btn, bottles_btn, register_btn, drag_right, info_strip, client_rect) = if seamless {
            // Pure native Ammqr OS window chrome: zero debug info strip, zero red Kill banner!
            let b_btn = UiRect::new(wx + ww - 82, wy + 7, 70, 26);
            let drag_r = b_btn.x - 8;
            let cr = UiRect::new(wx + 2, wy + 40, (ww - 4).max(160), (wh - 42).max(120));
            (UiRect::default(), b_btn, None, drag_r, UiRect::default(), cr)
        } else {
            let k_btn = UiRect::new(wx + ww - 80, wy + 8, 66, 26);
            let b_btn = UiRect::new(k_btn.x - 86, wy + 8, 78, 26);
            let r_btn = has_register.then(|| UiRect::new(b_btn.x - 132, wy + 8, 124, 26));
            let drag_r = r_btn.map(|r| r.x - 8).unwrap_or(b_btn.x - 8);
            let strip = UiRect::new(wx + 10, wy + 46, ww - 20, 42);
            let cr = UiRect::new(wx + 10, wy + 94, ww - 20, (wh - 104).max(160));
            (k_btn, b_btn, r_btn, drag_r, strip, cr)
        };

        RunnerLayout {
            close_btn: UiRect::new(wx + 12, wy + 10, 20, 22),
            min_btn: UiRect::new(wx + 33, wy + 10, 19, 22),
            max_btn: UiRect::new(wx + 53, wy + 10, 19, 22),
            title_drag: UiRect::new(wx + 76, wy, (drag_right - (wx + 76)).max(40), 40),
            bottles_btn,
            register_btn,
            kill_btn,
            info_strip,
            client_rect,
        }
    }

    fn compute_studio_layout(&self) -> StudioLayout {
        let (wx, wy, ww, wh) = self.studio_rect;
        let sidebar_w = 236;

        // Sidebar bottles list
        let mut bottle_rows = Vec::new();
        let max_bottle_y = wy + wh - 134;
        for i in 0..self.rt.bottles.bottles.len() {
            let ry = wy + 72 + (i as i32) * 58;
            if ry + 52 > max_bottle_y {
                break;
            }
            bottle_rows.push((i, UiRect::new(wx + 12, ry, sidebar_w - 24, 52)));
        }

        // Sidebar "+ New Bottle" template pills (`Software` | `Gaming` | `Sandbox`)
        let tpl_y = wy + wh - 94;
        let tpl_w = (sidebar_w - 24 - 12) / 3;
        let template_pills = [
            (
                BottleEnvironment::Software,
                UiRect::new(wx + 12, tpl_y, tpl_w, 26),
            ),
            (
                BottleEnvironment::Gaming,
                UiRect::new(wx + 12 + tpl_w + 6, tpl_y, tpl_w, 26),
            ),
            (
                BottleEnvironment::Sandbox,
                UiRect::new(wx + 12 + (tpl_w + 6) * 2, tpl_y, tpl_w, 26),
            ),
        ];

        let sidebar_run_btn = UiRect::new(wx + 12, wy + wh - 50, sidebar_w - 24, 36);

        // Right Stage Coordinates
        let rx = wx + sidebar_w + 20;
        let rw = ww - sidebar_w - 40;

        // Top Stage Segmented Tabs (`wy + 92`)
        let tab_y = wy + 92;
        let tab_w = (rw - 18) / 4;
        let tabs = [
            (StudioTab::Overview, UiRect::new(rx, tab_y, tab_w, 30)),
            (
                StudioTab::InstalledPrograms,
                UiRect::new(rx + tab_w + 6, tab_y, tab_w, 30),
            ),
            (
                StudioTab::DllsAndDeps,
                UiRect::new(rx + (tab_w + 6) * 2, tab_y, tab_w, 30),
            ),
            (
                StudioTab::TaskManager,
                UiRect::new(rx + (tab_w + 6) * 3, tab_y, tab_w, 30),
            ),
        ];

        // 1. Overview Tab Controls
        let body_y = tab_y + 42;
        let hero_run_btn = UiRect::new(rx + rw - 178, wy + 50, 178, 32);

        let mut vfs_rows = Vec::new();
        let vfs_list_y = body_y + 22;
        let max_vfs = if self.show_exe_picker { 5 } else { 2 };
        for (vi, cand) in self.vfs_candidates.iter().take(max_vfs).enumerate() {
            let cy = vfs_list_y + (vi as i32) * 40;
            vfs_rows.push((cand.node_id, UiRect::new(rx, cy, rw, 36)));
        }
        let after_vfs_y = if self.vfs_candidates.is_empty() {
            body_y + 66
        } else {
            vfs_list_y + (self.vfs_candidates.len().min(max_vfs) as i32) * 40 + 10
        };

        let half_w = (rw - 12) / 2;
        let win_ver_card = UiRect::new(rx, after_vfs_y, half_w, 50);
        let gfx_card = UiRect::new(rx + half_w + 12, after_vfs_y, half_w, 50);

        let opt_y = after_vfs_y + 58;
        let retina_card = UiRect::new(rx, opt_y, half_w, 36);
        let ntsync_card = UiRect::new(rx + half_w + 12, opt_y, half_w, 36);

        let life_y = (wy + wh - 54).max(opt_y + 46);
        let snap_btn = UiRect::new(rx, life_y, half_w, 34);
        let reset_btn = UiRect::new(rx + half_w + 12, life_y, half_w, 34);

        // 2. Installed Programs Tab Controls
        let mut app_rows = Vec::new();
        let total_apps = self.rt.bottles.apps.len();
        let scroll = self.apps_scroll.min(total_apps.saturating_sub(6));
        let list_w = if total_apps > 6 { rw - 10 } else { rw };
        for (vi, app) in self.rt.bottles.apps.iter().skip(scroll).take(6).enumerate() {
            let ry = body_y + 22 + (vi as i32) * 54;
            if ry + 48 > wy + wh - 20 {
                break;
            }
            let card = UiRect::new(rx, ry, list_w, 48);
            let launch_btn = UiRect::new(rx + list_w - 172, ry + 10, 76, 28);
            let uninst_btn = UiRect::new(rx + list_w - 88, ry + 10, 78, 28);
            app_rows.push((app.slug.clone(), card, launch_btn, uninst_btn));
        }

        // 3. DLL Overrides & Runtime Dependencies Tab Controls
        let mut dll_chips = Vec::new();
        let d_col_w = (rw - 12) / 2;
        for (di, &dll) in WineBottle::MANAGED_DLL_KEYS.iter().enumerate() {
            let dx = rx + ((di % 2) as i32) * (d_col_w + 12);
            let dy = body_y + 22 + ((di / 2) as i32) * 36;
            dll_chips.push((dll, UiRect::new(dx, dy, d_col_w, 30)));
        }

        let deps_hdr_y = body_y + 22 + 3 * 36 + 16;
        let mut comp_chips = Vec::new();
        let c_col_w = (rw - 16) / 3;
        for (ci, &comp) in BottleRuntimeComponent::ALL.iter().enumerate() {
            let cx = rx + ((ci % 3) as i32) * (c_col_w + 8);
            let cy = deps_hdr_y + 22 + ((ci / 3) as i32) * 40;
            comp_chips.push((comp, UiRect::new(cx, cy, c_col_w, 34)));
        }

        // 4. Task Manager / Kill Wine Processes Tab Controls
        let kill_all_btn = UiRect::new(rx + rw - 196, body_y, 196, 32);
        let mut proc_rows = Vec::new();
        for (pi, proc_entry) in self.rt.wineserver.processes.iter().take(7).enumerate() {
            let py = body_y + 44 + (pi as i32) * 44;
            if py + 38 > wy + wh - 20 {
                break;
            }
            let row = UiRect::new(rx, py, rw, 38);
            let kbtn = (proc_entry.role != WineProcRole::WineServer)
                .then(|| UiRect::new(rx + rw - 82, py + 6, 72, 26));
            proc_rows.push((proc_entry.pid, row, kbtn));
        }

        StudioLayout {
            close_btn: UiRect::new(wx + 12, wy + 10, 20, 22),
            min_btn: UiRect::new(wx + 33, wy + 10, 19, 22),
            max_btn: UiRect::new(wx + 53, wy + 10, 19, 22),
            title_drag: UiRect::new(wx + 76, wy, ww - 84, 41),
            sidebar_w,
            bottle_rows,
            template_pills,
            sidebar_run_btn,
            tabs,
            hero_run_btn,
            vfs_rows,
            win_ver_card,
            gfx_card,
            retina_card,
            ntsync_card,
            snap_btn,
            reset_btn,
            app_rows,
            dll_chips,
            comp_chips,
            kill_all_btn,
            proc_rows,
        }
    }

    // =========================================================================
    // DRAWING
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        mouse_x: i32,
        mouse_y: i32,
        locale: usize,
        high_contrast: bool,
        wine_is_topmost: bool,
    ) {
        let mut order: Vec<u8> = vec![WIN_STUDIO, WIN_RUNNER];
        if let Some(f) = self.focused_app {
            order.retain(|&x| x != f);
            order.push(f);
        }
        let top_open = order.iter().rev().copied().find(|&w| match w {
            WIN_RUNNER => self.runner_is_open(),
            WIN_STUDIO => self.rt.bottle_studio_open,
            _ => false,
        });

        for which in order {
            let focused = wine_is_topmost && top_open == Some(which);
            match which {
                WIN_RUNNER if self.runner_is_open() => {
                    self.draw_runner_window(
                        fb,
                        blur,
                        text,
                        pal,
                        mouse_x,
                        mouse_y,
                        locale,
                        high_contrast,
                        focused,
                    );
                }
                WIN_STUDIO if self.rt.bottle_studio_open => {
                    self.draw_bottles_studio_window(
                        fb,
                        blur,
                        text,
                        pal,
                        mouse_x,
                        mouse_y,
                        locale,
                        high_contrast,
                        focused,
                    );
                }
                _ => {}
            }
        }
    }

    fn draw_traffic_lights_themed(
        fb: &mut [u8],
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
        fill_aa_circle(
            fb,
            (wx + 22) as f32,
            (wy + 21) as f32,
            6.0,
            if lit { 0xFF5F56 } else { muted },
            255,
        );
        fill_aa_circle(
            fb,
            (wx + 42) as f32,
            (wy + 21) as f32,
            6.0,
            if lit { 0xFFBD2E } else { muted },
            255,
        );
        fill_aa_circle(
            fb,
            (wx + 62) as f32,
            (wy + 21) as f32,
            6.0,
            if lit { 0x27C93F } else { muted },
            255,
        );
        if hover {
            draw_aa_line(
                fb,
                (wx + 19) as f32,
                (wy + 18) as f32,
                (wx + 25) as f32,
                (wy + 24) as f32,
                0.85,
                0x4A0F0C,
                225,
            );
            draw_aa_line(
                fb,
                (wx + 25) as f32,
                (wy + 18) as f32,
                (wx + 19) as f32,
                (wy + 24) as f32,
                0.85,
                0x4A0F0C,
                225,
            );
            draw_aa_line(
                fb,
                (wx + 39) as f32,
                (wy + 21) as f32,
                (wx + 45) as f32,
                (wy + 21) as f32,
                0.85,
                0x4F3606,
                225,
            );
            draw_aa_line(
                fb,
                (wx + 59) as f32,
                (wy + 21) as f32,
                (wx + 65) as f32,
                (wy + 21) as f32,
                0.85,
                0x0A3D13,
                225,
            );
            draw_aa_line(
                fb,
                (wx + 62) as f32,
                (wy + 18) as f32,
                (wx + 62) as f32,
                (wy + 24) as f32,
                0.85,
                0x0A3D13,
                225,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_window_frame(
        fb: &mut [u8],
        blur: &[u8],
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        pal: &ThemePalette,
        high_contrast: bool,
        focused: bool,
    ) -> (f32, u8) {
        let rad = pal.radius.clamp(10.0, 20.0);
        let alpha = if high_contrast {
            252
        } else {
            pal.window_alpha.max(236)
        };
        let rim_a = if focused {
            pal.border_alpha
                .saturating_add(if pal.is_oled { 44 } else { 24 })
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
        fill_vibrancy_glass(
            fb,
            blur,
            wx,
            wy,
            ww,
            wh,
            rad,
            pal.window_bg,
            alpha,
            pal.border,
            rim_a,
        );
        (rad, rim_a)
    }

    fn draw_exe_glyph_or_icon(
        fb: &mut [u8],
        x: i32,
        y: i32,
        sz: i32,
        icon: &Option<IconRgba>,
        pal: &ThemePalette,
    ) {
        if let Some((iw, ih, rgba)) = icon {
            blit_rgba_squircle_icon(fb, rgba, *iw, *ih, x, y, sz, pal.card_border, 90);
        } else {
            let r = (sz as f32 * 0.22).clamp(4.0, 12.0);
            fill_rounded_rect(fb, x, y, sz, sz, r, pal.pill_active_bg, 245);
            draw_rounded_border(fb, x, y, sz, sz, r, pal.accent, 150);
            let q = (sz / 4).max(4);
            let cx = x + sz / 2;
            let cy = y + sz / 2;
            fill_rounded_rect(fb, cx - q - 1, cy - q - 1, q, q, 2.0, pal.accent, 245);
            fill_rounded_rect(fb, cx + 1, cy - q - 1, q, q, 2.0, pal.accent_hi, 245);
            fill_rounded_rect(fb, cx - q - 1, cy + 1, q, q, 2.0, pal.accent_hi, 215);
            fill_rounded_rect(fb, cx + 1, cy + 1, q, q, 2.0, pal.accent, 230);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_runner_window(
        &self,
        fb: &mut [u8],
        blur: &[u8],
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
        let lay = self.compute_runner_layout();
        let (rad, rim_a) =
            Self::draw_window_frame(fb, blur, wx, wy, ww, wh, pal, high_contrast, focused);
        Self::draw_traffic_lights_themed(fb, wx, wy, mouse_x, mouse_y, focused, pal);

        // Titlebar: Real extracted icon + title + Register / Bottles / Kill action pills
        Self::draw_exe_glyph_or_icon(fb, wx + 82, wy + 10, 22, &win.icon_rgba, pal);
        let max_title_x = lay
            .register_btn
            .map(|r| r.x - 10)
            .unwrap_or(lay.bottles_btn.x - 10);
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            13,
            wx + 110,
            wy + 13,
            max_title_x,
            &win.title,
            pal.ink_primary,
            255,
        );

        if let Some(reg) = lay.register_btn {
            let hov = reg.contains(mouse_x, mouse_y);
            fill_rounded_rect(
                fb,
                reg.x,
                reg.y,
                reg.w,
                reg.h,
                7.0,
                if hov { pal.accent_hi } else { pal.accent },
                252,
            );
            let lbl = if tr {
                "Şişeye Kaydet"
            } else {
                "Pin to Bottle"
            };
            let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
            text.draw(
                fb,
                FontKind::SansSemiBold,
                11,
                reg.x + (reg.w - lw) / 2,
                reg.y + 7,
                lbl,
                pal.ink_on_accent,
                255,
            );
        }

        let hov_b = lay.bottles_btn.contains(mouse_x, mouse_y);
        draw_neutral_btn_themed(
            fb,
            text,
            pal,
            lay.bottles_btn.x,
            lay.bottles_btn.y,
            lay.bottles_btn.w,
            lay.bottles_btn.h,
            "Bottles",
            hov_b,
        );

        if lay.kill_btn.w > 0 {
            let hov_k = lay.kill_btn.contains(mouse_x, mouse_y);
            fill_rounded_rect(
                fb,
                lay.kill_btn.x,
                lay.kill_btn.y,
                lay.kill_btn.w,
                lay.kill_btn.h,
                7.0,
                if hov_k { 0xB91C1C } else { 0xDC2626 },
                248,
            );
            let klbl = if tr { "Sonlandır" } else { "Kill" };
            let klw = text.measure(FontKind::SansSemiBold, 11, klbl);
            text.draw(
                fb,
                FontKind::SansSemiBold,
                11,
                lay.kill_btn.x + (lay.kill_btn.w - klw) / 2,
                lay.kill_btn.y + 7,
                klbl,
                0xFFFFFF,
                255,
            );
        }

        fill_rect_alpha(fb, wx + 1, wy + 39, ww - 2, 1, pal.divider, pal.divider_alpha);

        // Seamless Native Mode: clean frosted app viewport (zero debug strip / zero virtual Windows look!)
        if self.is_seamless_mode() {
            let cr = lay.client_rect;
            let surface_bg = if pal.is_light { 0xF4F6F9 } else { 0x0E1525 };
            fill_rounded_rect(fb, cr.x, cr.y, cr.w, cr.h, 8.0, surface_bg, 250);

            if !win.bridge_status.is_live_surface_attached() {
                // Minimal native app launch splash while Wine maps the first Win32 window (~1s)
                let cx = cr.x + cr.w / 2;
                let cy = cr.y + cr.h / 2 - 22;
                Self::draw_exe_glyph_or_icon(fb, cx - 28, cy - 28, 56, &win.icon_rgba, pal);
                let title_w = text.measure(FontKind::SansSemiBold, 14, &win.product_name);
                text.draw_clipped(
                    fb,
                    FontKind::SansSemiBold,
                    14,
                    (cx - title_w / 2).max(cr.x + 16),
                    cy + 40,
                    cr.x + cr.w - 16,
                    &win.product_name,
                    pal.ink_primary,
                    252,
                );
                let sub = if tr {
                    "Uygulama başlatılıyor…"
                } else {
                    "Starting application…"
                };
                let sub_w = text.measure(FontKind::SansRegular, 11, sub);
                text.draw_clipped(
                    fb,
                    FontKind::SansRegular,
                    11,
                    (cx - sub_w / 2).max(cr.x + 16),
                    cy + 62,
                    cr.x + cr.w - 16,
                    sub,
                    pal.ink_secondary,
                    220,
                );
            }
            draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
            return;
        }

        // Compact Magic-Byte Verified Binary Inspector Strip (`lay.info_strip` — offline/static view)
        let ins = lay.info_strip;
        fill_rounded_rect(fb, ins.x, ins.y, ins.w, ins.h, 9.0, pal.card_bg, 246);
        draw_rounded_border(
            fb,
            ins.x,
            ins.y,
            ins.w,
            ins.h,
            9.0,
            pal.card_border,
            pal.card_border_alpha,
        );
        let tier_badge = match win.arch {
            PeArch::X86Wow64 => "Tier A · WASM x86 (v86) / WoW64",
            PeArch::X86_64 => "Tier B · Server Wine64 Bottle",
            PeArch::MsiPackage => "Tier B · Wine64 msiexec",
            PeArch::Arm64 => "PE32+ ARM64",
        };
        let bw = text.measure(FontKind::MonoRegular, 10, tier_badge) + 16;
        fill_rounded_rect(
            fb,
            ins.x + ins.w - bw - 10,
            ins.y + 10,
            bw,
            22,
            7.0,
            pal.pill_active_bg,
            248,
        );
        draw_rounded_border(
            fb,
            ins.x + ins.w - bw - 10,
            ins.y + 10,
            bw,
            22,
            7.0,
            pal.accent,
            150,
        );
        text.draw(
            fb,
            FontKind::MonoRegular,
            10,
            ins.x + ins.w - bw - 2,
            ins.y + 16,
            tier_badge,
            pal.accent,
            252,
        );

        let line1 = if let Some(ref wp) = win.installed_win_path {
            format!(
                "{}  ·  Bottle: {}  ·  {}",
                wp,
                win.bottle_slug,
                win.arch.label()
            )
        } else {
            format!(
                "{}  ·  {}  ·  v{}  ·  Bottle: {}",
                win.exe_filename, win.publisher, win.version, win.bottle_slug
            )
        };
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            11,
            ins.x + 12,
            ins.y + 6,
            ins.x + ins.w - bw - 20,
            &line1,
            pal.ink_primary,
            250,
        );
        let line2 = format!(
            "PID {}  ·  Entry {:#x}  ·  {} secs  ·  {} DLLs  ·  SHA-256 {}…",
            win.pid,
            win.entry_rva,
            win.section_count,
            win.dll_imports.len(),
            win.sha256_prefix
        );
        text.draw_clipped(
            fb,
            FontKind::MonoRegular,
            10,
            ins.x + 12,
            ins.y + 24,
            ins.x + ins.w - bw - 20,
            &line2,
            pal.ink_secondary,
            238,
        );

        // Live Client Viewport (`lay.client_rect` — exact overlay target for `TryLive.tsx`!)
        let cr = lay.client_rect;
        let canvas_bg = if pal.is_light { 0x0F172A } else { 0x090D16 };
        fill_rounded_rect(fb, cr.x, cr.y, cr.w, cr.h, 10.0, canvas_bg, 252);
        draw_rounded_border(fb, cr.x, cr.y, cr.w, cr.h, 10.0, pal.accent, 115);

        // Honest static-analysis / pre-overlay backdrop rendered beneath any host HTML5 canvas overlay:
        let card_w = (cr.w - 48).min(580);
        let card_x = cr.x + (cr.w - card_w) / 2;
        let card_y = cr.y + 22;
        fill_rounded_rect(fb, card_x, card_y, card_w, 92, 12.0, 0x111827, 245);
        draw_rounded_border(fb, card_x, card_y, card_w, 92, 12.0, 0x334155, 180);
        Self::draw_exe_glyph_or_icon(fb, card_x + 16, card_y + 18, 56, &win.icon_rgba, pal);

        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            15,
            card_x + 86,
            card_y + 16,
            card_x + card_w - 16,
            &win.product_name,
            0xF8FAFC,
            255,
        );
        let status_line = match win.bridge_status {
            RunnerBridgeStatus::LiveWine64Stream { fps } => format!(
                "LIVE · Tier B Wine64 Bottle Stream Active ({fps} FPS)"
            ),
            RunnerBridgeStatus::LiveWasmX86 { fps } => format!(
                "LIVE · Tier A In-Browser WASM x86 (v86) Active ({fps} FPS)"
            ),
            RunnerBridgeStatus::Connecting => String::from(
                "Connecting to execution bridge (attaching live viewport overlay)…",
            ),
            RunnerBridgeStatus::Disconnected { .. } => String::from(
                "Bridge session ended · Static PE/MSI inspection remains available below",
            ),
            RunnerBridgeStatus::StaticAnalysisOnly => {
                if tr {
                    String::from(
                        "Statik PE/MSI analizi tamamlandı · Canlı yürütme Tier A (v86) veya Tier B (Wine64) katmanında açılır",
                    )
                } else {
                    String::from(
                        "Static PE/MSI analysis ready · Live execution attaches via Tier A (v86 WASM) or Tier B (Wine64)",
                    )
                }
            }
        };
        let status_col = if win.bridge_status.is_live_surface_attached() {
            0x34D399
        } else {
            0x38BDF8
        };
        text.draw_clipped(
            fb,
            FontKind::SansRegular,
            11,
            card_x + 86,
            card_y + 42,
            card_x + card_w - 16,
            &status_line,
            status_col,
            248,
        );
        draw_sym_shield(fb, (card_x + 93) as f32, (card_y + 70) as f32, 0x34D399, 240);
        text.draw_clipped(
            fb,
            FontKind::MonoRegular,
            10,
            card_x + 106,
            card_y + 64,
            card_x + card_w - 16,
            &win.security_summary,
            0x94A3B8,
            240,
        );

        // Resolved IAT DLL pills
        let mut px = card_x;
        let py = card_y + 106;
        for dll in win.dll_imports.iter().take(7) {
            let dw = text.measure(FontKind::MonoRegular, 10, dll) + 14;
            if px + dw > card_x + card_w {
                break;
            }
            fill_rounded_rect(fb, px, py, dw, 22, 6.0, 0x1E293B, 245);
            draw_rounded_border(fb, px, py, dw, 22, 6.0, 0x334155, 180);
            text.draw(fb, FontKind::MonoRegular, 10, px + 7, py + 6, dll, 0xE2E8F0, 242);
            px += dw + 6;
        }

        // Honest PE/MSI Diagnostic Log
        let log_y = py + 32;
        let log_h = (cr.y + cr.h - log_y - 14).max(76);
        fill_rounded_rect(fb, card_x, log_y, card_w, log_h, 9.0, 0x0B1120, 248);
        draw_rounded_border(fb, card_x, log_y, card_w, log_h, 9.0, 0x1E293B, 200);
        let vis_lines = ((log_h - 14) / 18).max(2) as usize;
        let total = win.console_lines.len();
        let max_start = total.saturating_sub(vis_lines);
        let start = max_start.saturating_sub(self.console_scroll.min(max_start));
        for (i, line) in win.console_lines.iter().skip(start).take(vis_lines).enumerate() {
            let col = if line.starts_with("[honesty]") {
                0xFBBF24
            } else if line.starts_with("[bottles]") || line.starts_with("[bridge]") {
                0x38BDF8
            } else {
                0xCBD5E1
            };
            text.draw_clipped(
                fb,
                FontKind::MonoRegular,
                10,
                card_x + 12,
                log_y + 8 + (i as i32) * 18,
                card_x + card_w - 14,
                line,
                col,
                245,
            );
        }

        draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bottles_studio_window(
        &self,
        fb: &mut [u8],
        blur: &[u8],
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
        let lay = self.compute_studio_layout();
        let (rad, rim_a) =
            Self::draw_window_frame(fb, blur, wx, wy, ww, wh, pal, high_contrast, focused);
        Self::draw_traffic_lights_themed(fb, wx, wy, mouse_x, mouse_y, focused, pal);

        let proc_cnt = self
            .rt
            .wineserver
            .processes
            .iter()
            .filter(|p| p.role != WineProcRole::WineServer)
            .count();
        let pill = if tr {
            format!(
                "{} Şişe · {} Program · {} İşlem",
                self.rt.bottles.bottles.len(),
                self.rt.bottles.apps.len(),
                proc_cnt
            )
        } else {
            format!(
                "{} Bottles · {} Programs · {} Active",
                self.rt.bottles.bottles.len(),
                self.rt.bottles.apps.len(),
                proc_cnt
            )
        };
        let pw = text.measure(FontKind::MonoRegular, 10, &pill) + 18;
        let title_str = if tr {
            "Bottles — Windows Önek & Uygulama Yöneticisi"
        } else {
            "Bottles — Windows Prefix & Program Manager"
        };
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            14,
            wx + 82,
            wy + 12,
            wx + ww - pw - 24,
            title_str,
            pal.ink_primary,
            255,
        );
        fill_rounded_rect(fb, wx + ww - pw - 14, wy + 10, pw, 22, 11.0, pal.pill_bg, 245);
        draw_rounded_border(
            fb,
            wx + ww - pw - 14,
            wy + 10,
            pw,
            22,
            11.0,
            pal.card_border,
            pal.card_border_alpha,
        );
        text.draw(
            fb,
            FontKind::MonoRegular,
            10,
            wx + ww - pw - 5,
            wy + 16,
            &pill,
            pal.accent,
            250,
        );
        fill_rect_alpha(fb, wx + 1, wy + 41, ww - 2, 1, pal.divider, pal.divider_alpha);

        // Left Sidebar: Bottles & Environment Templates (`Software`, `Gaming`, `Sandbox`)
        fill_rect_alpha(
            fb,
            wx + lay.sidebar_w,
            wy + 42,
            1,
            wh - 43,
            pal.divider,
            pal.divider_alpha,
        );
        text.draw(
            fb,
            FontKind::SansSemiBold,
            10,
            wx + 16,
            wy + 54,
            if tr { "ŞİŞELER (ÖNEKLER)" } else { "BOTTLES" },
            pal.ink_tertiary,
            235,
        );

        let b_idx = self
            .rt
            .selected_bottle_idx
            .min(self.rt.bottles.bottles.len().saturating_sub(1));
        for &(i, r) in &lay.bottle_rows {
            if let Some(b) = self.rt.bottles.bottles.get(i) {
                let sel = i == b_idx;
                let hov = r.contains(mouse_x, mouse_y);
                let bg = if sel {
                    pal.pill_active_bg
                } else if hov {
                    pal.card_hover
                } else {
                    pal.card_bg
                };
                fill_rounded_rect(fb, r.x, r.y, r.w, r.h, 10.0, bg, 246);
                draw_rounded_border(
                    fb,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    10.0,
                    if sel { pal.accent } else { pal.card_border },
                    if sel { 185 } else { pal.card_border_alpha },
                );
                text.draw_clipped(
                    fb,
                    FontKind::SansSemiBold,
                    12,
                    r.x + 12,
                    r.y + 8,
                    r.x + r.w - 10,
                    &b.title,
                    pal.ink_primary,
                    252,
                );
                let sub = format!(
                    "{} · {} MiB · Snap #{}",
                    b.environment.label(),
                    b.disk_used_mib,
                    b.snapshot_epoch
                );
                text.draw_clipped(
                    fb,
                    FontKind::MonoRegular,
                    9,
                    r.x + 12,
                    r.y + 28,
                    r.x + r.w - 10,
                    &sub,
                    if sel { pal.accent } else { pal.ink_secondary },
                    238,
                );
            }
        }

        text.draw(
            fb,
            FontKind::SansSemiBold,
            9,
            wx + 14,
            lay.template_pills[0].1.y - 15,
            if tr {
                "+ YENİ ŞİŞE ŞABLONU"
            } else {
                "+ NEW BOTTLE TEMPLATE"
            },
            pal.ink_tertiary,
            228,
        );
        for &(env, r) in &lay.template_pills {
            let hov = r.contains(mouse_x, mouse_y);
            fill_rounded_rect(
                fb,
                r.x,
                r.y,
                r.w,
                r.h,
                7.0,
                if hov { pal.card_hover } else { pal.pill_bg },
                246,
            );
            draw_rounded_border(
                fb,
                r.x,
                r.y,
                r.w,
                r.h,
                7.0,
                if hov { pal.accent } else { pal.card_border },
                if hov { 165 } else { pal.card_border_alpha },
            );
            let lbl = env.label();
            let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                10,
                r.x + ((r.w - lw) / 2).max(4),
                r.y + 7,
                r.x + r.w - 3,
                lbl,
                pal.ink_primary,
                248,
            );
        }

        let srun = lay.sidebar_run_btn;
        let hov_srun = srun.contains(mouse_x, mouse_y);
        fill_rounded_rect(
            fb,
            srun.x,
            srun.y,
            srun.w,
            srun.h,
            9.0,
            if hov_srun { pal.accent_hi } else { pal.accent },
            255,
        );
        let run_lbl = if tr {
            "Çalıştırılabilir Aç…"
        } else {
            "Run Executable…"
        };
        let rlw = text.measure(FontKind::SansSemiBold, 12, run_lbl);
        text.draw(
            fb,
            FontKind::SansSemiBold,
            12,
            srun.x + ((srun.w - rlw) / 2).max(8),
            srun.y + 11,
            run_lbl,
            pal.ink_on_accent,
            255,
        );

        // Right Stage
        let rx = wx + lay.sidebar_w + 20;
        let rw = ww - lay.sidebar_w - 40;
        let Some(bottle) = self.rt.bottles.bottles.get(b_idx) else {
            draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
            return;
        };

        // Stage Header + `Upload / Run Host .exe…` button
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            16,
            rx,
            wy + 50,
            lay.hero_run_btn.x - 12,
            &bottle.title,
            pal.ink_primary,
            255,
        );
        let env_meta = format!(
            "{}  ·  {}",
            bottle.environment.subtitle(),
            bottle.root_aqfs_path
        );
        text.draw_clipped(
            fb,
            FontKind::MonoRegular,
            10,
            rx,
            wy + 71,
            lay.hero_run_btn.x - 12,
            &env_meta,
            pal.accent,
            238,
        );

        let hbtn = lay.hero_run_btn;
        let hov_hbtn = hbtn.contains(mouse_x, mouse_y);
        draw_neutral_btn_themed(
            fb,
            text,
            pal,
            hbtn.x,
            hbtn.y,
            hbtn.w,
            hbtn.h,
            if tr {
                "Bilgisayardan .exe Yükle…"
            } else {
                "Browse Host .exe/.msi…"
            },
            hov_hbtn,
        );

        // 4 Segmented Tabs (`Overview` | `Programs` | `DLLs & Deps` | `Processes`)
        for &(tab, r) in &lay.tabs {
            let active = self.studio_tab == tab;
            let hov = r.contains(mouse_x, mouse_y);
            let bg = if active {
                pal.accent
            } else if hov {
                pal.card_hover
            } else {
                pal.pill_bg
            };
            fill_rounded_rect(fb, r.x, r.y, r.w, r.h, 8.0, bg, 248);
            if !active {
                draw_rounded_border(
                    fb,
                    r.x,
                    r.y,
                    r.w,
                    r.h,
                    8.0,
                    pal.card_border,
                    pal.card_border_alpha,
                );
            }
            let lbl = tab.label(tr);
            let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
            text.draw(
                fb,
                FontKind::SansSemiBold,
                11,
                r.x + ((r.w - lw) / 2).max(6),
                r.y + 9,
                lbl,
                if active {
                    pal.ink_on_accent
                } else {
                    pal.ink_primary
                },
                255,
            );
        }

        let body_y = lay.tabs[0].1.y + 42;
        match self.studio_tab {
            StudioTab::Overview => {
                let hdr = if tr {
                    "VFS İÇİNDEKİ GERÇEK PE/MSI İKİLİLERİ (~/Downloads)"
                } else {
                    "REAL PE/MSI BINARIES IN VFS (~/Downloads & ~/Desktop)"
                };
                text.draw(
                    fb,
                    FontKind::SansSemiBold,
                    10,
                    rx,
                    body_y,
                    hdr,
                    pal.ink_tertiary,
                    235,
                );
                if self.vfs_candidates.is_empty() {
                    let empty_r = UiRect::new(rx, body_y + 18, rw, 38);
                    fill_rounded_rect(
                        fb,
                        empty_r.x,
                        empty_r.y,
                        empty_r.w,
                        empty_r.h,
                        9.0,
                        pal.card_bg,
                        244,
                    );
                    draw_rounded_border(
                        fb,
                        empty_r.x,
                        empty_r.y,
                        empty_r.w,
                        empty_r.h,
                        9.0,
                        pal.card_border,
                        pal.card_border_alpha,
                    );
                    let msg = if tr {
                        "Henüz ~/Downloads içinde PE/MSI ikilisi yok. Yukarıdan gerçek bir .exe veya .msi yükleyin."
                    } else {
                        "No PE/MSI binaries in ~/Downloads yet — drop a real .exe/.msi or click 'Browse Host .exe/.msi…'."
                    };
                    text.draw_clipped(
                        fb,
                        FontKind::SansRegular,
                        11,
                        empty_r.x + 12,
                        empty_r.y + 12,
                        empty_r.x + empty_r.w - 12,
                        msg,
                        pal.ink_secondary,
                        238,
                    );
                } else {
                    for &(nid, r) in &lay.vfs_rows {
                        if let Some(cand) = self.vfs_candidates.iter().find(|c| c.node_id == nid) {
                            let hov = r.contains(mouse_x, mouse_y);
                            fill_rounded_rect(
                                fb,
                                r.x,
                                r.y,
                                r.w,
                                r.h,
                                8.0,
                                if hov { pal.card_hover } else { pal.card_bg },
                                248,
                            );
                            draw_rounded_border(
                                fb,
                                r.x,
                                r.y,
                                r.w,
                                r.h,
                                8.0,
                                if hov { pal.accent } else { pal.card_border },
                                if hov { 170 } else { pal.card_border_alpha },
                            );
                            Self::draw_exe_glyph_or_icon(
                                fb,
                                r.x + 10,
                                r.y + 6,
                                24,
                                &cand.icon_rgba,
                                pal,
                            );
                            text.draw_clipped(
                                fb,
                                FontKind::SansSemiBold,
                                12,
                                r.x + 42,
                                r.y + 10,
                                r.x + r.w - 230,
                                &cand.filename,
                                pal.ink_primary,
                                252,
                            );
                            let meta = format!(
                                "{} · {} KB",
                                cand.arch.label(),
                                (cand.size_bytes / 1024).max(1)
                            );
                            text.draw_clipped(
                                fb,
                                FontKind::MonoRegular,
                                10,
                                r.x + r.w - 222,
                                r.y + 12,
                                r.x + r.w - 72,
                                &meta,
                                pal.ink_secondary,
                                238,
                            );
                            let run_pill = if tr { "Çalıştır" } else { "Run" };
                            fill_rounded_rect(
                                fb,
                                r.x + r.w - 64,
                                r.y + 6,
                                54,
                                24,
                                6.0,
                                pal.accent,
                                250,
                            );
                            let rw_t = text.measure(FontKind::SansSemiBold, 10, run_pill);
                            text.draw(
                                fb,
                                FontKind::SansSemiBold,
                                10,
                                r.x + r.w - 64 + (54 - rw_t) / 2,
                                r.y + 12,
                                run_pill,
                                pal.ink_on_accent,
                                255,
                            );
                        }
                    }
                }

                // Bottle Configuration Cards
                let wc = lay.win_ver_card;
                let hov_win = wc.contains(mouse_x, mouse_y);
                fill_rounded_rect(
                    fb,
                    wc.x,
                    wc.y,
                    wc.w,
                    wc.h,
                    10.0,
                    if hov_win { pal.card_hover } else { pal.card_bg },
                    248,
                );
                draw_rounded_border(
                    fb,
                    wc.x,
                    wc.y,
                    wc.w,
                    wc.h,
                    10.0,
                    if hov_win { pal.accent } else { pal.card_border },
                    if hov_win { 170 } else { pal.card_border_alpha },
                );
                text.draw(
                    fb,
                    FontKind::SansRegular,
                    10,
                    wc.x + 12,
                    wc.y + 8,
                    if tr {
                        "WINDOWS SÜRÜMÜ (DEĞİŞTİR)"
                    } else {
                        "WINDOWS VERSION (CLICK TO CYCLE)"
                    },
                    pal.ink_tertiary,
                    235,
                );
                text.draw_clipped(
                    fb,
                    FontKind::SansSemiBold,
                    12,
                    wc.x + 12,
                    wc.y + 26,
                    wc.x + wc.w - 10,
                    bottle.win_version.label(),
                    pal.ink_primary,
                    252,
                );

                let gc = lay.gfx_card;
                let hov_gfx = gc.contains(mouse_x, mouse_y);
                fill_rounded_rect(
                    fb,
                    gc.x,
                    gc.y,
                    gc.w,
                    gc.h,
                    10.0,
                    if hov_gfx { pal.card_hover } else { pal.card_bg },
                    248,
                );
                draw_rounded_border(
                    fb,
                    gc.x,
                    gc.y,
                    gc.w,
                    gc.h,
                    10.0,
                    if hov_gfx { pal.accent } else { pal.card_border },
                    if hov_gfx { 170 } else { pal.card_border_alpha },
                );
                text.draw(
                    fb,
                    FontKind::SansRegular,
                    10,
                    gc.x + 12,
                    gc.y + 8,
                    if tr {
                        "GRAFİK ÇEVİRİCİ (DEĞİŞTİR)"
                    } else {
                        "GRAPHICS TRANSLATOR (CLICK TO CYCLE)"
                    },
                    pal.ink_tertiary,
                    235,
                );
                text.draw_clipped(
                    fb,
                    FontKind::SansSemiBold,
                    12,
                    gc.x + 12,
                    gc.y + 26,
                    gc.x + gc.w - 10,
                    bottle.graphics.label(),
                    pal.accent,
                    252,
                );

                let rc = lay.retina_card;
                fill_rounded_rect(
                    fb,
                    rc.x,
                    rc.y,
                    rc.w,
                    rc.h,
                    9.0,
                    if rc.contains(mouse_x, mouse_y) {
                        pal.card_hover
                    } else {
                        pal.card_bg
                    },
                    246,
                );
                draw_rounded_border(
                    fb,
                    rc.x,
                    rc.y,
                    rc.w,
                    rc.h,
                    9.0,
                    pal.card_border,
                    pal.card_border_alpha,
                );
                text.draw_clipped(
                    fb,
                    FontKind::SansSemiBold,
                    11,
                    rc.x + 12,
                    rc.y + 11,
                    rc.x + rc.w - 52,
                    if tr {
                        "Retina HiDPI Ölçekleme"
                    } else {
                        "Retina HiDPI Scaling"
                    },
                    pal.ink_primary,
                    248,
                );
                draw_toggle_themed(
                    fb,
                    pal,
                    rc.x + rc.w - 44,
                    rc.y + 8,
                    bottle.retina_dpi,
                    pal.accent,
                );

                let nc = lay.ntsync_card;
                fill_rounded_rect(
                    fb,
                    nc.x,
                    nc.y,
                    nc.w,
                    nc.h,
                    9.0,
                    if nc.contains(mouse_x, mouse_y) {
                        pal.card_hover
                    } else {
                        pal.card_bg
                    },
                    246,
                );
                draw_rounded_border(
                    fb,
                    nc.x,
                    nc.y,
                    nc.w,
                    nc.h,
                    9.0,
                    pal.card_border,
                    pal.card_border_alpha,
                );
                text.draw_clipped(
                    fb,
                    FontKind::SansSemiBold,
                    11,
                    nc.x + 12,
                    nc.y + 11,
                    nc.x + nc.w - 52,
                    "NTSync / ESync Primitives",
                    pal.ink_primary,
                    248,
                );
                draw_toggle_themed(
                    fb,
                    pal,
                    nc.x + nc.w - 44,
                    nc.y + 8,
                    bottle.ntsync_enabled,
                    pal.accent,
                );

                // Snapshot & Reset Bottle lifecycle buttons
                let sb = lay.snap_btn;
                draw_neutral_btn_themed(
                    fb,
                    text,
                    pal,
                    sb.x,
                    sb.y,
                    sb.w,
                    sb.h,
                    if tr {
                        "+ CoW Anlık Görüntü Al"
                    } else {
                        "+ Snapshot Bottle Prefix"
                    },
                    sb.contains(mouse_x, mouse_y),
                );

                let rb = lay.reset_btn;
                let hov_rb = rb.contains(mouse_x, mouse_y);
                fill_rounded_rect(
                    fb,
                    rb.x,
                    rb.y,
                    rb.w,
                    rb.h,
                    9.0,
                    if hov_rb { 0xB91C1C } else { 0xDC2626 },
                    if hov_rb { 248 } else { 225 },
                );
                let rlbl = if tr {
                    "Şişeyi Sıfırla (Temiz Önek)"
                } else {
                    "Reset Bottle to Clean Prefix"
                };
                let rlw = text.measure(FontKind::SansSemiBold, 11, rlbl);
                text.draw_clipped(
                    fb,
                    FontKind::SansSemiBold,
                    11,
                    rb.x + ((rb.w - rlw) / 2).max(10),
                    rb.y + 10,
                    rb.x + rb.w - 10,
                    rlbl,
                    0xFFFFFF,
                    255,
                );
            }
            StudioTab::InstalledPrograms => {
                let hdr = if tr {
                    "KURULU PROGRAMLAR (drive_c/Program Files & Start Menu Tarayıcısı)"
                } else {
                    "INSTALLED PROGRAMS (drive_c/Program Files & Start Menu Scanner)"
                };
                text.draw(
                    fb,
                    FontKind::SansSemiBold,
                    10,
                    rx,
                    body_y,
                    hdr,
                    pal.ink_tertiary,
                    235,
                );
                if lay.app_rows.is_empty() {
                    let card = UiRect::new(rx, body_y + 24, rw, 94);
                    fill_rounded_rect(
                        fb,
                        card.x,
                        card.y,
                        card.w,
                        card.h,
                        11.0,
                        pal.card_bg,
                        246,
                    );
                    draw_rounded_border(
                        fb,
                        card.x,
                        card.y,
                        card.w,
                        card.h,
                        11.0,
                        pal.card_border,
                        pal.card_border_alpha,
                    );
                    draw_sym_doc(
                        fb,
                        (card.x + 28) as f32,
                        (card.y + 47) as f32,
                        pal.accent,
                        240,
                    );
                    let t1 = if tr {
                        "Henüz kurulu Windows programı yok."
                    } else {
                        "No installed Windows programs registered yet."
                    };
                    let t2 = if tr {
                        "Bir kurucu (.exe / .msi) çalıştırdığınızda Program Tarayıcısı drive_c/Program Files dizinini otomatik izler."
                    } else {
                        "Run a real installer (.exe / .msi) — the Bottles Program Scanner watches drive_c/Program Files & Start Menu live."
                    };
                    text.draw_clipped(
                        fb,
                        FontKind::SansSemiBold,
                        13,
                        card.x + 54,
                        card.y + 24,
                        card.x + card.w - 16,
                        t1,
                        pal.ink_primary,
                        250,
                    );
                    text.draw_clipped(
                        fb,
                        FontKind::SansRegular,
                        11,
                        card.x + 54,
                        card.y + 50,
                        card.x + card.w - 16,
                        t2,
                        pal.ink_secondary,
                        236,
                    );
                } else {
                    for (slug, card, lbtn, ubtn) in &lay.app_rows {
                        if let Some(app) = self.rt.bottles.apps.iter().find(|a| &a.slug == slug) {
                            fill_rounded_rect(
                                fb,
                                card.x,
                                card.y,
                                card.w,
                                card.h,
                                10.0,
                                pal.card_bg,
                                248,
                            );
                            draw_rounded_border(
                                fb,
                                card.x,
                                card.y,
                                card.w,
                                card.h,
                                10.0,
                                pal.card_border,
                                pal.card_border_alpha,
                            );
                            Self::draw_exe_glyph_or_icon(
                                fb,
                                card.x + 12,
                                card.y + 8,
                                32,
                                &app.icon_rgba,
                                pal,
                            );
                            text.draw_clipped(
                                fb,
                                FontKind::SansSemiBold,
                                12,
                                card.x + 54,
                                card.y + 8,
                                lbtn.x - 10,
                                &app.display_name,
                                pal.ink_primary,
                                252,
                            );
                            let sub = format!(
                                "{}  ·  {}  ·  {}",
                                app.exe_win_path,
                                app.arch.short_id(),
                                app.bottle_slug
                            );
                            text.draw_clipped(
                                fb,
                                FontKind::MonoRegular,
                                10,
                                card.x + 54,
                                card.y + 26,
                                lbtn.x - 10,
                                &sub,
                                pal.ink_secondary,
                                235,
                            );

                            let hov_l = lbtn.contains(mouse_x, mouse_y);
                            let l_lbl = if tr { "Başlat" } else { "Launch" };
                            fill_rounded_rect(
                                fb,
                                lbtn.x,
                                lbtn.y,
                                lbtn.w,
                                lbtn.h,
                                8.0,
                                if hov_l { pal.accent_hi } else { pal.accent },
                                255,
                            );
                            let llw = text.measure(FontKind::SansSemiBold, 11, l_lbl);
                            text.draw(
                                fb,
                                FontKind::SansSemiBold,
                                11,
                                lbtn.x + (lbtn.w - llw) / 2,
                                lbtn.y + 8,
                                l_lbl,
                                pal.ink_on_accent,
                                255,
                            );

                            let hov_u = ubtn.contains(mouse_x, mouse_y);
                            let u_lbl = if tr { "Kaldır" } else { "Uninstall" };
                            fill_rounded_rect(
                                fb,
                                ubtn.x,
                                ubtn.y,
                                ubtn.w,
                                ubtn.h,
                                8.0,
                                if hov_u { 0xB91C1C } else { 0xDC2626 },
                                252,
                            );
                            let ulw = text.measure(FontKind::SansSemiBold, 11, u_lbl);
                            text.draw(
                                fb,
                                FontKind::SansSemiBold,
                                11,
                                ubtn.x + (ubtn.w - ulw) / 2,
                                ubtn.y + 8,
                                u_lbl,
                                0xFFFFFF,
                                255,
                            );
                        }
                    }
                }
            }
            StudioTab::DllsAndDeps => {
                text.draw(
                    fb,
                    FontKind::SansSemiBold,
                    10,
                    rx,
                    body_y,
                    if tr {
                        "WINEDLLOVERRIDES TABLOSU (MOD DEĞİŞTİRMEK İÇİN TIKLAYIN)"
                    } else {
                        "WINEDLLOVERRIDES TABLE (CLICK TO CYCLE NATIVE / BUILTIN)"
                    },
                    pal.ink_tertiary,
                    235,
                );
                for &(dll, r) in &lay.dll_chips {
                    let hov = r.contains(mouse_x, mouse_y);
                    let mode = bottle
                        .dll_overrides
                        .get(dll)
                        .map(|m| m.label())
                        .unwrap_or("builtin,native");
                    fill_rounded_rect(
                        fb,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        8.0,
                        if hov { pal.card_hover } else { pal.card_bg },
                        246,
                    );
                    draw_rounded_border(
                        fb,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        8.0,
                        if hov { pal.accent } else { pal.card_border },
                        if hov { 165 } else { pal.card_border_alpha },
                    );
                    text.draw(
                        fb,
                        FontKind::MonoRegular,
                        11,
                        r.x + 10,
                        r.y + 9,
                        dll,
                        pal.ink_primary,
                        250,
                    );
                    let mw = text.measure(FontKind::MonoRegular, 10, mode);
                    text.draw(
                        fb,
                        FontKind::MonoRegular,
                        10,
                        r.x + r.w - mw - 10,
                        r.y + 10,
                        mode,
                        pal.accent,
                        248,
                    );
                }

                let deps_hdr_y = body_y + 22 + 3 * 36 + 16;
                text.draw(
                    fb,
                    FontKind::SansSemiBold,
                    10,
                    rx,
                    deps_hdr_y,
                    if tr {
                        "BAĞIMLILIKLAR & ÇALIŞMA ZAMANI BİLEŞENLERİ"
                    } else {
                        "DEPENDENCIES & RUNTIME COMPONENTS"
                    },
                    pal.ink_tertiary,
                    235,
                );
                let green = if pal.is_light {
                    0x047857
                } else {
                    pal.status_green
                };
                for &(comp, r) in &lay.comp_chips {
                    let on = bottle.has_component(comp);
                    let hov = r.contains(mouse_x, mouse_y);
                    let bg = if on {
                        pal.pill_active_bg
                    } else if hov {
                        pal.card_hover
                    } else {
                        pal.card_bg
                    };
                    fill_rounded_rect(fb, r.x, r.y, r.w, r.h, 8.0, bg, 246);
                    draw_rounded_border(
                        fb,
                        r.x,
                        r.y,
                        r.w,
                        r.h,
                        8.0,
                        if on { pal.accent } else { pal.card_border },
                        if on { 165 } else { pal.card_border_alpha },
                    );
                    fill_aa_circle(
                        fb,
                        (r.x + 13) as f32,
                        (r.y + 17) as f32,
                        4.0,
                        if on { green } else { pal.ink_tertiary },
                        248,
                    );
                    text.draw_clipped(
                        fb,
                        FontKind::SansSemiBold,
                        10,
                        r.x + 24,
                        r.y + 11,
                        r.x + r.w - 8,
                        comp.label(),
                        if on {
                            pal.ink_primary
                        } else {
                            pal.ink_secondary
                        },
                        248,
                    );
                }
            }
            StudioTab::TaskManager => {
                text.draw(
                    fb,
                    FontKind::SansSemiBold,
                    10,
                    rx,
                    body_y + 10,
                    if tr {
                        "AKTİF WINE İŞLEMLERİ (wineserver & PE İstemcileri)"
                    } else {
                        "ACTIVE WINE PROCESSES (wineserver & PE Clients)"
                    },
                    pal.ink_tertiary,
                    235,
                );
                let kab = lay.kill_all_btn;
                let hov_ka = kab.contains(mouse_x, mouse_y);
                fill_rounded_rect(
                    fb,
                    kab.x,
                    kab.y,
                    kab.w,
                    kab.h,
                    8.0,
                    if hov_ka { 0xB91C1C } else { 0xDC2626 },
                    248,
                );
                let kalbl = if tr {
                    "Tüm Wine İşlemlerini Sonlandır"
                } else {
                    "Kill All Wine Processes (-k)"
                };
                let kalw = text.measure(FontKind::SansSemiBold, 11, kalbl);
                text.draw(
                    fb,
                    FontKind::SansSemiBold,
                    11,
                    kab.x + ((kab.w - kalw) / 2).max(6),
                    kab.y + 10,
                    kalbl,
                    0xFFFFFF,
                    255,
                );

                if lay.proc_rows.is_empty() {
                    let card = UiRect::new(rx, body_y + 46, rw, 64);
                    fill_rounded_rect(
                        fb,
                        card.x,
                        card.y,
                        card.w,
                        card.h,
                        10.0,
                        pal.card_bg,
                        245,
                    );
                    draw_rounded_border(
                        fb,
                        card.x,
                        card.y,
                        card.w,
                        card.h,
                        10.0,
                        pal.card_border,
                        pal.card_border_alpha,
                    );
                    draw_sym_refresh(
                        fb,
                        (card.x + 24) as f32,
                        (card.y + 32) as f32,
                        pal.ink_tertiary,
                        220,
                    );
                    text.draw_clipped(
                        fb,
                        FontKind::SansRegular,
                        12,
                        card.x + 44,
                        card.y + 24,
                        card.x + card.w - 14,
                        if tr {
                            "0 aktif Wine işlemi · wineserver kapalı (0 KiB arka plan RAM)."
                        } else {
                            "0 active Wine processes · wineserver stopped (0 KiB idle RAM)."
                        },
                        pal.ink_secondary,
                        240,
                    );
                } else {
                    for &(pid, row, kbtn) in &lay.proc_rows {
                        if let Some(p) =
                            self.rt.wineserver.processes.iter().find(|pr| pr.pid == pid)
                        {
                            fill_rounded_rect(
                                fb,
                                row.x,
                                row.y,
                                row.w,
                                row.h,
                                9.0,
                                pal.card_bg,
                                246,
                            );
                            draw_rounded_border(
                                fb,
                                row.x,
                                row.y,
                                row.w,
                                row.h,
                                9.0,
                                pal.card_border,
                                pal.card_border_alpha,
                            );
                            let info = format!(
                                "PID {}  ·  {}  ·  bottle: {}  ·  {}",
                                p.pid, p.image_name, p.bottle_slug, p.arch_label
                            );
                            let clip_x = kbtn.map(|b| b.x - 10).unwrap_or(row.x + row.w - 12);
                            text.draw_clipped(
                                fb,
                                FontKind::MonoRegular,
                                11,
                                row.x + 12,
                                row.y + 13,
                                clip_x,
                                &info,
                                pal.ink_primary,
                                248,
                            );
                            if let Some(kb) = kbtn {
                                let hov = kb.contains(mouse_x, mouse_y);
                                fill_rounded_rect(
                                    fb,
                                    kb.x,
                                    kb.y,
                                    kb.w,
                                    kb.h,
                                    7.0,
                                    if hov { 0xB91C1C } else { 0xDC2626 },
                                    245,
                                );
                                let kl = if tr { "Sonlandır" } else { "Kill" };
                                let klw = text.measure(FontKind::SansSemiBold, 10, kl);
                                text.draw(
                                    fb,
                                    FontKind::SansSemiBold,
                                    10,
                                    kb.x + (kb.w - klw) / 2,
                                    kb.y + 8,
                                    kl,
                                    0xFFFFFF,
                                    255,
                                );
                            }
                        }
                    }
                }
            }
        }

        draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, rim_a);
    }

    // =========================================================================
    // MOUSE HIT-TESTING (USES THE EXACT SAME `RunnerLayout` & `StudioLayout`!)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_down(
        &mut self,
        x: i32,
        y: i32,
        button: u32,
        tick_ms: u32,
        min_y: i32,
        dock_top: i32,
        locale: usize,
    ) -> WineUiAction {
        let tr = locale == 1;
        let mut order: Vec<u8> = vec![WIN_RUNNER, WIN_STUDIO];
        if let Some(f) = self.focused_app {
            order.retain(|&v| v != f);
            order.insert(0, f);
        }

        for which in order {
            match which {
                WIN_RUNNER if self.runner_is_open() => {
                    let (wx, wy, ww, wh) = self.dynamic_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        self.focused_app = Some(WIN_RUNNER);
                        let lay = self.compute_runner_layout();
                        if button == 0 {
                            if lay.close_btn.contains(x, y) {
                                self.runner_minimized = false;
                                self.rt.close_dynamic_app();
                                self.recompute_focus();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if tr {
                                        "Şişe çalıştırıcısı kapatıldı"
                                    } else {
                                        "Bottle runner closed · process terminated"
                                    })),
                                    ..Default::default()
                                };
                            }
                            if lay.min_btn.contains(x, y) {
                                // Minimize cleanly WITHOUT killing the running Wine process!
                                self.runner_minimized = true;
                                self.recompute_focus();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if tr {
                                        "Pencere arka plana küçültüldü (çalışmaya devam ediyor)"
                                    } else {
                                        "Minimized Windows app to Dock (still running)"
                                    })),
                                    ..Default::default()
                                };
                            }
                            if lay.max_btn.contains(x, y) {
                                self.toggle_maximize_wine(WIN_RUNNER, min_y, dock_top);
                                return WineUiAction {
                                    consumed: true,
                                    ..Default::default()
                                };
                            }
                            if let Some(reg) = lay.register_btn
                                && reg.contains(x, y)
                            {
                                if let Some(app) = self.rt.execute_dynamic_install() {
                                    return WineUiAction {
                                        consumed: true,
                                        toast: Some(format!(
                                            "Registered '{}' in {} bottle",
                                            app.display_name, app.bottle_slug
                                        )),
                                        installed_app: Some(app),
                                        ..Default::default()
                                    };
                                }
                                return WineUiAction {
                                    consumed: true,
                                    ..Default::default()
                                };
                            }
                            if lay.bottles_btn.contains(x, y) {
                                self.open_bottles_studio();
                                return WineUiAction {
                                    consumed: true,
                                    ..Default::default()
                                };
                            }
                            if lay.kill_btn.w > 0 && lay.kill_btn.contains(x, y) {
                                self.rt.close_dynamic_app();
                                self.recompute_focus();
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(if tr {
                                        "Wine işlemi sonlandırıldı"
                                    } else {
                                        "Terminated Wine process"
                                    })),
                                    ..Default::default()
                                };
                            }
                            // Full 8-edge resize grip for resizable seamless Win32 apps
                            if self.runner_remote_resizable {
                                let mut mask = 0u8;
                                if x <= wx + 8 { mask |= 1; }
                                if x >= wx + ww - 8 { mask |= 2; }
                                if y <= wy + 6 { mask |= 4; }
                                if y >= wy + wh - 8 { mask |= 8; }
                                if x >= wx + ww - 16 && y >= wy + wh - 16 { mask = 2 | 8; }
                                if mask != 0 {
                                    self.resize_state = Some((WIN_RUNNER, mask, x, y, self.dynamic_rect));
                                    return WineUiAction {
                                        consumed: true,
                                        ..Default::default()
                                    };
                                }
                            }
                            if lay.title_drag.contains(x, y) {
                                if self.last_title_click_which == Some(WIN_RUNNER)
                                    && tick_ms.saturating_sub(self.last_title_click_ms) < 380
                                {
                                    self.toggle_maximize_wine(WIN_RUNNER, min_y, dock_top);
                                    self.last_title_click_which = None;
                                } else {
                                    self.drag_state = Some((WIN_RUNNER, x - wx, y - wy));
                                    self.last_title_click_which = Some(WIN_RUNNER);
                                    self.last_title_click_ms = tick_ms;
                                }
                                return WineUiAction {
                                    consumed: true,
                                    ..Default::default()
                                };
                            }
                        }
                        return WineUiAction {
                            consumed: true,
                            ..Default::default()
                        };
                    }
                }
                WIN_STUDIO if self.rt.bottle_studio_open => {
                    let (wx, wy, ww, wh) = self.studio_rect;
                    if (wx..=wx + ww).contains(&x) && (wy..=wy + wh).contains(&y) {
                        self.focused_app = Some(WIN_STUDIO);
                        let lay = self.compute_studio_layout();
                        let b_idx = self
                            .rt
                            .selected_bottle_idx
                            .min(self.rt.bottles.bottles.len().saturating_sub(1));

                        if button == 0 {
                            if lay.close_btn.contains(x, y) || lay.min_btn.contains(x, y) {
                                self.rt.bottle_studio_open = false;
                                self.show_exe_picker = false;
                                self.recompute_focus();
                                return WineUiAction {
                                    consumed: true,
                                    ..Default::default()
                                };
                            }
                            if lay.max_btn.contains(x, y) {
                                self.toggle_maximize_wine(WIN_STUDIO, min_y, dock_top);
                                return WineUiAction {
                                    consumed: true,
                                    ..Default::default()
                                };
                            }
                            if lay.title_drag.contains(x, y) {
                                if self.last_title_click_which == Some(WIN_STUDIO)
                                    && tick_ms.saturating_sub(self.last_title_click_ms) < 380
                                {
                                    self.toggle_maximize_wine(WIN_STUDIO, min_y, dock_top);
                                    self.last_title_click_which = None;
                                } else {
                                    self.drag_state = Some((WIN_STUDIO, x - wx, y - wy));
                                    self.last_title_click_which = Some(WIN_STUDIO);
                                    self.last_title_click_ms = tick_ms;
                                }
                                return WineUiAction {
                                    consumed: true,
                                    ..Default::default()
                                };
                            }

                            // Sidebar bottle selection
                            for &(idx, r) in &lay.bottle_rows {
                                if r.contains(x, y) {
                                    self.rt.selected_bottle_idx = idx;
                                    return WineUiAction {
                                        consumed: true,
                                        ..Default::default()
                                    };
                                }
                            }
                            // Sidebar "+ New Bottle Template" pills
                            for &(env, r) in &lay.template_pills {
                                if r.contains(x, y) {
                                    let new_idx =
                                        self.rt.bottles.create_bottle_from_template(env, None);
                                    self.rt.selected_bottle_idx = new_idx;
                                    let title = self.rt.bottles.bottles[new_idx].title.clone();
                                    return WineUiAction {
                                        consumed: true,
                                        toast: Some(format!(
                                            "Created '{}' bottle ({})",
                                            title,
                                            env.label()
                                        )),
                                        ..Default::default()
                                    };
                                }
                            }
                            // Sidebar `Run Executable...` OR Stage `Browse Host .exe/.msi...`
                            if lay.sidebar_run_btn.contains(x, y) || lay.hero_run_btn.contains(x, y)
                            {
                                self.studio_tab = StudioTab::Overview;
                                self.show_exe_picker = true;
                                let b_slug = self.selected_bottle_slug();
                                self.rt.emit_host_action_json(format!(
                                    "{{\"action\":\"pick_host_exe\",\"bottleId\":\"{}\"}}",
                                    json_escape_str(&b_slug)
                                ));
                                let msg = if self.vfs_candidates.is_empty() {
                                    if tr {
                                        "Gerçek bir .exe veya .msi dosyası seçin"
                                    } else {
                                        "Select or drop a real Windows .exe / .msi binary"
                                    }
                                } else if tr {
                                    "Aşağıdan bir VFS ikilisi seçin veya bilgisayardan yükleyin"
                                } else {
                                    "Click a VFS binary below or pick a file from host"
                                };
                                return WineUiAction {
                                    consumed: true,
                                    toast: Some(String::from(msg)),
                                    ..Default::default()
                                };
                            }

                            // Stage Tabs
                            for &(tab, r) in &lay.tabs {
                                if r.contains(x, y) {
                                    self.studio_tab = tab;
                                    return WineUiAction {
                                        consumed: true,
                                        ..Default::default()
                                    };
                                }
                            }

                            // Active Tab Controls
                            match self.studio_tab {
                                StudioTab::Overview => {
                                    for &(nid, r) in &lay.vfs_rows {
                                        if r.contains(x, y) {
                                            return WineUiAction {
                                                consumed: true,
                                                launch_vfs_node: Some(nid),
                                                ..Default::default()
                                            };
                                        }
                                    }
                                    if lay.win_ver_card.contains(x, y)
                                        && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                                    {
                                        b.win_version = b.win_version.next();
                                        return WineUiAction {
                                            consumed: true,
                                            toast: Some(format!(
                                                "{} -> {}",
                                                b.title,
                                                b.win_version.label()
                                            )),
                                            ..Default::default()
                                        };
                                    }
                                    if lay.gfx_card.contains(x, y)
                                        && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                                    {
                                        b.graphics = b.graphics.next();
                                        return WineUiAction {
                                            consumed: true,
                                            toast: Some(format!(
                                                "{} -> {}",
                                                b.title,
                                                b.graphics.label()
                                            )),
                                            ..Default::default()
                                        };
                                    }
                                    if lay.retina_card.contains(x, y)
                                        && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                                    {
                                        b.retina_dpi = !b.retina_dpi;
                                        return WineUiAction {
                                            consumed: true,
                                            toast: Some(format!(
                                                "Retina HiDPI {}",
                                                if b.retina_dpi { "ON" } else { "OFF" }
                                            )),
                                            ..Default::default()
                                        };
                                    }
                                    if lay.ntsync_card.contains(x, y)
                                        && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                                    {
                                        b.ntsync_enabled = !b.ntsync_enabled;
                                        return WineUiAction {
                                            consumed: true,
                                            toast: Some(format!(
                                                "Sync -> {}",
                                                if b.ntsync_enabled { "NTSync" } else { "ESync" }
                                            )),
                                            ..Default::default()
                                        };
                                    }
                                    if lay.snap_btn.contains(x, y)
                                        && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                                    {
                                        let ep = b.take_cow_snapshot();
                                        return WineUiAction {
                                            consumed: true,
                                            toast: Some(format!(
                                                "Snapshot #{} saved for '{}'",
                                                ep, b.title
                                            )),
                                            ..Default::default()
                                        };
                                    }
                                    if lay.reset_btn.contains(x, y) {
                                        let slug = self.selected_bottle_slug();
                                        self.rt.wineserver.kill_bottle_processes(&slug);
                                        if self
                                            .rt
                                            .dynamic_app
                                            .as_ref()
                                            .is_some_and(|d| d.bottle_slug == slug)
                                        {
                                            self.rt.dynamic_app = None;
                                        }
                                        if let Ok((epoch, removed)) =
                                            self.rt.bottles.reset_bottle(&slug)
                                        {
                                            self.rt.emit_host_action_json(format!(
                                                "{{\"action\":\"reset_bottle\",\"bottleId\":\"{}\"}}",
                                                json_escape_str(&slug)
                                            ));
                                            return WineUiAction {
                                                consumed: true,
                                                toast: Some(format!(
                                                    "Reset '{}' to clean template (Snap #{})",
                                                    slug, epoch
                                                )),
                                                reset_removed_apps: removed,
                                                ..Default::default()
                                            };
                                        }
                                    }
                                }
                                StudioTab::InstalledPrograms => {
                                    for (slug, _card, lbtn, ubtn) in &lay.app_rows {
                                        if lbtn.contains(x, y) {
                                            return WineUiAction {
                                                consumed: true,
                                                launch_installed_slug: Some(slug.clone()),
                                                ..Default::default()
                                            };
                                        }
                                        if ubtn.contains(x, y)
                                            && let Ok(rem) = self.rt.bottles.clean_uninstall(slug)
                                        {
                                            self.apps_scroll = self.apps_scroll.min(
                                                self.rt.bottles.apps.len().saturating_sub(6),
                                            );
                                            return WineUiAction {
                                                consumed: true,
                                                toast: Some(format!(
                                                    "Uninstalled '{}'",
                                                    rem.display_name
                                                )),
                                                uninstalled_app: Some(rem),
                                                ..Default::default()
                                            };
                                        }
                                    }
                                }
                                StudioTab::DllsAndDeps => {
                                    for &(dll, r) in &lay.dll_chips {
                                        if r.contains(x, y)
                                            && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                                        {
                                            let m = b.cycle_dll_override(dll);
                                            return WineUiAction {
                                                consumed: true,
                                                toast: Some(format!(
                                                    "{dll} -> {}",
                                                    m.label()
                                                )),
                                                ..Default::default()
                                            };
                                        }
                                    }
                                    for &(comp, r) in &lay.comp_chips {
                                        if r.contains(x, y)
                                            && let Some(b) = self.rt.bottles.bottles.get_mut(b_idx)
                                        {
                                            let on = b.toggle_component(comp);
                                            return WineUiAction {
                                                consumed: true,
                                                toast: Some(format!(
                                                    "{} {}",
                                                    comp.label(),
                                                    if on { "enabled" } else { "removed" }
                                                )),
                                                ..Default::default()
                                            };
                                        }
                                    }
                                }
                                StudioTab::TaskManager => {
                                    if lay.kill_all_btn.contains(x, y) {
                                        let killed = self.rt.kill_all_wine_processes();
                                        return WineUiAction {
                                            consumed: true,
                                            toast: Some(format!(
                                                "wineserver -k: terminated {killed} process(es)"
                                            )),
                                            ..Default::default()
                                        };
                                    }
                                    for &(pid, _row, kbtn) in &lay.proc_rows {
                                        if let Some(kb) = kbtn
                                            && kb.contains(x, y)
                                        {
                                            if self
                                                .rt
                                                .dynamic_app
                                                .as_ref()
                                                .is_some_and(|d| d.pid == pid)
                                            {
                                                self.rt.close_dynamic_app();
                                            } else {
                                                self.rt.wineserver.terminate_pid(pid);
                                            }
                                            return WineUiAction {
                                                consumed: true,
                                                toast: Some(format!("Killed PID {pid}")),
                                                ..Default::default()
                                            };
                                        }
                                    }
                                }
                            }
                        }
                        return WineUiAction {
                            consumed: true,
                            ..Default::default()
                        };
                    }
                }
                _ => {}
            }
        }
        WineUiAction::default()
    }
}
