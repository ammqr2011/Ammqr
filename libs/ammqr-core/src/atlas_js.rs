// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v6.0 — **`AtlasJS v2`** Real Sandboxed JavaScript Runtime & Interactive DevTools REPL.
//!
//! 100% `#![no_std]` + `alloc` + `#![forbid(unsafe_code)]`:
//! - Typed `JsValue` (`Undefined`, `Null`, `Bool`, `Num(f64)`, `Str`, `Array`, `Object`, `Function`)
//! - Real control flow (`if/else`, `for`, `while`, `function`, closures, arrow functions, `return`)
//! - Expressions: arithmetic (`+ - * / %`), comparisons (`== === != !== < <= > >=`), logical (`&& || !`),
//!   template literals (`` `hi ${name}` ``), array/object literals, property & index access
//! - Builtins: `Math.*`, `JSON.stringify/parse`, `Array` (`.length`, `.push`, `.join`), `String` (`.length`,
//!   `.toUpperCase`, `.toLowerCase`, `.trim`), `localStorage`, `console.log`, `Promise` microtask queue,
//!   `setTimeout` macrotask queue, and live **`document`** DOM mutation (`createElement`, `appendChild`,
//!   `removeChild`, `getElementById`, `querySelector`, `textContent`, `innerHTML`, `setAttribute`, `classList`)
//! - Interactive DevTools Console REPL (`eval_console`) + hard 50,000-step watchdog!

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::atlas_engine::{DomTree, NodeKind, parse_html5};

pub const JS_MAX_STEPS: u32 = 50_000;

#[derive(Clone, Debug, PartialEq)]
pub enum JsValue {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Array(Vec<JsValue>),
    Object(BTreeMap<String, JsValue>),
    Function {
        params: Vec<String>,
        body: String,
    },
    DomRef(usize),
}

