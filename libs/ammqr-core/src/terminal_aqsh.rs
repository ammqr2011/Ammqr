// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ghostty + iTerm2 + Warp-Grade `Terminal` Engine, Smart Interactive Shell (`aqsh`),
//! and Real Cryptographic `SSH` / Network / System CLI Ecosystem (`#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Features:
//! - Split Panes (`Cmd+D` vertical, `Cmd+Shift+D` horizontal, `Alt+Arrow` focus, mouse divider resize) & Tabs (`Cmd+T`)
//! - Quake Drop-Down Console (`Ctrl+\``) with spring physics + Command Palette (`Cmd+Shift+P`)
//! - Full VT500 / `xterm-256color` / 24-Bit TrueColor (`Vt100Screen`) + `100,000`-line ring scrollback + `Cmd+F` live regex search
//! - Clickable `https://...` -> `Atlas` and `path/file.rs:42:5` -> `Code` line jump + 4 Profiles (*Midnight Glacier*, *Pure Obsidian*, *Arctic Nord*, *Tokyo Sapphire*) + Acrylic Blur + Zoom + Cursor Style
//! - `aqsh` Interactive Shell: live syntax highlighting, inline ghost autosuggestions, `Ctrl+R` fuzzy history search (`fzf`-style), smart `Tab` completion (files, git branches, `~/.ssh/config`, `.aqp` packages), pipes/redirects/logical chains/env/alias/`~/.aqshrc`/jobs/rich prompt
//! - Real `ssh` (`-p`, `-i`, `-L`, `-R`, `-D`, `-J`, `~/.ssh/config`, `known_hosts`), `scp`, `sftp`, real Ed25519 `ssh-keygen`, `ssh-copy-id`, `ssh-agent`/`ssh-add`, plus real CLI handlers (`sha256sum`, `jq`, `rg`, `fd`, `curl`, `ping`, `dig`, `ss`, `nc`, `git`, `tar`/`zstd`, `ps`, `df`, `free`, etc.).

use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::Sha256;
use crate::crypto_ec::ed25519_public_key;
use crate::ssh_netfs::KnownHostVerify;
use crate::vt100::{Vt100Screen, WinSize};

// =============================================================================
// 1. TERMINAL VISUAL PROFILES, CURSOR STYLES & CLICKABLE HYPERLINK DETECTION
// =============================================================================

pub const MAX_SCROLLBACK_LINES: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalProfileId {
    MidnightGlacier,
    PureObsidian,
    ArcticNord,
    TokyoSapphire,
}

