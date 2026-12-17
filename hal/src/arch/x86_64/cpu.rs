// SPDX-License-Identifier: GPL-3.0-only

//! x86_64 CPU structures: GDT, TSS with dedicated IST1 double-fault stack,
//! CPUID feature detection, MSR/CR accessors, RDRAND/RDSEED, and stack walking.

use core::arch::asm;
use core::sync::atomic::{AtomicBool, Ordering};

use ammqr_abi::ArchId;

use crate::CpuInfo;

pub const KERNEL_CS: u16 = 0x08;
pub const KERNEL_DS: u16 = 0x10;
pub const USER_DS: u16 = 0x18 | 3;
pub const USER_CS: u16 = 0x20 | 3;
pub const TSS_SEL: u16 = 0x28;

pub const MSR_EFER: u32 = 0xC000_0080;
pub const MSR_FS_BASE: u32 = 0xC000_0100;
pub const MSR_GS_BASE: u32 = 0xC000_0101;
pub const MSR_KERNEL_GS_BASE: u32 = 0xC000_0102;

#[repr(C, packed)]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct TaskStateSegment {
    reserved0: u32,
    rsp: [u64; 3],
    reserved1: u64,
    ist: [u64; 7],
    reserved2: u64,
    reserved3: u16,
    iomap_base: u16,
}

impl TaskStateSegment {
    const fn new() -> Self {
        Self {
            reserved0: 0,
            rsp: [0; 3],
            reserved1: 0,
            ist: [0; 7],
            reserved2: 0,
            reserved3: 0,
            iomap_base: core::mem::size_of::<Self>() as u16,
        }
    }
}

#[repr(C, align(16))]
struct AlignedStack<const N: usize>([u8; N]);

const MAX_CPU_SLOTS: usize = crate::cpu_local::MAX_CPUS;

const BASE_GDT: [u64; 7] = [
    0x0000_0000_0000_0000, // 0x00 null
    0x00AF_9A00_0000_FFFF, // 0x08 kernel 64-bit code
    0x00CF_9200_0000_FFFF, // 0x10 kernel data
    0x00CF_F200_0000_FFFF, // 0x18 user data (SYSRET compatible order)
    0x00AF_FA00_0000_FFFF, // 0x20 user 64-bit code
    0,                     // 0x28 TSS low
    0,                     // 0x30 TSS high
];

static mut DOUBLE_FAULT_STACKS: [AlignedStack<8192>; MAX_CPU_SLOTS] =
    [const { AlignedStack([0; 8192]) }; MAX_CPU_SLOTS];
static mut TSS_PER_CPU: [TaskStateSegment; MAX_CPU_SLOTS] =
    [const { TaskStateSegment::new() }; MAX_CPU_SLOTS];
static mut GDT_PER_CPU: [[u64; 7]; MAX_CPU_SLOTS] = [BASE_GDT; MAX_CPU_SLOTS];

static mut CPU_INFO: CpuInfo = CpuInfo {
    arch: ArchId::X86_64,
    vendor: [0; 16],
    has_hw_rng: false,
    has_simd: false,
    has_nx: false,
    has_invariant_timer: false,
    timer_freq_hz: 0,
};
static HAS_RDRAND: AtomicBool = AtomicBool::new(false);
static HAS_RDSEED: AtomicBool = AtomicBool::new(false);
static HAS_PCID: AtomicBool = AtomicBool::new(false);
static PCIDE_ENABLED: AtomicBool = AtomicBool::new(false);
static HAS_INVPCID: AtomicBool = AtomicBool::new(false);

