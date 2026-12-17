// SPDX-License-Identifier: GPL-3.0-only

//! Real AArch64 GICv2/v3 Interrupt Controller, ARM Generic Virtual Timer
//! (`CNTV_TVAL_EL0` PPI 27) Preemption Tick, and Cross-Core SGI IPI Support.

use core::arch::asm;
use core::ptr;
use core::sync::atomic::{AtomicU64, AtomicU8, Ordering};

const QEMU_VIRT_GICD_PHYS: u64 = 0x0800_0000;
const QEMU_VIRT_GICC_PHYS: u64 = 0x0801_0000;

const GICD_CTLR: usize = 0x000;
const GICD_IGROUPR0: usize = 0x080;
const GICD_ISENABLER0: usize = 0x100;
const GICD_ICENABLER0: usize = 0x180;
const GICD_ICPENDR0: usize = 0x280;
const GICD_IPRIORITYR: usize = 0x400;
const GICD_SGIR: usize = 0xF00;

const GICC_CTLR: usize = 0x000;
const GICC_PMR: usize = 0x004;
const GICC_BPR: usize = 0x008;
const GICC_IAR: usize = 0x00C;
const GICC_EOIR: usize = 0x010;
const GICC_AIAR: usize = 0x020;
const GICC_AEOIR: usize = 0x024;

pub const IRQ_SGI_SHOOTDOWN: u32 = 0;
pub const IRQ_SGI_RESCHED: u32 = 1;
pub const IRQ_VIRT_TIMER: u32 = 27;

static GIC_VERSION: AtomicU8 = AtomicU8::new(0);
static GICD_VIRT: AtomicU64 = AtomicU64::new(0);
static GICC_VIRT: AtomicU64 = AtomicU64::new(0);
static TIMER_RELOAD: AtomicU64 = AtomicU64::new(312_500); // ~5 ms at 62.5 MHz
static TIMER_TICKS: AtomicU64 = AtomicU64::new(0);
static IPI_RECEIVED: AtomicU64 = AtomicU64::new(0);

#[inline]
fn gicd_write(off: usize, val: u32) {
    let base = GICD_VIRT.load(Ordering::Acquire);
    if base != 0 {
        // SAFETY: `GICD_VIRT` is mapped Device-nGnRnE MMIO on QEMU `virt`.
        unsafe { ptr::write_volatile((base as usize + off) as *mut u32, val) };
    }
}

#[inline]
fn gicc_read(off: usize) -> u32 {
    let base = GICC_VIRT.load(Ordering::Acquire);
    if base == 0 {
        return 1023;
    }
    // SAFETY: `GICC_VIRT` is mapped Device-nGnRnE MMIO on QEMU `virt`.
    unsafe { ptr::read_volatile((base as usize + off) as *const u32) }
}

#[inline]
fn gicc_write(off: usize, val: u32) {
    let base = GICC_VIRT.load(Ordering::Acquire);
    if base != 0 {
        // SAFETY: `GICC_VIRT` is mapped Device-nGnRnE MMIO on QEMU `virt`.
        unsafe { ptr::write_volatile((base as usize + off) as *mut u32, val) };
    }
}

pub fn early_init(hhdm_offset: u64, dtb_ptr: Option<usize>) {
    let dtb = crate::dtb::parse(dtb_ptr);
    let gicd_phys = dtb.gicd_base.unwrap_or(QEMU_VIRT_GICD_PHYS);
    let gicc_phys = dtb.gicc_base.unwrap_or(QEMU_VIRT_GICC_PHYS);
    let gicd = hhdm_offset.wrapping_add(gicd_phys);
    let gicc = hhdm_offset.wrapping_add(gicc_phys);
    GICD_VIRT.store(gicd, Ordering::Release);
    GICC_VIRT.store(gicc, Ordering::Release);

    let pidr2_v2 = (gicd as usize + 0xFE8) as *const u32;
    // SAFETY: Reading GICD_PIDR2 identification register in mapped GIC MMIO.
    let arch_rev = unsafe { (ptr::read_volatile(pidr2_v2) >> 4) & 0xF };
    let ver = if arch_rev == 2 { 2 } else { 3 };
    GIC_VERSION.store(ver, Ordering::Release);

    let freq = super::time::timer_freq_hz().max(1_000_000);
    TIMER_RELOAD.store((freq / 200).max(50_000), Ordering::Release);

    // Mask & clear any leftover UEFI/EDK2 pending interrupts before enabling our own.
    if ver == 2 {
        gicd_write(GICD_CTLR, 0);
        for reg in 0..8usize {
            gicd_write(GICD_ICENABLER0 + reg * 4, 0xFFFF_FFFF);
            gicd_write(GICD_ICPENDR0 + reg * 4, 0xFFFF_FFFF);
            gicd_write(GICD_IGROUPR0 + reg * 4, 0);
        }
        // Set uniform priority 0x80 for SGIs and PPIs (0..31)
        for reg in 0..8usize {
            gicd_write(GICD_IPRIORITYR + reg * 4, 0x8080_8080);
        }
        // Enable SGI 0 (TLB shootdown), SGI 1 (Reschedule), and PPI 27 (ARM Virtual Timer)
        gicd_write(
            GICD_ISENABLER0,
            (1 << IRQ_SGI_SHOOTDOWN) | (1 << IRQ_SGI_RESCHED) | (1 << IRQ_VIRT_TIMER),
        );
        gicd_write(GICD_CTLR, 0x3); // Enable Group 0 + Group 1

        gicc_write(GICC_BPR, 0);
        gicc_write(GICC_PMR, 0xFF);
        gicc_write(GICC_CTLR, 0x3);
    } else {
        // GICv3 Distributor + System Register CPU Interface (ICC_*_EL1)
        gicd_write(GICD_CTLR, 0x37); // ARE_S | ARE_NS | EnableGrp1NS | EnableGrp1S | EnableGrp0
        init_gicv3_cpu_iface();
    }

    // Arm Virtual Timer cleanly
    arm_virtual_timer();
}

