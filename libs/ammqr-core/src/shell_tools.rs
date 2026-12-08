// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **Ammqr Shell & Desktop Productivity Suite (`#![no_std]`, `0 unsafe`)**
//! ported cleanly from Ammqr OS v1 (`D:\Projects\2027\OS`):
//!
//! 1. **`calc::eval`**: Checked integer expression calculator (`| & << >> + - * / % ^ 0x 0b ()`)
//! 2. **`smart_pill`**: Zero-latency deterministic context bar parser (math/hex/memory/path/cmd/JSON)
//! 3. **`highlight`**: Multi-language syntax tokenizer (Rust, `.aq`, JSON, TOML, Markdown)
//! 4. **`tar`**: POSIX USTAR archive encoder & unpacker
//! 5. **`encode_bmp_24`**: Uncompressed 24-bit Windows BMP framebuffer screenshot encoder (`Shot`)
//! 6. **`MagneticShelf`**: Wrist-shake (`>= 3` horizontal reversals within `450 ms`) floating drop pocket

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::gfx_canvas::Rect;

// =============================================================================
// 1. CHECKED INTEGER EXPRESSION CALCULATOR (`calc::eval`)
// =============================================================================

pub fn calc_eval(input: &str) -> Result<i64, String> {
    let mut p = CalcParser {
        s: input.as_bytes(),
        pos: 0,
        depth: 0,
    };
    let v = p.or()?;
    p.skip_ws();
    if p.pos != p.s.len() {
        return Err(format!(
            "unexpected '{}' at position {}",
            p.s[p.pos] as char,
            p.pos + 1
        ));
    }
    Ok(v)
}

const MAX_CALC_DEPTH: u16 = 64;

struct CalcParser<'a> {
    s: &'a [u8],
    pos: usize,
    depth: u16,
}

fn overflow() -> String {
    "arithmetic overflow".to_string()
}

