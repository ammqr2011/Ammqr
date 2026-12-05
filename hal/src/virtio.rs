// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real VirtIO 1.0+ Modern PCI Transport, Split VirtQueue DMA Engine,
//! Real `VirtioBlk` Sector I/O Driver, and Real `VirtioNet` Ethernet NIC Driver.
//!
//! Works identically across BOTH `x86_64` (`-M q35`) and `AArch64` (`-M virt`)
//! using pure 64-bit MMIO PCIe Capabilities (`cap_id == 0x09`) mapped via HHDM.
//! All public APIs are 100% safe for `#![forbid(unsafe_code)]` kernel drivers.

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci::{self, PciDeviceInfo, PciTransport, VENDOR_VIRTIO};

const PCI_CAP_ID_VENDOR: u8 = 0x09;
const VIRTIO_PCI_CAP_COMMON_CFG: u8 = 1;
const VIRTIO_PCI_CAP_NOTIFY_CFG: u8 = 2;
const VIRTIO_PCI_CAP_ISR_CFG: u8 = 3;
const VIRTIO_PCI_CAP_DEVICE_CFG: u8 = 4;

const STATUS_ACKNOWLEDGE: u8 = 1;
const STATUS_DRIVER: u8 = 2;
const STATUS_DRIVER_OK: u8 = 4;
const STATUS_FEATURES_OK: u8 = 8;

const VRING_DESC_F_NEXT: u16 = 1;
const VRING_DESC_F_WRITE: u16 = 2;

const Q_SIZE: usize = 32;
const Q_AVAIL_OFF: usize = 0x200; // 32 * 16 B descriptors = 0x200
const Q_USED_OFF: usize = 0x400; // 1024-byte aligned, fits VringUsed (262 B) inside 4 KiB page

// Common Config offsets (VirtIO 1.2 §4.1.4.3)
const CC_DEV_FEAT_SEL: usize = 0x00;
const CC_DEV_FEAT: usize = 0x04;
const CC_DRV_FEAT_SEL: usize = 0x08;
const CC_DRV_FEAT: usize = 0x0C;
const CC_STATUS: usize = 0x14;
const CC_Q_SELECT: usize = 0x16;
const CC_Q_SIZE: usize = 0x18;
const CC_Q_ENABLE: usize = 0x1C;
const CC_Q_NOTIFY_OFF: usize = 0x1E;
const CC_Q_DESC_LO: usize = 0x20;
const CC_Q_DESC_HI: usize = 0x24;
const CC_Q_AVAIL_LO: usize = 0x28;
const CC_Q_AVAIL_HI: usize = 0x2C;
const CC_Q_USED_LO: usize = 0x30;
const CC_Q_USED_HI: usize = 0x34;

#[repr(C)]
#[derive(Clone, Copy)]
struct VringDesc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

#[repr(C)]
struct VringAvail {
    flags: u16,
    idx: u16,
    ring: [u16; Q_SIZE],
    used_event: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VringUsedElem {
    id: u32,
    len: u32,
}

#[repr(C)]
struct VringUsed {
    flags: u16,
    idx: u16,
    ring: [VringUsedElem; Q_SIZE],
    avail_event: u16,
}

#[derive(Clone, Copy)]
struct ModernCaps {
    common_va: usize,
    notify_va: usize,
    notify_mul: u32,
    isr_va: usize,
    device_va: usize,
}

#[derive(Clone, Copy)]
struct SplitQueue {
    queue_idx: u16,
    notify_off: u16,
    ring_va: usize,
    avail_idx: u16,
    last_used_idx: u16,
}

impl SplitQueue {
    #[inline]
    fn desc_ptr(&self, idx: usize) -> *mut VringDesc {
        // SAFETY: `ring_va` is a 4 KiB DMA page; 32 descriptors sit at offset 0x000..0x200.
        unsafe { (self.ring_va as *mut VringDesc).add(idx) }
    }

    #[inline]
    fn avail_ptr(&self) -> *mut VringAvail {
        (self.ring_va + Q_AVAIL_OFF) as *mut VringAvail
    }

    #[inline]
    fn used_ptr(&self) -> *mut VringUsed {
        (self.ring_va + Q_USED_OFF) as *mut VringUsed
    }

