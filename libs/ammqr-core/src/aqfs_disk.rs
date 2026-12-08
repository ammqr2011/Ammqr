// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **AQFS v3 — Crash-Consistent On-Disk Copy-on-Write Filesystem (`#![no_std]`, `0 unsafe`)**
//!
//! Inspired by `RedoxFS` & `ZFS`:
//! - **Dual A/B Superblocks (Block 0 & Block 1)** protected by `CRC32C` (Castagnoli) checksums
//!   and monotonic `generation` counters — torn superblock writes automatically recover to the
//!   last clean generation!
//! - **True Copy-on-Write (CoW) Allocation:** Never overwrites live file extents or root directory
//!   metadata in place; writes new blocks first, flushes, then atomically flips the older superblock.
//! - **Zero-Copy On-Disk Snapshots & Rollback:** Persists named snapshots pointing to immutable CoW
//!   root directory blocks that survive reboots intact.
//! - **`AqRing` Batched Block I/O Queue (`AqRingBlockQueue`):** Redox Rings / `io_uring`-style
//!   ring submission & completion batching over any hardware `BlockDevice` (NVMe / AHCI / VirtIO-Blk).

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

pub const AQFS3_BLOCK_SIZE: usize = 4096;
pub const AQFS3_MAGIC: [u8; 8] = *b"AQFS3COW";
pub const AQFS3_VERSION: u32 = 3;
pub const MAX_DIR_ENTRIES: usize = 32; // 32 * 128 B = 4096 B (exact 1 block)
pub const MAX_SNAP_ENTRIES: usize = 32; // 32 * 64 B = 2048 B (fits in 1 block)

