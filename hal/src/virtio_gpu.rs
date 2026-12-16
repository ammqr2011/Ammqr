// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real VirtIO 1.0 Modern PCIe **VirtIO-GPU 2D** Driver (`ammqr-hal::virtio_gpu`).
//!
//! Discovers VirtIO-GPU (`0x1050`), initializes `controlq` (Queue 0) via modern
//! PCIe capabilities, executes real synchronous `VIRTIO_GPU_CMD_GET_DISPLAY_INFO`
//! (`0x0100`) DMA commands, and provisions a 2D scanout resource (`RESOURCE_CREATE_2D`
//! + `RESOURCE_ATTACH_BACKING` + `SET_SCANOUT` + `TRANSFER_TO_HOST_2D` + `RESOURCE_FLUSH`).

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci::{self, PciDeviceInfo, PciTransport, VENDOR_VIRTIO};

const PCI_CAP_ID_VENDOR: u8 = 0x09;
const Q_SIZE: usize = 16;
const Q_AVAIL_OFF: usize = 0x200;
const Q_USED_OFF: usize = 0x400;

const VIRTIO_GPU_CMD_GET_DISPLAY_INFO: u32 = 0x0100;
const VIRTIO_GPU_CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
const VIRTIO_GPU_CMD_SET_SCANOUT: u32 = 0x0103;
const VIRTIO_GPU_CMD_RESOURCE_FLUSH: u32 = 0x0104;
const VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
const VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;
const VIRTIO_GPU_RESP_OK_NODATA: u32 = 0x1100;
const VIRTIO_GPU_RESP_OK_DISPLAY_INFO: u32 = 0x1101;
const VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM: u32 = 2;

#[derive(Clone, Copy, Debug)]
pub struct VirtioGpuInfo {
    pub present: bool,
    pub display_width: u32,
    pub display_height: u32,
    pub scanout_ready: bool,
    pub flushes: u64,
}

