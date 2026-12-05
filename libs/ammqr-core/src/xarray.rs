// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Core Kernel Data Structures (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - **`XArray<T>`** with `XMark` dirty/writeback/locked tags (`Feature #8`)
//! - **`SparseIdAlloc`** & sub-page **`DmaPool`** slab (`Feature #11`)
//! - **`RangeAlloc`** & **`RangeCounter`** interval allocators (`Feature #116`)
//! - **`jhash`** (Jenkins lookup3), **`KeyableArc<T>`**, & **`RingBuffer<T>`** (`Feature #117`)

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;
use core::hash::{Hash, Hasher};

// =============================================================================
// 1. RCU-STYLE `XArray<T>` WITH `XMark` TAGS (Feature #8)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum XMark {
    Dirty = 0,
    Writeback = 1,
    Locked = 2,
}

impl XMark {
    const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }
}

/// Indexed sparse radix-like container (`XArray<T>`) with 3 per-entry `XMark` tags.
#[derive(Clone, Debug)]
pub struct XArray<T> {
    entries: BTreeMap<u64, (T, u8)>,
    mark_indices: [BTreeSet<u64>; 3],
}

impl<T> Default for XArray<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> XArray<T> {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            mark_indices: [BTreeSet::new(), BTreeSet::new(), BTreeSet::new()],
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn load(&self, index: u64) -> Option<&T> {
        self.entries.get(&index).map(|(v, _)| v)
    }

    pub fn load_mut(&mut self, index: u64) -> Option<&mut T> {
        self.entries.get_mut(&index).map(|(v, _)| v)
    }

    pub fn store(&mut self, index: u64, val: T) -> Option<T> {
        let prev = self.entries.insert(index, (val, 0)).map(|(v, _)| v);
        for s in &mut self.mark_indices {
            s.remove(&index);
        }
        prev
    }

    pub fn remove(&mut self, index: u64) -> Option<T> {
        for s in &mut self.mark_indices {
            s.remove(&index);
        }
        self.entries.remove(&index).map(|(v, _)| v)
    }

    pub fn set_mark(&mut self, index: u64, mark: XMark) -> bool {
        if let Some((_, bits)) = self.entries.get_mut(&index) {
            *bits |= mark.bit();
            self.mark_indices[mark as usize].insert(index);
            true
        } else {
            false
        }
    }

    pub fn clear_mark(&mut self, index: u64, mark: XMark) -> bool {
        if let Some((_, bits)) = self.entries.get_mut(&index) {
            *bits &= !mark.bit();
            self.mark_indices[mark as usize].remove(&index);
            true
        } else {
            false
        }
    }

    pub fn is_marked(&self, index: u64, mark: XMark) -> bool {
        self.entries
            .get(&index)
            .is_some_and(|(_, bits)| (*bits & mark.bit()) != 0)
    }

    pub fn marked_indices(&self, mark: XMark) -> Vec<u64> {
        self.mark_indices[mark as usize].iter().copied().collect()
    }

    pub fn range(&self, start: u64, end_excl: u64) -> Vec<(u64, &T)> {
        self.entries
            .range(start..end_excl)
            .map(|(&k, (v, _))| (k, v))
            .collect()
    }
}

// =============================================================================
// 2. `SparseIdAlloc` & SUB-PAGE `DmaPool` SLAB (Feature #11)
// =============================================================================

/// O(1) lowest-free sparse integer ID allocator (`PID`, `FD`, `Inode`, `Key`).
#[derive(Clone, Debug)]
pub struct SparseIdAlloc {
    min_id: u32,
    max_id: u32,
    next_fresh: Option<u32>,
    freed: BTreeSet<u32>,
    in_use: BTreeSet<u32>,
}

impl SparseIdAlloc {
    pub fn new(min_id: u32, max_id: u32) -> Self {
        Self {
            min_id,
            max_id,
            next_fresh: (min_id <= max_id).then_some(min_id),
            freed: BTreeSet::new(),
            in_use: BTreeSet::new(),
        }
    }

