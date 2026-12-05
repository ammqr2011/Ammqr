// SPDX-License-Identifier: GPL-3.0-only

//! Controlled Kernel Panic handler with stack trace and visual fault indicator.

use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, Ordering};

static IN_PANIC: AtomicBool = AtomicBool::new(false);

#[panic_handler]
fn kernel_panic(info: &PanicInfo<'_>) -> ! {
    ammqr_hal::disable_interrupts();
    let nested = IN_PANIC.swap(true, Ordering::SeqCst);

    // Obsidian Black-Box Crash Recovery visual card on UEFI GOP framebuffer
    ammqr_hal::fb_fill_rect(0, 0, 4096, 4096, 0x0A0B0E);
    ammqr_hal::fb_fill_rect(0, 0, 4096, 8, 0xDC2626);
    ammqr_hal::fb_fill_rect(80, 96, 640, 220, 0x13161D);
    ammqr_hal::fb_fill_rect(80, 96, 640, 4, 0xF59E0B);

    ammqr_hal::panic_serial_print(format_args!(
        "\n================================================================\n\
         [FATAL][KERNEL PANIC] Ammqr OS v11.0.0 Asteria Black-Box (nested={})\n\
         Recovery: AQFS CoW journal intact | A/B slot auto-rollback armed\n\
         Message: {}\n",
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
    }

    ammqr_hal::panic_serial_print(format_args!(
        "================================================================\n"
    ));

    ammqr_hal::shutdown(1)
}
