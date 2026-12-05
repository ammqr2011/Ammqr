// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Advanced Timekeeping Subsystem (`#![forbid(unsafe_code)]`):
//! - Separated `Clocksource` (TSC / CNTVCT_EL0) and `Clockevent` scheduling
//! - 5 Clock Domains: `Monotonic`, `WallClock`, `BootTime`, `CpuClock`, `HighRes`
//! - Hierarchical `TimerWheel` with LeanCore **Timer Coalescing**
//! - Suspend/Resume drift adjustment hook

use core::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use ammqr_core::lockdep::LockClass;
use ammqr_core::timer_wheel::TimerWheel;

use crate::concurrency::OrderedLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockDomain {
    Monotonic,
    WallClock,
    BootTime,
    CpuClock,
    HighRes,
}

static BOOT_TICKS: AtomicU64 = AtomicU64::new(0);
static FREQ_HZ: AtomicU64 = AtomicU64::new(1_000_000_000);
static WALL_EPOCH_AT_BOOT_SECS: AtomicU64 = AtomicU64::new(0);
static SUSPEND_OFFSET_NS: AtomicU64 = AtomicU64::new(0);
static WALL_ADJ_NS: AtomicI64 = AtomicI64::new(0);

static TIMER_WHEEL: OrderedLock<TimerWheel> = OrderedLock::new(LockClass::ArchIrq, TimerWheel::new());

pub fn init() {
    let freq = ammqr_hal::timer_freq_hz().max(1_000_000);
    FREQ_HZ.store(freq, Ordering::Release);
    BOOT_TICKS.store(ammqr_hal::read_timestamp(), Ordering::Release);
    WALL_EPOCH_AT_BOOT_SECS.store(ammqr_hal::wall_clock_epoch_secs(), Ordering::Release);
}

pub fn freq_hz() -> u64 {
    FREQ_HZ.load(Ordering::Acquire)
}

/// Converts a raw hardware counter delta to nanoseconds without overflow.
#[inline]
pub fn ticks_to_ns(delta_ticks: u64) -> u64 {
    let freq = FREQ_HZ.load(Ordering::Relaxed).max(1);
    ((delta_ticks as u128).saturating_mul(1_000_000_000u128) / (freq as u128)) as u64
}

/// Monotonic nanoseconds since kernel timekeeping initialized (excludes suspend).
#[inline]
pub fn monotonic_ns() -> u64 {
    let now = ammqr_hal::read_timestamp();
    let boot = BOOT_TICKS.load(Ordering::Relaxed);
    ticks_to_ns(now.saturating_sub(boot))
}

/// Reads the requested clock domain in nanoseconds.
pub fn now_ns(domain: ClockDomain) -> u64 {
    let mono = monotonic_ns();
    match domain {
        ClockDomain::Monotonic | ClockDomain::HighRes | ClockDomain::CpuClock => mono,
        ClockDomain::BootTime => mono.saturating_add(SUSPEND_OFFSET_NS.load(Ordering::Relaxed)),
        ClockDomain::WallClock => {
            let base = WALL_EPOCH_AT_BOOT_SECS
                .load(Ordering::Relaxed)
                .saturating_mul(1_000_000_000);
            let total = base
                .saturating_add(mono)
                .saturating_add(SUSPEND_OFFSET_NS.load(Ordering::Relaxed));
            let adj = WALL_ADJ_NS.load(Ordering::Relaxed);
            if adj >= 0 {
                total.saturating_add(adj as u64)
            } else {
                total.saturating_sub(adj.unsigned_abs())
            }
        }
    }
}

/// Adjusts BootTime and WallClock after a hardware suspend/resume cycle.
pub fn on_resume(sleep_duration_ns: u64) {
    SUSPEND_OFFSET_NS.fetch_add(sleep_duration_ns, Ordering::SeqCst);
}

/// Applies an NTP/user wall-clock slewing offset (never jumps Monotonic).
pub fn adjust_wall_clock_ns(delta_ns: i64) {
    WALL_ADJ_NS.fetch_add(delta_ns, Ordering::SeqCst);
}

/// Schedules a coalescable timer on the kernel timer wheel.
pub fn schedule_timer(delay_ns: u64, slack_ns: u64, tag: u64) -> Option<u32> {
    let deadline = monotonic_ns().saturating_add(delay_ns);
    TIMER_WHEEL.lock_checked().schedule(deadline, slack_ns, tag)
}

/// Expires due timers up to `at_ns` and returns `(fired_count, coalesced_total)`.
pub fn poll_timers<F: FnMut(u32, u64)>(at_ns: u64, on_fire: F) -> (usize, u64) {
    let mut wheel = TIMER_WHEEL.lock_checked();
    let fired = wheel.expire(at_ns, on_fire);
    (fired, wheel.coalesced_count())
}

/// Formats the live hardware RTC WallClock into `"YYYY-MM-DD HH:MM:SS UTC"`.
pub fn format_utc_datetime() -> alloc::string::String {
    let secs = now_ns(ClockDomain::WallClock) / 1_000_000_000;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    // Exact Howard Hinnant civil-from-days algorithm
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    alloc::format!("{year:04}-{m:02}-{d:02} {hour:02}:{min:02}:{sec:02} UTC")
}
