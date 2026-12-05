// SPDX-License-Identifier: GPL-3.0-only

//! Productivity Applications:
//! - `Notes`: Apple-minimalist writing & checklists (with calm `No Notes` empty state)
//! - `Calculator`: Basic, Scientific, and Graph modes
//! - `Clock`: World Clock, Timer, and Calendar
//! - `Preview`: Unified document & media viewer with full-height sidebar
//! - `Reminders`: Clean Today / Scheduled / Completed task list

use ammqr_core::apps_core::{CalcEngine, CalendarGrid};

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, draw_aa_line, draw_analog_clock_face, draw_icon_check,
    draw_rounded_border, draw_sym_checklist, draw_sym_new_note, draw_sym_trash, fill_aa_circle,
    fill_rect_alpha, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::widgets::{
    AZURE, BLOCK_BG, CRIMSON, DEEP_BG, DIM, INK, MUTED, VERDIGRIS, accent_fg, draw_app_header,
    draw_neutral_btn, draw_pill_btn, draw_tab_pills,
};

pub struct ProductivityState {
    // Notes
    pub notes: Vec<(String, String)>,
    pub active_note: usize,
    pub notes_large_font: bool,
    // Calculator
    pub calc_mode: usize, // 0=Basic, 1=Scientific, 2=Graph
    pub calc_expr: String,
    pub calc_val: i64,
    pub calc_history: Vec<String>,
    pub calc_graph_fn: usize, // 0=sin(x), 1=cos(x), 2=x^2
    // Clock
    pub chronos_tab: usize, // 0=World Clock, 1=Timer, 2=Calendar
    pub pomo_secs_left: u32,
    pub pomo_running: bool,
    pub pomo_accum_ms: u32,
    pub cal_month: u32,
    // Preview
    pub folio_book: usize,
    pub folio_large_font: bool,
    // Reminders
    pub tasks: Vec<(String, &'static str, usize)>,
    pub new_task_input: String,
}

impl ProductivityState {
    pub fn new() -> Self {
        Self {
            notes: vec![
                (
                    "Today".into(),
                    "Design Principles\nGood software feels quiet. Every control earns its place on screen, and complex tools stay out of sight until needed.\n\n- Keep one clear primary action per window\n- Use consistent monochrome line symbols\n- Let typography and breathing room guide the eye\n\nChanges save automatically as you type.".into(),
                ),
                (
                    "Yesterday".into(),
                    "Weekend Checklist\n[x] Review typography scale and contrast\n[x] Organize Desktop and Downloads folders\n[ ] Plan autumn studio lighting setup\n[ ] Back up photo archive to external drive".into(),
                ),
                (
                    "Monday".into(),
                    "Reading Notes\nDieter Rams — Ten Principles for Good Design.\nLess, but better: concentrate on the essential aspects, and products are not burdened with non-essentials.\n\nBack to purity, back to simplicity.".into(),
                ),
            ],
            active_note: 0,
            notes_large_font: false,
            calc_mode: 0,
            calc_expr: "(1024 * 64) + 256".into(),
            calc_val: 65792,
            calc_history: vec!["(10 + 20) * 3 - 4 = 86".into(), "4096 / 49 = 83".into()],
            calc_graph_fn: 0,
            chronos_tab: 0,
            pomo_secs_left: 25 * 60,
            pomo_running: false,
            pomo_accum_ms: 0,
            cal_month: 11,
            folio_book: 0,
            folio_large_font: false,
            tasks: vec![
                ("Review typography and contrast".into(), "High", 2),
                ("Organize Desktop folders".into(), "Normal", 2),
                ("Prepare studio presentation".into(), "High", 1),
                ("Update team documentation".into(), "Normal", 1),
                ("Back up photo library".into(), "Normal", 0),
                ("Plan quarterly roadmap".into(), "High", 0),
            ],
            new_task_input: String::new(),
        }
    }

    pub fn tick(&mut self, dt_ms: u32) {
        if self.pomo_running && self.pomo_secs_left > 0 {
            self.pomo_accum_ms += dt_ms;
            if self.pomo_accum_ms >= 1000 {
                self.pomo_accum_ms %= 1000;
                self.pomo_secs_left = self.pomo_secs_left.saturating_sub(1);
                if self.pomo_secs_left == 0 {
                    self.pomo_running = false;
                }
            }
        }
    }

