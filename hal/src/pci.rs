// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real PCIe ECAM + Legacy Config (`0xCF8`/`0xCFC`) + VirtIO-MMIO
//! Hardware Bus Scanner & Safe Device Accessor.
//!
//! Exposes purely safe APIs (`scan_bus`, `enable_bus_master`, `read_bar_u32`)
//! to `#![forbid(unsafe_code)]` kernel drivers.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub const MAX_PCI_DEVICES: usize = 48;

pub const VENDOR_VIRTIO: u16 = 0x1AF4;
pub const VENDOR_INTEL: u16 = 0x8086;
pub const VENDOR_NVIDIA: u16 = 0x10DE;
pub const VENDOR_AMD: u16 = 0x1002;
pub const VENDOR_QEMU: u16 = 0x1234;
pub const VENDOR_REDHAT_PCI: u16 = 0x1B36;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PciTransport {
    LegacyIo,
    Ecam,
    VirtioMmio,
}

#[derive(Clone, Copy, Debug)]
pub struct PciDeviceInfo {
    pub transport: PciTransport,
    pub bus: u8,
    pub device: u8,
    pub function: u8,
    pub vendor_id: u16,
    pub device_id: u16,
    pub class_code: u8,
    pub subclass: u8,
    pub prog_if: u8,
    pub header_type: u8,
    pub irq_line: u8,
    pub bars: [u64; 6],
    pub mmio_base: u64,
}

impl PciDeviceInfo {
    pub const EMPTY: Self = Self {
        transport: PciTransport::LegacyIo,
        bus: 0,
        device: 0,
        function: 0,
        vendor_id: 0xFFFF,
        device_id: 0xFFFF,
        class_code: 0,
        subclass: 0,
        prog_if: 0,
        header_type: 0,
        irq_line: 0,
        bars: [0; 6],
        mmio_base: 0,
    };

    pub fn class_name(&self) -> &'static str {
        match (self.class_code, self.subclass) {
            (0x01, 0x06) => "SATA/AHCI",
            (0x01, 0x08) => "NVMe",
            (0x01, _) => "Storage/VirtIO-Blk",
            (0x02, _) => "Network",
            (0x03, _) => "Display/GPU",
            (0x04, _) => "Audio/Multimedia",
            (0x06, _) => "PCI-Bridge",
            (0x0C, 0x03) => "USB-xHCI",
            (0x09, _) => "Input-HID",
            _ => "Peripheral",
        }
    }
}

static ECAM_VIRT: AtomicU64 = AtomicU64::new(0);
static ECAM_PHYS: AtomicU64 = AtomicU64::new(0);
static HHDM_BASE: AtomicU64 = AtomicU64::new(0);
static DEV_COUNT: AtomicUsize = AtomicUsize::new(0);
static mut DEVICES: [PciDeviceInfo; MAX_PCI_DEVICES] = [PciDeviceInfo::EMPTY; MAX_PCI_DEVICES];

#[cfg(target_arch = "x86_64")]
fn legacy_cfg_addr(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    0x8000_0000
        | ((bus as u32) << 16)
        | (((dev as u32) & 0x1F) << 11)
        | (((func as u32) & 0x07) << 8)
        | ((off as u32) & 0xFC)
}

#[cfg(target_arch = "x86_64")]
fn legacy_read_u32(bus: u8, dev: u8, func: u8, off: u8) -> u32 {
    let addr = legacy_cfg_addr(bus, dev, func, off);
    // SAFETY: Standard x86_64 PCI Configuration Address/Data ports 0xCF8/0xCFC.
    unsafe {
        core::arch::asm!("out dx, eax", in("dx") 0xCF8u16, in("eax") addr, options(nomem, nostack, preserves_flags));
        let val: u32;
        core::arch::asm!("in eax, dx", out("eax") val, in("dx") 0xCFCu16, options(nomem, nostack, preserves_flags));
        val
    }
}

#[cfg(target_arch = "x86_64")]
fn legacy_write_u32(bus: u8, dev: u8, func: u8, off: u8, val: u32) {
    let addr = legacy_cfg_addr(bus, dev, func, off);
    // SAFETY: Standard x86_64 PCI Configuration Address/Data ports 0xCF8/0xCFC.
    unsafe {
        core::arch::asm!("out dx, eax", in("dx") 0xCF8u16, in("eax") addr, options(nomem, nostack, preserves_flags));
        core::arch::asm!("out dx, eax", in("dx") 0xCFCu16, in("eax") val, options(nomem, nostack, preserves_flags));
    }
}

