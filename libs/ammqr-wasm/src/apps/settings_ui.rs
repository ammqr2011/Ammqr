// SPDX-License-Identifier: GPL-3.0-only

//! Brand-New macOS Sequoia-Grade **`SettingsKit`** UI, **`Ammqr Account`**,
//! **12 Engraved `Ammqr Seals`** (`achievementd`), and 100% Opt-In
//! **`Open Telemetry Commons`** for Ammqr OS v4.2.
//!
//! Design Constitution:
//! - Window: `880 × 594` default (`16px` squircle, `#141418` Obsidian Velvet)
//! - Sidebar: `240px` full-height frosted glass (`Search` pill at `y: 44`, `60px`
//!   `Ammqr Account` profile card at `y: 84`, 11 monochrome `1.5px` categories in 3 airy groups)
//! - Stage: `48px` fixed header (`‹  ›` history + `20px` SemiBold title) + centered
//!   `max 560px` Inset Grouped Cards (`#1E1E23`, `12px` radius, `46px` rows, `1px` inset hairline)
//! - Progressive Disclosure: zero hex dumps, zero kernel flags, zero `ALL CAPS` badges, zero nags.

use ammqr_core::ecosystem::{
    AccentChoice, AccountSession, AchievementDaemon, AppearanceTheme, BetaChannel,
    OpenTelemetryCommons, SealId, SealMetal, SettingsCategory, SettingsStore, SettingsSubpage,
    encrypt_sync_bundle, search_settings,
};

use crate::gfx::{
    FB_LEN, draw_aa_line, draw_icon_lock, draw_rounded_border, draw_soft_shadow,
    draw_software_update_emblem, draw_sym_bluetooth, draw_sym_bolt, draw_sym_chevron_down,
    draw_sym_chevron_left, draw_sym_chevron_right, draw_sym_diamond, draw_sym_display,
    draw_sym_general, draw_sym_keyboard, draw_sym_palette, draw_sym_refresh, draw_sym_search_sm,
    draw_sym_server, draw_sym_shield, draw_sym_signet_seal, draw_sym_sound, draw_sym_user,
    draw_sym_wifi, fill_aa_circle, fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass,
};
use crate::text::{FontKind, TextEngine};

// Palette tokens — Crystal White (#F8FAFC) + Glacier Blue (#0A84FF / #38BDF8) + Brushed Platinum (#CBD5E1)
const BG_STAGE: u32 = 0x11151C;
const BG_SIDEBAR: u32 = 0x141A23;
const BG_CARD: u32 = 0x1A212C;
const BG_CARD_ALT: u32 = 0x222B39;
const INK_PRIMARY: u32 = 0xF8FAFC;
const INK_SECONDARY: u32 = 0x94A3B8;
const INK_TERTIARY: u32 = 0x64748B;
const SILVER_ICON: u32 = 0xCBD5E1;
const PLATINUM_METAL: u32 = 0xE2E8F0;
const GLACIER_BLUE: u32 = 0x0A84FF;
const ICE_CYAN: u32 = 0x38BDF8;
const HAIRLINE: u32 = 0xE2E8F0;
const DIVIDER: u32 = 0x273244;
const STATUS_GREEN: u32 = 0x34D399;

/// Lightweight snapshot of live `Desktop` / `netfsd` state passed into Settings rendering.
pub struct SettingsViewContext {
    pub ssh_keys: Vec<(String, String, String)>, // (name, fingerprint, public_line)
    pub ota_checking: bool,
    pub ota_updating: bool,
    pub ota_progress: u16,
    pub ota_available: bool,
    pub last_checked: String,
    pub tick_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsOverlay {
    SignIn {
        mode_direct: bool, // false = Pair with Code/QR (`AQR-XXXX`), true = Email & Password
        email_buf: String,
        pass_buf: String,
        active_field: usize, // 0 = email, 1 = password
        create_account: bool,
    },
    TelemetryPayloadInspector,
}

/// Side-effect returned from `SettingsAppState` interactions to synchronize live `Desktop` hooks.
#[derive(Default)]
pub struct SettingsAction {
    pub toast: Option<String>,
    pub set_accent_idx: Option<usize>,
    pub set_high_contrast: Option<bool>,
    pub set_light_mode: Option<bool>,
    pub set_wallpaper_idx: Option<usize>,
    pub set_volume: Option<u8>,
    pub set_wifi: Option<bool>,
    pub set_bluetooth: Option<bool>,
    pub set_firewall: Option<bool>,
    pub set_night_shift: Option<bool>,
    pub set_alert_sounds: Option<bool>,
    pub set_dock_size: Option<u16>,
    pub set_dock_auto_hide: Option<bool>,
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

    pub beta_dropdown_open: bool,
    pub overlay: Option<SettingsOverlay>,
    pub dragging_monitor: bool,
    pub drag_mon_ox: i32,
    pub drag_mon_oy: i32,
    pub revert_accum_ms: u32,
    pub selected_seal_idx: usize,
    pub selected_perm_app: usize,
    pub blueprint_restored: bool,
    pub sync_in_progress_ms: u32,
}

impl SettingsAppState {
    pub fn new() -> Self {
        let mut ach = AchievementDaemon::new([0x42u8; 32]);
        // Seed 8 verified engineering seals cleanly on first boot (zero toast spam)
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

            category: SettingsCategory::General,
            subpage: SettingsSubpage::Root,
            history_back: Vec::new(),
            history_fwd: Vec::new(),

            search_query: String::new(),
            search_focused: false,
            highlight_row: None,
            highlight_ttl_ms: 0,

            beta_dropdown_open: false,
            overlay: None,
            dragging_monitor: false,
            drag_mon_ox: 0,
            drag_mon_oy: 0,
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
        self.beta_dropdown_open = false;
    }

    pub fn go_back(&mut self) {
        if let Some((cat, sub)) = self.history_back.pop() {
            self.history_fwd.push((self.category, self.subpage));
            self.category = cat;
            self.subpage = sub;
            self.beta_dropdown_open = false;
        } else if self.subpage != SettingsSubpage::Root {
            self.subpage = SettingsSubpage::Root;
            self.beta_dropdown_open = false;
        }
    }

    pub fn go_forward(&mut self) {
        if let Some((cat, sub)) = self.history_fwd.pop() {
            self.history_back.push((self.category, self.subpage));
            self.category = cat;
            self.subpage = sub;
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
        // Subtle live microphone level oscillation in Sound view
        let phase = ((tick_ms / 90) % 16) as i32;
        self.store.mic_level_pct = (22 + ((phase * 7) % 34)) as u8;

        // 15-second Display scale auto-revert timer
        if self.store.revert_countdown_secs > 0 {
            self.revert_accum_ms = self.revert_accum_ms.saturating_add(dt_ms);
            while self.revert_accum_ms >= 1000 {
                self.revert_accum_ms -= 1000;
                self.store.tick_revert_second();
            }
        } else {
            self.revert_accum_ms = 0;
        }

        // 3-second monochrome Seal Unlocked toast lifecycle
        self.achievements.tick_toasts();
    }

    pub fn is_toolbar_draggable_area(&self, rx: i32, ry: i32) -> bool {
        if self.overlay.is_some() {
            return false;
        }
        // Top strip of sidebar (right of traffic lights) OR right header bar (right of back/fwd)
        if ry <= 36 && rx > 82 && rx < 240 {
            return true;
        }
        if ry <= 48 && rx > 320 {
            return true;
        }
        false
    }

    // =========================================================================
    // RENDERING — SETTINGSKIT DECLARATIVE COMPONENTS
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
        acc: u32,
        ctx: &SettingsViewContext,
    ) {
        let sb_w = 240;

        // 1. Full-height frosted-glass sidebar (`#111116` vibrancy) + solid obsidian right stage (`#141418`)
        fill_rounded_rect(fb, wx, wy, ww, wh, 16.0, BG_STAGE, 250);
        fill_vibrancy_glass(fb, blur, wx, wy, sb_w, wh, 16.0, BG_SIDEBAR, 218, HAIRLINE, 0);
        // Square off right seam of sidebar cleanly so left corners stay 16px rounded
        fill_rect_alpha(fb, wx + sb_w - 16, wy, 16, wh, BG_SIDEBAR, 218);
        fill_rect_alpha(fb, wx + sb_w, wy, 1, wh, HAIRLINE, 16);
        // Subtle 1px inner light reflection around entire 16px squircle window
        draw_rounded_border(fb, wx, wy, ww, wh, 16.0, HAIRLINE, 28);

        // 2. Sidebar Contents
        self.draw_sidebar(fb, text, wx, wy, sb_w, wh, acc);

        // 3. Right Stage (`48px` fixed header + centered `max 560px` Inset Grouped Cards)
        let stage_x = wx + sb_w + 1;
        let stage_w = ww - sb_w - 1;
        self.draw_stage_header(fb, text, stage_x, wy, stage_w);

        let cw = (stage_w - 64).min(560);
        let cx = stage_x + (stage_w - cw) / 2;
        let cy = wy + 60;

        match self.category {
            SettingsCategory::Account => self.draw_account_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::Wifi => self.draw_wifi_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::Network => self.draw_network_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::Bluetooth => self.draw_bluetooth_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::General => self.draw_general_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::Appearance => self.draw_appearance_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::Displays => self.draw_displays_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::Sound => self.draw_sound_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::KeyboardMouse => self.draw_keyboard_mouse_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::Power => self.draw_power_stage(fb, text, cx, cy, cw, acc),
            SettingsCategory::PrivacySecurity => self.draw_privacy_stage(fb, text, cx, cy, cw, acc, ctx),
            SettingsCategory::SoftwareUpdate => self.draw_software_update_stage(fb, text, cx, cy, cw, acc, ctx),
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
        acc: u32,
    ) {
        // Search Pill (`y = wy + 44`, `h = 28`)
        let sx = wx + 14;
        let sy = wy + 44;
        let sw = sb_w - 28;
        let sh = 28;
        let srch_bg = if self.search_focused { 0x26262F } else { 0x1D1D24 };
        fill_rounded_rect(fb, sx, sy, sw, sh, 8.0, srch_bg, 235);
        draw_rounded_border(
            fb,
            sx,
            sy,
            sw,
            sh,
            8.0,
            if self.search_focused { acc } else { HAIRLINE },
            if self.search_focused { 155 } else { 18 },
        );
        draw_sym_search_sm(fb, (sx + 13) as f32, (sy + 14) as f32, INK_SECONDARY, 210);
        if self.search_query.is_empty() {
            text.draw(fb, FontKind::SansRegular, 12, sx + 26, sy + 7, "Search", INK_SECONDARY, 195);
        } else {
            let disp = if self.search_focused {
                format!("{}|", self.search_query)
            } else {
                self.search_query.clone()
            };
            text.draw_clipped(fb, FontKind::SansRegular, 12, sx + 26, sy + 7, sx + sw - 24, &disp, INK_PRIMARY, 248);
            text.draw(fb, FontKind::SansSemiBold, 11, sx + sw - 16, sy + 7, "x", INK_SECONDARY, 200);
        }

        // If typing in Search, show instant filtered jumps directly inside the sidebar!
        if !self.search_query.trim().is_empty() {
            let hits = search_settings(&self.search_query);
            let mut hy = wy + 84;
            text.draw(fb, FontKind::SansRegular, 11, wx + 16, hy, "Matches", INK_SECONDARY, 200);
            hy += 22;
            if hits.is_empty() {
                text.draw(fb, FontKind::SansRegular, 12, wx + 16, hy + 6, "No matching settings", INK_TERTIARY, 210);
            } else {
                for hit in hits.iter().take(8) {
                    fill_rounded_rect(fb, wx + 12, hy, sb_w - 24, 44, 8.0, BG_CARD, 210);
                    draw_rounded_border(fb, wx + 12, hy, sb_w - 24, 44, 8.0, HAIRLINE, 14);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 22, hy + 7, wx + sb_w - 24, hit.label, INK_PRIMARY, 248);
                    text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 22, hy + 24, wx + sb_w - 24, hit.subtitle, INK_SECONDARY, 215);
                    hy += 50;
                }
            }
            return;
        }

        // Ammqr ID Profile Card (`y = wy + 84`, `h = 58`)
        let ax = wx + 12;
        let ay = wy + 84;
        let aw = sb_w - 24;
        let ah = 58;
        let acc_sel = self.category == SettingsCategory::Account;
        if acc_sel {
            fill_rounded_rect(fb, ax, ay, aw, ah, 10.0, GLACIER_BLUE, 46);
            draw_rounded_border(fb, ax, ay, aw, ah, 10.0, ICE_CYAN, 110);
        } else {
            fill_rounded_rect(fb, ax, ay, aw, ah, 10.0, 0x1D2532, 200);
            draw_rounded_border(fb, ax, ay, aw, ah, 10.0, HAIRLINE, 22);
        }

        let av_cx = (ax + 28) as f32;
        let av_cy = (ay + ah / 2) as f32;
        match &self.account {
            AccountSession::SignedIn(user) => {
                // Brushed Platinum & Glacier Blue geometric star emblem avatar
                fill_aa_circle(fb, av_cx, av_cy, 18.0, 0x152236, 255);
                fill_aa_circle(fb, av_cx, av_cy, 14.5, 0x1E3554, 240);
                draw_rounded_border(fb, ax + 10, ay + 11, 36, 36, 18.0, ICE_CYAN, 220);
                draw_sym_diamond(fb, av_cx, av_cy, 7.6, PLATINUM_METAL, 252);
                draw_sym_diamond(fb, av_cx, av_cy, 3.6, ICE_CYAN, 255);

                text.draw_clipped(fb, FontKind::SansSemiBold, 13, ax + 54, ay + 12, ax + aw - 48, &user.display_name, INK_PRIMARY, 255);
                let handle = format!("@{}", user.username);
                text.draw_clipped(fb, FontKind::SansRegular, 11, ax + 54, ay + 31, ax + aw - 48, &handle, INK_SECONDARY, 235);

                // Brushed Platinum & Glacier Blue seal count pill (`◈ 8`)
                let pill_w = 38;
                let px = ax + aw - pill_w - 8;
                let py = ay + 19;
                fill_rounded_rect(fb, px, py, pill_w, 20, 10.0, 0x162942, 245);
                draw_rounded_border(fb, px, py, pill_w, 20, 10.0, ICE_CYAN, 135);
                draw_sym_diamond(fb, (px + 10) as f32, (py + 10) as f32, 3.8, ICE_CYAN, 250);
                let cnt = format!("{}", self.achievements.unlocked_count());
                text.draw(fb, FontKind::SansSemiBold, 10, px + 19, py + 4, &cnt, PLATINUM_METAL, 252);
            }
            AccountSession::SignedOut | AccountSession::PairingPending(_) => {
                // Calm, refined monochrome ring — ZERO red alert dots, ZERO nags
                fill_aa_circle(fb, av_cx, av_cy, 18.0, 0x1C2430, 255);
                draw_rounded_border(fb, ax + 10, ay + 11, 36, 36, 18.0, SILVER_ICON, 75);
                draw_sym_user(fb, av_cx, av_cy, SILVER_ICON, 235);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, ax + 54, ay + 13, ax + aw - 10, "Sign in to Ammqr", INK_PRIMARY, 248);
                text.draw_clipped(fb, FontKind::SansRegular, 10, ax + 54, ay + 32, ax + aw - 10, "Sync, Keychain & Seals", INK_SECONDARY, 220);
            }
        }