fn install_gdt_tss_for_slot(slot: usize) {
    let idx = slot % MAX_CPU_SLOTS;
    // SAFETY: Each CPU exclusively initializes its own GDT/TSS/IST1 slot with interrupts masked.
    unsafe {
        let ist1_top = (core::ptr::addr_of!(DOUBLE_FAULT_STACKS[idx]) as u64 + 8192) & !0xFu64;
        TSS_PER_CPU[idx].ist[0] = ist1_top;
        TSS_PER_CPU[idx].rsp[0] = crate::percpu::trap_stack_top(idx);

        let tss_base = core::ptr::addr_of!(TSS_PER_CPU[idx]) as u64;
        let tss_limit = (core::mem::size_of::<TaskStateSegment>() - 1) as u64;
        let low = (tss_limit & 0xFFFF)
            | ((tss_base & 0x00FF_FFFF) << 16)
            | (0x89u64 << 40) // Present, 64-bit available TSS
            | (((tss_limit >> 16) & 0xF) << 48)
            | (((tss_base >> 24) & 0xFF) << 56);
        let high = tss_base >> 32;

        GDT_PER_CPU[idx] = BASE_GDT;
        GDT_PER_CPU[idx][5] = low;
        GDT_PER_CPU[idx][6] = high;

        let gdtr = DescriptorTablePointer {
            limit: (core::mem::size_of::<[u64; 7]>() - 1) as u16,
            base: core::ptr::addr_of!(GDT_PER_CPU[idx]) as u64,
        };

        asm!(
            "lgdt [{gdtr}]",
            "push {kcs}",
            "lea rax, [rip + 2f]",
            "push rax",
            "retfq",
            "2:",
            "mov ax, {kds}",
            "mov ds, ax",
            "mov es, ax",
            "mov fs, ax",
            "mov gs, ax",
            "mov ss, ax",
            "ltr {tss:x}",
            gdtr = in(reg) &gdtr,
            kcs = const KERNEL_CS as u64,
            kds = const KERNEL_DS,
            tss = in(reg) TSS_SEL,
            out("rax") _,
        );
    }
}

pub fn init_gdt_tss() {
    install_gdt_tss_for_slot(crate::cpu_local::current_cpu_id());
}

/// Loads a dedicated per-CPU GDT + TSS (`ltr`) on secondary AP cores so every AP
/// can safely run Ring-3 threads and take hardware interrupts/faults independently!
pub fn load_gdt_ap() {
    install_gdt_tss_for_slot(crate::cpu_local::current_cpu_id());
}

fn cpuid(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let (eax, ebx, ecx, edx): (u32, u32, u32, u32);
    // SAFETY: CPUID is always valid on x86_64; RBX is preserved around it.
    unsafe {
        asm!(
            "push rbx",
            "cpuid",
            "mov {ebx_out:e}, ebx",
            "pop rbx",
            inout("eax") leaf => eax,
            inout("ecx") subleaf => ecx,
            ebx_out = out(reg) ebx,
            lateout("edx") edx,
            options(nomem, preserves_flags),
        );
    }
    (eax, ebx, ecx, edx)
}

pub fn probe_features() {
    let (max_leaf, b, c, d) = cpuid(0, 0);
    let mut vendor = [0u8; 16];
    vendor[0..4].copy_from_slice(&b.to_le_bytes());
    vendor[4..8].copy_from_slice(&d.to_le_bytes());
    vendor[8..12].copy_from_slice(&c.to_le_bytes());

    let (_, _, ecx1, edx1) = if max_leaf >= 1 { cpuid(1, 0) } else { (0, 0, 0, 0) };
    let rdrand = (ecx1 & (1 << 30)) != 0;
    let pcid = (ecx1 & (1 << 17)) != 0;
    let sse2 = (edx1 & (1 << 26)) != 0;

    let (_, ebx7, _, _) = if max_leaf >= 7 { cpuid(7, 0) } else { (0, 0, 0, 0) };
    let invpcid = (ebx7 & (1 << 10)) != 0;
    let rdseed = (ebx7 & (1 << 18)) != 0;

    let (max_ext, _, _, _) = cpuid(0x8000_0000, 0);
    let nx = if max_ext >= 0x8000_0001 {
        (cpuid(0x8000_0001, 0).3 & (1 << 20)) != 0
    } else {
        false
    };
    let inv_tsc = if max_ext >= 0x8000_0007 {
        (cpuid(0x8000_0007, 0).3 & (1 << 8)) != 0
    } else {
        false
    };

    HAS_RDRAND.store(rdrand, Ordering::Relaxed);
    HAS_RDSEED.store(rdseed, Ordering::Relaxed);
    HAS_PCID.store(pcid, Ordering::Relaxed);
    HAS_INVPCID.store(invpcid, Ordering::Relaxed);

    // SAFETY: Single-core early boot initialization before any concurrent reader.
    unsafe {
        CPU_INFO = CpuInfo {
            arch: ArchId::X86_64,
            vendor,
            has_hw_rng: rdrand || rdseed,
            has_simd: sse2,
            has_nx: nx,
            has_invariant_timer: inv_tsc,
            timer_freq_hz: 0, // Calibrated in Phase 2 Clocksource
        };
    }
}