fn ecam_read_u32(bus: u8, dev: u8, func: u8, off: u16) -> u32 {
    let offset = ((bus as u64) << 20)
        | (((dev as u64) & 0x1F) << 15)
        | (((func as u64) & 0x07) << 12)
        | ((off as u64) & 0xFFC);
    let base = ECAM_VIRT.load(Ordering::Acquire);
    let ptr = if base != 0 {
        base.wrapping_add(offset) as *const u32
    } else {
        let phys = ECAM_PHYS.load(Ordering::Acquire);
        if phys == 0 {
            return 0xFFFF_FFFF;
        }
        let Some(va) = crate::mm::ensure_hhdm_mapped(phys.wrapping_add(offset), 4, true) else {
            return 0xFFFF_FFFF;
        };
        va as *const u32
    };
    // SAFETY: `ptr` points to a mapped Device/UC PCIe ECAM MMIO config register.
    unsafe { core::ptr::read_volatile(ptr) }
}

fn ecam_write_u32(bus: u8, dev: u8, func: u8, off: u16, val: u32) {
    let offset = ((bus as u64) << 20)
        | (((dev as u64) & 0x1F) << 15)
        | (((func as u64) & 0x07) << 12)
        | ((off as u64) & 0xFFC);
    let base = ECAM_VIRT.load(Ordering::Acquire);
    let ptr = if base != 0 {
        base.wrapping_add(offset) as *mut u32
    } else {
        let phys = ECAM_PHYS.load(Ordering::Acquire);
        if phys == 0 {
            return;
        }
        let Some(va) = crate::mm::ensure_hhdm_mapped(phys.wrapping_add(offset), 4, true) else {
            return;
        };
        va as *mut u32
    };
    // SAFETY: `ptr` points to a mapped Device/UC PCIe ECAM MMIO config register.
    unsafe { core::ptr::write_volatile(ptr, val) }
}

pub fn config_read_u32(transport: PciTransport, bus: u8, dev: u8, func: u8, off: u16) -> u32 {
    match transport {
        PciTransport::Ecam => ecam_read_u32(bus, dev, func, off),
        #[cfg(target_arch = "x86_64")]
        PciTransport::LegacyIo => legacy_read_u32(bus, dev, func, off as u8),
        #[cfg(not(target_arch = "x86_64"))]
        PciTransport::LegacyIo => 0xFFFF_FFFF,
        PciTransport::VirtioMmio => 0xFFFF_FFFF,
    }
}

pub fn config_read_u16(dev: &PciDeviceInfo, off: u16) -> u16 {
    let aligned = off & !3;
    let shift = ((off & 2) as u32) * 8;
    ((config_read_u32(dev.transport, dev.bus, dev.device, dev.function, aligned) >> shift) & 0xFFFF) as u16
}

pub fn config_read_u8(dev: &PciDeviceInfo, off: u16) -> u8 {
    let aligned = off & !3;
    let shift = ((off & 3) as u32) * 8;
    ((config_read_u32(dev.transport, dev.bus, dev.device, dev.function, aligned) >> shift) & 0xFF) as u8
}

pub fn config_write_u32(transport: PciTransport, bus: u8, dev: u8, func: u8, off: u16, val: u32) {
    match transport {
        PciTransport::Ecam => ecam_write_u32(bus, dev, func, off, val),
        #[cfg(target_arch = "x86_64")]
        PciTransport::LegacyIo => legacy_write_u32(bus, dev, func, off as u8, val),
        #[cfg(not(target_arch = "x86_64"))]
        PciTransport::LegacyIo => {}
        PciTransport::VirtioMmio => {}
    }
}

/// Enables Bus Master + Memory Space + I/O Space on a PCIe/PCI device.
pub fn enable_bus_master(dev: &PciDeviceInfo) {
    if dev.transport == PciTransport::VirtioMmio {
        return;
    }
    let cmd = config_read_u32(dev.transport, dev.bus, dev.device, dev.function, 0x04);
    config_write_u32(dev.transport, dev.bus, dev.device, dev.function, 0x04, cmd | 0x07);
}

fn push_device(info: PciDeviceInfo) {
    let idx = DEV_COUNT.load(Ordering::Relaxed);
    if idx >= MAX_PCI_DEVICES {
        return;
    }
    // SAFETY: Called only during single-core early bus scan before SMP APs read `DEVICES`.
    unsafe {
        let base = core::ptr::addr_of_mut!(DEVICES) as *mut PciDeviceInfo;
        core::ptr::write(base.add(idx), info);
    }
    DEV_COUNT.store(idx + 1, Ordering::Release);
}

