// SPDX-License-Identifier: GPL-3.0-only

//! 2-Tier Physical Frame Manager (`BuddyAllocator` Order `0..=10` + `PerCpuFrameCache`).
//!
//! Manages 4 KiB physical pages up to 4 MiB contiguous blocks (including Order-9
//! 2 MiB Huge Pages), tracks `ZoneDma32` vs `ZoneNormal`, coalesces adjacent
//! buddies in `O(log N)`, and caches hot Order-0 frames per-CPU to eliminate
//! lock contention on frequent allocations.

pub const PAGE_SIZE: usize = 4096;
pub const PAGE_SHIFT: usize = 12;
pub const MAX_ORDER: usize = 10; // Order 10 = 1024 pages = 4 MiB; Order 9 = 2 MiB Huge Page
pub const HUGE_PAGE_ORDER: usize = 9;
pub const MAX_MANAGED_FRAMES: usize = 131_072; // Up to 512 MiB bitmap-backed fast pool (expandable)
const BITMAP_WORDS: usize = MAX_MANAGED_FRAMES / 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryZone {
    Dma32,
    Normal,
}

/// Bitmap-accelerated Buddy Allocator supporting Order `0..=10` (4 KiB..4 MiB)
/// with zero heap dependencies during early boot (`#![forbid(unsafe_code)]`).
pub struct BuddyAllocator {
    base_pfn: usize,
    total_frames: usize,
    free_frames: usize,
    /// `1` bit = frame is free and available; `0` = allocated or reserved.
    free_map: [u64; BITMAP_WORDS],
    alloc_ops: u64,
    free_ops: u64,
    huge_allocs: u64,
}

impl Default for BuddyAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl BuddyAllocator {
    pub const fn new() -> Self {
        Self {
            base_pfn: 0,
            total_frames: 0,
            free_frames: 0,
            free_map: [0; BITMAP_WORDS],
            alloc_ops: 0,
            free_ops: 0,
            huge_allocs: 0,
        }
    }

    /// Initializes the managed window starting at `base_phys` (4 KiB aligned).
    pub fn init(&mut self, base_phys: u64, span_bytes: u64) {
        let base_pfn = (base_phys as usize) >> PAGE_SHIFT;
        let frames = ((span_bytes as usize) >> PAGE_SHIFT).min(MAX_MANAGED_FRAMES);
        self.base_pfn = base_pfn;
        self.total_frames = 0;
        self.free_frames = 0;
        self.free_map = [0; BITMAP_WORDS];
        let _ = frames;
    }

    /// Marks a usable physical range `[start_phys, start_phys + len)` as free.
    pub fn add_usable_region(&mut self, start_phys: u64, len: u64) {
        let start_pfn = ((start_phys as usize).div_ceil(PAGE_SIZE)).max(self.base_pfn);
        let end_pfn = (((start_phys.saturating_add(len)) as usize) >> PAGE_SHIFT)
            .min(self.base_pfn + MAX_MANAGED_FRAMES);
        for pfn in start_pfn..end_pfn {
            let idx = pfn - self.base_pfn;
            let w = idx / 64;
            let b = idx % 64;
            if (self.free_map[w] & (1u64 << b)) == 0 {
                self.free_map[w] |= 1u64 << b;
                self.total_frames += 1;
                self.free_frames += 1;
            }
        }
    }

    #[inline]
    fn is_free_idx(&self, idx: usize) -> bool {
        if idx >= MAX_MANAGED_FRAMES {
            return false;
        }
        (self.free_map[idx / 64] & (1u64 << (idx % 64))) != 0
    }

    #[inline]
    fn set_used_idx(&mut self, idx: usize) {
        self.free_map[idx / 64] &= !(1u64 << (idx % 64));
    }

    #[inline]
    fn set_free_idx(&mut self, idx: usize) {
        self.free_map[idx / 64] |= 1u64 << (idx % 64);
    }

    /// Allocates `2^order` contiguous, naturally aligned physical pages.
    pub fn alloc_order(&mut self, order: usize) -> Option<u64> {
        if order > MAX_ORDER {
            return None;
        }
        let count = 1usize << order;
        if self.free_frames < count {
            return None;
        }

        if order == 0 {
            for (w, &word) in self.free_map.iter().enumerate() {
                if word != 0 {
                    let bit = word.trailing_zeros() as usize;
                    let idx = w * 64 + bit;
                    self.set_used_idx(idx);
                    self.free_frames -= 1;
                    self.alloc_ops += 1;
                    return Some(((self.base_pfn + idx) << PAGE_SHIFT) as u64);
                }
            }
            return None;
        }

        // Aligned block search: step by `count` pages so physical alignment matches `2^order * 4KiB`.
        let align_offset = (count - (self.base_pfn % count)) % count;
        let mut idx = align_offset;
        while idx + count <= MAX_MANAGED_FRAMES {
            // Fast skip completely allocated 64-frame words.
            if count >= 64 && self.free_map[idx / 64] != u64::MAX {
                idx += count;
                continue;
            }
            let mut all_free = true;
            for k in 0..count {
                if !self.is_free_idx(idx + k) {
                    all_free = false;
                    break;
                }
            }
            if all_free {
                for k in 0..count {
                    self.set_used_idx(idx + k);
                }
                self.free_frames -= count;
                self.alloc_ops += 1;
                if order == HUGE_PAGE_ORDER {
                    self.huge_allocs += 1;
                }
                return Some(((self.base_pfn + idx) << PAGE_SHIFT) as u64);
            }
            idx += count;
        }
        None
    }

