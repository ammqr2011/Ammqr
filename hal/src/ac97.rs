// SPDX-License-Identifier: GPL-3.0-only

//! Intel ICH AC'97 PCI Audio Controller Driver (`class=0x04, subclass=0x01`, `ammqr-hal::ac97`).
//!
//! Ported from Ammqr OS v1 (`kernel/frame/src/arch/x86_64/ac97.rs`) to complement
//! `audio_hda` on legacy x86_64 motherboards & QEMU `-device AC97`.
//! Drives 48 kHz 16-bit signed stereo PCM through the PCI I/O Buffer Descriptor List (BDL).

use core::sync::atomic::{AtomicBool, Ordering, fence};

use crate::pci;

#[derive(Clone, Copy, Debug)]
pub struct Ac97Info {
    pub present: bool,
    pub sample_rate: u32,
    pub channels: u8,
    pub volume: u8,
    pub buffers_submitted: u64,
}

impl Ac97Info {
    pub const ABSENT: Self = Self {
        present: false,
        sample_rate: 48_000,
        channels: 2,
        volume: 80,
        buffers_submitted: 0,
    };
}

#[cfg(target_arch = "x86_64")]
mod hw {
    use super::*;
    use crate::mm::alloc_dma_page;

    const NAM_RESET: u16 = 0x00;
    const NAM_MASTER_VOL: u16 = 0x02;
    const NAM_PCM_OUT_VOL: u16 = 0x18;
    const NAM_EXT_AUDIO_ID: u16 = 0x28;
    const NAM_EXT_AUDIO_CTRL: u16 = 0x2A;
    const NAM_PCM_FRONT_RATE: u16 = 0x2C;

    const NABM_PO_BDBAR: u16 = 0x10;
    const NABM_PO_LVI: u16 = 0x15;
    const NABM_PO_SR: u16 = 0x16;
    const NABM_PO_CR: u16 = 0x1B;
    const NABM_GLOB_CNT: u16 = 0x2C;
    const NABM_GLOB_STA: u16 = 0x30;
    const PO_CR_RPBM: u8 = 1 << 0;
    const PO_CR_RR: u8 = 1 << 1;
    const PO_SR_CLEAR: u16 = 0x1C;
    const BDL_FLAG_BUP: u16 = 1 << 14;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct BdlEntry {
        addr: u32,
        samples: u16,
        flags: u16,
    }

    struct Ac97State {
        nam: u16,
        nabm: u16,
        bdl_phys: u32,
        bdl_virt: usize,
        buf_phys: u32,
        buf_virt: usize,
        info: Ac97Info,
    }

    static LOCK: AtomicBool = AtomicBool::new(false);
    static mut DRV: Option<Ac97State> = None;

    fn lock() {
        while LOCK
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
    }

    fn unlock() {
        LOCK.store(false, Ordering::Release);
    }

    #[inline]
    unsafe fn outb(port: u16, v: u8) {
        unsafe { core::arch::asm!("out dx, al", in("dx") port, in("al") v, options(nomem, nostack, preserves_flags)) };
    }
    #[inline]
    unsafe fn inb(port: u16) -> u8 {
        let v: u8;
        unsafe { core::arch::asm!("in al, dx", out("al") v, in("dx") port, options(nomem, nostack, preserves_flags)) };
        v
    }
    #[inline]
    unsafe fn outw(port: u16, v: u16) {
        unsafe { core::arch::asm!("out dx, ax", in("dx") port, in("ax") v, options(nomem, nostack, preserves_flags)) };
    }
    #[inline]
    unsafe fn inw(port: u16) -> u16 {
        let v: u16;
        unsafe { core::arch::asm!("in ax, dx", out("ax") v, in("dx") port, options(nomem, nostack, preserves_flags)) };
        v
    }
    #[inline]
    unsafe fn outl(port: u16, v: u32) {
        unsafe { core::arch::asm!("out dx, eax", in("dx") port, in("eax") v, options(nomem, nostack, preserves_flags)) };
    }
    #[inline]
    unsafe fn inl(port: u16) -> u32 {
        let v: u32;
        unsafe { core::arch::asm!("in eax, dx", out("eax") v, in("dx") port, options(nomem, nostack, preserves_flags)) };
        v
    }

    pub fn init() -> Ac97Info {
        lock();
        let res = init_inner();
        unlock();
        res
    }

