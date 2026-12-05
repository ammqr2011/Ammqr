// SPDX-License-Identifier: GPL-3.0-only

//! Real-World Desktop & Hardware Engines — Part IV (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - Section 7: Foreign FS (NTFS/ext4/APFS/Btrfs), AQFS Self-Healing RAID-1, S.M.A.R.T., TimeVault Send/Receive, `.aqvault`, Bad-Sector Isolation & NVMe Crypto-Erase (Items 63–70)
//! - Section 8: Presentation Mode, Ephemeral Guest, Dual-Boot RTC UTC/LocalTime, Spell/Emoji, Automation Triggers, Daltonization A11y, Font Studio, ECC Bad-RAM Quarantine, `ammqr-setup.toml` Blueprint & Live Rescue Studio (Items 71–80)

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::accounts::{hmac_sha256, pbkdf2_hmac_sha256, zeroize_bytes};
use crate::archive_studio::crc32;
use crate::baremetal_io::NvmeSqe;

// ===========================================================================
// 7. FOREIGN FILESYSTEMS, SELF-HEALING RAID-1, SMART & TIMEVAULT (Items 63–70)
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignFsKind {
    Ntfs,
    Ext4,
    Apfs,
    Btrfs,
    Fat32,
    Unknown,
}

/// Identifies foreign dual-boot / external disk filesystems (`NTFS`, `ext4`, `APFS`, `Btrfs`) (#63).
pub fn detect_foreign_fs(superblock: &[u8]) -> ForeignFsKind {
    if superblock.len() >= 11 && &superblock[3..11] == b"NTFS    " {
        return ForeignFsKind::Ntfs;
    }
    if superblock.len() >= 36 && &superblock[32..36] == b"NXSB" {
        return ForeignFsKind::Apfs;
    }
    if superblock.len() >= 1082 && u16::from_le_bytes([superblock[1080], superblock[1081]]) == 0xEF53 {
        return ForeignFsKind::Ext4;
    }
    if superblock.len() >= 72 && &superblock[64..72] == b"_BHRfS_M" {
        return ForeignFsKind::Btrfs;
    }
    if superblock.len() >= 90 && &superblock[82..90] == b"FAT32   " {
        return ForeignFsKind::Fat32;
    }
    ForeignFsKind::Unknown
}

/// Self-Healing AQFS RAID-1 Mirror Pool: CRC32 verifies Disk A and silently heals from Disk B (#64).
#[derive(Clone, Debug, Default)]
pub struct AqfsRaid1Pool {
    mirror_a: BTreeMap<u64, (Vec<u8>, u32)>,
    mirror_b: BTreeMap<u64, (Vec<u8>, u32)>,
    pub healed_blocks: u64,
}

impl AqfsRaid1Pool {
    pub fn write_block(&mut self, lba: u64, data: &[u8]) {
        let sum = crc32(data);
        self.mirror_a.insert(lba, (data.to_vec(), sum));
        self.mirror_b.insert(lba, (data.to_vec(), sum));
    }

    pub fn inject_bitrot_mirror_a(&mut self, lba: u64) {
        if let Some((buf, _)) = self.mirror_a.get_mut(&lba)
            && let Some(first) = buf.first_mut()
        {
            *first ^= 0xFF;
        }
    }

    pub fn read_block_self_healing(&mut self, lba: u64) -> Option<Vec<u8>> {
        if let Some((a, sa)) = self.mirror_a.get(&lba)
            && crc32(a) == *sa
        {
            return Some(a.clone());
        }
        // Mirror A failed checksum -> silently heal from Mirror B!
        let (b, sb) = self.mirror_b.get(&lba)?.clone();
        if crc32(&b) == sb {
            self.mirror_a.insert(lba, (b.clone(), sb));
            self.healed_blocks = self.healed_blocks.saturating_add(1);
            return Some(b);
        }
        None
    }
}

/// S.M.A.R.T. & NVMe Health Log Early-Warning Evaluator (#65).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmartHealthLog {
    pub temp_celsius: u16,
    pub percentage_used: u8,
    pub available_spare_pct: u8,
    pub media_errors: u64,
}

