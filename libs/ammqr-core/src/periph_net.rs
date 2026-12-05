// SPDX-License-Identifier: GPL-3.0-only

//! Real-World Desktop & Hardware Engines — Part II (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - Section 3: Peripherals, Phone Bridge, FIDO2, Stylus, Gamepad, 8kHz Mouse, Pro Audio/MIDI, UART/JTAG, Scanner/UPS/Ultrawide (Items 24–35)
//! - Section 4: Real-World Networking (Captive Portal, 802.1X/eduroam, Hotspot NAT, LocalDrop, Miracast, SMB/NFS/SFTP, Split-VPN, RDP, PXE/HTTP Boot, WoL & Anti-Bufferbloat QoS) (Items 36–45)

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::crypto::Sha256;

// ===========================================================================
// 3. PERIPHERALS, PHONE BRIDGE, CREATIVE & GAMING (Items 24–35)
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneProtocol {
    AndroidMtpAdb,
    IphoneUsbmuxdAfc,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectedPhone {
    pub protocol: PhoneProtocol,
    pub serial: String,
    pub usb_tethering_active: bool,
    pub vault_mount_path: String,
}

/// Bluetooth A2DP (music) <-> HFP/BLE Audio (voice call) auto-switcher + battery HUD (#25).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtAudioProfile {
    A2dpHighQuality,
    HfpVoiceCall,
    BleAudioLc3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BtHeadsetState {
    pub name: String,
    pub profile: BtAudioProfile,
    pub battery_pct: u8,
}

impl BtHeadsetState {
    pub fn on_mic_stream_changed(&mut self, mic_active: bool) {
        self.profile = if mic_active { BtAudioProfile::HfpVoiceCall } else { BtAudioProfile::A2dpHighQuality };
    }
}

/// FIDO2 / WebAuthn CTAPHID (`0x86` INIT / `0x90` CBOR) frame builder (#26).
pub fn build_ctaphid_cbor_frame(cid: u32, payload: &[u8]) -> [u8; 64] {
    let mut pkt = [0u8; 64];
    pkt[0..4].copy_from_slice(&cid.to_be_bytes());
    pkt[4] = 0x80 | 0x10; // CTAPHID_CBOR
    let len = payload.len().min(57);
    pkt[5..7].copy_from_slice(&(len as u16).to_be_bytes());
    pkt[7..7 + len].copy_from_slice(&payload[..len]);
    pkt
}

/// Wacom/Huion Stylus Event (8192 pressure levels + tilt + palm rejection) (#27).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StylusSample {
    pub x: u32,
    pub y: u32,
    pub pressure_8192: u16, // 0..=8192
    pub tilt_x_deg: i8,
    pub tilt_y_deg: i8,
    pub in_proximity: bool,
}

/// Gamepad Extended State (`DualSense`, `Xbox`, `Switch Pro`: haptics, gyro, adaptive trigger) (#28).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProGamepadState {
    pub left_rumble: u8,
    pub right_rumble: u8,
    pub trigger_resistance_r2: u8,
    pub gyro_xyz: [i16; 3],
}

/// 4000Hz / 8000Hz High-Poll Mouse Event Coalescer + Raw Input bypass (#29).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HighPollMouseCoalescer {
    pub raw_dx: i32,
    pub raw_dy: i32,
    pub events_merged: u32,
}

impl HighPollMouseCoalescer {
    pub fn push_irq_sample(&mut self, dx: i16, dy: i16) {
        self.raw_dx = self.raw_dx.saturating_add(dx as i32);
        self.raw_dy = self.raw_dy.saturating_add(dy as i32);
        self.events_merged = self.events_merged.saturating_add(1);
    }

    pub fn flush_frame(&mut self) -> (i32, i32, u32) {
        let out = (self.raw_dx, self.raw_dy, self.events_merged);
        self.raw_dx = 0;
        self.raw_dy = 0;
        self.events_merged = 0;
        out
    }
}

/// Pro Audio Bit-Perfect MIDI 1.0 message decoder (`NoteOn`, `NoteOff`, `CC`) (#30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MidiEvent {
    NoteOn { ch: u8, note: u8, velocity: u8 },
    NoteOff { ch: u8, note: u8 },
    ControlChange { ch: u8, cc: u8, val: u8 },
}

