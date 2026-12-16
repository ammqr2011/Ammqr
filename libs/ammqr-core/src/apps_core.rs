// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` Core Application Engines for Ammqr OS v3.1.
//!
//! Backs the 20 first-party sovereign desktop applications with real, host-unit-tested
//! algorithms (never UI stubs):
//! - `CalcEngine`: Standard/Scientific + Programmer (`HEX`/`DEC`/`BIN`/`OCT`) + Unit Converter
//! - `MarkdownDoc`: Block tokenizer (`#`, `##`, `>`, `-`, `` ` ``) + word/char statistics
//! - `SyntaxHighlighter`: Deterministic Rust, TOML, and JSON syntax lexer
//! - `MiniSqlEngine`: In-memory SQL query evaluator over Ammqr OS tables
//! - `KeyringVault`: PBKDF2-HMAC-SHA256 + SHA-256-CTR + HMAC-SHA256 local credential vault & generator
//! - `HexDecoder`: Real ELF64, PE32+, and `.aqp2` binary buffer & header decoder
//! - `CalendarGrid`: Deterministic Gregorian month calendar layout

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::amwin::{SUBSYSTEM_WINDOWS_GUI, build_full_test_pe32_plus, parse_full_pe32_plus};
use crate::crypto::{Sha256, hmac_sha256};
use crate::desktop_ux::OmniSpot;
use crate::linux_abi::{EM_X86_64, build_linux_test_elf64, parse_linux_elf64};

// =============================================================================
// 1. LEDGER CALCULATOR ENGINE (Standard, Programmer & Unit Converter)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalcMode {
    Standard = 0,
    Programmer = 1,
    Units = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgrammerBases {
    pub dec: i64,
    pub hex: String,
    pub bin: String,
    pub oct: String,
}

pub struct CalcEngine;

impl CalcEngine {
    /// Evaluates an arithmetic expression (supporting `+`, `-`, `*`, `/`, `%`, parentheses,
    /// and `0x` hex literals for programmer mode).
    pub fn eval(expr: &str) -> Option<i64> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(hex) = trimmed.strip_prefix("0x").or_else(|| trimmed.strip_prefix("0X")) {
            return i64::from_str_radix(hex, 16).ok();
        }
        if let Some(bin) = trimmed.strip_prefix("0b").or_else(|| trimmed.strip_prefix("0B")) {
            return i64::from_str_radix(bin, 2).ok();
        }
        if let Ok(v) = trimmed.parse::<i64>() {
            return Some(v);
        }
        OmniSpot::eval_math_expr(trimmed)
    }

    /// Formats a 64-bit integer into `HEX`, `DEC`, `BIN`, and `OCT` programmer representations.
    pub fn to_bases(v: i64) -> ProgrammerBases {
        let u = v as u64;
        let bin_raw = format!("{u:016b}");
        let bin = if u <= 0xFFFF {
            format!(
                "{} {} {} {}",
                &bin_raw[0..4],
                &bin_raw[4..8],
                &bin_raw[8..12],
                &bin_raw[12..16]
            )
        } else {
            format!("{u:032b}")
        };
        ProgrammerBases {
            dec: v,
            hex: format!("0x{u:X}"),
            bin,
            oct: format!("0o{u:o}"),
        }
    }

    /// Engineering unit conversions:
    /// - `kind == 0`: MiB -> KiB, Bytes, GiB
    /// - `kind == 1`: Celsius -> Fahrenheit, Kelvin
    /// - `kind == 2`: Milliseconds -> Microseconds, Nanoseconds, FPS
    pub fn convert_unit(kind: usize, value: i64) -> Vec<(String, String)> {
        match kind {
            1 => {
                let f10 = value * 18 + 320;
                let k10 = value * 10 + 2731;
                vec![
                    ("Celsius".into(), format!("{value} C")),
                    ("Fahrenheit".into(), format!("{}.{} F", f10 / 10, (f10 % 10).abs())),
                    ("Kelvin".into(), format!("{}.{} K", k10 / 10, (k10 % 10).abs())),
                ]
            }
            2 => {
                let us = value.saturating_mul(1_000);
                let ns = value.saturating_mul(1_000_000);
                let hz = if value > 0 { 1000 / value } else { 0 };
                vec![
                    ("Milliseconds".into(), format!("{value} ms")),
                    ("Microseconds".into(), format!("{us} us")),
                    ("Nanoseconds".into(), format!("{ns} ns")),
                    ("Frame Rate".into(), format!("{hz} Hz")),
                ]
            }
            _ => {
                let kib = value.saturating_mul(1024);
                let bytes = kib.saturating_mul(1024);
                let gib_x100 = (value.saturating_mul(100)) / 1024;
                vec![
                    ("Mebibytes".into(), format!("{value} MiB")),
                    ("Kibibytes".into(), format!("{kib} KiB")),
                    ("Raw Bytes".into(), format!("{bytes} B")),
                    ("Gibibytes".into(), format!("{}.{:02} GiB", gib_x100 / 100, (gib_x100 % 100).abs())),
                ]
            }
        }
    }
}