impl CalcParser<'_> {
    fn enter(&mut self) -> Result<(), String> {
        if self.depth >= MAX_CALC_DEPTH {
            return Err("expression nesting too deep".to_string());
        }
        self.depth += 1;
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
    fn skip_ws(&mut self) {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn eat(&mut self, tok: &str) -> bool {
        self.skip_ws();
        if self.s[self.pos..].starts_with(tok.as_bytes()) {
            self.pos += tok.len();
            true
        } else {
            false
        }
    }

    fn or(&mut self) -> Result<i64, String> {
        let mut v = self.and()?;
        while self.eat("|") {
            v |= self.and()?;
        }
        Ok(v)
    }

    fn and(&mut self) -> Result<i64, String> {
        let mut v = self.shift()?;
        while self.eat("&") {
            v &= self.shift()?;
        }
        Ok(v)
    }

    fn shift(&mut self) -> Result<i64, String> {
        let mut v = self.sum()?;
        loop {
            if self.eat("<<") {
                let n = self.sum()?;
                v = u32::try_from(n)
                    .ok()
                    .and_then(|n| v.checked_shl(n))
                    .ok_or_else(overflow)?;
            } else if self.eat(">>") {
                let n = self.sum()?;
                v = u32::try_from(n)
                    .ok()
                    .and_then(|n| v.checked_shr(n))
                    .ok_or_else(overflow)?;
            } else {
                return Ok(v);
            }
        }
    }

    fn sum(&mut self) -> Result<i64, String> {
        let mut v = self.product()?;
        loop {
            if self.eat("+") {
                v = v.checked_add(self.product()?).ok_or_else(overflow)?;
            } else if self.eat("-") {
                v = v.checked_sub(self.product()?).ok_or_else(overflow)?;
            } else {
                return Ok(v);
            }
        }
    }

    fn product(&mut self) -> Result<i64, String> {
        let mut v = self.unary()?;
        loop {
            if self.eat("*") {
                v = v.checked_mul(self.unary()?).ok_or_else(overflow)?;
            } else if self.eat("/") {
                let d = self.unary()?;
                v = v.checked_div(d).ok_or_else(|| {
                    if d == 0 {
                        "division by zero".to_string()
                    } else {
                        overflow()
                    }
                })?;
            } else if self.eat("%") {
                let d = self.unary()?;
                v = v.checked_rem(d).ok_or_else(|| {
                    if d == 0 {
                        "division by zero".to_string()
                    } else {
                        overflow()
                    }
                })?;
            } else {
                return Ok(v);
            }
        }
    }

    fn unary(&mut self) -> Result<i64, String> {
        self.enter()?;
        let res = if self.eat("-") {
            self.unary()?.checked_neg().ok_or_else(overflow)
        } else if self.eat("+") {
            self.unary()
        } else if self.eat("~") {
            Ok(!self.unary()?)
        } else {
            self.power()
        };
        self.leave();
        res
    }

    fn power(&mut self) -> Result<i64, String> {
        let base = self.primary()?;
        if self.eat("^") {
            let exp = self.unary()?;
            let exp = u32::try_from(exp).map_err(|_| "negative exponent".to_string())?;
            base.checked_pow(exp).ok_or_else(overflow)
        } else {
            Ok(base)
        }
    }

    fn primary(&mut self) -> Result<i64, String> {
        if self.eat("(") {
            self.enter()?;
            let v = self.or();
            self.leave();
            let v = v?;
            if !self.eat(")") {
                return Err("missing ')'".to_string());
            }
            return Ok(v);
        }
        self.skip_ws();
        let (radix, skip) = if self.s[self.pos..].starts_with(b"0x")
            || self.s[self.pos..].starts_with(b"0X")
        {
            (16, 2)
        } else if self.s[self.pos..].starts_with(b"0b")
            || self.s[self.pos..].starts_with(b"0B")
        {
            (2, 2)
        } else {
            (10, 0)
        };
        let start = self.pos + skip;
        let mut end = start;
        while end < self.s.len() && (self.s[end] as char).is_digit(radix) {
            end += 1;
        }
        if end == start {
            return match self.s.get(self.pos) {
                Some(c) => Err(format!("expected a number at '{}'", *c as char)),
                None => Err("unexpected end of expression".to_string()),
            };
        }
        let text =
            core::str::from_utf8(&self.s[start..end]).map_err(|_| "invalid number".to_string())?;
        self.pos = end;
        i64::from_str_radix(text, radix).map_err(|_| overflow())
    }
}

// =============================================================================
// 2. SMART ACTION PILL DETERMINISTIC CONTEXT PARSER (< 50 us, zero AI overhead)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SmartPillAction {
    MathResult { expr: String, value: i64, hex: String },
    OpenFilePath { path: String },
    RunShellCommand { cmd: String },
    FormatJson { bytes: usize },
    CopyPlainText { len: usize },
}

pub fn analyze_smart_pill(selection: &str) -> SmartPillAction {
    let s = selection.trim();
    if s.starts_with('/') && !s.contains(' ') && s.len() > 1 {
        return SmartPillAction::OpenFilePath { path: s.to_string() };
    }
    if (s.starts_with('{') && s.ends_with('}')) || (s.starts_with('[') && s.ends_with(']')) {
        return SmartPillAction::FormatJson { bytes: s.len() };
    }
    if let Ok(v) = calc_eval(s) {
        return SmartPillAction::MathResult {
            expr: s.to_string(),
            value: v,
            hex: format!("{v:#x}"),
        };
    }
    for prefix in ["ls ", "cat ", "aqc ", "ping ", "curl ", "spot ", "orb "] {
        if s.starts_with(prefix) {
            return SmartPillAction::RunShellCommand { cmd: s.to_string() };
        }
    }
    SmartPillAction::CopyPlainText { len: s.len() }
}

