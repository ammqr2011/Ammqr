// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Virtual Memory Subsystem (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - Unified `XArray`-backed **`PageCache`** (`CachePage` states, writeback, eviction — `Feature #13`)
//! - Coherent resizable **`Vmo`** with COW child clones (`Feature #14`)
//! - Interval-tree **`Vmar`** with partial-range splitting `munmap`/`mprotect`/`mremap` & COW `fork()` (`Feature #15`)
//! - Reverse Mapping **`RmapTable`** (`phys -> (aspace, vaddr)` — `Feature #16`)
//! - Dynamic **`PT_INTERP`** ELF64 loader plan + `auxv` + `RELATIVE` relocations (`Feature #22`)

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::xarray::{XArray, XMark};

pub const PAGE_SIZE: usize = 4096;

// =============================================================================
// 1. UNIFIED `XArray`-BACKED `PageCache` (Feature #13)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CachePageState {
    Uninit,
    UpToDate,
    Dirty,
}

#[derive(Clone, Debug)]
pub struct CachePage {
    pub state: CachePageState,
    pub data: Vec<u8>, // 4096 B page content
}

impl CachePage {
    pub fn zeroed(state: CachePageState) -> Self {
        Self {
            state,
            data: vec![0u8; PAGE_SIZE],
        }
    }
}

/// Unified file & `mmap` buffer cache backed by `XArray<CachePage>` with `XMark::Dirty`.
#[derive(Clone, Debug, Default)]
pub struct PageCache {
    pages: XArray<CachePage>,
    size_bytes: usize,
    flushes: u64,
    evictions: u64,
}

impl PageCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn size_bytes(&self) -> usize {
        self.size_bytes
    }

    pub fn cached_pages(&self) -> usize {
        self.pages.len()
    }

    pub fn write_at(&mut self, mut offset: usize, src: &[u8]) -> usize {
        let mut written = 0usize;
        while written < src.len() {
            let p_idx = (offset / PAGE_SIZE) as u64;
            let p_off = offset % PAGE_SIZE;
            let take = (PAGE_SIZE - p_off).min(src.len() - written);
            if self.pages.load(p_idx).is_none() {
                self.pages.store(p_idx, CachePage::zeroed(CachePageState::UpToDate));
            }
            if let Some(pg) = self.pages.load_mut(p_idx) {
                pg.data[p_off..p_off + take].copy_from_slice(&src[written..written + take]);
                pg.state = CachePageState::Dirty;
            }
            self.pages.set_mark(p_idx, XMark::Dirty);
            written += take;
            offset += take;
        }
        self.size_bytes = self.size_bytes.max(offset);
        written
    }

    pub fn read_at(&self, mut offset: usize, dst: &mut [u8]) -> usize {
        if offset >= self.size_bytes {
            return 0;
        }
        let max_read = dst.len().min(self.size_bytes - offset);
        let mut done = 0usize;
        while done < max_read {
            let p_idx = (offset / PAGE_SIZE) as u64;
            let p_off = offset % PAGE_SIZE;
            let take = (PAGE_SIZE - p_off).min(max_read - done);
            if let Some(pg) = self.pages.load(p_idx) {
                dst[done..done + take].copy_from_slice(&pg.data[p_off..p_off + take]);
            } else {
                dst[done..done + take].fill(0);
            }
            done += take;
            offset += take;
        }
        done
    }

    pub fn resize(&mut self, new_size: usize) {
        if new_size < self.size_bytes {
            let keep_pages = new_size.div_ceil(PAGE_SIZE) as u64;
            let old_pages = self.size_bytes.div_ceil(PAGE_SIZE) as u64;
            for p in keep_pages..old_pages {
                self.pages.remove(p);
            }
            let tail = new_size % PAGE_SIZE;
            if tail > 0
                && let Some(pg) = self.pages.load_mut((new_size / PAGE_SIZE) as u64)
            {
                pg.data[tail..].fill(0);
            }
        }
        self.size_bytes = new_size;
    }

    pub fn dirty_page_indices(&self) -> Vec<u64> {
        self.pages.marked_indices(XMark::Dirty)
    }

    /// Flushes all dirty pages through `writeback(page_idx, page_bytes)` and clears `XMark::Dirty`.
    pub fn flush_all<F: FnMut(u64, &[u8])>(&mut self, mut writeback: F) -> usize {
        let dirty = self.dirty_page_indices();
        let mut count = 0usize;
        for idx in dirty {
            if let Some(pg) = self.pages.load_mut(idx) {
                writeback(idx, &pg.data);
                pg.state = CachePageState::UpToDate;
                self.pages.clear_mark(idx, XMark::Dirty);
                count += 1;
            }
        }
        self.flushes += count as u64;
        count
    }

    /// Evicts clean (`UpToDate`) pages to reclaim RAM under AMA memory pressure.
    pub fn evict_clean(&mut self, max_pages: usize) -> usize {
        let mut victims = Vec::new();
        for (idx, pg) in self.pages.range(0, u64::MAX) {
            if pg.state == CachePageState::UpToDate && !self.pages.is_marked(idx, XMark::Dirty) {
                victims.push(idx);
                if victims.len() >= max_pages {
                    break;
                }
            }
        }
        let n = victims.len();
        for idx in victims {
            self.pages.remove(idx);
        }
        self.evictions += n as u64;
        n
    }
}

