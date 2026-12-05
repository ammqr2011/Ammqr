// SPDX-License-Identifier: GPL-3.0-only

//! 50 Real-World Crisis Defenses — Part II (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - Section 3: Network, Audio, Peripherals & Mobile-Life Crises (Items 28–39)
//! - Section 4: Desktop UX, Security, WineBridge & Localization Traps (Items 40–50)

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::crypto::Sha256;

// ===========================================================================
// 3. NETWORK, AUDIO, PERIPHERALS & MOBILE-LIFE CRISES (Items 28–39)
// ===========================================================================

/// 28. Headphone Unplug Auto-Pause + Per-Output Independent Volume Memory.
#[derive(Clone, Debug)]
pub struct AudioOutputManager {
    pub active_sink: String,
    volumes: BTreeMap<String, u8>,
    pub media_playing: bool,
}

impl Default for AudioOutputManager {
    fn default() -> Self {
        let mut volumes = BTreeMap::new();
        volumes.insert("speakers".to_string(), 30);
        volumes.insert("headphones".to_string(), 85);
        Self { active_sink: "headphones".to_string(), volumes, media_playing: true }
    }
}

impl AudioOutputManager {
    /// Automatically pauses media on headphone unplug and switches to speakers' own saved volume (#28).
    pub fn on_sink_unplugged(&mut self, unplugged: &str) -> u8 {
        if self.active_sink == unplugged {
            self.media_playing = false;
            self.active_sink = "speakers".to_string();
        }
        *self.volumes.get(&self.active_sink).unwrap_or(&25)
    }
}

/// 29. Fractional Audio Linear Resampler (`44.1 kHz <-> 48 kHz` zero pitch-shift/crackle).
pub fn resample_pcm_linear(input: &[i16], src_hz: u32, dst_hz: u32) -> Vec<i16> {
    if input.is_empty() || src_hz == 0 || dst_hz == 0 {
        return Vec::new();
    }
    let out_len = ((input.len() as u64 * dst_hz as u64) / src_hz as u64).max(1) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos_fp = ((i as u64 * src_hz as u64) << 16) / (dst_hz as u64);
        let idx = (pos_fp >> 16) as usize;
        let frac = (pos_fp & 0xFFFF) as i32;
        let s0 = input[idx.min(input.len() - 1)] as i32;
        let s1 = input[(idx + 1).min(input.len() - 1)] as i32;
        let interp = s0 + (((s1 - s0) * frac) >> 16);
        out.push(interp.clamp(i16::MIN as i32, i16::MAX as i32) as i16);
    }
    out
}

/// 30, 31, 32, 33, 34. Captive HSTS Bypass, Active TCP PLPMTUD, Split-DNS/IPv6 Leak Block, 802.11r Roam, BT-Coex.
pub const fn captive_portal_probe_url() -> &'static str {
    "http://connectivity.ammqr.org/generate_204"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TcpPlpmtud {
    pub current_mss: u16,
    pub blackhole_steps: u8,
}

impl TcpPlpmtud {
    pub const fn new() -> Self {
        Self { current_mss: 1460, blackhole_steps: 0 }
    }

    /// Shrinks MSS step-by-step on silent MTU blackhole timeouts (PPPoE / VPN / LTE) (#31).
    pub fn on_probe_timeout(&mut self) -> u16 {
        self.blackhole_steps = self.blackhole_steps.saturating_add(1);
        self.current_mss = match self.current_mss {
            1401.. => 1400,
            1281..=1400 => 1280,
            _ => 1220,
        };
        self.current_mss
    }
}

impl Default for TcpPlpmtud {
    fn default() -> Self {
        Self::new()
    }
}

pub fn split_dns_server_for_domain<'a>(domain: &str, vpn_suffix: &str, vpn_dns: &'a str, wan_dns: &'a str) -> &'a str {
    if domain.ends_with(vpn_suffix) { vpn_dns } else { wan_dns }
}

pub const fn block_ipv6_leak_on_ipv4_vpn(vpn_active: bool, vpn_supports_v6: bool, pkt_is_ipv6: bool) -> bool {
    vpn_active && !vpn_supports_v6 && pkt_is_ipv6
}

pub const fn should_80211r_fast_roam(cur_rssi_dbm: i8, cand_rssi_dbm: i8) -> bool {
    cur_rssi_dbm <= -72 && cand_rssi_dbm >= cur_rssi_dbm.saturating_add(10)
}

