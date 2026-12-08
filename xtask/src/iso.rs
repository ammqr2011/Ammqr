// SPDX-License-Identifier: GPL-3.0-only

//! Pure-Rust UEFI El Torito ISO-9660 + Embedded VFAT/FAT16 ESP Image Builder.
//!
//! Produces spec-compliant bootable UEFI CD/USB ISO-9660 images for both
//! `x86_64` (`BOOTX64.EFI`) and `ARM64` (`BOOTAA64.EFI`) with zero external
//! tools (`xorriso`/`mtools` not required).

use std::env;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Converts a UNIX epoch timestamp into UTC `(year, month, day, hour, minute, second)`.
fn unix_to_utc_ymdhms(secs: u64) -> (i32, u8, u8, u8, u8, u8) {
    let days = (secs / 86_400) as i64;
    let sod = secs % 86_400;
    let hour = (sod / 3600) as u8;
    let min = ((sod % 3600) / 60) as u8;
    let sec = (sod % 60) as u8;
    // Howard Hinnant's civil_from_days algorithm (exact Gregorian calendar)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    (year, m as u8, d as u8, hour, min, sec)
}

/// Resolves deterministic ISO build timestamp from `SOURCE_DATE_EPOCH` (falling back to wall clock).
fn iso_build_timestamp() -> (i32, u8, u8, u8, u8, u8) {
    let epoch = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(1_764_460_800)
        });
    unix_to_utc_ymdhms(epoch)
}

const SECTOR_512: usize = 512;
const SECTOR_ISO: usize = 2048;

// FAT16 parameters: 8 MiB image (16384 * 512B = 4096 ISO sectors).
// Clusters = (16384 - 100) / 2 = 8142 (strictly within FAT16 [4085..65524]).
const FAT_TOTAL_SECTORS: usize = 16_384;
const FAT_RESERVED_SECTORS: usize = 4;
const FAT_NUM_FATS: usize = 2;
const FAT_SECTORS_PER_FAT: usize = 32;
const FAT_ROOT_ENTRIES: usize = 512;
const FAT_ROOT_SECTORS: usize = (FAT_ROOT_ENTRIES * 32) / SECTOR_512; // 32
const FAT_DATA_START_SECTOR: usize =
    FAT_RESERVED_SECTORS + FAT_NUM_FATS * FAT_SECTORS_PER_FAT + FAT_ROOT_SECTORS; // 100
const FAT_SECTORS_PER_CLUSTER: usize = 2;
const FAT_CLUSTER_BYTES: usize = FAT_SECTORS_PER_CLUSTER * SECTOR_512; // 1024

struct Fat16Builder {
    img: Vec<u8>,
    next_cluster: u16,
}

impl Fat16Builder {
    fn new(volume_label: &[u8; 11]) -> Self {
        let mut img = vec![0u8; FAT_TOTAL_SECTORS * SECTOR_512];

        // BPB (BIOS Parameter Block) for FAT16
        img[0] = 0xEB;
        img[1] = 0x3C;
        img[2] = 0x90;
        img[3..11].copy_from_slice(b"AMMQROS2");
        img[11..13].copy_from_slice(&(SECTOR_512 as u16).to_le_bytes());
        img[13] = FAT_SECTORS_PER_CLUSTER as u8;
        img[14..16].copy_from_slice(&(FAT_RESERVED_SECTORS as u16).to_le_bytes());
        img[16] = FAT_NUM_FATS as u8;
        img[17..19].copy_from_slice(&(FAT_ROOT_ENTRIES as u16).to_le_bytes());
        img[19..21].copy_from_slice(&(FAT_TOTAL_SECTORS as u16).to_le_bytes());
        img[21] = 0xF8; // Fixed/hard disk media descriptor
        img[22..24].copy_from_slice(&(FAT_SECTORS_PER_FAT as u16).to_le_bytes());
        img[24..26].copy_from_slice(&63u16.to_le_bytes()); // Sectors per track
        img[26..28].copy_from_slice(&255u16.to_le_bytes()); // Heads
        img[28..32].copy_from_slice(&0u32.to_le_bytes()); // Hidden sectors
        img[32..36].copy_from_slice(&0u32.to_le_bytes()); // Total sectors 32-bit
        img[36] = 0x80; // Drive number
        img[38] = 0x29; // Extended boot signature
        img[39..43].copy_from_slice(&0x2026_0002u32.to_le_bytes()); // Volume serial
        img[43..54].copy_from_slice(volume_label);
        img[54..62].copy_from_slice(b"FAT16   ");
        img[510] = 0x55;
        img[511] = 0xAA;

        let mut b = Self {
            img,
            next_cluster: 2,
        };
        // Reserved FAT entries 0 and 1
        b.set_fat_entry(0, 0xFFF8);
        b.set_fat_entry(1, 0xFFFF);

        // Volume label entry in root dir
        let root_off = (FAT_RESERVED_SECTORS + FAT_NUM_FATS * FAT_SECTORS_PER_FAT) * SECTOR_512;
        b.img[root_off..root_off + 11].copy_from_slice(volume_label);
        b.img[root_off + 11] = 0x08; // ATTR_VOLUME_ID

        b
    }

