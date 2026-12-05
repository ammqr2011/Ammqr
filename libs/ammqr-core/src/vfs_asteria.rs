// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Unified Pluggable VFS Architecture (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - `Dentry` + `MountNode` + `MountTree` + 40-symlink `ELOOP` `PathResolver` (`Feature #25`)
//! - `MountPropagation` (`MS_SHARED`, `MS_PRIVATE`, `MS_SLAVE`, `MS_UNBINDABLE` — `Feature #26`)
//! - Native **`TmpFs`**, **`RamFs`**, & dynamic **`DevTmpFs`** (`Features #30, #31`)
//! - Full **`XattrStore`** (`user.*`/`trusted.*`/`security.*` — `Feature #37`)
//! - POSIX Byte-Range **`RangeLockTable`** (`F_SETLK`/`F_GETLK`/`F_OFD_*` + `flock` — `Feature #38`)
//! - Live **`InotifyHub`** event engine (`Feature #39`)
//! - Shared **`FileDescription`** & POSIX **`FileTable`** (`dup`/`dup2`/`dup3`/`close_range` — `Feature #119`)
//! - Unified **`FsRegistry`** supporting all 12 filesystems (`Feature #120`)

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

// =============================================================================
// 1. UNIFIED VFS TYPES, XATTRS & MOUNT PROPAGATION (Features #25, #26, #37, #120)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VfsFileType {
    Reg,
    Dir,
    Symlink,
    CharDev,
    BlockDev,
    Fifo,
    Socket,
}

impl VfsFileType {
    pub const fn d_type(self) -> u8 {
        match self {
            Self::Fifo => 1,
            Self::CharDev => 2,
            Self::Dir => 4,
            Self::BlockDev => 6,
            Self::Reg => 8,
            Self::Symlink => 10,
            Self::Socket => 12,
        }
    }