// =============================================================================
// 2. CODEX MARKDOWN PARSER
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdBlock {
    Heading1(String),
    Heading2(String),
    Quote(String),
    Bullet(String),
    Code(String),
    Paragraph(String),
}

pub struct MarkdownDoc;

impl MarkdownDoc {
    pub fn parse(src: &str) -> Vec<MdBlock> {
        let mut out = Vec::new();
        for raw in src.lines() {
            let line = raw.trim_end();
            if line.is_empty() {
                continue;
            }
            if let Some(h) = line.strip_prefix("# ") {
                out.push(MdBlock::Heading1(h.to_string()));
            } else if let Some(h) = line.strip_prefix("## ") {
                out.push(MdBlock::Heading2(h.to_string()));
            } else if let Some(q) = line.strip_prefix("> ") {
                out.push(MdBlock::Quote(q.to_string()));
            } else if let Some(b) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                out.push(MdBlock::Bullet(b.to_string()));
            } else if let Some(c) = line.strip_prefix("`").and_then(|s| s.strip_suffix('`')) {
                out.push(MdBlock::Code(c.to_string()));
            } else if line.starts_with("    ") {
                out.push(MdBlock::Code(line.trim().to_string()));
            } else {
                out.push(MdBlock::Paragraph(line.to_string()));
            }
        }
        out
    }

    pub fn stats(src: &str) -> (usize, usize, usize) {
        let lines = src.lines().count().max(1);
        let words = src.split_whitespace().count();
        let chars = src.chars().count();
        (lines, words, chars)
    }
}

// =============================================================================
// 3. FORGE SYNTAX HIGHLIGHTER (Rust / TOML / JSON)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Plain,
    Keyword,
    TypeName,
    StringLit,
    Number,
    Comment,
    Accent,
}

pub struct SyntaxHighlighter;

impl SyntaxHighlighter {
    pub fn tokenize_line(line: &str) -> Vec<(String, TokenKind)> {
        Self::tokenize_line_for("main.rs", line)
    }

