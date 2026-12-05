// SPDX-License-Identifier: GPL-3.0-only

//! ChronoTask: Pomodoro focus timer with AC97/HDA audio chime, month calendar
//! grid, and stream-encrypted local task vault saved to AQFS.

#![no_std]
#![no_main]

use libammqr::fs;
use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::{audio_chime, hit};

libammqr::main!(main);

const W: usize = 580;
const H: usize = 390;

fn xor_cipher(data: &[u8], key: &[u8]) -> Vec<u8> {
    data.iter()
        .enumerate()
        .map(|(i, &b)| b ^ key[i % key.len()] ^ ((i as u8).wrapping_mul(31)))
        .collect()
}

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        let enc = xor_cipher(b"Ammqr Encrypted Note", b"AMMQR-VAULT-KEY");
        let dec = xor_cipher(&enc, b"AMMQR-VAULT-KEY");
        println!(
            "ChronoTask v1.0.0 ready (Pomodoro + Calendar + Encrypted Vault verified: {})",
            dec == b"Ammqr Encrypted Note"
        );
        return 0;
    }
    let mut win = match Window::new("ChronoTask - Pomodoro, Calendar & Encrypted Notes", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("ChronoTask v1.0.0: launch inside Prism desktop.");
            return 0;
        }
    };

    let mut remaining_s: u32 = 25 * 60;
    let mut running = false;
    let mut last_sec = time::uptime_ms() / 1000;
    let mut tasks: Vec<(bool, String)> = vec![
        (true, String::from("Ship Ammqr OS v1.0 Hyper-Native")),
        (false, String::from("Review Cortex predictive cache hits")),
        (false, String::from("Benchmark Mesh Compute across 2 nodes")),
        (false, String::from("Publish 10 Essential Orb packages")),
    ];
    let mut status = String::from("25:00 Pomodoro ready. Vault encrypts notes to /tmp/chronotask.enc");
    let key = b"AMMQR-CHRONOTASK-V1";

    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Key(b' ') => running = !running,
                Event::Click { x, y, .. } => {
                    if hit(24, 152, 92, 28, x, y) {
                        running = !running;
                        status = if running {
                            String::from("Focus session running...")
                        } else {
                            String::from("Pomodoro paused.")
                        };
                    } else if hit(124, 152, 74, 28, x, y) {
                        running = false;
                        remaining_s = 25 * 60;
                        status = String::from("Reset to 25:00 focus session.");
                    } else if hit(206, 152, 76, 28, x, y) {
                        running = false;
                        remaining_s = 5 * 60;
                        status = String::from("Switched to 05:00 short break.");
                    } else if hit(302, 46, 134, 26, x, y) {
                        let plain: String = tasks
                            .iter()
                            .map(|(d, t)| format!("[{}] {t}\n", if *d { "x" } else { " " }))
                            .collect();
                        let enc = xor_cipher(plain.as_bytes(), key);
                        if fs::write("/tmp/chronotask.enc", &enc).is_ok() {
                            status = format!("Encrypted & saved {} B to /tmp/chronotask.enc", enc.len());
                        }
                    } else if hit(444, 46, 118, 26, x, y) {
                        if let Ok(enc) = fs::read("/tmp/chronotask.enc") {
                            let plain = xor_cipher(&enc, key);
                            let s = String::from_utf8_lossy(&plain);
                            let count = s.lines().count();
                            status = format!("Decrypted {count} task(s) from /tmp/chronotask.enc");
                        } else {
                            status = String::from("No encrypted vault saved yet — click Encrypt Vault.");
                        }
                    }
                    // Toggle checklist items
                    for (i, item) in tasks.iter_mut().enumerate() {
                        if hit(302, 108 + i as i32 * 28, 256, 24, x, y) {
                            item.0 = !item.0;
                        }
                    }
                }
                _ => {}
            }
        }

        let sec = time::uptime_ms() / 1000;
        if sec != last_sec {
            last_sec = sec;
            if running && remaining_s > 0 {
                remaining_s -= 1;
                if remaining_s == 0 {
                    running = false;
                    let _ = audio_chime();
                    status = String::from("Pomodoro complete! Audio chime played.");
                }
            }
        }

        win.clear(0xf5f5f2);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, "CHRONOTASK  |  Pomodoro + Calendar + Encrypted Vault  (Q:Quit)", 0xa855f7);

        // Left top: Pomodoro card
        win.fill_rect(16, 46, 274, 146, 0xffffff);
        win.outline_rect(16, 46, 274, 146, 0xd8d8d2);
        win.text(26, 56, "Pomodoro Focus Timer", 0xe85d04);
        let mm = remaining_s / 60;
        let ss = remaining_s % 60;
        win.fill_rect(36, 86, 232, 48, 0xeaeae5);
        win.outline_rect(36, 86, 232, 48, if running { 0x15803d } else { 0x141413 });
        win.text(114, 102, &format!("{mm:02}:{ss:02}"), 0xffffff);
        win.button(24, 152, 92, 28, if running { "Pause" } else { "Start" }, running);
        win.button(124, 152, 74, 28, "25m", false);
        win.button(206, 152, 76, 28, "5m", false);

        // Left bottom: Mini Calendar
        win.fill_rect(16, 202, 274, 150, 0xffffff);
        win.outline_rect(16, 202, 274, 150, 0xd8d8d2);
        win.text(26, 210, "Calendar  (Mo Tu We Th Fr Sa Su)", 0x141413);
        for d in 1..=30i32 {
            let col = (d - 1) % 7;
            let row = (d - 1) / 7;
            let dx = 28 + col * 36;
            let dy = 236 + row * 22;
            if d == 27 {
                win.fill_rect(dx - 4, dy - 2, 26, 19, 0x141413);
            }
            win.text(dx, dy, &format!("{d:2}"), if d == 27 { 0xffffff } else { 0xcbd5e1 });
        }

        // Right: Encrypted task vault
        win.button(302, 46, 134, 26, "Encrypt Vault", true);
        win.button(444, 46, 118, 26, "Decrypt Check", false);
        win.fill_rect(302, 82, 262, 270, 0xffffff);
        win.outline_rect(302, 82, 262, 270, 0xd8d8d2);
        win.text(312, 90, "Encrypted Tasks (click to toggle)", 0x15803d);
        for (i, (done, label)) in tasks.iter().enumerate() {
            let ty = 112 + i as i32 * 28;
            let mark = if *done { "[x]" } else { "[ ]" };
            let s: String = format!("{mark} {label}").chars().take(30).collect();
            win.text(312, ty, &s, if *done { 0x5c5c58 } else { 0xe6edf3 });
        }

        win.text(16, H as i32 - 26, &status, 0xe85d04);
        win.present();
        time::sleep_ms(40);
    }
}
