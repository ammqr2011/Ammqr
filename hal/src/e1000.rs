// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real Intel `e1000` / `e1000e` Gigabit Ethernet Driver (`ammqr-hal::e1000`).
//!
//! Drives real Intel 82540EM / 82574L PCIe NICs via BAR0 MMIO with 32-entry
//! RX & TX DMA descriptor rings, hardware MAC extraction (`RAL0`/`RAH0` + EEPROM),
//! and zero-allocation Ethernet frame TX/RX polling.

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci::{self, VENDOR_INTEL};

const REG_CTRL: usize = 0x0000;
const REG_STATUS: usize = 0x0008;
const REG_EERD: usize = 0x0014;
const REG_IMC: usize = 0x00D8;
const REG_RCTL: usize = 0x0100;
const REG_TCTL: usize = 0x0400;
const REG_TIPG: usize = 0x0410;
const REG_RDBAL: usize = 0x2800;
const REG_RDBAH: usize = 0x2804;
const REG_RDLEN: usize = 0x2808;
const REG_RDH: usize = 0x2810;
const REG_RDT: usize = 0x2818;
const REG_TDBAL: usize = 0x3800;
const REG_TDBAH: usize = 0x3804;
const REG_TDLEN: usize = 0x3808;
const REG_TDH: usize = 0x3810;
const REG_TDT: usize = 0x3818;
const REG_RAL0: usize = 0x5400;
const REG_RAH0: usize = 0x5404;

const RING_N: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct E1000Info {
    pub present: bool,
    pub link_up: bool,
    pub mac: [u8; 6],
    pub device_id: u16,
}