        // 11 Crisp Silver-White (`#CBD5E1`) Monochrome Categories in 3 Airy Groups
        let mut ry = wy + 154;
        for (gi, group) in [
            SettingsCategory::SIDEBAR_GROUP_1.as_slice(),
            SettingsCategory::SIDEBAR_GROUP_2.as_slice(),
            SettingsCategory::SIDEBAR_GROUP_3.as_slice(),
        ]
        .iter()
        .enumerate()
        {
            if gi > 0 {
                fill_rect_alpha(fb, wx + 18, ry - 6, sb_w - 36, 1, HAIRLINE, 18);
                ry += 4;
            }
            for &cat in *group {
                let active = self.category == cat;
                if active {
                    // Cool translucent Glacier Blue active fill `rgba(10, 132, 255, 0.18)`
                    fill_rounded_rect(fb, wx + 12, ry, sb_w - 24, 28, 7.0, GLACIER_BLUE, 46);
                    draw_rounded_border(fb, wx + 12, ry, sb_w - 24, 28, 7.0, ICE_CYAN, 72);
                }
                let ic_col = if active { ICE_CYAN } else { SILVER_ICON };
                let ic_a = if active { 255 } else { 242 };
                let icx = (wx + 27) as f32;
                let icy = (ry + 14) as f32;
                Self::draw_category_icon(fb, cat, icx, icy, ic_col, ic_a);

                let font = if active { FontKind::SansSemiBold } else { FontKind::SansRegular };
                text.draw_clipped(
                    fb,
                    font,
                    12,
                    wx + 44,
                    ry + 7,
                    wx + sb_w - 18,
                    cat.title(),
                    if active { 0xFFFFFF } else { PLATINUM_METAL },
                    if active { 255 } else { 242 },
                );
                ry += 30;
            }
            ry += 10;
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
    ) {
        let can_back = !self.history_back.is_empty() || self.subpage != SettingsSubpage::Root;
        let can_fwd = !self.history_fwd.is_empty();

        // Back `‹` & Forward `›` history buttons
        let bx = sx + 22;
        let by = wy + 13;
        fill_rounded_rect(fb, bx, by, 24, 24, 6.0, 0x202028, if can_back { 210 } else { 90 });
        draw_sym_chevron_left(fb, (bx + 12) as f32, (by + 12) as f32, if can_back { INK_PRIMARY } else { INK_TERTIARY }, 220);

        let fx = bx + 30;
        fill_rounded_rect(fb, fx, by, 24, 24, 6.0, 0x202028, if can_fwd { 210 } else { 90 });
        draw_sym_chevron_right(fb, (fx + 12) as f32, (by + 12) as f32, if can_fwd { INK_PRIMARY } else { INK_TERTIARY }, 220);

        // Title (`20px` SemiBold)
        let title = if self.subpage != SettingsSubpage::Root {
            self.subpage.title()
        } else {
            self.category.title()
        };
        text.draw_clipped(fb, FontKind::SansSemiBold, 19, fx + 36, wy + 13, sx + sw - 24, title, INK_PRIMARY, 252);
        fill_rect_alpha(fb, sx, wy + 48, sw, 1, HAIRLINE, 12);
    }

    // --- SettingsKit Primitives ---

    fn draw_card_frame(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, h: i32) {
        fill_rounded_rect(fb, x, y, w, h, 12.0, BG_CARD, 252);
        draw_rounded_border(fb, x, y, w, h, 12.0, HAIRLINE, 18);
    }