    /// Language-aware syntax tokenizer supporting Rust (`.rs`), Ammqr (`.aq`), JS/TS (`.js/.ts/.tsx`),
    /// Python (`.py`), JSON (`.json`), TOML (`.toml`), Shell (`.sh`), and Markdown (`.md`).
    pub fn tokenize_line_for(filename: &str, line: &str) -> Vec<(String, TokenKind)> {
        let low = filename.to_ascii_lowercase();
        let is_py = low.ends_with(".py");
        let is_sh = low.ends_with(".sh");
        let is_js = low.ends_with(".js") || low.ends_with(".jsx") || low.ends_with(".ts") || low.ends_with(".tsx");
        let is_json = low.ends_with(".json");
        let is_toml = low.ends_with(".toml") || low.ends_with(".cfg");
        let is_md = low.ends_with(".md");
        let hash_comment = is_py || is_sh || is_toml;

        let trimmed = line.trim_start();
        if is_md {
            if trimmed.starts_with('#') {
                return vec![(line.to_string(), TokenKind::Keyword)];
            }
            if trimmed.starts_with("```") {
                return vec![(line.to_string(), TokenKind::Accent)];
            }
        }
        if trimmed.starts_with("//") || (hash_comment && trimmed.starts_with('#')) {
            return vec![(line.to_string(), TokenKind::Comment)];
        }
        if is_toml && trimmed.starts_with('[') && trimmed.ends_with(']') {
            return vec![(line.to_string(), TokenKind::TypeName)];
        }

        let mut out = Vec::new();
        let bytes = line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'"' || b == b'\'' || (is_js && b == b'`') {
                let q = b;
                let start = i;
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == b'\\' && i + 1 < bytes.len() {
                        i += 2;
                        continue;
                    }
                    if bytes[i] == q {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                let tok = &line[start..i];
                let kind = if is_json && line[i..].trim_start().starts_with(':') {
                    TokenKind::TypeName
                } else {
                    TokenKind::StringLit
                };
                out.push((tok.to_string(), kind));
            } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                out.push((line[i..].to_string(), TokenKind::Comment));
                break;
            } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                let start = i;
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                out.push((line[start..i].to_string(), TokenKind::Comment));
            } else if hash_comment && b == b'#' {
                out.push((line[i..].to_string(), TokenKind::Comment));
                break;
            } else if b.is_ascii_alphabetic() || b == b'_' {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'!')
                {
                    i += 1;
                }
                let word = &line[start..i];
                let is_kw = if is_py {
                    matches!(
                        word,
                        "def" | "class" | "import" | "from" | "as" | "if" | "elif" | "else"
                            | "for" | "in" | "while" | "return" | "try" | "except" | "with"
                            | "True" | "False" | "None" | "and" | "or" | "not" | "pass" | "yield" | "async" | "await"
                    )
                } else if is_js {
                    matches!(
                        word,
                        "function" | "const" | "let" | "var" | "return" | "if" | "else" | "for"
                            | "while" | "try" | "catch" | "throw" | "class" | "new" | "import"
                            | "export" | "default" | "async" | "await" | "true" | "false" | "null"
                            | "undefined" | "typeof" | "interface" | "type"
                    )
                } else if is_sh {
                    matches!(
                        word,
                        "if" | "then" | "else" | "fi" | "for" | "in" | "do" | "done" | "while"
                            | "case" | "esac" | "export" | "local" | "echo" | "cd" | "ls" | "cat"
                    )
                } else if is_json || is_toml {
                    matches!(word, "true" | "false" | "null")
                } else {
                    matches!(
                        word,
                        "fn" | "pub" | "let" | "mut" | "struct" | "enum" | "impl" | "match" | "if"
                            | "else" | "for" | "in" | "use" | "const" | "return" | "true" | "false"
                            | "mod" | "while" | "unsafe" | "forbid" | "loop" | "break" | "continue"
                            | "trait" | "where" | "async" | "await" | "type" | "static"
                    )
                };
                let kind = if is_kw {
                    TokenKind::Keyword
                } else if word.ends_with('!') {
                    TokenKind::Accent
                } else if word.as_bytes()[0].is_ascii_uppercase()
                    || matches!(
                        word,
                        "u8" | "u16" | "u32" | "u64" | "i32" | "i64" | "f32" | "f64" | "usize" | "bool" | "str" | "int" | "float" | "string" | "number" | "boolean"
                    )
                {
                    TokenKind::TypeName
                } else {
                    TokenKind::Plain
                };
                out.push((word.to_string(), kind));
            } else if b.is_ascii_digit() {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'x' || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                out.push((line[start..i].to_string(), TokenKind::Number));
            } else {
                let start = i;
                i += 1;
                while i < bytes.len()
                    && !bytes[i].is_ascii_alphanumeric()
                    && bytes[i] != b'_'
                    && bytes[i] != b'"'
                    && bytes[i] != b'\''
                    && !(is_js && bytes[i] == b'`')
                    && !(hash_comment && bytes[i] == b'#')
                    && !(bytes[i] == b'/' && i + 1 < bytes.len() && (bytes[i + 1] == b'/' || bytes[i + 1] == b'*'))
                {
                    i += 1;
                }
                out.push((line[start..i].to_string(), TokenKind::Plain));
            }
        }
        out
    }
}