    pub fn eval_calc(&mut self) {
        if let Some(v) = CalcEngine::eval(&self.calc_expr) {
            let entry = format!("{} = {v}", self.calc_expr);
            self.calc_val = v;
            self.calc_history.insert(0, entry);
            self.calc_history.truncate(5);
            self.calc_expr = v.to_string();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_codex_notes(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        _atlas: &[u8; ICON_ATLAS_LEN],
        _atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        let sb_w = 208;
        fill_rounded_rect(fb, wx + 1, wy + 1, sb_w - 1, wh - 2, 13.0, 0x18181D, 232);
        fill_rect_alpha(fb, wx + sb_w, wy + 1, 1, wh - 2, 0xFFFFFF, 16);

        fill_aa_circle(fb, (wx + 22) as f32, (wy + 21) as f32, 6.0, 0xFF5F56, 255);
        fill_aa_circle(fb, (wx + 42) as f32, (wy + 21) as f32, 6.0, 0xFFBD2E, 255);
        fill_aa_circle(fb, (wx + 62) as f32, (wy + 21) as f32, 6.0, 0x27C93F, 255);

        draw_sym_new_note(fb, (wx + sb_w - 24) as f32, (wy + 21) as f32, MUTED, 240);

        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;

        if self.notes.is_empty() {
            let empty_msg = "No Notes";
            let ew = text.measure(FontKind::SansRegular, 14, empty_msg);
            text.draw(fb, FontKind::SansRegular, 14, rx + (rw - ew) / 2, wy + wh / 2 - 8, empty_msg, 0x71717A, 235);
            return;
        }

        for (i, (date_lbl, body)) in self.notes.iter().enumerate() {
            let ny = wy + 52 + (i as i32) * 62;
            if ny + 56 > wy + wh - 12 {
                break;
            }
            let active = i == self.active_note;
            if active {
                fill_rounded_rect(fb, wx + 10, ny, sb_w - 20, 56, 9.0, 0xFFFFFF, 22);
            } else if i > 0 && i.saturating_sub(1) != self.active_note {
                fill_rect_alpha(fb, wx + 22, ny - 2, sb_w - 44, 1, 0xFFFFFF, 10);
            }
            let mut lines_it = body.lines();
            let first_line = lines_it.next().unwrap_or("Untitled Note").trim();
            let title = if first_line.is_empty() { "Untitled Note" } else { first_line };
            let preview = lines_it
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().trim_start_matches("[x] ").trim_start_matches("[ ] ").trim_start_matches("- "))
                .unwrap_or("No additional text");
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 20, ny + 9, wx + sb_w - 18, title, INK, 250);
            let mut sub = format!("{date_lbl}  {preview}");
            let max_sub_w = sb_w - 42;
            if text.measure(FontKind::SansRegular, 11, &sub) > max_sub_w {
                while !sub.is_empty() && text.measure(FontKind::SansRegular, 11, &format!("{sub}...")) > max_sub_w {
                    sub.pop();
                }
                sub.push_str("...");
            }
            text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 20, ny + 30, wx + sb_w - 18, &sub, MUTED, 215);
        }

        // Top-right ONLY 3 small monochrome icons: [Checklist] [Aa] [Trash]
        draw_sym_checklist(fb, (wx + ww - 90) as f32, (wy + 21) as f32, MUTED, 235);
        text.draw(
            fb,
            FontKind::SansSemiBold,
            13,
            wx + ww - 64,
            wy + 14,
            "Aa",
            if self.notes_large_font { INK } else { MUTED },
            240,
        );
        draw_sym_trash(fb, (wx + ww - 26) as f32, (wy + 21) as f32, MUTED, 235);

        let active_idx = self.active_note.min(self.notes.len() - 1);
        let (date_lbl, body) = &self.notes[active_idx];

        let stamp = format!("{date_lbl}, 18:10");
        let st_w = text.measure(FontKind::SansRegular, 11, &stamp);
        text.draw(fb, FontKind::SansRegular, 11, rx + (rw - st_w) / 2, wy + 46, &stamp, DIM, 220);

        let pad_x = 40;
        let content_x = rx + pad_x;
        let content_max_x = rx + rw - pad_x;
        let mut cy = wy + 76;
        let max_y = wy + wh - 24;
        let body_sz = if self.notes_large_font { 16 } else { 14 };
        let line_h = if self.notes_large_font { 27 } else { 24 };

        let mut last_line_end_x = content_x;
        let mut last_line_y = cy;

