// SPDX-License-Identifier: GPL-3.0-only

//! Confined `unsafe` Kernel Slab + Free-List `GlobalAlloc` inside `ammqr-hal`.
//!
//! Size classes (`16, 32, 64, 128, 256, 512, 1024, 2048 B`) serve small kernel
//! objects in `O(1)` without fragmentation; larger blocks carve from the
//! AMA-provisioned heap region. Exposes safe `heap::init` and `heap::stats`
//! to the `#![forbid(unsafe_code)]` kernel.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::null_mut;

use crate::sync::IrqLock;

const SLAB_CLASSES: [usize; 15] = [
    16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536, 131072, 262144,
];

#[repr(C)]
struct FreeNode {
    next: *mut FreeNode,
}

struct HeapInner {
    base: usize,
    cursor: usize,
    end: usize,
    slabs: [*mut FreeNode; SLAB_CLASSES.len()],
    live_bytes: usize,
    alloc_count: u64,
    free_count: u64,
    slab_hits: u64,
}

// SAFETY: `HeapInner` is exclusively accessed while holding `HEAP_LOCK` (IRQ-safe spinlock).
unsafe impl Send for HeapInner {}

impl HeapInner {
    const fn new() -> Self {
        Self {
            base: 0,
            cursor: 0,
            end: 0,
            slabs: [null_mut(); SLAB_CLASSES.len()],
            live_bytes: 0,
            alloc_count: 0,
            free_count: 0,
            slab_hits: 0,
        }
    }

    fn class_index(layout: Layout) -> Option<usize> {
        let need = layout.size().max(layout.align());
        SLAB_CLASSES.iter().position(|&sz| sz >= need)
    }

    fn bump(&mut self, size: usize, align: usize) -> *mut u8 {
        let aligned = (self.cursor + align - 1) & !(align - 1);
        let next = match aligned.checked_add(size) {
            Some(v) if v <= self.end => v,
            _ => return null_mut(),
        };
        self.cursor = next;
        aligned as *mut u8
    }

    fn alloc(&mut self, layout: Layout) -> *mut u8 {
        if self.base == 0 || layout.size() == 0 {
            return null_mut();
        }
        if let Some(ci) = Self::class_index(layout) {
            let head = self.slabs[ci];
            let block_sz = SLAB_CLASSES[ci];
            if !head.is_null() {
                // SAFETY: `head` was previously returned by `bump` with alignment >= align_of::<FreeNode>().
                self.slabs[ci] = unsafe { (*head).next };
                self.slab_hits += 1;
                self.alloc_count += 1;
                self.live_bytes += block_sz;
                return head as *mut u8;
            }
            let ptr = self.bump(block_sz, block_sz);
            if !ptr.is_null() {
                self.alloc_count += 1;
                self.live_bytes += block_sz;
            }
            return ptr;
        }
        let ptr = self.bump(layout.size(), layout.align().max(16));
        if !ptr.is_null() {
            self.alloc_count += 1;
            self.live_bytes += layout.size();
        }
        ptr
    }

    fn dealloc(&mut self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() || self.base == 0 {
            return;
        }
        self.free_count += 1;
        if let Some(ci) = Self::class_index(layout) {
            let block_sz = SLAB_CLASSES[ci];
            let node = ptr as *mut FreeNode;
            // SAFETY: Freed slab block is >= 16 bytes and aligned to >= 16 bytes.
            unsafe {
                (*node).next = self.slabs[ci];
            }
            self.slabs[ci] = node;
            self.live_bytes = self.live_bytes.saturating_sub(block_sz);
        } else {
            self.live_bytes = self.live_bytes.saturating_sub(layout.size());
        }
    }
}

struct AmmqrGlobalAlloc;

static HEAP_LOCK: IrqLock<HeapInner> = IrqLock::new(HeapInner::new());

// SAFETY: Synchronized via IRQ-safe `HEAP_LOCK`; returned pointers satisfy
// `layout.size()` and `layout.align()` within the AMA-provisioned HHDM range.
unsafe impl GlobalAlloc for AmmqrGlobalAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HEAP_LOCK.lock().alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        HEAP_LOCK.lock().dealloc(ptr, layout);
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: AmmqrGlobalAlloc = AmmqrGlobalAlloc;

#[derive(Clone, Copy, Debug)]
pub struct HeapStats {
    pub capacity_bytes: usize,
    pub used_bump_bytes: usize,
    pub live_bytes: usize,
    pub alloc_count: u64,
    pub free_count: u64,
    pub slab_hits: u64,
}

/// Initializes the kernel slab/heap arena over a physical block allocated by AMA PMM.
pub fn init_from_phys(phys_base: u64, size_bytes: usize) -> bool {
    let hhdm = crate::mm::hhdm_offset();
    if hhdm == 0 || phys_base == 0 || size_bytes < 4096 {
        return false;
    }
    let va = hhdm.wrapping_add(phys_base) as usize;
    let mut g = HEAP_LOCK.lock();
    g.base = va;
    g.cursor = va;
    g.end = va.saturating_add(size_bytes);
    true
}

pub fn stats() -> HeapStats {
    let g = HEAP_LOCK.lock();
    HeapStats {
        capacity_bytes: g.end.saturating_sub(g.base),
        used_bump_bytes: g.cursor.saturating_sub(g.base),
        live_bytes: g.live_bytes,
        alloc_count: g.alloc_count,
        free_count: g.free_count,
        slab_hits: g.slab_hits,
    }
}
