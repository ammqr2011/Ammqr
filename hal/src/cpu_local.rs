// SPDX-License-Identifier: GPL-3.0-only

//! OSTD-Modeled Lock-Free Per-CPU Local Storage (`ammqr-hal::cpu_local`, Feature `#115`).
//!
//! Provides cache-line-aligned (`64 B`) per-CPU slots indexed by the active
//! hardware CPU core (`LAPIC ID` on `x86_64`, `MPIDR_EL1` Aff0 on `AArch64`),
//! eliminating cross-core false sharing for scheduler runqueues and IRQ depth.

use core::sync::atomic::{AtomicU64, Ordering};

pub const MAX_CPUS: usize = 16;

/// Returns the active hardware CPU core index (`0..MAX_CPUS`).
#[inline]
pub fn current_cpu_id() -> usize {
    #[cfg(target_arch = "x86_64")]
    {
        let ebx: u32;
        // SAFETY: CPUID leaf 1 returns initial APIC ID in EBX[31:24] with no side effects.
        unsafe {
            core::arch::asm!(
                "push rbx",
                "mov eax, 1",
                "cpuid",
                "mov {out:e}, ebx",
                "pop rbx",
                out = out(reg) ebx,
                out("eax") _,
                out("ecx") _,
                out("edx") _,
                options(nomem, preserves_flags),
            );
        }
        ((ebx >> 24) as usize) % MAX_CPUS
    }
    #[cfg(target_arch = "aarch64")]
    {
        let mpidr: u64;
        // SAFETY: Reading MPIDR_EL1 in EL1 has no side effects.
        unsafe {
            core::arch::asm!("mrs {}, mpidr_el1", out(reg) mpidr, options(nomem, nostack, preserves_flags));
        }
        ((mpidr & 0xFF) as usize) % MAX_CPUS
    }
}

#[repr(align(64))]
struct AlignedSlot {
    val: AtomicU64,
}

impl AlignedSlot {
    const fn new(v: u64) -> Self {
        Self {
            val: AtomicU64::new(v),
        }
    }
}

/// Lock-free, cache-line-padded per-CPU 64-bit state cell (`CpuLocalU64`).
pub struct CpuLocalU64 {
    slots: [AlignedSlot; MAX_CPUS],
}

impl CpuLocalU64 {
    pub const fn new_zero() -> Self {
        Self {
            slots: [const { AlignedSlot::new(0) }; MAX_CPUS],
        }
    }

    pub fn new(initial: u64) -> Self {
        Self {
            slots: core::array::from_fn(|_| AlignedSlot::new(initial)),
        }
    }

    #[inline]
    pub fn load(&self) -> u64 {
        self.slots[current_cpu_id()].val.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn store(&self, v: u64) {
        self.slots[current_cpu_id()].val.store(v, Ordering::Relaxed);
    }

    #[inline]
    pub fn fetch_add(&self, delta: u64) -> u64 {
        self.slots[current_cpu_id()]
            .val
            .fetch_add(delta, Ordering::Relaxed)
    }

    #[inline]
    pub fn load_for(&self, cpu_id: usize) -> u64 {
        self.slots[cpu_id % MAX_CPUS].val.load(Ordering::Acquire)
    }

    pub fn sum_all(&self) -> u64 {
        let mut total = 0u64;
        for s in &self.slots {
            total = total.saturating_add(s.val.load(Ordering::Relaxed));
        }
        total
    }
}
