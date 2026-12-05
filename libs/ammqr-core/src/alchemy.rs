// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Orb Alchemy — Pure `#![no_std]` `#![forbid(unsafe_code)]` `.deb` & `.rpm`
//! Binary Parsers, APT/DNF Index & DAG Resolver, Content-Addressed `AQFS` CoW
//! Shared Layer Deduplicator, Aegis Script Sanitizer, `.desktop` Parser, SPDX
//! License Gate, and `AQFSIMG1` Disk/AQP2 Archive Codec.
//!
//! Zero external tools (`apt`, `dnf`, `dpkg`, `rpm`) required.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::{ArchId, Errno};

use crate::crypto::Sha256;

// =============================================================================
// 1. COMPRESSION DETECTION & ARCHITECTURE MAPPING
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompressionKind {
    None,
    Gzip,
    Xz,
    Zstd,
    Bzip2,
}

impl CompressionKind {
    pub fn detect(bytes: &[u8], name_hint: &str) -> Self {
        if bytes.len() >= 4 && bytes[0..4] == [0x28, 0xB5, 0x2F, 0xFD] {
            return Self::Zstd;
        }
        if bytes.len() >= 6 && bytes[0..6] == [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00] {
            return Self::Xz;
        }
        if bytes.len() >= 2 && bytes[0..2] == [0x1F, 0x8B] {
            return Self::Gzip;
        }
        if bytes.len() >= 3 && &bytes[0..3] == b"BZh" {
            return Self::Bzip2;
        }
        let low = name_hint.to_ascii_lowercase();
        if low.ends_with(".zst") || low.ends_with(".zstd") || low == "zstd" {
            Self::Zstd
        } else if low.ends_with(".xz") || low == "xz" || low == "lzma" {
            Self::Xz
        } else if low.ends_with(".gz") || low == "gzip" {
            Self::Gzip
        } else if low.ends_with(".bz2") || low == "bzip2" {
            Self::Bzip2
        } else {
            Self::None
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Gzip => "gzip",
            Self::Xz => "xz",
            Self::Zstd => "zstd",
            Self::Bzip2 => "bzip2",
        }
    }
}

pub fn apt_arch_name(arch: ArchId) -> &'static str {
    match arch {
        ArchId::X86_64 => "amd64",
        ArchId::AArch64 => "arm64",
    }
}

pub fn dnf_arch_name(arch: ArchId) -> &'static str {
    match arch {
        ArchId::X86_64 => "x86_64",
        ArchId::AArch64 => "aarch64",
    }
}

pub fn parse_arch_compat(raw: &str) -> Option<ArchId> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "x86_64" | "amd64" | "x64" => Some(ArchId::X86_64),
        "aarch64" | "arm64" => Some(ArchId::AArch64),
        _ => None,
    }
}

pub fn hex_sha256(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in d {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xF) as usize] as char);
    }
    out
}

// =============================================================================
// 2. PURE-RUST `ar` ARCHIVE & `.deb` PARSER
// =============================================================================

pub const AR_MAGIC: &[u8; 8] = b"!<arch>\n";

#[derive(Clone, Debug)]
pub struct ArEntry<'a> {
    pub name: String,
    pub size: usize,
    pub data: &'a [u8],
}

/// Parses a real Unix/Debian `ar` archive (`!<arch>\n` + 60-byte headers).
pub fn parse_ar_archive(bytes: &[u8]) -> Result<Vec<ArEntry<'_>>, Errno> {
    if bytes.len() < 8 || &bytes[0..8] != AR_MAGIC {
        return Err(Errno::Inval);
    }
    let mut pos = 8usize;
    let mut out = Vec::new();
    while pos + 60 <= bytes.len() {
        let hdr = &bytes[pos..pos + 60];
        if &hdr[58..60] != b"`\n" {
            return Err(Errno::Inval);
        }
        let raw_name = core::str::from_utf8(&hdr[0..16]).map_err(|_| Errno::Inval)?;
        let size_str = core::str::from_utf8(&hdr[48..58])
            .map_err(|_| Errno::Inval)?
            .trim();
        let total_size = size_str.parse::<usize>().map_err(|_| Errno::Inval)?;
        let data_start = pos + 60;
        let data_end = data_start.checked_add(total_size).ok_or(Errno::Inval)?;
        if data_end > bytes.len() {
            return Err(Errno::Inval);
        }
        let mut name = raw_name.trim_end().trim_end_matches('/').to_string();
        let mut payload = &bytes[data_start..data_end];
        // Handle BSD `#1/<len>` extended filenames
        if let Some(rest) = name.strip_prefix("#1/")
            && let Ok(nlen) = rest.parse::<usize>()
            && nlen <= payload.len()
        {
            name = core::str::from_utf8(&payload[..nlen])
                .map_err(|_| Errno::Inval)?
                .trim_end_matches('\0')
                .to_string();
            payload = &payload[nlen..];
        }
        out.push(ArEntry {
            name,
            size: payload.len(),
            data: payload,
        });
        // Even 2-byte boundary alignment
        pos = data_end + (total_size & 1);
    }
    if out.is_empty() {
        return Err(Errno::Inval);
    }
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct DebArchive<'a> {
    pub debian_binary: String,
    pub control_name: String,
    pub control_compression: CompressionKind,
    pub control_data: &'a [u8],
    pub data_name: String,
    pub data_compression: CompressionKind,
    pub data_payload: &'a [u8],
}

/// Splits a real `.deb` binary into `debian-binary`, `control.tar.*`, and `data.tar.*`.
pub fn parse_deb_archive(bytes: &[u8]) -> Result<DebArchive<'_>, Errno> {
    let entries = parse_ar_archive(bytes)?;
    let mut debian_binary = None;
    let mut control = None;
    let mut data = None;
    for e in entries {
        if e.name == "debian-binary" {
            debian_binary = Some(
                core::str::from_utf8(e.data)
                    .map_err(|_| Errno::Inval)?
                    .trim()
                    .to_string(),
            );
        } else if e.name.starts_with("control.tar") {
            let comp = CompressionKind::detect(e.data, &e.name);
            control = Some((e.name, comp, e.data));
        } else if e.name.starts_with("data.tar") {
            let comp = CompressionKind::detect(e.data, &e.name);
            data = Some((e.name, comp, e.data));
        }
    }
    let (control_name, control_compression, control_data) = control.ok_or(Errno::Inval)?;
    let (data_name, data_compression, data_payload) = data.ok_or(Errno::Inval)?;
    Ok(DebArchive {
        debian_binary: debian_binary.unwrap_or_else(|| String::from("2.0")),
        control_name,
        control_compression,
        control_data,
        data_name,
        data_compression,
        data_payload,
    })
}

// =============================================================================
// 3. PURE-RUST `ustar` / GNU / PAX TAR PARSER
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveEntryKind {
    File,
    Directory,
    Symlink,
    Hardlink,
}

#[derive(Clone, Debug)]
pub struct ArchiveEntry {
    pub path: String,
    pub kind: ArchiveEntryKind,
    pub mode: u32,
    pub link_target: Option<String>,
    pub data: Vec<u8>,
}

