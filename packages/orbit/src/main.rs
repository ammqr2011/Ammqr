// SPDX-License-Identifier: GPL-3.0-only

//! orbit: a graphical program. Particles orbit the center; click to add a
//! burst, Space pauses, Q quits. Everything is drawn by the program itself
//! and presented to its Prism window.

#![no_std]
#![no_main]

use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;

libammqr::main!(main);

const W: usize = 480;
const H: usize = 320;

/// sin(deg) * 1024, Bhaskara's approximation (integer only).
fn sin(deg: i32) -> i32 {
    let d = deg.rem_euclid(360);
    let (d, sign) = if d > 180 { (d - 180, -1) } else { (d, 1) };
    let p = d * (180 - d);
    sign * 4 * p * 1024 / (40500 - p)
}

fn cos(deg: i32) -> i32 {
    sin(deg + 90)
}

fn mix(a: u32, b: u32, t: u32) -> u32 {
    let t = t.min(255);
    let ch = |s: u32| ((((a >> s) & 0xff) * (255 - t) + ((b >> s) & 0xff) * t) / 255) << s;
    ch(16) | ch(8) | ch(0)
}

struct Particle {
    radius: i32,
    angle: i32,
    speed: i32,
    color: u32,
    size: i32,
}

fn main(_args: &str) -> i32 {
    let mut win = match Window::new("orbit - drawn in ring 3", W, H) {
        Ok(w) => w,
        Err(e) => {
            println!("orbit needs the Prism desktop (error {e})");
            return 1;
        }
    };
    let palette = [0x2f6bff, 0x8b5cf6, 0x22d3ee, 0xec4899, 0x34d399];
    let mut particles: Vec<Particle> = (0..24)
        .map(|i| Particle {
            radius: 30 + (i * 37) % 120,
            angle: i * 47,
            speed: 1 + i % 4,
            color: palette[i as usize % palette.len()],
            size: 2 + i % 3,
        })
        .collect();
    let mut paused = false;
    let mut frame: u64 = 0;
    let start = time::uptime_ms();
    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Key(b' ') => paused = !paused,
                Event::Click { x, y, .. } => {
                    let (cx, cy) = (x - W as i32 / 2, y - H as i32 / 2);
                    let r = ((cx * cx + cy * cy) as f32).sqrt_approx() as i32;
                    for k in 0..6 {
                        particles.push(Particle {
                            radius: r.max(10),
                            angle: k * 60,
                            speed: 2 + k % 3,
                            color: palette[(frame as usize + k as usize) % palette.len()],
                            size: 3,
                        });
                    }
                    if particles.len() > 200 {
                        particles.drain(..particles.len() - 200);
                    }
                }
                _ => {}
            }
        }
        // Background gradient.
        for y in 0..H {
            let c = mix(0x0b1022, 0x1d1235, (y * 255 / H) as u32);
            win.pixels[y * W..(y + 1) * W].fill(c);
        }
        let (cx, cy) = (W as i32 / 2, H as i32 / 2);
        win.circle(cx, cy, 14, 0xfbbf24);
        win.circle(cx, cy, 9, 0xfde68a);
        for p in particles.iter_mut() {
            if !paused {
                p.angle = (p.angle + p.speed) % 360;
            }
            let x = cx + p.radius * cos(p.angle) / 1024;
            let y = cy + p.radius * sin(p.angle) / 1024 * 3 / 4;
            win.circle(x, y, p.size, p.color);
        }
        let secs = (time::uptime_ms() - start) / 1000;
        win.text(10, 8, "orbit - a ring 3 program", 0xe6edf3);
        win.text(
            10,
            H as i32 - 24,
            &format!(
                "{} particles  frame {}  {}s  click: burst  space: pause  q: quit",
                particles.len(),
                frame,
                secs
            ),
            0x8b95a7,
        );
        win.present();
        frame += 1;
        time::sleep_ms(33);
    }
}

/// Integer square root on f32 without the standard library's math.
trait SqrtApprox {
    fn sqrt_approx(self) -> f32;
}

impl SqrtApprox for f32 {
    fn sqrt_approx(self) -> f32 {
        if self <= 0.0 {
            return 0.0;
        }
        let mut x = self;
        for _ in 0..12 {
            x = 0.5 * (x + self / x);
        }
        x
    }
}
