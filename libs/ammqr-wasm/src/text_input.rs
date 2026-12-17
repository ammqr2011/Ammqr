// SPDX-License-Identifier: GPL-3.0-only
#![allow(dead_code)]

//! Shared OS-wide `TextInputState` widget & Turkish-aware Unicode/Keyboard helpers:
//! - Full UTF-8 safe mid-string cursor, mouse click/drag/double-click selection, `Shift+Arrow`/`Home`/`End`,
//!   `Ctrl+Left/Right` word jump, `Ctrl+Backspace`/`Ctrl+Delete`, `Ctrl+A` (Select All),
//!   selection-aware `Ctrl+C` (Copy), real `Ctrl+X` (Cut), cursor-aware `Ctrl+V` (Paste),
//!   and 128-step Undo (`Ctrl+Z`) / Redo (`Ctrl+Y` / `Ctrl+Shift+Z`).
//! - Blinking caret (`530 ms` cycle) and automatic horizontal scrolling inside single-line inputs.
//! - True Turkish case-folding (`İ <-> i`, `I <-> ı`, `Ş/ş`, `Ğ/ğ`, `Ö/ö`, `Ü/ü`, `Ç/ç`).

use crate::gfx::fill_rect_alpha;
use crate::text::{FontKind, TextEngine};

/// Modifier bitmask shared with `TryLive.tsx` (`wasm_key_down_ex` / `wasm_mouse_down_ex`).
pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_CTRL: u32 = 1 << 1;
pub const MOD_ALT: u32 = 1 << 2;
pub const MOD_META: u32 = 1 << 3;

