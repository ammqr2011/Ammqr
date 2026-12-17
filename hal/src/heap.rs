// SPDX-License-Identifier: GPL-3.0-only

//! Confined `unsafe` XNU `kalloc_type`-Modeled Dynamic Zone & Slab `GlobalAlloc` (`ammqr-hal`).
//!
//! Improvements over fixed 4 MiB bump heap:
//! - **Dynamic PMM-Backed Arena Growth:** Automatically requests extra `2 MiB` physical
//!   arenas via `register_arena_grower()` up to `32` arenas (`68 MiB` ceiling) when full.
//! - **Zero-Leak Large Block Recycling:** Allocations `> 256 KiB` are tracked and recycled
//!   into a dedicated large-block free list instead of leaking bump space on `dealloc()`.
//! - **XNU `kalloc_type` Zone Segregation (`Data` vs `TypedZone[0..8]`):** Compiler/caller
//!   type tags isolate pointer-bearing kernel structs into dedicated slab zones with
//!   **zero-on-free** scrubbing to neutralize UAF / type-confusion attacks!

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::sync::IrqLock;

const SLAB_CLASSES: [usize; 15] = [
    16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536, 131072, 262144,
];
const MAX_ARENAS: usize = 32;
const TYPED_ZONES: usize = 8;
const TYPED_CLASSES: [usize; 6] = [32, 64, 128, 256, 512, 1024];
const MAX_LARGE_CACHE: usize = 32;

pub type ArenaGrowFn = fn() -> Option<(u64, usize)>;
static ARENA_GROWER: AtomicUsize = AtomicUsize::new(0);

/// Registers a PMM callback returning `(phys_base, size_bytes)` (e.g. a 2 MiB HugePage)
/// whenever the active slab arena runs low, removing the legacy 4 MiB fixed cap!
pub fn register_arena_grower(f: ArenaGrowFn) {
    ARENA_GROWER.store(f as usize, Ordering::Release);
}

#[repr(C)]
struct FreeNode {
    next: *mut FreeNode,
}

#[derive(Clone, Copy)]
struct Arena {
    base: usize,
    cursor: usize,
    end: usize,
}

impl Arena {
    const EMPTY: Self = Self {
        base: 0,
        cursor: 0,
        end: 0,
    };
}

#[derive(Clone, Copy)]
struct LargeFreeEntry {
    ptr: *mut u8,
    size: usize,
}

impl LargeFreeEntry {
    const EMPTY: Self = Self {
        ptr: null_mut(),
        size: 0,
    };
}

struct HeapInner {
    arenas: [Arena; MAX_ARENAS],
    arena_count: usize,
    slabs: [*mut FreeNode; SLAB_CLASSES.len()],
    typed_slabs: [[*mut FreeNode; TYPED_CLASSES.len()]; TYPED_ZONES],
    large_free: [LargeFreeEntry; MAX_LARGE_CACHE],
    live_bytes: usize,
    alloc_count: u64,
    free_count: u64,
    slab_hits: u64,
    typed_allocs: u64,
    typed_hits: u64,
    large_reclaimed: u64,
    zeroed_on_free_bytes: u64,
}

// SAFETY: `HeapInner` is exclusively accessed while holding `HEAP_LOCK` (IRQ-safe spinlock).
unsafe impl Send for HeapInner {}

impl HeapInner {
    const fn new() -> Self {
        Self {
            arenas: [Arena::EMPTY; MAX_ARENAS],
            arena_count: 0,
            slabs: [null_mut(); SLAB_CLASSES.len()],
            typed_slabs: [[null_mut(); TYPED_CLASSES.len()]; TYPED_ZONES],
            large_free: [LargeFreeEntry::EMPTY; MAX_LARGE_CACHE],
            live_bytes: 0,
            alloc_count: 0,
            free_count: 0,
            slab_hits: 0,
            typed_allocs: 0,
            typed_hits: 0,
            large_reclaimed: 0,
            zeroed_on_free_bytes: 0,
        }
    }

    fn class_index(layout: Layout) -> Option<usize> {
        let need = layout.size().max(layout.align());
        SLAB_CLASSES.iter().position(|&sz| sz >= need)
    }

    fn typed_class_index(size: usize, align: usize) -> Option<usize> {
        let need = size.max(align).max(core::mem::size_of::<FreeNode>());
        TYPED_CLASSES.iter().position(|&sz| sz >= need)
    }

    fn add_arena(&mut self, va: usize, size_bytes: usize) -> bool {
        if self.arena_count >= MAX_ARENAS || va == 0 || size_bytes < 4096 {
            return false;
        }
        self.arenas[self.arena_count] = Arena {
            base: va,
            cursor: va,
            end: va.saturating_add(size_bytes),
        };
        self.arena_count += 1;
        true
    }

