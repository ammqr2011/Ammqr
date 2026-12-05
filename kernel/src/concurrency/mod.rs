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
use ammqr_hal::sync::{IrqLock, IrqLockGuard};

pub use ammqr_core::ring::SpscRingU64;

static IRQ_NESTING: AtomicU32 = AtomicU32::new(0);
static PREEMPT_COUNT: AtomicU32 = AtomicU32::new(0);
static LOCKDEP: IrqLock<LockdepTracker> = IrqLock::new(LockdepTracker::new());

/// Returns `true` while executing inside an interrupt/exception handler.
#[inline]
pub fn in_interrupt() -> bool {
    IRQ_NESTING.load(Ordering::Relaxed) > 0
}

/// Returns `true` when preemption is disabled or inside an IRQ.
#[inline]
pub fn in_atomic() -> bool {
    in_interrupt() || PREEMPT_COUNT.load(Ordering::Relaxed) > 0
}

pub struct PreemptGuard;

impl PreemptGuard {
    pub fn disable() -> Self {
        PREEMPT_COUNT.fetch_add(1, Ordering::Acquire);
        Self
    }
}

impl Drop for PreemptGuard {
    fn drop(&mut self) {
        PREEMPT_COUNT.fetch_sub(1, Ordering::Release);
    }
}

pub struct IrqContextGuard;

impl IrqContextGuard {
    pub fn enter() -> Self {
        IRQ_NESTING.fetch_add(1, Ordering::Acquire);
        Self
    }
}

impl Drop for IrqContextGuard {
    fn drop(&mut self) {
        IRQ_NESTING.fetch_sub(1, Ordering::Release);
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
        LOCKDEP
            .lock()
            .on_acquire(self.class, in_interrupt(), false)?;
        let guard = self.inner.lock();
        Ok(OrderedLockGuard {
            class: self.class,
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
        LOCKDEP.lock().on_release(self.class);
    }
}

/// Validates a sleeping-lock acquire attempt (used for Mutex/RwLock/Semaphore
/// and for Phase 2 Lockdep self-tests).
pub fn check_sleeping_acquire(class: LockClass) -> Result<(), LockViolation> {
    LOCKDEP.lock().on_acquire(class, in_interrupt(), true)
}

pub fn lockdep_stats() -> (u64, u64, u32) {
    let g = LOCKDEP.lock();
    (g.acquires(), g.violations(), g.edge_count())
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
        PREEMPT_COUNT.fetch_add(1, Ordering::Acquire);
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
        PREEMPT_COUNT.fetch_sub(1, Ordering::Release);
    }
}

pub static GLOBAL_RCU: RcuDomain = RcuDomain::new();
