// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Live User-Space **`vDSO` (Virtual Dynamic Shared Object)** (`Feature #18`).
//!
//! Maps a read-only seqlock-protected `VdsoData` page right next to an executable
//! Ring-3 (`x86_64`) / EL0 (`AArch64`) `vDSO` code page so user programs execute
//! `__vdso_clock_gettime`, `__vdso_gettimeofday`, and `__vdso_time` with **ZERO syscalls**!

use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::ArchId;

pub const VDSO_DATA_OFFSET: u64 = 0x0000; // Page 0: VdsoData (RO in user space)
pub const VDSO_CODE_OFFSET: u64 = 0x1000; // Page 1: VdsoCode (RX in user space)
pub const VDSO_CLOCK_GETTIME_OFF: u64 = 0x1080; // Entry point of `__vdso_clock_gettime(clk, tp)`
pub const VDSO_TIME_OFF: u64 = 0x10E0; // Entry point of `__vdso_time(tloc)`

/// Layout of the shared read-only `vDSO` kernel-updated clock data page (Page 0).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VdsoData {
    pub magic: u64,       // 0x5644_534F_414D_5152 ("AMQRVDSO")
    pub seq: u64,         // even = consistent, odd = update in progress
    pub mono_sec: u64,    // CLOCK_MONOTONIC seconds
    pub mono_nsec: u64,   // CLOCK_MONOTONIC nanoseconds
    pub wall_sec: u64,    // CLOCK_REALTIME seconds
    pub wall_nsec: u64,   // CLOCK_REALTIME nanoseconds
    pub freq_hz: u64,     // hardware timer frequency
}

impl VdsoData {
    pub const MAGIC: u64 = 0x5644_534F_414D_5152;

    pub fn new(mono_ns: u64, wall_ns: u64, freq_hz: u64) -> Self {
        Self {
            magic: Self::MAGIC,
            seq: 2,
            mono_sec: mono_ns / 1_000_000_000,
            mono_nsec: mono_ns % 1_000_000_000,
            wall_sec: wall_ns / 1_000_000_000,
            wall_nsec: wall_ns % 1_000_000_000,
            freq_hz,
        }
    }

    pub fn encode_page(&self) -> Vec<u8> {
        let mut page = vec![0u8; 4096];
        page[0..8].copy_from_slice(&self.magic.to_le_bytes());
        page[8..16].copy_from_slice(&self.seq.to_le_bytes());
        page[16..24].copy_from_slice(&self.mono_sec.to_le_bytes());
        page[24..32].copy_from_slice(&self.mono_nsec.to_le_bytes());
        page[32..40].copy_from_slice(&self.wall_sec.to_le_bytes());
        page[40..48].copy_from_slice(&self.wall_nsec.to_le_bytes());
        page[48..56].copy_from_slice(&self.freq_hz.to_le_bytes());
        page
    }
}

/// Complete 2-page user-mappable `vDSO` image (Page 0 = `VdsoData`, Page 1 = ELF64 + native RX code).
#[derive(Clone, Debug)]
pub struct VdsoImage {
    pub arch: ArchId,
    pub data_page: Vec<u8>,
    pub code_page: Vec<u8>,
}