    pub fn alloc(&mut self) -> Option<u32> {
        if let Some(id) = self.freed.pop_first() {
            self.in_use.insert(id);
            return Some(id);
        }
        while let Some(id) = self.next_fresh {
            self.next_fresh = id.checked_add(1).filter(|&n| n <= self.max_id);
            if self.in_use.insert(id) {
                return Some(id);
            }
        }
        None
    }

    pub fn alloc_specific(&mut self, id: u32) -> bool {
        if id < self.min_id || id > self.max_id || self.in_use.contains(&id) {
            return false;
        }
        self.freed.remove(&id);
        self.in_use.insert(id);
        true
    }

    pub fn free(&mut self, id: u32) -> bool {
        if self.in_use.remove(&id) {
            self.freed.insert(id);
            true
        } else {
            false
        }
    }

    pub fn allocated_count(&self) -> usize {
        self.in_use.len()
    }
}

/// Fixed-size sub-page DMA descriptor pool (`64 B`..`512 B` slots inside a 4 KiB DMA page).
#[derive(Clone, Debug)]
pub struct DmaPool {
    base_daddr: u64,
    slot_size: usize,
    total_slots: usize,
    free_slots: Vec<usize>,
}

impl DmaPool {
    pub fn new(base_daddr: u64, page_bytes: usize, slot_size: usize) -> Self {
        let s = slot_size.max(16).next_power_of_two();
        let total = page_bytes / s;
        let free_slots = (0..total).rev().collect();
        Self {
            base_daddr,
            slot_size: s,
            total_slots: total,
            free_slots,
        }
    }

    pub fn alloc(&mut self) -> Option<(usize, u64)> {
        let idx = self.free_slots.pop()?;
        let addr = self.base_daddr.checked_add((idx * self.slot_size) as u64)?;
        Some((idx, addr))
    }

    pub fn free(&mut self, idx: usize) -> bool {
        if idx < self.total_slots && !self.free_slots.contains(&idx) {
            self.free_slots.push(idx);
            true
        } else {
            false
        }
    }

    pub fn available(&self) -> usize {
        self.free_slots.len()
    }
}

// =============================================================================
// 3. `RangeAlloc` & `RangeCounter` (Feature #116)
// =============================================================================

/// Non-overlapping integer interval allocator with automatic free-interval coalescing.
#[derive(Clone, Debug)]
pub struct RangeAlloc {
    free: Vec<(u64, u64)>, // sorted disjoint `[start, end)` intervals
}

impl RangeAlloc {
    pub fn new(start: u64, end: u64) -> Self {
        let free = if start < end { vec![(start, end)] } else { Vec::new() };
        Self { free }
    }

    pub fn alloc(&mut self, len: u64) -> Option<(u64, u64)> {
        self.alloc_aligned(len, 1)
    }

    pub fn alloc_aligned(&mut self, len: u64, align: u64) -> Option<(u64, u64)> {
        if len == 0 {
            return None;
        }
        let al = align.max(1);
        for i in 0..self.free.len() {
            let (s, e) = self.free[i];
            let aligned_s = s.div_ceil(al).checked_mul(al)?;
            let alloc_e = aligned_s.checked_add(len)?;
            if alloc_e <= e {
                self.free.remove(i);
                if alloc_e < e {
                    self.free.insert(i, (alloc_e, e));
                }
                if s < aligned_s {
                    self.free.insert(i, (s, aligned_s));
                }
                return Some((aligned_s, alloc_e));
            }
        }
        None
    }

    pub fn free_range(&mut self, start: u64, end: u64) {
        if start >= end {
            return;
        }
        self.free.push((start, end));
        self.free.sort_by_key(|r| r.0);
        let mut merged: Vec<(u64, u64)> = Vec::with_capacity(self.free.len());
        for (s, e) in self.free.drain(..) {
            if let Some(last) = merged.last_mut()
                && s <= last.1
            {
                last.1 = last.1.max(e);
                continue;
            }
            merged.push((s, e));
        }
        self.free = merged;
    }

