// SPDX-License-Identifier: GPL-3.0-only

//! Productivity Applications — Native Tri-Mode (`Day` / `Night` / `Midnight`) + Full EN/TR Localization:
//! - `Notes` (`CodexNotes`): Shared `NotesLayout` toolbar hit-testing (D9), delete confirmation +
//!   one-click Undo restore (D10), interactive checklists, word count footer, full Unicode.
//! - `Calculator` (`LedgerCalc`): Delegates 100% to [`super::calc_ui::CalculatorUiState`] (sapphire
//!   acrylic body, Mono History Tape, 3-tier tactile keys, Standard/Scientific/Programmer/Graph).
//! - `Clock` (`Chronos`): Real UTC/host timezone offset math & DST via [`super::clock_math`] + real
//!   live civil date calendar (fixing F12 — zero hardcoded Istanbul or Dec 30!).
//! - `Preview` (`FolioReader`): Reads & renders REAL VFS nodes directly from `FilesEngine`
//!   (Markdown, plain text, syntax-highlighted source code, images with zoom, PDF pages — fixing F13!).
//! - `Reminders` (`Agenda`): Today / Scheduled / Completed board with priority toggle & delete.

use ammqr_core::apps_core::{SyntaxHighlighter, TokenKind};
use ammqr_core::files_engine::{FileKind, FileNode, FilesEngine, NodeId};

use crate::app_registry::{AppId, app_display_name};
use crate::gfx::{ICON_ATLAS_LEN, draw_aa_line, draw_analog_clock_face_themed, draw_icon_check, draw_rounded_border, draw_sym_checklist, draw_sym_doc, draw_sym_gallery, draw_sym_new_note, draw_sym_trash, fill_aa_circle, fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass_left_rounded};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{
    AZURE, CRIMSON, VERDIGRIS, accent_fg, draw_app_header_themed, draw_neutral_btn_themed,
    draw_pill_btn, draw_tab_pills_themed,
};

use super::calc_ui::CalculatorUiState;
use super::clock_math::{
    ZONES, days_in_month, month_name, offset_label, shift_month, weekday_mon0, weekday_short,
    zone_time,
};
use super::files_ui::draw_image_artwork;

fn is_printable_unicode(c: u32) -> bool {
    (0x20..=0x7E).contains(&c) || (c >= 0xA0 && !(0xE000..=0xF8FF).contains(&c))
}

#[inline]
fn rect_contains(r: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3
}

/// Shared single-source-of-truth geometry for `Notes` header & sidebar controls (fixes D9).
#[derive(Clone, Copy, Debug)]
pub struct NotesLayout {
    pub sb_w: i32,
    pub new_note_btn: (i32, i32, i32, i32),
    pub undo_btn: (i32, i32, i32, i32),
    pub checklist_btn: (i32, i32, i32, i32),
    pub font_btn: (i32, i32, i32, i32),
    pub trash_btn: (i32, i32, i32, i32),
    pub confirm_bar_y: i32,
    pub confirm_cancel_btn: (i32, i32, i32, i32),
    pub confirm_delete_btn: (i32, i32, i32, i32),
}

impl NotesLayout {
    pub fn compute(ww: i32) -> Self {
        let sb_w = 212;
        Self {
            sb_w,
            new_note_btn: (sb_w - 38, 7, 28, 28),
            undo_btn: (ww - 172, 7, 62, 28),
            checklist_btn: (ww - 104, 7, 28, 28),
            font_btn: (ww - 72, 7, 28, 28),
            trash_btn: (ww - 40, 7, 28, 28),
            confirm_bar_y: 46,
            confirm_cancel_btn: (ww - 166, 51, 68, 24),
            confirm_delete_btn: (ww - 92, 51, 72, 24),
        }
    }
}

pub struct ProdClickOutcome {
    pub toast: Option<String>,
    pub copy_text: Option<String>,
    pub mark_dirty: bool,
}

pub struct ProductivityState {
    // Notes
    pub notes: Vec<(String, String)>,
    pub active_note: usize,
    pub notes_large_font: bool,
    pub notes_sidebar_scroll: usize,
    pub notes_body_scroll: usize,
    pub notes_confirm_delete: Option<usize>,
    pub notes_last_deleted: Option<(usize, (String, String))>,
    pub notes_undo: Vec<(usize, String)>,
    pub notes_redo: Vec<(usize, String)>,
    pub notes_select_all: bool,

    // Flagship Sapphire-Acrylic Calculator
    pub calc: CalculatorUiState,

    // Clock (`clock_math.rs`)
    pub chronos_tab: usize, // 0=World Clock, 1=Timer, 2=Calendar
    pub pomo_total_secs: u32,
    pub pomo_secs_left: u32,
    pub pomo_running: bool,
    pub pomo_accum_ms: u32,
    pub cal_year: i32,
    pub cal_month: u32,
    pub cal_custom_nav: bool,

    // Preview (real VFS nodes from `FilesEngine`)
    pub preview_node_id: Option<NodeId>,
    pub folio_large_font: bool,
    pub folio_scroll: usize,
    pub folio_sidebar_scroll: usize,
    pub preview_pdf_page: usize,
    pub preview_img_zoom: u16,

    // Reminders
    pub tasks: Vec<(String, &'static str, usize)>,
    pub new_task_input: String,
    pub new_task_high: bool,
    pub agenda_scroll: [usize; 3],
}

impl Default for ProductivityState {
    fn default() -> Self {
        Self::new()
    }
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
                    "Weekend Checklist\n[x] Review typography scale and contrast\n[x] Organize Desktop and Downloads folders\n[ ] Plan studio lighting setup\n[ ] Back up photo archive to external drive".into(),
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
            notes_confirm_delete: None,
            notes_last_deleted: None,
            notes_undo: Vec::new(),
            notes_redo: Vec::new(),
            notes_select_all: false,

            calc: CalculatorUiState::new(),

            chronos_tab: 0,
            pomo_total_secs: 25 * 60,
            pomo_secs_left: 25 * 60,
            pomo_running: false,
            pomo_accum_ms: 0,
            cal_year: 2026,
            cal_month: 1,
            cal_custom_nav: false,

            preview_node_id: None,
            folio_large_font: false,
            folio_scroll: 0,
            folio_sidebar_scroll: 0,
            preview_pdf_page: 0,
            preview_img_zoom: 100,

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
        self.calc.tick(dt_ms);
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

    pub fn set_calc_from_pulse(&mut self, expr: &str, result_val: i64) {
        self.calc.set_from_pulse(expr, result_val);
    }

    pub fn open_preview_node(&mut self, node_id: NodeId) {
        self.preview_node_id = Some(node_id);
        self.folio_scroll = 0;
        self.preview_pdf_page = 0;
        self.preview_img_zoom = 100;
    }

    /// Used by `lib.rs` before titlebar drag so Notes header buttons share `NotesLayout` 1:1 (D9).
    pub fn is_notes_toolbar_hit(&self, rx: i32, ry: i32, ww: i32) -> bool {
        let lay = NotesLayout::compute(ww);
        if rect_contains(lay.new_note_btn, rx, ry) {
            return true;
        }
        if self.notes_last_deleted.is_some() && rect_contains(lay.undo_btn, rx, ry) {
            return true;
        }
        if !self.notes.is_empty()
            && (rect_contains(lay.checklist_btn, rx, ry)
                || rect_contains(lay.font_btn, rx, ry)
                || rect_contains(lay.trash_btn, rx, ry))
        {
            return true;
        }
        false
    }

    /// Collects real VFS files from `FilesEngine` for `Preview` (Markdown, Text, Code, PDF, Image).
    pub fn collect_previewable_nodes(files: &FilesEngine) -> Vec<NodeId> {
        let mut list: Vec<(u8, String, NodeId)> = files
            .nodes
            .values()
            .filter(|n| {
                !n.is_dir()
                    && !n.hidden
                    && n.trashed_from.is_none()
                    && n.parent_id != Some(files.trash_id)
                    && matches!(
                        n.kind,
                        FileKind::Document | FileKind::Pdf | FileKind::Image | FileKind::Code
                    )
            })
            .map(|n| {
                let rank = match n.kind {
                    FileKind::Document => 0,
                    FileKind::Pdf => 1,
                    FileKind::Image => 2,
                    FileKind::Code => 3,
                    _ => 4,
                };
                (rank, n.name.to_ascii_lowercase(), n.id)
            })
            .collect();
        list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        list.into_iter().map(|(_, _, id)| id).collect()
    }

    fn effective_calendar_ym(&self, host_date: Option<(i32, u32, u32)>) -> (i32, u32) {
        if self.cal_custom_nav {
            (self.cal_year, self.cal_month.clamp(1, 12))
        } else if let Some((y, m, _)) = host_date {
            (y, m.clamp(1, 12))
        } else {
            (self.cal_year, self.cal_month.clamp(1, 12))
        }
    }

    // =========================================================================
    // 1. NOTES (`CodexNotes`) — SHARED LAYOUT (D9) + CONFIRM/UNDO DELETE (D10)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw_codex_notes(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        clock_hms: (u64, u64, u64),
        locale: usize,
    ) {
        let tr = locale == 1;
        let lay = NotesLayout::compute(ww);
        let sb_w = lay.sb_w;
        let rmx = mx - wx;
        let rmy = my - wy;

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
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            13,
            wx + 82,
            wy + 14,
            wx + sb_w - 42,
            app_display_name(AppId::CodexNotes, tr),
            pal.ink_primary,
            250,
        );

