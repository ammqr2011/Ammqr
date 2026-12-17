// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real Multi-Core SMP Bring-Up (Limine MP Protocol), Active AP
//! Work-Stealing Execution Pool, and Cross-Core TLB Shootdown IPI Coordination
//! (`x86_64` LAPIC + `AArch64` GICv2 SGI).

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::limine::{MP_REQ, MpInfo};

const MAX_TRACKED_CPUS: usize = 16;

static ONLINE_CPUS: AtomicUsize = AtomicUsize::new(1);
static TOTAL_CPUS: AtomicUsize = AtomicUsize::new(1);
static WORK_PENDING: AtomicU64 = AtomicU64::new(0);
static WORK_COMPLETED: AtomicU64 = AtomicU64::new(0);
static WORK_CHECKSUM: AtomicU64 = AtomicU64::new(0);
static AP_TASKS_BY_CPU: [AtomicU64; MAX_TRACKED_CPUS] = [const { AtomicU64::new(0) }; MAX_TRACKED_CPUS];

pub type ApSchedulerHook = fn(usize) -> bool;

static AP_SCHED_HOOK: AtomicUsize = AtomicUsize::new(0);
static AP_SCHED_TICKS: AtomicU64 = AtomicU64::new(0);

/// Registers a safe kernel scheduler tick function invoked directly on secondary AP cores
/// whenever woken by a Reschedule IPI or pending work!
pub fn register_ap_scheduler_hook(hook: ApSchedulerHook) {
    AP_SCHED_HOOK.store(hook as usize, Ordering::Release);
}

pub fn ap_sched_ticks_total() -> u64 {
    AP_SCHED_TICKS.load(Ordering::Acquire)
}

/// Active lock-free IPI-driven SMP scheduler & work-stealing loop executed by every secondary AP core!
/// Uses `halt_once()` (0% idle CPU) when no work is pending and wakes instantaneously
/// on cross-core Reschedule / Wakeup IPIs.
fn ap_worker_loop(proc_id: usize) -> ! {
    let slot = proc_id.min(MAX_TRACKED_CPUS - 1);
    loop {
        let mut did_work = false;
        // 1. Run real Clutch/Edge SMP scheduler hook on this AP core if registered!
        let hook_raw = AP_SCHED_HOOK.load(Ordering::Acquire);
        if hook_raw != 0 {
            // SAFETY: `AP_SCHED_HOOK` stores a valid `ApSchedulerHook` registered by the safe kernel.
            let hook: ApSchedulerHook = unsafe { core::mem::transmute(hook_raw) };
            if crate::percpu::take_resched() || hook(slot) {
                AP_SCHED_TICKS.fetch_add(1, Ordering::AcqRel);
                did_work = true;
            }
        }
        // 2. Also service direct parallel compute tasks if queued
        let claimed = loop {
            let cur = WORK_PENDING.load(Ordering::Acquire);
            if cur == 0 {
                break false;
            }
            if WORK_PENDING
                .compare_exchange_weak(cur, cur - 1, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                break true;
            }
        };
        if claimed {
            did_work = true;
            let seq = AP_TASKS_BY_CPU[slot].fetch_add(1, Ordering::AcqRel);
            let mut acc = 0x9E37_79B9_7F4A_7C15u64
                ^ ((proc_id as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9))
                ^ (seq.wrapping_mul(0x94D0_49BB_1331_11EB));
            for i in 0..256u64 {
                acc = acc.wrapping_mul(6364136223846793005).wrapping_add(i | 1);
            }
            WORK_CHECKSUM.fetch_add(acc | 1, Ordering::AcqRel);
            WORK_COMPLETED.fetch_add(1, Ordering::Release);
        }
        if !did_work {
            // Sleep at 0% CPU until woken by hardware IPI from BSP or another core!
            crate::halt_once();
        }
    }
}

