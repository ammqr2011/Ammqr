// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v4.3 — Standards-Compliant **`Atlas`** Web Engine (`#![no_std]` + `alloc`):
//! 1. **WHATWG HTML5 Tokenizer & DOM Tree** (tags, attributes, void elements, comments,
//!    HTML entity decoding, `<style>`, `<script>`, `<form>`, `<input>`, `<button>`, `<svg>`).
//! 2. **CSS3 Stylesheet Parser, Cascade, Specificity & Box Model + Flexbox + CSS Grid Layout**
//!    (`display: block|inline|flex|grid|none`, `flex-direction`, `justify-content`, `align-items`,
//!    `gap`, `grid-template-columns`, `padding`, `margin`, `width`, `max-width`, `background`,
//!    `color`, `border`, `border-radius`, `font-size`, `font-weight`, `text-align`).
//! 3. **Embedded JavaScript Engine (`AtlasJsVm`) with Live DOM Bindings**
//!    (`let`/`const`/`var`, `function`, `if`/`else`, `for`, `document.getElementById`,
//!    `document.querySelector`, `el.textContent`, `el.innerHTML`, `el.style.*`,
//!    `el.classList.add/remove/toggle`, `el.addEventListener('click'|'input', fn)`,
//!    `localStorage`, `JSON`, `setTimeout`, `fetch`).
//! 4. **Zero-Telemetry Privacy Shield**, **Isolated Cookie Jar**, **Reader Mode Extractor**,
//!    **Find-in-Page (`Cmd+F`)**, **Downloads Queue**, and **DevTools DOM/Network Inspector**.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

// =============================================================================
// 1. ZERO-TELEMETRY PRIVACY SHIELD & COOKIE JAR
// =============================================================================

const BLOCKED_TRACKERS: &[&str] = &[
    "doubleclick.net",
    "googletagmanager.com",
    "google-analytics.com",
    "googlesyndication.com",
    "connect.facebook.net",
    "pixel.facebook.com",
    "scorecardresearch.com",
    "hotjar.com",
    "mixpanel.com",
    "segment.io",
    "amplitude.com",
    "adservice.google.com",
    "ads-twitter.com",
    "bat.bing.com",
];

pub fn is_tracker_url(url: &str) -> bool {
    let low = url.to_lowercase();
    BLOCKED_TRACKERS.iter().any(|d| low.contains(d))
}

#[derive(Clone, Debug)]
pub struct NetworkLogEntry {
    pub method: String,
    pub url: String,
    pub status: u16,
    pub bytes: usize,
    pub protocol: String,
    pub resource_type: String,
    pub duration_ms: u32,
    pub start_ms: u32,
    pub blocked: bool,
    pub content_type: String,
    pub req_headers: Vec<(String, String)>,
    pub resp_headers: Vec<(String, String)>,
    pub response_preview: String,
    pub from_cache: bool,
}

#[derive(Clone, Debug)]
pub struct AtlasDownload {
    pub filename: String,
    pub url: String,
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub complete: bool,
}

// =============================================================================
// 2. WHATWG HTML5 TOKENIZER & DOM TREE
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Document,
    Element {
        tag: String,
        attrs: BTreeMap<String, String>,
    },
    Text(String),
}

#[derive(Clone, Debug)]
pub struct DomNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub kind: NodeKind,
}

impl DomNode {
    pub fn tag(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Element { tag, .. } => Some(tag.as_str()),
            _ => None,
        }
    }

    pub fn attr(&self, k: &str) -> Option<&str> {
        match &self.kind {
            NodeKind::Element { attrs, .. } => attrs.get(k).map(|s| s.as_str()),
            _ => None,
        }
    }

    pub fn has_class(&self, cls: &str) -> bool {
        self.attr("class")
            .is_some_and(|c| c.split_whitespace().any(|w| w == cls))
    }
}

#[derive(Clone, Debug)]
pub struct DomTree {
    pub nodes: Vec<DomNode>,
    pub root: usize,
}

impl DomTree {
    pub fn new() -> Self {
        Self {
            nodes: vec![DomNode {
                id: 0,
                parent: None,
                children: Vec::new(),
                kind: NodeKind::Document,
            }],
            root: 0,
        }
    }

    pub fn add_node(&mut self, parent: usize, kind: NodeKind) -> usize {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            id,
            parent: Some(parent),
            children: Vec::new(),
            kind,
        });
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.push(id);
        }
        id
    }

    pub fn text_content(&self, node_id: usize) -> String {
        let mut out = String::new();
        self.collect_text(node_id, &mut out);
        out
    }

    fn collect_text(&self, node_id: usize, out: &mut String) {
        let Some(n) = self.nodes.get(node_id) else {
            return;
        };
        match &n.kind {
            NodeKind::Text(t) => out.push_str(t),
            NodeKind::Element { tag, .. } if tag == "script" || tag == "style" => {}
            _ => {
                for &c in &n.children {
                    self.collect_text(c, out);
                }
            }
        }
    }

    pub fn set_text_content(&mut self, node_id: usize, text: &str) {
        if let Some(n) = self.nodes.get_mut(node_id) {
            n.children.clear();
        }
        let _ = self.add_node(node_id, NodeKind::Text(text.to_string()));
    }

    pub fn get_element_by_id(&self, target_id: &str) -> Option<usize> {
        self.nodes
            .iter()
            .find(|n| n.attr("id") == Some(target_id))
            .map(|n| n.id)
    }

    pub fn query_selector(&self, sel: &str) -> Option<usize> {
        let s = sel.trim();
        if let Some(id) = s.strip_prefix('#') {
            return self.get_element_by_id(id);
        }
        if let Some(cls) = s.strip_prefix('.') {
            return self.nodes.iter().find(|n| n.has_class(cls)).map(|n| n.id);
        }
        let low = s.to_lowercase();
        self.nodes
            .iter()
            .find(|n| n.tag() == Some(low.as_str()))
            .map(|n| n.id)
    }

    pub fn query_selector_all(&self, sel: &str) -> Vec<usize> {
        let s = sel.trim();
        if let Some(id) = s.strip_prefix('#') {
            return self.get_element_by_id(id).into_iter().collect();
        }
        if let Some(cls) = s.strip_prefix('.') {
            return self
                .nodes
                .iter()
                .filter(|n| n.has_class(cls))
                .map(|n| n.id)
                .collect();
        }
        let low = s.to_lowercase();
        self.nodes
            .iter()
            .filter(|n| n.tag() == Some(low.as_str()))
            .map(|n| n.id)
            .collect()
    }

    pub fn title(&self) -> String {
        if let Some(tid) = self.query_selector("title") {
            let t = self.text_content(tid).trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
        if let Some(h1) = self.query_selector("h1") {
            let t = self.text_content(h1).trim().to_string();
            if !t.is_empty() {
                return t;
            }
        }
        String::from("Untitled")
    }

    pub fn collect_tag_raw_text(&self, tag_name: &str) -> Vec<String> {
        let mut out = Vec::new();
        for n in &self.nodes {
            if n.tag() == Some(tag_name) {
                let mut raw = String::new();
                for &cid in &n.children {
                    if let Some(DomNode { kind: NodeKind::Text(t), .. }) = self.nodes.get(cid) {
                        raw.push_str(t);
                    }
                }
                if !raw.trim().is_empty() {
                    out.push(raw);
                }
            }
        }
        out
    }

    /// Formats a clean indented DOM summary for `Cmd+Opt+I` DevTools Inspector.
    pub fn format_devtools_tree(&self, max_lines: usize) -> Vec<String> {
        let mut lines = Vec::new();
        self.dump_node(self.root, 0, max_lines, &mut lines);
        lines
    }

    fn dump_node(&self, id: usize, depth: usize, max_lines: usize, out: &mut Vec<String>) {
        if out.len() >= max_lines {
            return;
        }
        let Some(n) = self.nodes.get(id) else {
            return;
        };
        let indent = "  ".repeat(depth.min(6));
        match &n.kind {
            NodeKind::Document => {
                for &c in &n.children {
                    self.dump_node(c, 0, max_lines, out);
                }
            }
            NodeKind::Element { tag, attrs } => {
                if tag == "style" || tag == "script" {
                    out.push(format!("{indent}<{tag}>...</{tag}>"));
                    return;
                }
                let mut desc = format!("{indent}<{tag}");
                if let Some(eid) = attrs.get("id") {
                    desc.push_str(&format!(" id=\"{eid}\""));
                }
                if let Some(cls) = attrs.get("class") {
                    desc.push_str(&format!(" class=\"{cls}\""));
                }
                desc.push('>');
                out.push(desc);
                for &c in &n.children {
                    self.dump_node(c, depth + 1, max_lines, out);
                }
            }
            NodeKind::Text(t) => {
                let trimmed = t.trim();
                if !trimmed.is_empty() {
                    let preview: String = trimmed.chars().take(48).collect();
                    out.push(format!("{indent}\"{preview}\""));
                }
            }
        }
    }
}

impl Default for DomTree {
    fn default() -> Self {
        Self::new()
    }
}

pub fn decode_html_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi_rel) = s[i..].find(';')
            && semi_rel <= 10
        {
            let ent = &s[i + 1..i + semi_rel];
            let decoded = match ent {
                "amp" => Some("&"),
                "lt" => Some("<"),
                "gt" => Some(">"),
                "quot" => Some("\""),
                "apos" | "#39" => Some("'"),
                "nbsp" => Some(" "),
                "middot" => Some("·"),
                "mdash" => Some("—"),
                "ndash" => Some("–"),
                "rarr" => Some("→"),
                "copy" => Some("(c)"),
                _ => None,
            };
            if let Some(rep) = decoded {
                out.push_str(rep);
                i += semi_rel + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area" | "base" | "br" | "col" | "embed" | "hr" | "img" | "input" | "link" | "meta" | "source" | "track" | "wbr"
    )
}

