// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS v2 — Thin Hardware Abstraction Layer (`ammqr-hal`).
//!
//! Per ADR-0001, this is the **sole crate** in the kernel permitted to use
//! `unsafe` Rust or inline assembly. Every `unsafe` block documents its
//! thread-safety, interrupt-safety, and ownership contracts. Everything
//! exported publicly is a safe API consumed by `#![forbid(unsafe_code)]` kernel
//! modules.

#![no_std]

pub mod ac97;
pub mod acpi;
pub mod ahci;
pub mod arch;
pub mod audio_hda;
pub mod boot;
pub mod context;
pub mod cpu_local;
pub mod dma;
pub mod dtb;
pub mod e1000;
pub mod frame;
pub mod heap;
pub mod input;
pub mod io_alloc;
pub mod iommu;
pub mod limine;
pub mod mm;
pub mod nvme;
pub mod pci;
pub mod percpu;
pub mod simd;
pub mod smp;
pub mod sync;
pub mod syscall;
pub mod usermode;
pub mod virtio;
pub mod virtio_gpu;
pub mod virtio_input;
pub mod xhci;

use core::fmt;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ammqr_abi::{ArchId, BootSlot};
use boot::{
    BootInfo, FramebufferInfo, MAX_CMDLINE_BYTES, MAX_MEM_REGIONS, MemoryKind, MemoryRegion,
    ModuleInfo,
};

/// Architecture-independent CPU capability summary discovered during early boot.
#[derive(Clone, Copy, Debug)]
pub struct CpuInfo {
    pub arch: ArchId,
    pub vendor: [u8; 16],
    pub has_hw_rng: bool,
    pub has_simd: bool,
    pub has_nx: bool,
    pub has_invariant_timer: bool,
    pub timer_freq_hz: u64,
}

impl CpuInfo {
    pub fn vendor_str(&self) -> &str {
        let len = self
            .vendor
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.vendor.len());
        core::str::from_utf8(&self.vendor[..len]).unwrap_or("Unknown")
    }
}

/// Unified platform discovery result (ACPI / DTB + PCIe + APIC/GIC + SMP).
#[derive(Clone, Copy, Debug)]
pub struct PlatformInfo {
    pub acpi: acpi::AcpiInfo,
    pub dtb: dtb::DtbInfo,
    pub pci_device_count: usize,
    pub online_cpus: usize,
    pub total_cpus: usize,
    pub irq_controller_ver: u8,
}

/// CPU register snapshot captured on exception or panic.
#[derive(Clone, Copy, Debug)]
pub struct ExceptionInfo {
    pub name: &'static str,
    pub vector: u64,
    pub error_code: u64,
    pub ip: u64,
    pub sp: u64,
    pub flags: u64,
    pub fault_addr: Option<u64>,
}

/// Architecture contract implemented by both `arch::x86_64` and `arch::aarch64`.
pub trait Arch {
    fn early_init(hhdm_offset: u64, dtb_ptr: Option<usize>);
    fn cpu_info() -> CpuInfo;
    fn serial_write_byte(byte: u8);
    fn serial_try_read_byte() -> Option<u8>;
    fn disable_interrupts();
    fn enable_interrupts();
    fn interrupts_enabled() -> bool;
    fn halt_once();
    fn halt_forever() -> !;
    fn read_timestamp() -> u64;
    fn timer_freq_hz() -> u64;
    fn wall_clock_epoch_secs() -> u64;
    fn hw_random_u64() -> Option<u64>;
    fn set_cpu_local_ptr(ptr: usize);
    fn get_cpu_local_ptr() -> usize;
    fn walk_stack(out: &mut [u64]) -> usize;
    fn shutdown(exit_code: u32) -> !;
}

static SERIAL_LOCK: AtomicBool = AtomicBool::new(false);
static FB_VIRT: AtomicUsize = AtomicUsize::new(0);
static FB_WIDTH: AtomicUsize = AtomicUsize::new(0);
static FB_HEIGHT: AtomicUsize = AtomicUsize::new(0);
static FB_PITCH: AtomicUsize = AtomicUsize::new(0);

struct SerialGuard {
    irq_was_enabled: bool,
}

impl SerialGuard {
    fn acquire() -> Self {
        let irq = arch::Current::interrupts_enabled();
        arch::Current::disable_interrupts();
        let mut spins = 0u32;
        while SERIAL_LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
            spins += 1;
            if spins > 2_000_000 {
                break;
            }
        }
        Self {
            irq_was_enabled: irq,
        }
    }
}

impl Drop for SerialGuard {
    fn drop(&mut self) {
        SERIAL_LOCK.store(false, Ordering::Release);
        if self.irq_was_enabled {
            arch::Current::enable_interrupts();
        }
    }
}

pub struct SerialWriter;

impl fmt::Write for SerialWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for b in s.bytes() {
            if b == b'\n' {
                arch::Current::serial_write_byte(b'\r');
            }
            arch::Current::serial_write_byte(b);
        }
        Ok(())
    }
}

pub fn serial_print(args: fmt::Arguments<'_>) {
    let _g = SerialGuard::acquire();
    let _ = fmt::write(&mut SerialWriter, args);
}

pub fn panic_serial_print(args: fmt::Arguments<'_>) {
    arch::Current::disable_interrupts();
    let _ = fmt::write(&mut SerialWriter, args);
}

pub fn serial_try_read() -> Option<u8> {
    arch::Current::serial_try_read_byte()
}

pub fn cpu_info() -> CpuInfo {
    arch::Current::cpu_info()
}

pub fn disable_interrupts() {
    arch::Current::disable_interrupts();
}

pub fn enable_interrupts() {
    arch::Current::enable_interrupts();
}

pub fn interrupts_enabled() -> bool {
    arch::Current::interrupts_enabled()
}

pub fn halt_once() {
    arch::Current::halt_once();
}

pub fn halt_forever() -> ! {
    arch::Current::halt_forever()
}

pub fn read_timestamp() -> u64 {
    arch::Current::read_timestamp()
}

pub fn timer_freq_hz() -> u64 {
    arch::Current::timer_freq_hz()
}

pub fn wall_clock_epoch_secs() -> u64 {
    arch::Current::wall_clock_epoch_secs()
}

pub fn hw_random_u64() -> Option<u64> {
    arch::Current::hw_random_u64()
}

pub fn set_cpu_local_ptr(ptr: usize) {
    arch::Current::set_cpu_local_ptr(ptr);
}

pub fn get_cpu_local_ptr() -> usize {
    arch::Current::get_cpu_local_ptr()
}

pub fn walk_stack(out: &mut [u64]) -> usize {
    arch::Current::walk_stack(out)
}

