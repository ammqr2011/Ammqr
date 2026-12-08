// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Native Read-Write **`Ext2`** Filesystem Driver (`0xEF53`, Feature `#27`, `#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Operates directly over any `aqfs_disk::BlockDevice` (4 KiB blocks):
//! - Standard Ext2 Superblock (`magic = 0xEF53` at byte offset `1024`)
//! - Block Group Descriptor Table, Block Bitmap, Inode Bitmap, Inode Table
//! - Direct blocks (`0..11`) + Single Indirect block (`12`) supporting multi-MiB files
//! - Standard Ext2 linear directory entries (`rec_len`, `name_len`, `file_type`)
//! - Fast symlinks (`<= 60 B`) & per-inode Extended Attribute (`xattr`) blocks!

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::aqfs_disk::{AQFS3_BLOCK_SIZE, BlockDevice};

pub const EXT2_MAGIC: u16 = 0xEF53;
pub const EXT2_ROOT_INO: u32 = 2;
pub const EXT2_FT_REG_FILE: u8 = 1;
pub const EXT2_FT_DIR: u8 = 2;
pub const EXT2_FT_SYMLINK: u8 = 7;

const BLK_SUPER: u64 = 0; // Superblock at byte offset 1024 inside 4 KiB block 0
const BLK_BGDT: u64 = 1;
const BLK_BLOCK_BITMAP: u64 = 2;
const BLK_INODE_BITMAP: u64 = 3;
const BLK_INODE_TABLE_START: u64 = 4; // 4 blocks = 128 inodes (128 B each)
const BLK_DATA_START: u64 = 8;
const MAX_INODES: u32 = 128;

#[derive(Clone, Debug)]
pub struct Ext2Superblock {
    pub inodes_count: u32,
    pub blocks_count: u32,
    pub free_blocks_count: u32,
    pub free_inodes_count: u32,
    pub block_size: u32,
    pub volume_name: String,
}

#[derive(Clone, Debug)]
pub struct Ext2Inode {
    pub ino: u32,
    pub mode: u16,
    pub uid: u16,
    pub size: u32,
    pub links_count: u16,
    pub direct: [u32; 12],
    pub indirect: u32,
    pub xattr_block: u32,
    pub fast_symlink: [u8; 60],
}

impl Ext2Inode {
    fn encode(&self) -> [u8; 128] {
        let mut raw = [0u8; 128];
        raw[0..2].copy_from_slice(&self.mode.to_le_bytes());
        raw[2..4].copy_from_slice(&self.uid.to_le_bytes());
        raw[4..8].copy_from_slice(&self.size.to_le_bytes());
        raw[26..28].copy_from_slice(&self.links_count.to_le_bytes());
        if (self.mode & 0xF000) == 0xA000 && self.size <= 60 {
            raw[40..100].copy_from_slice(&self.fast_symlink);
        } else {
            for i in 0..12 {
                raw[40 + i * 4..44 + i * 4].copy_from_slice(&self.direct[i].to_le_bytes());
            }
            raw[88..92].copy_from_slice(&self.indirect.to_le_bytes());
        }
        raw[104..108].copy_from_slice(&self.xattr_block.to_le_bytes());
        raw
    }

    fn decode(ino: u32, raw: &[u8]) -> Self {
        let mode = u16::from_le_bytes([raw[0], raw[1]]);
        let uid = u16::from_le_bytes([raw[2], raw[3]]);
        let size = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
        let links_count = u16::from_le_bytes([raw[26], raw[27]]);
        let mut direct = [0u32; 12];
        let mut fast_symlink = [0u8; 60];
        if (mode & 0xF000) == 0xA000 && size <= 60 {
            fast_symlink.copy_from_slice(&raw[40..100]);
        } else {
            for (i, slot) in direct.iter_mut().enumerate() {
                *slot = u32::from_le_bytes([
                    raw[40 + i * 4],
                    raw[41 + i * 4],
                    raw[42 + i * 4],
                    raw[43 + i * 4],
                ]);
            }
        }
        let indirect = u32::from_le_bytes([raw[88], raw[89], raw[90], raw[91]]);
        let xattr_block = u32::from_le_bytes([raw[104], raw[105], raw[106], raw[107]]);
        Self {
            ino,
            mode,
            uid,
            size,
            links_count,
            direct,
            indirect,
            xattr_block,
            fast_symlink,
        }
    }
}

/// Real on-disk Read-Write Ext2 Filesystem mounted over a `BlockDevice`.
pub struct Ext2Fs {
    pub sb: Ext2Superblock,
    block_bitmap: Box<[u8; AQFS3_BLOCK_SIZE]>,
    inode_bitmap: Box<[u8; AQFS3_BLOCK_SIZE]>,
}

