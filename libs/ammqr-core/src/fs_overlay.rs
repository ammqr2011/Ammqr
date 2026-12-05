// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Native **`OverlayFS`** Union Filesystem (`Feature #29`, `#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Stacks one or more read-only `lower` layers beneath a writable `upper` layer:
//! - Transparent **Copy-Up** into `upper` on write/truncate/chmod (lower stays immutable!)
//! - **Whiteout** (`0:0` char device) masking deleted lower files
//! - **Opaque Directory** (`trusted.overlay.opaque="y"`) masking lower dir children after `rmdir`+`mkdir`
//! - Deduplicated merged `readdir` across upper + lower layers!

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::vfs_asteria::{MemFs, VfsFileType, XattrFlags};

const OPAQUE_XATTR: &str = "trusted.overlay.opaque";

/// Container-grade union filesystem (`OverlayFS`).
#[derive(Clone, Debug)]
pub struct OverlayFs {
    pub lowers: Vec<MemFs>,
    pub upper: MemFs,
    pub copy_ups: u64,
    pub whiteouts: u64,
}

impl OverlayFs {
    pub fn new(lowers: Vec<MemFs>, upper: MemFs) -> Self {
        Self {
            lowers,
            upper,
            copy_ups: 0,
            whiteouts: 0,
        }
    }

    fn is_whiteout(fs: &MemFs, path: &str) -> bool {
        fs.stat(path)
            .is_some_and(|n| n.ftype == VfsFileType::CharDev && n.rdev == 0)
    }

    fn has_opaque_ancestor(&self, path: &str) -> bool {
        let mut cur = MemFs::normalize(path);
        while let Some((parent, _)) = cur.rsplit_once('/') {
            let dir = if parent.is_empty() { "/" } else { parent };
            if let Some(n) = self.upper.stat(dir)
                && n.xattrs.get(OPAQUE_XATTR).ok() == Some(b"y")
            {
                return true;
            }
            if dir == "/" {
                break;
            }
            cur = dir.to_string();
        }
        false
    }

    /// Reads a file from `upper` first (respecting whiteouts/opaque dirs), falling back through `lowers`.
    pub fn read_file(&self, path: &str) -> Result<Vec<u8>, Errno> {
        let p = MemFs::normalize(path);
        if Self::is_whiteout(&self.upper, &p) {
            return Err(Errno::NoEnt);
        }
        if let Ok(data) = self.upper.read_file(&p) {
            return Ok(data.to_vec());
        }
        if self.has_opaque_ancestor(&p) {
            return Err(Errno::NoEnt);
        }
        for lower in &self.lowers {
            if Self::is_whiteout(lower, &p) {
                return Err(Errno::NoEnt);
            }
            if let Ok(data) = lower.read_file(&p) {
                return Ok(data.to_vec());
            }
        }
        Err(Errno::NoEnt)
    }

    /// Writes a file via Copy-Up: promotes lower file into `upper` if needed, leaving `lowers` immutable!
    pub fn write_file(&mut self, path: &str, data: &[u8]) -> Result<(), Errno> {
        let p = MemFs::normalize(path);
        if Self::is_whiteout(&self.upper, &p) {
            let _ = self.upper.unlink(&p);
        } else if self.upper.stat(&p).is_none()
            && self.lowers.iter().any(|l| l.stat(&p).is_some())
        {
            self.copy_ups += 1;
        }
        self.upper.write_file(&p, data, 0o644)?;
        Ok(())
    }

    /// Appends to a file, performing true Copy-Up from `lower` into `upper` before mutating!
    pub fn append_file(&mut self, path: &str, suffix: &[u8]) -> Result<(), Errno> {
        let p = MemFs::normalize(path);
        let mut merged = self.read_file(&p).unwrap_or_default();
        if Self::is_whiteout(&self.upper, &p) {
            let _ = self.upper.unlink(&p);
        } else if self.upper.stat(&p).is_none() && !merged.is_empty() {
            self.copy_ups += 1;
        }
        merged.extend_from_slice(suffix);
        self.upper.write_file(&p, &merged, 0o644)?;
        Ok(())
    }

