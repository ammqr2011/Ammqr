// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real PCIe NVMe 1.4+ Storage Driver (`ammqr-hal::nvme`).
//!
//! Performs full PCIe BAR0 MMIO initialization, Admin Queue setup (`ASQ`/`ACQ`),
//! `Identify Controller` + `Identify Namespace 1`, I/O Completion/Submission Queue
//! creation (`QID=1`), and real DMA 512B/4KiB LBA reads & writes across both
//! `x86_64` and `AArch64`.

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci;

const REG_CAP: usize = 0x00;
const REG_VS: usize = 0x08;
const REG_CC: usize = 0x14;
const REG_CSTS: usize = 0x1C;
const REG_AQA: usize = 0x24;
const REG_ASQ: usize = 0x28;
const REG_ACQ: usize = 0x30;

const Q_DEPTH: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct NvmeInfo {
    pub present: bool,
    pub version_major: u16,
    pub version_minor: u8,
    pub sector_size: u32,
    pub capacity_sectors: u64,
    pub model: [u8; 40],
}

impl NvmeInfo {
    pub const ABSENT: Self = Self {
        present: false,
        version_major: 0,
        version_minor: 0,
        sector_size: 512,
        capacity_sectors: 0,
        model: [b' '; 40],
    };

    pub fn model_str(&self) -> &str {
        let s = core::str::from_utf8(&self.model).unwrap_or("NVMe");
        s.trim()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NvmeSqe {
    cdw0: u32,
    nsid: u32,
    rsvd2: u64,
    mptr: u64,
    prp1: u64,
    prp2: u64,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
}

impl NvmeSqe {
    const ZERO: Self = Self {
        cdw0: 0,
        nsid: 0,
        rsvd2: 0,
        mptr: 0,
        prp1: 0,
        prp2: 0,
        cdw10: 0,
        cdw11: 0,
        cdw12: 0,
        cdw13: 0,
        cdw14: 0,
        cdw15: 0,
    };
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NvmeCqe {
    dw0: u32,
    dw1: u32,
    sq_head_id: u32,
    status_cid: u32,
}

struct NvmeQueue {
    qid: usize,
    sq_va: usize,
    cq_va: usize,
    sq_tail: u16,
    cq_head: u16,
    cq_phase: u16,
    next_cid: u16,
}

struct NvmeDriver {
    mmio_va: usize,
    doorbell_stride: usize,
    #[allow(dead_code)]
    admin_q: NvmeQueue,
    io_q: NvmeQueue,
    dma_phys: u64,
    dma_va: usize,
    info: NvmeInfo,
}

static NVME_LOCK: AtomicBool = AtomicBool::new(false);
static mut NVME_DRV: Option<NvmeDriver> = None;

fn lock_nvme() {
    while NVME_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock_nvme() {
    NVME_LOCK.store(false, Ordering::Release);
}

#[inline]
unsafe fn mmio_r32(base: usize, off: usize) -> u32 {
    unsafe { ptr::read_volatile((base + off) as *const u32) }
}

#[inline]
unsafe fn mmio_w32(base: usize, off: usize, v: u32) {
    unsafe { ptr::write_volatile((base + off) as *mut u32, v) }
}

#[inline]
unsafe fn mmio_r64(base: usize, off: usize) -> u64 {
    let lo = unsafe { mmio_r32(base, off) } as u64;
    let hi = unsafe { mmio_r32(base, off + 4) } as u64;
    (hi << 32) | lo
}

#[inline]
unsafe fn mmio_w64(base: usize, off: usize, v: u64) {
    unsafe {
        mmio_w32(base, off, v as u32);
        mmio_w32(base, off + 4, (v >> 32) as u32);
    }
}

impl NvmeQueue {
    unsafe fn submit_and_wait(&mut self, mmio_va: usize, stride: usize, mut sqe: NvmeSqe) -> Result<u32, u16> {
        let cid = self.next_cid;
        self.next_cid = self.next_cid.wrapping_add(1).max(1);
        sqe.cdw0 = (sqe.cdw0 & 0xFFFF) | ((cid as u32) << 16);

        let tail = self.sq_tail as usize;
        unsafe {
            ptr::write_volatile((self.sq_va as *mut NvmeSqe).add(tail), sqe);
        }
        self.sq_tail = ((tail + 1) % Q_DEPTH) as u16;
        fence(Ordering::SeqCst);

        // Ring Submission Queue Tail Doorbell
        let sq_db = 0x1000 + (2 * self.qid) * stride;
        unsafe { mmio_w32(mmio_va, sq_db, self.sq_tail as u32) };

        // Poll Completion Queue Entry phase bit
        let cq_ptr = unsafe { (self.cq_va as *const NvmeCqe).add(self.cq_head as usize) };
        let mut spins = 0u32;
        loop {
            fence(Ordering::SeqCst);
            let cqe = unsafe { ptr::read_volatile(cq_ptr) };
            let status_field = (cqe.status_cid >> 16) as u16;
            let phase = status_field & 1;
            if phase == self.cq_phase {
                self.cq_head = ((self.cq_head as usize + 1) % Q_DEPTH) as u16;
                if self.cq_head == 0 {
                    self.cq_phase ^= 1;
                }
                let cq_db = 0x1000 + (2 * self.qid + 1) * stride;
                unsafe { mmio_w32(mmio_va, cq_db, self.cq_head as u32) };

                let sc = status_field >> 1;
                if sc == 0 {
                    return Ok(cqe.dw0);
                }
                return Err(sc);
            }
            spins += 1;
            if spins > 40_000_000 {
                return Err(0xFFFF);
            }
            core::hint::spin_loop();
        }
    }
}

/// Discovers and initializes the primary PCIe NVMe controller (if present).
pub fn init() -> NvmeInfo {
    lock_nvme();
    let res = init_inner();
    unlock_nvme();
    res
}

fn init_inner() -> NvmeInfo {
    let Some(dev) = pci::devices()
        .iter()
        .copied()
        .find(|d| d.class_code == 0x01 && d.subclass == 0x08)
    else {
        return NvmeInfo::ABSENT;
    };

    let bar0 = dev.bars[0];
    if bar0 < 0x1000 {
        return NvmeInfo::ABSENT;
    }
    pci::enable_bus_master(&dev);
    let Some(mmio_va) = ensure_hhdm_mapped(bar0, 0x4000, true) else {
        return NvmeInfo::ABSENT;
    };

    let Some((asq_pa, asq_va)) = alloc_dma_page() else { return NvmeInfo::ABSENT; };
    let Some((acq_pa, acq_va)) = alloc_dma_page() else { return NvmeInfo::ABSENT; };
    let Some((iosq_pa, iosq_va)) = alloc_dma_page() else { return NvmeInfo::ABSENT; };
    let Some((iocq_pa, iocq_va)) = alloc_dma_page() else { return NvmeInfo::ABSENT; };
    let Some((dma_pa, dma_va)) = alloc_dma_page() else { return NvmeInfo::ABSENT; };

    // SAFETY: `mmio_va` is valid device-mapped BAR0 and all queue pages are 4 KiB zeroed DMA frames.
    unsafe {
        let cap = mmio_r64(mmio_va, REG_CAP);
        if cap == u64::MAX {
            return NvmeInfo::ABSENT;
        }
        let dstrd = ((cap >> 32) & 0xF) as usize;
        let stride = 4usize << dstrd;
        // Ensure BAR0 mapping covers Admin + I/O queue doorbells even when CAP.DSTRD >= 10
        let Some(db_end) = 0x1000usize
            .checked_add(4usize.saturating_mul(stride))
            .and_then(|v| v.checked_add(4))
        else {
            return NvmeInfo::ABSENT;
        };
        let Some(mmio_va) = ensure_hhdm_mapped(bar0, db_end.max(0x4000), true) else {
            return NvmeInfo::ABSENT;
        };
        let vs = mmio_r32(mmio_va, REG_VS);
        let version_major = (vs >> 16) as u16;
        let version_minor = ((vs >> 8) & 0xFF) as u8;

        // 1. Disable controller and wait for CSTS.RDY == 0
        let cc = mmio_r32(mmio_va, REG_CC);
        mmio_w32(mmio_va, REG_CC, cc & !1);
        for _ in 0..10_000_000u32 {
            if (mmio_r32(mmio_va, REG_CSTS) & 1) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // 2. Configure Admin Queue Attributes & Base Addresses (Q_DEPTH = 16 => 15 zero-based)
        let aqa = (((Q_DEPTH - 1) as u32) << 16) | ((Q_DEPTH - 1) as u32);
        mmio_w32(mmio_va, REG_AQA, aqa);
        mmio_w64(mmio_va, REG_ASQ, asq_pa);
        mmio_w64(mmio_va, REG_ACQ, acq_pa);

        // 3. Enable controller: IOCQES=4 (16B), IOSQES=6 (64B), MPS=0 (4KiB), CSS=0 (NVM), EN=1
        mmio_w32(mmio_va, REG_CC, (4 << 20) | (6 << 16) | 1);
        let mut ready = false;
        for _ in 0..20_000_000u32 {
            let csts = mmio_r32(mmio_va, REG_CSTS);
            if (csts & 2) != 0 {
                return NvmeInfo::ABSENT; // CFS fatal status
            }
            if (csts & 1) != 0 {
                ready = true;
                break;
            }
            core::hint::spin_loop();
        }
        if !ready {
            return NvmeInfo::ABSENT;
        }

        let mut admin_q = NvmeQueue {
            qid: 0,
            sq_va: asq_va,
            cq_va: acq_va,
            sq_tail: 0,
            cq_head: 0,
            cq_phase: 1,
            next_cid: 1,
        };

        // 4. Identify Controller (CNS = 1)
        let mut id_ctrl = NvmeSqe::ZERO;
        id_ctrl.cdw0 = 0x06;
        id_ctrl.prp1 = dma_pa;
        id_ctrl.cdw10 = 1;
        if admin_q.submit_and_wait(mmio_va, stride, id_ctrl).is_err() {
            return NvmeInfo::ABSENT;
        }
        let mut model = [b' '; 40];
        let id_bytes = core::slice::from_raw_parts(dma_va as *const u8, 4096);
        model.copy_from_slice(&id_bytes[24..64]);

        // 5. Identify Namespace 1 (CNS = 0, NSID = 1)
        ptr::write_bytes(dma_va as *mut u8, 0, 4096);
        let mut id_ns = NvmeSqe::ZERO;
        id_ns.cdw0 = 0x06;
        id_ns.nsid = 1;
        id_ns.prp1 = dma_pa;
        id_ns.cdw10 = 0;
        if admin_q.submit_and_wait(mmio_va, stride, id_ns).is_err() {
            return NvmeInfo::ABSENT;
        }
        let ns_bytes = core::slice::from_raw_parts(dma_va as *const u8, 4096);
        let nsze = u64::from_le_bytes([
            ns_bytes[0], ns_bytes[1], ns_bytes[2], ns_bytes[3],
            ns_bytes[4], ns_bytes[5], ns_bytes[6], ns_bytes[7],
        ]);
        let flbas = (ns_bytes[26] & 0x0F) as usize;
        let lbaf_off = 128 + flbas * 4;
        let lbads = ns_bytes[lbaf_off + 2];
        let sector_size = if (9..=12).contains(&lbads) { 1u32 << lbads } else { 512 };

        // 6. Create I/O Completion Queue (QID=1) & I/O Submission Queue (QID=1)
        let mut create_cq = NvmeSqe::ZERO;
        create_cq.cdw0 = 0x05;
        create_cq.prp1 = iocq_pa;
        create_cq.cdw10 = (((Q_DEPTH - 1) as u32) << 16) | 1;
        create_cq.cdw11 = 1; // Physically Contiguous
        if admin_q.submit_and_wait(mmio_va, stride, create_cq).is_err() {
            return NvmeInfo::ABSENT;
        }

        let mut create_sq = NvmeSqe::ZERO;
        create_sq.cdw0 = 0x01;
        create_sq.prp1 = iosq_pa;
        create_sq.cdw10 = (((Q_DEPTH - 1) as u32) << 16) | 1;
        create_sq.cdw11 = (1 << 16) | 1; // CQID=1, Physically Contiguous
        if admin_q.submit_and_wait(mmio_va, stride, create_sq).is_err() {
            return NvmeInfo::ABSENT;
        }

        let io_q = NvmeQueue {
            qid: 1,
            sq_va: iosq_va,
            cq_va: iocq_va,
            sq_tail: 0,
            cq_head: 0,
            cq_phase: 1,
            next_cid: 1,
        };

        let info = NvmeInfo {
            present: true,
            version_major,
            version_minor,
            sector_size,
            capacity_sectors: nsze,
            model,
        };

        NVME_DRV = Some(NvmeDriver {
            mmio_va,
            doorbell_stride: stride,
            admin_q,
            io_q,
            dma_phys: dma_pa,
            dma_va,
            info,
        });
        info
    }
}

pub fn info() -> NvmeInfo {
    lock_nvme();
    // SAFETY: Protected by `NVME_LOCK`.
    let out = unsafe {
        (*core::ptr::addr_of!(NVME_DRV))
            .as_ref()
            .map_or(NvmeInfo::ABSENT, |d| d.info)
    };
    unlock_nvme();
    out
}

/// Reads a single 512-byte sector via NVMe I/O Queue 1 DMA.
pub fn read_sector(lba: u64, out: &mut [u8; 512]) -> bool {
    lock_nvme();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(NVME_DRV)).as_mut() {
            if drv.info.sector_size != 512 {
                false
            } else {
                let mut sqe = NvmeSqe::ZERO;
                sqe.cdw0 = 0x02; // NVM READ
                sqe.nsid = 1;
                sqe.prp1 = drv.dma_phys;
                sqe.cdw10 = lba as u32;
                sqe.cdw11 = (lba >> 32) as u32;
                sqe.cdw12 = 0; // 1 LBA (0-based)
                if drv.io_q.submit_and_wait(drv.mmio_va, drv.doorbell_stride, sqe).is_ok() {
                    ptr::copy_nonoverlapping(drv.dma_va as *const u8, out.as_mut_ptr(), 512);
                    true
                } else {
                    false
                }
            }
        } else {
            false
        }
    };
    unlock_nvme();
    ok
}

/// Writes a single 512-byte sector via NVMe I/O Queue 1 DMA.
pub fn write_sector(lba: u64, data: &[u8; 512]) -> bool {
    lock_nvme();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(NVME_DRV)).as_mut() {
            if drv.info.sector_size != 512 {
                false
            } else {
                ptr::copy_nonoverlapping(data.as_ptr(), drv.dma_va as *mut u8, 512);
                let mut sqe = NvmeSqe::ZERO;
                sqe.cdw0 = 0x01; // NVM WRITE
                sqe.nsid = 1;
                sqe.prp1 = drv.dma_phys;
                sqe.cdw10 = lba as u32;
                sqe.cdw11 = (lba >> 32) as u32;
                sqe.cdw12 = 0; // 1 LBA (0-based)
                drv.io_q.submit_and_wait(drv.mmio_va, drv.doorbell_stride, sqe).is_ok()
            }
        } else {
            false
        }
    };
    unlock_nvme();
    ok
}

/// Issues an NVMe NVM Flush (`opcode = 0x00`) on Namespace 1 to persist volatile write cache.
pub fn flush() -> bool {
    lock_nvme();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(NVME_DRV)).as_mut() {
            let mut sqe = NvmeSqe::ZERO;
            sqe.cdw0 = 0x00; // NVM FLUSH
            sqe.nsid = 1;
            drv.io_q.submit_and_wait(drv.mmio_va, drv.doorbell_stride, sqe).is_ok()
        } else {
            false
        }
    };
    unlock_nvme();
    ok
}