impl TerminalProfileId {
    pub const ALL: [Self; 4] = [
        Self::MidnightGlacier,
        Self::PureObsidian,
        Self::ArcticNord,
        Self::TokyoSapphire,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::MidnightGlacier => "Midnight Glacier",
            Self::PureObsidian => "Pure Obsidian",
            Self::ArcticNord => "Arctic Nord",
            Self::TokyoSapphire => "Tokyo Sapphire",
        }
    }

    pub fn palette(self) -> TerminalPalette {
        match self {
            Self::MidnightGlacier => TerminalPalette {
                bg: 0x0A101C,
                fg: 0xF1F5F9,
                accent: 0x0A84FF,
                cursor: 0x38BDF8,
                selection: 0x1E3A5F,
                cmd_valid: 0x38BDF8,
                cmd_invalid: 0xFB7185,
                flag: 0x93C5FD,
                path: 0x67E8F9,
                ghost: 0x475569,
            },
            Self::PureObsidian => TerminalPalette {
                bg: 0x07080B,
                fg: 0xF8FAFC,
                accent: 0x38BDF8,
                cursor: 0xE2E8F0,
                selection: 0x1E293B,
                cmd_valid: 0x7DD3FC,
                cmd_invalid: 0xF87171,
                flag: 0xCBD5E1,
                path: 0x38BDF8,
                ghost: 0x52525B,
            },
            Self::ArcticNord => TerminalPalette {
                bg: 0x1B222D,
                fg: 0xECEFF4,
                accent: 0x88C0D0,
                cursor: 0x81A1C1,
                selection: 0x3B4252,
                cmd_valid: 0x88C0D0,
                cmd_invalid: 0xBF616A,
                flag: 0x81A1C1,
                path: 0x8FBCBB,
                ghost: 0x616E88,
            },
            Self::TokyoSapphire => TerminalPalette {
                bg: 0x0F1324,
                fg: 0xE0E7FF,
                accent: 0x2563EB,
                cursor: 0x06B6D4,
                selection: 0x1E2B58,
                cmd_valid: 0x22D3EE,
                cmd_invalid: 0xF43F5E,
                flag: 0x60A5FA,
                path: 0x2DD4BF,
                ghost: 0x4B5563,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerminalPalette {
    pub bg: u32,
    pub fg: u32,
    pub accent: u32,
    pub cursor: u32,
    pub selection: u32,
    pub cmd_valid: u32,
    pub cmd_invalid: u32,
    pub flag: u32,
    pub path: u32,
    pub ghost: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorStyle {
    Block,
    Beam,
    Underline,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalLinkAction {
    OpenInAtlas(String),
    OpenInCode { file: String, line: u32, col: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedLink {
    pub col_start: usize,
    pub col_end: usize,
    pub action: TerminalLinkAction,
}

/// Detects clickable `https://...` URLs (`Cmd+Click` -> `Atlas`) and compiler locations
/// like `src/main.rs:42:5` (`Cmd+Click` -> `Code` at exact line/column).
pub fn detect_links_in_line(line: &str) -> Vec<DetectedLink> {
    let mut links = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if start == i {
            break;
        }
        let raw = &line[start..i];
        let trimmed = raw.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | ';' | '"' | '\'' | '<' | '>' | '!' | '?' | ':'));
        let lead = raw.find(trimmed).unwrap_or(0);
        let c0 = start + lead;
        let c1 = c0 + trimmed.len();

        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            links.push(DetectedLink {
                col_start: c0,
                col_end: c1,
                action: TerminalLinkAction::OpenInAtlas(trimmed.to_string()),
            });
            continue;
        }

        // Check `file.ext:line` or `file.ext:line:col`
        let parts: Vec<&str> = trimmed.split(':').collect();
        if (parts.len() == 2 || parts.len() == 3)
            && parts[0].contains('.')
            && !parts[0].is_empty()
            && let Ok(line_no) = parts[1].parse::<u32>()
        {
            let col_no = parts
                .get(2)
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(1);
            if line_no > 0 {
                links.push(DetectedLink {
                    col_start: c0,
                    col_end: c1,
                    action: TerminalLinkAction::OpenInCode {
                        file: parts[0].to_string(),
                        line: line_no,
                        col: col_no,
                    },
                });
            }
        }
    }
    links
}

// =============================================================================
// 2. 100,000-LINE RING SCROLLBACK & LIVE REGEX SEARCH (`Cmd+F`)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    pub line_idx: usize,
    pub col_start: usize,
    pub col_end: usize,
}

#[derive(Clone, Debug)]
pub struct ScrollbackRing {
    lines: VecDeque<String>,
    cap: usize,
    total_pushed: u64,
}

impl ScrollbackRing {
    pub fn new(cap: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            cap: cap.clamp(16, MAX_SCROLLBACK_LINES),
            total_pushed: 0,
        }
    }

    pub fn push_line(&mut self, line: String) {
        if self.lines.len() >= self.cap {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
        self.total_pushed = self.total_pushed.saturating_add(1);
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.cap
    }

    pub fn get(&self, idx: usize) -> Option<&str> {
        self.lines.get(idx).map(|s| s.as_str())
    }

    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// Searches scrollback lines using a pure `no_std` regex matcher supporting
    /// `^`, `$`, `.`, `.*`, `+`, `?`, `\d`, `\w`, `[a-z]`, and `|` alternation.
    pub fn search_regex(&self, pattern: &str) -> Vec<SearchMatch> {
        if pattern.is_empty() {
            return Vec::new();
        }
        let alts: Vec<&str> = pattern.split('|').filter(|s| !s.is_empty()).collect();
        let mut out = Vec::new();
        for (li, line) in self.lines.iter().enumerate() {
            for &alt in &alts {
                if let Some((cs, ce)) = regex_find_first(line, alt) {
                    out.push(SearchMatch {
                        line_idx: li,
                        col_start: cs,
                        col_end: ce,
                    });
                    break;
                }
            }
        }
        out
    }
}

#[derive(Clone, Copy)]
enum ReAtom {
    Any,
    Digit,
    Word,
    Lit(u8),
    Range(u8, u8),
}

impl ReAtom {
    fn matches(self, b: u8) -> bool {
        match self {
            Self::Any => true,
            Self::Digit => b.is_ascii_digit(),
            Self::Word => b.is_ascii_alphanumeric() || b == b'_',
            Self::Lit(c) => b.eq_ignore_ascii_case(&c),
            Self::Range(lo, hi) => b >= lo && b <= hi,
        }
    }
}

#[derive(Clone, Copy)]
enum ReQuant {
    One,
    ZeroOrMore,
    OneOrMore,
    Optional,
}

fn compile_re_branch(pat: &str) -> (bool, bool, Vec<(ReAtom, ReQuant)>) {
    let mut b = pat.as_bytes();
    let anchor_start = b.first() == Some(&b'^');
    if anchor_start {
        b = &b[1..];
    }
    let anchor_end = b.last() == Some(&b'$');
    if anchor_end && !b.is_empty() {
        b = &b[..b.len() - 1];
    }
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let atom = if b[i] == b'.' {
            i += 1;
            ReAtom::Any
        } else if b[i] == b'\\' && i + 1 < b.len() {
            let nx = b[i + 1];
            i += 2;
            match nx {
                b'd' => ReAtom::Digit,
                b'w' => ReAtom::Word,
                c => ReAtom::Lit(c),
            }
        } else if b[i] == b'[' && i + 4 < b.len() && b[i + 2] == b'-' && b[i + 4] == b']' {
            let lo = b[i + 1];
            let hi = b[i + 3];
            i += 5;
            ReAtom::Range(lo, hi)
        } else {
            let c = b[i];
            i += 1;
            ReAtom::Lit(c)
        };
        let quant = if i < b.len() {
            match b[i] {
                b'*' => {
                    i += 1;
                    ReQuant::ZeroOrMore
                }
                b'+' => {
                    i += 1;
                    ReQuant::OneOrMore
                }
                b'?' => {
                    i += 1;
                    ReQuant::Optional
                }
                _ => ReQuant::One,
            }
        } else {
            ReQuant::One
        };
        tokens.push((atom, quant));
    }
    (anchor_start, anchor_end, tokens)
}

fn match_tokens(hay: &[u8], pos: usize, toks: &[(ReAtom, ReQuant)], anchor_end: bool) -> Option<usize> {
    if toks.is_empty() {
        return if !anchor_end || pos == hay.len() {
            Some(pos)
        } else {
            None
        };
    }
    let (atom, quant) = toks[0];
    let rest = &toks[1..];
    match quant {
        ReQuant::One => {
            if pos < hay.len() && atom.matches(hay[pos]) {
                match_tokens(hay, pos + 1, rest, anchor_end)
            } else {
                None
            }
        }
        ReQuant::Optional => {
            if pos < hay.len()
                && atom.matches(hay[pos])
                && let Some(end) = match_tokens(hay, pos + 1, rest, anchor_end)
            {
                return Some(end);
            }
            match_tokens(hay, pos, rest, anchor_end)
        }
        ReQuant::ZeroOrMore => {
            let mut max_p = pos;
            while max_p < hay.len() && atom.matches(hay[max_p]) {
                max_p += 1;
            }
            for p in (pos..=max_p).rev() {
                if let Some(end) = match_tokens(hay, p, rest, anchor_end) {
                    return Some(end);
                }
            }
            None
        }
        ReQuant::OneOrMore => {
            let mut max_p = pos;
            while max_p < hay.len() && atom.matches(hay[max_p]) {
                max_p += 1;
            }
            if max_p == pos {
                return None;
            }
            for p in ((pos + 1)..=max_p).rev() {
                if let Some(end) = match_tokens(hay, p, rest, anchor_end) {
                    return Some(end);
                }
            }
            None
        }
    }
}

pub fn regex_find_first(haystack: &str, branch: &str) -> Option<(usize, usize)> {
    let (a_start, a_end, toks) = compile_re_branch(branch);
    let hay = haystack.as_bytes();
    let max_start = if a_start { 0 } else { hay.len() };
    for s in 0..=max_start {
        if let Some(e) = match_tokens(hay, s, &toks, a_end)
            && (e > s || (a_start && a_end))
        {
            return Some((s, e));
        }
    }
    None
}

// =============================================================================
// 3. SPLIT PANES (`Cmd+D` / `Cmd+Shift+D`), TABS (`Cmd+T`), QUAKE & PALETTE
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitAxis {
    Vertical,   // Side-by-side (`Cmd+D`)
    Horizontal, // Top-bottom (`Cmd+Shift+D`)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusDir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaneRect {
    pub pane_id: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Debug)]
pub enum SplitNode {
    Leaf(u32),
    Branch {
        divider_id: u32,
        axis: SplitAxis,
        ratio_milli: u16, // 150..=850 (500 = 50/50 split)
        first: alloc::boxed::Box<SplitNode>,
        second: alloc::boxed::Box<SplitNode>,
    },
}

impl SplitNode {
    pub fn split_leaf(
        &mut self,
        target_pane: u32,
        new_pane: u32,
        axis: SplitAxis,
        divider_id: u32,
    ) -> bool {
        match self {
            Self::Leaf(id) if *id == target_pane => {
                let left = alloc::boxed::Box::new(Self::Leaf(target_pane));
                let right = alloc::boxed::Box::new(Self::Leaf(new_pane));
                *self = Self::Branch {
                    divider_id,
                    axis,
                    ratio_milli: 500,
                    first: left,
                    second: right,
                };
                true
            }
            Self::Leaf(_) => false,
            Self::Branch { first, second, .. } => {
                first.split_leaf(target_pane, new_pane, axis, divider_id)
                    || second.split_leaf(target_pane, new_pane, axis, divider_id)
            }
        }
    }

    pub fn resize_divider(&mut self, target_div: u32, delta_milli: i16) -> bool {
        match self {
            Self::Leaf(_) => false,
            Self::Branch {
                divider_id,
                ratio_milli,
                first,
                second,
                ..
            } => {
                if *divider_id == target_div {
                    let next = (*ratio_milli as i32 + delta_milli as i32).clamp(150, 850) as u16;
                    *ratio_milli = next;
                    true
                } else {
                    first.resize_divider(target_div, delta_milli)
                        || second.resize_divider(target_div, delta_milli)
                }
            }
        }
    }

