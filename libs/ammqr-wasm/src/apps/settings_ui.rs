// SPDX-License-Identifier: GPL-3.0-only

//! **Ammqr OS Redesigned Settings & Live Personalization Studio**
//! Modeled directly on **Slate Desktop One**, **Canvas OS**, **Forest OS**, and **HitOS 2.0**:
//! - Native **Tri-Mode Semantic Surfaces (`Day`, `Night`, `Midnight`)** with zero pixel-inversion hacks.
//! - Airy `228px` frosted sidebar with Search pill, non-overlapping Account card, and 4 logical groups.
//! - Smoothly scrollable & Y-clipped right stage (`on_mouse_wheel`) with subtle scrollbar indicator.
//! - **Slate-Grade `Appearance` Studio**: `2×6` live gradient Theme Preset Grid (12 one-click themes),
//!   3-column `Customize` bento strip (Day/Night/Midnight Mode cards, 8 Accent orbs, live Glass Opacity
//!   slider, Window Corners, Font Family, Text Size, Randomize/Reset), and full `Desktop, Dock & Top Bar`
//!   controls (Split Pill/Centered/Compact Dock, live Dock Size slider, Magnification, Auto-Hide,
//!   Floating Top Pills, and Canvas OS Desktop Widgets).
//! - Real-time mouse-draggable sliders (`Glass Opacity`, `Dock Size`, `Brightness`, `Volume`, `Key Repeat`).

use ammqr_core::ecosystem::{
    AccountSession, AchievementDaemon, AppearanceTheme, BetaChannel, OpenTelemetryCommons, SealId,
    SealMetal, SettingsCategory, SettingsStore, SettingsSubpage, encrypt_sync_bundle,
    search_settings,
};

use crate::gfx::{
    FB_LEN, draw_aa_line, draw_icon_lock, draw_rounded_border, draw_rounded_border_y_clip,
    draw_soft_shadow, draw_software_update_emblem, draw_sym_bluetooth, draw_sym_bolt,
    draw_sym_chevron_down, draw_sym_chevron_left, draw_sym_chevron_right, draw_sym_diamond,
    draw_sym_display, draw_sym_general, draw_sym_keyboard, draw_sym_palette, draw_sym_refresh,
    draw_sym_search_sm, draw_sym_server, draw_sym_shield, draw_sym_signet_seal, draw_sym_sound,
    draw_sym_user, draw_sym_wifi, draw_theme_swatch_gradient, fill_aa_circle, fill_rect_alpha,
    fill_rounded_rect, fill_rounded_rect_y_clip, fill_vibrancy_glass,
};
use crate::text::{FontFamily, FontKind, TextEngine};
use crate::theme::{
    ACCENTS, DockStyle, OS_THEMES, ThemeMode, ThemePalette, TopBarStyle, UiDesignConfig,
};

const SB_W: i32 = 228;
const STAGE_HEADER_H: i32 = 54;
const STAGE_TOP_PAD: i32 = 66;

const SIDEBAR_GROUPS: [(&str, &[SettingsCategory]); 4] = [
    ("CUSTOMIZATION", &[SettingsCategory::Appearance]),
    (
        "SYSTEM",
        &[
            SettingsCategory::General,
            SettingsCategory::Displays,
            SettingsCategory::Sound,
            SettingsCategory::KeyboardMouse,
            SettingsCategory::Power,
        ],
    ),
    (
        "CONNECTIONS",
        &[
            SettingsCategory::Wifi,
            SettingsCategory::Network,
            SettingsCategory::Bluetooth,
        ],
    ),
    (
        "PRIVACY & UPDATES",
        &[
            SettingsCategory::PrivacySecurity,
            SettingsCategory::SoftwareUpdate,
        ],
    ),
];

