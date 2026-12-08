// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr Quick Compiler (`aqc`): compiles Ammqr (`.aq`) source programs into
//! standalone static ELF64 executables for both `x86_64` and `aarch64`, and
//! wraps them into checksummed `.aqp` Ammqr App Packages.
//!
//! Designed as a `#![no_std]` (`alloc`) library with `#![forbid(unsafe_code)]` so
//! it runs identically inside Ammqr OS (backing Scribe IDE and the `aqc` shell
//! command) and on host developer machines via the `aqc` CLI binary.

#![forbid(unsafe_code)]
#![allow(clippy::all)]


use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

/// Target CPU architecture for ELF64 code generation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetArch {
    X86_64,
    Aarch64,
}

impl TargetArch {
    pub fn name(self) -> &'static str {
        match self {
            TargetArch::X86_64 => "x86_64",
            TargetArch::Aarch64 => "arm64",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "x86_64" | "x64" | "amd64" => Some(TargetArch::X86_64),
            "aarch64" | "arm64" => Some(TargetArch::Aarch64),
            _ => None,
        }
    }

    pub fn native() -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            TargetArch::Aarch64
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            TargetArch::X86_64
        }
    }
}

/// Package metadata extracted from `// @key value` annotations or defaults.
#[derive(Clone, Debug)]
pub struct PackageMeta {
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub color: String,
    pub arch: TargetArch,
}

impl PackageMeta {
    pub fn for_source(default_name: &str, src: &str, arch: TargetArch) -> Self {
        let mut meta = PackageMeta {
            name: sanitize_name(default_name),
            version: String::from("1.0.0"),
            description: String::from("Compiled with Ammqr Quick Compiler (aqc)"),
            author: String::from("Ammqr Developer"),
            color: String::from("2f6bff"),
            arch,
        };
        for line in src.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("//") {
                let rest = rest.trim();
                if let Some(tag) = rest.strip_prefix('@')
                    && let Some((k, v)) = tag.split_once(char::is_whitespace)
                {
                    let v = v.trim();
                    if v.is_empty() {
                        continue;
                    }
                    match k {
                        "name" => meta.name = sanitize_name(v),
                        "version" => meta.version = v.to_string(),
                        "desc" | "description" => meta.description = v.to_string(),
                        "author" => meta.author = v.to_string(),
                        "color" => meta.color = v.trim_start_matches('#').to_string(),
                        _ => {}
                    }
                }
            }
        }
        if meta.name.is_empty() {
            meta.name = String::from("app");
        }
        meta
    }

    pub fn to_manifest(&self) -> String {
        format!(
            "name={}\nversion={}\ndescription={}\nkind=console\ncolor={}\nauthor={}\narch={}\n",
            self.name,
            self.version,
            self.description,
            self.color,
            self.author,
            self.arch.name()
        )
    }
}

fn sanitize_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

/// Output of a successful compilation.
#[derive(Clone, Debug)]
pub struct CompiledArtifact {
    pub meta: PackageMeta,
    pub elf: Vec<u8>,
    pub aqp: Vec<u8>,
    pub functions: usize,
    pub code_bytes: usize,
    pub rodata_bytes: usize,
}

#[derive(Clone, Debug)]
pub struct CompileError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: {}", self.line, self.message)
        } else {
            f.write_str(&self.message)
        }
    }
}

type CompileResult<T> = core::result::Result<T, CompileError>;

fn err(line: usize, msg: impl Into<String>) -> CompileError {
    CompileError {
        line,
        message: msg.into(),
    }
}

/// Compiles Ammqr source code into a static ELF64 executable and `.aqp` package.
pub fn compile(
    default_name: &str,
    source: &str,
    arch: TargetArch,
) -> CompileResult<CompiledArtifact> {
    let meta = PackageMeta::for_source(default_name, source, arch);
    let tokens = lex(source)?;
    let program = Parser::new(&tokens).parse_program()?;
    let fn_count = program.functions.len();
    let (elf, code_bytes, rodata_bytes) = match arch {
        TargetArch::X86_64 => codegen_x86_64::emit(&program)?,
        TargetArch::Aarch64 => codegen_aarch64::emit(&program)?,
    };
    let manifest = meta.to_manifest();
    let aqp = pack_aqp(manifest.as_bytes(), &elf);
    Ok(CompiledArtifact {
        meta,
        elf,
        aqp,
        functions: fn_count,
        code_bytes,
        rodata_bytes,
    })
}

/// Wraps a UTF-8 manifest and an ELF64 executable into an `.aqp` package.
pub fn pack_aqp(manifest: &[u8], elf: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(manifest.len() + elf.len());
    body.extend_from_slice(manifest);
    body.extend_from_slice(elf);
    let sum = fnv1a(&body);
    let mut out = Vec::with_capacity(20 + body.len());
    out.extend_from_slice(b"AQP\x01");
    out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
    out.extend_from_slice(&(elf.len() as u32).to_le_bytes());
    out.extend_from_slice(&sum.to_le_bytes());
    out.extend_from_slice(&body);
    out
}

pub fn fnv1a(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

// ========================================================================= Lexer

#[derive(Clone, Debug, PartialEq, Eq)]
enum TokKind {
    Fn,
    Let,
    If,
    Else,
    While,
    For,
    Break,
    Continue,
    Return,
    Ident(String),
    Int(i64),
    Str(String),
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    Amp,
    AmpAmp,
    Pipe,
    PipePipe,
    Caret,
    Tilde,
    Shl,
    Shr,
    Bang,
    Eq,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    kind: TokKind,
    line: usize,
}

fn lex(src: &str) -> CompileResult<Vec<Token>> {
    let bytes = src.as_bytes();
    let mut i = 0;
    let mut line = 1usize;
    let mut out = Vec::new();
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b' ' | b'\t' | b'\r' => i += 1,
            b'\n' => {
                line += 1;
                i += 1;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                let start_line = line;
                i += 2;
                let mut closed = false;
                while i + 1 < bytes.len() {
                    if bytes[i] == b'\n' {
                        line += 1;
                    }
                    if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        i += 2;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    return Err(err(start_line, "unterminated block comment `/*`"));
                }
            }
            b'"' => {
                i += 1;
                let mut s = String::new();
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                        if i >= bytes.len() {
                            return Err(err(line, "unterminated string escape"));
                        }
                        match bytes[i] {
                            b'n' => {
                                s.push('\n');
                                i += 1;
                            }
                            b'r' => {
                                s.push('\r');
                                i += 1;
                            }
                            b't' => {
                                s.push('\t');
                                i += 1;
                            }
                            b'\\' => {
                                s.push('\\');
                                i += 1;
                            }
                            b'"' => {
                                s.push('"');
                                i += 1;
                            }
                            _ => {
                                let ch = src[i..].chars().next().unwrap();
                                if ch == '\n' {
                                    line += 1;
                                }
                                s.push(ch);
                                i += ch.len_utf8();
                            }
                        }
                    } else {
                        let ch_start = i;
                        if bytes[i] == b'\n' {
                            line += 1;
                        }
                        // Advance full UTF-8 char safely.
                        let rest = &src[ch_start..];
                        let ch = rest.chars().next().unwrap();
                        s.push(ch);
                        i += ch.len_utf8();
                    }
                }
                if i >= bytes.len() {
                    return Err(err(line, "unterminated string literal"));
                }
                i += 1;
                out.push(Token {
                    kind: TokKind::Str(s),
                    line,
                });
            }
            b'0'..=b'9' => {
                let start = i;
                if b == b'0' && i + 1 < bytes.len() && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X')
                {
                    i += 2;
                    let hex_start = i;
                    while i < bytes.len() && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                        i += 1;
                    }
                    let clean: String = src[hex_start..i].chars().filter(|&c| c != '_').collect();
                    if clean.is_empty() {
                        return Err(err(line, "empty hex literal"));
                    }
                    let v = u64::from_str_radix(&clean, 16)
                        .map_err(|_| err(line, "invalid hex literal"))?
                        as i64;
                    out.push(Token {
                        kind: TokKind::Int(v),
                        line,
                    });
                } else {
                    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                        i += 1;
                    }
                    let clean: String = src[start..i].chars().filter(|&c| c != '_').collect();
                    let v = clean
                        .parse::<i64>()
                        .map_err(|_| err(line, "invalid integer literal"))?;
                    out.push(Token {
                        kind: TokKind::Int(v),
                        line,
                    });
                }
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &src[start..i];
                let kind = match word {
                    "fn" => TokKind::Fn,
                    "let" => TokKind::Let,
                    "if" => TokKind::If,
                    "else" => TokKind::Else,
                    "while" => TokKind::While,
                    "for" => TokKind::For,
                    "break" => TokKind::Break,
                    "continue" => TokKind::Continue,
                    "return" => TokKind::Return,
                    "true" => TokKind::Int(1),
                    "false" => TokKind::Int(0),
                    _ => TokKind::Ident(word.to_string()),
                };
                out.push(Token { kind, line });
            }
            b'(' => {
                out.push(Token { kind: TokKind::LParen, line });
                i += 1;
            }
            b')' => {
                out.push(Token { kind: TokKind::RParen, line });
                i += 1;
            }
            b'{' => {
                out.push(Token { kind: TokKind::LBrace, line });
                i += 1;
            }
            b'}' => {
                out.push(Token { kind: TokKind::RBrace, line });
                i += 1;
            }
            b'[' => {
                out.push(Token { kind: TokKind::LBracket, line });
                i += 1;
            }
            b']' => {
                out.push(Token { kind: TokKind::RBracket, line });
                i += 1;
            }
            b',' => {
                out.push(Token { kind: TokKind::Comma, line });
                i += 1;
            }
            b';' => {
                out.push(Token { kind: TokKind::Semi, line });
                i += 1;
            }
            b'+' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::PlusEq, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Plus, line });
                    i += 1;
                }
            }
            b'-' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::MinusEq, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Minus, line });
                    i += 1;
                }
            }
            b'*' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::StarEq, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Star, line });
                    i += 1;
                }
            }
            b'/' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::SlashEq, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Slash, line });
                    i += 1;
                }
            }
            b'%' => {
                out.push(Token { kind: TokKind::Percent, line });
                i += 1;
            }
            b'&' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'&' {
                    out.push(Token { kind: TokKind::AmpAmp, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Amp, line });
                    i += 1;
                }
            }
            b'|' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'|' {
                    out.push(Token { kind: TokKind::PipePipe, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Pipe, line });
                    i += 1;
                }
            }
            b'^' => {
                out.push(Token { kind: TokKind::Caret, line });
                i += 1;
            }
            b'~' => {
                out.push(Token { kind: TokKind::Tilde, line });
                i += 1;
            }
            b'=' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::EqEq, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Eq, line });
                    i += 1;
                }
            }
            b'!' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::NotEq, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Bang, line });
                    i += 1;
                }
            }
            b'<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::Le, line });
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                    out.push(Token { kind: TokKind::Shl, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Lt, line });
                    i += 1;
                }
            }
            b'>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                    out.push(Token { kind: TokKind::Ge, line });
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                    out.push(Token { kind: TokKind::Shr, line });
                    i += 2;
                } else {
                    out.push(Token { kind: TokKind::Gt, line });
                    i += 1;
                }
            }
            other => {
                return Err(err(
                    line,
                    format!("unexpected character '{}'", other as char),
                ));
            }
        }
    }
    out.push(Token {
        kind: TokKind::Eof,
        line,
    });
    Ok(out)
}

// ========================================================================= AST & Parser

struct Program {
    functions: Vec<Function>,
}

struct Function {
    name: String,
    params: Vec<String>,
    body: Vec<Stmt>,
    line: usize,
}