pub fn info() -> CpuInfo {
    // SAFETY: `CPU_INFO` is immutable after `probe_features()` during early boot.
    unsafe { CPU_INFO }
}

#[inline]
pub fn rdtsc() -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: RDTSC is always available on x86_64.
    unsafe {
        asm!("rdtsc", out("eax") lo, out("edx") hi, options(nomem, nostack, preserves_flags));
    }
    ((hi as u64) << 32) | (lo as u64)
}

#[inline]
pub fn read_cr2() -> u64 {
    let val: u64;
    // SAFETY: Ring-0 CR2 read has no side effects.
    unsafe { asm!("mov {}, cr2", out(reg) val, options(nomem, nostack, preserves_flags)) };
    val
}

#[inline]
pub fn read_cr3() -> u64 {
    let val: u64;
    // SAFETY: Ring-0 CR3 read has no side effects.
    unsafe { asm!("mov {}, cr3", out(reg) val, options(nomem, nostack, preserves_flags)) };
    val
}

#[inline]
pub fn write_cr3(val: u64) {
    // SAFETY: Caller passes a valid 4 KiB-aligned PML4 physical address sharing kernel higher half.
    unsafe { asm!("mov cr3, {}", in(reg) val, options(nostack, preserves_flags)) };
}

/// Hardware x86_64 PCID / INVPCID capability summary.
#[derive(Clone, Copy, Debug, Default)]
pub struct PcidCapabilities {
    pub pcide_supported: bool,
    pub pcide_enabled: bool,
    pub invpcid_supported: bool,
}

/// Enables hardware `CR4.PCIDE` (bit 17) on the CURRENT CPU when reported by
/// `CPUID.(EAX=1).ECX[17]`. Always updates local `CR4` so secondary SMP AP cores
/// match BSP before any `CR3` `NOFLUSH` load.
pub fn enable_pcid_support() -> PcidCapabilities {
    let supported = HAS_PCID.load(Ordering::Relaxed);
    let invpcid = HAS_INVPCID.load(Ordering::Relaxed);
    let mut enabled = PCIDE_ENABLED.load(Ordering::Relaxed);
    if supported {
        // SAFETY: Ring-0 CR3/CR4 update gated by CPUID PCID support with CR3[11:0] == 0.
        unsafe {
            let mut cr4: u64;
            asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
            if (cr4 & (1 << 17)) == 0 {
                let cr3 = read_cr3();
                if (cr3 & 0xFFF) != 0 {
                    write_cr3(cr3 & !0xFFF);
                }
                cr4 |= 1 << 17; // CR4.PCIDE
                asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack, preserves_flags));
            }
        }
        PCIDE_ENABLED.store(true, Ordering::Release);
        enabled = true;
    }
    PcidCapabilities {
        pcide_supported: supported,
        pcide_enabled: enabled,
        invpcid_supported: invpcid,
    }
}

pub fn pcid_enabled() -> bool {
    PCIDE_ENABLED.load(Ordering::Acquire)
}

/// Loads `CR3` tagged with a 12-bit `pcid` (`1..=4095`). When `CR4.PCIDE` is active
/// and `noflush == true`, sets bit 63 (`NOFLUSH`) to switch address spaces with ZERO
/// TLB flush!
#[inline]
pub fn write_cr3_pcid(root_phys: u64, pcid: u16, noflush: bool) {
    let phys = root_phys & 0x000F_FFFF_FFFF_F000;
    if PCIDE_ENABLED.load(Ordering::Acquire) {
        let mut val = phys | ((pcid as u64) & 0x0FFF);
        if noflush {
            val |= 1u64 << 63;
        }
        write_cr3(val);
    } else {
        write_cr3(phys);
    }
}

#[repr(C, align(16))]
struct InvpcidDescriptor {
    pcid: u64,
    linear_addr: u64,
}

