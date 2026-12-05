// SPDX-License-Identifier: GPL-3.0-only

//! Structured kernel logger with atomic sequence counters and severity tags.
//! Zero heap allocation so it works from the very first instruction and inside
//! interrupt/panic contexts.

use core::fmt;
use core::sync::atomic::{AtomicU64, Ordering};

use ammqr_abi::LogLevel;

static LOG_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn log(level: LogLevel, subsys: &str, args: fmt::Arguments<'_>) {
    let seq = LOG_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = ammqr_hal::read_timestamp();
    ammqr_hal::serial_print(format_args!(
        "[{:04}][{}][{:<6}][ts={:#012x}] {}\n",
        seq,
        level.tag(),
        subsys,
        ts & 0xFFFF_FFFF_FFFF,
        args
    ));
}

pub fn count() -> u64 {
    LOG_SEQ.load(Ordering::Relaxed)
}
