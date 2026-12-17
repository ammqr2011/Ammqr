// SPDX-License-Identifier: GPL-3.0-only

//! Ladybird `LibWeb/HTML` + `LibWeb/DOM` modeled HTML5 Tokenizer, Entity Decoder & DOM Tree.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Document,
    Element {
        tag: String,
        attrs: BTreeMap<String, String>,
        classes: Vec<String>,
    },
    Text(String),
}

#[derive(Clone, Debug)]
pub struct DomNode {
    pub id: usize,
    pub parent: Option<usize>,
    pub kind: NodeKind,
    pub children: Vec<usize>,
}

impl DomNode {
    pub fn tag(&self) -> Option<&str> {
        match &self.kind {
            NodeKind::Element { tag, .. } => Some(tag.as_str()),
            _ => None,
        }
    }

    pub fn attr(&self, key: &str) -> Option<&str> {
        match &self.kind {
            NodeKind::Element { attrs, .. } => attrs.get(key).map(String::as_str),
            _ => None,
        }
    }

    pub fn dom_id(&self) -> Option<&str> {
        self.attr("id")
    }

    pub fn classes(&self) -> &[String] {
        match &self.kind {
            NodeKind::Element { classes, .. } => classes.as_slice(),
            _ => &[],
        }
    }

    pub fn has_class(&self, cls: &str) -> bool {
        self.classes().iter().any(|c| c == cls)
    }

    pub fn data_lucide(&self) -> Option<&str> {
        self.attr("data-lucide")
    }
}

#[derive(Clone, Debug)]
pub struct DomTree {
    pub nodes: Vec<DomNode>,
}

impl DomTree {
    pub fn new() -> Self {
        Self {
            nodes: vec![DomNode {
                id: 0,
                parent: None,
                kind: NodeKind::Document,
                children: Vec::new(),
            }],
        }
    }