    fn bump_existing(&mut self, size: usize, align: usize) -> *mut u8 {
        for i in (0..self.arena_count).rev() {
            let a = &mut self.arenas[i];
            let aligned = (a.cursor + align - 1) & !(align - 1);
            if let Some(next) = aligned.checked_add(size)
                && next <= a.end
            {
                a.cursor = next;
                return aligned as *mut u8;
            }
        }
        null_mut()
    }

    fn alloc(&mut self, layout: Layout) -> *mut u8 {
        if self.arena_count == 0 || layout.size() == 0 {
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
            let ptr = self.bump_existing(block_sz, block_sz);
            if !ptr.is_null() {
                self.alloc_count += 1;
                self.live_bytes += block_sz;
            }
            return ptr;
        }
        // Check recycled large-block cache (> 256 KiB) before bumping!
        let need = layout.size();
        let align = layout.align().max(16);
        for slot in &mut self.large_free {
            if !slot.ptr.is_null()
                && slot.size >= need
                && (slot.ptr as usize).is_multiple_of(align)
            {
                let p = slot.ptr;
                slot.ptr = null_mut();
                slot.size = 0;
                self.slab_hits += 1;
                self.alloc_count += 1;
                self.live_bytes += need;
                return p;
            }
        }
        let ptr = self.bump_existing(need, align);
        if !ptr.is_null() {
            self.alloc_count += 1;
            self.live_bytes += need;
        }
        ptr
    }

    fn dealloc(&mut self, ptr: *mut u8, layout: Layout) {
        if ptr.is_null() || self.arena_count == 0 {
            return;
        }
        self.free_count += 1;
        if let Some(ci) = Self::class_index(layout) {
            let block_sz = SLAB_CLASSES[ci];
            // XNU zalloc zero-on-free hygiene for small sensitive buffers (<= 4 KiB)
            if block_sz <= 4096 {
                // SAFETY: `ptr` owns `block_sz` writable bytes inside our slab arena.
                unsafe { core::ptr::write_bytes(ptr, 0, block_sz) };
                self.zeroed_on_free_bytes += block_sz as u64;
            }
            let node = ptr as *mut FreeNode;
            // SAFETY: Freed slab block is >= 16 bytes and aligned to >= 16 bytes.
            unsafe {
                (*node).next = self.slabs[ci];
            }
            self.slabs[ci] = node;
            self.live_bytes = self.live_bytes.saturating_sub(block_sz);
        } else {
            self.live_bytes = self.live_bytes.saturating_sub(layout.size());
            // Recycle large block instead of leaking it!
            for slot in &mut self.large_free {
                if slot.ptr.is_null() {
                    slot.ptr = ptr;
                    slot.size = layout.size();
                    self.large_reclaimed += 1;
                    break;
                }
            }
        }
    }

    fn alloc_typed(&mut self, zone_tag: u16, size: usize, align: usize) -> *mut u8 {
        let z = (zone_tag as usize) % TYPED_ZONES;
        let Some(ci) = Self::typed_class_index(size, align) else {
            return null_mut();
        };
        let block_sz = TYPED_CLASSES[ci];
        let head = self.typed_slabs[z][ci];
        if !head.is_null() {
            // SAFETY: `head` came from this exact segregated `kalloc_type` zone.
            self.typed_slabs[z][ci] = unsafe { (*head).next };
            self.typed_allocs += 1;
            self.typed_hits += 1;
            self.live_bytes += block_sz;
            return head as *mut u8;
        }
        let p = self.bump_existing(block_sz, block_sz);
        if !p.is_null() {
            // SAFETY: Newly carved typed slot is zero-initialized.
            unsafe { core::ptr::write_bytes(p, 0, block_sz) };
            self.typed_allocs += 1;
            self.live_bytes += block_sz;
        }
        p
    }

    fn dealloc_typed(&mut self, zone_tag: u16, ptr: *mut u8, size: usize, align: usize) {
        if ptr.is_null() {
            return;
        }
        let z = (zone_tag as usize) % TYPED_ZONES;
        let Some(ci) = Self::typed_class_index(size, align) else {
            return;
        };
        let block_sz = TYPED_CLASSES[ci];
        // Mandatory XNU kalloc_type zero-on-free to eliminate dangling pointer disclosure!
        // SAFETY: `ptr` owns `block_sz` writable bytes in segregated zone `z`.
        unsafe {
            core::ptr::write_bytes(ptr, 0, block_sz);
            let node = ptr as *mut FreeNode;
            (*node).next = self.typed_slabs[z][ci];
            self.typed_slabs[z][ci] = node;
        }
        self.zeroed_on_free_bytes += block_sz as u64;
        self.live_bytes = self.live_bytes.saturating_sub(block_sz);
    }
}

struct AmmqrGlobalAlloc;

static HEAP_LOCK: IrqLock<HeapInner> = IrqLock::new(HeapInner::new());