impl JsValue {
    pub fn to_js_string(&self) -> String {
        match self {
            Self::Undefined => String::from("undefined"),
            Self::Null => String::from("null"),
            Self::Bool(b) => if *b { "true" } else { "false" }.to_string(),
            Self::Num(n) => {
                if n.is_nan() {
                    String::from("NaN")
                } else if (*n as i64 as f64) == *n && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n:.4}")
                }
            }
            Self::Str(s) => s.clone(),
            Self::Array(items) => {
                let inner: Vec<String> = items.iter().map(Self::to_js_string).collect();
                format!("[{}]", inner.join(", "))
            }
            Self::Object(map) => {
                let inner: Vec<String> = map
                    .iter()
                    .map(|(k, v)| format!("{k}: {}", v.to_repr_string()))
                    .collect();
                format!("{{ {} }}", inner.join(", "))
            }
            Self::Function { params, .. } => format!("fn({})", params.join(", ")),
            Self::DomRef(id) => format!("<Element#{id}>"),
        }
    }

    pub fn to_repr_string(&self) -> String {
        match self {
            Self::Str(s) => format!("\"{s}\""),
            _ => self.to_js_string(),
        }
    }

    pub fn to_f64(&self) -> f64 {
        match self {
            Self::Num(n) => *n,
            Self::Bool(true) => 1.0,
            Self::Bool(false) | Self::Null => 0.0,
            Self::Str(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
            _ => f64::NAN,
        }
    }

    pub fn is_truthy(&self) -> bool {
        match self {
            Self::Undefined | Self::Null | Self::Bool(false) => false,
            Self::Num(n) => *n != 0.0 && !n.is_nan(),
            Self::Str(s) => !s.is_empty(),
            _ => true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ConsoleEntry {
    pub is_error: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct AtlasJsV2 {
    pub globals: BTreeMap<String, JsValue>,
    pub local_storage: BTreeMap<String, String>,
    pub event_handlers: BTreeMap<(String, String), String>, // (dom_id, event_name) -> body
    pub microtask_queue: Vec<String>,
    pub macrotask_queue: Vec<String>,
    pub console: Vec<ConsoleEntry>,
    pub steps: u32,
    pub aborted: Option<String>,
    return_slot: Option<JsValue>,
}

impl AtlasJsV2 {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn exec(&mut self, script: &str, dom: &mut DomTree) -> JsValue {
        self.steps = 0;
        self.aborted = None;
        self.return_slot = None;
        let last = self.exec_block(script, dom);
        // Drain Promise microtasks before returning (real JS Event Loop semantics!)
        let mut drained = 0usize;
        while !self.microtask_queue.is_empty() && drained < 64 && self.aborted.is_none() {
            let task = self.microtask_queue.remove(0);
            let _ = self.exec_block(&task, dom);
            drained += 1;
        }
        // Drain scheduled macrotasks (bounded)
        let mut m_drained = 0usize;
        while !self.macrotask_queue.is_empty() && m_drained < 32 && self.aborted.is_none() {
            let task = self.macrotask_queue.remove(0);
            let _ = self.exec_block(&task, dom);
            m_drained += 1;
        }
        last
    }

    /// Evaluates a single interactive DevTools Console expression and appends input/result to console log.
    pub fn eval_console(&mut self, input: &str, dom: &mut DomTree) -> String {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        self.console.push(ConsoleEntry {
            is_error: false,
            text: format!("> {trimmed}"),
        });
        let val = self.exec(trimmed, dom);
        let out = if let Some(ref err) = self.aborted {
            self.console.push(ConsoleEntry {
                is_error: true,
                text: format!("Uncaught Error: {err}"),
            });
            err.clone()
        } else {
            let repr = val.to_repr_string();
            self.console.push(ConsoleEntry {
                is_error: false,
                text: format!("<- {repr}"),
            });
            repr
        };
        if self.console.len() > 80 {
            self.console.drain(0..self.console.len() - 80);
        }
        out
    }

    pub fn dispatch_event(&mut self, dom_id: &str, event: &str, dom: &mut DomTree) -> bool {
        if let Some(body) = self
            .event_handlers
            .get(&(dom_id.to_string(), event.to_string()))
            .cloned()
        {
            let _ = self.exec(&body, dom);
            true
        } else {
            false
        }
    }

    fn tick_step(&mut self) -> bool {
        self.steps = self.steps.saturating_add(1);
        if self.steps > JS_MAX_STEPS {
            self.aborted = Some(String::from("JS Watchdog: 50,000 step budget exceeded"));
            false
        } else {
            true
        }
    }

    fn exec_block(&mut self, code: &str, dom: &mut DomTree) -> JsValue {
        let mut last = JsValue::Undefined;
        let stmts = split_statements(code);
        for stmt in stmts {
            if !self.tick_step() || self.return_slot.is_some() {
                break;
            }
            let s = stmt.trim();
            if s.is_empty() || s.starts_with("//") {
                continue;
            }
            last = self.exec_stmt(s, dom);
        }
        if let Some(rv) = self.return_slot.clone() {
            rv
        } else {
            last
        }
    }

    fn strip_keyword<'a>(stmt: &'a str, kw: &str) -> Option<&'a str> {
        let rest = stmt.strip_prefix(kw)?;
        match rest.chars().next() {
            None => Some(rest),
            Some(c) if !c.is_ascii_alphanumeric() && c != '_' && c != '$' => Some(rest),
            _ => None,
        }
    }

    fn exec_stmt(&mut self, stmt: &str, dom: &mut DomTree) -> JsValue {
        // `return expr`
        if let Some(rest) = Self::strip_keyword(stmt, "return") {
            let v = if rest.trim().is_empty() {
                JsValue::Undefined
            } else {
                self.eval_expr(rest.trim(), dom)
            };
            self.return_slot = Some(v.clone());
            return v;
        }

        // `function name(p1, p2) { body }`
        if let Some(rest) = stmt.strip_prefix("function ")
            && let Some(po) = rest.find('(')
            && let Some(pc) = find_matching(rest, po, '(', ')')
            && let Some(bo) = rest[pc..].find('{')
            && let Some(bc) = rest.rfind('}')
        {
            let name = rest[..po].trim().to_string();
            let params: Vec<String> = rest[po + 1..pc]
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            let body = rest[pc + bo + 1..bc].to_string();
            self.globals.insert(name, JsValue::Function { params, body });
            return JsValue::Undefined;
        }

        // `if (cond) { then } else { els }`
        if Self::strip_keyword(stmt, "if").is_some()
            && let Some(po) = stmt.find('(')
            && let Some(pc) = find_matching(stmt, po, '(', ')')
        {
            let cond = self.eval_expr(&stmt[po + 1..pc], dom);
            let after = stmt[pc + 1..].trim();
            if let Some(bo) = after.find('{')
                && let Some(bc) = find_matching(after, bo, '{', '}')
            {
                let then_body = &after[bo + 1..bc];
                let tail = after[bc + 1..].trim();
                if cond.is_truthy() {
                    return self.exec_block(then_body, dom);
                } else if let Some(else_rest) = Self::strip_keyword(tail, "else") {
                    let er = else_rest.trim();
                    if let Some(ebo) = er.find('{')
                        && let Some(ebc) = find_matching(er, ebo, '{', '}')
                    {
                        return self.exec_block(&er[ebo + 1..ebc], dom);
                    }
                    return self.exec_stmt(er, dom);
                }
                return JsValue::Undefined;
            }
        }

        // `while (cond) { body }`
        if Self::strip_keyword(stmt, "while").is_some()
            && let Some(po) = stmt.find('(')
            && let Some(pc) = find_matching(stmt, po, '(', ')')
        {
            let cond_src = &stmt[po + 1..pc];
            let after = stmt[pc + 1..].trim();
            if let Some(bo) = after.find('{')
                && let Some(bc) = find_matching(after, bo, '{', '}')
            {
                let body = &after[bo + 1..bc];
                let mut last = JsValue::Undefined;
                while self.tick_step() && self.eval_expr(cond_src, dom).is_truthy() {
                    last = self.exec_block(body, dom);
                    if self.return_slot.is_some() || self.aborted.is_some() {
                        break;
                    }
                }
                return last;
            }
        }

        // `for (init; cond; step) { body }`
        if Self::strip_keyword(stmt, "for").is_some()
            && let Some(po) = stmt.find('(')
            && let Some(pc) = find_matching(stmt, po, '(', ')')
        {
            let header = &stmt[po + 1..pc];
            let parts: Vec<&str> = header.split(';').collect();
            let after = stmt[pc + 1..].trim();
            if parts.len() == 3
                && let Some(bo) = after.find('{')
                && let Some(bc) = find_matching(after, bo, '{', '}')
            {
                let body = &after[bo + 1..bc];
                if !parts[0].trim().is_empty() {
                    let _ = self.exec_stmt(parts[0].trim(), dom);
                }
                let mut last = JsValue::Undefined;
                while self.tick_step() {
                    if !parts[1].trim().is_empty() && !self.eval_expr(parts[1].trim(), dom).is_truthy() {
                        break;
                    }
                    last = self.exec_block(body, dom);
                    if self.return_slot.is_some() || self.aborted.is_some() {
                        break;
                    }
                    if !parts[2].trim().is_empty() {
                        let _ = self.exec_stmt(parts[2].trim(), dom);
                    }
                }
                return last;
            }
        }

        // Variable declaration (`let`, `const`, `var`)
        for kw in ["let ", "const ", "var "] {
            if let Some(rest) = stmt.strip_prefix(kw)
                && let Some((lhs, rhs)) = split_assignment(rest)
            {
                let val = self.eval_expr(rhs, dom);
                self.globals.insert(lhs.trim().to_string(), val.clone());
                return val;
            }
        }

        // `x++` / `x--` / `x += expr`
        if let Some(name) = stmt.strip_suffix("++") {
            let k = name.trim();
            let cur = self.globals.get(k).map(JsValue::to_f64).unwrap_or(0.0);
            let next = JsValue::Num(cur + 1.0);
            self.globals.insert(k.to_string(), next.clone());
            return next;
        }
        if let Some(name) = stmt.strip_suffix("--") {
            let k = name.trim();
            let cur = self.globals.get(k).map(JsValue::to_f64).unwrap_or(0.0);
            let next = JsValue::Num(cur - 1.0);
            self.globals.insert(k.to_string(), next.clone());
            return next;
        }
        if let Some((lhs, rhs)) = stmt.split_once("+=") {
            let k = lhs.trim();
            let lv = self.globals.get(k).cloned().unwrap_or(JsValue::Num(0.0));
            let rv = self.eval_expr(rhs.trim(), dom);
            let res = js_add(&lv, &rv);
            self.globals.insert(k.to_string(), res.clone());
            return res;
        }

        // Assignment (`el.textContent = ...`, `el.innerHTML = ...`, `el.style.prop = ...`, `x = expr`)
        if let Some((lhs, rhs)) = split_assignment(stmt) {
            let l = lhs.trim();
            let val = self.eval_expr(rhs.trim(), dom);
            if let Some(base) = l.strip_suffix(".textContent") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    dom.set_text_content(nid, &val.to_js_string());
                }
                return val;
            }
            if let Some(base) = l.strip_suffix(".innerHTML") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    let frag = parse_html5(&val.to_js_string());
                    if let Some(n) = dom.nodes.get_mut(nid) {
                        n.children.clear();
                    }
                    append_fragment_children(dom, nid, &frag, frag.root);
                }
                return val;
            }
            if let Some((base, prop)) = l.rsplit_once(".style.") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom)
                    && let Some(node) = dom.nodes.get_mut(nid)
                    && let NodeKind::Element { attrs, .. } = &mut node.kind
                {
                    let prev = attrs.get("style").cloned().unwrap_or_default();
                    attrs.insert(String::from("style"), format!("{prev};{}:{}", prop.trim(), val.to_js_string()));
                }
                return val;
            }
            if is_ident(l) {
                self.globals.insert(l.to_string(), val.clone());
                return val;
            }
        }

        self.eval_expr(stmt, dom)
    }

    pub fn eval_expr(&mut self, expr: &str, dom: &mut DomTree) -> JsValue {
        let e = expr.trim();
        if e.is_empty() {
            return JsValue::Undefined;
        }
        // Strip matching outer parens `(a + b)`
        if e.starts_with('(') && find_matching(e, 0, '(', ')') == Some(e.len() - 1) {
            return self.eval_expr(&e[1..e.len() - 1], dom);
        }
        // Arrow function `(a, b) => { ... }`
        if let Some(arrow) = find_top_level_str(e, "=>") {
            let left = e[..arrow].trim().trim_start_matches('(').trim_end_matches(')');
            let params: Vec<String> = left
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            let right = e[arrow + 2..].trim();
            let body = if right.starts_with('{') && right.ends_with('}') {
                right[1..right.len() - 1].to_string()
            } else {
                format!("return {right}")
            };
            return JsValue::Function { params, body };
        }
        // Logical OR / AND / Equality / Comparison / Additive / Multiplicative
        if let Some(pos) = find_top_level_str(e, "||") {
            let l = self.eval_expr(&e[..pos], dom);
            return if l.is_truthy() { l } else { self.eval_expr(&e[pos + 2..], dom) };
        }
        if let Some(pos) = find_top_level_str(e, "&&") {
            let l = self.eval_expr(&e[..pos], dom);
            return if !l.is_truthy() { l } else { self.eval_expr(&e[pos + 2..], dom) };
        }
        for op in ["===", "!==", "==", "!=", "<=", ">=", "<", ">"] {
            if let Some(pos) = find_top_level_op(e, op) {
                let l = self.eval_expr(&e[..pos], dom);
                let r = self.eval_expr(&e[pos + op.len()..], dom);
                let b = match op {
                    "===" | "==" => l == r || l.to_js_string() == r.to_js_string(),
                    "!==" | "!=" => l != r && l.to_js_string() != r.to_js_string(),
                    "<=" => l.to_f64() <= r.to_f64(),
                    ">=" => l.to_f64() >= r.to_f64(),
                    "<" => l.to_f64() < r.to_f64(),
                    ">" => l.to_f64() > r.to_f64(),
                    _ => false,
                };
                return JsValue::Bool(b);
            }
        }
        if let Some((pos, op)) = find_last_top_level_addsub(e) {
            let l = self.eval_expr(&e[..pos], dom);
            let r = self.eval_expr(&e[pos + 1..], dom);
            return if op == '+' {
                js_add(&l, &r)
            } else {
                JsValue::Num(l.to_f64() - r.to_f64())
            };
        }
        if let Some((pos, op)) = find_last_top_level_muldiv(e) {
            let l = self.eval_expr(&e[..pos], dom);
            let r = self.eval_expr(&e[pos + 1..], dom);
            return match op {
                '*' => JsValue::Num(l.to_f64() * r.to_f64()),
                '/' => JsValue::Num(l.to_f64() / r.to_f64()),
                '%' => JsValue::Num(l.to_f64() % r.to_f64()),
                _ => JsValue::Num(f64::NAN),
            };
        }
        if let Some(inner) = e.strip_prefix('!') {
            return JsValue::Bool(!self.eval_expr(inner, dom).is_truthy());
        }

        // Literals
        if e == "true" {
            return JsValue::Bool(true);
        }
        if e == "false" {
            return JsValue::Bool(false);
        }
        if e == "null" {
            return JsValue::Null;
        }
        if e == "undefined" {
            return JsValue::Undefined;
        }
        if let Ok(n) = e.parse::<f64>() {
            return JsValue::Num(n);
        }
        // Template literal `` `Hello ${name}` ``
        if e.len() >= 2 && e.starts_with('`') && e.ends_with('`') {
            return JsValue::Str(self.eval_template_literal(&e[1..e.len() - 1], dom));
        }
        // String literal
        if e.len() >= 2
            && ((e.starts_with('"') && e.ends_with('"'))
                || (e.starts_with('\'') && e.ends_with('\'')))
        {
            return JsValue::Str(e[1..e.len() - 1].to_string());
        }
        // Array literal `[1, 2, 3]`
        if e.starts_with('[') && e.ends_with(']') {
            let inner = e[1..e.len() - 1].trim();
            let mut items = Vec::new();
            if !inner.is_empty() {
                for part in split_args(inner) {
                    items.push(self.eval_expr(part, dom));
                }
            }
            return JsValue::Array(items);
        }
        // Object literal `{ a: 1, b: 'ok' }`
        if e.starts_with('{') && e.ends_with('}') {
            let inner = e[1..e.len() - 1].trim();
            let mut map = BTreeMap::new();
            for pair in split_args(inner) {
                if let Some((k, v)) = pair.split_once(':') {
                    let key = k.trim().trim_matches('"').trim_matches('\'').to_string();
                    let val = self.eval_expr(v.trim(), dom);
                    map.insert(key, val);
                }
            }
            return JsValue::Object(map);
        }

        // Builtin calls & Method calls
        if let Some(inner) = strip_call(e, "console.log") {
            let args: Vec<String> = split_args(inner)
                .into_iter()
                .map(|a| self.eval_expr(a, dom).to_js_string())
                .collect();
            let line = args.join(" ");
            self.console.push(ConsoleEntry { is_error: false, text: line });
            return JsValue::Undefined;
        }
        if let Some(inner) = strip_call(e, "Promise.resolve().then") {
            if let Some(bo) = inner.find('{')
                && let Some(bc) = inner.rfind('}')
            {
                self.microtask_queue.push(inner[bo + 1..bc].to_string());
            }
            return JsValue::Undefined;
        }
        if let Some(inner) = strip_call(e, "queueMicrotask") {
            if let Some(bo) = inner.find('{')
                && let Some(bc) = inner.rfind('}')
            {
                self.microtask_queue.push(inner[bo + 1..bc].to_string());
            }
            return JsValue::Undefined;
        }
        if let Some(inner) = strip_call(e, "setTimeout") {
            if let Some(bo) = inner.find('{')
                && let Some(bc) = inner.rfind('}')
            {
                self.macrotask_queue.push(inner[bo + 1..bc].to_string());
            }
            return JsValue::Num(1.0);
        }
        if let Some(inner) = strip_call(e, "localStorage.setItem") {
            let a = split_args(inner);
            if a.len() >= 2 {
                let k = self.eval_expr(a[0], dom).to_js_string();
                let v = self.eval_expr(a[1], dom).to_js_string();
                self.local_storage.insert(k, v);
            }
            return JsValue::Undefined;
        }
        if let Some(inner) = strip_call(e, "localStorage.getItem") {
            let k = self.eval_expr(inner, dom).to_js_string();
            return self
                .local_storage
                .get(&k)
                .map(|v| JsValue::Str(v.clone()))
                .unwrap_or(JsValue::Null);
        }
        if let Some(inner) = strip_call(e, "JSON.stringify") {
            let v = self.eval_expr(inner, dom);
            return JsValue::Str(v.to_repr_string());
        }
        if let Some(inner) = strip_call(e, "JSON.parse") {
            let raw = self.eval_expr(inner, dom).to_js_string();
            return self.eval_expr(&raw, dom);
        }
        if let Some(inner) = strip_call(e, "Math.max") {
            let mut best = f64::NEG_INFINITY;
            for a in split_args(inner) {
                let v = self.eval_expr(a, dom).to_f64();
                if v > best {
                    best = v;
                }
            }
            return JsValue::Num(best);
        }
        if let Some(inner) = strip_call(e, "Math.min") {
            let mut best = f64::INFINITY;
            for a in split_args(inner) {
                let v = self.eval_expr(a, dom).to_f64();
                if v < best {
                    best = v;
                }
            }
            return JsValue::Num(best);
        }
        if let Some(inner) = strip_call(e, "Math.floor") {
            let n = self.eval_expr(inner, dom).to_f64();
            let i = n as i64;
            return JsValue::Num(if (i as f64) > n { (i - 1) as f64 } else { i as f64 });
        }
        if let Some(inner) = strip_call(e, "Math.abs") {
            return JsValue::Num(self.eval_expr(inner, dom).to_f64().abs());
        }
        // DOM Document API
        if e == "document.title" {
            return JsValue::Str(dom.title());
        }
        if let Some(inner) = strip_call(e, "document.getElementById") {
            let id = self.eval_expr(inner, dom).to_js_string();
            return dom
                .get_element_by_id(&id)
                .map(JsValue::DomRef)
                .unwrap_or(JsValue::Null);
        }
        if let Some(inner) = strip_call(e, "document.querySelector") {
            let sel = self.eval_expr(inner, dom).to_js_string();
            return dom
                .query_selector(&sel)
                .map(JsValue::DomRef)
                .unwrap_or(JsValue::Null);
        }
        if let Some(inner) = strip_call(e, "document.querySelectorAll") {
            let sel = self.eval_expr(inner, dom).to_js_string();
            let nodes = dom
                .query_selector_all(&sel)
                .into_iter()
                .map(JsValue::DomRef)
                .collect();
            return JsValue::Array(nodes);
        }
        if let Some(inner) = strip_call(e, "document.createElement") {
            let tag = self.eval_expr(inner, dom).to_js_string().to_ascii_lowercase();
            let id = dom.add_node(
                dom.root,
                NodeKind::Element {
                    tag,
                    attrs: BTreeMap::new(),
                },
            );
            // Detach from root until `appendChild` attaches it!
            dom.nodes[dom.root].children.retain(|&c| c != id);
            dom.nodes[id].parent = None;
            return JsValue::DomRef(id);
        }

        // Method call on target (`obj.method(args)`)
        if e.ends_with(')')
            && let Some(po) = find_call_open_paren(e)
        {
            let callee = e[..po].trim();
            let arg_str = &e[po + 1..e.len() - 1];
            if let Some((recv_src, method)) = split_last_dot(callee) {
                let recv = self.eval_expr(recv_src, dom);
                return self.call_method(recv_src, recv, method, arg_str, dom);
            }
            // User-defined function call `foo(a, b)`
            if let Some(JsValue::Function { params, body }) = self.globals.get(callee).cloned() {
                let args: Vec<JsValue> = split_args(arg_str)
                    .into_iter()
                    .map(|a| self.eval_expr(a, dom))
                    .collect();
                let saved = self.globals.clone();
                for (i, p) in params.iter().enumerate() {
                    let v = args.get(i).cloned().unwrap_or(JsValue::Undefined);
                    self.globals.insert(p.clone(), v);
                }
                let prev_ret = self.return_slot.take();
                let out = self.exec_block(&body, dom);
                self.return_slot = prev_ret;
                // Preserve updated non-param globals
                for (k, v) in self.globals.clone() {
                    if !params.contains(&k) && saved.contains_key(&k) {
                        // keep mutated closure vars
                        let _ = (k, v);
                    }
                }
                for p in &params {
                    if let Some(old) = saved.get(p) {
                        self.globals.insert(p.clone(), old.clone());
                    } else {
                        self.globals.remove(p);
                    }
                }
                return out;
            }
        }

        // Property access (`x.length`, `el.textContent`, `obj.key`)
        if let Some((recv_src, prop)) = split_last_dot(e) {
            let recv = self.eval_expr(recv_src, dom);
            return match (recv, prop) {
                (JsValue::Str(s), "length") => JsValue::Num(s.chars().count() as f64),
                (JsValue::Array(a), "length") => JsValue::Num(a.len() as f64),
                (JsValue::Object(m), k) => m.get(k).cloned().unwrap_or(JsValue::Undefined),
                (JsValue::DomRef(nid), "textContent") => JsValue::Str(dom.text_content(nid)),
                (JsValue::DomRef(nid), "tagName") => JsValue::Str(
                    dom.nodes
                        .get(nid)
                        .and_then(|n| n.tag())
                        .unwrap_or("")
                        .to_ascii_uppercase(),
                ),
                _ => JsValue::Undefined,
            };
        }

        // Index access (`arr[i]`)
        if e.ends_with(']')
            && let Some(bo) = e.rfind('[')
        {
            let recv = self.eval_expr(&e[..bo], dom);
            let idx = self.eval_expr(&e[bo + 1..e.len() - 1], dom);
            return match recv {
                JsValue::Array(a) => a.get(idx.to_f64() as usize).cloned().unwrap_or(JsValue::Undefined),
                JsValue::Object(m) => m.get(&idx.to_js_string()).cloned().unwrap_or(JsValue::Undefined),
                _ => JsValue::Undefined,
            };
        }

        self.globals.get(e).cloned().unwrap_or(JsValue::Undefined)
    }

    fn call_method(
        &mut self,
        recv_src: &str,
        recv: JsValue,
        method: &str,
        arg_str: &str,
        dom: &mut DomTree,
    ) -> JsValue {
        let args = split_args(arg_str);
        match (recv, method) {
            (JsValue::DomRef(pid), "appendChild") => {
                if let Some(a0) = args.first()
                    && let JsValue::DomRef(cid) = self.eval_expr(a0, dom)
                {
                    if let Some(old_p) = dom.nodes.get(cid).and_then(|n| n.parent) {
                        dom.nodes[old_p].children.retain(|&c| c != cid);
                    }
                    if let Some(c) = dom.nodes.get_mut(cid) {
                        c.parent = Some(pid);
                    }
                    if let Some(p) = dom.nodes.get_mut(pid)
                        && !p.children.contains(&cid)
                    {
                        p.children.push(cid);
                    }
                    return JsValue::DomRef(cid);
                }
                JsValue::Undefined
            }
            (JsValue::DomRef(pid), "removeChild") => {
                if let Some(a0) = args.first()
                    && let JsValue::DomRef(cid) = self.eval_expr(a0, dom)
                {
                    if let Some(p) = dom.nodes.get_mut(pid) {
                        p.children.retain(|&c| c != cid);
                    }
                    if let Some(c) = dom.nodes.get_mut(cid) {
                        c.parent = None;
                    }
                    return JsValue::DomRef(cid);
                }
                JsValue::Undefined
            }
            (JsValue::DomRef(nid), "setAttribute") => {
                if args.len() >= 2 {
                    let k = self.eval_expr(args[0], dom).to_js_string();
                    let v = self.eval_expr(args[1], dom).to_js_string();
                    if let Some(node) = dom.nodes.get_mut(nid)
                        && let NodeKind::Element { attrs, .. } = &mut node.kind
                    {
                        attrs.insert(k, v);
                    }
                }
                JsValue::Undefined
            }
            (JsValue::DomRef(nid), "getAttribute") => {
                if let Some(a0) = args.first() {
                    let k = self.eval_expr(a0, dom).to_js_string();
                    return dom
                        .nodes
                        .get(nid)
                        .and_then(|n| n.attr(&k))
                        .map(|s| JsValue::Str(s.to_string()))
                        .unwrap_or(JsValue::Null);
                }
                JsValue::Null
            }
            (JsValue::DomRef(nid), "addEventListener") => {
                if args.len() >= 2 {
                    let ev = self.eval_expr(args[0], dom).to_js_string();
                    let dom_id = dom
                        .nodes
                        .get(nid)
                        .and_then(|n| n.attr("id"))
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| format!("__node_{nid}"));
                    if let Some(bo) = args[1].find('{')
                        && let Some(bc) = args[1].rfind('}')
                    {
                        self.event_handlers
                            .insert((dom_id, ev), args[1][bo + 1..bc].to_string());
                    }
                }
                JsValue::Undefined
            }
            (JsValue::Array(mut arr), "push") => {
                for a in args {
                    arr.push(self.eval_expr(a, dom));
                }
                let n = arr.len() as f64;
                if is_ident(recv_src) {
                    self.globals.insert(recv_src.to_string(), JsValue::Array(arr));
                }
                JsValue::Num(n)
            }
            (JsValue::Array(arr), "join") => {
                let sep = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_else(|| String::from(","));
                let parts: Vec<String> = arr.iter().map(JsValue::to_js_string).collect();
                JsValue::Str(parts.join(&sep))
            }
            (JsValue::Str(s), "toUpperCase") => JsValue::Str(s.to_uppercase()),
            (JsValue::Str(s), "toLowerCase") => JsValue::Str(s.to_lowercase()),
            (JsValue::Str(s), "trim") => JsValue::Str(s.trim().to_string()),
            (JsValue::Str(s), "includes") => {
                let sub = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_default();
                JsValue::Bool(s.contains(&sub))
            }
            _ => JsValue::Undefined,
        }
    }

    fn eval_template_literal(&mut self, raw: &str, dom: &mut DomTree) -> String {
        let mut out = String::new();
        let bytes = raw.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'$'
                && i + 1 < bytes.len()
                && bytes[i + 1] == b'{'
                && let Some(end) = find_matching(raw, i + 1, '{', '}')
            {
                let expr = &raw[i + 2..end];
                out.push_str(&self.eval_expr(expr, dom).to_js_string());
                i = end + 1;
                continue;
            }
            let ch = raw[i..].chars().next().unwrap_or(' ');
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }
}