/// Probes hardware ARM64 PAC/BTI (returns `(has_pac, has_bti, pac_seeded)` on AArch64;
/// `(false, false, false)` on x86_64) cleanly across the safe HAL boundary.
pub fn probe_and_init_pac_bti(entropy_lo: u64, entropy_hi: u64) -> (bool, bool, bool) {
    #[cfg(target_arch = "aarch64")]
    {
        let st = arch::aarch64::cpu::probe_and_init_pac_bti(entropy_lo, entropy_hi);
        (st.has_pac, st.has_bti, st.pac_keys_seeded)
    }
    #[cfg(target_arch = "x86_64")]
    {
        let _ = (entropy_lo, entropy_hi);
        (false, false, false)
    }
}

pub fn shutdown(exit_code: u32) -> ! {
    arch::Current::shutdown(exit_code)
}

static TIMER_NEED_RESCHED: AtomicBool = AtomicBool::new(false);

/// Called from 200 Hz hardware timer IRQ (LAPIC / ARM Virtual Timer) to mark preemption point.
#[inline]
pub fn signal_timer_resched() {
    TIMER_NEED_RESCHED.store(true, Ordering::Release);
}

/// Checks and consumes the timer-IRQ preemption flag atomically.
#[inline]
pub fn take_timer_resched() -> bool {
    TIMER_NEED_RESCHED.swap(false, Ordering::AcqRel)
}

/// Real hardware preemption timer IRQ tick count (LAPIC on x86_64, ARM Virtual Timer on AArch64).
pub fn irq_timer_ticks() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        arch::x86_64::apic::timer_ticks()
    }
    #[cfg(target_arch = "aarch64")]
    {
        arch::aarch64::gic::timer_ticks()
    }
}

/// Clean platform reset (PSCI SYSTEM_RESET on ARM64, keyboard controller/triple-fault fallback on x86_64).
pub fn reboot() -> ! {
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: ARM PSCI 0.2 SYSTEM_RESET function ID 0x8400_0009.
        unsafe {
            core::arch::asm!(
                "movz x0, #0x0009",
                "movk x0, #0x8400, lsl #16",
                "hvc #0",
                options(nomem, nostack),
            );
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        // 8042 keyboard controller CPU reset pulse (0xFE to port 0x64)
        arch::x86_64::serial::outb(0x64, 0xFE);
    }
    shutdown(0)
}

/// Initializes real platform discovery (ACPI/DTB, PCIe/VirtIO bus scan, APIC/GIC
/// timer IRQs, and multi-core SMP AP bring-up).
pub fn init_hardware_platform(boot: &BootInfo) -> PlatformInfo {
    let acpi_info = acpi::parse(boot.hhdm_offset, boot.rsdp_addr);
    let dtb_info = dtb::parse(boot.dtb_virt_addr);

    #[cfg(target_arch = "x86_64")]
    let irq_ver = {
        arch::x86_64::apic::init(boot.hhdm_offset, acpi_info.lapic_phys, acpi_info.ioapic_phys);
        2u8 // xAPIC + I/O APIC
    };
    #[cfg(target_arch = "aarch64")]
    let irq_ver = arch::aarch64::gic::version();

    let ecam = acpi_info
        .mcfg_ecam_base
        .or(dtb_info.pcie_ecam_base)
        .or({
            #[cfg(target_arch = "aarch64")]
            {
                Some(0x40_1000_0000)
            }
            #[cfg(not(target_arch = "aarch64"))]
            {
                None
            }
        });

    let pci_device_count = pci::scan_bus(boot.hhdm_offset, ecam);
    let (online_cpus, total_cpus) = smp::bring_up_aps();

    PlatformInfo {
        acpi: acpi_info,
        dtb: dtb_info,
        pci_device_count,
        online_cpus,
        total_cpus,
        irq_controller_ver: irq_ver,
    }
}

static FB_SHADOW_BASE: AtomicUsize = AtomicUsize::new(0);
static FB_SHADOW_PITCH: AtomicUsize = AtomicUsize::new(0);

#[inline]
fn fb_draw_target() -> (usize, usize) {
    let sb = FB_SHADOW_BASE.load(Ordering::Relaxed);
    if sb != 0 {
        (sb, FB_SHADOW_PITCH.load(Ordering::Relaxed))
    } else {
        (FB_VIRT.load(Ordering::Relaxed), FB_PITCH.load(Ordering::Relaxed))
    }
}

/// Executes `draw` into a flicker-free RAM shadow backbuffer (`w * h` pixels),
/// then blits the finished frame to UEFI GOP VRAM in a single tear-free sweep!
pub fn fb_with_backbuffer<F: FnOnce()>(backbuf: &mut [u32], w: usize, h: usize, draw: F) {
    if backbuf.len() < w.saturating_mul(h) || w == 0 || h == 0 {
        draw();
        return;
    }
    FB_SHADOW_PITCH.store(w * 4, Ordering::Release);
    FB_SHADOW_BASE.store(backbuf.as_mut_ptr() as usize, Ordering::Release);
    draw();
    FB_SHADOW_BASE.store(0, Ordering::Release);
    FB_SHADOW_PITCH.store(0, Ordering::Release);
    fb_blit_region(0, 0, w as u32, h as u32, backbuf);
}

/// Executes `draw` into an AMA-PMM reserved contiguous physical shadow backbuffer
/// (mapped via Limine HHDM), avoiding any kernel heap OOM at 1280x800, 1080p, or 4K!
pub fn fb_with_phys_backbuffer<F: FnOnce()>(
    phys: u64,
    cap_bytes: usize,
    w: usize,
    h: usize,
    draw: F,
) {
    let pixels = w.saturating_mul(h);
    let need_bytes = pixels.saturating_mul(4);
    let hhdm = mm::hhdm_offset();
    if phys == 0 || hhdm == 0 || need_bytes == 0 || cap_bytes < need_bytes {
        draw();
        return;
    }
    let va = hhdm.wrapping_add(phys) as usize;
    FB_SHADOW_PITCH.store(w * 4, Ordering::Release);
    FB_SHADOW_BASE.store(va, Ordering::Release);
    draw();
    FB_SHADOW_BASE.store(0, Ordering::Release);
    FB_SHADOW_PITCH.store(0, Ordering::Release);
    // SAFETY: `phys..phys+cap_bytes` is a valid exclusive contiguous RAM range reserved
    // during `mm::init` and mapped linearly in Limine's HHDM with `cap_bytes >= pixels * 4`.
    let slice = unsafe { core::slice::from_raw_parts(va as *const u32, pixels) };
    fb_blit_region(0, 0, w as u32, h as u32, slice);
}

/// Paints a solid 32-bit RGB rectangle on the UEFI framebuffer (or active double-buffer).
pub fn fb_fill_rect(x: u32, y: u32, w: u32, h: u32, rgb: u32) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as u32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as u32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) {
        return;
    }
    let x1 = x.saturating_add(w).min(fw);
    let y1 = y.saturating_add(h).min(fh);
    for py in y..y1 {
        let row = base + (py as usize) * pitch;
        for px in x..x1 {
            let ptr = (row + (px as usize) * 4) as *mut u32;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds.
            unsafe { core::ptr::write_volatile(ptr, rgb) };
        }
    }
}

