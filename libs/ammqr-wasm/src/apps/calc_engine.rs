// SPDX-License-Identifier: GPL-3.0-only

//! Pure calculator mathematics — **no GUI, no framebuffer, no host access**.
//!
//! * Expression engine: tokenizer + recursive-descent parser producing an AST with
//!   correct precedence (`^` right-associative and tighter than unary minus), parentheses,
//!   implicit multiplication, postfix `!` / `%`, constants (`pi`, `e`), trig with
//!   Rad/Deg, logs, roots, numeric derivative `diff(f, a)` and integral `integ(f, a, b)`.
//! * Decimal-safe formatting (12 significant digits so `0.1 + 0.2` shows `0.3`) and
//!   thousands grouping for English (`1,234.5`) and Turkish (`1.234,5`).
//! * Programmer engine: integer expression evaluator on QWORD / DWORD / BYTE words with
//!   bitwise operators and live HEX / DEC / OCT / BIN rendering.
//! * Unit converters (length, data, temperature, time) and graph-view helpers.

use std::fmt;

// ───────────────────────────── errors ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalcError {
    Empty,
    DivZero,
    Syntax,
    UnclosedParen,
    Domain,
    Overflow,
    BadArgs,
    UnknownName(String),
}

impl CalcError {
    /// Localized user-facing message (`tr == true` → Turkish).
    pub fn message(&self, tr: bool) -> String {
        match (self, tr) {
            (Self::Empty, false) => "Enter an expression".into(),
            (Self::Empty, true) => "Bir ifade girin".into(),
            (Self::DivZero, false) => "Cannot divide by zero".into(),
            (Self::DivZero, true) => "Sıfıra bölünemez".into(),
            (Self::Syntax, false) => "Invalid expression".into(),
            (Self::Syntax, true) => "Geçersiz ifade".into(),
            (Self::UnclosedParen, false) => "Missing closing parenthesis".into(),
            (Self::UnclosedParen, true) => "Kapanmayan parantez".into(),
            (Self::Domain, false) => "Invalid input".into(),
            (Self::Domain, true) => "Geçersiz giriş".into(),
            (Self::Overflow, false) => "Result too large".into(),
            (Self::Overflow, true) => "Sonuç çok büyük".into(),
            (Self::BadArgs, false) => "Wrong number of arguments".into(),
            (Self::BadArgs, true) => "Hatalı bağımsız değişken sayısı".into(),
            (Self::UnknownName(n), false) => format!("Unknown name “{n}”"),
            (Self::UnknownName(n), true) => format!("Bilinmeyen ad “{n}”"),
        }
    }
}

impl fmt::Display for CalcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(false))
    }
}

// ───────────────────────────── angle mode ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AngleMode {
    Rad,
    Deg,
}

fn sin_a(x: f64, a: AngleMode) -> f64 {
    match a {
        AngleMode::Rad => x.sin(),
        AngleMode::Deg => {
            let r = x.rem_euclid(360.0);
            if r == 0.0 || r == 180.0 {
                0.0
            } else if r == 90.0 {
                1.0
            } else if r == 270.0 {
                -1.0
            } else {
                r.to_radians().sin()
            }
        }
    }
}

fn cos_a(x: f64, a: AngleMode) -> f64 {
    match a {
        AngleMode::Rad => x.cos(),
        AngleMode::Deg => {
            let r = x.rem_euclid(360.0);
            if r == 90.0 || r == 270.0 {
                0.0
            } else if r == 0.0 {
                1.0
            } else if r == 180.0 {
                -1.0
            } else {
                r.to_radians().cos()
            }
        }
    }
}

fn tan_a(x: f64, a: AngleMode) -> Result<f64, CalcError> {
    match a {
        AngleMode::Rad => {
            if x.cos().abs() < 1e-15 {
                return Err(CalcError::Domain);
            }
            Ok(x.tan())
        }
        AngleMode::Deg => {
            let r = x.rem_euclid(180.0);
            if r == 90.0 {
                return Err(CalcError::Domain);
            }
            if r == 0.0 {
                return Ok(0.0);
            }
            Ok(r.to_radians().tan())
        }
    }
}

fn to_angle_out(rad: f64, a: AngleMode) -> f64 {
    match a {
        AngleMode::Rad => rad,
        AngleMode::Deg => rad.to_degrees(),
    }
}

// ───────────────────────────── tokens ─────────────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Plus,
    Minus,
    Star,
    Slash,
    Caret,
    Percent,
    Bang,
    LParen,
    RParen,
    Comma,
    Root, // `√` prefix
    Cbrt, // `∛` prefix
    Deg,  // `°` postfix
}

impl Tok {
    /// Does this token start a primary operand (used for implicit multiplication)?
    fn starts_primary(&self) -> bool {
        matches!(self, Tok::Num(_) | Tok::Name(_) | Tok::LParen | Tok::Root | Tok::Cbrt)
    }
}

fn tokenize(src: &str) -> Result<Vec<Tok>, CalcError> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '\u{a0}' | '\u{202f}' => i += 1,
            '+' => {
                out.push(Tok::Plus);
                i += 1;
            }
            '-' | '−' | '–' => {
                out.push(Tok::Minus);
                i += 1;
            }
            '*' | '×' | '·' | '⋅' => {
                out.push(Tok::Star);
                i += 1;
            }
            '/' | '÷' => {
                out.push(Tok::Slash);
                i += 1;
            }
            '^' => {
                out.push(Tok::Caret);
                i += 1;
            }
            '%' => {
                out.push(Tok::Percent);
                i += 1;
            }
            '!' => {
                out.push(Tok::Bang);
                i += 1;
            }
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            ',' | ';' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '√' => {
                out.push(Tok::Root);
                i += 1;
            }
            '∛' => {
                out.push(Tok::Cbrt);
                i += 1;
            }
            'π' => {
                out.push(Tok::Name("pi".into()));
                i += 1;
            }
            '²' => {
                out.push(Tok::Caret);
                out.push(Tok::Num(2.0));
                i += 1;
            }
            '³' => {
                out.push(Tok::Caret);
                out.push(Tok::Num(3.0));
                i += 1;
            }
            '°' => {
                out.push(Tok::Deg);
                i += 1;
            }
            '0'..='9' | '.' => {
                let start = i;
                let mut seen_dot = false;
                while i < chars.len() {
                    let d = chars[i];
                    if d.is_ascii_digit() {
                        i += 1;
                    } else if d == '.' && !seen_dot {
                        seen_dot = true;
                        i += 1;
                    } else {
                        break;
                    }
                }
                // Scientific exponent: `e` followed by digit or sign+digit.
                if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                    let mut j = i + 1;
                    if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                        j += 1;
                    }
                    if j < chars.len() && chars[j].is_ascii_digit() {
                        while j < chars.len() && chars[j].is_ascii_digit() {
                            j += 1;
                        }
                        i = j;
                    }
                }
                let s: String = chars[start..i].iter().collect();
                if s == "." {
                    return Err(CalcError::Syntax);
                }
                let v: f64 = s.parse().map_err(|_| CalcError::Syntax)?;
                out.push(Tok::Num(v));
            }
            _ if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect::<String>().to_lowercase();
                out.push(Tok::Name(s));
            }
            _ => return Err(CalcError::Syntax),
        }
    }
    Ok(out)
}

// ───────────────────────────── AST ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Func {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Sinh,
    Cosh,
    Tanh,
    Ln,
    Log10,
    Log2,
    Sqrt,
    Cbrt,
    Abs,
    Exp,
    Floor,
    Ceil,
    Round,
    Sign,
    Fact,
    Min,
    Max,
    Pow,
    Diff,
    Integ,
}

impl Func {
    fn from_name(n: &str) -> Option<Self> {
        Some(match n {
            "sin" => Self::Sin,
            "cos" => Self::Cos,
            "tan" => Self::Tan,
            "asin" | "arcsin" => Self::Asin,
            "acos" | "arccos" => Self::Acos,
            "atan" | "arctan" => Self::Atan,
            "sinh" => Self::Sinh,
            "cosh" => Self::Cosh,
            "tanh" => Self::Tanh,
            "ln" => Self::Ln,
            "log" | "log10" => Self::Log10,
            "log2" => Self::Log2,
            "sqrt" => Self::Sqrt,
            "cbrt" => Self::Cbrt,
            "abs" => Self::Abs,
            "exp" => Self::Exp,
            "floor" => Self::Floor,
            "ceil" => Self::Ceil,
            "round" => Self::Round,
            "sign" => Self::Sign,
            "fact" => Self::Fact,
            "min" => Self::Min,
            "max" => Self::Max,
            "pow" => Self::Pow,
            "diff" | "d" => Self::Diff,
            "integ" | "int" => Self::Integ,
            _ => return None,
        })
    }

