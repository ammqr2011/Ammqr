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

use crate::atlas_engine::{DomTree as LegacyDomTree, NodeKind as LegacyNodeKind, parse_html5};

pub const JS_MAX_STEPS: u32 = 50_000;

/// Unified DOM target trait allowing `AtlasJsV2` to execute and mutate either the live
/// rendered `atlas_web::DomTree` (`tab.web_dom`) OR the legacy `atlas_engine::DomTree`.
pub trait JsDomTarget {
    fn js_title(&self) -> String;
    fn js_set_title(&mut self, title: &str);
    fn js_body(&self) -> Option<usize>;
    fn js_head(&self) -> Option<usize>;
    fn js_get_element_by_id(&self, id: &str) -> Option<usize>;
    fn js_query_selector(&self, sel: &str) -> Option<usize>;
    fn js_query_selector_all(&self, sel: &str) -> Vec<usize>;
    fn js_create_element(&mut self, tag: &str) -> usize;
    fn js_append_child(&mut self, parent: usize, child: usize);
    fn js_remove_child(&mut self, parent: usize, child: usize);
    fn js_remove_node(&mut self, nid: usize);
    fn js_parent(&self, nid: usize) -> Option<usize>;
    fn js_children(&self, nid: usize) -> Vec<usize>;
    fn js_tag(&self, nid: usize) -> Option<&str>;
    fn js_text_content(&self, nid: usize) -> String;
    fn js_set_text_content(&mut self, nid: usize, text: &str);
    fn js_set_inner_html(&mut self, nid: usize, html: &str);
    fn js_get_attr(&self, nid: usize, key: &str) -> Option<String>;
    fn js_set_attr(&mut self, nid: usize, key: &str, val: &str);
    fn js_remove_attr(&mut self, nid: usize, key: &str);
    fn js_set_inline_style(&mut self, nid: usize, prop: &str, val: &str);
    fn js_class_add(&mut self, nid: usize, cls: &str);
    fn js_class_remove(&mut self, nid: usize, cls: &str);
    fn js_class_toggle(&mut self, nid: usize, cls: &str) -> bool;
    fn js_class_contains(&self, nid: usize, cls: &str) -> bool;
}

impl JsDomTarget for LegacyDomTree {
    fn js_title(&self) -> String {
        self.title()
    }
    fn js_set_title(&mut self, title: &str) {
        if let Some(tid) = self.query_selector("title") {
            self.set_text_content(tid, title);
        }
    }
    fn js_body(&self) -> Option<usize> {
        self.query_selector("body")
    }
    fn js_head(&self) -> Option<usize> {
        self.query_selector("head")
    }
    fn js_get_element_by_id(&self, id: &str) -> Option<usize> {
        self.get_element_by_id(id)
    }
    fn js_query_selector(&self, sel: &str) -> Option<usize> {
        self.query_selector(sel)
    }
    fn js_query_selector_all(&self, sel: &str) -> Vec<usize> {
        self.query_selector_all(sel)
    }
    fn js_create_element(&mut self, tag: &str) -> usize {
        let id = self.add_node(
            self.root,
            LegacyNodeKind::Element {
                tag: tag.to_ascii_lowercase(),
                attrs: BTreeMap::new(),
            },
        );
        self.nodes[self.root].children.retain(|&c| c != id);
        self.nodes[id].parent = None;
        id
    }
    fn js_append_child(&mut self, parent: usize, child: usize) {
        if let Some(old_p) = self.nodes.get(child).and_then(|n| n.parent) {
            self.nodes[old_p].children.retain(|&c| c != child);
        }
        if let Some(c) = self.nodes.get_mut(child) {
            c.parent = Some(parent);
        }
        if let Some(p) = self.nodes.get_mut(parent)
            && !p.children.contains(&child)
        {
            p.children.push(child);
        }
    }
    fn js_remove_child(&mut self, parent: usize, child: usize) {
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.retain(|&c| c != child);
        }
        if let Some(c) = self.nodes.get_mut(child) {
            c.parent = None;
        }
    }
    fn js_remove_node(&mut self, nid: usize) {
        if let Some(pid) = self.nodes.get(nid).and_then(|n| n.parent) {
            self.js_remove_child(pid, nid);
        }
    }
    fn js_parent(&self, nid: usize) -> Option<usize> {
        self.nodes.get(nid).and_then(|n| n.parent)
    }
    fn js_children(&self, nid: usize) -> Vec<usize> {
        self.nodes
            .get(nid)
            .map(|n| n.children.clone())
            .unwrap_or_default()
    }
    fn js_tag(&self, nid: usize) -> Option<&str> {
        self.nodes.get(nid).and_then(|n| n.tag())
    }
    fn js_text_content(&self, nid: usize) -> String {
        self.text_content(nid)
    }
    fn js_set_text_content(&mut self, nid: usize, text: &str) {
        self.set_text_content(nid, text);
    }
    fn js_set_inner_html(&mut self, nid: usize, html: &str) {
        let frag = parse_html5(html);
        if let Some(n) = self.nodes.get_mut(nid) {
            n.children.clear();
        }
        append_fragment_children(self, nid, &frag, frag.root);
    }
    fn js_get_attr(&self, nid: usize, key: &str) -> Option<String> {
        self.nodes
            .get(nid)
            .and_then(|n| n.attr(key))
            .map(|s| s.to_string())
    }
    fn js_set_attr(&mut self, nid: usize, key: &str, val: &str) {
        if let Some(node) = self.nodes.get_mut(nid)
            && let LegacyNodeKind::Element { attrs, .. } = &mut node.kind
        {
            attrs.insert(key.to_ascii_lowercase(), val.to_string());
        }
    }
    fn js_remove_attr(&mut self, nid: usize, key: &str) {
        if let Some(node) = self.nodes.get_mut(nid)
            && let LegacyNodeKind::Element { attrs, .. } = &mut node.kind
        {
            attrs.remove(&key.to_ascii_lowercase());
        }
    }
    fn js_set_inline_style(&mut self, nid: usize, prop: &str, val: &str) {
        let kebab = camel_to_kebab(prop.trim());
        if let Some(node) = self.nodes.get_mut(nid)
            && let LegacyNodeKind::Element { attrs, .. } = &mut node.kind
        {
            let prev = attrs.get("style").cloned().unwrap_or_default();
            let mut decls: Vec<String> = prev
                .split(';')
                .filter_map(|p| {
                    let pt = p.trim();
                    let (k, _) = pt.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case(&kebab) {
                        None
                    } else {
                        Some(pt.to_string())
                    }
                })
                .collect();
            if !val.trim().is_empty() {
                decls.push(format!("{kebab}:{}", val.trim()));
            }
            attrs.insert(String::from("style"), decls.join("; "));
        }
    }
    fn js_class_add(&mut self, nid: usize, cls: &str) {
        let c = cls.trim();
        if c.is_empty() {
            return;
        }
        if let Some(node) = self.nodes.get_mut(nid)
            && let LegacyNodeKind::Element { attrs, .. } = &mut node.kind
        {
            let cur = attrs.get("class").cloned().unwrap_or_default();
            let mut parts: Vec<String> = cur.split_whitespace().map(ToString::to_string).collect();
            if !parts.iter().any(|x| x == c) {
                parts.push(c.to_string());
                attrs.insert(String::from("class"), parts.join(" "));
            }
        }
    }
    fn js_class_remove(&mut self, nid: usize, cls: &str) {
        let c = cls.trim();
        if let Some(node) = self.nodes.get_mut(nid)
            && let LegacyNodeKind::Element { attrs, .. } = &mut node.kind
        {
            let cur = attrs.get("class").cloned().unwrap_or_default();
            let parts: Vec<&str> = cur.split_whitespace().filter(|&x| x != c).collect();
            attrs.insert(String::from("class"), parts.join(" "));
        }
    }
    fn js_class_toggle(&mut self, nid: usize, cls: &str) -> bool {
        if self.js_class_contains(nid, cls) {
            self.js_class_remove(nid, cls);
            false
        } else {
            self.js_class_add(nid, cls);
            true
        }
    }
    fn js_class_contains(&self, nid: usize, cls: &str) -> bool {
        self.nodes
            .get(nid)
            .and_then(|n| n.attr("class"))
            .is_some_and(|s| s.split_whitespace().any(|x| x == cls.trim()))
    }
}