    pub fn free_bytes(&self) -> u64 {
        self.free.iter().map(|(s, e)| e - s).sum()
    }
}

/// Reference-counted interval coverage tracker (`RangeCounter`).
#[derive(Clone, Debug, Default)]
pub struct RangeCounter {
    counts: BTreeMap<u64, u32>,
}

impl RangeCounter {
    pub fn add_unit(&mut self, key: u64) -> u32 {
        let c = self.counts.entry(key).or_insert(0);
        *c = c.saturating_add(1);
        *c
    }

    pub fn remove_unit(&mut self, key: u64) -> u32 {
        if let Some(c) = self.counts.get_mut(&key) {
            *c = c.saturating_sub(1);
            let v = *c;
            if v == 0 {
                self.counts.remove(&key);
            }
            v
        } else {
            0
        }
    }

    pub fn count_of(&self, key: u64) -> u32 {
        self.counts.get(&key).copied().unwrap_or(0)
    }
}

// =============================================================================
// 4. `jhash` (Jenkins lookup3), `KeyableArc<T>` & `RingBuffer<T>` (Feature #117)
// =============================================================================

#[inline]
fn rot32(x: u32, k: u32) -> u32 {
    x.rotate_left(k)
}

/// Linux / Asterinas Jenkins `jhash` (3-word mixing) for O(1) kernel hash tables.
pub fn jhash_3words(a_in: u32, b_in: u32, c_in: u32, initval: u32) -> u32 {
    let base = 0xDEAD_BEEFu32.wrapping_add(12).wrapping_add(initval);
    let mut a = base.wrapping_add(a_in);
    let mut b = base.wrapping_add(b_in);
    let mut c = base.wrapping_add(c_in);
    c ^= b; c = c.wrapping_sub(rot32(b, 14));
    a ^= c; a = a.wrapping_sub(rot32(c, 11));
    b ^= a; b = b.wrapping_sub(rot32(a, 25));
    c ^= b; c = c.wrapping_sub(rot32(b, 16));
    a ^= c; a = a.wrapping_sub(rot32(c, 4));
    b ^= a; b = b.wrapping_sub(rot32(a, 14));
    c ^= b; c = c.wrapping_sub(rot32(b, 24));
    c
}

/// Byte-slice Jenkins hash (`jhash_bytes`).
pub fn jhash_bytes(data: &[u8], initval: u32) -> u32 {
    let mut a = 0xDEAD_BEEFu32.wrapping_add(data.len() as u32).wrapping_add(initval);
    let mut b = a;
    let mut c = a;
    let (chunks, rem) = data.as_chunks::<12>();
    for ch in chunks {
        a = a.wrapping_add(u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]));
        b = b.wrapping_add(u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]));
        c = c.wrapping_add(u32::from_le_bytes([ch[8], ch[9], ch[10], ch[11]]));
        a = a.wrapping_sub(c); a ^= rot32(c, 4); c = c.wrapping_add(b);
        b = b.wrapping_sub(a); b ^= rot32(a, 6); a = a.wrapping_add(c);
        c = c.wrapping_sub(b); c ^= rot32(b, 8); b = b.wrapping_add(a);
        a = a.wrapping_sub(c); a ^= rot32(c, 16); c = c.wrapping_add(b);
        b = b.wrapping_sub(a); b ^= rot32(a, 19); a = a.wrapping_add(c);
        c = c.wrapping_sub(b); c ^= rot32(b, 4); b = b.wrapping_add(a);
    }
    let mut tail = [0u8; 12];
    tail[..rem.len()].copy_from_slice(rem);
    if !rem.is_empty() {
        a = a.wrapping_add(u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]));
        b = b.wrapping_add(u32::from_le_bytes([tail[4], tail[5], tail[6], tail[7]]));
        c = c.wrapping_add(u32::from_le_bytes([tail[8], tail[9], tail[10], tail[11]]));
    }
    jhash_3words(a, b, c, initval)
}

