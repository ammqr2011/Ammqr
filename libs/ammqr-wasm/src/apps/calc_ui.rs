// SPDX-License-Identifier: GPL-3.0-only

//! Flagship Ammqr OS Calculator (`calc`) — Windows 11 Fluent × macOS Sequoia Showcase UI.
//!
//! Built directly on top of the pure, GUI-free [`super::calc_engine`] mathematics module:
//! - Dark sapphire-acrylic frosted glass body (`16px` rounded window, `1px` top specular gleam,
//!   native Day & Night/Midnight palettes).
//! - Scrollable `Mono` **History Tape** above a dynamically auto-sized thousands-separated readout
//!   (zero fake seeded history on boot) + one-click Copy pill with toast.
//! - Tactile 3-tier glass key hierarchy (matte slate digits `#1A2234`, sapphire operators `#24324D`,
//!   smoked-glass function keys) + electric-glacier `#0A84FF -> #06B6D4` `=` key with hover
//!   refraction glow and `0.96x` spring press physics.
//! - 4 Complete Modes: `Standard`, `Scientific` (`Rad/Deg`, `2nd`, `sin/cos/tan`, `ln/log`, `xⁿ`,
//!   `√`, `π`, `e`, `n!`, `d/dx`, `∫`), `Programmer` (`HEX/DEC/OCT/BIN`, `QWORD/DWORD/WORD/BYTE`,
//!   bitwise ops, clickable 64-bit matrix), and `Graph & Convert` (editable `f(x)` 60 FPS glowing
//!   cyan curve with hover `(x, y)` crosshair + Length / Data / Temperature / Time converters).

use crate::app_registry::{AppId, app_display_name};
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_squircle_icon, draw_aa_line, draw_aa_line_clipped,
    draw_rounded_border, draw_subtle_shadow, draw_sym_backspace, draw_sym_copy, draw_sym_swap_h,
    fill_aa_circle, fill_rect_alpha, fill_rounded_gradient_rect, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;

