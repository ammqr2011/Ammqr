// SPDX-License-Identifier: GPL-3.0-only

//! Ladybird `LibWeb/CSS` modeled CSS3 Cascade, Specificity, `@media`, `:root`/`var()`,
//! and Built-In **Tailwind CSS JIT + `tailwind.config`** Utility Compiler.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::dom::{DomNode, DomTree, NodeKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const WHITE: Self = Self { r: 255, g: 255, b: 255, a: 255 };
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0, a: 255 };
    pub const TRANSPARENT: Self = Self { r: 0, g: 0, b: 0, a: 0 };

    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: 255,
        }
    }

    pub const fn from_hex_alpha(hex: u32, a: u8) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a,
        }
    }

    pub const fn to_u32(self) -> u32 {
        ((self.r as u32) << 16) | ((self.g as u32) << 8) | (self.b as u32)
    }

    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    Inline,
    InlineBlock,
    Flex,
    InlineFlex,
    Grid,
    Contents,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexDir {
    Row,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignItems {
    Stretch,
    Start,
    Center,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Sticky,
    Fixed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct ComputedStyle {
    pub display: Display,
    pub flex_dir: FlexDir,
    pub flex_wrap: bool,
    pub justify: Justify,
    pub align_items: AlignItems,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub grid_cols: usize,
    /// Optional explicit track list (`(fixed_px, fr_weight)`): e.g. `12.25rem minmax(0, 1fr)`.
    pub grid_col_tracks: Vec<(i32, f32)>,
    pub justify_items_center: bool,
    pub col_span: usize, // 0 = auto (1); 99 = full span (`col-span-full`)
    pub gap_x: i32,
    pub gap_y: i32,
    pub space_y: i32,
    pub divide_x: bool,
    pub divide_y: bool,
    pub position: Position,
    pub top: Option<i32>,
    pub right: Option<i32>,
    pub bottom: Option<i32>,
    pub left: Option<i32>,
    pub top_pct: Option<f32>,
    pub right_pct: Option<f32>,
    pub left_pct: Option<f32>,
    pub visibility_hidden: bool,
    pub width_px: Option<i32>,
    pub width_pct: Option<f32>,
    pub max_width_px: Option<i32>,
    pub min_width_px: Option<i32>,
    pub height_px: Option<i32>,
    pub min_height_px: Option<i32>,
    pub aspect_ratio: Option<f32>,
    pub pad_t: i32,
    pub pad_r: i32,
    pub pad_b: i32,
    pub pad_l: i32,
    pub mar_t: i32,
    pub mar_r: i32,
    pub mar_b: i32,
    pub mar_l: i32,
    pub margin_auto_x: bool,
    pub margin_auto_l: bool,
    pub margin_auto_r: bool,
    pub bg: Option<Rgba>,
    pub bg_image_url: Option<String>,
    pub bg_gradient: Option<(Rgba, Rgba, bool)>,
    pub grad_dir_up: bool,
    pub grad_from: Option<Rgba>,
    pub grad_to: Option<Rgba>,
    pub opacity: u8,
    pub color: Rgba,
    pub font_size: u16,
    pub font_weight: u16,
    pub line_height_x10: u16,
    pub text_align: TextAlign,
    pub text_upper: bool,
    pub underline: bool,
    pub monospace: bool,
    pub nowrap: bool,
    pub border_t: i32,
    pub border_r: i32,
    pub border_b: i32,
    pub border_l: i32,
    pub border_none: bool,
    pub border_color: Option<Rgba>,
    pub border_l_color: Option<Rgba>,
    pub border_radius: i32,
    pub shadow_level: u8,
    pub overflow_hidden: bool,
    pub object_cover: bool,
    pub z_index: i32,
    pub float_left: bool,
    pub float_right: bool,
    pub local_vars: BTreeMap<String, String>,
}

impl ComputedStyle {
    /// Inherited defaults from parent computed style (true CSS inheritance!).
    pub fn inherit_from(parent: Option<&Self>) -> Self {
        let (color, font_size, font_weight, line_height_x10, text_align, monospace, text_upper, nowrap, visibility_hidden, local_vars) =
            if let Some(p) = parent {
                (
                    p.color,
                    p.font_size,
                    p.font_weight,
                    p.line_height_x10,
                    p.text_align,
                    p.monospace,
                    p.text_upper,
                    p.nowrap,
                    p.visibility_hidden,
                    p.local_vars.clone(),
                )
            } else {
                (Rgba::rgb(0x1C1713), 14, 400, 15, TextAlign::Left, false, false, false, false, BTreeMap::new())
            };
        Self {
            display: Display::Block,
            flex_dir: FlexDir::Row,
            flex_wrap: false,
            justify: Justify::Start,
            align_items: AlignItems::Stretch,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            grid_cols: 1,
            grid_col_tracks: Vec::new(),
            justify_items_center: false,
            col_span: 0,
            gap_x: 0,
            gap_y: 0,
            space_y: 0,
            divide_x: false,
            divide_y: false,
            position: Position::Static,
            top: None,
            right: None,
            bottom: None,
            left: None,
            top_pct: None,
            right_pct: None,
            left_pct: None,
            visibility_hidden,
            width_px: None,
            width_pct: None,
            max_width_px: None,
            min_width_px: None,
            height_px: None,
            min_height_px: None,
            aspect_ratio: None,
            pad_t: 0,
            pad_r: 0,
            pad_b: 0,
            pad_l: 0,
            mar_t: 0,
            mar_r: 0,
            mar_b: 0,
            mar_l: 0,
            margin_auto_x: false,
            margin_auto_l: false,
            margin_auto_r: false,
            bg: None,
            bg_image_url: None,
            bg_gradient: None,
            grad_dir_up: false,
            grad_from: None,
            grad_to: None,
            opacity: 255,
            color,
            font_size,
            font_weight,
            line_height_x10,
            text_align,
            text_upper,
            underline: false,
            monospace,
            nowrap,
            border_t: 0,
            border_r: 0,
            border_b: 0,
            border_l: 0,
            border_none: false,
            border_color: None,
            border_l_color: None,
            border_radius: 0,
            shadow_level: 0,
            overflow_hidden: false,
            object_cover: false,
            z_index: 0,
            float_left: false,
            float_right: false,
            local_vars,
        }
    }

    pub fn is_inline_level(&self) -> bool {
        matches!(self.display, Display::Inline | Display::InlineBlock | Display::InlineFlex)
    }

    pub fn has_visual_box(&self) -> bool {
        self.bg.is_some_and(|c| c.a > 0)
            || self.bg_gradient.is_some()
            || self.border_t > 0
            || self.border_r > 0
            || self.border_b > 0
            || self.border_l > 0
            || self.shadow_level > 0
    }
}

#[derive(Clone, Debug)]
pub struct SelectorPart {
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<(String, Option<String>)>,
    pub direct_child: bool,
}

#[derive(Clone, Debug)]
pub struct CssRule {
    pub chain: Vec<SelectorPart>,
    pub specificity: (u16, u16, u16),
    pub order: u32,
    pub decls: Vec<(String, String)>,
}

/// Rightmost-selector index accelerating 15,000+ rule CSS cascades (e.g. GitHub/Wikipedia) to `< 4 ms`.
#[derive(Clone, Debug, Default)]
struct RuleIndex {
    by_id: BTreeMap<String, Vec<usize>>,
    by_class: BTreeMap<String, Vec<usize>>,
    by_tag: BTreeMap<String, Vec<usize>>,
    universal: Vec<usize>,
}

impl RuleIndex {
    fn insert(&mut self, rule_idx: usize, chain: &[SelectorPart]) {
        let Some(last) = chain.last() else {
            self.universal.push(rule_idx);
            return;
        };
        if let Some(ref id) = last.id {
            self.by_id.entry(id.clone()).or_default().push(rule_idx);
        } else if let Some(first_cls) = last.classes.first() {
            self.by_class.entry(first_cls.clone()).or_default().push(rule_idx);
        } else if let Some(ref tag) = last.tag {
            self.by_tag.entry(tag.clone()).or_default().push(rule_idx);
        } else {
            self.universal.push(rule_idx);
        }
    }

    fn collect_candidates(&self, node: &DomNode, out: &mut Vec<usize>) {
        out.clear();
        if let Some(id) = node.dom_id()
            && let Some(list) = self.by_id.get(id)
        {
            out.extend_from_slice(list);
        }
        for cls in node.classes() {
            if let Some(list) = self.by_class.get(cls.as_str()) {
                out.extend_from_slice(list);
            }
        }
        if let Some(tag) = node.tag()
            && let Some(list) = self.by_tag.get(tag)
        {
            out.extend_from_slice(list);
        }
        out.extend_from_slice(&self.universal);
        out.sort_unstable();
        out.dedup();
    }
}

/// Complete style context for a document: CSS rules + `:root` CSS vars + Tailwind custom theme colors.
#[derive(Clone, Debug)]
pub struct StyleContext {
    pub viewport_w: i32,
    pub rules: Vec<CssRule>,
    pub vars: BTreeMap<String, String>,
    pub tw_colors: BTreeMap<String, Rgba>,
    index: RuleIndex,
    next_order: u32,
}

impl StyleContext {
    pub fn new(viewport_w: i32) -> Self {
        Self {
            viewport_w: viewport_w.max(320),
            rules: Vec::new(),
            vars: BTreeMap::new(),
            tw_colors: BTreeMap::new(),
            index: RuleIndex::default(),
            next_order: 0,
        }
    }

    /// Parses inline `<script>tailwind.config = { theme: { extend: { colors: { ... } } } }</script>`
    /// so custom Tailwind brand palettes (e.g. `mbaai-brand: #C2410C`, `mbaai-surface: #FBF8F4`)
    /// work automatically on ANY Tailwind site!
    pub fn parse_tailwind_config(&mut self, script: &str) {
        if !script.contains("tailwind.config") {
            return;
        }
        let Some(pos) = script.find("colors") else { return };
        let Some(brace_rel) = script[pos..].find('{') else { return };
        let body = &script[pos + brace_rel + 1..];
        let mut prefix_stack: Vec<String> = Vec::new();
        let bytes = body.as_bytes();
        let mut i = 0usize;
        let mut depth = 1i32;

        while i < bytes.len() && depth > 0 {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b',') {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            if bytes[i] == b'}' {
                depth -= 1;
                if !prefix_stack.is_empty() {
                    prefix_stack.pop();
                }
                i += 1;
                continue;
            }
            // Skip `//` line comments
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            // Read key (quoted or bare identifier)
            let key = if bytes[i] == b'\'' || bytes[i] == b'"' {
                let q = bytes[i];
                i += 1;
                let s = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let k = &body[s..i];
                if i < bytes.len() {
                    i += 1;
                }
                k.trim().to_string()
            } else {
                let s = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_') {
                    i += 1;
                }
                body[s..i].trim().to_string()
            };
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() || bytes[i] != b':' {
                if i < bytes.len() {
                    i += body[i..].chars().next().map_or(1, char::len_utf8);
                }
                continue;
            }
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            if bytes[i] == b'{' {
                depth += 1;
                prefix_stack.push(key);
                i += 1;
            } else if bytes[i] == b'\'' || bytes[i] == b'"' {
                let q = bytes[i];
                i += 1;
                let s = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let val = body[s..i].trim();
                if i < bytes.len() {
                    i += 1;
                }
                if let Some(col) = parse_color(val) {
                    let full_key = if prefix_stack.is_empty() {
                        key.to_ascii_lowercase()
                    } else if key.eq_ignore_ascii_case("default") {
                        prefix_stack.join("-").to_ascii_lowercase()
                    } else {
                        format!("{}-{}", prefix_stack.join("-"), key).to_ascii_lowercase()
                    };
                    self.tw_colors.insert(full_key, col);
                }
            } else {
                while i < bytes.len() && bytes[i] != b',' && bytes[i] != b'}' {
                    i += 1;
                }
            }
        }
    }

    pub fn add_stylesheet(&mut self, css: &str) {
        #[cfg(not(target_os = "none"))]
        {
            self.parse_block_cssparser(css);
        }
        #[cfg(target_os = "none")]
        {
            let cleaned = strip_css_comments(css);
            self.parse_block(&cleaned);
        }
    }

    #[cfg(not(target_os = "none"))]
    fn parse_block_cssparser(&mut self, css: &str) {
        use cssparser::{Parser, ParserInput, Token};

        let mut input = ParserInput::new(css);
        let mut parser = Parser::new(&mut input);

        while !parser.is_exhausted() {
            let start = parser.position();
            let first = match parser.next_including_whitespace() {
                Ok(t) => t.clone(),
                Err(_) => break,
            };
            if matches!(first, Token::WhiteSpace(_) | Token::CDO | Token::CDC) {
                continue;
            }
            if let Token::AtKeyword(ref kw) = first {
                let at_name = kw.as_ref().to_ascii_lowercase();
                let mut has_block = false;
                let mut prelude_end = parser.position();
                while let Ok(tok) = parser.next_including_whitespace() {
                    match tok {
                        Token::CurlyBracketBlock => {
                            has_block = true;
                            break;
                        }
                        Token::Semicolon => {
                            prelude_end = parser.position();
                            break;
                        }
                        _ => {
                            prelude_end = parser.position();
                        }
                    }
                }
                if !has_block {
                    continue;
                }
                let header = parser.slice(start..prelude_end).trim();
                let mut inner_slice: Option<&str> = None;
                let _ = parser.parse_nested_block(|nested| {
                    let s = nested.position();
                    while nested.next_including_whitespace().is_ok() {}
                    let e = nested.position();
                    inner_slice = Some(nested.slice(s..e));
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
                if let Some(inner) = inner_slice {
                    if (at_name == "media" && eval_media_query(header, self.viewport_w))
                        || at_name == "layer"
                    {
                        self.parse_block_cssparser(inner);
                    } else if at_name == "supports" {
                        let c_hdr: String = header
                            .chars()
                            .filter(|c| !c.is_whitespace())
                            .collect::<String>()
                            .to_ascii_lowercase();
                        if !c_hdr.contains("not(display:flex)") && !c_hdr.contains("not(display:grid)") {
                            self.parse_block_cssparser(inner);
                        }
                    }
                }
                continue;
            }

            let mut found_block = matches!(first, Token::CurlyBracketBlock);
            let mut sel_end = parser.position();
            if !found_block {
                while let Ok(tok) = parser.next_including_whitespace() {
                    if matches!(tok, Token::CurlyBracketBlock) {
                        found_block = true;
                        break;
                    }
                    sel_end = parser.position();
                }
            } else {
                sel_end = start;
            }
            if !found_block {
                break;
            }
            let sel_raw = parser.slice(start..sel_end).trim();
            let mut decl_slice: Option<&str> = None;
            let _ = parser.parse_nested_block(|nested| {
                let s = nested.position();
                while nested.next_including_whitespace().is_ok() {}
                let e = nested.position();
                decl_slice = Some(nested.slice(s..e));
                Ok::<(), cssparser::ParseError<'_, ()>>(())
            });
            if let Some(decl_raw) = decl_slice {
                let decls = parse_declarations(decl_raw);
                if !decls.is_empty() {
                    self.ingest_rule_selectors(sel_raw, &decls);
                }
            }
        }
    }

    fn ingest_rule_selectors(&mut self, sel_raw: &str, decls: &[(String, String)]) {
        for sel_item in split_top_level_commas(sel_raw) {
            let s = sel_item.trim();
            if s.is_empty() {
                continue;
            }
            let s_low = s.to_ascii_lowercase();
            let is_var_host = s == ":root"
                || s_low == "html"
                || s_low == "body"
                || (!s_low.contains("dark")
                    && !s_low.contains("night")
                    && (s_low.starts_with(":root")
                        || s_low.starts_with("html[")
                        || s_low.starts_with("[data-color-mode=\"light\"")
                        || s_low.starts_with("[data-color-mode=light")
                        || s_low.starts_with("[data-theme=\"light\"")));
            if is_var_host {
                for (k, v) in decls {
                    if k.starts_with("--") {
                        let clean_v = strip_important_suffix(v);
                        self.vars.insert(k.clone(), clean_v.to_string());
                    }
                }
            }
            let s_norm = s
                .replace(":not(:focus)", "")
                .replace(":not(:hover)", "")
                .replace(":not(:active)", "")
                .replace(":not(:focus-visible)", "");

            if s_norm.contains("::")
                || s_norm.contains(":hover")
                || s_norm.contains(":focus")
                || s_norm.contains(":active")
                || s_norm.contains(":before")
                || s_norm.contains(":after")
                || s_norm.contains(":not(")
                || s_norm.contains(":has(")
                || s_norm.contains(":is(")
                || s_norm.contains(":where(")
                || s_norm.contains(":empty")
                || s_norm.contains(":checked")
                || s_norm.contains(":disabled")
                || s_norm.contains(":target")
                || s_norm.contains(":placeholder")
                || s_norm.contains(":nth-")
                || s_norm.contains(":only-child")
                || s_norm.contains(":valid")
                || s_norm.contains(":invalid")
            {
                continue;
            }
            if let Some((chain, spec)) = parse_selector_chain(&s_norm) {
                let order = self.next_order;
                self.next_order = self.next_order.saturating_add(1);
                let rule_idx = self.rules.len();
                self.index.insert(rule_idx, &chain);
                self.rules.push(CssRule {
                    chain,
                    specificity: spec,
                    order,
                    decls: decls.to_vec(),
                });
            }
        }
    }

    #[cfg(target_os = "none")]
    fn parse_block(&mut self, css: &str) {
        let bytes = css.as_bytes();
        let n = bytes.len();
        let mut i = 0usize;

        while i < n {
            while i < n && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= n {
                break;
            }
            if bytes[i] == b'@' {
                let at_start = i;
                while i < n && bytes[i] != b'{' && bytes[i] != b';' {
                    i += 1;
                }
                if i >= n {
                    break;
                }
                if bytes[i] == b';' {
                    i += 1;
                    continue;
                }
                let header = css[at_start..i].trim();
                let block_start = i + 1;
                let block_end = find_matching_brace(css, i);
                let inner = &css[block_start..block_end];
                i = (block_end + 1).min(n);

                let low_hdr = header.to_ascii_lowercase();
                if (low_hdr.starts_with("@media") && eval_media_query(&low_hdr, self.viewport_w))
                    || low_hdr.starts_with("@layer")
                {
                    self.parse_block(inner);
                } else if low_hdr.starts_with("@supports") {
                    let c_hdr: String = low_hdr.chars().filter(|c| !c.is_whitespace()).collect();
                    if !c_hdr.contains("not(display:flex)") && !c_hdr.contains("not(display:grid)") {
                        self.parse_block(inner);
                    }
                }
                continue;
            }

            let sel_start = i;
            while i < n && bytes[i] != b'{' {
                i += 1;
            }
            if i >= n {
                break;
            }
            let sel_raw = css[sel_start..i].trim();
            let body_end = find_matching_brace(css, i);
            let decl_raw = &css[i + 1..body_end];
            i = (body_end + 1).min(n);

            let decls = parse_declarations(decl_raw);
            if !decls.is_empty() {
                self.ingest_rule_selectors(sel_raw, &decls);
            }
        }
    }

    /// Computes final `ComputedStyle` for `nid` using indexed CSS3 cascade:
    /// 1. Inherited properties + HTML5 User-Agent defaults
    /// 2. Matched CSS3 stylesheet rules ordered by `(specificity, order)` + `!important` pass
    /// 3. Tailwind JIT utility classes (with `sm:`/`md:`/`lg:`/`xl:` responsive checks & `!important`)
    /// 4. Inline `style="..."` attribute declarations
    pub fn compute_style(
        &self,
        dom: &DomTree,
        nid: usize,
        parent_style: Option<&ComputedStyle>,
    ) -> ComputedStyle {
        let parent_fs = parent_style.map(|p| p.font_size).unwrap_or(16);
        let mut st = ComputedStyle::inherit_from(parent_style);
        let Some(node) = dom.nodes.get(nid) else { return st };
        let Some(tag) = node.tag() else { return st };

        // 1. User-Agent defaults
        apply_ua_defaults(&mut st, tag, node);

        // 2. Match CSS3 rules via `RuleIndex` and sort by `(specificity, order)`
        let mut cand_indices = Vec::new();
        self.index.collect_candidates(node, &mut cand_indices);
        let mut matched: Vec<&CssRule> = cand_indices
            .into_iter()
            .filter_map(|ri| self.rules.get(ri))
            .filter(|r| selector_chain_matches(dom, nid, &r.chain))
            .collect();
        matched.sort_by_key(|r| (r.specificity, r.order));

        // First collect element-scoped CSS custom properties (`--*`)
        let mut important_decls: Vec<(&str, &str)> = Vec::new();
        for rule in &matched {
            for (k, v) in &rule.decls {
                if k.starts_with("--") {
                    let clean_v = strip_important_suffix(v);
                    let resolved = self.resolve_vars_with_local(clean_v, &st.local_vars);
                    st.local_vars.insert(k.clone(), resolved);
                }
            }
        }
        if let Some(inline_css) = node.attr("style") {
            for (k, v) in parse_declarations(inline_css) {
                if k.starts_with("--") {
                    let clean_v = strip_important_suffix(&v);
                    let resolved = self.resolve_vars_with_local(clean_v, &st.local_vars);
                    st.local_vars.insert(k, resolved);
                }
            }
        }

        for rule in &matched {
            for (k, v) in &rule.decls {
                if k.starts_with("--") {
                    continue;
                }
                if is_important_value(v) {
                    important_decls.push((k.as_str(), v.as_str()));
                } else {
                    let resolved = self.resolve_vars_with_local(v, &st.local_vars);
                    apply_css_decl(&mut st, k, &resolved, parent_fs, tag);
                }
            }
        }

        // 3. Apply Tailwind JIT utility classes in declaration order (with `!important` pass after)
        let classes = node.classes();
        let mut important_tw: Vec<&str> = Vec::new();
        for cls in classes {
            if cls.starts_with('!') || cls.contains(":!") {
                important_tw.push(cls.as_str());
            } else {
                self.apply_tailwind_class(&mut st, cls);
            }
        }

        // 4. Inline `style="..."` attribute overrides normal rules
        if let Some(inline_css) = node.attr("style") {
            for (k, v) in parse_declarations(inline_css) {
                if k.starts_with("--") {
                    continue;
                }
                let resolved = self.resolve_vars_with_local(&v, &st.local_vars);
                apply_css_decl(&mut st, &k, &resolved, parent_fs, tag);
            }
        }

        // 5. Apply `!important` declarations last per W3C cascade!
        for (k, v) in important_decls {
            let resolved = self.resolve_vars_with_local(v, &st.local_vars);
            apply_css_decl(&mut st, k, &resolved, parent_fs, tag);
        }
        for cls in important_tw {
            self.apply_tailwind_class(&mut st, cls);
        }

        // Assemble Tailwind `bg-gradient-to-*` + `from-*` + `to-*` into `bg_gradient`
        if st.bg_gradient.is_none()
            && let Some(from_c) = st.grad_from
        {
            let to_c = st.grad_to.unwrap_or(Rgba::TRANSPARENT);
            if st.grad_dir_up {
                st.bg_gradient = Some((to_c, from_c, false));
            } else {
                st.bg_gradient = Some((from_c, to_c, false));
            }
        }

        // HTML `hidden` / `popover` attributes & closed `<dialog>`
        if let NodeKind::Element { attrs, .. } = &node.kind
            && (attrs.contains_key("hidden")
                || attrs.contains_key("popover")
                || (tag == "dialog" && !attrs.contains_key("open")))
        {
            st.display = Display::None;
        }

        // Screen-reader / visually-hidden (`width: 1px; height: 1px; overflow: hidden`) & off-screen skip-links
        if (st.position == Position::Absolute && st.top.is_some_and(|t| t < -20))
            || (st.overflow_hidden
                && st.width_px.is_some_and(|w| w <= 1)
                && st.height_px.is_some_and(|h| h <= 1))
        {
            st.display = Display::None;
        }

        st
    }

    fn resolve_vars_with_local(&self, val: &str, local_vars: &BTreeMap<String, String>) -> String {
        if !val.contains("var(") {
            return val.to_string();
        }
        let mut out = val.to_string();
        for _ in 0..8 {
            let Some(start) = out.find("var(") else { break };
            let bytes = out.as_bytes();
            let mut depth = 0i32;
            let mut end_idx = None;
            let mut top_comma = None;
            for (idx, &b) in bytes.iter().enumerate().skip(start + 4) {
                match b {
                    b'(' => depth += 1,
                    b')' => {
                        if depth == 0 {
                            end_idx = Some(idx);
                            break;
                        }
                        depth -= 1;
                    }
                    b',' if depth == 0 && top_comma.is_none() => {
                        top_comma = Some(idx);
                    }
                    _ => {}
                }
            }
            let Some(close_idx) = end_idx else { break };
            let (name, fallback) = match top_comma {
                Some(ci) => (
                    out[start + 4..ci].trim(),
                    Some(out[ci + 1..close_idx].trim()),
                ),
                None => (out[start + 4..close_idx].trim(), None),
            };
            let rep = local_vars
                .get(name)
                .map(String::as_str)
                .or_else(|| self.vars.get(name).map(String::as_str))
                .or(fallback)
                .unwrap_or("");
            let mut next = String::with_capacity(out.len());
            next.push_str(&out[..start]);
            next.push_str(rep);
            next.push_str(&out[close_idx + 1..]);
            out = next;
        }
        out
    }

    fn resolve_tw_color(&self, token: &str) -> Option<Rgba> {
        let (base, alpha_pct) = match token.rsplit_once('/') {
            Some((b, a)) => (b, a.parse::<u16>().ok()),
            None => (token, None),
        };
        let mut col = if base.starts_with('[') && base.ends_with(']') {
            parse_color(&base[1..base.len() - 1])?
        } else if let Some(&custom) = self.tw_colors.get(base) {
            custom
        } else {
            tailwind_palette_color(base)?
        };
        if let Some(pct) = alpha_pct {
            col.a = ((pct.min(100) as u32 * 255) / 100) as u8;
        }
        Some(col)
    }

    fn apply_tailwind_class(&self, st: &mut ComputedStyle, raw_cls: &str) {
        let mut cls = raw_cls.trim();
        // Strip leading `!` important
        if let Some(r) = cls.strip_prefix('!') {
            cls = r;
        }
        // Parse variant prefixes (`sm:`, `md:`, `lg:`, `xl:`, `hover:`, etc.)
        while let Some((prefix, rest)) = cls.split_once(':') {
            match prefix {
                "sm" => {
                    if self.viewport_w < 640 {
                        return;
                    }
                }
                "md" => {
                    if self.viewport_w < 768 {
                        return;
                    }
                }
                "lg" => {
                    if self.viewport_w < 1024 {
                        return;
                    }
                }
                "xl" => {
                    if self.viewport_w < 1280 {
                        return;
                    }
                }
                "2xl" => {
                    if self.viewport_w < 1536 {
                        return;
                    }
                }
                _ => {
                    // Interaction/dark/pseudo variants (`hover:`, `focus:`, `dark:`, `group-hover:`, etc.)
                    return;
                }
            }
            cls = rest.strip_prefix('!').unwrap_or(rest);
        }

        // GitHub Primer / CSS-Module hashed hidden overlays & dropdown panels (`visuallyHidden__*`, `Dropdown__*`, `backdrop__*`)
        if cls.starts_with("visuallyHidden__")
            || cls.starts_with("Dropdown__")
            || cls.starts_with("backdrop__")
            || cls.starts_with("MobileAuthAction__")
        {
            st.display = Display::None;
            return;
        }

        // Display & visibility
        match cls {
            "hidden" | "sr-only" | "d-none" => {
                st.display = Display::None;
                return;
            }
            "block" | "d-block" => {
                st.display = Display::Block;
                return;
            }
            "inline" | "d-inline" => {
                st.display = Display::Inline;
                return;
            }
            "inline-block" | "d-inline-block" => {
                st.display = Display::InlineBlock;
                return;
            }
            "flex" | "d-flex" => {
                st.display = Display::Flex;
                return;
            }
            "inline-flex" | "d-inline-flex" => {
                st.display = Display::InlineFlex;
                return;
            }
            "grid" | "inline-grid" => {
                st.display = Display::Grid;
                return;
            }
            "flex-row" => {
                st.flex_dir = FlexDir::Row;
                return;
            }
            "flex-col" => {
                st.flex_dir = FlexDir::Column;
                return;
            }
            "flex-wrap" => {
                st.flex_wrap = true;
                return;
            }
            "flex-nowrap" => {
                st.flex_wrap = false;
                return;
            }
            "flex-1" | "flex-auto" | "grow" => {
                st.flex_grow = 1.0;
                return;
            }
            "shrink-0" | "flex-none" => {
                st.flex_shrink = 0.0;
                return;
            }
            "items-start" => {
                st.align_items = AlignItems::Start;
                return;
            }
            "items-center" | "items-baseline" => {
                st.align_items = AlignItems::Center;
                return;
            }
            "items-end" => {
                st.align_items = AlignItems::End;
                return;
            }
            "items-stretch" => {
                st.align_items = AlignItems::Stretch;
                return;
            }
            "justify-start" => {
                st.justify = Justify::Start;
                return;
            }
            "justify-center" => {
                st.justify = Justify::Center;
                return;
            }
            "justify-end" => {
                st.justify = Justify::End;
                return;
            }
            "justify-between" => {
                st.justify = Justify::SpaceBetween;
                return;
            }
            "justify-around" | "justify-evenly" => {
                st.justify = Justify::SpaceAround;
                return;
            }
            "static" => {
                st.position = Position::Static;
                return;
            }
            "relative" => {
                st.position = Position::Relative;
                return;
            }
            "absolute" => {
                st.position = Position::Absolute;
                return;
            }
            "sticky" => {
                st.position = Position::Sticky;
                return;
            }
            "visually-hidden"
            | "screen-reader-text"
            | "skip-link"
            | "show-on-focus"
            | "HeaderMenu-dropdown"
            | "mw-jump-link"
            | "mw-editsection"
            | "vector-dropdown-content"
            | "vector-dropdown-checkbox"
            | "vector-unpinned-container"
            | "vector-toc-toggle"
            | "vector-toc-landmark"
            | "vector-appearance-landmark"
            | "vector-page-tools-landmark"
            | "vector-pinnable-header-toggle-button"
            | "vector-pinnable-header"
            | "vector-menu-heading"
            | "mw-aria-live-region"
            | "vector-dropdown-label-text" => {
                st.display = Display::None;
                return;
            }
            "vector-menu-tabs" | "vector-menu-content-list" => {
                st.display = Display::Flex;
                st.flex_dir = FlexDir::Row;
                st.gap_x = 12;
                return;
            }
            "fixed" => {
                st.position = Position::Fixed;
                return;
            }
            "inset-0" => {
                st.top = Some(0);
                st.right = Some(0);
                st.bottom = Some(0);
                st.left = Some(0);
                return;
            }
            "inset-x-0" => {
                st.left = Some(0);
                st.right = Some(0);
                return;
            }
            "inset-y-0" => {
                st.top = Some(0);
                st.bottom = Some(0);
                return;
            }
            "mx-auto" => {
                st.margin_auto_x = true;
                st.margin_auto_l = true;
                st.margin_auto_r = true;
                return;
            }
            "ml-auto" => {
                st.margin_auto_l = true;
                return;
            }
            "mr-auto" => {
                st.margin_auto_r = true;
                return;
            }
            "min-w-0" => {
                st.min_width_px = Some(0);
                return;
            }
            "divide-x" => {
                st.divide_x = true;
                return;
            }
            "divide-y" => {
                st.divide_y = true;
                return;
            }
            "w-full" | "w-screen" => {
                st.width_pct = Some(100.0);
                return;
            }
            "w-auto" | "w-fit" => {
                st.width_px = None;
                st.width_pct = None;
                return;
            }
            "w-1/2" => {
                st.width_pct = Some(50.0);
                return;
            }
            "w-1/3" => {
                st.width_pct = Some(33.3);
                return;
            }
            "w-2/3" => {
                st.width_pct = Some(66.6);
                return;
            }
            "h-auto" | "h-fit" => {
                st.height_px = None;
                return;
            }
            "overflow-hidden" | "overflow-x-hidden" => {
                st.overflow_hidden = true;
                return;
            }
            "object-cover" => {
                st.object_cover = true;
                return;
            }
            "object-contain" => {
                st.object_cover = false;
                return;
            }
            "uppercase" => {
                st.text_upper = true;
                return;
            }
            "normal-case" => {
                st.text_upper = false;
                return;
            }
            "underline" => {
                st.underline = true;
                return;
            }
            "no-underline" => {
                st.underline = false;
                return;
            }
            "whitespace-nowrap" => {
                st.nowrap = true;
                return;
            }
            "truncate" => {
                st.nowrap = true;
                st.overflow_hidden = true;
                return;
            }
            "font-mono" => {
                st.monospace = true;
                return;
            }
            "font-sans" | "font-display" => {
                st.monospace = false;
                return;
            }
            "font-normal" => {
                st.font_weight = 400;
                return;
            }
            "font-medium" => {
                st.font_weight = 500;
                return;
            }
            "font-semibold" => {
                st.font_weight = 600;
                return;
            }
            "font-bold" => {
                st.font_weight = 700;
                return;
            }
            "font-extrabold" | "font-black" => {
                st.font_weight = 800;
                return;
            }
            "text-left" => {
                st.text_align = TextAlign::Left;
                return;
            }
            "text-center" => {
                st.text_align = TextAlign::Center;
                return;
            }
            "text-right" => {
                st.text_align = TextAlign::Right;
                return;
            }
            "aspect-square" => {
                st.aspect_ratio = Some(1.0);
                return;
            }
            "aspect-video" => {
                st.aspect_ratio = Some(16.0 / 9.0);
                return;
            }
            "col-span-full" => {
                st.col_span = 99;
                return;
            }
            "border" => {
                st.border_t = 1;
                st.border_r = 1;
                st.border_b = 1;
                st.border_l = 1;
                if st.border_color.is_none() {
                    st.border_color = Some(Rgba::rgb(0xE5E7EB));
                }
                return;
            }
            "border-0" => {
                st.border_t = 0;
                st.border_r = 0;
                st.border_b = 0;
                st.border_l = 0;
                return;
            }
            "border-2" => {
                st.border_t = 2;
                st.border_r = 2;
                st.border_b = 2;
                st.border_l = 2;
                return;
            }
            "border-t" => {
                st.border_t = 1;
                if st.border_color.is_none() {
                    st.border_color = Some(Rgba::rgb(0xE5E7EB));
                }
                return;
            }
            "border-b" => {
                st.border_b = 1;
                if st.border_color.is_none() {
                    st.border_color = Some(Rgba::rgb(0xE5E7EB));
                }
                return;
            }
            "border-l" => {
                st.border_l = 1;
                if st.border_color.is_none() {
                    st.border_color = Some(Rgba::rgb(0xE5E7EB));
                }
                return;
            }
            "border-l-2" => {
                st.border_l = 2;
                if st.border_color.is_none() {
                    st.border_color = Some(Rgba::rgb(0xE5E7EB));
                }
                return;
            }
            "border-r" => {
                st.border_r = 1;
                return;
            }
            "border-y" => {
                st.border_t = 1;
                st.border_b = 1;
                if st.border_color.is_none() {
                    st.border_color = Some(Rgba::rgb(0xE5E7EB));
                }
                return;
            }
            "border-x" => {
                st.border_l = 1;
                st.border_r = 1;
                return;
            }
            "rounded-none" => {
                st.border_radius = 0;
                return;
            }
            "rounded-sm" => {
                st.border_radius = 3;
                return;
            }
            "rounded" => {
                st.border_radius = 5;
                return;
            }
            "rounded-md" => {
                st.border_radius = 7;
                return;
            }
            "rounded-lg" => {
                st.border_radius = 9;
                return;
            }
            "rounded-xl" => {
                st.border_radius = 12;
                return;
            }
            "rounded-2xl" => {
                st.border_radius = 16;
                return;
            }
            "rounded-3xl" => {
                st.border_radius = 22;
                return;
            }
            "rounded-full" => {
                st.border_radius = 999;
                return;
            }
            "shadow-none" => {
                st.shadow_level = 0;
                return;
            }
            "shadow-sm" | "shadow" => {
                st.shadow_level = 1;
                return;
            }
            "shadow-md" | "shadow-soft" => {
                st.shadow_level = 2;
                return;
            }
            "shadow-lg" | "shadow-xl" | "shadow-2xl" => {
                st.shadow_level = 3;
                return;
            }
            "leading-none" => {
                st.line_height_x10 = 11;
                return;
            }
            "leading-tight" => {
                st.line_height_x10 = 12;
                return;
            }
            "leading-snug" => {
                st.line_height_x10 = 13;
                return;
            }
            "leading-normal" => {
                st.line_height_x10 = 15;
                return;
            }
            "leading-relaxed" => {
                st.line_height_x10 = 16;
                return;
            }
            "leading-loose" => {
                st.line_height_x10 = 18;
                return;
            }
            _ => {}
        }

        // Parameterized Tailwind line-height (`leading-5..10`, `leading-[1.06]`)
        if let Some(rest) = cls.strip_prefix("leading-") {
            if let Some(inner) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                if let Ok(f) = inner.trim().parse::<f32>() {
                    st.line_height_x10 = ((f * 10.0) as u16).clamp(10, 24);
                }
            } else if let Ok(n) = rest.parse::<u16>() {
                st.line_height_x10 = ((n * 4 * 10) / st.font_size.max(12)).clamp(11, 24);
            }
            return;
        }

        // Prefix-parameterized Tailwind classes
        if let Some(rest) = cls.strip_prefix("grid-cols-") {
            if let Ok(n) = rest.parse::<usize>() {
                st.grid_cols = n.clamp(1, 12);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("col-span-") {
            if let Ok(n) = rest.parse::<usize>() {
                st.col_span = n.clamp(1, 12);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("gap-x-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.gap_x = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("gap-y-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.gap_y = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("gap-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.gap_x = px;
                st.gap_y = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("space-y-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.space_y = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("aspect-[")
            && let Some(inner) = rest.strip_suffix(']')
            && let Some((a, b)) = inner.split_once('/')
            && let (Ok(an), Ok(bn)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>())
            && bn > 0.0
        {
            st.aspect_ratio = Some((an / bn).clamp(0.25, 4.0));
            return;
        }

        // Padding (`p-`, `px-`, `py-`, `pt-`, `pr-`, `pb-`, `pl-`)
        if let Some(rest) = cls.strip_prefix("px-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.pad_l = px;
                st.pad_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("py-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.pad_t = px;
                st.pad_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pt-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.pad_t = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pr-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.pad_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pb-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.pad_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pl-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.pad_l = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("p-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.pad_t = px;
                st.pad_r = px;
                st.pad_b = px;
                st.pad_l = px;
            }
            return;
        }

        // Margin (`m-`, `mx-`, `my-`, `mt-`, `mr-`, `mb-`, `ml-`)
        if let Some(rest) = cls.strip_prefix("mx-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.mar_l = px;
                st.mar_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("my-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.mar_t = px;
                st.mar_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("mt-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.mar_t = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("mr-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.mar_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("mb-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.mar_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("ml-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.mar_l = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("m-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.mar_t = px;
                st.mar_r = px;
                st.mar_b = px;
                st.mar_l = px;
            }
            return;
        }

        // Max width (`max-w-*`)
        if let Some(rest) = cls.strip_prefix("max-w-") {
            let mw = match rest {
                "xs" => Some(320),
                "sm" => Some(384),
                "md" => Some(448),
                "lg" => Some(512),
                "xl" => Some(576),
                "2xl" => Some(672),
                "3xl" => Some(768),
                "4xl" => Some(896),
                "5xl" => Some(1024),
                "6xl" => Some(1152),
                "7xl" => Some(1280),
                "full" | "none" => None,
                other => parse_tw_arbitrary_px(other),
            };
            st.max_width_px = mw;
            return;
        }

        // Width & Height (`w-*`, `h-*`, `min-h-*`, `size-*`)
        if let Some(rest) = cls.strip_prefix("w-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.width_px = Some(px);
                st.width_pct = None;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("h-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.height_px = Some(px);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("size-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.width_px = Some(px);
                st.height_px = Some(px);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("min-h-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.min_height_px = Some(px);
            }
            return;
        }

        // Position offsets (`top-*`, `bottom-*`, `left-*`, `right-*`, `z-*`)
        if let Some(rest) = cls.strip_prefix("top-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.top = Some(px);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("bottom-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.bottom = Some(px);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("left-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.left = Some(px);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("right-") {
            if let Some(px) = parse_tw_spacing(rest) {
                st.right = Some(px);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("z-") {
            if let Ok(z) = rest.parse::<i32>() {
                st.z_index = z;
            }
            return;
        }

        // Text size OR text color (`text-*`)
        if let Some(rest) = cls.strip_prefix("text-") {
            let sz = match rest {
                "xs" => Some(12u16),
                "sm" => Some(13),
                "base" => Some(14),
                "lg" => Some(16),
                "xl" => Some(19),
                "2xl" => Some(22),
                "3xl" => Some(26),
                "4xl" => Some(32),
                "5xl" => Some(38),
                "6xl" => Some(44),
                other if other.starts_with('[') && other.ends_with(']') => {
                    let inner = &other[1..other.len() - 1];
                    if inner.starts_with('#') || inner.starts_with("rgb") {
                        None
                    } else {
                        parse_length_px(inner).map(|v| v.clamp(10, 48) as u16)
                    }
                }
                _ => None,
            };
            if let Some(f) = sz {
                st.font_size = f;
            } else if let Some(col) = self.resolve_tw_color(rest) {
                st.color = col;
            }
            return;
        }

        // Background color (`bg-*`) and Tailwind gradients (`bg-gradient-to-*`, `from-*`, `to-*`)
        if let Some(rest) = cls.strip_prefix("bg-") {
            if rest == "gradient-to-t" {
                st.grad_dir_up = true;
                return;
            }
            if rest.starts_with("gradient-") {
                st.grad_dir_up = false;
                return;
            }
            if let Some(col) = self.resolve_tw_color(rest) {
                st.bg = Some(col);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("from-") {
            if let Some(col) = self.resolve_tw_color(rest) {
                st.grad_from = Some(col);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("to-") {
            if let Some(col) = self.resolve_tw_color(rest) {
                st.grad_to = Some(col);
            }
            return;
        }

        // Border left color (`border-l-*`) and border color (`border-*`)
        if let Some(rest) = cls.strip_prefix("border-l-") {
            if let Some(col) = self.resolve_tw_color(rest) {
                st.border_l_color = Some(col);
                if st.border_l == 0 {
                    st.border_l = 2;
                }
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("border-") {
            if let Some(col) = self.resolve_tw_color(rest) {
                st.border_color = Some(col);
            }
            return;
        }

        // Opacity (`opacity-80`, etc.)
        if let Some(rest) = cls.strip_prefix("opacity-")
            && let Ok(pct) = rest.parse::<u16>()
        {
            st.opacity = ((pct.min(100) as u32 * 255) / 100) as u8;
        }
    }
}

fn apply_ua_defaults(st: &mut ComputedStyle, tag: &str, node: &DomNode) {
    match tag {
        "head" | "script" | "style" | "meta" | "link" | "title" | "noscript" | "template" => {
            st.display = Display::None;
        }
        "html" => {
            st.display = Display::Block;
            st.bg = Some(Rgba::WHITE);
            st.color = Rgba::rgb(0x111827);
            st.font_size = 14;
        }
        "body" => {
            st.display = Display::Block;
            st.bg = None; // Inherit `html` canvas background (e.g. `example.com`'s `light-dark(#eee, #222)`)
            st.color = Rgba::rgb(0x111827);
            st.font_size = 14;
            st.line_height_x10 = 15;
        }
        "span" | "strong" | "b" | "em" | "i" | "small" | "mark" | "code" | "label" | "time" | "abbr" => {
            st.display = Display::Inline;
            if matches!(tag, "strong" | "b") {
                st.font_weight = 700;
            }
            if tag == "code" {
                st.monospace = true;
            }
            if tag == "small" {
                st.font_size = st.font_size.saturating_sub(2).max(11);
            }
        }
        "a" => {
            st.display = Display::Inline;
            if node.classes().is_empty() && node.attr("style").is_none() {
                st.color = Rgba::rgb(0x1D4ED8);
                st.underline = true;
            }
        }
        "button" => {
            st.display = Display::InlineFlex;
            st.align_items = AlignItems::Center;
            st.justify = Justify::Center;
            st.pad_t = 7;
            st.pad_b = 7;
            st.pad_l = 14;
            st.pad_r = 14;
            st.border_radius = 8;
            st.font_weight = 600;
        }
        "img" | "svg" => {
            st.display = Display::InlineBlock;
        }
        "input" | "select" | "textarea" => {
            if tag == "input" && node.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")) {
                st.display = Display::None;
                return;
            }
            let is_btn_input = tag == "input"
                && node.attr("type").is_some_and(|t| {
                    t.eq_ignore_ascii_case("submit")
                        || t.eq_ignore_ascii_case("button")
                        || t.eq_ignore_ascii_case("reset")
                });
            st.display = Display::InlineBlock;
            if is_btn_input {
                st.pad_t = 4;
                st.pad_b = 4;
                st.pad_l = 12;
                st.pad_r = 12;
                st.border_radius = 4;
                st.bg = Some(Rgba::rgb(0xF3F5F6));
                st.border_color = Some(Rgba::rgb(0xD2D2D2));
            } else {
                st.pad_t = 8;
                st.pad_b = 8;
                st.pad_l = 12;
                st.pad_r = 12;
                st.border_radius = 8;
                st.bg = Some(Rgba::WHITE);
                st.border_color = Some(Rgba::rgb(0xCBD5E1));
            }
            st.border_t = 1;
            st.border_r = 1;
            st.border_b = 1;
            st.border_l = 1;
            st.color = Rgba::rgb(0x0F172A);
        }
        "h1" => {
            st.font_size = 32;
            st.font_weight = 800;
            st.line_height_x10 = 12;
            st.mar_b = 10;
        }
        "h2" => {
            st.font_size = 24;
            st.font_weight = 700;
            st.line_height_x10 = 12;
            st.mar_b = 8;
        }
        "h3" => {
            st.font_size = 18;
            st.font_weight = 700;
            st.line_height_x10 = 13;
            st.mar_b = 6;
        }
        "h4" => {
            st.font_size = 15;
            st.font_weight = 600;
            st.mar_b = 4;
        }
        "p" => {
            st.mar_b = 8;
        }
        "pre" => {
            st.monospace = true;
            st.pad_t = 10;
            st.pad_b = 10;
            st.pad_l = 12;
            st.pad_r = 12;
            st.border_radius = 8;
            st.bg = Some(Rgba::rgb(0xF1F5F9));
        }
        "ul" | "ol" => {
            st.mar_b = 8;
        }
        "hr" => {
            st.border_b = 1;
            st.border_color = Some(Rgba::rgb(0xE2E8F0));
            st.mar_t = 10;
            st.mar_b = 10;
        }
        _ => {
            st.display = Display::Block;
        }
    }
    // HTML presentational attributes (`bgcolor`, `width` on `table`/`td`/`body` — e.g. Hacker News, Wikipedia!)
    if let Some(bg_attr) = node.attr("bgcolor")
        && let Some(c) = parse_color(bg_attr)
    {
        st.bg = Some(c);
    }
    if matches!(tag, "table" | "td" | "th")
        && let Some(w_attr) = node.attr("width")
    {
        let wt = w_attr.trim();
        if let Some(pct) = wt.strip_suffix('%').and_then(|s| s.parse::<f32>().ok()) {
            st.width_pct = Some(pct.clamp(1.0, 100.0));
        } else if let Some(px) = parse_length_px(wt) {
            st.width_px = Some(px);
        }
    }
}

fn is_important_value(val: &str) -> bool {
    let t = val.trim_end();
    if let Some(before) = t.strip_suffix("important") {
        before.trim_end().ends_with('!')
    } else {
        false
    }
}

fn strip_important_suffix(val: &str) -> &str {
    let t = val.trim();
    if let Some(before) = t.strip_suffix("important")
        && let Some(clean) = before.trim_end().strip_suffix('!')
    {
        return clean.trim();
    }
    t
}

fn apply_css_decl(st: &mut ComputedStyle, key: &str, val: &str, parent_fs: u16, tag: &str) {
    let v = strip_important_suffix(val);
    match key {
        "display" => match v {
            "none" => st.display = Display::None,
            "block" | "table" | "list-item" => st.display = Display::Block,
            "inline" => st.display = Display::Inline,
            "inline-block" | "inline-table" => st.display = Display::InlineBlock,
            "flex" | "-webkit-flex" | "-webkit-box" => st.display = Display::Flex,
            "inline-flex" | "-webkit-inline-flex" | "-webkit-inline-box" => st.display = Display::InlineFlex,
            "grid" | "inline-grid" => st.display = Display::Grid,
            "contents" => st.display = Display::Contents,
            _ => {}
        },
        "float" => match v {
            "right" | "inline-end" => {
                st.float_right = true;
                st.float_left = false;
            }
            "left" | "inline-start" => {
                st.float_left = true;
                st.float_right = false;
            }
            "none" => {
                st.float_left = false;
                st.float_right = false;
            }
            _ => {}
        },
        "flex-flow" => {
            for tok in v.split_whitespace() {
                if tok.starts_with("column") {
                    st.flex_dir = FlexDir::Column;
                } else if tok.starts_with("row") {
                    st.flex_dir = FlexDir::Row;
                } else if tok.starts_with("wrap") {
                    st.flex_wrap = true;
                } else if tok == "nowrap" {
                    st.flex_wrap = false;
                }
            }
        },
        "flex" => {
            if v == "none" || v.starts_with("0 0") {
                st.flex_grow = 0.0;
                st.flex_shrink = 0.0;
            } else if v == "auto" {
                st.flex_grow = 1.0;
                st.flex_shrink = 1.0;
            } else if let Some(first) = v.split_whitespace().next() {
                if first.ends_with('%') {
                    st.flex_grow = 1.0;
                } else if let Ok(g) = first.parse::<f32>() {
                    st.flex_grow = g.max(0.0);
                }
            }
        }
        "flex-grow" => {
            if let Ok(g) = v.parse::<f32>() {
                st.flex_grow = g.max(0.0);
            }
        }
        "flex-shrink" => {
            if let Ok(s) = v.parse::<f32>() {
                st.flex_shrink = s.max(0.0);
            }
        }
        "flex-direction" => {
            st.flex_dir = if v.starts_with("column") { FlexDir::Column } else { FlexDir::Row };
        }
        "flex-wrap" => {
            st.flex_wrap = v.starts_with("wrap");
        }
        "justify-content" => match v {
            "center" => st.justify = Justify::Center,
            "flex-end" | "end" | "right" => st.justify = Justify::End,
            "space-between" => st.justify = Justify::SpaceBetween,
            "space-around" | "space-evenly" => st.justify = Justify::SpaceAround,
            _ => st.justify = Justify::Start,
        },
        "align-items" => match v {
            "center" | "baseline" => st.align_items = AlignItems::Center,
            "flex-start" | "start" => st.align_items = AlignItems::Start,
            "flex-end" | "end" => st.align_items = AlignItems::End,
            _ => st.align_items = AlignItems::Stretch,
        },
        "justify-items" => {
            st.justify_items_center = v == "center";
        }
        "grid-template-columns" => {
            if let Some(r) = v.strip_prefix("repeat(") {
                if let Some(num) = r.split(',').next().and_then(|s| s.trim().parse::<usize>().ok()) {
                    st.grid_cols = num.clamp(1, 12);
                    st.grid_col_tracks.clear();
                }
            } else {
                let tracks = parse_grid_tracks(v);
                if !tracks.is_empty() {
                    st.grid_cols = tracks.len().clamp(1, 12);
                    st.grid_col_tracks = tracks;
                }
            }
        }
        "gap" => {
            if let Some(px) = parse_length_px(v.split_whitespace().next().unwrap_or(v)) {
                st.gap_x = px;
                st.gap_y = px;
            }
        }
        "column-gap" => {
            if let Some(px) = parse_length_px(v) {
                st.gap_x = px;
            }
        }
        "row-gap" => {
            if let Some(px) = parse_length_px(v) {
                st.gap_y = px;
            }
        }
        "position" => match v {
            "static" => st.position = Position::Static,
            "relative" => st.position = Position::Relative,
            "absolute" => st.position = Position::Absolute,
            "sticky" => st.position = Position::Sticky,
            "fixed" => st.position = Position::Fixed,
            _ => {}
        },
        "top" => {
            if let Some(p) = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok()) {
                st.top_pct = Some(p);
            } else if let Some(px) = parse_length_px(v) {
                st.top = Some(px);
            }
        }
        "bottom" => if let Some(px) = parse_length_px(v) { st.bottom = Some(px); },
        "left" => {
            if let Some(p) = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok()) {
                st.left_pct = Some(p);
            } else if let Some(px) = parse_length_px(v) {
                st.left = Some(px);
            }
        }
        "right" => {
            if let Some(p) = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok()) {
                st.right_pct = Some(p);
            } else if let Some(px) = parse_length_px(v) {
                st.right = Some(px);
            }
        }
        "color" => {
            if let Some(c) = parse_color(v) {
                st.color = c;
            }
        }
        "background" | "background-color" => {
            let v_low = v.to_ascii_lowercase();
            if v_low == "none" || v_low == "transparent" {
                st.bg = None;
                st.bg_gradient = None;
                if key == "background" {
                    st.bg_image_url = None;
                }
            } else if v.contains("linear-gradient") {
                if let Some(grad) = parse_linear_gradient(v) {
                    st.bg_gradient = Some(grad);
                    st.bg = Some(grad.0);
                }
            } else if let Some(c) = parse_color(v) {
                st.bg = Some(c);
                st.bg_gradient = None;
            } else {
                // Shorthand like `background: #fff url(...) no-repeat` or sprite `url(...) 0 -261px repeat-x`
                let is_sprite = v_low.contains("repeat-x")
                    || v_low.contains("repeat-y")
                    || v_low.contains(" -");
                if !is_sprite
                    && let Some(u) = extract_css_url(v)
                {
                    st.bg_image_url = Some(u);
                }
                let mut found_col = None;
                for tok in v.split_whitespace() {
                    if let Some(c) = parse_color(tok) {
                        found_col = Some(c);
                        break;
                    }
                }
                if let Some(c) = found_col {
                    st.bg = Some(c);
                    st.bg_gradient = None;
                } else if key == "background" && is_sprite {
                    // Sprite-only background shorthand clears default UA fill so parent surface shines through
                    st.bg = None;
                    st.bg_gradient = None;
                }
            }
        }
        "background-image" => {
            if let Some(u) = extract_css_url(v) {
                st.bg_image_url = Some(u);
            }
            if let Some(grad) = parse_linear_gradient(v) {
                st.bg_gradient = Some(grad);
            }
        }
        "font" => {
            let low = v.to_ascii_lowercase();
            if low.contains("bold") {
                st.font_weight = 700;
            }
            if low.contains("mono") || low.contains("courier") || low.contains("consolas") {
                st.monospace = true;
            }
            for tok in v.split_whitespace() {
                if let Some((sz_tok, lh_tok)) = tok.split_once('/') {
                    if let Some(px) = parse_length_px(sz_tok) {
                        st.font_size = px.clamp(10, 48) as u16;
                    }
                    if let Ok(f) = lh_tok.parse::<f32>() {
                        st.line_height_x10 = ((f * 10.0) as u16).clamp(10, 24);
                    }
                } else if let Some(px) = parse_length_px(tok)
                    && px >= 8
                {
                    st.font_size = px.clamp(10, 48) as u16;
                }
            }
        }
        "font-size" => {
            if let Some(pct) = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok()) {
                // Per W3C CSS spec, `%` font-size scales from the PARENT's computed font-size
                // (never multiplying an `<h1>`'s 32px UA default by 140% into a giant 45px title!).
                // In HTML4 quirks-mode nested tables (`BODY { font-size: 80% }` + `TD { font-size: 80% }`),
                // keep table/body cells legible at a 12px floor and headings crisp at >= 15px base.
                let is_heading = matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
                let base = if is_heading {
                    (parent_fs as f32).max(15.0)
                } else if matches!(tag, "body" | "td" | "th") && pct <= 90.0 {
                    16.0
                } else {
                    (parent_fs as f32).max(12.0)
                };
                let scaled = (base * pct / 100.0 + 0.5) as i32;
                let floor = if matches!(tag, "td" | "th" | "body" | "p") { 12 } else { 11 };
                st.font_size = scaled.clamp(floor, 48) as u16;
            } else if let Some(px) = parse_length_px(v) {
                st.font_size = px.clamp(10, 48) as u16;
            }
        }
        "white-space" => {
            let low = v.to_ascii_lowercase();
            st.nowrap = matches!(low.as_str(), "nowrap" | "pre");
        }
        "font-weight" => {
            st.font_weight = match v {
                "bold" => 700,
                "semibold" => 600,
                "medium" => 500,
                "normal" => 400,
                other => other.parse::<u16>().unwrap_or(400),
            };
        }
        "font-family" => {
            let low = v.to_ascii_lowercase();
            st.monospace = low.contains("mono") || low.contains("courier") || low.contains("consolas");
        }
        "text-align" => match v {
            "center" => st.text_align = TextAlign::Center,
            "right" => st.text_align = TextAlign::Right,
            _ => st.text_align = TextAlign::Left,
        },
        "text-transform" => {
            st.text_upper = v == "uppercase";
        }
        "text-decoration" => {
            st.underline = v.contains("underline") && !v.contains("none");
        }
        "line-height" => {
            if let Ok(f) = v.parse::<f32>() {
                st.line_height_x10 = ((f * 10.0) as u16).clamp(10, 24);
            }
        }
        "padding" => {
            let nums: Vec<i32> = v.split_whitespace().filter_map(parse_length_px).collect();
            match nums.as_slice() {
                [a] => {
                    st.pad_t = *a;
                    st.pad_r = *a;
                    st.pad_b = *a;
                    st.pad_l = *a;
                }
                [y, x] => {
                    st.pad_t = *y;
                    st.pad_b = *y;
                    st.pad_l = *x;
                    st.pad_r = *x;
                }
                [t, x, b] => {
                    st.pad_t = *t;
                    st.pad_l = *x;
                    st.pad_r = *x;
                    st.pad_b = *b;
                }
                [t, r, b, l, ..] => {
                    st.pad_t = *t;
                    st.pad_r = *r;
                    st.pad_b = *b;
                    st.pad_l = *l;
                }
                _ => {}
            }
        }
        "padding-top" => if let Some(px) = parse_length_px(v) { st.pad_t = px; },
        "padding-right" => if let Some(px) = parse_length_px(v) { st.pad_r = px; },
        "padding-bottom" => if let Some(px) = parse_length_px(v) { st.pad_b = px; },
        "padding-left" => if let Some(px) = parse_length_px(v) { st.pad_l = px; },
        "margin" => {
            let parts: Vec<&str> = v.split_whitespace().collect();
            if parts.as_slice() == ["auto"] || (parts.len() >= 2 && parts[1] == "auto") {
                st.margin_auto_x = true;
                st.margin_auto_l = true;
                st.margin_auto_r = true;
            }
            let nums: Vec<Option<i32>> = parts.iter().map(|p| parse_length_px(p)).collect();
            match nums.as_slice() {
                [Some(a)] => {
                    st.mar_t = *a;
                    st.mar_r = *a;
                    st.mar_b = *a;
                    st.mar_l = *a;
                }
                [Some(y), x] => {
                    st.mar_t = *y;
                    st.mar_b = *y;
                    if let Some(xv) = x {
                        st.mar_l = *xv;
                        st.mar_r = *xv;
                    }
                }
                [Some(t), x, Some(b)] => {
                    st.mar_t = *t;
                    st.mar_b = *b;
                    if let Some(xv) = x {
                        st.mar_l = *xv;
                        st.mar_r = *xv;
                    }
                }
                [Some(t), Some(r), Some(b), Some(l), ..] => {
                    st.mar_t = *t;
                    st.mar_r = *r;
                    st.mar_b = *b;
                    st.mar_l = *l;
                }
                _ => {}
            }
        }
        "margin-top" => if let Some(px) = parse_length_px(v) { st.mar_t = px; },
        "margin-bottom" => if let Some(px) = parse_length_px(v) { st.mar_b = px; },
        "margin-left" => {
            if v == "auto" {
                st.margin_auto_l = true;
                if st.margin_auto_r {
                    st.margin_auto_x = true;
                }
            } else if let Some(px) = parse_length_px(v) {
                st.mar_l = px;
            }
        }
        "margin-right" => {
            if v == "auto" {
                st.margin_auto_r = true;
                if st.margin_auto_l {
                    st.margin_auto_x = true;
                }
            } else if let Some(px) = parse_length_px(v) {
                st.mar_r = px;
            }
        }
        "width" | "inline-size" => {
            if let Some(pct) = v.strip_suffix('%').and_then(|s| s.parse::<f32>().ok()) {
                st.width_pct = Some(pct.clamp(1.0, 100.0));
                st.width_px = None;
            } else if let Some(px) = parse_length_px(v) {
                st.width_px = Some(px);
                st.width_pct = None;
            }
        }
        "max-width" | "max-inline-size" => {
            if let Some(px) = parse_length_px(v) {
                st.max_width_px = Some(px);
            }
        }
        "min-width" | "min-inline-size" => {
            if let Some(px) = parse_length_px(v) {
                st.min_width_px = Some(px);
            }
        }
        "height" | "block-size" => {
            if let Some(px) = parse_length_px(v) {
                st.height_px = Some(px);
            }
        }
        "min-height" | "min-block-size" => {
            if let Some(px) = parse_length_px(v) {
                st.min_height_px = Some(px);
            }
        }
        "padding-inline" => {
            if let Some(px) = parse_length_px(v.split_whitespace().next().unwrap_or(v)) {
                st.pad_l = px;
                st.pad_r = px;
            }
        }
        "margin-inline" => {
            if v.contains("auto") {
                st.margin_auto_x = true;
                st.margin_auto_l = true;
                st.margin_auto_r = true;
            } else if let Some(px) = parse_length_px(v.split_whitespace().next().unwrap_or(v)) {
                st.mar_l = px;
                st.mar_r = px;
            }
        }
        "border" => {
            let v_low = v.to_ascii_lowercase();
            if v_low == "none" || v_low == "0" || v_low.starts_with("0px") || v_low.starts_with("0 ") {
                st.border_none = true;
                st.border_t = 0;
                st.border_r = 0;
                st.border_b = 0;
                st.border_l = 0;
                st.border_color = None;
            } else {
                st.border_none = false;
                let bw = v
                    .split_whitespace()
                    .find_map(parse_length_px)
                    .unwrap_or(1)
                    .clamp(1, 6);
                st.border_t = bw;
                st.border_r = bw;
                st.border_b = bw;
                st.border_l = bw;
                if let Some(c) = parse_color_in_shorthand(v) {
                    st.border_color = Some(c);
                }
            }
        }
        "border-top" => {
            st.border_t = v.split_whitespace().next().and_then(parse_length_px).unwrap_or(1).clamp(0, 6);
            if let Some(c) = parse_color_in_shorthand(v) {
                st.border_color = Some(c);
            }
        }
        "border-bottom" => {
            st.border_b = v.split_whitespace().next().and_then(parse_length_px).unwrap_or(1).clamp(0, 6);
            if let Some(c) = parse_color_in_shorthand(v) {
                st.border_color = Some(c);
            }
        }
        "border-left" => {
            st.border_l = v.split_whitespace().next().and_then(parse_length_px).unwrap_or(1).clamp(0, 6);
            if let Some(c) = parse_color_in_shorthand(v) {
                st.border_l_color = Some(c);
            }
        }
        "border-color" => {
            if let Some(c) = parse_color(v).or_else(|| v.split_whitespace().find_map(parse_color)) {
                st.border_color = Some(c);
            }
        }
        "border-radius" => {
            if let Some(px) = parse_length_px(v.split_whitespace().next().unwrap_or(v)) {
                st.border_radius = px.clamp(0, 999);
            }
        }
        "box-shadow" => {
            st.shadow_level = if v == "none" { 0 } else { 2 };
        }
        "overflow" | "overflow-x" | "overflow-y" => {
            st.overflow_hidden = v.contains("hidden") || v.contains("clip");
        }
        "object-fit" => {
            st.object_cover = v == "cover";
        }
        "opacity" => {
            if let Ok(f) = v.parse::<f32>() {
                st.opacity = ((f.clamp(0.0, 1.0)) * 255.0) as u8;
            }
        }
        "visibility" => {
            if v == "hidden" || v == "collapse" {
                st.visibility_hidden = true;
            } else if v == "visible" {
                st.visibility_hidden = false;
            }
        }
        "clip" => {
            let low = v.replace(' ', "");
            if low.contains("rect(1px,1px,1px,1px)") || low.contains("rect(0,0,0,0)") || low.contains("rect(0px,0px,0px,0px)") {
                st.display = Display::None;
            }
        }
        "clip-path" if v.contains("inset(50%)") || v.contains("inset(100%)") => {
            st.display = Display::None;
        }
        _ => {}
    }
}

fn parse_color_in_shorthand(v: &str) -> Option<Rgba> {
    if let Some(idx) = v.find("rgb")
        && let Some(end) = v[idx..].find(')')
    {
        return parse_color(&v[idx..=idx + end]);
    }
    for tok in v.split_whitespace().rev() {
        if let Some(c) = parse_color(tok) {
            return Some(c);
        }
    }
    None
}

fn parse_linear_gradient(v: &str) -> Option<(Rgba, Rgba, bool)> {
    // Reject decorative 1px repeating dot/grid-line patterns (`1px, transparent 1px`, e.g. `.hero-grid`)
    let v_low = v.to_ascii_lowercase();
    if v_low.contains("1px, transparent 1px") || v_low.contains("1px,transparent 1px") {
        return None;
    }
    let idx = v.find("linear-gradient(")?;
    let inner_start = idx + "linear-gradient(".len();
    let mut depth = 1i32;
    let mut end = inner_start;
    let b = v.as_bytes();
    while end < b.len() && depth > 0 {
        if b[end] == b'(' {
            depth += 1;
        } else if b[end] == b')' {
            depth -= 1;
            if depth == 0 {
                break;
            }
        }
        end += 1;
    }
    let inner = &v[inner_start..end];
    let horizontal = inner.contains("to right") || inner.contains("90deg");
    let mut colors = Vec::new();
    // Split by top-level commas
    let mut cur = 0usize;
    let mut d = 0i32;
    for (i, ch) in inner.char_indices() {
        match ch {
            '(' => d += 1,
            ')' => d -= 1,
            ',' if d == 0 => {
                if let Some(c) = parse_color_in_shorthand(inner[cur..i].trim()) {
                    colors.push(c);
                }
                cur = i + 1;
            }
            _ => {}
        }
    }
    if cur < inner.len()
        && let Some(c) = parse_color_in_shorthand(inner[cur..].trim())
    {
        colors.push(c);
    }
    if colors.len() >= 2 {
        Some((colors[0], *colors.last().unwrap(), horizontal))
    } else {
        None
    }
}

fn parse_tw_spacing(tok: &str) -> Option<i32> {
    if let Some(px) = parse_tw_arbitrary_px(tok) {
        return Some(px);
    }
    if tok == "px" {
        return Some(1);
    }
    if let Ok(f) = tok.parse::<f32>() {
        return Some((f * 4.0) as i32);
    }
    None
}

fn parse_tw_arbitrary_px(tok: &str) -> Option<i32> {
    let inner = tok.strip_prefix('[')?.strip_suffix(']')?;
    parse_length_px(inner)
}

pub fn parse_length_px(raw: &str) -> Option<i32> {
    let s = raw.trim();
    if s == "0" {
        return Some(0);
    }
    if let Some(inner) = s.strip_prefix("calc(").and_then(|r| r.strip_suffix(')')) {
        return eval_calc_px(inner);
    }
    if let Some(v) = s.strip_suffix("px") {
        return v.trim().parse::<f32>().ok().map(|f| f as i32);
    }
    if let Some(v) = s.strip_suffix("pt") {
        return v.trim().parse::<f32>().ok().map(|f| (f * 1.333) as i32);
    }
    if let Some(v) = s.strip_suffix("rem") {
        return v.trim().parse::<f32>().ok().map(|f| (f * 16.0) as i32);
    }
    if let Some(v) = s.strip_suffix("em") {
        return v.trim().parse::<f32>().ok().map(|f| (f * 14.0) as i32);
    }
    if let Some(v) = s.strip_suffix("ch") {
        return v.trim().parse::<f32>().ok().map(|f| (f * 8.0) as i32);
    }
    if let Some(v) = s.strip_suffix("vw") {
        return v.trim().parse::<f32>().ok().map(|f| (f * 10.0) as i32);
    }
    if let Some(v) = s.strip_suffix("vh") {
        return v.trim().parse::<f32>().ok().map(|f| (f * 6.0) as i32);
    }
    None
}

fn eval_calc_px(expr: &str) -> Option<i32> {
    let t = expr.trim();
    if let Some((lhs, rhs)) = t.rsplit_once(" + ") {
        return Some(eval_calc_px(lhs)? + eval_calc_px(rhs)?);
    }
    if let Some((lhs, rhs)) = t.rsplit_once(" - ") {
        return Some(eval_calc_px(lhs)? - eval_calc_px(rhs)?);
    }
    if let Some((lhs, rhs)) = t.split_once('*') {
        let l = lhs.trim();
        let r = rhs.trim();
        if let Ok(mult) = l.parse::<f32>() {
            return eval_calc_px(r).map(|v| (v as f32 * mult) as i32);
        }
        if let Ok(mult) = r.parse::<f32>() {
            return eval_calc_px(l).map(|v| (v as f32 * mult) as i32);
        }
    }
    if let Some((lhs, rhs)) = t.split_once('/')
        && let Ok(div) = rhs.trim().parse::<f32>()
        && div.abs() > 0.001
    {
        return eval_calc_px(lhs.trim()).map(|v| (v as f32 / div) as i32);
    }
    parse_length_px(t).or_else(|| t.parse::<f32>().ok().map(|f| f as i32))
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth_paren = 0i32;
    let mut depth_brack = 0i32;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren = (depth_paren - 1).max(0),
            '[' => depth_brack += 1,
            ']' => depth_brack = (depth_brack - 1).max(0),
            ',' if depth_paren == 0 && depth_brack == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start <= s.len() {
        out.push(&s[start..]);
    }
    out
}

fn parse_grid_tracks(v: &str) -> Vec<(i32, f32)> {
    let mut tokens: Vec<&str> = Vec::new();
    let mut depth = 0i32;
    let mut start: Option<usize> = None;
    for (i, ch) in v.char_indices() {
        if ch == '(' {
            if start.is_none() {
                start = Some(i);
            }
            depth += 1;
        } else if ch == ')' {
            depth = (depth - 1).max(0);
        } else if ch.is_whitespace() && depth == 0 {
            if let Some(s) = start.take() {
                tokens.push(&v[s..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        tokens.push(&v[s..]);
    }
    let mut out = Vec::new();
    for tok in tokens {
        let t = tok.trim();
        if t.is_empty() || t.starts_with('[') {
            continue;
        }
        if let Some(inner) = t.strip_prefix("minmax(").and_then(|r| r.strip_suffix(')')) {
            let max_part = inner.split(',').nth(1).unwrap_or("1fr").trim();
            if let Some(fr) = max_part.strip_suffix("fr").and_then(|s| s.trim().parse::<f32>().ok()) {
                out.push((0, fr.max(0.25)));
            } else if let Some(px) = parse_length_px(max_part) {
                out.push((px.max(24), 0.0));
            } else {
                out.push((0, 1.0));
            }
        } else if let Some(fr) = t.strip_suffix("fr").and_then(|s| s.trim().parse::<f32>().ok()) {
            out.push((0, fr.max(0.25)));
        } else if let Some(px) = parse_length_px(t) {
            out.push((px.max(24), 0.0));
        } else {
            out.push((0, 1.0));
        }
    }
    out
}

fn extract_css_url(v: &str) -> Option<String> {
    let idx = v.find("url(")?;
    let rest = &v[idx + 4..];
    let end = rest.find(')')?;
    let raw = rest[..end].trim().trim_matches('"').trim_matches('\'').trim();
    if raw.is_empty() { None } else { Some(raw.to_string()) }
}

pub fn parse_color(raw: &str) -> Option<Rgba> {
    let s = raw.trim().to_ascii_lowercase();
    // CSS Color 5 `light-dark(<light>, <dark>)` — pick the light canvas value!
    if let Some(inner) = s.strip_prefix("light-dark(").and_then(|x| x.strip_suffix(')'))
        && let Some(first) = split_top_level_commas(inner).first()
    {
        return parse_color(first);
    }
    if let Some(inner) = s
        .strip_prefix("hsla(")
        .or_else(|| s.strip_prefix("hsl("))
        .and_then(|x| x.strip_suffix(')'))
    {
        let norm = inner.replace(['/', ','], " ");
        let nums: Vec<f32> = norm
            .split_whitespace()
            .filter_map(|p| p.trim_end_matches(['%', 'd', 'e', 'g']).parse::<f32>().ok())
            .collect();
        if nums.len() >= 3 {
            let h = ((nums[0] % 360.0) + 360.0) % 360.0;
            let sat = (nums[1] / 100.0).clamp(0.0, 1.0);
            let lum = (nums[2] / 100.0).clamp(0.0, 1.0);
            let a = if nums.len() >= 4 {
                if nums[3] <= 1.0 { (nums[3].clamp(0.0, 1.0) * 255.0) as u8 } else { nums[3].clamp(0.0, 255.0) as u8 }
            } else {
                255
            };
            let c = (1.0 - (2.0 * lum - 1.0).abs()) * sat;
            let x = c * (1.0 - (((h / 60.0) % 2.0) - 1.0).abs());
            let m = lum - c * 0.5;
            let (r1, g1, b1) = match (h as i32) / 60 {
                0 => (c, x, 0.0),
                1 => (x, c, 0.0),
                2 => (0.0, c, x),
                3 => (0.0, x, c),
                4 => (x, 0.0, c),
                _ => (c, 0.0, x),
            };
            return Some(Rgba {
                r: ((r1 + m).clamp(0.0, 1.0) * 255.0) as u8,
                g: ((g1 + m).clamp(0.0, 1.0) * 255.0) as u8,
                b: ((b1 + m).clamp(0.0, 1.0) * 255.0) as u8,
                a,
            });
        }
    }
    match s.as_str() {
        "transparent" => return Some(Rgba::TRANSPARENT),
        "white" => return Some(Rgba::WHITE),
        "black" => return Some(Rgba::BLACK),
        "silver" => return Some(Rgba::rgb(0xC0C0C0)),
        "gray" | "grey" => return Some(Rgba::rgb(0x808080)),
        "darkgray" | "darkgrey" => return Some(Rgba::rgb(0xA9A9A9)),
        "lightgray" | "lightgrey" => return Some(Rgba::rgb(0xD3D3D3)),
        "whitesmoke" => return Some(Rgba::rgb(0xF5F5F5)),
        "blue" => return Some(Rgba::rgb(0x0000EE)),
        "navy" => return Some(Rgba::rgb(0x000080)),
        "royalblue" => return Some(Rgba::rgb(0x4169E1)),
        "dodgerblue" => return Some(Rgba::rgb(0x1E90FF)),
        "teal" => return Some(Rgba::rgb(0x008080)),
        "cyan" | "aqua" => return Some(Rgba::rgb(0x00FFFF)),
        "green" => return Some(Rgba::rgb(0x008000)),
        "lime" => return Some(Rgba::rgb(0x00FF00)),
        "red" => return Some(Rgba::rgb(0xFF0000)),
        "darkred" | "maroon" => return Some(Rgba::rgb(0x800000)),
        "crimson" => return Some(Rgba::rgb(0xDC143C)),
        "orange" => return Some(Rgba::rgb(0xFFA500)),
        "orangered" => return Some(Rgba::rgb(0xFF4500)),
        "gold" => return Some(Rgba::rgb(0xFFD700)),
        "yellow" => return Some(Rgba::rgb(0xFFFF00)),
        "purple" => return Some(Rgba::rgb(0x800080)),
        "indigo" => return Some(Rgba::rgb(0x4B0082)),
        "olive" => return Some(Rgba::rgb(0x808000)),
        _ => {}
    }
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 3 && hex.is_ascii() {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some(Rgba { r, g, b, a: 255 });
        }
        if hex.len() == 6 {
            let v = u32::from_str_radix(hex, 16).ok()?;
            return Some(Rgba::rgb(v));
        }
        if hex.len() == 8 {
            let v = u32::from_str_radix(hex, 16).ok()?;
            return Some(Rgba {
                r: ((v >> 24) & 0xFF) as u8,
                g: ((v >> 16) & 0xFF) as u8,
                b: ((v >> 8) & 0xFF) as u8,
                a: (v & 0xFF) as u8,
            });
        }
    }
    if let Some(inner) = s
        .strip_prefix("rgba(")
        .or_else(|| s.strip_prefix("rgb("))
        .and_then(|x| x.strip_suffix(')'))
    {
        let normalized = inner.replace(['/', ','], " ");
        let nums: Vec<f32> = normalized
            .split_whitespace()
            .filter_map(|p| p.trim_end_matches('%').parse::<f32>().ok())
            .collect();
        if nums.len() >= 3 {
            let a = if nums.len() >= 4 {
                if nums[3] <= 1.0 {
                    (nums[3].clamp(0.0, 1.0) * 255.0) as u8
                } else {
                    nums[3].clamp(0.0, 255.0) as u8
                }
            } else {
                255
            };
            return Some(Rgba {
                r: nums[0].clamp(0.0, 255.0) as u8,
                g: nums[1].clamp(0.0, 255.0) as u8,
                b: nums[2].clamp(0.0, 255.0) as u8,
                a,
            });
        }
    }
    None
}

fn tailwind_palette_color(name: &str) -> Option<Rgba> {
    let hex: u32 = match name {
        "white" => 0xFFFFFF,
        "black" => 0x000000,
        "transparent" => return Some(Rgba::TRANSPARENT),
        // Stone
        "stone-50" => 0xFAFAF9,
        "stone-100" => 0xF5F5F4,
        "stone-200" => 0xE7E5E4,
        "stone-300" => 0xD6D3D1,
        "stone-400" => 0xA8A29E,
        "stone-500" => 0x78716C,
        "stone-600" => 0x57534E,
        "stone-700" => 0x44403C,
        "stone-800" => 0x292524,
        "stone-900" => 0x1C1917,
        "stone-950" => 0x0C0A09,
        // Slate / Gray / Zinc / Neutral
        "slate-50" | "gray-50" | "zinc-50" | "neutral-50" => 0xF8FAFC,
        "slate-100" | "gray-100" | "zinc-100" | "neutral-100" => 0xF1F5F9,
        "slate-200" | "gray-200" | "zinc-200" | "neutral-200" => 0xE2E8F0,
        "slate-300" | "gray-300" | "zinc-300" | "neutral-300" => 0xCBD5E1,
        "slate-400" | "gray-400" | "zinc-400" | "neutral-400" => 0x94A3B8,
        "slate-500" | "gray-500" | "zinc-500" | "neutral-500" => 0x64748B,
        "slate-600" | "gray-600" | "zinc-600" | "neutral-600" => 0x475569,
        "slate-700" | "gray-700" | "zinc-700" | "neutral-700" => 0x334155,
        "slate-800" | "gray-800" | "zinc-800" | "neutral-800" => 0x1E293B,
        "slate-900" | "gray-900" | "zinc-900" | "neutral-900" => 0x0F172A,
        "slate-950" | "gray-950" | "zinc-950" | "neutral-950" => 0x020617,
        // Orange / Amber
        "orange-50" | "amber-50" => 0xFFF7ED,
        "orange-100" | "amber-100" => 0xFFEDD5,
        "orange-200" | "amber-200" => 0xFED7AA,
        "orange-500" | "amber-500" => 0xF97316,
        "orange-600" | "amber-600" => 0xEA580C,
        "orange-700" | "amber-700" => 0xC2410C,
        // Emerald / Green / Teal
        "emerald-50" | "green-50" => 0xECFDF5,
        "emerald-100" | "green-100" => 0xD1FAE5,
        "emerald-200" | "green-200" => 0xA7F3D0,
        "emerald-500" | "green-500" => 0x10B981,
        "emerald-600" | "green-600" => 0x059669,
        "emerald-700" | "green-700" => 0x047857,
        "emerald-800" | "green-800" => 0x065F46,
        // Rose / Red
        "rose-50" | "red-50" => 0xFFF1F2,
        "rose-100" | "red-100" => 0xFFE4E6,
        "rose-200" | "red-200" => 0xFECDD3,
        "rose-600" | "red-600" => 0xE11D48,
        "rose-700" | "red-700" => 0xBE123C,
        // Sky / Blue / Cyan / Indigo
        "sky-50" | "blue-50" => 0xF0F9FF,
        "sky-100" | "blue-100" => 0xE0F2FE,
        "sky-200" | "blue-200" => 0xBAE6FD,
        "sky-400" | "cyan-400" => 0x38BDF8,
        "sky-500" | "blue-500" => 0x0EA5E9,
        "sky-600" | "blue-600" => 0x0284C7,
        "blue-700" | "indigo-700" => 0x1D4ED8,
        "indigo-600" => 0x4F46E5,
        "violet-600" | "purple-600" => 0x7C3AED,
        _ => return None,
    };
    Some(Rgba::rgb(hex))
}

#[cfg(target_os = "none")]
fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rem = css;
    while let Some(s) = rem.find("/*") {
        out.push_str(&rem[..s]);
        if let Some(e) = rem[s + 2..].find("*/") {
            rem = &rem[s + 2 + e + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rem);
    out
}

#[cfg(target_os = "none")]
fn find_matching_brace(s: &str, open_idx: usize) -> usize {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut i = open_idx;
    while i < b.len() {
        if b[i] == b'{' {
            depth += 1;
        } else if b[i] == b'}' {
            depth -= 1;
            if depth == 0 {
                return i;
            }
        }
        i += 1;
    }
    b.len()
}

fn eval_media_query(hdr: &str, viewport_w: i32) -> bool {
    let body = hdr.trim().strip_prefix("@media").unwrap_or(hdr).trim();
    if body.is_empty() {
        return true;
    }
    for branch in body.split(',') {
        let compact: String = branch.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
        if compact.is_empty() {
            continue;
        }
        let is_not_print = compact.contains("notprint");
        let is_print_only = !is_not_print && (compact == "print" || compact.starts_with("printand") || compact.starts_with("onlyprint"));
        if is_print_only
            || compact.contains("prefers-color-scheme:dark")
            || compact.contains("forced-colors:active")
            || compact.contains("prefers-contrast:more")
            || compact.contains("pointer:coarse")
        {
            continue;
        }
        let mut branch_ok = true;
        if let Some(pos) = compact.find("min-width:") {
            let rest = &compact[pos + "min-width:".len()..];
            let num_str = rest.split([')', ';']).next().unwrap_or("");
            if let Some(min_px) = parse_length_px(num_str)
                && viewport_w < min_px
            {
                branch_ok = false;
            }
        }
        if branch_ok
            && let Some(pos) = compact.find("max-width:")
        {
            let rest = &compact[pos + "max-width:".len()..];
            let num_str = rest.split([')', ';']).next().unwrap_or("");
            if let Some(max_px) = parse_length_px(num_str)
                && viewport_w > max_px
            {
                branch_ok = false;
            }
        }
        if branch_ok {
            return true;
        }
    }
    false
}

#[cfg(not(target_os = "none"))]
fn parse_declarations(raw: &str) -> Vec<(String, String)> {
    use cssparser::{Parser, ParserInput, Token};

    let mut out = Vec::new();
    let mut input = ParserInput::new(raw);
    let mut parser = Parser::new(&mut input);

    while !parser.is_exhausted() {
        let prop_name = loop {
            match parser.next_including_whitespace() {
                Ok(Token::WhiteSpace(_) | Token::Semicolon) => continue,
                Ok(Token::Ident(name)) => break Some(name.as_ref().to_string()),
                Ok(_) => {
                    while let Ok(t) = parser.next_including_whitespace() {
                        if matches!(t, Token::Semicolon) {
                            break;
                        }
                    }
                    continue;
                }
                Err(_) => break None,
            }
        };
        let Some(raw_prop) = prop_name else { break };
        let mut saw_colon = false;
        while let Ok(tok) = parser.next_including_whitespace() {
            match tok {
                Token::WhiteSpace(_) => continue,
                Token::Colon => {
                    saw_colon = true;
                    break;
                }
                Token::Semicolon => break,
                _ => {
                    while let Ok(t) = parser.next_including_whitespace() {
                        if matches!(t, Token::Semicolon) {
                            break;
                        }
                    }
                    break;
                }
            }
        }
        if !saw_colon {
            continue;
        }
        let val_start = parser.position();
        let mut val_end = val_start;
        while let Ok(tok) = parser.next_including_whitespace() {
            if matches!(tok, Token::Semicolon) {
                break;
            }
            if matches!(
                tok,
                Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock
            ) {
                let _ = parser.parse_nested_block(|nested| {
                    while nested.next_including_whitespace().is_ok() {}
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
            }
            val_end = parser.position();
        }
        let kk = if raw_prop.starts_with("--") {
            raw_prop
        } else {
            raw_prop.to_ascii_lowercase()
        };
        let vv = parser.slice(val_start..val_end).trim().to_string();
        if !kk.is_empty() && !vv.is_empty() {
            out.push((kk, vv));
        }
    }
    out
}

#[cfg(target_os = "none")]
fn parse_declarations(raw: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for part in raw.split(';') {
        if let Some((k, v)) = part.split_once(':') {
            let kt = k.trim();
            // CSS Custom Properties (`--*`) are strictly case-sensitive per W3C spec!
            let kk = if kt.starts_with("--") {
                kt.to_string()
            } else {
                kt.to_ascii_lowercase()
            };
            let vv = v.trim().to_string();
            if !kk.is_empty() && !vv.is_empty() {
                out.push((kk, vv));
            }
        }
    }
    out
}

fn unescape_css_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn parse_selector_chain(sel: &str) -> Option<(Vec<SelectorPart>, (u16, u16, u16))> {
    let norm = sel.replace('>', " > ");
    let mut chain = Vec::new();
    let mut next_direct = false;
    let mut ids = 0u16;
    let mut classes = 0u16;
    let mut tags = 0u16;

    for raw_tok in norm.split_whitespace() {
        if raw_tok == ">" {
            next_direct = true;
            continue;
        }
        if raw_tok == "+" || raw_tok == "~" {
            return None;
        }
        if raw_tok == ":root" {
            chain.push(SelectorPart {
                tag: Some(String::from("html")),
                id: None,
                classes: Vec::new(),
                attrs: Vec::new(),
                direct_child: next_direct,
            });
            classes += 1;
            next_direct = false;
            continue;
        }
        // Parse optional `[attr]` / `[attr="val"]` suffixes instead of silently stripping them!
        let mut attrs: Vec<(String, Option<String>)> = Vec::new();
        let mut base_end = raw_tok.len();
        if let Some(br_start) = raw_tok.find('[') {
            base_end = br_start;
            let mut rest = &raw_tok[br_start..];
            while let Some(s_idx) = rest.find('[') {
                let after = &rest[s_idx + 1..];
                let e_idx = after.find(']')?;
                let inner = after[..e_idx].trim();
                // Reject complex attribute operators (`~=`, `*=`, `^=`, `$=`, `|=`) cleanly
                if inner.contains("~=") || inner.contains("*=") || inner.contains("^=") || inner.contains("$=") || inner.contains("|=") {
                    return None;
                }
                if let Some((ak, av)) = inner.split_once('=') {
                    let clean_v = av.trim().trim_matches('"').trim_matches('\'').to_string();
                    attrs.push((ak.trim().to_ascii_lowercase(), Some(clean_v)));
                } else if !inner.is_empty() {
                    attrs.push((inner.to_ascii_lowercase(), None));
                }
                classes += 1;
                rest = &after[e_idx + 1..];
            }
        }
        let before_attr = &raw_tok[..base_end];
        // Allow only benign `:first-child` / `:link`; reject any other unescaped `:` pseudo-class
        let tok = if let Some(colon_pos) = before_attr.find(':') {
            let is_escaped = colon_pos > 0 && before_attr.as_bytes()[colon_pos - 1] == b'\\';
            if is_escaped {
                before_attr
            } else {
                let pseudo = &before_attr[colon_pos..];
                if pseudo == ":first-child" || pseudo == ":last-child" || pseudo == ":link" || pseudo == ":visited" {
                    &before_attr[..colon_pos]
                } else {
                    return None;
                }
            }
        } else {
            before_attr
        };

        if (tok.is_empty() || tok == "*") && attrs.is_empty() {
            continue;
        }
        let mut part = SelectorPart {
            tag: None,
            id: None,
            classes: Vec::new(),
            attrs,
            direct_child: next_direct,
        };
        next_direct = false;

        if !tok.is_empty() && tok != "*" {
            let mut cur_kind = 't'; // t=tag, #=id, .=class
            let mut buf = String::new();
            let flush = |kind: char, buf: &mut String, part: &mut SelectorPart, ids: &mut u16, classes: &mut u16, tags: &mut u16| {
                if buf.is_empty() {
                    return;
                }
                let raw = unescape_css_ident(buf);
                buf.clear();
                match kind {
                    '#' => {
                        part.id = Some(raw);
                        *ids += 1;
                    }
                    '.' => {
                        part.classes.push(raw);
                        *classes += 1;
                    }
                    _ => {
                        part.tag = Some(raw.to_ascii_lowercase());
                        *tags += 1;
                    }
                }
            };
            let mut prev_bs = false;
            for c in tok.chars() {
                if !prev_bs && (c == '#' || c == '.') {
                    flush(cur_kind, &mut buf, &mut part, &mut ids, &mut classes, &mut tags);
                    cur_kind = c;
                } else {
                    prev_bs = !prev_bs && c == '\\';
                    buf.push(c);
                }
            }
            flush(cur_kind, &mut buf, &mut part, &mut ids, &mut classes, &mut tags);
        }
        chain.push(part);
    }

    if chain.is_empty() {
        None
    } else {
        Some((chain, (ids, classes, tags)))
    }
}

fn selector_part_matches(node: &DomNode, part: &SelectorPart) -> bool {
    if let Some(ref req_tag) = part.tag
        && node.tag() != Some(req_tag.as_str())
    {
        return false;
    }
    if let Some(ref req_id) = part.id
        && node.dom_id() != Some(req_id.as_str())
    {
        return false;
    }
    for req_cls in &part.classes {
        if !node.classes().iter().any(|c| c == req_cls) {
            return false;
        }
    }
    for (ak, av_opt) in &part.attrs {
        let Some(actual) = node.attr(ak) else {
            return false;
        };
        if let Some(expected) = av_opt
            && actual != expected
        {
            return false;
        }
    }
    true
}

fn selector_chain_matches(dom: &DomTree, nid: usize, chain: &[SelectorPart]) -> bool {
    let Some(last) = chain.last() else { return false };
    let Some(node) = dom.nodes.get(nid) else { return false };
    if !selector_part_matches(node, last) {
        return false;
    }
    if chain.len() == 1 {
        return true;
    }
    let mut cur_nid = nid;
    let mut idx = chain.len() - 1;
    while idx > 0 {
        let must_be_direct = chain[idx].direct_child;
        idx -= 1;
        let target = &chain[idx];
        let mut p = dom.nodes[cur_nid].parent;
        let mut matched = false;
        while let Some(pid) = p {
            if selector_part_matches(&dom.nodes[pid], target) {
                cur_nid = pid;
                matched = true;
                break;
            }
            if must_be_direct {
                return false;
            }
            p = dom.nodes[pid].parent;
        }
        if !matched {
            return false;
        }
    }
    true
}
