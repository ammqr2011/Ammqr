// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **In-RAM VM Compressor (`osfmk/vm/vm_compressor.c`)** with Packed
//! `C-Segments` (`#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Under memory pressure, cold anonymous user pages (4 KiB or 16 KiB) are compressed
//! via `ammqr_core::mm::lz4` and packed sequentially into 64 KiB `CSegment` slabs,
//! releasing their full physical frames back to the PMM while recording a compact
//! `CompressorSlot { seg_id, slot_idx }`. When the user process later faults on that VA
//! (`#PF` / AArch64 Data Abort), `decompress_and_free()` transparently restores the exact
//! original bytes into a fresh physical frame!

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use crate::mm::lz4;

pub const CSEG_CAPACITY_BYTES: usize = 64 * 1024;
pub const PAGE_4K: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CompressorSlot {
    pub seg_id: u32,
    pub slot_idx: u16,
}

#[derive(Clone, Copy, Debug)]
struct SlotMeta {
    offset: u32,
    comp_len: u32,
    orig_len: u32,
    raw_stored: bool, // True when page was incompressible -> stored raw
    live: bool,
}

#[derive(Clone, Debug)]
struct CSegment {
    data: Vec<u8>,
    slots: Vec<SlotMeta>,
    live_count: usize,
}

impl CSegment {
    fn new() -> Self {
        Self {
            data: Vec::with_capacity(4096),
            slots: Vec::new(),
            live_count: 0,
        }
    }

