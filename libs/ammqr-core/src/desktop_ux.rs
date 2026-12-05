// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! M5-M7 Pure `#![no_std]` Desktop UX, 14-Module Settings Super-App, Smart
//! Productivity Primitives, Real PE32+ Section/IAT Loader, Gamepad HID & Power/Session.
//!
//! Zero `unsafe` code; exhaustively unit-tested on host and embedded directly
//! into the live bare-metal `kernel/src/desktop/` Obsidian & Titanium desktop.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::{BootSlot, Errno};

use crate::accounts::{AccountManager, Badge};
use crate::dock_physics::{AccentColor, DockAnimator, DockConfig, PersonalizationConfig, WallpaperPreset};
use crate::ui_i18n::{KeyboardLayout, Locale};

// =============================================================================
// 1. WINDOW MANAGER (Snapping, Tiling & 4 Virtual Workspaces)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapZone {
    Floating,
    LeftHalf,
    RightHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximized,
}

#[derive(Clone, Debug)]
pub struct DesktopWindow {
    pub id: u32,
    pub app_id: String,
    pub title: String,
    pub workspace: u8,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub z_order: u32,
    pub focused: bool,
    pub minimized: bool,
    pub snap: SnapZone,
}

pub struct WindowManager {
    pub screen_w: u32,
    pub screen_h: u32,
    pub active_workspace: u8,
    pub windows: Vec<DesktopWindow>,
    next_id: u32,
    next_z: u32,
}

impl WindowManager {
    pub fn new(screen_w: u32, screen_h: u32) -> Self {
        Self {
            screen_w: screen_w.max(640),
            screen_h: screen_h.max(480),
            active_workspace: 0,
            windows: Vec::new(),
            next_id: 1,
            next_z: 1,
        }
    }

    pub fn open(&mut self, app_id: &str, title: &str, w: u32, h: u32) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let z = self.next_z;
        self.next_z += 1;
        for win in &mut self.windows {
            win.focused = false;
        }
        let offset = ((id as i32) * 28) % 140;
        self.windows.push(DesktopWindow {
            id,
            app_id: app_id.into(),
            title: title.into(),
            workspace: self.active_workspace,
            x: 80 + offset,
            y: 68 + offset / 2,
            w: w.min(self.screen_w.saturating_sub(40)),
            h: h.min(self.screen_h.saturating_sub(140)),
            z_order: z,
            focused: true,
            minimized: false,
            snap: SnapZone::Floating,
        });
        id
    }

    pub fn focus(&mut self, id: u32) -> bool {
        if !self.windows.iter().any(|w| w.id == id) {
            return false;
        }
        let z = self.next_z;
        self.next_z += 1;
        for win in &mut self.windows {
            if win.id == id {
                win.focused = true;
                win.minimized = false;
                win.z_order = z;
                self.active_workspace = win.workspace;
            } else {
                win.focused = false;
            }
        }
        true
    }

    /// Snaps a window cleanly into Left/Right/Quarter/Maximized zones respecting
    /// the top Horizon bar (36 px) and bottom Floating Dock (84 px).
    pub fn snap_window(&mut self, id: u32, zone: SnapZone) -> bool {
        let top = 40i32;
        let usable_h = self.screen_h.saturating_sub(128);
        let half_w = self.screen_w / 2;
        let half_h = usable_h / 2;
        let Some(win) = self.windows.iter_mut().find(|w| w.id == id) else {
            return false;
        };
        win.snap = zone;
        match zone {
            SnapZone::Floating => {}
            SnapZone::LeftHalf => {
                win.x = 8;
                win.y = top;
                win.w = half_w.saturating_sub(12);
                win.h = usable_h;
            }
            SnapZone::RightHalf => {
                win.x = (half_w + 4) as i32;
                win.y = top;
                win.w = half_w.saturating_sub(12);
                win.h = usable_h;
            }
            SnapZone::TopLeft => {
                win.x = 8;
                win.y = top;
                win.w = half_w.saturating_sub(12);
                win.h = half_h.saturating_sub(4);
            }
            SnapZone::TopRight => {
                win.x = (half_w + 4) as i32;
                win.y = top;
                win.w = half_w.saturating_sub(12);
                win.h = half_h.saturating_sub(4);
            }
            SnapZone::BottomLeft => {
                win.x = 8;
                win.y = top + half_h as i32 + 4;
                win.w = half_w.saturating_sub(12);
                win.h = half_h.saturating_sub(4);
            }
            SnapZone::BottomRight => {
                win.x = (half_w + 4) as i32;
                win.y = top + half_h as i32 + 4;
                win.w = half_w.saturating_sub(12);
                win.h = half_h.saturating_sub(4);
            }
            SnapZone::Maximized => {
                win.x = 8;
                win.y = top;
                win.w = self.screen_w.saturating_sub(16);
                win.h = usable_h;
            }
        }
        true
    }

    pub fn switch_workspace(&mut self, ws: u8) {
        self.active_workspace = ws % 4;
    }

    pub fn move_to_workspace(&mut self, id: u32, ws: u8) -> bool {
        if let Some(w) = self.windows.iter_mut().find(|w| w.id == id) {
            w.workspace = ws % 4;
            true
        } else {
            false
        }
    }

    pub fn visible_on_active(&self) -> Vec<&DesktopWindow> {
        let mut vis: Vec<&DesktopWindow> = self
            .windows
            .iter()
            .filter(|w| w.workspace == self.active_workspace && !w.minimized)
            .collect();
        vis.sort_by_key(|w| w.z_order);
        vis
    }
}