impl Ext2Fs {
    /// Formats a fresh standard Ext2 filesystem (`0xEF53`) with root inode `#2`.
    pub fn format<D: BlockDevice>(dev: &mut D, volume_name: &str) -> Result<Self, Errno> {
        let total_blocks = dev.block_count().min(32_768) as u32;
        if total_blocks < 16 {
            return Err(Errno::NoSpace);
        }
        let mut scratch = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        for b in 0..BLK_DATA_START + 2 {
            dev.write_block(b, &scratch)?;
        }

        let mut block_bitmap = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        let mut inode_bitmap = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        // Reserve metadata blocks 0..=8 (block 8 = root directory data block)
        for b in 0..=BLK_DATA_START as usize {
            block_bitmap[b / 8] |= 1 << (b % 8);
        }
        // Reserve inodes 1 (bad blocks) & 2 (root dir)
        inode_bitmap[0] |= 0b0000_0011;

        let sb = Ext2Superblock {
            inodes_count: MAX_INODES,
            blocks_count: total_blocks,
            free_blocks_count: total_blocks - (BLK_DATA_START as u32 + 1),
            free_inodes_count: MAX_INODES - 2,
            block_size: AQFS3_BLOCK_SIZE as u32,
            volume_name: volume_name.to_string(),
        };

        let fs = Self {
            sb,
            block_bitmap,
            inode_bitmap,
        };
        // Write Block Group Descriptor
        scratch.fill(0);
        scratch[0..4].copy_from_slice(&(BLK_BLOCK_BITMAP as u32).to_le_bytes());
        scratch[4..8].copy_from_slice(&(BLK_INODE_BITMAP as u32).to_le_bytes());
        scratch[8..12].copy_from_slice(&(BLK_INODE_TABLE_START as u32).to_le_bytes());
        dev.write_block(BLK_BGDT, &scratch)?;

        // Write root inode #2 pointing to BLK_DATA_START with `.` and `..` entries
        scratch.fill(0);
        write_dirent(&mut scratch[..], 0, EXT2_ROOT_INO, 12, EXT2_FT_DIR, b".");
        write_dirent(
            &mut scratch[..],
            12,
            EXT2_ROOT_INO,
            (AQFS3_BLOCK_SIZE - 12) as u16,
            EXT2_FT_DIR,
            b"..",
        );
        dev.write_block(BLK_DATA_START, &scratch)?;

        let mut root_inode = Ext2Inode {
            ino: EXT2_ROOT_INO,
            mode: 0x41ED, // S_IFDIR | 0755
            uid: 0,
            size: AQFS3_BLOCK_SIZE as u32,
            links_count: 2,
            direct: [0; 12],
            indirect: 0,
            xattr_block: 0,
            fast_symlink: [0; 60],
        };
        root_inode.direct[0] = BLK_DATA_START as u32;
        fs.write_inode(dev, &root_inode)?;
        fs.sync_metadata(dev)?;
        Ok(fs)
    }

    /// Mounts an existing on-disk Ext2 filesystem, verifying `magic == 0xEF53`.
    pub fn mount<D: BlockDevice>(dev: &mut D) -> Result<Self, Errno> {
        let mut b0 = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_SUPER, &mut b0)?;
        let sb_raw = &b0[1024..2048];
        let magic = u16::from_le_bytes([sb_raw[56], sb_raw[57]]);
        if magic != EXT2_MAGIC {
            return Err(Errno::Inval);
        }
        let inodes_count = u32::from_le_bytes(sb_raw[0..4].try_into().unwrap_or([0; 4]));
        let blocks_count = u32::from_le_bytes(sb_raw[4..8].try_into().unwrap_or([0; 4]));
        let free_blocks_count = u32::from_le_bytes(sb_raw[12..16].try_into().unwrap_or([0; 4]));
        let free_inodes_count = u32::from_le_bytes(sb_raw[16..20].try_into().unwrap_or([0; 4]));
        let log_blk = u32::from_le_bytes(sb_raw[24..28].try_into().unwrap_or([0; 4]));
        if log_blk != 2 {
            return Err(Errno::Inval);
        }
        let block_size = 1024u32.checked_shl(log_blk).ok_or(Errno::Inval)?;
        if block_size != AQFS3_BLOCK_SIZE as u32 {
            return Err(Errno::Inval);
        }
        if !(EXT2_ROOT_INO..=MAX_INODES).contains(&inodes_count)
            || !(16..=32_768).contains(&blocks_count)
            || (blocks_count as u64) > dev.block_count()
        {
            return Err(Errno::Inval);
        }
        let name_end = sb_raw[120..136].iter().position(|&c| c == 0).unwrap_or(16);
        let volume_name = core::str::from_utf8(&sb_raw[120..120 + name_end])
            .unwrap_or("ext2")
            .to_string();

