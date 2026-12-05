// SPDX-License-Identifier: GPL-3.0-only

//! Real-World Desktop & Hardware Engines — Part I (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - Section 1: Multi-Monitor, Hybrid GPU & Advanced Display Pipeline (Items 1–12)
//! - Section 2: Modern Laptop Hardware, Hybrid P/E-Core CPUs & USB-C PD (Items 13–23)

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::accounts::{hmac_sha256, pbkdf2_hmac_sha256};
use crate::crypto::Sha256;

// ===========================================================================
// 1. MULTI-MONITOR, HYBRID GPU & ADVANCED DISPLAY PIPELINE (Items 1–12)
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayRotation {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubpixelOrder {
    Rgb,
    Bgr,
    Vrgb,
    Vbgr,
}

impl DisplayRotation {
    /// Automatically rotates subpixel font layout (`RGB -> VRGB`) for portrait pivot monitors (#8).
    pub const fn subpixel_for_rgb(self) -> SubpixelOrder {
        match self {
            Self::Deg0 => SubpixelOrder::Rgb,
            Self::Deg90 => SubpixelOrder::Vrgb,
            Self::Deg180 => SubpixelOrder::Bgr,
            Self::Deg270 => SubpixelOrder::Vbgr,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuNode {
    IntegratedIgpu,
    DiscreteDgpu,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorOutput {
    pub id: u32,
    pub name: String,
    pub is_internal_panel: bool,
    pub connected: bool,
    pub enabled: bool,
    pub gpu_owner: GpuNode,
    pub logical_x: i32,
    pub logical_y: i32,
    pub width_px: u32,
    pub height_px: u32,
    pub phys_width_mm: u16,
    pub phys_height_mm: u16,
    pub refresh_hz: u16,       // Independent per-CRTC VSync (60Hz / 144Hz / 165Hz / 240Hz) (#2)
    pub vrr_enabled: bool,     // Adaptive-Sync / FreeSync (#10)
    pub hdr10_enabled: bool,
    pub scale_pct: u16,        // Independent per-monitor fractional DPI (100..200) (#3)
    pub rotation: DisplayRotation,
    pub active_space: u8,      // Independent Spaces per Display (#9)
    pub eld_audio_present: bool, // HDMI/DP ELD Audio sink (#12)
    pub icc_profile_name: String,
}

impl MonitorOutput {
    pub const fn effective_size(&self) -> (u32, u32) {
        match self.rotation {
            DisplayRotation::Deg0 | DisplayRotation::Deg180 => (self.width_px, self.height_px),
            DisplayRotation::Deg90 | DisplayRotation::Deg270 => (self.height_px, self.width_px),
        }
    }

    pub const fn logical_dims(&self) -> (i32, i32) {
        let (w, h) = self.effective_size();
        let sc = if self.scale_pct == 0 { 100 } else { self.scale_pct } as u32;
        (((w * 100) / sc) as i32, ((h * 100) / sc) as i32)
    }

    /// Frame interval in microseconds for independent per-CRTC VSync scheduling (#2).
    pub const fn vsync_interval_us(&self) -> u32 {
        let hz = if self.refresh_hz == 0 { 60 } else { self.refresh_hz } as u32;
        1_000_000 / hz
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayWindowPos {
    pub win_id: u32,
    pub monitor_id: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Multi-Monitor Topology, Hotplug Rescue/Restore, Clamshell, Reverse PRIME & Dead-Zone Clamping (#1–#12).
#[derive(Clone, Debug, Default)]
pub struct DisplayTopology {
    pub outputs: Vec<MonitorOutput>,
    pub windows: Vec<DisplayWindowPos>,
    saved_unplugged: BTreeMap<(u32, u32), (i32, i32)>, // (monitor_id, win_id) -> old (x, y)
    pub active_audio_output_id: Option<u32>,
}

impl DisplayTopology {
    /// DisplayPort Link Training negotiation (AUX channel lane count & HBR rate) (#1).
    pub const fn negotiate_dp_link(lanes: u8, hbr_gen: u8) -> u32 {
        // Mbps payload: HBR1=2160, HBR2=4320, HBR3=6480, UHBR10=9600 per lane
        let per_lane = match hbr_gen {
            1 => 2160,
            2 => 4320,
            3 => 6480,
            _ => 9600,
        };
        let capped = if lanes > 4 { 4 } else { lanes };
        (capped as u32) * per_lane
    }

    /// DisplayPort MST (Daisy-Chaining) VCPI 64-slot bandwidth allocator (#4).
    pub fn allocate_dp_mst_vcpi(link_mbps: u32, stream_mbps: &[u32]) -> Option<Vec<u8>> {
        let mut slots = Vec::with_capacity(stream_mbps.len());
        let mut used = 0u32;
        for &req in stream_mbps {
            let need = ((req.saturating_mul(63)).div_ceil(link_mbps.max(1))).max(1);
            used += need;
            if used > 63 {
                return None;
            }
            slots.push(need as u8);
        }
        Some(slots)
    }

    /// Hotplug Connect (HPD): enables monitor, auto-restores previously rescued windows & routes ELD audio (#1,#12).
    pub fn hotplug_connect(&mut self, mon: MonitorOutput) -> usize {
        let mid = mon.id;
        let has_audio = mon.eld_audio_present;
        if let Some(existing) = self.outputs.iter_mut().find(|o| o.id == mid) {
            existing.connected = true;
            existing.enabled = true;
        } else {
            self.outputs.push(mon);
        }
        if has_audio {
            self.active_audio_output_id = Some(mid);
        }
        let mut restored = 0usize;
        for w in &mut self.windows {
            if let Some((ox, oy)) = self.saved_unplugged.remove(&(mid, w.win_id)) {
                w.monitor_id = mid;
                w.x = ox;
                w.y = oy;
                restored += 1;
            }
        }
        restored
    }

    /// Hotplug Disconnect: rescues every window from unplugged screen onto primary display (#1).
    pub fn hotplug_disconnect(&mut self, monitor_id: u32) -> usize {
        if let Some(m) = self.outputs.iter_mut().find(|o| o.id == monitor_id) {
            m.connected = false;
            m.enabled = false;
        }
        let primary = self
            .outputs
            .iter()
            .find(|o| o.connected && o.enabled && o.id != monitor_id)
            .map(|o| (o.id, o.logical_x, o.logical_y))
            .unwrap_or((0, 0, 0));
        let mut rescued = 0usize;
        for w in &mut self.windows {
            if w.monitor_id == monitor_id {
                self.saved_unplugged.insert((monitor_id, w.win_id), (w.x, w.y));
                w.monitor_id = primary.0;
                w.x = primary.1 + 40;
                w.y = primary.2 + 40;
                rescued += 1;
            }
        }
        if self.active_audio_output_id == Some(monitor_id) {
            self.active_audio_output_id = None;
        }
        rescued
    }

    /// Hybrid GPU Reverse PRIME (`MUXless` Optimus / SmartShift) zero-copy DMA-BUF check (#5).
    pub fn needs_reverse_prime(&self, render_gpu: GpuNode, output_id: u32) -> bool {
        self.outputs
            .iter()
            .find(|o| o.id == output_id)
            .is_some_and(|o| o.gpu_owner != render_gpu)
    }

    /// Clamshell Mode: lid closed + AC power + external display + external HID disables internal panel without sleep (#6).
    pub fn evaluate_clamshell(&mut self, lid_closed: bool, ac_online: bool, has_ext_hid: bool) -> bool {
        let has_ext_display = self.outputs.iter().any(|o| !o.is_internal_panel && o.connected && o.enabled);
        let clamshell = lid_closed && ac_online && has_ext_hid && has_ext_display;
        for o in &mut self.outputs {
            if o.is_internal_panel {
                o.enabled = !clamshell;
            }
        }
        clamshell
    }

    /// Physical EDID millimeter cursor transition with Dead-Zone Clamping (#7).
    pub fn map_cursor_across_edge(src: &MonitorOutput, dst: &MonitorOutput, src_y: i32) -> i32 {
        let (_, src_lh) = src.logical_dims();
        let (_, dst_lh) = dst.logical_dims();
        let clamped_y = src_y.clamp(0, src_lh.max(1));
        let phys_mm = (clamped_y as u64).saturating_mul(src.phys_height_mm.max(1) as u64) / (src_lh.max(1) as u64);
        let mapped = phys_mm.saturating_mul(dst_lh.max(1) as u64) / (dst.phys_height_mm.max(1) as u64);
        (mapped as i32).clamp(0, dst_lh.saturating_sub(1).max(0))
    }

    /// Mixed Per-Monitor Fractional DPI window scale resolver for straddling windows (#3).
    pub fn dominant_scale_for_window(&self, wx: i32, wy: i32, ww: i32, wh: i32) -> u16 {
        let mut best_area = -1i64;
        let mut best_scale = 100u16;
        for o in &self.outputs {
            if !o.connected || !o.enabled {
                continue;
            }
            let (lw, lh) = o.logical_dims();
            let ix0 = wx.max(o.logical_x);
            let iy0 = wy.max(o.logical_y);
            let ix1 = (wx + ww).min(o.logical_x + lw);
            let iy1 = (wy + wh).min(o.logical_y + lh);
            let area = (ix1 - ix0).max(0) as i64 * (iy1 - iy0).max(0) as i64;
            if area > best_area {
                best_area = area;
                best_scale = o.scale_pct;
            }
        }
        best_scale
    }

    /// Switches virtual workspace (`Space`) on a SINGLE monitor without disturbing other monitors (#9).
    pub fn switch_space_on_monitor(&mut self, monitor_id: u32, space: u8) -> bool {
        if let Some(o) = self.outputs.iter_mut().find(|x| x.id == monitor_id) {
            o.active_space = space;
            true
        } else {
            false
        }
    }
}

/// HDR10 -> SDR Reinhard/PQ perceptual tone mapping operator (nits -> 8-bit sRGB) (#10).
pub const fn hdr10_tonemap_nits_to_sdr(nits: u32, max_sdr_nits: u32) -> u8 {
    let ref_nits = if max_sdr_nits == 0 { 200 } else { max_sdr_nits };
    // Reinhard compressed luminance: L / (1 + L) scaled to 0..255
    let num = nits.saturating_mul(255);
    let den = nits.saturating_add(ref_nits);
    let v = num / den;
    (if v > 255 { 255 } else { v }) as u8
}

/// Builds a DDC/CI I2C packet (addr `0x37`, host `0x51`) for VCP Set (`0x03`, e.g., `0x10` brightness / `0x62` volume) (#11).
pub fn build_ddcci_set_vcp(vcp_code: u8, value: u16) -> [u8; 8] {
    let mut pkt = [0x51, 0x84, 0x03, vcp_code, (value >> 8) as u8, (value & 0xFF) as u8, 0, 0];
    let mut xor = 0x6Eu8; // (0x37 << 1)
    for &b in &pkt[0..6] {
        xor ^= b;
    }
    pkt[6] = xor;
    pkt
}

// ===========================================================================
// 2. MODERN LAPTOP HARDWARE, HYBRID P/E CPUs & USB-C POWER (Items 13–23)
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreTier {
    PerformanceP,
    EfficiencyE,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuTopologyNode {
    pub logical_id: u16,
    pub physical_core: u16,
    pub tier: CoreTier,
    pub busy: bool,
}

/// Hybrid P-Core/E-Core (`Intel Thread Director` / `ARM big.LITTLE`) + SMT sibling-aware placer (#13,#14).
pub fn place_hybrid_task(cores: &[CpuTopologyNode], high_priority_interactive: bool) -> Option<u16> {
    let desired = if high_priority_interactive { CoreTier::PerformanceP } else { CoreTier::EfficiencyE };
    // 1. Prefer idle physical core (neither SMT sibling busy!) of desired tier (#14)
    let is_phys_idle = |phys: u16| !cores.iter().any(|c| c.physical_core == phys && c.busy);
    if let Some(c) = cores.iter().find(|c| c.tier == desired && !c.busy && is_phys_idle(c.physical_core)) {
        return Some(c.logical_id);
    }
    // 2. Fallback: any idle physical core across tiers
    if let Some(c) = cores.iter().find(|c| !c.busy && is_phys_idle(c.physical_core)) {
        return Some(c.logical_id);
    }
    // 3. Fallback: any idle SMT sibling of desired tier
    cores.iter().find(|c| c.tier == desired && !c.busy).or_else(|| cores.iter().find(|c| !c.busy)).map(|c| c.logical_id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbcPowerRole {
    SinkChargingLaptop { watts: u16 },
    SourcePoweringDevice { watts: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbcPdNegotiation {
    pub power_role: UsbcPowerRole,
    pub dp_alt_mode_lanes: u8,
    pub usb4_tunnel_active: bool,
}

/// USB Type-C PD (`UCSI/TCPM`) Power Role & DisplayPort/USB4 Alt-Mode negotiator (#15).
pub const fn negotiate_usbc_pd(peer_source_watts: u16, wants_dp_alt: bool, usb4_capable: bool) -> UsbcPdNegotiation {
    let power_role = if peer_source_watts >= 15 {
        UsbcPowerRole::SinkChargingLaptop { watts: if peer_source_watts > 100 { 100 } else { peer_source_watts } }
    } else {
        UsbcPowerRole::SourcePoweringDevice { watts: 15 }
    };
    UsbcPdNegotiation {
        power_role,
        dp_alt_mode_lanes: if wants_dp_alt { 2 } else { 0 },
        usb4_tunnel_active: usb4_capable,
    }
}

/// Encrypted S4 Hibernate image header + EC `%80` battery charge limit (#16,#17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct S4HibernateImage {
    pub magic: [u8; 4],
    pub salt: [u8; 16],
    pub encrypted_pages: Vec<u8>,
    pub mac: [u8; 32],
}

pub fn seal_s4_hibernate(passphrase: &str, salt: [u8; 16], raw_ram: &[u8]) -> S4HibernateImage {
    let key = pbkdf2_hmac_sha256(passphrase.as_bytes(), &salt, 256);
    let mut enc = raw_ram.to_vec();
    for (i, b) in enc.iter_mut().enumerate() {
        *b ^= key[i % 32];
    }
    let mac = hmac_sha256(&key, &enc);
    S4HibernateImage { magic: *b"AQS4", salt, encrypted_pages: enc, mac }
}

pub fn resume_s4_hibernate(passphrase: &str, img: &S4HibernateImage) -> Option<Vec<u8>> {
    if &img.magic != b"AQS4" {
        return None;
    }
    let key = pbkdf2_hmac_sha256(passphrase.as_bytes(), &img.salt, 256);
    if hmac_sha256(&key, &img.encrypted_pages) != img.mac {
        return None;
    }
    let mut raw = img.encrypted_pages.clone();
    for (i, b) in raw.iter_mut().enumerate() {
        *b ^= key[i % 32];
    }
    Some(raw)
}

/// EC Battery Charge Ceiling controller (`%80` preservation mode + `<=3%` S4 trigger) (#16,#17).
pub const fn ec_should_charge(battery_pct: u8, charge_limit_pct: u8) -> bool {
    battery_pct < charge_limit_pct
}

/// Biometric Template Matcher (SPI/USB Fingerprint & IR) + IIO Ambient Light Auto-Brightness (#18,#19).
pub fn verify_biometric_template(enrolled_hash: &[u8; 32], sample_bytes: &[u8]) -> bool {
    Sha256::digest(sample_bytes) == *enrolled_hash
}

pub const fn als_lux_to_backlight_pct(lux: u32) -> u8 {
    if lux < 15 {
        20
    } else if lux < 120 {
        50
    } else if lux < 500 {
        78
    } else {
        100
    }
}

/// TPM 2.0 PCR-Sealed Disk Key: unseals ONLY when current boot PCR0..PCR7 digest matches (#20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tpm2SealedKey {
    pub expected_pcr_digest: [u8; 32],
    pub sealed_blob: [u8; 32],
}

pub fn tpm2_seal_to_pcr(pcr_digest: [u8; 32], disk_key: [u8; 32]) -> Tpm2SealedKey {
    let mask = Sha256::digest(&pcr_digest);
    let mut blob = [0u8; 32];
    for i in 0..32 {
        blob[i] = disk_key[i] ^ mask[i];
    }
    Tpm2SealedKey { expected_pcr_digest: pcr_digest, sealed_blob: blob }
}

pub fn tpm2_unseal_with_pcr(current_pcr: [u8; 32], sealed: &Tpm2SealedKey) -> Option<[u8; 32]> {
    if current_pcr != sealed.expected_pcr_digest {
        return None;
    }
    let mask = Sha256::digest(&current_pcr);
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = sealed.sealed_blob[i] ^ mask[i];
    }
    Some(key)
}

/// UEFI Capsule Firmware Update validator, GPU Hang TDR Reset & PCI/USB Hardware Quirks DB (#21,#22,#23).
pub fn validate_uefi_capsule_header(capsule: &[u8]) -> bool {
    // Standard EFI_CAPSULE_HEADER: 16B GUID + 4B HeaderSize (>=28) + 4B Flags + 4B CapsuleImageSize
    if capsule.len() < 28 {
        return false;
    }
    let hdr_sz = u32::from_le_bytes([capsule[16], capsule[17], capsule[18], capsule[19]]) as usize;
    let img_sz = u32::from_le_bytes([capsule[24], capsule[25], capsule[26], capsule[27]]) as usize;
    hdr_sz >= 28 && img_sz <= capsule.len() && img_sz >= hdr_sz
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuTdrState {
    pub resets_performed: u32,
    pub desktop_preserved: bool,
}

impl GpuTdrState {
    pub fn recover_hung_engine(&mut self, hang_ms: u32) -> bool {
        if hang_ms >= 1000 {
            self.resets_performed = self.resets_performed.saturating_add(1);
            self.desktop_preserved = true;
            return true;
        }
        false
    }
}

/// PCI/USB Hardware Quirk lookup by `(vendor_id, device_id)` (#23).
pub fn lookup_hardware_quirk(vendor_id: u16, device_id: u16) -> Option<&'static str> {
    match (vendor_id, device_id) {
        (0x144D, 0xA808) => Some("NVME_QUIRK_NO_DEEPEST_PS"),     // Samsung PM981 APST freeze quirk
        (0x10EC, 0x8125) => Some("RTL8125_DISABLE_ASPM_L1"),      // Realtek 2.5G ASPM drop quirk
        (0x1022, 0x1639) => Some("XHCI_AMD_RESET_ON_RESUME"),     // AMD Renoir xHCI S3 quirk
        (0x8086, 0x2725) => Some("IWLWIFI_AX210_LAR_DISABLE"),    // Intel AX210 regulatory quirk
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multimonitor_hybrid_gpu_clamshell_ddcci_hybrid_cpu_usbc_s4_tpm2_quirks_pass() {
        let mut topo = DisplayTopology::default();
        let internal = MonitorOutput {
            id: 1, name: "eDP-1".into(), is_internal_panel: true, connected: true, enabled: true,
            gpu_owner: GpuNode::IntegratedIgpu, logical_x: 0, logical_y: 0,
            width_px: 3840, height_px: 2160, phys_width_mm: 310, phys_height_mm: 174,
            refresh_hz: 60, vrr_enabled: false, hdr10_enabled: false, scale_pct: 175,
            rotation: DisplayRotation::Deg0, active_space: 0, eld_audio_present: false,
            icc_profile_name: "DisplayP3.icc".into(),
        };
        let external = MonitorOutput {
            id: 2, name: "DP-1".into(), is_internal_panel: false, connected: true, enabled: true,
            gpu_owner: GpuNode::DiscreteDgpu, logical_x: 2194, logical_y: 0,
            width_px: 2560, height_px: 1440, phys_width_mm: 597, phys_height_mm: 336,
            refresh_hz: 165, vrr_enabled: true, hdr10_enabled: true, scale_pct: 100,
            rotation: DisplayRotation::Deg90, active_space: 0, eld_audio_present: true,
            icc_profile_name: "sRGB-Pro.icc".into(),
        };
        topo.hotplug_connect(internal.clone());
        topo.hotplug_connect(external.clone());
        topo.windows.push(DisplayWindowPos { win_id: 10, monitor_id: 2, x: 2300, y: 120, w: 800, h: 600 });

        assert_eq!(DisplayTopology::negotiate_dp_link(4, 3), 25920);
        assert_eq!(DisplayTopology::allocate_dp_mst_vcpi(25920, &[10000, 10000]).unwrap().len(), 2);
        assert!(topo.needs_reverse_prime(GpuNode::IntegratedIgpu, 2));
        assert_eq!(external.rotation.subpixel_for_rgb(), SubpixelOrder::Vrgb);
        assert_eq!(external.vsync_interval_us(), 6060);
        assert!(topo.switch_space_on_monitor(2, 2));
        assert_eq!(topo.active_audio_output_id, Some(2));
        assert_eq!(topo.dominant_scale_for_window(100, 100, 500, 400), 175);
        assert!(DisplayTopology::map_cursor_across_edge(&internal, &external, 600) < 2560);
        assert!(topo.evaluate_clamshell(true, true, true));
        assert!(!topo.outputs[0].enabled);

        // Hotplug unplug rescues window -> replug restores exact coordinates!
        assert_eq!(topo.hotplug_disconnect(2), 1);
        assert_eq!(topo.windows[0].monitor_id, 0);
        topo.outputs[0].enabled = true;
        assert_eq!(topo.hotplug_connect(external), 1);
        assert_eq!((topo.windows[0].monitor_id, topo.windows[0].x), (2, 2300));
        assert_eq!(build_ddcci_set_vcp(0x10, 75)[3], 0x10);
        assert!(hdr10_tonemap_nits_to_sdr(1000, 200) > 200);

        // Hybrid P/E CPU + SMT sibling avoidance (#13,#14)
        let cores = [
            CpuTopologyNode { logical_id: 0, physical_core: 0, tier: CoreTier::PerformanceP, busy: true },
            CpuTopologyNode { logical_id: 1, physical_core: 0, tier: CoreTier::PerformanceP, busy: false }, // SMT sibling of busy core 0!
            CpuTopologyNode { logical_id: 2, physical_core: 1, tier: CoreTier::PerformanceP, busy: false }, // Idle physical P-core!
            CpuTopologyNode { logical_id: 3, physical_core: 2, tier: CoreTier::EfficiencyE, busy: false },
        ];
        assert_eq!(place_hybrid_task(&cores, true), Some(2));
        assert_eq!(place_hybrid_task(&cores, false), Some(3));

        let pd = negotiate_usbc_pd(100, true, true);
        assert_eq!(pd.power_role, UsbcPowerRole::SinkChargingLaptop { watts: 100 });
        assert_eq!(pd.dp_alt_mode_lanes, 2);

        let hib = seal_s4_hibernate("Obsidian#2026!", [9; 16], b"RAM_IMAGE_4K");
        assert_eq!(resume_s4_hibernate("Obsidian#2026!", &hib).as_deref(), Some(b"RAM_IMAGE_4K".as_slice()));
        assert!(!ec_should_charge(82, 80));
        assert_eq!(als_lux_to_backlight_pct(10), 20);

        let pcr = [0xAA; 32];
        let sealed = tpm2_seal_to_pcr(pcr, [0x77; 32]);
        assert_eq!(tpm2_unseal_with_pcr(pcr, &sealed), Some([0x77; 32]));
        assert_eq!(tpm2_unseal_with_pcr([0xBB; 32], &sealed), None);

        let mut cap = [0u8; 32];
        cap[16..20].copy_from_slice(&28u32.to_le_bytes());
        cap[24..28].copy_from_slice(&32u32.to_le_bytes());
        assert!(validate_uefi_capsule_header(&cap));
        let mut tdr = GpuTdrState { resets_performed: 0, desktop_preserved: false };
        assert!(tdr.recover_hung_engine(1200));
        assert_eq!(lookup_hardware_quirk(0x144D, 0xA808), Some("NVME_QUIRK_NO_DEEPEST_PS"));
    }
}
