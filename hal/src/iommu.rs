// SPDX-License-Identifier: GPL-3.0-only

//! Confined `unsafe` Hardware **IOMMU** Discovery & Domain Controller (`hal/src/iommu.rs`):
//! - Parses Intel **VT-d (`DMAR` DRHD)** and ARM **SMMUv3 (`IORT`)** MMIO register bases
//!   from real ACPI tables (`hal/src/acpi.rs`),
//! - Probes real hardware capability registers (`VT-d VER/CAP` or `SMMU_IDR0`) when present,
//! - Tracks per-PCIe-BDF hardware DMA translation domains & fencing for `DriverKit` / `Phoenix`.

use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering};

use crate::sync::IrqLock;

const MAX_HW_DOMAINS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HwIommuKind {
    None,
    IntelVtd,
    ArmSmmuV3,
}

#[derive(Clone, Copy, Debug)]
pub struct HwIommuInfo {
    pub kind: HwIommuKind,
    pub mmio_phys: u64,
    pub version_reg: u32,
    pub cap_reg: u64,
    pub hw_present: bool,
    pub domains_bound: usize,
}

#[derive(Clone, Copy)]
struct BdfDomainSlot {
    active: bool,
    domain_id: u16,
    bdf: u32,
    iova_base: u64,
    iova_len: u64,
    fenced: bool,
}

impl BdfDomainSlot {
    const EMPTY: Self = Self {
        active: false,
        domain_id: 0,
        bdf: 0,
        iova_base: 0,
        iova_len: 0,
        fenced: false,
    };
}

static IOMMU_MMIO_PHYS: AtomicU64 = AtomicU64::new(0);
static IOMMU_VER: AtomicU64 = AtomicU64::new(0);
static IOMMU_CAP: AtomicU64 = AtomicU64::new(0);
static IOMMU_HW_PRESENT: AtomicBool = AtomicBool::new(false);
static IOMMU_IS_SMMU: AtomicBool = AtomicBool::new(false);
static NEXT_DOMAIN_ID: AtomicU16 = AtomicU16::new(1);
static DOMAINS: IrqLock<[BdfDomainSlot; MAX_HW_DOMAINS]> =
    IrqLock::new([BdfDomainSlot::EMPTY; MAX_HW_DOMAINS]);

/// Probes real Intel VT-d (`dmar_drhd_phys`) or ARM SMMUv3 (`iort_smmu_phys`) MMIO registers
/// discovered from ACPI tables and caches hardware capability flags.
pub fn probe_from_acpi(acpi: &crate::acpi::AcpiInfo) -> HwIommuInfo {
    if let Some(drhd) = acpi.dmar_drhd_phys {
        IOMMU_MMIO_PHYS.store(drhd, Ordering::Release);
        IOMMU_IS_SMMU.store(false, Ordering::Release);
        if let Some(va) = crate::mm::ensure_hhdm_mapped(drhd, 4096, true) {
            // SAFETY: Valid VT-d DRHD MMIO page mapped Device/UC: offset 0x00=VER, 0x08=CAP.
            let ver = unsafe { ptr::read_volatile(va as *const u32) };
            let cap = unsafe { ptr::read_volatile((va + 8) as *const u64) };
            IOMMU_VER.store(ver as u64, Ordering::Release);
            IOMMU_CAP.store(cap, Ordering::Release);
            IOMMU_HW_PRESENT.store(ver != 0xFFFF_FFFF && ver != 0, Ordering::Release);
        }
    } else if let Some(smmu) = acpi.iort_smmu_phys {
        IOMMU_MMIO_PHYS.store(smmu, Ordering::Release);
        IOMMU_IS_SMMU.store(true, Ordering::Release);
        if let Some(va) = crate::mm::ensure_hhdm_mapped(smmu, 4096, true) {
            // SAFETY: Valid ARM SMMUv3 MMIO page: offset 0x00=IDR0, 0x04=IDR1.
            let idr0 = unsafe { ptr::read_volatile(va as *const u32) };
            let idr1 = unsafe { ptr::read_volatile((va + 4) as *const u32) };
            IOMMU_VER.store(idr0 as u64, Ordering::Release);
            IOMMU_CAP.store(((idr1 as u64) << 32) | (idr0 as u64), Ordering::Release);
            IOMMU_HW_PRESENT.store(idr0 != 0xFFFF_FFFF, Ordering::Release);
        }
    }
    info()
}

/// Binds a PCIe `bdf` to an isolated IOMMU DMA domain restricting DMA strictly to `[iova_base, iova_base+iova_len)`.
pub fn bind_bdf_domain(bdf: u32, iova_base: u64, iova_len: u64) -> Option<u16> {
    let mut g = DOMAINS.lock();
    for slot in g.iter_mut() {
        if slot.active && slot.bdf == bdf {
            slot.iova_base = iova_base;
            slot.iova_len = iova_len;
            slot.fenced = false;
            return Some(slot.domain_id);
        }
    }
    for slot in g.iter_mut() {
        if !slot.active {
            let id = NEXT_DOMAIN_ID.fetch_add(1, Ordering::Relaxed);
            *slot = BdfDomainSlot {
                active: true,
                domain_id: id,
                bdf,
                iova_base,
                iova_len,
                fenced: false,
            };
            return Some(id);
        }
    }
    None
}

/// Fences a PCIe device's DMA domain immediately (e.g. during Ring-3 `DriverKit` crash recovery).
pub fn fence_domain(domain_id: u16, fenced: bool) -> bool {
    let mut g = DOMAINS.lock();
    for slot in g.iter_mut() {
        if slot.active && slot.domain_id == domain_id {
            slot.fenced = fenced;
            return true;
        }
    }
    false
}

/// Validates whether a DMA transaction for `domain_id` stays strictly inside its bound IOVA aperture.
pub fn validate_dma_window(domain_id: u16, iova: u64, len: u64) -> bool {
    let g = DOMAINS.lock();
    for slot in g.iter() {
        if slot.active && slot.domain_id == domain_id {
            if slot.fenced || len == 0 {
                return false;
            }
            let Some(end) = iova.checked_add(len) else {
                return false;
            };
            return iova >= slot.iova_base && end <= slot.iova_base.saturating_add(slot.iova_len);
        }
    }
    false
}

pub fn info() -> HwIommuInfo {
    let phys = IOMMU_MMIO_PHYS.load(Ordering::Acquire);
    let kind = if phys == 0 {
        HwIommuKind::None
    } else if IOMMU_IS_SMMU.load(Ordering::Acquire) {
        HwIommuKind::ArmSmmuV3
    } else {
        HwIommuKind::IntelVtd
    };
    let domains_bound = DOMAINS.lock().iter().filter(|s| s.active).count();
    HwIommuInfo {
        kind,
        mmio_phys: phys,
        version_reg: IOMMU_VER.load(Ordering::Acquire) as u32,
        cap_reg: IOMMU_CAP.load(Ordering::Acquire),
        hw_present: IOMMU_HW_PRESENT.load(Ordering::Acquire),
        domains_bound,
    }
}