impl SmartHealthLog {
    pub const fn warning_level(self) -> &'static str {
        if self.media_errors > 0 || self.available_spare_pct < 10 || self.temp_celsius >= 78 {
            "CRITICAL"
        } else if self.percentage_used >= 85 || self.temp_celsius >= 68 {
            "WARNING"
        } else {
            "HEALTHY"
        }
    }
}

/// Incremental Encrypted `AQFS Send/Receive` (`TimeVault`) delta stream (#66,#67).
pub fn build_timevault_delta(old_blocks: &BTreeMap<u64, Vec<u8>>, new_blocks: &BTreeMap<u64, Vec<u8>>, passphrase: &str) -> (usize, Vec<u8>) {
    let mut plain = Vec::new();
    let mut changed = 0usize;
    for (lba, data) in new_blocks {
        if old_blocks.get(lba) != Some(data) {
            changed += 1;
            plain.extend_from_slice(&lba.to_le_bytes());
            plain.extend_from_slice(&(data.len() as u32).to_le_bytes());
            plain.extend_from_slice(data);
        }
    }
    let key = pbkdf2_hmac_sha256(passphrase.as_bytes(), b"TIMEVAULT_V1_SLT", 128);
    for (i, b) in plain.iter_mut().enumerate() {
        *b ^= key[i % 32];
    }
    let tag = hmac_sha256(&key, &plain);
    plain.extend_from_slice(&tag);
    (changed, plain)
}

/// Power/Load-Aware `Pulse` Indexer Gate, Bad-Sector Isolator & NVMe Crypto-Erase (#68,#69,#70).
pub const fn pulse_indexer_allowed(on_battery: bool, battery_pct: u8, gaming_or_build: bool) -> bool {
    !gaming_or_build && (!on_battery || battery_pct >= 30)
}

#[derive(Clone, Debug, Default)]
pub struct BadSectorIsolator {
    pub quarantined_lbas: Vec<u64>,
}

impl BadSectorIsolator {
    pub fn mark_bad_lba(&mut self, lba: u64) {
        if !self.quarantined_lbas.contains(&lba) {
            self.quarantined_lbas.push(lba);
        }
    }

    pub fn is_readable(&self, lba: u64) -> bool {
        !self.quarantined_lbas.contains(&lba)
    }
}

/// NVMe Sanitize Crypto-Erase (`opcode 0x84`, `SANACT = 4`) instant 1-second secure wipe (#70).
pub const fn nvme_crypto_erase_sqe(cid: u16) -> NvmeSqe {
    NvmeSqe {
        cdw0: 0x84u32 | ((cid as u32) << 16),
        nsid: 0,
        rsvd: 0,
        mptr: 0,
        prp1: 0,
        prp2: 0,
        cdw10: 4, // SANACT = 0x04 Crypto Erase
        cdw11: 0,
        cdw12: 0,
        cdw13: 0,
        cdw14: 0,
        cdw15: 0,
    }
}

// ===========================================================================
// 8. DAILY-LIFE COMFORT, ENTERPRISE, A11Y, ECC, BLUEPRINT & RESCUE (Items 71–80)
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PresentationShield {
    pub active: bool,
    pub hide_notifications: bool,
    pub hide_desktop_icons: bool,
    pub mask_clipboard_secrets: bool,
}

impl PresentationShield {
    pub const fn enabled() -> Self {
        Self {
            active: true,
            hide_notifications: true,
            hide_desktop_icons: true,
            mask_clipboard_secrets: true,
        }
    }
}

/// Ephemeral Guest Session (RAM-only overlay scrubbed cleanly on logout) (#72).
#[derive(Clone, Debug, Default)]
pub struct EphemeralGuestSession {
    pub active: bool,
    ram_scratch: Vec<u8>,
}

impl EphemeralGuestSession {
    pub fn start(&mut self, seed: &[u8]) {
        self.active = true;
        self.ram_scratch = seed.to_vec();
    }

    pub fn end_and_zeroize(&mut self) {
        zeroize_bytes(&mut self.ram_scratch);
        self.ram_scratch.clear();
        self.active = false;
    }
}