    fn init_inner() -> Ac97Info {
        let Some(dev) = pci::devices()
            .iter()
            .copied()
            .find(|d| (d.class_code == 0x04 && d.subclass == 0x01) || (d.vendor_id == 0x8086 && d.device_id == 0x2415))
        else {
            return Ac97Info::ABSENT;
        };
        let bar0 = dev.bars[0];
        let bar1 = dev.bars[1];
        let nam = (bar0 & 0xFFFC) as u16;
        let nabm = (bar1 & 0xFFFC) as u16;
        if nam == 0 || nabm == 0 {
            return Ac97Info::ABSENT;
        }
        pci::enable_bus_master(&dev);
        let Some((bdl_phys, bdl_virt)) = alloc_dma_page() else {
            return Ac97Info::ABSENT;
        };
        let Some((buf_phys, buf_virt)) = alloc_dma_page() else {
            return Ac97Info::ABSENT;
        };
        if (bdl_phys >> 32) != 0 || (buf_phys >> 32) != 0 {
            return Ac97Info::ABSENT;
        }

        // SAFETY: Exclusive AC'97 PCI BAR0/BAR1 register initialization.
        unsafe {
            outl(nabm + NABM_GLOB_CNT, 0x02);
            for _ in 0..50_000 {
                if inl(nabm + NABM_GLOB_STA) & (1 << 8) != 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            outw(nam + NAM_RESET, 0);
            if inw(nam + NAM_EXT_AUDIO_ID) & 1 != 0 {
                let ctrl = inw(nam + NAM_EXT_AUDIO_CTRL);
                outw(nam + NAM_EXT_AUDIO_CTRL, ctrl | 1);
                outw(nam + NAM_PCM_FRONT_RATE, 48_000);
            }
            outw(nam + NAM_MASTER_VOL, 0x0606);
            outw(nam + NAM_PCM_OUT_VOL, 0x0808);
            outb(nabm + NABM_PO_CR, PO_CR_RR);
            for _ in 0..50_000 {
                if inb(nabm + NABM_PO_CR) & PO_CR_RR == 0 {
                    break;
                }
                core::hint::spin_loop();
            }
            outw(nabm + NABM_PO_SR, PO_SR_CLEAR);

            let info = Ac97Info {
                present: true,
                sample_rate: 48_000,
                channels: 2,
                volume: 80,
                buffers_submitted: 0,
            };
            DRV = Some(Ac97State {
                nam,
                nabm,
                bdl_phys: bdl_phys as u32,
                bdl_virt,
                buf_phys: buf_phys as u32,
                buf_virt,
                info,
            });
            info
        }
    }

    pub fn info() -> Ac97Info {
        lock();
        // SAFETY: Serialized by `LOCK`.
        let r = unsafe { (*(&raw const DRV)).as_ref().map_or(Ac97Info::ABSENT, |d| d.info) };
        unlock();
        r
    }

    pub fn write_pcm_samples(samples: &[i16]) -> bool {
        lock();
        // SAFETY: Serialized by `LOCK`; writes up to 2048 stereo i16 samples into 4 KiB DMA page.
        let ok = unsafe {
            if let Some(d) = (*(&raw mut DRV)).as_mut() {
                let count = samples.len().min(2048) & !1;
                if count == 0 {
                    false
                } else {
                    core::ptr::copy_nonoverlapping(samples.as_ptr(), d.buf_virt as *mut i16, count);
                    let entry = BdlEntry {
                        addr: d.buf_phys,
                        samples: count as u16,
                        flags: BDL_FLAG_BUP,
                    };
                    (d.bdl_virt as *mut BdlEntry).write_volatile(entry);
                    fence(Ordering::SeqCst);
                    outl(d.nabm + NABM_PO_BDBAR, d.bdl_phys);
                    outw(d.nabm + NABM_PO_SR, PO_SR_CLEAR);
                    outb(d.nabm + NABM_PO_LVI, 0);
                    outb(d.nabm + NABM_PO_CR, PO_CR_RPBM);
                    d.info.buffers_submitted += 1;
                    let _ = d.nam;
                    true
                }
            } else {
                false
            }
        };
        unlock();
        ok
    }
}

#[cfg(not(target_arch = "x86_64"))]
mod hw {
    use super::*;
    pub fn init() -> Ac97Info {
        let _ = (AtomicBool::new(false), Ordering::Relaxed, fence, pci::devices);
        Ac97Info::ABSENT
    }
    pub fn info() -> Ac97Info {
        Ac97Info::ABSENT
    }
    pub fn write_pcm_samples(_samples: &[i16]) -> bool {
        false
    }
}

pub fn init() -> Ac97Info {
    hw::init()
}

pub fn info() -> Ac97Info {
    hw::info()
}

pub fn write_pcm_samples(samples: &[i16]) -> bool {
    hw::write_pcm_samples(samples)
}