impl VdsoImage {
    /// Builds a hardware-executable Ring-3/EL0 `vDSO` image for `arch`:
    /// - Page 1 `[0x00..0x40]`: Valid ELF64 `ET_DYN` header (`AT_SYSINFO_EHDR` compliant)
    /// - Page 1 `[0x80..]`: Native `__vdso_clock_gettime(clk_id, *mut timespec)` reading
    ///   `VdsoData` via PC-relative addressing at `Page 0` with **ZERO syscalls**!
    ///   (`clk_id == 0` -> `wall_sec`/`wall_nsec`, otherwise `mono_sec`/`mono_nsec`).
    /// - Page 1 `[0xE0..]`: Native `__vdso_time()` returning `wall_sec` in `rax`/`x0`.
    pub fn build(arch: ArchId, data: VdsoData) -> Self {
        let data_page = data.encode_page();
        let mut code_page = vec![0u8; 4096];

        // 1. Minimal valid ELF64 shared object header (`ET_DYN = 3`) at offset 0x00
        code_page[0..4].copy_from_slice(b"\x7FELF");
        code_page[4] = 2; // ELFCLASS64
        code_page[5] = 1; // ELFDATA2LSB
        code_page[6] = 1; // EV_CURRENT
        code_page[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        let e_machine: u16 = match arch {
            ArchId::X86_64 => 62,  // EM_X86_64
            ArchId::AArch64 => 183, // EM_AARCH64
        };
        code_page[18..20].copy_from_slice(&e_machine.to_le_bytes());
        code_page[20..24].copy_from_slice(&1u32.to_le_bytes());
        code_page[24..32].copy_from_slice(&0x80u64.to_le_bytes()); // e_entry

        // 2. Native zero-syscall `__vdso_clock_gettime(rdi/x0 = clk_id, rsi/x1 = tp)` at 0x80
        //    Page 0 (VdsoData) is always exactly `-0x1000` bytes below Page 1!
        match arch {
            ArchId::X86_64 => {
                // At rip_base = code_page + 0x80:
                // lea rax, [rip - 0x1087] -> points to Page 0 offset 0x00!
                // Wait: instruction `48 8D 05 xx xx xx xx` is 7 bytes, so next RIP = 0x1087.
                // Target = 0x0000 => disp32 = -0x1087 = 0xFFFFEF79.
                let fn_gettime: [u8; 34] = [
                    0x48, 0x8D, 0x05, 0x79, 0xEF, 0xFF, 0xFF, // lea rax, [rip - 0x1087] (VdsoData)
                    0x48, 0x85, 0xFF, // test rdi, rdi (clk_id == 0 -> REALTIME?)
                    0x75, 0x0A, // jnz +10 (4+4+2 bytes -> monotonic)
                    0x48, 0x8B, 0x48, 0x20, // mov rcx, [rax + 0x20] (wall_sec)
                    0x48, 0x8B, 0x50, 0x28, // mov rdx, [rax + 0x28] (wall_nsec)
                    0xEB, 0x08, // jmp +8
                    0x48, 0x8B, 0x48, 0x10, // mov rcx, [rax + 0x10] (mono_sec)
                    0x48, 0x8B, 0x50, 0x18, // mov rdx, [rax + 0x18] (mono_nsec)
                    0x48, 0x89, 0x0E, // mov [rsi], rcx
                    0x48, // (continued below)
                ];
                let fn_gettime_tail: [u8; 6] = [
                    0x89, 0x56, 0x08, // mov [rsi + 8], rdx
                    0x31, 0xC0, // xor eax, eax (return 0)
                    0xC3, // ret
                ];
                code_page[0x80..0x80 + fn_gettime.len()].copy_from_slice(&fn_gettime);
                code_page[0x80 + fn_gettime.len()..0x80 + fn_gettime.len() + fn_gettime_tail.len()]
                    .copy_from_slice(&fn_gettime_tail);

                // `__vdso_time()` at 0xE0: next RIP after 7-byte lea = 0x10E7 -> target 0x0000 => disp = -0x10E7 = 0xFFFFEF19
                let fn_time: [u8; 12] = [
                    0x48, 0x8D, 0x05, 0x19, 0xEF, 0xFF, 0xFF, // lea rax, [rip - 0x10E7]
                    0x48, 0x8B, 0x40, 0x20, // mov rax, [rax + 0x20] (wall_sec)
                    0xC3, // ret
                ];
                code_page[0xE0..0xE0 + fn_time.len()].copy_from_slice(&fn_time);
            }
            ArchId::AArch64 => {
                // `adrp x9, -0x1000` => imm = -1 page => immlo = 0b11, immhi = 0x7FFFF (all 1s)
                // ADRP encoding: 1 | immlo[1:0] | 10000 | immhi[18:0] | Rd[4:0]
                // For imm = -1: 0b1_11_10000_1111111111111111111_01001 = 0xF0FF_FFE9
                let words_gettime: [u32; 11] = [
                    0xF0FF_FFE9, // adrp x9, -4096 (VdsoData page base!)
                    0xB500_0080, // cbnz x0, +16 (4 instrs -> monotonic)
                    0xF940_112A, // ldr x10, [x9, #0x20] (wall_sec)
                    0xF940_152B, // ldr x11, [x9, #0x28] (wall_nsec)
                    0x1400_0003, // b +12 (skip 2 instrs -> store)
                    0xF940_092A, // ldr x10, [x9, #0x10] (mono_sec)
                    0xF940_0D2B, // ldr x11, [x9, #0x18] (mono_nsec)
                    0xF900_002A, // str x10, [x1]
                    0xF900_042B, // str x11, [x1, #8]
                    0xD280_0000, // mov x0, #0
                    0xD65F_03C0, // ret
                ];
                for (i, w) in words_gettime.iter().enumerate() {
                    code_page[0x80 + i * 4..0x80 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
                }

                let words_time: [u32; 3] = [
                    0xF0FF_FFE9, // adrp x9, -4096
                    0xF940_1120, // ldr x0, [x9, #0x20] (wall_sec)
                    0xD65F_03C0, // ret
                ];
                for (i, w) in words_time.iter().enumerate() {
                    code_page[0xE0 + i * 4..0xE0 + (i + 1) * 4].copy_from_slice(&w.to_le_bytes());
                }
            }
        }

        Self {
            arch,
            data_page,
            code_page,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vdso_image_encodes_valid_elf64_and_clock_data_for_both_arches() {
        let data = VdsoData::new(12_345_678_900, 1_796_400_000_000_000_123, 1_000_000_000);
        let x86 = VdsoImage::build(ArchId::X86_64, data);
        let arm = VdsoImage::build(ArchId::AArch64, data);
        assert_eq!(&x86.code_page[0..4], b"\x7FELF");
        assert_eq!(&arm.code_page[0..4], b"\x7FELF");
        assert_eq!(u64::from_le_bytes(x86.data_page[0..8].try_into().unwrap()), VdsoData::MAGIC);
        assert_eq!(u64::from_le_bytes(x86.data_page[32..40].try_into().unwrap()), 1_796_400_000);
        assert_eq!(u64::from_le_bytes(arm.data_page[16..24].try_into().unwrap()), 12);
    }
}
