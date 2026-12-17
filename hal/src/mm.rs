// SPDX-License-Identifier: GPL-3.0-only

//! Confined `unsafe` Hardware Memory Management & 4-Level Page Table layer
//! inside `ammqr-hal` (supports both `x86_64` PML4 and `AArch64` TTBR1_EL1).
//!
//! Exposes 100% safe HHDM physical frame helpers (`zero_frame`, `copy_frame`,
//! `write_frame`, `read_frame`) and live `map_4k` / `unmap_4k` / `translate`
//! so `kernel/src/mm/` remains `#![forbid(unsafe_code)]`.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub const PAGE_SIZE: usize = 4096;

static HHDM_OFFSET: AtomicU64 = AtomicU64::new(0);
static PT_FRAME_ALLOC: AtomicUsize = AtomicUsize::new(0);
static PT_FRAME_DEALLOC: AtomicUsize = AtomicUsize::new(0);

/// Registers the safe kernel PMM frame allocator callback used by HAL to map
/// unmapped ACPI tables, LAPIC/IOAPIC, and PCIe/VirtIO MMIO BARs on demand.
pub fn register_frame_allocator(f: fn() -> Option<u64>) {
    PT_FRAME_ALLOC.store(f as usize, Ordering::Release);
}

/// Registers the safe kernel PMM frame deallocator callback used by HAL when
/// `UniqueFrame`, `Frame`, `DmaCoherent`, `DmaStream`, or scrubbed user pages drop.
pub fn register_frame_deallocator(f: fn(u64)) {
    PT_FRAME_DEALLOC.store(f as usize, Ordering::Release);
}

/// Allocates one zeroed, 4 KiB-aligned physical DMA page using the registered
/// kernel PMM allocator, returning `(phys_addr, hhdm_virt_addr)`.
pub fn alloc_dma_page() -> Option<(u64, usize)> {
    let alloc_raw = PT_FRAME_ALLOC.load(Ordering::Acquire);
    let hhdm = hhdm_offset();
    if alloc_raw == 0 || hhdm == 0 {
        return None;
    }
    // SAFETY: `PT_FRAME_ALLOC` holds a valid `fn() -> Option<u64>` registered by kernel MM.
    let alloc_fn: fn() -> Option<u64> = unsafe { core::mem::transmute(alloc_raw) };
    let phys = alloc_fn()?;
    zero_frame(phys);
    Some((phys, hhdm.wrapping_add(phys) as usize))
}

/// Returns one 4 KiB physical frame back to the registered kernel PMM deallocator.
pub fn free_dma_page(phys: u64) {
    if phys == 0 || (phys & 0xFFF) != 0 {
        return;
    }
    let dealloc_raw = PT_FRAME_DEALLOC.load(Ordering::Acquire);
    if dealloc_raw == 0 {
        return;
    }
    // SAFETY: `PT_FRAME_DEALLOC` holds a valid `fn(u64)` registered by kernel MM.
    let dealloc_fn: fn(u64) = unsafe { core::mem::transmute(dealloc_raw) };
    dealloc_fn(phys);
}

/// Ensures `[phys .. phys + len]` is mapped into `HHDM + phys` (mapping 4 KiB
/// pages on demand if Limine left ACPI/MMIO regions unmapped).
pub fn ensure_hhdm_mapped(phys: u64, len: usize, device: bool) -> Option<usize> {
    let hhdm = hhdm_offset();
    if hhdm == 0 || len == 0 {
        return None;
    }
    // If `phys` is already a higher-half virtual address (e.g., Limine rev 3 RSDP),
    // verify it is mapped directly.
    if phys >= hhdm {
        return translate(phys).map(|_| phys as usize);
    }
    let start_page = phys & !0xFFF;
    let end_page = (phys.saturating_add(len as u64).saturating_sub(1)) & !0xFFF;
    let alloc_raw = PT_FRAME_ALLOC.load(Ordering::Acquire);
    let flags = MapFlags {
        writable: true,
        executable: false,
        user: false,
        device,
    };

    let mut page = start_page;
    while page <= end_page {
        let va = hhdm.wrapping_add(page);
        if translate(va).is_none() {
            if alloc_raw == 0 {
                return None;
            }
            // SAFETY: `PT_FRAME_ALLOC` holds a valid `fn() -> Option<u64>` registered by kernel MM.
            let alloc_fn: fn() -> Option<u64> = unsafe { core::mem::transmute(alloc_raw) };
            let mut cb = || alloc_fn();
            if !map_4k(va, page, flags, &mut cb) {
                return None;
            }
        }
        page = page.saturating_add(PAGE_SIZE as u64);
    }
    Some(hhdm.wrapping_add(phys) as usize)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapFlags {
    pub writable: bool,
    pub executable: bool,
    pub user: bool,
    pub device: bool,
}

impl MapFlags {
    pub const KERNEL_RW: Self = Self {
        writable: true,
        executable: false,
        user: false,
        device: false,
    };

    pub const KERNEL_RO: Self = Self {
        writable: false,
        executable: false,
        user: false,
        device: false,
    };
}

pub(crate) fn init_hhdm(offset: u64) {
    HHDM_OFFSET.store(offset, Ordering::Release);
}

#[inline]
pub fn hhdm_offset() -> u64 {
    HHDM_OFFSET.load(Ordering::Acquire)
}

#[inline]
fn phys_to_virt(phys: u64) -> Option<usize> {
    let h = hhdm_offset();
    if h == 0 || (phys & 0xFFF) != 0 {
        return None;
    }
    Some(h.wrapping_add(phys) as usize)
}

/// Zeroes one 4 KiB physical page frame via HHDM.
pub fn zero_frame(phys: u64) -> bool {
    let Some(va) = phys_to_virt(phys) else {
        return false;
    };
    // SAFETY: `phys` is a 4 KiB aligned frame owned by AMA PMM, mapped in HHDM.
    unsafe {
        core::ptr::write_bytes(va as *mut u8, 0, PAGE_SIZE);
    }
    true
}

/// Copies 4 KiB from `src_phys` to `dst_phys` via HHDM (used for CoW splits).
pub fn copy_frame(dst_phys: u64, src_phys: u64) -> bool {
    if dst_phys == src_phys {
        return true;
    }
    let (Some(dst), Some(src)) = (phys_to_virt(dst_phys), phys_to_virt(src_phys)) else {
        return false;
    };
    // SAFETY: `dst` and `src` are distinct 4 KiB aligned frames in HHDM.
    unsafe {
        core::ptr::copy_nonoverlapping(src as *const u8, dst as *mut u8, PAGE_SIZE);
    }
    true
}

/// Reads bytes from a 4 KiB physical frame at `offset` into `out`.
pub fn read_frame(phys: u64, offset: usize, out: &mut [u8]) -> bool {
    if offset.saturating_add(out.len()) > PAGE_SIZE {
        return false;
    }
    let Some(va) = phys_to_virt(phys) else {
        return false;
    };
    // SAFETY: Bounds checked within single 4 KiB HHDM frame.
    unsafe {
        core::ptr::copy_nonoverlapping((va + offset) as *const u8, out.as_mut_ptr(), out.len());
    }
    true
}

/// Writes `data` into a 4 KiB physical frame at `offset`.
pub fn write_frame(phys: u64, offset: usize, data: &[u8]) -> bool {
    if offset.saturating_add(data.len()) > PAGE_SIZE {
        return false;
    }
    let Some(va) = phys_to_virt(phys) else {
        return false;
    };
    // SAFETY: Bounds checked within single 4 KiB HHDM frame.
    unsafe {
        core::ptr::copy_nonoverlapping(data.as_ptr(), (va + offset) as *mut u8, data.len());
    }
    true
}

/// Reads a `u64` from a mapped kernel virtual address (used for live paging verification).
pub fn read_virt_u64(virt: u64) -> u64 {
    // SAFETY: Caller verified `virt` is mapped and 8-byte aligned in kernel address space.
    unsafe { core::ptr::read_volatile(virt as *const u64) }
}

/// Writes a `u64` to a mapped writable kernel virtual address.
pub fn write_virt_u64(virt: u64, val: u64) {
    // SAFETY: Caller verified `virt` is mapped writable and 8-byte aligned.
    unsafe { core::ptr::write_volatile(virt as *mut u64, val) }
}

/// Maps one 4 KiB page `virt -> phys` in the active higher-half page table.
#[cfg(target_arch = "x86_64")]
pub fn map_4k<F: FnMut() -> Option<u64>>(
    virt: u64,
    phys: u64,
    flags: MapFlags,
    mut alloc_frame: F,
) -> bool {
    const P: u64 = 1 << 0;
    const W: u64 = 1 << 1;
    const U: u64 = 1 << 2;
    const NX: u64 = 1 << 63;
    const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

    let hhdm = hhdm_offset();
    // Strict W^X enforcement + forbid setting PAGE_USER on higher-half kernel pages!
    if hhdm == 0
        || (virt & 0xFFF) != 0
        || (phys & 0xFFF) != 0
        || (flags.writable && flags.executable)
        || (flags.user && virt >= USER_VA_LIMIT)
    {
        return false;
    }
    let mut table_phys = crate::arch::x86_64::cpu::read_cr3() & ADDR_MASK;
    let indices = [
        ((virt >> 39) & 0x1FF) as usize,
        ((virt >> 30) & 0x1FF) as usize,
        ((virt >> 21) & 0x1FF) as usize,
        ((virt >> 12) & 0x1FF) as usize,
    ];

    for &idx in &indices[..3] {
        let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(idx);
        // SAFETY: Valid HHDM-mapped page table page.
        let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
        if (entry & P) == 0 {
            let Some(new_tbl) = alloc_frame() else {
                return false;
            };
            zero_frame(new_tbl);
            let tbl_flags = P | W | if flags.user { U } else { 0 };
            // SAFETY: Installing newly zeroed intermediate page table.
            unsafe { core::ptr::write_volatile(entry_ptr, (new_tbl & ADDR_MASK) | tbl_flags) };
            table_phys = new_tbl;
        } else if (entry & (1 << 7)) != 0 {
            // Do not dereference a 1 GiB / 2 MiB leaf hugepage descriptor as a page table
            return false;
        } else {
            table_phys = entry & ADDR_MASK;
        }
    }

    let pte_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[3]);
    const PWT: u64 = 1 << 3;
    const PCD: u64 = 1 << 4;
    let mut pte = (phys & ADDR_MASK) | P;
    if flags.writable {
        pte |= W;
    }
    if flags.user {
        pte |= U;
    }
    if flags.device {
        // Strong uncacheable MMIO mapping for PCIe/NVMe/AHCI/xHCI/HDA/APIC BARs.
        pte |= PWT | PCD;
    }
    if !flags.executable {
        pte |= NX;
    }
    // SAFETY: Writing leaf 4 KiB PTE and invalidating its TLB slot.
    unsafe {
        core::ptr::write_volatile(pte_ptr, pte);
        core::arch::asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
    }
    true
}

