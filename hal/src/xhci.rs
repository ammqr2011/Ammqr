// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real PCIe USB 3.0 **xHCI** Host Controller Driver (`ammqr-hal::xhci`).
//!
//! Discovers PCIe xHCI controllers (`class=0x0C, subclass=0x03, prog_if=0x30`),
//! maps BAR0 MMIO, executes full `USBCMD.HCRST` controller reset, provisions
//! `DCBAA`, `Command Ring`, and `Event Ring (ERST)` DMA structures, starts
//! `USBCMD.RS=1`, and probes root-hub `PORTSC` status across both `x86_64` and `AArch64`.

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci;

#[derive(Clone, Copy, Debug)]
pub struct XhciInfo {
    pub present: bool,
    pub running: bool,
    pub hci_version: u16,
    pub max_slots: u8,
    pub max_ports: u8,
    pub connected_ports: u8,
}

impl XhciInfo {
    pub const ABSENT: Self = Self {
        present: false,
        running: false,
        hci_version: 0,
        max_slots: 0,
        max_ports: 0,
        connected_ports: 0,
    };
}

#[repr(C)]
struct ErstEntry {
    base_addr: u64,
    ring_seg_size: u32,
    rsvd: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct XhciTrb {
    param: u64,
    status: u32,
    control: u32,
}

struct XhciDriver {
    op_va: usize,
    rt_va: usize,
    db_va: usize,
    cmd_ring_va: usize,
    ev_ring_va: usize,
    ev_ring_pa: u64,
    cmd_idx: usize,
    ev_idx: usize,
    cmd_cycle: bool,
    ev_cycle: bool,
    info: XhciInfo,
}

static XHCI_LOCK: AtomicBool = AtomicBool::new(false);
static mut XHCI_DRV: Option<XhciDriver> = None;

fn lock_xhci() {
    while XHCI_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock_xhci() {
    XHCI_LOCK.store(false, Ordering::Release);
}

#[inline]
unsafe fn r32(base: usize, off: usize) -> u32 {
    unsafe { ptr::read_volatile((base + off) as *const u32) }
}

#[inline]
unsafe fn w32(base: usize, off: usize, v: u32) {
    unsafe { ptr::write_volatile((base + off) as *mut u32, v) }
}

#[inline]
unsafe fn w64(base: usize, off: usize, v: u64) {
    unsafe {
        ptr::write_volatile((base + off) as *mut u32, v as u32);
        ptr::write_volatile((base + off + 4) as *mut u32, (v >> 32) as u32);
    }
}

pub fn init() -> XhciInfo {
    lock_xhci();
    let res = init_inner();
    unlock_xhci();
    res
}

fn init_inner() -> XhciInfo {
    let Some(dev) = pci::devices()
        .iter()
        .copied()
        .find(|d| d.class_code == 0x0C && d.subclass == 0x03 && d.prog_if == 0x30)
    else {
        return XhciInfo::ABSENT;
    };
    let bar0 = dev.bars[0];
    if bar0 < 0x1000 {
        return XhciInfo::ABSENT;
    }
    pci::enable_bus_master(&dev);
    let Some(mmio_va) = ensure_hhdm_mapped(bar0, 0x10000, true) else {
        return XhciInfo::ABSENT;
    };

    unsafe {
        let cap0 = r32(mmio_va, 0x00);
        let cap_len = (cap0 & 0xFF) as usize;
        let hci_version = ((cap0 >> 16) & 0xFFFF) as u16;
        if cap0 == u32::MAX || hci_version == 0 || hci_version == 0xFFFF || cap_len < 0x20 || cap_len > 0x200 {
            return XhciInfo::ABSENT;
        }
        let hcsparams1 = r32(mmio_va, 0x04);
        let max_slots = (hcsparams1 & 0xFF) as u8;
        let max_ports = ((hcsparams1 >> 24) & 0xFF) as u8;
        let dboff = (r32(mmio_va, 0x14) & !0x3) as usize;
        let rtsoff = (r32(mmio_va, 0x18) & !0x1F) as usize;
        if rtsoff.checked_add(0x40).is_none_or(|e| e > 0x10000)
            || dboff.checked_add(4).is_none_or(|e| e > 0x10000)
            || cap_len.checked_add(0x400).is_none_or(|e| e > 0x10000)
        {
            return XhciInfo::ABSENT;
        }

        let op_va = mmio_va + cap_len;
        let rt_va = mmio_va + rtsoff;
        let db_va = mmio_va + dboff;

        // 1. Wait for Controller Not Ready (USBSTS.CNR bit 11 == 0)
        for _ in 0..5_000_000u32 {
            if (r32(op_va, 0x04) & (1 << 11)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // 2. Halt controller (USBCMD.RS = 0) and wait for USBSTS.HCH == 1
        let cmd = r32(op_va, 0x00);
        w32(op_va, 0x00, cmd & !1);
        for _ in 0..5_000_000u32 {
            if (r32(op_va, 0x04) & 1) != 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // 3. Issue Host Controller Reset (USBCMD.HCRST bit 1)
        w32(op_va, 0x00, 1 << 1);
        for _ in 0..5_000_000u32 {
            let c = r32(op_va, 0x00);
            let s = r32(op_va, 0x04);
            if (c & (1 << 1)) == 0 && (s & (1 << 11)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }

        // 4. Provision DMA DCBAA + Command Ring + Event Ring + ERST
        let Some((dcbaa_pa, _)) = alloc_dma_page() else { return XhciInfo::ABSENT; };
        let Some((cmd_ring_pa, cmd_ring_va)) = alloc_dma_page() else { return XhciInfo::ABSENT; };
        let Some((ev_ring_pa, ev_ring_va)) = alloc_dma_page() else { return XhciInfo::ABSENT; };
        let Some((erst_pa, erst_va)) = alloc_dma_page() else { return XhciInfo::ABSENT; };

        let slots_en = max_slots.clamp(1, 32) as u32;
        w32(op_va, 0x38, slots_en); // CONFIG.MaxSlotsEn
        w64(op_va, 0x30, dcbaa_pa); // DCBAAP
        w64(op_va, 0x18, cmd_ring_pa | 1); // CRCR with RCS=1

        // Configure Interrupter 0 Event Ring Segment Table (at rt_va + 0x20)
        let erst = erst_va as *mut ErstEntry;
        ptr::write_volatile(
            erst,
            ErstEntry {
                base_addr: ev_ring_pa,
                ring_seg_size: 64,
                rsvd: 0,
            },
        );
        fence(Ordering::SeqCst);

        let ir0 = rt_va + 0x20;
        w32(ir0, 0x08, 1); // ERSTSZ = 1 segment
        w64(ir0, 0x18, ev_ring_pa); // ERDP
        w64(ir0, 0x10, erst_pa); // ERSTBA

        // 5. Start xHCI Controller (`USBCMD.RS = 1`) and verify `USBSTS.HCH == 0`
        let cmd2 = r32(op_va, 0x00);
        w32(op_va, 0x00, cmd2 | 1);
        let mut running = false;
        for _ in 0..5_000_000u32 {
            if (r32(op_va, 0x04) & 1) == 0 {
                running = true;
                break;
            }
            core::hint::spin_loop();
        }

        // 6. Probe root-hub ports (`PORTSC` at `op_va + 0x400 + i * 0x10`)
        let mut connected = 0u8;
        for port in 0..max_ports.min(16) as usize {
            let portsc = r32(op_va, 0x400 + port * 0x10);
            if (portsc & 1) != 0 {
                connected = connected.saturating_add(1);
            }
        }

        let info = XhciInfo {
            present: true,
            running,
            hci_version,
            max_slots,
            max_ports,
            connected_ports: connected,
        };
        XHCI_DRV = Some(XhciDriver {
            op_va,
            rt_va,
            db_va,
            cmd_ring_va,
            ev_ring_va,
            ev_ring_pa,
            cmd_idx: 0,
            ev_idx: 0,
            cmd_cycle: true,
            ev_cycle: true,
            info,
        });
        info
    }
}

/// Submits a real xHCI No-Op Command TRB (`type = 23`) via Host Controller Doorbell 0
/// and waits for the Command Completion Event TRB (`type = 33`) on ERST Interrupter 0.
pub fn noop_self_test() -> bool {
    lock_xhci();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(XHCI_DRV)).as_mut() {
            if !drv.info.running {
                false
            } else {
                const RING_TRBS: usize = 64;
                let c_slot = drv.cmd_idx % (RING_TRBS - 1);
                let ctrl = (23u32 << 10) | u32::from(drv.cmd_cycle); // TRB Type 23 = No-Op Command
                ptr::write_volatile(
                    (drv.cmd_ring_va as *mut XhciTrb).add(c_slot),
                    XhciTrb {
                        param: 0,
                        status: 0,
                        control: ctrl,
                    },
                );
                drv.cmd_idx += 1;
                if drv.cmd_idx >= RING_TRBS - 1 {
                    drv.cmd_idx = 0;
                    drv.cmd_cycle = !drv.cmd_cycle;
                }
                fence(Ordering::SeqCst);
                w32(drv.db_va, 0, 0); // Ring Host Controller Command Doorbell 0

                let mut completed = false;
                for _ in 0..500_000u32 {
                    let ev = ptr::read_volatile((drv.ev_ring_va as *const XhciTrb).add(drv.ev_idx));
                    let c_bit = (ev.control & 1) != 0;
                    if c_bit == drv.ev_cycle {
                        let trb_type = (ev.control >> 10) & 0x3F;
                        let comp_code = (ev.status >> 24) & 0xFF;
                        drv.ev_idx += 1;
                        if drv.ev_idx >= RING_TRBS {
                            drv.ev_idx = 0;
                            drv.ev_cycle = !drv.ev_cycle;
                        }
                        let erdp = drv.ev_ring_pa + (drv.ev_idx * core::mem::size_of::<XhciTrb>()) as u64;
                        w64(drv.rt_va + 0x20, 0x18, erdp | (1 << 3)); // Update ERDP & clear EHB
                        if trb_type == 33 && comp_code == 1 {
                            completed = true;
                            break;
                        }
                    }
                    core::hint::spin_loop();
                }
                completed
            }
        } else {
            false
        }
    };
    unlock_xhci();
    ok
}

pub fn info() -> XhciInfo {
    lock_xhci();
    let out = unsafe {
        (*core::ptr::addr_of!(XHCI_DRV))
            .as_ref()
            .map_or(XhciInfo::ABSENT, |d| d.info)
    };
    unlock_xhci();
    out
}

/// Refreshes connected root-hub port count live from xHCI `PORTSC` registers.
pub fn poll_connected_ports() -> u8 {
    lock_xhci();
    let count = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(XHCI_DRV)).as_mut() {
            let mut connected = 0u8;
            for port in 0..drv.info.max_ports.min(16) as usize {
                let portsc = r32(drv.op_va, 0x400 + port * 0x10);
                if (portsc & 1) != 0 {
                    connected = connected.saturating_add(1);
                }
            }
            drv.info.connected_ports = connected;
            connected
        } else {
            0
        }
    };
    unlock_xhci();
    count
}