    fn arity_ok(self, n: usize) -> bool {
        match self {
            Self::Min | Self::Max => n >= 2,
            Self::Pow | Self::Diff => n == 2,
            Self::Integ => n == 3,
            _ => n == 1,
        }
    }
}

#[derive(Clone, Debug)]
enum Node {
    Num(f64),
    Var,
    Neg(Box<Node>),
    Pct(Box<Node>),
    Fact(Box<Node>),
    Deg(Box<Node>),
    Bin(BinOp, Box<Node>, Box<Node>),
    Call(Func, Vec<Node>),
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn peek_at(&self, off: usize) -> Option<&Tok> {
        self.toks.get(self.pos + off)
    }
    fn bump(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_expr(&mut self) -> Result<Node, CalcError> {
        let mut lhs = self.parse_term()?;
        while let Some(t) = self.peek() {
            let op = match t {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_term()?;
            lhs = Node::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<Node, CalcError> {
        let mut lhs = self.parse_unary()?;
        loop {
            let (op, explicit) = match self.peek() {
                Some(Tok::Star) => (BinOp::Mul, true),
                Some(Tok::Slash) => (BinOp::Div, true),
                Some(Tok::Percent) => {
                    // `a % b` is modulo when an operand follows; otherwise postfix percent
                    // (already consumed in `parse_postfix`).
                    if self.peek_at(1).is_some_and(Tok::starts_primary) {
                        (BinOp::Mod, true)
                    } else {
                        break;
                    }
                }
                Some(Tok::Name(n)) if n == "mod" => (BinOp::Mod, true),
                Some(t) if t.starts_primary() => {
                    // implicit multiplication; two adjacent literals are a typo, not a product
                    if matches!(t, Tok::Num(_)) && matches!(self.toks.get(self.pos.wrapping_sub(1)), Some(Tok::Num(_))) {
                        return Err(CalcError::Syntax);
                    }
                    (BinOp::Mul, false)
                }
                _ => break,
            };
            if explicit {
                self.pos += 1;
            }
            let rhs = self.parse_unary()?;
            lhs = Node::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Node, CalcError> {
        match self.peek() {
            Some(Tok::Minus) => {
                self.pos += 1;
                Ok(Node::Neg(Box::new(self.parse_unary()?)))
            }
            Some(Tok::Plus) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Result<Node, CalcError> {
        let base = self.parse_postfix()?;
        if matches!(self.peek(), Some(Tok::Caret)) {
            self.pos += 1;
            let exp = self.parse_unary()?; // right-associative, allows 2^-3
            return Ok(Node::Bin(BinOp::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn parse_postfix(&mut self) -> Result<Node, CalcError> {
        let mut node = self.parse_primary()?;
        loop {
            match self.peek() {
                Some(Tok::Bang) => {
                    self.pos += 1;
                    node = Node::Fact(Box::new(node));
                }
                Some(Tok::Deg) => {
                    self.pos += 1;
                    node = Node::Deg(Box::new(node));
                }
                Some(Tok::Percent) if !self.peek_at(1).is_some_and(Tok::starts_primary) => {
                    self.pos += 1;
                    node = Node::Pct(Box::new(node));
                }
                _ => break,
            }
        }
        Ok(node)
    }

    fn parse_primary(&mut self) -> Result<Node, CalcError> {
        match self.bump() {
            Some(Tok::Num(v)) => Ok(Node::Num(v)),
            Some(Tok::LParen) => {
                let e = self.parse_expr()?;
                match self.bump() {
                    Some(Tok::RParen) => Ok(e),
                    _ => Err(CalcError::UnclosedParen),
                }
            }
            Some(Tok::Root) => Ok(Node::Call(Func::Sqrt, vec![self.parse_root_operand()?])),
            Some(Tok::Cbrt) => Ok(Node::Call(Func::Cbrt, vec![self.parse_root_operand()?])),
            Some(Tok::Name(n)) => {
                match n.as_str() {
                    "pi" => return Ok(Node::Num(std::f64::consts::PI)),
                    "e" => return Ok(Node::Num(std::f64::consts::E)),
                    "tau" => return Ok(Node::Num(std::f64::consts::TAU)),
                    "x" => return Ok(Node::Var),
                    _ => {}
                }
                let Some(func) = Func::from_name(&n) else {
                    return Err(CalcError::UnknownName(n));
                };
                if matches!(self.peek(), Some(Tok::LParen)) {
                    self.pos += 1;
                    let mut args = Vec::new();
                    if !matches!(self.peek(), Some(Tok::RParen)) {
                        loop {
                            args.push(self.parse_expr()?);
                            match self.bump() {
                                Some(Tok::Comma) => continue,
                                Some(Tok::RParen) => break,
                                _ => return Err(CalcError::UnclosedParen),
                            }
                        }
                    } else {
                        self.pos += 1;
                    }
                    if !func.arity_ok(args.len()) {
                        return Err(CalcError::BadArgs);
                    }
                    Ok(Node::Call(func, args))
                } else if func.arity_ok(1) {
                    // `sin 30` style: single operand without parentheses
                    Ok(Node::Call(func, vec![self.parse_root_operand()?]))
                } else {
                    Err(CalcError::BadArgs)
                }
            }
            Some(_) | None => Err(CalcError::Syntax),
        }
    }

    /// Operand of a prefix operator that is written without parentheses (`√9`, `sin 30`).
    fn parse_root_operand(&mut self) -> Result<Node, CalcError> {
        if matches!(self.peek(), Some(Tok::Minus)) {
            self.pos += 1;
            return Ok(Node::Neg(Box::new(self.parse_root_operand()?)));
        }
        self.parse_postfix_no_pct()
    }

    fn parse_postfix_no_pct(&mut self) -> Result<Node, CalcError> {
        let mut node = self.parse_primary()?;
        loop {
            match self.peek() {
                Some(Tok::Bang) => {
                    self.pos += 1;
                    node = Node::Fact(Box::new(node));
                }
                Some(Tok::Deg) => {
                    self.pos += 1;
                    node = Node::Deg(Box::new(node));
                }
                _ => break,
            }
        }
        Ok(node)
    }
}

// ───────────────────────────── evaluation ─────────────────────────────

fn factorial(n: f64) -> Result<f64, CalcError> {
    if n < 0.0 || n.fract() != 0.0 {
        return Err(CalcError::Domain);
    }
    if n > 170.0 {
        return Err(CalcError::Overflow);
    }
    let mut acc = 1.0f64;
    let mut k = 2.0f64;
    while k <= n {
        acc *= k;
        k += 1.0;
    }
    Ok(acc)
}

fn check_finite(v: f64) -> Result<f64, CalcError> {
    if v.is_nan() {
        Err(CalcError::Domain)
    } else if v.is_infinite() {
        Err(CalcError::Overflow)
    } else {
        Ok(v)
    }
}

fn pow_checked(a: f64, b: f64) -> Result<f64, CalcError> {
    if a == 0.0 && b < 0.0 {
        return Err(CalcError::DivZero);
    }
    if a < 0.0 && b.fract() != 0.0 {
        return Err(CalcError::Domain);
    }
    check_finite(a.powf(b))
}

struct Env {
    x: Option<f64>,
    angle: AngleMode,
}

fn eval_node(n: &Node, env: &Env) -> Result<f64, CalcError> {
    match n {
        Node::Num(v) => Ok(*v),
        Node::Var => env.x.ok_or_else(|| CalcError::UnknownName("x".into())),
        Node::Neg(a) => Ok(-eval_node(a, env)?),
        Node::Pct(a) => Ok(eval_node(a, env)? / 100.0),
        Node::Fact(a) => factorial(eval_node(a, env)?),
        Node::Deg(a) => {
            let v = eval_node(a, env)?;
            Ok(match env.angle {
                AngleMode::Rad => v.to_radians(),
                AngleMode::Deg => v,
            })
        }
        Node::Bin(op, a, b) => {
            let l = eval_node(a, env)?;
            let r = eval_node(b, env)?;
            match op {
                BinOp::Add => check_finite(l + r),
                BinOp::Sub => check_finite(l - r),
                BinOp::Mul => check_finite(l * r),
                BinOp::Div => {
                    if r == 0.0 {
                        Err(CalcError::DivZero)
                    } else {
                        check_finite(l / r)
                    }
                }
                BinOp::Mod => {
                    if r == 0.0 {
                        Err(CalcError::DivZero)
                    } else {
                        check_finite(l % r)
                    }
                }
                BinOp::Pow => pow_checked(l, r),
            }
        }
        Node::Call(f, args) => eval_call(*f, args, env),
    }
}

fn eval_call(f: Func, args: &[Node], env: &Env) -> Result<f64, CalcError> {
    match f {
        Func::Diff => {
            let at = eval_node(&args[1], env)?;
            derivative_of(&args[0], at, env.angle)
        }
        Func::Integ => {
            let a = eval_node(&args[1], env)?;
            let b = eval_node(&args[2], env)?;
            integral_of(&args[0], a, b, env.angle)
        }
        Func::Min | Func::Max => {
            let mut best = eval_node(&args[0], env)?;
            for a in &args[1..] {
                let v = eval_node(a, env)?;
                best = if f == Func::Min { best.min(v) } else { best.max(v) };
            }
            Ok(best)
        }
        Func::Pow => pow_checked(eval_node(&args[0], env)?, eval_node(&args[1], env)?),
        _ => {
            let x = eval_node(&args[0], env)?;
            let a = env.angle;
            match f {
                Func::Sin => Ok(sin_a(x, a)),
                Func::Cos => Ok(cos_a(x, a)),
                Func::Tan => tan_a(x, a),
                Func::Asin => {
                    if !(-1.0..=1.0).contains(&x) {
                        return Err(CalcError::Domain);
                    }
                    Ok(to_angle_out(x.asin(), a))
                }
                Func::Acos => {
                    if !(-1.0..=1.0).contains(&x) {
                        return Err(CalcError::Domain);
                    }
                    Ok(to_angle_out(x.acos(), a))
                }
                Func::Atan => Ok(to_angle_out(x.atan(), a)),
                Func::Sinh => check_finite(x.sinh()),
                Func::Cosh => check_finite(x.cosh()),
                Func::Tanh => Ok(x.tanh()),
                Func::Ln => {
                    if x <= 0.0 {
                        Err(CalcError::Domain)
                    } else {
                        Ok(x.ln())
                    }
                }
                Func::Log10 => {
                    if x <= 0.0 {
                        Err(CalcError::Domain)
                    } else {
                        Ok(x.log10())
                    }
                }
                Func::Log2 => {
                    if x <= 0.0 {
                        Err(CalcError::Domain)
                    } else {
                        Ok(x.log2())
                    }
                }
                Func::Sqrt => {
                    if x < 0.0 {
                        Err(CalcError::Domain)
                    } else {
                        Ok(x.sqrt())
                    }
                }
                Func::Cbrt => Ok(x.cbrt()),
                Func::Abs => Ok(x.abs()),
                Func::Exp => check_finite(x.exp()),
                Func::Floor => Ok(x.floor()),
                Func::Ceil => Ok(x.ceil()),
                Func::Round => Ok(x.round()),
                Func::Sign => Ok(if x == 0.0 { 0.0 } else { x.signum() }),
                Func::Fact => factorial(x),
                _ => Err(CalcError::Syntax),
            }
        }
    }
}

fn eval_at(f: &Node, x: f64, angle: AngleMode) -> Result<f64, CalcError> {
    eval_node(f, &Env { x: Some(x), angle })
}

/// Numeric derivative: central difference with one Richardson extrapolation step.
fn derivative_of(f: &Node, at: f64, angle: AngleMode) -> Result<f64, CalcError> {
    let h = 1e-3 * (1.0 + at.abs());
    let d = |h: f64| -> Result<f64, CalcError> {
        Ok((eval_at(f, at + h, angle)? - eval_at(f, at - h, angle)?) / (2.0 * h))
    };
    let d1 = d(h)?;
    let d2 = d(h / 2.0)?;
    check_finite((4.0 * d2 - d1) / 3.0)
}

/// Numeric integral: Romberg integration (exact for low-order polynomials, ~1e-12 for smooth `f`).
fn integral_of(f: &Node, a: f64, b: f64, angle: AngleMode) -> Result<f64, CalcError> {
    if a == b {
        return Ok(0.0);
    }
    const MAXK: usize = 14;
    let mut r = vec![vec![0.0f64; MAXK + 1]; MAXK + 1];
    let fa = eval_at(f, a, angle)?;
    let fb = eval_at(f, b, angle)?;
    r[0][0] = 0.5 * (b - a) * (fa + fb);
    for k in 1..=MAXK {
        let n = 1usize << (k - 1);
        let h = (b - a) / (2.0 * n as f64);
        let mut sum = 0.0;
        for i in 0..n {
            sum += eval_at(f, a + (2 * i + 1) as f64 * h, angle)?;
        }
        r[k][0] = 0.5 * r[k - 1][0] + h * sum;
        let mut pow4 = 4.0f64;
        for j in 1..=k {
            r[k][j] = r[k][j - 1] + (r[k][j - 1] - r[k - 1][j - 1]) / (pow4 - 1.0);
            pow4 *= 4.0;
        }
        if k >= 4 && (r[k][k] - r[k - 1][k - 1]).abs() <= 1e-13 * r[k][k].abs().max(1e-3) {
            return check_finite(r[k][k]);
        }
    }
    check_finite(r[MAXK][MAXK])
}

/// A parsed expression that can be evaluated repeatedly (e.g. 600× per frame for graphing).
#[derive(Clone, Debug)]
pub struct Compiled {
    root: Node,
}

impl Compiled {
    pub fn eval(&self, x: f64, angle: AngleMode) -> Result<f64, CalcError> {
        let v = eval_node(&self.root, &Env { x: Some(x), angle })?;
        check_finite(v)
    }
}

pub fn compile(expr: &str) -> Result<Compiled, CalcError> {
    let toks = tokenize(expr)?;
    if toks.is_empty() {
        return Err(CalcError::Empty);
    }
    let mut p = Parser { toks, pos: 0 };
    let root = p.parse_expr()?;
    if p.pos != p.toks.len() {
        return Err(match p.peek() {
            Some(Tok::RParen) => CalcError::Syntax,
            _ => CalcError::Syntax,
        });
    }
    Ok(Compiled { root })
}

/// Evaluates an expression (no free variable).
pub fn evaluate(expr: &str, angle: AngleMode) -> Result<f64, CalcError> {
    let c = compile(expr)?;
    let v = eval_node(&c.root, &Env { x: None, angle })?;
    check_finite(v)
}

/// Appends missing `)` so partially typed expressions can be previewed / evaluated.
pub fn auto_close_parens(expr: &str) -> String {
    let mut depth = 0i32;
    for c in expr.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
    }
    let mut s = expr.to_string();
    for _ in 0..depth.max(0) {
        s.push(')');
    }
    s
}

// ───────────────────────────── formatting ─────────────────────────────

/// Canonical decimal text (`.` decimal separator, no grouping) with 12 significant digits,
/// so binary float noise never leaks (`0.1 + 0.2` → `"0.3"`, `sin(30°)` → `"0.5"`).
pub fn format_number(v: f64) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v < 0.0 { "-∞".into() } else { "∞".into() };
    }
    if v == 0.0 {
        return "0".into();
    }
    let rounded: f64 = format!("{v:.11e}").parse().unwrap_or(v);
    let a = rounded.abs();
    if !(1e-7..1e15).contains(&a) {
        let s = format!("{rounded:e}");
        // Rust prints `1.5e20` / `1e-8`; keep, but normalise the mantissa.
        return s;
    }
    format!("{rounded}")
}

/// Adds locale-aware thousands separators to canonical text (`1234567.891` →
/// `1,234,567.891` for English, `1.234.567,891` for Turkish). Partial input such as
/// `"1234."` or `"-0.50"` keeps its trailing dot / zeros.
pub fn group_thousands(canon: &str, tr: bool) -> String {
    let (group, dec) = if tr { ('.', ',') } else { (',', '.') };
    let (sign, rest) = match canon.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", canon),
    };
    let (mant, exp) = match rest.find(['e', 'E']) {
        Some(p) => (&rest[..p], &rest[p..]),
        None => (rest, ""),
    };
    let (int_part, frac_part) = match mant.find('.') {
        Some(p) => (&mant[..p], Some(&mant[p + 1..])),
        None => (mant, None),
    };
    if !int_part.chars().all(|c| c.is_ascii_digit()) {
        return canon.to_string();
    }
    let mut out = String::from(sign);
    let n = int_part.len();
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (n - i).is_multiple_of(3) {
            out.push(group);
        }
        out.push(ch);
    }
    if let Some(fr) = frac_part {
        out.push(dec);
        out.push_str(fr);
    }
    out.push_str(exp);
    out
}

/// Formats an expression string for the History Tape / display line: groups thousands in plain
/// decimal literals and renders `*` / `/` / `-` with crisp typographic `×` / `÷` / `−`.
pub fn format_expr_pretty(expr: &str, tr: bool) -> String {
    let chars: Vec<char> = expr.chars().collect();
    let mut out = String::with_capacity(expr.len() + 8);
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            // Check if preceded by identifier/hex prefix (e.g. `log2`, `0xFF`, `1e3`)
            let prev_alnum = i > 0 && (chars[i - 1].is_ascii_alphabetic() || chars[i - 1] == '_');
            let is_radix_prefix = c == '0'
                && i + 1 < chars.len()
                && matches!(chars[i + 1], 'x' | 'X' | 'b' | 'B' | 'o' | 'O');
            if prev_alnum || is_radix_prefix {
                out.push(c);
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    out.push(chars[i]);
                    i += 1;
                }
                continue;
            }
            let start = i;
            let mut seen_dot = false;
            while i < chars.len() {
                if chars[i].is_ascii_digit() {
                    i += 1;
                } else if chars[i] == '.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    i = j;
                }
            }
            let raw_num: String = chars[start..i].iter().collect();
            out.push_str(&group_thousands(&raw_num, tr));
            continue;
        }
        match c {
            '*' | '×' => out.push_str(" × "),
            '/' | '÷' => out.push_str(" ÷ "),
            '+' => {
                let prev_exp = i > 0 && matches!(chars[i - 1], 'e' | 'E');
                if prev_exp {
                    out.push('+');
                } else {
                    out.push_str(" + ");
                }
            }
            '-' | '−' => {
                let prev_non_space = chars[..i].iter().rev().find(|&&ch| ch != ' ').copied();
                let is_unary = matches!(
                    prev_non_space,
                    None | Some('(' | ',' | '+' | '-' | '−' | '*' | '×' | '/' | '÷' | '^' | 'e' | 'E')
                );
                if is_unary {
                    out.push('−');
                } else {
                    out.push_str(" − ");
                }
            }
            ',' => out.push_str(", "),
            ' ' => {}
            other => out.push(other),
        }
        i += 1;
    }
    out.trim().to_string()
}

/// `true` when the text is a plain operand (`-12.50`, `.5`) with no operator.
pub fn is_plain_number(s: &str) -> bool {
    let t = s.trim();
    let t = t.strip_prefix('-').unwrap_or(t);
    !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '.') && t.matches('.').count() <= 1
}

/// Returns `true` when a typed `,` should be an argument separator (inside an open
/// multi-argument call such as `diff(` / `integ(`), otherwise it is a decimal comma.
pub fn comma_is_arg_separator(expr: &str) -> bool {
    let chars: Vec<char> = expr.chars().collect();
    let mut stack: Vec<bool> = Vec::new(); // true if the paren belongs to a multi-arg function
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '(' => {
                let mut j = i;
                let mut name = String::new();
                while j > 0 && chars[j - 1].is_alphabetic() {
                    name.insert(0, chars[j - 1]);
                    j -= 1;
                }
                let n = name.to_lowercase();
                stack.push(matches!(n.as_str(), "diff" | "integ" | "int" | "min" | "max" | "pow" | "d"));
            }
            ')' => {
                stack.pop();
            }
            _ => {}
        }
    }
    stack.last().copied().unwrap_or(false)
}