enum Stmt {
    Let { name: String, expr: Expr, line: usize },
    LetArray { name: String, elems: Vec<Expr>, line: usize },
    Assign { name: String, expr: Expr, line: usize },
    AssignIndex { name: String, index: Expr, expr: Expr, line: usize },
    If { cond: Expr, then_b: Vec<Stmt>, else_b: Vec<Stmt> },
    While { cond: Expr, body: Vec<Stmt> },
    For {
        init: Option<alloc::boxed::Box<Stmt>>,
        cond: Option<Expr>,
        step: Option<alloc::boxed::Box<Stmt>>,
        body: Vec<Stmt>,
    },
    Break(usize),
    Continue(usize),
    Return(Option<Expr>),
    PrintStr { text: String, newline: bool },
    PrintInt { expr: Expr, newline: bool },
    Expr(Expr),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

enum Expr {
    Int(i64),
    Var(String, usize),
    Index {
        name: String,
        index: alloc::boxed::Box<Expr>,
        line: usize,
    },
    Neg(alloc::boxed::Box<Expr>),
    Not(alloc::boxed::Box<Expr>),
    BitNot(alloc::boxed::Box<Expr>),
    LogAnd {
        lhs: alloc::boxed::Box<Expr>,
        rhs: alloc::boxed::Box<Expr>,
    },
    LogOr {
        lhs: alloc::boxed::Box<Expr>,
        rhs: alloc::boxed::Box<Expr>,
    },
    Bin {
        op: BinOp,
        lhs: alloc::boxed::Box<Expr>,
        rhs: alloc::boxed::Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
        line: usize,
    },
}

struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(toks: &'a [Token]) -> Self {
        Self { toks, pos: 0 }
    }

    fn peek(&self) -> &Token {
        &self.toks[self.pos.min(self.toks.len() - 1)]
    }

    fn peek_next(&self) -> &Token {
        &self.toks[(self.pos + 1).min(self.toks.len() - 1)]
    }