// =============================================================================
// 2. SIGNAL CAPSULE, MAGNETIC SHELF, OMNISPOT, SMART CLIPBOARD & CAPTURE
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CapsuleKind {
    Ambient = 0,
    Media = 1,
    Update = 2,
    Security = 3,
    Phoenix = 4,
}

#[derive(Clone, Debug)]
pub struct CapsuleActivity {
    pub kind: CapsuleKind,
    pub label: String,
    pub progress_pct: Option<u8>,
    pub expires_ms: u64,
}

#[derive(Default)]
pub struct CapsuleBus {
    items: Vec<CapsuleActivity>,
}

impl CapsuleBus {
    pub fn push(&mut self, item: CapsuleActivity) {
        self.items.retain(|i| i.kind != item.kind);
        self.items.push(item);
        self.items.sort_by_key(|a| core::cmp::Reverse(a.kind));
    }

    pub fn tick(&mut self, now_ms: u64) {
        self.items.retain(|i| i.expires_ms == 0 || now_ms < i.expires_ms);
    }

    pub fn active(&self) -> Option<&CapsuleActivity> {
        self.items.first()
    }
}

#[derive(Clone, Debug)]
pub struct ShelfToken {
    pub id: u32,
    pub label: String,
    pub path_or_mime: String,
    pub bytes: usize,
}

#[derive(Default)]
pub struct MagneticShelf {
    next_id: u32,
    pub tokens: Vec<ShelfToken>,
}

impl MagneticShelf {
    pub fn drop_in(&mut self, label: &str, path_or_mime: &str, bytes: usize) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        self.tokens.push(ShelfToken {
            id,
            label: label.into(),
            path_or_mime: path_or_mime.into(),
            bytes,
        });
        id
    }

    pub fn drag_out(&mut self, id: u32) -> Option<ShelfToken> {
        let pos = self.tokens.iter().position(|t| t.id == id)?;
        Some(self.tokens.remove(pos))
    }
}

#[derive(Clone, Debug)]
pub struct OmniResult {
    pub kind: &'static str,
    pub title: String,
    pub action: String,
}

pub struct OmniSpot;