#[cfg(target_arch = "x86_64")]
extern "C" fn ap_entry(info: *const MpInfo) -> ! {
    // SAFETY: Limine passes a valid `MpInfo` pointer and dedicated AP stack.
    let proc_id = unsafe { (*info).processor_id } as usize;
    crate::arch::x86_64::cpu::load_gdt_ap();
    crate::arch::x86_64::idt::load_on_current_cpu();
    crate::usermode::init_user_mode();
    let _ = crate::arch::x86_64::cpu::enable_hw_security_protections();
    crate::arch::x86_64::cpu::enable_user_sse_fpu();
    let _ = crate::arch::x86_64::cpu::enable_pcid_support();
    crate::arch::x86_64::apic::init_ap();
    crate::set_cpu_local_ptr(0xFFFF_8000_0000_0000usize | proc_id);
    ONLINE_CPUS.fetch_add(1, Ordering::SeqCst);
    crate::enable_interrupts();
    ap_worker_loop(proc_id)
}

#[cfg(target_arch = "aarch64")]
extern "C" fn ap_entry(info: *const MpInfo) -> ! {
    // SAFETY: Limine passes a valid `MpInfo` pointer and dedicated AP stack.
    let proc_id = unsafe { (*info).processor_id } as usize;
    crate::arch::aarch64::cpu::init_vectors();
    crate::usermode::init_user_mode();
    let _ = crate::arch::aarch64::cpu::enable_asid_support();
    crate::arch::aarch64::gic::init_ap();
    crate::set_cpu_local_ptr(0xFFFF_8000_0000_0000usize | proc_id);
    ONLINE_CPUS.fetch_add(1, Ordering::SeqCst);
    crate::enable_interrupts();
    ap_worker_loop(proc_id)
}

/// Wakes all secondary Application Processors (`APs`) discovered by Limine MP.
/// Returns `(online_cpus, total_cpus)`.
pub fn bring_up_aps() -> (usize, usize) {
    let Some(mp) = MP_REQ.response() else {
        TOTAL_CPUS.store(1, Ordering::Release);
        ONLINE_CPUS.store(1, Ordering::Release);
        return (1, 1);
    };

    let count = (mp.cpu_count as usize).clamp(1, 64);
    TOTAL_CPUS.store(count, Ordering::Release);
    ONLINE_CPUS.store(1, Ordering::Release); // BSP is already online

    if count == 1 || mp.cpus.is_null() {
        return (1, 1);
    }

    let entry_addr = ap_entry as *const () as usize as u64;

    for i in 0..count {
        // SAFETY: `i < mp.cpu_count` within Limine's valid `cpus` pointer table.
        let cpu_ptr = unsafe { *mp.cpus.add(i) };
        if cpu_ptr.is_null() {
            continue;
        }
        // SAFETY: Valid `MpInfo` struct owned by Limine.
        let info = unsafe { &*cpu_ptr };
        #[cfg(target_arch = "x86_64")]
        let is_bsp = info.lapic_id == mp.bsp_lapic_id;
        #[cfg(target_arch = "aarch64")]
        let is_bsp = info.mpidr == mp.bsp_mpidr;

        if !is_bsp {
            info.goto_address.store(entry_addr, Ordering::SeqCst);
        }
    }

    let freq = crate::timer_freq_hz().max(1_000_000);
    let timeout_ticks = freq / 6;
    let start = crate::read_timestamp();
    while ONLINE_CPUS.load(Ordering::SeqCst) < count {
        if crate::read_timestamp().wrapping_sub(start) > timeout_ticks {
            break;
        }
        core::hint::spin_loop();
    }

    (ONLINE_CPUS.load(Ordering::SeqCst), count)
}

#[inline]
fn broadcast_ap_wakeup_ipi() {
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86_64::apic::send_ipi_all_excluding_self(
        crate::arch::x86_64::apic::VEC_IPI_SHOOTDOWN,
    );
    #[cfg(target_arch = "aarch64")]
    crate::arch::aarch64::gic::send_ipi_all_excluding_self();
}