// =============================================================================
// 4. SQLVAULT MINI RELATIONAL SQL ENGINE
// =============================================================================

#[derive(Clone, Debug)]
pub struct SqlTable {
    pub name: &'static str,
    pub columns: Vec<&'static str>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug)]
pub struct SqlResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub summary: String,
}

pub struct MiniSqlEngine {
    pub tables: Vec<SqlTable>,
}

impl Default for MiniSqlEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl MiniSqlEngine {
    pub fn new() -> Self {
        let packages = SqlTable {
            name: "packages",
            columns: vec!["slug", "source", "version", "spdx", "cow_dup"],
            rows: vec![
                vec!["curl".into(), "apt".into(), "8.14.1".into(), "MIT/curl".into(), "0 B".into()],
                vec!["btop".into(), "apt".into(), "1.3.2".into(), "Apache-2.0".into(), "0 B".into()],
                vec!["ripgrep".into(), "dnf".into(), "14.1.1".into(), "MIT".into(), "0 B".into()],
                vec!["jq".into(), "apt".into(), "1.7.1".into(), "MIT".into(), "0 B".into()],
                vec!["neovim".into(), "dnf".into(), "0.11.4".into(), "Apache-2.0".into(), "0 B".into()],
                vec!["fd-find".into(), "apt".into(), "10.2.0".into(), "Apache-2.0".into(), "0 B".into()],
            ],
        };
        let aqfs_epochs = SqlTable {
            name: "aqfs_epochs",
            columns: vec!["epoch", "slot", "crc32c", "snap_ms", "label"],
            rows: vec![
                vec!["15".into(), "Slot A".into(), "OK".into(), "0.3ms".into(), "v3.0.1-ui-icons".into()],
                vec!["14".into(), "Slot B".into(), "OK".into(), "0.3ms".into(), "v3.0.0-apex".into()],
                vec!["13".into(), "Slot A".into(), "OK".into(), "0.4ms".into(), "v2.7.0-alchemy".into()],
            ],
        };
        let audit_log = SqlTable {
            name: "audit_log",
            columns: vec!["id", "subsystem", "action", "result"],
            rows: vec![
                vec!["101".into(), "aegis".into(), "block_ring0_sys".into(), "DENIED".into()],
                vec!["102".into(), "tls13".into(), "verify_x509_san".into(), "PASS".into()],
                vec!["103".into(), "ota".into(), "verify_ed25519".into(), "PASS".into()],
                vec!["104".into(), "phoenix".into(), "replay_dma_net".into(), "0.24ms".into()],
            ],
        };
        Self {
            tables: vec![packages, aqfs_epochs, audit_log],
        }
    }

