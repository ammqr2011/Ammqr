// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Real Callee-Saved Context Switching (`x86_64` & `AArch64`).
//!
//! Switches live execution stacks safely between kernel threads without
//! exposing `unsafe` to `#![forbid(unsafe_code)]` kernel scheduler code.

use core::arch::naked_asm;

#[cfg(target_arch = "x86_64")]
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct CpuContext {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub rbx: u64,
    pub rbp: u64,
    pub rsp: u64,
    pub rip: u64,
}

#[cfg(target_arch = "aarch64")]
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct CpuContext {
    pub x19: u64,
    pub x20: u64,
    pub x21: u64,
    pub x22: u64,
    pub x23: u64,
    pub x24: u64,
    pub x25: u64,
    pub x26: u64,
    pub x27: u64,
    pub x28: u64,
    pub x29: u64, // FP
    pub x30: u64, // LR
    pub sp: u64,
}

#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
unsafe extern "C" fn switch_context_raw(_old: *mut CpuContext, _new: *const CpuContext) {
    naked_asm!(
        // Save callee-saved registers into `old` (rdi)
        "mov [rdi + 0x00], r15",
        "mov [rdi + 0x08], r14",
        "mov [rdi + 0x10], r13",
        "mov [rdi + 0x18], r12",
        "mov [rdi + 0x20], rbx",
        "mov [rdi + 0x28], rbp",
        // Return address sits at [rsp]; save caller's post-call RSP and RIP
        "mov rax, [rsp]",
        "mov [rdi + 0x38], rax",
        "lea rax, [rsp + 8]",
        "mov [rdi + 0x30], rax",

        // Restore callee-saved registers from `new` (rsi)
        "mov r15, [rsi + 0x00]",
        "mov r14, [rsi + 0x08]",
        "mov r13, [rsi + 0x10]",
        "mov r12, [rsi + 0x18]",
        "mov rbx, [rsi + 0x20]",
        "mov rbp, [rsi + 0x28]",
        "mov rsp, [rsi + 0x30]",
        "jmp [rsi + 0x38]",
    );
}

#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
unsafe extern "C" fn switch_context_raw(_old: *mut CpuContext, _new: *const CpuContext) {
    naked_asm!(
        // Save x19..x30 and sp into `old` (x0)
        "stp x19, x20, [x0, #0x00]",
        "stp x21, x22, [x0, #0x10]",
        "stp x23, x24, [x0, #0x20]",
        "stp x25, x26, [x0, #0x30]",
        "stp x27, x28, [x0, #0x40]",
        "stp x29, x30, [x0, #0x50]",
        "mov x9, sp",
        "str x9, [x0, #0x60]",

        // Restore x19..x30 and sp from `new` (x1)
        "ldp x19, x20, [x1, #0x00]",
        "ldp x21, x22, [x1, #0x10]",
        "ldp x23, x24, [x1, #0x20]",
        "ldp x25, x26, [x1, #0x30]",
        "ldp x27, x28, [x1, #0x40]",
        "ldp x29, x30, [x1, #0x50]",
        "ldr x9, [x1, #0x60]",
        "mov sp, x9",
        "ret",
    );
}