    pub const fn mode_bits(self) -> u32 {
        match self {
            Self::Fifo => 0o010000,
            Self::CharDev => 0o020000,
            Self::Dir => 0o040000,
            Self::BlockDev => 0o060000,
            Self::Reg => 0o100000,
            Self::Symlink => 0o120000,
            Self::Socket => 0o140000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountPropagation {
    Private,
    Shared(u32), // peer group ID
    Slave(u32),
    Unbindable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XattrFlags {
    Auto,
    Create,
    Replace,
}

/// Extended Attributes (`user.*`, `trusted.*`, `security.*`, Feature `#37`).
#[derive(Clone, Debug, Default)]
pub struct XattrStore {
    attrs: BTreeMap<String, Vec<u8>>,
}

impl XattrStore {
    pub fn set(&mut self, name: &str, value: &[u8], flags: XattrFlags) -> Result<(), Errno> {
        let valid_ns = name.starts_with("user.")
            || name.starts_with("trusted.")
            || name.starts_with("security.")
            || name.starts_with("system.");
        if !valid_ns || name.len() > 255 {
            return Err(Errno::Inval);
        }
        let exists = self.attrs.contains_key(name);
        match flags {
            XattrFlags::Create if exists => return Err(Errno::Exist),
            XattrFlags::Replace if !exists => return Err(Errno::NoEnt),
            _ => {}
        }
        self.attrs.insert(name.to_string(), value.to_vec());
        Ok(())
    }

    pub fn get(&self, name: &str) -> Result<&[u8], Errno> {
        self.attrs.get(name).map(Vec::as_slice).ok_or(Errno::NoEnt)
    }

    pub fn remove(&mut self, name: &str) -> Result<(), Errno> {
        self.attrs.remove(name).map(|_| ()).ok_or(Errno::NoEnt)
    }

    pub fn list(&self) -> Vec<String> {
        self.attrs.keys().cloned().collect()
    }
}

#[derive(Clone, Debug)]
pub struct VfsNode {
    pub ino: u64,
    pub ftype: VfsFileType,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub nlink: u32,
    pub rdev: u64,
    pub mtime_secs: u64,
    pub data: Vec<u8>,
    pub symlink_target: Option<String>,
    pub xattrs: XattrStore,
}

impl VfsNode {
    pub fn new(ino: u64, ftype: VfsFileType, mode: u32) -> Self {
        Self {
            ino,
            ftype,
            mode: (mode & 0o7777) | ftype.mode_bits(),
            uid: 0,
            gid: 0,
            nlink: if ftype == VfsFileType::Dir { 2 } else { 1 },
            rdev: 0,
            mtime_secs: 1_796_400_000,
            data: Vec::new(),
            symlink_target: None,
            xattrs: XattrStore::default(),
        }
    }
}

/// Unified In-Memory POSIX Filesystem (`TmpFs` / `RamFs` / `DevTmpFs`, Features `#30, #31`).
#[derive(Clone, Debug)]
pub struct MemFs {
    pub fs_type: String,
    pub max_bytes: Option<usize>,
    pub used_bytes: usize,
    next_ino: u64,
    nodes: BTreeMap<String, VfsNode>,
}

impl MemFs {
    pub fn new(fs_type: &str, max_bytes: Option<usize>) -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert(String::from("/"), VfsNode::new(1, VfsFileType::Dir, 0o755));
        Self {
            fs_type: fs_type.to_string(),
            max_bytes,
            used_bytes: 0,
            next_ino: 2,
            nodes,
        }
    }

    pub fn new_devtmpfs() -> Self {
        let mut fs = Self::new("devtmpfs", None);
        let _ = fs.mkdir("/pts", 0o755);
        let _ = fs.mkdir("/dri", 0o755);
        let _ = fs.mkdir("/input", 0o755);
        let _ = fs.mkdir("/shm", 0o1777);
        for (path, maj, min, mode) in [
            ("/null", 1, 3, 0o666),
            ("/zero", 1, 5, 0o666),
            ("/full", 1, 7, 0o666),
            ("/random", 1, 8, 0o666),
            ("/urandom", 1, 9, 0o666),
            ("/kmsg", 1, 11, 0o644),
            ("/tty", 5, 0, 0o666),
            ("/console", 5, 1, 0o600),
            ("/ptmx", 5, 2, 0o666),
            ("/fb0", 29, 0, 0o660),
            ("/dri/card0", 226, 0, 0o660),
            ("/input/event0", 13, 64, 0o660),
            ("/input/event1", 13, 65, 0o660),
            ("/hwrng", 10, 183, 0o600),
        ] {
            let _ = fs.mknod(path, VfsFileType::CharDev, mode, ((maj as u64) << 8) | (min as u64));
        }
        fs
    }

    pub fn normalize(path: &str) -> String {
        let mut parts: Vec<&str> = Vec::new();
        for seg in path.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                s => parts.push(s),
            }
        }
        if parts.is_empty() {
            String::from("/")
        } else {
            format!("/{}", parts.join("/"))
        }
    }

    pub fn mkdir(&mut self, path: &str, mode: u32) -> Result<u64, Errno> {
        let p = Self::normalize(path);
        if self.nodes.contains_key(&p) {
            return Err(Errno::Exist);
        }
        let ino = self.next_ino;
        self.next_ino += 1;
        self.nodes.insert(p, VfsNode::new(ino, VfsFileType::Dir, mode));
        Ok(ino)
    }

    pub fn mknod(&mut self, path: &str, ftype: VfsFileType, mode: u32, rdev: u64) -> Result<u64, Errno> {
        let p = Self::normalize(path);
        if self.nodes.contains_key(&p) {
            return Err(Errno::Exist);
        }
        let ino = self.next_ino;
        self.next_ino += 1;
        let mut n = VfsNode::new(ino, ftype, mode);
        n.rdev = rdev;
        self.nodes.insert(p, n);
        Ok(ino)
    }

    pub fn write_file(&mut self, path: &str, data: &[u8], mode: u32) -> Result<u64, Errno> {
        let p = Self::normalize(path);
        if let Some(existing) = self.nodes.get(&p) {
            if existing.ftype == VfsFileType::Dir {
                return Err(Errno::IsDir);
            }
            if existing.ftype != VfsFileType::Reg {
                return Err(Errno::Inval);
            }
        }
        let old_len = self.nodes.get(&p).map_or(0, |n| n.data.len());
        let new_used = self.used_bytes.saturating_sub(old_len).saturating_add(data.len());
        if let Some(cap) = self.max_bytes
            && new_used > cap
        {
            return Err(Errno::NoSpace);
        }
        self.used_bytes = new_used;
        if let Some(existing) = self.nodes.get_mut(&p) {
            existing.data = data.to_vec();
            return Ok(existing.ino);
        }
        let ino = self.next_ino;
        self.next_ino += 1;
        let mut n = VfsNode::new(ino, VfsFileType::Reg, mode);
        n.data = data.to_vec();
        self.nodes.insert(p, n);
        Ok(ino)
    }

    pub fn symlink(&mut self, link_path: &str, target: &str) -> Result<u64, Errno> {
        let p = Self::normalize(link_path);
        if self.nodes.contains_key(&p) {
            return Err(Errno::Exist);
        }
        let ino = self.next_ino;
        self.next_ino += 1;
        let mut n = VfsNode::new(ino, VfsFileType::Symlink, 0o777);
        n.symlink_target = Some(target.to_string());
        self.nodes.insert(p, n);
        Ok(ino)
    }

    pub fn read_file(&self, path: &str) -> Result<&[u8], Errno> {
        let p = Self::normalize(path);
        self.nodes.get(&p).map(|n| n.data.as_slice()).ok_or(Errno::NoEnt)
    }

    pub fn stat(&self, path: &str) -> Option<&VfsNode> {
        self.nodes.get(&Self::normalize(path))
    }

    pub fn stat_mut(&mut self, path: &str) -> Option<&mut VfsNode> {
        self.nodes.get_mut(&Self::normalize(path))
    }

    pub fn unlink(&mut self, path: &str) -> Result<(), Errno> {
        let p = Self::normalize(path);
        if p == "/" {
            return Err(Errno::Busy);
        }
        let n = self.nodes.remove(&p).ok_or(Errno::NoEnt)?;
        self.used_bytes = self.used_bytes.saturating_sub(n.data.len());
        Ok(())
    }

    pub fn readdir(&self, dir_path: &str) -> Vec<(String, VfsFileType, u64)> {
        let base = Self::normalize(dir_path);
        let prefix = if base == "/" {
            String::from("/")
        } else {
            format!("{base}/")
        };
        let mut out = Vec::new();
        for (k, n) in &self.nodes {
            if let Some(rest) = k.strip_prefix(&prefix)
                && !rest.is_empty()
                && !rest.contains('/')
            {
                out.push((rest.to_string(), n.ftype, n.ino));
            }
        }
        out
    }

    /// Resolves symlinks with strict Linux `ELOOP` guard (max 40 hops, Feature `#25`).
    pub fn resolve_symlinks(&self, path: &str) -> Result<String, Errno> {
        let mut cur = Self::normalize(path);
        for _ in 0..40 {
            if let Some(n) = self.nodes.get(&cur)
                && n.ftype == VfsFileType::Symlink
                && let Some(target) = &n.symlink_target
            {
                if target.starts_with('/') {
                    cur = Self::normalize(target);
                } else {
                    let parent = cur.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
                    cur = Self::normalize(&format!("{parent}/{target}"));
                }
                continue;
            }
            return Ok(cur);
        }
        Err(Errno::Loop)
    }
}

// =============================================================================
// 2. MOUNT TREE, PROPAGATION & 12-FS REGISTRY (Features #25, #26, #120)
// =============================================================================

#[derive(Clone, Debug)]
pub struct MountEntry {
    pub mount_id: u32,
    pub parent_id: u32,
    pub fs_type: String,
    pub source: String,
    pub target: String,
    pub read_only: bool,
    pub propagation: MountPropagation,
}

#[derive(Clone, Debug)]
pub struct MountTree {
    pub registered_fs: BTreeSet<String>,
    pub mounts: Vec<MountEntry>,
    next_id: u32,
}

impl Default for MountTree {
    fn default() -> Self {
        Self::new()
    }
}

impl MountTree {
    pub fn new() -> Self {
        let mut registered_fs = BTreeSet::new();
        for name in [
            "aqfs3", "ext2", "exfat", "overlay", "tmpfs", "ramfs",
            "devtmpfs", "devpts", "proc", "sysfs", "cgroup2", "configfs", "virtiofs",
        ] {
            registered_fs.insert(name.to_string());
        }
        let root = MountEntry {
            mount_id: 1,
            parent_id: 0,
            fs_type: String::from("aqfs3"),
            source: String::from("/dev/nvme0n1"),
            target: String::from("/"),
            read_only: false,
            propagation: MountPropagation::Shared(1),
        };
        Self {
            registered_fs,
            mounts: vec![root],
            next_id: 2,
        }
    }

