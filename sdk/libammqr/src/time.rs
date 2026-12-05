// SPDX-License-Identifier: GPL-3.0-only

//! Time.

use crate::sys;

/// Milliseconds since the machine booted.
pub fn uptime_ms() -> u64 {
    sys::syscall0(sys::UPTIME) as u64
}

/// Sleeps for at least `ms` milliseconds.
pub fn sleep_ms(ms: u64) {
    sys::syscall1(sys::SLEEP, ms);
}

/// Lets other tasks run.
pub fn yield_now() {
    sys::syscall0(sys::YIELD);
}