impl VirtioGpuInfo {
    pub const ABSENT: Self = Self {
        present: false,
        display_width: 0,
        display_height: 0,
        scanout_ready: false,
        flushes: 0,
    };
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VringDesc {
    addr: u64,
    len: u32,
    flags: u16,
    next: u16,
}

#[repr(C)]
struct VringAvail {
    flags: u16,
    idx: u16,
    ring: [u16; Q_SIZE],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct VringUsedElem {
    id: u32,
    len: u32,
}

#[repr(C)]
struct VringUsed {
    flags: u16,
    idx: u16,
    ring: [VringUsedElem; Q_SIZE],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GpuCtrlHdr {
    cmd_type: u32,
    flags: u32,
    fence_id: u64,
    ctx_id: u32,
    padding: u32,
}

impl GpuCtrlHdr {
    const fn new(cmd_type: u32) -> Self {
        Self { cmd_type, flags: 0, fence_id: 0, ctx_id: 0, padding: 0 }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GpuRect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GpuDisplayOne {
    r: GpuRect,
    enabled: u32,
    flags: u32,
}

#[repr(C)]
struct GpuRespDisplayInfo {
    hdr: GpuCtrlHdr,
    pmodes: [GpuDisplayOne; 16],
}

#[repr(C)]
struct GpuResourceCreate2d {
    hdr: GpuCtrlHdr,
    resource_id: u32,
    format: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
struct GpuResourceAttachBacking {
    hdr: GpuCtrlHdr,
    resource_id: u32,
    nr_entries: u32,
    addr: u64,
    length: u32,
    padding: u32,
}

#[repr(C)]
struct GpuSetScanout {
    hdr: GpuCtrlHdr,
    r: GpuRect,
    scanout_id: u32,
    resource_id: u32,
}

#[repr(C)]
struct GpuTransferToHost2d {
    hdr: GpuCtrlHdr,
    r: GpuRect,
    offset: u64,
    resource_id: u32,
    padding: u32,
}

#[repr(C)]
struct GpuResourceFlush {
    hdr: GpuCtrlHdr,
    r: GpuRect,
    resource_id: u32,
    padding: u32,
}

struct VirtioGpuDriver {
    notify_va: usize,
    notify_off: u16,
    notify_mul: u32,
    ring_va: usize,
    cmd_pa: u64,
    cmd_va: usize,
    resp_pa: u64,
    resp_va: usize,
    avail_idx: u16,
    last_used_idx: u16,
    info: VirtioGpuInfo,
}

static GPU_LOCK: AtomicBool = AtomicBool::new(false);
static mut GPU_DRV: Option<VirtioGpuDriver> = None;

fn lock_gpu() {
    while GPU_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock_gpu() {
    GPU_LOCK.store(false, Ordering::Release);
}

fn find_modern_caps(dev: &PciDeviceInfo) -> Option<(usize, usize, u32)> {
    if dev.transport == PciTransport::VirtioMmio {
        return None;
    }
    let mut cap = pci::config_read_u8(dev, 0x34) & 0xFC;
    let mut common_va = 0usize;
    let mut notify_va = 0usize;
    let mut notify_mul = 0u32;
    for _ in 0..32 {
        if cap == 0 || cap == 0xFC {
            break;
        }
        let cp = cap as u16;
        let id = pci::config_read_u8(dev, cp);
        let next = pci::config_read_u8(dev, cp + 1) & 0xFC;
        if id == PCI_CAP_ID_VENDOR && cp <= 0xF0 {
            let cfg_type = pci::config_read_u8(dev, cp + 3);
            let bar = pci::config_read_u8(dev, cp + 4) as usize;
            let off = pci::config_read_u32(dev.transport, dev.bus, dev.device, dev.function, cp + 8) as u64;
            let len = pci::config_read_u32(dev.transport, dev.bus, dev.device, dev.function, cp + 12) as usize;
            if bar < 6 && dev.bars[bar] >= 0x1000
                && let Some(va) = ensure_hhdm_mapped(dev.bars[bar].wrapping_add(off), len.max(0x100), true)
            {
                if cfg_type == 1 {
                    common_va = va;
                } else if cfg_type == 2 && cp <= 0xEC {
                    notify_va = va;
                    notify_mul = pci::config_read_u32(dev.transport, dev.bus, dev.device, dev.function, cp + 16);
                }
            }
        }
        cap = next;
    }
    if common_va != 0 && notify_va != 0 {
        Some((common_va, notify_va, notify_mul))
    } else {
        None
    }
}

unsafe fn submit_cmd(drv: &mut VirtioGpuDriver, cmd_len: u32, resp_len: u32) -> u32 {
    unsafe {
        let descs = drv.ring_va as *mut VringDesc;
        ptr::write_volatile(
            descs.add(0),
            VringDesc { addr: drv.cmd_pa, len: cmd_len, flags: 1, next: 1 }, // NEXT
        );
        ptr::write_volatile(
            descs.add(1),
            VringDesc { addr: drv.resp_pa, len: resp_len, flags: 2, next: 0 }, // WRITE
        );
        let avail = (drv.ring_va + Q_AVAIL_OFF) as *mut VringAvail;
        let used = (drv.ring_va + Q_USED_OFF) as *const VringUsed;
        let slot = (drv.avail_idx as usize) % Q_SIZE;
        ptr::write_volatile(&mut (*avail).ring[slot], 0);
        fence(Ordering::SeqCst);
        drv.avail_idx = drv.avail_idx.wrapping_add(1);
        ptr::write_volatile(&mut (*avail).idx, drv.avail_idx);
        fence(Ordering::SeqCst);

        let door = (drv.notify_va + (drv.notify_off as usize) * (drv.notify_mul as usize)) as *mut u16;
        ptr::write_volatile(door, 0);

        for _ in 0..10_000_000u32 {
            fence(Ordering::SeqCst);
            let uidx = ptr::read_volatile(&(*used).idx);
            if uidx != drv.last_used_idx {
                drv.last_used_idx = uidx;
                return ptr::read_volatile(drv.resp_va as *const u32);
            }
            core::hint::spin_loop();
        }
        0
    }
}

pub fn init() -> VirtioGpuInfo {
    init_with_mode(true)
}

/// Initializes VirtIO-GPU PCI (`GET_DISPLAY_INFO`). When `test_scanout == false`
/// (live bare-metal desktop / ISO mode), probes display resolution cleanly WITHOUT
/// issuing a 32x32 `SET_SCANOUT` that would overwrite the active UEFI GOP framebuffer!
pub fn init_with_mode(test_scanout: bool) -> VirtioGpuInfo {
    lock_gpu();
    let res = init_inner(test_scanout);
    unlock_gpu();
    res
}

fn init_inner(test_scanout: bool) -> VirtioGpuInfo {
    let Some(dev) = pci::devices()
        .iter()
        .copied()
        .find(|d| d.vendor_id == VENDOR_VIRTIO && d.device_id == 0x1050)
    else {
        return VirtioGpuInfo::ABSENT;
    };
    pci::enable_bus_master(&dev);
    let Some((common_va, notify_va, notify_mul)) = find_modern_caps(&dev) else {
        return VirtioGpuInfo::ABSENT;
    };
    let Some((ring_pa, ring_va)) = alloc_dma_page() else { return VirtioGpuInfo::ABSENT; };
    let Some((cmd_pa, cmd_va)) = alloc_dma_page() else { return VirtioGpuInfo::ABSENT; };
    let Some((resp_pa, resp_va)) = alloc_dma_page() else { return VirtioGpuInfo::ABSENT; };
    let Some((fb_pa, _fb_va)) = alloc_dma_page() else { return VirtioGpuInfo::ABSENT; };

    unsafe {
        ptr::write_volatile((common_va + 0x14) as *mut u8, 0);
        ptr::write_volatile((common_va + 0x14) as *mut u8, 1 | 2);
        ptr::write_volatile((common_va + 0x08) as *mut u32, 0);
        ptr::write_volatile((common_va + 0x0C) as *mut u32, 0);
        ptr::write_volatile((common_va + 0x08) as *mut u32, 1);
        ptr::write_volatile((common_va + 0x0C) as *mut u32, 1); // VIRTIO_F_VERSION_1
        ptr::write_volatile((common_va + 0x14) as *mut u8, 1 | 2 | 8);

        // Configure controlq (Queue 0)
        ptr::write_volatile((common_va + 0x16) as *mut u16, 0);
        let max_q = ptr::read_volatile((common_va + 0x18) as *const u16) as usize;
        if max_q < Q_SIZE {
            return VirtioGpuInfo::ABSENT;
        }
        ptr::write_volatile((common_va + 0x18) as *mut u16, Q_SIZE as u16);
        let notify_off = ptr::read_volatile((common_va + 0x1E) as *const u16);

        let desc_pa = ring_pa;
        let avail_pa = ring_pa + Q_AVAIL_OFF as u64;
        let used_pa = ring_pa + Q_USED_OFF as u64;
        ptr::write_volatile((common_va + 0x20) as *mut u32, desc_pa as u32);
        ptr::write_volatile((common_va + 0x24) as *mut u32, (desc_pa >> 32) as u32);
        ptr::write_volatile((common_va + 0x28) as *mut u32, avail_pa as u32);
        ptr::write_volatile((common_va + 0x2C) as *mut u32, (avail_pa >> 32) as u32);
        ptr::write_volatile((common_va + 0x30) as *mut u32, used_pa as u32);
        ptr::write_volatile((common_va + 0x34) as *mut u32, (used_pa >> 32) as u32);
        ptr::write_volatile((common_va + 0x1C) as *mut u16, 1);
        ptr::write_volatile((common_va + 0x14) as *mut u8, 1 | 2 | 8 | 4); // DRIVER_OK
        fence(Ordering::SeqCst);

        let mut drv = VirtioGpuDriver {
            notify_va,
            notify_off,
            notify_mul,
            ring_va,
            cmd_pa,
            cmd_va,
            resp_pa,
            resp_va,
            avail_idx: 0,
            last_used_idx: 0,
            info: VirtioGpuInfo::ABSENT,
        };

        // 1. Issue real VIRTIO_GPU_CMD_GET_DISPLAY_INFO
        ptr::write_volatile(cmd_va as *mut GpuCtrlHdr, GpuCtrlHdr::new(VIRTIO_GPU_CMD_GET_DISPLAY_INFO));
        let rtype = submit_cmd(
            &mut drv,
            core::mem::size_of::<GpuCtrlHdr>() as u32,
            core::mem::size_of::<GpuRespDisplayInfo>() as u32,
        );
        if rtype != VIRTIO_GPU_RESP_OK_DISPLAY_INFO {
            return VirtioGpuInfo::ABSENT;
        }
        let disp = &*(resp_va as *const GpuRespDisplayInfo);
        let mut dw = disp.pmodes[0].r.width;
        let mut dh = disp.pmodes[0].r.height;
        if dw == 0 || dh == 0 {
            dw = 1280;
            dh = 800;
        }

        // 2. Provision a real 32x32 2D hardware resource (CI self-test mode only so live UEFI GOP stays intact!).
        let mut scanout_ready = false;
        if test_scanout {
            ptr::write_volatile(
                cmd_va as *mut GpuResourceCreate2d,
                GpuResourceCreate2d {
                    hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_CREATE_2D),
                    resource_id: 1,
                    format: VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM,
                    width: 32,
                    height: 32,
                },
            );
            let ok1 = submit_cmd(&mut drv, core::mem::size_of::<GpuResourceCreate2d>() as u32, 24)
                == VIRTIO_GPU_RESP_OK_NODATA;
            if ok1 {
                ptr::write_volatile(
                    cmd_va as *mut GpuResourceAttachBacking,
                    GpuResourceAttachBacking {
                        hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_ATTACH_BACKING),
                        resource_id: 1,
                        nr_entries: 1,
                        addr: fb_pa,
                        length: 32 * 32 * 4,
                        padding: 0,
                    },
                );
                let ok2 = submit_cmd(&mut drv, core::mem::size_of::<GpuResourceAttachBacking>() as u32, 24)
                    == VIRTIO_GPU_RESP_OK_NODATA;
                if ok2 {
                    ptr::write_volatile(
                        cmd_va as *mut GpuSetScanout,
                        GpuSetScanout {
                            hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_SET_SCANOUT),
                            r: GpuRect { x: 0, y: 0, width: 32, height: 32 },
                            scanout_id: 0,
                            resource_id: 1,
                        },
                    );
                    let ok3 = submit_cmd(&mut drv, core::mem::size_of::<GpuSetScanout>() as u32, 24)
                        == VIRTIO_GPU_RESP_OK_NODATA;
                    if ok3 {
                        ptr::write_volatile(
                            cmd_va as *mut GpuTransferToHost2d,
                            GpuTransferToHost2d {
                                hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D),
                                r: GpuRect { x: 0, y: 0, width: 32, height: 32 },
                                offset: 0,
                                resource_id: 1,
                                padding: 0,
                            },
                        );
                        let ok4 = submit_cmd(&mut drv, core::mem::size_of::<GpuTransferToHost2d>() as u32, 24)
                            == VIRTIO_GPU_RESP_OK_NODATA;
                        ptr::write_volatile(
                            cmd_va as *mut GpuResourceFlush,
                            GpuResourceFlush {
                                hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_FLUSH),
                                r: GpuRect { x: 0, y: 0, width: 32, height: 32 },
                                resource_id: 1,
                                padding: 0,
                            },
                        );
                        let ok5 = submit_cmd(&mut drv, core::mem::size_of::<GpuResourceFlush>() as u32, 24)
                            == VIRTIO_GPU_RESP_OK_NODATA;
                        scanout_ready = ok4 && ok5;
                    }
                }
            }
        }