/// Blits an entire 32-bit RGBA/XRGB slice (row-major `w*h`) onto the UEFI framebuffer
/// for double-buffered zero-tearing compositor presentation.
pub fn fb_blit_region(dst_x: u32, dst_y: u32, src_w: u32, src_h: u32, pixels: &[u32]) {
    let base = FB_VIRT.load(Ordering::Relaxed);
    let fw = FB_WIDTH.load(Ordering::Relaxed) as u32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as u32;
    let pitch = FB_PITCH.load(Ordering::Relaxed);
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) {
        return;
    }
    let copy_w = src_w.min(fw.saturating_sub(dst_x)) as usize;
    let copy_h = src_h.min(fh.saturating_sub(dst_y)) as usize;
    for ry in 0..copy_h {
        let src_off = ry * (src_w as usize);
        if src_off + copy_w > pixels.len() {
            break;
        }
        let dst_row = (base + ((dst_y as usize + ry) * pitch) + (dst_x as usize) * 4) as *mut u32;
        // SAFETY: `dst_x + copy_w <= fw`, `dst_y + copy_h <= fh`, `src_off + copy_w <= pixels.len()`.
        unsafe {
            core::ptr::copy_nonoverlapping(pixels.as_ptr().add(src_off), dst_row, copy_w);
        }
    }
}

#[inline]
fn isqrt_u64(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x.div_ceil(2);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

#[inline]
fn blend_xrgb_px(dst: u32, sr: u32, sg: u32, sb: u32, alpha: u32) -> u32 {
    if alpha >= 255 {
        return (sr << 16) | (sg << 8) | sb;
    }
    if alpha == 0 {
        return dst;
    }
    let inv = 255 - alpha;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    let r = (sr * alpha + dr * inv) / 255;
    let g = (sg * alpha + dg * inv) / 255;
    let b = (sb * alpha + db * inv) / 255;
    (r << 16) | (g << 8) | b
}

/// Alpha-blends a rounded rectangle (with integer anti-aliased corners) onto the UEFI GOP framebuffer.
pub fn fb_fill_rounded_rect(x: u32, y: u32, w: u32, h: u32, radius: u32, rgb: u32, alpha: u8) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as u32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as u32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) || w == 0 || h == 0 || alpha == 0 {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let r = radius.min(w / 2).min(h / 2) as i64;
    let x1 = x.saturating_add(w).min(fw);
    let y1 = y.saturating_add(h).min(fh);
    let r_fp = r * 256;

    for py in y..y1 {
        let ly = (py - y) as i64;
        let row = base + (py as usize) * pitch;
        let cy_off = if ly < r {
            r - ly
        } else if ly >= (h as i64) - r {
            ly - ((h as i64) - r - 1)
        } else {
            0
        };
        for px in x..x1 {
            let lx = (px - x) as i64;
            let cx_off = if lx < r {
                r - lx
            } else if lx >= (w as i64) - r {
                lx - ((w as i64) - r - 1)
            } else {
                0
            };
            let cov = if cx_off == 0 || cy_off == 0 {
                255u32
            } else {
                let d_sq = ((cx_off * 256) as u64).pow(2) + ((cy_off * 256) as u64).pow(2);
                let d_fp = isqrt_u64(d_sq) as i64;
                if d_fp <= r_fp - 128 {
                    255
                } else if d_fp >= r_fp + 128 {
                    0
                } else {
                    (((r_fp + 128 - d_fp) * 255) / 256).clamp(0, 255) as u32
                }
            };
            if cov == 0 {
                continue;
            }
            let a = (cov * (alpha as u32)) / 255;
            let ptr = (row + (px as usize) * 4) as *mut u32;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds (`px < fw`, `py < fh`).
            unsafe {
                let dst = core::ptr::read_volatile(ptr);
                core::ptr::write_volatile(ptr, blend_xrgb_px(dst, sr, sg, sb, a));
            }
        }
    }
}

/// Draws a crisp `1px` anti-aliased rounded outline ring directly on the UEFI GOP framebuffer.
pub fn fb_draw_rounded_border(x: u32, y: u32, w: u32, h: u32, radius: u32, rgb: u32, alpha: u8) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as u32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as u32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) || w < 2 || h < 2 || alpha == 0 {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let r = radius.min(w / 2).min(h / 2) as i64;
    let x1 = x.saturating_add(w).min(fw);
    let y1 = y.saturating_add(h).min(fh);
    let r_fp = r * 256;

    for py in y..y1 {
        let ly = (py - y) as i64;
        let row = base + (py as usize) * pitch;
        let on_top_bot = ly == 0 || ly == (h as i64) - 1;
        let cy_off = if ly < r {
            r - ly
        } else if ly >= (h as i64) - r {
            ly - ((h as i64) - r - 1)
        } else {
            0
        };
        for px in x..x1 {
            let lx = (px - x) as i64;
            let on_lr = lx == 0 || lx == (w as i64) - 1;
            let cx_off = if lx < r {
                r - lx
            } else if lx >= (w as i64) - r {
                lx - ((w as i64) - r - 1)
            } else {
                0
            };
            let cov = if cx_off == 0 || cy_off == 0 {
                if on_top_bot || on_lr { 255u32 } else { 0u32 }
            } else {
                let d_sq = ((cx_off * 256) as u64).pow(2) + ((cy_off * 256) as u64).pow(2);
                let d_fp = isqrt_u64(d_sq) as i64;
                let diff = (d_fp - r_fp).abs();
                if diff < 256 {
                    (((256 - diff) * 255) / 256).clamp(0, 255) as u32
                } else {
                    0
                }
            };
            if cov == 0 {
                continue;
            }
            let a = (cov * (alpha as u32)) / 255;
            let ptr = (row + (px as usize) * 4) as *mut u32;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds (`px < fw`, `py < fh`).
            unsafe {
                let dst = core::ptr::read_volatile(ptr);
                core::ptr::write_volatile(ptr, blend_xrgb_px(dst, sr, sg, sb, a));
            }
        }
    }
}

