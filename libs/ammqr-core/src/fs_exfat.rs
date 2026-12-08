// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Native Read-Write **`exFAT`** Filesystem Driver (`EXFAT   `, Feature `#28`, `#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Operates directly over any `aqfs_disk::BlockDevice` (4 KiB clusters):
//! - Valid exFAT Volume Boot Record (`EXFAT   ` OEM signature + `0x55AA`)
//! - FAT Cluster Chain table (`0xFFFF_FFFF` EOC)
//! - Allocation Bitmap cluster + Case-insensitive Up-case Table
//! - Standard 32-byte Directory Entry Sets (`0x85` File, `0xC0` Stream Extension, `0xC1` UTF-16LE FileName)

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::aqfs_disk::{AQFS3_BLOCK_SIZE, BlockDevice};

const BLK_VBR: u64 = 0;
const BLK_FAT: u64 = 1;
const BLK_BITMAP: u64 = 2; // Cluster 2: Allocation Bitmap
const BLK_UPCASE: u64 = 3; // Cluster 3: Up-case Table
const BLK_ROOT_DIR: u64 = 4; // Cluster 4: Root Directory
const CLUSTER_FIRST_DATA: u32 = 5;
const EXFAT_EOC: u32 = 0xFFFF_FFFF;

#[derive(Clone, Debug)]
pub struct ExFatEntryInfo {
    pub name: String,
    pub first_cluster: u32,
    pub size: u64,
    pub is_dir: bool,
}

/// Real on-disk Read-Write exFAT Filesystem over a `BlockDevice`.
pub struct ExFatFs {
    pub cluster_count: u32,
    fat: Box<[u32; 1024]>,
    bitmap: Box<[u8; AQFS3_BLOCK_SIZE]>,
}

impl ExFatFs {
    /// Formats a valid exFAT volume with VBR (`EXFAT   `), FAT, Allocation Bitmap & Up-case Table.
    pub fn format<D: BlockDevice>(dev: &mut D) -> Result<Self, Errno> {
        let cluster_count = dev.block_count().min(1024) as u32;
        if cluster_count < 16 {
            return Err(Errno::NoSpace);
        }
        let mut scratch = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        scratch[0..3].copy_from_slice(&[0xEB, 0x76, 0x90]);
        scratch[3..11].copy_from_slice(b"EXFAT   ");
        scratch[72..80].copy_from_slice(&(cluster_count as u64 * 8).to_le_bytes()); // volume length in 512B sectors
        scratch[80..84].copy_from_slice(&8u32.to_le_bytes()); // FatOffset (sectors)
        scratch[84..88].copy_from_slice(&8u32.to_le_bytes()); // FatLength
        scratch[88..92].copy_from_slice(&16u32.to_le_bytes()); // ClusterHeapOffset
        scratch[92..96].copy_from_slice(&cluster_count.to_le_bytes());
        scratch[96..100].copy_from_slice(&4u32.to_le_bytes()); // FirstClusterOfRootDirectory = 4
        scratch[108] = 9; // BytesPerSectorShift = 512
        scratch[109] = 3; // SectorsPerClusterShift = 8 (4096 B cluster)
        scratch[110] = 1; // NumberOfFats
        scratch[510] = 0x55;
        scratch[511] = 0xAA;
        dev.write_block(BLK_VBR, &scratch)?;

        let mut fat = Box::new([0u32; 1024]);
        fat[0] = 0xFFFF_FFF8;
        fat[1] = EXFAT_EOC;
        fat[2] = EXFAT_EOC; // Bitmap
        fat[3] = EXFAT_EOC; // Upcase
        fat[4] = EXFAT_EOC; // Root dir

        let mut bitmap = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        // Mark clusters 2, 3, 4 allocated (bit 0 = cluster 2)
        bitmap[0] = 0b0000_0111;

        // Build standard ASCII/Latin Up-case Table in Cluster 3
        scratch.fill(0);
        for cp in 0u16..128 {
            let up = if (b'a' as u16..=b'z' as u16).contains(&cp) { cp - 32 } else { cp };
            let o = (cp as usize) * 2;
            scratch[o..o + 2].copy_from_slice(&up.to_le_bytes());
        }
        dev.write_block(BLK_UPCASE, &scratch)?;

        // Seed Root Directory with Volume Label (0x83), Allocation Bitmap (0x81), Up-case (0x82)
        scratch.fill(0);
        scratch[0] = 0x81; // Allocation Bitmap entry
        scratch[20..24].copy_from_slice(&2u32.to_le_bytes());
        scratch[24..32].copy_from_slice(&(AQFS3_BLOCK_SIZE as u64).to_le_bytes());
        scratch[32] = 0x82; // Up-case Table entry
        scratch[52..56].copy_from_slice(&3u32.to_le_bytes());
        scratch[56..64].copy_from_slice(&(AQFS3_BLOCK_SIZE as u64).to_le_bytes());
        dev.write_block(BLK_ROOT_DIR, &scratch)?;

        let fs = Self {
            cluster_count,
            fat,
            bitmap,
        };
        fs.sync_tables(dev)?;
        Ok(fs)
    }