fn probe_pci_function(transport: PciTransport, bus: u8, dev: u8, func: u8) -> Option<u8> {
    let id = config_read_u32(transport, bus, dev, func, 0x00);
    let vendor_id = (id & 0xFFFF) as u16;
    if vendor_id == 0xFFFF || vendor_id == 0x0000 {
        return None;
    }
    let device_id = (id >> 16) as u16;
    let class_reg = config_read_u32(transport, bus, dev, func, 0x08);
    let prog_if = ((class_reg >> 8) & 0xFF) as u8;
    let subclass = ((class_reg >> 16) & 0xFF) as u8;
    let class_code = ((class_reg >> 24) & 0xFF) as u8;
    let hdr_reg = config_read_u32(transport, bus, dev, func, 0x0C);
    let header_type = ((hdr_reg >> 16) & 0xFF) as u8;
    let irq_reg = config_read_u32(transport, bus, dev, func, 0x3C);
    let irq_line = (irq_reg & 0xFF) as u8;

    let mut bars = [0u64; 6];
    if (header_type & 0x7F) == 0 {
        let mut i = 0usize;
        while i < 6 {
            let raw = config_read_u32(transport, bus, dev, func, (0x10 + i * 4) as u16);
            if raw != 0 {
                if (raw & 1) == 0 && ((raw >> 1) & 0x3) == 2 && i + 1 < 6 {
                    // 64-bit MMIO BAR
                    let hi = config_read_u32(transport, bus, dev, func, (0x10 + (i + 1) * 4) as u16);
                    bars[i] = ((hi as u64) << 32) | ((raw & 0xFFFF_FFF0) as u64);
                    i += 2;
                    continue;
                } else if (raw & 1) == 0 {
                    bars[i] = (raw & 0xFFFF_FFF0) as u64;
                } else {
                    bars[i] = (raw & 0xFFFF_FFFC) as u64;
                }
            }
            i += 1;
        }
    }

    let mmio_base = bars.iter().copied().find(|&b| b >= 0x10000).unwrap_or(0);
    push_device(PciDeviceInfo {
        transport,
        bus,
        device: dev,
        function: func,
        vendor_id,
        device_id,
        class_code,
        subclass,
        prog_if,
        header_type,
        irq_line,
        bars,
        mmio_base,
    });
    Some(header_type)
}

#[cfg(target_arch = "aarch64")]
fn scan_aarch64_virtio_mmio(hhdm: u64) {
    // QEMU `virt` exposes 32 VirtIO-MMIO slots at 0x0A00_0000 .. 0x0A00_3E00 (0x200 stride)
    const VIRTIO_MMIO_MAGIC: u32 = 0x7472_6976; // "virt"
    for slot in 0..32u64 {
        let phys = 0x0A00_0000 + slot * 0x200;
        let base = hhdm.wrapping_add(phys) as *const u32;
        // SAFETY: `0..1 GiB` Device-nGnRnE MMIO is mapped in `arch::aarch64::mmio::map_low_mmio`.
        let magic = unsafe { core::ptr::read_volatile(base) };
        if magic != VIRTIO_MMIO_MAGIC {
            continue;
        }
        // SAFETY: Valid VirtIO-MMIO register window (offset 0x08 = DeviceID, 0x0C = VendorID).
        let dev_id = unsafe { core::ptr::read_volatile(base.add(2)) };
        if dev_id == 0 {
            continue;
        }
        let (class_code, subclass) = match dev_id {
            1 => (0x02, 0x00), // VirtIO-Net
            2 => (0x01, 0x80), // VirtIO-Blk
            16 => (0x03, 0x00), // VirtIO-GPU
            18 => (0x09, 0x80), // VirtIO-Input
            25 => (0x04, 0x01), // VirtIO-Sound
            _ => (0xFF, 0x00),
        };
        push_device(PciDeviceInfo {
            transport: PciTransport::VirtioMmio,
            bus: 0xFF,
            device: slot as u8,
            function: 0,
            vendor_id: VENDOR_VIRTIO,
            device_id: (0x1040 + dev_id) as u16,
            class_code,
            subclass,
            prog_if: 0,
            header_type: 0,
            irq_line: (48 + slot) as u8,
            bars: [phys, 0, 0, 0, 0, 0],
            mmio_base: phys,
        });
    }
}

