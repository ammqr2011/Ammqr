// SPDX-License-Identifier: GPL-3.0-only

//! Real x86_64 Local APIC, I/O APIC, Legacy 8259 PIC Masking, Calibrated
//! Preemption Timer (Vector 32), and Cross-Core IPI (Vector 240).

use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use super::serial::outb;

const IA32_APIC_BASE_MSR: u32 = 0x1B;
const LAPIC_ID: usize = 0x020;
const LAPIC_TPR: usize = 0x080;
const LAPIC_EOI: usize = 0x0B0;
const LAPIC_SVR: usize = 0x0F0;
const LAPIC_ICR_LO: usize = 0x300;
const LAPIC_ICR_HI: usize = 0x310;
const LAPIC_LVT_TIMER: usize = 0x320;
const LAPIC_TIMER_INIT: usize = 0x380;
const LAPIC_TIMER_CURR: usize = 0x390;
const LAPIC_TIMER_DIV: usize = 0x3E0;

pub const VEC_TIMER: u8 = 32;
pub const VEC_KBD: u8 = 33;
pub const VEC_MOUSE: u8 = 44;
pub const VEC_IPI_SHOOTDOWN: u8 = 240;
pub const VEC_IPI_RESCHED: u8 = 241;
pub const VEC_SPURIOUS: u8 = 255;

static LAPIC_VIRT: AtomicU64 = AtomicU64::new(0);
static IOAPIC_VIRT: AtomicU64 = AtomicU64::new(0);
static X2APIC_ACTIVE: AtomicBool = AtomicBool::new(false);
static TIMER_TICKS: AtomicU64 = AtomicU64::new(0);
static IPI_RECEIVED: AtomicU64 = AtomicU64::new(0);

#[inline]
fn lapic_read(reg: usize) -> u32 {
    if X2APIC_ACTIVE.load(Ordering::Acquire) {
        return super::cpu::rdmsr(0x800 + ((reg as u32) >> 4)) as u32;
    }
    let base = LAPIC_VIRT.load(Ordering::Acquire);
    if base == 0 {
        return 0;
    }
    // SAFETY: `LAPIC_VIRT` points to HHDM-mapped Local APIC MMIO registers.
    unsafe { ptr::read_volatile((base as usize + reg) as *const u32) }
}

#[inline]
fn lapic_write(reg: usize, val: u32) {
    if X2APIC_ACTIVE.load(Ordering::Acquire) {
        super::cpu::wrmsr(0x800 + ((reg as u32) >> 4), val as u64);
        return;
    }
    let base = LAPIC_VIRT.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    // SAFETY: `LAPIC_VIRT` points to HHDM-mapped Local APIC MMIO registers.
    unsafe { ptr::write_volatile((base as usize + reg) as *mut u32, val) }
}

/// Masks legacy 8259 PIC completely so all IRQs route cleanly through APIC.
fn mask_legacy_pic() {
    outb(0x20, 0x11);
    outb(0xA0, 0x11);
    outb(0x21, 0x20);
    outb(0xA1, 0x28);
    outb(0x21, 0x04);
    outb(0xA1, 0x02);
    outb(0x21, 0x01);
    outb(0xA1, 0x01);
    outb(0x21, 0xFF);
    outb(0xA1, 0xFF);
}

fn ioapic_write(reg: u32, val: u32) {
    let base = IOAPIC_VIRT.load(Ordering::Acquire);
    if base == 0 {
        return;
    }
    // SAFETY: I/O APIC MMIO IOREGSEL (0x00) and IOWIN (0x10) mapped via HHDM.
    unsafe {
        ptr::write_volatile(base as *mut u32, reg);
        ptr::write_volatile((base as usize + 0x10) as *mut u32, val);
    }
}

/// Routes a legacy ISA/GSI line through the I/O APIC to the given IDT vector.
pub fn route_ioapic_irq(gsi: u8, vector: u8, dest_apic_id: u8) {
    let lo_reg = 0x10 + (gsi as u32) * 2;
    let hi_reg = lo_reg + 1;
    ioapic_write(hi_reg, (dest_apic_id as u32) << 24);
    ioapic_write(lo_reg, vector as u32); // Edge-triggered, active-high, unmasked
}

