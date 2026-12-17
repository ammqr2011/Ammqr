// SPDX-License-Identifier: GPL-3.0-only

//! AArch64 EL1 exception vector table (`VBAR_EL1`) with full IRQ register save/
//! restore & GIC dispatch, `ESR_EL1`/`FAR_EL1` diagnostics, `CNTVCT_EL0`, and
//! FP stack walking.

use core::arch::{asm, global_asm};
use core::sync::atomic::{AtomicBool, Ordering};

use ammqr_abi::ArchId;

use crate::CpuInfo;

static HAS_RNDR: AtomicBool = AtomicBool::new(false);

static mut CPU_INFO: CpuInfo = CpuInfo {
    arch: ArchId::AArch64,
    vendor: *b"ARM64-EL1\0\0\0\0\0\0\0",
    has_hw_rng: false,
    has_simd: true, // ASIMD/NEON mandatory in ARMv8-A
    has_nx: true,   // PXN/UXN mandatory in ARMv8-A
    has_invariant_timer: true,
    timer_freq_hz: 0,
};

global_asm!(
    r#"
.section .text.vectors, "ax"
.balign 2048
.global __ammqr_aarch64_vectors
__ammqr_aarch64_vectors:
    // Current EL with SP0
    .balign 128
    b __ammqr_el1_sync
    .balign 128
    b __ammqr_el1_irq
    .balign 128
    b __ammqr_el1_sync
    .balign 128
    b __ammqr_el1_sync
    // Current EL with SPx
    .balign 128
    b __ammqr_el1_sync
    .balign 128
    b __ammqr_el1_irq
    .balign 128
    b __ammqr_el1_sync
    .balign 128
    b __ammqr_el1_sync
    // Lower EL using AArch64
    .balign 128
    b __ammqr_el0_sync
    .balign 128
    b __ammqr_el0_irq
    .balign 128
    b __ammqr_el0_sync
    .balign 128
    b __ammqr_el0_sync
    // Lower EL using AArch32
    .balign 128
    b __ammqr_el1_sync
    .balign 128
    b __ammqr_el1_irq
    .balign 128
    b __ammqr_el1_sync
    .balign 128
    b __ammqr_el1_sync

__ammqr_el0_sync:
    stp x0, x1, [sp, #-16]!
    mov x0, #0
    b __ammqr_el0_trap_common

__ammqr_el0_irq:
    stp x0, x1, [sp, #-16]!
    mov x0, #1
    b __ammqr_el0_trap_common

__ammqr_el1_sync:
    sub sp, sp, #192
    stp x0,  x1,  [sp, #0]
    stp x2,  x3,  [sp, #16]
    stp x4,  x5,  [sp, #32]
    stp x6,  x7,  [sp, #48]
    stp x8,  x9,  [sp, #64]
    stp x10, x11, [sp, #80]
    stp x12, x13, [sp, #96]
    stp x14, x15, [sp, #112]
    stp x16, x17, [sp, #128]
    stp x18, x29, [sp, #144]
    mrs x10, elr_el1
    mrs x11, spsr_el1
    stp x30, x10, [sp, #160]
    str x11,      [sp, #176]
    mrs x9, esr_el1
    lsr x9, x9, #26
    cmp x9, #0x15
    b.ne 2f
    // Real AArch64 SVC #0 syscall trap (num=x8, a0..a3=x0..x3) -> return in x0
    mov x4, x3
    mov x3, x2
    mov x2, x1
    mov x1, x0
    mov x0, x8
    bl __ammqr_aarch64_svc_handler
    str x0, [sp, #0]
    ldr x11,      [sp, #176]
    ldp x30, x10, [sp, #160]
    msr spsr_el1, x11
    msr elr_el1,  x10
    ldp x18, x29, [sp, #144]
    ldp x16, x17, [sp, #128]
    ldp x14, x15, [sp, #112]
    ldp x12, x13, [sp, #96]
    ldp x10, x11, [sp, #80]
    ldp x8,  x9,  [sp, #64]
    ldp x6,  x7,  [sp, #48]
    ldp x4,  x5,  [sp, #32]
    ldp x2,  x3,  [sp, #16]
    ldp x0,  x1,  [sp, #0]
    add sp, sp, #192
    eret
2:
    mrs x0, esr_el1
    mrs x1, elr_el1
    mrs x2, far_el1
    mov x3, sp
    bl __ammqr_aarch64_sync_handler
1:  wfi
    b 1b

__ammqr_el1_irq:
    sub sp, sp, #192
    stp x0,  x1,  [sp, #0]
    stp x2,  x3,  [sp, #16]
    stp x4,  x5,  [sp, #32]
    stp x6,  x7,  [sp, #48]
    stp x8,  x9,  [sp, #64]
    stp x10, x11, [sp, #80]
    stp x12, x13, [sp, #96]
    stp x14, x15, [sp, #112]
    stp x16, x17, [sp, #128]
    stp x18, x29, [sp, #144]
    mrs x10, elr_el1
    mrs x11, spsr_el1
    stp x30, x10, [sp, #160]
    str x11,      [sp, #176]
    bl __ammqr_aarch64_irq_handler
    ldr x11,      [sp, #176]
    ldp x30, x10, [sp, #160]
    msr spsr_el1, x11
    msr elr_el1,  x10
    ldp x18, x29, [sp, #144]
    ldp x16, x17, [sp, #128]
    ldp x14, x15, [sp, #112]
    ldp x12, x13, [sp, #96]
    ldp x10, x11, [sp, #80]
    ldp x8,  x9,  [sp, #64]
    ldp x6,  x7,  [sp, #48]
    ldp x4,  x5,  [sp, #32]
    ldp x2,  x3,  [sp, #16]
    ldp x0,  x1,  [sp, #0]
    add sp, sp, #192
    eret
"#
);

unsafe extern "C" {
    static __ammqr_aarch64_vectors: u8;
}

#[unsafe(no_mangle)]
extern "C" fn __ammqr_aarch64_irq_handler() {
    super::gic::handle_irq();
}

#[unsafe(no_mangle)]
extern "C" fn __ammqr_aarch64_svc_handler(
    num: u64,
    a0: u64,
    a1: u64,
    a2: u64,
    a3: u64,
) -> i64 {
    crate::syscall::dispatch_raw(num, a0, a1, a2, a3)
}

#[unsafe(no_mangle)]
extern "C" fn __ammqr_aarch64_sync_handler(esr: u64, elr: u64, far: u64, sp: u64) -> ! {
    let ec = (esr >> 26) & 0x3F;
    let iss = esr & 0x01FF_FFFF;
    crate::fb_fill_rect(0, 0, 2048, 8, 0xDC2626);
    crate::panic_serial_print(format_args!(
        "\n[FATAL][AArch64] EL1 Synchronous Exception (EC={:#04x}, ISS={:#08x})\n  ELR={:#018x} FAR={:#018x} SP={:#018x}\n",
        ec, iss, elr, far, sp
    ));
    crate::halt_forever();
}

/// Enables EL1/EL0 floating-point and ASIMD/NEON (`CPACR_EL1.FPEN = 0b11`).
pub fn enable_fp_simd() {
    // SAFETY: Standard ARMv8-A `CPACR_EL1` FPEN enable in EL1.
    unsafe {
        let mut cpacr: u64;
        asm!("mrs {}, cpacr_el1", out(reg) cpacr, options(nomem, nostack, preserves_flags));
        cpacr |= 0b11 << 20;
        asm!("msr cpacr_el1, {}", "isb", in(reg) cpacr, options(nomem, nostack, preserves_flags));
    }
}

pub fn init_vectors() {
    // SAFETY: Ensures EL1 uses SP_EL1 (`SPSel = 1`, `EL1h`) before installing
    // the 2048-byte aligned `VBAR_EL1` vector table, preventing null-`SP_EL1`
    // faults on the first IRQ if firmware/Limine entered with `SPSel = 0`.
    unsafe {
        let spsel: u64;
        asm!("mrs {}, spsel", out(reg) spsel, options(nomem, nostack, preserves_flags));
        if (spsel & 1) == 0 {
            asm!(
                "mov x9, sp",
                "msr spsel, #1",
                "mov sp, x9",
                "isb",
                out("x9") _,
                options(nomem, preserves_flags),
            );
        }
        let vbar = &__ammqr_aarch64_vectors as *const u8 as u64;
        asm!(
            "msr vbar_el1, {v}",
            "isb",
            v = in(reg) vbar,
            options(nomem, nostack, preserves_flags),
        );
    }
}

pub fn probe_features() {
    let freq: u64;
    let midr: u64;
    let isar0: u64;
    // SAFETY: System register reads in EL1 have no side effects.
    unsafe {
        asm!("mrs {}, cntfrq_el0", out(reg) freq, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, midr_el1", out(reg) midr, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64isar0_el1", out(reg) isar0, options(nomem, nostack, preserves_flags));
    }
    let has_rndr = ((isar0 >> 60) & 0xF) >= 1;
    HAS_RNDR.store(has_rndr, Ordering::Release);
    let implementer = ((midr >> 24) & 0xFF) as u8;
    let vendor: [u8; 16] = match implementer {
        0x41 => *b"ARM-Ltd\0\0\0\0\0\0\0\0\0",
        0x61 => *b"Apple-Silicon\0\0\0",
        0x51 => *b"Qualcomm\0\0\0\0\0\0\0\0",
        _ => *b"AArch64-Generic\0",
    };

    // SAFETY: Written once during single-core early boot before concurrent reads.
    unsafe {
        CPU_INFO = CpuInfo {
            arch: ArchId::AArch64,
            vendor,
            has_hw_rng: has_rndr,
            has_simd: true,
            has_nx: true,
            has_invariant_timer: true,
            timer_freq_hz: freq,
        };
    }
}

/// Hardware CPU security protections verified/enabled in EL1 (`PXN`, `UXN`, `PAN`).
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuSecurityFeatures {
    pub wp: bool,
    pub smep: bool, // ARM64 PXN on all EL0 PTEs
    pub smap: bool, // ARM64 PAN (Privileged Access Never)
    pub umip: bool, // EL0 system register traps enabled by default on ARMv8
    pub nx: bool,   // ARM64 UXN + PXN
}

/// Verifies/enables ARMv8 EL1 hardware security features (`PXN`/`UXN` leaf attributes + `PAN` probe).
pub fn enable_hw_security_protections() -> CpuSecurityFeatures {
    let mmfr1: u64;
    // SAFETY: Reading `ID_AA64MMFR1_EL1` in EL1 has no side effects.
    unsafe {
        asm!("mrs {}, id_aa64mmfr1_el1", out(reg) mmfr1, options(nomem, nostack, preserves_flags));
    }
    let has_pan = ((mmfr1 >> 20) & 0xF) >= 1;
    if has_pan {
        // Clear SCTLR_EL1.SPAN (bit 23) so entering EL1 automatically sets PSTATE.PAN=1.
        // SAFETY: Standard ARMv8.1+ SCTLR_EL1.SPAN clear when ID_AA64MMFR1_EL1.PAN >= 1.
        unsafe {
            let mut sctlr: u64;
            asm!("mrs {}, sctlr_el1", out(reg) sctlr, options(nomem, nostack, preserves_flags));
            sctlr &= !(1u64 << 23);
            asm!("msr sctlr_el1, {}", "isb", in(reg) sctlr, options(nomem, nostack, preserves_flags));
        }
    }
    CpuSecurityFeatures {
        wp: true,
        smep: true, // Every EL0 leaf page sets PXN (bit 53) in `map_user_4k_in`
        smap: has_pan,
        umip: true, // ARMv8 restricts MRS/MSR of EL1 system registers from EL0
        nx: true,
    }
}

/// Hardware ARMv8.3+ Pointer Authentication (`PAC`) & ARMv8.5+ Branch Target Identification (`BTI`)
/// capability status (XNU `osfmk/arm64/machine_routines.c` equivalent).
#[derive(Clone, Copy, Debug, Default)]
pub struct Arm64PacBtiStatus {
    pub has_pac: bool,
    pub has_bti: bool,
    pub pac_keys_seeded: bool,
}

/// Probes `ID_AA64ISAR1_EL1` (`APA`/`API`) & `ID_AA64PFR1_EL1` (`BT`) for ARM64 PAC/BTI
/// and safely seeds `APIAKey` with hardware entropy when Pointer Authentication is present!
pub fn probe_and_init_pac_bti(entropy_lo: u64, entropy_hi: u64) -> Arm64PacBtiStatus {
    let isar1: u64;
    let pfr1: u64;
    // SAFETY: Reading ARMv8 ID registers in EL1 has no side effects.
    unsafe {
        asm!("mrs {}, id_aa64isar1_el1", out(reg) isar1, options(nomem, nostack, preserves_flags));
        asm!("mrs {}, id_aa64pfr1_el1", out(reg) pfr1, options(nomem, nostack, preserves_flags));
    }
    let apa = (isar1 >> 4) & 0xF;
    let api = (isar1 >> 8) & 0xF;
    let has_pac = apa != 0 || api != 0;
    let has_bti = (pfr1 & 0xF) != 0;
    let mut pac_keys_seeded = false;
    if has_pac {
        // Seed `APIAKeyLo_EL1` (`S3_0_C2_C1_0`) & `APIAKeyHi_EL1` (`S3_0_C2_C1_1`) safely
        // without enabling `SCTLR_EL1.EnIA` retroactively mid-stack-frame (safe on next entry).
        // SAFETY: Valid ARMv8.3+ system register write gated strictly by `ID_AA64ISAR1_EL1`.
        unsafe {
            asm!(
                "msr s3_0_c2_c1_0, {lo}",
                "msr s3_0_c2_c1_1, {hi}",
                "isb",
                lo = in(reg) entropy_lo | 1,
                hi = in(reg) entropy_hi | 1,
                options(nomem, nostack, preserves_flags),
            );
        }
        pac_keys_seeded = true;
    }
    Arm64PacBtiStatus {
        has_pac,
        has_bti,
        pac_keys_seeded,
    }
}

pub fn info() -> CpuInfo {
    // SAFETY: Immutable after `probe_features()`.
    unsafe { CPU_INFO }
}

#[inline]
pub fn cntvct() -> u64 {
    let val: u64;
    // SAFETY: Reading virtual timer counter in EL1 has no side effects.
    unsafe { asm!("mrs {}, cntvct_el0", out(reg) val, options(nomem, nostack, preserves_flags)) };
    val
}

/// Hardware AArch64 `TTBR0_EL1` ASID capability summary (`ID_AA64MMFR0_EL1.ASIDBits`).
#[derive(Clone, Copy, Debug, Default)]
pub struct AsidCapabilities {
    pub asid_16bit: bool,
    pub max_asid: u16,
}

/// Probes `ID_AA64MMFR0_EL1.ASIDBits` and enables 16-bit ASID tagging on `TTBR0_EL1`
/// (`TCR_EL1.A1 = 0`, `TCR_EL1.AS = 1` when supported) for zero-flush EL0 switches.
pub fn enable_asid_support() -> AsidCapabilities {
    let mmfr0: u64;
    // SAFETY: Reading `ID_AA64MMFR0_EL1` and updating `TCR_EL1.A1`/`AS` in EL1.
    unsafe {
        asm!("mrs {}, id_aa64mmfr0_el1", out(reg) mmfr0, options(nomem, nostack, preserves_flags));
    }
    let asid_bits = (mmfr0 >> 4) & 0xF;
    let asid_16bit = asid_bits == 0b0010;
    // SAFETY: `TCR_EL1.A1=0` keeps ASID sourced from TTBR0_EL1; `AS=1` enables 16-bit ASID.
    unsafe {
        let mut tcr: u64;
        asm!("mrs {}, tcr_el1", out(reg) tcr, options(nomem, nostack, preserves_flags));
        tcr &= !(1u64 << 22); // A1 = 0 (TTBR0_EL1 defines ASID)
        if asid_16bit {
            tcr |= 1u64 << 36; // AS = 1 (16-bit ASID)
        }
        asm!(
            "msr tcr_el1, {t}",
            "isb",
            t = in(reg) tcr,
            options(nomem, nostack, preserves_flags),
        );
    }
    AsidCapabilities {
        asid_16bit,
        max_asid: if asid_16bit { 65_535 } else { 255 },
    }
}

/// Switches `TTBR0_EL1` with a hardware ASID tag (`bits 63:48`) WITHOUT flushing TLB!
#[inline]
pub fn write_ttbr0_asid(root_phys: u64, asid: u16) {
    let val = ((asid as u64) << 48) | (root_phys & 0x0000_FFFF_FFFF_F000);
    // SAFETY: Installing valid 4 KiB-aligned TTBR0_EL1 root tagged with ASID.
    unsafe {
        asm!(
            "msr ttbr0_el1, {v}",
            "isb",
            v = in(reg) val,
            options(nomem, nostack, preserves_flags),
        );
    }
}

/// Targeted inner-shareable TLB invalidation by ASID (`tlbi aside1is`) or `(ASID, VA)` (`tlbi vae1is`).
#[inline]
pub fn tlbi_asid(asid: u16, va: Option<u64>) {
    // SAFETY: Standard ARMv8 inner-shareable targeted TLBI instruction.
    unsafe {
        if let Some(addr) = va {
            let operand = ((asid as u64) << 48) | ((addr >> 12) & 0x0000_0FFF_FFFF_FFFF);
            asm!(
                "dsb ishst",
                "tlbi vae1is, {x}",
                "dsb ish",
                "isb",
                x = in(reg) operand,
                options(nomem, nostack, preserves_flags),
            );
        } else {
            let operand = (asid as u64) << 48;
            asm!(
                "dsb ishst",
                "tlbi aside1is, {x}",
                "dsb ish",
                "isb",
                x = in(reg) operand,
                options(nomem, nostack, preserves_flags),
            );
        }
    }
}

pub fn hw_random_u64() -> Option<u64> {
    if !HAS_RNDR.load(Ordering::Acquire) {
        return None;
    }
    for _ in 0..16 {
        let val: u64;
        let ok: u64;
        // SAFETY: `ID_AA64ISAR0_EL1.RNDR >= 1` verified; `s3_3_c2_c4_0` is ARMv8.5 `RNDR`.
        // Sets NZCV.Z=0 on valid entropy (`cset ok, ne`).
        unsafe {
            asm!(
                "mrs {v}, s3_3_c2_c4_0",
                "cset {ok}, ne",
                v = out(reg) val,
                ok = out(reg) ok,
                options(nomem, nostack),
            );
        }
        if ok != 0 {
            return Some(val);
        }
    }
    None
}

/// Walks the AArch64 X29 frame-pointer chain safely within higher-half addresses.
pub fn walk_stack(out: &mut [u64]) -> usize {
    let mut fp: u64;
    // SAFETY: Reading X29 has no side effects.
    unsafe { asm!("mov {}, x29", out(reg) fp, options(nomem, nostack, preserves_flags)) };
    let mut depth = 0usize;
    while depth < out.len() {
        if fp == 0 || (fp & 0x7) != 0 || fp < 0xFFFF_8000_0000_0000 {
            break;
        }
        // SAFETY: Validated aligned higher-half frame pointer.
        let (next_fp, lr) = unsafe {
            let ptr = fp as *const u64;
            (*ptr, *ptr.add(1))
        };
        if lr == 0 {
            break;
        }
        out[depth] = lr;
        depth += 1;
        if next_fp <= fp {
            break;
        }
        fp = next_fp;
    }
    depth
}