    fn set_fat_entry(&mut self, cluster: u16, val: u16) {
        let bytes = val.to_le_bytes();
        for f in 0..FAT_NUM_FATS {
            let fat_start = (FAT_RESERVED_SECTORS + f * FAT_SECTORS_PER_FAT) * SECTOR_512;
            let off = fat_start + (cluster as usize) * 2;
            self.img[off..off + 2].copy_from_slice(&bytes);
        }
    }

    fn cluster_offset(cluster: u16) -> usize {
        (FAT_DATA_START_SECTOR + ((cluster as usize) - 2) * FAT_SECTORS_PER_CLUSTER) * SECTOR_512
    }

    fn alloc_chain(&mut self, data: &[u8]) -> u16 {
        let needed = data.len().div_ceil(FAT_CLUSTER_BYTES).max(1);
        let first = self.next_cluster;
        for i in 0..needed {
            let cur = first + (i as u16);
            let next = if i + 1 < needed { cur + 1 } else { 0xFFFF };
            self.set_fat_entry(cur, next);
            let off = Self::cluster_offset(cur);
            let src_start = i * FAT_CLUSTER_BYTES;
            if src_start < data.len() {
                let src_end = (src_start + FAT_CLUSTER_BYTES).min(data.len());
                self.img[off..off + (src_end - src_start)]
                    .copy_from_slice(&data[src_start..src_end]);
            }
        }
        self.next_cluster += needed as u16;
        first
    }

    fn create_dir_cluster(&mut self, parent_cluster: u16) -> u16 {
        let cl = self.next_cluster;
        self.next_cluster += 1;
        self.set_fat_entry(cl, 0xFFFF);
        let off = Self::cluster_offset(cl);
        // "." entry
        self.img[off..off + 11].copy_from_slice(b".          ");
        self.img[off + 11] = 0x10;
        self.img[off + 26..off + 28].copy_from_slice(&cl.to_le_bytes());
        // ".." entry
        let off2 = off + 32;
        self.img[off2..off2 + 11].copy_from_slice(b"..         ");
        self.img[off2 + 11] = 0x10;
        self.img[off2 + 26..off2 + 28].copy_from_slice(&parent_cluster.to_le_bytes());
        cl
    }

    fn dir_region(&self, dir_cluster: u16) -> (usize, usize) {
        if dir_cluster == 0 {
            let start = (FAT_RESERVED_SECTORS + FAT_NUM_FATS * FAT_SECTORS_PER_FAT) * SECTOR_512;
            (start, FAT_ROOT_SECTORS * SECTOR_512)
        } else {
            (Self::cluster_offset(dir_cluster), FAT_CLUSTER_BYTES)
        }
    }