/// Negates the trailing operand of `expr` (the `±` key).
pub fn negate_last(expr: &str) -> String {
    let t = expr.trim_end();
    if t.is_empty() {
        return "-".into();
    }
    if t.ends_with(')') {
        // Toggle a surrounding `-( … )` wrapper.
        if let Some(inner) = t.strip_prefix("-(")
            && let Some(body) = inner.strip_suffix(')')
        {
            // only unwrap if the parens balance as one group
            let mut depth = 0i32;
            let mut ok = true;
            for c in body.chars() {
                match c {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth < 0 {
                            ok = false;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            if ok && depth == 0 {
                return body.to_string();
            }
        }
        // `(-N)` just produced by a previous negate → unwrap
        if let Some(pos) = t.rfind("(-") {
            let tail = &t[pos + 2..t.len() - 1];
            if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit() || c == '.') {
                return format!("{}{}", &t[..pos], tail);
            }
        }
        return format!("-({t})");
    }
    // trailing numeric literal
    let bytes: Vec<char> = t.chars().collect();
    let mut start = bytes.len();
    while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == '.') {
        start -= 1;
    }
    if start == bytes.len() {
        // ends with operator or name: nothing to negate
        return t.to_string();
    }
    let head: String = bytes[..start].iter().collect();
    let num: String = bytes[start..].iter().collect();
    let head_trim = head.trim_end();
    if head_trim.is_empty() {
        return format!("-{num}");
    }
    if head_trim == "-" {
        return num;
    }
    let last = head_trim.chars().last().unwrap_or(' ');
    if last == '-' || last == '−' {
        // `a-5` → `a+5`
        let base: String = head_trim.chars().take(head_trim.chars().count() - 1).collect();
        let base_trim = base.trim_end();
        if base_trim.is_empty() || base_trim.ends_with(['(', '+', '×', '÷', '*', '/', '^']) {
            return format!("{base_trim}{num}");
        }
        return format!("{base_trim}+{num}");
    }
    if last == '(' {
        return format!("{head_trim}-{num}");
    }
    format!("{head_trim}(-{num})")
}

// ───────────────────────────── programmer engine ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WordSize {
    Qword,
    Dword,
    Word,
    Byte,
}

