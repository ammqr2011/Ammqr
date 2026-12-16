// SPDX-License-Identifier: GPL-3.0-only

//! AArch64 (ARM64) HAL implementation: PL011 UART (HHDM mapped), EL1 exception
//! vector table (`VBAR_EL1`), `ESR_EL1`/`FAR_EL1` decoder, GICv2/v3 base
//! discovery, `TPIDR_EL1` CPU-local storage, `CNTVCT_EL0`, and PSCI shutdown.

pub mod cpu;
pub mod gic;
pub mod mmio;
pub mod serial;
pub mod time;

use crate::{Arch, CpuInfo};

pub struct AArch64;

impl Arch for AArch64 {
    fn early_init(hhdm_offset: u64, dtb_ptr: Option<usize>) {
        Self::disable_interrupts();
        cpu::enable_fp_simd();
        mmio::map_low_mmio(hhdm_offset);
        let dtb_info = crate::dtb::parse(dtb_ptr);
        serial::init(hhdm_offset, dtb_info.pl011_base);
        time::init(hhdm_offset);
        cpu::init_vectors();
        cpu::probe_features();
        gic::early_init(hhdm_offset, dtb_ptr);
    }

    fn cpu_info() -> CpuInfo {
        cpu::info()
    }

    fn serial_write_byte(byte: u8) {
        serial::write_byte(byte);
    }

    fn serial_try_read_byte() -> Option<u8> {
        serial::try_read_byte()
    }

    fn disable_interrupts() {
        // SAFETY: Masking IRQ in EL1 (`daifset #2`).
        unsafe { core::arch::asm!("msr daifset, #2", options(nomem, nostack, preserves_flags)) };
    }

    fn enable_interrupts() {
        // SAFETY: Unmasking IRQ in EL1 (`daifclr #2`).
        unsafe { core::arch::asm!("msr daifclr, #2", options(nomem, nostack, preserves_flags)) };
    }

    fn interrupts_enabled() -> bool {
        let daif: u64;
        // SAFETY: Reading DAIF in EL1 has no side effects.
        unsafe { core::arch::asm!("mrs {}, daif", out(reg) daif, options(nomem, nostack, preserves_flags)) };
        (daif & (1 << 7)) == 0
    }

    fn halt_once() {
        // SAFETY: WFI idles the core until an interrupt arrives.
        unsafe { core::arch::asm!("wfi", options(nomem, nostack, preserves_flags)) };
    }

    fn halt_forever() -> ! {
        loop {
            Self::disable_interrupts();
            Self::halt_once();
        }
    }

    fn read_timestamp() -> u64 {
        cpu::cntvct()
    }

    fn timer_freq_hz() -> u64 {
        time::timer_freq_hz()
    }

    fn wall_clock_epoch_secs() -> u64 {
        time::read_wall_clock_secs()
    }

    fn hw_random_u64() -> Option<u64> {
        cpu::hw_random_u64()
    }

    fn set_cpu_local_ptr(ptr: usize) {
        // SAFETY: `TPIDR_EL1` is reserved for EL1 OS CPU-local state.
        unsafe {
            core::arch::asm!("msr tpidr_el1, {}", in(reg) ptr as u64, options(nomem, nostack, preserves_flags));
        }
    }

    fn get_cpu_local_ptr() -> usize {
        let val: u64;
        // SAFETY: Reading `TPIDR_EL1` in EL1 has no side effects.
        unsafe {
            core::arch::asm!("mrs {}, tpidr_el1", out(reg) val, options(nomem, nostack, preserves_flags));
        }
        val as usize
    }

    fn walk_stack(out: &mut [u64]) -> usize {
        cpu::walk_stack(out)
    }

    fn shutdown(_exit_code: u32) -> ! {
        // PSCI 0.2 SYSTEM_OFF (`0x8400_0008`): honor DTB `method = "smc"` when present,
        // otherwise try HVC (QEMU virt default) with SMC fallback.
        if crate::dtb::psci_uses_smc() {
            // SAFETY: Standard ARM PSCI 0.2 SYSTEM_OFF over SMC conduit.
            unsafe {
                core::arch::asm!(
                    "movz x0, #0x0008",
                    "movk x0, #0x8400, lsl #16",
                    "smc #0",
                    options(nomem, nostack),
                );
            }
        } else {
            // SAFETY: Standard ARM PSCI 0.2 SYSTEM_OFF over HVC conduit (with SMC fallback).
            unsafe {
                core::arch::asm!(
                    "movz x0, #0x0008",
                    "movk x0, #0x8400, lsl #16",
                    "hvc #0",
                    "movz x0, #0x0008",
                    "movk x0, #0x8400, lsl #16",
                    "smc #0",
                    options(nomem, nostack),
                );
            }
        }
        Self::halt_forever()
    }
}