use super::calc_engine::{
    self, AngleMode, Compiled, GraphView, UnitCategory, WordSize, auto_close_parens,
    comma_is_arg_separator, compile, convert, evaluate, format_expr_pretty, format_in_base,
    format_number, group_digits, group_thousands, negate_last, nice_step, prog_eval, to_bases,
    toggle_bit, units,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcMode {
    Standard = 0,
    Scientific = 1,
    Programmer = 2,
    GraphConvert = 3,
}

impl CalcMode {
    pub const ALL: [CalcMode; 4] = [
        Self::Standard,
        Self::Scientific,
        Self::Programmer,
        Self::GraphConvert,
    ];

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Scientific,
            2 => Self::Programmer,
            3 => Self::GraphConvert,
            _ => Self::Standard,
        }
    }

    pub fn label(self, tr: bool) -> &'static str {
        match (self, tr) {
            (Self::Standard, false) => "Standard",
            (Self::Standard, true) => "Standart",
            (Self::Scientific, false) => "Scientific",
            (Self::Scientific, true) => "Bilimsel",
            (Self::Programmer, false) => "Programmer",
            (Self::Programmer, true) => "Programcı",
            (Self::GraphConvert, false) => "Graph & Convert",
            (Self::GraphConvert, true) => "Grafik & Dönüştür",
        }
    }
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub raw_expr: String,
    pub pretty_expr: String,
    pub canon_result: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyTier {
    Digit,
    Operator,
    Function,
    Equals,
    ActiveToggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GraphFocus {
    FunctionExpr,
    ConverterInput,
}

const GRAPH_PRESETS: [&str; 4] = [
    "sin(x) + 0.35*cos(3*x)",
    "0.25*x^2 - 2",
    "sin(2*x)/(x + 0.0001)",
    "cos(x)*exp(-0.18*x)",
];

pub struct CalcClickOutcome {
    pub toast: Option<String>,
    pub copy_text: Option<String>,
}

pub struct CalculatorUiState {
    pub mode: CalcMode,
    // Standard & Scientific expression / display state (zero fake seeded history!)
    pub expr: String,
    pub result_canon: String,
    pub error_msg: Option<(calc_engine::CalcError, String)>,
    pub just_evaluated: bool,
    pub history: Vec<HistoryEntry>,
    pub tape_scroll: usize,
    pub angle_mode: AngleMode,
    pub sci_second: bool,

    // Programmer state
    pub prog_expr: String,
    pub prog_val: u64,
    pub prog_base: u32, // 16, 10, 8, 2
    pub prog_word: WordSize,
    pub prog_error: Option<calc_engine::CalcError>,
    pub prog_just_eval: bool,

    // Graph & Convert state
    pub graph_expr: String,
    pub graph_compiled: Option<Compiled>,
    pub graph_err: Option<calc_engine::CalcError>,
    pub graph_view: GraphView,
    pub graph_preset_idx: usize,
    graph_focus: GraphFocus,
    graph_dragging: bool,
    graph_drag_last: (i32, i32),

    // Unit Converter state
    pub conv_cat: UnitCategory,
    pub conv_from: usize,
    pub conv_to: usize,
    pub conv_input: String,
    pub conv_pick_to: bool,

    // Spring press physics (`0.96x` scale)
    pressed_key_id: Option<u16>,
    press_ms_left: u32,
    held_key_id: Option<u16>,
}

impl Default for CalculatorUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl CalculatorUiState {
    pub fn new() -> Self {
        let init_fn = GRAPH_PRESETS[0].to_string();
        let compiled = compile(&init_fn).ok();
        Self {
            mode: CalcMode::Standard,
            expr: String::new(),
            result_canon: "0".into(),
            error_msg: None,
            just_evaluated: false,
            history: Vec::new(), // ZERO fake seeded history on boot!
            tape_scroll: 0,
            angle_mode: AngleMode::Deg,
            sci_second: false,

            prog_expr: String::new(),
            prog_val: 0,
            prog_base: 16,
            prog_word: WordSize::Qword,
            prog_error: None,
            prog_just_eval: false,

            graph_expr: init_fn,
            graph_compiled: compiled,
            graph_err: None,
            graph_view: GraphView { cx: 0.0, cy: 0.0, scale: 38.0 },
            graph_preset_idx: 0,
            graph_focus: GraphFocus::FunctionExpr,
            graph_dragging: false,
            graph_drag_last: (0, 0),

            conv_cat: UnitCategory::Data,
            conv_from: 6, // MiB
            conv_to: 7,   // GiB
            conv_input: "1024".into(),
            conv_pick_to: false,

            pressed_key_id: None,
            press_ms_left: 0,
            held_key_id: None,
        }
    }

    pub fn tick(&mut self, dt_ms: u32) {
        if self.press_ms_left > 0 && self.held_key_id.is_none() {
            self.press_ms_left = self.press_ms_left.saturating_sub(dt_ms);
            if self.press_ms_left == 0 {
                self.pressed_key_id = None;
            }
        }
    }

    fn trigger_press(&mut self, id: u16, hold: bool) {
        self.pressed_key_id = Some(id);
        self.press_ms_left = 150;
        if hold {
            self.held_key_id = Some(id);
        }
    }

    pub fn on_mouse_up(&mut self) {
        self.held_key_id = None;
        self.graph_dragging = false;
    }

    pub fn on_mouse_move(&mut self, rx: i32, ry: i32) {
        if self.graph_dragging && self.mode == CalcMode::GraphConvert {
            let dx = rx - self.graph_drag_last.0;
            let dy = ry - self.graph_drag_last.1;
            self.graph_drag_last = (rx, ry);
            let s = self.graph_view.scale.max(1.0);
            self.graph_view.cx -= (dx as f64) / s;
            self.graph_view.cy += (dy as f64) / s;
        }
    }

    pub fn set_from_pulse(&mut self, expr: &str, result_val: i64) {
        self.mode = CalcMode::Standard;
        self.expr = expr.to_string();
        if let Ok(v) = evaluate(&auto_close_parens(expr), self.angle_mode) {
            self.result_canon = format_number(v);
        } else {
            self.result_canon = result_val.to_string();
        }
        self.error_msg = None;
        self.just_evaluated = true;
    }

    /// Current plain copyable text for `Cmd/Ctrl+C` or `[Copy]`.
    pub fn copyable_result(&self, tr: bool) -> String {
        match self.mode {
            CalcMode::Standard | CalcMode::Scientific => {
                group_thousands(&self.result_canon, tr)
            }
            CalcMode::Programmer => format_in_base(self.prog_val, self.prog_base, self.prog_word),
            CalcMode::GraphConvert => self.converted_value_canon().unwrap_or_else(|| "0".into()),
        }
    }

    pub fn paste_text(&mut self, text: &str) {
        match self.mode {
            CalcMode::Standard | CalcMode::Scientific => {
                if self.just_evaluated {
                    self.expr.clear();
                    self.just_evaluated = false;
                }
                for c in text.chars().take(96) {
                    if !c.is_control() && c != '\n' && c != '\r' {
                        self.expr.push(c);
                    }
                }
                self.refresh_live_preview();
            }
            CalcMode::Programmer => {
                for c in text.chars().take(64) {
                    if c.is_ascii_alphanumeric()
                        || matches!(c, '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '~' | '<' | '>' | '(' | ')' | ' ')
                    {
                        self.prog_expr.push(c.to_ascii_uppercase());
                    }
                }
                self.refresh_prog_preview();
            }
            CalcMode::GraphConvert => match self.graph_focus {
                GraphFocus::FunctionExpr => {
                    for c in text.chars().take(64) {
                        if !c.is_control() {
                            self.graph_expr.push(c);
                        }
                    }
                    self.recompile_graph();
                }
                GraphFocus::ConverterInput => {
                    self.conv_input.clear();
                    for c in text.chars().take(24) {
                        if c.is_ascii_digit() || c == '.' || c == '-' {
                            self.conv_input.push(c);
                        }
                    }
                }
            },
        }
    }

    fn refresh_live_preview(&mut self) {
        self.error_msg = None;
        let trimmed = self.expr.trim();
        if trimmed.is_empty() {
            self.result_canon = "0".into();
            return;
        }
        if calc_engine::is_plain_number(trimmed) {
            self.result_canon = trimmed.to_string();
            return;
        }
        let closed = auto_close_parens(trimmed);
        if let Ok(v) = evaluate(&closed, self.angle_mode) {
            self.result_canon = format_number(v);
        }
    }

    pub fn commit_equals(&mut self, tr: bool) {
        let trimmed = self.expr.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let closed = auto_close_parens(&trimmed);
        match evaluate(&closed, self.angle_mode) {
            Ok(v) => {
                let canon = format_number(v);
                let pretty = format_expr_pretty(&closed, tr);
                self.history.insert(
                    0,
                    HistoryEntry {
                        raw_expr: closed,
                        pretty_expr: pretty,
                        canon_result: canon.clone(),
                    },
                );
                if self.history.len() > 48 {
                    self.history.truncate(48);
                }
                self.tape_scroll = 0;
                self.result_canon = canon.clone();
                self.expr = canon;
                self.error_msg = None;
                self.just_evaluated = true;
            }
            Err(e) => {
                let msg = e.message(tr);
                self.error_msg = Some((e, msg));
            }
        }
    }

    fn push_token(&mut self, tok: &str, is_operator: bool) {
        self.error_msg = None;
        if self.just_evaluated {
            self.just_evaluated = false;
            if !is_operator {
                self.expr.clear();
            }
        }
        if self.expr.chars().count() < 120 {
            self.expr.push_str(tok);
            self.refresh_live_preview();
        }
    }

    fn push_digit_or_dot(&mut self, ch: char) {
        self.error_msg = None;
        if self.just_evaluated {
            self.expr.clear();
            self.just_evaluated = false;
        }
        if ch == '.' {
            // Prevent duplicate decimal point in the current trailing number token
            let tail: String = self
                .expr
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect();
            if tail.contains('.') {
                return;
            }
            if tail.is_empty() {
                self.expr.push('0');
            }
        }
        if self.expr.chars().count() < 120 {
            self.expr.push(ch);
            self.refresh_live_preview();
        }
    }

    fn clear_all(&mut self) {
        self.expr.clear();
        self.result_canon = "0".into();
        self.error_msg = None;
        self.just_evaluated = false;
    }

    fn backspace(&mut self) {
        self.error_msg = None;
        if self.just_evaluated {
            self.just_evaluated = false;
        }
        self.expr.pop();
        self.refresh_live_preview();
    }

    fn refresh_prog_preview(&mut self) {
        self.prog_error = None;
        let t = self.prog_expr.trim();
        if t.is_empty() {
            self.prog_val = 0;
            return;
        }
        let closed = auto_close_parens(t);
        if let Ok(v) = prog_eval(&closed, self.prog_base, self.prog_word) {
            self.prog_val = v;
        }
    }

    fn commit_prog_equals(&mut self) {
        let t = self.prog_expr.trim().to_string();
        if t.is_empty() {
            return;
        }
        let closed = auto_close_parens(&t);
        match prog_eval(&closed, self.prog_base, self.prog_word) {
            Ok(v) => {
                self.prog_val = v;
                self.prog_expr = format_in_base(v, self.prog_base, self.prog_word);
                self.prog_error = None;
                self.prog_just_eval = true;
            }
            Err(e) => {
                self.prog_error = Some(e);
            }
        }
    }

    fn switch_prog_base(&mut self, new_base: u32) {
        if self.prog_base == new_base {
            return;
        }
        self.prog_base = new_base;
        self.prog_val &= self.prog_word.mask();
        self.prog_expr = if self.prog_val == 0 {
            String::new()
        } else {
            format_in_base(self.prog_val, new_base, self.prog_word)
        };
        self.prog_error = None;
        self.prog_just_eval = true;
    }

    fn switch_prog_word(&mut self, new_word: WordSize) {
        self.prog_word = new_word;
        self.prog_val &= new_word.mask();
        if self.prog_just_eval && self.prog_val != 0 {
            self.prog_expr = format_in_base(self.prog_val, self.prog_base, new_word);
        } else {
            self.refresh_prog_preview();
        }
    }

    pub fn recompile_graph(&mut self) {
        let closed = auto_close_parens(self.graph_expr.trim());
        match compile(&closed) {
            Ok(c) => {
                self.graph_compiled = Some(c);
                self.graph_err = None;
            }
            Err(e) => {
                self.graph_compiled = None;
                self.graph_err = Some(e);
            }
        }
    }

    fn converted_value_canon(&self) -> Option<String> {
        let v: f64 = self.conv_input.trim().parse().ok()?;
        let out = convert(self.conv_cat, self.conv_from, self.conv_to, v).ok()?;
        Some(format_number(out))
    }

    // =========================================================================
    // SHARED GEOMETRY HELPERS (100% SYNCHRONIZED DRAW & HIT-TESTING)
    // =========================================================================

    #[inline]
    fn mode_bar_rect(ww: i32) -> (i32, i32, i32, i32) {
        (16, 47, (ww - 32).max(260), 30)
    }

    #[inline]
    fn std_display_rect(ww: i32, wh: i32, sci: bool) -> (i32, i32, i32, i32) {
        let h = if sci {
            ((wh - 86) * 26 / 100).clamp(100, 148)
        } else {
            ((wh - 86) * 29 / 100).clamp(112, 168)
        };
        (16, 84, (ww - 32).max(260), h)
    }

    #[inline]
    #[allow(clippy::type_complexity)]
    fn graph_stage_rects(ww: i32, wh: i32) -> ((i32, i32, i32, i32), (i32, i32, i32, i32), (i32, i32, i32, i32)) {
        let w = (ww - 32).max(260);
        let fx_bar = (16, 84, w, 32);
        let conv_h = 148;
        let conv_y = wh - 12 - conv_h;
        let plot_y = 122;
        let plot_h = (conv_y - 8 - plot_y).max(140);
        let plot = (16, plot_y, w, plot_h);
        let conv = (16, conv_y, w, conv_h);
        (fx_bar, plot, conv)
    }

    // =========================================================================
    // RENDERING — SAPPHIRE ACRYLIC GLASS & 3-TIER TACTILE KEY HIERARCHY
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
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
        locale: usize,
    ) {
        let tr = locale == 1;
        let is_light = pal.is_light;

        // 1. Rich Sapphire-Acrylic Frosted Body Wash + 1px Bright Top Specular Refraction
        let body_tint = if is_light {
            0xF3F7FD
        } else if pal.is_oled {
            0x070B14
        } else {
            0x0C1324
        };
        fill_rounded_rect(fb, wx + 1, wy + 1, ww - 2, wh - 2, pal.radius, body_tint, if is_light { 198 } else { 208 });
        // Bright 1px top specular refraction gleam inside the 16px rounded top edge
        fill_rect_alpha(
            fb,
            wx + 16,
            wy + 1,
            (ww - 32).max(24),
            1,
            if is_light { 0xFFFFFF } else { 0xBAE6FD },
            if is_light { 225 } else { 92 },
        );

        // 2. Clean Sequoia/Fluent Titlebar (`42px`)
        let title = app_display_name(AppId::LedgerCalc, tr);
        blit_squircle_icon(fb, wx + 82, wy + 12, 18, 4.5, atlas, AppId::LedgerCalc.icon_idx(), atlas_ready, pal.card_border, 40);
        text.draw_clipped(
            fb,
            FontKind::SansSemiBold,
            13,
            wx + 108,
            wy + 14,
            wx + ww - 130,
            title,
            pal.ink_primary,
            252,
        );
        // Subtle right header mode/status badge
        let hdr_badge = match self.mode {
            CalcMode::Scientific => match self.angle_mode {
                AngleMode::Deg => "DEG",
                AngleMode::Rad => "RAD",
            },
            CalcMode::GraphConvert => "RAD",
            CalcMode::Programmer => self.prog_word.label(),
            CalcMode::Standard => {
                if self.history.is_empty() {
                    "64-bit IEEE"
                } else {
                    ""
                }
            }
        };
        if !hdr_badge.is_empty() {
            let bw = text.measure(FontKind::MonoMedium, 10, hdr_badge) + 16;
            let bx = wx + ww - 16 - bw;
            fill_rounded_rect(fb, bx, wy + 11, bw, 20, 6.0, if is_light { 0xE2ECF8 } else { 0x172238 }, 235);
            draw_rounded_border(fb, bx, wy + 11, bw, 20, 6.0, if is_light { 0xCBD5E1 } else { 0x334155 }, 110);
            text.draw(fb, FontKind::MonoMedium, 10, bx + 8, wy + 16, hdr_badge, if is_light { 0x0369A1 } else { 0x38BDF8 }, 248);
        }
        fill_rect_alpha(fb, wx + 1, wy + 41, ww - 2, 1, pal.divider, pal.divider_alpha);

        // 3. Smooth Top 4-Mode Segmented Switcher
        self.draw_mode_switcher(fb, text, pal, wx, wy, ww, mx, my, tr);

        // 4. Active Mode Stage
        match self.mode {
            CalcMode::Standard => self.draw_standard_mode(fb, text, pal, wx, wy, ww, wh, mx, my, tr),
            CalcMode::Scientific => self.draw_scientific_mode(fb, text, pal, wx, wy, ww, wh, mx, my, tr),
            CalcMode::Programmer => self.draw_programmer_mode(fb, text, pal, wx, wy, ww, wh, mx, my, tr),
            CalcMode::GraphConvert => self.draw_graph_convert_mode(fb, text, pal, wx, wy, ww, wh, mx, my, tr),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_mode_switcher(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        mx: i32,
        my: i32,
        tr: bool,
    ) {
        let (rx, ry, rw, rh) = Self::mode_bar_rect(ww);
        let x = wx + rx;
        let y = wy + ry;
        let is_light = pal.is_light;
        let track_bg = if is_light { 0xE4ECF7 } else { 0x090F1D };
        fill_rounded_rect(fb, x, y, rw, rh, 9.0, track_bg, 244);
        draw_rounded_border(fb, x, y, rw, rh, 9.0, if is_light { 0xCBD5E1 } else { 0x263552 }, if is_light { 160 } else { 120 });

        let inner_w = rw - 6;
        for (i, m) in CalcMode::ALL.iter().enumerate() {
            let sx = x + 3 + (i as i32 * inner_w) / 4;
            let ex = x + 3 + ((i as i32 + 1) * inner_w) / 4;
            let sw = (ex - sx).max(24);
            let active = self.mode == *m;
            let hov = !active && (sx..ex).contains(&mx) && (y..=y + rh).contains(&my);
            if active {
                let pill_bg = if is_light { 0xFFFFFF } else { 0x1E2B45 };
                fill_rounded_rect(fb, sx, y + 2, sw, rh - 4, 7.0, pill_bg, 252);
                draw_rounded_border(
                    fb,
                    sx,
                    y + 2,
                    sw,
                    rh - 4,
                    7.0,
                    if is_light { 0x0A84FF } else { 0x38BDF8 },
                    if is_light { 125 } else { 135 },
                );
                fill_rect_alpha(fb, sx + 8, y + 3, (sw - 16).max(4), 1, 0xFFFFFF, if is_light { 180 } else { 48 });
            } else if hov {
                fill_rounded_rect(fb, sx, y + 2, sw, rh - 4, 7.0, if is_light { 0xF1F5F9 } else { 0x151F33 }, 195);
            }
            let lbl = m.label(tr);
            let fk = if active { FontKind::SansSemiBold } else { FontKind::SansMedium };
            let lw = text.measure(fk, 11, lbl);
            let fg = if active {
                if is_light { 0x0F172A } else { 0xF8FAFC }
            } else if hov {
                pal.ink_primary
            } else {
                pal.ink_secondary
            };
            text.draw_clipped(
                fb,
                fk,
                11,
                sx + ((sw - lw) / 2).max(4),
                y + (rh - 13) / 2,
                sx + sw - 3,
                lbl,
                fg,
                252,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_display_well(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tr: bool,
        sci: bool,
    ) {
        let (drx, dry, drw, drh) = Self::std_display_rect(ww, wh, sci);
        let dx = wx + drx;
        let dy = wy + dry;
        let is_light = pal.is_light;

        // Deep Sapphire Display Well
        let well_bg = if is_light { 0xFFFFFF } else { 0x080D1A };
        let well_rim = if is_light { 0xCBD5E1 } else { 0x243452 };
        fill_rounded_rect(fb, dx, dy, drw, drh, 13.0, well_bg, if is_light { 252 } else { 242 });
        draw_rounded_border(fb, dx, dy, drw, drh, 13.0, well_rim, if is_light { 180 } else { 135 });
        fill_rect_alpha(fb, dx + 14, dy + 1, (drw - 28).max(8), 1, 0xFFFFFF, if is_light { 220 } else { 32 });

        // Top-left utility pills inside Display Well: `[Copy]` + `[RAD/DEG]` (in Sci) + `[Clear Tape]`
        let mut pill_x = dx + 12;
        let pill_y = dy + 9;
        let copy_lbl = if tr { "Kopyala" } else { "Copy" };
        let copy_w = text.measure(FontKind::SansMedium, 10, copy_lbl) + 26;
        let copy_hov = (pill_x..=pill_x + copy_w).contains(&mx) && (pill_y..=pill_y + 22).contains(&my);
        fill_rounded_rect(
            fb,
            pill_x,
            pill_y,
            copy_w,
            22,
            6.0,
            if copy_hov {
                if is_light { 0xE2ECF8 } else { 0x1D2B45 }
            } else if is_light {
                0xF1F5F9
            } else {
                0x121B2E
            },
            240,
        );
        draw_rounded_border(fb, pill_x, pill_y, copy_w, 22, 6.0, well_rim, 120);
        let cp_col = if copy_hov {
            if is_light { 0x0284C7 } else { 0x38BDF8 }
        } else {
            pal.ink_secondary
        };
        draw_sym_copy(fb, (pill_x + 11) as f32, (pill_y + 11) as f32, cp_col, 240);
        text.draw(fb, FontKind::SansMedium, 10, pill_x + 20, pill_y + 5, copy_lbl, cp_col, 248);
        pill_x += copy_w + 6;

        if sci {
            let ang_lbl = match self.angle_mode {
                AngleMode::Deg => "DEG",
                AngleMode::Rad => "RAD",
            };
            let aw = 40;
            let ahov = (pill_x..=pill_x + aw).contains(&mx) && (pill_y..=pill_y + 22).contains(&my);
            fill_rounded_rect(
                fb,
                pill_x,
                pill_y,
                aw,
                22,
                6.0,
                if ahov { 0x0A84FF } else if is_light { 0xE0F2FE } else { 0x152744 },
                242,
            );
            draw_rounded_border(fb, pill_x, pill_y, aw, 22, 6.0, 0x0A84FF, 150);
            let tw = text.measure(FontKind::MonoMedium, 10, ang_lbl);
            text.draw(
                fb,
                FontKind::MonoMedium,
                10,
                pill_x + (aw - tw) / 2,
                pill_y + 6,
                ang_lbl,
                if ahov { 0xFFFFFF } else if is_light { 0x0369A1 } else { 0x38BDF8 },
                252,
            );
            pill_x += aw + 6;
        }

        if !self.history.is_empty() {
            let clr_lbl = if tr { "Geçmişi Sil" } else { "Clear Tape" };
            let cw = text.measure(FontKind::SansMedium, 10, clr_lbl) + 14;
            let chov = (pill_x..=pill_x + cw).contains(&mx) && (pill_y..=pill_y + 22).contains(&my);
            fill_rounded_rect(
                fb,
                pill_x,
                pill_y,
                cw,
                22,
                6.0,
                if chov {
                    if is_light { 0xFEE2E2 } else { 0x2C1623 }
                } else if is_light {
                    0xF1F5F9
                } else {
                    0x121B2E
                },
                232,
            );
            text.draw(
                fb,
                FontKind::SansMedium,
                10,
                pill_x + 7,
                pill_y + 5,
                clr_lbl,
                if chov { pal.status_red } else { pal.ink_tertiary },
                238,
            );
            pill_x += cw + 8;
        }

        // Scrollable `Mono` History Tape in the upper portion of the Display Well (right-aligned)
        let tape_max_rows = if drh >= 132 { 3usize } else { 2usize };
        let tape_left_min = pill_x + 8;
        let right_edge = dx + drw - 16;
        if !self.history.is_empty() {
            let max_sc = self.history.len().saturating_sub(tape_max_rows);
            let sc = self.tape_scroll.min(max_sc);
            let vis: Vec<(usize, &HistoryEntry)> = self
                .history
                .iter()
                .enumerate()
                .skip(sc)
                .take(tape_max_rows)
                .collect();
            // Render oldest-of-slice at top, newest right above the active expression!
            for (slot, &( idx, entry)) in vis.iter().rev().enumerate() {
                let row_y = dy + 8 + (slot as i32) * 18;
                let line = format!("{} = {}", entry.pretty_expr, group_thousands(&entry.canon_result, tr));
                let lw = text.measure(FontKind::MonoRegular, 11, &line);
                let lx = (right_edge - lw).max(tape_left_min);
                let row_hov = (lx - 6..=right_edge + 4).contains(&mx) && (row_y - 1..=row_y + 16).contains(&my);
                if row_hov {
                    fill_rounded_rect(
                        fb,
                        lx - 6,
                        row_y - 1,
                        (right_edge - lx + 10).max(24),
                        17,
                        5.0,
                        if is_light { 0xE2ECF8 } else { 0x1A2742 },
                        220,
                    );
                }
                let _ = idx;
                text.draw_clipped(
                    fb,
                    FontKind::MonoRegular,
                    11,
                    lx,
                    row_y + 2,
                    right_edge,
                    &line,
                    if row_hov {
                        if is_light { 0x0284C7 } else { 0x38BDF8 }
                    } else {
                        pal.ink_secondary
                    },
                    if row_hov { 252 } else { 218 },
                );
            }
            if self.history.len() > tape_max_rows {
                let track_h = (tape_max_rows as i32) * 18;
                let thumb_h = ((track_h * tape_max_rows as i32) / (self.history.len() as i32)).clamp(10, track_h);
                let thumb_y = dy + 8 + ((track_h - thumb_h) * (sc as i32)) / (max_sc.max(1) as i32);
                fill_rounded_rect(fb, dx + drw - 6, thumb_y, 3, thumb_h, 1.5, 0x38BDF8, 165);
            }
        }

        // Active Expression Line right above the big result readout
        let expr_y = dy + drh - 60;
        let expr_shown = if self.expr.trim().is_empty() || self.just_evaluated {
            String::new()
        } else {
            format_expr_pretty(&self.expr, tr)
        };
        if !expr_shown.is_empty() {
            let ew = text.measure(FontKind::MonoRegular, 13, &expr_shown);
            let ex = (right_edge - ew).max(dx + 14);
            text.draw_clipped(
                fb,
                FontKind::MonoRegular,
                13,
                ex,
                expr_y,
                right_edge,
                &expr_shown,
                if is_light { 0x475569 } else { 0x93C5FD },
                238,
            );
        }

        // Large Dynamically Auto-Sized Thousands-Separated Result Readout
        let (main_str, main_col, is_err) = if let Some((_, ref emsg)) = self.error_msg {
            (emsg.clone(), pal.status_red, true)
        } else {
            (group_thousands(&self.result_canon, tr), pal.ink_primary, false)
        };
        let avail_w = (drw - 30).max(120);
        let font_kind = if is_err { FontKind::SansSemiBold } else { FontKind::MonoMedium };
        let mut chosen_sz: u16 = if sci { 32 } else { 36 };
        for &cand in &[36u16, 32, 28, 24, 20, 17, 14] {
            if sci && cand > 32 {
                continue;
            }
            if text.measure(font_kind, cand, &main_str) <= avail_w {
                chosen_sz = cand;
                break;
            }
            chosen_sz = 14;
        }
        let mw = text.measure(font_kind, chosen_sz, &main_str);
        let rx_num = (right_edge - mw).max(dx + 14);
        let ry_num = dy + drh - (chosen_sz as i32) - 10;
        text.draw_clipped(fb, font_kind, chosen_sz, rx_num, ry_num, right_edge + 2, &main_str, main_col, 255);
    }

    /// Renders a single tactile 3-tier glass keycap with hover light, specular top rim,
    /// electric-glacier gradient on `=`, and `0.96x` spring press scaling.
    #[allow(clippy::too_many_arguments)]
    fn draw_tactile_key(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        key_id: u16,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        label: &str,
        tier: KeyTier,
        enabled: bool,
        mx: i32,
        my: i32,
    ) {
        let is_light = pal.is_light;
        let hovered = enabled && (x..=x + w).contains(&mx) && (y..=y + h).contains(&my);
        let press_t = if self.held_key_id == Some(key_id) {
            1.0f32
        } else if self.pressed_key_id == Some(key_id) && self.press_ms_left > 0 {
            (self.press_ms_left as f32 / 150.0).clamp(0.0, 1.0)
        } else {
            0.0
        };

        // 0.96x spring press scale around key center
        let scale = 1.0 - 0.04 * press_t;
        let sw = ((w as f32) * scale).round() as i32;
        let sh = ((h as f32) * scale).round() as i32;
        let sx = x + (w - sw) / 2;
        let sy = y + (h - sh) / 2;
        let rad = 10.0f32;

        if tier == KeyTier::Equals {
            // Electric-glacier gradient `#0A84FF -> #06B6D4` + hover refraction glow!
            if hovered {
                draw_subtle_shadow(fb, sx, sy, sw, sh, rad, 11, 2, 110.0);
                draw_rounded_border(fb, sx - 1, sy - 1, sw + 2, sh + 2, rad + 1.0, 0x38BDF8, 155);
            } else {
                draw_subtle_shadow(fb, sx, sy, sw, sh, rad, 7, 2, 72.0);
            }
            let c_a = if hovered { 0x1E92FF } else { 0x0A84FF };
            let c_b = if hovered { 0x14C8E5 } else { 0x06B6D4 };
            fill_rounded_gradient_rect(fb, sx, sy, sw, sh, rad, c_a, c_b, 255, if hovered { 115 } else { 78 });
            draw_rounded_border(fb, sx, sy, sw, sh, rad, 0xE0F2FE, if hovered { 165 } else { 96 });
            Self::draw_key_glyph(fb, text, sx, sy, sw, sh, label, 0xFFFFFF, 255);
            return;
        }

        let (bg, alpha, rim, rim_a, fg) = match (tier, is_light) {
            // Tier 1: Digit keys — matte dark slate glass `#1A2234` in dark / crisp porcelain in Day
            (KeyTier::Digit, false) => (
                if hovered { 0x232E46 } else { 0x1A2234 },
                if enabled { 246 } else { 115 },
                if hovered { 0x475B82 } else { 0x2B3752 },
                if hovered { 175 } else { 115 },
                if enabled { 0xF8FAFC } else { 0x475569 },
            ),
            (KeyTier::Digit, true) => (
                if hovered { 0xF1F6FD } else { 0xFFFFFF },
                if enabled { 252 } else { 140 },
                if hovered { 0x93C5FD } else { 0xCBD5E1 },
                if hovered { 210 } else { 170 },
                if enabled { 0x0F172A } else { 0x94A3B8 },
            ),
            // Tier 2: Operator keys (`÷`, `×`, `−`, `+`) — cool sapphire glass `#24324D`
            (KeyTier::Operator, false) => (
                if hovered { 0x2F4164 } else { 0x24324D },
                248,
                if hovered { 0x60A5FA } else { 0x394E75 },
                if hovered { 185 } else { 135 },
                0xE0F2FE,
            ),
            (KeyTier::Operator, true) => (
                if hovered { 0xD2E4FA } else { 0xE1ECF9 },
                250,
                if hovered { 0x60A5FA } else { 0xB6CEF0 },
                195,
                0x0369A1,
            ),
            // Active state toggle key (`DEG/RAD`, `2nd`)
            (KeyTier::ActiveToggle, false) => (
                if hovered { 0x1F3A63 } else { 0x172D4F },
                246,
                0x38BDF8,
                195,
                0x38BDF8,
            ),
            (KeyTier::ActiveToggle, true) => (
                if hovered { 0xBAE6FD } else { 0xE0F2FE },
                250,
                0x0284C7,
                195,
                0x0369A1,
            ),
            // Tier 3: Top / Function keys (`AC`, `±`, `%`, `⌫`, sci, bitwise) — smoked glass
            (KeyTier::Function, false) => (
                if hovered { 0x1C263B } else { 0x121928 },
                if enabled { 216 } else { 108 },
                if hovered { 0x3E5278 } else { 0x232F47 },
                if hovered { 165 } else { 110 },
                if !enabled {
                    0x475569
                } else if label == "AC" || label == "C" {
                    0xFCA5A5
                } else {
                    0xCBD5E1
                },
            ),
            (KeyTier::Function, true) => (
                if hovered { 0xDCE6F4 } else { 0xE8EFF8 },
                if enabled { 236 } else { 135 },
                if hovered { 0x94A3B8 } else { 0xCBD5E1 },
                175,
                if !enabled {
                    0x94A3B8
                } else if label == "AC" || label == "C" {
                    0xDC2626
                } else {
                    0x334155
                },
            ),
            (KeyTier::Equals, _) => unreachable!(),
        };

        fill_rounded_rect(fb, sx, sy, sw, sh, rad, bg, alpha);
        draw_rounded_border(fb, sx, sy, sw, sh, rad, rim, rim_a);
        if enabled {
            // Subtle top 1px glass specular bevel
            fill_rect_alpha(
                fb,
                sx + 8,
                sy + 1,
                (sw - 16).max(4),
                1,
                0xFFFFFF,
                if is_light { 210 } else if hovered { 54 } else { 26 },
            );
        }
        Self::draw_key_glyph(fb, text, sx, sy, sw, sh, label, fg, if enabled { 252 } else { 135 });
    }

    /// Renders razor-sharp vector SDF math symbols (`⌫`, `÷`, `×`, `−`, `+`, `=`, `±`, `√`, `∫`,
    /// `xⁿ`, `x²`) and GPOS-kerned text labels so zero missing-glyph fallback dots ever appear.
    #[allow(clippy::too_many_arguments)]
    fn draw_key_glyph(
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        label: &str,
        fg: u32,
        alpha: u8,
    ) {
        let cx = x as f32 + w as f32 * 0.5;
        let cy = y as f32 + h as f32 * 0.5;
        match label {
            "⌫" => draw_sym_backspace(fb, cx, cy, fg, alpha),
            "÷" => {
                draw_aa_line(fb, cx - 5.5, cy, cx + 5.5, cy, 0.95, fg, alpha);
                fill_aa_circle(fb, cx, cy - 4.2, 1.35, fg, alpha);
                fill_aa_circle(fb, cx, cy + 4.2, 1.35, fg, alpha);
            }
            "×" => {
                draw_aa_line(fb, cx - 4.4, cy - 4.4, cx + 4.4, cy + 4.4, 0.95, fg, alpha);
                draw_aa_line(fb, cx + 4.4, cy - 4.4, cx - 4.4, cy + 4.4, 0.95, fg, alpha);
            }
            "−" => {
                draw_aa_line(fb, cx - 5.2, cy, cx + 5.2, cy, 0.95, fg, alpha);
            }
            "+" => {
                draw_aa_line(fb, cx - 5.2, cy, cx + 5.2, cy, 0.95, fg, alpha);
                draw_aa_line(fb, cx, cy - 5.2, cx, cy + 5.2, 0.95, fg, alpha);
            }
            "=" => {
                draw_aa_line(fb, cx - 5.5, cy - 2.6, cx + 5.5, cy - 2.6, 1.05, fg, alpha);
                draw_aa_line(fb, cx - 5.5, cy + 2.6, cx + 5.5, cy + 2.6, 1.05, fg, alpha);
            }
            "±" => {
                draw_aa_line(fb, cx - 4.5, cy - 2.2, cx + 4.5, cy - 2.2, 0.85, fg, alpha);
                draw_aa_line(fb, cx, cy - 6.2, cx, cy + 1.8, 0.85, fg, alpha);
                draw_aa_line(fb, cx - 4.5, cy + 5.0, cx + 4.5, cy + 5.0, 0.85, fg, alpha);
            }
            "√" => {
                draw_aa_line(fb, cx - 6.5, cy + 0.5, cx - 4.2, cy + 0.5, 0.85, fg, alpha);
                draw_aa_line(fb, cx - 4.2, cy + 0.5, cx - 1.8, cy + 5.2, 0.9, fg, alpha);
                draw_aa_line(fb, cx - 1.8, cy + 5.2, cx + 2.0, cy - 5.2, 0.9, fg, alpha);
                draw_aa_line(fb, cx + 2.0, cy - 5.2, cx + 6.8, cy - 5.2, 0.85, fg, alpha);
            }
            "∛" => {
                text.draw(fb, FontKind::SansSemiBold, 9, (cx as i32) - 8, (cy as i32) - 8, "3", fg, alpha);
                draw_aa_line(fb, cx - 4.0, cy + 1.0, cx - 1.6, cy + 5.2, 0.85, fg, alpha);
                draw_aa_line(fb, cx - 1.6, cy + 5.2, cx + 2.0, cy - 4.8, 0.85, fg, alpha);
                draw_aa_line(fb, cx + 2.0, cy - 4.8, cx + 6.8, cy - 4.8, 0.85, fg, alpha);
            }
            "∫" => {
                // Smooth integral curve + `dx`
                draw_aa_line(fb, cx - 6.5, cy + 5.2, cx - 5.2, cy + 6.0, 0.85, fg, alpha);
                draw_aa_line(fb, cx - 5.2, cy + 6.0, cx - 3.6, cy - 5.2, 0.95, fg, alpha);
                draw_aa_line(fb, cx - 3.6, cy - 5.2, cx - 1.8, cy - 6.0, 0.85, fg, alpha);
                text.draw(fb, FontKind::SansMedium, 11, (cx as i32) + 1, (cy as i32) - 6, "dx", fg, alpha);
            }
            "xⁿ" => {
                let xw = text.measure(FontKind::SansSemiBold, 14, "x");
                let ox = (cx as i32) - (xw + 6) / 2;
                text.draw(fb, FontKind::SansSemiBold, 14, ox, (cy as i32) - 7, "x", fg, alpha);
                text.draw(fb, FontKind::SansSemiBold, 10, ox + xw + 1, (cy as i32) - 11, "n", fg, alpha);
            }
            "x²" => {
                let xw = text.measure(FontKind::SansSemiBold, 14, "x");
                let ox = (cx as i32) - (xw + 6) / 2;
                text.draw(fb, FontKind::SansSemiBold, 14, ox, (cy as i32) - 7, "x", fg, alpha);
                text.draw(fb, FontKind::SansSemiBold, 10, ox + xw + 1, (cy as i32) - 11, "2", fg, alpha);
            }
            "eˣ" => {
                let ew = text.measure(FontKind::SansSemiBold, 14, "e");
                let ox = (cx as i32) - (ew + 6) / 2;
                text.draw(fb, FontKind::SansSemiBold, 14, ox, (cy as i32) - 7, "e", fg, alpha);
                text.draw(fb, FontKind::SansSemiBold, 10, ox + ew + 1, (cy as i32) - 11, "x", fg, alpha);
            }
            "10ˣ" => {
                let tw = text.measure(FontKind::SansSemiBold, 13, "10");
                let ox = (cx as i32) - (tw + 6) / 2;
                text.draw(fb, FontKind::SansSemiBold, 13, ox, (cy as i32) - 6, "10", fg, alpha);
                text.draw(fb, FontKind::SansSemiBold, 10, ox + tw + 1, (cy as i32) - 11, "x", fg, alpha);
            }
            _ => {
                let sz: u16 = if label.len() == 1 && label.chars().all(|c| c.is_ascii_digit()) {
                    17
                } else if label.len() <= 2 {
                    14
                } else {
                    12
                };
                let fk = if sz >= 16 { FontKind::SansSemiBold } else { FontKind::SansMedium };
                let lw = text.measure(fk, sz, label);
                text.draw_clipped(
                    fb,
                    fk,
                    sz,
                    x + ((w - lw) / 2).max(3),
                    y + (h - (sz as i32) - 1) / 2,
                    x + w - 3,
                    label,
                    fg,
                    alpha,
                );
            }
        }
    }

    // ───────────────────────── MODE 0: STANDARD ─────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_standard_mode(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tr: bool,
    ) {
        self.draw_display_well(fb, text, pal, wx, wy, ww, wh, mx, my, tr, false);

        let (_, dry, drw, drh) = Self::std_display_rect(ww, wh, false);
        let pad_top = dry + drh + 10;
        let avail_h = (wh - 14 - pad_top).max(210);
        let gap = 7;
        let cols = 4;
        let rows = 6;
        let kw = (drw - gap * (cols - 1)) / cols;
        let kh = (avail_h - gap * (rows - 1)) / rows;
        let gx0 = wx + 16;
        let gy0 = wy + pad_top;

        let clear_lbl = if self.expr.is_empty() { "AC" } else { "C" };
        // 6×4 grid: Row 0 = [AC, ±, %, ⌫], Row 1 = [(, ), √, ÷], Rows 2..4 = digits + ×/−/+, Row 5 = [0 (2-col), ., =]
        let grid: [[(&str, KeyTier); 4]; 5] = [
            [
                (clear_lbl, KeyTier::Function),
                ("±", KeyTier::Function),
                ("%", KeyTier::Function),
                ("⌫", KeyTier::Function),
            ],
            [
                ("(", KeyTier::Function),
                (")", KeyTier::Function),
                ("√", KeyTier::Function),
                ("÷", KeyTier::Operator),
            ],
            [
                ("7", KeyTier::Digit),
                ("8", KeyTier::Digit),
                ("9", KeyTier::Digit),
                ("×", KeyTier::Operator),
            ],
            [
                ("4", KeyTier::Digit),
                ("5", KeyTier::Digit),
                ("6", KeyTier::Digit),
                ("−", KeyTier::Operator),
            ],
            [
                ("1", KeyTier::Digit),
                ("2", KeyTier::Digit),
                ("3", KeyTier::Digit),
                ("+", KeyTier::Operator),
            ],
        ];
        for (r, row) in grid.iter().enumerate() {
            let ky = gy0 + (r as i32) * (kh + gap);
            for (c, &(lbl, tier)) in row.iter().enumerate() {
                let kx = gx0 + (c as i32) * (kw + gap);
                let kid = 100 + (r * 4 + c) as u16;
                self.draw_tactile_key(fb, text, pal, kid, kx, ky, kw, kh, lbl, tier, true, mx, my);
            }
        }
        // Row 5: wide `0`, `.`, `=`
        let r5_y = gy0 + 5 * (kh + gap);
        let zero_w = kw * 2 + gap;
        let dec_lbl = if tr { "," } else { "." };
        self.draw_tactile_key(fb, text, pal, 120, gx0, r5_y, zero_w, kh, "0", KeyTier::Digit, true, mx, my);
        self.draw_tactile_key(
            fb,
            text,
            pal,
            122,
            gx0 + 2 * (kw + gap),
            r5_y,
            kw,
            kh,
            dec_lbl,
            KeyTier::Digit,
            true,
            mx,
            my,
        );
        self.draw_tactile_key(
            fb,
            text,
            pal,
            123,
            gx0 + 3 * (kw + gap),
            r5_y,
            kw,
            kh,
            "=",
            KeyTier::Equals,
            true,
            mx,
            my,
        );
    }

    // ───────────────────────── MODE 1: SCIENTIFIC ─────────────────────────

    fn sci_left_grid(&self) -> [[(&'static str, KeyTier); 3]; 6] {
        let ang_lbl = match self.angle_mode {
            AngleMode::Deg => "DEG",
            AngleMode::Rad => "RAD",
        };
        let sec_tier = if self.sci_second { KeyTier::ActiveToggle } else { KeyTier::Function };
        let (s_lbl, c_lbl, t_lbl) = if self.sci_second {
            ("asin", "acos", "atan")
        } else {
            ("sin", "cos", "tan")
        };
        let (ln_lbl, lg_lbl, r_lbl) = if self.sci_second {
            ("eˣ", "10ˣ", "∛")
        } else {
            ("ln", "log", "√")
        };
        [
            [(ang_lbl, KeyTier::ActiveToggle), ("2nd", sec_tier), ("n!", KeyTier::Function)],
            [(s_lbl, KeyTier::Function), (c_lbl, KeyTier::Function), (t_lbl, KeyTier::Function)],
            [(ln_lbl, KeyTier::Function), (lg_lbl, KeyTier::Function), ("xⁿ", KeyTier::Function)],
            [("x²", KeyTier::Function), (r_lbl, KeyTier::Function), ("|x|", KeyTier::Function)],
            [("pi", KeyTier::Function), ("e", KeyTier::Function), ("x", KeyTier::Function)],
            [("d/dx", KeyTier::Function), ("∫", KeyTier::Function), (",", KeyTier::Function)],
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scientific_mode(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tr: bool,
    ) {
        self.draw_display_well(fb, text, pal, wx, wy, ww, wh, mx, my, tr, true);

        let (_, dry, drw, drh) = Self::std_display_rect(ww, wh, true);
        let pad_top = dry + drh + 8;
        let avail_h = (wh - 14 - pad_top).max(216);
        let gap = 6;
        let cols = 7;
        let rows = 6;
        let kw = (drw - gap * (cols - 1)) / cols;
        let kh = (avail_h - gap * (rows - 1)) / rows;
        let gx0 = wx + 16;
        let gy0 = wy + pad_top;

        let sci_left = self.sci_left_grid();
        for (r, row) in sci_left.iter().enumerate() {
            let ky = gy0 + (r as i32) * (kh + gap);
            for (c, &(lbl, tier)) in row.iter().enumerate() {
                let kx = gx0 + (c as i32) * (kw + gap);
                let disp_lbl = if lbl == "pi" { "π" } else { lbl };
                let kid = 200 + (r * 7 + c) as u16;
                self.draw_tactile_key(fb, text, pal, kid, kx, ky, kw, kh, disp_lbl, tier, true, mx, my);
            }
        }

        let clear_lbl = if self.expr.is_empty() { "AC" } else { "C" };
        let std_right: [[(&str, KeyTier); 4]; 5] = [
            [
                (clear_lbl, KeyTier::Function),
                ("±", KeyTier::Function),
                ("%", KeyTier::Function),
                ("⌫", KeyTier::Function),
            ],
            [
                ("(", KeyTier::Function),
                (")", KeyTier::Function),
                ("1/x", KeyTier::Function),
                ("÷", KeyTier::Operator),
            ],
            [
                ("7", KeyTier::Digit),
                ("8", KeyTier::Digit),
                ("9", KeyTier::Digit),
                ("×", KeyTier::Operator),
            ],
            [
                ("4", KeyTier::Digit),
                ("5", KeyTier::Digit),
                ("6", KeyTier::Digit),
                ("−", KeyTier::Operator),
            ],
            [
                ("1", KeyTier::Digit),
                ("2", KeyTier::Digit),
                ("3", KeyTier::Digit),
                ("+", KeyTier::Operator),
            ],
        ];
        for (r, row) in std_right.iter().enumerate() {
            let ky = gy0 + (r as i32) * (kh + gap);
            for (c, &(lbl, tier)) in row.iter().enumerate() {
                let kx = gx0 + ((c + 3) as i32) * (kw + gap);
                let kid = 200 + (r * 7 + c + 3) as u16;
                self.draw_tactile_key(fb, text, pal, kid, kx, ky, kw, kh, lbl, tier, true, mx, my);
            }
        }
        let r5_y = gy0 + 5 * (kh + gap);
        let zero_w = kw * 2 + gap;
        let dec_lbl = if tr { "," } else { "." };
        self.draw_tactile_key(
            fb,
            text,
            pal,
            238,
            gx0 + 3 * (kw + gap),
            r5_y,
            zero_w,
            kh,
            "0",
            KeyTier::Digit,
            true,
            mx,
            my,
        );
        self.draw_tactile_key(
            fb,
            text,
            pal,
            240,
            gx0 + 5 * (kw + gap),
            r5_y,
            kw,
            kh,
            dec_lbl,
            KeyTier::Digit,
            true,
            mx,
            my,
        );
        self.draw_tactile_key(
            fb,
            text,
            pal,
            241,
            gx0 + 6 * (kw + gap),
            r5_y,
            kw,
            kh,
            "=",
            KeyTier::Equals,
            true,
            mx,
            my,
        );
    }

    // ───────────────────────── MODE 2: PROGRAMMER ─────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_programmer_mode(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tr: bool,
    ) {
        let is_light = pal.is_light;
        let w = (ww - 32).max(260);
        let dx = wx + 16;

        // 1. Live 4-Row Base Readout + Word Width Toggle (`y = 84..194`, `h = 110px`)
        let dy = wy + 84;
        let dh = 110;
        let well_bg = if is_light { 0xFFFFFF } else { 0x080D1A };
        let well_rim = if is_light { 0xCBD5E1 } else { 0x243452 };
        fill_rounded_rect(fb, dx, dy, w, dh, 12.0, well_bg, 246);
        draw_rounded_border(fb, dx, dy, w, dh, 12.0, well_rim, 140);

        // Top control strip inside readout card: `[QWORD | DWORD | WORD | BYTE]` + expression
        let seg_w = 216;
        let seg_x = dx + w - seg_w - 10;
        let seg_y = dy + 6;
        fill_rounded_rect(fb, seg_x, seg_y, seg_w, 20, 6.0, if is_light { 0xE8EFF8 } else { 0x10192C }, 244);
        let cell_w = (seg_w - 4) / 4;
        for (wi, ws) in WordSize::ALL.iter().enumerate() {
            let wx_c = seg_x + 2 + (wi as i32) * cell_w;
            let sel = self.prog_word == *ws;
            let hov = (wx_c..wx_c + cell_w).contains(&mx) && (seg_y..=seg_y + 20).contains(&my);
            if sel {
                fill_rounded_rect(fb, wx_c, seg_y + 1, cell_w, 18, 5.0, 0x0A84FF, 248);
            } else if hov {
                fill_rounded_rect(fb, wx_c, seg_y + 1, cell_w, 18, 5.0, if is_light { 0xDCE6F4 } else { 0x1D2B45 }, 200);
            }
            let lw = text.measure(FontKind::MonoMedium, 9, ws.label());
            text.draw(
                fb,
                FontKind::MonoMedium,
                9,
                wx_c + (cell_w - lw) / 2,
                seg_y + 5,
                ws.label(),
                if sel { 0xFFFFFF } else { pal.ink_secondary },
                250,
            );
        }

        let expr_line = if let Some(ref e) = self.prog_error {
            e.message(tr)
        } else if self.prog_expr.is_empty() {
            format!("0 ({}-bit)", self.prog_word.bits())
        } else {
            self.prog_expr.clone()
        };
        text.draw_clipped(
            fb,
            FontKind::MonoRegular,
            11,
            dx + 12,
            dy + 9,
            seg_x - 10,
            &expr_line,
            if self.prog_error.is_some() { pal.status_red } else { pal.ink_secondary },
            238,
        );

        let bases = to_bases(self.prog_val, self.prog_word);
        let rows: [(u32, &str, String); 4] = [
            (16, "HEX", group_digits(&bases.hex, 4, ' ')),
            (10, "DEC", group_thousands(&bases.dec, tr)),
            (8, "OCT", group_digits(&bases.oct, 3, ' ')),
            (2, "BIN", group_digits(&bases.bin, 4, ' ')),
        ];
        for (ri, (radix, tag, val_str)) in rows.iter().enumerate() {
            let ry = dy + 28 + (ri as i32) * 20;
            let active = self.prog_base == *radix;
            let hov = (dx + 6..=dx + w - 6).contains(&mx) && (ry..=ry + 19).contains(&my);
            if active {
                fill_rounded_rect(fb, dx + 6, ry, w - 12, 19, 5.0, if is_light { 0xE0F2FE } else { 0x152540 }, 235);
                fill_rounded_rect(fb, dx + 8, ry + 3, 3, 13, 1.5, 0x06B6D4, 255);
            } else if hov {
                fill_rounded_rect(fb, dx + 6, ry, w - 12, 19, 5.0, if is_light { 0xF1F5F9 } else { 0x111A2E }, 195);
            }
            text.draw(
                fb,
                FontKind::MonoMedium,
                10,
                dx + 16,
                ry + 4,
                tag,
                if active {
                    if is_light { 0x0284C7 } else { 0x38BDF8 }
                } else {
                    pal.ink_tertiary
                },
                248,
            );
            text.draw_clipped(
                fb,
                FontKind::MonoMedium,
                11,
                dx + 54,
                ry + 3,
                dx + w - 12,
                val_str,
                if active { pal.ink_primary } else { pal.ink_secondary },
                252,
            );
        }

        // 2. Interactive 64-Bit Clickable Binary Bit Matrix (`y = 200..292`, `h = 92px`)
        let my_mat = wy + 200;
        let mh_mat = 92;
        fill_rounded_rect(fb, dx, my_mat, w, mh_mat, 11.0, if is_light { 0xF8FAFC } else { 0x0B1222 }, 244);
        draw_rounded_border(fb, dx, my_mat, w, mh_mat, 11.0, well_rim, 125);

        let (bit_w, bit_gap, nib_gap, mat_x0) = Self::bit_matrix_metrics(w);
        let max_bits = self.prog_word.bits();
        let masked_val = self.prog_val & self.prog_word.mask();
        for row in 0..4i32 {
            let ry = my_mat + 7 + row * 20;
            let hi_bit = 63 - (row as u32) * 16;
            let lo_bit = hi_bit - 15;
            let hi_s = format!("{hi_bit}");
            let lo_s = format!("{lo_bit:02}");
            text.draw(fb, FontKind::MonoRegular, 9, dx + 8, ry + 4, &hi_s, pal.ink_tertiary, 195);
            text.draw(fb, FontKind::MonoRegular, 9, dx + w - 22, ry + 4, &lo_s, pal.ink_tertiary, 195);

            for col in 0..16i32 {
                let bit_idx = hi_bit - (col as u32);
                let nib = col / 4;
                let cx = dx + mat_x0 + col * (bit_w + bit_gap) + nib * nib_gap;
                let enabled = bit_idx < max_bits;
                let is_one = enabled && ((masked_val >> bit_idx) & 1) == 1;
                let hov = enabled && (cx..=cx + bit_w).contains(&mx) && (ry..=ry + 17).contains(&my);
                let cell_bg = if !enabled {
                    if is_light { 0xEEF2F6 } else { 0x0D1424 }
                } else if is_one {
                    if hov { 0x14B8D4 } else { 0x0A84FF }
                } else if hov {
                    if is_light { 0xDCE6F4 } else { 0x22304C }
                } else if is_light {
                    0xFFFFFF
                } else {
                    0x151E30
                };
                fill_rounded_rect(fb, cx, ry, bit_w, 17, 4.0, cell_bg, if enabled { 248 } else { 110 });
                if enabled {
                    draw_rounded_border(
                        fb,
                        cx,
                        ry,
                        bit_w,
                        17,
                        4.0,
                        if is_one { 0x38BDF8 } else if is_light { 0xCBD5E1 } else { 0x283652 },
                        if is_one { 190 } else { 125 },
                    );
                }
                let ch_s = if is_one { "1" } else { "0" };
                let fg = if !enabled {
                    pal.ink_tertiary
                } else if is_one {
                    0xFFFFFF
                } else {
                    pal.ink_secondary
                };
                let cw_t = text.measure(FontKind::MonoMedium, 10, ch_s);
                text.draw(
                    fb,
                    FontKind::MonoMedium,
                    10,
                    cx + (bit_w - cw_t) / 2,
                    ry + 3,
                    ch_s,
                    fg,
                    if enabled { 252 } else { 90 },
                );
            }
        }

        // 3. Programmer 5×7 Keypad (`y = 298..wh-12`)
        let pad_y = wy + 298;
        let avail_h = (wh - 12 - 298).max(165);
        let gap = 5;
        let cols = 7;
        let rows = 5;
        let kw = (w - gap * (cols - 1)) / cols;
        let kh = (avail_h - gap * (rows - 1)) / rows;

        let pkeys = self.prog_keypad_spec();
        for (r, row) in pkeys.iter().enumerate() {
            let ky = pad_y + (r as i32) * (kh + gap);
            let mut c = 0usize;
            while c < 7 {
                let (lbl, tier, radix_req) = row[c];
                let span = if r == 4 && c == 3 { 2 } else { 1 };
                let eff_w = kw * (span as i32) + gap * ((span as i32) - 1);
                let kx = dx + (c as i32) * (kw + gap);
                let enabled = radix_req <= self.prog_base;
                let kid = 300 + (r * 7 + c) as u16;
                self.draw_tactile_key(fb, text, pal, kid, kx, ky, eff_w, kh, lbl, tier, enabled, mx, my);
                c += span;
            }
        }
    }

    #[inline]
    pub fn bit_matrix_metrics(card_w: i32) -> (i32, i32, i32, i32) {
        let side_pad = 28;
        let inner = (card_w - side_pad * 2).max(220);
        let bit_gap = 2;
        let nib_gap = 7;
        let bit_w = ((inner - 15 * bit_gap - 3 * nib_gap) / 16).clamp(14, 34);
        let used = 16 * bit_w + 15 * bit_gap + 3 * nib_gap;
        let x0 = (card_w - used) / 2;
        (bit_w, bit_gap, nib_gap, x0)
    }

    /// Returns window-relative `(rx, ry)` center of bit `bit_idx` (`0..64`) in Programmer's 64-bit matrix.
    #[allow(dead_code)]
    pub fn bit_matrix_cell_center(ww: i32, bit_idx: u32) -> (i32, i32) {
        let card_w = (ww - 32).max(260);
        let (bit_w, bit_gap, nib_gap, mat_x0) = Self::bit_matrix_metrics(card_w);
        let b = bit_idx.min(63);
        let row = ((63 - b) / 16) as i32;
        let col = ((63 - b) % 16) as i32;
        let nib = col / 4;
        let cx = 16 + mat_x0 + col * (bit_w + bit_gap) + nib * nib_gap + bit_w / 2;
        let cy = 207 + row * 20 + 8;
        (cx, cy)
    }

    fn prog_keypad_spec(&self) -> [[(&'static str, KeyTier, u32); 7]; 5] {
        let clr = if self.prog_expr.is_empty() && self.prog_val == 0 { "AC" } else { "CE" };
        [
            [
                ("AND", KeyTier::Function, 2),
                ("A", KeyTier::Digit, 16),
                ("B", KeyTier::Digit, 16),
                (clr, KeyTier::Function, 2),
                ("±", KeyTier::Function, 2),
                ("⌫", KeyTier::Function, 2),
                ("÷", KeyTier::Operator, 2),
            ],
            [
                ("OR", KeyTier::Function, 2),
                ("C", KeyTier::Digit, 16),
                ("D", KeyTier::Digit, 16),
                ("7", KeyTier::Digit, 8),
                ("8", KeyTier::Digit, 10),
                ("9", KeyTier::Digit, 10),
                ("×", KeyTier::Operator, 2),
            ],
            [
                ("XOR", KeyTier::Function, 2),
                ("E", KeyTier::Digit, 16),
                ("F", KeyTier::Digit, 16),
                ("4", KeyTier::Digit, 8),
                ("5", KeyTier::Digit, 8),
                ("6", KeyTier::Digit, 8),
                ("−", KeyTier::Operator, 2),
            ],
            [
                ("NOT", KeyTier::Function, 2),
                ("LSH", KeyTier::Function, 2),
                ("RSH", KeyTier::Function, 2),
                ("1", KeyTier::Digit, 2),
                ("2", KeyTier::Digit, 8),
                ("3", KeyTier::Digit, 8),
                ("+", KeyTier::Operator, 2),
            ],
            [
                ("MOD", KeyTier::Function, 2),
                ("(", KeyTier::Function, 2),
                (")", KeyTier::Function, 2),
                ("0", KeyTier::Digit, 2),
                ("0", KeyTier::Digit, 2), // spanned by 2-col `0`
                ("0x", KeyTier::Function, 2),
                ("=", KeyTier::Equals, 2),
            ],
        ]
    }

    // ───────────────────────── MODE 3: GRAPH & CONVERT ─────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_graph_convert_mode(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tr: bool,
    ) {
        let is_light = pal.is_light;
        let (fx_r, plot_r, conv_r) = Self::graph_stage_rects(ww, wh);

        // 1. Editable `f(x)` Function Bar + Presets + Zoom (`−` / `+` / `1:1`)
        let (bx, by, bw, bh) = (wx + fx_r.0, wy + fx_r.1, fx_r.2, fx_r.3);
        let right_btns_w = 152;
        let inp_w = (bw - right_btns_w - 8).max(140);
        let fx_focused = self.graph_focus == GraphFocus::FunctionExpr;
        fill_rounded_rect(fb, bx, by, inp_w, bh, 9.0, if is_light { 0xFFFFFF } else { 0x09101F }, 248);
        draw_rounded_border(
            fb,
            bx,
            by,
            inp_w,
            bh,
            9.0,
            if self.graph_err.is_some() {
                pal.status_red
            } else if fx_focused {
                0x06B6D4
            } else if is_light {
                0xCBD5E1
            } else {
                0x263654
            },
            if fx_focused || self.graph_err.is_some() { 215 } else { 135 },
        );
        fill_rounded_rect(fb, bx + 4, by + 4, 44, bh - 8, 6.0, if is_light { 0xE0F2FE } else { 0x132847 }, 245);
        text.draw(fb, FontKind::MonoMedium, 11, bx + 10, by + 9, "f(x)=", if is_light { 0x0284C7 } else { 0x38BDF8 }, 252);
        let expr_disp = if fx_focused {
            format!("{}|", self.graph_expr)
        } else {
            self.graph_expr.clone()
        };
        text.draw_clipped(fb, FontKind::MonoRegular, 12, bx + 56, by + 9, bx + inp_w - 8, &expr_disp, pal.ink_primary, 252);

        // Right toolbar pills: `[f(x) ▾]` (58px) `[−]` (26px) `[+]` (26px) `[1:1]` (30px)
        let mut ctl_x = bx + inp_w + 8;
        let preset_lbl = if tr { "Örnek" } else { "Preset" };
        let ctl_specs: [(&str, i32); 4] = [(preset_lbl, 56), ("−", 26), ("+", 26), ("1:1", 32)];
        for (lbl, cw_b) in ctl_specs {
            let hov = (ctl_x..=ctl_x + cw_b).contains(&mx) && (by..=by + bh).contains(&my);
            fill_rounded_rect(
                fb,
                ctl_x,
                by,
                cw_b,
                bh,
                8.0,
                if hov {
                    if is_light { 0xDCE6F4 } else { 0x1E2D4A }
                } else if is_light {
                    0xE8EFF8
                } else {
                    0x131C30
                },
                242,
            );
            draw_rounded_border(fb, ctl_x, by, cw_b, bh, 8.0, if is_light { 0xCBD5E1 } else { 0x283856 }, 135);
            if lbl == "−" || lbl == "+" {
                Self::draw_key_glyph(fb, text, ctl_x, by, cw_b, bh, lbl, pal.ink_primary, 248);
            } else {
                let lw = text.measure(FontKind::SansMedium, 11, lbl);
                text.draw(fb, FontKind::SansMedium, 11, ctl_x + (cw_b - lw) / 2, by + 9, lbl, pal.ink_primary, 248);
            }
            ctl_x += cw_b + 4;
        }

        // 2. Coordinate Grid + 60 FPS Anti-Aliased Glowing Cyan Curve + Hover `(x, y)` Crosshair
        let (gx, gy, gw, gh) = (wx + plot_r.0, wy + plot_r.1, plot_r.2, plot_r.3);
        let plot_bg = if is_light { 0xFFFFFF } else { 0x060B16 };
        let plot_rim = if is_light { 0xCBD5E1 } else { 0x243452 };
        fill_rounded_rect(fb, gx, gy, gw, gh, 12.0, plot_bg, 250);

        let pcx = gx as f64 + gw as f64 * 0.5;
        let pcy = gy as f64 + gh as f64 * 0.5;
        let step = nice_step(self.graph_view.scale, 58.0);
        let (wx0, wy_top) = self.graph_view.to_world(-(gw as f64) * 0.5, -(gh as f64) * 0.5);
        let (wx1, wy_bot) = self.graph_view.to_world(gw as f64 * 0.5, gh as f64 * 0.5);

        let grid_col = if is_light { 0xE2E8F0 } else { 0x162238 };
        let axis_col = if is_light { 0x64748B } else { 0x3B5278 };

        // Vertical grid lines & X tick labels
        let mut kx = (wx0 / step).floor() * step;
        let mut guard = 0;
        while kx <= wx1 && guard < 64 {
            let (dx_px, _) = self.graph_view.to_px(kx, 0.0);
            let sx = (pcx + dx_px).round() as i32;
            if sx > gx + 2 && sx < gx + gw - 2 {
                let is_zero = kx.abs() < step * 1e-4;
                fill_rect_alpha(
                    fb,
                    sx,
                    gy + 2,
                    1,
                    gh - 4,
                    if is_zero { axis_col } else { grid_col },
                    if is_zero { 215 } else { 155 },
                );
                if !is_zero && sx > gx + 22 && sx < gx + gw - 26 {
                    let lbl = format_number(kx);
                    let lw = text.measure(FontKind::MonoRegular, 9, &lbl);
                    let (_, axis_dy) = self.graph_view.to_px(0.0, 0.0);
                    let ay = ((pcy + axis_dy).round() as i32).clamp(gy + 12, gy + gh - 14);
                    text.draw(fb, FontKind::MonoRegular, 9, sx - lw / 2, ay + 3, &lbl, pal.ink_tertiary, 195);
                }
            }
            kx += step;
            guard += 1;
        }

        // Horizontal grid lines & Y tick labels
        let mut ky = (wy_bot / step).floor() * step;
        guard = 0;
        while ky <= wy_top && guard < 64 {
            let (_, dy_px) = self.graph_view.to_px(0.0, ky);
            let sy = (pcy + dy_px).round() as i32;
            if sy > gy + 2 && sy < gy + gh - 2 {
                let is_zero = ky.abs() < step * 1e-4;
                fill_rect_alpha(
                    fb,
                    gx + 2,
                    sy,
                    gw - 4,
                    1,
                    if is_zero { axis_col } else { grid_col },
                    if is_zero { 215 } else { 155 },
                );
                if !is_zero && sy > gy + 14 && sy < gy + gh - 14 {
                    let lbl = format_number(ky);
                    let (axis_dx, _) = self.graph_view.to_px(0.0, 0.0);
                    let ax = ((pcx + axis_dx).round() as i32).clamp(gx + 6, gx + gw - 36);
                    text.draw(fb, FontKind::MonoRegular, 9, ax + 4, sy - 5, &lbl, pal.ink_tertiary, 195);
                }
            }
            ky += step;
            guard += 1;
        }

        // Glowing 2-Pass Anti-Aliased Cyan Curve (`#06B6D4` glow + `#38BDF8` core)
        if let Some(ref compiled) = self.graph_compiled {
            let clip_x0 = gx + 3;
            let clip_y0 = gy + 3;
            let clip_x1 = gx + gw - 3;
            let clip_y1 = gy + gh - 3;
            let mut prev: Option<(f32, f32)> = None;
            let max_jump = (gh as f32) * 1.6;

            let mut pts: Vec<Option<(f32, f32)>> = Vec::with_capacity((gw - 4) as usize);
            for px_i in 2..(gw - 2) {
                let dx_px = (gx + px_i) as f64 - pcx;
                let (wx_val, _) = self.graph_view.to_world(dx_px, 0.0);
                if let Ok(wy_val) = compiled.eval(wx_val, AngleMode::Rad) {
                    let (_, dy_px) = self.graph_view.to_px(wx_val, wy_val);
                    let sy = (pcy + dy_px) as f32;
                    if sy.is_finite() && sy > (gy - gh * 2) as f32 && sy < (gy + gh * 3) as f32 {
                        pts.push(Some(((gx + px_i) as f32, sy)));
                        continue;
                    }
                }
                pts.push(None);
            }

            // Pass 1: Soft outer cyan refraction glow
            let glow_col = if is_light { 0x0EA5E9 } else { 0x06B6D4 };
            for pt in &pts {
                if let Some((x1, y1)) = *pt {
                    if let Some((x0, y0)) = prev
                        && (y1 - y0).abs() <= max_jump
                    {
                        draw_aa_line_clipped(
                            fb,
                            x0,
                            y0,
                            x1,
                            y1,
                            2.5,
                            glow_col,
                            if is_light { 56 } else { 78 },
                            clip_x0,
                            clip_y0,
                            clip_x1,
                            clip_y1,
                        );
                    }
                    prev = Some((x1, y1));
                } else {
                    prev = None;
                }
            }

            // Pass 2: Razor-sharp bright cyan-glacier core curve
            prev = None;
            let core_col = if is_light { 0x0284C7 } else { 0x38BDF8 };
            for pt in &pts {
                if let Some((x1, y1)) = *pt {
                    if let Some((x0, y0)) = prev
                        && (y1 - y0).abs() <= max_jump
                    {
                        draw_aa_line_clipped(
                            fb, x0, y0, x1, y1, 1.15, core_col, 252, clip_x0, clip_y0, clip_x1, clip_y1,
                        );
                    }
                    prev = Some((x1, y1));
                } else {
                    prev = None;
                }
            }

            // Live Mouse Hover `(x, y)` Crosshair Readout (uses live pointer inside plot, or a clean probe at `x = 1.0`)
            let in_plot = (gx + 4..gx + gw - 4).contains(&mx) && (gy + 4..gy + gh - 4).contains(&my);
            let probe_sx = if in_plot {
                mx as f64
            } else {
                let (dx1, _) = self.graph_view.to_px(1.0, 0.0);
                (pcx + dx1).clamp((gx + 24) as f64, (gx + gw - 24) as f64)
            };
            let (probe_wx, _) = self.graph_view.to_world(probe_sx - pcx, 0.0);
            if let Ok(probe_wy) = compiled.eval(probe_wx, AngleMode::Rad) {
                let (_, dy_px) = self.graph_view.to_px(probe_wx, probe_wy);
                let py_f = (pcy + dy_px) as f32;
                let px_f = probe_sx as f32;
                let py_i = py_f.round() as i32;
                let px_i = px_f.round() as i32;
                // Crosshair hairlines
                fill_rect_alpha(fb, px_i, gy + 3, 1, gh - 6, 0x38BDF8, if in_plot { 115 } else { 70 });
                if py_i > gy + 4 && py_i < gy + gh - 4 {
                    fill_rect_alpha(fb, gx + 3, py_i, gw - 6, 1, 0x38BDF8, if in_plot { 115 } else { 70 });
                    fill_aa_circle(fb, px_f, py_f, 5.2, 0x06B6D4, 145);
                    fill_aa_circle(fb, px_f, py_f, 3.1, 0xFFFFFF, 255);
                }
                let hud = format!(
                    "x = {}   f(x) = {}",
                    group_thousands(&format!("{probe_wx:.3}"), tr),
                    group_thousands(&format!("{probe_wy:.3}"), tr)
                );
                let hw = text.measure(FontKind::MonoMedium, 10, &hud) + 16;
                let hx = gx + gw - hw - 10;
                let hy = gy + 8;
                fill_rounded_rect(fb, hx, hy, hw, 20, 6.0, if is_light { 0xF1F5F9 } else { 0x0F1A2E }, 232);
                draw_rounded_border(fb, hx, hy, hw, 20, 6.0, 0x06B6D4, 135);
                text.draw(fb, FontKind::MonoMedium, 10, hx + 8, hy + 5, &hud, if is_light { 0x0369A1 } else { 0x7DD3FC }, 252);
            }
        } else if let Some(ref e) = self.graph_err {
            let msg = e.message(tr);
            let mw = text.measure(FontKind::SansMedium, 12, &msg);
            text.draw(fb, FontKind::SansMedium, 12, gx + (gw - mw) / 2, gy + gh / 2 - 6, &msg, pal.status_red, 245);
        }

        draw_rounded_border(fb, gx, gy, gw, gh, 12.0, plot_rim, 155);

        // 3. Built-in 4-Category Unit Converter Bento (`Length / Data / Temperature / Time`)
        let (cx, cy, cw, ch) = (wx + conv_r.0, wy + conv_r.1, conv_r.2, conv_r.3);
        fill_rounded_rect(fb, cx, cy, cw, ch, 12.0, if is_light { 0xFFFFFF } else { 0x0A1120 }, 246);
        draw_rounded_border(fb, cx, cy, cw, ch, 12.0, plot_rim, 140);

        // Top category pills
        let cat_y = cy + 8;
        let cat_w = (cw - 24 - 18) / 4;
        for (ci, cat) in UnitCategory::ALL.iter().enumerate() {
            let px = cx + 12 + (ci as i32) * (cat_w + 6);
            let active = self.conv_cat == *cat;
            let hov = (px..=px + cat_w).contains(&mx) && (cat_y..=cat_y + 24).contains(&my);
            fill_rounded_rect(
                fb,
                px,
                cat_y,
                cat_w,
                24,
                6.5,
                if active {
                    0x0A84FF
                } else if hov {
                    if is_light { 0xDCE6F4 } else { 0x1B2842 }
                } else if is_light {
                    0xEEF3FA
                } else {
                    0x121B2E
                },
                245,
            );
            let lbl = cat.name(tr);
            let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
            text.draw(
                fb,
                FontKind::SansSemiBold,
                11,
                px + (cat_w - lw) / 2,
                cat_y + 6,
                lbl,
                if active { 0xFFFFFF } else { pal.ink_secondary },
                252,
            );
        }

        // Middle conversion boxes: `[From Value + Unit]`  `[⇄]`  `[To Value + Unit]`
        let box_y = cy + 40;
        let box_h = 58;
        let swap_w = 34;
        let side_w = (cw - 24 - swap_w - 16) / 2;
        let list = units(self.conv_cat);
        let u_from = list.get(self.conv_from).unwrap_or(&list[0]);
        let u_to = list.get(self.conv_to).unwrap_or(&list[0]);

        // Left `From` box
        let fx_b = cx + 12;
        let conv_focused = self.graph_focus == GraphFocus::ConverterInput;
        fill_rounded_rect(fb, fx_b, box_y, side_w, box_h, 9.0, if is_light { 0xF8FAFC } else { 0x10192D }, 248);
        draw_rounded_border(
            fb,
            fx_b,
            box_y,
            side_w,
            box_h,
            9.0,
            if conv_focused && !self.conv_pick_to { 0x0A84FF } else { plot_rim },
            if conv_focused && !self.conv_pick_to { 215 } else { 135 },
        );
        let from_name = if tr { u_from.name_tr } else { u_from.name_en };
        let from_hdr = format!("{from_name} ({})", u_from.symbol);
        text.draw_clipped(fb, FontKind::SansMedium, 10, fx_b + 10, box_y + 7, fx_b + side_w - 8, &from_hdr, pal.ink_secondary, 235);
        let raw_in = if self.conv_input.is_empty() { "0" } else { self.conv_input.as_str() };
        let grouped_in = group_thousands(raw_in, tr);
        let in_disp = if conv_focused { format!("{grouped_in}|") } else { grouped_in };
        text.draw_clipped(fb, FontKind::MonoMedium, 17, fx_b + 10, box_y + 27, fx_b + side_w - 8, &in_disp, pal.ink_primary, 255);

        // Center Swap `[⇄]` button
        let sw_x = fx_b + side_w + 8;
        let sw_y = box_y + 12;
        let sw_hov = (sw_x..=sw_x + swap_w).contains(&mx) && (sw_y..=sw_y + 34).contains(&my);
        fill_rounded_rect(
            fb,
            sw_x,
            sw_y,
            swap_w,
            34,
            8.0,
            if sw_hov {
                0x0A84FF
            } else if is_light {
                0xE8EFF8
            } else {
                0x17233A
            },
            245,
        );
        draw_rounded_border(fb, sw_x, sw_y, swap_w, 34, 8.0, plot_rim, 135);
        draw_sym_swap_h(
            fb,
            (sw_x + swap_w / 2) as f32,
            (sw_y + 17) as f32,
            if sw_hov { 0xFFFFFF } else { pal.ink_primary },
            248,
        );

        // Right `To` box
        let tx_b = sw_x + swap_w + 8;
        fill_rounded_rect(fb, tx_b, box_y, side_w, box_h, 9.0, if is_light { 0xF0F7FF } else { 0x11203A }, 248);
        draw_rounded_border(
            fb,
            tx_b,
            box_y,
            side_w,
            box_h,
            9.0,
            if self.conv_pick_to { 0x06B6D4 } else { 0x0A84FF },
            if self.conv_pick_to { 225 } else { 130 },
        );
        let to_name = if tr { u_to.name_tr } else { u_to.name_en };
        let to_hdr = format!("{to_name} ({})", u_to.symbol);
        text.draw_clipped(fb, FontKind::SansMedium, 10, tx_b + 10, box_y + 7, tx_b + side_w - 8, &to_hdr, pal.ink_secondary, 235);
        let out_disp = self
            .converted_value_canon()
            .map(|s| group_thousands(&s, tr))
            .unwrap_or_else(|| "—".into());
        text.draw_clipped(
            fb,
            FontKind::MonoMedium,
            17,
            tx_b + 10,
            box_y + 27,
            tx_b + side_w - 8,
            &out_disp,
            if is_light { 0x0284C7 } else { 0x38BDF8 },
            255,
        );

        // Bottom Quick Unit Chips Strip (`B KB MB GB TB KiB MiB GiB TiB` / `°C °F K` / etc.)
        let chip_y = cy + 108;
        let n_u = list.len().max(1) as i32;
        let chip_gap = 4;
        let chip_w = ((cw - 24 - chip_gap * (n_u - 1)) / n_u).clamp(32, 96);
        let total_chips_w = n_u * chip_w + (n_u - 1) * chip_gap;
        let chip_x0 = cx + (cw - total_chips_w) / 2;
        for (ui, unit) in list.iter().enumerate() {
            let ux = chip_x0 + (ui as i32) * (chip_w + chip_gap);
            let is_from = ui == self.conv_from;
            let is_to = ui == self.conv_to;
            let hov = (ux..=ux + chip_w).contains(&mx) && (chip_y..=chip_y + 26).contains(&my);
            let bg = if is_from && !self.conv_pick_to {
                0x0A84FF
            } else if is_to && self.conv_pick_to {
                0x06B6D4
            } else if is_from || is_to {
                if is_light { 0xDBEAFE } else { 0x1B3154 }
            } else if hov {
                if is_light { 0xE2E8F0 } else { 0x1A253D }
            } else if is_light {
                0xF1F5F9
            } else {
                0x111829
            };
            fill_rounded_rect(fb, ux, chip_y, chip_w, 26, 6.0, bg, 245);
            if is_from || is_to {
                draw_rounded_border(fb, ux, chip_y, chip_w, 26, 6.0, if is_to { 0x06B6D4 } else { 0x0A84FF }, 185);
            }
            let sw_u = text.measure(FontKind::MonoMedium, 10, unit.symbol);
            let fg = if (is_from && !self.conv_pick_to) || (is_to && self.conv_pick_to) {
                0xFFFFFF
            } else if is_from || is_to {
                if is_light { 0x0369A1 } else { 0x7DD3FC }
            } else {
                pal.ink_secondary
            };
            text.draw(fb, FontKind::MonoMedium, 10, ux + (chip_w - sw_u) / 2, chip_y + 7, unit.symbol, fg, 250);
        }
    }

    // =========================================================================
    // INTERACTION HANDLERS (MOUSE, WHEEL, FULL KEYBOARD & NUMPAD)
    // =========================================================================

    pub fn on_mouse_down(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, locale: usize) -> CalcClickOutcome {
        let tr = locale == 1;
        let mut out = CalcClickOutcome { toast: None, copy_text: None };

        // 1. Top 4-Mode Segmented Switcher
        let (mx0, my0, mw0, mh0) = Self::mode_bar_rect(ww);
        if (mx0..=mx0 + mw0).contains(&rx) && (my0..=my0 + mh0).contains(&ry) {
            let inner_w = mw0 - 6;
            let idx = (((rx - mx0 - 3).max(0) * 4) / inner_w.max(1)).clamp(0, 3) as usize;
            self.mode = CalcMode::from_index(idx);
            return out;
        }

        match self.mode {
            CalcMode::Standard => self.click_standard(rx, ry, ww, wh, tr, &mut out),
            CalcMode::Scientific => self.click_scientific(rx, ry, ww, wh, tr, &mut out),
            CalcMode::Programmer => self.click_programmer(rx, ry, ww, wh, tr, &mut out),
            CalcMode::GraphConvert => self.click_graph_convert(rx, ry, ww, wh, tr, &mut out),
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn click_display_well(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, sci: bool, tr: bool, out: &mut CalcClickOutcome) -> bool {
        let (drx, dry, drw, drh) = Self::std_display_rect(ww, wh, sci);
        if !(drx..=drx + drw).contains(&rx) || !(dry..=dry + drh).contains(&ry) {
            return false;
        }
        // Top-left utility pills (`Copy`, `DEG/RAD`, `Clear Tape`)
        let pill_y = dry + 9;
        if (pill_y..=pill_y + 22).contains(&ry) {
            // Approx Copy pill width
            let copy_w = if tr { 74 } else { 62 };
            let mut px = drx + 12;
            if (px..=px + copy_w).contains(&rx) {
                let copied = self.copyable_result(tr);
                out.copy_text = Some(copied.clone());
                out.toast = Some(if tr {
                    format!("{copied} panoya kopyalandı")
                } else {
                    format!("Copied {copied} to clipboard")
                });
                return true;
            }
            px += copy_w + 6;
            if sci {
                if (px..=px + 40).contains(&rx) {
                    self.angle_mode = match self.angle_mode {
                        AngleMode::Deg => AngleMode::Rad,
                        AngleMode::Rad => AngleMode::Deg,
                    };
                    self.refresh_live_preview();
                    return true;
                }
                px += 46;
            }
            if !self.history.is_empty() && (px..=px + 86).contains(&rx) {
                self.history.clear();
                self.tape_scroll = 0;
                return true;
            }
        }

        // History Tape click-to-recall (`row_y = dry + 8 + slot * 18`)
        if !self.history.is_empty() && rx >= drx + 120 {
            let tape_max_rows = if drh >= 132 { 3usize } else { 2usize };
            let max_sc = self.history.len().saturating_sub(tape_max_rows);
            let sc = self.tape_scroll.min(max_sc);
            let vis_len = self.history.len().saturating_sub(sc).min(tape_max_rows);
            let rel_y = ry - (dry + 7);
            if rel_y >= 0 && rel_y < (vis_len as i32) * 18 {
                let slot = (rel_y / 18) as usize;
                let rev_idx = vis_len - 1 - slot;
                if let Some(entry) = self.history.get(sc + rev_idx).cloned() {
                    self.expr = entry.raw_expr;
                    self.result_canon = entry.canon_result;
                    self.error_msg = None;
                    self.just_evaluated = false;
                    return true;
                }
            }
        }
        true
    }

    fn click_standard(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, tr: bool, out: &mut CalcClickOutcome) {
        if self.click_display_well(rx, ry, ww, wh, false, tr, out) {
            return;
        }
        let (_, dry, drw, drh) = Self::std_display_rect(ww, wh, false);
        let pad_top = dry + drh + 10;
        let avail_h = (wh - 14 - pad_top).max(210);
        let gap = 7;
        let kw = (drw - gap * 3) / 4;
        let kh = (avail_h - gap * 5) / 6;
        if rx < 16 || ry < pad_top {
            return;
        }
        let row = (ry - pad_top) / (kh + gap);
        let in_row_y = (ry - pad_top) % (kh + gap);
        if !(0..6).contains(&row) || in_row_y > kh {
            return;
        }
        if row == 5 {
            let zero_w = kw * 2 + gap;
            if (16..=16 + zero_w).contains(&rx) {
                self.trigger_press(120, true);
                self.push_digit_or_dot('0');
                return;
            }
        }
        let col = (rx - 16) / (kw + gap);
        let in_col_x = (rx - 16) % (kw + gap);
        if !(0..4).contains(&col) || in_col_x > kw {
            return;
        }
        let kid = 100 + (row * 4 + col) as u16;
        self.trigger_press(kid, true);
        self.activate_std_cell(row as usize, col as usize, false, tr);
    }

    fn click_scientific(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, tr: bool, out: &mut CalcClickOutcome) {
        if self.click_display_well(rx, ry, ww, wh, true, tr, out) {
            return;
        }
        let (_, dry, drw, drh) = Self::std_display_rect(ww, wh, true);
        let pad_top = dry + drh + 8;
        let avail_h = (wh - 14 - pad_top).max(216);
        let gap = 6;
        let kw = (drw - gap * 6) / 7;
        let kh = (avail_h - gap * 5) / 6;
        if rx < 16 || ry < pad_top {
            return;
        }
        let row = (ry - pad_top) / (kh + gap);
        let in_row_y = (ry - pad_top) % (kh + gap);
        if !(0..6).contains(&row) || in_row_y > kh {
            return;
        }
        let zero_x = 16 + 3 * (kw + gap);
        let zero_w = kw * 2 + gap;
        if row == 5 && (zero_x..=zero_x + zero_w).contains(&rx) {
            self.trigger_press(238, true);
            self.push_digit_or_dot('0');
            return;
        }
        let col = (rx - 16) / (kw + gap);
        let in_col_x = (rx - 16) % (kw + gap);
        if !(0..7).contains(&col) || in_col_x > kw {
            return;
        }
        let kid = 200 + (row * 7 + col) as u16;
        self.trigger_press(kid, true);
        if col < 3 {
            let (lbl, _) = self.sci_left_grid()[row as usize][col as usize];
            self.activate_sci_key(lbl);
        } else {
            self.activate_std_cell(row as usize, (col - 3) as usize, true, tr);
        }
    }

    fn activate_std_cell(&mut self, row: usize, col: usize, is_sci_right: bool, tr: bool) {
        match (row, col) {
            (0, 0) => self.clear_all(),
            (0, 1) => {
                if self.expr.trim().is_empty() && self.result_canon != "0" {
                    self.expr = self.result_canon.clone();
                }
                self.expr = negate_last(&self.expr);
                self.just_evaluated = false;
                self.refresh_live_preview();
            }
            (0, 2) => self.push_token("%", true),
            (0, 3) => self.backspace(),
            (1, 0) => self.push_token("(", false),
            (1, 1) => self.push_token(")", true),
            (1, 2) => {
                if is_sci_right {
                    if self.expr.trim().is_empty() {
                        self.push_token("1/(", false);
                    } else {
                        self.expr = format!("1/({})", self.expr);
                        self.just_evaluated = false;
                        self.refresh_live_preview();
                    }
                } else {
                    self.push_token("√(", false);
                }
            }
            (1, 3) => self.push_token("/", true),
            (2, 0) => self.push_digit_or_dot('7'),
            (2, 1) => self.push_digit_or_dot('8'),
            (2, 2) => self.push_digit_or_dot('9'),
            (2, 3) => self.push_token("*", true),
            (3, 0) => self.push_digit_or_dot('4'),
            (3, 1) => self.push_digit_or_dot('5'),
            (3, 2) => self.push_digit_or_dot('6'),
            (3, 3) => self.push_token("-", true),
            (4, 0) => self.push_digit_or_dot('1'),
            (4, 1) => self.push_digit_or_dot('2'),
            (4, 2) => self.push_digit_or_dot('3'),
            (4, 3) => self.push_token("+", true),
            (5, 0) | (5, 1) => self.push_digit_or_dot('0'),
            (5, 2) => self.push_digit_or_dot('.'),
            (5, 3) => self.commit_equals(tr),
            _ => {}
        }
    }

    fn activate_sci_key(&mut self, lbl: &str) {
        match lbl {
            "DEG" | "RAD" => {
                self.angle_mode = match self.angle_mode {
                    AngleMode::Deg => AngleMode::Rad,
                    AngleMode::Rad => AngleMode::Deg,
                };
                self.refresh_live_preview();
            }
            "2nd" => {
                self.sci_second = !self.sci_second;
            }
            "n!" => self.push_token("!", true),
            "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "ln" | "log" => {
                let call = format!("{lbl}(");
                self.push_token(&call, false);
            }
            "eˣ" => self.push_token("exp(", false),
            "10ˣ" => self.push_token("10^(", false),
            "xⁿ" => self.push_token("^", true),
            "x²" => self.push_token("²", true),
            "√" => self.push_token("√(", false),
            "∛" => self.push_token("cbrt(", false),
            "|x|" => self.push_token("abs(", false),
            "pi" => self.push_token("π", false),
            "e" => self.push_token("e", false),
            "x" => self.push_token("x", false),
            "," => {
                self.just_evaluated = false;
                self.expr.push(',');
                self.refresh_live_preview();
            }
            "d/dx" => {
                if self.expr.contains('x') && !self.expr.starts_with("diff(") {
                    self.expr = format!("diff({}, ", self.expr);
                    self.just_evaluated = false;
                } else {
                    self.push_token("diff(", false);
                }
            }
            "∫" => {
                if self.expr.contains('x') && !self.expr.starts_with("integ(") {
                    self.expr = format!("integ({}, 0, ", self.expr);
                    self.just_evaluated = false;
                } else {
                    self.push_token("integ(", false);
                }
            }
            _ => {}
        }
    }

    fn click_programmer(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, tr: bool, out: &mut CalcClickOutcome) {
        let w = (ww - 32).max(260);
        // 1. Readout card (`84..194`)
        if (16..=16 + w).contains(&rx) && (84..=194).contains(&ry) {
            let seg_w = 216;
            let seg_x = 16 + w - seg_w - 10;
            if (90..=110).contains(&ry) && (seg_x..=seg_x + seg_w).contains(&rx) {
                let cell_w = (seg_w - 4) / 4;
                let wi = (((rx - seg_x - 2).max(0)) / cell_w.max(1)).clamp(0, 3) as usize;
                self.switch_prog_word(WordSize::ALL[wi]);
                return;
            }
            if (112..=192).contains(&ry) {
                let ri = ((ry - 112) / 20).clamp(0, 3);
                let new_base = match ri {
                    0 => 16,
                    1 => 10,
                    2 => 8,
                    _ => 2,
                };
                if self.prog_base == new_base {
                    let copied = format_in_base(self.prog_val, new_base, self.prog_word);
                    out.copy_text = Some(copied.clone());
                    out.toast = Some(if tr {
                        format!("{copied} kopyalandı")
                    } else {
                        format!("Copied {copied}")
                    });
                } else {
                    self.switch_prog_base(new_base);
                }
            }
            return;
        }

        // 2. Interactive 64-Bit Clickable Binary Bit Matrix (`200..292`)
        if (16..=16 + w).contains(&rx) && (200..=292).contains(&ry) {
            let (bit_w, bit_gap, nib_gap, mat_x0) = Self::bit_matrix_metrics(w);
            let row = (ry - 207) / 20;
            let in_ry = (ry - 207) % 20;
            if (0..4).contains(&row) && (0..=17).contains(&in_ry) {
                let hi_bit = 63 - (row as u32) * 16;
                for col in 0..16i32 {
                    let nib = col / 4;
                    let cx = 16 + mat_x0 + col * (bit_w + bit_gap) + nib * nib_gap;
                    if (cx..=cx + bit_w).contains(&rx) {
                        let bit_idx = hi_bit - (col as u32);
                        if bit_idx < self.prog_word.bits() {
                            self.prog_val = toggle_bit(self.prog_val, bit_idx, self.prog_word);
                            self.prog_expr = if self.prog_val == 0 {
                                String::new()
                            } else {
                                format_in_base(self.prog_val, self.prog_base, self.prog_word)
                            };
                            self.prog_error = None;
                            self.prog_just_eval = true;
                        }
                        return;
                    }
                }
            }
            return;
        }

        // 3. Programmer 5×7 Keypad (`298..wh-12`)
        let pad_y = 298;
        let avail_h = (wh - 12 - 298).max(165);
        let gap = 5;
        let kw = (w - gap * 6) / 7;
        let kh = (avail_h - gap * 4) / 5;
        if rx < 16 || ry < pad_y {
            return;
        }
        let row = (ry - pad_y) / (kh + gap);
        let in_ry = (ry - pad_y) % (kh + gap);
        if !(0..5).contains(&row) || in_ry > kh {
            return;
        }
        let zero_x = 16 + 3 * (kw + gap);
        let zero_w = kw * 2 + gap;
        if row == 4 && (zero_x..=zero_x + zero_w).contains(&rx) {
            self.trigger_press(331, true);
            self.push_prog_key("0");
            return;
        }
        let col = (rx - 16) / (kw + gap);
        let in_cx = (rx - 16) % (kw + gap);
        if !(0..7).contains(&col) || in_cx > kw {
            return;
        }
        let (lbl, _, radix_req) = self.prog_keypad_spec()[row as usize][col as usize];
        if radix_req > self.prog_base {
            return;
        }
        let kid = 300 + (row * 7 + col) as u16;
        self.trigger_press(kid, true);
        self.push_prog_key(lbl);
    }

    fn push_prog_key(&mut self, lbl: &str) {
        self.prog_error = None;
        match lbl {
            "AC" | "CE" => {
                self.prog_expr.clear();
                self.prog_val = 0;
                self.prog_just_eval = false;
            }
            "⌫" => {
                self.prog_just_eval = false;
                self.prog_expr.pop();
                self.refresh_prog_preview();
            }
            "=" => self.commit_prog_equals(),
            "±" => {
                self.prog_val = self.prog_val.wrapping_neg() & self.prog_word.mask();
                self.prog_expr = format_in_base(self.prog_val, self.prog_base, self.prog_word);
                self.prog_just_eval = true;
            }
            "NOT" => {
                if self.prog_expr.trim().is_empty() || self.prog_just_eval {
                    self.prog_val = (!self.prog_val) & self.prog_word.mask();
                    self.prog_expr = format_in_base(self.prog_val, self.prog_base, self.prog_word);
                    self.prog_just_eval = true;
                } else {
                    self.prog_expr.push_str("NOT ");
                }
            }
            "AND" | "OR" | "XOR" | "LSH" | "RSH" | "MOD" => {
                self.prog_just_eval = false;
                if self.prog_expr.is_empty() {
                    let cur = format_in_base(self.prog_val, self.prog_base, self.prog_word);
                    self.prog_expr = format!("{cur} {lbl} ");
                } else {
                    self.prog_expr.push_str(&format!(" {lbl} "));
                }
            }
            "÷" => {
                self.prog_just_eval = false;
                self.prog_expr.push_str(" / ");
            }
            "×" => {
                self.prog_just_eval = false;
                self.prog_expr.push_str(" * ");
            }
            "−" => {
                self.prog_just_eval = false;
                self.prog_expr.push_str(" - ");
            }
            "+" => {
                self.prog_just_eval = false;
                self.prog_expr.push_str(" + ");
            }
            "(" | ")" | "0x" => {
                if self.prog_just_eval && lbl != ")" {
                    self.prog_expr.clear();
                    self.prog_just_eval = false;
                }
                self.prog_expr.push_str(lbl);
                self.refresh_prog_preview();
            }
            digit => {
                if self.prog_just_eval {
                    self.prog_expr.clear();
                    self.prog_just_eval = false;
                }
                self.prog_expr.push_str(digit);
                self.refresh_prog_preview();
            }
        }
    }

    fn click_graph_convert(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, tr: bool, out: &mut CalcClickOutcome) {
        let (fx_r, plot_r, conv_r) = Self::graph_stage_rects(ww, wh);

        // 1. `f(x)` bar + Preset / Zoom buttons
        if (fx_r.1..=fx_r.1 + fx_r.3).contains(&ry) && (fx_r.0..=fx_r.0 + fx_r.2).contains(&rx) {
            let right_btns_w = 152;
            let inp_w = (fx_r.2 - right_btns_w - 8).max(140);
            if rx <= fx_r.0 + inp_w {
                self.graph_focus = GraphFocus::FunctionExpr;
                return;
            }
            let mut ctl_x = fx_r.0 + inp_w + 8;
            for (idx, cw_b) in [56, 26, 26, 32].into_iter().enumerate() {
                if (ctl_x..=ctl_x + cw_b).contains(&rx) {
                    match idx {
                        0 => {
                            self.graph_preset_idx = (self.graph_preset_idx + 1) % GRAPH_PRESETS.len();
                            self.graph_expr = GRAPH_PRESETS[self.graph_preset_idx].to_string();
                            self.recompile_graph();
                        }
                        1 => self.graph_view.zoom(1.0 / 1.35),
                        2 => self.graph_view.zoom(1.35),
                        _ => {
                            self.graph_view = GraphView { cx: 0.0, cy: 0.0, scale: 38.0 };
                        }
                    }
                    return;
                }
                ctl_x += cw_b + 4;
            }
            return;
        }

        // 2. Plot drag start
        if (plot_r.0..=plot_r.0 + plot_r.2).contains(&rx) && (plot_r.1..=plot_r.1 + plot_r.3).contains(&ry) {
            self.graph_dragging = true;
            self.graph_drag_last = (rx, ry);
            return;
        }

        // 3. Unit Converter bento
        if (conv_r.0..=conv_r.0 + conv_r.2).contains(&rx) && (conv_r.1..=conv_r.1 + conv_r.3).contains(&ry) {
            let cx = conv_r.0;
            let cy = conv_r.1;
            let cw = conv_r.2;
            // Category pills (`cy + 8 .. cy + 32`)
            if (cy + 8..=cy + 32).contains(&ry) {
                let cat_w = (cw - 24 - 18) / 4;
                for (ci, cat) in UnitCategory::ALL.iter().enumerate() {
                    let px = cx + 12 + (ci as i32) * (cat_w + 6);
                    if (px..=px + cat_w).contains(&rx) {
                        if self.conv_cat != *cat {
                            self.conv_cat = *cat;
                            let (f, t, sample) = match *cat {
                                UnitCategory::Length => (3, 2, "1.5"),      // 1.5 km = 1,500 m
                                UnitCategory::Data => (6, 7, "1024"),       // 1,024 MiB = 1 GiB
                                UnitCategory::Temperature => (0, 1, "100"), // 100 °C = 212 °F
                                UnitCategory::Time => (2, 3, "90"),         // 90 min = 1.5 h
                            };
                            self.conv_from = f;
                            self.conv_to = t;
                            self.conv_input = sample.into();
                        }
                        return;
                    }
                }
            }

            // Middle boxes (`cy + 40 .. cy + 98`)
            let box_y = cy + 40;
            let swap_w = 34;
            let side_w = (cw - 24 - swap_w - 16) / 2;
            let fx_b = cx + 12;
            let sw_x = fx_b + side_w + 8;
            let tx_b = sw_x + swap_w + 8;
            if (box_y..=box_y + 58).contains(&ry) {
                if (fx_b..=fx_b + side_w).contains(&rx) {
                    self.graph_focus = GraphFocus::ConverterInput;
                    self.conv_pick_to = false;
                } else if (sw_x..=sw_x + swap_w).contains(&rx) {
                    std::mem::swap(&mut self.conv_from, &mut self.conv_to);
                } else if (tx_b..=tx_b + side_w).contains(&rx) {
                    self.conv_pick_to = true;
                    if let Some(val) = self.converted_value_canon() {
                        let disp = group_thousands(&val, tr);
                        out.copy_text = Some(val);
                        out.toast = Some(if tr {
                            format!("{disp} kopyalandı")
                        } else {
                            format!("Copied {disp}")
                        });
                    }
                }
                return;
            }

            // Bottom quick unit chips (`cy + 108 .. cy + 134`)
            let chip_y = cy + 108;
            if (chip_y..=chip_y + 26).contains(&ry) {
                let list = units(self.conv_cat);
                let n_u = list.len().max(1) as i32;
                let chip_gap = 4;
                let chip_w = ((cw - 24 - chip_gap * (n_u - 1)) / n_u).clamp(32, 96);
                let total_chips_w = n_u * chip_w + (n_u - 1) * chip_gap;
                let chip_x0 = cx + (cw - total_chips_w) / 2;
                for ui in 0..list.len() {
                    let ux = chip_x0 + (ui as i32) * (chip_w + chip_gap);
                    if (ux..=ux + chip_w).contains(&rx) {
                        if self.conv_pick_to {
                            self.conv_to = ui;
                        } else {
                            self.conv_from = ui;
                        }
                        return;
                    }
                }
            }
        }
    }

    pub fn on_mouse_wheel(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, delta_y: i32) {
        match self.mode {
            CalcMode::Standard | CalcMode::Scientific => {
                let sci = self.mode == CalcMode::Scientific;
                let (drx, dry, drw, drh) = Self::std_display_rect(ww, wh, sci);
                if (drx..=drx + drw).contains(&rx) && (dry..=dry + drh).contains(&ry) {
                    let tape_max_rows = if drh >= 132 { 3usize } else { 2usize };
                    let max_sc = self.history.len().saturating_sub(tape_max_rows);
                    if delta_y < 0 {
                        self.tape_scroll = (self.tape_scroll + 1).min(max_sc);
                    } else {
                        self.tape_scroll = self.tape_scroll.saturating_sub(1);
                    }
                }
            }
            CalcMode::GraphConvert => {
                let (_, plot_r, _) = Self::graph_stage_rects(ww, wh);
                if (plot_r.0..=plot_r.0 + plot_r.2).contains(&rx)
                    && (plot_r.1..=plot_r.1 + plot_r.3).contains(&ry)
                {
                    let factor = if delta_y < 0 { 1.18 } else { 1.0 / 1.18 };
                    self.graph_view.zoom(factor);
                }
            }
            CalcMode::Programmer => {}
        }
    }

    pub fn on_key_char(&mut self, ch: u32, locale: usize) -> bool {
        let tr = locale == 1;
        match self.mode {
            CalcMode::Standard | CalcMode::Scientific => {
                if ch == 13 || ch == b'=' as u32 {
                    self.trigger_press(if self.mode == CalcMode::Scientific { 241 } else { 123 }, false);
                    self.commit_equals(tr);
                    return true;
                }
                if ch == 27 {
                    self.trigger_press(if self.mode == CalcMode::Scientific { 203 } else { 100 }, false);
                    self.clear_all();
                    return true;
                }
                if ch == 8 || ch == 127 {
                    self.trigger_press(if self.mode == CalcMode::Scientific { 206 } else { 103 }, false);
                    self.backspace();
                    return true;
                }
                let Some(c) = char::from_u32(ch) else {
                    return false;
                };
                match c {
                    '0'..='9' => {
                        self.push_digit_or_dot(c);
                        true
                    }
                    '.' => {
                        self.push_digit_or_dot('.');
                        true
                    }
                    ',' => {
                        if comma_is_arg_separator(&self.expr) {
                            self.just_evaluated = false;
                            self.expr.push(',');
                            self.refresh_live_preview();
                        } else {
                            self.push_digit_or_dot('.');
                        }
                        true
                    }
                    '+' | '-' | '*' | '/' | '^' | '%' | '!' => {
                        let s = c.to_string();
                        self.push_token(&s, true);
                        true
                    }
                    '(' => {
                        self.push_token("(", false);
                        true
                    }
                    ')' => {
                        self.push_token(")", true);
                        true
                    }
                    _ if c.is_ascii_alphabetic() => {
                        let s = c.to_ascii_lowercase().to_string();
                        self.push_token(&s, false);
                        true
                    }
                    _ => false,
                }
            }
            CalcMode::Programmer => {
                if ch == 13 || ch == b'=' as u32 {
                    self.commit_prog_equals();
                    return true;
                }
                if ch == 27 {
                    self.push_prog_key("AC");
                    return true;
                }
                if ch == 8 || ch == 127 {
                    self.push_prog_key("⌫");
                    return true;
                }
                let Some(c) = char::from_u32(ch) else {
                    return false;
                };
                if let Some(d) = c.to_digit(16)
                    && d < self.prog_base
                {
                    let up = c.to_ascii_uppercase().to_string();
                    self.push_prog_key(&up);
                    return true;
                }
                if matches!(c, '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '~' | '<' | '>' | '(' | ')' | ' ' | 'x' | 'X' | 'b' | 'B' | 'o' | 'O') {
                    if self.prog_just_eval && !matches!(c, '+' | '-' | '*' | '/' | '%' | '&' | '|' | '^' | '<' | '>') {
                        self.prog_expr.clear();
                    }
                    self.prog_just_eval = false;
                    self.prog_expr.push(c);
                    self.refresh_prog_preview();
                    return true;
                }
                false
            }
            CalcMode::GraphConvert => match self.graph_focus {
                GraphFocus::FunctionExpr => {
                    if ch == 8 || ch == 127 {
                        self.graph_expr.pop();
                        self.recompile_graph();
                        return true;
                    }
                    if ch == 27 {
                        self.graph_expr.clear();
                        self.recompile_graph();
                        return true;
                    }
                    if let Some(c) = char::from_u32(ch)
                        && !c.is_control()
                        && self.graph_expr.chars().count() < 80
                    {
                        self.graph_expr.push(c);
                        self.recompile_graph();
                        return true;
                    }
                    false
                }
                GraphFocus::ConverterInput => {
                    if ch == 8 || ch == 127 {
                        self.conv_input.pop();
                        return true;
                    }
                    if ch == 27 {
                        self.conv_input.clear();
                        return true;
                    }
                    if let Some(c) = char::from_u32(ch) {
                        if c.is_ascii_digit() && self.conv_input.len() < 18 {
                            self.conv_input.push(c);
                            return true;
                        }
                        if (c == '.' || c == ',') && !self.conv_input.contains('.') {
                            if self.conv_input.is_empty() {
                                self.conv_input.push('0');
                            }
                            self.conv_input.push('.');
                            return true;
                        }
                        if c == '-' && self.conv_input.is_empty() {
                            self.conv_input.push('-');
                            return true;
                        }
                    }
                    false
                }
            },
        }
    }
}
