// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Real OLE2 Compound File Binary (CFB, `D0CF11E0A1B11AE1`) reader and Windows Installer (`.msi`)
//! database inspector.
//!
//! Everything here is derived from bytes: the CFB header, FAT / mini-FAT chains, directory entries,
//! the root-storage CLSID (`{000C1084-0000-0000-C000-000000000046}` marks an MSI package), the
//! `\x05SummaryInformation` property set (subject, author, template platform) and the MSI
//! `_StringPool` / `_StringData` / `Property` table streams (ProductName, ProductVersion,
//! Manufacturer, ProductCode, ...).  Nothing is decided by file name.
//!
//! Limits: only the `Property` table and the `Icon.*` binary streams are decoded; the rest of the
//! installer database (File, Component, Registry ...) is not interpreted and no installer action
//! is ever executed.
//!
//! The `build_msi_fixture` builder at the bottom writes a *structurally valid* CFB/MSI container
//! (FAT, directory, mini stream, mini FAT, MSI stream-name encoding).  It exists for unit tests and
//! is never used by any launch path.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

pub const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Root-storage CLSID of a Windows Installer package: `{000C1084-0000-0000-C000-000000000046}`.
pub const MSI_CLSID: [u8; 16] = [
    0x84, 0x10, 0x0C, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

const ENDOFCHAIN: u32 = 0xFFFF_FFFE;
const FREESECT: u32 = 0xFFFF_FFFF;
const MAXREGSECT: u32 = 0xFFFF_FFFA;
const MAX_STREAM_BYTES: usize = 96 * 1024 * 1024;

fn rd_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn rd_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn rd_u64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

/// One CFB directory entry (storage, stream or root).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CfbDirEntry {
    pub name: String,
    /// 1 = storage, 2 = stream, 5 = root storage.
    pub kind: u8,
    pub start_sector: u32,
    pub size: u64,
    pub clsid: [u8; 16],
}

/// Parsed Compound File (borrowed bytes + decoded FAT / directory / mini stream).
pub struct Cfb<'a> {
    bytes: &'a [u8],
    sector_size: usize,
    fat: Vec<u32>,
    mini_cutoff: u32,
    mini_fat: Vec<u32>,
    mini_stream: Vec<u8>,
    pub entries: Vec<CfbDirEntry>,
}

impl<'a> Cfb<'a> {
    /// Cheap structural check (magic + byte order + sector shifts) without decoding anything.
    pub fn looks_like_cfb(bytes: &[u8]) -> bool {
        bytes.len() >= 512
            && bytes[..8] == CFB_MAGIC
            && rd_u16(bytes, 0x1C) == Some(0xFFFE)
            && matches!(rd_u16(bytes, 0x1E), Some(9) | Some(12))
            && rd_u16(bytes, 0x20) == Some(6)
    }