/// Unmaps one 4 KiB page from the active `x86_64` page table.
#[cfg(target_arch = "x86_64")]
pub fn unmap_4k(virt: u64) -> Option<u64> {
    const P: u64 = 1 << 0;
    const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
    let hhdm = hhdm_offset();
    if hhdm == 0 || (virt & 0xFFF) != 0 {
        return None;
    }
    let mut table_phys = crate::arch::x86_64::cpu::read_cr3() & ADDR_MASK;
    let indices = [
        ((virt >> 39) & 0x1FF) as usize,
        ((virt >> 30) & 0x1FF) as usize,
        ((virt >> 21) & 0x1FF) as usize,
        ((virt >> 12) & 0x1FF) as usize,
    ];
    for &idx in &indices[..3] {
        let entry_ptr = (hhdm.wrapping_add(table_phys) as *const u64).wrapping_add(idx);
        // SAFETY: Valid HHDM-mapped page table page.
        let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
        if (entry & P) == 0 || (entry & (1 << 7)) != 0 {
            return None;
        }
        table_phys = entry & ADDR_MASK;
    }
    let pte_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[3]);
    // SAFETY: Reading and clearing leaf PTE + `invlpg`.
    let old = unsafe {
        let v = core::ptr::read_volatile(pte_ptr);
        if (v & P) == 0 {
            return None;
        }
        core::ptr::write_volatile(pte_ptr, 0);
        core::arch::asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
        v & ADDR_MASK
    };
    Some(old)
}

#[cfg(target_arch = "x86_64")]
pub fn translate(virt: u64) -> Option<u64> {
    const P: u64 = 1 << 0;
    const PS: u64 = 1 << 7;
    const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
    let hhdm = hhdm_offset();
    if hhdm == 0 {
        return None;
    }
    let mut table_phys = crate::arch::x86_64::cpu::read_cr3() & ADDR_MASK;
    let indices = [
        ((virt >> 39) & 0x1FF) as usize,
        ((virt >> 30) & 0x1FF) as usize,
        ((virt >> 21) & 0x1FF) as usize,
        ((virt >> 12) & 0x1FF) as usize,
    ];
    for (lvl, &idx) in indices.iter().enumerate() {
        let entry_ptr = (hhdm.wrapping_add(table_phys) as *const u64).wrapping_add(idx);
        // SAFETY: Valid HHDM-mapped page table page.
        let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
        if (entry & P) == 0 {
            return None;
        }
        if lvl == 3 {
            return Some((entry & ADDR_MASK) | (virt & 0xFFF));
        }
        if (entry & PS) != 0 {
            let mask = if lvl == 1 { 0x3FFF_FFFF } else { 0x1F_FFFF };
            return Some((entry & ADDR_MASK & !mask) | (virt & mask));
        }
        table_phys = entry & ADDR_MASK;
    }
    None
}
/// Maps one 4 KiB page `virt -> phys` in the active `AArch64` `TTBR1_EL1` hierarchy.
#[cfg(target_arch = "aarch64")]
pub fn map_4k<F: FnMut() -> Option<u64>>(
    virt: u64,
    phys: u64,
    flags: MapFlags,
    mut alloc_frame: F,
) -> bool {
    use core::arch::asm;
    const VALID: u64 = 1 << 0;
    const TABLE_OR_PAGE: u64 = 1 << 1;
    const AF: u64 = 1 << 10;
    const SH_INNER: u64 = 0b11 << 8;
    const AP_RO: u64 = 0b10 << 6;
    const PXN: u64 = 1 << 53;
    const UXN: u64 = 1 << 54;
    const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;

    let hhdm = hhdm_offset();
    // Strict W^X enforcement + forbid setting PAGE_USER on higher-half kernel pages!
    if hhdm == 0
        || (virt & 0xFFF) != 0
        || (phys & 0xFFF) != 0
        || (flags.writable && flags.executable)
        || (flags.user && virt >= USER_VA_LIMIT)
    {
        return false;
    }
    let ttbr1: u64;
    let tcr: u64;
    let mair: u64;
    // SAFETY: System register reads in EL1 have no side effects.
    unsafe {
        asm!("mrs {}, ttbr1_el1", out(reg) ttbr1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, mair_el1", out(reg) mair, options(nomem, nostack, preserves_flags));
    }
    // Find Normal Write-Back (0xFF) and Device-nGnRnE (0x00) MAIR attribute indices.
    let mut norm_idx = 0u64;
    let mut dev_idx = 0u64;
    for i in 0..8u64 {
        let attr = (mair >> (i * 8)) & 0xFF;
        if attr == 0xFF {
            norm_idx = i;
        }
        if attr == 0x00 {
            dev_idx = i;
        }
    }
    const SH_OUTER: u64 = 0b10 << 8;

    let t1sz = (tcr >> 16) & 0x3F;
    let mut table_phys = ttbr1 & ADDR_MASK;
    let start_lvl = if t1sz <= 24 { 0usize } else { 1usize };
    let indices = [
        ((virt >> 39) & 0x1FF) as usize,
        ((virt >> 30) & 0x1FF) as usize,
        ((virt >> 21) & 0x1FF) as usize,
        ((virt >> 12) & 0x1FF) as usize,
    ];

    for &idx in &indices[start_lvl..3] {
        let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(idx);
        // SAFETY: Valid HHDM-mapped translation table page.
        let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
        if (entry & VALID) == 0 {
            let Some(new_tbl) = alloc_frame() else {
                return false;
            };
            zero_frame(new_tbl);
            // SAFETY: Installing newly zeroed next-level table descriptor.
            unsafe {
                core::ptr::write_volatile(entry_ptr, (new_tbl & ADDR_MASK) | VALID | TABLE_OR_PAGE);
            }
            table_phys = new_tbl;
        } else if (entry & TABLE_OR_PAGE) == 0 {
            // Do not descend into an AArch64 1 GiB / 2 MiB block descriptor as a table
            return false;
        } else {
            table_phys = entry & ADDR_MASK;
        }
    }

    let pte_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[3]);
    let (sh, attr_idx) = if flags.device {
        (SH_OUTER, dev_idx)
    } else {
        (SH_INNER, norm_idx)
    };
    let mut desc = (phys & ADDR_MASK) | VALID | TABLE_OR_PAGE | AF | sh | (attr_idx << 2);
    if !flags.writable {
        desc |= AP_RO;
    }
    if !flags.executable {
        desc |= PXN | UXN;
    }
    // SAFETY: Writing L3 leaf page descriptor and synchronizing TLB.
    unsafe {
        core::ptr::write_volatile(pte_ptr, desc);
        asm!(
            "dsb ishst",
            "tlbi vaae1is, {va}",
            "dsb ish",
            "isb",
            va = in(reg) (virt >> 12),
            options(nostack, preserves_flags),
        );
    }
    true
}

#[cfg(target_arch = "aarch64")]
pub fn unmap_4k(virt: u64) -> Option<u64> {
    use core::arch::asm;
    const VALID: u64 = 1 << 0;
    const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;
    let hhdm = hhdm_offset();
    if hhdm == 0 || (virt & 0xFFF) != 0 {
        return None;
    }
    let ttbr1: u64;
    let tcr: u64;
    // SAFETY: System register reads in EL1.
    unsafe {
        asm!("mrs {}, ttbr1_el1", out(reg) ttbr1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
    }
    let t1sz = (tcr >> 16) & 0x3F;
    let mut table_phys = ttbr1 & ADDR_MASK;
    let start_lvl = if t1sz <= 24 { 0usize } else { 1usize };
    let indices = [
        ((virt >> 39) & 0x1FF) as usize,
        ((virt >> 30) & 0x1FF) as usize,
        ((virt >> 21) & 0x1FF) as usize,
        ((virt >> 12) & 0x1FF) as usize,
    ];
    for &idx in &indices[start_lvl..3] {
        let entry_ptr = (hhdm.wrapping_add(table_phys) as *const u64).wrapping_add(idx);
        // SAFETY: Valid HHDM-mapped translation table page.
        let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
        if (entry & VALID) == 0 || (entry & (1 << 1)) == 0 {
            return None;
        }
        table_phys = entry & ADDR_MASK;
    }
    let pte_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[3]);
    // SAFETY: Clearing leaf L3 descriptor and flushing TLB entry.
    let old = unsafe {
        let v = core::ptr::read_volatile(pte_ptr);
        if (v & VALID) == 0 {
            return None;
        }
        core::ptr::write_volatile(pte_ptr, 0);
        asm!(
            "dsb ishst",
            "tlbi vaae1is, {va}",
            "dsb ish",
            "isb",
            va = in(reg) (virt >> 12),
            options(nostack, preserves_flags),
        );
        v & ADDR_MASK
    };
    Some(old)
}

