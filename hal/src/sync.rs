// SPDX-License-Identifier: GPL-3.0-only

//! Confined `unsafe` synchronization building block (`IrqLock<T>`) inside
//! `ammqr-hal`, enabling `#![forbid(unsafe_code)]` kernel concurrency modules
//! (Lockdep, Mutex, RwLock, RCU, TimerWheel) to remain 100% safe Rust.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicBool, Ordering};

/// Interrupt-safe spinlock that saves & disables local CPU IRQs while held.
pub struct IrqLock<T> {
    locked: AtomicBool,
    data: UnsafeCell<T>,
}

// SAFETY: Exclusive access to `data` is enforced by the `locked` atomic flag
// with Acquire/Release ordering while local interrupts are masked.
unsafe impl<T: Send> Sync for IrqLock<T> {}
// SAFETY: `IrqLock<T>` owns `T` and only transfers ownership when `T: Send`.
unsafe impl<T: Send> Send for IrqLock<T> {}

impl<T> IrqLock<T> {
    pub const fn new(value: T) -> Self {
        Self {
            locked: AtomicBool::new(false),
            data: UnsafeCell::new(value),
        }
    }

    pub fn lock(&self) -> IrqLockGuard<'_, T> {
        let irq_was_enabled = crate::interrupts_enabled();
        crate::disable_interrupts();
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        IrqLockGuard {
            lock: self,
            irq_was_enabled,
        }
    }

    pub fn try_lock(&self) -> Option<IrqLockGuard<'_, T>> {
        let irq_was_enabled = crate::interrupts_enabled();
        crate::disable_interrupts();
        if self
            .locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            Some(IrqLockGuard {
                lock: self,
                irq_was_enabled,
            })
        } else {
            if irq_was_enabled {
                crate::enable_interrupts();
            }
            None
        }
    }
}

pub struct IrqLockGuard<'a, T> {
    lock: &'a IrqLock<T>,
    irq_was_enabled: bool,
}

impl<T> Deref for IrqLockGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: Holding `IrqLockGuard` guarantees exclusive access to `data`.
        unsafe { &*self.lock.data.get() }
    }
}

impl<T> DerefMut for IrqLockGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: Holding `IrqLockGuard` guarantees exclusive mutable access.
        unsafe { &mut *self.lock.data.get() }
    }
}

impl<T> Drop for IrqLockGuard<'_, T> {
    fn drop(&mut self) {
        self.lock.locked.store(false, Ordering::Release);
        if self.irq_was_enabled {
            crate::enable_interrupts();
        }
    }
}