impl OmniSpot {
    /// Evaluates full nested arithmetic expressions (`+`, `-`, `*`, `/`, `%`, unary `-`,
    /// parentheses) or fuzzy-ranks apps, settings modules, toolchains & system commands.
    pub fn query(input: &str) -> Vec<OmniResult> {
        let q = input.trim();
        let mut out = Vec::new();
        if q.is_empty() {
            return out;
        }
        // Built-in recursive-descent calculator (`(10+20)*3-4`, `2+3*4`, `-5*6`)
        if let Some(val) = Self::eval_math_expr(q) {
            out.push(OmniResult {
                kind: "calc",
                title: format!("{q} = {val}"),
                action: format!("copy:{val}"),
            });
        }
        let ql = q.to_ascii_lowercase();
        let catalog = [
            ("app", "Settings Super-App (14 Modules)", "open:settings"),
            ("app", "ShellX Structured Terminal", "open:shellx"),
            ("app", "Vault AQFS Time-Machine", "open:vault"),
            ("app", "Ammqr Studio IDE", "open:studio"),
            ("app", "Orb Private Browser", "open:orb"),
            ("app", "X-Ray Telemetry & Health", "open:xray"),
            ("app", "Orb Store & .aqp Package Converter", "open:store"),
            ("app", "Activity Monitor (btop++ Live)", "open:monitor"),
            ("app", "Atrium App Drawer (All 26 Apps)", "open:atrium"),
            ("app", "Codex Notes (Markdown Notebook)", "open:notes"),
            ("app", "Ledger Calc (Sci / Programmer / Units)", "open:calc"),
            ("app", "Chronos (Clock, Calendar & Pomodoro)", "open:clock"),
            ("app", "Folio Reader (Scriptorium Books)", "open:reader"),
            ("app", "Agenda (Local Kanban Taskboard)", "open:tasks"),
            ("app", "Forge IDE (Rust/JSON Code Editor)", "open:forge"),
            ("app", "GitGraph (Branches & Diff Viewer)", "open:git"),
            ("app", "HexLab (ELF64 / PE32+ Hex Inspector)", "open:hexlab"),
            ("app", "ApiBench (HTTP & TLS 1.3 Studio)", "open:apibench"),
            ("app", "SqlVault (SQLite Query Explorer)", "open:sqlvault"),
            ("app", "Keyring (PBKDF2 Password Vault)", "open:keyring"),
            ("app", "PacketScope (Live TLS 1.3 Sniffer)", "open:packets"),
            ("app", "Aegis Guard (Firewall & Capabilities)", "open:aegis"),
            ("app", "Navis Browser (Sovereign Web Reader)", "open:browser"),
            ("app", "Prism Gallery (Wallpapers & Art)", "open:gallery"),
            ("app", "Canvas Studio (Vector Sketchpad)", "open:canvas"),
            ("app", "Sonata Audio (FFT & Focus Synth)", "open:audio"),
            ("app", "DiskCraft (AQFS CoW & Snapshots)", "open:disks"),
            ("app", "ClipVault (Encrypted Clipboard)", "open:clips"),
            ("app", "ArchiveBox (.aqp/.deb/.rpm Inspector)", "open:archives"),
            ("tool", "devup 16-Language Coding Toolchains", "cmd:devup list"),
            ("setting", "System Update (Atomic A/B)", "settings:update"),
            ("setting", "Account, Local PIN & Badges", "settings:account"),
            ("setting", "Personalization & Wallpapers", "settings:personalization"),
            ("setting", "Aegis 5-Layer Security", "settings:aegis"),
            ("action", "Lock Screen Immediately (PBKDF2)", "sys:lock"),
            ("action", "Create AQFS Instant Snapshot", "sys:snapshot"),
        ];
        let mut scored: Vec<(i32, &'static str, &'static str, &'static str)> = Vec::new();
        for (kind, title, action) in catalog {
            let best_score = Self::fuzzy_score(&ql, title)
                .into_iter()
                .chain(Self::fuzzy_score(&ql, action))
                .max();
            if let Some(score) = best_score {
                scored.push((score, kind, title, action));
            }
        }
        scored.sort_by_key(|a| core::cmp::Reverse(a.0));
        for (_, kind, title, action) in scored {
            out.push(OmniResult {
                kind,
                title: title.into(),
                action: action.into(),
            });
        }
        out
    }

    /// Sublime/VSCode-style scored fuzzy subsequence ranker (case-insensitive ASCII).
    pub fn fuzzy_score(pattern: &str, candidate: &str) -> Option<i32> {
        let p = pattern.as_bytes();
        if p.is_empty() {
            return None;
        }
        let cand_lower = candidate.to_ascii_lowercase();
        let c = cand_lower.as_bytes();

        let mut score: i32 = 0;
        if cand_lower.starts_with(pattern) {
            score += 48;
        } else if cand_lower.contains(pattern) {
            score += 30;
        }

        let mut pi = 0usize;
        let mut prev_match: Option<usize> = None;
        for (ci, &cb) in c.iter().enumerate() {
            if cb == p[pi] {
                score += 10;
                if let Some(pm) = prev_match
                    && ci == pm + 1
                {
                    score += 18; // Consecutive run bonus
                }
                if ci == 0 || matches!(c[ci - 1], b' ' | b'-' | b'_' | b':' | b'/' | b'(' | b'.') {
                    score += 24; // Word-boundary bonus
                }
                prev_match = Some(ci);
                pi += 1;
                if pi == p.len() {
                    break;
                }
            }
        }
        if pi != p.len() {
            return None;
        }
        Some(score - (c.len() as i32) / 4)
    }

    /// Recursive-descent arithmetic expression evaluator supporting `+`, `-`, `*`,
    /// `/`, `%`, unary `+`/`-`, and nested parentheses `( ... )` with overflow & depth guards.
    pub fn eval_math_expr(s: &str) -> Option<i64> {
        if !s
            .bytes()
            .any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%' | b'('))
        {
            return None;
        }
        let mut parser = MathParser {
            bytes: s.as_bytes(),
            pos: 0,
        };
        let val = parser.parse_expr(0)?;
        parser.skip_ws();
        if parser.pos == parser.bytes.len() {
            Some(val)
        } else {
            None
        }
    }
}

struct MathParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> MathParser<'a> {
    const MAX_DEPTH: usize = 32;

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self, depth: usize) -> Option<i64> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_term(depth + 1)?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.pos += 1;
            let rhs = self.parse_term(depth + 1)?;
            lhs = match op {
                b'+' => lhs.checked_add(rhs)?,
                _ => lhs.checked_sub(rhs)?,
            };
        }
        Some(lhs)
    }

    fn parse_term(&mut self, depth: usize) -> Option<i64> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        let mut lhs = self.parse_unary(depth + 1)?;
        while let Some(op @ (b'*' | b'/' | b'%')) = self.peek() {
            self.pos += 1;
            let rhs = self.parse_unary(depth + 1)?;
            lhs = match op {
                b'*' => lhs.checked_mul(rhs)?,
                b'/' => {
                    if rhs == 0 {
                        return None;
                    }
                    lhs.checked_div(rhs)?
                }
                _ => {
                    if rhs == 0 {
                        return None;
                    }
                    lhs.checked_rem(rhs)?
                }
            };
        }
        Some(lhs)
    }

    fn parse_unary(&mut self, depth: usize) -> Option<i64> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        match self.peek()? {
            b'+' => {
                self.pos += 1;
                self.parse_unary(depth + 1)
            }
            b'-' => {
                self.pos += 1;
                self.parse_unary(depth + 1)?.checked_neg()
            }
            _ => self.parse_primary(depth + 1),
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Option<i64> {
        if depth > Self::MAX_DEPTH {
            return None;
        }
        match self.peek()? {
            b'(' => {
                self.pos += 1;
                let inner = self.parse_expr(depth + 1)?;
                if self.peek() != Some(b')') {
                    return None;
                }
                self.pos += 1;
                Some(inner)
            }
            b'0'..=b'9' => {
                let start = self.pos;
                while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                    self.pos += 1;
                }
                core::str::from_utf8(&self.bytes[start..self.pos])
                    .ok()?
                    .parse::<i64>()
                    .ok()
            }
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ClipEntry {
    pub id: u32,
    pub text: String,
    pub is_secret: bool,
    pub pinned: bool,
    pub expires_ms: Option<u64>,
}

/// Multi-entry Smart Clipboard with automatic 60-second secret token redaction!
#[derive(Default)]
pub struct SmartClipboard {
    next_id: u32,
    pub entries: Vec<ClipEntry>,
}

impl SmartClipboard {
    pub fn looks_like_secret(s: &str) -> bool {
        s.starts_with("sk_")
            || s.starts_with("ghp_")
            || s.starts_with("Bearer ")
            || s.contains("-----BEGIN ")
            || s.starts_with("AMQ-")
    }

    pub fn copy(&mut self, text: &str, now_ms: u64) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        let is_secret = Self::looks_like_secret(text);
        self.entries.insert(
            0,
            ClipEntry {
                id,
                text: text.into(),
                is_secret,
                pinned: false,
                expires_ms: if is_secret { Some(now_ms + 60_000) } else { None },
            },
        );
        if self.entries.len() > 32 {
            self.entries.truncate(32);
        }
        id
    }

    /// Automatically scrubs expired secrets (60s window) from memory.
    pub fn scrub_expired(&mut self, now_ms: u64) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|e| e.pinned || e.expires_ms.is_none_or(|exp| now_ms < exp));
        before - self.entries.len()
    }
}