    pub fn parse(bytes: &'a [u8]) -> Option<Cfb<'a>> {
        if !Self::looks_like_cfb(bytes) {
            return None;
        }
        let shift = rd_u16(bytes, 0x1E)?;
        let sector_size = 1usize << shift;
        let num_fat = rd_u32(bytes, 0x2C)? as usize;
        let first_dir = rd_u32(bytes, 0x30)?;
        let mini_cutoff = rd_u32(bytes, 0x38)?;
        let first_minifat = rd_u32(bytes, 0x3C)?;
        let first_difat = rd_u32(bytes, 0x44)?;
        let num_difat = rd_u32(bytes, 0x48)? as usize;
        if num_fat == 0 || num_fat > 16_384 || num_difat > 16_384 {
            return None;
        }

        let mut me = Cfb {
            bytes,
            sector_size,
            fat: Vec::new(),
            mini_cutoff,
            mini_fat: Vec::new(),
            mini_stream: Vec::new(),
            entries: Vec::new(),
        };

        // DIFAT: 109 header slots, then optional chained DIFAT sectors.
        let mut fat_sectors: Vec<u32> = Vec::new();
        for i in 0..109usize {
            let sid = rd_u32(bytes, 0x4C + i * 4)?;
            if sid <= MAXREGSECT {
                fat_sectors.push(sid);
            }
        }
        let mut next = first_difat;
        let mut guard = 0usize;
        while next <= MAXREGSECT && guard < num_difat.max(1) + 1 {
            let sec = me.sector(next)?;
            let per = sector_size / 4 - 1;
            for i in 0..per {
                let sid = rd_u32(sec, i * 4)?;
                if sid <= MAXREGSECT {
                    fat_sectors.push(sid);
                }
            }
            next = rd_u32(sec, per * 4)?;
            guard += 1;
        }
        fat_sectors.truncate(num_fat);
        let mut fat = Vec::with_capacity(fat_sectors.len() * sector_size / 4);
        for sid in &fat_sectors {
            let sec = me.sector(*sid)?;
            for i in 0..(sec.len() / 4) {
                fat.push(rd_u32(sec, i * 4)?);
            }
        }
        me.fat = fat;

        // Directory.
        let dir_bytes = me.read_chain(first_dir)?;
        let mut entries = Vec::new();
        for chunk in dir_bytes.as_chunks::<128>().0 {
            let kind = chunk[66];
            if kind == 0 {
                entries.push(CfbDirEntry { name: String::new(), kind: 0, start_sector: 0, size: 0, clsid: [0; 16] });
                continue;
            }
            let name_len = (rd_u16(chunk, 64)? as usize).min(64);
            let units: Vec<u16> = (0..name_len.saturating_sub(2) / 2)
                .filter_map(|i| rd_u16(chunk, i * 2))
                .collect();
            let name = String::from_utf16_lossy(&units);
            let mut clsid = [0u8; 16];
            clsid.copy_from_slice(&chunk[80..96]);
            let start_sector = rd_u32(chunk, 116)?;
            let mut size = rd_u64(chunk, 120)?;
            if sector_size == 512 {
                size &= 0xFFFF_FFFF;
            }
            entries.push(CfbDirEntry { name, kind, start_sector, size, clsid });
        }
        let root = entries.first()?;
        if root.kind != 5 {
            return None;
        }
        let root_start = root.start_sector;
        let root_size = root.size as usize;
        me.entries = entries;

        // Mini FAT + mini stream.
        if first_minifat <= MAXREGSECT {
            let mf = me.read_chain(first_minifat)?;
            me.mini_fat = (0..mf.len() / 4).filter_map(|i| rd_u32(&mf, i * 4)).collect();
        }
        if root_start <= MAXREGSECT && root_size > 0 {
            let mut ms = me.read_chain(root_start)?;
            ms.truncate(root_size);
            me.mini_stream = ms;
        }
        Some(me)
    }

    fn sector(&self, sid: u32) -> Option<&'a [u8]> {
        let off = (sid as usize).checked_add(1)?.checked_mul(self.sector_size)?;
        if off >= self.bytes.len() {
            return None;
        }
        let end = off.checked_add(self.sector_size)?.min(self.bytes.len());
        self.bytes.get(off..end)
    }

    fn read_chain(&self, start: u32) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut sid = start;
        let mut steps = 0usize;
        while sid != ENDOFCHAIN {
            if sid > MAXREGSECT || steps > self.fat.len() + 1 {
                return None;
            }
            out.extend_from_slice(self.sector(sid)?);
            if out.len() > MAX_STREAM_BYTES {
                return None;
            }
            sid = *self.fat.get(sid as usize)?;
            steps += 1;
        }
        Some(out)
    }

    fn read_mini_chain(&self, start: u32, size: usize) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut sid = start;
        let mut steps = 0usize;
        while sid != ENDOFCHAIN && out.len() < size {
            if sid > MAXREGSECT || steps > self.mini_fat.len() + 1 {
                return None;
            }
            let off = (sid as usize).checked_mul(64)?;
            out.extend_from_slice(self.mini_stream.get(off..off.checked_add(64)?)?);
            sid = *self.mini_fat.get(sid as usize)?;
            steps += 1;
        }
        out.truncate(size);
        Some(out)
    }

    pub fn root_clsid(&self) -> [u8; 16] {
        self.entries.first().map(|e| e.clsid).unwrap_or([0; 16])
    }

    pub fn has_stream(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.kind == 2 && e.name == name)
    }

    pub fn stream_names(&self) -> Vec<&str> {
        self.entries.iter().filter(|e| e.kind == 2).map(|e| e.name.as_str()).collect()
    }

    pub fn read_stream(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.entries.iter().find(|e| e.kind == 2 && e.name == name)?;
        let size = e.size as usize;
        if size > MAX_STREAM_BYTES {
            return None;
        }
        if e.size < u64::from(self.mini_cutoff) {
            self.read_mini_chain(e.start_sector, size)
        } else {
            let mut v = self.read_chain(e.start_sector)?;
            v.truncate(size);
            Some(v)
        }
    }
}