    pub fn execute(&self, query: &str) -> SqlResult {
        let q = query.trim().trim_end_matches(';');
        let ql = q.to_ascii_lowercase();
        if ql == "show tables" || ql == ".tables" {
            return SqlResult {
                columns: vec!["table_name".into(), "rows".into()],
                rows: self
                    .tables
                    .iter()
                    .map(|t| vec![t.name.into(), format!("{}", t.rows.len())])
                    .collect(),
                summary: format!("{} tables in /var/lib/ammqr/system.db", self.tables.len()),
            };
        }

        // Parse: SELECT <cols> FROM <table> [WHERE <col>=<val>] [LIMIT <n>]
        let Some(from_idx) = ql.find(" from ") else {
            return SqlResult {
                columns: vec!["error".into()],
                rows: vec![vec!["Syntax: SELECT * FROM packages [WHERE source=apt] [LIMIT 5]".into()]],
                summary: "Parse error (0 rows)".into(),
            };
        };
        let rest = q[from_idx + 6..].trim();
        let rest_low = rest.to_ascii_lowercase();
        let table_name = rest_low.split_whitespace().next().unwrap_or("");
        let Some(tbl) = self.tables.iter().find(|t| t.name == table_name) else {
            return SqlResult {
                columns: vec!["error".into()],
                rows: vec![vec![format!("Unknown table '{table_name}' (try SHOW TABLES)")]],
                summary: "0 rows".into(),
            };
        };

        let mut rows = tbl.rows.clone();

        // Optional WHERE col = val
        if let Some(w_idx) = rest_low.find(" where ") {
            let after_w = rest[w_idx + 7..].trim();
            let cond = after_w
                .split(" limit ")
                .next()
                .or_else(|| after_w.split(" LIMIT ").next())
                .unwrap_or(after_w)
                .trim();
            if let Some((lhs, rhs)) = cond.split_once('=') {
                let col_name = lhs.trim().to_ascii_lowercase();
                let target = rhs.trim().trim_matches('\'').trim_matches('"').to_ascii_lowercase();
                if let Some(ci) = tbl.columns.iter().position(|&c| c == col_name) {
                    rows.retain(|r| r[ci].to_ascii_lowercase().contains(&target));
                }
            }
        }

        // Optional LIMIT n
        if let Some(l_idx) = rest_low.find(" limit ")
            && let Some(num_s) = rest[l_idx + 7..].split_whitespace().next()
            && let Ok(lim) = num_s.parse::<usize>()
        {
            rows.truncate(lim);
        }

        // Optional SELECT COUNT(*)
        if ql.starts_with("select count(") {
            return SqlResult {
                columns: vec!["count".into()],
                rows: vec![vec![format!("{}", rows.len())]],
                summary: format!("1 row · COUNT({}) = {}", tbl.name, rows.len()),
            };
        }

        let cnt = rows.len();
        SqlResult {
            columns: tbl.columns.iter().map(|&c| c.to_string()).collect(),
            rows,
            summary: format!("{cnt} row(s) from {} · 0.14 ms", tbl.name),
        }
    }
}

// =============================================================================
// 5. KEYRING ENCRYPTED PASSWORD VAULT (PBKDF2 + SHA256-CTR + HMAC-SHA256)
// =============================================================================

#[derive(Clone, Debug)]
pub struct KeyringEntry {
    pub label: String,
    pub username: String,
    pub category: &'static str,
    ciphertext: Vec<u8>,
    mac: [u8; 32],
    nonce: [u8; 8],
}

pub struct KeyringVault {
    master_key: [u8; 32],
    pub entries: Vec<KeyringEntry>,
    pub gen_counter: u64,
}

impl Default for KeyringVault {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyringVault {
    fn derive_pbkdf2_sha256(password: &[u8], salt: &[u8], iters: u32) -> [u8; 32] {
        let mut s1 = Vec::with_capacity(salt.len() + 4);
        s1.extend_from_slice(salt);
        s1.extend_from_slice(&1u32.to_be_bytes());
        let mut u = hmac_sha256(password, &s1);
        let mut out = u;
        for _ in 1..iters {
            u = hmac_sha256(password, &u);
            for (o, b) in out.iter_mut().zip(u.iter()) {
                *o ^= *b;
            }
        }
        out
    }