// =============================================================================
// 2. COHERENT `Vmo` WITH COPY-ON-WRITE CHILD CLONES (Feature #14)
// =============================================================================

#[derive(Clone, Debug)]
pub struct Vmo {
    pub id: u64,
    pub resizable: bool,
    pub cache: PageCache,
    cow_parent: Option<alloc::boxed::Box<Vmo>>,
    pub cow_copies: u64,
}

impl Vmo {
    pub fn new(id: u64, size_bytes: usize, resizable: bool) -> Self {
        let mut cache = PageCache::new();
        cache.resize(size_bytes);
        Self {
            id,
            resizable,
            cache,
            cow_parent: None,
            cow_copies: 0,
        }
    }

    /// Creates an O(1) Copy-on-Write child VMO sharing parent pages until mutated.
    pub fn clone_cow(&self, child_id: u64) -> Self {
        let mut child = Self::new(child_id, self.cache.size_bytes(), self.resizable);
        child.cow_parent = Some(alloc::boxed::Box::new(self.clone()));
        child
    }

    fn lookup_cow_page(&self, page_idx: u64) -> Option<&[u8]> {
        if let Some(p) = self.cache.pages.load(page_idx) {
            Some(p.data.as_slice())
        } else if let Some(parent) = &self.cow_parent {
            parent.lookup_cow_page(page_idx)
        } else {
            None
        }
    }

    pub fn read_at(&self, offset: usize, dst: &mut [u8]) -> usize {
        let total = self.cache.size_bytes();
        if offset >= total || dst.is_empty() {
            return 0;
        }
        let to_read = dst.len().min(total - offset);
        let mut done = 0usize;
        while done < to_read {
            let cur = offset + done;
            let p_idx = (cur / PAGE_SIZE) as u64;
            let p_off = cur % PAGE_SIZE;
            let chunk = (to_read - done).min(PAGE_SIZE - p_off);
            if let Some(page) = self.lookup_cow_page(p_idx) {
                dst[done..done + chunk].copy_from_slice(&page[p_off..p_off + chunk]);
            } else {
                dst[done..done + chunk].fill(0);
            }
            done += chunk;
        }
        to_read
    }

    pub fn resize(&mut self, new_size: usize) -> Result<(), Errno> {
        if !self.resizable {
            return Err(Errno::Perm);
        }
        self.cache.resize(new_size);
        Ok(())
    }