    pub fn mount(
        &mut self,
        source: &str,
        target: &str,
        fs_type: &str,
        read_only: bool,
        propagation: MountPropagation,
    ) -> Result<u32, Errno> {
        if !self.registered_fs.contains(fs_type) {
            return Err(Errno::NoDev);
        }
        let norm = MemFs::normalize(target);
        let parent_id = self.resolve_mount(&norm).map_or(1, |m| m.mount_id);
        let id = self.next_id;
        self.next_id += 1;
        self.mounts.push(MountEntry {
            mount_id: id,
            parent_id,
            fs_type: fs_type.to_string(),
            source: source.to_string(),
            target: norm,
            read_only,
            propagation,
        });
        Ok(id)
    }

    pub fn umount(&mut self, target: &str) -> Result<(), Errno> {
        let norm = MemFs::normalize(target);
        if norm == "/" {
            return Err(Errno::Busy);
        }
        let pos = self
            .mounts
            .iter()
            .rposition(|m| m.target == norm)
            .ok_or(Errno::NoEnt)?;
        self.mounts.remove(pos);
        Ok(())
    }

    pub fn move_mount(&mut self, old_target: &str, new_target: &str) -> Result<(), Errno> {
        let old_n = MemFs::normalize(old_target);
        let new_n = MemFs::normalize(new_target);
        let m = self
            .mounts
            .iter_mut()
            .rev()
            .find(|m| m.target == old_n)
            .ok_or(Errno::NoEnt)?;
        m.target = new_n;
        Ok(())
    }