    fn draw_row_divider(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32) {
        fill_rect_alpha(fb, x + 16, y, w - 32, 1, DIVIDER, 225);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row_highlight(&self, fb: &mut [u8; FB_LEN], row_id: &str, x: i32, y: i32, w: i32, h: i32, acc: u32) {
        if self.highlight_row == Some(row_id) && self.highlight_ttl_ms > 0 {
            let a = ((self.highlight_ttl_ms.min(900) * 65) / 900) as u8;
            fill_rounded_rect(fb, x + 2, y + 2, w - 4, h - 4, 9.0, acc, a);
            draw_rounded_border(fb, x + 2, y + 2, w - 4, h - 4, 9.0, acc, a.saturating_mul(2));
        }
    }

    fn draw_toggle(fb: &mut [u8; FB_LEN], x: i32, y: i32, on: bool, acc: u32) {
        let track = if on { acc } else { 0x333D4D };
        fill_rounded_rect(fb, x, y, 38, 22, 11.0, track, 255);
        if on {
            draw_rounded_border(fb, x, y, 38, 22, 11.0, ICE_CYAN, 155);
        } else {
            draw_rounded_border(fb, x, y, 38, 22, 11.0, HAIRLINE, 28);
        }
        let kx = if on { x + 27 } else { x + 11 };
        fill_aa_circle(fb, kx as f32, (y + 11) as f32, 8.2, 0xFFFFFF, 255);
    }

    /// Re-paints true-color elements (`Appearance` Dark/Light/Auto preview cards & pure white toggle knobs)
    /// cleanly on top after Glacier Light surface remapping so preview thumbnails never invert!
    pub fn draw_light_true_color_overlays(
        &self,
        fb: &mut [u8; FB_LEN],
        wx: i32,
        wy: i32,
        ww: i32,
    ) {
        if self.category == SettingsCategory::Appearance {
            let stage_x = wx + 240;
            let stage_w = ww - 240;
            let cw = (stage_w - 64).min(560);
            let cx = stage_x + (stage_w - cw) / 2;
            let cy = wy + 60;
            let themes = [
                (AppearanceTheme::Dark, 0x0F172A, 0x1E293B),
                (AppearanceTheme::Light, 0xE2EEF9, 0xFFFFFF),
                (AppearanceTheme::Auto, 0x0F172A, 0xE8F2FC),
            ];
            for (i, (th, bg_top, bg_card)) in themes.iter().enumerate() {
                let tx = cx + cw - 282 + (i as i32) * 90;
                let ty = cy + 12;
                let sel = self.store.theme == *th;
                fill_rounded_rect(fb, tx, ty, 82, 48, 8.0, *bg_top, 255);
                if *th == AppearanceTheme::Auto {
                    fill_rounded_rect(fb, tx + 41, ty, 41, 48, 6.0, 0xE2EEF9, 255);
                }
                fill_rounded_rect(fb, tx + 8, ty + 12, 66, 28, 4.0, *bg_card, 255);
                fill_rounded_rect(fb, tx + 13, ty + 17, 22, 5, 2.5, GLACIER_BLUE, 240);
                draw_rounded_border(fb, tx, ty, 82, 48, 8.0, if sel { 0x0284C7 } else { 0xCBD5E1 }, if sel { 245 } else { 180 });
            }
            // Crisp pure white toggle knobs on Appearance toggles
            let y2 = cy + 176;
            Self::draw_toggle(fb, cx + cw - 54, y2 + 12, self.store.window_translucency, GLACIER_BLUE);
            Self::draw_toggle(fb, cx + cw - 54, y2 + 114, self.store.dock_auto_hide, GLACIER_BLUE);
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
        acc: u32,
        row_id: &str,
    ) {
        self.draw_row_highlight(fb, row_id, x, y, w, h, acc);
        if let Some(sub) = subtitle {
            text.draw_clipped(fb, FontKind::SansRegular, 13, x + 16, y + 9, x + w - 68, title, INK_PRIMARY, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 11, x + 16, y + 27, x + w - 68, sub, INK_SECONDARY, 220);
        } else {
            text.draw_clipped(fb, FontKind::SansRegular, 13, x + 16, y + (h - 14) / 2, x + w - 68, title, INK_PRIMARY, 250);
        }
        Self::draw_toggle(fb, x + w - 54, y + (h - 22) / 2, on, acc);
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
        acc: u32,
        row_id: &str,
    ) {
        self.draw_row_highlight(fb, row_id, x, y, w, h, acc);
        let right_reserve = if right_val.is_some() { 145 } else { 36 };
        if let Some(sub) = subtitle {
            text.draw_clipped(fb, FontKind::SansRegular, 13, x + 16, y + 9, x + w - right_reserve, title, INK_PRIMARY, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 11, x + 16, y + 27, x + w - right_reserve, sub, INK_SECONDARY, 220);
        } else {
            text.draw_clipped(fb, FontKind::SansRegular, 13, x + 16, y + (h - 14) / 2, x + w - right_reserve, title, INK_PRIMARY, 250);
        }
        if let Some(rv) = right_val {
            let rw = text.measure(FontKind::SansRegular, 12, rv);
            text.draw(fb, FontKind::SansRegular, 12, x + w - 30 - rw, y + (h - 13) / 2, rv, INK_SECONDARY, 225);
        }
        draw_sym_chevron_right(fb, (x + w - 18) as f32, (y + h / 2) as f32, INK_SECONDARY, 200);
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
        acc: u32,
    ) {
        let bg = if primary { acc } else { 0x263142 };
        fill_rounded_rect(fb, x, y, w, h, 8.0, bg, 252);
        if primary {
            draw_rounded_border(fb, x, y, w, h, 8.0, ICE_CYAN, 120);
        } else {
            draw_rounded_border(fb, x, y, w, h, 8.0, HAIRLINE, 36);
        }
        let lw = text.measure(FontKind::SansRegular, 12, label);
        text.draw(
            fb,
            FontKind::SansRegular,
            12,
            x + (w - lw) / 2,
            y + (h - 13) / 2,
            label,
            0xFFFFFF,
            255,
        );
    }

    fn draw_slider(fb: &mut [u8; FB_LEN], x: i32, y: i32, w: i32, pct: f32, acc: u32) {
        fill_rounded_rect(fb, x, y + 7, w, 4, 2.0, 0x32323D, 255);
        let fw = ((w as f32) * pct.clamp(0.0, 1.0)).round() as i32;
        if fw > 2 {
            fill_rounded_rect(fb, x, y + 7, fw, 4, 2.0, acc, 255);
        }
        let kx = x + fw.clamp(8, w - 8);
        fill_aa_circle(fb, kx as f32, (y + 9) as f32, 7.5, 0xFFFFFF, 255);
    }

    // =========================================================================
    // 1. AMMQR ACCOUNT & 12 AMMQR SEALS
    // =========================================================================

    fn draw_account_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        acc: u32,
    ) {
        if self.subpage == SettingsSubpage::AccountSeals {
            self.draw_seals_gallery_subpage(fb, text, cx, cy, cw, acc);
            return;
        }

        match &self.account {
            AccountSession::SignedOut | AccountSession::PairingPending(_) => {
                // Calm, dignified, optional Ammqr ID welcome card (ZERO pressure!)
                Self::draw_card_frame(fb, cx, cy, cw, 224);
                let mx = (cx + cw / 2) as f32;
                fill_aa_circle(fb, mx, (cy + 50) as f32, 26.0, 0x162438, 255);
                draw_rounded_border(fb, cx + cw / 2 - 26, cy + 24, 52, 52, 26.0, ICE_CYAN, 185);
                draw_sym_user(fb, mx, (cy + 50) as f32, PLATINUM_METAL, 245);

                let h1 = "Sign in with Ammqr ID";
                let w1 = text.measure(FontKind::SansSemiBold, 16, h1);
                text.draw(fb, FontKind::SansSemiBold, 16, cx + (cw - w1) / 2, cy + 92, h1, INK_PRIMARY, 252);

                let sub = "Optional end-to-end encrypted sync, Keychain, System Blueprint & Seals.";
                let ws = text.measure(FontKind::SansRegular, 12, sub);
                text.draw_clipped(fb, FontKind::SansRegular, 12, cx + ((cw - ws) / 2).max(16), cy + 118, cx + cw - 16, sub, INK_SECONDARY, 230);

                let sub2 = "Ammqr OS works 100% locally without an account.";
                let ws2 = text.measure(FontKind::SansRegular, 11, sub2);
                text.draw(fb, FontKind::SansRegular, 11, cx + (cw - ws2) / 2, cy + 138, sub2, INK_TERTIARY, 225);

                Self::draw_pill_btn(fb, text, cx + cw / 2 - 134, cy + 168, 128, 32, "Pair with Code", true, acc);
                Self::draw_pill_btn(fb, text, cx + cw / 2 + 6, cy + 168, 128, 32, "Email Sign In", false, acc);

                // Still allow exploring local offline Seals right away!
                let cy2 = cy + 240;
                Self::draw_card_frame(fb, cx, cy2, cw, 128);
                self.draw_seals_summary_block(fb, text, cx, cy2, cw, acc);
            }
            AccountSession::SignedIn(user) => {
                // Header Strip (`52px`): Large `Ammqr ID` left + `Ammar (@ammar)` & star crest right
                text.draw(fb, FontKind::SansSemiBold, 22, cx + 2, cy + 4, "Ammqr ID", INK_PRIMARY, 255);
                let profile_url = format!("ammqr.org/u/{}", user.username);
                text.draw(fb, FontKind::SansRegular, 11, cx + 4, cy + 32, &profile_url, ICE_CYAN, 235);

                // Right-aligned Identity Badge (`Sign Out` + `Ammar / @ammar` + platinum/blue crest)
                Self::draw_pill_btn(fb, text, cx + cw - 206, cy + 14, 70, 24, "Sign Out", false, acc);
                let dn_w = text.measure(FontKind::SansSemiBold, 13, &user.display_name);
                text.draw(fb, FontKind::SansSemiBold, 13, cx + cw - 52 - dn_w, cy + 8, &user.display_name, INK_PRIMARY, 255);
                let handle = format!("@{}", user.username);
                let hw = text.measure(FontKind::SansRegular, 11, &handle);
                text.draw(fb, FontKind::SansRegular, 11, cx + cw - 52 - hw, cy + 27, &handle, INK_SECONDARY, 235);

                let avx = (cx + cw - 22) as f32;
                let avy = (cy + 25) as f32;
                fill_aa_circle(fb, avx, avy, 20.0, 0x152236, 255);
                fill_aa_circle(fb, avx, avy, 16.0, 0x1E3554, 245);
                draw_rounded_border(fb, cx + cw - 42, cy + 5, 40, 40, 20.0, ICE_CYAN, 225);
                draw_sym_diamond(fb, avx, avy, 8.2, PLATINUM_METAL, 255);
                draw_sym_diamond(fb, avx, avy, 3.8, ICE_CYAN, 255);

                // Card 1: Encrypted Sync (`190px`)
                let y2 = cy + 60;
                Self::draw_card_frame(fb, cx, y2, cw, 190);
                text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, y2 + 9, "Encrypted Sync", INK_PRIMARY, 252);
                let sync_sub = if self.sync_in_progress_ms > 0 {
                    "Encrypting locally...".to_string()
                } else {
                    String::from("End-to-end encrypted with your personal key")
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y2 + 26, cx + cw - 104, &sync_sub, INK_SECONDARY, 230);
                Self::draw_pill_btn(fb, text, cx + cw - 92, y2 + 11, 76, 24, "Sync Now", false, acc);
                Self::draw_row_divider(fb, cx, y2 + 46, cw);

                let rows: [(&str, bool, &str, bool); 4] = [
                    ("System Preferences", user.sync_toggles.preferences_and_shortcuts, "sync_prefs", false),
                    ("Keychain & SSH", user.sync_toggles.keychain_and_ssh_keys, "sync_keys", false),
                    ("Notes", user.sync_toggles.notes, "sync_notes", false),
                    ("System Blueprint", user.sync_toggles.system_blueprint, "sync_bp", true),
                ];
                for (i, (lbl, on, id, show_restore)) in rows.iter().enumerate() {
                    let ry = y2 + 46 + (i as i32) * 36;
                    if i > 0 {
                        Self::draw_row_divider(fb, cx, ry, cw);
                    }
                    self.draw_row_highlight(fb, id, cx, ry, cw, 36, acc);
                    // Crisp silver-blue category glyph
                    let gx = (cx + 26) as f32;
                    let gy = (ry + 18) as f32;
                    match i {
                        0 => draw_sym_general(fb, gx, gy, SILVER_ICON, 235),
                        1 => draw_icon_lock(fb, gx, gy, ICE_CYAN, 235),
                        2 => draw_sym_diamond(fb, gx, gy, 5.2, PLATINUM_METAL, 235),
                        _ => draw_sym_display(fb, gx, gy, ICE_CYAN, 235),
                    }
                    let right_clip = if *show_restore { cx + cw - 168 } else { cx + cw - 68 };
                    text.draw_clipped(fb, FontKind::SansRegular, 13, cx + 44, ry + 11, right_clip, lbl, INK_PRIMARY, 250);
                    if *show_restore {
                        let btn_lbl = if self.blueprint_restored { "Restored" } else { "Restore Apps" };
                        Self::draw_pill_btn(fb, text, cx + cw - 162, ry + 6, 96, 24, btn_lbl, false, acc);
                    }
                    Self::draw_toggle(fb, cx + cw - 54, ry + 7, *on, acc);
                }

                // Card 2: Achievements & Seals (`128px`, 4 Brushed Platinum & Sapphire Blue Seals)
                let y3 = y2 + 202;
                Self::draw_card_frame(fb, cx, y3, cw, 128);
                self.draw_seals_summary_block(fb, text, cx, y3, cw, acc);

                // Card 3: Your Devices (`88px`)
                let y4 = y3 + 140;
                Self::draw_card_frame(fb, cx, y4, cw, 88);
                text.draw(fb, FontKind::SansSemiBold, 12, cx + 16, y4 + 10, "Your Devices", INK_PRIMARY, 250);
                for (i, dev) in user.devices.iter().take(2).enumerate() {
                    let ry = y4 + 34 + (i as i32) * 24;
                    let line = format!("{}  ·  {}", dev.name, dev.status_label);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, cx + 16, ry + 2, cx + cw - 90, &line, INK_PRIMARY, 242);
                    if !dev.is_current {
                        text.draw(fb, FontKind::SansRegular, 11, cx + cw - 62, ry + 3, "Remove", INK_SECONDARY, 220);
                    }
                }
            }
        }
    }

    fn draw_seals_summary_block(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        y: i32,
        cw: i32,
        acc: u32,
    ) {
        self.draw_row_highlight(fb, "seals", cx, y, cw, 128, acc);
        let cnt = self.achievements.unlocked_count();
        text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, y + 12, "Achievements & Seals", INK_PRIMARY, 252);
        let stat = format!("({cnt} of 12 Unlocked)");
        text.draw(fb, FontKind::SansRegular, 11, cx + 170, y + 13, &stat, ICE_CYAN, 238);
        text.draw(fb, FontKind::SansRegular, 12, cx + cw - 78, y + 12, "View All", INK_SECONDARY, 235);
        draw_sym_chevron_right(fb, (cx + cw - 18) as f32, (y + 18) as f32, SILVER_ICON, 220);

        // Showcase 4 signature ribbon-less Brushed Platinum & Sapphire Blue geometric seals!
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
            let mcol = Self::seal_metal_rgb(meta.metal);
            draw_sym_signet_seal(fb, mid_x as f32, (y + 66) as f32, 22.0, *id as u8, mcol, unlocked);
            let short_name = match id {
                SealId::BareMetalSovereign => "Bare-Metal",
                _ => meta.name,
            };
            let nw = text.measure(FontKind::SansRegular, 11, short_name);
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                11,
                (mid_x - nw / 2).max(sx + 2),
                y + 98,
                sx + slot_w - 2,
                short_name,
                if unlocked { INK_PRIMARY } else { INK_TERTIARY },
                248,
            );
            let lw = text.measure(FontKind::SansRegular, 9, meta.latin);
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                9,
                (mid_x - lw / 2).max(sx + 2),
                y + 112,
                sx + slot_w - 2,
                meta.latin,
                if unlocked { ICE_CYAN } else { INK_TERTIARY },
                215,
            );
        }
    }

    fn draw_seals_gallery_subpage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        acc: u32,
    ) {
        // Header strip: count + subtle notification toggle
        Self::draw_card_frame(fb, cx, cy, cw, 46);
        let sub = format!("{} of 12 engineering seals earned  ·  Ed25519 verified", self.achievements.unlocked_count());
        self.draw_toggle_row(
            fb,
            text,
            cx,
            cy,
            cw,
            46,
            "Seal Unlock Notifications",
            Some(&sub),
            self.achievements.notifications_enabled,
            acc,
            "seals_notif",
        );

        // 3 × 4 Engraved Metallic Signet Grid
        let gy = cy + 58;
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
            let mcol = Self::seal_metal_rgb(meta.metal);

            fill_rounded_rect(fb, x, y, card_w, card_h, 11.0, if selected { BG_CARD_ALT } else { BG_CARD }, 252);
            draw_rounded_border(
                fb,
                x,
                y,
                card_w,
                card_h,
                11.0,
                if unlocked { mcol } else { HAIRLINE },
                if selected { 150 } else if unlocked { 64 } else { 18 },
            );
            draw_sym_signet_seal(fb, (x + 28) as f32, (y + 34) as f32, 18.0, *id as u8, mcol, unlocked);
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, x + 54, y + 17, x + card_w - 8, meta.name, if unlocked { INK_PRIMARY } else { INK_SECONDARY }, 248);
            text.draw_clipped(fb, FontKind::SansRegular, 10, x + 54, y + 34, x + card_w - 8, meta.latin, if unlocked { mcol } else { INK_TERTIARY }, 220);
            let status_txt = if let Some(u) = self.achievements.get_unlocked(*id) {
                format!("Unlocked · {}", u.unlocked_at)
            } else {
                String::from("Locked")
            };
            text.draw_clipped(fb, FontKind::SansRegular, 10, x + 12, y + 62, x + card_w - 10, &status_txt, if unlocked { INK_SECONDARY } else { INK_TERTIARY }, 215);
        }

        // Selected seal detail footer
        let fy = gy + 4 * (card_h + gap) + 4;
        let sel_meta = SealId::ALL[self.selected_seal_idx.min(11)].meta();
        fill_rounded_rect(fb, cx, fy, cw, 38, 10.0, 0x1A1A20, 235);
        draw_rounded_border(fb, cx, fy, cw, 38, 10.0, HAIRLINE, 16);
        let detail = format!("{} ({}) — {}", sel_meta.name, sel_meta.latin, sel_meta.criterion);
        text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 14, fy + 12, cx + cw - 14, &detail, INK_SECONDARY, 235);
    }

    fn seal_metal_rgb(m: SealMetal) -> u32 {
        match m {
            SealMetal::Gold => GLACIER_BLUE,
            SealMetal::Silver => PLATINUM_METAL,
            SealMetal::Titanium => ICE_CYAN,
        }
    }

    // =========================================================================
    // 2. WI-FI & NETWORK
    // =========================================================================

    fn draw_wifi_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        if self.subpage == SettingsSubpage::WifiDetails {
            Self::draw_card_frame(fb, cx, cy, cw, 196);
            // Configure IP Segmented Row (`DHCP` | `Manual`)
            text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 16, "Configure IPv4", INK_PRIMARY, 250);
            let sx = cx + cw - 166;
            fill_rounded_rect(fb, sx, cy + 10, 150, 26, 7.0, 0x15151B, 250);
            fill_rounded_rect(fb, if self.store.ip_mode_dhcp { sx + 2 } else { sx + 76 }, cy + 12, 72, 22, 6.0, 0x2F2F3B, 255);
            text.draw(fb, FontKind::SansRegular, 11, sx + 21, cy + 17, "DHCP", if self.store.ip_mode_dhcp { INK_PRIMARY } else { INK_SECONDARY }, 245);
            text.draw(fb, FontKind::SansRegular, 11, sx + 92, cy + 17, "Manual", if !self.store.ip_mode_dhcp { INK_PRIMARY } else { INK_SECONDARY }, 245);

            Self::draw_row_divider(fb, cx, cy + 48, cw);
            text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 63, "IP Address", INK_PRIMARY, 248);
            let ip_w = text.measure(FontKind::SansRegular, 12, &self.store.manual_ip);
            text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - ip_w, cy + 64, &self.store.manual_ip, INK_SECONDARY, 235);

            Self::draw_row_divider(fb, cx, cy + 96, cw);
            self.draw_row_highlight(fb, "dns_servers", cx, cy + 96, cw, 48, acc);
            text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 112, "DNS Servers", INK_PRIMARY, 248);
            let dns_w = text.measure(FontKind::SansRegular, 12, &self.store.dns_servers);
            text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - dns_w, cy + 113, &self.store.dns_servers, INK_SECONDARY, 235);

            Self::draw_row_divider(fb, cx, cy + 144, cw);
            text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 160, "Proxies", INK_PRIMARY, 248);
            let pw = text.measure(FontKind::SansRegular, 12, &self.store.proxy_mode);
            text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - pw, cy + 161, &self.store.proxy_mode, INK_SECONDARY, 235);
            return;
        }

        // Section: Connections — Wi-Fi toggle + Active Network (IP/DNS strictly hidden inside Details...)
        text.draw(fb, FontKind::SansRegular, 11, cx + 6, cy, "Connections", INK_SECONDARY, 220);
        let y1 = cy + 18;
        Self::draw_card_frame(fb, cx, y1, cw, if self.store.wifi_enabled { 108 } else { 52 });
        let status = if self.store.wifi_enabled {
            "Connected"
        } else {
            "Off"
        };
        self.draw_toggle_row(fb, text, cx, y1, cw, 52, "Wi-Fi", Some(status), self.store.wifi_enabled, acc, "wifi");
        if self.store.wifi_enabled {
            Self::draw_row_divider(fb, cx, y1 + 52, cw);
            fill_aa_circle(fb, (cx + 22) as f32, (y1 + 80) as f32, 4.0, STATUS_GREEN, 250);
            let active_ssid = self.store.wifi_networks.iter().find(|n| n.connected).map(|n| n.ssid.as_str()).unwrap_or("Ammqr Studio 6GHz");
            text.draw(fb, FontKind::SansRegular, 13, cx + 34, y1 + 72, active_ssid, INK_PRIMARY, 252);
            draw_icon_lock(fb, (cx + cw - 134) as f32, (y1 + 80) as f32, SILVER_ICON, 225);
            draw_sym_wifi(fb, (cx + cw - 112) as f32, (y1 + 80) as f32, ICE_CYAN, 240);
            Self::draw_pill_btn(fb, text, cx + cw - 92, y1 + 67, 76, 26, "Details...", false, acc);

            // Card 2: Other Networks
            let y2 = y1 + 130;
            text.draw(fb, FontKind::SansRegular, 11, cx + 6, y2 - 18, "Other Networks", INK_SECONDARY, 220);
            let others: Vec<_> = self.store.wifi_networks.iter().filter(|n| !n.connected).collect();
            Self::draw_card_frame(fb, cx, y2, cw, (others.len() as i32) * 46);
            for (i, net) in others.iter().enumerate() {
                let ry = y2 + (i as i32) * 46;
                if i > 0 {
                    Self::draw_row_divider(fb, cx, ry, cw);
                }
                draw_sym_wifi(fb, (cx + 24) as f32, (ry + 23) as f32, SILVER_ICON, 230);
                text.draw(fb, FontKind::SansRegular, 13, cx + 44, ry + 15, &net.ssid, INK_PRIMARY, 248);
                if net.secured {
                    draw_icon_lock(fb, (cx + cw - 84) as f32, (ry + 23) as f32, SILVER_ICON, 210);
                }
                let sec = if net.secured { "Connect" } else { "Open" };
                text.draw(fb, FontKind::SansRegular, 12, cx + cw - 66, ry + 16, sec, INK_SECONDARY, 220);
            }
        }
    }

    fn draw_network_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        Self::draw_card_frame(fb, cx, cy, cw, 184);
        self.draw_nav_row(fb, text, cx, cy, cw, 46, "Wi-Fi", None, Some(if self.store.wifi_enabled { "Connected" } else { "Off" }), acc, "net_wifi");
        Self::draw_row_divider(fb, cx, cy + 46, cw);
        self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, "Ethernet", None, Some("Not Connected"), acc, "net_eth");
        Self::draw_row_divider(fb, cx, cy + 92, cw);
        self.draw_toggle_row(fb, text, cx, cy + 92, cw, 46, "Firewall", Some("Block incoming unauthorized connections"), self.store.firewall_enabled, acc, "net_fw");
        Self::draw_row_divider(fb, cx, cy + 138, cw);
        self.draw_toggle_row(fb, text, cx, cy + 138, cw, 46, "VPN", Some(if self.store.vpn_connected { "Connected" } else { "Disconnected" }), self.store.vpn_connected, acc, "net_vpn");
    }

    // =========================================================================
    // 3. BLUETOOTH
    // =========================================================================

    fn draw_bluetooth_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        Self::draw_card_frame(fb, cx, cy, cw, 52);
        let sub = if self.store.bluetooth_enabled {
            format!("Discoverable as “{}”", self.store.device_name)
        } else {
            String::from("Off")
        };
        self.draw_toggle_row(fb, text, cx, cy, cw, 52, "Bluetooth", Some(&sub), self.store.bluetooth_enabled, acc, "bluetooth");

        if !self.store.bluetooth_enabled {
            return;
        }
        let paired: Vec<_> = self.store.bt_devices.iter().filter(|d| d.paired).collect();
        let y2 = cy + 78;
        text.draw(fb, FontKind::SansRegular, 12, cx + 6, y2 - 20, "My Devices", INK_SECONDARY, 215);
        Self::draw_card_frame(fb, cx, y2, cw, (paired.len() as i32) * 52);
        for (i, d) in paired.iter().enumerate() {
            let ry = y2 + (i as i32) * 52;
            if i > 0 {
                Self::draw_row_divider(fb, cx, ry, cw);
            }
            text.draw(fb, FontKind::SansRegular, 13, cx + 16, ry + 10, &d.name, INK_PRIMARY, 250);
            let sub = if d.connected {
                format!("Connected  ·  Battery {}%", d.battery_pct)
            } else {
                String::from("Not Connected")
            };
            text.draw(fb, FontKind::SansRegular, 11, cx + 16, ry + 28, &sub, if d.connected { STATUS_GREEN } else { INK_SECONDARY }, 225);
            Self::draw_pill_btn(
                fb,
                text,
                cx + cw - 104,
                ry + 13,
                88,
                26,
                if d.connected { "Disconnect" } else { "Connect" },
                false,
                acc,
            );
        }

        let others: Vec<_> = self.store.bt_devices.iter().filter(|d| !d.paired).collect();
        if !others.is_empty() {
            let y3 = y2 + (paired.len() as i32) * 52 + 30;
            text.draw(fb, FontKind::SansRegular, 12, cx + 6, y3 - 20, "Other Devices", INK_SECONDARY, 215);
            Self::draw_card_frame(fb, cx, y3, cw, (others.len() as i32) * 46);
            for (i, d) in others.iter().enumerate() {
                let ry = y3 + (i as i32) * 46;
                text.draw(fb, FontKind::SansRegular, 13, cx + 16, ry + 15, &d.name, INK_PRIMARY, 240);
                Self::draw_pill_btn(fb, text, cx + cw - 86, ry + 10, 70, 26, "Connect", false, acc);
            }
        }
    }

    // =========================================================================
    // 4. GENERAL + SUBPAGES (About, Storage, Language, Startup, Default Apps, Recovery)
    // =========================================================================

    fn draw_general_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        match self.subpage {
            SettingsSubpage::GeneralAbout => {
                Self::draw_card_frame(fb, cx, cy, cw, 276);
                let rows = [
                    ("Name", self.store.device_name.as_str()),
                    ("OS Build", "Ammqr OS 1.0 (v4.7.0)"),
                    ("Processor", "x86_64 · LeanCore Framekernel"),
                    ("Memory", "68 MiB Active / 16 GiB"),
                    ("Graphics", "Prism Compositor · Wayland"),
                    ("Storage", "256 GB AQFS Encrypted"),
                ];
                for (i, (k, v)) in rows.iter().enumerate() {
                    let ry = cy + (i as i32) * 46;
                    if i > 0 {
                        Self::draw_row_divider(fb, cx, ry, cw);
                    }
                    text.draw(fb, FontKind::SansRegular, 13, cx + 16, ry + 15, k, INK_PRIMARY, 250);
                    let vw = text.measure(FontKind::SansRegular, 12, v);
                    text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - vw, ry + 16, v, INK_SECONDARY, 235);
                }
            }
            SettingsSubpage::GeneralStorage => {
                // Blue-toned Category Bar (`Apps | Docs | System | Available`)
                Self::draw_card_frame(fb, cx, cy, cw, 136);
                let used = self.store.storage_apps_gb + self.store.storage_docs_gb + self.store.storage_system_gb;
                let avail = self.store.storage_available_gb();
                text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, cy + 16, "Ammqr HD", INK_PRIMARY, 252);
                let u_lbl = format!("{avail} GB available of {} GB", self.store.storage_total_gb);
                let uw = text.measure(FontKind::SansRegular, 12, &u_lbl);
                text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - uw, cy + 16, &u_lbl, INK_SECONDARY, 230);

                let bx = cx + 16;
                let by = cy + 48;
                let bw = cw - 32;
                let tot = self.store.storage_total_gb.max(1) as i32;
                fill_rounded_rect(fb, bx, by, bw, 18, 6.0, 0x242F40, 255);
                let w_apps = ((self.store.storage_apps_gb as i32) * bw / tot).max(16);
                let w_docs = ((self.store.storage_docs_gb as i32) * bw / tot).max(16);
                let w_sys = ((self.store.storage_system_gb as i32) * bw / tot).max(12);
                fill_rounded_rect(fb, bx, by, w_apps, 18, 6.0, GLACIER_BLUE, 255);
                fill_rect_alpha(fb, bx + w_apps + 2, by, w_docs, 18, ICE_CYAN, 255);
                fill_rect_alpha(fb, bx + w_apps + w_docs + 4, by, w_sys, 18, SILVER_ICON, 255);

                // Clean blue-silver legend row
                let legend = [
                    ("Apps", self.store.storage_apps_gb, GLACIER_BLUE),
                    ("Docs", self.store.storage_docs_gb, ICE_CYAN),
                    ("System", self.store.storage_system_gb, SILVER_ICON),
                    ("Available", avail, 0x475569),
                ];
                for (i, (lbl, gb, col)) in legend.iter().enumerate() {
                    let lx = bx + (i as i32) * (bw / 4);
                    fill_aa_circle(fb, (lx + 5) as f32, (by + 42) as f32, 4.0, *col, 252);
                    let t = format!("{lbl} ({gb} GB)");
                    text.draw(fb, FontKind::SansRegular, 11, lx + 14, by + 35, &t, INK_SECONDARY, 235);
                }
                let _ = used;

                // Optimization card
                let y2 = cy + 152;
                Self::draw_card_frame(fb, cx, y2, cw, 112);
                self.draw_toggle_row(
                    fb,
                    text,
                    cx,
                    y2,
                    cw,
                    54,
                    "Empty Trash Automatically",
                    Some("Remove items that have been in the Trash for more than 30 days"),
                    self.store.auto_empty_trash_30d,
                    acc,
                    "storage_trash",
                );
                Self::draw_row_divider(fb, cx, y2 + 54, cw);
                text.draw(fb, FontKind::SansRegular, 13, cx + 16, y2 + 64, "Optimize Storage", INK_PRIMARY, 252);
                let opt_sub = format!("Deduplicated {} MB across snapshots", self.store.storage_dedupe_saved_mb);
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, y2 + 83, &opt_sub, INK_SECONDARY, 225);
                Self::draw_pill_btn(fb, text, cx + cw - 134, y2 + 69, 118, 28, "Optimize Storage", false, acc);
            }
            SettingsSubpage::GeneralLanguage => {
                Self::draw_card_frame(fb, cx, cy, cw, 92);
                self.draw_nav_row(fb, text, cx, cy, cw, 46, "Preferred Language", None, Some(self.store.language_label()), acc, "lang");
                Self::draw_row_divider(fb, cx, cy + 46, cw);
                self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, "Region", None, Some(self.store.region_label()), acc, "region");
            }
            SettingsSubpage::GeneralStartupItems => {
                Self::draw_card_frame(fb, cx, cy, cw, (self.store.startup_items.len() as i32) * 46);
                for (i, (name, on)) in self.store.startup_items.iter().enumerate() {
                    let ry = cy + (i as i32) * 46;
                    if i > 0 {
                        Self::draw_row_divider(fb, cx, ry, cw);
                    }
                    self.draw_toggle_row(fb, text, cx, ry, cw, 46, name, None, *on, acc, "startup");
                }
            }
            SettingsSubpage::GeneralDefaultApps => {
                Self::draw_card_frame(fb, cx, cy, cw, 138);
                self.draw_nav_row(fb, text, cx, cy, cw, 46, "Default Web Browser", None, Some(&self.store.default_browser), acc, "def_web");
                Self::draw_row_divider(fb, cx, cy + 46, cw);
                self.draw_nav_row(fb, text, cx, cy + 46, cw, 46, "Default Code Editor", None, Some(&self.store.default_editor), acc, "def_ed");
                Self::draw_row_divider(fb, cx, cy + 92, cw);
                self.draw_nav_row(fb, text, cx, cy + 92, cw, 46, "Default Terminal", None, Some(&self.store.default_terminal), acc, "def_term");
            }
            SettingsSubpage::GeneralRecovery => {
                Self::draw_card_frame(fb, cx, cy, cw, 124);
                self.draw_row_highlight(fb, "blueprint", cx, cy, cw, 62, acc);
                text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 12, "System Blueprint", INK_PRIMARY, 250);
                let bp_sub = if self.blueprint_restored {
                    "6 apps & preferences verified and restored"
                } else {
                    "Restore your installed apps and preferences on any device"
                };
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 31, bp_sub, INK_SECONDARY, 220);
                Self::draw_pill_btn(fb, text, cx + cw - 156, cy + 17, 140, 28, "Restore Blueprint", false, acc);

                Self::draw_row_divider(fb, cx, cy + 62, cw);
                text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 74, "System Snapshot", INK_PRIMARY, 250);
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, cy + 93, cx + cw - 170, &self.store.last_snapshot_label, INK_SECONDARY, 220);
                Self::draw_pill_btn(fb, text, cx + cw - 156, cy + 79, 140, 28, "Restore Snapshot", false, acc);
            }
            _ => {
                // Root General view: About & Storage Card + System Preferences Card
                text.draw(fb, FontKind::SansRegular, 11, cx + 6, cy, "About & Storage", INK_SECONDARY, 220);
                let y1 = cy + 18;
                Self::draw_card_frame(fb, cx, y1, cw, 196);
                self.draw_nav_row(
                    fb,
                    text,
                    cx,
                    y1,
                    cw,
                    52,
                    "About This Device",
                    Some("Processor, Memory, Graphics, OS Build"),
                    Some("Ammqr OS 1.0"),
                    acc,
                    "about",
                );
                Self::draw_row_divider(fb, cx, y1 + 52, cw);

                // Inline Storage row (`h = 86`) with blue-toned `Apps` / `Docs` / `System` bar + `[Optimize Storage]`
                let sy = y1 + 52;
                self.draw_row_highlight(fb, "storage", cx, sy, cw, 86, acc);
                text.draw(fb, FontKind::SansRegular, 13, cx + 16, sy + 12, "Storage", INK_PRIMARY, 252);
                let avail = self.store.storage_available_gb();
                let av_lbl = format!("{avail} GB free of {} GB", self.store.storage_total_gb);
                text.draw(fb, FontKind::SansRegular, 11, cx + 76, sy + 14, &av_lbl, INK_SECONDARY, 225);
                Self::draw_pill_btn(fb, text, cx + cw - 142, sy + 9, 112, 24, "Optimize Storage", false, acc);
                draw_sym_chevron_right(fb, (cx + cw - 18) as f32, (sy + 21) as f32, SILVER_ICON, 210);

                let bx = cx + 16;
                let by = sy + 42;
                let bw = cw - 32;
                let tot = self.store.storage_total_gb.max(1) as i32;
                fill_rounded_rect(fb, bx, by, bw, 12, 5.0, 0x253042, 255);
                let w_apps = ((self.store.storage_apps_gb as i32) * bw / tot).max(20);
                let w_docs = ((self.store.storage_docs_gb as i32) * bw / tot).max(24);
                let w_sys = ((self.store.storage_system_gb as i32) * bw / tot).max(16);
                fill_rounded_rect(fb, bx, by, w_apps, 12, 5.0, GLACIER_BLUE, 255);
                fill_rect_alpha(fb, bx + w_apps + 2, by, w_docs, 12, ICE_CYAN, 255);
                fill_rect_alpha(fb, bx + w_apps + w_docs + 4, by, w_sys, 12, SILVER_ICON, 255);

                let mini_leg = [
                    ("Apps", GLACIER_BLUE),
                    ("Docs", ICE_CYAN),
                    ("System", SILVER_ICON),
                ];
                for (i, (lbl, col)) in mini_leg.iter().enumerate() {
                    let lx = bx + (i as i32) * 86;
                    fill_aa_circle(fb, (lx + 4) as f32, (by + 25) as f32, 3.4, *col, 250);
                    text.draw(fb, FontKind::SansRegular, 10, lx + 12, by + 19, lbl, INK_SECONDARY, 230);
                }

                // System Recovery row (`h = 58`)
                let ry_rec = y1 + 138;
                Self::draw_row_divider(fb, cx, ry_rec, cw);
                self.draw_row_highlight(fb, "blueprint", cx, ry_rec, cw, 58, acc);
                text.draw(fb, FontKind::SansRegular, 13, cx + 16, ry_rec + 11, "System Recovery", INK_PRIMARY, 252);
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, ry_rec + 30, "Restore previous snapshot", INK_SECONDARY, 225);
                Self::draw_pill_btn(fb, text, cx + cw - 102, ry_rec + 16, 86, 26, "Restore...", false, acc);

                // Card 2: Language & Region, Startup Items, Default Apps, Run Setup Studio
                let y2 = y1 + 212;
                Self::draw_card_frame(fb, cx, y2, cw, 184);
                let enabled_cnt = format!(
                    "{} enabled",
                    self.store.startup_items.iter().filter(|x| x.1).count()
                );
                let rows: [(&str, &str, &str); 4] = [
                    ("Language & Region", self.store.language_label(), "lang"),
                    ("Startup Items", enabled_cnt.as_str(), "startup"),
                    ("Default Apps", self.store.default_browser.as_str(), "def_apps"),
                    ("Run Setup Studio", "7-Step OOBE", "setup_studio"),
                ];
                for (i, (title, val, id)) in rows.iter().enumerate() {
                    let ry = y2 + (i as i32) * 46;
                    if i > 0 {
                        Self::draw_row_divider(fb, cx, ry, cw);
                    }
                    self.draw_nav_row(fb, text, cx, ry, cw, 46, title, None, Some(val), acc, id);
                }
            }
        }
    }

    // =========================================================================
    // 5. APPEARANCE
    // =========================================================================

    fn draw_appearance_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        // Card 1: Theme & Accent (`Midnight Dark` / `Glacier White` / `Auto`)
        Self::draw_card_frame(fb, cx, cy, cw, 162);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 14, "Appearance", INK_PRIMARY, 252);
        let themes = [
            (AppearanceTheme::Dark, "Midnight Dark", 0x0F1520, 0x1B2638),
            (AppearanceTheme::Light, "Glacier White", 0xE2EEF9, 0xFFFFFF),
            (AppearanceTheme::Auto, "Auto", 0x131D2C, 0xE8F2FC),
        ];
        for (i, (th, lbl, bg_top, bg_card)) in themes.iter().enumerate() {
            let tx = cx + cw - 282 + (i as i32) * 90;
            let ty = cy + 12;
            let sel = self.store.theme == *th;
            fill_rounded_rect(fb, tx, ty, 82, 48, 8.0, *bg_top, 255);
            if *th == AppearanceTheme::Auto {
                fill_rounded_rect(fb, tx + 41, ty, 41, 48, 6.0, 0xE2EEF9, 255);
            }
            fill_rounded_rect(fb, tx + 8, ty + 12, 66, 28, 4.0, *bg_card, 255);
            fill_rounded_rect(fb, tx + 13, ty + 17, 22, 5, 2.5, GLACIER_BLUE, 235);
            draw_rounded_border(fb, tx, ty, 82, 48, 8.0, if sel { ICE_CYAN } else { HAIRLINE }, if sel { 240 } else { 42 });
            let lw = text.measure(FontKind::SansRegular, 10, lbl);
            text.draw(fb, FontKind::SansRegular, 10, tx + (82 - lw) / 2, ty + 54, lbl, if sel { INK_PRIMARY } else { INK_SECONDARY }, 242);
        }

        Self::draw_row_divider(fb, cx, cy + 96, cw);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 112, "Accent Color", INK_PRIMARY, 252);
        text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 131, self.store.accent.label(), ICE_CYAN, 235);
        let accents = [
            AccentChoice::Blue,
            AccentChoice::AmberGold,
            AccentChoice::DefaultSilver,
        ];
        for (i, ch) in accents.iter().enumerate() {
            let sx = (cx + cw - 98 + (i as i32) * 34) as f32;
            let sy = (cy + 128) as f32;
            fill_aa_circle(fb, sx, sy, 10.0, ch.rgb(), 255);
            if self.store.accent == *ch {
                draw_rounded_border(fb, (sx - 13.0) as i32, (sy - 13.0) as i32, 26, 26, 13.0, INK_PRIMARY, 235);
            }
        }

        // Card 2: Window Translucency, Dock Size slider, Dock Auto-hide
        let y2 = cy + 176;
        Self::draw_card_frame(fb, cx, y2, cw, 150);
        self.draw_toggle_row(fb, text, cx, y2, cw, 48, "Window Translucency", None, self.store.window_translucency, acc, "translucency");
        Self::draw_row_divider(fb, cx, y2 + 48, cw);
        self.draw_row_highlight(fb, "dock_size", cx, y2 + 48, cw, 54, acc);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, y2 + 57, "Dock Icon Size", INK_PRIMARY, 252);
        let sz_lbl = format!("{} px", self.store.dock_icon_size);
        let sw = text.measure(FontKind::SansRegular, 11, &sz_lbl);
        text.draw(fb, FontKind::SansRegular, 11, cx + cw - 16 - sw, y2 + 58, &sz_lbl, INK_SECONDARY, 230);
        let pct = (self.store.dock_icon_size.saturating_sub(36) as f32) / 28.0;
        Self::draw_slider(fb, cx + 16, y2 + 78, cw - 32, pct, acc);

        Self::draw_row_divider(fb, cx, y2 + 102, cw);
        self.draw_toggle_row(fb, text, cx, y2 + 102, cw, 48, "Automatically hide and show the Dock", None, self.store.dock_auto_hide, acc, "dock_hide");

        // Card 3: Wallpaper Horizontal Miniature Gallery (zero yellow/gold!)
        let y3 = y2 + 164;
        Self::draw_card_frame(fb, cx, y3, cw, 98);
        text.draw(fb, FontKind::SansRegular, 12, cx + 16, y3 + 12, "Wallpaper", INK_PRIMARY, 250);
        let walls: [(&str, u32, u32); 5] = [
            ("Obsidian", 0x0F1520, 0x263B57),
            ("Platinum", 0x1A212D, 0x4F5E73),
            ("Glacier", 0x0A1B30, 0x1E65B0),
            ("Arctic", 0x0E1F2F, 0x2A83B8),
            ("Deep Sea", 0x0A1A22, 0x1D576A),
        ];
        let ww_card = (cw - 32 - 40) / 5;
        for (i, (lbl, c1, c2)) in walls.iter().enumerate() {
            let wx0 = cx + 16 + (i as i32) * (ww_card + 10);
            let wy0 = y3 + 34;
            let sel = self.store.wallpaper_idx == i;
            fill_rounded_rect(fb, wx0, wy0, ww_card, 40, 7.0, *c1, 255);
            fill_rounded_rect(fb, wx0 + 8, wy0 + 16, ww_card - 16, 18, 4.0, *c2, 195);
            draw_rounded_border(fb, wx0, wy0, ww_card, 40, 7.0, if sel { ICE_CYAN } else { HAIRLINE }, if sel { 240 } else { 28 });
            let lw = text.measure(FontKind::SansRegular, 10, lbl);
            text.draw(fb, FontKind::SansRegular, 10, wx0 + (ww_card - lw) / 2, wy0 + 44, lbl, if sel { INK_PRIMARY } else { INK_SECONDARY }, 230);
        }
    }

    // =========================================================================
    // 6. DISPLAYS (Glacier Blue 1/2 Arrangement + Visual Scaling Mockups + Hz)
    // =========================================================================

    fn draw_displays_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        // Card 1: Interactive Multi-Monitor Glacier Blue Arrangement Canvas (`152px`)
        Self::draw_card_frame(fb, cx, cy, cw, 152);
        text.draw(fb, FontKind::SansRegular, 12, cx + 16, cy + 12, "Arrangement", INK_PRIMARY, 250);
        text.draw(fb, FontKind::SansRegular, 11, cx + cw - 208, cy + 12, "Drag Display 2 to reposition", INK_SECONDARY, 220);

        // Primary Display `1` (luminous Glacier Blue monitor + brushed platinum stand!)
        let m1_x = cx + cw / 2 - 126;
        let m1_y = cy + 38;
        // Monitor stand base & neck
        fill_rounded_rect(fb, m1_x + 48, m1_y + 78, 28, 14, 3.0, 0x94A3B8, 235);
        fill_rounded_rect(fb, m1_x + 36, m1_y + 90, 52, 6, 3.0, PLATINUM_METAL, 240);
        // Display 1 screen
        fill_rounded_rect(fb, m1_x, m1_y, 124, 80, 8.0, 0x195B9E, 255);
        fill_rounded_rect(fb, m1_x + 3, m1_y + 3, 118, 74, 6.0, 0x3A95DF, 245);
        fill_rect_alpha(fb, m1_x + 8, m1_y + 8, 108, 6, 0xBAE6FD, 215);
        draw_rounded_border(fb, m1_x, m1_y, 124, 80, 8.0, 0x93C5FD, 245);
        let n1w = text.measure(FontKind::SansSemiBold, 20, "1");
        text.draw(fb, FontKind::SansSemiBold, 20, m1_x + (124 - n1w) / 2, m1_y + 24, "1", 0xFFFFFF, 255);
        let s1w = text.measure(FontKind::SansRegular, 10, "Built-in · 2560 × 1440");
        text.draw(fb, FontKind::SansRegular, 10, m1_x + (124 - s1w) / 2, m1_y + 54, "Built-in · 2560 × 1440", 0xE0F2FE, 240);

        // Secondary Draggable Display `2`
        let m2_x = (m1_x + self.store.secondary_monitor_dx).clamp(cx + 24, cx + cw - 128);
        let m2_y = (m1_y + 12 + self.store.secondary_monitor_dy).clamp(cy + 34, cy + 78);
        fill_rounded_rect(fb, m2_x, m2_y, 108, 66, 8.0, 0x164E8A, 255);
        fill_rounded_rect(fb, m2_x + 3, m2_y + 3, 102, 60, 6.0, 0x2F85CE, 240);
        draw_rounded_border(fb, m2_x, m2_y, 108, 66, 8.0, 0x7DD3FC, 235);
        let n2w = text.measure(FontKind::SansSemiBold, 18, "2");
        text.draw(fb, FontKind::SansSemiBold, 18, m2_x + (108 - n2w) / 2, m2_y + 16, "2", 0xFFFFFF, 255);
        let s2w = text.measure(FontKind::SansRegular, 10, "Studio 4K");
        text.draw(fb, FontKind::SansRegular, 10, m2_x + (108 - s2w) / 2, m2_y + 42, "Studio 4K", 0xE0F2FE, 235);

        // Card 2: Scaling Visual Window Mockups + Refresh Rate + Night Warmth (`228px`)
        let y2 = cy + 166;
        Self::draw_card_frame(fb, cx, y2, cw, 228);
        self.draw_row_highlight(fb, "display_scale", cx, y2, cw, 126, acc);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, y2 + 12, "Scaling", INK_PRIMARY, 252);
        let scales = ["Larger Text", "Default", "More Space"];
        let sw = (cw - 32 - 24) / 3;
        for (i, lbl) in scales.iter().enumerate() {
            let sx = cx + 16 + (i as i32) * (sw + 12);
            let sy = y2 + 36;
            let sel = self.store.display_scale_idx == i;
            // Miniature desktop mockup window inside each scaling card
            let mx = sx + (sw - 96) / 2;
            let my = sy + 2;
            fill_rounded_rect(fb, mx, my, 96, 56, 8.0, if sel { 0x182C46 } else { 0x151B24 }, 255);
            draw_rounded_border(fb, mx, my, 96, 56, 8.0, if sel { ICE_CYAN } else { HAIRLINE }, if sel { 245 } else { 42 });
            // Window dots + proportionally scaled text preview lines
            for d in 0..3 {
                fill_aa_circle(fb, (mx + 10 + d * 7) as f32, (my + 9) as f32, 2.0, if sel { ICE_CYAN } else { SILVER_ICON }, 215);
            }
            fill_rect_alpha(fb, mx + 6, my + 16, 84, 1, HAIRLINE, 28);
            match i {
                0 => {
                    // Larger Text: big bold bars
                    fill_rounded_rect(fb, mx + 12, my + 24, 62, 6, 3.0, PLATINUM_METAL, 230);
                    fill_rounded_rect(fb, mx + 12, my + 36, 46, 5, 2.5, INK_SECONDARY, 200);
                }
                1 => {
                    // Default: balanced medium bars
                    fill_rounded_rect(fb, mx + 12, my + 23, 56, 4, 2.0, PLATINUM_METAL, 240);
                    fill_rounded_rect(fb, mx + 12, my + 32, 70, 3, 1.5, ICE_CYAN, 215);
                    fill_rounded_rect(fb, mx + 12, my + 40, 48, 3, 1.5, INK_SECONDARY, 205);
                }
                _ => {
                    // More Space: compact crisp grid
                    fill_rounded_rect(fb, mx + 10, my + 22, 34, 3, 1.5, PLATINUM_METAL, 215);
                    fill_rounded_rect(fb, mx + 50, my + 22, 34, 3, 1.5, INK_SECONDARY, 190);
                    fill_rounded_rect(fb, mx + 10, my + 30, 74, 2, 1.0, INK_SECONDARY, 185);
                    fill_rounded_rect(fb, mx + 10, my + 37, 66, 2, 1.0, INK_SECONDARY, 175);
                    fill_rounded_rect(fb, mx + 10, my + 44, 52, 2, 1.0, INK_SECONDARY, 165);
                }
            }
            let lw = text.measure(FontKind::SansRegular, 11, lbl);
            text.draw(fb, if sel { FontKind::SansSemiBold } else { FontKind::SansRegular }, 11, sx + (sw - lw) / 2, sy + 64, lbl, if sel { 0xFFFFFF } else { INK_SECONDARY }, 245);
        }

        Self::draw_row_divider(fb, cx, y2 + 126, cw);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, y2 + 143, "Refresh Rate", INK_PRIMARY, 252);
        let rates = [60u16, 120, 144];
        let seg_x = cx + cw - 204;
        fill_rounded_rect(fb, seg_x, y2 + 137, 188, 28, 7.0, 0x131822, 252);
        draw_rounded_border(fb, seg_x, y2 + 137, 188, 28, 7.0, HAIRLINE, 22);
        for (i, hz) in rates.iter().enumerate() {
            let bx = seg_x + 2 + (i as i32) * 61;
            let sel = self.store.refresh_rate_hz == *hz;
            if sel {
                fill_rounded_rect(fb, bx, y2 + 139, 60, 24, 6.0, GLACIER_BLUE, 235);
            }
            let lbl = format!("{hz} Hz");
            let lw = text.measure(FontKind::SansRegular, 11, &lbl);
            text.draw(fb, FontKind::SansRegular, 11, bx + (60 - lw) / 2, y2 + 145, &lbl, if sel { 0xFFFFFF } else { INK_SECONDARY }, 248);
        }

        Self::draw_row_divider(fb, cx, y2 + 176, cw);
        self.draw_toggle_row(fb, text, cx, y2 + 176, cw, 52, "Night Warmth", Some("Warmer display colors after sunset"), self.store.night_warmth, acc, "night");

        // 15-second Auto-Revert Safety Banner (only visible when scale was just changed!)
        if self.store.revert_countdown_secs > 0 {
            let by = y2 + 240;
            fill_rounded_rect(fb, cx, by, cw, 48, 10.0, 0x15253A, 252);
            draw_rounded_border(fb, cx, by, cw, 48, 10.0, ICE_CYAN, 175);
            let msg = format!("Keep this display scale? Reverting in {}s...", self.store.revert_countdown_secs);
            text.draw(fb, FontKind::SansRegular, 12, cx + 16, by + 16, &msg, INK_PRIMARY, 252);
            Self::draw_pill_btn(fb, text, cx + cw - 178, by + 11, 72, 26, "Revert", false, acc);
            Self::draw_pill_btn(fb, text, cx + cw - 98, by + 11, 82, 26, "Keep", true, acc);
        }
    }

    // =========================================================================
    // 7. SOUND
    // =========================================================================

    fn draw_sound_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        Self::draw_card_frame(fb, cx, cy, cw, 224);
        self.draw_row_highlight(fb, "sound", cx, cy, cw, 62, acc);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 12, "Output Volume", INK_PRIMARY, 250);
        let vl = format!("{}%", self.store.output_volume);
        let vw = text.measure(FontKind::SansRegular, 12, &vl);
        text.draw(fb, FontKind::SansRegular, 12, cx + cw - 16 - vw, cy + 13, &vl, INK_SECONDARY, 230);
        Self::draw_slider(fb, cx + 16, cy + 36, cw - 32, (self.store.output_volume as f32) / 100.0, acc);

        Self::draw_row_divider(fb, cx, cy + 64, cw);
        self.draw_nav_row(fb, text, cx, cy + 64, cw, 46, "Output Device", None, Some(self.store.output_device_label()), acc, "out_dev");
        Self::draw_row_divider(fb, cx, cy + 110, cw);
        self.draw_nav_row(fb, text, cx, cy + 110, cw, 46, "Input Device", None, Some(self.store.input_device_label()), acc, "in_dev");

        // Live Microphone Input Level Meter
        Self::draw_row_divider(fb, cx, cy + 156, cw);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 166, "Input Level", INK_PRIMARY, 248);
        let segs = 16;
        let lit = ((self.store.mic_level_pct as usize) * segs) / 100;
        let mx = cx + cw - 16 - segs as i32 * 10;
        for i in 0..segs {
            let col = if i < lit { acc } else { 0x2F2F39 };
            fill_rounded_rect(fb, mx + (i as i32) * 10, cy + 170, 6, 10, 2.0, col, 245);
        }
        text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 188, "Live microphone signal", INK_SECONDARY, 210);

        let y2 = cy + 238;
        Self::draw_card_frame(fb, cx, y2, cw, 48);
        self.draw_toggle_row(fb, text, cx, y2, cw, 48, "Play user interface sound effects", None, self.store.ui_sound_effects, acc, "ui_sfx");
    }

    // =========================================================================
    // 8. KEYBOARD & MOUSE
    // =========================================================================

    fn draw_keyboard_mouse_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        if self.subpage == SettingsSubpage::KeyboardShortcuts {
            let items = [
                ("Global Search", "Cmd + Space"),
                ("Connect to Server (Files)", "Cmd + K"),
                ("Split View Dual Pane (Files)", "Cmd + D"),
                ("New Tab (Files / Terminal)", "Cmd + T"),
                ("Quick Preview (Files)", "Space"),
                ("Save Active File (Code)", "Cmd + S"),
            ];
            Self::draw_card_frame(fb, cx, cy, cw, (items.len() as i32) * 46);
            for (i, (lbl, keys)) in items.iter().enumerate() {
                let ry = cy + (i as i32) * 46;
                if i > 0 {
                    Self::draw_row_divider(fb, cx, ry, cw);
                }
                text.draw(fb, FontKind::SansRegular, 13, cx + 16, ry + 15, lbl, INK_PRIMARY, 248);
                let kw = text.measure(FontKind::SansRegular, 11, keys) + 18;
                fill_rounded_rect(fb, cx + cw - 16 - kw, ry + 11, kw, 24, 6.0, 0x282832, 245);
                draw_rounded_border(fb, cx + cw - 16 - kw, ry + 11, kw, 24, 6.0, HAIRLINE, 20);
                text.draw(fb, FontKind::SansRegular, 11, cx + cw - 16 - kw + 9, ry + 16, keys, INK_PRIMARY, 235);
            }
            return;
        }

        Self::draw_card_frame(fb, cx, cy, cw, 250);
        text.draw(fb, FontKind::SansRegular, 13, cx + 16, cy + 12, "Key Repeat Rate", INK_PRIMARY, 250);
        Self::draw_slider(fb, cx + 16, cy + 36, cw - 32, (self.store.key_repeat_rate as f32) / 10.0, acc);

        Self::draw_row_divider(fb, cx, cy + 64, cw);
        self.draw_nav_row(fb, text, cx, cy + 64, cw, 46, "Keyboard Layout", None, Some(self.store.keyboard_layout_label()), acc, "kbd_layout");
        Self::draw_row_divider(fb, cx, cy + 110, cw);
        self.draw_toggle_row(fb, text, cx, cy + 110, cw, 46, "Natural Scrolling", None, self.store.natural_scrolling, acc, "nat_scroll");
        Self::draw_row_divider(fb, cx, cy + 156, cw);
        self.draw_toggle_row(fb, text, cx, cy + 156, cw, 46, "Tap to Click", None, self.store.tap_to_click, acc, "tap_click");
        Self::draw_row_divider(fb, cx, cy + 202, cw);
        self.draw_nav_row(fb, text, cx, cy + 202, cw, 48, "Keyboard Shortcuts", None, Some("6 shortcuts"), acc, "shortcuts");
    }

    // =========================================================================
    // 9. POWER
    // =========================================================================

    fn draw_power_stage(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, cx: i32, cy: i32, cw: i32, acc: u32) {
        // Card 1: Battery % + 12-hour monochrome discharge graph
        Self::draw_card_frame(fb, cx, cy, cw, 132);
        self.draw_row_highlight(fb, "power", cx, cy, cw, 132, acc);
        let pct_txt = format!("{}%", self.store.battery_pct);
        text.draw(fb, FontKind::SansSemiBold, 22, cx + 16, cy + 14, &pct_txt, INK_PRIMARY, 252);
        text.draw(fb, FontKind::SansRegular, 12, cx + 76, cy + 21, "Battery  ·  Estimated 9h 40m remaining", INK_SECONDARY, 225);

        let gx = cx + 16;
        let gy = cy + 56;
        let gw = cw - 32;
        let gh = 58;
        let col_w = gw / 12;
        for (i, &val) in self.store.battery_history.iter().enumerate() {
            let bh = ((val as i32) * (gh - 8) / 100).max(6);
            let bx = gx + (i as i32) * col_w + 4;
            let by = gy + gh - bh;
            fill_rounded_rect(fb, bx, by, (col_w - 10).max(8), bh, 4.0, if i == 11 { STATUS_GREEN } else { 0x454552 }, 235);
        }

        // Card 2: Low Power Mode, Display Sleep, 80% Charge Limit
        let y2 = cy + 148;
        Self::draw_card_frame(fb, cx, y2, cw, 146);
        self.draw_toggle_row(fb, text, cx, y2, cw, 48, "Low Power Mode", Some("Reduce energy usage to extend battery life"), self.store.low_power_mode, acc, "low_pwr");
        Self::draw_row_divider(fb, cx, y2 + 48, cw);
        self.draw_nav_row(fb, text, cx, y2 + 48, cw, 48, "Turn display off after", None, Some(self.store.display_sleep_label()), acc, "disp_sleep");
        Self::draw_row_divider(fb, cx, y2 + 96, cw);
        self.draw_toggle_row(fb, text, cx, y2 + 96, cw, 50, "Limit Charge to 80%", Some("Preserve long-term battery health on desktop power"), self.store.limit_charge_80, acc, "limit_80");
    }

    // =========================================================================
    // 10. PRIVACY & SECURITY (+ SSH Keys + App Permissions + Open Telemetry Commons)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_privacy_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        acc: u32,
        ctx: &SettingsViewContext,
    ) {
        match self.subpage {
            SettingsSubpage::PrivacySshKeys => {
                Self::draw_card_frame(fb, cx, cy, cw, 240);
                self.draw_row_highlight(fb, "ssh_keys", cx, cy, cw, 62, acc);
                text.draw(fb, FontKind::SansSemiBold, 13, cx + 16, cy + 14, "System Keychain SSH Keys", INK_PRIMARY, 250);
                let sub = format!("{} Ed25519 key(s) loaded in ssh-agent", ctx.ssh_keys.len());
                text.draw(fb, FontKind::SansRegular, 11, cx + 16, cy + 33, &sub, INK_SECONDARY, 225);
                Self::draw_pill_btn(fb, text, cx + cw - 240, cy + 16, 108, 28, "Generate Key", true, acc);
                Self::draw_pill_btn(fb, text, cx + cw - 124, cy + 16, 108, 28, "Copy Public", false, acc);

                Self::draw_row_divider(fb, cx, cy + 62, cw);
                for (i, (name, fp, _pub)) in ctx.ssh_keys.iter().take(3).enumerate() {
                    let ry = cy + 68 + (i as i32) * 54;
                    if i > 0 {
                        Self::draw_row_divider(fb, cx, ry, cw);
                    }
                    text.draw(fb, FontKind::SansRegular, 13, cx + 16, ry + 8, name, INK_PRIMARY, 248);
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 16, ry + 28, cx + cw - 20, fp, INK_SECONDARY, 220);
                }
            }
            SettingsSubpage::PrivacyAppPermissions => {
                Self::draw_card_frame(fb, cx, cy, cw, 232);
                text.draw(fb, FontKind::SansRegular, 12, cx + 16, cy + 12, "Select Application", INK_SECONDARY, 220);
                for (i, app) in self.store.app_permissions.iter().enumerate() {
                    let bx = cx + 16 + (i as i32) * 94;
                    let sel = self.selected_perm_app == i;
                    fill_rounded_rect(fb, bx, cy + 34, 86, 28, 7.0, if sel { acc } else { 0x262630 }, 245);
                    let lw = text.measure(FontKind::SansRegular, 12, &app.app_name);
                    text.draw(fb, FontKind::SansRegular, 12, bx + (86 - lw) / 2, cy + 41, &app.app_name, INK_PRIMARY, 248);
                }
                if let Some(app) = self.store.app_permissions.get(self.selected_perm_app) {
                    Self::draw_row_divider(fb, cx, cy + 74, cw);
                    self.draw_toggle_row(fb, text, cx, cy + 74, cw, 52, "Network Access", Some("Allow outbound internet and local network sockets"), app.network_access, acc, "perm_net");
                    Self::draw_row_divider(fb, cx, cy + 126, cw);
                    self.draw_toggle_row(fb, text, cx, cy + 126, cw, 52, "Files & Folders", Some("Read and write documents in your home folder"), app.files_and_folders, acc, "perm_files");
                    Self::draw_row_divider(fb, cx, cy + 178, cw);
                    self.draw_toggle_row(fb, text, cx, cy + 178, cw, 52, "Camera & Microphone", Some("Access capture hardware when app is active"), app.camera_and_mic, acc, "perm_cam");
                }
            }
            SettingsSubpage::PrivacyTelemetryPool => {
                // Card 1: Master Opt-In Toggle (STRICT DEFAULT = OFF, 0 Bytes!)
                Self::draw_card_frame(fb, cx, cy, cw, 114);
                self.draw_row_highlight(fb, "telemetry_pool", cx, cy, cw, 62, acc);
                self.draw_toggle_row(
                    fb,
                    text,
                    cx,
                    cy,
                    cw,
                    62,
                    "Contribute to Open Telemetry Pool",
                    Some(if self.telemetry.enabled {
                        "Active  ·  Anonymous blind token  ·  Published openly at ammqr.org/telemetry"
                    } else {
                        "Off by default. Zero bytes leave this device unless you opt in."
                    }),
                    self.telemetry.enabled,
                    acc,
                    "telemetry_pool",
                );
                Self::draw_row_divider(fb, cx, cy + 62, cw);
                let token_line = format!(
                    "Blind Token: {}  ·  Unlinked from Ammqr Account",
                    self.telemetry.blind_token
                );
                text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 16, cy + 80, cx + cw - 16, &token_line, INK_SECONDARY, 225);

                // Card 2: 3 Granular Opt-In Controls
                let y2 = cy + 130;
                Self::draw_card_frame(fb, cx, y2, cw, 156);
                self.draw_toggle_row(
                    fb,
                    text,
                    cx,
                    y2,
                    cw,
                    52,
                    "Hardware Compatibility Profile",
                    Some("CPU architecture, GPU PCI ID and display refresh rate"),
                    self.telemetry.enabled && self.telemetry.hw_profile,
                    acc,
                    "tlm_hw",
                );
                Self::draw_row_divider(fb, cx, y2 + 52, cw);
                self.draw_toggle_row(
                    fb,
                    text,
                    cx,
                    y2 + 52,
                    cw,
                    52,
                    "Crash & Compatibility Reports",
                    Some("Scrubbed error codes only — paths, usernames & IPs stripped"),
                    self.telemetry.enabled && self.telemetry.crash_compat,
                    acc,
                    "tlm_crash",
                );
                Self::draw_row_divider(fb, cx, y2 + 104, cw);
                self.draw_toggle_row(
                    fb,
                    text,
                    cx,
                    y2 + 104,
                    cw,
                    52,
                    "LeanCore Performance Metrics",
                    Some("Boot time, idle RAM footprint and frame pacing"),
                    self.telemetry.enabled && self.telemetry.leancore_metrics,
                    acc,
                    "tlm_perf",
                );

                // Card 3: Radical Transparency Actions (`Inspect Outgoing Payload...` & `Delete Contributed Data`)
                let y3 = y2 + 172;
                Self::draw_card_frame(fb, cx, y3, cw, 64);
                Self::draw_pill_btn(fb, text, cx + 16, y3 + 17, 210, 30, "Inspect Outgoing Payload...", true, acc);
                Self::draw_pill_btn(fb, text, cx + cw - 196, y3 + 17, 180, 30, "Delete Contributed Data", false, acc);
            }
            _ => {
                // Section 1: System Protection (`Disk Encryption`, `Firewall`, `SSH Keys ›`)
                text.draw(fb, FontKind::SansRegular, 11, cx + 6, cy, "System Protection", INK_SECONDARY, 220);
                let y1 = cy + 18;
                Self::draw_card_frame(fb, cx, y1, cw, 162);

                // Row 1: Disk Encryption
                self.draw_row_highlight(fb, "disk_enc", cx, y1, cw, 54, acc);
                fill_rounded_rect(fb, cx + 14, y1 + 14, 26, 26, 7.0, 0x253042, 245);
                draw_icon_lock(fb, (cx + 27) as f32, (y1 + 27) as f32, PLATINUM_METAL, 248);
                text.draw_clipped(fb, FontKind::SansRegular, 13, cx + 50, y1 + 10, cx + cw - 68, "Disk Encryption", INK_PRIMARY, 252);
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 50, y1 + 29, cx + cw - 68, "AQFS volume is encrypted", INK_SECONDARY, 228);
                Self::draw_toggle(fb, cx + cw - 54, y1 + 16, self.store.disk_encryption, acc);

                // Row 2: Firewall
                Self::draw_row_divider(fb, cx, y1 + 54, cw);
                self.draw_row_highlight(fb, "firewall", cx, y1 + 54, cw, 54, acc);
                fill_rounded_rect(fb, cx + 14, y1 + 68, 26, 26, 7.0, 0x153052, 245);
                draw_sym_shield(fb, (cx + 27) as f32, (y1 + 81) as f32, ICE_CYAN, 252);
                text.draw_clipped(fb, FontKind::SansRegular, 13, cx + 50, y1 + 64, cx + cw - 68, "Firewall", INK_PRIMARY, 252);
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 50, y1 + 83, cx + cw - 68, "Block unauthorized incoming connections", INK_SECONDARY, 228);
                Self::draw_toggle(fb, cx + cw - 54, y1 + 70, self.store.firewall_enabled, acc);

                // Row 3: SSH Keys
                Self::draw_row_divider(fb, cx, y1 + 108, cw);
                self.draw_row_highlight(fb, "ssh_keys", cx, y1 + 108, cw, 54, acc);
                fill_rounded_rect(fb, cx + 14, y1 + 122, 26, 26, 7.0, 0x253042, 245);
                draw_sym_diamond(fb, (cx + 27) as f32, (y1 + 135) as f32, 5.2, SILVER_ICON, 245);
                text.draw_clipped(fb, FontKind::SansRegular, 13, cx + 50, y1 + 118, cx + cw - 110, "SSH Keys", INK_PRIMARY, 252);
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 50, y1 + 137, cx + cw - 110, "Manage Ed25519 keys", INK_SECONDARY, 228);
                let key_cnt = if ctx.ssh_keys.len() == 1 {
                    String::from("1 key")
                } else {
                    format!("{} keys", ctx.ssh_keys.len())
                };
                let kw = text.measure(FontKind::SansRegular, 12, &key_cnt);
                text.draw(fb, FontKind::SansRegular, 12, cx + cw - 30 - kw, y1 + 128, &key_cnt, INK_SECONDARY, 230);
                draw_sym_chevron_right(fb, (cx + cw - 18) as f32, (y1 + 135) as f32, SILVER_ICON, 215);

                // Section 2: App Permissions
                text.draw(fb, FontKind::SansRegular, 11, cx + 6, cy + 194, "App Permissions", INK_SECONDARY, 220);
                let y2 = cy + 212;
                Self::draw_card_frame(fb, cx, y2, cw, 56);
                self.draw_nav_row(
                    fb,
                    text,
                    cx,
                    y2,
                    cw,
                    56,
                    "App Permissions",
                    Some("Network Access · Files & Folders · Camera & Microphone"),
                    Some("4 apps"),
                    acc,
                    "app_permissions",
                );

                // Section 3: Telemetry Pool (Default OFF toggle + direct `[Inspect Payload...]`)
                text.draw(fb, FontKind::SansRegular, 11, cx + 6, cy + 282, "Telemetry Pool", INK_SECONDARY, 220);
                let y3 = cy + 300;
                Self::draw_card_frame(fb, cx, y3, cw, 92);
                self.draw_row_highlight(fb, "telemetry_pool", cx, y3, cw, 92, acc);
                fill_rounded_rect(fb, cx + 14, y3 + 14, 26, 26, 7.0, 0x253042, 245);
                draw_sym_server(fb, (cx + 27) as f32, (y3 + 27) as f32, SILVER_ICON, 245);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, cx + 50, y3 + 16, cx + cw - 72, "Analytics & Telemetry Pool", INK_PRIMARY, 252);
                Self::draw_toggle(fb, cx + cw - 54, y3 + 15, self.telemetry.enabled, acc);

                let tlm_sub = if self.telemetry.enabled {
                    "Opted in · Anonymous blind token · Zero PII"
                } else {
                    "100% Opt-in · 0 Bytes sent by default"
                };
                text.draw_clipped(fb, FontKind::SansRegular, 11, cx + 16, y3 + 58, cx + cw - 156, tlm_sub, INK_SECONDARY, 232);
                Self::draw_pill_btn(fb, text, cx + cw - 144, y3 + 52, 128, 26, "Inspect Payload...", false, acc);
            }
        }
    }

    // =========================================================================
    // 11. SOFTWARE UPDATE (Brushed Silver/Blue Emblem + 1 Button + 2 Rows ONLY!)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    fn draw_software_update_stage(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        cx: i32,
        cy: i32,
        cw: i32,
        acc: u32,
        ctx: &SettingsViewContext,
    ) {
        // Centered Brushed Platinum & Glacier Blue Circular Software Update Emblem
        draw_software_update_emblem(
            fb,
            (cx + cw / 2) as f32,
            (cy + 44) as f32,
            34.0,
            ctx.tick_ms,
            ctx.ota_checking || ctx.ota_updating,
        );

        // Card 1: Version & Update Status + Single Action Button (`y = cy + 94`, `h = 84`)
        let y1 = cy + 94;
        Self::draw_card_frame(fb, cx, y1, cw, 84);

        let (headline, sub, is_up_to_date) = if ctx.ota_updating {
            (
                "Installing Ammqr OS 1.1...",
                format!("Downloading & verifying... {}%", ctx.ota_progress.min(100)),
                false,
            )
        } else if ctx.ota_checking {
            (
                "Checking for updates...",
                String::from("Contacting Ammqr Update Server"),
                false,
            )
        } else if ctx.ota_available {
            (
                "Ammqr OS 1.1 is available",
                String::from("Stability improvements and security updates"),
                false,
            )
        } else {
            (
                "Ammqr OS 1.0",
                format!("Ammqr OS is up to date — Last checked: {}", ctx.last_checked),
                true,
            )
        };
        text.draw_clipped(fb, FontKind::SansSemiBold, 16, cx + 18, y1 + 18, cx + cw - 156, headline, INK_PRIMARY, 255);
        let sub_x = if is_up_to_date {
            // Crisp Glacier Cyan checkmark next to `Ammqr OS is up to date`
            let kx = (cx + 22) as f32;
            let ky = (y1 + 52) as f32;
            draw_aa_line(fb, kx - 3.5, ky, kx - 0.5, ky + 3.0, 1.1, ICE_CYAN, 250);
            draw_aa_line(fb, kx - 0.5, ky + 3.0, kx + 4.8, ky - 3.2, 1.1, ICE_CYAN, 250);
            cx + 34
        } else {
            cx + 18
        };
        text.draw_clipped(fb, FontKind::SansRegular, 11, sub_x, y1 + 46, cx + cw - 156, &sub, INK_SECONDARY, 235);

        let btn_lbl = if ctx.ota_updating {
            "Updating..."
        } else if ctx.ota_checking {
            "Checking..."
        } else if ctx.ota_available {
            "Update Now"
        } else {
            "Check for Updates"
        };
        Self::draw_pill_btn(
            fb,
            text,
            cx + cw - 146,
            y1 + 26,
            130,
            32,
            btn_lbl,
            ctx.ota_available && !ctx.ota_checking && !ctx.ota_updating,
            acc,
        );

        // Card 2: Strictly ONLY 2 Preferences Rows (`Automatic Updates` + `Beta Updates`)
        let y2 = cy + 194;
        Self::draw_card_frame(fb, cx, y2, cw, 112);
        self.draw_toggle_row(
            fb,
            text,
            cx,
            y2,
            cw,
            56,
            "Automatic Updates",
            Some("Download and install system updates automatically"),
            self.store.automatic_updates,
            acc,
            "auto_upd",
        );
        Self::draw_row_divider(fb, cx, y2 + 56, cw);

        self.draw_row_highlight(fb, "beta_updates", cx, y2 + 56, cw, 56, acc);
        text.draw_clipped(fb, FontKind::SansRegular, 13, cx + 16, y2 + 65, cx + cw - 166, "Beta Updates", INK_PRIMARY, 252);
        text.draw_clipped(
            fb,
            FontKind::SansRegular,
            11,
            cx + 16,
            y2 + 84,
            cx + cw - 166,
            "Get early access to upcoming Ammqr OS features",
            INK_SECONDARY,
            225,
        );
        let dd_w = 136;
        let dd_x = cx + cw - dd_w - 16;
        let dd_y = y2 + 70;
        fill_rounded_rect(fb, dd_x, dd_y, dd_w, 28, 7.0, 0x263142, 248);
        draw_rounded_border(fb, dd_x, dd_y, dd_w, 28, 7.0, HAIRLINE, 34);
        text.draw_clipped(fb, FontKind::SansRegular, 12, dd_x + 12, dd_y + 7, dd_x + dd_w - 22, self.store.beta_channel.label(), INK_PRIMARY, 250);
        draw_sym_chevron_down(fb, (dd_x + dd_w - 14) as f32, (dd_y + 14) as f32, SILVER_ICON, 225);

        if self.beta_dropdown_open {
            let py = dd_y + 32;
            draw_soft_shadow(fb, dd_x - 4, py, dd_w + 4, 92, 10.0);
            fill_rounded_rect(fb, dd_x - 4, py, dd_w + 4, 92, 10.0, 0x1D2634, 254);
            draw_rounded_border(fb, dd_x - 4, py, dd_w + 4, 92, 10.0, ICE_CYAN, 75);
            for (i, ch) in [BetaChannel::Off, BetaChannel::PublicBeta, BetaChannel::DeveloperBeta].iter().enumerate() {
                let oy = py + 5 + (i as i32) * 28;
                let sel = self.store.beta_channel == *ch;
                if sel {
                    fill_rounded_rect(fb, dd_x, oy, dd_w - 4, 24, 6.0, acc, 238);
                }
                text.draw(fb, FontKind::SansRegular, 12, dd_x + 10, oy + 5, ch.label(), INK_PRIMARY, 252);
            }
        }
    }

    // =========================================================================
    // FLOATING GLASS SHEETS (`Sign In` 400px & `Inspect Outgoing Payload...`)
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
        acc: u32,
    ) {
        let Some(ov) = &self.overlay else {
            return;
        };
        // Subtle dim scrim inside Settings window
        fill_rounded_rect(fb, wx, wy, ww, wh, 16.0, 0x06060A, 145);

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
                fill_vibrancy_glass(fb, blur, mx, my, mw, mh, 16.0, 0x1A1A22, 248, HAIRLINE, 32);

                let ttl = if *create_account { "Create Ammqr Account" } else { "Sign in to Ammqr" };
                let tw = text.measure(FontKind::SansSemiBold, 16, ttl);
                text.draw(fb, FontKind::SansSemiBold, 16, mx + (mw - tw) / 2, my + 22, ttl, INK_PRIMARY, 252);

                // Segmented Auth Switch (`Pair with Code` | `Email & Password`)
                let sx = mx + 28;
                let sy = my + 54;
                let sw = mw - 56;
                fill_rounded_rect(fb, sx, sy, sw, 30, 8.0, 0x121218, 250);
                fill_rounded_rect(fb, if !*mode_direct { sx + 2 } else { sx + sw / 2 }, sy + 2, sw / 2 - 2, 26, 7.0, 0x2C2C38, 255);
                let l1 = "Pair with Code";
                let l2 = "Email & Password";
                let w1 = text.measure(FontKind::SansRegular, 12, l1);
                let w2 = text.measure(FontKind::SansRegular, 12, l2);
                text.draw(fb, FontKind::SansRegular, 12, sx + (sw / 2 - w1) / 2, sy + 8, l1, if !*mode_direct { INK_PRIMARY } else { INK_SECONDARY }, 248);
                text.draw(fb, FontKind::SansRegular, 12, sx + sw / 2 + (sw / 2 - w2) / 2, sy + 8, l2, if *mode_direct { INK_PRIMARY } else { INK_SECONDARY }, 248);

                if !*mode_direct {
                    // Mode A: Crisp 11×11 Vector QR + `AQR-XXXX` code
                    let (code, url, matrix) = match &self.account {
                        AccountSession::PairingPending(ch) => (ch.user_code.as_str(), ch.verification_url.as_str(), &ch.qr_matrix),
                        _ => ("AQR-4209", "https://ammqr.org/activate?code=AQR-4209", &[0u8; 121]),
                    };
                    let qbox = 114;
                    let qx = mx + (mw - qbox) / 2;
                    let qy = my + 102;
                    fill_rounded_rect(fb, qx, qy, qbox, qbox, 10.0, 0xF5F5F7, 255);
                    let cell = 8;
                    let pad = (qbox - 11 * cell) / 2;
                    for gy in 0..11 {
                        for gx in 0..11 {
                            if matrix[gy * 11 + gx] == 1 {
                                fill_rect_alpha(fb, qx + pad + (gx as i32) * cell, qy + pad + (gy as i32) * cell, cell, cell, 0x111116, 255);
                            }
                        }
                    }

                    let cw_txt = text.measure(FontKind::MonoRegular, 20, code);
                    text.draw(fb, FontKind::MonoRegular, 20, mx + (mw - cw_txt) / 2, my + 228, code, ICE_CYAN, 252);
                    let hint = "Enter this code at ammqr.org/activate";
                    let hw = text.measure(FontKind::SansRegular, 12, hint);
                    text.draw(fb, FontKind::SansRegular, 12, mx + (mw - hw) / 2, my + 260, hint, INK_SECONDARY, 230);
                    let _ = url;

                    Self::draw_pill_btn(fb, text, mx + 28, my + mh - 52, 110, 32, "Cancel", false, acc);
                    Self::draw_pill_btn(fb, text, mx + mw - 188, my + mh - 52, 160, 32, "Complete Pairing", true, acc);
                } else {
                    // Mode B: Direct Email/Username + Password
                    text.draw(fb, FontKind::SansRegular, 12, mx + 28, my + 106, "Email or Username", INK_SECONDARY, 230);
                    fill_rounded_rect(fb, mx + 28, my + 126, mw - 56, 36, 8.0, 0x13131A, 255);
                    draw_rounded_border(fb, mx + 28, my + 126, mw - 56, 36, 8.0, if *active_field == 0 { acc } else { HAIRLINE }, if *active_field == 0 { 200 } else { 24 });
                    text.draw_clipped(fb, FontKind::SansRegular, 13, mx + 40, my + 137, mx + mw - 40, email_buf, INK_PRIMARY, 248);

                    text.draw(fb, FontKind::SansRegular, 12, mx + 28, my + 176, "Password", INK_SECONDARY, 230);
                    fill_rounded_rect(fb, mx + 28, my + 196, mw - 56, 36, 8.0, 0x13131A, 255);
                    draw_rounded_border(fb, mx + 28, my + 196, mw - 56, 36, 8.0, if *active_field == 1 { acc } else { HAIRLINE }, if *active_field == 1 { 200 } else { 24 });
                    let masked: String = pass_buf.chars().map(|_| '*').collect();
                    text.draw_clipped(fb, FontKind::SansRegular, 13, mx + 40, my + 207, mx + mw - 40, &masked, INK_PRIMARY, 248);

                    let note = "Stored securely inside your encrypted System Keychain.";
                    text.draw(fb, FontKind::SansRegular, 11, mx + 28, my + 248, note, INK_TERTIARY, 220);

                    let toggle_lbl = if *create_account { "Already have an account? Sign In" } else { "New to Ammqr? Create Account" };
                    text.draw(fb, FontKind::SansRegular, 11, mx + 28, my + 276, toggle_lbl, ICE_CYAN, 238);

                    Self::draw_pill_btn(fb, text, mx + 28, my + mh - 52, 110, 32, "Cancel", false, acc);
                    Self::draw_pill_btn(fb, text, mx + mw - 168, my + mh - 52, 140, 32, if *create_account { "Create Account" } else { "Sign In" }, true, acc);
                }
            }
            SettingsOverlay::TelemetryPayloadInspector => {
                let mw = 520;
                let mh = 412;
                let mx = wx + (ww - mw) / 2;
                let my = wy + (wh - mh) / 2;
                draw_soft_shadow(fb, mx, my, mw, mh, 16.0);
                fill_vibrancy_glass(fb, blur, mx, my, mw, mh, 16.0, 0x141B26, 252, ICE_CYAN, 52);

                text.draw(fb, FontKind::SansSemiBold, 15, mx + 22, my + 18, "Outgoing Telemetry Payload", INK_PRIMARY, 252);
                let sub = "Exact JSON payload · Zero PII · Unlinked from Ammqr ID";
                text.draw(fb, FontKind::SansRegular, 11, mx + 22, my + 39, sub, INK_SECONDARY, 225);

                fill_rounded_rect(fb, mx + 20, my + 62, mw - 40, mh - 124, 10.0, 0x0C1119, 255);
                draw_rounded_border(fb, mx + 20, my + 62, mw - 40, mh - 124, 10.0, HAIRLINE, 22);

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
                        if line.contains("blind_token") { ICE_CYAN } else { 0xD2DBE6 },
                        245,
                    );
                }

                let byte_stat = if self.telemetry.enabled {
                    format!("Payload size: {} bytes  ·  Status: Opted In", json.len())
                } else {
                    String::from("Telemetry is OFF  ·  0 bytes sent")
                };
                text.draw(fb, FontKind::SansRegular, 11, mx + 22, my + mh - 42, &byte_stat, INK_SECONDARY, 225);
                Self::draw_pill_btn(fb, text, mx + mw - 102, my + mh - 50, 82, 30, "Done", true, acc);
            }
        }
    }

    /// Subtle 3-second top-right monochrome capsule toast (`◈ Seal Unlocked — <Name>`).
    pub fn draw_seal_toast(&self, fb: &mut [u8; FB_LEN], blur: &[u8; FB_LEN], text: &mut TextEngine, top_y: i32) {
        let Some(toast) = &self.achievements.active_toast else {
            return;
        };
        let label = format!("Seal Unlocked — {}", toast.title);
        let tw = (text.measure(FontKind::SansRegular, 12, &label) + 46).clamp(220, 380);
        let tx = (crate::gfx::WIDTH as i32) - tw - 20;
        draw_soft_shadow(fb, tx, top_y, tw, 36, 18.0);
        fill_vibrancy_glass(fb, blur, tx, top_y, tw, 36, 18.0, 0x141C28, 245, ICE_CYAN, 115);
        draw_sym_diamond(fb, (tx + 18) as f32, (top_y + 18) as f32, 4.8, ICE_CYAN, 250);
        text.draw_clipped(fb, FontKind::SansRegular, 12, tx + 32, top_y + 11, tx + tw - 14, &label, INK_PRIMARY, 252);
    }

    // =========================================================================
    // INTERACTIVE MOUSE & KEYBOARD HANDLING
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

        // 1. Floating Overlay Modal clicks first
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
                    // Segmented switch
                    if (my + 54..=my + 84).contains(&ry) && (mx + 28..=mx + mw - 28).contains(&rx) {
                        let new_direct = rx >= mx + mw / 2;
                        self.overlay = Some(SettingsOverlay::SignIn {
                            mode_direct: new_direct,
                            email_buf,
                            pass_buf,
                            active_field,
                            create_account,
                        });
                        return act;
                    }
                    // Cancel button
                    if (my + mh - 52..=my + mh - 20).contains(&ry) && (mx + 28..=mx + 138).contains(&rx) {
                        self.overlay = None;
                        if matches!(self.account, AccountSession::PairingPending(_)) {
                            self.account = AccountSession::SignedOut;
                        }
                        return act;
                    }
                    // Primary Sign In / Complete Pairing button
                    if (my + mh - 52..=my + mh - 20).contains(&ry) && (mx + mw - 188..=mx + mw - 28).contains(&rx) {
                        let uname = email_buf
                            .split('@')
                            .next()
                            .unwrap_or("negm")
                            .trim();
                        let uname = if uname.is_empty() { "negm" } else { uname };
                        let disp = if uname.eq_ignore_ascii_case("negm") {
                            "Mohamed Negm"
                        } else {
                            uname
                        };
                        self.complete_demo_sign_in(disp, uname, &email_buf);
                        act.toast = Some(format!("Signed in as @{uname}"));
                        return act;
                    }
                    if mode_direct {
                        if (my + 126..=my + 162).contains(&ry) {
                            self.overlay = Some(SettingsOverlay::SignIn {
                                mode_direct,
                                email_buf,
                                pass_buf,
                                active_field: 0,
                                create_account,
                            });
                        } else if (my + 196..=my + 232).contains(&ry) {
                            self.overlay = Some(SettingsOverlay::SignIn {
                                mode_direct,
                                email_buf,
                                pass_buf,
                                active_field: 1,
                                create_account,
                            });
                        } else if (my + 270..=my + 296).contains(&ry) {
                            self.overlay = Some(SettingsOverlay::SignIn {
                                mode_direct,
                                email_buf,
                                pass_buf,
                                active_field,
                                create_account: !create_account,
                            });
                        }
                    }
                    return act;
                }
                SettingsOverlay::TelemetryPayloadInspector => {
                    let mw = 520;
                    let mh = 390;
                    let mx = (ww - mw) / 2;
                    let my = (wh - mh) / 2;
                    if ((my + mh - 54..=my + mh - 16).contains(&ry) && (mx + mw - 110..=mx + mw - 16).contains(&rx))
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

        let sb_w = 240;

        // 2. Left Sidebar (`rx < 240`)
        if rx < sb_w {
            self.beta_dropdown_open = false;
            // Search Pill (`y = 44..72`)
            if (44..=72).contains(&ry) && (14..=sb_w - 14).contains(&rx) {
                if !self.search_query.is_empty() && rx >= sb_w - 34 {
                    self.search_query.clear();
                    self.search_focused = false;
                } else {
                    self.search_focused = true;
                }
                return act;
            }
            self.search_focused = false;

            // Search results list click
            if !self.search_query.trim().is_empty() {
                let hits = search_settings(&self.search_query);
                let idx = ((ry - 106) / 50) as usize;
                if ry >= 106 && idx < hits.len().min(8) {
                    let h = &hits[idx];
                    self.jump_to_search_hit(h.row_id, h.category, h.subpage);
                    self.search_query.clear();
                }
                return act;
            }

            // Ammqr Account Profile Card (`y = 84..142`)
            if (84..=142).contains(&ry) {
                self.navigate(SettingsCategory::Account, SettingsSubpage::Root);
                return act;
            }

            // 11 Categories in 3 Airy Groups
            let mut cy_row = 154;
            for (gi, group) in [
                SettingsCategory::SIDEBAR_GROUP_1.as_slice(),
                SettingsCategory::SIDEBAR_GROUP_2.as_slice(),
                SettingsCategory::SIDEBAR_GROUP_3.as_slice(),
            ]
            .iter()
            .enumerate()
            {
                if gi > 0 {
                    cy_row += 4;
                }
                for &cat in *group {
                    if (cy_row..cy_row + 29).contains(&ry) {
                        self.navigate(cat, SettingsSubpage::Root);
                        return act;
                    }
                    cy_row += 30;
                }
                cy_row += 10;
            }
            return act;
        }

        self.search_focused = false;

        // 3. Stage Header Back/Forward navigation (`y = 10..42`)
        let stage_x = sb_w + 1;
        let stage_w = ww - sb_w - 1;
        if (10..=42).contains(&ry) {
            if (stage_x + 20..=stage_x + 48).contains(&rx) {
                self.go_back();
                return act;
            }
            if (stage_x + 50..=stage_x + 78).contains(&rx) {
                self.go_forward();
                return act;
            }
        }

        // 4. Right Stage Content Interactions
        let cw = (stage_w - 64).min(560);
        let cx = stage_x + (stage_w - cw) / 2;
        let cy = 60;
        let lx = rx - cx;
        let ly = ry - cy;
        if lx < 0 || lx > cw || ly < 0 {
            self.beta_dropdown_open = false;
            return act;
        }

        match self.category {
            SettingsCategory::Account => {
                if self.subpage == SettingsSubpage::AccountSeals {
                    if ly <= 46 {
                        self.achievements.notifications_enabled = !self.achievements.notifications_enabled;
                    } else if ly >= 58 {
                        let gap = 10;
                        let card_w = (cw - gap * 2) / 3;
                        let col = (lx / (card_w + gap)).clamp(0, 2) as usize;
                        let row = ((ly - 58) / 94).clamp(0, 3) as usize;
                        self.selected_seal_idx = (row * 3 + col).min(11);
                    }
                } else if self.account.is_signed_in() {
                    if (8..=44).contains(&ly) && (cw - 210..=cw - 130).contains(&lx) {
                        self.account.sign_out();
                        act.toast = Some(String::from("Signed out of Ammqr ID"));
                    } else if (62..=104).contains(&ly) && lx >= cw - 98 {
                        let fps: Vec<String> = ctx.ssh_keys.iter().map(|k| k.1.clone()).collect();
                        self.run_e2ee_sync_now(&fps);
                        act.toast = Some(String::from("Encrypted sync bundle updated"));
                    } else if (106..=250).contains(&ly) {
                        let row = ((ly - 106) / 36).clamp(0, 3) as usize;
                        if row == 3 && (cw - 166..=cw - 62).contains(&lx) {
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
                    } else if (262..=390).contains(&ly) {
                        self.navigate(SettingsCategory::Account, SettingsSubpage::AccountSeals);
                    } else if ly >= 434 && lx >= cw - 72 {
                        let idx = ((ly - 434) / 24).clamp(0, 1) as usize;
                        let dev_id = self
                            .account
                            .signed_in()
                            .and_then(|u| u.devices.get(idx))
                            .map(|d| d.id);
                        if let Some(id) = dev_id
                            && self.account.remove_device(id)
                        {
                            act.toast = Some(String::from("Device removed from account"));
                        }
                    }
                } else if (164..=204).contains(&ly) {
                    if lx < cw / 2 {
                        self.open_sign_in_sheet(false);
                    } else {
                        self.open_sign_in_sheet(true);
                    }
                } else if (240..=368).contains(&ly) {
                    self.navigate(SettingsCategory::Account, SettingsSubpage::AccountSeals);
                }
            }
            SettingsCategory::Wifi => {
                if self.subpage == SettingsSubpage::WifiDetails {
                    if (8..=40).contains(&ly) && lx >= cw - 170 {
                        self.store.ip_mode_dhcp = lx < cw - 92;
                    }
                } else if (18..=70).contains(&ly) {
                    self.store.wifi_enabled = !self.store.wifi_enabled;
                    act.set_wifi = Some(self.store.wifi_enabled);
                } else if self.store.wifi_enabled && (70..=126).contains(&ly) && lx >= cw - 98 {
                    self.navigate(SettingsCategory::Wifi, SettingsSubpage::WifiDetails);
                } else if self.store.wifi_enabled && ly >= 148 {
                    let row = ((ly - 148) / 46) as usize;
                    let other_idx = self
                        .store
                        .wifi_networks
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| !n.connected)
                        .nth(row)
                        .map(|(idx, _)| idx);
                    if let Some(target_idx) = other_idx {
                        for (i, n) in self.store.wifi_networks.iter_mut().enumerate() {
                            n.connected = i == target_idx;
                        }
                        act.toast = Some(format!("Connected to {}", self.store.wifi_networks[target_idx].ssid));
                    }
                }
            }
            SettingsCategory::Network => {
                let row = (ly / 46).clamp(0, 3);
                match row {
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
                    let paired_idx = self
                        .store
                        .bt_devices
                        .iter()
                        .enumerate()
                        .filter(|(_, d)| d.paired)
                        .nth(row)
                        .map(|(idx, _)| idx);
                    if let Some(idx) = paired_idx {
                        self.store.bt_devices[idx].connected = !self.store.bt_devices[idx].connected;
                    }
                }
            }
            SettingsCategory::General => match self.subpage {
                SettingsSubpage::Root => {
                    if (18..70).contains(&ly) {
                        self.navigate(SettingsCategory::General, SettingsSubpage::GeneralAbout);
                    } else if (70..156).contains(&ly) {
                        if (74..=108).contains(&ly) && (cw - 148..=cw - 28).contains(&lx) {
                            let mb = self.store.run_optimize_storage();
                            act.toast = Some(format!("Storage optimized ({mb} MB deduplicated)"));
                        } else {
                            self.navigate(SettingsCategory::General, SettingsSubpage::GeneralStorage);
                        }
                    } else if (156..=214).contains(&ly) {
                        self.navigate(SettingsCategory::General, SettingsSubpage::GeneralRecovery);
                    } else if (230..=414).contains(&ly) {
                        let row = ((ly - 230) / 46) as usize;
                        if row == 3 {
                            act.open_setup_studio = true;
                            act.toast = Some(String::from("Setup Studio launched (Make It Yours)"));
                        } else {
                            let subs = [
                                SettingsSubpage::GeneralLanguage,
                                SettingsSubpage::GeneralStartupItems,
                                SettingsSubpage::GeneralDefaultApps,
                            ];
                            if let Some(&sub) = subs.get(row) {
                                self.navigate(SettingsCategory::General, sub);
                            }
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
                    let row = (ly / 46) as usize;
                    if let Some(item) = self.store.startup_items.get_mut(row) {
                        item.1 = !item.1;
                    }
                }
                SettingsSubpage::GeneralDefaultApps => {
                    if ly < 46 {
                        self.store.default_browser = if self.store.default_browser == "Atlas" {
                            String::from("Chrome")
                        } else {
                            String::from("Atlas")
                        };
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
            SettingsCategory::Appearance => {
                if (12..=72).contains(&ly) && lx >= cw - 284 {
                    let ti = ((lx - (cw - 282)) / 90).clamp(0, 2);
                    match ti {
                        0 => {
                            self.store.theme = AppearanceTheme::Dark;
                            act.set_light_mode = Some(false);
                            act.toast = Some(String::from("Appearance -> Midnight Dark"));
                        }
                        1 => {
                            self.store.theme = AppearanceTheme::Light;
                            act.set_light_mode = Some(true);
                            act.toast = Some(String::from("Appearance -> Glacier White (Light Theme)"));
                        }
                        _ => {
                            self.store.theme = AppearanceTheme::Auto;
                            act.set_light_mode = Some(false);
                            act.toast = Some(String::from("Appearance -> Auto"));
                        }
                    }
                } else if (108..=148).contains(&ly) && lx >= cw - 114 {
                    let ai = ((lx - (cw - 114)) / 34).clamp(0, 2) as usize;
                    self.store.accent = match ai {
                        0 => AccentChoice::Blue,
                        1 => AccentChoice::AmberGold,
                        _ => AccentChoice::DefaultSilver,
                    };
                    act.set_accent_idx = Some(ai);
                } else if (176..=224).contains(&ly) {
                    self.store.window_translucency = !self.store.window_translucency;
                    act.set_high_contrast = Some(!self.store.window_translucency);
                } else if (240..=276).contains(&ly) {
                    let p = ((lx - 16).clamp(0, cw - 32) as f32) / ((cw - 32).max(1) as f32);
                    self.store.dock_icon_size = (36.0 + p * 28.0).round() as u16;
                    act.set_dock_size = Some(self.store.dock_icon_size);
                } else if (278..=326).contains(&ly) {
                    self.store.dock_auto_hide = !self.store.dock_auto_hide;
                    act.set_dock_auto_hide = Some(self.store.dock_auto_hide);
                } else if (366..=426).contains(&ly) {
                    let ww_card = (cw - 32 - 40) / 5;
                    let wi = ((lx - 16) / (ww_card + 10)).clamp(0, 4) as usize;
                    self.store.wallpaper_idx = wi;
                    act.set_wallpaper_idx = Some(wi);
                }
            }
            SettingsCategory::Displays => {
                if (34..=148).contains(&ly) {
                    // Start dragging secondary monitor in Arrangement canvas
                    let m1_x = cw / 2 - 126;
                    let m2_x = (m1_x + self.store.secondary_monitor_dx).clamp(24, cw - 128);
                    let m2_y = (50 + self.store.secondary_monitor_dy).clamp(34, 78);
                    if (m2_x..=m2_x + 108).contains(&lx) && (m2_y..=m2_y + 66).contains(&ly) {
                        self.dragging_monitor = true;
                        self.drag_mon_ox = lx - m2_x;
                        self.drag_mon_oy = ly - m2_y;
                    }
                } else if (198..=288).contains(&ly) {
                    let sw = (cw - 32 - 24) / 3;
                    let si = ((lx - 16) / (sw + 12)).clamp(0, 2) as usize;
                    self.store.set_display_scale(si);
                } else if (296..=338).contains(&ly) && lx >= cw - 208 {
                    let ri = ((lx - (cw - 204)) / 61).clamp(0, 2);
                    self.store.refresh_rate_hz = [60, 120, 144][ri as usize];
                } else if (342..=394).contains(&ly) {
                    self.store.night_warmth = !self.store.night_warmth;
                    act.set_night_shift = Some(self.store.night_warmth);
                } else if self.store.revert_countdown_secs > 0 && (406..=454).contains(&ly) {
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
                    if (18..72).contains(&ly) {
                        self.store.disk_encryption = !self.store.disk_encryption;
                    } else if (72..126).contains(&ly) {
                        self.store.firewall_enabled = !self.store.firewall_enabled;
                        act.set_firewall = Some(self.store.firewall_enabled);
                    } else if (126..=180).contains(&ly) {
                        self.navigate(SettingsCategory::PrivacySecurity, SettingsSubpage::PrivacySshKeys);
                    } else if (212..=268).contains(&ly) {
                        self.navigate(SettingsCategory::PrivacySecurity, SettingsSubpage::PrivacyAppPermissions);
                    } else if (300..=392).contains(&ly) {
                        if ly <= 346 && lx >= cw - 66 {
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
                        } else if ly >= 346 && lx >= cw - 150 {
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
                        let ai = ((lx - 16) / 94).clamp(0, 3) as usize;
                        self.selected_perm_app = ai;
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

    pub fn on_mouse_move(&mut self, x: i32, y: i32, wx: i32, wy: i32, ww: i32) {
        if !self.dragging_monitor {
            return;
        }
        let stage_x = 241;
        let stage_w = ww - 241;
        let cw = (stage_w - 64).min(560);
        let cx = stage_x + (stage_w - cw) / 2;
        let lx = (x - wx) - cx;
        let ly = (y - wy) - 60;
        let m1_x = cw / 2 - 126;
        self.store.secondary_monitor_dx = (lx - self.drag_mon_ox - m1_x).clamp(-124, 150);
        self.store.secondary_monitor_dy = (ly - self.drag_mon_oy - 50).clamp(-16, 36);
    }

    pub fn on_mouse_up(&mut self) {
        self.dragging_monitor = false;
    }

    pub fn on_key_char(&mut self, ch: u32) -> SettingsAction {
        let mut act = SettingsAction::default();

        // Overlay typing (`Sign In` direct email/pass OR `Esc` dismiss)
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
                } else if (0x20..=0x7E).contains(&ch) && let Some(c) = char::from_u32(ch) {
                    if *active_field == 0 && email_buf.len() < 34 {
                        email_buf.push(c);
                    } else if *active_field == 1 && pass_buf.len() < 28 {
                        pass_buf.push(c);
                    }
                }
            }
            return act;
        }

        // Instant Settings Search keyboard input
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