impl E1000Info {
    pub const ABSENT: Self = Self {
        present: false,
        link_up: false,
        mac: [0; 6],
        device_id: 0,
    };
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RxDesc {
    addr: u64,
    length: u16,
    checksum: u16,
    status: u8,
    errors: u8,
    special: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TxDesc {
    addr: u64,
    length: u16,
    cso: u8,
    cmd: u8,
    status: u8,
    css: u8,
    special: u16,
}

struct E1000Driver {
    mmio_va: usize,
    rx_ring_va: usize,
    tx_ring_va: usize,
    rx_buf_va: [usize; RING_N],
    tx_buf_va: [usize; RING_N],
    rx_cur: usize,
    tx_cur: usize,
    info: E1000Info,
}

static E1000_LOCK: AtomicBool = AtomicBool::new(false);
static mut E1000_DRV: Option<E1000Driver> = None;

fn lock_e1000() {
    while E1000_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock_e1000() {
    E1000_LOCK.store(false, Ordering::Release);
}

#[inline]
unsafe fn r32(base: usize, off: usize) -> u32 {
    unsafe { ptr::read_volatile((base + off) as *const u32) }
}

#[inline]
unsafe fn w32(base: usize, off: usize, v: u32) {
    unsafe { ptr::write_volatile((base + off) as *mut u32, v) }
}

unsafe fn read_eeprom(mmio_va: usize, addr: u8) -> Option<u16> {
    unsafe {
        w32(mmio_va, REG_EERD, 1 | ((addr as u32) << 8));
        for _ in 0..100_000u32 {
            let v = r32(mmio_va, REG_EERD);
            if (v & (1 << 4)) != 0 {
                return Some((v >> 16) as u16);
            }
            core::hint::spin_loop();
        }
        None
    }
}

pub fn init() -> E1000Info {
    lock_e1000();
    let res = init_inner();
    unlock_e1000();
    res
}

fn init_inner() -> E1000Info {
    let Some(dev) = pci::devices().iter().copied().find(|d| {
        d.vendor_id == VENDOR_INTEL
            && d.class_code == 0x02
            && matches!(d.device_id, 0x100E | 0x100F | 0x10D3 | 0x10EA | 0x153A | 0x15B7)
    }) else {
        return E1000Info::ABSENT;
    };
    let bar0 = dev.bars[0];
    if bar0 < 0x1000 {
        return E1000Info::ABSENT;
    }
    pci::enable_bus_master(&dev);
    let Some(mmio_va) = ensure_hhdm_mapped(bar0, 0x20000, true) else {
        return E1000Info::ABSENT;
    };

    let Some((rx_pa, rx_va)) = alloc_dma_page() else { return E1000Info::ABSENT; };
    let Some((tx_pa, tx_va)) = alloc_dma_page() else { return E1000Info::ABSENT; };
    let mut rx_buf_va = [0usize; RING_N];
    let mut tx_buf_va = [0usize; RING_N];

    unsafe {
        // Mask interrupts, issue software reset (CTRL.RST = bit 26), then set link up (SLU = bit 6).
        w32(mmio_va, REG_IMC, 0xFFFF_FFFF);
        let ctrl0 = r32(mmio_va, REG_CTRL);
        w32(mmio_va, REG_CTRL, ctrl0 | (1 << 26));
        for _ in 0..200_000u32 {
            if (r32(mmio_va, REG_CTRL) & (1 << 26)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        w32(mmio_va, REG_IMC, 0xFFFF_FFFF);
        let ctrl = r32(mmio_va, REG_CTRL);
        w32(mmio_va, REG_CTRL, (ctrl | (1 << 6)) & !(1 << 31));

        // Read hardware MAC from RAL0/RAH0 or EEPROM
        let ral = r32(mmio_va, REG_RAL0);
        let rah = r32(mmio_va, REG_RAH0);
        let mut mac = [
            (ral & 0xFF) as u8,
            ((ral >> 8) & 0xFF) as u8,
            ((ral >> 16) & 0xFF) as u8,
            ((ral >> 24) & 0xFF) as u8,
            (rah & 0xFF) as u8,
            ((rah >> 8) & 0xFF) as u8,
        ];
        if mac == [0; 6]
            && let (Some(w0), Some(w1), Some(w2)) = (
                read_eeprom(mmio_va, 0),
                read_eeprom(mmio_va, 1),
                read_eeprom(mmio_va, 2),
            )
        {
            mac = [
                (w0 & 0xFF) as u8,
                (w0 >> 8) as u8,
                (w1 & 0xFF) as u8,
                (w1 >> 8) as u8,
                (w2 & 0xFF) as u8,
                (w2 >> 8) as u8,
            ];
            let new_ral = (mac[0] as u32)
                | ((mac[1] as u32) << 8)
                | ((mac[2] as u32) << 16)
                | ((mac[3] as u32) << 24);
            let new_rah = (mac[4] as u32) | ((mac[5] as u32) << 8) | (1 << 31);
            w32(mmio_va, REG_RAL0, new_ral);
            w32(mmio_va, REG_RAH0, new_rah);
        }

        // Populate RX ring buffers (1 page per 2 descriptors: 2 KiB each)
        for (i, slot) in rx_buf_va.iter_mut().enumerate() {
            let Some((p, v)) = alloc_dma_page() else { return E1000Info::ABSENT; };
            *slot = v;
            let d = (rx_va as *mut RxDesc).add(i);
            ptr::write_volatile(d, RxDesc { addr: p, length: 0, checksum: 0, status: 0, errors: 0, special: 0 });
        }
        for (i, slot) in tx_buf_va.iter_mut().enumerate() {
            let Some((p, v)) = alloc_dma_page() else { return E1000Info::ABSENT; };
            *slot = v;
            let d = (tx_va as *mut TxDesc).add(i);
            ptr::write_volatile(d, TxDesc { addr: p, length: 0, cso: 0, cmd: 0, status: 1, css: 0, special: 0 });
        }

        w32(mmio_va, REG_RDBAL, rx_pa as u32);
        w32(mmio_va, REG_RDBAH, (rx_pa >> 32) as u32);
        w32(mmio_va, REG_RDLEN, (RING_N * core::mem::size_of::<RxDesc>()) as u32);
        w32(mmio_va, REG_RDH, 0);
        w32(mmio_va, REG_RDT, (RING_N - 1) as u32);

        w32(mmio_va, REG_TDBAL, tx_pa as u32);
        w32(mmio_va, REG_TDBAH, (tx_pa >> 32) as u32);
        w32(mmio_va, REG_TDLEN, (RING_N * core::mem::size_of::<TxDesc>()) as u32);
        w32(mmio_va, REG_TDH, 0);
        w32(mmio_va, REG_TDT, 0);

        // Enable RX (EN | BAM | SECRC | 2048B) & TX (EN | PSP | CT=0x10 | COLD=0x40) + IEEE 802.3 TIPG.
        w32(mmio_va, REG_RCTL, (1 << 1) | (1 << 15) | (1 << 26));
        w32(mmio_va, REG_TCTL, (1 << 1) | (1 << 3) | (0x10 << 4) | (0x40 << 12));
        w32(mmio_va, REG_TIPG, 0x0060_200A);

        let link_up = (r32(mmio_va, REG_STATUS) & 2) != 0;
        let info = E1000Info {
            present: true,
            link_up,
            mac,
            device_id: dev.device_id,
        };
        E1000_DRV = Some(E1000Driver {
            mmio_va,
            rx_ring_va: rx_va,
            tx_ring_va: tx_va,
            rx_buf_va,
            tx_buf_va,
            rx_cur: 0,
            tx_cur: 0,
            info,
        });
        info
    }
}

pub fn info() -> E1000Info {
    lock_e1000();
    let out = unsafe {
        (*core::ptr::addr_of!(E1000_DRV))
            .as_ref()
            .map_or(E1000Info::ABSENT, |d| d.info)
    };
    unlock_e1000();
    out
}

pub fn tx_frame(frame: &[u8]) -> bool {
    if frame.is_empty() || frame.len() > 2048 {
        return false;
    }
    lock_e1000();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(E1000_DRV)).as_mut() {
            let idx = drv.tx_cur;
            ptr::copy_nonoverlapping(frame.as_ptr(), drv.tx_buf_va[idx] as *mut u8, frame.len());
            let d = (drv.tx_ring_va as *mut TxDesc).add(idx);
            (*d).length = frame.len() as u16;
            (*d).cmd = (1 << 0) | (1 << 1) | (1 << 3); // EOP | IFCS | RS
            (*d).status = 0;
            drv.tx_cur = (idx + 1) % RING_N;
            fence(Ordering::SeqCst);
            w32(drv.mmio_va, REG_TDT, drv.tx_cur as u32);
            let mut completed = false;
            for _ in 0..500_000u32 {
                if (ptr::read_volatile(&(*d).status) & 1) != 0 {
                    completed = true;
                    break;
                }
                core::hint::spin_loop();
            }
            completed
        } else {
            false
        }
    };
    unlock_e1000();
    ok
}

pub fn rx_poll(out: &mut [u8]) -> Option<usize> {
    lock_e1000();
    let res = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(E1000_DRV)).as_mut() {
            let idx = drv.rx_cur;
            let d = (drv.rx_ring_va as *mut RxDesc).add(idx);
            let st = ptr::read_volatile(&(*d).status);
            if (st & 1) != 0 {
                let len = (ptr::read_volatile(&(*d).length) as usize).min(out.len()).min(2048);
                ptr::copy_nonoverlapping(drv.rx_buf_va[idx] as *const u8, out.as_mut_ptr(), len);
                ptr::write_volatile(&mut (*d).status, 0);
                let old = idx;
                drv.rx_cur = (idx + 1) % RING_N;
                w32(drv.mmio_va, REG_RDT, old as u32);
                Some(len)
            } else {
                None
            }
        } else {
            None
        }
    };
    unlock_e1000();
    res
}