/// True Turkish-aware Unicode lowercasing (`İ -> i`, `I -> ı`, `Ş -> ş`, `Ğ -> ğ`, `Ö -> ö`, `Ü -> ü`, `Ç -> ç`).
pub fn tr_lowercase(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'İ' => out.push('i'),
            'I' => out.push('ı'),
            'Ş' => out.push('ş'),
            'Ğ' => out.push('ğ'),
            'Ö' => out.push('ö'),
            'Ü' => out.push('ü'),
            'Ç' => out.push('ç'),
            other => {
                for lc in other.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

/// Case-insensitive substring search honoring both English (`i`/`I`) and Turkish (`İ`/`i`, `I`/`ı`, `ş/ğ/ö/ü/ç`).
pub fn tr_contains_ci(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let h_tr = tr_lowercase(haystack);
    let n_tr = tr_lowercase(needle);
    if h_tr.contains(&n_tr) {
        return true;
    }
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

#[inline]
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn clamp_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn prev_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_char_boundary(s, idx);
    if i == 0 {
        return 0;
    }
    i -= 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(s: &str, idx: usize) -> usize {
    let i = clamp_char_boundary(s, idx);
    if i >= s.len() {
        return s.len();
    }
    let ch = s[i..].chars().next().unwrap();
    i + ch.len_utf8()
}

fn prev_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_char_boundary(s, idx);
    while i > 0 {
        let p = prev_char_boundary(s, i);
        let c = s[p..i].chars().next().unwrap();
        if !c.is_whitespace() {
            break;
        }
        i = p;
    }
    if i == 0 {
        return 0;
    }
    let first_p = prev_char_boundary(s, i);
    let first_is_word = is_word_char(s[first_p..i].chars().next().unwrap());
    i = first_p;
    while i > 0 {
        let p = prev_char_boundary(s, i);
        let c = s[p..i].chars().next().unwrap();
        if is_word_char(c) != first_is_word || c.is_whitespace() {
            break;
        }
        i = p;
    }
    i
}

fn next_word_boundary(s: &str, idx: usize) -> usize {
    let mut i = clamp_char_boundary(s, idx);
    let len = s.len();
    while i < len {
        let ch = s[i..].chars().next().unwrap();
        if !ch.is_whitespace() {
            break;
        }
        i += ch.len_utf8();
    }
    if i >= len {
        return len;
    }
    let first_is_word = is_word_char(s[i..].chars().next().unwrap());
    while i < len {
        let ch = s[i..].chars().next().unwrap();
        if is_word_char(ch) != first_is_word || ch.is_whitespace() {
            break;
        }
        i += ch.len_utf8();
    }
    i
}

#[derive(Clone, Debug)]
pub struct TextInputState {
    pub buf: String,
    pub cursor: usize,
    pub anchor: usize,
    pub scroll_x: i32,
    pub max_len: usize,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
}

impl Default for TextInputState {
    fn default() -> Self {
        Self::new(65_536)
    }
}

impl TextInputState {
    pub fn new(max_len: usize) -> Self {
        Self {
            buf: String::new(),
            cursor: 0,
            anchor: 0,
            scroll_x: 0,
            max_len: max_len.max(64),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn with_text(text: impl Into<String>, max_len: usize) -> Self {
        let buf = text.into();
        let len = buf.len();
        Self {
            buf,
            cursor: len,
            anchor: len,
            scroll_x: 0,
            max_len: max_len.max(64),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.buf = text.into();
        self.cursor = self.buf.len();
        self.anchor = self.cursor;
        self.scroll_x = 0;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    #[inline]
    pub fn has_selection(&self) -> bool {
        self.cursor != self.anchor
    }

    #[inline]
    pub fn selection_range(&self) -> (usize, usize) {
        let a = clamp_char_boundary(&self.buf, self.anchor);
        let b = clamp_char_boundary(&self.buf, self.cursor);
        if a <= b { (a, b) } else { (b, a) }
    }

    pub fn selected_text(&self) -> Option<&str> {
        let (s, e) = self.selection_range();
        if s < e { Some(&self.buf[s..e]) } else { None }
    }

    fn push_undo(&mut self) {
        if self.undo_stack.last().is_some_and(|(t, _)| t == &self.buf) {
            return;
        }
        if self.undo_stack.len() >= 128 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push((self.buf.clone(), self.cursor));
        self.redo_stack.clear();
    }

    fn delete_selection_inner(&mut self) -> bool {
        let (s, e) = self.selection_range();
        if s < e {
            self.buf.replace_range(s..e, "");
            self.cursor = s;
            self.anchor = s;
            true
        } else {
            false
        }
    }

    pub fn insert_char(&mut self, c: char) {
        if c == '\r' || c == '\0' {
            return;
        }
        self.push_undo();
        self.delete_selection_inner();
        if self.buf.len() + c.len_utf8() <= self.max_len {
            let pos = clamp_char_boundary(&self.buf, self.cursor);
            self.buf.insert(pos, c);
            self.cursor = pos + c.len_utf8();
            self.anchor = self.cursor;
        }
    }

    pub fn insert_str(&mut self, text: &str, single_line: bool) {
        if text.is_empty() {
            return;
        }
        self.push_undo();
        self.delete_selection_inner();
        let clean: String = if single_line {
            text.chars()
                .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
                .filter(|&c| !c.is_control())
                .collect()
        } else {
            text.replace("\r\n", "\n").replace('\r', "\n")
        };
        let avail = self.max_len.saturating_sub(self.buf.len());
        if avail == 0 || clean.is_empty() {
            return;
        }
        let end = clamp_char_boundary(&clean, avail);
        let slice = &clean[..end];
        let pos = clamp_char_boundary(&self.buf, self.cursor);
        self.buf.insert_str(pos, slice);
        self.cursor = pos + slice.len();
        self.anchor = self.cursor;
    }

    pub fn backspace(&mut self, ctrl_word: bool) {
        if self.has_selection() {
            self.push_undo();
            self.delete_selection_inner();
            return;
        }
        let pos = clamp_char_boundary(&self.buf, self.cursor);
        if pos == 0 {
            return;
        }
        self.push_undo();
        let target = if ctrl_word {
            prev_word_boundary(&self.buf, pos)
        } else {
            prev_char_boundary(&self.buf, pos)
        };
        self.buf.replace_range(target..pos, "");
        self.cursor = target;
        self.anchor = target;
    }

    pub fn delete_forward(&mut self, ctrl_word: bool) {
        if self.has_selection() {
            self.push_undo();
            self.delete_selection_inner();
            return;
        }
        let pos = clamp_char_boundary(&self.buf, self.cursor);
        if pos >= self.buf.len() {
            return;
        }
        self.push_undo();
        let target = if ctrl_word {
            next_word_boundary(&self.buf, pos)
        } else {
            next_char_boundary(&self.buf, pos)
        };
        self.buf.replace_range(pos..target, "");
        self.cursor = pos;
        self.anchor = pos;
    }

    pub fn move_left(&mut self, shift: bool, ctrl_word: bool) {
        if !shift && self.has_selection() {
            let (s, _) = self.selection_range();
            self.cursor = s;
            self.anchor = s;
            return;
        }
        let next = if ctrl_word {
            prev_word_boundary(&self.buf, self.cursor)
        } else {
            prev_char_boundary(&self.buf, self.cursor)
        };
        self.cursor = next;
        if !shift {
            self.anchor = next;
        }
    }

    pub fn move_right(&mut self, shift: bool, ctrl_word: bool) {
        if !shift && self.has_selection() {
            let (_, e) = self.selection_range();
            self.cursor = e;
            self.anchor = e;
            return;
        }
        let next = if ctrl_word {
            next_word_boundary(&self.buf, self.cursor)
        } else {
            next_char_boundary(&self.buf, self.cursor)
        };
        self.cursor = next;
        if !shift {
            self.anchor = next;
        }
    }

    pub fn move_home(&mut self, shift: bool) {
        self.cursor = 0;
        if !shift {
            self.anchor = 0;
        }
    }

    pub fn move_end(&mut self, shift: bool) {
        self.cursor = self.buf.len();
        if !shift {
            self.anchor = self.cursor;
        }
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.buf.len();
    }

    pub fn select_word_at(&mut self, byte_pos: usize) {
        let p = clamp_char_boundary(&self.buf, byte_pos);
        let start = prev_word_boundary(&self.buf, next_char_boundary(&self.buf, p));
        let end = next_word_boundary(&self.buf, p);
        self.anchor = start;
        self.cursor = end;
    }

    pub fn copy(&self) -> Option<String> {
        self.selected_text().map(String::from)
    }

    pub fn cut(&mut self) -> Option<String> {
        let sel = self.selected_text()?.to_string();
        self.push_undo();
        self.delete_selection_inner();
        Some(sel)
    }

    pub fn undo(&mut self) -> bool {
        if let Some((prev_buf, prev_cur)) = self.undo_stack.pop() {
            self.redo_stack.push((self.buf.clone(), self.cursor));
            self.buf = prev_buf;
            self.cursor = clamp_char_boundary(&self.buf, prev_cur);
            self.anchor = self.cursor;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some((next_buf, next_cur)) = self.redo_stack.pop() {
            self.undo_stack.push((self.buf.clone(), self.cursor));
            self.buf = next_buf;
            self.cursor = clamp_char_boundary(&self.buf, next_cur);
            self.anchor = self.cursor;
            true
        } else {
            false
        }
    }

    /// Click positioning inside a single-line input; supports `Shift+Click` extend and double-click word select!
    pub fn click_at_x(
        &mut self,
        text: &mut TextEngine,
        kind: FontKind,
        size_px: u16,
        rel_x: i32,
        shift: bool,
        double_click: bool,
    ) {
        let bi = text.byte_index_at_x(kind, size_px, &self.buf, rel_x + self.scroll_x);
        if double_click {
            self.select_word_at(bi);
        } else {
            self.cursor = bi;
            if !shift {
                self.anchor = bi;
            }
        }
    }

    pub fn drag_to_x(&mut self, text: &mut TextEngine, kind: FontKind, size_px: u16, rel_x: i32) {
        self.cursor = text.byte_index_at_x(kind, size_px, &self.buf, rel_x + self.scroll_x);
    }

    /// Draws a single-line input with selection highlight, automatic horizontal scroll, and 530ms blinking caret.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_single_line(
        &mut self,
        fb: &mut [u8],
        text: &mut TextEngine,
        kind: FontKind,
        size_px: u16,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        fg_rgb: u32,
        sel_rgb: u32,
        caret_rgb: u32,
        focused: bool,
        tick_ms: u64,
    ) {
        let cur_b = clamp_char_boundary(&self.buf, self.cursor);
        let caret_px = text.measure(kind, size_px, &self.buf[..cur_b]);
        let visible_w = (w - 6).max(20);
        if caret_px - self.scroll_x > visible_w {
            self.scroll_x = caret_px - visible_w;
        } else if caret_px - self.scroll_x < 0 {
            self.scroll_x = (caret_px - 16).max(0);
        }
        let draw_x = x - self.scroll_x;
        let max_x = x + w;

        // Selection highlight
        if focused && self.has_selection() {
            let (s, e) = self.selection_range();
            let sx = draw_x + text.measure(kind, size_px, &self.buf[..s]);
            let ex = draw_x + text.measure(kind, size_px, &self.buf[..e]);
            let cx0 = sx.max(x);
            let cx1 = ex.min(max_x);
            if cx1 > cx0 {
                fill_rect_alpha(fb, cx0, y - 1, cx1 - cx0, h.max(size_px as i32 + 4), sel_rgb, 110);
            }
        }

        // Visible slice starting at x (simple byte-advance clip so left overflow stays clean inside box)
        let start_b = if self.scroll_x > 0 {
            text.byte_index_at_x(kind, size_px, &self.buf, self.scroll_x)
        } else {
            0
        };
        let start_px = text.measure(kind, size_px, &self.buf[..start_b]);
        text.draw_clipped(fb, kind, size_px, draw_x + start_px, y, max_x, &self.buf[start_b..], fg_rgb, 250);

        // Smooth 530ms blinking caret
        if focused && (tick_ms / 530).is_multiple_of(2) {
            let cx = (draw_x + caret_px).clamp(x, max_x - 2);
            fill_rect_alpha(fb, cx, y - 1, 2, (size_px as i32 + 3).min(h.max(14)), caret_rgb, 245);
        }
    }
}

/// Physical key remapper for Turkish Q (`layout_idx == 1`) & German QWERTZ (`layout_idx == 2`)
/// when the user activates an OS layout switch (`Alt+Shift` or `Settings -> Keyboard Layout`).
pub fn remap_layout_char(layout_idx: u8, ch: char) -> char {
    match layout_idx % 3 {
        // Turkish Q layout overrides on US physical keys
        1 => match ch {
            '[' => 'ğ',
            '{' => 'Ğ',
            ']' => 'ü',
            '}' => 'Ü',
            ';' => 'ş',
            ':' => 'Ş',
            '\'' => 'i',
            '"' => 'İ',
            ',' => 'ö',
            '<' => 'Ö',
            '.' => 'ç',
            '>' => 'Ç',
            'i' => 'ı',
            'I' => 'I',
            other => other,
        },
        // German QWERTZ overrides on US physical keys
        2 => match ch {
            'y' => 'z',
            'Y' => 'Z',
            'z' => 'y',
            'Z' => 'Y',
            '[' => 'ü',
            '{' => 'Ü',
            ';' => 'ö',
            ':' => 'Ö',
            '\'' => 'ä',
            '"' => 'Ä',
            '-' => 'ß',
            other => other,
        },
        _ => ch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_input_selection_cut_paste_undo_redo() {
        let mut ti = TextInputState::with_text("Hello Ammqr OS", 1024);
        ti.move_left(true, true); // selects "OS"
        assert_eq!(ti.selected_text(), Some("OS"));
        assert_eq!(ti.cut().as_deref(), Some("OS"));
        assert_eq!(ti.buf, "Hello Ammqr ");
        ti.insert_str("1.0 Türkiye", true);
        assert_eq!(ti.buf, "Hello Ammqr 1.0 Türkiye");
        assert!(ti.undo());
        assert_eq!(ti.buf, "Hello Ammqr ");
        assert!(ti.redo());
        assert_eq!(ti.buf, "Hello Ammqr 1.0 Türkiye");
        ti.select_all();
        assert_eq!(ti.selected_text(), Some("Hello Ammqr 1.0 Türkiye"));
    }

    #[test]
    fn turkish_case_folding_works() {
        assert_eq!(tr_lowercase("İSTANBUL IŞIK ĞÜŞÖÇ"), "istanbul ışık ğüşöç");
        assert!(tr_contains_ci("İstanbul Şehir Rehberi", "istanbul şehir"));
    }
}
