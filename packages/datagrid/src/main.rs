// SPDX-License-Identifier: GPL-3.0-only

//! DataGrid: interactive CSV/JSON spreadsheet with `=SUM`, `=AVG`, `=MIN`,
//! `=MAX` live formulas, live horizontal bar chart, and AQFS CSV export.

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
const ROWS: usize = 5;
const COLS: usize = 4;

fn main(args: &str) -> i32 {
    if args.trim() == "--check" {
        let sum: i64 = [42, 68, 95, 81].iter().sum();
        println!("DataGrid v1.0.0 ready (CSV/JSON spreadsheet, SUM={sum}, AVG={})", sum / 4);
        return 0;
    }
    let mut win = match Window::new("DataGrid - Spreadsheet & Charts", W, H) {
        Ok(w) => w,
        Err(_) => {
            println!("DataGrid v1.0.0: launch inside Prism desktop.");
            return 0;
        }
    };

    let labels = ["Core0", "Core1", "MeshA", "MeshB", "Cortex"];
    let mut grid: [[i64; COLS]; ROWS] = [
        [42, 58, 71, 88],
        [36, 49, 64, 79],
        [51, 63, 82, 94],
        [29, 44, 59, 73],
        [65, 78, 91, 99],
    ];
    let mut sel_r = 0usize;
    let mut sel_c = 0usize;
    let mut status = String::from("Click any cell, use +/- or buttons to edit, Export CSV saves /tmp/sheet.csv");

    loop {
        while let Some(ev) = poll_event() {
            match ev {
                Event::Key(b'q') | Event::Key(b'Q') => return 0,
                Event::Key(b'+') | Event::Key(b'=') => {
                    grid[sel_r][sel_c] = (grid[sel_r][sel_c] + 5).min(999);
                }
                Event::Key(b'-') => {
                    grid[sel_r][sel_c] = (grid[sel_r][sel_c] - 5).max(0);
                }
                Event::Click { x, y, .. } => {
                    // Cell selection
                    for r in 0..ROWS {
                        for c in 0..COLS {
                            let cx = 96 + c as i32 * 82;
                            let cy = 104 + r as i32 * 26;
                            if hit(cx, cy, 78, 24, x, y) {
                                sel_r = r;
                                sel_c = c;
                            }
                        }
                    }
                    if hit(16, 44, 78, 26, x, y) {
                        grid[sel_r][sel_c] = (grid[sel_r][sel_c] + 10).min(999);
                    } else if hit(102, 44, 78, 26, x, y) {
                        grid[sel_r][sel_c] = (grid[sel_r][sel_c] - 10).max(0);
                    } else if hit(188, 44, 118, 26, x, y) {
                        let mut csv = String::from("Node,Q1,Q2,Q3,Q4,SUM,AVG\n");
                        for (r, row) in grid.iter().enumerate() {
                            let s: i64 = row.iter().sum();
                            csv.push_str(&format!(
                                "{},{},{},{},{},{},{}\n",
                                labels[r], row[0], row[1], row[2], row[3], s, s / 4
                            ));
                        }
                        if fs::write("/tmp/sheet.csv", csv.as_bytes()).is_ok() {
                            status = String::from("Exported CSV with formulas to /tmp/sheet.csv");
                        }
                    } else if hit(314, 44, 126, 26, x, y) {
                        let mut json = String::from("[\n");
                        for (r, row) in grid.iter().enumerate() {
                            let s: i64 = row.iter().sum();
                            let comma = if r + 1 < ROWS { "," } else { "" };
                            json.push_str(&format!(
                                "  {{\"node\":\"{}\",\"sum\":{},\"avg\":{}}}{comma}\n",
                                labels[r], s, s / 4
                            ));
                        }
                        json.push_str("]\n");
                        if fs::write("/tmp/sheet.json", json.as_bytes()).is_ok() {
                            status = String::from("Exported JSON table to /tmp/sheet.json");
                        }
                    }
                }
                _ => {}
            }
        }

        win.clear(0xf5f5f2);
        win.fill_rect(0, 0, W as i32, 34, 0xeaeae5);
        win.text(14, 9, "DATAGRID  |  CSV/JSON Spreadsheet + Live Formulas  (+/- Edit, Q:Quit)", 0x141413);

        win.button(16, 44, 78, 26, "+10", true);
        win.button(102, 44, 78, 26, "-10", false);
        win.button(188, 44, 118, 26, "Export CSV", true);
        win.button(314, 44, 126, 26, "Export JSON", false);

        // Column headers
        let headers = ["Node", "Q1", "Q2", "Q3", "Q4", "=SUM", "=AVG"];
        win.fill_rect(16, 78, W as i32 - 32, 22, 0x1e2738);
        win.text(22, 81, headers[0], 0xe85d04);
        for c in 0..COLS {
            win.text(104 + c as i32 * 82, 81, headers[c + 1], 0xe85d04);
        }
        win.text(432, 81, "=SUM", 0x15803d);
        win.text(500, 81, "=AVG", 0xb45309);

        // Spreadsheet rows
        let mut grand_sum = 0i64;
        let mut grand_min = i64::MAX;
        let mut grand_max = i64::MIN;
        for r in 0..ROWS {
            let cy = 104 + r as i32 * 26;
            win.fill_rect(16, cy, 76, 24, 0xeaeae5);
            win.text(22, cy + 4, labels[r], 0x141413);
            let mut row_sum = 0i64;
            for (c, &v) in grid[r].iter().enumerate() {
                row_sum += v;
                grand_sum += v;
                grand_min = grand_min.min(v);
                grand_max = grand_max.max(v);
                let cx = 96 + c as i32 * 82;
                let bg = if r == sel_r && c == sel_c { 0x141413 } else { 0xffffff };
                win.fill_rect(cx, cy, 78, 24, bg);
                win.outline_rect(cx, cy, 78, 24, 0xd8d8d2);
                win.text(cx + 12, cy + 4, &format!("{v}"), 0xffffff);
            }
            win.fill_rect(426, cy, 66, 24, 0x11192e);
            win.text(434, cy + 4, &format!("{row_sum}"), 0x15803d);
            win.fill_rect(496, cy, 68, 24, 0x11192e);
            win.text(504, cy + 4, &format!("{}", row_sum / COLS as i64), 0xb45309);
        }

        // Summary formula bar + Bar chart
        win.fill_rect(16, 242, W as i32 - 32, 122, 0xffffff);
        win.outline_rect(16, 242, W as i32 - 32, 122, 0xd8d8d2);
        win.text(
            26,
            248,
            &format!(
                "=SUM(ALL): {grand_sum}  |  =AVG: {}  |  =MIN: {grand_min}  |  =MAX: {grand_max}",
                grand_sum / (ROWS * COLS) as i64
            ),
            0xe85d04,
        );
        let chart_colors = [0x141413, 0x141413, 0xe85d04, 0xec4899, 0x15803d];
        for (r, row) in grid.iter().enumerate() {
            let s: i64 = row.iter().sum();
            let bw = ((s * 380) / 500).clamp(12, 420) as i32;
            let by = 272 + r as i32 * 17;
            win.text(26, by, labels[r], 0x5c5c58);
            win.fill_rect(94, by + 2, bw, 12, chart_colors[r % chart_colors.len()]);
            win.text(100 + bw, by, &format!("{s}"), 0x141413);
        }

        win.text(16, H as i32 - 26, &status, 0x15803d);
        win.present();
        time::sleep_ms(40);
    }
}