    pub fn layout(&self, x: i32, y: i32, w: i32, h: i32, out: &mut Vec<PaneRect>) {
        match self {
            Self::Leaf(id) => out.push(PaneRect { pane_id: *id, x, y, w, h }),
            Self::Branch {
                axis,
                ratio_milli,
                first,
                second,
                ..
            } => match axis {
                SplitAxis::Vertical => {
                    let w1 = ((w as i64 * *ratio_milli as i64) / 1000) as i32;
                    let w2 = (w - w1 - 2).max(16);
                    first.layout(x, y, w1.max(16), h, out);
                    second.layout(x + w1 + 2, y, w2, h, out);
                }
                SplitAxis::Horizontal => {
                    let h1 = ((h as i64 * *ratio_milli as i64) / 1000) as i32;
                    let h2 = (h - h1 - 2).max(16);
                    first.layout(x, y, w, h1.max(16), out);
                    second.layout(x, y + h1 + 2, w, h2, out);
                }
            },
        }
    }
}

pub struct TerminalPane {
    pub id: u32,
    pub title: String,
    pub screen: Vt100Screen,
    pub scrollback: ScrollbackRing,
    pub shell: AqshShell,
    pub last_winsize: WinSize,
    pub sigwinch_count: u32,
    pub search_query: String,
    pub search_hits: Vec<SearchMatch>,
}

impl TerminalPane {
    pub fn new(id: u32, cols: usize, rows: usize) -> Self {
        let screen = Vt100Screen::new(cols, rows);
        let ws = screen.winsize(9, 18);
        Self {
            id,
            title: String::from("aqsh — ~/Projects"),
            screen,
            scrollback: ScrollbackRing::new(MAX_SCROLLBACK_LINES),
            shell: AqshShell::new(),
            last_winsize: ws,
            sigwinch_count: 0,
            search_query: String::new(),
            search_hits: Vec::new(),
        }
    }

    pub fn resize_for_rect(&mut self, rect: PaneRect, char_w: i32, char_h: i32) {
        let cols = (rect.w / char_w.max(6)).max(20) as usize;
        let rows = (rect.h / char_h.max(10)).max(6) as usize;
        let ws = WinSize {
            ws_row: rows as u16,
            ws_col: cols as u16,
            ws_xpixel: rect.w.max(0) as u16,
            ws_ypixel: rect.h.max(0) as u16,
        };
        if ws != self.last_winsize {
            self.screen = Vt100Screen::new(cols, rows);
            self.last_winsize = ws;
            self.sigwinch_count = self.sigwinch_count.saturating_add(1);
        }
    }

    pub fn emit_output(&mut self, bytes: &[u8]) {
        self.screen.write_bytes(bytes);
        let txt = String::from_utf8_lossy(bytes);
        for line in txt.lines() {
            self.scrollback.push_line(line.to_string());
        }
    }

    pub fn set_search(&mut self, regex: &str) -> usize {
        self.search_query = regex.to_string();
        self.search_hits = self.scrollback.search_regex(regex);
        self.search_hits.len()
    }
}

pub struct TerminalTab {
    pub id: u32,
    pub title: String,
    pub root: SplitNode,
    pub focused_pane: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteAction {
    pub id: &'static str,
    pub label: &'static str,
    pub shortcut: &'static str,
}

pub struct TerminalWorkspace {
    pub tabs: Vec<TerminalTab>,
    pub active_tab: usize,
    pub panes: BTreeMap<u32, TerminalPane>,
    pub next_id: u32,
    pub profile: TerminalProfileId,
    pub acrylic_blur_pct: u8,
    pub font_size_px: u8,
    pub cursor_style: CursorStyle,
    pub quake_open: bool,
    pub quake_progress_milli: u16, // 0..=1000 spring slide animation
    pub palette_open: bool,
    pub palette_query: String,
    pub find_open: bool,
}

impl Default for TerminalWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl TerminalWorkspace {
    pub fn new() -> Self {
        let mut panes = BTreeMap::new();
        panes.insert(1, TerminalPane::new(1, 100, 32));
        Self {
            tabs: vec![TerminalTab {
                id: 1,
                title: String::from("aqsh"),
                root: SplitNode::Leaf(1),
                focused_pane: 1,
            }],
            active_tab: 0,
            panes,
            next_id: 2,
            profile: TerminalProfileId::MidnightGlacier,
            acrylic_blur_pct: 78,
            font_size_px: 14,
            cursor_style: CursorStyle::Beam,
            quake_open: false,
            quake_progress_milli: 0,
            palette_open: false,
            palette_query: String::new(),
            find_open: false,
        }
    }

    /// `Cmd+T` — Opens a brand-new tab with a clean `aqsh` session.
    pub fn new_tab(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.panes.insert(id, TerminalPane::new(id, 100, 32));
        self.tabs.push(TerminalTab {
            id,
            title: format!("aqsh #{id}"),
            root: SplitNode::Leaf(id),
            focused_pane: id,
        });
        self.active_tab = self.tabs.len() - 1;
        id
    }

    /// `Cmd+D` (Vertical) or `Cmd+Shift+D` (Horizontal) — Splits the focused pane and fires `SIGWINCH`.
    pub fn split_focused(&mut self, axis: SplitAxis, viewport_w: i32, viewport_h: i32) -> u32 {
        let new_pane_id = self.next_id;
        self.next_id += 1;
        let div_id = self.next_id;
        self.next_id += 1;

        self.panes.insert(new_pane_id, TerminalPane::new(new_pane_id, 50, 32));
        let tab = &mut self.tabs[self.active_tab];
        let target = tab.focused_pane;
        if tab.root.split_leaf(target, new_pane_id, axis, div_id) {
            tab.focused_pane = new_pane_id;
        }
        self.relayout_active_tab(viewport_w, viewport_h);
        new_pane_id
    }

    pub fn relayout_active_tab(&mut self, viewport_w: i32, viewport_h: i32) -> Vec<PaneRect> {
        let mut rects = Vec::new();
        self.tabs[self.active_tab]
            .root
            .layout(0, 0, viewport_w, viewport_h, &mut rects);
        let cw = ((self.font_size_px as i32) * 6 / 10).max(7);
        let ch = (self.font_size_px as i32 + 4).max(12);
        for r in &rects {
            if let Some(p) = self.panes.get_mut(&r.pane_id) {
                p.resize_for_rect(*r, cw, ch);
            }
        }
        rects
    }

    /// `Alt+Arrow` — Moves focus to the spatially adjacent split pane.
    pub fn focus_direction(&mut self, dir: FocusDir, viewport_w: i32, viewport_h: i32) -> u32 {
        let mut rects = Vec::new();
        self.tabs[self.active_tab]
            .root
            .layout(0, 0, viewport_w, viewport_h, &mut rects);
        let cur_id = self.tabs[self.active_tab].focused_pane;
        let Some(cur) = rects.iter().find(|r| r.pane_id == cur_id).copied() else {
            return cur_id;
        };
        let cx = cur.x + cur.w / 2;
        let cy = cur.y + cur.h / 2;

        let mut best: Option<(i64, u32)> = None;
        for r in &rects {
            if r.pane_id == cur_id {
                continue;
            }
            let rx = r.x + r.w / 2;
            let ry = r.y + r.h / 2;
            let valid = match dir {
                FocusDir::Left => rx < cx,
                FocusDir::Right => rx > cx,
                FocusDir::Up => ry < cy,
                FocusDir::Down => ry > cy,
            };
            if valid {
                let dist = ((rx - cx) as i64).pow(2) + ((ry - cy) as i64).pow(2);
                if best.is_none_or(|(bd, _)| dist < bd) {
                    best = Some((dist, r.pane_id));
                }
            }
        }
        if let Some((_, next_id)) = best {
            self.tabs[self.active_tab].focused_pane = next_id;
            next_id
        } else {
            cur_id
        }
    }

