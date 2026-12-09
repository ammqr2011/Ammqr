// SPDX-License-Identifier: GPL-3.0-only

//! Productivity Applications (Native Tri-Mode `Day` / `Night` / `Midnight` `&ThemePalette`):
//! - `Notes`: Borderless writing & interactive clickable checklists with scroll & full Unicode
//! - `Calculator`: Floating-point Basic, Scientific, and Graph modes with clickable History
//! - `Clock`: Live World Clock with proper UTC offsets, Timer with presets, and responsive Calendar
//! - `Preview`: Unified document viewer with vibrancy sidebar & wheel scrolling
//! - `Reminders`: Today / Scheduled / Completed board with priority toggle & delete

use ammqr_core::apps_core::{CalcEngine, CalendarGrid};

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, draw_aa_line, draw_analog_clock_face_themed, draw_icon_check,
    draw_rounded_border, draw_sym_checklist, draw_sym_new_note, draw_sym_trash, fill_aa_circle,
    fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass_left_rounded,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{
    accent_fg, draw_app_header_themed, draw_neutral_btn_themed, draw_pill_btn, draw_tab_pills_themed,
};

fn is_printable_unicode(c: u32) -> bool {
    (0x20..=0x7E).contains(&c) || (c >= 0xA0 && !(0xE000..=0xF8FF).contains(&c))
}

/// Clean recursive-descent floating-point evaluator for Basic Calculator (supports decimals & parentheses).
fn eval_f64_expr(s: &str) -> Result<f64, &'static str> {
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if bytes.is_empty() {
        return Ok(0.0);
    }
    let mut pos = 0usize;
    let val = parse_add_sub(&bytes, &mut pos)?;
    if pos != bytes.len() {
        return Err("Syntax error");
    }
    if !val.is_finite() {
        return Err("Overflow");
    }
    Ok(val)
}

fn parse_add_sub(b: &[u8], pos: &mut usize) -> Result<f64, &'static str> {
    let mut lhs = parse_mul_div(b, pos)?;
    while *pos < b.len() {
        match b[*pos] {
            b'+' => {
                *pos += 1;
                lhs += parse_mul_div(b, pos)?;
            }
            b'-' => {
                *pos += 1;
                lhs -= parse_mul_div(b, pos)?;
            }
            _ => break,
        }
    }
    Ok(lhs)
}

fn parse_mul_div(b: &[u8], pos: &mut usize) -> Result<f64, &'static str> {
    let mut lhs = parse_unary(b, pos)?;
    while *pos < b.len() {
        match b[*pos] {
            b'*' => {
                *pos += 1;
                lhs *= parse_unary(b, pos)?;
            }
            b'/' => {
                *pos += 1;
                let rhs = parse_unary(b, pos)?;
                if rhs.abs() < 1e-12 {
                    return Err("Div by 0");
                }
                lhs /= rhs;
            }
            b'%' => {
                *pos += 1;
                let rhs = parse_unary(b, pos)?;
                if rhs.abs() < 1e-12 {
                    return Err("Div by 0");
                }
                lhs %= rhs;
            }
            _ => break,
        }
    }
    Ok(lhs)
}

fn parse_unary(b: &[u8], pos: &mut usize) -> Result<f64, &'static str> {
    if *pos < b.len() && b[*pos] == b'-' {
        *pos += 1;
        return Ok(-parse_unary(b, pos)?);
    }
    if *pos < b.len() && b[*pos] == b'+' {
        *pos += 1;
        return parse_unary(b, pos);
    }
    if *pos < b.len() && b[*pos] == b'(' {
        *pos += 1;
        let v = parse_add_sub(b, pos)?;
        if *pos >= b.len() || b[*pos] != b')' {
            return Err("Unclosed (");
        }
        *pos += 1;
        return Ok(v);
    }
    // Optional hex literal `0x...`
    if *pos + 2 <= b.len() && b[*pos] == b'0' && (b[*pos + 1] == b'x' || b[*pos + 1] == b'X') {
        *pos += 2;
        let start = *pos;
        while *pos < b.len() && b[*pos].is_ascii_hexdigit() {
            *pos += 1;
        }
        if *pos == start {
            return Err("Bad hex");
        }
        let hex_s = core::str::from_utf8(&b[start..*pos]).map_err(|_| "Bad hex")?;
        let n = i64::from_str_radix(hex_s, 16).map_err(|_| "Overflow")?;
        return Ok(n as f64);
    }
    let start = *pos;
    let mut seen_dot = false;
    while *pos < b.len() {
        let c = b[*pos];
        if c.is_ascii_digit() {
            *pos += 1;
        } else if c == b'.' && !seen_dot {
            seen_dot = true;
            *pos += 1;
        } else {
            break;
        }
    }
    if *pos == start {
        return Err("Syntax error");
    }
    let num_s = core::str::from_utf8(&b[start..*pos]).map_err(|_| "Syntax error")?;
    num_s.parse::<f64>().map_err(|_| "Syntax error")
}

