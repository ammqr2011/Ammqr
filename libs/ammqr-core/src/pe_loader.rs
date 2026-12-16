// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS — Universal Windows PE32 (`0x014c` i386 WoW64) & PE32+ (`0x8664` x86_64 / `0xaa64` ARM64)
//! Binary Identifier, Data-Directory Parser, `.rsrc` `RT_GROUP_ICON`/`RT_ICON` (DIB + PNG) Extractor,
//! `.reloc` (`DIR64` + `HIGHLOW`) Rebaser & `.msi` (OLE2 CFB `D0CF11E0A1B11AE1`) Inspector.
//!
//! 100% `#![no_std]` + `alloc` + `#![forbid(unsafe_code)]`.
//! Zero filename or URL whitelists: identification and classification inspect binary magic bytes,
//! COFF/Optional header fields, data directories, section tables, and CFB root CLSIDs exclusively.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::crypto::Sha256;
use crate::msi_cfb::{Cfb, MSI_CLSID, MsiInfo, parse_msi};
use crate::security_shield::inspect_filename_deception;
use crate::win32_subsystem::{
    AccelEntry, ApiSetSchema, RuntimeFunction, parse_pdata_table, parse_rt_accelerator,
};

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

/// RGBA8 image: `(width, height, top-down RGBA bytes)`.
pub type IconRgba = (u32, u32, Vec<u8>);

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
            Self::X86Wow64 => "PE32 x86 (0x014c)",
            Self::X86_64 => "PE32+ x86_64 (0x8664)",
            Self::Arm64 => "PE32+ ARM64 (0xaa64)",
            Self::MsiPackage => "Windows Installer (MSI)",
        }
    }

    pub fn short_id(self) -> &'static str {
        match self {
            Self::X86Wow64 => "x86",
            Self::X86_64 => "x64",
            Self::Arm64 => "arm64",
            Self::MsiPackage => "msi",
        }
    }

    pub fn machine_hex(self) -> &'static str {
        match self {
            Self::X86Wow64 => "0x014c",
            Self::X86_64 => "0x8664",
            Self::Arm64 => "0xaa64",
            Self::MsiPackage => "cfb-msi",
        }
    }

    /// Dual-tier execution route:
    /// - `"wasm-x86"`: Tier A in-browser WASM x86 (`v86` 9p surface) for 32-bit `0x014c` PE32
    /// - `"server-wine64"`: Tier B server-side Wine64 Bottle session for `0x8664` PE32+ & `.msi`
    pub fn execution_tier(self) -> &'static str {
        match self {
            Self::X86Wow64 => "wasm-x86",
            Self::X86_64 | Self::Arm64 | Self::MsiPackage => "server-wine64",
        }
    }

    pub fn is_wow64(self) -> bool {
        self == Self::X86Wow64
    }
}

/// What a byte buffer *is*, decided strictly from magic numbers and header fields — never from a
/// file name or URL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryKind {
    /// `MZ` + `e_lfanew` -> `PE\0\0` with machine `0x014C` (x86) / `0x8664` (x64) / `0xAA64` (ARM64).
    Pe {
        arch: PeArch,
        is_dll: bool,
        subsystem: u16,
    },
    /// OLE2 CFB (`D0CF11E0A1B11AE1`) whose root CLSID is the Windows Installer package class.
    Msi,
    /// A valid OLE2 CFB container that is *not* an MSI (Word/Excel documents, MSP patches, ...).
    OtherCfb,
    /// Anything else (including `MZ` files without a valid PE header, ELF, scripts, text).
    Unknown,
}