/// Dispatches `task_count` parallel jobs onto online secondary AP cores using
/// real cross-core wakeup IPIs and waits up to 1s for completion.
/// Returns `(completed_now, total_ap_tasks_executed)`.
pub fn dispatch_ap_work(task_count: u64) -> (u64, u64) {
    if ONLINE_CPUS.load(Ordering::Acquire) <= 1 || task_count == 0 {
        return (0, ap_tasks_executed_total());
    }
    let before = WORK_COMPLETED.load(Ordering::Acquire);
    let target = before.saturating_add(task_count);
    WORK_PENDING.fetch_add(task_count, Ordering::SeqCst);
    broadcast_ap_wakeup_ipi();

    let freq = crate::timer_freq_hz().max(1_000_000);
    let timeout = freq; // 1.0 s ceiling for QEMU TCG
    let nudge_step = (freq / 50).max(10_000); // Re-kick AP every 20 ms to prevent lost wakeup
    let t0 = crate::read_timestamp();
    let mut last_nudge = t0;
    while WORK_COMPLETED.load(Ordering::Acquire) < target {
        let now = crate::read_timestamp();
        if now.wrapping_sub(t0) > timeout {
            break;
        }
        if now.wrapping_sub(last_nudge) >= nudge_step {
            broadcast_ap_wakeup_ipi();
            last_nudge = now;
        }
        core::hint::spin_loop();
    }
    let after = WORK_COMPLETED.load(Ordering::Acquire);
    (after.saturating_sub(before), ap_tasks_executed_total())
}

pub fn ap_tasks_executed_total() -> u64 {
    let mut sum = 0u64;
    for slot in &AP_TASKS_BY_CPU {
        sum = sum.saturating_add(slot.load(Ordering::Acquire));
    }
    sum
}

pub fn ap_work_checksum() -> u64 {
    WORK_CHECKSUM.load(Ordering::Acquire)
}

/// Broadcasts a real hardware Reschedule IPI to all other online cores (`VEC_IPI_RESCHED` / GIC SGI 1)
/// and returns total Reschedule IPIs acknowledged across the system.
pub fn send_resched_ipi_all() -> u64 {
    if ONLINE_CPUS.load(Ordering::Acquire) <= 1 {
        return 0;
    }
    let before = crate::percpu::total_resched_ipis();
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86_64::apic::send_ipi_all_excluding_self(
        crate::arch::x86_64::apic::VEC_IPI_RESCHED,
    );
    #[cfg(target_arch = "aarch64")]
    crate::arch::aarch64::gic::send_sgi_all_excluding_self(
        crate::arch::aarch64::gic::IRQ_SGI_RESCHED,
    );

    let freq = crate::timer_freq_hz().max(1_000_000);
    let timeout = freq / 10; // 100 ms
    let t0 = crate::read_timestamp();
    while crate::percpu::total_resched_ipis() == before {
        if crate::read_timestamp().wrapping_sub(t0) > timeout {
            break;
        }
        core::hint::spin_loop();
    }
    crate::percpu::total_resched_ipis()
}

/// Sends a directed hardware Reschedule IPI to one specific online CPU core.
pub fn send_resched_ipi_to(target_cpu: usize) {
    if ONLINE_CPUS.load(Ordering::Acquire) <= 1 {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86_64::apic::send_ipi_to(
        target_cpu as u8,
        crate::arch::x86_64::apic::VEC_IPI_RESCHED,
    );
    #[cfg(target_arch = "aarch64")]
    crate::arch::aarch64::gic::send_resched_sgi_to(target_cpu);
}

/// Broadcasts a real cross-core TLB shootdown IPI and returns total acks received.
pub fn send_tlb_shootdown_ipi() -> u64 {
    if ONLINE_CPUS.load(Ordering::Acquire) <= 1 {
        return 0;
    }
    let before = ipi_ack_count();
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86_64::apic::send_ipi_all_excluding_self(
        crate::arch::x86_64::apic::VEC_IPI_SHOOTDOWN,
    );
    #[cfg(target_arch = "aarch64")]
    crate::arch::aarch64::gic::send_ipi_all_excluding_self();

    let freq = crate::timer_freq_hz().max(1_000_000);
    let timeout = freq / 20; // 50 ms
    let t0 = crate::read_timestamp();
    while ipi_ack_count() == before {
        if crate::read_timestamp().wrapping_sub(t0) > timeout {
            break;
        }
        core::hint::spin_loop();
    }
    ipi_ack_count()
}

pub fn online_cpus() -> usize {
    ONLINE_CPUS.load(Ordering::Acquire)
}

pub fn total_cpus() -> usize {
    TOTAL_CPUS.load(Ordering::Acquire)
}

pub fn ipi_ack_count() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::x86_64::apic::ipi_received_count()
    }
    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::aarch64::gic::ipi_received_count()
    }
}
