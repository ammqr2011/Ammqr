// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr v1.0 Hyper-Native Ring 3 APIs: Audio, Network, Cortex AI, and
//! fixed-point 3D math helpers (pure integer, zero FPU required).

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::sys;

/// Plays a PCM tone at `hz` for `ms` milliseconds via the kernel AC97/HDA driver.
pub fn audio_play(hz: u32, ms: u32) -> i64 {
    sys::syscall2(sys::AUDIO_PLAY, hz as u64, ms as u64)
}

/// Plays the built-in Ammqr startup chime via AC97/HDA.
pub fn audio_chime() -> i64 {
    sys::syscall2(sys::AUDIO_PLAY, 0, 0)
}

/// Performs a live HTTP/1.1 GET request via the kernel network stack.
pub fn net_http_get(url: &str, max_bytes: usize) -> Result<Vec<u8>, i64> {
    let mut buf = vec![0u8; max_bytes.min(64 * 1024)];
    let n = sys::syscall4(
        sys::NET_HTTP,
        url.as_ptr() as u64,
        url.len() as u64,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if n < 0 {
        return Err(n);
    }
    buf.truncate(n as usize);
    Ok(buf)
}

/// Sends an ICMP echo request and returns RTT in microseconds.
pub fn net_ping(host: &str) -> Result<u64, i64> {
    let r = sys::syscall2(sys::NET_PING, host.as_ptr() as u64, host.len() as u64);
    if r < 0 { Err(r) } else { Ok(r as u64) }
}

/// Returns live NIC + protocol statistics as key=value lines.
pub fn net_status() -> String {
    let mut buf = vec![0u8; 2048];
    let n = sys::syscall2(sys::NET_STATUS, buf.as_mut_ptr() as u64, buf.len() as u64);
    if n <= 0 {
        return String::from("driver=offline\n");
    }
    buf.truncate(n as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Returns live Cortex AI & Prism frosted glass telemetry as key=value lines.
pub fn cortex_status() -> String {
    let mut buf = vec![0u8; 2048];
    let n = sys::syscall4(
        sys::CORTEX_CTRL,
        0,
        0,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if n <= 0 {
        return String::new();
    }
    buf.truncate(n as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Enables or disables Cortex predictive pre-warming.
pub fn cortex_set_enabled(on: bool) {
    sys::syscall2(sys::CORTEX_CTRL, 1, u64::from(on));
}

/// Enables or disables Prism real-time frosted glass blur.
pub fn cortex_set_blur(on: bool) {
    sys::syscall2(sys::CORTEX_CTRL, 2, u64::from(on));
}

/// Triggers immediate Cortex predictive pre-warm of top `.aqp` targets.
pub fn cortex_prewarm() -> i64 {
    sys::syscall1(sys::CORTEX_CTRL, 3)
}

/// Lists persisted Capability Gate policies (`app|cap=allow|deny`).
pub fn caps_list() -> String {
    let mut buf = vec![0u8; 2048];
    let n = sys::syscall4(
        sys::CORTEX_CTRL,
        4,
        0,
        buf.as_mut_ptr() as u64,
        buf.len() as u64,
    );
    if n <= 0 {
        return String::new();
    }
    buf.truncate(n as usize);
    String::from_utf8_lossy(&buf).into_owned()
}

/// Toggles capability policy at index `idx` between Allow and Deny.
pub fn caps_toggle(idx: usize) -> bool {
    sys::syscall2(sys::CORTEX_CTRL, 5, idx as u64) > 0
}

/// Fixed-point sine (`angle_256` in `0..256`, output in `-1024..=1024`).
pub fn sin1024(angle_256: i32) -> i32 {
    let a = angle_256.rem_euclid(256);
    let (neg, x) = if a < 128 { (false, a) } else { (true, a - 128) };
    let p = (x as i64) * ((128 - x) as i64);
    let val = ((16 * p * 1024) / (5 * 128 * 128 - 4 * p).max(1)) as i32;
    if neg { -val } else { val }
}

/// Fixed-point cosine (`angle_256` in `0..256`, output in `-1024..=1024`).
pub fn cos1024(angle_256: i32) -> i32 {
    sin1024(angle_256 + 64)
}

/// Hit-tests rectangle `(x, y, w, h)` against `(px, py)`.
pub fn hit(x: i32, y: i32, w: i32, h: i32, px: i32, py: i32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}