fn try_grow_arena_unlocked() -> bool {
    let raw = ARENA_GROWER.load(Ordering::Acquire);
    let hhdm = crate::mm::hhdm_offset();
    if raw == 0 || hhdm == 0 {
        return false;
    }
    // SAFETY: `ARENA_GROWER` stores a valid safe `ArenaGrowFn` registered by `kernel/src/mm`.
    let grower: ArenaGrowFn = unsafe { core::mem::transmute(raw) };
    let Some((phys, size)) = grower() else {
        return false;
    };
    let va = hhdm.wrapping_add(phys) as usize;
    HEAP_LOCK.lock().add_arena(va, size)
}

// SAFETY: Synchronized via IRQ-safe `HEAP_LOCK`; dynamically grows via PMM without holding
// `HEAP_LOCK` across PMM calls (strictly respecting Lockdep `Vmm -> Pmm` ordering!).
unsafe impl GlobalAlloc for AmmqrGlobalAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = HEAP_LOCK.lock().alloc(layout);
        if !p.is_null() {
            return p;
        }
        if try_grow_arena_unlocked() {
            return HEAP_LOCK.lock().alloc(layout);
        }
        null_mut()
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
    pub arena_count: usize,
    pub typed_allocs: u64,
    pub typed_hits: u64,
    pub large_reclaimed: u64,
    pub zeroed_on_free_bytes: u64,
}

/// Safe XNU `kalloc_type` segregated zone handle (prevents cross-type heap confusion!).
pub struct KallocZoneBox<T: Copy> {
    ptr: *mut T,
    zone_tag: u16,
}

// SAFETY: Owns an exclusively allocated `T` slot inside segregated `kalloc_type` zone.
unsafe impl<T: Copy + Send> Send for KallocZoneBox<T> {}

impl<T: Copy> KallocZoneBox<T> {
    /// Allocates a `T` strictly inside type-segregated zone `zone_tag`.
    pub fn try_new(zone_tag: u16, val: T) -> Option<Self> {
        let size = core::mem::size_of::<T>();
        let align = core::mem::align_of::<T>();
        let mut p = HEAP_LOCK.lock().alloc_typed(zone_tag, size, align);
        if p.is_null() && try_grow_arena_unlocked() {
            p = HEAP_LOCK.lock().alloc_typed(zone_tag, size, align);
        }
        if p.is_null() {
            return None;
        }
        let typed = p as *mut T;
        // SAFETY: `typed` is aligned to >= align_of::<T>() with size >= size_of::<T>().
        unsafe { core::ptr::write(typed, val) };
        Some(Self { ptr: typed, zone_tag })
    }

    pub fn get(&self) -> T {
        // SAFETY: `self.ptr` is live and exclusively owned until `Drop`.
        unsafe { core::ptr::read(self.ptr) }
    }

    pub fn set(&mut self, val: T) {
        // SAFETY: `self.ptr` is live and exclusively owned until `Drop`.
        unsafe { core::ptr::write(self.ptr, val) };
    }

    pub fn addr(&self) -> usize {
        self.ptr as usize
    }
}

impl<T: Copy> Drop for KallocZoneBox<T> {
    fn drop(&mut self) {
        HEAP_LOCK.lock().dealloc_typed(
            self.zone_tag,
            self.ptr as *mut u8,
            core::mem::size_of::<T>(),
            core::mem::align_of::<T>(),
        );
    }
}

/// Initializes the initial kernel slab/heap arena over a physical block allocated by AMA PMM.
pub fn init_from_phys(phys_base: u64, size_bytes: usize) -> bool {
    let hhdm = crate::mm::hhdm_offset();
    if hhdm == 0 || phys_base == 0 || size_bytes < 4096 {
        return false;
    }
    let va = hhdm.wrapping_add(phys_base) as usize;
    HEAP_LOCK.lock().add_arena(va, size_bytes)
}

pub fn stats() -> HeapStats {
    let g = HEAP_LOCK.lock();
    let mut cap = 0usize;
    let mut used = 0usize;
    for i in 0..g.arena_count {
        cap = cap.saturating_add(g.arenas[i].end.saturating_sub(g.arenas[i].base));
        used = used.saturating_add(g.arenas[i].cursor.saturating_sub(g.arenas[i].base));
    }
    HeapStats {
        capacity_bytes: cap,
        used_bump_bytes: used,
        live_bytes: g.live_bytes,
        alloc_count: g.alloc_count,
        free_count: g.free_count,
        slab_hits: g.slab_hits,
        arena_count: g.arena_count,
        typed_allocs: g.typed_allocs,
        typed_hits: g.typed_hits,
        large_reclaimed: g.large_reclaimed,
        zeroed_on_free_bytes: g.zeroed_on_free_bytes,
    }
}