impl WordSize {
    pub const ALL: [WordSize; 4] = [Self::Qword, Self::Dword, Self::Word, Self::Byte];

    pub fn bits(self) -> u32 {
        match self {
            Self::Qword => 64,
            Self::Dword => 32,
            Self::Word => 16,
            Self::Byte => 8,
        }
    }
    pub fn mask(self) -> u64 {
        match self {
            Self::Qword => u64::MAX,
            Self::Dword => 0xFFFF_FFFF,
            Self::Word => 0xFFFF,
            Self::Byte => 0xFF,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Qword => "QWORD",
            Self::Dword => "DWORD",
            Self::Word => "WORD",
            Self::Byte => "BYTE",
        }
    }
    /// Sign-extends a masked value to `i64`.
    pub fn to_signed(self, v: u64) -> i64 {
        let b = self.bits();
        let v = v & self.mask();
        if b == 64 {
            v as i64
        } else if v & (1u64 << (b - 1)) != 0 {
            (v | !self.mask()) as i64
        } else {
            v as i64
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bases {
    pub hex: String,
    pub dec: String,
    pub oct: String,
    pub bin: String,
}

/// Live HEX / DEC (signed for the word size) / OCT / BIN rendering of `v`.
pub fn to_bases(v: u64, word: WordSize) -> Bases {
    let v = v & word.mask();
    Bases {
        hex: format!("{v:X}"),
        dec: format!("{}", word.to_signed(v)),
        oct: format!("{v:o}"),
        bin: format!("{v:b}"),
    }
}

/// Renders `v` in `base` (2, 8, 10, 16); decimal is shown unsigned while editing.
pub fn format_in_base(v: u64, base: u32, word: WordSize) -> String {
    let v = v & word.mask();
    match base {
        2 => format!("{v:b}"),
        8 => format!("{v:o}"),
        16 => format!("{v:X}"),
        _ => format!("{}", word.to_signed(v)),
    }
}

/// Groups digits from the right (`11111111` → `1111 1111`).
pub fn group_digits(s: &str, n: usize, sep: char) -> String {
    let len = s.chars().count();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(n) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// Flips bit `bit` of `v` (ignored beyond the word size).
pub fn toggle_bit(v: u64, bit: u32, word: WordSize) -> u64 {
    if bit >= word.bits() {
        return v & word.mask();
    }
    (v ^ (1u64 << bit)) & word.mask()
}

#[derive(Clone, Debug, PartialEq)]
enum PTok {
    Num(u64),
    Op(POp),
    LParen,
    RParen,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum POp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    And,
    Or,
    Xor,
    Not,
    Lsh,
    Rsh,
}

fn digit_val(c: char) -> Option<u32> {
    c.to_digit(16)
}

fn ptokenize(src: &str, base: u32) -> Result<Vec<PTok>, CalcError> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' => i += 1,
            '+' => {
                out.push(PTok::Op(POp::Add));
                i += 1;
            }
            '-' | '−' => {
                out.push(PTok::Op(POp::Sub));
                i += 1;
            }
            '*' | '×' => {
                out.push(PTok::Op(POp::Mul));
                i += 1;
            }
            '/' | '÷' => {
                out.push(PTok::Op(POp::Div));
                i += 1;
            }
            '%' => {
                out.push(PTok::Op(POp::Mod));
                i += 1;
            }
            '&' => {
                out.push(PTok::Op(POp::And));
                i += 1;
            }
            '|' => {
                out.push(PTok::Op(POp::Or));
                i += 1;
            }
            '^' => {
                out.push(PTok::Op(POp::Xor));
                i += 1;
            }
            '~' => {
                out.push(PTok::Op(POp::Not));
                i += 1;
            }
            '<' if chars.get(i + 1) == Some(&'<') => {
                out.push(PTok::Op(POp::Lsh));
                i += 2;
            }
            '>' if chars.get(i + 1) == Some(&'>') => {
                out.push(PTok::Op(POp::Rsh));
                i += 2;
            }
            '(' => {
                out.push(PTok::LParen);
                i += 1;
            }
            ')' => {
                out.push(PTok::RParen);
                i += 1;
            }
            _ if c.is_ascii_alphanumeric() => {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let up = word.to_ascii_uppercase();
                match up.as_str() {
                    "AND" => out.push(PTok::Op(POp::And)),
                    "OR" => out.push(PTok::Op(POp::Or)),
                    "XOR" => out.push(PTok::Op(POp::Xor)),
                    "NOT" => out.push(PTok::Op(POp::Not)),
                    "LSH" | "SHL" => out.push(PTok::Op(POp::Lsh)),
                    "RSH" | "SHR" => out.push(PTok::Op(POp::Rsh)),
                    "MOD" => out.push(PTok::Op(POp::Mod)),
                    _ => {
                        let (digits, radix) = if let Some(r) = up.strip_prefix("0X") {
                            (r.to_string(), 16)
                        } else if let Some(r) = up.strip_prefix("0B") {
                            (r.to_string(), 2)
                        } else if let Some(r) = up.strip_prefix("0O") {
                            (r.to_string(), 8)
                        } else {
                            (up.clone(), base)
                        };
                        if digits.is_empty() {
                            return Err(CalcError::Syntax);
                        }
                        let mut v: u64 = 0;
                        for ch in digits.chars() {
                            let d = digit_val(ch).ok_or(CalcError::Syntax)?;
                            if d >= radix {
                                return Err(CalcError::Syntax);
                            }
                            v = v.checked_mul(u64::from(radix)).and_then(|x| x.checked_add(u64::from(d))).ok_or(CalcError::Overflow)?;
                        }
                        out.push(PTok::Num(v));
                    }
                }
            }
            _ => return Err(CalcError::Syntax),
        }
    }
    Ok(out)
}

struct PParser {
    toks: Vec<PTok>,
    pos: usize,
    word: WordSize,
}

impl PParser {
    fn mask(&self, v: u64) -> u64 {
        v & self.word.mask()
    }