/// Hardware-agnostic 4 KiB block storage contract implemented by NVMe, AHCI, VirtIO-Blk, or RAM disks.
pub trait BlockDevice {
    fn block_count(&self) -> u64;
    fn read_block(&mut self, block_idx: u64, out: &mut [u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno>;
    fn write_block(&mut self, block_idx: u64, data: &[u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno>;
    fn flush(&mut self) -> Result<(), Errno> {
        Ok(())
    }
}

/// Reusable in-memory 4 KiB `BlockDevice` (used by Ext2, exFAT, AQFS v3 tests and RAM-disk mounts).
#[derive(Clone, Debug)]
pub struct MemBlockDevice {
    pub blocks: Vec<[u8; AQFS3_BLOCK_SIZE]>,
}

impl MemBlockDevice {
    pub fn new(block_count: usize) -> Self {
        Self {
            blocks: alloc::vec![[0u8; AQFS3_BLOCK_SIZE]; block_count],
        }
    }
}

impl BlockDevice for MemBlockDevice {
    fn block_count(&self) -> u64 {
        self.blocks.len() as u64
    }

    fn read_block(&mut self, block_idx: u64, out: &mut [u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno> {
        let b = self.blocks.get(block_idx as usize).ok_or(Errno::NoSpace)?;
        out.copy_from_slice(b);
        Ok(())
    }

    fn write_block(&mut self, block_idx: u64, data: &[u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno> {
        let b = self.blocks.get_mut(block_idx as usize).ok_or(Errno::NoSpace)?;
        b.copy_from_slice(data);
        Ok(())
    }
}

/// Pure `#![no_std]` CRC32C (Castagnoli `0x82F63B78`) for superblock & metadata integrity.
pub fn crc32c(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0x82F6_3B78 & mask);
        }
    }
    !crc
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aqfs3Superblock {
    pub generation: u64,
    pub total_blocks: u64,
    pub root_dir_block: u64,
    pub snap_table_block: u64,
    pub next_free_block: u64,
    pub file_count: u32,
    pub snap_count: u32,
}

impl Aqfs3Superblock {
    pub fn encode(&self) -> [u8; AQFS3_BLOCK_SIZE] {
        let mut buf = [0u8; AQFS3_BLOCK_SIZE];
        buf[0..8].copy_from_slice(&AQFS3_MAGIC);
        buf[8..12].copy_from_slice(&AQFS3_VERSION.to_le_bytes());
        buf[16..24].copy_from_slice(&self.generation.to_le_bytes());
        buf[24..32].copy_from_slice(&self.total_blocks.to_le_bytes());
        buf[32..40].copy_from_slice(&self.root_dir_block.to_le_bytes());
        buf[40..48].copy_from_slice(&self.snap_table_block.to_le_bytes());
        buf[48..56].copy_from_slice(&self.next_free_block.to_le_bytes());
        buf[56..60].copy_from_slice(&self.file_count.to_le_bytes());
        buf[60..64].copy_from_slice(&self.snap_count.to_le_bytes());
        let sum = crc32c(&buf[0..64]);
        buf[64..68].copy_from_slice(&sum.to_le_bytes());
        buf
    }

    pub fn decode(buf: &[u8; AQFS3_BLOCK_SIZE]) -> Option<Self> {
        if buf[0..8] != AQFS3_MAGIC {
            return None;
        }
        let ver = u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]);
        if ver != AQFS3_VERSION {
            return None;
        }
        let stored_crc = u32::from_le_bytes([buf[64], buf[65], buf[66], buf[67]]);
        if crc32c(&buf[0..64]) != stored_crc {
            return None;
        }
        let rd_u64 = |off: usize| -> u64 {
            u64::from_le_bytes([
                buf[off], buf[off + 1], buf[off + 2], buf[off + 3],
                buf[off + 4], buf[off + 5], buf[off + 6], buf[off + 7],
            ])
        };
        let rd_u32 = |off: usize| -> u32 {
            u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
        };
        Some(Self {
            generation: rd_u64(16),
            total_blocks: rd_u64(24),
            root_dir_block: rd_u64(32),
            snap_table_block: rd_u64(40),
            next_free_block: rd_u64(48),
            file_count: rd_u32(56),
            snap_count: rd_u32(60),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aqfs3DirEntry {
    pub path: String,
    pub size: u32,
    pub start_block: u64,
    pub block_count: u32,
    pub is_dir: bool,
    pub mtime_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aqfs3Snapshot {
    pub name: String,
    pub generation: u64,
    pub root_dir_block: u64,
    pub file_count: u32,
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut n = max_bytes;
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

fn encode_dir_block(entries: &[Aqfs3DirEntry]) -> [u8; AQFS3_BLOCK_SIZE] {
    let mut buf = [0u8; AQFS3_BLOCK_SIZE];
    for (i, e) in entries.iter().take(MAX_DIR_ENTRIES).enumerate() {
        let off = i * 128;
        let pb = truncate_utf8(&e.path, 95).as_bytes();
        buf[off..off + pb.len()].copy_from_slice(pb);
        buf[off + 96..off + 100].copy_from_slice(&e.size.to_le_bytes());
        buf[off + 100..off + 108].copy_from_slice(&e.start_block.to_le_bytes());
        buf[off + 108..off + 112].copy_from_slice(&e.block_count.to_le_bytes());
        let flags: u32 = 1 | if e.is_dir { 2 } else { 0 };
        buf[off + 112..off + 116].copy_from_slice(&flags.to_le_bytes());
        buf[off + 116..off + 124].copy_from_slice(&e.mtime_secs.to_le_bytes());
    }
    buf
}

fn decode_dir_block(buf: &[u8; AQFS3_BLOCK_SIZE]) -> Vec<Aqfs3DirEntry> {
    let mut out = Vec::new();
    for i in 0..MAX_DIR_ENTRIES {
        let off = i * 128;
        let flags = u32::from_le_bytes([buf[off + 112], buf[off + 113], buf[off + 114], buf[off + 115]]);
        if (flags & 1) == 0 {
            continue;
        }
        let path_end = buf[off..off + 96].iter().position(|&b| b == 0).unwrap_or(96);
        let path = core::str::from_utf8(&buf[off..off + path_end])
            .unwrap_or("")
            .to_string();
        if path.is_empty() {
            continue;
        }
        let size = u32::from_le_bytes([buf[off + 96], buf[off + 97], buf[off + 98], buf[off + 99]]);
        let start_block = u64::from_le_bytes([
            buf[off + 100], buf[off + 101], buf[off + 102], buf[off + 103],
            buf[off + 104], buf[off + 105], buf[off + 106], buf[off + 107],
        ]);
        let block_count = u32::from_le_bytes([buf[off + 108], buf[off + 109], buf[off + 110], buf[off + 111]]);
        let mtime_secs = u64::from_le_bytes([
            buf[off + 116], buf[off + 117], buf[off + 118], buf[off + 119],
            buf[off + 120], buf[off + 121], buf[off + 122], buf[off + 123],
        ]);
        out.push(Aqfs3DirEntry {
            path,
            size,
            start_block,
            block_count,
            is_dir: (flags & 2) != 0,
            mtime_secs,
        });
    }
    out
}

fn encode_snap_block(snaps: &[Aqfs3Snapshot]) -> [u8; AQFS3_BLOCK_SIZE] {
    let mut buf = [0u8; AQFS3_BLOCK_SIZE];
    for (i, s) in snaps.iter().take(MAX_SNAP_ENTRIES).enumerate() {
        let off = i * 64;
        let nb = truncate_utf8(&s.name, 39).as_bytes();
        buf[off..off + nb.len()].copy_from_slice(nb);
        buf[off + 40..off + 48].copy_from_slice(&s.generation.to_le_bytes());
        buf[off + 48..off + 56].copy_from_slice(&s.root_dir_block.to_le_bytes());
        buf[off + 56..off + 60].copy_from_slice(&s.file_count.to_le_bytes());
        buf[off + 60..off + 64].copy_from_slice(&1u32.to_le_bytes());
    }
    buf
}

fn decode_snap_block(buf: &[u8; AQFS3_BLOCK_SIZE]) -> Vec<Aqfs3Snapshot> {
    let mut out = Vec::new();
    for i in 0..MAX_SNAP_ENTRIES {
        let off = i * 64;
        let present = u32::from_le_bytes([buf[off + 60], buf[off + 61], buf[off + 62], buf[off + 63]]);
        if present != 1 {
            continue;
        }
        let end = buf[off..off + 40].iter().position(|&b| b == 0).unwrap_or(40);
        let name = core::str::from_utf8(&buf[off..off + end]).unwrap_or("").to_string();
        if name.is_empty() {
            continue;
        }
        let generation = u64::from_le_bytes([
            buf[off + 40], buf[off + 41], buf[off + 42], buf[off + 43],
            buf[off + 44], buf[off + 45], buf[off + 46], buf[off + 47],
        ]);
        let root_dir_block = u64::from_le_bytes([
            buf[off + 48], buf[off + 49], buf[off + 50], buf[off + 51],
            buf[off + 52], buf[off + 53], buf[off + 54], buf[off + 55],
        ]);
        let file_count = u32::from_le_bytes([buf[off + 56], buf[off + 57], buf[off + 58], buf[off + 59]]);
        out.push(Aqfs3Snapshot {
            name,
            generation,
            root_dir_block,
            file_count,
        });
    }
    out
}

/// Persistent On-Disk CoW `AQFS v3` volume mounted over any real `BlockDevice`.
pub struct AqfsDiskFs {
    pub sb: Aqfs3Superblock,
    pub active_sb_slot: u64, // 0 or 1
    pub entries: Vec<Aqfs3DirEntry>,
    pub snapshots: Vec<Aqfs3Snapshot>,
    pub recovered_from_backup: bool,
    freelist: Vec<u64>,
}

impl AqfsDiskFs {
    /// Mounts an existing `AQFS v3` disk volume, automatically recovering to the intact
    /// backup superblock if the active superblock suffered a torn write!
    pub fn mount<D: BlockDevice>(dev: &mut D) -> Result<Self, Errno> {
        if dev.block_count() < 16 {
            return Err(Errno::NoSpace);
        }
        let mut b0 = [0u8; AQFS3_BLOCK_SIZE];
        let mut b1 = [0u8; AQFS3_BLOCK_SIZE];
        dev.read_block(0, &mut b0)?;
        dev.read_block(1, &mut b1)?;
        let sb0 = Aqfs3Superblock::decode(&b0);
        let sb1 = Aqfs3Superblock::decode(&b1);

        let (sb, slot, recovered) = match (sb0, sb1) {
            (Some(a), Some(b)) => {
                if b.generation > a.generation {
                    (b, 1, false)
                } else {
                    (a, 0, false)
                }
            }
            (Some(a), None) => (a, 0, true),
            (None, Some(b)) => (b, 1, true),
            (None, None) => return Err(Errno::NoEnt),
        };

        let mut dir_buf = [0u8; AQFS3_BLOCK_SIZE];
        dev.read_block(sb.root_dir_block, &mut dir_buf)?;
        let entries = decode_dir_block(&dir_buf);

        let mut snap_buf = [0u8; AQFS3_BLOCK_SIZE];
        dev.read_block(sb.snap_table_block, &mut snap_buf)?;
        let snapshots = decode_snap_block(&snap_buf);

        Ok(Self {
            sb,
            active_sb_slot: slot,
            entries,
            snapshots,
            recovered_from_backup: recovered,
            freelist: Vec::new(),
        })
    }

    /// Formats a fresh persistent `AQFS v3` filesystem on `dev` (writing both A & B superblocks).
    pub fn format<D: BlockDevice>(dev: &mut D) -> Result<Self, Errno> {
        let total = dev.block_count();
        if total < 16 {
            return Err(Errno::NoSpace);
        }
        let empty = [0u8; AQFS3_BLOCK_SIZE];
        dev.write_block(2, &empty)?; // Initial root_dir_block = 2
        dev.write_block(3, &empty)?; // Initial snap_table_block = 3
        let sb = Aqfs3Superblock {
            generation: 1,
            total_blocks: total,
            root_dir_block: 2,
            snap_table_block: 3,
            next_free_block: 4,
            file_count: 0,
            snap_count: 0,
        };
        let encoded = sb.encode();
        dev.write_block(0, &encoded)?;
        dev.write_block(1, &encoded)?;
        dev.flush()?;
        Ok(Self {
            sb,
            active_sb_slot: 0,
            entries: Vec::new(),
            snapshots: Vec::new(),
            recovered_from_backup: false,
            freelist: Vec::new(),
        })
    }

    /// Mounts existing `AQFS v3` if present on disk, otherwise formats cleanly once.
    pub fn mount_or_format<D: BlockDevice>(dev: &mut D) -> Result<(Self, bool), Errno> {
        match Self::mount(dev) {
            Ok(fs) => Ok((fs, false)),
            Err(Errno::NoEnt) => Ok((Self::format(dev)?, true)),
            Err(e) => Err(e),
        }
    }

    /// Scans live directory entries, persistent snapshots, and the backup superblock to
    /// safely reclaim all unreferenced CoW blocks into the freelist without violating
    /// Copy-on-Write crash consistency or snapshot immutability!
    pub fn reclaim_unreferenced_blocks<D: BlockDevice>(&mut self, dev: &mut D) -> Result<usize, Errno> {
        let total = (self.sb.total_blocks as usize).min(dev.block_count() as usize);
        let mut used = alloc::vec![false; total];
        let mark_range = |used: &mut [bool], start: u64, count: u64| {
            let len = used.len();
            let s = (start as usize).min(len);
            let e = start.saturating_add(count).min(len as u64) as usize;
            for slot in &mut used[s..e] {
                *slot = true;
            }
        };
        // Superblocks 0 & 1 and active root/snap blocks
        mark_range(&mut used, 0, 2);
        mark_range(&mut used, self.sb.root_dir_block, 1);
        mark_range(&mut used, self.sb.snap_table_block, 1);
        for e in &self.entries {
            if !e.is_dir && e.block_count > 0 {
                mark_range(&mut used, e.start_block, e.block_count as u64);
            }
        }
        // Preserve every snapshot's root directory block and all extents referenced by it
        let mut tmp_buf = [0u8; AQFS3_BLOCK_SIZE];
        for s in &self.snapshots {
            mark_range(&mut used, s.root_dir_block, 1);
            if s.root_dir_block < total as u64 && dev.read_block(s.root_dir_block, &mut tmp_buf).is_ok() {
                for se in decode_dir_block(&tmp_buf) {
                    if !se.is_dir && se.block_count > 0 {
                        mark_range(&mut used, se.start_block, se.block_count as u64);
                    }
                }
            }
        }
        // Preserve backup superblock's referenced blocks so A/B torn-write recovery stays 100% intact
        let backup_slot = if self.active_sb_slot == 0 { 1 } else { 0 };
        if dev.read_block(backup_slot, &mut tmp_buf).is_ok()
            && let Some(bsb) = Aqfs3Superblock::decode(&tmp_buf)
        {
            mark_range(&mut used, bsb.root_dir_block, 1);
            mark_range(&mut used, bsb.snap_table_block, 1);
            if bsb.root_dir_block < total as u64 && dev.read_block(bsb.root_dir_block, &mut tmp_buf).is_ok() {
                for be in decode_dir_block(&tmp_buf) {
                    if !be.is_dir && be.block_count > 0 {
                        mark_range(&mut used, be.start_block, be.block_count as u64);
                    }
                }
            }
        }

        // Trim tail bump pointer down to the highest live block + 1
        let mut highest_live = 2usize;
        for (idx, &is_used) in used.iter().enumerate() {
            if is_used {
                highest_live = idx + 1;
            }
        }
        self.sb.next_free_block = (highest_live as u64).min(self.sb.total_blocks);
        self.freelist.clear();
        for (idx, &is_used) in used.iter().enumerate().take(highest_live).skip(2) {
            if !is_used {
                self.freelist.push(idx as u64);
            }
        }
        let reclaimed_tail = (total as u64).saturating_sub(self.sb.next_free_block) as usize;
        Ok(self.freelist.len() + reclaimed_tail)
    }

    fn take_from_freelist(&mut self, count: u64) -> Option<u64> {
        let need = count as usize;
        if need == 0 || self.freelist.len() < need {
            return None;
        }
        for i in 0..=self.freelist.len() - need {
            let start = self.freelist[i];
            if (1..need).all(|k| self.freelist[i + k] == start + k as u64) {
                self.freelist.drain(i..i + need);
                return Some(start);
            }
        }
        None
    }

    fn alloc_blocks<D: BlockDevice>(&mut self, dev: &mut D, count: u64) -> Result<u64, Errno> {
        if count == 0 {
            return Err(Errno::Inval);
        }
        if let Some(reused) = self.take_from_freelist(count) {
            return Ok(reused);
        }
        let start = self.sb.next_free_block;
        if let Some(end) = start.checked_add(count)
            && end <= self.sb.total_blocks
        {
            self.sb.next_free_block = end;
            return Ok(start);
        }
        // Disk bump pointer reached end -> reclaim unreferenced CoW blocks and retry once!
        let _ = self.reclaim_unreferenced_blocks(dev)?;
        if let Some(reused) = self.take_from_freelist(count) {
            return Ok(reused);
        }
        let start2 = self.sb.next_free_block;
        let end2 = start2.checked_add(count).ok_or(Errno::NoSpace)?;
        if end2 > self.sb.total_blocks {
            return Err(Errno::NoSpace);
        }
        self.sb.next_free_block = end2;
        Ok(start2)
    }

    /// Atomic Copy-on-Write commit: writes new directory + snapshot blocks first, then flips A/B superblock!
    fn commit_cow<D: BlockDevice>(&mut self, dev: &mut D) -> Result<(), Errno> {
        let new_dir_blk = self.alloc_blocks(dev, 1)?;
        let new_snap_blk = self.alloc_blocks(dev, 1)?;
        let dir_raw = encode_dir_block(&self.entries);
        let snap_raw = encode_snap_block(&self.snapshots);
        dev.write_block(new_dir_blk, &dir_raw)?;
        dev.write_block(new_snap_blk, &snap_raw)?;
        dev.flush()?;

        self.sb.generation = self.sb.generation.saturating_add(1);
        self.sb.root_dir_block = new_dir_blk;
        self.sb.snap_table_block = new_snap_blk;
        self.sb.file_count = self.entries.len() as u32;
        self.sb.snap_count = self.snapshots.len() as u32;

        let target_slot = if self.active_sb_slot == 0 { 1 } else { 0 };
        let sb_raw = self.sb.encode();
        dev.write_block(target_slot, &sb_raw)?;
        dev.flush()?;
        self.active_sb_slot = target_slot;
        Ok(())
    }

    /// Writes a file using true Copy-on-Write (allocates fresh data blocks + commits new root).
    pub fn write_file<D: BlockDevice>(
        &mut self,
        dev: &mut D,
        path: &str,
        data: &[u8],
        mtime_secs: u64,
    ) -> Result<(), Errno> {
        if data.len() > u32::MAX as usize {
            return Err(Errno::Inval);
        }
        let norm = normalize_aqfs_path(path);
        let is_existing = self.entries.iter().any(|e| e.path == norm);
        if !is_existing && self.entries.len() >= MAX_DIR_ENTRIES {
            return Err(Errno::NoSpace);
        }
        let blocks_needed = data.len().div_ceil(AQFS3_BLOCK_SIZE).max(1) as u64;
        let start_blk = self.alloc_blocks(dev, blocks_needed)?;
        for bi in 0..blocks_needed {
            let mut page = [0u8; AQFS3_BLOCK_SIZE];
            let s = (bi as usize) * AQFS3_BLOCK_SIZE;
            if s < data.len() {
                let take = (data.len() - s).min(AQFS3_BLOCK_SIZE);
                page[..take].copy_from_slice(&data[s..s + take]);
            }
            dev.write_block(start_blk + bi, &page)?;
        }

        if let Some(existing) = self.entries.iter_mut().find(|e| e.path == norm) {
            existing.size = data.len() as u32;
            existing.start_block = start_blk;
            existing.block_count = blocks_needed as u32;
            existing.is_dir = false;
            existing.mtime_secs = mtime_secs;
        } else {
            self.entries.push(Aqfs3DirEntry {
                path: norm,
                size: data.len() as u32,
                start_block: start_blk,
                block_count: blocks_needed as u32,
                is_dir: false,
                mtime_secs,
            });
        }
        self.commit_cow(dev)
    }

    pub fn mkdir<D: BlockDevice>(&mut self, dev: &mut D, path: &str, mtime_secs: u64) -> Result<(), Errno> {
        let norm = normalize_aqfs_path(path);
        if self.entries.iter().any(|e| e.path == norm) {
            return Ok(());
        }
        if self.entries.len() >= MAX_DIR_ENTRIES {
            return Err(Errno::NoSpace);
        }
        self.entries.push(Aqfs3DirEntry {
            path: norm,
            size: 0,
            start_block: 0,
            block_count: 0,
            is_dir: true,
            mtime_secs,
        });
        self.commit_cow(dev)
    }

    pub fn read_file<D: BlockDevice>(&self, dev: &mut D, path: &str) -> Result<Vec<u8>, Errno> {
        let norm = normalize_aqfs_path(path);
        let entry = self
            .entries
            .iter()
            .find(|e| e.path == norm && !e.is_dir)
            .ok_or(Errno::NoEnt)?;
        let end_blk = entry
            .start_block
            .checked_add(entry.block_count as u64)
            .ok_or(Errno::Inval)?;
        let max_by_extents = (entry.block_count as u64).saturating_mul(AQFS3_BLOCK_SIZE as u64);
        let max_by_disk = self.sb.total_blocks.saturating_mul(AQFS3_BLOCK_SIZE as u64);
        if end_blk > self.sb.total_blocks
            || (entry.size as u64) > max_by_extents
            || (entry.size as u64) > max_by_disk
        {
            return Err(Errno::Inval);
        }
        let total = entry.size as usize;
        let mut out = Vec::with_capacity(total);
        let mut page = [0u8; AQFS3_BLOCK_SIZE];
        for bi in 0..(entry.block_count as u64) {
            dev.read_block(entry.start_block + bi, &mut page)?;
            let rem = total.saturating_sub(out.len());
            if rem == 0 {
                break;
            }
            let take = rem.min(AQFS3_BLOCK_SIZE);
            out.extend_from_slice(&page[..take]);
        }
        Ok(out)
    }

    pub fn delete_file<D: BlockDevice>(&mut self, dev: &mut D, path: &str) -> Result<(), Errno> {
        let norm = normalize_aqfs_path(path);
        let pos = self
            .entries
            .iter()
            .position(|e| e.path == norm)
            .ok_or(Errno::NoEnt)?;
        self.entries.remove(pos);
        self.commit_cow(dev)
    }

    /// Zero-copy persistent on-disk snapshot: records immutable `root_dir_block` in `snapshots`
    /// (updating an existing snapshot with the same name in place so names stay unique).
    pub fn create_snapshot<D: BlockDevice>(&mut self, dev: &mut D, name: &str) -> Result<u64, Errno> {
        let snap = Aqfs3Snapshot {
            name: name.to_string(),
            generation: self.sb.generation,
            root_dir_block: self.sb.root_dir_block,
            file_count: self.entries.len() as u32,
        };
        let gen_id = snap.generation;
        if let Some(existing) = self.snapshots.iter_mut().find(|s| s.name == name) {
            *existing = snap;
        } else {
            if self.snapshots.len() >= MAX_SNAP_ENTRIES {
                return Err(Errno::NoSpace);
            }
            self.snapshots.push(snap);
        }
        self.commit_cow(dev)?;
        Ok(gen_id)
    }

    /// Instant atomic rollback to a previously saved on-disk snapshot!
    pub fn rollback_snapshot<D: BlockDevice>(&mut self, dev: &mut D, name: &str) -> Result<(), Errno> {
        let snap = self
            .snapshots
            .iter()
            .rev()
            .find(|s| s.name == name)
            .cloned()
            .ok_or(Errno::NoEnt)?;
        let mut dir_buf = [0u8; AQFS3_BLOCK_SIZE];
        dev.read_block(snap.root_dir_block, &mut dir_buf)?;
        self.entries = decode_dir_block(&dir_buf);
        self.commit_cow(dev)
    }

    pub fn list_entries(&self) -> &[Aqfs3DirEntry] {
        &self.entries
    }
}

fn normalize_aqfs_path(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with('/') {
        t.to_string()
    } else {
        alloc::format!("/{t}")
    }
}

// =============================================================================
// REDOX RINGS / `AqRing` BATCHED ASYNC-STYLE BLOCK I/O DISPATCHER
// =============================================================================

#[derive(Clone, Debug)]
pub enum AqRingBlockOp {
    Read { block_idx: u64, user_tag: u64 },
    Write { block_idx: u64, data: Box<[u8; AQFS3_BLOCK_SIZE]>, user_tag: u64 },
}

#[derive(Clone, Debug)]
pub struct AqRingBlockCqe {
    pub user_tag: u64,
    pub status: Result<Option<Vec<u8>>, Errno>,
}

/// Batched ring-buffer block I/O dispatcher modeled on Redox Rings (`io_uring`)
/// that amortizes dispatch overhead across multiple NVMe / AHCI / VirtIO blocks.
#[derive(Default)]
pub struct AqRingBlockQueue {
    sq: Vec<AqRingBlockOp>,
    pub total_submitted: u64,
    pub total_completed: u64,
}

impl AqRingBlockQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_read(&mut self, block_idx: u64, user_tag: u64) {
        self.sq.push(AqRingBlockOp::Read { block_idx, user_tag });
        self.total_submitted += 1;
    }

    pub fn push_write(&mut self, block_idx: u64, data: [u8; AQFS3_BLOCK_SIZE], user_tag: u64) {
        self.sq.push(AqRingBlockOp::Write { block_idx, data: Box::new(data), user_tag });
        self.total_submitted += 1;
    }

    pub fn flush_batch<D: BlockDevice>(&mut self, dev: &mut D) -> Vec<AqRingBlockCqe> {
        let mut cqes = Vec::with_capacity(self.sq.len());
        let ops = core::mem::take(&mut self.sq);
        let mut had_write = false;
        for op in ops {
            match op {
                AqRingBlockOp::Read { block_idx, user_tag } => {
                    let mut buf = [0u8; AQFS3_BLOCK_SIZE];
                    let res = dev.read_block(block_idx, &mut buf).map(|()| Some(buf.to_vec()));
                    cqes.push(AqRingBlockCqe { user_tag, status: res });
                    self.total_completed += 1;
                }
                AqRingBlockOp::Write { block_idx, data, user_tag } => {
                    had_write = true;
                    let res = dev.write_block(block_idx, &data).map(|()| None);
                    cqes.push(AqRingBlockCqe { user_tag, status: res });
                    self.total_completed += 1;
                }
            }
        }
        if had_write {
            let _ = dev.flush();
        }
        cqes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    struct MemBlockDev {
        blocks: Vec<[u8; AQFS3_BLOCK_SIZE]>,
    }

    impl MemBlockDev {
        fn new(n: usize) -> Self {
            Self { blocks: vec![[0u8; AQFS3_BLOCK_SIZE]; n] }
        }
    }

    impl BlockDevice for MemBlockDev {
        fn block_count(&self) -> u64 { self.blocks.len() as u64 }
        fn read_block(&mut self, idx: u64, out: &mut [u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno> {
            let b = self.blocks.get(idx as usize).ok_or(Errno::NoSpace)?;
            out.copy_from_slice(b);
            Ok(())
        }
        fn write_block(&mut self, idx: u64, data: &[u8; AQFS3_BLOCK_SIZE]) -> Result<(), Errno> {
            let b = self.blocks.get_mut(idx as usize).ok_or(Errno::NoSpace)?;
            b.copy_from_slice(data);
            Ok(())
        }
    }

    #[test]
    fn aqfs3_cow_reboot_persistence_snapshot_and_torn_superblock_recovery() {
        let mut disk = MemBlockDev::new(128);
        let (mut fs, formatted) = AqfsDiskFs::mount_or_format(&mut disk).expect("format");
        assert!(formatted);

        fs.write_file(&mut disk, "/home/user/hello.txt", b"Persisted across reboot!", 1700).expect("write 1");
        fs.create_snapshot(&mut disk, "clean-v1").expect("snap");
        fs.write_file(&mut disk, "/home/user/hello.txt", b"Modified v2", 1701).expect("write 2");
        let active_slot = fs.active_sb_slot;

        // 1. Simulate Reboot (drop RAM state, remount from raw disk bytes!)
        drop(fs);
        let mut fs2 = AqfsDiskFs::mount(&mut disk).expect("remount after reboot");
        assert_eq!(fs2.read_file(&mut disk, "/home/user/hello.txt").unwrap(), b"Modified v2");

        // 2. Rollback to on-disk CoW snapshot -> restores original v1 bytes!
        fs2.rollback_snapshot(&mut disk, "clean-v1").expect("rollback");
        assert_eq!(fs2.read_file(&mut disk, "/home/user/hello.txt").unwrap(), b"Persisted across reboot!");

        // 3. Corrupt active superblock (torn power cut!) -> mount recovers cleanly to backup slot!
        let cur_slot = fs2.active_sb_slot;
        disk.blocks[cur_slot as usize][0..8].copy_from_slice(b"CORRUPT!");
        let fs3 = AqfsDiskFs::mount(&mut disk).expect("recover from torn superblock");
        assert!(fs3.recovered_from_backup);
        assert_ne!(fs3.active_sb_slot, cur_slot);
        let _ = active_slot;

        // 4. AqRing batched block I/O roundtrip
        let mut ring = AqRingBlockQueue::new();
        let mut payload = [0u8; AQFS3_BLOCK_SIZE];
        payload[0..10].copy_from_slice(b"AQRING-BLK");
        ring.push_write(100, payload, 1);
        ring.push_read(100, 2);
        let cqes = ring.flush_batch(&mut disk);
        assert_eq!(cqes.len(), 2);
        let read_back = cqes[1].status.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(&read_back[0..10], b"AQRING-BLK");
    }

    #[test]
    fn aqfs3_utf8_truncation_oom_cap_dir_limit_and_cow_gc_reuse() {
        // 1. UTF-8 multi-byte boundary-safe truncation (never produces invalid UTF-8!)
        let long_utf8 = alloc::format!("/{}", "ş".repeat(60)); // 1 + 120 bytes
        let encoded = encode_dir_block(&[Aqfs3DirEntry {
            path: long_utf8,
            size: 4,
            start_block: 4,
            block_count: 1,
            is_dir: false,
            mtime_secs: 1,
        }]);
        let decoded = decode_dir_block(&encoded);
        assert_eq!(decoded.len(), 1);
        assert!(decoded[0].path.len() <= 95);
        assert!(decoded[0].path.starts_with("/ş"));

        // 2. Tiny 24-block disk: CoW GC reclaims overwritten blocks cleanly while preserving snapshots!
        let mut disk = MemBlockDev::new(24);
        let mut fs = AqfsDiskFs::format(&mut disk).unwrap();
        fs.write_file(&mut disk, "/snap.txt", b"snap-v1", 10).unwrap();
        fs.create_snapshot(&mut disk, "s1").unwrap();
        for i in 0u8..30 {
            let payload = [i; 4096];
            fs.write_file(&mut disk, "/hot.bin", &payload, 20 + i as u64).unwrap();
        }
        assert_eq!(fs.read_file(&mut disk, "/hot.bin").unwrap()[0], 29);
        // Snapshot s1 remained 100% intact across 30 GC cycles!
        fs.rollback_snapshot(&mut disk, "s1").unwrap();
        assert_eq!(fs.read_file(&mut disk, "/snap.txt").unwrap(), b"snap-v1");

        // 3. Corrupt on-disk entry size (u32::MAX) must fail cleanly with Err(Inval), never OOM!
        fs.entries[0].size = u32::MAX;
        assert_eq!(fs.read_file(&mut disk, "/snap.txt"), Err(Errno::Inval));
    }
}