// =============================================================================
// 3. SYNTAX HIGHLIGHTER TOKENIZER (Rust / .aq / JSON / TOML / Markdown)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntaxLang {
    Rust,
    Aq,
    Json,
    Toml,
    Markdown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Keyword,
    StringLit,
    Number,
    Comment,
    Ident,
    Punct,
}

pub fn tokenize_line(line: &str, lang: SyntaxLang) -> Vec<(TokenKind, String)> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    if matches!(lang, SyntaxLang::Rust | SyntaxLang::Aq) && trimmed.starts_with("//") {
        out.push((TokenKind::Comment, line.to_string()));
        return out;
    }
    if lang == SyntaxLang::Toml && trimmed.starts_with('#') {
        out.push((TokenKind::Comment, line.to_string()));
        return out;
    }
    let keywords: &[&str] = match lang {
        SyntaxLang::Rust => &["fn", "let", "mut", "pub", "struct", "enum", "impl", "if", "else", "while", "for", "return", "use", "match"],
        SyntaxLang::Aq => &["fn", "let", "if", "else", "while", "for", "break", "continue", "return", "print", "println"],
        SyntaxLang::Json | SyntaxLang::Toml => &["true", "false", "null"],
        SyntaxLang::Markdown => &["#", "##", "###"],
    };
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Inline `//` comment in Rust/Aq or `#` comment in TOML
        if matches!(lang, SyntaxLang::Rust | SyntaxLang::Aq)
            && b == b'/'
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'/'
        {
            out.push((TokenKind::Comment, line[i..].to_string()));
            break;
        }
        if lang == SyntaxLang::Toml && b == b'#' {
            out.push((TokenKind::Comment, line[i..].to_string()));
            break;
        }
        if b == b'"' {
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 1;
                }
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            out.push((TokenKind::StringLit, line[start..i].to_string()));
        } else if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push((TokenKind::Number, line[start..i].to_string()));
        } else if b.is_ascii_alphabetic() || b == b'_' || (b == b'#' && lang == SyntaxLang::Markdown) {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || (bytes[i] == b'#' && lang == SyntaxLang::Markdown))
            {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if keywords.contains(&word) {
                TokenKind::Keyword
            } else {
                TokenKind::Ident
            };
            out.push((kind, word.to_string()));
        } else if let Some(ch) = line[i..].chars().next() {
            let step = ch.len_utf8();
            out.push((TokenKind::Punct, line[i..i + step].to_string()));
            i += step;
        } else {
            break;
        }
    }
    out
}

// =============================================================================
// 4. POSIX USTAR TAR ARCHIVE ENCODER & DECODER
// =============================================================================

const TAR_BLOCK: usize = 512;

pub fn encode_ustar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for &(name, data) in entries {
        let mut hdr = [0u8; TAR_BLOCK];
        let nb = name.as_bytes();
        let nlen = nb.len().min(99);
        hdr[..nlen].copy_from_slice(&nb[..nlen]);
        hdr[100..108].copy_from_slice(b"0000644\0");
        hdr[108..116].copy_from_slice(b"0000000\0");
        hdr[116..124].copy_from_slice(b"0000000\0");
        let sz_oct = format!("{:011o}\0", data.len());
        hdr[124..136].copy_from_slice(sz_oct.as_bytes());
        hdr[136..148].copy_from_slice(b"00000000000\0");
        hdr[148..156].fill(b' ');
        hdr[156] = b'0';
        hdr[257..263].copy_from_slice(b"ustar\0");
        hdr[263..265].copy_from_slice(b"00");
        let csum: u32 = hdr.iter().map(|&b| b as u32).sum();
        let cs_oct = format!("{csum:06o}\0 ");
        hdr[148..156].copy_from_slice(cs_oct.as_bytes());
        out.extend_from_slice(&hdr);
        out.extend_from_slice(data);
        let pad = (TAR_BLOCK - (data.len() % TAR_BLOCK)) % TAR_BLOCK;
        out.resize(out.len() + pad, 0);
    }
    out.resize(out.len() + TAR_BLOCK * 2, 0); // two zero end-of-archive blocks
    out
}