fn parse_tar_octal(field: &[u8]) -> usize {
    // Handle GNU base-256 binary extension if MSB is set
    if !field.is_empty() && (field[0] & 0x80) != 0 {
        let mut v = (field[0] & 0x7F) as usize;
        for &b in &field[1..] {
            v = (v << 8) | (b as usize);
        }
        return v;
    }
    let mut v = 0usize;
    for &b in field {
        if b == 0 || b == b' ' {
            if v > 0 {
                break;
            }
            continue;
        }
        if (b'0'..=b'7').contains(&b) {
            v = (v << 3) | ((b - b'0') as usize);
        }
    }
    v
}

fn cstr_trim(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub fn normalize_unix_path(raw: &str) -> String {
    let mut s = raw.trim();
    while let Some(rest) = s.strip_prefix("./") {
        s = rest;
    }
    let s = s.trim_start_matches('/').trim_end_matches('/');
    if s.is_empty() {
        String::new()
    } else {
        format!("/{s}")
    }
}

/// Parses an uncompressed POSIX `ustar` / GNU / PAX tar byte stream.
pub fn parse_tar_entries(tar: &[u8]) -> Result<Vec<ArchiveEntry>, Errno> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    let mut next_long_name: Option<String> = None;
    let mut next_long_link: Option<String> = None;
    let mut next_pax_size: Option<usize> = None;

    while pos + 512 <= tar.len() {
        let hdr = &tar[pos..pos + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let typeflag = hdr[156];
        let mut size = parse_tar_octal(&hdr[124..136]);
        if let Some(ps) = next_pax_size.take() {
            size = ps;
        }
        let mode = parse_tar_octal(&hdr[100..108]) as u32;
        let data_start = pos + 512;
        let data_end = data_start.checked_add(size).ok_or(Errno::Inval)?;
        if data_end > tar.len() {
            return Err(Errno::Inval);
        }
        let payload = &tar[data_start..data_end];
        let next_pos = data_start + ((size + 511) & !511);

        if typeflag == b'L' {
            next_long_name = Some(cstr_trim(payload));
            pos = next_pos;
            continue;
        }
        if typeflag == b'K' {
            next_long_link = Some(cstr_trim(payload));
            pos = next_pos;
            continue;
        }
        if typeflag == b'x' || typeflag == b'g' {
            // PAX extended header records: `<len> <key>=<value>\n`
            if let Ok(pax) = core::str::from_utf8(payload) {
                for line in pax.lines() {
                    if let Some((_, kv)) = line.split_once(' ') {
                        if let Some(p) = kv.strip_prefix("path=") {
                            next_long_name = Some(p.to_string());
                        } else if let Some(lp) = kv.strip_prefix("linkpath=") {
                            next_long_link = Some(lp.to_string());
                        } else if let Some(sz) = kv.strip_prefix("size=")
                            && let Ok(n) = sz.parse::<usize>()
                        {
                            next_pax_size = Some(n);
                        }
                    }
                }
            }
            pos = next_pos;
            continue;
        }

        let name = if let Some(ln) = next_long_name.take() {
            ln
        } else {
            let base = cstr_trim(&hdr[0..100]);
            let prefix = cstr_trim(&hdr[345..500]);
            if prefix.is_empty() {
                base
            } else {
                format!("{prefix}/{base}")
            }
        };
        let link = next_long_link
            .take()
            .or_else(|| {
                let l = cstr_trim(&hdr[157..257]);
                if l.is_empty() { None } else { Some(l) }
            });
        let path = normalize_unix_path(&name);
        if !path.is_empty() {
            let kind = match typeflag {
                b'5' => ArchiveEntryKind::Directory,
                b'2' => ArchiveEntryKind::Symlink,
                b'1' => ArchiveEntryKind::Hardlink,
                _ => ArchiveEntryKind::File,
            };
            out.push(ArchiveEntry {
                path,
                kind,
                mode,
                link_target: link,
                data: if kind == ArchiveEntryKind::File {
                    payload.to_vec()
                } else {
                    Vec::new()
                },
            });
        }
        pos = next_pos;
    }
    Ok(out)
}

// =============================================================================
// 4. PURE-RUST RPM v3/v4 HEADER & SVR4 `cpio newc` PARSER
// =============================================================================

pub const RPM_LEAD_MAGIC: [u8; 4] = [0xED, 0xAB, 0xEE, 0xDB];
pub const RPM_HEADER_MAGIC: [u8; 3] = [0x8E, 0xAD, 0xE8];

const RPMTAG_NAME: u32 = 1000;
const RPMTAG_VERSION: u32 = 1001;
const RPMTAG_RELEASE: u32 = 1002;
const RPMTAG_SUMMARY: u32 = 1004;
const RPMTAG_LICENSE: u32 = 1014;
const RPMTAG_ARCH: u32 = 1022;
const RPMTAG_PREIN: u32 = 1023;
const RPMTAG_POSTIN: u32 = 1024;
const RPMTAG_REQUIRENAME: u32 = 1049;
const RPMTAG_PAYLOADFORMAT: u32 = 1124;
const RPMTAG_PAYLOADCOMPRESSOR: u32 = 1125;
const RPMSIGTAG_SHA256: u32 = 273;

#[derive(Clone, Debug)]
pub struct RpmPackage<'a> {
    pub name: String,
    pub version: String,
    pub release: String,
    pub arch: String,
    pub license: String,
    pub summary: String,
    pub requires: Vec<String>,
    pub prein_script: Option<String>,
    pub postin_script: Option<String>,
    pub header_sha256: Option<String>,
    pub payload_format: String,
    pub payload_compression: CompressionKind,
    pub payload_raw: &'a [u8],
}

fn read_be_u32(b: &[u8], off: usize) -> Result<u32, Errno> {
    if off + 4 > b.len() {
        return Err(Errno::Inval);
    }
    Ok(u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]))
}

