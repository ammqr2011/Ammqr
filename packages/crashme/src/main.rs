// SPDX-License-Identifier: GPL-3.0-only

//! crashme: crashes on purpose to show that a faulting program is stopped
//! cleanly while the kernel and other programs keep running.
//!
//! `crashme` writes to address 0; `crashme kernel` reads kernel memory;
//! `crashme fpu` executes an x87 instruction (no FPU state is kept for programs).

#![no_std]
#![no_main]

use libammqr::prelude::*;

libammqr::main!(main);

fn main(args: &str) -> i32 {
    println!(
        "crashme (pid {}) is about to crash on purpose...",
        libammqr::pid()
    );
    match args {
        "kernel" => {
            println!("Reading kernel memory at 0xffffffff80000000");
            // SAFETY: deliberately invalid; the kernel stops this process.
            let v = unsafe { core::ptr::read_volatile(0xffff_ffff_8000_0000usize as *const u64) };
            println!("unexpectedly read {v:#x}");
        }
        "fpu" => {
            println!("Executing an x87 instruction");
            #[cfg(target_arch = "x86_64")]
            // SAFETY: deliberately traps (CR0.EM is set for user programs).
            unsafe { core::arch::asm!("fninit") };
            #[cfg(target_arch = "aarch64")]
            // SAFETY: deliberately traps undefined instruction in EL0.
            unsafe { core::arch::asm!("udf #0") };
        }
        _ => {
            println!("Writing to address 0");
            // SAFETY: deliberately invalid; the kernel stops this process.
            unsafe { core::ptr::write_volatile(core::ptr::null_mut::<u64>(), 42) };
        }
    }
    println!("still alive?");
    1
}