/// Composites a freeform RGBA8888 sprite (`src_w × src_h`) onto the UEFI GOP framebuffer
/// at `(dst_x, dst_y, dst_w, dst_h)` using **fixed-point premultiplied-alpha bilinear filtering**
/// (zero aliasing, zero dark halos, zero heap allocation, safe for `no_std` kernels!).
pub fn fb_blend_rgba_scaled(
    dst_x: u32,
    dst_y: u32,
    dst_w: u32,
    dst_h: u32,
    src_w: u32,
    src_h: u32,
    rgba: &[u8],
) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as u32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as u32;
    if base == 0
        || fw == 0
        || fh == 0
        || pitch < (fw as usize * 4)
        || dst_w == 0
        || dst_h == 0
        || src_w == 0
        || src_h == 0
        || rgba.len() < (src_w as usize) * (src_h as usize) * 4
    {
        return;
    }

    let copy_w = dst_w.min(fw.saturating_sub(dst_x));
    let copy_h = dst_h.min(fh.saturating_sub(dst_y));
    let sw_max = (src_w - 1) as u64;
    let sh_max = (src_h - 1) as u64;
    let dw_div = dst_w.max(1) as u64;
    let dh_div = dst_h.max(1) as u64;

    for dy in 0..copy_h {
        let v_fp = ((dy as u64 * 2 + 1) * sh_max * 256) / (dh_div * 2);
        let sy0 = (v_fp >> 8).min(sh_max) as usize;
        let sy1 = (sy0 + 1).min(sh_max as usize);
        let fy = v_fp & 0xFF;
        let inv_fy = 256 - fy;
        let row = base + ((dst_y + dy) as usize) * pitch;

        for dx in 0..copy_w {
            let u_fp = ((dx as u64 * 2 + 1) * sw_max * 256) / (dw_div * 2);
            let sx0 = (u_fp >> 8).min(sw_max) as usize;
            let sx1 = (sx0 + 1).min(sw_max as usize);
            let fx = u_fp & 0xFF;
            let inv_fx = 256 - fx;

            let o00 = (sy0 * src_w as usize + sx0) * 4;
            let o10 = (sy0 * src_w as usize + sx1) * 4;
            let o01 = (sy1 * src_w as usize + sx0) * 4;
            let o11 = (sy1 * src_w as usize + sx1) * 4;

            let w00 = inv_fx * inv_fy;
            let w10 = fx * inv_fy;
            let w01 = inv_fx * fy;
            let w11 = fx * fy;

            let a00 = rgba[o00 + 3] as u64;
            let a10 = rgba[o10 + 3] as u64;
            let a01 = rgba[o01 + 3] as u64;
            let a11 = rgba[o11 + 3] as u64;

            let wa00 = w00 * a00;
            let wa10 = w10 * a10;
            let wa01 = w01 * a01;
            let wa11 = w11 * a11;
            let sum_wa = wa00 + wa10 + wa01 + wa11;
            let alpha = (sum_wa >> 16) as u32;
            if alpha == 0 {
                continue;
            }

            let sr = ((rgba[o00] as u64 * wa00
                + rgba[o10] as u64 * wa10
                + rgba[o01] as u64 * wa01
                + rgba[o11] as u64 * wa11)
                / sum_wa) as u32;
            let sg = ((rgba[o00 + 1] as u64 * wa00
                + rgba[o10 + 1] as u64 * wa10
                + rgba[o01 + 1] as u64 * wa01
                + rgba[o11 + 1] as u64 * wa11)
                / sum_wa) as u32;
            let sb = ((rgba[o00 + 2] as u64 * wa00
                + rgba[o10 + 2] as u64 * wa10
                + rgba[o01 + 2] as u64 * wa01
                + rgba[o11 + 2] as u64 * wa11)
                / sum_wa) as u32;

            let ptr = (row + ((dst_x + dx) as usize) * 4) as *mut u32;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds (`dst_x + dx < fw`, `dst_y + dy < fh`).
            unsafe {
                let dst = core::ptr::read_volatile(ptr);
                core::ptr::write_volatile(ptr, blend_xrgb_px(dst, sr, sg, sb, alpha.min(255)));
            }
        }
    }
}

/// Renders a multi-stop vertical gradient frosted-glass rounded panel with ordered 2x2 Bayer
/// dithering AND a `1px` `135deg` diagonal sapphire-white-cyan specular refraction rim directly
/// onto the UEFI GOP framebuffer.
#[allow(clippy::too_many_arguments)]
pub fn fb_fill_glass_specular(
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    radius: u32,
    top_rgb: u32,
    bot_rgb: u32,
    alpha: u8,
    rim_tl_rgb: u32,
    rim_br_rgb: u32,
    rim_alpha: u8,
) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as u32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as u32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) || w < 2 || h < 2 || alpha == 0 {
        return;
    }
    let tr0 = ((top_rgb >> 16) & 0xFF) as i32;
    let tg0 = ((top_rgb >> 8) & 0xFF) as i32;
    let tb0 = (top_rgb & 0xFF) as i32;
    let br0 = ((bot_rgb >> 16) & 0xFF) as i32;
    let bg0 = ((bot_rgb >> 8) & 0xFF) as i32;
    let bb0 = (bot_rgb & 0xFF) as i32;

    let rtl_r = ((rim_tl_rgb >> 16) & 0xFF) as i32;
    let rtl_g = ((rim_tl_rgb >> 8) & 0xFF) as i32;
    let rtl_b = (rim_tl_rgb & 0xFF) as i32;
    let rbr_r = ((rim_br_rgb >> 16) & 0xFF) as i32;
    let rbr_g = ((rim_br_rgb >> 8) & 0xFF) as i32;
    let rbr_b = (rim_br_rgb & 0xFF) as i32;

    let r = radius.min(w / 2).min(h / 2) as i64;
    let x1 = x.saturating_add(w).min(fw);
    let y1 = y.saturating_add(h).min(fh);
    let r_fp = r * 256;
    let h_div = (h.saturating_sub(1)).max(1) as i32;
    let diag_div = (w.saturating_add(h).saturating_sub(2)).max(1) as i32;

    for py in y..y1 {
        let ly = (py - y) as i64;
        let row = base + (py as usize) * pitch;
        let cy_off = if ly < r {
            r - ly
        } else if ly >= (h as i64) - r {
            ly - ((h as i64) - r - 1)
        } else {
            0
        };
        let ty = ly as i32;
        let base_r = tr0 + ((br0 - tr0) * ty) / h_div;
        let base_g = tg0 + ((bg0 - tg0) * ty) / h_div;
        let base_b = tb0 + ((bb0 - tb0) * ty) / h_div;
        let on_top_bot = ly == 0 || ly == (h as i64) - 1;

        for px in x..x1 {
            let lx = (px - x) as i64;
            let cx_off = if lx < r {
                r - lx
            } else if lx >= (w as i64) - r {
                lx - ((w as i64) - r - 1)
            } else {
                0
            };
            let on_lr = lx == 0 || lx == (w as i64) - 1;
            let (cov, is_rim) = if cx_off == 0 || cy_off == 0 {
                (255u32, on_top_bot || on_lr)
            } else {
                let d_sq = ((cx_off * 256) as u64).pow(2) + ((cy_off * 256) as u64).pow(2);
                let d_fp = isqrt_u64(d_sq) as i64;
                if d_fp >= r_fp + 128 {
                    (0, false)
                } else {
                    let c = if d_fp <= r_fp - 128 {
                        255
                    } else {
                        (((r_fp + 128 - d_fp) * 255) / 256).clamp(0, 255) as u32
                    };
                    (c, (d_fp - r_fp).abs() < 256)
                }
            };
            if cov == 0 {
                continue;
            }
            // Subtle ordered 2x2 Bayer dither removes 8-bit gradient banding completely
            let dither = (((px & 1) + ((py & 1) << 1)) as i32) - 1;
            let mut sr = (base_r + (dither >> 1)).clamp(0, 255) as u32;
            let mut sg = (base_g + (dither >> 1)).clamp(0, 255) as u32;
            let mut sb = (base_b + (dither >> 1)).clamp(0, 255) as u32;
            let mut a = (cov * (alpha as u32)) / 255;

            if is_rim && rim_alpha > 0 {
                // 135deg specular glass refraction rim (brightest at top-left, cool sapphire bottom-right)
                let diag = ((lx as i32) + ty).clamp(0, diag_div);
                let rr = (rtl_r + ((rbr_r - rtl_r) * diag) / diag_div).clamp(0, 255) as u32;
                let rg = (rtl_g + ((rbr_g - rtl_g) * diag) / diag_div).clamp(0, 255) as u32;
                let rb = (rtl_b + ((rbr_b - rtl_b) * diag) / diag_div).clamp(0, 255) as u32;
                let boost = if ly <= 1 || lx <= 1 {
                    ((rim_alpha as u32) * 14 / 10).min(245)
                } else {
                    rim_alpha as u32
                };
                let inv = 255 - boost;
                sr = (rr * boost + sr * inv) / 255;
                sg = (rg * boost + sg * inv) / 255;
                sb = (rb * boost + sb * inv) / 255;
                a = a.max((cov * boost) / 255);
            }

            let ptr = (row + (px as usize) * 4) as *mut u32;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds (`px < fw`, `py < fh`).
            unsafe {
                let dst = core::ptr::read_volatile(ptr);
                core::ptr::write_volatile(ptr, blend_xrgb_px(dst, sr, sg, sb, a));
            }
        }
    }
}

