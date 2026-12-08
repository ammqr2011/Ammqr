// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real Hardware Ring-3 (`x86_64`) & EL0 (`AArch64`) User-Mode
//! Execution Trampoline with Full 6-Arg Linux Syscall Capture, Per-Thread
//! Hardware FPU/SSE2 (`FXSAVE`/`FXRSTOR`) & NEON (`Q0..Q31`) Context Save,
//! TLS (`MSR_FS_BASE` / `TPIDR_EL0`), Page-Fault Reflection, and Timer IRQ
//! Preemption Bounce.
//!
//! Confines 100% of privilege-transition assembly inside `ammqr-hal` so
//! `kernel/src/linux_exec/` remains `#![forbid(unsafe_code)]`.

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserTrapReason {
    Syscall,
    PageFault { addr: u64, err: u64 },
    TimerIrq,
    Exception { vector: u64, err: u64, addr: u64 },
}

static IN_USER_MODE: AtomicBool = AtomicBool::new(false);
static ACTIVE_REGS_PTR: AtomicUsize = AtomicUsize::new(0);
static KERNEL_SAVED_RSP: AtomicU64 = AtomicU64::new(0);
static TRAP_KIND: AtomicU64 = AtomicU64::new(0); // 1=Syscall, 2=PF, 3=TimerIrq, 4=Exception
static TRAP_A: AtomicU64 = AtomicU64::new(0);
static TRAP_B: AtomicU64 = AtomicU64::new(0);
static TRAP_C: AtomicU64 = AtomicU64::new(0);

#[inline]
pub fn is_active() -> bool {
    IN_USER_MODE.load(Ordering::Acquire)
}

fn read_trap_reason() -> UserTrapReason {
    match TRAP_KIND.load(Ordering::Acquire) {
        1 => UserTrapReason::Syscall,
        2 => UserTrapReason::PageFault {
            addr: TRAP_A.load(Ordering::Relaxed),
            err: TRAP_B.load(Ordering::Relaxed),
        },
        3 => UserTrapReason::TimerIrq,
        _ => UserTrapReason::Exception {
            vector: TRAP_A.load(Ordering::Relaxed),
            err: TRAP_B.load(Ordering::Relaxed),
            addr: TRAP_C.load(Ordering::Relaxed),
        },
    }
}

fn store_trap_reason(reason: UserTrapReason) {
    match reason {
        UserTrapReason::Syscall => {
            TRAP_KIND.store(1, Ordering::Release);
        }
        UserTrapReason::PageFault { addr, err } => {
            TRAP_A.store(addr, Ordering::Relaxed);
            TRAP_B.store(err, Ordering::Relaxed);
            TRAP_KIND.store(2, Ordering::Release);
        }
        UserTrapReason::TimerIrq => {
            TRAP_KIND.store(3, Ordering::Release);
        }
        UserTrapReason::Exception { vector, err, addr } => {
            TRAP_A.store(vector, Ordering::Relaxed);
            TRAP_B.store(err, Ordering::Relaxed);
            TRAP_C.store(addr, Ordering::Relaxed);
            TRAP_KIND.store(4, Ordering::Release);
        }
    }
}

// =============================================================================
// x86_64 REAL RING-3 IMPLEMENTATION
// =============================================================================

#[cfg(target_arch = "x86_64")]
mod arch_um {
    use core::arch::{asm, global_asm};
    use core::sync::atomic::Ordering;

    use super::{
        ACTIVE_REGS_PTR, IN_USER_MODE, KERNEL_SAVED_RSP, TRAP_KIND, UserTrapReason,
        read_trap_reason, store_trap_reason,
    };
    use crate::arch::x86_64::cpu::{
        MSR_EFER, MSR_FS_BASE, MSR_GS_BASE, MSR_KERNEL_GS_BASE, USER_CS, USER_DS,
        enable_user_sse_fpu, rdmsr, set_tss_rsp0, wrmsr,
    };
    use crate::arch::x86_64::idt::InterruptFrame;

    const MSR_STAR: u32 = 0xC000_0081;
    const MSR_LSTAR: u32 = 0xC000_0082;
    const MSR_SFMASK: u32 = 0xC000_0084;