    fn peek_op(&self) -> Option<POp> {
        match self.toks.get(self.pos) {
            Some(PTok::Op(o)) => Some(*o),
            _ => None,
        }
    }

    // precedence (low→high): | , ^ , & , << >> , + - , * / % , unary
    fn parse_or(&mut self) -> Result<u64, CalcError> {
        let mut l = self.parse_xor()?;
        while self.peek_op() == Some(POp::Or) {
            self.pos += 1;
            l |= self.parse_xor()?;
        }
        Ok(self.mask(l))
    }
    fn parse_xor(&mut self) -> Result<u64, CalcError> {
        let mut l = self.parse_and()?;
        while self.peek_op() == Some(POp::Xor) {
            self.pos += 1;
            l ^= self.parse_and()?;
        }
        Ok(self.mask(l))
    }
    fn parse_and(&mut self) -> Result<u64, CalcError> {
        let mut l = self.parse_shift()?;
        while self.peek_op() == Some(POp::And) {
            self.pos += 1;
            l &= self.parse_shift()?;
        }
        Ok(self.mask(l))
    }
    fn parse_shift(&mut self) -> Result<u64, CalcError> {
        let mut l = self.parse_add()?;
        while let Some(op @ (POp::Lsh | POp::Rsh)) = self.peek_op() {
            self.pos += 1;
            let r = self.parse_add()?;
            l = if r >= u64::from(self.word.bits()) {
                0
            } else if op == POp::Lsh {
                self.mask(l << r)
            } else {
                l >> r
            };
        }
        Ok(self.mask(l))
    }
    fn parse_add(&mut self) -> Result<u64, CalcError> {
        let mut l = self.parse_mul()?;
        while let Some(op @ (POp::Add | POp::Sub)) = self.peek_op() {
            self.pos += 1;
            let r = self.parse_mul()?;
            l = if op == POp::Add { l.wrapping_add(r) } else { l.wrapping_sub(r) };
            l = self.mask(l);
        }
        Ok(l)
    }
    fn parse_mul(&mut self) -> Result<u64, CalcError> {
        let mut l = self.parse_unary()?;
        while let Some(op @ (POp::Mul | POp::Div | POp::Mod)) = self.peek_op() {
            self.pos += 1;
            let r = self.parse_unary()?;
            l = match op {
                POp::Mul => self.mask(l.wrapping_mul(r)),
                _ => {
                    if r == 0 {
                        return Err(CalcError::DivZero);
                    }
                    let (a, b) = (self.word.to_signed(l), self.word.to_signed(r));
                    let q = if op == POp::Div { a.wrapping_div(b) } else { a.wrapping_rem(b) };
                    self.mask(q as u64)
                }
            };
        }
        Ok(l)
    }
    fn parse_unary(&mut self) -> Result<u64, CalcError> {
        match self.peek_op() {
            Some(POp::Not) => {
                self.pos += 1;
                let v = self.parse_unary()?;
                Ok(self.mask(!v))
            }
            Some(POp::Sub) => {
                self.pos += 1;
                let v = self.parse_unary()?;
                Ok(self.mask(v.wrapping_neg()))
            }
            Some(POp::Add) => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }
    fn parse_primary(&mut self) -> Result<u64, CalcError> {
        match self.toks.get(self.pos).cloned() {
            Some(PTok::Num(v)) => {
                self.pos += 1;
                Ok(self.mask(v))
            }
            Some(PTok::LParen) => {
                self.pos += 1;
                let v = self.parse_or()?;
                if self.toks.get(self.pos) == Some(&PTok::RParen) {
                    self.pos += 1;
                    Ok(v)
                } else {
                    Err(CalcError::UnclosedParen)
                }
            }
            _ => Err(CalcError::Syntax),
        }
    }
}

/// Evaluates a programmer expression on `word` bits. Plain digits are read in `base`;
/// `0x…`, `0b…`, `0o…` prefixes override. Operators: `+ - * / %`, `& AND`, `| OR`, `^ XOR`,
/// `~ NOT`, `<< LSH`, `>> RSH`, parentheses. Results wrap to the word size.
pub fn prog_eval(expr: &str, base: u32, word: WordSize) -> Result<u64, CalcError> {
    let toks = ptokenize(expr, base)?;
    if toks.is_empty() {
        return Err(CalcError::Empty);
    }
    let mut p = PParser { toks, pos: 0, word };
    let v = p.parse_or()?;
    if p.pos != p.toks.len() {
        return Err(CalcError::Syntax);
    }
    Ok(v & word.mask())
}

// ───────────────────────────── unit conversion ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitCategory {
    Length,
    Data,
    Temperature,
    Time,
}

impl UnitCategory {
    pub const ALL: [UnitCategory; 4] = [Self::Length, Self::Data, Self::Temperature, Self::Time];