    pub fn push_node(&mut self, parent: usize, kind: NodeKind) -> usize {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            id,
            parent: Some(parent),
            kind,
            children: Vec::new(),
        });
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.push(id);
        }
        id
    }

    pub fn get_element_by_id(&self, target_id: &str) -> Option<usize> {
        self.nodes
            .iter()
            .find(|n| n.dom_id() == Some(target_id))
            .map(|n| n.id)
    }

    pub fn find_first_tag(&self, target_tag: &str) -> Option<usize> {
        self.nodes
            .iter()
            .find(|n| n.tag() == Some(target_tag))
            .map(|n| n.id)
    }

    pub fn text_content(&self, nid: usize) -> String {
        let mut out = String::new();
        self.collect_text_rec(nid, &mut out);
        collapse_whitespace(&out)
    }

    fn collect_text_rec(&self, nid: usize, out: &mut String) {
        let Some(n) = self.nodes.get(nid) else { return };
        match &n.kind {
            NodeKind::Text(t) => {
                out.push_str(t);
            }
            NodeKind::Element { tag, .. } if matches!(tag.as_str(), "script" | "style" | "noscript" | "template") => {}
            NodeKind::Element { tag, .. } if tag == "br" => out.push('\n'),
            NodeKind::Element { tag, .. } => {
                let is_block = !matches!(
                    tag.as_str(),
                    "span" | "a" | "strong" | "b" | "em" | "i" | "u" | "s" | "small" | "mark" | "code" | "label" | "time" | "abbr" | "sup" | "sub" | "font"
                );
                if is_block && !out.is_empty() && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
                for &cid in &n.children {
                    self.collect_text_rec(cid, out);
                }
                if is_block && !out.is_empty() && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
            }
            NodeKind::Document => {
                for &cid in &n.children {
                    self.collect_text_rec(cid, out);
                }
            }
        }
    }

    pub fn raw_text_content(&self, nid: usize) -> String {
        let mut out = String::new();
        let Some(n) = self.nodes.get(nid) else { return out };
        for &cid in &n.children {
            if let Some(DomNode { kind: NodeKind::Text(t), .. }) = self.nodes.get(cid) {
                out.push_str(t);
            }
        }
        out
    }

    pub fn has_ancestor_tag(&self, nid: usize, tags: &[&str]) -> bool {
        let mut cur = self.nodes.get(nid).and_then(|n| n.parent);
        while let Some(pid) = cur {
            let Some(p) = self.nodes.get(pid) else { break };
            if let Some(t) = p.tag()
                && tags.contains(&t)
            {
                return true;
            }
            cur = p.parent;
        }
        false
    }

    pub fn collect_tag_raw_text(&self, target_tag: &str) -> Vec<String> {
        let mut out = Vec::new();
        for n in &self.nodes {
            if n.tag() == Some(target_tag) && !self.has_ancestor_tag(n.id, &["noscript", "template"]) {
                let raw = self.raw_text_content(n.id);
                if !raw.trim().is_empty() {
                    out.push(raw);
                }
            }
        }
        out
    }

    /// Serializes an inline `<svg>` DOM subtree into a standalone XML document with `xmlns`,
    /// explicit `width`/`height`, and `currentColor` replaced by the computed CSS text color
    /// so browser/host SVG rasterizers render gradients, Bezier `<path>`s, and icons pixel-perfectly.
    pub fn serialize_svg_standalone(&self, nid: usize, color_hex: &str, w: i32, h: i32) -> String {
        let mut out = String::new();
        self.write_svg_node(nid, color_hex, Some((w, h)), &mut out);
        out
    }

    fn write_svg_node(&self, nid: usize, color_hex: &str, root_dims: Option<(i32, i32)>, out: &mut String) {
        let Some(node) = self.nodes.get(nid) else { return };
        match &node.kind {
            NodeKind::Text(t) => {
                for ch in t.chars() {
                    match ch {
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        '&' => out.push_str("&amp;"),
                        _ => out.push(ch),
                    }
                }
            }
            NodeKind::Element { tag, attrs, .. } => {
                // Skip unsafe script/foreignObject or legacy IE8 external <image>/<img> fallbacks inside SVG
                if matches!(tag.as_str(), "script" | "foreignobject" | "img")
                    || (tag == "image" && !attrs.values().any(|v| v.starts_with("data:")))
                {
                    return;
                }
                let canonical_tag = match tag.as_str() {
                    "lineargradient" => "linearGradient",
                    "radialgradient" => "radialGradient",
                    "clippath" => "clipPath",
                    "textpath" => "textPath",
                    "fegaussianblur" => "feGaussianBlur",
                    "fecolormatrix" => "feColorMatrix",
                    "feoffset" => "feOffset",
                    "fedropshadow" => "feDropShadow",
                    "femerge" => "feMerge",
                    "femergenode" => "feMergeNode",
                    "feblend" => "feBlend",
                    "feflood" => "feFlood",
                    "fecomposite" => "feComposite",
                    other => other,
                };
                out.push('<');
                out.push_str(canonical_tag);
                let mut has_xmlns = false;
                let mut has_viewbox = false;
                for (k, v) in attrs {
                    let kl = k.to_ascii_lowercase();
                    if kl.starts_with("on") {
                        continue;
                    }
                    if kl == "style" {
                        let low_v = v.to_ascii_lowercase();
                        if low_v.contains("expression(") || low_v.contains("javascript:") || low_v.contains("http://") || low_v.contains("https://") {
                            continue;
                        }
                    }
                    if root_dims.is_some() && (kl == "width" || kl == "height") {
                        continue;
                    }
                    if kl == "xmlns" {
                        has_xmlns = true;
                    }
                    if kl == "viewbox" {
                        has_viewbox = true;
                    }
                    let attr_name = match kl.as_str() {
                        "viewbox" => "viewBox",
                        "preserveaspectratio" => "preserveAspectRatio",
                        "gradientunits" => "gradientUnits",
                        "gradienttransform" => "gradientTransform",
                        "clippathunits" => "clipPathUnits",
                        "patternunits" => "patternUnits",
                        "patterntransform" => "patternTransform",
                        "spreadmethod" => "spreadMethod",
                        "stddeviation" => "stdDeviation",
                        "markerwidth" => "markerWidth",
                        "markerheight" => "markerHeight",
                        "refx" => "refX",
                        "refy" => "refY",
                        "basefrequency" => "baseFrequency",
                        "textlength" => "textLength",
                        "startoffset" => "startOffset",
                        "pathlength" => "pathLength",
                        _ => k.as_str(),
                    };
                    let val = v
                        .replace("currentColor", color_hex)
                        .replace("currentcolor", color_hex);
                    out.push(' ');
                    out.push_str(attr_name);
                    out.push_str("=\"");
                    for ch in val.chars() {
                        match ch {
                            '"' => out.push_str("&quot;"),
                            '<' => out.push_str("&lt;"),
                            '>' => out.push_str("&gt;"),
                            '&' => out.push_str("&amp;"),
                            _ => out.push(ch),
                        }
                    }
                    out.push('"');
                }
                if let Some((rw, rh)) = root_dims {
                    if !has_xmlns {
                        out.push_str(" xmlns=\"http://www.w3.org/2000/svg\"");
                    }
                    if !has_viewbox {
                        let vw = attrs.get("width").and_then(|s| s.trim_end_matches("px").parse::<f32>().ok()).unwrap_or(rw as f32).max(1.0);
                        let vh = attrs.get("height").and_then(|s| s.trim_end_matches("px").parse::<f32>().ok()).unwrap_or(rh as f32).max(1.0);
                        out.push_str(&alloc::format!(" viewBox=\"0 0 {} {}\"", vw as i32, vh as i32));
                    }
                    out.push_str(&alloc::format!(" width=\"{rw}\" height=\"{rh}\""));
                    if !attrs.contains_key("color") {
                        out.push_str(&alloc::format!(" color=\"{color_hex}\""));
                    }
                    let style_sets_fill = attrs
                        .get("style")
                        .is_some_and(|sv| sv.to_ascii_lowercase().contains("fill"));
                    if !attrs.contains_key("fill") && !style_sets_fill && !self.svg_is_stroke_only(nid) {
                        out.push_str(&alloc::format!(" fill=\"{color_hex}\""));
                    }
                }
                if node.children.is_empty() {
                    out.push_str("/>");
                } else {
                    out.push('>');
                    for &cid in &node.children {
                        self.write_svg_node(cid, color_hex, None, out);
                    }
                    out.push_str("</");
                    out.push_str(canonical_tag);
                    out.push('>');
                }
            }
            NodeKind::Document => {}
        }
    }

    fn svg_is_stroke_only(&self, root_nid: usize) -> bool {
        let mut saw_stroke = false;
        let mut saw_explicit_fill = false;
        let mut saw_style_tag = false;
        self.scan_svg_paint_hints(root_nid, 0, &mut saw_stroke, &mut saw_explicit_fill, &mut saw_style_tag);
        saw_style_tag || (saw_stroke && !saw_explicit_fill)
    }

    fn scan_svg_paint_hints(
        &self,
        nid: usize,
        depth: u8,
        saw_stroke: &mut bool,
        saw_explicit_fill: &mut bool,
        saw_style_tag: &mut bool,
    ) {
        if depth > 6 {
            return;
        }
        let Some(node) = self.nodes.get(nid) else { return };
        if let NodeKind::Element { tag, attrs, .. } = &node.kind {
            if tag == "style" {
                *saw_style_tag = true;
            }
            if let Some(st_attr) = attrs.get("stroke") {
                let s = st_attr.trim();
                if !s.is_empty() && !s.eq_ignore_ascii_case("none") {
                    *saw_stroke = true;
                }
            }
            if let Some(f_attr) = attrs.get("fill") {
                let f = f_attr.trim();
                if !f.is_empty() && !f.eq_ignore_ascii_case("none") {
                    *saw_explicit_fill = true;
                }
            }
            if let Some(css) = attrs.get("style") {
                let low = css.to_ascii_lowercase();
                if low.contains("stroke:") && !low.contains("stroke:none") && !low.contains("stroke: none") {
                    *saw_stroke = true;
                }
                if low.contains("fill:") && !low.contains("fill:none") && !low.contains("fill: none") {
                    *saw_explicit_fill = true;
                }
            }
            for &cid in &node.children {
                self.scan_svg_paint_hints(cid, depth + 1, saw_stroke, saw_explicit_fill, saw_style_tag);
            }
        }
    }

    /// Resolves `<base href="...">` against `doc_url` if present in the document.
    pub fn effective_base_url(&self, doc_url: &str) -> String {
        for n in &self.nodes {
            if n.tag() == Some("base")
                && !self.has_ancestor_tag(n.id, &["noscript", "template"])
                && let Some(href) = n.attr("href").map(str::trim).filter(|s| !s.is_empty())
                && let Some(resolved) = crate::resolve_url(doc_url, href)
            {
                return resolved;
            }
        }
        doc_url.to_string()
    }

    pub fn title(&self) -> String {
        for n in &self.nodes {
            if n.tag() == Some("title") {
                let t = self.text_content(n.id);
                if !t.is_empty() {
                    return t;
                }
            }
        }
        String::from("New Tab")
    }

    /// Discovers the best `<link rel="icon" | "shortcut icon" | "apple-touch-icon" href="...">` in `<head>`.
    pub fn discover_favicon_href(&self) -> Option<String> {
        let mut fallback: Option<String> = None;
        for n in &self.nodes {
            if n.tag() != Some("link") {
                continue;
            }
            let Some(rel) = n.attr("rel") else { continue };
            let rel_low = rel.to_ascii_lowercase();
            let is_icon = rel_low
                .split_whitespace()
                .any(|tok| tok == "icon" || tok == "apple-touch-icon")
                || rel_low.contains("shortcut icon");
            if !is_icon {
                continue;
            }
            let Some(href) = n.attr("href").map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let typ = n.attr("type").unwrap_or("").to_ascii_lowercase();
            // Prefer SVG or PNG icons first when multiple `<link rel="icon">` tags exist
            if typ.contains("svg") || typ.contains("png") || href.ends_with(".svg") || href.ends_with(".png") {
                return Some(href.to_string());
            }
            if fallback.is_none() {
                fallback = Some(href.to_string());
            }
        }
        fallback
    }

    /// Detaches `child` from its current parent (used by `html5ever::TreeSink` adoption agency).
    pub fn detach_node(&mut self, child: usize) {
        if let Some(old_parent) = self.nodes.get(child).and_then(|n| n.parent)
            && let Some(p) = self.nodes.get_mut(old_parent)
        {
            p.children.retain(|&c| c != child);
        }
        if let Some(c) = self.nodes.get_mut(child) {
            c.parent = None;
        }
    }

    /// Appends an existing arena node `child` under `parent` (preventing ancestor cycles).
    pub fn append_existing(&mut self, parent: usize, child: usize) {
        if parent == child || parent >= self.nodes.len() || child >= self.nodes.len() {
            return;
        }
        // Guard against ancestor cycles
        let mut cur = Some(parent);
        while let Some(id) = cur {
            if id == child {
                return;
            }
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }
        self.detach_node(child);
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }

    /// Inserts an existing arena node `child` under `parent` immediately before `before_sibling`.
    pub fn insert_existing_before(&mut self, parent: usize, child: usize, before_sibling: usize) {
        if parent == child || parent >= self.nodes.len() || child >= self.nodes.len() {
            return;
        }
        let mut cur = Some(parent);
        while let Some(id) = cur {
            if id == child {
                return;
            }
            cur = self.nodes.get(id).and_then(|n| n.parent);
        }
        self.detach_node(child);
        self.nodes[child].parent = Some(parent);
        if let Some(pos) = self.nodes[parent].children.iter().position(|&c| c == before_sibling) {
            self.nodes[parent].children.insert(pos, child);
        } else {
            self.nodes[parent].children.push(child);
        }
    }

    /// Replaces the children of an element by parsing an HTML5 fragment (`element.innerHTML = ...`).
    pub fn set_inner_html(&mut self, target_nid: usize, html_fragment: &str) {
        if target_nid >= self.nodes.len() {
            return;
        }
        let ctx_tag = self.nodes[target_nid].tag().unwrap_or("div").to_string();
        self.nodes[target_nid].children.clear();
        let sub = parse_html5_fragment(&ctx_tag, html_fragment);
        // `html5ever::parse_fragment` wraps fragment nodes inside a synthetic `<html>` child of Document (0)
        let src_root = if sub.nodes[0].children.len() == 1
            && sub.nodes[sub.nodes[0].children[0]].tag() == Some("html")
        {
            sub.nodes[0].children[0]
        } else {
            0
        };
        self.import_children_from(&sub, src_root, target_nid);
    }

    /// Replaces the text content of the element with `id == target_id` (`el.textContent = ...`).
    pub fn set_text_by_id(&mut self, target_id: &str, new_text: &str) -> bool {
        let Some(nid) = self.get_element_by_id(target_id) else {
            return false;
        };
        self.nodes[nid].children.clear();
        self.push_node(nid, NodeKind::Text(new_text.to_string()));
        true
    }

    /// Toggles a CSS class on the element with `id == target_id` (`el.classList.toggle(cls)`).
    pub fn toggle_class_by_id(&mut self, target_id: &str, cls: &str) -> bool {
        let Some(nid) = self.get_element_by_id(target_id) else {
            return false;
        };
        if let NodeKind::Element { classes, attrs, .. } = &mut self.nodes[nid].kind {
            if let Some(pos) = classes.iter().position(|c| c == cls) {
                classes.remove(pos);
            } else {
                classes.push(cls.to_string());
            }
            attrs.insert(String::from("class"), classes.join(" "));
            return true;
        }
        false
    }

    /// Adds or removes a CSS class on the element with `id == target_id`.
    pub fn set_class_by_id(&mut self, target_id: &str, cls: &str, add: bool) -> bool {
        let Some(nid) = self.get_element_by_id(target_id) else {
            return false;
        };
        if let NodeKind::Element { classes, attrs, .. } = &mut self.nodes[nid].kind {
            if add {
                if !classes.iter().any(|c| c == cls) {
                    classes.push(cls.to_string());
                }
            } else {
                classes.retain(|c| c != cls);
            }
            attrs.insert(String::from("class"), classes.join(" "));
            return true;
        }
        false
    }

    /// Sets an inline CSS property (e.g. `display`) on the element with `id == target_id`.
    pub fn set_inline_style_prop_by_id(&mut self, target_id: &str, prop: &str, value: &str) -> bool {
        let Some(nid) = self.get_element_by_id(target_id) else {
            return false;
        };
        if let NodeKind::Element { attrs, .. } = &mut self.nodes[nid].kind {
            let mut decls: Vec<String> = attrs
                .get("style")
                .map(|s| {
                    s.split(';')
                        .map(str::trim)
                        .filter(|d| {
                            !d.is_empty()
                                && d.split_once(':')
                                    .is_none_or(|(k, _)| !k.trim().eq_ignore_ascii_case(prop))
                        })
                        .map(ToString::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if !value.trim().is_empty() {
                decls.push(alloc::format!("{prop}: {}", value.trim()));
            }
            attrs.insert(String::from("style"), decls.join("; "));
            return true;
        }
        false
    }

    /// Executes inline DOM JavaScript statements (e.g. `onclick="..."` or `<script>`) directly
    /// against this `atlas-web` `DomTree` (`getElementById(...).textContent = '...'`,
    /// `.innerHTML = '...'`, `.classList.toggle/add/remove('...')`, `.style.display = '...'`),
    /// including resolving zero-arg helper functions (`toggleMobileMenu()`) declared in `<script>` tags!
    pub fn execute_inline_js(&mut self, js: &str) -> bool {
        self.execute_inline_js_depth(js, 0)
    }

    fn execute_inline_js_depth(&mut self, js: &str, depth: u8) -> bool {
        if depth > 2 {
            return false;
        }
        let mut mutated = false;
        for stmt in split_js_statements(js) {
            let s = stmt.trim();
            if s.is_empty() {
                continue;
            }
            if !s.contains("getElementById(")
                && let Some(fn_name) = s.strip_suffix("()")
                && !fn_name.is_empty()
                && fn_name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$')
            {
                let sig = alloc::format!("function {fn_name}(");
                let scripts = self.collect_tag_raw_text("script");
                for raw in scripts {
                    if let Some(pos) = raw.find(&sig)
                        && let Some(open_rel) = raw[pos..].find('{')
                    {
                        let body_start = pos + open_rel + 1;
                        let mut d = 1i32;
                        let mut end = body_start;
                        let rb = raw.as_bytes();
                        while end < rb.len() && d > 0 {
                            if rb[end] == b'{' {
                                d += 1;
                            } else if rb[end] == b'}' {
                                d -= 1;
                                if d == 0 {
                                    break;
                                }
                            }
                            end += 1;
                        }
                        if end > body_start {
                            mutated |= self.execute_inline_js_depth(&raw[body_start..end], depth + 1);
                        }
                    }
                }
                continue;
            }
            let Some(id_pos) = s.find("getElementById(") else {
                continue;
            };
            let after_call = &s[id_pos + "getElementById(".len()..];
            let Some((target_id, after_id)) = extract_quoted_arg(after_call) else {
                continue;
            };
            if let Some(eq) = after_id.find(".textContent")
                && let Some(rhs) = after_id[eq..].split_once('=')
                && let Some((val, _)) = extract_quoted_arg(rhs.1.trim())
            {
                mutated |= self.set_text_by_id(target_id, val);
            } else if let Some(eq) = after_id.find(".innerHTML")
                && let Some(rhs) = after_id[eq..].split_once('=')
                && let Some((val, _)) = extract_quoted_arg(rhs.1.trim())
                && let Some(nid) = self.get_element_by_id(target_id)
            {
                self.set_inner_html(nid, val);
                mutated = true;
            } else if let Some(pos) = after_id.find(".style.display")
                && let Some(rhs) = after_id[pos..].split_once('=')
                && let Some((val, _)) = extract_quoted_arg(rhs.1.trim())
            {
                mutated |= self.set_inline_style_prop_by_id(target_id, "display", val);
            } else if let Some(pos) = after_id.find(".classList.toggle(")
                && let Some((cls, _)) = extract_quoted_arg(&after_id[pos + ".classList.toggle(".len()..])
            {
                mutated |= self.toggle_class_by_id(target_id, cls);
            } else if let Some(pos) = after_id.find(".classList.add(")
                && let Some((cls, _)) = extract_quoted_arg(&after_id[pos + ".classList.add(".len()..])
            {
                mutated |= self.set_class_by_id(target_id, cls, true);
            } else if let Some(pos) = after_id.find(".classList.remove(")
                && let Some((cls, _)) = extract_quoted_arg(&after_id[pos + ".classList.remove(".len()..])
            {
                mutated |= self.set_class_by_id(target_id, cls, false);
            }
        }
        mutated
    }
}

/// Structured DOM row for Atlas DevTools `Elements` inspector tree (clickable & syntax-colored!).
#[derive(Clone, Debug)]
pub struct DevToolsDomRow {
    pub node_id: usize,
    pub depth: u8,
    pub tag: String,
    pub id_attr: String,
    pub classes: String,
    pub text_snippet: String,
    pub is_text: bool,
}

impl DomTree {
    /// Returns up to `max_rows` structured DOM rows for interactive DevTools `Elements` inspection.
    pub fn devtools_dom_rows(&self, max_rows: usize) -> Vec<DevToolsDomRow> {
        let mut out = Vec::new();
        self.collect_devtools_rows(0, 0, max_rows, &mut out);
        out
    }

    fn collect_devtools_rows(&self, nid: usize, depth: u8, max_rows: usize, out: &mut Vec<DevToolsDomRow>) {
        if out.len() >= max_rows {
            return;
        }
        let Some(node) = self.nodes.get(nid) else { return };
        match &node.kind {
            NodeKind::Document => {
                for &cid in &node.children {
                    self.collect_devtools_rows(cid, 0, max_rows, out);
                }
            }
            NodeKind::Element { tag, attrs, classes } => {
                if matches!(tag.as_str(), "script" | "style" | "meta" | "link" | "noscript") {
                    return;
                }
                let id_attr = attrs.get("id").cloned().unwrap_or_default();
                let cls_str = classes.iter().take(3).cloned().collect::<Vec<_>>().join(" ");
                // Capture direct short inline text snippet if element has a single text child
                let direct_txt: String = if node.children.len() == 1 {
                    match self.nodes.get(node.children[0]).map(|c| &c.kind) {
                        Some(NodeKind::Text(t)) => t.trim().chars().take(38).collect(),
                        _ => String::new(),
                    }
                } else {
                    String::new()
                };
                out.push(DevToolsDomRow {
                    node_id: nid,
                    depth: depth.min(8),
                    tag: tag.clone(),
                    id_attr,
                    classes: cls_str,
                    text_snippet: direct_txt.clone(),
                    is_text: false,
                });
                if !direct_txt.is_empty() && node.children.len() == 1 {
                    return;
                }
                for &cid in &node.children {
                    self.collect_devtools_rows(cid, depth.saturating_add(1), max_rows, out);
                }
            }
            NodeKind::Text(t) => {
                let tr = t.trim();
                if !tr.is_empty() {
                    let snippet: String = tr.chars().take(48).collect();
                    out.push(DevToolsDomRow {
                        node_id: nid,
                        depth: depth.min(8),
                        tag: String::new(),
                        id_attr: String::new(),
                        classes: String::new(),
                        text_snippet: snippet,
                        is_text: true,
                    });
                }
            }
        }
    }
    /// Formats a clean live DOM tree preview for Atlas DevTools `Elements` tab!
    pub fn format_devtools_tree(&self, max_lines: usize) -> Vec<String> {
        let mut out = Vec::new();
        self.dump_devtools_rec(0, 0, max_lines, &mut out);
        out
    }

    fn dump_devtools_rec(&self, nid: usize, depth: usize, max_lines: usize, out: &mut Vec<String>) {
        if out.len() >= max_lines {
            return;
        }
        let Some(node) = self.nodes.get(nid) else { return };
        let indent = "  ".repeat(depth.min(6));
        match &node.kind {
            NodeKind::Document => {
                for &cid in &node.children {
                    self.dump_devtools_rec(cid, 0, max_lines, out);
                }
            }
            NodeKind::Element { tag, attrs, classes } => {
                if matches!(tag.as_str(), "script" | "style" | "meta" | "link") {
                    return;
                }
                let mut line = alloc::format!("{indent}<{tag}");
                if let Some(eid) = attrs.get("id") {
                    line.push_str(&alloc::format!(" id=\"{eid}\""));
                }
                if !classes.is_empty() {
                    let preview_cls: Vec<&str> = classes.iter().take(3).map(String::as_str).collect();
                    line.push_str(&alloc::format!(" class=\"{}\"", preview_cls.join(" ")));
                }
                line.push('>');
                out.push(line);
                for &cid in &node.children {
                    self.dump_devtools_rec(cid, depth + 1, max_lines, out);
                }
            }
            NodeKind::Text(t) => {
                let tr = t.trim();
                if !tr.is_empty() {
                    let snippet: String = tr.chars().take(52).collect();
                    out.push(alloc::format!("{indent}\"{snippet}\""));
                }
            }
        }
    }

    fn import_children_from(&mut self, other: &DomTree, other_parent: usize, dst_parent: usize) {
        let Some(op) = other.nodes.get(other_parent) else { return };
        for &ocid in &op.children {
            let Some(onode) = other.nodes.get(ocid) else { continue };
            let new_id = self.push_node(dst_parent, onode.kind.clone());
            self.import_children_from(other, ocid, new_id);
        }
    }

    pub fn toggle_class(&mut self, nid: usize, cls: &str) {
        if let Some(DomNode {
            kind: NodeKind::Element { classes, attrs, .. },
            ..
        }) = self.nodes.get_mut(nid)
        {
            if let Some(pos) = classes.iter().position(|c| c == cls) {
                classes.remove(pos);
            } else {
                classes.push(cls.to_string());
            }
            attrs.insert(String::from("class"), classes.join(" "));
        }
    }

    pub fn add_class(&mut self, nid: usize, cls: &str) {
        let c = cls.trim();
        if c.is_empty() {
            return;
        }
        if let Some(DomNode {
            kind: NodeKind::Element { classes, attrs, .. },
            ..
        }) = self.nodes.get_mut(nid)
            && !classes.iter().any(|x| x == c)
        {
            classes.push(c.to_string());
            attrs.insert(String::from("class"), classes.join(" "));
        }
    }

    pub fn remove_class(&mut self, nid: usize, cls: &str) {
        let c = cls.trim();
        if let Some(DomNode {
            kind: NodeKind::Element { classes, attrs, .. },
            ..
        }) = self.nodes.get_mut(nid)
        {
            classes.retain(|x| x != c);
            attrs.insert(String::from("class"), classes.join(" "));
        }
    }

    pub fn node_has_class(&self, nid: usize, cls: &str) -> bool {
        self.nodes.get(nid).is_some_and(|n| n.has_class(cls))
    }

    pub fn set_text_content(&mut self, nid: usize, text: &str) {
        if let Some(n) = self.nodes.get_mut(nid) {
            n.children.clear();
        }
        let _ = self.push_node(nid, NodeKind::Text(text.to_string()));
    }

    pub fn set_attribute(&mut self, nid: usize, key: &str, val: &str) {
        let k = key.trim().to_ascii_lowercase();
        if let Some(DomNode {
            kind: NodeKind::Element { attrs, classes, .. },
            ..
        }) = self.nodes.get_mut(nid)
        {
            if k == "class" {
                *classes = val.split_whitespace().map(ToString::to_string).collect();
            }
            attrs.insert(k, val.to_string());
        }
    }

    pub fn remove_attribute(&mut self, nid: usize, key: &str) {
        let k = key.trim().to_ascii_lowercase();
        if let Some(DomNode {
            kind: NodeKind::Element { attrs, classes, .. },
            ..
        }) = self.nodes.get_mut(nid)
        {
            if k == "class" {
                classes.clear();
            }
            attrs.remove(&k);
        }
    }

    /// Updates or appends an inline CSS property (`color`, `background`, `font-size`, etc.) on `nid`.
    pub fn set_inline_style_prop(&mut self, nid: usize, prop: &str, val: &str) {
        let prop_clean = prop.trim().to_ascii_lowercase();
        if prop_clean.is_empty() {
            return;
        }
        if let Some(DomNode {
            kind: NodeKind::Element { attrs, .. },
            ..
        }) = self.nodes.get_mut(nid)
        {
            let existing = attrs.get("style").cloned().unwrap_or_default();
            let mut decls: Vec<String> = existing
                .split(';')
                .filter_map(|part| {
                    let p = part.trim();
                    let (k, _) = p.split_once(':')?;
                    if k.trim().eq_ignore_ascii_case(&prop_clean) {
                        None
                    } else {
                        Some(p.to_string())
                    }
                })
                .collect();
            let v_trim = val.trim();
            if !v_trim.is_empty() {
                decls.push(alloc::format!("{prop_clean}:{v_trim}"));
            }
            attrs.insert(String::from("style"), decls.join("; "));
        }
    }

    pub fn create_detached_element(&mut self, tag: &str) -> usize {
        let id = self.nodes.len();
        self.nodes.push(DomNode {
            id,
            parent: None,
            children: Vec::new(),
            kind: NodeKind::Element {
                tag: tag.trim().to_ascii_lowercase(),
                attrs: BTreeMap::new(),
                classes: Vec::new(),
            },
        });
        id
    }

    pub fn remove_child(&mut self, parent: usize, child: usize) {
        if let Some(p) = self.nodes.get_mut(parent) {
            p.children.retain(|&c| c != child);
        }
        if let Some(c) = self.nodes.get_mut(child) {
            c.parent = None;
        }
    }

    pub fn query_selector(&self, sel: &str) -> Option<usize> {
        self.query_selector_all(sel).into_iter().next()
    }

    pub fn query_selector_all(&self, sel: &str) -> Vec<usize> {
        let s = sel.trim();
        if s.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for n in &self.nodes {
            let matched = if let Some(id_q) = s.strip_prefix('#') {
                n.dom_id() == Some(id_q)
            } else if let Some(cls_q) = s.strip_prefix('.') {
                n.has_class(cls_q)
            } else if let Some((tag_p, cls_p)) = s.split_once('.') {
                n.tag().is_some_and(|t| t.eq_ignore_ascii_case(tag_p)) && n.has_class(cls_p)
            } else if let Some((tag_p, id_p)) = s.split_once('#') {
                n.tag().is_some_and(|t| t.eq_ignore_ascii_case(tag_p)) && n.dom_id() == Some(id_p)
            } else {
                n.tag().is_some_and(|t| t.eq_ignore_ascii_case(s))
            };
            if matched {
                out.push(n.id);
            }
        }
        out
    }
}

impl Default for DomTree {
    fn default() -> Self {
        Self::new()
    }
}

fn split_js_statements(js: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = js.as_bytes();
    let mut start = 0usize;
    let mut quote: u8 = 0;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == quote {
                quote = 0;
            }
        } else if b == b'\'' || b == b'"' {
            quote = b;
        } else if b == b';' {
            out.push(&js[start..i]);
            start = i + 1;
        }
    }
    if start < js.len() {
        out.push(&js[start..]);
    }
    out
}