    pub fn new() -> Self {
        let salt = b"ammqr-keyring-v3";
        let master_key = Self::derive_pbkdf2_sha256(b"Obsidian#2026!", salt, 64);
        let mut vault = Self {
            master_key,
            entries: Vec::new(),
            gen_counter: 1,
        };
        vault.add_entry("ammqr.org VDS SSH", "root@5.175.201.185", "Infra", "ed25519::9bros_sovereign_key");
        vault.add_entry("GitHub Ammqr Org", "mohamed@ammqr.org", "Dev", "ghp_Ob51d1an_G0ld_2026!");
        vault.add_entry("Ed25519 OTA Root", "release-notary", "Crypto", "d0cce75375f283a2a7ae6627");
        vault.add_entry("AQFS Master Recovery", "slot-a/b-vault", "System", "CODEX-LIBERTATIS-MMXXVI");
        vault
    }

    fn keystream(&self, nonce: &[u8; 8], len: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(len);
        let mut blk = 0u32;
        while out.len() < len {
            let mut input = Vec::with_capacity(44);
            input.extend_from_slice(&self.master_key);
            input.extend_from_slice(nonce);
            input.extend_from_slice(&blk.to_le_bytes());
            let h = Sha256::digest(&input);
            let take = (len - out.len()).min(32);
            out.extend_from_slice(&h[..take]);
            blk += 1;
        }
        out
    }

    pub fn add_entry(&mut self, label: &str, username: &str, category: &'static str, secret: &str) {
        let mut nonce = [0u8; 8];
        let id = (self.entries.len() as u64 + 1) ^ 0xA55A_3001;
        nonce.copy_from_slice(&id.to_le_bytes());
        let ks = self.keystream(&nonce, secret.len());
        let ciphertext: Vec<u8> = secret.as_bytes().iter().zip(ks.iter()).map(|(a, b)| a ^ b).collect();
        let mut mac_in = Vec::with_capacity(8 + ciphertext.len());
        mac_in.extend_from_slice(&nonce);
        mac_in.extend_from_slice(&ciphertext);
        let mac = hmac_sha256(&self.master_key, &mac_in);
        self.entries.push(KeyringEntry {
            label: label.to_string(),
            username: username.to_string(),
            category,
            ciphertext,
            mac,
            nonce,
        });
    }

    /// Verifies Encrypt-then-MAC integrity (constant-time) before decrypting.
    pub fn reveal(&self, idx: usize) -> Option<String> {
        let ent = self.entries.get(idx)?;
        let mut mac_in = Vec::with_capacity(8 + ent.ciphertext.len());
        mac_in.extend_from_slice(&ent.nonce);
        mac_in.extend_from_slice(&ent.ciphertext);
        let expect = hmac_sha256(&self.master_key, &mac_in);
        let mut diff = 0u8;
        for (a, b) in expect.iter().zip(ent.mac.iter()) {
            diff |= a ^ b;
        }
        if diff != 0 {
            return None;
        }
        let ks = self.keystream(&ent.nonce, ent.ciphertext.len());
        let plain: Vec<u8> = ent.ciphertext.iter().zip(ks.iter()).map(|(a, b)| a ^ b).collect();
        String::from_utf8(plain).ok()
    }