/// Reads an aligned 4 KiB block (`block_idx * 4096`) in a single NVMe DMA transaction!
pub fn read_block_4k(block_idx: u64, out: &mut [u8; 4096]) -> bool {
    lock_nvme();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(NVME_DRV)).as_mut() {
            let secs_per_4k = (4096 / drv.info.sector_size.max(512)).max(1) as u64;
            let lba = block_idx.saturating_mul(secs_per_4k);
            let mut sqe = NvmeSqe::ZERO;
            sqe.cdw0 = 0x02;
            sqe.nsid = 1;
            sqe.prp1 = drv.dma_phys;
            sqe.cdw10 = lba as u32;
            sqe.cdw11 = (lba >> 32) as u32;
            sqe.cdw12 = (secs_per_4k - 1) as u32;
            if drv.io_q.submit_and_wait(drv.mmio_va, drv.doorbell_stride, sqe).is_ok() {
                ptr::copy_nonoverlapping(drv.dma_va as *const u8, out.as_mut_ptr(), 4096);
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    unlock_nvme();
    ok
}

/// Writes an aligned 4 KiB block (`block_idx * 4096`) in a single NVMe DMA transaction!
pub fn write_block_4k(block_idx: u64, data: &[u8; 4096]) -> bool {
    lock_nvme();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(NVME_DRV)).as_mut() {
            let secs_per_4k = (4096 / drv.info.sector_size.max(512)).max(1) as u64;
            let lba = block_idx.saturating_mul(secs_per_4k);
            ptr::copy_nonoverlapping(data.as_ptr(), drv.dma_va as *mut u8, 4096);
            let mut sqe = NvmeSqe::ZERO;
            sqe.cdw0 = 0x01;
            sqe.nsid = 1;
            sqe.prp1 = drv.dma_phys;
            sqe.cdw10 = lba as u32;
            sqe.cdw11 = (lba >> 32) as u32;
            sqe.cdw12 = (secs_per_4k - 1) as u32;
            drv.io_q.submit_and_wait(drv.mmio_va, drv.doorbell_stride, sqe).is_ok()
        } else {
            false
        }
    };
    unlock_nvme();
    ok
}