/// Draws a smooth anti-aliased capsule line segment onto the UEFI GOP framebuffer
/// (fixed-point `half_w_q4` = radius × 16, e.g. `16` = 1.0px radius = 2px stroke).
#[allow(clippy::too_many_arguments)]
pub fn fb_draw_aa_line(x0: i32, y0: i32, x1: i32, y1: i32, half_w_q4: i32, rgb: u32, alpha: u8) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as i32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as i32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) || alpha == 0 {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let r_fp = (half_w_q4.max(4) as i64) * 16; // Q8 fixed-point radius
    let pad = ((r_fp >> 8) + 2) as i32;
    let min_x = (x0.min(x1) - pad).max(0);
    let max_x = (x0.max(x1) + pad).min(fw - 1);
    let min_y = (y0.min(y1) - pad).max(0);
    let max_y = (y0.max(y1) + pad).min(fh - 1);

    let vx = (x1 - x0) as i64;
    let vy = (y1 - y0) as i64;
    let len_sq = vx * vx + vy * vy;

    for py in min_y..=max_y {
        let row = base + (py as usize) * pitch;
        let dy0 = (py - y0) as i64;
        for px in min_x..=max_x {
            let dx0 = (px - x0) as i64;
            let (cx_fp, cy_fp) = if len_sq > 0 {
                let t_fp = (((dx0 * vx + dy0 * vy) * 256) / len_sq).clamp(0, 256);
                ((x0 as i64) * 256 + vx * t_fp, (y0 as i64) * 256 + vy * t_fp)
            } else {
                ((x0 as i64) * 256, (y0 as i64) * 256)
            };
            let ddx = (px as i64) * 256 - cx_fp;
            let ddy = (py as i64) * 256 - cy_fp;
            let d_fp = isqrt_u64((ddx * ddx + ddy * ddy) as u64) as i64;
            if d_fp < r_fp + 192 {
                let cov = if d_fp <= r_fp - 128 {
                    255u32
                } else {
                    (((r_fp + 192 - d_fp) * 255) / 320).clamp(0, 255) as u32
                };
                if cov == 0 {
                    continue;
                }
                let a = (cov * (alpha as u32)) / 255;
                let ptr = (row + (px as usize) * 4) as *mut u32;
                // SAFETY: Validated 32-bpp Limine framebuffer bounds (`px < fw`, `py < fh`).
                unsafe {
                    let dst = core::ptr::read_volatile(ptr);
                    core::ptr::write_volatile(ptr, blend_xrgb_px(dst, sr, sg, sb, a));
                }
            }
        }
    }
}

/// Draws a 3D radial-lit glass sphere with soft outer radial bloom & top-left specular crescent!
#[allow(clippy::too_many_arguments)]
pub fn fb_fill_radial_orb(
    cx: i32,
    cy: i32,
    radius: i32,
    core_rgb: u32,
    edge_rgb: u32,
    glow_rgb: u32,
    alpha: u8,
) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as i32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as i32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) || radius < 2 || alpha == 0 {
        return;
    }
    let cr = ((core_rgb >> 16) & 0xFF) as i32;
    let cg = ((core_rgb >> 8) & 0xFF) as i32;
    let cb = (core_rgb & 0xFF) as i32;
    let er = ((edge_rgb >> 16) & 0xFF) as i32;
    let eg = ((edge_rgb >> 8) & 0xFF) as i32;
    let eb = (edge_rgb & 0xFF) as i32;
    let gr = (glow_rgb >> 16) & 0xFF;
    let gg = (glow_rgb >> 8) & 0xFF;
    let gb = glow_rgb & 0xFF;

    let glow_r = (radius * 16) / 10;
    let r_fp = (radius as i64) * 256;
    let glow_fp = (glow_r as i64) * 256;
    let lx_off = -(radius as i64 * 85); // top-left specular highlight offset (Q8)
    let ly_off = -(radius as i64 * 90);

    let min_x = (cx - glow_r - 1).max(0);
    let max_x = (cx + glow_r + 1).min(fw - 1);
    let min_y = (cy - glow_r - 1).max(0);
    let max_y = (cy + glow_r + 1).min(fh - 1);

    for py in min_y..=max_y {
        let row = base + (py as usize) * pitch;
        let dy_fp = ((py - cy) as i64) * 256;
        for px in min_x..=max_x {
            let dx_fp = ((px - cx) as i64) * 256;
            let d_fp = isqrt_u64((dx_fp * dx_fp + dy_fp * dy_fp) as u64) as i64;
            if d_fp >= glow_fp {
                continue;
            }
            let ptr = (row + (px as usize) * 4) as *mut u32;
            if d_fp > r_fp + 128 {
                // Soft ambient radial bloom halo outside sphere
                let t = ((glow_fp - d_fp) * 255) / (glow_fp - r_fp).max(1);
                let halo_a = ((t * t * 92) / (255 * 255)).clamp(0, 120) as u32;
                if halo_a > 0 {
                    // SAFETY: Validated 32-bpp Limine framebuffer bounds.
                    unsafe {
                        let dst = core::ptr::read_volatile(ptr);
                        core::ptr::write_volatile(ptr, blend_xrgb_px(dst, gr, gg, gb, halo_a));
                    }
                }
                continue;
            }
            let cov = if d_fp <= r_fp - 128 {
                255u32
            } else {
                (((r_fp + 128 - d_fp) * 255) / 256).clamp(0, 255) as u32
            };
            // Radial shading centered toward top-left light source
            let sdx = dx_fp - lx_off;
            let sdy = dy_fp - ly_off;
            let sd_fp = isqrt_u64((sdx * sdx + sdy * sdy) as u64) as i64;
            let t_shade = ((sd_fp * 255) / (r_fp * 17 / 10).max(1)).clamp(0, 255) as i32;
            let mut rr = (cr + ((er - cr) * t_shade) / 255).clamp(0, 255);
            let mut rg = (cg + ((eg - cg) * t_shade) / 255).clamp(0, 255);
            let mut rb = (cb + ((eb - cb) * t_shade) / 255).clamp(0, 255);
            // Glossy specular glass highlight crescent
            if sd_fp < (r_fp * 48) / 100 {
                let sp = ((((r_fp * 48) / 100 - sd_fp) * 180) / ((r_fp * 48) / 100).max(1)) as i32;
                rr = (rr + sp).min(255);
                rg = (rg + sp).min(255);
                rb = (rb + sp).min(255);
            }
            // Crisp Fresnel glass rim highlight along circumference
            if d_fp > (r_fp * 84) / 100 {
                let fr = (((d_fp - (r_fp * 84) / 100) * 110) / ((r_fp * 16) / 100).max(1)).clamp(0, 110) as i32;
                rr = (rr + fr).min(255);
                rg = (rg + fr).min(255);
                rb = (rb + fr).min(255);
            }
            let a = (cov * (alpha as u32)) / 255;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds.
            unsafe {
                let dst = core::ptr::read_volatile(ptr);
                core::ptr::write_volatile(ptr, blend_xrgb_px(dst, rr as u32, rg as u32, rb as u32, a));
            }
        }
    }
}