    pub fn name(self, tr: bool) -> &'static str {
        match (self, tr) {
            (Self::Length, false) => "Length",
            (Self::Length, true) => "Uzunluk",
            (Self::Data, false) => "Data",
            (Self::Data, true) => "Veri",
            (Self::Temperature, false) => "Temperature",
            (Self::Temperature, true) => "Sıcaklık",
            (Self::Time, false) => "Time",
            (Self::Time, true) => "Zaman",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Unit {
    pub symbol: &'static str,
    pub name_en: &'static str,
    pub name_tr: &'static str,
    /// Multiplier to the category base unit (m, B, s). Unused for temperature.
    pub factor: f64,
}

const fn u(symbol: &'static str, name_en: &'static str, name_tr: &'static str, factor: f64) -> Unit {
    Unit { symbol, name_en, name_tr, factor }
}

const LENGTH: [Unit; 8] = [
    u("mm", "Millimetre", "Milimetre", 0.001),
    u("cm", "Centimetre", "Santimetre", 0.01),
    u("m", "Metre", "Metre", 1.0),
    u("km", "Kilometre", "Kilometre", 1000.0),
    u("in", "Inch", "İnç", 0.0254),
    u("ft", "Foot", "Fit", 0.3048),
    u("yd", "Yard", "Yarda", 0.9144),
    u("mi", "Mile", "Mil", 1609.344),
];
const DATA: [Unit; 9] = [
    u("B", "Byte", "Bayt", 1.0),
    u("KB", "Kilobyte", "Kilobayt", 1e3),
    u("MB", "Megabyte", "Megabayt", 1e6),
    u("GB", "Gigabyte", "Gigabayt", 1e9),
    u("TB", "Terabyte", "Terabayt", 1e12),
    u("KiB", "Kibibyte", "Kibibayt", 1024.0),
    u("MiB", "Mebibyte", "Mebibayt", 1_048_576.0),
    u("GiB", "Gibibyte", "Gibibayt", 1_073_741_824.0),
    u("TiB", "Tebibyte", "Tebibayt", 1_099_511_627_776.0),
];
const TEMP: [Unit; 3] = [
    u("°C", "Celsius", "Santigrat", 1.0),
    u("°F", "Fahrenheit", "Fahrenhayt", 1.0),
    u("K", "Kelvin", "Kelvin", 1.0),
];
const TIME: [Unit; 6] = [
    u("ms", "Millisecond", "Milisaniye", 0.001),
    u("s", "Second", "Saniye", 1.0),
    u("min", "Minute", "Dakika", 60.0),
    u("h", "Hour", "Saat", 3600.0),
    u("d", "Day", "Gün", 86_400.0),
    u("wk", "Week", "Hafta", 604_800.0),
];

pub fn units(cat: UnitCategory) -> &'static [Unit] {
    match cat {
        UnitCategory::Length => &LENGTH,
        UnitCategory::Data => &DATA,
        UnitCategory::Temperature => &TEMP,
        UnitCategory::Time => &TIME,
    }
}

/// Converts `value` between two units of `cat` (indices into [`units`]).
pub fn convert(cat: UnitCategory, from: usize, to: usize, value: f64) -> Result<f64, CalcError> {
    let list = units(cat);
    if from >= list.len() || to >= list.len() {
        return Err(CalcError::BadArgs);
    }
    if cat == UnitCategory::Temperature {
        let c = match from {
            0 => value,
            1 => (value - 32.0) * 5.0 / 9.0,
            _ => value - 273.15,
        };
        if c < -273.15 - 1e-9 {
            return Err(CalcError::Domain);
        }
        return Ok(match to {
            0 => c,
            1 => c * 9.0 / 5.0 + 32.0,
            _ => c + 273.15,
        });
    }
    check_finite(value * list[from].factor / list[to].factor)
}

// ───────────────────────────── graph helpers ─────────────────────────────

/// Pan/zoom window of the function plot (world units).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphView {
    pub cx: f64,
    pub cy: f64,
    /// Pixels per world unit.
    pub scale: f64,
}

impl Default for GraphView {
    fn default() -> Self {
        Self { cx: 0.0, cy: 0.0, scale: 40.0 }
    }
}

impl GraphView {
    pub fn zoom(&mut self, factor: f64) {
        self.scale = (self.scale * factor).clamp(1.0, 4000.0);
    }
    /// World → pixel offset from the plot centre (y grows downward on screen).
    pub fn to_px(self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.cx) * self.scale, -(y - self.cy) * self.scale)
    }
    /// Pixel offset from the plot centre → world.
    pub fn to_world(self, dx: f64, dy: f64) -> (f64, f64) {
        (self.cx + dx / self.scale, self.cy - dy / self.scale)
    }
}

/// Picks a "nice" grid step (1, 2 or 5 × 10ⁿ) so grid lines are ~`target_px` apart.
pub fn nice_step(scale_px_per_unit: f64, target_px: f64) -> f64 {
    let raw = target_px / scale_px_per_unit.max(1e-9);
    let pow = 10f64.powf(raw.log10().floor());
    let m = raw / pow;
    let nice = if m < 1.5 {
        1.0
    } else if m < 3.5 {
        2.0
    } else if m < 7.5 {
        5.0
    } else {
        10.0
    };
    nice * pow
}

/// Samples `f` over `[x0, x1]`; undefined / non-finite points are `None`.
#[allow(dead_code)]
pub fn sample_curve(f: &Compiled, angle: AngleMode, x0: f64, x1: f64, n: usize) -> Vec<(f64, Option<f64>)> {
    let n = n.max(2);
    (0..=n)
        .map(|i| {
            let x = x0 + (x1 - x0) * (i as f64) / (n as f64);
            (x, f.eval(x, angle).ok())
        })
        .collect()
}

