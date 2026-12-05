// SPDX-License-Identifier: GPL-3.0-only

//! OSTD-Modeled Exclusive Hardware `IoMem` & `IoPort` Allocators (`ammqr-hal::io_alloc`, Feature `#5`).
//!
//! Guarantees at runtime that no two drivers can silently alias the same MMIO
//! physical BAR region or x86 I/O port range, releasing ownership automatically on `Drop`.

use core::sync::atomic::{AtomicBool, Ordering};

use crate::mm::ensure_hhdm_mapped;

const MAX_RANGES: usize = 128;

#[derive(Clone, Copy)]
struct RangeEntry {
    used: bool,
    start: u64,
    end: u64,
}

impl RangeEntry {
    const EMPTY: Self = Self {
        used: false,
        start: 0,
        end: 0,
    };
}

struct RangeRegistry {
    lock: AtomicBool,
    entries: [RangeEntry; MAX_RANGES],
}

impl RangeRegistry {
    const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            entries: [RangeEntry::EMPTY; MAX_RANGES],
        }
    }
}

static mut IOMEM_REG: RangeRegistry = RangeRegistry::new();
static mut IOPORT_REG: RangeRegistry = RangeRegistry::new();

fn acquire_range(reg: *mut RangeRegistry, start: u64, len: u64) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let end = start.checked_add(len)?;
    // SAFETY: Serialized exclusively by `reg.lock` spinlock.
    unsafe {
        while (*reg)
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        let mut free_slot = None;
        let mut overlap = false;
        for (i, e) in (*reg).entries.iter().enumerate() {
            if e.used {
                if start < e.end && end > e.start {
                    overlap = true;
                    break;
                }
            } else if free_slot.is_none() {
                free_slot = Some(i);
            }
        }
        let res = if !overlap {
            if let Some(idx) = free_slot {
                (*reg).entries[idx] = RangeEntry {
                    used: true,
                    start,
                    end,
                };
                Some(idx)
            } else {
                None
            }
        } else {
            None
        };
        (*reg).lock.store(false, Ordering::Release);
        res
    }
}

fn release_range(reg: *mut RangeRegistry, idx: usize) {
    // SAFETY: Serialized exclusively by `reg.lock` spinlock; `idx < MAX_RANGES`.
    unsafe {
        while (*reg)
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        if idx < MAX_RANGES {
            (*reg).entries[idx] = RangeEntry::EMPTY;
        }
        (*reg).lock.store(false, Ordering::Release);
    }
}

/// Exclusive ownership handle for a device MMIO physical address window (`IoMem`).
#[derive(Debug)]
pub struct IoMem {
    slot: usize,
    paddr: u64,
    vaddr: usize,
    len: usize,
}

impl IoMem {
    /// Exclusively reserves `[paddr, paddr + len)` and maps it into HHDM device memory.
    /// Returns `None` if another driver already owns any overlapping byte!
    pub fn acquire(paddr: u64, len: usize) -> Option<Self> {
        let slot = acquire_range(&raw mut IOMEM_REG, paddr, len as u64)?;
        let Some(vaddr) = ensure_hhdm_mapped(paddr, len, true) else {
            release_range(&raw mut IOMEM_REG, slot);
            return None;
        };
        Some(Self {
            slot,
            paddr,
            vaddr,
            len,
        })
    }

    /// Exclusively reserves `[paddr, paddr + len)` without touching MMIO pages (for range-lock bookkeeping).
    pub fn reserve_only(paddr: u64, len: usize) -> Option<Self> {
        let slot = acquire_range(&raw mut IOMEM_REG, paddr, len as u64)?;
        Some(Self {
            slot,
            paddr,
            vaddr: 0,
            len,
        })
    }

    pub fn paddr(&self) -> u64 {
        self.paddr
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn read_u32(&self, offset: usize) -> Option<u32> {
        let addr = self.vaddr.checked_add(offset)?;
        if self.vaddr == 0 || (addr & 3) != 0 || offset.checked_add(4)? > self.len {
            return None;
        }
        // SAFETY: `self` exclusively owns `[paddr, paddr + len)` mapped at 4-byte aligned `addr`.
        Some(unsafe { core::ptr::read_volatile(addr as *const u32) })
    }

    pub fn write_u32(&self, offset: usize, val: u32) -> bool {
        let Some(addr) = self.vaddr.checked_add(offset) else {
            return false;
        };
        if self.vaddr == 0 || (addr & 3) != 0 || offset.checked_add(4).is_none_or(|e| e > self.len) {
            return false;
        }
        // SAFETY: `self` exclusively owns `[paddr, paddr + len)` mapped at 4-byte aligned `addr`.
        unsafe { core::ptr::write_volatile(addr as *mut u32, val) };
        true
    }
}

impl Drop for IoMem {
    fn drop(&mut self) {
        release_range(&raw mut IOMEM_REG, self.slot);
    }
}

/// Exclusive ownership handle for an x86 I/O port range (`IoPort`).
#[derive(Debug)]
pub struct IoPort {
    slot: usize,
    base: u16,
    len: u16,
}

impl IoPort {
    pub fn acquire(base: u16, len: u16) -> Option<Self> {
        let slot = acquire_range(&raw mut IOPORT_REG, base as u64, len as u64)?;
        Some(Self { slot, base, len })
    }

    pub fn base(&self) -> u16 {
        self.base
    }

    pub fn len(&self) -> u16 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn read_u8(&self, offset: u16) -> Option<u8> {
        if offset >= self.len {
            return None;
        }
        #[cfg(target_arch = "x86_64")]
        {
            let port = self.base.checked_add(offset)?;
            let val: u8;
            // SAFETY: `self` exclusively owns this x86 I/O port.
            unsafe {
                core::arch::asm!("in al, dx", out("al") val, in("dx") port, options(nomem, nostack, preserves_flags));
            }
            Some(val)
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            Some(0)
        }
    }
}

impl Drop for IoPort {
    fn drop(&mut self) {
        release_range(&raw mut IOPORT_REG, self.slot);
    }
}
