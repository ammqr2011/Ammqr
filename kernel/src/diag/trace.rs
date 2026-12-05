// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Zero-overhead kernel nanosecond tracepoint & latency histogram subsystem.

use core::sync::atomic::{AtomicBool, Ordering};

use ammqr_core::lockdep::LockClass;
use ammqr_core::trace::LatencyHistogram;

use crate::concurrency::OrderedLock;

static TRACE_ENABLED: AtomicBool = AtomicBool::new(false);
static HIST: OrderedLock<LatencyHistogram> =
    OrderedLock::new(LockClass::ArchIrq, LatencyHistogram::new());

pub fn set_enabled(on: bool) {
    TRACE_ENABLED.store(on, Ordering::Release);
}

#[inline]
pub fn is_enabled() -> bool {
    TRACE_ENABLED.load(Ordering::Relaxed)
}

#[inline]
pub fn record_span(start_ns: u64, end_ns: u64) {
    if !is_enabled() {
        return;
    }
    HIST.lock_checked().record(end_ns.saturating_sub(start_ns));
}

pub fn summary() -> (u64, u64, u64, u64) {
    let h = HIST.lock_checked();
    (h.count(), h.percentile_ns(50), h.percentile_ns(95), h.max_ns())
}
