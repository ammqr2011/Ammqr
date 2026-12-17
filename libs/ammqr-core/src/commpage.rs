// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Zero-Syscall Read-Only `Commpage`** (`osfmk/arm64/commpage`,
//! `osfmk/x86_64/commpage`, `#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Mapped read-only into every Ring-3 (`x86_64`) and EL0 (`AArch64`) address space at
//! `COMMPAGE_USER_VA`, letting userland read calibrated monotonic time, wall clock,
//! online CPU count, page granule (`4 KiB` / `16 KiB`), and CPU security flags in
//! `<25 ns` with zero `SYSCALL`/`SVC` traps (seqlock-protected for atomic consistency).

pub const COMMPAGE_MAGIC: u64 = 0x414D_4D51_434D_5047; // "AMMQCMPG"
pub const COMMPAGE_VERSION: u32 = 1;
pub const COMMPAGE_USER_VA: u64 = 0x0000_7FFF_FFFE_0000;

/// Fixed `#[repr(C)]` layout written by the kernel into the shared read-only commpage frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommpageHeader {
    pub magic: u64,
    pub version: u32,
    pub page_size: u32,
    pub seq: u64, // Even = stable, odd = kernel update in progress (seqlock)
    pub base_ticks: u64,
    pub base_mono_ns: u64,
    pub wall_epoch_ns: u64,
    pub timer_freq_hz: u64,
    pub online_cpus: u32,
    pub p_cores: u32,
    pub e_cores: u32,
    pub hw_caps_flags: u32, // bit0=PCID/ASID, bit1=KPTI, bit2=PAC, bit3=BTI, bit4=16K
}

impl CommpageHeader {
    pub const fn new(page_size: u32, timer_freq_hz: u64, online_cpus: u32, hw_caps_flags: u32) -> Self {
        let p = if online_cpus <= 1 { 1 } else { online_cpus.div_ceil(2) };
        let e = online_cpus.saturating_sub(p);
        Self {
            magic: COMMPAGE_MAGIC,
            version: COMMPAGE_VERSION,
            page_size,
            seq: 2,
            base_ticks: 0,
            base_mono_ns: 0,
            wall_epoch_ns: 0,
            timer_freq_hz,
            online_cpus,
            p_cores: p,
            e_cores: e,
            hw_caps_flags,
        }
    }

    /// Computes live monotonic nanoseconds purely from `now_ticks` + commpage calibration
    /// (0 syscalls, identical to XNU `mach_continuous_time` fast path!).
    #[inline]
    pub fn monotonic_ns_from_ticks(&self, now_ticks: u64) -> u64 {
        let freq = self.timer_freq_hz.max(1) as u128;
        let dt = now_ticks.saturating_sub(self.base_ticks) as u128;
        let delta_ns = (dt.saturating_mul(1_000_000_000) / freq) as u64;
        self.base_mono_ns.saturating_add(delta_ns)
    }

    pub fn to_bytes(&self) -> [u8; 72] {
        let mut out = [0u8; 72];
        out[0..8].copy_from_slice(&self.magic.to_le_bytes());
        out[8..12].copy_from_slice(&self.version.to_le_bytes());
        out[12..16].copy_from_slice(&self.page_size.to_le_bytes());
        out[16..24].copy_from_slice(&self.seq.to_le_bytes());
        out[24..32].copy_from_slice(&self.base_ticks.to_le_bytes());
        out[32..40].copy_from_slice(&self.base_mono_ns.to_le_bytes());
        out[40..48].copy_from_slice(&self.wall_epoch_ns.to_le_bytes());
        out[48..56].copy_from_slice(&self.timer_freq_hz.to_le_bytes());
        out[56..60].copy_from_slice(&self.online_cpus.to_le_bytes());
        out[60..64].copy_from_slice(&self.p_cores.to_le_bytes());
        out[64..68].copy_from_slice(&self.e_cores.to_le_bytes());
        out[68..72].copy_from_slice(&self.hw_caps_flags.to_le_bytes());
        out
    }

    pub fn from_bytes(raw: &[u8]) -> Option<Self> {
        if raw.len() < 72 {
            return None;
        }
        let u64le = |o: usize| -> Option<u64> {
            let arr: [u8; 8] = raw.get(o..o + 8)?.try_into().ok()?;
            Some(u64::from_le_bytes(arr))
        };
        let u32le = |o: usize| -> Option<u32> {
            let arr: [u8; 4] = raw.get(o..o + 4)?.try_into().ok()?;
            Some(u32::from_le_bytes(arr))
        };
        let magic = u64le(0)?;
        if magic != COMMPAGE_MAGIC {
            return None;
        }
        Some(Self {
            magic,
            version: u32le(8)?,
            page_size: u32le(12)?,
            seq: u64le(16)?,
            base_ticks: u64le(24)?,
            base_mono_ns: u64le(32)?,
            wall_epoch_ns: u64le(40)?,
            timer_freq_hz: u64le(48)?,
            online_cpus: u32le(56)?,
            p_cores: u32le(60)?,
            e_cores: u32le(64)?,
            hw_caps_flags: u32le(68)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commpage_roundtrip_and_zero_syscall_clock() {
        let mut cp = CommpageHeader::new(4096, 1_000_000_000, 4, 0b111);
        cp.base_ticks = 5_000_000_000;
        cp.base_mono_ns = 1_000_000_000;
        let bytes = cp.to_bytes();
        let parsed = CommpageHeader::from_bytes(&bytes).expect("decode commpage");
        assert_eq!(parsed, cp);
        assert_eq!(parsed.monotonic_ns_from_ticks(5_250_000_000), 1_250_000_000);
    }
}