fn read_rpm_cstr(store: &[u8], off: usize) -> Option<String> {
    if off >= store.len() {
        return None;
    }
    let slice = &store[off..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    Some(String::from_utf8_lossy(&slice[..end]).into_owned())
}

fn read_rpm_str_array(store: &[u8], mut off: usize, count: usize) -> Vec<String> {
    let mut out = Vec::new();
    for _ in 0..count {
        if off >= store.len() {
            break;
        }
        let slice = &store[off..];
        let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
        out.push(String::from_utf8_lossy(&slice[..end]).into_owned());
        off = off.saturating_add(end + 1);
    }
    out
}

fn parse_rpm_header_section(bytes: &[u8], start: usize) -> Result<(usize, usize, usize, usize), Errno> {
    if start + 16 > bytes.len() || bytes[start..start + 3] != RPM_HEADER_MAGIC {
        return Err(Errno::Inval);
    }
    let nindex = read_be_u32(bytes, start + 8)? as usize;
    let hsize = read_be_u32(bytes, start + 12)? as usize;
    let idx_start = start + 16;
    let store_start = idx_start
        .checked_add(nindex.checked_mul(16).ok_or(Errno::Inval)?)
        .ok_or(Errno::Inval)?;
    let end = store_start.checked_add(hsize).ok_or(Errno::Inval)?;
    if end > bytes.len() {
        return Err(Errno::Inval);
    }
    Ok((idx_start, nindex, store_start, end))
}

/// Parses a real binary `.rpm` package (96-byte Lead + Signature Header + Main
/// Header tags + raw compressed `cpio` payload).
pub fn parse_rpm_package(bytes: &[u8]) -> Result<RpmPackage<'_>, Errno> {
    if bytes.len() < 96 + 32 || bytes[0..4] != RPM_LEAD_MAGIC {
        return Err(Errno::Inval);
    }
    let lead_name = cstr_trim(&bytes[10..76]);
    // 1. Signature Header starts right at offset 96
    let (sig_idx, sig_n, sig_store, sig_end) = parse_rpm_header_section(bytes, 96)?;
    let mut header_sha256 = None;
    for i in 0..sig_n {
        let e = sig_idx + i * 16;
        let tag = read_be_u32(bytes, e)?;
        let off = read_be_u32(bytes, e + 8)? as usize;
        if tag == RPMSIGTAG_SHA256 {
            header_sha256 = read_rpm_cstr(&bytes[sig_store..sig_end], off);
        }
    }
    // Signature header is padded to an 8-byte boundary before the Main Header
    let main_start = (sig_end + 7) & !7;
    let (main_idx, main_n, main_store, main_end) = parse_rpm_header_section(bytes, main_start)?;
    let store = &bytes[main_store..main_end];

    let mut name = String::new();
    let mut version = String::new();
    let mut release = String::new();
    let mut summary = String::new();
    let mut license = String::new();
    let mut arch = String::new();
    let mut prein = None;
    let mut postin = None;
    let mut requires = Vec::new();
    let mut payload_format = String::from("cpio");
    let mut comp_hint = String::new();

    for i in 0..main_n {
        let e = main_idx + i * 16;
        let tag = read_be_u32(bytes, e)?;
        let rtype = read_be_u32(bytes, e + 4)?;
        let off = read_be_u32(bytes, e + 8)? as usize;
        let cnt = read_be_u32(bytes, e + 12)? as usize;
        match tag {
            RPMTAG_NAME => name = read_rpm_cstr(store, off).unwrap_or_default(),
            RPMTAG_VERSION => version = read_rpm_cstr(store, off).unwrap_or_default(),
            RPMTAG_RELEASE => release = read_rpm_cstr(store, off).unwrap_or_default(),
            RPMTAG_SUMMARY => summary = read_rpm_cstr(store, off).unwrap_or_default(),
            RPMTAG_LICENSE => license = read_rpm_cstr(store, off).unwrap_or_default(),
            RPMTAG_ARCH => arch = read_rpm_cstr(store, off).unwrap_or_default(),
            RPMTAG_PREIN => prein = read_rpm_cstr(store, off),
            RPMTAG_POSTIN => postin = read_rpm_cstr(store, off),
            RPMTAG_PAYLOADFORMAT => {
                if let Some(s) = read_rpm_cstr(store, off) {
                    payload_format = s;
                }
            }
            RPMTAG_PAYLOADCOMPRESSOR => comp_hint = read_rpm_cstr(store, off).unwrap_or_default(),
            RPMTAG_REQUIRENAME if rtype == 8 || rtype == 9 => {
                requires = read_rpm_str_array(store, off, cnt);
            }
            _ => {}
        }
    }

    if name.is_empty() {
        name = lead_name;
    }
    let payload_raw = &bytes[main_end..];
    let payload_compression = CompressionKind::detect(payload_raw, &comp_hint);

    Ok(RpmPackage {
        name,
        version,
        release,
        arch,
        license,
        summary,
        requires,
        prein_script: prein,
        postin_script: postin,
        header_sha256,
        payload_format,
        payload_compression,
        payload_raw,
    })
}

fn parse_hex_u32(b: &[u8]) -> Result<u32, Errno> {
    let s = core::str::from_utf8(b).map_err(|_| Errno::Inval)?;
    u32::from_str_radix(s, 16).map_err(|_| Errno::Inval)
}

/// Parses an uncompressed SVR4 `cpio newc` (`070701` / `070702`) archive stream.
pub fn parse_cpio_newc(cpio: &[u8]) -> Result<Vec<ArchiveEntry>, Errno> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    while pos + 110 <= cpio.len() {
        let magic = &cpio[pos..pos + 6];
        if magic != b"070701" && magic != b"070702" {
            return Err(Errno::Inval);
        }
        let mode = parse_hex_u32(&cpio[pos + 14..pos + 22])?;
        let filesize = parse_hex_u32(&cpio[pos + 54..pos + 62])? as usize;
        let namesize = parse_hex_u32(&cpio[pos + 94..pos + 102])? as usize;

        let name_start = pos + 110;
        let name_end = name_start.checked_add(namesize).ok_or(Errno::Inval)?;
        if name_end > cpio.len() {
            return Err(Errno::Inval);
        }
        let raw_name = cstr_trim(&cpio[name_start..name_end]);
        let data_start = (name_end + 3) & !3;
        let data_end = data_start.checked_add(filesize).ok_or(Errno::Inval)?;
        if data_end > cpio.len() {
            return Err(Errno::Inval);
        }
        if raw_name == "TRAILER!!!" {
            break;
        }
        let path = normalize_unix_path(&raw_name);
        let ftype = mode & 0o170000;
        let payload = &cpio[data_start..data_end];
        if !path.is_empty() {
            let (kind, link_target, data) = if ftype == 0o040000 {
                (ArchiveEntryKind::Directory, None, Vec::new())
            } else if ftype == 0o120000 {
                (
                    ArchiveEntryKind::Symlink,
                    Some(String::from_utf8_lossy(payload).into_owned()),
                    Vec::new(),
                )
            } else {
                (ArchiveEntryKind::File, None, payload.to_vec())
            };
            out.push(ArchiveEntry {
                path,
                kind,
                mode: mode & 0o7777,
                link_target,
                data,
            });
        }
        pos = (data_end + 3) & !3;
    }
    Ok(out)
}

// =============================================================================
// 5. APT RFC-822 `control`/`Packages`, DNF `repomd`/`primary.xml` & DAG SOLVER
// =============================================================================

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoPkgRecord {
    pub name: String,
    pub version: String,
    pub arch: String,
    pub filename: String,
    pub sha256: String,
    pub size: u64,
    pub depends: Vec<String>,
    pub license: String,
    pub description: String,
}

fn parse_dep_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw.split(',') {
        let first_alt = item.split('|').next().unwrap_or("").trim();
        let pkg = first_alt
            .split(|c: char| c.is_whitespace() || c == '(' || c == ':')
            .next()
            .unwrap_or("")
            .trim();
        if !pkg.is_empty() && !out.iter().any(|x| x == pkg) {
            out.push(pkg.to_string());
        }
    }
    out
}

