// SPDX-License-Identifier: GPL-3.0-only

//! Architecture-independent `BootInfo` collected from Limine UEFI (x86_64 & ARM64).

use ammqr_abi::{ArchId, BootSlot};

pub const MAX_MEM_REGIONS: usize = 128;
pub const MAX_CMDLINE_BYTES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryKind {
    Usable,
    Reserved,
    AcpiReclaimable,
    AcpiNvs,
    BadMemory,
    BootloaderReclaimable,
    KernelAndModules,
    Framebuffer,
}

#[derive(Clone, Copy, Debug)]
pub struct MemoryRegion {
    pub base: u64,
    pub length: u64,
    pub kind: MemoryKind,
}

impl MemoryRegion {
    pub const EMPTY: Self = Self {
        base: 0,
        length: 0,
        kind: MemoryKind::Reserved,
    };
}

#[derive(Clone, Copy, Debug)]
pub struct FramebufferInfo {
    pub virt_addr: usize,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub bpp: u16,
    pub red_shift: u8,
    pub green_shift: u8,
    pub blue_shift: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct ModuleInfo {
    pub virt_addr: usize,
    pub size: usize,
}

/// Immutable boot environment snapshot handed to `kernel_main`.
#[derive(Clone, Copy, Debug)]
pub struct BootInfo {
    pub arch: ArchId,
    pub slot: BootSlot,
    pub limine_rev_ok: bool,
    pub hhdm_offset: u64,
    pub kernel_virt_start: u64,
    pub kernel_virt_end: u64,
    pub rsdp_addr: Option<u64>,
    pub dtb_virt_addr: Option<usize>,
    pub framebuffer: Option<FramebufferInfo>,
    pub initrd: Option<ModuleInfo>,
    pub mem_count: usize,
    pub mem_regions: [MemoryRegion; MAX_MEM_REGIONS],
    pub total_usable_bytes: u64,
    pub total_ram_bytes: u64,
    pub cmdline: [u8; MAX_CMDLINE_BYTES],
    pub cmdline_len: usize,
    pub mp_cpu_count: usize,
}

impl BootInfo {
    pub fn memory_map(&self) -> &[MemoryRegion] {
        &self.mem_regions[..self.mem_count]
    }

    pub fn cmdline_str(&self) -> &str {
        core::str::from_utf8(&self.cmdline[..self.cmdline_len]).unwrap_or("")
    }

    pub fn is_desktop_mode(&self) -> bool {
        self.cmdline_str().contains("ammqr.mode=desktop")
    }
}
