// SPDX-License-Identifier: GPL-3.0-only

//! Real Flattened Device Tree (FDT / `.dtb`) binary parser for AArch64 hardware
//! discovery (CPU topology, model name, GIC, PL011, PSCI & PCIe ECAM).

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

static PSCI_USE_SMC: AtomicBool = AtomicBool::new(false);

pub fn psci_uses_smc() -> bool {
    PSCI_USE_SMC.load(Ordering::Acquire)
}

const FDT_MAGIC: u32 = 0xD00D_FEED;
const FDT_BEGIN_NODE: u32 = 1;
const FDT_END_NODE: u32 = 2;
const FDT_PROP: u32 = 3;
const FDT_NOP: u32 = 4;
const FDT_END: u32 = 9;

#[derive(Clone, Copy, Debug)]
pub struct DtbInfo {
    pub valid: bool,
    pub total_size: u32,
    pub cpu_count: usize,
    pub has_psci: bool,
    pub psci_use_smc: bool,
    pub has_pcie: bool,
    pub pcie_ecam_base: Option<u64>,
    pub gicd_base: Option<u64>,
    pub gicc_base: Option<u64>,
    pub pl011_base: Option<u64>,
    pub model: [u8; 48],
    pub model_len: usize,
}

impl DtbInfo {
    pub const EMPTY: Self = Self {
        valid: false,
        total_size: 0,
        cpu_count: 1,
        has_psci: false,
        psci_use_smc: false,
        has_pcie: false,
        pcie_ecam_base: None,
        gicd_base: None,
        gicc_base: None,
        pl011_base: None,
        model: [0; 48],
        model_len: 0,
    };

    pub fn model_str(&self) -> &str {
        core::str::from_utf8(&self.model[..self.model_len]).unwrap_or("AArch64-virt")
    }
}

fn read_be32(base: *const u8, off: usize) -> u32 {
    // SAFETY: Caller bounds-checks `off + 4 <= total_size`.
    let raw = unsafe { ptr::read_unaligned(base.add(off) as *const u32) };
    u32::from_be(raw)
}

fn read_be64(base: *const u8, off: usize) -> u64 {
    // SAFETY: Caller bounds-checks `off + 8 <= total_size`.
    let raw = unsafe { ptr::read_unaligned(base.add(off) as *const u64) };
    u64::from_be(raw)
}

fn cstr_bytes(base: *const u8, off: usize, limit: usize) -> &'static [u8] {
    let mut len = 0usize;
    while off + len < limit && len < 128 {
        // SAFETY: `off + len < limit` inside validated FDT blob.
        let b = unsafe { ptr::read_volatile(base.add(off + len)) };
        if b == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: Valid read-only Limine DTB slice bounded by `limit`.
    unsafe { core::slice::from_raw_parts(base.add(off), len) }
}

