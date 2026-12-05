// SPDX-License-Identifier: GPL-3.0-only

//! Raw Ammqr system calls for both `x86_64` (`syscall`) and `aarch64` (`svc #0`).
//! Numbers match `kernel/src/programs/mod.rs`.

use core::arch::asm;

pub const EXIT: u64 = 0;
pub const WRITE: u64 = 1;
pub const READ: u64 = 2;
pub const OPEN: u64 = 3;
pub const CLOSE: u64 = 4;
pub const YIELD: u64 = 5;
pub const SLEEP: u64 = 6;
pub const UPTIME: u64 = 7;
pub const GETPID: u64 = 8;
pub const ALLOC_PAGES: u64 = 9;
pub const SYSINFO: u64 = 10;
pub const LIST_DIR: u64 = 11;
pub const WINDOW_CREATE: u64 = 12;
pub const WINDOW_PRESENT: u64 = 13;
pub const POLL_EVENT: u64 = 14;
pub const AUDIO_PLAY: u64 = 15;
pub const NET_HTTP: u64 = 16;
pub const NET_PING: u64 = 17;
pub const NET_STATUS: u64 = 18;
pub const CORTEX_CTRL: u64 = 19;
pub const ACCEL: u64 = 20;

/// Performs a system call with up to four arguments.
#[cfg(target_arch = "x86_64")]
pub fn syscall4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let ret: i64;
    // SAFETY: `syscall` transfers to the Ammqr kernel; rcx/r11 are clobbered by ISA.
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") n as i64 => ret,
            in("rdi") a0,
            in("rsi") a1,
            in("rdx") a2,
            in("r10") a3,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack),
        );
    }
    ret
}

/// Performs a system call on AArch64 (`svc #0`, number in `x8`, args in `x0..x3`).
#[cfg(target_arch = "aarch64")]
pub fn syscall4(n: u64, a0: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let ret: i64;
    // SAFETY: `svc #0` traps synchronously into EL1 Ammqr syscall dispatcher.
    unsafe {
        asm!(
            "svc #0",
            in("x8") n,
            inlateout("x0") a0 as i64 => ret,
            in("x1") a1,
            in("x2") a2,
            in("x3") a3,
            options(nostack),
        );
    }
    ret
}

pub fn syscall0(n: u64) -> i64 {
    syscall4(n, 0, 0, 0, 0)
}

pub fn syscall1(n: u64, a0: u64) -> i64 {
    syscall4(n, a0, 0, 0, 0)
}

pub fn syscall2(n: u64, a0: u64, a1: u64) -> i64 {
    syscall4(n, a0, a1, 0, 0)
}

pub fn syscall3(n: u64, a0: u64, a1: u64, a2: u64) -> i64 {
    syscall4(n, a0, a1, a2, 0)
}

pub fn exit(code: i64) -> ! {
    syscall1(EXIT, code as u64);
    unreachable!("the kernel does not return from exit")
}

pub fn write(fd: u64, data: &[u8]) -> i64 {
    syscall3(WRITE, fd, data.as_ptr() as u64, data.len() as u64)
}

pub fn read(fd: u64, buf: &mut [u8]) -> i64 {
    syscall3(READ, fd, buf.as_mut_ptr() as u64, buf.len() as u64)
}
