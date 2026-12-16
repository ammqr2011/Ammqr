// SPDX-License-Identifier: GPL-3.0-only

//! AArch64 ARM PL011 UART driver mapped via Limine's HHDM (`0x0900_0000` on QEMU `virt`).

use core::sync::atomic::{AtomicUsize, Ordering};

const QEMU_VIRT_PL011_PHYS: u64 = 0x0900_0000;
const UARTDR: usize = 0x00;
const UARTFR: usize = 0x18;
const FR_TXFF: u32 = 1 << 5;
const FR_RXFE: u32 = 1 << 4;

static UART_BASE: AtomicUsize = AtomicUsize::new(0);

pub fn init(hhdm_offset: u64, pl011_phys: Option<u64>) {
    let phys = pl011_phys.unwrap_or(QEMU_VIRT_PL011_PHYS);
    let base = hhdm_offset.wrapping_add(phys) as usize;
    UART_BASE.store(base, Ordering::Release);
}

pub fn write_byte(byte: u8) {
    let base = UART_BASE.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    let fr = (base + UARTFR) as *const u32;
    let dr = (base + UARTDR) as *mut u32;
    let mut spins = 0u32;
    // SAFETY: `base` points to the QEMU `virt` PL011 MMIO registers mapped in HHDM.
    unsafe {
        while (core::ptr::read_volatile(fr) & FR_TXFF) != 0 {
            core::hint::spin_loop();
            spins += 1;
            if spins > 100_000 {
                break;
            }
        }
        core::ptr::write_volatile(dr, byte as u32);
    }
}

pub fn try_read_byte() -> Option<u8> {
    let base = UART_BASE.load(Ordering::Acquire);
    if base == 0 {
        return None;
    }
    let fr = (base + UARTFR) as *const u32;
    let dr = (base + UARTDR) as *const u32;
    // SAFETY: PL011 MMIO register read in EL1.
    unsafe {
        if (core::ptr::read_volatile(fr) & FR_RXFE) == 0 {
            Some((core::ptr::read_volatile(dr) & 0xFF) as u8)
        } else {
            None
        }
    }
}