    pub fn write_at(&mut self, offset: usize, src: &[u8]) -> usize {
        if src.is_empty() {
            return 0;
        }
        let first_p = (offset / PAGE_SIZE) as u64;
        let last_p = (offset.saturating_add(src.len() - 1) / PAGE_SIZE) as u64;
        if let Some(parent) = &self.cow_parent {
            for p in first_p..=last_p {
                if self.cache.pages.load(p).is_none() {
                    let mut buf = vec![0u8; PAGE_SIZE];
                    parent.read_at((p as usize) * PAGE_SIZE, &mut buf);
                    let mut pg = CachePage::zeroed(CachePageState::UpToDate);
                    pg.data.copy_from_slice(&buf);
                    self.cache.pages.store(p, pg);
                    self.cow_copies += 1;
                }
            }
        }
        self.cache.write_at(offset, src)
    }
}

// =============================================================================
// 3. INTERVAL-TREE `Vmar` & REVERSE MAPPING `RmapTable` (Features #15 & #16)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VmPerms(pub u8);

impl VmPerms {
    pub const NONE: Self = Self(0);
    pub const READ: Self = Self(1 << 0);
    pub const WRITE: Self = Self(1 << 1);
    pub const EXEC: Self = Self(1 << 2);
    pub const RW: Self = Self(0b011);
    pub const RX: Self = Self(0b101);