        // New Note button (shared `lay.new_note_btn`)
        let nn = lay.new_note_btn;
        let nn_hov = rect_contains(nn, rmx, rmy);
        fill_rounded_rect(
            fb,
            wx + nn.0,
            wy + nn.1,
            nn.2,
            nn.3,
            7.0,
            if nn_hov { pal.card_hover } else { pal.pill_bg },
            if nn_hov { 235 } else { 155 },
        );
        if nn_hov {
            draw_rounded_border(fb, wx + nn.0, wy + nn.1, nn.2, nn.3, 7.0, pal.card_border, pal.card_border_alpha);
        }
        draw_sym_new_note(
            fb,
            (wx + nn.0 + nn.2 / 2) as f32,
            (wy + nn.1 + nn.3 / 2) as f32,
            if nn_hov { pal.accent } else { pal.ink_primary },
            245,
        );

        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;
        fill_rect_alpha(fb, rx, wy + 41, rw, 1, pal.divider, pal.divider_alpha);

        // Optional `[Undo / Geri Al]` pill after note deletion (D10)
        if self.notes_last_deleted.is_some() {
            let ub = lay.undo_btn;
            let u_hov = rect_contains(ub, rmx, rmy);
            draw_neutral_btn_themed(
                fb,
                text,
                pal,
                wx + ub.0,
                wy + ub.1,
                ub.2,
                ub.3,
                if tr { "Geri Al" } else { "Undo" },
                u_hov,
            );
        }

