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
    draw_soft_shadow, draw_software_update_emblem_themed, draw_sym_bluetooth, draw_sym_bolt,
    draw_sym_chevron_down, draw_sym_chevron_left, draw_sym_chevron_right, draw_sym_diamond,
    draw_sym_display, draw_sym_general, draw_sym_keyboard, draw_sym_palette, draw_sym_refresh,
    draw_sym_search_sm, draw_sym_server, draw_sym_shield, draw_sym_signet_seal_themed,
    draw_sym_sound, draw_sym_user, draw_sym_wifi, draw_theme_swatch_gradient, fill_aa_circle_y_clip,
    fill_rect_alpha, fill_rounded_rect, fill_rounded_rect_y_clip, fill_vibrancy_glass,
    fill_vibrancy_glass_left_rounded,
};
use crate::text::{FontFamily, FontKind, TextEngine};
use crate::theme::{
    ACCENTS, DockStyle, OS_THEMES, ThemeMode, ThemePalette, TopBarStyle, UiDesignConfig,
};

const SB_W: i32 = 228;
const STAGE_HEADER_H: i32 = 48;
const STAGE_TOP_PAD: i32 = 60;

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
    pub locale: usize,
}

#[derive(Clone, Copy, Debug)]
struct CustomizeLayout {
    stacked: bool,
    card_h: i32,
    col1_x: i32,
    col1_w: i32,
    d1_x: i32,
    col2_x: i32,
    col2_w: i32,
    d2_x: i32,
    font_rect: (i32, i32, i32, i32),
    size_rect: (i32, i32, i32, i32),
    reset_rect: (i32, i32, i32, i32),
    font_lbl_pos: (i32, i32),
    size_lbl_pos: (i32, i32),
}