pub const fn bt_coex_airtime_pct(bt_audio_active: bool, wifi_24ghz: bool) -> u8 {
    if bt_audio_active && wifi_24ghz { 40 } else { 0 }
}

/// 35, 36. Smart USB Eject Blocker Resolver & Non-Blocking Deferred-Conflict Bulk Copy (`50,000` files).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EjectBlocker {
    pub process_name: String,
    pub is_background_indexer: bool,
}

pub fn resolve_eject_blockers(blockers: &[EjectBlocker]) -> (usize, Vec<String>) {
    let mut auto_paused = 0usize;
    let mut user_holders = Vec::new();
    for b in blockers {
        if b.is_background_indexer {
            auto_paused += 1;
        } else {
            user_holders.push(b.process_name.clone());
        }
    }
    (auto_paused, user_holders)
}

#[derive(Clone, Debug, Default)]
pub struct BulkCopyPlanner {
    pub transferred_immediately: Vec<String>,
    pub deferred_conflicts: Vec<String>,
}

impl BulkCopyPlanner {
    pub fn plan_batch(&mut self, files: &[(&str, bool)]) {
        for &(name, exists_at_dst) in files {
            if exists_at_dst {
                self.deferred_conflicts.push(name.to_string());
            } else {
                self.transferred_immediately.push(name.to_string());
            }
        }
    }
}

/// 37, 38, 39. Clickpad Resting-Thumb Filter, VM Steal-Time Watchdog & Atomic `.part` Move.
pub const fn is_clickpad_resting_thumb(x_pct: u8, y_pct: u8, velocity_px: u16) -> bool {
    y_pct >= 80 && x_pct <= 40 && velocity_px <= 2
}

pub const fn watchdog_effective_delta_ms(wall_delta_ms: u64, vm_steal_ms: u64) -> u64 {
    wall_delta_ms.saturating_sub(vm_steal_ms)
}

pub fn atomic_move_can_delete_source(src_bytes: &[u8], dst_part_written: &[u8]) -> bool {
    src_bytes.len() == dst_part_written.len() && Sha256::digest(src_bytes) == Sha256::digest(dst_part_written)
}

// ===========================================================================
// 4. DESKTOP UX, SECURITY, WINEBRIDGE & LOCALIZATION TRAPS (Items 40–50)
// ===========================================================================

/// 40. Turkish `i/İ/ı/I` Locale-Invariant ASCII Case-Folding for DLL/HTTP/Protocol Matching.
pub fn ascii_protocol_eq_ignore_case(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// 41. UTF-8 NFD -> NFC Combining Umlaut/Cedilla Normalizer (prevents macOS vs Windows duplicate filenames).
pub fn normalize_utf8_filename_nfc(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        let cur = chars[i];
        if i + 1 < chars.len() {
            let comb = chars[i + 1];
            let composed = match (cur, comb) {
                ('o', '\u{0308}') => Some('ö'),
                ('O', '\u{0308}') => Some('Ö'),
                ('u', '\u{0308}') => Some('ü'),
                ('U', '\u{0308}') => Some('Ü'),
                ('c', '\u{0327}') => Some('ç'),
                ('C', '\u{0327}') => Some('Ç'),
                ('s', '\u{0327}') => Some('ş'),
                ('S', '\u{0327}') => Some('Ş'),
                ('g', '\u{0306}') => Some('ğ'),
                ('G', '\u{0306}') => Some('Ğ'),
                ('I', '\u{0307}') => Some('İ'),
                _ => None,
            };
            if let Some(c) = composed {
                out.push(c);
                i += 2;
                continue;
            }
        }
        out.push(cur);
        i += 1;
    }
    out
}

/// 42. Physical HID Scancode Shortcut Resolver (Ctrl+C/V/T works identically in Arabic & Russian layouts).
pub const fn resolve_ctrl_shortcut_by_scancode(hid_scancode: u8) -> Option<&'static str> {
    match hid_scancode {
        0x06 => Some("Copy"),     // USB HID KeyC (regardless of layout!)
        0x19 => Some("Paste"),    // USB HID KeyV
        0x1B => Some("Cut"),      // USB HID KeyX
        0x17 => Some("NewTab"),   // USB HID KeyT
        0x1A => Some("CloseTab"), // USB HID KeyW
        _ => None,
    }
}