pub fn decode_ustar(archive: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    let mut off = 0usize;
    while off + TAR_BLOCK <= archive.len() {
        let hdr = &archive[off..off + TAR_BLOCK];
        if hdr.iter().all(|&b| b == 0) {
            break;
        }
        // Verify POSIX USTAR header checksum before trusting fields
        let end_cs = hdr[148..156].iter().position(|&b| b == 0 || b == b' ').unwrap_or(8);
        let cs_s = core::str::from_utf8(&hdr[148..148 + end_cs]).unwrap_or("").trim();
        let Ok(stored_cs) = u32::from_str_radix(cs_s, 8) else {
            break;
        };
        let computed_cs: u32 = hdr
            .iter()
            .enumerate()
            .map(|(idx, &b)| if (148..156).contains(&idx) { b' ' as u32 } else { b as u32 })
            .sum();
        if stored_cs != computed_cs {
            break;
        }
        let end_name = hdr[0..100].iter().position(|&b| b == 0).unwrap_or(100);
        let raw_name = core::str::from_utf8(&hdr[..end_name]).unwrap_or("");
        let end_prefix = hdr[345..500].iter().position(|&b| b == 0).unwrap_or(155);
        let raw_prefix = core::str::from_utf8(&hdr[345..345 + end_prefix]).unwrap_or("");
        let full_owned = if !raw_prefix.is_empty() && &hdr[257..262] == b"ustar" {
            format!("{}/{}", raw_prefix.trim_end_matches('/'), raw_name)
        } else {
            raw_name.to_string()
        };
        let name = full_owned.trim_start_matches("./");
        let safe_name = !name.is_empty()
            && !name.starts_with('/')
            && !name.contains('\\')
            && !name.split('/').any(|seg| seg == "..");
        let end_sz = hdr[124..136].iter().position(|&b| b == 0).unwrap_or(12);
        let sz_s = core::str::from_utf8(&hdr[124..124 + end_sz]).unwrap_or("0").trim();
        let Ok(size) = usize::from_str_radix(if sz_s.is_empty() { "0" } else { sz_s }, 8) else {
            break;
        };
        let data_start = off + TAR_BLOCK;
        let Some(data_end) = data_start.checked_add(size) else {
            break;
        };
        if data_end > archive.len() {
            break;
        }
        if safe_name && matches!(hdr[156], b'0' | 0) {
            files.push((name.to_string(), archive[data_start..data_end].to_vec()));
        }
        let Some(padded) = size.div_ceil(TAR_BLOCK).checked_mul(TAR_BLOCK) else {
            break;
        };
        let Some(next_off) = data_start.checked_add(padded) else {
            break;
        };
        off = next_off;
    }
    files
}

// =============================================================================
// 5. 24-BIT UNCOMPRESSED BMP FRAMEBUFFER SCREENSHOT ENCODER (`Shot`)
// =============================================================================

