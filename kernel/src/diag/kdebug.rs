// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Live Kernel `kdebug` / `os_signpost` Binary Trace Ring (`#![forbid(unsafe_code)]`).

use alloc::string::String;

use ammqr_core::kdebug_corpse::{KDBG_FUNC_END, KDBG_FUNC_START, KdebugRing};
use ammqr_core::lockdep::LockClass;

use crate::concurrency::OrderedLock;
use crate::time;

static KDEBUG: OrderedLock<KdebugRing<256>> =
    OrderedLock::new(LockClass::ArchIrq, KdebugRing::new());

/// Records a nanosecond-timestamped `kdebug` / `os_signpost` event tagged with the active CPU & TID.
pub fn emit(class: u8, subclass: u8, code: u16, func: u8, args: [u64; 4]) {
    let ts = time::monotonic_ns();
    let cpu = ammqr_hal::cpu_local::current_cpu_id() as u16;
    let tid = ammqr_hal::percpu::current_tid() as u32;
    KDEBUG
        .lock_checked()
        .emit(ts, cpu, tid, class, subclass, code, func, args);
}

pub fn signpost_start(code: u16, arg0: u64, arg1: u64) {
    emit(
        ammqr_core::kdebug_corpse::KDBG_CLASS_SIGNPOST,
        1,
        code,
        KDBG_FUNC_START,
        [arg0, arg1, 0, 0],
    );
}

pub fn signpost_end(code: u16, arg0: u64, arg1: u64) {
    emit(
        ammqr_core::kdebug_corpse::KDBG_CLASS_SIGNPOST,
        1,
        code,
        KDBG_FUNC_END,
        [arg0, arg1, 0, 0],
    );
}

pub fn total_events() -> u64 {
    KDEBUG.lock_checked().total_written()
}

pub fn format_proc_ktrace(max_items: usize) -> String {
    KDEBUG.lock_checked().format_ktrace(max_items)
}
