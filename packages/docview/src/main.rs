// SPDX-License-Identifier: GPL-3.0-only

//! DocView: rich-typography Markdown, code documentation, and e-book reader
//! supporting AQFS documents, syntax-colored headers/code blocks, and reader themes.

#![no_std]
#![no_main]

use libammqr::fs;
use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::hit;

libammqr::main!(main);

const W: usize = 580;
const H: usize = 400;

const HANDBOOK: &str = "\
# Ammqr OS v1.0 Hyper-Native Handbook
> Zero-overhead predictive framekernel for x86_64 and ARM64.

## 1. Cortex Predictive AI
- Learns app launch transitions with a bounded 256 KiB RAM cache.
- Pre-warms top .aqp packages silently only while CPUs are idle.
- Boosts foreground Ring 3 priority and compresses sleeping layers.

## 2. Prism3D & Frosted Glass
- Dual-Kawase 2x downsampled blur powered by 64-bit SWAR SIMD.
- Four Virtual Desktop Spaces and edge Window Snap.
- Fixed-point Z-buffered Prism3D engine for games and Matrix 3D plots.

## 3. Linuxulator & Mesh Compute
`linux /bin/linux-hello`
`mesh compute primes 10000`

## 4. AQFS Copy-on-Write Time Machine
- Open Chronos to scrub through up to 64 atomic CoW snapshots.
- Every write is checksummed; rollback takes one click.

## 5. Orb Package Ecosystem
`orb list`
`orb install hypercube3d`
";

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        println!("DocView v1.0.0 ready (Markdown & AQFS reader, {} lines built-in handbook)", HANDBOOK.lines().count());
        return 0;
    }
    let mut win = match Window::new("DocView - Markdown & Docs Reader", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("{HANDBOOK}");
            return 0;
        }
    };

    let mut title = String::from("Ammqr v1.0 Handbook");
    let mut content = String::from(HANDBOOK);
    if !args.trim().is_empty()
        && let Ok(text) = fs::read_to_string(args.trim())
    {
        title = String::from(args.trim());
        content = text;
    }

    let mut scroll = 0usize;
    let mut sepia = false;

    loop {
        let total_lines = content.lines().count();
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Key(b'j') | Event::Key(b's') => {
                    if scroll + 1 < total_lines {
                        scroll += 1;
                    }
                }
                Event::Key(b'k') | Event::Key(b'w') => {
                    scroll = scroll.saturating_sub(1);
                }
                Event::Key(b't') | Event::Key(b'T') => sepia = !sepia,
                Event::Click { x, y, .. } => {
                    if hit(16, 44, 110, 26, x, y) {
                        title = String::from("Ammqr v1.0 Handbook");
                        content = String::from(HANDBOOK);
                        scroll = 0;
                    } else if hit(132, 44, 126, 26, x, y) {
                        if let Ok(s) = fs::read_to_string("/etc/ammqr-release") {
                            title = String::from("/etc/ammqr-release");
                            content = s;
                            scroll = 0;
                        } else if let Ok(s) = fs::read_to_string("/etc/hostname") {
                            title = String::from("/etc/hostname");
                            content = format!("# Hostname\n\n`{}`\n", s.trim());
                            scroll = 0;
                        }
                    } else if hit(264, 44, 96, 26, x, y) {
                        sepia = !sepia;
                    } else if hit(368, 44, 84, 26, x, y) {
                        scroll = scroll.saturating_sub(4);
                    } else if hit(458, 44, 84, 26, x, y) {
                        scroll = (scroll + 4).min(total_lines.saturating_sub(1));
                    }
                }
                _ => {}
            }
        }
        let lines: Vec<&str> = content.lines().collect();

        let bg = if sepia { 0xf3ede2 } else { 0xf5f5f2 };
        let fg = if sepia { 0x2c241b } else { 0x141413 };
        win.clear(bg);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, &format!("DOCVIEW  |  {title}  |  J/K Scroll  T:Theme  Q:Quit"), 0xe85d04);

        win.button(16, 44, 110, 26, "Handbook", title.contains("Handbook"));
        win.button(132, 44, 126, 26, "System Info", !title.contains("Handbook"));
        win.button(264, 44, 96, 26, if sepia { "Dark" } else { "Sepia" }, sepia);
        win.button(368, 44, 84, 26, "PgUp", false);
        win.button(458, 44, 84, 26, "PgDn", false);

        win.fill_rect(16, 80, W as i32 - 32, 304, if sepia { 0xfaf6ee } else { 0xffffff });
        win.outline_rect(16, 80, W as i32 - 32, 304, 0xd8d8d2);

        let mut y = 92;
        for line in lines.iter().skip(scroll).take(14) {
            let trimmed = line.trim();
            if let Some(h1) = trimmed.strip_prefix("# ") {
                win.text(28, y, h1, 0xe85d04);
                win.fill_rect(28, y + 17, 360, 1, 0x141413);
            } else if let Some(h2) = trimmed.strip_prefix("## ") {
                win.text(28, y, h2, 0x141413);
            } else if let Some(q) = trimmed.strip_prefix("> ") {
                win.fill_rect(28, y, 3, 16, 0x15803d);
                win.text(38, y, q, 0x5c5c58);
            } else if trimmed.starts_with('`') && trimmed.ends_with('`') && trimmed.len() >= 2 {
                let code = &trimmed[1..trimmed.len() - 1];
                win.fill_rect(28, y - 1, 460, 18, 0xf5f5f2);
                win.text(36, y, code, 0x15803d);
            } else if let Some(bullet) = trimmed.strip_prefix("- ") {
                win.circle(34, y + 8, 2, 0x141413);
                let s: String = bullet.chars().take(62).collect();
                win.text(44, y, &s, fg);
            } else {
                let s: String = line.chars().take(64).collect();
                win.text(28, y, &s, fg);
            }
            y += 20;
        }

        win.present();
        time::sleep_ms(40);
    }
}