/// Initializes Local APIC, I/O APIC, and arms the periodic preemption timer (~200 Hz).
pub fn init(hhdm: u64, lapic_phys: u64, ioapic_phys: u64) {
    mask_legacy_pic();

    // Ensure LAPIC global enable bit (bit 11) is set while respecting UEFI-enabled x2APIC (bit 10).
    let apic_msr = super::cpu::rdmsr(IA32_APIC_BASE_MSR);
    let x2apic = (apic_msr & (1 << 10)) != 0;
    X2APIC_ACTIVE.store(x2apic, Ordering::Release);
    let phys = if (apic_msr & 0xFFFF_F000) != 0 {
        apic_msr & 0xFFFF_F000
    } else {
        lapic_phys
    };
    super::cpu::wrmsr(IA32_APIC_BASE_MSR, apic_msr | (1 << 11));

    let lapic_va = crate::mm::ensure_hhdm_mapped(phys, 4096, true)
        .unwrap_or_else(|| hhdm.wrapping_add(phys) as usize) as u64;
    let ioapic_va = crate::mm::ensure_hhdm_mapped(ioapic_phys, 4096, true)
        .unwrap_or_else(|| hhdm.wrapping_add(ioapic_phys) as usize) as u64;
    LAPIC_VIRT.store(lapic_va, Ordering::Release);
    IOAPIC_VIRT.store(ioapic_va, Ordering::Release);

    // Clear Task Priority Register so all interrupt classes are accepted, then enable SVR.
    lapic_write(LAPIC_TPR, 0);
    lapic_write(LAPIC_SVR, (VEC_SPURIOUS as u32) | 0x100);

    // Calibrate LAPIC timer briefly against TSC (~5 ms window) with divide-by-16.
    lapic_write(LAPIC_TIMER_DIV, 0x3); // Divide by 16
    lapic_write(LAPIC_LVT_TIMER, (1 << 16) | (VEC_TIMER as u32)); // Masked one-shot
    lapic_write(LAPIC_TIMER_INIT, 0xFFFF_FFFF);

    let tsc_hz = super::time::tsc_freq_hz().max(1_000_000_000);
    let wait_tsc = tsc_hz / 200; // 5 ms
    let t0 = super::cpu::rdtsc();
    while super::cpu::rdtsc().wrapping_sub(t0) < wait_tsc {
        core::hint::spin_loop();
    }
    let elapsed_lapic = 0xFFFF_FFFFu32.saturating_sub(lapic_read(LAPIC_TIMER_CURR));
    // Target ~200 Hz (5 ms tick) with safe floor/ceiling for QEMU TCG & KVM.
    let init_cnt = elapsed_lapic.clamp(25_000, 50_000_000);

    // Periodic mode (bit 17) on Vector 32
    lapic_write(LAPIC_TIMER_DIV, 0x3);
    lapic_write(LAPIC_LVT_TIMER, (1 << 17) | (VEC_TIMER as u32));
    lapic_write(LAPIC_TIMER_INIT, init_cnt);

    let bsp_id = current_lapic_id();
    route_ioapic_irq(1, VEC_KBD, bsp_id);
    route_ioapic_irq(12, VEC_MOUSE, bsp_id);
}

/// Initializes LAPIC software enable on secondary AP cores.
pub fn init_ap() {
    let apic_msr = super::cpu::rdmsr(IA32_APIC_BASE_MSR);
    super::cpu::wrmsr(IA32_APIC_BASE_MSR, apic_msr | (1 << 11));
    lapic_write(LAPIC_TPR, 0);
    lapic_write(LAPIC_SVR, (VEC_SPURIOUS as u32) | 0x100);
}

#[inline]
pub fn current_lapic_id() -> u8 {
    let raw = lapic_read(LAPIC_ID);
    if X2APIC_ACTIVE.load(Ordering::Acquire) {
        raw as u8
    } else {
        (raw >> 24) as u8
    }
}

#[inline]
pub fn eoi() {
    lapic_write(LAPIC_EOI, 0);
}

pub fn on_timer_irq() {
    TIMER_TICKS.fetch_add(1, Ordering::Relaxed);
    crate::signal_timer_resched();
    eoi();
}

pub fn on_ipi_shootdown() {
    // Reload CR3 to flush non-global TLB entries on this core.
    // SAFETY: Reading and writing CR3 with its current value performs a safe TLB flush.
    unsafe {
        let cr3: u64;
        core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack, preserves_flags));
        core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nomem, nostack, preserves_flags));
    }
    IPI_RECEIVED.fetch_add(1, Ordering::Relaxed);
    eoi();
}

pub fn on_ipi_resched() {
    crate::percpu::on_resched_ipi();
    crate::signal_timer_resched();
    eoi();
}

/// Broadcasts a fixed-delivery IPI to all other online cores (TLB shootdown or Reschedule).
pub fn send_ipi_all_excluding_self(vector: u8) {
    if X2APIC_ACTIVE.load(Ordering::Acquire) {
        // x2APIC ICR is a single 64-bit MSR at 0x830.
        super::cpu::wrmsr(0x830, (0b11u64 << 18) | (1u64 << 14) | (vector as u64));
        return;
    }
    lapic_write(LAPIC_ICR_HI, 0);
    // Shorthand = 0b11 (All Excluding Self), Level=Assert (1<<14), Fixed delivery
    lapic_write(LAPIC_ICR_LO, (0b11 << 18) | (1 << 14) | (vector as u32));
}

/// Sends a directed fixed-delivery IPI to a specific target LAPIC ID (e.g. `VEC_IPI_RESCHED`).
pub fn send_ipi_to(target_lapic_id: u8, vector: u8) {
    if X2APIC_ACTIVE.load(Ordering::Acquire) {
        let icr = ((target_lapic_id as u64) << 32) | (1u64 << 14) | (vector as u64);
        super::cpu::wrmsr(0x830, icr);
        return;
    }
    lapic_write(LAPIC_ICR_HI, (target_lapic_id as u32) << 24);
    lapic_write(LAPIC_ICR_LO, (1 << 14) | (vector as u32));
}

pub fn timer_ticks() -> u64 {
    TIMER_TICKS.load(Ordering::Relaxed)
}

pub fn ipi_received_count() -> u64 {
    IPI_RECEIVED.load(Ordering::Relaxed)
}