pub fn encode_bmp_24(fb_w: i32, fb_h: i32, px: &[u32], region: Rect) -> Vec<u8> {
    if fb_w <= 0 || fb_h <= 0 {
        return Vec::new();
    }
    let x0 = region.x.clamp(0, fb_w);
    let y0 = region.y.clamp(0, fb_h);
    let x1 = region.right().clamp(x0, fb_w);
    let y1 = region.bottom().clamp(y0, fb_h);
    let w = (x1 - x0) as u32;
    let h = (y1 - y0) as u32;
    let Some(row_raw) = w.checked_mul(3) else {
        return Vec::new();
    };
    let Some(row_bytes) = row_raw.div_ceil(4).checked_mul(4) else {
        return Vec::new();
    };
    let Some(img_bytes) = row_bytes.checked_mul(h) else {
        return Vec::new();
    };
    let Some(file_size) = 54u32.checked_add(img_bytes) else {
        return Vec::new();
    };

    let mut out = vec![0u8; file_size as usize];
    out[0..2].copy_from_slice(b"BM");
    out[2..6].copy_from_slice(&file_size.to_le_bytes());
    out[10..14].copy_from_slice(&54u32.to_le_bytes());
    out[14..18].copy_from_slice(&40u32.to_le_bytes()); // BITMAPINFOHEADER
    out[18..22].copy_from_slice(&w.to_le_bytes());
    out[22..26].copy_from_slice(&h.to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes()); // planes
    out[28..30].copy_from_slice(&24u16.to_le_bytes()); // 24 bpp BGR
    out[34..38].copy_from_slice(&img_bytes.to_le_bytes());

    for row in 0..h {
        // BMP rows are stored bottom-up
        let src_y = (y1 - 1 - row as i32) as usize;
        let dst_row = 54 + (row * row_bytes) as usize;
        for col in 0..w {
            let src_x = (x0 + col as i32) as usize;
            let rgb = px.get(src_y * fb_w as usize + src_x).copied().unwrap_or(0);
            let o = dst_row + (col * 3) as usize;
            out[o] = (rgb & 0xFF) as u8; // B
            out[o + 1] = ((rgb >> 8) & 0xFF) as u8; // G
            out[o + 2] = ((rgb >> 16) & 0xFF) as u8; // R
        }
    }
    out
}

// =============================================================================
// 6. MAGNETIC SHELF — WRIST-SHAKE DROP POCKET (`>= 3` REVERSALS IN `450 ms`)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShelfItem {
    pub label: String,
    pub path: String,
    pub source_app: String,
}

#[derive(Clone, Debug, Default)]
pub struct MagneticShelf {
    pub visible: bool,
    pub items: Vec<ShelfItem>,
    initialized: bool,
    last_x: i32,
    last_dir: i8,
    reversals: u8,
    window_start_ms: u64,
}

impl MagneticShelf {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds pointer drag motion; summons shelf after `>= 3` horizontal reversals within `450 ms`.
    pub fn on_drag_move(&mut self, x: i32, now_ms: u64) -> bool {
        if !self.initialized {
            self.initialized = true;
            self.last_x = x;
            self.window_start_ms = now_ms;
            return self.visible;
        }
        let dx = x.saturating_sub(self.last_x);
        self.last_x = x;
        if dx.saturating_abs() < 8 {
            return self.visible;
        }
        let dir = if dx > 0 { 1 } else { -1 };
        if now_ms.saturating_sub(self.window_start_ms) > 450 {
            self.window_start_ms = now_ms;
            self.reversals = 0;
            self.last_dir = dir;
            return self.visible;
        }
        if self.last_dir != 0 && dir != self.last_dir {
            self.reversals = self.reversals.saturating_add(1);
            if self.reversals >= 3 {
                self.visible = true;
            }
        }
        self.last_dir = dir;
        self.visible
    }

    pub fn stash(&mut self, label: &str, path: &str, source_app: &str) {
        self.items.push(ShelfItem {
            label: label.to_string(),
            path: path.to_string(),
            source_app: source_app.to_string(),
        });
        self.visible = true;
    }