    #[repr(C, align(16))]
    #[derive(Clone)]
    pub struct UserRegs {
        pub rax: u64,     // 0x00
        pub rbx: u64,     // 0x08
        pub rcx: u64,     // 0x10
        pub rdx: u64,     // 0x18
        pub rsi: u64,     // 0x20
        pub rdi: u64,     // 0x28
        pub rbp: u64,     // 0x30
        pub rsp: u64,     // 0x38
        pub r8: u64,      // 0x40
        pub r9: u64,      // 0x48
        pub r10: u64,     // 0x50
        pub r11: u64,     // 0x58
        pub r12: u64,     // 0x60
        pub r13: u64,     // 0x68
        pub r14: u64,     // 0x70
        pub r15: u64,     // 0x78
        pub rip: u64,     // 0x80
        pub rflags: u64,  // 0x88
        pub fs_base: u64, // 0x90 (Linux TLS / glibc)
        pub gs_base: u64, // 0x98 (Windows x64 TEB / ARCH_SET_GS)
        pub fpu: [u8; 512], // 0xA0 (16-byte aligned FXSAVE area)
    }

    impl Default for UserRegs {
        fn default() -> Self {
            Self::new()
        }
    }

    impl UserRegs {
        pub fn new() -> Self {
            let mut fpu = [0u8; 512];
            // Initialize x87 FCW = 0x037F and SSE MXCSR = 0x1F80 (all FP exceptions masked)
            fpu[0..2].copy_from_slice(&0x037Fu16.to_le_bytes());
            fpu[24..28].copy_from_slice(&0x1F80u32.to_le_bytes());
            Self {
                rax: 0,
                rbx: 0,
                rcx: 0,
                rdx: 0,
                rsi: 0,
                rdi: 0,
                rbp: 0,
                rsp: 0,
                r8: 0,
                r9: 0,
                r10: 0,
                r11: 0,
                r12: 0,
                r13: 0,
                r14: 0,
                r15: 0,
                rip: 0,
                rflags: 0x202,
                fs_base: 0,
                gs_base: 0,
                fpu,
            }
        }

        pub fn syscall_num(&self) -> u64 {
            self.rax
        }

        pub fn syscall_args(&self) -> [u64; 6] {
            [self.rdi, self.rsi, self.rdx, self.r10, self.r8, self.r9]
        }

        pub fn set_syscall_ret(&mut self, ret: i64) {
            self.rax = ret as u64;
        }

        pub fn ip(&self) -> u64 {
            self.rip
        }

        pub fn set_ip(&mut self, v: u64) {
            self.rip = v;
        }

        pub fn sp(&self) -> u64 {
            self.rsp
        }

        pub fn set_sp(&mut self, v: u64) {
            self.rsp = v;
        }

        pub fn tls(&self) -> u64 {
            self.fs_base
        }

        pub fn set_tls(&mut self, v: u64) {
            self.fs_base = v;
        }

        pub fn gs(&self) -> u64 {
            self.gs_base
        }

        pub fn set_gs(&mut self, v: u64) {
            self.gs_base = v;
        }

        pub fn set_sig_args(&mut self, sig: u64, info_ptr: u64, uctx_ptr: u64) {
            self.rdi = sig;
            self.rsi = info_ptr;
            self.rdx = uctx_ptr;
        }

        /// Serializes full x86_64 GPRs + RIP + RSP + RFLAGS + FS/GS + 512B FXSAVE state
        /// into a Linux-compatible `ucontext_t` payload (`832` bytes).
        pub fn encode_ucontext(&self, fault_addr: u64) -> [u8; 832] {
            let mut out = [0u8; 832];
            let gprs: [u64; 22] = [
                self.r8, self.r9, self.r10, self.r11, self.r12, self.r13, self.r14, self.r15,
                self.rdi, self.rsi, self.rbp, self.rbx, self.rdx, self.rax, self.rcx, self.rsp,
                self.rip, self.rflags, self.fs_base, self.gs_base, fault_addr, 0x5543_5458_3634,
            ];
            for (i, v) in gprs.iter().enumerate() {
                let o = 40 + i * 8;
                out[o..o + 8].copy_from_slice(&v.to_le_bytes());
            }
            out[256..768].copy_from_slice(&self.fpu);
            out
        }

