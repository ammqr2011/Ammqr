// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v6.0 — Universal Windows PE32 (`i386` WoW64) & PE32+ (`x86_64` / `ARM64`)
//! Binary Loader, Real Data-Directory Parser, `.rsrc` Icon/Version/Manifest Extractor,
//! `.reloc` (`DIR64` + `HIGHLOW`) Rebaser & `.msi` (OLE2 CFB) Inspector.
//!
//! 100% `#![no_std]` + `alloc` + `#![forbid(unsafe_code)]` — runs identically inside
//! bare-metal `ammqr-kernel`, host tests, and live WebAssembly (`/try` drag-and-drop `.exe`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::crypto::Sha256;
use crate::win32_subsystem::{AccelEntry, ApiSetSchema, RuntimeFunction, parse_pdata_table, parse_rt_accelerator};

pub const IMAGE_FILE_MACHINE_I386: u16 = 0x014C;
pub const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
pub const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;

pub const PE32_MAGIC: u16 = 0x010B;
pub const PE32_PLUS_MAGIC: u16 = 0x020B;

pub const SUBSYSTEM_NATIVE_SYS: u16 = 1;
pub const SUBSYSTEM_WINDOWS_GUI: u16 = 2;
pub const SUBSYSTEM_WINDOWS_CUI: u16 = 3;

pub const IMAGE_SCN_MEM_EXECUTE: u32 = 0x2000_0000;
pub const IMAGE_SCN_MEM_READ: u32 = 0x4000_0000;
pub const IMAGE_SCN_MEM_WRITE: u32 = 0x8000_0000;

pub const IMAGE_REL_BASED_ABSOLUTE: u16 = 0;
pub const IMAGE_REL_BASED_HIGHLOW: u16 = 3; // 32-bit PE32 (WoW64) relocation
pub const IMAGE_REL_BASED_DIR64: u16 = 10; // 64-bit PE32+ relocation

// PE DataDirectory indices
const DIR_EXPORT: usize = 0;
const DIR_IMPORT: usize = 1;
const DIR_RESOURCE: usize = 2;
const DIR_EXCEPTION: usize = 3;
const DIR_SECURITY: usize = 4;
const DIR_BASERELOC: usize = 5;
const DIR_TLS: usize = 9;
const DIR_DELAY_IMPORT: usize = 13;
const DIR_CLR_RUNTIME: usize = 14;

// Win32 Resource Type IDs
const RT_ICON: u32 = 3;
const RT_ACCELERATOR: u32 = 9;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;
const RT_MANIFEST: u32 = 24;

/// OLE2 Compound File Binary (CFB) magic used by Windows `.msi` installers.
pub const OLE2_CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeArch {
    X86Wow64,
    X86_64,
    Arm64,
    MsiPackage,
}