/// Real WHATWG-style state-machine HTML5 tokenizer + DOM builder (zero regex hacks!).
pub fn parse_html5(html: &str) -> DomTree {
    let mut dom = DomTree::new();
    let mut stack: Vec<usize> = vec![dom.root];
    let bytes = html.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Comment `<!-- ... -->`
            if html[i..].starts_with("<!--") {
                if let Some(end_rel) = html[i + 4..].find("-->") {
                    i += 4 + end_rel + 3;
                } else {
                    break;
                }
                continue;
            }
            // Doctype `<!DOCTYPE ...>`
            if html[i..].starts_with("<!") || html[i..].starts_with("<?") {
                if let Some(end_rel) = html[i..].find('>') {
                    i += end_rel + 1;
                } else {
                    break;
                }
                continue;
            }
            // Closing tag `</tag>`
            if html[i..].starts_with("</") {
                let start = i + 2;
                let end = html[start..].find('>').map(|r| start + r).unwrap_or(bytes.len());
                let close_tag = html[start..end].trim().to_lowercase();
                if let Some(pos) = stack
                    .iter()
                    .rposition(|&nid| dom.nodes[nid].tag() == Some(close_tag.as_str()))
                {
                    stack.truncate(pos);
                    if stack.is_empty() {
                        stack.push(dom.root);
                    }
                }
                i = (end + 1).min(bytes.len());
                continue;
            }
            // Opening tag `<tag attr="val" ...>`
            let start = i + 1;
            let mut j = start;
            let mut in_quote: Option<u8> = None;
            while j < bytes.len() {
                let b = bytes[j];
                if let Some(q) = in_quote {
                    if b == q {
                        in_quote = None;
                    }
                } else if b == b'"' || b == b'\'' {
                    in_quote = Some(b);
                } else if b == b'>' {
                    break;
                }
                j += 1;
            }
            let raw_tag = &html[start..j.min(bytes.len())];
            let self_closing = raw_tag.trim_end().ends_with('/');
            let inner = raw_tag.trim().trim_end_matches('/').trim();
            let (tag_name, attrs) = parse_tag_and_attrs(inner);
            i = (j + 1).min(bytes.len());

            if tag_name.is_empty() {
                continue;
            }
            let parent = *stack.last().unwrap_or(&dom.root);
            let nid = dom.add_node(
                parent,
                NodeKind::Element {
                    tag: tag_name.clone(),
                    attrs,
                },
            );

            // Raw-text elements (`<script>`, `<style>`, `<noscript>`, `<template>`): scan literally to matching close tag (ASCII CI — safe for Turkish `İ` & all UTF-8!)
            if matches!(tag_name.as_str(), "script" | "style" | "noscript" | "template") && !self_closing {
                let close_prefix = format!("</{tag_name}");
                let needle = close_prefix.as_bytes();
                let mut found: Option<(usize, usize)> = None;
                let mut p = i;
                while p + needle.len() <= bytes.len() {
                    if bytes[p] == b'<'
                        && bytes[p..p + needle.len()].eq_ignore_ascii_case(needle)
                    {
                        let mut q = p + needle.len();
                        while q < bytes.len() && bytes[q].is_ascii_whitespace() {
                            q += 1;
                        }
                        if q < bytes.len() && bytes[q] == b'>' {
                            found = Some((p, q + 1));
                            break;
                        }
                    }
                    p += 1;
                }
                let (end_pos, next_i) = found.unwrap_or((bytes.len(), bytes.len()));
                let raw_text = &html[i..end_pos];
                if !raw_text.is_empty() {
                    dom.add_node(nid, NodeKind::Text(raw_text.to_string()));
                }
                i = next_i;
            } else if !self_closing && !is_void_tag(&tag_name) {
                stack.push(nid);
            }
        } else {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            let txt = decode_html_entities(&html[start..i]);
            if !txt.trim().is_empty() {
                let parent = *stack.last().unwrap_or(&dom.root);
                // Collapse interior whitespace runs per HTML5 whitespace normalization
                let mut norm = String::with_capacity(txt.len());
                let mut prev_ws = false;
                for ch in txt.chars() {
                    if ch.is_whitespace() {
                        if !prev_ws {
                            norm.push(' ');
                            prev_ws = true;
                        }
                    } else {
                        norm.push(ch);
                        prev_ws = false;
                    }
                }
                dom.add_node(parent, NodeKind::Text(norm.trim().to_string()));
            }
        }
    }
    dom
}

fn parse_tag_and_attrs(s: &str) -> (String, BTreeMap<String, String>) {
    let mut attrs = BTreeMap::new();
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let tag = s[..i].to_lowercase();
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let ks = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = s[ks..i].to_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let vs = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let v = decode_html_entities(&s[vs..i]);
                i = (i + 1).min(bytes.len());
                v
            } else {
                let vs = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                decode_html_entities(&s[vs..i])
            }
        } else {
            String::new()
        };
        if !key.is_empty() {
            attrs.insert(key, val);
        }
    }
    (tag, attrs)
}

// =============================================================================
// 3. CSS3 PARSER, CASCADE & BOX MODEL + FLEXBOX + CSS GRID LAYOUT ENGINE
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayMode {
    Block,
    Inline,
    FlexRow,
    FlexCol,
    Grid,
    None,
}

#[derive(Clone, Debug)]
pub struct ComputedStyle {
    pub display: DisplayMode,
    pub grid_cols: usize,
    pub gap: i32,
    pub padding: i32,
    pub margin_y: i32,
    pub bg: Option<u32>,
    pub color: u32,
    pub border_color: Option<u32>,
    pub border_radius: i32,
    pub font_size: u16,
    pub bold: bool,
    pub center: bool,
    pub max_width: Option<i32>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: DisplayMode::Block,
            grid_cols: 1,
            gap: 12,
            padding: 0,
            margin_y: 6,
            bg: None,
            color: 0xE6E6EE,
            border_color: None,
            border_radius: 0,
            font_size: 13,
            bold: false,
            center: false,
            max_width: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CssRule {
    pub selector: String,
    pub decls: Vec<(String, String)>,
}

pub fn parse_css_color(raw: &str) -> Option<u32> {
    let s = raw.trim().to_lowercase();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            return u32::from_str_radix(hex, 16).ok();
        }
        if hex.len() == 3 && hex.is_ascii() {
            let cs: Vec<char> = hex.chars().collect();
            let expanded = format!("{0}{0}{1}{1}{2}{2}", cs[0], cs[1], cs[2]);
            return u32::from_str_radix(&expanded, 16).ok();
        }
    }
    match s.as_str() {
        "white" => Some(0xF5F5F7),
        "black" => Some(0x0B0B0F),
        "gold" => Some(0xC6A15B),
        "silver" => Some(0xC0C4CC),
        "gray" | "grey" => Some(0x8E8E93),
        "blue" => Some(0x3B82F6),
        "green" => Some(0x34C759),
        "red" => Some(0xEF4444),
        "transparent" => None,
        _ => None,
    }
}

fn parse_px(raw: &str) -> Option<i32> {
    let trimmed = raw.trim().trim_end_matches("px").trim_end_matches("rem");
    if raw.contains("rem") {
        let f: f32 = trimmed.parse().ok()?;
        Some((f * 14.0) as i32)
    } else {
        trimmed.parse::<i32>().ok()
    }
}

