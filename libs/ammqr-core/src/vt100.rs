// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Complete `#![no_std]` `#![forbid(unsafe_code)]` VT100 / XTerm-256 / 24-Bit
//! TrueColor Terminal Emulator, `termios` Discipline, `TIOCGWINSZ`, Alternate
//! Screen Buffer (`\x1b[?1049h`/`l`), UTF-8 Braille/Box/Block Decoder, and
//! SGR Mouse Tracking (`?1000h`/`?1002h`/`?1003h`/`?1006h`) for `ShellX`.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const DEFAULT_FG: u32 = 0x00EF_ECE6; // Imperium marble ivory
pub const DEFAULT_BG: u32 = 0x000B_0B0E; // Matte obsidian basalt

pub const ATTR_BOLD: u8 = 1 << 0;
pub const ATTR_DIM: u8 = 1 << 1;
pub const ATTR_ITALIC: u8 = 1 << 2;
pub const ATTR_UNDERLINE: u8 = 1 << 3;
pub const ATTR_INVERSE: u8 = 1 << 4;

/// POSIX Linux `struct termios` (x86_64 & AArch64 compatible 60-byte layout).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinuxTermios {
    pub c_iflag: u32,
    pub c_oflag: u32,
    pub c_cflag: u32,
    pub c_lflag: u32,
    pub c_line: u8,
    pub c_cc: [u8; 32],
    pub c_ispeed: u32,
    pub c_ospeed: u32,
}

pub const LFLAG_ISIG: u32 = 0x0001;
pub const LFLAG_ICANON: u32 = 0x0002;
pub const LFLAG_ECHO: u32 = 0x0008;
pub const IFLAG_ICRNL: u32 = 0x0100;
pub const OFLAG_OPOST: u32 = 0x0001;
pub const OFLAG_ONLCR: u32 = 0x0004;

impl Default for LinuxTermios {
    fn default() -> Self {
        let mut cc = [0u8; 32];
        cc[0] = 3; // VINTR = ^C
        cc[1] = 28; // VQUIT = ^\
        cc[2] = 127; // VERASE
        cc[3] = 21; // VKILL = ^U
        cc[4] = 4; // VEOF = ^D
        cc[5] = 0; // VTIME
        cc[6] = 1; // VMIN
        Self {
            c_iflag: IFLAG_ICRNL,
            c_oflag: OFLAG_OPOST | OFLAG_ONLCR,
            c_cflag: 0x00BF, // CS8 | CREAD | B38400
            c_lflag: LFLAG_ISIG | LFLAG_ICANON | LFLAG_ECHO,
            c_line: 0,
            c_cc: cc,
            c_ispeed: 38400,
            c_ospeed: 38400,
        }
    }
}

impl LinuxTermios {
    pub fn is_raw(&self) -> bool {
        (self.c_lflag & LFLAG_ICANON) == 0
    }

    /// Serializes to exact Linux kernel `TCGETS` (`0x5401`) 36-byte `struct termios` (`NCCS = 19`).
    pub fn to_bytes(&self) -> [u8; 36] {
        let mut b = [0u8; 36];
        b[0..4].copy_from_slice(&self.c_iflag.to_le_bytes());
        b[4..8].copy_from_slice(&self.c_oflag.to_le_bytes());
        b[8..12].copy_from_slice(&self.c_cflag.to_le_bytes());
        b[12..16].copy_from_slice(&self.c_lflag.to_le_bytes());
        b[16] = self.c_line;
        b[17..36].copy_from_slice(&self.c_cc[..19]);
        b
    }

