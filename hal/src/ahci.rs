// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real AHCI 1.3 SATA MMIO Storage Driver (`ammqr-hal::ahci`).
//!
//! Discovers AHCI controllers (`class=0x01, subclass=0x06`), maps BAR5 ABAR,
//! detects active SATA drives (`PxSSTS.DET == 3`, `PxSIG == 0x0000_0101`),
//! issues `IDENTIFY DEVICE (0xEC)`, and executes real LBA48 DMA sector reads & writes.

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci;

const AHCI_SIG_SATA: u32 = 0x0000_0101;
const ATA_CMD_IDENTIFY: u8 = 0xEC;
const ATA_CMD_READ_DMA_EX: u8 = 0x25;
const ATA_CMD_WRITE_DMA_EX: u8 = 0x35;

#[derive(Clone, Copy, Debug)]
pub struct AhciInfo {
    pub present: bool,
    pub controller_version: u32,
    pub active_port: u8,
    pub capacity_sectors: u64,
}

impl AhciInfo {
    pub const ABSENT: Self = Self {
        present: false,
        controller_version: 0,
        active_port: 0,
        capacity_sectors: 0,
    };
}

#[repr(C)]
struct HbaCmdHeader {
    flags: u16,
    prdtl: u16,
    prdbc: u32,
    ctba: u32,
    ctbau: u32,
    rsv: [u32; 4],
}

#[repr(C)]
struct HbaPrdtEntry {
    dba: u32,
    dbau: u32,
    rsv0: u32,
    dbc: u32,
}

#[repr(C)]
struct HbaCmdTbl {
    cfis: [u8; 64],
    acmd: [u8; 16],
    rsv: [u8; 48],
    prdt: [HbaPrdtEntry; 1],
}

struct AhciDriver {
    port_va: usize,
    clb_va: usize,
    ctba_va: usize,
    dma_pa: u64,
    dma_va: usize,
    info: AhciInfo,
}

static AHCI_LOCK: AtomicBool = AtomicBool::new(false);
static mut AHCI_DRV: Option<AhciDriver> = None;

