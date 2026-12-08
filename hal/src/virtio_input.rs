// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real VirtIO-Input HID Driver (`ammqr-hal::virtio_input`).
//!
//! Binds VirtIO 1.0 Modern PCIe Input devices (`0x1052`, e.g. `virtio-tablet-pci`,
//! `virtio-keyboard-pci`), populates Split VirtQueue 0 (`eventq`) with real DMA
//! `VirtioInputEvent` slots, and forwards hardware keystrokes & absolute pointer
//! coordinates straight into `ammqr-hal::input`.

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::input;
use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci::{self, PciDeviceInfo, PciTransport, VENDOR_VIRTIO};

const PCI_CAP_ID_VENDOR: u8 = 0x09;
const Q_SIZE: usize = 16;
const Q_AVAIL_OFF: usize = 0x200;
const Q_USED_OFF: usize = 0x400;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const EV_ABS: u16 = 3;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const ABS_X: u16 = 0;
const ABS_Y: u16 = 1;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const MAX_INPUT_DEVS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct VirtioInputInfo {
    pub present: bool,
    pub device_count: usize,
    pub events_polled: u64,
}

impl VirtioInputInfo {
    pub const ABSENT: Self = Self {
        present: false,
        device_count: 0,
        events_polled: 0,
    };
}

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
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VirtioInputEvent {
    ev_type: u16,
    code: u16,
    value: u32,
}

struct InputDev {
    notify_va: usize,
    notify_off: u16,
    notify_mul: u32,
    ring_va: usize,
    events_va: usize,
    avail_idx: u16,
    last_used_idx: u16,
    abs_x: u16,
    abs_y: u16,
    rel_dx: i16,
    rel_dy: i16,
    buttons: u8,
}

static INPUT_LOCK: AtomicBool = AtomicBool::new(false);
static mut INPUT_DEVS: [Option<InputDev>; MAX_INPUT_DEVS] = [const { None }; MAX_INPUT_DEVS];
static mut INPUT_INFO: VirtioInputInfo = VirtioInputInfo::ABSENT;