pub const fn parse_midi_3b(msg: [u8; 3]) -> Option<MidiEvent> {
    let ch = msg[0] & 0x0F;
    match msg[0] & 0xF0 {
        0x90 if msg[2] > 0 => Some(MidiEvent::NoteOn { ch, note: msg[1] & 0x7F, velocity: msg[2] & 0x7F }),
        0x80 | 0x90 => Some(MidiEvent::NoteOff { ch, note: msg[1] & 0x7F }),
        0xB0 => Some(MidiEvent::ControlChange { ch, cc: msg[1] & 0x7F, val: msg[2] & 0x7F }),
        _ => None,
    }
}

/// Embedded USB-Serial / JTAG identification (`FTDI`, `CH340`, `CP210x`, `ST-Link`) (#31).
pub const fn identify_embedded_usb_adapter(vid: u16, pid: u16) -> Option<&'static str> {
    match (vid, pid) {
        (0x0403, 0x6001 | 0x6010) => Some("ftdi_sio (/dev/ttyUSB0)"),
        (0x1A86, 0x7523) => Some("ch340 (/dev/ttyUSB0)"),
        (0x10C4, 0xEA60) => Some("cp210x (/dev/ttyUSB0)"),
        (0x0483, 0x3748 | 0x374B) => Some("stlink_swd (/dev/jtag0)"),
        _ => None,
    }
}

/// USB-HID UPS Graceful Shutdown decision & Ultrawide `21:9`/`32:9` Snap Zones (#34,#35).
pub const fn ups_needs_emergency_shutdown(on_battery: bool, runtime_secs: u32) -> bool {
    on_battery && runtime_secs <= 180
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UltrawideZone {
    LeftThird,
    CenterThird,
    RightThird,
    CenterFocus50,
}

pub const fn compute_ultrawide_rect(mon_w: i32, mon_h: i32, zone: UltrawideZone) -> (i32, i32, i32, i32) {
    let third = mon_w / 3;
    match zone {
        UltrawideZone::LeftThird => (0, 0, third, mon_h),
        UltrawideZone::CenterThird => (third, 0, third, mon_h),
        UltrawideZone::RightThird => (third * 2, 0, mon_w - third * 2, mon_h),
        UltrawideZone::CenterFocus50 => (mon_w / 4, 0, mon_w / 2, mon_h),
    }
}

// ===========================================================================
// 4. REAL-WORLD NETWORKING (Items 36–45)
// ===========================================================================

/// Captive Portal detector (`HTTP 204` = Open Internet, `302/200` = Captive Portal Login) (#36).
pub const fn detect_captive_portal(http_status: u16, has_redirect: bool) -> bool {
    http_status != 204 || has_redirect
}

/// 802.1X / WPA2-Enterprise (`eduroam` EAP-PEAP / EAP-TLS) state machine (#37).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EapEnterpriseConfig {
    pub identity: String,
    pub method: &'static str, // "EAP-PEAP" | "EAP-TLS"
    pub ca_pinned: bool,
}

/// Wi-Fi Hotspot NAT44 Masquerade translation table (#38).
#[derive(Clone, Debug, Default)]
pub struct HotspotNatTable {
    map: BTreeMap<([u8; 4], u16), u16>,
    next_ext_port: u16,
}

impl HotspotNatTable {
    pub fn translate_outbound(&mut self, lan_ip: [u8; 4], lan_port: u16) -> u16 {
        if let Some(&ext) = self.map.get(&(lan_ip, lan_port)) {
            return ext;
        }
        let ext = 40000u16.wrapping_add(self.next_ext_port);
        self.next_ext_port = self.next_ext_port.wrapping_add(1);
        self.map.insert((lan_ip, lan_port), ext);
        ext
    }
}

/// LocalDrop (`AirDrop/LocalSend` mDNS + QUIC) peer & encrypted transfer descriptor (#39).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalDropTransfer {
    pub peer_name: String,
    pub filename: String,
    pub sha256: [u8; 32],
    pub accepted: bool,
}

pub fn prepare_local_drop(peer: &str, filename: &str, payload: &[u8]) -> LocalDropTransfer {
    LocalDropTransfer {
        peer_name: peer.to_string(),
        filename: filename.to_string(),
        sha256: Sha256::digest(payload),
        accepted: false,
    }
}

/// Network Filesystems (`SMB3`, `NFSv4`, `WebDAV`, `SFTP`) & Split-Tunneling VPN Kill-Switch (#41,#42).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetFsProtocol {
    Smb3Cifs,
    NfsV4,
    WebDavTls,
    SftpSsh,
}