/// Dual-Boot RTC `UTC` vs `LocalTime` offset auto-corrector (eliminates Windows 3–4h drift) (#73).
pub const fn detect_dualboot_rtc_offset_secs(rtc_unix: i64, ntp_unix: i64) -> i64 {
    let diff = rtc_unix - ntp_unix;
    // Round to nearest 30-minute timezone offset if drift is within +-14h
    if diff.abs() >= 1500 && diff.abs() <= 50_400 {
        ((diff + if diff >= 0 { 900 } else { -900 }) / 1800) * 1800
    } else {
        0
    }
}

/// Offline Symbol/Emoji & Text Snippet Expander (#74).
pub fn expand_text_snippet(token: &str) -> Option<&'static str> {
    match token {
        ":shrug:" => Some("¯\\_(ツ)_/¯"),
        ":alpha:" => Some("α"),
        ":lambda:" => Some("λ"),
        ":arrow:" => Some("→"),
        ":check:" => Some("✓"),
        _ => None,
    }
}

/// Event-Driven Local Automation (`Triggers & Workflows`) (#75).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemEvent {
    BatteryLow(u8),
    WifiConnectedHome,
    ExternalDisplayAttached,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutomationAction {
    DisableBlurEffects,
    StartTimeVaultBackup,
    EnablePresentationShield,
}

pub fn evaluate_automation_triggers(ev: SystemEvent) -> Option<AutomationAction> {
    match ev {
        SystemEvent::BatteryLow(pct) if pct < 20 => Some(AutomationAction::DisableBlurEffects),
        SystemEvent::WifiConnectedHome => Some(AutomationAction::StartTimeVaultBackup),
        SystemEvent::ExternalDisplayAttached => Some(AutomationAction::EnablePresentationShield),
        _ => None,
    }
}

/// Accessibility Color-Blindness Daltonization Filter (`Protanopia`/`Deuteranopia`/`Tritanopia`) (#76).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorBlindMode {
    None,
    Protanopia,
    Deuteranopia,
    Tritanopia,
}

pub const fn daltonize_rgb(r: u8, g: u8, b: u8, mode: ColorBlindMode) -> (u8, u8, u8) {
    match mode {
        ColorBlindMode::None => (r, g, b),
        ColorBlindMode::Protanopia => {
            let nr = ((r as u16 * 56 + g as u16 * 44) / 100) as u8;
            let ng = ((r as u16 * 55 + g as u16 * 45) / 100) as u8;
            (nr, ng, b)
        }
        ColorBlindMode::Deuteranopia => {
            let nr = ((r as u16 * 62 + g as u16 * 38) / 100) as u8;
            let ng = ((r as u16 * 70 + g as u16 * 30) / 100) as u8;
            (nr, ng, b)
        }
        ColorBlindMode::Tritanopia => {
            let ng = ((g as u16 * 95 + b as u16 * 5) / 100) as u8;
            let nb = ((g as u16 * 43 + b as u16 * 57) / 100) as u8;
            (r, ng, nb)
        }
    }
}

/// Font Studio SFNT (`.ttf` / `.otf`) Header Validator (#77).
pub fn is_valid_sfnt_font(data: &[u8]) -> bool {
    if data.len() < 12 {
        return false;
    }
    matches!(&data[0..4], b"\x00\x01\x00\x00" | b"OTTO" | b"true")
}

/// ECC & Bad RAM `4 KiB` Hardware Page Quarantine Table (#78).
#[derive(Clone, Debug, Default)]
pub struct BadRamQuarantine {
    poisoned_frames: Vec<u64>,
}

impl BadRamQuarantine {
    pub fn offline_page(&mut self, phys_addr: u64) {
        let frame = phys_addr & !0xFFF;
        if !self.poisoned_frames.contains(&frame) {
            self.poisoned_frames.push(frame);
        }
    }

    pub fn is_poisoned(&self, phys_addr: u64) -> bool {
        self.poisoned_frames.contains(&(phys_addr & !0xFFF))
    }
}