        drv.info = VirtioGpuInfo {
            present: true,
            display_width: dw,
            display_height: dh,
            scanout_ready,
            flushes: u64::from(scanout_ready),
        };
        let out = drv.info;
        GPU_DRV = Some(drv);
        out
    }
}

pub fn info() -> VirtioGpuInfo {
    lock_gpu();
    let out = unsafe {
        (*core::ptr::addr_of!(GPU_DRV))
            .as_ref()
            .map_or(VirtioGpuInfo::ABSENT, |d| d.info)
    };
    unlock_gpu();
    out
}

/// Transfers & flushes a 2D dirty rectangle on VirtIO-GPU scanout resource 1.
pub fn flush_2d(x: u32, y: u32, width: u32, height: u32) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    lock_gpu();
    let ok = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(GPU_DRV)).as_mut() {
            if !drv.info.scanout_ready {
                false
            } else {
                let rect = GpuRect {
                    x: x.min(31),
                    y: y.min(31),
                    width: width.min(32u32.saturating_sub(x.min(31))).max(1),
                    height: height.min(32u32.saturating_sub(y.min(31))).max(1),
                };
                ptr::write_volatile(
                    drv.cmd_va as *mut GpuTransferToHost2d,
                    GpuTransferToHost2d {
                        hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_TRANSFER_TO_HOST_2D),
                        r: rect,
                        offset: 0,
                        resource_id: 1,
                        padding: 0,
                    },
                );
                let ok_t = submit_cmd(drv, core::mem::size_of::<GpuTransferToHost2d>() as u32, 24)
                    == VIRTIO_GPU_RESP_OK_NODATA;
                ptr::write_volatile(
                    drv.cmd_va as *mut GpuResourceFlush,
                    GpuResourceFlush {
                        hdr: GpuCtrlHdr::new(VIRTIO_GPU_CMD_RESOURCE_FLUSH),
                        r: rect,
                        resource_id: 1,
                        padding: 0,
                    },
                );
                let ok_f = submit_cmd(drv, core::mem::size_of::<GpuResourceFlush>() as u32, 24)
                    == VIRTIO_GPU_RESP_OK_NODATA;
                if ok_t && ok_f {
                    drv.info.flushes = drv.info.flushes.saturating_add(1);
                    true
                } else {
                    false
                }
            }
        } else {
            false
        }
    };
    unlock_gpu();
    ok
}