/// Invalidates one linear address (`invpcid type 0`) or all TLB entries for `pcid`
/// (`invpcid type 1`) using hardware `INVPCID` when available, falling back to `invlpg`.
#[inline]
pub fn invpcid_invalidate(pcid: u16, va: Option<u64>) {
    if HAS_INVPCID.load(Ordering::Relaxed) && PCIDE_ENABLED.load(Ordering::Acquire) {
        let (kind, linear_addr) = match va {
            Some(addr) => (0u64, addr & !0xFFF),
            None => (1u64, 0u64),
        };
        let desc = InvpcidDescriptor {
            pcid: (pcid as u64) & 0x0FFF,
            linear_addr,
        };
        // SAFETY: `INVPCID` capability verified via CPUID.(EAX=7,ECX=0).EBX[10].
        unsafe {
            asm!(
                "invpcid {kind}, [{desc}]",
                kind = in(reg) kind,
                desc = in(reg) &desc,
                options(nostack, preserves_flags),
            );
        }
    } else if let Some(addr) = va {
        // SAFETY: Standard x86_64 `invlpg` on canonical linear address.
        unsafe { asm!("invlpg [{}]", in(reg) addr, options(nostack, preserves_flags)) };
    } else {
        let cur = read_cr3() & 0x000F_FFFF_FFFF_F000;
        write_cr3_pcid(cur, pcid, false);
    }
}

/// Updates the current CPU's `TSS.rsp[0]` so Ring-3 -> Ring-0 hardware interrupts/faults
/// switch to THIS core's dedicated kernel trap stack (true SMP-safe!).
pub fn set_tss_rsp0(rsp0: u64) {
    let idx = crate::cpu_local::current_cpu_id() % MAX_CPU_SLOTS;
    // SAFETY: Each CPU exclusively mutates its own `TSS_PER_CPU[idx]` with IRQs masked.
    unsafe {
        TSS_PER_CPU[idx].rsp[0] = rsp0;
    }
}

/// Hardware CPU security protections verified/enabled in Ring-0.
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuSecurityFeatures {
    pub wp: bool,
    pub smep: bool,
    pub smap: bool,
    pub umip: bool,
    pub nx: bool,
}

/// Enables hardware `CR0.WP` (Write-Protect), `CR4.SMEP`, `CR4.SMAP`, and `CR4.UMIP`
/// whenever reported by `CPUID.(EAX=7, ECX=0)`. Because `copy_from_user_in` /
/// `copy_to_user_in` access user frames strictly via HHDM kernel mappings, enabling
/// `SMAP` hard-blocks any accidental Ring-0 dereference of lower-half user pointers.
pub fn enable_hw_security_protections() -> CpuSecurityFeatures {
    let (max_leaf, _, _, _) = cpuid(0, 0);
    let (_, ebx7, ecx7, _) = if max_leaf >= 7 { cpuid(7, 0) } else { (0, 0, 0, 0) };
    let has_smep = (ebx7 & (1 << 7)) != 0;
    let has_smap = (ebx7 & (1 << 20)) != 0;
    let has_umip = (ecx7 & (1 << 2)) != 0;
    let has_nx = info().has_nx;

    // SAFETY: Standard x86_64 Ring-0 CR0/CR4 hardening bits gated by CPUID capability bits.
    unsafe {
        let mut cr0: u64;
        let mut cr4: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 |= 1 << 16; // CR0.WP (Write Protect read-only kernel pages)
        asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack, preserves_flags));

        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        if has_umip {
            cr4 |= 1 << 11; // CR4.UMIP (block SGDT/SIDT/SLDT/SMSW/STR in Ring-3)
        }
        if has_smep {
            cr4 |= 1 << 20; // CR4.SMEP (Supervisor Mode Execution Prevention)
        }
        if has_smap {
            cr4 |= 1 << 21; // CR4.SMAP (Supervisor Mode Access Prevention)
        }
        asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack, preserves_flags));

        if has_nx {
            let efer = rdmsr(MSR_EFER);
            wrmsr(MSR_EFER, efer | (1 << 11)); // IA32_EFER.NXE
        }
    }

    CpuSecurityFeatures {
        wp: true,
        smep: has_smep,
        smap: has_smap,
        umip: has_umip,
        nx: has_nx,
    }
}