impl CustomizeLayout {
    fn compute(cw: i32) -> Self {
        if cw < 500 {
            let col1_x = 14;
            let col1_w = 96;
            let d1_x = col1_x + col1_w + 10;
            let col2_x = d1_x + 11;
            let col2_w = (cw - 14 - col2_x).max(160);
            let avail_row2 = (cw - 28).max(240);
            let f_w = ((avail_row2 - 20) * 38 / 100).clamp(96, 140);
            let s_w = ((avail_row2 - 20) * 34 / 100).clamp(86, 126);
            let r_x = 14 + f_w + 10 + s_w + 10;
            let r_w = (cw - 14 - r_x).max(66);
            Self {
                stacked: true,
                card_h: 268,
                col1_x,
                col1_w,
                d1_x,
                col2_x,
                col2_w,
                d2_x: 0,
                font_rect: (14, 224, f_w, 30),
                size_rect: (14 + f_w + 10, 224, s_w, 30),
                reset_rect: (r_x, 224, r_w, 30),
                font_lbl_pos: (14, 204),
                size_lbl_pos: (14 + f_w + 10, 204),
            }
        } else {
            let col1_x = 16;
            let col1_w = 104;
            let d1_x = col1_x + col1_w + 14;
            let col2_x = d1_x + 15;
            let avail = (cw - 32 - col1_w - 58).max(300);
            let col2_w = (avail * 60 / 100).clamp(204, 256);
            let d2_x = col2_x + col2_w + 14;
            let col3_x = d2_x + 15;
            let col3_w = (cw - 16 - col3_x).max(112);
            Self {
                stacked: false,
                card_h: 196,
                col1_x,
                col1_w,
                d1_x,
                col2_x,
                col2_w,
                d2_x,
                font_rect: (col3_x, 32, col3_w, 30),
                size_rect: (col3_x, 96, col3_w, 30),
                reset_rect: (col3_x, 148, col3_w, 30),
                font_lbl_pos: (col3_x, 12),
                size_lbl_pos: (col3_x, 76),
            }
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DockSectionLayout {
    stacked: bool,
    dk_h: i32,
    r2_y: i32,
    r3_y: i32,
    r4_y: i32,
    r5_y: i32,
    r6_y: i32,
    r7_y: i32,
    dock_seg: (i32, i32, i32, i32),
    topbar_seg: (i32, i32, i32, i32),
}

impl DockSectionLayout {
    fn compute(cw: i32) -> Self {
        let stacked = cw < 420;
        let r1_h = if stacked { 74 } else { 50 };
        let r2_y = r1_h;
        let r3_y = r2_y + 58;
        let r4_y = r3_y + 44;
        let r5_y = r4_y + 44;
        let r5_h = if stacked { 74 } else { 46 };
        let r6_y = r5_y + r5_h;
        let r7_y = r6_y + 44;
        let dk_h = r7_y + 44;
        let dock_seg = if stacked {
            (16, 36, cw - 32, 28)
        } else {
            let w = (cw - 140).clamp(200, 236);
            (cw - 16 - w, 10, w, 30)
        };
        let topbar_seg = if stacked {
            (16, r5_y + 36, cw - 32, 28)
        } else {
            let w = (cw - 150).clamp(184, 208);
            (cw - 16 - w, r5_y + 8, w, 30)
        };
        Self { stacked, dk_h, r2_y, r3_y, r4_y, r5_y, r6_y, r7_y, dock_seg, topbar_seg }
    }
}

fn group_title_i18n(idx: usize, tr: bool) -> &'static str {
    if !tr {
        return SIDEBAR_GROUPS[idx].0;
    }
    match idx {
        0 => "ÖZELLEŞTİRME",
        1 => "SİSTEM",
        2 => "BAĞLANTILAR",
        _ => "GİZLİLİK & GÜNCELLEME",
    }
}

fn cat_title_i18n(cat: SettingsCategory, tr: bool) -> &'static str {
    if !tr {
        return cat.title();
    }
    match cat {
        SettingsCategory::Account => "Hesap",
        SettingsCategory::Wifi => "Wi-Fi",
        SettingsCategory::Network => "Ağ",
        SettingsCategory::Bluetooth => "Bluetooth",
        SettingsCategory::General => "Genel",
        SettingsCategory::Appearance => "Görünüm",
        SettingsCategory::Displays => "Ekranlar",
        SettingsCategory::Sound => "Ses",
        SettingsCategory::KeyboardMouse => "Klavye",
        SettingsCategory::Power => "Güç",
        SettingsCategory::PrivacySecurity => "Gizlilik & Güvenlik",
        SettingsCategory::SoftwareUpdate => "Yazılım Güncelleme",
    }
}

fn subpage_title_i18n(sub: SettingsSubpage, tr: bool) -> &'static str {
    if !tr {
        return sub.title();
    }
    match sub {
        SettingsSubpage::Root => "",
        SettingsSubpage::AccountSeals => "Başarımlar & Mühürler",
        SettingsSubpage::WifiDetails => "Wi-Fi Ayrıntıları",
        SettingsSubpage::GeneralAbout => "Bu Aygıt Hakkında",
        SettingsSubpage::GeneralStorage => "Depolama",
        SettingsSubpage::GeneralLanguage => "Dil & Bölge",
        SettingsSubpage::GeneralStartupItems => "Başlangıç Öğeleri",
        SettingsSubpage::GeneralDefaultApps => "Varsayılan Uygulamalar",
        SettingsSubpage::GeneralRecovery => "Anlık Görüntüler & Kurtarma",
        SettingsSubpage::KeyboardShortcuts => "Klavye Kısayolları",
        SettingsSubpage::PrivacySshKeys => "SSH Anahtarları",
        SettingsSubpage::PrivacyAppPermissions => "Uygulama İzinleri",
        SettingsSubpage::PrivacyTelemetryPool => "Açık Telemetri Havuzu",
    }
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
    pub set_reduced_motion: Option<bool>,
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
    pub set_locale: Option<usize>,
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
    hover_rx: i32,
    hover_ry: i32,
    last_wx: std::cell::Cell<i32>,
    last_wy: std::cell::Cell<i32>,
    last_locale: std::cell::Cell<usize>,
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
            hover_rx: -1,
            hover_ry: -1,
            last_wx: std::cell::Cell::new(0),
            last_wy: std::cell::Cell::new(0),
            last_locale: std::cell::Cell::new(0),
        }
    }

    #[inline]
    fn hover_screen(&self) -> (i32, i32) {
        if self.hover_rx < 0 || self.hover_ry < 0 {
            (-9999, -9999)
        } else {
            (self.last_wx.get() + self.hover_rx, self.last_wy.get() + self.hover_ry)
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
            pass_buf: String::from("demo-pass-123"),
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
        self.achievements.tick_toasts_ms(dt_ms);
    }

    pub fn is_toolbar_draggable_area(&self, rx: i32, ry: i32) -> bool {
        if self.overlay.is_some() {
            return false;
        }
        if ry <= 44 && rx > 80 && rx < SB_W {
            return true;
        }
        let header_drag_x = if self.subpage != SettingsSubpage::Root {
            SB_W + 210
        } else {
            SB_W + 90
        };
        ry <= STAGE_HEADER_H && rx > header_drag_x
    }

    #[inline]
    fn stage_content_width(ww: i32) -> i32 {
        let stage_w = ww - SB_W - 1;
        let side_pad = if stage_w < 460 { 24 } else { 48 };
        (stage_w - side_pad).min(600)
    }

    #[inline]
    fn sidebar_metrics(wh: i32) -> (i32, i32, i32, i32) {
        if wh < 550 {
            (4, 14, 22, 23)
        } else {
            (7, 17, 26, 27)
        }
    }

    #[inline]
    fn themes_grid_metrics(cw: i32) -> (i32, i32, i32, i32, i32) {
        let gap_x = 10;
        let cols = if cw < 410 { 4 } else { 6 };
        let rows = if cols == 4 { 3 } else { 2 };
        let sw_w = (cw - gap_x * (cols - 1)) / cols;
        let row_stride = 88;
        (cols, rows, sw_w, row_stride, rows * row_stride)
    }

    fn stage_content_height(&self, cw: i32) -> i32 {
        match (self.category, self.subpage) {
            (SettingsCategory::Appearance, _) => {
                let (_, _, _, _, grid_h) = Self::themes_grid_metrics(cw);
                let cust = CustomizeLayout::compute(cw);
                let dock = DockSectionLayout::compute(cw);
                28 + grid_h + 30 + cust.card_h + 44 + dock.dk_h + 24
            }
            (SettingsCategory::Account, SettingsSubpage::AccountSeals) => {
                let rows = if cw < 430 { 6 } else { 4 };
                60 + rows * 94 + 54
            }
            (SettingsCategory::Account, _) => {
                if let Some(u) = self.account.signed_in() {
                    448 + 44 + (u.devices.len().max(1) as i32) * 26 + 24
                } else {
                    404
                }
            }
            (SettingsCategory::Displays, _) => {
                if self.store.revert_countdown_secs > 0 {
                    548
                } else {
                    484
                }
            }
            (SettingsCategory::General, SettingsSubpage::GeneralStorage) => {
                if cw < 460 { 300 } else { 280 }
            }
            (SettingsCategory::General, SettingsSubpage::Root) => 456,
            (SettingsCategory::KeyboardMouse, SettingsSubpage::KeyboardShortcuts) => 580,
            (SettingsCategory::KeyboardMouse, _) => 430,
            (SettingsCategory::PrivacySecurity, SettingsSubpage::PrivacyTelemetryPool) => 404,
            (SettingsCategory::PrivacySecurity, _) => 436,
            (SettingsCategory::SoftwareUpdate, _) => 436,
            _ => 380,
        }
    }

    #[inline]
    fn stage_max_scroll(&self, ww: i32, wh: i32) -> i32 {
        let cw = Self::stage_content_width(ww);
        let view_h = (wh - STAGE_TOP_PAD - 10).max(140);
        (self.stage_content_height(cw) - view_h).max(0)
    }

    #[inline]
    fn slider_pct(lx: i32, track_x: i32, track_w: i32) -> f32 {
        let eff_w = (track_w - 18).max(1) as f32;
        (((lx - (track_x + 9)) as f32) / eff_w).clamp(0.0, 1.0)
    }

    pub fn on_mouse_wheel(&mut self, delta_y: i32, ww: i32, wh: i32) {
        if self.overlay.is_some() {
            return;
        }
        self.beta_dropdown_open = false;
        let max_scroll = self.stage_max_scroll(ww, wh);
        let step = if delta_y > 0 { 56 } else { -56 };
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

        // 1. Single-Pass Left Vibrancy Sidebar Rail (`[r, 0, 0, r]` — ZERO double-alpha seam & ZERO Fluid notch!)
        // Main right-stage frosted glass backdrop + soft drop shadow are composited once by `Desktop::draw_window`.
        fill_vibrancy_glass_left_rounded(
            fb,
            blur,
            wx,
            wy,
            SB_W,
            wh,
            rad,
            pal.sidebar_bg,
            pal.sidebar_alpha,
        );
        fill_rect_alpha(fb, wx + SB_W, wy + 1, 1, wh - 2, pal.divider, pal.divider_alpha);

        // 2. Left Sidebar (clipped safely to window height so small resizes never overflow)
        let tr = ctx.locale == 1;
        self.last_wx.set(wx);
        self.last_wy.set(wy);
        self.last_locale.set(ctx.locale);
        self.draw_sidebar(fb, text, wx, wy, SB_W, wh, &pal, tr);

        // 3. Right Stage Clipped Scrollable Content Area (drawn BEFORE sticky header so content can NEVER bleed over header!)
        let stage_x = wx + SB_W + 1;
        let stage_w = ww - SB_W - 1;
        let clip_top = wy + STAGE_HEADER_H + 1;
        let clip_bot = wy + wh - 10;
        let cw = Self::stage_content_width(ww);
        let cx = stage_x + (stage_w - cw) / 2;
        let scroll_y = self.stage_scroll_y.clamp(0, self.stage_max_scroll(ww, wh));
        let cy = wy + STAGE_TOP_PAD - scroll_y;

        text.set_clip_y(clip_top, clip_bot);
        match self.category {
            SettingsCategory::Account => self.draw_account_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, tr),
            SettingsCategory::Wifi => self.draw_wifi_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, tr),
            SettingsCategory::Network => self.draw_network_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, tr),
            SettingsCategory::Bluetooth => self.draw_bluetooth_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, tr),
            SettingsCategory::General => self.draw_general_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, tr),
            SettingsCategory::Appearance => self.draw_appearance_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, &ctx.design, tr),
            SettingsCategory::Displays => self.draw_displays_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, &ctx.design, tr),
            SettingsCategory::Sound => self.draw_sound_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, tr),
            SettingsCategory::KeyboardMouse => self.draw_keyboard_mouse_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, &ctx.design, tr),
            SettingsCategory::Power => self.draw_power_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, tr),
            SettingsCategory::PrivacySecurity => self.draw_privacy_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, ctx),
            SettingsCategory::SoftwareUpdate => self.draw_software_update_stage(fb, text, cx, cy, cw, clip_top, clip_bot, &pal, ctx),
        }
        text.clear_clip_y();

        // 4. Unified `48px` Sticky Stage Header (drawn AFTER stage content, optically level with traffic lights!)
        self.draw_stage_header(fb, text, stage_x, wy, stage_w, &pal, tr);

        // 5. Subtle right-edge scroll indicator thumb when stage is scrollable
        let view_h = (clip_bot - clip_top).max(120);
        let total_h = self.stage_content_height(cw);
        if total_h > view_h {
            let max_s = (total_h - view_h).max(1);
            let thumb_h = ((view_h * view_h) / total_h).clamp(32, view_h - 16);
            let thumb_y = clip_top + 4 + ((scroll_y.clamp(0, max_s) * (view_h - thumb_h - 8)) / max_s);
            fill_rounded_rect(fb, wx + ww - 8, thumb_y, 4, thumb_h, 2.0, pal.ink_tertiary, 125);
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
        wh: i32,
        pal: &ThemePalette,
        tr: bool,
    ) {
        let sb_clip_bot = wy + wh - 10;

        // Subtle Slate/macOS `"Settings"` / `"Ayarlar"` header label level with traffic lights (`y = wy + 15`)
        text.draw(fb, FontKind::SansSemiBold, 12, wx + 80, wy + 15, if tr { "Ayarlar" } else { "Settings" }, pal.ink_secondary, 232);

        // Search Pill (`y = wy + 54`, `h = 30`, cleanly below the 48px header plane!)
        let sx = wx + 12;
        let sy = wy + 54;
        let sw = sb_w - 24;
        let sh = 30;
        let search_hov = (12..=sb_w - 12).contains(&self.hover_rx) && (54..=84).contains(&self.hover_ry);
        fill_rounded_rect(
            fb,
            sx,
            sy,
            sw,
            sh,
            9.0,
            if search_hov && !self.search_focused { pal.card_hover } else { pal.input_bg },
            240,
        );
        draw_rounded_border(
            fb,
            sx,
            sy,
            sw,
            sh,
            9.0,
            if self.search_focused { pal.accent } else { pal.card_border },
            if self.search_focused { 210 } else { pal.card_border_alpha },
        );
        draw_sym_search_sm(fb, (sx + 13) as f32, (sy + 15) as f32, pal.ink_secondary, 220);
        if self.search_query.is_empty() {
            text.draw(fb, FontKind::SansRegular, 12, sx + 26, sy + 8, if tr { "Ara..." } else { "Search..." }, pal.ink_tertiary, 230);
        } else {
            let disp = if self.search_focused {
                format!("{}|", self.search_query)
            } else {
                self.search_query.clone()
            };
            text.draw_clipped(fb, FontKind::SansRegular, 12, sx + 26, sy + 8, sx + sw - 24, &disp, pal.ink_primary, 250);
            text.draw(fb, FontKind::SansSemiBold, 11, sx + sw - 16, sy + 8, "x", pal.ink_secondary, 225);
        }

        // Instant Search Results Dropdown inside Sidebar
        if !self.search_query.trim().is_empty() {
            let hits = search_settings(&self.search_query);
            let mut hy = wy + 94;
            text.draw(fb, FontKind::SansSemiBold, 10, wx + 16, hy, if tr { "SONUÇLAR" } else { "RESULTS" }, pal.ink_tertiary, 225);
            hy += 18;
            if hits.is_empty() {
                text.draw(fb, FontKind::SansRegular, 12, wx + 16, hy + 6, if tr { "Eşleşen ayar yok" } else { "No matching settings" }, pal.ink_tertiary, 225);
            } else {
                for hit in hits.iter().take(8) {
                    if hy + 44 > sb_clip_bot {
                        break;
                    }
                    let row_hov = (12..=sb_w - 12).contains(&self.hover_rx)
                        && (hy - wy..=hy - wy + 44).contains(&self.hover_ry);
                    fill_rounded_rect(
                        fb,
                        wx + 12,
                        hy,
                        sb_w - 24,
                        44,
                        9.0,
                        if row_hov { pal.card_hover } else { pal.card_bg },
                        236,
                    );
                    draw_rounded_border(fb, wx + 12, hy, sb_w - 24, 44, 9.0, pal.card_border, pal.card_border_alpha);
                    text.draw_clipped(fb, FontKind::SansMedium, 12, wx + 22, hy + 7, wx + sb_w - 20, hit.label, pal.ink_primary, 250);
                    text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 22, hy + 24, wx + sb_w - 20, hit.subtitle, pal.ink_secondary, 228);
                    hy += 50;
                }
            }
            return;
        }

        // Compact Account Profile Card (`y = wy + 92`, `h = 52`)
        let ax = wx + 12;
        let ay = wy + 92;
        let aw = sb_w - 24;
        let ah = 52;
        let acc_sel = self.category == SettingsCategory::Account;
        let acc_hov = (12..=sb_w - 12).contains(&self.hover_rx) && (92..=144).contains(&self.hover_ry);
        fill_rounded_rect(
            fb,
            ax,
            ay,
            aw,
            ah,
            11.0,
            if acc_sel {
                pal.accent_soft
            } else if acc_hov {
                pal.card_hover
            } else {
                pal.card_bg
            },
            if acc_sel { pal.accent_soft_alpha.saturating_add(24) } else { 222 },
        );
        draw_rounded_border(
            fb,
            ax,
            ay,
            aw,
            ah,
            11.0,
            if acc_sel { pal.accent } else { pal.card_border },
            if acc_sel { 170 } else { pal.card_border_alpha },
        );

        let av_cx = (ax + 25) as f32;
        let av_cy = (ay + ah / 2) as f32;
        match &self.account {
            AccountSession::SignedIn(user) => {
                fill_aa_circle_y_clip(fb, av_cx, av_cy, 16.0, pal.accent, 238, wy, sb_clip_bot);
                draw_sym_diamond(fb, av_cx, av_cy, 6.0, pal.ink_on_accent, 252);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, ax + 48, ay + 10, ax + aw - 44, &user.display_name, pal.ink_primary, 255);
                let handle = format!("@{}", user.username);
                text.draw_clipped(fb, FontKind::SansRegular, 10, ax + 48, ay + 28, ax + aw - 44, &handle, pal.ink_secondary, 235);

                // Seal count badge
                let pill_w = 34;
                let px = ax + aw - pill_w - 8;
                let py = ay + 16;
                fill_rounded_rect(fb, px, py, pill_w, 20, 10.0, pal.pill_bg, 242);
                draw_sym_diamond(fb, (px + 9) as f32, (py + 10) as f32, 3.4, pal.accent, 250);
                let cnt = format!("{}", self.achievements.unlocked_count());
                text.draw(fb, FontKind::SansSemiBold, 10, px + 17, py + 4, &cnt, pal.ink_primary, 248);
            }
            AccountSession::SignedOut | AccountSession::PairingPending(_) => {
                fill_aa_circle_y_clip(fb, av_cx, av_cy, 16.0, pal.pill_bg, 245, wy, sb_clip_bot);
                draw_sym_user(fb, av_cx, av_cy, pal.ink_secondary, 235);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, ax + 48, ay + 10, ax + aw - 10, if tr { "Ammqr'a Giriş Yap" } else { "Sign in to Ammqr" }, pal.ink_primary, 250);
                text.draw_clipped(fb, FontKind::SansRegular, 10, ax + 48, ay + 28, ax + aw - 10, if tr { "Eşitleme & Mühürler" } else { "Sync, Keychain & Seals" }, pal.ink_secondary, 225);
            }
        }

        // 4 Clean Slate-Style Category Groups (compact stride at `wh < 550` so Privacy & Updates never cut off!)
        text.set_clip_y(wy + 150, sb_clip_bot);
        let (grp_gap, hdr_h, row_h, row_stride) = Self::sidebar_metrics(wh);
        let mut ry = wy + 154;
        for (gi, (_hdr, items)) in SIDEBAR_GROUPS.iter().enumerate() {
            if gi > 0 {
                ry += grp_gap;
            }
            if ry + hdr_h > sb_clip_bot {
                break;
            }
            text.draw(fb, FontKind::SansSemiBold, 9, wx + 18, ry + 1, group_title_i18n(gi, tr), pal.ink_tertiary, 230);
            ry += hdr_h;
            for &cat in *items {
                if ry + row_h > sb_clip_bot {
                    break;
                }
                let active = self.category == cat;
                let hovered = !active
                    && (10..=sb_w - 10).contains(&self.hover_rx)
                    && (ry - wy..ry - wy + row_stride).contains(&self.hover_ry);
                if active {
                    fill_rounded_rect(
                        fb,
                        wx + 10,
                        ry,
                        sb_w - 20,
                        row_h,
                        8.0,
                        pal.accent_soft,
                        pal.accent_soft_alpha.saturating_add(18),
                    );
                    draw_rounded_border(fb, wx + 10, ry, sb_w - 20, row_h, 8.0, pal.accent, 68);
                    // Crisp left accent indicator pill
                    fill_rounded_rect(fb, wx + 13, ry + 4, 3, row_h - 8, 1.5, pal.accent, 250);
                } else if hovered {
                    fill_rounded_rect(fb, wx + 10, ry, sb_w - 20, row_h, 8.0, pal.card_hover, 190);
                }
                let ic_col = if active {
                    pal.accent
                } else if hovered {
                    pal.ink_primary
                } else {
                    pal.ink_secondary
                };
                Self::draw_category_icon(fb, cat, (wx + 29) as f32, (ry + row_h / 2) as f32, ic_col, if active { 255 } else { 232 });
                let fk = if active { FontKind::SansSemiBold } else { FontKind::SansMedium };
                text.draw_clipped(
                    fb,
                    fk,
                    12,
                    wx + 44,
                    ry + (row_h - 14) / 2,
                    wx + sb_w - 14,
                    cat_title_i18n(cat, tr),
                    if active || hovered { pal.ink_primary } else { pal.ink_secondary },
                    252,
                );
                ry += row_stride;
            }
        }
        text.clear_clip_y();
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

    #[allow(clippy::too_many_arguments)]
    fn draw_stage_header(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        sx: i32,
        wy: i32,
        sw: i32,
        pal: &ThemePalette,
        tr: bool,
    ) {
        let can_back = !self.history_back.is_empty() || self.subpage != SettingsSubpage::Root;
        let can_fwd = !self.history_fwd.is_empty();

        // Compact `26x26` Back / Forward navigation pills vertically centered in `48px` header (`y = wy + 11`)
        let bx = sx + 22;
        let by = wy + 11;
        let back_hov = can_back
            && (SB_W + 23..=SB_W + 49).contains(&self.hover_rx)
            && (11..=37).contains(&self.hover_ry);
        fill_rounded_rect(
            fb,
            bx,
            by,
            26,
            26,
            8.0,
            if back_hov { pal.card_hover } else { pal.pill_bg },
            if can_back { 242 } else { 76 },
        );
        if can_back {
            draw_rounded_border(fb, bx, by, 26, 26, 8.0, pal.card_border, pal.card_border_alpha);
        }
        draw_sym_chevron_left(
            fb,
            (bx + 13) as f32,
            (by + 13) as f32,
            if can_back { pal.ink_primary } else { pal.ink_tertiary },
            if can_back { 245 } else { 105 },
        );

        let fx = bx + 32;
        let fwd_hov = can_fwd
            && (SB_W + 55..=SB_W + 81).contains(&self.hover_rx)
            && (11..=37).contains(&self.hover_ry);
        fill_rounded_rect(
            fb,
            fx,
            by,
            26,
            26,
            8.0,
            if fwd_hov { pal.card_hover } else { pal.pill_bg },
            if can_fwd { 242 } else { 76 },
        );
        if can_fwd {
            draw_rounded_border(fb, fx, by, 26, 26, 8.0, pal.card_border, pal.card_border_alpha);
        }
        draw_sym_chevron_right(
            fb,
            (fx + 13) as f32,
            (by + 13) as f32,
            if can_fwd { pal.ink_primary } else { pal.ink_tertiary },
            if can_fwd { 245 } else { 105 },
        );

        // Unified Typography Title / Interactive Breadcrumb (`Category › Subpage`)
        let title_x = fx + 38;
        if self.subpage != SettingsSubpage::Root {
            let parent = cat_title_i18n(self.category, tr);
            let pw = text.measure(FontKind::SansMedium, 15, parent);
            let bc_hov = (SB_W + 92..=SB_W + 96 + pw).contains(&self.hover_rx) && (10..=38).contains(&self.hover_ry);
            text.draw(
                fb,
                FontKind::SansMedium,
                15,
                title_x,
                wy + 15,
                parent,
                if bc_hov { pal.accent } else { pal.ink_secondary },
                245,
            );
            let ch_x = title_x + pw + 11;
            draw_sym_chevron_right(fb, ch_x as f32, (wy + 24) as f32, pal.ink_tertiary, 210);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                16,
                ch_x + 11,
                wy + 14,
                sx + sw - 20,
                subpage_title_i18n(self.subpage, tr),
                pal.ink_primary,
                255,
            );
        } else {
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                17,
                title_x,
                wy + 14,
                sx + sw - 20,
                cat_title_i18n(self.category, tr),
                pal.ink_primary,
                255,
            );
        }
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
            let hr = (pal.card_radius - 2.0).max(6.0);
            fill_rounded_rect_y_clip(fb, x + 2, y + 2, w - 4, h - 4, hr, pal.accent, a, y0, y1);
            draw_rounded_border_y_clip(fb, x + 2, y + 2, w - 4, h - 4, hr, pal.accent, a.saturating_mul(2), y0, y1);
        }
    }

    fn draw_toggle(fb: &mut [u8; FB_LEN], x: i32, y: i32, on: bool, y0: i32, y1: i32, pal: &ThemePalette) {
        if y + 22 <= y0 || y >= y1 {
            return;
        }
        let track = if on { pal.accent } else { pal.control_track };
        fill_rounded_rect_y_clip(fb, x, y, 40, 22, 11.0, track, 255, y0, y1);
        if on {
            draw_rounded_border_y_clip(fb, x, y, 40, 22, 11.0, 0xFFFFFF, 46, y0, y1);
        } else {
            let off_rim = if pal.is_light { 0x94A3B8 } else { pal.card_border };
            let off_a = if pal.is_light { 190 } else { 78 };
            draw_rounded_border_y_clip(fb, x, y, 40, 22, 11.0, off_rim, off_a, y0, y1);
        }
        let kx = if on { x + 29 } else { x + 11 };
        let ky = (y + 11) as f32;
        // Soft drop shadow + crisp dark contrast hairline + pure-white elevated knob (Y-clipped!)
        fill_aa_circle_y_clip(fb, kx as f32, ky + 1.0, 8.7, 0x000000, if pal.is_light { 44 } else { 82 }, y0, y1);
        fill_aa_circle_y_clip(fb, kx as f32, ky, 8.5, 0x0F172A, 54, y0, y1);
        fill_aa_circle_y_clip(fb, kx as f32, ky, 7.9, 0xFFFFFF, 255, y0, y1);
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
        let (hmx, hmy) = self.hover_screen();
        if (x + 4..=x + w - 4).contains(&hmx) && (y + 2..=y + h - 2).contains(&hmy) && hmy >= y0 && hmy < y1 {
            fill_rounded_rect_y_clip(fb, x + 3, y + 2, w - 6, h - 4, (pal.card_radius - 3.0).max(6.0), pal.card_hover, 135, y0, y1);
        }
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
        let (hmx, hmy) = self.hover_screen();
        if (x + 4..=x + w - 4).contains(&hmx) && (y + 2..=y + h - 2).contains(&hmy) && hmy >= y0 && hmy < y1 {
            fill_rounded_rect_y_clip(fb, x + 3, y + 2, w - 6, h - 4, (pal.card_radius - 3.0).max(6.0), pal.card_hover, 155, y0, y1);
        }
        self.draw_row_highlight(fb, row_id, x, y, w, h, y0, y1, pal);
        let right_reserve = right_val
            .map(|rv| text.measure(FontKind::SansRegular, 12, rv) + 46)
            .unwrap_or(36);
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
        if primary {
            draw_rounded_border_y_clip(fb, x, y, w, h, 8.0, 0xFFFFFF, 42, y0, y1);
        } else {
            draw_rounded_border_y_clip(fb, x, y, w, h, 8.0, pal.card_border, pal.card_border_alpha, y0, y1);
        }
        let fg = if primary { pal.ink_on_accent } else { pal.ink_primary };
        let lw = text.measure(FontKind::SansMedium, 12, label);
        text.draw_clipped(fb, FontKind::SansMedium, 12, x + ((w - lw) / 2).max(6), y + (h - 14) / 2, x + w - 4, label, fg, 255);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, pct: f32, y0: i32, y1: i32, pal: &ThemePalette) {
        if y + 20 <= y0 || y >= y1 {
            return;
        }
        let p = pct.clamp(0.0, 1.0);
        // Flagship recessed 8px pill track with inner rim
        fill_rounded_rect_y_clip(fb, x, y + 5, w, 8, 4.0, pal.control_track, 255, y0, y1);
        draw_rounded_border_y_clip(
            fb,
            x,
            y + 5,
            w,
            8,
            4.0,
            if pal.is_light { 0x94A3B8 } else { pal.card_border },
            if pal.is_light { 165 } else { 48 },
            y0,
            y1,
        );
        // Exact symmetric thumb center (`x + 9 .. x + w - 9`) matching `slider_pct()` 1:1
        let kx = x + 9 + (((w - 18).max(1) as f32) * p).round() as i32;
        let fw = (kx - x + 2).clamp(8, w);
        fill_rounded_rect_y_clip(fb, x, y + 5, fw, 8, 4.0, pal.accent, 255, y0, y1);
        if fw > 12 && y + 6 >= y0 && y + 6 < y1 {
            fill_rect_alpha(fb, x + 4, y + 6, (fw - 8).max(1), 1, 0xFFFFFF, 52);
        }
        // Tactile elevated circular thumb with soft drop-shadow, crisp rim, white cap & accent core pip (Y-clipped!)
        let kxf = kx as f32;
        let kyf = (y + 9) as f32;
        fill_aa_circle_y_clip(fb, kxf, kyf + 1.2, 9.3, 0x000000, if pal.is_light { 46 } else { 96 }, y0, y1);
        fill_aa_circle_y_clip(fb, kxf, kyf, 8.8, if pal.is_light { 0x94A3B8 } else { 0x090D16 }, 175, y0, y1);
        fill_aa_circle_y_clip(fb, kxf, kyf, 7.9, 0xFFFFFF, 255, y0, y1);
        fill_aa_circle_y_clip(fb, kxf, kyf, 2.8, pal.accent, 238, y0, y1);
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
        let inner_w = (w - 4).max(n);
        for (i, lbl) in labels.iter().enumerate() {
            let sx = x + 2 + ((i as i32) * inner_w) / n;
            let ex = x + 2 + (((i as i32) + 1) * inner_w) / n;
            let seg_w = (ex - sx).max(1);
            let sel = i == selected;
            if sel {
                fill_rounded_rect_y_clip(fb, sx, y + 2, seg_w, h - 4, 6.5, pal.accent, 248, y0, y1);
                draw_rounded_border_y_clip(fb, sx, y + 2, seg_w, h - 4, 6.5, 0xFFFFFF, 38, y0, y1);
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
        tr: bool,
    ) {
        // --- SECTION 1: `Themes` (Adaptive `2×6` wide or `3×4` narrow = 12 Live Theme Swatch Cards) ---
        text.draw(fb, FontKind::SansSemiBold, 14, cx + 2, cy, if tr { "Temalar" } else { "Themes" }, pal.ink_primary, 255);
        Self::draw_pill_btn(fb, text, cx + cw - 104, cy - 4, 104, 26, if tr { "Rastgele" } else { "Randomize" }, false, y0, y1, pal);

        let grid_y = cy + 28;
        let gap_x = 10;
        let (cols, _rows, sw_w, row_stride, grid_h) = Self::themes_grid_metrics(cw);
        let sw_h = 54;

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
            if selected && ty + 12 >= y0 && ty + 12 <= y1 {
                let ckx = (tx + 12) as f32;
                let cky = (ty + 12) as f32;
                fill_aa_circle_y_clip(fb, ckx, cky, 7.0, pal.accent, 252, y0, y1);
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

        // --- SECTION 2: `Customize` (Responsive Bento Studio: 3-Col Wide / 2-Row Narrow — ZERO Overflow!) ---
        let cust_lbl_y = grid_y + grid_h + 6;
        text.draw(fb, FontKind::SansSemiBold, 14, cx + 2, cust_lbl_y, if tr { "Özelleştir" } else { "Customize" }, pal.ink_primary, 255);

        let card_y = cust_lbl_y + 24;
        let cl = CustomizeLayout::compute(cw);
        let card_h = cl.card_h;
        Self::draw_card(fb, cx, card_y, cw, card_h, y0, y1, pal);

        // Col 1: Mode (`Day` / `Night` / `Midnight` miniature preview stack)
        let col1_x = cx + cl.col1_x;
        let col1_w = cl.col1_w;
        text.draw(fb, FontKind::SansMedium, 11, col1_x, card_y + 12, if tr { "Mod" } else { "Mode" }, pal.ink_secondary, 235);
        let modes = [
            (ThemeMode::Day, 0xF8FAFC, 0xDCE6F2, 0x0F172A),
            (ThemeMode::Night, 0x1B2230, 0x2C3649, 0xF8FAFC),
            (ThemeMode::Midnight, 0x07080C, 0x161924, 0xFFFFFF),
        ];
        let unsel_mode_rim = if pal.is_light { 0xCBD5E1 } else { 0xFFFFFF };
        let unsel_mode_a = if pal.is_light { 175 } else { 38 };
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
                if sel { pal.accent } else { unsel_mode_rim },
                if sel { 250 } else { unsel_mode_a },
                y0,
                y1,
            );
            text.draw_clipped(fb, FontKind::SansMedium, 11, col1_x + 8, my + 22, col1_x + col1_w - 6, m.label_i18n(tr), *fg, 248);
            if sel && my + 14 >= y0 + 2 && my + 14 <= y1 - 2 {
                let kx = (col1_x + col1_w - 14) as f32;
                let ky = (my + 14) as f32;
                fill_aa_circle_y_clip(fb, kx, ky, 6.5, pal.accent, 255, y0, y1);
                draw_aa_line(fb, kx - 2.6, ky, kx - 0.4, ky + 2.2, 1.0, pal.ink_on_accent, 255);
                draw_aa_line(fb, kx - 0.4, ky + 2.2, kx + 2.8, ky - 2.3, 1.0, pal.ink_on_accent, 255);
            }
        }

        // Vertical hairline divider 1
        let d1_x = cx + cl.d1_x;
        let d1_bot = if cl.stacked { card_y + 186 } else { card_y + card_h - 14 };
        if card_y + 14 < y1 && d1_bot > y0 {
            let top = (card_y + 14).max(y0);
            let bot = d1_bot.min(y1);
            fill_rect_alpha(fb, d1_x, top, 1, (bot - top).max(0), pal.divider, pal.divider_alpha);
        }

        // Col 2: Accent Orbs (8 symmetrically spaced colors) + Live Glass Opacity Slider + Window Corners
        let col2_x = cx + cl.col2_x;
        let col2_w = cl.col2_w;
        text.draw(fb, FontKind::SansMedium, 11, col2_x, card_y + 12, if tr { "Vurgu" } else { "Accent" }, pal.ink_secondary, 235);
        let acc_name = ACCENTS[design.accent_idx.min(ACCENTS.len() - 1)].name;
        let anw = text.measure(FontKind::SansSemiBold, 11, acc_name);
        text.draw_clipped(fb, FontKind::SansSemiBold, 11, (col2_x + col2_w - anw).max(col2_x + 48), card_y + 12, col2_x + col2_w, acc_name, pal.accent, 252);

        let orb_span = (col2_w - 24).max(120);
        for (ai, spec) in ACCENTS.iter().enumerate() {
            let ox = col2_x + 12 + ((ai as i32) * orb_span) / 7;
            let oy = card_y + 44;
            let rgb = if pal.is_light { spec.light_rgb } else { spec.dark_rgb };
            let sel = design.accent_idx == ai;
            if oy + 13 >= y0 && oy - 13 <= y1 {
                if sel {
                    fill_aa_circle_y_clip(fb, ox as f32, oy as f32, 12.2, pal.ink_primary, 215, y0, y1);
                    fill_aa_circle_y_clip(fb, ox as f32, oy as f32, 10.4, pal.card_bg, 255, y0, y1);
                }
                fill_aa_circle_y_clip(fb, ox as f32, oy as f32, 9.0, rgb, 255, y0, y1);
                if sel && oy >= y0 + 4 && oy <= y1 - 4 {
                    draw_aa_line(fb, ox as f32 - 3.0, oy as f32, ox as f32 - 0.5, oy as f32 + 2.5, 1.15, pal.ink_on_accent, 255);
                    draw_aa_line(fb, ox as f32 - 0.5, oy as f32 + 2.5, ox as f32 + 3.2, oy as f32 - 2.6, 1.15, pal.ink_on_accent, 255);
                }
            }
        }

        // Glass Opacity Live Slider (`y = card_y + 72..122`, full 168..=252 span with zero dead zone!)
        let gl_f = (design.glass_opacity.clamp(168, 252).saturating_sub(168) as f32) / 84.0;
        let gl_pct = (gl_f * 100.0).round() as u32;
        let gl_lbl = format!("{gl_pct}%");
        let glw = text.measure(FontKind::SansSemiBold, 11, &gl_lbl);
        text.draw_clipped(fb, FontKind::SansMedium, 11, col2_x, card_y + 72, col2_x + col2_w - glw - 6, if tr { "Cam Opaklığı" } else { "Glass Opacity" }, pal.ink_secondary, 235);
        text.draw(fb, FontKind::SansSemiBold, 11, col2_x + col2_w - glw, card_y + 72, &gl_lbl, pal.accent, 252);
        Self::draw_slider(fb, col2_x, card_y + 92, col2_w, gl_f, y0, y1, pal);

        // Window Corners (`y = card_y + 128..182`)
        text.draw_clipped(fb, FontKind::SansMedium, 11, col2_x, card_y + 128, col2_x + col2_w, if tr { "Pencere Köşeleri" } else { "Window Corners" }, pal.ink_secondary, 235);
        let rad_sel = if design.corner_radius <= 10.0 {
            0
        } else if design.corner_radius <= 18.0 {
            1
        } else {
            2
        };
        let corner_lbls: [&str; 3] = if tr { ["Keskin", "Yumuşak", "Akışkan"] } else { ["Sharp", "Smooth", "Fluid"] };
        Self::draw_segmented(fb, text, col2_x, card_y + 148, col2_w, 30, &corner_lbls, rad_sel, y0, y1, pal);

        // Divider 2: vertical in Wide mode, horizontal in Stacked Narrow mode!
        if cl.stacked {
            Self::draw_divider(fb, cx, card_y + 194, cw, y0, y1, pal);
        } else {
            let d2_x = cx + cl.d2_x;
            if card_y + 14 < y1 && card_y + card_h - 14 > y0 {
                let top = (card_y + 14).max(y0);
                let bot = (card_y + card_h - 14).min(y1);
                fill_rect_alpha(fb, d2_x, top, 1, (bot - top).max(0), pal.divider, pal.divider_alpha);
            }
        }

        // Typography (Font Family + Text Size) + Reset Button (strictly inside card bounds at ALL widths!)
        text.draw_clipped(fb, FontKind::SansMedium, 11, cx + cl.font_lbl_pos.0, card_y + cl.font_lbl_pos.1, cx + cl.font_rect.0 + cl.font_rect.2, if tr { "Yazı Tipi" } else { "Font Family" }, pal.ink_secondary, 235);
        Self::draw_segmented(
            fb,
            text,
            cx + cl.font_rect.0,
            card_y + cl.font_rect.1,
            cl.font_rect.2,
            cl.font_rect.3,
            &["Jakarta", "Inter"],
            design.font_family as usize,
            y0,
            y1,
            pal,
        );

        text.draw_clipped(fb, FontKind::SansMedium, 11, cx + cl.size_lbl_pos.0, card_y + cl.size_lbl_pos.1, cx + cl.size_rect.0 + cl.size_rect.2, if tr { "Metin Boyutu" } else { "Text Size" }, pal.ink_secondary, 235);
        let sz_opts: [&str; 3] = if tr { ["Küç", "Ort", "Büy"] } else { ["Sm", "Md", "Lg"] };
        Self::draw_segmented(
            fb,
            text,
            cx + cl.size_rect.0,
            card_y + cl.size_rect.1,
            cl.size_rect.2,
            cl.size_rect.3,
            &sz_opts,
            design.font_scale_mode as usize,
            y0,
            y1,
            pal,
        );

        let reset_lbl = if tr { "Sıfırla" } else if cl.stacked { "Reset" } else { "Reset Default" };
        Self::draw_pill_btn(
            fb,
            text,
            cx + cl.reset_rect.0,
            card_y + cl.reset_rect.1,
            cl.reset_rect.2,
            cl.reset_rect.3,
            reset_lbl,
            false,
            y0,
            y1,
            pal,
        );

        // --- SECTION 3: `Desktop, Dock & Top Bar` (Scrollable Bento Card right below!) ---
        let dk_lbl_y = card_y + card_h + 20;
        text.draw(fb, FontKind::SansSemiBold, 14, cx + 2, dk_lbl_y, if tr { "Masaüstü, Dock & Üst Çubuk" } else { "Desktop, Dock & Top Bar" }, pal.ink_primary, 255);

        let dk_y = dk_lbl_y + 24;
        let dl = DockSectionLayout::compute(cw);
        Self::draw_card(fb, cx, dk_y, cw, dl.dk_h, y0, y1, pal);

        // Row 1: Dock Style (stacked on narrow width so Large font NEVER collides with segmented pill!)
        let dock_lbl_clip = if dl.stacked { cx + cw - 16 } else { cx + dl.dock_seg.0 - 8 };
        text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, dk_y + if dl.stacked { 11 } else { 16 }, dock_lbl_clip, if tr { "Dock Stili" } else { "Dock Style" }, pal.ink_primary, 252);
        let dock_opts = [
            DockStyle::SplitPill.label_i18n(tr),
            DockStyle::CenteredGlass.label_i18n(tr),
            DockStyle::Compact.label_i18n(tr),
        ];
        Self::draw_segmented(
            fb,
            text,
            cx + dl.dock_seg.0,
            dk_y + dl.dock_seg.1,
            dl.dock_seg.2,
            dl.dock_seg.3,
            &dock_opts,
            design.dock_style as usize,
            y0,
            y1,
            pal,
        );

        // Row 2: Dock Icon Size Live Slider
        Self::draw_divider(fb, cx, dk_y + dl.r2_y, cw, y0, y1, pal);
        self.draw_row_highlight(fb, "dock_size", cx, dk_y + dl.r2_y, cw, 58, y0, y1, pal);
        let sz_lbl = format!("{}px", design.dock_icon_size);
        let sw = text.measure(FontKind::SansSemiBold, 12, &sz_lbl);
        text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, dk_y + dl.r2_y + 10, cx + cw - 24 - sw, if tr { "Dock İkon Boyutu" } else { "Dock Icon Size" }, pal.ink_primary, 252);
        text.draw(fb, FontKind::SansSemiBold, 12, cx + cw - 16 - sw, dk_y + dl.r2_y + 10, &sz_lbl, pal.accent, 252);
        let d_pct = (design.dock_icon_size.saturating_sub(36) as f32) / 20.0;
        Self::draw_slider(fb, cx + 16, dk_y + dl.r2_y + 32, cw - 32, d_pct, y0, y1, pal);

        // Row 3: Dock Magnification
        Self::draw_divider(fb, cx, dk_y + dl.r3_y, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, dk_y + dl.r3_y, cw, 44, if tr { "Dock Büyütme Animasyonu" } else { "Dock Hover Magnification" }, None, design.dock_magnify, "dock_mag", y0, y1, pal);

        // Row 4: Auto-Hide Dock
        Self::draw_divider(fb, cx, dk_y + dl.r4_y, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, dk_y + dl.r4_y, cw, 44, if tr { "Dock'u Otomatik Gizle" } else { "Automatically hide and show Dock" }, None, design.dock_auto_hide, "dock_hide", y0, y1, pal);

        // Row 5: Top Bar Style
        Self::draw_divider(fb, cx, dk_y + dl.r5_y, cw, y0, y1, pal);
        let tb_lbl_clip = if dl.stacked { cx + cw - 16 } else { cx + dl.topbar_seg.0 - 8 };
        text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, dk_y + dl.r5_y + if dl.stacked { 11 } else { 15 }, tb_lbl_clip, if tr { "Üst Çubuk Stili" } else { "Top Bar Style" }, pal.ink_primary, 252);
        let tb_opts = [
            TopBarStyle::FloatingPills.label_i18n(tr),
            TopBarStyle::UnifiedGlass.label_i18n(tr),
        ];
        Self::draw_segmented(
            fb,
            text,
            cx + dl.topbar_seg.0,
            dk_y + dl.topbar_seg.1,
            dl.topbar_seg.2,
            dl.topbar_seg.3,
            &tb_opts,
            design.topbar_style as usize,
            y0,
            y1,
            pal,
        );

        // Row 6: Desktop Widgets
        Self::draw_divider(fb, cx, dk_y + dl.r6_y, cw, y0, y1, pal);
        self.draw_toggle_row(
            fb,
            text,
            cx,
            dk_y + dl.r6_y,
            cw,
            44,
            if tr { "Masaüstü Saati & Araçlar" } else { "Floating Desktop Clock & Widgets" },
            None,
            design.desktop_widgets,
            "desk_widgets",
            y0,
            y1,
            pal,
        );

        // Row 7: High Contrast Borders (`[T-16]`)
        Self::draw_divider(fb, cx, dk_y + dl.r7_y, cw, y0, y1, pal);
        self.draw_toggle_row(
            fb,
            text,
            cx,
            dk_y + dl.r7_y,
            cw,
            44,
            if tr { "Yüksek Kontrast Kenarlıklar" } else { "High Contrast Borders" },
            None,
            design.high_contrast,
            "high_contrast",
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
        tr: bool,
    ) {
        if self.subpage == SettingsSubpage::AccountSeals {
            self.draw_seals_gallery_subpage(fb, text, cx, cy, cw, y0, y1, pal, tr);
            return;
        }

        match &self.account {
            AccountSession::SignedOut | AccountSession::PairingPending(_) => {
                Self::draw_card(fb, cx, cy, cw, 224, y0, y1, pal);
                let mx = (cx + cw / 2) as f32;
                if cy + 76 >= y0 && cy + 24 <= y1 {
                    fill_aa_circle_y_clip(fb, mx, (cy + 50) as f32, 26.0, pal.pill_bg, 255, y0, y1);
                    if cy + 50 >= y0 + 10 && cy + 50 <= y1 - 10 {
                        draw_sym_user(fb, mx, (cy + 50) as f32, pal.accent, 248);
                    }
                }
                let h1 = if tr { "Ammqr Kimliği ile Giriş Yap" } else { "Sign in with Ammqr ID" };
                let w1 = text.measure(FontKind::SansSemiBold, 16, h1);
                text.draw(fb, FontKind::SansSemiBold, 16, cx + (cw - w1) / 2, cy + 90, h1, pal.ink_primary, 255);
                let sub = if tr {
                    "İsteğe bağlı uçtan uca şifreli eşitleme, Anahtar Zinciri ve Mühürler."
                } else {
                    "Optional end-to-end encrypted sync, Keychain, System Blueprint & Seals."
                };
                let ws = text.measure(FontKind::SansRegular, 12, sub);
                text.draw_clipped(fb, FontKind::SansRegular, 12, cx + ((cw - ws) / 2).max(16), cy + 116, cx + cw - 16, sub, pal.ink_secondary, 235);
                let sub2 = if tr {
                    "Ammqr OS hesap olmadan %100 yerel olarak çalışır."
                } else {
                    "Ammqr OS works 100% locally without an account."
                };
                let ws2 = text.measure(FontKind::SansRegular, 11, sub2);
                text.draw(fb, FontKind::SansRegular, 11, cx + (cw - ws2) / 2, cy + 138, sub2, pal.ink_tertiary, 225);
                Self::draw_pill_btn(fb, text, cx + cw / 2 - 134, cy + 168, 128, 32, if tr { "Kod ile Eşle" } else { "Pair with Code" }, true, y0, y1, pal);
                Self::draw_pill_btn(fb, text, cx + cw / 2 + 6, cy + 168, 128, 32, if tr { "E-posta Girişi" } else { "Email Sign In" }, false, y0, y1, pal);

                let cy2 = cy + 240;
                Self::draw_card(fb, cx, cy2, cw, 130, y0, y1, pal);
                self.draw_seals_summary_block(fb, text, cx, cy2, cw, y0, y1, pal, tr);
            }
            AccountSession::SignedIn(user) => {
                // Clean Hero Identity Bento Card (`h = 70`) — ZERO overlap between name & Sign Out!
                Self::draw_card(fb, cx, cy, cw, 70, y0, y1, pal);
                if cy + 56 >= y0 && cy + 14 <= y1 {
                    fill_aa_circle_y_clip(fb, (cx + 38) as f32, (cy + 35) as f32, 21.0, pal.accent, 240, y0, y1);
                    if cy + 35 >= y0 + 8 && cy + 35 <= y1 - 8 {
                        draw_sym_diamond(fb, (cx + 38) as f32, (cy + 35) as f32, 8.0, pal.ink_on_accent, 255);
                    }
                }
                text.draw_clipped(fb, FontKind::SansSemiBold, 16, cx + 70, cy + 15, cx + cw - 116, &user.display_name, pal.ink_primary, 255);
                let meta = format!("@{}  ·  ammqr.org/u/{}", user.username, user.username);
                text.draw_clipped(fb, FontKind::SansRegular, 12, cx + 70, cy + 38, cx + cw - 116, &meta, pal.ink_secondary, 235);
                Self::draw_pill_btn(fb, text, cx + cw - 96, cy + 20, 80, 30, if tr { "Çıkış Yap" } else { "Sign Out" }, false, y0, y1, pal);

                // Card 1: Encrypted Sync (`y = cy + 84`, `h = 194`)
                let y2 = cy + 84;
                Self::draw_card(fb, cx, y2, cw, 194, y0, y1, pal);
                text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, y2 + 10, if tr { "Şifreli Eşitleme" } else { "Encrypted Sync" }, pal.ink_primary, 255);
                let sync_sub = if self.sync_in_progress_ms > 0 {
                    if tr { "Yerel olarak şifreleniyor...".to_string() } else { "Encrypting locally...".to_string() }
                } else if tr {
                    String::from("Kişisel anahtarınızla uçtan uca şifrelenir")
                } else {
                    String::from("End-to-end encrypted with your personal key")
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y2 + 28, cx + cw - 108, &sync_sub, pal.ink_secondary, 230);
                Self::draw_pill_btn(fb, text, cx + cw - 96, y2 + 12, 80, 26, if tr { "Eşitle" } else { "Sync Now" }, false, y0, y1, pal);
                Self::draw_divider(fb, cx, y2 + 48, cw, y0, y1, pal);

                let rows: [(&str, bool, &str, bool); 4] = [
                    (if tr { "Sistem Tercihleri" } else { "System Preferences" }, user.sync_toggles.preferences_and_shortcuts, "sync_prefs", false),
                    (if tr { "Anahtar Zinciri & SSH" } else { "Keychain & SSH" }, user.sync_toggles.keychain_and_ssh_keys, "sync_keys", false),
                    (if tr { "Notlar" } else { "Notes" }, user.sync_toggles.notes, "sync_notes", false),
                    (if tr { "Sistem Şablonu" } else { "System Blueprint" }, user.sync_toggles.system_blueprint, "sync_bp", true),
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
                        let btn_lbl = match (self.blueprint_restored, tr) {
                            (true, false) => "Restored",
                            (true, true) => "Yüklendi",
                            (false, false) => "Restore Apps",
                            (false, true) => "Geri Yükle",
                        };
                        Self::draw_pill_btn(fb, text, cx + cw - 166, ry + 6, 98, 24, btn_lbl, false, y0, y1, pal);
                    }
                    Self::draw_toggle(fb, cx + cw - 56, ry + 7, *on, y0, y1, pal);
                }

                // Card 2: Achievements & Seals (`y = y2 + 208`, `h = 130`)
                let y3 = y2 + 208;
                Self::draw_card(fb, cx, y3, cw, 130, y0, y1, pal);
                self.draw_seals_summary_block(fb, text, cx, y3, cw, y0, y1, pal, tr);

                // Card 3: Your Devices (`y = y3 + 144`, dynamically shows ALL linked devices!)
                let y4 = y3 + 144;
                let dev_h = 38 + (user.devices.len().max(1) as i32) * 26 + 6;
                Self::draw_card(fb, cx, y4, cw, dev_h, y0, y1, pal);
                text.draw(fb, FontKind::SansSemiBold, 12, cx + 16, y4 + 10, if tr { "Aygıtlarınız" } else { "Your Devices" }, pal.ink_primary, 252);
                for (i, dev) in user.devices.iter().enumerate() {
                    let ry = y4 + 34 + (i as i32) * 26;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry - 2, cw, y0, y1, pal);
                    }
                    let line = format!("{}  ·  {}", dev.name, dev.status_label);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, cx + 16, ry + 4, cx + cw - 90, &line, pal.ink_primary, 245);
                    if !dev.is_current {
                        text.draw(fb, FontKind::SansMedium, 11, cx + cw - 64, ry + 5, if tr { "Kaldır" } else { "Remove" }, pal.status_red, 240);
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
        tr: bool,
    ) {
        self.draw_row_highlight(fb, "seals", cx, y, cw, 130, y0, y1, pal);
        let cnt = self.achievements.unlocked_count();
        let hdr = if tr { "Başarımlar & Mühürler" } else { "Achievements & Seals" };
        let hdr_w = text.measure(FontKind::SansSemiBold, 13, hdr);
        let view_lbl = if tr { "Tümünü Gör" } else { "View All" };
        let view_w = text.measure(FontKind::SansMedium, 12, view_lbl);
        let view_x = cx + cw - 28 - view_w;
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, cx + 16, y + 12, view_x - 8, hdr, pal.ink_primary, 255);
        let stat = if cw < 420 {
            format!("{cnt}/12")
        } else if tr {
            format!("12 Mühürden {cnt} Açıldı")
        } else {
            format!("{cnt} of 12 Unlocked")
        };
        let stat_x = cx + 16 + hdr_w + 10;
        if stat_x + 28 < view_x - 6 {
            text.draw_clipped(fb, FontKind::SansMedium, 11, stat_x, y + 13, view_x - 6, &stat, pal.accent, 242);
        }
        text.draw(fb, FontKind::SansMedium, 12, view_x, y + 12, view_lbl, pal.ink_secondary, 238);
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
            if y + 66 >= y0 + 22 && y + 66 <= y1 - 22 {
                draw_sym_signet_seal_themed(fb, mid_x as f32, (y + 66) as f32, 21.0, *id as u8, Self::seal_true_metal_rgb(meta.metal), unlocked, pal.accent, pal.is_light);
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
        tr: bool,
    ) {
        Self::draw_card(fb, cx, cy, cw, 48, y0, y1, pal);
        let sub = if tr {
            format!("12 mühendislik mühründen {} kazanıldı  ·  Ed25519 doğrulamalı", self.achievements.unlocked_count())
        } else {
            format!("{} of 12 engineering seals earned  ·  Ed25519 verified", self.achievements.unlocked_count())
        };
        self.draw_toggle_row(
            fb,
            text,
            cx,
            cy,
            cw,
            48,
            if tr { "Mühür Açılma Bildirimleri" } else { "Seal Unlock Notifications" },
            Some(&sub),
            self.achievements.notifications_enabled,
            "seals_notif",
            y0,
            y1,
            pal,
        );

        let gy = cy + 60;
        let gap = 10;
        let cols: i32 = if cw < 430 { 2 } else { 3 };
        let rows: i32 = if cols == 2 { 6 } else { 4 };
        let card_w = (cw - gap * (cols - 1)) / cols;
        let card_h = 84;
        for (i, id) in SealId::ALL.iter().enumerate() {
            let col = (i as i32) % cols;
            let row = (i as i32) / cols;
            let x = cx + col * (card_w + gap);
            let y = gy + row * (card_h + gap);
            let meta = id.meta();
            let unlocked = self.achievements.is_unlocked(*id);
            let selected = self.selected_seal_idx == i;
            let mcol = Self::seal_metal_rgb(meta.metal, pal);

            fill_rounded_rect_y_clip(fb, x, y, card_w, card_h, pal.card_radius, if selected { pal.card_elevated } else { pal.card_bg }, pal.card_alpha, y0, y1);
            draw_rounded_border_y_clip(
                fb,
                x,
                y,
                card_w,
                card_h,
                pal.card_radius,
                if selected { pal.accent } else if unlocked { mcol } else { pal.card_border },
                if selected { 220 } else { pal.card_border_alpha },
                y0,
                y1,
            );
            if y + 34 >= y0 + 18 && y + 34 <= y1 - 18 {
                draw_sym_signet_seal_themed(fb, (x + 28) as f32, (y + 34) as f32, 17.0, *id as u8, Self::seal_true_metal_rgb(meta.metal), unlocked, pal.accent, pal.is_light);
            }
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, x + 54, y + 16, x + card_w - 8, meta.name, if unlocked { pal.ink_primary } else { pal.ink_secondary }, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 10, x + 54, y + 34, x + card_w - 8, meta.latin, if unlocked { mcol } else { pal.ink_tertiary }, 225);
            let status_txt = if let Some(u) = self.achievements.get_unlocked(*id) {
                if tr {
                    format!("Açıldı · {}", u.unlocked_at)
                } else {
                    format!("Unlocked · {}", u.unlocked_at)
                }
            } else if tr {
                String::from("Kilitli")
            } else {
                String::from("Locked")
            };
            text.draw_clipped(fb, FontKind::SansRegular, 10, x + 12, y + 62, x + card_w - 10, &status_txt, if unlocked { pal.ink_secondary } else { pal.ink_tertiary }, 220);
        }

        let fy = gy + rows * (card_h + gap) + 4;
        let sel_meta = SealId::ALL[self.selected_seal_idx.min(11)].meta();
        Self::draw_card(fb, cx, fy, cw, 38, y0, y1, pal);
        let detail = format!("{} ({}) — {}", sel_meta.name, sel_meta.latin, sel_meta.criterion);
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 14, fy + 12, cx + cw - 14, &detail, pal.ink_secondary, 240);
    }

    /// True physical metal tiers for the seal medallion itself (Gold / Silver / Titanium).
    fn seal_true_metal_rgb(m: SealMetal) -> u32 {
        match m {
            SealMetal::Gold => 0xE2B54B,
            SealMetal::Silver => 0xD4D7DD,
            SealMetal::Titanium => 0x9EA5B0,
        }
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
    fn draw_wifi_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette, tr: bool) {
        if self.subpage == SettingsSubpage::WifiDetails {
            Self::draw_card(fb, cx, cy, cw, 196, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 16, if tr { "IPv4 Yapılandır" } else { "Configure IPv4" }, pal.ink_primary, 252);
            let ip_opts: [&str; 2] = if tr { ["DHCP", "Manuel"] } else { ["DHCP", "Manual"] };
            Self::draw_segmented(fb, text, cx + cw - 168, cy + 10, 152, 28, &ip_opts, usize::from(!self.store.ip_mode_dhcp), y0, y1, pal);

            Self::draw_divider(fb, cx, cy + 48, cw, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 63, if tr { "IP Adresi" } else { "IP Address" }, pal.ink_primary, 250);
            let ip_w = text.measure(FontKind::MonoRegular, 12, &self.store.manual_ip);
            text.draw(fb, FontKind::MonoRegular, 12, cx + cw - 16 - ip_w, cy + 64, &self.store.manual_ip, pal.ink_secondary, 238);

            Self::draw_divider(fb, cx, cy + 96, cw, y0, y1, pal);
            self.draw_row_highlight(fb, "dns_servers", cx, cy + 96, cw, 48, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 112, if tr { "DNS Sunucuları" } else { "DNS Servers" }, pal.ink_primary, 250);
            let dns_w = text.measure(FontKind::MonoRegular, 12, &self.store.dns_servers);
            text.draw(fb, FontKind::MonoRegular, 12, cx + cw - 16 - dns_w, cy + 113, &self.store.dns_servers, pal.ink_secondary, 238);

            Self::draw_divider(fb, cx, cy + 144, cw, y0, y1, pal);
            text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 160, if tr { "Vekil Sunucu" } else { "Proxies" }, pal.ink_primary, 250);
            let pw = text.measure(FontKind::SansRegular, 12, &self.store.proxy_mode);
            text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - pw, cy + 161, &self.store.proxy_mode, pal.ink_secondary, 238);
            return;
        }

        text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy, if tr { "Bağlantılar" } else { "Connections" }, pal.ink_secondary, 235);
        let y1_card = cy + 20;
        Self::draw_card(fb, cx, y1_card, cw, if self.store.wifi_enabled { 108 } else { 52 }, y0, y1, pal);
        let status = match (self.store.wifi_enabled, tr) {
            (true, false) => "Connected",
            (true, true) => "Bağlı",
            (false, false) => "Off",
            (false, true) => "Kapalı",
        };
        self.draw_toggle_row(fb, text, cx, y1_card, cw, 52, "Wi-Fi", Some(status), self.store.wifi_enabled, "wifi", y0, y1, pal);
        if self.store.wifi_enabled {
            Self::draw_divider(fb, cx, y1_card + 52, cw, y0, y1, pal);
            if y1_card + 80 >= y0 + 6 && y1_card + 80 <= y1 - 6 {
                fill_aa_circle_y_clip(fb, (cx + 22) as f32, (y1_card + 80) as f32, 4.0, pal.status_green, 252, y0, y1);
                draw_icon_lock(fb, (cx + cw - 134) as f32, (y1_card + 80) as f32, pal.ink_secondary, 225);
                draw_sym_wifi(fb, (cx + cw - 112) as f32, (y1_card + 80) as f32, pal.accent, 245);
            }
            let active_ssid = self.store.wifi_networks.iter().find(|n| n.connected).map(|n| n.ssid.as_str()).unwrap_or("Ammqr Studio 6GHz");
            text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 34, y1_card + 72, cx + cw - 144, active_ssid, pal.ink_primary, 255);
            Self::draw_pill_btn(fb, text, cx + cw - 92, y1_card + 67, 76, 26, if tr { "Ayrıntılar" } else { "Details..." }, false, y0, y1, pal);

            let y2 = y1_card + 132;
            text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, y2 - 20, if tr { "Diğer Ağlar" } else { "Other Networks" }, pal.ink_secondary, 235);
            let others: Vec<_> = self.store.wifi_networks.iter().filter(|n| !n.connected).collect();
            Self::draw_card(fb, cx, y2, cw, (others.len() as i32) * 46, y0, y1, pal);
            for (i, net) in others.iter().enumerate() {
                let ry = y2 + (i as i32) * 46;
                if i > 0 {
                    Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                }
                let sec = match (net.secured, tr) {
                    (true, false) => "Connect",
                    (true, true) => "Bağlan",
                    (false, false) => "Open",
                    (false, true) => "Açık",
                };
                let sec_w = text.measure(FontKind::SansMedium, 12, sec);
                let sec_x = cx + cw - 16 - sec_w;
                let lock_x = sec_x - 16;
                if ry + 23 >= y0 + 8 && ry + 23 <= y1 - 8 {
                    draw_sym_wifi(fb, (cx + 24) as f32, (ry + 23) as f32, pal.ink_secondary, 230);
                    if net.secured {
                        draw_icon_lock(fb, lock_x as f32, (ry + 23) as f32, pal.ink_tertiary, 215);
                    }
                }
                let ssid_max = if net.secured { lock_x - 14 } else { sec_x - 10 };
                text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 44, ry + 15, ssid_max, &net.ssid, pal.ink_primary, 250);
                text.draw(fb, FontKind::SansMedium, 12, sec_x, ry + 16, sec, pal.accent, 235);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_network_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette, tr: bool) {
        Self::draw_card(fb, cx, cy, cw, 184, y0, y1, pal);
        let wifi_s = match (self.store.wifi_enabled, tr) {
            (true, false) => "Connected",
            (true, true) => "Bağlı",
            (false, false) => "Off",
            (false, true) => "Kapalı",
        };
        self.draw_nav_row(fb, text, cx, cy, cw, 46, "Wi-Fi", None, Some(wifi_s), "net_wifi", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 46, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, "Ethernet", None, Some(if tr { "Bağlı Değil" } else { "Not Connected" }), "net_eth", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 92, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, cy + 92, cw, 46, if tr { "Güvenlik Duvarı" } else { "Firewall" }, Some(if tr { "Yetkisiz gelen bağlantıları engelle" } else { "Block incoming unauthorized connections" }), self.store.firewall_enabled, "net_fw", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 138, cw, y0, y1, pal);
        let vpn_s = match (self.store.vpn_connected, tr) {
            (true, false) => "Connected",
            (true, true) => "Bağlı",
            (false, false) => "Disconnected",
            (false, true) => "Bağlı Değil",
        };
        self.draw_toggle_row(fb, text, cx, cy + 138, cw, 46, "VPN", Some(vpn_s), self.store.vpn_connected, "net_vpn", y0, y1, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bluetooth_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette, tr: bool) {
        Self::draw_card(fb, cx, cy, cw, 52, y0, y1, pal);
        let sub = if self.store.bluetooth_enabled {
            if tr {
                format!("“{}” olarak keşfedilebilir", self.store.device_name)
            } else {
                format!("Discoverable as “{}”", self.store.device_name)
            }
        } else if tr {
            String::from("Kapalı")
        } else {
            String::from("Off")
        };
        self.draw_toggle_row(fb, text, cx, cy, cw, 52, "Bluetooth", Some(&sub), self.store.bluetooth_enabled, "bluetooth", y0, y1, pal);
        if !self.store.bluetooth_enabled {
            return;
        }
        let paired: Vec<_> = self.store.bt_devices.iter().filter(|d| d.paired).collect();
        let y2 = cy + 78;
        text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, y2 - 20, if tr { "Aygıtlarım" } else { "My Devices" }, pal.ink_secondary, 235);
        Self::draw_card(fb, cx, y2, cw, (paired.len() as i32) * 52, y0, y1, pal);
        for (i, d) in paired.iter().enumerate() {
            let ry = y2 + (i as i32) * 52;
            if i > 0 {
                Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
            }
            text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, ry + 10, cx + cw - 114, &d.name, pal.ink_primary, 252);
            let sub = if d.connected {
                if tr {
                    format!("Bağlı  ·  Pil %{}", d.battery_pct)
                } else {
                    format!("Connected  ·  Battery {}%", d.battery_pct)
                }
            } else if tr {
                String::from("Bağlı Değil")
            } else {
                String::from("Not Connected")
            };
            text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, ry + 28, cx + cw - 114, &sub, if d.connected { pal.status_green } else { pal.ink_secondary }, 235);
            let btn_lbl = match (d.connected, tr) {
                (true, false) => "Disconnect",
                (true, true) => "Kes",
                (false, false) => "Connect",
                (false, true) => "Bağlan",
            };
            Self::draw_pill_btn(fb, text, cx + cw - 104, ry + 13, 88, 26, btn_lbl, false, y0, y1, pal);
        }
    }

    // =========================================================================
    // 4. GENERAL + SUBPAGES
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_general_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette, tr: bool) {
        match self.subpage {
            SettingsSubpage::GeneralAbout => {
                Self::draw_card(fb, cx, cy, cw, 276, y0, y1, pal);
                let rows = [
                    (if tr { "Aygıt Adı" } else { "Name" }, self.store.device_name.as_str()),
                    (if tr { "İS Yapısı" } else { "OS Build" }, "Ammqr OS 1.0.0"),
                    (if tr { "Çekirdek" } else { "Kernel" }, "0-Unsafe Framekernel · Dual-Arch"),
                    (if tr { "Bellek" } else { "Memory" }, "68 MiB Active / 16 GiB"),
                    (if tr { "Grafik" } else { "Graphics" }, "Prism Compositor · Wayland"),
                    (if tr { "Depolama" } else { "Storage" }, "256 GB AQFS v3 Encrypted"),
                ];
                for (i, (k, v)) in rows.iter().enumerate() {
                    let ry = cy + (i as i32) * 46;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                    }
                    let kw = text.measure(FontKind::SansMedium, 13, k);
                    text.draw(fb, FontKind::SansMedium, 13, cx + 16, ry + 15, k, pal.ink_primary, 252);
                    let vw = text.measure(FontKind::SansRegular, 12, v);
                    let vx = (cx + cw - 16 - vw).max(cx + 26 + kw);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, vx, ry + 16, cx + cw - 16, v, pal.ink_secondary, 238);
                }
            }
            SettingsSubpage::GeneralStorage => {
                let narrow_leg = cw < 460;
                let c1_h = if narrow_leg { 156 } else { 136 };
                Self::draw_card(fb, cx, cy, cw, c1_h, y0, y1, pal);
                let avail = self.store.storage_available_gb();
                let u_lbl = if tr {
                    format!("{} GB toplamdan {avail} GB boş", self.store.storage_total_gb)
                } else {
                    format!("{avail} GB available of {} GB", self.store.storage_total_gb)
                };
                let uw = text.measure(FontKind::SansRegular, 12, &u_lbl);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, cx + 16, cy + 16, cx + cw - 24 - uw, "Ammqr HD", pal.ink_primary, 255);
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
                    (if tr { "Uygulama" } else { "Apps" }, self.store.storage_apps_gb, pal.accent),
                    (if tr { "Belge" } else { "Docs" }, self.store.storage_docs_gb, pal.status_green),
                    (if tr { "Sistem" } else { "System" }, self.store.storage_system_gb, pal.ink_secondary),
                    (if tr { "Boş" } else { "Free" }, avail, pal.ink_tertiary),
                ];
                for (i, (lbl, gb, col)) in legend.iter().enumerate() {
                    let (lx, ly_leg, cell_w) = if narrow_leg {
                        let col_i = (i % 2) as i32;
                        let row_i = (i / 2) as i32;
                        (bx + col_i * (bw / 2), by + 32 + row_i * 22, bw / 2 - 6)
                    } else {
                        (bx + (i as i32) * (bw / 4), by + 33, bw / 4 - 4)
                    };
                    if ly_leg + 7 >= y0 + 5 && ly_leg + 7 <= y1 - 5 {
                        fill_aa_circle_y_clip(fb, (lx + 5) as f32, (ly_leg + 7) as f32, 4.0, *col, 252, y0, y1);
                    }
                    let t = format!("{lbl} ({gb} GB)");
                    text.draw_clipped(fb, FontKind::SansRegular, 11, lx + 14, ly_leg, lx + cell_w, &t, pal.ink_secondary, 238);
                }

                let y2 = cy + c1_h + 16;
                Self::draw_card(fb, cx, y2, cw, 112, y0, y1, pal);
                self.draw_toggle_row(
                    fb,
                    text,
                    cx,
                    y2,
                    cw,
                    54,
                    if tr { "Çöp Kutusunu Otomatik Boşalt" } else { "Empty Trash Automatically" },
                    Some(if tr { "30 günden eski Çöp Kutusu öğelerini kaldır" } else { "Remove Trash items older than 30 days" }),
                    self.store.auto_empty_trash_30d,
                    "storage_trash",
                    y0,
                    y1,
                    pal,
                );
                Self::draw_divider(fb, cx, y2 + 54, cw, y0, y1, pal);
                text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, y2 + 64, cx + cw - 142, if tr { "Depolamayı En İyile" } else { "Optimize Storage" }, pal.ink_primary, 252);
                let opt_sub = if tr {
                    format!("Anlık görüntülerde {} MB tekilleştirildi", self.store.storage_dedupe_saved_mb)
                } else {
                    format!("Deduplicated {} MB across snapshots", self.store.storage_dedupe_saved_mb)
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y2 + 84, cx + cw - 142, &opt_sub, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 134, y2 + 69, 118, 28, if tr { "Şimdi En İyile" } else { "Optimize Now" }, false, y0, y1, pal);
            }
            SettingsSubpage::GeneralLanguage => {
                Self::draw_card(fb, cx, cy, cw, 92, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, cy, cw, 46, if tr { "Tercih Edilen Dil" } else { "Preferred Language" }, None, Some(self.store.language_label()), "lang", y0, y1, pal);
                Self::draw_divider(fb, cx, cy + 46, cw, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, if tr { "Bölge" } else { "Region" }, None, Some(self.store.region_label()), "region", y0, y1, pal);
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
                self.draw_nav_row(fb, text, cx, cy, cw, 46, if tr { "Varsayılan Web Tarayıcısı" } else { "Default Web Browser" }, None, Some(&self.store.default_browser), "def_apps", y0, y1, pal);
                Self::draw_divider(fb, cx, cy + 46, cw, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, if tr { "Varsayılan Terminal" } else { "Default Terminal" }, None, Some("ShellX (aqsh)"), "def_term", y0, y1, pal);
            }
            SettingsSubpage::GeneralRecovery => {
                Self::draw_card(fb, cx, cy, cw, 124, y0, y1, pal);
                text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, cy + 14, cx + cw - 162, if tr { "Sistem Şablonu" } else { "System Blueprint" }, pal.ink_primary, 252);
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, cy + 34, cx + cw - 162, if tr { "Doğrulanmış yerleşik uygulamaları geri yükle" } else { "Restore verified built-in apps & config" }, pal.ink_secondary, 232);
                let bp_lbl = match (self.blueprint_restored, tr) {
                    (true, false) => "Restored OK",
                    (true, true) => "Yüklendi",
                    (false, false) => "Restore Blueprint",
                    (false, true) => "Şablonu Yükle",
                };
                Self::draw_pill_btn(fb, text, cx + cw - 154, cy + 17, 138, 28, bp_lbl, false, y0, y1, pal);
                Self::draw_divider(fb, cx, cy + 62, cw, y0, y1, pal);
                text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, cy + 76, cx + cw - 162, if tr { "AQFS v3 Anlık Görüntüler" } else { "AQFS v3 Snapshots" }, pal.ink_primary, 252);
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, cy + 96, cx + cw - 162, if tr { "Atomik CoW anlık görüntü bütünlüğünü doğrula" } else { "Verify atomic copy-on-write snapshot integrity" }, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 154, cy + 79, 138, 28, if tr { "Görüntü Doğrula" } else { "Verify Snapshot" }, true, y0, y1, pal);
            }
            _ => {
                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy, if tr { "Sistem Özeti" } else { "System Overview" }, pal.ink_secondary, 235);
                let y1_card = cy + 20;
                Self::draw_card(fb, cx, y1_card, cw, 198, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, y1_card, cw, 52, if tr { "Bu Aygıt Hakkında" } else { "About This Device" }, Some("Ammqr OS 1.0.0 · 0-Unsafe Framekernel"), Some(&self.store.device_name), "about", y0, y1, pal);
                Self::draw_divider(fb, cx, y1_card + 52, cw, y0, y1, pal);
                // Storage mini bar row (`52..138`)
                text.draw(fb, FontKind::SansMedium, 13, cx + 16, y1_card + 62, if tr { "Depolama" } else { "Storage" }, pal.ink_primary, 252);
                let free = self.store.storage_available_gb();
                let st_sub = if tr {
                    format!("{} GB toplamdan {free} GB boş", self.store.storage_total_gb)
                } else {
                    format!("{free} GB free of {} GB", self.store.storage_total_gb)
                };
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, y1_card + 81, &st_sub, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 138, y1_card + 66, 108, 26, if tr { "En İyile" } else { "Optimize" }, false, y0, y1, pal);
                let bw = cw - 32;
                let tot = self.store.storage_total_gb.max(1) as i32;
                let used = (self.store.storage_apps_gb + self.store.storage_docs_gb + self.store.storage_system_gb) as i32;
                fill_rounded_rect_y_clip(fb, cx + 16, y1_card + 110, bw, 10, 5.0, pal.control_track, 255, y0, y1);
                fill_rounded_rect_y_clip(fb, cx + 16, y1_card + 110, (used * bw / tot).max(24), 10, 5.0, pal.accent, 255, y0, y1);
                Self::draw_divider(fb, cx, y1_card + 138, cw, y0, y1, pal);
                self.draw_nav_row(
                    fb,
                    text,
                    cx,
                    y1_card + 138,
                    cw,
                    60,
                    if tr { "Anlık Görüntüler & Kurtarma" } else { "Snapshots & Recovery" },
                    Some(if tr { "AQFS v3 CoW geri alma & Sistem Şablonu" } else { "AQFS v3 CoW rollback & Blueprint" }),
                    None,
                    "recovery",
                    y0,
                    y1,
                    pal,
                );

                let y2 = y1_card + 214;
                Self::draw_card(fb, cx, y2, cw, 184, y0, y1, pal);
                let enabled_cnt = if tr {
                    format!("{} etkin", self.store.startup_items.iter().filter(|x| x.1).count())
                } else {
                    format!("{} enabled", self.store.startup_items.iter().filter(|x| x.1).count())
                };
                let rows: [(&str, &str, &str); 4] = [
                    (if tr { "Dil & Bölge" } else { "Language & Region" }, self.store.language_label(), "lang"),
                    (if tr { "Başlangıç Öğeleri" } else { "Startup Items" }, enabled_cnt.as_str(), "startup"),
                    (if tr { "Varsayılan Uygulamalar" } else { "Default Apps" }, self.store.default_browser.as_str(), "def_apps"),
                    (if tr { "Kurulum Stüdyosunu Aç" } else { "Run Setup Studio" }, if tr { "Kişiselleştir" } else { "Make It Yours" }, "setup_studio"),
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
        tr: bool,
    ) {
        Self::draw_card(fb, cx, cy, cw, 150, y0, y1, pal);
        let hint = if tr { "Konumlandırmak için Ekran 2'yi sürükleyin" } else { "Drag Display 2 to reposition" };
        let hint_w = text.measure(FontKind::SansRegular, 11, hint);
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, cx + 16, cy + 12, cx + cw - 24 - hint_w, if tr { "Yerleşim" } else { "Arrangement" }, pal.ink_primary, 252);
        text.draw_clipped(fb, FontKind::SansRegular, 11, (cx + cw - 16 - hint_w).max(cx + 110), cy + 12, cx + cw - 16, hint, pal.ink_secondary, 225);

        let m1_x = cx + cw / 2 - 126;
        let m1_y = cy + 36;
        fill_rounded_rect_y_clip(fb, m1_x + 48, m1_y + 78, 28, 12, 3.0, pal.ink_tertiary, 210, y0, y1);
        fill_rounded_rect_y_clip(fb, m1_x + 36, m1_y + 88, 52, 6, 3.0, pal.ink_secondary, 225, y0, y1);
        // Primary Display 1: crisp full-contrast `pal.accent` body with subtle top specular gloss
        fill_rounded_rect_y_clip(fb, m1_x, m1_y, 124, 80, 9.0, pal.accent, 252, y0, y1);
        draw_rounded_border_y_clip(fb, m1_x, m1_y, 124, 80, 9.0, 0xFFFFFF, 72, y0, y1);
        fill_rounded_rect_y_clip(fb, m1_x + 4, m1_y + 4, 116, 12, 5.0, 0xFFFFFF, 26, y0, y1);
        let n1w = text.measure(FontKind::SansSemiBold, 20, "1");
        text.draw(fb, FontKind::SansSemiBold, 20, m1_x + (124 - n1w) / 2, m1_y + 22, "1", pal.ink_on_accent, 255);
        let s1_lbl = "2560 × 1440";
        let s1w = text.measure(FontKind::SansMedium, 10, s1_lbl);
        text.draw_clipped(fb, FontKind::SansMedium, 10, m1_x + (124 - s1w) / 2, m1_y + 52, m1_x + 120, s1_lbl, pal.ink_on_accent, 242);

        let m2_x = (m1_x + self.store.secondary_monitor_dx).clamp(cx + 24, cx + cw - 128);
        let m2_y = (m1_y + 12 + self.store.secondary_monitor_dy).clamp(cy + 34, cy + 78);
        fill_rounded_rect_y_clip(fb, m2_x, m2_y, 108, 66, 9.0, pal.card_elevated, 252, y0, y1);
        draw_rounded_border_y_clip(
            fb,
            m2_x,
            m2_y,
            108,
            66,
            9.0,
            if self.dragging_monitor { pal.accent } else { pal.card_border },
            if self.dragging_monitor { 240 } else { pal.card_border_alpha.max(130) },
            y0,
            y1,
        );
        let n2w = text.measure(FontKind::SansSemiBold, 18, "2");
        text.draw(fb, FontKind::SansSemiBold, 18, m2_x + (108 - n2w) / 2, m2_y + 14, "2", pal.ink_primary, 255);
        let s2w = text.measure(FontKind::SansRegular, 10, "Studio 4K");
        text.draw(fb, FontKind::SansRegular, 10, m2_x + (108 - s2w) / 2, m2_y + 40, "Studio 4K", pal.ink_secondary, 235);

        let y2 = cy + 164;
        Self::draw_card(fb, cx, y2, cw, 286, y0, y1, pal);
        self.draw_row_highlight(fb, "display_scale", cx, y2, cw, 122, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, y2 + 12, if tr { "Ölçekleme" } else { "Scaling" }, pal.ink_primary, 252);
        let scales = if tr {
            ["Büyük Metin", "Varsayılan", "Daha Fazla Alan"]
        } else {
            ["Larger Text", "Default", "More Space"]
        };
        let sw = (cw - 32 - 24) / 3;
        for (i, lbl) in scales.iter().enumerate() {
            let sx = cx + 16 + (i as i32) * (sw + 12);
            let sy = y2 + 36;
            let sel = self.store.display_scale_idx == i;
            let mx = sx + (sw - 96) / 2;
            fill_rounded_rect_y_clip(fb, mx, sy, 96, 54, 8.0, if sel { pal.pill_active_bg } else { pal.input_bg }, 255, y0, y1);
            draw_rounded_border_y_clip(fb, mx, sy, 96, 54, 8.0, if sel { pal.accent } else { pal.card_border }, if sel { 245 } else { pal.card_border_alpha }, y0, y1);
            // Miniature OS window preview inside each Scaling thumbnail (visibly scales UI density!)
            let (win_x, win_y, win_w, win_h, sb_w, bar_h) = match i {
                0 => (mx + 6, sy + 7, 84, 40, 22, 6),   // Larger Text: big window, large blocks
                1 => (mx + 10, sy + 9, 76, 36, 18, 4),  // Default: balanced proportions
                _ => (mx + 14, sy + 11, 68, 32, 14, 3), // More Space: compact window, dense lines
            };
            fill_rounded_rect_y_clip(fb, win_x, win_y, win_w, win_h, 4.5, pal.card_bg, 245, y0, y1);
            draw_rounded_border_y_clip(fb, win_x, win_y, win_w, win_h, 4.5, pal.card_border, 150, y0, y1);
            fill_rounded_rect_y_clip(fb, win_x + 1, win_y + 1, sb_w, win_h - 2, 3.5, pal.pill_bg, 235, y0, y1);
            // Tiny traffic lights
            fill_aa_circle_y_clip(fb, (win_x + 5) as f32, (win_y + 5) as f32, 1.5, 0xFF5F56, 240, y0, y1);
            fill_aa_circle_y_clip(fb, (win_x + 9) as f32, (win_y + 5) as f32, 1.5, 0xFFBD2E, 240, y0, y1);
            fill_aa_circle_y_clip(fb, (win_x + 13) as f32, (win_y + 5) as f32, 1.5, 0x27C93F, 240, y0, y1);
            // Scaled headline & body lines inside mini window
            let bx = win_x + sb_w + 5;
            let bw_in = (win_w - sb_w - 10).max(16);
            fill_rounded_rect_y_clip(fb, bx, win_y + 6, (bw_in * 7) / 10, bar_h, 1.5, if sel { pal.accent } else { pal.ink_secondary }, 240, y0, y1);
            fill_rounded_rect_y_clip(fb, bx, win_y + 6 + bar_h + 4, bw_in, (bar_h - 1).max(2), 1.0, pal.ink_tertiary, 195, y0, y1);
            fill_rounded_rect_y_clip(fb, bx, win_y + 6 + bar_h * 2 + 7, (bw_in * 4) / 5, (bar_h - 1).max(2), 1.0, pal.ink_tertiary, 165, y0, y1);
            if i == 2 {
                fill_rounded_rect_y_clip(fb, bx, win_y + 6 + bar_h * 3 + 10, (bw_in * 3) / 5, 2, 1.0, pal.ink_tertiary, 145, y0, y1);
            }
            let lw = text.measure(FontKind::SansMedium, 11, lbl);
            text.draw(fb, if sel { FontKind::SansSemiBold } else { FontKind::SansRegular }, 11, sx + (sw - lw) / 2, sy + 60, lbl, if sel { pal.ink_primary } else { pal.ink_secondary }, 248);
        }

        // Refresh Rate (`122..172`)
        Self::draw_divider(fb, cx, y2 + 122, cw, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, y2 + 139, if tr { "Yenileme Hızı" } else { "Refresh Rate" }, pal.ink_primary, 252);
        let rate_sel = match self.store.refresh_rate_hz {
            60 => 0,
            120 => 1,
            _ => 2,
        };
        Self::draw_segmented(fb, text, cx + cw - 204, y2 + 132, 188, 30, &["60 Hz", "120 Hz", "144 Hz"], rate_sel, y0, y1, pal);

        // Live Display Brightness Slider (`172..234`)
        Self::draw_divider(fb, cx, y2 + 172, cw, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, y2 + 182, if tr { "Parlaklık" } else { "Brightness" }, pal.ink_primary, 252);
        let br_lbl = format!("{}%", design.brightness_pct);
        let bw = text.measure(FontKind::SansSemiBold, 12, &br_lbl);
        text.draw(fb, FontKind::SansSemiBold, 12, cx + cw - 16 - bw, y2 + 182, &br_lbl, pal.accent, 252);
        let br_pct = (design.brightness_pct.saturating_sub(45) as f32) / 55.0;
        Self::draw_slider(fb, cx + 16, y2 + 206, cw - 32, br_pct, y0, y1, pal);

        // Night Warmth (`234..286`)
        Self::draw_divider(fb, cx, y2 + 234, cw, y0, y1, pal);
        self.draw_toggle_row(
            fb,
            text,
            cx,
            y2 + 234,
            cw,
            52,
            if tr { "Gece Sıcaklığı" } else { "Night Warmth" },
            Some(if tr { "Akşam göz konforu için sıcak kehribar ekran tonları" } else { "Warmer amber display colors for evening comfort" }),
            design.night_warmth,
            "night",
            y0,
            y1,
            pal,
        );

        if self.store.revert_countdown_secs > 0 {
            let by = y2 + 298;
            fill_rounded_rect_y_clip(fb, cx, by, cw, 48, 10.0, pal.pill_active_bg, 252, y0, y1);
            draw_rounded_border_y_clip(fb, cx, by, cw, 48, 10.0, pal.accent, 200, y0, y1);
            let msg = if tr {
                format!("Bu ölçek korunsun mu? {} sn içinde geri alınıyor...", self.store.revert_countdown_secs)
            } else {
                format!("Keep this display scale? Reverting in {}s...", self.store.revert_countdown_secs)
            };
            text.draw_clipped(fb, FontKind::SansMedium, 12, cx + 16, by + 16, cx + cw - 186, &msg, pal.ink_primary, 252);
            Self::draw_pill_btn(fb, text, cx + cw - 178, by + 11, 72, 26, if tr { "Geri Al" } else { "Revert" }, false, y0, y1, pal);
            Self::draw_pill_btn(fb, text, cx + cw - 98, by + 11, 82, 26, if tr { "Koru" } else { "Keep" }, true, y0, y1, pal);
        }
    }

    // =========================================================================
    // 6. SOUND, KEYBOARD & POWER
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_sound_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette, tr: bool) {
        Self::draw_card(fb, cx, cy, cw, 224, y0, y1, pal);
        self.draw_row_highlight(fb, "sound", cx, cy, cw, 64, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 12, if tr { "Çıkış Ses Düzeyi" } else { "Output Volume" }, pal.ink_primary, 252);
        let vl = format!("{}%", self.store.output_volume);
        let vw = text.measure(FontKind::SansSemiBold, 12, &vl);
        text.draw(fb, FontKind::SansSemiBold, 12, cx + cw - 16 - vw, cy + 12, &vl, pal.accent, 252);
        Self::draw_slider(fb, cx + 16, cy + 36, cw - 32, (self.store.output_volume as f32) / 100.0, y0, y1, pal);

        Self::draw_divider(fb, cx, cy + 64, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 64, cw, 46, if tr { "Çıkış Aygıtı" } else { "Output Device" }, None, Some(self.store.output_device_label()), "out_dev", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 110, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 110, cw, 46, if tr { "Giriş Aygıtı" } else { "Input Device" }, None, Some(self.store.input_device_label()), "in_dev", y0, y1, pal);

        Self::draw_divider(fb, cx, cy + 156, cw, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 166, if tr { "Giriş Seviyesi" } else { "Input Level" }, pal.ink_primary, 250);
        let segs = 16;
        let lit = ((self.store.mic_level_pct as usize) * segs) / 100;
        let mx = cx + cw - 16 - segs as i32 * 10;
        for i in 0..segs {
            let col = if i < lit { pal.accent } else { pal.control_track };
            fill_rounded_rect_y_clip(fb, mx + (i as i32) * 10, cy + 170, 6, 10, 2.0, col, 248, y0, y1);
        }
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, cy + 188, mx - 10, if tr { "Canlı mikrofon sinyali" } else { "Live microphone signal" }, pal.ink_secondary, 225);

        let y2 = cy + 238;
        Self::draw_card(fb, cx, y2, cw, 48, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2, cw, 48, if tr { "Arayüz ses efektlerini çal" } else { "Play user interface sound effects" }, None, self.store.ui_sound_effects, "ui_sfx", y0, y1, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_keyboard_mouse_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette, design: &UiDesignConfig, tr: bool) {
        if self.subpage == SettingsSubpage::KeyboardShortcuts {
            let items = if tr {
                [
                    ("Genel Arama (Pulse)", "Ctrl + Space"),
                    ("Pencere Değiştirici (Mission Control)", "Alt + Tab"),
                    ("Geliştirici Araçları (Atlas DevTools)", "F12"),
                    ("Adres / Arama Odağı (Atlas / Terminal / Files)", "Ctrl + L"),
                    ("Yeni Sekme (Atlas / Dosyalar / Terminal)", "Ctrl + T"),
                    ("Sekmeyi / Pencereyi Kapat", "Ctrl + W"),
                    ("Sayfa / Dosya İçi Bul", "Ctrl + F"),
                    ("Etkin Dosyayı Kaydet (Kod)", "Ctrl + S"),
                    ("Geri Al / Yinele", "Ctrl + Z / Y"),
                    ("Çift Bölme Görünümü (Dosyalar)", "Ctrl + D"),
                    ("Pencere Yasla / Tam Ekran", "Alt + Oklar"),
                    ("Klavye Düzeni Değiştir", "Alt + Shift"),
                ]
            } else {
                [
                    ("Global Search (Pulse)", "Ctrl + Space"),
                    ("Window Switcher (Mission Control)", "Alt + Tab"),
                    ("Atlas Developer Tools & Network", "F12"),
                    ("Focus Address / Clear / Search", "Ctrl + L"),
                    ("New Tab (Atlas / Files / Terminal)", "Ctrl + T"),
                    ("Close Active Tab / Window", "Ctrl + W"),
                    ("Find in Page / File", "Ctrl + F"),
                    ("Save Active Document (Code)", "Ctrl + S"),
                    ("Undo / Redo", "Ctrl + Z / Y"),
                    ("Split View Dual Pane (Files)", "Ctrl + D"),
                    ("Snap / Maximize Window", "Alt + Arrows"),
                    ("Switch Keyboard Layout", "Alt + Shift"),
                ]
            };
            Self::draw_card(fb, cx, cy, cw, (items.len() as i32) * 44, y0, y1, pal);
            for (i, (lbl, keys)) in items.iter().enumerate() {
                let ry = cy + (i as i32) * 44;
                if i > 0 {
                    Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                }
                let kw = text.measure(FontKind::MonoRegular, 11, keys) + 18;
                text.draw_clipped(fb, FontKind::SansMedium, 12, cx + 16, ry + 14, cx + cw - 24 - kw, lbl, pal.ink_primary, 250);
                fill_rounded_rect_y_clip(fb, cx + cw - 16 - kw, ry + 10, kw, 24, 6.0, pal.pill_bg, 250, y0, y1);
                draw_rounded_border_y_clip(fb, cx + cw - 16 - kw, ry + 10, kw, 24, 6.0, pal.card_border, pal.card_border_alpha, y0, y1);
                text.draw(fb, FontKind::MonoRegular, 11, cx + cw - 16 - kw + 9, ry + 15, keys, pal.ink_primary, 242);
            }
            return;
        }

        Self::draw_card(fb, cx, cy, cw, 264, y0, y1, pal);
        text.draw(fb, FontKind::SansMedium, 13, cx + 16, cy + 12, if tr { "Tuş Yineleme Hızı" } else { "Key Repeat Rate" }, pal.ink_primary, 252);
        let kr_lbl = format!("{}/10", self.store.key_repeat_rate);
        let krw = text.measure(FontKind::SansSemiBold, 12, &kr_lbl);
        text.draw(fb, FontKind::SansSemiBold, 12, cx + cw - 16 - krw, cy + 12, &kr_lbl, pal.accent, 252);
        let kr_pct = (self.store.key_repeat_rate.saturating_sub(1) as f32) / 9.0;
        Self::draw_slider(fb, cx + 16, cy + 34, cw - 32, kr_pct, y0, y1, pal);
        let slow_l = if tr { "Yavaş" } else { "Slow" };
        let fast_l = if tr { "Hızlı" } else { "Fast" };
        text.draw(fb, FontKind::SansRegular, 10, cx + 16, cy + 58, slow_l, pal.ink_tertiary, 225);
        let fw = text.measure(FontKind::SansRegular, 10, fast_l);
        text.draw(fb, FontKind::SansRegular, 10, cx + cw - 16 - fw, cy + 58, fast_l, pal.ink_tertiary, 225);

        Self::draw_divider(fb, cx, cy + 78, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 78, cw, 46, if tr { "Klavye Düzeni" } else { "Keyboard Layout" }, None, Some(self.store.keyboard_layout_label()), "kbd_layout", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 124, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, cy + 124, cw, 46, if tr { "Doğal Kaydırma" } else { "Natural Scrolling" }, None, self.store.natural_scrolling, "nat_scroll", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 170, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, cy + 170, cw, 46, if tr { "Dokunarak Tıklama" } else { "Tap to Click" }, None, self.store.tap_to_click, "tap_click", y0, y1, pal);
        Self::draw_divider(fb, cx, cy + 216, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, cy + 216, cw, 48, if tr { "Klavye Kısayolları" } else { "Keyboard Shortcuts" }, None, Some(if tr { "12 kısayol" } else { "12 shortcuts" }), "shortcuts", y0, y1, pal);

        // Accessibility Card (`Reduced Motion` + `High Contrast Borders` + Live ARIA Status!)
        let ay = cy + 286;
        text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, ay - 16, if tr { "ERİŞİLEBİLİRLİK" } else { "ACCESSIBILITY" }, pal.ink_tertiary, 225);
        Self::draw_card(fb, cx, ay, cw, 92, y0, y1, pal);
        self.draw_toggle_row(
            fb,
            text,
            cx,
            ay,
            cw,
            46,
            if tr { "Hareketi Azalt (Reduced Motion)" } else { "Reduce Motion" },
            Some(if tr { "Pencere, Dock ve Mission Control geçişlerini anlık yapar" } else { "Disables spring window, Dock & Mission Control animations" }),
            design.reduced_motion,
            "reduced_motion",
            y0,
            y1,
            pal,
        );
        Self::draw_divider(fb, cx, ay + 46, cw, y0, y1, pal);
        self.draw_toggle_row(
            fb,
            text,
            cx,
            ay + 46,
            cw,
            46,
            if tr { "Yüksek Kontrast Kenarlıklar (WCAG)" } else { "High Contrast Borders (WCAG)" },
            Some(if tr { "Tüm cam yüzeylerde yüksek kontrastlı sınırlar ve ARIA bildirimleri" } else { "Stronger glass borders & live ARIA screen-reader announcements" }),
            design.high_contrast,
            "a11y_hc",
            y0,
            y1,
            pal,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_power_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, y0: i32, y1: i32, pal: &ThemePalette, tr: bool) {
        Self::draw_card(fb, cx, cy, cw, 134, y0, y1, pal);
        self.draw_row_highlight(fb, "power", cx, cy, cw, 134, y0, y1, pal);
        let pct_txt = format!("{}%", self.store.battery_pct);
        let pct_w = text.measure(FontKind::SansSemiBold, 22, &pct_txt);
        text.draw(fb, FontKind::SansSemiBold, 22, cx + 16, cy + 12, &pct_txt, pal.ink_primary, 255);
        text.draw_clipped(
            fb,
            FontKind::SansRegular,
            12,
            cx + 16 + pct_w + 12,
            cy + 19,
            cx + cw - 16,
            if tr { "Pil  ·  Tahmini 9 sa 40 dk kaldı" } else { "Battery  ·  Estimated 9h 40m remaining" },
            pal.ink_secondary,
            232,
        );

        // Accurate Left-to-Right 12-Cell Charge Meter (`88%` lights 11 of 12 green cells!)
        let gx = cx + 16;
        let gw = cw - 32;
        let segs = 12usize;
        let lit = ((self.store.battery_pct as usize * segs) + 50) / 100;
        let gap = 5;
        let cell_w = (gw - gap * (segs as i32 - 1)) / (segs as i32);
        let bar_y = cy + 50;
        for i in 0..segs {
            let bx = gx + (i as i32) * (cell_w + gap);
            let active = i < lit;
            let col = if active { pal.status_green } else { pal.control_track };
            fill_rounded_rect_y_clip(fb, bx, bar_y, cell_w.max(10), 22, 5.0, col, if active { 248 } else { 210 }, y0, y1);
            if active && bar_y + 1 >= y0 && bar_y + 1 < y1 {
                fill_rect_alpha(fb, bx + 4, bar_y + 1, (cell_w - 8).max(4), 1, 0xFFFFFF, 65);
            }
        }
        // Subtle 12-hour battery discharge history mini-chart below charge meter
        let hy = cy + 84;
        let hh = 26;
        let h_col_w = gw / 12;
        for (i, &val) in self.store.battery_history.iter().enumerate() {
            let bh = ((val as i32) * hh / 100).clamp(4, hh);
            let bx = gx + (i as i32) * h_col_w + 2;
            let by = hy + hh - bh;
            let col = if i == 11 { pal.status_green } else { pal.accent };
            fill_rounded_rect_y_clip(fb, bx, by, (h_col_w - 6).max(6), bh, 3.0, col, if i == 11 { 235 } else { 115 }, y0, y1);
        }
        text.draw(fb, FontKind::SansRegular, 10, gx, cy + 114, if tr { "Son 12 saat" } else { "Last 12 hours" }, pal.ink_tertiary, 225);
        let now_l = if tr { "Şimdi" } else { "Now" };
        let nw = text.measure(FontKind::SansRegular, 10, now_l);
        text.draw(fb, FontKind::SansRegular, 10, gx + gw - nw, cy + 114, now_l, pal.ink_tertiary, 225);

        let y2 = cy + 148;
        Self::draw_card(fb, cx, y2, cw, 146, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2, cw, 48, if tr { "Düşük Güç Modu" } else { "Low Power Mode" }, Some(if tr { "Pil ömrünü uzatmak için enerji kullanımını azalt" } else { "Reduce energy usage to extend battery life" }), self.store.low_power_mode, "low_pwr", y0, y1, pal);
        Self::draw_divider(fb, cx, y2 + 48, cw, y0, y1, pal);
        self.draw_nav_row(fb, text, cx, y2 + 48, cw, 48, if tr { "Ekranı şu süreden sonra kapat" } else { "Turn display off after" }, None, Some(self.store.display_sleep_label()), "disp_sleep", y0, y1, pal);
        Self::draw_divider(fb, cx, y2 + 96, cw, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2 + 96, cw, 50, if tr { "Şarjı %80 ile Sınırla" } else { "Limit Charge to 80%" }, Some(if tr { "Masaüstü gücünde uzun vadeli pil sağlığını koru" } else { "Preserve long-term battery health on desktop power" }), self.store.limit_charge_80, "limit_80", y0, y1, pal);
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
        let tr = ctx.locale == 1;
        match self.subpage {
            SettingsSubpage::PrivacySshKeys => {
                let btn_w = if cw < 430 { 90 } else { 108 };
                let b2_x = cx + cw - 16 - btn_w;
                let b1_x = b2_x - 8 - btn_w;
                Self::draw_card(fb, cx, cy, cw, 240, y0, y1, pal);
                self.draw_row_highlight(fb, "ssh_keys", cx, cy, cw, 62, y0, y1, pal);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, cx + 16, cy + 14, b1_x - 8, if tr { "Sistem Anahtar Zinciri SSH Anahtarları" } else { "System Keychain SSH Keys" }, pal.ink_primary, 252);
                let sub = if tr {
                    format!("ssh-agent içinde {} Ed25519 anahtar yüklü", ctx.ssh_keys.len())
                } else {
                    format!("{} Ed25519 key(s) loaded in ssh-agent", ctx.ssh_keys.len())
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, cy + 33, b1_x - 8, &sub, pal.ink_secondary, 232);
                Self::draw_pill_btn(fb, text, b1_x, cy + 16, btn_w, 28, if tr { "Yeni Anahtar" } else if cw < 430 { "New Key" } else { "Generate Key" }, true, y0, y1, pal);
                Self::draw_pill_btn(fb, text, b2_x, cy + 16, btn_w, 28, if tr { "Kopyala" } else if cw < 430 { "Copy Key" } else { "Copy Public" }, false, y0, y1, pal);

                Self::draw_divider(fb, cx, cy + 62, cw, y0, y1, pal);
                for (i, (name, fp, _pub)) in ctx.ssh_keys.iter().take(3).enumerate() {
                    let ry = cy + 68 + (i as i32) * 54;
                    if i > 0 {
                        Self::draw_divider(fb, cx, ry, cw, y0, y1, pal);
                    }
                    text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, ry + 8, cx + cw - 20, name, pal.ink_primary, 250);
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 16, ry + 28, cx + cw - 20, fp, pal.ink_secondary, 230);
                }
            }
            SettingsSubpage::PrivacyAppPermissions => {
                Self::draw_card(fb, cx, cy, cw, 232, y0, y1, pal);
                text.draw(fb, FontKind::SansMedium, 12, cx + 16, cy + 12, if tr { "Uygulama Seçin" } else { "Select Application" }, pal.ink_secondary, 230);
                let count = self.store.app_permissions.len().max(1) as i32;
                let pill_gap = 8;
                let pill_w = ((cw - 32 - pill_gap * (count - 1)) / count).clamp(64, 86);
                let stride = pill_w + pill_gap;
                for (i, app) in self.store.app_permissions.iter().enumerate() {
                    let bx = cx + 16 + (i as i32) * stride;
                    let sel = self.selected_perm_app == i;
                    fill_rounded_rect_y_clip(fb, bx, cy + 34, pill_w, 28, 7.0, if sel { pal.accent } else { pal.pill_bg }, 248, y0, y1);
                    let lw = text.measure(FontKind::SansMedium, 12, &app.app_name);
                    text.draw_clipped(fb, FontKind::SansMedium, 12, bx + ((pill_w - lw) / 2).max(4), cy + 41, bx + pill_w - 4, &app.app_name, if sel { pal.ink_on_accent } else { pal.ink_primary }, 252);
                }
                if let Some(app) = self.store.app_permissions.get(self.selected_perm_app) {
                    Self::draw_divider(fb, cx, cy + 74, cw, y0, y1, pal);
                    self.draw_toggle_row(fb, text, cx, cy + 74, cw, 52, if tr { "Ağ Erişimi" } else { "Network Access" }, Some(if tr { "Giden internet ve yerel soketlere izin ver" } else { "Allow outbound internet and local sockets" }), app.network_access, "perm_net", y0, y1, pal);
                    Self::draw_divider(fb, cx, cy + 126, cw, y0, y1, pal);
                    self.draw_toggle_row(fb, text, cx, cy + 126, cw, 52, if tr { "Dosyalar & Klasörler" } else { "Files & Folders" }, Some(if tr { "Ev klasörünüzdeki belgeleri okuma ve yazma" } else { "Read and write documents in your home folder" }), app.files_and_folders, "perm_files", y0, y1, pal);
                    Self::draw_divider(fb, cx, cy + 178, cw, y0, y1, pal);
                    self.draw_toggle_row(fb, text, cx, cy + 178, cw, 52, if tr { "Kamera & Mikrofon" } else { "Camera & Microphone" }, Some(if tr { "Uygulama etkinken kayıt donanımına erişim" } else { "Access capture hardware when app is active" }), app.camera_and_mic, "perm_cam", y0, y1, pal);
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
                    if tr { "Açık Telemetri Havuzuna Katkıda Bulun" } else { "Contribute to Open Telemetry Pool" },
                    Some(match (self.telemetry.enabled, tr) {
                        (true, false) => "Active  ·  Anonymous blind token  ·  Published at ammqr.org/telemetry",
                        (true, true) => "Etkin  ·  Anonim kör belirteç  ·  ammqr.org/telemetry üzerinde açık",
                        (false, false) => "Off by default. Zero bytes leave this device unless you opt in.",
                        (false, true) => "Varsayılan olarak kapalı. Siz açmadıkça bu aygıttan sıfır bayt çıkar.",
                    }),
                    self.telemetry.enabled,
                    "telemetry_pool",
                    y0,
                    y1,
                    pal,
                );
                Self::draw_divider(fb, cx, cy + 62, cw, y0, y1, pal);
                let token_line = if tr {
                    format!("Kör Belirteç: {}  ·  Ammqr Hesabından Bağımsız", self.telemetry.blind_token)
                } else {
                    format!("Blind Token: {}  ·  Unlinked from Ammqr Account", self.telemetry.blind_token)
                };
                text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 16, cy + 80, cx + cw - 16, &token_line, pal.ink_secondary, 232);

                let y2 = cy + 130;
                Self::draw_card(fb, cx, y2, cw, 156, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y2, cw, 52, if tr { "Donanım Uyumluluk Profili" } else { "Hardware Compatibility Profile" }, Some(if tr { "CPU mimarisi, GPU kimliği ve yenileme hızı" } else { "CPU architecture, GPU PCI ID and refresh rate" }), self.telemetry.enabled && self.telemetry.hw_profile, "tlm_hw", y0, y1, pal);
                Self::draw_divider(fb, cx, y2 + 52, cw, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y2 + 52, cw, 52, if tr { "Çökme & Uyumluluk Raporları" } else { "Crash & Compatibility Reports" }, Some(if tr { "Yalnızca temizlenmiş hata kodları — yol ve IP yok" } else { "Scrubbed error codes only — paths & IPs stripped" }), self.telemetry.enabled && self.telemetry.crash_compat, "tlm_crash", y0, y1, pal);
                Self::draw_divider(fb, cx, y2 + 104, cw, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y2 + 104, cw, 52, if tr { "LeanCore Performans Ölçümleri" } else { "LeanCore Performance Metrics" }, Some(if tr { "Açılış süresi, boşta RAM kullanımı ve kare hızı" } else { "Boot time, idle RAM footprint and frame pacing" }), self.telemetry.enabled && self.telemetry.leancore_metrics, "tlm_perf", y0, y1, pal);

                let y3 = y2 + 172;
                Self::draw_card(fb, cx, y3, cw, 64, y0, y1, pal);
                let btn_w = ((cw - 44) / 2).min(200);
                let narrow_btn = btn_w < 176;
                let b1_l = if tr { "Veriyi İncele..." } else if narrow_btn { "Inspect Payload..." } else { "Inspect Outgoing Payload..." };
                let b2_l = if tr { "Veriyi Sil" } else if narrow_btn { "Delete Data" } else { "Delete Contributed Data" };
                Self::draw_pill_btn(fb, text, cx + 16, y3 + 17, btn_w, 30, b1_l, true, y0, y1, pal);
                Self::draw_pill_btn(fb, text, cx + cw - 16 - btn_w, y3 + 17, btn_w, 30, b2_l, false, y0, y1, pal);
            }
            _ => {
                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy, if tr { "Sistem Koruması" } else { "System Protection" }, pal.ink_secondary, 235);
                let y1_card = cy + 20;
                Self::draw_card(fb, cx, y1_card, cw, 162, y0, y1, pal);

                self.draw_toggle_row(fb, text, cx, y1_card, cw, 54, if tr { "Disk Şifreleme" } else { "Disk Encryption" }, Some(if tr { "AQFS v3 birimi şifrelenmiş durumda" } else { "AQFS v3 volume is encrypted" }), self.store.disk_encryption, "disk_enc", y0, y1, pal);
                Self::draw_divider(fb, cx, y1_card + 54, cw, y0, y1, pal);
                self.draw_toggle_row(fb, text, cx, y1_card + 54, cw, 54, if tr { "Güvenlik Duvarı" } else { "Firewall" }, Some(if tr { "Yetkisiz gelen bağlantıları engelle" } else { "Block unauthorized incoming connections" }), self.store.firewall_enabled, "firewall", y0, y1, pal);
                Self::draw_divider(fb, cx, y1_card + 108, cw, y0, y1, pal);
                let key_cnt = if tr {
                    format!("{} anahtar", ctx.ssh_keys.len())
                } else if ctx.ssh_keys.len() == 1 {
                    String::from("1 key")
                } else {
                    format!("{} keys", ctx.ssh_keys.len())
                };
                self.draw_nav_row(fb, text, cx, y1_card + 108, cw, 54, if tr { "SSH Anahtarları" } else { "SSH Keys" }, Some(if tr { "Anahtar Zincirindeki Ed25519 anahtarları yönet" } else { "Manage Ed25519 keys in Keychain" }), Some(&key_cnt), "ssh_keys", y0, y1, pal);

                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy + 196, if tr { "Uygulama İzinleri" } else { "App Permissions" }, pal.ink_secondary, 235);
                let y2 = cy + 216;
                Self::draw_card(fb, cx, y2, cw, 56, y0, y1, pal);
                self.draw_nav_row(fb, text, cx, y2, cw, 56, if tr { "Uygulama İzinleri" } else { "App Permissions" }, Some(if tr { "Ağ Erişimi · Dosyalar & Klasörler · Kamera & Mik" } else { "Network Access · Files & Folders · Camera & Mic" }), Some(if tr { "4 uygulama" } else { "4 apps" }), "app_permissions", y0, y1, pal);

                text.draw(fb, FontKind::SansSemiBold, 11, cx + 4, cy + 286, if tr { "Telemetri Havuzu" } else { "Telemetry Pool" }, pal.ink_secondary, 235);
                let y3 = cy + 306;
                Self::draw_card(fb, cx, y3, cw, 92, y0, y1, pal);
                self.draw_row_highlight(fb, "telemetry_pool", cx, y3, cw, 92, y0, y1, pal);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, cx + 16, y3 + 16, cx + cw - 72, if tr { "Analiz & Telemetri Havuzu" } else { "Analytics & Telemetry Pool" }, pal.ink_primary, 252);
                Self::draw_toggle(fb, cx + cw - 56, y3 + 15, self.telemetry.enabled, y0, y1, pal);
                let tlm_sub = match (self.telemetry.enabled, tr) {
                    (true, false) => "Opted in · Anonymous blind token · Zero PII",
                    (true, true) => "Açık · Anonim kör belirteç · Sıfır kişisel veri",
                    (false, false) => "100% Opt-in · 0 Bytes sent by default",
                    (false, true) => "%100 İsteğe bağlı · Varsayılan olarak 0 Bayt gönderilir",
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y3 + 58, cx + cw - 156, tlm_sub, pal.ink_secondary, 235);
                Self::draw_pill_btn(fb, text, cx + cw - 144, y3 + 52, 128, 26, if tr { "Veriyi İncele..." } else { "Inspect Payload..." }, false, y0, y1, pal);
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
        if cy + 44 >= y0 + 32 && cy + 44 <= y1 - 32 {
            draw_software_update_emblem_themed(
                fb,
                (cx + cw / 2) as f32,
                (cy + 44) as f32,
                32.0,
                ctx.tick_ms,
                ctx.ota_checking || ctx.ota_updating,
                pal.accent,
                pal.is_light,
            );
        }

        let tr = ctx.locale == 1;
        let y1_card = cy + 94;
        Self::draw_card(fb, cx, y1_card, cw, 84, y0, y1, pal);
        let (headline, sub) = if ctx.ota_updating {
            (
                if tr { "Ammqr OS 1.1 Yükleniyor..." } else { "Installing Ammqr OS 1.1..." },
                if tr {
                    format!("İndiriliyor & doğrulanıyor... %{}", ctx.ota_progress.min(100))
                } else {
                    format!("Downloading & verifying... {}%", ctx.ota_progress.min(100))
                },
            )
        } else if ctx.ota_checking {
            (
                if tr { "Güncellemeler denetleniyor..." } else { "Checking for updates..." },
                String::from(if tr { "Ammqr Güncelleme Sunucusuna bağlanılıyor" } else { "Contacting Ammqr Update Server" }),
            )
        } else if ctx.ota_available {
            (
                if tr { "Ammqr OS 1.1 kullanılabilir" } else { "Ammqr OS 1.1 is available" },
                String::from(if tr { "Kararlılık iyileştirmeleri ve güvenlik güncellemeleri" } else { "Stability improvements and security updates" }),
            )
        } else {
            (
                "Ammqr OS 1.0",
                if tr {
                    format!("Güncel  ·  Son denetim: {}", ctx.last_checked)
                } else {
                    format!("Up to date  ·  Last checked: {}", ctx.last_checked)
                },
            )
        };
        text.draw_clipped(fb, FontKind::SansSemiBold, 15, cx + 18, y1_card + 18, cx + cw - 156, headline, pal.ink_primary, 255);
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 18, y1_card + 44, cx + cw - 156, &sub, pal.ink_secondary, 235);

        let btn_lbl = if ctx.ota_updating {
            if tr { "Yükleniyor..." } else { "Updating..." }
        } else if ctx.ota_checking {
            if tr { "Denetleniyor..." } else { "Checking..." }
        } else if ctx.ota_available {
            if tr { "Şimdi Güncelle" } else { "Update Now" }
        } else if tr {
            "Denetle"
        } else {
            "Check Updates"
        };
        Self::draw_pill_btn(fb, text, cx + cw - 142, y1_card + 26, 126, 32, btn_lbl, ctx.ota_available && !ctx.ota_checking && !ctx.ota_updating, y0, y1, pal);

        let y2 = cy + 194;
        Self::draw_card(fb, cx, y2, cw, 112, y0, y1, pal);
        self.draw_toggle_row(fb, text, cx, y2, cw, 56, if tr { "Otomatik Güncellemeler" } else { "Automatic Updates" }, Some(if tr { "Sistem güncellemelerini otomatik indir ve yükle" } else { "Download and install system updates automatically" }), self.store.automatic_updates, "auto_upd", y0, y1, pal);
        Self::draw_divider(fb, cx, y2 + 56, cw, y0, y1, pal);
        self.draw_row_highlight(fb, "beta_updates", cx, y2 + 56, cw, 56, y0, y1, pal);
        text.draw_clipped(fb, FontKind::SansMedium, 13, cx + 16, y2 + 65, cx + cw - 180, if tr { "Beta Güncellemeleri" } else { "Beta Updates" }, pal.ink_primary, 252);
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y2 + 84, cx + cw - 180, if tr { "Yaklaşan Ammqr OS özelliklerine erken erişim" } else { "Get early access to upcoming Ammqr OS features" }, pal.ink_secondary, 230);

        let dd_w = 156;
        let dd_x = cx + cw - dd_w - 16;
        let dd_y = y2 + 70;
        fill_rounded_rect_y_clip(fb, dd_x, dd_y, dd_w, 28, 7.0, pal.pill_bg, 250, y0, y1);
        draw_rounded_border_y_clip(fb, dd_x, dd_y, dd_w, 28, 7.0, pal.card_border, pal.card_border_alpha, y0, y1);
        text.draw_clipped(fb, FontKind::SansMedium, 12, dd_x + 12, dd_y + 7, dd_x + dd_w - 24, self.store.beta_channel.label(), pal.ink_primary, 252);
        if dd_y + 14 >= y0 + 6 && dd_y + 14 <= y1 - 6 {
            draw_sym_chevron_down(fb, (dd_x + dd_w - 14) as f32, (dd_y + 14) as f32, pal.ink_secondary, 230);
        }

        if self.beta_dropdown_open {
            let py = dd_y + 32;
            fill_rounded_rect_y_clip(fb, dd_x - 4, py, dd_w + 4, 92, 10.0, pal.card_bg, 255, y0, y1);
            draw_rounded_border_y_clip(fb, dd_x - 4, py, dd_w + 4, 92, 10.0, pal.accent, 145, y0, y1);
            for (i, ch) in [BetaChannel::Off, BetaChannel::PublicBeta, BetaChannel::DeveloperBeta].iter().enumerate() {
                let oy = py + 5 + (i as i32) * 28;
                let sel = self.store.beta_channel == *ch;
                if sel {
                    fill_rounded_rect_y_clip(fb, dd_x, oy, dd_w - 4, 24, 6.0, pal.accent, 245, y0, y1);
                }
                text.draw_clipped(fb, FontKind::SansMedium, 12, dd_x + 10, oy + 5, dd_x + dd_w - 8, ch.label(), if sel { pal.ink_on_accent } else { pal.ink_primary }, 252);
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
        let tr = self.last_locale.get() == 1;
        let max_y = crate::gfx::HEIGHT as i32;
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
                draw_soft_shadow(fb, mx, my, mw, mh, pal.radius);
                fill_vibrancy_glass(fb, blur, mx, my, mw, mh, pal.radius, pal.window_bg, 248, pal.border, pal.border_alpha);

                let ttl = match (*create_account, tr) {
                    (true, false) => "Create Ammqr Account",
                    (true, true) => "Ammqr Hesabı Oluştur",
                    (false, false) => "Sign in to Ammqr",
                    (false, true) => "Ammqr'a Giriş Yap",
                };
                let tw = text.measure(FontKind::SansSemiBold, 16, ttl);
                text.draw(fb, FontKind::SansSemiBold, 16, mx + (mw - tw) / 2, my + 22, ttl, pal.ink_primary, 255);

                let seg_opts: [&str; 2] = if tr { ["Kod ile Eşle", "E-posta & Parola"] } else { ["Pair with Code", "Email & Password"] };
                Self::draw_segmented(fb, text, mx + 28, my + 54, mw - 56, 30, &seg_opts, usize::from(*mode_direct), 0, max_y, pal);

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

                    Self::draw_pill_btn(fb, text, mx + 28, my + mh - 52, 110, 32, "Cancel", false, 0, max_y, pal);
                    Self::draw_pill_btn(fb, text, mx + mw - 188, my + mh - 52, 160, 32, "Complete Pairing", true, 0, max_y, pal);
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

                    Self::draw_pill_btn(fb, text, mx + 28, my + mh - 52, 110, 32, "Cancel", false, 0, max_y, pal);
                    Self::draw_pill_btn(fb, text, mx + mw - 168, my + mh - 52, 140, 32, if *create_account { "Create Account" } else { "Sign In" }, true, 0, max_y, pal);
                }
            }
            SettingsOverlay::TelemetryPayloadInspector => {
                let mw = 520;
                let mh = 412; // Matches hit-test height exactly!
                let mx = wx + (ww - mw) / 2;
                let my = wy + (wh - mh) / 2;
                draw_soft_shadow(fb, mx, my, mw, mh, pal.radius);
                fill_vibrancy_glass(fb, blur, mx, my, mw, mh, pal.radius, pal.window_bg, 252, pal.border, pal.border_alpha);

                text.draw(fb, FontKind::SansSemiBold, 15, mx + 22, my + 18, if tr { "Giden Telemetri Verisi" } else { "Outgoing Telemetry Payload" }, pal.ink_primary, 255);
                text.draw(fb, FontKind::SansRegular, 11, mx + 22, my + 39, if tr { "Tam JSON içeriği · Sıfır kişisel veri · Ammqr Kimliğinden bağımsız" } else { "Exact JSON payload · Zero PII · Unlinked from Ammqr ID" }, pal.ink_secondary, 232);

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
                Self::draw_pill_btn(fb, text, mx + mw - 102, my + mh - 50, 82, 30, if tr { "Bitti" } else { "Done" }, true, 0, max_y, pal);
            }
        }
    }

    /// Subtle 3-second top-right capsule toast (`◈ Seal Unlocked — <Name>`), aligned to `right_x`
    /// with FPS-independent fade/slide easing and subtle shadow so it never covers Control Center.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_seal_toast(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        right_x: i32,
        top_y: i32,
        high_contrast: bool,
        pal: &ThemePalette,
    ) {
        let Some(toast) = &self.achievements.active_toast else {
            return;
        };
        let total = toast.total_ms.max(600);
        let elapsed = total.saturating_sub(toast.remaining_ms);
        let enter_p = (elapsed as f32 / 180.0).clamp(0.0, 1.0);
        let inv = 1.0 - enter_p;
        let enter_e = 1.0 - inv * inv * inv;
        let exit_e = (toast.remaining_ms as f32 / 240.0).clamp(0.0, 1.0);
        let vis = (enter_e * exit_e).clamp(0.0, 1.0);
        if vis < 0.02 {
            return;
        }
        let label = if self.last_locale.get() == 1 {
            format!("Mühür Açıldı — {}", toast.title)
        } else {
            format!("Seal Unlocked — {}", toast.title)
        };
        let tw = (text.measure(FontKind::SansMedium, 12, &label) + 46).clamp(220, 380);
        let slide_off = ((1.0 - enter_e) * 16.0).round() as i32;
        let tx = (right_x - tw + slide_off).max(16);
        let base_a = if high_contrast { 250.0 } else { 238.0 };
        crate::gfx::draw_subtle_shadow(fb, tx, top_y, tw, 36, 18.0, 10, 4, 72.0 * vis);
        fill_vibrancy_glass(
            fb,
            blur,
            tx,
            top_y,
            tw,
            36,
            18.0,
            pal.topbar_bg,
            (base_a * vis) as u8,
            pal.accent,
            (152.0 * vis) as u8,
        );
        draw_sym_diamond(fb, (tx + 18) as f32, (top_y + 18) as f32, 4.8, pal.accent, (255.0 * vis) as u8);
        text.draw_clipped(
            fb,
            FontKind::SansMedium,
            12,
            tx + 32,
            top_y + 11,
            tx + tw - 14,
            &label,
            pal.ink_primary,
            (255.0 * vis) as u8,
        );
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
                    if rx < mx || rx > mx + mw || ry < my || ry > my + mh {
                        self.overlay = None;
                        if matches!(self.account, AccountSession::PairingPending(_)) {
                            self.account = AccountSession::SignedOut;
                        }
                        return act;
                    }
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
            if (54..=84).contains(&ry) && (12..=SB_W - 12).contains(&rx) {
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
                let idx = ((ry - 112) / 50) as usize;
                if ry >= 112 && ry < wh - 10 && idx < hits.len().min(8) {
                    let h = &hits[idx];
                    self.jump_to_search_hit(h.row_id, h.category, h.subpage);
                    self.search_query.clear();
                }
                return act;
            }

            if (92..=144).contains(&ry) && (12..=SB_W - 12).contains(&rx) {
                self.navigate(SettingsCategory::Account, SettingsSubpage::Root);
                return act;
            }

            let (grp_gap, hdr_h, row_h, row_stride) = Self::sidebar_metrics(wh);
            let mut cy_row = 154;
            for (gi, (_hdr, items)) in SIDEBAR_GROUPS.iter().enumerate() {
                if gi > 0 {
                    cy_row += grp_gap;
                }
                cy_row += hdr_h;
                for &cat in *items {
                    if cy_row + row_h > wh - 10 {
                        break;
                    }
                    if (cy_row..cy_row + row_stride).contains(&ry) {
                        self.navigate(cat, SettingsSubpage::Root);
                        return act;
                    }
                    cy_row += row_stride;
                }
            }
            return act;
        }

        self.search_focused = false;

        // 3. Stage Header Back/Forward & Interactive Breadcrumb Navigation
        let stage_x = SB_W + 1;
        let stage_w = ww - SB_W - 1;
        if ry <= STAGE_HEADER_H {
            self.beta_dropdown_open = false;
            if (9..=39).contains(&ry) {
                if (stage_x + 20..=stage_x + 48).contains(&rx) {
                    self.go_back();
                    return act;
                }
                if (stage_x + 52..=stage_x + 80).contains(&rx) {
                    self.go_forward();
                    return act;
                }
                if self.subpage != SettingsSubpage::Root && (stage_x + 90..=stage_x + 215).contains(&rx) {
                    self.navigate(self.category, SettingsSubpage::Root);
                    return act;
                }
            }
            return act;
        }

        // 4. Right Stage Scroll-Adjusted Hit-Testing (clamped consistently with `draw()`)
        let scroll_y = self.stage_scroll_y.clamp(0, self.stage_max_scroll(ww, wh));
        self.stage_scroll_y = scroll_y;
        let cw = Self::stage_content_width(ww);
        let cx = stage_x + (stage_w - cw) / 2;
        let lx = rx - cx;
        let ly = (ry - STAGE_TOP_PAD) + scroll_y;
        if lx < 0 || lx > cw || ly < -10 {
            self.beta_dropdown_open = false;
            return act;
        }

        let tr = ctx.locale == 1;
        match self.category {
            SettingsCategory::Appearance => {
                // Header `Randomize` button
                if (-6..=24).contains(&ly) && lx >= cw - 108 {
                    act.randomize_theme = true;
                    return act;
                }
                // Section 1: Adaptive `2×6` / `3×4` Themes Grid (exact shared metrics!)
                let grid_y = 28;
                let gap_x = 10;
                let (cols, rows, sw_w, row_stride, grid_h) = Self::themes_grid_metrics(cw);
                if (grid_y..grid_y + grid_h).contains(&ly) {
                    let col = (lx / (sw_w + gap_x)).clamp(0, cols - 1) as usize;
                    let row = ((ly - grid_y) / row_stride).clamp(0, rows - 1) as usize;
                    let idx = row * (cols as usize) + col;
                    if idx < OS_THEMES.len() {
                        let preset = OS_THEMES[idx];
                        self.store.wallpaper_idx = preset.wallpaper_idx;
                        self.store.theme = match preset.mode {
                            ThemeMode::Day => AppearanceTheme::Light,
                            _ => AppearanceTheme::Dark,
                        };
                        act.apply_theme_preset = Some(idx);
                        act.toast = Some(format!("{} -> {} ({})", if tr { "Tema" } else { "Theme" }, preset.name, preset.mode.label_i18n(tr)));
                        return act;
                    }
                }

                // Section 2: Customize Bento (exact shared `CustomizeLayout::compute(cw)` — 100% clickable at all widths!)
                let card_y = grid_y + grid_h + 30;
                let cl = CustomizeLayout::compute(cw);

                if (card_y..=card_y + cl.card_h).contains(&ly) {
                    let cy_in = ly - card_y;
                    // Col 1: Mode (`Day` / `Night` / `Midnight`)
                    if (cl.col1_x..=cl.col1_x + cl.col1_w).contains(&lx) && (30..=182).contains(&cy_in) {
                        let mi = ((cy_in - 32) / 50).clamp(0, 2);
                        let mode = ThemeMode::ALL[mi as usize];
                        if mode != ctx.design.mode {
                            self.store.theme = if mode == ThemeMode::Day { AppearanceTheme::Light } else { AppearanceTheme::Dark };
                            act.set_theme_mode = Some(mode);
                            act.toast = Some(format!("{} -> {}", if tr { "Mod" } else { "Mode" }, mode.label_i18n(tr)));
                        }
                        return act;
                    }
                    // Col 2: Accent Orbs + Glass Opacity + Window Corners
                    if (cl.col2_x..=cl.col2_x + cl.col2_w).contains(&lx) && cy_in <= 186 {
                        if (30..=62).contains(&cy_in) {
                            let orb_span = (cl.col2_w - 24).max(120) as f32;
                            let ai = ((((lx - (cl.col2_x + 12)) as f32) * 7.0) / orb_span).round().clamp(0.0, 7.0) as usize;
                            act.set_accent_idx = Some(ai);
                            act.toast = Some(format!("{} -> {}", if tr { "Vurgu" } else { "Accent" }, ACCENTS[ai].name));
                            return act;
                        }
                        if (82..=118).contains(&cy_in) {
                            let p = Self::slider_pct(lx, cl.col2_x, cl.col2_w);
                            let op = (168.0 + p * 84.0).round() as u8;
                            self.drag_slider = DragSlider::GlassOpacity;
                            act.set_glass_opacity = Some(op);
                            return act;
                        }
                        if (144..=182).contains(&cy_in) {
                            let seg = ((lx - cl.col2_x) * 3 / cl.col2_w.max(1)).clamp(0, 2);
                            let rad = [8.0f32, 16.0, 22.0][seg as usize];
                            act.set_corner_radius = Some(rad);
                            act.toast = Some(format!("{} -> {}px", if tr { "Köşeler" } else { "Window Corners" }, rad as i32));
                            return act;
                        }
                    }
                    // Typography (Font Family + Text Size) + Reset Default (works in both Wide & Stacked Narrow!)
                    let (fx, fy, fw, fh) = cl.font_rect;
                    if (fx..=fx + fw).contains(&lx) && (fy - 4..=fy + fh + 4).contains(&cy_in) {
                        let fam = if lx < fx + fw / 2 { FontFamily::PlusJakartaSans } else { FontFamily::Inter };
                        act.set_font_family = Some(fam);
                        act.toast = Some(format!("Font -> {}", if fam == FontFamily::PlusJakartaSans { "Plus Jakarta Sans" } else { "Inter" }));
                        return act;
                    }
                    let (sx, sy, sw, sh) = cl.size_rect;
                    if (sx..=sx + sw).contains(&lx) && (sy - 4..=sy + sh + 4).contains(&cy_in) {
                        let sc = ((lx - sx) * 3 / sw.max(1)).clamp(0, 2) as u8;
                        act.set_font_scale = Some(sc);
                        act.toast = Some(format!("{} -> {}", if tr { "Metin Boyutu" } else { "Text Size" }, ["Compact", "Balanced", "Large"][sc as usize]));
                        return act;
                    }
                    let (rx_b, ry_b, rw_b, rh_b) = cl.reset_rect;
                    if (rx_b..=rx_b + rw_b).contains(&lx) && (ry_b - 4..=ry_b + rh_b + 4).contains(&cy_in) {
                        act.reset_theme = true;
                        act.toast = Some(String::from(if tr { "Tema varsayılana sıfırlandı" } else { "Theme reset to default" }));
                        return act;
                    }
                }

                // Section 3: Desktop, Dock & Top Bar (exact shared `DockSectionLayout::compute(cw)` + High Contrast row!)
                let dk_y = card_y + cl.card_h + 44;
                let dl = DockSectionLayout::compute(cw);
                if (dk_y..=dk_y + dl.dk_h).contains(&ly) {
                    let dy_in = ly - dk_y;
                    let (dsx, dsy, dsw, dsh) = dl.dock_seg;
                    let (tsx, tsy, tsw, tsh) = dl.topbar_seg;
                    if (dsy - 4..=dsy + dsh + 4).contains(&dy_in) && (dsx..=dsx + dsw).contains(&lx) {
                        let seg = ((lx - dsx) * 3 / dsw.max(1)).clamp(0, 2) as usize;
                        let ds = DockStyle::ALL[seg];
                        act.set_dock_style = Some(ds);
                        act.toast = Some(format!("{} -> {}", if tr { "Dock Stili" } else { "Dock Style" }, ds.label_i18n(tr)));
                    } else if (dl.r2_y + 18..=dl.r2_y + 56).contains(&dy_in) {
                        let p = Self::slider_pct(lx, 16, cw - 32);
                        let sz = (36.0 + p * 20.0).round() as u16;
                        self.store.dock_icon_size = sz;
                        self.drag_slider = DragSlider::DockSize;
                        act.set_dock_size = Some(sz);
                    } else if (dl.r3_y..dl.r4_y).contains(&dy_in) {
                        act.set_dock_magnify = Some(!ctx.design.dock_magnify);
                    } else if (dl.r4_y..dl.r5_y).contains(&dy_in) {
                        self.store.dock_auto_hide = !ctx.design.dock_auto_hide;
                        act.set_dock_auto_hide = Some(self.store.dock_auto_hide);
                    } else if (tsy - 4..=tsy + tsh + 4).contains(&dy_in) && (tsx..=tsx + tsw).contains(&lx) {
                        let seg = usize::from(lx >= tsx + tsw / 2);
                        let ts = TopBarStyle::ALL[seg];
                        act.set_topbar_style = Some(ts);
                        act.toast = Some(format!("{} -> {}", if tr { "Üst Çubuk" } else { "Top Bar" }, ts.label_i18n(tr)));
                    } else if (dl.r6_y..dl.r7_y).contains(&dy_in) {
                        act.set_desktop_widgets = Some(!ctx.design.desktop_widgets);
                    } else if (dl.r7_y..=dl.dk_h).contains(&dy_in) {
                        let next_hc = !ctx.design.high_contrast;
                        act.set_high_contrast = Some(next_hc);
                        act.toast = Some(String::from(if tr {
                            if next_hc { "Yüksek Kontrast açıldı" } else { "Yüksek Kontrast kapatıldı" }
                        } else if next_hc {
                            "High Contrast Borders enabled"
                        } else {
                            "High Contrast Borders disabled"
                        }));
                    }
                }
            }
            SettingsCategory::Account => {
                if self.subpage == SettingsSubpage::AccountSeals {
                    let cols: i32 = if cw < 430 { 2 } else { 3 };
                    let rows: i32 = if cols == 2 { 6 } else { 4 };
                    if (0..=48).contains(&ly) {
                        self.achievements.notifications_enabled = !self.achievements.notifications_enabled;
                    } else if (60..=60 + rows * 94).contains(&ly) {
                        let gap = 10;
                        let card_w = (cw - gap * (cols - 1)) / cols;
                        let col = (lx / (card_w + gap)).clamp(0, cols - 1) as usize;
                        let row = ((ly - 60) / 94).clamp(0, rows - 1) as usize;
                        self.selected_seal_idx = (row * (cols as usize) + col).min(11);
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
                    } else if ly >= 470 && lx >= cw - 72 {
                        let idx = ((ly - 470) / 26) as usize;
                        let dev_id = self.account.signed_in().and_then(|u| u.devices.get(idx)).map(|d| d.id);
                        if let Some(id) = dev_id && self.account.remove_device(id) {
                            act.toast = Some(String::from("Device removed from account"));
                        }
                    }
                } else if (164..=204).contains(&ly) {
                    if (cw / 2 - 138..=cw / 2 - 4).contains(&lx) {
                        self.open_sign_in_sheet(false);
                    } else if (cw / 2 + 4..=cw / 2 + 138).contains(&lx) {
                        self.open_sign_in_sheet(true);
                    }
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
                if (0..184).contains(&ly) {
                    match ly / 46 {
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
            }
            SettingsCategory::Bluetooth => {
                if (0..=52).contains(&ly) {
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
                    let y2_off = if cw < 460 { 172 } else { 152 };
                    if (y2_off..=y2_off + 54).contains(&ly) {
                        self.store.auto_empty_trash_30d = !self.store.auto_empty_trash_30d;
                    } else if (y2_off + 54..=y2_off + 112).contains(&ly) && lx >= cw - 140 {
                        let mb = self.store.run_optimize_storage();
                        act.toast = Some(format!("Storage optimized ({mb} MB deduplicated)"));
                    }
                }
                SettingsSubpage::GeneralLanguage => {
                    if (0..46).contains(&ly) {
                        self.store.language_idx = (self.store.language_idx + 1) % 3;
                        act.set_locale = Some(match self.store.language_idx {
                            1 => 1,
                            2 => 5,
                            _ => 0,
                        });
                        act.toast = Some(format!("Language -> {}", self.store.language_label()));
                    } else if (46..92).contains(&ly) {
                        self.store.region_idx = (self.store.region_idx + 1) % 3;
                    }
                }
                SettingsSubpage::GeneralStartupItems => {
                    if ly >= 0
                        && let Some(item) = self.store.startup_items.get_mut((ly / 46) as usize)
                    {
                        item.1 = !item.1;
                    }
                }
                SettingsSubpage::GeneralDefaultApps => {
                    if (0..46).contains(&ly) {
                        self.store.default_browser = if self.store.default_browser == "Atlas" { String::from("Chrome") } else { String::from("Atlas") };
                    }
                }
                SettingsSubpage::GeneralRecovery => {
                    if (0..62).contains(&ly) && lx >= cw - 160 {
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
                    let p = Self::slider_pct(lx, 16, cw - 32);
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
                if (26..=62).contains(&ly) {
                    let p = Self::slider_pct(lx, 16, cw - 32);
                    self.store.output_volume = (p * 100.0).round().clamp(0.0, 100.0) as u8;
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
                    if (24..=66).contains(&ly) {
                        let p = Self::slider_pct(lx, 16, cw - 32);
                        let r = (1.0 + p * 9.0).round().clamp(1.0, 10.0) as u8;
                        self.store.key_repeat_rate = r;
                        self.drag_slider = DragSlider::KeyRepeat;
                    } else if (78..=124).contains(&ly) {
                        self.store.keyboard_layout_idx = (self.store.keyboard_layout_idx + 1) % 3;
                    } else if (124..=170).contains(&ly) {
                        self.store.natural_scrolling = !self.store.natural_scrolling;
                    } else if (170..=216).contains(&ly) {
                        self.store.tap_to_click = !self.store.tap_to_click;
                    } else if (216..=264).contains(&ly) {
                        self.navigate(SettingsCategory::KeyboardMouse, SettingsSubpage::KeyboardShortcuts);
                    } else if (286..332).contains(&ly) {
                        let next_rm = !ctx.design.reduced_motion;
                        act.set_reduced_motion = Some(next_rm);
                        act.toast = Some(String::from(if tr {
                            if next_rm { "Hareketi Azalt açıldı" } else { "Hareketi Azalt kapatıldı" }
                        } else if next_rm {
                            "Reduce Motion enabled"
                        } else {
                            "Reduce Motion disabled"
                        }));
                    } else if (332..=378).contains(&ly) {
                        let next_hc = !ctx.design.high_contrast;
                        act.set_high_contrast = Some(next_hc);
                        act.toast = Some(String::from(if tr {
                            if next_hc { "Yüksek Kontrast açıldı" } else { "Yüksek Kontrast kapatıldı" }
                        } else if next_hc {
                            "High Contrast Borders enabled"
                        } else {
                            "High Contrast Borders disabled"
                        }));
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
                    let btn_w = if cw < 430 { 90 } else { 108 };
                    let b2_x = cw - 16 - btn_w;
                    let b1_x = b2_x - 8 - btn_w;
                    if (12..=48).contains(&ly) {
                        if (b1_x..=b1_x + btn_w).contains(&lx) {
                            act.generate_ssh_key = true;
                        } else if (b2_x..=b2_x + btn_w).contains(&lx) {
                            act.copy_ssh_pubkey = true;
                        }
                    }
                }
                SettingsSubpage::PrivacyAppPermissions => {
                    let count = self.store.app_permissions.len().max(1) as i32;
                    let pill_gap = 8;
                    let pill_w = ((cw - 32 - pill_gap * (count - 1)) / count).clamp(64, 86);
                    let stride = pill_w + pill_gap;
                    if (30..=64).contains(&ly) && lx >= 16 {
                        let rel = lx - 16;
                        let idx = (rel / stride) as usize;
                        if rel % stride <= pill_w && idx < self.store.app_permissions.len() {
                            self.selected_perm_app = idx;
                        }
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
                    if (0..=62).contains(&ly) {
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
                    } else if (314..=354).contains(&ly) {
                        let btn_w = ((cw - 44) / 2).min(200);
                        if (14..=18 + btn_w).contains(&lx) {
                            self.overlay = Some(SettingsOverlay::TelemetryPayloadInspector);
                        } else if (cw - 18 - btn_w..=cw - 14).contains(&lx) {
                            let _old = self.telemetry.delete_contributed_data();
                            act.toast = Some(String::from("Contributed telemetry deleted & blind token rotated"));
                        }
                    }
                }
                _ => {}
            },
            SettingsCategory::SoftwareUpdate => {
                if self.beta_dropdown_open {
                    let dd_w = 156;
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
                    if !ctx.ota_checking && !ctx.ota_updating {
                        if ctx.ota_available {
                            act.start_update = true;
                        } else {
                            act.check_updates = true;
                        }
                    }
                } else if (194..250).contains(&ly) {
                    self.store.automatic_updates = !self.store.automatic_updates;
                } else if (250..=306).contains(&ly) && lx >= cw - 178 {
                    self.beta_dropdown_open = !self.beta_dropdown_open;
                }
            }
        }
        act
    }

    /// Real-time 60 FPS mouse hover + drag handler for Dual-Monitor arrangement AND all live Settings sliders!
    pub fn on_mouse_move(&mut self, x: i32, y: i32, wx: i32, wy: i32, ww: i32, wh: i32) -> SettingsAction {
        let mut act = SettingsAction::default();
        let rx = x - wx;
        let ry = y - wy;
        if (0..=ww).contains(&rx) && (0..=wh).contains(&ry) {
            self.hover_rx = rx;
            self.hover_ry = ry;
        } else {
            self.hover_rx = -1;
            self.hover_ry = -1;
        }

        let stage_x = SB_W + 1;
        let stage_w = ww - SB_W - 1;
        let cw = Self::stage_content_width(ww);
        let cx = stage_x + (stage_w - cw) / 2;
        let lx = rx - cx;

        if self.dragging_monitor {
            let scroll_y = self.stage_scroll_y.clamp(0, self.stage_max_scroll(ww, wh));
            let ly = (ry - STAGE_TOP_PAD) + scroll_y;
            let m1_x = cw / 2 - 126;
            self.store.secondary_monitor_dx = (lx - self.drag_mon_ox - m1_x).clamp(-124, 150);
            self.store.secondary_monitor_dy = (ly - self.drag_mon_oy - 48).clamp(-16, 36);
            return act;
        }

        match self.drag_slider {
            DragSlider::None => {}
            DragSlider::GlassOpacity => {
                let cl = CustomizeLayout::compute(cw);
                let p = Self::slider_pct(lx, cl.col2_x, cl.col2_w);
                act.set_glass_opacity = Some((168.0 + p * 84.0).round() as u8);
            }
            DragSlider::DockSize => {
                let p = Self::slider_pct(lx, 16, cw - 32);
                let sz = (36.0 + p * 20.0).round() as u16;
                self.store.dock_icon_size = sz;
                act.set_dock_size = Some(sz);
            }
            DragSlider::Brightness => {
                let p = Self::slider_pct(lx, 16, cw - 32);
                act.set_brightness = Some((45.0 + p * 55.0).round() as u8);
            }
            DragSlider::Volume => {
                let p = Self::slider_pct(lx, 16, cw - 32);
                self.store.output_volume = (p * 100.0).round().clamp(0.0, 100.0) as u8;
                act.set_volume = Some(self.store.output_volume);
            }
            DragSlider::KeyRepeat => {
                let p = Self::slider_pct(lx, 16, cw - 32);
                let r = (1.0 + p * 9.0).round().clamp(1.0, 10.0) as u8;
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
                if matches!(self.account, AccountSession::PairingPending(_)) {
                    self.account = AccountSession::SignedOut;
                }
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
                } else if ((0x20..=0x7E).contains(&ch) || (ch >= 0xA0 && !(0xE000..=0xF8FF).contains(&ch)))
                    && let Some(c) = char::from_u32(ch)
                {
                    if *active_field == 0 && email_buf.chars().count() < 34 {
                        email_buf.push(c);
                    } else if *active_field == 1 && pass_buf.chars().count() < 28 {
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
            } else if ((0x20..=0x7E).contains(&ch) || (ch >= 0xA0 && !(0xE000..=0xF8FF).contains(&ch)))
                && self.search_query.chars().count() < 24
                && let Some(c) = char::from_u32(ch)
            {
                self.search_query.push(c);
            }
        }
        act
    }
}
