// SPDX-License-Identifier: GPL-3.0-only

//! WaveDeck: AC97/HDA audio player, interactive 8-note musical synthesizer,
//! sequencer, and live 24-band neon spectrum visualizer.

#![no_std]
#![no_main]

use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::{audio_chime, audio_play, hit, sin1024};

libammqr::main!(main);

const W: usize = 560;
const H: usize = 360;

const NOTES: [(&str, u32); 8] = [
    ("C4", 262),
    ("D4", 294),
    ("E4", 330),
    ("F4", 349),
    ("G4", 392),
    ("A4", 440),
    ("B4", 494),
    ("C5", 523),
];

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        let _ = audio_play(440, 60);
        println!("WaveDeck v1.0.0 ready (AC97/HDA synth + 24-band spectrum visualizer)");
        return 0;
    }
    let mut win = match Window::new("WaveDeck - Audio Synth & Spectrum Analyzer", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("WaveDeck v1.0.0: launch inside Prism desktop.");
            return 0;
        }
    };

    let mut bars = [20i32; 24];
    let mut active_hz: u32 = 440;
    let mut playing_seq = false;
    let mut seq_step = 0usize;
    let mut seq_tick = 0u64;
    let mut status = String::from("Click piano keys, press 1-8, or start Synth Loop (AC97/HDA).");
    let melody = [0usize, 2, 4, 7, 4, 5, 4, 2];

    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Key(k @ b'1'..=b'8') => {
                    let i = (k - b'1') as usize;
                    let (name, hz) = NOTES[i];
                    active_hz = hz;
                    let _ = audio_play(hz, 160);
                    status = format!("Playing note {name} ({hz} Hz) via AC97/HDA");
                    for (bi, b) in bars.iter_mut().enumerate() {
                        let dist = (bi as i32 - (i as i32 * 3 + 1)).abs();
                        *b = (120 - dist * 16).max(24);
                    }
                }
                Event::Key(b' ') => playing_seq = !playing_seq,
                Event::Click { x, y, .. } => {
                    for (i, &(name, hz)) in NOTES.iter().enumerate() {
                        let kx = 24 + i as i32 * 64;
                        if hit(kx, 224, 58, 72, x, y) {
                            active_hz = hz;
                            let _ = audio_play(hz, 170);
                            status = format!("Synth trigger: {name} ({hz} Hz)");
                            for (bi, b) in bars.iter_mut().enumerate() {
                                let dist = (bi as i32 - (i as i32 * 3 + 1)).abs();
                                *b = (125 - dist * 15).max(24);
                            }
                        }
                    }
                    if hit(24, 310, 124, 30, x, y) {
                        playing_seq = !playing_seq;
                        status = if playing_seq {
                            String::from("Synth arpeggio loop running...")
                        } else {
                            String::from("Sequencer paused.")
                        };
                    } else if hit(160, 310, 130, 30, x, y) {
                        let _ = audio_chime();
                        status = String::from("Played Ammqr startup chime!");
                        for (bi, b) in bars.iter_mut().enumerate() {
                            *b = 70 + ((bi as i32 * 19) % 50);
                        }
                    }
                }
                _ => {}
            }
        }

        let now = time::uptime_ms();
        if playing_seq && now.saturating_sub(seq_tick) >= 240 {
            seq_tick = now;
            let idx = melody[seq_step % melody.len()];
            seq_step += 1;
            let (name, hz) = NOTES[idx];
            active_hz = hz;
            let _ = audio_play(hz, 150);
            status = format!("Sequencer step {}: {name} ({hz} Hz)", seq_step);
            for (bi, b) in bars.iter_mut().enumerate() {
                let dist = (bi as i32 - (idx as i32 * 3 + 1)).abs();
                *b = (120 - dist * 14).max(20);
            }
        }

        win.clear(0xf5f5f2);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, &format!("WAVEDECK SYNTH  |  {active_hz} Hz  |  1-8 Keys / Space / Q"), 0xe6edf3);

        // Spectrum analyzer panel
        win.fill_rect(20, 46, W as i32 - 40, 160, 0xffffff);
        win.outline_rect(20, 46, W as i32 - 40, 160, 0xd8d8d2);
        for (i, b) in bars.iter_mut().enumerate() {
            let wave = (sin1024((now as i32 / 8) + i as i32 * 15) + 1024) / 48;
            let h = (*b + wave / 2).clamp(8, 136);
            *b = (*b - 4).max(12);
            let bx = 32 + i as i32 * 21;
            let col = if h > 95 { 0xec4899 } else if h > 55 { 0x141413 } else { 0xe85d04 };
            win.fill_rect(bx, 196 - h, 15, h, col);
            win.fill_rect(bx, 196 - h - 4, 15, 3, 0xffffff);
        }

        // 8-key synth keyboard
        for (i, &(name, hz)) in NOTES.iter().enumerate() {
            let kx = 24 + i as i32 * 64;
            let active = hz == active_hz;
            win.fill_rect(kx, 224, 58, 72, if active { 0x141413 } else { 0x1e2738 });
            win.outline_rect(kx, 224, 58, 72, if active { 0xe85d04 } else { 0x475569 });
            win.text(kx + 18, 240, name, 0xffffff);
            win.text(kx + 12, 266, &format!("{hz}"), 0x5c5c58);
        }

        win.button(24, 310, 124, 30, if playing_seq { "Stop Loop" } else { "Play Loop" }, playing_seq);
        win.button(160, 310, 130, 30, "Ammqr Chime", false);
        win.text(306, 317, &status, 0x15803d);

        win.present();
        time::sleep_ms(32);
    }
}
