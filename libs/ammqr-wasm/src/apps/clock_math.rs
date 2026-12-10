// SPDX-License-Identifier: GPL-3.0-only

//! Pure calendar / time-zone arithmetic for Clock (no GUI, no host access).
//!
//! The host (browser) reports the real civil date and its UTC offset through
//! `wasm_set_date`; everything here is derived from those numbers. If the host never
//! reports them the Clock falls back to UTC and shows no "today" marker.

/// Days since 1970-01-01 for a proleptic Gregorian civil date.
pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(if m <= 2 { y - 1 } else { y });
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil date for a day count since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
    }
}

/// Weekday with Monday = 0 … Sunday = 6.
pub fn weekday_mon0(y: i32, m: u32, d: u32) -> u32 {
    (days_from_civil(y, m, d) + 3).rem_euclid(7) as u32
}

pub fn month_name(m: u32, tr: bool) -> &'static str {
    const EN: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
        "December",
    ];
    const TR: [&str; 12] = [
        "Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık",
    ];
    let i = (m.clamp(1, 12) - 1) as usize;
    if tr { TR[i] } else { EN[i] }
}

pub fn weekday_short(i: usize, tr: bool) -> &'static str {
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const TR: [&str; 7] = ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"];
    if tr { TR[i % 7] } else { EN[i % 7] }
}

/// Moves a month by `delta` (−1 / +1) rolling the year.
pub fn shift_month(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let idx = y * 12 + (m as i32 - 1) + delta;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

// ───────────────────────────── time zones ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DstRule {
    None,
    /// EU: last Sunday of March 01:00 UTC → last Sunday of October 01:00 UTC.
    Eu,
    /// US: second Sunday of March 02:00 local → first Sunday of November 02:00 local.
    Us,
}

#[derive(Clone, Copy, Debug)]
pub struct Zone {
    pub name_en: &'static str,
    pub name_tr: &'static str,
    pub std_offset_min: i32,
    pub dst: DstRule,
}

pub const ZONES: [Zone; 6] = [
    Zone { name_en: "UTC", name_tr: "UTC", std_offset_min: 0, dst: DstRule::None },
    Zone { name_en: "London", name_tr: "Londra", std_offset_min: 0, dst: DstRule::Eu },
    Zone { name_en: "Istanbul", name_tr: "İstanbul", std_offset_min: 180, dst: DstRule::None },
    Zone { name_en: "New York", name_tr: "New York", std_offset_min: -300, dst: DstRule::Us },
    Zone { name_en: "Dubai", name_tr: "Dubai", std_offset_min: 240, dst: DstRule::None },
    Zone { name_en: "Tokyo", name_tr: "Tokyo", std_offset_min: 540, dst: DstRule::None },
];

/// Day-of-month of the `nth` (1-based) Sunday of `m`, or the last Sunday when `nth == 0`.
fn sunday_of(y: i32, m: u32, nth: u32) -> u32 {
    if nth == 0 {
        let last = days_in_month(y, m);
        let wd = weekday_mon0(y, m, last); // Sunday = 6
        last - (wd + 1) % 7
    } else {
        let first_wd = weekday_mon0(y, m, 1);
        let first_sun = 1 + (6 + 7 - first_wd) % 7;
        first_sun + (nth - 1) * 7
    }
}

/// UTC offset (minutes) of `zone` at the given UTC instant.
pub fn zone_offset_at(zone: &Zone, utc_minutes_since_epoch: i64) -> i32 {
    let (y, _, _) = civil_from_days(utc_minutes_since_epoch.div_euclid(1440));
    let std = zone.std_offset_min;
    match zone.dst {
        DstRule::None => std,
        DstRule::Eu => {
            let start = days_from_civil(y, 3, sunday_of(y, 3, 0)) * 1440 + 60;
            let end = days_from_civil(y, 10, sunday_of(y, 10, 0)) * 1440 + 60;
            if (start..end).contains(&utc_minutes_since_epoch) { std + 60 } else { std }
        }
        DstRule::Us => {
            let start = days_from_civil(y, 3, sunday_of(y, 3, 2)) * 1440 + 120 - i64::from(std);
            let end = days_from_civil(y, 11, sunday_of(y, 11, 1)) * 1440 + 120 - i64::from(std + 60);
            if (start..end).contains(&utc_minutes_since_epoch) { std + 60 } else { std }
        }
    }
}

