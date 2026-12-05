// SPDX-License-Identifier: GPL-3.0-only

//! HyperCube3D: 60 FPS 3D neon hyperspace tunnel & rotating cube action game
//! running in Ring 3 on Ammqr OS using pure integer perspective 3D projection.

#![no_std]
#![no_main]

use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::{audio_play, cos1024, sin1024};

libammqr::main!(main);

const W: usize = 560;
const H: usize = 380;

struct Obstacle {
    x: i32, // -240..240
    y: i32, // -160..160
    z: i32, // 40..900
    rot: i32,
    color: u32,
}

fn project(x: i32, y: i32, z: i32) -> Option<(i32, i32)> {
    if z <= 24 {
        return None;
    }
    let fov = 320;
    let sx = (W as i32) / 2 + (x * fov) / z;
    let sy = (H as i32) / 2 - (y * fov) / z;
    Some((sx, sy))
}

fn draw_cube_wire(win: &mut Window, cx: i32, cy: i32, cz: i32, half: i32, ang: i32, color: u32) {
    let s = sin1024(ang);
    let c = cos1024(ang);
    let corners = [
        (-half, -half, -half),
        (half, -half, -half),
        (half, half, -half),
        (-half, half, -half),
        (-half, -half, half),
        (half, -half, half),
        (half, half, half),
        (-half, half, half),
    ];
    let mut pts = [(0i32, 0i32); 8];
    for (i, &(vx, vy, vz)) in corners.iter().enumerate() {
        let rx = (vx * c - vz * s) / 1024;
        let rz = (vx * s + vz * c) / 1024;
        let ry = (vy * c - rz * s) / 1024;
        let rz2 = (vy * s + rz * c) / 1024;
        let Some(p) = project(cx + rx, cy + ry, cz + rz2) else {
            return;
        };
        pts[i] = p;
    }
    let edges = [
        (0, 1), (1, 2), (2, 3), (3, 0),
        (4, 5), (5, 6), (6, 7), (7, 4),
        (0, 4), (1, 5), (2, 6), (3, 7),
    ];
    for (a, b) in edges {
        win.line(pts[a].0, pts[a].1, pts[b].0, pts[b].1, color);
    }
}

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        println!("HyperCube3D v1.0.0 ready (Prism3D fixed-point engine, 60 FPS tunnel)");
        return 0;
    }
    let mut win = match Window::new("HyperCube3D - Prism3D 60 FPS", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("HyperCube3D v1.0.0: launch inside Prism desktop for 3D gameplay.");
            return 0;
        }
    };

    let mut ship_x: i32 = 0;
    let mut ship_y: i32 = -40;
    let mut score: u32 = 0;
    let mut speed: i32 = 14;
    let mut tunnel_z: i32 = 0;
    let mut seed: u32 = (time::uptime_ms() as u32) ^ 0xA5A5_1337;
    let palette = [0xe85d04, 0x141413, 0xec4899, 0x15803d, 0x141413];

    let mut obs: Vec<Obstacle> = Vec::new();
    for i in 0..8 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        obs.push(Obstacle {
            x: ((seed & 0xFF) as i32 - 128) * 2,
            y: (((seed >> 8) & 0x7F) as i32 - 64) * 2,
            z: 220 + i * 95,
            rot: (i * 31) & 255,
            color: palette[i as usize % palette.len()],
        });
    }

    let mut game_over = false;
    let mut frame: u32 = 0;
    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Key(b'a') | Event::Key(b'A') => ship_x = (ship_x - 28).clamp(-180, 180),
                Event::Key(b'd') | Event::Key(b'D') => ship_x = (ship_x + 28).clamp(-180, 180),
                Event::Key(b'w') | Event::Key(b'W') => ship_y = (ship_y + 24).clamp(-120, 120),
                Event::Key(b's') | Event::Key(b'S') => ship_y = (ship_y - 24).clamp(-120, 120),
                Event::Key(b'r') | Event::Key(b'R') => {
                    game_over = false;
                    score = 0;
                    speed = 14;
                    ship_x = 0;
                    ship_y = -40;
                }
                Event::Click { x, y, .. } => {
                    ship_x = ((x - (W as i32) / 2) * 3 / 4).clamp(-180, 180);
                    ship_y = (((H as i32) / 2 - y) * 3 / 4).clamp(-120, 120);
                    if game_over {
                        game_over = false;
                        score = 0;
                        speed = 14;
                    }
                }
                _ => {}
            }
        }

        win.clear(0xf5f5f2);

        // Draw perspective hyperspace tunnel rings
        if !game_over {
            tunnel_z = (tunnel_z + speed) % 80;
            score += 1;
            if score.is_multiple_of(300) && speed < 30 {
                speed += 1;
            }
        }
        for ring in 0..11 {
            let z = 60 + ring * 80 - tunnel_z;
            let col = if ring % 2 == 0 { 0x1e3a8a } else { 0x4c1d95 };
            let rw = 240;
            let rh = 160;
            if let (Some(a), Some(b), Some(c), Some(d)) = (
                project(-rw - ship_x / 3, -rh - ship_y / 3, z),
                project(rw - ship_x / 3, -rh - ship_y / 3, z),
                project(rw - ship_x / 3, rh - ship_y / 3, z),
                project(-rw - ship_x / 3, rh - ship_y / 3, z),
            ) {
                win.line(a.0, a.1, b.0, b.1, col);
                win.line(b.0, b.1, c.0, c.1, col);
                win.line(c.0, c.1, d.0, d.1, col);
                win.line(d.0, d.1, a.0, a.1, col);
            }
        }

        // Update and draw rotating 3D hypercubes
        for ob in &mut obs {
            if !game_over {
                ob.z -= speed;
                ob.rot = (ob.rot + 4) & 255;
                if ob.z < 55 {
                    if (ob.x - ship_x).abs() < 44 && (ob.y - ship_y).abs() < 44 {
                        game_over = true;
                        let _ = audio_play(180, 140);
                    } else {
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        ob.z = 820;
                        ob.x = ((seed & 0xFF) as i32 - 128) * 3 / 2;
                        ob.y = (((seed >> 8) & 0x7F) as i32 - 64) * 3 / 2;
                        score += 25;
                    }
                }
            }
            draw_cube_wire(&mut win, ob.x - ship_x / 2, ob.y - ship_y / 2, ob.z, 32, ob.rot, ob.color);
        }

        // Player starfighter reticle
        let px = (W as i32) / 2 + ship_x / 2;
        let py = (H as i32) / 2 - ship_y / 2;
        win.line(px - 18, py + 12, px, py - 14, 0xe85d04);
        win.line(px + 18, py + 12, px, py - 14, 0xe85d04);
        win.line(px - 18, py + 12, px + 18, py + 12, 0x141413);
        win.circle(px, py + 4, 4, 0xb45309);

        // HUD
        win.fill_rect(0, 0, W as i32, 30, 0xffffff);
        win.text(
            12,
            7,
            &format!("HYPERCUBE 3D  |  SCORE: {score}  |  WARP: {speed}x  |  WASD/Click  Q:Quit"),
            0xe6edf3,
        );
        if game_over {
            win.fill_rect(130, 150, 300, 76, 0xeaeae5);
            win.outline_rect(130, 150, 300, 76, 0xef4444);
            win.text(190, 166, "HULL BREACH - GAME OVER", 0xef4444);
            win.text(170, 194, "Press R or Click to Relaunch", 0xe85d04);
        }

        win.present();
        frame = frame.wrapping_add(1);
        time::sleep_ms(16);
    }
}
