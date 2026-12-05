// SPDX-License-Identifier: GPL-3.0-only

//! The program's global allocator: a first-fit free list over memory from
//! the `ALLOC_PAGES` system call. Programs are single-threaded, so it needs
//! no locking.

use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::ptr::{NonNull, null_mut};

use crate::sys;

const GRANULE: usize = 16;
const CHUNK_PAGES: usize = 64;

struct Block {
    size: usize,
    next: Option<NonNull<Block>>,
}

struct Heap {
    head: Option<NonNull<Block>>,
}

struct Allocator(UnsafeCell<Heap>);

// SAFETY: Ammqr programs are single-threaded.
unsafe impl Sync for Allocator {}

#[global_allocator]
static ALLOCATOR: Allocator = Allocator(UnsafeCell::new(Heap { head: None }));

const fn align_up(x: usize, a: usize) -> usize {
    (x + a - 1) & !(a - 1)
}

impl Heap {
    /// Inserts a free block in address order, merging neighbours.
    unsafe fn insert(&mut self, addr: usize, size: usize) {
        // SAFETY: every list node is a free block owned by the allocator.
        unsafe {
            let mut prev: Option<NonNull<Block>> = None;
            let mut cur = self.head;
            while let Some(c) = cur {
                if c.as_ptr() as usize > addr {
                    break;
                }
                prev = cur;
                cur = (*c.as_ptr()).next;
            }
            let new = addr as *mut Block;
            new.write(Block { size, next: cur });
            if let Some(c) = cur
                && addr + size == c.as_ptr() as usize
            {
                (*new).size += (*c.as_ptr()).size;
                (*new).next = (*c.as_ptr()).next;
            }
            match prev {
                Some(p) if p.as_ptr() as usize + (*p.as_ptr()).size == addr => {
                    (*p.as_ptr()).size += (*new).size;
                    (*p.as_ptr()).next = (*new).next;
                }
                Some(p) => (*p.as_ptr()).next = NonNull::new(new),
                None => self.head = NonNull::new(new),
            }
        }
    }

    unsafe fn alloc(&mut self, size: usize, align: usize) -> *mut u8 {
        let size = align_up(size.max(GRANULE), GRANULE);
        let align = align.max(GRANULE);
        for _ in 0..2 {
            // SAFETY: every list node is a free block owned by the allocator.
            unsafe {
                let mut prev: Option<NonNull<Block>> = None;
                let mut cur = self.head;
                while let Some(c) = cur {
                    let start = c.as_ptr() as usize;
                    let end = start + (*c.as_ptr()).size;
                    let a = align_up(start, align);
                    if a + size <= end {
                        let next = (*c.as_ptr()).next;
                        match prev {
                            Some(p) => (*p.as_ptr()).next = next,
                            None => self.head = next,
                        }
                        if a > start {
                            self.insert(start, a - start);
                        }
                        if end > a + size {
                            self.insert(a + size, end - a - size);
                        }
                        return a as *mut u8;
                    }
                    prev = cur;
                    cur = (*c.as_ptr()).next;
                }
                // Grow: ask the kernel for more pages.
                let pages = (size + align).div_ceil(4096).max(CHUNK_PAGES);
                let addr = sys::syscall1(sys::ALLOC_PAGES, pages as u64);
                if addr <= 0 {
                    return null_mut();
                }
                self.insert(addr as usize, pages * 4096);
            }
        }
        null_mut()
    }
}

// SAFETY: blocks are disjoint and correctly aligned; single-threaded use.
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: single-threaded, so this is the only reference.
        unsafe { (*self.0.get()).alloc(layout.size(), layout.align()) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from `alloc` with this layout.
        unsafe {
            (*self.0.get()).insert(ptr as usize, align_up(layout.size().max(GRANULE), GRANULE))
        }
    }
}