    fn bump(&mut self) -> &Token {
        let t = &self.toks[self.pos.min(self.toks.len() - 1)];
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn expect(&mut self, kind: &TokKind, what: &str) -> CompileResult<()> {
        if &self.peek().kind == kind {
            self.bump();
            Ok(())
        } else {
            Err(err(self.peek().line, format!("expected {what}")))
        }
    }

    fn parse_program(&mut self) -> CompileResult<Program> {
        let mut functions = Vec::new();
        while self.peek().kind != TokKind::Eof {
            functions.push(self.parse_function()?);
        }
        if !functions.iter().any(|f| f.name == "main") {
            return Err(err(1, "missing entry function `fn main()`"));
        }
        Ok(Program { functions })
    }

    fn parse_function(&mut self) -> CompileResult<Function> {
        let line = self.peek().line;
        self.expect(&TokKind::Fn, "`fn`")?;
        let name = match self.bump().kind.clone() {
            TokKind::Ident(n) => n,
            _ => return Err(err(line, "expected function name")),
        };
        self.expect(&TokKind::LParen, "`(`")?;
        let mut params = Vec::new();
        let mut seen_params = BTreeSet::new();
        if self.peek().kind != TokKind::RParen {
            loop {
                let p_line = self.peek().line;
                match self.bump().kind.clone() {
                    TokKind::Ident(p) => {
                        if !seen_params.insert(p.clone()) {
                            return Err(err(p_line, format!("duplicate parameter `{p}`")));
                        }
                        params.push(p);
                    }
                    _ => return Err(err(p_line, "expected parameter name")),
                }
                if self.peek().kind == TokKind::Comma {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        self.expect(&TokKind::RParen, "`)`")?;
        if name == "main" && !params.is_empty() {
            return Err(err(line, "`fn main()` must take 0 parameters"));
        }
        let body = self.parse_block()?;
        Ok(Function {
            name,
            params,
            body,
            line,
        })
    }

    fn parse_block(&mut self) -> CompileResult<Vec<Stmt>> {
        self.expect(&TokKind::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        while !matches!(self.peek().kind, TokKind::RBrace | TokKind::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(&TokKind::RBrace, "`}`")?;
        Ok(stmts)
    }

    fn parse_simple_stmt(&mut self) -> CompileResult<Stmt> {
        let line = self.peek().line;
        match self.peek().kind.clone() {
            TokKind::Let => {
                self.bump();
                let name = match self.bump().kind.clone() {
                    TokKind::Ident(n) => n,
                    _ => return Err(err(line, "expected variable name after `let`")),
                };
                self.expect(&TokKind::Eq, "`=`")?;
                if self.peek().kind == TokKind::LBracket {
                    self.bump();
                    let mut elems = Vec::new();
                    if self.peek().kind != TokKind::RBracket {
                        loop {
                            elems.push(self.parse_expr()?);
                            if self.peek().kind == TokKind::Comma {
                                self.bump();
                                if self.peek().kind == TokKind::RBracket {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(&TokKind::RBracket, "`]`")?;
                    if elems.is_empty() || elems.len() > 64 {
                        return Err(err(line, "stack array length must be between 1 and 64"));
                    }
                    Ok(Stmt::LetArray { name, elems, line })
                } else {
                    let expr = self.parse_expr()?;
                    Ok(Stmt::Let { name, expr, line })
                }
            }
            TokKind::Ident(ref name)
                if matches!(
                    self.peek_next().kind,
                    TokKind::Eq | TokKind::PlusEq | TokKind::MinusEq | TokKind::StarEq | TokKind::SlashEq
                ) =>
            {
                let name = name.clone();
                self.bump();
                let op_tok = self.bump().kind.clone();
                let rhs = self.parse_expr()?;
                let expr = match op_tok {
                    TokKind::Eq => rhs,
                    TokKind::PlusEq => Expr::Bin {
                        op: BinOp::Add,
                        lhs: alloc::boxed::Box::new(Expr::Var(name.clone(), line)),
                        rhs: alloc::boxed::Box::new(rhs),
                    },
                    TokKind::MinusEq => Expr::Bin {
                        op: BinOp::Sub,
                        lhs: alloc::boxed::Box::new(Expr::Var(name.clone(), line)),
                        rhs: alloc::boxed::Box::new(rhs),
                    },
                    TokKind::StarEq => Expr::Bin {
                        op: BinOp::Mul,
                        lhs: alloc::boxed::Box::new(Expr::Var(name.clone(), line)),
                        rhs: alloc::boxed::Box::new(rhs),
                    },
                    TokKind::SlashEq => Expr::Bin {
                        op: BinOp::Div,
                        lhs: alloc::boxed::Box::new(Expr::Var(name.clone(), line)),
                        rhs: alloc::boxed::Box::new(rhs),
                    },
                    _ => unreachable!(),
                };
                Ok(Stmt::Assign { name, expr, line })
            }
            TokKind::Ident(ref name) if self.peek_next().kind == TokKind::LBracket => {
                let save = self.pos;
                let name = name.clone();
                self.bump();
                self.bump(); // `[`
                let index = self.parse_expr()?;
                self.expect(&TokKind::RBracket, "`]`")?;
                if self.peek().kind == TokKind::Eq {
                    self.bump();
                    let expr = self.parse_expr()?;
                    Ok(Stmt::AssignIndex { name, index, expr, line })
                } else {
                    self.pos = save;
                    Ok(Stmt::Expr(self.parse_expr()?))
                }
            }
            _ => Ok(Stmt::Expr(self.parse_expr()?)),
        }
    }

    fn parse_stmt(&mut self) -> CompileResult<Stmt> {
        let line = self.peek().line;
        match self.peek().kind.clone() {
            TokKind::Let => {
                let s = self.parse_simple_stmt()?;
                self.expect(&TokKind::Semi, "`;`")?;
                Ok(s)
            }
            TokKind::If => {
                self.bump();
                let cond = self.parse_expr()?;
                let then_b = self.parse_block()?;
                let else_b = if self.peek().kind == TokKind::Else {
                    self.bump();
                    if self.peek().kind == TokKind::If {
                        vec![self.parse_stmt()?]
                    } else {
                        self.parse_block()?
                    }
                } else {
                    Vec::new()
                };
                Ok(Stmt::If {
                    cond,
                    then_b,
                    else_b,
                })
            }
            TokKind::While => {
                self.bump();
                let cond = self.parse_expr()?;
                let body = self.parse_block()?;
                Ok(Stmt::While { cond, body })
            }
            TokKind::For => {
                self.bump();
                let has_paren = self.peek().kind == TokKind::LParen;
                if has_paren {
                    self.bump();
                }
                let init = if self.peek().kind == TokKind::Semi {
                    None
                } else {
                    Some(alloc::boxed::Box::new(self.parse_simple_stmt()?))
                };
                self.expect(&TokKind::Semi, "`;`")?;
                let cond = if self.peek().kind == TokKind::Semi {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect(&TokKind::Semi, "`;`")?;
                let step = if (has_paren && self.peek().kind == TokKind::RParen)
                    || (!has_paren && self.peek().kind == TokKind::LBrace)
                {
                    None
                } else {
                    Some(alloc::boxed::Box::new(self.parse_simple_stmt()?))
                };
                if has_paren {
                    self.expect(&TokKind::RParen, "`)`")?;
                }
                let body = self.parse_block()?;
                Ok(Stmt::For {
                    init,
                    cond,
                    step,
                    body,
                })
            }
            TokKind::Break => {
                self.bump();
                self.expect(&TokKind::Semi, "`;`")?;
                Ok(Stmt::Break(line))
            }
            TokKind::Continue => {
                self.bump();
                self.expect(&TokKind::Semi, "`;`")?;
                Ok(Stmt::Continue(line))
            }
            TokKind::Return => {
                self.bump();
                let expr = if self.peek().kind == TokKind::Semi {
                    None
                } else {
                    Some(self.parse_expr()?)
                };
                self.expect(&TokKind::Semi, "`;`")?;
                Ok(Stmt::Return(expr))
            }
            TokKind::Ident(ref name)
                if matches!(name.as_str(), "print" | "println" | "print_int" | "println_int")
                    && self.peek_next().kind == TokKind::LParen =>
            {
                let name = name.clone();
                self.bump();
                self.bump();
                let newline = name == "println" || name == "println_int";
                let stmt = if name == "print" || name == "println" {
                    match self.peek().kind.clone() {
                        TokKind::Str(s) => {
                            self.bump();
                            Stmt::PrintStr { text: s, newline }
                        }
                        TokKind::RParen if newline => Stmt::PrintStr {
                            text: String::new(),
                            newline: true,
                        },
                        _ => {
                            let e = self.parse_expr()?;
                            Stmt::PrintInt { expr: e, newline }
                        }
                    }
                } else {
                    let e = self.parse_expr()?;
                    Stmt::PrintInt { expr: e, newline }
                };
                self.expect(&TokKind::RParen, "`)`")?;
                self.expect(&TokKind::Semi, "`;`")?;
                Ok(stmt)
            }
            _ => {
                let s = self.parse_simple_stmt()?;
                self.expect(&TokKind::Semi, "`;`")?;
                Ok(s)
            }
        }
    }

    fn parse_expr(&mut self) -> CompileResult<Expr> {
        self.parse_log_or()
    }

    fn parse_log_or(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_log_and()?;
        while self.peek().kind == TokKind::PipePipe {
            self.bump();
            let rhs = self.parse_log_and()?;
            lhs = Expr::LogOr {
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_log_and(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_bitor()?;
        while self.peek().kind == TokKind::AmpAmp {
            self.bump();
            let rhs = self.parse_bitor()?;
            lhs = Expr::LogAnd {
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_bitor(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_bitxor()?;
        while self.peek().kind == TokKind::Pipe {
            self.bump();
            let rhs = self.parse_bitxor()?;
            lhs = Expr::Bin {
                op: BinOp::BitOr,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_bitxor(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_bitand()?;
        while self.peek().kind == TokKind::Caret {
            self.bump();
            let rhs = self.parse_bitand()?;
            lhs = Expr::Bin {
                op: BinOp::BitXor,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_bitand(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_cmp()?;
        while self.peek().kind == TokKind::Amp {
            self.bump();
            let rhs = self.parse_cmp()?;
            lhs = Expr::Bin {
                op: BinOp::BitAnd,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_shift()?;
        loop {
            let op = match self.peek().kind {
                TokKind::EqEq => BinOp::Eq,
                TokKind::NotEq => BinOp::Ne,
                TokKind::Lt => BinOp::Lt,
                TokKind::Le => BinOp::Le,
                TokKind::Gt => BinOp::Gt,
                TokKind::Ge => BinOp::Ge,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_shift()?;
            lhs = Expr::Bin {
                op,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_shift(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Shl => BinOp::Shl,
                TokKind::Shr => BinOp::Shr,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_add()?;
            lhs = Expr::Bin {
                op,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Plus => BinOp::Add,
                TokKind::Minus => BinOp::Sub,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_mul()?;
            lhs = Expr::Bin {
                op,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> CompileResult<Expr> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek().kind {
                TokKind::Star => BinOp::Mul,
                TokKind::Slash => BinOp::Div,
                TokKind::Percent => BinOp::Mod,
                _ => break,
            };
            self.bump();
            let rhs = self.parse_unary()?;
            lhs = Expr::Bin {
                op,
                lhs: alloc::boxed::Box::new(lhs),
                rhs: alloc::boxed::Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> CompileResult<Expr> {
        match self.peek().kind {
            TokKind::Minus => {
                self.bump();
                Ok(Expr::Neg(alloc::boxed::Box::new(self.parse_unary()?)))
            }
            TokKind::Bang => {
                self.bump();
                Ok(Expr::Not(alloc::boxed::Box::new(self.parse_unary()?)))
            }
            TokKind::Tilde => {
                self.bump();
                Ok(Expr::BitNot(alloc::boxed::Box::new(self.parse_unary()?)))
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> CompileResult<Expr> {
        let tok = self.peek().clone();
        match tok.kind {
            TokKind::Int(v) => {
                self.bump();
                Ok(Expr::Int(v))
            }
            TokKind::LParen => {
                self.bump();
                let e = self.parse_expr()?;
                self.expect(&TokKind::RParen, "`)`")?;
                Ok(e)
            }
            TokKind::Ident(name) => {
                self.bump();
                if self.peek().kind == TokKind::LParen {
                    self.bump();
                    let mut args = Vec::new();
                    if self.peek().kind != TokKind::RParen {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.peek().kind == TokKind::Comma {
                                self.bump();
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect(&TokKind::RParen, "`)`")?;
                    Ok(Expr::Call {
                        name,
                        args,
                        line: tok.line,
                    })
                } else if self.peek().kind == TokKind::LBracket {
                    self.bump();
                    let index = self.parse_expr()?;
                    self.expect(&TokKind::RBracket, "`]`")?;
                    Ok(Expr::Index {
                        name,
                        index: alloc::boxed::Box::new(index),
                        line: tok.line,
                    })
                } else {
                    Ok(Expr::Var(name, tok.line))
                }
            }
            _ => Err(err(tok.line, "expected expression")),
        }
    }
}

struct LocalLayout {
    scalars: BTreeMap<String, usize>,
    arrays: BTreeMap<String, (usize, usize)>, // name -> (base_slot, len)
    total_slots: usize,
}

/// Collects all local scalar variables & stack arrays in a function body to size the stack frame.
fn collect_locals(params: &[String], body: &[Stmt]) -> LocalLayout {
    let mut layout = LocalLayout {
        scalars: BTreeMap::new(),
        arrays: BTreeMap::new(),
        total_slots: 0,
    };
    for p in params {
        if !layout.scalars.contains_key(p) {
            let id = layout.total_slots;
            layout.total_slots += 1;
            layout.scalars.insert(p.clone(), id);
        }
    }
    fn walk(stmts: &[Stmt], layout: &mut LocalLayout) {
        for s in stmts {
            match s {
                Stmt::Let { name, .. } => {
                    if !layout.scalars.contains_key(name) && !layout.arrays.contains_key(name) {
                        let id = layout.total_slots;
                        layout.total_slots += 1;
                        layout.scalars.insert(name.clone(), id);
                    }
                }
                Stmt::LetArray { name, elems, .. } => {
                    if !layout.arrays.contains_key(name) && !layout.scalars.contains_key(name) {
                        let base = layout.total_slots;
                        let len = elems.len().max(1);
                        layout.total_slots += len;
                        layout.arrays.insert(name.clone(), (base, len));
                    }
                }
                Stmt::If { then_b, else_b, .. } => {
                    walk(then_b, layout);
                    walk(else_b, layout);
                }
                Stmt::While { body, .. } => walk(body, layout),
                Stmt::For { init, step, body, .. } => {
                    if let Some(i) = init {
                        walk(core::slice::from_ref(i.as_ref()), layout);
                    }
                    if let Some(st) = step {
                        walk(core::slice::from_ref(st.as_ref()), layout);
                    }
                    walk(body, layout);
                }
                _ => {}
            }
        }
    }
    walk(body, &mut layout);
    layout
}

struct ScopeTracker {
    frames: Vec<BTreeSet<String>>,
}

impl ScopeTracker {
    fn new(params: &[String]) -> Self {
        let mut root = BTreeSet::new();
        for p in params {
            root.insert(p.clone());
        }
        Self { frames: vec![root] }
    }
    fn push(&mut self) {
        self.frames.push(BTreeSet::new());
    }
    fn pop(&mut self) {
        if self.frames.len() > 1 {
            self.frames.pop();
        }
    }
    fn declare(&mut self, name: &str) {
        if let Some(top) = self.frames.last_mut() {
            top.insert(name.to_string());
        }
    }
    fn is_declared(&self, name: &str) -> bool {
        self.frames.iter().rev().any(|f| f.contains(name))
    }
}

struct LoopTargets {
    break_patches: Vec<usize>,
    continue_patches: Vec<usize>,
}

// ========================================================================= ELF64 builder

const ELF_BASE: u64 = 0x40_0000;
const ELF_HDR_LEN: usize = 64 + 56; // Ehdr + 1 Phdr = 120 bytes (0x78)

fn build_elf64(machine: u16, code: &[u8], rodata: &[u8], entry_off: usize) -> Vec<u8> {
    let total = ELF_HDR_LEN + code.len() + rodata.len();
    let mut out = Vec::with_capacity(total);
    // ELF64 Header (64 bytes)
    out.extend_from_slice(b"\x7fELF");
    out.push(2); // 64-bit
    out.push(1); // little-endian
    out.push(1); // EV_CURRENT
    out.push(0); // ELFOSABI_NONE
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    out.extend_from_slice(&machine.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes()); // version
    out.extend_from_slice(&(ELF_BASE + (ELF_HDR_LEN + entry_off) as u64).to_le_bytes());
    out.extend_from_slice(&64u64.to_le_bytes()); // e_phoff
    out.extend_from_slice(&0u64.to_le_bytes()); // e_shoff
    out.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    out.extend_from_slice(&64u16.to_le_bytes()); // e_ehsize
    out.extend_from_slice(&56u16.to_le_bytes()); // e_phentsize
    out.extend_from_slice(&1u16.to_le_bytes()); // e_phnum
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shentsize
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx
    // Program Header: single PT_LOAD (PF_R | PF_X = 5, W^X compliant)
    out.extend_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    out.extend_from_slice(&5u32.to_le_bytes()); // PF_R | PF_X
    out.extend_from_slice(&0u64.to_le_bytes()); // p_offset
    out.extend_from_slice(&ELF_BASE.to_le_bytes()); // p_vaddr
    out.extend_from_slice(&ELF_BASE.to_le_bytes()); // p_paddr
    out.extend_from_slice(&(total as u64).to_le_bytes()); // p_filesz
    out.extend_from_slice(&(total as u64).to_le_bytes()); // p_memsz
    out.extend_from_slice(&0x1000u64.to_le_bytes()); // p_align
    debug_assert_eq!(out.len(), ELF_HDR_LEN);
    out.extend_from_slice(code);
    out.extend_from_slice(rodata);
    out
}

// ========================================================================= x86_64 codegen

mod codegen_x86_64 {
    use super::*;

    struct PatchCall {
        at: usize,
        target: String,
        line: usize,
    }

    struct PatchStr {
        at: usize,
        rodata_off: usize,
    }

    struct Emit {
        code: Vec<u8>,
        rodata: Vec<u8>,
        fn_offsets: BTreeMap<String, usize>,
        fn_arity: BTreeMap<String, usize>,
        call_patches: Vec<PatchCall>,
        str_patches: Vec<PatchStr>,
        print_i64_off: usize,
        loops: Vec<LoopTargets>,
    }

    impl Emit {
        fn new() -> Self {
            Self {
                code: Vec::new(),
                rodata: Vec::new(),
                fn_offsets: BTreeMap::new(),
                fn_arity: BTreeMap::new(),
                call_patches: Vec::new(),
                str_patches: Vec::new(),
                print_i64_off: 0,
                loops: Vec::new(),
            }
        }

        fn push(&mut self, bytes: &[u8]) {
            self.code.extend_from_slice(bytes);
        }

        fn add_str(&mut self, s: &str) -> (usize, usize) {
            let off = self.rodata.len();
            self.rodata.extend_from_slice(s.as_bytes());
            (off, s.len())
        }

        fn emit_mov_rax_imm(&mut self, val: i64) {
            if (i32::MIN as i64..=i32::MAX as i64).contains(&val) {
                // mov rax, imm32 (sign-extended)
                self.push(&[0x48, 0xC7, 0xC0]);
                self.push(&(val as i32).to_le_bytes());
            } else {
                // movabs rax, imm64
                self.push(&[0x48, 0xB8]);
                self.push(&val.to_le_bytes());
            }
        }

        fn emit_load_local(&mut self, slot: usize) {
            let disp = -(((slot + 1) * 8) as i32);
            // mov rax, [rbp + disp32]
            self.push(&[0x48, 0x8B, 0x85]);
            self.push(&disp.to_le_bytes());
        }

        fn emit_store_local(&mut self, slot: usize) {
            let disp = -(((slot + 1) * 8) as i32);
            // mov [rbp + disp32], rax
            self.push(&[0x48, 0x89, 0x85]);
            self.push(&disp.to_le_bytes());
        }

        fn emit_call_rel(&mut self, target: &str, line: usize) {
            self.push(&[0xE8]);
            let at = self.code.len();
            self.push(&[0, 0, 0, 0]);
            self.call_patches.push(PatchCall {
                at,
                target: target.to_string(),
                line,
            });
        }

        fn emit_jmp_placeholder(&mut self) -> usize {
            self.push(&[0xE9]);
            let at = self.code.len();
            self.push(&[0, 0, 0, 0]);
            at
        }

        fn emit_jz_placeholder(&mut self) -> usize {
            // test rax, rax; jz rel32
            self.push(&[0x48, 0x85, 0xC0, 0x0F, 0x84]);
            let at = self.code.len();
            self.push(&[0, 0, 0, 0]);
            at
        }

        fn emit_jnz_placeholder(&mut self) -> usize {
            // test rax, rax; jnz rel32
            self.push(&[0x48, 0x85, 0xC0, 0x0F, 0x85]);
            let at = self.code.len();
            self.push(&[0, 0, 0, 0]);
            at
        }

        fn emit_jcc_placeholder(&mut self, cc: u8) -> usize {
            self.push(&[0x0F, cc]);
            let at = self.code.len();
            self.push(&[0, 0, 0, 0]);
            at
        }

        fn emit_clamp_index(&mut self, len: usize) {
            // Clamps signed rax into [0, len - 1] branchlessly using cmov.
            // xor edx, edx; test rax, rax; cmovs rax, rdx
            self.push(&[0x31, 0xD2, 0x48, 0x85, 0xC0, 0x48, 0x0F, 0x48, 0xC2]);
            // mov rdx, (len - 1) as i32; cmp rax, rdx; cmovg rax, rdx
            let max_idx = (len.saturating_sub(1)) as i32;
            self.push(&[0x48, 0xC7, 0xC2]);
            self.push(&max_idx.to_le_bytes());
            self.push(&[0x48, 0x39, 0xD0, 0x48, 0x0F, 0x4F, 0xC2]);
        }

        fn patch_rel32(&mut self, at: usize, target: usize) {
            let rel = (target as isize - (at as isize + 4)) as i32;
            self.code[at..at + 4].copy_from_slice(&rel.to_le_bytes());
        }

        fn emit_print_str(&mut self, s: &str) {
            if s.is_empty() {
                return;
            }
            let (off, len) = self.add_str(s);
            // lea rsi, [rip + disp32]
            self.push(&[0x48, 0x8D, 0x35]);
            let at = self.code.len();
            self.push(&[0, 0, 0, 0]);
            self.str_patches.push(PatchStr { at, rodata_off: off });
            // mov eax, 1 (SYS_WRITE); mov edi, 1 (stdout); mov edx, len; syscall
            self.push(&[0xB8, 0x01, 0x00, 0x00, 0x00]);
            self.push(&[0xBF, 0x01, 0x00, 0x00, 0x00]);
            self.push(&[0xBA]);
            self.push(&(len as u32).to_le_bytes());
            self.push(&[0x0F, 0x05]);
        }

        /// Emits `__aq_print_i64(rdi = value, rsi = append_newline: 0|1)`.
        fn emit_runtime_print_i64(&mut self) {
            self.print_i64_off = self.code.len();
            // Prologue: reserve 48 bytes stack scratch (aligned).
            // push rbp; mov rbp, rsp; sub rsp, 48
            self.push(&[0x55, 0x48, 0x89, 0xE5, 0x48, 0x83, 0xEC, 0x30]);
            // r8 = end pointer = rbp; r9 = end pointer copy; r10 = rdi (val)
            // mov r8, rbp; mov r9, rbp; mov r10, rdi
            self.push(&[0x49, 0x89, 0xE8, 0x49, 0x89, 0xE9, 0x49, 0x89, 0xFA]);
            // if rsi != 0: dec r8; mov byte [r8], '\n'
            // test rsi, rsi; jz +8; dec r8; mov byte ptr [r8], 0x0a
            self.push(&[0x48, 0x85, 0xF6, 0x74, 0x07, 0x49, 0xFF, 0xC8, 0x41, 0xC6, 0x00, 0x0A]);
            // r11b = sign flag (0 or 1); mov rax, r10; xor r11d, r11d
            self.push(&[0x4C, 0x89, 0xD0, 0x45, 0x31, 0xDB]);
            // test rax, rax; jns +6; mov r11d, 1; neg rax
            self.push(&[0x48, 0x85, 0xC0, 0x79, 0x09, 0x41, 0xBB, 0x01, 0x00, 0x00, 0x00, 0x48, 0xF7, 0xD8]);
            // mov ecx, 10
            self.push(&[0xB9, 0x0A, 0x00, 0x00, 0x00]);
            // Loop:
            let loop_top = self.code.len();
            // xor edx, edx; div rcx (unsigned div handles i64::MIN cleanly!)
            self.push(&[0x31, 0xD2, 0x48, 0xF7, 0xF1]);
            // add dl, '0'; dec r8; mov [r8], dl
            self.push(&[0x80, 0xC2, 0x30, 0x49, 0xFF, 0xC8, 0x41, 0x88, 0x10]);
            // test rax, rax; jnz loop_top
            self.push(&[0x48, 0x85, 0xC0, 0x0F, 0x85]);
            let at = self.code.len();
            self.push(&[0, 0, 0, 0]);
            self.patch_rel32(at, loop_top);
            // if sign != 0: dec r8; mov byte [r8], '-'
            self.push(&[0x45, 0x85, 0xDB, 0x74, 0x07, 0x49, 0xFF, 0xC8, 0x41, 0xC6, 0x00, 0x2D]);
            // SYS_WRITE(1, r8, r9 - r8)
            // mov eax, 1; mov edi, 1; mov rsi, r8; mov rdx, r9; sub rdx, r8; syscall
            self.push(&[
                0xB8, 0x01, 0x00, 0x00, 0x00,
                0xBF, 0x01, 0x00, 0x00, 0x00,
                0x4C, 0x89, 0xC6,
                0x4C, 0x89, 0xCA,
                0x4C, 0x29, 0xC2,
                0x0F, 0x05,
            ]);
            // Epilogue: leave; ret
            self.push(&[0xC9, 0xC3]);
        }

        fn emit_expr(
            &mut self,
            expr: &Expr,
            layout: &LocalLayout,
            scopes: &ScopeTracker,
        ) -> CompileResult<()> {
            match expr {
                Expr::Int(v) => self.emit_mov_rax_imm(*v),
                Expr::Var(name, line) => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined variable `{name}`")));
                    }
                    let slot = *layout
                        .scalars
                        .get(name)
                        .ok_or_else(|| err(*line, format!("`{name}` is an array; index it with `{name}[i]`")))?;
                    self.emit_load_local(slot);
                }
                Expr::Index { name, index, line } => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined array `{name}`")));
                    }
                    let &(base, len) = layout
                        .arrays
                        .get(name)
                        .ok_or_else(|| err(*line, format!("`{name}` is not an array")))?;
                    self.emit_expr(index, layout, scopes)?;
                    self.emit_clamp_index(len);
                    // neg rax; mov rax, [rbp + rax*8 + disp32]
                    let disp = -(((base + 1) * 8) as i32);
                    self.push(&[0x48, 0xF7, 0xD8, 0x48, 0x8B, 0x84, 0xC5]);
                    self.push(&disp.to_le_bytes());
                }
                Expr::Neg(inner) => {
                    self.emit_expr(inner, layout, scopes)?;
                    self.push(&[0x48, 0xF7, 0xD8]); // neg rax
                }
                Expr::Not(inner) => {
                    self.emit_expr(inner, layout, scopes)?;
                    // test rax, rax; sete al; movzx rax, al
                    self.push(&[0x48, 0x85, 0xC0, 0x0F, 0x94, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
                }
                Expr::BitNot(inner) => {
                    self.emit_expr(inner, layout, scopes)?;
                    self.push(&[0x48, 0xF7, 0xD0]); // not rax
                }
                Expr::LogAnd { lhs, rhs } => {
                    self.emit_expr(lhs, layout, scopes)?;
                    let jz_false = self.emit_jz_placeholder();
                    self.emit_expr(rhs, layout, scopes)?;
                    // test rax, rax; setne al; movzx rax, al
                    self.push(&[0x48, 0x85, 0xC0, 0x0F, 0x95, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
                    let end = self.code.len();
                    self.patch_rel32(jz_false, end);
                }
                Expr::LogOr { lhs, rhs } => {
                    self.emit_expr(lhs, layout, scopes)?;
                    let jnz_true = self.emit_jnz_placeholder();
                    self.emit_expr(rhs, layout, scopes)?;
                    self.push(&[0x48, 0x85, 0xC0, 0x0F, 0x95, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
                    let jmp_end = self.emit_jmp_placeholder();
                    let set_true = self.code.len();
                    self.patch_rel32(jnz_true, set_true);
                    self.push(&[0xB8, 0x01, 0x00, 0x00, 0x00]); // mov eax, 1
                    let end = self.code.len();
                    self.patch_rel32(jmp_end, end);
                }
                Expr::Bin { op, lhs, rhs } => {
                    self.emit_expr(lhs, layout, scopes)?;
                    self.push(&[0x50]); // push rax
                    self.emit_expr(rhs, layout, scopes)?;
                    self.push(&[0x48, 0x89, 0xC1, 0x58]); // mov rcx, rax; pop rax
                    match op {
                        BinOp::Add => self.push(&[0x48, 0x01, 0xC8]),
                        BinOp::Sub => self.push(&[0x48, 0x29, 0xC8]),
                        BinOp::Mul => self.push(&[0x48, 0x0F, 0xAF, 0xC1]),
                        BinOp::BitAnd => self.push(&[0x48, 0x21, 0xC8]),
                        BinOp::BitOr => self.push(&[0x48, 0x09, 0xC8]),
                        BinOp::BitXor => self.push(&[0x48, 0x31, 0xC8]),
                        BinOp::Shl => self.push(&[0x48, 0xD3, 0xE0]), // shl rax, cl
                        BinOp::Shr => self.push(&[0x48, 0xD3, 0xF8]), // sar rax, cl
                        BinOp::Div | BinOp::Mod => {
                            // Guard BOTH div-by-zero (`rcx == 0`) AND `i64::MIN / -1` (`#DE` trap)!
                            // test rcx, rcx; jz zero_case
                            self.push(&[0x48, 0x85, 0xC9]);
                            let jz_zero = self.emit_jcc_placeholder(0x84);
                            // cmp rcx, -1; jne do_div
                            self.push(&[0x48, 0x83, 0xF9, 0xFF]);
                            let jne_div1 = self.emit_jcc_placeholder(0x85);
                            // movabs rdx, i64::MIN; cmp rax, rdx; jne do_div
                            self.push(&[0x48, 0xBA]);
                            self.push(&i64::MIN.to_le_bytes());
                            self.push(&[0x48, 0x39, 0xD0]);
                            let jne_div2 = self.emit_jcc_placeholder(0x85);
                            // Overflow case (`i64::MIN / -1` -> `i64::MIN`, `i64::MIN % -1` -> `0`)
                            if *op == BinOp::Mod {
                                self.push(&[0x31, 0xC0]); // xor eax, eax
                            }
                            let jmp_done_ovf = self.emit_jmp_placeholder();
                            let zero_lbl = self.code.len();
                            self.patch_rel32(jz_zero, zero_lbl);
                            self.push(&[0x31, 0xC0]); // xor eax, eax
                            let jmp_done_zero = self.emit_jmp_placeholder();
                            let do_div = self.code.len();
                            self.patch_rel32(jne_div1, do_div);
                            self.patch_rel32(jne_div2, do_div);
                            self.push(&[0x48, 0x99, 0x48, 0xF7, 0xF9]); // cqo; idiv rcx
                            if *op == BinOp::Mod {
                                self.push(&[0x48, 0x89, 0xD0]); // mov rax, rdx
                            }
                            let done = self.code.len();
                            self.patch_rel32(jmp_done_ovf, done);
                            self.patch_rel32(jmp_done_zero, done);
                        }
                        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                            let setcc = match op {
                                BinOp::Eq => 0x94,
                                BinOp::Ne => 0x95,
                                BinOp::Lt => 0x9C,
                                BinOp::Le => 0x9E,
                                BinOp::Gt => 0x9F,
                                BinOp::Ge => 0x9D,
                                _ => unreachable!(),
                            };
                            // cmp rax, rcx; setcc al; movzx rax, al
                            self.push(&[0x48, 0x39, 0xC8, 0x0F, setcc, 0xC0, 0x48, 0x0F, 0xB6, 0xC0]);
                        }
                    }
                }
                Expr::Call { name, args, line } => match name.as_str() {
                    "uptime" => {
                        if !args.is_empty() {
                            return Err(err(*line, "`uptime()` takes 0 arguments"));
                        }
                        self.push(&[0xB8, 0x07, 0x00, 0x00, 0x00, 0x0F, 0x05]);
                    }
                    "getpid" => {
                        if !args.is_empty() {
                            return Err(err(*line, "`getpid()` takes 0 arguments"));
                        }
                        self.push(&[0xB8, 0x08, 0x00, 0x00, 0x00, 0x0F, 0x05]);
                    }
                    "exit" => {
                        if args.len() != 1 {
                            return Err(err(*line, "`exit(code)` takes 1 argument"));
                        }
                        self.emit_expr(&args[0], layout, scopes)?;
                        // mov rdi, rax; xor eax, eax; syscall
                        self.push(&[0x48, 0x89, 0xC7, 0x31, 0xC0, 0x0F, 0x05]);
                    }
                    "accel_bench" => {
                        if !args.is_empty() {
                            return Err(err(*line, "`accel_bench()` takes 0 arguments"));
                        }
                        // mov eax, 20 (SYS_ACCEL); mov edi, 5 (bench); syscall
                        self.push(&[
                            0xB8, 0x14, 0x00, 0x00, 0x00, 0xBF, 0x05, 0x00, 0x00, 0x00, 0x0F, 0x05,
                        ]);
                    }
                    "accel_gemm" | "accel_gemm_i8" => {
                        if args.len() != 1 {
                            return Err(err(*line, format!("`{name}(dim)` takes 1 argument")));
                        }
                        let dtype: u8 = if name == "accel_gemm_i8" { 0 } else { 3 };
                        self.emit_expr(&args[0], layout, scopes)?;
                        // mov rsi, rax (dim); mov eax, 20 (SYS_ACCEL); mov edi, 4; mov edx, dtype; syscall
                        self.push(&[
                            0x48, 0x89, 0xC6, 0xB8, 0x14, 0x00, 0x00, 0x00, 0xBF, 0x04, 0x00, 0x00,
                            0x00, 0xBA, dtype, 0x00, 0x00, 0x00, 0x0F, 0x05,
                        ]);
                    }
                    _ => {
                        let expected = *self
                            .fn_arity
                            .get(name)
                            .ok_or_else(|| err(*line, format!("unknown function `{name}`")))?;
                        if args.len() != expected {
                            return Err(err(
                                *line,
                                format!("`{name}` expects {expected} arguments, got {}", args.len()),
                            ));
                        }
                        for arg in args.iter().rev() {
                            self.emit_expr(arg, layout, scopes)?;
                            self.push(&[0x50]); // push rax
                        }
                        self.emit_call_rel(name, *line);
                        if !args.is_empty() {
                            let bytes = (args.len() * 8) as u32;
                            self.push(&[0x48, 0x81, 0xC4]);
                            self.push(&bytes.to_le_bytes());
                        }
                    }
                },
            }
            Ok(())
        }

        fn emit_stmt(
            &mut self,
            stmt: &Stmt,
            layout: &LocalLayout,
            scopes: &mut ScopeTracker,
        ) -> CompileResult<()> {
            match stmt {
                Stmt::Let { name, expr, line } => {
                    let slot = *layout
                        .scalars
                        .get(name)
                        .ok_or_else(|| err(*line, format!("cannot redeclare array `{name}` as scalar")))?;
                    self.emit_expr(expr, layout, scopes)?;
                    self.emit_store_local(slot);
                    scopes.declare(name);
                }
                Stmt::LetArray { name, elems, line } => {
                    let &(base, len) = layout
                        .arrays
                        .get(name)
                        .ok_or_else(|| err(*line, format!("cannot redeclare scalar `{name}` as array")))?;
                    for (k, elem) in elems.iter().take(len).enumerate() {
                        self.emit_expr(elem, layout, scopes)?;
                        self.emit_store_local(base + k);
                    }
                    scopes.declare(name);
                }
                Stmt::Assign { name, expr, line } => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined variable `{name}`")));
                    }
                    let slot = *layout
                        .scalars
                        .get(name)
                        .ok_or_else(|| err(*line, format!("cannot assign scalar to array `{name}`")))?;
                    self.emit_expr(expr, layout, scopes)?;
                    self.emit_store_local(slot);
                }
                Stmt::AssignIndex { name, index, expr, line } => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined array `{name}`")));
                    }
                    let &(base, len) = layout
                        .arrays
                        .get(name)
                        .ok_or_else(|| err(*line, format!("`{name}` is not an array")))?;
                    self.emit_expr(expr, layout, scopes)?;
                    self.push(&[0x50]); // push rax (value)
                    self.emit_expr(index, layout, scopes)?;
                    self.emit_clamp_index(len);
                    // neg rax; pop rcx; mov [rbp + rax*8 + disp32], rcx
                    let disp = -(((base + 1) * 8) as i32);
                    self.push(&[0x48, 0xF7, 0xD8, 0x59, 0x48, 0x89, 0x8C, 0xC5]);
                    self.push(&disp.to_le_bytes());
                }
                Stmt::If {
                    cond,
                    then_b,
                    else_b,
                } => {
                    self.emit_expr(cond, layout, scopes)?;
                    let jz = self.emit_jz_placeholder();
                    scopes.push();
                    for s in then_b {
                        self.emit_stmt(s, layout, scopes)?;
                    }
                    scopes.pop();
                    if else_b.is_empty() {
                        let end = self.code.len();
                        self.patch_rel32(jz, end);
                    } else {
                        let jmp_end = self.emit_jmp_placeholder();
                        let else_start = self.code.len();
                        self.patch_rel32(jz, else_start);
                        scopes.push();
                        for s in else_b {
                            self.emit_stmt(s, layout, scopes)?;
                        }
                        scopes.pop();
                        let end = self.code.len();
                        self.patch_rel32(jmp_end, end);
                    }
                }
                Stmt::While { cond, body } => {
                    let top = self.code.len();
                    self.emit_expr(cond, layout, scopes)?;
                    let jz = self.emit_jz_placeholder();
                    self.loops.push(LoopTargets {
                        break_patches: Vec::new(),
                        continue_patches: Vec::new(),
                    });
                    scopes.push();
                    for s in body {
                        self.emit_stmt(s, layout, scopes)?;
                    }
                    scopes.pop();
                    let back = self.emit_jmp_placeholder();
                    self.patch_rel32(back, top);
                    let end = self.code.len();
                    self.patch_rel32(jz, end);
                    if let Some(lt) = self.loops.pop() {
                        for at in lt.continue_patches {
                            self.patch_rel32(at, top);
                        }
                        for at in lt.break_patches {
                            self.patch_rel32(at, end);
                        }
                    }
                }
                Stmt::For { init, cond, step, body } => {
                    scopes.push();
                    if let Some(init_stmt) = init {
                        self.emit_stmt(init_stmt, layout, scopes)?;
                    }
                    let cond_top = self.code.len();
                    let jz_opt = if let Some(c) = cond {
                        self.emit_expr(c, layout, scopes)?;
                        Some(self.emit_jz_placeholder())
                    } else {
                        None
                    };
                    self.loops.push(LoopTargets {
                        break_patches: Vec::new(),
                        continue_patches: Vec::new(),
                    });
                    scopes.push();
                    for s in body {
                        self.emit_stmt(s, layout, scopes)?;
                    }
                    scopes.pop();
                    let step_pos = self.code.len();
                    if let Some(step_stmt) = step {
                        self.emit_stmt(step_stmt, layout, scopes)?;
                    }
                    let back = self.emit_jmp_placeholder();
                    self.patch_rel32(back, cond_top);
                    let end = self.code.len();
                    if let Some(jz) = jz_opt {
                        self.patch_rel32(jz, end);
                    }
                    if let Some(lt) = self.loops.pop() {
                        for at in lt.continue_patches {
                            self.patch_rel32(at, step_pos);
                        }
                        for at in lt.break_patches {
                            self.patch_rel32(at, end);
                        }
                    }
                    scopes.pop();
                }
                Stmt::Break(line) => {
                    let at = self.emit_jmp_placeholder();
                    let lt = self
                        .loops
                        .last_mut()
                        .ok_or_else(|| err(*line, "`break` used outside of a loop"))?;
                    lt.break_patches.push(at);
                }
                Stmt::Continue(line) => {
                    let at = self.emit_jmp_placeholder();
                    let lt = self
                        .loops
                        .last_mut()
                        .ok_or_else(|| err(*line, "`continue` used outside of a loop"))?;
                    lt.continue_patches.push(at);
                }
                Stmt::Return(expr) => {
                    if let Some(e) = expr {
                        self.emit_expr(e, layout, scopes)?;
                    } else {
                        self.push(&[0x31, 0xC0]); // xor eax, eax
                    }
                    self.push(&[0xC9, 0xC3]); // leave; ret
                }
                Stmt::PrintStr { text, newline } => {
                    if *newline {
                        let mut full = text.clone();
                        full.push('\n');
                        self.emit_print_str(&full);
                    } else {
                        self.emit_print_str(text);
                    }
                }
                Stmt::PrintInt { expr, newline } => {
                    self.emit_expr(expr, layout, scopes)?;
                    // mov rdi, rax; mov esi, 0|1; call __aq_print_i64
                    self.push(&[0x48, 0x89, 0xC7]);
                    self.push(&[0xBE, if *newline { 1 } else { 0 }, 0, 0, 0]);
                    self.push(&[0xE8]);
                    let at = self.code.len();
                    self.push(&[0, 0, 0, 0]);
                    self.patch_rel32(at, self.print_i64_off);
                }
                Stmt::Expr(e) => self.emit_expr(e, layout, scopes)?,
            }
            Ok(())
        }
    }

    pub fn emit(prog: &Program) -> CompileResult<(Vec<u8>, usize, usize)> {
        let mut e = Emit::new();
        for f in &prog.functions {
            if e.fn_arity.insert(f.name.clone(), f.params.len()).is_some() {
                return Err(err(f.line, format!("duplicate function `{}`", f.name)));
            }
        }
        // Entry point `_start` at offset 0: call main; mov rdi, rax; xor eax, eax; syscall
        let entry_off = e.code.len();
        e.emit_call_rel("main", 1);
        e.push(&[0x48, 0x89, 0xC7, 0x31, 0xC0, 0x0F, 0x05]);

        e.emit_runtime_print_i64();

        for f in &prog.functions {
            let off = e.code.len();
            e.fn_offsets.insert(f.name.clone(), off);
            let layout = collect_locals(&f.params, &f.body);
            let frame_size = ((layout.total_slots * 8) + 15) & !15;
            // push rbp; mov rbp, rsp; sub rsp, frame_size
            e.push(&[0x55, 0x48, 0x89, 0xE5]);
            if frame_size > 0 {
                e.push(&[0x48, 0x81, 0xEC]);
                e.push(&(frame_size as u32).to_le_bytes());
            }
            // Copy arguments from [rbp + 16 + i*8] into local slots.
            for (i, p) in f.params.iter().enumerate() {
                let slot = layout.scalars[p];
                let src_disp = (16 + i * 8) as i32;
                e.push(&[0x48, 0x8B, 0x85]);
                e.push(&src_disp.to_le_bytes());
                e.emit_store_local(slot);
            }
            let mut scopes = ScopeTracker::new(&f.params);
            for s in &f.body {
                e.emit_stmt(s, &layout, &mut scopes)?;
            }
            // Default return 0: xor eax, eax; leave; ret
            e.push(&[0x31, 0xC0, 0xC9, 0xC3]);
        }

        // Patch calls.
        let calls = core::mem::take(&mut e.call_patches);
        for p in calls {
            let target = *e
                .fn_offsets
                .get(&p.target)
                .ok_or_else(|| err(p.line, format!("unknown function `{}`", p.target)))?;
            e.patch_rel32(p.at, target);
        }

        // Align code length to 8 bytes before rodata.
        while e.code.len() % 8 != 0 {
            e.code.push(0x90);
        }
        let code_len = e.code.len();
        let rodata_len = e.rodata.len();

        // Patch RIP-relative string references.
        let strs = core::mem::take(&mut e.str_patches);
        for p in strs {
            let target = code_len + p.rodata_off;
            e.patch_rel32(p.at, target);
        }

        let elf = build_elf64(0x3E, &e.code, &e.rodata, entry_off);
        Ok((elf, code_len, rodata_len))
    }
}

// ========================================================================= aarch64 codegen

mod codegen_aarch64 {
    use super::*;

    struct PatchCall {
        idx: usize, // instruction index in `words`
        target: String,
        line: usize,
    }

    struct PatchStr {
        idx: usize,
        rodata_off: usize,
    }

    struct Emit {
        words: Vec<u32>,
        rodata: Vec<u8>,
        fn_words: BTreeMap<String, usize>,
        fn_arity: BTreeMap<String, usize>,
        call_patches: Vec<PatchCall>,
        str_patches: Vec<PatchStr>,
        print_i64_idx: usize,
        loops: Vec<LoopTargets>,
    }

    impl Emit {
        fn new() -> Self {
            Self {
                words: Vec::new(),
                rodata: Vec::new(),
                fn_words: BTreeMap::new(),
                fn_arity: BTreeMap::new(),
                call_patches: Vec::new(),
                str_patches: Vec::new(),
                print_i64_idx: 0,
                loops: Vec::new(),
            }
        }

        fn emit(&mut self, insn: u32) {
            self.words.push(insn);
        }

        fn add_str(&mut self, s: &str) -> (usize, usize) {
            let off = self.rodata.len();
            self.rodata.extend_from_slice(s.as_bytes());
            (off, s.len())
        }

        fn emit_mov_imm(&mut self, rd: u32, val: u64) {
            // movz rd, imm16, lsl #0
            self.emit(0xD280_0000 | (((val & 0xFFFF) as u32) << 5) | rd);
            for shift in 1..4u32 {
                let chunk = ((val >> (shift * 16)) & 0xFFFF) as u32;
                if chunk != 0 {
                    // movk rd, chunk, lsl #(shift*16)
                    self.emit(0xF280_0000 | (shift << 21) | (chunk << 5) | rd);
                }
            }
        }

        fn emit_load_local(&mut self, slot: usize) {
            let pos_off = (slot + 1) * 8;
            if pos_off <= 256 {
                let off = -(pos_off as i32);
                let imm9 = (off as u32) & 0x1FF;
                // ldur x0, [x29, #off]
                self.emit(0xF840_0000 | (imm9 << 12) | (29 << 5));
            } else {
                // mov x9, #pos_off ; sub x9, x29, x9 ; ldr x0, [x9]
                self.emit_mov_imm(9, pos_off as u64);
                self.emit(0xCB09_03A9);
                self.emit(0xF940_0120);
            }
        }

        fn emit_store_local(&mut self, slot: usize) {
            let pos_off = (slot + 1) * 8;
            if pos_off <= 256 {
                let off = -(pos_off as i32);
                let imm9 = (off as u32) & 0x1FF;
                // stur x0, [x29, #off]
                self.emit(0xF800_0000 | (imm9 << 12) | (29 << 5));
            } else {
                // mov x9, #pos_off ; sub x9, x29, x9 ; str x0, [x9]
                self.emit_mov_imm(9, pos_off as u64);
                self.emit(0xCB09_03A9);
                self.emit(0xF900_0120);
            }
        }

        fn emit_clamp_and_addr_x2(&mut self, base_slot: usize, len: usize) {
            // Clamps x0 into [0, len - 1] and computes &arr[x0] in x2.
            // cmp x0, #0 ; csel x0, xzr, x0, lt
            self.emit(0xF100_001F);
            self.emit(0x9A80_B3E0);
            // mov x1, #(len - 1) ; cmp x0, x1 ; csel x0, x1, x0, gt
            self.emit_mov_imm(1, len.saturating_sub(1) as u64);
            self.emit(0xEB01_001F);
            self.emit(0x9A80_C020);
            // mov x2, #((base_slot + 1) * 8) ; add x2, x2, x0, lsl #3 ; sub x2, x29, x2
            self.emit_mov_imm(2, ((base_slot + 1) * 8) as u64);
            self.emit(0x8B00_0C42);
            self.emit(0xCB02_03A2);
        }

        fn emit_bl_named(&mut self, target: &str, line: usize) {
            let idx = self.words.len();
            self.emit(0x9400_0000);
            self.call_patches.push(PatchCall {
                idx,
                target: target.to_string(),
                line,
            });
        }

        fn emit_b_placeholder(&mut self) -> usize {
            let idx = self.words.len();
            self.emit(0x1400_0000);
            idx
        }

        fn emit_cbz_x0_placeholder(&mut self) -> usize {
            let idx = self.words.len();
            self.emit(0xB400_0000); // cbz x0, rel19
            idx
        }

        fn emit_cbnz_x0_placeholder(&mut self) -> usize {
            let idx = self.words.len();
            self.emit(0xB500_0000); // cbnz x0, rel19
            idx
        }

        fn patch_b(&mut self, idx: usize, target: usize) -> CompileResult<()> {
            let delta = target as isize - idx as isize;
            if !(-33_554_432..=33_554_431).contains(&delta) {
                return Err(err(0, "aarch64 branch offset out of ±128 MiB range"));
            }
            let op = self.words[idx] & 0xFC00_0000;
            self.words[idx] = op | ((delta as u32) & 0x03FF_FFFF);
            Ok(())
        }

        fn patch_cbz(&mut self, idx: usize, target: usize) -> CompileResult<()> {
            let delta = target as isize - idx as isize;
            if !(-262_144..=262_143).contains(&delta) {
                return Err(err(0, "aarch64 cbz/cbnz offset out of ±1 MiB range"));
            }
            let op = self.words[idx] & 0xFF00_001F;
            self.words[idx] = op | (((delta as u32) & 0x0007_FFFF) << 5);
            Ok(())
        }

        fn emit_print_str(&mut self, s: &str) {
            if s.is_empty() {
                return;
            }
            let (off, len) = self.add_str(s);
            let idx = self.words.len();
            self.emit(0x1000_0001); // adr x1, #0 (patched later)
            self.str_patches.push(PatchStr { idx, rodata_off: off });
            self.emit_mov_imm(0, 1); // x0 = fd 1
            self.emit_mov_imm(2, len as u64); // x2 = len
            self.emit_mov_imm(8, 1); // x8 = SYS_WRITE
            self.emit(0xD400_0001); // svc #0
        }

        /// Emits `__aq_print_i64(x0 = value, x1 = newline: 0|1)`.
        fn emit_runtime_print_i64(&mut self) {
            self.print_i64_idx = self.words.len();
            // stp x29, x30, [sp, #-64]! ; mov x29, sp
            self.emit(0xA9BC_7BFD);
            self.emit(0x9100_03FD);
            // x9 = end = sp + 64 ; x10 = cur = x9 ; x11 = sign = 0
            self.emit(0x9101_03E9); // add x9, sp, #64
            self.emit(0xAA09_03EA); // mov x10, x9
            self.emit(0xD280_000B); // mov x11, #0
            // cbz x1, +3 (skip newline store)
            self.emit(0xB400_0061);
            self.emit(0xD280_014C); // mov x12, #10 ('\n')
            self.emit(0x381F_FD4C); // strb w12, [x10, #-1]! (pre-index: bits[11:10]=11)
            // cmp x0, #0 ; b.ge +3
            self.emit(0xF100_001F);
            self.emit(0x5400_006A);
            self.emit(0xD280_002B); // mov x11, #1
            self.emit(0xCB00_03E0); // neg x0, x0
            // mov x13, #10
            self.emit(0xD280_014D);
            let loop_top = self.words.len();
            // udiv x14, x0, x13
            self.emit(0x9ACD_080E);
            // msub x12, x14, x13, x0 (rem = x0 - q*10)
            self.emit(0x9B0D_81CC);
            // add x12, x12, #'0'
            self.emit(0x9100_C18C);
            // strb w12, [x10, #-1]! (pre-index: bits[11:10]=11)
            self.emit(0x381F_FD4C);
            // mov x0, x14
            self.emit(0xAA0E_03E0);
            // cbnz x0, loop_top
            let delta = (loop_top as isize - self.words.len() as isize) as i32;
            self.emit(0xB500_0000 | (((delta as u32) & 0x0007_FFFF) << 5));
            // cbz x11, +3
            self.emit(0xB400_006B);
            self.emit(0xD280_05AC); // mov x12, #'-' (45)
            self.emit(0x381F_FD4C); // strb w12, [x10, #-1]! (pre-index: bits[11:10]=11)
            // SYS_WRITE(1, x10, x9 - x10)
            self.emit(0xD280_0020); // mov x0, #1
            self.emit(0xAA0A_03E1); // mov x1, x10
            self.emit(0xCB0A_0122); // sub x2, x9, x10
            self.emit(0xD280_0028); // mov x8, #1
            self.emit(0xD400_0001); // svc #0
            // ldp x29, x30, [sp], #64 ; ret
            self.emit(0xA8C4_7BFD);
            self.emit(0xD65F_03C0);
        }

        fn emit_expr(
            &mut self,
            expr: &Expr,
            layout: &LocalLayout,
            scopes: &ScopeTracker,
        ) -> CompileResult<()> {
            match expr {
                Expr::Int(v) => self.emit_mov_imm(0, *v as u64),
                Expr::Var(name, line) => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined variable `{name}`")));
                    }
                    let slot = *layout
                        .scalars
                        .get(name)
                        .ok_or_else(|| err(*line, format!("`{name}` is an array; index it with `{name}[i]`")))?;
                    self.emit_load_local(slot);
                }
                Expr::Index { name, index, line } => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined array `{name}`")));
                    }
                    let &(base, len) = layout
                        .arrays
                        .get(name)
                        .ok_or_else(|| err(*line, format!("`{name}` is not an array")))?;
                    self.emit_expr(index, layout, scopes)?;
                    self.emit_clamp_and_addr_x2(base, len);
                    self.emit(0xF940_0040); // ldr x0, [x2]
                }
                Expr::Neg(inner) => {
                    self.emit_expr(inner, layout, scopes)?;
                    self.emit(0xCB00_03E0); // neg x0, x0
                }
                Expr::Not(inner) => {
                    self.emit_expr(inner, layout, scopes)?;
                    self.emit(0xF100_001F); // cmp x0, #0
                    self.emit(0x9A9F_17E0); // cset x0, eq (cond=0, invert=1)
                }
                Expr::BitNot(inner) => {
                    self.emit_expr(inner, layout, scopes)?;
                    self.emit(0xAA20_03E0); // mvn x0, x0 (orn x0, xzr, x0)
                }
                Expr::LogAnd { lhs, rhs } => {
                    self.emit_expr(lhs, layout, scopes)?;
                    let cbz = self.emit_cbz_x0_placeholder();
                    self.emit_expr(rhs, layout, scopes)?;
                    self.emit(0xF100_001F); // cmp x0, #0
                    self.emit(0x9A9F_07E0); // cset x0, ne (inv=eq=0)
                    let end = self.words.len();
                    self.patch_cbz(cbz, end)?;
                }
                Expr::LogOr { lhs, rhs } => {
                    self.emit_expr(lhs, layout, scopes)?;
                    let cbnz = self.emit_cbnz_x0_placeholder();
                    self.emit_expr(rhs, layout, scopes)?;
                    self.emit(0xF100_001F); // cmp x0, #0
                    self.emit(0x9A9F_07E0); // cset x0, ne
                    let jmp_end = self.emit_b_placeholder();
                    let set_true = self.words.len();
                    self.patch_cbz(cbnz, set_true)?;
                    self.emit(0xD280_0020); // mov x0, #1
                    let end = self.words.len();
                    self.patch_b(jmp_end, end)?;
                }
                Expr::Bin { op, lhs, rhs } => {
                    self.emit_expr(lhs, layout, scopes)?;
                    self.emit(0xF81F_0FE0); // str x0, [sp, #-16]!
                    self.emit_expr(rhs, layout, scopes)?;
                    self.emit(0xAA00_03E1); // mov x1, x0
                    self.emit(0xF841_07E0); // ldr x0, [sp], #16
                    match op {
                        BinOp::Add => self.emit(0x8B01_0000),
                        BinOp::Sub => self.emit(0xCB01_0000),
                        BinOp::Mul => self.emit(0x9B01_7C00),
                        BinOp::BitAnd => self.emit(0x8A01_0000), // and x0, x0, x1
                        BinOp::BitOr => self.emit(0xAA01_0000),  // orr x0, x0, x1
                        BinOp::BitXor => self.emit(0xCA01_0000), // eor x0, x0, x1
                        BinOp::Shl => self.emit(0x9AC1_2000),    // lslv x0, x0, x1
                        BinOp::Shr => self.emit(0x9AC1_2800),    // asrv x0, x0, x1
                        BinOp::Div => {
                            // cbz x1, +3 ; sdiv x0, x0, x1 ; b +2 ; mov x0, #0
                            self.emit(0xB400_0061);
                            self.emit(0x9AC1_0C00);
                            self.emit(0x1400_0002);
                            self.emit(0xD280_0000);
                        }
                        BinOp::Mod => {
                            // cbz x1, +4 ; sdiv x2, x0, x1 ; msub x0, x2, x1, x0 ; b +2 ; mov x0, #0
                            self.emit(0xB400_0081);
                            self.emit(0x9AC1_0C02);
                            self.emit(0x9B01_8040);
                            self.emit(0x1400_0002);
                            self.emit(0xD280_0000);
                        }
                        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                            self.emit(0xEB01_001F); // cmp x0, x1
                            let inv_cond: u32 = match op {
                                BinOp::Eq => 0x1, // ne
                                BinOp::Ne => 0x0, // eq
                                BinOp::Lt => 0xA, // ge
                                BinOp::Le => 0xC, // gt
                                BinOp::Gt => 0xD, // le
                                BinOp::Ge => 0xB, // lt
                                _ => unreachable!(),
                            };
                            self.emit(0x9A9F_07E0 | (inv_cond << 12)); // cset x0, cond
                        }
                    }
                }
                Expr::Call { name, args, line } => match name.as_str() {
                    "uptime" => {
                        if !args.is_empty() {
                            return Err(err(*line, "`uptime()` takes 0 arguments"));
                        }
                        self.emit_mov_imm(8, 7);
                        self.emit(0xD400_0001);
                    }
                    "getpid" => {
                        if !args.is_empty() {
                            return Err(err(*line, "`getpid()` takes 0 arguments"));
                        }
                        self.emit_mov_imm(8, 8);
                        self.emit(0xD400_0001);
                    }
                    "exit" => {
                        if args.len() != 1 {
                            return Err(err(*line, "`exit(code)` takes 1 argument"));
                        }
                        self.emit_expr(&args[0], layout, scopes)?;
                        self.emit_mov_imm(8, 0);
                        self.emit(0xD400_0001);
                    }
                    "accel_bench" => {
                        if !args.is_empty() {
                            return Err(err(*line, "`accel_bench()` takes 0 arguments"));
                        }
                        self.emit_mov_imm(0, 5);
                        self.emit_mov_imm(8, 20);
                        self.emit(0xD400_0001);
                    }
                    "accel_gemm" | "accel_gemm_i8" => {
                        if args.len() != 1 {
                            return Err(err(*line, format!("`{name}(dim)` takes 1 argument")));
                        }
                        let dtype: u64 = if name == "accel_gemm_i8" { 0 } else { 3 };
                        self.emit_expr(&args[0], layout, scopes)?;
                        self.emit(0xAA00_03E1); // mov x1, x0 (dim)
                        self.emit_mov_imm(0, 4); // cmd = 4
                        self.emit_mov_imm(2, dtype);
                        self.emit_mov_imm(8, 20); // SYS_ACCEL
                        self.emit(0xD400_0001);
                    }
                    _ => {
                        let expected = *self
                            .fn_arity
                            .get(name)
                            .ok_or_else(|| err(*line, format!("unknown function `{name}`")))?;
                        if args.len() != expected {
                            return Err(err(
                                *line,
                                format!("`{name}` expects {expected} arguments, got {}", args.len()),
                            ));
                        }
                        for arg in args.iter().rev() {
                            self.emit_expr(arg, layout, scopes)?;
                            self.emit(0xF81F_0FE0); // str x0, [sp, #-16]!
                        }
                        self.emit_bl_named(name, *line);
                        if !args.is_empty() {
                            let bytes = (args.len() * 16) as u32;
                            self.emit(0x9100_03FF | ((bytes & 0xFFF) << 10)); // add sp, sp, #bytes
                        }
                    }
                },
            }
            Ok(())
        }

        fn emit_stmt(
            &mut self,
            stmt: &Stmt,
            layout: &LocalLayout,
            scopes: &mut ScopeTracker,
            frame: u32,
        ) -> CompileResult<()> {
            match stmt {
                Stmt::Let { name, expr, line } => {
                    let slot = *layout
                        .scalars
                        .get(name)
                        .ok_or_else(|| err(*line, format!("cannot redeclare array `{name}` as scalar")))?;
                    self.emit_expr(expr, layout, scopes)?;
                    self.emit_store_local(slot);
                    scopes.declare(name);
                }
                Stmt::LetArray { name, elems, line } => {
                    let &(base, len) = layout
                        .arrays
                        .get(name)
                        .ok_or_else(|| err(*line, format!("cannot redeclare scalar `{name}` as array")))?;
                    for (k, elem) in elems.iter().take(len).enumerate() {
                        self.emit_expr(elem, layout, scopes)?;
                        self.emit_store_local(base + k);
                    }
                    scopes.declare(name);
                }
                Stmt::Assign { name, expr, line } => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined variable `{name}`")));
                    }
                    let slot = *layout
                        .scalars
                        .get(name)
                        .ok_or_else(|| err(*line, format!("cannot assign scalar to array `{name}`")))?;
                    self.emit_expr(expr, layout, scopes)?;
                    self.emit_store_local(slot);
                }
                Stmt::AssignIndex { name, index, expr, line } => {
                    if !scopes.is_declared(name) {
                        return Err(err(*line, format!("undefined array `{name}`")));
                    }
                    let &(base, len) = layout
                        .arrays
                        .get(name)
                        .ok_or_else(|| err(*line, format!("`{name}` is not an array")))?;
                    self.emit_expr(expr, layout, scopes)?;
                    self.emit(0xF81F_0FE0); // str x0, [sp, #-16]!
                    self.emit_expr(index, layout, scopes)?;
                    self.emit_clamp_and_addr_x2(base, len);
                    self.emit(0xF841_07E1); // ldr x1, [sp], #16
                    self.emit(0xF900_0041); // str x1, [x2]
                }
                Stmt::If {
                    cond,
                    then_b,
                    else_b,
                } => {
                    self.emit_expr(cond, layout, scopes)?;
                    let jz = self.emit_cbz_x0_placeholder();
                    scopes.push();
                    for s in then_b {
                        self.emit_stmt(s, layout, scopes, frame)?;
                    }
                    scopes.pop();
                    if else_b.is_empty() {
                        let end = self.words.len();
                        self.patch_cbz(jz, end)?;
                    } else {
                        let jmp_end = self.emit_b_placeholder();
                        let else_start = self.words.len();
                        self.patch_cbz(jz, else_start)?;
                        scopes.push();
                        for s in else_b {
                            self.emit_stmt(s, layout, scopes, frame)?;
                        }
                        scopes.pop();
                        let end = self.words.len();
                        self.patch_b(jmp_end, end)?;
                    }
                }
                Stmt::While { cond, body } => {
                    let top = self.words.len();
                    self.emit_expr(cond, layout, scopes)?;
                    let jz = self.emit_cbz_x0_placeholder();
                    self.loops.push(LoopTargets {
                        break_patches: Vec::new(),
                        continue_patches: Vec::new(),
                    });
                    scopes.push();
                    for s in body {
                        self.emit_stmt(s, layout, scopes, frame)?;
                    }
                    scopes.pop();
                    let back = self.emit_b_placeholder();
                    self.patch_b(back, top)?;
                    let end = self.words.len();
                    self.patch_cbz(jz, end)?;
                    if let Some(lt) = self.loops.pop() {
                        for idx in lt.continue_patches {
                            self.patch_b(idx, top)?;
                        }
                        for idx in lt.break_patches {
                            self.patch_b(idx, end)?;
                        }
                    }
                }
                Stmt::For { init, cond, step, body } => {
                    scopes.push();
                    if let Some(init_stmt) = init {
                        self.emit_stmt(init_stmt, layout, scopes, frame)?;
                    }
                    let cond_top = self.words.len();
                    let jz_opt = if let Some(c) = cond {
                        self.emit_expr(c, layout, scopes)?;
                        Some(self.emit_cbz_x0_placeholder())
                    } else {
                        None
                    };
                    self.loops.push(LoopTargets {
                        break_patches: Vec::new(),
                        continue_patches: Vec::new(),
                    });
                    scopes.push();
                    for s in body {
                        self.emit_stmt(s, layout, scopes, frame)?;
                    }
                    scopes.pop();
                    let step_pos = self.words.len();
                    if let Some(step_stmt) = step {
                        self.emit_stmt(step_stmt, layout, scopes, frame)?;
                    }
                    let back = self.emit_b_placeholder();
                    self.patch_b(back, cond_top)?;
                    let end = self.words.len();
                    if let Some(jz) = jz_opt {
                        self.patch_cbz(jz, end)?;
                    }
                    if let Some(lt) = self.loops.pop() {
                        for idx in lt.continue_patches {
                            self.patch_b(idx, step_pos)?;
                        }
                        for idx in lt.break_patches {
                            self.patch_b(idx, end)?;
                        }
                    }
                    scopes.pop();
                }
                Stmt::Break(line) => {
                    let idx = self.emit_b_placeholder();
                    let lt = self
                        .loops
                        .last_mut()
                        .ok_or_else(|| err(*line, "`break` used outside of a loop"))?;
                    lt.break_patches.push(idx);
                }
                Stmt::Continue(line) => {
                    let idx = self.emit_b_placeholder();
                    let lt = self
                        .loops
                        .last_mut()
                        .ok_or_else(|| err(*line, "`continue` used outside of a loop"))?;
                    lt.continue_patches.push(idx);
                }
                Stmt::Return(expr) => {
                    if let Some(e) = expr {
                        self.emit_expr(e, layout, scopes)?;
                    } else {
                        self.emit(0xD280_0000); // mov x0, #0
                    }
                    self.emit_epilogue(frame);
                }
                Stmt::PrintStr { text, newline } => {
                    if *newline {
                        let mut full = text.clone();
                        full.push('\n');
                        self.emit_print_str(&full);
                    } else {
                        self.emit_print_str(text);
                    }
                }
                Stmt::PrintInt { expr, newline } => {
                    self.emit_expr(expr, layout, scopes)?;
                    self.emit_mov_imm(1, if *newline { 1 } else { 0 });
                    let idx = self.words.len();
                    self.emit(0x9400_0000);
                    self.patch_b(idx, self.print_i64_idx)?;
                }
                Stmt::Expr(e) => self.emit_expr(e, layout, scopes)?,
            }
            Ok(())
        }

        fn emit_epilogue(&mut self, frame: u32) {
            if frame > 0 {
                if frame <= 4095 {
                    self.emit(0x9100_03FF | ((frame & 0xFFF) << 10)); // add sp, sp, #frame
                } else {
                    self.emit_mov_imm(9, frame as u64);
                    self.emit(0x8B29_63FF); // add sp, sp, x9 (extended reg)
                }
            }
            self.emit(0xA8C1_7BFD); // ldp x29, x30, [sp], #16
            self.emit(0xD65F_03C0); // ret
        }
    }

    pub fn emit(prog: &Program) -> CompileResult<(Vec<u8>, usize, usize)> {
        let mut e = Emit::new();
        for f in &prog.functions {
            if e.fn_arity.insert(f.name.clone(), f.params.len()).is_some() {
                return Err(err(f.line, format!("duplicate function `{}`", f.name)));
            }
        }
        // Entry `_start`: bl main ; mov x8, #0 ; svc #0
        e.emit_bl_named("main", 1);
        e.emit_mov_imm(8, 0);
        e.emit(0xD400_0001);

        e.emit_runtime_print_i64();

        for f in &prog.functions {
            let idx = e.words.len();
            e.fn_words.insert(f.name.clone(), idx);
            let layout = collect_locals(&f.params, &f.body);
            let frame = (((layout.total_slots * 8) + 15) & !15) as u32;
            // stp x29, x30, [sp, #-16]! ; mov x29, sp ; sub sp, sp, #frame
            e.emit(0xA9BF_7BFD);
            e.emit(0x9100_03FD);
            if frame > 0 {
                if frame <= 4095 {
                    e.emit(0xD100_03FF | ((frame & 0xFFF) << 10));
                } else {
                    e.emit_mov_imm(9, frame as u64);
                    e.emit(0xCB29_63FF); // sub sp, sp, x9
                }
            }
            // Arguments sit at [x29 + 16 + i*16]
            for (i, p) in f.params.iter().enumerate() {
                let slot = layout.scalars[p];
                let off = (16 + i * 16) as u32;
                let imm12 = (off / 8) & 0xFFF;
                // ldr x0, [x29, #off]
                e.emit(0xF940_0000 | (imm12 << 10) | (29 << 5));
                e.emit_store_local(slot);
            }
            let mut scopes = ScopeTracker::new(&f.params);
            for s in &f.body {
                e.emit_stmt(s, &layout, &mut scopes, frame)?;
            }
            e.emit(0xD280_0000); // mov x0, #0
            e.emit_epilogue(frame);
        }

        let calls = core::mem::take(&mut e.call_patches);
        for p in calls {
            let target = *e
                .fn_words
                .get(&p.target)
                .ok_or_else(|| err(p.line, format!("unknown function `{}`", p.target)))?;
            e.patch_b(p.idx, target)?;
        }

        let code_len = e.words.len() * 4;
        let rodata_len = e.rodata.len();

        let strs = core::mem::take(&mut e.str_patches);
        for p in strs {
            let pc = p.idx * 4;
            let target = code_len + p.rodata_off;
            let delta = target as isize - pc as isize;
            if !(-1_048_576..=1_048_575).contains(&delta) {
                return Err(err(0, "aarch64 adr string offset out of ±1 MiB range"));
            }
            let immlo = (delta as u32) & 0x3;
            let immhi = ((delta as u32) >> 2) & 0x7_FFFF;
            e.words[p.idx] = 0x1000_0001 | (immlo << 29) | (immhi << 5);
        }

        let mut code = Vec::with_capacity(code_len);
        for w in &e.words {
            code.extend_from_slice(&w.to_le_bytes());
        }
        let elf = build_elf64(0xB7, &code, &e.rodata, 0);
        Ok((elf, code_len, rodata_len))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aqc_regression_aarch64_preindex_strb_and_utf8_escape() {
        // 1. Backslash-escaped non-ASCII UTF-8 character in string must compile without panicking
        let art_x86 = compile("utf8_esc", "fn main() { println(\"\\é\\ş\"); }", TargetArch::X86_64)
            .expect("UTF-8 escape must not panic lexer");
        assert!(art_x86.elf.starts_with(b"\x7FELF"));

        // 2. AArch64 print_i64 must emit pre-index strb (0x381F_FD4C), NEVER post-index (0x381F_F54C)
        let art_arm = compile("int_arm", "fn main() { println(42); }", TargetArch::Aarch64)
            .expect("AArch64 compile");
        let code_slice = &art_arm.elf[120..120 + art_arm.code_bytes];
        let words: Vec<u32> = code_slice
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert!(!words.contains(&0x381F_F54C), "post-index strb must not appear");
        assert_eq!(words.iter().filter(|&&w| w == 0x381F_FD4C).count(), 3);
    }

    fn compile_both(name: &str, src: &str) -> (CompiledArtifact, CompiledArtifact) {
        let x86 = compile(name, src, TargetArch::X86_64).expect("x86_64 compile");
        let arm = compile(name, src, TargetArch::Aarch64).expect("aarch64 compile");
        assert_eq!(&x86.elf[0..4], b"\x7FELF");
        assert_eq!(u16::from_le_bytes([x86.elf[18], x86.elf[19]]), 0x3E);
        assert_eq!(&arm.elf[0..4], b"\x7FELF");
        assert_eq!(u16::from_le_bytes([arm.elf[18], arm.elf[19]]), 0xB7);
        assert_eq!(&x86.aqp[0..4], b"AQP\x01");
        assert_eq!(&arm.aqp[0..4], b"AQP\x01");
        (x86, arm)
    }

    #[test]
    fn aqc_rejects_use_before_declaration_and_out_of_scope_locals() {
        for arch in [TargetArch::X86_64, TargetArch::Aarch64] {
            assert!(compile("ubd", "fn main() { println(x); let x = 1; }", arch).is_err());
            assert!(compile("selfref", "fn main() { let x = x + 1; }", arch).is_err());
            assert!(compile("ifscope", "fn main() { if 1 { let y = 9; } println(y); }", arch).is_err());
            assert!(compile("forscope", "fn main() { for (let i = 0; i < 3; i += 1) { println(i); } println(i); }", arch).is_err());
        }
    }

    #[test]
    fn aqc_rejects_duplicate_params_main_params_and_bare_break_continue() {
        for arch in [TargetArch::X86_64, TargetArch::Aarch64] {
            assert!(compile("dup_p", "fn f(a, a) { return a; } fn main() { return f(1, 2); }", arch).is_err());
            assert!(compile("main_p", "fn main(argc) { return argc; }", arch).is_err());
            assert!(compile("brk", "fn main() { break; }", arch).is_err());
            assert!(compile("cont", "fn main() { continue; }", arch).is_err());
            assert!(compile("unterm_cmt", "/* unterminated fn main() {}", arch).is_err());
            assert!(compile("empty_hex", "fn main() { let x = 0x; }", arch).is_err());
        }
    }

    #[test]
    fn aqc_supports_full_u64_hex_literals_and_block_comments() {
        let src = r#"
            /* multi-line
               block comment */
            fn main() {
                let mask = 0xFFFF_FFFF_FFFF_FFFF;
                let hi = 0x8000_0000_0000_0000;
                return (mask & hi) == hi;
            }
        "#;
        compile_both("hex_and_cmt", src);
    }

    #[test]
    fn aqc_emits_i64_min_div_overflow_guard_on_x86_64() {
        let (x86, _) = compile_both(
            "div_guard",
            "fn main() { let a = 0x8000_0000_0000_0000; let b = -1; println(a / b); println(a % b); }",
        );
        // x86_64 must include `cmp rcx, -1` (`48 83 F9 FF`) guarding `idiv` against `#DE` trap!
        assert!(
            x86.elf.windows(4).any(|w| w == [0x48, 0x83, 0xF9, 0xFF]),
            "x86_64 div/mod must guard against i64::MIN / -1"
        );
    }

    #[test]
    fn aqc_compiles_bitwise_and_shift_operators_both_arches() {
        let src = r#"
            fn mix(a, b) {
                let x = (a & b) | (a ^ b);
                let y = (~x) ^ (a << 3) ^ (b >> 1);
                return y;
            }
            fn main() {
                println(mix(0x55AA, 0x0F0F));
            }
        "#;
        let (x86, arm) = compile_both("bitwise", src);
        // Verify x86_64 `not rax` (48 F7 D0), `shl rax, cl` (48 D3 E0), `sar rax, cl` (48 D3 F8)
        assert!(x86.elf.windows(3).any(|w| w == [0x48, 0xF7, 0xD0]));
        assert!(x86.elf.windows(3).any(|w| w == [0x48, 0xD3, 0xE0]));
        assert!(x86.elf.windows(3).any(|w| w == [0x48, 0xD3, 0xF8]));
        // Verify AArch64 `mvn` (0xAA20_03E0), `lslv` (0x9AC1_2000), `asrv` (0x9AC1_2800)
        let words: Vec<u32> = arm.elf[120..120 + arm.code_bytes]
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        assert!(words.contains(&0xAA20_03E0));
        assert!(words.contains(&0x9AC1_2000));
        assert!(words.contains(&0x9AC1_2800));
    }

    #[test]
    fn aqc_compiles_short_circuit_logical_ops_both_arches() {
        let src = r#"
            fn check(a, b) {
                if (a > 0 && b > 0) || (a == 42) {
                    return 1;
                }
                return 0;
            }
            fn main() {
                return check(42, 0) && check(1, 2);
            }
        "#;
        compile_both("logic", src);
    }

    #[test]
    fn aqc_compiles_for_loops_compound_assign_break_and_continue_both_arches() {
        let src = r#"
            fn main() {
                let sum = 0;
                for (let i = 0; i < 20; i += 1) {
                    if i % 2 == 0 {
                        continue;
                    }
                    if i > 15 {
                        break;
                    }
                    sum += i;
                }
                sum -= 1;
                sum *= 2;
                sum /= 2;
                for let j = 3; j > 0; j -= 1 {
                    sum += j;
                }
                println(sum);
            }
        "#;
        compile_both("for_ctrl", src);
    }

    #[test]
    fn aqc_compiles_stack_arrays_read_write_and_large_aarch64_frames() {
        let src = r#"
            fn main() {
                let nums = [10, 20, 30, 40, 50, 60, 70, 80];
                let big = [
                    1, 2, 3, 4, 5, 6, 7, 8, 9, 10,
                    11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                    21, 22, 23, 24, 25, 26, 27, 28, 29, 30,
                    31, 32, 33, 34, 35, 36
                ];
                nums[2] = nums[0] + nums[1];
                let acc = 0;
                for (let i = 0; i < 8; i += 1) {
                    acc += nums[i];
                }
                acc += big[35];
                println(acc);
            }
        "#;
        // 44+ stack slots exceeds AArch64's old 31-slot ldur/stur limit and verifies extended indexing!
        compile_both("arrays", src);
    }

    #[test]
    fn aqc_rejects_array_scalar_misuse() {
        for arch in [TargetArch::X86_64, TargetArch::Aarch64] {
            assert!(compile("arr_as_scalar", "fn main() { let a = [1, 2]; println(a); }", arch).is_err());
            assert!(compile("scalar_as_arr", "fn main() { let x = 5; println(x[0]); }", arch).is_err());
            assert!(compile("empty_arr", "fn main() { let a = []; }", arch).is_err());
        }
    }

    #[test]
    fn aqc_metadata_annotations_and_package_manifest() {
        let src = "// @name DemoApp\n// @version 1.2.3\n// @author ammqr2011\n// @desc Fast native test\nfn main() { return 0; }\n";
        let (x86, arm) = compile_both("fallback", src);
        assert_eq!(x86.meta.name, "demoapp");
        assert_eq!(x86.meta.version, "1.2.3");
        assert_eq!(x86.meta.author, "ammqr2011");
        assert_eq!(arm.meta.arch, TargetArch::Aarch64);
        assert!(x86.meta.to_manifest().contains("arch=x86_64"));
        assert!(arm.meta.to_manifest().contains("arch=arm64"));
    }
}