// ───────────────────────────── tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(s: &str) -> String {
        match evaluate(s, AngleMode::Rad) {
            Ok(v) => format_number(v),
            Err(e) => format!("ERR:{e:?}"),
        }
    }
    fn evd(s: &str) -> String {
        match evaluate(s, AngleMode::Deg) {
            Ok(v) => format_number(v),
            Err(e) => format!("ERR:{e:?}"),
        }
    }

    #[test]
    fn precedence_and_parentheses() {
        assert_eq!(ev("2+3*4"), "14");
        assert_eq!(ev("(1+2)*3"), "9");
        assert_eq!(ev("2*(3+4)*5"), "70");
        assert_eq!(ev("10-4-3"), "3");
        assert_eq!(ev("100/10/5"), "2");
        assert_eq!(ev("2^3^2"), "512"); // right associative
        assert_eq!(ev("-2^2"), "-4"); // unary minus below power
        assert_eq!(ev("2^-2"), "0.25");
        assert_eq!(ev("(-2)^2"), "4");
        assert_eq!(ev("2×3÷6"), "1");
        assert_eq!(ev("7 mod 3"), "1");
        assert_eq!(ev("17 % 5"), "2");
    }

    #[test]
    fn implicit_multiplication_and_constants() {
        assert_eq!(ev("2(3+4)"), "14");
        assert_eq!(ev("(1+2)(3+4)"), "21");
        assert_eq!(ev("2pi"), "6.28318530718");
        assert_eq!(ev("π"), "3.14159265359");
        assert_eq!(ev("e"), "2.71828182846");
        assert_eq!(ev("2 3"), "ERR:Syntax");
        assert_eq!(ev("1e3+1"), "1001");
        assert_eq!(ev("2e"), "5.43656365692");
    }

    #[test]
    fn percent_and_factorial() {
        assert_eq!(ev("50%"), "0.5");
        assert_eq!(ev("200*10%"), "20");
        assert_eq!(ev("10!"), "3628800");
        assert_eq!(ev("0!"), "1");
        assert_eq!(ev("5!/3!"), "20");
        assert_eq!(ev("20!"), "2.43290200818e18");
        assert_eq!(ev("(-1)!"), "ERR:Domain");
        assert_eq!(ev("2.5!"), "ERR:Domain");
        assert_eq!(ev("171!"), "ERR:Overflow");
    }

    #[test]
    fn decimal_safe_formatting() {
        assert_eq!(ev("0.1+0.2"), "0.3");
        assert_eq!(ev("0.3-0.1"), "0.2");
        assert_eq!(ev("1/3"), "0.333333333333");
        assert_eq!(ev("2/3"), "0.666666666667");
        assert_eq!(ev("1.1*1.1"), "1.21");
        assert_eq!(ev("4096/49"), "83.5918367347");
        assert_eq!(ev("1/2"), "0.5");
        assert_eq!(format_number(-0.0), "0");
        assert_eq!(format_number(1e20), "1e20");
        assert_eq!(format_number(1.5e-9), "1.5e-9");
        assert_eq!(format_number(123456789012.0), "123456789012");
    }

    #[test]
    fn division_by_zero_and_errors() {
        assert_eq!(ev("1/0"), "ERR:DivZero");
        assert_eq!(ev("5/(3-3)"), "ERR:DivZero");
        assert_eq!(ev("5 mod 0"), "ERR:DivZero");
        assert_eq!(ev("0^-1"), "ERR:DivZero");
        assert_eq!(ev("ln(0)"), "ERR:Domain");
        assert_eq!(ev("sqrt(-4)"), "ERR:Domain");
        assert_eq!(ev("(1+2"), "ERR:UnclosedParen");
        assert_eq!(ev("1+"), "ERR:Syntax");
        assert_eq!(ev(""), "ERR:Empty");
        assert_eq!(ev("foo(2)"), "ERR:UnknownName(\"foo\")");
        assert_eq!(ev("10^400"), "ERR:Overflow");
        assert_eq!(ev("2)"), "ERR:Syntax");
        assert_eq!(CalcError::DivZero.message(true), "Sıfıra bölünemez");
        assert_eq!(CalcError::DivZero.message(false), "Cannot divide by zero");
    }

    #[test]
    fn trig_rad_and_deg() {
        assert_eq!(evd("sin(30)"), "0.5");
        assert_eq!(evd("cos(60)"), "0.5");
        assert_eq!(evd("sin(90)"), "1");
        assert_eq!(evd("cos(90)"), "0");
        assert_eq!(evd("tan(45)"), "1");
        assert_eq!(evd("sin(180)"), "0");
        assert_eq!(evd("sin(-30)"), "-0.5");
        assert_eq!(evd("tan(90)"), "ERR:Domain");
        assert_eq!(evd("asin(0.5)"), "30");
        assert_eq!(evd("acos(0.5)"), "60");
        assert_eq!(evd("atan(1)"), "45");
        assert_eq!(ev("sin(pi/6)"), "0.5");
        assert_eq!(ev("cos(pi)"), "-1");
        assert_eq!(ev("asin(2)"), "ERR:Domain");
        assert_eq!(evd("sin 30"), "0.5");
        assert_eq!(evd("2sin(30)"), "1");
        assert_eq!(ev("sin(30°)"), "0.5");
        assert_eq!(evd("sin(30°)"), "0.5");
        assert_eq!(ev("cos(60°)"), "0.5");
    }

    #[test]
    fn logs_roots_powers() {
        assert_eq!(ev("ln(e)"), "1");
        assert_eq!(ev("ln(1)"), "0");
        assert_eq!(ev("log(1000)"), "3");
        assert_eq!(ev("log(0.01)"), "-2");
        assert_eq!(ev("log2(1024)"), "10");
        assert_eq!(ev("sqrt(144)"), "12");
        assert_eq!(ev("√144"), "12");
        assert_eq!(ev("√(2)^2"), "2");
        assert_eq!(ev("cbrt(27)"), "3");
        assert_eq!(ev("2^10"), "1024");
        assert_eq!(ev("5²"), "25");
        assert_eq!(ev("2^0.5"), "1.41421356237");
        assert_eq!(ev("(-8)^0.5"), "ERR:Domain");
        assert_eq!(ev("exp(0)"), "1");
        assert_eq!(ev("abs(-7.5)"), "7.5");
        assert_eq!(ev("max(3,9,4)"), "9");
        assert_eq!(ev("min(3,9,4)"), "3");
        assert_eq!(ev("pow(2,8)"), "256");
        assert_eq!(ev("round(2.5)"), "3");
        assert_eq!(ev("floor(-1.5)"), "-2");
        assert_eq!(ev("ceil(1.2)"), "2");
    }

    #[test]
    fn derivative_and_integral() {
        // d/dx x^2 at 6 = 12; d/dx sin(x) at 0 = 1; d/dx x^3 at 2 = 12
        assert_eq!(ev("diff(x^2, 6)"), "12");
        assert_eq!(ev("diff(sin(x), 0)"), "1");
        assert_eq!(ev("diff(x^3, 2)"), "12");
        let d = evaluate("diff(ln(x), 2)", AngleMode::Rad).unwrap();
        assert!((d - 0.5).abs() < 1e-8, "d/dx ln x at 2 = {d}");
        // ∫0^3 x^2 = 9 ; ∫0^π sin = 2 ; ∫0^1 x = 0.5 ; ∫1^e 1/x = 1
        assert_eq!(ev("integ(x^2, 0, 3)"), "9");
        assert_eq!(ev("integ(sin(x), 0, pi)"), "2");
        assert_eq!(ev("integ(x, 0, 1)"), "0.5");
        let i = evaluate("integ(1/x, 1, e)", AngleMode::Rad).unwrap();
        assert!((i - 1.0).abs() < 1e-9, "∫1/x = {i}");
        assert_eq!(ev("integ(x, 5, 5)"), "0");
        assert_eq!(ev("integ(x, 1)"), "ERR:BadArgs");
        assert_eq!(ev("x+1"), "ERR:UnknownName(\"x\")");
    }

    #[test]
    fn compiled_graph_evaluation() {
        let c = compile("x^2 - 1").unwrap();
        assert_eq!(c.eval(3.0, AngleMode::Rad).unwrap(), 8.0);
        assert_eq!(format_number(c.eval(0.1, AngleMode::Rad).unwrap()), "-0.99");
        let t = compile("1/x").unwrap();
        assert_eq!(t.eval(0.0, AngleMode::Rad), Err(CalcError::DivZero));
        let pts = sample_curve(&compile("sqrt(x)").unwrap(), AngleMode::Rad, -2.0, 2.0, 8);
        assert_eq!(pts.len(), 9);
        assert!(pts[0].1.is_none() && pts[8].1.is_some());
        assert_eq!(format_number(pts[8].1.unwrap()), "1.41421356237");
    }

    #[test]
    fn grouping_thousands_en_tr() {
        assert_eq!(group_thousands("1234567.891", false), "1,234,567.891");
        assert_eq!(group_thousands("1234567.891", true), "1.234.567,891");
        assert_eq!(group_thousands("-1234", false), "-1,234");
        assert_eq!(group_thousands("999", false), "999");
        assert_eq!(group_thousands("1000", false), "1,000");
        assert_eq!(group_thousands("1234.", false), "1,234.");
        assert_eq!(group_thousands("0.50", true), "0,50");
        assert_eq!(group_thousands("1e20", false), "1e20");
        assert_eq!(group_thousands("1234567890123", false), "1,234,567,890,123");
        assert!(is_plain_number("12.5") && is_plain_number("-3") && !is_plain_number("1+2") && !is_plain_number(""));
    }

    #[test]
    fn auto_close_and_comma_context() {
        assert_eq!(auto_close_parens("(1+(2*3"), "(1+(2*3))");
        assert_eq!(evaluate(&auto_close_parens("2*(3+4"), AngleMode::Rad).map(format_number), Ok("14".to_string()));
        assert!(comma_is_arg_separator("diff(x^2"));
        assert!(comma_is_arg_separator("integ(sin(x)"));
        assert!(!comma_is_arg_separator("integ(sin(x),0,1)+2."));
        assert!(!comma_is_arg_separator("sin(3"));
        assert!(!comma_is_arg_separator("2"));
        assert!(!comma_is_arg_separator("diff(x^2,3)"));
    }

    #[test]
    fn negate_last_operand() {
        assert_eq!(negate_last("5"), "-5");
        assert_eq!(negate_last("-5"), "5");
        assert_eq!(negate_last("2+3"), "2+(-3)");
        assert_eq!(negate_last("2+(-3)"), "2+3");
        assert_eq!(negate_last("2-3"), "2+3");
        assert_eq!(negate_last("(1+2)"), "-((1+2))");
        assert_eq!(negate_last("-((1+2))"), "(1+2)");
        assert_eq!(negate_last("2×"), "2×");
        assert_eq!(negate_last(""), "-");
    }

    // ─── programmer ───

    fn pe(s: &str, base: u32, w: WordSize) -> String {
        match prog_eval(s, base, w) {
            Ok(v) => format!("{v}"),
            Err(e) => format!("ERR:{e:?}"),
        }
    }

    #[test]
    fn programmer_bitwise_and_arithmetic() {
        let q = WordSize::Qword;
        assert_eq!(pe("0xFF AND 0x0F", 10, q), "15");
        assert_eq!(pe("0xFF & 0x0F", 10, q), "15");
        assert_eq!(pe("FF AND 0F", 16, q), "15");
        assert_eq!(pe("0xF0 OR 0x0F", 10, q), "255");
        assert_eq!(pe("0xFF XOR 0x0F", 10, q), "240");
        assert_eq!(pe("1 LSH 4", 10, q), "16");
        assert_eq!(pe("256 RSH 4", 10, q), "16");
        assert_eq!(pe("1 << 63", 10, q), "9223372036854775808");
        assert_eq!(pe("1 << 64", 10, q), "0");
        assert_eq!(pe("NOT 0", 10, WordSize::Byte), "255");
        assert_eq!(pe("NOT 0", 10, WordSize::Dword), "4294967295");
        assert_eq!(pe("~0", 10, q), "18446744073709551615");
        assert_eq!(pe("7 / 2", 10, q), "3");
        assert_eq!(pe("7 % 4", 10, q), "3");
        assert_eq!(pe("-8 / 2", 10, WordSize::Byte), "252"); // 0xFC == -4
        assert_eq!(pe("1 / 0", 10, q), "ERR:DivZero");
        assert_eq!(pe("200 + 100", 10, WordSize::Byte), "44"); // wraps at 8 bits
        assert_eq!(pe("2 + 3 * 4", 10, q), "14");
        assert_eq!(pe("(2 + 3) * 4", 10, q), "20");
        assert_eq!(pe("1 OR 2 AND 3", 10, q), "3"); // AND binds tighter than OR
        assert_eq!(pe("0b1010 XOR 0b0110", 10, q), "12");
        assert_eq!(pe("0o17", 10, q), "15");
        assert_eq!(pe("12", 8, q), "10");
        assert_eq!(pe("19", 8, q), "ERR:Syntax");
        assert_eq!(pe("G", 16, q), "ERR:Syntax");
        assert_eq!(pe("FFFFFFFFFFFFFFFFF", 16, q), "ERR:Overflow");
        assert_eq!(pe("", 10, q), "ERR:Empty");
        assert_eq!(pe("(1 + 2", 10, q), "ERR:UnclosedParen");
    }

    #[test]
    fn programmer_live_bases() {
        let b = to_bases(255, WordSize::Qword);
        assert_eq!(b.hex, "FF");
        assert_eq!(b.dec, "255");
        assert_eq!(b.oct, "377");
        assert_eq!(b.bin, "11111111");
        let neg = to_bases(0xFF, WordSize::Byte);
        assert_eq!(neg.dec, "-1");
        assert_eq!(neg.hex, "FF");
        let z = to_bases(0, WordSize::Qword);
        assert_eq!((z.hex.as_str(), z.dec.as_str(), z.oct.as_str(), z.bin.as_str()), ("0", "0", "0", "0"));
        assert_eq!(to_bases(u64::MAX, WordSize::Qword).dec, "-1");
        assert_eq!(to_bases(0x1_0000_00FF, WordSize::Dword).hex, "FF"); // masked to the word
        assert_eq!(group_digits("11111111", 4, ' '), "1111 1111");
        assert_eq!(group_digits("FFFFFFFF", 4, ' '), "FFFF FFFF");
        assert_eq!(group_digits("377", 3, ' '), "377");
        assert_eq!(format_in_base(255, 16, WordSize::Qword), "FF");
        assert_eq!(format_in_base(255, 2, WordSize::Qword), "11111111");
        assert_eq!(format_in_base(255, 8, WordSize::Qword), "377");
    }

    #[test]
    fn programmer_bit_toggle_and_word_size() {
        assert_eq!(toggle_bit(0, 0, WordSize::Qword), 1);
        assert_eq!(toggle_bit(1, 0, WordSize::Qword), 0);
        assert_eq!(toggle_bit(0, 63, WordSize::Qword), 1 << 63);
        assert_eq!(toggle_bit(0, 7, WordSize::Byte), 0x80);
        assert_eq!(toggle_bit(0, 8, WordSize::Byte), 0); // beyond word: ignored
        assert_eq!(WordSize::Byte.to_signed(0x80), -128);
        assert_eq!(WordSize::Dword.to_signed(0x8000_0000), -2_147_483_648);
        assert_eq!(WordSize::Word.to_signed(0x8000), -32_768);
        assert_eq!(WordSize::Word.bits(), 16);
        assert_eq!(WordSize::Word.label(), "WORD");
        assert_eq!(WordSize::Qword.bits(), 64);
        assert_eq!(WordSize::Qword.label(), "QWORD");
        assert_eq!(format_expr_pretty("1024*64", false), "1,024 × 64");
        assert_eq!(format_expr_pretty("1024*64", true), "1.024 × 64");
    }

    // ─── converters ───

    fn cv(cat: UnitCategory, from: &str, to: &str, v: f64) -> String {
        let l = units(cat);
        let f = l.iter().position(|x| x.symbol == from).unwrap();
        let t = l.iter().position(|x| x.symbol == to).unwrap();
        match convert(cat, f, t, v) {
            Ok(r) => format_number(r),
            Err(e) => format!("ERR:{e:?}"),
        }
    }

    #[test]
    fn unit_converters() {
        use UnitCategory::*;
        assert_eq!(cv(Data, "MiB", "GiB", 1024.0), "1");
        assert_eq!(cv(Data, "GiB", "MiB", 1.0), "1024");
        assert_eq!(cv(Data, "KB", "B", 1.0), "1000");
        assert_eq!(cv(Data, "KiB", "B", 1.0), "1024");
        assert_eq!(cv(Data, "GB", "MB", 2.5), "2500");
        assert_eq!(cv(Temperature, "°C", "°F", 100.0), "212");
        assert_eq!(cv(Temperature, "°F", "°C", 32.0), "0");
        assert_eq!(cv(Temperature, "°C", "K", 0.0), "273.15");
        assert_eq!(cv(Temperature, "K", "°C", 0.0), "-273.15");
        assert_eq!(cv(Temperature, "°C", "°F", -40.0), "-40");
        assert_eq!(cv(Temperature, "K", "°F", 300.0), "80.33");
        assert_eq!(cv(Temperature, "K", "°C", -1.0), "ERR:Domain");
        assert_eq!(cv(Length, "km", "m", 1.5), "1500");
        assert_eq!(cv(Length, "mi", "km", 1.0), "1.609344");
        assert_eq!(cv(Length, "in", "cm", 1.0), "2.54");
        assert_eq!(cv(Length, "ft", "in", 1.0), "12");
        assert_eq!(cv(Time, "min", "h", 90.0), "1.5");
        assert_eq!(cv(Time, "d", "h", 1.0), "24");
        assert_eq!(cv(Time, "wk", "d", 1.0), "7");
        assert_eq!(cv(Time, "h", "s", 1.0), "3600");
        assert_eq!(convert(Length, 99, 0, 1.0), Err(CalcError::BadArgs));
        assert_eq!(units(Length).len(), 8);
        assert_eq!(UnitCategory::Temperature.name(true), "Sıcaklık");
    }

    // ─── graph helpers ───

    #[test]
    fn graph_view_math() {
        let mut v = GraphView::default();
        assert_eq!(v.to_px(1.0, 1.0), (40.0, -40.0));
        assert_eq!(v.to_world(40.0, -40.0), (1.0, 1.0));
        v.zoom(2.0);
        assert_eq!(v.scale, 80.0);
        v.zoom(1e9);
        assert_eq!(v.scale, 4000.0);
        v.zoom(1e-9);
        assert_eq!(v.scale, 1.0);
        assert_eq!(nice_step(40.0, 80.0), 2.0);
        assert_eq!(nice_step(100.0, 100.0), 1.0);
        assert_eq!(nice_step(10.0, 80.0), 10.0);
        assert_eq!(nice_step(400.0, 80.0), 0.2);
    }
}