        /// Restores full x86_64 GPRs + RIP + RSP + RFLAGS + FS/GS + 512B FXSAVE state on `rt_sigreturn`.
        pub fn decode_ucontext(&mut self, raw: &[u8]) -> bool {
            if raw.len() < 768 {
                return false;
            }
            let rd = |idx: usize| -> u64 {
                let o = 40 + idx * 8;
                u64::from_le_bytes(raw[o..o + 8].try_into().unwrap_or([0; 8]))
            };
            self.r8 = rd(0);
            self.r9 = rd(1);
            self.r10 = rd(2);
            self.r11 = rd(3);
            self.r12 = rd(4);
            self.r13 = rd(5);
            self.r14 = rd(6);
            self.r15 = rd(7);
            self.rdi = rd(8);
            self.rsi = rd(9);
            self.rbp = rd(10);
            self.rbx = rd(11);
            self.rdx = rd(12);
            self.rax = rd(13);
            self.rcx = rd(14);
            self.rsp = rd(15);
            self.rip = rd(16);
            // Strip privileged RFLAGS bits (IOPL, NT, RF, VM, AC) on rt_sigreturn!
            self.rflags = (rd(17) & 0x0000_0DD5) | 0x202;
            self.fs_base = rd(18);
            self.gs_base = rd(19);
            self.fpu.copy_from_slice(&raw[256..768]);
            // Reject non-canonical / kernel-space RIP, RSP, FS or GS forged in ucontext!
            let lim = crate::mm::USER_VA_LIMIT;
            self.rip < lim && self.rsp < lim && self.fs_base < lim && self.gs_base < lim
        }
    }

    #[repr(C, align(16))]
    struct TrapStack([u8; 32768]);
    static mut USER_TRAP_STACK: TrapStack = TrapStack([0; 32768]);

    #[unsafe(no_mangle)]
    static mut __AMMQR_X86_SCRATCH_RSP: u64 = 0;
    #[unsafe(no_mangle)]
    static mut __AMMQR_X86_SCRATCH_R15: u64 = 0;
    #[unsafe(no_mangle)]
    static mut __AMMQR_X86_ACTIVE_REGS: u64 = 0;
    #[unsafe(no_mangle)]
    static mut __AMMQR_X86_KERNEL_RSP: u64 = 0;

    global_asm!(
        r#"
.section .text
.global __ammqr_x86_enter_user_asm
__ammqr_x86_enter_user_asm:
    push rbp
    push rbx
    push r12
    push r13
    push r14
    push r15
    mov [rip + __AMMQR_X86_KERNEL_RSP], rsp
    mov [rip + __AMMQR_X86_ACTIVE_REGS], rdi

    // Restore user FPU/SSE2/MXCSR state
    fxrstor64 [rdi + 0xA0]

    // Build iretq frame on kernel stack: SS, RSP, RFLAGS, CS, RIP
    push {uds}
    push qword ptr [rdi + 0x38]
    mov rax, [rdi + 0x88]
    or rax, 0x202
    push rax
    push {ucs}
    push qword ptr [rdi + 0x80]

    // Load all user GPRs from UserRegs (rdi last)
    mov rax, [rdi + 0x00]
    mov rbx, [rdi + 0x08]
    mov rcx, [rdi + 0x10]
    mov rdx, [rdi + 0x18]
    mov rsi, [rdi + 0x20]
    mov rbp, [rdi + 0x30]
    mov r8,  [rdi + 0x40]
    mov r9,  [rdi + 0x48]
    mov r10, [rdi + 0x50]
    mov r11, [rdi + 0x58]
    mov r12, [rdi + 0x60]
    mov r13, [rdi + 0x68]
    mov r14, [rdi + 0x70]
    mov r15, [rdi + 0x78]
    mov rdi, [rdi + 0x28]
    iretq

.global __ammqr_x86_user_syscall_asm
__ammqr_x86_user_syscall_asm:
    // IF=0 (masked by SFMASK). RCX=user RIP, R11=user RFLAGS, RSP=user RSP.
    mov [rip + __AMMQR_X86_SCRATCH_RSP], rsp
    mov [rip + __AMMQR_X86_SCRATCH_R15], r15
    mov r15, [rip + __AMMQR_X86_ACTIVE_REGS]

    mov [r15 + 0x00], rax
    mov [r15 + 0x08], rbx
    mov [r15 + 0x10], rcx
    mov [r15 + 0x18], rdx
    mov [r15 + 0x20], rsi
    mov [r15 + 0x28], rdi
    mov [r15 + 0x30], rbp
    mov rax, [rip + __AMMQR_X86_SCRATCH_RSP]
    mov [r15 + 0x38], rax
    mov [r15 + 0x40], r8
    mov [r15 + 0x48], r9
    mov [r15 + 0x50], r10
    mov [r15 + 0x58], r11
    mov [r15 + 0x60], r12
    mov [r15 + 0x68], r13
    mov [r15 + 0x70], r14
    mov rax, [rip + __AMMQR_X86_SCRATCH_R15]
    mov [r15 + 0x78], rax
    mov [r15 + 0x80], rcx
    mov [r15 + 0x88], r11

    // Save user FPU/SSE2 state
    fxsave64 [r15 + 0xA0]

    // Switch back to kernel stack & return to run_user_once with rax=1 (Syscall)
    mov rsp, [rip + __AMMQR_X86_KERNEL_RSP]
    mov eax, 1
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret

.global __ammqr_x86_bounce_kernel_asm
__ammqr_x86_bounce_kernel_asm:
    // Called from IDT handler after copying InterruptFrame into ACTIVE_REGS.
    // rdi = active_regs ptr
    fxsave64 [rdi + 0xA0]
    mov rsp, [rip + __AMMQR_X86_KERNEL_RSP]
    xor eax, eax
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbx
    pop rbp
    ret
"#,
        uds = const USER_DS as u64,
        ucs = const USER_CS as u64,
    );

