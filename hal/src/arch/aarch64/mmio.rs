// SPDX-License-Identifier: GPL-3.0-only

//! Early AArch64 MMIO HHDM mapping helper.
//!
//! Installs Device-nGnRnE 1 GiB block descriptors directly into Limine's active
//! `TTBR1_EL1` hierarchy for low peripherals (`0..1 GiB`: GIC, PL011, VirtIO-MMIO)
//! and optional high PCIe ECAM windows (`0x40_1000_0000` on QEMU `virt`).

use core::arch::asm;

const DESC_VALID: u64 = 1 << 0;
const DESC_TABLE: u64 = 1 << 1;
const DESC_AF: u64 = 1 << 10;
const DESC_SH_OUTER: u64 = 0b10 << 8;
const DESC_PXN: u64 = 1 << 53;
const DESC_UXN: u64 = 1 << 54;
const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;
const GIB: u64 = 0x4000_0000;

/// Finds a Device memory attribute index (`0..=7`) inside `MAIR_EL1`.
fn find_device_mair_idx() -> u64 {
    let mair: u64;
    // SAFETY: Reading `MAIR_EL1` in EL1 has no side effects.
    unsafe { asm!("mrs {}, mair_el1", out(reg) mair, options(nomem, nostack, preserves_flags)) };
    for i in 0..8u64 {
        let attr = (mair >> (i * 8)) & 0xFF;
        if attr == 0x00 {
            return i;
        }
    }
    for i in 0..8u64 {
        let attr = (mair >> (i * 8)) & 0xFF;
        if (attr & 0xF0) == 0 {
            return i;
        }
    }
    0
}

/// Maps the 1 GiB aligned physical region containing `phys_addr` into
/// `hhdm_offset + phys_addr` as Device-nGnRnE memory, returning its virtual address.
pub fn map_device_1g(hhdm_offset: u64, phys_addr: u64) -> Option<u64> {
    if hhdm_offset == 0 {
        return None;
    }
    let aligned_phys = phys_addr & !(GIB - 1);
    let target_va = hhdm_offset.wrapping_add(aligned_phys);

    let ttbr1: u64;
    let tcr: u64;
    // SAFETY: Reading `TTBR1_EL1` and `TCR_EL1` in EL1 has no side effects.
    unsafe {
        asm!("mrs {}, ttbr1_el1", out(reg) ttbr1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
    }

    let t1sz = (tcr >> 16) & 0x3F;
    let root_phys = ttbr1 & ADDR_MASK;
    if root_phys == 0 {
        return None;
    }

    // 48-bit VA (`t1sz <= 24`) walks L0 -> L1; 39-bit VA (`t1sz == 25`) starts at L1 (max 512 GiB).
    let l1_phys = if t1sz <= 24 {
        let l0_idx = ((target_va >> 39) & 0x1FF) as usize;
        let l0_table = hhdm_offset.wrapping_add(root_phys) as *const u64;
        // SAFETY: `root_phys` is normal RAM mapped in Limine's HHDM.
        let l0_entry = unsafe { core::ptr::read_volatile(l0_table.add(l0_idx)) };
        if (l0_entry & (DESC_VALID | DESC_TABLE)) != (DESC_VALID | DESC_TABLE) {
            return None;
        }
        l0_entry & ADDR_MASK
    } else {
        if aligned_phys >= 512 * GIB {
            return None;
        }
        root_phys
    };

    let l1_idx = ((target_va >> 30) & 0x1FF) as usize;
    let l1_ptr = hhdm_offset.wrapping_add(l1_phys) as *mut u64;
    // SAFETY: `l1_phys` is normal RAM mapped in Limine's HHDM.
    let existing = unsafe { core::ptr::read_volatile(l1_ptr.add(l1_idx)) };
    if (existing & DESC_VALID) != 0 {
        return Some(hhdm_offset.wrapping_add(phys_addr));
    }

    let dev_idx = find_device_mair_idx();
    let block_desc =
        aligned_phys | DESC_VALID | DESC_AF | DESC_SH_OUTER | DESC_PXN | DESC_UXN | (dev_idx << 2);

    // SAFETY: Installs a valid 1 GiB Device-nGnRnE block descriptor and invalidates TLB.
    unsafe {
        core::ptr::write_volatile(l1_ptr.add(l1_idx), block_desc);
        asm!(
            "dsb ishst",
            "tlbi vmalle1is",
            "dsb ish",
            "isb",
            options(nostack, preserves_flags),
        );
    }
    Some(hhdm_offset.wrapping_add(phys_addr))
}

/// Ensures `hhdm_offset + 0..1 GiB` is mapped as Device memory for GIC/PL011/VirtIO.
pub fn map_low_mmio(hhdm_offset: u64) {
    let _ = map_device_1g(hhdm_offset, 0);
}
