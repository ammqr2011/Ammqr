// SPDX-License-Identifier: GPL-3.0-only

//! SysTune: live system control center for Cortex Predictive AI, Prism
//! real-time Frosted Glass blur, startup daemons, and Capability Gate
//! sandboxing permissions (`/etc/caps.conf`).

#![no_std]
#![no_main]

use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::{
    caps_list, caps_toggle, cortex_prewarm, cortex_set_blur, cortex_set_enabled, cortex_status, hit,
};

libammqr::main!(main);

const W: usize = 580;
const H: usize = 390;

fn parse_bool(text: &str, key: &str) -> bool {
    text.lines()
        .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
        .is_some_and(|v| v.trim() == "true")
}

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        let st = cortex_status();
        let cp = caps_list();
        println!(
            "SysTune v1.0.0 ready (caps rules: {})\n{st}",
            cp.lines().count()
        );
        return 0;
    }
    let mut win = match Window::new("SysTune - Cortex AI & Capability Gate", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("SysTune v1.0.0:\n{}", cortex_status());
            return 0;
        }
    };

    let mut ctext = cortex_status();
    let mut caps_text = caps_list();
    let mut show_caps = false;
    let mut status = String::from("Live kernel telemetry & Capability Gate synced.");
    let mut last_poll = 0u64;

    loop {
        let cortex_on = parse_bool(&ctext, "enabled");
        let blur_on = parse_bool(&ctext, "blur");

        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Click { x, y, .. } => {
                    if hit(16, 46, 120, 28, x, y) {
                        cortex_set_enabled(!cortex_on);
                        ctext = cortex_status();
                        status = format!("Cortex AI set to {}", !cortex_on);
                    } else if hit(142, 46, 126, 28, x, y) {
                        cortex_set_blur(!blur_on);
                        ctext = cortex_status();
                        status = format!("Prism Frosted Glass set to {}", !blur_on);
                    } else if hit(274, 46, 114, 28, x, y) {
                        let n = cortex_prewarm();
                        ctext = cortex_status();
                        status = format!("Cortex pre-warmed {n} predicted target(s)");
                    } else if hit(394, 46, 168, 28, x, y) {
                        show_caps = !show_caps;
                        caps_text = caps_list();
                        status = if show_caps {
                            String::from("Viewing Capability Gate (/etc/caps.conf) — click a row to toggle.")
                        } else {
                            String::from("Viewing Cortex AI & Hyper-Native Runtime.")
                        };
                    } else if show_caps {
                        for idx in 0..9 {
                            let ry = 120 + idx as i32 * 24;
                            if hit(26, ry, 520, 22, x, y) && caps_toggle(idx) {
                                caps_text = caps_list();
                                status = format!("Toggled Capability Gate rule #{idx} and saved to /etc/caps.conf");
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        let now = time::uptime_ms();
        if now.saturating_sub(last_poll) >= 1200 {
            last_poll = now;
            ctext = cortex_status();
            caps_text = caps_list();
        }

        let si = libammqr::sysinfo();
        win.clear(0xf5f5f2);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, "SYSTUNE  |  Cortex AI + Prism Glass + Capability Gate  (Q:Quit)", 0x15803d);

        win.button(16, 46, 120, 28, if cortex_on { "Cortex: ON" } else { "Cortex: OFF" }, cortex_on);
        win.button(142, 46, 126, 28, if blur_on { "Glass: ON" } else { "Glass: OFF" }, blur_on);
        win.button(274, 46, 114, 28, "Pre-warm", false);
        win.button(
            394,
            46,
            168,
            28,
            if show_caps { "Back: Cortex" } else { "Permissions Table" },
            show_caps,
        );

        if show_caps {
            win.fill_rect(16, 86, W as i32 - 32, 260, 0xffffff);
            win.outline_rect(16, 86, W as i32 - 32, 260, 0xd8d8d2);
            win.text(26, 94, "Capability Gate Sandboxing (/etc/caps.conf) - click row to toggle", 0xe85d04);
            let lines: Vec<&str> = caps_text.lines().collect();
            if lines.is_empty() {
                win.text(26, 128, "No app overrides stored yet (all protected syscalls prompt on first use).", 0x5c5c58);
            } else {
                for (i, line) in lines.iter().take(9).enumerate() {
                    let ry = 120 + i as i32 * 24;
                    let allowed = line.ends_with("=allow");
                    win.fill_rect(26, ry, 520, 21, 0xeaeae5);
                    win.outline_rect(26, ry, 520, 21, if allowed { 0x15803d } else { 0xef4444 });
                    win.text(36, ry + 3, line, if allowed { 0x15803d } else { 0xb91c1c });
                }
            }
        } else {
            win.fill_rect(16, 86, 272, 260, 0xffffff);
            win.outline_rect(16, 86, 272, 260, 0xd8d8d2);
            win.text(26, 96, "Cortex Predictive Telemetry", 0xe85d04);
            for (i, line) in ctext.lines().take(12).enumerate() {
                win.text(26, 120 + i as i32 * 18, line, 0x141413);
            }

            win.fill_rect(298, 86, 266, 260, 0xffffff);
            win.outline_rect(298, 86, 266, 260, 0xd8d8d2);
            win.text(308, 96, "Hyper-Native Runtime", 0x141413);
            let mem_mb = si.memory_total / (1024 * 1024);
            let free_mb = si.memory_free / (1024 * 1024);
            let rows = [
                format!("Online SMP CPUs: {}", si.cpus),
                format!("Active Tasks:    {}", si.tasks),
                format!("Phys RAM:        {} / {} MiB", mem_mb.saturating_sub(free_mb), mem_mb),
                format!("Kernel Heap:     {} KiB", si.kernel_heap_used / 1024),
                format!("Cap Rules:       {}", caps_text.lines().count()),
                String::from("Services:"),
                String::from(" [ON] cortexd (Idle Pre-warmer)"),
                String::from(" [ON] prism (60 FPS + Modal)"),
                String::from(" [ON] ota (Ed25519 Atomic CoW)"),
                String::from(" [ON] capgate (Syscall Sandbox)"),
            ];
            for (i, line) in rows.iter().enumerate() {
                win.text(308, 122 + i as i32 * 20, line, if i >= 6 { 0x15803d } else { 0x141413 });
            }
        }

        win.text(16, H as i32 - 26, &status, 0xe85d04);
        win.present();
        time::sleep_ms(40);
    }
}
