// SPDX-License-Identifier: GPL-3.0-only

//! NetPulse: live network packet monitor, ICMP ping utility, port/endpoint
//! prober, and HTTP response tester built on Ammqr v1.0 network syscalls.

#![no_std]
#![no_main]

use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::{hit, net_http_get, net_ping, net_status};

libammqr::main!(main);

const W: usize = 580;
const H: usize = 390;

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        let st = net_status();
        println!("NetPulse v1.0.0 ready:\n{st}");
        return 0;
    }
    let mut win = match Window::new("NetPulse - Packet & HTTP Diagnostics", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("NetPulse v1.0.0:\n{}", net_status());
            return 0;
        }
    };

    let mut status_text = net_status();
    let mut log: Vec<String> = vec![
        String::from("NetPulse ready. Click Ping GW, HTTP Probe, or Refresh."),
    ];
    let mut last_poll = 0u64;

    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Click { x, y, .. } => {
                    if hit(16, 46, 118, 28, x, y) {
                        status_text = net_status();
                        log.push(String::from("[NET] Refreshed NIC & protocol counters"));
                    } else if hit(142, 46, 124, 28, x, y) {
                        match net_ping("10.0.2.2") {
                            Ok(us) => log.push(format!("[PING] 10.0.2.2 reply in {}.{:03} ms", us / 1000, us % 1000)),
                            Err(e) => log.push(format!("[PING] 10.0.2.2 timeout/err ({e})")),
                        }
                    } else if hit(274, 46, 146, 28, x, y) {
                        match net_http_get("http://ammqr.org/api/health", 512) {
                            Ok(body) => {
                                let s = String::from_utf8_lossy(&body);
                                let snippet: String = s.chars().take(54).collect();
                                log.push(format!("[HTTP 200] {} B: {snippet}", body.len()));
                            }
                            Err(e) => log.push(format!("[HTTP] probe error ({e})")),
                        }
                    } else if hit(428, 46, 134, 28, x, y) {
                        match net_http_get("http://ammqr.org/api/packages", 1024) {
                            Ok(body) => log.push(format!("[ORB API] received {} bytes from ammqr.org", body.len())),
                            Err(e) => log.push(format!("[ORB API] unreachable ({e})")),
                        }
                    }
                    if log.len() > 9 {
                        log.drain(..log.len() - 9);
                    }
                }
                _ => {}
            }
        }

        let now = time::uptime_ms();
        if now.saturating_sub(last_poll) >= 1500 {
            last_poll = now;
            status_text = net_status();
        }

        win.clear(0xf5f5f2);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, "NETPULSE DIAGNOSTICS  |  NIC + ICMP + HTTP/1.1  (Q:Quit)", 0xe85d04);

        win.button(16, 46, 118, 28, "Refresh NIC", false);
        win.button(142, 46, 124, 28, "Ping 10.0.2.2", true);
        win.button(274, 46, 146, 28, "HTTP /api/health", true);
        win.button(428, 46, 134, 28, "Probe Orb API", false);

        // Live NIC telemetry box
        win.fill_rect(16, 86, W as i32 - 32, 118, 0xffffff);
        win.outline_rect(16, 86, W as i32 - 32, 118, 0xd8d8d2);
        win.text(26, 94, "Live Interface & Packet Counters", 0x141413);
        for (i, line) in status_text.lines().take(8).enumerate() {
            let col_x = if i < 4 { 26 } else { 300 };
            let row_y = 118 + (i as i32 % 4) * 20;
            win.text(col_x, row_y, line, 0xe6edf3);
        }

        // Probe output log
        win.fill_rect(16, 214, W as i32 - 32, 162, 0xfafaf8);
        win.outline_rect(16, 214, W as i32 - 32, 162, 0xd8d8d2);
        win.text(26, 222, "Diagnostic Trace Log", 0x15803d);
        for (i, entry) in log.iter().enumerate() {
            let s: String = entry.chars().take(66).collect();
            win.text(26, 244 + i as i32 * 16, &s, 0xcbd5e1);
        }

        win.present();
        time::sleep_ms(40);
    }
}