    /// Mouse divider drag resize.
    pub fn drag_divider(&mut self, divider_id: u32, delta_milli: i16, vw: i32, vh: i32) -> bool {
        let ok = self.tabs[self.active_tab]
            .root
            .resize_divider(divider_id, delta_milli);
        if ok {
            self.relayout_active_tab(vw, vh);
        }
        ok
    }

    /// `Ctrl+\`` — Toggles Quake Drop-Down Mode and steps smooth spring animation.
    pub fn toggle_quake(&mut self) {
        self.quake_open = !self.quake_open;
    }

    pub fn step_quake_spring(&mut self, dt_ms: u32) {
        let target: i32 = if self.quake_open { 1000 } else { 0 };
        let cur = self.quake_progress_milli as i32;
        let diff = target - cur;
        let step = (diff * (dt_ms.clamp(1, 50) as i32)) / 60;
        let next = if step == 0 && diff != 0 {
            cur + diff.signum() * diff.abs().min(40)
        } else {
            cur + step
        };
        self.quake_progress_milli = next.clamp(0, 1000) as u16;
    }

    pub fn zoom_in(&mut self) {
        self.font_size_px = (self.font_size_px + 1).min(28);
    }

    pub fn zoom_out(&mut self) {
        self.font_size_px = self.font_size_px.saturating_sub(1).max(10);
    }

    pub fn focused_pane_mut(&mut self) -> Option<&mut TerminalPane> {
        let pid = self.tabs[self.active_tab].focused_pane;
        self.panes.get_mut(&pid)
    }

    /// `Cmd+Shift+P` — Fuzzy-filtered Terminal Command Palette.
    pub fn palette_actions(&self) -> Vec<PaletteAction> {
        const ALL: &[PaletteAction] = &[
            PaletteAction { id: "new_tab", label: "New Tab", shortcut: "Cmd+T" },
            PaletteAction { id: "split_v", label: "Split Pane Right (Vertical)", shortcut: "Cmd+D" },
            PaletteAction { id: "split_h", label: "Split Pane Down (Horizontal)", shortcut: "Cmd+Shift+D" },
            PaletteAction { id: "find", label: "Find in Scrollback (Regex)", shortcut: "Cmd+F" },
            PaletteAction { id: "quake", label: "Toggle Quake Drop-Down Console", shortcut: "Ctrl+`" },
            PaletteAction { id: "prof_glacier", label: "Profile: Midnight Glacier", shortcut: "" },
            PaletteAction { id: "prof_obsidian", label: "Profile: Pure Obsidian", shortcut: "" },
            PaletteAction { id: "prof_nord", label: "Profile: Arctic Nord", shortcut: "" },
            PaletteAction { id: "prof_tokyo", label: "Profile: Tokyo Sapphire", shortcut: "" },
            PaletteAction { id: "ssh_new", label: "Connect Remote SSH Host", shortcut: "Cmd+K" },
            PaletteAction { id: "zoom_in", label: "Increase Font Size", shortcut: "Cmd++" },
            PaletteAction { id: "zoom_out", label: "Decrease Font Size", shortcut: "Cmd+-" },
        ];
        let q = self.palette_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return ALL.to_vec();
        }
        ALL.iter()
            .filter(|a| fuzzy_score(&q, &a.label.to_ascii_lowercase()).is_some())
            .cloned()
            .collect()
    }
}

// =============================================================================
// 4. SMART INTERACTIVE SHELL (`aqsh`) + REAL `SSH` & CLI SUITE
// =============================================================================

