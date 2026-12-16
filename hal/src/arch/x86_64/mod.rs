// SPDX-License-Identifier: GPL-3.0-only

//! x86_64 HAL implementation: COM1 serial, GDT/TSS (IST double-fault stack),
//! 256-vector IDT with CR2 page-fault decoder, Local APIC + I/O APIC + IPI,
//! CPUID/MSR/RDRAND, GS-base CPU-local storage, and clean QEMU/ACPI shutdown.

pub mod apic;
pub mod cpu;
pub mod idt;
pub mod ps2;
pub mod serial;
pub mod time;

use crate::{Arch, CpuInfo};

pub struct X86_64;

impl Arch for X86_64 {
    fn early_init(hhdm_offset: u64, _dtb_ptr: Option<usize>) {
        let _ = hhdm_offset;
        Self::disable_interrupts();
        serial::init();
        cpu::init_gdt_tss();
        idt::init();
        cpu::probe_features();
        cpu::enable_user_sse_fpu();
        let _ = time::calibrate_tsc();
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
        // SAFETY: Clearing IF in Ring 0 disables maskable hardware IRQs on this core.
        unsafe { core::arch::asm!("cli", options(nomem, nostack, preserves_flags)) };
    }

    fn enable_interrupts() {
        // SAFETY: Setting IF in Ring 0 enables maskable hardware IRQs on this core.
        unsafe { core::arch::asm!("sti", options(nomem, nostack, preserves_flags)) };
    }

    fn interrupts_enabled() -> bool {
        let rflags: u64;
        // SAFETY: Reading RFLAGS has no side effects.
        unsafe {
            core::arch::asm!("pushfq; pop {}", out(reg) rflags, options(nomem, preserves_flags));
        }
        (rflags & (1 << 9)) != 0
    }

    fn halt_once() {
        // SAFETY: `hlt` halts this core until the next unmasked interrupt.
        unsafe { core::arch::asm!("hlt", options(nomem, nostack, preserves_flags)) };
    }

    fn halt_forever() -> ! {
        loop {
            Self::disable_interrupts();
            Self::halt_once();
        }
    }

    fn read_timestamp() -> u64 {
        cpu::rdtsc()
    }

    fn timer_freq_hz() -> u64 {
        time::tsc_freq_hz()
    }

    fn wall_clock_epoch_secs() -> u64 {
        time::read_wall_clock_secs()
    }

    fn hw_random_u64() -> Option<u64> {
        cpu::hw_random_u64()
    }

    fn set_cpu_local_ptr(ptr: usize) {
        cpu::wrmsr(cpu::MSR_GS_BASE, ptr as u64);
    }

    fn get_cpu_local_ptr() -> usize {
        cpu::rdmsr(cpu::MSR_GS_BASE) as usize
    }

    fn walk_stack(out: &mut [u64]) -> usize {
        cpu::walk_stack(out)
    }

    fn shutdown(exit_code: u32) -> ! {
        // 1. QEMU isa-debug-exit device (`-device isa-debug-exit,iobase=0xf4,iosize=0x04`):
        serial::outb(0xF4, (exit_code & 0x7F) as u8);
        // 2. Real ACPI FADT PM1a_CNT + DSDT `_S5_` power-off (`SLP_EN = 1<<13 | SLP_TYPa<<10`).
        let (pm1a, typa) = crate::acpi::s5_poweroff_params();
        if pm1a != 0 {
            cpu::outw(pm1a, (1u16 << 13) | (((typa & 7) as u16) << 10));
        }
        // 3. QEMU Q35 / Bochs ACPI S5 shutdown fallback (`0x604` = SLP_EN | S5).
        cpu::outw(0x604, 0x2000);
        Self::halt_forever()
    }
}