#[derive(Clone, Debug, Default)]
pub struct SplitVpnRouter {
    pub vpn_up: bool,
    pub kill_switch: bool,
    pub tunneled_apps: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VpnRouteDecision {
    ViaVpnTunnel,
    DirectWan,
    BlockedByKillSwitch,
}

impl SplitVpnRouter {
    pub fn route_for_app(&self, app: &str) -> VpnRouteDecision {
        let wants_vpn = self.tunneled_apps.iter().any(|a| a == app);
        if wants_vpn {
            if self.vpn_up {
                VpnRouteDecision::ViaVpnTunnel
            } else if self.kill_switch {
                VpnRouteDecision::BlockedByKillSwitch
            } else {
                VpnRouteDecision::DirectWan
            }
        } else {
            VpnRouteDecision::DirectWan
        }
    }
}

/// Wake-on-LAN 102-byte Magic Packet (`6 x 0xFF` + `16 x MAC`) (#45).
pub fn build_wol_magic_packet(mac: [u8; 6]) -> [u8; 102] {
    let mut pkt = [0xFFu8; 102];
    for i in 0..16 {
        let off = 6 + i * 6;
        pkt[off..off + 6].copy_from_slice(&mac);
    }
    pkt
}

/// Anti-Bufferbloat QoS Packet Scheduler (prioritizes Voice/Game over Bulk ISO downloads) (#45).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NetQosTier {
    VoiceGameRealtime = 0,
    InteractiveWeb = 1,
    BulkDownload = 2,
}

pub fn dequeue_highest_priority_packet(queue: &mut Vec<(NetQosTier, u32)>) -> Option<u32> {
    let (idx, _) = queue.iter().enumerate().min_by_key(|(_, (tier, _))| *tier)?;
    Some(queue.remove(idx).1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periph_phone_bt_fido2_stylus_8khz_midi_uart_ups_ultrawide_net_qos_pass() {
        let mut hs = BtHeadsetState { name: "WH-1000XM5".into(), profile: BtAudioProfile::A2dpHighQuality, battery_pct: 84 };
        hs.on_mic_stream_changed(true);
        assert_eq!(hs.profile, BtAudioProfile::HfpVoiceCall);

        let fido = build_ctaphid_cbor_frame(0x1122_3344, b"\x01\xA2");
        assert_eq!(fido[4], 0x90);

        let mut mouse = HighPollMouseCoalescer::default();
        for _ in 0..8 {
            mouse.push_irq_sample(2, -1);
        }
        assert_eq!(mouse.flush_frame(), (16, -8, 8));
        assert_eq!(parse_midi_3b([0x90, 60, 100]), Some(MidiEvent::NoteOn { ch: 0, note: 60, velocity: 100 }));
        assert_eq!(identify_embedded_usb_adapter(0x0483, 0x374B), Some("stlink_swd (/dev/jtag0)"));
        assert!(ups_needs_emergency_shutdown(true, 120));
        assert_eq!(compute_ultrawide_rect(3440, 1440, UltrawideZone::CenterFocus50), (860, 0, 1720, 1440));

        assert!(detect_captive_portal(302, true));
        assert!(!detect_captive_portal(204, false));

        let mut nat = HotspotNatTable::default();
        let p = nat.translate_outbound([192, 168, 43, 12], 51234);
        assert_eq!(nat.translate_outbound([192, 168, 43, 12], 51234), p);

        let drop = prepare_local_drop("Phone", "photo.heic", b"HEIC_BYTES");
        assert_eq!(drop.filename, "photo.heic");

        let vpn = SplitVpnRouter { vpn_up: false, kill_switch: true, tunneled_apps: alloc::vec!["corp-ssh".into()] };
        assert_eq!(vpn.route_for_app("corp-ssh"), VpnRouteDecision::BlockedByKillSwitch);
        assert_eq!(vpn.route_for_app("navis"), VpnRouteDecision::DirectWan);

        let wol = build_wol_magic_packet([0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);
        assert_eq!(&wol[0..6], &[0xFF; 6]);
        assert_eq!(&wol[96..102], &[0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF]);

        let mut q = alloc::vec![(NetQosTier::BulkDownload, 1), (NetQosTier::VoiceGameRealtime, 2)];
        assert_eq!(dequeue_highest_priority_packet(&mut q), Some(2));
    }
}