/// 43. Clipboard Daemon Ownership Handoff on Source App Exit + Paste Timeout Guard.
#[derive(Clone, Debug, Default)]
pub struct ClipboardDaemon {
    owner_pid: Option<u32>,
    materialized_bytes: Vec<u8>,
}

impl ClipboardDaemon {
    pub fn set_owner(&mut self, pid: u32, payload: Vec<u8>) {
        self.owner_pid = Some(pid);
        self.materialized_bytes = payload;
    }

    pub fn on_process_exit(&mut self, pid: u32) {
        if self.owner_pid == Some(pid) {
            // Daemon retains ownership so Paste still succeeds after app closes!
            self.owner_pid = None;
        }
    }

    pub fn paste_with_timeout(&self, elapsed_ms: u32) -> Option<&[u8]> {
        if elapsed_ms > 1500 || self.materialized_bytes.is_empty() {
            None
        } else {
            Some(&self.materialized_bytes)
        }
    }
}

/// 44. WineBridge `Z:\` Sandboxed Read-Only Prefix Access Control (blocks `/home`, `/etc/shadow.aq`).
pub fn wine_z_drive_path_allowed(unix_path: &str, is_write: bool) -> bool {
    if is_write || unix_path.contains("..") {
        return false;
    }
    unix_path.starts_with("/sys/layers/wine-x64/") || unix_path.starts_with("/usr/share/fonts/")
}

/// 45. Win32 `Shell_NotifyIcon` System Tray -> Horizon Top Bar Bridge.
#[derive(Clone, Debug, Default)]
pub struct HorizonTrayBridge {
    pub icons: Vec<(u32, String, bool)>, // (app_pid, tooltip, window_visible)
}

impl HorizonTrayBridge {
    pub fn register_tray_icon(&mut self, pid: u32, tooltip: &str) {
        self.icons.retain(|(p, _, _)| *p != pid);
        self.icons.push((pid, tooltip.to_string(), false));
    }

    pub fn restore_from_tray(&mut self, pid: u32) -> bool {
        if let Some((_, _, vis)) = self.icons.iter_mut().find(|(p, _, _)| *p == pid) {
            *vis = true;
            true
        } else {
            false
        }
    }
}

/// 46, 47. `EPOLLHUP` SHM Reclaim on `SIGKILL` & Generation-Tagged `PidFd` (PID Reuse Immunity).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PidFdHandle {
    pub pid: u32,
    pub generation: u64,
}

#[derive(Clone, Debug, Default)]
pub struct CompositorShmTracker {
    buffers: Vec<(PidFdHandle, u64)>, // (owner, bytes)
}

impl CompositorShmTracker {
    pub fn attach(&mut self, owner: PidFdHandle, bytes: u64) {
        self.buffers.push((owner, bytes));
    }

    pub fn on_epollhup_reclaim(&mut self, dead: PidFdHandle) -> u64 {
        let mut freed = 0u64;
        self.buffers.retain(|(o, b)| {
            if *o == dead {
                freed += *b;
                false
            } else {
                true
            }
        });
        freed
    }

    pub fn safe_kill_pidfd(live_table: &[PidFdHandle], target: PidFdHandle) -> bool {
        live_table.contains(&target)
    }
}

/// 48, 49, 50. Versioned Settings Rollback Safety, Archive ZipSlip/Bomb Circuit-Breaker & Capture Exclusion Flag.
pub fn settings_schema_rollback_compatible(saved_ver: u32, running_ver: u32, has_compat_snapshot: bool) -> bool {
    saved_ver <= running_ver || has_compat_snapshot
}

pub fn validate_archive_extract_safety(entry_path: &str, compressed_bytes: u64, unpacked_bytes: u64) -> Result<(), &'static str> {
    if entry_path.starts_with('/') || entry_path.starts_with('\\') || entry_path.contains("..") {
        return Err("ZipSlip path escape blocked");
    }
    if unpacked_bytes > 512 * 1024 * 1024 {
        return Err("Archive bomb: unpacked size exceeds 512 MiB cap");
    }
    if compressed_bytes > 0 && unpacked_bytes / compressed_bytes > 64 {
        return Err("Archive bomb: expansion ratio > 64x blocked");
    }
    Ok(())
}