/// Safe kernel-thread ping-pong self-test verifying real stack switching on
/// both `x86_64` and `AArch64` hardware/QEMU.
pub fn run_context_switch_self_test() -> u64 {
    use core::sync::atomic::{AtomicU64, Ordering};

    static mut MAIN_CTX: CpuContext = CpuContext {
        #[cfg(target_arch = "x86_64")]
        r15: 0,
        #[cfg(target_arch = "x86_64")]
        r14: 0,
        #[cfg(target_arch = "x86_64")]
        r13: 0,
        #[cfg(target_arch = "x86_64")]
        r12: 0,
        #[cfg(target_arch = "x86_64")]
        rbx: 0,
        #[cfg(target_arch = "x86_64")]
        rbp: 0,
        #[cfg(target_arch = "x86_64")]
        rsp: 0,
        #[cfg(target_arch = "x86_64")]
        rip: 0,
        #[cfg(target_arch = "aarch64")]
        x19: 0,
        #[cfg(target_arch = "aarch64")]
        x20: 0,
        #[cfg(target_arch = "aarch64")]
        x21: 0,
        #[cfg(target_arch = "aarch64")]
        x22: 0,
        #[cfg(target_arch = "aarch64")]
        x23: 0,
        #[cfg(target_arch = "aarch64")]
        x24: 0,
        #[cfg(target_arch = "aarch64")]
        x25: 0,
        #[cfg(target_arch = "aarch64")]
        x26: 0,
        #[cfg(target_arch = "aarch64")]
        x27: 0,
        #[cfg(target_arch = "aarch64")]
        x28: 0,
        #[cfg(target_arch = "aarch64")]
        x29: 0,
        #[cfg(target_arch = "aarch64")]
        x30: 0,
        #[cfg(target_arch = "aarch64")]
        sp: 0,
    };
    static mut WORKER_CTX: CpuContext = unsafe { MAIN_CTX };
    #[repr(align(16))]
    struct AlignedStack(#[allow(dead_code)] [u8; 8192]);
    static mut WORKER_STACK: AlignedStack = AlignedStack([0; 8192]);
    static PING_COUNT: AtomicU64 = AtomicU64::new(0);

    extern "C" fn worker_entry() -> ! {
        for _ in 0..3 {
            PING_COUNT.fetch_add(1, Ordering::SeqCst);
            // SAFETY: Valid initialized `WORKER_CTX` and `MAIN_CTX` on dedicated stacks.
            unsafe {
                switch_context_raw(
                    core::ptr::addr_of_mut!(WORKER_CTX),
                    core::ptr::addr_of!(MAIN_CTX),
                );
            }
        }
        loop {
            crate::halt_once();
        }
    }

    PING_COUNT.store(0, Ordering::SeqCst);
    // Align top of worker stack to 16 bytes.
    let stack_top = (core::ptr::addr_of!(WORKER_STACK) as u64 + 8192) & !0xFu64;

    // SAFETY: Single-threaded boot verification switching to our own static 8 KiB stack.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        {
            // Keep RSP 16-byte aligned minus 8 (matching call-site ABI before function prologue).
            WORKER_CTX.rsp = stack_top - 8;
            WORKER_CTX.rip = worker_entry as *const () as usize as u64;
        }
        #[cfg(target_arch = "aarch64")]
        {
            WORKER_CTX.sp = stack_top;
            WORKER_CTX.x30 = worker_entry as *const () as usize as u64;
        }

        for _ in 0..3 {
            switch_context_raw(
                core::ptr::addr_of_mut!(MAIN_CTX),
                core::ptr::addr_of!(WORKER_CTX),
            );
        }
    }

    PING_COUNT.load(Ordering::SeqCst)
}