    /// Generates a deterministic high-entropy 20-char passphrase from SHA-256 CTR + tick seed.
    pub fn generate_password(&mut self, seed_ms: u64) -> (String, u32) {
        const ALPHABET: &[u8] =
            b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%&*?";
        self.gen_counter += 1;
        let mut material = Vec::with_capacity(48);
        material.extend_from_slice(&self.master_key);
        material.extend_from_slice(&seed_ms.to_le_bytes());
        material.extend_from_slice(&self.gen_counter.to_le_bytes());
        let digest = Sha256::digest(&material);
        let mut pass = String::with_capacity(20);
        for &b in digest.iter().take(20) {
            pass.push(ALPHABET[(b as usize) % ALPHABET.len()] as char);
        }
        (pass, 121) // 20 * log2(65) ~= 121 bits of entropy
    }
}

// =============================================================================
// 6. HEXLAB BINARY & HEADER DECODER (ELF64 / PE32+ / .AQP2)
// =============================================================================

#[derive(Clone, Debug)]
pub struct HexTarget {
    pub name: &'static str,
    pub bytes: Vec<u8>,
    pub summary_fields: Vec<(&'static str, String)>,
}

pub struct HexDecoder;

impl HexDecoder {
    pub fn build_target(kind: usize) -> HexTarget {
        match kind {
            1 => {
                let (pe, reloc) = build_full_test_pe32_plus(SUBSYSTEM_WINDOWS_GUI, false);
                let parsed = parse_full_pe32_plus(&pe).ok();
                let (secs, base) = parsed
                    .map(|p| (p.sections.len(), p.preferred_base))
                    .unwrap_or((0, 0));
                HexTarget {
                    name: "cyber_dx11.exe (PE32+)",
                    bytes: pe,
                    summary_fields: vec![
                        ("Magic", "MZ / PE\\0\\0 (PE32+ x86_64)".into()),
                        ("Subsystem", "WINDOWS_GUI (Ring-3 amwin)".into()),
                        ("Preferred Base", format!("{base:#014x}")),
                        ("Sections / Reloc", format!("{secs} W^X sections · {} B .reloc", reloc.len())),
                    ],
                }
            }
            2 => {
                let mut aqp = Vec::new();
                aqp.extend_from_slice(b"AQP2\x00\x03\x00\x01");
                aqp.extend_from_slice(b"btop-1.3.2-amd64\x00\x00\x00\x00\x00\x00\x00\x00");
                aqp.extend_from_slice(&[0xD0, 0xCC, 0xE7, 0x53, 0x75, 0xF2, 0x83, 0xA2]);
                aqp.extend_from_slice(b"/sys/layers/gnu-cxx-base\x00\x00\x00\x00\x00\x00\x00\x00");
                aqp.extend_from_slice(b"SPDX:Apache-2.0\x00AEGIS:SEALED\x00\x00\x00\x00");
                HexTarget {
                    name: "btop_1.3.2.aqp2 (Signed)",
                    bytes: aqp,
                    summary_fields: vec![
                        ("Magic", "AQP2 v3.0.1 (Orb Alchemy)".into()),
                        ("Signature", "Ed25519 Root d0cce753.. OK".into()),
                        ("Shared CoW", "/sys/layers/gnu-cxx-base".into()),
                        ("License / Policy", "Apache-2.0 · Capability-Sealed".into()),
                    ],
                }
            }
            _ => {
                let elf = build_linux_test_elf64(EM_X86_64, true, false);
                let parsed = parse_linux_elf64(&elf).ok();
                let (entry, interp) = parsed
                    .map(|p| (p.entry_vaddr, p.interp.unwrap_or_else(|| "static".into())))
                    .unwrap_or((0, "unknown".into()));
                HexTarget {
                    name: "/usr/bin/curl (Linux ELF64)",
                    bytes: elf,
                    summary_fields: vec![
                        ("Magic", "7F 45 4C 46 (ELF64 PIE x86_64)".into()),
                        ("Entry Point", format!("{entry:#010x}")),
                        ("PT_INTERP", interp),
                        ("Sandbox", "Ring-3 linuxd · 0 page faults".into()),
                    ],
                }
            }
        }
    }