    unsafe extern "C" {
        fn __ammqr_x86_enter_user_asm(regs: *mut UserRegs) -> u64;
        fn __ammqr_x86_user_syscall_asm();
        fn __ammqr_x86_bounce_kernel_asm(regs: *mut UserRegs) -> !;
    }

    pub fn init() {
        let _ = crate::arch::x86_64::cpu::enable_hw_security_protections();
        enable_user_sse_fpu();
        let efer = rdmsr(MSR_EFER);
        wrmsr(MSR_EFER, efer | 1);
        let star: u64 = ((0x13u64) << 48) | ((0x08u64) << 32);
        let entry = __ammqr_x86_user_syscall_asm as *const () as usize as u64;
        wrmsr(MSR_STAR, star);
        wrmsr(MSR_LSTAR, entry);
        wrmsr(MSR_SFMASK, 0x200 | (1 << 18)); // Mask IF + AC (SMAP protection on syscall entry!)
        let stack_top = (core::ptr::addr_of!(USER_TRAP_STACK) as u64 + 32768) & !0xFu64;
        set_tss_rsp0(stack_top);
    }

    /// Validates canonical lower-half Ring-3 RIP/RSP/RCX/FS/GS & strips privileged RFLAGS
    /// before Ring-3 transition (prevents CVE-2012-0217 SYSRET / IRETQ Ring-0 #GP exploits!).
    pub fn validate_and_sanitize_regs(regs: &mut UserRegs) -> Result<(), u64> {
        let lim = crate::mm::USER_VA_LIMIT;
        if regs.rip >= lim {
            return Err(regs.rip);
        }
        if regs.rsp >= lim {
            return Err(regs.rsp);
        }
        if regs.fs_base >= lim {
            return Err(regs.fs_base);
        }
        if regs.gs_base >= lim {
            return Err(regs.gs_base);
        }
        // Sanitize RFLAGS: keep user arithmetic/DF/IF flags, force IOPL=0, NT=0, VM=0, AC=0.
        regs.rflags = (regs.rflags & 0x0000_0DD5) | 0x202;
        Ok(())
    }

    pub fn run_user_once(regs: &mut UserRegs) -> UserTrapReason {
        if let Err(bad_addr) = validate_and_sanitize_regs(regs) {
            return UserTrapReason::Exception {
                vector: 13, // #GP prevented before Ring-0 iretq/sysret!
                err: 0,
                addr: bad_addr,
            };
        }
        let prev_if = crate::interrupts_enabled();
        crate::disable_interrupts();
        enable_user_sse_fpu();
        let stack_top = (core::ptr::addr_of!(USER_TRAP_STACK) as u64 + 32768) & !0xFu64;
        set_tss_rsp0(stack_top);
        let saved_kernel_gs = rdmsr(MSR_GS_BASE);
        wrmsr(MSR_FS_BASE, regs.fs_base);
        wrmsr(MSR_GS_BASE, regs.gs_base);
        wrmsr(MSR_KERNEL_GS_BASE, saved_kernel_gs);

        let ptr = regs as *mut UserRegs;
        ACTIVE_REGS_PTR.store(ptr as usize, Ordering::Release);
        TRAP_KIND.store(0, Ordering::Release);
        IN_USER_MODE.store(true, Ordering::Release);

        // SAFETY: Enters Ring-3 via `iretq` and returns via syscall or IDT bounce.
        let is_syscall = unsafe { __ammqr_x86_enter_user_asm(ptr) };

        regs.fs_base = rdmsr(MSR_FS_BASE);
        regs.gs_base = rdmsr(MSR_GS_BASE);
        wrmsr(MSR_GS_BASE, saved_kernel_gs);
        IN_USER_MODE.store(false, Ordering::Release);
        let reason = if is_syscall == 1 {
            UserTrapReason::Syscall
        } else {
            read_trap_reason()
        };
        if prev_if {
            crate::enable_interrupts();
        }
        let _ = KERNEL_SAVED_RSP.load(Ordering::Relaxed);
        reason
    }