    fn find_free_slots(&self, dir_cluster: u16, count: usize) -> usize {
        let (start, len) = self.dir_region(dir_cluster);
        let slots = len / 32;
        let mut run = 0usize;
        for i in 0..slots {
            let off = start + i * 32;
            if self.img[off] == 0x00 || self.img[off] == 0xE5 {
                run += 1;
                if run == count {
                    return start + (i + 1 - count) * 32;
                }
            } else {
                run = 0;
            }
        }
        panic!("FAT16 directory full (cluster {dir_cluster})");
    }

    fn lfn_checksum(short_name: &[u8; 11]) -> u8 {
        let mut sum: u8 = 0;
        for &b in short_name {
            sum = sum.rotate_right(1).wrapping_add(b);
        }
        sum
    }

    fn write_entry(
        &mut self,
        dir_cluster: u16,
        short_name: &[u8; 11],
        long_name: Option<&str>,
        attr: u8,
        first_cluster: u16,
        size: u32,
    ) {
        let lfn_entries = if let Some(ln) = long_name {
            let u16s: Vec<u16> = ln.encode_utf16().collect();
            u16s.len().div_ceil(13)
        } else {
            0
        };
        let mut off = self.find_free_slots(dir_cluster, lfn_entries + 1);

        if let Some(ln) = long_name {
            let csum = Self::lfn_checksum(short_name);
            let mut u16s: Vec<u16> = ln.encode_utf16().collect();
            u16s.push(0x0000);
            while u16s.len() < lfn_entries * 13 {
                u16s.push(0xFFFF);
            }
            for seq_rev in (0..lfn_entries).rev() {
                let ord = (seq_rev as u8 + 1) | if seq_rev + 1 == lfn_entries { 0x40 } else { 0 };
                let chunk = &u16s[seq_rev * 13..(seq_rev + 1) * 13];
                let slot = &mut self.img[off..off + 32];
                slot.fill(0);
                slot[0] = ord;
                for i in 0..5 {
                    slot[1 + i * 2..3 + i * 2].copy_from_slice(&chunk[i].to_le_bytes());
                }
                slot[11] = 0x0F; // ATTR_LONG_NAME
                slot[12] = 0;
                slot[13] = csum;
                for i in 0..6 {
                    slot[14 + i * 2..16 + i * 2].copy_from_slice(&chunk[5 + i].to_le_bytes());
                }
                slot[26] = 0;
                slot[27] = 0;
                for i in 0..2 {
                    slot[28 + i * 2..30 + i * 2].copy_from_slice(&chunk[11 + i].to_le_bytes());
                }
                off += 32;
            }
        }

        let slot = &mut self.img[off..off + 32];
        slot.fill(0);
        slot[0..11].copy_from_slice(short_name);
        slot[11] = attr;
        slot[26..28].copy_from_slice(&first_cluster.to_le_bytes());
        slot[28..32].copy_from_slice(&size.to_le_bytes());
    }

    fn add_dir(&mut self, parent: u16, short_name: &[u8; 11], long_name: Option<&str>) -> u16 {
        let cl = self.create_dir_cluster(parent);
        self.write_entry(parent, short_name, long_name, 0x10, cl, 0);
        cl
    }

    fn add_file(
        &mut self,
        parent: u16,
        short_name: &[u8; 11],
        long_name: Option<&str>,
        data: &[u8],
    ) {
        let cl = self.alloc_chain(data);
        self.write_entry(parent, short_name, long_name, 0x20, cl, data.len() as u32);
    }
}

fn write_both_u16(buf: &mut [u8], v: u16) {
    buf[0..2].copy_from_slice(&v.to_le_bytes());
    buf[2..4].copy_from_slice(&v.to_be_bytes());
}

fn write_both_u32(buf: &mut [u8], v: u32) {
    buf[0..4].copy_from_slice(&v.to_le_bytes());
    buf[4..8].copy_from_slice(&v.to_be_bytes());
}

