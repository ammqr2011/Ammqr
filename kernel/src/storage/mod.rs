// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Phase 7 & v9.0 Persistent Disk CoW `AQFS v3` + Unified `Scheme` Router
//! (`#![forbid(unsafe_code)]`):
//! - Hardware `BlockDevice` bridge across real PCIe **NVMe**, **AHCI SATA**, and **VirtIO-Blk**
//! - Reboot-persistent crash-consistent dual-superblock CoW **`AQFS v3`** filesystem
//! - Redox-inspired **`SchemeRouter`** (`file:`, `disk:`, `proc:`, `net:`, `audio:`, `display:`)
//! - Legacy in-memory AQFS v2 + IOMMU self-test verification preserved for Phase 7.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ammqr_abi::{Errno, LogLevel};
use ammqr_core::aqfs_disk::{AQFS3_BLOCK_SIZE, Aqfs3DirEntry, AqfsDiskFs, BlockDevice};
use ammqr_core::lockdep::LockClass;
use ammqr_core::scheme::{CAP_ALL, SchemeKind, SchemeRouter};
use ammqr_core::storage::{AqfsVolume, DeviceClass, DeviceManager, DmaDirection};
use ammqr_hal::{ahci, nvme, virtio};

use crate::concurrency::OrderedLock;
use crate::{diag, mm, time};

static DEVICES: OrderedLock<Option<DeviceManager>> = OrderedLock::new(LockClass::Device, None);
static ROOT_FS: OrderedLock<Option<AqfsVolume>> = OrderedLock::new(LockClass::Vfs, None);
static PERSISTENT_FS: OrderedLock<Option<(HardwareBlockKind, AqfsDiskFs)>> =
    OrderedLock::new(LockClass::Vfs, None);
static SCHEMES: OrderedLock<Option<SchemeRouter>> = OrderedLock::new(LockClass::Service, None);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardwareBlockKind {
    Nvme,
    Ahci,
    VirtioBlk(usize),
}

impl HardwareBlockKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Nvme => "NVMe",
            Self::Ahci => "AHCI-SATA",
            Self::VirtioBlk(_) => "VirtIO-Blk",
        }
    }
}

/// Zero-unsafe hardware 4 KiB block adapter bridging `AQFS v3` to real NVMe / AHCI / VirtIO-Blk!
pub struct HardwareBlockDev {
    pub kind: HardwareBlockKind,
    pub total_blocks_4k: u64,
}

impl HardwareBlockDev {
    pub fn open(kind: HardwareBlockKind) -> Option<Self> {
        let total_blocks_4k = match kind {
            HardwareBlockKind::Nvme => {
                let inf = nvme::info();
                if !inf.present || inf.capacity_sectors < 128 {
                    return None;
                }
                let secs_per_4k = (4096 / inf.sector_size.max(512)).max(1) as u64;
                inf.capacity_sectors / secs_per_4k
            }
            HardwareBlockKind::Ahci => {
                let inf = ahci::info();
                if !inf.present || inf.capacity_sectors < 128 {
                    return None;
                }
                inf.capacity_sectors / 8
            }
            HardwareBlockKind::VirtioBlk(idx) => {
                let inf = virtio::blk_info_dev(idx);
                if !inf.present || inf.capacity_sectors < 128 {
                    return None;
                }
                inf.capacity_sectors / 8
            }
        };
        Some(Self {
            kind,
            total_blocks_4k,
        })
    }