/// Renders a continuous volumetric crossing silk-wave wallpaper (`preset` 0..=3)
/// directly onto the UEFI GOP framebuffer inside `(x, y, w, h)` with rounded corners
/// and 2x2 ordered Bayer dithering — pure integer math for `< 35ms` 1080p speed.
pub fn fb_fill_silk_wallpaper(x: u32, y: u32, w: u32, h: u32, radius: u32, preset: u8) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as u32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as u32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) || w < 2 || h < 2 {
        return;
    }
    let x1 = x.saturating_add(w).min(fw);
    let y1 = y.saturating_add(h).min(fh);
    let r = radius.min(w / 2).min(h / 2) as i64;
    let r_fp = r * 256;

    // Palette per preset: (bg_top, bg_bot, wave_r, wave_g, wave_b, core_r, core_g, core_b)
    let (bg_t, bg_b, wr, wg, wb, cr, cg, cb): (u32, u32, i32, i32, i32, i32, i32, i32) = match preset {
        1 => (0x020408, 0x070E1A, 16, 46, 98, 56, 118, 185),
        2 => (0x050C24, 0x102252, 26, 78, 198, 92, 168, 255),
        3 => (0x0C2D4E, 0x1C659A, 48, 148, 218, 196, 236, 255),
        _ => (0x02060F, 0x08162B, 14, 88, 196, 74, 184, 255),
    };
    let bt_r = ((bg_t >> 16) & 0xFF) as i32;
    let bt_g = ((bg_t >> 8) & 0xFF) as i32;
    let bt_b = (bg_t & 0xFF) as i32;
    let bb_r = ((bg_b >> 16) & 0xFF) as i32;
    let bb_g = ((bg_b >> 8) & 0xFF) as i32;
    let bb_b = (bg_b & 0xFF) as i32;

    let h_i = (h as i32).max(1);
    let w_i = (w as i32).max(1);
    let sig_wide = ((h_i * 15) / 100).max(8) as i64;
    let sig_wide2 = sig_wide * sig_wide;
    let sig_core = ((h_i * 34) / 1000).max(3) as i64;
    let sig_core2 = sig_core * sig_core;
    let flare_r = ((h_i * 22) / 100).max(12) as i64;
    let flare_r2 = flare_r * flare_r;
    let cx_flare = (w_i * 54) / 100;
    let cy_flare = (h_i * 46) / 100;

    // Precompute the two smooth crossing S-wave centerlines along `x` (no heap alloc, stack buffer up to 2560px)
    let mut wave1 = [0i32; 2560];
    let mut wave2 = [0i32; 2560];
    let span_w = (x1 - x).min(2560) as usize;
    for lx in 0..span_w {
        // u in [-1024..+1024]
        let u = ((lx as i64 * 2048) / (w_i as i64)) - 1024;
        // Smooth S-curve: s(u) = (3*u - u^3/1024^2) / 2 in [-1024..+1024]
        let u3 = (u * u / 1024) * u / 1024;
        let s = (3 * u - u3) / 2;
        // Subtle secondary bend for silk organic flow
        let bend = ((u * u) / 1024 - 512) / 5;
        // Wave 1: sweeps from lower-left (73% H) through center up to upper-right (18% H)
        let y_a = (h_i as i64 * 46 / 100) - (s * (h_i as i64 * 29 / 100)) / 1024 + (bend * h_i as i64) / 4096;
        // Wave 2: sweeps from upper-left (27% H) through center down to lower-right (62% H)
        let y_b = (h_i as i64 * 47 / 100) + (s * (h_i as i64 * 18 / 100)) / 1024 - (bend * h_i as i64) / 4096;
        wave1[lx] = y_a as i32;
        wave2[lx] = y_b as i32;
    }

    for py in y..y1 {
        let ly = (py - y) as i32;
        let ly64 = ly as i64;
        let row = base + (py as usize) * pitch;
        let cy_off = if r > 0 {
            if ly64 < r {
                r - ly64
            } else if ly64 >= (h as i64) - r {
                ly64 - ((h as i64) - r - 1)
            } else {
                0
            }
        } else {
            0
        };
        let bg_r = bt_r + ((bb_r - bt_r) * ly) / h_i;
        let bg_g = bt_g + ((bb_g - bt_g) * ly) / h_i;
        let bg_b = bt_b + ((bb_b - bt_b) * ly) / h_i;
        let dfy = (ly - cy_flare) as i64;
        let dfy2 = dfy * dfy;

        for lx in 0..span_w {
            let px = x + (lx as u32);
            let cov = if r > 0 && cy_off > 0 {
                let lx64 = lx as i64;
                let cx_off = if lx64 < r {
                    r - lx64
                } else if lx64 >= (w as i64) - r {
                    lx64 - ((w as i64) - r - 1)
                } else {
                    0
                };
                if cx_off == 0 {
                    255u32
                } else {
                    let d_sq = ((cx_off * 256) as u64).pow(2) + ((cy_off * 256) as u64).pow(2);
                    let d_fp = isqrt_u64(d_sq) as i64;
                    if d_fp >= r_fp + 128 {
                        continue;
                    } else if d_fp <= r_fp - 128 {
                        255
                    } else {
                        (((r_fp + 128 - d_fp) * 255) / 256).clamp(0, 255) as u32
                    }
                }
            } else {
                255u32
            };

            let d1 = (ly - wave1[lx]) as i64;
            let d2 = (ly - wave2[lx]) as i64;
            let d1_sq = d1 * d1;
            let d2_sq = d2 * d2;
            let wide = ((sig_wide2 * 180) / (sig_wide2 + d1_sq)
                + (sig_wide2 * 145) / (sig_wide2 + d2_sq)) as i32;
            let core = ((sig_core2 * 140) / (sig_core2 + d1_sq)
                + (sig_core2 * 96) / (sig_core2 + d2_sq)) as i32;
            let dfx = ((lx as i32) - cx_flare) as i64;
            let flare = ((flare_r2 * 105) / (flare_r2 + dfx * dfx / 3 + dfy2)) as i32;

            let dither = (((px & 1) + ((py & 1) << 1)) as i32) - 1;
            let rr = (bg_r + (wr * wide) / 256 + (cr * (core + flare / 2)) / 256 + (dither >> 1)).clamp(0, 255) as u32;
            let rg = (bg_g + (wg * wide) / 256 + (cg * (core + flare / 2)) / 256 + (dither >> 1)).clamp(0, 255) as u32;
            let rb = (bg_b + (wb * wide) / 256 + (cb * (core + flare / 2)) / 256 + (dither >> 1)).clamp(0, 255) as u32;

            let ptr = (row + (px as usize) * 4) as *mut u32;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds (`px < fw`, `py < fh`).
            unsafe {
                if cov == 255 {
                    core::ptr::write_volatile(ptr, (rr << 16) | (rg << 8) | rb);
                } else {
                    let dst = core::ptr::read_volatile(ptr);
                    core::ptr::write_volatile(ptr, blend_xrgb_px(dst, rr, rg, rb, cov));
                }
            }
        }
    }
}