/// Real 200 Hz Hardware Timer-IRQ-Driven Preemptive Kernel Thread Scheduler Test:
/// Spawns two independent live kernel threads (`Thread A` & `Thread B`) on separate
/// 8 KiB stacks, enables real hardware timer IRQs, and switches contexts whenever
/// `take_timer_resched()` fires from the LAPIC / ARM Virtual Timer interrupt!
/// Returns `(preemptive_switches, combined_work_checksum)`.
pub fn run_timer_driven_preemptive_threads() -> (u64, u64) {
    use core::sync::atomic::{AtomicU64, Ordering};

    const ZERO_CTX: CpuContext = CpuContext {
        #[cfg(target_arch = "x86_64")]
        r15: 0,
        #[cfg(target_arch = "x86_64")]
        r14: 0,
        #[cfg(target_arch = "x86_64")]
        r13: 0,
        #[cfg(target_arch = "x86_64")]
        r12: 0,
        #[cfg(target_arch = "x86_64")]
        rbx: 0,
        #[cfg(target_arch = "x86_64")]
        rbp: 0,
        #[cfg(target_arch = "x86_64")]
        rsp: 0,
        #[cfg(target_arch = "x86_64")]
        rip: 0,
        #[cfg(target_arch = "aarch64")]
        x19: 0,
        #[cfg(target_arch = "aarch64")]
        x20: 0,
        #[cfg(target_arch = "aarch64")]
        x21: 0,
        #[cfg(target_arch = "aarch64")]
        x22: 0,
        #[cfg(target_arch = "aarch64")]
        x23: 0,
        #[cfg(target_arch = "aarch64")]
        x24: 0,
        #[cfg(target_arch = "aarch64")]
        x25: 0,
        #[cfg(target_arch = "aarch64")]
        x26: 0,
        #[cfg(target_arch = "aarch64")]
        x27: 0,
        #[cfg(target_arch = "aarch64")]
        x28: 0,
        #[cfg(target_arch = "aarch64")]
        x29: 0,
        #[cfg(target_arch = "aarch64")]
        x30: 0,
        #[cfg(target_arch = "aarch64")]
        sp: 0,
    };

    #[repr(align(16))]
    struct Stack8K(#[allow(dead_code)] [u8; 8192]);

    static mut SCHED_MAIN_CTX: CpuContext = ZERO_CTX;
    static mut THREAD_A_CTX: CpuContext = ZERO_CTX;
    static mut THREAD_B_CTX: CpuContext = ZERO_CTX;
    static mut STACK_A: Stack8K = Stack8K([0; 8192]);
    static mut STACK_B: Stack8K = Stack8K([0; 8192]);
    static SWITCHES: AtomicU64 = AtomicU64::new(0);
    static WORK_A: AtomicU64 = AtomicU64::new(0);
    static WORK_B: AtomicU64 = AtomicU64::new(0);

    extern "C" fn thread_a_entry() -> ! {
        loop {
            WORK_A.fetch_add(1, Ordering::Relaxed);
            if crate::take_timer_resched() {
                let sw = SWITCHES.fetch_add(1, Ordering::AcqRel) + 1;
                unsafe {
                    if sw >= 4 {
                        switch_context_raw(
                            core::ptr::addr_of_mut!(THREAD_A_CTX),
                            core::ptr::addr_of!(SCHED_MAIN_CTX),
                        );
                    } else {
                        switch_context_raw(
                            core::ptr::addr_of_mut!(THREAD_A_CTX),
                            core::ptr::addr_of!(THREAD_B_CTX),
                        );
                    }
                }
            }
            core::hint::spin_loop();
        }
    }

    extern "C" fn thread_b_entry() -> ! {
        loop {
            WORK_B.fetch_add(1, Ordering::Relaxed);
            if crate::take_timer_resched() {
                let sw = SWITCHES.fetch_add(1, Ordering::AcqRel) + 1;
                unsafe {
                    if sw >= 4 {
                        switch_context_raw(
                            core::ptr::addr_of_mut!(THREAD_B_CTX),
                            core::ptr::addr_of!(SCHED_MAIN_CTX),
                        );
                    } else {
                        switch_context_raw(
                            core::ptr::addr_of_mut!(THREAD_B_CTX),
                            core::ptr::addr_of!(THREAD_A_CTX),
                        );
                    }
                }
            }
            core::hint::spin_loop();
        }
    }

    SWITCHES.store(0, Ordering::SeqCst);
    WORK_A.store(0, Ordering::SeqCst);
    WORK_B.store(0, Ordering::SeqCst);
    let _ = crate::take_timer_resched();

    let sp_a = (core::ptr::addr_of!(STACK_A) as u64 + 8192) & !0xFu64;
    let sp_b = (core::ptr::addr_of!(STACK_B) as u64 + 8192) & !0xFu64;

    unsafe {
        #[cfg(target_arch = "x86_64")]
        {
            THREAD_A_CTX.rsp = sp_a - 8;
            THREAD_A_CTX.rip = thread_a_entry as *const () as usize as u64;
            THREAD_B_CTX.rsp = sp_b - 8;
            THREAD_B_CTX.rip = thread_b_entry as *const () as usize as u64;
        }
        #[cfg(target_arch = "aarch64")]
        {
            THREAD_A_CTX.sp = sp_a;
            THREAD_A_CTX.x30 = thread_a_entry as *const () as usize as u64;
            THREAD_B_CTX.sp = sp_b;
            THREAD_B_CTX.x30 = thread_b_entry as *const () as usize as u64;
        }

        crate::enable_interrupts();
        switch_context_raw(
            core::ptr::addr_of_mut!(SCHED_MAIN_CTX),
            core::ptr::addr_of!(THREAD_A_CTX),
        );
    }

    let sw = SWITCHES.load(Ordering::Acquire);
    let a = WORK_A.load(Ordering::Acquire);
    let b = WORK_B.load(Ordering::Acquire);
    (sw, a.saturating_add(b))
}
