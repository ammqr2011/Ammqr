// SPDX-License-Identifier: GPL-3.0-only

//! OSTD-Modeled Coherent & Streaming DMA Abstractions (`ammqr-hal::dma`, Feature `#4`).
//!
//! Enforces explicit cache coherency between CPU and PCIe/VirtIO bus-mastering
//! devices across both `x86_64` (hardware-coherent + `mfence`) and `AArch64`
//! (`dc cvac` / `dc civac` + `dsb sy`).

use core::sync::atomic::{Ordering, fence};

use crate::frame::UFrame;
use crate::mm::PAGE_SIZE;
#[cfg(target_arch = "aarch64")]
use crate::mm::hhdm_offset;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmaDirection {
    ToDevice,
    FromDevice,
    Bidirectional,
}

/// Cache-coherent DMA buffer backed by a reference-counted untyped `UFrame`.
#[derive(Debug)]
pub struct DmaCoherent {
    frame: UFrame,
}

impl DmaCoherent {
    pub fn alloc_zeroed() -> Option<Self> {
        Some(Self {
            frame: UFrame::alloc_zeroed()?,
        })
    }

    pub fn daddr(&self) -> u64 {
        self.frame.paddr()
    }

    pub fn len(&self) -> usize {
        PAGE_SIZE
    }

    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn write_bytes(&self, offset: usize, src: &[u8]) -> bool {
        let ok = self.frame.write_bytes(offset, src);
        if ok {
            fence(Ordering::SeqCst);
            flush_cache_range(self.frame.paddr(), offset, src.len(), true);
        }
        ok
    }

    pub fn read_bytes(&self, offset: usize, dst: &mut [u8]) -> bool {
        if offset.saturating_add(dst.len()) > PAGE_SIZE {
            return false;
        }
        flush_cache_range(self.frame.paddr(), offset, dst.len(), false);
        fence(Ordering::SeqCst);
        self.frame.read_bytes(offset, dst)
    }
}

/// Streaming DMA mapping requiring explicit `sync_for_device()` / `sync_for_cpu()` barriers.
#[derive(Debug)]
pub struct DmaStream {
    frame: UFrame,
    dir: DmaDirection,
    sync_ops: u64,
}

impl DmaStream {
    pub fn map(frame: UFrame, dir: DmaDirection) -> Self {
        let mut s = Self {
            frame,
            dir,
            sync_ops: 0,
        };
        if matches!(dir, DmaDirection::ToDevice | DmaDirection::Bidirectional) {
            s.sync_for_device(0, PAGE_SIZE);
        }
        s
    }

    pub fn daddr(&self) -> u64 {
        self.frame.paddr()
    }

    pub fn direction(&self) -> DmaDirection {
        self.dir
    }

    pub fn sync_count(&self) -> u64 {
        self.sync_ops
    }

    pub fn write_bytes(&self, offset: usize, src: &[u8]) -> bool {
        self.frame.write_bytes(offset, src)
    }

    pub fn read_bytes(&self, offset: usize, dst: &mut [u8]) -> bool {
        self.frame.read_bytes(offset, dst)
    }

    /// Flushes dirty CPU cache lines out to RAM so the DMA device reads fresh bytes.
    pub fn sync_for_device(&mut self, offset: usize, len: usize) {
        let clamped = len.min(PAGE_SIZE.saturating_sub(offset));
        flush_cache_range(self.frame.paddr(), offset, clamped, true);
        fence(Ordering::SeqCst);
        self.sync_ops = self.sync_ops.saturating_add(1);
    }

    /// Invalidates stale CPU cache lines so the CPU reads bytes written by the DMA device.
    pub fn sync_for_cpu(&mut self, offset: usize, len: usize) {
        let clamped = len.min(PAGE_SIZE.saturating_sub(offset));
        fence(Ordering::SeqCst);
        flush_cache_range(self.frame.paddr(), offset, clamped, false);
        self.sync_ops = self.sync_ops.saturating_add(1);
    }
}

fn flush_cache_range(paddr: u64, offset: usize, len: usize, clean_only: bool) {
    if len == 0 {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    {
        let _ = (paddr, offset, len, clean_only);
        // SAFETY: `mfence` serializes all loads/stores on cache-coherent x86_64 DMA.
        unsafe { core::arch::asm!("mfence", options(nostack, preserves_flags)) };
    }
    #[cfg(target_arch = "aarch64")]
    {
        let hhdm = hhdm_offset();
        if hhdm == 0 {
            return;
        }
        let start = (hhdm.wrapping_add(paddr).wrapping_add(offset.min(PAGE_SIZE) as u64)) & !63u64;
        let end = hhdm
            .wrapping_add(paddr)
            .wrapping_add(offset.saturating_add(len).min(PAGE_SIZE) as u64);
        let mut cur = start;
        while cur < end {
            // SAFETY: `cur` points inside a valid HHDM-mapped DMA frame owned by the caller.
            unsafe {
                if clean_only {
                    core::arch::asm!("dc cvac, {}", in(reg) cur, options(nostack, preserves_flags));
                } else {
                    core::arch::asm!("dc civac, {}", in(reg) cur, options(nostack, preserves_flags));
                }
            }
            cur = cur.wrapping_add(64);
        }
        // SAFETY: Data synchronization barrier guarantees DMA cache maintenance completion.
        unsafe { core::arch::asm!("dsb sy", options(nostack, preserves_flags)) };
    }
}
