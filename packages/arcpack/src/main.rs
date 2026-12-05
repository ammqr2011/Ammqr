// SPDX-License-Identifier: GPL-3.0-only

//! ArcPack: visual `.aqp` and USTAR `.tar` archive inspector, RLE compressor,
//! and extractor for Ammqr OS.

#![no_std]
#![no_main]

use libammqr::fs;
use libammqr::gui::{Event, Window, poll_event};
use libammqr::prelude::*;
use libammqr::time;
use libammqr::v1::hit;

libammqr::main!(main);

const W: usize = 580;
const H: usize = 390;

fn parse_tar_entries(data: &[u8]) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 512 <= data.len() {
        let hdr = &data[off..off + 512];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        let end = hdr[..100].iter().position(|&b| b == 0).unwrap_or(100);
        let name = String::from_utf8_lossy(&hdr[..end]).into_owned();
        let sz_str = core::str::from_utf8(&hdr[124..136])
            .unwrap_or("0")
            .trim_matches(|c: char| c == '\0' || c == ' ');
        let size = usize::from_str_radix(sz_str, 8).unwrap_or(0);
        if !name.is_empty() {
            out.push((name, size));
        }
        off += 512 + size.div_ceil(512) * 512;
    }
    out
}

fn rle_compress(input: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < input.len() {
        let b = input[i];
        let mut run = 1u8;
        while i + (run as usize) < input.len() && input[i + run as usize] == b && run < 255 {
            run += 1;
        }
        out.push(run);
        out.push(b);
        i += run as usize;
    }
    out
}

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        let sample = b"AAAAABBBBBCCCCCDDDDD";
        let packed = rle_compress(sample);
        println!("ArcPack v1.0.0 ready (TAR/AQP inspector + RLE {} -> {} bytes)", sample.len(), packed.len());
        return 0;
    }
    let mut win = match Window::new("ArcPack - Archive & AQP Inspector", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("ArcPack v1.0.0: launch inside Prism desktop.");
            return 0;
        }
    };

    let mut archives: Vec<String> = fs::list("/apps")
        .unwrap_or_default()
        .into_iter()
        .filter(|n| n.ends_with(".aqp") || n.ends_with(".tar"))
        .map(|n| format!("/apps/{n}"))
        .collect();
    if archives.is_empty() {
        archives.push(String::from("/apps/hello.aqp"));
    }
    let mut sel = 0usize;
    let mut entries: Vec<(String, usize)> = Vec::new();
    let mut raw_size = 0usize;
    let mut status = String::from("Select an .aqp/.tar archive to inspect or pack /etc/hostname.");

    let load_archive = |path: &str| -> (usize, Vec<(String, usize)>) {
        match fs::read(path) {
            Ok(data) => (data.len(), parse_tar_entries(&data)),
            Err(_) => (0, Vec::new()),
        }
    };
    if let Some(p) = archives.get(sel) {
        let (sz, list) = load_archive(p);
        raw_size = sz;
        entries = list;
    }

    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Click { x, y, .. } => {
                    for (i, path) in archives.iter().take(10).enumerate() {
                        if hit(16, 86 + i as i32 * 24, 220, 22, x, y) {
                            sel = i;
                            let (sz, list) = load_archive(path);
                            raw_size = sz;
                            entries = list;
                            status = format!("Inspected {path} ({sz} bytes, {} entries)", entries.len());
                        }
                    }
                    if hit(16, 46, 130, 28, x, y) {
                        archives = fs::list("/apps")
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|n| n.ends_with(".aqp") || n.ends_with(".tar"))
                            .map(|n| format!("/apps/{n}"))
                            .collect();
                        status = format!("Scanned /apps: {} archives", archives.len());
                    } else if hit(154, 46, 170, 28, x, y) {
                        if let Some(p) = archives.get(sel)
                            && let Ok(data) = fs::read(p)
                        {
                            let packed = rle_compress(&data);
                            let dst = "/tmp/arcpack.rle";
                            if fs::write(dst, &packed).is_ok() {
                                status = format!(
                                    "Compressed {} B -> {} B ({dst})",
                                    data.len(),
                                    packed.len()
                                );
                            }
                        }
                    } else if hit(332, 46, 160, 28, x, y)
                        && let Some(p) = archives.get(sel)
                        && let Ok(data) = fs::read(p)
                    {
                        let list = parse_tar_entries(&data);
                        let summary: String = list
                            .iter()
                            .map(|(n, s)| format!("{n} ({s} B)\n"))
                            .collect();
                        let _ = fs::write("/tmp/arcpack-manifest.txt", summary.as_bytes());
                        status = format!("Extracted listing ({} entries) to /tmp/arcpack-manifest.txt", list.len());
                    }
                }
                _ => {}
            }
        }

        win.clear(0xf5f5f2);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, "ARCPACK  |  AQP / TAR Inspector & Compressor  (Q:Quit)", 0xb45309);

        win.button(16, 46, 130, 28, "Rescan /apps", false);
        win.button(154, 46, 170, 28, "Compress RLE -> /tmp", true);
        win.button(332, 46, 160, 28, "Export Index", false);

        // Left: archive list
        win.fill_rect(16, 82, 224, 268, 0xffffff);
        win.outline_rect(16, 82, 224, 268, 0xd8d8d2);
        for (i, path) in archives.iter().take(10).enumerate() {
            let ry = 88 + i as i32 * 24;
            if i == sel {
                win.fill_rect(20, ry, 216, 22, 0x1e3a8a);
            }
            let short = path.rsplit('/').next().unwrap_or(path);
            win.text(26, ry + 3, short, 0xe6edf3);
        }

        // Right: contents table
        win.fill_rect(250, 82, 314, 268, 0xffffff);
        win.outline_rect(250, 82, 314, 268, 0xd8d8d2);
        win.text(260, 90, &format!("Contents ({raw_size} B total)"), 0xe85d04);
        for (i, (name, sz)) in entries.iter().take(10).enumerate() {
            win.text(260, 114 + i as i32 * 22, &format!("{name:<20} {sz} B"), 0xcbd5e1);
        }

        win.text(16, H as i32 - 26, &status, 0x15803d);
        win.present();
        time::sleep_ms(40);
    }
}