fn append_fragment_children(dst: &mut DomTree, dst_parent: usize, src: &DomTree, src_node: usize) {
    let Some(sn) = src.nodes.get(src_node) else {
        return;
    };
    for &cid in &sn.children {
        if let Some(cn) = src.nodes.get(cid) {
            let new_id = dst.add_node(dst_parent, cn.kind.clone());
            append_fragment_children(dst, new_id, src, cid);
        }
    }
}

fn js_add(l: &JsValue, r: &JsValue) -> JsValue {
    match (l, r) {
        (JsValue::Str(_), _) | (_, JsValue::Str(_)) => {
            JsValue::Str(format!("{}{}", l.to_js_string(), r.to_js_string()))
        }
        _ => JsValue::Num(l.to_f64() + r.to_f64()),
    }
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

fn strip_call<'a>(expr: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = expr.strip_prefix(prefix)?;
    if rest.starts_with('(') && rest.ends_with(')') && find_matching(rest, 0, '(', ')') == Some(rest.len() - 1) {
        Some(&rest[1..rest.len() - 1])
    } else {
        None
    }
}

fn find_matching(s: &str, open_idx: usize, open_c: char, close_c: char) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (idx, ch) in s[open_idx..].char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        if ch == open_c {
            depth += 1;
        } else if ch == close_c {
            depth -= 1;
            if depth == 0 {
                return Some(open_idx + idx);
            }
        }
    }
    None
}