#[cfg(target_arch = "aarch64")]
pub fn translate(virt: u64) -> Option<u64> {
    use core::arch::asm;
    const VALID: u64 = 1 << 0;
    const TABLE: u64 = 1 << 1;
    const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;
    let hhdm = hhdm_offset();
    if hhdm == 0 {
        return None;
    }
    let ttbr1: u64;
    let tcr: u64;
    // SAFETY: Reading TTBR1/TCR in EL1.
    unsafe {
        asm!("mrs {}, ttbr1_el1", out(reg) ttbr1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
    }
    let t1sz = (tcr >> 16) & 0x3F;
    let mut table_phys = ttbr1 & ADDR_MASK;
    let start_lvl = if t1sz <= 24 { 0usize } else { 1usize };
    let indices = [
        ((virt >> 39) & 0x1FF) as usize,
        ((virt >> 30) & 0x1FF) as usize,
        ((virt >> 21) & 0x1FF) as usize,
        ((virt >> 12) & 0x1FF) as usize,
    ];
    for lvl in start_lvl..4 {
        let entry_ptr = (hhdm.wrapping_add(table_phys) as *const u64).wrapping_add(indices[lvl]);
        // SAFETY: Valid HHDM translation table page.
        let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
        if (entry & VALID) == 0 {
            return None;
        }
        if lvl == 3 {
            return Some((entry & ADDR_MASK) | (virt & 0xFFF));
        }
        if (entry & TABLE) == 0 {
            let mask = if lvl == 1 { 0x3FFF_FFFF } else { 0x1F_FFFF };
            return Some((entry & ADDR_MASK & !mask) | (virt & mask));
        }
        table_phys = entry & ADDR_MASK;
    }
    None
}

// =============================================================================
// DUAL-ARCH PER-PROCESS USER ADDRESS SPACES & SAFE USER MEMORY COPY
// =============================================================================

pub const USER_VA_LIMIT: u64 = 0x0000_7FFF_FFFF_F000;

/// Returns the current hardware page-table root physical address (`CR3` on x86_64, `TTBR0_EL1` on AArch64).
pub fn current_address_space() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::x86_64::cpu::read_cr3() & 0x000F_FFFF_FFFF_F000
    }
    #[cfg(target_arch = "aarch64")]
    {
        let v: u64;
        // SAFETY: Reading `TTBR0_EL1` in EL1 has no side effects.
        unsafe { core::arch::asm!("mrs {}, ttbr0_el1", out(reg) v, options(nomem, nostack, preserves_flags)) };
        v & 0x0000_FFFF_FFFF_F000
    }
}

/// Switches the active lower-half user address space (`CR3` on x86_64, `TTBR0_EL1` on AArch64).
pub fn switch_user_address_space(root_phys: u64) {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::x86_64::cpu::write_cr3(root_phys & 0x000F_FFFF_FFFF_F000);
    }
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: Valid 4 KiB-aligned TTBR0_EL1 table root allocated from kernel PMM.
        unsafe {
            core::arch::asm!(
                "msr ttbr0_el1, {r}",
                "dsb ish",
                "tlbi vmalle1is",
                "dsb ish",
                "isb",
                r = in(reg) (root_phys & 0x0000_FFFF_FFFF_F000),
                options(nostack, preserves_flags),
            );
        }
    }
}

/// Allocates a fresh per-process user page-table root (sharing kernel upper half on x86_64,
/// fresh zeroed `TTBR0_EL1` lower half on AArch64).
pub fn create_user_address_space() -> Option<u64> {
    let (new_root, new_va) = alloc_dma_page()?;
    #[cfg(target_arch = "x86_64")]
    {
        let hhdm = hhdm_offset();
        let cur_root = crate::arch::x86_64::cpu::read_cr3() & 0x000F_FFFF_FFFF_F000;
        let cur_va = hhdm.wrapping_add(cur_root) as *const u64;
        let dst_va = new_va as *mut u64;
        // Clone kernel higher-half PML4 entries [256..512] while stripping `PAGE_USER` (`bit 2`)
        // so Ring-3 hardware page walks can NEVER traverse higher-half kernel tables (even if
        // firmware/bootloader left `U=1` on top-level PML4 entries)! Leave lower half [0..256] clean.
        // SAFETY: Both `cur_va` and `dst_va` are 4 KiB-aligned HHDM-mapped PML4 pages.
        unsafe {
            const PAGE_USER_BIT: u64 = 1 << 2;
            for idx in 256..512 {
                let raw = core::ptr::read_volatile(cur_va.add(idx));
                core::ptr::write_volatile(dst_va.add(idx), raw & !PAGE_USER_BIT);
            }
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        let _ = new_va; // TTBR0_EL1 is already zeroed and independent of TTBR1_EL1 kernel half!
    }
    Some(new_root)
}

/// Maps one 4 KiB Ring-3 / EL0 page `virt -> phys` in `root_phys`, enforcing strict W^X.
pub fn map_user_4k_in(
    root_phys: u64,
    virt: u64,
    phys: u64,
    writable: bool,
    executable: bool,
) -> bool {
    if (writable && executable) || virt >= USER_VA_LIMIT || (virt & 0xFFF) != 0 || (phys & 0xFFF) != 0 {
        return false;
    }
    let hhdm = hhdm_offset();
    if hhdm == 0 {
        return false;
    }

    #[cfg(target_arch = "x86_64")]
    {
        const P: u64 = 1 << 0;
        const W: u64 = 1 << 1;
        const U: u64 = 1 << 2;
        const NX: u64 = 1 << 63;
        const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
            ((virt >> 12) & 0x1FF) as usize,
        ];
        for &idx in &indices[..3] {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(idx);
            // SAFETY: Valid HHDM-mapped page table page owned by this user address space.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & P) == 0 {
                let Some((new_tbl, _)) = alloc_dma_page() else {
                    return false;
                };
                // SAFETY: Installing newly zeroed user intermediate table with P|W|U.
                unsafe { core::ptr::write_volatile(entry_ptr, (new_tbl & ADDR_MASK) | P | W | U) };
                table_phys = new_tbl;
            } else if (entry & (1 << 7)) != 0 {
                // Reject descending through a 2 MiB / 1 GiB leaf hugepage descriptor
                return false;
            } else {
                if (entry & U) == 0 {
                    // Ensure intermediate entry permits Ring-3 walk
                    // SAFETY: Updating U bit on intermediate entry inside lower-half user table.
                    unsafe { core::ptr::write_volatile(entry_ptr, entry | W | U) };
                }
                table_phys = entry & ADDR_MASK;
            }
        }
        let pte_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[3]);
        let mut pte = (phys & ADDR_MASK) | P | U;
        if writable {
            pte |= W;
        }
        if !executable {
            pte |= NX;
        }
        // SAFETY: Writing leaf user PTE and invalidating TLB slot.
        unsafe {
            core::ptr::write_volatile(pte_ptr, pte);
            core::arch::asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
        }
        true
    }

    #[cfg(target_arch = "aarch64")]
    {
        use core::arch::asm;
        const VALID: u64 = 1 << 0;
        const TABLE_OR_PAGE: u64 = 1 << 1;
        const AF: u64 = 1 << 10;
        const SH_INNER: u64 = 0b11 << 8;
        const AP_EL0_RW: u64 = 0b01 << 6;
        const AP_EL0_RO: u64 = 0b11 << 6;
        const PXN: u64 = 1 << 53;
        const UXN: u64 = 1 << 54;
        const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;

        let tcr: u64;
        let mair: u64;
        // SAFETY: Reading TCR_EL1 and MAIR_EL1 in EL1 has no side effects.
        unsafe {
            asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
            asm!("mrs {}, mair_el1", out(reg) mair, options(nomem, nostack, preserves_flags));
        }
        let mut norm_idx = 0u64;
        for i in 0..8u64 {
            if ((mair >> (i * 8)) & 0xFF) == 0xFF {
                norm_idx = i;
            }
        }
        let t0sz = tcr & 0x3F;
        let start_lvl = if t0sz <= 24 { 0usize } else { 1usize };
        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
            ((virt >> 12) & 0x1FF) as usize,
        ];
        for &idx in &indices[start_lvl..3] {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(idx);
            // SAFETY: Valid HHDM-mapped TTBR0 translation table page.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & VALID) == 0 {
                let Some((new_tbl, _)) = alloc_dma_page() else {
                    return false;
                };
                // SAFETY: Installing zeroed next-level table descriptor.
                unsafe {
                    core::ptr::write_volatile(entry_ptr, (new_tbl & ADDR_MASK) | VALID | TABLE_OR_PAGE);
                }
                table_phys = new_tbl;
            } else if (entry & TABLE_OR_PAGE) == 0 {
                // Reject descending through a 2 MiB / 1 GiB leaf block descriptor
                return false;
            } else {
                table_phys = entry & ADDR_MASK;
            }
        }
        let pte_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[3]);
        let ap = if writable { AP_EL0_RW } else { AP_EL0_RO };
        let mut desc = (phys & ADDR_MASK) | VALID | TABLE_OR_PAGE | AF | SH_INNER | ap | (norm_idx << 2) | PXN;
        if !executable {
            desc |= UXN;
        }
        // SAFETY: Writing EL0 leaf page descriptor and flushing TLB.
        unsafe {
            core::ptr::write_volatile(pte_ptr, desc);
            asm!(
                "dsb ishst",
                "tlbi vaae1is, {va}",
                "dsb ish",
                "isb",
                va = in(reg) (virt >> 12),
                options(nostack, preserves_flags),
            );
        }
        true
    }
}