/// Enables GICv3 system-register CPU interface on the current core (`ICC_SRE/PMR/BPR1/IGRPEN1_EL1`).
fn init_gicv3_cpu_iface() {
    // SAFETY: Standard GICv3 EL1 CPU interface system register initialization.
    unsafe {
        let mut sre: u64;
        asm!("mrs {}, s3_0_c12_c12_5", out(reg) sre, options(nomem, nostack, preserves_flags));
        sre |= 1; // ICC_SRE_EL1.SRE = 1
        asm!(
            "msr s3_0_c12_c12_5, {sre}",
            "isb",
            "msr s3_0_c4_c6_0, {pmr}",     // ICC_PMR_EL1 = 0xFF
            "msr s3_0_c12_c12_3, xzr",     // ICC_BPR1_EL1 = 0
            "mov x9, #1",
            "msr s3_0_c12_c12_7, x9",      // ICC_IGRPEN1_EL1 = 1
            "isb",
            sre = in(reg) sre,
            pmr = in(reg) 0xFFu64,
            out("x9") _,
            options(nomem, nostack),
        );
    }
}

/// Initializes banked GICv2/v3 CPU interface & SGI 0 enable on secondary AP cores.
pub fn init_ap() {
    if version() == 2 {
        gicd_write(GICD_ICENABLER0, 0xFFFF_FFFF);
        gicd_write(GICD_IGROUPR0, 0);
        gicd_write(GICD_IPRIORITYR, 0x8080_8080);
        gicd_write(GICD_ISENABLER0, (1 << IRQ_SGI_SHOOTDOWN) | (1 << IRQ_SGI_RESCHED));
        gicc_write(GICC_BPR, 0);
        gicc_write(GICC_PMR, 0xFF);
        gicc_write(GICC_CTLR, 0x3);
    } else {
        init_gicv3_cpu_iface();
    }
}

pub fn arm_virtual_timer() {
    let reload = TIMER_RELOAD.load(Ordering::Acquire);
    // SAFETY: Programming ARM Generic Virtual Timer (`CNTV_TVAL_EL0` / `CNTV_CTL_EL0`) in EL1.
    unsafe {
        asm!(
            "msr cntv_tval_el0, {v}",
            "mov x9, #1",
            "msr cntv_ctl_el0, x9",
            "isb",
            v = in(reg) reload,
            out("x9") _,
            options(nomem, nostack),
        );
    }
}

