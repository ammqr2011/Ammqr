// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Non-Fatal Kernel Oops & User-Task Fault Isolation (`0 unsafe`).
//!
//! Isolates user-thread faults and non-critical task exceptions into a
//! structured 16-entry `OopsRecord` ring buffer without tearing down the
//! kernel or sibling tasks.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use ammqr_abi::LogLevel;
use ammqr_hal::sync::IrqLock;

const OOPS_RING_CAP: usize = 16;

static OOPS_COUNT: AtomicU64 = AtomicU64::new(0);
static LAST_OOPS_PID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug)]
pub struct OopsRecord {
    pub seq: u64,
    pub pid: u32,
    pub ip: u64,
    pub fault_addr: u64,
    pub ts_ns: u64,
    pub reason: [u8; 48],
    pub reason_len: u8,
}

impl OopsRecord {
    const EMPTY: Self = Self {
        seq: 0,
        pid: 0,
        ip: 0,
        fault_addr: 0,
        ts_ns: 0,
        reason: [0; 48],
        reason_len: 0,
    };

    pub fn reason_str(&self) -> &str {
        core::str::from_utf8(&self.reason[..self.reason_len as usize]).unwrap_or("OOPS")
    }
}

struct OopsRing {
    slots: [OopsRecord; OOPS_RING_CAP],
    head: usize,
    count: usize,
}

impl OopsRing {
    const EMPTY: Self = Self {
        slots: [OopsRecord::EMPTY; OOPS_RING_CAP],
        head: 0,
        count: 0,
    };

    fn push(&mut self, rec: OopsRecord) {
        self.slots[self.head] = rec;
        self.head = (self.head + 1) % OOPS_RING_CAP;
        if self.count < OOPS_RING_CAP {
            self.count += 1;
        }
    }
}

static OOPS_RING: IrqLock<OopsRing> = IrqLock::new(OopsRing::EMPTY);

/// Records a non-fatal isolated task oops/fault, stores a structured `OopsRecord`,
/// emits a structured `OOPS` log line, and returns the new oops count.
pub fn record_user_oops(pid: u32, reason: &str, ip: u64, fault_addr: u64) -> u64 {
    let seq = OOPS_COUNT.fetch_add(1, Ordering::AcqRel) + 1;
    LAST_OOPS_PID.store(pid as u64, Ordering::Release);
    let mut rec = OopsRecord {
        seq,
        pid,
        ip,
        fault_addr,
        ts_ns: crate::time::monotonic_ns(),
        reason: [0; 48],
        reason_len: 0,
    };
    let mut take = reason.len().min(48);
    while take > 0 && !reason.is_char_boundary(take) {
        take -= 1;
    }
    rec.reason[..take].copy_from_slice(&reason.as_bytes()[..take]);
    rec.reason_len = take as u8;
    if let Some(mut ring) = OOPS_RING.try_lock() {
        ring.push(rec);
    }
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

/// Returns recent structured oops records in chronological order.
pub fn recent_oops() -> Vec<OopsRecord> {
    let Some(ring) = OOPS_RING.try_lock() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(ring.count);
    let start = if ring.count < OOPS_RING_CAP { 0 } else { ring.head };
    for i in 0..ring.count {
        out.push(ring.slots[(start + i) % OOPS_RING_CAP]);
    }
    out
}

/// Total number of non-fatal isolated user/task oops events since boot.
pub fn oops_count() -> u64 {
    OOPS_COUNT.load(Ordering::Acquire)
}

/// Last PID isolated by `record_user_oops`.
pub fn last_oops_pid() -> u32 {
    LAST_OOPS_PID.load(Ordering::Acquire) as u32
}
