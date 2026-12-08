// SPDX-License-Identifier: GPL-3.0-only

//! OSTD-Modeled Typed & Untyped Physical Frame Management (`ammqr-hal::frame`).
//!
//! Confines raw physical frame ownership behind reference-counted `Frame<M>`,
//! exclusive `UniqueFrame<M>`, and untyped user/DMA `UFrame` / `USegment`
//! wrappers backed by a lock-free `MetaSlot` table (`Features #1 & #2`).
//!
//! Upholds Asterinas OSTD's core soundness boundary: untyped memory (`UFrame` /
//! `USegment`) can ONLY be accessed via fallible byte-copy helpers (`read_bytes`
//! / `write_bytes`), never aliased as safe Rust `&mut T` references.

use core::marker::PhantomData;
use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering};

use crate::mm::{PAGE_SIZE, alloc_dma_page, free_dma_page, read_frame, write_frame, zero_frame};

const MAX_TRACKED_FRAMES: usize = 4096;

const KIND_FREE: u8 = 0;
const KIND_KERNEL: u8 = 1;
const KIND_USER_UNTYPED: u8 = 2;
const KIND_PAGETABLE: u8 = 3;

/// Per-frame lock-free metadata slot tracking physical address, refcount, and kind.
struct MetaSlot {
    paddr: AtomicU64,
    refcount: AtomicU32,
    kind: AtomicU8,
}

impl MetaSlot {
    const fn empty() -> Self {
        Self {
            paddr: AtomicU64::new(0),
            refcount: AtomicU32::new(0),
            kind: AtomicU8::new(KIND_FREE),
        }
    }
}

static META_TABLE: [MetaSlot; MAX_TRACKED_FRAMES] =
    [const { MetaSlot::empty() }; MAX_TRACKED_FRAMES];
static ALLOCATED_COUNT: AtomicU64 = AtomicU64::new(0);
static DROPPED_COUNT: AtomicU64 = AtomicU64::new(0);

/// Marker trait describing the type classification of a physical frame.
pub trait FrameMeta: Copy + 'static {
    const KIND: u8;
}

/// Typed kernel-owned physical frame metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KernelMeta;
impl FrameMeta for KernelMeta {
    const KIND: u8 = KIND_KERNEL;
}

/// Untyped user-space or DMA-accessible physical frame metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserMeta;
impl FrameMeta for UserMeta {
    const KIND: u8 = KIND_USER_UNTYPED;
}

/// Hardware page-table frame metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageTableMeta;
impl FrameMeta for PageTableMeta {
    const KIND: u8 = KIND_PAGETABLE;
}

fn register_slot(paddr: u64, kind: u8) -> Option<usize> {
    let start = ((paddr >> 12) as usize) % MAX_TRACKED_FRAMES;
    for probe in 0..MAX_TRACKED_FRAMES {
        let idx = (start + probe) % MAX_TRACKED_FRAMES;
        let slot = &META_TABLE[idx];
        if slot
            .kind
            .compare_exchange(KIND_FREE, kind, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            slot.paddr.store(paddr, Ordering::Release);
            slot.refcount.store(1, Ordering::Release);
            ALLOCATED_COUNT.fetch_add(1, Ordering::Relaxed);
            return Some(idx);
        }
    }
    None
}

/// Exclusively owned typed physical 4 KiB frame (`UniqueFrame<M>`).
#[derive(Debug)]
pub struct UniqueFrame<M: FrameMeta> {
    slot_idx: usize,
    paddr: u64,
    _meta: PhantomData<M>,
}

impl<M: FrameMeta> UniqueFrame<M> {
    /// Allocates one zeroed 4 KiB physical frame with exclusive ownership (`refcount == 1`).
    pub fn alloc_zeroed() -> Option<Self> {
        let (paddr, _) = alloc_dma_page()?;
        let Some(slot_idx) = register_slot(paddr, M::KIND) else {
            free_dma_page(paddr);
            return None;
        };
        Some(Self {
            slot_idx,
            paddr,
            _meta: PhantomData,
        })
    }

    pub fn paddr(&self) -> u64 {
        self.paddr
    }

    pub fn refcount(&self) -> u32 {
        META_TABLE[self.slot_idx].refcount.load(Ordering::Acquire)
    }

    pub fn read_bytes(&self, offset: usize, dst: &mut [u8]) -> bool {
        if offset.saturating_add(dst.len()) > PAGE_SIZE {
            return false;
        }
        read_frame(self.paddr, offset, dst)
    }

    pub fn write_bytes(&mut self, offset: usize, src: &[u8]) -> bool {
        if offset.saturating_add(src.len()) > PAGE_SIZE {
            return false;
        }
        write_frame(self.paddr, offset, src)
    }

    /// Converts exclusive ownership into a reference-counted shared `Frame<M>`.
    pub fn into_shared(self) -> Frame<M> {
        let f = Frame {
            slot_idx: self.slot_idx,
            paddr: self.paddr,
            _meta: PhantomData,
        };
        core::mem::forget(self);
        f
    }
}