    pub fn take_all(&mut self) -> Vec<ShelfItem> {
        self.visible = false;
        core::mem::take(&mut self.items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calc_smart_pill_highlight_tar_bmp_and_magnetic_shelf_work() {
        assert_eq!(calc_eval("(0x10 + 0b1010) * 2 ^ 3").unwrap(), 208);
        assert!(calc_eval("10 / 0").is_err());

        assert!(matches!(
            analyze_smart_pill("4096 * 64"),
            SmartPillAction::MathResult { value: 262_144, .. }
        ));
        assert!(matches!(
            analyze_smart_pill("/home/user/freedom.aq"),
            SmartPillAction::OpenFilePath { .. }
        ));

        let toks = tokenize_line("fn fib(n) { return 42; }", SyntaxLang::Aq);
        assert!(toks.iter().any(|(k, w)| *k == TokenKind::Keyword && w == "fn"));
        assert!(toks.iter().any(|(k, w)| *k == TokenKind::Number && w == "42"));

        let tar = encode_ustar(&[("docs/hello.txt", b"USTAR_OK")]);
        let dec = decode_ustar(&tar);
        assert_eq!(dec.len(), 1);
        assert_eq!(dec[0], (String::from("docs/hello.txt"), b"USTAR_OK".to_vec()));

        let px = vec![0x00FF_8040u32; 4 * 4];
        let bmp = encode_bmp_24(4, 4, &px, Rect::new(0, 0, 4, 4));
        assert_eq!(&bmp[0..2], b"BM");
        assert_eq!(bmp.len(), 54 + 4 * 12);
        // First BGR pixel at offset 54 -> B=0x40, G=0x80, R=0xFF
        assert_eq!(&bmp[54..57], &[0x40, 0x80, 0xFF]);

        let mut shelf = MagneticShelf::new();
        shelf.on_drag_move(100, 10);
        shelf.on_drag_move(140, 60);
        shelf.on_drag_move(100, 120);
        shelf.on_drag_move(150, 180);
        assert!(shelf.on_drag_move(100, 240)); // 3 reversals -> summoned!
        shelf.stash("shot01.bmp", "/home/user/shots/shot01.bmp", "Shot");
        assert_eq!(shelf.take_all().len(), 1);
    }

    #[test]
    fn shell_tools_regression_utf8_calc_depth_tarslip_bmp_bounds() {
        // 1. Non-ASCII / Turkish characters must NEVER panic tokenize_line
        let tr_toks = tokenize_line("let şehir = \"İstanbul\" + ğüşıöç;", SyntaxLang::Rust);
        assert!(!tr_toks.is_empty());

        // 2. Deeply nested calc expression returns Err instead of overflowing stack, and 0X/0B work
        assert_eq!(calc_eval("0X10 + 0B101").unwrap(), 21);
        let deep = format!("{}1{}", "(".repeat(100), ")".repeat(100));
        assert!(calc_eval(&deep).is_err());

        // 3. Corrupted USTAR checksum & path traversal ("../etc/passwd") rejected cleanly
        let mut bad_tar = encode_ustar(&[("../etc/passwd", b"evil")]);
        assert!(decode_ustar(&bad_tar).is_empty());
        bad_tar[10] ^= 0xFF;
        assert!(decode_ustar(&bad_tar).is_empty());

        // 4. Non-positive BMP framebuffer dimensions return empty instead of panicking in clamp
        assert!(encode_bmp_24(0, -10, &[], Rect::new(0, 0, 4, 4)).is_empty());

        // 5. Inline comments in Rust/Aq & TOML language support
        let inline = tokenize_line("let x = 1; // trailing note", SyntaxLang::Rust);
        assert!(inline.iter().any(|(k, t)| *k == TokenKind::Comment && t.contains("trailing note")));
        let toml_toks = tokenize_line("enabled = true # inline toml", SyntaxLang::Toml);
        assert!(toml_toks.iter().any(|(k, t)| *k == TokenKind::Keyword && t == "true"));
        assert!(toml_toks.iter().any(|(k, t)| *k == TokenKind::Comment && t.contains("inline toml")));

        // 6. POSIX USTAR prefix field (`hdr[345..500]`) combines cleanly into full path
        let mut ptar = encode_ustar(&[("file.txt", b"PREFIX_OK")]);
        ptar[345..354].copy_from_slice(b"long/dir\0");
        ptar[148..156].fill(b' ');
        let csum: u32 = ptar[..512].iter().map(|&b| b as u32).sum();
        let cs_oct = format!("{csum:06o}\0 ");
        ptar[148..156].copy_from_slice(cs_oct.as_bytes());
        let pdec = decode_ustar(&ptar);
        assert_eq!(pdec.len(), 1);
        assert_eq!(pdec[0].0, "long/dir/file.txt");
    }
}