/// Walks PCI capability list looking for MSI-X (`cap_id == 0x11`), returning `(cap_offset, table_size)`.
pub fn find_msix_capability(dev: &PciDeviceInfo) -> Option<(u8, u16)> {
    if dev.transport == PciTransport::VirtioMmio {
        return None;
    }
    let status = config_read_u16(dev, 0x06);
    if (status & (1 << 4)) == 0 {
        return None;
    }
    let mut cap = config_read_u8(dev, 0x34) & 0xFC;
    for _ in 0..32 {
        if cap == 0 || cap == 0xFC {
            break;
        }
        let id = config_read_u8(dev, cap as u16);
        let next = config_read_u8(dev, (cap + 1) as u16) & 0xFC;
        if id == 0x11 {
            let msg_ctrl = config_read_u16(dev, (cap + 2) as u16);
            return Some((cap, (msg_ctrl & 0x07FF) + 1));
        }
        cap = next;
    }
    None
}

fn scan_pci_bus_recursive(transport: PciTransport, bus: u8, visited: &mut [bool; 256], depth: u8) {
    if visited[bus as usize] || depth > 8 {
        return;
    }
    visited[bus as usize] = true;
    for dev in 0..32u8 {
        if let Some(hdr) = probe_pci_function(transport, bus, dev, 0) {
            let funcs = if (hdr & 0x80) != 0 { 8u8 } else { 1u8 };
            for func in 0..funcs {
                let h = if func == 0 {
                    Some(hdr)
                } else {
                    probe_pci_function(transport, bus, dev, func)
                };
                // Type 1 header = PCI-to-PCI Bridge: read Secondary Bus Number at config offset 0x19!
                if let Some(ht) = h {
                    if (ht & 0x7F) == 1 {
                        let bus_reg = config_read_u32(transport, bus, dev, func, 0x18);
                        let sec_bus = ((bus_reg >> 8) & 0xFF) as u8;
                        if sec_bus != 0 && sec_bus != bus {
                            scan_pci_bus_recursive(transport, sec_bus, visited, depth + 1);
                        }
                    }
                }
            }
        }
    }
}

/// Scans all PCIe/PCI buses (recursively traversing PCI-to-PCI bridges) and platform VirtIO-MMIO buses once during boot.
pub fn scan_bus(hhdm: u64, ecam_phys: Option<u64>) -> usize {
    HHDM_BASE.store(hhdm, Ordering::Release);
    DEV_COUNT.store(0, Ordering::Release);
    let mut visited = [false; 256];

    #[cfg(target_arch = "x86_64")]
    {
        let transport = if let Some(ecam) = ecam_phys {
            ECAM_PHYS.store(ecam, Ordering::Release);
            let probe0 = ecam_read_u32(0, 0, 0, 0);
            if probe0 != 0xFFFF_FFFF && probe0 != 0 {
                PciTransport::Ecam
            } else {
                ECAM_PHYS.store(0, Ordering::Release);
                PciTransport::LegacyIo
            }
        } else {
            PciTransport::LegacyIo
        };
        // Recursive scan starting from root bus 0 + secondary buses discovered via PCI-to-PCI bridges.
        scan_pci_bus_recursive(transport, 0, &mut visited, 0);
        for bus in 1..8u8 {
            scan_pci_bus_recursive(transport, bus, &mut visited, 0);
        }
    }

    #[cfg(target_arch = "aarch64")]
    {
        if let Some(ecam) = ecam_phys {
            if let Some(mapped) = crate::arch::aarch64::mmio::map_device_1g(hhdm, ecam) {
                ECAM_VIRT.store(mapped, Ordering::Release);
                scan_pci_bus_recursive(PciTransport::Ecam, 0, &mut visited, 0);
                scan_pci_bus_recursive(PciTransport::Ecam, 1, &mut visited, 0);
            }
        }
        scan_aarch64_virtio_mmio(hhdm);
    }

    DEV_COUNT.load(Ordering::Acquire)
}

/// Returns an immutable slice of all discovered PCIe/VirtIO hardware devices.
pub fn devices() -> &'static [PciDeviceInfo] {
    let n = DEV_COUNT.load(Ordering::Acquire).min(MAX_PCI_DEVICES);
    // SAFETY: `DEVICES[..n]` is populated once during boot scan and immutable thereafter.
    unsafe { core::slice::from_raw_parts(core::ptr::addr_of!(DEVICES) as *const PciDeviceInfo, n) }
}

/// Discovers a discrete NVIDIA (`0x10DE`) or AMD (`0x1002`) Display/GPU PCIe device (class `0x03`).
pub fn detect_discrete_gpu() -> Option<PciDeviceInfo> {
    devices()
        .iter()
        .copied()
        .find(|d| d.class_code == 0x03 && (d.vendor_id == VENDOR_NVIDIA || d.vendor_id == VENDOR_AMD))
}