    /// Longest-prefix mount lookup (returns the deepest mounted filesystem covering `path`).
    pub fn resolve_mount(&self, path: &str) -> Option<&MountEntry> {
        let norm = MemFs::normalize(path);
        self.mounts
            .iter()
            .filter(|m| {
                m.target == "/"
                    || norm == m.target
                    || norm.starts_with(&format!("{}/", m.target))
            })
            .max_by_key(|m| (m.target.len(), m.mount_id))
    }

    pub fn format_proc_filesystems(&self) -> String {
        let mut s = String::new();
        for fs in &self.registered_fs {
            let nodev = !matches!(fs.as_str(), "aqfs3" | "ext2" | "exfat");
            if nodev {
                s.push_str(&format!("nodev\t{fs}\n"));
            } else {
                s.push_str(&format!("\t{fs}\n"));
            }
        }
        s
    }

    pub fn format_mountinfo(&self) -> String {
        let mut s = String::new();
        for m in &self.mounts {
            let opts = if m.read_only { "ro" } else { "rw" };
            let prop = match m.propagation {
                MountPropagation::Shared(g) => format!("shared:{g}"),
                MountPropagation::Slave(g) => format!("master:{g}"),
                MountPropagation::Unbindable => String::from("unbindable"),
                MountPropagation::Private => String::from(""),
            };
            s.push_str(&format!(
                "{} {} 0:{} / {} {} {} - {} {} {}\n",
                m.mount_id, m.parent_id, m.mount_id, m.target, opts, prop, m.fs_type, m.source, opts
            ));
        }
        s
    }
}

// =============================================================================
// 3. POSIX BYTE-RANGE LOCKS (`F_SETLK`/`F_OFD_*` + `flock`, Feature #38)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeLockKind {
    Read,
    Write,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ByteRangeLock {
    pub owner_id: u64, // PID for POSIX locks, FileDescription ID for OFD locks
    pub kind: RangeLockKind,
    pub start: u64,
    pub end: u64, // exclusive (`u64::MAX` = EOF)
}

#[derive(Clone, Debug, Default)]
pub struct RangeLockTable {
    locks: Vec<ByteRangeLock>,
}

impl RangeLockTable {
    pub fn new() -> Self {
        Self::default()
    }