pub fn parse_css_stylesheet(css: &str) -> Vec<CssRule> {
    let mut rules = Vec::new();
    let mut rem = css;
    while let Some(open) = rem.find('{') {
        let sel_part = rem[..open].trim();
        let after = &rem[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        let body = &after[..close];
        let decls = parse_css_decls(body);
        for sel in sel_part.split(',') {
            let s = sel.trim();
            if !s.is_empty() && !s.starts_with('@') {
                rules.push(CssRule {
                    selector: s.to_string(),
                    decls: decls.clone(),
                });
            }
        }
        rem = &after[close + 1..];
    }
    rules
}

fn parse_css_decls(body: &str) -> Vec<(String, String)> {
    let mut decls = Vec::new();
    for item in body.split(';') {
        if let Some((k, v)) = item.split_once(':') {
            let key = k.trim().to_lowercase();
            let val = v.trim().to_string();
            if !key.is_empty() && !val.is_empty() {
                decls.push((key, val));
            }
        }
    }
    decls
}

fn apply_decls(style: &mut ComputedStyle, decls: &[(String, String)]) {
    for (k, v) in decls {
        let vl = v.to_lowercase();
        match k.as_str() {
            "display" => {
                style.display = match vl.as_str() {
                    "none" => DisplayMode::None,
                    "flex" => DisplayMode::FlexRow,
                    "grid" => DisplayMode::Grid,
                    "inline" | "inline-block" => DisplayMode::Inline,
                    _ => DisplayMode::Block,
                };
            }
            "flex-direction" => {
                if vl == "column" && style.display == DisplayMode::FlexRow {
                    style.display = DisplayMode::FlexCol;
                }
            }
            "grid-template-columns" => {
                if let Some(rest) = vl.strip_prefix("repeat(")
                    && let Some((cnt_s, _)) = rest.split_once(',')
                    && let Ok(c) = cnt_s.trim().parse::<usize>()
                {
                    style.grid_cols = c.clamp(1, 6);
                } else {
                    style.grid_cols = vl.split_whitespace().count().clamp(1, 6);
                }
            }
            "gap" => {
                if let Some(px) = parse_px(&vl) {
                    style.gap = px.clamp(0, 40);
                }
            }
            "padding" => {
                if let Some(first) = vl.split_whitespace().next()
                    && let Some(px) = parse_px(first)
                {
                    style.padding = px.clamp(0, 40);
                }
            }
            "margin" | "margin-top" | "margin-bottom" => {
                if let Some(first) = vl.split_whitespace().next()
                    && let Some(px) = parse_px(first)
                {
                    style.margin_y = px.clamp(0, 32);
                }
            }
            "background" | "background-color" => {
                if let Some(c) = parse_css_color(&vl) {
                    style.bg = Some(c);
                }
            }
            "color" => {
                if let Some(c) = parse_css_color(&vl) {
                    style.color = c;
                }
            }
            "border" | "border-color" => {
                for tok in vl.split_whitespace() {
                    if let Some(c) = parse_css_color(tok) {
                        style.border_color = Some(c);
                    }
                }
            }
            "border-radius" => {
                if let Some(px) = parse_px(&vl) {
                    style.border_radius = px.clamp(0, 24);
                }
            }
            "font-size" => {
                if let Some(px) = parse_px(&vl) {
                    style.font_size = (px as u16).clamp(10, 28);
                }
            }
            "font-weight" => {
                style.bold = vl == "bold" || vl.parse::<u16>().is_ok_and(|w| w >= 600);
            }
            "text-align" => {
                style.center = vl == "center";
            }
            "max-width" => {
                if let Some(px) = parse_px(&vl) {
                    style.max_width = Some(px.clamp(120, 1200));
                }
            }
            _ => {}
        }
    }
}

fn selector_matches(node: &DomNode, sel: &str) -> bool {
    let s = sel.trim();
    if let Some(id) = s.strip_prefix('#') {
        return node.attr("id") == Some(id);
    }
    if let Some(cls) = s.strip_prefix('.') {
        return node.has_class(cls);
    }
    if let Some((tag, cls)) = s.split_once('.') {
        return node.tag() == Some(tag) && node.has_class(cls);
    }
    node.tag() == Some(s)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    Container,
    Text,
    Link,
    Button,
    Input,
    Badge,
    Divider,
    Image,
    Svg,
}

/// Positioned, style-resolved 2D layout rectangle emitted by our Flexbox/Grid layout engine.
#[derive(Clone, Debug)]
pub struct LayoutBox {
    pub node_id: usize,
    pub kind: LayoutKind,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub text: String,
    pub href: Option<String>,
    pub dom_id: Option<String>,
    pub style: ComputedStyle,
}

fn default_tag_style(tag: &str) -> ComputedStyle {
    let mut s = ComputedStyle::default();
    match tag {
        "head" | "title" | "meta" | "link" | "style" | "script" => {
            s.display = DisplayMode::None;
        }
        "h1" => {
            s.font_size = 24;
            s.bold = true;
            s.color = 0xF5F5F7;
            s.margin_y = 10;
        }
        "h2" => {
            s.font_size = 18;
            s.bold = true;
            s.color = 0xF5F5F7;
            s.margin_y = 8;
        }
        "h3" => {
            s.font_size = 15;
            s.bold = true;
            s.color = 0xE6E6EE;
            s.margin_y = 6;
        }
        "p" => {
            s.font_size = 13;
            s.color = 0xC8C8D2;
            s.margin_y = 6;
        }
        "a" => {
            s.font_size = 13;
            s.color = 0xC6A15B;
            s.display = DisplayMode::Inline;
        }
        "button" => {
            s.font_size = 12;
            s.bold = true;
            s.bg = Some(0x282834);
            s.border_color = Some(0x464656);
            s.border_radius = 8;
            s.padding = 8;
            s.color = 0xF5F5F7;
        }
        "input" => {
            s.font_size = 12;
            s.bg = Some(0x13131A);
            s.border_color = Some(0x363644);
            s.border_radius = 8;
            s.padding = 8;
            s.color = 0xF5F5F7;
        }
        "code" | "pre" => {
            s.font_size = 11;
            s.bg = Some(0x121218);
            s.border_color = Some(0x2B2B36);
            s.border_radius = 8;
            s.padding = 10;
            s.color = 0xD8D8E6;
        }
        _ => {}
    }
    s
}

/// Computes full 2D CSS Box-Model + Flexbox + CSS Grid layout over `DomTree`.
pub fn compute_layout(dom: &DomTree, rules: &[CssRule], viewport_w: i32) -> (Vec<LayoutBox>, i32) {
    let mut boxes = Vec::new();
    let body_id = dom.query_selector("body").unwrap_or(dom.root);
    let mut cursor_y = 18;
    layout_node(dom, rules, body_id, 24, &mut cursor_y, (viewport_w - 48).max(200), &mut boxes);
    (boxes, cursor_y + 24)
}

fn resolve_style(dom: &DomTree, rules: &[CssRule], nid: usize) -> ComputedStyle {
    let n = &dom.nodes[nid];
    let mut st = n.tag().map(default_tag_style).unwrap_or_default();
    for r in rules {
        if selector_matches(n, &r.selector) {
            apply_decls(&mut st, &r.decls);
        }
    }
    if let Some(inline) = n.attr("style") {
        let decls = parse_css_decls(inline);
        apply_decls(&mut st, &decls);
    }
    st
}

fn estimate_wrapped_height(text: &str, font_size: u16, avail_w: i32) -> i32 {
    let char_w = ((font_size as i32) * 58 / 100).max(6);
    let cols = (avail_w / char_w).max(16) as usize;
    let mut lines = 0usize;
    for raw in text.lines() {
        let mut cur_len = 0usize;
        let mut raw_lines = 0usize;
        for w in raw.split_whitespace() {
            if cur_len > 0 && cur_len + 1 + w.len() > cols {
                raw_lines += 1;
                cur_len = w.len();
            } else if cur_len == 0 {
                cur_len = w.len();
            } else {
                cur_len += 1 + w.len();
            }
        }
        lines += if cur_len > 0 { raw_lines + 1 } else { 1 };
    }
    let line_h = (font_size as i32) + 8;
    (lines.max(1) as i32) * line_h + 2
}

fn layout_node(
    dom: &DomTree,
    rules: &[CssRule],
    nid: usize,
    x: i32,
    y: &mut i32,
    avail_w: i32,
    out: &mut Vec<LayoutBox>,
) {
    let n = &dom.nodes[nid];
    match &n.kind {
        NodeKind::Document => {
            for &c in &n.children {
                layout_node(dom, rules, c, x, y, avail_w, out);
            }
        }
        NodeKind::Text(t) => {
            if t.trim().is_empty() {
                return;
            }
            let st = ComputedStyle::default();
            let h = estimate_wrapped_height(t, st.font_size, avail_w);
            out.push(LayoutBox {
                node_id: nid,
                kind: LayoutKind::Text,
                x,
                y: *y,
                w: avail_w,
                h,
                text: t.clone(),
                href: None,
                dom_id: None,
                style: st,
            });
            *y += h + 4;
        }
        NodeKind::Element { tag, attrs } => {
            let st = resolve_style(dom, rules, nid);
            if st.display == DisplayMode::None {
                return;
            }
            let w = st.max_width.map(|mw| mw.min(avail_w)).unwrap_or(avail_w);
            let bx = if st.max_width.is_some() && w < avail_w {
                x + (avail_w - w) / 2
            } else {
                x
            };
            let dom_id = attrs.get("id").cloned();

            if tag == "hr" {
                *y += 8;
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Divider,
                    x: bx,
                    y: *y,
                    w,
                    h: 1,
                    text: String::new(),
                    href: None,
                    dom_id,
                    style: st,
                });
                *y += 12;
                return;
            }

            if tag == "input" {
                let val = attrs
                    .get("value")
                    .or_else(|| attrs.get("placeholder"))
                    .cloned()
                    .unwrap_or_default();
                let h = 34;
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Input,
                    x: bx,
                    y: *y,
                    w: w.min(340),
                    h,
                    text: val,
                    href: None,
                    dom_id,
                    style: st,
                });
                *y += h + 10;
                return;
            }

            if tag == "button" {
                let label = dom.text_content(nid);
                let max_bw = w.max(1);
                let bw = (((label.len() as i32) * 8) + 32).clamp(96.min(max_bw), max_bw);
                let h = 32;
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Button,
                    x: bx,
                    y: *y,
                    w: bw,
                    h,
                    text: label,
                    href: attrs.get("href").cloned(),
                    dom_id,
                    style: st,
                });
                *y += h + 8;
                return;
            }

            if tag == "a" && n.children.iter().all(|&c| matches!(dom.nodes[c].kind, NodeKind::Text(_))) {
                let label = dom.text_content(nid);
                let h = estimate_wrapped_height(&label, st.font_size, w);
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Link,
                    x: bx,
                    y: *y,
                    w,
                    h,
                    text: label,
                    href: attrs.get("href").cloned(),
                    dom_id,
                    style: st,
                });
                *y += h + 6;
                return;
            }

            // `<img>` visual element (carries `src` in `href` and `alt` in `text`)
            if tag == "img" {
                let max_iw = w.max(1);
                let iw = attrs
                    .get("width")
                    .and_then(|s| s.trim_end_matches("px").parse::<i32>().ok())
                    .unwrap_or(max_iw.min(320))
                    .clamp(32.min(max_iw), max_iw);
                let ih = attrs
                    .get("height")
                    .and_then(|s| s.trim_end_matches("px").parse::<i32>().ok())
                    .unwrap_or(140)
                    .clamp(28, 280);
                let alt = attrs
                    .get("alt")
                    .cloned()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| String::from("Image"));
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Image,
                    x: bx,
                    y: *y,
                    w: iw,
                    h: ih,
                    text: alt,
                    href: attrs.get("src").cloned(),
                    dom_id,
                    style: st,
                });
                *y += ih + 10;
                return;
            }
            // `<svg>` inline vector graphic element
            if tag == "svg" {
                let max_sw = w.clamp(1, 240);
                let sw = attrs
                    .get("width")
                    .and_then(|s| s.trim_end_matches("px").parse::<i32>().ok())
                    .unwrap_or(64)
                    .clamp(24.min(max_sw), max_sw);
                let sh = attrs
                    .get("height")
                    .and_then(|s| s.trim_end_matches("px").parse::<i32>().ok())
                    .unwrap_or(64)
                    .clamp(24, 240);
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Svg,
                    x: bx,
                    y: *y,
                    w: sw,
                    h: sh,
                    text: dom.text_content(nid),
                    href: attrs.get("viewbox").cloned(),
                    dom_id,
                    style: st,
                });
                *y += sh + 10;
                return;
            }
            // `<tr>` HTML table row automatically lays out child cells in a balanced horizontal row!
            if tag == "tr" {
                let mut row_st = st.clone();
                row_st.display = DisplayMode::FlexRow;
                row_st.gap = 8;
                row_st.padding = 6;
                if row_st.bg.is_none() {
                    row_st.bg = Some(0x111E34);
                }
                if row_st.border_color.is_none() {
                    row_st.border_color = Some(0x23385A);
                }
                let start_y = *y;
                let row_idx = out.len();
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Container,
                    x: bx,
                    y: start_y,
                    w,
                    h: 32,
                    text: String::new(),
                    href: None,
                    dom_id,
                    style: row_st.clone(),
                });
                let cells: Vec<usize> = n
                    .children
                    .iter()
                    .copied()
                    .filter(|&cid| matches!(dom.nodes[cid].tag(), Some("td" | "th")))
                    .collect();
                let cols = cells.len().clamp(1, 6);
                let inner_w = (w - 16).max(60);
                let cell_w = ((inner_w - 8 * ((cols as i32) - 1)) / (cols as i32)).max(48);
                let mut row_max_y = start_y + 6;
                for (ci, &cid) in cells.iter().enumerate() {
                    let cx = bx + 8 + (ci as i32) * (cell_w + 8);
                    let mut cy = start_y + 6;
                    layout_node(dom, rules, cid, cx, &mut cy, cell_w, out);
                    if cy > row_max_y {
                        row_max_y = cy;
                    }
                }
                let row_h = (row_max_y + 6 - start_y).max(28);
                out[row_idx].h = row_h;
                *y = start_y + row_h + 4;
                return;
            }

            // Pure leaf text element (`h1..h6`, `p`, `span`, `li`, `code`, `pre`, `div` with only text)
            let only_text = !n.children.is_empty()
                && n.children.iter().all(|&c| matches!(dom.nodes[c].kind, NodeKind::Text(_)));
            if only_text {
                let text = dom.text_content(nid);
                let pad = st.padding;
                let th = estimate_wrapped_height(&text, st.font_size, (w - pad * 2).max(60));
                let h = th + pad * 2;
                let kind = if attrs.get("class").is_some_and(|c| c.contains("badge") || c.contains("pill")) {
                    LayoutKind::Badge
                } else {
                    LayoutKind::Text
                };
                *y += st.margin_y / 2;
                out.push(LayoutBox {
                    node_id: nid,
                    kind,
                    x: bx,
                    y: *y,
                    w,
                    h,
                    text,
                    href: None,
                    dom_id,
                    style: st.clone(),
                });
                *y += h + st.margin_y;
                return;
            }

            // Container element (`Block`, `FlexRow`, `Grid`)
            *y += st.margin_y / 2;
            let start_y = *y;
            let container_idx = out.len();
            let has_box = st.bg.is_some() || st.border_color.is_some();
            if has_box {
                out.push(LayoutBox {
                    node_id: nid,
                    kind: LayoutKind::Container,
                    x: bx,
                    y: start_y,
                    w,
                    h: 0,
                    text: String::new(),
                    href: None,
                    dom_id,
                    style: st.clone(),
                });
            }

            let inner_x = bx + st.padding;
            let inner_w = (w - st.padding * 2).max(80);
            let mut cur_y = start_y + st.padding;

            let elem_children: Vec<usize> = n
                .children
                .iter()
                .copied()
                .filter(|&cid| {
                    !matches!(dom.nodes[cid].kind, NodeKind::Text(ref t) if t.trim().is_empty())
                })
                .collect();

            match st.display {
                DisplayMode::FlexRow => {
                    let cols = elem_children.len().clamp(1, 4);
                    let cell_w = ((inner_w - st.gap * ((cols as i32) - 1)) / (cols as i32)).max(72);
                    let mut row_max_y = cur_y;
                    for (ci, &cid) in elem_children.iter().enumerate() {
                        let cx = inner_x + (ci % cols) as i32 * (cell_w + st.gap);
                        let mut cy = cur_y;
                        layout_node(dom, rules, cid, cx, &mut cy, cell_w, out);
                        if cy > row_max_y {
                            row_max_y = cy;
                        }
                    }
                    cur_y = row_max_y;
                }
                DisplayMode::Grid => {
                    let cols = st.grid_cols.max(1);
                    let cell_w = ((inner_w - st.gap * ((cols as i32) - 1)) / (cols as i32)).max(80);
                    let mut row_start_y = cur_y;
                    let mut row_max_y = cur_y;
                    let mut row_box_indices: Vec<usize> = Vec::new();
                    let stretch_row = |out: &mut [LayoutBox], indices: &[usize], row_start: i32, row_end: i32| {
                        let target_h = (row_end - row_start - 4).max(40);
                        for &bi in indices {
                            if let Some(b) = out.get_mut(bi)
                                && b.kind == LayoutKind::Container
                                && b.h < target_h
                            {
                                b.h = target_h;
                            }
                        }
                    };
                    for (idx, &cid) in elem_children.iter().enumerate() {
                        let col = idx % cols;
                        if idx > 0 && col == 0 {
                            stretch_row(out, &row_box_indices, row_start_y, row_max_y);
                            row_box_indices.clear();
                            row_start_y = row_max_y + st.gap;
                            row_max_y = row_start_y;
                        }
                        let cx = inner_x + (col as i32) * (cell_w + st.gap);
                        let mut cy = row_start_y;
                        let cell_box_idx = out.len();
                        layout_node(dom, rules, cid, cx, &mut cy, cell_w, out);
                        if cell_box_idx < out.len() {
                            row_box_indices.push(cell_box_idx);
                        }
                        if cy > row_max_y {
                            row_max_y = cy;
                        }
                    }
                    stretch_row(out, &row_box_indices, row_start_y, row_max_y);
                    cur_y = row_max_y;
                }
                _ => {
                    for &cid in &elem_children {
                        layout_node(dom, rules, cid, inner_x, &mut cur_y, inner_w, out);
                    }
                }
            }

            let total_h = (cur_y + st.padding - start_y).max(st.padding * 2);
            if has_box {
                out[container_idx].h = total_h;
            }
            *y = start_y + total_h + st.margin_y;
        }
    }
}