/// Parses a Debian `DEBIAN/control` or single `Packages` RFC-822 stanza.
pub fn parse_deb_control(text: &str) -> RepoPkgRecord {
    let mut rec = RepoPkgRecord::default();
    for line in text.lines() {
        if line.starts_with(' ') || line.starts_with('\t') || line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let val = v.trim();
            match k.trim() {
                "Package" => rec.name = val.to_string(),
                "Version" => rec.version = val.to_string(),
                "Architecture" => rec.arch = val.to_string(),
                "Filename" => rec.filename = val.to_string(),
                "SHA256" => rec.sha256 = val.to_ascii_lowercase(),
                "Size" => rec.size = val.parse().unwrap_or(0),
                "Depends" => rec.depends = parse_dep_list(val),
                "Description" => rec.description = val.to_string(),
                _ => {}
            }
        }
    }
    rec
}

/// Streams a full Debian/Ubuntu `Packages` index to find an exact package name.
pub fn lookup_in_apt_packages(index_text: &str, target: &str) -> Option<RepoPkgRecord> {
    let want = target.trim();
    let mut cur = RepoPkgRecord::default();
    let mut in_match = false;
    for line in index_text.lines() {
        if line.trim().is_empty() {
            if in_match && !cur.filename.is_empty() {
                return Some(cur);
            }
            cur = RepoPkgRecord::default();
            in_match = false;
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key == "Package" {
                in_match = val == want;
                if in_match {
                    cur.name = val.to_string();
                }
            } else if in_match {
                match key {
                    "Version" => cur.version = val.to_string(),
                    "Architecture" => cur.arch = val.to_string(),
                    "Filename" => cur.filename = val.to_string(),
                    "SHA256" => cur.sha256 = val.to_ascii_lowercase(),
                    "Size" => cur.size = val.parse().unwrap_or(0),
                    "Depends" => cur.depends = parse_dep_list(val),
                    "Description" => cur.description = val.to_string(),
                    _ => {}
                }
            }
        }
    }
    if in_match && !cur.filename.is_empty() {
        Some(cur)
    } else {
        None
    }
}

fn extract_xml_tag<'a>(chunk: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}");
    let s = chunk.find(&open)?;
    let after_open = chunk[s..].find('>')? + s + 1;
    let close = format!("</{tag}>");
    let e = chunk[after_open..].find(&close)? + after_open;
    Some(chunk[after_open..e].trim())
}

fn extract_xml_attr<'a>(chunk: &'a str, tag_prefix: &str, attr: &str) -> Option<&'a str> {
    let s = chunk.find(tag_prefix)?;
    let end = chunk[s..].find('>')? + s;
    let elem = &chunk[s..end];
    let pat = format!("{attr}=\"");
    let a = elem.find(&pat)? + pat.len();
    let b = elem[a..].find('"')? + a;
    Some(&elem[a..b])
}

/// Parses RPM `repomd.xml` and returns `(primary_href, primary_sha256)`.
pub fn parse_repomd_primary(repomd_xml: &str) -> Option<(String, String)> {
    let marker = "type=\"primary\"";
    let start = repomd_xml.find(marker)?;
    let end = repomd_xml[start..].find("</data>")? + start;
    let block = &repomd_xml[start..end];
    let href = extract_xml_attr(block, "<location", "href")?.to_string();
    let sha = extract_xml_tag(block, "checksum")?.to_ascii_lowercase();
    Some((href, sha))
}

/// Looks up a package inside RPM `primary.xml` (`Fedora` / `AlmaLinux`), preferring
/// the requested target architecture (`x86_64` / `aarch64` / `noarch`) over multilib `i686`.
pub fn lookup_in_rpm_primary_xml_arch(
    primary_xml: &str,
    target: &str,
    preferred_arch: &str,
) -> Option<RepoPkgRecord> {
    let needle = format!("<name>{}</name>", target.trim());
    let mut search_from = 0usize;
    let mut fallback: Option<RepoPkgRecord> = None;
    while let Some(rel) = primary_xml[search_from..].find(&needle) {
        let name_pos = search_from + rel;
        let pkg_start = primary_xml[..name_pos].rfind("<package ")?;
        let pkg_end = primary_xml[name_pos..].find("</package>")? + name_pos + 10;
        let chunk = &primary_xml[pkg_start..pkg_end];
        let arch = extract_xml_tag(chunk, "arch").unwrap_or("");
        if arch != "src" {
            let ver = extract_xml_attr(chunk, "<version", "ver").unwrap_or("0");
            let rel_s = extract_xml_attr(chunk, "<version", "rel").unwrap_or("1");
            let sha = extract_xml_tag(chunk, "checksum").unwrap_or("").to_ascii_lowercase();
            let href = extract_xml_attr(chunk, "<location", "href").unwrap_or("");
            let size = extract_xml_attr(chunk, "<size", "package")
                .and_then(|s| s.parse().ok())
                .unwrap_or(0);
            let license = extract_xml_tag(chunk, "rpm:license").unwrap_or("");
            let summary = extract_xml_tag(chunk, "summary").unwrap_or("");
            let mut deps = Vec::new();
            if let Some(rs) = chunk.find("<rpm:requires>")
                && let Some(re) = chunk[rs..].find("</rpm:requires>")
            {
                let req_block = &chunk[rs..rs + re];
                let mut rpos = 0usize;
                while let Some(ep) = req_block[rpos..].find("<rpm:entry ") {
                    let abs = rpos + ep;
                    if let Some(dname) = extract_xml_attr(&req_block[abs..], "<rpm:entry", "name")
                        && !dname.starts_with("rpmlib(")
                        && !deps.iter().any(|x| x == dname)
                    {
                        deps.push(dname.to_string());
                    }
                    rpos = abs + 11;
                }
            }
            let rec = RepoPkgRecord {
                name: target.trim().to_string(),
                version: format!("{ver}-{rel_s}"),
                arch: arch.to_string(),
                filename: href.to_string(),
                sha256: sha,
                size,
                depends: deps,
                license: license.to_string(),
                description: summary.to_string(),
            };
            if arch == preferred_arch || arch == "noarch" {
                return Some(rec);
            }
            if fallback.is_none() {
                fallback = Some(rec);
            }
        }
        search_from = pkg_end;
    }
    fallback
}

pub fn lookup_in_rpm_primary_xml(primary_xml: &str, target: &str) -> Option<RepoPkgRecord> {
    lookup_in_rpm_primary_xml_arch(primary_xml, target, "x86_64")
}

/// Deterministic topological dependency DAG resolver (handles cycles safely).
pub fn resolve_dependency_dag(
    root: &str,
    graph: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    let mut visited = BTreeSet::new();
    let mut in_stack = BTreeSet::new();
    let mut order = Vec::new();

    fn dfs(
        node: &str,
        graph: &BTreeMap<String, Vec<String>>,
        visited: &mut BTreeSet<String>,
        in_stack: &mut BTreeSet<String>,
        order: &mut Vec<String>,
    ) {
        if visited.contains(node) || in_stack.contains(node) {
            return;
        }
        in_stack.insert(node.to_string());
        if let Some(deps) = graph.get(node) {
            for d in deps {
                dfs(d, graph, visited, in_stack, order);
            }
        }
        in_stack.remove(node);
        visited.insert(node.to_string());
        order.push(node.to_string());
    }

    dfs(root, graph, &mut visited, &mut in_stack, &mut order);
    order
}