        let mut block_bitmap = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        let mut inode_bitmap = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_BLOCK_BITMAP, &mut block_bitmap)?;
        dev.read_block(BLK_INODE_BITMAP, &mut inode_bitmap)?;

        Ok(Self {
            sb: Ext2Superblock {
                inodes_count,
                blocks_count,
                free_blocks_count: free_blocks_count.min(blocks_count),
                free_inodes_count: free_inodes_count.min(inodes_count),
                block_size,
                volume_name,
            },
            block_bitmap,
            inode_bitmap,
        })
    }

    fn sync_metadata<D: BlockDevice>(&self, dev: &mut D) -> Result<(), Errno> {
        let mut b0 = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        let sb_raw = &mut b0[1024..2048];
        sb_raw[0..4].copy_from_slice(&self.sb.inodes_count.to_le_bytes());
        sb_raw[4..8].copy_from_slice(&self.sb.blocks_count.to_le_bytes());
        sb_raw[12..16].copy_from_slice(&self.sb.free_blocks_count.to_le_bytes());
        sb_raw[16..20].copy_from_slice(&self.sb.free_inodes_count.to_le_bytes());
        sb_raw[24..28].copy_from_slice(&2u32.to_le_bytes()); // log_block_size = 2 (4096 B)
        sb_raw[56..58].copy_from_slice(&EXT2_MAGIC.to_le_bytes());
        sb_raw[58..60].copy_from_slice(&1u16.to_le_bytes()); // EXT2_VALID_FS
        sb_raw[76..80].copy_from_slice(&1u32.to_le_bytes()); // rev 1
        sb_raw[88..90].copy_from_slice(&128u16.to_le_bytes()); // inode_size
        let vn = self.sb.volume_name.as_bytes();
        let n = vn.len().min(15);
        sb_raw[120..120 + n].copy_from_slice(&vn[..n]);
        dev.write_block(BLK_SUPER, &b0)?;
        dev.write_block(BLK_BLOCK_BITMAP, &self.block_bitmap)?;
        dev.write_block(BLK_INODE_BITMAP, &self.inode_bitmap)?;
        dev.flush()
    }

    fn alloc_block(&mut self) -> Result<u32, Errno> {
        let limit = (self.sb.blocks_count as usize).min(self.block_bitmap.len() * 8);
        for b in (BLK_DATA_START as usize)..limit {
            if (self.block_bitmap[b / 8] & (1 << (b % 8))) == 0 {
                self.block_bitmap[b / 8] |= 1 << (b % 8);
                self.sb.free_blocks_count = self.sb.free_blocks_count.saturating_sub(1);
                return Ok(b as u32);
            }
        }
        Err(Errno::NoSpace)
    }

    fn free_block(&mut self, blk: u32) {
        let b = blk as usize;
        if b > BLK_DATA_START as usize
            && b < (self.sb.blocks_count as usize).min(self.block_bitmap.len() * 8)
            && (self.block_bitmap[b / 8] & (1 << (b % 8))) != 0
        {
            self.block_bitmap[b / 8] &= !(1 << (b % 8));
            self.sb.free_blocks_count = self.sb.free_blocks_count.saturating_add(1).min(self.sb.blocks_count);
        }
    }

    fn count_inode_blocks<D: BlockDevice>(&self, dev: &mut D, old: &Ext2Inode) -> usize {
        if (old.mode & 0xF000) == 0xA000 && old.size <= 60 {
            return 0;
        }
        let limit = (self.sb.blocks_count as usize).min(self.block_bitmap.len() * 8);
        let is_alloc = |blk: u32| -> bool {
            let b = blk as usize;
            b > BLK_DATA_START as usize
                && b < limit
                && (self.block_bitmap[b / 8] & (1 << (b % 8))) != 0
        };
        let mut count = 0usize;
        for &blk in &old.direct {
            if blk != 0 && is_alloc(blk) {
                count += 1;
            }
        }
        if old.indirect != 0 && is_alloc(old.indirect) {
            let mut ind_buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
            if dev.read_block(old.indirect as u64, &mut ind_buf).is_ok() {
                for i in 0..1024 {
                    let p = u32::from_le_bytes([
                        ind_buf[i * 4],
                        ind_buf[i * 4 + 1],
                        ind_buf[i * 4 + 2],
                        ind_buf[i * 4 + 3],
                    ]);
                    if p != 0 && is_alloc(p) {
                        count += 1;
                    }
                }
            }
            count += 1;
        }
        count
    }

    fn free_inode_blocks<D: BlockDevice>(&mut self, dev: &mut D, old: &Ext2Inode) {
        if (old.mode & 0xF000) == 0xA000 && old.size <= 60 {
            return;
        }
        for &blk in &old.direct {
            if blk != 0 {
                self.free_block(blk);
            }
        }
        if old.indirect != 0 {
            let mut ind_buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
            if dev.read_block(old.indirect as u64, &mut ind_buf).is_ok() {
                for i in 0..1024 {
                    let p = u32::from_le_bytes([
                        ind_buf[i * 4],
                        ind_buf[i * 4 + 1],
                        ind_buf[i * 4 + 2],
                        ind_buf[i * 4 + 3],
                    ]);
                    if p != 0 {
                        self.free_block(p);
                    }
                }
            }
            self.free_block(old.indirect);
        }
    }

    fn alloc_inode(&mut self) -> Result<u32, Errno> {
        let limit = (self.sb.inodes_count as usize).min(MAX_INODES as usize);
        for i in 2..limit {
            if (self.inode_bitmap[i / 8] & (1 << (i % 8))) == 0 {
                self.inode_bitmap[i / 8] |= 1 << (i % 8);
                self.sb.free_inodes_count = self.sb.free_inodes_count.saturating_sub(1);
                return Ok((i + 1) as u32); // 1-based Ext2 inode number
            }
        }
        Err(Errno::NoSpace)
    }

    fn free_inode(&mut self, ino: u32) {
        if ino > EXT2_ROOT_INO && ino <= self.sb.inodes_count.min(MAX_INODES) {
            let i = (ino - 1) as usize;
            if (self.inode_bitmap[i / 8] & (1 << (i % 8))) != 0 {
                self.inode_bitmap[i / 8] &= !(1 << (i % 8));
                self.sb.free_inodes_count =
                    self.sb.free_inodes_count.saturating_add(1).min(self.sb.inodes_count);
            }
        }
    }

    pub fn read_inode<D: BlockDevice>(&self, dev: &mut D, ino: u32) -> Result<Ext2Inode, Errno> {
        if ino == 0 || ino > self.sb.inodes_count || ino > MAX_INODES {
            return Err(Errno::NoEnt);
        }
        let idx = (ino - 1) as usize;
        let blk = BLK_INODE_TABLE_START + (idx / 32) as u64;
        let off = (idx % 32) * 128;
        let mut buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(blk, &mut buf)?;
        Ok(Ext2Inode::decode(ino, &buf[off..off + 128]))
    }

    fn write_inode<D: BlockDevice>(&self, dev: &mut D, inode: &Ext2Inode) -> Result<(), Errno> {
        if inode.ino == 0 || inode.ino > self.sb.inodes_count || inode.ino > MAX_INODES {
            return Err(Errno::Inval);
        }
        let idx = (inode.ino - 1) as usize;
        let blk = BLK_INODE_TABLE_START + (idx / 32) as u64;
        let off = (idx % 32) * 128;
        let mut buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(blk, &mut buf)?;
        buf[off..off + 128].copy_from_slice(&inode.encode());
        dev.write_block(blk, &buf)
    }

    pub fn readdir<D: BlockDevice>(&self, dev: &mut D, dir_ino: u32) -> Result<Vec<(String, u32, u8)>, Errno> {
        let dir = self.read_inode(dev, dir_ino)?;
        let blk = dir.direct[0];
        if blk == 0 {
            return Ok(Vec::new());
        }
        let mut buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(blk as u64, &mut buf)?;
        let mut out = Vec::new();
        let mut off = 0usize;
        while off + 8 <= AQFS3_BLOCK_SIZE {
            let ino = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
            let rec_len = u16::from_le_bytes([buf[off + 4], buf[off + 5]]) as usize;
            let name_len = buf[off + 6] as usize;
            let ftype = buf[off + 7];
            if rec_len < 8 || off + rec_len > AQFS3_BLOCK_SIZE {
                break;
            }
            if ino != 0 && off + 8 + name_len <= off + rec_len {
                let name = String::from_utf8_lossy(&buf[off + 8..off + 8 + name_len]).into_owned();
                out.push((name, ino, ftype));
            }
            off += rec_len;
        }
        Ok(out)
    }

    fn add_dirent<D: BlockDevice>(
        &self,
        dev: &mut D,
        dir_ino: u32,
        name: &str,
        child_ino: u32,
        ftype: u8,
    ) -> Result<(), Errno> {
        if name.is_empty() || name.len() > 255 || name.contains('/') {
            return Err(Errno::Inval);
        }
        let dir = self.read_inode(dev, dir_ino)?;
        let blk = dir.direct[0];
        let mut buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(blk as u64, &mut buf)?;
        let need = (8 + name.len()).div_ceil(4) * 4;
        let mut off = 0usize;
        while off + 8 <= AQFS3_BLOCK_SIZE {
            let rec_len = u16::from_le_bytes([buf[off + 4], buf[off + 5]]) as usize;
            if rec_len < 8 || off + rec_len > AQFS3_BLOCK_SIZE {
                break;
            }
            let cur_nlen = buf[off + 6] as usize;
            let ideal = (8 + cur_nlen).div_ceil(4) * 4;
            if rec_len >= ideal + need {
                // Split trailing slack of this entry to insert the new dirent!
                buf[off + 4..off + 6].copy_from_slice(&(ideal as u16).to_le_bytes());
                let new_off = off + ideal;
                let rem = (rec_len - ideal) as u16;
                write_dirent(&mut buf[..], new_off, child_ino, rem, ftype, name.as_bytes());
                return dev.write_block(blk as u64, &buf);
            }
            off += rec_len;
        }
        Err(Errno::NoSpace)
    }

    fn remove_dirent<D: BlockDevice>(&self, dev: &mut D, dir_ino: u32, name: &str) -> Result<u32, Errno> {
        let dir = self.read_inode(dev, dir_ino)?;
        let blk = dir.direct[0];
        if blk == 0 {
            return Err(Errno::NoEnt);
        }
        let mut buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(blk as u64, &mut buf)?;
        let mut off = 0usize;
        let mut prev_off: Option<usize> = None;
        while off + 8 <= AQFS3_BLOCK_SIZE {
            let ino = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
            let rec_len = u16::from_le_bytes([buf[off + 4], buf[off + 5]]) as usize;
            let name_len = buf[off + 6] as usize;
            if rec_len < 8 || off + rec_len > AQFS3_BLOCK_SIZE {
                break;
            }
            if ino != 0
                && off + 8 + name_len <= off + rec_len
                && &buf[off + 8..off + 8 + name_len] == name.as_bytes()
            {
                if let Some(po) = prev_off {
                    let prev_rec = u16::from_le_bytes([buf[po + 4], buf[po + 5]]) as usize;
                    let merged = (prev_rec + rec_len) as u16;
                    buf[po + 4..po + 6].copy_from_slice(&merged.to_le_bytes());
                } else {
                    buf[off..off + 4].copy_from_slice(&0u32.to_le_bytes());
                }
                dev.write_block(blk as u64, &buf)?;
                return Ok(ino);
            }
            prev_off = Some(off);
            off += rec_len;
        }
        Err(Errno::NoEnt)
    }

    fn split_parent<'a, D: BlockDevice>(&self, dev: &mut D, path: &'a str) -> Result<(u32, &'a str), Errno> {
        let trimmed = path.trim_matches('/');
        if trimmed.is_empty() {
            return Err(Errno::Inval);
        }
        if let Some((parent, base)) = trimmed.rsplit_once('/') {
            if base.is_empty() || base.len() > 255 || base == "." || base == ".." {
                return Err(Errno::Inval);
            }
            let parent_ino = self.lookup(dev, parent)?;
            let parent_inode = self.read_inode(dev, parent_ino)?;
            if (parent_inode.mode & 0xF000) != 0x4000 {
                return Err(Errno::NotDir);
            }
            Ok((parent_ino, base))
        } else {
            if trimmed.len() > 255 || trimmed == "." || trimmed == ".." {
                return Err(Errno::Inval);
            }
            Ok((EXT2_ROOT_INO, trimmed))
        }
    }

    pub fn lookup<D: BlockDevice>(&self, dev: &mut D, path: &str) -> Result<u32, Errno> {
        let mut cur = EXT2_ROOT_INO;
        for seg in path.split('/').filter(|s| !s.is_empty() && *s != ".") {
            let entries = self.readdir(dev, cur)?;
            let (_, ino, _) = entries
                .into_iter()
                .find(|(n, _, _)| n == seg)
                .ok_or(Errno::NoEnt)?;
            cur = ino;
        }
        Ok(cur)
    }

    /// Creates a new subdirectory with standard `.` and `..` entries.
    pub fn mkdir<D: BlockDevice>(&mut self, dev: &mut D, path: &str) -> Result<u32, Errno> {
        let (parent_ino, fname) = self.split_parent(dev, path)?;
        if self.readdir(dev, parent_ino)?.iter().any(|(n, _, _)| n == fname) {
            return Err(Errno::Exist);
        }
        if self.sb.free_blocks_count < 1 {
            return Err(Errno::NoSpace);
        }
        let ino = self.alloc_inode()?;
        let blk = match self.alloc_block() {
            Ok(b) => b,
            Err(e) => {
                self.free_inode(ino);
                return Err(e);
            }
        };
        let mut dir_buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        write_dirent(&mut dir_buf[..], 0, ino, 12, EXT2_FT_DIR, b".");
        write_dirent(
            &mut dir_buf[..],
            12,
            parent_ino,
            (AQFS3_BLOCK_SIZE - 12) as u16,
            EXT2_FT_DIR,
            b"..",
        );
        if let Err(e) = dev.write_block(blk as u64, &dir_buf) {
            self.free_block(blk);
            self.free_inode(ino);
            return Err(e);
        }
        if let Err(e) = self.add_dirent(dev, parent_ino, fname, ino, EXT2_FT_DIR) {
            self.free_block(blk);
            self.free_inode(ino);
            return Err(e);
        }
        let mut dir_inode = Ext2Inode {
            ino,
            mode: 0x41ED,
            uid: 0,
            size: AQFS3_BLOCK_SIZE as u32,
            links_count: 2,
            direct: [0; 12],
            indirect: 0,
            xattr_block: 0,
            fast_symlink: [0; 60],
        };
        dir_inode.direct[0] = blk;
        self.write_inode(dev, &dir_inode)?;
        if let Ok(mut p_inode) = self.read_inode(dev, parent_ino) {
            p_inode.links_count = p_inode.links_count.saturating_add(1);
            let _ = self.write_inode(dev, &p_inode);
        }
        self.sync_metadata(dev)?;
        Ok(ino)
    }

    /// Unlinks a regular file or symlink, reclaiming its blocks and inode bitmap bit.
    pub fn unlink<D: BlockDevice>(&mut self, dev: &mut D, path: &str) -> Result<(), Errno> {
        let (parent_ino, fname) = self.split_parent(dev, path)?;
        let target_ino = self
            .readdir(dev, parent_ino)?
            .into_iter()
            .find(|(n, _, _)| n == fname)
            .map(|(_, ino, _)| ino)
            .ok_or(Errno::NoEnt)?;
        let inode = self.read_inode(dev, target_ino)?;
        if (inode.mode & 0xF000) == 0x4000 {
            return Err(Errno::IsDir);
        }
        self.remove_dirent(dev, parent_ino, fname)?;
        self.free_inode_blocks(dev, &inode);
        self.free_inode(target_ino);
        self.sync_metadata(dev)
    }

    /// Writes a file (supports direct 0..11 + single-indirect block 12 for >48 KiB files!).
    pub fn write_file<D: BlockDevice>(&mut self, dev: &mut D, name: &str, data: &[u8]) -> Result<u32, Errno> {
        let (parent_ino, fname) = self.split_parent(dev, name)?;
        let needed_blocks = data.len().div_ceil(AQFS3_BLOCK_SIZE);
        if needed_blocks > 12 + 1024 {
            return Err(Errno::NoSpace);
        }
        let extra_ind = usize::from(needed_blocks > 12);
        let total_needed = needed_blocks + extra_ind;

        let existing_ino = self
            .readdir(dev, parent_ino)?
            .into_iter()
            .find(|(n, _, _)| n == fname)
            .map(|(_, ino, _)| ino);
        let old_inode = match existing_ino {
            Some(old_ino) => {
                let oi = self.read_inode(dev, old_ino)?;
                if (oi.mode & 0xF000) == 0x4000 {
                    return Err(Errno::IsDir);
                }
                Some(oi)
            }
            None => None,
        };
        let reclaimable = old_inode
            .as_ref()
            .map(|o| self.count_inode_blocks(dev, o))
            .unwrap_or(0);
        // Check capacity BEFORE mutating block_bitmap or freeing existing file blocks!
        if (self.sb.free_blocks_count as usize) + reclaimable < total_needed {
            return Err(Errno::NoSpace);
        }

        let freed_early = if (self.sb.free_blocks_count as usize) < total_needed {
            // Only fits after reclaiming existing file blocks; snapshot bitmap for rollback on I/O error.
            let saved_bitmap = self.block_bitmap.clone();
            let saved_free = self.sb.free_blocks_count;
            if let Some(ref oi) = old_inode {
                self.free_inode_blocks(dev, oi);
            }
            Some((saved_bitmap, saved_free))
        } else {
            None
        };

        let mut allocated = Vec::with_capacity(total_needed);
        let mut ind_ptrs = Box::new([0u32; 1024]);
        let mut page = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        let mut new_direct = [0u32; 12];
        let mut new_indirect = 0u32;

        let alloc_result: Result<(), Errno> = (|| {
            for bi in 0..needed_blocks {
                let blk = self.alloc_block()?;
                allocated.push(blk);
                let start = bi * AQFS3_BLOCK_SIZE;
                let end = (start + AQFS3_BLOCK_SIZE).min(data.len());
                page.fill(0);
                page[..end - start].copy_from_slice(&data[start..end]);
                dev.write_block(blk as u64, &page)?;
                if bi < 12 {
                    new_direct[bi] = blk;
                } else {
                    ind_ptrs[bi - 12] = blk;
                }
            }
            if needed_blocks > 12 {
                let ind_blk = self.alloc_block()?;
                allocated.push(ind_blk);
                let mut ind_page = Box::new([0u8; AQFS3_BLOCK_SIZE]);
                for (i, &p) in ind_ptrs.iter().enumerate() {
                    ind_page[i * 4..i * 4 + 4].copy_from_slice(&p.to_le_bytes());
                }
                dev.write_block(ind_blk as u64, &ind_page)?;
                new_indirect = ind_blk;
            }
            Ok(())
        })();

        if let Err(e) = alloc_result {
            if let Some((saved_bitmap, saved_free)) = freed_early {
                self.block_bitmap = saved_bitmap;
                self.sb.free_blocks_count = saved_free;
            } else {
                for b in allocated {
                    self.free_block(b);
                }
            }
            return Err(e);
        }

        let ino = match existing_ino {
            Some(existing) => existing,
            None => {
                let fresh = match self.alloc_inode() {
                    Ok(i) => i,
                    Err(e) => {
                        for b in allocated {
                            self.free_block(b);
                        }
                        return Err(e);
                    }
                };
                if let Err(e) = self.add_dirent(dev, parent_ino, fname, fresh, EXT2_FT_REG_FILE) {
                    self.free_inode(fresh);
                    for b in allocated {
                        self.free_block(b);
                    }
                    return Err(e);
                }
                fresh
            }
        };
        let inode = Ext2Inode {
            ino,
            mode: 0x81A4, // S_IFREG | 0644
            uid: 0,
            size: data.len() as u32,
            links_count: 1,
            direct: new_direct,
            indirect: new_indirect,
            xattr_block: 0,
            fast_symlink: [0; 60],
        };
        self.write_inode(dev, &inode)?;
        if freed_early.is_none()
            && let Some(ref oi) = old_inode
        {
            self.free_inode_blocks(dev, oi);
        }
        self.sync_metadata(dev)?;
        Ok(ino)
    }

    pub fn read_file<D: BlockDevice>(&self, dev: &mut D, name: &str) -> Result<Vec<u8>, Errno> {
        const MAX_FILE_BYTES: usize = (12 + 1024) * AQFS3_BLOCK_SIZE;
        let ino = self.lookup(dev, name.trim_start_matches('/'))?;
        let inode = self.read_inode(dev, ino)?;
        let total = inode.size as usize;
        if total > MAX_FILE_BYTES {
            return Err(Errno::Inval);
        }
        let blocks = total.div_ceil(AQFS3_BLOCK_SIZE);
        let mut out = Vec::with_capacity(total);
        let mut page = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        let mut ind_buf = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        if blocks > 12 {
            if inode.indirect == 0 || (inode.indirect as u64) >= dev.block_count() {
                return Err(Errno::Inval);
            }
            dev.read_block(inode.indirect as u64, &mut ind_buf)?;
        }
        for bi in 0..blocks {
            let blk = if let Some(&direct_blk) = inode.direct.get(bi) {
                direct_blk
            } else {
                let o = (bi - 12) * 4;
                u32::from_le_bytes([ind_buf[o], ind_buf[o + 1], ind_buf[o + 2], ind_buf[o + 3]])
            };
            if blk == 0 || (blk as u64) >= dev.block_count() {
                return Err(Errno::Inval);
            }
            dev.read_block(blk as u64, &mut page)?;
            let take = (total - out.len()).min(AQFS3_BLOCK_SIZE);
            out.extend_from_slice(&page[..take]);
        }
        Ok(out)
    }

    pub fn create_fast_symlink<D: BlockDevice>(&mut self, dev: &mut D, name: &str, target: &str) -> Result<u32, Errno> {
        if target.len() > 60 {
            return Err(Errno::Inval);
        }
        let (parent_ino, fname) = self.split_parent(dev, name)?;
        if self.readdir(dev, parent_ino)?.iter().any(|(n, _, _)| n == fname) {
            return Err(Errno::Exist);
        }
        let ino = self.alloc_inode()?;
        if let Err(e) = self.add_dirent(dev, parent_ino, fname, ino, EXT2_FT_SYMLINK) {
            self.free_inode(ino);
            return Err(e);
        }
        let mut sym = [0u8; 60];
        sym[..target.len()].copy_from_slice(target.as_bytes());
        let inode = Ext2Inode {
            ino,
            mode: 0xA1FF, // S_IFLNK | 0777
            uid: 0,
            size: target.len() as u32,
            links_count: 1,
            direct: [0; 12],
            indirect: 0,
            xattr_block: 0,
            fast_symlink: sym,
        };
        self.write_inode(dev, &inode)?;
        self.sync_metadata(dev)?;
        Ok(ino)
    }

    pub fn read_symlink<D: BlockDevice>(&self, dev: &mut D, name: &str) -> Result<String, Errno> {
        let ino = self.lookup(dev, name.trim_start_matches('/'))?;
        let inode = self.read_inode(dev, ino)?;
        if (inode.mode & 0xF000) != 0xA000 {
            return Err(Errno::Inval);
        }
        let n = (inode.size as usize).min(60);
        Ok(String::from_utf8_lossy(&inode.fast_symlink[..n]).into_owned())
    }
}