    /// Serializes to exact Linux kernel `TCGETS2` (`0x802C542A`) 44-byte `struct termios2`.
    pub fn to_termios2_bytes(&self) -> [u8; 44] {
        let mut b = [0u8; 44];
        b[0..36].copy_from_slice(&self.to_bytes());
        b[36..40].copy_from_slice(&self.c_ispeed.to_le_bytes());
        b[40..44].copy_from_slice(&self.c_ospeed.to_le_bytes());
        b
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 36 {
            return None;
        }
        let mut cc = [0u8; 32];
        cc[..19].copy_from_slice(&b[17..36]);
        let ispeed = if b.len() >= 40 {
            u32::from_le_bytes([b[36], b[37], b[38], b[39]])
        } else {
            38400
        };
        let ospeed = if b.len() >= 44 {
            u32::from_le_bytes([b[40], b[41], b[42], b[43]])
        } else {
            38400
        };
        Some(Self {
            c_iflag: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            c_oflag: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            c_cflag: u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
            c_lflag: u32::from_le_bytes([b[12], b[13], b[14], b[15]]),
            c_line: b[16],
            c_cc: cc,
            c_ispeed: ispeed,
            c_ospeed: ospeed,
        })
    }
}

/// POSIX `struct winsize` (`TIOCGWINSZ` / `TIOCSWINSZ`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinSize {
    pub ws_row: u16,
    pub ws_col: u16,
    pub ws_xpixel: u16,
    pub ws_ypixel: u16,
}