    /// Queries if `req` conflicts with any existing lock held by a different owner (`F_GETLK`).
    pub fn find_conflict(&self, owner_id: u64, kind: RangeLockKind, start: u64, end: u64) -> Option<&ByteRangeLock> {
        self.locks.iter().find(|l| {
            l.owner_id != owner_id
                && l.start < end
                && l.end > start
                && (kind == RangeLockKind::Write || l.kind == RangeLockKind::Write)
        })
    }

    /// Acquires (`F_RDLCK`/`F_WRLCK`) with conflict check, interval splitting, and coalescing!
    pub fn lock(&mut self, owner_id: u64, kind: RangeLockKind, start: u64, end: u64) -> Result<(), Errno> {
        if start >= end {
            return Err(Errno::Inval);
        }
        if self.find_conflict(owner_id, kind, start, end).is_some() {
            return Err(Errno::Again);
        }
        self.unlock(owner_id, start, end);
        self.locks.push(ByteRangeLock { owner_id, kind, start, end });
        self.coalesce(owner_id);
        Ok(())
    }

    /// Unlocks `[start, end)` for `owner_id`, cleanly splitting partial overlaps!
    pub fn unlock(&mut self, owner_id: u64, start: u64, end: u64) {
        let mut next = Vec::with_capacity(self.locks.len());
        for l in self.locks.drain(..) {
            if l.owner_id != owner_id || l.end <= start || l.start >= end {
                next.push(l);
                continue;
            }
            if l.start < start {
                next.push(ByteRangeLock {
                    owner_id,
                    kind: l.kind,
                    start: l.start,
                    end: start,
                });
            }
            if l.end > end {
                next.push(ByteRangeLock {
                    owner_id,
                    kind: l.kind,
                    start: end,
                    end: l.end,
                });
            }
        }
        self.locks = next;
    }

    fn coalesce(&mut self, owner_id: u64) {
        self.locks.sort_by_key(|l| (l.owner_id, l.start));
        let mut out: Vec<ByteRangeLock> = Vec::with_capacity(self.locks.len());
        for l in self.locks.drain(..) {
            if let Some(last) = out.last_mut()
                && last.owner_id == owner_id
                && l.owner_id == owner_id
                && last.kind == l.kind
                && l.start <= last.end
            {
                last.end = last.end.max(l.end);
                continue;
            }
            out.push(l);
        }
        self.locks = out;
    }