    pub fn mount<D: BlockDevice>(dev: &mut D) -> Result<Self, Errno> {
        let mut scratch = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_VBR, &mut scratch)?;
        if &scratch[3..11] != b"EXFAT   " || scratch[510] != 0x55 || scratch[511] != 0xAA {
            return Err(Errno::Inval);
        }
        let cluster_count = u32::from_le_bytes(scratch[92..96].try_into().unwrap_or([0; 4]));
        if !(16..=1024).contains(&cluster_count) || (cluster_count as u64) > dev.block_count() {
            return Err(Errno::Inval);
        }
        dev.read_block(BLK_FAT, &mut scratch)?;
        let mut fat = Box::new([0u32; 1024]);
        for (i, slot) in fat.iter_mut().enumerate() {
            *slot = u32::from_le_bytes([
                scratch[i * 4],
                scratch[i * 4 + 1],
                scratch[i * 4 + 2],
                scratch[i * 4 + 3],
            ]);
        }
        let mut bitmap = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_BITMAP, &mut bitmap)?;
        Ok(Self {
            cluster_count,
            fat,
            bitmap,
        })
    }

    fn sync_tables<D: BlockDevice>(&self, dev: &mut D) -> Result<(), Errno> {
        let mut fat_raw = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        for (i, &v) in self.fat.iter().enumerate() {
            fat_raw[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        dev.write_block(BLK_FAT, &fat_raw)?;
        dev.write_block(BLK_BITMAP, &self.bitmap)?;
        dev.flush()
    }

    fn alloc_cluster(&mut self) -> Result<u32, Errno> {
        let limit = self.cluster_count.min(1024);
        for c in CLUSTER_FIRST_DATA..limit {
            let bit_idx = (c - 2) as usize;
            if (self.bitmap[bit_idx / 8] & (1 << (bit_idx % 8))) == 0 {
                self.bitmap[bit_idx / 8] |= 1 << (bit_idx % 8);
                self.fat[c as usize] = EXFAT_EOC;
                return Ok(c);
            }
        }
        Err(Errno::NoSpace)
    }

    fn free_cluster(&mut self, c: u32) {
        if c >= CLUSTER_FIRST_DATA && c < self.cluster_count.min(1024) {
            let bit_idx = (c - 2) as usize;
            self.bitmap[bit_idx / 8] &= !(1 << (bit_idx % 8));
            self.fat[c as usize] = 0;
        }
    }

    fn free_chain(&mut self, first: u32) {
        let mut cur = first;
        let mut steps = 0u32;
        while cur >= CLUSTER_FIRST_DATA && cur < self.cluster_count.min(1024) && steps < 1024 {
            let next = self.fat[cur as usize];
            self.free_cluster(cur);
            if next == EXFAT_EOC || next == 0 || next == cur {
                break;
            }
            cur = next;
            steps += 1;
        }
    }

    fn find_root_entry_slot(root: &[u8; AQFS3_BLOCK_SIZE], want: &str) -> Option<(usize, u32)> {
        let mut slot = 0usize;
        while slot < 128 {
            let etype = root[slot * 32];
            if etype == 0x00 {
                break;
            }
            if etype == 0x85 && slot + 2 < 128 {
                let sec_cnt = root[slot * 32 + 1] as usize;
                let o1 = (slot + 1) * 32;
                let name_len = root[o1 + 3] as usize;
                let first_cluster = u32::from_le_bytes(root[o1 + 20..o1 + 24].try_into().unwrap_or([0; 4]));
                let mut u16s = Vec::with_capacity(name_len);
                for k in 1..sec_cnt {
                    let on = (slot + 1 + k) * 32;
                    if on + 32 > AQFS3_BLOCK_SIZE || root[on] != 0xC1 {
                        break;
                    }
                    for ci in 0..15 {
                        if u16s.len() >= name_len {
                            break;
                        }
                        u16s.push(u16::from_le_bytes([root[on + 2 + ci * 2], root[on + 3 + ci * 2]]));
                    }
                }
                if String::from_utf16_lossy(&u16s).eq_ignore_ascii_case(want) {
                    return Some((slot, first_cluster));
                }
                slot += 1 + sec_cnt.max(1);
            } else {
                slot += 1;
            }
        }
        None
    }

    /// Writes a UTF-16LE named file into the root directory with full FAT chain allocation.
    pub fn write_file<D: BlockDevice>(&mut self, dev: &mut D, name: &str, data: &[u8]) -> Result<(), Errno> {
        let fname = name.trim_start_matches('/');
        let utf16: Vec<u16> = fname.encode_utf16().collect();
        if utf16.is_empty() || utf16.len() > 45 || fname.contains('/') {
            return Err(Errno::Inval);
        }
        let name_entries = utf16.len().div_ceil(15);
        let total_slots = 2 + name_entries;

        let mut root = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_ROOT_DIR, &mut root)?;
        let existing = Self::find_root_entry_slot(&root, fname);

        let n_clusters = data.len().div_ceil(AQFS3_BLOCK_SIZE).max(1);
        let mut chain = Vec::with_capacity(n_clusters);
        for _ in 0..n_clusters {
            match self.alloc_cluster() {
                Ok(c) => chain.push(c),
                Err(e) => {
                    for c in chain {
                        self.free_cluster(c);
                    }
                    return Err(e);
                }
            }
        }
        let mut page = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        for i in 0..chain.len() {
            let next = if i + 1 < chain.len() { chain[i + 1] } else { EXFAT_EOC };
            self.fat[chain[i] as usize] = next;
            page.fill(0);
            let s = i * AQFS3_BLOCK_SIZE;
            if s < data.len() {
                let e = (s + AQFS3_BLOCK_SIZE).min(data.len());
                page[..e - s].copy_from_slice(&data[s..e]);
            }
            if let Err(e) = dev.write_block(chain[i] as u64, &page) {
                for c in chain {
                    self.free_cluster(c);
                }
                return Err(e);
            }
        }

        // If file already exists (case-insensitive), update its Stream Extension in place,
        // recompute the exFAT Entry Set Checksum & reclaim old chain!
        if let Some((ex_slot, old_cluster)) = existing {
            let o0 = ex_slot * 32;
            let sec_cnt = root[o0 + 1] as usize;
            let o1 = (ex_slot + 1) * 32;
            root[o1 + 8..o1 + 16].copy_from_slice(&(data.len() as u64).to_le_bytes());
            root[o1 + 20..o1 + 24].copy_from_slice(&chain[0].to_le_bytes());
            root[o1 + 24..o1 + 32].copy_from_slice(&(data.len() as u64).to_le_bytes());
            let set_end = ((ex_slot + 1 + sec_cnt) * 32).min(AQFS3_BLOCK_SIZE);
            let csum = exfat_entry_set_checksum(&root[o0..set_end]);
            root[o0 + 2..o0 + 4].copy_from_slice(&csum.to_le_bytes());
            dev.write_block(BLK_ROOT_DIR, &root)?;
            self.free_chain(old_cluster);
            self.sync_tables(dev)?;
            return Ok(());
        }

        // Otherwise allocate directory entry set (0x85 File + 0xC0 Stream + N * 0xC1 FileName),
        // reusing deleted (bit 7 == 0) or unused (0x00) contiguous slots!
        let mut slot = 0usize;
        while slot + total_slots <= 128 {
            if (0..total_slots).all(|k| (root[(slot + k) * 32] & 0x80) == 0) {
                for k in 0..total_slots {
                    let s_off = (slot + k) * 32;
                    root[s_off..s_off + 32].fill(0);
                }
                let o0 = slot * 32;
                root[o0] = 0x85; // File entry
                root[o0 + 1] = (1 + name_entries) as u8;
                root[o0 + 4..o0 + 6].copy_from_slice(&0x0020u16.to_le_bytes()); // Archive attr

                let o1 = (slot + 1) * 32;
                root[o1] = 0xC0; // Stream Extension
                root[o1 + 1] = 0x01; // GeneralSecondaryFlags: AllocationPossible
                root[o1 + 3] = utf16.len() as u8;
                let nhash = exfat_name_hash(&utf16);
                root[o1 + 4..o1 + 6].copy_from_slice(&nhash.to_le_bytes());
                root[o1 + 8..o1 + 16].copy_from_slice(&(data.len() as u64).to_le_bytes());
                root[o1 + 20..o1 + 24].copy_from_slice(&chain[0].to_le_bytes());
                root[o1 + 24..o1 + 32].copy_from_slice(&(data.len() as u64).to_le_bytes());

                for (ni, chunk) in utf16.chunks(15).enumerate() {
                    let on = (slot + 2 + ni) * 32;
                    root[on] = 0xC1; // File Name entry
                    for (ci, &u) in chunk.iter().enumerate() {
                        root[on + 2 + ci * 2..on + 4 + ci * 2].copy_from_slice(&u.to_le_bytes());
                    }
                }
                let set_end = (slot + total_slots) * 32;
                let csum = exfat_entry_set_checksum(&root[o0..set_end]);
                root[o0 + 2..o0 + 4].copy_from_slice(&csum.to_le_bytes());
                dev.write_block(BLK_ROOT_DIR, &root)?;
                self.sync_tables(dev)?;
                return Ok(());
            }
            slot += 1;
        }
        // Directory full -> roll back allocated clusters cleanly
        for c in chain {
            self.free_cluster(c);
        }
        Err(Errno::NoSpace)
    }

    /// Creates an empty subdirectory entry (`0x0010` Directory attribute) in the root directory.
    pub fn mkdir<D: BlockDevice>(&mut self, dev: &mut D, name: &str) -> Result<(), Errno> {
        let fname = name.trim_start_matches('/');
        let utf16: Vec<u16> = fname.encode_utf16().collect();
        if utf16.is_empty() || utf16.len() > 45 || fname.contains('/') {
            return Err(Errno::Inval);
        }
        let mut root = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_ROOT_DIR, &mut root)?;
        if Self::find_root_entry_slot(&root, fname).is_some() {
            return Err(Errno::Exist);
        }
        let dir_cluster = self.alloc_cluster()?;
        let empty = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        if let Err(e) = dev.write_block(dir_cluster as u64, &empty) {
            self.free_cluster(dir_cluster);
            return Err(e);
        }
        let name_entries = utf16.len().div_ceil(15);
        let total_slots = 2 + name_entries;
        let mut slot = 0usize;
        while slot + total_slots <= 128 {
            if (0..total_slots).all(|k| (root[(slot + k) * 32] & 0x80) == 0) {
                for k in 0..total_slots {
                    let s_off = (slot + k) * 32;
                    root[s_off..s_off + 32].fill(0);
                }
                let o0 = slot * 32;
                root[o0] = 0x85;
                root[o0 + 1] = (1 + name_entries) as u8;
                root[o0 + 4..o0 + 6].copy_from_slice(&0x0010u16.to_le_bytes()); // Directory attr

                let o1 = (slot + 1) * 32;
                root[o1] = 0xC0;
                root[o1 + 1] = 0x01;
                root[o1 + 3] = utf16.len() as u8;
                root[o1 + 4..o1 + 6].copy_from_slice(&exfat_name_hash(&utf16).to_le_bytes());
                root[o1 + 8..o1 + 16].copy_from_slice(&(AQFS3_BLOCK_SIZE as u64).to_le_bytes());
                root[o1 + 20..o1 + 24].copy_from_slice(&dir_cluster.to_le_bytes());
                root[o1 + 24..o1 + 32].copy_from_slice(&(AQFS3_BLOCK_SIZE as u64).to_le_bytes());

                for (ni, chunk) in utf16.chunks(15).enumerate() {
                    let on = (slot + 2 + ni) * 32;
                    root[on] = 0xC1;
                    for (ci, &u) in chunk.iter().enumerate() {
                        root[on + 2 + ci * 2..on + 4 + ci * 2].copy_from_slice(&u.to_le_bytes());
                    }
                }
                let csum = exfat_entry_set_checksum(&root[o0..(slot + total_slots) * 32]);
                root[o0 + 2..o0 + 4].copy_from_slice(&csum.to_le_bytes());
                dev.write_block(BLK_ROOT_DIR, &root)?;
                self.sync_tables(dev)?;
                return Ok(());
            }
            slot += 1;
        }
        self.free_cluster(dir_cluster);
        Err(Errno::NoSpace)
    }

    /// Marks an entry set deleted (`0x85->0x05`, `0xC0->0x40`, `0xC1->0x41`) and frees its FAT chain.
    pub fn unlink<D: BlockDevice>(&mut self, dev: &mut D, name: &str) -> Result<(), Errno> {
        let want = name.trim_start_matches('/');
        let mut root = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_ROOT_DIR, &mut root)?;
        let (slot, first_cluster) = Self::find_root_entry_slot(&root, want).ok_or(Errno::NoEnt)?;
        let sec_cnt = root[slot * 32 + 1] as usize;
        let total = (1 + sec_cnt).min(128 - slot);
        for k in 0..total {
            root[(slot + k) * 32] &= 0x7F; // Clear InUse bit (0x85 -> 0x05, 0xC0 -> 0x40, 0xC1 -> 0x41)
        }
        dev.write_block(BLK_ROOT_DIR, &root)?;
        self.free_chain(first_cluster);
        self.sync_tables(dev)
    }

    pub fn list_root<D: BlockDevice>(&self, dev: &mut D) -> Result<Vec<ExFatEntryInfo>, Errno> {
        let mut root = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        dev.read_block(BLK_ROOT_DIR, &mut root)?;
        let mut out = Vec::new();
        let mut slot = 0usize;
        while slot < 128 {
            let etype = root[slot * 32];
            if etype == 0x00 {
                break;
            }
            if etype == 0x85 && slot + 2 < 128 {
                let sec_cnt = root[slot * 32 + 1] as usize;
                let attrs = u16::from_le_bytes([root[slot * 32 + 4], root[slot * 32 + 5]]);
                let o1 = (slot + 1) * 32;
                let name_len = root[o1 + 3] as usize;
                let first_cluster = u32::from_le_bytes(root[o1 + 20..o1 + 24].try_into().unwrap_or([0; 4]));
                let size = u64::from_le_bytes(root[o1 + 24..o1 + 32].try_into().unwrap_or([0; 8]));
                let mut u16s = Vec::with_capacity(name_len);
                for k in 1..sec_cnt {
                    let on = (slot + 1 + k) * 32;
                    if on + 32 > AQFS3_BLOCK_SIZE || root[on] != 0xC1 {
                        break;
                    }
                    for ci in 0..15 {
                        if u16s.len() >= name_len {
                            break;
                        }
                        u16s.push(u16::from_le_bytes([root[on + 2 + ci * 2], root[on + 3 + ci * 2]]));
                    }
                }
                let name = String::from_utf16_lossy(&u16s);
                out.push(ExFatEntryInfo {
                    name,
                    first_cluster,
                    size,
                    is_dir: (attrs & 0x10) != 0,
                });
                slot += 1 + sec_cnt.max(1);
            } else {
                slot += 1;
            }
        }
        Ok(out)
    }

    pub fn read_file<D: BlockDevice>(&self, dev: &mut D, name: &str) -> Result<Vec<u8>, Errno> {
        let want = name.trim_start_matches('/');
        let entries = self.list_root(dev)?;
        let entry = entries
            .into_iter()
            .find(|e| e.name.eq_ignore_ascii_case(want))
            .ok_or(Errno::NoEnt)?;
        let limit = self.cluster_count.min(1024);
        let max_bytes = (limit as usize) * AQFS3_BLOCK_SIZE;
        if (entry.size as usize) > max_bytes {
            return Err(Errno::Inval);
        }
        let total = entry.size as usize;
        let mut out = Vec::with_capacity(total);
        let mut cur = entry.first_cluster;
        let mut page = Box::new([0u8; AQFS3_BLOCK_SIZE]);
        let mut visited = [false; 1024];
        while cur >= CLUSTER_FIRST_DATA && cur < limit && out.len() < total {
            if visited[cur as usize] {
                return Err(Errno::Io); // Corrupted FAT cycle detected -> never hang!
            }
            visited[cur as usize] = true;
            dev.read_block(cur as u64, &mut page)?;
            let take = (total - out.len()).min(AQFS3_BLOCK_SIZE);
            out.extend_from_slice(&page[..take]);
            let next = self.fat[cur as usize];
            if next == EXFAT_EOC || next == 0 {
                break;
            }
            cur = next;
        }
        if out.len() < total {
            return Err(Errno::Io); // Premature FAT chain termination / short-chain corruption
        }
        Ok(out)
    }
}

