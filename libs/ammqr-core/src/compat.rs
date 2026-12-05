// SPDX-License-Identifier: GPL-3.0-only

//! Phase 13 — On-Demand Compatibility Runtimes (`#![no_std]` `#![forbid(unsafe_code)]`):
//! - Zero-boot-overhead `BinfmtRouter` (`AQP2`, `ELF64`, `PE32+ .exe`, `WASM`)
//! - `amwin`: Windows PE32+ (`.exe`) Loader, `WinPrefix` Sandbox, DX11/12→Vulkan
//!   DLL override path & automatic `GameMode` QoS (rejects untrusted Ring-0 `.sys` drivers)
//! - `linuxd`: Dual-arch Linux/POSIX syscall translator + Wayland bridge contract
//! - `wasid`: Capability-sandboxed WebAssembly (WASI) module validator

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};

use ammqr_abi::{Errno, QosClass};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryFormat {
    NativeAqp2,
    Elf64,
    WindowsPe32Plus,
    WebAssembly,
    Unknown,
}

/// Inspects magic bytes in `O(1)` to select an on-demand compatibility runtime.
pub fn detect_binary_format(bytes: &[u8]) -> BinaryFormat {
    if bytes.len() >= 4 {
        if &bytes[0..4] == b"AQP2" {
            return BinaryFormat::NativeAqp2;
        }
        if &bytes[0..4] == b"\x7FELF" {
            return BinaryFormat::Elf64;
        }
        if &bytes[0..4] == b"\x00asm" {
            return BinaryFormat::WebAssembly;
        }
        if &bytes[0..2] == b"MZ" {
            return BinaryFormat::WindowsPe32Plus;
        }
    }
    BinaryFormat::Unknown
}

// ---------------------------------------------------------------------------
// 1. `amwin` — Windows PE32+ (`.exe`) User-Space Loader & GameMode Prefix
// ---------------------------------------------------------------------------

pub const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
pub const IMAGE_FILE_MACHINE_ARM64: u16 = 0xAA64;
pub const PE32_PLUS_MAGIC: u16 = 0x020B;
pub const SUBSYSTEM_NATIVE_KERNEL_DRIVER: u16 = 1;
pub const SUBSYSTEM_WINDOWS_GUI: u16 = 2;
pub const SUBSYSTEM_WINDOWS_CUI: u16 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeImageInfo {
    pub machine: u16,
    pub entry_rva: u32,
    pub image_base: u64,
    pub sections: u16,
    pub subsystem: u16,
    pub is_gui: bool,
}

/// Parses and validates a Windows PE32+ (`.exe`) binary for user-space `amwin` execution.
/// Strictly refuses `SUBSYSTEM_NATIVE` (Ring-0 `.sys` drivers / kernel anti-cheat) per Manifesto.
pub fn parse_pe32_plus(bytes: &[u8]) -> Result<PeImageInfo, Errno> {
    if bytes.len() < 0x80 || &bytes[0..2] != b"MZ" {
        return Err(Errno::Inval);
    }
    let pe_off = u32::from_le_bytes(bytes[0x3C..0x40].try_into().map_err(|_| Errno::Inval)?) as usize;
    if pe_off + 24 + 96 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return Err(Errno::Inval);
    }
    let coff = pe_off + 4;
    let machine = u16::from_le_bytes([bytes[coff], bytes[coff + 1]]);
    if machine != IMAGE_FILE_MACHINE_AMD64 && machine != IMAGE_FILE_MACHINE_ARM64 {
        return Err(Errno::NotSupported);
    }
    let sections = u16::from_le_bytes([bytes[coff + 2], bytes[coff + 3]]);
    let opt = coff + 20;
    let opt_magic = u16::from_le_bytes([bytes[opt], bytes[opt + 1]]);
    if opt_magic != PE32_PLUS_MAGIC {
        return Err(Errno::NotSupported);
    }
    let entry_rva = u32::from_le_bytes(bytes[opt + 16..opt + 20].try_into().map_err(|_| Errno::Inval)?);
    let image_base = u64::from_le_bytes(bytes[opt + 24..opt + 32].try_into().map_err(|_| Errno::Inval)?);
    let subsystem = u16::from_le_bytes([bytes[opt + 68], bytes[opt + 69]]);

    if subsystem == SUBSYSTEM_NATIVE_KERNEL_DRIVER {
        return Err(Errno::Perm); // Ring-0 kernel drivers / kernel anti-cheat rejected!
    }

    Ok(PeImageInfo {
        machine,
        entry_rva,
        image_base,
        sections,
        subsystem,
        is_gui: subsystem == SUBSYSTEM_WINDOWS_GUI,
    })
}

/// Isolated per-game / per-launcher Windows prefix (`C:\` sandbox + DX→Vulkan overrides + GameMode).
#[derive(Clone, Debug)]
pub struct WinPrefix {
    pub name: String,
    pub virtual_c_root: String,
    pub shader_cache_dir: String,
    pub dll_overrides: BTreeMap<String, String>,
    pub qos_class: QosClass,
    pub pause_nex_background: bool,
    pub low_latency_audio: bool,
}