/// Enables hardware x87 FPU + SSE/SSE2/FXSR in CR0/CR4 so Ring-3 glibc/libstdc++/btop SIMD works.
pub fn enable_user_sse_fpu() {
    // SAFETY: Standard x86_64 CR0/CR4 configuration enabling SSE/FXSR without trapping user FPU.
    unsafe {
        let mut cr0: u64;
        let mut cr4: u64;
        asm!("mov {}, cr0", out(reg) cr0, options(nomem, nostack, preserves_flags));
        cr0 &= !((1 << 2) | (1 << 3)); // Clear EM (bit 2) and TS (bit 3)
        cr0 |= 1 << 1; // Set MP (bit 1)
        asm!("mov cr0, {}", in(reg) cr0, options(nomem, nostack, preserves_flags));
        asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack, preserves_flags));
        cr4 |= (1 << 9) | (1 << 10); // Set OSFXSR (bit 9) and OSXMMEXCPT (bit 10)
        asm!("mov cr4, {}", in(reg) cr4, options(nomem, nostack, preserves_flags));
    }
}

#[inline]
pub fn rdmsr(msr: u32) -> u64 {
    let (lo, hi): (u32, u32);
    // SAFETY: Caller passes a valid architectural MSR in Ring 0.
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") lo, out("edx") hi, options(nomem, nostack, preserves_flags));
    }
    ((hi as u64) << 32) | (lo as u64)
}

#[inline]
pub fn wrmsr(msr: u32, val: u64) {
    let lo = val as u32;
    let hi = (val >> 32) as u32;
    // SAFETY: Caller passes a valid architectural MSR and value in Ring 0.
    unsafe {
        asm!("wrmsr", in("ecx") msr, in("eax") lo, in("edx") hi, options(nomem, nostack, preserves_flags));
    }
}

#[inline]
pub fn outw(port: u16, val: u16) {
    // SAFETY: Ring-0 HAL I/O port write (used for ACPI/QEMU shutdown).
    unsafe {
        asm!("out dx, ax", in("dx") port, in("ax") val, options(nomem, nostack, preserves_flags));
    }
}

pub fn hw_random_u64() -> Option<u64> {
    if HAS_RDSEED.load(Ordering::Relaxed) {
        for _ in 0..16 {
            let mut val: u64 = 0;
            let ok: u8;
            // SAFETY: CPUID verified RDSEED support.
            unsafe {
                asm!(
                    "rdseed {v}",
                    "setc {ok}",
                    v = out(reg) val,
                    ok = out(reg_byte) ok,
                    options(nomem, nostack),
                );
            }
            if ok != 0 {
                return Some(val);
            }
        }
    }
    if HAS_RDRAND.load(Ordering::Relaxed) {
        for _ in 0..16 {
            let mut val: u64 = 0;
            let ok: u8;
            // SAFETY: CPUID verified RDRAND support.
            unsafe {
                asm!(
                    "rdrand {v}",
                    "setc {ok}",
                    v = out(reg) val,
                    ok = out(reg_byte) ok,
                    options(nomem, nostack),
                );
            }
            if ok != 0 {
                return Some(val);
            }
        }
    }
    None
}

/// Walks the x86_64 RBP frame-pointer chain safely within higher-half kernel addresses.
pub fn walk_stack(out: &mut [u64]) -> usize {
    let mut rbp: u64;
    // SAFETY: Reading RBP has no side effects.
    unsafe { asm!("mov {}, rbp", out(reg) rbp, options(nomem, nostack, preserves_flags)) };
    let mut depth = 0usize;
    while depth < out.len() {
        if rbp == 0 || (rbp & 0x7) != 0 || rbp < 0xFFFF_8000_0000_0000 {
            break;
        }
        // SAFETY: Validated canonical aligned higher-half stack frame pointer.
        let (next_rbp, ret_ip) = unsafe {
            let fp = rbp as *const u64;
            (*fp, *fp.add(1))
        };
        if ret_ip == 0 {
            break;
        }
        out[depth] = ret_ip;
        depth += 1;
        if next_rbp <= rbp {
            break;
        }
        rbp = next_rbp;
    }
    depth
}