/// Parses the Limine-provided FDT blob if present.
pub fn parse(dtb_virt: Option<usize>) -> DtbInfo {
    let mut info = DtbInfo::EMPTY;
    let Some(addr) = dtb_virt else {
        return info;
    };
    if addr == 0 {
        return info;
    }
    let base = addr as *const u8;
    if read_be32(base, 0) != FDT_MAGIC {
        return info;
    }
    let total_size = read_be32(base, 4) as usize;
    let off_struct = read_be32(base, 8) as usize;
    let off_strings = read_be32(base, 12) as usize;
    let size_struct = read_be32(base, 36) as usize;
    if total_size < 40 || total_size > 4 * 1024 * 1024 || off_struct + size_struct > total_size {
        return info;
    }

    info.valid = true;
    info.total_size = total_size as u32;

    let mut cur = off_struct;
    let end = off_struct + size_struct;
    let mut depth = 0usize;
    let mut cpus_depth: Option<usize> = None;
    let mut pcie_depth: Option<usize> = None;
    let mut gic_depth: Option<usize> = None;
    let mut uart_depth: Option<usize> = None;
    let mut psci_depth: Option<usize> = None;
    let mut cpus = 0usize;

    while cur + 4 <= end {
        let token = read_be32(base, cur);
        cur += 4;
        match token {
            FDT_BEGIN_NODE => {
                let name = cstr_bytes(base, cur, end);
                cur = (cur + name.len() + 1 + 3) & !3;
                depth += 1;
                if name == b"cpus" {
                    cpus_depth = Some(depth);
                } else if cpus_depth.is_some() && name.starts_with(b"cpu@") {
                    cpus += 1;
                } else if name.starts_with(b"pcie@") || name.starts_with(b"pci@") {
                    pcie_depth = Some(depth);
                    info.has_pcie = true;
                } else if name.starts_with(b"intc@") || name.starts_with(b"gic@") {
                    gic_depth = Some(depth);
                } else if name.starts_with(b"pl011@") || name.starts_with(b"uart@") || name.starts_with(b"serial@") {
                    uart_depth = Some(depth);
                } else if name.starts_with(b"psci") {
                    psci_depth = Some(depth);
                    info.has_psci = true;
                }
            }
            FDT_END_NODE => {
                if cpus_depth == Some(depth) {
                    cpus_depth = None;
                }
                if pcie_depth == Some(depth) {
                    pcie_depth = None;
                }
                if gic_depth == Some(depth) {
                    gic_depth = None;
                }
                if uart_depth == Some(depth) {
                    uart_depth = None;
                }
                if psci_depth == Some(depth) {
                    psci_depth = None;
                }
                depth = depth.saturating_sub(1);
            }
            FDT_PROP => {
                if cur + 8 > end {
                    break;
                }
                let prop_len = read_be32(base, cur) as usize;
                let name_off = read_be32(base, cur + 4) as usize;
                cur += 8;
                if cur + prop_len > end {
                    break;
                }
                let prop_name = if off_strings + name_off < total_size {
                    cstr_bytes(base, off_strings + name_off, total_size)
                } else {
                    b""
                };

                if depth == 1 && prop_name == b"model" && prop_len > 0 {
                    let n = prop_len.min(info.model.len());
                    let mut actual = 0;
                    for i in 0..n {
                        // SAFETY: `cur + i < end <= total_size`.
                        let b = unsafe { ptr::read_volatile(base.add(cur + i)) };
                        if b == 0 {
                            break;
                        }
                        info.model[i] = b;
                        actual += 1;
                    }
                    info.model_len = actual;
                } else if pcie_depth.is_some() && prop_name == b"reg" && prop_len >= 16 {
                    let ecam = read_be64(base, cur);
                    if ecam != 0 {
                        info.pcie_ecam_base = Some(ecam);
                    }
                } else if gic_depth.is_some() && prop_name == b"reg" && prop_len >= 16 {
                    let gicd = read_be64(base, cur);
                    if gicd != 0 && info.gicd_base.is_none() {
                        info.gicd_base = Some(gicd);
                    }
                    if prop_len >= 32 {
                        let gicc = read_be64(base, cur + 16);
                        if gicc != 0 && info.gicc_base.is_none() {
                            info.gicc_base = Some(gicc);
                        }
                    }
                } else if uart_depth.is_some() && prop_name == b"reg" && prop_len >= 16 {
                    let uart = read_be64(base, cur);
                    if uart != 0 && info.pl011_base.is_none() {
                        info.pl011_base = Some(uart);
                    }
                } else if psci_depth.is_some() && prop_name == b"method" && prop_len > 0 {
                    let val = cstr_bytes(base, cur, cur + prop_len);
                    if val == b"smc" {
                        info.psci_use_smc = true;
                        PSCI_USE_SMC.store(true, Ordering::Release);
                    }
                } else if prop_name == b"compatible" {
                    let val = cstr_bytes(base, cur, cur + prop_len);
                    if val.starts_with(b"arm,psci") {
                        info.has_psci = true;
                        psci_depth = Some(depth);
                    } else if val.starts_with(b"arm,cortex-a15-gic") || val.starts_with(b"arm,gic-v3") || val.starts_with(b"arm,gic-400") {
                        gic_depth = Some(depth);
                    } else if val.starts_with(b"arm,pl011") {
                        uart_depth = Some(depth);
                    }
                }

                cur = (cur + prop_len + 3) & !3;
            }
            FDT_NOP => {}
            FDT_END => break,
            _ => break,
        }
    }

    if cpus > 0 {
        info.cpu_count = cpus;
    }
    info
}
