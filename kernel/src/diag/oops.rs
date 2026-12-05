// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Feature #110: Non-Fatal Kernel Oops & User-Task Fault Isolation (`0 unsafe`).
//!
//! Inspired by Asterinas's `kernel/src/thread/oops.rs`: isolates user-thread
//! faults and non-critical task exceptions into a structured diagnostic record
//! without tearing down the kernel or sibling tasks.

use core::sync::atomic::{AtomicU64, Ordering};

use ammqr_abi::LogLevel;

static OOPS_COUNT: AtomicU64 = AtomicU64::new(0);
static LAST_OOPS_PID: AtomicU64 = AtomicU64::new(0);

/// Records a non-fatal isolated task oops/fault, increments the atomic oops
/// counter, emits a structured `OOPS` log line, and returns the new oops count.
pub fn record_user_oops(pid: u32, reason: &str, ip: u64, fault_addr: u64) -> u64 {
    let seq = OOPS_COUNT.fetch_add(1, Ordering::AcqRel) + 1;
    LAST_OOPS_PID.store(pid as u64, Ordering::Release);
    crate::diag::logger::log(
        LogLevel::Warn,
        "OOPS",
        format_args!(
            "isolated_oops#{} pid={} reason={} ip={:#x} addr={:#x} kernel_alive=true",
            seq, pid, reason, ip, fault_addr
        ),
    );
    seq
}

/// Total number of non-fatal isolated user/task oops events since boot.
pub fn oops_count() -> u64 {
    OOPS_COUNT.load(Ordering::Acquire)
}

/// Last PID isolated by `record_user_oops`.
pub fn last_oops_pid() -> u32 {
    LAST_OOPS_PID.load(Ordering::Acquire) as u32
}