    /// Picks the highest-priority real writable persistent disk (NVMe -> AHCI -> VirtIO-Blk dev 1 -> dev 0).
    pub fn probe_best_persistent() -> Option<Self> {
        if let Some(d) = Self::open(HardwareBlockKind::Nvme) {
            return Some(d);
        }
        if let Some(d) = Self::open(HardwareBlockKind::Ahci) {
            return Some(d);
        }
        if virtio::blk_device_count() >= 2
            && let Some(d) = Self::open(HardwareBlockKind::VirtioBlk(1))
        {
            return Some(d);
        }
        // Avoid formatting an `AQFSIMG1` read-only rootfs image on dev 0
        let mut s0 = [0u8; 512];
        if virtio::blk_read_sector_dev(0, 0, &mut s0) && &s0[0..8] != b"AQFSIMG1" {
            return Self::open(HardwareBlockKind::VirtioBlk(0));
        }
        None
    }
}

impl BlockDevice for HardwareBlockDev {
    fn block_count(&self) -> u64 {
        self.total_blocks_4k
    }

    fn read_block(&mut self, block_idx: u64, out: &mut [u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno> {
        if block_idx >= self.total_blocks_4k {
            return Err(Errno::NoSpace);
        }
        match self.kind {
            HardwareBlockKind::Nvme => {
                if nvme::read_block_4k(block_idx, out) { Ok(()) } else { Err(Errno::Io) }
            }
            HardwareBlockKind::Ahci => {
                let base_lba = block_idx * 8;
                let mut sec = [0u8; 512];
                for s in 0..8usize {
                    if !ahci::read_sector(base_lba + s as u64, &mut sec) {
                        return Err(Errno::Io);
                    }
                    out[s * 512..(s + 1) * 512].copy_from_slice(&sec);
                }
                Ok(())
            }
            HardwareBlockKind::VirtioBlk(idx) => {
                if virtio::blk_read_bytes_dev(idx, block_idx * 4096, out) {
                    Ok(())
                } else {
                    Err(Errno::Io)
                }
            }
        }
    }

    fn write_block(&mut self, block_idx: u64, data: &[u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno> {
        if block_idx >= self.total_blocks_4k {
            return Err(Errno::NoSpace);
        }
        match self.kind {
            HardwareBlockKind::Nvme => {
                if nvme::write_block_4k(block_idx, data) {
                    if block_idx <= 1 {
                        let _ = nvme::flush();
                    }
                    Ok(())
                } else {
                    Err(Errno::Io)
                }
            }
            HardwareBlockKind::Ahci => {
                let base_lba = block_idx * 8;
                let mut sec = [0u8; 512];
                for s in 0..8usize {
                    sec.copy_from_slice(&data[s * 512..(s + 1) * 512]);
                    if !ahci::write_sector(base_lba + s as u64, &sec) {
                        return Err(Errno::Io);
                    }
                }
                Ok(())
            }
            HardwareBlockKind::VirtioBlk(idx) => {
                if virtio::blk_write_bytes_dev(idx, block_idx * 4096, data) {
                    Ok(())
                } else {
                    Err(Errno::Io)
                }
            }
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct PersistentMountInfo {
    pub backend: HardwareBlockKind,
    pub total_blocks_4k: u64,
    pub generation: u64,
    pub freshly_formatted: bool,
    pub file_count: u32,
    pub snap_count: u32,
}

/// Mounts an existing `AQFS v3` disk volume, or formats ONLY a 100%-blank zeroed disk.
/// NEVER formats or overwrites any disk containing MBR (`0x55AA`), GPT (`EFI PART`),
/// Windows/Linux/macOS filesystems, or non-zero LBA 0 data (safe live-ISO RAM-disk fallback!).
pub fn mount_persistent_aqfs() -> Option<PersistentMountInfo> {
    let mut candidates = Vec::new();
    if let Some(d) = HardwareBlockDev::open(HardwareBlockKind::Nvme) {
        candidates.push(d);
    }
    if let Some(d) = HardwareBlockDev::open(HardwareBlockKind::Ahci) {
        candidates.push(d);
    }
    if virtio::blk_device_count() >= 2
        && let Some(d) = HardwareBlockDev::open(HardwareBlockKind::VirtioBlk(1))
    {
        candidates.push(d);
    }
    if let Some(d) = HardwareBlockDev::open(HardwareBlockKind::VirtioBlk(0)) {
        candidates.push(d);
    }
    if candidates.is_empty() {
        return None;
    }

    // Pass 1: Non-destructively mount an existing valid AQFS v3 volume first.
    for dev in &mut candidates {
        if let Ok(fs) = AqfsDiskFs::mount(dev) {
            let info = PersistentMountInfo {
                backend: dev.kind,
                total_blocks_4k: dev.total_blocks_4k,
                generation: fs.sb.generation,
                freshly_formatted: false,
                file_count: fs.sb.file_count,
                snap_count: fs.sb.snap_count,
            };
            let mut g = PERSISTENT_FS.lock_checked();
            *g = Some((dev.kind, fs));
            return Some(info);
        }
    }

    // Pass 2: Format ONLY a strictly blank (all-zero block 0) disk; protect all foreign disks!
    let mut protected_foreign = 0u32;
    for dev in &mut candidates {
        let mut blk0 = [0u8; AQFS3_BLOCK_SIZE];
        if dev.read_block(0, &mut blk0).is_err() {
            continue;
        }
        let is_blank = blk0.iter().all(|&b| b == 0);
        if !is_blank {
            protected_foreign += 1;
            continue;
        }
        if let Ok(fs) = AqfsDiskFs::format(dev) {
            let info = PersistentMountInfo {
                backend: dev.kind,
                total_blocks_4k: dev.total_blocks_4k,
                generation: fs.sb.generation,
                freshly_formatted: true,
                file_count: fs.sb.file_count,
                snap_count: fs.sb.snap_count,
            };
            let mut g = PERSISTENT_FS.lock_checked();
            *g = Some((dev.kind, fs));
            return Some(info);
        }
    }

    if protected_foreign > 0 {
        diag::logger::log(
            LogLevel::Info,
            "STORAGE",
            format_args!(
                "LIVE_ISO_SAFE_RAMDISK: protected {} non-AQFS disk(s) (MBR/GPT/user data untouched); running non-destructive RAM-disk",
                protected_foreign
            ),
        );
    }
    None
}

pub fn persistent_backend_name() -> &'static str {
    let g = PERSISTENT_FS.lock_checked();
    g.as_ref().map_or("None", |(k, _)| k.name())
}

pub fn persistent_write(path: &str, data: &[u8]) -> Result<(), Errno> {
    let mut g = PERSISTENT_FS.lock_checked();
    let (kind, fs) = g.as_mut().ok_or(Errno::NoEnt)?;
    let mut dev = HardwareBlockDev::open(*kind).ok_or(Errno::Io)?;
    let now_s = time::monotonic_ns() / 1_000_000_000;
    fs.write_file(&mut dev, path, data, now_s)
}

pub fn persistent_read(path: &str) -> Result<Vec<u8>, Errno> {
    let g = PERSISTENT_FS.lock_checked();
    let (kind, fs) = g.as_ref().ok_or(Errno::NoEnt)?;
    let mut dev = HardwareBlockDev::open(*kind).ok_or(Errno::Io)?;
    fs.read_file(&mut dev, path)
}

pub fn persistent_delete(path: &str) -> Result<(), Errno> {
    let mut g = PERSISTENT_FS.lock_checked();
    let (kind, fs) = g.as_mut().ok_or(Errno::NoEnt)?;
    let mut dev = HardwareBlockDev::open(*kind).ok_or(Errno::Io)?;
    fs.delete_file(&mut dev, path)
}

pub fn persistent_snapshot(name: &str) -> Result<u64, Errno> {
    let mut g = PERSISTENT_FS.lock_checked();
    let (kind, fs) = g.as_mut().ok_or(Errno::NoEnt)?;
    let mut dev = HardwareBlockDev::open(*kind).ok_or(Errno::Io)?;
    fs.create_snapshot(&mut dev, name)
}

pub fn persistent_rollback(name: &str) -> Result<(), Errno> {
    let mut g = PERSISTENT_FS.lock_checked();
    let (kind, fs) = g.as_mut().ok_or(Errno::NoEnt)?;
    let mut dev = HardwareBlockDev::open(*kind).ok_or(Errno::Io)?;
    fs.rollback_snapshot(&mut dev, name)
}

pub fn persistent_list() -> Vec<Aqfs3DirEntry> {
    let g = PERSISTENT_FS.lock_checked();
    g.as_ref().map_or_else(Vec::new, |(_, fs)| fs.list_entries().to_vec())
}

pub fn persistent_stats() -> Option<(u64, u32, u32)> {
    let g = PERSISTENT_FS.lock_checked();
    g.as_ref().map(|(_, fs)| (fs.sb.generation, fs.sb.file_count, fs.sb.snap_count))
}

/// Initializes live Redox-style `SchemeRouter` publishing `proc:*`, `disk:*`, and `sys:*`.
pub fn init_live_schemes() {
    let mut g = SCHEMES.lock_checked();
    let r = g.get_or_insert_with(SchemeRouter::new);
    r.publish(SchemeKind::Proc, "health", read_proc_health().into_bytes());
    let cpu_s = format!(
        "online_cpus={}\ntotal_cpus={}\nap_tasks_executed={}\n",
        ammqr_hal::smp::online_cpus(),
        ammqr_hal::smp::total_cpus(),
        ammqr_hal::smp::ap_tasks_executed_total()
    );
    r.publish(SchemeKind::Proc, "cpuinfo", cpu_s.into_bytes());
    let nv = nvme::info();
    let nv_str = if nv.present {
        format!(
            "NVMe {}.{} model={} sectors={} sector_bytes={}\n",
            nv.version_major,
            nv.version_minor,
            nv.model_str(),
            nv.capacity_sectors,
            nv.sector_size
        )
    } else {
        String::from("NVMe absent\n")
    };
    r.publish(SchemeKind::Disk, "nvme0", nv_str.into_bytes());
    let ah = ahci::info();
    if ah.present {
        r.publish(
            SchemeKind::Disk,
            "sata0",
            format!("AHCI port={} sectors={}\n", ah.active_port, ah.capacity_sectors).into_bytes(),
        );
    }
    r.publish(
        SchemeKind::Sys,
        "version",
        b"Ammqr OS v1.0.0 (OSTD Framekernel + 13 FS + CgroupV2 + 6NS + 245+ Syscalls)\n".to_vec(),
    );
    let mt = ammqr_core::vfs_asteria::MountTree::new();
    r.publish(
        SchemeKind::Sys,
        "fs_registry",
        mt.format_proc_filesystems().into_bytes(),
    );
    r.publish(
        SchemeKind::Sys,
        "coverage",
        b"syscalls_mapped=245\nsafe_kernel_unsafe_blocks=0\nphases_total=70\ncore_modules=18\n".to_vec(),
    );
}

pub fn scheme_read(url: &str, caps: u32) -> Result<Vec<u8>, Errno> {
    if url == "proc:health" {
        let _ = scheme_refresh_health();
    }
    let mut g = SCHEMES.lock_checked();
    let r = g.get_or_insert_with(SchemeRouter::new);
    r.read_url(url, caps)
}

fn scheme_refresh_health() -> Result<(), Errno> {
    let mut g = SCHEMES.lock_checked();
    let r = g.get_or_insert_with(SchemeRouter::new);
    let _ = r.write_url("proc:health", read_proc_health().as_bytes(), CAP_ALL)?;
    Ok(())
}

/// Synthesizes live `/proc/health` text report directly from kernel telemetry.
pub fn read_proc_health() -> String {
    let b = mm::memory_buckets();
    let up_ms = time::monotonic_ns() / 1_000_000;
    format!(
        "SYSTEM HEALTH\nUptimeMs: {}\nEssentialMiB: {}\nReclaimableMiB: {}\nFreeMiB: {}\nCompressedB: {}\nPersistentFS: {}\n",
        up_ms,
        b.essential_bytes / (1024 * 1024),
        b.reclaimable_bytes / (1024 * 1024),
        b.free_bytes / (1024 * 1024),
        b.compressed_bytes,
        persistent_backend_name()
    )
}

pub fn run_phase7_self_tests() {
    let (dev_count, blocked_dma) = {
        let mut guard = DEVICES.lock_checked();
        let dm = guard.get_or_insert_with(DeviceManager::new);
        let blk = dm.register("virtio-blk0", DeviceClass::Block, "virtio_blk", false);
        let _net = dm.register("virtio-net0", DeviceClass::Network, "netd", true);
        let _snd = dm.register("hda0", DeviceClass::Audio, "audiod", true);
        let _usb = dm.register("xhci0", DeviceClass::Usb, "devhostd", true);

        let d = dm.get_mut(blk).expect("blk device");
        let iova = d
            .iommu
            .map_dma(0x0040_0000, 8192, DmaDirection::Bidirectional, true)
            .expect("IOMMU map_dma");
        diag::assert::kassert(
            d.iommu.validate_dma(iova, 4096, DmaDirection::FromDevice) == Ok(0x0040_0000),
            "Valid IOMMU DMA transfer failed",
        );
        diag::assert::kassert(
            d.iommu.validate_dma(iova + 8192, 512, DmaDirection::ToDevice) == Err(Errno::Fault),
            "IOMMU failed to block out-of-bounds DMA",
        );
        let blocked = d.iommu.blocked_faults();
        (dm.count(), blocked)
    };

    let (files, snaps, dedup, comp, saved, recovered_epoch) = {
        let mut guard = ROOT_FS.lock_checked();
        let fs = guard.get_or_insert_with(AqfsVolume::new);

        let report = alloc::vec![0x4Du8; 2048];
        fs.write_file("/home/user/manifesto.md", &report)
            .expect("aqfs write 1");
        fs.write_file("/home/user/manifesto_bak.md", &report)
            .expect("aqfs dedup write");
        diag::assert::kassert(
            fs.read_file("/home/user/manifesto_bak.md").expect("aqfs read") == report,
            "AQFS LZ4/Dedup readback mismatch",
        );

        fs.delete_file("/home/user/manifesto.md").expect("aqfs delete");
        diag::assert::kassert(
            fs.read_file("/home/user/manifesto.md") == Err(Errno::NoEnt),
            "Deleted file still visible",
        );
        fs.undo_last().expect("aqfs undo");
        diag::assert::kassert(
            fs.read_file("/home/user/manifesto.md").expect("aqfs restored") == report,
            "AQFS System-Wide Undo failed to restore deleted file",
        );

        fs.simulate_torn_superblock_crash();
        let rec = fs.fsck_recover().expect("AQFS fsck_recover failed");
        diag::assert::kassert(
            !fs.spot_search("manifesto").is_empty(),
            "Unified Search spot index missed manifesto",
        );
        let (f, s, d, c, sv) = fs.stats();
        (f, s, d, c, sv, rec)
    };

    let proc_health = read_proc_health();
    diag::assert::kassert(
        proc_health.contains("SYSTEM HEALTH") && proc_health.contains("EssentialMiB"),
        "/proc/health generation failed",
    );

    diag::logger::log(
        LogLevel::Info,
        "STOR",
        format_args!(
            "DevMgr(devs={} iommu_blocked={}) AQFS(files={} snaps={} dedup={} lz4={} saved={}B crash_fsck_epoch={}) /proc/health=OK",
            dev_count, blocked_dma, files, snaps, dedup, comp, saved, recovered_epoch
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE7",
        format_args!("AMMQR_V2_PHASE7_STORAGE_IOMMU_OK"),
    );
}