    pub fn bounce_from_interrupt(frame: &InterruptFrame, reason: UserTrapReason) -> ! {
        let ptr = ACTIVE_REGS_PTR.load(Ordering::Acquire) as *mut UserRegs;
        // SAFETY: `ptr` is the live `&mut UserRegs` borrowed by `run_user_once` on this core.
        unsafe {
            let r = &mut *ptr;
            r.rax = frame.rax;
            r.rbx = frame.rbx;
            r.rcx = frame.rcx;
            r.rdx = frame.rdx;
            r.rsi = frame.rsi;
            r.rdi = frame.rdi;
            r.rbp = frame.rbp;
            r.rsp = frame.rsp;
            r.r8 = frame.r8;
            r.r9 = frame.r9;
            r.r10 = frame.r10;
            r.r11 = frame.r11;
            r.r12 = frame.r12;
            r.r13 = frame.r13;
            r.r14 = frame.r14;
            r.r15 = frame.r15;
            r.rip = frame.rip;
            r.rflags = frame.rflags;
            store_trap_reason(reason);
            IN_USER_MODE.store(false, Ordering::Release);
            let _ = asm!("cli", options(nomem, nostack));
            __ammqr_x86_bounce_kernel_asm(ptr)
        }
    }
}

// =============================================================================
// AArch64 REAL EL0 IMPLEMENTATION
// =============================================================================

#[cfg(target_arch = "aarch64")]
mod arch_um {
    use core::arch::{asm, global_asm};
    use core::sync::atomic::Ordering;

    use super::{
        ACTIVE_REGS_PTR, IN_USER_MODE, KERNEL_SAVED_RSP, TRAP_KIND, UserTrapReason,
        read_trap_reason, store_trap_reason,
    };

    #[repr(C, align(16))]
    #[derive(Clone)]
    pub struct UserRegs {
        pub x: [u64; 31],     // 0x000..0x0F8
        pub sp: u64,          // 0x0F8 (SP_EL0)
        pub pc: u64,          // 0x100 (ELR_EL1)
        pub pstate: u64,      // 0x108 (SPSR_EL1)
        pub tpidr_el0: u64,   // 0x110
        pub _pad: u64,        // 0x118
        pub v: [u8; 512],     // 0x120 (Q0..Q31 NEON state)
    }

    impl Default for UserRegs {
        fn default() -> Self {
            Self::new()
        }
    }

    impl UserRegs {
        pub fn new() -> Self {
            Self {
                x: [0; 31],
                sp: 0,
                pc: 0,
                pstate: 0, // EL0t, IRQ unmasked
                tpidr_el0: 0,
                _pad: 0,
                v: [0; 512],
            }
        }

        pub fn syscall_num(&self) -> u64 {
            self.x[8]
        }

        pub fn syscall_args(&self) -> [u64; 6] {
            [
                self.x[0], self.x[1], self.x[2], self.x[3], self.x[4], self.x[5],
            ]
        }

        pub fn set_syscall_ret(&mut self, ret: i64) {
            self.x[0] = ret as u64;
        }

        pub fn ip(&self) -> u64 {
            self.pc
        }

        pub fn set_ip(&mut self, v: u64) {
            self.pc = v;
        }

        pub fn sp(&self) -> u64 {
            self.sp
        }

        pub fn set_sp(&mut self, v: u64) {
            self.sp = v;
        }

        pub fn tls(&self) -> u64 {
            self.tpidr_el0
        }

        pub fn set_tls(&mut self, v: u64) {
            self.tpidr_el0 = v;
        }

        pub fn gs(&self) -> u64 {
            self._pad
        }

        pub fn set_gs(&mut self, v: u64) {
            self._pad = v;
        }

        pub fn set_sig_args(&mut self, sig: u64, info_ptr: u64, uctx_ptr: u64) {
            self.x[0] = sig;
            self.x[1] = info_ptr;
            self.x[2] = uctx_ptr;
        }