// =============================================================================
// 6. CONTENT-ADDRESSED `AQFS` SHARED RUNTIME LAYERS (ZERO-BLOAT DEDUP)
// =============================================================================

pub const LAYER_GNU_CXX_BASE: &str = "/sys/layers/gnu-cxx-base";
pub const LAYER_NET_TLS_BASE: &str = "/sys/layers/net-tls-base";
pub const LAYER_WAYLAND_UI: &str = "/sys/layers/wayland-ui";

/// Classifies whether a file path belongs to a shared read-only `AQFS` runtime layer.
pub fn classify_shared_layer(unix_path: &str) -> Option<&'static str> {
    let fname = unix_path.rsplit('/').next().unwrap_or(unix_path);
    let is_lib_dir = unix_path.contains("/lib/")
        || unix_path.contains("/lib64/")
        || unix_path.starts_with("/lib/")
        || unix_path.starts_with("/lib64/");
    if !is_lib_dir {
        return None;
    }
    const WAYLAND_PREFIXES: &[&str] = &[
        "libwayland-",
        "libxkbcommon",
        "libEGL",
        "libGLES",
        "libvulkan",
        "libGL",
        "libdrm",
        "libfontconfig",
        "libfreetype",
    ];
    for p in WAYLAND_PREFIXES {
        if fname.starts_with(p) {
            return Some(LAYER_WAYLAND_UI);
        }
    }
    const NET_TLS_PREFIXES: &[&str] = &[
        "libcurl",
        "libssl",
        "libcrypto",
        "libnghttp",
        "libngtcp2",
        "libbrotli",
        "libpsl",
        "libidn2",
        "libunistring",
        "libssh2",
        "librtmp",
        "libldap",
        "liblber",
        "libsasl",
        "libgnutls",
        "libhogweed",
        "libnettle",
        "libgmp",
        "libp11-kit",
        "libtasn1",
        "libffi",
        "libgssapi_krb5",
        "libkrb5",
        "libk5crypto",
        "libcom_err",
        "libkeyutils",
        "libdb-",
    ];
    for p in NET_TLS_PREFIXES {
        if fname.starts_with(p) {
            return Some(LAYER_NET_TLS_BASE);
        }
    }
    const GNU_BASE_PREFIXES: &[&str] = &[
        "ld-linux-",
        "libc.so",
        "libm.so",
        "libgcc_s.so",
        "libstdc++.so",
        "libpthread.so",
        "libdl.so",
        "librt.so",
        "libresolv.so",
        "libz.so",
        "libssl.so",
        "libcrypto.so",
        "libpcre2-",
        "libncurses",
        "libtinfo",
        "libreadline",
        "libzstd.so",
        "liblzma.so",
        "libbz2.so",
        "libcurl.so",
    ];
    for p in GNU_BASE_PREFIXES {
        if fname.starts_with(p) {
            return Some(LAYER_GNU_CXX_BASE);
        }
    }
    None
}

/// Infers required shared layers from package dependency names (`libc6`, `libstdc++6`, etc.).
pub fn infer_layers_from_deps(deps: &[String]) -> Vec<String> {
    let mut layers = BTreeSet::new();
    for d in deps {
        let low = d.to_ascii_lowercase();
        if low.starts_with("libc6")
            || low.starts_with("glibc")
            || low.starts_with("libc.so")
            || low.starts_with("libstdc++")
            || low.starts_with("libgcc")
            || low.starts_with("libm.so")
            || low.starts_with("zlib")
            || low.starts_with("libssl")
            || low.starts_with("libncurses")
            || low.starts_with("libtinfo")
            || low.starts_with("libpcre2")
        {
            layers.insert(LAYER_GNU_CXX_BASE.to_string());
        }
        if low.contains("wayland")
            || low.contains("xkbcommon")
            || low.contains("gtk")
            || low.contains("qt6")
            || low.contains("sdl2")
            || low.contains("vulkan")
        {
            layers.insert(LAYER_WAYLAND_UI.to_string());
        }
    }
    if layers.is_empty() {
        layers.insert(LAYER_GNU_CXX_BASE.to_string());
    }
    layers.into_iter().collect()
}

#[derive(Clone, Debug, Default)]
pub struct CowLayerStore {
    /// `sha256_hex -> (layer_name, canonical_path, byte_size, refcount)`
    pub blocks: BTreeMap<String, (String, String, usize, u32)>,
    pub bytes_deduplicated: u64,
    pub total_unique_bytes: u64,
}

impl CowLayerStore {
    pub fn insert_shared_file(&mut self, layer: &str, path: &str, data: &[u8]) -> String {
        let hash = hex_sha256(data);
        if let Some(entry) = self.blocks.get_mut(&hash) {
            entry.3 = entry.3.saturating_add(1);
            self.bytes_deduplicated = self.bytes_deduplicated.saturating_add(data.len() as u64);
        } else {
            self.total_unique_bytes = self.total_unique_bytes.saturating_add(data.len() as u64);
            self.blocks.insert(
                hash.clone(),
                (layer.to_string(), path.to_string(), data.len(), 1),
            );
        }
        hash
    }
}

// =============================================================================
// 7. AEGIS SCRIPT SANITIZER, `.desktop` PARSER & SPDX OPEN-SOURCE GATE
// =============================================================================

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SanitizedScriptReport {
    pub had_script: bool,
    pub declarative_hooks: Vec<String>,
    pub stripped_commands: Vec<String>,
    pub sandbox_sealed: bool,
}

/// Converts untrusted `.deb` `postinst` / `.rpm` `%post` root scripts into safe
/// declarative Ammqr hooks, stripping privileged or destructive commands.
pub fn sanitize_maintainer_script(script: Option<&str>) -> SanitizedScriptReport {
    let mut rep = SanitizedScriptReport {
        had_script: script.is_some_and(|s| !s.trim().is_empty()),
        declarative_hooks: Vec::new(),
        stripped_commands: Vec::new(),
        sandbox_sealed: true,
    };
    let Some(body) = script else {
        return rep;
    };
    const DANGEROUS: &[&str] = &[
        "insmod",
        "modprobe",
        "rmmod",
        "chmod +s",
        "chmod u+s",
        "chmod 4755",
        "/etc/shadow",
        "/etc/sudoers",
        "systemctl",
        "service ",
        "iptables",
        "curl ",
        "wget ",
        "dd if=",
        "mkfs",
        "chroot",
        "useradd",
        "usermod",
        "chown root",
    ];
    for raw_line in body.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let low = line.to_ascii_lowercase();
        if DANGEROUS.iter().any(|d| low.contains(d)) {
            rep.stripped_commands.push(line.chars().take(72).collect());
        } else if low.contains("update-desktop-database") {
            rep.declarative_hooks.push(String::from("prism.refresh_desktop_entries"));
        } else if low.contains("gtk-update-icon-cache") || low.contains("update-icon-caches") {
            rep.declarative_hooks.push(String::from("prism.refresh_icon_cache"));
        } else if low.contains("ldconfig") {
            rep.declarative_hooks.push(String::from("aqfs.refresh_layer_cache"));
        } else if low.contains("update-alternatives") {
            rep.declarative_hooks.push(String::from("orb.register_bin_symlink"));
        }
    }
    rep.declarative_hooks.sort();
    rep.declarative_hooks.dedup();
    rep
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub categories: String,
    pub terminal: bool,
}

