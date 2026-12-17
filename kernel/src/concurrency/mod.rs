// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Kernel Concurrency Architecture (`#![forbid(unsafe_code)]`):
//! - Per-CPU interrupt & preemption nesting counters
//! - 8-level Lock Hierarchy + live `Lockdep` deadlock / inversion detection
//! - Interrupt-safe `OrderedLock<T>` (zero `unsafe` — backed by `hal::sync::IrqLock`)
//! - Read-Mostly `RcuDomain` grace-period epoch tracker
//! - Lock-free `SpscRingU64` IRQ-to-thread event channel

use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use ammqr_core::lockdep::{LockClass, LockViolation, LockdepTracker};
use ammqr_hal::cpu_local::{CpuLocalU64, MAX_CPUS};
use ammqr_hal::sync::{IrqLock, IrqLockGuard};

pub use ammqr_core::ring::SpscRingU64;

/// True per-CPU (cache-line-isolated) IRQ nesting & preemption counters (`hal/src/cpu_local.rs`).
static IRQ_NESTING: CpuLocalU64 = CpuLocalU64::new_zero();
static PREEMPT_COUNT: CpuLocalU64 = CpuLocalU64::new_zero();
/// Per-CPU Lockdep trackers so BSP and AP cores never contend or trip false
/// cross-core hierarchy inversions while running SMP schedulers concurrently.
static LOCKDEP: [IrqLock<LockdepTracker>; MAX_CPUS] =
    [const { IrqLock::new(LockdepTracker::new()) }; MAX_CPUS];

#[inline]
fn lockdep_slot() -> usize {
    ammqr_hal::cpu_local::current_cpu_id() % MAX_CPUS
}

/// Returns `true` while executing inside an interrupt/exception handler on THIS CPU core.
#[inline]
pub fn in_interrupt() -> bool {
    IRQ_NESTING.load() > 0
}

/// Returns `true` when preemption is disabled or inside an IRQ on THIS CPU core.
#[inline]
pub fn in_atomic() -> bool {
    in_interrupt() || PREEMPT_COUNT.load() > 0
}

pub struct PreemptGuard;

impl PreemptGuard {
    pub fn disable() -> Self {
        PREEMPT_COUNT.fetch_add(1);
        Self
    }
}

impl Drop for PreemptGuard {
    fn drop(&mut self) {
        let cur = PREEMPT_COUNT.load();
        PREEMPT_COUNT.store(cur.saturating_sub(1));
    }
}

pub struct IrqContextGuard;

impl IrqContextGuard {
    pub fn enter() -> Self {
        IRQ_NESTING.fetch_add(1);
        Self
    }
}

impl Drop for IrqContextGuard {
    fn drop(&mut self) {
        let cur = IRQ_NESTING.load();
        IRQ_NESTING.store(cur.saturating_sub(1));
    }
}

/// Lockdep-validated interrupt-safe spinlock enforcing the global 8-level
/// kernel lock hierarchy (`Service < Device < Vfs < Object < Vmm < Pmm < Scheduler < ArchIrq`).
pub struct OrderedLock<T> {
    class: LockClass,
    inner: IrqLock<T>,
}

impl<T> OrderedLock<T> {
    pub const fn new(class: LockClass, value: T) -> Self {
        Self {
            class,
            inner: IrqLock::new(value),
        }
    }

    /// Acquires the lock after validating lock-hierarchy rules with `Lockdep`.
    pub fn lock(&self) -> Result<OrderedLockGuard<'_, T>, LockViolation> {
        let cpu_idx = lockdep_slot();
        LOCKDEP[cpu_idx]
            .lock()
            .on_acquire(self.class, in_interrupt(), false)?;
        let guard = self.inner.lock();
        Ok(OrderedLockGuard {
            class: self.class,
            cpu_idx,
            guard,
        })
    }

    /// Acquires the lock, panicking immediately if `Lockdep` detects a deadlock
    /// hazard (lock hierarchy inversion).
    pub fn lock_checked(&self) -> OrderedLockGuard<'_, T> {
        match self.lock() {
            Ok(g) => g,
            Err(v) => panic!("Lockdep violation on {:?}: {:?}", self.class, v),
        }
    }
}

pub struct OrderedLockGuard<'a, T> {
    class: LockClass,
    cpu_idx: usize,
    guard: IrqLockGuard<'a, T>,
}