// =============================================================================
// MSI stream-name encoding (libmsi `encode_streamname`)
// =============================================================================

fn mime_of(ch: char) -> Option<u32> {
    match ch {
        '0'..='9' => Some(ch as u32 - '0' as u32),
        'A'..='Z' => Some(ch as u32 - 'A' as u32 + 10),
        'a'..='z' => Some(ch as u32 - 'a' as u32 + 36),
        '.' => Some(62),
        '_' => Some(63),
        _ => None,
    }
}

fn mime_to_char(v: u32) -> char {
    match v {
        0..=9 => (b'0' + v as u8) as char,
        10..=35 => (b'A' + (v - 10) as u8) as char,
        36..=61 => (b'a' + (v - 36) as u8) as char,
        62 => '.',
        _ => '_',
    }
}

/// Encodes an MSI table / system stream name (`Property`, `_StringPool` ...) into CFB stream-name form.
pub fn encode_msi_stream_name(name: &str, is_table: bool) -> String {
    let mut units: Vec<u16> = Vec::new();
    if is_table {
        units.push(0x4840);
    }
    let chars: Vec<char> = name.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        i += 1;
        let mut code = ch as u32;
        if let Some(v1) = mime_of(ch) {
            code = 0x3800 + v1;
            if let Some(&c2) = chars.get(i)
                && let Some(v2) = mime_of(c2)
            {
                code += (v2 + 1) << 6;
                i += 1;
            }
        }
        units.push(code as u16);
    }
    String::from_utf16_lossy(&units)
}

/// Decodes a CFB stream name produced by [`encode_msi_stream_name`]; returns `(is_table, name)`.
pub fn decode_msi_stream_name(raw: &str) -> (bool, String) {
    let mut out = String::new();
    let mut is_table = false;
    for (idx, u) in raw.encode_utf16().enumerate() {
        let c = u32::from(u);
        if idx == 0 && c == 0x4840 {
            is_table = true;
        } else if (0x3800..0x4840).contains(&c) {
            let v = c - 0x3800;
            out.push(mime_to_char(v & 0x3F));
            let hi = v >> 6;
            if hi > 0 {
                out.push(mime_to_char(hi - 1));
            }
        } else if let Some(ch) = char::from_u32(c) {
            out.push(ch);
        }
    }
    (is_table, out)
}

// =============================================================================
// MSI inspection
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsiPlatform {
    X86,
    X64,
    Arm64,
    Neutral,
}