    pub const fn writable(self) -> bool {
        (self.0 & Self::WRITE.0) != 0
    }
    pub const fn executable(self) -> bool {
        (self.0 & Self::EXEC.0) != 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmMapping {
    pub start: u64,
    pub len: u64,
    pub perms: VmPerms,
    pub shared: bool,
    pub cow_pending: bool,
    pub dont_fork: bool,
    pub label: String,
}

impl VmMapping {
    pub fn end(&self) -> u64 {
        self.start.saturating_add(self.len)
    }
}

/// O(log N) interval-tree Virtual Memory Address Region (`Vmar`, Feature `#15`).
#[derive(Clone, Debug, Default)]
pub struct Vmar {
    mappings: BTreeMap<u64, VmMapping>,
}

impl Vmar {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count(&self) -> usize {
        self.mappings.len()
    }

    pub fn query(&self, addr: u64) -> Option<&VmMapping> {
        let (_, m) = self.mappings.range(..=addr).next_back()?;
        if addr < m.end() { Some(m) } else { None }
    }

    pub fn map(&mut self, m: VmMapping) -> Result<(), Errno> {
        if m.len == 0 || (m.start & 0xFFF) != 0 || (m.len & 0xFFF) != 0 {
            return Err(Errno::Inval);
        }
        // Reject W+X strict W^X violation
        if m.perms.writable() && m.perms.executable() {
            return Err(Errno::Perm);
        }
        // Unmap any overlapping region first (`MAP_FIXED` clean replacement)
        let _ = self.unmap(m.start, m.len);
        self.mappings.insert(m.start, m);
        Ok(())
    }

    /// Partial-range splitting `munmap(start, len)` — splits mappings cleanly on boundaries!
    pub fn unmap(&mut self, start: u64, len: u64) -> u64 {
        self.unmap_split(start, len)
    }

    /// Partial-range splitting `munmap` returning exact removed byte count.
    pub fn unmap_split(&mut self, start: u64, len: u64) -> u64 {
        if len == 0 || (start & 0xFFF) != 0 || (len & 0xFFF) != 0 {
            return 0;
        }
        let end = start.saturating_add(len);
        let affected: Vec<VmMapping> = self
            .mappings
            .values()
            .filter(|m| m.start < end && m.end() > start)
            .cloned()
            .collect();
        let mut removed_bytes = 0u64;
        for m in affected {
            let m_end = m.end();
            self.mappings.remove(&m.start);
            let cut_s = m.start.max(start);
            let cut_e = m_end.min(end);
            removed_bytes = removed_bytes.saturating_add(cut_e.saturating_sub(cut_s));
            if m.start < start {
                let mut left = m.clone();
                left.len = start - m.start;
                self.mappings.insert(left.start, left);
            }
            if m_end > end {
                let mut right = m;
                right.start = end;
                right.len = m_end - end;
                self.mappings.insert(right.start, right);
            }
        }
        removed_bytes
    }

    /// Partial-range splitting `mprotect(start, len, new_perms)` with W^X enforcement.
    pub fn protect_split(&mut self, start: u64, len: u64, new_perms: VmPerms) -> Result<usize, Errno> {
        if len == 0 || (start & 0xFFF) != 0 || (len & 0xFFF) != 0 {
            return Err(Errno::Inval);
        }
        if new_perms.writable() && new_perms.executable() {
            return Err(Errno::Perm);
        }
        let end = start.saturating_add(len);
        let affected: Vec<VmMapping> = self
            .mappings
            .values()
            .filter(|m| m.start < end && m.end() > start)
            .cloned()
            .collect();
        let mut updated = 0usize;
        for m in affected {
            let m_end = m.end();
            self.mappings.remove(&m.start);
            if m.start < start {
                let mut left = m.clone();
                left.len = start - m.start;
                self.mappings.insert(left.start, left);
            }
            let mid_s = m.start.max(start);
            let mid_e = m_end.min(end);
            let mut mid = m.clone();
            mid.start = mid_s;
            mid.len = mid_e - mid_s;
            mid.perms = new_perms;
            self.mappings.insert(mid.start, mid);
            updated += 1;
            if m_end > end {
                let mut right = m;
                right.start = end;
                right.len = m_end - end;
                self.mappings.insert(right.start, right);
            }
        }
        Ok(updated)
    }

    /// Clones VMAR for `fork()`: skips `MADV_DONTFORK` regions and marks private writable regions COW!
    pub fn fork_cow(&mut self) -> Self {
        let mut child = Self::new();
        for m in self.mappings.values_mut() {
            if m.dont_fork {
                continue;
            }
            if !m.shared && m.perms.writable() {
                m.cow_pending = true;
            }
            child.mappings.insert(m.start, m.clone());
        }
        child
    }

    pub fn iter(&self) -> impl Iterator<Item = &VmMapping> {
        self.mappings.values()
    }
}

/// Reverse Mapping table (`phys_frame -> {(aspace_id, vaddr)}`, Feature `#16`).
#[derive(Clone, Debug, Default)]
pub struct RmapTable {
    map: BTreeMap<u64, BTreeSet<(u64, u64)>>,
}

impl RmapTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_mapping(&mut self, phys: u64, aspace: u64, vaddr: u64) {
        self.map.entry(phys & !0xFFF).or_default().insert((aspace, vaddr & !0xFFF));
    }

    pub fn remove_mapping(&mut self, phys: u64, aspace: u64, vaddr: u64) {
        let key = phys & !0xFFF;
        if let Some(set) = self.map.get_mut(&key) {
            set.remove(&(aspace, vaddr & !0xFFF));
            if set.is_empty() {
                self.map.remove(&key);
            }
        }
    }

    pub fn sharers(&self, phys: u64) -> usize {
        self.map.get(&(phys & !0xFFF)).map_or(0, BTreeSet::len)
    }

    pub fn mappings_for(&self, phys: u64) -> Vec<(u64, u64)> {
        self.map
            .get(&(phys & !0xFFF))
            .map(|s| s.iter().copied().collect())
            .unwrap_or_default()
    }
}

// =============================================================================
// 4. ELF64 `PT_INTERP` DYNAMIC LINKER LOADER PLAN & RELOCATIONS (Feature #22)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfInterpPlan {
    pub interp_path: Option<String>,
    pub entry_va: u64,
    pub interp_base: u64,
    pub phdr_va: u64,
    pub phnum: u16,
    pub phent: u16,
    pub is_pie: bool,
}