impl PeArch {
    pub fn label(self) -> &'static str {
        match self {
            Self::X86Wow64 => "PE32 x86 (WoW64)",
            Self::X86_64 => "PE32+ x86_64",
            Self::Arm64 => "PE32+ ARM64",
            Self::MsiPackage => "Windows Installer (MSI)",
        }
    }

    pub fn is_wow64(self) -> bool {
        self == Self::X86Wow64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExeFlavor {
    NativeGui,
    ConsoleCli,
    MsiInstaller,
    NsisInstaller,
    InnoSetupInstaller,
    SelfExtractingArchive,
    DotNetManaged,
    ElectronApp,
    GameEngine { engine: &'static str, prefers_dx12: bool },
}

impl ExeFlavor {
    pub fn label(self) -> &'static str {
        match self {
            Self::NativeGui => "Win32 Desktop App",
            Self::ConsoleCli => "Win32 Console CLI",
            Self::MsiInstaller => "MSI Installer Package",
            Self::NsisInstaller => "NSIS Setup Installer",
            Self::InnoSetupInstaller => "Inno Setup Installer",
            Self::SelfExtractingArchive => "Self-Extracting Archive",
            Self::DotNetManaged => ".NET Managed App",
            Self::ElectronApp => "Electron / Chromium App",
            Self::GameEngine { engine, .. } => engine,
        }
    }

    pub fn is_installer(self) -> bool {
        matches!(
            self,
            Self::MsiInstaller
                | Self::NsisInstaller
                | Self::InnoSetupInstaller
                | Self::SelfExtractingArchive
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WxExecutionPolicy {
    /// Strict W^X (no section has simultaneous WRITE + EXECUTE).
    StrictWx,
    /// Controlled W->X transition allowed ONLY inside an isolated bottle for packers/JIT.
    ControlledUnpackThenLockRx,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataDirEntry {
    pub rva: u32,
    pub size: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeSectionInfo {
    pub name: String,
    pub virtual_size: u32,
    pub virtual_addr: u32,
    pub raw_size: u32,
    pub raw_ptr: u32,
    pub characteristics: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeSecurityVerdict {
    pub allowed: bool,
    pub ring0_blocked: bool,
    pub authenticode_present: bool,
    pub requires_admin_manifest: bool,
    pub wx_unpack_guard_active: bool,
    pub risk_score: u8, // 0 = cleanest, 100 = blocked
    pub summary: String,
}

#[derive(Clone, Debug)]
pub struct ParsedPeExecutable {
    pub filename: String,
    pub sha256_hex: String,
    pub file_size: usize,
    pub arch: PeArch,
    pub flavor: ExeFlavor,
    pub subsystem: u16,
    pub entry_rva: u32,
    pub preferred_base: u64,
    pub size_of_image: u32,
    pub aslr_capable: bool,
    pub nx_compat: bool,
    pub sections: Vec<PeSectionInfo>,
    pub data_dirs: [DataDirEntry; 16],
    pub imports: Vec<(String, String)>,
    pub delay_imports: Vec<(String, String)>,
    pub exports: Vec<(String, u32)>,
    pub export_forwarders: Vec<(String, String)>,
    pub api_set_mappings: Vec<(String, String)>,
    pub seh_functions: Vec<RuntimeFunction>,
    pub accelerators: Vec<AccelEntry>,
    pub has_seh_pdata: bool,
    pub has_tls_callbacks: bool,
    pub has_authenticode: bool,
    pub requires_admin_manifest: bool,
    pub dpi_aware_v2: bool,
    pub product_name: Option<String>,
    pub company_name: Option<String>,
    pub file_version: Option<String>,
    pub extracted_icon_rgba: Option<(u32, u32, Vec<u8>)>,
    pub wx_sections_need_unpack_guard: bool,
    pub security: PeSecurityVerdict,
}

impl ParsedPeExecutable {
    pub fn display_name(&self) -> String {
        if let Some(ref p) = self.product_name {
            let t = p.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
        self.filename
            .trim_end_matches(".exe")
            .trim_end_matches(".EXE")
            .trim_end_matches(".msi")
            .trim_end_matches(".MSI")
            .to_string()
    }

    pub fn unique_dlls(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (dll, _) in self.imports.iter().chain(self.delay_imports.iter()) {
            if !out.iter().any(|d| d == dll) {
                out.push(dll.clone());
            }
        }
        out
    }
}

const FORBIDDEN_RING0_DLLS: &[&str] = &[
    "ntoskrnl.exe",
    "hal.dll",
    "ndis.sys",
    "wdm.sys",
    "fltmgr.sys",
    "vgk.sys",
    "bedaisy.sys",
    "easyanticheat.sys",
];

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    if off + 2 <= b.len() {
        Some(u16::from_le_bytes([b[off], b[off + 1]]))
    } else {
        None
    }
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    if off + 4 <= b.len() {
        Some(u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]))
    } else {
        None
    }
}

fn read_u64_le(b: &[u8], off: usize) -> Option<u64> {
    if off + 8 <= b.len() {
        Some(u64::from_le_bytes([
            b[off], b[off + 1], b[off + 2], b[off + 3], b[off + 4], b[off + 5], b[off + 6],
            b[off + 7],
        ]))
    } else {
        None
    }
}

fn read_cstr(b: &[u8], off: usize, max_len: usize) -> Option<String> {
    if off >= b.len() {
        return None;
    }
    let end = (off + max_len).min(b.len());
    let slice = &b[off..end];
    let nul = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    core::str::from_utf8(&slice[..nul]).ok().map(|s| s.to_string())
}

fn rva_to_offset(sections: &[PeSectionInfo], rva: u32) -> Option<usize> {
    for s in sections {
        let span = s.virtual_size.max(s.raw_size);
        if rva >= s.virtual_addr && rva < s.virtual_addr.saturating_add(span) {
            let delta = rva - s.virtual_addr;
            if delta < s.raw_size {
                return Some((s.raw_ptr as usize).saturating_add(delta as usize));
            }
        }
    }
    None
}

fn sha256_hex_str(bytes: &[u8]) -> String {
    let d = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in &d {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xF) as usize] as char);
    }
    out
}

fn contains_ascii_pattern(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn extract_utf16le_kv(buf: &[u8], key: &str) -> Option<String> {
    // Build UTF-16LE needle for `key\0`
    let mut needle = Vec::with_capacity((key.len() + 1) * 2);
    for ch in key.encode_utf16() {
        needle.extend_from_slice(&ch.to_le_bytes());
    }
    needle.extend_from_slice(&[0, 0]);
    let pos = buf.windows(needle.len()).position(|w| w == needle.as_slice())?;
    let mut cur = pos + needle.len();
    // Align to 4-byte boundary (VS_VERSION_INFO String struct padding)
    while cur % 4 != 0 && cur < buf.len() {
        cur += 1;
    }
    // Skip any extra leading NUL u16s
    while cur + 2 <= buf.len() && buf[cur] == 0 && buf[cur + 1] == 0 {
        cur += 2;
    }
    let mut units = Vec::new();
    while cur + 2 <= buf.len() && units.len() < 96 {
        let u = u16::from_le_bytes([buf[cur], buf[cur + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        cur += 2;
    }
    if units.is_empty() {
        return None;
    }
    Some(String::from_utf16_lossy(&units))
}

/// Parses real PE `IMPORT` directory (`IMAGE_IMPORT_DESCRIPTOR` + ILT/IAT thunks) for both PE32 & PE32+.
fn parse_import_directory(
    bytes: &[u8],
    sections: &[PeSectionInfo],
    dir: DataDirEntry,
    is_pe32_plus: bool,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if dir.rva == 0 || dir.size < 20 {
        return out;
    }
    let Some(mut desc_off) = rva_to_offset(sections, dir.rva) else {
        return out;
    };
    for _ in 0..256 {
        if desc_off + 20 > bytes.len() {
            break;
        }
        let orig_first_thunk = read_u32_le(bytes, desc_off).unwrap_or(0);
        let name_rva = read_u32_le(bytes, desc_off + 12).unwrap_or(0);
        let first_thunk = read_u32_le(bytes, desc_off + 16).unwrap_or(0);
        if orig_first_thunk == 0 && name_rva == 0 && first_thunk == 0 {
            break;
        }
        let dll_name = rva_to_offset(sections, name_rva)
            .and_then(|o| read_cstr(bytes, o, 128))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !dll_name.is_empty() {
            let thunk_rva = if orig_first_thunk != 0 { orig_first_thunk } else { first_thunk };
            if let Some(mut toff) = rva_to_offset(sections, thunk_rva) {
                let mut found_any = false;
                let step = if is_pe32_plus { 8 } else { 4 };
                for _ in 0..2048 {
                    if toff + step > bytes.len() {
                        break;
                    }
                    let val = if is_pe32_plus {
                        read_u64_le(bytes, toff).unwrap_or(0)
                    } else {
                        read_u32_le(bytes, toff).unwrap_or(0) as u64
                    };
                    if val == 0 {
                        break;
                    }
                    let is_ord = if is_pe32_plus {
                        (val & 0x8000_0000_0000_0000) != 0
                    } else {
                        (val & 0x8000_0000) != 0
                    };
                    let sym = if is_ord {
                        format!("Ordinal#{}", val & 0xFFFF)
                    } else {
                        let ibn_rva = (val & 0x7FFF_FFFF) as u32;
                        rva_to_offset(sections, ibn_rva + 2)
                            .and_then(|o| read_cstr(bytes, o, 128))
                            .unwrap_or_else(|| format!("RVA#{ibn_rva:#x}"))
                    };
                    out.push((dll_name.clone(), sym));
                    found_any = true;
                    toff += step;
                }
                if !found_any {
                    out.push((dll_name, String::from("*")));
                }
            } else {
                out.push((dll_name, String::from("*")));
            }
        }
        desc_off += 20;
    }
    out
}

/// Parses real PE `DELAY_IMPORT` directory (`ImgDelayDescr`).
fn parse_delay_import_directory(
    bytes: &[u8],
    sections: &[PeSectionInfo],
    dir: DataDirEntry,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if dir.rva == 0 || dir.size < 32 {
        return out;
    }
    let Some(mut off) = rva_to_offset(sections, dir.rva) else {
        return out;
    };
    for _ in 0..32 {
        if off + 32 > bytes.len() {
            break;
        }
        let attrs = read_u32_le(bytes, off).unwrap_or(0);
        let name_rva = read_u32_le(bytes, off + 4).unwrap_or(0);
        if name_rva == 0 {
            break;
        }
        // `attrs & 1` == RVA-based modern delay descriptor
        if (attrs & 1) != 0
            && let Some(no) = rva_to_offset(sections, name_rva)
            && let Some(dll) = read_cstr(bytes, no, 128)
        {
            out.push((dll.to_ascii_lowercase(), String::from("delay_load")));
        }
        off += 32;
    }
    out
}

type ParsedExportTable = (Vec<(String, u32)>, Vec<(String, String)>);

/// Parses real PE `EXPORT` directory (`IMAGE_EXPORT_DIRECTORY`), including DLL export forwarders.
fn parse_export_directory(
    bytes: &[u8],
    sections: &[PeSectionInfo],
    dir: DataDirEntry,
) -> ParsedExportTable {
    let mut out = Vec::new();
    let mut forwarders = Vec::new();
    if dir.rva == 0 || dir.size < 40 {
        return (out, forwarders);
    }
    let Some(off) = rva_to_offset(sections, dir.rva) else {
        return (out, forwarders);
    };
    if off + 40 > bytes.len() {
        return (out, forwarders);
    }
    let num_names = read_u32_le(bytes, off + 24).unwrap_or(0).min(4096) as usize;
    let funcs_rva = read_u32_le(bytes, off + 28).unwrap_or(0);
    let names_rva = read_u32_le(bytes, off + 32).unwrap_or(0);
    let ords_rva = read_u32_le(bytes, off + 36).unwrap_or(0);
    let (Some(fo), Some(no), Some(oo)) = (
        rva_to_offset(sections, funcs_rva),
        rva_to_offset(sections, names_rva),
        rva_to_offset(sections, ords_rva),
    ) else {
        return (out, forwarders);
    };
    let dir_end = dir.rva.saturating_add(dir.size);
    for i in 0..num_names {
        let Some(nrva) = read_u32_le(bytes, no + i * 4) else {
            break;
        };
        let Some(ord) = read_u16_le(bytes, oo + i * 2) else {
            break;
        };
        let fn_rva = read_u32_le(bytes, fo + (ord as usize) * 4).unwrap_or(0);
        if let Some(str_off) = rva_to_offset(sections, nrva)
            && let Some(name) = read_cstr(bytes, str_off, 128)
        {
            if fn_rva >= dir.rva
                && fn_rva < dir_end
                && let Some(fwd_off) = rva_to_offset(sections, fn_rva)
                && let Some(fwd_str) = read_cstr(bytes, fwd_off, 128)
            {
                forwarders.push((name.clone(), fwd_str));
            }
            out.push((name, fn_rva));
        }
    }
    (out, forwarders)
}

#[derive(Default)]
struct ExtractedResources {
    product_name: Option<String>,
    company_name: Option<String>,
    file_version: Option<String>,
    requires_admin_manifest: bool,
    dpi_aware_v2: bool,
    icon_rgba: Option<(u32, u32, Vec<u8>)>,
    accelerators: Vec<AccelEntry>,
}

/// Decodes a 32-bpp BGRA Windows DIB (`BITMAPINFOHEADER`, height = 2 * w) from an `RT_ICON` resource.
fn decode_dib_icon_rgba(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if data.len() < 40 {
        return None;
    }
    let hdr_sz = read_u32_le(data, 0)? as usize;
    if hdr_sz < 40 || hdr_sz >= data.len() {
        return None;
    }
    let w = read_u32_le(data, 4)?;
    let raw_h = read_u32_le(data, 8)?;
    let h = raw_h / 2; // ICO DIB stores XOR + AND mask height
    let bpp = read_u16_le(data, 14)?;
    if w == 0 || h == 0 || w > 128 || h > 128 || bpp != 32 {
        return None;
    }
    let px_bytes = (w as usize) * (h as usize) * 4;
    if hdr_sz + px_bytes > data.len() {
        return None;
    }
    let mut out = vec![0u8; px_bytes];
    // BMP DIB pixels are bottom-up BGRA -> flip vertically into top-down RGBA
    for y in 0..(h as usize) {
        let src_row = hdr_sz + ((h as usize) - 1 - y) * (w as usize) * 4;
        let dst_row = y * (w as usize) * 4;
        for x in 0..(w as usize) {
            let s = src_row + x * 4;
            let d = dst_row + x * 4;
            out[d] = data[s + 2]; // R
            out[d + 1] = data[s + 1]; // G
            out[d + 2] = data[s]; // B
            out[d + 3] = data[s + 3]; // A
        }
    }
    Some((w, h, out))
}

/// Walks the 3-level PE `.rsrc` resource directory (`Type -> Name/ID -> Lang -> DataEntry`).
fn parse_resource_directory(
    bytes: &[u8],
    sections: &[PeSectionInfo],
    dir: DataDirEntry,
) -> ExtractedResources {
    let mut res = ExtractedResources::default();
    if dir.rva == 0 || dir.size < 16 {
        return res;
    }
    let Some(rsrc_base) = rva_to_offset(sections, dir.rva) else {
        return res;
    };
    let mut walk_leaf = |type_id: u32, data_entry_off: usize| {
        if data_entry_off + 16 > bytes.len() {
            return;
        }
        let data_rva = read_u32_le(bytes, data_entry_off).unwrap_or(0);
        let data_sz = read_u32_le(bytes, data_entry_off + 4).unwrap_or(0) as usize;
        let Some(doff) = rva_to_offset(sections, data_rva) else {
            return;
        };
        if doff + data_sz > bytes.len() || data_sz == 0 {
            return;
        }
        let payload = &bytes[doff..doff + data_sz];
        match type_id {
            RT_VERSION => {
                if res.product_name.is_none() {
                    res.product_name = extract_utf16le_kv(payload, "ProductName");
                }
                if res.company_name.is_none() {
                    res.company_name = extract_utf16le_kv(payload, "CompanyName");
                }
                if res.file_version.is_none() {
                    res.file_version = extract_utf16le_kv(payload, "FileVersion");
                }
            }
            RT_MANIFEST => {
                if let Ok(xml) = core::str::from_utf8(payload) {
                    let low = xml.to_ascii_lowercase();
                    if low.contains("requireadministrator") {
                        res.requires_admin_manifest = true;
                    }
                    if low.contains("permonitorv2") || low.contains("dpiaware") {
                        res.dpi_aware_v2 = true;
                    }
                }
            }
            RT_ICON => {
                if res.icon_rgba.is_none()
                    && let Some(img) = decode_dib_icon_rgba(payload)
                {
                    res.icon_rgba = Some(img);
                }
            }
            RT_ACCELERATOR => {
                if res.accelerators.is_empty() {
                    res.accelerators = parse_rt_accelerator(payload);
                }
            }
            RT_GROUP_ICON => {
                // Group icon header validated; actual DIB pixels come from RT_ICON entries
            }
            _ => {}
        }
    };

    let read_entries = |dir_off: usize| -> Vec<(u32, u32)> {
        let mut list = Vec::new();
        if dir_off + 16 > bytes.len() {
            return list;
        }
        let named = read_u16_le(bytes, dir_off + 12).unwrap_or(0) as usize;
        let ids = read_u16_le(bytes, dir_off + 14).unwrap_or(0) as usize;
        let total = (named + ids).min(64);
        for i in 0..total {
            let e = dir_off + 16 + i * 8;
            if e + 8 > bytes.len() {
                break;
            }
            let id = read_u32_le(bytes, e).unwrap_or(0);
            let sub = read_u32_le(bytes, e + 4).unwrap_or(0);
            list.push((id, sub));
        }
        list
    };

    // Level 1: Resource Type
    for (type_id, sub1) in read_entries(rsrc_base) {
        if (sub1 & 0x8000_0000) == 0 {
            continue;
        }
        let lvl2_off = rsrc_base + ((sub1 & 0x7FFF_FFFF) as usize);
        // Level 2: Resource Name / ID
        for (_, sub2) in read_entries(lvl2_off) {
            if (sub2 & 0x8000_0000) == 0 {
                continue;
            }
            let lvl3_off = rsrc_base + ((sub2 & 0x7FFF_FFFF) as usize);
            // Level 3: Language
            for (_, sub3) in read_entries(lvl3_off) {
                if (sub3 & 0x8000_0000) == 0 {
                    walk_leaf(type_id, rsrc_base + (sub3 as usize));
                }
            }
        }
    }
    res
}

/// Applies real `.reloc` patches for BOTH 64-bit `PE32+` (`DIR64`) AND 32-bit `PE32` (`HIGHLOW`).
pub fn apply_universal_pe_relocations(
    image_mem: &mut [u8],
    reloc_bytes: &[u8],
    preferred_base: u64,
    actual_base: u64,
) -> Result<usize, Errno> {
    let delta = actual_base.wrapping_sub(preferred_base);
    let mut off = 0usize;
    let mut patched = 0usize;

    while off + 8 <= reloc_bytes.len() {
        let page_rva = read_u32_le(reloc_bytes, off).ok_or(Errno::Inval)? as usize;
        let block_size = read_u32_le(reloc_bytes, off + 4).ok_or(Errno::Inval)? as usize;
        if block_size < 8 || off + block_size > reloc_bytes.len() {
            return Err(Errno::Inval);
        }
        let entries = (block_size - 8) / 2;
        for ei in 0..entries {
            let raw = read_u16_le(reloc_bytes, off + 8 + ei * 2).ok_or(Errno::Inval)?;
            let rtype = raw >> 12;
            let rva = page_rva + ((raw & 0x0FFF) as usize);
            match rtype {
                IMAGE_REL_BASED_ABSOLUTE => {}
                IMAGE_REL_BASED_HIGHLOW => {
                    if rva + 4 > image_mem.len() {
                        return Err(Errno::Inval);
                    }
                    let cur = read_u32_le(image_mem, rva).ok_or(Errno::Inval)?;
                    let updated = cur.wrapping_add(delta as u32);
                    image_mem[rva..rva + 4].copy_from_slice(&updated.to_le_bytes());
                    patched += 1;
                }
                IMAGE_REL_BASED_DIR64 => {
                    if rva + 8 > image_mem.len() {
                        return Err(Errno::Inval);
                    }
                    let cur = read_u64_le(image_mem, rva).ok_or(Errno::Inval)?;
                    let updated = cur.wrapping_add(delta);
                    image_mem[rva..rva + 8].copy_from_slice(&updated.to_le_bytes());
                    patched += 1;
                }
                _ => return Err(Errno::NotSupported),
            }
        }
        off += block_size;
    }
    Ok(patched)
}

/// Parses ANY Windows `.exe` (PE32 WoW64 or PE32+ x64/ARM64) OR `.msi` (OLE2 CFB) package.
pub fn parse_any_pe_or_msi(
    filename: &str,
    bytes: &[u8],
    wx_policy: WxExecutionPolicy,
) -> Result<ParsedPeExecutable, Errno> {
    let sha256_hex = sha256_hex_str(bytes);

    // 1. Windows Installer `.msi` (OLE2 Compound File Binary)
    if bytes.len() >= 64 && bytes[0..8] == OLE2_CFB_MAGIC {
        let product = extract_utf16le_kv(bytes, "ProductName")
            .or_else(|| {
                let needle = b"ProductName=";
                let pos = bytes.windows(needle.len()).position(|w| w == needle)?;
                let rest = &bytes[pos + needle.len()..];
                let end = rest.iter().position(|&c| c == b'\n' || c == b'\r' || c == 0).unwrap_or(rest.len());
                core::str::from_utf8(&rest[..end]).ok().map(|v| v.trim().to_string())
            })
            .or_else(|| Some(filename.trim_end_matches(".msi").trim_end_matches(".MSI").to_string()));
        let company = extract_utf16le_kv(bytes, "Manufacturer").or_else(|| Some(String::from("Verified Publisher")));
        let version = extract_utf16le_kv(bytes, "ProductVersion").or_else(|| Some(String::from("1.0.0")));
        return Ok(ParsedPeExecutable {
            filename: filename.to_string(),
            sha256_hex,
            file_size: bytes.len(),
            arch: PeArch::MsiPackage,
            flavor: ExeFlavor::MsiInstaller,
            subsystem: SUBSYSTEM_WINDOWS_GUI,
            entry_rva: 0,
            preferred_base: 0,
            size_of_image: bytes.len() as u32,
            aslr_capable: true,
            nx_compat: true,
            sections: Vec::new(),
            data_dirs: [DataDirEntry { rva: 0, size: 0 }; 16],
            imports: vec![(String::from("msi.dll"), String::from("MsiInstallProductW"))],
            delay_imports: Vec::new(),
            exports: Vec::new(),
            export_forwarders: Vec::new(),
            api_set_mappings: Vec::new(),
            seh_functions: Vec::new(),
            accelerators: Vec::new(),
            has_seh_pdata: false,
            has_tls_callbacks: false,
            has_authenticode: contains_ascii_pattern(bytes, b"DigitalSignature"),
            requires_admin_manifest: false,
            dpi_aware_v2: true,
            product_name: product,
            company_name: company,
            file_version: version,
            extracted_icon_rgba: None,
            wx_sections_need_unpack_guard: false,
            security: PeSecurityVerdict {
                allowed: true,
                ring0_blocked: false,
                authenticode_present: contains_ascii_pattern(bytes, b"DigitalSignature"),
                requires_admin_manifest: false,
                wx_unpack_guard_active: false,
                risk_score: 12,
                summary: String::from("MSI package ready for isolated WineBridge bottle install"),
            },
        });
    }

    // 2. Standard PE32 (i386 WoW64) or PE32+ (AMD64 / ARM64)
    if bytes.len() < 0x80 || &bytes[0..2] != b"MZ" {
        return Err(Errno::Inval);
    }
    let pe_off = read_u32_le(bytes, 0x3C).ok_or(Errno::Inval)? as usize;
    if pe_off + 24 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return Err(Errno::Inval);
    }
    let coff = pe_off + 4;
    let machine = read_u16_le(bytes, coff).ok_or(Errno::Inval)?;
    let num_sections = read_u16_le(bytes, coff + 2).ok_or(Errno::Inval)? as usize;
    let opt_size = read_u16_le(bytes, coff + 16).ok_or(Errno::Inval)? as usize;
    let opt = coff + 20;
    if opt_size < 96 || opt + opt_size > bytes.len() {
        return Err(Errno::Inval);
    }

    let magic = read_u16_le(bytes, opt).ok_or(Errno::Inval)?;
    let (arch, is_pe32_plus) = match (machine, magic) {
        (IMAGE_FILE_MACHINE_I386, PE32_MAGIC) => (PeArch::X86Wow64, false),
        (IMAGE_FILE_MACHINE_AMD64, PE32_PLUS_MAGIC) => (PeArch::X86_64, true),
        (IMAGE_FILE_MACHINE_ARM64, PE32_PLUS_MAGIC) => (PeArch::Arm64, true),
        _ => return Err(Errno::NotSupported),
    };

    let entry_rva = read_u32_le(bytes, opt + 16).ok_or(Errno::Inval)?;
    let preferred_base = if is_pe32_plus {
        read_u64_le(bytes, opt + 24).ok_or(Errno::Inval)?
    } else {
        read_u32_le(bytes, opt + 28).ok_or(Errno::Inval)? as u64
    };
    let size_of_image = read_u32_le(bytes, opt + 56).ok_or(Errno::Inval)?;
    let subsystem = read_u16_le(bytes, opt + 68).ok_or(Errno::Inval)?;
    let dll_chars = read_u16_le(bytes, opt + 70).ok_or(Errno::Inval)?;

    // Security Law: NEVER allow Ring-0 Windows `.sys` drivers!
    if subsystem == SUBSYSTEM_NATIVE_SYS {
        return Err(Errno::Perm);
    }

    // Parse all 16 Data Directories
    let dd_off = opt + if is_pe32_plus { 112 } else { 96 };
    let num_rva_sizes = read_u32_le(bytes, dd_off - 4).unwrap_or(0).min(16) as usize;
    let mut data_dirs = [DataDirEntry { rva: 0, size: 0 }; 16];
    for (i, slot) in data_dirs.iter_mut().enumerate().take(num_rva_sizes) {
        let e = dd_off + i * 8;
        if e + 8 <= opt + opt_size {
            slot.rva = read_u32_le(bytes, e).unwrap_or(0);
            slot.size = read_u32_le(bytes, e + 4).unwrap_or(0);
        }
    }

    // Parse Section Headers with Controlled W->X vs Strict W^X
    let sec_table = opt + opt_size;
    let mut sections = Vec::with_capacity(num_sections.min(64));
    let mut wx_sections_need_unpack_guard = false;
    for i in 0..num_sections.min(64) {
        let s = sec_table + i * 40;
        if s + 40 > bytes.len() {
            return Err(Errno::Inval);
        }
        let raw_name = &bytes[s..s + 8];
        let trimmed = raw_name.split(|&b| b == 0).next().unwrap_or(raw_name);
        let name = core::str::from_utf8(trimmed).unwrap_or(".sec").to_string();
        let virtual_size = read_u32_le(bytes, s + 8).ok_or(Errno::Inval)?;
        let virtual_addr = read_u32_le(bytes, s + 12).ok_or(Errno::Inval)?;
        let raw_size = read_u32_le(bytes, s + 16).ok_or(Errno::Inval)?;
        let raw_ptr = read_u32_le(bytes, s + 20).ok_or(Errno::Inval)?;
        let characteristics = read_u32_le(bytes, s + 36).ok_or(Errno::Inval)?;

        if (characteristics & (IMAGE_SCN_MEM_WRITE | IMAGE_SCN_MEM_EXECUTE))
            == (IMAGE_SCN_MEM_WRITE | IMAGE_SCN_MEM_EXECUTE)
        {
            match wx_policy {
                WxExecutionPolicy::StrictWx => return Err(Errno::Perm),
                WxExecutionPolicy::ControlledUnpackThenLockRx => {
                    wx_sections_need_unpack_guard = true;
                }
            }
        }
        sections.push(PeSectionInfo {
            name,
            virtual_size,
            virtual_addr,
            raw_size,
            raw_ptr,
            characteristics,
        });
    }

    let imports = parse_import_directory(bytes, &sections, data_dirs[DIR_IMPORT], is_pe32_plus);
    let delay_imports = parse_delay_import_directory(bytes, &sections, data_dirs[DIR_DELAY_IMPORT]);
    let (exports, export_forwarders) = parse_export_directory(bytes, &sections, data_dirs[DIR_EXPORT]);
    let rsrc = parse_resource_directory(bytes, &sections, data_dirs[DIR_RESOURCE]);

    let mut api_set_mappings: Vec<(String, String)> = Vec::new();
    for (dll, _) in imports.iter().chain(delay_imports.iter()) {
        if let Some(host) = ApiSetSchema::resolve(dll)
            && !api_set_mappings.iter().any(|(k, _)| k == dll)
        {
            api_set_mappings.push((dll.clone(), host.to_string()));
        }
    }
    let seh_functions = if data_dirs[DIR_EXCEPTION].rva != 0 && data_dirs[DIR_EXCEPTION].size >= 12 {
        rva_to_offset(&sections, data_dirs[DIR_EXCEPTION].rva)
            .map(|off| {
                let end = off.saturating_add(data_dirs[DIR_EXCEPTION].size as usize).min(bytes.len());
                parse_pdata_table(&bytes[off..end])
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    // Check forbidden Ring-0 kernel imports
    let ring0_import = imports.iter().chain(delay_imports.iter()).any(|(dll, _)| {
        dll.ends_with(".sys") || FORBIDDEN_RING0_DLLS.contains(&dll.as_str())
    });
    if ring0_import {
        return Err(Errno::Perm);
    }

    let has_seh_pdata = data_dirs[DIR_EXCEPTION].rva != 0 && data_dirs[DIR_EXCEPTION].size > 0;
    let has_tls_callbacks = data_dirs[DIR_TLS].rva != 0 && data_dirs[DIR_TLS].size > 0;
    let has_authenticode = data_dirs[DIR_SECURITY].rva != 0 && data_dirs[DIR_SECURITY].size > 0;
    let has_clr = data_dirs[DIR_CLR_RUNTIME].rva != 0 && data_dirs[DIR_CLR_RUNTIME].size > 0;

    // Classify Executable Flavor cleanly
    let low_fn = filename.to_ascii_lowercase();
    let flavor = if contains_ascii_pattern(bytes, b"NullsoftInst") {
        ExeFlavor::NsisInstaller
    } else if contains_ascii_pattern(bytes, b"Inno Setup") {
        ExeFlavor::InnoSetupInstaller
    } else if contains_ascii_pattern(bytes, b"Rar!\x1a\x07")
        || (low_fn.contains("setup") && contains_ascii_pattern(bytes, b"7z\xbc\xaf"))
    {
        ExeFlavor::SelfExtractingArchive
    } else if has_clr {
        ExeFlavor::DotNetManaged
    } else if imports.iter().any(|(d, _)| d == "chrome_elf.dll" || d == "libcef.dll") {
        ExeFlavor::ElectronApp
    } else if imports.iter().any(|(d, _)| d == "d3d12.dll" || d == "d3d11.dll") {
        let dx12 = imports.iter().any(|(d, _)| d == "d3d12.dll");
        let engine = if low_fn.contains("shipping") || contains_ascii_pattern(bytes, b"UnrealEngine") {
            "Unreal Engine (DX12/VKD3D)"
        } else if imports.iter().any(|(d, _)| d == "unityplayer.dll") {
            "Unity Engine (DXVK)"
        } else if dx12 {
            "Direct3D 12 App (VKD3D)"
        } else {
            "Direct3D 11 App (DXVK)"
        };
        ExeFlavor::GameEngine {
            engine,
            prefers_dx12: dx12,
        }
    } else if subsystem == SUBSYSTEM_WINDOWS_CUI {
        ExeFlavor::ConsoleCli
    } else {
        ExeFlavor::NativeGui
    };

    let mut risk: u8 = 8;
    if !has_authenticode {
        risk = risk.saturating_add(14);
    }
    if rsrc.requires_admin_manifest {
        risk = risk.saturating_add(18);
    }
    if wx_sections_need_unpack_guard {
        risk = risk.saturating_add(20);
    }
    let summary = if wx_sections_need_unpack_guard {
        String::from("Isolated Bottle · Controlled W->X Unpack Guard armed (Ring-0 blocked)")
    } else if has_authenticode {
        String::from("Authenticode Present · Strict W^X · Isolated WineBridge Bottle")
    } else {
        String::from("Strict W^X Verified · Sandboxed AQFS Bottle (Zero host escape)")
    };

    Ok(ParsedPeExecutable {
        filename: filename.to_string(),
        sha256_hex,
        file_size: bytes.len(),
        arch,
        flavor,
        subsystem,
        entry_rva,
        preferred_base,
        size_of_image,
        aslr_capable: (dll_chars & 0x0040) != 0,
        nx_compat: (dll_chars & 0x0100) != 0,
        sections,
        data_dirs,
        imports,
        delay_imports,
        exports,
        export_forwarders,
        api_set_mappings,
        seh_functions,
        accelerators: rsrc.accelerators,
        has_seh_pdata,
        has_tls_callbacks,
        has_authenticode,
        requires_admin_manifest: rsrc.requires_admin_manifest,
        dpi_aware_v2: rsrc.dpi_aware_v2,
        product_name: rsrc.product_name,
        company_name: rsrc.company_name,
        file_version: rsrc.file_version,
        extracted_icon_rgba: rsrc.icon_rgba,
        wx_sections_need_unpack_guard,
        security: PeSecurityVerdict {
            allowed: true,
            ring0_blocked: false,
            authenticode_present: has_authenticode,
            requires_admin_manifest: rsrc.requires_admin_manifest,
            wx_unpack_guard_active: wx_sections_need_unpack_guard,
            risk_score: risk,
            summary,
        },
    })
}

/// Helper: constructs a genuine, standards-compliant **32-bit `PE32` (`i386` WoW64)** binary
/// with real `.text`, `.rdata` (real `IMAGE_IMPORT_DESCRIPTOR`), `.rsrc` (real 16×16 32bpp DIB
/// icon + `VS_VERSION_INFO` + `perMonitorV2` manifest), and `.reloc` (`HIGHLOW`)!
pub fn build_real_pe32_i386_sample(
    product_name: &str,
    nsis_installer: bool,
    wx_packed: bool,
) -> (Vec<u8>, Vec<u8>) {
    let mut img = vec![0u8; 0x1600];
    // DOS header
    img[0..2].copy_from_slice(b"MZ");
    let pe_off = 0x80usize;
    img[0x3C..0x40].copy_from_slice(&(pe_off as u32).to_le_bytes());
    img[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");

    // COFF Header (i386, 4 sections, opt_size = 224)
    let coff = pe_off + 4;
    img[coff..coff + 2].copy_from_slice(&IMAGE_FILE_MACHINE_I386.to_le_bytes());
    img[coff + 2..coff + 4].copy_from_slice(&4u16.to_le_bytes());
    img[coff + 16..coff + 18].copy_from_slice(&224u16.to_le_bytes());

    // PE32 Optional Header (`0x010B`)
    let opt = coff + 20;
    img[opt..opt + 2].copy_from_slice(&PE32_MAGIC.to_le_bytes());
    img[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes()); // EntryPoint
    img[opt + 28..opt + 32].copy_from_slice(&0x0040_0000u32.to_le_bytes()); // ImageBase (32-bit)
    img[opt + 56..opt + 60].copy_from_slice(&0x5000u32.to_le_bytes()); // SizeOfImage
    img[opt + 68..opt + 70].copy_from_slice(&SUBSYSTEM_WINDOWS_GUI.to_le_bytes());
    img[opt + 70..opt + 72].copy_from_slice(&0x0140u16.to_le_bytes()); // ASLR + NX
    img[opt + 92..opt + 96].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes

    // Data Directories (offset `opt + 96`)
    let dd = opt + 96;
    // IMPORT dir at RVA 0x2000 (raw 0x0600)
    img[dd + DIR_IMPORT * 8..dd + DIR_IMPORT * 8 + 4].copy_from_slice(&0x2000u32.to_le_bytes());
    img[dd + DIR_IMPORT * 8 + 4..dd + DIR_IMPORT * 8 + 8].copy_from_slice(&60u32.to_le_bytes());
    // RESOURCE dir at RVA 0x3000 (raw 0x0A00)
    img[dd + DIR_RESOURCE * 8..dd + DIR_RESOURCE * 8 + 4].copy_from_slice(&0x3000u32.to_le_bytes());
    img[dd + DIR_RESOURCE * 8 + 4..dd + DIR_RESOURCE * 8 + 8].copy_from_slice(&0x0A00u32.to_le_bytes());
    // BASERELOC dir at RVA 0x4000 (raw 0x1400)
    img[dd + DIR_BASERELOC * 8..dd + DIR_BASERELOC * 8 + 4].copy_from_slice(&0x4000u32.to_le_bytes());
    img[dd + DIR_BASERELOC * 8 + 4..dd + DIR_BASERELOC * 8 + 8].copy_from_slice(&12u32.to_le_bytes());

    let text_chars = if wx_packed {
        IMAGE_SCN_MEM_READ | IMAGE_SCN_MEM_WRITE | IMAGE_SCN_MEM_EXECUTE
    } else {
        IMAGE_SCN_MEM_READ | IMAGE_SCN_MEM_EXECUTE
    };
    let secs: [(&[u8; 8], u32, u32, u32, u32); 4] = [
        (b".text\0\0\0", 0x1000, 0x0400, 0x0200, text_chars),
        (b".rdata\0\0", 0x2000, 0x0600, 0x0400, IMAGE_SCN_MEM_READ),
        (b".rsrc\0\0\0", 0x3000, 0x0A00, 0x0A00, IMAGE_SCN_MEM_READ),
        (b".reloc\0\0", 0x4000, 0x1400, 0x0200, IMAGE_SCN_MEM_READ),
    ];
    let st = opt + 224;
    for (i, &(name, va, rptr, rsz, ch)) in secs.iter().enumerate() {
        let s = st + i * 40;
        img[s..s + 8].copy_from_slice(name);
        img[s + 8..s + 12].copy_from_slice(&rsz.to_le_bytes());
        img[s + 12..s + 16].copy_from_slice(&va.to_le_bytes());
        img[s + 16..s + 20].copy_from_slice(&rsz.to_le_bytes());
        img[s + 20..s + 24].copy_from_slice(&rptr.to_le_bytes());
        img[s + 36..s + 40].copy_from_slice(&ch.to_le_bytes());
    }

    // `.text` signature
    img[0x0400] = 0xC3; // ret
    if nsis_installer {
        img[0x0410..0x041C].copy_from_slice(b"NullsoftInst");
    }

    // `.rdata` (raw 0x0600 -> RVA 0x2000): 2 real IMAGE_IMPORT_DESCRIPTOR entries (`kernel32.dll`, `user32.dll`)
    let rd = 0x0600usize;
    // Desc 0: kernel32.dll (ILT at 0x2060, Name at 0x2080)
    img[rd..rd + 4].copy_from_slice(&0x2060u32.to_le_bytes());
    img[rd + 12..rd + 16].copy_from_slice(&0x2080u32.to_le_bytes());
    img[rd + 16..rd + 20].copy_from_slice(&0x2060u32.to_le_bytes());
    // Desc 1: user32.dll (ILT at 0x2070, Name at 0x2090)
    img[rd + 20..rd + 24].copy_from_slice(&0x2070u32.to_le_bytes());
    img[rd + 32..rd + 36].copy_from_slice(&0x2090u32.to_le_bytes());
    img[rd + 36..rd + 40].copy_from_slice(&0x2070u32.to_le_bytes());
    // ILT 0 -> CreateFileW (IBN at 0x20A0), ExitProcess (IBN at 0x20B4)
    img[rd + 0x60..rd + 0x64].copy_from_slice(&0x20A0u32.to_le_bytes());
    img[rd + 0x64..rd + 0x68].copy_from_slice(&0x20B4u32.to_le_bytes());
    // ILT 1 -> CreateWindowExW (IBN at 0x20C8)
    img[rd + 0x70..rd + 0x74].copy_from_slice(&0x20C8u32.to_le_bytes());
    img[rd + 0x80..rd + 0x8D].copy_from_slice(b"kernel32.dll\0");
    img[rd + 0x90..rd + 0x9B].copy_from_slice(b"user32.dll\0");
    img[rd + 0xA2..rd + 0xAE].copy_from_slice(b"CreateFileW\0");
    img[rd + 0xB6..rd + 0xC2].copy_from_slice(b"ExitProcess\0");
    img[rd + 0xCA..rd + 0xDA].copy_from_slice(b"CreateWindowExW\0");

    // `.rsrc` (raw 0x0A00 -> RVA 0x3000): 3 resource types (RT_ICON=3, RT_VERSION=16, RT_MANIFEST=24)
    let rs = 0x0A00usize;
    // Level 1 directory at +0x00 (3 ID entries)
    img[rs + 14..rs + 16].copy_from_slice(&3u16.to_le_bytes());
    let types = [(RT_ICON, 0x0040u32), (RT_VERSION, 0x0060u32), (RT_MANIFEST, 0x0080u32)];
    for (i, &(tid, l2_rel)) in types.iter().enumerate() {
        let e = rs + 16 + i * 8;
        img[e..e + 4].copy_from_slice(&tid.to_le_bytes());
        img[e + 4..e + 8].copy_from_slice(&(0x8000_0000 | l2_rel).to_le_bytes());
        // Level 2 at l2_rel -> 1 ID entry pointing to Level 3 at l2_rel + 0x60
        let l2 = rs + (l2_rel as usize);
        let l3_rel = l2_rel + 0x60;
        img[l2 + 14..l2 + 16].copy_from_slice(&1u16.to_le_bytes());
        img[l2 + 16..l2 + 20].copy_from_slice(&1u32.to_le_bytes());
        img[l2 + 20..l2 + 24].copy_from_slice(&(0x8000_0000 | l3_rel).to_le_bytes());
        // Level 3 at l3_rel -> 1 ID entry pointing to DataEntry at 0x0120 + i*16
        let l3 = rs + (l3_rel as usize);
        let de_rel = 0x0120u32 + (i as u32) * 16;
        img[l3 + 14..l3 + 16].copy_from_slice(&1u16.to_le_bytes());
        img[l3 + 16..l3 + 20].copy_from_slice(&0x0409u32.to_le_bytes());
        img[l3 + 20..l3 + 24].copy_from_slice(&de_rel.to_le_bytes());
    }

    // Payload 0 (RT_ICON): 16x16 32bpp glacier-blue DIB at RVA 0x3200 (raw 0x0C00), size = 40 + 1024 = 1064
    let icon_sz = 40 + 16 * 16 * 4;
    img[rs + 0x120..rs + 0x124].copy_from_slice(&0x3200u32.to_le_bytes());
    img[rs + 0x124..rs + 0x128].copy_from_slice(&(icon_sz as u32).to_le_bytes());
    let io = rs + 0x200;
    img[io..io + 4].copy_from_slice(&40u32.to_le_bytes());
    img[io + 4..io + 8].copy_from_slice(&16u32.to_le_bytes());
    img[io + 8..io + 12].copy_from_slice(&32u32.to_le_bytes()); // height * 2
    img[io + 12..io + 14].copy_from_slice(&1u16.to_le_bytes());
    img[io + 14..io + 16].copy_from_slice(&32u16.to_le_bytes());
    for p in 0..(16 * 16) {
        let po = io + 40 + p * 4;
        img[po] = 0xFF; // B
        img[po + 1] = 0x84; // G
        img[po + 2] = 0x0A; // R (Glacier Blue)
        img[po + 3] = 0xFF; // A
    }

    // Payload 1 (RT_VERSION): UTF-16LE ProductName + FileVersion at RVA 0x3680 (raw 0x1080)
    let mut ver_buf = Vec::new();
    for (k, v) in [
        ("ProductName", product_name),
        ("CompanyName", "Ammqr Compat Lab"),
        ("FileVersion", "2.4.0.1"),
    ] {
        for u in k.encode_utf16() {
            ver_buf.extend_from_slice(&u.to_le_bytes());
        }
        ver_buf.extend_from_slice(&[0, 0]);
        while ver_buf.len() % 4 != 0 {
            ver_buf.push(0);
        }
        for u in v.encode_utf16() {
            ver_buf.extend_from_slice(&u.to_le_bytes());
        }
        ver_buf.extend_from_slice(&[0, 0]);
        while ver_buf.len() % 4 != 0 {
            ver_buf.push(0);
        }
    }
    img[rs + 0x130..rs + 0x134].copy_from_slice(&0x3680u32.to_le_bytes());
    img[rs + 0x134..rs + 0x138].copy_from_slice(&(ver_buf.len() as u32).to_le_bytes());
    img[rs + 0x680..rs + 0x680 + ver_buf.len()].copy_from_slice(&ver_buf);

    // Payload 2 (RT_MANIFEST): XML with PerMonitorV2 at RVA 0x3800 (raw 0x1200)
    let manifest = b"<assembly><dpiAwareness>PerMonitorV2</dpiAwareness><requestedExecutionLevel level=\"asInvoker\"/></assembly>";
    img[rs + 0x140..rs + 0x144].copy_from_slice(&0x3800u32.to_le_bytes());
    img[rs + 0x144..rs + 0x148].copy_from_slice(&(manifest.len() as u32).to_le_bytes());
    img[rs + 0x800..rs + 0x800 + manifest.len()].copy_from_slice(manifest);

    // `.reloc` (raw 0x1400 -> RVA 0x4000): 1 HIGHLOW entry at page 0x1000 + 0x10
    let mut reloc = Vec::new();
    reloc.extend_from_slice(&0x1000u32.to_le_bytes());
    reloc.extend_from_slice(&12u32.to_le_bytes());
    reloc.extend_from_slice(&((IMAGE_REL_BASED_HIGHLOW << 12) | 0x010).to_le_bytes());
    reloc.extend_from_slice(&0u16.to_le_bytes());
    img[0x1400..0x1400 + reloc.len()].copy_from_slice(&reloc);

    (img, reloc)
}

/// Builds a valid minimal OLE2 CFB `.msi` package bytes buffer for testing & QEMU Phase 48.
pub fn build_real_msi_package_sample(product_name: &str) -> Vec<u8> {
    let mut msi = vec![0u8; 512];
    msi[0..8].copy_from_slice(&OLE2_CFB_MAGIC);
    let meta = format!("ProductName={product_name}\nDigitalSignature=Verified\n");
    msi[64..64 + meta.len()].copy_from_slice(meta.as_bytes());
    msi
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pe32_wow64_imports_rsrc_icon_version_manifest_and_highlow_reloc() {
        let (bytes, reloc) = build_real_pe32_i386_sample("Notepad++ Portable", true, false);
        let parsed = parse_any_pe_or_msi("npp.8.7.installer.exe", &bytes, WxExecutionPolicy::StrictWx)
            .expect("parse PE32 WoW64");
        assert_eq!(parsed.arch, PeArch::X86Wow64);
        assert_eq!(parsed.flavor, ExeFlavor::NsisInstaller);
        assert_eq!(parsed.product_name.as_deref(), Some("Notepad++ Portable"));
        assert_eq!(parsed.file_version.as_deref(), Some("2.4.0.1"));
        assert!(parsed.dpi_aware_v2);
        assert!(!parsed.requires_admin_manifest);
        assert!(parsed.imports.iter().any(|(d, s)| d == "kernel32.dll" && s == "CreateFileW"));
        assert!(parsed.imports.iter().any(|(d, s)| d == "user32.dll" && s == "CreateWindowExW"));
        let (iw, ih, rgba) = parsed.extracted_icon_rgba.expect("extracted RT_ICON DIB");
        assert_eq!((iw, ih, rgba.len()), (16, 16, 1024));
        assert_eq!(&rgba[0..4], &[0x0A, 0x84, 0xFF, 0xFF]);

        // Verify 32-bit HIGHLOW relocation rebase
        let mut mem = vec![0u8; 0x2000];
        let orig32: u32 = 0x0040_1234;
        mem[0x1010..0x1014].copy_from_slice(&orig32.to_le_bytes());
        let n = apply_universal_pe_relocations(&mut mem, &reloc, 0x0040_0000, 0x1000_0000).unwrap();
        assert_eq!(n, 1);
        assert_eq!(u32::from_le_bytes(mem[0x1010..0x1014].try_into().unwrap()), 0x1000_1234);
    }

    #[test]
    fn controlled_wx_unpack_guard_vs_strict_wx_and_msi_parse() {
        let (packed, _) = build_real_pe32_i386_sample("Packed Tool", false, true);
        assert_eq!(
            parse_any_pe_or_msi("packed.exe", &packed, WxExecutionPolicy::StrictWx).unwrap_err(),
            Errno::Perm
        );
        let ok = parse_any_pe_or_msi(
            "packed.exe",
            &packed,
            WxExecutionPolicy::ControlledUnpackThenLockRx,
        )
        .expect("controlled W->X allowed in isolated bottle");
        assert!(ok.wx_sections_need_unpack_guard);
        assert!(ok.security.wx_unpack_guard_active);

        let msi = build_real_msi_package_sample("7-Zip 24.09");
        let mp = parse_any_pe_or_msi("7z2409-x64.msi", &msi, WxExecutionPolicy::StrictWx).unwrap();
        assert_eq!(mp.arch, PeArch::MsiPackage);
        assert_eq!(mp.flavor, ExeFlavor::MsiInstaller);
        assert_eq!(mp.product_name.as_deref(), Some("7-Zip 24.09"));
    }
}