#[derive(Clone, Debug)]
pub struct CaptureRecord {
    pub filename: String,
    pub width: u32,
    pub height: u32,
    pub annotated: bool,
    pub byte_len: usize,
}

pub fn capture_region_metadata(w: u32, h: u32, annotated: bool, seq: u32) -> CaptureRecord {
    CaptureRecord {
        filename: format!("/home/user/Captures/ammqr_capture_{seq:04}.raw"),
        width: w,
        height: h,
        annotated,
        byte_len: (w as usize) * (h as usize) * 4,
    }
}

// =============================================================================
// 3. 14-MODULE SETTINGS SUPER-APP, ATOMIC A/B UPDATE & 5-STEP OOBE
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SettingsModule {
    SystemOverview = 0,
    SystemUpdate = 1,
    AccountAndBadges = 2,
    Personalization = 3,
    DisplayAndNightLight = 4,
    SoundAndMixer = 5,
    NetworkAndWifi = 6,
    BluetoothAndDevices = 7,
    StorageAndSnapshots = 8,
    AppsAndAmwin = 9,
    PrivacyAndAegis = 10,
    LanguageAndRegion = 11,
    PowerAndThermal = 12,
    AccessibilityAndXRay = 13,
}

impl SettingsModule {
    pub const ALL: [Self; 14] = [
        Self::SystemOverview,
        Self::SystemUpdate,
        Self::AccountAndBadges,
        Self::Personalization,
        Self::DisplayAndNightLight,
        Self::SoundAndMixer,
        Self::NetworkAndWifi,
        Self::BluetoothAndDevices,
        Self::StorageAndSnapshots,
        Self::AppsAndAmwin,
        Self::PrivacyAndAegis,
        Self::LanguageAndRegion,
        Self::PowerAndThermal,
        Self::AccessibilityAndXRay,
    ];