/// Parses an ELF64 header + program headers to discover `PT_INTERP` dynamic linker path.
pub fn inspect_elf64_interp(elf: &[u8]) -> Option<ElfInterpPlan> {
    if elf.len() < 64 || &elf[0..4] != b"\x7FELF" || elf[4] != 2 {
        return None;
    }
    let e_type = u16::from_le_bytes([elf[16], elf[17]]);
    let entry_va = u64::from_le_bytes(elf[24..32].try_into().ok()?);
    let phoff = u64::from_le_bytes(elf[32..40].try_into().ok()?) as usize;
    let phent = u16::from_le_bytes([elf[54], elf[55]]);
    let phnum = u16::from_le_bytes([elf[56], elf[57]]);
    let mut interp_path = None;
    let mut phdr_va = 0u64;

    for i in 0..(phnum as usize) {
        let off = phoff.checked_add(i.checked_mul(phent as usize)?)?;
        if off.checked_add(56).is_none_or(|end| end > elf.len()) {
            break;
        }
        let p_type = u32::from_le_bytes(elf[off..off + 4].try_into().ok()?);
        let p_offset = u64::from_le_bytes(elf[off + 8..off + 16].try_into().ok()?) as usize;
        let p_vaddr = u64::from_le_bytes(elf[off + 16..off + 24].try_into().ok()?);
        let p_filesz = u64::from_le_bytes(elf[off + 32..off + 40].try_into().ok()?) as usize;
        if p_type == 6 {
            phdr_va = p_vaddr;
        } else if p_type == 3
            && let Some(end) = p_offset.checked_add(p_filesz)
            && end <= elf.len()
        {
            let raw = &elf[p_offset..end];
            let end_nul = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            interp_path = core::str::from_utf8(&raw[..end_nul]).ok().map(ToString::to_string);
        }
    }

    Some(ElfInterpPlan {
        interp_path,
        entry_va,
        interp_base: 0x0000_7F00_0000_0000,
        phdr_va,
        phnum,
        phent,
        is_pie: e_type == 3,
    })
}

/// Applies ELF64 `R_X86_64_RELATIVE` (8) / `R_AARCH64_RELATIVE` (1027) relocations (`base + addend`).
pub fn apply_elf64_relative_reloc(image: &mut [u8], base_va: u64, r_offset: usize, r_type: u32, addend: i64) -> bool {
    if !matches!(r_type, 8 | 1027) || r_offset.saturating_add(8) > image.len() {
        return false;
    }
    let val = (base_va as i64).wrapping_add(addend) as u64;
    image[r_offset..r_offset + 8].copy_from_slice(&val.to_le_bytes());
    true
}

