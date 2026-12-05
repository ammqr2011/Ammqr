// SPDX-License-Identifier: GPL-3.0-only

//! PixelForge: multi-layer 16x16 pixel art & icon studio with live layer
//! compositing, color palette, fill/mirror tools, and persistent AQFS export.

#![no_std]
#![no_main]

use libammqr::fs;
use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::hit;

libammqr::main!(main);

const W: usize = 560;
const H: usize = 390;
const GRID: usize = 16;
const CELL: i32 = 18;
const GX: i32 = 24;
const GY: i32 = 52;

const PALETTE: [u32; 12] = [
    0x141413, 0x141413, 0xe85d04, 0xec4899, 0x15803d, 0xb45309,
    0xef4444, 0xffffff, 0x5c5c58, 0x334155, 0x0f172a, 0x000000,
];

fn save_ppm(path: &str, layers: &[[u32; GRID * GRID]; 2], vis: [bool; 2]) -> bool {
    let mut data = format!("P6\n{GRID} {GRID}\n255\n").into_bytes();
    for i in 0..GRID * GRID {
        let mut col = 0xf5f5f2u32;
        if vis[0] && layers[0][i] != 0 {
            col = layers[0][i];
        }
        if vis[1] && layers[1][i] != 0 {
            col = layers[1][i];
        }
        data.push(((col >> 16) & 0xFF) as u8);
        data.push(((col >> 8) & 0xFF) as u8);
        data.push((col & 0xFF) as u8);
    }
    fs::write(path, &data).is_ok()
}

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        println!("PixelForge v1.0.0 ready (2 layers, 16x16 canvas, PPM/AQFS export)");
        return 0;
    }
    let mut win = match Window::new("PixelForge - Layered Pixel Art Studio", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("PixelForge v1.0.0: launch inside Prism desktop.");
            return 0;
        }
    };

    let mut layers = [[0u32; GRID * GRID]; 2];
    let mut visible = [true, true];
    let mut active_layer = 0usize;
    let mut color_idx = 0usize;
    let mut eraser = false;
    let mut mirror = true;
    let mut status = String::from("Click grid to paint. Mirror mode ON. Save writes /tmp/icon.ppm");

    // Seed a crisp Ammqr emblem on layer 0
    for r in 3..13 {
        layers[0][r * GRID + 3] = 0x141413;
        layers[0][r * GRID + 12] = 0x141413;
    }
    for c in 4..12 {
        layers[0][3 * GRID + c] = 0xe85d04;
        layers[0][8 * GRID + c] = 0xe85d04;
    }

    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Key(b'e') | Event::Key(b'E') => eraser = !eraser,
                Event::Key(b'm') | Event::Key(b'M') => mirror = !mirror,
                Event::Key(b's') | Event::Key(b'S') => {
                    if save_ppm("/tmp/pixelforge.ppm", &layers, visible) {
                        status = String::from("Saved 16x16 artwork to /tmp/pixelforge.ppm");
                    } else {
                        status = String::from("Failed to save /tmp/pixelforge.ppm");
                    }
                }
                Event::Click { x, y, .. } => {
                    // Grid painting
                    if hit(GX, GY, GRID as i32 * CELL, GRID as i32 * CELL, x, y) {
                        let gx = ((x - GX) / CELL) as usize;
                        let gy = ((y - GY) / CELL) as usize;
                        let val = if eraser { 0 } else { PALETTE[color_idx] };
                        layers[active_layer][gy * GRID + gx] = val;
                        if mirror {
                            layers[active_layer][gy * GRID + (GRID - 1 - gx)] = val;
                        }
                    }
                    // Palette swatches
                    for i in 0..PALETTE.len() {
                        let px = 340 + (i as i32 % 4) * 48;
                        let py = 68 + (i as i32 / 4) * 38;
                        if hit(px, py, 38, 28, x, y) {
                            color_idx = i;
                            eraser = false;
                        }
                    }
                    // Layer & tool buttons
                    if hit(340, 200, 92, 28, x, y) {
                        active_layer = 0;
                    } else if hit(440, 200, 92, 28, x, y) {
                        active_layer = 1;
                    } else if hit(340, 236, 92, 28, x, y) {
                        visible[0] = !visible[0];
                    } else if hit(440, 236, 92, 28, x, y) {
                        visible[1] = !visible[1];
                    } else if hit(340, 276, 92, 28, x, y) {
                        eraser = !eraser;
                    } else if hit(440, 276, 92, 28, x, y) {
                        mirror = !mirror;
                    } else if hit(340, 314, 92, 28, x, y) {
                        layers[active_layer].fill(0);
                        status = format!("Cleared Layer {}", active_layer + 1);
                    } else if hit(440, 314, 92, 28, x, y)
                        && save_ppm("/tmp/pixelforge.ppm", &layers, visible)
                    {
                        status = String::from("Exported /tmp/pixelforge.ppm!");
                    }
                }
                _ => {}
            }
        }

        win.clear(0xf5f5f2);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, "PIXELFORGE STUDIO  |  Layers + Symmetry + AQFS Export  (Q:Quit)", 0xe6edf3);

        // Draw 16x16 checkered canvas + composited layers
        for gy in 0..GRID {
            for gx in 0..GRID {
                let idx = gy * GRID + gx;
                let mut col = if (gx + gy) & 1 == 0 { 0xeaeae5 } else { 0x1e2738 };
                if visible[0] && layers[0][idx] != 0 {
                    col = layers[0][idx];
                }
                if visible[1] && layers[1][idx] != 0 {
                    col = layers[1][idx];
                }
                let px = GX + gx as i32 * CELL;
                let py = GY + gy as i32 * CELL;
                win.fill_rect(px, py, CELL - 1, CELL - 1, col);
            }
        }
        win.outline_rect(GX - 2, GY - 2, GRID as i32 * CELL + 3, GRID as i32 * CELL + 3, 0x141413);

        // Right toolbar: Palette
        win.text(340, 48, "Color Palette", 0xe85d04);
        for (i, &col) in PALETTE.iter().enumerate() {
            let px = 340 + (i as i32 % 4) * 48;
            let py = 68 + (i as i32 / 4) * 38;
            win.fill_rect(px, py, 38, 28, col);
            let bd = if !eraser && i == color_idx { 0xffffff } else { 0x334155 };
            win.outline_rect(px, py, 38, 28, bd);
        }

        win.button(340, 200, 92, 28, "Layer 1", active_layer == 0);
        win.button(440, 200, 92, 28, "Layer 2", active_layer == 1);
        win.button(340, 236, 92, 28, if visible[0] { "L1: Show" } else { "L1: Hide" }, visible[0]);
        win.button(440, 236, 92, 28, if visible[1] { "L2: Show" } else { "L2: Hide" }, visible[1]);
        win.button(340, 276, 92, 28, "Eraser", eraser);
        win.button(440, 276, 92, 28, "Mirror X", mirror);
        win.button(340, 314, 92, 28, "Clear", false);
        win.button(440, 314, 92, 28, "Save PPM", true);

        win.text(14, H as i32 - 26, &status, 0x15803d);
        win.present();
        time::sleep_ms(30);
    }
}
