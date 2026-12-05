// SPDX-License-Identifier: GPL-3.0-only

//! x86_64 hardware timekeeping primitives:
//! - TSC frequency calibration against 8254 PIT Channel 2 (`1,193,182 Hz`)
//! - CMOS RTC wall-clock reader converted to UNIX epoch seconds

use core::sync::atomic::{AtomicU64, Ordering};

use super::cpu::rdtsc;
use super::serial::{inb, outb};

const PIT_FREQ_HZ: u64 = 1_193_182;
const PIT_CH2_DATA: u16 = 0x42;
const PIT_CMD: u16 = 0x43;
const PIT_GATE_PORT: u16 = 0x61;

static TSC_FREQ_HZ: AtomicU64 = AtomicU64::new(1_000_000_000);

/// Calibrates the x86_64 TSC against a ~10 ms PIT Channel 2 one-shot gate.
pub fn calibrate_tsc() -> u64 {
    // 11,932 PIT ticks ~= 10.000 ms
    let pit_ticks: u16 = 11_932;

    // Enable Channel 2 gate (bit 0 = 1), disable speaker output (bit 1 = 0).
    let gate = (inb(PIT_GATE_PORT) & !0x02) | 0x01;
    outb(PIT_GATE_PORT, gate & !0x01); // Drop gate low first
    outb(PIT_CMD, 0xB0); // Channel 2, lobyte/hibyte, mode 0 (one-shot)
    outb(PIT_CH2_DATA, (pit_ticks & 0xFF) as u8);
    outb(PIT_CH2_DATA, (pit_ticks >> 8) as u8);

    // Raise gate to start countdown and sample TSC.
    outb(PIT_GATE_PORT, gate | 0x01);
    let t0 = rdtsc();
    let mut guard = 0u32;
    while (inb(PIT_GATE_PORT) & 0x20) == 0 {
        core::hint::spin_loop();
        guard += 1;
        if guard > 50_000_000 {
            break;
        }
    }
    let t1 = rdtsc();
    outb(PIT_GATE_PORT, gate & !0x01);

    let delta = t1.saturating_sub(t0);
    // freq = delta * PIT_FREQ_HZ / pit_ticks
    let hz = ((delta as u128).saturating_mul(PIT_FREQ_HZ as u128) / (pit_ticks as u128)) as u64;
    let clamped = hz.clamp(100_000_000, 10_000_000_000);
    TSC_FREQ_HZ.store(clamped, Ordering::Release);
    clamped
}

pub fn tsc_freq_hz() -> u64 {
    TSC_FREQ_HZ.load(Ordering::Acquire)
}

fn cmos_read(reg: u8) -> u8 {
    outb(0x70, reg | 0x80);
    inb(0x71)
}

fn bcd_to_bin(v: u8) -> u8 {
    (v & 0x0F) + ((v >> 4) * 10)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Reads the x86 CMOS Real-Time Clock as UNIX epoch seconds.
pub fn read_wall_clock_secs() -> u64 {
    // Wait briefly if an RTC update-in-progress flag is set.
    for _ in 0..10_000 {
        if (cmos_read(0x0A) & 0x80) == 0 {
            break;
        }
    }
    let mut sec = cmos_read(0x00);
    let mut min = cmos_read(0x02);
    let mut hour = cmos_read(0x04);
    let mut day = cmos_read(0x07);
    let mut month = cmos_read(0x08);
    let mut year = cmos_read(0x09);
    let status_b = cmos_read(0x0B);

    if (status_b & 0x04) == 0 {
        sec = bcd_to_bin(sec);
        min = bcd_to_bin(min);
        hour = bcd_to_bin(hour & 0x7F) | (hour & 0x80);
        day = bcd_to_bin(day);
        month = bcd_to_bin(month);
        year = bcd_to_bin(year);
    }
    if (status_b & 0x02) == 0 && (hour & 0x80) != 0 {
        hour = ((hour & 0x7F) + 12) % 24;
    }

    let full_year = 2000i64 + (year as i64);
    let days = days_from_civil(full_year, month.clamp(1, 12) as i64, day.clamp(1, 31) as i64);
    let secs = days * 86_400 + (hour as i64) * 3600 + (min as i64) * 60 + (sec as i64);
    secs.max(0) as u64
}