/// Snapshot of live `Desktop` / `netfsd` / `UiDesignConfig` state passed into Settings rendering.
pub struct SettingsViewContext {
    pub ssh_keys: Vec<(String, String, String)>,
    pub ota_checking: bool,
    pub ota_updating: bool,
    pub ota_progress: u16,
    pub ota_available: bool,
    pub last_checked: String,
    pub tick_ms: u64,
    pub design: UiDesignConfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsOverlay {
    SignIn {
        mode_direct: bool,
        email_buf: String,
        pass_buf: String,
        active_field: usize,
        create_account: bool,
    },
    TelemetryPayloadInspector,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DragSlider {
    None,
    GlassOpacity,
    DockSize,
    Brightness,
    Volume,
    KeyRepeat,
}

/// Side-effects returned from `SettingsAppState` interactions to synchronize live `Desktop` state.
#[derive(Default)]
pub struct SettingsAction {
    pub toast: Option<String>,
    pub apply_theme_preset: Option<usize>,
    pub set_theme_mode: Option<ThemeMode>,
    pub set_accent_idx: Option<usize>,
    pub set_high_contrast: Option<bool>,
    pub set_light_mode: Option<bool>,
    pub set_wallpaper_idx: Option<usize>,
    pub set_glass_opacity: Option<u8>,
    pub set_corner_radius: Option<f32>,
    pub set_font_family: Option<FontFamily>,
    pub set_font_scale: Option<u8>,
    pub set_dock_style: Option<DockStyle>,
    pub set_dock_size: Option<u16>,
    pub set_dock_magnify: Option<bool>,
    pub set_dock_auto_hide: Option<bool>,
    pub set_topbar_style: Option<TopBarStyle>,
    pub set_desktop_widgets: Option<bool>,
    pub set_brightness: Option<u8>,
    pub set_volume: Option<u8>,
    pub set_wifi: Option<bool>,
    pub set_bluetooth: Option<bool>,
    pub set_firewall: Option<bool>,
    pub set_night_shift: Option<bool>,
    pub set_alert_sounds: Option<bool>,
    pub randomize_theme: bool,
    pub reset_theme: bool,
    pub generate_ssh_key: bool,
    pub copy_ssh_pubkey: bool,
    pub check_updates: bool,
    pub start_update: bool,
    pub set_beta_channel: Option<u8>,
    pub open_activity: bool,
    pub open_setup_studio: bool,
    pub lock_screen: bool,
}

pub struct SettingsAppState {
    pub store: SettingsStore,
    pub account: AccountSession,
    pub achievements: AchievementDaemon,
    pub telemetry: OpenTelemetryCommons,

    pub category: SettingsCategory,
    pub subpage: SettingsSubpage,
    pub history_back: Vec<(SettingsCategory, SettingsSubpage)>,
    pub history_fwd: Vec<(SettingsCategory, SettingsSubpage)>,

    pub search_query: String,
    pub search_focused: bool,
    pub highlight_row: Option<&'static str>,
    pub highlight_ttl_ms: u32,
    pub stage_scroll_y: i32,

    pub beta_dropdown_open: bool,
    pub overlay: Option<SettingsOverlay>,
    pub dragging_monitor: bool,
    pub drag_mon_ox: i32,
    pub drag_mon_oy: i32,
    drag_slider: DragSlider,
    pub revert_accum_ms: u32,
    pub selected_seal_idx: usize,
    pub selected_perm_app: usize,
    pub blueprint_restored: bool,
    pub sync_in_progress_ms: u32,
}

impl Default for SettingsAppState {
    fn default() -> Self {
        Self::new()
    }
}

impl SettingsAppState {
    pub fn new() -> Self {
        let mut ach = AchievementDaemon::new([0x42u8; 32]);
        ach.notifications_enabled = false;
        for id in [
            SealId::FirstLight,
            SealId::BareMetalSovereign,
            SealId::Alchemist,
            SealId::BridgeBuilder,
            SealId::Timekeeper,
            SealId::RemoteNavigator,
            SealId::LeanPurist,
            SealId::FoundingCitizen,
        ] {
            ach.record_event(id, "2026-12-03");
        }
        ach.notifications_enabled = true;

        let store = SettingsStore::default();
        let mut account = AccountSession::SignedOut;
        account.complete_sign_in(
            "Ammar",
            "ammar",
            "ammar@ammqr.org",
            &store.device_name,
            "x86_64",
        );

        Self {
            store,
            account,
            achievements: ach,
            telemetry: OpenTelemetryCommons::new(0x420A_2026),

            // Open directly on the flagship redesigned Appearance & Personalization Studio!
            category: SettingsCategory::Appearance,
            subpage: SettingsSubpage::Root,
            history_back: Vec::new(),
            history_fwd: Vec::new(),

            search_query: String::new(),
            search_focused: false,
            highlight_row: None,
            highlight_ttl_ms: 0,
            stage_scroll_y: 0,

            beta_dropdown_open: false,
            overlay: None,
            dragging_monitor: false,
            drag_mon_ox: 0,
            drag_mon_oy: 0,
            drag_slider: DragSlider::None,
            revert_accum_ms: 0,
            selected_seal_idx: 0,
            selected_perm_app: 0,
            blueprint_restored: false,
            sync_in_progress_ms: 0,
        }
    }

    pub fn has_floating_overlay(&self) -> bool {
        self.overlay.is_some()
    }

    pub fn navigate(&mut self, cat: SettingsCategory, sub: SettingsSubpage) {
        if self.category == cat && self.subpage == sub {
            return;
        }
        self.history_back.push((self.category, self.subpage));
        if self.history_back.len() > 24 {
            self.history_back.remove(0);
        }
        self.history_fwd.clear();
        self.category = cat;
        self.subpage = sub;
        self.stage_scroll_y = 0;
        self.beta_dropdown_open = false;
    }

    pub fn go_back(&mut self) {
        if let Some((cat, sub)) = self.history_back.pop() {
            self.history_fwd.push((self.category, self.subpage));
            self.category = cat;
            self.subpage = sub;
            self.stage_scroll_y = 0;
            self.beta_dropdown_open = false;
        } else if self.subpage != SettingsSubpage::Root {
            self.subpage = SettingsSubpage::Root;
            self.stage_scroll_y = 0;
            self.beta_dropdown_open = false;
        }
    }

    pub fn go_forward(&mut self) {
        if let Some((cat, sub)) = self.history_fwd.pop() {
            self.history_back.push((self.category, self.subpage));
            self.category = cat;
            self.subpage = sub;
            self.stage_scroll_y = 0;
            self.beta_dropdown_open = false;
        }
    }

    pub fn jump_to_search_hit(&mut self, query_row: &'static str, cat: SettingsCategory, sub: SettingsSubpage) {
        self.navigate(cat, sub);
        self.highlight_row = Some(query_row);
        self.highlight_ttl_ms = 1100;
        self.search_focused = false;
    }

    pub fn open_sign_in_sheet(&mut self, mode_direct: bool) {
        if !self.account.is_signed_in() {
            self.account.start_pairing(0x2026_4201);
        }
        self.overlay = Some(SettingsOverlay::SignIn {
            mode_direct,
            email_buf: String::from("negm@ammqr.org"),
            pass_buf: String::from("••••••••••••"),
            active_field: 0,
            create_account: false,
        });
    }

    pub fn complete_demo_sign_in(&mut self, name: &str, user: &str, email: &str) {
        self.account
            .complete_sign_in(name, user, email, &self.store.device_name, "x86_64");
        self.overlay = None;
        self.achievements.record_event(SealId::FirstLight, "2026-11-30");
        self.achievements.record_event(SealId::FoundingCitizen, "2026-11-30");
        self.run_e2ee_sync_now(&[]);
        self.navigate(SettingsCategory::Account, SettingsSubpage::Root);
    }

    pub fn run_e2ee_sync_now(&mut self, ssh_fps: &[String]) {
        if let Some(acc) = self.account.signed_in_mut() {
            let payload =
                self.store
                    .build_sync_payload(ssh_fps.to_vec(), &acc.username, "2026-11-30T22:45:00Z");
            let blob = encrypt_sync_bundle(
                b"ammqr-keychain-sync-master",
                [0x41u8; 16],
                [0x52u8; 12],
                &payload,
            );
            acc.last_sync_bytes = blob.len();
            acc.last_sync_blob = Some(blob);
            acc.last_sync_label = String::from("Encrypted & synced just now");
            self.sync_in_progress_ms = 650;
        }
    }

    pub fn record_seal_event(&mut self, id: SealId) -> bool {
        self.achievements.record_event(id, "2026-11-30")
    }

    pub fn tick(&mut self, dt_ms: u32, tick_ms: u64) {
        if self.highlight_ttl_ms > 0 {
            self.highlight_ttl_ms = self.highlight_ttl_ms.saturating_sub(dt_ms);
            if self.highlight_ttl_ms == 0 {
                self.highlight_row = None;
            }
        }
        if self.sync_in_progress_ms > 0 {
            self.sync_in_progress_ms = self.sync_in_progress_ms.saturating_sub(dt_ms);
        }
        let phase = ((tick_ms / 90) % 16) as i32;
        self.store.mic_level_pct = (22 + ((phase * 7) % 34)) as u8;

        if self.store.revert_countdown_secs > 0 {
            self.revert_accum_ms = self.revert_accum_ms.saturating_add(dt_ms);
            while self.revert_accum_ms >= 1000 {
                self.revert_accum_ms -= 1000;
                self.store.tick_revert_second();
            }
        } else {
            self.revert_accum_ms = 0;
        }
        self.achievements.tick_toasts();
    }

    pub fn is_toolbar_draggable_area(&self, rx: i32, ry: i32) -> bool {
        if self.overlay.is_some() {
            return false;
        }
        if ry <= 36 && rx > 80 && rx < SB_W {
            return true;
        }
        if ry <= STAGE_HEADER_H && rx > SB_W + 90 {
            return true;
        }
        false
    }

    fn stage_content_height(&self) -> i32 {
        match (self.category, self.subpage) {
            (SettingsCategory::Appearance, _) => 730,
            (SettingsCategory::Account, SettingsSubpage::AccountSeals) => 500,
            (SettingsCategory::Account, _) => 520,
            (SettingsCategory::Displays, _) => 540,
            (SettingsCategory::General, SettingsSubpage::Root) => 460,
            (SettingsCategory::PrivacySecurity, _) => 480,
            (SettingsCategory::SoftwareUpdate, _) => 420,
            _ => 380,
        }
    }

    pub fn on_mouse_wheel(&mut self, delta_y: i32, wh: i32) {
        if self.overlay.is_some() {
            return;
        }
        let view_h = (wh - STAGE_TOP_PAD - 12).max(160);
        let max_scroll = (self.stage_content_height() - view_h).max(0);
        let step = if delta_y > 0 { 42 } else { -42 };
        self.stage_scroll_y = (self.stage_scroll_y + step).clamp(0, max_scroll);
    }

    // Native Tri-Mode semantic rendering handles Light/Dark/Midnight cleanly without post-hoc remapping.

    // =========================================================================
    // RENDERING — NATIVE TRI-MODE (DAY / NIGHT / MIDNIGHT) SLATE DESIGN SYSTEM
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        _acc: u32,
        ctx: &SettingsViewContext,
    ) {
        let pal = ctx.design.palette();
        let rad = pal.radius;

        // 1. Unified Frosted Glass Window Container + Left Sidebar Rail
        fill_vibrancy_glass(
            fb,
            blur,
            wx,
            wy,
            ww,
            wh,
            rad,
            pal.window_bg,
            pal.window_alpha,
            pal.border,
            pal.border_alpha,
        );
        fill_vibrancy_glass(
            fb,
            blur,
            wx,
            wy,
            SB_W,
            wh,
            rad,
            pal.sidebar_bg,
            pal.sidebar_alpha,
            pal.border,
            0,
        );
        // Clean straight right seam of sidebar
        fill_rect_alpha(fb, wx + SB_W - 18, wy + 1, 18, wh - 2, pal.sidebar_bg, pal.sidebar_alpha);
        fill_rect_alpha(fb, wx + SB_W, wy + 1, 1, wh - 2, pal.divider, pal.divider_alpha);
        draw_rounded_border(fb, wx, wy, ww, wh, rad, pal.border, pal.border_alpha);

        // 2. Left Sidebar
        self.draw_sidebar(fb, text, wx, wy, SB_W, wh, &pal);

        // 3. Right Stage Header (`54px`) + Clipped Scrollable Content Area
        let stage_x = wx + SB_W + 1;
        let stage_w = ww - SB_W - 1;
        self.draw_stage_header(fb, text, stage_x, wy, stage_w, &pal);

        let clip_top = wy + STAGE_HEADER_H + 1;
        let clip_bot = wy + wh - 10;
        let cw = (stage_w - 48).min(600);
        let cx = stage_x + (stage_w - cw) / 2;
        let cy = wy + STAGE_TOP_PAD - self.stage_scroll_y;

        text.set_clip_y(clip_top, clip_bot);
        match self.category {
            SettingsCategory::Account => self.draw_account_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::Wifi => self.draw_wifi_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::Network => self.draw_network_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::Bluetooth => self.draw_bluetooth_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::General => self.draw_general_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::Appearance => self.draw_appearance_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, &ctx.design),
            SettingsCategory::Displays => self.draw_displays_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, &ctx.design),
            SettingsCategory::Sound => self.draw_sound_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::KeyboardMouse => self.draw_keyboard_mouse_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::Power => self.draw_power_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal),
            SettingsCategory::PrivacySecurity => self.draw_privacy_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, ctx),
            SettingsCategory::SoftwareUpdate => self.draw_software_update_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, ctx),
        }
        text.clear_clip_y();

        // Subtle right-edge scroll indicator thumb when stage is scrollable
        let view_h = (clip_bot - clip_top).max(120);
        let total_h = self.stage_content_height();
        if total_h > view_h {
            let max_s = (total_h - view_h).max(1);
            let thumb_h = ((view_h * view_h) / total_h).clamp(32, view_h - 16);
            let thumb_y = clip_top + 4 + ((self.stage_scroll_y.clamp(0, max_s) * (view_h - thumb_h - 8)) / max_s);
            fill_rounded_rect(fb, wx + ww - 8, thumb_y, 4, thumb_h, 2.0, pal.ink_tertiary, 110);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_sidebar(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        sb_w: i32,
        _wh: i32,
        pal: &ThemePalette,
    ) {
        // Search Pill (`y = wy + 42`, `h = 30`, Slate rounded pill)
        let sx = wx + 14;
        let sy = wy + 42;
        let sw = sb_w - 28;
        let sh = 30;
        fill_rounded_rect(fb, sx, sy, sw, sh, 9.0, pal.input_bg, 235);
        draw_rounded_border(
            fb,
            sx,
            sy,
            sw,
            sh,
            9.0,
            if self.search_focused { pal.accent } else { pal.card_border },
            if self.search_focused { 185 } else { pal.card_border_alpha },
        );
        draw_sym_search_sm(fb, (sx + 13) as f32, (sy + 15) as f32, pal.ink_secondary, 215);
        if self.search_query.is_empty() {
            text.draw(fb, FontKind::SansRegular, 12, sx + 26, sy + 8, "Search...", pal.ink_tertiary, 225);
        } else {
            let disp = if self.search_focused {
                format!("{}|", self.search_query)
            } else {
                self.search_query.clone()
            };
            text.draw_clipped(fb, FontKind::SansRegular, 12, sx + 26, sy + 8, sx + sw - 24, &disp, pal.ink_primary, 250);
            text.draw(fb, FontKind::SansSemiBold, 11, sx + sw - 16, sy + 8, "x", pal.ink_secondary, 215);
        }

        // Instant Search Results Dropdown inside Sidebar
        if !self.search_query.trim().is_empty() {
            let hits = search_settings(&self.search_query);
            let mut hy = wy + 84;
            text.draw(fb, FontKind::SansSemiBold, 10, wx + 16, hy, "RESULTS", pal.ink_tertiary, 220);
            hy += 20;
            if hits.is_empty() {
                text.draw(fb, FontKind::SansRegular, 12, wx + 16, hy + 6, "No matching settings", pal.ink_tertiary, 220);
            } else {
                for hit in hits.iter().take(8) {
                    fill_rounded_rect(fb, wx + 12, hy, sb_w - 24, 44, 9.0, pal.card_bg, 228);
                    draw_rounded_border(fb, wx + 12, hy, sb_w - 24, 44, 9.0, pal.card_border, pal.card_border_alpha);
                    text.draw_clipped(fb, FontKind::SansMedium, 12, wx + 22, hy + 7, wx + sb_w - 20, hit.label, pal.ink_primary, 250);
                    text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 22, hy + 24, wx + sb_w - 20, hit.subtitle, pal.ink_secondary, 225);
                    hy += 50;
                }
            }
            return;
        }

        // Compact Account Profile Card (`y = wy + 82`, `h = 54`)
        let ax = wx + 12;
        let ay = wy + 82;
        let aw = sb_w - 24;
        let ah = 54;
        let acc_sel = self.category == SettingsCategory::Account;
        fill_rounded_rect(
            fb,
            ax,
            ay,
            aw,
            ah,
            11.0,
            if acc_sel { pal.accent_soft } else { pal.card_bg },
            if acc_sel { pal.accent_soft_alpha.saturating_add(24) } else { 215 },
        );
        draw_rounded_border(
            fb,
            ax,
            ay,
            aw,
            ah,
            11.0,
            if acc_sel { pal.accent } else { pal.card_border },
            if acc_sel { 165 } else { pal.card_border_alpha },
        );

        let av_cx = (ax + 26) as f32;
        let av_cy = (ay + ah / 2) as f32;
        match &self.account {
            AccountSession::SignedIn(user) => {
                fill_aa_circle(fb, av_cx, av_cy, 16.5, pal.accent, 235);
                draw_sym_diamond(fb, av_cx, av_cy, 6.2, pal.ink_on_accent, 252);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, ax + 50, ay + 11, ax + aw - 44, &user.display_name, pal.ink_primary, 255);
                let handle = format!("@{}", user.username);
                text.draw_clipped(fb, FontKind::SansRegular, 10, ax + 50, ay + 29, ax + aw - 44, &handle, pal.ink_secondary, 235);

                // Seal count badge
                let pill_w = 34;
                let px = ax + aw - pill_w - 8;
                let py = ay + 17;
                fill_rounded_rect(fb, px, py, pill_w, 20, 10.0, pal.pill_bg, 240);
                draw_sym_diamond(fb, (px + 9) as f32, (py + 10) as f32, 3.4, pal.accent, 250);
                let cnt = format!("{}", self.achievements.unlocked_count());
                text.draw(fb, FontKind::SansSemiBold, 10, px + 17, py + 4, &cnt, pal.ink_primary, 248);
            }
            AccountSession::SignedOut | AccountSession::PairingPending(_) => {
                fill_aa_circle(fb, av_cx, av_cy, 16.5, pal.pill_bg, 245);
                draw_sym_user(fb, av_cx, av_cy, pal.ink_secondary, 235);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, ax + 50, ay + 11, ax + aw - 10, "Sign in to Ammqr", pal.ink_primary, 250);
                text.draw_clipped(fb, FontKind::SansRegular, 10, ax + 50, ay + 29, ax + aw - 10, "Sync, Keychain & Seals", pal.ink_secondary, 220);
            }
        }

        // 4 Clean Slate-Style Category Groups
        let mut ry = wy + 148;
        for (gi, (hdr, items)) in SIDEBAR_GROUPS.iter().enumerate() {
            if gi > 0 {
                ry += 8;
            }
            text.draw(fb, FontKind::SansSemiBold, 9, wx + 18, ry + 2, hdr, pal.ink_tertiary, 225);
            ry += 18;
            for &cat in *items {
                let active = self.category == cat;
                if active {
                    fill_rounded_rect(fb, wx + 12, ry, sb_w - 24, 27, 8.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(16));
                    // Subtle left accent indicator bar
                    fill_rounded_rect(fb, wx + 14, ry + 6, 3, 15, 1.5, pal.accent, 245);
                }
                let ic_col = if active { pal.accent } else { pal.ink_secondary };
                Self::draw_category_icon(fb, cat, (wx + 29) as f32, (ry + 13) as f32, ic_col, if active { 255 } else { 230 });
                let fk = if active { FontKind::SansSemiBold } else { FontKind::SansMedium };
                text.draw_clipped(
                    fb,
                    fk,
                    12,
                    wx + 44,
                    ry + 6,
                    wx + sb_w - 14,
                    cat.title(),
                    if active { pal.ink_primary } else { pal.ink_secondary },
                    252,
                );
                ry += 28;
            }
        }
    }

    fn draw_category_icon(fb: &mut [u8; FB_LEN], cat: SettingsCategory, cx: f32, cy: f32, rgb: u32, a: u8) {
        match cat {
            SettingsCategory::Account => draw_sym_user(fb, cx, cy, rgb, a),
            SettingsCategory::Wifi => draw_sym_wifi(fb, cx, cy, rgb, a),
            SettingsCategory::Network => draw_sym_server(fb, cx, cy, rgb, a),
            SettingsCategory::Bluetooth => draw_sym_bluetooth(fb, cx, cy, rgb, a),
            SettingsCategory::General => draw_sym_general(fb, cx, cy, rgb, a),
            SettingsCategory::Appearance => draw_sym_palette(fb, cx, cy, rgb, a),
            SettingsCategory::Displays => draw_sym_display(fb, cx, cy, rgb, a),
            SettingsCategory::Sound => draw_sym_sound(fb, cx, cy, rgb, a),
            SettingsCategory::KeyboardMouse => draw_sym_keyboard(fb, cx, cy, rgb, a),
            SettingsCategory::Power => draw_sym_bolt(fb, cx, cy, rgb, a),
            SettingsCategory::PrivacySecurity => draw_sym_shield(fb, cx, cy, rgb, a),
            SettingsCategory::SoftwareUpdate => draw_sym_refresh(fb, cx, cy, rgb, a),
        }
    }

    fn draw_stage_header(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        sx: i32,
        wy: i32,
        sw: i32,
        pal: &ThemePalette,
    ) {
        let can_back = !self.history_back.is_empty() || self.subpage != SettingsSubpage::Root;
        let can_fwd = !self.history_fwd.is_empty();

        let bx = sx + 22;
        let by = wy + 14;
        fill_rounded_rect(fb, bx, by, 26, 26, 8.0, pal.pill_bg, if can_back { 235 } else { 110 });
        draw_sym_chevron_left(fb, (bx + 13) as f32, (by + 13) as f32, if can_back { pal.ink_primary } else { pal.ink_tertiary }, 235);

        let fx = bx + 32;
        fill_rounded_rect(fb, fx, by, 26, 26, 8.0, pal.pill_bg, if can_fwd { 235 } else { 110 });
        draw_sym_chevron_right(fb, (fx + 13) as f32, (by + 13) as f32, if can_fwd { pal.ink_primary } else { pal.ink_tertiary }, 235);

        let title = if self.subpage != SettingsSubpage::Root {
            self.subpage.title()
        } else {
            self.category.title()
        };
        text.draw_clipped(fb, FontKind::SansSemiBold, 20, fx + 38, wy + 14, sx + sw - 24, title, pal.ink_primary, 255);
        fill_rect_alpha(fb, sx, wy + STAGE_HEADER_H, sw, 1, pal.divider, pal.divider_alpha);
    }

    // --- Clipped Semantic Bento Primitives ---

    #[allow(clippy::too_many_arguments)]
    fn draw_card(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, h: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        fill_rounded_rect_y_clip(fb, x, y, w, h, pal.card_radius, pal.card_bg, pal.card_alpha, y0, y1);
        draw_rounded_border_y_clip(fb, x, y, w, h, pal.card_radius, pal.card_border, pal.card_border_alpha, y0, y1);
    }

    fn draw_divider(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        if y >= y0 && y < y1 {
            fill_rect_alpha(fb, x + 16, y, w - 32, 1, pal.divider, pal.divider_alpha);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row_highlight(&self, fb: &mut [u8; FB_LEN], row_id: &str, x: i32, y: i32, w: i32, h: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        if self.highlight_row == Some(row_id) && self.highlight_ttl_ms > 0 {
            let a = ((self.highlight_ttl_ms.min(900) * 65) / 900) as u8;
            fill_rounded_rect_y_clip(fb, x + 2, y + 2, w - 4, h - 4, 9.0, pal.accent, a, y0, y1);
            draw_rounded_border_y_clip(fb, x + 2, y + 2, w - 4, h - 4, 9.0, pal.accent, a.saturating_mul(2), y0, y1);
        }
    }

    fn draw_toggle(fb: &mut [u8; FB_LEN], x: i32, y: i32, on: bool, y0: i32, y1: i32, pal: &ThemePalette) {
        if y + 22 <= y0 || y >= y1 {
            return;
        }
        let track = if on { pal.accent } else { pal.control_track };
        fill_rounded_rect_y_clip(fb, x, y, 40, 22, 11.0, track, 255, y0, y1);
        if !on {
            draw_rounded_border_y_clip(fb, x, y, 40, 22, 11.0, pal.card_border, pal.card_border_alpha, y0, y1);
        }
        let kx = if on { x + 29 } else { x + 11 };
        if y + 11 >= y0 + 8 && y + 11 <= y1 - 8 {
            fill_aa_circle(fb, kx as f32, (y + 11) as f32, 8.2, 0xFFFFFF, 255);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toggle_row(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        title: &str,
        subtitle: Option<&str>,
        on: bool,
        row_id: &str,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
    ) {
        self.draw_row_highlight(fb, row_id, x, y, w, h, y0, y1, pal);
        if let Some(sub) = subtitle {
            text.draw_clipped(fb, FontKind::SansMedium, 13, x + 16, y + 9, x + w - 70, title, pal.ink_primary, 252);
            text.draw_clipped(fb, FontKind::SansRegular, 11, x + 16, y + 28, x + w - 70, sub, pal.ink_secondary, 232);
        } else {
            text.draw_clipped(fb, FontKind::SansMedium, 13, x + 16, y + (h - 15) / 2, x + w - 70, title, pal.ink_primary, 252);
        }
        Self::draw_toggle(fb, x + w - 56, y + (h - 22) / 2, on, y0, y1, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_nav_row(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        title: &str,
        subtitle: Option<&str>,
        right_val: Option<&str>,
        row_id: &str,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
    ) {
        self.draw_row_highlight(fb, row_id, x, y, w, h, y0, y1, pal);
        let right_reserve = if right_val.is_some() { 150 } else { 36 };
        if let Some(sub) = subtitle {
            text.draw_clipped(fb, FontKind::SansMedium, 13, x + 16, y + 9, x + w - right_reserve, title, pal.ink_primary, 252);
            text.draw_clipped(fb, FontKind::SansRegular, 11, x + 16, y + 28, x + w - right_reserve, sub, pal.ink_secondary, 232);
        } else {
            text.draw_clipped(fb, FontKind::SansMedium, 13, x + 16, y + (h - 15) / 2, x + w - right_reserve, title, pal.ink_primary, 252);
        }
        if let Some(rv) = right_val {
            let rw = text.measure(FontKind::SansRegular, 12, rv);
            text.draw(fb, FontKind::SansRegular, 12, x + w - 30 - rw, y + (h - 14) / 2, rv, pal.ink_secondary, 235);
        }
        if y + h / 2 >= y0 + 6 && y + h / 2 <= y1 - 6 {
            draw_sym_chevron_right(fb, (x + w - 18) as f32, (y + h / 2) as f32, pal.ink_tertiary, 225);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_btn(
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        label: &str,
        primary: bool,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
    ) {
        if y + h <= y0 || y >= y1 {
            return;
        }
        let bg = if primary { pal.accent } else { pal.pill_bg };
        fill_rounded_rect_y_clip(fb, x, y, w, h, 8.0, bg, 252, y0, y1);
        if !primary {
            draw_rounded_border_y_clip(fb, x, y, w, h, 8.0, pal.card_border, pal.card_border_alpha, y0, y1);
        }
        let fg = if primary { pal.ink_on_accent } else { pal.ink_primary };
        let lw = text.measure(FontKind::SansMedium, 12, label);
        text.draw_clipped(fb, FontKind::SansMedium, 12, x + ((w - lw) / 2).max(6), y + (h - 14) / 2, x + w - 4, label, fg, 255);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, pct: f32, y0: i32, y1: i32, pal: &ThemePalette) {
        if y + 18 <= y0 || y >= y1 {
            return;
        }
        fill_rounded_rect_y_clip(fb, x, y + 7, w, 5, 2.5, pal.control_track, 255, y0, y1);
        let fw = ((w as f32) * pct.clamp(0.0, 1.0)).round() as i32;
        if fw > 3 {
            fill_rounded_rect_y_clip(fb, x, y + 7, fw, 5, 2.5, pal.accent, 255, y0, y1);
        }
        let kx = x + fw.clamp(8, (w - 8).max(8));
        if y + 9 >= y0 + 8 && y + 9 <= y1 - 8 {
            fill_aa_circle(fb, kx as f32, (y + 9) as f32, 8.5, pal.card_border, 140);
            fill_aa_circle(fb, kx as f32, (y + 9) as f32, 7.5, 0xFFFFFF, 255);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_segmented(
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        labels: &[&str],
        selected: usize,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
    ) {
        if y + h <= y0 || y >= y1 || labels.is_empty() {
            return;
        }
        fill_rounded_rect_y_clip(fb, x, y, w, h, 8.0, pal.input_bg, 250, y0, y1);
        draw_rounded_border_y_clip(fb, x, y, w, h, 8.0, pal.card_border, pal.card_border_alpha, y0, y1);
        let n = labels.len() as i32;
        let seg_w = (w - 4) / n;
        for (i, lbl) in labels.iter().enumerate() {
            let sx = x + 2 + (i as i32) * seg_w;
            let sel = i == selected;
            if sel {
                fill_rounded_rect_y_clip(fb, sx, y + 2, seg_w, h - 4, 6.5, pal.accent, 245, y0, y1);
            }
            let lw = text.measure(FontKind::SansMedium, 11, lbl);
            let fg = if sel { pal.ink_on_accent } else { pal.ink_secondary };
            text.draw_clipped(
                fb,
                FontKind::SansMedium,
                11,
                sx + ((seg_w - lw) / 2).max(2),
                y + (h - 13) / 2,
                sx + seg_w - 2,
                lbl,
                fg,
                252,
            );
        }
    }

    // =========================================================================
    // 1. FLAGSHIP APPEARANCE & PERSONALIZATION STUDIO (SLATE DESKTOP ONE!)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_appearance_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
        design: &UiDesignConfig,
    ) {
        // --- SECTION 1: `Themes` (2 × 6 = 12 Curated One-Click Live Theme Swatch Cards) ---
        text.draw(fb, FontKind::SansSemiBold, 14, cx + 2, cy, "Themes", pal.ink_primary, 255);
        Self::draw_pill_btn(fb, text, cx + cw - 104, cy - 4, 104, 26, "Randomize", false, y0, y1, pal);

        let grid_y = cy + 28;
        let gap_x = 10;
        let gap_y = 12;
        let cols = 6;
        let sw_w = (cw - gap_x * (cols - 1)) / cols;
        let sw_h = 54;
        let row_stride = sw_h + 22 + gap_y;

        for (i, preset) in OS_THEMES.iter().enumerate() {
            let col = (i as i32) % cols;
            let row = (i as i32) / cols;
            let tx = cx + col * (sw_w + gap_x);
            let ty = grid_y + row * row_stride;
            let selected = design.active_theme_idx == i;

            // Smooth gradient + luminous orb thumbnail
            draw_theme_swatch_gradient(
                fb,
                tx,
                ty,
                sw_w,
                sw_h,
                10.0,
                preset.swatch_top,
                preset.swatch_bot,
                preset.swatch_orb,
                y0,
                y1,
            );
            // Miniature mode + accent preview bar at bottom of swatch (exact Slate Desktop One!)
            let bar_y = ty + sw_h - 14;
            let bar_bg = match preset.mode {
                ThemeMode::Day => 0xF8FAFC,
                ThemeMode::Night => 0x1E2430,
                ThemeMode::Midnight => 0x090A0F,
            };
            let acc_rgb = if preset.mode == ThemeMode::Day {
                ACCENTS[preset.accent_idx].light_rgb
            } else {
                ACCENTS[preset.accent_idx].dark_rgb
            };
            fill_rounded_rect_y_clip(fb, tx + 4, bar_y, sw_w - 8, 10, 4.0, bar_bg, 238, y0, y1);
            fill_rounded_rect_y_clip(fb, tx + sw_w - 22, bar_y + 3, 14, 4, 2.0, acc_rgb, 255, y0, y1);

            draw_rounded_border_y_clip(
                fb,
                tx,
                ty,
                sw_w,
                sw_h,
                10.0,
                if selected { pal.accent } else { pal.card_border },
                if selected { 250 } else { pal.card_border_alpha },
                y0,
                y1,
            );
            if selected && ty + 14 >= y0 + 8 && ty + 14 <= y1 - 8 {
                let ckx = (tx + 12) as f32;
                let cky = (ty + 12) as f32;
                fill_aa_circle(fb, ckx, cky, 7.0, pal.accent, 252);
                draw_aa_line(fb, ckx - 3.0, cky, ckx - 0.5, cky + 2.5, 1.1, pal.ink_on_accent, 255);
                draw_aa_line(fb, ckx - 0.5, cky + 2.5, ckx + 3.2, cky - 2.6, 1.1, pal.ink_on_accent, 255);
            }
            let nw = text.measure(FontKind::SansMedium, 11, preset.name);
            text.draw_clipped(
                fb,
                if selected { FontKind::SansSemiBold } else { FontKind::SansRegular },
                11,
                tx + ((sw_w - nw) / 2).max(0),
                ty + sw_h + 5,
                tx + sw_w,
                preset.name,
                if selected { pal.ink_primary } else { pal.ink_secondary },
                248,
            );
        }

        // --- SECTION 2: `Customize` (Exact Slate Desktop One 3-Column Bento Studio!) ---
        let cust_lbl_y = grid_y + 2 * row_stride + 6;
        text.draw(fb, FontKind::SansSemiBold, 14, cx + 2, cust_lbl_y, "Customize", pal.ink_primary, 255);

        let card_y = cust_lbl_y + 24;
        let card_h = 196;
        Self::draw_card(fb, cx, card_y, cw, card_h, y0, y1, pal);

        // Col 1: Mode (`Day` / `Night` / `Midnight` miniature preview stack)
        let col1_x = cx + 16;
        let col1_w = 104;
        text.draw(fb, FontKind::SansMedium, 11, col1_x, card_y + 12, "Mode", pal.ink_secondary, 235);
        let modes = [
            (ThemeMode::Day, 0xF8FAFC, 0xDCE6F2, 0x0F172A),
            (ThemeMode::Night, 0x1B2230, 0x2C3649, 0xF8FAFC),
            (ThemeMode::Midnight, 0x07080C, 0x161924, 0xFFFFFF),
        ];
        for (mi, (m, bg, chip, fg)) in modes.iter().enumerate() {
            let my = card_y + 32 + (mi as i32) * 50;
            let sel = design.mode == *m;
            fill_rounded_rect_y_clip(fb, col1_x, my, col1_w, 42, 9.0, *bg, 255, y0, y1);
            fill_rounded_rect_y_clip(fb, col1_x + 8, my + 8, 34, 8, 4.0, *chip, 255, y0, y1);
            draw_rounded_border_y_clip(
                fb,
                col1_x,
                my,
                col1_w,
                42,
                9.0,
                if sel { pal.accent } else { pal.card_border },
                if sel { 250 } else { 110 },
                y0,
                y1,
            );
            text.draw(fb, FontKind::SansMedium, 11, col1_x + 10, my + 22, m.label(), *fg, 245);
            if sel && my + 14 >= y0 + 8 && my + 14 <= y1 - 8 {
                let kx = (col1_x + col1_w - 14) as f32;
                let ky = (my + 14) as f32;
                fill_aa_circle(fb, kx, ky, 6.5, pal.accent, 255);
                draw_aa_line(fb, kx - 2.6, ky, kx - 0.4, ky + 2.2, 1.0, pal.ink_on_accent, 255);
                draw_aa_line(fb, kx - 0.4, ky + 2.2, kx + 2.8, ky - 2.3, 1.0, pal.ink_on_accent, 255);
            }
        }

        // Vertical hairline divider 1
        let d1_x = col1_x + col1_w + 16;
        if card_y + 14 < y1 && card_y + card_h - 14 > y0 {
            let top = (card_y + 14).max(y0);
            let bot = (card_y + card_h - 14).min(y1);
            fill_rect_alpha(fb, d1_x, top, 1, (bot - top).max(0), pal.divider, pal.divider_alpha);
        }

        // Col 2: Accent Orbs (8 colors) + Live Glass Opacity Slider + Window Corners
        let col2_x = d1_x + 16;
        let col2_w = 248;
        text.draw(fb, FontKind::SansMedium, 11, col2_x, card_y + 12, "Accent", pal.ink_secondary, 235);
        let acc_name = ACCENTS[design.accent_idx.min(ACCENTS.len() - 1)].name;
        let anw = text.measure(FontKind::SansMedium, 11, acc_name);
        text.draw(fb, FontKind::SansMedium, 11, col2_x + col2_w - anw, card_y + 12, acc_name, pal.accent, 248);

        for (ai, spec) in ACCENTS.iter().enumerate() {
            let ox = col2_x + 12 + (ai as i32) * 31;
            let oy = card_y + 44;
            let rgb = if pal.is_light { spec.light_rgb } else { spec.dark_rgb };
            let sel = design.accent_idx == ai;
            if oy >= y0 + 12 && oy <= y1 - 12 {
                if sel {
                    fill_aa_circle(fb, ox as f32, oy as f32, 12.5, pal.ink_primary, 210);
                    fill_aa_circle(fb, ox as f32, oy as f32, 10.6, pal.card_bg, 255);
                }
                fill_aa_circle(fb, ox as f32, oy as f32, 9.2, rgb, 255);
                if sel {
                    draw_aa_line(fb, ox as f32 - 3.0, oy as f32, ox as f32 - 0.5, oy as f32 + 2.5, 1.1, spec.ink_on_accent, 255);
                    draw_aa_line(fb, ox as f32 - 0.5, oy as f32 + 2.5, ox as f32 + 3.2, oy as f32 - 2.6, 1.1, spec.ink_on_accent, 255);
                }
            }
        }

        // Glass Opacity Live Slider (`y = card_y + 74..122`)
        text.draw(fb, FontKind::SansMedium, 11, col2_x, card_y + 72, "Glass Opacity", pal.ink_secondary, 235);
        let gl_pct = ((design.glass_opacity.saturating_sub(170) as u32) * 100 / 82).min(100);
        let gl_lbl = format!("{gl_pct}%");
        let glw = text.measure(FontKind::SansMedium, 11, &gl_lbl);
        text.draw(fb, FontKind::SansMedium, 11, col2_x + col2_w - glw, card_y + 72, &gl_lbl, pal.ink_primary, 240);
        Self::draw_slider(fb, col2_x, card_y + 92, col2_w, gl_pct as f32 / 100.0, y0, y1, pal);

        // Window Corners (`y = card_y + 132..182`)
        text.draw(fb, FontKind::SansMedium, 11, col2_x, card_y + 128, "Window Corners", pal.ink_secondary, 235);
        let rad_sel = if design.corner_radius <= 10.0 {
            0
        } else if design.corner_radius <= 18.0 {
            1
        } else {
            2
        };
        Self::draw_segmented(fb, text, col2_x, card_y + 148, col2_w, 30, &["Sharp", "Smooth", "Fluid"], rad_sel, y0, y1, pal);

        // Vertical hairline divider 2
        let d2_x = col2_x + col2_w + 16;
        if card_y + 14 < y1 && card_y + card_h - 14 > y0 {
            let top = (card_y + 14).max(y0);
            let bot = (card_y + card_h - 14).min(y1);
            fill_rect_alpha(fb, d2_x, top, 1, (bot - top).max(0), pal.divider, pal.divider_alpha);
        }

        // Col 3: Typography (Font Family + Text Scale) + Reset Button
        let col3_x = d2_x + 16;
        let col3_w = (cx + cw - 16 - col3_x).max(120);
        text.draw(fb, FontKind::SansMedium, 11, col3_x, card_y + 12, "Font Family", pal.ink_secondary, 235);
        Self::draw_segmented(
            fb,
            text,
            col3_x,
            card_y + 32,
            col3_w,
            30,
            &["Jakarta", "Inter"],
            design.font_family as usize,
            y0,
            y1,
            pal,
        );

        text.draw(fb, FontKind::SansMedium, 11, col3_x, card_y + 76, "Text Size", pal.ink_secondary, 235);
        Self::draw_segmented(
            fb,
            text,
            col3_x,
            card_y + 96,
            col3_w,
            30,
            &["Sm", "Md", "Lg"],
            design.font_scale_mode as usize,
            y0,
            y1,
            pal,
        );

        Self::draw_pill_btn(fb, text, col3_x, card_y + 148, col3_w, 30, "Reset Default", false, y0, y1, pal);

        // --- SECTION 3: `Desktop, Dock & Top Bar` (Scrollable Bento Card right below!) ---
        let dk_lbl_y = card_y + card_h + 20;
        text.draw(fb, FontKind::SansSemiBold, 14, cx + 2, dk_lbl_y, "Desktop, Dock & Top Bar", pal.ink_primary, 255);

        let dk_y = dk_lbl_y + 24;
        let dk_h = 286;
        Self::draw_card(fb, cx, dk_y, cw, dk_h, y0, y1, pal);

        // Row 1 (`0..50`): Dock Style
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, dk_y + 16, "Dock Style", pal.ink_primary, 252);
        Self::draw_segmented(
            fb,
            text,
            cx + cw - 252,
            dk_y + 10,
            236,
            30,
            &["Split Pill", "Centered", "Compact"],
            design.dock_style as usize,
            y0,
            y1,
            pal,
        );

        // Row 2 (`50..108`): Dock Icon Size Live Slider
        Self::draw_divider(fb, cx, dk_y + 50, cw, y0, y1, pal);
        self.draw_row_highlight(fb, "dock_size", cx, dk_y + 50, cw, 58, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, dk_y + 60, "Dock Icon Size", pal.ink_primary, 252);
        let sz_lbl = format!("{} px", design.dock_icon_size);
        let sw = text.measure(FontKind::SansMedium, 12, &sz_lbl);
        text.draw(fb, FontKind::SansMedium, 12, cx + cw - 16 - sw, dk_y + 60, &sz_lbl, pal.accent, 248);
        let d_pct = (design.dock_icon_size.saturating_sub(36) as f32) / 20.0;
        Self::draw_slider(fb, cx + 16, dk_y + 82, cw - 32, d_pct, y0, y1, pal);

        // Row 3 (`108..152`): Dock Magnification
        Self::draw_divider(fb, cx, dk_y + 108, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, dk_y + 108, cw, 44, "Dock Hover Magnification", None, design.dock_magnify, "dock_mag", y0, y1, pal);

        // Row 4 (`152..196`): Auto-Hide Dock
        Self::draw_divider(fb, cx, dk_y + 152, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, dk_y + 152, cw, 44, "Automatically hide and show Dock", None, design.dock_auto_hide, "dock_hide", y0, y1, pal);

        // Row 5 (`196..242`): Top Bar Style
        Self::draw_divider(fb, cx, dk_y + 196, cw, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, dk_y + 211, "Top Bar Style", pal.ink_primary, 252);
        Self::draw_segmented(
            fb,
            text,
            cx + cw - 224,
            dk_y + 204,
            208,
            30,
            &["Floating Pills", "Unified Bar"],
            design.topbar_style as usize,
            y0,
            y1,
            pal,
        );

        // Row 6 (`242..286`): Desktop Widgets (Canvas OS Floating Clock + System Status)
        Self::draw_divider(fb, cx, dk_y + 242, cw, y0, y1, pal);
        self.draw_toggle_row(
            fb,
            text,
            cx,
            dk_y + 242,
            cw,
            44,
            "Floating Desktop Clock & Widgets",
            None,
            design.desktop_widgets,
            "desk_widgets",
            y0,
            y1,
            pal,
        );
    }

    // =========================================================================
    // 2. AMMQR ACCOUNT & 12 SEALS (FIXED OVERLAP!)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_account_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
    ) {
        if self.subpage == SettingsSubpage::AccountSeals {
            self.draw_seals_gallery_subpage(fb, text, cx, cy, cw, y0, y1, pal);
            return;
        }

        match &self.account {
            AccountSession::SignedOut | AccountSession::PairingPending(_) => {
                Self::draw_card(fb, cx, cy, cw, 224, y0, y1, pal);
                let mx = (cx + cw / 2) as f32;
                if cy + 50 >= y0 + 24 && cy + 50 <= y1 - 24 {
                    fill_aa_circle(fb, mx, (cy + 50) as f32, 26.0, pal.pill_bg, 255);
                    draw_sym_user(fb, mx, (cy + 50) as f32, pal.accent, 248);
                }
                let h1 = "Sign in with Ammqr ID";
                let w1 = text.measure(FontKind::SansSemiBold, 16, h1);
                text.draw(fb, FontKind::SansSemiBold, 16, cx + (cw - w1) / 2, cy + 90, h1, pal.ink_primary, 255);
                let sub = "Optional end-to-end encrypted sync, Keychain, System Blueprint & Seals.";
                let ws = text.measure(FontKind::SansRegular, 12, sub);
                text.draw_clipped(fb, FontKind::SansRegular, 12, cx + ((cw - ws) / 2).max(16), cy + 116, cx + cw - 16, sub, pal.ink_secondary, 235);
                let sub2 = "Ammqr OS works 100% locally without an account.";
                let ws2 = text.measure(FontKind::SansRegular, 11, sub2);
                text.draw(fb, FontKind::SansRegular, 11, cx + (cw - ws2) / 2, cy + 138, sub2, pal.ink_tertiary, 225);
                Self::draw_pill_btn(fb, text, cx + cw / 2 - 134, cy + 168, 128, 32, "Pair with Code", true, y0, y1, pal);
                Self::draw_pill_btn(fb, text, cx + cw / 2 + 6, cy + 168, 128, 32, "Email Sign In", false, y0, y1, pal);

                let cy2 = cy + 240;
                Self::draw_card(fb, cx, cy2, cw, 130, y0, y1, pal);
                self.draw_seals_summary_block(fb, text, cx, cy2, cw, y0, y1, pal);
            }
            AccountSession::SignedIn(user) => {
                // Clean Hero Identity Bento Card (`h = 70`) — ZERO overlap between name & Sign Out!
                Self::draw_card(fb, cx, cy, cw, 70, y0, y1, pal);
                if cy + 35 >= y0 + 20 && cy + 35 <= y1 - 20 {
                    fill_aa_circle(fb, (cx + 38) as f32, (cy + 35) as f32, 21.0, pal.accent, 240);
                    draw_sym_diamond(fb, (cx + 38) as f32, (cy + 35) as f32, 8.0, pal.ink_on_accent, 255);
                }
                text.draw_clipped(fb, FontKind::SansSemiBold, 16, cx + 70, cy + 15, cx + cw - 116, &user.display_name, pal.ink_primary, 255);
                let meta = format!("@{}  ·  ammqr.org/u/{}", user.username, user.username);
                text.draw_clipped(fb, FontKind::SansRegular, 12, cx + 70, cy + 38, cx + cw - 116, &meta, pal.ink_secondary, 235);
                Self::draw_pill_btn(fb, text, cx + cw - 96, cy + 20, 80, 30, "Sign Out", false, y0, y1, pal);

                // Card 1: Encrypted Sync (`y = cy + 84`, `h = 194`)
                let y2 = cy + 84;
                Self::draw_card(fb, cx, y2, cw, 194, y0, y1, pal);
                text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, y2 + 10, "Encrypted Sync", pal.ink_primary, 255);
                let sync_sub = if self.sync_in_progress_ms > 0 {
                    "Encrypting locally...".to_string()
                } else {
                    String::from("End-to-end encrypted with your personal key")
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y2 + 28, cx + cw - 108, &sync_sub, pal.ink_secondary, 230);
                Self::draw_pill_btn(fb, text, cx + cw - 96, y2 + 12, 80, 26, "Sync Now", false, y0, y1, pal);
                Self::draw_divider(fb, cx, y2 + 48, cw, y0, y1, pal);

                let rows: [(&str, bool, &str, bool); 4] = [
                    ("System Preferences", user.sync_toggles.preferences_and_shortcuts, "sync_prefs", false),
                    ("Keychain & SSH", user.sync_toggles.keychain_and_ssh_keys, "sync_keys", false),
                    ("Notes", user.sync_toggles.notes, "sync_notes", false),
                    ("System Blueprint", user.sync_toggles.system_blueprint, "sync_bp", true),
                ];
                for (i, (lbl, on, id, show_restore)) in rows.iter().enumerate() {
                    let ry = y2 + 48 + (i as i32) * 36;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                    }
                    self.draw_row_highlight(fb, id, cx, ry, cw, 36, y0, y1, pal);
                    let right_clip = if *show_restore { cx + cw - 172 } else { cx + cw - 70 };
                    text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 18, ry + 10, right_clip, lbl, pal.ink_primary, 252);
                    if *show_restore {
                        let btn_lbl = if self.blueprint_restored { "Restored" } else { "Restore Apps" };
                        Self::draw_pill_btn(fb, text, cx + cw - 166, ry + 6, 98, 24, btn_lbl, false, y0, y1, pal);
                    }
                    Self::draw_toggle(fb, cx + cw - 56, ry + 7, *on, y0, y1, pal);
                }

                // Card 2: Achievements & Seals (`y = y2 + 208`, `h = 130`)
                let y3 = y2 + 208;
                Self::draw_card(fb, cx, y3, cw, 130, y0, y1, pal);
                self.draw_seals_summary_block(fb, text, cx, y3, cw, y0, y1, pal);

                // Card 3: Your Devices (`y = y3 + 144`, `h = 90`)
                let y4 = y3 + 144;
                Self::draw_card(fb, cx, y4, cw, 90, y0, y1, pal);
                text.draw(fb, FontKind::SansSemiBold, 12, cx + 16, y4 + 10, "Your Devices", pal.ink_primary, 252);
                for (i, dev) in user.devices.iter().take(2).enumerate() {
                    let ry = y4 + 34 + (i as i32) * 24;
                    let line = format!("{}  ·  {}", dev.name, dev.status_label);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, cx + 16, ry + 2, cx + cw - 90, &line, pal.ink_primary, 245);
                    if !dev.is_current {
                        text.draw(fb, FontKind::SansMedium, 11, cx + cw - 64, ry + 3, "Remove", pal.status_red, 235);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_seals_summary_block(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        y: i32,
        cw: i32,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
    ) {
        self.draw_row_highlight(fb, "seals", cx, y, cw, 130, y0, y1, pal);
        let cnt = self.achievements.unlocked_count();
        text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, y + 12, "Achievements & Seals", pal.ink_primary, 255);
        let stat = format!("{cnt} of 12 Unlocked");
        text.draw(fb, FontKind::SansMedium, 11, cx + 178, y + 13, &stat, pal.accent, 242);
        text.draw(fb, FontKind::SansMedium, 12, cx + cw - 78, y + 12, "View All", pal.ink_secondary, 238);
        if y + 18 >= y0 + 6 && y + 18 <= y1 - 6 {
            draw_sym_chevron_right(fb, (cx + cw - 18) as f32, (y + 18) as f32, pal.ink_tertiary, 225);
        }

        let showcase = [
            SealId::FirstLight,
            SealId::BareMetalSovereign,
            SealId::Alchemist,
            SealId::BridgeBuilder,
        ];
        let slot_w = (cw - 24) / 4;
        for (i, id) in showcase.iter().enumerate() {
            let sx = cx + 12 + (i as i32) * slot_w;
            let mid_x = sx + slot_w / 2;
            let meta = id.meta();
            let unlocked = self.achievements.is_unlocked(*id);
            let mcol = Self::seal_metal_rgb(meta.metal, pal);
            if y + 66 >= y0 + 20 && y + 66 <= y1 - 20 {
                draw_sym_signet_seal(fb, mid_x as f32, (y + 66) as f32, 21.0, *id as u8, mcol, unlocked);
            }
            let short_name = match id {
                SealId::BareMetalSovereign => "Bare-Metal",
                _ => meta.name,
            };
            let nw = text.measure(FontKind::SansMedium, 11, short_name);
            text.draw_clipped(
                fb,
                FontKind::SansMedium,
                11,
                (mid_x - nw / 2).max(sx + 2),
                y + 96,
                sx + slot_w - 2,
                short_name,
                if unlocked { pal.ink_primary } else { pal.ink_tertiary },
                248,
            );
            let lw = text.measure(FontKind::SansRegular, 10, meta.latin);
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                10,
                (mid_x - lw / 2).max(sx + 2),
                y + 112,
                sx + slot_w - 2,
                meta.latin,
                if unlocked { pal.accent } else { pal.ink_tertiary },
                220,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_seals_gallery_subpage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
    ) {
        Self::draw_card(fb, cx, cy, cw, 48, y0, y1, pal);
        let sub = format!("{} of 12 engineering seals earned  ·  Ed25519 verified", self.achievements.unlocked_count());
        self.draw_toggle_row(
            fb,
            text,
            cx,
            cy,
            cw,
            48,
            "Seal Unlock Notifications",
            Some(&sub),
            self.achievements.notifications_enabled,
            "seals_notif",
            y0,
            y1,
            pal,
        );

        let gy = cy + 60;
        let gap = 10;
        let card_w = (cw - gap * 2) / 3;
        let card_h = 84;
        for (i, id) in SealId::ALL.iter().enumerate() {
            let col = (i % 3) as i32;
            let row = (i / 3) as i32;
            let x = cx + col * (card_w + gap);
            let y = gy + row * (card_h + gap);
            let meta = id.meta();
            let unlocked = self.achievements.is_unlocked(*id);
            let selected = self.selected_seal_idx == i;
            let mcol = Self::seal_metal_rgb(meta.metal, pal);

            fill_rounded_rect_y_clip(fb, x, y, card_w, card_h, 11.0, if selected { pal.card_elevated } else { pal.card_bg }, pal.card_alpha, y0, y1);
            draw_rounded_border_y_clip(
                fb,
                x,
                y,
                card_w,
                card_h,
                11.0,
                if selected { pal.accent } else if unlocked { mcol } else { pal.card_border },
                if selected { 220 } else { pal.card_border_alpha },
                y0,
                y1,
            );
            if y + 34 >= y0 + 18 && y + 34 <= y1 - 18 {
                draw_sym_signet_seal(fb, (x + 28) as f32, (y + 34) as f32, 17.0, *id as u8, mcol, unlocked);
            }
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, x + 54, y + 16, x + card_w - 8, meta.name, if unlocked { pal.ink_primary } else { pal.ink_secondary }, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 10, x + 54, y + 34, x + card_w - 8, meta.latin, if unlocked { mcol } else { pal.ink_tertiary }, 225);
            let status_txt = if let Some(u) = self.achievements.get_unlocked(*id) {
                format!("Unlocked · {}", u.unlocked_at)
            } else {
                String::from("Locked")
            };
            text.draw_clipped(fb, FontKind::SansRegular, 10, x + 12, y + 62, x + card_w - 10, &status_txt, if unlocked { pal.ink_secondary } else { pal.ink_tertiary }, 220);
        }

        let fy = gy + 4 * (card_h + gap) + 4;
        let sel_meta = SealId::ALL[self.selected_seal_idx.min(11)].meta();
        Self::draw_card(fb, cx, fy, cw, 38, y0, y1, pal);
        let detail = format!("{} ({}) — {}", sel_meta.name, sel_meta.latin, sel_meta.criterion);
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 14, fy + 12, cx + cw - 14, &detail, pal.ink_secondary, 240);
    }

    fn seal_metal_rgb(m: SealMetal, pal: &ThemePalette) -> u32 {
        match m {
            SealMetal::Gold => pal.accent,
            SealMetal::Silver => pal.ink_secondary,
            SealMetal::Titanium => pal.accent_hi,
        }
    }

    // =========================================================================
    // 3. WI-FI, NETWORK & BLUETOOTH
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_wifi_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        if self.subpage == SettingsSubpage::WifiDetails {
            Self::draw_card(fb, cx, cy, cw, 196, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 16, "Configure IPv4", pal.ink_primary, 252);
            Self::draw_segmented(fb, text, cx + cw - 168, cy + 10, 152, 28, &["DHCP", "Manual"], usize::from(!self.store.ip_mode_dhcp), y0, y1, pal);

            Self::draw_divider(fb, cx, cy + 48, cw, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 63, "IP Address", pal.ink_primary, 250);
            let ip_w = text.measure(FontKind::MonoRegular, 12, &self.store.manual_ip);
            text.draw(fb, FontKind::MonoRegular, 12, cx + cw - 16 - ip_w, cy + 64, &self.store.manual_ip, pal.ink_secondary, 238);

            Self::draw_divider(fb, cx, cy + 96, cw, y0, y1, pal);
            self.draw_row_highlight(fb, "dns_servers", cx, cy + 96, cw, 48, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 112, "DNS Servers", pal.ink_primary, 250);
            let dns_w = text.measure(FontKind::MonoRegular, 12, &self.store.dns_servers);
            text.draw(fb, FontKind::MonoRegular, 12, cx + cw - 16 - dns_w, cy + 113, &self.store.dns_servers, pal.ink_secondary, 238);

            Self::draw_divider(fb, cx, cy + 144, cw, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 160, "Proxies", pal.ink_primary, 250);
            let pw = text.measure(FontKind::SansRegular, 12, &self.store.proxy_mode);
            text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - pw, cy + 161, &self.store.proxy_mode, pal.ink_secondary, 238);
            return;
        }

        text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy, "Connections", pal.ink_secondary, 235);
        let y1_card = cy + 20;
        Self::draw_card(fb, cx, y1_card, cw, if self.store.wifi_enabled { 108 } else { 52 }, y0, y1, pal);
        let status = if self.store.wifi_enabled { "Connected" } else { "Off" };
        self.draw_toggle_row(fb, text, cx, y1_card, cw, 52, "Wi-Fi", Some(status), self.store.wifi_enabled, "wifi", y0, y1, pal);
        if self.store.wifi_enabled {
            Self::draw_divider(fb, cx, y1_card + 52, cw, y0, y1, pal);
            if y1_card + 80 >= y0 + 6 && y1_card + 80 <= y1 - 6 {
                fill_aa_circle(fb, (cx + 22) as f32, (y1_card + 80) as f32, 4.0, pal.status_green, 252);
                draw_icon_lock(fb, (cx + cw - 134) as f32, (y1_card + 80) as f32, pal.ink_secondary, 225);
                draw_sym_wifi(fb, (cx + cw - 112) as f32, (y1_card + 80) as f32, pal.accent, 245);
            }
            let active_ssid = self.store.wifi_networks.iter().find(|n| n.connected).map(|n| n.ssid.as_str()).unwrap_or("Ammqr Studio 6GHz");
            text.draw(fb, FontKind::SansMedium, 13, cx + 34, y1_card + 72, active_ssid, pal.ink_primary, 255);
            Self::draw_pill_btn(fb, text, cx + cw - 92, y1_card + 67, 76, 26, "Details...", false, y0, y1, pal);

            let y2 = y1_card + 132;
            text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, y2 - 20, "Other Networks", pal.ink_secondary, 235);
            let others: Vec<_> = self.store.wifi_networks.iter().filter(|n| !n.connected).collect();
            Self::draw_card(fb, cx, y2, cw, (others.len() as i32) * 46, y0, y1, pal);
            for (i, net) in others.iter().enumerate() {
                let ry = y2 + (i as i32) * 46;
                if i > 0 {
                    Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                }
                if ry + 23 >= y0 + 8 && ry + 23 <= y1 - 8 {
                    draw_sym_wifi(fb, (cx + 24) as f32, (ry + 23) as f32, pal.ink_secondary, 230);
                    if net.secured {
                        draw_icon_lock(fb, (cx + cw - 84) as f32, (ry + 23) as f32, pal.ink_tertiary, 215);
                    }
                }
                text.draw(fb, FontKind::SansMedium, 13, cx + 44, ry + 15, &net.ssid, pal.ink_primary, 250);
                let sec = if net.secured { "Connect" } else { "Open" };
                text.draw(fb, FontKind::SansMedium, 12, cx + cw - 66, ry + 16, sec, pal.accent, 235);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_network_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        Self::draw_card(fb, cx, cy, cw, 184, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy, cw, 46, "Wi-Fi", None, Some(if self.store.wifi_enabled { "Connected" } else { "Off" }), "net_wifi", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 46, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, "Ethernet", None, Some("Not Connected"), "net_eth", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 92, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, cy + 92, cw, 46, "Firewall", Some("Block incoming unauthorized connections"), self.store.firewall_enabled, "net_fw", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 138, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, cy + 138, cw, 46, "VPN", Some(if self.store.vpn_connected { "Connected" } else { "Disconnected" }), self.store.vpn_connected, "net_vpn", y0, y1, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bluetooth_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        Self::draw_card(fb, cx, cy, cw, 52, y0, y1, pal);
        let sub = if self.store.bluetooth_enabled {
            format!("Discoverable as “{}”", self.store.device_name)
        } else {
            String::from("Off")
        };
        self.draw_toggle_row(fb, text, cx, cy, cw, 52, "Bluetooth", Some(&sub), self.store.bluetooth_enabled, "bluetooth", y0, y1, pal);
        if !self.store.bluetooth_enabled {
            return;
        }
        let paired: Vec<_> = self.store.bt_devices.iter().filter(|d| d.paired).collect();
        let y2 = cy + 78;
        text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, y2 - 20, "My Devices", pal.ink_secondary, 235);
        Self::draw_card(fb, cx, y2, cw, (paired.len() as i32) * 52, y0, y1, pal);
        for (i, d) in paired.iter().enumerate() {
            let ry = y2 + (i as i32) * 52;
            if i > 0 {
                Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
            }
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, ry + 10, &d.name, pal.ink_primary, 252);
            let sub = if d.connected {
                format!("Connected  ·  Battery {}%", d.battery_pct)
            } else {
                String::from("Not Connected")
            };
            text.draw(fb, FontKind::SansRegular, 11, cx + 16, ry + 28, &sub, if d.connected { pal.status_green } else { pal.ink_secondary }, 235);
            Self::draw_pill_btn(fb, text, cx + cw - 104, ry + 13, 88, 26, if d.connected { "Disconnect" } else { "Connect" }, false, y0, y1, pal);
        }
    }

    // =========================================================================
    // 4. GENERAL + SUBPAGES
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_general_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        match self.subpage {
            SettingsSubpage::GeneralAbout => {
                Self::draw_card(fb, cx, cy, cw, 276, y0, y1, pal);
                let rows = [
                    ("Name", self.store.device_name.as_str()),
                    ("OS Build", "Ammqr OS 1.0.0"),
                    ("Kernel", "0-Unsafe Framekernel · Dual-Arch"),
                    ("Memory", "68 MiB Active / 16 GiB"),
                    ("Graphics", "Prism Compositor · Wayland"),
                    ("Storage", "256 GB AQFS v3 Encrypted"),
                ];
                for (i, (k, v)) in rows.iter().enumerate() {
                    let ry = cy + (i as i32) * 46;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                    }
                    text.draw(fb, FontKind::SansMedium, 13, cx + 16, ry + 15, k, pal.ink_primary, 252);
                    let vw = text.measure(FontKind::SansRegular, 12, v);
                    text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - vw, ry + 16, v, pal.ink_secondary, 238);
                }
            }
            SettingsSubpage::GeneralStorage => {
                Self::draw_card(fb, cx, cy, cw, 136, y0, y1, pal);
                let avail = self.store.storage_available_gb();
                text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, cy + 16, "Ammqr HD", pal.ink_primary, 255);
                let u_lbl = format!("{avail} GB available of {} GB", self.store.storage_total_gb);
                let uw = text.measure(FontKind::SansRegular, 12, &u_lbl);
                text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - uw, cy + 16, &u_lbl, pal.ink_secondary, 235);

                let bx = cx + 16;
                let by = cy + 48;
                let bw = cw - 32;
                let tot = self.store.storage_total_gb.max(1) as i32;
                fill_rounded_rect_y_clip(fb, bx, by, bw, 16, 6.0, pal.control_track, 255, y0, y1);
                let w_apps = ((self.store.storage_apps_gb as i32) * bw / tot).max(16);
                let w_docs = ((self.store.storage_docs_gb as i32) * bw / tot).max(16);
                let w_sys = ((self.store.storage_system_gb as i32) * bw / tot).max(12);
                fill_rounded_rect_y_clip(fb, bx, by, w_apps, 16, 6.0, pal.accent, 255, y0, y1);
                fill_rounded_rect_y_clip(fb, bx + w_apps + 2, by, w_docs, 16, 3.0, pal.status_green, 255, y0, y1);
                fill_rounded_rect_y_clip(fb, bx + w_apps + w_docs + 4, by, w_sys, 16, 3.0, pal.ink_secondary, 255, y0, y1);

                let legend = [
                    ("Apps", self.store.storage_apps_gb, pal.accent),
                    ("Docs", self.store.storage_docs_gb, pal.status_green),
                    ("System", self.store.storage_system_gb, pal.ink_secondary),
                    ("Free", avail, pal.ink_tertiary),
                ];
                for (i, (lbl, gb, col)) in legend.iter().enumerate() {
                    let lx = bx + (i as i32) * (bw / 4);
                    if by + 40 >= y0 + 6 && by + 40 <= y1 - 6 {
                        fill_aa_circle(fb, (lx + 5) as f32, (by + 40) as f32, 4.0, *col, 252);
                    }
                    let t = format!("{lbl} ({gb} GB)");
                    text.draw(fb, FontKind::SansRegular, 11, lx + 14, by + 33, &t, pal.ink_secondary, 238);
                }

                let y2 = cy + 152;
                Self::draw_card(fb, cx, y2, cw, 112, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y2, cw, 54, "Empty Trash Automatically", Some("Remove Trash items older than 30 days"), self.store.auto_empty_trash_30d, "storage_trash", y0, y1, pal);
                Self::draw_divider(fb, cx, y2 + 54, cw, y0, y1, pal);
                text.draw(fb, FontKind::SansMedium, 13, cx + 16, y2 + 64, "Optimize Storage", pal.ink_primary, 252);
                let opt_sub = format!("Deduplicated {} MB across snapshots", self.store.storage_dedupe_saved_mb);
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, y2 + 84, &opt_sub, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 134, y2 + 69, 118, 28, "Optimize Now", false, y0, y1, pal);
            }
            SettingsSubpage::GeneralLanguage => {
                Self::draw_card(fb, cx, cy, cw, 92, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, cy, cw, 46, "Preferred Language", None, Some(self.store.language_label()), "lang", y0, y1, pal);
                Self::draw_divider(fb, cx, cy + 46, cw, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, "Region", None, Some(self.store.region_label()), "region", y0, y1, pal);
            }
            SettingsSubpage::GeneralStartupItems => {
                Self::draw_card(fb, cx, cy, cw, (self.store.startup_items.len() as i32) * 46, y0, y1, pal);
                for (i, (name, on)) in self.store.startup_items.iter().enumerate() {
                    let ry = cy + (i as i32) * 46;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                    }
                    self.draw_toggle_row(fb, text, cx, ry, cw, 46, name, None, *on, "startup", y0, y1, pal);
                }
            }
            SettingsSubpage::GeneralDefaultApps => {
                Self::draw_card(fb, cx, cy, cw, 92, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, cy, cw, 46, "Default Web Browser", None, Some(&self.store.default_browser), "def_apps", y0, y1, pal);
                Self::draw_divider(fb, cx, cy + 46, cw, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, "Default Terminal", None, Some("ShellX (aqsh)"), "def_term", y0, y1, pal);
            }
            SettingsSubpage::GeneralRecovery => {
                Self::draw_card(fb, cx, cy, cw, 124, y0, y1, pal);
                text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 14, "System Blueprint", pal.ink_primary, 252);
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 34, "Restore verified built-in apps & config", pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 154, cy + 17, 138, 28, if self.blueprint_restored { "Restored OK" } else { "Restore Blueprint" }, false, y0, y1, pal);
                Self::draw_divider(fb, cx, cy + 62, cw, y0, y1, pal);
                text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 76, "AQFS v3 Snapshots", pal.ink_primary, 252);
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 96, "Verify atomic copy-on-write snapshot integrity", pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 154, cy + 79, 138, 28, "Verify Snapshot", true, y0, y1, pal);
            }
            _ => {
                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy, "System Overview", pal.ink_secondary, 235);
                let y1_card = cy + 20;
                Self::draw_card(fb, cx, y1_card, cw, 198, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, y1_card, cw, 52, "About This Device", Some("Ammqr OS 1.0.0 · 0-Unsafe Framekernel"), Some(&self.store.device_name), "about", y0, y1, pal);
                Self::draw_divider(fb, cx, y1_card + 52, cw, y0, y1, pal);
                // Storage mini bar row (`52..138`)
                text.draw(fb, FontKind::SansMedium, 13, cx + 16, y1_card + 62, "Storage", pal.ink_primary, 252);
                let free = self.store.storage_available_gb();
                let st_sub = format!("{free} GB free of {} GB", self.store.storage_total_gb);
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, y1_card + 81, &st_sub, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 138, y1_card + 66, 108, 26, "Optimize", false, y0, y1, pal);
                let bw = cw - 32;
                let tot = self.store.storage_total_gb.max(1) as i32;
                let used = (self.store.storage_apps_gb + self.store.storage_docs_gb + self.store.storage_system_gb) as i32;
                fill_rounded_rect_y_clip(fb, cx + 16, y1_card + 110, bw, 10, 5.0, pal.control_track, 255, y0, y1);
                fill_rounded_rect_y_clip(fb, cx + 16, y1_card + 110, (used * bw / tot).max(24), 10, 5.0, pal.accent, 255, y0, y1);
                Self::draw_divider(fb, cx, y1_card + 138, cw, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, y1_card + 138, cw, 60, "Snapshots & Recovery", Some("AQFS v3 CoW rollback & Blueprint"), None, "recovery", y0, y1, pal);

                let y2 = y1_card + 214;
                Self::draw_card(fb, cx, y2, cw, 184, y0, y1, pal);
                let enabled_cnt = format!("{} enabled", self.store.startup_items.iter().filter(|x| x.1).count());
                let rows: [(&str, &str, &str); 4] = [
                    ("Language & Region", self.store.language_label(), "lang"),
                    ("Startup Items", enabled_cnt.as_str(), "startup"),
                    ("Default Apps", self.store.default_browser.as_str(), "def_apps"),
                    ("Run Setup Studio", "Make It Yours", "setup_studio"),
                ];
                for (i, (title, val, id)) in rows.iter().enumerate() {
                    let ry = y2 + (i as i32) * 46;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                    }
                    self.draw_nav_row(fb, text, cx, ry, cw, 46, title, None, Some(val), id, y0, y1, pal);
                }
            }
        }
    }

    // =========================================================================
    // 5. DISPLAYS (+ LIVE BRIGHTNESS SLIDER + NIGHT WARMTH)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_displays_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
        design: &UiDesignConfig,
    ) {
        Self::draw_card(fb, cx, cy, cw, 150, y0, y1, pal);
        text.draw(fb, FontKind::SansSemiBold, 12, cx + 16, cy + 12, "Arrangement", pal.ink_primary, 252);
        text.draw(fb, FontKind::SansRegular, 11, cx + cw - 196, cy + 12, "Drag Display 2 to reposition", pal.ink_secondary, 225);

        let m1_x = cx + cw / 2 - 126;
        let m1_y = cy + 36;
        fill_rounded_rect_y_clip(fb, m1_x + 48, m1_y + 78, 28, 12, 3.0, pal.ink_tertiary, 210, y0, y1);
        fill_rounded_rect_y_clip(fb, m1_x + 36, m1_y + 88, 52, 6, 3.0, pal.ink_secondary, 225, y0, y1);
        fill_rounded_rect_y_clip(fb, m1_x, m1_y, 124, 80, 9.0, pal.accent, 235, y0, y1);
        fill_rounded_rect_y_clip(fb, m1_x + 3, m1_y + 3, 118, 74, 7.0, pal.accent_hi, 195, y0, y1);
        let n1w = text.measure(FontKind::SansSemiBold, 20, "1");
        text.draw(fb, FontKind::SansSemiBold, 20, m1_x + (124 - n1w) / 2, m1_y + 22, "1", pal.ink_on_accent, 255);
        let s1w = text.measure(FontKind::SansRegular, 10, "Built-in · 2560×1440");
        text.draw(fb, FontKind::SansRegular, 10, m1_x + (124 - s1w) / 2, m1_y + 52, "Built-in · 2560×1440", pal.ink_on_accent, 240);

        let m2_x = (m1_x + self.store.secondary_monitor_dx).clamp(cx + 24, cx + cw - 128);
        let m2_y = (m1_y + 12 + self.store.secondary_monitor_dy).clamp(cy + 34, cy + 78);
        fill_rounded_rect_y_clip(fb, m2_x, m2_y, 108, 66, 9.0, pal.card_elevated, 250, y0, y1);
        draw_rounded_border_y_clip(fb, m2_x, m2_y, 108, 66, 9.0, pal.accent, 195, y0, y1);
        let n2w = text.measure(FontKind::SansSemiBold, 18, "2");
        text.draw(fb, FontKind::SansSemiBold, 18, m2_x + (108 - n2w) / 2, m2_y + 14, "2", pal.ink_primary, 255);
        let s2w = text.measure(FontKind::SansRegular, 10, "Studio 4K");
        text.draw(fb, FontKind::SansRegular, 10, m2_x + (108 - s2w) / 2, m2_y + 40, "Studio 4K", pal.ink_secondary, 235);

        let y2 = cy + 164;
        Self::draw_card(fb, cx, y2, cw, 286, y0, y1, pal);
        self.draw_row_highlight(fb, "display_scale", cx, y2, cw, 122, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, y2 + 12, "Scaling", pal.ink_primary, 252);
        let scales = ["Larger Text", "Default", "More Space"];
        let sw = (cw - 32 - 24) / 3;
        for (i, lbl) in scales.iter().enumerate() {
            let sx = cx + 16 + (i as i32) * (sw + 12);
            let sy = y2 + 36;
            let sel = self.store.display_scale_idx == i;
            let mx = sx + (sw - 96) / 2;
            fill_rounded_rect_y_clip(fb, mx, sy, 96, 54, 8.0, if sel { pal.pill_active_bg } else { pal.input_bg }, 255, y0, y1);
            draw_rounded_border_y_clip(fb, mx, sy, 96, 54, 8.0, if sel { pal.accent } else { pal.card_border }, if sel { 245 } else { pal.card_border_alpha }, y0, y1);
            fill_rounded_rect_y_clip(fb, mx + 10, sy + 14, 52 - (i as i32) * 8, 5, 2.5, if sel { pal.accent } else { pal.ink_secondary }, 230, y0, y1);
            fill_rounded_rect_y_clip(fb, mx + 10, sy + 26, 68, 4, 2.0, pal.ink_tertiary, 180, y0, y1);
            fill_rounded_rect_y_clip(fb, mx + 10, sy + 36, 46, 4, 2.0, pal.ink_tertiary, 150, y0, y1);
            let lw = text.measure(FontKind::SansMedium, 11, lbl);
            text.draw(fb, if sel { FontKind::SansSemiBold } else { FontKind::SansRegular }, 11, sx + (sw - lw) / 2, sy + 60, lbl, if sel { pal.ink_primary } else { pal.ink_secondary }, 248);
        }

        // Refresh Rate (`122..172`)
        Self::draw_divider(fb, cx, y2 + 122, cw, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, y2 + 139, "Refresh Rate", pal.ink_primary, 252);
        let rate_sel = match self.store.refresh_rate_hz {
            60 => 0,
            120 => 1,
            _ => 2,
        };
        Self::draw_segmented(fb, text, cx + cw - 204, y2 + 132, 188, 30, &["60 Hz", "120 Hz", "144 Hz"], rate_sel, y0, y1, pal);

        // Live Display Brightness Slider (`172..234`)
        Self::draw_divider(fb, cx, y2 + 172, cw, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, y2 + 182, "Brightness", pal.ink_primary, 252);
        let br_lbl = format!("{}%", design.brightness_pct);
        let bw = text.measure(FontKind::SansMedium, 12, &br_lbl);
        text.draw(fb, FontKind::SansMedium, 12, cx + cw - 16 - bw, y2 + 182, &br_lbl, pal.accent, 245);
        let br_pct = (design.brightness_pct.saturating_sub(45) as f32) / 55.0;
        Self::draw_slider(fb, cx + 16, y2 + 206, cw - 32, br_pct, y0, y1, pal);

        // Night Warmth (`234..286`)
        Self::draw_divider(fb, cx, y2 + 234, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2 + 234, cw, 52, "Night Warmth", Some("Warmer amber display colors for evening comfort"), design.night_warmth, "night", y0, y1, pal);

        if self.store.revert_countdown_secs > 0 {
            let by = y2 + 298;
            fill_rounded_rect_y_clip(fb, cx, by, cw, 48, 10.0, pal.pill_active_bg, 252, y0, y1);
            draw_rounded_border_y_clip(fb, cx, by, cw, 48, 10.0, pal.accent, 200, y0, y1);
            let msg = format!("Keep this display scale? Reverting in {}s...", self.store.revert_countdown_secs);
            text.draw(fb, FontKind::SansMedium, 12, cx + 16, by + 16, &msg, pal.ink_primary, 252);
            Self::draw_pill_btn(fb, text, cx + cw - 178, by + 11, 72, 26, "Revert", false, y0, y1, pal);
            Self::draw_pill_btn(fb, text, cx + cw - 98, by + 11, 82, 26, "Keep", true, y0, y1, pal);
        }
    }

    // =========================================================================
    // 6. SOUND, KEYBOARD & POWER
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_sound_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        Self::draw_card(fb, cx, cy, cw, 224, y0, y1, pal);
        self.draw_row_highlight(fb, "sound", cx, cy, cw, 64, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 12, "Output Volume", pal.ink_primary, 252);
        let vl = format!("{}%", self.store.output_volume);
        let vw = text.measure(FontKind::SansMedium, 12, &vl);
        text.draw(fb, FontKind::SansMedium, 12, cx + cw - 16 - vw, cy + 12, &vl, pal.accent, 245);
        Self::draw_slider(fb, cx + 16, cy + 36, cw - 32, (self.store.output_volume as f32) / 100.0, y0, y1, pal);

        Self::draw_divider(fb, cx, cy + 64, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 64, cw, 46, "Output Device", None, Some(self.store.output_device_label()), "out_dev", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 110, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 110, cw, 46, "Input Device", None, Some(self.store.input_device_label()), "in_dev", y0, y1, pal);

        Self::draw_divider(fb, cx, cy + 156, cw, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 166, "Input Level", pal.ink_primary, 250);
        let segs = 16;
        let lit = ((self.store.mic_level_pct as usize) * segs) / 100;
        let mx = cx + cw - 16 - segs as i32 * 10;
        for i in 0..segs {
            let col = if i < lit { pal.accent } else { pal.control_track };
            fill_rounded_rect_y_clip(fb, mx + (i as i32) * 10, cy + 170, 6, 10, 2.0, col, 248, y0, y1);
        }
        text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 188, "Live microphone signal", pal.ink_secondary, 225);

        let y2 = cy + 238;
        Self::draw_card(fb, cx, y2, cw, 48, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2, cw, 48, "Play user interface sound effects", None, self.store.ui_sound_effects, "ui_sfx", y0, y1, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_keyboard_mouse_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        if self.subpage == SettingsSubpage::KeyboardShortcuts {
            let items = [
                ("Global Search (Pulse)", "Cmd + Space"),
                ("Connect to Server (Files)", "Cmd + K"),
                ("Split View Dual Pane (Files)", "Cmd + D"),
                ("New Tab (Files / Terminal)", "Cmd + T"),
                ("Quick Preview (Files)", "Space"),
                ("Save Active File (Code)", "Cmd + S"),
            ];
            Self::draw_card(fb, cx, cy, cw, (items.len() as i32) * 46, y0, y1, pal);
            for (i, (lbl, keys)) in items.iter().enumerate() {
                let ry = cy + (i as i32) * 46;
                if i > 0 {
                    Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                }
                text.draw(fb, FontKind::SansMedium, 13, cx + 16, ry + 15, lbl, pal.ink_primary, 250);
                let kw = text.measure(FontKind::MonoRegular, 11, keys) + 18;
                fill_rounded_rect_y_clip(fb, cx + cw - 16 - kw, ry + 11, kw, 24, 6.0, pal.pill_bg, 250, y0, y1);
                draw_rounded_border_y_clip(fb, cx + cw - 16 - kw, ry + 11, kw, 24, 6.0, pal.card_border, pal.card_border_alpha, y0, y1);
                text.draw(fb, FontKind::MonoRegular, 11, cx + cw - 16 - kw + 9, ry + 16, keys, pal.ink_primary, 242);
            }
            return;
        }

        Self::draw_card(fb, cx, cy, cw, 250, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 12, "Key Repeat Rate", pal.ink_primary, 252);
        Self::draw_slider(fb, cx + 16, cy + 36, cw - 32, (self.store.key_repeat_rate as f32) / 10.0, y0, y1, pal);

        Self::draw_divider(fb, cx, cy + 64, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 64, cw, 46, "Keyboard Layout", None, Some(self.store.keyboard_layout_label()), "kbd_layout", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 110, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, cy + 110, cw, 46, "Natural Scrolling", None, self.store.natural_scrolling, "nat_scroll", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 156, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, cy + 156, cw, 46, "Tap to Click", None, self.store.tap_to_click, "tap_click", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 202, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 202, cw, 48, "Keyboard Shortcuts", None, Some("6 shortcuts"), "shortcuts", y0, y1, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_power_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette) {
        Self::draw_card(fb, cx, cy, cw, 132, y0, y1, pal);
        self.draw_row_highlight(fb, "power", cx, cy, cw, 132, y0, y1, pal);
        let pct_txt = format!("{}%", self.store.battery_pct);
        text.draw(fb, FontKind::SansSemiBold, 22, cx + 16, cy + 14, &pct_txt, pal.ink_primary, 255);
        text.draw(fb, FontKind::SansRegular, 12, cx + 78, cy + 21, "Battery  ·  Estimated 9h 40m remaining", pal.ink_secondary, 232);

        let gx = cx + 16;
        let gy = cy + 56;
        let gw = cw - 32;
        let gh = 58;
        let col_w = gw / 12;
        for (i, &val) in self.store.battery_history.iter().enumerate() {
            let bh = ((val as i32) * (gh - 8) / 100).max(6);
            let bx = gx + (i as i32) * col_w + 4;
            let by = gy + gh - bh;
            fill_rounded_rect_y_clip(fb, bx, by, (col_w - 10).max(8), bh, 4.0, if i == 11 { pal.status_green } else { pal.control_track }, 240, y0, y1);
        }

        let y2 = cy + 148;
        Self::draw_card(fb, cx, y2, cw, 146, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2, cw, 48, "Low Power Mode", Some("Reduce energy usage to extend battery life"), self.store.low_power_mode, "low_pwr", y0, y1, pal);
        Self::draw_divider(fb, cx, y2 + 48, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, y2 + 48, cw, 48, "Turn display off after", None, Some(self.store.display_sleep_label()), "disp_sleep", y0, y1, pal);
        Self::draw_divider(fb, cx, y2 + 96, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2 + 96, cw, 50, "Limit Charge to 80%", Some("Preserve long-term battery health on desktop power"), self.store.limit_charge_80, "limit_80", y0, y1, pal);
    }

    // =========================================================================
    // 7. PRIVACY & SECURITY + SOFTWARE UPDATE
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_privacy_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
        ctx: &SettingsViewContext,
    ) {
        match self.subpage {
            SettingsSubpage::PrivacySshKeys => {
                Self::draw_card(fb, cx, cy, cw, 240, y0, y1, pal);
                self.draw_row_highlight(fb, "ssh_keys", cx, cy, cw, 62, y0, y1, pal);
                text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, cy + 14, "System Keychain SSH Keys", pal.ink_primary, 252);
                let sub = format!("{} Ed25519 key(s) loaded in ssh-agent", ctx.ssh_keys.len());
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 33, &sub, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 240, cy + 16, 108, 28, "Generate Key", true, y0, y1, pal);
                Self::draw_pill_btn(fb, text, cx + cw - 124, cy + 16, 108, 28, "Copy Public", false, y0, y1, pal);

                Self::draw_divider(fb, cx, cy + 62, cw, y0, y1, pal);
                for (i, (name, fp, _pub)) in ctx.ssh_keys.iter().take(3).enumerate() {
                    let ry = cy + 68 + (i as i32) * 54;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                    }
                    text.draw(fb, FontKind::SansMedium, 13, cx + 16, ry + 8, name, pal.ink_primary, 250);
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 16, ry + 28, cx + cw - 20, fp, pal.ink_secondary, 230);
                }
            }
            SettingsSubpage::PrivacyAppPermissions => {
                Self::draw_card(fb, cx, cy, cw, 232, y0, y1, pal);
                text.draw(fb, FontKind::SansMedium, 12, cx + 16, cy + 12, "Select Application", pal.ink_secondary, 230);
                for (i, app) in self.store.app_permissions.iter().enumerate() {
                    let bx = cx + 16 + (i as i32) * 94;
                    let sel = self.selected_perm_app == i;
                    fill_rounded_rect_y_clip(fb, bx, cy + 34, 86, 28, 7.0, if sel { pal.accent } else { pal.pill_bg }, 248, y0, y1);
                    let lw = text.measure(FontKind::SansMedium, 12, &app.app_name);
                    text.draw(fb, FontKind::SansMedium, 12, bx + (86 - lw) / 2, cy + 41, &app.app_name, if sel { pal.ink_on_accent } else { pal.ink_primary }, 252);
                }
                if let Some(app) = self.store.app_permissions.get(self.selected_perm_app) {
                    Self::draw_divider(fb, cx, cy + 74, cw, y0, y1, pal);
                    self.draw_toggle_row(fb, text, cx, cy + 74, cw, 52, "Network Access", Some("Allow outbound internet and local sockets"), app.network_access, "perm_net", y0, y1, pal);
                    Self::draw_divider(fb, cx, cy + 126, cw, y0, y1, pal);
                    self.draw_toggle_row(fb, text, cx, cy + 126, cw, 52, "Files & Folders", Some("Read and write documents in your home folder"), app.files_and_folders, "perm_files", y0, y1, pal);
                    Self::draw_divider(fb, cx, cy + 178, cw, y0, y1, pal);
                    self.draw_toggle_row(fb, text, cx, cy + 178, cw, 52, "Camera & Microphone", Some("Access capture hardware when app is active"), app.camera_and_mic, "perm_cam", y0, y1, pal);
                }
            }
            SettingsSubpage::PrivacyTelemetryPool => {
                Self::draw_card(fb, cx, cy, cw, 114, y0, y1, pal);
                self.draw_toggle_row(
                    fb,
                    text,
                    cx,
                    cy,
                    cw,
                    62,
                    "Contribute to Open Telemetry Pool",
                    Some(if self.telemetry.enabled {
                        "Active  ·  Anonymous blind token  ·  Published at ammqr.org/telemetry"
                    } else {
                        "Off by default. Zero bytes leave this device unless you opt in."
                    }),
                    self.telemetry.enabled,
                    "telemetry_pool",
                    y0,
                    y1,
                    pal,
                );
                Self::draw_divider(fb, cx, cy + 62, cw, y0, y1, pal);
                let token_line = format!("Blind Token: {}  ·  Unlinked from Ammqr Account", self.telemetry.blind_token);
                text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 16, cy + 80, cx + cw - 16, &token_line, pal.ink_secondary, 232);

                let y2 = cy + 130;
                Self::draw_card(fb, cx, y2, cw, 156, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y2, cw, 52, "Hardware Compatibility Profile", Some("CPU architecture, GPU PCI ID and refresh rate"), self.telemetry.enabled && self.telemetry.hw_profile, "tlm_hw", y0, y1, pal);
                Self::draw_divider(fb, cx, y2 + 52, cw, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y2 + 52, cw, 52, "Crash & Compatibility Reports", Some("Scrubbed error codes only — paths & IPs stripped"), self.telemetry.enabled && self.telemetry.crash_compat, "tlm_crash", y0, y1, pal);
                Self::draw_divider(fb, cx, y2 + 104, cw, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y2 + 104, cw, 52, "LeanCore Performance Metrics", Some("Boot time, idle RAM footprint and frame pacing"), self.telemetry.enabled && self.telemetry.leancore_metrics, "tlm_perf", y0, y1, pal);

                let y3 = y2 + 172;
                Self::draw_card(fb, cx, y3, cw, 64, y0, y1, pal);
                Self::draw_pill_btn(fb, text, cx + 16, y3 + 17, 210, 30, "Inspect Outgoing Payload...", true, y0, y1, pal);
                Self::draw_pill_btn(fb, text, cx + cw - 196, y3 + 17, 180, 30, "Delete Contributed Data", false, y0, y1, pal);
            }
            _ => {
                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy, "System Protection", pal.ink_secondary, 235);
                let y1_card = cy + 20;
                Self::draw_card(fb, cx, y1_card, cw, 162, y0, y1, pal);

                self.draw_toggle_row(fb, text, cx, y1_card, cw, 54, "Disk Encryption", Some("AQFS v3 volume is encrypted"), self.store.disk_encryption, "disk_enc", y0, y1, pal);
                Self::draw_divider(fb, cx, y1_card + 54, cw, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y1_card + 54, cw, 54, "Firewall", Some("Block unauthorized incoming connections"), self.store.firewall_enabled, "firewall", y0, y1, pal);
                Self::draw_divider(fb, cx, y1_card + 108, cw, y0, y1, pal);
                let key_cnt = if ctx.ssh_keys.len() == 1 { String::from("1 key") } else { format!("{} keys", ctx.ssh_keys.len()) };
                self.draw_nav_row(fb, text, cx, y1_card + 108, cw, 54, "SSH Keys", Some("Manage Ed25519 keys in Keychain"), Some(&key_cnt), "ssh_keys", y0, y1, pal);

                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy + 196, "App Permissions", pal.ink_secondary, 235);
                let y2 = cy + 216;
                Self::draw_card(fb, cx, y2, cw, 56, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, y2, cw, 56, "App Permissions", Some("Network Access · Files & Folders · Camera & Mic"), Some("4 apps"), "app_permissions", y0, y1, pal);

                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy + 286, "Telemetry Pool", pal.ink_secondary, 235);
                let y3 = cy + 306;
                Self::draw_card(fb, cx, y3, cw, 92, y0, y1, pal);
                self.draw_row_highlight(fb, "telemetry_pool", cx, y3, cw, 92, y0, y1, pal);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, cx + 16, y3 + 16, cx + cw - 72, "Analytics & Telemetry Pool", pal.ink_primary, 252);
                Self::draw_toggle(fb, cx + cw - 56, y3 + 15, self.telemetry.enabled, y0, y1, pal);
                let tlm_sub = if self.telemetry.enabled {
                    "Opted in · Anonymous blind token · Zero PII"
                } else {
                    "100% Opt-in · 0 Bytes sent by default"
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y3 + 58, cx + cw - 156, tlm_sub, pal.ink_secondary, 235);
                Self::draw_pill_btn(fb, text, cx + cw - 144, y3 + 52, 128, 26, "Inspect Payload...", false, y0, y1, pal);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_software_update_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        y0: i32,
        y1: i32,
        pal: &ThemePalette,
        ctx: &SettingsViewContext,
    ) {
        if cy + 44 >= y0 + 30 && cy + 44 <= y1 - 30 {
            draw_software_update_emblem(fb, (cx + cw / 2) as f32, (cy + 44) as f32, 32.0, ctx.tick_ms, ctx.ota_checking || ctx.ota_updating);
        }

        let y1_card = cy + 94;
        Self::draw_card(fb, cx, y1_card, cw, 84, y0, y1, pal);
        let (headline, sub) = if ctx.ota_updating {
            ("Installing Ammqr OS 1.1...", format!("Downloading & verifying... {}%", ctx.ota_progress.min(100)))
        } else if ctx.ota_checking {
            ("Checking for updates...", String::from("Contacting Ammqr Update Server"))
        } else if ctx.ota_available {
            ("Ammqr OS 1.1 is available", String::from("Stability improvements and security updates"))
        } else {
            ("Ammqr OS 1.0", format!("Up to date  ·  Last checked: {}", ctx.last_checked))
        };
        text.draw_clipped(fb, FontKind::SansSemiBold, 15, cx + 18, y1_card + 18, cx + cw - 156, headline, pal.ink_primary, 255);
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 18, y1_card + 44, cx + cw - 156, &sub, pal.ink_secondary, 235);

        let btn_lbl = if ctx.ota_updating {
            "Updating..."
        } else if ctx.ota_checking {
            "Checking..."
        } else if ctx.ota_available {
            "Update Now"
        } else {
            "Check Updates"
        };
        Self::draw_pill_btn(fb, text, cx + cw - 142, y1_card + 26, 126, 32, btn_lbl, ctx.ota_available && !ctx.ota_checking && !ctx.ota_updating, y0, y1, pal);

        let y2 = cy + 194;
        Self::draw_card(fb, cx, y2, cw, 112, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2, cw, 56, "Automatic Updates", Some("Download and install system updates automatically"), self.store.automatic_updates, "auto_upd", y0, y1, pal);
        Self::draw_divider(fb, cx, y2 + 56, cw, y0, y1, pal);
        self.draw_row_highlight(fb, "beta_updates", cx, y2 + 56, cw, 56, y0, y1, pal);
        text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, y2 + 65, cx + cw - 166, "Beta Updates", pal.ink_primary, 252);
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y2 + 84, cx + cw - 166, "Get early access to upcoming Ammqr OS features", pal.ink_secondary, 230);

        let dd_w = 136;
        let dd_x = cx + cw - dd_w - 16;
        let dd_y = y2 + 70;
        fill_rounded_rect_y_clip(fb, dd_x, dd_y, dd_w, 28, 7.0, pal.pill_bg, 250, y0, y1);
        draw_rounded_border_y_clip(fb, dd_x, dd_y, dd_w, 28, 7.0, pal.card_border, pal.card_border_alpha, y0, y1);
        text.draw_clipped(fb, FontKind::SansMedium, 12, dd_x + 12, dd_y + 7, dd_x + dd_w - 22, self.store.beta_channel.label(), pal.ink_primary, 252);
        if dd_y + 14 >= y0 + 6 && dd_y + 14 <= y1 - 6 {
            draw_sym_chevron_down(fb, (dd_x + dd_w - 14) as f32, (dd_y + 14) as f32, pal.ink_secondary, 230);
        }

        if self.beta_dropdown_open {
            let py = dd_y + 32;
            fill_rounded_rect_y_clip(fb, dd_x - 4, py, dd_w + 4, 92, 10.0, pal.card_bg, 255, y0, y1);
            draw_rounded_border_y_clip(fb, dd_x - 4, py, dd_w + 4, 92, 10.0, pal.accent, 140, y0, y1);
            for (i, ch) in [BetaChannel::Off, BetaChannel::PublicBeta, BetaChannel::DeveloperBeta].iter().enumerate() {
                let oy = py + 5 + (i as i32) * 28;
                let sel = self.store.beta_channel == *ch;
                if sel {
                    fill_rounded_rect_y_clip(fb, dd_x, oy, dd_w - 4, 24, 6.0, pal.accent, 240, y0, y1);
                }
                text.draw(fb, FontKind::SansMedium, 12, dd_x + 10, oy + 5, ch.label(), if sel { pal.ink_on_accent } else { pal.ink_primary }, 252);
            }
        }
    }

    // =========================================================================
    // FLOATING GLASS MODALS (`Sign In` & `Telemetry Payload Inspector`)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw_overlays(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        _acc: u32,
        pal: &ThemePalette,
    ) {
        let Some(ov) = &self.overlay else {
            return;
        };
        fill_rounded_rect(fb, wx, wy, ww, wh, pal.radius, if pal.is_light { 0x0F172A } else { 0x040508 }, 120);

        match ov {
            SettingsOverlay::SignIn {
                mode_direct,
                email_buf,
                pass_buf,
                active_field,
                create_account,
            } => {
                let mw = 400;
                let mh = 368;
                let mx = wx + (ww - mw) / 2;
                let my = wy + (wh - mh) / 2;
                draw_soft_shadow(fb, mx, my, mw, mh, 16.0);
                fill_vibrancy_glass(fb, blur, mx, my, mw, mh, 16.0, pal.window_bg, 248, pal.border, pal.border_alpha);

                let ttl = if *create_account { "Create Ammqr Account" } else { "Sign in to Ammqr" };
                let tw = text.measure(FontKind::SansSemiBold, 16, ttl);
                text.draw(fb, FontKind::SansSemiBold, 16, mx + (mw - tw) / 2, my + 22, ttl, pal.ink_primary, 255);

                Self::draw_segmented(fb, text, mx + 28, my + 54, mw - 56, 30, &["Pair with Code", "Email & Password"], usize::from(*mode_direct), 0, 720, pal);

                if !*mode_direct {
                    let (code, matrix) = match &self.account {
                        AccountSession::PairingPending(ch) => (ch.user_code.as_str(), &ch.qr_matrix),
                        _ => ("AQR-4209", &[0u8; 121]),
                    };
                    let qbox = 114;
                    let qx = mx + (mw - qbox) / 2;
                    let qy = my + 102;
                    fill_rounded_rect(fb, qx, qy, qbox, qbox, 10.0, 0xFFFFFF, 255);
                    let cell = 8;
                    let pad = (qbox - 11 * cell) / 2;
                    for gy in 0..11 {
                        for gx in 0..11 {
                            if matrix[gy * 11 + gx] == 1 {
                                fill_rect_alpha(fb, qx + pad + (gx as i32) * cell, qy + pad + (gy as i32) * cell, cell, cell, 0x0F172A, 255);
                            }
                        }
                    }
                    let cw_txt = text.measure(FontKind::MonoMedium, 20, code);
                    text.draw(fb, FontKind::MonoMedium, 20, mx + (mw - cw_txt) / 2, my + 228, code, pal.accent, 255);
                    let hint = "Enter this code at ammqr.org/activate";
                    let hw = text.measure(FontKind::SansRegular, 12, hint);
                    text.draw(fb, FontKind::SansRegular, 12, mx + (mw - hw) / 2, my + 260, hint, pal.ink_secondary, 235);

                    Self::draw_pill_btn(fb, text, mx + 28, my + mh - 52, 110, 32, "Cancel", false, 0, 720, pal);
                    Self::draw_pill_btn(fb, text, mx + mw - 188, my + mh - 52, 160, 32, "Complete Pairing", true, 0, 720, pal);
                } else {
                    text.draw(fb, FontKind::SansMedium, 12, mx + 28, my + 106, "Email or Username", pal.ink_secondary, 235);
                    fill_rounded_rect(fb, mx + 28, my + 126, mw - 56, 36, 8.0, pal.input_bg, 255);
                    draw_rounded_border(fb, mx + 28, my + 126, mw - 56, 36, 8.0, if *active_field == 0 { pal.accent } else { pal.card_border }, if *active_field == 0 { 220 } else { pal.card_border_alpha });
                    text.draw_clipped(fb, FontKind::SansRegular, 13, mx + 40, my + 137, mx + mw - 40, email_buf, pal.ink_primary, 252);

                    text.draw(fb, FontKind::SansMedium, 12, mx + 28, my + 176, "Password", pal.ink_secondary, 235);
                    fill_rounded_rect(fb, mx + 28, my + 196, mw - 56, 36, 8.0, pal.input_bg, 255);
                    draw_rounded_border(fb, mx + 28, my + 196, mw - 56, 36, 8.0, if *active_field == 1 { pal.accent } else { pal.card_border }, if *active_field == 1 { 220 } else { pal.card_border_alpha });
                    let masked: String = pass_buf.chars().map(|_| '*').collect();
                    text.draw_clipped(fb, FontKind::SansRegular, 13, mx + 40, my + 207, mx + mw - 40, &masked, pal.ink_primary, 252);

                    text.draw(fb, FontKind::SansRegular, 11, mx + 28, my + 248, "Stored securely inside your encrypted System Keychain.", pal.ink_tertiary, 225);
                    let toggle_lbl = if *create_account { "Already have an account? Sign In" } else { "New to Ammqr? Create Account" };
                    text.draw(fb, FontKind::SansMedium, 11, mx + 28, my + 276, toggle_lbl, pal.accent, 245);

                    Self::draw_pill_btn(fb, text, mx + 28, my + mh - 52, 110, 32, "Cancel", false, 0, 720, pal);
                    Self::draw_pill_btn(fb, text, mx + mw - 168, my + mh - 52, 140, 32, if *create_account { "Create Account" } else { "Sign In" }, true, 0, 720, pal);
                }
            }
            SettingsOverlay::TelemetryPayloadInspector => {
                let mw = 520;
                let mh = 412; // Matches hit-test height exactly!
                let mx = wx + (ww - mw) / 2;
                let my = wy + (wh - mh) / 2;
                draw_soft_shadow(fb, mx, my, mw, mh, 16.0);
                fill_vibrancy_glass(fb, blur, mx, my, mw, mh, 16.0, pal.window_bg, 252, pal.border, pal.border_alpha);

                text.draw(fb, FontKind::SansSemiBold, 15, mx + 22, my + 18, "Outgoing Telemetry Payload", pal.ink_primary, 255);
                text.draw(fb, FontKind::SansRegular, 11, mx + 22, my + 39, "Exact JSON payload · Zero PII · Unlinked from Ammqr ID", pal.ink_secondary, 232);

                fill_rounded_rect(fb, mx + 20, my + 62, mw - 40, mh - 124, 10.0, pal.input_bg, 255);
                draw_rounded_border(fb, mx + 20, my + 62, mw - 40, mh - 124, 10.0, pal.card_border, pal.card_border_alpha);

                let json = self.telemetry.build_inspect_json();
                for (i, line) in json.lines().take(18).enumerate() {
                    text.draw_clipped(
                        fb,
                        FontKind::MonoRegular,
                        11,
                        mx + 32,
                        my + 74 + (i as i32) * 15,
                        mx + mw - 32,
                        line,
                        if line.contains("blind_token") { pal.accent } else { pal.ink_primary },
                        245,
                    );
                }

                let byte_stat = if self.telemetry.enabled {
                    format!("Payload size: {} bytes  ·  Status: Opted In", json.len())
                } else {
                    String::from("Telemetry is OFF  ·  0 bytes sent")
                };
                text.draw(fb, FontKind::SansRegular, 11, mx + 22, my + mh - 42, &byte_stat, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, mx + mw - 102, my + mh - 50, 82, 30, "Done", true, 0, 720, pal);
            }
        }
    }

    /// Subtle 3-second top-right capsule toast (`◈ Seal Unlocked — <Name>`).
    pub fn draw_seal_toast(&self, fb: &mut [u8; FB_LEN], blur: &[u8; FB_LEN], text: &mut TextEngine, top_y: i32, pal: &ThemePalette) {
        let Some(toast) = &self.achievements.active_toast else {
            return;
        };
        let label = format!("Seal Unlocked — {}", toast.title);
        let tw = (text.measure(FontKind::SansMedium, 12, &label) + 46).clamp(220, 380);
        let tx = (crate::gfx::WIDTH as i32) - tw - 16;
        draw_soft_shadow(fb, tx, top_y, tw, 36, 18.0);
        fill_vibrancy_glass(fb, blur, tx, top_y, tw, 36, 18.0, pal.topbar_bg, 238, pal.accent, 145);
        draw_sym_diamond(fb, (tx + 18) as f32, (top_y + 18) as f32, 4.8, pal.accent, 255);
        text.draw_clipped(fb, FontKind::SansMedium, 12, tx + 32, top_y + 11, tx + tw - 14, &label, pal.ink_primary, 255);
    }

    // =========================================================================
    // INTERACTIVE MOUSE, DRAG & KEYBOARD HANDLING
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_down(
        &mut self,
        x: i32,
        y: i32,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        ctx: &SettingsViewContext,
    ) -> SettingsAction {
        let mut act = SettingsAction::default();
        let rx = x - wx;
        let ry = y - wy;
        self.drag_slider = DragSlider::None;

        // 1. Floating Overlay Modal clicks
        if let Some(ov) = self.overlay.clone() {
            match ov {
                SettingsOverlay::SignIn {
                    mode_direct,
                    email_buf,
                    pass_buf,
                    active_field,
                    create_account,
                } => {
                    let mw = 400;
                    let mh = 368;
                    let mx = (ww - mw) / 2;
                    let my = (wh - mh) / 2;
                    if (my + 54..=my + 84).contains(&ry) && (mx + 28..=mx + mw - 28).contains(&rx) {
                        self.overlay = Some(SettingsOverlay::SignIn {
                            mode_direct: rx >= mx + mw / 2,
                            email_buf,
                            pass_buf,
                            active_field,
                            create_account,
                        });
                        return act;
                    }
                    if (my + mh - 52..=my + mh - 20).contains(&ry) && (mx + 28..=mx + 138).contains(&rx) {
                        self.overlay = None;
                        if matches!(self.account, AccountSession::PairingPending(_)) {
                            self.account = AccountSession::SignedOut;
                        }
                        return act;
                    }
                    if (my + mh - 52..=my + mh - 20).contains(&ry) && (mx + mw - 188..=mx + mw - 28).contains(&rx) {
                        let uname = email_buf.split('@').next().unwrap_or("negm").trim();
                        let uname = if uname.is_empty() { "negm" } else { uname };
                        let disp = if uname.eq_ignore_ascii_case("negm") { "Mohamed Negm" } else { uname };
                        self.complete_demo_sign_in(disp, uname, &email_buf);
                        act.toast = Some(format!("Signed in as @{uname}"));
                        return act;
                    }
                    if mode_direct {
                        if (my + 126..=my + 162).contains(&ry) {
                            self.overlay = Some(SettingsOverlay::SignIn { mode_direct, email_buf, pass_buf, active_field: 0, create_account });
                        } else if (my + 196..=my + 232).contains(&ry) {
                            self.overlay = Some(SettingsOverlay::SignIn { mode_direct, email_buf, pass_buf, active_field: 1, create_account });
                        } else if (my + 270..=my + 296).contains(&ry) {
                            self.overlay = Some(SettingsOverlay::SignIn { mode_direct, email_buf, pass_buf, active_field, create_account: !create_account });
                        }
                    }
                    return act;
                }
                SettingsOverlay::TelemetryPayloadInspector => {
                    let mw = 520;
                    let mh = 412; // FIXED exact match with draw_overlays!
                    let mx = (ww - mw) / 2;
                    let my = (wh - mh) / 2;
                    if ((my + mh - 56..=my + mh - 14).contains(&ry) && (mx + mw - 110..=mx + mw - 14).contains(&rx))
                        || rx < mx
                        || rx > mx + mw
                        || ry < my
                        || ry > my + mh
                    {
                        self.overlay = None;
                    }
                    return act;
                }
            }
        }

        // 2. Left Sidebar (`rx < SB_W`)
        if rx < SB_W {
            self.beta_dropdown_open = false;
            if (42..=72).contains(&ry) && (14..=SB_W - 14).contains(&rx) {
                if !self.search_query.is_empty() && rx >= SB_W - 34 {
                    self.search_query.clear();
                    self.search_focused = false;
                } else {
                    self.search_focused = true;
                }
                return act;
            }
            self.search_focused = false;

            if !self.search_query.trim().is_empty() {
                let hits = search_settings(&self.search_query);
                let idx = ((ry - 104) / 50) as usize;
                if ry >= 104 && idx < hits.len().min(8) {
                    let h = &hits[idx];
                    self.jump_to_search_hit(h.row_id, h.category, h.subpage);
                    self.search_query.clear();
                }
                return act;
            }

            if (82..=136).contains(&ry) {
                self.navigate(SettingsCategory::Account, SettingsSubpage::Root);
                return act;
            }

            let mut cy_row = 148;
            for (gi, (_hdr, items)) in SIDEBAR_GROUPS.iter().enumerate() {
                if gi > 0 {
                    cy_row += 8;
                }
                cy_row += 18;
                for &cat in *items {
                    if (cy_row..cy_row + 28).contains(&ry) {
                        self.navigate(cat, SettingsSubpage::Root);
                        return act;
                    }
                    cy_row += 28;
                }
            }
            return act;
        }

        self.search_focused = false;

        // 3. Stage Header Back/Forward navigation
        let stage_x = SB_W + 1;
        let stage_w = ww - SB_W - 1;
        if (12..=44).contains(&ry) {
            if (stage_x + 20..=stage_x + 48).contains(&rx) {
                self.go_back();
                return act;
            }
            if (stage_x + 52..=stage_x + 80).contains(&rx) {
                self.go_forward();
                return act;
            }
        }

        // 4. Right Stage Scroll-Adjusted Hit-Testing
        if ry <= STAGE_HEADER_H {
            return act;
        }
        let cw = (stage_w - 48).min(600);
        let cx = stage_x + (stage_w - cw) / 2;
        let lx = rx - cx;
        let ly = (ry - STAGE_TOP_PAD) + self.stage_scroll_y;
        if lx < 0 || lx > cw || ly < -10 {
            self.beta_dropdown_open = false;
            return act;
        }

        match self.category {
            SettingsCategory::Appearance => {
                // Header `Randomize` button
                if (-6..=24).contains(&ly) && lx >= cw - 108 {
                    act.randomize_theme = true;
                    return act;
                }
                // Section 1: 2×6 Themes Grid (`grid_y = 28`, `row_stride = 88`)
                let grid_y = 28;
                let gap_x = 10;
                let cols = 6;
                let sw_w = (cw - gap_x * (cols - 1)) / cols;
                let row_stride = 88;
                if (grid_y..grid_y + 2 * row_stride).contains(&ly) {
                    let col = (lx / (sw_w + gap_x)).clamp(0, 5) as usize;
                    let row = ((ly - grid_y) / row_stride).clamp(0, 1) as usize;
                    let idx = row * 6 + col;
                    if idx < OS_THEMES.len() {
                        let preset = OS_THEMES[idx];
                        self.store.wallpaper_idx = preset.wallpaper_idx;
                        self.store.theme = match preset.mode {
                            ThemeMode::Day => AppearanceTheme::Light,
                            _ => AppearanceTheme::Dark,
                        };
                        act.apply_theme_preset = Some(idx);
                        act.toast = Some(format!("Theme -> {} ({})", preset.name, preset.mode.label()));
                        return act;
                    }
                }

                // Section 2: Customize 3-Column Bento (`card_y = 234..430`)
                let card_y = grid_y + 2 * row_stride + 30;
                let col1_x = 16;
                let col1_w = 104;
                let d1_x = col1_x + col1_w + 16;
                let col2_x = d1_x + 16;
                let col2_w = 248;
                let d2_x = col2_x + col2_w + 16;
                let col3_x = d2_x + 16;
                let col3_w = (cw - 16 - col3_x).max(120);

                if (card_y..=card_y + 196).contains(&ly) {
                    let cy_in = ly - card_y;
                    // Col 1: Mode (`Day` / `Night` / `Midnight`)
                    if (col1_x..=col1_x + col1_w).contains(&lx) && (30..=182).contains(&cy_in) {
                        let mi = ((cy_in - 32) / 50).clamp(0, 2);
                        let mode = ThemeMode::ALL[mi as usize];
                        self.store.theme = if mode == ThemeMode::Day { AppearanceTheme::Light } else { AppearanceTheme::Dark };
                        act.set_theme_mode = Some(mode);
                        act.toast = Some(format!("Mode -> {}", mode.label()));
                        return act;
                    }
                    // Col 2: Accent Orbs + Glass Opacity + Window Corners
                    if (col2_x..=col2_x + col2_w).contains(&lx) {
                        if (30..=62).contains(&cy_in) {
                            let ai = ((lx - col2_x) / 31).clamp(0, 7) as usize;
                            act.set_accent_idx = Some(ai);
                            act.toast = Some(format!("Accent -> {}", ACCENTS[ai].name));
                            return act;
                        }
                        if (82..=118).contains(&cy_in) {
                            let p = ((lx - col2_x).clamp(0, col2_w) as f32) / (col2_w.max(1) as f32);
                            let op = (170.0 + p * 82.0).round() as u8;
                            self.drag_slider = DragSlider::GlassOpacity;
                            act.set_glass_opacity = Some(op);
                            return act;
                        }
                        if (144..=182).contains(&cy_in) {
                            let seg = ((lx - col2_x) * 3 / col2_w.max(1)).clamp(0, 2);
                            let rad = [8.0f32, 16.0, 22.0][seg as usize];
                            act.set_corner_radius = Some(rad);
                            act.toast = Some(format!("Window Corners -> {}px", rad as i32));
                            return act;
                        }
                    }
                    // Col 3: Font Family + Text Size + Reset Default
                    if (col3_x..=col3_x + col3_w).contains(&lx) {
                        if (28..=66).contains(&cy_in) {
                            let fam = if lx < col3_x + col3_w / 2 { FontFamily::PlusJakartaSans } else { FontFamily::Inter };
                            act.set_font_family = Some(fam);
                            act.toast = Some(format!("Font -> {}", if fam == FontFamily::PlusJakartaSans { "Plus Jakarta Sans" } else { "Inter" }));
                            return act;
                        }
                        if (92..=130).contains(&cy_in) {
                            let sc = ((lx - col3_x) * 3 / col3_w.max(1)).clamp(0, 2) as u8;
                            act.set_font_scale = Some(sc);
                            act.toast = Some(format!("Text Size -> {}", ["Compact", "Balanced", "Large"][sc as usize]));
                            return act;
                        }
                        if (144..=182).contains(&cy_in) {
                            act.reset_theme = true;
                            act.toast = Some(String::from("Theme reset to default"));
                            return act;
                        }
                    }
                }

                // Section 3: Desktop, Dock & Top Bar (`dk_y = card_y + 196 + 44`)
                let dk_y = card_y + 196 + 44;
                if (dk_y..=dk_y + 286).contains(&ly) {
                    let dy_in = ly - dk_y;
                    if (8..=46).contains(&dy_in) && lx >= cw - 256 {
                        let seg = ((lx - (cw - 252)) * 3 / 236).clamp(0, 2) as usize;
                        let ds = DockStyle::ALL[seg];
                        act.set_dock_style = Some(ds);
                        act.toast = Some(format!("Dock Style -> {}", ds.label()));
                    } else if (72..=106).contains(&dy_in) {
                        let p = ((lx - 16).clamp(0, cw - 32) as f32) / ((cw - 32).max(1) as f32);
                        let sz = (36.0 + p * 20.0).round() as u16;
                        self.store.dock_icon_size = sz;
                        self.drag_slider = DragSlider::DockSize;
                        act.set_dock_size = Some(sz);
                    } else if (108..=152).contains(&dy_in) {
                        act.set_dock_magnify = Some(!ctx.design.dock_magnify);
                    } else if (152..=196).contains(&dy_in) {
                        self.store.dock_auto_hide = !ctx.design.dock_auto_hide;
                        act.set_dock_auto_hide = Some(self.store.dock_auto_hide);
                    } else if (196..=242).contains(&dy_in) && lx >= cw - 228 {
                        let seg = usize::from(lx >= cw - 120);
                        let ts = TopBarStyle::ALL[seg];
                        act.set_topbar_style = Some(ts);
                        act.toast = Some(format!("Top Bar -> {}", ts.label()));
                    } else if (242..=286).contains(&dy_in) {
                        act.set_desktop_widgets = Some(!ctx.design.desktop_widgets);
                    }
                }
            }
            SettingsCategory::Account => {
                if self.subpage == SettingsSubpage::AccountSeals {
                    if ly <= 48 {
                        self.achievements.notifications_enabled = !self.achievements.notifications_enabled;
                    } else if ly >= 60 {
                        let gap = 10;
                        let card_w = (cw - gap * 2) / 3;
                        let col = (lx / (card_w + gap)).clamp(0, 2) as usize;
                        let row = ((ly - 60) / 94).clamp(0, 3) as usize;
                        self.selected_seal_idx = (row * 3 + col).min(11);
                    }
                } else if self.account.is_signed_in() {
                    if (16..=54).contains(&ly) && lx >= cw - 102 {
                        self.account.sign_out();
                        act.toast = Some(String::from("Signed out of Ammqr ID"));
                    } else if (84..=132).contains(&ly) && lx >= cw - 102 {
                        let fps: Vec<String> = ctx.ssh_keys.iter().map(|k| k.1.clone()).collect();
                        self.run_e2ee_sync_now(&fps);
                        act.toast = Some(String::from("Encrypted sync bundle updated"));
                    } else if (132..=278).contains(&ly) {
                        let row = ((ly - 132) / 36).clamp(0, 3) as usize;
                        if row == 3 && (cw - 170..=cw - 64).contains(&lx) {
                            self.blueprint_restored = true;
                            act.toast = Some(String::from("System Blueprint restored (6 apps verified)"));
                        } else if let Some(u) = self.account.signed_in_mut() {
                            match row {
                                0 => u.sync_toggles.preferences_and_shortcuts = !u.sync_toggles.preferences_and_shortcuts,
                                1 => u.sync_toggles.keychain_and_ssh_keys = !u.sync_toggles.keychain_and_ssh_keys,
                                2 => u.sync_toggles.notes = !u.sync_toggles.notes,
                                _ => u.sync_toggles.system_blueprint = !u.sync_toggles.system_blueprint,
                            }
                        }
                    } else if (292..=422).contains(&ly) {
                        self.navigate(SettingsCategory::Account, SettingsSubpage::AccountSeals);
                    } else if ly >= 468 && lx >= cw - 72 {
                        let idx = ((ly - 468) / 24).clamp(0, 1) as usize;
                        let dev_id = self.account.signed_in().and_then(|u| u.devices.get(idx)).map(|d| d.id);
                        if let Some(id) = dev_id && self.account.remove_device(id) {
                            act.toast = Some(String::from("Device removed from account"));
                        }
                    }
                } else if (164..=204).contains(&ly) {
                    self.open_sign_in_sheet(lx >= cw / 2);
                } else if (240..=370).contains(&ly) {
                    self.navigate(SettingsCategory::Account, SettingsSubpage::AccountSeals);
                }
            }
            SettingsCategory::Wifi => {
                if self.subpage == SettingsSubpage::WifiDetails {
                    if (8..=40).contains(&ly) && lx >= cw - 172 {
                        self.store.ip_mode_dhcp = lx < cw - 92;
                    }
                } else if (20..=72).contains(&ly) {
                    self.store.wifi_enabled = !self.store.wifi_enabled;
                    act.set_wifi = Some(self.store.wifi_enabled);
                } else if self.store.wifi_enabled && (72..=128).contains(&ly) && lx >= cw - 98 {
                    self.navigate(SettingsCategory::Wifi, SettingsSubpage::WifiDetails);
                } else if self.store.wifi_enabled && ly >= 152 {
                    let row = ((ly - 152) / 46) as usize;
                    let other_idx = self.store.wifi_networks.iter().enumerate().filter(|(_, n)| !n.connected).nth(row).map(|(idx, _)| idx);
                    if let Some(target_idx) = other_idx {
                        for (i, n) in self.store.wifi_networks.iter_mut().enumerate() {
                            n.connected = i == target_idx;
                        }
                        act.toast = Some(format!("Connected to {}", self.store.wifi_networks[target_idx].ssid));
                    }
                }
            }
            SettingsCategory::Network => {
                match (ly / 46).clamp(0, 3) {
                    0 => self.navigate(SettingsCategory::Wifi, SettingsSubpage::WifiDetails),
                    2 => {
                        self.store.firewall_enabled = !self.store.firewall_enabled;
                        act.set_firewall = Some(self.store.firewall_enabled);
                    }
                    3 => {
                        self.store.vpn_connected = !self.store.vpn_connected;
                        act.toast = Some(if self.store.vpn_connected { "VPN Connected" } else { "VPN Disconnected" }.into());
                    }
                    _ => {}
                }
            }
            SettingsCategory::Bluetooth => {
                if ly <= 52 {
                    self.store.bluetooth_enabled = !self.store.bluetooth_enabled;
                    act.set_bluetooth = Some(self.store.bluetooth_enabled);
                } else if self.store.bluetooth_enabled && ly >= 78 {
                    let row = ((ly - 78) / 52) as usize;
                    let paired_idx = self.store.bt_devices.iter().enumerate().filter(|(_, d)| d.paired).nth(row).map(|(idx, _)| idx);
                    if let Some(idx) = paired_idx {
                        self.store.bt_devices[idx].connected = !self.store.bt_devices[idx].connected;
                    }
                }
            }
            SettingsCategory::General => match self.subpage {
                SettingsSubpage::Root => {
                    if (20..72).contains(&ly) {
                        self.navigate(SettingsCategory::General, SettingsSubpage::GeneralAbout);
                    } else if (72..158).contains(&ly) {
                        if (76..=114).contains(&ly) && lx >= cw - 144 {
                            let mb = self.store.run_optimize_storage();
                            act.toast = Some(format!("Storage optimized ({mb} MB deduplicated)"));
                        } else {
                            self.navigate(SettingsCategory::General, SettingsSubpage::GeneralStorage);
                        }
                    } else if (158..=218).contains(&ly) {
                        self.navigate(SettingsCategory::General, SettingsSubpage::GeneralRecovery);
                    } else if (234..=418).contains(&ly) {
                        let row = ((ly - 234) / 46) as usize;
                        if row == 3 {
                            act.open_setup_studio = true;
                            act.toast = Some(String::from("Setup Studio launched"));
                        } else if let Some(&sub) = [
                            SettingsSubpage::GeneralLanguage,
                            SettingsSubpage::GeneralStartupItems,
                            SettingsSubpage::GeneralDefaultApps,
                        ].get(row) {
                            self.navigate(SettingsCategory::General, sub);
                        }
                    }
                }
                SettingsSubpage::GeneralStorage => {
                    if (152..=206).contains(&ly) {
                        self.store.auto_empty_trash_30d = !self.store.auto_empty_trash_30d;
                    } else if (206..=264).contains(&ly) && lx >= cw - 140 {
                        let mb = self.store.run_optimize_storage();
                        act.toast = Some(format!("Storage optimized ({mb} MB deduplicated)"));
                    }
                }
                SettingsSubpage::GeneralLanguage => {
                    if ly < 46 {
                        self.store.language_idx = (self.store.language_idx + 1) % 3;
                    } else if ly < 92 {
                        self.store.region_idx = (self.store.region_idx + 1) % 3;
                    }
                }
                SettingsSubpage::GeneralStartupItems => {
                    if let Some(item) = self.store.startup_items.get_mut((ly / 46) as usize) {
                        item.1 = !item.1;
                    }
                }
                SettingsSubpage::GeneralDefaultApps => {
                    if ly < 46 {
                        self.store.default_browser = if self.store.default_browser == "Atlas" { String::from("Chrome") } else { String::from("Atlas") };
                    }
                }
                SettingsSubpage::GeneralRecovery => {
                    if ly < 62 && lx >= cw - 160 {
                        self.blueprint_restored = true;
                        act.toast = Some(String::from("System Blueprint restored (6 apps verified)"));
                    } else if (62..=124).contains(&ly) && lx >= cw - 160 {
                        self.achievements.record_event(SealId::Timekeeper, "2026-12-03");
                        act.toast = Some(String::from("System snapshot verified cleanly"));
                    }
                }
                _ => {}
            },
            SettingsCategory::Displays => {
                if (34..=148).contains(&ly) {
                    let m1_x = cw / 2 - 126;
                    let m2_x = (m1_x + self.store.secondary_monitor_dx).clamp(24, cw - 128);
                    let m2_y = (48 + self.store.secondary_monitor_dy).clamp(34, 78);
                    if (m2_x..=m2_x + 108).contains(&lx) && (m2_y..=m2_y + 66).contains(&ly) {
                        self.dragging_monitor = true;
                        self.drag_mon_ox = lx - m2_x;
                        self.drag_mon_oy = ly - m2_y;
                    }
                } else if (196..=284).contains(&ly) {
                    let sw = (cw - 32 - 24) / 3;
                    let si = ((lx - 16) / (sw + 12)).clamp(0, 2) as usize;
                    self.store.set_display_scale(si);
                } else if (292..=332).contains(&ly) && lx >= cw - 208 {
                    let ri = ((lx - (cw - 204)) * 3 / 188).clamp(0, 2);
                    self.store.refresh_rate_hz = [60, 120, 144][ri as usize];
                } else if (356..=396).contains(&ly) {
                    let p = ((lx - 16).clamp(0, cw - 32) as f32) / ((cw - 32).max(1) as f32);
                    let br = (45.0 + p * 55.0).round() as u8;
                    self.drag_slider = DragSlider::Brightness;
                    act.set_brightness = Some(br);
                } else if (398..=450).contains(&ly) {
                    self.store.night_warmth = !ctx.design.night_warmth;
                    act.set_night_shift = Some(self.store.night_warmth);
                } else if self.store.revert_countdown_secs > 0 && (460..=512).contains(&ly) {
                    if (cw - 178..=cw - 106).contains(&lx) {
                        self.store.revert_display_scale();
                    } else if lx >= cw - 100 {
                        self.store.keep_display_scale();
                    }
                }
            }
            SettingsCategory::Sound => {
                if (28..=62).contains(&ly) {
                    let p = ((lx - 16).clamp(0, cw - 32) * 100) / (cw - 32).max(1);
                    self.store.output_volume = p.clamp(0, 100) as u8;
                    self.drag_slider = DragSlider::Volume;
                    act.set_volume = Some(self.store.output_volume);
                } else if (64..=110).contains(&ly) {
                    self.store.output_device_idx = (self.store.output_device_idx + 1) % 3;
                } else if (110..=156).contains(&ly) {
                    self.store.input_device_idx = (self.store.input_device_idx + 1) % 2;
                } else if (238..=286).contains(&ly) {
                    self.store.ui_sound_effects = !self.store.ui_sound_effects;
                    act.set_alert_sounds = Some(self.store.ui_sound_effects);
                }
            }
            SettingsCategory::KeyboardMouse => {
                if self.subpage == SettingsSubpage::Root {
                    if (28..=62).contains(&ly) {
                        let r = (((lx - 16).clamp(0, cw - 32) * 9) / (cw - 32).max(1) + 1).clamp(1, 10) as u8;
                        self.store.key_repeat_rate = r;
                        self.drag_slider = DragSlider::KeyRepeat;
                    } else if (64..=110).contains(&ly) {
                        self.store.keyboard_layout_idx = (self.store.keyboard_layout_idx + 1) % 3;
                    } else if (110..=156).contains(&ly) {
                        self.store.natural_scrolling = !self.store.natural_scrolling;
                    } else if (156..=202).contains(&ly) {
                        self.store.tap_to_click = !self.store.tap_to_click;
                    } else if (202..=250).contains(&ly) {
                        self.navigate(SettingsCategory::KeyboardMouse, SettingsSubpage::KeyboardShortcuts);
                    }
                }
            }
            SettingsCategory::Power => {
                if (148..=196).contains(&ly) {
                    self.store.low_power_mode = !self.store.low_power_mode;
                } else if (196..=244).contains(&ly) {
                    self.store.display_sleep_idx = (self.store.display_sleep_idx + 1) % 3;
                } else if (244..=294).contains(&ly) {
                    self.store.limit_charge_80 = !self.store.limit_charge_80;
                }
            }
            SettingsCategory::PrivacySecurity => match self.subpage {
                SettingsSubpage::Root => {
                    if (20..74).contains(&ly) {
                        self.store.disk_encryption = !self.store.disk_encryption;
                    } else if (74..128).contains(&ly) {
                        self.store.firewall_enabled = !self.store.firewall_enabled;
                        act.set_firewall = Some(self.store.firewall_enabled);
                    } else if (128..=182).contains(&ly) {
                        self.navigate(SettingsCategory::PrivacySecurity, SettingsSubpage::PrivacySshKeys);
                    } else if (216..=272).contains(&ly) {
                        self.navigate(SettingsCategory::PrivacySecurity, SettingsSubpage::PrivacyAppPermissions);
                    } else if (306..=398).contains(&ly) {
                        if ly <= 352 && lx >= cw - 66 {
                            self.telemetry.enabled = !self.telemetry.enabled;
                            if self.telemetry.enabled {
                                let _ = self.telemetry.emit_payload();
                                if self.telemetry.blind_beacon_proof().is_some() {
                                    self.achievements.record_event(SealId::OpenBeacon, "2026-12-03");
                                }
                                act.toast = Some(String::from("Opted in to Open Telemetry Pool"));
                            } else {
                                act.toast = Some(String::from("Telemetry disabled (0 bytes sent)"));
                            }
                        } else if ly >= 352 && lx >= cw - 150 {
                            self.overlay = Some(SettingsOverlay::TelemetryPayloadInspector);
                        } else {
                            self.navigate(SettingsCategory::PrivacySecurity, SettingsSubpage::PrivacyTelemetryPool);
                        }
                    }
                }
                SettingsSubpage::PrivacySshKeys => {
                    if (12..=48).contains(&ly) {
                        if (cw - 244..=cw - 130).contains(&lx) {
                            act.generate_ssh_key = true;
                        } else if lx >= cw - 126 {
                            act.copy_ssh_pubkey = true;
                        }
                    }
                }
                SettingsSubpage::PrivacyAppPermissions => {
                    if (30..=64).contains(&ly) {
                        self.selected_perm_app = ((lx - 16) / 94).clamp(0, 3) as usize;
                    } else if let Some(app) = self.store.app_permissions.get_mut(self.selected_perm_app) {
                        if (74..=126).contains(&ly) {
                            app.network_access = !app.network_access;
                        } else if (126..=178).contains(&ly) {
                            app.files_and_folders = !app.files_and_folders;
                        } else if (178..=230).contains(&ly) {
                            app.camera_and_mic = !app.camera_and_mic;
                        }
                    }
                }
                SettingsSubpage::PrivacyTelemetryPool => {
                    if ly <= 62 {
                        self.telemetry.enabled = !self.telemetry.enabled;
                        if self.telemetry.enabled {
                            let _ = self.telemetry.emit_payload();
                            if self.telemetry.blind_beacon_proof().is_some() {
                                self.achievements.record_event(SealId::OpenBeacon, "2026-11-30");
                            }
                            act.toast = Some(String::from("Opted in to Open Telemetry Pool"));
                        } else {
                            act.toast = Some(String::from("Telemetry disabled (0 bytes sent)"));
                        }
                    } else if (130..=182).contains(&ly) && self.telemetry.enabled {
                        self.telemetry.hw_profile = !self.telemetry.hw_profile;
                    } else if (182..=234).contains(&ly) && self.telemetry.enabled {
                        self.telemetry.crash_compat = !self.telemetry.crash_compat;
                    } else if (234..=286).contains(&ly) && self.telemetry.enabled {
                        self.telemetry.leancore_metrics = !self.telemetry.leancore_metrics;
                    } else if (302..=366).contains(&ly) {
                        if lx < cw / 2 {
                            self.overlay = Some(SettingsOverlay::TelemetryPayloadInspector);
                        } else {
                            let _old = self.telemetry.delete_contributed_data();
                            act.toast = Some(String::from("Contributed telemetry deleted & blind token rotated"));
                        }
                    }
                }
                _ => {}
            },
            SettingsCategory::SoftwareUpdate => {
                if self.beta_dropdown_open {
                    let dd_w = 136;
                    let dd_x = cw - dd_w - 16;
                    let py = 194 + 70 + 32;
                    if (dd_x - 4..=dd_x + dd_w).contains(&lx) && (py..=py + 92).contains(&ly) {
                        let opt = ((ly - (py + 5)) / 28).clamp(0, 2);
                        self.store.beta_channel = match opt {
                            0 => BetaChannel::Off,
                            1 => BetaChannel::PublicBeta,
                            _ => BetaChannel::DeveloperBeta,
                        };
                        self.beta_dropdown_open = false;
                        act.set_beta_channel = Some(opt as u8);
                        if opt > 0 {
                            self.achievements.record_event(SealId::Vanguard, "2026-12-03");
                        }
                        act.toast = Some(format!("Beta Updates: {}", self.store.beta_channel.label()));
                        return act;
                    }
                    self.beta_dropdown_open = false;
                    return act;
                }
                if (114..=160).contains(&ly) && lx >= cw - 152 {
                    if ctx.ota_available {
                        act.start_update = true;
                    } else {
                        act.check_updates = true;
                    }
                } else if (194..250).contains(&ly) {
                    self.store.automatic_updates = !self.store.automatic_updates;
                } else if (250..=306).contains(&ly) && lx >= cw - 160 {
                    self.beta_dropdown_open = !self.beta_dropdown_open;
                }
            }
        }
        act
    }

    /// Real-time 60 FPS mouse drag handler for Dual-Monitor arrangement AND all live Settings sliders!
    pub fn on_mouse_move(&mut self, x: i32, y: i32, wx: i32, wy: i32, ww: i32) -> SettingsAction {
        let mut act = SettingsAction::default();
        let stage_x = SB_W + 1;
        let stage_w = ww - SB_W - 1;
        let cw = (stage_w - 48).min(600);
        let cx = stage_x + (stage_w - cw) / 2;
        let lx = (x - wx) - cx;

        if self.dragging_monitor {
            let ly = (y - wy - STAGE_TOP_PAD) + self.stage_scroll_y;
            let m1_x = cw / 2 - 126;
            self.store.secondary_monitor_dx = (lx - self.drag_mon_ox - m1_x).clamp(-124, 150);
            self.store.secondary_monitor_dy = (ly - self.drag_mon_oy - 48).clamp(-16, 36);
            return act;
        }

        match self.drag_slider {
            DragSlider::None => {}
            DragSlider::GlassOpacity => {
                let col2_x = 16 + 104 + 16 + 16;
                let col2_w = 248;
                let p = ((lx - col2_x).clamp(0, col2_w) as f32) / (col2_w as f32);
                act.set_glass_opacity = Some((170.0 + p * 82.0).round() as u8);
            }
            DragSlider::DockSize => {
                let p = ((lx - 16).clamp(0, cw - 32) as f32) / ((cw - 32).max(1) as f32);
                let sz = (36.0 + p * 20.0).round() as u16;
                self.store.dock_icon_size = sz;
                act.set_dock_size = Some(sz);
            }
            DragSlider::Brightness => {
                let p = ((lx - 16).clamp(0, cw - 32) as f32) / ((cw - 32).max(1) as f32);
                act.set_brightness = Some((45.0 + p * 55.0).round() as u8);
            }
            DragSlider::Volume => {
                let p = ((lx - 16).clamp(0, cw - 32) * 100) / (cw - 32).max(1);
                self.store.output_volume = p.clamp(0, 100) as u8;
                act.set_volume = Some(self.store.output_volume);
            }
            DragSlider::KeyRepeat => {
                let r = (((lx - 16).clamp(0, cw - 32) * 9) / (cw - 32).max(1) + 1).clamp(1, 10) as u8;
                self.store.key_repeat_rate = r;
            }
        }
        act
    }

    pub fn on_mouse_up(&mut self) {
        self.dragging_monitor = false;
        self.drag_slider = DragSlider::None;
    }

    pub fn on_key_char(&mut self, ch: u32) -> SettingsAction {
        let mut act = SettingsAction::default();
        if let Some(ov) = &mut self.overlay {
            if ch == 27 {
                self.overlay = None;
                return act;
            }
            if let SettingsOverlay::SignIn {
                mode_direct: true,
                email_buf,
                pass_buf,
                active_field,
                ..
            } = ov
            {
                if ch == 9 {
                    *active_field = (*active_field + 1) % 2;
                } else if ch == 13 {
                    let email = email_buf.clone();
                    let uname = email.split('@').next().unwrap_or("negm").to_string();
                    self.complete_demo_sign_in(&uname, &uname, &email);
                    act.toast = Some(format!("Signed in as @{uname}"));
                } else if ch == 8 {
                    if *active_field == 0 {
                        email_buf.pop();
                    } else {
                        pass_buf.pop();
                    }
                } else if (0x20..=0x7E).contains(&ch)
                    && let Some(c) = char::from_u32(ch)
                {
                    if *active_field == 0 && email_buf.len() < 34 {
                        email_buf.push(c);
                    } else if *active_field == 1 && pass_buf.len() < 28 {
                        pass_buf.push(c);
                    }
                }
            }
            return act;
        }

        if self.search_focused {
            if ch == 27 {
                self.search_query.clear();
                self.search_focused = false;
            } else if ch == 13 {
                let hits = search_settings(&self.search_query);
                if let Some(first) = hits.first() {
                    self.jump_to_search_hit(first.row_id, first.category, first.subpage);
                    self.search_query.clear();
                }
            } else if ch == 8 {
                self.search_query.pop();
            } else if (0x20..=0x7E).contains(&ch)
                && self.search_query.len() < 24
                && let Some(c) = char::from_u32(ch)
            {
                self.search_query.push(c);
            }
        }
        act
    }
}