/// Parses a standard FreeDesktop `/usr/share/applications/*.desktop` file.
pub fn parse_desktop_entry(text: &str) -> Option<DesktopEntry> {
    let mut in_section = false;
    let mut out = DesktopEntry::default();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_section = line == "[Desktop Entry]";
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "Name" if out.name.is_empty() => out.name = v.trim().to_string(),
                "Exec" => out.exec = v.trim().to_string(),
                "Icon" => out.icon = v.trim().to_string(),
                "Categories" => out.categories = v.trim().to_string(),
                "Terminal" => out.terminal = v.trim().eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
    }
    if out.name.is_empty() && out.exec.is_empty() {
        None
    } else {
        Some(out)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LicenseVerdict {
    pub spdx: String,
    pub cloud_cacheable: bool,
    pub reason: String,
}

/// Zero-Trust SPDX open-source license filter for `Alchemy Cloud Cache`.
/// Proprietary/non-free packages are strictly rejected from cloud caching and
/// restricted to device-local conversion only.
pub fn classify_spdx_license(raw: &str) -> LicenseVerdict {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return LicenseVerdict {
            spdx: String::from("UNKNOWN"),
            cloud_cacheable: false,
            reason: String::from("Missing license metadata — restricted to device-local conversion."),
        };
    }
    let low = trimmed.to_ascii_lowercase();
    const FORBIDDEN: &[&str] = &[
        "proprietary",
        "unfree",
        "non-free",
        "commercial",
        "all rights reserved",
        "eula",
        "closed-source",
        "restricted",
        "redistributable, no modification",
    ];
    for f in FORBIDDEN {
        if low.contains(f) {
            return LicenseVerdict {
                spdx: String::from("PROPRIETARY"),
                cloud_cacheable: false,
                reason: format!("Proprietary/restricted license ('{f}') cannot be cached on ammqr.org; local conversion allowed."),
            };
        }
    }
    const ALLOWED: &[(&str, &str)] = &[
        ("apache-2.0", "Apache-2.0"),
        ("apache 2", "Apache-2.0"),
        ("apache license, version 2", "Apache-2.0"),
        ("apache", "Apache-2.0"),
        ("mit", "MIT"),
        ("expat", "MIT"),
        ("isc", "ISC"),
        ("bsd-3-clause", "BSD-3-Clause"),
        ("bsd-2-clause", "BSD-2-Clause"),
        ("bsd", "BSD"),
        ("gpl-3", "GPL-3.0"),
        ("gplv3", "GPL-3.0"),
        ("gpl-2", "GPL-2.0"),
        ("gplv2", "GPL-2.0"),
        ("gpl", "GPL"),
        ("lgpl", "LGPL"),
        ("mpl-2", "MPL-2.0"),
        ("zlib", "Zlib"),
        ("unlicense", "Unlicense"),
        ("cc0", "CC0-1.0"),
        ("curl", "curl"),
        ("vim", "Vim"),
        ("artistic", "Artistic-2.0"),
        ("psf", "PSF-2.0"),
        ("python", "PSF-2.0"),
        ("public domain", "Unlicense"),
        ("public-domain", "Unlicense"),
    ];
    for &(needle, norm) in ALLOWED {
        if low.contains(needle) {
            return LicenseVerdict {
                spdx: norm.to_string(),
                cloud_cacheable: true,
                reason: format!("Verified OSI open-source license ({norm}) eligible for Zero-Trust Alchemy Cloud Cache."),
            };
        }
    }
    LicenseVerdict {
        spdx: trimmed.chars().take(40).collect(),
        cloud_cacheable: false,
        reason: String::from("Unrecognized license — defaulting to device-local conversion only."),
    }
}

// =============================================================================
// 8. DETERMINISTIC `AQP2` FILE-TABLE PACKER & `AQFSIMG1` VIRTIO-BLK FORMAT
// =============================================================================

pub const ALCHEMY_AQP2_MAGIC: [u8; 4] = *b"AQP2";
pub const AQFS_IMG_MAGIC: [u8; 8] = *b"AQFSIMG1";

#[derive(Clone, Debug)]
pub struct PackedFile {
    pub path: String,
    pub mode: u32,
    pub is_symlink: bool,
    pub data: Vec<u8>,
}

/// Packs an arbitrary file tree (binaries, `.desktop`, themes, symlink targets)
/// into a deterministic binary payload (`AQFT` file-table format) embeddable inside `.aqp` v2.
pub fn encode_file_table(files: &[PackedFile]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"AQFT");
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    for f in files {
        let pb = f.path.as_bytes();
        out.extend_from_slice(&(pb.len() as u32).to_le_bytes());
        out.extend_from_slice(&f.mode.to_le_bytes());
        out.push(if f.is_symlink { 1 } else { 0 });
        out.extend_from_slice(&(f.data.len() as u32).to_le_bytes());
        out.extend_from_slice(pb);
        out.extend_from_slice(&f.data);
    }
    out
}

/// Decodes an `AQFT` file-table payload back into files & symlinks.
pub fn decode_file_table(bytes: &[u8]) -> Result<Vec<PackedFile>, Errno> {
    if bytes.len() < 8 || &bytes[0..4] != b"AQFT" {
        return Err(Errno::Inval);
    }
    let count = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let mut pos = 8usize;
    let mut out = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        if pos + 13 > bytes.len() {
            return Err(Errno::Inval);
        }
        let plen = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let mode =
            u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]);
        let is_symlink = bytes[pos + 8] != 0;
        let dlen = u32::from_le_bytes([
            bytes[pos + 9],
            bytes[pos + 10],
            bytes[pos + 11],
            bytes[pos + 12],
        ]) as usize;
        pos += 13;
        let pend = pos.checked_add(plen).ok_or(Errno::Inval)?;
        let dend = pend.checked_add(dlen).ok_or(Errno::Inval)?;
        if dend > bytes.len() {
            return Err(Errno::Inval);
        }
        let path = core::str::from_utf8(&bytes[pos..pend])
            .map_err(|_| Errno::Inval)?
            .to_string();
        let data = bytes[pend..dend].to_vec();
        out.push(PackedFile {
            path,
            mode,
            is_symlink,
            data,
        });
        pos = dend;
    }
    Ok(out)
}