fn make_iso_dir_record(lba: u32, size: u32, flags: u8, name: &[u8]) -> Vec<u8> {
    let mut len = 33 + name.len();
    if !len.is_multiple_of(2) {
        len += 1;
    }
    let mut rec = vec![0u8; len];
    rec[0] = len as u8;
    rec[1] = 0; // Extended attribute length
    write_both_u32(&mut rec[2..10], lba);
    write_both_u32(&mut rec[10..18], size);
    let (yr, mo, dy, hr, mi, sc) = iso_build_timestamp();
    rec[18] = (yr - 1900).clamp(70, 255) as u8; // years since 1900
    rec[19] = mo;
    rec[20] = dy;
    rec[21] = hr;
    rec[22] = mi;
    rec[23] = sc;
    rec[24] = 0;
    rec[25] = flags;
    write_both_u16(&mut rec[28..32], 1); // Volume sequence number
    rec[32] = name.len() as u8;
    rec[33..33 + name.len()].copy_from_slice(name);
    rec
}

fn pad_ascii(dst: &mut [u8], s: &str) {
    dst.fill(b' ');
    let bytes = s.as_bytes();
    let n = bytes.len().min(dst.len());
    dst[..n].copy_from_slice(&bytes[..n]);
}

/// Builds a bootable UEFI El Torito ISO-9660 image with an embedded FAT16
/// EFI System Partition containing Limine UEFI (`BOOTX64.EFI` or `BOOTAA64.EFI`),
/// `limine.conf`, and `ammqr-kernel`.
pub fn build_uefi_iso(
    out_iso: &Path,
    limine_efi_path: &Path,
    limine_efi_name: &str,
    kernel_elf_path: &Path,
    volume_id: &str,
) {
    let limine_bytes = fs::read(limine_efi_path).expect("read limine EFI");
    let kernel_bytes = fs::read(kernel_elf_path).expect("read release kernel ELF");
    let limine_conf = b"timeout: 0\nserial: yes\n\n/Ammqr OS v1.0.0\n    protocol: limine\n    path: boot():/boot/ammqr-kernel\n    cmdline: ammqr.mode=desktop\n";

    // 1. Build embedded 8 MiB FAT16 EFI System Partition image
    let mut fat = Fat16Builder::new(b"AMMQR_OS_10");
    let efi_dir = fat.add_dir(0, b"EFI        ", None);
    let efi_boot_dir = fat.add_dir(efi_dir, b"BOOT       ", None);

    let efi_short: [u8; 11] = if limine_efi_name.eq_ignore_ascii_case("BOOTX64.EFI") {
        *b"BOOTX64 EFI"
    } else {
        *b"BOOTAA64EFI"
    };
    fat.add_file(efi_boot_dir, &efi_short, None, &limine_bytes);

    let boot_dir = fat.add_dir(0, b"BOOT       ", Some("boot"));
    let limine_dir = fat.add_dir(boot_dir, b"LIMINE     ", Some("limine"));
    fat.add_file(boot_dir, b"AMMQR-~1   ", Some("ammqr-kernel"), &kernel_bytes);
    fat.add_file(limine_dir, b"LIMINE~1CON", Some("limine.conf"), limine_conf);
    fat.add_file(0, b"LIMINE~1CON", Some("limine.conf"), limine_conf);

    let esp_img = fat.img;
    assert_eq!(esp_img.len() % SECTOR_ISO, 0);
    let esp_iso_sectors = (esp_img.len() / SECTOR_ISO) as u32;
    let esp_512_sectors = (esp_img.len() / SECTOR_512) as u16;
    let conf_iso_sectors = limine_conf.len().div_ceil(SECTOR_ISO) as u32;
    let kernel_iso_sectors = kernel_bytes.len().div_ceil(SECTOR_ISO) as u32;

    // 2. ISO-9660 LBA layout:
    //  0..15 : System area (zeros)
    //  16    : Primary Volume Descriptor (PVD)
    //  17    : El Torito Boot Record Volume Descriptor
    //  18    : Volume Descriptor Set Terminator
    //  19    : El Torito Boot Catalog
    //  20    : Root Directory (`/` -> BOOT/, LIMINE.CONF;1, EFIBOOT.IMG;1)
    //  21    : `/BOOT` Directory (`AMMQR-KERNEL;1`, `LIMINE/`)
    //  22    : `/BOOT/LIMINE` Directory (`LIMINE.CONF;1`)
    //  23    : L-Path Table
    //  24    : M-Path Table
    //  25..  : `LIMINE.CONF` payload
    //  ..    : `AMMQR-KERNEL` ELF payload
    //  ..    : Embedded EFI System Partition FAT16 image (`EFIBOOT.IMG`)
    const LBA_PVD: u32 = 16;
    const LBA_BOOT_REC: u32 = 17;
    const LBA_TERM: u32 = 18;
    const LBA_BOOT_CAT: u32 = 19;
    const LBA_ROOT_DIR: u32 = 20;
    const LBA_BOOT_DIR: u32 = 21;
    const LBA_LIMINE_DIR: u32 = 22;
    const LBA_PT_L: u32 = 23;
    const LBA_PT_M: u32 = 24;
    const LBA_CONF_DATA: u32 = 25;
    let lba_kernel_data: u32 = LBA_CONF_DATA + conf_iso_sectors;
    let lba_esp_img: u32 = lba_kernel_data + kernel_iso_sectors;

    let total_iso_sectors = lba_esp_img + esp_iso_sectors + 16;
    let mut iso = vec![0u8; (total_iso_sectors as usize) * SECTOR_ISO];

    // Root Directory (LBA 20)
    let mut root_dir = Vec::new();
    let dot_rec = make_iso_dir_record(LBA_ROOT_DIR, SECTOR_ISO as u32, 0x02, &[0x00]);
    let dotdot_rec = make_iso_dir_record(LBA_ROOT_DIR, SECTOR_ISO as u32, 0x02, &[0x01]);
    root_dir.extend_from_slice(&dot_rec);
    root_dir.extend_from_slice(&dotdot_rec);
    root_dir.extend_from_slice(&make_iso_dir_record(LBA_BOOT_DIR, SECTOR_ISO as u32, 0x02, b"BOOT"));
    root_dir.extend_from_slice(&make_iso_dir_record(lba_esp_img, esp_img.len() as u32, 0x00, b"EFIBOOT.IMG;1"));
    root_dir.extend_from_slice(&make_iso_dir_record(LBA_CONF_DATA, limine_conf.len() as u32, 0x00, b"LIMINE.CONF;1"));
    let root_off = (LBA_ROOT_DIR as usize) * SECTOR_ISO;
    iso[root_off..root_off + root_dir.len()].copy_from_slice(&root_dir);

    // `/BOOT` Directory (LBA 21)
    let mut boot_dir_iso = Vec::new();
    boot_dir_iso.extend_from_slice(&make_iso_dir_record(LBA_BOOT_DIR, SECTOR_ISO as u32, 0x02, &[0x00]));
    boot_dir_iso.extend_from_slice(&make_iso_dir_record(LBA_ROOT_DIR, SECTOR_ISO as u32, 0x02, &[0x01]));
    boot_dir_iso.extend_from_slice(&make_iso_dir_record(lba_kernel_data, kernel_bytes.len() as u32, 0x00, b"AMMQR-KERNEL;1"));
    boot_dir_iso.extend_from_slice(&make_iso_dir_record(LBA_LIMINE_DIR, SECTOR_ISO as u32, 0x02, b"LIMINE"));
    let boot_off = (LBA_BOOT_DIR as usize) * SECTOR_ISO;
    iso[boot_off..boot_off + boot_dir_iso.len()].copy_from_slice(&boot_dir_iso);

    // `/BOOT/LIMINE` Directory (LBA 22)
    let mut limine_dir_iso = Vec::new();
    limine_dir_iso.extend_from_slice(&make_iso_dir_record(LBA_LIMINE_DIR, SECTOR_ISO as u32, 0x02, &[0x00]));
    limine_dir_iso.extend_from_slice(&make_iso_dir_record(LBA_BOOT_DIR, SECTOR_ISO as u32, 0x02, &[0x01]));
    limine_dir_iso.extend_from_slice(&make_iso_dir_record(LBA_CONF_DATA, limine_conf.len() as u32, 0x00, b"LIMINE.CONF;1"));
    let limine_off = (LBA_LIMINE_DIR as usize) * SECTOR_ISO;
    iso[limine_off..limine_off + limine_dir_iso.len()].copy_from_slice(&limine_dir_iso);

    // Path tables (3 directories: 1=root, 2=BOOT, 3=LIMINE)
    let mut pt_l = Vec::new();
    // 1: root (parent 1)
    pt_l.extend_from_slice(&[1, 0]);
    pt_l.extend_from_slice(&LBA_ROOT_DIR.to_le_bytes());
    pt_l.extend_from_slice(&1u16.to_le_bytes());
    pt_l.extend_from_slice(&[0x00, 0x00]);
    // 2: BOOT (parent 1)
    pt_l.extend_from_slice(&[4, 0]);
    pt_l.extend_from_slice(&LBA_BOOT_DIR.to_le_bytes());
    pt_l.extend_from_slice(&1u16.to_le_bytes());
    pt_l.extend_from_slice(b"BOOT");
    // 3: LIMINE (parent 2)
    pt_l.extend_from_slice(&[6, 0]);
    pt_l.extend_from_slice(&LBA_LIMINE_DIR.to_le_bytes());
    pt_l.extend_from_slice(&2u16.to_le_bytes());
    pt_l.extend_from_slice(b"LIMINE");

    let mut pt_m = Vec::new();
    pt_m.extend_from_slice(&[1, 0]);
    pt_m.extend_from_slice(&LBA_ROOT_DIR.to_be_bytes());
    pt_m.extend_from_slice(&1u16.to_be_bytes());
    pt_m.extend_from_slice(&[0x00, 0x00]);
    pt_m.extend_from_slice(&[4, 0]);
    pt_m.extend_from_slice(&LBA_BOOT_DIR.to_be_bytes());
    pt_m.extend_from_slice(&1u16.to_be_bytes());
    pt_m.extend_from_slice(b"BOOT");
    pt_m.extend_from_slice(&[6, 0]);
    pt_m.extend_from_slice(&LBA_LIMINE_DIR.to_be_bytes());
    pt_m.extend_from_slice(&2u16.to_be_bytes());
    pt_m.extend_from_slice(b"LIMINE");

    let pt_l_off = (LBA_PT_L as usize) * SECTOR_ISO;
    iso[pt_l_off..pt_l_off + pt_l.len()].copy_from_slice(&pt_l);
    let pt_m_off = (LBA_PT_M as usize) * SECTOR_ISO;
    iso[pt_m_off..pt_m_off + pt_m.len()].copy_from_slice(&pt_m);

    // Primary Volume Descriptor (LBA 16)
    let pvd = &mut iso[(LBA_PVD as usize) * SECTOR_ISO..(LBA_PVD as usize + 1) * SECTOR_ISO];
    pvd[0] = 0x01;
    pvd[1..6].copy_from_slice(b"CD001");
    pvd[6] = 0x01;
    pad_ascii(&mut pvd[8..40], "AMMQR OS V2");
    pad_ascii(&mut pvd[40..72], volume_id);
    write_both_u32(&mut pvd[80..88], total_iso_sectors);
    write_both_u16(&mut pvd[120..124], 1); // Volume set size
    write_both_u16(&mut pvd[124..128], 1); // Volume sequence
    write_both_u16(&mut pvd[128..132], SECTOR_ISO as u16); // Logical block size
    write_both_u32(&mut pvd[132..140], pt_l.len() as u32); // Path table size
    pvd[140..144].copy_from_slice(&LBA_PT_L.to_le_bytes());
    pvd[148..152].copy_from_slice(&LBA_PT_M.to_be_bytes());
    // Root directory record inside PVD (bytes 156..190)
    pvd[156..156 + dot_rec.len()].copy_from_slice(&dot_rec);
    pad_ascii(&mut pvd[190..318], "AMMQR OS V1.0 LEANCORE");
    pad_ascii(&mut pvd[318..446], "AMMQR PROJECT (AMMQR.ORG)");
    pad_ascii(&mut pvd[446..574], "XTASK PURE-RUST UEFI ISO BUILDER");
    pad_ascii(&mut pvd[574..702], "AMMQR OS V1.0.0 RELEASE");
    let (yr, mo, dy, hr, mi, sc) = iso_build_timestamp();
    let pvd_ts = format!("{yr:04}{mo:02}{dy:02}{hr:02}{mi:02}{sc:02}00\0");
    let pvd_ts_bytes = pvd_ts.as_bytes();
    pvd[813..830].copy_from_slice(&pvd_ts_bytes[..17]);
    pvd[830..847].copy_from_slice(&pvd_ts_bytes[..17]);
    pvd[847..864].copy_from_slice(b"0000000000000000\0");
    pvd[864..881].copy_from_slice(&pvd_ts_bytes[..17]);
    pvd[881] = 0x01; // File structure version

    // El Torito Boot Record Volume Descriptor (LBA 17)
    let br = &mut iso[(LBA_BOOT_REC as usize) * SECTOR_ISO..(LBA_BOOT_REC as usize + 1) * SECTOR_ISO];
    br[0] = 0x00;
    br[1..6].copy_from_slice(b"CD001");
    br[6] = 0x01;
    let et_id = b"EL TORITO SPECIFICATION";
    br[7..7 + et_id.len()].copy_from_slice(et_id);
    br[71..75].copy_from_slice(&LBA_BOOT_CAT.to_le_bytes());

    // Volume Descriptor Set Terminator (LBA 18)
    let term = &mut iso[(LBA_TERM as usize) * SECTOR_ISO..(LBA_TERM as usize + 1) * SECTOR_ISO];
    term[0] = 0xFF;
    term[1..6].copy_from_slice(b"CD001");
    term[6] = 0x01;

    // El Torito Boot Catalog (LBA 19)
    let cat = &mut iso[(LBA_BOOT_CAT as usize) * SECTOR_ISO..(LBA_BOOT_CAT as usize + 1) * SECTOR_ISO];
    // Validation Entry (32 bytes)
    cat[0] = 0x01; // Header ID
    cat[1] = 0xEF; // Platform ID: UEFI (0xEF)
    let dev_id = b"AMMQR OS V1 UEFI";
    cat[4..4 + dev_id.len()].copy_from_slice(dev_id);
    cat[30] = 0x55;
    cat[31] = 0xAA;
    let mut csum: u16 = 0;
    for i in 0..16 {
        let w = u16::from_le_bytes([cat[i * 2], cat[i * 2 + 1]]);
        csum = csum.wrapping_add(w);
    }
    let fix = 0u16.wrapping_sub(csum);
    cat[28..30].copy_from_slice(&fix.to_le_bytes());

    // Initial/Default Entry (bytes 32..64)
    cat[32] = 0x88; // Bootable
    cat[33] = 0x00; // No emulation
    cat[34..36].copy_from_slice(&0u16.to_le_bytes()); // Load segment
    cat[36] = 0x00; // System type
    cat[38..40].copy_from_slice(&esp_512_sectors.to_le_bytes()); // Sector count (512-byte sectors)
    cat[40..44].copy_from_slice(&lba_esp_img.to_le_bytes()); // Load RBA (2048-byte LBA)

    // Write ISO payloads: limine.conf, ammqr-kernel, and embedded ESP image
    let conf_off = (LBA_CONF_DATA as usize) * SECTOR_ISO;
    iso[conf_off..conf_off + limine_conf.len()].copy_from_slice(limine_conf);
    let kern_off = (lba_kernel_data as usize) * SECTOR_ISO;
    iso[kern_off..kern_off + kernel_bytes.len()].copy_from_slice(&kernel_bytes);
    let esp_off = (lba_esp_img as usize) * SECTOR_ISO;
    iso[esp_off..esp_off + esp_img.len()].copy_from_slice(&esp_img);

    if let Some(parent) = out_iso.parent() {
        fs::create_dir_all(parent).expect("create ISO output parent");
    }
    fs::write(out_iso, &iso).expect("write UEFI ISO");
    println!(
        "[xtask:iso] Built {} ({} KiB, El Torito UEFI FAT16 ESP)",
        out_iso.display(),
        iso.len() / 1024
    );
}
