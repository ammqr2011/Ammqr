// SPDX-License-Identifier: GPL-3.0-only

//! x86_64 16550A COM1 serial port driver (`0x3F8`, 115200 8N1).

const COM1: u16 = 0x3F8;

#[inline]
pub fn outb(port: u16, val: u8) {
    // SAFETY: Caller is in Ring-0 HAL accessing a known x86 I/O port.
    unsafe {
        core::arch::asm!("out dx, al", in("dx") port, in("al") val, options(nomem, nostack, preserves_flags));
    }
}

#[inline]
pub fn inb(port: u16) -> u8 {
    let val: u8;
    // SAFETY: Caller is in Ring-0 HAL reading a known x86 I/O port.
    unsafe {
        core::arch::asm!("in al, dx", out("al") val, in("dx") port, options(nomem, nostack, preserves_flags));
    }
    val
}

pub fn init() {
    outb(COM1 + 1, 0x00); // Disable interrupts
    outb(COM1 + 3, 0x80); // Enable DLAB
    outb(COM1, 0x01); // Divisor low (115200 baud)
    outb(COM1 + 1, 0x00); // Divisor high
    outb(COM1 + 3, 0x03); // 8 bits, no parity, 1 stop bit
    outb(COM1 + 2, 0xC7); // Enable FIFO, clear, 14-byte threshold
    outb(COM1 + 4, 0x0B); // IRQs enabled, RTS/DSR set
}

pub fn write_byte(byte: u8) {
    let mut spins = 0u32;
    while (inb(COM1 + 5) & 0x20) == 0 {
        core::hint::spin_loop();
        spins += 1;
        if spins > 100_000 {
            break;
        }
    }
    outb(COM1, byte);
}

pub fn try_read_byte() -> Option<u8> {
    if (inb(COM1 + 5) & 1) != 0 {
        Some(inb(COM1))
    } else {
        None
    }
}