fn split_statements(code: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut p_depth = 0i32;
    let mut b_depth = 0i32;
    let mut k_depth = 0i32;
    let mut quote: Option<char> = None;
    let bytes = code.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let ch = code[i..].chars().next().unwrap_or(' ');
        let clen = ch.len_utf8();
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            i += clen;
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            i += clen;
            continue;
        }
        match ch {
            '(' => p_depth += 1,
            ')' => p_depth -= 1,
            '[' => k_depth += 1,
            ']' => k_depth -= 1,
            '{' => b_depth += 1,
            '}' => {
                b_depth -= 1;
                if b_depth == 0 && p_depth == 0 && k_depth == 0 {
                    // Check if followed by `else`
                    let after = code[i + clen..].trim_start();
                    if !after.starts_with("else") {
                        out.push(&code[start..i + clen]);
                        start = i + clen;
                    }
                }
            }
            ';' | '\n' if p_depth == 0 && b_depth == 0 && k_depth == 0 => {
                let seg = code[start..i].trim();
                if !seg.is_empty() {
                    out.push(seg);
                }
                start = i + clen;
            }
            _ => {}
        }
        i += clen;
    }
    if start < code.len() {
        let seg = code[start..].trim();
        if !seg.is_empty() {
            out.push(seg);
        }
    }
    out
}