impl WinSize {
    pub fn to_bytes(&self) -> [u8; 8] {
        let mut b = [0u8; 8];
        b[0..2].copy_from_slice(&self.ws_row.to_le_bytes());
        b[2..4].copy_from_slice(&self.ws_col.to_le_bytes());
        b[4..6].copy_from_slice(&self.ws_xpixel.to_le_bytes());
        b[6..8].copy_from_slice(&self.ws_ypixel.to_le_bytes());
        b
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermCell {
    pub ch: char,
    pub fg: u32,
    pub bg: u32,
    pub attr: u8,
}

impl Default for TermCell {
    fn default() -> Self {
        Self {
            ch: ' ',
            fg: DEFAULT_FG,
            bg: DEFAULT_BG,
            attr: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParseState {
    Ground,
    Esc,
    Csi,
    Osc,
    Charset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEventKind {
    Press(u8),   // 0=left, 1=middle, 2=right
    Release(u8),
    Move(u8),
    WheelUp,
    WheelDown,
}

/// Complete VT100/XTerm-256/24-bit TrueColor terminal state machine.
pub struct Vt100Screen {
    pub cols: usize,
    pub rows: usize,
    pub cur_x: usize,
    pub cur_y: usize,
    pub cursor_visible: bool,
    pub fg: u32,
    pub bg: u32,
    pub attr: u8,
    pub alt_screen: bool,
    pub mouse_click: bool,  // ?1000h
    pub mouse_drag: bool,   // ?1002h
    pub mouse_any: bool,    // ?1003h
    pub mouse_sgr: bool,    // ?1006h
    pub bracketed_paste: bool,
    pub termios: LinuxTermios,
    pub title: String,
    pub sigwinch_pending: bool,
    pub truecolor_ops: u64,
    pub braille_cells_written: u64,
    pub box_cells_written: u64,
    primary: Vec<TermCell>,
    alternate: Vec<TermCell>,
    saved_cur: (usize, usize),
    scroll_top: usize,
    scroll_bottom: usize,
    state: ParseState,
    csi_buf: Vec<u8>,
    osc_buf: Vec<u8>,
    utf8_buf: [u8; 4],
    utf8_len: usize,
    utf8_need: usize,
}

impl Vt100Screen {
    pub fn new(cols: usize, rows: usize) -> Self {
        let cols = cols.max(16);
        let rows = rows.max(8);
        Self {
            cols,
            rows,
            cur_x: 0,
            cur_y: 0,
            cursor_visible: true,
            fg: DEFAULT_FG,
            bg: DEFAULT_BG,
            attr: 0,
            alt_screen: false,
            mouse_click: false,
            mouse_drag: false,
            mouse_any: false,
            mouse_sgr: false,
            bracketed_paste: false,
            termios: LinuxTermios::default(),
            title: String::from("ShellX"),
            sigwinch_pending: false,
            truecolor_ops: 0,
            braille_cells_written: 0,
            box_cells_written: 0,
            primary: vec![TermCell::default(); cols * rows],
            alternate: vec![TermCell::default(); cols * rows],
            saved_cur: (0, 0),
            scroll_top: 0,
            scroll_bottom: rows - 1,
            state: ParseState::Ground,
            csi_buf: Vec::with_capacity(64),
            osc_buf: Vec::with_capacity(64),
            utf8_buf: [0; 4],
            utf8_len: 0,
            utf8_need: 0,
        }
    }

    pub fn winsize(&self, cell_w: u16, cell_h: u16) -> WinSize {
        WinSize {
            ws_row: self.rows as u16,
            ws_col: self.cols as u16,
            ws_xpixel: (self.cols as u16).saturating_mul(cell_w),
            ws_ypixel: (self.rows as u16).saturating_mul(cell_h),
        }
    }

    pub fn resize(&mut self, new_cols: usize, new_rows: usize) {
        let new_cols = new_cols.max(16);
        let new_rows = new_rows.max(8);
        if new_cols == self.cols && new_rows == self.rows {
            return;
        }
        let mut next_pri = vec![TermCell::default(); new_cols * new_rows];
        let mut next_alt = vec![TermCell::default(); new_cols * new_rows];
        let copy_r = self.rows.min(new_rows);
        let copy_c = self.cols.min(new_cols);
        for y in 0..copy_r {
            for x in 0..copy_c {
                next_pri[y * new_cols + x] = self.primary[y * self.cols + x];
                next_alt[y * new_cols + x] = self.alternate[y * self.cols + x];
            }
        }
        self.cols = new_cols;
        self.rows = new_rows;
        self.primary = next_pri;
        self.alternate = next_alt;
        self.cur_x = self.cur_x.min(new_cols - 1);
        self.cur_y = self.cur_y.min(new_rows - 1);
        self.scroll_top = 0;
        self.scroll_bottom = new_rows - 1;
        self.sigwinch_pending = true;
    }

    #[inline]
    pub fn cells(&self) -> &[TermCell] {
        if self.alt_screen {
            &self.alternate
        } else {
            &self.primary
        }
    }

    #[inline]
    fn cells_mut(&mut self) -> &mut [TermCell] {
        if self.alt_screen {
            &mut self.alternate
        } else {
            &mut self.primary
        }
    }

    pub fn cell_at(&self, col: usize, row: usize) -> TermCell {
        if col < self.cols && row < self.rows {
            self.cells()[row * self.cols + col]
        } else {
            TermCell::default()
        }
    }

    /// Encodes a hardware mouse event into an XTerm SGR (`\x1b[<btn;col;rowM`/`m`)
    /// or legacy X10 sequence when mouse tracking is enabled by the running TUI app.
    pub fn encode_mouse_event(&self, kind: MouseEventKind, col_0: usize, row_0: usize) -> Option<Vec<u8>> {
        if !(self.mouse_click || self.mouse_drag || self.mouse_any) {
            return None;
        }
        let col = col_0.min(self.cols.saturating_sub(1)) + 1;
        let row = row_0.min(self.rows.saturating_sub(1)) + 1;
        let (btn, suffix) = match kind {
            MouseEventKind::Press(b) => (b & 3, 'M'),
            MouseEventKind::Release(b) => (b & 3, 'm'),
            MouseEventKind::Move(b) => {
                if !self.mouse_drag && !self.mouse_any {
                    return None;
                }
                (32 + (b & 3), 'M')
            }
            MouseEventKind::WheelUp => (64, 'M'),
            MouseEventKind::WheelDown => (65, 'M'),
        };
        if self.mouse_sgr {
            Some(format!("\x1b[<{btn};{col};{row}{suffix}").into_bytes())
        } else {
            let cb = 32u8.saturating_add(if suffix == 'm' { 3 } else { btn });
            let cx = 32u8.saturating_add((col as u8).min(222));
            let cy = 32u8.saturating_add((row as u8).min(222));
            Some(vec![0x1B, b'[', b'M', cb, cx, cy])
        }
    }

    /// Feeds raw PTY output bytes (ANSI/UTF-8) into the terminal screen.
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.feed_byte(b);
        }
    }

    fn feed_byte(&mut self, b: u8) {
        match self.state {
            ParseState::Ground => {
                if self.utf8_need > 0 {
                    if (b & 0xC0) == 0x80 {
                        self.utf8_buf[self.utf8_len] = b;
                        self.utf8_len += 1;
                        if self.utf8_len == self.utf8_need {
                            if let Ok(s) = core::str::from_utf8(&self.utf8_buf[..self.utf8_len])
                                && let Some(ch) = s.chars().next()
                            {
                                self.put_char(ch);
                            }
                            self.utf8_len = 0;
                            self.utf8_need = 0;
                        }
                        return;
                    } else {
                        self.utf8_len = 0;
                        self.utf8_need = 0;
                    }
                }
                match b {
                    0x1B => self.state = ParseState::Esc,
                    b'\r' => self.cur_x = 0,
                    b'\n' | 0x0B | 0x0C => self.line_feed(),
                    0x08 => self.cur_x = self.cur_x.saturating_sub(1),
                    b'\t' => {
                        self.cur_x = ((self.cur_x / 8) + 1) * 8;
                        if self.cur_x >= self.cols {
                            self.cur_x = self.cols - 1;
                        }
                    }
                    0x07 | 0x00 => {}
                    0x20..=0x7E => self.put_char(b as char),
                    0xC2..=0xDF => {
                        self.utf8_buf[0] = b;
                        self.utf8_len = 1;
                        self.utf8_need = 2;
                    }
                    0xE0..=0xEF => {
                        self.utf8_buf[0] = b;
                        self.utf8_len = 1;
                        self.utf8_need = 3;
                    }
                    0xF0..=0xF4 => {
                        self.utf8_buf[0] = b;
                        self.utf8_len = 1;
                        self.utf8_need = 4;
                    }
                    _ => {}
                }
            }
            ParseState::Esc => match b {
                b'[' => {
                    self.csi_buf.clear();
                    self.state = ParseState::Csi;
                }
                b']' => {
                    self.osc_buf.clear();
                    self.state = ParseState::Osc;
                }
                b'(' | b')' | b'*' | b'+' => {
                    self.state = ParseState::Charset;
                }
                b'7' => {
                    self.saved_cur = (self.cur_x, self.cur_y);
                    self.state = ParseState::Ground;
                }
                b'8' => {
                    self.cur_x = self.saved_cur.0.min(self.cols - 1);
                    self.cur_y = self.saved_cur.1.min(self.rows - 1);
                    self.state = ParseState::Ground;
                }
                b'M' => {
                    if self.cur_y > self.scroll_top {
                        self.cur_y -= 1;
                    }
                    self.state = ParseState::Ground;
                }
                b'c' => {
                    self.reset();
                    self.state = ParseState::Ground;
                }
                _ => self.state = ParseState::Ground,
            },
            ParseState::Charset => {
                self.state = ParseState::Ground;
            }
            ParseState::Osc => {
                if b == 0x07 {
                    self.handle_osc();
                    self.state = ParseState::Ground;
                } else if b == 0x1B {
                    self.handle_osc();
                    self.state = ParseState::Esc;
                } else if self.osc_buf.len() < 128 {
                    self.osc_buf.push(b);
                }
            }
            ParseState::Csi => {
                if (0x40..=0x7E).contains(&b) {
                    self.handle_csi(b);
                    self.state = ParseState::Ground;
                } else if self.csi_buf.len() < 96 {
                    self.csi_buf.push(b);
                }
            }
        }
    }

    fn reset(&mut self) {
        self.fg = DEFAULT_FG;
        self.bg = DEFAULT_BG;
        self.attr = 0;
        self.cur_x = 0;
        self.cur_y = 0;
        self.alt_screen = false;
        self.cursor_visible = true;
        self.mouse_click = false;
        self.mouse_drag = false;
        self.mouse_any = false;
        self.mouse_sgr = false;
        self.primary.fill(TermCell::default());
        self.alternate.fill(TermCell::default());
    }

    fn put_char(&mut self, ch: char) {
        if self.cur_x >= self.cols {
            self.cur_x = 0;
            self.line_feed();
        }
        let cp = ch as u32;
        if (0x2800..=0x28FF).contains(&cp) {
            self.braille_cells_written = self.braille_cells_written.saturating_add(1);
        } else if (0x2500..=0x259F).contains(&cp) {
            self.box_cells_written = self.box_cells_written.saturating_add(1);
        }
        let cell = TermCell {
            ch,
            fg: self.fg,
            bg: self.bg,
            attr: self.attr,
        };
        let idx = self.cur_y * self.cols + self.cur_x;
        self.cells_mut()[idx] = cell;
        self.cur_x += 1;
    }

    fn line_feed(&mut self) {
        if self.cur_y == self.scroll_bottom {
            self.scroll_up_region(1);
        } else if self.cur_y + 1 < self.rows {
            self.cur_y += 1;
        }
    }

    fn scroll_up_region(&mut self, n: usize) {
        let top = self.scroll_top;
        let bot = self.scroll_bottom;
        if top >= bot || n == 0 {
            return;
        }
        let cols = self.cols;
        let blank = TermCell {
            ch: ' ',
            fg: self.fg,
            bg: self.bg,
            attr: 0,
        };
        let buf = self.cells_mut();
        for _ in 0..n.min(bot - top + 1) {
            for y in top..bot {
                let dst = y * cols;
                let src = (y + 1) * cols;
                buf.copy_within(src..src + cols, dst);
            }
            for x in 0..cols {
                buf[bot * cols + x] = blank;
            }
        }
    }

    fn handle_osc(&mut self) {
        if let Ok(s) = core::str::from_utf8(&self.osc_buf)
            && let Some((code, val)) = s.split_once(';')
            && (code == "0" || code == "2")
        {
            self.title = String::from(val);
        }
    }

    fn parse_params(&self, slice: &[u8]) -> Vec<u32> {
        let Ok(s) = core::str::from_utf8(slice) else {
            return Vec::new();
        };
        if s.is_empty() {
            return Vec::new();
        }
        s.split(';')
            .map(|tok| tok.parse::<u32>().unwrap_or(0))
            .collect()
    }

    fn handle_csi(&mut self, final_byte: u8) {
        let is_priv = self.csi_buf.first() == Some(&b'?');
        let raw = if is_priv {
            &self.csi_buf[1..]
        } else {
            &self.csi_buf[..]
        };
        let params = self.parse_params(raw);
        let p0 = params.first().copied().unwrap_or(0);
        let p1 = params.get(1).copied().unwrap_or(0);

        if is_priv {
            let enable = final_byte == b'h';
            if final_byte == b'h' || final_byte == b'l' {
                for &code in &params {
                    match code {
                        25 => self.cursor_visible = enable,
                        1049 | 1047 | 47 => {
                            if enable && !self.alt_screen {
                                self.saved_cur = (self.cur_x, self.cur_y);
                                self.alt_screen = true;
                                self.alternate.fill(TermCell::default());
                                self.cur_x = 0;
                                self.cur_y = 0;
                            } else if !enable && self.alt_screen {
                                self.alt_screen = false;
                                self.cur_x = self.saved_cur.0.min(self.cols - 1);
                                self.cur_y = self.saved_cur.1.min(self.rows - 1);
                            }
                        }
                        1000 => self.mouse_click = enable,
                        1002 => self.mouse_drag = enable,
                        1003 => self.mouse_any = enable,
                        1006 => self.mouse_sgr = enable,
                        2004 => self.bracketed_paste = enable,
                        _ => {}
                    }
                }
            }
            return;
        }

        match final_byte {
            b'H' | b'f' => {
                let row = p0.saturating_sub(1) as usize;
                let col = p1.saturating_sub(1) as usize;
                self.cur_y = row.min(self.rows - 1);
                self.cur_x = col.min(self.cols - 1);
            }
            b'A' => self.cur_y = self.cur_y.saturating_sub(p0.max(1) as usize),
            b'B' => self.cur_y = (self.cur_y + p0.max(1) as usize).min(self.rows - 1),
            b'C' => self.cur_x = (self.cur_x + p0.max(1) as usize).min(self.cols - 1),
            b'D' => self.cur_x = self.cur_x.saturating_sub(p0.max(1) as usize),
            b'G' => self.cur_x = (p0.saturating_sub(1) as usize).min(self.cols - 1),
            b'd' => self.cur_y = (p0.saturating_sub(1) as usize).min(self.rows - 1),
            b'J' => {
                let blank = TermCell {
                    ch: ' ',
                    fg: self.fg,
                    bg: self.bg,
                    attr: 0,
                };
                let cur_idx = self.cur_y * self.cols + self.cur_x;
                let total = self.cols * self.rows;
                let buf = self.cells_mut();
                match p0 {
                    0 => {
                        for c in &mut buf[cur_idx.min(total)..total] {
                            *c = blank;
                        }
                    }
                    1 => {
                        for c in &mut buf[..=cur_idx.min(total - 1)] {
                            *c = blank;
                        }
                    }
                    2 | 3 => buf.fill(blank),
                    _ => {}
                }
            }
            b'K' => {
                let blank = TermCell {
                    ch: ' ',
                    fg: self.fg,
                    bg: self.bg,
                    attr: 0,
                };
                let row_start = self.cur_y * self.cols;
                let row_end = row_start + self.cols;
                let cur_idx = (row_start + self.cur_x).min(row_end);
                let buf = self.cells_mut();
                match p0 {
                    0 => {
                        for c in &mut buf[cur_idx..row_end] {
                            *c = blank;
                        }
                    }
                    1 => {
                        for c in &mut buf[row_start..cur_idx.min(row_end)] {
                            *c = blank;
                        }
                    }
                    2 => {
                        for c in &mut buf[row_start..row_end] {
                            *c = blank;
                        }
                    }
                    _ => {}
                }
            }
            b'X' => {
                let n = p0.max(1) as usize;
                let blank = TermCell {
                    ch: ' ',
                    fg: self.fg,
                    bg: self.bg,
                    attr: 0,
                };
                let row_start = self.cur_y * self.cols;
                let cols = self.cols;
                let cx = self.cur_x;
                let buf = self.cells_mut();
                for x in cx..(cx + n).min(cols) {
                    buf[row_start + x] = blank;
                }
            }
            b'r' => {
                let top = p0.saturating_sub(1) as usize;
                let bot = if p1 == 0 {
                    self.rows - 1
                } else {
                    (p1.saturating_sub(1) as usize).min(self.rows - 1)
                };
                if top < bot {
                    self.scroll_top = top;
                    self.scroll_bottom = bot;
                }
            }
            b'S' => self.scroll_up_region(p0.max(1) as usize),
            b's' => self.saved_cur = (self.cur_x, self.cur_y),
            b'u' => {
                self.cur_x = self.saved_cur.0.min(self.cols - 1);
                self.cur_y = self.saved_cur.1.min(self.rows - 1);
            }
            b'm' => self.handle_sgr(&params),
            _ => {}
        }
    }

    fn handle_sgr(&mut self, params: &[u32]) {
        if params.is_empty() {
            self.fg = DEFAULT_FG;
            self.bg = DEFAULT_BG;
            self.attr = 0;
            return;
        }
        let mut i = 0usize;
        while i < params.len() {
            match params[i] {
                0 => {
                    self.fg = DEFAULT_FG;
                    self.bg = DEFAULT_BG;
                    self.attr = 0;
                }
                1 => self.attr |= ATTR_BOLD,
                2 => self.attr |= ATTR_DIM,
                3 => self.attr |= ATTR_ITALIC,
                4 => self.attr |= ATTR_UNDERLINE,
                7 => self.attr |= ATTR_INVERSE,
                22 => self.attr &= !(ATTR_BOLD | ATTR_DIM),
                23 => self.attr &= !ATTR_ITALIC,
                24 => self.attr &= !ATTR_UNDERLINE,
                27 => self.attr &= !ATTR_INVERSE,
                30..=37 => self.fg = ansi16_rgb((params[i] - 30) as u8),
                39 => self.fg = DEFAULT_FG,
                40..=47 => self.bg = ansi16_rgb((params[i] - 40) as u8),
                49 => self.bg = DEFAULT_BG,
                90..=97 => self.fg = ansi16_rgb((params[i] - 90 + 8) as u8),
                100..=107 => self.bg = ansi16_rgb((params[i] - 100 + 8) as u8),
                38 => {
                    if i + 2 < params.len() && params[i + 1] == 5 {
                        self.fg = ansi256_rgb(params[i + 2] as u8);
                        i += 2;
                    } else if i + 4 < params.len() && params[i + 1] == 2 {
                        let r = (params[i + 2] & 0xFF) << 16;
                        let g = (params[i + 3] & 0xFF) << 8;
                        let b = params[i + 4] & 0xFF;
                        self.fg = r | g | b;
                        self.truecolor_ops = self.truecolor_ops.saturating_add(1);
                        i += 4;
                    }
                }
                48 => {
                    if i + 2 < params.len() && params[i + 1] == 5 {
                        self.bg = ansi256_rgb(params[i + 2] as u8);
                        i += 2;
                    } else if i + 4 < params.len() && params[i + 1] == 2 {
                        let r = (params[i + 2] & 0xFF) << 16;
                        let g = (params[i + 3] & 0xFF) << 8;
                        let b = params[i + 4] & 0xFF;
                        self.bg = r | g | b;
                        self.truecolor_ops = self.truecolor_ops.saturating_add(1);
                        i += 4;
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// Exports visible screen lines as UTF-8 text (useful for CI/QEMU verification).
    pub fn dump_text(&self) -> String {
        let mut out = String::new();
        for y in 0..self.rows {
            let mut line = String::with_capacity(self.cols);
            for x in 0..self.cols {
                line.push(self.cell_at(x, y).ch);
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out
    }
}

fn ansi16_rgb(idx: u8) -> u32 {
    const PALETTE: [u32; 16] = [
        0x18181B, 0xE05A5A, 0x62B58F, 0xD4A359, 0x5B9BD5, 0xB388EB, 0x56B6C2, 0xDFDBD2,
        0x52525B, 0xF87171, 0x86EFAC, 0xFDE047, 0x93C5FD, 0xD8B4FE, 0x67E8F9, 0xFFFFFF,
    ];
    PALETTE[(idx as usize) & 15]
}

fn ansi256_rgb(idx: u8) -> u32 {
    if idx < 16 {
        return ansi16_rgb(idx);
    }
    if idx >= 232 {
        let v = 8u32 + ((idx - 232) as u32) * 10;
        return (v << 16) | (v << 8) | v;
    }
    let n = idx - 16;
    let r = (n / 36) as u32;
    let g = ((n / 6) % 6) as u32;
    let b = (n % 6) as u32;
    let scale = |c: u32| if c == 0 { 0 } else { 55 + c * 40 };
    (scale(r) << 16) | (scale(g) << 8) | scale(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truecolor_braille_altscreen_and_sgr_mouse() {
        let mut vt = Vt100Screen::new(80, 24);
        vt.write_bytes(b"\x1b[?1049h\x1b[?1000h\x1b[?1006h\x1b[2;4H\x1b[38;2;212;163;89m\x1b[48;2;11;11;14m\xe2\xa3\xbf\xe2\x94\x80");
        assert!(vt.alt_screen);
        assert!(vt.mouse_click && vt.mouse_sgr);
        assert_eq!(vt.truecolor_ops, 2);
        assert_eq!(vt.braille_cells_written, 1);
        assert_eq!(vt.box_cells_written, 1);
        let c = vt.cell_at(3, 1);
        assert_eq!(c.ch, '\u{28FF}');
        assert_eq!(c.fg, 0x00D4_A359);
        assert_eq!(c.bg, 0x000B_0B0E);
        let m = vt.encode_mouse_event(MouseEventKind::WheelDown, 9, 4).unwrap();
        assert_eq!(m, b"\x1b[<65;10;5M");
        vt.write_bytes(b"\x1b[?1049l");
        assert!(!vt.alt_screen);
    }
}