impl BinaryKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pe { is_dll: true, .. } => "Windows DLL (PE)",
            Self::Pe { .. } => "Windows executable (PE)",
            Self::Msi => "Windows Installer package (MSI)",
            Self::OtherCfb => "OLE2 compound file (not an MSI)",
            Self::Unknown => "Not a Windows binary",
        }
    }

    /// `true` for a launchable Windows program or installer (non-DLL PE or MSI).
    pub fn is_windows_program(self) -> bool {
        matches!(
            self,
            Self::Pe {
                is_dll: false,
                subsystem,
                ..
            } if subsystem != SUBSYSTEM_NATIVE_SYS
        ) || matches!(self, Self::Msi)
    }

    pub fn is_pe_or_msi(self) -> bool {
        matches!(self, Self::Pe { .. } | Self::Msi)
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
    GameEngine {
        engine: &'static str,
        prefers_dx12: bool,
    },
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeGuardBlock {
    pub filename: String,
    pub threat_name: String,
    pub risk_score: u8,
    pub is_security_threat: bool,
    pub reason: String,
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
    pub file_description: Option<String>,
    /// `true` when COFF `Characteristics` has `IMAGE_FILE_DLL` (0x2000) set.
    pub is_dll: bool,
    /// Present only for Windows Installer packages (parsed from the CFB database, not a guess).
    pub msi: Option<MsiInfo>,
    pub extracted_icon_rgba: Option<IconRgba>,
    pub wx_sections_need_unpack_guard: bool,
    pub security: PeSecurityVerdict,
}

impl ParsedPeExecutable {
    pub fn display_name(&self) -> String {
        if let Some(ref d) = self.file_description {
            let t = d.trim();
            if !t.is_empty() && !t.eq_ignore_ascii_case("setup") {
                if let Some(ref p) = self.product_name {
                    let pt = p.trim();
                    if !pt.is_empty() {
                        return pt.to_string();
                    }
                }
                return t.to_string();
            }
        }
        if let Some(ref p) = self.product_name {
            let t = p.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
        let base = self
            .filename
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&self.filename);
        match base.rfind('.') {
            Some(i) if i > 0 => base[..i].to_string(),
            _ => base.to_string(),
        }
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

/// Largest file offset the parser will ever follow; keeps every `offset + small_constant`
/// computation free of `usize` overflow on `wasm32`.
const MAX_FILE_OFFSET: usize = 0x4000_0000;
const MAX_ICON_SIDE: u32 = 256;
const RES_HIGH: u32 = 0x8000_0000;

fn read_u16_le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64_le(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off.checked_add(8)?)?;
    Some(u64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

fn read_cstr(b: &[u8], off: usize, max_len: usize) -> Option<String> {
    if off >= b.len() {
        return None;
    }
    let end = off.saturating_add(max_len).min(b.len());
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
                let off = (s.raw_ptr as usize).saturating_add(delta as usize);
                return (off < MAX_FILE_OFFSET).then_some(off);
            }
        }
    }
    None
}

pub fn sha256_hex_str(bytes: &[u8]) -> String {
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
    let mut needle = Vec::with_capacity((key.len() + 1) * 2);
    for ch in key.encode_utf16() {
        needle.extend_from_slice(&ch.to_le_bytes());
    }
    needle.extend_from_slice(&[0, 0]);
    let pos = buf.windows(needle.len()).position(|w| w == needle.as_slice())?;
    let mut cur = pos + needle.len();
    while cur % 4 != 0 && cur < buf.len() {
        cur += 1;
    }
    while cur + 2 <= buf.len() && buf[cur] == 0 && buf[cur + 1] == 0 {
        cur += 2;
    }
    let mut units = Vec::new();
    while cur + 2 <= buf.len() && units.len() < 128 {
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

/// Identifies `bytes` strictly from `MZ` + `PE\0\0` signature / COFF machine / OptionalHeader magic,
/// or the OLE2 CFB magic `D0 CF 11 E0 A1 B1 1A E1` + Windows Installer root CLSID.
/// File names and URLs are never consulted.
pub fn identify_binary(bytes: &[u8]) -> BinaryKind {
    if bytes.len() >= 8 && bytes[..8] == OLE2_CFB_MAGIC {
        return match Cfb::parse(bytes) {
            Some(c) if c.root_clsid() == MSI_CLSID => BinaryKind::Msi,
            Some(_) => BinaryKind::OtherCfb,
            None => BinaryKind::Unknown,
        };
    }
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return BinaryKind::Unknown;
    }
    let Some(pe_off) = read_u32_le(bytes, 0x3C).map(|v| v as usize) else {
        return BinaryKind::Unknown;
    };
    if pe_off >= MAX_FILE_OFFSET || bytes.get(pe_off..pe_off + 4) != Some(b"PE\0\0".as_slice()) {
        return BinaryKind::Unknown;
    }
    let coff = pe_off + 4;
    let (Some(machine), Some(chars), Some(opt_size)) = (
        read_u16_le(bytes, coff),
        read_u16_le(bytes, coff + 18),
        read_u16_le(bytes, coff + 16),
    ) else {
        return BinaryKind::Unknown;
    };
    if opt_size < 70 {
        return BinaryKind::Unknown;
    }
    let opt = coff + 20;
    let (Some(magic), Some(subsystem)) = (read_u16_le(bytes, opt), read_u16_le(bytes, opt + 68))
    else {
        return BinaryKind::Unknown;
    };
    let arch = match (machine, magic) {
        (IMAGE_FILE_MACHINE_I386, PE32_MAGIC) => PeArch::X86Wow64,
        (IMAGE_FILE_MACHINE_AMD64, PE32_PLUS_MAGIC) => PeArch::X86_64,
        (IMAGE_FILE_MACHINE_ARM64, PE32_PLUS_MAGIC) => PeArch::Arm64,
        _ => return BinaryKind::Unknown,
    };
    BinaryKind::Pe {
        arch,
        is_dll: (chars & 0x2000) != 0,
        subsystem,
    }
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
            let thunk_rva = if orig_first_thunk != 0 {
                orig_first_thunk
            } else {
                first_thunk
            };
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
                        rva_to_offset(sections, ibn_rva.saturating_add(2))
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
        let Some(nrva) = read_u32_le(bytes, no.saturating_add(i * 4)) else {
            break;
        };
        let Some(ord) = read_u16_le(bytes, oo.saturating_add(i * 2)) else {
            break;
        };
        let fn_rva = read_u32_le(bytes, fo.saturating_add((ord as usize) * 4)).unwrap_or(0);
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

// =============================================================================
// `.rsrc` ICON DECODING: PNG (Vista+ compressed) + DIB (1/4/8/24/32-bpp + AND mask) + `.ico`
// =============================================================================

#[derive(Default)]
struct ExtractedResources {
    product_name: Option<String>,
    company_name: Option<String>,
    file_version: Option<String>,
    file_description: Option<String>,
    requires_admin_manifest: bool,
    dpi_aware_v2: bool,
    icon_rgba: Option<IconRgba>,
    accelerators: Vec<AccelEntry>,
}

fn be_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

/// Decodes a non-interlaced 8-bit PNG (gray, gray+alpha, RGB, RGBA, palette) into RGBA8.
pub fn decode_png_rgba(data: &[u8]) -> Option<IconRgba> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if data.len() < 33 || data[..8] != SIG {
        return None;
    }
    let mut pos = 8usize;
    let (mut w, mut h, mut depth, mut ctype, mut interlace) = (0u32, 0u32, 0u8, 0u8, 0u8);
    let mut have_ihdr = false;
    let mut idat: Vec<u8> = Vec::new();
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    while pos + 12 <= data.len() {
        let len = be_u32(data, pos)? as usize;
        let ty = data.get(pos + 4..pos + 8)?;
        let body = data.get(pos + 8..pos.checked_add(8)?.checked_add(len)?)?;
        match ty {
            b"IHDR" if body.len() >= 13 => {
                w = be_u32(body, 0)?;
                h = be_u32(body, 4)?;
                depth = body[8];
                ctype = body[9];
                interlace = body[12];
                have_ihdr = true;
            }
            b"PLTE" => palette = body.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect(),
            b"tRNS" => trns = body.to_vec(),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        pos = pos.checked_add(12)?.checked_add(len)?;
    }
    if !have_ihdr
        || depth != 8
        || interlace != 0
        || w == 0
        || h == 0
        || w > MAX_ICON_SIDE
        || h > MAX_ICON_SIDE
    {
        return None;
    }
    let channels = match ctype {
        0 | 3 => 1usize,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    if idat.len() < 3 || (idat[0] & 0x0F) != 8 {
        return None;
    }
    let z_off = if (idat[1] & 0x20) != 0 { 6 } else { 2 };
    if idat.len() <= z_off {
        return None;
    }
    let (wu, hu) = (w as usize, h as usize);
    let stride = wu * channels;
    let raw =
        crate::archive_studio::inflate_raw_bounded(&idat[z_off..], (stride + 1) * hu + 16).ok()?;
    if raw.len() < (stride + 1) * hu {
        return None;
    }
    let mut cur = vec![0u8; stride * hu];
    for y in 0..hu {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= channels {
                cur[y * stride + x - channels]
            } else {
                0
            };
            let b = if y > 0 {
                cur[(y - 1) * stride + x]
            } else {
                0
            };
            let c = if y > 0 && x >= channels {
                cur[(y - 1) * stride + x - channels]
            } else {
                0
            };
            let add = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i32::from(a) + i32::from(b) - i32::from(c);
                    let (pa, pb, pc) = (
                        (p - i32::from(a)).abs(),
                        (p - i32::from(b)).abs(),
                        (p - i32::from(c)).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => return None,
            };
            cur[y * stride + x] = line[x].wrapping_add(add);
        }
    }
    let mut out = vec![0u8; wu * hu * 4];
    for i in 0..wu * hu {
        let s = i * channels;
        let (r, g, b, a) = match ctype {
            0 => (cur[s], cur[s], cur[s], 255),
            4 => (cur[s], cur[s], cur[s], cur[s + 1]),
            2 => (cur[s], cur[s + 1], cur[s + 2], 255),
            3 => {
                let idx = cur[s] as usize;
                let p = palette.get(idx).copied().unwrap_or([0, 0, 0]);
                (p[0], p[1], p[2], trns.get(idx).copied().unwrap_or(255))
            }
            _ => (cur[s], cur[s + 1], cur[s + 2], cur[s + 3]),
        };
        out[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, a]);
    }
    Some((w, h, out))
}

/// Decodes an icon DIB (`BITMAPINFOHEADER` with doubled height: XOR bitmap + 1bpp AND mask).
pub fn decode_dib_icon_rgba(data: &[u8]) -> Option<IconRgba> {
    let hdr_sz = read_u32_le(data, 0)? as usize;
    if !(40..=124).contains(&hdr_sz) || hdr_sz >= data.len() {
        return None;
    }
    let w = read_u32_le(data, 4)?;
    let raw_h = read_u32_le(data, 8)?;
    let h = raw_h / 2;
    let bpp = read_u16_le(data, 14)? as usize;
    let compression = read_u32_le(data, 16)?;
    let clr_used = read_u32_le(data, 32)? as usize;
    if w == 0
        || h == 0
        || w > MAX_ICON_SIDE
        || h > MAX_ICON_SIDE
        || !matches!(bpp, 1 | 4 | 8 | 24 | 32)
    {
        return None;
    }
    if compression != 0 && compression != 3 {
        return None;
    }
    let (wu, hu) = (w as usize, h as usize);
    let mut off = hdr_sz;
    if compression == 3 && hdr_sz == 40 {
        off += 12; // BI_BITFIELDS colour masks
    }
    let mut palette: Vec<[u8; 3]> = Vec::new();
    if bpp <= 8 {
        let n = if clr_used > 0 {
            clr_used.min(1 << bpp)
        } else {
            1 << bpp
        };
        for i in 0..n {
            let e = data.get(off + i * 4..off + i * 4 + 4)?;
            palette.push([e[2], e[1], e[0]]);
        }
        off += n * 4;
    }
    let xor_stride = (wu * bpp).div_ceil(32) * 4;
    let and_stride = wu.div_ceil(32) * 4;
    let xor = data.get(off..off.checked_add(xor_stride.checked_mul(hu)?)?)?;
    let and_off = off + xor_stride * hu;
    let and_mask = data.get(and_off..and_off.checked_add(and_stride * hu)?);
    let mask_bit = |x: usize, row: usize| -> bool {
        and_mask
            .and_then(|m| m.get(row * and_stride + x / 8))
            .is_some_and(|b| (b >> (7 - (x % 8))) & 1 == 1)
    };
    let mut any_alpha = false;
    if bpp == 32 {
        for y in 0..hu {
            for x in 0..wu {
                if xor[y * xor_stride + x * 4 + 3] != 0 {
                    any_alpha = true;
                }
            }
        }
    }
    let mut out = vec![0u8; wu * hu * 4];
    for y in 0..hu {
        let src_row = hu - 1 - y; // DIB rows are bottom-up
        for x in 0..wu {
            let row = &xor[src_row * xor_stride..(src_row + 1) * xor_stride];
            let (r, g, b, mut a) = match bpp {
                32 => (row[x * 4 + 2], row[x * 4 + 1], row[x * 4], row[x * 4 + 3]),
                24 => (row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255),
                8 => {
                    let p = palette.get(row[x] as usize).copied().unwrap_or([0, 0, 0]);
                    (p[0], p[1], p[2], 255)
                }
                4 => {
                    let byte = row[x / 2];
                    let idx = if x % 2 == 0 { byte >> 4 } else { byte & 0x0F };
                    let p = palette.get(idx as usize).copied().unwrap_or([0, 0, 0]);
                    (p[0], p[1], p[2], 255)
                }
                _ => {
                    let idx = (row[x / 8] >> (7 - (x % 8))) & 1;
                    let p = palette.get(idx as usize).copied().unwrap_or([0, 0, 0]);
                    (p[0], p[1], p[2], 255)
                }
            };
            if bpp != 32 || !any_alpha {
                a = if mask_bit(x, src_row) { 0 } else { 255 };
            }
            let d = (y * wu + x) * 4;
            out[d..d + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    Some((w, h, out))
}

pub fn decode_icon_payload(data: &[u8]) -> Option<IconRgba> {
    if data.len() >= 8 && data[..4] == [0x89, b'P', b'N', b'G'] {
        decode_png_rgba(data)
    } else {
        decode_dib_icon_rgba(data)
    }
}

/// Downscales an RGBA icon smoothly using premultiplied-alpha box filtering if its dimensions
/// exceed `max_side` (e.g. `256x256` -> `48x48` for crisp Desktop & Files VFS icons).
pub fn scale_icon_rgba_max(icon: &IconRgba, max_side: u32) -> IconRgba {
    let (sw, sh, ref src) = *icon;
    if max_side == 0 || sw == 0 || sh == 0 || (sw <= max_side && sh <= max_side) {
        return icon.clone();
    }
    let (dw, dh) = if sw >= sh {
        (max_side, ((sh * max_side) / sw).max(1))
    } else {
        (((sw * max_side) / sh).max(1), max_side)
    };
    let mut dst = vec![0u8; (dw * dh * 4) as usize];
    for dy in 0..dh {
        let y0 = (dy * sh / dh) as usize;
        let y1 = (((dy + 1) * sh).div_ceil(dh)).min(sh) as usize;
        for dx in 0..dw {
            let x0 = (dx * sw / dw) as usize;
            let x1 = (((dx + 1) * sw).div_ceil(dw)).min(sw) as usize;
            let (mut pr, mut pg, mut pb, mut pa, mut cnt) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for sy in y0..y1.max(y0 + 1) {
                for sx in x0..x1.max(x0 + 1) {
                    let si = (sy * (sw as usize) + sx) * 4;
                    if let Some(px) = src.get(si..si + 4) {
                        let a = u64::from(px[3]);
                        pr += u64::from(px[0]) * a;
                        pg += u64::from(px[1]) * a;
                        pb += u64::from(px[2]) * a;
                        pa += a;
                        cnt += 1;
                    }
                }
            }
            let di = ((dy * dw + dx) * 4) as usize;
            if pa > 0 && cnt > 0 {
                let out_a = (pa / cnt).min(255) as u8;
                dst[di] = (pr / pa).min(255) as u8;
                dst[di + 1] = (pg / pa).min(255) as u8;
                dst[di + 2] = (pb / pa).min(255) as u8;
                dst[di + 3] = out_a;
            }
        }
    }
    (dw, dh, dst)
}

/// Ranks icon candidates: closest to a 48–64 px display size, >=32 px preferred, 32-bpp preferred.
fn icon_rank(side: u32, bpp: u16) -> i32 {
    let mut r = (side as i32 - 48).abs();
    if side < 32 {
        r += 60;
    }
    if bpp < 32 {
        r += 90;
    }
    if bpp < 8 {
        r += 80;
    }
    r
}

/// Picks and decodes the best image of a standalone `.ico` file (`ICONDIR` + `ICONDIRENTRY[]`).
pub fn decode_ico_file_best(ico: &[u8]) -> Option<IconRgba> {
    if read_u16_le(ico, 0)? != 0 || read_u16_le(ico, 2)? != 1 {
        return None;
    }
    let count = (read_u16_le(ico, 4)? as usize).min(64);
    let mut cands: Vec<(i32, usize, usize)> = Vec::new();
    for i in 0..count {
        let e = 6 + i * 16;
        let w = if *ico.get(e)? == 0 {
            256
        } else {
            u32::from(ico[e])
        };
        let h = if *ico.get(e + 1)? == 0 {
            256
        } else {
            u32::from(ico[e + 1])
        };
        let bpp = read_u16_le(ico, e + 6)?;
        let size = read_u32_le(ico, e + 8)? as usize;
        let off = read_u32_le(ico, e + 12)? as usize;
        cands.push((icon_rank(w.max(h), bpp), off, size));
    }
    cands.sort_by_key(|c| c.0);
    for (_, off, size) in cands {
        if let Some(end) = off.checked_add(size)
            && let Some(p) = ico.get(off..end)
            && let Some(img) = decode_icon_payload(p)
        {
            return Some(img);
        }
    }
    None
}

#[derive(Clone, Copy)]
struct ResLeaf {
    type_id: u32,
    name_id: u32,
    off: usize,
    size: usize,
}

/// Walks the 3-level PE resource directory (`Type -> Name/ID -> Language -> DATA_ENTRY`) and
/// returns every leaf with its resolved file offset. All offsets are bounds-checked.
fn collect_resource_leaves(
    bytes: &[u8],
    sections: &[PeSectionInfo],
    dir: DataDirEntry,
) -> Vec<ResLeaf> {
    let mut leaves = Vec::new();
    if dir.rva == 0 || dir.size < 16 {
        return leaves;
    }
    let Some(base) = rva_to_offset(sections, dir.rva) else {
        return leaves;
    };
    let entries = |dir_off: usize| -> Vec<(u32, u32)> {
        let mut list = Vec::new();
        let (Some(named), Some(ids)) = (
            read_u16_le(bytes, dir_off.saturating_add(12)),
            read_u16_le(bytes, dir_off.saturating_add(14)),
        ) else {
            return list;
        };
        let total = (named as usize + ids as usize).min(256);
        for i in 0..total {
            let e = dir_off.saturating_add(16 + i * 8);
            let (Some(id), Some(sub)) = (read_u32_le(bytes, e), read_u32_le(bytes, e + 4)) else {
                break;
            };
            list.push((id, sub));
        }
        list
    };
    let mut budget = 20_000usize;
    for (type_raw, sub1) in entries(base) {
        if (sub1 & RES_HIGH) == 0 {
            continue;
        }
        let type_id = if (type_raw & RES_HIGH) != 0 {
            u32::MAX
        } else {
            type_raw
        };
        let Some(l2) = base.checked_add((sub1 & 0x7FFF_FFFF) as usize) else {
            continue;
        };
        for (name_raw, sub2) in entries(l2) {
            if (sub2 & RES_HIGH) == 0 {
                continue;
            }
            let name_id = if (name_raw & RES_HIGH) != 0 {
                u32::MAX
            } else {
                name_raw
            };
            let Some(l3) = base.checked_add((sub2 & 0x7FFF_FFFF) as usize) else {
                continue;
            };
            for (_lang, sub3) in entries(l3) {
                budget = budget.saturating_sub(1);
                if budget == 0 || leaves.len() >= 4096 {
                    return leaves;
                }
                if (sub3 & RES_HIGH) != 0 {
                    continue;
                }
                let Some(de) = base.checked_add(sub3 as usize) else {
                    continue;
                };
                let (Some(data_rva), Some(size)) =
                    (read_u32_le(bytes, de), read_u32_le(bytes, de + 4))
                else {
                    continue;
                };
                let size = size as usize;
                let Some(off) = rva_to_offset(sections, data_rva) else {
                    continue;
                };
                if size == 0 || off.checked_add(size).is_none_or(|end| end > bytes.len()) {
                    continue;
                }
                leaves.push(ResLeaf {
                    type_id,
                    name_id,
                    off,
                    size,
                });
            }
        }
    }
    leaves
}

/// Resolves `RT_GROUP_ICON` (`GRPICONDIR`) -> `RT_ICON` leaves by id and decodes the best image.
fn icon_from_group(bytes: &[u8], leaves: &[ResLeaf], group: &ResLeaf) -> Option<IconRgba> {
    let g = bytes.get(group.off..group.off + group.size)?;
    if read_u16_le(g, 0)? != 0 || read_u16_le(g, 2)? != 1 {
        return None;
    }
    let count = (read_u16_le(g, 4)? as usize).min(32);
    let mut cands: Vec<(i32, u32)> = Vec::new();
    for i in 0..count {
        let e = 6 + i * 14;
        let w = if *g.get(e)? == 0 {
            256
        } else {
            u32::from(g[e])
        };
        let h = if *g.get(e + 1)? == 0 {
            256
        } else {
            u32::from(g[e + 1])
        };
        let bpp = read_u16_le(g, e + 6)?;
        let id = u32::from(read_u16_le(g, e + 12)?);
        cands.push((icon_rank(w.max(h), bpp), id));
    }
    cands.sort_by_key(|c| c.0);
    for (_, id) in cands {
        if let Some(leaf) = leaves.iter().find(|l| l.type_id == RT_ICON && l.name_id == id)
            && let Some(p) = bytes.get(leaf.off..leaf.off + leaf.size)
            && let Some(img) = decode_icon_payload(p)
        {
            return Some(img);
        }
    }
    None
}

fn pick_icon(bytes: &[u8], leaves: &[ResLeaf]) -> Option<IconRgba> {
    let mut groups: Vec<&ResLeaf> = leaves
        .iter()
        .filter(|l| l.type_id == RT_GROUP_ICON)
        .collect();
    groups.sort_by_key(|g| g.name_id);
    for g in groups {
        if let Some(img) = icon_from_group(bytes, leaves, g) {
            return Some(img);
        }
    }
    // Fallback when RT_GROUP_ICON uses a named resource ID (`u32::MAX`) or is stripped:
    // rank all decodable RT_ICON entries and pick the sharpest 32–64px candidate!
    let mut best: Option<(i32, IconRgba)> = None;
    for l in leaves.iter().filter(|l| l.type_id == RT_ICON) {
        if let Some(p) = bytes.get(l.off..l.off + l.size)
            && let Some(img) = decode_icon_payload(p)
        {
            let bpp = read_u16_le(p, 14).unwrap_or(32);
            let rank = icon_rank(img.0.max(img.1), bpp);
            if best.as_ref().is_none_or(|(br, _)| rank < *br) {
                best = Some((rank, img));
            }
        }
    }
    best.map(|(_, img)| img)
}

fn parse_resource_directory(
    bytes: &[u8],
    sections: &[PeSectionInfo],
    dir: DataDirEntry,
) -> ExtractedResources {
    let mut res = ExtractedResources::default();
    let leaves = collect_resource_leaves(bytes, sections, dir);
    for l in &leaves {
        let Some(payload) = bytes.get(l.off..l.off + l.size) else {
            continue;
        };
        match l.type_id {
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
                if res.file_description.is_none() {
                    res.file_description = extract_utf16le_kv(payload, "FileDescription");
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
            RT_ACCELERATOR if res.accelerators.is_empty() => {
                res.accelerators = parse_rt_accelerator(payload);
            }
            _ => {}
        }
    }
    res.icon_rgba = pick_icon(bytes, &leaves);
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

/// Searches the PE overlay (bytes after the last section's raw data) for SFX archive signatures.
fn overlay_has_sfx_signature(bytes: &[u8], sections: &[PeSectionInfo]) -> bool {
    let end = sections
        .iter()
        .map(|s| (s.raw_ptr as usize).saturating_add(s.raw_size as usize))
        .max()
        .unwrap_or(0);
    let Some(tail) = bytes.get(end.min(bytes.len())..) else {
        return false;
    };
    let head = &tail[..tail.len().min(96 * 1024)];
    contains_ascii_pattern(head, b"Rar!\x1a\x07")
        || contains_ascii_pattern(head, b"7z\xBC\xAF\x27\x1C")
        || contains_ascii_pattern(head, b";!@Install@!UTF-8!")
}

fn parse_msi_package(
    filename: &str,
    bytes: &[u8],
    sha256_hex: String,
) -> Result<ParsedPeExecutable, Errno> {
    let msi = parse_msi(bytes).ok_or(Errno::NotSupported)?;
    let product = msi
        .product_name
        .clone()
        .or_else(|| msi.summary.subject.clone())
        .filter(|s| !s.trim().is_empty());
    let company = msi
        .manufacturer
        .clone()
        .or_else(|| msi.summary.author.clone());
    let icon = msi.icon_ico.as_deref().and_then(decode_ico_file_best);
    let signed = msi.has_digital_signature;
    let summary = format!(
        "MSI CFB database parsed ({} · msiexec Tier B Wine64 Bottle){}",
        msi.platform.label(),
        if signed {
            " · DigitalSignature stream present"
        } else {
            ""
        }
    );
    Ok(ParsedPeExecutable {
        filename: filename.to_string(),
        sha256_hex,
        file_size: bytes.len(),
        arch: PeArch::MsiPackage,
        flavor: ExeFlavor::MsiInstaller,
        subsystem: SUBSYSTEM_WINDOWS_GUI,
        entry_rva: 0,
        preferred_base: 0,
        size_of_image: bytes.len() as u32,
        aslr_capable: false,
        nx_compat: false,
        sections: Vec::new(),
        data_dirs: [DataDirEntry { rva: 0, size: 0 }; 16],
        imports: Vec::new(),
        delay_imports: Vec::new(),
        exports: Vec::new(),
        export_forwarders: Vec::new(),
        api_set_mappings: Vec::new(),
        seh_functions: Vec::new(),
        accelerators: Vec::new(),
        has_seh_pdata: false,
        has_tls_callbacks: false,
        has_authenticode: signed,
        requires_admin_manifest: false,
        dpi_aware_v2: false,
        product_name: product,
        company_name: company,
        file_version: msi.product_version.clone(),
        file_description: msi.summary.comments.clone(),
        is_dll: false,
        extracted_icon_rgba: icon,
        wx_sections_need_unpack_guard: false,
        security: PeSecurityVerdict {
            allowed: true,
            ring0_blocked: false,
            authenticode_present: signed,
            requires_admin_manifest: false,
            wx_unpack_guard_active: false,
            risk_score: if signed { 12 } else { 26 },
            summary,
        },
        msi: Some(msi),
    })
}

/// Parses a Windows `.exe`/`.dll` (PE32 x86 `0x014c`, PE32+ x64 `0x8664` / ARM64 `0xaa64`) or
/// `.msi` (CFB `D0CF11E0A1B11AE1`) strictly from its **bytes**.
///
/// `filename` is stored only as a fallback display label; classification never inspects `filename`.
pub fn parse_any_pe_or_msi(
    filename: &str,
    bytes: &[u8],
    wx_policy: WxExecutionPolicy,
) -> Result<ParsedPeExecutable, Errno> {
    let sha256_hex = sha256_hex_str(bytes);

    match identify_binary(bytes) {
        BinaryKind::Msi => return parse_msi_package(filename, bytes, sha256_hex),
        BinaryKind::OtherCfb => return Err(Errno::NotSupported),
        BinaryKind::Unknown => return Err(Errno::Inval),
        BinaryKind::Pe { .. } => {}
    }

    let pe_off = read_u32_le(bytes, 0x3C).ok_or(Errno::Inval)? as usize;
    let coff = pe_off + 4;
    let machine = read_u16_le(bytes, coff).ok_or(Errno::Inval)?;
    let num_sections = read_u16_le(bytes, coff + 2).ok_or(Errno::Inval)? as usize;
    let opt_size = read_u16_le(bytes, coff + 16).ok_or(Errno::Inval)? as usize;
    let coff_chars = read_u16_le(bytes, coff + 18).ok_or(Errno::Inval)?;
    let opt = coff + 20;
    let magic = read_u16_le(bytes, opt).ok_or(Errno::Inval)?;
    let (arch, is_pe32_plus) = match (machine, magic) {
        (IMAGE_FILE_MACHINE_I386, PE32_MAGIC) => (PeArch::X86Wow64, false),
        (IMAGE_FILE_MACHINE_AMD64, PE32_PLUS_MAGIC) => (PeArch::X86_64, true),
        (IMAGE_FILE_MACHINE_ARM64, PE32_PLUS_MAGIC) => (PeArch::Arm64, true),
        _ => return Err(Errno::NotSupported),
    };
    let hdr_min = if is_pe32_plus { 112 } else { 96 };
    if opt_size < hdr_min || opt + opt_size > bytes.len() {
        return Err(Errno::Inval);
    }

    let entry_rva = read_u32_le(bytes, opt + 16).ok_or(Errno::Inval)?;
    let preferred_base = if is_pe32_plus {
        read_u64_le(bytes, opt + 24).ok_or(Errno::Inval)?
    } else {
        read_u32_le(bytes, opt + 28).ok_or(Errno::Inval)? as u64
    };
    let size_of_image = read_u32_le(bytes, opt + 56).ok_or(Errno::Inval)?;
    let subsystem = read_u16_le(bytes, opt + 68).ok_or(Errno::Inval)?;
    let dll_chars = read_u16_le(bytes, opt + 70).ok_or(Errno::Inval)?;
    let is_dll = (coff_chars & 0x2000) != 0;

    // Security Law: NEVER allow Ring-0 Windows `.sys` drivers!
    if subsystem == SUBSYSTEM_NATIVE_SYS {
        return Err(Errno::Perm);
    }

    // Parse all 16 Data Directories
    let dd_off = opt + hdr_min;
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
    let n_secs = num_sections.min(96);
    let mut sections = Vec::with_capacity(n_secs);
    let mut wx_sections_need_unpack_guard = false;
    for i in 0..n_secs {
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
    let (exports, export_forwarders) =
        parse_export_directory(bytes, &sections, data_dirs[DIR_EXPORT]);
    let rsrc = parse_resource_directory(bytes, &sections, data_dirs[DIR_RESOURCE]);

    let mut api_set_mappings: Vec<(String, String)> = Vec::new();
    for (dll, _) in imports.iter().chain(delay_imports.iter()) {
        if let Some(host) = ApiSetSchema::resolve(dll)
            && !api_set_mappings.iter().any(|(k, _)| k == dll)
        {
            api_set_mappings.push((dll.clone(), host.to_string()));
        }
    }
    let seh_functions =
        if data_dirs[DIR_EXCEPTION].rva != 0 && data_dirs[DIR_EXCEPTION].size >= 12 {
            rva_to_offset(&sections, data_dirs[DIR_EXCEPTION].rva)
                .map(|off| {
                    let end = off
                        .saturating_add(data_dirs[DIR_EXCEPTION].size as usize)
                        .min(bytes.len());
                    parse_pdata_table(bytes.get(off..end).unwrap_or(&[]))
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

    // Classify executable flavor strictly from binary bytes (NEVER filename!).
    let flavor = if contains_ascii_pattern(bytes, b"NullsoftInst") {
        ExeFlavor::NsisInstaller
    } else if contains_ascii_pattern(bytes, b"Inno Setup Setup Data")
        || contains_ascii_pattern(bytes, b"Inno Setup Messages")
    {
        ExeFlavor::InnoSetupInstaller
    } else if overlay_has_sfx_signature(bytes, &sections) {
        ExeFlavor::SelfExtractingArchive
    } else if has_clr {
        ExeFlavor::DotNetManaged
    } else if imports
        .iter()
        .any(|(d, _)| d == "chrome_elf.dll" || d == "libcef.dll")
    {
        ExeFlavor::ElectronApp
    } else if imports
        .iter()
        .any(|(d, _)| d == "d3d12.dll" || d == "d3d11.dll")
    {
        let dx12 = imports.iter().any(|(d, _)| d == "d3d12.dll");
        let engine = if contains_ascii_pattern(bytes, b"UnrealEngine") {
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
    let tier_lbl = match arch {
        PeArch::X86Wow64 => "Tier A (WASM x86 v86) / Tier B (Wine64 WoW64)",
        PeArch::X86_64 => "Tier B (Server Wine64 Bottle)",
        PeArch::Arm64 => "PE32+ ARM64 (static analysis)",
        PeArch::MsiPackage => "Tier B (Server Wine64 msiexec)",
    };
    let summary = if wx_sections_need_unpack_guard {
        format!("W+X packer section detected · Ring-0 blocked · {tier_lbl}")
    } else if has_authenticode {
        format!("Strict W^X · Authenticode block present · {tier_lbl}")
    } else {
        format!("Strict W^X · Unsigned PE · {tier_lbl}")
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
        file_description: rsrc.file_description,
        is_dll,
        msi: None,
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

/// Real import & launch gatekeeper:
/// 1. Blocks Unicode BiDi/RTL filename spoofing (`U+202E`) and disguised double-extension traps (`invoice.pdf.exe`).
/// 2. Blocks EICAR malware test payloads.
/// 3. Blocks Ring-0 Windows `.sys` kernel drivers (`SUBSYSTEM_NATIVE_SYS`, `ntoskrnl.exe` imports, or `.sys`).
/// 4. Validates real `MZ`+`PE\0\0` (`0x014c`/`0x8664`) or `D0CF11E0A1B11AE1` (`MSI_CLSID`) magic bytes.
pub fn verify_and_parse_pe_or_msi(
    filename: &str,
    bytes: &[u8],
    wx_policy: WxExecutionPolicy,
) -> Result<ParsedPeExecutable, PeGuardBlock> {
    let dec = inspect_filename_deception(filename);
    if dec.deceptive {
        let threat = if dec.has_rtl_override {
            "Trojan.BiDiRtl.FilenameSpoof"
        } else {
            "Trojan.DoubleExt.DisguisedExecutable"
        };
        return Err(PeGuardBlock {
            filename: dec.revealed_name,
            threat_name: String::from(threat),
            risk_score: 95,
            is_security_threat: true,
            reason: dec.warning,
        });
    }

    if contains_ascii_pattern(bytes, b"X5O!P%@AP[4\\PZX54(P^)7CC)7}$EICAR") {
        return Err(PeGuardBlock {
            filename: filename.to_string(),
            threat_name: String::from("EICAR-Test-Signature"),
            risk_score: 100,
            is_security_threat: true,
            reason: String::from("Matched standard EICAR anti-malware test signature."),
        });
    }

    let base_low = filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(filename)
        .to_ascii_lowercase();
    if base_low.ends_with(".sys") {
        return Err(PeGuardBlock {
            filename: filename.to_string(),
            threat_name: String::from("Ring0.KernelDriver.Blocked"),
            risk_score: 98,
            is_security_threat: true,
            reason: String::from(
                "Ring-0 Windows kernel drivers (.sys) are prohibited inside user-mode Bottles.",
            ),
        });
    }

    match parse_any_pe_or_msi(filename, bytes, wx_policy) {
        Ok(parsed) => Ok(parsed),
        Err(Errno::Perm) => Err(PeGuardBlock {
            filename: filename.to_string(),
            threat_name: String::from("Ring0.KernelDriver.Blocked"),
            risk_score: 98,
            is_security_threat: true,
            reason: String::from(
                "Binary uses NATIVE_SYS subsystem, imports Ring-0 kernel modules, or violates W^X policy.",
            ),
        }),
        Err(Errno::NotSupported) => Err(PeGuardBlock {
            filename: filename.to_string(),
            threat_name: String::from("UnsupportedBinaryFormat"),
            risk_score: 0,
            is_security_threat: false,
            reason: String::from(
                "Unsupported machine architecture or non-MSI OLE2 compound document.",
            ),
        }),
        Err(_) => Err(PeGuardBlock {
            filename: filename.to_string(),
            threat_name: String::from("InvalidBinaryHeader"),
            risk_score: 0,
            is_security_threat: false,
            reason: String::from(
                "File does not begin with valid MZ+PE (0x014c/0x8664) or CFB MSI magic bytes.",
            ),
        }),
    }
}

// =============================================================================
// TEST-FIXTURE BYTE BUILDERS — structurally valid PE32 / PE32+ images for unit tests.
// NEVER used by any launch, import, or UI path!
// =============================================================================

#[derive(Clone, Debug)]
pub struct IconFixture {
    pub side: u32,
    pub bpp: u16,
    pub png: bool,
    pub rgb: (u8, u8, u8),
}

#[derive(Clone, Debug)]
pub struct PeFixtureSpec {
    pub machine: u16,
    pub dll: bool,
    pub subsystem: u16,
    pub imports: Vec<(String, Vec<String>)>,
    pub product_name: Option<String>,
    pub company_name: Option<String>,
    pub file_version: Option<String>,
    pub file_description: Option<String>,
    pub icons: Vec<IconFixture>,
    pub manifest_admin: bool,
    pub wx_text: bool,
    pub text_marker: Vec<u8>,
    pub overlay: Vec<u8>,
    pub clr: bool,
}

impl PeFixtureSpec {
    pub fn gui_x86() -> Self {
        Self {
            machine: IMAGE_FILE_MACHINE_I386,
            dll: false,
            subsystem: SUBSYSTEM_WINDOWS_GUI,
            imports: vec![
                (
                    String::from("KERNEL32.dll"),
                    vec![String::from("CreateFileW"), String::from("ExitProcess")],
                ),
                (
                    String::from("USER32.dll"),
                    vec![String::from("CreateWindowExW")],
                ),
            ],
            product_name: Some(String::from("Fixture Tool")),
            company_name: Some(String::from("Fixture Co")),
            file_version: Some(String::from("1.2.3.4")),
            file_description: Some(String::from("Fixture description")),
            icons: Vec::new(),
            manifest_admin: false,
            wx_text: false,
            text_marker: Vec::new(),
            overlay: Vec::new(),
            clr: false,
        }
    }

    pub fn gui_x64() -> Self {
        let mut s = Self::gui_x86();
        s.machine = IMAGE_FILE_MACHINE_AMD64;
        s
    }
}

fn fx_put16(v: &mut [u8], off: usize, x: u16) {
    v[off..off + 2].copy_from_slice(&x.to_le_bytes());
}
fn fx_put32(v: &mut [u8], off: usize, x: u32) {
    v[off..off + 4].copy_from_slice(&x.to_le_bytes());
}
fn fx_utf16z(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    for u in s.encode_utf16() {
        v.extend_from_slice(&u.to_le_bytes());
    }
    v.extend_from_slice(&[0, 0]);
    v
}
fn fx_pad4(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0);
    }
}

fn fx_ver_node(
    key: &str,
    value: &[u8],
    value_len_field: u16,
    wtype: u16,
    children: &[u8],
) -> Vec<u8> {
    let mut v = vec![0u8; 6];
    v.extend_from_slice(&fx_utf16z(key));
    fx_pad4(&mut v);
    v.extend_from_slice(value);
    if !children.is_empty() {
        fx_pad4(&mut v);
        v.extend_from_slice(children);
    }
    let len = v.len() as u16;
    fx_put16(&mut v, 0, len);
    fx_put16(&mut v, 2, value_len_field);
    fx_put16(&mut v, 4, wtype);
    v
}

fn fx_version_info(spec: &PeFixtureSpec) -> Vec<u8> {
    let mut strings = Vec::new();
    for (k, val) in [
        ("CompanyName", &spec.company_name),
        ("FileDescription", &spec.file_description),
        ("FileVersion", &spec.file_version),
        ("ProductName", &spec.product_name),
    ] {
        if let Some(val) = val {
            let value = fx_utf16z(val);
            let node = fx_ver_node(k, &value, (value.len() / 2) as u16, 1, &[]);
            strings.extend_from_slice(&node);
            fx_pad4(&mut strings);
        }
    }
    let table = fx_ver_node("040904B0", &[], 0, 1, &strings);
    let mut sfi_children = table;
    fx_pad4(&mut sfi_children);
    let sfi = fx_ver_node("StringFileInfo", &[], 0, 1, &sfi_children);
    let mut fixed = vec![0u8; 52];
    fx_put32(&mut fixed, 0, 0xFEEF_04BD);
    fx_put32(&mut fixed, 4, 0x0001_0000);
    let mut kids = sfi;
    fx_pad4(&mut kids);
    fx_ver_node("VS_VERSION_INFO", &fixed, 52, 0, &kids)
}

fn fx_dib_icon(ic: &IconFixture) -> Vec<u8> {
    let side = ic.side as usize;
    let bpp = ic.bpp as usize;
    let xor_stride = (side * bpp).div_ceil(32) * 4;
    let and_stride = side.div_ceil(32) * 4;
    let mut d = vec![0u8; 40];
    fx_put32(&mut d, 0, 40);
    fx_put32(&mut d, 4, ic.side);
    fx_put32(&mut d, 8, ic.side * 2);
    fx_put16(&mut d, 12, 1);
    fx_put16(&mut d, 14, ic.bpp);
    fx_put32(&mut d, 20, (xor_stride * side + and_stride * side) as u32);
    if bpp == 8 {
        fx_put32(&mut d, 32, 2);
        d.extend_from_slice(&[ic.rgb.2, ic.rgb.1, ic.rgb.0, 0]);
        d.extend_from_slice(&[0, 0, 255, 0]);
    }
    let (r, g, b) = ic.rgb;
    let mut xor = vec![0u8; xor_stride * side];
    for y_top in 0..side {
        let row = side - 1 - y_top;
        for x in 0..side {
            let marker = x == 0 && y_top == 0;
            match bpp {
                32 => {
                    let o = row * xor_stride + x * 4;
                    let (pr, pg, pb) = if marker { (255, 0, 0) } else { (r, g, b) };
                    xor[o..o + 4].copy_from_slice(&[pb, pg, pr, 255]);
                }
                24 => {
                    let o = row * xor_stride + x * 3;
                    let (pr, pg, pb) = if marker { (255, 0, 0) } else { (r, g, b) };
                    xor[o..o + 3].copy_from_slice(&[pb, pg, pr]);
                }
                _ => xor[row * xor_stride + x] = u8::from(marker),
            }
        }
    }
    d.extend_from_slice(&xor);
    let mut mask = vec![0u8; and_stride * side];
    mask[(side - 1) * and_stride + (side - 1) / 8] |= 0x80 >> ((side - 1) % 8);
    d.extend_from_slice(&mask);
    d
}

/// Builds a PNG (RGBA, stored-deflate zlib) — fixture helper for PNG-compressed icons.
pub fn build_png_rgba_fixture(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65_535).peekable();
    while let Some(c) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in &raw {
        s1 = (s1 + u32::from(b)) % 65_521;
        s2 = (s2 + s1) % 65_521;
    }
    z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |ty: &[u8; 4], body: &[u8]| {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut crc_in = ty.to_vec();
        crc_in.extend_from_slice(body);
        out.extend_from_slice(&crc_in);
        out.extend_from_slice(&crate::archive_studio::crc32(&crc_in).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

fn fx_icon_payload(ic: &IconFixture) -> Vec<u8> {
    if ic.png {
        let mut px = Vec::new();
        for i in 0..(ic.side * ic.side) {
            if i == 0 {
                px.extend_from_slice(&[255, 0, 0, 255]);
            } else {
                px.extend_from_slice(&[ic.rgb.0, ic.rgb.1, ic.rgb.2, 255]);
            }
        }
        build_png_rgba_fixture(ic.side, ic.side, &px)
    } else {
        fx_dib_icon(ic)
    }
}

/// Builds a standalone `.ico` file (for MSI `Icon.*` streams).
pub fn build_ico_fixture(icons: &[IconFixture]) -> Vec<u8> {
    let mut out = vec![0, 0, 1, 0];
    out.extend_from_slice(&(icons.len() as u16).to_le_bytes());
    let payloads: Vec<Vec<u8>> = icons.iter().map(fx_icon_payload).collect();
    let mut off = 6 + 16 * icons.len();
    for (ic, p) in icons.iter().zip(&payloads) {
        let dim = if ic.side >= 256 { 0 } else { ic.side as u8 };
        out.extend_from_slice(&[dim, dim, 0, 0, 1, 0]);
        out.extend_from_slice(&ic.bpp.to_le_bytes());
        out.extend_from_slice(&(p.len() as u32).to_le_bytes());
        out.extend_from_slice(&(off as u32).to_le_bytes());
        off += p.len();
    }
    for p in payloads {
        out.extend_from_slice(&p);
    }
    out
}

struct FxRes {
    type_id: u32,
    name_id: u32,
    data: Vec<u8>,
}

fn fx_build_rsrc(items: &[FxRes], rsrc_rva: u32) -> Vec<u8> {
    let mut types: Vec<u32> = items.iter().map(|i| i.type_id).collect();
    types.sort_unstable();
    types.dedup();
    let names_of = |t: u32| -> Vec<u32> {
        let mut n: Vec<u32> = items
            .iter()
            .filter(|i| i.type_id == t)
            .map(|i| i.name_id)
            .collect();
        n.sort_unstable();
        n
    };
    let root_len = 16 + 8 * types.len();
    let mut type_dir_off = Vec::new();
    let mut cur = root_len;
    for t in &types {
        type_dir_off.push(cur);
        cur += 16 + 8 * names_of(*t).len();
    }
    let mut name_dir_off: Vec<(u32, u32, usize)> = Vec::new();
    for t in &types {
        for n in names_of(*t) {
            name_dir_off.push((*t, n, cur));
            cur += 16 + 8;
        }
    }
    let mut de_off: Vec<(u32, u32, usize)> = Vec::new();
    for (t, n, _) in &name_dir_off {
        de_off.push((*t, *n, cur));
        cur += 16;
    }
    let mut payload_off: Vec<(u32, u32, usize)> = Vec::new();
    for (t, n, _) in &name_dir_off {
        while cur % 4 != 0 {
            cur += 1;
        }
        payload_off.push((*t, *n, cur));
        let len = items
            .iter()
            .find(|i| i.type_id == *t && i.name_id == *n)
            .map_or(0, |i| i.data.len());
        cur += len;
    }
    let mut out = vec![0u8; cur];
    fx_put16(&mut out, 14, types.len() as u16);
    for (ti, t) in types.iter().enumerate() {
        let e = 16 + ti * 8;
        fx_put32(&mut out, e, *t);
        fx_put32(&mut out, e + 4, 0x8000_0000 | type_dir_off[ti] as u32);
        let names = names_of(*t);
        let d = type_dir_off[ti];
        fx_put16(&mut out, d + 14, names.len() as u16);
        for (ni, n) in names.iter().enumerate() {
            let ne = d + 16 + ni * 8;
            fx_put32(&mut out, ne, *n);
            let nd = name_dir_off
                .iter()
                .find(|(tt, nn, _)| tt == t && nn == n)
                .map_or(0, |x| x.2);
            fx_put32(&mut out, ne + 4, 0x8000_0000 | nd as u32);
            fx_put16(&mut out, nd + 14, 1);
            fx_put32(&mut out, nd + 16, 0x0409);
            let de = de_off
                .iter()
                .find(|(tt, nn, _)| tt == t && nn == n)
                .map_or(0, |x| x.2);
            fx_put32(&mut out, nd + 20, de as u32);
            let po = payload_off
                .iter()
                .find(|(tt, nn, _)| tt == t && nn == n)
                .map_or(0, |x| x.2);
            let data = &items
                .iter()
                .find(|i| i.type_id == *t && i.name_id == *n)
                .map(|i| &i.data)
                .unwrap();
            fx_put32(&mut out, de, rsrc_rva + po as u32);
            fx_put32(&mut out, de + 4, data.len() as u32);
            out[po..po + data.len()].copy_from_slice(data);
        }
    }
    out
}

fn fx_import_section(spec: &PeFixtureSpec, rva: u32, plus: bool) -> Vec<u8> {
    let ptr = if plus { 8 } else { 4 };
    let n = spec.imports.len();
    let mut buf = vec![0u8; (n + 1) * 20];
    for (i, (dll, funcs)) in spec.imports.iter().enumerate() {
        let ilt_off = buf.len();
        buf.resize(buf.len() + (funcs.len() + 1) * ptr, 0);
        let name_off = buf.len();
        buf.extend_from_slice(dll.as_bytes());
        buf.push(0);
        if buf.len() % 2 != 0 {
            buf.push(0);
        }
        for (fi, f) in funcs.iter().enumerate() {
            let ibn = buf.len();
            buf.extend_from_slice(&[0, 0]);
            buf.extend_from_slice(f.as_bytes());
            buf.push(0);
            if buf.len() % 2 != 0 {
                buf.push(0);
            }
            let v = u64::from(rva) + ibn as u64;
            let o = ilt_off + fi * ptr;
            if plus {
                buf[o..o + 8].copy_from_slice(&v.to_le_bytes());
            } else {
                buf[o..o + 4].copy_from_slice(&(v as u32).to_le_bytes());
            }
        }
        let d = i * 20;
        fx_put32(&mut buf, d, rva + ilt_off as u32);
        fx_put32(&mut buf, d + 12, rva + name_off as u32);
        fx_put32(&mut buf, d + 16, rva + ilt_off as u32);
    }
    buf
}

/// Builds a PE image from `spec`. Returns `(image, reloc_directory_bytes)`. TEST FIXTURE ONLY.
pub fn build_pe_fixture(spec: &PeFixtureSpec) -> (Vec<u8>, Vec<u8>) {
    let plus = spec.machine != IMAGE_FILE_MACHINE_I386;
    let opt_size = if plus { 240usize } else { 224 };
    let align_up = |v: usize, a: usize| v.div_ceil(a) * a;

    let text_rva = 0x1000u32;
    let mut text = vec![0u8; 0x200];
    text[0] = 0xC3;
    text[16..16 + spec.text_marker.len().min(0x100)]
        .copy_from_slice(&spec.text_marker[..spec.text_marker.len().min(0x100)]);

    let rdata_rva = 0x2000u32;
    let rdata = fx_import_section(spec, rdata_rva, plus);
    let rdata_raw = align_up(rdata.len().max(1), 0x200);
    let rsrc_rva = rdata_rva + align_up(rdata_raw, 0x1000) as u32;

    let mut items: Vec<FxRes> = Vec::new();
    for (i, ic) in spec.icons.iter().enumerate() {
        items.push(FxRes {
            type_id: RT_ICON,
            name_id: (i + 1) as u32,
            data: fx_icon_payload(ic),
        });
    }
    if !spec.icons.is_empty() {
        let mut g = vec![0, 0, 1, 0];
        g.extend_from_slice(&(spec.icons.len() as u16).to_le_bytes());
        for (i, ic) in spec.icons.iter().enumerate() {
            let dim = if ic.side >= 256 { 0 } else { ic.side as u8 };
            g.extend_from_slice(&[dim, dim, 0, 0, 1, 0]);
            g.extend_from_slice(&ic.bpp.to_le_bytes());
            g.extend_from_slice(&(fx_icon_payload(ic).len() as u32).to_le_bytes());
            g.extend_from_slice(&((i + 1) as u16).to_le_bytes());
        }
        items.push(FxRes {
            type_id: RT_GROUP_ICON,
            name_id: 100,
            data: g,
        });
    }
    if spec.product_name.is_some() || spec.company_name.is_some() || spec.file_version.is_some() {
        items.push(FxRes {
            type_id: RT_VERSION,
            name_id: 1,
            data: fx_version_info(spec),
        });
    }
    let level = if spec.manifest_admin {
        "requireAdministrator"
    } else {
        "asInvoker"
    };
    let manifest = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><trustInfo><security><requestedPrivileges><requestedExecutionLevel level=\"{level}\" uiAccess=\"false\"/></requestedPrivileges></security></trustInfo><application xmlns=\"urn:schemas-microsoft-com:asm.v3\"><windowsSettings><dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2</dpiAwareness></windowsSettings></application></assembly>"
    );
    items.push(FxRes {
        type_id: RT_MANIFEST,
        name_id: 1,
        data: manifest.into_bytes(),
    });
    let rsrc = fx_build_rsrc(&items, rsrc_rva);
    let rsrc_raw = align_up(rsrc.len(), 0x200);
    let reloc_rva = rsrc_rva + align_up(rsrc_raw, 0x1000) as u32;

    let mut reloc = Vec::new();
    reloc.extend_from_slice(&0x1000u32.to_le_bytes());
    reloc.extend_from_slice(&12u32.to_le_bytes());
    reloc.extend_from_slice(&((IMAGE_REL_BASED_HIGHLOW << 12) | 0x010).to_le_bytes());
    reloc.extend_from_slice(&0u16.to_le_bytes());

    let hdr_end = 0x400usize;
    let text_ptr = hdr_end;
    let rdata_ptr = text_ptr + 0x200;
    let rsrc_ptr = rdata_ptr + rdata_raw;
    let reloc_ptr = rsrc_ptr + rsrc_raw;
    let total = reloc_ptr + 0x200;
    let mut img = vec![0u8; total];

    img[0..2].copy_from_slice(b"MZ");
    let pe_off = 0x80usize;
    fx_put32(&mut img, 0x3C, pe_off as u32);
    img[pe_off..pe_off + 4].copy_from_slice(b"PE\0\0");
    let coff = pe_off + 4;
    fx_put16(&mut img, coff, spec.machine);
    fx_put16(&mut img, coff + 2, 4);
    fx_put16(&mut img, coff + 16, opt_size as u16);
    let mut chars: u16 = 0x0002 | if plus { 0x0020 } else { 0x0100 };
    if spec.dll {
        chars |= 0x2000;
    }
    fx_put16(&mut img, coff + 18, chars);
    let opt = coff + 20;
    fx_put16(
        &mut img,
        opt,
        if plus { PE32_PLUS_MAGIC } else { PE32_MAGIC },
    );
    fx_put32(&mut img, opt + 16, text_rva);
    if plus {
        img[opt + 24..opt + 32].copy_from_slice(&0x1_4000_0000u64.to_le_bytes());
    } else {
        fx_put32(&mut img, opt + 28, 0x0040_0000);
    }
    fx_put32(&mut img, opt + 32, 0x1000);
    fx_put32(&mut img, opt + 36, 0x200);
    fx_put32(&mut img, opt + 56, reloc_rva + 0x1000);
    fx_put32(&mut img, opt + 60, hdr_end as u32);
    fx_put16(&mut img, opt + 68, spec.subsystem);
    fx_put16(&mut img, opt + 70, 0x0140);
    let dd_rel = if plus { 112 } else { 96 };
    fx_put32(&mut img, opt + dd_rel - 4, 16);
    let dd = opt + dd_rel;
    let set_dir = |img: &mut Vec<u8>, idx: usize, rva: u32, size: u32| {
        fx_put32(img, dd + idx * 8, rva);
        fx_put32(img, dd + idx * 8 + 4, size);
    };
    set_dir(&mut img, DIR_IMPORT, rdata_rva, rdata.len() as u32);
    set_dir(&mut img, DIR_RESOURCE, rsrc_rva, rsrc.len() as u32);
    set_dir(&mut img, DIR_BASERELOC, reloc_rva, reloc.len() as u32);
    if spec.clr {
        set_dir(&mut img, DIR_CLR_RUNTIME, text_rva + 0x100, 72);
    }

    let text_chars = if spec.wx_text {
        IMAGE_SCN_MEM_READ | IMAGE_SCN_MEM_WRITE | IMAGE_SCN_MEM_EXECUTE
    } else {
        IMAGE_SCN_MEM_READ | IMAGE_SCN_MEM_EXECUTE
    };
    type TestPeSec<'a> = (&'a [u8; 8], u32, usize, usize, usize, u32);
    let secs: [TestPeSec<'_>; 4] = [
        (b".text\0\0\0", text_rva, 0x200, 0x200, text_ptr, text_chars),
        (
            b".rdata\0\0",
            rdata_rva,
            rdata.len(),
            rdata_raw,
            rdata_ptr,
            IMAGE_SCN_MEM_READ,
        ),
        (
            b".rsrc\0\0\0",
            rsrc_rva,
            rsrc.len(),
            rsrc_raw,
            rsrc_ptr,
            IMAGE_SCN_MEM_READ,
        ),
        (
            b".reloc\0\0",
            reloc_rva,
            reloc.len(),
            0x200,
            reloc_ptr,
            IMAGE_SCN_MEM_READ,
        ),
    ];
    let st = opt + opt_size;
    for (i, (name, va, vsize, rsize, rptr, ch)) in secs.iter().enumerate() {
        let s = st + i * 40;
        img[s..s + 8].copy_from_slice(*name);
        fx_put32(&mut img, s + 8, *vsize as u32);
        fx_put32(&mut img, s + 12, *va);
        fx_put32(&mut img, s + 16, *rsize as u32);
        fx_put32(&mut img, s + 20, *rptr as u32);
        fx_put32(&mut img, s + 36, *ch);
    }
    img[text_ptr..text_ptr + text.len()].copy_from_slice(&text);
    img[rdata_ptr..rdata_ptr + rdata.len()].copy_from_slice(&rdata);
    img[rsrc_ptr..rsrc_ptr + rsrc.len()].copy_from_slice(&rsrc);
    img[reloc_ptr..reloc_ptr + reloc.len()].copy_from_slice(&reloc);
    img.extend_from_slice(&spec.overlay);
    (img, reloc)
}

/// Kernel-selftest compatible wrapper. TEST FIXTURE ONLY — never used by any runtime launch path!
pub fn build_real_pe32_i386_sample(
    product_name: &str,
    nsis_installer: bool,
    wx_packed: bool,
) -> (Vec<u8>, Vec<u8>) {
    let mut spec = PeFixtureSpec::gui_x86();
    spec.product_name = Some(product_name.to_string());
    spec.wx_text = wx_packed;
    spec.icons = vec![IconFixture {
        side: 16,
        bpp: 32,
        png: false,
        rgb: (0x0A, 0x84, 0xFF),
    }];
    if nsis_installer {
        spec.text_marker = b"NullsoftInst".to_vec();
    }
    build_pe_fixture(&spec)
}

/// Kernel-selftest compatible wrapper around [`crate::msi_cfb::build_msi_fixture`]. TEST FIXTURE ONLY.
pub fn build_real_msi_package_sample(product_name: &str) -> Vec<u8> {
    crate::msi_cfb::build_msi_fixture(&crate::msi_cfb::MsiFixtureSpec {
        product_name: product_name.to_string(),
        product_version: String::from("1.0.0"),
        manufacturer: String::from("Fixture Co"),
        template: String::from("x64;1033"),
        signed: false,
        ico: None,
        big_stream: false,
    })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::msi_cfb::{MsiFixtureSpec, build_msi_fixture};

    fn rgba_at(img: &IconRgba, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * img.0 + x) * 4) as usize;
        [img.2[i], img.2[i + 1], img.2[i + 2], img.2[i + 3]]
    }

    #[test]
    fn identify_pe_by_magic_machine_and_dll_flag() {
        let (x86, _) = build_pe_fixture(&PeFixtureSpec::gui_x86());
        let (x64, _) = build_pe_fixture(&PeFixtureSpec::gui_x64());
        let mut dll_spec = PeFixtureSpec::gui_x64();
        dll_spec.dll = true;
        let (dll, _) = build_pe_fixture(&dll_spec);
        assert_eq!(
            identify_binary(&x86),
            BinaryKind::Pe {
                arch: PeArch::X86Wow64,
                is_dll: false,
                subsystem: SUBSYSTEM_WINDOWS_GUI
            }
        );
        assert_eq!(
            identify_binary(&x64),
            BinaryKind::Pe {
                arch: PeArch::X86_64,
                is_dll: false,
                subsystem: SUBSYSTEM_WINDOWS_GUI
            }
        );
        assert!(matches!(
            identify_binary(&dll),
            BinaryKind::Pe { is_dll: true, .. }
        ));
        assert!(!identify_binary(&dll).is_windows_program());
        assert!(identify_binary(&x86).is_windows_program());
    }

    #[test]
    fn identify_rejects_non_windows_and_malformed_headers() {
        assert_eq!(identify_binary(b""), BinaryKind::Unknown);
        assert_eq!(
            identify_binary(b"\x7fELF\x02\x01\x01\x00"),
            BinaryKind::Unknown
        );
        assert_eq!(
            identify_binary(b"#!/bin/sh\necho hi\n"),
            BinaryKind::Unknown
        );
        let mut mz = vec![0u8; 0x200];
        mz[0..2].copy_from_slice(b"MZ");
        mz[0x3C] = 0x80;
        assert_eq!(identify_binary(&mz), BinaryKind::Unknown);
        let (mut pe, _) = build_pe_fixture(&PeFixtureSpec::gui_x86());
        pe[0x84] = 0xC0;
        pe[0x85] = 0x01;
        assert_eq!(identify_binary(&pe), BinaryKind::Unknown);
        let (mut pe3, _) = build_pe_fixture(&PeFixtureSpec::gui_x86());
        pe3[0x3C..0x40].copy_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        assert_eq!(identify_binary(&pe3), BinaryKind::Unknown);
        assert!(parse_any_pe_or_msi("x.exe", &pe3, WxExecutionPolicy::StrictWx).is_err());
    }

    #[test]
    fn identify_msi_vs_other_cfb_by_root_clsid() {
        let msi = build_msi_fixture(&MsiFixtureSpec {
            product_name: String::from("Demo"),
            product_version: String::from("1.0"),
            manufacturer: String::from("Me"),
            template: String::from("Intel;1033"),
            signed: false,
            ico: None,
            big_stream: false,
        });
        assert_eq!(identify_binary(&msi), BinaryKind::Msi);
        let doc =
            crate::msi_cfb::write_cfb([9; 16], &[(String::from("WordDocument"), vec![1, 2, 3])]);
        assert_eq!(identify_binary(&doc), BinaryKind::OtherCfb);
        assert_eq!(
            parse_any_pe_or_msi("doc.msi", &doc, WxExecutionPolicy::StrictWx).unwrap_err(),
            Errno::NotSupported
        );
    }

    #[test]
    fn group_icon_dib_and_png_and_downscale_work() {
        let mut spec = PeFixtureSpec::gui_x64();
        spec.icons = vec![
            IconFixture {
                side: 16,
                bpp: 32,
                png: false,
                rgb: (10, 20, 30),
            },
            IconFixture {
                side: 48,
                bpp: 24,
                png: false,
                rgb: (40, 80, 120),
            },
            IconFixture {
                side: 32,
                bpp: 8,
                png: false,
                rgb: (1, 2, 3),
            },
        ];
        let (bytes, _) = build_pe_fixture(&spec);
        let p = parse_any_pe_or_msi("t.exe", &bytes, WxExecutionPolicy::StrictWx).unwrap();
        let icon = p.extracted_icon_rgba.expect("icon");
        assert_eq!((icon.0, icon.1), (48, 48));
        assert_eq!(rgba_at(&icon, 0, 0), [255, 0, 0, 255]);
        assert_eq!(rgba_at(&icon, 1, 0), [40, 80, 120, 255]);
        assert_eq!(rgba_at(&icon, 47, 0)[3], 0);

        let mut png_spec = PeFixtureSpec::gui_x64();
        png_spec.icons = vec![IconFixture {
            side: 256,
            bpp: 32,
            png: true,
            rgb: (200, 100, 50),
        }];
        let (pbytes, _) = build_pe_fixture(&png_spec);
        let pp = parse_any_pe_or_msi("p.exe", &pbytes, WxExecutionPolicy::StrictWx).unwrap();
        let picon = pp.extracted_icon_rgba.expect("PNG icon");
        assert_eq!((picon.0, picon.1), (256, 256));
        let scaled = scale_icon_rgba_max(&picon, 48);
        assert_eq!((scaled.0, scaled.1, scaled.2.len()), (48, 48, 48 * 48 * 4));
    }

    #[test]
    fn flavor_is_decided_strictly_by_bytes_never_filename() {
        let mut nsis = PeFixtureSpec::gui_x86();
        nsis.text_marker = b"NullsoftInst".to_vec();
        let (nsis_bytes, _) = build_pe_fixture(&nsis);
        let mut inno = PeFixtureSpec::gui_x86();
        inno.text_marker = b"Inno Setup Setup Data".to_vec();
        let (inno_bytes, _) = build_pe_fixture(&inno);
        let mut sfx = PeFixtureSpec::gui_x86();
        sfx.overlay = b"stub;!@Install@!UTF-8!\nTitle=\"x\"\n7z\xBC\xAF\x27\x1C".to_vec();
        let (sfx_bytes, _) = build_pe_fixture(&sfx);
        let (plain, _) = build_pe_fixture(&PeFixtureSpec::gui_x86());

        for name in [
            "setup.exe",
            "install.exe",
            "winrar.exe",
            "chrome.exe",
            "shipping.exe",
            "arbitrary.bin",
        ] {
            let f = |b: &[u8]| {
                parse_any_pe_or_msi(name, b, WxExecutionPolicy::StrictWx)
                    .unwrap()
                    .flavor
            };
            assert_eq!(f(&nsis_bytes), ExeFlavor::NsisInstaller, "{name}");
            assert_eq!(f(&inno_bytes), ExeFlavor::InnoSetupInstaller, "{name}");
            assert_eq!(f(&sfx_bytes), ExeFlavor::SelfExtractingArchive, "{name}");
            assert_eq!(f(&plain), ExeFlavor::NativeGui, "{name}");
        }
    }

    #[test]
    fn guard_blocks_double_ext_rtl_eicar_and_ring0_sys() {
        let (clean_pe, _) = build_pe_fixture(&PeFixtureSpec::gui_x86());
        let b1 = verify_and_parse_pe_or_msi("invoice.pdf.exe", &clean_pe, WxExecutionPolicy::StrictWx)
            .unwrap_err();
        assert!(b1.is_security_threat && b1.risk_score >= 90);

        let b2 = verify_and_parse_pe_or_msi(
            "photo\u{202E}gpj.exe",
            &clean_pe,
            WxExecutionPolicy::StrictWx,
        )
        .unwrap_err();
        assert!(b2.is_security_threat && b2.threat_name.contains("BiDiRtl"));

        let mut sys_spec = PeFixtureSpec::gui_x64();
        sys_spec.subsystem = SUBSYSTEM_NATIVE_SYS;
        let (sys_pe, _) = build_pe_fixture(&sys_spec);
        let b3 = verify_and_parse_pe_or_msi("driver.exe", &sys_pe, WxExecutionPolicy::StrictWx)
            .unwrap_err();
        assert!(b3.is_security_threat && b3.threat_name.contains("Ring0"));
    }

    #[test]
    fn real_7zip_and_putty_binaries_parse_headers_imports_and_rsrc_icons() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web-ammqr-org/bridge/scratch");
        let seven_zip_path = root.join("7z2409-x64.exe");
        let putty_path = root.join("putty.exe");
        assert!(
            seven_zip_path.exists() && putty_path.exists(),
            "Expected real PE binaries in {}",
            root.display()
        );

        // 1. Real 7z2409-x64.exe (1.63 MB SFX installer)
        let sz_bytes = std::fs::read(&seven_zip_path).expect("read 7z2409-x64.exe");
        let sz_kind = identify_binary(&sz_bytes);
        assert!(sz_kind.is_windows_program(), "7z2409-x64.exe kind={sz_kind:?}");
        let sz = verify_and_parse_pe_or_msi(
            "renamed_without_hint.dat",
            &sz_bytes,
            WxExecutionPolicy::ControlledUnpackThenLockRx,
        )
        .expect("parse real 7z2409-x64.exe");
        assert!(
            matches!(sz.arch, PeArch::X86Wow64 | PeArch::X86_64),
            "unexpected arch {:?}",
            sz.arch
        );
        assert!(!sz.sections.is_empty());
        assert!(!sz.unique_dlls().is_empty(), "real IAT DLLs must be parsed");
        let sz_icon = sz
            .extracted_icon_rgba
            .as_ref()
            .expect("7z2409-x64.exe must yield real .rsrc RT_GROUP_ICON/RT_ICON RGBA");
        assert!(sz_icon.0 >= 16 && sz_icon.1 >= 16);
        assert!(
            sz_icon.2.as_chunks::<4>().0.iter().any(|px| px[3] > 0 && (px[0] > 0 || px[1] > 0 || px[2] > 0)),
            "7-Zip icon must contain non-empty visible pixels"
        );

        // 2. Real putty.exe (1.70 MB Win32/Win64 SSH client)
        let pt_bytes = std::fs::read(&putty_path).expect("read putty.exe");
        let pt_kind = identify_binary(&pt_bytes);
        assert!(pt_kind.is_windows_program(), "putty.exe kind={pt_kind:?}");
        let pt = verify_and_parse_pe_or_msi(
            "completely_arbitrary_name",
            &pt_bytes,
            WxExecutionPolicy::ControlledUnpackThenLockRx,
        )
        .expect("parse real putty.exe");
        assert!(matches!(pt.arch, PeArch::X86Wow64 | PeArch::X86_64));
        assert_eq!(pt.flavor, ExeFlavor::NativeGui);
        assert!(pt.unique_dlls().iter().any(|d| d.contains("kernel32") || d.contains("user32") || d.contains("advapi32")));
        let pt_icon = pt
            .extracted_icon_rgba
            .as_ref()
            .expect("putty.exe must yield real .rsrc RT_GROUP_ICON/RT_ICON RGBA");
        assert!(pt_icon.0 >= 32 && pt_icon.1 >= 32);
        let scaled_48 = scale_icon_rgba_max(pt_icon, 48);
        assert!(scaled_48.0 <= 48 && scaled_48.1 <= 48);
        assert!(
            scaled_48.2.as_chunks::<4>().0.iter().any(|px| px[3] > 0 && (px[0] > 0 || px[1] > 0 || px[2] > 0)),
            "PuTTY scaled 48px icon must contain visible pixels"
        );
    }
}