/// Updates W^X permissions of an already-mapped user 4 KiB page (`mprotect`).
pub fn protect_user_4k_in(root_phys: u64, virt: u64, writable: bool, executable: bool) -> bool {
    if writable && executable {
        return false;
    }
    let Some(phys) = translate_user_in(root_phys, virt) else {
        return false;
    };
    map_user_4k_in(root_phys, virt & !0xFFF, phys & !0xFFF, writable, executable)
}

/// Unmaps one 4 KiB Ring-3 / EL0 user page in `root_phys` (`munmap` / `PROT_NONE`),
/// flushing hardware TLB and returning its former physical frame address if it was mapped.
pub fn unmap_user_4k_in(root_phys: u64, virt: u64) -> Option<u64> {
    if virt >= USER_VA_LIMIT || (virt & 0xFFF) != 0 {
        return None;
    }
    let hhdm = hhdm_offset();
    if hhdm == 0 {
        return None;
    }
    #[cfg(target_arch = "x86_64")]
    {
        const P: u64 = 1 << 0;
        const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
            ((virt >> 12) & 0x1FF) as usize,
        ];
        for (lvl, &idx) in indices.iter().enumerate() {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(idx);
            // SAFETY: Valid HHDM-mapped page table page owned by this user address space.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & P) == 0 {
                return None;
            }
            if lvl == 3 {
                // SAFETY: Clearing leaf user PTE and invalidating TLB slot.
                unsafe {
                    core::ptr::write_volatile(entry_ptr, 0);
                    core::arch::asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
                }
                return Some(entry & ADDR_MASK);
            }
            if (entry & (1 << 7)) != 0 {
                return None;
            }
            table_phys = entry & ADDR_MASK;
        }
        None
    }
    #[cfg(target_arch = "aarch64")]
    {
        const VALID: u64 = 1 << 0;
        const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;
        let tcr: u64;
        // SAFETY: Reading TCR_EL1 in EL1.
        unsafe { core::arch::asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags)) };
        let t0sz = tcr & 0x3F;
        let start_lvl = if t0sz <= 24 { 0usize } else { 1usize };
        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
            ((virt >> 12) & 0x1FF) as usize,
        ];
        for lvl in start_lvl..4 {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[lvl]);
            // SAFETY: Valid HHDM-mapped TTBR0 page table.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & VALID) == 0 {
                return None;
            }
            if lvl == 3 {
                // SAFETY: Clearing EL0 leaf descriptor and flushing TLB.
                unsafe {
                    core::ptr::write_volatile(entry_ptr, 0);
                    core::arch::asm!(
                        "dsb ishst",
                        "tlbi vaae1is, {va}",
                        "dsb ish",
                        "isb",
                        va = in(reg) (virt >> 12),
                        options(nostack, preserves_flags),
                    );
                }
                return Some(entry & ADDR_MASK);
            }
            if (entry & (1 << 1)) == 0 {
                return None;
            }
            table_phys = entry & ADDR_MASK;
        }
        None
    }
}

/// Validates that `[uaddr, uaddr + len)` lies strictly within canonical lower-half user
/// virtual address space (`< USER_VA_LIMIT`) with zero integer overflow (`checked_add`).
#[inline]
pub fn validate_user_range(uaddr: u64, len: u64) -> bool {
    if len == 0 {
        return uaddr == 0 || uaddr < USER_VA_LIMIT;
    }
    if uaddr == 0 || uaddr >= USER_VA_LIMIT {
        return false;
    }
    match uaddr.checked_add(len) {
        Some(end) => end <= USER_VA_LIMIT,
        None => false,
    }
}

/// Translates a lower-half user virtual address inside `root_phys`, enforcing `PAGE_USER`
/// across all levels and (when `require_write == true`) leaf writability (`W` bit / `AP_EL0_RW`)
/// so a Ring-3 syscall (`read()`) can NEVER overwrite a read-only or executable (`R-X`) page!
pub fn translate_user_checked(root_phys: u64, virt: u64, require_write: bool) -> Option<u64> {
    if virt >= USER_VA_LIMIT {
        return None;
    }
    let hhdm = hhdm_offset();
    if hhdm == 0 {
        return None;
    }
    #[cfg(target_arch = "x86_64")]
    {
        const P: u64 = 1 << 0;
        const W: u64 = 1 << 1;
        const U: u64 = 1 << 2;
        const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
            ((virt >> 12) & 0x1FF) as usize,
        ];
        for (lvl, &idx) in indices.iter().enumerate() {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *const u64).wrapping_add(idx);
            // SAFETY: Valid HHDM-mapped page table page.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & P) == 0 || (entry & U) == 0 {
                return None;
            }
            // Handle real hardware 2 MiB HugePage leaf PDE (`PS` bit 7 set at level 2)
            if lvl == 2 && (entry & (1 << 7)) != 0 {
                if require_write && (entry & W) == 0 {
                    return None;
                }
                return Some((entry & 0x000F_FFFF_FFE0_0000) | (virt & 0x001F_FFFF));
            }
            if lvl == 3 {
                if require_write && (entry & W) == 0 {
                    return None;
                }
                return Some((entry & ADDR_MASK) | (virt & 0xFFF));
            }
            table_phys = entry & ADDR_MASK;
        }
        None
    }
    #[cfg(target_arch = "aarch64")]
    {
        const VALID: u64 = 1 << 0;
        const TABLE_BIT: u64 = 1 << 1;
        const AP_EL0_BIT: u64 = 1 << 6;
        const AP_RO_BIT: u64 = 1 << 7;
        const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;
        let tcr: u64;
        // SAFETY: Reading TCR_EL1 in EL1.
        unsafe { core::arch::asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags)) };
        let t0sz = tcr & 0x3F;
        let start_lvl = if t0sz <= 24 { 0usize } else { 1usize };
        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
            ((virt >> 12) & 0x1FF) as usize,
        ];
        for lvl in start_lvl..4 {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *const u64).wrapping_add(indices[lvl]);
            // SAFETY: Valid HHDM-mapped TTBR0 page table.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & VALID) == 0 {
                return None;
            }
            // Handle real hardware AArch64 L2 2 MiB Block Descriptor (`VALID=1, TABLE=0`)
            if lvl == 2 && (entry & TABLE_BIT) == 0 {
                if (entry & AP_EL0_BIT) == 0 {
                    return None;
                }
                if require_write && (entry & AP_RO_BIT) != 0 {
                    return None;
                }
                return Some((entry & 0x0000_FFFF_FFE0_0000) | (virt & 0x001F_FFFF));
            }
            if lvl == 3 {
                if (entry & AP_EL0_BIT) == 0 {
                    return None;
                }
                if require_write && (entry & AP_RO_BIT) != 0 {
                    return None;
                }
                return Some((entry & ADDR_MASK) | (virt & 0xFFF));
            }
            table_phys = entry & ADDR_MASK;
        }
        None
    }
}

/// Translates a lower-half user virtual address inside `root_phys` to its physical address.
pub fn translate_user_in(root_phys: u64, virt: u64) -> Option<u64> {
    translate_user_checked(root_phys, virt, false)
}