impl MsiPlatform {
    pub fn label(self) -> &'static str {
        match self {
            Self::X86 => "x86 (Intel)",
            Self::X64 => "x64",
            Self::Arm64 => "ARM64",
            Self::Neutral => "platform-neutral",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MsiSummary {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub author: Option<String>,
    pub comments: Option<String>,
    pub template: Option<String>,
    pub revision: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MsiInfo {
    pub summary: MsiSummary,
    pub platform: MsiPlatform,
    pub product_name: Option<String>,
    pub product_version: Option<String>,
    pub manufacturer: Option<String>,
    pub product_code: Option<String>,
    pub upgrade_code: Option<String>,
    pub arp_icon_key: Option<String>,
    pub has_digital_signature: bool,
    /// Raw `.ico` file bytes of the product icon (`Icon` table binary stream), when present.
    pub icon_ico: Option<Vec<u8>>,
    pub properties: Vec<(String, String)>,
}

fn decode_bytes_text(b: &[u8]) -> String {
    match core::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// Parses an `\x05SummaryInformation` OLE property-set stream.
pub fn parse_summary_information(s: &[u8]) -> Option<MsiSummary> {
    if rd_u16(s, 0)? != 0xFFFE {
        return None;
    }
    let nsets = rd_u32(s, 24)?;
    if nsets == 0 {
        return None;
    }
    let set_off = rd_u32(s, 28 + 16)? as usize;
    let nprops = rd_u32(s, set_off.checked_add(4)?)? as usize;
    let mut out = MsiSummary::default();
    for i in 0..nprops.min(64) {
        let pe = set_off.checked_add(8 + i * 8)?;
        let pid = rd_u32(s, pe)?;
        let poff = set_off.checked_add(rd_u32(s, pe + 4)? as usize)?;
        let vt = rd_u16(s, poff)?;
        let text = match vt {
            30 => {
                let len = rd_u32(s, poff + 4)? as usize;
                let raw = s.get(poff + 8..poff.checked_add(8)?.checked_add(len)?)?;
                let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
                Some(decode_bytes_text(&raw[..end]))
            }
            31 => {
                let chars = rd_u32(s, poff + 4)? as usize;
                let raw = s.get(poff + 8..poff.checked_add(8)?.checked_add(chars.checked_mul(2)?)?)?;
                let units: Vec<u16> = raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
                Some(String::from_utf16_lossy(&units))
            }
            _ => None,
        };
        match (pid, text) {
            (2, t) => out.title = t,
            (3, t) => out.subject = t,
            (4, t) => out.author = t,
            (6, t) => out.comments = t,
            (7, t) => out.template = t,
            (9, t) => out.revision = t,
            _ => {}
        }
    }
    Some(out)
}

fn platform_from_template(t: Option<&str>) -> MsiPlatform {
    let Some(t) = t else { return MsiPlatform::Neutral };
    let plat = t.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    // A template may list several platforms (`Intel,x64`); the first wins.
    let first = plat.split(',').next().unwrap_or("");
    match first {
        "intel" | "x86" => MsiPlatform::X86,
        "x64" | "amd64" => MsiPlatform::X64,
        "arm64" => MsiPlatform::Arm64,
        _ => MsiPlatform::Neutral,
    }
}

struct StringPool {
    strings: Vec<String>,
    long_refs: bool,
}

fn parse_string_pool(pool: &[u8], data: &[u8]) -> Option<StringPool> {
    let hdr_hi = rd_u16(pool, 2)?;
    let long_refs = (hdr_hi & 0x8000) != 0;
    let mut strings: Vec<String> = Vec::new();
    strings.push(String::new()); // id 0 = null string
    let mut off = 4usize;
    let mut dpos = 0usize;
    while off + 4 <= pool.len() && strings.len() < 200_000 {
        let mut len = rd_u16(pool, off)? as usize;
        let refs = rd_u16(pool, off + 2)?;
        off += 4;
        if len == 0 && refs != 0 {
            // Large string: the next dword holds the real byte length.
            len = rd_u32(pool, off)? as usize;
            off += 4;
        }
        let end = dpos.checked_add(len)?;
        let s = data.get(dpos..end).map(decode_bytes_text).unwrap_or_default();
        strings.push(s);
        dpos = end;
    }
    Some(StringPool { strings, long_refs })
}

fn read_strref(col: &[u8], i: usize, long_refs: bool) -> Option<usize> {
    if long_refs {
        let b = col.get(i * 3..i * 3 + 3)?;
        Some(b[0] as usize | (b[1] as usize) << 8 | (b[2] as usize) << 16)
    } else {
        Some(rd_u16(col, i * 2)? as usize)
    }
}

fn read_property_table(cfb: &Cfb<'_>) -> Vec<(String, String)> {
    let pool_raw = cfb.read_stream(&encode_msi_stream_name("_StringPool", true));
    let data_raw = cfb.read_stream(&encode_msi_stream_name("_StringData", true));
    let prop_raw = cfb.read_stream(&encode_msi_stream_name("Property", true));
    let (Some(pool_raw), Some(data_raw), Some(prop_raw)) = (pool_raw, data_raw, prop_raw) else {
        return Vec::new();
    };
    let Some(pool) = parse_string_pool(&pool_raw, &data_raw) else {
        return Vec::new();
    };
    let w = if pool.long_refs { 3 } else { 2 };
    let rows = prop_raw.len() / (2 * w);
    let col1 = &prop_raw[..rows * w];
    let col2 = &prop_raw[rows * w..rows * 2 * w];
    let mut out = Vec::new();
    for i in 0..rows {
        let (Some(k), Some(v)) = (read_strref(col1, i, pool.long_refs), read_strref(col2, i, pool.long_refs)) else {
            break;
        };
        let (Some(key), Some(val)) = (pool.strings.get(k), pool.strings.get(v)) else {
            continue;
        };
        if !key.is_empty() {
            out.push((key.clone(), val.clone()));
        }
    }
    out
}

/// Returns `Some(MsiInfo)` only when the bytes are a CFB whose root CLSID is the Windows Installer
/// package class (not just any OLE2 document).
pub fn parse_msi(bytes: &[u8]) -> Option<MsiInfo> {
    let cfb = Cfb::parse(bytes)?;
    if cfb.root_clsid() != MSI_CLSID {
        return None;
    }
    let summary = cfb
        .read_stream("\u{5}SummaryInformation")
        .and_then(|s| parse_summary_information(&s))
        .unwrap_or_default();
    let props = read_property_table(&cfb);
    let get = |k: &str| props.iter().find(|(pk, _)| pk == k).map(|(_, v)| v.clone()).filter(|v| !v.is_empty());
    let arp_icon_key = get("ARPPRODUCTICON");
    let mut icon_ico = None;
    let mut best_key = String::new();
    for raw in cfb.stream_names() {
        let (is_table, dec) = decode_msi_stream_name(raw);
        if is_table && let Some(key) = dec.strip_prefix("Icon.") {
            let wanted = arp_icon_key.as_deref() == Some(key);
            if icon_ico.is_none() || wanted {
                if let Some(data) = cfb.read_stream(raw) {
                    icon_ico = Some(data);
                    best_key = key.to_string();
                }
                if wanted {
                    break;
                }
            }
        }
    }
    let _ = best_key;
    Some(MsiInfo {
        platform: platform_from_template(summary.template.as_deref()),
        product_name: get("ProductName"),
        product_version: get("ProductVersion"),
        manufacturer: get("Manufacturer"),
        product_code: get("ProductCode"),
        upgrade_code: get("UpgradeCode"),
        arp_icon_key,
        has_digital_signature: cfb.has_stream("\u{5}DigitalSignature"),
        icon_ico,
        summary,
        properties: props,
    })
}

// =============================================================================
// TEST-FIXTURE BYTE BUILDERS (structurally valid CFB / MSI). Never used by launch paths.
// =============================================================================

/// Description of the MSI container written by [`build_msi_fixture`].
#[derive(Clone, Debug)]
pub struct MsiFixtureSpec {
    pub product_name: String,
    pub product_version: String,
    pub manufacturer: String,
    pub template: String,
    pub signed: bool,
    pub ico: Option<Vec<u8>>,
    /// Adds a >4096-byte stream so the regular-FAT (non mini-stream) path is exercised.
    pub big_stream: bool,
}

fn put16(v: &mut [u8], off: usize, x: u16) {
    v[off..off + 2].copy_from_slice(&x.to_le_bytes());
}
fn put32(v: &mut [u8], off: usize, x: u32) {
    v[off..off + 4].copy_from_slice(&x.to_le_bytes());
}

/// Writes a CFB v3 (512-byte sectors) container with the given root CLSID and streams.
pub fn write_cfb(root_clsid: [u8; 16], streams: &[(String, Vec<u8>)]) -> Vec<u8> {
    const SS: usize = 512;
    // Order directory children by (name length, upper-case name) as CFB requires.
    let mut sorted: Vec<&(String, Vec<u8>)> = streams.iter().collect();
    sorted.sort_by(|a, b| {
        let la = a.0.encode_utf16().count();
        let lb = b.0.encode_utf16().count();
        la.cmp(&lb).then_with(|| a.0.to_uppercase().cmp(&b.0.to_uppercase()))
    });

    // Split into mini (<4096) and regular streams.
    let mut mini_blob: Vec<u8> = Vec::new();
    let mut mini_fat: Vec<u32> = Vec::new();
    let mut placement: Vec<(u32, usize, bool)> = Vec::new(); // (start, size, is_mini)
    let mut big: Vec<(usize, &Vec<u8>)> = Vec::new();
    for (i, s) in sorted.iter().enumerate() {
        if s.1.len() < 4096 {
            let start = mini_fat.len() as u32;
            let n = s.1.len().div_ceil(64).max(1);
            for k in 0..n {
                mini_fat.push(if k + 1 == n { ENDOFCHAIN } else { start + k as u32 + 1 });
            }
            mini_blob.extend_from_slice(&s.1);
            mini_blob.resize(mini_blob.len().div_ceil(64) * 64, 0);
            if s.1.is_empty() {
                mini_blob.resize(mini_blob.len() + 64, 0);
            }
            placement.push((start, s.1.len(), true));
        } else {
            placement.push((0, s.1.len(), false));
            big.push((i, &s.1));
        }
    }

    let dir_entries = 1 + sorted.len();
    let dir_secs = (dir_entries * 128).div_ceil(SS);
    let minifat_secs = if mini_fat.is_empty() { 0 } else { (mini_fat.len() * 4).div_ceil(SS) };
    let ministream_secs = mini_blob.len().div_ceil(SS);
    let big_secs: Vec<usize> = big.iter().map(|(_, d)| d.len().div_ceil(SS)).collect();
    let data_secs = dir_secs + minifat_secs + ministream_secs + big_secs.iter().sum::<usize>();
    let mut fat_secs = 1usize;
    while fat_secs * (SS / 4) < data_secs + fat_secs {
        fat_secs += 1;
    }
    assert!(fat_secs <= 109, "fixture too large for header DIFAT");

    // Sector ids.
    let fat_start = 0u32;
    let dir_start = fat_secs as u32;
    let minifat_start = dir_start + dir_secs as u32;
    let ministream_start = minifat_start + minifat_secs as u32;
    let mut next_big = ministream_start + ministream_secs as u32;

    let total_secs = fat_secs + data_secs;
    let mut fat = vec![FREESECT; fat_secs * (SS / 4)];
    for slot in fat.iter_mut().take(fat_secs) {
        *slot = 0xFFFF_FFFD; // FATSECT
    }
    let chain = |fat: &mut Vec<u32>, start: u32, n: usize| {
        for k in 0..n {
            fat[(start as usize) + k] = if k + 1 == n { ENDOFCHAIN } else { start + k as u32 + 1 };
        }
    };
    chain(&mut fat, dir_start, dir_secs);
    if minifat_secs > 0 {
        chain(&mut fat, minifat_start, minifat_secs);
    }
    if ministream_secs > 0 {
        chain(&mut fat, ministream_start, ministream_secs);
    }
    let mut big_starts = Vec::new();
    for n in &big_secs {
        big_starts.push(next_big);
        chain(&mut fat, next_big, *n);
        next_big += *n as u32;
    }

    let mut out = vec![0u8; SS * (1 + total_secs)];
    out[..8].copy_from_slice(&CFB_MAGIC);
    put16(&mut out, 0x18, 0x003E);
    put16(&mut out, 0x1A, 3);
    put16(&mut out, 0x1C, 0xFFFE);
    put16(&mut out, 0x1E, 9);
    put16(&mut out, 0x20, 6);
    put32(&mut out, 0x2C, fat_secs as u32);
    put32(&mut out, 0x30, dir_start);
    put32(&mut out, 0x38, 4096);
    put32(&mut out, 0x3C, if minifat_secs > 0 { minifat_start } else { ENDOFCHAIN });
    put32(&mut out, 0x40, minifat_secs as u32);
    put32(&mut out, 0x44, ENDOFCHAIN);
    put32(&mut out, 0x48, 0);
    for i in 0..109usize {
        put32(&mut out, 0x4C + i * 4, if i < fat_secs { fat_start + i as u32 } else { FREESECT });
    }
    let sec_off = |sid: u32| (sid as usize + 1) * SS;
    for (i, v) in fat.iter().enumerate() {
        put32(&mut out, sec_off(fat_start) + i * 4, *v);
    }

    // Directory.
    let write_entry = |out: &mut Vec<u8>, idx: usize, name: &str, kind: u8, left: u32, right: u32, child: u32, clsid: [u8; 16], start: u32, size: usize| {
        let base = sec_off(dir_start) + idx * 128;
        let units: Vec<u16> = name.encode_utf16().collect();
        assert!(units.len() <= 31, "stream name too long for CFB");
        for (i, u) in units.iter().enumerate() {
            put16(out, base + i * 2, *u);
        }
        put16(out, base + 64, ((units.len() + 1) * 2) as u16);
        out[base + 66] = kind;
        out[base + 67] = 1; // black
        put32(out, base + 68, left);
        put32(out, base + 72, right);
        put32(out, base + 76, child);
        out[base + 80..base + 96].copy_from_slice(&clsid);
        put32(out, base + 116, start);
        put32(out, base + 120, size as u32);
    };
    // Unused slots in the directory sectors must be NOSTREAM.
    for idx in 0..dir_secs * (SS / 128) {
        let base = sec_off(dir_start) + idx * 128;
        put32(&mut out, base + 68, FREESECT);
        put32(&mut out, base + 72, FREESECT);
        put32(&mut out, base + 76, FREESECT);
    }
    let root_child = if sorted.is_empty() { FREESECT } else { 1 };
    write_entry(
        &mut out,
        0,
        "Root Entry",
        5,
        FREESECT,
        FREESECT,
        root_child,
        root_clsid,
        if ministream_secs > 0 { ministream_start } else { ENDOFCHAIN },
        mini_blob.len(),
    );
    let mut big_cursor = 0usize;
    for (i, s) in sorted.iter().enumerate() {
        let (start, size, is_mini) = placement[i];
        let st = if is_mini {
            start
        } else {
            let v = big_starts[big_cursor];
            big_cursor += 1;
            v
        };
        let right = if i + 1 < sorted.len() { (i + 2) as u32 } else { FREESECT };
        write_entry(&mut out, i + 1, &s.0, 2, FREESECT, right, FREESECT, [0; 16], st, size);
    }

    // Mini FAT, mini stream, big streams.
    for (i, v) in mini_fat.iter().enumerate() {
        put32(&mut out, sec_off(minifat_start) + i * 4, *v);
    }
    // Pad unused mini FAT slots.
    for i in mini_fat.len()..(minifat_secs * SS / 4) {
        put32(&mut out, sec_off(minifat_start) + i * 4, FREESECT);
    }
    if ministream_secs > 0 {
        let o = sec_off(ministream_start);
        out[o..o + mini_blob.len()].copy_from_slice(&mini_blob);
    }
    for (k, (_, data)) in big.iter().enumerate() {
        let o = sec_off(big_starts[k]);
        out[o..o + data.len()].copy_from_slice(data);
    }
    out
}

fn summary_stream(title: &str, subject: &str, author: &str, template: &str) -> Vec<u8> {
    fn lpstr(s: &str) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(&30u16.to_le_bytes());
        v.extend_from_slice(&0u16.to_le_bytes());
        v.extend_from_slice(&((s.len() + 1) as u32).to_le_bytes());
        v.extend_from_slice(s.as_bytes());
        v.push(0);
        while v.len() % 4 != 0 {
            v.push(0);
        }
        v
    }
    let mut props: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut cp = Vec::new();
    cp.extend_from_slice(&2u16.to_le_bytes());
    cp.extend_from_slice(&0u16.to_le_bytes());
    cp.extend_from_slice(&1252u32.to_le_bytes());
    props.push((1, cp));
    props.push((2, lpstr(title)));
    props.push((3, lpstr(subject)));
    props.push((4, lpstr(author)));
    props.push((7, lpstr(template)));
    props.push((9, lpstr("{12345678-ABCD-4EF0-9876-0123456789AB}")));
    let hdr = 8 + props.len() * 8;
    let mut set = Vec::new();
    let mut offs = Vec::new();
    let mut cur = hdr;
    for (_, v) in &props {
        offs.push(cur);
        cur += v.len();
    }
    set.extend_from_slice(&(cur as u32).to_le_bytes());
    set.extend_from_slice(&(props.len() as u32).to_le_bytes());
    for ((id, _), o) in props.iter().zip(&offs) {
        set.extend_from_slice(&id.to_le_bytes());
        set.extend_from_slice(&(*o as u32).to_le_bytes());
    }
    for (_, v) in &props {
        set.extend_from_slice(v);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&0xFFFEu16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0x0002_0006u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&[
        0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 0x08, 0x00, 0x2B, 0x27, 0xB3, 0xD9,
    ]);
    out.extend_from_slice(&48u32.to_le_bytes());
    out.extend_from_slice(&set);
    out
}

/// Builds a structurally valid MSI (CFB + summary info + string pool + `Property` table + optional
/// `Icon.*` stream).  TEST FIXTURE ONLY.
pub fn build_msi_fixture(spec: &MsiFixtureSpec) -> Vec<u8> {
    // String pool: id 1.. in insertion order.
    let mut strs: Vec<String> = Vec::new();
    let mut intern = |s: &str| -> u16 {
        if let Some(p) = strs.iter().position(|x| x == s) {
            return (p + 1) as u16;
        }
        strs.push(s.to_string());
        strs.len() as u16
    };
    let mut rows: Vec<(u16, u16)> = Vec::new();
    let mut props = vec![
        ("ProductName", spec.product_name.clone()),
        ("ProductVersion", spec.product_version.clone()),
        ("Manufacturer", spec.manufacturer.clone()),
        ("ProductCode", String::from("{A1B2C3D4-0000-4000-8000-00000000F00D}")),
    ];
    if spec.ico.is_some() {
        props.push(("ARPPRODUCTICON", String::from("app.ico")));
    }
    for (k, v) in &props {
        let ki = intern(k);
        let vi = intern(v);
        rows.push((ki, vi));
    }
    let mut pool = Vec::new();
    pool.extend_from_slice(&1252u16.to_le_bytes());
    pool.extend_from_slice(&0u16.to_le_bytes());
    let mut data = Vec::new();
    for s in &strs {
        pool.extend_from_slice(&(s.len() as u16).to_le_bytes());
        pool.extend_from_slice(&1u16.to_le_bytes());
        data.extend_from_slice(s.as_bytes());
    }
    let mut table = Vec::new();
    for (k, _) in &rows {
        table.extend_from_slice(&k.to_le_bytes());
    }
    for (_, v) in &rows {
        table.extend_from_slice(&v.to_le_bytes());
    }

    let mut streams: Vec<(String, Vec<u8>)> = vec![
        (
            String::from("\u{5}SummaryInformation"),
            summary_stream("Installation Database", &spec.product_name, &spec.manufacturer, &spec.template),
        ),
        (encode_msi_stream_name("_StringPool", true), pool),
        (encode_msi_stream_name("_StringData", true), data),
        (encode_msi_stream_name("Property", true), table),
    ];
    if let Some(ico) = &spec.ico {
        streams.push((encode_msi_stream_name("Icon.app.ico", true), ico.clone()));
    }
    if spec.signed {
        streams.push((String::from("\u{5}DigitalSignature"), vec![0x30, 0x82, 0x00, 0x04, 1, 2, 3, 4]));
    }
    if spec.big_stream {
        let mut blob = vec![0u8; 6000];
        for (i, b) in blob.iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        streams.push((encode_msi_stream_name("Binary.big", true), blob));
    }
    write_cfb(MSI_CLSID, &streams)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> MsiFixtureSpec {
        MsiFixtureSpec {
            product_name: String::from("7-Zip 24.09 (x64 edition)"),
            product_version: String::from("24.09.00.0"),
            manufacturer: String::from("Igor Pavlov"),
            template: String::from("x64;1033"),
            signed: false,
            ico: None,
            big_stream: true,
        }
    }

    #[test]
    fn stream_name_encoding_roundtrips() {
        for n in ["Property", "_StringPool", "Icon.app.ico", "A", "AB", "a_b.C9"] {
            let enc = encode_msi_stream_name(n, true);
            let (is_table, dec) = decode_msi_stream_name(&enc);
            assert!(is_table);
            assert_eq!(dec, n);
        }
    }

    #[test]
    fn cfb_roundtrip_mini_and_regular_streams_and_msi_clsid() {
        let bytes = build_msi_fixture(&spec());
        assert_eq!(&bytes[..8], &CFB_MAGIC);
        let cfb = Cfb::parse(&bytes).expect("valid CFB");
        assert_eq!(cfb.root_clsid(), MSI_CLSID);
        let big = cfb.read_stream(&encode_msi_stream_name("Binary.big", true)).expect("regular stream");
        assert_eq!(big.len(), 6000);
        assert_eq!(big[250], 250);
        assert_eq!(big[251], 0);
        let small = cfb.read_stream(&encode_msi_stream_name("_StringData", true)).expect("mini stream");
        assert!(small.starts_with(b"ProductName"));
    }

    #[test]
    fn msi_properties_summary_platform_and_signature() {
        let mut s = spec();
        s.signed = true;
        let bytes = build_msi_fixture(&s);
        let info = parse_msi(&bytes).expect("MSI");
        assert_eq!(info.product_name.as_deref(), Some("7-Zip 24.09 (x64 edition)"));
        assert_eq!(info.product_version.as_deref(), Some("24.09.00.0"));
        assert_eq!(info.manufacturer.as_deref(), Some("Igor Pavlov"));
        assert_eq!(info.platform, MsiPlatform::X64);
        assert_eq!(info.summary.subject.as_deref(), Some("7-Zip 24.09 (x64 edition)"));
        assert_eq!(info.summary.template.as_deref(), Some("x64;1033"));
        assert!(info.has_digital_signature);
        let mut s2 = spec();
        s2.template = String::from("Intel;1033");
        assert_eq!(parse_msi(&build_msi_fixture(&s2)).unwrap().platform, MsiPlatform::X86);
    }

    #[test]
    fn non_msi_cfb_and_garbage_are_rejected() {
        let other = write_cfb([7; 16], &[(String::from("WordDocument"), vec![1, 2, 3])]);
        assert!(Cfb::parse(&other).is_some());
        assert!(parse_msi(&other).is_none(), "root CLSID is not the MSI class");
        assert!(parse_msi(&CFB_MAGIC).is_none());
        let mut trunc = build_msi_fixture(&spec());
        trunc.truncate(700);
        let _ = parse_msi(&trunc); // must not panic
        assert!(Cfb::parse(&[0u8; 600]).is_none());
    }
}