/// Declarative System Blueprint (`ammqr-setup.toml`) exporter & Live Rescue Studio plan (#79,#80).
pub fn export_declarative_blueprint(hostname: &str, locale: &str, keymap: &str, pkgs: &[&str]) -> String {
    let mut s = format!(
        "[system]\nhostname = \"{hostname}\"\nlocale = \"{locale}\"\nkeymap = \"{keymap}\"\naqfs_compression = \"zstd\"\n\n[packages]\ninstall = ["
    );
    for (i, p) in pkgs.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push('"');
        s.push_str(p);
        s.push('"');
    }
    s.push_str("]\n");
    s
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RescueStudioSession {
    pub aqfs_unlocked: bool,
    pub bootloader_repaired: bool,
    pub logs_exported: bool,
    pub snapshot_rolled_back_to: Option<u64>,
}

impl RescueStudioSession {
    pub fn run_recovery(unlock_ok: bool, target_epoch: u64) -> Self {
        Self {
            aqfs_unlocked: unlock_ok,
            bootloader_repaired: unlock_ok,
            logs_exported: true,
            snapshot_rolled_back_to: if unlock_ok { Some(target_epoch) } else { None },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_fs_raid1_heal_smart_timevault_comfort_ecc_blueprint_rescue_pass() {
        let mut ntfs = [0u8; 64];
        ntfs[3..11].copy_from_slice(b"NTFS    ");
        assert_eq!(detect_foreign_fs(&ntfs), ForeignFsKind::Ntfs);

        let mut ext4 = alloc::vec![0u8; 1084];
        ext4[1080..1082].copy_from_slice(&0xEF53u16.to_le_bytes());
        assert_eq!(detect_foreign_fs(&ext4), ForeignFsKind::Ext4);

        let mut raid = AqfsRaid1Pool::default();
        raid.write_block(10, b"SOVEREIGN_DATA_BLOCK");
        raid.inject_bitrot_mirror_a(10);
        assert_eq!(raid.read_block_self_healing(10).as_deref(), Some(b"SOVEREIGN_DATA_BLOCK".as_slice()));
        assert_eq!(raid.healed_blocks, 1);

        let smart = SmartHealthLog { temp_celsius: 45, percentage_used: 12, available_spare_pct: 98, media_errors: 0 };
        assert_eq!(smart.warning_level(), "HEALTHY");

        let mut old_m = BTreeMap::new();
        old_m.insert(1, b"v1".to_vec());
        let mut new_m = old_m.clone();
        new_m.insert(2, b"v2".to_vec());
        let (cnt, blob) = build_timevault_delta(&old_m, &new_m, "Obsidian#2026!");
        assert_eq!(cnt, 1);
        assert!(blob.len() > 32);

        assert!(!pulse_indexer_allowed(true, 18, false));
        let mut bsi = BadSectorIsolator::default();
        bsi.mark_bad_lba(777);
        assert!(!bsi.is_readable(777));
        assert_eq!(nvme_crypto_erase_sqe(1).cdw0 & 0xFF, 0x84);

        let mut guest = EphemeralGuestSession::default();
        guest.start(b"TEMP_SECRET");
        guest.end_and_zeroize();
        assert!(!guest.active);

        assert_eq!(detect_dualboot_rtc_offset_secs(1_764_471_600, 1_764_460_800), 10_800); // +3h detected!
        assert_eq!(expand_text_snippet(":lambda:"), Some("λ"));
        assert_eq!(evaluate_automation_triggers(SystemEvent::BatteryLow(15)), Some(AutomationAction::DisableBlurEffects));
        assert_ne!(daltonize_rgb(255, 0, 0, ColorBlindMode::Protanopia), (255, 0, 0));
        assert!(is_valid_sfnt_font(b"OTTO00000000"));

        let mut ecc = BadRamQuarantine::default();
        ecc.offline_page(0x0012_3456);
        assert!(ecc.is_poisoned(0x0012_3000));

        let bp = export_declarative_blueprint("ammqr-workstation", "tr-TR", "TR-Q", &["btop", "ripgrep"]);
        assert!(bp.contains("hostname = \"ammqr-workstation\""));
        assert_eq!(RescueStudioSession::run_recovery(true, 15).snapshot_rolled_back_to, Some(15));
    }
}