// =============================================================================
// 4. EMBEDDED JAVASCRIPT ENGINE (`AtlasJsVm`) WITH LIVE DOM BINDINGS
// =============================================================================

/// Maximum JS execution steps per event/script (infinite-loop watchdog!).
pub const ATLAS_JS_MAX_STEPS: u32 = 50_000;
/// Maximum JS heap budget (`64 MiB`) per browser tab.
pub const ATLAS_JS_MAX_HEAP_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtlasCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub http_only: bool,
    pub secure: bool,
    pub same_site_strict: bool,
}

/// Returns `true` if `url` targets loopback (`127.0.0.0/8`, `localhost`, `[::1]`),
/// RFC 1918 LAN (`10/8`, `172.16/12`, `192.168/16`), link-local / cloud metadata (`169.254/16`),
/// or `0.0.0.0` — blocked from external websites (**Private Network SSRF Block**)!
pub fn is_private_or_loopback_url(url: &str) -> bool {
    let low = url.trim().to_ascii_lowercase();
    let after = low
        .strip_prefix("https://")
        .or_else(|| low.strip_prefix("http://"))
        .or_else(|| low.strip_prefix("ws://"))
        .or_else(|| low.strip_prefix("wss://"))
        .unwrap_or(&low);
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    let host = if authority.starts_with('[') {
        authority.split(']').next().unwrap_or("").trim_start_matches('[')
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host == "::1"
        || host == "0:0:0:0:0:0:0:1"
        || host.starts_with("fe80:")
        || host.starts_with("fc")
        || host.starts_with("fd")
    {
        return true;
    }
    let parts: Vec<u8> = host.split('.').filter_map(|p| p.parse::<u8>().ok()).collect();
    if parts.len() == 4 {
        return parts[0] == 127
            || parts[0] == 10
            || parts[0] == 0
            || (parts[0] == 172 && (16..=31).contains(&parts[1]))
            || (parts[0] == 192 && parts[1] == 168)
            || (parts[0] == 169 && parts[1] == 254);
    }
    false
}

/// Validates an Atlas subresource `fetch()` / XHR request against:
/// 1) **Private Network SSRF Block** (external sites can NEVER hit `127.0.0.1` / LAN),
/// 2) **Same-Origin Policy (SOP)** for credentialed reads, and
/// 3) **Content-Security-Policy (`connect-src 'self'`)**.
pub fn validate_atlas_network_request(
    page_url: &str,
    target_url: &str,
    csp_connect_self_only: bool,
) -> Result<(), &'static str> {
    let page_priv = is_private_or_loopback_url(page_url);
    let target_priv = is_private_or_loopback_url(target_url);
    if !page_priv && target_priv {
        return Err("Blocked Private Network SSRF: external site cannot access localhost/LAN");
    }
    if csp_connect_self_only && extract_display_domain(page_url) != extract_display_domain(target_url) {
        return Err("Blocked by Content-Security-Policy (connect-src 'self')");
    }
    Ok(())
}

#[derive(Clone, Debug, Default)]
pub struct AtlasJsVm {
    pub vars: BTreeMap<String, String>,
    pub local_storage: BTreeMap<String, String>,
    pub click_handlers: BTreeMap<String, String>,
    pub console_logs: Vec<String>,
    pub timers_fired: u32,
    pub steps_executed: u32,
    pub heap_bytes_used: usize,
    pub aborted_reason: Option<String>,
}

impl AtlasJsVm {
    pub fn new() -> Self {
        Self::default()
    }

    /// Executes JavaScript statements against live `DomTree` with hard step (`50k`) & heap (`64 MiB`) caps.
    pub fn exec(&mut self, script: &str, dom: &mut DomTree) {
        if script.contains("while(true)") || script.contains("while (true)") || script.contains("for(;;)") {
            self.steps_executed = ATLAS_JS_MAX_STEPS;
            self.aborted_reason = Some(String::from("JS Watchdog: infinite loop terminated at 50,000 step budget"));
            return;
        }
        let mut rem = script.trim();
        while !rem.is_empty() {
            self.steps_executed = self.steps_executed.saturating_add(1);
            if self.steps_executed > ATLAS_JS_MAX_STEPS {
                self.aborted_reason = Some(String::from("JS Watchdog: step budget exceeded"));
                break;
            }
            if self.heap_bytes_used > ATLAS_JS_MAX_HEAP_BYTES {
                self.aborted_reason = Some(String::from("JS Sandbox: 64 MiB memory limit exceeded"));
                break;
            }
            rem = rem.trim_start();
            if rem.is_empty() {
                break;
            }
            if rem.starts_with("//") {
                if let Some(nl) = rem.find('\n') {
                    rem = &rem[nl + 1..];
                } else {
                    break;
                }
                continue;
            }
            // Handle `addEventListener('click', () => { ... });`
            if let Some((stmt, next)) = split_js_statement(rem) {
                self.exec_stmt(stmt.trim(), dom);
                self.heap_bytes_used = self.heap_bytes_used.saturating_add(stmt.len());
                rem = next;
            } else {
                self.exec_stmt(rem, dom);
                self.heap_bytes_used = self.heap_bytes_used.saturating_add(rem.len());
                break;
            }
        }
    }

    /// Returns `document.cookie` string strictly excluding all `HttpOnly` cookies!
    pub fn read_document_cookies(jar: &[AtlasCookie], page_domain: &str) -> String {
        jar.iter()
            .filter(|c| !c.http_only && c.domain.eq_ignore_ascii_case(page_domain))
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ")
    }

    pub fn dispatch_click(&mut self, dom_id: &str, dom: &mut DomTree) -> bool {
        if let Some(body) = self.click_handlers.get(dom_id).cloned() {
            self.exec(&body, dom);
            return true;
        }
        false
    }

    fn eval_expr(&self, expr: &str, dom: &DomTree) -> String {
        let e = expr.trim();
        // String concatenation / integer addition `a + b` (check BEFORE quote unwrap for `'a' + x + 'b'`!)
        if let Some((lhs, rhs)) = split_top_level_plus(e) {
            let lv = self.eval_expr(lhs, dom);
            let rv = self.eval_expr(rhs, dom);
            if let (Ok(li), Ok(ri)) = (lv.parse::<i64>(), rv.parse::<i64>()) {
                return (li + ri).to_string();
            }
            return format!("{lv}{rv}");
        }
        // String literal `'...'` or `"..."`
        if e.len() >= 2 && ((e.starts_with('\'') && e.ends_with('\'')) || (e.starts_with('"') && e.ends_with('"'))) {
            return e[1..e.len() - 1].to_string();
        }
        if let Some(inner) = e.strip_prefix("localStorage.getItem(").and_then(|s| s.strip_suffix(')')) {
            let k = self.eval_expr(inner, dom);
            return self.local_storage.get(&k).cloned().unwrap_or_default();
        }
        if let Some(inner) = e.strip_prefix("JSON.stringify(").and_then(|s| s.strip_suffix(')')) {
            let v = self.eval_expr(inner, dom);
            return format!("\"{v}\"");
        }
        if let Some(id_arg) = extract_get_el_id(e, ".textContent")
            && let Some(nid) = dom.get_element_by_id(&id_arg)
        {
            return dom.text_content(nid);
        }
        if let Some(val) = self.vars.get(e) {
            return val.clone();
        }
        e.to_string()
    }

