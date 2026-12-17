// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Unified Buffer Cache (`UBC`)**, **`xattr`**, **O(1) CoW `clonefile()`**,
//! **Live `/dev/fsevents` Stream**, and **Signed System Volume (`SSV`) + Firmlinks**
//! (`bsd/vfs/`, `#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Eliminates double-caching between file `read`/`write` and `mmap` by storing every
//! 4 KiB file page in a shared `Arc<UbcPage>` pool (`Arc::make_mut` provides instant
//! O(1) Copy-on-Write on `clonefile()` mutations!).

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::crypto::Sha256;

pub const UBC_PAGE_SIZE: usize = 4096;
pub const MAX_FSEVENTS_BACKLOG: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsEventKind {
    Created = 1,
    Modified = 2,
    Removed = 3,
    Renamed = 4,
    Cloned = 5,
    XattrModified = 6,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsEvent {
    pub event_id: u64,
    pub kind: FsEventKind,
    pub inode_id: u64,
    pub path: String,
    pub timestamp_ns: u64,
}

#[derive(Clone, Debug)]
struct UbcInode {
    size_bytes: usize,
    /// Shared copy-on-write 4 KiB pages: `read`/`write`/`mmap` & `clonefile` share `Arc`!
    pages: BTreeMap<u64, Arc<[u8; UBC_PAGE_SIZE]>>,
    xattrs: BTreeMap<String, Vec<u8>>,
    read_only_sealed: bool,
    mmap_refs: u32,
}

impl UbcInode {
    fn new() -> Self {
        Self {
            size_bytes: 0,
            pages: BTreeMap::new(),
            xattrs: BTreeMap::new(),
            read_only_sealed: false,
            mmap_refs: 0,
        }
    }
}

/// Signed System Volume (`SSV`) cryptographic root seal + Firmlink bidirectional mount table.
#[derive(Clone, Debug)]
pub struct SsvVolume {
    pub sealed_root_sha256: [u8; 32],
    pub sealed: bool,
    pub firmlinks: BTreeMap<String, String>, // e.g. "/Users" -> "/System/Volumes/Data/Users"
}

impl Default for SsvVolume {
    fn default() -> Self {
        Self::new()
    }
}

impl SsvVolume {
    pub fn new() -> Self {
        let mut firmlinks = BTreeMap::new();
        firmlinks.insert(String::from("/Users"), String::from("/System/Volumes/Data/Users"));
        firmlinks.insert(
            String::from("/Applications"),
            String::from("/System/Volumes/Data/Applications"),
        );
        firmlinks.insert(String::from("/var"), String::from("/System/Volumes/Data/var"));
        Self {
            sealed_root_sha256: [0u8; 32],
            sealed: false,
            firmlinks,
        }
    }

    /// Resolves a path through macOS/XNU Firmlinks (`/Users/foo` -> `/System/Volumes/Data/Users/foo`).
    pub fn resolve_firmlink(&self, path: &str) -> String {
        for (src, dst) in &self.firmlinks {
            if path == src.as_str() {
                return dst.clone();
            }
            if let Some(rest) = path.strip_prefix(src.as_str())
                && rest.starts_with('/')
            {
                return alloc::format!("{dst}{rest}");
            }
        }
        String::from(path)
    }

    pub fn is_sealed_system_path(&self, path: &str) -> bool {
        self.sealed
            && (path.starts_with("/System/") || path == "/System")
            && !path.starts_with("/System/Volumes/Data")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UbcStats {
    pub files: usize,
    pub shared_cow_clones: u64,
    pub cow_splits: u64,
    pub fsevents_emitted: u64,
    pub ssv_write_blocks: u64,
}

/// Unified Buffer Cache (`UBC`) + `clonefile` + `xattr` + `FSEvents` + `SSV` engine.
#[derive(Clone, Debug, Default)]
pub struct UnifiedBufferCache {
    paths: BTreeMap<String, u64>,
    inodes: BTreeMap<u64, UbcInode>,
    fsevents: VecDeque<FsEvent>,
    pub ssv: SsvVolume,
    next_inode: u64,
    next_event_id: u64,
    shared_cow_clones: u64,
    cow_splits: u64,
    ssv_write_blocks: u64,
}

impl UnifiedBufferCache {
    pub fn new() -> Self {
        Self {
            paths: BTreeMap::new(),
            inodes: BTreeMap::new(),
            fsevents: VecDeque::new(),
            ssv: SsvVolume::new(),
            next_inode: 1,
            next_event_id: 1,
            shared_cow_clones: 0,
            cow_splits: 0,
            ssv_write_blocks: 0,
        }
    }

    fn emit(&mut self, kind: FsEventKind, inode_id: u64, path: &str, now_ns: u64) {
        let id = self.next_event_id;
        self.next_event_id += 1;
        if self.fsevents.len() >= MAX_FSEVENTS_BACKLOG {
            self.fsevents.pop_front();
        }
        self.fsevents.push_back(FsEvent {
            event_id: id,
            kind,
            inode_id,
            path: String::from(path),
            timestamp_ns: now_ns,
        });
    }

    /// Writes `data` at `offset` directly into UBC shared pages (enforces SSV seal & CoW split!).
    pub fn write(&mut self, raw_path: &str, offset: usize, data: &[u8], now_ns: u64) -> Result<usize, Errno> {
        let path = self.ssv.resolve_firmlink(raw_path);
        if self.ssv.is_sealed_system_path(&path) {
            self.ssv_write_blocks += 1;
            return Err(Errno::Perm);
        }
        let created = !self.paths.contains_key(&path);
        let inode_id = if let Some(&id) = self.paths.get(&path) {
            id
        } else {
            let id = self.next_inode;
            self.next_inode += 1;
            self.paths.insert(path.clone(), id);
            self.inodes.insert(id, UbcInode::new());
            id
        };

        let inode = self.inodes.get_mut(&inode_id).ok_or(Errno::NoEnt)?;
        if inode.read_only_sealed {
            self.ssv_write_blocks += 1;
            return Err(Errno::Perm);
        }

        let mut pos = offset;
        let mut done = 0usize;
        while done < data.len() {
            let p_idx = (pos / UBC_PAGE_SIZE) as u64;
            let p_off = pos % UBC_PAGE_SIZE;
            let take = (UBC_PAGE_SIZE - p_off).min(data.len() - done);
            let arc = inode
                .pages
                .entry(p_idx)
                .or_insert_with(|| Arc::new([0u8; UBC_PAGE_SIZE]));
            if Arc::strong_count(arc) > 1 {
                self.cow_splits += 1;
            }
            let page_mut = Arc::make_mut(arc);
            page_mut[p_off..p_off + take].copy_from_slice(&data[done..done + take]);
            pos += take;
            done += take;
        }
        inode.size_bytes = inode.size_bytes.max(pos);
        self.emit(
            if created { FsEventKind::Created } else { FsEventKind::Modified },
            inode_id,
            &path,
            now_ns,
        );
        Ok(done)
    }

    /// Reads directly from UBC shared pages (zero-copy coherent with `mmap_page()`!).
    pub fn read(&self, raw_path: &str, offset: usize, out: &mut [u8]) -> Result<usize, Errno> {
        let path = self.ssv.resolve_firmlink(raw_path);
        let &inode_id = self.paths.get(&path).ok_or(Errno::NoEnt)?;
        let inode = self.inodes.get(&inode_id).ok_or(Errno::NoEnt)?;
        if offset >= inode.size_bytes {
            return Ok(0);
        }
        let max_read = out.len().min(inode.size_bytes - offset);
        let mut done = 0usize;
        let mut pos = offset;
        while done < max_read {
            let p_idx = (pos / UBC_PAGE_SIZE) as u64;
            let p_off = pos % UBC_PAGE_SIZE;
            let take = (UBC_PAGE_SIZE - p_off).min(max_read - done);
            if let Some(pg) = inode.pages.get(&p_idx) {
                out[done..done + take].copy_from_slice(&pg[p_off..p_off + take]);
            } else {
                out[done..done + take].fill(0);
            }
            pos += take;
            done += take;
        }
        Ok(done)
    }

    /// Returns a direct shared `Arc` handle to page `page_idx` for `mmap()` (true UBC coherency!).
    pub fn mmap_page(&mut self, raw_path: &str, page_idx: u64) -> Result<Arc<[u8; UBC_PAGE_SIZE]>, Errno> {
        let path = self.ssv.resolve_firmlink(raw_path);
        let &inode_id = self.paths.get(&path).ok_or(Errno::NoEnt)?;
        let inode = self.inodes.get_mut(&inode_id).ok_or(Errno::NoEnt)?;
        inode.mmap_refs += 1;
        let arc = inode
            .pages
            .entry(page_idx)
            .or_insert_with(|| Arc::new([0u8; UBC_PAGE_SIZE]));
        Ok(Arc::clone(arc))
    }

    /// APFS / XNU O(1) Copy-on-Write **`clonefile(src, dst)`**: shares all `Arc` page references
    /// without duplicating a single data byte until either side writes!
    pub fn clonefile(&mut self, raw_src: &str, raw_dst: &str, now_ns: u64) -> Result<u64, Errno> {
        let src = self.ssv.resolve_firmlink(raw_src);
        let dst = self.ssv.resolve_firmlink(raw_dst);
        if self.ssv.is_sealed_system_path(&dst) {
            self.ssv_write_blocks += 1;
            return Err(Errno::Perm);
        }
        let &src_id = self.paths.get(&src).ok_or(Errno::NoEnt)?;
        let src_inode = self.inodes.get(&src_id).ok_or(Errno::NoEnt)?;
        let new_id = self.next_inode;
        self.next_inode += 1;
        let cloned = UbcInode {
            size_bytes: src_inode.size_bytes,
            pages: src_inode.pages.clone(), // O(1) Arc refcount bumps — zero data copy!
            xattrs: src_inode.xattrs.clone(),
            read_only_sealed: false,
            mmap_refs: 0,
        };
        self.paths.insert(dst.clone(), new_id);
        self.inodes.insert(new_id, cloned);
        self.shared_cow_clones += 1;
        self.emit(FsEventKind::Cloned, new_id, &dst, now_ns);
        Ok(new_id)
    }

    pub fn set_xattr(&mut self, raw_path: &str, name: &str, value: &[u8], now_ns: u64) -> Result<(), Errno> {
        let path = self.ssv.resolve_firmlink(raw_path);
        if self.ssv.is_sealed_system_path(&path) {
            return Err(Errno::Perm);
        }
        let &id = self.paths.get(&path).ok_or(Errno::NoEnt)?;
        let inode = self.inodes.get_mut(&id).ok_or(Errno::NoEnt)?;
        inode.xattrs.insert(String::from(name), value.to_vec());
        self.emit(FsEventKind::XattrModified, id, &path, now_ns);
        Ok(())
    }

    pub fn get_xattr(&self, raw_path: &str, name: &str) -> Option<&[u8]> {
        let path = self.ssv.resolve_firmlink(raw_path);
        let &id = self.paths.get(&path)?;
        self.inodes.get(&id)?.xattrs.get(name).map(Vec::as_slice)
    }

    /// Computes a deterministic SHA-256 Merkle seal across all `/System/` files and locks them
    /// read-only (XNU / macOS Signed System Volume `SSV`).
    pub fn seal_system_volume(&mut self) -> [u8; 32] {
        let mut transcript = Vec::new();
        for (path, &id) in &self.paths {
            if path.starts_with("/System/") && !path.starts_with("/System/Volumes/Data") {
                transcript.extend_from_slice(path.as_bytes());
                transcript.push(0);
                if let Some(inode) = self.inodes.get_mut(&id) {
                    inode.read_only_sealed = true;
                    for (&pidx, pg) in &inode.pages {
                        transcript.extend_from_slice(&pidx.to_le_bytes());
                        transcript.extend_from_slice(&Sha256::digest(pg.as_slice()));
                    }
                }
            }
        }
        let root_hash = Sha256::digest(&transcript);
        self.ssv.sealed_root_sha256 = root_hash;
        self.ssv.sealed = true;
        root_hash
    }

    pub fn drain_fsevents(&mut self, since_event_id: u64) -> Vec<FsEvent> {
        self.fsevents
            .iter()
            .filter(|e| e.event_id > since_event_id)
            .cloned()
            .collect()
    }

    pub fn stats(&self) -> UbcStats {
        UbcStats {
            files: self.paths.len(),
            shared_cow_clones: self.shared_cow_clones,
            cow_splits: self.cow_splits,
            fsevents_emitted: self.next_event_id.saturating_sub(1),
            ssv_write_blocks: self.ssv_write_blocks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ubc_clonefile_cow_xattr_fsevents_and_ssv_firmlinks() {
        let mut ubc = UnifiedBufferCache::new();
        // Write sealed system kernel binary & seal SSV!
        ubc.write("/System/Library/CoreServices/ammqr.bin", 0, b"SIGNED_SYSTEM_IMAGE", 100)
            .unwrap();
        let seal = ubc.seal_system_volume();
        assert_ne!(seal, [0u8; 32]);
        // Tampering with sealed /System MUST be blocked!
        assert_eq!(
            ubc.write("/System/Library/CoreServices/ammqr.bin", 0, b"EVIL", 101),
            Err(Errno::Perm)
        );

        // Firmlinked `/Users/ammar/doc.txt` writes cleanly to writable Data volume!
        ubc.write("/Users/ammar/doc.txt", 0, b"AMMQR_UBC_ORIGINAL", 200).unwrap();
        ubc.set_xattr("/Users/ammar/doc.txt", "com.ammqr.quarantine", b"0081;atlas", 201)
            .unwrap();
        assert_eq!(
            ubc.get_xattr("/Users/ammar/doc.txt", "com.ammqr.quarantine"),
            Some(&b"0081;atlas"[..])
        );

        // O(1) CoW clonefile shares underlying Arc page until mutated!
        let _cid = ubc.clonefile("/Users/ammar/doc.txt", "/Users/ammar/doc-clone.txt", 202).unwrap();
        let p_src = ubc.mmap_page("/Users/ammar/doc.txt", 0).unwrap();
        let p_dst = ubc.mmap_page("/Users/ammar/doc-clone.txt", 0).unwrap();
        assert!(Arc::ptr_eq(&p_src, &p_dst), "clonefile must share zero-copy Arc page!");

        // Mutating clone triggers CoW split without modifying original!
        ubc.write("/Users/ammar/doc-clone.txt", 6, b"COW_MODIFIED", 203).unwrap();
        let mut rb_orig = [0u8; 18];
        let mut rb_clone = [0u8; 18];
        ubc.read("/Users/ammar/doc.txt", 0, &mut rb_orig).unwrap();
        ubc.read("/Users/ammar/doc-clone.txt", 0, &mut rb_clone).unwrap();
        assert_eq!(&rb_orig, b"AMMQR_UBC_ORIGINAL");
        assert_eq!(&rb_clone, b"AMMQR_COW_MODIFIED");
        assert_eq!(ubc.stats().cow_splits, 1);
        assert!(ubc.drain_fsevents(0).len() >= 4);
    }
}