impl WinPrefix {
    pub fn new_gaming_prefix(name: &str) -> Self {
        let mut dlls = BTreeMap::new();
        dlls.insert(String::from("d3d11.dll"), String::from("amwin-dxvk"));
        dlls.insert(String::from("d3d12.dll"), String::from("amwin-vkd3d"));
        dlls.insert(String::from("dxgi.dll"), String::from("amwin-dxgi"));
        dlls.insert(String::from("xinput1_4.dll"), String::from("amwin-hid"));
        dlls.insert(String::from("ws2_32.dll"), String::from("amwin-netd"));

        let mut root = String::from("/home/user/.amwin/prefixes/");
        root.push_str(name);
        let mut cache = root.clone();
        cache.push_str("/shader_cache");

        Self {
            name: name.to_string(),
            virtual_c_root: root,
            shader_cache_dir: cache,
            dll_overrides: dlls,
            qos_class: QosClass::GameMode,
            pause_nex_background: true,
            low_latency_audio: true,
        }
    }
}

// ---------------------------------------------------------------------------
// 2. `linuxd` Syscall Number Translation (x86_64 & ARM64) + WASI Validator
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PosixOp {
    Read,
    Write,
    OpenAt,
    Close,
    Mmap,
    Brk,
    Uname,
    ExitGroup,
    Unsupported,
}

pub const fn translate_linux_syscall(is_arm64: bool, nr: u64) -> PosixOp {
    if is_arm64 {
        match nr {
            63 => PosixOp::Read,
            64 => PosixOp::Write,
            56 => PosixOp::OpenAt,
            57 => PosixOp::Close,
            222 => PosixOp::Mmap,
            214 => PosixOp::Brk,
            160 => PosixOp::Uname,
            94 => PosixOp::ExitGroup,
            _ => PosixOp::Unsupported,
        }
    } else {
        match nr {
            0 => PosixOp::Read,
            1 => PosixOp::Write,
            257 => PosixOp::OpenAt,
            3 => PosixOp::Close,
            9 => PosixOp::Mmap,
            12 => PosixOp::Brk,
            63 => PosixOp::Uname,
            231 => PosixOp::ExitGroup,
            _ => PosixOp::Unsupported,
        }
    }
}

/// Validates a WebAssembly (`\0asm` v1) module header for on-demand `wasid`.
pub fn validate_wasm_module(bytes: &[u8]) -> Result<u32, Errno> {
    if bytes.len() < 8 || &bytes[0..4] != b"\x00asm" {
        return Err(Errno::Inval);
    }
    let ver = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if ver != 1 {
        return Err(Errno::NotSupported);
    }
    Ok(ver)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_fake_pe(machine: u16, subsystem: u16) -> [u8; 256] {
        let mut pe = [0u8; 256];
        pe[0..2].copy_from_slice(b"MZ");
        pe[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        pe[0x40..0x44].copy_from_slice(b"PE\0\0");
        pe[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
        pe[0x46..0x48].copy_from_slice(&3u16.to_le_bytes()); // 3 sections
        let opt = 0x44 + 20;
        pe[opt..opt + 2].copy_from_slice(&PE32_PLUS_MAGIC.to_le_bytes());
        pe[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        pe[opt + 24..opt + 32].copy_from_slice(&0x0001_4000_0000u64.to_le_bytes());
        pe[opt + 68..opt + 70].copy_from_slice(&subsystem.to_le_bytes());
        pe
    }

    #[test]
    fn binfmt_amwin_pe32_plus_gamemode_linux_and_wasi() {
        let game_exe = build_fake_pe(IMAGE_FILE_MACHINE_AMD64, SUBSYSTEM_WINDOWS_GUI);
        assert_eq!(detect_binary_format(&game_exe), BinaryFormat::WindowsPe32Plus);
        let info = parse_pe32_plus(&game_exe).unwrap();
        assert!(info.is_gui && info.entry_rva == 0x1000);

        // Ring-0 kernel driver / anti-cheat .sys MUST be blocked!
        let bad_sys = build_fake_pe(IMAGE_FILE_MACHINE_AMD64, SUBSYSTEM_NATIVE_KERNEL_DRIVER);
        assert_eq!(parse_pe32_plus(&bad_sys), Err(Errno::Perm));

        let prefix = WinPrefix::new_gaming_prefix("steam");
        assert_eq!(prefix.qos_class, QosClass::GameMode);
        assert_eq!(prefix.dll_overrides.get("d3d11.dll").unwrap(), "amwin-dxvk");

        assert_eq!(translate_linux_syscall(false, 257), PosixOp::OpenAt);
        assert_eq!(translate_linux_syscall(true, 56), PosixOp::OpenAt);
        assert_eq!(validate_wasm_module(b"\x00asm\x01\x00\x00\x00"), Ok(1));
    }
}