fn lock_ahci() {
    while AHCI_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock_ahci() {
    AHCI_LOCK.store(false, Ordering::Release);
}

#[inline]
unsafe fn r32(base: usize, off: usize) -> u32 {
    unsafe { ptr::read_volatile((base + off) as *const u32) }
}

#[inline]
unsafe fn w32(base: usize, off: usize, v: u32) {
    unsafe { ptr::write_volatile((base + off) as *mut u32, v) }
}

unsafe fn exec_ata_cmd(
    port_va: usize,
    clb_va: usize,
    ctba_va: usize,
    dma_pa: u64,
    cmd: u8,
    lba: u64,
    count: u16,
    write: bool,
) -> bool {
    unsafe {
        // Clear pending interrupt status
        w32(port_va, 0x10, 0xFFFF_FFFF);

        // Wait until port is not busy (BSY | DRQ)
        for _ in 0..5_000_000u32 {
            if (r32(port_va, 0x20) & 0x88) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        let hdr = clb_va as *mut HbaCmdHeader;
        let cfl_words: u16 = 5; // 20-byte H2D Register FIS = 5 DWORDs
        (*hdr).flags = cfl_words | if write { 1 << 6 } else { 0 };
        (*hdr).prdtl = 1;
        (*hdr).prdbc = 0;

        let tbl = ctba_va as *mut HbaCmdTbl;
        ptr::write_bytes(tbl as *mut u8, 0, core::mem::size_of::<HbaCmdTbl>());
        (*tbl).cfis[0] = 0x27; // Register FIS - Host to Device
        (*tbl).cfis[1] = 0x80; // Command bit
        (*tbl).cfis[2] = cmd;
        (*tbl).cfis[4] = (lba & 0xFF) as u8;
        (*tbl).cfis[5] = ((lba >> 8) & 0xFF) as u8;
        (*tbl).cfis[6] = ((lba >> 16) & 0xFF) as u8;
        (*tbl).cfis[7] = if cmd == ATA_CMD_IDENTIFY { 0 } else { 1 << 6 }; // LBA mode
        (*tbl).cfis[8] = ((lba >> 24) & 0xFF) as u8;
        (*tbl).cfis[9] = ((lba >> 32) & 0xFF) as u8;
        (*tbl).cfis[10] = ((lba >> 40) & 0xFF) as u8;
        (*tbl).cfis[12] = (count & 0xFF) as u8;
        (*tbl).cfis[13] = ((count >> 8) & 0xFF) as u8;

        let byte_len = (count.max(1) as u32) * 512;
        (*tbl).prdt[0].dba = dma_pa as u32;
        (*tbl).prdt[0].dbau = (dma_pa >> 32) as u32;
        (*tbl).prdt[0].dbc = byte_len - 1;

        fence(Ordering::SeqCst);
        w32(port_va, 0x38, 1); // PxCI slot 0

        for _ in 0..20_000_000u32 {
            let ci = r32(port_va, 0x38);
            if (ci & 1) == 0 {
                let is = r32(port_va, 0x10);
                return (is & (1 << 30)) == 0; // TFES check
            }
            core::hint::spin_loop();
        }
        false
    }
}

pub fn init() -> AhciInfo {
    lock_ahci();
    let res = init_inner();
    unlock_ahci();
    res
}

fn init_inner() -> AhciInfo {
    let Some(dev) = pci::devices()
        .iter()
        .copied()
        .find(|d| d.class_code == 0x01 && d.subclass == 0x06)
    else {
        return AhciInfo::ABSENT;
    };
    let abar = if dev.bars[5] >= 0x1000 { dev.bars[5] } else { dev.mmio_base };
    if abar < 0x1000 {
        return AhciInfo::ABSENT;
    }
    pci::enable_bus_master(&dev);
    let Some(abar_va) = ensure_hhdm_mapped(abar, 0x2000, true) else {
        return AhciInfo::ABSENT;
    };

    unsafe {
        // Enable AHCI mode (`GHC.AE`)
        let ghc = r32(abar_va, 0x04);
        w32(abar_va, 0x04, ghc | (1 << 31));
        let vs = r32(abar_va, 0x10);
        let pi = r32(abar_va, 0x0C);

        let mut chosen_port = None;
        for port in 0..32u8 {
            if (pi & (1u32 << port)) == 0 {
                continue;
            }
            let pva = abar_va + 0x100 + (port as usize) * 0x80;
            let ssts = r32(pva, 0x28);
            let det = ssts & 0x0F;
            let ipm = (ssts >> 8) & 0x0F;
            let sig = r32(pva, 0x24);
            if det == 3 && ipm == 1 && sig == AHCI_SIG_SATA {
                // Prefer the highest active SATA port so on QEMU Q35 (where port 0 is the
                // virtual FAT UEFI ESP) a dedicated R/W SATA drive on port 1+ is selected!
                chosen_port = Some((port, pva));
            }
        }
        let Some((port, pva)) = chosen_port else {
            return AhciInfo {
                present: false,
                controller_version: vs,
                active_port: 0,
                capacity_sectors: 0,
            };
        };

        // Stop port before reprogramming CLB/FB
        let cmd0 = r32(pva, 0x18);
        w32(pva, 0x18, cmd0 & !((1 << 0) | (1 << 4)));
        for _ in 0..2_000_000u32 {
            if (r32(pva, 0x18) & ((1 << 14) | (1 << 15))) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        let Some((clb_pa, clb_va)) = alloc_dma_page() else { return AhciInfo::ABSENT; };
        let Some((fb_pa, _fb_va)) = alloc_dma_page() else { return AhciInfo::ABSENT; };
        let Some((ctba_pa, ctba_va)) = alloc_dma_page() else { return AhciInfo::ABSENT; };
        let Some((dma_pa, dma_va)) = alloc_dma_page() else { return AhciInfo::ABSENT; };

        let hdr = clb_va as *mut HbaCmdHeader;
        (*hdr).ctba = ctba_pa as u32;
        (*hdr).ctbau = (ctba_pa >> 32) as u32;

        w32(pva, 0x00, clb_pa as u32);
        w32(pva, 0x04, (clb_pa >> 32) as u32);
        w32(pva, 0x08, fb_pa as u32);
        w32(pva, 0x0C, (fb_pa >> 32) as u32);
        w32(pva, 0x30, 0xFFFF_FFFF); // Clear PxSERR
        w32(pva, 0x10, 0xFFFF_FFFF); // Clear PxIS

        // Start FRE and ST
        let cmd1 = r32(pva, 0x18);
        w32(pva, 0x18, cmd1 | (1 << 4));
        w32(pva, 0x18, cmd1 | (1 << 4) | (1 << 0));

        // Issue IDENTIFY DEVICE (0xEC)
        if !exec_ata_cmd(pva, clb_va, ctba_va, dma_pa, ATA_CMD_IDENTIFY, 0, 1, false) {
            return AhciInfo::ABSENT;
        }
        let id_words = core::slice::from_raw_parts(dma_va as *const u16, 256);
        let lba48 = (id_words[100] as u64)
            | ((id_words[101] as u64) << 16)
            | ((id_words[102] as u64) << 32)
            | ((id_words[103] as u64) << 48);
        let lba28 = (id_words[60] as u64) | ((id_words[61] as u64) << 16);
        let capacity_sectors = if lba48 > 0 { lba48 } else { lba28 };

        let info = AhciInfo {
            present: true,
            controller_version: vs,
            active_port: port,
            capacity_sectors,
        };
        AHCI_DRV = Some(AhciDriver {
            port_va: pva,
            clb_va,
            ctba_va,
            dma_pa,
            dma_va,
            info,
        });
        info
    }
}

pub fn info() -> AhciInfo {
    lock_ahci();
    let out = unsafe {
        (*core::ptr::addr_of!(AHCI_DRV))
            .as_ref()
            .map_or(AhciInfo::ABSENT, |d| d.info)
    };
    unlock_ahci();
    out
}

pub fn read_sector(lba: u64, out: &mut [u8; 512]) -> bool {
    lock_ahci();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(AHCI_DRV)).as_mut() {
            if exec_ata_cmd(drv.port_va, drv.clb_va, drv.ctba_va, drv.dma_pa, ATA_CMD_READ_DMA_EX, lba, 1, false) {
                ptr::copy_nonoverlapping(drv.dma_va as *const u8, out.as_mut_ptr(), 512);
                true
            } else {
                false
            }
        } else {
            false
        }
    };
    unlock_ahci();
    ok
}

pub fn write_sector(lba: u64, data: &[u8; 512]) -> bool {
    lock_ahci();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(AHCI_DRV)).as_mut() {
            ptr::copy_nonoverlapping(data.as_ptr(), drv.dma_va as *mut u8, 512);
            exec_ata_cmd(drv.port_va, drv.clb_va, drv.ctba_va, drv.dma_pa, ATA_CMD_WRITE_DMA_EX, lba, 1, true)
        } else {
            false
        }
    };
    unlock_ahci();
    ok
}