/// Safe volatile MMIO read (32-bit) for mapped device BARs.
pub fn mmio_read_u32(phys: u64, offset: usize) -> u32 {
    if phys == 0 {
        return 0;
    }
    let Some(va) = crate::mm::ensure_hhdm_mapped(phys.wrapping_add(offset as u64), 4, true) else {
        return 0;
    };
    let ptr = va as *const u32;
    // SAFETY: Mapped via `ensure_hhdm_mapped(..., device = true)`.
    unsafe { core::ptr::read_volatile(ptr) }
}

/// Safe volatile MMIO write (32-bit) for mapped device BARs.
pub fn mmio_write_u32(phys: u64, offset: usize, val: u32) {
    if phys == 0 {
        return;
    }
    let Some(va) = crate::mm::ensure_hhdm_mapped(phys.wrapping_add(offset as u64), 4, true) else {
        return;
    };
    let ptr = va as *mut u32;
    // SAFETY: Mapped via `ensure_hhdm_mapped(..., device = true)`.
    unsafe { core::ptr::write_volatile(ptr, val) }
}

/// Real PCIe MSI (`CapID 0x05`) & MSI-X (`CapID 0x11`) capability summary probed from config space.
#[derive(Clone, Copy, Debug, Default)]
pub struct PciMsiCaps {
    pub msi_offset: Option<u8>,
    pub msix_offset: Option<u8>,
    pub msix_table_size: u16,
    pub msi_64bit: bool,
}

/// Walks the hardware PCIe Capability Linked List (`Status[4]`, `CapPtr 0x34`) to locate
/// real MSI (`0x05`) and MSI-X (`0x11`) capabilities on any discovered PCIe endpoint!
pub fn probe_msi_caps(dev: &PciDeviceInfo) -> PciMsiCaps {
    let mut out = PciMsiCaps::default();
    if dev.transport == PciTransport::VirtioMmio {
        return out;
    }
    let status = config_read_u16(dev, 0x06);
    if (status & (1 << 4)) == 0 {
        return out;
    }
    let mut ptr = config_read_u8(dev, 0x34) & !3;
    let mut hops = 0u8;
    while ptr >= 0x40 && hops < 48 {
        let cap_id = config_read_u8(dev, ptr as u16);
        let next = config_read_u8(dev, (ptr as u16) + 1) & !3;
        match cap_id {
            0x05 => {
                out.msi_offset = Some(ptr);
                let ctrl = config_read_u16(dev, (ptr as u16) + 2);
                out.msi_64bit = (ctrl & (1 << 7)) != 0;
            }
            0x11 => {
                out.msix_offset = Some(ptr);
                let ctrl = config_read_u16(dev, (ptr as u16) + 2);
                out.msix_table_size = (ctrl & 0x07FF) + 1;
            }
            _ => {}
        }
        if next == 0 || next == ptr {
            break;
        }
        ptr = next;
        hops += 1;
    }
    out
}

/// Writes an aligned 32-bit value into a PCIe device's config space.
pub fn device_config_write_u32(dev: &PciDeviceInfo, off: u16, val: u32) {
    config_write_u32(dev.transport, dev.bus, dev.device, dev.function, off, val);
}

/// Programs a hardware PCIe MSI (`CapID 0x05`) delivery address & vector (`x86_64` LAPIC `0xFEE0_0000`)
/// and disables legacy INTx (`Command[10]`), returning `true` when MSI is enabled.
pub fn enable_msi_interrupt(dev: &PciDeviceInfo, vector: u8, dest_apic_id: u8) -> bool {
    let caps = probe_msi_caps(dev);
    let Some(off) = caps.msi_offset else {
        return false;
    };
    let o = off as u16;
    let msg_addr: u32 = 0xFEE0_0000 | ((dest_apic_id as u32) << 12);
    let msg_data: u32 = vector as u32;
    device_config_write_u32(dev, o + 4, msg_addr);
    if caps.msi_64bit {
        device_config_write_u32(dev, o + 8, 0);
        device_config_write_u32(dev, o + 12, msg_data);
    } else {
        device_config_write_u32(dev, o + 8, msg_data);
    }
    let header = config_read_u32(dev.transport, dev.bus, dev.device, dev.function, o);
    // Enable MSI (bit 16 in dword = bit 0 of Message Control) & single message (bits 22:20 = 0)
    let new_header = (header & !(0x7 << 20)) | (1 << 16);
    device_config_write_u32(dev, o, new_header);
    // Disable legacy INTx pin (Command register bit 10)
    let cmd_stat = config_read_u32(dev.transport, dev.bus, dev.device, dev.function, 0x04);
    device_config_write_u32(dev, 0x04, (cmd_stat & 0xFFFF) | (1 << 10));
    true
}
