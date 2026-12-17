// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! M1 (Phase 15) Safe Hardware Platform Subsystem (`#![forbid(unsafe_code)]`):
//! Real PCIe ECAM + Legacy Config + VirtIO-MMIO Enumeration, ACPI / ARM64 DTB
//! Discovery, Real LAPIC / GIC Hardware Timer IRQs, Real Multi-Core SMP AP
//! Wakeup + Cross-Core TLB Shootdown IPI, and Real Naked-Assembly Context Switch.

use alloc::format;
use alloc::string::String;

use ammqr_abi::LogLevel;
use ammqr_hal::boot::BootInfo;
use ammqr_hal::{PlatformInfo, context, pci, smp};

use crate::{diag, time};

/// Generates live `/proc/pci` hardware device table for ShellX & X-Ray.
pub fn format_proc_pci() -> String {
    let mut out = String::from("BUS:DEV.FN  VID:DID   IRQ  CLASS               MMIO_BASE\n");
    for d in pci::devices() {
        out.push_str(&format!(
            "{:02x}:{:02x}.{:<4x} {:04x}:{:04x} {:3}  {:<19} {:#010x}\n",
            d.bus,
            d.device,
            d.function,
            d.vendor_id,
            d.device_id,
            d.irq_line,
            d.class_name(),
            d.mmio_base
        ));
    }
    out
}

pub fn init_and_verify_m1(boot: &BootInfo) -> PlatformInfo {
    let plat = ammqr_hal::init_hardware_platform(boot);
    let _ = ammqr_hal::iommu::probe_from_acpi(&plat.acpi);

    // 1. Verify real hardware enumeration discovered at least 1 real PCIe/VirtIO device!
    diag::assert::kassert(
        plat.pci_device_count >= 1,
        "M1: PCIe/VirtIO bus scan discovered 0 devices",
    );
    let pci_table = format_proc_pci();
    diag::assert::kassert(
        pci_table.contains("BUS:DEV.FN") && pci_table.lines().count() >= 2,
        "M1: /proc/pci table empty",
    );

    // 2. Verify real hardware preemption timer IRQs fire on BOTH x86_64 (LAPIC) & AArch64 (GIC+CNTV)!
    let ticks_before = ammqr_hal::irq_timer_ticks();
    ammqr_hal::enable_interrupts();
    let deadline_ns = time::monotonic_ns().saturating_add(400_000_000); // 400 ms ceiling
    while ammqr_hal::irq_timer_ticks() < ticks_before + 3 {
        if time::monotonic_ns() >= deadline_ns {
            break;
        }
        core::hint::spin_loop();
    }
    let ticks_after = ammqr_hal::irq_timer_ticks();
    let fired = ticks_after.saturating_sub(ticks_before);
    diag::assert::kassert(
        fired >= 3,
        "M1: Real hardware timer IRQs failed to fire (APIC/GIC)",
    );

    // 3. Verify real multi-core SMP AP wake-up & cross-core TLB shootdown IPI!
    let ipi_acks = smp::send_tlb_shootdown_ipi();
    if plat.total_cpus > 1 {
        diag::assert::kassert(
            plat.online_cpus >= 2,
            "M1: Secondary SMP AP core failed to come online",
        );
        diag::assert::kassert(
            ipi_acks >= 1,
            "M1: Cross-core TLB shootdown IPI received 0 ACKs",
        );
    }

    // 4. Verify real naked-assembly dual-arch context switching between live stacks!
    ammqr_hal::disable_interrupts();
    let pings = context::run_context_switch_self_test();
    diag::assert::kassert(
        pings == 3,
        "M1: Real dual-arch switch_context ping-pong failed",
    );
    ammqr_hal::enable_interrupts();

    let fw_tag = if plat.acpi.valid {
        format!(
            "ACPI(rev={} cpus={} pm1a={:#x})",
            plat.acpi.revision, plat.acpi.cpu_count, plat.acpi.pm1a_cnt_port
        )
    } else if plat.dtb.valid {
        format!(
            "DTB(model={} cpus={} psci={})",
            plat.dtb.model_str(),
            plat.dtb.cpu_count,
            plat.dtb.has_psci
        )
    } else {
        String::from("FW(fallback)")
    };

    diag::logger::log(
        LogLevel::Info,
        "HW-M1",
        format_args!(
            "{} PCIe/VirtIO={} IRQ(ver={} timer_irqs={}) SMP(online={}/{} ipi_acks={}) CtxSwitch(pings={})",
            fw_tag,
            plat.pci_device_count,
            plat.irq_controller_ver,
            fired,
            plat.online_cpus,
            plat.total_cpus,
            ipi_acks,
            pings
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE15",
        format_args!("AMMQR_V2_PHASE15_HW_SMP_IRQ_OK"),
    );

    plat
}