fn extract_quoted_arg(s: &str) -> Option<(&str, &str)> {
    let trimmed = s.trim_start();
    let quote = trimmed.as_bytes().first().copied()?;
    if quote != b'\'' && quote != b'"' {
        return None;
    }
    let rest = &trimmed[1..];
    let end = rest.find(quote as char)?;
    Some((&rest[..end], &rest[end + 1..]))
}

#[cfg(not(target_os = "none"))]
mod html5ever_bridge {
    use std::borrow::Cow;
    use std::cell::RefCell;

    use html5ever::interface::{Attribute, ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
    use html5ever::tendril::{StrTendril, TendrilSink};
    use html5ever::{LocalName, Namespace, ParseOpts, QualName, namespace_url, ns, parse_document, parse_fragment};

    use super::{BTreeMap, DomTree, NodeKind, String, ToString, Vec};

    struct Html5EverSink {
        tree: RefCell<DomTree>,
        qual_names: RefCell<Vec<Option<QualName>>>,
        is_non_tree: RefCell<Vec<bool>>,
    }

    impl Html5EverSink {
        fn new() -> Self {
            Self {
                tree: RefCell::new(DomTree::new()),
                qual_names: RefCell::new(alloc::vec![None]),
                is_non_tree: RefCell::new(alloc::vec![false]),
            }
        }
    }

    #[derive(Debug)]
    struct OwnedElemName(QualName);

    impl ElemName for OwnedElemName {
        fn ns(&self) -> &Namespace {
            &self.0.ns
        }

        fn local_name(&self) -> &LocalName {
            &self.0.local
        }
    }

    impl TreeSink for Html5EverSink {
        type Handle = usize;
        type Output = DomTree;
        type ElemName<'a> = OwnedElemName where Self: 'a;

        fn finish(self) -> DomTree {
            self.tree.into_inner()
        }

        fn parse_error(&self, _msg: Cow<'static, str>) {}

        fn get_document(&self) -> usize {
            0
        }

        fn elem_name<'a>(&'a self, target: &'a usize) -> OwnedElemName {
            let qn = self
                .qual_names
                .borrow()
                .get(*target)
                .and_then(|o| o.clone())
                .unwrap_or_else(|| QualName::new(None, ns!(html), LocalName::from("div")));
            OwnedElemName(qn)
        }

        fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _flags: ElementFlags) -> usize {
            let mut tree = self.tree.borrow_mut();
            let tag = name.local.as_ref().to_ascii_lowercase();
            let mut attr_map = BTreeMap::new();
            for a in attrs {
                let k = a.name.local.as_ref().to_ascii_lowercase();
                attr_map.insert(k, a.value.to_string());
            }
            let classes: Vec<String> = attr_map
                .get("class")
                .map(|c| c.split_whitespace().map(ToString::to_string).collect())
                .unwrap_or_default();
            let id = tree.nodes.len();
            tree.nodes.push(super::DomNode {
                id,
                parent: None,
                kind: NodeKind::Element {
                    tag,
                    attrs: attr_map,
                    classes,
                },
                children: Vec::new(),
            });
            let mut qn = self.qual_names.borrow_mut();
            if qn.len() <= id {
                qn.resize(id + 1, None);
            }
            qn[id] = Some(name);
            let mut nt = self.is_non_tree.borrow_mut();
            if nt.len() <= id {
                nt.resize(id + 1, false);
            }
            id
        }

        fn create_comment(&self, _text: StrTendril) -> usize {
            let mut tree = self.tree.borrow_mut();
            let id = tree.nodes.len();
            tree.nodes.push(super::DomNode {
                id,
                parent: None,
                kind: NodeKind::Text(String::new()),
                children: Vec::new(),
            });
            self.qual_names.borrow_mut().resize(id + 1, None);
            let mut nt = self.is_non_tree.borrow_mut();
            if nt.len() <= id {
                nt.resize(id + 1, false);
            }
            nt[id] = true;
            id
        }

        fn create_pi(&self, _target: StrTendril, data: StrTendril) -> usize {
            self.create_comment(data)
        }

        fn append(&self, parent: &usize, child: NodeOrText<usize>) {
            match child {
                NodeOrText::AppendNode(cid) => {
                    if self.is_non_tree.borrow().get(cid).copied().unwrap_or(false) {
                        return;
                    }
                    self.tree.borrow_mut().append_existing(*parent, cid);
                }
                NodeOrText::AppendText(txt) => {
                    let mut tree = self.tree.borrow_mut();
                    if let Some(&last) = tree.nodes[*parent].children.last()
                        && let NodeKind::Text(existing) = &mut tree.nodes[last].kind
                    {
                        existing.push_str(&txt);
                        return;
                    }
                    let id = tree.push_node(*parent, NodeKind::Text(txt.to_string()));
                    self.qual_names.borrow_mut().resize(id + 1, None);
                    self.is_non_tree.borrow_mut().resize(id + 1, false);
                }
            }
        }

        fn append_based_on_parent_node(
            &self,
            element: &usize,
            prev_element: &usize,
            child: NodeOrText<usize>,
        ) {
            let has_parent = self.tree.borrow().nodes[*element].parent.is_some();
            if has_parent {
                self.append_before_sibling(element, child);
            } else {
                self.append(prev_element, child);
            }
        }

        fn append_doctype_to_document(
            &self,
            _name: StrTendril,
            _public_id: StrTendril,
            _system_id: StrTendril,
        ) {
        }

        fn get_template_contents(&self, target: &usize) -> usize {
            *target
        }

        fn same_node(&self, x: &usize, y: &usize) -> bool {
            x == y
        }

        fn set_quirks_mode(&self, _mode: QuirksMode) {}

        fn append_before_sibling(&self, sibling: &usize, new_node: NodeOrText<usize>) {
            let parent_opt = self.tree.borrow().nodes[*sibling].parent;
            let Some(parent) = parent_opt else {
                return;
            };
            match new_node {
                NodeOrText::AppendNode(cid) => {
                    if self.is_non_tree.borrow().get(cid).copied().unwrap_or(false) {
                        return;
                    }
                    self.tree.borrow_mut().insert_existing_before(parent, cid, *sibling);
                }
                NodeOrText::AppendText(txt) => {
                    let mut tree = self.tree.borrow_mut();
                    let id = tree.nodes.len();
                    tree.nodes.push(super::DomNode {
                        id,
                        parent: None,
                        kind: NodeKind::Text(txt.to_string()),
                        children: Vec::new(),
                    });
                    self.qual_names.borrow_mut().resize(id + 1, None);
                    self.is_non_tree.borrow_mut().resize(id + 1, false);
                    tree.insert_existing_before(parent, id, *sibling);
                }
            }
        }

        fn add_attrs_if_missing(&self, target: &usize, attrs: Vec<Attribute>) {
            let mut tree = self.tree.borrow_mut();
            if let Some(super::DomNode {
                kind: NodeKind::Element { attrs: map, classes, .. },
                ..
            }) = tree.nodes.get_mut(*target)
            {
                for a in attrs {
                    let k = a.name.local.as_ref().to_ascii_lowercase();
                    if let alloc::collections::btree_map::Entry::Vacant(e) = map.entry(k) {
                        let val = a.value.to_string();
                        if e.key() == "class" {
                            *classes = val.split_whitespace().map(ToString::to_string).collect();
                        }
                        e.insert(val);
                    }
                }
            }
        }

        fn remove_from_parent(&self, target: &usize) {
            self.tree.borrow_mut().detach_node(*target);
        }

        fn reparent_children(&self, node: &usize, new_parent: &usize) {
            let mut tree = self.tree.borrow_mut();
            let children = tree.nodes[*node].children.clone();
            for c in children {
                tree.append_existing(*new_parent, c);
            }
        }
    }