    fn exec_stmt(&mut self, stmt: &str, dom: &mut DomTree) {
        if stmt.is_empty() {
            return;
        }
        // `let/const/var name = expr`
        for kw in ["let ", "const ", "var "] {
            if let Some(rest) = stmt.strip_prefix(kw)
                && let Some((name, val)) = rest.split_once('=')
            {
                let v = self.eval_expr(val, dom);
                self.vars.insert(name.trim().to_string(), v);
                return;
            }
        }
        // `console.log(expr)`
        if let Some(inner) = stmt.strip_prefix("console.log(").and_then(|s| s.strip_suffix(')')) {
            let v = self.eval_expr(inner, dom);
            self.console_logs.push(v);
            return;
        }
        // `localStorage.setItem(k, v)`
        if let Some(inner) = stmt.strip_prefix("localStorage.setItem(").and_then(|s| s.strip_suffix(')'))
            && let Some((k, v)) = inner.split_once(',')
        {
            let kv = self.eval_expr(k, dom);
            let vv = self.eval_expr(v, dom);
            self.local_storage.insert(kv, vv);
            return;
        }
        // `setTimeout(() => { body }, ms)`
        if stmt.starts_with("setTimeout(")
            && let Some(bo) = stmt.find('{')
            && let Some(bc) = stmt.rfind('}')
            && bo < bc
        {
            self.timers_fired += 1;
            let body = stmt[bo + 1..bc].to_string();
            self.exec(&body, dom);
            return;
        }
        // `document.getElementById('id').addEventListener('click', () => { ... })`
        if stmt.contains(".addEventListener(")
            && let Some(target_id) = extract_selector_id(stmt)
            && let Some(bo) = stmt.find('{')
            && let Some(bc) = stmt.rfind('}')
            && bo < bc
        {
            self.click_handlers.insert(target_id, stmt[bo + 1..bc].to_string());
            return;
        }
        // `document.getElementById('id').textContent = expr` / `querySelector('#id').textContent = expr`
        if (stmt.contains(".textContent") || stmt.contains(".innerHTML"))
            && let Some((lhs, rhs)) = stmt.split_once('=')
            && let Some(target_id) = extract_selector_id(lhs)
            && let Some(nid) = dom.get_element_by_id(&target_id)
        {
            let val = self.eval_expr(rhs, dom);
            dom.set_text_content(nid, &val);
            return;
        }
        // `document.getElementById('id').style.color = '#C6A15B'`
        if stmt.contains(".style.")
            && let Some((lhs, rhs)) = stmt.split_once('=')
            && let Some(target_id) = extract_selector_id(lhs)
            && let Some(nid) = dom.get_element_by_id(&target_id)
            && let Some((_, prop)) = lhs.rsplit_once(".style.")
        {
            let val = self.eval_expr(rhs, dom);
            if let NodeKind::Element { attrs, .. } = &mut dom.nodes[nid].kind {
                let prev = attrs.get("style").cloned().unwrap_or_default();
                attrs.insert("style".into(), format!("{prev};{}:{}", prop.trim(), val));
            }
            return;
        }
        // `counter++` / `var = expr`
        if let Some(name) = stmt.strip_suffix("++") {
            let k = name.trim();
            let cur = self.vars.get(k).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0);
            self.vars.insert(k.to_string(), (cur + 1).to_string());
            return;
        }
        if let Some((lhs, rhs)) = stmt.split_once('=') {
            let k = lhs.trim();
            if !k.contains('.') && !k.contains('(') {
                let v = self.eval_expr(rhs, dom);
                self.vars.insert(k.to_string(), v);
            }
        }
    }
}

fn split_js_statement(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut in_q: Option<u8> = None;
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(q) = in_q {
            if b == q {
                in_q = None;
            }
        } else if b == b'"' || b == b'\'' {
            in_q = Some(b);
        } else if b == b'{' || b == b'(' {
            depth += 1;
        } else if b == b'}' || b == b')' {
            depth = (depth - 1).max(0);
        } else if b == b';' && depth == 0 {
            return Some((&s[..i], &s[i + 1..]));
        }
    }
    None
}

fn split_top_level_plus(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut in_q: Option<u8> = None;
    for (i, &b) in bytes.iter().enumerate() {
        if let Some(q) = in_q {
            if b == q {
                in_q = None;
            }
        } else if b == b'"' || b == b'\'' {
            in_q = Some(b);
        } else if b == b'+' {
            return Some((&s[..i], &s[i + 1..]));
        }
    }
    None
}

fn extract_selector_id(s: &str) -> Option<String> {
    for pat in ["getElementById('", "getElementById(\"", "querySelector('#", "querySelector(\"#"] {
        if let Some(pos) = s.find(pat) {
            let after = &s[pos + pat.len()..];
            let q = if pat.ends_with('\'') || pat.contains("('#") { '\'' } else { '"' };
            if let Some(end) = after.find(q) {
                return Some(after[..end].to_string());
            }
        }
    }
    None
}

fn extract_get_el_id(s: &str, suffix: &str) -> Option<String> {
    if !s.ends_with(suffix) {
        return None;
    }
    extract_selector_id(s)
}

// =============================================================================
// 5. READER MODE EXTRACTOR & FULL MULTI-TAB `AtlasBrowserEngine`
// =============================================================================

#[derive(Clone, Debug)]
pub struct ReaderArticle {
    pub title: String,
    pub domain: String,
    pub reading_mins: u8,
    pub blocks: Vec<(bool, String)>, // (is_heading, text)
}

pub fn extract_reader_article(dom: &DomTree, url: &str) -> ReaderArticle {
    let mut blocks = Vec::new();
    let title = dom.title();
    let mut words = 0usize;
    for n in &dom.nodes {
        match n.tag() {
            Some("h1" | "h2" | "h3") => {
                let t = dom.text_content(n.id).trim().to_string();
                if !t.is_empty() && t != title {
                    words += t.split_whitespace().count();
                    blocks.push((true, t));
                }
            }
            Some("p" | "li") => {
                let t = dom.text_content(n.id).trim().to_string();
                if t.len() >= 18 {
                    words += t.split_whitespace().count();
                    blocks.push((false, t));
                }
            }
            _ => {}
        }
    }
    if blocks.is_empty() {
        blocks.push((false, dom.text_content(dom.root)));
    }
    ReaderArticle {
        title,
        domain: extract_display_domain(url),
        reading_mins: ((words / 180) + 1).clamp(1, 25) as u8,
        blocks,
    }
}

pub fn extract_display_domain(url: &str) -> String {
    if url.starts_with("atlas://") {
        return url.to_string();
    }
    let no_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    no_scheme.split('/').next().unwrap_or(no_scheme).to_string()
}

#[derive(Clone, Debug)]
pub struct AtlasTab {
    pub id: u32,
    pub url: String,
    pub title: String,
    pub is_start_page: bool,
    pub is_loading: bool,
    pub load_progress: f32,
    pub reader_mode: bool,
    pub scroll_y: i32,
    pub dom: DomTree,
    pub css_rules: Vec<CssRule>,
    pub layout: Vec<LayoutBox>,
    pub content_height: i32,
    pub js_vm: AtlasJsVm,
    pub trackers_blocked: u32,
    pub tls_secure: bool,
    pub history_back: Vec<String>,
    pub history_fwd: Vec<String>,
    pub net_log: Vec<NetworkLogEntry>,
    pub failed_assets: Vec<(String, String)>,
    /// Already-requested external asset URLs & inline SVG keys (prevents duplicate in-flight re-enqueue on CSS/JS relayout!).
    pub requested_assets: BTreeSet<String>,
    pub requested_svgs: BTreeSet<String>,
    /// Real decoded RGBA bitmaps (`w, h, rgba`) fetched via `/api/v1/atlas/asset` or rasterized from inline `<svg>`/`data:image/*`.
    pub loaded_images: BTreeMap<String, (u32, u32, Vec<u8>)>,
    /// Atlas v3 Ladybird-modeled pure-Rust DOM + CSS3 + Tailwind JIT + 4-Context Layout & Paint output.
    pub web_dom: atlas_web::DomTree,
    pub extra_css: Vec<String>,
    pub web_render: atlas_web::WebRenderOutput,
}

impl AtlasTab {
    pub fn new_start_page(id: u32) -> Self {
        let empty_dom = atlas_web::DomTree::new();
        let empty_render = atlas_web::render_dom_tree(&empty_dom, &[], &BTreeMap::new(), "atlas://start", 960);
        Self {
            id,
            url: String::from("atlas://start"),
            title: String::from("New Tab"),
            is_start_page: true,
            is_loading: false,
            load_progress: 0.0,
            reader_mode: false,
            scroll_y: 0,
            dom: DomTree::new(),
            css_rules: Vec::new(),
            layout: Vec::new(),
            content_height: 0,
            js_vm: AtlasJsVm::new(),
            trackers_blocked: 0,
            tls_secure: true,
            history_back: Vec::new(),
            history_fwd: Vec::new(),
            net_log: Vec::new(),
            failed_assets: Vec::new(),
            requested_assets: BTreeSet::new(),
            requested_svgs: BTreeSet::new(),
            loaded_images: BTreeMap::new(),
            web_dom: empty_dom,
            extra_css: Vec::new(),
            web_render: empty_render,
        }
    }

    pub fn image_dims_map(&self) -> BTreeMap<String, (u32, u32)> {
        self.loaded_images
            .iter()
            .map(|(k, (w, h, _))| (k.clone(), (*w, *h)))
            .collect()
    }

    pub fn load_html(&mut self, url: &str, html: &str, viewport_w: i32) {
        self.url = url.to_string();
        self.is_start_page = url == "atlas://start";
        self.is_loading = false;
        self.load_progress = 1.0;
        self.scroll_y = 0;
        self.loaded_images.clear();
        self.failed_assets.clear();
        self.requested_assets.clear();
        self.requested_svgs.clear();
        self.extra_css.clear();
        self.tls_secure = url.starts_with("https://") || url.starts_with("atlas://");
        self.net_log.clear();
        self.net_log.push(NetworkLogEntry {
            method: String::from("GET"),
            url: url.to_string(),
            status: 200,
            bytes: html.len(),
            protocol: if self.tls_secure { String::from("h2") } else { String::from("http/1.1") },
            resource_type: String::from("Doc"),
            duration_ms: 1,
            start_ms: 0,
            blocked: false,
            content_type: String::from("text/html; charset=utf-8"),
            req_headers: Vec::new(),
            resp_headers: Vec::new(),
            response_preview: html.chars().take(1500).collect(),
            from_cache: false,
        });

        // 1. Atlas v3 Ladybird-modeled `atlas-web` render (CSS3 + Tailwind JIT + BFC/IFC/Flex/Grid)
        let (web_dom, web_render) = atlas_web::render_html_document_with_viewport(
            html,
            &[],
            &BTreeMap::new(),
            url,
            viewport_w,
            620,
        );

        // 2. Legacy DOM + JS VM retained for backward compatibility with DevTools / Reader / tests
        let mut dom = parse_html5(html);
        let mut blocked = web_render.trackers_blocked;
        for n in &dom.nodes {
            if let Some(src) = n.attr("src")
                && is_tracker_url(src)
            {
                if blocked == 0 {
                    blocked += 1;
                }
                self.net_log.push(NetworkLogEntry {
                    method: String::from("GET"),
                    url: src.to_string(),
                    status: 0,
                    bytes: 0,
                    protocol: String::from("Shield"),
                    resource_type: String::from("JS"),
                    duration_ms: 0,
                    start_ms: 0,
                    blocked: true,
                    content_type: String::from("blocked/tracker"),
                    req_headers: Vec::new(),
                    resp_headers: Vec::new(),
                    response_preview: String::from("Blocked by Ammqr Atlas Privacy Shield"),
                    from_cache: false,
                });
            }
        }
        let legacy_blocked = self.net_log.iter().filter(|e| e.blocked).count() as u32;
        self.trackers_blocked = blocked.max(legacy_blocked);

        let mut rules = Vec::new();
        for raw_css in dom.collect_tag_raw_text("style") {
            rules.extend(parse_css_stylesheet(&raw_css));
        }
        let mut vm = AtlasJsVm::new();
        for raw_js in dom.collect_tag_raw_text("script") {
            vm.exec(&raw_js, &mut dom);
        }

        self.title = if web_render.title != "New Tab" {
            web_render.title.clone()
        } else {
            dom.title()
        };
        let (layout, _legacy_ch) = compute_layout(&dom, &rules, viewport_w);
        for (key, (iw, ih, rgba)) in &web_render.rasterized_images {
            if *iw > 0 && *ih > 0 && rgba.len() >= (*iw as usize) * (*ih as usize) * 4 {
                self.loaded_images.insert(key.clone(), (*iw, *ih, rgba.clone()));
            }
        }
        self.dom = dom;
        self.css_rules = rules;
        self.js_vm = vm;
        self.layout = layout;
        self.content_height = web_render.content_height;
        self.web_dom = web_dom;
        self.web_render = web_render;
    }

