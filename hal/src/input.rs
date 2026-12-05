// SPDX-License-Identifier: GPL-3.0-only

//! Dual-Arch Lock-Free Hardware Input Event Ring (`ammqr-hal::input`).
//!
//! Receives real hardware keystrokes and pointer motion from `x86_64` PS/2
//! IRQ1/IRQ12, VirtIO-Input, and UART debug input without allocating or locking.

use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const RING_CAP: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HardwareInputEvent {
    Key { scancode: u8, pressed: bool },
    Mouse { dx: i16, dy: i16, buttons: u8 },
    MouseAbs { x_norm: u16, y_norm: u16, buttons: u8 },
}

static RING: [AtomicU64; RING_CAP] = [const { AtomicU64::new(0) }; RING_CAP];
static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);

fn push_packed(packed: u64) {
    let head = HEAD.load(Ordering::Relaxed);
    let next = (head + 1) % RING_CAP;
    if next == TAIL.load(Ordering::Acquire) {
        return; // Ring full — drop gracefully instead of blocking in IRQ
    }
    RING[head].store(packed, Ordering::Relaxed);
    HEAD.store(next, Ordering::Release);
}

pub fn push_key(scancode: u8, pressed: bool) {
    let packed = (1u64 << 56) | ((pressed as u64) << 8) | (scancode as u64);
    push_packed(packed);
}

pub fn push_mouse(dx: i16, dy: i16, buttons: u8) {
    let packed = (2u64 << 56)
        | ((buttons as u64) << 32)
        | (((dy as u16) as u64) << 16)
        | ((dx as u16) as u64);
    push_packed(packed);
}

pub fn push_mouse_abs(x_norm: u16, y_norm: u16, buttons: u8) {
    let packed = (3u64 << 56)
        | ((buttons as u64) << 32)
        | ((y_norm as u64) << 16)
        | (x_norm as u64);
    push_packed(packed);
}

/// Pops the next hardware input event (non-blocking, safe from `#![forbid(unsafe_code)]` kernel).
pub fn pop_event() -> Option<HardwareInputEvent> {
    let tail = TAIL.load(Ordering::Relaxed);
    if tail == HEAD.load(Ordering::Acquire) {
        return None;
    }
    let packed = RING[tail].load(Ordering::Relaxed);
    TAIL.store((tail + 1) % RING_CAP, Ordering::Release);
    match packed >> 56 {
        1 => Some(HardwareInputEvent::Key {
            scancode: (packed & 0xFF) as u8,
            pressed: ((packed >> 8) & 1) != 0,
        }),
        2 => Some(HardwareInputEvent::Mouse {
            dx: (packed & 0xFFFF) as u16 as i16,
            dy: ((packed >> 16) & 0xFFFF) as u16 as i16,
            buttons: ((packed >> 32) & 0xFF) as u8,
        }),
        3 => Some(HardwareInputEvent::MouseAbs {
            x_norm: (packed & 0xFFFF) as u16,
            y_norm: ((packed >> 16) & 0xFFFF) as u16,
            buttons: ((packed >> 32) & 0xFF) as u8,
        }),
        _ => None,
    }
}

/// Initializes platform-native HID input controllers (8042 PS/2 on x86_64).
pub fn init() {
    #[cfg(target_arch = "x86_64")]
    crate::arch::x86_64::ps2::init();
}
