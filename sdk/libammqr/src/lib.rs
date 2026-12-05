// SPDX-License-Identifier: GPL-3.0-only

//! libammqr - the Ammqr user-space SDK.
//!
//! Everything a program needs to run in ring 3 on Ammqr: the entry point,
//! system calls, `print!`/`println!`, standard input, files, time, memory
//! (a global allocator, so `alloc::vec::Vec`, `String`, `Box` work) and
//! windows on the Prism desktop.
//!
//! ```ignore
//! #![no_std]
//! #![no_main]
//! use libammqr::prelude::*;
//!
//! libammqr::main!(main);
//!
//! fn main(args: &str) -> i32 {
//!     println!("Hello, {args}!");
//!     0
//! }
//! ```

#![no_std]

pub extern crate alloc;

pub mod accel;
pub mod fs;
pub mod gui;
pub mod heap;
pub mod io;
pub mod sys;
pub mod time;
pub mod v1;

pub mod prelude {
    pub use crate::{eprintln, print, println};
    pub use alloc::boxed::Box;
    pub use alloc::format;
    pub use alloc::string::{String, ToString};
    pub use alloc::vec;
    pub use alloc::vec::Vec;
}

use core::arch::global_asm;

#[cfg(target_arch = "x86_64")]
global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "    xor ebp, ebp",
    "    and rsp, -16",
    "    call {entry}",
    "    ud2",
    entry = sym start,
);

#[cfg(target_arch = "aarch64")]
global_asm!(
    ".section .text._start",
    ".global _start",
    "_start:",
    "    mov x29, xzr",
    "    bl {entry}",
    "    brk #0",
    entry = sym start,
);

unsafe extern "Rust" {
    fn __ammqr_main(args: &str) -> i32;
}

/// Program entry: the kernel passes the argument string in `rdi`/`rsi`.
extern "C" fn start(args_ptr: *const u8, args_len: usize) -> ! {
    // SAFETY: the kernel placed `args_len` bytes of UTF-8 at `args_ptr` in
    // this process's stack page before starting it.
    let args = unsafe { core::slice::from_raw_parts(args_ptr, args_len) };
    let args = core::str::from_utf8(args).unwrap_or("");
    // SAFETY: defined by the program with `libammqr::main!`.
    let code = unsafe { __ammqr_main(args) };
    exit(code)
}

/// Declares the program's main function: `fn main(args: &str) -> i32`.
#[macro_export]
macro_rules! main {
    ($path:path) => {
        #[unsafe(no_mangle)]
        pub extern "Rust" fn __ammqr_main(args: &str) -> i32 {
            let f: fn(&str) -> i32 = $path;
            f(args)
        }
    };
}

/// Ends the program with an exit code.
pub fn exit(code: i32) -> ! {
    sys::exit(code as i64)
}

/// This process's id.
pub fn pid() -> u64 {
    sys::syscall0(sys::GETPID) as u64
}

/// System-wide numbers from the kernel.
#[derive(Clone, Copy, Debug, Default)]
pub struct SysInfo {
    pub uptime_ms: u64,
    pub memory_total: u64,
    pub memory_free: u64,
    pub kernel_heap_used: u64,
    pub tasks: u64,
    pub pid: u64,
    pub ticks: u64,
    pub cpus: u64,
}

pub fn sysinfo() -> SysInfo {
    let mut f = [0u64; 8];
    sys::syscall1(sys::SYSINFO, f.as_mut_ptr() as u64);
    SysInfo {
        uptime_ms: f[0],
        memory_total: f[1],
        memory_free: f[2],
        kernel_heap_used: f[3],
        tasks: f[4],
        pid: f[5],
        ticks: f[6],
        cpus: f[7],
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    eprintln!("panic: {}", info);
    exit(101)
}