    pub fn parse_full_document(raw_input: &str) -> DomTree {
        let input = raw_input.trim_start_matches('\u{FEFF}');
        let mut opts = ParseOpts::default();
        opts.tree_builder.scripting_enabled = true;
        parse_document(Html5EverSink::new(), opts).one(input)
    }

    pub fn parse_fragment_in_context(context_tag: &str, html_fragment: &str) -> DomTree {
        let mut opts = ParseOpts::default();
        opts.tree_builder.scripting_enabled = true;
        let ctx = QualName::new(None, ns!(html), LocalName::from(context_tag.to_ascii_lowercase()));
        parse_fragment(Html5EverSink::new(), opts, ctx, Vec::new()).one(html_fragment)
    }
}

/// Real WHATWG HTML5 state-machine tokenizer & tree builder powered by Servo `html5ever`
/// (with `#![no_std]` fallback only on bare-metal `target_os = "none"`).
pub fn parse_html5(raw_input: &str) -> DomTree {
    #[cfg(not(target_os = "none"))]
    {
        html5ever_bridge::parse_full_document(raw_input)
    }
    #[cfg(target_os = "none")]
    {
        parse_html5_nostd(raw_input)
    }
}

pub fn parse_html5_fragment(context_tag: &str, html_fragment: &str) -> DomTree {
    #[cfg(not(target_os = "none"))]
    {
        html5ever_bridge::parse_fragment_in_context(context_tag, html_fragment)
    }
    #[cfg(target_os = "none")]
    {
        let _ = context_tag;
        parse_html5_nostd(html_fragment)
    }
}