        for (li, raw_line) in body.split('\n').enumerate() {
            if cy + line_h > max_y {
                break;
            }
            if li == 0 {
                let heading = if raw_line.is_empty() { "Untitled" } else { raw_line };
                let col = if raw_line.is_empty() { DIM } else { INK };
                text.draw_clipped(fb, FontKind::SansSemiBold, 22, content_x, cy, content_max_x, heading, col, 255);
                last_line_end_x = content_x + text.measure(FontKind::SansSemiBold, 22, raw_line);
                last_line_y = cy + 3;
                cy += 36;
                continue;
            }
            if raw_line.trim().is_empty() {
                last_line_end_x = content_x;
                last_line_y = cy;
                cy += 14;
                continue;
            }

            if let Some(rest) = raw_line.strip_prefix("[x] ") {
                fill_aa_circle(fb, (content_x + 7) as f32, (cy + 9) as f32, 6.5, acc, 245);
                draw_icon_check(fb, (content_x + 3) as f32, (cy + 5) as f32, 0xFFFFFF, 255);
                text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 22, cy + 1, content_max_x, rest, MUTED, 225);
                last_line_end_x = content_x + 22 + text.measure(FontKind::SansRegular, body_sz, rest);
                last_line_y = cy + 1;
                cy += line_h + 2;
            } else if let Some(rest) = raw_line.strip_prefix("[ ] ") {
                draw_rounded_border(fb, content_x + 1, cy + 2, 13, 13, 6.5, MUTED, 200);
                text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 22, cy + 1, content_max_x, rest, INK, 242);
                last_line_end_x = content_x + 22 + text.measure(FontKind::SansRegular, body_sz, rest);
                last_line_y = cy + 1;
                cy += line_h + 2;
            } else if let Some(rest) = raw_line.strip_prefix("- ") {
                fill_aa_circle(fb, (content_x + 5) as f32, (cy + 9) as f32, 2.2, MUTED, 215);
                text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 16, cy + 1, content_max_x, rest, INK, 236);
                last_line_end_x = content_x + 16 + text.measure(FontKind::SansRegular, body_sz, rest);
                last_line_y = cy + 1;
                cy += line_h;
            } else {
                let max_w = (content_max_x - content_x).max(120);
                let mut line_buf = String::new();
                for word in raw_line.split_whitespace() {
                    let cand = if line_buf.is_empty() {
                        word.to_string()
                    } else {
                        format!("{line_buf} {word}")
                    };
                    if text.measure(FontKind::SansRegular, body_sz, &cand) > max_w && !line_buf.is_empty() {
                        if cy + line_h > max_y {
                            break;
                        }
                        text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x, cy, content_max_x, &line_buf, 0xD8D8E0, 240);
                        cy += line_h;
                        line_buf = word.to_string();
                    } else {
                        line_buf = cand;
                    }
                }
                if !line_buf.is_empty() && cy + line_h <= max_y {
                    text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x, cy, content_max_x, &line_buf, 0xD8D8E0, 240);
                    last_line_end_x = content_x + text.measure(FontKind::SansRegular, body_sz, &line_buf);
                    last_line_y = cy;
                    cy += line_h;
                }
            }
        }

        if last_line_end_x + 4 < content_max_x {
            fill_rounded_rect(fb, last_line_end_x + 2, last_line_y, 2, body_sz as i32 + 2, 1.0, acc, 220);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_ledger_calc(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        _wh: i32,
        acc: u32,
        acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::LedgerCalc.icon_idx(), "Calculator", "", MUTED, acc);
        draw_tab_pills(fb, text, wx + 20, wy + 52, 166, 10, &["Basic", "Scientific", "Graph"], self.calc_mode, acc);

        fill_rounded_rect(fb, wx + 20, wy + 92, ww - 40, 82, 12.0, DEEP_BG, 240);
        draw_rounded_border(fb, wx + 20, wy + 92, ww - 40, 82, 12.0, 0xFFFFFF, 18);
        text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 36, wy + 104, wx + ww - 36, &self.calc_expr, MUTED, 230);
        let res_str = format!("{}", self.calc_val);
        let rw = text.measure(FontKind::MonoMedium, 28, &res_str);
        text.draw(fb, FontKind::MonoMedium, 28, wx + ww - 36 - rw, wy + 130, &res_str, INK, 255);

        match self.calc_mode {
            1 => {
                // Scientific & Programmer Readouts
                let bases = CalcEngine::to_bases(self.calc_val);
                let rows = [
                    ("Hex", bases.hex, acc_hi),
                    ("Decimal", format!("{}", bases.dec), INK),
                    ("Octal", bases.oct, AZURE),
                    ("Binary", bases.bin, VERDIGRIS),
                ];
                for (i, (k, v, col)) in rows.iter().enumerate() {
                    let ry = wy + 190 + (i as i32) * 44;
                    fill_rounded_rect(fb, wx + 20, ry, ww - 40, 36, 9.0, BLOCK_BG, 232);
                    text.draw(fb, FontKind::SansRegular, 12, wx + 34, ry + 11, k, MUTED, 235);
                    text.draw_clipped(fb, FontKind::MonoRegular, 13, wx + 112, ry + 10, wx + ww - 34, v, *col, 250);
                }
                let ops = ["<< 1", ">> 1", "+ 256", "× 2", "0xFF", "Clear"];
                for (i, op) in ops.iter().enumerate() {
                    let bx = wx + 20 + (i as i32) * 88;
                    draw_neutral_btn(fb, text, bx, wy + 382, 80, 36, op, false);
                }
            }
            2 => {
                // Clean Mathematical Graph Plotter (`y = sin(x)` / `cos(x)` / `x²`)
                draw_tab_pills(fb, text, wx + 20, wy + 190, 166, 10, &["y = sin(x)", "y = cos(x)", "y = 0.25x²"], self.calc_graph_fn, acc);
                let gx = wx + 20;
                let gy = wy + 234;
                let gw = ww - 40;
                let gh = 228;
                fill_rounded_rect(fb, gx, gy, gw, gh, 12.0, DEEP_BG, 240);
                draw_rounded_border(fb, gx, gy, gw, gh, 12.0, 0xFFFFFF, 18);
                // Axes
                let mid_x = gx + gw / 2;
                let mid_y = gy + gh / 2;
                fill_rect_alpha(fb, gx + 12, mid_y, gw - 24, 1, 0xFFFFFF, 24);
                fill_rect_alpha(fb, mid_x, gy + 12, 1, gh - 24, 0xFFFFFF, 24);
                // Smooth curve plot
                let mut prev: Option<(f32, f32)> = None;
                let steps = 80;
                for s in 0..=steps {
                    let u = (s as f32) / (steps as f32);
                    let x_math = (u - 0.5) * std::f32::consts::TAU * 1.5;
                    let y_math = match self.calc_graph_fn {
                        1 => x_math.cos(),
                        2 => (0.14 * x_math * x_math - 0.85).clamp(-1.05, 1.05),
                        _ => x_math.sin(),
                    };
                    let px = (gx + 16) as f32 + u * ((gw - 32) as f32);
                    let py = (mid_y as f32) - y_math * ((gh / 2 - 24) as f32);
                    if let Some((lx, ly)) = prev {
                        draw_aa_line(fb, lx, ly, px, py, 1.8, acc, 245);
                    }
                    prev = Some((px, py));
                }
            }
            _ => {
                let keys = [
                    "C", "(", ")", "/",
                    "7", "8", "9", "*",
                    "4", "5", "6", "-",
                    "1", "2", "3", "+",
                    "0", "00", "%", "=",
                ];
                for (ki, key) in keys.iter().enumerate() {
                    let col = (ki % 4) as i32;
                    let row = (ki / 4) as i32;
                    let bx = wx + 20 + col * 86;
                    let by = wy + 190 + row * 56;
                    let (bg, fg) = match *key {
                        "=" => (acc, p_fg),
                        "C" => (0x2D2024, CRIMSON),
                        "/" | "*" | "-" | "+" | "%" => (0x2A2A34, INK),
                        _ => (BLOCK_BG, INK),
                    };
                    fill_rounded_rect(fb, bx, by, 78, 48, 10.0, bg, 242);
                    draw_rounded_border(fb, bx, by, 78, 48, 10.0, 0xFFFFFF, 18);
                    let kw = text.measure(FontKind::SansSemiBold, 16, key);
                    text.draw(fb, FontKind::SansSemiBold, 16, bx + (78 - kw) / 2, by + 15, key, fg, 255);
                }
                fill_rounded_rect(fb, wx + 372, wy + 190, 168, 272, 11.0, BLOCK_BG, 232);
                draw_rounded_border(fb, wx + 372, wy + 190, 168, 272, 11.0, 0xFFFFFF, 16);
                text.draw(fb, FontKind::SansSemiBold, 11, wx + 384, wy + 204, "History", MUTED, 235);
                for (hi, h) in self.calc_history.iter().enumerate() {
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, wx + 384, wy + 230 + (hi as i32) * 34, wx + 530, h, MUTED, 230);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_chronos(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        _wh: i32,
        tick_ms: u64,
        acc: u32,
        _acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::Chronos.icon_idx(), "Clock", "", MUTED, acc);
        draw_tab_pills(fb, text, wx + 24, wy + 54, 176, 10, &["World Clock", "Timer", "Calendar"], self.chronos_tab, acc);

        let secs = tick_ms / 1000;
        let cur_s = (secs % 60) as f32;
        let cur_m = ((10 + (secs / 60)) % 60) as f32 + cur_s / 60.0;
        let cur_h = ((18 + (10 + (secs / 60)) / 60) % 24) as f32 + cur_m / 60.0;

        match self.chronos_tab {
            1 => {
                let mm = self.pomo_secs_left / 60;
                let ss = self.pomo_secs_left % 60;
                fill_rounded_rect(fb, wx + 24, wy + 102, ww - 48, 250, 14.0, BLOCK_BG, 235);
                draw_rounded_border(fb, wx + 24, wy + 102, ww - 48, 250, 14.0, 0xFFFFFF, 18);
                let title = if self.pomo_running { "Focus Timer Running" } else { "Focus Timer" };
                let tw = text.measure(FontKind::SansSemiBold, 13, title);
                text.draw(fb, FontKind::SansSemiBold, 13, wx + (ww - tw) / 2, wy + 132, title, MUTED, 240);
                let big = format!("{mm:02}:{ss:02}");
                let bw = text.measure(FontKind::MonoMedium, 48, &big);
                text.draw(fb, FontKind::MonoMedium, 48, wx + (ww - bw) / 2, wy + 174, &big, INK, 255);
                let pct = ((self.pomo_secs_left as i32) * 100) / (25 * 60);
                fill_rounded_rect(fb, wx + 124, wy + 258, ww - 248, 8, 4.0, DEEP_BG, 245);
                fill_rounded_rect(fb, wx + 124, wy + 258, ((ww - 248) * pct) / 100, 8, 4.0, acc, 245);
                draw_pill_btn(fb, text, wx + 180, wy + 292, 160, 36, if self.pomo_running { "Pause" } else { "Start" }, acc, p_fg, None);
                draw_neutral_btn(fb, text, wx + 360, wy + 292, 160, 36, "Reset", false);
            }
            2 => {
                let (m_name, days, first_wd) = CalendarGrid::month_2026(self.cal_month);
                draw_neutral_btn(fb, text, wx + 24, wy + 102, 76, 30, "< Prev", false);
                let mw = text.measure(FontKind::SansSemiBold, 16, m_name);
                text.draw(fb, FontKind::SansSemiBold, 16, wx + (ww - mw) / 2, wy + 107, m_name, INK, 250);
                draw_neutral_btn(fb, text, wx + ww - 100, wy + 102, 76, 30, "Next >", false);

                let dows = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
                for (di, d) in dows.iter().enumerate() {
                    text.draw(fb, FontKind::SansRegular, 11, wx + 46 + (di as i32) * 100, wy + 150, d, DIM, 230);
                }
                for day in 1..=days {
                    let slot = first_wd + day - 1;
                    let col = (slot % 7) as i32;
                    let row = (slot / 7) as i32;
                    let dx = wx + 26 + col * 100;
                    let dy = wy + 174 + row * 50;
                    let today = self.cal_month == 11 && day == 30;
                    fill_rounded_rect(fb, dx, dy, 88, 42, 8.0, if today { acc } else { BLOCK_BG }, if today { 245 } else { 220 });
                    let ds = format!("{day}");
                    text.draw(fb, FontKind::SansSemiBold, 13, dx + 12, dy + 13, &ds, if today { p_fg } else { INK }, 250);
                }
            }
            _ => {
                fill_rounded_rect(fb, wx + 24, wy + 102, 310, 366, 14.0, BLOCK_BG, 235);
                draw_rounded_border(fb, wx + 24, wy + 102, 310, 366, 14.0, 0xFFFFFF, 18);
                draw_analog_clock_face(fb, (wx + 179) as f32, (wy + 244) as f32, 102.0, cur_h, cur_m, cur_s, acc);
                let dig = format!("{:02}:{:02}:{:02}", (cur_h as u32) % 24, (cur_m as u32) % 60, (cur_s as u32) % 60);
                let dw = text.measure(FontKind::MonoMedium, 20, &dig);
                text.draw(fb, FontKind::MonoMedium, 20, wx + 179 - dw / 2, wy + 372, &dig, INK, 250);
                let lc = "Local Time";
                let lw = text.measure(FontKind::SansRegular, 11, lc);
                text.draw(fb, FontKind::SansRegular, 11, wx + 179 - lw / 2, wy + 406, lc, MUTED, 225);

                let zones = [
                    ("London", 15i32, "UTC+0 · Today"),
                    ("Istanbul", 18, "UTC+3 · Today"),
                    ("Tokyo", 0, "UTC+9 · Tomorrow"),
                    ("New York", 10, "UTC-5 · Today"),
                ];
                for (zi, (city, h_off, sub)) in zones.iter().enumerate() {
                    let zy = wy + 102 + (zi as i32) * 94;
                    fill_rounded_rect(fb, wx + 354, zy, ww - 378, 82, 12.0, BLOCK_BG, 232);
                    draw_rounded_border(fb, wx + 354, zy, ww - 378, 82, 12.0, 0xFFFFFF, 18);
                    text.draw(fb, FontKind::SansSemiBold, 14, wx + 372, zy + 16, city, INK, 250);
                    text.draw(fb, FontKind::SansRegular, 11, wx + 372, zy + 44, sub, MUTED, 220);
                    let zh = ((*h_off as u64) + (secs / 3600)) % 24;
                    let zt = format!("{zh:02}:{:02}", (cur_m as u32) % 60);
                    let zw = text.measure(FontKind::MonoMedium, 22, &zt);
                    text.draw(fb, FontKind::MonoMedium, 22, wx + ww - 42 - zw, zy + 24, &zt, INK, 248);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_folio_reader(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        _atlas: &[u8; ICON_ATLAS_LEN],
        _atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        _acc: u32,
        _acc_hi: u32,
    ) {
        let sb_w = 210;
        fill_rounded_rect(fb, wx + 1, wy + 1, sb_w - 1, wh - 2, 13.0, 0x18181D, 232);
        fill_rect_alpha(fb, wx + sb_w, wy + 1, 1, wh - 2, 0xFFFFFF, 16);
        fill_aa_circle(fb, (wx + 22) as f32, (wy + 21) as f32, 6.0, 0xFF5F56, 255);
        fill_aa_circle(fb, (wx + 42) as f32, (wy + 21) as f32, 6.0, 0xFFBD2E, 255);
        fill_aa_circle(fb, (wx + 62) as f32, (wy + 21) as f32, 6.0, 0x27C93F, 255);

        let docs: [(&str, &str, &[&str]); 4] = [
            (
                "Design Notes.md",
                "Markdown · Today",
                &[
                    "Design Principles",
                    "",
                    "Good software stays calm and predictable. Powerful capabilities",
                    "work silently behind the scenes while the interface keeps only",
                    "what you need right now in clear focus.",
                    "",
                    "• Consistent 1.5px monochrome iconography across all apps",
                    "• Full-height translucent sidebars for navigation",
                    "• Generous whitespace and clear visual hierarchy",
                ],
            ),
            (
                "Release Guide.pdf",
                "PDF Document · 4 pages",
                &[
                    "Ammqr OS 3.9 Release Notes",
                    "",
                    "This update focuses on visual clarity, unified applications,",
                    "and effortless everyday workflows.",
                    "",
                    "• Files, Notes, Code, Preview, Activity, and Store refreshed",
                    "• Instant Space preview opens directly in Preview",
                    "• Automatic archive extraction on double-click",
                ],
            ),
            (
                "Shortcuts.txt",
                "Plain Text · 2 KB",
                &[
                    "Keyboard Shortcuts",
                    "",
                    "Alt + Space      Open Search",
                    "Space            Quickly preview selected file",
                    "Esc              Close overlay or dialog",
                    "Tab              Switch focus or clear search",
                ],
            ),
            (
                "Studio Guide.md",
                "Markdown · Yesterday",
                &[
                    "Getting Started",
                    "",
                    "Install desktop apps from Store or open downloaded installers",
                    "directly in Files. Support files are prepared automatically",
                    "in the background with zero manual configuration.",
                ],
            ),
        ];

        for (bi, (title, sub, _)) in docs.iter().enumerate() {
            let by = wy + 54 + (bi as i32) * 58;
            let active = bi == self.folio_book;
            if active {
                fill_rounded_rect(fb, wx + 10, by, sb_w - 20, 50, 9.0, 0xFFFFFF, 22);
            }
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 20, by + 9, wx + sb_w - 16, title, INK, 250);
            text.draw(fb, FontKind::SansRegular, 11, wx + 20, by + 28, sub, MUTED, 215);
        }

        draw_neutral_btn(fb, text, wx + 14, wy + wh - 48, sb_w - 28, 32, if self.folio_large_font { "Text: Large" } else { "Text: Default" }, false);

        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;
        let (title, sub, paras) = docs[self.folio_book.min(3)];

        fill_rect_alpha(fb, rx, wy + 42, rw, 1, 0xFFFFFF, 16);
        text.draw(fb, FontKind::SansSemiBold, 13, rx + 20, wy + 14, title, INK, 250);

        fill_rounded_rect(fb, rx + 22, wy + 58, rw - 44, wh - 76, 12.0, DEEP_BG, 236);
        draw_rounded_border(fb, rx + 22, wy + 58, rw - 44, wh - 76, 12.0, 0xFFFFFF, 16);
        text.draw(fb, FontKind::SansRegular, 11, rx + 46, wy + 78, sub, MUTED, 225);

        let fsz = if self.folio_large_font { 15 } else { 13 };
        let step = if self.folio_large_font { 26 } else { 23 };
        let mut py = wy + 106;
        for (li, line) in paras.iter().enumerate() {
            if py + step > wy + wh - 32 {
                break;
            }
            if li == 0 {
                text.draw_clipped(fb, FontKind::SansSemiBold, 20, rx + 46, py, rx + rw - 42, line, INK, 255);
                py += 32;
            } else {
                text.draw_clipped(fb, FontKind::SansRegular, fsz, rx + 46, py, rx + rw - 42, line, 0xD8D8E0, 240);
                py += step;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_agenda(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::Agenda.icon_idx(), "Reminders", "", MUTED, acc);

        let cols = [
            ("Today", acc),
            ("Scheduled", MUTED),
            ("Completed", VERDIGRIS),
        ];
        let col_w = (ww - 64) / 3;
        for (ci, (cname, ccol)) in cols.iter().enumerate() {
            let cx = wx + 20 + (ci as i32) * (col_w + 12);
            fill_rounded_rect(fb, cx, wy + 56, col_w, wh - 118, 12.0, BLOCK_BG, 232);
            draw_rounded_border(fb, cx, wy + 56, col_w, wh - 118, 12.0, 0xFFFFFF, 16);
            let cnt = self.tasks.iter().filter(|t| t.2 == ci).count();
            text.draw(fb, FontKind::SansSemiBold, 12, cx + 14, wy + 68, &format!("{cname} ({cnt})"), *ccol, 245);

            let mut cy = wy + 96;
            for (title, prio, tcol) in &self.tasks {
                if *tcol != ci || cy + 56 > wy + wh - 66 {
                    continue;
                }
                fill_rounded_rect(fb, cx + 10, cy, col_w - 20, 50, 9.0, DEEP_BG, 232);
                draw_rounded_border(fb, cx + 10, cy, col_w - 20, 50, 9.0, 0xFFFFFF, 16);
                text.draw_clipped(fb, FontKind::SansRegular, 12, cx + 18, cy + 10, cx + col_w - 16, title, INK, 248);
                text.draw(fb, FontKind::SansRegular, 10, cx + 18, cy + 29, prio, MUTED, 220);
                cy += 58;
            }
        }

        let by = wy + wh - 50;
        fill_rounded_rect(fb, wx + 20, by, ww - 156, 34, 9.0, DEEP_BG, 235);
        draw_rounded_border(fb, wx + 20, by, ww - 156, 34, 9.0, 0xFFFFFF, 22);
        let txt = if self.new_task_input.is_empty() {
            "Add a reminder..."
        } else {
            self.new_task_input.as_str()
        };
        text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 32, by + 10, wx + ww - 148, txt, if self.new_task_input.is_empty() { DIM } else { INK }, 245);
        draw_pill_btn(fb, text, wx + ww - 126, by, 106, 34, "Add", acc, p_fg, None);
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, wh: i32) -> Option<String> {
        match app {
            AppId::CodexNotes => {
                if (164..=204).contains(&rx) && (6..=40).contains(&ry) && self.notes.len() < 7 {
                    let n = self.notes.len() + 1;
                    self.notes.insert(0, ("Today".into(), format!("Untitled Note {n}\n")));
                    self.active_note = 0;
                    return None;
                }
                if (6..=40).contains(&ry) {
                    if (ww - 106..=ww - 74).contains(&rx) {
                        if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                            if !body.ends_with('\n') {
                                body.push('\n');
                            }
                            body.push_str("[ ] New item");
                        }
                        return None;
                    }
                    if (ww - 72..=ww - 44).contains(&rx) {
                        self.notes_large_font = !self.notes_large_font;
                        return None;
                    }
                    if (ww - 42..=ww - 10).contains(&rx) && !self.notes.is_empty() {
                        self.notes.remove(self.active_note);
                        if self.active_note >= self.notes.len() {
                            self.active_note = self.notes.len().saturating_sub(1);
                        }
                        return None;
                    }
                }
                if rx < 208 && ry >= 52 {
                    let idx = ((ry - 52) / 62) as usize;
                    if idx < self.notes.len() {
                        self.active_note = idx;
                    }
                }
            }
            AppId::LedgerCalc => {
                if (50..=82).contains(&ry) {
                    for mi in 0..3 {
                        let tx = 20 + (mi as i32) * 176;
                        if (tx..=tx + 166).contains(&rx) {
                            self.calc_mode = mi;
                            return None;
                        }
                    }
                }
                if self.calc_mode == 0 && (190..=470).contains(&ry) && (20..=360).contains(&rx) {
                    let keys = [
                        "C", "(", ")", "/",
                        "7", "8", "9", "*",
                        "4", "5", "6", "-",
                        "1", "2", "3", "+",
                        "0", "00", "%", "=",
                    ];
                    let col = ((rx - 20) / 86).clamp(0, 3) as usize;
                    let row = ((ry - 190) / 56).clamp(0, 4) as usize;
                    match keys[row * 4 + col] {
                        "C" => {
                            self.calc_expr.clear();
                            self.calc_val = 0;
                        }
                        "=" => self.eval_calc(),
                        k => {
                            if self.calc_expr.len() < 34 {
                                self.calc_expr.push_str(k);
                            }
                        }
                    }
                } else if self.calc_mode == 1 && (382..=420).contains(&ry) {
                    let idx = ((rx - 20) / 88).max(0) as usize;
                    match idx {
                        0 => self.calc_val = self.calc_val.wrapping_shl(1),
                        1 => self.calc_val >>= 1,
                        2 => self.calc_val = self.calc_val.saturating_add(256),
                        3 => self.calc_val = self.calc_val.saturating_mul(2),
                        4 => self.calc_val = 0xFF,
                        5 => self.calc_val = 0,
                        _ => {}
                    }
                    self.calc_expr = format!("0x{:X}", self.calc_val as u64);
                } else if self.calc_mode == 2 && (190..=220).contains(&ry) {
                    for k in 0..3 {
                        let tx = 20 + (k as i32) * 176;
                        if (tx..=tx + 166).contains(&rx) {
                            self.calc_graph_fn = k;
                        }
                    }
                }
            }
            AppId::Chronos => {
                if (52..=84).contains(&ry) {
                    for ti in 0..3 {
                        let tx = 24 + (ti as i32) * 186;
                        if (tx..=tx + 176).contains(&rx) {
                            self.chronos_tab = ti;
                            return None;
                        }
                    }
                }
                if self.chronos_tab == 1 && (290..=332).contains(&ry) {
                    if (180..=340).contains(&rx) {
                        self.pomo_running = !self.pomo_running;
                        return Some(if self.pomo_running { "Timer started".into() } else { "Timer paused".into() });
                    } else if (360..=520).contains(&rx) {
                        self.pomo_running = false;
                        self.pomo_secs_left = 25 * 60;
                    }
                } else if self.chronos_tab == 2 && (100..=134).contains(&ry) {
                    if (24..=100).contains(&rx) {
                        self.cal_month = if self.cal_month <= 1 { 12 } else { self.cal_month - 1 };
                    } else if (ww - 100..=ww - 24).contains(&rx) {
                        self.cal_month = if self.cal_month >= 12 { 1 } else { self.cal_month + 1 };
                    }
                }
            }
            AppId::FolioReader => {
                if rx < 210 {
                    if (wh - 50..=wh - 14).contains(&ry) {
                        self.folio_large_font = !self.folio_large_font;
                    } else if ry >= 54 {
                        let bi = ((ry - 54) / 58) as usize;
                        if bi < 4 {
                            self.folio_book = bi;
                        }
                    }
                }
            }
            AppId::Agenda => {
                if (wh - 52..=wh - 14).contains(&ry) && (ww - 126..=ww - 20).contains(&rx) {
                    let t = self.new_task_input.trim().to_string();
                    if !t.is_empty() {
                        self.tasks.push((t, "Normal", 0));
                        self.new_task_input.clear();
                        return Some("Reminder added".into());
                    }
                } else if (96..=wh - 66).contains(&ry) {
                    let col_w = (ww - 64) / 3;
                    let ci = ((rx - 20) / (col_w + 12)).clamp(0, 2) as usize;
                    let row = ((ry - 96) / 58).max(0) as usize;
                    let mut seen = 0usize;
                    for t in &mut self.tasks {
                        if t.2 == ci {
                            if seen == row {
                                t.2 = (t.2 + 1) % 3;
                                return None;
                            }
                            seen += 1;
                        }
                    }
                }
            }
            _ => {}
        }
        None
    }

    pub fn on_key_char(&mut self, app: AppId, ch: u32) {
        match app {
            AppId::CodexNotes => {
                if self.notes.is_empty() && (0x20..=0x7E).contains(&ch) {
                    self.notes.push(("Today".into(), String::new()));
                    self.active_note = 0;
                }
                if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                    if ch == 8 {
                        body.pop();
                    } else if ch == 13 {
                        body.push('\n');
                    } else if (0x20..=0x7E).contains(&ch)
                        && body.len() < 1200
                        && let Some(c) = char::from_u32(ch)
                    {
                        body.push(c);
                    }
                }
            }
            AppId::LedgerCalc => {
                if ch == 13 {
                    self.eval_calc();
                } else if ch == 8 {
                    self.calc_expr.pop();
                } else if (0x20..=0x7E).contains(&ch)
                    && self.calc_expr.len() < 34
                    && let Some(c) = char::from_u32(ch)
                {
                    self.calc_expr.push(c);
                }
            }
            AppId::Agenda => {
                if ch == 13 {
                    let t = self.new_task_input.trim().to_string();
                    if !t.is_empty() {
                        self.tasks.push((t, "Normal", 0));
                        self.new_task_input.clear();
                    }
                } else if ch == 8 {
                    self.new_task_input.pop();
                } else if (0x20..=0x7E).contains(&ch)
                    && self.new_task_input.len() < 48
                    && let Some(c) = char::from_u32(ch)
                {
                    self.new_task_input.push(c);
                }
            }
            _ => {}
        }
    }
}