impl<T> Deref for OrderedLockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for OrderedLockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

impl<T> Drop for OrderedLockGuard<'_, T> {
    fn drop(&mut self) {
        LOCKDEP[self.cpu_idx].lock().on_release(self.class);
    }
}

/// Validates a sleeping-lock acquire attempt (used for Mutex/RwLock/Semaphore
/// and for Phase 2 Lockdep self-tests).
pub fn check_sleeping_acquire(class: LockClass) -> Result<(), LockViolation> {
    LOCKDEP[lockdep_slot()]
        .lock()
        .on_acquire(class, in_interrupt(), true)
}

pub fn lockdep_stats() -> (u64, u64, u32) {
    let mut acquires = 0u64;
    let mut violations = 0u64;
    let mut edges = 0u32;
    for slot in &LOCKDEP {
        let g = slot.lock();
        acquires = acquires.saturating_add(g.acquires());
        violations = violations.saturating_add(g.violations());
        edges = edges.saturating_add(g.edge_count());
    }
    (acquires, violations, edges)
}

/// Minimal Read-Copy-Update (RCU) domain for read-mostly kernel tables
/// (VFS mount table, device registry, syscall metrics).
pub struct RcuDomain {
    readers: AtomicU32,
    epoch: AtomicU64,
}

impl RcuDomain {
    pub const fn new() -> Self {
        Self {
            readers: AtomicU32::new(0),
            epoch: AtomicU64::new(1),
        }
    }

    pub fn read_lock(&self) -> RcuReadGuard<'_> {
        PREEMPT_COUNT.fetch_add(1);
        self.readers.fetch_add(1, Ordering::Acquire);
        RcuReadGuard { domain: self }
    }

    /// Waits for all active read-side critical sections to finish and advances
    /// the grace-period generation.
    pub fn synchronize(&self) -> u64 {
        let next = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        while self.readers.load(Ordering::Acquire) > 0 {
            core::hint::spin_loop();
        }
        next
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }
}

pub struct RcuReadGuard<'a> {
    domain: &'a RcuDomain,
}

impl Drop for RcuReadGuard<'_> {
    fn drop(&mut self) {
        self.domain.readers.fetch_sub(1, Ordering::Release);
        let cur = PREEMPT_COUNT.load();
        PREEMPT_COUNT.store(cur.saturating_sub(1));
    }
}

pub static GLOBAL_RCU: RcuDomain = RcuDomain::new();

/// Sleep-checked, Turnstile-aware blocking kernel mutex (`#![forbid(unsafe_code)]`).
/// Rejects acquisition inside interrupt/atomic contexts via Lockdep and tracks
/// owning `tid` for transitive priority inheritance.
pub struct KMutex<T> {
    class: LockClass,
    object_id: u64,
    owner_tid: AtomicU32,
    inner: IrqLock<T>,
}

impl<T> KMutex<T> {
    pub const fn new(class: LockClass, object_id: u64, value: T) -> Self {
        Self {
            class,
            object_id,
            owner_tid: AtomicU32::new(0),
            inner: IrqLock::new(value),
        }
    }

    pub fn object_id(&self) -> u64 {
        self.object_id
    }

    pub fn owner_tid(&self) -> Option<u32> {
        let t = self.owner_tid.load(Ordering::Acquire);
        if t == 0 { None } else { Some(t) }
    }

    pub fn lock(&self, caller_tid: u32) -> Result<KMutexGuard<'_, T>, LockViolation> {
        let cpu_idx = lockdep_slot();
        LOCKDEP[cpu_idx]
            .lock()
            .on_acquire(self.class, in_interrupt(), true)?;
        let guard = self.inner.lock();
        self.owner_tid.store(caller_tid, Ordering::Release);
        Ok(KMutexGuard {
            class: self.class,
            cpu_idx,
            owner_tid: &self.owner_tid,
            guard,
        })
    }
}

pub struct KMutexGuard<'a, T> {
    class: LockClass,
    cpu_idx: usize,
    owner_tid: &'a AtomicU32,
    guard: IrqLockGuard<'a, T>,
}

impl<T> Deref for KMutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T> DerefMut for KMutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

impl<T> Drop for KMutexGuard<'_, T> {
    fn drop(&mut self) {
        self.owner_tid.store(0, Ordering::Release);
        LOCKDEP[self.cpu_idx].lock().on_release(self.class);
    }
}