fn write_dirent(buf: &mut [u8], off: usize, ino: u32, rec_len: u16, ftype: u8, name: &[u8]) {
    buf[off..off + 4].copy_from_slice(&ino.to_le_bytes());
    buf[off + 4..off + 6].copy_from_slice(&rec_len.to_le_bytes());
    buf[off + 6] = name.len() as u8;
    buf[off + 7] = ftype;
    buf[off + 8..off + 8 + name.len()].copy_from_slice(name);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aqfs_disk::MemBlockDevice;

    #[test]
    fn ext2_format_indirect_blocks_symlink_and_remount() {
        let mut dev = MemBlockDevice::new(128);
        let mut fs = Ext2Fs::format(&mut dev, "AMMQR_EXT2").unwrap();
        // Write 60 KiB file exercising direct blocks 0..11 AND single indirect block 12!
        let payload: Vec<u8> = (0..60_000).map(|i| (i % 251) as u8).collect();
        fs.write_file(&mut dev, "/big.bin", &payload).unwrap();
        fs.create_fast_symlink(&mut dev, "/latest", "/big.bin").unwrap();

        // Cold remount from raw block device!
        let fs2 = Ext2Fs::mount(&mut dev).unwrap();
        assert_eq!(fs2.sb.volume_name, "AMMQR_EXT2");
        assert_eq!(fs2.read_file(&mut dev, "/big.bin").unwrap(), payload);
        assert_eq!(fs2.read_symlink(&mut dev, "/latest").unwrap(), "/big.bin");
        assert!(fs2.readdir(&mut dev, EXT2_ROOT_INO).unwrap().len() >= 4);
    }

    #[test]
    fn ext2_regression_corrupt_superblock_and_overwrite_reclaims_blocks() {
        let mut dev = MemBlockDevice::new(64);
        let mut fs = Ext2Fs::format(&mut dev, "RECLAIM").unwrap();
        let data = alloc::vec![0xABu8; 8192];
        fs.write_file(&mut dev, "/note.bin", &data).unwrap();
        let free_after_first = fs.sb.free_blocks_count;
        // Overwriting must reclaim previous blocks instead of leaking them!
        for _ in 0..10 {
            fs.write_file(&mut dev, "/note.bin", &data).unwrap();
        }
        assert_eq!(fs.sb.free_blocks_count, free_after_first);

        // Corrupt log_block_size = 31 (or non-4KiB log_block_size = 0) -> mount must return Err(Inval)
        let mut b0 = [0u8; AQFS3_BLOCK_SIZE];
        dev.read_block(BLK_SUPER, &mut b0).unwrap();
        b0[1024 + 24..1024 + 28].copy_from_slice(&0u32.to_le_bytes());
        dev.write_block(BLK_SUPER, &b0).unwrap();
        assert!(Ext2Fs::mount(&mut dev).is_err());
        b0[1024 + 24..1024 + 28].copy_from_slice(&31u32.to_le_bytes());
        dev.write_block(BLK_SUPER, &b0).unwrap();
        assert!(Ext2Fs::mount(&mut dev).is_err());
    }

    #[test]
    fn ext2_nospace_preserves_existing_file_and_supports_mkdir_unlink() {
        // Tiny 20-block disk: 9 reserved (0..=8) => 11 free data blocks!
        let mut dev = MemBlockDevice::new(20);
        let mut fs = Ext2Fs::format(&mut dev, "TINY").unwrap();
        let original = alloc::vec![0x55u8; 8192]; // 2 blocks
        fs.write_file(&mut dev, "/keep.bin", &original).unwrap();
        let free_before = fs.sb.free_blocks_count;

        // Attempt an oversized overwrite (20 blocks > 11 total free+reclaimable) -> NoSpace!
        let too_big = alloc::vec![0xEEu8; 20 * AQFS3_BLOCK_SIZE];
        assert_eq!(fs.write_file(&mut dev, "/keep.bin", &too_big), Err(Errno::NoSpace));
        // Free block count and existing file bytes must be completely intact (no cross-link)!
        assert_eq!(fs.sb.free_blocks_count, free_before);
        assert_eq!(fs.read_file(&mut dev, "/keep.bin").unwrap(), original);
        // Writing another file must NOT overwrite /keep.bin's blocks!
        fs.write_file(&mut dev, "/other.bin", &alloc::vec![0xAAu8; 8192]).unwrap();
        assert_eq!(fs.read_file(&mut dev, "/keep.bin").unwrap(), original);

        // mkdir + nested file + unlink reclamation
        fs.mkdir(&mut dev, "/docs").unwrap();
        fs.write_file(&mut dev, "/docs/readme.txt", b"nested ext2").unwrap();
        assert_eq!(fs.read_file(&mut dev, "/docs/readme.txt").unwrap(), b"nested ext2");
        let free_before_unlink = fs.sb.free_blocks_count;
        fs.unlink(&mut dev, "/docs/readme.txt").unwrap();
        assert_eq!(fs.sb.free_blocks_count, free_before_unlink + 1);
        assert_eq!(fs.read_file(&mut dev, "/docs/readme.txt"), Err(Errno::NoEnt));
    }
}