/// Builds a complete `.aqp` v2 binary (`AQP2` + manifest + `AQFT` payload).
pub fn pack_alchemy_aqp2(manifest_toml_or_json: &str, files: &[PackedFile]) -> Vec<u8> {
    let payload = encode_file_table(files);
    let mbytes = manifest_toml_or_json.as_bytes();
    let mut out = Vec::with_capacity(16 + mbytes.len() + payload.len());
    out.extend_from_slice(&ALCHEMY_AQP2_MAGIC);
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(mbytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(mbytes);
    out.extend_from_slice(&payload);
    out
}

/// Unpacks an `.aqp` v2 archive into `(manifest_str, files)`.
pub fn unpack_alchemy_aqp2(bytes: &[u8]) -> Result<(String, Vec<PackedFile>), Errno> {
    if bytes.len() < 16 || &bytes[0..4] != b"AQP2" {
        return Err(Errno::Inval);
    }
    let mlen = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let plen = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let m_end = 16usize.checked_add(mlen).ok_or(Errno::Inval)?;
    let p_end = m_end.checked_add(plen).ok_or(Errno::Inval)?;
    if p_end > bytes.len() {
        return Err(Errno::Inval);
    }
    let manifest = core::str::from_utf8(&bytes[16..m_end])
        .map_err(|_| Errno::Inval)?
        .to_string();
    let files = decode_file_table(&bytes[m_end..p_end])?;
    Ok((manifest, files))
}

/// Sector-aligned `AQFSIMG1` index entry for zero-boot-RAM VirtIO-Blk on-demand loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AqfsImgEntry {
    pub path: String,
    pub mode: u32,
    pub is_symlink: bool,
    pub data_offset: u64,
    pub data_len: u64,
}

/// Encodes files into a 512-byte sector-aligned `AQFSIMG1` image suitable for
/// direct VirtIO-Blk mounting in QEMU (header + directory table in first sectors,
/// file payloads aligned on 512-byte sector boundaries for zero-copy on-demand reads).
pub fn build_aqfs_img(files: &[PackedFile]) -> Vec<u8> {
    // Pass 1: compute directory table size
    let mut dir_bytes = Vec::new();
    // Placeholder offsets filled in Pass 2
    let mut header_size = 32usize; // magic(8) + version(4) + count(4) + dir_len(8) + total_bytes(8)
    for f in files {
        header_size += 4 + 4 + 1 + 8 + 8 + f.path.len();
    }
    let first_data_off = ((header_size + 511) & !511) as u64;
    let mut cur_off = first_data_off;
    let mut offsets = Vec::with_capacity(files.len());
    for f in files {
        offsets.push(cur_off);
        cur_off += ((f.data.len() as u64) + 511) & !511;
    }
    for (f, &off) in files.iter().zip(offsets.iter()) {
        let pb = f.path.as_bytes();
        dir_bytes.extend_from_slice(&(pb.len() as u32).to_le_bytes());
        dir_bytes.extend_from_slice(&f.mode.to_le_bytes());
        dir_bytes.push(if f.is_symlink { 1 } else { 0 });
        dir_bytes.extend_from_slice(&off.to_le_bytes());
        dir_bytes.extend_from_slice(&(f.data.len() as u64).to_le_bytes());
        dir_bytes.extend_from_slice(pb);
    }

    let mut img = vec![0u8; cur_off as usize];
    img[0..8].copy_from_slice(&AQFS_IMG_MAGIC);
    img[8..12].copy_from_slice(&1u32.to_le_bytes());
    img[12..16].copy_from_slice(&(files.len() as u32).to_le_bytes());
    img[16..24].copy_from_slice(&(dir_bytes.len() as u64).to_le_bytes());
    img[24..32].copy_from_slice(&cur_off.to_le_bytes());
    img[32..32 + dir_bytes.len()].copy_from_slice(&dir_bytes);

    for (f, &off) in files.iter().zip(offsets.iter()) {
        let s = off as usize;
        img[s..s + f.data.len()].copy_from_slice(&f.data);
    }
    img
}

/// Parses the `AQFSIMG1` superblock header (`(entry_count, dir_len, total_bytes)`).
pub fn parse_aqfs_img_header(sector0: &[u8]) -> Result<(u32, u64, u64), Errno> {
    if sector0.len() < 32 || sector0[0..8] != AQFS_IMG_MAGIC {
        return Err(Errno::Inval);
    }
    let count = u32::from_le_bytes([sector0[12], sector0[13], sector0[14], sector0[15]]);
    let dir_len = u64::from_le_bytes(sector0[16..24].try_into().map_err(|_| Errno::Inval)?);
    let total = u64::from_le_bytes(sector0[24..32].try_into().map_err(|_| Errno::Inval)?);
    Ok((count, dir_len, total))
}

/// Parses the `AQFSIMG1` directory table bytes (`image[32 .. 32 + dir_len]`).
pub fn parse_aqfs_img_directory(count: u32, dir_bytes: &[u8]) -> Result<Vec<AqfsImgEntry>, Errno> {
    let mut pos = 0usize;
    let mut out = Vec::with_capacity((count as usize).min(4096));
    for _ in 0..count {
        if pos + 25 > dir_bytes.len() {
            return Err(Errno::Inval);
        }
        let plen = u32::from_le_bytes([
            dir_bytes[pos],
            dir_bytes[pos + 1],
            dir_bytes[pos + 2],
            dir_bytes[pos + 3],
        ]) as usize;
        let mode = u32::from_le_bytes([
            dir_bytes[pos + 4],
            dir_bytes[pos + 5],
            dir_bytes[pos + 6],
            dir_bytes[pos + 7],
        ]);
        let is_symlink = dir_bytes[pos + 8] != 0;
        let data_offset = u64::from_le_bytes(
            dir_bytes[pos + 9..pos + 17]
                .try_into()
                .map_err(|_| Errno::Inval)?,
        );
        let data_len = u64::from_le_bytes(
            dir_bytes[pos + 17..pos + 25]
                .try_into()
                .map_err(|_| Errno::Inval)?,
        );
        pos += 25;
        let pend = pos.checked_add(plen).ok_or(Errno::Inval)?;
        if pend > dir_bytes.len() {
            return Err(Errno::Inval);
        }
        let path = core::str::from_utf8(&dir_bytes[pos..pend])
            .map_err(|_| Errno::Inval)?
            .to_string();
        out.push(AqfsImgEntry {
            path,
            mode,
            is_symlink,
            data_offset,
            data_len,
        });
        pos = pend;
    }
    Ok(out)
}