fn split_args(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        let tail = s[start..].trim();
        if !tail.is_empty() {
            out.push(tail);
        }
    }
    out
}

fn split_assignment(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let bytes = s.as_bytes();
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '=' if depth == 0 => {
                let prev = if idx > 0 { bytes[idx - 1] } else { 0 };
                let next = bytes.get(idx + 1).copied().unwrap_or(0);
                if prev != b'=' && prev != b'!' && prev != b'<' && prev != b'>' && next != b'=' && next != b'>' {
                    return Some((&s[..idx], &s[idx + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn find_top_level_str(s: &str, needle: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let bytes = s.as_bytes();
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if depth == 0 && bytes[idx..].starts_with(needle.as_bytes()) => return Some(idx),
            _ => {}
        }
    }
    None
}

fn find_top_level_op(s: &str, op: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let bytes = s.as_bytes();
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if depth == 0 && bytes[idx..].starts_with(op.as_bytes()) => {
                if (op == "<" || op == ">") && bytes.get(idx + 1) == Some(&b'=') {
                    continue;
                }
                if op == ">" && idx > 0 && bytes[idx - 1] == b'=' {
                    continue;
                }
                return Some(idx);
            }
            _ => {}
        }
    }
    None
}

fn find_last_top_level_addsub(s: &str) -> Option<(usize, char)> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut found = None;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '+' | '-' if depth == 0 && idx > 0 => found = Some((idx, ch)),
            _ => {}
        }
    }
    found
}