        pub fn encode_ucontext(&self, fault_addr: u64) -> [u8; 832] {
            let mut out = [0u8; 832];
            for i in 0..31 {
                let o = i * 8;
                out[o..o + 8].copy_from_slice(&self.x[i].to_le_bytes());
            }
            out[248..256].copy_from_slice(&self.sp.to_le_bytes());
            out[256..264].copy_from_slice(&self.pc.to_le_bytes());
            out[264..272].copy_from_slice(&self.pstate.to_le_bytes());
            out[272..280].copy_from_slice(&self.tpidr_el0.to_le_bytes());
            out[280..288].copy_from_slice(&fault_addr.to_le_bytes());
            out[320..832].copy_from_slice(&self.v);
            out
        }

        pub fn decode_ucontext(&mut self, raw: &[u8]) -> bool {
            if raw.len() < 832 {
                return false;
            }
            for i in 0..31 {
                let o = i * 8;
                self.x[i] = u64::from_le_bytes(raw[o..o + 8].try_into().unwrap_or([0; 8]));
            }
            self.sp = u64::from_le_bytes(raw[248..256].try_into().unwrap_or([0; 8]));
            self.pc = u64::from_le_bytes(raw[256..264].try_into().unwrap_or([0; 8]));
            // Keep only NZCV flags [31:28]; force EL0t mode on rt_sigreturn!
            self.pstate = u64::from_le_bytes(raw[264..272].try_into().unwrap_or([0; 8])) & 0xF000_0000;
            self.tpidr_el0 = u64::from_le_bytes(raw[272..280].try_into().unwrap_or([0; 8]));
            self.v.copy_from_slice(&raw[320..832]);
            let lim = crate::mm::USER_VA_LIMIT;
            self.pc < lim && self.sp < lim
        }
    }

    #[unsafe(no_mangle)]
    static mut __AMMQR_A64_ACTIVE_REGS: u64 = 0;
    #[unsafe(no_mangle)]
    static mut __AMMQR_A64_KERNEL_SP: u64 = 0;

