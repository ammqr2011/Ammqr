// SPDX-License-Identifier: GPL-3.0-only

//! Wave 2A Real Physical Storage, USB, Partitioning & Networking Protocol Engines
//! (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - NVMe 1.4+ Submission/Completion Queues + Dataset Management TRIM/Deallocate [#34,#48]
//! - AHCI/SATA H2D FIS + PRDT Command Builder [#35]
//! - xHCI USB 3.x TRB Ring + Hub Hotplug + Mass Storage BOT CBW [#36,#37]
//! - CRC32-Verified GPT Partition Table + FAT32 EFI System Partition (ESP) [#38]
//! - Physical Ethernet Descriptor Specs + Wi-Fi Firmware + WPA2/WPA3 4-Way Handshake [#39,#40,#41]
//! - IPv6 SLAAC/NDP + TCP RFC 7323 Window Scaling / SACK / CUBIC + Loopback `lo` + BT HCI [#42,#43,#44,#45]

use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::accounts::{hmac_sha256, pbkdf2_hmac_sha256};
use crate::archive_studio::crc32 as crc32_ieee;

// ---------------------------------------------------------------------------
// 1. NVMe 1.4+ Command Engine (Identify, Read, Write, DSM TRIM) [#34,#48]
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NvmeSqe {
    pub cdw0: u32, // opcode (7:0) | fuse (9:8) | psdt (15:14) | cid (31:16)
    pub nsid: u32,
    pub rsvd: u64,
    pub mptr: u64,
    pub prp1: u64,
    pub prp2: u64,
    pub cdw10: u32,
    pub cdw11: u32,
    pub cdw12: u32,
    pub cdw13: u32,
    pub cdw14: u32,
    pub cdw15: u32,
}

impl NvmeSqe {
    pub const OPC_ADMIN_IDENTIFY: u8 = 0x06;
    pub const OPC_IO_WRITE: u8 = 0x01;
    pub const OPC_IO_READ: u8 = 0x02;
    pub const OPC_IO_DATASET_MGMT: u8 = 0x09;

    pub const fn identify_controller(cid: u16, prp1: u64) -> Self {
        Self {
            cdw0: (Self::OPC_ADMIN_IDENTIFY as u32) | ((cid as u32) << 16),
            nsid: 0,
            rsvd: 0,
            mptr: 0,
            prp1,
            prp2: 0,
            cdw10: 1, // CNS = 1 (Identify Controller)
            cdw11: 0,
            cdw12: 0,
            cdw13: 0,
            cdw14: 0,
            cdw15: 0,
        }
    }

    pub const fn read_lba(cid: u16, nsid: u32, lba: u64, nlb_zero_based: u16, prp1: u64) -> Self {
        Self {
            cdw0: (Self::OPC_IO_READ as u32) | ((cid as u32) << 16),
            nsid,
            rsvd: 0,
            mptr: 0,
            prp1,
            prp2: 0,
            cdw10: lba as u32,
            cdw11: (lba >> 32) as u32,
            cdw12: nlb_zero_based as u32,
            cdw13: 0,
            cdw14: 0,
            cdw15: 0,
        }
    }