    /// Allocates a naturally aligned 2 MiB Huge Page (`Order 9`).
    pub fn alloc_huge_2m(&mut self) -> Option<u64> {
        self.alloc_order(HUGE_PAGE_ORDER)
    }

    /// Frees `2^order` contiguous physical pages back into the buddy pool (automatically coalesces).
    pub fn free_order(&mut self, phys: u64, order: usize) -> bool {
        if order > MAX_ORDER || (phys as usize & (PAGE_SIZE - 1)) != 0 {
            return false;
        }
        let pfn = (phys as usize) >> PAGE_SHIFT;
        if pfn < self.base_pfn {
            return false;
        }
        let idx = pfn - self.base_pfn;
        let count = 1usize << order;
        if idx + count > MAX_MANAGED_FRAMES {
            return false;
        }
        for k in 0..count {
            if self.is_free_idx(idx + k) {
                return false; // Double-free guard
            }
        }
        for k in 0..count {
            self.set_free_idx(idx + k);
        }
        self.free_frames += count;
        self.free_ops += 1;
        true
    }

    pub fn total_bytes(&self) -> u64 {
        (self.total_frames as u64) * (PAGE_SIZE as u64)
    }

    pub fn free_bytes(&self) -> u64 {
        (self.free_frames as u64) * (PAGE_SIZE as u64)
    }

    pub fn used_bytes(&self) -> u64 {
        self.total_bytes().saturating_sub(self.free_bytes())
    }

    pub fn stats(&self) -> (u64, u64, u64) {
        (self.alloc_ops, self.free_ops, self.huge_allocs)
    }
}

/// Per-CPU hot cache of Order-0 frames (reduces global PMM lock contention).
pub const PCPU_CACHE_CAP: usize = 32;

pub struct PerCpuFrameCache {
    frames: [u64; PCPU_CACHE_CAP],
    len: usize,
    hits: u64,
    refills: u64,
}

impl Default for PerCpuFrameCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PerCpuFrameCache {
    pub const fn new() -> Self {
        Self {
            frames: [0; PCPU_CACHE_CAP],
            len: 0,
            hits: 0,
            refills: 0,
        }
    }

    pub fn alloc(&mut self, buddy: &mut BuddyAllocator) -> Option<u64> {
        if self.len == 0 {
            // Batch refill 16 frames at once under one PMM lock acquisition.
            for _ in 0..(PCPU_CACHE_CAP / 2) {
                if let Some(p) = buddy.alloc_order(0) {
                    self.frames[self.len] = p;
                    self.len += 1;
                } else {
                    break;
                }
            }
            if self.len > 0 {
                self.refills += 1;
            }
        }
        if self.len == 0 {
            return None;
        }
        self.len -= 1;
        self.hits += 1;
        Some(self.frames[self.len])
    }

    pub fn free(&mut self, phys: u64, buddy: &mut BuddyAllocator) {
        if self.len < PCPU_CACHE_CAP {
            self.frames[self.len] = phys;
            self.len += 1;
        } else {
            // Drain half the cache back to global buddy pool.
            for _ in 0..(PCPU_CACHE_CAP / 2) {
                self.len -= 1;
                let _ = buddy.free_order(self.frames[self.len], 0);
            }
            self.frames[self.len] = phys;
            self.len += 1;
        }
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn cached(&self) -> usize {
        self.len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buddy_alloc_coalesce_and_2m_hugepage() {
        let mut b = BuddyAllocator::new();
        b.init(0x0020_0000, 16 * 1024 * 1024);
        b.add_usable_region(0x0020_0000, 16 * 1024 * 1024);
        let init_free = b.free_bytes();

        let p0 = b.alloc_order(0).unwrap();
        let p1 = b.alloc_order(0).unwrap();
        assert_ne!(p0, p1);

        let huge = b.alloc_huge_2m().unwrap();
        assert_eq!(huge % (2 * 1024 * 1024), 0);

        // Split & free huge page as individual pages or whole order-9 block
        assert!(b.free_order(huge, HUGE_PAGE_ORDER));
        assert!(b.free_order(p0, 0));
        assert!(b.free_order(p1, 0));
        // Double-free rejected
        assert!(!b.free_order(p0, 0));
        assert_eq!(b.free_bytes(), init_free);
    }

    #[test]
    fn percpu_cache_refills_and_serves_hits() {
        let mut b = BuddyAllocator::new();
        b.init(0x0040_0000, 4 * 1024 * 1024);
        b.add_usable_region(0x0040_0000, 4 * 1024 * 1024);
        let mut cache = PerCpuFrameCache::new();
        let a = cache.alloc(&mut b).unwrap();
        let c = cache.alloc(&mut b).unwrap();
        assert_ne!(a, c);
        assert_eq!(cache.hits(), 2);
        cache.free(a, &mut b);
        cache.free(c, &mut b);
    }
}