#[cfg(target_os = "none")]
fn is_void_tag(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
            | "path"
            | "rect"
            | "circle"
            | "line"
            | "polygon"
            | "polyline"
            | "ellipse"
    )
}

#[cfg(target_os = "none")]
fn is_raw_text_tag(tag: &str) -> bool {
    matches!(tag, "script" | "style" | "textarea" | "title" | "noscript" | "template")
}

#[cfg(target_os = "none")]
fn parse_html5_nostd(raw_input: &str) -> DomTree {
    let input = raw_input.trim_start_matches('\u{FEFF}');
    let mut tree = DomTree::new();
    let mut stack: Vec<usize> = vec![0];
    let bytes = input.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;

    while i < n {
        if bytes[i] == b'<' {
            // Comment `<!-- ... -->`
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                } else {
                    break;
                }
                continue;
            }
            // Doctype / Processing instruction `<!...>` or `<?...>`
            if i + 1 < n && (bytes[i + 1] == b'!' || bytes[i + 1] == b'?') {
                if let Some(gt) = input[i..].find('>') {
                    i += gt + 1;
                } else {
                    break;
                }
                continue;
            }
            // Closing tag `</tag>`
            if i + 1 < n && bytes[i + 1] == b'/' {
                let start = i + 2;
                let mut end = start;
                while end < n && bytes[end] != b'>' {
                    end += 1;
                }
                let close_tag = input[start..end].trim().to_ascii_lowercase();
                if let Some(pos) = stack
                    .iter()
                    .rposition(|&nid| tree.nodes[nid].tag() == Some(close_tag.as_str()))
                    && pos > 0
                {
                    stack.truncate(pos);
                }
                i = (end + 1).min(n);
                continue;
            }
            // Opening tag `<tag ...>`
            let tag_start = i + 1;
            let mut j = tag_start;
            while j < n && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' && bytes[j] != b'/' {
                j += 1;
            }
            if j == tag_start {
                // Stray `<` in text
                let parent = *stack.last().unwrap_or(&0);
                tree.push_node(parent, NodeKind::Text(String::from("<")));
                i += 1;
                continue;
            }
            let tag = input[tag_start..j].to_ascii_lowercase();
            // Parse attributes up to `>` respecting quotes
            let mut attrs = BTreeMap::new();
            let mut self_closing = false;
            while j < n {
                while j < n && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= n {
                    break;
                }
                if bytes[j] == b'>' {
                    j += 1;
                    break;
                }
                if bytes[j] == b'/' && j + 1 < n && bytes[j + 1] == b'>' {
                    self_closing = true;
                    j += 2;
                    break;
                }
                if bytes[j] == b'/' {
                    j += 1;
                    continue;
                }
                let k_start = j;
                while j < n
                    && !bytes[j].is_ascii_whitespace()
                    && bytes[j] != b'='
                    && bytes[j] != b'>'
                    && bytes[j] != b'/'
                {
                    j += 1;
                }
                let key = input[k_start..j].to_ascii_lowercase();
                while j < n && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                let val = if j < n && bytes[j] == b'=' {
                    j += 1;
                    while j < n && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < n && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let q = bytes[j];
                        j += 1;
                        let v_start = j;
                        while j < n && bytes[j] != q {
                            j += 1;
                        }
                        let raw_v = &input[v_start..j];
                        if j < n {
                            j += 1;
                        }
                        decode_html_entities(raw_v)
                    } else {
                        let v_start = j;
                        while j < n && !bytes[j].is_ascii_whitespace() && bytes[j] != b'>' {
                            j += 1;
                        }
                        decode_html_entities(&input[v_start..j])
                    }
                } else {
                    String::new()
                };
                if !key.is_empty() {
                    attrs.insert(key, val);
                }
            }

            // Implicitly close `<p>` before block elements or `<li>` before sibling `<li>`
            if matches!(
                tag.as_str(),
                "div" | "p" | "section" | "article" | "header" | "footer" | "main" | "nav" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "form" | "table"
            ) && stack.last().and_then(|&id| tree.nodes[id].tag()) == Some("p")
            {
                stack.pop();
            }
            if tag == "li" && stack.last().and_then(|&id| tree.nodes[id].tag()) == Some("li") {
                stack.pop();
            }

            let classes: Vec<String> = attrs
                .get("class")
                .map(|c| c.split_whitespace().map(ToString::to_string).collect())
                .unwrap_or_default();

            let parent = *stack.last().unwrap_or(&0);
            let nid = tree.push_node(
                parent,
                NodeKind::Element {
                    tag: tag.clone(),
                    attrs,
                    classes,
                },
            );

            i = j;
            if is_raw_text_tag(&tag) && !self_closing {
                let close_needle = alloc::format!("</{tag}");
                let raw_start = i;
                let mut raw_end = n;
                let search_pos = i;
                if let Some(rel) = find_ascii_case_insensitive(&input[search_pos..], &close_needle) {
                    raw_end = search_pos + rel;
                    let after = raw_end + close_needle.len();
                    if let Some(gt) = input[after..].find('>') {
                        i = after + gt + 1;
                    } else {
                        i = n;
                    }
                } else {
                    i = n;
                }
                let raw_text = if tag == "title" {
                    decode_html_entities(&input[raw_start..raw_end])
                } else {
                    input[raw_start..raw_end].to_string()
                };
                if !raw_text.is_empty() {
                    tree.push_node(nid, NodeKind::Text(raw_text));
                }
            } else if !self_closing && !is_void_tag(&tag) {
                stack.push(nid);
            }
        } else {
            let start = i;
            while i < n && bytes[i] != b'<' {
                i += 1;
            }
            let raw = &input[start..i];
            if !raw.is_empty() {
                let decoded = decode_html_entities(raw);
                if !decoded.trim().is_empty() {
                    let parent = *stack.last().unwrap_or(&0);
                    tree.push_node(parent, NodeKind::Text(decoded));
                }
            }
        }
    }
    tree
}

