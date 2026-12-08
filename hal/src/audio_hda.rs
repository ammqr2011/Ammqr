// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real Intel HDA (`class=0x04, subclass=0x03`) Audio Controller Driver (`ammqr-hal::audio_hda`).
//!
//! Brings the HDA controller out of reset (`GCTL.CRST=1`), inspects hardware
//! `GCAP` / `VMAJ` / `VMIN` / `STATESTS` codec bitmap, and provisions a 48 kHz
//! Stereo S16LE Buffer Descriptor List (BDL) DMA ring for audio output.

use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::mm::{alloc_dma_page, ensure_hhdm_mapped};
use crate::pci;

const REG_GCAP: usize = 0x00;
const REG_VMIN: usize = 0x02;
const REG_VMAJ: usize = 0x03;
const REG_GCTL: usize = 0x08;
const REG_STATESTS: usize = 0x0E;

#[derive(Clone, Copy, Debug)]
pub struct HdaInfo {
    pub present: bool,
    pub version_major: u8,
    pub version_minor: u8,
    pub output_streams: u8,
    pub input_streams: u8,
    pub codec_mask: u16,
    pub corb_rirb_ok: bool,
    pub stream_running: bool,
    pub verbs_sent: u32,
}

impl HdaInfo {
    pub const ABSENT: Self = Self {
        present: false,
        version_major: 0,
        version_minor: 0,
        output_streams: 0,
        input_streams: 0,
        codec_mask: 0,
        corb_rirb_ok: false,
        stream_running: false,
        verbs_sent: 0,
    };
}

#[repr(C)]
struct BdlEntry {
    addr: u64,
    len: u32,
    ioc: u32,
}

struct HdaDriver {
    pcm_va: usize,
    osd_va: usize,
    write_pos: usize,
    info: HdaInfo,
}

static HDA_LOCK: AtomicBool = AtomicBool::new(false);
static mut HDA_DRV: Option<HdaDriver> = None;

fn lock_hda() {
    while HDA_LOCK
        .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        core::hint::spin_loop();
    }
}

fn unlock_hda() {
    HDA_LOCK.store(false, Ordering::Release);
}

pub fn init() -> HdaInfo {
    lock_hda();
    let res = init_inner();
    unlock_hda();
    res
}