#[inline]
fn blend_xrgb_px_gamma(dst: u32, sr: u32, sg: u32, sb: u32, alpha: u32) -> u32 {
    if alpha >= 255 {
        return (sr << 16) | (sg << 8) | sb;
    }
    if alpha == 0 {
        return dst;
    }
    let inv = 255 - alpha;
    let dr = (dst >> 16) & 0xFF;
    let dg = (dst >> 8) & 0xFF;
    let db = dst & 0xFF;
    // Fast integer γ=2.0 linear-light glyph blend (`c^2` -> blend -> `isqrt`) for crisp AA text
    let rl = (sr * sr * alpha + dr * dr * inv) / 255;
    let gl = (sg * sg * alpha + dg * dg * inv) / 255;
    let bl = (sb * sb * alpha + db * db * inv) / 255;
    let r = isqrt_u64(rl as u64).min(255) as u32;
    let g = isqrt_u64(gl as u64).min(255) as u32;
    let b = isqrt_u64(bl as u64).min(255) as u32;
    (r << 16) | (g << 8) | b
}

/// Blends an 8-bit anti-aliased alpha coverage bitmap (TrueType glyph) directly onto UEFI GOP
/// using γ=2.0 linear-light blending for razor-sharp stems on both dark and light surfaces.
#[allow(clippy::too_many_arguments)]
pub fn fb_blend_alpha_mask(
    dst_x: i32,
    dst_y: i32,
    w: usize,
    h: usize,
    rgb: u32,
    alpha: u8,
    mask: &[u8],
) {
    let (base, pitch) = fb_draw_target();
    let fw = FB_WIDTH.load(Ordering::Relaxed) as i32;
    let fh = FB_HEIGHT.load(Ordering::Relaxed) as i32;
    if base == 0 || fw == 0 || fh == 0 || pitch < (fw as usize * 4) || w == 0 || h == 0 || alpha == 0 || mask.len() < w * h {
        return;
    }
    let sr = (rgb >> 16) & 0xFF;
    let sg = (rgb >> 8) & 0xFF;
    let sb = rgb & 0xFF;
    let a_scale = alpha as u32;

    for gy in 0..h {
        let py = dst_y + gy as i32;
        if py < 0 || py >= fh {
            continue;
        }
        let row = base + (py as usize) * pitch;
        let mrow = gy * w;
        for gx in 0..w {
            let px = dst_x + gx as i32;
            if px < 0 || px >= fw {
                continue;
            }
            let cov = mask[mrow + gx] as u32;
            if cov == 0 {
                continue;
            }
            let a = (cov * a_scale) / 255;
            if a == 0 {
                continue;
            }
            let ptr = (row + (px as usize) * 4) as *mut u32;
            // SAFETY: Validated 32-bpp Limine framebuffer bounds (`0 <= px < fw`, `0 <= py < fh`).
            unsafe {
                let dst = core::ptr::read_volatile(ptr);
                core::ptr::write_volatile(ptr, blend_xrgb_px_gamma(dst, sr, sg, sb, a));
            }
        }
    }
}