#[cfg(target_os = "none")]
fn find_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return None;
    }
    for i in 0..=(hb.len() - nb.len()) {
        if hb[i..i + nb.len()]
            .iter()
            .zip(nb.iter())
            .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return Some(i);
        }
    }
    None
}

pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    while i < n {
        if bytes[i] == b'&'
            && let Some(rel_semi) = input[i + 1..].find(';')
            && rel_semi <= 16
        {
            let ent = &input[i + 1..i + 1 + rel_semi];
            let rep: Option<char> = match ent {
                "amp" | "AMP" => Some('&'),
                "lt" | "LT" => Some('<'),
                "gt" | "GT" => Some('>'),
                "quot" | "QUOT" => Some('"'),
                "apos" | "#39" | "#x27" | "#X27" => Some('\''),
                "equals" => Some('='),
                "sol" => Some('/'),
                "colon" => Some(':'),
                "quest" => Some('?'),
                "num" => Some('#'),
                "percnt" => Some('%'),
                "semi" => Some(';'),
                "comma" => Some(','),
                "period" => Some('.'),
                "plus" => Some('+'),
                "nbsp" | "ensp" | "emsp" | "thinsp" => Some(' '),
                "middot" | "bull" => Some('·'),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "lsquo" => Some('‘'),
                "rsquo" => Some('’'),
                "ldquo" => Some('“'),
                "rdquo" => Some('”'),
                "rarr" => Some('→'),
                "larr" => Some('←'),
                "uarr" => Some('↑'),
                "darr" => Some('↓'),
                "harr" => Some('↔'),
                "copy" | "COPY" => Some('©'),
                "reg" | "REG" => Some('®'),
                "trade" => Some('™'),
                "euro" => Some('€'),
                "pound" => Some('£'),
                "yen" => Some('¥'),
                "deg" => Some('°'),
                "plusmn" => Some('±'),
                "divide" => Some('÷'),
                "frac12" => Some('½'),
                "sect" => Some('§'),
                "para" => Some('¶'),
                "hellip" => Some('…'),
                "laquo" => Some('«'),
                "raquo" => Some('»'),
                "times" => Some('×'),
                "check" => Some('✓'),
                s if s.starts_with("#x") || s.starts_with("#X") => {
                    let hex = s[2..].trim_start_matches('0');
                    let val = if hex.is_empty() && !s[2..].is_empty() {
                        None
                    } else {
                        u32::from_str_radix(hex, 16).ok()
                    };
                    val.filter(|&cp| cp > 0).and_then(char::from_u32)
                }
                s if s.starts_with('#') => s[1..]
                    .parse::<u32>()
                    .ok()
                    .filter(|&cp| cp > 0)
                    .and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = rep {
                out.push(ch);
                i = i + 1 + rel_semi + 1;
                continue;
            }
        }
        // Advance safely by full UTF-8 character!
        let ch = input[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn collapse_whitespace(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_ws = true;
    for ch in input.chars() {
        if ch == '\n' {
            if !out.ends_with('\n') && !out.is_empty() {
                out.push('\n');
            }
            prev_ws = true;
        } else if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out.trim().to_string()
}