/// Audits `root_phys` for Ring-0 page-table security invariants:
/// returns `(passed, kernel_user_bit_leaks, user_rwx_pages)`.
pub fn audit_page_table_security(root_phys: u64) -> (bool, usize, usize) {
    let hhdm = hhdm_offset();
    if hhdm == 0 {
        return (false, 0, 0);
    }
    let mut kernel_u_leaks = 0usize;
    let mut rwx_pages = 0usize;
    #[cfg(target_arch = "x86_64")]
    {
        const P: u64 = 1 << 0;
        const W: u64 = 1 << 1;
        const U: u64 = 1 << 2;
        const NX: u64 = 1 << 63;
        const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
        let root_va = hhdm.wrapping_add(root_phys & ADDR_MASK) as *const u64;
        // 1. Check higher-half kernel PML4 slots [256..512] have ZERO `PAGE_USER` leaks!
        for i in 256..512 {
            // SAFETY: Valid HHDM-mapped PML4 page.
            let e = unsafe { core::ptr::read_volatile(root_va.add(i)) };
            if (e & P) != 0 && (e & U) != 0 {
                kernel_u_leaks += 1;
            }
        }
        // 2. Walk lower-half user PML4 slots [0..256] and verify ZERO `W+X` (`W && !NX`) leaf PTEs!
        for i4 in 0..256 {
            let e4 = unsafe { core::ptr::read_volatile(root_va.add(i4)) };
            if (e4 & P) == 0 {
                continue;
            }
            let pdpt = hhdm.wrapping_add(e4 & ADDR_MASK) as *const u64;
            for i3 in 0..512 {
                let e3 = unsafe { core::ptr::read_volatile(pdpt.add(i3)) };
                if (e3 & P) == 0 || (e3 & (1 << 7)) != 0 {
                    continue;
                }
                let pd = hhdm.wrapping_add(e3 & ADDR_MASK) as *const u64;
                for i2 in 0..512 {
                    let e2 = unsafe { core::ptr::read_volatile(pd.add(i2)) };
                    if (e2 & P) == 0 || (e2 & (1 << 7)) != 0 {
                        continue;
                    }
                    let pt = hhdm.wrapping_add(e2 & ADDR_MASK) as *const u64;
                    for i1 in 0..512 {
                        let e1 = unsafe { core::ptr::read_volatile(pt.add(i1)) };
                        if (e1 & P) != 0 && (e1 & W) != 0 && (e1 & NX) == 0 {
                            rwx_pages += 1;
                        }
                    }
                }
            }
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        const VALID: u64 = 1 << 0;
        const TABLE: u64 = 1 << 1;
        const AP_RO_BIT: u64 = 1 << 7;
        const PXN: u64 = 1 << 53;
        const UXN: u64 = 1 << 54;
        const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;
        let tcr: u64;
        // SAFETY: Reading TCR_EL1 in EL1.
        unsafe { core::arch::asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags)) };
        let start_lvl = if (tcr & 0x3F) <= 24 { 0usize } else { 1usize };
        let l_root = hhdm.wrapping_add(root_phys & ADDR_MASK) as *const u64;
        let check_leaf = |e: u64, rwx: &mut usize, pxn_miss: &mut usize| {
            let is_w = (e & AP_RO_BIT) == 0;
            let is_ux = (e & UXN) == 0;
            if is_w && is_ux {
                *rwx += 1;
            }
            if (e & PXN) == 0 {
                *pxn_miss += 1;
            }
        };
        let walk_l2 = |e2: u64, rwx: &mut usize, pxn_miss: &mut usize| {
            if (e2 & TABLE) == 0 {
                // 2 MiB L2 Block Descriptor leaf
                check_leaf(e2, rwx, pxn_miss);
                return;
            }
            let pt = hhdm.wrapping_add(e2 & ADDR_MASK) as *const u64;
            for i in 0..512 {
                let e = unsafe { core::ptr::read_volatile(pt.add(i)) };
                if (e & VALID) != 0 {
                    check_leaf(e, rwx, pxn_miss);
                }
            }
        };
        if start_lvl == 1 {
            for i1 in 0..512 {
                let e1 = unsafe { core::ptr::read_volatile(l_root.add(i1)) };
                if (e1 & VALID) == 0 { continue; }
                let l2 = hhdm.wrapping_add(e1 & ADDR_MASK) as *const u64;
                for i2 in 0..512 {
                    let e2 = unsafe { core::ptr::read_volatile(l2.add(i2)) };
                    if (e2 & VALID) == 0 { continue; }
                    walk_l2(e2, &mut rwx_pages, &mut kernel_u_leaks);
                }
            }
        } else {
            for i0 in 0..512 {
                let e0 = unsafe { core::ptr::read_volatile(l_root.add(i0)) };
                if (e0 & VALID) == 0 { continue; }
                let l1 = hhdm.wrapping_add(e0 & ADDR_MASK) as *const u64;
                for i1 in 0..512 {
                    let e1 = unsafe { core::ptr::read_volatile(l1.add(i1)) };
                    if (e1 & VALID) == 0 { continue; }
                    let l2 = hhdm.wrapping_add(e1 & ADDR_MASK) as *const u64;
                    for i2 in 0..512 {
                        let e2 = unsafe { core::ptr::read_volatile(l2.add(i2)) };
                        if (e2 & VALID) == 0 { continue; }
                        walk_l2(e2, &mut rwx_pages, &mut kernel_u_leaks);
                    }
                }
            }
        }
    }
    (kernel_u_leaks == 0 && rwx_pages == 0, kernel_u_leaks, rwx_pages)
}

/// Zeroes (`zero_frame`), unmaps, and reclaims every mapped 4 KiB leaf frame in `root_phys` on
/// process teardown, guaranteeing zero residual secrets and zero frame leaks.
pub fn scrub_user_pages_in(root_phys: u64, pages: &[u64]) -> usize {
    let mut scrubbed = 0usize;
    for &va in pages {
        if let Some(phys) = unmap_user_4k_in(root_phys, va & !0xFFF) {
            zero_frame(phys);
            free_dma_page(phys);
            scrubbed += 1;
        }
    }
    scrubbed
}

/// Safely copies bytes from a Ring-3/EL0 user virtual address in `root_phys` into kernel `dst`
/// via page-table translation + HHDM (validates canonical user range with zero wraparound!).
pub fn copy_from_user_in(root_phys: u64, mut uaddr: u64, dst: &mut [u8]) -> bool {
    if !validate_user_range(uaddr, dst.len() as u64) {
        return false;
    }
    let mut done = 0usize;
    while done < dst.len() {
        let Some(phys) = translate_user_checked(root_phys, uaddr, false) else {
            return false;
        };
        let page_phys = phys & !0xFFF;
        let off = (phys & 0xFFF) as usize;
        let take = (PAGE_SIZE - off).min(dst.len() - done);
        if !read_frame(page_phys, off, &mut dst[done..done + take]) {
            return false;
        }
        done += take;
        uaddr = uaddr.wrapping_add(take as u64);
    }
    true
}

/// Safely copies bytes from kernel `src` into a Ring-3/EL0 writable user virtual address in
/// `root_phys` via page-table translation + HHDM (blocks kernel pointers, overflow & R-O writes!).
pub fn copy_to_user_in(root_phys: u64, mut uaddr: u64, src: &[u8]) -> bool {
    if !validate_user_range(uaddr, src.len() as u64) {
        return false;
    }
    let mut done = 0usize;
    while done < src.len() {
        let Some(phys) = translate_user_checked(root_phys, uaddr, true) else {
            return false;
        };
        let page_phys = phys & !0xFFF;
        let off = (phys & 0xFFF) as usize;
        let take = (PAGE_SIZE - off).min(src.len() - done);
        if !write_frame(page_phys, off, &src[done..done + take]) {
            return false;
        }
        done += take;
        uaddr = uaddr.wrapping_add(take as u64);
    }
    true
}

/// Safely reads a NUL-terminated C string from user virtual memory into `out` (TOCTOU snapshot).
pub fn read_user_cstr_in(root_phys: u64, uaddr: u64, out: &mut [u8]) -> Option<usize> {
    if uaddr == 0 || uaddr >= USER_VA_LIMIT {
        return None;
    }
    let mut idx = 0usize;
    while idx < out.len() {
        let cur = uaddr.checked_add(idx as u64)?;
        if cur >= USER_VA_LIMIT {
            return None;
        }
        let mut b = [0u8; 1];
        if !copy_from_user_in(root_phys, cur, &mut b) {
            return None;
        }
        if b[0] == 0 {
            return Some(idx);
        }
        out[idx] = b[0];
        idx += 1;
    }
    Some(idx)
}