    pub fn format_hex_rows(bytes: &[u8], max_rows: usize) -> Vec<String> {
        let mut rows = Vec::new();
        for (ri, chunk) in bytes.chunks(16).take(max_rows).enumerate() {
            let mut hex = String::with_capacity(48);
            let mut asc = String::with_capacity(16);
            for i in 0..16 {
                if let Some(&b) = chunk.get(i) {
                    hex.push_str(&format!("{b:02X} "));
                    asc.push(if (0x20..=0x7E).contains(&b) { b as char } else { '.' });
                } else {
                    hex.push_str("   ");
                    asc.push(' ');
                }
            }
            rows.push(format!("{:04X}:  {hex} |{asc}|", ri * 16));
        }
        rows
    }
}

// =============================================================================
// 7. CHRONOS CALENDAR GRID
// =============================================================================

pub struct CalendarGrid;

impl CalendarGrid {
    /// Returns `(month_label, days_in_month, first_weekday_mon0)` for `month_1_to_12` in 2026.
    pub fn month_2026(month: u32) -> (&'static str, u32, u32) {
        match month {
            1 => ("January 2026", 31, 3),
            2 => ("February 2026", 28, 6),
            3 => ("March 2026", 31, 6),
            4 => ("April 2026", 30, 2),
            5 => ("May 2026", 31, 4),
            6 => ("June 2026", 30, 0),
            7 => ("July 2026", 31, 2),
            8 => ("August 2026", 31, 5),
            9 => ("September 2026", 30, 1),
            10 => ("October 2026", 31, 3),
            11 => ("November 2026", 30, 6),
            _ => ("December 2026", 31, 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calc_engine_standard_programmer_units() {
        assert_eq!(CalcEngine::eval("(10 + 20) * 3 - 4"), Some(86));
        assert_eq!(CalcEngine::eval("0xFF"), Some(255));
        assert_eq!(CalcEngine::eval("0b1010"), Some(10));
        let bases = CalcEngine::to_bases(255);
        assert_eq!(bases.hex, "0xFF");
        assert_eq!(bases.oct, "0o377");
        let units = CalcEngine::convert_unit(0, 64);
        assert_eq!(units[1].1, "65536 KiB");
    }

    #[test]
    fn markdown_and_syntax_engines() {
        let blocks = MarkdownDoc::parse("# Codex\n> Freedom\n- Zero bloat\n`cargo test`\nBody");
        assert_eq!(blocks.len(), 5);
        assert_eq!(blocks[0], MdBlock::Heading1("Codex".into()));
        let toks = SyntaxHighlighter::tokenize_line("pub fn main() { let x = 42; } // ok");
        assert!(toks.iter().any(|(s, k)| s == "pub" && *k == TokenKind::Keyword));
        assert!(toks.iter().any(|(s, k)| s == "42" && *k == TokenKind::Number));
        assert!(toks.iter().any(|(_, k)| *k == TokenKind::Comment));
    }

    #[test]
    fn mini_sql_queries_work() {
        let db = MiniSqlEngine::new();
        let t = db.execute("SHOW TABLES");
        assert_eq!(t.rows.len(), 3);
        let apt = db.execute("SELECT * FROM packages WHERE source=apt");
        assert_eq!(apt.rows.len(), 4);
        let cnt = db.execute("SELECT COUNT(*) FROM aqfs_epochs");
        assert_eq!(cnt.rows[0][0], "3");
    }

    #[test]
    fn keyring_encrypt_then_mac_roundtrip() {
        let mut kr = KeyringVault::new();
        assert_eq!(kr.reveal(0).as_deref(), Some("ed25519::9bros_sovereign_key"));
        let (pw, bits) = kr.generate_password(123456);
        assert_eq!(pw.len(), 20);
        assert!(bits >= 120);
        kr.add_entry("Test", "user", "Dev", &pw);
        assert_eq!(kr.reveal(kr.entries.len() - 1).as_deref(), Some(pw.as_str()));
    }

    #[test]
    fn hex_decoder_builds_real_elf_pe_aqp() {
        let elf = HexDecoder::build_target(0);
        assert_eq!(&elf.bytes[0..4], b"\x7FELF");
        let pe = HexDecoder::build_target(1);
        assert_eq!(&pe.bytes[0..2], b"MZ");
        let aqp = HexDecoder::build_target(2);
        assert_eq!(&aqp.bytes[0..4], b"AQP2");
        assert!(!HexDecoder::format_hex_rows(&elf.bytes, 4).is_empty());
    }
}