// =============================================================================
// 9. TEST SYNTHESIZERS & COMPREHENSIVE UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn build_ar_member(name: &str, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let hdr = format!("{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", name, 0, 0, 0, 100644, data.len());
        out.extend_from_slice(hdr.as_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(b'\n');
        }
        out
    }

    fn build_tar_file(name: &str, data: &[u8]) -> Vec<u8> {
        let mut hdr = [0u8; 512];
        let nb = name.as_bytes();
        hdr[..nb.len()].copy_from_slice(nb);
        hdr[100..107].copy_from_slice(b"0000755");
        let sz = format!("{:011o}", data.len());
        hdr[124..135].copy_from_slice(sz.as_bytes());
        hdr[156] = b'0';
        hdr[257..263].copy_from_slice(b"ustar\0");
        let mut out = hdr.to_vec();
        out.extend_from_slice(data);
        let pad = (512 - (data.len() % 512)) % 512;
        out.extend(core::iter::repeat_n(0u8, pad));
        out.extend(core::iter::repeat_n(0u8, 1024));
        out
    }

    fn build_cpio_file(name: &str, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let namesize = name.len() + 1;
        let hdr = format!(
            "070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
            1, 0o100755, 0, 0, 1, 0, data.len(), 0, 0, 0, 0, namesize, 0
        );
        out.extend_from_slice(hdr.as_bytes());
        out.extend_from_slice(name.as_bytes());
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out.extend_from_slice(data);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let tr = "TRAILER!!!";
        let thdr = format!(
            "070701{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}{:08x}",
            0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, tr.len() + 1, 0
        );
        out.extend_from_slice(thdr.as_bytes());
        out.extend_from_slice(tr.as_bytes());
        out.push(0);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        out
    }

    fn build_minimal_rpm(name: &str, ver: &str, lic: &str, postin: &str, cpio: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; 96];
        out[0..4].copy_from_slice(&RPM_LEAD_MAGIC);
        out[4] = 3;
        out[10..10 + name.len()].copy_from_slice(name.as_bytes());

        // Minimal empty signature header (0 entries, 0 store bytes)
        out.extend_from_slice(&[0x8E, 0xAD, 0xE8, 0x01, 0, 0, 0, 0]);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        while out.len() % 8 != 0 {
            out.push(0);
        }

        // Main header with NAME, VERSION, RELEASE, LICENSE, ARCH, POSTIN
        let mut store = Vec::new();
        let mut tags: Vec<(u32, u32, u32, u32)> = Vec::new();
        for (tag, val) in [
            (RPMTAG_NAME, name),
            (RPMTAG_VERSION, ver),
            (RPMTAG_RELEASE, "1.fc43"),
            (RPMTAG_LICENSE, lic),
            (RPMTAG_ARCH, "x86_64"),
            (RPMTAG_POSTIN, postin),
        ] {
            let off = store.len() as u32;
            store.extend_from_slice(val.as_bytes());
            store.push(0);
            tags.push((tag, 6, off, 1));
        }
        out.extend_from_slice(&[0x8E, 0xAD, 0xE8, 0x01, 0, 0, 0, 0]);
        out.extend_from_slice(&(tags.len() as u32).to_be_bytes());
        out.extend_from_slice(&(store.len() as u32).to_be_bytes());
        for (t, ty, o, c) in tags {
            out.extend_from_slice(&t.to_be_bytes());
            out.extend_from_slice(&ty.to_be_bytes());
            out.extend_from_slice(&o.to_be_bytes());
            out.extend_from_slice(&c.to_be_bytes());
        }
        out.extend_from_slice(&store);
        out.extend_from_slice(cpio);
        out
    }

    #[test]
    fn deb_ar_tar_and_rpm_cpio_parsers_roundtrip() {
        // 1. Test real .deb ar + control.tar + data.tar parsing
        let ctrl_tar = build_tar_file(
            "./control",
            b"Package: btop\nVersion: 1.4.0-1\nArchitecture: amd64\nDepends: libc6 (>= 2.38), libstdc++6 (>= 14), libgcc-s1\nDescription: Modern resource monitor\n",
        );
        let data_tar = build_tar_file("./usr/bin/btop", b"\x7FELF_REAL_BTOP");
        let mut deb = AR_MAGIC.to_vec();
        deb.extend_from_slice(&build_ar_member("debian-binary", b"2.0\n"));
        deb.extend_from_slice(&build_ar_member("control.tar", &ctrl_tar));
        deb.extend_from_slice(&build_ar_member("data.tar", &data_tar));

        let parsed_deb = parse_deb_archive(&deb).expect("parse deb");
        assert_eq!(parsed_deb.debian_binary, "2.0");
        let c_entries = parse_tar_entries(parsed_deb.control_data).expect("parse control.tar");
        let meta = parse_deb_control(core::str::from_utf8(&c_entries[0].data).unwrap());
        assert_eq!(meta.name, "btop");
        assert_eq!(meta.depends, vec!["libc6", "libstdc++6", "libgcc-s1"]);
        let d_entries = parse_tar_entries(parsed_deb.data_payload).expect("parse data.tar");
        assert_eq!(d_entries[0].path, "/usr/bin/btop");

        // 2. Test real .rpm header + cpio newc parser
        let cpio = build_cpio_file("./usr/bin/btop", b"\x7FELF_FEDORA_BTOP");
        let rpm = build_minimal_rpm(
            "btop",
            "1.4.0",
            "Apache-2.0 AND ISC AND MIT",
            "update-desktop-database\nchmod +s /usr/bin/evil",
            &cpio,
        );
        let prpm = parse_rpm_package(&rpm).expect("parse rpm");
        assert_eq!(prpm.name, "btop");
        assert_eq!(prpm.license, "Apache-2.0 AND ISC AND MIT");
        let cpio_entries = parse_cpio_newc(prpm.payload_raw).expect("parse cpio");
        assert_eq!(cpio_entries[0].path, "/usr/bin/btop");

        // 3. Test Aegis script sanitizer + SPDX license gate + CoW layer dedup
        let san = sanitize_maintainer_script(prpm.postin_script.as_deref());
        assert_eq!(san.stripped_commands.len(), 1);
        assert!(san.declarative_hooks.contains(&String::from("prism.refresh_desktop_entries")));

        assert!(classify_spdx_license(&prpm.license).cloud_cacheable);
        assert!(!classify_spdx_license("Proprietary EULA").cloud_cacheable);
        assert_eq!(
            classify_shared_layer("/lib/x86_64-linux-gnu/libc.so.6"),
            Some(LAYER_GNU_CXX_BASE)
        );
        assert_eq!(
            classify_shared_layer("/usr/lib/x86_64-linux-gnu/libwayland-client.so.0"),
            Some(LAYER_WAYLAND_UI)
        );

        let mut cow = CowLayerStore::default();
        let h1 = cow.insert_shared_file(LAYER_GNU_CXX_BASE, "/lib/libc.so.6", b"LIBC_BYTES");
        let h2 = cow.insert_shared_file(LAYER_GNU_CXX_BASE, "/lib/libc.so.6", b"LIBC_BYTES");
        assert_eq!(h1, h2);
        assert_eq!(cow.bytes_deduplicated, 10);

        // 4. Test AQP2 + AQFSIMG1 roundtrip
        let files = vec![PackedFile {
            path: String::from("/usr/bin/btop"),
            mode: 0o755,
            is_symlink: false,
            data: b"\x7FELF_BTOP".to_vec(),
        }];
        let aqp = pack_alchemy_aqp2("name = \"btop\"\n", &files);
        let (m, unpacked) = unpack_alchemy_aqp2(&aqp).expect("unpack aqp2");
        assert!(m.contains("btop"));
        assert_eq!(unpacked[0].data, b"\x7FELF_BTOP");

        let img = build_aqfs_img(&files);
        let (cnt, dlen, _) = parse_aqfs_img_header(&img[..512]).expect("aqfs hdr");
        let dir = parse_aqfs_img_directory(cnt, &img[32..32 + dlen as usize]).expect("aqfs dir");
        assert_eq!(dir[0].path, "/usr/bin/btop");
        assert_eq!(
            &img[dir[0].data_offset as usize..(dir[0].data_offset + dir[0].data_len) as usize],
            b"\x7FELF_BTOP"
        );
    }
}
