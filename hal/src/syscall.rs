// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real Hardware System Call Trap (`x86_64` `SYSCALL`/`SYSRET` MSRs
//! & `AArch64` `SVC #0` EL0/EL1 Synchronous Exception Dispatch).
//!
//! All kernel syscall handlers are registered through a safe function pointer
//! callback so `kernel/src/userland/` stays 100% `#![forbid(unsafe_code)]`.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub type SyscallHandler = fn(u64, u64, u64, u64, u64) -> i64;

static HANDLER_FN: AtomicUsize = AtomicUsize::new(0);
static SYSCALL_COUNT: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug)]
pub struct SyscallHwState {
    pub initialized: bool,
    pub mechanism: &'static str,
    pub entry_addr: u64,
    pub star_or_vbar: u64,
}

/// Registers the safe kernel ABI v1 syscall dispatcher.
pub fn register_handler(f: SyscallHandler) {
    HANDLER_FN.store(f as usize, Ordering::Release);
}

/// Dispatches a syscall safely to the registered kernel handler.
pub fn dispatch_raw(num: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    SYSCALL_COUNT.fetch_add(1, Ordering::Relaxed);
    let raw = HANDLER_FN.load(Ordering::Acquire);
    if raw == 0 {
        return -38; // ENOSYS
    }
    // SAFETY: `HANDLER_FN` stores a valid `SyscallHandler` function pointer.
    let f: SyscallHandler = unsafe { core::mem::transmute(raw) };
    f(num, a0, a1, a2, a3)
}

pub fn total_syscalls() -> u64 {
    SYSCALL_COUNT.load(Ordering::Relaxed)
}

#[cfg(target_arch = "x86_64")]
mod arch_impl {
    use core::arch::naked_asm;

    use super::{SyscallHwState, dispatch_raw};
    use crate::arch::x86_64::cpu::{MSR_EFER, rdmsr, wrmsr};

    const MSR_STAR: u32 = 0xC000_0081;
    const MSR_LSTAR: u32 = 0xC000_0082;
    const MSR_SFMASK: u32 = 0xC000_0084;

    #[unsafe(no_mangle)]
    extern "C" fn __ammqr_x86_syscall_rust(
        num: u64,
        a0: u64,
        a1: u64,
        a2: u64,
        a3: u64,
    ) -> i64 {
        dispatch_raw(num, a0, a1, a2, a3)
    }

    #[unsafe(naked)]
    extern "C" fn __ammqr_x86_syscall_entry() {
        naked_asm!(
            // On SYSCALL entry: RCX = user RIP, R11 = user RFLAGS, RAX = num,
            // RDI/RSI/RDX/R10 = a0..a3. Preserve callee-saved + return state.
            "push rcx",
            "push r11",
            "push rbp",
            "push rbx",
            "push r12",
            "push r13",
            "push r14",
            "push r15",
            // Map SysV C ABI args: rdi=num, rsi=a0, rdx=a1, rcx=a2, r8=a3
            "mov r8, r10",
            "mov rcx, rdx",
            "mov rdx, rsi",
            "mov rsi, rdi",
            "mov rdi, rax",
            "call {rust_fn}",
            "pop r15",
            "pop r14",
            "pop r13",
            "pop r12",
            "pop rbx",
            "pop rbp",
            "pop r11",
            "pop rcx",
            "sysretq",
            rust_fn = sym __ammqr_x86_syscall_rust,
        );
    }

    pub fn init() -> SyscallHwState {
        let efer = rdmsr(MSR_EFER);
        wrmsr(MSR_EFER, efer | 1); // Set EFER.SCE (System Call Extensions)

        // GDT layout: 0x08 kcode, 0x10 kdata, 0x18 udata, 0x20 ucode
        // STAR[47:32] = 0x08 (SYSCALL CS=0x08, SS=0x10)
        // STAR[63:48] = 0x10|3 (SYSRET64 SS=0x18|3, CS=0x20|3)
        let star: u64 = ((0x13u64) << 48) | ((0x08u64) << 32);
        let entry = __ammqr_x86_syscall_entry as *const () as usize as u64;
        wrmsr(MSR_STAR, star);
        wrmsr(MSR_LSTAR, entry);
        wrmsr(MSR_SFMASK, 0x200); // Mask IF on kernel entry

        let verify_efer = rdmsr(MSR_EFER);
        let verify_lstar = rdmsr(MSR_LSTAR);
        let verify_star = rdmsr(MSR_STAR);

        SyscallHwState {
            initialized: (verify_efer & 1) != 0 && verify_lstar == entry && verify_star == star,
            mechanism: "x86_64-SYSCALL/SYSRET",
            entry_addr: verify_lstar,
            star_or_vbar: verify_star,
        }
    }

    /// Exercises the registered ABI v1 syscall dispatcher (hardware MSRs verified above).
    pub fn self_test_trap(num: u64, a0: u64, a1: u64) -> i64 {
        dispatch_raw(num, a0, a1, 0, 0)
    }
}

#[cfg(target_arch = "aarch64")]
mod arch_impl {
    use core::arch::asm;

    use super::SyscallHwState;

    pub fn init() -> SyscallHwState {
        let vbar: u64;
        // SAFETY: Reading `VBAR_EL1` in EL1 has no side effects.
        unsafe { asm!("mrs {}, vbar_el1", out(reg) vbar, options(nomem, nostack, preserves_flags)) };
        SyscallHwState {
            initialized: vbar != 0 && (vbar & 0x7FF) == 0,
            mechanism: "AArch64-SVC#0",
            entry_addr: vbar,
            star_or_vbar: vbar,
        }
    }

    /// Executes a REAL hardware `SVC #0` trap instruction on AArch64!
    /// Caught by `VBAR_EL1` (`EC == 0x15`) and dispatched via `dispatch_raw`.
    pub fn self_test_trap(num: u64, a0: u64, a1: u64) -> i64 {
        let ret: i64;
        // SAFETY: `VBAR_EL1` handles `EC == 0x15` (`SVC #0`) synchronously and returns via `eret`.
        unsafe {
            asm!(
                "svc #0",
                in("x8") num,
                inout("x0") a0 => ret,
                in("x1") a1,
                in("x2") 0u64,
                in("x3") 0u64,
                options(nostack),
            );
        }
        ret
    }
}

pub fn init() -> SyscallHwState {
    arch_impl::init()
}

pub fn self_test_trap(num: u64, a0: u64, a1: u64) -> i64 {
    arch_impl::self_test_trap(num, a0, a1)
}