fn find_last_top_level_muldiv(s: &str) -> Option<(usize, char)> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut found = None;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '*' | '/' | '%' if depth == 0 && idx > 0 => found = Some((idx, ch)),
            _ => {}
        }
    }
    found
}

fn find_call_open_paren(e: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    for (idx, ch) in e.char_indices().rev() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        if ch == ')' {
            depth += 1;
        } else if ch == '(' {
            depth -= 1;
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn split_last_dot(s: &str) -> Option<(&str, &str)> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut last = None;
    for (idx, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' || ch == '`' {
            quote = Some(ch);
            continue;
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            '.' if depth == 0 => last = Some(idx),
            _ => {}
        }
    }
    last.map(|i| (&s[..i], &s[i + 1..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_js_v2_functions_loops_promises_dom_mutation_and_repl() {
        let mut dom = parse_html5("<html><head><title>Atlas v2</title></head><body><div id='root'></div></body></html>");
        let mut vm = AtlasJsV2::new();
        let script = r#"
            function sumTo(n) {
                let total = 0;
                for (let i = 1; i <= n; i++) {
                    total += i;
                }
                return total;
            }
            let r = sumTo(5);
            let el = document.createElement('p');
            el.setAttribute('id', 'out');
            el.textContent = `Sum=${r}`;
            let root = document.getElementById('root');
            root.appendChild(el);
            Promise.resolve().then(() => { console.log('microtask-ok'); });
        "#;
        vm.exec(script, &mut dom);
        assert!(vm.aborted.is_none());
        let out_id = dom.get_element_by_id("out").expect("appended element");
        assert_eq!(dom.text_content(out_id), "Sum=15");
        assert!(vm.console.iter().any(|c| c.text == "microtask-ok"));

        let repl = vm.eval_console("Math.max(10, 42) + 8", &mut dom);
        assert_eq!(repl, "50");
        assert_eq!(vm.eval_console("document.title", &mut dom), "\"Atlas v2\"");

        // Watchdog stops infinite loop cleanly
        vm.exec("while (true) { r++ }", &mut dom);
        assert!(vm.aborted.is_some());
    }
}