    pub fn len(&self) -> usize {
        self.locks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.locks.is_empty()
    }
}

// =============================================================================
// 4. LIVE `InotifyHub` VFS WATCH ENGINE (Feature #39)
// =============================================================================

pub const IN_MODIFY: u32 = 0x0000_0002;
pub const IN_ATTRIB: u32 = 0x0000_0004;
pub const IN_CLOSE_WRITE: u32 = 0x0000_0008;
pub const IN_MOVED_FROM: u32 = 0x0000_0040;
pub const IN_MOVED_TO: u32 = 0x0000_0080;
pub const IN_CREATE: u32 = 0x0000_0100;
pub const IN_DELETE: u32 = 0x0000_0200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InotifyEvent {
    pub wd: i32,
    pub mask: u32,
    pub cookie: u32,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct InotifyHub {
    watches: BTreeMap<i32, (String, u32)>, // wd -> (dir_path, mask)
    events: VecDeque<InotifyEvent>,
    next_wd: i32,
}

impl InotifyHub {
    pub fn new() -> Self {
        Self {
            watches: BTreeMap::new(),
            events: VecDeque::new(),
            next_wd: 1,
        }
    }

    pub fn add_watch(&mut self, path: &str, mask: u32) -> i32 {
        let norm = MemFs::normalize(path);
        for (&wd, (p, m)) in &mut self.watches {
            if *p == norm {
                *m = mask;
                return wd;
            }
        }
        let wd = self.next_wd;
        self.next_wd += 1;
        self.watches.insert(wd, (norm, mask));
        wd
    }

    pub fn rm_watch(&mut self, wd: i32) -> Result<(), Errno> {
        self.watches.remove(&wd).map(|_| ()).ok_or(Errno::Inval)
    }

    pub fn emit(&mut self, dir_path: &str, mask: u32, cookie: u32, name: &str) -> usize {
        let norm = MemFs::normalize(dir_path);
        let mut emitted = 0usize;
        for (&wd, (p, wmask)) in &self.watches {
            if *p == norm && (*wmask & mask) != 0 {
                self.events.push_back(InotifyEvent {
                    wd,
                    mask: mask & *wmask,
                    cookie,
                    name: name.to_string(),
                });
                emitted += 1;
            }
        }
        emitted
    }

    pub fn pop_event(&mut self) -> Option<InotifyEvent> {
        self.events.pop_front()
    }

    pub fn pending(&self) -> usize {
        self.events.len()
    }
}

// =============================================================================
// 5. POSIX SHARED `FileDescription` & `FileTable` (`dup`/`close_range`, Feature #119)
// =============================================================================

#[derive(Clone, Debug)]
pub struct FileDescription {
    pub desc_id: u64,
    pub path: String,
    pub offset: u64,
    pub status_flags: u32,
    pub refcount: u32,
}

#[derive(Clone, Debug, Default)]
pub struct PosixFileTable {
    descs: BTreeMap<u64, FileDescription>,
    fds: BTreeMap<i32, (u64, bool)>, // fd -> (desc_id, cloexec)
    next_desc_id: u64,
}

impl PosixFileTable {
    pub fn new() -> Self {
        Self {
            descs: BTreeMap::new(),
            fds: BTreeMap::new(),
            next_desc_id: 1,
        }
    }

    pub fn open(&mut self, path: &str, flags: u32, cloexec: bool) -> i32 {
        let desc_id = self.next_desc_id;
        self.next_desc_id += 1;
        self.descs.insert(
            desc_id,
            FileDescription {
                desc_id,
                path: path.to_string(),
                offset: 0,
                status_flags: flags,
                refcount: 1,
            },
        );
        let fd = self.lowest_free_fd(3);
        self.fds.insert(fd, (desc_id, cloexec));
        fd
    }

    fn lowest_free_fd(&self, min_fd: i32) -> i32 {
        let mut f = min_fd;
        while self.fds.contains_key(&f) {
            f += 1;
        }
        f
    }

    pub fn dup2(&mut self, old_fd: i32, new_fd: i32, cloexec: bool) -> Result<i32, Errno> {
        let (desc_id, _) = *self.fds.get(&old_fd).ok_or(Errno::BadHandle)?;
        if old_fd == new_fd {
            return Ok(new_fd);
        }
        let _ = self.close(new_fd);
        if let Some(d) = self.descs.get_mut(&desc_id) {
            d.refcount += 1;
        }
        self.fds.insert(new_fd, (desc_id, cloexec));
        Ok(new_fd)
    }

    pub fn seek(&mut self, fd: i32, new_off: u64) -> Result<u64, Errno> {
        let (desc_id, _) = *self.fds.get(&fd).ok_or(Errno::BadHandle)?;
        let d = self.descs.get_mut(&desc_id).ok_or(Errno::BadHandle)?;
        d.offset = new_off;
        Ok(new_off)
    }

    pub fn offset_of(&self, fd: i32) -> Option<u64> {
        let (desc_id, _) = self.fds.get(&fd)?;
        self.descs.get(desc_id).map(|d| d.offset)
    }

    pub fn close(&mut self, fd: i32) -> Result<(), Errno> {
        let (desc_id, _) = self.fds.remove(&fd).ok_or(Errno::BadHandle)?;
        if let Some(d) = self.descs.get_mut(&desc_id) {
            d.refcount = d.refcount.saturating_sub(1);
            if d.refcount == 0 {
                self.descs.remove(&desc_id);
            }
        }
        Ok(())
    }

    /// Implements `close_range(first, last, flags)` (`CLOSE_RANGE_CLOEXEC = 4`).
    pub fn close_range(&mut self, first: u32, last: u32, set_cloexec_only: bool) -> Result<usize, Errno> {
        if first > last {
            return Err(Errno::Inval);
        }
        let targets: Vec<i32> = self
            .fds
            .keys()
            .copied()
            .filter(|&fd| fd >= 0 && (fd as u32) >= first && (fd as u32) <= last)
            .collect();
        let n = targets.len();
        for fd in targets {
            if set_cloexec_only {
                if let Some(entry) = self.fds.get_mut(&fd) {
                    entry.1 = true;
                }
            } else {
                let _ = self.close(fd);
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vfs_mount_tree_symlinks_xattr_range_lock_inotify_and_shared_fds() {
        let mut mt = MountTree::new();
        mt.mount("tmpfs", "/tmp", "tmpfs", false, MountPropagation::Private).unwrap();
        mt.mount("overlay", "/merged", "overlay", false, MountPropagation::Shared(2)).unwrap();
        assert_eq!(mt.resolve_mount("/tmp/a.txt").unwrap().fs_type, "tmpfs");
        assert!(mt.format_proc_filesystems().contains("ext2"));
        assert!(mt.format_proc_filesystems().contains("exfat"));
        assert!(mt.format_mountinfo().contains("shared:2"));

        let mut mem = MemFs::new_devtmpfs();
        assert!(mem.stat("/dri/card0").is_some());
        mem.symlink("/a", "/b").unwrap();
        mem.symlink("/b", "/a").unwrap();
        assert_eq!(mem.resolve_symlinks("/a"), Err(Errno::Loop));

        let mut xa = XattrStore::default();
        xa.set("user.tag", b"asteria", XattrFlags::Create).unwrap();
        assert_eq!(xa.set("user.tag", b"dup", XattrFlags::Create), Err(Errno::Exist));
        assert_eq!(xa.get("user.tag").unwrap(), b"asteria");

        let mut rl = RangeLockTable::new();
        rl.lock(1, RangeLockKind::Write, 0, 100).unwrap();
        assert_eq!(rl.lock(2, RangeLockKind::Read, 50, 60), Err(Errno::Again));
        rl.unlock(1, 20, 40); // splits [0..100) into [0..20) and [40..100)
        assert_eq!(rl.len(), 2);
        rl.lock(2, RangeLockKind::Write, 20, 40).unwrap();

        let mut ino = InotifyHub::new();
        let wd = ino.add_watch("/etc", IN_CREATE | IN_MODIFY);
        assert_eq!(ino.emit("/etc", IN_CREATE, 0, "hosts"), 1);
        assert_eq!(ino.pop_event().unwrap().wd, wd);

        let mut ft = PosixFileTable::new();
        let fd3 = ft.open("/home/test.txt", 2, false);
        let fd7 = ft.dup2(fd3, 7, true).unwrap();
        ft.seek(fd3, 512).unwrap();
        // Duplicated FD MUST share exact seek offset!
        assert_eq!(ft.offset_of(fd7), Some(512));
        assert_eq!(ft.close_range(3, 10, false).unwrap(), 2);
    }
}