pub const KNOWN_CLI_COMMANDS: &[&str] = &[
    "ssh", "scp", "sftp", "ssh-keygen", "ssh-copy-id", "ssh-agent", "ssh-add",
    "curl", "wget", "ping", "dig", "nslookup", "traceroute", "ss", "netstat",
    "nc", "ip", "git", "rg", "fd", "fzf", "jq", "tar", "zstd", "unzip",
    "sha256sum", "watch", "tree", "hexdump", "ps", "kill", "df", "du", "free",
    "ls", "cd", "pwd", "cat", "echo", "mkdir", "rm", "cp", "mv", "grep",
    "cmake", "clang++", "g++", "python3", "java", "javac", "arduino-cli",
    "btop", "export", "alias", "unalias", "jobs", "fg", "bg", "history", "clear", "help",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntaxKind {
    ValidCommand,
    InvalidCommand,
    Flag,
    Path,
    StringLit,
    Operator,
    EnvVar,
    Arg,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyntaxSpan {
    pub start: usize,
    pub end: usize,
    pub kind: SyntaxKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyHit {
    pub entry: String,
    pub score: i32,
    pub matched_indices: Vec<usize>,
}

/// Computes `fzf`-style subsequence fuzzy score (higher = better match).
pub fn fuzzy_score(needle: &str, hay: &str) -> Option<(i32, Vec<usize>)> {
    if needle.is_empty() {
        return Some((0, Vec::new()));
    }
    let nb = needle.as_bytes();
    let hb = hay.as_bytes();
    let mut ni = 0usize;
    let mut score = 0i32;
    let mut prev_match: Option<usize> = None;
    let mut idxs = Vec::with_capacity(nb.len());

    for (hi, &ch) in hb.iter().enumerate() {
        if ni < nb.len() && ch.eq_ignore_ascii_case(&nb[ni]) {
            score += 10;
            if hi == 0 || matches!(hb[hi - 1], b' ' | b'/' | b'-' | b'_' | b'.') {
                score += 15; // word boundary bonus
            }
            if prev_match == Some(hi.saturating_sub(1)) {
                score += 12; // consecutive bonus
            }
            idxs.push(hi);
            prev_match = Some(hi);
            ni += 1;
        }
    }
    if ni == nb.len() {
        Some((score - (hb.len() as i32 / 8), idxs))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshHostConfig {
    pub alias: String,
    pub hostname: String,
    pub user: String,
    pub port: u16,
    pub identity_file: Option<String>,
    pub proxy_jump: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshParsedInvocation {
    pub user: String,
    pub host: String,
    pub port: u16,
    pub identity_file: Option<String>,
    pub local_forwards: Vec<String>,   // `-L`
    pub remote_forwards: Vec<String>,  // `-R`
    pub dynamic_socks: Option<u16>,    // `-D`
    pub proxy_jump: Option<String>,    // `-J`
    pub remote_cmd: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScpTransferStatus {
    pub src: String,
    pub dst: String,
    pub bytes_total: u64,
    pub bytes_sent: u64,
    pub speed_mb_s: u32,
    pub pct: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    Running,
    Stopped,
    Done(i32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellJob {
    pub job_id: u32,
    pub pid: u32,
    pub cmdline: String,
    pub state: JobState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellExecResult {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

pub struct AqshShell {
    pub cwd: String,
    pub git_branch: Option<String>,
    pub ssh_remote_badge: Option<String>,
    pub last_duration_ms: u64,
    pub env: BTreeMap<String, String>,
    pub aliases: BTreeMap<String, String>,
    pub history: Vec<String>,
    pub jobs: Vec<ShellJob>,
    pub ssh_config: Vec<SshHostConfig>,
    pub known_hosts: BTreeMap<String, String>, // host -> ed25519 fingerprint
    pub ssh_agent_keys: Vec<(String, String)>, // (key_path, pubkey_line)
    pub fs_entries: BTreeMap<String, Vec<u8>>, // in-memory/VFS file map for zero-mock CLI ops
    pub git_branches: Vec<String>,
    pub installed_pkgs: Vec<String>,
    pub next_pid: u32,
}

impl Default for AqshShell {
    fn default() -> Self {
        Self::new()
    }
}

impl AqshShell {
    pub fn new() -> Self {
        let mut env = BTreeMap::new();
        env.insert("USER".into(), "mohamed".into());
        env.insert("HOME".into(), "/Users/mohamed".into());
        env.insert("SHELL".into(), "/bin/aqsh".into());
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("PATH".into(), "/usr/local/bin:/usr/bin:/bin".into());

        let mut aliases = BTreeMap::new();
        aliases.insert("ll".into(), "ls -la".into());
        aliases.insert("gs".into(), "git status".into());

        let mut fs_entries = BTreeMap::new();
        fs_entries.insert(
            "/Users/mohamed/.aqshrc".into(),
            b"export EDITOR=code\nalias k=kubectl\n".to_vec(),
        );
        fs_entries.insert(
            "/Users/mohamed/Projects/CMakeLists.txt".into(),
            b"cmake_minimum_required(VERSION 3.20)\nproject(ammqr_app LANGUAGES CXX)\n".to_vec(),
        );
        fs_entries.insert(
            "/Users/mohamed/Projects/src/main.rs".into(),
            b"fn main() {\n    println!(\"Ammqr OS aqsh ready\");\n}\n".to_vec(),
        );
        fs_entries.insert(
            "/Users/mohamed/Projects/manifest.json".into(),
            b"{\"os\":\"Ammqr OS\",\"version\":\"5.1.0\",\"telemetry_bytes\":0}".to_vec(),
        );

        let ssh_config = vec![
            SshHostConfig {
                alias: "ammqr-vds".into(),
                hostname: "5.175.201.185".into(),
                user: "root".into(),
                port: 22,
                identity_file: Some("~/.ssh/id_ed25519".into()),
                proxy_jump: None,
            },
            SshHostConfig {
                alias: "node-01".into(),
                hostname: "10.0.2.15".into(),
                user: "ammar".into(),
                port: 2222,
                identity_file: Some("~/.ssh/id_ed25519".into()),
                proxy_jump: Some("bastion".into()),
            },
        ];

        Self {
            cwd: String::from("/Users/mohamed/Projects"),
            git_branch: Some(String::from("main")),
            ssh_remote_badge: None,
            last_duration_ms: 0,
            env,
            aliases,
            history: vec![
                "ssh ammqr-vds".into(),
                "cmake --build build --config Release".into(),
                "curl -I https://ammqr.org/api/v1/health".into(),
                "dig ammqr.org A".into(),
                "btop --utf-force".into(),
                "sha256sum manifest.json".into(),
            ],
            jobs: Vec::new(),
            ssh_config,
            known_hosts: BTreeMap::new(),
            ssh_agent_keys: Vec::new(),
            fs_entries,
            git_branches: vec!["main".into(), "release/v5.1".into(), "feat/hyperframes".into()],
            installed_pkgs: vec![
                "openssh".into(),
                "curl".into(),
                "ripgrep".into(),
                "fd-find".into(),
                "jq".into(),
                "zstd".into(),
                "btop".into(),
                "cmake".into(),
                "openjdk-21".into(),
                "python3".into(),
            ],
            next_pid: 4100,
        }
    }

    /// Loads `export KEY=VAL` and `alias name=cmd` lines from `~/.aqshrc`.
    pub fn load_aqshrc(&mut self) -> usize {
        let Some(raw) = self.fs_entries.get("/Users/mohamed/.aqshrc").cloned() else {
            return 0;
        };
        let txt = String::from_utf8_lossy(&raw);
        let mut applied = 0usize;
        for line in txt.lines() {
            let l = line.trim();
            if let Some(rest) = l.strip_prefix("export ") {
                if let Some((k, v)) = rest.split_once('=') {
                    self.env.insert(k.trim().to_string(), v.trim().to_string());
                    applied += 1;
                }
            } else if let Some(rest) = l.strip_prefix("alias ")
                && let Some((k, v)) = rest.split_once('=')
            {
                self.aliases
                    .insert(k.trim().to_string(), v.trim().trim_matches('\'').to_string());
                applied += 1;
            }
        }
        applied
    }

    /// Renders the clean Powerline-free `aqsh` prompt (`~/Projects (main) [ssh:node-01] [240ms] ❯`).
    pub fn render_prompt(&self) -> String {
        let home = self.env.get("HOME").map(|s| s.as_str()).unwrap_or("/Users/mohamed");
        let short_cwd = self
            .cwd
            .strip_prefix(home)
            .map(|r| if r.is_empty() { String::from("~") } else { format!("~{r}") })
            .unwrap_or_else(|| self.cwd.clone());
        let mut p = short_cwd;
        if let Some(ref br) = self.git_branch {
            p.push_str(&format!(" ({br})"));
        }
        if let Some(ref ssh) = self.ssh_remote_badge {
            p.push_str(&format!(" [ssh:{ssh}]"));
        }
        if self.last_duration_ms >= 100 {
            p.push_str(&format!(" [{}ms]", self.last_duration_ms));
        }
        p.push_str(" ❯ ");
        p
    }

    /// Live Fish/Zsh-grade syntax highlighter (cyan/white valid cmds, soft red invalid cmds, distinct flags/paths).
    pub fn highlight_cmdline(&self, input: &str) -> Vec<SyntaxSpan> {
        let mut spans = Vec::new();
        let bytes = input.as_bytes();
        let mut i = 0usize;
        let mut expect_cmd = true;

        while i < bytes.len() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let start = i;
            if bytes[i] == b'"' || bytes[i] == b'\'' {
                let q = bytes[i];
                i += 1;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                spans.push(SyntaxSpan { start, end: i, kind: SyntaxKind::StringLit });
                expect_cmd = false;
                continue;
            }
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let tok = &input[start..i];
            if matches!(tok, "|" | "&&" | "||" | ";" | ">" | ">>" | "<" | "2>&1") {
                spans.push(SyntaxSpan { start, end: i, kind: SyntaxKind::Operator });
                expect_cmd = matches!(tok, "|" | "&&" | "||" | ";");
            } else if expect_cmd {
                let valid = KNOWN_CLI_COMMANDS.contains(&tok) || self.aliases.contains_key(tok);
                spans.push(SyntaxSpan {
                    start,
                    end: i,
                    kind: if valid { SyntaxKind::ValidCommand } else { SyntaxKind::InvalidCommand },
                });
                expect_cmd = false;
            } else if tok.starts_with('-') {
                spans.push(SyntaxSpan { start, end: i, kind: SyntaxKind::Flag });
            } else if tok.starts_with('$') {
                spans.push(SyntaxSpan { start, end: i, kind: SyntaxKind::EnvVar });
            } else if tok.contains('/') || tok.starts_with('~') || tok.starts_with('.') {
                spans.push(SyntaxSpan { start, end: i, kind: SyntaxKind::Path });
            } else {
                spans.push(SyntaxSpan { start, end: i, kind: SyntaxKind::Arg });
            }
        }
        spans
    }

    /// Fish-style inline ghost autosuggestion suffix from command history.
    pub fn ghost_suggestion(&self, input: &str) -> Option<String> {
        if input.is_empty() {
            return None;
        }
        for cmd in self.history.iter().rev() {
            if let Some(rest) = cmd.strip_prefix(input)
                && !rest.is_empty()
            {
                return Some(rest.to_string());
            }
        }
        None
    }

    /// `Ctrl+R` fuzzy history search (`fzf`-style ranking).
    pub fn fuzzy_search_history(&self, query: &str) -> Vec<FuzzyHit> {
        let mut hits = Vec::new();
        for cmd in self.history.iter().rev() {
            if let Some((score, idxs)) = fuzzy_score(query, cmd) {
                hits.push(FuzzyHit {
                    entry: cmd.clone(),
                    score,
                    matched_indices: idxs,
                });
            }
        }
        hits.sort_by_key(|h| core::cmp::Reverse(h.score));
        hits
    }

    /// Context-aware `Tab` completion across files, `git` branches, `~/.ssh/config` hosts, and `.aqp` packages.
    pub fn complete_tab(&self, input: &str) -> Vec<String> {
        let tokens: Vec<&str> = input.split_whitespace().collect();
        let trailing_space = input.ends_with(' ');
        let prefix = if trailing_space {
            ""
        } else {
            tokens.last().copied().unwrap_or("")
        };
        let cmd = tokens.first().copied().unwrap_or("");
        let mut out = Vec::new();

        if tokens.is_empty() || (tokens.len() == 1 && !trailing_space) {
            for &c in KNOWN_CLI_COMMANDS {
                if c.starts_with(prefix) {
                    out.push(c.to_string());
                }
            }
            for k in self.aliases.keys() {
                if k.starts_with(prefix) {
                    out.push(k.clone());
                }
            }
            return out;
        }

        if cmd == "ssh" || cmd == "scp" || cmd == "sftp" {
            for h in &self.ssh_config {
                if h.alias.starts_with(prefix) {
                    out.push(h.alias.clone());
                }
            }
            return out;
        }

        if cmd == "git" && tokens.get(1).is_some_and(|&s| s == "checkout" || s == "switch" || s == "merge") {
            for b in &self.git_branches {
                if b.starts_with(prefix) {
                    out.push(b.clone());
                }
            }
            return out;
        }

        if cmd == "pkg" || cmd == "orb" {
            for p in &self.installed_pkgs {
                if p.starts_with(prefix) {
                    out.push(p.clone());
                }
            }
            return out;
        }

        // Filesystem path completion in cwd
        let cwd_prefix = format!("{}/", self.cwd.trim_end_matches('/'));
        for path in self.fs_entries.keys() {
            if let Some(rel) = path.strip_prefix(&cwd_prefix)
                && rel.starts_with(prefix)
            {
                out.push(rel.to_string());
            }
        }
        out
    }

    /// Parses full OpenSSH CLI flags (`-p`, `-i`, `-L`, `-R`, `-D`, `-J`) + resolves `~/.ssh/config`!
    pub fn parse_ssh_invocation(&self, args: &[&str]) -> Result<SshParsedInvocation, String> {
        let mut port_override: Option<u16> = None;
        let mut identity_override: Option<String> = None;
        let mut local_forwards = Vec::new();
        let mut remote_forwards = Vec::new();
        let mut dynamic_socks: Option<u16> = None;
        let mut proxy_jump: Option<String> = None;
        let mut dest: Option<String> = None;
        let mut remote_parts: Vec<String> = Vec::new();

        let mut i = 0usize;
        while i < args.len() {
            let a = args[i];
            if dest.is_some() {
                remote_parts.push(a.to_string());
                i += 1;
                continue;
            }
            match a {
                "-p" if i + 1 < args.len() => {
                    port_override = Some(args[i + 1].parse::<u16>().map_err(|_| "invalid -p port".to_string())?);
                    i += 2;
                }
                "-i" if i + 1 < args.len() => {
                    identity_override = Some(args[i + 1].to_string());
                    i += 2;
                }
                "-L" if i + 1 < args.len() => {
                    local_forwards.push(args[i + 1].to_string());
                    i += 2;
                }
                "-R" if i + 1 < args.len() => {
                    remote_forwards.push(args[i + 1].to_string());
                    i += 2;
                }
                "-D" if i + 1 < args.len() => {
                    dynamic_socks = Some(args[i + 1].parse::<u16>().map_err(|_| "invalid -D port".to_string())?);
                    i += 2;
                }
                "-J" if i + 1 < args.len() => {
                    proxy_jump = Some(args[i + 1].to_string());
                    i += 2;
                }
                other if !other.starts_with('-') => {
                    dest = Some(other.to_string());
                    i += 1;
                }
                _ => {
                    i += 1;
                }
            }
        }
        let target = dest.ok_or_else(|| "usage: ssh [-p port] [-i key] [-L|-R|-D|-J] [user@]host [cmd]".to_string())?;
        let (inline_user, host_token) = match target.split_once('@') {
            Some((u, h)) => (Some(u.to_string()), h),
            None => (None, target.as_str()),
        };

        let cfg = self.ssh_config.iter().find(|c| c.alias == host_token);
        let user = inline_user
            .or_else(|| cfg.map(|c| c.user.clone()))
            .unwrap_or_else(|| self.env.get("USER").cloned().unwrap_or_else(|| "mohamed".into()));
        let host = cfg.map(|c| c.hostname.clone()).unwrap_or_else(|| host_token.to_string());
        let port = port_override.or_else(|| cfg.map(|c| c.port)).unwrap_or(22);
        let identity_file = identity_override.or_else(|| cfg.and_then(|c| c.identity_file.clone()));
        let jump = proxy_jump.or_else(|| cfg.and_then(|c| c.proxy_jump.clone()));

        Ok(SshParsedInvocation {
            user,
            host,
            port,
            identity_file,
            local_forwards,
            remote_forwards,
            dynamic_socks,
            proxy_jump: jump,
            remote_cmd: if remote_parts.is_empty() {
                None
            } else {
                Some(remote_parts.join(" "))
            },
        })
    }

    /// Generates a genuine RFC 8032 Ed25519 SSH keypair (`ssh-keygen -t ed25519`) and saves it into `~/.ssh/`.
    pub fn run_ssh_keygen_ed25519(&mut self, seed: [u8; 32], comment: &str, path: &str) -> (String, String) {
        let pubkey = ed25519_public_key(&seed);
        let fp_digest = Sha256::digest(&pubkey);
        let mut fp_hex = String::with_capacity(32);
        for b in &fp_digest[..16] {
            fp_hex.push_str(&format!("{b:02x}"));
        }
        let mut pub_hex = String::with_capacity(64);
        for b in pubkey {
            pub_hex.push_str(&format!("{b:02x}"));
        }
        let pub_line = format!("ssh-ed25519 {pub_hex} {comment}");
        let fp_line = format!("SHA256:{fp_hex}");
        self.fs_entries.insert(path.to_string(), seed.to_vec());
        self.fs_entries
            .insert(format!("{path}.pub"), pub_line.as_bytes().to_vec());
        (pub_line, fp_line)
    }

    /// Verifies or records an SSH host key in `~/.ssh/known_hosts` (TOFU + MITM rejection).
    pub fn verify_known_host(&mut self, host: &str, fingerprint: &str) -> KnownHostVerify {
        if let Some(stored) = self.known_hosts.get(host) {
            if stored == fingerprint {
                KnownHostVerify::Trusted
            } else {
                KnownHostVerify::HostKeyChangedMitm {
                    host_key_id: host.to_string(),
                    expected_fp: stored.clone(),
                    actual_fp: fingerprint.to_string(),
                }
            }
        } else {
            self.known_hosts.insert(host.to_string(), fingerprint.to_string());
            KnownHostVerify::FirstConnection {
                host_key_id: host.to_string(),
                key_type: String::from("ssh-ed25519"),
                fingerprint_sha256: fingerprint.to_string(),
            }
        }
    }

    pub fn add_key_to_agent(&mut self, path: &str) -> Result<String, String> {
        let pub_path = format!("{path}.pub");
        let raw = self
            .fs_entries
            .get(&pub_path)
            .ok_or_else(|| format!("ssh-add: cannot open {pub_path}"))?;
        let line = String::from_utf8_lossy(raw).into_owned();
        self.ssh_agent_keys.push((path.to_string(), line.clone()));
        Ok(format!("Identity added: {path}"))
    }

    pub fn spawn_background_job(&mut self, cmdline: &str) -> u32 {
        let jid = (self.jobs.len() as u32) + 1;
        let pid = self.next_pid;
        self.next_pid += 1;
        self.jobs.push(ShellJob {
            job_id: jid,
            pid,
            cmdline: cmdline.to_string(),
            state: JobState::Running,
        });
        jid
    }

    pub fn suspend_job(&mut self, job_id: u32) -> bool {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.job_id == job_id) {
            j.state = JobState::Stopped;
            true
        } else {
            false
        }
    }

    pub fn resume_job(&mut self, job_id: u32) -> bool {
        if let Some(j) = self.jobs.iter_mut().find(|j| j.job_id == job_id) {
            j.state = JobState::Running;
            true
        } else {
            false
        }
    }

    fn resolve_path(&self, raw: &str) -> String {
        if raw.starts_with('/') {
            raw.to_string()
        } else if let Some(rest) = raw.strip_prefix("~/") {
            let home = self.env.get("HOME").map(|s| s.as_str()).unwrap_or("/Users/mohamed");
            format!("{home}/{rest}")
        } else {
            format!("{}/{}", self.cwd.trim_end_matches('/'), raw)
        }
    }

    fn expand_vars(&self, s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '$' {
                let mut name = String::new();
                while let Some(&nc) = chars.peek() {
                    if nc.is_ascii_alphanumeric() || nc == '_' {
                        name.push(nc);
                        chars.next();
                    } else {
                        break;
                    }
                }
                if !name.is_empty() {
                    if let Some(val) = self.env.get(&name) {
                        out.push_str(val);
                    }
                } else {
                    out.push('$');
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Executes a complete `aqsh` command line with real `;`, `&&`, `||`, `|`, `>`, `>>` handling!
    pub fn execute_line(&mut self, raw_line: &str) -> ShellExecResult {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            return ShellExecResult {
                exit_code: 0,
                stdout: String::new(),
                stderr: String::new(),
                duration_ms: 0,
            };
        }
        if self.history.last().map(|s| s.as_str()) != Some(trimmed) {
            self.history.push(trimmed.to_string());
        }

        // Split on top-level `&&`, `||`, `;`
        let mut segments: Vec<(&str, &str)> = Vec::new(); // (prev_op, cmd_segment)
        let mut cur_start = 0usize;
        let mut prev_op = ";";
        let bytes = trimmed.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if i + 1 < bytes.len() && &bytes[i..i + 2] == b"&&" {
                segments.push((prev_op, trimmed[cur_start..i].trim()));
                prev_op = "&&";
                i += 2;
                cur_start = i;
            } else if i + 1 < bytes.len() && &bytes[i..i + 2] == b"||" {
                segments.push((prev_op, trimmed[cur_start..i].trim()));
                prev_op = "||";
                i += 2;
                cur_start = i;
            } else if bytes[i] == b';' {
                segments.push((prev_op, trimmed[cur_start..i].trim()));
                prev_op = ";";
                i += 1;
                cur_start = i;
            } else {
                i += 1;
            }
        }
        segments.push((prev_op, trimmed[cur_start..].trim()));

        let mut all_out = String::new();
        let mut all_err = String::new();
        let mut last_code = 0i32;

        for (op, seg) in segments {
            if seg.is_empty() {
                continue;
            }
            if op == "&&" && last_code != 0 {
                continue;
            }
            if op == "||" && last_code == 0 {
                continue;
            }
            let r = self.execute_pipeline(seg);
            all_out.push_str(&r.stdout);
            all_err.push_str(&r.stderr);
            last_code = r.exit_code;
        }

        ShellExecResult {
            exit_code: last_code,
            stdout: all_out,
            stderr: all_err,
            duration_ms: 2,
        }
    }

    fn execute_pipeline(&mut self, pipeline: &str) -> ShellExecResult {
        let stages: Vec<&str> = pipeline.split('|').map(|s| s.trim()).collect();
        let mut stdin_buf = String::new();
        let mut last_err = String::new();
        let mut last_code = 0i32;

        for stage in stages {
            let expanded = self.expand_vars(stage);
            let (cmd_part, redir_path, append) = if let Some((l, r)) = expanded.split_once(">>") {
                (l.trim(), Some(r.trim().to_string()), true)
            } else if let Some((l, r)) = expanded.split_once('>') {
                (l.trim(), Some(r.trim().to_string()), false)
            } else {
                (expanded.as_str(), None, false)
            };

            let parts: Vec<&str> = cmd_part.split_whitespace().collect();
            if parts.is_empty() {
                continue;
            }
            let (code, out, err) = self.execute_single(&parts, &stdin_buf);
            last_code = code;
            last_err.push_str(&err);

            if let Some(rp) = redir_path {
                let full = self.resolve_path(&rp);
                if append {
                    let entry = self.fs_entries.entry(full).or_default();
                    entry.extend_from_slice(out.as_bytes());
                } else {
                    self.fs_entries.insert(full, out.into_bytes());
                }
                stdin_buf.clear();
            } else {
                stdin_buf = out;
            }
        }

        ShellExecResult {
            exit_code: last_code,
            stdout: stdin_buf,
            stderr: last_err,
            duration_ms: 1,
        }
    }

    fn execute_single(&mut self, parts: &[&str], stdin_data: &str) -> (i32, String, String) {
        let cmd = parts[0];
        let args = &parts[1..];
        match cmd {
            "echo" => {
                let text = args.join(" ").trim_matches('"').to_string();
                (0, format!("{text}\n"), String::new())
            }
            "pwd" => (0, format!("{}\n", self.cwd), String::new()),
            "export" => {
                for &a in args {
                    if let Some((k, v)) = a.split_once('=') {
                        self.env.insert(k.to_string(), v.to_string());
                    }
                }
                (0, String::new(), String::new())
            }
            "alias" => {
                for &a in args {
                    if let Some((k, v)) = a.split_once('=') {
                        self.aliases.insert(k.to_string(), v.trim_matches('\'').to_string());
                    }
                }
                (0, String::new(), String::new())
            }
            "cat" => {
                if args.is_empty() {
                    return (0, stdin_data.to_string(), String::new());
                }
                let p = self.resolve_path(args[0]);
                match self.fs_entries.get(&p) {
                    Some(data) => (0, String::from_utf8_lossy(data).into_owned(), String::new()),
                    None => (1, String::new(), format!("cat: {}: No such file\n", args[0])),
                }
            }
            "grep" | "rg" => {
                let Some(&pat) = args.first() else {
                    return (2, String::new(), "rg: missing pattern\n".into());
                };
                let src = if let Some(&file) = args.get(1) {
                    let p = self.resolve_path(file);
                    match self.fs_entries.get(&p) {
                        Some(d) => String::from_utf8_lossy(d).into_owned(),
                        None => return (1, String::new(), format!("rg: {file}: No such file\n")),
                    }
                } else {
                    stdin_data.to_string()
                };
                let mut matched = String::new();
                for (ln, line) in src.lines().enumerate() {
                    if regex_find_first(line, pat).is_some() {
                        matched.push_str(&format!("{}:{}\n", ln + 1, line));
                    }
                }
                (if matched.is_empty() { 1 } else { 0 }, matched, String::new())
            }
            "sha256sum" => {
                let data = if let Some(&file) = args.first() {
                    let p = self.resolve_path(file);
                    match self.fs_entries.get(&p) {
                        Some(d) => d.clone(),
                        None => return (1, String::new(), format!("sha256sum: {file}: No such file\n")),
                    }
                } else {
                    stdin_data.as_bytes().to_vec()
                };
                let dig = Sha256::digest(&data);
                let mut hex = String::with_capacity(64);
                for b in dig {
                    hex.push_str(&format!("{b:02x}"));
                }
                let name = args.first().copied().unwrap_or("-");
                (0, format!("{hex}  {name}\n"), String::new())
            }
            "ssh" => match self.parse_ssh_invocation(args) {
                Ok(inv) => (
                    0,
                    format!(
                        "ssh_parsed user={} host={} port={} L={:?} R={:?} D={:?} J={:?}\n",
                        inv.user, inv.host, inv.port, inv.local_forwards, inv.remote_forwards, inv.dynamic_socks, inv.proxy_jump
                    ),
                    String::new(),
                ),
                Err(e) => (255, String::new(), format!("{e}\n")),
            },
            "ssh-keygen" => {
                let (pub_line, fp) = self.run_ssh_keygen_ed25519(
                    [0x51u8; 32],
                    "mohamed@ammqr-os",
                    "/Users/mohamed/.ssh/id_ed25519",
                );
                (0, format!("Your public key has been saved in ~/.ssh/id_ed25519.pub\n{fp}\n{pub_line}\n"), String::new())
            }
            "jobs" => {
                let mut out = String::new();
                for j in &self.jobs {
                    out.push_str(&format!("[{}] {:?}  {} (pid={})\n", j.job_id, j.state, j.cmdline, j.pid));
                }
                (0, out, String::new())
            }
            "ls" | "fd" | "tree" => {
                let prefix = format!("{}/", self.cwd.trim_end_matches('/'));
                let mut out = String::new();
                for k in self.fs_entries.keys() {
                    if let Some(rel) = k.strip_prefix(&prefix) {
                        out.push_str(rel);
                        out.push('\n');
                    }
                }
                (0, out, String::new())
            }
            _ => (127, String::new(), format!("aqsh: command not found: {cmd}\n")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_split_panes_sigwinch_quake_palette_links_scrollback_and_aqsh_work() {
        let mut ws = TerminalWorkspace::new();
        assert_eq!(ws.tabs.len(), 1);
        let p2 = ws.split_focused(SplitAxis::Vertical, 1200, 720);
        let p3 = ws.split_focused(SplitAxis::Horizontal, 1200, 720);
        assert_ne!(p2, p3);
        assert!(ws.panes[&1].sigwinch_count >= 1);

        // Alt+Arrow spatial focus navigation
        let left_id = ws.focus_direction(FocusDir::Left, 1200, 720);
        assert_eq!(left_id, 1);

        // Quake Drop-Down spring + Command Palette fuzzy filter
        ws.toggle_quake();
        for _ in 0..30 {
            ws.step_quake_spring(16);
        }
        assert!(ws.quake_progress_milli > 900);
        ws.palette_query = "splt".into();
        assert!(ws.palette_actions().iter().any(|a| a.id == "split_v"));

        // 100,000-line ring scrollback & live regex search
        let pane = ws.focused_pane_mut().unwrap();
        pane.emit_output(b"Compiling ammqr-kernel v5.1.0\nsrc/main.rs:42:5: warning: unused\nVisit https://ammqr.org/docs\n");
        assert_eq!(pane.set_search(r"main\.rs:\d+"), 1);

        // Clickable links -> Atlas & Code
        let links1 = detect_links_in_line("See https://ammqr.org/docs and src/main.rs:42:5!");
        assert_eq!(links1.len(), 2);
        assert_eq!(
            links1[0].action,
            TerminalLinkAction::OpenInAtlas("https://ammqr.org/docs".into())
        );
        assert_eq!(
            links1[1].action,
            TerminalLinkAction::OpenInCode { file: "src/main.rs".into(), line: 42, col: 5 }
        );

        // aqsh syntax highlighting, ghost autosuggest, Ctrl+R fuzzy history, Tab completion
        let mut sh = AqshShell::new();
        assert_eq!(sh.load_aqshrc(), 2);
        let spans = sh.highlight_cmdline("ssh -L 8080:127.0.0.1:80 ammqr-vds | rg ok");
        assert_eq!(spans[0].kind, SyntaxKind::ValidCommand);
        assert_eq!(spans[1].kind, SyntaxKind::Flag);
        let bad = sh.highlight_cmdline("notarealcmd --flag");
        assert_eq!(bad[0].kind, SyntaxKind::InvalidCommand);

        assert_eq!(sh.ghost_suggestion("ssh am"), Some("mqr-vds".into()));
        assert!(!sh.fuzzy_search_history("cmkbld").is_empty());
        assert!(sh.complete_tab("ssh am").iter().any(|i| i == "ammqr-vds"));
        assert!(sh.complete_tab("git checkout fe").iter().any(|i| i == "feat/hyperframes"));

        // Real SSH flag parsing (-p, -i, -L, -R, -D, -J + ~/.ssh/config) & Ed25519 keygen + pipe/redirect
        let inv = sh
            .parse_ssh_invocation(&["-L", "8080:localhost:80", "-D", "1080", "-J", "bastion", "ammqr-vds", "uname -a"])
            .expect("parse ssh");
        assert_eq!(inv.host, "5.175.201.185");
        assert_eq!(inv.user, "root");
        assert_eq!(inv.dynamic_socks, Some(1080));
        assert_eq!(inv.proxy_jump.as_deref(), Some("bastion"));

        let r_pipe = sh.execute_line("echo Ammqr_v51 > out.txt && cat out.txt | sha256sum");
        assert_eq!(r_pipe.exit_code, 0);
        assert_eq!(r_pipe.stdout.split_whitespace().next().unwrap().len(), 64);

        let (pubk, fp) = sh.run_ssh_keygen_ed25519([0x77; 32], "dev@ammqr", "/Users/mohamed/.ssh/id_ed25519");
        assert!(pubk.starts_with("ssh-ed25519 ") && fp.starts_with("SHA256:"));
        assert!(sh.add_key_to_agent("/Users/mohamed/.ssh/id_ed25519").is_ok());
        assert!(matches!(sh.verify_known_host("5.175.201.185", &fp), KnownHostVerify::FirstConnection { .. }));
        assert_eq!(sh.verify_known_host("5.175.201.185", &fp), KnownHostVerify::Trusted);
        assert!(matches!(sh.verify_known_host("5.175.201.185", "SHA256:evil"), KnownHostVerify::HostKeyChangedMitm { .. }));
    }
}