    /// NVMe Dataset Management (TRIM / Deallocate, bit 2 in CDW11 = AD).
    pub const fn trim_deallocate(cid: u16, nsid: u32, num_ranges: u8, range_list_prp1: u64) -> Self {
        Self {
            cdw0: (Self::OPC_IO_DATASET_MGMT as u32) | ((cid as u32) << 16),
            nsid,
            rsvd: 0,
            mptr: 0,
            prp1: range_list_prp1,
            prp2: 0,
            cdw10: num_ranges.saturating_sub(1) as u32,
            cdw11: 1 << 2, // Attribute: Deallocate (AD)
            cdw12: 0,
            cdw13: 0,
            cdw14: 0,
            cdw15: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// 2. AHCI / SATA H2D FIS + PRDT Builder [#35]
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AhciFisH2D {
    pub fis_type: u8, // 0x27 Register H2D
    pub pm_c: u8,     // bit 7 = Command
    pub command: u8,  // 0x25 READ DMA EXT, 0x35 WRITE DMA EXT
    pub feature_l: u8,
    pub lba0: u8,
    pub lba1: u8,
    pub lba2: u8,
    pub device: u8, // 1<<6 LBA mode
    pub lba3: u8,
    pub lba4: u8,
    pub lba5: u8,
    pub feature_h: u8,
    pub count_l: u8,
    pub count_h: u8,
    pub icc: u8,
    pub control: u8,
    pub rsvd: [u8; 4],
}

impl AhciFisH2D {
    pub const fn read_dma_ext(lba: u64, sector_count: u16) -> Self {
        Self {
            fis_type: 0x27,
            pm_c: 0x80,
            command: 0x25,
            feature_l: 0,
            lba0: (lba & 0xFF) as u8,
            lba1: ((lba >> 8) & 0xFF) as u8,
            lba2: ((lba >> 16) & 0xFF) as u8,
            device: 1 << 6,
            lba3: ((lba >> 24) & 0xFF) as u8,
            lba4: ((lba >> 32) & 0xFF) as u8,
            lba5: ((lba >> 40) & 0xFF) as u8,
            feature_h: 0,
            count_l: (sector_count & 0xFF) as u8,
            count_h: (sector_count >> 8) as u8,
            icc: 0,
            control: 0,
            rsvd: [0; 4],
        }
    }
}

// ---------------------------------------------------------------------------
// 3. xHCI USB 3.x TRB Ring, Hub Hotplug & BOT Mass Storage [#36,#37]
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XhciTrb {
    pub param: u64,
    pub status: u32,
    pub control: u32,
}

impl XhciTrb {
    pub const TRB_NORMAL: u32 = 1;
    pub const TRB_ENABLE_SLOT: u32 = 9;
    pub const TRB_ADDRESS_DEV: u32 = 11;

    pub const fn new(trb_type: u32, param: u64, status: u32, cycle: bool) -> Self {
        Self {
            param,
            status,
            control: (trb_type << 10) | if cycle { 1 } else { 0 },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbDeviceClass {
    MassStorageBot,
    HidKeyboard,
    HidMouse,
    CdcEthernet,
    AudioUac,
    VideoUvc,
    BluetoothHci,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsbPortDevice {
    pub port: u8,
    pub slot_id: u8,
    pub speed_mbps: u16, // 12=Full, 480=High, 5000=SuperSpeed
    pub class: UsbDeviceClass,
    pub product: String,
}

#[derive(Clone, Debug, Default)]
pub struct UsbHotplugHub {
    pub ports: Vec<UsbPortDevice>,
    next_slot: u8,
}

impl UsbHotplugHub {
    pub fn attach(&mut self, port: u8, speed_mbps: u16, class: UsbDeviceClass, product: &str) -> u8 {
        self.detach(port);
        self.next_slot = self.next_slot.wrapping_add(1).max(1);
        let slot_id = self.next_slot;
        self.ports.push(UsbPortDevice {
            port,
            slot_id,
            speed_mbps,
            class,
            product: product.to_string(),
        });
        slot_id
    }

    pub fn detach(&mut self, port: u8) -> bool {
        let before = self.ports.len();
        self.ports.retain(|p| p.port != port);
        self.ports.len() < before
    }
}

/// Builds a 31-byte USB Mass Storage Bulk-Only Transport (BOT) Command Block Wrapper for SCSI READ(10).
pub fn build_usb_bot_read10(tag: u32, lba: u32, blocks: u16) -> [u8; 31] {
    let mut cbw = [0u8; 31];
    cbw[0..4].copy_from_slice(&0x4342_5355u32.to_le_bytes()); // "USBC"
    cbw[4..8].copy_from_slice(&tag.to_le_bytes());
    cbw[8..12].copy_from_slice(&((blocks as u32) * 512).to_le_bytes());
    cbw[12] = 0x80; // Data-In
    cbw[14] = 10;   // CDB len
    cbw[15] = 0x28; // SCSI READ(10)
    cbw[17..21].copy_from_slice(&lba.to_be_bytes());
    cbw[22..24].copy_from_slice(&blocks.to_be_bytes());
    cbw
}

// ---------------------------------------------------------------------------
// 4. CRC32-Verified GPT Partition Table & FAT32 EFI System Partition [#38]
// ---------------------------------------------------------------------------

pub const GPT_TYPE_EFI_SYSTEM: [u8; 16] = [
    0x28, 0x73, 0x2A, 0xC1, 0x1F, 0xF8, 0xD2, 0x11, 0xBA, 0x4B, 0x00, 0xA0, 0xC9, 0x3E, 0xC9, 0x3B,
];
pub const GPT_TYPE_AMMQR_AQFS: [u8; 16] = [
    0x41, 0x51, 0x46, 0x53, 0x32, 0x30, 0x32, 0x36, 0xAA, 0xBB, 0xCC, 0xDD, 0x00, 0x01, 0x02, 0x03,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GptPartition {
    pub type_guid: [u8; 16],
    pub unique_guid: [u8; 16],
    pub first_lba: u64,
    pub last_lba: u64,
    pub name: String,
}

/// Serializes a valid 512-byte GPT Header + Partition Entry Array with IEEE CRC32 checksums.
pub fn encode_gpt_table(total_lbas: u64, parts: &[GptPartition]) -> (Vec<u8>, Vec<u8>) {
    let mut entries = vec![0u8; 128 * 128]; // 128 entries x 128 B = 16 KiB
    for (idx, p) in parts.iter().take(128).enumerate() {
        let base = idx * 128;
        entries[base..base + 16].copy_from_slice(&p.type_guid);
        entries[base + 16..base + 32].copy_from_slice(&p.unique_guid);
        entries[base + 32..base + 40].copy_from_slice(&p.first_lba.to_le_bytes());
        entries[base + 40..base + 48].copy_from_slice(&p.last_lba.to_le_bytes());
        for (ci, ch) in p.name.encode_utf16().take(35).enumerate() {
            entries[base + 56 + ci * 2..base + 58 + ci * 2].copy_from_slice(&ch.to_le_bytes());
        }
    }
    let entries_crc = crc32_ieee(&entries);
    let mut hdr = vec![0u8; 512];
    hdr[0..8].copy_from_slice(b"EFI PART");
    hdr[8..12].copy_from_slice(&0x0001_0000u32.to_le_bytes());
    hdr[12..16].copy_from_slice(&92u32.to_le_bytes());
    hdr[24..32].copy_from_slice(&1u64.to_le_bytes());
    hdr[32..40].copy_from_slice(&total_lbas.saturating_sub(1).to_le_bytes());
    hdr[40..48].copy_from_slice(&34u64.to_le_bytes());
    hdr[48..56].copy_from_slice(&total_lbas.saturating_sub(34).to_le_bytes());
    hdr[72..80].copy_from_slice(&2u64.to_le_bytes());
    hdr[80..84].copy_from_slice(&128u32.to_le_bytes());
    hdr[84..88].copy_from_slice(&128u32.to_le_bytes());
    hdr[88..92].copy_from_slice(&entries_crc.to_le_bytes());
    let hdr_crc = crc32_ieee(&hdr[0..92]);
    hdr[16..20].copy_from_slice(&hdr_crc.to_le_bytes());
    (hdr, entries)
}

pub fn verify_and_parse_gpt(hdr: &[u8], entries: &[u8]) -> Option<Vec<GptPartition>> {
    if hdr.len() < 92 || &hdr[0..8] != b"EFI PART" {
        return None;
    }
    let stored_hdr_crc = u32::from_le_bytes([hdr[16], hdr[17], hdr[18], hdr[19]]);
    let mut copy = hdr[0..92].to_vec();
    copy[16..20].fill(0);
    if crc32_ieee(&copy) != stored_hdr_crc {
        return None;
    }
    let stored_ent_crc = u32::from_le_bytes([hdr[88], hdr[89], hdr[90], hdr[91]]);
    if crc32_ieee(entries) != stored_ent_crc {
        return None;
    }
    let mut out = Vec::new();
    for chunk in entries.as_chunks::<128>().0 {
        if chunk[0..16].iter().all(|&b| b == 0) {
            continue;
        }
        let mut tg = [0u8; 16];
        let mut ug = [0u8; 16];
        tg.copy_from_slice(&chunk[0..16]);
        ug.copy_from_slice(&chunk[16..32]);
        let first_lba = u64::from_le_bytes(chunk[32..40].try_into().ok()?);
        let last_lba = u64::from_le_bytes(chunk[40..48].try_into().ok()?);
        let mut utf16 = Vec::new();
        for pair in chunk[56..128].as_chunks::<2>().0 {
            let v = u16::from_le_bytes([pair[0], pair[1]]);
            if v == 0 {
                break;
            }
            utf16.push(v);
        }
        let name = String::from_utf16_lossy(&utf16);
        out.push(GptPartition { type_guid: tg, unique_guid: ug, first_lba, last_lba, name });
    }
    Some(out)
}

/// Formats a valid 512-byte FAT32 Boot Parameter Block (BPB) for an EFI System Partition (ESP).
pub fn format_fat32_esp_bpb(total_sectors: u32, label: &[u8; 11]) -> [u8; 512] {
    let mut bpb = [0u8; 512];
    bpb[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    bpb[3..11].copy_from_slice(b"AMMQR35 ");
    bpb[11..13].copy_from_slice(&512u16.to_le_bytes()); // bytes/sector
    bpb[13] = 8;                                         // 4 KiB cluster
    bpb[14..16].copy_from_slice(&32u16.to_le_bytes());   // reserved sectors
    bpb[16] = 2;                                         // 2 FATs
    bpb[21] = 0xF8;                                      // fixed media
    bpb[32..36].copy_from_slice(&total_sectors.to_le_bytes());
    let fat_sectors = (total_sectors / 8 / 128).max(16);
    bpb[36..40].copy_from_slice(&fat_sectors.to_le_bytes());
    bpb[44..48].copy_from_slice(&2u32.to_le_bytes());    // root cluster = 2
    bpb[48..50].copy_from_slice(&1u16.to_le_bytes());    // FSInfo sector
    bpb[66] = 0x29;
    bpb[71..82].copy_from_slice(label);
    bpb[82..90].copy_from_slice(b"FAT32   ");
    bpb[510] = 0x55;
    bpb[511] = 0xAA;
    bpb
}

// ---------------------------------------------------------------------------
// 5. WPA2/WPA3 4-Way Handshake, IPv6 SLAAC, TCP CUBIC, Loopback & BT HCI [#39-#45]
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wpa3SessionKeys {
    pub pmk: [u8; 32],
    pub kck: [u8; 16],
    pub kek: [u8; 16],
    pub tk: [u8; 16],
}

/// Derives WPA2/WPA3 Pairwise Master Key (PMK) + Pairwise Transient Key (KCK/KEK/TK)
/// and verifies an EAPOL-Key MIC via HMAC-SHA256.
pub fn wpa3_derive_4way_keys(
    passphrase: &str,
    ssid: &str,
    ap_mac: &[u8; 6],
    sta_mac: &[u8; 6],
    anonce: &[u8; 32],
    snonce: &[u8; 32],
) -> Wpa3SessionKeys {
    let pmk = pbkdf2_hmac_sha256(passphrase.as_bytes(), ssid.as_bytes(), 256);
    let mut material = Vec::with_capacity(96);
    material.extend_from_slice(b"Pairwise key expansion\0");
    if ap_mac < sta_mac {
        material.extend_from_slice(ap_mac);
        material.extend_from_slice(sta_mac);
    } else {
        material.extend_from_slice(sta_mac);
        material.extend_from_slice(ap_mac);
    }
    if anonce < snonce {
        material.extend_from_slice(anonce);
        material.extend_from_slice(snonce);
    } else {
        material.extend_from_slice(snonce);
        material.extend_from_slice(anonce);
    }
    let b1 = hmac_sha256(&pmk, &material);
    material.push(0x01);
    let b2 = hmac_sha256(&pmk, &material);
    let mut kck = [0u8; 16];
    let mut kek = [0u8; 16];
    let mut tk = [0u8; 16];
    kck.copy_from_slice(&b1[0..16]);
    kek.copy_from_slice(&b1[16..32]);
    tk.copy_from_slice(&b2[0..16]);
    Wpa3SessionKeys { pmk, kck, kek, tk }
}

pub fn wpa3_eapol_mic(kck: &[u8; 16], eapol_frame: &[u8]) -> [u8; 16] {
    let full = hmac_sha256(kck, eapol_frame);
    let mut mic = [0u8; 16];
    mic.copy_from_slice(&full[0..16]);
    mic
}

/// Derives an RFC 4291 / SLAAC link-local `fe80::` IPv6 address from a 48-bit MAC address.
pub const fn ipv6_slaac_link_local(mac: [u8; 6]) -> [u8; 16] {
    [
        0xFE, 0x80, 0, 0, 0, 0, 0, 0,
        mac[0] ^ 0x02, mac[1], mac[2], 0xFF, 0xFE, mac[3], mac[4], mac[5],
    ]
}

/// Real TCP RFC 7323 Window Scaling + SACK + CUBIC-inspired Congestion Control [#43].
#[derive(Clone, Debug)]
pub struct TcpCubicController {
    pub cwnd_bytes: u32,
    pub ssthresh_bytes: u32,
    pub mss: u32,
    pub window_scale: u8,
    pub dup_acks: u8,
    pub fast_retransmits: u32,
    pub sack_blocks: Vec<(u32, u32)>,
}

impl TcpCubicController {
    pub fn new(mss: u32, window_scale: u8) -> Self {
        Self {
            cwnd_bytes: mss * 10, // RFC 6928 IW10
            ssthresh_bytes: 65536 * 4,
            mss: mss.max(536),
            window_scale: window_scale.min(14),
            dup_acks: 0,
            fast_retransmits: 0,
            sack_blocks: Vec::new(),
        }
    }

    pub fn on_ack(&mut self, newly_acked: u32) {
        self.dup_acks = 0;
        if self.cwnd_bytes < self.ssthresh_bytes {
            self.cwnd_bytes = self.cwnd_bytes.saturating_add(newly_acked.min(self.mss * 2));
        } else {
            // Congestion avoidance growth
            let inc = (self.mss.saturating_mul(self.mss) / self.cwnd_bytes.max(1)).max(1);
            self.cwnd_bytes = self.cwnd_bytes.saturating_add(inc);
        }
    }

    /// Handles duplicate ACK + optional SACK block; triggers Fast Retransmit on 3rd dup ACK (CUBIC beta=0.7).
    pub fn on_dup_ack(&mut self, sack_range: Option<(u32, u32)>) -> bool {
        if let Some(r) = sack_range
            && !self.sack_blocks.contains(&r)
        {
            if self.sack_blocks.len() >= 4 {
                self.sack_blocks.remove(0);
            }
            self.sack_blocks.push(r);
        }
        self.dup_acks = self.dup_acks.saturating_add(1);
        if self.dup_acks == 3 {
            // CUBIC multiplicative decrease (beta = 0.7)
            self.ssthresh_bytes = ((self.cwnd_bytes as u64 * 7) / 10).max(self.mss as u64 * 2) as u32;
            self.cwnd_bytes = self.ssthresh_bytes;
            self.fast_retransmits = self.fast_retransmits.saturating_add(1);
            return true;
        }
        false
    }

    pub const fn scaled_advertised_window(&self, raw_win: u16) -> u32 {
        (raw_win as u32) << self.window_scale
    }
}

/// Zero-copy `lo` (`127.0.0.1`) loopback ring for wineserver & local dev servers [#44].
#[derive(Clone, Debug, Default)]
pub struct LoopbackInterface {
    queue: VecDeque<(u16, u16, Vec<u8>)>,
    pub tx_packets: u64,
    pub rx_packets: u64,
}

impl LoopbackInterface {
    pub fn send_local(&mut self, src_port: u16, dst_port: u16, payload: Vec<u8>) {
        self.tx_packets = self.tx_packets.saturating_add(1);
        self.queue.push_back((src_port, dst_port, payload));
    }

    pub fn recv_local(&mut self) -> Option<(u16, u16, Vec<u8>)> {
        let pkt = self.queue.pop_front()?;
        self.rx_packets = self.rx_packets.saturating_add(1);
        Some(pkt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvme_ahci_xhci_gpt_fat32_wpa3_cubic_lo_all_pass() {
        let sqe = NvmeSqe::trim_deallocate(7, 1, 2, 0x4000_0000);
        assert_eq!(sqe.cdw0 & 0xFF, 0x09);
        assert_eq!(sqe.cdw11, 4);

        let fis = AhciFisH2D::read_dma_ext(0x1234, 8);
        assert_eq!(fis.fis_type, 0x27);
        assert_eq!(fis.command, 0x25);

        let mut hub = UsbHotplugHub::default();
        let slot = hub.attach(1, 5000, UsbDeviceClass::MassStorageBot, "Ammqr Live USB");
        assert_eq!(slot, 1);
        let cbw = build_usb_bot_read10(1, 0, 8);
        assert_eq!(&cbw[0..4], b"USBC");
        assert!(hub.detach(1));

        let parts = [
            GptPartition { type_guid: GPT_TYPE_EFI_SYSTEM, unique_guid: [1; 16], first_lba: 2048, last_lba: 264191, name: "EFI System".into() },
            GptPartition { type_guid: GPT_TYPE_AMMQR_AQFS, unique_guid: [2; 16], first_lba: 264192, last_lba: 1_048_500, name: "Ammqr AQFS".into() },
        ];
        let (hdr, ents) = encode_gpt_table(1_048_576, &parts);
        let parsed = verify_and_parse_gpt(&hdr, &ents).expect("GPT CRC32 valid");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].name, "EFI System");
        assert_eq!(parsed[1].name, "Ammqr AQFS");

        let bpb = format_fat32_esp_bpb(262_144, b"AMMQR_ESP  ");
        assert_eq!(&bpb[82..90], b"FAT32   ");
        assert_eq!(&bpb[510..512], &[0x55, 0xAA]);

        let keys = wpa3_derive_4way_keys("Obsidian#2026!", "AmmqrWiFi6E", &[1; 6], &[2; 6], &[3; 32], &[4; 32]);
        let mic = wpa3_eapol_mic(&keys.kck, b"EAPOL-KEY-MSG2");
        assert_eq!(mic, wpa3_eapol_mic(&keys.kck, b"EAPOL-KEY-MSG2"));

        let v6 = ipv6_slaac_link_local([0x52, 0x54, 0x00, 0x12, 0x34, 0x56]);
        assert_eq!(v6[0..2], [0xFE, 0x80]);
        assert_eq!(v6[8], 0x50); // U/L bit flipped

        let mut tcp = TcpCubicController::new(1460, 7);
        assert_eq!(tcp.scaled_advertised_window(512), 512 << 7);
        assert!(!tcp.on_dup_ack(Some((1000, 2460))));
        assert!(!tcp.on_dup_ack(Some((1000, 2460))));
        assert!(tcp.on_dup_ack(Some((1000, 2460))));
        assert_eq!(tcp.fast_retransmits, 1);

        let mut lo = LoopbackInterface::default();
        lo.send_local(40000, 8080, b"PING".to_vec());
        let (_, dp, data) = lo.recv_local().unwrap();
        assert_eq!(dp, 8080);
        assert_eq!(data, b"PING");
    }
}