fn format_calc_f64(v: f64) -> String {
    if !v.is_finite() {
        return "Error".into();
    }
    let rounded = v.round();
    if (v - rounded).abs() < 1e-9 && v.abs() < 1e13 {
        return format!("{}", rounded as i64);
    }
    let s = format!("{v:.6}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub struct ProductivityState {
    // Notes
    pub notes: Vec<(String, String)>,
    pub active_note: usize,
    pub notes_large_font: bool,
    pub notes_sidebar_scroll: usize,
    pub notes_body_scroll: usize,
    // Calculator
    pub calc_mode: usize, // 0=Basic, 1=Scientific, 2=Graph
    pub calc_expr: String,
    pub calc_val: i64,
    pub calc_display: String,
    pub calc_error: Option<&'static str>,
    pub calc_history: Vec<(String, String)>, // (expr, display_line)
    pub calc_graph_fn: usize, // 0=sin(x), 1=cos(x), 2=0.25x^2
    // Clock
    pub chronos_tab: usize, // 0=World Clock, 1=Timer, 2=Calendar
    pub pomo_total_secs: u32,
    pub pomo_secs_left: u32,
    pub pomo_running: bool,
    pub pomo_accum_ms: u32,
    pub cal_month: u32,
    // Preview
    pub folio_book: usize,
    pub folio_large_font: bool,
    pub folio_scroll: usize,
    // Reminders
    pub tasks: Vec<(String, &'static str, usize)>,
    pub new_task_input: String,
    pub new_task_high: bool,
    pub agenda_scroll: [usize; 3],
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
            notes_sidebar_scroll: 0,
            notes_body_scroll: 0,
            calc_mode: 0,
            calc_expr: "(1024 * 64) + 256".into(),
            calc_val: 65792,
            calc_display: "65792".into(),
            calc_error: None,
            calc_history: vec![
                ("(10 + 20) * 3 - 4".into(), "(10 + 20) * 3 - 4 = 86".into()),
                ("4096 / 49".into(), "4096 / 49 = 83.5918".into()),
            ],
            calc_graph_fn: 0,
            chronos_tab: 0,
            pomo_total_secs: 25 * 60,
            pomo_secs_left: 25 * 60,
            pomo_running: false,
            pomo_accum_ms: 0,
            cal_month: 11,
            folio_book: 0,
            folio_large_font: false,
            folio_scroll: 0,
            tasks: vec![
                ("Review typography and contrast".into(), "High", 2),
                ("Organize Desktop folders".into(), "Normal", 2),
                ("Prepare studio presentation".into(), "High", 1),
                ("Update team documentation".into(), "Normal", 1),
                ("Back up photo library".into(), "Normal", 0),
                ("Plan quarterly roadmap".into(), "High", 0),
            ],
            new_task_input: String::new(),
            new_task_high: false,
            agenda_scroll: [0; 3],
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
        match eval_f64_expr(&self.calc_expr) {
            Ok(v) => {
                let disp = format_calc_f64(v);
                let orig = self.calc_expr.trim().to_string();
                let entry = format!("{orig} = {disp}");
                self.calc_val = v.round().clamp(i64::MIN as f64, i64::MAX as f64) as i64;
                self.calc_display = disp.clone();
                self.calc_error = None;
                if !orig.is_empty() && orig != disp {
                    self.calc_history.insert(0, (orig, entry));
                    self.calc_history.truncate(6);
                }
                self.calc_expr = disp;
            }
            Err(e) => {
                self.calc_error = Some(e);
            }
        }
    }

    pub fn set_calc_from_pulse(&mut self, expr: &str, result_val: i64) {
        self.calc_mode = 0;
        self.calc_expr = expr.to_string();
        self.calc_val = result_val;
        self.calc_display = result_val.to_string();
        self.calc_error = None;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_codex_notes(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        clock_hms: (u64, u64, u64),
    ) {
        let sb_w = 208;
        fill_vibrancy_glass_left_rounded(
            fb,
            blur,
            wx,
            wy,
            sb_w,
            wh,
            pal.radius,
            pal.sidebar_bg,
            pal.sidebar_alpha,
        );
        fill_rect_alpha(fb, wx + sb_w, wy + 1, 1, wh - 2, pal.divider, pal.divider_alpha);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 82, wy + 13, wx + sb_w - 40, "Notes", pal.ink_primary, 248);

        // New Note icon button (`28x28` hover pill)
        let nn_x = wx + sb_w - 38;
        let nn_hov = (nn_x..=nn_x + 28).contains(&mx) && (wy + 7..=wy + 35).contains(&my);
        if nn_hov {
            fill_rounded_rect(fb, nn_x, wy + 7, 28, 28, 7.0, pal.card_hover, 215);
        }
        draw_sym_new_note(fb, (nn_x + 14) as f32, (wy + 21) as f32, if nn_hov { pal.ink_primary } else { pal.ink_secondary }, 242);

        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;
        fill_rect_alpha(fb, rx, wy + 41, rw, 1, pal.divider, pal.divider_alpha);

        if self.notes.is_empty() {
            let empty_msg = "No Notes — click New Note above";
            let ew = text.measure(FontKind::SansRegular, 14, empty_msg);
            text.draw_clipped(fb, FontKind::SansRegular, 14, rx + ((rw - ew) / 2).max(16), wy + wh / 2 - 8, rx + rw - 16, empty_msg, pal.ink_tertiary, 235);
            return;
        }

        let vis_notes = ((wh - 64) / 62).max(1) as usize;
        let sb_scroll = self.notes_sidebar_scroll.min(self.notes.len().saturating_sub(vis_notes));
        for (vi, (date_lbl, body)) in self.notes.iter().skip(sb_scroll).take(vis_notes).enumerate() {
            let i = sb_scroll + vi;
            let ny = wy + 52 + (vi as i32) * 62;
            let active = i == self.active_note;
            let hov = (wx + 10..=wx + sb_w - 10).contains(&mx) && (ny..=ny + 56).contains(&my);
            if active {
                fill_rounded_rect(fb, wx + 10, ny, sb_w - 20, 56, 9.0, pal.pill_active_bg, 240);
                draw_rounded_border(fb, wx + 10, ny, sb_w - 20, 56, 9.0, pal.accent, if pal.is_light { 85 } else { 110 });
            } else if hov {
                fill_rounded_rect(fb, wx + 10, ny, sb_w - 20, 56, 9.0, pal.card_hover, 180);
            } else if vi > 0 && i.saturating_sub(1) != self.active_note {
                fill_rect_alpha(fb, wx + 22, ny - 2, sb_w - 44, 1, pal.divider, pal.divider_alpha / 2);
            }
            let mut lines_it = body.lines();
            let first_line = lines_it.next().unwrap_or("Untitled Note").trim();
            let title = if first_line.is_empty() { "Untitled Note" } else { first_line };
            let preview = lines_it
                .find(|l| !l.trim().is_empty())
                .map(|l| l.trim().trim_start_matches("[x] ").trim_start_matches("[ ] ").trim_start_matches("- "))
                .unwrap_or("No additional text");
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 20, ny + 9, wx + sb_w - 18, title, pal.ink_primary, 252);
            let mut sub = format!("{date_lbl}  {preview}");
            let max_sub_w = sb_w - 42;
            if text.measure(FontKind::SansRegular, 11, &sub) > max_sub_w {
                while !sub.is_empty() && text.measure(FontKind::SansRegular, 11, &format!("{sub}...")) > max_sub_w {
                    sub.pop();
                }
                sub.push_str("...");
            }
            text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 20, ny + 30, wx + sb_w - 18, &sub, pal.ink_secondary, 226);
        }

        // Top-right 3 monochrome toolbar icons with crisp `28x28` hover pills: [Checklist] [Aa] [Trash]
        let btn_y = wy + 7;
        let chk_x = wx + ww - 104;
        let aa_x = wx + ww - 72;
        let tr_x = wx + ww - 40;
        let chk_hov = (chk_x..=chk_x + 28).contains(&mx) && (btn_y..=btn_y + 28).contains(&my);
        let aa_hov = (aa_x..=aa_x + 28).contains(&mx) && (btn_y..=btn_y + 28).contains(&my);
        let tr_hov = (tr_x..=tr_x + 28).contains(&mx) && (btn_y..=btn_y + 28).contains(&my);
        if chk_hov {
            fill_rounded_rect(fb, chk_x, btn_y, 28, 28, 7.0, pal.card_hover, 215);
        }
        if aa_hov || self.notes_large_font {
            fill_rounded_rect(fb, aa_x, btn_y, 28, 28, 7.0, if self.notes_large_font { pal.pill_active_bg } else { pal.card_hover }, 215);
        }
        if tr_hov {
            fill_rounded_rect(fb, tr_x, btn_y, 28, 28, 7.0, pal.card_hover, 215);
        }
        draw_sym_checklist(fb, (chk_x + 14) as f32, (wy + 21) as f32, if chk_hov { pal.ink_primary } else { pal.ink_secondary }, 240);
        let aa_w = text.measure(FontKind::SansSemiBold, 13, "Aa");
        text.draw(
            fb,
            FontKind::SansSemiBold,
            13,
            aa_x + (28 - aa_w) / 2,
            wy + 14,
            "Aa",
            if self.notes_large_font { pal.accent } else if aa_hov { pal.ink_primary } else { pal.ink_secondary },
            248,
        );
        draw_sym_trash(fb, (tr_x + 14) as f32, (wy + 21) as f32, if tr_hov { pal.status_red } else { pal.ink_secondary }, 240);

        let active_idx = self.active_note.min(self.notes.len() - 1);
        let (date_lbl, body) = &self.notes[active_idx];

        let stamp = format!("{date_lbl}, {:02}:{:02}", clock_hms.0, clock_hms.1);
        let st_w = text.measure(FontKind::SansRegular, 11, &stamp);
        text.draw_clipped(fb, FontKind::SansRegular, 11, rx + ((rw - st_w) / 2).max(16), wy + 48, rx + rw - 16, &stamp, pal.ink_tertiary, 228);

        let pad_x = 36;
        let content_x = rx + pad_x;
        let content_max_x = rx + rw - pad_x;
        let max_w = (content_max_x - content_x).max(120);
        let body_sz = if self.notes_large_font { 16 } else { 14 };
        let line_h = if self.notes_large_font { 27 } else { 24 };

        // Pre-layout visual rows so scrolling & caret positioning work smoothly!
        enum NoteRow {
            Heading(String),
            Blank,
            CheckDone(String),
            CheckTodo(String),
            Bullet(String),
            Body(String),
        }
        let mut vrows: Vec<NoteRow> = Vec::new();
        for (li, raw_line) in body.split('\n').enumerate() {
            if li == 0 {
                vrows.push(NoteRow::Heading(raw_line.to_string()));
                continue;
            }
            if raw_line.is_empty() {
                vrows.push(NoteRow::Blank);
                continue;
            }
            if let Some(rest) = raw_line.strip_prefix("[x] ") {
                vrows.push(NoteRow::CheckDone(rest.to_string()));
            } else if let Some(rest) = raw_line.strip_prefix("[ ] ") {
                vrows.push(NoteRow::CheckTodo(rest.to_string()));
            } else if let Some(rest) = raw_line.strip_prefix("- ") {
                vrows.push(NoteRow::Bullet(rest.to_string()));
            } else {
                // Word-wrap while preserving trailing whitespace so spacebar visibly advances the caret!
                let trail_spaces = raw_line.len() - raw_line.trim_end_matches(' ').len();
                let mut line_buf = String::new();
                for word in raw_line.split_whitespace() {
                    let cand = if line_buf.is_empty() {
                        word.to_string()
                    } else {
                        format!("{line_buf} {word}")
                    };
                    if text.measure(FontKind::SansRegular, body_sz, &cand) > max_w && !line_buf.is_empty() {
                        vrows.push(NoteRow::Body(line_buf));
                        line_buf = word.to_string();
                    } else {
                        line_buf = cand;
                    }
                }
                for _ in 0..trail_spaces {
                    line_buf.push(' ');
                }
                vrows.push(NoteRow::Body(line_buf));
            }
        }

        let start_row = self.notes_body_scroll.min(vrows.len().saturating_sub(1));
        let mut cy = wy + 76;
        let max_y = wy + wh - 20;
        let mut last_line_end_x = content_x;
        let mut last_line_y = cy;

        for row in vrows.iter().skip(start_row) {
            if cy + line_h > max_y {
                break;
            }
            match row {
                NoteRow::Heading(s) => {
                    let heading = if s.is_empty() { "Untitled" } else { s.as_str() };
                    let col = if s.is_empty() { pal.ink_tertiary } else { pal.ink_primary };
                    text.draw_clipped(fb, FontKind::SansSemiBold, 22, content_x, cy, content_max_x, heading, col, 255);
                    last_line_end_x = content_x + text.measure(FontKind::SansSemiBold, 22, s);
                    last_line_y = cy + 3;
                    cy += 36;
                }
                NoteRow::Blank => {
                    last_line_end_x = content_x;
                    last_line_y = cy;
                    cy += 14;
                }
                NoteRow::CheckDone(rest) => {
                    fill_aa_circle(fb, (content_x + 7) as f32, (cy + 9) as f32, 6.5, pal.accent, 248);
                    draw_icon_check(fb, (content_x + 3) as f32, (cy + 5) as f32, pal.ink_on_accent, 255);
                    text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 22, cy + 1, content_max_x, rest, pal.ink_tertiary, 232);
                    last_line_end_x = content_x + 22 + text.measure(FontKind::SansRegular, body_sz, rest);
                    last_line_y = cy + 1;
                    cy += line_h + 2;
                }
                NoteRow::CheckTodo(rest) => {
                    draw_rounded_border(fb, content_x + 1, cy + 2, 13, 13, 6.5, pal.ink_secondary, 220);
                    text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 22, cy + 1, content_max_x, rest, pal.ink_primary, 248);
                    last_line_end_x = content_x + 22 + text.measure(FontKind::SansRegular, body_sz, rest);
                    last_line_y = cy + 1;
                    cy += line_h + 2;
                }
                NoteRow::Bullet(rest) => {
                    fill_aa_circle(fb, (content_x + 5) as f32, (cy + 9) as f32, 2.3, pal.ink_secondary, 220);
                    text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 16, cy + 1, content_max_x, rest, pal.ink_primary, 244);
                    last_line_end_x = content_x + 16 + text.measure(FontKind::SansRegular, body_sz, rest);
                    last_line_y = cy + 1;
                    cy += line_h;
                }
                NoteRow::Body(s) => {
                    text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x, cy, content_max_x, s, pal.ink_primary, 244);
                    last_line_end_x = content_x + text.measure(FontKind::SansRegular, body_sz, s);
                    last_line_y = cy;
                    cy += line_h;
                }
            }
        }

        let caret_x = (last_line_end_x + 2).min(content_max_x - 3);
        fill_rounded_rect(fb, caret_x, last_line_y, 2, body_sz as i32 + 2, 1.0, pal.accent, 235);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_ledger_calc(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::LedgerCalc.icon_idx(), "Calculator");
        let tab_w = ((ww - 60) / 3).clamp(112, 176);
        draw_tab_pills_themed(fb, text, pal, wx + 20, wy + 52, tab_w, 10, &["Basic", "Scientific", "Graph"], Some(self.calc_mode), mx, my);

        // Display Card
        fill_rounded_rect(fb, wx + 20, wy + 92, ww - 40, 82, 12.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 20, wy + 92, ww - 40, 82, 12.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 34, wy + 104, wx + ww - 34, &self.calc_expr, pal.ink_secondary, 236);
        let disp_str = self.calc_error.unwrap_or(self.calc_display.as_str());
        let disp_col = if self.calc_error.is_some() { pal.status_red } else { pal.ink_primary };
        let disp_sz = if disp_str.len() > 14 { 20 } else { 28 };
        let rw = text.measure(FontKind::MonoMedium, disp_sz, disp_str);
        let rx_num = (wx + ww - 34 - rw).max(wx + 32);
        text.draw_clipped(fb, FontKind::MonoMedium, disp_sz, rx_num, wy + 130, wx + ww - 30, disp_str, disp_col, 255);

        match self.calc_mode {
            1 => {
                let bases = CalcEngine::to_bases(self.calc_val);
                let rows = [
                    ("Hex", bases.hex, pal.accent),
                    ("Decimal", format!("{}", bases.dec), pal.ink_primary),
                    ("Octal", bases.oct, if pal.is_light { 0x0284C7 } else { 0x38BDF8 }),
                    ("Binary", bases.bin, pal.status_green),
                ];
                for (i, (k, v, col)) in rows.iter().enumerate() {
                    let ry = wy + 190 + (i as i32) * 44;
                    fill_rounded_rect(fb, wx + 20, ry, ww - 40, 36, 9.0, pal.card_bg, pal.card_alpha);
                    draw_rounded_border(fb, wx + 20, ry, ww - 40, 36, 9.0, pal.card_border, pal.card_border_alpha);
                    text.draw(fb, FontKind::SansRegular, 12, wx + 34, ry + 11, k, pal.ink_secondary, 238);
                    text.draw_clipped(fb, FontKind::MonoRegular, 13, wx + 112, ry + 10, wx + ww - 34, v, *col, 252);
                }
                let ops = ["<< 1", ">> 1", "+ 256", "× 2", "0xFF", "Clear"];
                let op_w = ((ww - 40 - 5 * 8) / 6).clamp(64, 86);
                for (i, op) in ops.iter().enumerate() {
                    let bx = wx + 20 + (i as i32) * (op_w + 8);
                    let hov = (bx..=bx + op_w).contains(&mx) && (wy + 382..=wy + 418).contains(&my);
                    draw_neutral_btn_themed(fb, text, pal, bx, wy + 382, op_w, 36, op, hov);
                }
            }
            2 => {
                draw_tab_pills_themed(fb, text, pal, wx + 20, wy + 190, tab_w, 10, &["y = sin(x)", "y = cos(x)", "y = 0.25x²"], Some(self.calc_graph_fn), mx, my);
                let gx = wx + 20;
                let gy = wy + 234;
                let gw = ww - 40;
                let gh = (wh - 254).max(160);
                fill_rounded_rect(fb, gx, gy, gw, gh, 12.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, gx, gy, gw, gh, 12.0, pal.card_border, pal.card_border_alpha);
                let mid_x = gx + gw / 2;
                let mid_y = gy + gh / 2;
                fill_rect_alpha(fb, gx + 12, mid_y, gw - 24, 1, pal.divider, pal.divider_alpha);
                fill_rect_alpha(fb, mid_x, gy + 12, 1, gh - 24, pal.divider, pal.divider_alpha);
                let mut prev: Option<(f32, f32)> = None;
                let steps = 80;
                for s in 0..=steps {
                    let u = (s as f32) / (steps as f32);
                    let x_math = (u - 0.5) * 6.0;
                    let y_math = match self.calc_graph_fn {
                        1 => x_math.cos(),
                        2 => (0.25 * x_math * x_math - 1.0).clamp(-1.05, 1.05),
                        _ => x_math.sin(),
                    };
                    let px = (gx + 16) as f32 + u * ((gw - 32) as f32);
                    let py = (mid_y as f32) - y_math * ((gh / 2 - 22) as f32);
                    if let Some((lx, ly)) = prev {
                        draw_aa_line(fb, lx, ly, px, py, 2.0, pal.accent, 248);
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
                    "0", ".", "<-", "=",
                ];
                let clear_bg = if pal.is_light { 0xFEE2E2 } else { 0x351820 };
                for (ki, key) in keys.iter().enumerate() {
                    let col = (ki % 4) as i32;
                    let row = (ki / 4) as i32;
                    let bx = wx + 20 + col * 86;
                    let by = wy + 190 + row * 56;
                    let hov = (bx..=bx + 78).contains(&mx) && (by..=by + 48).contains(&my);
                    let (bg, fg) = match *key {
                        "=" => (pal.accent, p_fg),
                        "C" => (clear_bg, pal.status_red),
                        "/" | "*" | "-" | "+" | "<-" | "(" | ")" => {
                            (if hov { pal.card_hover } else { pal.card_elevated }, pal.ink_primary)
                        }
                        _ => (if hov { pal.card_hover } else { pal.card_bg }, pal.ink_primary),
                    };
                    fill_rounded_rect(fb, bx, by, 78, 48, 10.0, bg, 246);
                    draw_rounded_border(fb, bx, by, 78, 48, 10.0, if *key == "=" { pal.accent } else { pal.card_border }, pal.card_border_alpha);
                    let kw = text.measure(FontKind::SansSemiBold, 16, key);
                    text.draw(fb, FontKind::SansSemiBold, 16, bx + (78 - kw) / 2, by + 15, key, fg, 255);
                }
                let hx = wx + 372;
                let hw = (ww - 392).max(150);
                fill_rounded_rect(fb, hx, wy + 190, hw, 272, 11.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, hx, wy + 190, hw, 272, 11.0, pal.card_border, pal.card_border_alpha);
                text.draw(fb, FontKind::SansSemiBold, 11, hx + 12, wy + 204, "History (click to recall)", pal.ink_secondary, 238);
                for (hi, (_, h_disp)) in self.calc_history.iter().take(6).enumerate() {
                    let hy = wy + 228 + (hi as i32) * 36;
                    let hov = (hx + 6..=hx + hw - 6).contains(&mx) && (hy - 4..=hy + 26).contains(&my);
                    if hov {
                        fill_rounded_rect(fb, hx + 6, hy - 4, hw - 12, 30, 7.0, pal.card_hover, 200);
                    }
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, hx + 12, hy + 4, hx + hw - 10, h_disp, if hov { pal.ink_primary } else { pal.ink_secondary }, 236);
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
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        clock_hms: (u64, u64, u64),
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::Chronos.icon_idx(), "Clock");
        let tab_w = ((ww - 68) / 3).clamp(120, 210);
        draw_tab_pills_themed(fb, text, pal, wx + 24, wy + 54, tab_w, 10, &["World Clock", "Timer", "Calendar"], Some(self.chronos_tab), mx, my);

        let cur_s = clock_hms.2 as f32;
        let cur_m = (clock_hms.1 as f32) + cur_s / 60.0;
        let cur_h = (clock_hms.0 as f32) + cur_m / 60.0;

        match self.chronos_tab {
            1 => {
                let mm = self.pomo_secs_left / 60;
                let ss = self.pomo_secs_left % 60;
                fill_rounded_rect(fb, wx + 24, wy + 102, ww - 48, 302, 14.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, wx + 24, wy + 102, ww - 48, 302, 14.0, pal.card_border, pal.card_border_alpha);
                let title = if self.pomo_running { "Focus Timer Running" } else { "Focus Timer" };
                let tw = text.measure(FontKind::SansSemiBold, 13, title);
                text.draw(fb, FontKind::SansSemiBold, 13, wx + (ww - tw) / 2, wy + 126, title, pal.ink_secondary, 240);
                let big = format!("{mm:02}:{ss:02}");
                let bw = text.measure(FontKind::MonoMedium, 48, &big);
                text.draw(fb, FontKind::MonoMedium, 48, wx + (ww - bw) / 2, wy + 162, &big, pal.ink_primary, 255);
                let denom = self.pomo_total_secs.max(1) as i32;
                let pct = ((self.pomo_secs_left as i32) * 100) / denom;
                let bar_w = (ww - 200).max(200);
                let bar_x = wx + (ww - bar_w) / 2;
                fill_rounded_rect(fb, bar_x, wy + 236, bar_w, 8, 4.0, pal.control_track, 245);
                fill_rounded_rect(fb, bar_x, wy + 236, (bar_w * pct) / 100, 8, 4.0, pal.accent, 250);

                // Duration Presets (`5m`, `15m`, `25m`, `45m`)
                let presets = [(5u32, "5m"), (15, "15m"), (25, "25m"), (45, "45m")];
                let pw_all = 4 * 64 + 3 * 10;
                let px0 = wx + (ww - pw_all) / 2;
                for (pi, (mins, lbl)) in presets.iter().enumerate() {
                    let bx = px0 + (pi as i32) * 74;
                    let active = self.pomo_total_secs == mins * 60;
                    let hov = (bx..=bx + 64).contains(&mx) && (wy + 264..=wy + 292).contains(&my);
                    if active {
                        draw_pill_btn(fb, text, bx, wy + 264, 64, 28, lbl, pal.pill_active_bg, pal.accent, Some(pal.accent));
                    } else {
                        draw_neutral_btn_themed(fb, text, pal, bx, wy + 264, 64, 28, lbl, hov);
                    }
                }

                // Centered `Start`/`Pause` + `Reset` buttons
                let cx_mid = wx + ww / 2;
                let start_x = cx_mid - 168;
                let reset_x = cx_mid + 8;
                draw_pill_btn(fb, text, start_x, wy + 318, 160, 36, if self.pomo_running { "Pause" } else { "Start" }, pal.accent, p_fg, None);
                let r_hov = (reset_x..=reset_x + 160).contains(&mx) && (wy + 318..=wy + 354).contains(&my);
                draw_neutral_btn_themed(fb, text, pal, reset_x, wy + 318, 160, 36, "Reset", r_hov);
            }
            2 => {
                let (m_name, days, first_wd) = CalendarGrid::month_2026(self.cal_month);
                let p_hov = (wx + 24..=wx + 100).contains(&mx) && (wy + 102..=wy + 132).contains(&my);
                let n_hov = (wx + ww - 100..=wx + ww - 24).contains(&mx) && (wy + 102..=wy + 132).contains(&my);
                draw_neutral_btn_themed(fb, text, pal, wx + 24, wy + 102, 76, 30, "< Prev", p_hov);
                let mw = text.measure(FontKind::SansSemiBold, 16, m_name);
                text.draw(fb, FontKind::SansSemiBold, 16, wx + (ww - mw) / 2, wy + 107, m_name, pal.ink_primary, 252);
                draw_neutral_btn_themed(fb, text, pal, wx + ww - 100, wy + 102, 76, 30, "Next >", n_hov);

                let cell_w = ((ww - 48) / 7).max(48);
                let cell_h = ((wh - 190) / 6).clamp(32, 48);
                let dows = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
                for (di, d) in dows.iter().enumerate() {
                    text.draw(fb, FontKind::SansSemiBold, 11, wx + 32 + (di as i32) * cell_w, wy + 148, d, pal.ink_tertiary, 236);
                }
                for day in 1..=days {
                    let slot = first_wd + day - 1;
                    let col = (slot % 7) as i32;
                    let row = (slot / 7) as i32;
                    let dx = wx + 24 + col * cell_w;
                    let dy = wy + 170 + row * (cell_h + 4);
                    if dy + cell_h > wy + wh - 12 {
                        break;
                    }
                    let today = self.cal_month == 11 && day == 30;
                    fill_rounded_rect(fb, dx, dy, cell_w - 8, cell_h, 8.0, if today { pal.accent } else { pal.card_bg }, if today { 250 } else { pal.card_alpha });
                    draw_rounded_border(fb, dx, dy, cell_w - 8, cell_h, 8.0, if today { pal.accent } else { pal.card_border }, pal.card_border_alpha);
                    let ds = format!("{day}");
                    text.draw(fb, FontKind::SansSemiBold, 13, dx + 12, dy + (cell_h - 14) / 2, &ds, if today { p_fg } else { pal.ink_primary }, 252);
                }
            }
            _ => {
                let left_w = 304.min((ww * 42) / 100);
                let card_h = (wh - 122).max(260);
                fill_rounded_rect(fb, wx + 24, wy + 102, left_w, card_h, 14.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, wx + 24, wy + 102, left_w, card_h, 14.0, pal.card_border, pal.card_border_alpha);
                let dial_cx = (wx + 24 + left_w / 2) as f32;
                let dial_r = (left_w as f32 * 0.34).min((card_h as f32 * 0.28).max(58.0));
                let dial_cy = (wy + 126) as f32 + dial_r;
                draw_analog_clock_face_themed(fb, dial_cx, dial_cy, dial_r, cur_h, cur_m, cur_s, pal);
                let dig = format!("{:02}:{:02}:{:02}", clock_hms.0 % 24, clock_hms.1 % 60, clock_hms.2 % 60);
                let dw = text.measure(FontKind::MonoMedium, 20, &dig);
                text.draw(fb, FontKind::MonoMedium, 20, (dial_cx as i32) - dw / 2, (dial_cy + dial_r + 22.0) as i32, &dig, pal.ink_primary, 252);
                let lc = "Local Time";
                let lw = text.measure(FontKind::SansRegular, 11, lc);
                text.draw(fb, FontKind::SansRegular, 11, (dial_cx as i32) - lw / 2, (dial_cy + dial_r + 50.0) as i32, lc, pal.ink_secondary, 232);

                // Proper signed UTC offset math from live OS clock (zero backward hour jump!)
                let local_h = (clock_hms.0 % 24) as i32;
                let zones = [
                    ("London", -3i32, "UTC+0"),
                    ("Istanbul", 0, "UTC+3"),
                    ("Tokyo", 6, "UTC+9"),
                    ("New York", -8, "UTC-5"),
                ];
                let zx = wx + 24 + left_w + 16;
                let zw_card = (ww - left_w - 64).max(160);
                let z_stride = ((card_h + 12) / 4).clamp(64, 94);
                let z_h = (z_stride - 12).max(56);
                for (zi, (city, rel_h, tz_tag)) in zones.iter().enumerate() {
                    let zy = wy + 102 + (zi as i32) * z_stride;
                    fill_rounded_rect(fb, zx, zy, zw_card, z_h, 12.0, pal.card_bg, pal.card_alpha);
                    draw_rounded_border(fb, zx, zy, zw_card, z_h, 12.0, pal.card_border, pal.card_border_alpha);
                    let raw_h = local_h + rel_h;
                    let day_lbl = if raw_h >= 24 {
                        "Tomorrow"
                    } else if raw_h < 0 {
                        "Yesterday"
                    } else {
                        "Today"
                    };
                    let zh = raw_h.rem_euclid(24);
                    let zt = format!("{zh:02}:{:02}", clock_hms.1 % 60);
                    let zw = text.measure(FontKind::MonoMedium, 22, &zt);
                    let z_clip = zx + zw_card - zw - 28;
                    text.draw_clipped(fb, FontKind::SansSemiBold, 14, zx + 18, zy + 14, z_clip, city, pal.ink_primary, 252);
                    let sub = format!("{tz_tag} · {day_lbl}");
                    text.draw_clipped(fb, FontKind::SansRegular, 11, zx + 18, zy + 40, z_clip, &sub, pal.ink_secondary, 228);
                    text.draw(fb, FontKind::MonoMedium, 22, zx + zw_card - 18 - zw, zy + (z_h - 24) / 2, &zt, pal.ink_primary, 250);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_folio_reader(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
    ) {
        let sb_w = 210;
        fill_vibrancy_glass_left_rounded(
            fb,
            blur,
            wx,
            wy,
            sb_w,
            wh,
            pal.radius,
            pal.sidebar_bg,
            pal.sidebar_alpha,
        );
        fill_rect_alpha(fb, wx + sb_w, wy + 1, 1, wh - 2, pal.divider, pal.divider_alpha);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 82, wy + 13, wx + sb_w - 10, "Preview", pal.ink_primary, 248);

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
                    "Ammqr OS 1.0 Release Notes",
                    "",
                    "This release focuses on native Tri-Mode clarity, unified apps,",
                    "and effortless everyday workflows across Day, Night, and Midnight.",
                    "",
                    "• Files, Notes, Code, Preview, Activity, and Store refreshed",
                    "• Instant Space preview opens directly in Files",
                    "• Native WineBridge v2 & Atlas CSS3/JS web rendering",
                ],
            ),
            (
                "Shortcuts.txt",
                "Plain Text · 2 KB",
                &[
                    "Keyboard Shortcuts",
                    "",
                    "Ctrl + Space     Open Pulse Search",
                    "Space            Quickly preview selected file",
                    "Alt + Shift      Switch keyboard layout",
                    "F12              Open Atlas DevTools Render Doctor",
                    "Esc              Close overlay or dialog",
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
            if by + 50 > wy + wh - 56 {
                break;
            }
            let active = bi == self.folio_book;
            let hov = (wx + 10..=wx + sb_w - 10).contains(&mx) && (by..=by + 50).contains(&my);
            if active {
                fill_rounded_rect(fb, wx + 10, by, sb_w - 20, 50, 9.0, pal.pill_active_bg, 240);
                draw_rounded_border(fb, wx + 10, by, sb_w - 20, 50, 9.0, pal.accent, if pal.is_light { 85 } else { 110 });
            } else if hov {
                fill_rounded_rect(fb, wx + 10, by, sb_w - 20, 50, 9.0, pal.card_hover, 185);
            }
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 20, by + 9, wx + sb_w - 16, title, pal.ink_primary, 252);
            text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 20, by + 28, wx + sb_w - 16, sub, pal.ink_secondary, 224);
        }

        let btn_hov = (wx + 14..=wx + sb_w - 14).contains(&mx) && (wy + wh - 48..=wy + wh - 16).contains(&my);
        draw_neutral_btn_themed(fb, text, pal, wx + 14, wy + wh - 48, sb_w - 28, 32, if self.folio_large_font { "Text: Large" } else { "Text: Default" }, btn_hov);

        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;
        let (title, sub, paras) = docs[self.folio_book.min(3)];

        fill_rect_alpha(fb, rx, wy + 41, rw, 1, pal.divider, pal.divider_alpha);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + 20, wy + 13, rx + rw - 16, title, pal.ink_primary, 252);

        fill_rounded_rect(fb, rx + 20, wy + 56, rw - 40, wh - 74, 12.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, rx + 20, wy + 56, rw - 40, wh - 74, 12.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::SansRegular, 11, rx + 42, wy + 74, rx + rw - 36, sub, pal.ink_tertiary, 232);

        let fsz = if self.folio_large_font { 15 } else { 13 };
        let step = if self.folio_large_font { 26 } else { 23 };
        let mut py = wy + 102;
        let start = self.folio_scroll.min(paras.len().saturating_sub(1));
        for (idx, line) in paras.iter().enumerate().skip(start) {
            if py + step > wy + wh - 28 {
                break;
            }
            if idx == 0 {
                text.draw_clipped(fb, FontKind::SansSemiBold, 20, rx + 42, py, rx + rw - 38, line, pal.ink_primary, 255);
                py += 32;
            } else {
                text.draw_clipped(fb, FontKind::SansRegular, fsz, rx + 42, py, rx + rw - 38, line, pal.ink_primary, 240);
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
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tick_ms: u64,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::Agenda.icon_idx(), "Reminders");

        let cols = [
            ("Today", pal.accent),
            ("Scheduled", pal.ink_secondary),
            ("Completed", pal.status_green),
        ];
        let col_w = (ww - 64) / 3;
        let col_h = (wh - 118).max(120);
        for (ci, (cname, ccol)) in cols.iter().enumerate() {
            let cx = wx + 20 + (ci as i32) * (col_w + 12);
            fill_rounded_rect(fb, cx, wy + 56, col_w, col_h, 12.0, pal.card_bg, pal.card_alpha);
            draw_rounded_border(fb, cx, wy + 56, col_w, col_h, 12.0, pal.card_border, pal.card_border_alpha);
            let col_tasks: Vec<&(String, &'static str, usize)> = self.tasks.iter().filter(|t| t.2 == ci).collect();
            let hdr = format!("{cname} ({})", col_tasks.len());
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, cx + 14, wy + 68, cx + col_w - 12, &hdr, *ccol, 250);

            let max_vis = ((col_h - 46) / 58).max(1) as usize;
            let scroll = self.agenda_scroll[ci].min(col_tasks.len().saturating_sub(max_vis));
            let mut cy = wy + 96;
            for (title, prio, _) in col_tasks.iter().skip(scroll).take(max_vis) {
                let card_x = cx + 10;
                let card_w = col_w - 20;
                let hov = (card_x..=card_x + card_w).contains(&mx) && (cy..=cy + 50).contains(&my);
                fill_rounded_rect(fb, card_x, cy, card_w, 50, 9.0, if hov { pal.card_hover } else { pal.card_elevated }, 244);
                draw_rounded_border(fb, card_x, cy, card_w, 50, 9.0, pal.card_border, pal.card_border_alpha);
                if ci == 2 {
                    fill_aa_circle(fb, (card_x + 14) as f32, (cy + 16) as f32, 5.5, pal.status_green, 245);
                    draw_icon_check(fb, (card_x + 10) as f32, (cy + 12) as f32, 0xFFFFFF, 255);
                } else {
                    draw_rounded_border(fb, card_x + 9, cy + 11, 11, 11, 5.5, pal.ink_tertiary, 210);
                }
                text.draw_clipped(fb, FontKind::SansRegular, 12, card_x + 26, cy + 9, card_x + card_w - 24, title, pal.ink_primary, 248);
                let p_col = if *prio == "High" { pal.status_red } else { pal.ink_secondary };
                text.draw_clipped(fb, FontKind::SansMedium, 10, card_x + 26, cy + 29, card_x + card_w - 24, prio, p_col, 232);
                if hov {
                    let dx = card_x + card_w - 14;
                    let dy = cy + 14;
                    draw_aa_line(fb, (dx - 3) as f32, (dy - 3) as f32, (dx + 3) as f32, (dy + 3) as f32, 0.9, pal.ink_secondary, 220);
                    draw_aa_line(fb, (dx + 3) as f32, (dy - 3) as f32, (dx - 3) as f32, (dy + 3) as f32, 0.9, pal.ink_secondary, 220);
                }
                cy += 58;
            }
        }

        // Bottom Add Reminder bar + Priority toggle pill + Add button
        let by = wy + wh - 50;
        let inp_w = (ww - 236).max(160);
        fill_rounded_rect(fb, wx + 20, by, inp_w, 34, 9.0, pal.input_bg, 246);
        draw_rounded_border(fb, wx + 20, by, inp_w, 34, 9.0, pal.card_border, pal.card_border_alpha);
        let txt = if self.new_task_input.is_empty() {
            "Add a reminder..."
        } else {
            self.new_task_input.as_str()
        };
        text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 32, by + 10, wx + 12 + inp_w, txt, if self.new_task_input.is_empty() { pal.ink_tertiary } else { pal.ink_primary }, 248);
        if (tick_ms / 500).is_multiple_of(2) {
            let tw = if self.new_task_input.is_empty() { 0 } else { text.measure(FontKind::SansRegular, 12, &self.new_task_input) };
            let cx_caret = (wx + 32 + tw + 1).min(wx + 10 + inp_w);
            fill_rect_alpha(fb, cx_caret, by + 8, 1, 18, pal.accent, 240);
        }
        let prio_x = wx + 28 + inp_w;
        let prio_hov = (prio_x..=prio_x + 76).contains(&mx) && (by..=by + 34).contains(&my);
        if self.new_task_high {
            draw_pill_btn(fb, text, prio_x, by, 76, 34, "High", pal.status_red, 0xFFFFFF, None);
        } else {
            draw_neutral_btn_themed(fb, text, pal, prio_x, by, 76, 34, "Normal", prio_hov);
        }
        draw_pill_btn(fb, text, wx + ww - 120, by, 100, 34, "Add", pal.accent, p_fg, None);
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, wh: i32) -> (Option<String>, bool) {
        match app {
            AppId::CodexNotes => {
                if (168..=202).contains(&rx) && (6..=38).contains(&ry) && self.notes.len() < 32 {
                    let n = self.notes.len() + 1;
                    self.notes.insert(0, ("Today".into(), format!("Untitled Note {n}\n")));
                    self.active_note = 0;
                    self.notes_sidebar_scroll = 0;
                    self.notes_body_scroll = 0;
                    return (None, true);
                }
                if (6..=38).contains(&ry) && !self.notes.is_empty() {
                    if (ww - 104..=ww - 76).contains(&rx) {
                        if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                            if !body.ends_with('\n') {
                                body.push('\n');
                            }
                            body.push_str("[ ] New item");
                        }
                        return (None, true);
                    }
                    if (ww - 72..=ww - 44).contains(&rx) {
                        self.notes_large_font = !self.notes_large_font;
                        return (None, false);
                    }
                    if (ww - 40..=ww - 12).contains(&rx) {
                        self.notes.remove(self.active_note);
                        if self.active_note >= self.notes.len() {
                            self.active_note = self.notes.len().saturating_sub(1);
                        }
                        self.notes_body_scroll = 0;
                        return (None, true);
                    }
                }
                if rx < 208 && ry >= 52 {
                    let vis_notes = ((wh - 64) / 62).max(1) as usize;
                    let sb_scroll = self.notes_sidebar_scroll.min(self.notes.len().saturating_sub(vis_notes));
                    let vi = ((ry - 52) / 62) as usize;
                    let idx = sb_scroll + vi;
                    if vi < vis_notes && idx < self.notes.len() {
                        self.active_note = idx;
                        self.notes_body_scroll = 0;
                    }
                    return (None, false);
                }
                // Interactive checklist toggle in note body (`[ ]` <-> `[x]`)!
                if rx >= 220 && ry >= 76 && !self.notes.is_empty() {
                    let line_h = if self.notes_large_font { 27 } else { 24 };
                    let idx = self.active_note.min(self.notes.len() - 1);
                    let mut lines: Vec<String> = self.notes[idx].1.split('\n').map(str::to_string).collect();
                    let mut cy = 76;
                    for (li, l) in lines.iter_mut().enumerate().skip(self.notes_body_scroll) {
                        let step = if li == 0 {
                            36
                        } else if l.is_empty() {
                            14
                        } else if l.starts_with("[x] ") || l.starts_with("[ ] ") {
                            line_h + 2
                        } else {
                            line_h
                        };
                        if ry >= cy && ry < cy + step {
                            if let Some(rest) = l.strip_prefix("[x] ") {
                                *l = format!("[ ] {rest}");
                                self.notes[idx].1 = lines.join("\n");
                                return (None, true);
                            } else if let Some(rest) = l.strip_prefix("[ ] ") {
                                *l = format!("[x] {rest}");
                                self.notes[idx].1 = lines.join("\n");
                                return (None, true);
                            }
                            break;
                        }
                        cy += step;
                    }
                }
            }
            AppId::LedgerCalc => {
                let tab_w = ((ww - 60) / 3).clamp(112, 176);
                if (50..=82).contains(&ry) {
                    for mi in 0..3 {
                        let tx = 20 + (mi as i32) * (tab_w + 10);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.calc_mode = mi;
                            return (None, false);
                        }
                    }
                }
                if self.calc_mode == 0 {
                    // Basic keypad (strict key rect check excluding gutters!)
                    if (190..470).contains(&ry) && (20..364).contains(&rx) {
                        let gx = (rx - 20) % 86;
                        let gy = (ry - 190) % 56;
                        if gx <= 78 && gy <= 48 {
                            let keys = [
                                "C", "(", ")", "/",
                                "7", "8", "9", "*",
                                "4", "5", "6", "-",
                                "1", "2", "3", "+",
                                "0", ".", "<-", "=",
                            ];
                            let col = ((rx - 20) / 86).clamp(0, 3) as usize;
                            let row = ((ry - 190) / 56).clamp(0, 4) as usize;
                            match keys[row * 4 + col] {
                                "C" => {
                                    self.calc_expr.clear();
                                    self.calc_val = 0;
                                    self.calc_display = "0".into();
                                    self.calc_error = None;
                                }
                                "<-" => {
                                    self.calc_expr.pop();
                                    self.calc_error = None;
                                }
                                "=" => self.eval_calc(),
                                k => {
                                    if self.calc_expr.len() < 36 {
                                        self.calc_expr.push_str(k);
                                        self.calc_error = None;
                                    }
                                }
                            }
                        }
                    } else if rx >= 376 && rx <= ww - 24 && (224..=444).contains(&ry) {
                        // Clickable History recall!
                        let hi = ((ry - 224) / 36) as usize;
                        if let Some((expr, _)) = self.calc_history.get(hi).cloned() {
                            self.calc_expr = expr;
                            self.eval_calc();
                        }
                    }
                } else if self.calc_mode == 1 && (382..=418).contains(&ry) && rx >= 20 {
                    let op_w = ((ww - 40 - 5 * 8) / 6).clamp(64, 86);
                    let stride = op_w + 8;
                    let idx = ((rx - 20) / stride) as usize;
                    let local_x = (rx - 20) % stride;
                    if idx < 6 && local_x <= op_w {
                        match idx {
                            0 => self.calc_val = self.calc_val.wrapping_shl(1),
                            1 => self.calc_val >>= 1,
                            2 => self.calc_val = self.calc_val.saturating_add(256),
                            3 => self.calc_val = self.calc_val.saturating_mul(2),
                            4 => self.calc_val = 0xFF,
                            _ => self.calc_val = 0,
                        }
                        self.calc_display = self.calc_val.to_string();
                        self.calc_expr = self.calc_val.to_string();
                        self.calc_error = None;
                    }
                } else if self.calc_mode == 2 && (190..=220).contains(&ry) {
                    for k in 0..3 {
                        let tx = 20 + (k as i32) * (tab_w + 10);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.calc_graph_fn = k;
                        }
                    }
                }
            }
            AppId::Chronos => {
                let tab_w = ((ww - 68) / 3).clamp(120, 210);
                if (52..=84).contains(&ry) {
                    for ti in 0..3 {
                        let tx = 24 + (ti as i32) * (tab_w + 10);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.chronos_tab = ti;
                            return (None, false);
                        }
                    }
                }
                if self.chronos_tab == 1 {
                    let presets = [5u32, 15, 25, 45];
                    let pw_all = 4 * 64 + 3 * 10;
                    let px0 = (ww - pw_all) / 2;
                    if (264..=292).contains(&ry) {
                        for (pi, mins) in presets.iter().enumerate() {
                            let bx = px0 + (pi as i32) * 74;
                            if (bx..=bx + 64).contains(&rx) {
                                self.pomo_running = false;
                                self.pomo_total_secs = mins * 60;
                                self.pomo_secs_left = mins * 60;
                                return (Some(format!("Timer set to {mins} min")), false);
                            }
                        }
                    }
                    let cx_mid = ww / 2;
                    if (318..=354).contains(&ry) {
                        if (cx_mid - 168..=cx_mid - 8).contains(&rx) {
                            if !self.pomo_running && self.pomo_secs_left == 0 {
                                self.pomo_secs_left = self.pomo_total_secs;
                            }
                            self.pomo_running = !self.pomo_running;
                            return (Some(if self.pomo_running { "Timer started".into() } else { "Timer paused".into() }), false);
                        } else if (cx_mid + 8..=cx_mid + 168).contains(&rx) {
                            self.pomo_running = false;
                            self.pomo_secs_left = self.pomo_total_secs;
                        }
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
                if (14..=196).contains(&rx) && (wh - 48..=wh - 16).contains(&ry) {
                    self.folio_large_font = !self.folio_large_font;
                } else if (10..=200).contains(&rx) && ry >= 54 && ry < wh - 56 {
                    let local_y = (ry - 54) % 58;
                    let bi = ((ry - 54) / 58) as usize;
                    if bi < 4 && local_y <= 50 {
                        self.folio_book = bi;
                        self.folio_scroll = 0;
                    }
                }
            }
            AppId::Agenda => {
                let by = wh - 50;
                let inp_w = (ww - 236).max(160);
                let prio_x = 28 + inp_w;
                if (by..=by + 34).contains(&ry) {
                    if (prio_x..=prio_x + 76).contains(&rx) {
                        self.new_task_high = !self.new_task_high;
                        return (None, false);
                    }
                    if (ww - 120..=ww - 20).contains(&rx) {
                        let t = self.new_task_input.trim().to_string();
                        if !t.is_empty() {
                            let prio = if self.new_task_high { "High" } else { "Normal" };
                            self.tasks.insert(0, (t, prio, 0));
                            self.agenda_scroll[0] = 0;
                            self.new_task_input.clear();
                            return (Some("Reminder added".into()), false);
                        }
                    }
                } else if (96..=wh - 66).contains(&ry) && rx >= 20 {
                    let col_w = (ww - 64) / 3;
                    let stride = col_w + 12;
                    let ci = ((rx - 20) / stride) as usize;
                    let cx = 20 + (ci as i32) * stride;
                    let local_y = (ry - 96) % 58;
                    if ci < 3 && (cx + 10..=cx + col_w - 10).contains(&rx) && local_y <= 50 {
                        let vis_row = ((ry - 96) / 58) as usize;
                        let target_idx = self.agenda_scroll[ci] + vis_row;
                        let matching: Vec<usize> = self
                            .tasks
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| t.2 == ci)
                            .map(|(i, _)| i)
                            .collect();
                        if let Some(&real_i) = matching.get(target_idx) {
                            // Top-right `×` deletes task cleanly!
                            if rx >= cx + col_w - 32 && local_y <= 24 {
                                self.tasks.remove(real_i);
                                return (Some("Reminder removed".into()), false);
                            }
                            self.tasks[real_i].2 = (self.tasks[real_i].2 + 1) % 3;
                        }
                    }
                }
            }
            _ => {}
        }
        (None, false)
    }

    pub fn on_mouse_wheel(&mut self, app: AppId, rx: i32, _ry: i32, ww: i32, _wh: i32, delta_y: i32) {
        let up = delta_y < 0;
        match app {
            AppId::CodexNotes => {
                if rx < 208 {
                    if up {
                        self.notes_sidebar_scroll = self.notes_sidebar_scroll.saturating_sub(1);
                    } else {
                        self.notes_sidebar_scroll = (self.notes_sidebar_scroll + 1).min(self.notes.len().saturating_sub(1));
                    }
                } else if up {
                    self.notes_body_scroll = self.notes_body_scroll.saturating_sub(2);
                } else {
                    self.notes_body_scroll = (self.notes_body_scroll + 2).min(80);
                }
            }
            AppId::FolioReader => {
                if up {
                    self.folio_scroll = self.folio_scroll.saturating_sub(1);
                } else {
                    self.folio_scroll = (self.folio_scroll + 1).min(12);
                }
            }
            AppId::Agenda => {
                let col_w = (ww - 64) / 3;
                let ci = ((rx - 20) / (col_w + 12)).clamp(0, 2) as usize;
                if up {
                    self.agenda_scroll[ci] = self.agenda_scroll[ci].saturating_sub(1);
                } else {
                    let cnt = self.tasks.iter().filter(|t| t.2 == ci).count();
                    self.agenda_scroll[ci] = (self.agenda_scroll[ci] + 1).min(cnt.saturating_sub(1));
                }
            }
            _ => {}
        }
    }

    pub fn on_key_char(&mut self, app: AppId, ch: u32) -> bool {
        match app {
            AppId::CodexNotes => {
                if self.notes.is_empty() && is_printable_unicode(ch) {
                    self.notes.push(("Today".into(), String::new()));
                    self.active_note = 0;
                }
                if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                    if ch == 8 {
                        body.pop();
                        return true;
                    } else if ch == 13 {
                        body.push('\n');
                        return true;
                    } else if is_printable_unicode(ch)
                        && body.chars().count() < 1600
                        && let Some(c) = char::from_u32(ch)
                    {
                        body.push(c);
                        return true;
                    }
                }
                false
            }
            AppId::LedgerCalc => {
                if ch == 13 || ch == b'=' as u32 {
                    self.eval_calc();
                } else if ch == 27 || ch == b'c' as u32 || ch == b'C' as u32 {
                    self.calc_expr.clear();
                    self.calc_val = 0;
                    self.calc_display = "0".into();
                    self.calc_error = None;
                } else if ch == 8 {
                    self.calc_expr.pop();
                    self.calc_error = None;
                } else if let Some(c) = char::from_u32(ch)
                    && matches!(c, '0'..='9' | '.' | '+' | '-' | '*' | '/' | '%' | '(' | ')' | ' ')
                    && self.calc_expr.len() < 36
                {
                    self.calc_expr.push(c);
                    self.calc_error = None;
                }
                false
            }
            AppId::Agenda => {
                if ch == 13 {
                    let t = self.new_task_input.trim().to_string();
                    if !t.is_empty() {
                        let prio = if self.new_task_high { "High" } else { "Normal" };
                        self.tasks.insert(0, (t, prio, 0));
                        self.agenda_scroll[0] = 0;
                        self.new_task_input.clear();
                    }
                } else if ch == 8 {
                    self.new_task_input.pop();
                } else if is_printable_unicode(ch)
                    && self.new_task_input.chars().count() < 56
                    && let Some(c) = char::from_u32(ch)
                {
                    self.new_task_input.push(c);
                }
                false
            }
            _ => false,
        }
    }
}