/// `UTC`, `UTC+3`, `UTC-5`, `UTC+5:30`.
pub fn offset_label(offset_min: i32) -> String {
    if offset_min == 0 {
        return "UTC".into();
    }
    let sign = if offset_min < 0 { '-' } else { '+' };
    let a = offset_min.abs();
    if a % 60 == 0 { format!("UTC{sign}{}", a / 60) } else { format!("UTC{sign}{}:{:02}", a / 60, a % 60) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneTime {
    pub hour: u32,
    pub min: u32,
    /// −1 yesterday, 0 same day, +1 tomorrow, relative to the host's local date.
    pub day_delta: i32,
    pub offset_min: i32,
}

/// Converts the host's local wall-clock time into `zone` time.
///
/// `local_date` is `None` when the host never reported its date (DST is then evaluated for
/// 1 Jan 2026 and `day_delta` is still relative to the local day).
pub fn zone_time(
    local_date: Option<(i32, u32, u32)>,
    local_hm: (u32, u32),
    host_offset_min: i32,
    zone: &Zone,
) -> ZoneTime {
    let (y, m, d) = local_date.unwrap_or((2026, 1, 1));
    let local_total = days_from_civil(y, m, d) * 1440 + i64::from(local_hm.0) * 60 + i64::from(local_hm.1);
    let utc = local_total - i64::from(host_offset_min);
    let off = zone_offset_at(zone, utc);
    let zone_total = utc + i64::from(off);
    let day_delta = zone_total.div_euclid(1440) - local_total.div_euclid(1440);
    let in_day = zone_total.rem_euclid(1440);
    ZoneTime {
        hour: (in_day / 60) as u32,
        min: (in_day % 60) as u32,
        day_delta: day_delta.clamp(-1, 1) as i32,
        offset_min: off,
    }
}

// ───────────────────────────── tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_and_round_trip() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_017), (2000, 3, 1));
        for z in [-800_000i64, -1, 0, 1, 19_000, 20_800, 100_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
    }

    #[test]
    fn weekdays_and_months() {
        assert_eq!(weekday_mon0(1970, 1, 1), 3); // Thursday
        assert_eq!(weekday_mon0(2000, 1, 1), 5); // Saturday
        assert_eq!(weekday_mon0(2024, 2, 29), 3); // Thursday
        assert_eq!(weekday_mon0(2026, 12, 30), 2); // Wednesday
        assert_eq!(weekday_mon0(2026, 3, 1), 6); // Sunday
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
        assert_eq!(shift_month(2026, 1, -1), (2025, 12));
        assert_eq!(shift_month(2026, 6, 1), (2026, 7));
        assert_eq!(month_name(12, false), "December");
        assert_eq!(month_name(12, true), "Aralık");
        assert_eq!(weekday_short(0, true), "Pzt");
        assert_eq!(weekday_short(6, false), "Sun");
    }

    #[test]
    fn dst_transitions() {
        let london = &ZONES[1];
        let ny = &ZONES[3];
        let t = |y: i32, m: u32, d: u32, h: i64, mi: i64| days_from_civil(y, m, d) * 1440 + h * 60 + mi;
        // EU 2026: DST starts Sun 29 Mar 01:00 UTC, ends Sun 25 Oct 01:00 UTC
        assert_eq!(zone_offset_at(london, t(2026, 3, 29, 0, 59)), 0);
        assert_eq!(zone_offset_at(london, t(2026, 3, 29, 1, 0)), 60);
        assert_eq!(zone_offset_at(london, t(2026, 10, 25, 0, 59)), 60);
        assert_eq!(zone_offset_at(london, t(2026, 10, 25, 1, 0)), 0);
        assert_eq!(zone_offset_at(london, t(2026, 7, 1, 12, 0)), 60);
        assert_eq!(zone_offset_at(london, t(2026, 1, 15, 12, 0)), 0);
        // US 2026: starts Sun 8 Mar 02:00 EST (07:00 UTC), ends Sun 1 Nov 02:00 EDT (06:00 UTC)
        assert_eq!(zone_offset_at(ny, t(2026, 3, 8, 6, 59)), -300);
        assert_eq!(zone_offset_at(ny, t(2026, 3, 8, 7, 0)), -240);
        assert_eq!(zone_offset_at(ny, t(2026, 11, 1, 5, 59)), -240);
        assert_eq!(zone_offset_at(ny, t(2026, 11, 1, 6, 0)), -300);
        assert_eq!(zone_offset_at(&ZONES[5], t(2026, 7, 1, 0, 0)), 540); // Tokyo never shifts
        assert_eq!(sunday_of(2026, 3, 0), 29);
        assert_eq!(sunday_of(2026, 3, 2), 8);
        assert_eq!(sunday_of(2026, 11, 1), 1);
    }

    #[test]
    fn world_clock_from_host_offset() {
        // Host in Istanbul (UTC+3) at 15:30 on 2026-12-09 → UTC 12:30
        let host = Some((2026, 12, 9));
        let z = |i: usize| zone_time(host, (15, 30), 180, &ZONES[i]);
        assert_eq!((z(0).hour, z(0).min, z(0).day_delta), (12, 30, 0)); // UTC
        assert_eq!((z(1).hour, z(1).min), (12, 30)); // London winter = UTC+0
        assert_eq!((z(2).hour, z(2).min), (15, 30)); // Istanbul == local
        assert_eq!((z(3).hour, z(3).min, z(3).offset_min), (7, 30, -300)); // New York
        assert_eq!((z(5).hour, z(5).min), (21, 30)); // Tokyo
        // 23:00 Istanbul → Tokyo 05:00 next day
        let t = zone_time(host, (23, 0), 180, &ZONES[5]);
        assert_eq!((t.hour, t.min, t.day_delta), (5, 0, 1));
        // 01:00 Istanbul → New York 17:00 previous day
        let n = zone_time(host, (1, 0), 180, &ZONES[3]);
        assert_eq!((n.hour, n.min, n.day_delta), (17, 0, -1));
        // Summer: host UTC (offset 0) at 12:00 on 2026-07-01 → London 13:00 (BST), NY 08:00 (EDT)
        let s = Some((2026, 7, 1));
        assert_eq!(zone_time(s, (12, 0), 0, &ZONES[1]).hour, 13);
        assert_eq!(zone_time(s, (12, 0), 0, &ZONES[3]).hour, 8);
        // Unknown host offset defaults to UTC (0): local == UTC
        assert_eq!(zone_time(None, (10, 5), 0, &ZONES[0]).hour, 10);
    }

    #[test]
    fn offset_labels() {
        assert_eq!(offset_label(0), "UTC");
        assert_eq!(offset_label(180), "UTC+3");
        assert_eq!(offset_label(-300), "UTC-5");
        assert_eq!(offset_label(330), "UTC+5:30");
        assert_eq!(offset_label(-210), "UTC-3:30");
    }
}