impl JsDomTarget for atlas_web::DomTree {
    fn js_title(&self) -> String {
        self.title()
    }
    fn js_set_title(&mut self, title: &str) {
        if let Some(tid) = self.find_first_tag("title") {
            self.set_text_content(tid, title);
        }
    }
    fn js_body(&self) -> Option<usize> {
        self.find_first_tag("body")
    }
    fn js_head(&self) -> Option<usize> {
        self.find_first_tag("head")
    }
    fn js_get_element_by_id(&self, id: &str) -> Option<usize> {
        self.get_element_by_id(id)
    }
    fn js_query_selector(&self, sel: &str) -> Option<usize> {
        self.query_selector(sel)
    }
    fn js_query_selector_all(&self, sel: &str) -> Vec<usize> {
        self.query_selector_all(sel)
    }
    fn js_create_element(&mut self, tag: &str) -> usize {
        self.create_detached_element(tag)
    }
    fn js_append_child(&mut self, parent: usize, child: usize) {
        self.append_existing(parent, child);
    }
    fn js_remove_child(&mut self, parent: usize, child: usize) {
        self.remove_child(parent, child);
    }
    fn js_remove_node(&mut self, nid: usize) {
        self.detach_node(nid);
    }
    fn js_parent(&self, nid: usize) -> Option<usize> {
        self.nodes.get(nid).and_then(|n| n.parent)
    }
    fn js_children(&self, nid: usize) -> Vec<usize> {
        self.nodes
            .get(nid)
            .map(|n| n.children.clone())
            .unwrap_or_default()
    }
    fn js_tag(&self, nid: usize) -> Option<&str> {
        self.nodes.get(nid).and_then(|n| n.tag())
    }
    fn js_text_content(&self, nid: usize) -> String {
        self.text_content(nid)
    }
    fn js_set_text_content(&mut self, nid: usize, text: &str) {
        self.set_text_content(nid, text);
    }
    fn js_set_inner_html(&mut self, nid: usize, html: &str) {
        self.set_inner_html(nid, html);
    }
    fn js_get_attr(&self, nid: usize, key: &str) -> Option<String> {
        self.nodes
            .get(nid)
            .and_then(|n| n.attr(key))
            .map(|s| s.to_string())
    }
    fn js_set_attr(&mut self, nid: usize, key: &str, val: &str) {
        self.set_attribute(nid, key, val);
    }
    fn js_remove_attr(&mut self, nid: usize, key: &str) {
        self.remove_attribute(nid, key);
    }
    fn js_set_inline_style(&mut self, nid: usize, prop: &str, val: &str) {
        let kebab = camel_to_kebab(prop.trim());
        self.set_inline_style_prop(nid, &kebab, val);
    }
    fn js_class_add(&mut self, nid: usize, cls: &str) {
        self.add_class(nid, cls);
    }
    fn js_class_remove(&mut self, nid: usize, cls: &str) {
        self.remove_class(nid, cls);
    }
    fn js_class_toggle(&mut self, nid: usize, cls: &str) -> bool {
        self.toggle_class(nid, cls);
        self.node_has_class(nid, cls)
    }
    fn js_class_contains(&self, nid: usize, cls: &str) -> bool {
        self.node_has_class(nid, cls)
    }
}