impl<M: FrameMeta> Drop for UniqueFrame<M> {
    fn drop(&mut self) {
        let slot = &META_TABLE[self.slot_idx];
        zero_frame(self.paddr);
        slot.refcount.store(0, Ordering::Release);
        slot.paddr.store(0, Ordering::Release);
        slot.kind.store(KIND_FREE, Ordering::Release);
        free_dma_page(self.paddr);
        DROPPED_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

/// Reference-counted shared physical 4 KiB frame (`Frame<M>`).
#[derive(Debug)]
pub struct Frame<M: FrameMeta> {
    slot_idx: usize,
    paddr: u64,
    _meta: PhantomData<M>,
}

impl<M: FrameMeta> Frame<M> {
    pub fn alloc_zeroed() -> Option<Self> {
        UniqueFrame::<M>::alloc_zeroed().map(UniqueFrame::into_shared)
    }

    pub fn paddr(&self) -> u64 {
        self.paddr
    }

    pub fn refcount(&self) -> u32 {
        META_TABLE[self.slot_idx].refcount.load(Ordering::Acquire)
    }

    pub fn kind(&self) -> u8 {
        M::KIND
    }

    pub fn read_bytes(&self, offset: usize, dst: &mut [u8]) -> bool {
        if offset.saturating_add(dst.len()) > PAGE_SIZE {
            return false;
        }
        read_frame(self.paddr, offset, dst)
    }

    /// Attempts to reclaim exclusive `UniqueFrame<M>` if `refcount == 1`.
    pub fn try_into_unique(self) -> Result<UniqueFrame<M>, Self> {
        if self.refcount() == 1 {
            let u = UniqueFrame {
                slot_idx: self.slot_idx,
                paddr: self.paddr,
                _meta: PhantomData,
            };
            core::mem::forget(self);
            Ok(u)
        } else {
            Err(self)
        }
    }
}

impl<M: FrameMeta> Clone for Frame<M> {
    fn clone(&self) -> Self {
        META_TABLE[self.slot_idx]
            .refcount
            .fetch_add(1, Ordering::AcqRel);
        Self {
            slot_idx: self.slot_idx,
            paddr: self.paddr,
            _meta: PhantomData,
        }
    }
}

impl<M: FrameMeta> Drop for Frame<M> {
    fn drop(&mut self) {
        let slot = &META_TABLE[self.slot_idx];
        let prev = slot.refcount.fetch_sub(1, Ordering::AcqRel);
        if prev == 1 {
            zero_frame(self.paddr);
            slot.paddr.store(0, Ordering::Release);
            slot.kind.store(KIND_FREE, Ordering::Release);
            free_dma_page(self.paddr);
            DROPPED_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Untyped user/DMA-accessible physical frame (`UFrame` — OSTD soundness boundary).
pub type UFrame = Frame<UserMeta>;

impl Frame<UserMeta> {
    /// Shared-reference byte writes are strictly confined to untyped `UFrame` (`UserMeta`)
    /// so typed kernel frames (`Frame<KernelMeta>`) cannot be mutated through `&self`.
    pub fn write_bytes(&self, offset: usize, src: &[u8]) -> bool {
        if offset.saturating_add(src.len()) > PAGE_SIZE {
            return false;
        }
        write_frame(self.paddr, offset, src)
    }
}

/// Fixed-capacity untyped multi-frame segment (`USegment`) for DMA & user scatter-gather buffers.
pub struct USegment<const N: usize> {
    frames: [Option<UFrame>; N],
    count: usize,
}

impl<const N: usize> USegment<N> {
    pub fn alloc_zeroed(count: usize) -> Option<Self> {
        if count == 0 || count > N {
            return None;
        }
        let mut frames: [Option<UFrame>; N] = [const { None }; N];
        for slot in frames.iter_mut().take(count) {
            *slot = Some(UFrame::alloc_zeroed()?);
        }
        Some(Self { frames, count })
    }

    pub fn frame_count(&self) -> usize {
        self.count
    }

    pub fn byte_len(&self) -> usize {
        self.count * PAGE_SIZE
    }

    pub fn read_bytes(&self, mut offset: usize, dst: &mut [u8]) -> bool {
        if offset.saturating_add(dst.len()) > self.byte_len() {
            return false;
        }
        let mut done = 0usize;
        while done < dst.len() {
            let fi = offset / PAGE_SIZE;
            let page_off = offset % PAGE_SIZE;
            let take = (PAGE_SIZE - page_off).min(dst.len() - done);
            let Some(f) = self.frames[fi].as_ref() else {
                return false;
            };
            if !f.read_bytes(page_off, &mut dst[done..done + take]) {
                return false;
            }
            done += take;
            offset += take;
        }
        true
    }

    pub fn write_bytes(&self, mut offset: usize, src: &[u8]) -> bool {
        if offset.saturating_add(src.len()) > self.byte_len() {
            return false;
        }
        let mut done = 0usize;
        while done < src.len() {
            let fi = offset / PAGE_SIZE;
            let page_off = offset % PAGE_SIZE;
            let take = (PAGE_SIZE - page_off).min(src.len() - done);
            let Some(f) = self.frames[fi].as_ref() else {
                return false;
            };
            if !f.write_bytes(page_off, &src[done..done + take]) {
                return false;
            }
            done += take;
            offset += take;
        }
        true
    }
}

/// Returns `(total_allocated, total_dropped)` frame lifecycle telemetry.
pub fn stats() -> (u64, u64) {
    (
        ALLOCATED_COUNT.load(Ordering::Relaxed),
        DROPPED_COUNT.load(Ordering::Relaxed),
    )
}