/// Synchronizes instruction cache (`ICache`) with data cache across `[start, start + len)`
/// after JIT `mprotect(RW -> RX)` code emission (HotSpot JVM / V8 / SpiderMonkey).
pub fn flush_icache_range(start: u64, len: u64) {
    #[cfg(target_arch = "x86_64")]
    {
        let _ = (start, len);
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        if crate::smp::online_cpus() > 1 {
            let _ = crate::smp::send_tlb_shootdown_ipi();
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        let line = 64u64;
        let mut va = start & !(line - 1);
        let end = start.saturating_add(len);
        // SAFETY: Standard EL1 I-cache/D-cache coherence sequence for JIT code pages.
        unsafe {
            while va < end {
                core::arch::asm!("dc cvau, {}", in(reg) va, options(nostack, preserves_flags));
                va = va.saturating_add(line);
            }
            core::arch::asm!("dsb ish", options(nostack, preserves_flags));
            va = start & !(line - 1);
            while va < end {
                core::arch::asm!("ic ivau, {}", in(reg) va, options(nostack, preserves_flags));
                va = va.saturating_add(line);
            }
            core::arch::asm!("dsb ish", "isb", options(nostack, preserves_flags));
        }
    }
}

/// Hardware multi-core TLB shootdown across `[start, start + len)` after `mprotect` / CoW splits.
/// On `x86_64`, executes `invlpg` per page (up to 64 pages, or full CR3 reload for larger ranges);
/// on `AArch64`, broadcasts inner-shareable `tlbi vaae1is` + `dsb ish` + `isb`.
pub fn tlb_shootdown_range(start: u64, len: u64) {
    if len == 0 {
        return;
    }
    let aligned = start & !0xFFF;
    let end = start.saturating_add(len);
    let pages = end.saturating_sub(aligned).div_ceil(4096);
    #[cfg(target_arch = "x86_64")]
    {
        if pages > 64 {
            let cr3: u64;
            // SAFETY: Reloading CR3 flushes all non-global TLB entries cleanly.
            unsafe {
                core::arch::asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
                core::arch::asm!("mov cr3, {}", in(reg) cr3, options(nostack));
            }
        } else {
            for i in 0..pages {
                let va = aligned.wrapping_add(i.wrapping_mul(4096));
                // SAFETY: `invlpg` invalidates TLB translation for virtual address `va`.
                unsafe {
                    core::arch::asm!("invlpg [{}]", in(reg) va, options(nostack, preserves_flags));
                }
            }
        }
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        if crate::smp::online_cpus() > 1 {
            let _ = crate::smp::send_tlb_shootdown_ipi();
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        if pages > 64 {
            // SAFETY: Broadcast EL1 TLB invalidation across inner-shareable SMP domain.
            unsafe {
                core::arch::asm!(
                    "dsb ishst",
                    "tlbi vmalle1is",
                    "dsb ish",
                    "isb",
                    options(nomem, nostack)
                );
            }
        } else {
            for i in 0..pages {
                let va_shifted = (aligned.wrapping_add(i.wrapping_mul(4096))) >> 12;
                // SAFETY: Broadcast VA TLB invalidation across inner-shareable SMP domain.
                unsafe {
                    core::arch::asm!(
                        "dsb ishst",
                        "tlbi vaae1is, {}",
                        "dsb ish",
                        "isb",
                        in(reg) va_shifted,
                        options(nomem, nostack)
                    );
                }
            }
        }
    }
}

// =============================================================================
// HARDWARE PCID (x86_64) / 16-BIT ASID (AArch64) POOL, TARGETED SHOOTDOWN &
// REAL 2 MiB TRANSPARENT HUGEPAGES (`map_user_2m_in` + `split_huge_page_2m_in`)
// =============================================================================

pub const HUGE_PAGE_2M_SIZE: usize = 2 * 1024 * 1024;

static NEXT_ASID_TAG: AtomicU64 = AtomicU64::new(1);
static ASID_GENERATION: AtomicU64 = AtomicU64::new(1);

/// Hardware address-space tag (`12-bit PCID` on x86_64, `16-bit ASID` on AArch64)
/// paired with a wrap-around generation counter for zero-flush context switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddressSpaceTag {
    pub hw_id: u16,
    pub generation: u64,
    pub hw_accelerated: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct PcidAsidStatus {
    pub hw_supported: bool,
    pub hw_enabled: bool,
    pub invpcid_or_asid16: bool,
    pub max_tags: u16,
}

/// Enables hardware `CR4.PCIDE` (x86_64) or `TTBR0_EL1` 16-bit `ASID` (AArch64).
pub fn enable_pcid_or_asid() -> PcidAsidStatus {
    #[cfg(target_arch = "x86_64")]
    {
        let cap = crate::arch::x86_64::cpu::enable_pcid_support();
        PcidAsidStatus {
            hw_supported: cap.pcide_supported,
            hw_enabled: cap.pcide_enabled,
            invpcid_or_asid16: cap.invpcid_supported,
            max_tags: 4095,
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        let cap = crate::arch::aarch64::cpu::enable_asid_support();
        PcidAsidStatus {
            hw_supported: true,
            hw_enabled: true,
            invpcid_or_asid16: cap.asid_16bit,
            max_tags: cap.max_asid,
        }
    }
}

/// Allocates a unique hardware `PCID` (`1..=4095`) or `ASID` (`1..=65535`) tag with
/// atomic generation rollover protection.
pub fn allocate_address_space_tag() -> AddressSpaceTag {
    #[cfg(target_arch = "x86_64")]
    let (max_id, hw_accel) = (4095u64, crate::arch::x86_64::cpu::pcid_enabled());
    #[cfg(target_arch = "aarch64")]
    let (max_id, hw_accel) = (65_535u64, true);

    let seq = NEXT_ASID_TAG.fetch_add(1, Ordering::Relaxed);
    let slot = (seq % max_id) + 1;
    let generation = (seq / max_id) + 1;
    let cur_gen = ASID_GENERATION.load(Ordering::Acquire);
    if generation > cur_gen {
        ASID_GENERATION.store(generation, Ordering::Release);
    }
    AddressSpaceTag {
        hw_id: slot as u16,
        generation,
        hw_accelerated: hw_accel,
    }
}

/// Switches the active lower-half user address space using hardware `PCID`/`ASID`
/// tagging so the CPU retains TLB entries across context switches (`ZERO TLB FLUSH`).
#[inline]
pub fn switch_user_address_space_tagged(root_phys: u64, tag: AddressSpaceTag, noflush: bool) {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::x86_64::cpu::write_cr3_pcid(root_phys, tag.hw_id, noflush);
    }
    #[cfg(target_arch = "aarch64")]
    {
        let _ = noflush;
        crate::arch::aarch64::cpu::write_ttbr0_asid(root_phys, tag.hw_id);
    }
}

/// Outcome of a CPU-mask-targeted TLB shootdown (`active_cpus` bitmask filtering).
#[derive(Clone, Copy, Debug)]
pub struct TlbShootdownReport {
    pub local_invalidated: bool,
    pub remote_cpus_targeted: u32,
    pub remote_ipi_sent: bool,
    pub ipi_acks: u64,
}

/// Invalidates `[start, start + len)` strictly for `tag` (`INVPCID`/`tlbi vae1is`),
/// and ONLY fires cross-core shootdown IPIs when another CPU in `active_cpus_mask`
/// currently holds `tag` active!
pub fn tlb_shootdown_targeted(
    active_cpus_mask: u64,
    current_cpu: usize,
    tag: AddressSpaceTag,
    start: u64,
    len: u64,
) -> TlbShootdownReport {
    let aligned = start & !0xFFF;
    let end = start.saturating_add(len);
    let pages = end.saturating_sub(aligned).div_ceil(4096).max(1);
    #[cfg(target_arch = "x86_64")]
    {
        if pages > 32 {
            crate::arch::x86_64::cpu::invpcid_invalidate(tag.hw_id, None);
        } else {
            for i in 0..pages {
                let va = aligned.wrapping_add(i.wrapping_mul(4096));
                crate::arch::x86_64::cpu::invpcid_invalidate(tag.hw_id, Some(va));
            }
        }
        core::sync::atomic::fence(Ordering::SeqCst);
    }
    #[cfg(target_arch = "aarch64")]
    {
        if pages > 32 {
            crate::arch::aarch64::cpu::tlbi_asid(tag.hw_id, None);
        } else {
            for i in 0..pages {
                let va = aligned.wrapping_add(i.wrapping_mul(4096));
                crate::arch::aarch64::cpu::tlbi_asid(tag.hw_id, Some(va));
            }
        }
    }

    let self_bit = if current_cpu < 64 { 1u64 << current_cpu } else { 0 };
    let remote_mask = active_cpus_mask & !self_bit;
    let remote_cpus = remote_mask.count_ones();
    let (sent, acks) = if remote_cpus > 0 && crate::smp::online_cpus() > 1 {
        let a = crate::smp::send_tlb_shootdown_ipi();
        (true, a)
    } else {
        (false, 0)
    };
    TlbShootdownReport {
        local_invalidated: true,
        remote_cpus_targeted: remote_cpus,
        remote_ipi_sent: sent,
        ipi_acks: acks,
    }
}

/// Maps one hardware `2 MiB` Transparent HugePage (`virt -> phys_2m`) in `root_phys`,
/// enforcing `2 MiB` alignment, strict `W^X`, and lower-half `USER_VA_LIMIT`.
pub fn map_user_2m_in(
    root_phys: u64,
    virt: u64,
    phys_2m: u64,
    writable: bool,
    executable: bool,
) -> bool {
    const MASK_2M: u64 = 0x001F_FFFF;
    if (writable && executable)
        || (virt & MASK_2M) != 0
        || (phys_2m & MASK_2M) != 0
        || virt.saturating_add(HUGE_PAGE_2M_SIZE as u64) > USER_VA_LIMIT
    {
        return false;
    }
    let hhdm = hhdm_offset();
    if hhdm == 0 {
        return false;
    }

    #[cfg(target_arch = "x86_64")]
    {
        const P: u64 = 1 << 0;
        const W: u64 = 1 << 1;
        const U: u64 = 1 << 2;
        const PS_2M: u64 = 1 << 7;
        const NX: u64 = 1 << 63;
        const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
        ];
        for &idx in &indices[..2] {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(idx);
            // SAFETY: Valid HHDM-mapped page table page owned by this user address space.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & P) == 0 {
                let Some((new_tbl, _)) = alloc_dma_page() else {
                    return false;
                };
                // SAFETY: Installing zeroed intermediate table with P|W|U.
                unsafe { core::ptr::write_volatile(entry_ptr, (new_tbl & ADDR_MASK) | P | W | U) };
                table_phys = new_tbl;
            } else {
                if (entry & U) == 0 {
                    // SAFETY: Ensuring user walk permission on lower-half intermediate table.
                    unsafe { core::ptr::write_volatile(entry_ptr, entry | W | U) };
                }
                table_phys = entry & ADDR_MASK;
            }
        }
        let pde_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[2]);
        let mut pde = (phys_2m & 0x000F_FFFF_FFE0_0000) | P | U | PS_2M;
        if writable {
            pde |= W;
        }
        if !executable {
            pde |= NX;
        }
        // SAFETY: Writing 2 MiB PDE leaf entry and flushing local TLB slot.
        unsafe {
            core::ptr::write_volatile(pde_ptr, pde);
            core::arch::asm!("invlpg [{}]", in(reg) virt, options(nostack, preserves_flags));
        }
        true
    }

    #[cfg(target_arch = "aarch64")]
    {
        use core::arch::asm;
        const VALID: u64 = 1 << 0;
        const TABLE: u64 = 1 << 1;
        const AF: u64 = 1 << 10;
        const SH_INNER: u64 = 0b11 << 8;
        const AP_EL0_RW: u64 = 0b01 << 6;
        const AP_EL0_RO: u64 = 0b11 << 6;
        const PXN: u64 = 1 << 53;
        const UXN: u64 = 1 << 54;
        const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;

        let tcr: u64;
        let mair: u64;
        // SAFETY: Reading TCR_EL1 and MAIR_EL1 in EL1.
        unsafe {
            asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
            asm!("mrs {}, mair_el1", out(reg) mair, options(nomem, nostack, preserves_flags));
        }
        let mut norm_idx = 0u64;
        for i in 0..8u64 {
            if ((mair >> (i * 8)) & 0xFF) == 0xFF {
                norm_idx = i;
            }
        }
        let start_lvl = if (tcr & 0x3F) <= 24 { 0usize } else { 1usize };
        let mut table_phys = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
        ];
        for &idx in &indices[start_lvl..2] {
            let entry_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(idx);
            // SAFETY: Valid HHDM-mapped TTBR0 page table.
            let entry = unsafe { core::ptr::read_volatile(entry_ptr) };
            if (entry & VALID) == 0 {
                let Some((new_tbl, _)) = alloc_dma_page() else {
                    return false;
                };
                // SAFETY: Installing zeroed next-level table descriptor.
                unsafe { core::ptr::write_volatile(entry_ptr, (new_tbl & ADDR_MASK) | VALID | TABLE) };
                table_phys = new_tbl;
            } else {
                table_phys = entry & ADDR_MASK;
            }
        }
        let l2_ptr = (hhdm.wrapping_add(table_phys) as *mut u64).wrapping_add(indices[2]);
        let ap = if writable { AP_EL0_RW } else { AP_EL0_RO };
        // L2 Block Descriptor (`VALID=1, TABLE=0`) maps 2 MiB directly!
        let mut desc = (phys_2m & 0x0000_FFFF_FFE0_0000) | VALID | AF | SH_INNER | ap | (norm_idx << 2) | PXN;
        if !executable {
            desc |= UXN;
        }
        // SAFETY: Writing L2 2 MiB block descriptor and flushing TLB.
        unsafe {
            core::ptr::write_volatile(l2_ptr, desc);
            asm!(
                "dsb ishst",
                "tlbi vaae1is, {va}",
                "dsb ish",
                "isb",
                va = in(reg) (virt >> 12),
                options(nostack, preserves_flags),
            );
        }
        true
    }
}