    /// Deletes a path: creates a `0:0` whiteout in `upper` if the entry exists in any `lower` layer!
    pub fn unlink(&mut self, path: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(path);
        let exists_upper = self.upper.stat(&p).is_some() && !Self::is_whiteout(&self.upper, &p);
        let exists_lower = self.lowers.iter().any(|l| l.stat(&p).is_some());
        if !exists_upper && !exists_lower {
            return Err(Errno::NoEnt);
        }
        if exists_upper {
            let _ = self.upper.unlink(&p);
        }
        if exists_lower {
            self.upper.mknod(&p, VfsFileType::CharDev, 0, 0)?;
            self.whiteouts += 1;
        }
        Ok(())
    }

    /// Replaces a lower directory with an opaque upper directory (`trusted.overlay.opaque="y"`).
    pub fn mkdir_opaque(&mut self, path: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(path);
        if self.upper.stat(&p).is_none() {
            self.upper.mkdir(&p, 0o755)?;
        }
        if let Some(n) = self.upper.stat_mut(&p) {
            n.xattrs.set(OPAQUE_XATTR, b"y", XattrFlags::Auto)?;
        }
        Ok(())
    }

    /// Merged deduplicated directory listing hiding whiteouts and masked opaque subtrees!
    pub fn readdir(&self, dir_path: &str) -> Vec<String> {
        let base = MemFs::normalize(dir_path);
        let mut hidden = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        let opaque = self
            .upper
            .stat(&base)
            .is_some_and(|n| n.xattrs.get(OPAQUE_XATTR).ok() == Some(b"y"));

        for (name, ftype, _) in self.upper.readdir(&base) {
            let full = if base == "/" { format!("/{name}") } else { format!("{base}/{name}") };
            if ftype == VfsFileType::CharDev && Self::is_whiteout(&self.upper, &full) {
                hidden.insert(name);
            } else if seen.insert(name.clone()) {
                out.push(name);
            }
        }
        if !opaque {
            for lower in &self.lowers {
                for (name, _, _) in lower.readdir(&base) {
                    if !hidden.contains(&name) && seen.insert(name.clone()) {
                        out.push(name);
                    }
                }
            }
        }
        out.sort();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlayfs_copy_up_whiteout_opaque_and_merged_readdir() {
        let mut lower = MemFs::new("ext2", None);
        lower.write_file("/base.conf", b"v1", 0o644).unwrap();
        lower.write_file("/remove_me.txt", b"bye", 0o644).unwrap();
        lower.mkdir("/etc", 0o755).unwrap();
        lower.write_file("/etc/old.cfg", b"old", 0o644).unwrap();

        let mut ov = OverlayFs::new(alloc::vec![lower], MemFs::new("tmpfs", None));
        // 1. Copy-up append keeps lower untouched!
        ov.append_file("/base.conf", b"+upper").unwrap();
        assert_eq!(ov.read_file("/base.conf").unwrap(), b"v1+upper");
        assert_eq!(ov.lowers[0].read_file("/base.conf").unwrap(), b"v1");
        assert!(ov.copy_ups >= 1);

        // 2. Whiteout hides deleted lower file
        ov.unlink("/remove_me.txt").unwrap();
        assert_eq!(ov.read_file("/remove_me.txt"), Err(Errno::NoEnt));
        assert!(!ov.readdir("/").contains(&String::from("remove_me.txt")));
        assert_eq!(ov.whiteouts, 1);

        // 3. Opaque directory masks lower `/etc/old.cfg`
        ov.mkdir_opaque("/etc").unwrap();
        ov.write_file("/etc/new.cfg", b"new").unwrap();
        assert_eq!(ov.read_file("/etc/old.cfg"), Err(Errno::NoEnt));
        assert_eq!(ov.readdir("/etc"), alloc::vec![String::from("new.cfg")]);
    }
}