/// Computes the standard Microsoft exFAT 16-bit Directory Entry Set Checksum
/// over the primary `0x85` entry and all secondary entries (skipping bytes 2..4 of `0x85`).
pub fn exfat_entry_set_checksum(set_bytes: &[u8]) -> u16 {
    let mut sum: u16 = 0;
    for (i, &b) in set_bytes.iter().enumerate() {
        if i == 2 || i == 3 {
            continue;
        }
        sum = sum.rotate_right(1).wrapping_add(b as u16);
    }
    sum
}

/// Computes the standard exFAT 16-bit case-folded UTF-16LE `NameHash`.
pub fn exfat_name_hash(utf16: &[u16]) -> u16 {
    let mut hash: u16 = 0;
    for &ch in utf16 {
        let up = if (b'a' as u16..=b'z' as u16).contains(&ch) {
            ch - 32
        } else {
            ch
        };
        for b in up.to_le_bytes() {
            hash = hash.rotate_right(1).wrapping_add(b as u16);
        }
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use crate::aqfs_disk::MemBlockDevice;

    #[test]
    fn exfat_format_utf16_chain_case_insensitive_and_remount() {
        let mut dev = MemBlockDevice::new(64);
        let mut fs = ExFatFs::format(&mut dev).unwrap();
        let data = vec![0x5Au8; 10_000]; // spans 3 FAT clusters!
        fs.write_file(&mut dev, "/Ammqr_USB_Drive.txt", &data).unwrap();

        let fs2 = ExFatFs::mount(&mut dev).unwrap();
        let got = fs2.read_file(&mut dev, "/ammqr_usb_drive.txt").unwrap();
        assert_eq!(got, data);
    }

    #[test]
    fn exfat_regression_overwrite_updates_in_place_and_blocks_fat_cycle_and_oob_vbr() {
        let mut dev = MemBlockDevice::new(64);
        let mut fs = ExFatFs::format(&mut dev).unwrap();
        fs.write_file(&mut dev, "/cfg.txt", b"v1").unwrap();
        fs.write_file(&mut dev, "/CFG.TXT", b"v2-updated").unwrap();
        assert_eq!(fs.list_root(&mut dev).unwrap().len(), 1);
        assert_eq!(fs.read_file(&mut dev, "/cfg.txt").unwrap(), b"v2-updated");

        // Inject a self-loop in FAT for a multi-cluster file -> must return Err(Io), never hang!
        fs.write_file(&mut dev, "/big.bin", &vec![0x11u8; 8192]).unwrap();
        let big = fs.list_root(&mut dev).unwrap().into_iter().find(|e| e.name == "big.bin").unwrap();
        fs.fat[big.first_cluster as usize] = big.first_cluster;
        assert_eq!(fs.read_file(&mut dev, "/big.bin"), Err(Errno::Io));

        // Corrupt VBR cluster_count = 2048 -> mount must reject with Err(Inval)
        let mut vbr = [0u8; AQFS3_BLOCK_SIZE];
        dev.read_block(BLK_VBR, &mut vbr).unwrap();
        vbr[92..96].copy_from_slice(&2048u32.to_le_bytes());
        dev.write_block(BLK_VBR, &vbr).unwrap();
        assert_eq!(ExFatFs::mount(&mut dev).err(), Some(Errno::Inval));
    }

    #[test]
    fn exfat_checksum_short_chain_error_unlink_slot_reuse_and_mkdir() {
        let mut dev = MemBlockDevice::new(64);
        let mut fs = ExFatFs::format(&mut dev).unwrap();
        fs.write_file(&mut dev, "/report.txt", &vec![0x42u8; 9000]).unwrap();
        fs.mkdir(&mut dev, "/Photos").unwrap();

        // Verify valid 16-bit exFAT entry-set checksum on disk for /report.txt!
        let mut root = [0u8; AQFS3_BLOCK_SIZE];
        dev.read_block(BLK_ROOT_DIR, &mut root).unwrap();
        let (slot, first_cluster) = ExFatFs::find_root_entry_slot(&root, "report.txt").unwrap();
        let sec_cnt = root[slot * 32 + 1] as usize;
        let stored_csum = u16::from_le_bytes([root[slot * 32 + 2], root[slot * 32 + 3]]);
        let calc_csum = exfat_entry_set_checksum(&root[slot * 32..(slot + 1 + sec_cnt) * 32]);
        assert_eq!(stored_csum, calc_csum);
        assert_ne!(stored_csum, 0);

        // Truncate FAT chain prematurely -> read_file MUST return Err(Errno::Io), not silent short read!
        let saved_next = fs.fat[first_cluster as usize];
        fs.fat[first_cluster as usize] = EXFAT_EOC;
        assert_eq!(fs.read_file(&mut dev, "/report.txt"), Err(Errno::Io));
        fs.fat[first_cluster as usize] = saved_next;
        assert_eq!(fs.read_file(&mut dev, "/report.txt").unwrap().len(), 9000);

        // Unlink marks slots deleted (0x05) & frees chain; new write reuses the deleted slot!
        fs.unlink(&mut dev, "/report.txt").unwrap();
        assert_eq!(fs.read_file(&mut dev, "/report.txt"), Err(Errno::NoEnt));
        dev.read_block(BLK_ROOT_DIR, &mut root).unwrap();
        assert_eq!(root[slot * 32], 0x05);

        fs.write_file(&mut dev, "/reused.txt", b"slot-reused").unwrap();
        dev.read_block(BLK_ROOT_DIR, &mut root).unwrap();
        let (new_slot, _) = ExFatFs::find_root_entry_slot(&root, "reused.txt").unwrap();
        assert_eq!(new_slot, slot);
        assert_eq!(fs.read_file(&mut dev, "/reused.txt").unwrap(), b"slot-reused");
        assert!(fs.list_root(&mut dev).unwrap().iter().any(|e| e.name == "Photos" && e.is_dir));
    }
}