fn lock_inp() {
    while INPUT_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock_inp() {
    INPUT_LOCK.store(false, Ordering::Release);
}

fn find_modern_caps(dev: &PciDeviceInfo) -> Option<(usize, usize, u32)> {
    if dev.transport == PciTransport::VirtioMmio {
        return None;
    }
    let mut cap = pci::config_read_u8(dev, 0x34) & 0xFC;
    let mut common_va = 0usize;
    let mut notify_va = 0usize;
    let mut notify_mul = 0u32;
    for _ in 0..32 {
        if cap == 0 || cap == 0xFC {
            break;
        }
        let cp = cap as u16;
        let id = pci::config_read_u8(dev, cp);
        let next = pci::config_read_u8(dev, cp + 1) & 0xFC;
        if id == PCI_CAP_ID_VENDOR && cp <= 0xF0 {
            let cfg_type = pci::config_read_u8(dev, cp + 3);
            let bar = pci::config_read_u8(dev, cp + 4) as usize;
            let off = pci::config_read_u32(dev.transport, dev.bus, dev.device, dev.function, cp + 8) as u64;
            let len = pci::config_read_u32(dev.transport, dev.bus, dev.device, dev.function, cp + 12) as usize;
            if bar < 6 && dev.bars[bar] >= 0x1000 {
                if let Some(va) = ensure_hhdm_mapped(dev.bars[bar].wrapping_add(off), len.max(0x100), true) {
                    if cfg_type == 1 {
                        common_va = va;
                    } else if cfg_type == 2 && cp <= 0xEC {
                        notify_va = va;
                        notify_mul = pci::config_read_u32(dev.transport, dev.bus, dev.device, dev.function, cp + 16);
                    }
                }
            }
        }
        cap = next;
    }
    if common_va != 0 && notify_va != 0 {
        Some((common_va, notify_va, notify_mul))
    } else {
        None
    }
}

pub fn init() -> VirtioInputInfo {
    lock_inp();
    let mut active_count = 0usize;
    for dev in pci::devices()
        .iter()
        .copied()
        .filter(|d| d.vendor_id == VENDOR_VIRTIO && d.device_id == 0x1052)
    {
        if active_count >= MAX_INPUT_DEVS {
            break;
        }
        pci::enable_bus_master(&dev);
        let Some((common_va, notify_va, notify_mul)) = find_modern_caps(&dev) else {
            continue;
        };
        let Some((ring_pa, ring_va)) = alloc_dma_page() else {
            continue;
        };
        let Some((ev_pa, ev_va)) = alloc_dma_page() else {
            continue;
        };

        unsafe {
            // Reset -> Acknowledge -> Driver -> Features OK
            ptr::write_volatile((common_va + 0x14) as *mut u8, 0);
            ptr::write_volatile((common_va + 0x14) as *mut u8, 1 | 2);
            ptr::write_volatile((common_va + 0x08) as *mut u32, 0);
            ptr::write_volatile((common_va + 0x0C) as *mut u32, 0);
            ptr::write_volatile((common_va + 0x08) as *mut u32, 1);
            ptr::write_volatile((common_va + 0x0C) as *mut u32, 1); // VIRTIO_F_VERSION_1
            ptr::write_volatile((common_va + 0x14) as *mut u8, 1 | 2 | 8);

            // Configure eventq (Queue 0)
            ptr::write_volatile((common_va + 0x16) as *mut u16, 0);
            let max_q = ptr::read_volatile((common_va + 0x18) as *const u16) as usize;
            if max_q < Q_SIZE {
                continue;
            }
            ptr::write_volatile((common_va + 0x18) as *mut u16, Q_SIZE as u16);
            let notify_off = ptr::read_volatile((common_va + 0x1E) as *const u16);

            let desc_pa = ring_pa;
            let avail_pa = ring_pa + Q_AVAIL_OFF as u64;
            let used_pa = ring_pa + Q_USED_OFF as u64;
            ptr::write_volatile((common_va + 0x20) as *mut u32, desc_pa as u32);
            ptr::write_volatile((common_va + 0x24) as *mut u32, (desc_pa >> 32) as u32);
            ptr::write_volatile((common_va + 0x28) as *mut u32, avail_pa as u32);
            ptr::write_volatile((common_va + 0x2C) as *mut u32, (avail_pa >> 32) as u32);
            ptr::write_volatile((common_va + 0x30) as *mut u32, used_pa as u32);
            ptr::write_volatile((common_va + 0x34) as *mut u32, (used_pa >> 32) as u32);
            ptr::write_volatile((common_va + 0x1C) as *mut u16, 1); // Queue enable
            ptr::write_volatile((common_va + 0x14) as *mut u8, 1 | 2 | 8 | 4); // DRIVER_OK

            // Pre-post 16 device-writable `VirtioInputEvent` descriptors
            let avail = (ring_va + Q_AVAIL_OFF) as *mut VringAvail;
            for i in 0..Q_SIZE {
                let d = (ring_va as *mut VringDesc).add(i);
                ptr::write_volatile(
                    d,
                    VringDesc {
                        addr: ev_pa + (i * 8) as u64,
                        len: 8,
                        flags: 2, // VRING_DESC_F_WRITE
                        next: 0,
                    },
                );
                (*avail).ring[i] = i as u16;
            }
            fence(Ordering::SeqCst);
            ptr::write_volatile(&mut (*avail).idx, Q_SIZE as u16);
            fence(Ordering::SeqCst);
            ptr::write_volatile((notify_va + (notify_off as usize) * (notify_mul as usize)) as *mut u16, 0);

            INPUT_DEVS[active_count] = Some(InputDev {
                notify_va,
                notify_off,
                notify_mul,
                ring_va,
                events_va: ev_va,
                avail_idx: Q_SIZE as u16,
                last_used_idx: 0,
                abs_x: 16384,
                abs_y: 16384,
                rel_dx: 0,
                rel_dy: 0,
                buttons: 0,
            });
            active_count += 1;
        }
    }
    let out = unsafe {
        INPUT_INFO = if active_count > 0 {
            VirtioInputInfo {
                present: true,
                device_count: active_count,
                events_polled: 0,
            }
        } else {
            VirtioInputInfo::ABSENT
        };
        INPUT_INFO
    };
    unlock_inp();
    out
}

/// Polls pending VirtIO-Input DMA descriptors across all attached HID devices.
pub fn poll() -> usize {
    lock_inp();
    let mut total_processed = 0usize;
    unsafe {
        for slot_dev in (*core::ptr::addr_of_mut!(INPUT_DEVS)).iter_mut() {
            let Some(dev) = slot_dev.as_mut() else {
                continue;
            };
            let mut processed = 0usize;
            let used = (dev.ring_va + Q_USED_OFF) as *const VringUsed;
            let avail = (dev.ring_va + Q_AVAIL_OFF) as *mut VringAvail;
            fence(Ordering::SeqCst);
            let used_idx = ptr::read_volatile(&(*used).idx);
            while dev.last_used_idx != used_idx {
                let slot = (dev.last_used_idx as usize) % Q_SIZE;
                let elem = ptr::read_volatile(&(*used).ring[slot]);
                let id = (elem.id as usize) % Q_SIZE;
                let ev = ptr::read_volatile((dev.events_va as *const VirtioInputEvent).add(id));
                match ev.ev_type {
                    EV_KEY => {
                        let btn_bit = match ev.code {
                            BTN_LEFT => Some(1u8),
                            BTN_RIGHT => Some(2u8),
                            BTN_MIDDLE => Some(4u8),
                            _ => None,
                        };
                        if let Some(bit) = btn_bit {
                            if ev.value != 0 {
                                dev.buttons |= bit;
                            } else {
                                dev.buttons &= !bit;
                            }
                            input::push_mouse_abs(dev.abs_x, dev.abs_y, dev.buttons);
                        } else if ev.code < 128 {
                            input::push_key(ev.code as u8, ev.value != 0);
                        }
                    }
                    EV_REL => {
                        let delta = (ev.value as i32).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                        if ev.code == REL_X {
                            dev.rel_dx = dev.rel_dx.saturating_add(delta);
                        } else if ev.code == REL_Y {
                            dev.rel_dy = dev.rel_dy.saturating_add(delta);
                        }
                    }
                    EV_ABS => {
                        if ev.code == ABS_X {
                            dev.abs_x = (ev.value.min(32767)) as u16;
                        } else if ev.code == ABS_Y {
                            dev.abs_y = (ev.value.min(32767)) as u16;
                        }
                    }
                    EV_SYN => {
                        if dev.rel_dx != 0 || dev.rel_dy != 0 {
                            input::push_mouse(dev.rel_dx, dev.rel_dy, dev.buttons);
                            dev.rel_dx = 0;
                            dev.rel_dy = 0;
                        } else {
                            input::push_mouse_abs(dev.abs_x, dev.abs_y, dev.buttons);
                        }
                    }
                    _ => {}
                }
                // Re-arm descriptor in avail ring
                let a_slot = (dev.avail_idx as usize) % Q_SIZE;
                (*avail).ring[a_slot] = id as u16;
                dev.avail_idx = dev.avail_idx.wrapping_add(1);
                dev.last_used_idx = dev.last_used_idx.wrapping_add(1);
                processed += 1;
            }
            if processed > 0 {
                fence(Ordering::SeqCst);
                ptr::write_volatile(&mut (*avail).idx, dev.avail_idx);
                fence(Ordering::SeqCst);
                ptr::write_volatile(
                    (dev.notify_va + (dev.notify_off as usize) * (dev.notify_mul as usize)) as *mut u16,
                    0,
                );
                INPUT_INFO.events_polled = INPUT_INFO.events_polled.saturating_add(processed as u64);
                total_processed += processed;
            }
        }
    }
    unlock_inp();
    total_processed
}

pub fn info() -> VirtioInputInfo {
    lock_inp();
    let out = unsafe { INPUT_INFO };
    unlock_inp();
    out
}