/// Called from `VBAR_EL1` IRQ vector handler.
pub fn handle_irq() {
    if version() != 2 {
        let iar_v3: u64;
        // SAFETY: Reading GICv3 `ICC_IAR1_EL1` (`s3_0_c12_c12_0`) to acknowledge active IRQ.
        unsafe { asm!("mrs {}, s3_0_c12_c12_0", out(reg) iar_v3, options(nomem, nostack)) };
        let irq_id = (iar_v3 & 0x00FF_FFFF) as u32;
        if irq_id >= 1020 {
            return;
        }
        match irq_id {
            IRQ_VIRT_TIMER => {
                TIMER_TICKS.fetch_add(1, Ordering::Relaxed);
                crate::signal_timer_resched();
                arm_virtual_timer();
            }
            IRQ_SGI_SHOOTDOWN => {
                // SAFETY: Safe EL1 TLB invalidation on receiving shootdown SGI.
                unsafe {
                    asm!("tlbi vmalle1", "dsb ish", "isb", options(nomem, nostack, preserves_flags));
                }
                IPI_RECEIVED.fetch_add(1, Ordering::Relaxed);
            }
            IRQ_SGI_RESCHED => {
                crate::percpu::on_resched_ipi();
                crate::signal_timer_resched();
            }
            _ => {}
        }
        // SAFETY: Writing GICv3 `ICC_EOIR1_EL1` (`s3_0_c12_c12_1`) to signal end-of-interrupt.
        unsafe {
            asm!(
                "msr s3_0_c12_c12_1, {v}",
                "isb",
                v = in(reg) iar_v3,
                options(nomem, nostack),
            );
        }
        return;
    }
    let mut use_aliased = false;
    let mut iar = gicc_read(GICC_IAR);
    let mut irq_id = iar & 0x3FF;
    // GICv2 returns 1022 when a Group 1 IRQ is pending (common under EDK2 UEFI NS-EL1).
    if irq_id == 1022 {
        iar = gicc_read(GICC_AIAR);
        irq_id = iar & 0x3FF;
        use_aliased = true;
    }
    if irq_id >= 1020 {
        return;
    }
    match irq_id {
        IRQ_VIRT_TIMER => {
            TIMER_TICKS.fetch_add(1, Ordering::Relaxed);
            crate::signal_timer_resched();
            arm_virtual_timer();
        }
        IRQ_SGI_SHOOTDOWN => {
            // SAFETY: Safe EL1 TLB invalidation on receiving shootdown SGI.
            unsafe {
                asm!("tlbi vmalle1", "dsb ish", "isb", options(nomem, nostack, preserves_flags));
            }
            IPI_RECEIVED.fetch_add(1, Ordering::Relaxed);
        }
        IRQ_SGI_RESCHED => {
            crate::percpu::on_resched_ipi();
            crate::signal_timer_resched();
        }
        other => {
            let reg = (other as usize / 32) * 4;
            let bit = 1u32 << (other % 32);
            gicd_write(GICD_ICENABLER0 + reg, bit);
        }
    }
    if use_aliased {
        gicc_write(GICC_AEOIR, iar);
    } else {
        gicc_write(GICC_EOIR, iar);
    }
}

/// Sends a specified SGI (`IRQ_SGI_SHOOTDOWN` or `IRQ_SGI_RESCHED`) to all other online CPUs.
pub fn send_sgi_all_excluding_self(sgi_id: u32) {
    let id = sgi_id & 0xF;
    if version() == 2 {
        gicd_write(GICD_SGIR, (0b01 << 24) | id);
    } else {
        let sgi1r: u64 = (1u64 << 40) | ((id as u64) << 24);
        // SAFETY: Standard GICv3 `ICC_SGI1R_EL1` (`s3_0_c12_c11_5`) broadcast SGI.
        unsafe {
            asm!(
                "dsb ishst",
                "msr s3_0_c12_c11_5, {v}",
                "isb",
                v = in(reg) sgi1r,
                options(nomem, nostack),
            );
        }
    }
}

/// Sends a directed Reschedule SGI (`IRQ_SGI_RESCHED`) to a specific target CPU (`0..7` in GICv2).
pub fn send_resched_sgi_to(target_cpu: usize) {
    let id = IRQ_SGI_RESCHED & 0xF;
    if version() == 2 {
        let mask = 1u32 << (target_cpu.min(7));
        gicd_write(GICD_SGIR, (mask << 16) | id);
    } else {
        let aff0 = 1u64 << (target_cpu.min(15));
        let sgi1r: u64 = ((id as u64) << 24) | aff0;
        // SAFETY: Standard GICv3 `ICC_SGI1R_EL1` targeted SGI.
        unsafe {
            asm!(
                "dsb ishst",
                "msr s3_0_c12_c11_5, {v}",
                "isb",
                v = in(reg) sgi1r,
                options(nomem, nostack),
            );
        }
    }
}

/// Sends SGI 0 (TLB shootdown IPI) to all other online CPUs via GICv2 `GICD_SGIR`
/// or GICv3 `ICC_SGI1R_EL1` (`IRM = 1`).
pub fn send_ipi_all_excluding_self() {
    send_sgi_all_excluding_self(IRQ_SGI_SHOOTDOWN);
}

pub fn version() -> u8 {
    GIC_VERSION.load(Ordering::Acquire)
}

pub fn timer_ticks() -> u64 {
    TIMER_TICKS.load(Ordering::Relaxed)
}

pub fn ipi_received_count() -> u64 {
    IPI_RECEIVED.load(Ordering::Relaxed)
}