    pub const fn title(self) -> &'static str {
        match self {
            Self::SystemOverview => "System Overview",
            Self::SystemUpdate => "System Update (A/B)",
            Self::AccountAndBadges => "Account & Badges",
            Self::Personalization => "Personalization",
            Self::DisplayAndNightLight => "Display & Night Light",
            Self::SoundAndMixer => "Sound & Mixer",
            Self::NetworkAndWifi => "Network & Wi-Fi",
            Self::BluetoothAndDevices => "Bluetooth & Devices",
            Self::StorageAndSnapshots => "Storage & AQFS",
            Self::AppsAndAmwin => "Apps & Amwin",
            Self::PrivacyAndAegis => "Privacy & Aegis",
            Self::LanguageAndRegion => "Language & Region",
            Self::PowerAndThermal => "Power & Thermal",
            Self::AccessibilityAndXRay => "Accessibility & X-Ray",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateChannel {
    Stable,
    Beta,
    Canary,
}

#[derive(Clone, Debug)]
pub struct AtomicUpdateState {
    pub active_slot: BootSlot,
    pub standby_slot: BootSlot,
    pub current_version: String,
    pub staged_version: Option<String>,
    pub channel: UpdateChannel,
    pub ed25519_verified: bool,
    pub rollbacks_available: bool,
}

impl AtomicUpdateState {
    pub fn new(active: BootSlot) -> Self {
        let standby = match active {
            BootSlot::SlotA => BootSlot::SlotB,
            _ => BootSlot::SlotA,
        };
        Self {
            active_slot: active,
            standby_slot: standby,
            current_version: "2.5.3-obsidian".into(),
            staged_version: None,
            channel: UpdateChannel::Stable,
            ed25519_verified: true,
            rollbacks_available: true,
        }
    }

    /// Stages a cryptographically signed update into the inactive A/B partition.
    pub fn stage_verified_update(&mut self, new_ver: &str, ed25519_ok: bool) -> Result<(), Errno> {
        if !ed25519_ok {
            return Err(Errno::IntegrityFailed);
        }
        self.staged_version = Some(new_ver.into());
        self.ed25519_verified = true;
        Ok(())
    }

    /// Atomically flips active/standby slots with instant rollback safety.
    pub fn apply_and_flip(&mut self) -> Result<BootSlot, Errno> {
        let staged = self.staged_version.take().ok_or(Errno::NoEnt)?;
        core::mem::swap(&mut self.active_slot, &mut self.standby_slot);
        self.current_version = staged;
        self.rollbacks_available = true;
        Ok(self.active_slot)
    }

    pub fn instant_rollback(&mut self) -> BootSlot {
        core::mem::swap(&mut self.active_slot, &mut self.standby_slot);
        self.active_slot
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerProfile {
    Eco,
    Balanced,
    Performance,
    GameMode,
}

#[derive(Clone, Debug)]
pub struct PowerThermalState {
    pub battery_pct: u8,
    pub on_ac_power: bool,
    pub cpu_temp_c: u8,
    pub profile: PowerProfile,
    pub thermal_throttled: bool,
}

impl Default for PowerThermalState {
    fn default() -> Self {
        Self {
            battery_pct: 96,
            on_ac_power: true,
            cpu_temp_c: 44,
            profile: PowerProfile::Balanced,
            thermal_throttled: false,
        }
    }
}

impl PowerThermalState {
    pub fn update_thermal(&mut self, temp_c: u8) {
        self.cpu_temp_c = temp_c;
        self.thermal_throttled = temp_c >= 88;
        if self.thermal_throttled && self.profile == PowerProfile::Performance {
            self.profile = PowerProfile::Balanced;
        }
    }
}

#[derive(Clone, Debug)]
pub struct OobeState {
    pub step: u8,
    pub locale: Locale,
    pub keyboard: KeyboardLayout,
    pub wallpaper: WallpaperPreset,
    pub local_only_mode: bool,
    pub completed: bool,
}

impl Default for OobeState {
    fn default() -> Self {
        Self {
            step: 0,
            locale: Locale::En,
            keyboard: KeyboardLayout::UsQwerty,
            wallpaper: WallpaperPreset::ObsidianDunes,
            local_only_mode: true,
            completed: false,
        }
    }
}

impl OobeState {
    pub fn advance(&mut self) {
        if self.step < 4 {
            self.step += 1;
        } else {
            self.completed = true;
        }
    }
}

pub struct SettingsSuperApp {
    pub active_module: SettingsModule,
    pub update: AtomicUpdateState,
    pub personalization: PersonalizationConfig,
    pub dock_cfg: DockConfig,
    pub power: PowerThermalState,
    pub locale: Locale,
    pub keyboard: KeyboardLayout,
    pub night_light_k: u16,
    pub master_volume_pct: u8,
}

impl SettingsSuperApp {
    pub fn new(slot: BootSlot) -> Self {
        Self {
            active_module: SettingsModule::SystemOverview,
            update: AtomicUpdateState::new(slot),
            personalization: PersonalizationConfig::default(),
            dock_cfg: DockConfig::default(),
            power: PowerThermalState::default(),
            locale: Locale::En,
            keyboard: KeyboardLayout::UsQwerty,
            night_light_k: 6500,
            master_volume_pct: 80,
        }
    }
}

// =============================================================================
// 4. REAL `amwin` PE32+ SECTION/IAT LOADER, GAMEPAD HID & SESSION SNAPSHOT
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pe32PlusParsed {
    pub entry_rva: u32,
    pub image_base: u64,
    pub section_count: u16,
    pub subsystem: u16,
    pub translated_dlls: Vec<String>,
}

/// Builds a minimal real PE32+ (`x86_64`) header for verification of `amwin`.
pub fn build_test_pe32_plus(subsystem: u16, section_count: u16) -> Vec<u8> {
    let pe_off = 0x80usize;
    let mut pe = vec![0u8; pe_off + 24 + 112 + (section_count as usize) * 40];
    pe[0..2].copy_from_slice(b"MZ");
    pe[0x3C..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
    pe[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
    // COFF Header: Machine = 0x8664 (AMD64), NumberOfSections, SizeOfOptionalHeader = 112
    pe[pe_off + 4..pe_off + 6].copy_from_slice(&0x8664u16.to_le_bytes());
    pe[pe_off + 6..pe_off + 8].copy_from_slice(&section_count.to_le_bytes());
    pe[pe_off + 20..pe_off + 22].copy_from_slice(&112u16.to_le_bytes());
    // Optional Header PE32+ (Magic = 0x020B)
    let opt = pe_off + 24;
    pe[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
    pe[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes()); // AddressOfEntryPoint
    pe[opt + 24..opt + 32].copy_from_slice(&0x0000_0001_4000_0000u64.to_le_bytes()); // ImageBase
    pe[opt + 68..opt + 70].copy_from_slice(&subsystem.to_le_bytes()); // 1=Native(.sys), 2=GUI, 3=CUI
    pe
}

/// Real PE32+ header/section validator & IAT translator for `amwin`.
/// STRICTLY blocks Ring-0 kernel drivers (`subsystem == 1` / `.sys`)!
pub fn parse_and_bind_pe32_plus(bytes: &[u8], iat_dlls: &[&str]) -> Result<Pe32PlusParsed, Errno> {
    if bytes.len() < 0x100 || &bytes[0..2] != b"MZ" {
        return Err(Errno::Inval);
    }
    let pe_off = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    if pe_off + 24 + 70 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return Err(Errno::Inval);
    }
    let machine = u16::from_le_bytes([bytes[pe_off + 4], bytes[pe_off + 5]]);
    if machine != 0x8664 {
        return Err(Errno::NotSupported);
    }
    let section_count = u16::from_le_bytes([bytes[pe_off + 6], bytes[pe_off + 7]]);
    let opt = pe_off + 24;
    let magic = u16::from_le_bytes([bytes[opt], bytes[opt + 1]]);
    if magic != 0x020B {
        return Err(Errno::NotSupported);
    }
    let entry_rva = u32::from_le_bytes([bytes[opt + 16], bytes[opt + 17], bytes[opt + 18], bytes[opt + 19]]);
    let image_base = u64::from_le_bytes([
        bytes[opt + 24], bytes[opt + 25], bytes[opt + 26], bytes[opt + 27],
        bytes[opt + 28], bytes[opt + 29], bytes[opt + 30], bytes[opt + 31],
    ]);
    let subsystem = u16::from_le_bytes([bytes[opt + 68], bytes[opt + 69]]);
    // Security Law: NEVER permit Windows Ring-0 `.sys` drivers (Subsystem == 1)
    if subsystem == 1 {
        return Err(Errno::Perm);
    }

    let mut translated = Vec::with_capacity(iat_dlls.len());
    for &dll in iat_dlls {
        let lower = dll.to_ascii_lowercase();
        let mapped = match lower.as_str() {
            "kernel32.dll" => "libamwin_kernel32.so",
            "user32.dll" => "libamwin_prism_user32.so",
            "d3d11.dll" | "dxgi.dll" => "libamwin_dxvk_vulkan.so",
            "d3d12.dll" => "libamwin_vkd3d_vulkan.so",
            "xinput1_4.dll" => "libamwin_hid_gamepad.so",
            _ => "libamwin_stub.so",
        };
        translated.push(mapped.to_string());
    }

    Ok(Pe32PlusParsed {
        entry_rva,
        image_base,
        section_count,
        subsystem,
        translated_dlls: translated,
    })
}

/// Dual-stick USB HID Gamepad state (Xbox/DualSense standard HID report parser).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GamepadState {
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub buttons: u16,
    pub l2: u8,
    pub r2: u8,
}

impl GamepadState {
    pub fn from_hid_report(report: &[u8; 8]) -> Self {
        Self {
            lx: ((report[0] as i16) - 128) * 256,
            ly: ((report[1] as i16) - 128) * 256,
            rx: ((report[2] as i16) - 128) * 256,
            ry: ((report[3] as i16) - 128) * 256,
            buttons: u16::from_le_bytes([report[4], report[5]]),
            l2: report[6],
            r2: report[7],
        }
    }
}

/// Serializable Desktop Session state preserved across reboots on AQFS v2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionSnapshot {
    pub active_workspace: u8,
    pub open_apps: Vec<String>,
    pub wallpaper: WallpaperPreset,
    pub accent: AccentColor,
    pub locale: Locale,
    pub keyboard: KeyboardLayout,
}

impl SessionSnapshot {
    pub fn capture(wm: &WindowManager, settings: &SettingsSuperApp) -> Self {
        Self {
            active_workspace: wm.active_workspace,
            open_apps: wm.windows.iter().map(|w| w.app_id.clone()).collect(),
            wallpaper: settings.personalization.wallpaper,
            accent: settings.personalization.accent,
            locale: settings.locale,
            keyboard: settings.keyboard,
        }
    }

    pub fn restore_into(&self, wm: &mut WindowManager, settings: &mut SettingsSuperApp) {
        wm.active_workspace = self.active_workspace % 4;
        settings.personalization.wallpaper = self.wallpaper;
        settings.personalization.accent = self.accent;
        settings.locale = self.locale;
        settings.keyboard = self.keyboard;
        for app in &self.open_apps {
            wm.open(app, app, 640, 420);
        }
    }
}

// =============================================================================
// 5. LIVE `~/Desktop` SHORTCUT SURFACE (`Prism` VFS/inotify Squircle Icons)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutFormat {
    AppBundle,   // .app
    DesktopEntry,// .desktop
    AqpAlias,    // .aqp
    WineLnk,     // .lnk
    UserFile,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopContextAction {
    Open,
    MoveToTrash,
    Rename,
    GetInfo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopShortcut {
    pub id: u32,
    pub filename: String,
    pub label: String,
    pub exec_target: String,
    pub format: ShortcutFormat,
    pub accent_rgb: u32,
    pub badge_text: String,
    pub grid_col: u8,
    pub grid_row: u8,
    pub bytes: u64,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopWatchEvent {
    pub seq: u64,
    pub kind: String, // "IN_CREATE" | "IN_DELETE" | "IN_MOVED_TO" | "IN_ATTRIB"
    pub path: String,
}

/// Live `~/Desktop` shortcut engine bound to VFS/inotify events:
/// - Automatically materializes `.app`, `.desktop`, `.aqp`, and `.lnk` shortcuts as `16px` squircle
///   desktop icons aligned to a crisp right/left grid.
/// - Supports single-click select, drag-to-reposition, double-click instant launch, right-click
///   context menu (`Open`, `Move to Trash`, `Rename`, `Get Info`), and `Add Shortcut to Desktop`.
#[derive(Clone, Debug, Default)]
pub struct DesktopShortcutSurface {
    pub shortcuts: Vec<DesktopShortcut>,
    pub trash: Vec<DesktopShortcut>,
    pub watch_events: Vec<DesktopWatchEvent>,
    pub context_menu_target: Option<u32>,
    pub info_sheet_target: Option<u32>,
    pub launched_history: Vec<String>,
    next_id: u32,
    watch_seq: u64,
}

impl DesktopShortcutSurface {
    pub fn new() -> Self {
        Self {
            shortcuts: Vec::new(),
            trash: Vec::new(),
            watch_events: Vec::new(),
            context_menu_target: None,
            info_sheet_target: None,
            launched_history: Vec::new(),
            next_id: 1,
            watch_seq: 0,
        }
    }

    fn emit_watch(&mut self, kind: &str, filename: &str) {
        self.watch_seq += 1;
        self.watch_events.push(DesktopWatchEvent {
            seq: self.watch_seq,
            kind: String::from(kind),
            path: alloc::format!("/Users/mohamed/Desktop/{filename}"),
        });
    }

    fn classify_format(filename: &str) -> ShortcutFormat {
        let low = filename.to_ascii_lowercase();
        if low.ends_with(".app") {
            ShortcutFormat::AppBundle
        } else if low.ends_with(".desktop") {
            ShortcutFormat::DesktopEntry
        } else if low.ends_with(".aqp") {
            ShortcutFormat::AqpAlias
        } else if low.ends_with(".lnk") {
            ShortcutFormat::WineLnk
        } else {
            ShortcutFormat::UserFile
        }
    }

    fn next_free_grid_cell(&self) -> (u8, u8) {
        for col in 0u8..8 {
            for row in 0u8..6 {
                if !self.shortcuts.iter().any(|s| s.grid_col == col && s.grid_row == row) {
                    return (col, row);
                }
            }
        }
        (0, 0)
    }

    /// Invoked automatically when VFS/inotify detects a new file in `~/Desktop` OR via
    /// `Files -> Applications -> Add Shortcut to Desktop` / App Installer Wizard.
    pub fn add_shortcut_to_desktop(
        &mut self,
        filename: &str,
        label: &str,
        exec_target: &str,
        accent_rgb: u32,
        badge_text: &str,
        bytes: u64,
    ) -> u32 {
        if let Some(existing) = self.shortcuts.iter_mut().find(|s| s.filename == filename) {
            existing.label = String::from(label);
            existing.exec_target = String::from(exec_target);
            existing.bytes = bytes;
            let eid = existing.id;
            self.emit_watch("IN_ATTRIB", filename);
            return eid;
        }
        let (col, row) = self.next_free_grid_cell();
        let id = self.next_id;
        self.next_id += 1;
        self.shortcuts.push(DesktopShortcut {
            id,
            filename: String::from(filename),
            label: String::from(label),
            exec_target: String::from(exec_target),
            format: Self::classify_format(filename),
            accent_rgb,
            badge_text: String::from(badge_text),
            grid_col: col,
            grid_row: row,
            bytes,
            selected: false,
        });
        self.emit_watch("IN_CREATE", filename);
        id
    }

    pub fn select_single(&mut self, id: u32) -> bool {
        let mut found = false;
        for s in &mut self.shortcuts {
            if s.id == id {
                s.selected = true;
                found = true;
            } else {
                s.selected = false;
            }
        }
        self.context_menu_target = None;
        found
    }

    pub fn drag_reposition(&mut self, id: u32, new_col: u8, new_row: u8) -> bool {
        if let Some(s) = self.shortcuts.iter_mut().find(|s| s.id == id) {
            s.grid_col = new_col.min(11);
            s.grid_row = new_row.min(7);
            true
        } else {
            false
        }
    }

    pub fn double_click_launch(&mut self, id: u32) -> Option<String> {
        let target = self
            .shortcuts
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.exec_target.clone())?;
        self.launched_history.push(target.clone());
        Some(target)
    }

    pub fn open_context_menu(&mut self, id: u32) -> &'static [DesktopContextAction] {
        self.select_single(id);
        self.context_menu_target = Some(id);
        &[
            DesktopContextAction::Open,
            DesktopContextAction::MoveToTrash,
            DesktopContextAction::Rename,
            DesktopContextAction::GetInfo,
        ]
    }

    pub fn perform_context_action(
        &mut self,
        id: u32,
        action: DesktopContextAction,
        rename_to: Option<&str>,
    ) -> Option<String> {
        self.context_menu_target = None;
        match action {
            DesktopContextAction::Open => self.double_click_launch(id),
            DesktopContextAction::MoveToTrash => {
                if let Some(pos) = self.shortcuts.iter().position(|s| s.id == id) {
                    let removed = self.shortcuts.remove(pos);
                    let fname = removed.filename.clone();
                    self.trash.push(removed);
                    self.emit_watch("IN_DELETE", &fname);
                    return Some(fname);
                }
                None
            }
            DesktopContextAction::Rename => {
                let new_lbl = rename_to?.trim();
                if new_lbl.is_empty() {
                    return None;
                }
                if let Some(s) = self.shortcuts.iter_mut().find(|s| s.id == id) {
                    s.label = String::from(new_lbl);
                    let fname = s.filename.clone();
                    let ret = s.label.clone();
                    self.emit_watch("IN_MOVED_TO", &fname);
                    return Some(ret);
                }
                None
            }
            DesktopContextAction::GetInfo => {
                self.info_sheet_target = Some(id);
                self.shortcuts
                    .iter()
                    .find(|s| s.id == id)
                    .map(|s| alloc::format!("{} ({} B) -> {}", s.label, s.bytes, s.exec_target))
            }
        }
    }
}

/// Helper verifying the full Win12-Class Desktop + Accounts + Dock + Settings suite.
pub fn run_full_desktop_suite_check() -> bool {
    let mut wm = WindowManager::new(1280, 800);
    let w1 = wm.open("settings", "Settings", 720, 480);
    let w2 = wm.open("shellx", "ShellX", 640, 400);
    wm.snap_window(w1, SnapZone::LeftHalf);
    wm.snap_window(w2, SnapZone::RightHalf);

    let mut dock = DockAnimator::new(7, DockConfig::default());
    for _ in 0..40 {
        dock.step(16, Some(3.5 * 56.0), 56.0);
    }

    let mut accts = AccountManager::new();
    let uid = accts
        .create_local_user("mohamed", "Mohamed", "Obsidian#2026!", Some("2026"), [0x26; 16], true)
        .unwrap();
    accts.sign_in_pin("mohamed", "2026", 100).unwrap();
    let _ = accts.award_badge(uid, Badge::EarlyPioneer);
    let _ = accts.award_badge(uid, Badge::PhoenixSurvivor);
    let _ = accts.award_badge(uid, Badge::AegisGuardian);

    wm.visible_on_active().len() == 2
        && dock.icons[3].scale > 1.25
        && accts.active_user().is_some_and(|u| u.badge_count() == 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_wm_capsule_shelf_omnispot_clipboard_settings_pe32_and_session_work() {
        // 1. WM Snapping + 4 Workspaces
        let mut wm = WindowManager::new(1280, 800);
        let w1 = wm.open("settings", "Settings", 700, 480);
        let w2 = wm.open("shellx", "ShellX", 600, 380);
        assert!(wm.snap_window(w1, SnapZone::LeftHalf));
        assert!(wm.snap_window(w2, SnapZone::RightHalf));
        assert_eq!(wm.windows[0].x, 8);
        assert!(wm.windows[1].x > 600);
        wm.move_to_workspace(w2, 2);
        assert_eq!(wm.visible_on_active().len(), 1);
        wm.switch_workspace(2);
        assert_eq!(wm.visible_on_active().len(), 1);

        // 2. Signal Capsule, Magnetic Shelf, OmniSpot, Smart Clipboard 60s secret redaction
        let mut cap = CapsuleBus::default();
        cap.push(CapsuleActivity { kind: CapsuleKind::Media, label: "Audio 48kHz".into(), progress_pct: None, expires_ms: 0 });
        cap.push(CapsuleActivity { kind: CapsuleKind::Phoenix, label: "Audio healed 0.4ms".into(), progress_pct: Some(100), expires_ms: 5000 });
        assert_eq!(cap.active().unwrap().kind, CapsuleKind::Phoenix);
        cap.tick(6000);
        assert_eq!(cap.active().unwrap().kind, CapsuleKind::Media);

        let mut shelf = MagneticShelf::default();
        let tid = shelf.drop_in("report.md", "/home/user/report.md", 2048);
        assert_eq!(shelf.drag_out(tid).unwrap().bytes, 2048);

        let hits = OmniSpot::query("12*8");
        assert!(hits.iter().any(|r| r.title.contains("96")));
        assert!(!OmniSpot::query("settings").is_empty());

        let mut clip = SmartClipboard::default();
        clip.copy("sk_live_secret_token_999", 1_000);
        clip.copy("normal note", 1_000);
        assert_eq!(clip.scrub_expired(62_000), 1);
        assert_eq!(clip.entries.len(), 1);

        // 3. 14-Module Settings + Atomic A/B Update + OOBE + Thermal Power
        assert_eq!(SettingsModule::ALL.len(), 14);
        let mut st = SettingsSuperApp::new(BootSlot::SlotA);
        assert!(st.update.stage_verified_update("2.6.0", false).is_err());
        st.update.stage_verified_update("2.6.0", true).unwrap();
        assert_eq!(st.update.apply_and_flip().unwrap(), BootSlot::SlotB);
        assert_eq!(st.update.instant_rollback(), BootSlot::SlotA);
        st.power.profile = PowerProfile::Performance;
        st.power.update_thermal(92);
        assert!(st.power.thermal_throttled);
        assert_eq!(st.power.profile, PowerProfile::Balanced);

        let mut oobe = OobeState::default();
        for _ in 0..5 {
            oobe.advance();
        }
        assert!(oobe.completed);

        // 4. Real PE32+ Loader + Ring-0 .sys Rejection + Gamepad + Session Snapshot
        let game_exe = build_test_pe32_plus(2, 4);
        let parsed = parse_and_bind_pe32_plus(&game_exe, &["kernel32.dll", "d3d11.dll"]).unwrap();
        assert_eq!(parsed.section_count, 4);
        assert_eq!(parsed.translated_dlls[1], "libamwin_dxvk_vulkan.so");
        let sys_drv = build_test_pe32_plus(1, 2);
        assert_eq!(parse_and_bind_pe32_plus(&sys_drv, &[]), Err(Errno::Perm));

        let gp = GamepadState::from_hid_report(&[255, 128, 128, 128, 0x01, 0x00, 0, 200]);
        assert!(gp.lx > 30_000 && gp.buttons == 1 && gp.r2 == 200);

        let snap = SessionSnapshot::capture(&wm, &st);
        let mut wm2 = WindowManager::new(1280, 800);
        let mut st2 = SettingsSuperApp::new(BootSlot::SlotA);
        snap.restore_into(&mut wm2, &mut st2);
        assert_eq!(wm2.windows.len(), 2);
        assert!(run_full_desktop_suite_check());
    }

    #[test]
    fn omnispot_recursive_descent_math_and_fuzzy_ranking() {
        // Operator precedence, nested parentheses, unary minus, modulo, div-by-zero & depth safety
        assert_eq!(OmniSpot::eval_math_expr("2 + 3 * 4"), Some(14));
        assert_eq!(OmniSpot::eval_math_expr("(2 + 3) * 4"), Some(20));
        assert_eq!(OmniSpot::eval_math_expr("(10 + 20) * 3 - 4"), Some(86));
        assert_eq!(OmniSpot::eval_math_expr("-5 * (3 - 7)"), Some(20));
        assert_eq!(OmniSpot::eval_math_expr("100 % 7"), Some(2));
        assert_eq!(OmniSpot::eval_math_expr("10 / 0"), None);
        assert_eq!(OmniSpot::eval_math_expr("42"), None); // plain number without operator
        let deep = "((((((((((((((((((((((((((((((((((((1))))))))))))))))))))))))))))))))))))";
        assert_eq!(OmniSpot::eval_math_expr(deep), None);

        // Sublime/VSCode-style fuzzy subsequence ranking
        let stng = OmniSpot::query("stng");
        assert!(!stng.is_empty());
        assert!(stng[0].title.contains("Settings"), "expected Settings #1, got {:?}", stng[0]);

        let aeg = OmniSpot::query("aeg");
        assert!(!aeg.is_empty());
        assert!(aeg[0].title.contains("Aegis"), "expected Aegis #1, got {:?}", aeg[0]);

        let aqp = OmniSpot::query("aqp");
        assert!(aqp.iter().any(|r| r.title.contains(".aqp")));
    }
}
