// SPDX-License-Identifier: GPL-3.0-only

//! Lock-free, zero-allocation Single-Producer Single-Consumer (`SpscRing`)
//! for interrupt-to-thread event delivery under `#![forbid(unsafe_code)]`.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// Fixed-capacity (`N`, must be power of two) lock-free SPSC ring of `u64` words.
/// Interrupt handlers push events without ever taking a lock or touching the heap.
pub struct SpscRingU64<const N: usize> {
    buf: [AtomicU64; N],
    head: AtomicUsize,
    tail: AtomicUsize,
    dropped: AtomicU64,
}

impl<const N: usize> Default for SpscRingU64<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> SpscRingU64<N> {
    pub const fn new() -> Self {
        Self {
            buf: [const { AtomicU64::new(0) }; N],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            dropped: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn capacity(&self) -> usize {
        N - 1
    }

    pub fn push(&self, value: u64) -> bool {
        let mask = N - 1;
        let tail = self.tail.load(Ordering::Relaxed);
        let next = (tail + 1) & mask;
        if next == self.head.load(Ordering::Acquire) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        self.buf[tail].store(value, Ordering::Relaxed);
        self.tail.store(next, Ordering::Release);
        true
    }

    pub fn pop(&self) -> Option<u64> {
        let mask = N - 1;
        let head = self.head.load(Ordering::Relaxed);
        if head == self.tail.load(Ordering::Acquire) {
            return None;
        }
        let val = self.buf[head].load(Ordering::Relaxed);
        self.head.store((head + 1) & mask, Ordering::Release);
        Some(val)
    }

    pub fn len(&self) -> usize {
        let mask = N - 1;
        self.tail
            .load(Ordering::Acquire)
            .wrapping_sub(self.head.load(Ordering::Acquire))
            & mask
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spsc_fifo_and_backpressure() {
        let r = SpscRingU64::<8>::new();
        assert!(r.is_empty());
        for i in 1..=7u64 {
            assert!(r.push(i * 10));
        }
        assert!(!r.push(999));
        assert_eq!(r.dropped(), 1);
        for i in 1..=7u64 {
            assert_eq!(r.pop(), Some(i * 10));
        }
        assert_eq!(r.pop(), None);
    }
}