fn camel_to_kebab(prop: &str) -> String {
    let mut out = String::with_capacity(prop.len() + 4);
    for ch in prop.chars() {
        if ch.is_ascii_uppercase() {
            if !out.is_empty() {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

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
    /// Current `Cookie` header snapshot for the active origin (`document.cookie` reads this).
    pub cookie_header: String,
    /// `Set-Cookie`-style assignments written by JS (`document.cookie = "k=v; path=/"`).
    pub pending_set_cookies: Vec<String>,
    /// URLs requested by `fetch(url)` awaiting host resolution via `/api/v1/atlas/fetch`.
    pub pending_fetches: Vec<String>,
    /// Callbacks (`(param, body)`) queued via `fetch(url).then(cb)`.
    pub fetch_callbacks: BTreeMap<String, Vec<(Option<String>, String)>>,
    /// Cached fetch responses delivered by the host.
    pub fetch_responses: BTreeMap<String, String>,
    /// Set to `true` whenever a script mutates the target DOM so callers know to re-layout.
    pub dom_dirty: bool,
    pub steps: u32,
    pub aborted: Option<String>,
    return_slot: Option<JsValue>,
    loop_break: bool,
    loop_continue: bool,
    thrown: Option<String>,
}

impl AtlasJsV2 {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear_console(&mut self) {
        self.console.clear();
    }

    /// Delivers a host-fetched response body for a pending `fetch(url)` call and runs any queued `.then` callbacks.
    pub fn deliver_fetch_response<D: JsDomTarget>(&mut self, url: &str, body: String, dom: &mut D) {
        self.fetch_responses.insert(url.to_string(), body.clone());
        if let Some(cbs) = self.fetch_callbacks.remove(url) {
            let mut resp_obj = BTreeMap::new();
            resp_obj.insert(String::from("ok"), JsValue::Bool(true));
            resp_obj.insert(String::from("status"), JsValue::Num(200.0));
            resp_obj.insert(String::from("url"), JsValue::Str(url.to_string()));
            resp_obj.insert(String::from("text"), JsValue::Str(body.clone()));
            resp_obj.insert(String::from("body"), JsValue::Str(body));
            let val = JsValue::Object(resp_obj);
            for (param, code) in cbs {
                if let Some(p) = param {
                    let prev = self.globals.insert(p.clone(), val.clone());
                    let _ = self.exec(&code, dom);
                    if let Some(old) = prev {
                        self.globals.insert(p, old);
                    } else {
                        self.globals.remove(&p);
                    }
                } else {
                    let _ = self.exec(&code, dom);
                }
            }
        }
    }

    pub fn exec<D: JsDomTarget>(&mut self, script: &str, dom: &mut D) -> JsValue {
        self.steps = 0;
        self.aborted = None;
        self.return_slot = None;
        self.loop_break = false;
        self.loop_continue = false;
        self.thrown = None;
        let last = self.exec_block(script, dom);
        if let Some(err) = self.thrown.take() {
            self.aborted = Some(err);
        }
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
    pub fn eval_console<D: JsDomTarget>(&mut self, input: &str, dom: &mut D) -> String {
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
        if self.console.len() > 120 {
            self.console.drain(0..self.console.len() - 120);
        }
        out
    }

    pub fn dispatch_event<D: JsDomTarget>(&mut self, dom_id: &str, event: &str, dom: &mut D) -> bool {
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

    fn exec_block<D: JsDomTarget>(&mut self, code: &str, dom: &mut D) -> JsValue {
        let mut last = JsValue::Undefined;
        let stmts = split_statements(code);
        for stmt in stmts {
            if !self.tick_step()
                || self.return_slot.is_some()
                || self.loop_break
                || self.loop_continue
                || self.thrown.is_some()
            {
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

    fn exec_stmt<D: JsDomTarget>(&mut self, stmt: &str, dom: &mut D) -> JsValue {
        if stmt == "break" {
            self.loop_break = true;
            return JsValue::Undefined;
        }
        if stmt == "continue" {
            self.loop_continue = true;
            return JsValue::Undefined;
        }
        if let Some(rest) = Self::strip_keyword(stmt, "throw") {
            let msg = self.eval_expr(rest.trim(), dom).to_js_string();
            self.thrown = Some(msg);
            return JsValue::Undefined;
        }
        // `try { ... } catch (e) { ... }`
        if let Some(after_try) = Self::strip_keyword(stmt, "try") {
            let at = after_try.trim();
            if let Some(bo) = at.find('{')
                && let Some(bc) = find_matching(at, bo, '{', '}')
            {
                let try_body = &at[bo + 1..bc];
                let tail = at[bc + 1..].trim();
                let res = self.exec_block(try_body, dom);
                if let Some(err_msg) = self.thrown.take() {
                    if let Some(after_catch) = Self::strip_keyword(tail, "catch") {
                        let ac = after_catch.trim();
                        let (err_var, catch_rest) = if ac.starts_with('(')
                            && let Some(pc) = find_matching(ac, 0, '(', ')')
                        {
                            (Some(ac[1..pc].trim().to_string()), ac[pc + 1..].trim())
                        } else {
                            (None, ac)
                        };
                        if let Some(cbo) = catch_rest.find('{')
                            && let Some(cbc) = find_matching(catch_rest, cbo, '{', '}')
                        {
                            let prev = err_var
                                .as_ref()
                                .and_then(|v| self.globals.insert(v.clone(), JsValue::Str(err_msg)));
                            let out = self.exec_block(&catch_rest[cbo + 1..cbc], dom);
                            if let Some(v) = err_var {
                                if let Some(old) = prev {
                                    self.globals.insert(v, old);
                                } else {
                                    self.globals.remove(&v);
                                }
                            }
                            return out;
                        }
                    }
                    return JsValue::Undefined;
                }
                return res;
            }
        }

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
                    if self.loop_continue {
                        self.loop_continue = false;
                        continue;
                    }
                    if self.loop_break {
                        self.loop_break = false;
                        break;
                    }
                    if self.return_slot.is_some() || self.aborted.is_some() || self.thrown.is_some() {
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
                    if self.loop_break {
                        self.loop_break = false;
                        break;
                    }
                    self.loop_continue = false;
                    if self.return_slot.is_some() || self.aborted.is_some() || self.thrown.is_some() {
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
            if let Some(rest) = stmt.strip_prefix(kw) {
                if let Some((lhs, rhs)) = split_assignment(rest) {
                    let val = self.eval_expr(rhs, dom);
                    self.globals.insert(lhs.trim().to_string(), val.clone());
                    return val;
                } else if is_ident(rest.trim()) {
                    self.globals.insert(rest.trim().to_string(), JsValue::Undefined);
                    return JsValue::Undefined;
                }
            }
        }

        // `x++` / `x--` / `x += expr` / `x -= expr` / `x *= expr`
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
        if let Some((lhs, rhs)) = stmt.split_once("-=") {
            let k = lhs.trim();
            let lv = self.globals.get(k).map(JsValue::to_f64).unwrap_or(0.0);
            let rv = self.eval_expr(rhs.trim(), dom).to_f64();
            let res = JsValue::Num(lv - rv);
            self.globals.insert(k.to_string(), res.clone());
            return res;
        }
        if let Some((lhs, rhs)) = stmt.split_once("*=") {
            let k = lhs.trim();
            let lv = self.globals.get(k).map(JsValue::to_f64).unwrap_or(0.0);
            let rv = self.eval_expr(rhs.trim(), dom).to_f64();
            let res = JsValue::Num(lv * rv);
            self.globals.insert(k.to_string(), res.clone());
            return res;
        }

        // Assignment (`document.cookie = ...`, `document.title = ...`, `el.textContent = ...`, `el.innerHTML = ...`, `el.style.prop = ...`, `x = expr`)
        if let Some((lhs, rhs)) = split_assignment(stmt) {
            let l = lhs.trim();
            let val = self.eval_expr(rhs.trim(), dom);
            if l == "document.cookie" {
                let raw = val.to_js_string();
                self.pending_set_cookies.push(raw.clone());
                let pair = raw.split(';').next().unwrap_or("").trim();
                if let Some((ck, _)) = pair.split_once('=') {
                    let mut parts: Vec<String> = self
                        .cookie_header
                        .split(';')
                        .map(str::trim)
                        .filter(|p| !p.is_empty() && !p.starts_with(&format!("{}=", ck.trim())))
                        .map(ToString::to_string)
                        .collect();
                    parts.push(pair.to_string());
                    self.cookie_header = parts.join("; ");
                }
                return val;
            }
            if l == "document.title" {
                dom.js_set_title(&val.to_js_string());
                self.dom_dirty = true;
                return val;
            }
            if let Some(base) = l.strip_suffix(".textContent").or_else(|| l.strip_suffix(".innerText")) {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    dom.js_set_text_content(nid, &val.to_js_string());
                    self.dom_dirty = true;
                }
                return val;
            }
            if let Some(base) = l.strip_suffix(".innerHTML") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    dom.js_set_inner_html(nid, &val.to_js_string());
                    self.dom_dirty = true;
                }
                return val;
            }
            if let Some(base) = l.strip_suffix(".className") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    dom.js_set_attr(nid, "class", &val.to_js_string());
                    self.dom_dirty = true;
                }
                return val;
            }
            if let Some(base) = l.strip_suffix(".value") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    dom.js_set_attr(nid, "value", &val.to_js_string());
                    self.dom_dirty = true;
                }
                return val;
            }
            if let Some(base) = l.strip_suffix(".id") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    dom.js_set_attr(nid, "id", &val.to_js_string());
                    self.dom_dirty = true;
                }
                return val;
            }
            if let Some((base, prop)) = l.rsplit_once(".style.") {
                if let JsValue::DomRef(nid) = self.eval_expr(base.trim(), dom) {
                    dom.js_set_inline_style(nid, prop.trim(), &val.to_js_string());
                    self.dom_dirty = true;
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

    pub fn eval_expr<D: JsDomTarget>(&mut self, expr: &str, dom: &mut D) -> JsValue {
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
        // Ternary operator `cond ? a : b`
        if let Some((qpos, cpos)) = find_top_level_ternary(e) {
            let cond = self.eval_expr(&e[..qpos], dom);
            return if cond.is_truthy() {
                self.eval_expr(&e[qpos + 1..cpos], dom)
            } else {
                self.eval_expr(&e[cpos + 1..], dom)
            };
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
                    "===" => l == r,
                    "!==" => l != r,
                    "==" => l == r || l.to_js_string() == r.to_js_string(),
                    "!=" => l != r && l.to_js_string() != r.to_js_string(),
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
        if let Some(inner) = Self::strip_keyword(e, "typeof") {
            let v = self.eval_expr(inner.trim(), dom);
            let t = match v {
                JsValue::Undefined => "undefined",
                JsValue::Null | JsValue::Object(_) | JsValue::Array(_) | JsValue::DomRef(_) => "object",
                JsValue::Bool(_) => "boolean",
                JsValue::Num(_) => "number",
                JsValue::Str(_) => "string",
                JsValue::Function { .. } => "function",
            };
            return JsValue::Str(String::from(t));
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
        // Unary minus on non-literal expression (e.g. `-x`, `-(a+b)`)
        if let Some(inner) = e.strip_prefix('-')
            && !inner.trim().is_empty()
        {
            return JsValue::Num(-self.eval_expr(inner.trim(), dom).to_f64());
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
        for (cname, is_err, prefix) in [
            ("console.log", false, ""),
            ("console.info", false, ""),
            ("console.warn", false, "[warn] "),
            ("console.error", true, "[error] "),
        ] {
            if let Some(inner) = strip_call(e, cname) {
                let args: Vec<String> = split_args(inner)
                    .into_iter()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .collect();
                let line = format!("{prefix}{}", args.join(" "));
                self.console.push(ConsoleEntry { is_error: is_err, text: line });
                return JsValue::Undefined;
            }
        }
        if strip_call(e, "console.clear").is_some() {
            self.console.clear();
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
        // `fetch(url)` or `fetch(url).then((res) => { ... })`
        if let Some(inner) = strip_call(e, "fetch") {
            let a = split_args(inner);
            if let Some(u0) = a.first() {
                let url = self.eval_expr(u0, dom).to_js_string();
                return self.start_fetch(&url);
            }
            return JsValue::Undefined;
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
        if let Some(inner) = strip_call(e, "localStorage.removeItem") {
            let k = self.eval_expr(inner, dom).to_js_string();
            self.local_storage.remove(&k);
            return JsValue::Undefined;
        }
        if let Some(inner) = strip_call(e, "JSON.stringify") {
            let v = self.eval_expr(inner, dom);
            return JsValue::Str(v.to_repr_string());
        }
        if let Some(inner) = strip_call(e, "JSON.parse") {
            let raw = self.eval_expr(inner, dom).to_js_string();
            return self.eval_expr(&raw, dom);
        }
        if let Some(inner) = strip_call(e, "Object.keys") {
            if let JsValue::Object(m) = self.eval_expr(inner, dom) {
                return JsValue::Array(m.keys().cloned().map(JsValue::Str).collect());
            }
            return JsValue::Array(Vec::new());
        }
        if let Some(inner) = strip_call(e, "Object.values") {
            if let JsValue::Object(m) = self.eval_expr(inner, dom) {
                return JsValue::Array(m.values().cloned().collect());
            }
            return JsValue::Array(Vec::new());
        }
        if let Some(inner) = strip_call(e, "Number") {
            return JsValue::Num(self.eval_expr(inner, dom).to_f64());
        }
        if let Some(inner) = strip_call(e, "String") {
            return JsValue::Str(self.eval_expr(inner, dom).to_js_string());
        }
        if let Some(inner) = strip_call(e, "Boolean") {
            return JsValue::Bool(self.eval_expr(inner, dom).is_truthy());
        }
        if let Some(inner) = strip_call(e, "parseInt") {
            let s = self.eval_expr(split_args(inner).first().copied().unwrap_or(""), dom).to_js_string();
            return JsValue::Num(s.trim().parse::<i64>().map(|v| v as f64).unwrap_or(f64::NAN));
        }
        if let Some(inner) = strip_call(e, "parseFloat") {
            let s = self.eval_expr(inner, dom).to_js_string();
            return JsValue::Num(s.trim().parse::<f64>().unwrap_or(f64::NAN));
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
            return JsValue::Num(js_floor(n));
        }
        if let Some(inner) = strip_call(e, "Math.ceil") {
            let n = self.eval_expr(inner, dom).to_f64();
            return JsValue::Num(js_ceil(n));
        }
        if let Some(inner) = strip_call(e, "Math.round") {
            let n = self.eval_expr(inner, dom).to_f64();
            return JsValue::Num(js_floor(n + 0.5));
        }
        if let Some(inner) = strip_call(e, "Math.sqrt") {
            let n = self.eval_expr(inner, dom).to_f64();
            return JsValue::Num(js_sqrt(n));
        }
        if let Some(inner) = strip_call(e, "Math.pow") {
            let a = split_args(inner);
            if a.len() >= 2 {
                let b = self.eval_expr(a[0], dom).to_f64();
                let exp = self.eval_expr(a[1], dom).to_f64();
                return JsValue::Num(js_pow_int(b, exp as i32));
            }
            return JsValue::Num(f64::NAN);
        }
        if let Some(inner) = strip_call(e, "Math.abs") {
            return JsValue::Num(self.eval_expr(inner, dom).to_f64().abs());
        }
        // DOM Document API
        if e == "document.title" {
            return JsValue::Str(dom.js_title());
        }
        if e == "document.cookie" {
            return JsValue::Str(self.cookie_header.clone());
        }
        if e == "document.body" {
            return dom.js_body().map(JsValue::DomRef).unwrap_or(JsValue::Null);
        }
        if e == "document.head" {
            return dom.js_head().map(JsValue::DomRef).unwrap_or(JsValue::Null);
        }
        if let Some(inner) = strip_call(e, "document.getElementById") {
            let id = self.eval_expr(inner, dom).to_js_string();
            return dom
                .js_get_element_by_id(&id)
                .map(JsValue::DomRef)
                .unwrap_or(JsValue::Null);
        }
        if let Some(inner) = strip_call(e, "document.querySelector") {
            let sel = self.eval_expr(inner, dom).to_js_string();
            return dom
                .js_query_selector(&sel)
                .map(JsValue::DomRef)
                .unwrap_or(JsValue::Null);
        }
        if let Some(inner) = strip_call(e, "document.querySelectorAll") {
            let sel = self.eval_expr(inner, dom).to_js_string();
            let nodes = dom
                .js_query_selector_all(&sel)
                .into_iter()
                .map(JsValue::DomRef)
                .collect();
            return JsValue::Array(nodes);
        }
        if let Some(inner) = strip_call(e, "document.createElement") {
            let tag = self.eval_expr(inner, dom).to_js_string().to_ascii_lowercase();
            let id = dom.js_create_element(&tag);
            self.dom_dirty = true;
            return JsValue::DomRef(id);
        }

        // Method call on target (`obj.method(args)` or `el.classList.add(cls)`)
        if e.ends_with(')')
            && let Some(po) = find_call_open_paren(e)
        {
            let callee = e[..po].trim();
            let arg_str = &e[po + 1..e.len() - 1];
            // Intercept `el.classList.add/remove/toggle/contains(...)`
            if let Some((before_cl, cl_method)) = split_last_dot(callee)
                && let Some(el_src) = before_cl.strip_suffix(".classList")
                && let JsValue::DomRef(nid) = self.eval_expr(el_src.trim(), dom)
            {
                let args = split_args(arg_str);
                let cls = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_default();
                return match cl_method {
                    "add" => {
                        dom.js_class_add(nid, &cls);
                        self.dom_dirty = true;
                        JsValue::Undefined
                    }
                    "remove" => {
                        dom.js_class_remove(nid, &cls);
                        self.dom_dirty = true;
                        JsValue::Undefined
                    }
                    "toggle" => {
                        let present = dom.js_class_toggle(nid, &cls);
                        self.dom_dirty = true;
                        JsValue::Bool(present)
                    }
                    "contains" => JsValue::Bool(dom.js_class_contains(nid, &cls)),
                    _ => JsValue::Undefined,
                };
            }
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
                return self.invoke_function(&params, &body, &args, dom);
            }
        }

        // Property access (`x.length`, `el.textContent`, `obj.key`)
        if let Some((recv_src, prop)) = split_last_dot(e) {
            let recv = self.eval_expr(recv_src, dom);
            return match (recv, prop) {
                (JsValue::Str(s), "length") => JsValue::Num(s.chars().count() as f64),
                (JsValue::Array(a), "length") => JsValue::Num(a.len() as f64),
                (JsValue::Object(m), k) => m.get(k).cloned().unwrap_or(JsValue::Undefined),
                (JsValue::DomRef(nid), "textContent" | "innerText") => JsValue::Str(dom.js_text_content(nid)),
                (JsValue::DomRef(nid), "tagName") => JsValue::Str(
                    dom.js_tag(nid).unwrap_or("").to_ascii_uppercase(),
                ),
                (JsValue::DomRef(nid), "id") => {
                    JsValue::Str(dom.js_get_attr(nid, "id").unwrap_or_default())
                }
                (JsValue::DomRef(nid), "className") => {
                    JsValue::Str(dom.js_get_attr(nid, "class").unwrap_or_default())
                }
                (JsValue::DomRef(nid), "value") => {
                    JsValue::Str(dom.js_get_attr(nid, "value").unwrap_or_default())
                }
                (JsValue::DomRef(nid), "parentElement" | "parentNode") => {
                    dom.js_parent(nid).map(JsValue::DomRef).unwrap_or(JsValue::Null)
                }
                (JsValue::DomRef(nid), "children") => {
                    JsValue::Array(dom.js_children(nid).into_iter().map(JsValue::DomRef).collect())
                }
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
                JsValue::Str(s) => s
                    .chars()
                    .nth(idx.to_f64() as usize)
                    .map(|c| JsValue::Str(c.to_string()))
                    .unwrap_or(JsValue::Undefined),
                _ => JsValue::Undefined,
            };
        }

        self.globals.get(e).cloned().unwrap_or(JsValue::Undefined)
    }

    fn start_fetch(&mut self, url: &str) -> JsValue {
        let mut obj = BTreeMap::new();
        obj.insert(String::from("__fetch_url"), JsValue::Str(url.to_string()));
        if let Some(body) = self.fetch_responses.get(url).cloned() {
            obj.insert(String::from("ok"), JsValue::Bool(true));
            obj.insert(String::from("status"), JsValue::Num(200.0));
            obj.insert(String::from("text"), JsValue::Str(body.clone()));
            obj.insert(String::from("body"), JsValue::Str(body));
        } else {
            obj.insert(String::from("ok"), JsValue::Bool(false));
            obj.insert(String::from("pending"), JsValue::Bool(true));
            if !self.pending_fetches.iter().any(|u| u == url) && self.pending_fetches.len() < 16 {
                self.pending_fetches.push(url.to_string());
            }
        }
        JsValue::Object(obj)
    }

    fn invoke_function<D: JsDomTarget>(
        &mut self,
        params: &[String],
        body: &str,
        args: &[JsValue],
        dom: &mut D,
    ) -> JsValue {
        let saved = self.globals.clone();
        for (i, p) in params.iter().enumerate() {
            let v = args.get(i).cloned().unwrap_or(JsValue::Undefined);
            self.globals.insert(p.clone(), v);
        }
        let prev_ret = self.return_slot.take();
        let out = self.exec_block(body, dom);
        self.return_slot = prev_ret;
        for p in params {
            if let Some(old) = saved.get(p) {
                self.globals.insert(p.clone(), old.clone());
            } else {
                self.globals.remove(p);
            }
        }
        out
    }

    fn call_method<D: JsDomTarget>(
        &mut self,
        recv_src: &str,
        recv: JsValue,
        method: &str,
        arg_str: &str,
        dom: &mut D,
    ) -> JsValue {
        let args = split_args(arg_str);
        match (recv, method) {
            (JsValue::Object(ref map), "then") if map.contains_key("__fetch_url") => {
                if let Some(JsValue::Str(url)) = map.get("__fetch_url")
                    && let Some(cb_src) = args.first()
                {
                    let cb_val = self.eval_expr(cb_src, dom);
                    if let JsValue::Function { params, body } = cb_val {
                        if let Some(cached) = self.fetch_responses.get(url).cloned() {
                            let mut ro = BTreeMap::new();
                            ro.insert(String::from("ok"), JsValue::Bool(true));
                            ro.insert(String::from("status"), JsValue::Num(200.0));
                            ro.insert(String::from("url"), JsValue::Str(url.clone()));
                            ro.insert(String::from("text"), JsValue::Str(cached.clone()));
                            ro.insert(String::from("body"), JsValue::Str(cached));
                            return self.invoke_function(&params, &body, &[JsValue::Object(ro)], dom);
                        } else {
                            self.fetch_callbacks
                                .entry(url.clone())
                                .or_default()
                                .push((params.first().cloned(), body));
                        }
                    }
                }
                JsValue::Undefined
            }
            (JsValue::Object(ref map), "text") if map.contains_key("text") => {
                map.get("text").cloned().unwrap_or(JsValue::Str(String::new()))
            }
            (JsValue::Object(ref map), "json") if map.contains_key("text") => {
                let raw = map.get("text").map(JsValue::to_js_string).unwrap_or_default();
                self.eval_expr(&raw, dom)
            }
            (JsValue::DomRef(pid), "appendChild") => {
                if let Some(a0) = args.first()
                    && let JsValue::DomRef(cid) = self.eval_expr(a0, dom)
                {
                    dom.js_append_child(pid, cid);
                    self.dom_dirty = true;
                    return JsValue::DomRef(cid);
                }
                JsValue::Undefined
            }
            (JsValue::DomRef(pid), "removeChild") => {
                if let Some(a0) = args.first()
                    && let JsValue::DomRef(cid) = self.eval_expr(a0, dom)
                {
                    dom.js_remove_child(pid, cid);
                    self.dom_dirty = true;
                    return JsValue::DomRef(cid);
                }
                JsValue::Undefined
            }
            (JsValue::DomRef(nid), "remove") => {
                dom.js_remove_node(nid);
                self.dom_dirty = true;
                JsValue::Undefined
            }
            (JsValue::DomRef(nid), "setAttribute") => {
                if args.len() >= 2 {
                    let k = self.eval_expr(args[0], dom).to_js_string();
                    let v = self.eval_expr(args[1], dom).to_js_string();
                    dom.js_set_attr(nid, &k, &v);
                    self.dom_dirty = true;
                }
                JsValue::Undefined
            }
            (JsValue::DomRef(nid), "removeAttribute") => {
                if let Some(a0) = args.first() {
                    let k = self.eval_expr(a0, dom).to_js_string();
                    dom.js_remove_attr(nid, &k);
                    self.dom_dirty = true;
                }
                JsValue::Undefined
            }
            (JsValue::DomRef(nid), "getAttribute") => {
                if let Some(a0) = args.first() {
                    let k = self.eval_expr(a0, dom).to_js_string();
                    return dom
                        .js_get_attr(nid, &k)
                        .map(JsValue::Str)
                        .unwrap_or(JsValue::Null);
                }
                JsValue::Null
            }
            (JsValue::DomRef(nid), "addEventListener") => {
                if args.len() >= 2 {
                    let ev = self.eval_expr(args[0], dom).to_js_string();
                    let dom_id = dom
                        .js_get_attr(nid, "id")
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
            (JsValue::DomRef(nid), "click") => {
                let dom_id = dom
                    .js_get_attr(nid, "id")
                    .unwrap_or_else(|| format!("__node_{nid}"));
                let _ = self.dispatch_event(&dom_id, "click", dom);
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
            (JsValue::Array(mut arr), "pop") => {
                let popped = arr.pop().unwrap_or(JsValue::Undefined);
                if is_ident(recv_src) {
                    self.globals.insert(recv_src.to_string(), JsValue::Array(arr));
                }
                popped
            }
            (JsValue::Array(arr), "join") => {
                let sep = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_else(|| String::from(","));
                let parts: Vec<String> = arr.iter().map(JsValue::to_js_string).collect();
                JsValue::Str(parts.join(&sep))
            }
            (JsValue::Array(arr), "includes") => {
                let target = args
                    .first()
                    .map(|a| self.eval_expr(a, dom))
                    .unwrap_or(JsValue::Undefined);
                JsValue::Bool(arr.contains(&target))
            }
            (JsValue::Array(arr), "indexOf") => {
                let target = args
                    .first()
                    .map(|a| self.eval_expr(a, dom))
                    .unwrap_or(JsValue::Undefined);
                let idx = arr
                    .iter()
                    .position(|x| *x == target)
                    .map(|i| i as f64)
                    .unwrap_or(-1.0);
                JsValue::Num(idx)
            }
            (JsValue::Array(arr), "slice") => {
                let len = arr.len() as i64;
                let s_raw = args.first().map(|a| self.eval_expr(a, dom).to_f64() as i64).unwrap_or(0);
                let e_raw = args.get(1).map(|a| self.eval_expr(a, dom).to_f64() as i64).unwrap_or(len);
                let s = (if s_raw < 0 { len + s_raw } else { s_raw }).clamp(0, len) as usize;
                let e = (if e_raw < 0 { len + e_raw } else { e_raw }).clamp(s as i64, len) as usize;
                JsValue::Array(arr[s..e].to_vec())
            }
            (JsValue::Array(arr), "map") => {
                if let Some(cb_src) = args.first()
                    && let JsValue::Function { params, body } = self.eval_expr(cb_src, dom)
                {
                    let mut out = Vec::with_capacity(arr.len());
                    for (idx, item) in arr.into_iter().enumerate() {
                        if !self.tick_step() {
                            break;
                        }
                        out.push(self.invoke_function(&params, &body, &[item, JsValue::Num(idx as f64)], dom));
                    }
                    return JsValue::Array(out);
                }
                JsValue::Array(Vec::new())
            }
            (JsValue::Array(arr), "filter") => {
                if let Some(cb_src) = args.first()
                    && let JsValue::Function { params, body } = self.eval_expr(cb_src, dom)
                {
                    let mut out = Vec::new();
                    for (idx, item) in arr.into_iter().enumerate() {
                        if !self.tick_step() {
                            break;
                        }
                        let keep = self
                            .invoke_function(&params, &body, &[item.clone(), JsValue::Num(idx as f64)], dom)
                            .is_truthy();
                        if keep {
                            out.push(item);
                        }
                    }
                    return JsValue::Array(out);
                }
                JsValue::Array(Vec::new())
            }
            (JsValue::Array(arr), "forEach") => {
                if let Some(cb_src) = args.first()
                    && let JsValue::Function { params, body } = self.eval_expr(cb_src, dom)
                {
                    for (idx, item) in arr.into_iter().enumerate() {
                        if !self.tick_step() {
                            break;
                        }
                        let _ = self.invoke_function(&params, &body, &[item, JsValue::Num(idx as f64)], dom);
                    }
                }
                JsValue::Undefined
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
            (JsValue::Str(s), "startsWith") => {
                let sub = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_default();
                JsValue::Bool(s.starts_with(&sub))
            }
            (JsValue::Str(s), "endsWith") => {
                let sub = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_default();
                JsValue::Bool(s.ends_with(&sub))
            }
            (JsValue::Str(s), "indexOf") => {
                let sub = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_default();
                let pos = s.find(&sub).map(|i| i as f64).unwrap_or(-1.0);
                JsValue::Num(pos)
            }
            (JsValue::Str(s), "split") => {
                let sep = args
                    .first()
                    .map(|a| self.eval_expr(a, dom).to_js_string())
                    .unwrap_or_default();
                let parts: Vec<JsValue> = if sep.is_empty() {
                    s.chars().map(|c| JsValue::Str(c.to_string())).collect()
                } else {
                    s.split(&sep).map(|p| JsValue::Str(p.to_string())).collect()
                };
                JsValue::Array(parts)
            }
            (JsValue::Str(s), "replace") => {
                if args.len() >= 2 {
                    let from = self.eval_expr(args[0], dom).to_js_string();
                    let to = self.eval_expr(args[1], dom).to_js_string();
                    return JsValue::Str(s.replacen(&from, &to, 1));
                }
                JsValue::Str(s)
            }
            (JsValue::Str(s), "replaceAll") => {
                if args.len() >= 2 {
                    let from = self.eval_expr(args[0], dom).to_js_string();
                    let to = self.eval_expr(args[1], dom).to_js_string();
                    return JsValue::Str(s.replace(&from, &to));
                }
                JsValue::Str(s)
            }
            (JsValue::Str(s), "slice") => {
                let chars: Vec<char> = s.chars().collect();
                let len = chars.len() as i64;
                let s_raw = args.first().map(|a| self.eval_expr(a, dom).to_f64() as i64).unwrap_or(0);
                let e_raw = args.get(1).map(|a| self.eval_expr(a, dom).to_f64() as i64).unwrap_or(len);
                let st = (if s_raw < 0 { len + s_raw } else { s_raw }).clamp(0, len) as usize;
                let en = (if e_raw < 0 { len + e_raw } else { e_raw }).clamp(st as i64, len) as usize;
                JsValue::Str(chars[st..en].iter().collect())
            }
            _ => JsValue::Undefined,
        }
    }

    fn eval_template_literal<D: JsDomTarget>(&mut self, raw: &str, dom: &mut D) -> String {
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

fn append_fragment_children(dst: &mut LegacyDomTree, dst_parent: usize, src: &LegacyDomTree, src_node: usize) {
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

fn js_floor(n: f64) -> f64 {
    if !n.is_finite() {
        return n;
    }
    let i = n as i64;
    if (i as f64) > n { (i - 1) as f64 } else { i as f64 }
}

fn js_ceil(n: f64) -> f64 {
    if !n.is_finite() {
        return n;
    }
    let i = n as i64;
    if (i as f64) < n { (i + 1) as f64 } else { i as f64 }
}

fn js_sqrt(n: f64) -> f64 {
    if n < 0.0 || n.is_nan() {
        return f64::NAN;
    }
    if n == 0.0 || !n.is_finite() {
        return n;
    }
    let mut x = if n > 1.0 { n * 0.5 } else { 1.0 };
    for _ in 0..24 {
        x = 0.5 * (x + n / x);
    }
    x
}

fn js_pow_int(base: f64, exp: i32) -> f64 {
    if exp == 0 {
        return 1.0;
    }
    let neg = exp < 0;
    let mut e = exp.unsigned_abs();
    let mut b = base;
    let mut acc = 1.0;
    while e > 0 {
        if e & 1 == 1 {
            acc *= b;
        }
        b *= b;
        e >>= 1;
    }
    if neg { 1.0 / acc } else { acc }
}

fn find_top_level_ternary(s: &str) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut q_pos: Option<usize> = None;
    let mut nested_q = 0i32;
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
            '?' if depth == 0 => {
                if q_pos.is_none() {
                    q_pos = Some(idx);
                } else {
                    nested_q += 1;
                }
            }
            ':' if depth == 0 => {
                if let Some(qp) = q_pos {
                    if nested_q == 0 {
                        return Some((qp, idx));
                    } else {
                        nested_q -= 1;
                    }
                }
            }
            _ => {}
        }
    }
    None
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
                    // Check if followed by `else` or `catch`
                    let after = code[i + clen..].trim_start();
                    if !after.starts_with("else") && !after.starts_with("catch") {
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
    use alloc::vec;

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

    #[test]
    fn atlas_js_v2_mutates_live_atlas_web_dom_cookies_fetch_and_es2023() {
        let mut dom = atlas_web::parse_html5(
            "<html><head><title>WebDOM</title></head><body><div id='app' class='box'>Hello</div></body></html>",
        );
        let mut vm = AtlasJsV2::new();
        vm.cookie_header = String::from("theme=dark");
        let script = r#"
            let app = document.getElementById('app');
            app.classList.add('active');
            app.style.backgroundColor = '#1e293b';
            app.textContent = 'Updated:' + document.cookie;
            document.cookie = 'session=ok; path=/';
            let nums = [1, 2, 3, 4];
            let doubled = nums.filter(x => x > 1).map(x => x * 2);
            let caught = '';
            try { throw 'boom'; } catch (e) { caught = e; }
            fetch('https://example.org/api').then(r => { console.log('got:' + r.text); });
            doubled.join('-') + ':' + caught
        "#;
        let out = vm.exec(script, &mut dom);
        assert!(vm.aborted.is_none(), "aborted: {:?}", vm.aborted);
        assert_eq!(out, JsValue::Str(String::from("4-6-8:boom")));
        assert!(vm.dom_dirty);
        let app_id = dom.get_element_by_id("app").unwrap();
        assert!(dom.node_has_class(app_id, "active"));
        assert_eq!(dom.text_content(app_id), "Updated:theme=dark");
        assert!(dom.nodes[app_id].attr("style").unwrap_or("").contains("background-color:#1e293b"));
        assert_eq!(vm.pending_set_cookies, vec![String::from("session=ok; path=/")]);
        assert_eq!(vm.pending_fetches, vec![String::from("https://example.org/api")]);

        // Deliver async fetch response -> triggers queued `.then` callback!
        vm.deliver_fetch_response("https://example.org/api", String::from("OK-200"), &mut dom);
        assert!(vm.console.iter().any(|c| c.text == "got:OK-200"));
    }
}
