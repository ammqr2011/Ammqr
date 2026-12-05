// SPDX-License-Identifier: GPL-3.0-only

//! Mach-inspired `VmObject`, `AddressSpace`, ASLR, Demand Paging & Copy-on-Write (CoW).

pub const MAX_VM_REGIONS: usize = 32;
pub const MAX_MAPPED_PAGES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmObjectKind {
    Anonymous,
    FileBacked,
    Shared,
    Device,
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VmProt(pub u16);

impl VmProt {
    pub const READ: Self = Self(1 << 0);
    pub const WRITE: Self = Self(1 << 1);
    pub const EXEC: Self = Self(1 << 2);
    pub const USER: Self = Self(1 << 3);
    pub const COW: Self = Self(1 << 4);
    pub const PURGEABLE: Self = Self(1 << 5);
    pub const PINNED: Self = Self(1 << 6);

    #[inline]
    pub const fn has(self, flag: Self) -> bool {
        (self.0 & flag.0) == flag.0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Enforces W^X invariant: writable and executable simultaneously is forbidden.
    #[inline]
    pub const fn is_wx_valid(self) -> bool {
        !(self.has(Self::WRITE) && self.has(Self::EXEC))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct VmRegion {
    pub start: u64,
    pub len: u64,
    pub prot: VmProt,
    pub kind: VmObjectKind,
    pub active: bool,
}

impl VmRegion {
    const EMPTY: Self = Self {
        start: 0,
        len: 0,
        prot: VmProt(0),
        kind: VmObjectKind::Anonymous,
        active: false,
    };

    #[inline]
    pub fn contains(&self, addr: u64) -> bool {
        self.active && addr >= self.start && addr < self.start.saturating_add(self.len)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PageSlot {
    pub virt: u64,
    pub phys: u64,
    pub refcount: u16,
    pub cow: bool,
    pub writable: bool,
    pub active: bool,
}

impl PageSlot {
    const EMPTY: Self = Self {
        virt: 0,
        phys: 0,
        refcount: 0,
        cow: false,
        writable: false,
        active: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultResolution {
    DemandMapped { phys: u64 },
    CowCopied { old_phys: u64, new_phys: u64 },
    CowPromotedInPlace { phys: u64 },
    AccessViolation,
    OutOfMemory,
}

/// Process Virtual Address Space with W^X enforcement, ASLR, Demand Paging & CoW.
pub struct AddressSpace {
    pub pid: u32,
    regions: [VmRegion; MAX_VM_REGIONS],
    pages: [PageSlot; MAX_MAPPED_PAGES],
    demand_faults: u64,
    cow_faults: u64,
}

impl AddressSpace {
    pub const fn new(pid: u32) -> Self {
        Self {
            pid,
            regions: [VmRegion::EMPTY; MAX_VM_REGIONS],
            pages: [PageSlot::EMPTY; MAX_MAPPED_PAGES],
            demand_faults: 0,
            cow_faults: 0,
        }
    }

    /// Computes a page-aligned ASLR base inside user space (`0x0000_1000_0000..0x0000_6FFF_0000`).
    pub fn aslr_base(entropy: u64, base_hint: u64) -> u64 {
        let slide_pages = entropy & 0x0003_FFFF; // up to 1 GiB slide (256K 4K pages)
        (base_hint & !0xFFF).wrapping_add(slide_pages << 12)
    }

    pub fn map_region(&mut self, start: u64, len: u64, prot: VmProt, kind: VmObjectKind) -> bool {
        if len == 0 || (start & 0xFFF) != 0 || (len & 0xFFF) != 0 || !prot.is_wx_valid() {
            return false;
        }
        let end = start.saturating_add(len);
        for r in &self.regions {
            if r.active && start < r.start.saturating_add(r.len) && end > r.start {
                return false; // Overlap rejected
            }
        }
        let Some(slot) = self.regions.iter_mut().find(|r| !r.active) else {
            return false;
        };
        *slot = VmRegion {
            start,
            len,
            prot,
            kind,
            active: true,
        };
        true
    }

    /// Marks an existing resident page as shared Copy-on-Write (`refcount = refs`).
    pub fn share_cow_page(&mut self, virt: u64, phys: u64, refs: u16) -> bool {
        let v = virt & !0xFFF;
        for p in &mut self.pages {
            if p.active && p.virt == v {
                p.phys = phys;
                p.refcount = refs.max(1);
                p.cow = true;
                p.writable = false;
                return true;
            }
        }
        let Some(slot) = self.pages.iter_mut().find(|p| !p.active) else {
            return false;
        };
        *slot = PageSlot {
            virt: v,
            phys,
            refcount: refs.max(1),
            cow: true,
            writable: false,
            active: true,
        };
        true
    }

    /// Handles a page fault at `fault_addr`: resolves Demand Paging or CoW split.
    pub fn handle_fault<F: FnMut() -> Option<u64>>(
        &mut self,
        fault_addr: u64,
        is_write: bool,
        mut alloc_frame: F,
    ) -> FaultResolution {
        let Some(region) = self.regions.iter().find(|r| r.contains(fault_addr)).copied() else {
            return FaultResolution::AccessViolation;
        };
        if is_write && !region.prot.has(VmProt::WRITE) && !region.prot.has(VmProt::COW) {
            return FaultResolution::AccessViolation;
        }

        let page_va = fault_addr & !0xFFF;
        if let Some(p) = self.pages.iter_mut().find(|p| p.active && p.virt == page_va) {
            if is_write && p.cow {
                self.cow_faults += 1;
                if p.refcount <= 1 {
                    p.cow = false;
                    p.writable = true;
                    return FaultResolution::CowPromotedInPlace { phys: p.phys };
                }
                let Some(new_phys) = alloc_frame() else {
                    return FaultResolution::OutOfMemory;
                };
                let old_phys = p.phys;
                p.phys = new_phys;
                p.refcount = 1;
                p.cow = false;
                p.writable = true;
                return FaultResolution::CowCopied { old_phys, new_phys };
            }
            return FaultResolution::AccessViolation;
        }

        // Demand paging: allocate physical frame on first access!
        let Some(phys) = alloc_frame() else {
            return FaultResolution::OutOfMemory;
        };
        let Some(slot) = self.pages.iter_mut().find(|p| !p.active) else {
            return FaultResolution::OutOfMemory;
        };
        *slot = PageSlot {
            virt: page_va,
            phys,
            refcount: 1,
            cow: false,
            writable: region.prot.has(VmProt::WRITE),
            active: true,
        };
        self.demand_faults += 1;
        FaultResolution::DemandMapped { phys }
    }

    pub fn fault_stats(&self) -> (u64, u64) {
        (self.demand_faults, self.cow_faults)
    }

    pub fn lookup_phys(&self, virt: u64) -> Option<u64> {
        let page_va = virt & !0xFFF;
        self.pages
            .iter()
            .find(|p| p.active && p.virt == page_va)
            .map(|p| p.phys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wx_demand_paging_and_cow_split_work() {
        let mut space = AddressSpace::new(1);
        // W^X violation MUST be rejected
        assert!(!space.map_region(
            0x10000,
            0x2000,
            VmProt::READ.union(VmProt::WRITE).union(VmProt::EXEC),
            VmObjectKind::Anonymous,
        ));
        assert!(space.map_region(
            0x10000,
            0x4000,
            VmProt::READ.union(VmProt::WRITE).union(VmProt::USER),
            VmObjectKind::Anonymous,
        ));

        let mut next_phys = 0x100_0000u64;
        let mut alloc = || {
            let p = next_phys;
            next_phys += 0x1000;
            Some(p)
        };

        // 1. Demand fault maps fresh frame
        assert_eq!(
            space.handle_fault(0x10040, true, &mut alloc),
            FaultResolution::DemandMapped { phys: 0x100_0000 }
        );

        // 2. Mark page CoW with refcount=2 -> write triggers CoW copy
        assert!(space.share_cow_page(0x10000, 0x100_0000, 2));
        assert_eq!(
            space.handle_fault(0x10040, true, &mut alloc),
            FaultResolution::CowCopied {
                old_phys: 0x100_0000,
                new_phys: 0x100_1000
            }
        );

        // 3. Mark page CoW with refcount=1 -> promotes in-place without allocating!
        assert!(space.share_cow_page(0x11000, 0x200_0000, 1));
        assert_eq!(
            space.handle_fault(0x11000, true, &mut alloc),
            FaultResolution::CowPromotedInPlace { phys: 0x200_0000 }
        );
    }
}