/// Declares the safe kernel entry point (`fn(&'static BootInfo) -> !`).
#[macro_export]
macro_rules! entry {
    ($path:path) => {
        #[allow(unsafe_code)]
        #[unsafe(no_mangle)]
        pub extern "Rust" fn __ammqr_kernel_main(boot: &'static $crate::boot::BootInfo) -> ! {
            let entry_fn: fn(&'static $crate::boot::BootInfo) -> ! = $path;
            entry_fn(boot)
        }
    };
}

unsafe extern "C" {
    static __kernel_start: u8;
    static __kernel_end: u8;
}

static mut BOOT_INFO_STORAGE: BootInfo = BootInfo {
    arch: ArchId::X86_64,
    slot: BootSlot::SlotA,
    limine_rev_ok: false,
    hhdm_offset: 0,
    kernel_virt_start: 0,
    kernel_virt_end: 0,
    rsdp_addr: None,
    dtb_virt_addr: None,
    framebuffer: None,
    initrd: None,
    mem_count: 0,
    mem_regions: [MemoryRegion::EMPTY; MAX_MEM_REGIONS],
    total_usable_bytes: 0,
    total_ram_bytes: 0,
    cmdline: [0; MAX_CMDLINE_BYTES],
    cmdline_len: 0,
    mp_cpu_count: 1,
};

fn collect_boot_info() -> &'static BootInfo {
    let hhdm_offset = limine::HHDM_REQ.response().map_or(0, |r| r.offset);
    let dtb_virt_addr = limine::DTB_REQ
        .response()
        .map(|r| r.dtb_ptr as usize)
        .filter(|&p| p != 0);
    let rsdp_addr = limine::RSDP_REQ
        .response()
        .map(|r| r.address)
        .filter(|&a| a != 0);

    let mut cmdline = [0u8; MAX_CMDLINE_BYTES];
    let mut cmdline_len = 0usize;
    if let Some(ef) = limine::EXEC_FILE_REQ.response() {
        if !ef.file.is_null() {
            // SAFETY: Valid `LimineFile` struct populated by Limine.
            let cstr_ptr = unsafe { (*ef.file).string };
            if !cstr_ptr.is_null() {
                while cmdline_len < MAX_CMDLINE_BYTES {
                    // SAFETY: Null-terminated command line string provided by Limine.
                    let b = unsafe { core::ptr::read_volatile(cstr_ptr.add(cmdline_len)) };
                    if b == 0 {
                        break;
                    }
                    cmdline[cmdline_len] = b;
                    cmdline_len += 1;
                }
            }
        }
    }

    let mp_cpu_count = limine::MP_REQ
        .response()
        .map_or(1, |r| (r.cpu_count as usize).max(1));

    let framebuffer = limine::FB_REQ.response().and_then(|resp| {
        if resp.framebuffer_count == 0 || resp.framebuffers.is_null() {
            return None;
        }
        // SAFETY: `framebuffer_count >= 1` and `framebuffers` is Limine's valid array.
        let fb_ptr = unsafe { *resp.framebuffers };
        if fb_ptr.is_null() {
            return None;
        }
        // SAFETY: Valid `Framebuffer` struct provided by Limine.
        let fb = unsafe { &*fb_ptr };
        let info = FramebufferInfo {
            virt_addr: fb.address as usize,
            width: fb.width as u32,
            height: fb.height as u32,
            pitch: fb.pitch as u32,
            bpp: fb.bpp,
            red_shift: fb.red_mask_shift,
            green_shift: fb.green_mask_shift,
            blue_shift: fb.blue_mask_shift,
        };
        if info.bpp == 32 {
            FB_VIRT.store(info.virt_addr, Ordering::Relaxed);
            FB_WIDTH.store(info.width as usize, Ordering::Relaxed);
            FB_HEIGHT.store(info.height as usize, Ordering::Relaxed);
            FB_PITCH.store(info.pitch as usize, Ordering::Relaxed);
        }
        Some(info)
    });

    let initrd = limine::MODULE_REQ.response().and_then(|resp| {
        if resp.module_count == 0 || resp.modules.is_null() {
            return None;
        }
        // SAFETY: `module_count >= 1` and `modules` is Limine's valid pointer table.
        let m_ptr = unsafe { *resp.modules };
        if m_ptr.is_null() {
            return None;
        }
        // SAFETY: Valid `LimineFile` struct provided by Limine.
        let m = unsafe { &*m_ptr };
        Some(ModuleInfo {
            virt_addr: m.address as usize,
            size: m.size as usize,
        })
    });

    let mut regions = [MemoryRegion::EMPTY; MAX_MEM_REGIONS];
    let mut count = 0usize;
    let mut usable = 0u64;
    let mut total_ram = 0u64;

    if let Some(mm) = limine::MEMMAP_REQ.response() {
        let n = (mm.entry_count as usize).min(MAX_MEM_REGIONS);
        for i in 0..n {
            // SAFETY: `i < entry_count` within Limine's memory map pointer array.
            let ep = unsafe { *mm.entries.add(i) };
            if ep.is_null() {
                continue;
            }
            // SAFETY: Valid `MemmapEntry` struct provided by Limine.
            let e = unsafe { *ep };
            let kind = match e.kind {
                limine::MEMMAP_USABLE => MemoryKind::Usable,
                limine::MEMMAP_ACPI_RECLAIMABLE => MemoryKind::AcpiReclaimable,
                limine::MEMMAP_ACPI_NVS => MemoryKind::AcpiNvs,
                limine::MEMMAP_BAD_MEMORY => MemoryKind::BadMemory,
                limine::MEMMAP_BOOTLOADER_RECLAIMABLE => MemoryKind::BootloaderReclaimable,
                limine::MEMMAP_EXECUTABLE_AND_MODULES => MemoryKind::KernelAndModules,
                limine::MEMMAP_FRAMEBUFFER => MemoryKind::Framebuffer,
                _ => MemoryKind::Reserved,
            };
            if kind == MemoryKind::Usable {
                usable = usable.saturating_add(e.length);
            }
            if matches!(
                kind,
                MemoryKind::Usable
                    | MemoryKind::BootloaderReclaimable
                    | MemoryKind::KernelAndModules
                    | MemoryKind::AcpiReclaimable
            ) {
                total_ram = total_ram.saturating_add(e.length);
            }
            regions[count] = MemoryRegion {
                base: e.base,
                length: e.length,
                kind,
            };
            count += 1;
        }
    }

    let (kstart, kend) = unsafe {
        // SAFETY: Linker symbols mark kernel virtual bounds; only their addresses are taken.
        (
            &__kernel_start as *const u8 as u64,
            &__kernel_end as *const u8 as u64,
        )
    };

    let arch_id = {
        #[cfg(target_arch = "x86_64")]
        {
            ArchId::X86_64
        }
        #[cfg(target_arch = "aarch64")]
        {
            ArchId::AArch64
        }
    };

    let info = BootInfo {
        arch: arch_id,
        slot: BootSlot::SlotA,
        limine_rev_ok: limine::base_revision_supported(),
        hhdm_offset,
        kernel_virt_start: kstart,
        kernel_virt_end: kend,
        rsdp_addr,
        dtb_virt_addr,
        framebuffer,
        initrd,
        mem_count: count,
        mem_regions: regions,
        total_usable_bytes: usable,
        total_ram_bytes: total_ram,
        cmdline,
        cmdline_len,
        mp_cpu_count,
    };

    // SAFETY: Single-core early boot before SMP APs exist; written once and shared immutably.
    unsafe {
        let dst = core::ptr::addr_of_mut!(BOOT_INFO_STORAGE);
        dst.write(info);
        &*dst
    }
}

/// Common UEFI/Limine binary entry point for both `x86_64` and `AArch64`.
#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    let hhdm = limine::HHDM_REQ.response().map_or(0, |r| r.offset);
    let dtb = limine::DTB_REQ
        .response()
        .map(|r| r.dtb_ptr as usize)
        .filter(|&p| p != 0);

    mm::init_hhdm(hhdm);
    arch::Current::early_init(hhdm, dtb);
    let boot = collect_boot_info();

    unsafe extern "Rust" {
        fn __ammqr_kernel_main(boot: &'static BootInfo) -> !;
    }
    // SAFETY: The kernel crate registers `__ammqr_kernel_main` via `ammqr_hal::entry!`.
    unsafe { __ammqr_kernel_main(boot) }
}