    fn remaining(&self) -> usize {
        CSEG_CAPACITY_BYTES.saturating_sub(self.data.len())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VmCompressorStats {
    pub active_segments: usize,
    pub live_pages: u64,
    pub original_bytes: u64,
    pub compressed_bytes: u64,
    pub compress_ops: u64,
    pub decompress_ops: u64,
    pub segments_reclaimed: u64,
}

impl VmCompressorStats {
    /// Returns compression ratio in permille (e.g. `250` = compressed to 25.0% of original).
    pub fn ratio_permille(&self) -> u32 {
        if self.original_bytes == 0 {
            return 1000;
        }
        ((self.compressed_bytes as u128 * 1000) / (self.original_bytes as u128)) as u32
    }
}

/// Packed C-Segment In-RAM VM Compressor Pool.
#[derive(Clone, Debug, Default)]
pub struct VmCompressorPool {
    segments: BTreeMap<u32, CSegment>,
    active_seg_id: Option<u32>,
    next_seg_id: u32,
    live_pages: u64,
    original_bytes: u64,
    compressed_bytes: u64,
    compress_ops: u64,
    decompress_ops: u64,
    segments_reclaimed: u64,
}

impl VmCompressorPool {
    pub const fn new() -> Self {
        Self {
            segments: BTreeMap::new(),
            active_seg_id: None,
            next_seg_id: 1,
            live_pages: 0,
            original_bytes: 0,
            compressed_bytes: 0,
            compress_ops: 0,
            decompress_ops: 0,
            segments_reclaimed: 0,
        }
    }

    /// Compresses `page` (e.g. 4096 B or 16384 B) into the active packed `CSegment`,
    /// returning a compact `CompressorSlot` handle suitable for PTE/VMA swap metadata.
    pub fn compress_page(&mut self, page: &[u8]) -> Option<CompressorSlot> {
        if page.is_empty() || page.len() > 65536 {
            return None;
        }
        let mut scratch = vec![0u8; page.len() + 64];
        let (payload, raw_stored): (&[u8], bool) = match lz4::compress_block(page, &mut scratch) {
            Some(n) if n > 0 && n < page.len().saturating_sub(64) => (&scratch[..n], false),
            _ => (page, true),
        };

        let need_new = match self.active_seg_id.and_then(|id| self.segments.get(&id)) {
            Some(seg) => seg.remaining() < payload.len() || seg.slots.len() >= u16::MAX as usize,
            None => true,
        };
        let seg_id = if need_new {
            let id = self.next_seg_id;
            self.next_seg_id = self.next_seg_id.saturating_add(1);
            self.segments.insert(id, CSegment::new());
            self.active_seg_id = Some(id);
            id
        } else {
            self.active_seg_id?
        };

        let seg = self.segments.get_mut(&seg_id)?;
        let offset = seg.data.len() as u32;
        seg.data.extend_from_slice(payload);
        let slot_idx = seg.slots.len() as u16;
        seg.slots.push(SlotMeta {
            offset,
            comp_len: payload.len() as u32,
            orig_len: page.len() as u32,
            raw_stored,
            live: true,
        });
        seg.live_count += 1;

        self.live_pages += 1;
        self.compress_ops += 1;
        self.original_bytes += page.len() as u64;
        self.compressed_bytes += payload.len() as u64;
        Some(CompressorSlot { seg_id, slot_idx })
    }

    /// Decompresses `slot` into `out` (returns exact decompressed byte count) and frees
    /// the slot; automatically reclaims the entire `CSegment` when its last live page leaves!
    pub fn decompress_and_free(&mut self, slot: CompressorSlot, out: &mut [u8]) -> Option<usize> {
        let (written, orig_len, comp_len, empty_seg) = {
            let seg = self.segments.get_mut(&slot.seg_id)?;
            let meta = seg.slots.get_mut(slot.slot_idx as usize)?;
            if !meta.live || (meta.orig_len as usize) > out.len() {
                return None;
            }
            let start = meta.offset as usize;
            let end = start.checked_add(meta.comp_len as usize)?;
            let src = seg.data.get(start..end)?;
            let n = if meta.raw_stored {
                out[..src.len()].copy_from_slice(src);
                src.len()
            } else {
                lz4::decompress_block(src, &mut out[..meta.orig_len as usize])?
            };
            meta.live = false;
            seg.live_count = seg.live_count.saturating_sub(1);
            (n, meta.orig_len as u64, meta.comp_len as u64, seg.live_count == 0)
        };

        self.live_pages = self.live_pages.saturating_sub(1);
        self.original_bytes = self.original_bytes.saturating_sub(orig_len);
        self.compressed_bytes = self.compressed_bytes.saturating_sub(comp_len);
        self.decompress_ops += 1;

        if empty_seg {
            self.segments.remove(&slot.seg_id);
            if self.active_seg_id == Some(slot.seg_id) {
                self.active_seg_id = None;
            }
            self.segments_reclaimed += 1;
        }
        Some(written)
    }

    /// Drops a compressed slot without decompressing (e.g. process `exit()` / `munmap()`).
    pub fn discard_slot(&mut self, slot: CompressorSlot) -> bool {
        let Some(seg) = self.segments.get_mut(&slot.seg_id) else {
            return false;
        };
        let Some(meta) = seg.slots.get_mut(slot.slot_idx as usize) else {
            return false;
        };
        if !meta.live {
            return false;
        }
        meta.live = false;
        let orig = meta.orig_len as u64;
        let comp = meta.comp_len as u64;
        seg.live_count = seg.live_count.saturating_sub(1);
        let empty = seg.live_count == 0;
        self.live_pages = self.live_pages.saturating_sub(1);
        self.original_bytes = self.original_bytes.saturating_sub(orig);
        self.compressed_bytes = self.compressed_bytes.saturating_sub(comp);
        if empty {
            self.segments.remove(&slot.seg_id);
            if self.active_seg_id == Some(slot.seg_id) {
                self.active_seg_id = None;
            }
            self.segments_reclaimed += 1;
        }
        true
    }

    pub fn stats(&self) -> VmCompressorStats {
        VmCompressorStats {
            active_segments: self.segments.len(),
            live_pages: self.live_pages,
            original_bytes: self.original_bytes,
            compressed_bytes: self.compressed_bytes,
            compress_ops: self.compress_ops,
            decompress_ops: self.decompress_ops,
            segments_reclaimed: self.segments_reclaimed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_pack_decompress_and_reclaim_csegment() {
        let mut pool = VmCompressorPool::new();
        let mut page_a = vec![0u8; PAGE_4K];
        for (i, b) in page_a.iter_mut().enumerate() {
            *b = if i < 2048 { (i % 16) as u8 } else { 0xCC };
        }
        let mut page_b = vec![0x42u8; PAGE_4K];
        page_b[100..120].copy_from_slice(b"AMMQR_XNU_COMPRESSOR");

        let s_a = pool.compress_page(&page_a).expect("compress A");
        let s_b = pool.compress_page(&page_b).expect("compress B");
        assert_eq!(s_a.seg_id, s_b.seg_id, "Small pages must pack into the same C-Segment");
        let st = pool.stats();
        assert_eq!(st.live_pages, 2);
        assert!(st.ratio_permille() < 200, "Expected strong compression ratio");

        let mut out_a = vec![0u8; PAGE_4K];
        let mut out_b = vec![0u8; PAGE_4K];
        assert_eq!(pool.decompress_and_free(s_a, &mut out_a), Some(PAGE_4K));
        assert_eq!(out_a, page_a);
        assert_eq!(pool.decompress_and_free(s_b, &mut out_b), Some(PAGE_4K));
        assert_eq!(out_b, page_b);

        let after = pool.stats();
        assert_eq!(after.live_pages, 0);
        assert_eq!(after.active_segments, 0);
        assert_eq!(after.segments_reclaimed, 1);
    }
}