    global_asm!(
        r#"
.section .text
.global __ammqr_a64_enter_user_asm
__ammqr_a64_enter_user_asm:
    sub sp, sp, #112
    stp x19, x20, [sp, #0]
    stp x21, x22, [sp, #16]
    stp x23, x24, [sp, #32]
    stp x25, x26, [sp, #48]
    stp x27, x28, [sp, #64]
    stp x29, x30, [sp, #80]

    adrp x9, __AMMQR_A64_KERNEL_SP
    add  x9, x9, :lo12:__AMMQR_A64_KERNEL_SP
    mov  x10, sp
    str  x10, [x9]

    adrp x9, __AMMQR_A64_ACTIVE_REGS
    add  x9, x9, :lo12:__AMMQR_A64_ACTIVE_REGS
    str  x0, [x9]

    // Restore EL0 sysregs + NEON Q0..Q31
    ldr x9,  [x0, #0x0F8]
    msr sp_el0, x9
    ldr x9,  [x0, #0x100]
    msr elr_el1, x9
    ldr x9,  [x0, #0x108]
    msr spsr_el1, x9
    ldr x9,  [x0, #0x110]
    msr tpidr_el0, x9

    add x9, x0, #0x120
    ldp q0,  q1,  [x9, #0x000]
    ldp q2,  q3,  [x9, #0x020]
    ldp q4,  q5,  [x9, #0x040]
    ldp q6,  q7,  [x9, #0x060]
    ldp q8,  q9,  [x9, #0x080]
    ldp q10, q11, [x9, #0x0A0]
    ldp q12, q13, [x9, #0x0C0]
    ldp q14, q15, [x9, #0x0E0]
    ldp q16, q17, [x9, #0x100]
    ldp q18, q19, [x9, #0x120]
    ldp q20, q21, [x9, #0x140]
    ldp q22, q23, [x9, #0x160]
    ldp q24, q25, [x9, #0x180]
    ldp q26, q27, [x9, #0x1A0]
    ldp q28, q29, [x9, #0x1C0]
    ldp q30, q31, [x9, #0x1E0]

    // Restore x2..x30 then x0..x1 last
    ldp x2,  x3,  [x0, #0x10]
    ldp x4,  x5,  [x0, #0x20]
    ldp x6,  x7,  [x0, #0x30]
    ldp x8,  x9,  [x0, #0x40]
    ldp x10, x11, [x0, #0x50]
    ldp x12, x13, [x0, #0x60]
    ldp x14, x15, [x0, #0x70]
    ldp x16, x17, [x0, #0x80]
    ldp x18, x19, [x0, #0x90]
    ldp x20, x21, [x0, #0xA0]
    ldp x22, x23, [x0, #0xB0]
    ldp x24, x25, [x0, #0xC0]
    ldp x26, x27, [x0, #0xD0]
    ldp x28, x29, [x0, #0xE0]
    ldr x30,      [x0, #0xF0]
    ldp x0,  x1,  [x0, #0x00]
    eret

.global __ammqr_el0_trap_common
__ammqr_el0_trap_common:
    // Called from Lower-EL vectors with [sp, #0]=orig_x0, [sp, #8]=orig_x1, x0=is_irq (0 or 1)
    mov x1, x0
    adrp x0, __AMMQR_A64_ACTIVE_REGS
    add  x0, x0, :lo12:__AMMQR_A64_ACTIVE_REGS
    ldr  x0, [x0]

    // Save x2..x30
    stp x2,  x3,  [x0, #0x10]
    stp x4,  x5,  [x0, #0x20]
    stp x6,  x7,  [x0, #0x30]
    stp x8,  x9,  [x0, #0x40]
    stp x10, x11, [x0, #0x50]
    stp x12, x13, [x0, #0x60]
    stp x14, x15, [x0, #0x70]
    stp x16, x17, [x0, #0x80]
    stp x18, x19, [x0, #0x90]
    stp x20, x21, [x0, #0xA0]
    stp x22, x23, [x0, #0xB0]
    stp x24, x25, [x0, #0xC0]
    stp x26, x27, [x0, #0xD0]
    stp x28, x29, [x0, #0xE0]
    str x30,      [x0, #0xF0]
    ldp x2,  x3,  [sp], #16
    stp x2,  x3,  [x0, #0x00]

    // Save EL0 sysregs + NEON
    mrs x2, sp_el0
    str x2, [x0, #0x0F8]
    mrs x2, elr_el1
    str x2, [x0, #0x100]
    mrs x2, spsr_el1
    str x2, [x0, #0x108]
    mrs x2, tpidr_el0
    str x2, [x0, #0x110]

    add x2, x0, #0x120
    stp q0,  q1,  [x2, #0x000]
    stp q2,  q3,  [x2, #0x020]
    stp q4,  q5,  [x2, #0x040]
    stp q6,  q7,  [x2, #0x060]
    stp q8,  q9,  [x2, #0x080]
    stp q10, q11, [x2, #0x0A0]
    stp q12, q13, [x2, #0x0C0]
    stp q14, q15, [x2, #0x0E0]
    stp q16, q17, [x2, #0x100]
    stp q18, q19, [x2, #0x120]
    stp q20, q21, [x2, #0x140]
    stp q22, q23, [x2, #0x160]
    stp q24, q25, [x2, #0x180]
    stp q26, q27, [x2, #0x1A0]
    stp q28, q29, [x2, #0x1C0]
    stp q30, q31, [x2, #0x1E0]

    // Call Rust classifier(is_irq=x1, esr=x2, far=x3, elr=x4)
    mov x0, x1
    mrs x1, esr_el1
    mrs x2, far_el1
    mrs x3, elr_el1
    bl __ammqr_a64_classify_el0_trap

    // Return to kernel stack in run_user_once
    adrp x9, __AMMQR_A64_KERNEL_SP
    add  x9, x9, :lo12:__AMMQR_A64_KERNEL_SP
    ldr  x10, [x9]
    mov  sp, x10
    ldp x19, x20, [sp, #0]
    ldp x21, x22, [sp, #16]
    ldp x23, x24, [sp, #32]
    ldp x25, x26, [sp, #48]
    ldp x27, x28, [sp, #64]
    ldp x29, x30, [sp, #80]
    add sp, sp, #112
    ret
"#
    );

    unsafe extern "C" {
        fn __ammqr_a64_enter_user_asm(regs: *mut UserRegs);
    }

    #[unsafe(no_mangle)]
    extern "C" fn __ammqr_a64_classify_el0_trap(is_irq: u64, esr: u64, far: u64, elr: u64) {
        if is_irq != 0 {
            crate::arch::aarch64::gic::handle_irq();
            store_trap_reason(UserTrapReason::TimerIrq);
            return;
        }
        let ec = (esr >> 26) & 0x3F;
        match ec {
            0x15 => store_trap_reason(UserTrapReason::Syscall),
            0x20 | 0x24 => {
                // Normalize ARMv8 ESR_EL1 Data/Instruction Abort into arch-neutral page-fault flags:
                // bit 0 = permission fault (DFSC/IFSC 0b0011xx), bit 1 = write (WnR = ESR[6]),
                // bit 2 = user mode, bit 4 = instruction fetch (EC = 0x20).
                let is_insn = ec == 0x20;
                let is_write = !is_insn && ((esr >> 6) & 1) != 0;
                let fsc = esr & 0x3F;
                let is_perm = (fsc & 0x3C) == 0x0C;
                let norm_err = (is_perm as u64)
                    | ((is_write as u64) << 1)
                    | (1u64 << 2)
                    | ((is_insn as u64) << 4);
                store_trap_reason(UserTrapReason::PageFault {
                    addr: far,
                    err: norm_err,
                })
            }
            _ => store_trap_reason(UserTrapReason::Exception {
                vector: ec,
                err: esr,
                addr: elr,
            }),
        }
    }

    pub fn init() {
        let _ = crate::arch::aarch64::cpu::enable_hw_security_protections();
        // Enable EL0 & EL1 FP/ASIMD (CPACR_EL1.FPEN = 0b11)
        // SAFETY: Standard EL1 system register write enabling NEON for EL0 user apps.
        unsafe {
            let mut cpacr: u64;
            asm!("mrs {}, cpacr_el1", out(reg) cpacr, options(nomem, nostack, preserves_flags));
            cpacr |= 0b11 << 20;
            asm!("msr cpacr_el1, {}", "isb", in(reg) cpacr, options(nomem, nostack, preserves_flags));
        }
    }

    /// Validates canonical lower-half EL0 PC/SP and forces SPSR_EL1 mode to EL0t (`M[4:0] == 0`).
    pub fn validate_and_sanitize_regs(regs: &mut UserRegs) -> Result<(), u64> {
        let lim = crate::mm::USER_VA_LIMIT;
        if regs.pc >= lim {
            return Err(regs.pc);
        }
        if regs.sp >= lim {
            return Err(regs.sp);
        }
        // Keep only NZCV condition flags [31:28]; force EL0t (0) and unmasked IRQs!
        regs.pstate &= 0xF000_0000;
        Ok(())
    }

    pub fn run_user_once(regs: &mut UserRegs) -> UserTrapReason {
        if let Err(bad_addr) = validate_and_sanitize_regs(regs) {
            return UserTrapReason::Exception {
                vector: 0x20, // Instruction/canonical address fault blocked before ERET!
                err: 0,
                addr: bad_addr,
            };
        }
        let prev_if = crate::interrupts_enabled();
        crate::disable_interrupts();
        init();

        let ptr = regs as *mut UserRegs;
        ACTIVE_REGS_PTR.store(ptr as usize, Ordering::Release);
        TRAP_KIND.store(0, Ordering::Release);
        IN_USER_MODE.store(true, Ordering::Release);

        // SAFETY: Enters EL0 via `eret` and returns cleanly from Lower-EL vector trap.
        unsafe { __ammqr_a64_enter_user_asm(ptr) };

        IN_USER_MODE.store(false, Ordering::Release);
        let reason = read_trap_reason();
        if prev_if {
            crate::enable_interrupts();
        }
        let _ = KERNEL_SAVED_RSP.load(Ordering::Relaxed);
        reason
    }
}

pub use arch_um::UserRegs;

pub fn init_user_mode() {
    arch_um::init();
}

pub fn validate_and_sanitize_regs(regs: &mut UserRegs) -> Result<(), u64> {
    arch_um::validate_and_sanitize_regs(regs)
}

#[cfg(target_arch = "x86_64")]
pub fn enable_hw_security_protections() -> crate::arch::x86_64::cpu::CpuSecurityFeatures {
    crate::arch::x86_64::cpu::enable_hw_security_protections()
}

#[cfg(target_arch = "aarch64")]
pub fn enable_hw_security_protections() -> crate::arch::aarch64::cpu::CpuSecurityFeatures {
    crate::arch::aarch64::cpu::enable_hw_security_protections()
}

pub fn run_user_once(regs: &mut UserRegs) -> UserTrapReason {
    arch_um::run_user_once(regs)
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn bounce_from_x86_interrupt(
    frame: &crate::arch::x86_64::idt::InterruptFrame,
    reason: UserTrapReason,
) -> ! {
    arch_um::bounce_from_interrupt(frame, reason)
}