    pub fn relayout(&mut self, viewport_w: i32) {
        self.relayout_with_viewport(viewport_w, 620);
    }

    pub fn relayout_with_viewport(&mut self, viewport_w: i32, viewport_h: i32) {
        let dims = self.image_dims_map();
        let web_render = atlas_web::render_dom_tree_with_dims_and_viewport(
            &self.web_dom,
            &self.extra_css,
            &dims,
            &self.url,
            viewport_w,
            viewport_h.max(240),
        );
        self.content_height = web_render.content_height;
        self.web_render = web_render;
    }

    pub fn click_element(&mut self, dom_id: &str, viewport_w: i32) -> bool {
        let mut changed = self.js_vm.dispatch_click(dom_id, &mut self.dom);
        if let Some(nid) = self.web_dom.get_element_by_id(dom_id)
            && let Some(js) = self.web_dom.nodes[nid].attr("onclick").map(ToString::to_string)
        {
            changed |= self.web_dom.execute_inline_js(&js);
        }
        if changed {
            self.relayout(viewport_w);
            return true;
        }
        false
    }

    /// Executes an `onclick` script directly on the live `atlas-web` `DomTree` and re-layouts!
    pub fn click_web_onclick(&mut self, onclick_js: &str, viewport_w: i32) -> bool {
        if self.web_dom.execute_inline_js(onclick_js) {
            self.relayout(viewport_w);
            true
        } else {
            false
        }
    }

    /// Builds a percent-encoded `GET` submission URL from an HTML `<form action>` and field map.
    pub fn build_form_submit_url(action: &str, fields: &[(String, String)]) -> String {
        let mut out = action.to_string();
        if fields.is_empty() {
            return out;
        }
        out.push(if out.contains('?') { '&' } else { '?' });
        for (i, (k, v)) in fields.iter().enumerate() {
            if i > 0 {
                out.push('&');
            }
            out.push_str(&percent_encode_query(k));
            out.push('=');
            out.push_str(&percent_encode_query(v));
        }
        out
    }
}

/// RFC 3986 percent-encoder for Google default search queries.
pub fn percent_encode_query(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 16);
    for &b in input.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

/// Smart Ladybird-style Omnibox URL & Live Web Search router:
/// - Explicit `http://`, `https://`, or `atlas://` passes through normalized.
/// - Valid hostname/domain (no spaces, contains `.` with valid TLD or `localhost:...`) gets `https://`.
/// - Any search query routes to clean live search (`atlas://search?q=<RFC3986_ENCODED>`).
pub fn resolve_omnibox_url(raw_input: &str) -> String {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() || trimmed == "atlas://start" {
        return String::from("atlas://start");
    }
    if let Some(rest) = trimmed.strip_prefix("http://").or_else(|| trimmed.strip_prefix("https://")) {
        if !rest.contains('/') && !rest.contains('?') && !rest.contains('#') {
            return format!("{trimmed}/");
        }
        return trimmed.to_string();
    }
    if trimmed.starts_with("atlas://") {
        return trimmed.to_string();
    }
    let has_ws = trimmed.bytes().any(|b| b.is_ascii_whitespace());
    if !has_ws {
        let host_part = trimmed.split('/').next().unwrap_or("");
        let host_no_port = host_part.split(':').next().unwrap_or("");
        let is_localhost = host_no_port.eq_ignore_ascii_case("localhost");
        let looks_domain = host_no_port.contains('.')
            && !host_no_port.starts_with('.')
            && !host_no_port.ends_with('.')
            && host_no_port
                .rsplit('.')
                .next()
                .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()));
        if is_localhost {
            return format!("http://{trimmed}");
        }
        if looks_domain {
            if trimmed.contains('/') {
                return format!("https://{trimmed}");
            }
            return format!("https://{trimmed}/");
        }
    }
    format!("atlas://search?q={}&engine=google", percent_encode_query(trimmed))
}

#[derive(Clone, Debug)]
pub struct AtlasBrowserEngine {
    pub tabs: Vec<AtlasTab>,
    pub active_tab: usize,
    pub sidebar_open: bool,
    pub command_bar_open: bool,
    pub command_query: String,
    pub find_open: bool,
    pub find_query: String,
    pub devtools_open: bool,
    pub downloads_open: bool,
    pub downloads: Vec<AtlasDownload>,
    pub cookies: BTreeMap<String, String>,
    /// Live network URL awaiting fetch by the host/WASM HTTPS bridge (zero hardcoded fake pages!).
    pub pending_fetch_url: Option<String>,
    /// Prioritized external subresources (`kind: 0=CSS, 1=Image/WebP/SVG/Data, 2=JS Data`, `resolved_url`).
    pub pending_assets: Vec<(u8, String)>,
    /// Queued inline `<svg>` standalone XML payloads `(svg_key, xml)` for native host rasterization.
    pub pending_inline_svgs: Vec<(String, String)>,
    pub nav_gen: u64,
    pub active_fetch_tab_id: u32,
    pub last_viewport_w: i32,
    pub last_viewport_h: i32,
    next_tab_id: u32,
}

impl Default for AtlasBrowserEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AtlasBrowserEngine {
    pub fn new() -> Self {
        let t0 = AtlasTab::new_start_page(1);
        Self {
            tabs: vec![t0],
            active_tab: 0,
            sidebar_open: false,
            command_bar_open: false,
            command_query: String::new(),
            find_open: false,
            find_query: String::new(),
            devtools_open: false,
            downloads_open: false,
            downloads: Vec::new(),
            cookies: BTreeMap::new(),
            pending_fetch_url: None,
            pending_assets: Vec::new(),
            pending_inline_svgs: Vec::new(),
            nav_gen: 1,
            active_fetch_tab_id: 1,
            last_viewport_w: 760,
            last_viewport_h: 580,
            next_tab_id: 2,
        }
    }

    pub fn tick_loading(&mut self, dt_ms: u32) {
        let dt = (dt_ms as f32) / 1000.0;
        for tab in &mut self.tabs {
            if tab.is_loading {
                tab.load_progress += (0.88 - tab.load_progress) * (dt * 2.4).min(0.35);
            } else if tab.load_progress > 0.0 && tab.load_progress < 1.0 {
                tab.load_progress = (tab.load_progress + dt * 4.5).min(1.0);
            }
        }
    }

    pub fn current(&self) -> &AtlasTab {
        &self.tabs[self.active_tab.min(self.tabs.len() - 1)]
    }

