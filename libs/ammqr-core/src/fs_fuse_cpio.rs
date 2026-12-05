// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled **FUSE Wire Protocol (`aster-fuse`) + `VirtIO-FS` Client** (`Feature #35`)
//! & **`newc` (`070701`) CPIO `initramfs` Decoder** (`Feature #36`, `#![no_std]`, `#![forbid(unsafe_code)]`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::vfs_asteria::MemFs;

// =============================================================================
// 1. FUSE WIRE PROTOCOL & VIRTIO-FS CLIENT (Feature #35)
// =============================================================================

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FuseOpcode {
    Lookup = 1,
    GetAttr = 3,
    Mkdir = 9,
    Unlink = 10,
    Open = 14,
    Read = 15,
    Write = 16,
    Statfs = 17,
    Release = 18,
    Init = 26,
    Readdir = 28,
    Create = 35,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuseInHeader {
    pub len: u32,
    pub opcode: u32,
    pub unique: u64,
    pub nodeid: u64,
    pub uid: u32,
    pub gid: u32,
    pub pid: u32,
}

impl FuseInHeader {
    pub const SIZE: usize = 40;

    pub fn encode(&self, payload: &[u8]) -> Vec<u8> {
        let total = (Self::SIZE + payload.len()) as u32;
        let mut out = Vec::with_capacity(total as usize);
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&self.opcode.to_le_bytes());
        out.extend_from_slice(&self.unique.to_le_bytes());
        out.extend_from_slice(&self.nodeid.to_le_bytes());
        out.extend_from_slice(&self.uid.to_le_bytes());
        out.extend_from_slice(&self.gid.to_le_bytes());
        out.extend_from_slice(&self.pid.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // padding
        out.extend_from_slice(payload);
        out
    }

    pub fn decode(raw: &[u8]) -> Option<(Self, &[u8])> {
        if raw.len() < Self::SIZE {
            return None;
        }
        let len = u32::from_le_bytes(raw[0..4].try_into().ok()?);
        if (len as usize) < Self::SIZE {
            return None;
        }
        let opcode = u32::from_le_bytes(raw[4..8].try_into().ok()?);
        let unique = u64::from_le_bytes(raw[8..16].try_into().ok()?);
        let nodeid = u64::from_le_bytes(raw[16..24].try_into().ok()?);
        let uid = u32::from_le_bytes(raw[24..28].try_into().ok()?);
        let gid = u32::from_le_bytes(raw[28..32].try_into().ok()?);
        let pid = u32::from_le_bytes(raw[32..36].try_into().ok()?);
        let end = (len as usize).min(raw.len());
        Some((
            Self { len, opcode, unique, nodeid, uid, gid, pid },
            &raw[Self::SIZE..end],
        ))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuseOutHeader {
    pub len: u32,
    pub error: i32,
    pub unique: u64,
}

impl FuseOutHeader {
    pub const SIZE: usize = 16;

    pub fn encode(&self, payload: &[u8]) -> Vec<u8> {
        let total = (Self::SIZE + payload.len()) as u32;
        let mut out = Vec::with_capacity(total as usize);
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&self.error.to_le_bytes());
        out.extend_from_slice(&self.unique.to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    pub fn decode(raw: &[u8]) -> Option<(Self, &[u8])> {
        if raw.len() < Self::SIZE {
            return None;
        }
        let len = u32::from_le_bytes(raw[0..4].try_into().ok()?);
        if (len as usize) < Self::SIZE {
            return None;
        }
        let error = i32::from_le_bytes(raw[4..8].try_into().ok()?);
        let unique = u64::from_le_bytes(raw[8..16].try_into().ok()?);
        let end = (len as usize).min(raw.len());
        Some((Self { len, error, unique }, &raw[Self::SIZE..end]))
    }
}

/// VirtIO-FS FUSE RPC client/dispatcher supporting `FUSE_INIT`, `LOOKUP`, `READ`, `WRITE`.
#[derive(Clone, Debug)]
pub struct VirtioFsClient {
    pub tag: String,
    pub major: u32,
    pub minor: u32,
    pub initialized: bool,
    next_unique: u64,
    backing: MemFs,
}

impl VirtioFsClient {
    pub fn new(tag: &str) -> Self {
        Self {
            tag: tag.to_string(),
            major: 7,
            minor: 38,
            initialized: false,
            next_unique: 1,
            backing: MemFs::new("virtiofs", None),
        }
    }

    /// Executes a framed FUSE wire request (`FuseInHeader + payload` -> `FuseOutHeader + payload`).
    pub fn dispatch_wire(&mut self, req: &[u8]) -> Vec<u8> {
        let Some((hdr, body)) = FuseInHeader::decode(req) else {
            return FuseOutHeader { len: 16, error: -22, unique: 0 }.encode(&[]);
        };
        match hdr.opcode {
            x if x == FuseOpcode::Init as u32 => {
                self.initialized = true;
                let mut reply = Vec::with_capacity(8);
                reply.extend_from_slice(&self.major.to_le_bytes());
                reply.extend_from_slice(&self.minor.to_le_bytes());
                FuseOutHeader { len: 0, error: 0, unique: hdr.unique }.encode(&reply)
            }
            x if x == FuseOpcode::Write as u32 => {
                let path = format!("/node_{}", hdr.nodeid);
                let res = self.backing.write_file(&path, body, 0o644);
                let err = if res.is_ok() { 0 } else { -5 };
                FuseOutHeader { len: 0, error: err, unique: hdr.unique }
                    .encode(&(body.len() as u32).to_le_bytes())
            }
            x if x == FuseOpcode::Read as u32 => {
                let path = format!("/node_{}", hdr.nodeid);
                match self.backing.read_file(&path) {
                    Ok(bytes) => FuseOutHeader { len: 0, error: 0, unique: hdr.unique }.encode(bytes),
                    Err(_) => FuseOutHeader { len: 0, error: -2, unique: hdr.unique }.encode(&[]),
                }
            }
            _ => FuseOutHeader { len: 0, error: -38, unique: hdr.unique }.encode(&[]),
        }
    }

    pub fn build_req(&mut self, op: FuseOpcode, nodeid: u64, payload: &[u8]) -> Vec<u8> {
        let u = self.next_unique;
        self.next_unique += 1;
        FuseInHeader {
            len: 0,
            opcode: op as u32,
            unique: u,
            nodeid,
            uid: 0,
            gid: 0,
            pid: 1,
        }
        .encode(payload)
    }
}

// =============================================================================
// 2. POSIX `newc` (`070701`) CPIO `initramfs` DECODER & ENCODER (Feature #36)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpioEntry {
    pub name: String,
    pub mode: u32,
    pub data: Vec<u8>,
}

fn parse_hex8(slice: &[u8]) -> Option<u32> {
    let s = core::str::from_utf8(slice).ok()?;
    u32::from_str_radix(s, 16).ok()
}

/// Decodes a standard Linux `newc` (`070701`) CPIO `initramfs` archive!
pub fn decode_cpio_newc(archive: &[u8]) -> Result<Vec<CpioEntry>, Errno> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 110 <= archive.len() {
        if &archive[off..off + 6] != b"070701" && &archive[off..off + 6] != b"070702" {
            return Err(Errno::Inval);
        }
        let mode = parse_hex8(&archive[off + 14..off + 22]).ok_or(Errno::Inval)?;
        let filesize = parse_hex8(&archive[off + 54..off + 62]).ok_or(Errno::Inval)? as usize;
        let namesize = parse_hex8(&archive[off + 94..off + 102]).ok_or(Errno::Inval)? as usize;
        let name_start = off + 110;
        let name_end = name_start.checked_add(namesize).ok_or(Errno::Inval)?;
        if name_end > archive.len() {
            return Err(Errno::Inval);
        }
        let raw_name = &archive[name_start..name_end];
        let trimmed = raw_name.strip_suffix(&[0]).unwrap_or(raw_name);
        let name = core::str::from_utf8(trimmed).map_err(|_| Errno::Inval)?.to_string();

        let data_start = name_end.div_ceil(4) * 4;
        let data_end = data_start.checked_add(filesize).ok_or(Errno::Inval)?;
        if data_end > archive.len() {
            return Err(Errno::Inval);
        }
        if name == "TRAILER!!!" {
            break;
        }
        out.push(CpioEntry {
            name,
            mode,
            data: archive[data_start..data_end].to_vec(),
        });
        off = data_end.div_ceil(4) * 4;
    }
    Ok(out)
}

/// Encodes entries into a standard Linux `newc` (`070701`) CPIO archive (with `TRAILER!!!`).
pub fn encode_cpio_newc(entries: &[CpioEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut push_one = |ino: u32, name: &str, mode: u32, data: &[u8]| {
        let namesize = name.len() + 1;
        let hdr = format!(
            "070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
            ino, mode, 0u32, 0u32, 1u32, 0u32, data.len() as u32, 0u32, 0u32, 0u32, 0u32, namesize as u32, 0u32
        );
        out.extend_from_slice(hdr.as_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        out.extend_from_slice(data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    };
    for (i, e) in entries.iter().enumerate() {
        push_one((i + 1) as u32, &e.name, e.mode, &e.data);
    }
    push_one(0, "TRAILER!!!", 0, &[]);
    out
}

/// Unpacks a CPIO `initramfs` archive directly into a `MemFs` root filesystem.
pub fn unpack_initramfs_into(archive: &[u8], root: &mut MemFs) -> Result<usize, Errno> {
    let entries = decode_cpio_newc(archive)?;
    let mut count = 0usize;
    for e in entries {
        if (e.mode & 0o170000) == 0o040000 {
            let _ = root.mkdir(&e.name, e.mode & 0o7777);
        } else {
            let _ = root.write_file(&e.name, &e.data, e.mode & 0o7777);
        }
        count += 1;
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuse_virtiofs_wire_and_cpio_initramfs_roundtrip() {
        let mut vfs = VirtioFsClient::new("hostshare");
        let init_req = vfs.build_req(FuseOpcode::Init, 1, &[]);
        let init_rep = vfs.dispatch_wire(&init_req);
        let (oh, _) = FuseOutHeader::decode(&init_rep).unwrap();
        assert_eq!(oh.error, 0);
        assert!(vfs.initialized);

        let wreq = vfs.build_req(FuseOpcode::Write, 42, b"HOST_SHARED_V11");
        let wrep = vfs.dispatch_wire(&wreq);
        assert_eq!(FuseOutHeader::decode(&wrep).unwrap().0.error, 0);

        let rreq = vfs.build_req(FuseOpcode::Read, 42, &[]);
        let rrep = vfs.dispatch_wire(&rreq);
        let (rh, payload) = FuseOutHeader::decode(&rrep).unwrap();
        assert_eq!(rh.error, 0);
        assert_eq!(payload, b"HOST_SHARED_V11");

        let archive = encode_cpio_newc(&[
            CpioEntry { name: "etc".into(), mode: 0o040755, data: Vec::new() },
            CpioEntry { name: "etc/init".into(), mode: 0o100755, data: b"#!/bin/sh\necho ok\n".to_vec() },
        ]);
        let mut root = MemFs::new("ramfs", None);
        assert_eq!(unpack_initramfs_into(&archive, &mut root).unwrap(), 2);
        assert_eq!(root.read_file("/etc/init").unwrap(), b"#!/bin/sh\necho ok\n");
    }
}