fn init_inner() -> HdaInfo {
    let Some(dev) = pci::devices()
        .iter()
        .copied()
        .find(|d| d.class_code == 0x04 && d.subclass == 0x03)
    else {
        return HdaInfo::ABSENT;
    };
    let bar0 = dev.bars[0];
    if bar0 < 0x1000 {
        return HdaInfo::ABSENT;
    }
    pci::enable_bus_master(&dev);
    let Some(mmio_va) = ensure_hhdm_mapped(bar0, 0x4000, true) else {
        return HdaInfo::ABSENT;
    };
        let Some((bdl_pa, bdl_va)) = alloc_dma_page() else { return HdaInfo::ABSENT; };
        let Some((pcm_pa, pcm_va)) = alloc_dma_page() else { return HdaInfo::ABSENT; };
        let Some((corb_pa, corb_va)) = alloc_dma_page() else { return HdaInfo::ABSENT; };
        let Some((rirb_pa, _rirb_va)) = alloc_dma_page() else { return HdaInfo::ABSENT; };

    unsafe {
        // Assert Controller Reset (GCTL.CRST = 1)
        let gctl = ptr::read_volatile((mmio_va + REG_GCTL) as *const u32);
        ptr::write_volatile((mmio_va + REG_GCTL) as *mut u32, gctl | 1);
        for _ in 0..5_000_000u32 {
            if (ptr::read_volatile((mmio_va + REG_GCTL) as *const u32) & 1) != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        for _ in 0..100_000u32 {
            core::hint::spin_loop();
        }

        let gcap = ptr::read_volatile((mmio_va + REG_GCAP) as *const u16);
        let vmin = ptr::read_volatile((mmio_va + REG_VMIN) as *const u8);
        let vmaj = ptr::read_volatile((mmio_va + REG_VMAJ) as *const u8);
        let statests = ptr::read_volatile((mmio_va + REG_STATESTS) as *const u16);
        let oss = ((gcap >> 12) & 0x0F) as u8;
        let iss = ((gcap >> 8) & 0x0F) as u8;

        // Provision & start CORB (0x40..0x4E) & RIRB (0x50..0x5E) DMA rings
        ptr::write_volatile((mmio_va + 0x4C) as *mut u8, 0); // CORBCTL stop
        ptr::write_volatile((mmio_va + 0x5C) as *mut u8, 0); // RIRBCTL stop
        ptr::write_volatile((mmio_va + 0x40) as *mut u32, corb_pa as u32);
        ptr::write_volatile((mmio_va + 0x44) as *mut u32, (corb_pa >> 32) as u32);
        ptr::write_volatile((mmio_va + 0x48) as *mut u16, 0); // CORBWP = 0
        // Intel HDA 1.0a §3.3.21 CORBRP reset handshake: set RST=1, wait ack, clear RST=0, wait ack.
        ptr::write_volatile((mmio_va + 0x4A) as *mut u16, 1 << 15);
        for _ in 0..50_000u32 {
            if (ptr::read_volatile((mmio_va + 0x4A) as *const u16) & (1 << 15)) != 0 {
                break;
            }
            core::hint::spin_loop();
        }
        ptr::write_volatile((mmio_va + 0x4A) as *mut u16, 0);
        for _ in 0..50_000u32 {
            if (ptr::read_volatile((mmio_va + 0x4A) as *const u16) & (1 << 15)) == 0 {
                break;
            }
            core::hint::spin_loop();
        }
        ptr::write_volatile((mmio_va + 0x50) as *mut u32, rirb_pa as u32);
        ptr::write_volatile((mmio_va + 0x54) as *mut u32, (rirb_pa >> 32) as u32);
        ptr::write_volatile((mmio_va + 0x58) as *mut u16, 1 << 15); // RIRBWP reset
        ptr::write_volatile((mmio_va + 0x5A) as *mut u16, 1); // RINTCNT = 1
        ptr::write_volatile((mmio_va + 0x4C) as *mut u8, 0x02); // CORBCTL.RUN
        ptr::write_volatile((mmio_va + 0x5C) as *mut u8, 0x02); // RIRBCTL.RUN
        let corb_rirb_ok = (ptr::read_volatile((mmio_va + 0x4C) as *const u8) & 0x02) != 0;

        // Send standard HDA codec init verbs via CORB (Power D0 + Stream Tag 1 + Unmute DAC/Pin)
        let mut verbs_sent = 0u32;
        if corb_rirb_ok {
            let codec_addr: u32 = if statests != 0 { statests.trailing_zeros() } else { 0 };
            let verbs: [u32; 6] = [
                (codec_addr << 28) | (0x00 << 20) | 0xF0000, // Root GET_PARAMETER(VendorID)
                (codec_addr << 28) | (0x01 << 20) | 0x70500, // AFG SET_POWER_STATE(D0)
                (codec_addr << 28) | (0x02 << 20) | 0x70610, // DAC SET_STREAM_CHANNEL(tag=1,ch=0)
                (codec_addr << 28) | (0x02 << 20) | 0x3B07F, // DAC SET_AMP_GAIN_MUTE(out,unmute,max)
                (codec_addr << 28) | (0x03 << 20) | 0x70740, // Output Pin Widget OUT_EN
                (codec_addr << 28) | (0x03 << 20) | 0x70C02, // Output Pin Widget EAPD enable
            ];
            let corb_entries = corb_va as *mut u32;
            for (i, &v) in verbs.iter().enumerate() {
                ptr::write_volatile(corb_entries.add(i + 1), v);
                verbs_sent += 1;
            }
            fence(Ordering::SeqCst);
            ptr::write_volatile((mmio_va + 0x48) as *mut u16, verbs.len() as u16); // CORBWP
            for _ in 0..50_000u32 {
                if (ptr::read_volatile((mmio_va + 0x4A) as *const u16) & 0xFF) == verbs.len() as u16 {
                    break;
                }
                core::hint::spin_loop();
            }
        }

        // Provision 2-entry BDL pointing to 2x2048-byte PCM halves inside `pcm_pa`
        let bdl = bdl_va as *mut BdlEntry;
        ptr::write_volatile(bdl, BdlEntry { addr: pcm_pa, len: 2048, ioc: 0 });
        ptr::write_volatile(bdl.add(1), BdlEntry { addr: pcm_pa + 2048, len: 2048, ioc: 0 });
        fence(Ordering::SeqCst);

        // Configure Output Stream 0 (`0x80 + iss * 0x20`), assign Stream Tag 1 & start `SD0CTL.RUN`!
        let mut stream_running = false;
        let mut osd_va = 0usize;
        if oss > 0 {
            let osd = mmio_va + 0x80 + (iss as usize) * 0x20;
            osd_va = osd;
            ptr::write_volatile(osd as *mut u32, 0); // Stop stream
            ptr::write_volatile((osd + 0x08) as *mut u32, 4096); // CBL
            ptr::write_volatile((osd + 0x0C) as *mut u16, 1); // LVI (2 entries - 1)
            ptr::write_volatile((osd + 0x12) as *mut u16, 0x0011); // 48kHz, 16-bit, 2ch
            ptr::write_volatile((osd + 0x18) as *mut u32, bdl_pa as u32);
            ptr::write_volatile((osd + 0x1C) as *mut u32, (bdl_pa >> 32) as u32);
            fence(Ordering::SeqCst);
            // Set Stream Tag = 1 (bits 23:20) + RUN = 1 (bit 1)
            ptr::write_volatile(osd as *mut u32, (1 << 20) | 0x02);
            for _ in 0..50_000u32 {
                if (ptr::read_volatile(osd as *const u32) & 0x02) != 0 {
                    stream_running = true;
                    break;
                }
                core::hint::spin_loop();
            }
        }

        let info = HdaInfo {
            present: true,
            version_major: vmaj,
            version_minor: vmin,
            output_streams: oss,
            input_streams: iss,
            codec_mask: statests,
            corb_rirb_ok,
            stream_running,
            verbs_sent,
        };
        HDA_DRV = Some(HdaDriver { pcm_va, osd_va, write_pos: 0, info });
        info
    }
}

pub fn write_pcm_samples(samples: &[i16]) -> usize {
    lock_hda();
    let n = unsafe {
        if let Some(drv) = (*core::ptr::addr_of_mut!(HDA_DRV)).as_mut() {
            const RING_SAMPLES: usize = 2048;
            let count = samples.len().min(RING_SAMPLES);
            // Sync write cursor ahead of hardware LPIB DMA position when ring was idle.
            if drv.osd_va != 0 {
                let lpib_samples = ((ptr::read_volatile((drv.osd_va + 0x04) as *const u32) as usize) / 2) % RING_SAMPLES;
                if drv.write_pos == lpib_samples {
                    drv.write_pos = (lpib_samples + 128) % RING_SAMPLES;
                }
            }
            let first = count.min(RING_SAMPLES - drv.write_pos);
            let dst_base = drv.pcm_va as *mut i16;
            ptr::copy_nonoverlapping(samples.as_ptr(), dst_base.add(drv.write_pos), first);
            if count > first {
                ptr::copy_nonoverlapping(samples.as_ptr().add(first), dst_base, count - first);
            }
            drv.write_pos = (drv.write_pos + count) % RING_SAMPLES;
            fence(Ordering::SeqCst);
            count
        } else {
            0
        }
    };
    unlock_hda();
    n
}

pub fn info() -> HdaInfo {
    lock_hda();
    let out = unsafe {
        (*core::ptr::addr_of!(HDA_DRV))
            .as_ref()
            .map_or(HdaInfo::ABSENT, |d| d.info)
    };
    unlock_hda();
    out
}