    fn notify(&self, caps: &ModernCaps) {
        fence(Ordering::SeqCst);
        let addr = caps.notify_va + (self.notify_off as usize) * (caps.notify_mul as usize);
        // SAFETY: Mapped VirtIO PCI Notify MMIO register.
        unsafe { ptr::write_volatile(addr as *mut u16, self.queue_idx) };
    }
}

#[inline]
fn mmio_r8(va: usize, off: usize) -> u8 {
    // SAFETY: Mapped VirtIO MMIO region.
    unsafe { ptr::read_volatile((va + off) as *const u8) }
}
#[inline]
fn mmio_w8(va: usize, off: usize, v: u8) {
    // SAFETY: Mapped VirtIO MMIO region.
    unsafe { ptr::write_volatile((va + off) as *mut u8, v) }
}
#[inline]
fn mmio_r16(va: usize, off: usize) -> u16 {
    // SAFETY: Mapped VirtIO MMIO region.
    unsafe { ptr::read_volatile((va + off) as *const u16) }
}
#[inline]
fn mmio_w16(va: usize, off: usize, v: u16) {
    // SAFETY: Mapped VirtIO MMIO region.
    unsafe { ptr::write_volatile((va + off) as *mut u16, v) }
}
#[inline]
fn mmio_r32(va: usize, off: usize) -> u32 {
    // SAFETY: Mapped VirtIO MMIO region.
    unsafe { ptr::read_volatile((va + off) as *const u32) }
}
#[inline]
fn mmio_w32(va: usize, off: usize, v: u32) {
    // SAFETY: Mapped VirtIO MMIO region.
    unsafe { ptr::write_volatile((va + off) as *mut u32, v) }
}

fn parse_modern_caps(dev: &PciDeviceInfo) -> Option<ModernCaps> {
    if dev.transport == PciTransport::VirtioMmio {
        return None;
    }
    pci::enable_bus_master(dev);
    let status = pci::config_read_u16(dev, 0x06);
    if (status & (1 << 4)) == 0 {
        return None;
    }
    let mut cap_ptr = pci::config_read_u8(dev, 0x34) & !3;
    let mut common_va = 0usize;
    let mut notify_va = 0usize;
    let mut notify_mul = 0u32;
    let mut isr_va = 0usize;
    let mut device_va = 0usize;
    let mut guard = 0usize;

    while cap_ptr != 0 && guard < 48 {
        guard += 1;
        let cp = cap_ptr as u16;
        if cp > 0xFC {
            break;
        }
        let cap_id = pci::config_read_u8(dev, cp);
        let next = pci::config_read_u8(dev, cp + 1) & !3;
        if cap_id == PCI_CAP_ID_VENDOR && cp <= 0xF0 {
            let cfg_type = pci::config_read_u8(dev, cp + 3);
            let bar = pci::config_read_u8(dev, cp + 4) as usize;
            let offset = pci::config_read_u32(
                dev.transport,
                dev.bus,
                dev.device,
                dev.function,
                cp + 8,
            ) as u64;
            let length = pci::config_read_u32(
                dev.transport,
                dev.bus,
                dev.device,
                dev.function,
                cp + 12,
            ) as usize;
            if bar < 6 && dev.bars[bar] != 0 {
                let phys = dev.bars[bar].wrapping_add(offset);
                let map_len = length.clamp(64, 0x10000);
                if let Some(va) = ensure_hhdm_mapped(phys, map_len, true) {
                    match cfg_type {
                        VIRTIO_PCI_CAP_COMMON_CFG if common_va == 0 => common_va = va,
                        VIRTIO_PCI_CAP_NOTIFY_CFG if notify_va == 0 && cp <= 0xEC => {
                            notify_va = va;
                            notify_mul = pci::config_read_u32(
                                dev.transport,
                                dev.bus,
                                dev.device,
                                dev.function,
                                cp + 16,
                            );
                        }
                        VIRTIO_PCI_CAP_ISR_CFG if isr_va == 0 => isr_va = va,
                        VIRTIO_PCI_CAP_DEVICE_CFG if device_va == 0 => device_va = va,
                        _ => {}
                    }
                }
            }
        }
        cap_ptr = next;
    }

    if common_va == 0 || notify_va == 0 {
        return None;
    }
    Some(ModernCaps {
        common_va,
        notify_va,
        notify_mul,
        isr_va,
        device_va,
    })
}

fn negotiate_modern(caps: &ModernCaps, want_feat_lo: u32) -> bool {
    // 1. Reset device
    mmio_w8(caps.common_va, CC_STATUS, 0);
    // 2. Acknowledge + Driver
    mmio_w8(caps.common_va, CC_STATUS, STATUS_ACKNOWLEDGE | STATUS_DRIVER);
    // 3. Negotiate low features (device-specific) + bit 32 (VIRTIO_F_VERSION_1)
    mmio_w32(caps.common_va, CC_DEV_FEAT_SEL, 0);
    let dev_lo = mmio_r32(caps.common_va, CC_DEV_FEAT);
    mmio_w32(caps.common_va, CC_DRV_FEAT_SEL, 0);
    mmio_w32(caps.common_va, CC_DRV_FEAT, dev_lo & want_feat_lo);

    mmio_w32(caps.common_va, CC_DEV_FEAT_SEL, 1);
    let dev_hi = mmio_r32(caps.common_va, CC_DEV_FEAT);
    if (dev_hi & 1) == 0 {
        return false; // VIRTIO_F_VERSION_1 required for Modern PCI
    }
    mmio_w32(caps.common_va, CC_DRV_FEAT_SEL, 1);
    mmio_w32(caps.common_va, CC_DRV_FEAT, 1); // VIRTIO_F_VERSION_1

    // 4. FEATURES_OK handshake
    mmio_w8(
        caps.common_va,
        CC_STATUS,
        STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK,
    );
    (mmio_r8(caps.common_va, CC_STATUS) & STATUS_FEATURES_OK) != 0
}

fn setup_split_queue(caps: &ModernCaps, queue_idx: u16) -> Option<SplitQueue> {
    mmio_w16(caps.common_va, CC_Q_SELECT, queue_idx);
    let max_size = mmio_r16(caps.common_va, CC_Q_SIZE);
    if max_size < Q_SIZE as u16 {
        return None;
    }
    let (ring_phys, ring_va) = alloc_dma_page()?;
    let desc_phys = ring_phys;
    let avail_phys = ring_phys + Q_AVAIL_OFF as u64;
    let used_phys = ring_phys + Q_USED_OFF as u64;

    mmio_w16(caps.common_va, CC_Q_SIZE, Q_SIZE as u16);
    mmio_w32(caps.common_va, CC_Q_DESC_LO, desc_phys as u32);
    mmio_w32(caps.common_va, CC_Q_DESC_HI, (desc_phys >> 32) as u32);
    mmio_w32(caps.common_va, CC_Q_AVAIL_LO, avail_phys as u32);
    mmio_w32(caps.common_va, CC_Q_AVAIL_HI, (avail_phys >> 32) as u32);
    mmio_w32(caps.common_va, CC_Q_USED_LO, used_phys as u32);
    mmio_w32(caps.common_va, CC_Q_USED_HI, (used_phys >> 32) as u32);

    let notify_off = mmio_r16(caps.common_va, CC_Q_NOTIFY_OFF);
    mmio_w16(caps.common_va, CC_Q_ENABLE, 1);

    Some(SplitQueue {
        queue_idx,
        notify_off,
        ring_va,
        avail_idx: 0,
        last_used_idx: 0,
    })
}

fn finish_driver_ok(caps: &ModernCaps) {
    mmio_w8(
        caps.common_va,
        CC_STATUS,
        STATUS_ACKNOWLEDGE | STATUS_DRIVER | STATUS_FEATURES_OK | STATUS_DRIVER_OK,
    );
}

// =============================================================================
// 1. REAL VIRTIO-BLK HARDWARE DRIVER (DMA Sector Read / Write)
// =============================================================================

#[repr(C)]
struct VirtioBlkReqHdr {
    req_type: u32,
    reserved: u32,
    sector: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct VirtioBlkInfo {
    pub present: bool,
    pub capacity_sectors: u64,
    pub pci_bus: u8,
    pub pci_dev: u8,
}

struct BlkState {
    caps: ModernCaps,
    q: SplitQueue,
    io_phys: u64,
    io_va: usize,
    capacity_sectors: u64,
    pci_bus: u8,
    pci_dev: u8,
}

const MAX_BLK_DEVS: usize = 2;

static BLK_READY: AtomicBool = AtomicBool::new(false);
static BLK_LOCK: AtomicBool = AtomicBool::new(false);
static mut BLK_STATES: [Option<BlkState>; MAX_BLK_DEVS] = [None, None];
static mut BLK_COUNT: usize = 0;

fn acquire_lock(lock: &AtomicBool) {
    while lock
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

/// Probes and initializes up to `MAX_BLK_DEVS` VirtIO-Blk PCIe devices discovered on the bus
/// (dev 0: system/layer rootfs, dev 1: 24 GiB+ sparse persistent R/W user/Downloads disk).
pub fn init_blk() -> VirtioBlkInfo {
    if BLK_READY.load(Ordering::Acquire) {
        return blk_info();
    }
    let mut found: [Option<BlkState>; MAX_BLK_DEVS] = [None, None];
    let mut count = 0usize;
    for dev in pci::devices().iter().filter(|d| {
        d.vendor_id == VENDOR_VIRTIO && (d.device_id == 0x1001 || d.device_id == 0x1042)
    }) {
        if count >= MAX_BLK_DEVS {
            break;
        }
        let Some(caps) = parse_modern_caps(dev) else {
            continue;
        };
        if !negotiate_modern(&caps, 0) {
            continue;
        }
        let Some(q) = setup_split_queue(&caps, 0) else {
            continue;
        };
        let Some((io_phys, io_va)) = alloc_dma_page() else {
            continue;
        };
        let cap_lo = if caps.device_va != 0 {
            mmio_r32(caps.device_va, 0) as u64
        } else {
            0
        };
        let cap_hi = if caps.device_va != 0 {
            mmio_r32(caps.device_va, 4) as u64
        } else {
            0
        };
        let capacity_sectors = cap_lo | (cap_hi << 32);
        finish_driver_ok(&caps);
        found[count] = Some(BlkState {
            caps,
            q,
            io_phys,
            io_va,
            capacity_sectors,
            pci_bus: dev.bus,
            pci_dev: dev.device,
        });
        count += 1;
    }

    if count == 0 {
        return VirtioBlkInfo {
            present: false,
            capacity_sectors: 0,
            pci_bus: 0,
            pci_dev: 0,
        };
    }

    let first = found[0].as_ref().map(|s| VirtioBlkInfo {
        present: true,
        capacity_sectors: s.capacity_sectors,
        pci_bus: s.pci_bus,
        pci_dev: s.pci_dev,
    }).unwrap();

    acquire_lock(&BLK_LOCK);
    // SAFETY: Protected by `BLK_LOCK` and published with `BLK_READY` Release barrier.
    unsafe {
        BLK_STATES = found;
        BLK_COUNT = count;
    }
    BLK_READY.store(true, Ordering::Release);
    BLK_LOCK.store(false, Ordering::Release);

    first
}

pub fn blk_device_count() -> usize {
    if !BLK_READY.load(Ordering::Acquire) {
        return 0;
    }
    acquire_lock(&BLK_LOCK);
    // SAFETY: Guarded by `BLK_LOCK`.
    let n = unsafe { BLK_COUNT };
    BLK_LOCK.store(false, Ordering::Release);
    n
}

pub fn blk_info_dev(idx: usize) -> VirtioBlkInfo {
    if !BLK_READY.load(Ordering::Acquire) || idx >= MAX_BLK_DEVS {
        return VirtioBlkInfo {
            present: false,
            capacity_sectors: 0,
            pci_bus: 0,
            pci_dev: 0,
        };
    }
    acquire_lock(&BLK_LOCK);
    // SAFETY: Guarded by `BLK_LOCK`.
    let info = unsafe {
        match core::ptr::addr_of!(BLK_STATES)
            .as_ref()
            .and_then(|arr| arr[idx].as_ref())
        {
            Some(st) => VirtioBlkInfo {
                present: true,
                capacity_sectors: st.capacity_sectors,
                pci_bus: st.pci_bus,
                pci_dev: st.pci_dev,
            },
            None => VirtioBlkInfo {
                present: false,
                capacity_sectors: 0,
                pci_bus: 0,
                pci_dev: 0,
            },
        }
    };
    BLK_LOCK.store(false, Ordering::Release);
    info
}

pub fn blk_info() -> VirtioBlkInfo {
    blk_info_dev(0)
}

fn blk_rw_sector_dev(idx: usize, lba: u64, buf: &mut [u8; 512], is_write: bool) -> bool {
    if !BLK_READY.load(Ordering::Acquire) || idx >= MAX_BLK_DEVS {
        return false;
    }
    acquire_lock(&BLK_LOCK);
    // SAFETY: Exclusive access guarded by `BLK_LOCK`; DMA page `io_va` is 4 KiB aligned.
    let ok = unsafe {
        let Some(st) = core::ptr::addr_of_mut!(BLK_STATES)
            .as_mut()
            .and_then(|arr| arr[idx].as_mut())
        else {
            BLK_LOCK.store(false, Ordering::Release);
            return false;
        };

        // Layout inside `io_va` / `io_phys`:
        // 0x000: VirtioBlkReqHdr (16 B)
        // 0x100: 512-byte sector payload
        // 0x400: 1-byte completion status (0 = VIRTIO_BLK_S_OK)
        let hdr_ptr = st.io_va as *mut VirtioBlkReqHdr;
        let data_ptr = (st.io_va + 0x100) as *mut u8;
        let status_ptr = (st.io_va + 0x400) as *mut u8;

        ptr::write_volatile(
            hdr_ptr,
            VirtioBlkReqHdr {
                req_type: if is_write { 1 } else { 0 },
                reserved: 0,
                sector: lba,
            },
        );
        if is_write {
            ptr::copy_nonoverlapping(buf.as_ptr(), data_ptr, 512);
        } else {
            ptr::write_bytes(data_ptr, 0, 512);
        }
        ptr::write_volatile(status_ptr, 0xFF);

        ptr::write_volatile(
            st.q.desc_ptr(0),
            VringDesc {
                addr: st.io_phys,
                len: 16,
                flags: VRING_DESC_F_NEXT,
                next: 1,
            },
        );
        ptr::write_volatile(
            st.q.desc_ptr(1),
            VringDesc {
                addr: st.io_phys + 0x100,
                len: 512,
                flags: VRING_DESC_F_NEXT | if is_write { 0 } else { VRING_DESC_F_WRITE },
                next: 2,
            },
        );
        ptr::write_volatile(
            st.q.desc_ptr(2),
            VringDesc {
                addr: st.io_phys + 0x400,
                len: 1,
                flags: VRING_DESC_F_WRITE,
                next: 0,
            },
        );

        let avail = st.q.avail_ptr();
        let slot = (st.q.avail_idx as usize) % Q_SIZE;
        ptr::write_volatile(ptr::addr_of_mut!((*avail).ring[slot]), 0u16);
        fence(Ordering::SeqCst);
        st.q.avail_idx = st.q.avail_idx.wrapping_add(1);
        ptr::write_volatile(ptr::addr_of_mut!((*avail).idx), st.q.avail_idx);
        st.q.notify(&st.caps);

        let used = st.q.used_ptr();
        let freq = crate::timer_freq_hz().max(1_000_000);
        let timeout = freq / 2; // 500 ms ceiling
        let t0 = crate::read_timestamp();
        let mut completed = false;
        while crate::read_timestamp().wrapping_sub(t0) < timeout {
            fence(Ordering::SeqCst);
            let cur_used = ptr::read_volatile(ptr::addr_of!((*used).idx));
            if cur_used != st.q.last_used_idx {
                st.q.last_used_idx = cur_used;
                completed = true;
                break;
            }
            core::hint::spin_loop();
        }
        if st.caps.isr_va != 0 {
            let _ = mmio_r8(st.caps.isr_va, 0);
        }
        let status = ptr::read_volatile(status_ptr);
        if completed && status == 0 {
            if !is_write {
                ptr::copy_nonoverlapping(data_ptr, buf.as_mut_ptr(), 512);
            }
            true
        } else {
            false
        }
    };
    BLK_LOCK.store(false, Ordering::Release);
    ok
}

/// Fast multi-sector DMA read helper (up to 7 sectors = 3584 B per VirtIO burst)
/// reading arbitrary byte ranges directly from VirtIO-Blk device `idx`.
pub fn blk_read_bytes_dev(idx: usize, mut byte_offset: u64, out: &mut [u8]) -> bool {
    if !BLK_READY.load(Ordering::Acquire) || idx >= MAX_BLK_DEVS {
        return false;
    }
    let mut done = 0usize;
    while done < out.len() {
        let lba = byte_offset / 512;
        let intra = (byte_offset % 512) as usize;
        let rem = out.len() - done;
        let sectors_needed = (intra + rem).div_ceil(512).min(7);
        let read_len = sectors_needed * 512;

        acquire_lock(&BLK_LOCK);
        // SAFETY: Guarded by `BLK_LOCK`; `io_va` is 4 KiB: 0x000 hdr, 0x020 status, 0x200..0x1000 data (3584 B).
        let ok = unsafe {
            let Some(st) = core::ptr::addr_of_mut!(BLK_STATES)
                .as_mut()
                .and_then(|arr| arr[idx].as_mut())
            else {
                BLK_LOCK.store(false, Ordering::Release);
                return false;
            };
            let hdr_ptr = st.io_va as *mut VirtioBlkReqHdr;
            let status_ptr = (st.io_va + 0x020) as *mut u8;
            let data_ptr = (st.io_va + 0x200) as *mut u8;
            ptr::write_volatile(
                hdr_ptr,
                VirtioBlkReqHdr {
                    req_type: 0,
                    reserved: 0,
                    sector: lba,
                },
            );
            ptr::write_volatile(status_ptr, 0xFF);
            ptr::write_volatile(
                st.q.desc_ptr(0),
                VringDesc {
                    addr: st.io_phys,
                    len: 16,
                    flags: VRING_DESC_F_NEXT,
                    next: 1,
                },
            );
            ptr::write_volatile(
                st.q.desc_ptr(1),
                VringDesc {
                    addr: st.io_phys + 0x200,
                    len: read_len as u32,
                    flags: VRING_DESC_F_NEXT | VRING_DESC_F_WRITE,
                    next: 2,
                },
            );
            ptr::write_volatile(
                st.q.desc_ptr(2),
                VringDesc {
                    addr: st.io_phys + 0x020,
                    len: 1,
                    flags: VRING_DESC_F_WRITE,
                    next: 0,
                },
            );
            let avail = st.q.avail_ptr();
            let slot = (st.q.avail_idx as usize) % Q_SIZE;
            ptr::write_volatile(ptr::addr_of_mut!((*avail).ring[slot]), 0u16);
            fence(Ordering::SeqCst);
            st.q.avail_idx = st.q.avail_idx.wrapping_add(1);
            ptr::write_volatile(ptr::addr_of_mut!((*avail).idx), st.q.avail_idx);
            st.q.notify(&st.caps);

            let used = st.q.used_ptr();
            let freq = crate::timer_freq_hz().max(1_000_000);
            let timeout = freq / 2;
            let t0 = crate::read_timestamp();
            let mut completed = false;
            while crate::read_timestamp().wrapping_sub(t0) < timeout {
                fence(Ordering::SeqCst);
                let cur_used = ptr::read_volatile(ptr::addr_of!((*used).idx));
                if cur_used != st.q.last_used_idx {
                    st.q.last_used_idx = cur_used;
                    completed = true;
                    break;
                }
                core::hint::spin_loop();
            }
            if st.caps.isr_va != 0 {
                let _ = mmio_r8(st.caps.isr_va, 0);
            }
            let status = ptr::read_volatile(status_ptr);
            if completed && status == 0 {
                let take = (read_len - intra).min(rem);
                ptr::copy_nonoverlapping(data_ptr.add(intra), out[done..].as_mut_ptr(), take);
                done += take;
                byte_offset = byte_offset.saturating_add(take as u64);
                true
            } else {
                false
            }
        };
        BLK_LOCK.store(false, Ordering::Release);
        if !ok {
            return false;
        }
    }
    true
}

pub fn blk_read_bytes(byte_offset: u64, out: &mut [u8]) -> bool {
    blk_read_bytes_dev(0, byte_offset, out)
}

/// Multi-sector persistent DMA write (`VIRTIO_BLK_T_OUT = 1`) for streaming large files directly to disk.
pub fn blk_write_bytes_dev(idx: usize, mut byte_offset: u64, data: &[u8]) -> bool {
    if !BLK_READY.load(Ordering::Acquire) || idx >= MAX_BLK_DEVS {
        return false;
    }
    let mut done = 0usize;
    let mut sector_buf = [0u8; 512];
    while done < data.len() {
        let lba = byte_offset / 512;
        let intra = (byte_offset % 512) as usize;
        let rem = data.len() - done;
        if intra == 0 && rem >= 512 {
            // Fast aligned multi-sector DMA burst (up to 7 sectors = 3584 B per VirtIO kick)
            let sectors = (rem / 512).min(7);
            let write_len = sectors * 512;
            acquire_lock(&BLK_LOCK);
            // SAFETY: Guarded by `BLK_LOCK`; `io_va` layout: 0x000 hdr, 0x020 status, 0x200..0x1000 payload.
            let ok = unsafe {
                let Some(st) = core::ptr::addr_of_mut!(BLK_STATES)
                    .as_mut()
                    .and_then(|arr| arr[idx].as_mut())
                else {
                    BLK_LOCK.store(false, Ordering::Release);
                    return false;
                };
                let hdr_ptr = st.io_va as *mut VirtioBlkReqHdr;
                let status_ptr = (st.io_va + 0x020) as *mut u8;
                let data_ptr = (st.io_va + 0x200) as *mut u8;
                ptr::write_volatile(
                    hdr_ptr,
                    VirtioBlkReqHdr {
                        req_type: 1, // VIRTIO_BLK_T_OUT
                        reserved: 0,
                        sector: lba,
                    },
                );
                ptr::copy_nonoverlapping(data[done..].as_ptr(), data_ptr, write_len);
                ptr::write_volatile(status_ptr, 0xFF);
                ptr::write_volatile(
                    st.q.desc_ptr(0),
                    VringDesc { addr: st.io_phys, len: 16, flags: VRING_DESC_F_NEXT, next: 1 },
                );
                ptr::write_volatile(
                    st.q.desc_ptr(1),
                    VringDesc { addr: st.io_phys + 0x200, len: write_len as u32, flags: VRING_DESC_F_NEXT, next: 2 },
                );
                ptr::write_volatile(
                    st.q.desc_ptr(2),
                    VringDesc { addr: st.io_phys + 0x020, len: 1, flags: VRING_DESC_F_WRITE, next: 0 },
                );
                let avail = st.q.avail_ptr();
                let slot = (st.q.avail_idx as usize) % Q_SIZE;
                ptr::write_volatile(ptr::addr_of_mut!((*avail).ring[slot]), 0u16);
                fence(Ordering::SeqCst);
                st.q.avail_idx = st.q.avail_idx.wrapping_add(1);
                ptr::write_volatile(ptr::addr_of_mut!((*avail).idx), st.q.avail_idx);
                st.q.notify(&st.caps);

                let used = st.q.used_ptr();
                let timeout = crate::timer_freq_hz().max(1_000_000) / 2;
                let t0 = crate::read_timestamp();
                let mut completed = false;
                while crate::read_timestamp().wrapping_sub(t0) < timeout {
                    fence(Ordering::SeqCst);
                    let cur_used = ptr::read_volatile(ptr::addr_of!((*used).idx));
                    if cur_used != st.q.last_used_idx {
                        st.q.last_used_idx = cur_used;
                        completed = true;
                        break;
                    }
                    core::hint::spin_loop();
                }
                if st.caps.isr_va != 0 {
                    let _ = mmio_r8(st.caps.isr_va, 0);
                }
                completed && ptr::read_volatile(status_ptr) == 0
            };
            BLK_LOCK.store(false, Ordering::Release);
            if !ok {
                return false;
            }
            done += write_len;
            byte_offset = byte_offset.saturating_add(write_len as u64);
        } else {
            // Unaligned partial head/tail sector read-modify-write
            if !blk_rw_sector_dev(idx, lba, &mut sector_buf, false) {
                return false;
            }
            let take = (512 - intra).min(rem);
            sector_buf[intra..intra + take].copy_from_slice(&data[done..done + take]);
            if !blk_rw_sector_dev(idx, lba, &mut sector_buf, true) {
                return false;
            }
            done += take;
            byte_offset = byte_offset.saturating_add(take as u64);
        }
    }
    true
}

pub fn blk_write_bytes(byte_offset: u64, data: &[u8]) -> bool {
    blk_write_bytes_dev(0, byte_offset, data)
}

pub fn blk_read_sector_dev(idx: usize, lba: u64, out: &mut [u8; 512]) -> bool {
    blk_rw_sector_dev(idx, lba, out, false)
}

pub fn blk_write_sector_dev(idx: usize, lba: u64, data: &[u8; 512]) -> bool {
    let mut copy = *data;
    blk_rw_sector_dev(idx, lba, &mut copy, true)
}

pub fn blk_read_sector(lba: u64, out: &mut [u8; 512]) -> bool {
    blk_rw_sector_dev(0, lba, out, false)
}

pub fn blk_write_sector(lba: u64, data: &[u8; 512]) -> bool {
    let mut copy = *data;
    blk_rw_sector_dev(0, lba, &mut copy, true)
}

// =============================================================================
// 2. REAL VIRTIO-NET HARDWARE DRIVER (Real MAC + DMA TX / RX Frames)
// =============================================================================

const VIRTIO_NET_F_MAC: u32 = 1 << 5;
const VIRTIO_NET_HDR_LEN: usize = 12; // Modern VirtIO 1.0 net header size
const RX_PAGE_COUNT: usize = 16; // 16 x 4 KiB DMA pages = 64 KiB RX ring
const RX_BUF_COUNT: usize = RX_PAGE_COUNT * 2; // 32 x 2048-byte RX buffers

#[derive(Clone, Copy, Debug)]
pub struct VirtioNetInfo {
    pub present: bool,
    pub mac: [u8; 6],
    pub pci_bus: u8,
    pub pci_dev: u8,
}

struct NetState {
    caps: ModernCaps,
    rx_q: SplitQueue,
    tx_q: SplitQueue,
    rx_pages: [(u64, usize); RX_PAGE_COUNT],
    tx_page: (u64, usize),
    mac: [u8; 6],
    pci_bus: u8,
    pci_dev: u8,
}

static NET_READY: AtomicBool = AtomicBool::new(false);
static NET_LOCK: AtomicBool = AtomicBool::new(false);
static mut NET_STATE: Option<NetState> = None;

/// Probes and initializes the first VirtIO-Net PCIe NIC on the bus.
pub fn init_net() -> VirtioNetInfo {
    if NET_READY.load(Ordering::Acquire) {
        return net_info();
    }
    let Some(dev) = pci::devices().iter().find(|d| {
        d.vendor_id == VENDOR_VIRTIO && (d.device_id == 0x1000 || d.device_id == 0x1041)
    }) else {
        return VirtioNetInfo {
            present: false,
            mac: [0; 6],
            pci_bus: 0,
            pci_dev: 0,
        };
    };
    let Some(caps) = parse_modern_caps(dev) else {
        return VirtioNetInfo {
            present: false,
            mac: [0; 6],
            pci_bus: dev.bus,
            pci_dev: dev.device,
        };
    };
    if !negotiate_modern(&caps, VIRTIO_NET_F_MAC) {
        return VirtioNetInfo {
            present: false,
            mac: [0; 6],
            pci_bus: dev.bus,
            pci_dev: dev.device,
        };
    }
    let (Some(mut rx_q), Some(tx_q)) = (setup_split_queue(&caps, 0), setup_split_queue(&caps, 1))
    else {
        return VirtioNetInfo {
            present: false,
            mac: [0; 6],
            pci_bus: dev.bus,
            pci_dev: dev.device,
        };
    };
    let mut rx_pages = [(0u64, 0usize); RX_PAGE_COUNT];
    for slot in &mut rx_pages {
        let Some(p) = alloc_dma_page() else {
            return VirtioNetInfo {
                present: false,
                mac: [0; 6],
                pci_bus: dev.bus,
                pci_dev: dev.device,
            };
        };
        *slot = p;
    }
    let Some(tx_page) = alloc_dma_page() else {
        return VirtioNetInfo {
            present: false,
            mac: [0; 6],
            pci_bus: dev.bus,
            pci_dev: dev.device,
        };
    };

    let mut mac = [0x52, 0x54, 0x00, 0xAA, 0xBB, 0x01];
    if caps.device_va != 0 {
        for (i, b) in mac.iter_mut().enumerate() {
            *b = mmio_r8(caps.device_va, i);
        }
    }

    finish_driver_ok(&caps);

    // Pre-post 32 x 2048-byte DMA receive buffers (64 KiB RX ring) on RX queue 0
    // SAFETY: `rx_q` and `rx_pages` are exclusively owned during initialization.
    unsafe {
        let avail = rx_q.avail_ptr();
        for i in 0..RX_BUF_COUNT {
            let page_phys = rx_pages[i / 2].0 + ((i % 2) * 2048) as u64;
            ptr::write_volatile(
                rx_q.desc_ptr(i),
                VringDesc {
                    addr: page_phys,
                    len: 2048,
                    flags: VRING_DESC_F_WRITE,
                    next: 0,
                },
            );
            ptr::write_volatile(ptr::addr_of_mut!((*avail).ring[i]), i as u16);
        }
        fence(Ordering::SeqCst);
        rx_q.avail_idx = RX_BUF_COUNT as u16;
        ptr::write_volatile(ptr::addr_of_mut!((*avail).idx), rx_q.avail_idx);
        rx_q.notify(&caps);
    }

    acquire_lock(&NET_LOCK);
    // SAFETY: Guarded by `NET_LOCK` and published via `NET_READY`.
    unsafe {
        NET_STATE = Some(NetState {
            caps,
            rx_q,
            tx_q,
            rx_pages,
            tx_page,
            mac,
            pci_bus: dev.bus,
            pci_dev: dev.device,
        });
    }
    NET_READY.store(true, Ordering::Release);
    NET_LOCK.store(false, Ordering::Release);

    VirtioNetInfo {
        present: true,
        mac,
        pci_bus: dev.bus,
        pci_dev: dev.device,
    }
}

pub fn net_info() -> VirtioNetInfo {
    if !NET_READY.load(Ordering::Acquire) {
        return VirtioNetInfo {
            present: false,
            mac: [0; 6],
            pci_bus: 0,
            pci_dev: 0,
        };
    }
    acquire_lock(&NET_LOCK);
    // SAFETY: Guarded by `NET_LOCK`.
    let info = unsafe {
        match core::ptr::addr_of!(NET_STATE).as_ref().and_then(|s| s.as_ref()) {
            Some(st) => VirtioNetInfo {
                present: true,
                mac: st.mac,
                pci_bus: st.pci_bus,
                pci_dev: st.pci_dev,
            },
            None => VirtioNetInfo {
                present: false,
                mac: [0; 6],
                pci_bus: 0,
                pci_dev: 0,
            },
        }
    };
    NET_LOCK.store(false, Ordering::Release);
    info
}

/// Transmits a raw Ethernet frame (up to 1518 bytes) via real VirtIO-Net DMA TX queue.
pub fn net_tx_frame(frame: &[u8]) -> bool {
    if !NET_READY.load(Ordering::Acquire) || frame.is_empty() || frame.len() > 1600 {
        return false;
    }
    acquire_lock(&NET_LOCK);
    // SAFETY: Guarded by `NET_LOCK`; `tx_page` is a valid 4 KiB DMA frame.
    let ok = unsafe {
        let Some(st) = core::ptr::addr_of_mut!(NET_STATE)
            .as_mut()
            .and_then(|s| s.as_mut())
        else {
            NET_LOCK.store(false, Ordering::Release);
            return false;
        };
        let total = VIRTIO_NET_HDR_LEN + frame.len();
        let tx_va = st.tx_page.1 as *mut u8;
        ptr::write_bytes(tx_va, 0, VIRTIO_NET_HDR_LEN);
        ptr::copy_nonoverlapping(frame.as_ptr(), tx_va.add(VIRTIO_NET_HDR_LEN), frame.len());

        ptr::write_volatile(
            st.tx_q.desc_ptr(0),
            VringDesc {
                addr: st.tx_page.0,
                len: total as u32,
                flags: 0,
                next: 0,
            },
        );
        let avail = st.tx_q.avail_ptr();
        let slot = (st.tx_q.avail_idx as usize) % Q_SIZE;
        ptr::write_volatile(ptr::addr_of_mut!((*avail).ring[slot]), 0u16);
        fence(Ordering::SeqCst);
        st.tx_q.avail_idx = st.tx_q.avail_idx.wrapping_add(1);
        ptr::write_volatile(ptr::addr_of_mut!((*avail).idx), st.tx_q.avail_idx);
        st.tx_q.notify(&st.caps);

        let used = st.tx_q.used_ptr();
        let freq = crate::timer_freq_hz().max(1_000_000);
        let timeout = freq / 4; // 250 ms
        let t0 = crate::read_timestamp();
        let mut done = false;
        while crate::read_timestamp().wrapping_sub(t0) < timeout {
            fence(Ordering::SeqCst);
            let cur = ptr::read_volatile(ptr::addr_of!((*used).idx));
            if cur != st.tx_q.last_used_idx {
                st.tx_q.last_used_idx = cur;
                done = true;
                break;
            }
            core::hint::spin_loop();
        }
        done
    };
    NET_LOCK.store(false, Ordering::Release);
    ok
}

/// Non-blocking poll for one received Ethernet frame from the VirtIO-Net RX ring.
pub fn net_rx_poll(out: &mut [u8]) -> Option<usize> {
    if !NET_READY.load(Ordering::Acquire) {
        return None;
    }
    acquire_lock(&NET_LOCK);
    // SAFETY: Guarded by `NET_LOCK`; RX DMA buffers are valid 2048-byte slices.
    let res = unsafe {
        let Some(st) = core::ptr::addr_of_mut!(NET_STATE)
            .as_mut()
            .and_then(|s| s.as_mut())
        else {
            NET_LOCK.store(false, Ordering::Release);
            return None;
        };
        fence(Ordering::SeqCst);
        let used = st.rx_q.used_ptr();
        let cur = ptr::read_volatile(ptr::addr_of!((*used).idx));
        if cur == st.rx_q.last_used_idx {
            None
        } else {
            let slot = (st.rx_q.last_used_idx as usize) % Q_SIZE;
            let elem = ptr::read_volatile(ptr::addr_of!((*used).ring[slot]));
            st.rx_q.last_used_idx = st.rx_q.last_used_idx.wrapping_add(1);

            let desc_id = (elem.id as usize) % RX_BUF_COUNT;
            let total_len = (elem.len as usize).min(2048);
            let payload_va = st.rx_pages[desc_id / 2].1 + (desc_id % 2) * 2048;

            let copied = if total_len > VIRTIO_NET_HDR_LEN {
                let frame_len = (total_len - VIRTIO_NET_HDR_LEN).min(out.len());
                ptr::copy_nonoverlapping(
                    (payload_va + VIRTIO_NET_HDR_LEN) as *const u8,
                    out.as_mut_ptr(),
                    frame_len,
                );
                Some(frame_len)
            } else {
                None
            };

            // Re-post buffer to RX avail ring immediately
            let avail = st.rx_q.avail_ptr();
            let a_slot = (st.rx_q.avail_idx as usize) % Q_SIZE;
            ptr::write_volatile(ptr::addr_of_mut!((*avail).ring[a_slot]), desc_id as u16);
            fence(Ordering::SeqCst);
            st.rx_q.avail_idx = st.rx_q.avail_idx.wrapping_add(1);
            ptr::write_volatile(ptr::addr_of_mut!((*avail).idx), st.rx_q.avail_idx);
            st.rx_q.notify(&st.caps);
            copied
        }
    };
    NET_LOCK.store(false, Ordering::Release);
    res
}