/// Pointer-identity comparable & hashable `Arc<T>` wrapper (`KeyableArc<T>`).
#[derive(Debug)]
pub struct KeyableArc<T>(pub Arc<T>);

impl<T> Clone for KeyableArc<T> {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

impl<T> KeyableArc<T> {
    pub fn key(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
}

impl<T> PartialEq for KeyableArc<T> {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl<T> Eq for KeyableArc<T> {}
impl<T> PartialOrd for KeyableArc<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> Ord for KeyableArc<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}
impl<T> Hash for KeyableArc<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

/// Bounded typed circular buffer (`RingBuffer<T>`).
#[derive(Clone, Debug)]
pub struct RingBuffer<T> {
    buf: Vec<Option<T>>,
    head: usize,
    tail: usize,
    len: usize,
}

impl<T> RingBuffer<T> {
    pub fn with_capacity(cap: usize) -> Self {
        let c = cap.max(1);
        let mut buf = Vec::with_capacity(c);
        for _ in 0..c {
            buf.push(None);
        }
        Self {
            buf,
            head: 0,
            tail: 0,
            len: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn is_full(&self) -> bool {
        self.len == self.buf.len()
    }

    pub fn push(&mut self, item: T) -> Result<(), T> {
        if self.is_full() {
            return Err(item);
        }
        self.buf[self.tail] = Some(item);
        self.tail = (self.tail + 1) % self.buf.len();
        self.len += 1;
        Ok(())
    }

    pub fn pop(&mut self) -> Option<T> {
        if self.is_empty() {
            return None;
        }
        let item = self.buf[self.head].take();
        self.head = (self.head + 1) % self.buf.len();
        self.len -= 1;
        item
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xarray_marks_sparse_ids_dma_pool_range_alloc_and_jhash() {
        let mut xa = XArray::new();
        xa.store(10, "page10");
        xa.store(42, "page42");
        assert!(xa.set_mark(10, XMark::Dirty));
        assert!(xa.is_marked(10, XMark::Dirty));
        assert_eq!(xa.marked_indices(XMark::Dirty), vec![10]);
        xa.clear_mark(10, XMark::Dirty);
        assert!(xa.marked_indices(XMark::Dirty).is_empty());

        let mut ids = SparseIdAlloc::new(3, 100);
        let a = ids.alloc().unwrap();
        let b = ids.alloc().unwrap();
        assert_eq!((a, b), (3, 4));
        ids.free(3);
        assert_eq!(ids.alloc(), Some(3));

        let mut pool = DmaPool::new(0x10_0000, 4096, 128);
        let (s0, a0) = pool.alloc().unwrap();
        let (s1, a1) = pool.alloc().unwrap();
        assert_eq!(a1 - a0, 128);
        assert!(pool.free(s0) && pool.free(s1));

        let mut ra = RangeAlloc::new(0x1000, 0x10000);
        let r1 = ra.alloc_aligned(0x2000, 0x1000).unwrap();
        let r2 = ra.alloc_aligned(0x3000, 0x1000).unwrap();
        assert_eq!(r1, (0x1000, 0x3000));
        assert_eq!(r2, (0x3000, 0x6000));
        ra.free_range(r1.0, r1.1);
        ra.free_range(r2.0, r2.1);
        assert_eq!(ra.free_bytes(), 0xF000);

        assert_ne!(jhash_bytes(b"ext2", 0), jhash_bytes(b"exfat", 0));

        let mut rb = RingBuffer::with_capacity(2);
        assert!(rb.push(10).is_ok());
        assert!(rb.push(20).is_ok());
        assert!(rb.push(30).is_err());
        assert_eq!(rb.pop(), Some(10));
        assert_eq!(rb.pop(), Some(20));

        // Regression: max_id == u32::MAX must never infinite-loop!
        let mut edge = SparseIdAlloc::new(u32::MAX, u32::MAX);
        assert_eq!(edge.alloc(), Some(u32::MAX));
        assert_eq!(edge.alloc(), None);
    }
}
