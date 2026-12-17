// SPDX-License-Identifier: GPL-3.0-only

//! Real ACPI RSDP -> RSDT/XSDT -> MADT / FADT / MCFG hardware discovery
//! (primarily `x86_64`, also works on ACPI-capable `ARM64` UEFI platforms).

use core::ptr;
use core::sync::atomic::{AtomicU8, AtomicU16, Ordering};

static ACPI_PM1A_CNT: AtomicU16 = AtomicU16::new(0);
static ACPI_S5_SLP_TYPA: AtomicU8 = AtomicU8::new(5);

/// Returns `(pm1a_cnt_port, s5_slp_typa)` discovered from ACPI FADT/DSDT `_S5_`.
pub fn s5_poweroff_params() -> (u16, u8) {
    (
        ACPI_PM1A_CNT.load(Ordering::Acquire),
        ACPI_S5_SLP_TYPA.load(Ordering::Acquire),
    )
}

#[derive(Clone, Copy, Debug)]
pub struct AcpiInfo {
    pub valid: bool,
    pub revision: u8,
    pub lapic_phys: u64,
    pub ioapic_phys: u64,
    pub ioapic_gsi_base: u32,
    pub cpu_count: usize,
    pub lapic_ids: [u8; 32],
    pub pm1a_cnt_port: u16,
    pub sci_irq: u16,
    pub dsdt_phys: Option<u64>,
    pub s5_slp_typa: Option<u8>,
    pub mcfg_ecam_base: Option<u64>,
    pub mcfg_bus_end: u8,
    pub irq_overrides: usize,
    pub gicd_phys: Option<u64>,
    pub dmar_drhd_phys: Option<u64>,
    pub iort_smmu_phys: Option<u64>,
}

impl AcpiInfo {
    pub const EMPTY: Self = Self {
        valid: false,
        revision: 0,
        lapic_phys: 0xFEE0_0000,
        ioapic_phys: 0xFEC0_0000,
        ioapic_gsi_base: 0,
        cpu_count: 1,
        lapic_ids: [0; 32],
        pm1a_cnt_port: 0x604,
        sci_irq: 9,
        dsdt_phys: None,
        s5_slp_typa: None,
        mcfg_ecam_base: None,
        mcfg_bus_end: 0,
        irq_overrides: 0,
        gicd_phys: None,
        dmar_drhd_phys: None,
        iort_smmu_phys: None,
    };
}