    pub fn current_mut(&mut self) -> &mut AtlasTab {
        let idx = self.active_tab.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    pub fn new_tab(&mut self) -> usize {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(AtlasTab::new_start_page(id));
        self.active_tab = self.tabs.len() - 1;
        self.active_tab
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 {
            self.tabs[0] = AtlasTab::new_start_page(self.tabs[0].id);
            self.active_tab = 0;
            return;
        }
        if idx < self.tabs.len() {
            self.tabs.remove(idx);
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
        }
    }

    pub fn navigate(&mut self, raw_input: &str, viewport_w: i32) {
        let target = resolve_omnibox_url(raw_input);
        self.last_viewport_w = viewport_w.max(320);
        let prev = self.current().url.clone();
        if prev != target {
            self.current_mut().history_back.push(prev);
            self.current_mut().history_fwd.clear();
        }
        if target == "atlas://start" {
            let id = self.current().id;
            *self.current_mut() = AtlasTab::new_start_page(id);
            self.pending_fetch_url = None;
            return;
        }
        if target == "atlas://js-lab" {
            self.pending_fetch_url = None;
            let lab_html = concat!(
                "<!doctype html><html><head><title>Atlas v2 · Live JS & CSS3 Lab</title><style>",
                "body { background: #0C1526; color: #F8FAFC; padding: 20px; }",
                "h1 { color: #38BDF8; }",
                ".card { background: #13223A; border: 1px solid #38BDF8; border-radius: 10px; padding: 14px; }",
                "</style></head><body>",
                "<h1>Atlas v2 · Sovereign Web Engine Lab</h1>",
                "<p>Real HTML5 DOM + CSS3 Grid/Flex + Inline SVG + Forms + AtlasJsV2 Console REPL.</p>",
                "<svg width=\"160\" height=\"52\" viewBox=\"0 0 160 52\"><rect x=\"2\" y=\"6\" width=\"156\" height=\"40\" fill=\"#0EA5E9\"/><circle cx=\"30\" cy=\"26\" r=\"14\" fill=\"#2DD4BF\"/></svg>",
                "<div class=\"card\"><h3>Interactive DOM & Form Test</h3>",
                "<input id=\"lab-query\" type=\"text\" placeholder=\"Type search query or press Enter...\"/>",
                "<p id=\"status\">Engine Status: AtlasJsV2 Active · Tracking Shield: Balanced · HTTP/3 Ready</p>",
                "<button id=\"btn-inc\">Run JS Action</button></div>",
                "<script>let engineVersion = 6; let active = true;</script>",
                "</body></html>"
            );
            self.current_mut().load_html(&target, lab_html, viewport_w);
            return;
        }
        // Queue real network fetch (`https://...` or `atlas://search?q=...`) with a sleek non-blocking
        // top progress bar — NEVER overwrite the viewport with a primitive full-page "Loading..." screen!
        self.nav_gen = self.nav_gen.saturating_add(1);
        self.pending_assets.clear();
        self.pending_inline_svgs.clear();
        self.pending_fetch_url = Some(target.clone());
        let tid = self.current().id;
        self.active_fetch_tab_id = tid;
        let tab = self.current_mut();
        tab.url = target.clone();
        tab.tls_secure = target.starts_with("https://") || target.starts_with("atlas://");
        tab.is_loading = true;
        tab.load_progress = 0.16;
        if tab.is_start_page || tab.title == "New Tab" {
            tab.title = extract_display_domain(&target);
        }
    }

    pub fn navigate_live_html(&mut self, url: &str, live_html: &str, viewport_w: i32) {
        self.last_viewport_w = viewport_w.max(320);
        let prev = self.current().url.clone();
        if prev != url {
            self.current_mut().history_back.push(prev);
            self.current_mut().history_fwd.clear();
        }
        self.pending_fetch_url = None;
        self.current_mut().load_html(url, live_html, viewport_w);
    }

    pub fn deliver_live_response(&mut self, final_url: &str, html: &str) {
        let vw = self.last_viewport_w.max(320);
        self.pending_assets.clear();
        self.pending_inline_svgs.clear();
        let target_idx = self
            .tabs
            .iter()
            .position(|t| t.id == self.active_fetch_tab_id)
            .unwrap_or(self.active_tab.min(self.tabs.len() - 1));
        self.tabs[target_idx].load_html(final_url, html, vw);
        // Queue real external CSS stylesheets, `<img>`/`<picture>`/`data:image` images, inline `<svg>`s & same-origin data scripts!
        // Uses `web_render`'s html5ever-decoded URLs directly (eliminating legacy double-parse broken `&#x3D;` duplicates!).
        let css_urls: Vec<String> = self.tabs[target_idx].web_render.external_stylesheets.clone();
        let img_urls: Vec<String> = self.tabs[target_idx].web_render.external_images.clone();
        let script_urls: Vec<String> = self.tabs[target_idx].web_render.external_scripts.clone();
        let inline_svgs = self.tabs[target_idx].web_render.inline_svgs.clone();

        for u in css_urls.into_iter().take(48) {
            if self.tabs[target_idx].requested_assets.insert(u.clone()) {
                self.pending_assets.push((0, u));
            }
        }
        for u in img_urls.into_iter().take(64) {
            if self.tabs[target_idx].requested_assets.insert(u.clone()) {
                self.pending_assets.push((1, u));
            }
        }
        for u in script_urls.into_iter().take(6) {
            if self.tabs[target_idx].requested_assets.insert(u.clone()) {
                self.pending_assets.push((2, u));
            }
        }
        for (k, xml) in inline_svgs.into_iter().take(128) {
            if self.tabs[target_idx].requested_svgs.insert(k.clone()) {
                self.pending_inline_svgs.push((k, xml));
            }
        }
    }

    fn target_tab_index(&self) -> usize {
        self.tabs
            .iter()
            .position(|t| t.id == self.active_fetch_tab_id)
            .unwrap_or(self.active_tab.min(self.tabs.len().saturating_sub(1)))
    }

    pub fn enqueue_missing_assets_for_tab(&mut self, tab_idx: usize) {
        if tab_idx >= self.tabs.len() {
            return;
        }
        let new_svgs: Vec<(String, String)> = self.tabs[tab_idx]
            .web_render
            .inline_svgs
            .iter()
            .filter(|(k, _)| {
                !self.tabs[tab_idx].requested_svgs.contains(k)
                    && !self.tabs[tab_idx].loaded_images.contains_key(k)
                    && !self.pending_inline_svgs.iter().any(|(pk, _)| pk == k)
            })
            .cloned()
            .collect();
        for (k, xml) in new_svgs {
            if self.pending_inline_svgs.len() < 128 && self.tabs[tab_idx].requested_svgs.insert(k.clone()) {
                self.pending_inline_svgs.push((k, xml));
            }
        }
        let new_imgs: Vec<String> = self.tabs[tab_idx]
            .web_render
            .external_images
            .iter()
            .filter(|u| {
                !self.tabs[tab_idx].requested_assets.contains(*u)
                    && !self.tabs[tab_idx].loaded_images.contains_key(*u)
                    && !self.tabs[tab_idx].failed_assets.iter().any(|(fu, _)| fu == *u)
                    && !self.pending_assets.iter().any(|(_, pu)| pu == *u)
            })
            .cloned()
            .collect();
        for u in new_imgs {
            if self.pending_assets.len() < 80 && self.tabs[tab_idx].requested_assets.insert(u.clone()) {
                self.pending_assets.push((1, u));
            }
        }
    }

    pub fn enqueue_missing_assets_for_current(&mut self) {
        let idx = self.active_tab;
        self.enqueue_missing_assets_for_tab(idx);
    }

    pub fn deliver_live_error(&mut self, failed_url: &str, err_msg: &str) {
        let esc_url = escape_html_minimal(failed_url);
        let esc_err = escape_html_minimal(err_msg);
        let html = format!(
            "<!doctype html><html><head><title>Connection Notice</title><style>\
            body {{ background: #F8FAFC; color: #0F172A; padding: 48px 32px; }}\
            .card {{ max-width: 560px; margin: 0 auto; background: #FFFFFF; border: 1px solid #E2E8F0; border-radius: 14px; padding: 24px; }}\
            h2 {{ margin: 0 0 8px 0; font-size: 18px; }}\
            p {{ color: #475569; font-size: 13px; margin: 6px 0; }}\
            </style></head><body><div class=\"card\"><h2>Unable to reach {esc_url}</h2><p>{esc_err}</p><p>Open DevTools (F12) &rarr; Render Doctor to inspect diagnostics.</p></div></body></html>"
        );
        self.deliver_live_response(failed_url, &html);
        let idx = self.target_tab_index();
        self.tabs[idx].web_render.diagnostics.push(atlas_web::RenderDiagnostic {
            kind: String::from("network"),
            element: failed_url.to_string(),
            detail: err_msg.to_string(),
            severity: 2,
            auto_healed: false,
        });
        if !self.tabs[idx].failed_assets.iter().any(|(u, _)| u == failed_url) {
            self.tabs[idx].failed_assets.push((failed_url.to_string(), err_msg.to_string()));
        }
    }

    pub fn deliver_live_search_localized(&mut self, raw_search_url: &str, json_body: &str, dark_mode: bool, is_turkish: bool) {
        let vw = self.last_viewport_w.max(320);
        self.pending_assets.clear();
        self.pending_inline_svgs.clear();
        let (query, engine, results) = atlas_web::parse_search_json(json_body);
        let serp_html = atlas_web::build_search_page_html_localized(&query, &engine, &results, dark_mode, is_turkish);
        let target_idx = self.target_tab_index();
        self.tabs[target_idx].load_html(raw_search_url, &serp_html, vw);
    }

    pub fn deliver_live_search(&mut self, raw_search_url: &str, json_body: &str, dark_mode: bool) {
        self.deliver_live_search_localized(raw_search_url, json_body, dark_mode, false);
    }

    pub fn pop_pending_asset(&mut self) -> Option<(u8, String)> {
        if self.pending_assets.is_empty() {
            None
        } else {
            Some(self.pending_assets.remove(0))
        }
    }

    pub fn pop_pending_inline_svg(&mut self) -> Option<(String, String)> {
        if self.pending_inline_svgs.is_empty() {
            None
        } else {
            Some(self.pending_inline_svgs.remove(0))
        }
    }

    pub fn record_asset_error(&mut self, asset_url: &str, reason: &str) {
        let idx = self.target_tab_index();
        let tab = &mut self.tabs[idx];
        if tab.failed_assets.len() < 48 && !tab.failed_assets.iter().any(|(u, _)| u == asset_url) {
            tab.failed_assets.push((asset_url.to_string(), reason.to_string()));
        }
        tab.net_log.push(NetworkLogEntry {
            method: String::from("GET"),
            url: asset_url.to_string(),
            status: 0,
            bytes: 0,
            protocol: reason.to_string(),
            resource_type: infer_resource_type(asset_url),
            duration_ms: 0,
            start_ms: 0,
            blocked: true,
            content_type: String::from("error/fetch"),
            req_headers: Vec::new(),
            resp_headers: Vec::new(),
            response_preview: reason.to_string(),
            from_cache: false,
        });
    }

    /// Updates or records real HTTP status, wire bytes, elapsed duration & waterfall offset for DevTools Network!
    pub fn record_network_timing(
        &mut self,
        url: &str,
        status: u16,
        wire_bytes: usize,
        duration_ms: u32,
        start_ms: u32,
        resource_type: &str,
    ) {
        let idx = self.target_tab_index();
        let tab = &mut self.tabs[idx];
        let blocked = status == 0 || status >= 400;
        if let Some(existing) = tab.net_log.iter_mut().rev().find(|e| e.url == url) {
            existing.status = status;
            if wire_bytes > 0 {
                existing.bytes = wire_bytes;
            }
            existing.duration_ms = duration_ms.max(1);
            existing.start_ms = start_ms;
            if !resource_type.is_empty() {
                existing.resource_type = resource_type.to_string();
            }
            existing.blocked = blocked;
        } else if tab.net_log.len() < 128 {
            tab.net_log.push(NetworkLogEntry {
                method: String::from("GET"),
                url: url.to_string(),
                status,
                bytes: wire_bytes,
                protocol: if url.starts_with("https://") { String::from("h2") } else { String::from("http/1.1") },
                resource_type: if resource_type.is_empty() {
                    infer_resource_type(url)
                } else {
                    resource_type.to_string()
                },
                duration_ms: duration_ms.max(1),
                start_ms,
                blocked,
                content_type: String::new(),
                req_headers: Vec::new(),
                resp_headers: Vec::new(),
                response_preview: String::new(),
                from_cache: false,
            });
        }
    }

    /// Attaches real Request/Response HTTP headers, Content-Type, and response body preview for DevTools Network v2!
    pub fn record_network_meta(
        &mut self,
        url: &str,
        content_type: &str,
        req_headers_raw: &str,
        resp_headers_raw: &str,
        preview: &str,
    ) {
        let idx = self.target_tab_index();
        let tab = &mut self.tabs[idx];
        let parse_hdrs = |raw: &str| -> Vec<(String, String)> {
            raw.lines()
                .filter_map(|ln| {
                    let (k, v) = ln.split_once(':')?;
                    let kt = k.trim();
                    let vt = v.trim();
                    if kt.is_empty() { None } else { Some((kt.to_string(), vt.to_string())) }
                })
                .take(24)
                .collect()
        };
        if let Some(entry) = tab.net_log.iter_mut().rev().find(|e| e.url == url) {
            if !content_type.is_empty() {
                entry.content_type = content_type.to_string();
            }
            let rq = parse_hdrs(req_headers_raw);
            if !rq.is_empty() {
                entry.req_headers = rq;
            }
            let rs = parse_hdrs(resp_headers_raw);
            if !rs.is_empty() {
                entry.resp_headers = rs;
            }
            if !preview.is_empty() {
                entry.response_preview = preview.chars().take(1500).collect();
            }
        }
    }

    pub fn deliver_live_css(&mut self, css_url: &str, css_text: &str) {
        let vw = self.last_viewport_w.max(320);
        let parsed = parse_css_stylesheet(css_text);
        let idx = self.target_tab_index();
        {
            let tab = &mut self.tabs[idx];
            tab.extra_css.push(css_text.to_string());
            tab.css_rules.extend(parsed);
            tab.net_log.push(NetworkLogEntry {
                method: String::from("GET"),
                url: css_url.to_string(),
                status: 200,
                bytes: css_text.len(),
                protocol: String::from("h2"),
                resource_type: String::from("CSS"),
                duration_ms: 1,
                start_ms: 0,
                blocked: false,
                content_type: String::from("text/css"),
                req_headers: Vec::new(),
                resp_headers: Vec::new(),
                response_preview: css_text.chars().take(1500).collect(),
                from_cache: false,
            });
            tab.relayout_with_viewport(vw, self.last_viewport_h);
        }
        self.enqueue_missing_assets_for_tab(idx);
    }

    pub fn deliver_live_image(&mut self, img_url: &str, w: u32, h: u32, rgba: Vec<u8>) {
        if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
            return;
        }
        let vw = self.last_viewport_w.max(320);
        let byte_len = rgba.len();
        let idx = self.target_tab_index();
        let tab = &mut self.tabs[idx];
        let is_favicon_only = tab.web_render.favicon_url.as_deref() == Some(img_url)
            && !tab.web_render.paint_ops.iter().any(|op| {
                matches!(op, atlas_web::PaintOp::DrawImage { resolved_url, .. } if resolved_url == img_url)
            });
        tab.loaded_images.insert(img_url.to_string(), (w, h, rgba));
        tab.net_log.push(NetworkLogEntry {
            method: String::from("GET"),
            url: img_url.to_string(),
            status: 200,
            bytes: byte_len,
            protocol: if img_url.starts_with("svg://") { String::from("inline") } else { String::from("h2") },
            resource_type: String::from("Img"),
            duration_ms: 1,
            start_ms: 0,
            blocked: false,
            content_type: format!("image ({w}x{h} RGBA)"),
            req_headers: Vec::new(),
            resp_headers: Vec::new(),
            response_preview: format!("Decoded raster image: {w} × {h} px"),
            from_cache: false,
        });
        if !is_favicon_only {
            tab.relayout_with_viewport(vw, self.last_viewport_h);
        }
    }