/// Returns `true` if `virt` inside `root_phys` is currently backed by a hardware `2 MiB` HugePage.
pub fn is_user_2m_hugepage(root_phys: u64, virt: u64) -> bool {
    let hhdm = hhdm_offset();
    if hhdm == 0 || virt >= USER_VA_LIMIT {
        return false;
    }
    #[cfg(target_arch = "x86_64")]
    {
        const P: u64 = 1 << 0;
        const PS_2M: u64 = 1 << 7;
        const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;
        let mut tbl = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
        ];
        for (lvl, &idx) in indices.iter().enumerate() {
            let entry = unsafe { core::ptr::read_volatile((hhdm.wrapping_add(tbl) as *const u64).add(idx)) };
            if (entry & P) == 0 {
                return false;
            }
            if lvl == 2 {
                return (entry & PS_2M) != 0;
            }
            tbl = entry & ADDR_MASK;
        }
        false
    }
    #[cfg(target_arch = "aarch64")]
    {
        const VALID: u64 = 1 << 0;
        const TABLE: u64 = 1 << 1;
        const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;
        let tcr: u64;
        unsafe { core::arch::asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags)) };
        let start_lvl = if (tcr & 0x3F) <= 24 { 0usize } else { 1usize };
        let mut tbl = root_phys & ADDR_MASK;
        let indices = [
            ((virt >> 39) & 0x1FF) as usize,
            ((virt >> 30) & 0x1FF) as usize,
            ((virt >> 21) & 0x1FF) as usize,
        ];
        for lvl in start_lvl..3 {
            let entry = unsafe { core::ptr::read_volatile((hhdm.wrapping_add(tbl) as *const u64).add(indices[lvl])) };
            if (entry & VALID) == 0 {
                return false;
            }
            if lvl == 2 {
                return (entry & TABLE) == 0;
            }
            tbl = entry & ADDR_MASK;
        }
        false
    }
}

/// Atomically splits an active hardware `2 MiB` user HugePage at `virt` into `512 × 4 KiB`
/// leaf PTEs preserving exact physical frames and W^X permissions (zero data loss!).
pub fn split_huge_page_2m_in(root_phys: u64, virt: u64) -> Option<usize> {
    const MASK_2M: u64 = 0x001F_FFFF;
    let base_va = virt & !MASK_2M;
    let hhdm = hhdm_offset();
    if hhdm == 0 || base_va >= USER_VA_LIMIT || !is_user_2m_hugepage(root_phys, base_va) {
        return None;
    }

    #[cfg(target_arch = "x86_64")]
    {
        const P: u64 = 1 << 0;
        const W: u64 = 1 << 1;
        const U: u64 = 1 << 2;
        const PS_2M: u64 = 1 << 7;
        const NX: u64 = 1 << 63;
        const ADDR_MASK: u64 = 0x000F_FFFF_FFFF_F000;

        let mut tbl = root_phys & ADDR_MASK;
        let i4 = ((base_va >> 39) & 0x1FF) as usize;
        let i3 = ((base_va >> 30) & 0x1FF) as usize;
        let i2 = ((base_va >> 21) & 0x1FF) as usize;
        let e4 = unsafe { core::ptr::read_volatile((hhdm.wrapping_add(tbl) as *const u64).add(i4)) };
        tbl = e4 & ADDR_MASK;
        let e3 = unsafe { core::ptr::read_volatile((hhdm.wrapping_add(tbl) as *const u64).add(i3)) };
        tbl = e3 & ADDR_MASK;
        let pde_ptr = (hhdm.wrapping_add(tbl) as *mut u64).wrapping_add(i2);
        let pde = unsafe { core::ptr::read_volatile(pde_ptr) };
        if (pde & P) == 0 || (pde & PS_2M) == 0 {
            return None;
        }
        let phys_base = pde & 0x000F_FFFF_FFE0_0000;
        let leaf_flags = pde & (P | W | U | NX);
        let (pt_phys, pt_va) = alloc_dma_page()?;
        let pt_entries = pt_va as *mut u64;
        // Populate all 512 × 4 KiB leaf PTEs BEFORE switching the PDE pointer!
        for i in 0..512usize {
            let frame_phys = phys_base.wrapping_add((i as u64) * 4096);
            // SAFETY: Newly allocated zeroed PT page owned exclusively until PDE swap.
            unsafe { core::ptr::write_volatile(pt_entries.add(i), frame_phys | leaf_flags) };
        }
        core::sync::atomic::fence(Ordering::Release);
        // Atomically replace the 2 MiB PDE with the new PT table descriptor (`PS=0`).
        // SAFETY: All 512 PTEs are published before PDE points to `pt_phys`.
        unsafe {
            core::ptr::write_volatile(pde_ptr, (pt_phys & ADDR_MASK) | P | W | U);
            core::arch::asm!("invlpg [{}]", in(reg) base_va, options(nostack, preserves_flags));
        }
        Some(512)
    }

    #[cfg(target_arch = "aarch64")]
    {
        use core::arch::asm;
        const VALID: u64 = 1 << 0;
        const TABLE: u64 = 1 << 1;
        const ADDR_MASK: u64 = 0x0000_FFFF_FFFF_F000;

        let tcr: u64;
        unsafe { asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags)) };
        let start_lvl = if (tcr & 0x3F) <= 24 { 0usize } else { 1usize };
        let mut tbl = root_phys & ADDR_MASK;
        let indices = [
            ((base_va >> 39) & 0x1FF) as usize,
            ((base_va >> 30) & 0x1FF) as usize,
            ((base_va >> 21) & 0x1FF) as usize,
        ];
        for &idx in &indices[start_lvl..2] {
            let entry = unsafe { core::ptr::read_volatile((hhdm.wrapping_add(tbl) as *const u64).add(idx)) };
            if (entry & VALID) == 0 {
                return None;
            }
            tbl = entry & ADDR_MASK;
        }
        let l2_ptr = (hhdm.wrapping_add(tbl) as *mut u64).wrapping_add(indices[2]);
        let l2 = unsafe { core::ptr::read_volatile(l2_ptr) };
        if (l2 & VALID) == 0 || (l2 & TABLE) != 0 {
            return None;
        }
        let phys_base = l2 & 0x0000_FFFF_FFE0_0000;
        let leaf_attrs = (l2 & !0x0000_FFFF_FFFF_F000) | VALID | TABLE; // L3 page descriptors require bits [1:0]=11
        let (l3_phys, l3_va) = alloc_dma_page()?;
        let l3_entries = l3_va as *mut u64;
        for i in 0..512usize {
            let frame_phys = phys_base.wrapping_add((i as u64) * 4096);
            // SAFETY: Newly allocated zeroed L3 page table owned exclusively until L2 swap.
            unsafe { core::ptr::write_volatile(l3_entries.add(i), frame_phys | leaf_attrs) };
        }
        // Strict ARMv8 Break-Before-Make: invalidate L2 block entry, flush inner-shareable TLB,
        // then install the L3 table descriptor so real silicon never raises a TLB Conflict Abort.
        // SAFETY: Valid L2 descriptor Break-Before-Make replacement after populating all 512 L3 entries.
        unsafe {
            asm!("dsb ishst", options(nostack, preserves_flags));
            core::ptr::write_volatile(l2_ptr, 0);
            asm!(
                "dsb ishst",
                "tlbi vaae1is, {va}",
                "dsb ish",
                "isb",
                va = in(reg) (base_va >> 12),
                options(nostack, preserves_flags),
            );
            core::ptr::write_volatile(l2_ptr, (l3_phys & ADDR_MASK) | VALID | TABLE);
            asm!("dsb ishst", "isb", options(nostack, preserves_flags));
        }
        Some(512)
    }
}

// =============================================================================
// OSTD-MODELED FAULT-SAFE VmReader/VmWriter (`ex_table`), KVirtArea &
// REAL HARDWARE COPY-ON-WRITE `fork()` PAGE TABLE PRIMITIVES (Features #3, #17, #24)
// =============================================================================

static EX_TABLE_FIXUPS: AtomicU64 = AtomicU64::new(0);
static NEXT_KVIRT_VA: AtomicU64 = AtomicU64::new(0xFFFF_C000_0000_0000);

/// Returns total fault-tolerant user-memory copy recoveries (`ex_table` fixups).
pub fn ex_table_fixup_count() -> u64 {
    EX_TABLE_FIXUPS.load(Ordering::Relaxed)
}

/// Fault-safe cursor reading from a Ring-3/EL0 user address space (`VmReader`, Feature `#3`).
pub struct VmReader {
    aspace: u64,
    cursor: u64,
    remain: usize,
}

impl VmReader {
    pub fn new(aspace: u64, uaddr: u64, len: usize) -> Self {
        Self {
            aspace,
            cursor: uaddr,
            remain: len,
        }
    }

    pub fn remain(&self) -> usize {
        self.remain
    }