#[repr(C, packed)]
struct RsdpV2 {
    signature: [u8; 8],
    checksum: u8,
    oem_id: [u8; 6],
    revision: u8,
    rsdt_addr: u32,
    length: u32,
    xsdt_addr: u64,
    ext_checksum: u8,
    reserved: [u8; 3],
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct SdtHeader {
    signature: [u8; 4],
    length: u32,
    revision: u8,
    checksum: u8,
    oem_id: [u8; 6],
    oem_table_id: [u8; 8],
    oem_revision: u32,
    creator_id: u32,
    creator_revision: u32,
}

fn map_acpi_slice(phys: u64, len: usize) -> Option<*const u8> {
    crate::mm::ensure_hhdm_mapped(phys, len, false).map(|va| va as *const u8)
}

fn verify_checksum(ptr: *const u8, len: usize) -> bool {
    if ptr.is_null() || len == 0 || len > 1024 * 1024 {
        return false;
    }
    let mut sum: u8 = 0;
    for i in 0..len {
        // SAFETY: Caller passes validated ACPI table base & length inside HHDM.
        sum = sum.wrapping_add(unsafe { ptr::read_volatile(ptr.add(i)) });
    }
    sum == 0
}

fn parse_madt(base: *const u8, len: usize, out: &mut AcpiInfo) {
    if len < 44 {
        return;
    }
    // SAFETY: MADT header has 36-byte SDT header + 4-byte LAPIC phys + 4-byte flags.
    let lapic = unsafe { ptr::read_unaligned(base.add(36) as *const u32) };
    if lapic != 0 {
        out.lapic_phys = lapic as u64;
    }
    let mut off = 44usize;
    let mut cpus = 0usize;
    let mut ioapic_found = false;
    while off + 2 <= len {
        // SAFETY: `off + 2 <= len` checked above.
        let entry_type = unsafe { ptr::read_volatile(base.add(off)) };
        let entry_len = unsafe { ptr::read_volatile(base.add(off + 1)) } as usize;
        if entry_len < 2 || off + entry_len > len {
            break;
        }
        match entry_type {
            // Processor Local APIC
            0 if entry_len >= 8 => {
                // SAFETY: Entry length >= 8 verified.
                let apic_id = unsafe { ptr::read_volatile(base.add(off + 3)) };
                let flags = unsafe { ptr::read_unaligned(base.add(off + 4) as *const u32) };
                if (flags & 0x3) != 0 && cpus < out.lapic_ids.len() {
                    out.lapic_ids[cpus] = apic_id;
                    cpus += 1;
                }
            }
            // I/O APIC
            1 if entry_len >= 12 => {
                // SAFETY: Entry length >= 12 verified.
                let ioapic_addr = unsafe { ptr::read_unaligned(base.add(off + 4) as *const u32) };
                let gsi_base = unsafe { ptr::read_unaligned(base.add(off + 8) as *const u32) };
                if ioapic_addr != 0 && !ioapic_found {
                    out.ioapic_phys = ioapic_addr as u64;
                    out.ioapic_gsi_base = gsi_base;
                    ioapic_found = true;
                }
            }
            // Interrupt Source Override (ISA -> GSI remapping)
            2 if entry_len >= 10 => {
                out.irq_overrides = out.irq_overrides.saturating_add(1);
            }
            // Local APIC Address Override
            5 if entry_len >= 12 => {
                // SAFETY: Entry length >= 12 verified.
                let addr64 = unsafe { ptr::read_unaligned(base.add(off + 4) as *const u64) };
                if addr64 != 0 {
                    out.lapic_phys = addr64;
                }
            }
            // ARM64 GIC CPU Interface (GICC)
            11 if entry_len >= 40 => {
                // SAFETY: Entry length >= 40 verified.
                let flags = unsafe { ptr::read_unaligned(base.add(off + 12) as *const u32) };
                if (flags & 1) != 0 && cpus < out.lapic_ids.len() {
                    cpus += 1;
                }
            }
            // ARM64 GIC Distributor (GICD)
            12 if entry_len >= 24 => {
                // SAFETY: Entry length >= 24 verified.
                let gicd = unsafe { ptr::read_unaligned(base.add(off + 8) as *const u64) };
                if gicd != 0 {
                    out.gicd_phys = Some(gicd);
                }
            }
            _ => {}
        }
        off += entry_len;
    }
    if cpus > 0 {
        out.cpu_count = cpus;
    }
}

fn parse_fadt(base: *const u8, len: usize, out: &mut AcpiInfo) {
    if len < 76 {
        return;
    }
    // SAFETY: ACPI FADT offsets: DSDT at 40 (u32), SCI_INT at 46 (u16), PM1a_CNT_BLK at 64 (u32), X_DSDT at 140 (u64).
    let dsdt32 = unsafe { ptr::read_unaligned(base.add(40) as *const u32) } as u64;
    let dsdt64 = if len >= 148 {
        unsafe { ptr::read_unaligned(base.add(140) as *const u64) }
    } else {
        0
    };
    let dsdt = if dsdt64 != 0 { dsdt64 } else { dsdt32 };
    if dsdt != 0 {
        out.dsdt_phys = Some(dsdt);
        if let Some(d_hdr_ptr) = map_acpi_slice(dsdt, core::mem::size_of::<SdtHeader>()) {
            let dhdr = unsafe { ptr::read_unaligned(d_hdr_ptr as *const SdtHeader) };
            let dlen = (dhdr.length as usize).min(64 * 1024);
            if &dhdr.signature == b"DSDT" && dlen >= 44 {
                if let Some(dptr) = map_acpi_slice(dsdt, dlen) {
                    // Scan DSDT AML for `_S5_` NameOp/PackageOp to discover real bare-metal S5 SLP_TYPa
                    for i in 36..dlen.saturating_sub(8) {
                        let b0 = unsafe { ptr::read_volatile(dptr.add(i)) };
                        let b1 = unsafe { ptr::read_volatile(dptr.add(i + 1)) };
                        let b2 = unsafe { ptr::read_volatile(dptr.add(i + 2)) };
                        let b3 = unsafe { ptr::read_volatile(dptr.add(i + 3)) };
                        if [b0, b1, b2, b3] == *b"_S5_" && unsafe { ptr::read_volatile(dptr.add(i + 4)) } == 0x12 {
                            let lead = unsafe { ptr::read_volatile(dptr.add(i + 5)) };
                            let extra = (lead >> 6) as usize;
                            let val_pos = i + 5 + 1 + extra + 1;
                            if val_pos + 1 < dlen {
                                let op = unsafe { ptr::read_volatile(dptr.add(val_pos)) };
                                let typa = match op {
                                    0x00 => 0,
                                    0x01 => 1,
                                    0x0A => (unsafe { ptr::read_volatile(dptr.add(val_pos + 1)) }) & 7,
                                    _ => 5,
                                };
                                out.s5_slp_typa = Some(typa);
                                ACPI_S5_SLP_TYPA.store(typa, Ordering::Release);
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
    let sci = unsafe { ptr::read_unaligned(base.add(46) as *const u16) };
    let pm1a = unsafe { ptr::read_unaligned(base.add(64) as *const u32) };
    if sci != 0 {
        out.sci_irq = sci;
    }
    if pm1a != 0 && pm1a < 0x10000 {
        out.pm1a_cnt_port = pm1a as u16;
        ACPI_PM1A_CNT.store(pm1a as u16, Ordering::Release);
    }
}

fn parse_mcfg(base: *const u8, len: usize, out: &mut AcpiInfo) {
    // SDT (36) + reserved (8) = 44; each allocation entry is 16 bytes.
    if len < 60 {
        return;
    }
    // SAFETY: MCFG entry 0 lies at offset 44..60 within validated table length.
    let ecam_base = unsafe { ptr::read_unaligned(base.add(44) as *const u64) };
    let bus_end = unsafe { ptr::read_volatile(base.add(55)) };
    if ecam_base != 0 {
        out.mcfg_ecam_base = Some(ecam_base);
        out.mcfg_bus_end = bus_end;
    }
}

fn parse_dmar(base: *const u8, len: usize, out: &mut AcpiInfo) {
    // DMAR header = 48 bytes, followed by remapping structures (type 0 = DRHD with register base at +8)
    let mut off = 48usize;
    while off + 16 <= len {
        // SAFETY: Bounds `off + 16 <= len` checked above.
        let rtype = unsafe { ptr::read_unaligned(base.add(off) as *const u16) };
        let rlen = unsafe { ptr::read_unaligned(base.add(off + 2) as *const u16) } as usize;
        if rlen < 4 || off + rlen > len {
            break;
        }
        if rtype == 0 && rlen >= 16 {
            let reg_base = unsafe { ptr::read_unaligned(base.add(off + 8) as *const u64) };
            if reg_base != 0 && out.dmar_drhd_phys.is_none() {
                out.dmar_drhd_phys = Some(reg_base);
            }
        }
        off += rlen;
    }
}

fn parse_iort(base: *const u8, len: usize, out: &mut AcpiInfo) {
    if len < 48 {
        return;
    }
    // SAFETY: IORT node offset sits at byte 40..44 within validated table.
    let mut off = unsafe { ptr::read_unaligned(base.add(40) as *const u32) } as usize;
    while off + 16 <= len {
        let ntype = unsafe { ptr::read_volatile(base.add(off)) };
        let nlen = unsafe { ptr::read_unaligned(base.add(off + 1) as *const u16) } as usize;
        if nlen < 4 || off + nlen > len {
            break;
        }
        // IORT Node Type 4 = SMMUv3 (Base Address at offset +16)
        if ntype == 4 && nlen >= 24 {
            let reg_base = unsafe { ptr::read_unaligned(base.add(off + 16) as *const u64) };
            if reg_base != 0 && out.iort_smmu_phys.is_none() {
                out.iort_smmu_phys = Some(reg_base);
            }
        }
        off += nlen;
    }
}

fn inspect_sdt(_hhdm: u64, table_phys: u64, out: &mut AcpiInfo) {
    if table_phys == 0 {
        return;
    }
    let Some(hdr_ptr) = map_acpi_slice(table_phys, core::mem::size_of::<SdtHeader>()) else {
        return;
    };
    // SAFETY: ACPI table header mapped and verified via `ensure_hhdm_mapped`.
    let hdr = unsafe { ptr::read_unaligned(hdr_ptr as *const SdtHeader) };
    let len = hdr.length as usize;
    if len < core::mem::size_of::<SdtHeader>() || len > 256 * 1024 {
        return;
    }
    let Some(ptr) = map_acpi_slice(table_phys, len) else {
        return;
    };
    if !verify_checksum(ptr, len) {
        return;
    }
    match &hdr.signature {
        b"APIC" => parse_madt(ptr, len, out),
        b"FACP" => parse_fadt(ptr, len, out),
        b"MCFG" => parse_mcfg(ptr, len, out),
        b"DMAR" => parse_dmar(ptr, len, out),
        b"IORT" => parse_iort(ptr, len, out),
        _ => {}
    }
}

/// Parses ACPI tables starting from Limine's `rsdp_addr`.
pub fn parse(hhdm: u64, rsdp_addr: Option<u64>) -> AcpiInfo {
    let mut info = AcpiInfo::EMPTY;
    let Some(addr) = rsdp_addr else {
        return info;
    };
    let Some(rsdp_ptr) = map_acpi_slice(addr, core::mem::size_of::<RsdpV2>()) else {
        return info;
    };
    // SAFETY: `rsdp_addr` is mapped via `ensure_hhdm_mapped`.
    let rsdp = unsafe { ptr::read_unaligned(rsdp_ptr as *const RsdpV2) };
    if &rsdp.signature != b"RSD PTR " || !verify_checksum(rsdp_ptr, 20) {
        return info;
    }
    if rsdp.revision >= 2 {
        let ext_len = (rsdp.length as usize).clamp(36, 64);
        if !verify_checksum(rsdp_ptr, ext_len) {
            return info;
        }
    }
    info.valid = true;
    info.revision = rsdp.revision;

    if rsdp.revision >= 2 && rsdp.xsdt_addr != 0 {
        if let Some(xsdt_hdr_ptr) = map_acpi_slice(rsdp.xsdt_addr, 36) {
            // SAFETY: `xsdt_addr` header is mapped via `ensure_hhdm_mapped`.
            let hdr = unsafe { ptr::read_unaligned(xsdt_hdr_ptr as *const SdtHeader) };
            let len = hdr.length as usize;
            if &hdr.signature == b"XSDT" && len >= 36 && len <= 65536 {
                if let Some(xsdt_ptr) = map_acpi_slice(rsdp.xsdt_addr, len) {
                    if verify_checksum(xsdt_ptr, len) {
                        let count = (len - 36) / 8;
                        for i in 0..count.min(64) {
                            // SAFETY: `36 + i*8 + 8 <= len`.
                            let entry =
                                unsafe { ptr::read_unaligned(xsdt_ptr.add(36 + i * 8) as *const u64) };
                            inspect_sdt(hhdm, entry, &mut info);
                        }
                        return info;
                    }
                }
            }
        }
    }

    if rsdp.rsdt_addr != 0 {
        if let Some(rsdt_hdr_ptr) = map_acpi_slice(rsdp.rsdt_addr as u64, 36) {
            // SAFETY: `rsdt_addr` header is mapped via `ensure_hhdm_mapped`.
            let hdr = unsafe { ptr::read_unaligned(rsdt_hdr_ptr as *const SdtHeader) };
            let len = hdr.length as usize;
            if &hdr.signature == b"RSDT" && len >= 36 && len <= 65536 {
                if let Some(rsdt_ptr) = map_acpi_slice(rsdp.rsdt_addr as u64, len) {
                    if verify_checksum(rsdt_ptr, len) {
                        let count = (len - 36) / 4;
                        for i in 0..count.min(64) {
                            // SAFETY: `36 + i*4 + 4 <= len`.
                            let entry =
                                unsafe { ptr::read_unaligned(rsdt_ptr.add(36 + i * 4) as *const u32) };
                            inspect_sdt(hhdm, entry as u64, &mut info);
                        }
                    }
                }
            }
        }
    }

    info
}