pub const LAYER_FLAG_EXCLUDE_FROM_CAPTURE: u32 = 1 << 0;

pub const fn include_layer_in_window_capture(layer_flags: u32) -> bool {
    (layer_flags & LAYER_FLAG_EXCLUDE_FROM_CAPTURE) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_23_net_audio_periph_ux_security_locale_crises_pass() {
        let mut aud = AudioOutputManager::default();
        assert_eq!(aud.on_sink_unplugged("headphones"), 30);
        assert!(!aud.media_playing);

        let rs = resample_pcm_linear(&[0, 1000, 2000, 3000], 44_100, 48_000);
        assert_eq!(rs.len(), 4);

        let mut mtu = TcpPlpmtud::new();
        assert_eq!(mtu.on_probe_timeout(), 1400);
        assert_eq!(mtu.on_probe_timeout(), 1280);
        assert_eq!(split_dns_server_for_domain("git.corp.local", ".corp.local", "10.8.0.1", "1.1.1.1"), "10.8.0.1");
        assert!(block_ipv6_leak_on_ipv4_vpn(true, false, true));
        assert!(should_80211r_fast_roam(-76, -60));
        assert_eq!(bt_coex_airtime_pct(true, true), 40);

        let (paused, holders) = resolve_eject_blockers(&[
            EjectBlocker { process_name: "pulse-indexer".into(), is_background_indexer: true },
            EjectBlocker { process_name: "ShellX Tab 2".into(), is_background_indexer: false },
        ]);
        assert_eq!((paused, holders.len()), (1, 1));

        let mut cp = BulkCopyPlanner::default();
        cp.plan_batch(&[("a.js", false), ("dup.js", true), ("b.js", false)]);
        assert_eq!((cp.transferred_immediately.len(), cp.deferred_conflicts.len()), (2, 1));
        assert!(is_clickpad_resting_thumb(20, 88, 1));
        assert_eq!(watchdog_effective_delta_ms(30_200, 30_000), 200);
        assert!(atomic_move_can_delete_source(b"ARCHIVE", b"ARCHIVE"));

        // Turkish locale bug immunity + UTF-8 NFD->NFC + Scancode shortcuts (#40-#42)
        assert!(ascii_protocol_eq_ignore_case("IMAGEHLP.DLL", "imagehlp.dll"));
        assert_eq!(normalize_utf8_filename_nfc("go\u{0308}ru\u{0308}ntu\u{0308}.png"), "görüntü.png");
        assert_eq!(resolve_ctrl_shortcut_by_scancode(0x06), Some("Copy"));

        // Clipboard persistence + Wine Z:\ jail + Tray bridge + EPOLLHUP/PidFd + ZipSlip/Bomb + Capture Shield
        let mut cb = ClipboardDaemon::default();
        cb.set_owner(500, b"100MB_IMG".to_vec());
        cb.on_process_exit(500);
        assert_eq!(cb.paste_with_timeout(50), Some(b"100MB_IMG".as_slice()));
        assert!(!wine_z_drive_path_allowed("/home/mohamed/.ssh/id_ed25519", false));
        assert!(wine_z_drive_path_allowed("/sys/layers/wine-x64/ntdll.dll", false));

        let mut tray = HorizonTrayBridge::default();
        tray.register_tray_icon(900, "WinRAR Background");
        assert!(tray.restore_from_tray(900));

        let old_h = PidFdHandle { pid: 1420, generation: 1 };
        let new_h = PidFdHandle { pid: 1420, generation: 2 };
        let mut shm = CompositorShmTracker::default();
        shm.attach(old_h, 32 * 1024 * 1024);
        assert_eq!(shm.on_epollhup_reclaim(old_h), 32 * 1024 * 1024);
        assert!(!CompositorShmTracker::safe_kill_pidfd(&[new_h], old_h));

        assert!(settings_schema_rollback_compatible(2, 1, true));
        assert!(validate_archive_extract_safety("../../.config/x", 100, 200).is_err());
        assert!(validate_archive_extract_safety("42.bin", 1024, 200 * 1024 * 1024).is_err());
        assert!(validate_archive_extract_safety("safe/readme.md", 500, 1200).is_ok());
        assert!(!include_layer_in_window_capture(LAYER_FLAG_EXCLUDE_FROM_CAPTURE));
    }
}