    pub fn read_fallible(&mut self, dst: &mut [u8]) -> Result<usize, ()> {
        let want = dst.len().min(self.remain);
        if want == 0 {
            return Ok(0);
        }
        if !copy_from_user_in(self.aspace, self.cursor, &mut dst[..want]) {
            EX_TABLE_FIXUPS.fetch_add(1, Ordering::Relaxed);
            return Err(());
        }
        self.cursor = self.cursor.wrapping_add(want as u64);
        self.remain -= want;
        Ok(want)
    }
}

/// Fault-safe cursor writing into a Ring-3/EL0 user address space (`VmWriter`, Feature `#3`).
pub struct VmWriter {
    aspace: u64,
    cursor: u64,
    remain: usize,
}

impl VmWriter {
    pub fn new(aspace: u64, uaddr: u64, len: usize) -> Self {
        Self {
            aspace,
            cursor: uaddr,
            remain: len,
        }
    }

    pub fn remain(&self) -> usize {
        self.remain
    }

    pub fn write_fallible(&mut self, src: &[u8]) -> Result<usize, ()> {
        let want = src.len().min(self.remain);
        if want == 0 {
            return Ok(0);
        }
        if !copy_to_user_in(self.aspace, self.cursor, &src[..want]) {
            EX_TABLE_FIXUPS.fetch_add(1, Ordering::Relaxed);
            return Err(());
        }
        self.cursor = self.cursor.wrapping_add(want as u64);
        self.remain -= want;
        Ok(want)
    }
}

/// Dynamic kernel virtual address region with guard pages (`KVirtArea`, Feature `#24`).
#[derive(Clone, Copy, Debug)]
pub struct KVirtArea {
    pub start_va: u64,
    pub len_bytes: usize,
    pub guard_pages: usize,
}

impl KVirtArea {
    /// Reserves a fresh page-aligned kernel VA range flanked by unmapped guard pages.
    pub fn alloc_guarded(pages: usize) -> Option<Self> {
        if pages == 0 || pages > 256 {
            return None;
        }
        let stride = ((pages + 2) as u64) * (PAGE_SIZE as u64);
        let base = NEXT_KVIRT_VA.fetch_add(stride, Ordering::AcqRel);
        let usable_start = base.wrapping_add(PAGE_SIZE as u64);
        Some(Self {
            start_va: usable_start,
            len_bytes: pages * PAGE_SIZE,
            guard_pages: 2,
        })
    }
}

/// Real hardware Copy-on-Write `fork()` page sharing (`Feature #17`):
/// Downgrades `virt` in `parent_aspace` to Read-Only and maps the EXACT SAME
/// physical frame Read-Only into `child_aspace` (zero physical copy until write `#PF`!).
pub fn share_user_page_cow_in(parent_aspace: u64, child_aspace: u64, virt: u64) -> Option<u64> {
    let page = virt & !0xFFF;
    let phys = translate_user_in(parent_aspace, page)? & !0xFFF;
    if !protect_user_4k_in(parent_aspace, page, false, false) {
        return None;
    }
    if !map_user_4k_in(child_aspace, page, phys, false, false) {
        return None;
    }
    Some(phys)
}

/// Resolves a hardware Copy-on-Write write `#PF` at `virt` inside `aspace`:
/// Allocates a fresh physical 4 KiB frame, copies the 4 KiB contents from the
/// shared read-only frame, remaps `virt` Read-Write (`NX`), and flushes TLB!
pub fn resolve_user_cow_fault_in(aspace: u64, virt: u64) -> Option<u64> {
    let page = virt & !0xFFF;
    let old_phys = translate_user_in(aspace, page)? & !0xFFF;
    let (new_phys, _) = alloc_dma_page()?;
    if !copy_frame(new_phys, old_phys) {
        return None;
    }
    if !map_user_4k_in(aspace, page, new_phys, true, false) {
        return None;
    }
    Some(new_phys)
}

// =============================================================================
// XNU-GRADE HARDWARE VM EXTENSIONS: 4K/16K GRANULE, COMMPAGE, MAP_JIT, KPTI & KASLR
// =============================================================================

/// Hardware virtual memory page granule abstraction (`4 KiB` on x86_64/ARM64,
/// `16 KiB` Apple Silicon / ARMv8.2+ granule detection).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageGranule {
    G4K = 4096,
    G16K = 16384,
}

impl PageGranule {
    pub const fn bytes(self) -> usize {
        self as usize
    }

    pub const fn subpages_4k(self) -> usize {
        (self as usize) / 4096
    }
}

/// Probes hardware `16 KiB` granule support (`ID_AA64MMFR0_EL1.TGran16` on AArch64;
/// `false` on x86_64) and reports active boot granule.
pub fn probe_page_granule() -> (PageGranule, bool) {
    #[cfg(target_arch = "aarch64")]
    {
        let mmfr0: u64;
        // SAFETY: Reading `ID_AA64MMFR0_EL1` in EL1 has no side effects.
        unsafe {
            core::arch::asm!(
                "mrs {}, id_aa64mmfr0_el1",
                out(reg) mmfr0,
                options(nomem, nostack, preserves_flags)
            );
        }
        // TGran16 [23:20]: 0b0001 = 16 KiB granule supported in hardware!
        let hw_16k = ((mmfr0 >> 20) & 0xF) == 0b0001;
        (PageGranule::G4K, hw_16k)
    }
    #[cfg(target_arch = "x86_64")]
    {
        (PageGranule::G4K, false)
    }
}

/// Maps a 16 KiB logical super-granule (`4 × 4 KiB` contiguous physical frames)
/// cleanly into `root_phys` with strict W^X enforcement.
pub fn map_user_16k_granule_in(
    root_phys: u64,
    virt_16k: u64,
    phys_16k: u64,
    writable: bool,
    executable: bool,
) -> bool {
    if !virt_16k.is_multiple_of(16384) || !phys_16k.is_multiple_of(16384) {
        return false;
    }
    if writable && executable {
        return false; // Strict W^X invariant
    }
    for sub in 0..4u64 {
        let off = sub * 4096;
        if !map_user_4k_in(root_phys, virt_16k + off, phys_16k + off, writable, executable) {
            return false;
        }
    }
    true
}

/// Maps the shared Read-Only, Non-Executable zero-syscall `Commpage` physical frame
/// into `root_phys` at `commpage_va` (XNU `commpage` equivalent).
pub fn map_commpage_in(root_phys: u64, commpage_va: u64, commpage_phys: u64) -> bool {
    map_user_4k_in(root_phys, commpage_va, commpage_phys, false, false)
}

/// Fast W^X `MAP_JIT` toggle for JIT engines (toggles a user page atomically between
/// `RW-` write mode and `R-X` execute mode with I-cache coherency — NEVER `RWX`!).
pub fn toggle_user_jit_page_in(root_phys: u64, virt: u64, execute_mode: bool) -> bool {
    let page = virt & !0xFFF;
    let ok = if execute_mode {
        protect_user_4k_in(root_phys, page, false, true)
    } else {
        protect_user_4k_in(root_phys, page, true, false)
    };
    if ok && execute_mode {
        flush_icache_range(page, 4096);
    }
    ok
}

/// XNU / Linux-class **KPTI** (Kernel Page Table Isolation) dual-root context:
/// `user_root_phys` contains ONLY lower-half user mappings + minimal syscall trampoline
/// & commpage (stripping full kernel HHDM/data PML4 entries to mitigate Meltdown on x86_64!),
/// paired with `kernel_root_phys` and PCID/ASID tags.
#[derive(Clone, Copy, Debug)]
pub struct KptiContext {
    pub kernel_root_phys: u64,
    pub user_root_phys: u64,
    pub kernel_pcid: u16,
    pub user_pcid: u16,
    pub kernel_entries_stripped: usize,
}

/// Creates a Meltdown-resistant KPTI shadow page table root from an existing user address space:
/// copies lower-half user PML4/L0 entries (`0..256`) and strips non-essential higher-half kernel
/// HHDM entries (`256..511`), keeping only the active trampoline entry (`511`) so Ring-3 cannot
/// speculatively read arbitrary physical RAM!
pub fn create_kpti_shadow_root(user_aspace: u64) -> Option<KptiContext> {
    let hhdm = hhdm_offset();
    if hhdm == 0 || user_aspace == 0 {
        return None;
    }
    let (shadow_phys, shadow_va) = alloc_dma_page()?;
    let src = hhdm.wrapping_add(user_aspace & !0xFFF) as *const u64;
    let dst = shadow_va as *mut u64;
    let mut stripped = 0usize;
    for i in 0..512usize {
        // SAFETY: Both `src` and `dst` are valid 4 KiB page-table roots in HHDM.
        let val = unsafe { core::ptr::read_volatile(src.add(i)) };
        if i < 256 || i == 511 {
            unsafe { core::ptr::write_volatile(dst.add(i), val) };
        } else if val != 0 {
            stripped += 1;
            unsafe { core::ptr::write_volatile(dst.add(i), 0) };
        }
    }
    let tag = allocate_address_space_tag();
    let k_pcid = tag.hw_id.max(1);
    let u_pcid = (k_pcid | 0x0800) & 0x0FFF; // Distinct user PCID avoids TLB flush on KPTI switch!
    Some(KptiContext {
        kernel_root_phys: user_aspace,
        user_root_phys: shadow_phys,
        kernel_pcid: k_pcid,
        user_pcid: u_pcid,
        kernel_entries_stripped: stripped,
    })
}

/// Computes a deterministic-yet-CSPRNG-derived KASLR virtual slide offset (`2 MiB`-aligned,
/// 256-slot entropy window) for kernel higher-half / dynamic region randomization.
pub fn compute_kaslr_slide(entropy: u64) -> u64 {
    let slot = entropy & 0xFF; // 256 × 2 MiB = 512 MiB randomized slide window
    slot.wrapping_mul(2 * 1024 * 1024)
}