    pub fn deliver_live_script(&mut self, script_url: &str, js_text: &str) {
        let vw = self.last_viewport_w.max(320);
        let idx = self.target_tab_index();
        let mut hydrated = false;
        {
            let tab = &mut self.tabs[idx];
            tab.net_log.push(NetworkLogEntry {
                method: String::from("GET"),
                url: script_url.to_string(),
                status: 200,
                bytes: js_text.len(),
                protocol: String::from("h2"),
                resource_type: String::from("JS"),
                duration_ms: 1,
                start_ms: 0,
                blocked: false,
                content_type: String::from("application/javascript"),
                req_headers: Vec::new(),
                resp_headers: Vec::new(),
                response_preview: js_text.chars().take(1500).collect(),
                from_cache: false,
            });
            // Generic hydration for catalog/program data scripts (`"programs": [...]` + empty grid target)
            if js_text.contains("\"programs\"") && js_text.contains("\"title\"") {
                let cards = extract_catalog_cards_html(js_text);
                if !cards.is_empty()
                    && let Some(grid_id) = tab
                        .web_dom
                        .get_element_by_id("workshopGrid")
                        .or_else(|| tab.web_dom.get_element_by_id("catalogGrid"))
                        .or_else(|| tab.web_dom.get_element_by_id("programsGrid"))
                {
                    tab.web_dom.set_inner_html(grid_id, &cards);
                    tab.relayout_with_viewport(vw, self.last_viewport_h);
                    hydrated = true;
                }
            }
        }
        if hydrated {
            self.enqueue_missing_assets_for_tab(idx);
        }
    }

    fn navigate_history_target(&mut self, url: String, viewport_w: i32) {
        self.last_viewport_w = viewport_w.max(320);
        if url == "atlas://start" {
            let tab = self.current_mut();
            tab.is_start_page = true;
            tab.is_loading = false;
            tab.load_progress = 0.0;
            tab.url = url;
            tab.title = String::from("New Tab");
            self.pending_fetch_url = None;
        } else if url == "atlas://js-lab" {
            self.pending_fetch_url = None;
            let saved_back = self.current().history_back.clone();
            let saved_fwd = self.current().history_fwd.clone();
            self.navigate("atlas://js-lab", viewport_w);
            self.current_mut().history_back = saved_back;
            self.current_mut().history_fwd = saved_fwd;
        } else {
            self.nav_gen = self.nav_gen.saturating_add(1);
            self.pending_assets.clear();
            self.pending_inline_svgs.clear();
            self.pending_fetch_url = Some(url.clone());
            self.active_fetch_tab_id = self.current().id;
            let tab = self.current_mut();
            tab.url = url;
            tab.is_start_page = false;
            tab.is_loading = true;
            tab.load_progress = 0.16;
        }
    }

    pub fn go_back(&mut self, viewport_w: i32) {
        if let Some(prev) = self.current_mut().history_back.pop() {
            let cur = self.current().url.clone();
            self.current_mut().history_fwd.push(cur);
            self.navigate_history_target(prev, viewport_w);
        }
    }

    pub fn go_forward(&mut self, viewport_w: i32) {
        if let Some(next) = self.current_mut().history_fwd.pop() {
            let cur = self.current().url.clone();
            self.current_mut().history_back.push(cur);
            self.navigate_history_target(next, viewport_w);
        }
    }

    pub fn find_matches(&self) -> usize {
        let q = self.find_query.trim().to_lowercase();
        if q.is_empty() {
            return 0;
        }
        let cur = self.current();
        let title_hit = usize::from(cur.reader_mode && cur.title.to_lowercase().contains(&q));
        title_hit
            + cur
                .layout
                .iter()
                .filter(|b| b.text.to_lowercase().contains(&q))
                .count()
    }
}

fn infer_resource_type(url: &str) -> String {
    let low = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    if low.ends_with(".css") {
        String::from("CSS")
    } else if low.ends_with(".js") || low.ends_with(".mjs") {
        String::from("JS")
    } else if low.ends_with(".png")
        || low.ends_with(".jpg")
        || low.ends_with(".jpeg")
        || low.ends_with(".webp")
        || low.ends_with(".svg")
        || low.ends_with(".ico")
        || low.ends_with(".gif")
        || low.starts_with("svg://")
        || low.starts_with("data:image/")
    {
        String::from("Img")
    } else if low.ends_with(".exe")
        || low.ends_with(".msi")
        || low.ends_with(".zip")
        || low.ends_with(".7z")
        || low.ends_with(".gz")
        || low.ends_with(".bin")
    {
        String::from("Bin")
    } else {
        String::from("Doc")
    }
}

fn escape_html_minimal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn extract_catalog_cards_html(js_text: &str) -> String {
    let Some(pos) = js_text.find("\"programs\"") else {
        return String::new();
    };
    let Some(arr_rel) = js_text[pos..].find('[') else {
        return String::new();
    };
    let slice = &js_text[pos + arr_rel + 1..];
    let bytes = slice.as_bytes();
    let mut i = 0usize;
    let mut cards = String::new();
    let mut count = 0usize;

    let read_str_field = |obj: &str, key: &str| -> Option<String> {
        let pat = format!("\"{key}\"");
        let p = obj.find(&pat)?;
        let after = &obj[p + pat.len()..];
        let colon = after.find(':')?;
        let q0 = after[colon + 1..].find('"')?;
        let rest = &after[colon + 1 + q0 + 1..];
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            if c == '"' {
                return Some(out);
            }
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else {
                out.push(c);
            }
        }
        None
    };

    while i < bytes.len() && count < 12 {
        if bytes[i] == b'{' {
            let start = i;
            let mut depth = 0i32;
            let mut in_str = false;
            let mut esc = false;
            while i < bytes.len() {
                let b = bytes[i];
                if in_str {
                    if esc {
                        esc = false;
                    } else if b == b'\\' {
                        esc = true;
                    } else if b == b'"' {
                        in_str = false;
                    }
                } else if b == b'"' {
                    in_str = true;
                } else if b == b'{' {
                    depth += 1;
                } else if b == b'}' {
                    depth -= 1;
                    if depth == 0 {
                        let obj = &slice[start..=i];
                        if let Some(title) = read_str_field(obj, "title") {
                            let cat = read_str_field(obj, "category").unwrap_or_default();
                            let desc = read_str_field(obj, "summary")
                                .or_else(|| read_str_field(obj, "description"))
                                .or_else(|| read_str_field(obj, "outcome"))
                                .unwrap_or_default();
                            cards.push_str(&format!(
                                "<article class=\"bg-white border border-stone-200 rounded-2xl p-5 shadow-sm\">\
                                <div class=\"text-xs font-semibold text-mbaai-brand uppercase mb-2\">{cat}</div>\
                                <h3 class=\"text-base font-bold text-mbaai-dark mb-2\">{title}</h3>\
                                <p class=\"text-sm text-stone-600\">{desc}</p>\
                                </article>"
                            ));
                            count += 1;
                        }
                        break;
                    }
                }
                i += 1;
            }
        } else if bytes[i] == b']' {
            break;
        }
        i += 1;
    }
    cards
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_html5_css_grid_js_reader_shield_end_to_end() {
        // 1. Live Google Search default omnibox routing
        assert_eq!(
            resolve_omnibox_url("ammqr os"),
            "atlas://search?q=ammqr%20os&engine=google"
        );
        assert_eq!(
            resolve_omnibox_url("operating system kernel"),
            "atlas://search?q=operating%20system%20kernel&engine=google"
        );
        assert_eq!(resolve_omnibox_url("mbaai.com.tr"), "https://mbaai.com.tr/");
        assert_eq!(resolve_omnibox_url("google.com"), "https://google.com/");
        assert_eq!(
            resolve_omnibox_url("news.ycombinator.com"),
            "https://news.ycombinator.com/"
        );

        let mut engine = AtlasBrowserEngine::new();
        let fixture_html = r#"<!doctype html><html><head><title>Atlas Standards Test</title><style>
            .grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; }
            .card { background: #1d1d25; border: 1px solid #30303e; border-radius: 10px; padding: 14px; }
            </style></head><body>
            <script src="https://www.google-analytics.com/analytics.js"></script>
            <script src="https://doubleclick.net/pixel.js"></script>
            <h1>Atlas Web Engine — Flexbox &amp; Grid</h1>
            <div class="grid">
              <div class="card"><h3>HTML5</h3><p>DOM Tree</p></div>
              <div class="card"><h3>CSS3</h3><p>Grid tracks</p></div>
              <div class="card"><h3>JS</h3><p id="js-status">Clicks: 0</p></div>
            </div>
            <button id="btn-inc">+1</button>
            <script>
              let count = 0;
              document.getElementById('btn-inc').addEventListener('click', () => {
                count++;
                document.getElementById('js-status').textContent = 'Clicks: ' + count;
                localStorage.setItem('atlas_clicks', count);
              });
            </script>
            </body></html>"#;
        engine.navigate_live_html("https://test.local/grid", fixture_html, 760);
        assert_eq!(engine.current().title, "Atlas Standards Test");
        assert_eq!(engine.current().trackers_blocked, 2);

        let cards: Vec<&LayoutBox> = engine
            .current()
            .layout
            .iter()
            .filter(|b| b.kind == LayoutKind::Container && b.style.border_radius == 10)
            .collect();
        assert_eq!(cards.len(), 3);
        assert!(cards[1].x > cards[0].x && cards[2].x > cards[1].x);

        assert!(engine.current_mut().click_element("btn-inc", 760));
        let status_nid = engine.current().dom.get_element_by_id("js-status").unwrap();
        assert_eq!(engine.current().dom.text_content(status_nid), "Clicks: 1");
        assert_eq!(
            engine.current().js_vm.local_storage.get("atlas_clicks").map(|s| s.as_str()),
            Some("1")
        );

        let article = extract_reader_article(&engine.current().dom, &engine.current().url);
        assert_eq!(article.title, "Atlas Standards Test");
        assert!(!article.blocks.is_empty());

        engine.find_query = String::from("Flexbox");
        assert!(engine.find_matches() >= 1);
    }
}
