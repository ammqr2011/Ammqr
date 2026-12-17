// SPDX-License-Identifier: GPL-3.0-only

//! XNU `cpu_data_t`-Modeled Per-CPU Hardware Trap & Scheduler State (`hal/src/percpu.rs`).
//!
//! Eliminates single-CPU BSP globals from Ring-3 (`x86_64`) and EL0 (`AArch64`)
//! transitions so all online SMP cores can execute independent user & kernel
//! threads simultaneously with zero cross-core lock contention or false sharing.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::cpu_local::{MAX_CPUS, current_cpu_id};

pub const PER_CPU_TRAP_STACK_SIZE: usize = 16384;

/// Fixed-layout per-CPU trap & execution block (`#[repr(C, align(64))]`).
///
/// Assembly offsets (MUST stay pinned!):
/// - `0x00`: `kernel_rsp` (saved Ring-0 / EL1 SP while in Ring-3 / EL0)
/// - `0x08`: `active_regs_ptr` (`*mut UserRegs` for this CPU)
/// - `0x10`: `scratch_rsp` (`x86_64` syscall entry user RSP scratch)
/// - `0x18`: `scratch_r15` (`x86_64` syscall entry user R15 scratch)
#[repr(C, align(64))]
pub struct PerCpuData {
    pub kernel_rsp: u64,              // 0x00
    pub active_regs_ptr: u64,         // 0x08
    pub scratch_rsp: u64,             // 0x10
    pub scratch_r15: u64,             // 0x18
    pub in_user_mode: AtomicBool,     // 0x20
    pub resched_pending: AtomicBool,  // 0x21
    pub cluster_kind: u8,             // 0x22 (0=Performance, 1=Efficiency)
    pub _pad0: [u8; 5],               // 0x23..0x28
    pub trap_kind: AtomicU64,         // 0x28 (1=Syscall, 2=PF, 3=TimerIrq, 4=Exception)
    pub trap_a: AtomicU64,            // 0x30
    pub trap_b: AtomicU64,            // 0x38
    pub trap_c: AtomicU64,            // 0x40
    pub current_tid: AtomicU64,       // 0x48
    pub syscalls_handled: AtomicU64,  // 0x50
    pub resched_ipis: AtomicU64,      // 0x58
}

impl PerCpuData {
    const fn new() -> Self {
        Self {
            kernel_rsp: 0,
            active_regs_ptr: 0,
            scratch_rsp: 0,
            scratch_r15: 0,
            in_user_mode: AtomicBool::new(false),
            resched_pending: AtomicBool::new(false),
            cluster_kind: 0,
            _pad0: [0; 5],
            trap_kind: AtomicU64::new(0),
            trap_a: AtomicU64::new(0),
            trap_b: AtomicU64::new(0),
            trap_c: AtomicU64::new(0),
            current_tid: AtomicU64::new(0),
            syscalls_handled: AtomicU64::new(0),
            resched_ipis: AtomicU64::new(0),
        }
    }
}

#[repr(C, align(16))]
struct PerCpuTrapStack([u8; PER_CPU_TRAP_STACK_SIZE]);

static mut PER_CPU: [PerCpuData; MAX_CPUS] = [const { PerCpuData::new() }; MAX_CPUS];
static mut PER_CPU_TRAP_STACKS: [PerCpuTrapStack; MAX_CPUS] =
    [const { PerCpuTrapStack([0; PER_CPU_TRAP_STACK_SIZE]) }; MAX_CPUS];

/// Returns a raw mutable pointer to `PER_CPU[cpu_id]`.
#[inline]
pub(crate) fn ptr_for(cpu_id: usize) -> *mut PerCpuData {
    let idx = cpu_id % MAX_CPUS;
    // SAFETY: Each CPU exclusively mutates its own `PER_CPU[cpu_id]` slot.
    unsafe { core::ptr::addr_of_mut!(PER_CPU[idx]) }
}

/// Returns a shared reference to the current CPU's `PerCpuData`.
#[inline]
pub fn current() -> &'static PerCpuData {
    let idx = current_cpu_id() % MAX_CPUS;
    // SAFETY: `PER_CPU` has static lifetime and atomic fields are sync-safe across cores.
    unsafe { &*core::ptr::addr_of!(PER_CPU[idx]) }
}

/// Returns the 16-byte aligned top address of `cpu_id`'s dedicated Ring-0 trap stack.
#[inline]
pub fn trap_stack_top(cpu_id: usize) -> u64 {
    let idx = cpu_id % MAX_CPUS;
    // SAFETY: Computes the address of the statically allocated per-CPU trap stack.
    let base = unsafe { core::ptr::addr_of!(PER_CPU_TRAP_STACKS[idx]) as u64 };
    (base + PER_CPU_TRAP_STACK_SIZE as u64) & !0xFu64
}

/// Marks a reschedule pending on `cpu_id` (called from timer IRQ or Reschedule IPI).
#[inline]
pub fn mark_resched(cpu_id: usize) {
    let idx = cpu_id % MAX_CPUS;
    // SAFETY: Atomic write to static slot.
    unsafe {
        (*core::ptr::addr_of!(PER_CPU[idx]))
            .resched_pending
            .store(true, Ordering::Release);
    }
}

/// Consumes and clears the reschedule flag on the current CPU.
#[inline]
pub fn take_resched() -> bool {
    current().resched_pending.swap(false, Ordering::AcqRel)
}

/// Records reception of a Reschedule IPI on the current CPU.
#[inline]
pub fn on_resched_ipi() {
    let slot = current();
    slot.resched_ipis.fetch_add(1, Ordering::Relaxed);
    slot.resched_pending.store(true, Ordering::Release);
}

/// Total Reschedule IPIs received across all online CPUs.
pub fn total_resched_ipis() -> u64 {
    let mut sum = 0u64;
    for i in 0..MAX_CPUS {
        // SAFETY: Atomic read from static slot.
        let n = unsafe { (*core::ptr::addr_of!(PER_CPU[i])).resched_ipis.load(Ordering::Acquire) };
        sum = sum.saturating_add(n);
    }
    sum
}

/// Sets the active thread ID recorded in the current CPU's per-CPU block.
#[inline]
pub fn set_current_tid(tid: u64) {
    current().current_tid.store(tid, Ordering::Release);
}

/// Reads the active thread ID recorded in the current CPU's per-CPU block.
#[inline]
pub fn current_tid() -> u64 {
    current().current_tid.load(Ordering::Acquire)
}
