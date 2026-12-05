// SPDX-License-Identifier: GPL-3.0-only

//! AArch64 hardware timekeeping primitives:
//! - Architectural Generic Counter (`CNTVCT_EL0` / `CNTFRQ_EL0`)
//! - ARM PL031 PrimeCell RTC (`0x0901_0000` on QEMU `virt`) UNIX epoch seconds

use core::sync::atomic::{AtomicUsize, Ordering};

const QEMU_VIRT_PL031_PHYS: u64 = 0x0901_0000;

static RTC_BASE: AtomicUsize = AtomicUsize::new(0);

pub fn init(hhdm_offset: u64) {
    RTC_BASE.store(hhdm_offset.wrapping_add(QEMU_VIRT_PL031_PHYS) as usize, Ordering::Release);
}

pub fn timer_freq_hz() -> u64 {
    let freq = super::cpu::info().timer_freq_hz;
    if freq == 0 { 62_500_000 } else { freq }
}

/// Reads the ARM PL031 RTCDR register (directly UNIX epoch seconds).
pub fn read_wall_clock_secs() -> u64 {
    let base = RTC_BASE.load(Ordering::Acquire);
    if base == 0 {
        return 0;
    }
    // SAFETY: PL031 resides inside the 0..1 GiB low MMIO HHDM block mapped at boot.
    unsafe { core::ptr::read_volatile(base as *const u32) as u64 }
}
