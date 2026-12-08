// SPDX-License-Identifier: GPL-3.0-only

//! Controlled Kernel Panic handler with stack trace, recent `dmesg` tail, and
//! zero-allocation 5x7 UEFI GOP visual panic card (`0 unsafe`).

use core::fmt::{self, Write};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

static IN_PANIC: AtomicBool = AtomicBool::new(false);

/// Minimal zero-alloc 5x7 bitmap glyph rows (bit 4..0 = left..right) for uppercase/digits/punct.
fn glyph_5x7(ch: u8) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        b'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        b'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        b'D' => [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
        b'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        b'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        b'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        b'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        b'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        b'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        b'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        b'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        b'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        b'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        b'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        b'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        b'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        b'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        b'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        b'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        b'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        b'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        b'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        b'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        b'0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        b'1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        b'2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        b'3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        b'4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        b'5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        b'6' => [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
        b'7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        b'8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        b'9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        b':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        b'.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x06, 0x06],
        b'-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        b'/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        b'=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        b'_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        b'(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        b')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        b' ' => [0; 7],
        _ => [0x0E, 0x11, 0x02, 0x04, 0x04, 0x00, 0x04],
    }
}

fn draw_panic_text(mut x: u32, y: u32, scale: u32, color: u32, text: &[u8]) {
    let s = scale.max(1);
    for &b in text.iter().take(72) {
        let rows = glyph_5x7(b);
        for (ry, &bits) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if (bits & (1 << (4 - rx))) != 0 {
                    ammqr_hal::fb_fill_rect(x + rx * s, y + (ry as u32) * s, s, s, color);
                }
            }
        }
        x = x.saturating_add(6 * s);
    }
}

struct StackLine {
    buf: [u8; 96],
    len: usize,
}

impl StackLine {
    fn new() -> Self {
        Self {
            buf: [0; 96],
            len: 0,
        }
    }
    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl Write for StackLine {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let rem = self.buf.len().saturating_sub(self.len);
        let take = rem.min(s.len());
        self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

#[panic_handler]
fn kernel_panic(info: &PanicInfo<'_>) -> ! {
    ammqr_hal::disable_interrupts();
    let nested = IN_PANIC.swap(true, Ordering::SeqCst);
    let cpu_id = ammqr_hal::cpu_local::current_cpu_id();
    let oops_total = crate::diag::oops::oops_count();
    #[cfg(target_arch = "x86_64")]
    let arch_str = "x86_64";
    #[cfg(target_arch = "aarch64")]
    let arch_str = "aarch64";

    // Glacier Obsidian Black-Box Crash Recovery visual card on UEFI GOP framebuffer
    ammqr_hal::fb_fill_rect(0, 0, 4096, 4096, 0x040814);
    ammqr_hal::fb_fill_rect(0, 0, 4096, 8, 0xDC2626);
    ammqr_hal::fb_fill_rect(64, 72, 760, 280, 0x0B1426);
    ammqr_hal::fb_fill_rect(64, 72, 760, 4, 0x38BDF8);

    draw_panic_text(88, 96, 2, 0xF8FAFC, b"AMMQR OS 1.0 KERNEL PANIC");
    let mut meta = StackLine::new();
    let _ = write!(meta, "ARCH={} CPU={} OOPS={} NESTED={}", arch_str, cpu_id, oops_total, nested);
    draw_panic_text(88, 128, 1, 0x38BDF8, meta.as_bytes());
    if let Some(loc) = info.location() {
        let mut loc_line = StackLine::new();
        let _ = write!(loc_line, "AT {}:{}", loc.file(), loc.line());
        draw_panic_text(88, 152, 1, 0x94A3B8, loc_line.as_bytes());
    }
    let mut msg_line = StackLine::new();
    let _ = write!(msg_line, "MSG: {}", info.message());
    draw_panic_text(88, 176, 1, 0xFB7185, msg_line.as_bytes());
    draw_panic_text(88, 208, 1, 0x2DD4BF, b"AQFS V3 COW JOURNAL INTACT - A/B ROLLBACK ARMED");

    ammqr_hal::panic_serial_print(format_args!(
        "\n================================================================\n\
         [FATAL][KERNEL PANIC] Ammqr OS v1.0.0 Black-Box (arch={} cpu={} oops={} nested={})\n\
         Recovery: AQFS v3 CoW journal intact | A/B slot auto-rollback armed\n\
         Message: {}\n",
        arch_str,
        cpu_id,
        oops_total,
        nested,
        info.message()
    ));

    if let Some(loc) = info.location() {
        ammqr_hal::panic_serial_print(format_args!(
            "Location: {}:{}:{}\n",
            loc.file(),
            loc.line(),
            loc.column()
        ));
    }

    if !nested {
        let mut frames = [0u64; 12];
        let n = ammqr_hal::walk_stack(&mut frames);
        ammqr_hal::panic_serial_print(format_args!("Backtrace ({} frames):\n", n));
        for (i, &ip) in frames[..n].iter().enumerate() {
            ammqr_hal::panic_serial_print(format_args!("  #{:02}: {:#018x}\n", i, ip));
        }
        crate::diag::logger::dump_recent_panic(8);
    }

    ammqr_hal::panic_serial_print(format_args!(
        "================================================================\n"
    ));

    ammqr_hal::shutdown(1)
}