        if self.notes.is_empty() {
            let empty_msg = if tr {
                "Not yok — yukarıdan Yeni Not oluşturun"
            } else {
                "No Notes — click New Note above"
            };
            let ew = text.measure(FontKind::SansRegular, 14, empty_msg);
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                14,
                rx + ((rw - ew) / 2).max(16),
                wy + wh / 2 - 8,
                rx + rw - 16,
                empty_msg,
                pal.ink_tertiary,
                235,
            );
            return;
        }

        // Sidebar Note Cards
        let vis_notes = ((wh - 64) / 64).max(1) as usize;
        let sb_scroll = self.notes_sidebar_scroll.min(self.notes.len().saturating_sub(vis_notes));
        for (vi, (date_lbl, body)) in self.notes.iter().skip(sb_scroll).take(vis_notes).enumerate() {
            let i = sb_scroll + vi;
            let ny = wy + 52 + (vi as i32) * 64;
            let active = i == self.active_note;
            let hov = (wx + 10..=wx + sb_w - 10).contains(&mx) && (ny..=ny + 58).contains(&my);
            if active {
                fill_rounded_rect(fb, wx + 10, ny, sb_w - 20, 58, 10.0, pal.pill_active_bg, 245);
                draw_rounded_border(
                    fb,
                    wx + 10,
                    ny,
                    sb_w - 20,
                    58,
                    10.0,
                    pal.accent,
                    if pal.is_light { 110 } else { 135 },
                );
                fill_rounded_rect(fb, wx + 13, ny + 10, 3, 38, 1.5, pal.accent, 252);
            } else if hov {
                fill_rounded_rect(fb, wx + 10, ny, sb_w - 20, 58, 10.0, pal.card_hover, 195);
            } else if vi > 0 && i.saturating_sub(1) != self.active_note {
                fill_rect_alpha(fb, wx + 22, ny - 3, sb_w - 44, 1, pal.divider, pal.divider_alpha / 2);
            }
            let mut lines_it = body.lines();
            let untitled = if tr { "Başlıksız Not" } else { "Untitled Note" };
            let first_line = lines_it.next().unwrap_or(untitled).trim();
            let title = if first_line.is_empty() { untitled } else { first_line };
            let preview = lines_it
                .find(|l| !l.trim().is_empty())
                .map(|l| {
                    l.trim()
                        .trim_start_matches("[x] ")
                        .trim_start_matches("[ ] ")
                        .trim_start_matches("- ")
                })
                .unwrap_or(if tr { "Ek metin yok" } else { "No additional text" });
            let loc_date = Self::localize_day_tag(date_lbl, tr);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                13,
                wx + 22,
                ny + 10,
                wx + sb_w - 18,
                title,
                pal.ink_primary,
                252,
            );
            let mut sub = format!("{loc_date} · {preview}");
            let max_sub_w = sb_w - 44;
            if text.measure(FontKind::SansRegular, 11, &sub) > max_sub_w {
                while !sub.is_empty() && text.measure(FontKind::SansRegular, 11, &format!("{sub}…")) > max_sub_w {
                    sub.pop();
                }
                sub.push('…');
            }
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                11,
                wx + 22,
                ny + 32,
                wx + sb_w - 18,
                &sub,
                pal.ink_secondary,
                228,
            );
        }

        // Top-right 3 monochrome toolbar icons via shared `NotesLayout`
        let cb = lay.checklist_btn;
        let fb_btn = lay.font_btn;
        let tb = lay.trash_btn;
        let chk_hov = rect_contains(cb, rmx, rmy);
        let aa_hov = rect_contains(fb_btn, rmx, rmy);
        let tr_hov = rect_contains(tb, rmx, rmy);
        let confirm_armed = self.notes_confirm_delete == Some(self.active_note);

        if chk_hov {
            fill_rounded_rect(fb, wx + cb.0, wy + cb.1, cb.2, cb.3, 7.0, pal.card_hover, 220);
        }
        if aa_hov || self.notes_large_font {
            fill_rounded_rect(
                fb,
                wx + fb_btn.0,
                wy + fb_btn.1,
                fb_btn.2,
                fb_btn.3,
                7.0,
                if self.notes_large_font { pal.pill_active_bg } else { pal.card_hover },
                225,
            );
        }
        if tr_hov || confirm_armed {
            fill_rounded_rect(
                fb,
                wx + tb.0,
                wy + tb.1,
                tb.2,
                tb.3,
                7.0,
                if confirm_armed {
                    if pal.is_light { 0xFEE2E2 } else { 0x3B1824 }
                } else {
                    pal.card_hover
                },
                235,
            );
        }
        draw_sym_checklist(
            fb,
            (wx + cb.0 + 14) as f32,
            (wy + cb.1 + 14) as f32,
            if chk_hov { pal.ink_primary } else { pal.ink_secondary },
            242,
        );
        let aa_w = text.measure(FontKind::SansSemiBold, 13, "Aa");
        text.draw(
            fb,
            FontKind::SansSemiBold,
            13,
            wx + fb_btn.0 + (28 - aa_w) / 2,
            wy + fb_btn.1 + 7,
            "Aa",
            if self.notes_large_font {
                pal.accent
            } else if aa_hov {
                pal.ink_primary
            } else {
                pal.ink_secondary
            },
            250,
        );
        draw_sym_trash(
            fb,
            (wx + tb.0 + 14) as f32,
            (wy + tb.1 + 14) as f32,
            if tr_hov || confirm_armed { pal.status_red } else { pal.ink_secondary },
            245,
        );

        // Inline Delete Confirmation Banner when Trash is armed (fixes D10)
        let mut body_top_y = wy + 76;
        let active_idx = self.active_note.min(self.notes.len() - 1);
        let (date_lbl, body) = &self.notes[active_idx];

        if confirm_armed {
            let by = wy + lay.confirm_bar_y;
            fill_rounded_rect(
                fb,
                rx + 18,
                by,
                rw - 36,
                34,
                9.0,
                if pal.is_light { 0xFEF2F2 } else { 0x29151E },
                245,
            );
            draw_rounded_border(fb, rx + 18, by, rw - 36, 34, 9.0, pal.status_red, 145);
            let prompt = if tr {
                "Bu not silinsin mi?"
            } else {
                "Delete this note?"
            };
            text.draw_clipped(
                fb,
                FontKind::SansMedium,
                12,
                rx + 32,
                by + 10,
                wx + lay.confirm_cancel_btn.0 - 8,
                prompt,
                pal.ink_primary,
                250,
            );
            let c_rect = lay.confirm_cancel_btn;
            let d_rect = lay.confirm_delete_btn;
            let c_hov = rect_contains(c_rect, rmx, rmy);
            draw_neutral_btn_themed(
                fb,
                text,
                pal,
                wx + c_rect.0,
                wy + c_rect.1,
                c_rect.2,
                c_rect.3,
                if tr { "İptal" } else { "Cancel" },
                c_hov,
            );
            draw_pill_btn(
                fb,
                text,
                wx + d_rect.0,
                wy + d_rect.1,
                d_rect.2,
                d_rect.3,
                if tr { "Sil" } else { "Delete" },
                pal.status_red,
                0xFFFFFF,
                None,
            );
            body_top_y = wy + 92;
        } else {
            let stamp = format!(
                "{}, {:02}:{:02}",
                Self::localize_day_tag(date_lbl, tr),
                clock_hms.0 % 24,
                clock_hms.1 % 60
            );
            let st_w = text.measure(FontKind::SansRegular, 11, &stamp);
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                11,
                rx + ((rw - st_w) / 2).max(16),
                wy + 48,
                rx + rw - 16,
                &stamp,
                pal.ink_tertiary,
                228,
            );
        }

        let pad_x = 36;
        let content_x = rx + pad_x;
        let content_max_x = rx + rw - pad_x;
        let max_w = (content_max_x - content_x).max(120);
        let body_sz = if self.notes_large_font { 16 } else { 14 };
        let line_h = if self.notes_large_font { 27 } else { 24 };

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
        let mut cy = body_top_y;
        let max_y = wy + wh - 34;
        let mut last_line_end_x = content_x;
        let mut last_line_y = cy;

        for row in vrows.iter().skip(start_row) {
            if cy + line_h > max_y {
                break;
            }
            match row {
                NoteRow::Heading(s) => {
                    let heading = if s.is_empty() {
                        if tr { "Başlıksız" } else { "Untitled" }
                    } else {
                        s.as_str()
                    };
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
                    let row_hov = (content_x - 6..=content_max_x).contains(&mx) && (cy - 2..=cy + line_h).contains(&my);
                    if row_hov {
                        fill_rounded_rect(fb, content_x - 6, cy - 2, max_w + 12, line_h, 6.0, pal.card_hover, 140);
                    }
                    fill_aa_circle(fb, (content_x + 7) as f32, (cy + 9) as f32, 6.5, pal.accent, 248);
                    draw_icon_check(fb, (content_x + 3) as f32, (cy + 5) as f32, pal.ink_on_accent, 255);
                    text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 22, cy + 1, content_max_x, rest, pal.ink_tertiary, 232);
                    last_line_end_x = content_x + 22 + text.measure(FontKind::SansRegular, body_sz, rest);
                    last_line_y = cy + 1;
                    cy += line_h + 2;
                }
                NoteRow::CheckTodo(rest) => {
                    let row_hov = (content_x - 6..=content_max_x).contains(&mx) && (cy - 2..=cy + line_h).contains(&my);
                    if row_hov {
                        fill_rounded_rect(fb, content_x - 6, cy - 2, max_w + 12, line_h, 6.0, pal.card_hover, 140);
                    }
                    draw_rounded_border(fb, content_x + 1, cy + 2, 13, 13, 6.5, if row_hov { pal.accent } else { pal.ink_secondary }, 225);
                    text.draw_clipped(fb, FontKind::SansRegular, body_sz, content_x + 22, cy + 1, content_max_x, rest, pal.ink_primary, 248);
                    last_line_end_x = content_x + 22 + text.measure(FontKind::SansRegular, body_sz, rest);
                    last_line_y = cy + 1;
                    cy += line_h + 2;
                }
                NoteRow::Bullet(rest) => {
                    fill_aa_circle(fb, (content_x + 5) as f32, (cy + 9) as f32, 2.3, pal.accent, 225);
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

        // Subtle Sequoia Status Footer (`word count · Auto-saved`)
        let words = body.split_whitespace().count();
        let footer = if tr {
            format!("{words} kelime  ·  Otomatik kaydedildi")
        } else {
            format!("{words} words  ·  Auto-saved")
        };
        fill_rect_alpha(fb, rx + 20, wy + wh - 26, rw - 40, 1, pal.divider, pal.divider_alpha / 2);
        text.draw_clipped(
            fb,
            FontKind::SansRegular,
            10,
            content_x,
            wy + wh - 19,
            content_max_x,
            &footer,
            pal.ink_tertiary,
            215,
        );
    }

    fn localize_day_tag(tag: &str, tr: bool) -> &str {
        if !tr {
            return tag;
        }
        match tag {
            "Today" => "Bugün",
            "Yesterday" => "Dün",
            "Monday" => "Pazartesi",
            other => other,
        }
    }

    // =========================================================================
    // 2. CALCULATOR (`LedgerCalc`) — DELEGATES TO `calc_ui.rs`
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw_ledger_calc(
        &self,
        fb: &mut [u8],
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
        locale: usize,
    ) {
        self.calc
            .draw(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my, locale);
    }

    // =========================================================================
    // 3. CLOCK (`Chronos`) — REAL `clock_math.rs` TIMEZONES & LIVE CALENDAR (F12)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw_chronos(
        &self,
        fb: &mut [u8],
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
        host_date: Option<(i32, u32, u32)>,
        host_utc_offset_min: i32,
        locale: usize,
    ) {
        let tr = locale == 1;
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(
            fb,
            text,
            atlas,
            atlas_ready,
            pal,
            wx,
            wy,
            ww,
            AppId::Chronos.icon_idx(),
            app_display_name(AppId::Chronos, tr),
        );
        let tab_w = ((ww - 68) / 3).clamp(120, 210);
        let tabs: [&str; 3] = if tr {
            ["Dünya Saati", "Sayaç", "Takvim"]
        } else {
            ["World Clock", "Timer", "Calendar"]
        };
        draw_tab_pills_themed(fb, text, pal, wx + 24, wy + 54, tab_w, 10, &tabs, Some(self.chronos_tab), mx, my);

        let cur_s = clock_hms.2 as f32;
        let cur_m = (clock_hms.1 as f32) + cur_s / 60.0;
        let cur_h = (clock_hms.0 as f32) + cur_m / 60.0;

        match self.chronos_tab {
            1 => {
                let mm = self.pomo_secs_left / 60;
                let ss = self.pomo_secs_left % 60;
                fill_rounded_rect(fb, wx + 24, wy + 102, ww - 48, 302, 14.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, wx + 24, wy + 102, ww - 48, 302, 14.0, pal.card_border, pal.card_border_alpha);
                let title = match (self.pomo_running, tr) {
                    (true, false) => "Focus Timer Running",
                    (true, true) => "Odak Sayacı Çalışıyor",
                    (false, false) => "Focus Timer",
                    (false, true) => "Odak Sayacı",
                };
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
                if pct > 0 {
                    fill_rounded_rect(fb, bar_x, wy + 236, ((bar_w * pct) / 100).max(6), 8, 4.0, pal.accent, 250);
                }

                let presets = if tr {
                    [(5u32, "5dk"), (15, "15dk"), (25, "25dk"), (45, "45dk")]
                } else {
                    [(5u32, "5m"), (15, "15m"), (25, "25m"), (45, "45m")]
                };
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

                let cx_mid = wx + ww / 2;
                let start_x = cx_mid - 168;
                let reset_x = cx_mid + 8;
                let start_lbl = match (self.pomo_running, tr) {
                    (true, false) => "Pause",
                    (true, true) => "Duraklat",
                    (false, false) => "Start",
                    (false, true) => "Başlat",
                };
                draw_pill_btn(fb, text, start_x, wy + 318, 160, 36, start_lbl, pal.accent, p_fg, None);
                let r_hov = (reset_x..=reset_x + 160).contains(&mx) && (wy + 318..=wy + 354).contains(&my);
                draw_neutral_btn_themed(fb, text, pal, reset_x, wy + 318, 160, 36, if tr { "Sıfırla" } else { "Reset" }, r_hov);
            }
            2 => {
                // Real proleptic Gregorian calendar via `clock_math` (fixing F12!)
                let (cal_y, cal_m) = self.effective_calendar_ym(host_date);
                let days = days_in_month(cal_y, cal_m);
                let first_wd = weekday_mon0(cal_y, cal_m, 1);
                let hdr = format!("{} {cal_y}", month_name(cal_m, tr));

                let p_hov = (wx + 24..=wx + 100).contains(&mx) && (wy + 102..=wy + 132).contains(&my);
                let t_hov = (wx + 108..=wx + 180).contains(&mx) && (wy + 102..=wy + 132).contains(&my);
                let n_hov = (wx + ww - 100..=wx + ww - 24).contains(&mx) && (wy + 102..=wy + 132).contains(&my);
                draw_neutral_btn_themed(fb, text, pal, wx + 24, wy + 102, 76, 30, if tr { "< Önceki" } else { "< Prev" }, p_hov);
                if host_date.is_some() {
                    draw_neutral_btn_themed(fb, text, pal, wx + 108, wy + 102, 72, 30, if tr { "Bugün" } else { "Today" }, t_hov);
                }
                let mw = text.measure(FontKind::SansSemiBold, 16, &hdr);
                text.draw(fb, FontKind::SansSemiBold, 16, wx + (ww - mw) / 2, wy + 107, &hdr, pal.ink_primary, 252);
                draw_neutral_btn_themed(fb, text, pal, wx + ww - 100, wy + 102, 76, 30, if tr { "Sonraki >" } else { "Next >" }, n_hov);

                let cell_w = ((ww - 48) / 7).max(48);
                let cell_h = ((wh - 190) / 6).clamp(32, 48);
                for di in 0..7 {
                    text.draw(
                        fb,
                        FontKind::SansSemiBold,
                        11,
                        wx + 32 + (di as i32) * cell_w,
                        wy + 148,
                        weekday_short(di, tr),
                        pal.ink_tertiary,
                        236,
                    );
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
                    // True civil date highlight ONLY when `host_date` matches `(cal_y, cal_m, day)`!
                    let is_today = host_date == Some((cal_y, cal_m, day));
                    let hov = !is_today && (dx..=dx + cell_w - 8).contains(&mx) && (dy..=dy + cell_h).contains(&my);
                    fill_rounded_rect(
                        fb,
                        dx,
                        dy,
                        cell_w - 8,
                        cell_h,
                        8.0,
                        if is_today {
                            pal.accent
                        } else if hov {
                            pal.card_hover
                        } else {
                            pal.card_bg
                        },
                        if is_today { 250 } else { pal.card_alpha },
                    );
                    draw_rounded_border(
                        fb,
                        dx,
                        dy,
                        cell_w - 8,
                        cell_h,
                        8.0,
                        if is_today { pal.accent } else { pal.card_border },
                        pal.card_border_alpha,
                    );
                    let ds = format!("{day}");
                    text.draw(
                        fb,
                        FontKind::SansSemiBold,
                        13,
                        dx + 12,
                        dy + (cell_h - 14) / 2,
                        &ds,
                        if is_today { p_fg } else { pal.ink_primary },
                        252,
                    );
                }
            }
            _ => {
                // Real DST-aware World Clock via `clock_math::zone_time` (fixing F12!)
                let left_w = 292.min((ww * 40) / 100);
                let card_h = (wh - 122).max(260);
                fill_rounded_rect(fb, wx + 24, wy + 102, left_w, card_h, 14.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, wx + 24, wy + 102, left_w, card_h, 14.0, pal.card_border, pal.card_border_alpha);
                let dial_cx = (wx + 24 + left_w / 2) as f32;
                let dial_r = (left_w as f32 * 0.34).min((card_h as f32 * 0.27).max(56.0));
                let dial_cy = (wy + 126) as f32 + dial_r;
                draw_analog_clock_face_themed(fb, dial_cx, dial_cy, dial_r, cur_h, cur_m, cur_s, pal);
                let dig = format!("{:02}:{:02}:{:02}", clock_hms.0 % 24, clock_hms.1 % 60, clock_hms.2 % 60);
                let dw = text.measure(FontKind::MonoMedium, 20, &dig);
                text.draw(fb, FontKind::MonoMedium, 20, (dial_cx as i32) - dw / 2, (dial_cy + dial_r + 20.0) as i32, &dig, pal.ink_primary, 252);

                let local_off = offset_label(host_utc_offset_min);
                let lc = if tr {
                    format!("Yerel Saat · {local_off}")
                } else {
                    format!("Local Time · {local_off}")
                };
                let lw = text.measure(FontKind::SansMedium, 11, &lc);
                text.draw(fb, FontKind::SansMedium, 11, (dial_cx as i32) - lw / 2, (dial_cy + dial_r + 48.0) as i32, &lc, pal.ink_secondary, 236);
                if let Some((hy, hm, hd)) = host_date {
                    let date_s = format!("{hd} {} {hy}", month_name(hm, tr));
                    let dsw = text.measure(FontKind::SansRegular, 11, &date_s);
                    text.draw(fb, FontKind::SansRegular, 11, (dial_cx as i32) - dsw / 2, (dial_cy + dial_r + 68.0) as i32, &date_s, pal.ink_tertiary, 224);
                }

                // Show 5 world cities: London, Istanbul, New York, Dubai, Tokyo (`ZONES[1..6]`)
                let world_zones = &ZONES[1..6];
                let zx = wx + 24 + left_w + 16;
                let zw_card = (ww - left_w - 64).max(160);
                let z_stride = ((card_h + 10) / 5).clamp(54, 78);
                let z_h = (z_stride - 10).max(48);
                let local_hm = ((clock_hms.0 % 24) as u32, (clock_hms.1 % 60) as u32);

                for (zi, zone) in world_zones.iter().enumerate() {
                    let zy = wy + 102 + (zi as i32) * z_stride;
                    let hov = (zx..=zx + zw_card).contains(&mx) && (zy..=zy + z_h).contains(&my);
                    fill_rounded_rect(
                        fb,
                        zx,
                        zy,
                        zw_card,
                        z_h,
                        11.0,
                        if hov { pal.card_hover } else { pal.card_bg },
                        pal.card_alpha,
                    );
                    draw_rounded_border(fb, zx, zy, zw_card, z_h, 11.0, pal.card_border, pal.card_border_alpha);

                    let zt = zone_time(host_date, local_hm, host_utc_offset_min, zone);
                    let day_lbl = match (zt.day_delta, tr) {
                        (1.., false) => "Tomorrow",
                        (1.., true) => "Yarın",
                        (..=-1, false) => "Yesterday",
                        (..=-1, true) => "Dün",
                        (0, false) => "Today",
                        (0, true) => "Bugün",
                    };
                    let tz_tag = offset_label(zt.offset_min);
                    let time_str = format!("{:02}:{:02}", zt.hour, zt.min);
                    let zw = text.measure(FontKind::MonoMedium, 21, &time_str);
                    let z_clip = zx + zw_card - zw - 26;
                    let city = if tr { zone.name_tr } else { zone.name_en };
                    text.draw_clipped(fb, FontKind::SansSemiBold, 13, zx + 16, zy + 8, z_clip, city, pal.ink_primary, 252);
                    let sub = format!("{tz_tag} · {day_lbl}");
                    text.draw_clipped(fb, FontKind::SansRegular, 11, zx + 16, zy + 28, z_clip, &sub, pal.ink_secondary, 228);
                    text.draw(fb, FontKind::MonoMedium, 21, zx + zw_card - 16 - zw, zy + (z_h - 22) / 2, &time_str, pal.ink_primary, 252);
                }
            }
        }
    }

    // =========================================================================
    // 4. PREVIEW (`FolioReader`) — REAL VFS NODES FROM `FilesEngine` (F13)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw_folio_reader(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        files: &FilesEngine,
        locale: usize,
    ) {
        let tr = locale == 1;
        let sb_w = 224;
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
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            13,
            wx + 82,
            wy + 14,
            wx + sb_w - 12,
            app_display_name(AppId::FolioReader, tr),
            pal.ink_primary,
            250,
        );

        let node_ids = Self::collect_previewable_nodes(files);
        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;
        fill_rect_alpha(fb, rx, wy + 41, rw, 1, pal.divider, pal.divider_alpha);

        if node_ids.is_empty() {
            let msg = if tr {
                "Önizlenecek VFS belgesi bulunamadı"
            } else {
                "No previewable files in VFS"
            };
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, rx + (rw - mw) / 2, wy + wh / 2 - 8, msg, pal.ink_tertiary, 235);
            return;
        }

        let active_nid = self
            .preview_node_id
            .filter(|id| node_ids.contains(id))
            .unwrap_or(node_ids[0]);

        // Sidebar real VFS document list
        let max_sb_rows = ((wh - 112) / 54).max(1) as usize;
        let sb_sc = self.folio_sidebar_scroll.min(node_ids.len().saturating_sub(max_sb_rows));
        for (vi, &nid) in node_ids.iter().skip(sb_sc).take(max_sb_rows).enumerate() {
            let Some(node) = files.nodes.get(&nid) else {
                continue;
            };
            let by = wy + 50 + (vi as i32) * 54;
            let active = nid == active_nid;
            let hov = (wx + 10..=wx + sb_w - 10).contains(&mx) && (by..=by + 48).contains(&my);
            if active {
                fill_rounded_rect(fb, wx + 10, by, sb_w - 20, 48, 9.0, pal.pill_active_bg, 244);
                draw_rounded_border(fb, wx + 10, by, sb_w - 20, 48, 9.0, pal.accent, if pal.is_light { 105 } else { 130 });
                fill_rounded_rect(fb, wx + 13, by + 9, 3, 30, 1.5, pal.accent, 252);
            } else if hov {
                fill_rounded_rect(fb, wx + 10, by, sb_w - 20, 48, 9.0, pal.card_hover, 190);
            }

            let ic_col = match node.kind {
                FileKind::Pdf => CRIMSON,
                FileKind::Image => pal.accent,
                FileKind::Code => VERDIGRIS,
                _ => pal.ink_secondary,
            };
            if node.kind == FileKind::Image {
                draw_sym_gallery(fb, wx + 20, by + 16, ic_col, 240);
            } else {
                draw_sym_doc(fb, (wx + 26) as f32, (by + 24) as f32, ic_col, 240);
            }

            let kind_lbl = Self::kind_label_i18n(node.kind, tr);
            let sub = format!("{kind_lbl} · {}", node.format_size());
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 40, by + 8, wx + sb_w - 16, &node.name, pal.ink_primary, 252);
            text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 40, by + 27, wx + sb_w - 16, &sub, pal.ink_secondary, 226);
        }

        // Bottom sidebar font size toggle
        let btn_hov = (wx + 14..=wx + sb_w - 14).contains(&mx) && (wy + wh - 46..=wy + wh - 14).contains(&my);
        let font_btn_lbl = match (self.folio_large_font, tr) {
            (true, false) => "Text Size: Large",
            (true, true) => "Metin Boyutu: Büyük",
            (false, false) => "Text Size: Default",
            (false, true) => "Metin Boyutu: Varsayılan",
        };
        draw_neutral_btn_themed(fb, text, pal, wx + 14, wy + wh - 46, sb_w - 28, 30, font_btn_lbl, btn_hov);

        // Right Stage: Live VFS Node Content
        let Some(node) = files.nodes.get(&active_nid) else {
            return;
        };
        let vfs_path = files.unix_path(active_nid);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + 20, wy + 13, rx + rw - 210, &node.name, pal.ink_primary, 252);
        let path_w = text.measure(FontKind::MonoRegular, 10, &vfs_path);
        text.draw_clipped(
            fb,
            FontKind::MonoRegular,
            10,
            (rx + rw - 18 - path_w).max(rx + 220),
            wy + 16,
            rx + rw - 16,
            &vfs_path,
            pal.ink_tertiary,
            225,
        );

        let sx = rx + 18;
        let sy = wy + 54;
        let sw = rw - 36;
        let sh = wh - 70;
        fill_rounded_rect(fb, sx, sy, sw, sh, 12.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, sx, sy, sw, sh, 12.0, pal.card_border, pal.card_border_alpha);

        let meta_hdr = format!(
            "{}  ·  {}  ·  {}",
            Self::kind_label_i18n(node.kind, tr),
            node.format_size(),
            node.modified_label
        );
        text.draw_clipped(fb, FontKind::SansRegular, 11, sx + 22, sy + 14, sx + sw - 22, &meta_hdr, pal.ink_tertiary, 232);
        fill_rect_alpha(fb, sx + 18, sy + 36, sw - 36, 1, pal.divider, pal.divider_alpha);

        match node.kind {
            FileKind::Image => self.draw_preview_image_stage(fb, text, pal, node, sx, sy, sw, sh, mx, my, tr),
            FileKind::Pdf => self.draw_preview_pdf_stage(fb, text, pal, node, sx, sy, sw, sh, mx, my, tr),
            FileKind::Code => self.draw_preview_code_stage(fb, text, pal, node, sx, sy, sw, sh),
            _ => self.draw_preview_markdown_stage(fb, text, pal, node, sx, sy, sw, sh),
        }
    }

    fn kind_label_i18n(k: FileKind, tr: bool) -> &'static str {
        if !tr {
            return k.label();
        }
        match k {
            FileKind::Folder => "Klasör",
            FileKind::App => "Uygulama",
            FileKind::Image => "Görsel",
            FileKind::Document => "Belge",
            FileKind::Code => "Kaynak Kod",
            FileKind::Pdf => "PDF Belgesi",
            FileKind::Audio => "Ses",
            FileKind::Font => "Yazı Tipi",
            FileKind::Archive => "Arşiv",
            FileKind::DiskImage => "Disk Kalıbı",
            FileKind::Binary => "Çalıştırılabilir",
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_preview_image_stage(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        node: &FileNode,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        mx: i32,
        my: i32,
        tr: bool,
    ) {
        let zoom = self.preview_img_zoom.clamp(50, 150) as i32;
        let max_iw = (sw - 48).max(160);
        let max_ih = (sh - 96).max(120);
        let iw = ((340 * zoom) / 100).clamp(140, max_iw);
        let ih = ((226 * zoom) / 100).clamp(96, max_ih);
        let ix = sx + (sw - iw) / 2;
        let iy = sy + 44 + (max_ih - ih) / 2;
        draw_image_artwork(fb, &node.name, node.image_accent, node.image_rotation_deg, ix, iy, iw, ih, 10.0);

        let ctl_y = sy + sh - 38;
        let m_x = sx + sw / 2 - 86;
        let p_x = sx + sw / 2 + 50;
        let m_hov = (m_x..=m_x + 36).contains(&mx) && (ctl_y..=ctl_y + 26).contains(&my);
        let p_hov = (p_x..=p_x + 36).contains(&mx) && (ctl_y..=ctl_y + 26).contains(&my);
        draw_neutral_btn_themed(fb, text, pal, m_x, ctl_y, 36, 26, "-", m_hov);
        let z_lbl = if tr {
            format!("Yakınlaştırma %{zoom}")
        } else {
            format!("Zoom {zoom}%")
        };
        let zw = text.measure(FontKind::SansMedium, 11, &z_lbl);
        text.draw(fb, FontKind::SansMedium, 11, sx + (sw - zw) / 2, ctl_y + 6, &z_lbl, pal.ink_secondary, 240);
        draw_neutral_btn_themed(fb, text, pal, p_x, ctl_y, 36, 26, "+", p_hov);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_preview_pdf_stage(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        node: &FileNode,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        mx: i32,
        my: i32,
        tr: bool,
    ) {
        let total_pages = node.pdf_pages.len().max(1);
        let page_i = self.preview_pdf_page.min(total_pages - 1);
        let raw_text = if let Some(p) = node.pdf_pages.get(page_i) {
            p.clone()
        } else {
            node.content_text()
        };

        self.draw_wrapped_prose(fb, text, pal, &raw_text, sx + 24, sy + 48, sw - 48, sy + sh - 46);

        let ctl_y = sy + sh - 38;
        let pv_x = sx + sw / 2 - 124;
        let nx_x = sx + sw / 2 + 52;
        let pv_hov = (pv_x..=pv_x + 72).contains(&mx) && (ctl_y..=ctl_y + 26).contains(&my);
        let nx_hov = (nx_x..=nx_x + 72).contains(&mx) && (ctl_y..=ctl_y + 26).contains(&my);
        draw_neutral_btn_themed(fb, text, pal, pv_x, ctl_y, 72, 26, if tr { "< Önceki" } else { "< Prev" }, pv_hov);
        let pl = if tr {
            format!("Sayfa {} / {total_pages}", page_i + 1)
        } else {
            format!("Page {} / {total_pages}", page_i + 1)
        };
        let plw = text.measure(FontKind::SansMedium, 11, &pl);
        text.draw(fb, FontKind::SansMedium, 11, sx + (sw - plw) / 2, ctl_y + 6, &pl, pal.ink_secondary, 242);
        draw_neutral_btn_themed(fb, text, pal, nx_x, ctl_y, 72, 26, if tr { "Sonraki >" } else { "Next >" }, nx_hov);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_preview_code_stage(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        node: &FileNode,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
    ) {
        let src = node.content_text();
        let lines: Vec<&str> = src.lines().collect();
        let fsz = if self.folio_large_font { 13 } else { 12 };
        let step = if self.folio_large_font { 22 } else { 20 };
        let kw_c = if pal.is_light { 0x7C3AED } else { pal.accent_hi };
        let ty_c = if pal.is_light { 0x0369A1 } else { AZURE };
        let st_c = if pal.is_light { 0x047857 } else { VERDIGRIS };
        let nu_c = if pal.is_light { 0xB91C1C } else { CRIMSON };

        let start = self.folio_scroll.min(lines.len().saturating_sub(1));
        let mut py = sy + 48;
        for (li, &line) in lines.iter().enumerate().skip(start) {
            if py + step > sy + sh - 12 {
                break;
            }
            let lno = format!("{:>3}", li + 1);
            text.draw(fb, FontKind::MonoRegular, 10, sx + 18, py + 2, &lno, pal.ink_tertiary, 190);
            let mut tx = sx + 52;
            for (tok, kind) in SyntaxHighlighter::tokenize_line(line) {
                let col = match kind {
                    TokenKind::Keyword => kw_c,
                    TokenKind::TypeName => ty_c,
                    TokenKind::StringLit => st_c,
                    TokenKind::Number => nu_c,
                    TokenKind::Comment => pal.ink_tertiary,
                    _ => pal.ink_primary,
                };
                text.draw_clipped(fb, FontKind::MonoRegular, fsz, tx, py, sx + sw - 18, &tok, col, 248);
                tx += text.measure(FontKind::MonoRegular, fsz, &tok);
                if tx >= sx + sw - 18 {
                    break;
                }
            }
            py += step;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_preview_markdown_stage(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        node: &FileNode,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
    ) {
        let txt = node.content_text();
        self.draw_wrapped_prose(fb, text, pal, &txt, sx + 24, sy + 48, sw - 48, sy + sh - 16);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_wrapped_prose(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        raw: &str,
        x0: i32,
        y_start: i32,
        max_w: i32,
        max_y: i32,
    ) {
        let fsz = if self.folio_large_font { 15 } else { 13 };
        let step = if self.folio_large_font { 25 } else { 22 };
        enum ProseRow {
            H1(String),
            H2(String),
            Bullet(String),
            Blank,
            Line(String),
        }
        let mut rows: Vec<ProseRow> = Vec::new();
        for (idx, line) in raw.lines().enumerate() {
            let trimmed = line.trim_end();
            if trimmed.is_empty() {
                rows.push(ProseRow::Blank);
                continue;
            }
            if let Some(h1) = trimmed.strip_prefix("# ") {
                rows.push(ProseRow::H1(h1.to_string()));
                continue;
            }
            if let Some(h2) = trimmed.strip_prefix("## ") {
                rows.push(ProseRow::H2(h2.to_string()));
                continue;
            }
            if idx == 0 && !trimmed.starts_with('-') && !trimmed.starts_with('•') && trimmed.len() < 64 {
                rows.push(ProseRow::H1(trimmed.to_string()));
                continue;
            }
            if let Some(b) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("• ")) {
                rows.push(ProseRow::Bullet(b.to_string()));
                continue;
            }
            let mut buf = String::new();
            for word in trimmed.split_whitespace() {
                let cand = if buf.is_empty() { word.to_string() } else { format!("{buf} {word}") };
                if text.measure(FontKind::SansRegular, fsz, &cand) > max_w.max(120) && !buf.is_empty() {
                    rows.push(ProseRow::Line(buf));
                    buf = word.to_string();
                } else {
                    buf = cand;
                }
            }
            if !buf.is_empty() {
                rows.push(ProseRow::Line(buf));
            }
        }

        let start = self.folio_scroll.min(rows.len().saturating_sub(1));
        let mut py = y_start;
        for row in rows.iter().skip(start) {
            if py + step > max_y {
                break;
            }
            match row {
                ProseRow::H1(s) => {
                    text.draw_clipped(fb, FontKind::SansSemiBold, 20, x0, py, x0 + max_w, s, pal.ink_primary, 255);
                    py += 32;
                }
                ProseRow::H2(s) => {
                    text.draw_clipped(fb, FontKind::SansSemiBold, 15, x0, py + 2, x0 + max_w, s, pal.ink_primary, 252);
                    py += 26;
                }
                ProseRow::Bullet(s) => {
                    fill_aa_circle(fb, (x0 + 5) as f32, (py + 8) as f32, 2.4, pal.accent, 235);
                    text.draw_clipped(fb, FontKind::SansRegular, fsz, x0 + 16, py, x0 + max_w, s, pal.ink_primary, 244);
                    py += step;
                }
                ProseRow::Blank => {
                    py += 11;
                }
                ProseRow::Line(s) => {
                    text.draw_clipped(fb, FontKind::SansRegular, fsz, x0, py, x0 + max_w, s, pal.ink_primary, 242);
                    py += step;
                }
            }
        }
    }

    // =========================================================================
    // 5. REMINDERS (`Agenda`) — POLISHED KANBAN + TR LOCALIZATION
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw_agenda(
        &self,
        fb: &mut [u8],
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
        locale: usize,
    ) {
        let tr = locale == 1;
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(
            fb,
            text,
            atlas,
            atlas_ready,
            pal,
            wx,
            wy,
            ww,
            AppId::Agenda.icon_idx(),
            app_display_name(AppId::Agenda, tr),
        );

        let cols = if tr {
            [
                ("Bugün", pal.accent),
                ("Planlanmış", pal.ink_secondary),
                ("Tamamlanan", pal.status_green),
            ]
        } else {
            [
                ("Today", pal.accent),
                ("Scheduled", pal.ink_secondary),
                ("Completed", pal.status_green),
            ]
        };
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
                let p_lbl = match (*prio, tr) {
                    ("High", true) => "Yüksek",
                    ("Normal", true) => "Normal",
                    (other, _) => other,
                };
                text.draw_clipped(fb, FontKind::SansMedium, 10, card_x + 26, cy + 29, card_x + card_w - 24, p_lbl, p_col, 232);
                if hov {
                    let dx = card_x + card_w - 14;
                    let dy = cy + 14;
                    draw_aa_line(fb, (dx - 3) as f32, (dy - 3) as f32, (dx + 3) as f32, (dy + 3) as f32, 0.9, pal.ink_secondary, 220);
                    draw_aa_line(fb, (dx + 3) as f32, (dy - 3) as f32, (dx - 3) as f32, (dy + 3) as f32, 0.9, pal.ink_secondary, 220);
                }
                cy += 58;
            }
        }

        let by = wy + wh - 50;
        let inp_w = (ww - 236).max(160);
        fill_rounded_rect(fb, wx + 20, by, inp_w, 34, 9.0, pal.input_bg, 246);
        draw_rounded_border(fb, wx + 20, by, inp_w, 34, 9.0, pal.card_border, pal.card_border_alpha);
        let placeholder = if tr { "Anımsatıcı ekle..." } else { "Add a reminder..." };
        let txt = if self.new_task_input.is_empty() {
            placeholder
        } else {
            self.new_task_input.as_str()
        };
        text.draw_clipped(
            fb,
            FontKind::SansRegular,
            12,
            wx + 32,
            by + 10,
            wx + 12 + inp_w,
            txt,
            if self.new_task_input.is_empty() { pal.ink_tertiary } else { pal.ink_primary },
            248,
        );
        if (tick_ms / 500).is_multiple_of(2) {
            let tw = if self.new_task_input.is_empty() {
                0
            } else {
                text.measure(FontKind::SansRegular, 12, &self.new_task_input)
            };
            let cx_caret = (wx + 32 + tw + 1).min(wx + 10 + inp_w);
            fill_rect_alpha(fb, cx_caret, by + 8, 1, 18, pal.accent, 240);
        }
        let prio_x = wx + 28 + inp_w;
        let prio_hov = (prio_x..=prio_x + 76).contains(&mx) && (by..=by + 34).contains(&my);
        if self.new_task_high {
            draw_pill_btn(fb, text, prio_x, by, 76, 34, if tr { "Yüksek" } else { "High" }, pal.status_red, 0xFFFFFF, None);
        } else {
            draw_neutral_btn_themed(fb, text, pal, prio_x, by, 76, 34, "Normal", prio_hov);
        }
        draw_pill_btn(fb, text, wx + ww - 120, by, 100, 34, if tr { "Ekle" } else { "Add" }, pal.accent, p_fg, None);
    }

    // =========================================================================
    // INTERACTION ROUTING
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_down(
        &mut self,
        app: AppId,
        rx: i32,
        ry: i32,
        ww: i32,
        wh: i32,
        files: &FilesEngine,
        host_date: Option<(i32, u32, u32)>,
        locale: usize,
    ) -> ProdClickOutcome {
        let tr = locale == 1;
        let mut out = ProdClickOutcome {
            toast: None,
            copy_text: None,
            mark_dirty: false,
        };

        match app {
            AppId::CodexNotes => {
                let lay = NotesLayout::compute(ww);
                // 1. New Note button
                if rect_contains(lay.new_note_btn, rx, ry) && self.notes.len() < 32 {
                    let n = self.notes.len() + 1;
                    let title = if tr {
                        format!("Başlıksız Not {n}\n")
                    } else {
                        format!("Untitled Note {n}\n")
                    };
                    self.notes.insert(0, ("Today".into(), title));
                    self.active_note = 0;
                    self.notes_sidebar_scroll = 0;
                    self.notes_body_scroll = 0;
                    self.notes_confirm_delete = None;
                    out.mark_dirty = true;
                    return out;
                }
                // 2. Undo restore button (D10)
                if self.notes_last_deleted.is_some() && rect_contains(lay.undo_btn, rx, ry) {
                    if let Some((idx, note)) = self.notes_last_deleted.take() {
                        let ins = idx.min(self.notes.len());
                        self.notes.insert(ins, note);
                        self.active_note = ins;
                        self.notes_confirm_delete = None;
                        out.mark_dirty = true;
                        out.toast = Some(if tr {
                            "Not geri yüklendi".into()
                        } else {
                            "Note restored".into()
                        });
                    }
                    return out;
                }
                // 3. Inline delete confirmation banner buttons (D10)
                if self.notes_confirm_delete == Some(self.active_note) && !self.notes.is_empty() {
                    if rect_contains(lay.confirm_cancel_btn, rx, ry) {
                        self.notes_confirm_delete = None;
                        return out;
                    }
                    if rect_contains(lay.confirm_delete_btn, rx, ry) {
                        self.execute_delete_active_note(tr, &mut out);
                        return out;
                    }
                }
                // 4. Right toolbar buttons via shared `NotesLayout` (D9)
                if !self.notes.is_empty() {
                    if rect_contains(lay.checklist_btn, rx, ry) {
                        if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                            if !body.ends_with('\n') {
                                body.push('\n');
                            }
                            body.push_str(if tr { "[ ] Yeni öğe" } else { "[ ] New item" });
                        }
                        out.mark_dirty = true;
                        return out;
                    }
                    if rect_contains(lay.font_btn, rx, ry) {
                        self.notes_large_font = !self.notes_large_font;
                        return out;
                    }
                    if rect_contains(lay.trash_btn, rx, ry) {
                        if self.notes_confirm_delete == Some(self.active_note) {
                            self.execute_delete_active_note(tr, &mut out);
                        } else {
                            self.notes_confirm_delete = Some(self.active_note);
                        }
                        return out;
                    }
                }
                // 5. Sidebar note selection
                if rx < lay.sb_w && ry >= 52 {
                    let vis_notes = ((wh - 64) / 64).max(1) as usize;
                    let sb_scroll = self.notes_sidebar_scroll.min(self.notes.len().saturating_sub(vis_notes));
                    let vi = ((ry - 52) / 64) as usize;
                    let idx = sb_scroll + vi;
                    if vi < vis_notes && idx < self.notes.len() {
                        self.active_note = idx;
                        self.notes_body_scroll = 0;
                        self.notes_confirm_delete = None;
                    }
                    return out;
                }
                // 6. Interactive checklist toggle in note body
                let body_top = if self.notes_confirm_delete == Some(self.active_note) { 92 } else { 76 };
                if rx >= lay.sb_w + 12 && ry >= body_top && !self.notes.is_empty() {
                    let line_h = if self.notes_large_font { 27 } else { 24 };
                    let idx = self.active_note.min(self.notes.len() - 1);
                    let mut lines: Vec<String> = self.notes[idx].1.split('\n').map(str::to_string).collect();
                    let mut cy = body_top;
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
                                out.mark_dirty = true;
                                return out;
                            } else if let Some(rest) = l.strip_prefix("[ ] ") {
                                *l = format!("[x] {rest}");
                                self.notes[idx].1 = lines.join("\n");
                                out.mark_dirty = true;
                                return out;
                            }
                            break;
                        }
                        cy += step;
                    }
                }
            }
            AppId::LedgerCalc => {
                let c_out = self.calc.on_mouse_down(rx, ry, ww, wh, locale);
                out.toast = c_out.toast;
                out.copy_text = c_out.copy_text;
            }
            AppId::Chronos => {
                let tab_w = ((ww - 68) / 3).clamp(120, 210);
                if (52..=84).contains(&ry) {
                    for ti in 0..3 {
                        let tx = 24 + (ti as i32) * (tab_w + 10);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.chronos_tab = ti;
                            return out;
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
                                out.toast = Some(if tr {
                                    format!("Sayaç {mins} dakikaya ayarlandı")
                                } else {
                                    format!("Timer set to {mins} min")
                                });
                                return out;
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
                            out.toast = Some(match (self.pomo_running, tr) {
                                (true, false) => "Timer started".into(),
                                (true, true) => "Sayaç başlatıldı".into(),
                                (false, false) => "Timer paused".into(),
                                (false, true) => "Sayaç duraklatıldı".into(),
                            });
                            return out;
                        } else if (cx_mid + 8..=cx_mid + 168).contains(&rx) {
                            self.pomo_running = false;
                            self.pomo_secs_left = self.pomo_total_secs;
                        }
                    }
                } else if self.chronos_tab == 2 && (100..=134).contains(&ry) {
                    let (cur_y, cur_m) = self.effective_calendar_ym(host_date);
                    if (24..=100).contains(&rx) {
                        let (ny, nm) = shift_month(cur_y, cur_m, -1);
                        self.cal_year = ny;
                        self.cal_month = nm;
                        self.cal_custom_nav = true;
                    } else if host_date.is_some() && (108..=180).contains(&rx) {
                        self.cal_custom_nav = false;
                    } else if (ww - 100..=ww - 24).contains(&rx) {
                        let (ny, nm) = shift_month(cur_y, cur_m, 1);
                        self.cal_year = ny;
                        self.cal_month = nm;
                        self.cal_custom_nav = true;
                    }
                }
            }
            AppId::FolioReader => {
                let sb_w = 224;
                if (14..=sb_w - 14).contains(&rx) && (wh - 46..=wh - 14).contains(&ry) {
                    self.folio_large_font = !self.folio_large_font;
                    return out;
                }
                let node_ids = Self::collect_previewable_nodes(files);
                if rx < sb_w && ry >= 50 && ry < wh - 54 {
                    let max_sb_rows = ((wh - 112) / 54).max(1) as usize;
                    let sb_sc = self.folio_sidebar_scroll.min(node_ids.len().saturating_sub(max_sb_rows));
                    let local_y = (ry - 50) % 54;
                    let vi = ((ry - 50) / 54) as usize;
                    if vi < max_sb_rows && local_y <= 48
                        && let Some(&nid) = node_ids.get(sb_sc + vi)
                    {
                        self.open_preview_node(nid);
                    }
                    return out;
                }
                // Stage bottom controls (Image zoom or PDF page controls)
                let active_nid = self
                    .preview_node_id
                    .filter(|id| node_ids.contains(id))
                    .or_else(|| node_ids.first().copied());
                if let Some(nid) = active_nid
                    && let Some(node) = files.nodes.get(&nid)
                {
                    let sx = sb_w + 19;
                    let sy = 54;
                    let sw = (ww - sb_w - 2) - 36;
                    let sh = wh - 70;
                    let ctl_y = sy + sh - 38;
                    if (ctl_y..=ctl_y + 28).contains(&ry) {
                        match node.kind {
                            FileKind::Image => {
                                let m_x = sx + sw / 2 - 86;
                                let p_x = sx + sw / 2 + 50;
                                if (m_x..=m_x + 36).contains(&rx) {
                                    self.preview_img_zoom = self.preview_img_zoom.saturating_sub(25).max(50);
                                } else if (p_x..=p_x + 36).contains(&rx) {
                                    self.preview_img_zoom = (self.preview_img_zoom + 25).min(150);
                                }
                            }
                            FileKind::Pdf => {
                                let total = node.pdf_pages.len().max(1);
                                let pv_x = sx + sw / 2 - 124;
                                let nx_x = sx + sw / 2 + 52;
                                if (pv_x..=pv_x + 72).contains(&rx) {
                                    self.preview_pdf_page = self.preview_pdf_page.saturating_sub(1);
                                } else if (nx_x..=nx_x + 72).contains(&rx) {
                                    self.preview_pdf_page = (self.preview_pdf_page + 1).min(total - 1);
                                }
                            }
                            _ => {}
                        }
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
                        return out;
                    }
                    if (ww - 120..=ww - 20).contains(&rx) {
                        let t = self.new_task_input.trim().to_string();
                        if !t.is_empty() {
                            let prio = if self.new_task_high { "High" } else { "Normal" };
                            self.tasks.insert(0, (t, prio, 0));
                            self.agenda_scroll[0] = 0;
                            self.new_task_input.clear();
                            out.toast = Some(if tr {
                                "Anımsatıcı eklendi".into()
                            } else {
                                "Reminder added".into()
                            });
                            return out;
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
                            if rx >= cx + col_w - 32 && local_y <= 24 {
                                self.tasks.remove(real_i);
                                out.toast = Some(if tr {
                                    "Anımsatıcı silindi".into()
                                } else {
                                    "Reminder removed".into()
                                });
                                return out;
                            }
                            self.tasks[real_i].2 = (self.tasks[real_i].2 + 1) % 3;
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    fn execute_delete_active_note(&mut self, tr: bool, out: &mut ProdClickOutcome) {
        if self.notes.is_empty() {
            return;
        }
        let idx = self.active_note.min(self.notes.len() - 1);
        let removed = self.notes.remove(idx);
        self.notes_last_deleted = Some((idx, removed));
        self.notes_confirm_delete = None;
        if self.active_note >= self.notes.len() {
            self.active_note = self.notes.len().saturating_sub(1);
        }
        self.notes_body_scroll = 0;
        out.mark_dirty = true;
        out.toast = Some(if tr {
            "Not silindi · Kurtarmak için Geri Al'a tıklayın".into()
        } else {
            "Note deleted · Click Undo to restore".into()
        });
    }

    pub fn on_mouse_move(&mut self, app: AppId, rx: i32, ry: i32) {
        if app == AppId::LedgerCalc {
            self.calc.on_mouse_move(rx, ry);
        }
    }

    pub fn on_mouse_up(&mut self) {
        self.calc.on_mouse_up();
    }

    pub fn on_mouse_wheel(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, wh: i32, delta_y: i32) {
        let up = delta_y < 0;
        match app {
            AppId::CodexNotes => {
                let lay = NotesLayout::compute(ww);
                if rx < lay.sb_w {
                    if up {
                        self.notes_sidebar_scroll = self.notes_sidebar_scroll.saturating_sub(1);
                    } else {
                        self.notes_sidebar_scroll = (self.notes_sidebar_scroll + 1).min(self.notes.len().saturating_sub(1));
                    }
                } else if up {
                    self.notes_body_scroll = self.notes_body_scroll.saturating_sub(2);
                } else {
                    self.notes_body_scroll = (self.notes_body_scroll + 2).min(120);
                }
            }
            AppId::LedgerCalc => {
                self.calc.on_mouse_wheel(rx, ry, ww, wh, delta_y);
            }
            AppId::FolioReader => {
                if rx < 224 {
                    if up {
                        self.folio_sidebar_scroll = self.folio_sidebar_scroll.saturating_sub(1);
                    } else {
                        self.folio_sidebar_scroll = (self.folio_sidebar_scroll + 1).min(48);
                    }
                } else if up {
                    self.folio_scroll = self.folio_scroll.saturating_sub(2);
                } else {
                    self.folio_scroll = (self.folio_scroll + 2).min(240);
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

    fn push_notes_undo(&mut self) {
        if let Some((_, body)) = self.notes.get(self.active_note) {
            if self.notes_undo.len() >= 48 {
                self.notes_undo.remove(0);
            }
            self.notes_undo.push((self.active_note, body.clone()));
            self.notes_redo.clear();
        }
    }

    pub fn paste_into_notes(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if self.notes.is_empty() {
            self.notes.push(("Today".into(), String::new()));
            self.active_note = 0;
        }
        self.push_notes_undo();
        if let Some((_, body)) = self.notes.get_mut(self.active_note) {
            if self.notes_select_all {
                body.clear();
                self.notes_select_all = false;
            }
            let room = 65536usize.saturating_sub(body.len());
            let mut take_b = 0usize;
            for (bi, c) in text.char_indices() {
                if bi + c.len_utf8() > room {
                    break;
                }
                take_b = bi + c.len_utf8();
            }
            body.push_str(&text[..take_b]);
            return true;
        }
        false
    }

    pub fn cut_from_notes(&mut self) -> String {
        if self.notes.is_empty() {
            return String::new();
        }
        self.push_notes_undo();
        let Some((_, body)) = self.notes.get_mut(self.active_note) else {
            return String::new();
        };
        if self.notes_select_all {
            self.notes_select_all = false;
            return std::mem::take(body);
        }
        // Cut last line when no range selected
        if let Some(pos) = body.rfind('\n') {
            let cut = body[pos..].to_string();
            body.truncate(pos);
            cut
        } else {
            std::mem::take(body)
        }
    }

    pub fn on_key_char(&mut self, app: AppId, ch: u32, locale: usize) -> bool {
        match app {
            AppId::CodexNotes => {
                if ch == 27 && self.notes_confirm_delete.is_some() {
                    self.notes_confirm_delete = None;
                    return false;
                }
                if ch == 0xE03A {
                    self.notes_select_all = true;
                    return true;
                }
                if ch == 0xE017 {
                    if let Some((idx, prev)) = self.notes_undo.pop()
                        && let Some((_, body)) = self.notes.get_mut(idx)
                    {
                        self.notes_redo.push((idx, body.clone()));
                        *body = prev;
                        self.active_note = idx;
                        self.notes_select_all = false;
                        return true;
                    }
                    return false;
                }
                if ch == 0xE018 {
                    if let Some((idx, next)) = self.notes_redo.pop()
                        && let Some((_, body)) = self.notes.get_mut(idx)
                    {
                        self.notes_undo.push((idx, body.clone()));
                        *body = next;
                        self.active_note = idx;
                        self.notes_select_all = false;
                        return true;
                    }
                    return false;
                }
                if self.notes.is_empty() && is_printable_unicode(ch) {
                    self.notes.push(("Today".into(), String::new()));
                    self.active_note = 0;
                }
                if self.notes.get(self.active_note).is_some() {
                    if ch == 8 || ch == 0xE01C {
                        self.push_notes_undo();
                        if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                            if self.notes_select_all {
                                body.clear();
                                self.notes_select_all = false;
                            } else {
                                body.pop();
                            }
                        }
                        return true;
                    } else if ch == 13 {
                        self.push_notes_undo();
                        if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                            if self.notes_select_all {
                                body.clear();
                                self.notes_select_all = false;
                            }
                            body.push('\n');
                        }
                        return true;
                    } else if ch == 9 {
                        self.push_notes_undo();
                        if let Some((_, body)) = self.notes.get_mut(self.active_note)
                            && body.len() < 65536
                        {
                            body.push_str("    ");
                        }
                        return true;
                    } else if (ch == 0xE020 || is_printable_unicode(ch))
                        && let Some(c) = if ch == 0xE020 { Some(' ') } else { char::from_u32(ch) }
                    {
                        self.push_notes_undo();
                        if let Some((_, body)) = self.notes.get_mut(self.active_note) {
                            if self.notes_select_all {
                                body.clear();
                                self.notes_select_all = false;
                            }
                            if body.len() < 65536 {
                                body.push(c);
                            }
                        }
                        return true;
                    }
                }
                false
            }
            AppId::LedgerCalc => self.calc.on_key_char(ch, locale),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::calc_engine::WordSize;
    use crate::apps::calc_ui::CalcMode;

    #[test]
    fn calc_ui_zero_seeded_history_and_keyboard_thousands_flow() {
        let mut p = ProductivityState::new();
        assert!(
            p.calc.history.is_empty(),
            "Calculator must boot with ZERO fake seeded history!"
        );
        assert_eq!(p.calc.result_canon, "0");

        for ch in "1024*64".chars() {
            assert!(p.on_key_char(AppId::LedgerCalc, ch as u32, 0));
        }
        assert!(p.on_key_char(AppId::LedgerCalc, 13, 0)); // Enter
        assert_eq!(p.calc.result_canon, "65536");
        assert_eq!(p.calc.copyable_result(false), "65,536");
        assert_eq!(p.calc.copyable_result(true), "65.536");
        assert_eq!(p.calc.history.len(), 1);
        assert_eq!(p.calc.history[0].pretty_expr, "1,024 × 64");

        // Esc clears active expression without wiping committed history tape
        assert!(p.on_key_char(AppId::LedgerCalc, 27, 0));
        assert_eq!(p.calc.result_canon, "0");
        assert_eq!(p.calc.history.len(), 1);
    }

    #[test]
    fn calc_ui_programmer_64bit_matrix_click_and_hex_c() {
        let mut p = ProductivityState::new();
        let files = FilesEngine::new_seeded();
        p.calc.mode = CalcMode::Programmer;
        p.calc.prog_word = WordSize::Byte;

        // Click bit 0 and bit 7 directly in the 64-bit clickable binary matrix
        let ww = 568;
        let wh = 504;
        let (b0x, b0y) = CalculatorUiState::bit_matrix_cell_center(ww, 0);
        let (b7x, b7y) = CalculatorUiState::bit_matrix_cell_center(ww, 7);
        let _ = p.on_mouse_down(AppId::LedgerCalc, b0x, b0y, ww, wh, &files, None, 0);
        assert_eq!(p.calc.prog_val, 0x01);
        let _ = p.on_mouse_down(AppId::LedgerCalc, b7x, b7y, ww, wh, &files, None, 0);
        assert_eq!(p.calc.prog_val, 0x81);
        // Click bit 0 again to toggle 1 -> 0
        let _ = p.on_mouse_down(AppId::LedgerCalc, b0x, b0y, ww, wh, &files, None, 0);
        assert_eq!(p.calc.prog_val, 0x80);
        // Bit 8 is outside BYTE width, so clicking bit 8 leaves 0x80 untouched
        let (b8x, b8y) = CalculatorUiState::bit_matrix_cell_center(ww, 8);
        let _ = p.on_mouse_down(AppId::LedgerCalc, b8x, b8y, ww, wh, &files, None, 0);
        assert_eq!(p.calc.prog_val, 0x80);

        // Typing hex 'C' in base 16 types 0xC (12), never clears!
        p.calc.prog_word = WordSize::Qword;
        p.calc.prog_base = 16;
        p.calc.prog_expr.clear();
        p.calc.prog_val = 0;
        p.calc.prog_just_eval = false;
        assert!(p.on_key_char(AppId::LedgerCalc, 'C' as u32, 0));
        assert_eq!(p.calc.prog_val, 0x0C);
    }

    #[test]
    fn notes_shared_layout_and_delete_confirm_undo_flow() {
        let mut p = ProductivityState::new();
        let files = FilesEngine::new_seeded();
        let ww = 808;
        let wh = 508;
        let lay = NotesLayout::compute(ww);

        let init_count = p.notes.len();
        let first_body = p.notes[0].1.clone();

        // D9: shared NotesLayout hit-testing matches toolbar buttons 1:1
        assert!(p.is_notes_toolbar_hit(lay.new_note_btn.0 + 4, lay.new_note_btn.1 + 4, ww));
        assert!(p.is_notes_toolbar_hit(lay.checklist_btn.0 + 4, lay.checklist_btn.1 + 4, ww));
        assert!(p.is_notes_toolbar_hit(lay.font_btn.0 + 4, lay.font_btn.1 + 4, ww));
        assert!(p.is_notes_toolbar_hit(lay.trash_btn.0 + 4, lay.trash_btn.1 + 4, ww));

        // D10 step 1: clicking Trash once opens inline confirmation without deleting
        let _ = p.on_mouse_down(
            AppId::CodexNotes,
            lay.trash_btn.0 + 6,
            lay.trash_btn.1 + 6,
            ww,
            wh,
            &files,
            None,
            0,
        );
        assert_eq!(p.notes.len(), init_count);
        assert_eq!(p.notes_confirm_delete, Some(0));

        // D10 step 2: clicking Confirm Delete deletes and records undo buffer
        let del_out = p.on_mouse_down(
            AppId::CodexNotes,
            lay.confirm_delete_btn.0 + 10,
            lay.confirm_delete_btn.1 + 8,
            ww,
            wh,
            &files,
            None,
            1,
        );
        assert_eq!(p.notes.len(), init_count - 1);
        assert!(p.notes_last_deleted.is_some());
        assert!(del_out.toast.unwrap_or_default().contains("Geri Al"));

        // D10 step 3: Undo button is now hit-testable in toolbar and restores the exact note
        assert!(p.is_notes_toolbar_hit(lay.undo_btn.0 + 8, lay.undo_btn.1 + 8, ww));
        let undo_out = p.on_mouse_down(
            AppId::CodexNotes,
            lay.undo_btn.0 + 8,
            lay.undo_btn.1 + 8,
            ww,
            wh,
            &files,
            None,
            0,
        );
        assert_eq!(p.notes.len(), init_count);
        assert_eq!(p.notes[0].1, first_body);
        assert_eq!(undo_out.toast.as_deref(), Some("Note restored"));
    }

    #[test]
    fn preview_discovers_real_vfs_nodes_and_live_created_files() {
        let mut files = FilesEngine::new_seeded();
        let before = ProductivityState::collect_previewable_nodes(&files);
        assert!(
            before.len() >= 5,
            "Preview must discover real seeded VFS documents, code, images & PDFs"
        );

        let new_id = files.create_document(
            files.documents_id,
            "AuditProof.md",
            b"# Real VFS Markdown\nRendered directly from FilesEngine!",
        );
        let after = ProductivityState::collect_previewable_nodes(&files);
        assert_eq!(after.len(), before.len() + 1);
        assert!(after.contains(&new_id));
    }
}
