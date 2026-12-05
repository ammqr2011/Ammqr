// SPDX-License-Identifier: GPL-3.0-only

//! Real x86_64 8042 PS/2 Keyboard (IRQ1) & Auxiliary Mouse (IRQ12) Driver.
//!
//! Feeds decoded hardware events into the lock-free `crate::input` ring so
//! `#![forbid(unsafe_code)]` kernel input and desktop modules receive real
//! keystrokes and pointer motion with zero polling overhead.

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use super::serial::{inb, outb};

const PS2_DATA: u16 = 0x60;
const PS2_STATUS: u16 = 0x64;
const PS2_CMD: u16 = 0x64;

static MOUSE_CYCLE: AtomicU8 = AtomicU8::new(0);
static MOUSE_B0: AtomicU8 = AtomicU8::new(0);
static MOUSE_B1: AtomicU8 = AtomicU8::new(0);
static EXTENDED_PREFIX: AtomicBool = AtomicBool::new(false);

fn wait_input_clear() {
    for _ in 0..10_000 {
        if (inb(PS2_STATUS) & 0x02) == 0 {
            return;
        }
        core::hint::spin_loop();
    }
}

fn wait_output_ready() -> bool {
    for _ in 0..10_000 {
        if (inb(PS2_STATUS) & 0x01) != 0 {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn mouse_write(cmd: u8) {
    wait_input_clear();
    outb(PS2_CMD, 0xD4);
    wait_input_clear();
    outb(PS2_DATA, cmd);
    let _ = wait_output_ready();
    let _ = inb(PS2_DATA);
}

/// Initializes 8042 PS/2 controller, enables IRQ1 (keyboard) & IRQ12 (mouse)
/// streaming mode, and flushes stale UEFI input bytes.
pub fn init() {
    // Flush any pending bytes
    for _ in 0..16 {
        if (inb(PS2_STATUS) & 0x01) != 0 {
            let _ = inb(PS2_DATA);
        }
    }
    // Enable auxiliary (mouse) PS/2 port
    wait_input_clear();
    outb(PS2_CMD, 0xA8);

    // Read controller config byte, enable IRQ1 + IRQ12 (bits 0 & 1), keep port clocks active
    wait_input_clear();
    outb(PS2_CMD, 0x20);
    let cfg = if wait_output_ready() { inb(PS2_DATA) } else { 0x03 };
    let new_cfg = (cfg | 0x03) & !0x30;
    wait_input_clear();
    outb(PS2_CMD, 0x60);
    wait_input_clear();
    outb(PS2_DATA, new_cfg);

    // Configure PS/2 mouse defaults & enable data reporting (0xF4)
    mouse_write(0xF6);
    mouse_write(0xF4);
}

/// Called from x86_64 IDT vector 33 (IRQ1).
/// Preserves `0xE0` extended scancodes (Arrows, Home, End, Delete, PageUp/Down)
/// by setting bit 7 (`code | 0x80`) on the delivered key scancode!
pub fn on_keyboard_irq() {
    let scancode = inb(PS2_DATA);
    if scancode == 0xE0 {
        EXTENDED_PREFIX.store(true, Ordering::Relaxed);
        return;
    }
    if scancode == 0xE1 {
        return;
    }
    let ext = EXTENDED_PREFIX.swap(false, Ordering::Relaxed);
    let released = (scancode & 0x80) != 0;
    let code = (scancode & 0x7F) | if ext { 0x80 } else { 0 };
    crate::input::push_key(code, !released);
}

/// Called from x86_64 IDT vector 44 (IRQ12).
pub fn on_mouse_irq() {
    let byte = inb(PS2_DATA);
    let cycle = MOUSE_CYCLE.load(Ordering::Relaxed);
    match cycle {
        0 => {
            if (byte & 0x08) != 0 {
                MOUSE_B0.store(byte, Ordering::Relaxed);
                MOUSE_CYCLE.store(1, Ordering::Relaxed);
            }
        }
        1 => {
            MOUSE_B1.store(byte, Ordering::Relaxed);
            MOUSE_CYCLE.store(2, Ordering::Relaxed);
        }
        _ => {
            let b0 = MOUSE_B0.load(Ordering::Relaxed);
            let b1 = MOUSE_B1.load(Ordering::Relaxed);
            MOUSE_CYCLE.store(0, Ordering::Relaxed);
            let dx = b1 as i8 as i16;
            let dy = -(byte as i8 as i16);
            let buttons = b0 & 0x07;
            crate::input::push_mouse(dx, dy, buttons);
        }
    }
}