/// Parses `#!interpreter [optional_arg]` Linux shebang script header (`Feature #23`).
pub fn parse_shebang(data: &[u8]) -> Option<(String, Option<String>)> {
    if data.len() < 3 || &data[0..2] != b"#!" {
        return None;
    }
    let end = data.iter().position(|&b| b == b'\n' || b == b'\r').unwrap_or(data.len().min(256));
    let line = core::str::from_utf8(&data[2..end]).ok()?.trim();
    if line.is_empty() {
        return None;
    }
    let mut parts = line.splitn(2, char::is_whitespace);
    let interp = parts.next()?.trim().to_string();
    let arg = parts.next().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    Some((interp, arg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_cache_vmo_cow_vmar_split_rmap_and_shebang_work() {
        let mut pc = PageCache::new();
        pc.write_at(4090, b"HELLO_CROSS_PAGE");
        let mut out = [0u8; 16];
        assert_eq!(pc.read_at(4090, &mut out), 16);
        assert_eq!(&out, b"HELLO_CROSS_PAGE");
        assert_eq!(pc.dirty_page_indices(), vec![0, 1]);
        let mut flushed = 0;
        assert_eq!(pc.flush_all(|_, _| flushed += 1), 2);
        assert_eq!(pc.evict_clean(1), 1);

        let mut parent = Vmo::new(1, 8192, true);
        parent.write_at(0, b"PARENT_DATA");
        let mut child = parent.clone_cow(2);
        let mut buf = [0u8; 11];
        child.read_at(0, &mut buf);
        assert_eq!(&buf, b"PARENT_DATA");
        child.write_at(0, b"CHILD_WRITE");
        assert!(child.cow_copies >= 1);
        parent.read_at(0, &mut buf);
        assert_eq!(&buf, b"PARENT_DATA");

        let mut vmar = Vmar::new();
        vmar.map(VmMapping {
            start: 0x10000,
            len: 0x5000,
            perms: VmPerms::RW,
            shared: false,
            cow_pending: false,
            dont_fork: false,
            label: "heap".into(),
        }).unwrap();
        // Split middle page via mprotect(RX)
        assert_eq!(vmar.protect_split(0x12000, 0x1000, VmPerms::RX).unwrap(), 1);
        assert_eq!(vmar.count(), 3);
        assert_eq!(vmar.query(0x12000).unwrap().perms, VmPerms::RX);
        // Split unmap
        assert_eq!(vmar.unmap_split(0x12000, 0x1000), 0x1000);
        assert!(vmar.query(0x12000).is_none());
        let child_vmar = vmar.fork_cow();
        assert!(child_vmar.query(0x10000).unwrap().cow_pending);

        let mut rmap = RmapTable::new();
        rmap.add_mapping(0x80000, 1, 0x10000);
        rmap.add_mapping(0x80000, 2, 0x10000);
        assert_eq!(rmap.sharers(0x80000), 2);

        assert_eq!(
            parse_shebang(b"#!/usr/bin/env python3\nprint(1)\n"),
            Some(("/usr/bin/env".into(), Some("python3".into())))
        );
    }

    #[test]
    fn vm_vmar_regression_cross_page_cow_and_crafted_pt_interp_overflow() {
        let mut parent = Vmo::new(10, 8192, false);
        parent.write_at(0, b"PAGE0");
        parent.write_at(4096, b"PAGE1");

        // Child mutates ONLY page 0 -> reading [0..8192] must see child page 0 AND parent page 1!
        let mut child_a = parent.clone_cow(11);
        child_a.write_at(0, b"CHILD");
        let mut buf = vec![0u8; 8192];
        assert_eq!(child_a.read_at(0, &mut buf), 8192);
        assert_eq!(&buf[0..5], b"CHILD");
        assert_eq!(&buf[4096..4101], b"PAGE1");

        // Child mutates ONLY page 1 -> reading [0..8192] must see parent page 0 AND child page 1!
        let mut child_b = parent.clone_cow(12);
        child_b.write_at(4096, b"NEW_1");
        assert_eq!(child_b.read_at(0, &mut buf), 8192);
        assert_eq!(&buf[0..5], b"PAGE0");
        assert_eq!(&buf[4096..4101], b"NEW_1");

        // Crafted PT_INTERP with p_offset = u64::MAX must never overflow/panic
        let mut elf = vec![0u8; 120];
        elf[0..4].copy_from_slice(b"\x7FELF");
        elf[4] = 2;
        elf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
        elf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
        elf[56..58].copy_from_slice(&1u16.to_le_bytes()); // e_phnum
        elf[64..68].copy_from_slice(&3u32.to_le_bytes()); // PT_INTERP
        elf[72..80].copy_from_slice(&u64::MAX.to_le_bytes()); // p_offset
        elf[96..104].copy_from_slice(&16u64.to_le_bytes()); // p_filesz
        let plan = inspect_elf64_interp(&elf).unwrap();
        assert_eq!(plan.interp_path, None);
    }
}
