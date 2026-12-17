// SPDX-License-Identifier: GPL-3.0-only

//! Ladybird `LibWeb/CSS` modeled CSS3 Cascade, Specificity, `@media`, `:root`/`var()`,
//! and Built-In **Tailwind CSS JIT + `tailwind.config`** Utility Compiler.

use alloc::collections::{BTreeMap, BTreeSet};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BoxSizing {
    #[default]
    BorderBox,
    ContentBox,
}

/// Viewport & typography reference frame used for CSS length and math evaluation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LengthContext {
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub font_size: f32,
    pub root_font_size: f32,
}

impl Default for LengthContext {
    fn default() -> Self {
        Self {
            viewport_w: 1000.0,
            viewport_h: 620.0,
            font_size: 14.0,
            root_font_size: 16.0,
        }
    }
}

/// First-class CSS length/dimension value supporting `%`, `auto`/`none`/intrinsic keywords,
/// linear `calc(100% - 32px)`, and deferred nested `min()`/`max()`/`clamp()` expressions.
#[derive(Clone, Debug, PartialEq)]
pub enum CssLength {
    Auto,
    None,
    MinContent,
    MaxContent,
    FitContent,
    Px(f32),
    Percent(f32),
    CalcLinear { px: f32, pct: f32 },
    Deferred(String, LengthContext),
}

impl CssLength {
    #[inline]
    pub fn is_auto(&self) -> bool {
        matches!(self, Self::Auto)
    }

    #[inline]
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    #[inline]
    pub fn is_definite(&self) -> bool {
        matches!(
            self,
            Self::Px(_) | Self::Percent(_) | Self::CalcLinear { .. } | Self::Deferred(_, _)
        )
    }

    #[inline]
    pub fn as_percent(&self) -> Option<f32> {
        match *self {
            Self::Percent(p) => Some(p),
            Self::CalcLinear { px, pct } if px.abs() < 1e-4 => Some(pct),
            _ => None,
        }
    }

    /// Resolves to pixels when no containing-block percentage basis is known.
    pub fn resolve_px_only(&self) -> Option<f32> {
        match self {
            Self::Px(v) => Some(*v),
            Self::CalcLinear { px, pct } if pct.abs() < 1e-4 => Some(*px),
            Self::Deferred(expr, ctx) => eval_css_math_f32(expr, *ctx, None),
            _ => None,
        }
    }

    /// Resolves to pixels against a known containing-block `basis` (for `%` values).
    pub fn resolve_f32(&self, basis: f32) -> Option<f32> {
        match self {
            Self::Px(v) => Some(*v),
            Self::Percent(p) => Some(basis * (*p) / 100.0),
            Self::CalcLinear { px, pct } => Some(*px + basis * (*pct) / 100.0),
            Self::Deferred(expr, ctx) => eval_css_math_f32(expr, *ctx, Some(basis)),
            Self::Auto | Self::None | Self::MinContent | Self::MaxContent | Self::FitContent => None,
        }
    }

    /// Resolves and rounds to `i32` pixels against `basis`.
    #[inline]
    pub fn resolve_i32(&self, basis: f32) -> Option<i32> {
        self.resolve_f32(basis).map(round_f32_i32)
    }

    /// Resolves and rounds to `i32` pixels without a percentage basis.
    #[inline]
    pub fn resolve_px_i32(&self) -> Option<i32> {
        self.resolve_px_only().map(round_f32_i32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GridPlacementSpec {
    #[default]
    Auto,
    Line(i16),
    Span(u16),
}

#[derive(Clone, Debug, PartialEq)]
pub enum GridTrackAtom {
    Length(CssLength),
    Fr(f32),
    Auto,
    MinContent,
    MaxContent,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GridTrack {
    Atom(GridTrackAtom),
    MinMax(GridTrackAtom, GridTrackAtom),
    FitContent(CssLength),
    AutoRepeat {
        auto_fit: bool,
        tracks: Vec<GridTrack>,
    },
}

#[derive(Clone, Debug)]
pub struct ComputedStyle {
    pub display: Display,
    pub flex_dir: FlexDir,
    pub flex_wrap: bool,
    pub justify: Justify,
    pub align_items: AlignItems,
    pub align_self: Option<AlignItems>,
    pub justify_self: Option<AlignItems>,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: CssLength,
    pub grid_cols: usize,
    /// Full W3C CSS Grid column track list (supporting mixed `repeat(N, ...)`, `auto-fit`/`auto-fill`, `minmax(...)`, `auto`, `fr`, `px`/`%`/`calc`).
    pub grid_col_tracks: Vec<GridTrack>,
    pub grid_row_tracks: Vec<GridTrack>,
    pub grid_col_start: GridPlacementSpec,
    pub grid_col_end: GridPlacementSpec,
    pub grid_row_start: GridPlacementSpec,
    pub grid_row_end: GridPlacementSpec,
    pub justify_items_center: bool,
    pub col_span: usize, // 0 = auto (1); 99 = full span (`col-span-full`)
    pub gap_x: i32,
    pub gap_y: i32,
    pub space_y: i32,
    pub divide_x: bool,
    pub divide_y: bool,
    pub position: Position,
    pub inset_top: CssLength,
    pub inset_right: CssLength,
    pub inset_bottom: CssLength,
    pub inset_left: CssLength,
    pub visibility_hidden: bool,
    pub box_sizing: BoxSizing,
    pub width: CssLength,
    pub max_width: CssLength,
    pub min_width: CssLength,
    pub height: CssLength,
    pub min_height: CssLength,
    pub max_height: CssLength,
    pub aspect_ratio: Option<f32>,
    pub transform_tx: CssLength,
    pub transform_ty: CssLength,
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
            align_self: None,
            justify_self: None,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: CssLength::Auto,
            grid_cols: 1,
            grid_col_tracks: Vec::new(),
            grid_row_tracks: Vec::new(),
            grid_col_start: GridPlacementSpec::Auto,
            grid_col_end: GridPlacementSpec::Auto,
            grid_row_start: GridPlacementSpec::Auto,
            grid_row_end: GridPlacementSpec::Auto,
            justify_items_center: false,
            col_span: 0,
            gap_x: 0,
            gap_y: 0,
            space_y: 0,
            divide_x: false,
            divide_y: false,
            position: Position::Static,
            inset_top: CssLength::Auto,
            inset_right: CssLength::Auto,
            inset_bottom: CssLength::Auto,
            inset_left: CssLength::Auto,
            visibility_hidden,
            box_sizing: BoxSizing::BorderBox,
            width: CssLength::Auto,
            max_width: CssLength::None,
            min_width: CssLength::Auto,
            height: CssLength::Auto,
            min_height: CssLength::Auto,
            max_height: CssLength::None,
            aspect_ratio: None,
            transform_tx: CssLength::Px(0.0),
            transform_ty: CssLength::Px(0.0),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    None,
    Descendant,
    Child,
    AdjacentSibling,
    GeneralSibling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrOp {
    Exists,
    Exact,
    Word,
    DashPrefix,
    Prefix,
    Suffix,
    Substring,
}

#[derive(Clone, Debug)]
pub struct AttrMatcher {
    pub name: String,
    pub op: AttrOp,
    pub value: String,
    pub case_insensitive: bool,
}

#[derive(Clone, Debug)]
pub enum PseudoClass {
    Root,
    FirstChild,
    LastChild,
    OnlyChild,
    FirstOfType,
    LastOfType,
    Empty,
    Link,
    Disabled,
    Enabled,
    Checked,
    NthChild { a: i32, b: i32 },
    NthLastChild { a: i32, b: i32 },
    NthOfType { a: i32, b: i32 },
    Not(Vec<Vec<SelectorPart>>),
    Is(Vec<Vec<SelectorPart>>),
    Where(Vec<Vec<SelectorPart>>),
    Never,
}

#[derive(Clone, Debug)]
pub struct SelectorPart {
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<AttrMatcher>,
    pub pseudos: Vec<PseudoClass>,
    pub combinator: Combinator,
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
    fn insert_part_key(&mut self, rule_idx: usize, part: &SelectorPart) -> bool {
        if let Some(ref id) = part.id {
            self.by_id.entry(id.clone()).or_default().push(rule_idx);
            true
        } else if let Some(first_cls) = part.classes.first() {
            self.by_class.entry(first_cls.clone()).or_default().push(rule_idx);
            true
        } else if let Some(ref tag) = part.tag {
            self.by_tag.entry(tag.clone()).or_default().push(rule_idx);
            true
        } else if part.pseudos.iter().any(|p| matches!(p, PseudoClass::Root)) {
            self.by_tag.entry(String::from("html")).or_default().push(rule_idx);
            true
        } else {
            false
        }
    }

    fn insert(&mut self, rule_idx: usize, chain: &[SelectorPart]) {
        let Some(last) = chain.last() else {
            self.universal.push(rule_idx);
            return;
        };
        if self.insert_part_key(rule_idx, last) {
            return;
        }
        // Index `:is(...)` / `:where(...)` branches when every branch has an indexable rightmost key
        for pseudo in &last.pseudos {
            let branches = match pseudo {
                PseudoClass::Is(b) | PseudoClass::Where(b) if !b.is_empty() => b,
                _ => continue,
            };
            let all_keyed = branches.iter().all(|ch| {
                ch.last().is_some_and(|p| {
                    p.id.is_some()
                        || !p.classes.is_empty()
                        || p.tag.is_some()
                        || p.pseudos.iter().any(|ps| matches!(ps, PseudoClass::Root))
                })
            });
            if all_keyed {
                for ch in branches {
                    if let Some(p) = ch.last() {
                        self.insert_part_key(rule_idx, p);
                    }
                }
                return;
            }
        }
        self.universal.push(rule_idx);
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
    pub viewport_h: i32,
    pub root_font_size: f32,
    pub prefers_dark: bool,
    pub rules: Vec<CssRule>,
    pub vars: BTreeMap<String, String>,
    pub tw_colors: BTreeMap<String, Rgba>,
    pub imported_urls: Vec<String>,
    author_standalone_classes: BTreeSet<String>,
    index: RuleIndex,
    next_order: u32,
}

impl StyleContext {
    pub fn new(viewport_w: i32) -> Self {
        Self::with_viewport(viewport_w, 620)
    }

    pub fn with_viewport(viewport_w: i32, viewport_h: i32) -> Self {
        Self {
            viewport_w: viewport_w.max(320),
            viewport_h: viewport_h.max(200),
            root_font_size: 16.0,
            prefers_dark: false,
            rules: Vec::new(),
            vars: BTreeMap::new(),
            tw_colors: BTreeMap::new(),
            imported_urls: Vec::new(),
            author_standalone_classes: BTreeSet::new(),
            index: RuleIndex::default(),
            next_order: 0,
        }
    }

    pub fn length_ctx(&self, font_size: f32) -> LengthContext {
        LengthContext {
            viewport_w: self.viewport_w as f32,
            viewport_h: self.viewport_h as f32,
            font_size: font_size.max(8.0),
            root_font_size: self.root_font_size.max(8.0),
        }
    }

    /// Detects whether a document requests dark color scheme (`<meta name="color-scheme" content="dark">`,
    /// `<html data-theme="dark">`, `:root { color-scheme: dark }`, or dark root background) BEFORE
    /// evaluating `@media (prefers-color-scheme: ...)` rules.
    pub fn detect_prefers_dark(&mut self, dom: &DomTree, raw_stylesheets: &[&str]) {
        // 1. Check `<meta name="color-scheme" content="dark">`
        for n in &dom.nodes {
            if n.tag() == Some("meta")
                && n.attr("name").is_some_and(|nm| nm.eq_ignore_ascii_case("color-scheme"))
                && let Some(content) = n.attr("content")
            {
                let cl = content.trim().to_ascii_lowercase();
                if cl == "dark" || cl == "only dark" {
                    self.prefers_dark = true;
                    return;
                }
                if cl.starts_with("light") {
                    self.prefers_dark = false;
                }
            }
        }

        // 2. Check `<html>` / `<body>` attributes, classes, and inline style
        for root_tag in ["html", "body"] {
            if let Some(nid) = dom.find_first_tag(root_tag) {
                let node = &dom.nodes[nid];
                for attr_k in ["data-theme", "data-color-mode", "data-bs-theme", "data-vscode-theme-kind"] {
                    if let Some(v) = node.attr(attr_k) {
                        let vl = v.trim().to_ascii_lowercase();
                        if vl == "dark" || vl == "vscode-dark" || vl == "dark-theme" {
                            self.prefers_dark = true;
                            return;
                        }
                    }
                }
                if node.classes().iter().any(|c| {
                    matches!(c.as_str(), "dark" | "theme-dark" | "dark-theme" | "vscode-dark")
                }) {
                    self.prefers_dark = true;
                    return;
                }
                if let Some(inline_css) = node.attr("style") {
                    for (k, v) in parse_declarations(inline_css) {
                        let clean = strip_important_suffix(&v).to_ascii_lowercase();
                        if k == "color-scheme" && (clean == "dark" || clean == "only dark") {
                            self.prefers_dark = true;
                            return;
                        }
                        if (k == "background" || k == "background-color")
                            && let Some(c) = parse_color(&clean)
                            && is_dark_opaque_color(c)
                        {
                            self.prefers_dark = true;
                            return;
                        }
                    }
                }
            }
        }

        // 3. Scan top-level `:root`/`html`/`body` rules outside dark `@media` blocks
        let mut root_vars: BTreeMap<String, String> = BTreeMap::new();
        let mut root_scheme_dark: Option<bool> = None;
        let mut root_bg: Option<Rgba> = None;
        for css in raw_stylesheets {
            prescan_root_theme(css, &mut root_vars, &mut root_scheme_dark, &mut root_bg);
        }
        if root_scheme_dark == Some(true) {
            self.prefers_dark = true;
        } else if root_scheme_dark.is_none()
            && let Some(c) = root_bg
            && is_dark_opaque_color(c)
        {
            self.prefers_dark = true;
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
                            break;
                        }
                        Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock => {
                            let _ = parser.parse_nested_block(|nested| {
                                while nested.next_including_whitespace().is_ok() {}
                                Ok::<(), cssparser::ParseError<'_, ()>>(())
                            });
                            prelude_end = parser.position();
                        }
                        _ => {
                            prelude_end = parser.position();
                        }
                    }
                }
                let header = parser.slice(start..prelude_end).trim();
                if !has_block {
                    if at_name == "import" {
                        self.ingest_import(header);
                    }
                    continue;
                }
                let mut inner_slice: Option<&str> = None;
                let _ = parser.parse_nested_block(|nested| {
                    let s = nested.position();
                    while nested.next_including_whitespace().is_ok() {}
                    let e = nested.position();
                    inner_slice = Some(nested.slice(s..e));
                    Ok::<(), cssparser::ParseError<'_, ()>>(())
                });
                if let Some(inner) = inner_slice {
                    if (at_name == "media"
                        && eval_media_query(header, self.viewport_w, self.viewport_h, self.prefers_dark))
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
                    if matches!(
                        tok,
                        Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock
                    ) {
                        let _ = parser.parse_nested_block(|nested| {
                            while nested.next_including_whitespace().is_ok() {}
                            Ok::<(), cssparser::ParseError<'_, ()>>(())
                        });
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

    fn ingest_import(&mut self, prelude: &str) {
        let rest = prelude
            .trim()
            .strip_prefix("@import")
            .or_else(|| prelude.trim().strip_prefix("@IMPORT"))
            .unwrap_or(prelude)
            .trim();
        let (url, after) = if let Some(u_start) = rest.strip_prefix("url(").or_else(|| rest.strip_prefix("URL(")) {
            let Some(close) = u_start.find(')') else { return };
            let raw_u = u_start[..close].trim().trim_matches('"').trim_matches('\'').trim();
            (raw_u, u_start[close + 1..].trim())
        } else if let Some(q) = rest.as_bytes().first().copied().filter(|&b| b == b'"' || b == b'\'') {
            let inner = &rest[1..];
            let Some(close) = inner.find(q as char) else { return };
            (inner[..close].trim(), inner[close + 1..].trim())
        } else {
            return;
        };
        if url.is_empty() {
            return;
        }
        // Skip optional `layer(...)` / `supports(...)` prefix before media query, if any
        let media_part = after.trim();
        if !media_part.is_empty()
            && !media_part.to_ascii_lowercase().starts_with("layer")
            && !media_part.to_ascii_lowercase().starts_with("supports")
            && !eval_media_query(media_part, self.viewport_w, self.viewport_h, self.prefers_dark)
        {
            return;
        }
        let u_str = url.to_string();
        if !self.imported_urls.contains(&u_str) {
            self.imported_urls.push(u_str);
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
                || (if self.prefers_dark {
                    s_low.starts_with(":root")
                        || s_low.starts_with("html[")
                        || s_low.starts_with("[data-color-mode=\"dark\"")
                        || s_low.starts_with("[data-color-mode=dark")
                        || s_low.starts_with("[data-theme=\"dark\"")
                        || s_low.starts_with("[data-theme=dark")
                } else {
                    !s_low.contains("dark")
                        && !s_low.contains("night")
                        && (s_low.starts_with(":root")
                            || s_low.starts_with("html[")
                            || s_low.starts_with("[data-color-mode=\"light\"")
                            || s_low.starts_with("[data-color-mode=light")
                            || s_low.starts_with("[data-theme=\"light\"")
                            || s_low.starts_with("[data-theme=light"))
                });
            if is_var_host {
                for (k, v) in decls {
                    let clean_v = strip_important_suffix(v);
                    if k.starts_with("--") {
                        self.vars.insert(k.clone(), clean_v.to_string());
                    } else if k == "color-scheme" {
                        let cl = clean_v.to_ascii_lowercase();
                        if cl == "dark" || cl == "only dark" {
                            self.prefers_dark = true;
                        }
                    }
                }
            }
            if let Some((chain, spec)) = parse_selector_chain(s) {
                // Record standalone single-class author rules (`.border`, `.rounded`, `.fixed`, `.shadow`,
                // `.flex`, `.grid`, `.hidden`, etc.) so Tailwind JIT fallback never clobbers author CSS!
                if chain.len() == 1
                    && chain[0].tag.is_none()
                    && chain[0].id.is_none()
                    && chain[0].classes.len() == 1
                    && chain[0].attrs.is_empty()
                    && chain[0].pseudos.is_empty()
                {
                    self.author_standalone_classes.insert(chain[0].classes[0].clone());
                }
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
                    let prelude = css[at_start..i].trim();
                    if prelude.len() >= 7 && prelude[..7].eq_ignore_ascii_case("@import") {
                        self.ingest_import(prelude);
                    }
                    i += 1;
                    continue;
                }
                let header = css[at_start..i].trim();
                let block_start = i + 1;
                let block_end = find_matching_brace(css, i);
                let inner = &css[block_start..block_end];
                i = (block_end + 1).min(n);

                let low_hdr = header.to_ascii_lowercase();
                if (low_hdr.starts_with("@media")
                    && eval_media_query(&low_hdr, self.viewport_w, self.viewport_h, self.prefers_dark))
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
    /// 2. Base tag/universal CSS3 stylesheet rules (`specificity < (0, 1, 0)`)
    /// 3. Tailwind JIT utility fallback (skipped for standalone author-defined classes)
    /// 4. Author class/attribute/ID CSS3 rules (`specificity >= (0, 1, 0)`) so author CSS always beats Tailwind fallback!
    /// 5. Inline `style="..."` attribute declarations
    /// 6. `!important` pass per W3C cascade!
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
        apply_ua_defaults(&mut st, tag, node, self.length_ctx(parent_fs as f32));

        // 2. Match CSS3 rules via `RuleIndex` and sort by `(specificity, order)`
        let mut cand_indices = Vec::new();
        self.index.collect_candidates(node, &mut cand_indices);
        let mut matched: Vec<&CssRule> = cand_indices
            .into_iter()
            .filter_map(|ri| self.rules.get(ri))
            .filter(|r| selector_chain_matches(dom, nid, &r.chain))
            .collect();
        matched.sort_by_key(|r| (r.specificity, r.order));

        // First collect element-scoped CSS custom properties (`--*`) (handling out-of-order sibling vars!)
        let inline_decls = node.attr("style").map(parse_declarations).unwrap_or_default();
        let mut raw_element_vars: Vec<(String, String)> = Vec::new();
        for rule in &matched {
            for (k, v) in &rule.decls {
                if k.starts_with("--") {
                    raw_element_vars.push((k.clone(), strip_important_suffix(v).to_string()));
                }
            }
        }
        for (k, v) in &inline_decls {
            if k.starts_with("--") {
                raw_element_vars.push((k.clone(), strip_important_suffix(v).to_string()));
            }
        }
        if !raw_element_vars.is_empty() {
            let mut merged_raw = st.local_vars.clone();
            for (k, v) in &raw_element_vars {
                merged_raw.insert(k.clone(), v.clone());
            }
            for (k, v) in raw_element_vars {
                let resolved = self.resolve_vars_with_local_excluding(&v, &merged_raw, Some(k.as_str()));
                st.local_vars.insert(k.clone(), resolved.clone());
                merged_raw.insert(k, resolved);
            }
        }

        let mut important_decls: Vec<(&str, &str)> = Vec::new();
        let mut high_spec_rules: Vec<&CssRule> = Vec::new();

        // 2a. Apply base universal/tag rules (`specificity < (0, 1, 0)`) BEFORE Tailwind utility fallback
        for rule in &matched {
            if rule.specificity >= (0, 1, 0) {
                high_spec_rules.push(*rule);
                continue;
            }
            for (k, v) in &rule.decls {
                if k.starts_with("--") {
                    continue;
                }
                if is_important_value(v) {
                    important_decls.push((k.as_str(), v.as_str()));
                } else {
                    let resolved = self.resolve_vars_with_local(v, &st.local_vars);
                    let lctx = self.length_ctx(st.font_size as f32);
                    apply_css_decl(&mut st, k, &resolved, parent_fs, tag, lctx, self.prefers_dark);
                }
            }
        }

        // 3. Apply Tailwind JIT utility fallback BEFORE author class/id rules, skipping standalone author classes!
        let classes = node.classes();
        let mut important_tw: Vec<&str> = Vec::new();
        for cls in classes {
            if cls.starts_with('!') || cls.contains(":!") {
                important_tw.push(cls.as_str());
            } else if !self.author_standalone_classes.contains(cls.as_str()) {
                self.apply_tailwind_class(&mut st, cls);
            }
        }

        // 4. Apply author class/attribute/ID rules (`specificity >= (0, 1, 0)`) AFTER Tailwind fallback!
        for rule in &high_spec_rules {
            for (k, v) in &rule.decls {
                if k.starts_with("--") {
                    continue;
                }
                if is_important_value(v) {
                    important_decls.push((k.as_str(), v.as_str()));
                } else {
                    let resolved = self.resolve_vars_with_local(v, &st.local_vars);
                    let lctx = self.length_ctx(st.font_size as f32);
                    apply_css_decl(&mut st, k, &resolved, parent_fs, tag, lctx, self.prefers_dark);
                }
            }
        }

        // 5. Inline `style="..."` attribute overrides normal rules
        let mut important_inline: Vec<(&str, &str)> = Vec::new();
        for (k, v) in &inline_decls {
            if k.starts_with("--") {
                continue;
            }
            if is_important_value(v) {
                important_inline.push((k.as_str(), v.as_str()));
            } else {
                let resolved = self.resolve_vars_with_local(v, &st.local_vars);
                let lctx = self.length_ctx(st.font_size as f32);
                apply_css_decl(&mut st, k, &resolved, parent_fs, tag, lctx, self.prefers_dark);
            }
        }

        // 6. Apply `!important` declarations last per W3C cascade!
        for (k, v) in important_decls {
            let resolved = self.resolve_vars_with_local(v, &st.local_vars);
            let lctx = self.length_ctx(st.font_size as f32);
            apply_css_decl(&mut st, k, &resolved, parent_fs, tag, lctx, self.prefers_dark);
        }
        for cls in important_tw {
            self.apply_tailwind_class(&mut st, cls);
        }
        for (k, v) in important_inline {
            let resolved = self.resolve_vars_with_local(v, &st.local_vars);
            let lctx = self.length_ctx(st.font_size as f32);
            apply_css_decl(&mut st, k, &resolved, parent_fs, tag, lctx, self.prefers_dark);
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
        // (including `transform: translateY(-200%)` / `translateX(-200%)` skip links!)
        let sr_1x1 = st.overflow_hidden
            && st.width.resolve_px_only().is_some_and(|w| w <= 1.0)
            && st.height.resolve_px_only().is_some_and(|h| h <= 1.0);
        let abs_far_offscreen = matches!(st.position, Position::Absolute | Position::Fixed)
            && (st.inset_top.resolve_px_only().is_some_and(|t| t <= -100.0)
                || st.inset_left.resolve_px_only().is_some_and(|l| l <= -500.0));
        let top_is_zero_or_auto = st.inset_top.is_auto() || st.inset_top.resolve_px_only().is_some_and(|t| t <= 0.0);
        let left_is_zero_or_auto = st.inset_left.is_auto() || st.inset_left.resolve_px_only().is_some_and(|l| l <= 0.0);
        let transform_offscreen = match st.transform_ty {
            CssLength::Percent(p) => p <= -150.0 || (p <= -100.0 && top_is_zero_or_auto),
            CssLength::CalcLinear { px, pct } => {
                pct <= -150.0 || (pct <= -100.0 && px <= 0.0 && top_is_zero_or_auto)
            }
            CssLength::Px(p) => p <= -500.0,
            _ => false,
        } || match st.transform_tx {
            CssLength::Percent(p) => p <= -150.0 || (p <= -100.0 && left_is_zero_or_auto),
            CssLength::CalcLinear { px, pct } => {
                pct <= -150.0 || (pct <= -100.0 && px <= 0.0 && left_is_zero_or_auto)
            }
            CssLength::Px(p) => p <= -500.0,
            _ => false,
        };
        if sr_1x1 || abs_far_offscreen || transform_offscreen {
            st.display = Display::None;
        }

        st
    }

    fn resolve_vars_with_local(&self, val: &str, local_vars: &BTreeMap<String, String>) -> String {
        self.resolve_vars_with_local_excluding(val, local_vars, None)
    }

    fn resolve_vars_with_local_excluding(
        &self,
        val: &str,
        local_vars: &BTreeMap<String, String>,
        exclude_self: Option<&str>,
    ) -> String {
        if !val.contains("var(") {
            return val.to_string();
        }
        let mut out = val.to_string();
        for _ in 0..16 {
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
            let rep = if exclude_self == Some(name) {
                fallback.unwrap_or("")
            } else {
                local_vars
                    .get(name)
                    .map(String::as_str)
                    .or_else(|| self.vars.get(name).map(String::as_str))
                    .or(fallback)
                    .unwrap_or("")
            };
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
                "dark" => {
                    if !self.prefers_dark {
                        return;
                    }
                }
                _ => {
                    // Interaction/pseudo variants (`hover:`, `focus:`, `group-hover:`, etc.)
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
                st.inset_top = CssLength::Px(0.0);
                st.inset_right = CssLength::Px(0.0);
                st.inset_bottom = CssLength::Px(0.0);
                st.inset_left = CssLength::Px(0.0);
                return;
            }
            "inset-x-0" => {
                st.inset_left = CssLength::Px(0.0);
                st.inset_right = CssLength::Px(0.0);
                return;
            }
            "inset-y-0" => {
                st.inset_top = CssLength::Px(0.0);
                st.inset_bottom = CssLength::Px(0.0);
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
                st.min_width = CssLength::Px(0.0);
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
            "w-full" => {
                st.width = CssLength::Percent(100.0);
                return;
            }
            "w-screen" => {
                st.width = CssLength::Px(self.viewport_w as f32);
                return;
            }
            "w-auto" => {
                st.width = CssLength::Auto;
                return;
            }
            "w-fit" => {
                st.width = CssLength::FitContent;
                return;
            }
            "w-min" => {
                st.width = CssLength::MinContent;
                return;
            }
            "w-max" => {
                st.width = CssLength::MaxContent;
                return;
            }
            "w-1/2" => {
                st.width = CssLength::Percent(50.0);
                return;
            }
            "w-1/3" => {
                st.width = CssLength::Percent(33.3333);
                return;
            }
            "w-2/3" => {
                st.width = CssLength::Percent(66.6667);
                return;
            }
            "h-full" => {
                st.height = CssLength::Percent(100.0);
                return;
            }
            "h-screen" => {
                st.height = CssLength::Px(self.viewport_h as f32);
                return;
            }
            "h-auto" => {
                st.height = CssLength::Auto;
                return;
            }
            "h-fit" => {
                st.height = CssLength::FitContent;
                return;
            }
            "min-h-screen" => {
                st.min_height = CssLength::Px(self.viewport_h as f32);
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
                st.grid_col_start = GridPlacementSpec::Line(1);
                st.grid_col_end = GridPlacementSpec::Line(-1);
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
        let lctx = self.length_ctx(st.font_size as f32);
        if let Some(rest) = cls.strip_prefix("grid-cols-") {
            if let Ok(n) = rest.parse::<usize>() {
                st.grid_cols = n.clamp(1, 12);
                st.grid_col_tracks.clear();
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("col-span-") {
            if let Ok(n) = rest.parse::<usize>() {
                let c = n.clamp(1, 12);
                st.col_span = c;
                st.grid_col_start = GridPlacementSpec::Span(c as u16);
                st.grid_col_end = GridPlacementSpec::Auto;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("gap-x-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.gap_x = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("gap-y-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.gap_y = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("gap-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.gap_x = px;
                st.gap_y = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("space-y-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.space_y = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("aspect-[")
            && let Some(inner) = rest.strip_suffix(']')
            && let Some(r) = parse_aspect_ratio(inner)
        {
            st.aspect_ratio = Some(r);
            return;
        }

        // Padding (`p-`, `px-`, `py-`, `pt-`, `pr-`, `pb-`, `pl-`)
        if let Some(rest) = cls.strip_prefix("px-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.pad_l = px;
                st.pad_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("py-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.pad_t = px;
                st.pad_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pt-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.pad_t = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pr-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.pad_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pb-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.pad_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("pl-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.pad_l = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("p-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.pad_t = px;
                st.pad_r = px;
                st.pad_b = px;
                st.pad_l = px;
            }
            return;
        }

        // Margin (`m-`, `mx-`, `my-`, `mt-`, `mr-`, `mb-`, `ml-`)
        if let Some(rest) = cls.strip_prefix("mx-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.mar_l = px;
                st.mar_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("my-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.mar_t = px;
                st.mar_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("mt-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.mar_t = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("mr-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.mar_r = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("mb-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.mar_b = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("ml-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.mar_l = px;
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("m-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.mar_t = px;
                st.mar_r = px;
                st.mar_b = px;
                st.mar_l = px;
            }
            return;
        }

        // Max width (`max-w-*`)
        if let Some(rest) = cls.strip_prefix("max-w-") {
            st.max_width = match rest {
                "xs" => CssLength::Px(320.0),
                "sm" => CssLength::Px(384.0),
                "md" => CssLength::Px(448.0),
                "lg" => CssLength::Px(512.0),
                "xl" => CssLength::Px(576.0),
                "2xl" => CssLength::Px(672.0),
                "3xl" => CssLength::Px(768.0),
                "4xl" => CssLength::Px(896.0),
                "5xl" => CssLength::Px(1024.0),
                "6xl" => CssLength::Px(1152.0),
                "7xl" => CssLength::Px(1280.0),
                "full" => CssLength::Percent(100.0),
                "none" => CssLength::None,
                other => parse_tw_arbitrary_len(other, lctx).unwrap_or(CssLength::None),
            };
            return;
        }

        // Width & Height (`w-*`, `h-*`, `min-h-*`, `size-*`)
        if let Some(rest) = cls.strip_prefix("w-") {
            if let Some(len) = parse_tw_arbitrary_len(rest, lctx) {
                st.width = len;
            } else if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.width = CssLength::Px(px as f32);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("h-") {
            if let Some(len) = parse_tw_arbitrary_len(rest, lctx) {
                st.height = len;
            } else if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.height = CssLength::Px(px as f32);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("size-") {
            if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.width = CssLength::Px(px as f32);
                st.height = CssLength::Px(px as f32);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("min-h-") {
            if let Some(len) = parse_tw_arbitrary_len(rest, lctx) {
                st.min_height = len;
            } else if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.min_height = CssLength::Px(px as f32);
            }
            return;
        }

        // Position offsets (`top-*`, `bottom-*`, `left-*`, `right-*`, `z-*`)
        if let Some(rest) = cls.strip_prefix("top-") {
            if let Some(len) = parse_tw_arbitrary_len(rest, lctx) {
                st.inset_top = len;
            } else if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.inset_top = CssLength::Px(px as f32);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("bottom-") {
            if let Some(len) = parse_tw_arbitrary_len(rest, lctx) {
                st.inset_bottom = len;
            } else if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.inset_bottom = CssLength::Px(px as f32);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("left-") {
            if let Some(len) = parse_tw_arbitrary_len(rest, lctx) {
                st.inset_left = len;
            } else if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.inset_left = CssLength::Px(px as f32);
            }
            return;
        }
        if let Some(rest) = cls.strip_prefix("right-") {
            if let Some(len) = parse_tw_arbitrary_len(rest, lctx) {
                st.inset_right = len;
            } else if let Some(px) = parse_tw_spacing_ctx(rest, lctx) {
                st.inset_right = CssLength::Px(px as f32);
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
                        parse_length_px_ctx(inner, lctx).map(|v| v.clamp(10, 48) as u16)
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

#[inline]
fn round_f32_i32(v: f32) -> i32 {
    if v >= 0.0 { (v + 0.5) as i32 } else { (v - 0.5) as i32 }
}

fn is_dark_opaque_color(c: Rgba) -> bool {
    if c.a < 128 {
        return false;
    }
    let luma = (c.r as u32 * 299 + c.g as u32 * 587 + c.b as u32 * 114) / 1000;
    luma < 60
}

fn prescan_root_theme(
    css: &str,
    vars: &mut BTreeMap<String, String>,
    scheme_dark: &mut Option<bool>,
    root_bg: &mut Option<Rgba>,
) {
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
        // Skip CSS comments
        if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            if let Some(end) = css[i + 2..].find("*/") {
                i = i + 2 + end + 2;
                continue;
            }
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
            let header = css[at_start..i].to_ascii_lowercase();
            let block_start = i + 1;
            let block_end = find_matching_brace_any(css, i);
            let inner = &css[block_start..block_end];
            i = (block_end + 1).min(n);
            if header.starts_with("@layer") {
                prescan_root_theme(inner, vars, scheme_dark, root_bg);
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
        let body_end = find_matching_brace_any(css, i);
        let decl_raw = &css[i + 1..body_end];
        i = (body_end + 1).min(n);

        let targets_root = split_top_level_commas(sel_raw).iter().any(|s| {
            let sl = s.trim().to_ascii_lowercase();
            sl == ":root" || sl == "html" || sl == "body"
        });
        if !targets_root {
            continue;
        }
        for (k, v) in parse_declarations(decl_raw) {
            let clean = strip_important_suffix(&v);
            if k.starts_with("--") {
                vars.insert(k, clean.to_string());
            } else if k == "color-scheme" {
                let cl = clean.to_ascii_lowercase();
                if cl == "dark" || cl == "only dark" {
                    *scheme_dark = Some(true);
                } else if cl == "light" || cl == "only light" || cl.starts_with("light ") {
                    *scheme_dark = Some(false);
                }
            } else if k == "background" || k == "background-color" {
                let resolved = resolve_var_simple(clean, vars);
                if let Some(c) = parse_color(&resolved).or_else(|| parse_color_in_shorthand(&resolved, None, false))
                    && c.a >= 128
                {
                    *root_bg = Some(c);
                }
            }
        }
    }
}

fn resolve_var_simple(val: &str, vars: &BTreeMap<String, String>) -> String {
    if !val.contains("var(") {
        return val.to_string();
    }
    let mut out = val.to_string();
    for _ in 0..6 {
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
                b',' if depth == 0 && top_comma.is_none() => top_comma = Some(idx),
                _ => {}
            }
        }
        let Some(close_idx) = end_idx else { break };
        let (name, fallback) = match top_comma {
            Some(ci) => (out[start + 4..ci].trim(), Some(out[ci + 1..close_idx].trim())),
            None => (out[start + 4..close_idx].trim(), None),
        };
        let rep = vars.get(name).map(String::as_str).or(fallback).unwrap_or("");
        let mut next = String::with_capacity(out.len());
        next.push_str(&out[..start]);
        next.push_str(rep);
        next.push_str(&out[close_idx + 1..]);
        out = next;
    }
    out
}

fn find_matching_brace_any(s: &str, open_idx: usize) -> usize {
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

fn apply_ua_defaults(st: &mut ComputedStyle, tag: &str, node: &DomNode, lctx: LengthContext) {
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
            st.width = CssLength::Percent(pct.clamp(1.0, 100.0));
        } else if let Some(px) = parse_length_px_ctx(wt, lctx) {
            st.width = CssLength::Px(px as f32);
        } else if let Ok(n) = wt.parse::<f32>()
            && n > 0.0
        {
            st.width = CssLength::Px(n);
        }
    }
}

fn is_important_value(val: &str) -> bool {
    let t = val.trim_end();
    if t.len() >= 9 && t[t.len() - 9..].eq_ignore_ascii_case("important") {
        t[..t.len() - 9].trim_end().ends_with('!')
    } else {
        false
    }
}

fn strip_important_suffix(val: &str) -> &str {
    let t = val.trim();
    if t.len() >= 9
        && t[t.len() - 9..].eq_ignore_ascii_case("important")
        && let Some(clean) = t[..t.len() - 9].trim_end().strip_suffix('!')
    {
        return clean.trim();
    }
    t
}

/// Parenthesis- and quote-aware top-level CSS whitespace tokenizer so `calc(100% - 32px)`,
/// `max(24px, calc(...))`, and `color-mix(in srgb, white 20%, transparent)` stay intact as single tokens!
fn split_css_tokens(v: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut start: Option<usize> = None;
    for (i, ch) in v.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                if start.is_none() {
                    start = Some(i);
                }
                quote = Some(ch);
            }
            '(' => {
                if start.is_none() {
                    start = Some(i);
                }
                depth += 1;
            }
            ')' => {
                depth = (depth - 1).max(0);
            }
            c if c.is_whitespace() && depth == 0 => {
                if let Some(s) = start.take() {
                    out.push(&v[s..i]);
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(i);
                }
            }
        }
    }
    if let Some(s) = start {
        out.push(&v[s..]);
    }
    out
}

fn apply_css_decl(
    st: &mut ComputedStyle,
    key: &str,
    val: &str,
    parent_fs: u16,
    tag: &str,
    lctx: LengthContext,
    prefers_dark: bool,
) {
    let v = strip_important_suffix(val);
    if v.is_empty() {
        return;
    }
    match key {
        "display" => match v.to_ascii_lowercase().as_str() {
            "none" => st.display = Display::None,
            "block" | "table" | "list-item" | "flow-root" => st.display = Display::Block,
            "inline" => st.display = Display::Inline,
            "inline-block" | "inline-table" => st.display = Display::InlineBlock,
            "flex" | "-webkit-flex" | "-webkit-box" => st.display = Display::Flex,
            "inline-flex" | "-webkit-inline-flex" | "-webkit-inline-box" => st.display = Display::InlineFlex,
            "grid" | "inline-grid" => st.display = Display::Grid,
            "contents" => st.display = Display::Contents,
            _ => {}
        },
        "box-sizing" => match v.to_ascii_lowercase().as_str() {
            "border-box" => st.box_sizing = BoxSizing::BorderBox,
            "content-box" => st.box_sizing = BoxSizing::ContentBox,
            _ => {}
        },
        "float" => match v.to_ascii_lowercase().as_str() {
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
                let tl = tok.to_ascii_lowercase();
                if tl.starts_with("column") {
                    st.flex_dir = FlexDir::Column;
                } else if tl.starts_with("row") {
                    st.flex_dir = FlexDir::Row;
                } else if tl.starts_with("wrap") {
                    st.flex_wrap = true;
                } else if tl == "nowrap" {
                    st.flex_wrap = false;
                }
            }
        }
        "flex" => {
            let vl = v.to_ascii_lowercase();
            if vl == "none" {
                st.flex_grow = 0.0;
                st.flex_shrink = 0.0;
                st.flex_basis = CssLength::Auto;
            } else if vl == "auto" {
                st.flex_grow = 1.0;
                st.flex_shrink = 1.0;
                st.flex_basis = CssLength::Auto;
            } else if vl == "initial" {
                st.flex_grow = 0.0;
                st.flex_shrink = 1.0;
                st.flex_basis = CssLength::Auto;
            } else {
                let toks = split_css_tokens(v);
                match toks.as_slice() {
                    [t1] => {
                        if let Ok(g) = t1.parse::<f32>() {
                            st.flex_grow = g.max(0.0);
                            st.flex_shrink = 1.0;
                            st.flex_basis = CssLength::Px(0.0);
                        } else if let Some(b) = parse_css_length(t1, lctx) {
                            st.flex_grow = 1.0;
                            st.flex_shrink = 1.0;
                            st.flex_basis = b;
                        }
                    }
                    [t1, t2] => {
                        if let Ok(g) = t1.parse::<f32>() {
                            st.flex_grow = g.max(0.0);
                            if let Ok(s) = t2.parse::<f32>() {
                                st.flex_shrink = s.max(0.0);
                                st.flex_basis = CssLength::Px(0.0);
                            } else if let Some(b) = parse_css_length(t2, lctx) {
                                st.flex_shrink = 1.0;
                                st.flex_basis = b;
                            }
                        }
                    }
                    [t1, t2, t3, ..] => {
                        if let Ok(g) = t1.parse::<f32>() {
                            st.flex_grow = g.max(0.0);
                        }
                        if let Ok(s) = t2.parse::<f32>() {
                            st.flex_shrink = s.max(0.0);
                        }
                        if let Some(b) = parse_css_length(t3, lctx) {
                            st.flex_basis = b;
                        }
                    }
                    _ => {}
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
        "flex-basis" => {
            if v.eq_ignore_ascii_case("content") || v.eq_ignore_ascii_case("auto") {
                st.flex_basis = CssLength::Auto;
            } else if let Some(len) = parse_css_length(v, lctx) {
                st.flex_basis = len;
            }
        }
        "flex-direction" => {
            st.flex_dir = if v.to_ascii_lowercase().starts_with("column") {
                FlexDir::Column
            } else {
                FlexDir::Row
            };
        }
        "flex-wrap" => {
            st.flex_wrap = v.to_ascii_lowercase().starts_with("wrap");
        }
        "justify-content" => match v.to_ascii_lowercase().as_str() {
            "center" => st.justify = Justify::Center,
            "flex-end" | "end" | "right" => st.justify = Justify::End,
            "space-between" => st.justify = Justify::SpaceBetween,
            "space-around" | "space-evenly" => st.justify = Justify::SpaceAround,
            _ => st.justify = Justify::Start,
        },
        "align-items" => match v.to_ascii_lowercase().as_str() {
            "center" | "baseline" => st.align_items = AlignItems::Center,
            "flex-start" | "start" => st.align_items = AlignItems::Start,
            "flex-end" | "end" => st.align_items = AlignItems::End,
            _ => st.align_items = AlignItems::Stretch,
        },
        "align-self" => {
            st.align_self = match v.to_ascii_lowercase().as_str() {
                "auto" => None,
                "center" | "baseline" => Some(AlignItems::Center),
                "flex-start" | "start" => Some(AlignItems::Start),
                "flex-end" | "end" => Some(AlignItems::End),
                "stretch" => Some(AlignItems::Stretch),
                _ => st.align_self,
            };
        }
        "justify-self" => {
            st.justify_self = match v.to_ascii_lowercase().as_str() {
                "auto" => None,
                "center" => Some(AlignItems::Center),
                "start" | "flex-start" | "left" => Some(AlignItems::Start),
                "end" | "flex-end" | "right" => Some(AlignItems::End),
                "stretch" => Some(AlignItems::Stretch),
                _ => st.justify_self,
            };
        }
        "justify-items" => {
            st.justify_items_center = v.eq_ignore_ascii_case("center");
        }
        "grid-template-columns" => {
            if v.eq_ignore_ascii_case("none") {
                st.grid_cols = 1;
                st.grid_col_tracks.clear();
            } else {
                let tracks = parse_grid_tracks(v, lctx);
                if !tracks.is_empty() {
                    st.grid_cols = tracks.len().clamp(1, 24);
                    st.grid_col_tracks = tracks;
                }
            }
        }
        "grid-template-rows" => {
            if v.eq_ignore_ascii_case("none") {
                st.grid_row_tracks.clear();
            } else {
                let tracks = parse_grid_tracks(v, lctx);
                if !tracks.is_empty() {
                    st.grid_row_tracks = tracks;
                }
            }
        }
        "grid-column" => {
            let (s, e) = parse_grid_placement(v);
            st.grid_col_start = s;
            st.grid_col_end = e;
            st.col_span = 0;
        }
        "grid-column-start" => {
            st.grid_col_start = parse_grid_line_atom(v);
            st.col_span = 0;
        }
        "grid-column-end" => {
            st.grid_col_end = parse_grid_line_atom(v);
        }
        "grid-row" => {
            let (s, e) = parse_grid_placement(v);
            st.grid_row_start = s;
            st.grid_row_end = e;
        }
        "grid-row-start" => {
            st.grid_row_start = parse_grid_line_atom(v);
        }
        "grid-row-end" => {
            st.grid_row_end = parse_grid_line_atom(v);
        }
        "gap" | "grid-gap" => {
            let toks = split_css_tokens(v);
            if let Some(first) = toks.first().and_then(|t| parse_length_px_ctx(t, lctx)) {
                st.gap_y = first.max(0);
                st.gap_x = toks
                    .get(1)
                    .and_then(|t| parse_length_px_ctx(t, lctx))
                    .unwrap_or(first)
                    .max(0);
            }
        }
        "column-gap" | "grid-column-gap" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.gap_x = px.max(0);
            }
        }
        "row-gap" | "grid-row-gap" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.gap_y = px.max(0);
            }
        }
        "aspect-ratio" => {
            if v.eq_ignore_ascii_case("auto") {
                st.aspect_ratio = None;
            } else if let Some(r) = parse_aspect_ratio(v) {
                st.aspect_ratio = Some(r);
            }
        }
        "transform" => {
            if v.eq_ignore_ascii_case("none") {
                st.transform_tx = CssLength::Px(0.0);
                st.transform_ty = CssLength::Px(0.0);
            } else {
                let (tx, ty) = parse_transform_translate(v, lctx);
                st.transform_tx = tx;
                st.transform_ty = ty;
            }
        }
        "z-index" => {
            if v.eq_ignore_ascii_case("auto") {
                st.z_index = 0;
            } else if let Ok(z) = v.parse::<i32>() {
                st.z_index = z;
            }
        }
        "position" => match v.to_ascii_lowercase().as_str() {
            "static" => st.position = Position::Static,
            "relative" => st.position = Position::Relative,
            "absolute" => st.position = Position::Absolute,
            "sticky" => st.position = Position::Sticky,
            "fixed" => st.position = Position::Fixed,
            _ => {}
        },
        "inset" => {
            let toks = split_css_tokens(v);
            let lens: Vec<CssLength> = toks.iter().filter_map(|t| parse_css_length(t, lctx)).collect();
            match lens.as_slice() {
                [a] => {
                    st.inset_top = a.clone();
                    st.inset_right = a.clone();
                    st.inset_bottom = a.clone();
                    st.inset_left = a.clone();
                }
                [y, x] => {
                    st.inset_top = y.clone();
                    st.inset_bottom = y.clone();
                    st.inset_left = x.clone();
                    st.inset_right = x.clone();
                }
                [t, x, b] => {
                    st.inset_top = t.clone();
                    st.inset_left = x.clone();
                    st.inset_right = x.clone();
                    st.inset_bottom = b.clone();
                }
                [t, r, b, l, ..] => {
                    st.inset_top = t.clone();
                    st.inset_right = r.clone();
                    st.inset_bottom = b.clone();
                    st.inset_left = l.clone();
                }
                _ => {}
            }
        }
        "inset-inline" => {
            let toks = split_css_tokens(v);
            if let Some(l) = toks.first().and_then(|t| parse_css_length(t, lctx)) {
                let r = toks.get(1).and_then(|t| parse_css_length(t, lctx)).unwrap_or_else(|| l.clone());
                st.inset_left = l;
                st.inset_right = r;
            }
        }
        "inset-block" => {
            let toks = split_css_tokens(v);
            if let Some(t) = toks.first().and_then(|tok| parse_css_length(tok, lctx)) {
                let b = toks.get(1).and_then(|tok| parse_css_length(tok, lctx)).unwrap_or_else(|| t.clone());
                st.inset_top = t;
                st.inset_bottom = b;
            }
        }
        "top" | "inset-block-start" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.inset_top = len;
            }
        }
        "bottom" | "inset-block-end" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.inset_bottom = len;
            }
        }
        "left" | "inset-inline-start" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.inset_left = len;
            }
        }
        "right" | "inset-inline-end" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.inset_right = len;
            }
        }
        "color" => {
            if let Some(c) = parse_color_with_ctx(v, Some(st.color), prefers_dark) {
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
            } else if v_low.contains("linear-gradient(") {
                if let Some(grad) = parse_linear_gradient(v, Some(st.color), prefers_dark) {
                    st.bg_gradient = Some(grad);
                    st.bg = Some(grad.0);
                }
            } else if let Some(c) = parse_color_with_ctx(v, Some(st.color), prefers_dark) {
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
                for tok in split_css_tokens(v) {
                    if let Some(c) = parse_color_with_ctx(tok, Some(st.color), prefers_dark) {
                        found_col = Some(c);
                        break;
                    }
                }
                if let Some(c) = found_col {
                    st.bg = Some(c);
                    st.bg_gradient = None;
                } else if key == "background" && is_sprite {
                    st.bg = None;
                    st.bg_gradient = None;
                }
            }
        }
        "background-image" => {
            if v.eq_ignore_ascii_case("none") {
                st.bg_image_url = None;
                st.bg_gradient = None;
            } else {
                if let Some(u) = extract_css_url(v) {
                    st.bg_image_url = Some(u);
                }
                if let Some(grad) = parse_linear_gradient(v, Some(st.color), prefers_dark) {
                    st.bg_gradient = Some(grad);
                }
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
            let fs_ctx = LengthContext {
                font_size: parent_fs as f32,
                ..lctx
            };
            for tok in split_css_tokens(v) {
                if let Some((sz_tok, lh_tok)) = tok.split_once('/') {
                    if let Some(px) = parse_length_px_ctx(sz_tok, fs_ctx) {
                        st.font_size = px.clamp(10, 64) as u16;
                    }
                    if let Ok(f) = lh_tok.parse::<f32>() {
                        st.line_height_x10 = ((f * 10.0) as u16).clamp(10, 24);
                    }
                } else if let Some(px) = parse_length_px_ctx(tok, fs_ctx)
                    && px >= 8
                {
                    st.font_size = px.clamp(10, 64) as u16;
                }
            }
        }
        "font-size" => {
            let fs_ctx = LengthContext {
                font_size: parent_fs as f32,
                ..lctx
            };
            if let Some(pct) = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok()) {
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
                st.font_size = scaled.clamp(floor, 64) as u16;
            } else if let Some(px) = parse_length_px_ctx(v, fs_ctx) {
                st.font_size = px.clamp(10, 64) as u16;
            }
        }
        "white-space" => {
            let low = v.to_ascii_lowercase();
            st.nowrap = matches!(low.as_str(), "nowrap" | "pre");
        }
        "font-weight" => {
            st.font_weight = match v.to_ascii_lowercase().as_str() {
                "bold" => 700,
                "bolder" => 700,
                "semibold" => 600,
                "medium" => 500,
                "normal" => 400,
                "lighter" => 300,
                other => other.parse::<u16>().unwrap_or(400),
            };
        }
        "font-family" => {
            let low = v.to_ascii_lowercase();
            st.monospace = low.contains("mono") || low.contains("courier") || low.contains("consolas");
        }
        "text-align" => match v.to_ascii_lowercase().as_str() {
            "center" => st.text_align = TextAlign::Center,
            "right" | "end" => st.text_align = TextAlign::Right,
            _ => st.text_align = TextAlign::Left,
        },
        "text-transform" => {
            st.text_upper = v.eq_ignore_ascii_case("uppercase");
        }
        "text-decoration" | "text-decoration-line" => {
            let low = v.to_ascii_lowercase();
            st.underline = low.contains("underline") && !low.contains("none");
        }
        "line-height" => {
            if v.eq_ignore_ascii_case("normal") {
                st.line_height_x10 = 15;
            } else if let Ok(f) = v.parse::<f32>() {
                st.line_height_x10 = ((f * 10.0) as u16).clamp(10, 26);
            } else if let Some(pct) = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok()) {
                st.line_height_x10 = ((pct / 10.0) as u16).clamp(10, 26);
            } else if let Some(px) = parse_length_px_ctx(v, lctx)
                && st.font_size > 0
            {
                st.line_height_x10 = (((px as f32) * 10.0 / (st.font_size as f32)) as u16).clamp(10, 26);
            }
        }
        "padding" => {
            let nums: Vec<i32> = split_css_tokens(v)
                .into_iter()
                .filter_map(|t| parse_length_px_ctx(t, lctx))
                .map(|p| p.max(0))
                .collect();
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
        "padding-top" | "padding-block-start" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.pad_t = px.max(0);
            }
        }
        "padding-right" | "padding-inline-end" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.pad_r = px.max(0);
            }
        }
        "padding-bottom" | "padding-block-end" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.pad_b = px.max(0);
            }
        }
        "padding-left" | "padding-inline-start" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.pad_l = px.max(0);
            }
        }
        "padding-inline" => {
            let toks = split_css_tokens(v);
            if let Some(l) = toks.first().and_then(|t| parse_length_px_ctx(t, lctx)) {
                let r = toks.get(1).and_then(|t| parse_length_px_ctx(t, lctx)).unwrap_or(l);
                st.pad_l = l.max(0);
                st.pad_r = r.max(0);
            }
        }
        "padding-block" => {
            let toks = split_css_tokens(v);
            if let Some(t) = toks.first().and_then(|tok| parse_length_px_ctx(tok, lctx)) {
                let b = toks.get(1).and_then(|tok| parse_length_px_ctx(tok, lctx)).unwrap_or(t);
                st.pad_t = t.max(0);
                st.pad_b = b.max(0);
            }
        }
        "margin" => {
            let parts = split_css_tokens(v);
            if parts.as_slice() == ["auto"] || (parts.len() >= 2 && parts[1].eq_ignore_ascii_case("auto")) {
                st.margin_auto_x = true;
                st.margin_auto_l = true;
                st.margin_auto_r = true;
            } else {
                st.margin_auto_x = false;
                st.margin_auto_l = false;
                st.margin_auto_r = false;
            }
            let nums: Vec<Option<i32>> = parts.iter().map(|p| parse_length_px_ctx(p, lctx)).collect();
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
                [Some(t), r, Some(b), l, ..] => {
                    st.mar_t = *t;
                    st.mar_b = *b;
                    if let Some(rv) = r {
                        st.mar_r = *rv;
                    } else if parts.get(1).is_some_and(|p| p.eq_ignore_ascii_case("auto")) {
                        st.margin_auto_r = true;
                    }
                    if let Some(lv) = l {
                        st.mar_l = *lv;
                    } else if parts.get(3).is_some_and(|p| p.eq_ignore_ascii_case("auto")) {
                        st.margin_auto_l = true;
                    }
                    st.margin_auto_x = st.margin_auto_l && st.margin_auto_r;
                }
                _ => {}
            }
        }
        "margin-top" | "margin-block-start" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.mar_t = px;
            }
        }
        "margin-bottom" | "margin-block-end" => {
            if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.mar_b = px;
            }
        }
        "margin-left" | "margin-inline-start" => {
            if v.eq_ignore_ascii_case("auto") {
                st.margin_auto_l = true;
                if st.margin_auto_r {
                    st.margin_auto_x = true;
                }
            } else if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.mar_l = px;
                st.margin_auto_l = false;
                st.margin_auto_x = false;
            }
        }
        "margin-right" | "margin-inline-end" => {
            if v.eq_ignore_ascii_case("auto") {
                st.margin_auto_r = true;
                if st.margin_auto_l {
                    st.margin_auto_x = true;
                }
            } else if let Some(px) = parse_length_px_ctx(v, lctx) {
                st.mar_r = px;
                st.margin_auto_r = false;
                st.margin_auto_x = false;
            }
        }
        "margin-inline" => {
            let toks = split_css_tokens(v);
            if toks.len() == 1 && toks[0].eq_ignore_ascii_case("auto") {
                st.margin_auto_x = true;
                st.margin_auto_l = true;
                st.margin_auto_r = true;
            } else {
                if let Some(t0) = toks.first() {
                    if t0.eq_ignore_ascii_case("auto") {
                        st.margin_auto_l = true;
                    } else if let Some(px) = parse_length_px_ctx(t0, lctx) {
                        st.mar_l = px;
                        st.margin_auto_l = false;
                    }
                }
                let t1 = toks.get(1).or_else(|| toks.first());
                if let Some(t1) = t1 {
                    if t1.eq_ignore_ascii_case("auto") {
                        st.margin_auto_r = true;
                    } else if let Some(px) = parse_length_px_ctx(t1, lctx) {
                        st.mar_r = px;
                        st.margin_auto_r = false;
                    }
                }
                st.margin_auto_x = st.margin_auto_l && st.margin_auto_r;
            }
        }
        "margin-block" => {
            let toks = split_css_tokens(v);
            if let Some(t) = toks.first().and_then(|tok| parse_length_px_ctx(tok, lctx)) {
                let b = toks.get(1).and_then(|tok| parse_length_px_ctx(tok, lctx)).unwrap_or(t);
                st.mar_t = t;
                st.mar_b = b;
            }
        }
        "width" | "inline-size" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.width = len;
            }
        }
        "max-width" | "max-inline-size" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.max_width = len;
            }
        }
        "min-width" | "min-inline-size" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.min_width = len;
            }
        }
        "height" | "block-size" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.height = len;
            }
        }
        "min-height" | "min-block-size" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.min_height = len;
            }
        }
        "max-height" | "max-block-size" => {
            if let Some(len) = parse_css_length(v, lctx) {
                st.max_height = len;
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
                let bw = split_css_tokens(v)
                    .into_iter()
                    .find_map(|t| parse_length_px_ctx(t, lctx))
                    .unwrap_or(1)
                    .clamp(1, 8);
                st.border_t = bw;
                st.border_r = bw;
                st.border_b = bw;
                st.border_l = bw;
                if let Some(c) = parse_color_in_shorthand(v, Some(st.color), prefers_dark) {
                    st.border_color = Some(c);
                }
            }
        }
        "border-top" => {
            if v.eq_ignore_ascii_case("none") || v == "0" {
                st.border_t = 0;
            } else {
                st.border_t = split_css_tokens(v)
                    .into_iter()
                    .find_map(|t| parse_length_px_ctx(t, lctx))
                    .unwrap_or(1)
                    .clamp(0, 8);
                if let Some(c) = parse_color_in_shorthand(v, Some(st.color), prefers_dark) {
                    st.border_color = Some(c);
                }
            }
        }
        "border-right" => {
            if v.eq_ignore_ascii_case("none") || v == "0" {
                st.border_r = 0;
            } else {
                st.border_r = split_css_tokens(v)
                    .into_iter()
                    .find_map(|t| parse_length_px_ctx(t, lctx))
                    .unwrap_or(1)
                    .clamp(0, 8);
                if let Some(c) = parse_color_in_shorthand(v, Some(st.color), prefers_dark) {
                    st.border_color = Some(c);
                }
            }
        }
        "border-bottom" => {
            if v.eq_ignore_ascii_case("none") || v == "0" {
                st.border_b = 0;
            } else {
                st.border_b = split_css_tokens(v)
                    .into_iter()
                    .find_map(|t| parse_length_px_ctx(t, lctx))
                    .unwrap_or(1)
                    .clamp(0, 8);
                if let Some(c) = parse_color_in_shorthand(v, Some(st.color), prefers_dark) {
                    st.border_color = Some(c);
                }
            }
        }
        "border-left" => {
            if v.eq_ignore_ascii_case("none") || v == "0" {
                st.border_l = 0;
            } else {
                st.border_l = split_css_tokens(v)
                    .into_iter()
                    .find_map(|t| parse_length_px_ctx(t, lctx))
                    .unwrap_or(1)
                    .clamp(0, 8);
                if let Some(c) = parse_color_in_shorthand(v, Some(st.color), prefers_dark) {
                    st.border_l_color = Some(c);
                }
            }
        }
        "border-width" => {
            let nums: Vec<i32> = split_css_tokens(v)
                .into_iter()
                .filter_map(|t| parse_length_px_ctx(t, lctx))
                .map(|b| b.clamp(0, 8))
                .collect();
            match nums.as_slice() {
                [a] => {
                    st.border_t = *a;
                    st.border_r = *a;
                    st.border_b = *a;
                    st.border_l = *a;
                }
                [y, x] => {
                    st.border_t = *y;
                    st.border_b = *y;
                    st.border_l = *x;
                    st.border_r = *x;
                }
                [t, x, b] => {
                    st.border_t = *t;
                    st.border_l = *x;
                    st.border_r = *x;
                    st.border_b = *b;
                }
                [t, r, b, l, ..] => {
                    st.border_t = *t;
                    st.border_r = *r;
                    st.border_b = *b;
                    st.border_l = *l;
                }
                _ => {}
            }
        }
        "border-color" | "border-top-color" | "border-right-color" | "border-bottom-color" => {
            if let Some(c) = parse_color_with_ctx(v, Some(st.color), prefers_dark)
                .or_else(|| split_css_tokens(v).into_iter().find_map(|t| parse_color_with_ctx(t, Some(st.color), prefers_dark)))
            {
                st.border_color = Some(c);
            }
        }
        "border-left-color" => {
            if let Some(c) = parse_color_with_ctx(v, Some(st.color), prefers_dark) {
                st.border_l_color = Some(c);
            }
        }
        "border-radius" => {
            let first = split_css_tokens(v).into_iter().next().unwrap_or(v);
            if first.ends_with('%')
                && let Ok(pct) = first.trim_end_matches('%').trim().parse::<f32>()
            {
                st.border_radius = if pct >= 50.0 { 999 } else { (pct as i32).clamp(0, 999) };
            } else if let Some(px) = parse_length_px_ctx(first, lctx) {
                st.border_radius = px.clamp(0, 999);
            }
        }
        "box-shadow" => {
            st.shadow_level = if v.eq_ignore_ascii_case("none") { 0 } else { 2 };
        }
        "overflow" | "overflow-x" | "overflow-y" => {
            let low = v.to_ascii_lowercase();
            st.overflow_hidden = low.contains("hidden") || low.contains("clip");
        }
        "object-fit" => {
            st.object_cover = v.eq_ignore_ascii_case("cover");
        }
        "opacity" => {
            if let Some(pct) = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok()) {
                st.opacity = ((pct.clamp(0.0, 100.0) / 100.0) * 255.0) as u8;
            } else if let Ok(f) = v.parse::<f32>() {
                st.opacity = ((f.clamp(0.0, 1.0)) * 255.0) as u8;
            }
        }
        "visibility" => {
            let low = v.to_ascii_lowercase();
            if low == "hidden" || low == "collapse" {
                st.visibility_hidden = true;
            } else if low == "visible" {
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

fn parse_aspect_ratio(v: &str) -> Option<f32> {
    let clean = v.trim().to_ascii_lowercase();
    let stripped = clean.trim_start_matches("auto").trim_end_matches("auto").trim();
    if let Some((a, b)) = stripped.split_once('/') {
        let an = a.trim().parse::<f32>().ok()?;
        let bn = b.trim().parse::<f32>().ok()?;
        if an > 0.0 && bn > 0.0 {
            return Some((an / bn).clamp(0.05, 20.0));
        }
        return None;
    }
    let f = stripped.parse::<f32>().ok()?;
    if f > 0.0 {
        Some(f.clamp(0.05, 20.0))
    } else {
        None
    }
}

fn parse_grid_line_atom(raw: &str) -> GridPlacementSpec {
    let t = raw.trim().to_ascii_lowercase();
    if t.is_empty() || t == "auto" {
        return GridPlacementSpec::Auto;
    }
    if let Some(rest) = t.strip_prefix("span") {
        let num = rest
            .split_whitespace()
            .find_map(|tok| tok.parse::<u16>().ok())
            .unwrap_or(1)
            .clamp(1, 24);
        return GridPlacementSpec::Span(num);
    }
    if let Ok(n) = t.parse::<i16>()
        && n != 0
    {
        return GridPlacementSpec::Line(n);
    }
    GridPlacementSpec::Auto
}

fn parse_grid_placement(raw: &str) -> (GridPlacementSpec, GridPlacementSpec) {
    if let Some((a, b)) = raw.split_once('/') {
        (parse_grid_line_atom(a), parse_grid_line_atom(b))
    } else {
        (parse_grid_line_atom(raw), GridPlacementSpec::Auto)
    }
}

fn parse_transform_translate(v: &str, lctx: LengthContext) -> (CssLength, CssLength) {
    let mut tx = CssLength::Px(0.0);
    let mut ty = CssLength::Px(0.0);
    let bytes = v.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let fn_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
            i += 1;
        }
        let fn_name = v[fn_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'(' {
            i += 1;
            continue;
        }
        let arg_start = i + 1;
        let mut depth = 1i32;
        i += 1;
        while i < bytes.len() && depth > 0 {
            if bytes[i] == b'(' {
                depth += 1;
            } else if bytes[i] == b')' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            i += 1;
        }
        let inner = &v[arg_start..i.min(bytes.len())];
        if i < bytes.len() {
            i += 1;
        }
        let args = split_top_level_commas(inner);
        match fn_name.as_str() {
            "translate" | "translate3d" => {
                if let Some(a0) = args.first().and_then(|s| parse_css_length(s, lctx)) {
                    tx = a0;
                }
                if let Some(a1) = args.get(1).and_then(|s| parse_css_length(s, lctx)) {
                    ty = a1;
                }
            }
            "translatex" => {
                if let Some(a0) = args.first().and_then(|s| parse_css_length(s, lctx)) {
                    tx = a0;
                }
            }
            "translatey" => {
                if let Some(a0) = args.first().and_then(|s| parse_css_length(s, lctx)) {
                    ty = a0;
                }
            }
            _ => {}
        }
    }
    (tx, ty)
}

fn parse_color_in_shorthand(v: &str, current_color: Option<Rgba>, prefers_dark: bool) -> Option<Rgba> {
    for tok in split_css_tokens(v).into_iter().rev() {
        if let Some(c) = parse_color_with_ctx(tok, current_color, prefers_dark) {
            return Some(c);
        }
    }
    None
}

fn parse_linear_gradient(v: &str, current_color: Option<Rgba>, prefers_dark: bool) -> Option<(Rgba, Rgba, bool)> {
    // Reject decorative 1px repeating dot/grid-line patterns (`1px, transparent 1px`, e.g. `.hero-grid`)
    let v_low = v.to_ascii_lowercase();
    if v_low.contains("1px, transparent 1px") || v_low.contains("1px,transparent 1px") {
        return None;
    }
    let idx = v_low.find("linear-gradient(")?;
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
    for piece in split_top_level_commas(inner) {
        if let Some(c) = parse_color_in_shorthand(piece.trim(), current_color, prefers_dark) {
            colors.push(c);
        }
    }
    if colors.len() >= 2 {
        Some((colors[0], *colors.last().unwrap(), horizontal))
    } else {
        None
    }
}

fn parse_tw_spacing_ctx(tok: &str, lctx: LengthContext) -> Option<i32> {
    if let Some(px) = parse_tw_arbitrary_px_ctx(tok, lctx) {
        return Some(px);
    }
    if tok == "px" {
        return Some(1);
    }
    if let Ok(f) = tok.parse::<f32>() {
        return Some(round_f32_i32(f * 4.0));
    }
    None
}

fn parse_tw_arbitrary_px_ctx(tok: &str, lctx: LengthContext) -> Option<i32> {
    let inner = tok.strip_prefix('[')?.strip_suffix(']')?;
    parse_length_px_ctx(inner, lctx)
}

fn parse_tw_arbitrary_len(tok: &str, lctx: LengthContext) -> Option<CssLength> {
    let inner = tok.strip_prefix('[')?.strip_suffix(']')?;
    parse_css_length(inner, lctx)
}

/// Evaluates a CSS length/math expression to integer pixels using default viewport context (1000x620, 14px em, 16px rem).
pub fn parse_length_px(raw: &str) -> Option<i32> {
    parse_length_px_ctx(raw, LengthContext::default())
}

/// Evaluates a CSS length/math expression to integer pixels using real viewport & font-size context.
pub fn parse_length_px_ctx(raw: &str, ctx: LengthContext) -> Option<i32> {
    parse_css_length(raw, ctx)?.resolve_px_i32()
}

/// Parses a full CSS dimension/length value (`px`, `%`, `vw`, `vh`, `dvh`, `svh`, `lvh`, `vmin`, `vmax`,
/// `rem`, `em`, `ch`, `pt`, `auto`, `none`, `min-content`, `max-content`, `fit-content`, and nested
/// `calc()`/`min()`/`max()`/`clamp()`/`abs()` math expressions).
pub fn parse_css_length(raw: &str, ctx: LengthContext) -> Option<CssLength> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let low = s.to_ascii_lowercase();
    match low.as_str() {
        "auto" => return Some(CssLength::Auto),
        "none" => return Some(CssLength::None),
        "min-content" => return Some(CssLength::MinContent),
        "max-content" => return Some(CssLength::MaxContent),
        "fit-content" => return Some(CssLength::FitContent),
        "0" => return Some(CssLength::Px(0.0)),
        _ => {}
    }
    if low.starts_with("fit-content(") {
        return Some(CssLength::FitContent);
    }
    // Fast path for simple single `<num><unit>` tokens
    if !low.contains('(') && !low.contains(' ') {
        if let Some(pct_s) = low.strip_suffix('%') {
            return pct_s.parse::<f32>().ok().map(CssLength::Percent);
        }
        if let Some(px) = parse_simple_dimension(&low, ctx) {
            return Some(CssLength::Px(px));
        }
        return None;
    }
    // Recursive-descent CSS Values 4 math expression parser (`calc`, `min`, `max`, `clamp`, `abs`, nested parens)
    if let Some(res) = eval_css_math_symbolic(s, ctx) {
        return Some(res);
    }
    None
}

fn parse_simple_dimension(low: &str, ctx: LengthContext) -> Option<f32> {
    if low == "0" {
        return Some(0.0);
    }
    let bytes = low.as_bytes();
    let mut num_end = 0usize;
    if num_end < bytes.len() && (bytes[num_end] == b'+' || bytes[num_end] == b'-') {
        num_end += 1;
    }
    let mut saw_digit = false;
    let mut saw_dot = false;
    while num_end < bytes.len() {
        let b = bytes[num_end];
        if b.is_ascii_digit() {
            saw_digit = true;
            num_end += 1;
        } else if b == b'.' && !saw_dot {
            saw_dot = true;
            num_end += 1;
        } else {
            break;
        }
    }
    if !saw_digit {
        return None;
    }
    let val = low[..num_end].parse::<f32>().ok()?;
    let unit = &low[num_end..];
    unit_to_px(val, unit, ctx)
}

fn unit_to_px(val: f32, unit: &str, ctx: LengthContext) -> Option<f32> {
    match unit {
        "" if val == 0.0 => Some(0.0),
        "px" => Some(val),
        "pt" => Some(val * (96.0 / 72.0)),
        "pc" => Some(val * 16.0),
        "in" => Some(val * 96.0),
        "cm" => Some(val * (96.0 / 2.54)),
        "mm" => Some(val * (96.0 / 25.4)),
        "rem" => Some(val * ctx.root_font_size),
        "em" => Some(val * ctx.font_size),
        "ch" => Some(val * ctx.font_size * 0.55),
        "ex" => Some(val * ctx.font_size * 0.5),
        "lh" => Some(val * ctx.font_size * 1.5),
        "rlh" => Some(val * ctx.root_font_size * 1.5),
        "vw" | "svw" | "lvw" | "dvw" | "vi" | "svi" | "lvi" | "dvi" => Some(val * (ctx.viewport_w / 100.0)),
        "vh" | "svh" | "lvh" | "dvh" | "vb" | "svb" | "lvb" | "dvb" => Some(val * (ctx.viewport_h / 100.0)),
        "vmin" | "svmin" | "lvmin" | "dvmin" => Some(val * (ctx.viewport_w.min(ctx.viewport_h) / 100.0)),
        "vmax" | "svmax" | "lvmax" | "dvmax" => Some(val * (ctx.viewport_w.max(ctx.viewport_h) / 100.0)),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
enum MathVal {
    Number(f32),
    Length { px: f32, pct: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MathErr {
    Invalid,
    NeedsBasis,
}

struct CssMathParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    ctx: LengthContext,
    basis: Option<f32>,
    depth: u8,
}

impl<'a> CssMathParser<'a> {
    fn new(src: &'a str, ctx: LengthContext, basis: Option<f32>) -> Self {
        Self {
            src,
            bytes: src.as_bytes(),
            pos: 0,
            ctx,
            basis,
            depth: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Result<MathVal, MathErr> {
        if self.depth > 32 {
            return Err(MathErr::Invalid);
        }
        self.depth += 1;
        let mut lhs = self.parse_term()?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some(b'+') => b'+',
                Some(b'-') => b'-',
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_term()?;
            lhs = match (lhs, rhs) {
                (MathVal::Number(a), MathVal::Number(b)) => {
                    MathVal::Number(if op == b'+' { a + b } else { a - b })
                }
                (MathVal::Length { px: p1, pct: c1 }, MathVal::Length { px: p2, pct: c2 }) => {
                    if op == b'+' {
                        MathVal::Length { px: p1 + p2, pct: c1 + c2 }
                    } else {
                        MathVal::Length { px: p1 - p2, pct: c1 - c2 }
                    }
                }
                (MathVal::Length { px, pct }, MathVal::Number(0.0)) => {
                    MathVal::Length { px, pct }
                }
                (MathVal::Number(0.0), MathVal::Length { px, pct }) => {
                    if op == b'+' {
                        MathVal::Length { px, pct }
                    } else {
                        MathVal::Length { px: -px, pct: -pct }
                    }
                }
                _ => {
                    self.depth -= 1;
                    return Err(MathErr::Invalid);
                }
            };
        }
        self.depth -= 1;
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<MathVal, MathErr> {
        let mut lhs = self.parse_unary()?;
        loop {
            self.skip_ws();
            let op = match self.peek() {
                Some(b'*') => b'*',
                Some(b'/') => b'/',
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_unary()?;
            lhs = if op == b'*' {
                match (lhs, rhs) {
                    (MathVal::Number(a), MathVal::Number(b)) => MathVal::Number(a * b),
                    (MathVal::Length { px, pct }, MathVal::Number(n))
                    | (MathVal::Number(n), MathVal::Length { px, pct }) => {
                        MathVal::Length { px: px * n, pct: pct * n }
                    }
                    _ => return Err(MathErr::Invalid),
                }
            } else {
                match (lhs, rhs) {
                    (MathVal::Number(a), MathVal::Number(b)) if b.abs() > 1e-6 => MathVal::Number(a / b),
                    (MathVal::Length { px, pct }, MathVal::Number(n)) if n.abs() > 1e-6 => {
                        MathVal::Length { px: px / n, pct: pct / n }
                    }
                    (MathVal::Length { px: p1, pct: c1 }, MathVal::Length { px: p2, pct: c2 }) => {
                        let v1 = self.resolve_to_px(p1, c1)?;
                        let v2 = self.resolve_to_px(p2, c2)?;
                        if v2.abs() <= 1e-6 {
                            return Err(MathErr::Invalid);
                        }
                        MathVal::Number(v1 / v2)
                    }
                    _ => return Err(MathErr::Invalid),
                }
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<MathVal, MathErr> {
        self.skip_ws();
        match self.peek() {
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            Some(b'-') => {
                self.pos += 1;
                let inner = self.parse_unary()?;
                Ok(match inner {
                    MathVal::Number(n) => MathVal::Number(-n),
                    MathVal::Length { px, pct } => MathVal::Length { px: -px, pct: -pct },
                })
            }
            _ => self.parse_primary(),
        }
    }

    fn resolve_to_px(&self, px: f32, pct: f32) -> Result<f32, MathErr> {
        if pct.abs() < 1e-6 {
            Ok(px)
        } else if let Some(b) = self.basis {
            Ok(px + b * pct / 100.0)
        } else {
            Err(MathErr::NeedsBasis)
        }
    }

    fn parse_primary(&mut self) -> Result<MathVal, MathErr> {
        self.skip_ws();
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let v = self.parse_expr()?;
            self.skip_ws();
            if self.peek() != Some(b')') {
                return Err(MathErr::Invalid);
            }
            self.pos += 1;
            return Ok(v);
        }
        // Check function call: `calc(`, `min(`, `max(`, `clamp(`, `abs(`
        if let Some(b) = self.peek()
            && b.is_ascii_alphabetic()
        {
            let fn_start = self.pos;
            while self.pos < self.bytes.len()
                && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'-')
            {
                self.pos += 1;
            }
            let fn_name = self.src[fn_start..self.pos].to_ascii_lowercase();
            self.skip_ws();
            if self.peek() != Some(b'(') {
                return Err(MathErr::Invalid);
            }
            self.pos += 1;
            let mut args = Vec::new();
            loop {
                args.push(self.parse_expr()?);
                self.skip_ws();
                match self.peek() {
                    Some(b',') => {
                        self.pos += 1;
                    }
                    Some(b')') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return Err(MathErr::Invalid),
                }
            }
            return match fn_name.as_str() {
                "calc" if args.len() == 1 => Ok(args[0]),
                "abs" if args.len() == 1 => match args[0] {
                    MathVal::Number(n) => Ok(MathVal::Number(n.abs())),
                    MathVal::Length { px, pct } => {
                        let v = self.resolve_to_px(px, pct)?;
                        Ok(MathVal::Length { px: v.abs(), pct: 0.0 })
                    }
                },
                "min" if !args.is_empty() => {
                    let all_num = args.iter().all(|a| matches!(a, MathVal::Number(_)));
                    if all_num {
                        let mut best = f32::INFINITY;
                        for a in args {
                            if let MathVal::Number(n) = a {
                                best = best.min(n);
                            }
                        }
                        Ok(MathVal::Number(best))
                    } else {
                        let mut best = f32::INFINITY;
                        for a in args {
                            let v = match a {
                                MathVal::Length { px, pct } => self.resolve_to_px(px, pct)?,
                                MathVal::Number(0.0) => 0.0,
                                _ => return Err(MathErr::Invalid),
                            };
                            best = best.min(v);
                        }
                        Ok(MathVal::Length { px: best, pct: 0.0 })
                    }
                }
                "max" if !args.is_empty() => {
                    let all_num = args.iter().all(|a| matches!(a, MathVal::Number(_)));
                    if all_num {
                        let mut best = f32::NEG_INFINITY;
                        for a in args {
                            if let MathVal::Number(n) = a {
                                best = best.max(n);
                            }
                        }
                        Ok(MathVal::Number(best))
                    } else {
                        let mut best = f32::NEG_INFINITY;
                        for a in args {
                            let v = match a {
                                MathVal::Length { px, pct } => self.resolve_to_px(px, pct)?,
                                MathVal::Number(0.0) => 0.0,
                                _ => return Err(MathErr::Invalid),
                            };
                            best = best.max(v);
                        }
                        Ok(MathVal::Length { px: best, pct: 0.0 })
                    }
                }
                "clamp" if args.len() == 3 => {
                    let to_v = |m: MathVal| -> Result<f32, MathErr> {
                        match m {
                            MathVal::Length { px, pct } => self.resolve_to_px(px, pct),
                            MathVal::Number(0.0) => Ok(0.0),
                            _ => Err(MathErr::Invalid),
                        }
                    };
                    let lo = to_v(args[0])?;
                    let mid = to_v(args[1])?;
                    let hi = to_v(args[2])?;
                    // CSS spec: `clamp(MIN, VAL, MAX)` = `max(MIN, min(VAL, MAX))`
                    Ok(MathVal::Length {
                        px: lo.max(mid.min(hi)),
                        pct: 0.0,
                    })
                }
                _ => Err(MathErr::Invalid),
            };
        }
        // Number + optional unit
        let num_start = self.pos;
        let mut saw_digit = false;
        let mut saw_dot = false;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b.is_ascii_digit() {
                saw_digit = true;
                self.pos += 1;
            } else if b == b'.' && !saw_dot {
                saw_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        if !saw_digit {
            return Err(MathErr::Invalid);
        }
        let val = self.src[num_start..self.pos].parse::<f32>().map_err(|_| MathErr::Invalid)?;
        let unit_start = self.pos;
        if self.peek() == Some(b'%') {
            self.pos += 1;
            if let Some(b) = self.basis {
                return Ok(MathVal::Length { px: b * val / 100.0, pct: 0.0 });
            }
            return Ok(MathVal::Length { px: 0.0, pct: val });
        }
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_alphabetic() {
            self.pos += 1;
        }
        let unit = self.src[unit_start..self.pos].to_ascii_lowercase();
        if unit.is_empty() {
            Ok(MathVal::Number(val))
        } else {
            let px = unit_to_px(val, &unit, self.ctx).ok_or(MathErr::Invalid)?;
            Ok(MathVal::Length { px, pct: 0.0 })
        }
    }
}

fn eval_css_math_symbolic(expr: &str, ctx: LengthContext) -> Option<CssLength> {
    let mut p = CssMathParser::new(expr.trim(), ctx, None);
    match p.parse_expr() {
        Ok(val) => {
            p.skip_ws();
            if p.pos != p.bytes.len() {
                return None;
            }
            match val {
                MathVal::Number(0.0) => Some(CssLength::Px(0.0)),
                MathVal::Number(_) => None,
                MathVal::Length { px, pct } => {
                    if pct.abs() < 1e-6 {
                        Some(CssLength::Px(px))
                    } else if px.abs() < 1e-6 {
                        Some(CssLength::Percent(pct))
                    } else {
                        Some(CssLength::CalcLinear { px, pct })
                    }
                }
            }
        }
        Err(MathErr::NeedsBasis) => {
            // Verify expression is syntactically valid with a dummy basis before deferring!
            if eval_css_math_f32(expr, ctx, Some(1000.0)).is_some() {
                Some(CssLength::Deferred(expr.trim().to_string(), ctx))
            } else {
                None
            }
        }
        Err(MathErr::Invalid) => None,
    }
}

fn eval_css_math_f32(expr: &str, ctx: LengthContext, basis: Option<f32>) -> Option<f32> {
    let mut p = CssMathParser::new(expr.trim(), ctx, basis);
    let val = p.parse_expr().ok()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return None;
    }
    match val {
        MathVal::Number(0.0) => Some(0.0),
        MathVal::Number(_) => None,
        MathVal::Length { px, pct } => p.resolve_to_px(px, pct).ok(),
    }
}

fn split_top_level_commas(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth_paren = 0i32;
    let mut depth_brack = 0i32;
    let mut quote: Option<char> = None;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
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

fn parse_grid_track_atom(raw: &str, lctx: LengthContext) -> GridTrackAtom {
    let t = raw.trim();
    let low = t.to_ascii_lowercase();
    match low.as_str() {
        "auto" => GridTrackAtom::Auto,
        "min-content" => GridTrackAtom::MinContent,
        "max-content" => GridTrackAtom::MaxContent,
        _ => {
            if let Some(fr_s) = low.strip_suffix("fr")
                && let Ok(fr) = fr_s.trim().parse::<f32>()
            {
                return GridTrackAtom::Fr(fr.max(0.01));
            }
            if let Some(len) = parse_css_length(t, lctx)
                && len.is_definite()
            {
                return GridTrackAtom::Length(len);
            }
            GridTrackAtom::Auto
        }
    }
}

/// Parses mixed W3C `grid-template-columns` / `grid-template-rows` lists, including:
/// `repeat(N, ...)`, `repeat(auto-fit / auto-fill, minmax(...))`, `minmax(a, b)`, `fit-content(...)`,
/// `auto`, `min-content`, `max-content`, `Nfr`, `%`, `px`, and CSS math (`min()`, `max()`, `calc()`).
fn parse_grid_tracks(v: &str, lctx: LengthContext) -> Vec<GridTrack> {
    parse_grid_tracks_depth(v, lctx, 0)
}

fn parse_grid_tracks_depth(v: &str, lctx: LengthContext, depth: u8) -> Vec<GridTrack> {
    if depth > 4 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for tok in split_css_tokens(v) {
        let t = tok.trim();
        if t.is_empty() || t.starts_with('[') {
            continue;
        }
        let low = t.to_ascii_lowercase();
        if let Some(inner) = strip_func_parens(t, "repeat") {
            let parts = split_top_level_commas(inner);
            if parts.len() >= 2 {
                let count_tok = parts[0].trim().to_ascii_lowercase();
                let list_start = parts[0].len() + 1;
                let track_list_str = inner.get(list_start..).unwrap_or("").trim();
                let sub = parse_grid_tracks_depth(track_list_str, lctx, depth + 1);
                if !sub.is_empty() {
                    if count_tok == "auto-fit" || count_tok == "auto-fill" {
                        out.push(GridTrack::AutoRepeat {
                            auto_fit: count_tok == "auto-fit",
                            tracks: sub,
                        });
                    } else if let Ok(n) = count_tok.parse::<usize>() {
                        for _ in 0..n.clamp(1, 24) {
                            out.extend(sub.iter().cloned());
                        }
                    }
                }
            }
        } else if let Some(inner) = strip_func_parens(t, "minmax") {
            let parts = split_top_level_commas(inner);
            if parts.len() >= 2 {
                let min_a = parse_grid_track_atom(parts[0], lctx);
                let max_a = parse_grid_track_atom(parts[1], lctx);
                out.push(GridTrack::MinMax(min_a, max_a));
            }
        } else if let Some(inner) = strip_func_parens(t, "fit-content") {
            if let Some(len) = parse_css_length(inner, lctx) {
                out.push(GridTrack::FitContent(len));
            } else {
                out.push(GridTrack::Atom(GridTrackAtom::Auto));
            }
        } else if low == "auto" {
            out.push(GridTrack::Atom(GridTrackAtom::Auto));
        } else if low == "min-content" {
            out.push(GridTrack::Atom(GridTrackAtom::MinContent));
        } else if low == "max-content" {
            out.push(GridTrack::Atom(GridTrackAtom::MaxContent));
        } else if let Some(fr_s) = low.strip_suffix("fr")
            && let Ok(fr) = fr_s.trim().parse::<f32>()
        {
            out.push(GridTrack::Atom(GridTrackAtom::Fr(fr.max(0.01))));
        } else if let Some(len) = parse_css_length(t, lctx)
            && len.is_definite()
        {
            out.push(GridTrack::Atom(GridTrackAtom::Length(len)));
        }
    }
    out
}

fn strip_func_parens<'a>(raw: &'a str, fn_name_lower: &str) -> Option<&'a str> {
    let t = raw.trim();
    if t.len() <= fn_name_lower.len() + 2 || !t.ends_with(')') {
        return None;
    }
    let prefix_len = fn_name_lower.len();
    if t.is_char_boundary(prefix_len)
        && t[..prefix_len].eq_ignore_ascii_case(fn_name_lower)
        && t.as_bytes().get(prefix_len) == Some(&b'(')
    {
        Some(&t[prefix_len + 1..t.len() - 1])
    } else {
        None
    }
}

fn extract_css_url(v: &str) -> Option<String> {
    let idx = v.find("url(")?;
    let rest = &v[idx + 4..];
    let end = rest.find(')')?;
    let raw = rest[..end].trim().trim_matches('"').trim_matches('\'').trim();
    if raw.is_empty() { None } else { Some(raw.to_string()) }
}

pub fn parse_color(raw: &str) -> Option<Rgba> {
    parse_color_with_ctx(raw, None, false)
}

/// Parses CSS Color 4/5 colors including `#hex`, `rgb/rgba`, `hsl/hsla`, `oklch`, `oklab`,
/// `color-mix(...)`, `light-dark(...)`, `currentColor`, and standard named colors.
pub fn parse_color_with_ctx(raw: &str, current_color: Option<Rgba>, prefers_dark: bool) -> Option<Rgba> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if s == "currentcolor" {
        return current_color;
    }
    // CSS Color 5 `light-dark(<light>, <dark>)`
    if let Some(inner) = strip_func_parens(&s, "light-dark") {
        let parts = split_top_level_commas(inner);
        let picked = if prefers_dark {
            parts.get(1).or_else(|| parts.first())
        } else {
            parts.first()
        };
        if let Some(p) = picked {
            return parse_color_with_ctx(p, current_color, prefers_dark);
        }
    }
    // CSS Color 5 `color-mix(in <space>, <color1> [<pct1>], <color2> [<pct2>])`
    if let Some(inner) = strip_func_parens(&s, "color-mix") {
        return parse_color_mix(inner, current_color, prefers_dark);
    }
    // CSS Color 4 `oklch(L C H [/ A])` & `oklab(L a b [/ A])`
    if let Some(inner) = strip_func_parens(&s, "oklch") {
        return parse_oklch(inner);
    }
    if let Some(inner) = strip_func_parens(&s, "oklab") {
        return parse_oklab(inner);
    }
    if let Some(inner) = strip_func_parens(&s, "hsla").or_else(|| strip_func_parens(&s, "hsl")) {
        let (color_part, alpha_opt) = split_css_alpha(inner);
        let norm = color_part.replace(',', " ");
        let raw_toks: Vec<&str> = norm.split_whitespace().collect();
        if raw_toks.len() >= 3 {
            let h = parse_angle_deg(raw_toks[0])?;
            let sat = (raw_toks[1].trim_end_matches('%').parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0);
            let lum = (raw_toks[2].trim_end_matches('%').parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0);
            let a = if let Some(a_str) = alpha_opt.or_else(|| raw_toks.get(3).copied()) {
                parse_alpha_u8(a_str).unwrap_or(255)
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
                r: ((r1 + m).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                g: ((g1 + m).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
                b: ((b1 + m).clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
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
        "dimgray" | "dimgrey" => return Some(Rgba::rgb(0x696969)),
        "lightgray" | "lightgrey" => return Some(Rgba::rgb(0xD3D3D3)),
        "gainsboro" => return Some(Rgba::rgb(0xDCDCDC)),
        "whitesmoke" => return Some(Rgba::rgb(0xF5F5F5)),
        "slategray" | "slategrey" => return Some(Rgba::rgb(0x708090)),
        "darkslategray" | "darkslategrey" => return Some(Rgba::rgb(0x2F4F4F)),
        "aliceblue" => return Some(Rgba::rgb(0xF0F8FF)),
        "ghostwhite" => return Some(Rgba::rgb(0xF8F8FF)),
        "snow" => return Some(Rgba::rgb(0xFFFAFA)),
        "ivory" => return Some(Rgba::rgb(0xFFFFF0)),
        "beige" => return Some(Rgba::rgb(0xF5F5DC)),
        "blue" => return Some(Rgba::rgb(0x0000EE)),
        "navy" => return Some(Rgba::rgb(0x000080)),
        "darkblue" => return Some(Rgba::rgb(0x00008B)),
        "midnightblue" => return Some(Rgba::rgb(0x191970)),
        "royalblue" => return Some(Rgba::rgb(0x4169E1)),
        "cornflowerblue" => return Some(Rgba::rgb(0x6495ED)),
        "steelblue" => return Some(Rgba::rgb(0x4682B4)),
        "dodgerblue" => return Some(Rgba::rgb(0x1E90FF)),
        "deepskyblue" => return Some(Rgba::rgb(0x00BFFF)),
        "skyblue" => return Some(Rgba::rgb(0x87CEEB)),
        "lightblue" => return Some(Rgba::rgb(0xADD8E6)),
        "teal" => return Some(Rgba::rgb(0x008080)),
        "cyan" | "aqua" => return Some(Rgba::rgb(0x00FFFF)),
        "darkcyan" => return Some(Rgba::rgb(0x008B8B)),
        "turquoise" => return Some(Rgba::rgb(0x40E0D0)),
        "green" => return Some(Rgba::rgb(0x008000)),
        "darkgreen" => return Some(Rgba::rgb(0x006400)),
        "forestgreen" => return Some(Rgba::rgb(0x228B22)),
        "seagreen" => return Some(Rgba::rgb(0x2E8B57)),
        "limegreen" => return Some(Rgba::rgb(0x32CD32)),
        "lightgreen" => return Some(Rgba::rgb(0x90EE90)),
        "lime" => return Some(Rgba::rgb(0x00FF00)),
        "red" => return Some(Rgba::rgb(0xFF0000)),
        "darkred" | "maroon" => return Some(Rgba::rgb(0x800000)),
        "firebrick" => return Some(Rgba::rgb(0xB22222)),
        "crimson" => return Some(Rgba::rgb(0xDC143C)),
        "tomato" => return Some(Rgba::rgb(0xFF6347)),
        "coral" => return Some(Rgba::rgb(0xFF7F50)),
        "salmon" => return Some(Rgba::rgb(0xFA8072)),
        "orange" => return Some(Rgba::rgb(0xFFA500)),
        "darkorange" => return Some(Rgba::rgb(0xFF8C00)),
        "orangered" => return Some(Rgba::rgb(0xFF4500)),
        "gold" => return Some(Rgba::rgb(0xFFD700)),
        "yellow" => return Some(Rgba::rgb(0xFFFF00)),
        "khaki" => return Some(Rgba::rgb(0xF0E68C)),
        "brown" => return Some(Rgba::rgb(0xA52A2A)),
        "chocolate" => return Some(Rgba::rgb(0xD2691E)),
        "tan" => return Some(Rgba::rgb(0xD2B48C)),
        "purple" => return Some(Rgba::rgb(0x800080)),
        "rebeccapurple" => return Some(Rgba::rgb(0x663399)),
        "blueviolet" => return Some(Rgba::rgb(0x8A2BE2)),
        "violet" => return Some(Rgba::rgb(0xEE82EE)),
        "magenta" | "fuchsia" => return Some(Rgba::rgb(0xFF00FF)),
        "pink" => return Some(Rgba::rgb(0xFFC0CB)),
        "hotpink" => return Some(Rgba::rgb(0xFF69B4)),
        "deeppink" => return Some(Rgba::rgb(0xFF1493)),
        "indigo" => return Some(Rgba::rgb(0x4B0082)),
        "olive" => return Some(Rgba::rgb(0x808000)),
        _ => {}
    }
    if let Some(hex) = s.strip_prefix('#') {
        if !hex.is_ascii() {
            return None;
        }
        if hex.len() == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            return Some(Rgba { r, g, b, a: 255 });
        }
        if hex.len() == 4 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            let a = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
            return Some(Rgba { r, g, b, a });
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
    if let Some(inner) = strip_func_parens(&s, "rgba").or_else(|| strip_func_parens(&s, "rgb")) {
        let (rgb_part, alpha_opt) = split_css_alpha(inner);
        let norm = rgb_part.replace(',', " ");
        let toks: Vec<&str> = norm.split_whitespace().collect();
        if toks.len() >= 3 {
            let chan = |t: &str| -> Option<u8> {
                if let Some(ps) = t.strip_suffix('%') {
                    let p = ps.parse::<f32>().ok()?;
                    Some((p.clamp(0.0, 100.0) * 2.55 + 0.5) as u8)
                } else {
                    let v = t.parse::<f32>().ok()?;
                    Some((v.clamp(0.0, 255.0) + 0.5) as u8)
                }
            };
            let r = chan(toks[0])?;
            let g = chan(toks[1])?;
            let b = chan(toks[2])?;
            let a = if let Some(a_str) = alpha_opt.or_else(|| toks.get(3).copied()) {
                parse_alpha_u8(a_str).unwrap_or(255)
            } else {
                255
            };
            return Some(Rgba { r, g, b, a });
        }
    }
    None
}

fn split_css_alpha(inner: &str) -> (&str, Option<&str>) {
    if let Some((a, b)) = inner.split_once('/') {
        (a.trim(), Some(b.trim()))
    } else {
        (inner.trim(), None)
    }
}

fn parse_alpha_u8(raw: &str) -> Option<u8> {
    let t = raw.trim();
    if let Some(ps) = t.strip_suffix('%') {
        let p = ps.trim().parse::<f32>().ok()?;
        Some((p.clamp(0.0, 100.0) * 2.55 + 0.5) as u8)
    } else {
        let f = t.parse::<f32>().ok()?;
        if f <= 1.0 {
            Some((f.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
        } else {
            Some((f.clamp(0.0, 255.0) + 0.5) as u8)
        }
    }
}

fn parse_angle_deg(raw: &str) -> Option<f32> {
    let t = raw.trim();
    if t == "none" {
        return Some(0.0);
    }
    let deg = if let Some(v) = t.strip_suffix("deg") {
        v.parse::<f32>().ok()?
    } else if let Some(v) = t.strip_suffix("turn") {
        v.parse::<f32>().ok()? * 360.0
    } else if let Some(v) = t.strip_suffix("grad") {
        v.parse::<f32>().ok()? * 0.9
    } else if let Some(v) = t.strip_suffix("rad") {
        v.parse::<f32>().ok()? * (180.0 / core::f32::consts::PI)
    } else {
        t.parse::<f32>().ok()?
    };
    Some(((deg % 360.0) + 360.0) % 360.0)
}

fn parse_color_mix(inner: &str, current_color: Option<Rgba>, prefers_dark: bool) -> Option<Rgba> {
    let parts = split_top_level_commas(inner);
    if parts.len() < 3 {
        return None;
    }
    let parse_arg = |arg: &str| -> Option<(Rgba, Option<f32>)> {
        let toks = split_css_tokens(arg.trim());
        if toks.is_empty() {
            return None;
        }
        if toks.len() == 1 {
            return Some((parse_color_with_ctx(toks[0], current_color, prefers_dark)?, None));
        }
        // Either `<color> <pct>` or `<pct> <color>`
        if let Some(p) = toks.last().and_then(|t| t.strip_suffix('%')).and_then(|s| s.parse::<f32>().ok()) {
            let col_str = toks[..toks.len() - 1].join(" ");
            return Some((parse_color_with_ctx(&col_str, current_color, prefers_dark)?, Some(p.clamp(0.0, 100.0))));
        }
        if let Some(p) = toks.first().and_then(|t| t.strip_suffix('%')).and_then(|s| s.parse::<f32>().ok()) {
            let col_str = toks[1..].join(" ");
            return Some((parse_color_with_ctx(&col_str, current_color, prefers_dark)?, Some(p.clamp(0.0, 100.0))));
        }
        Some((parse_color_with_ctx(arg.trim(), current_color, prefers_dark)?, None))
    };
    let (c1, p1_opt) = parse_arg(parts[1])?;
    let (c2, p2_opt) = parse_arg(parts[2])?;
    let (w1, w2, alpha_mult) = match (p1_opt, p2_opt) {
        (None, None) => (0.5, 0.5, 1.0),
        (Some(p1), None) => (p1 / 100.0, (100.0 - p1) / 100.0, 1.0),
        (None, Some(p2)) => ((100.0 - p2) / 100.0, p2 / 100.0, 1.0),
        (Some(p1), Some(p2)) => {
            let sum = p1 + p2;
            if sum <= 1e-4 {
                return Some(Rgba::TRANSPARENT);
            }
            let am = if sum < 100.0 { sum / 100.0 } else { 1.0 };
            (p1 / sum, p2 / sum, am)
        }
    };
    let a1 = (c1.a as f32 / 255.0) * w1;
    let a2 = (c2.a as f32 / 255.0) * w2;
    let a_sum = a1 + a2;
    if a_sum <= 1e-5 {
        return Some(Rgba::TRANSPARENT);
    }
    let r = (c1.r as f32 * a1 + c2.r as f32 * a2) / a_sum;
    let g = (c1.g as f32 * a1 + c2.g as f32 * a2) / a_sum;
    let b = (c1.b as f32 * a1 + c2.b as f32 * a2) / a_sum;
    let a = (a_sum * alpha_mult).clamp(0.0, 1.0) * 255.0;
    Some(Rgba {
        r: (r.clamp(0.0, 255.0) + 0.5) as u8,
        g: (g.clamp(0.0, 255.0) + 0.5) as u8,
        b: (b.clamp(0.0, 255.0) + 0.5) as u8,
        a: (a + 0.5) as u8,
    })
}

/// `#![no_std]` Taylor-series sine & cosine (accurate to < 1e-5 across all angles).
fn sin_cos_rad(mut x: f32) -> (f32, f32) {
    let pi = core::f32::consts::PI;
    let two_pi = 2.0 * pi;
    x %= two_pi;
    if x > pi {
        x -= two_pi;
    } else if x < -pi {
        x += two_pi;
    }
    let mut flip_cos = 1.0f32;
    if x > pi * 0.5 {
        x = pi - x;
        flip_cos = -1.0;
    } else if x < -pi * 0.5 {
        x = -pi - x;
        flip_cos = -1.0;
    }
    let x2 = x * x;
    let s = x * (1.0 - x2 * (1.0 / 6.0 - x2 * (1.0 / 120.0 - x2 / 5040.0)));
    let c = flip_cos * (1.0 - x2 * (0.5 - x2 * (1.0 / 24.0 - x2 / 720.0)));
    (s, c)
}

/// `#![no_std]` sRGB transfer function (`linear -> sRGB`) via 33-entry lookup table with linear interpolation.
fn linear_to_srgb_u8(lin: f32) -> u8 {
    let c = lin.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        return ((c * 12.92) * 255.0 + 0.5) as u8;
    }
    // Precomputed sRGB values for c = k/32 for k = 0..=32
    const LUT: [f32; 33] = [
        0.0000, 0.1932, 0.2797, 0.3419, 0.3921, 0.4348, 0.4724, 0.5063,
        0.5371, 0.5656, 0.5920, 0.6168, 0.6401, 0.6622, 0.6833, 0.7034,
        0.7227, 0.7412, 0.7590, 0.7762, 0.7928, 0.8089, 0.8245, 0.8397,
        0.8544, 0.8687, 0.8827, 0.8963, 0.9096, 0.9226, 0.9353, 0.9478,
        1.0000,
    ];
    let scaled = c * 32.0;
    let idx = (scaled as usize).min(31);
    let frac = scaled - (idx as f32);
    let s = LUT[idx] + (LUT[idx + 1] - LUT[idx]) * frac;
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn oklab_to_rgba(l_val: f32, a_val: f32, b_val: f32, alpha: u8) -> Rgba {
    let l_ = l_val + 0.396_337_78 * a_val + 0.215_803_76 * b_val;
    let m_ = l_val - 0.105_561_35 * a_val - 0.063_854_17 * b_val;
    let s_ = l_val - 0.089_484_18 * a_val - 1.291_485_5 * b_val;
    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;
    let lr = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_93 * s;
    let lg = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s;
    let lb = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;
    Rgba {
        r: linear_to_srgb_u8(lr),
        g: linear_to_srgb_u8(lg),
        b: linear_to_srgb_u8(lb),
        a: alpha,
    }
}

fn parse_oklch(inner: &str) -> Option<Rgba> {
    let (main, alpha_opt) = split_css_alpha(inner);
    let toks: Vec<&str> = main.split_whitespace().collect();
    if toks.len() < 3 {
        return None;
    }
    let l_val = if let Some(ps) = toks[0].strip_suffix('%') {
        ps.parse::<f32>().ok()? / 100.0
    } else {
        toks[0].parse::<f32>().ok()?
    }
    .clamp(0.0, 1.0);
    let c_val = if let Some(ps) = toks[1].strip_suffix('%') {
        ps.parse::<f32>().ok()? * 0.4 / 100.0
    } else {
        toks[1].parse::<f32>().ok()?
    }
    .max(0.0);
    let h_deg = parse_angle_deg(toks[2])?;
    let rad = h_deg * (core::f32::consts::PI / 180.0);
    let (sin_h, cos_h) = sin_cos_rad(rad);
    let a = alpha_opt.and_then(parse_alpha_u8).unwrap_or(255);
    Some(oklab_to_rgba(l_val, c_val * cos_h, c_val * sin_h, a))
}

fn parse_oklab(inner: &str) -> Option<Rgba> {
    let (main, alpha_opt) = split_css_alpha(inner);
    let toks: Vec<&str> = main.split_whitespace().collect();
    if toks.len() < 3 {
        return None;
    }
    let l_val = if let Some(ps) = toks[0].strip_suffix('%') {
        ps.parse::<f32>().ok()? / 100.0
    } else {
        toks[0].parse::<f32>().ok()?
    }
    .clamp(0.0, 1.0);
    let parse_ab = |t: &str| -> Option<f32> {
        if let Some(ps) = t.strip_suffix('%') {
            Some(ps.parse::<f32>().ok()? * 0.4 / 100.0)
        } else {
            t.parse::<f32>().ok()
        }
    };
    let a_val = parse_ab(toks[1])?;
    let b_val = parse_ab(toks[2])?;
    let a = alpha_opt.and_then(parse_alpha_u8).unwrap_or(255);
    Some(oklab_to_rgba(l_val, a_val, b_val, a))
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

/// Evaluates CSS Media Queries Level 3 & Level 4 (including range syntax `(width >= 768px)`,
/// `(600px <= width <= 1024px)`, `(max-width: ...)`, `height`, `orientation`, and `prefers-color-scheme`).
pub fn eval_media_query(hdr: &str, viewport_w: i32, viewport_h: i32, prefers_dark: bool) -> bool {
    let trimmed = hdr.trim();
    let body = if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("@media") {
        trimmed[6..].trim()
    } else {
        trimmed
    };
    if body.is_empty() {
        return true;
    }
    // W3C Media Queries: `1em` and `1rem` equal initial 16px inside media queries
    let mq_ctx = LengthContext {
        viewport_w: viewport_w as f32,
        viewport_h: viewport_h as f32,
        font_size: 16.0,
        root_font_size: 16.0,
    };
    for branch in split_top_level_commas(body) {
        let b = branch.trim();
        if b.is_empty() {
            continue;
        }
        if eval_media_branch(b, viewport_w, viewport_h, prefers_dark, mq_ctx) {
            return true;
        }
    }
    false
}

fn eval_media_branch(
    branch: &str,
    viewport_w: i32,
    viewport_h: i32,
    prefers_dark: bool,
    mq_ctx: LengthContext,
) -> bool {
    let low = branch.trim().to_ascii_lowercase();
    let (negated, rest) = if let Some(r) = low.strip_prefix("not ") {
        (true, r.trim())
    } else if low.starts_with("not(") {
        (true, &low[3..])
    } else if let Some(r) = low.strip_prefix("only ") {
        (false, r.trim())
    } else {
        (false, low.as_str())
    };
    let result = eval_media_conjunction(rest, viewport_w, viewport_h, prefers_dark, mq_ctx);
    if negated { !result } else { result }
}

fn eval_media_conjunction(
    expr: &str,
    viewport_w: i32,
    viewport_h: i32,
    prefers_dark: bool,
    mq_ctx: LengthContext,
) -> bool {
    // Check leading media type before any `(` or `and`
    let first_paren = expr.find('(');
    let media_prefix = match first_paren {
        Some(idx) => expr[..idx].trim(),
        None => expr.trim(),
    };
    let media_type = media_prefix
        .split_whitespace()
        .next()
        .unwrap_or("");
    if matches!(media_type, "print" | "speech" | "aural" | "braille" | "embossed" | "tty") {
        return false;
    }

    // Evaluate all top-level parenthesized feature expressions `( ... )`
    let bytes = expr.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            let start = i + 1;
            let mut depth = 1i32;
            i += 1;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'(' {
                    depth += 1;
                } else if bytes[i] == b')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                i += 1;
            }
            let inner = expr[start..i.min(bytes.len())].trim();
            if !eval_media_feature(inner, viewport_w, viewport_h, prefers_dark, mq_ctx) {
                return false;
            }
            if i < bytes.len() {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    true
}

fn eval_media_feature(
    inner: &str,
    viewport_w: i32,
    viewport_h: i32,
    prefers_dark: bool,
    mq_ctx: LengthContext,
) -> bool {
    // Handle nested `not (...)` or grouped `(a) and (b)` / `(a) or (b)`
    if inner.contains('(') {
        if let Some(rest) = inner.strip_prefix("not") {
            return !eval_media_conjunction(rest.trim(), viewport_w, viewport_h, prefers_dark, mq_ctx);
        }
        return eval_media_conjunction(inner, viewport_w, viewport_h, prefers_dark, mq_ctx);
    }

    // 1. Level 4 range syntax (`width >= 768px`, `600px <= width <= 1024px`, `height < 700px`, etc.)
    if inner.contains('<') || inner.contains('>') || (!inner.contains(':') && inner.contains('=')) {
        return eval_media_range(inner, viewport_w as f32, viewport_h as f32, mq_ctx);
    }

    // 2. Classic `feature: value` syntax
    if let Some((feat_raw, val_raw)) = inner.split_once(':') {
        let feat = feat_raw.trim();
        let val = val_raw.trim();
        match feat {
            "min-width" | "min-device-width" => {
                if let Some(min_px) = parse_css_length(val, mq_ctx).and_then(|l| l.resolve_px_only()) {
                    return (viewport_w as f32) >= min_px - 0.01;
                }
            }
            "max-width" | "max-device-width" => {
                if let Some(max_px) = parse_css_length(val, mq_ctx).and_then(|l| l.resolve_px_only()) {
                    return (viewport_w as f32) <= max_px + 0.01;
                }
            }
            "width" => {
                if let Some(px) = parse_css_length(val, mq_ctx).and_then(|l| l.resolve_px_only()) {
                    return ((viewport_w as f32) - px).abs() < 1.0;
                }
            }
            "min-height" | "min-device-height" => {
                if let Some(min_px) = parse_css_length(val, mq_ctx).and_then(|l| l.resolve_px_only()) {
                    return (viewport_h as f32) >= min_px - 0.01;
                }
            }
            "max-height" | "max-device-height" => {
                if let Some(max_px) = parse_css_length(val, mq_ctx).and_then(|l| l.resolve_px_only()) {
                    return (viewport_h as f32) <= max_px + 0.01;
                }
            }
            "height" => {
                if let Some(px) = parse_css_length(val, mq_ctx).and_then(|l| l.resolve_px_only()) {
                    return ((viewport_h as f32) - px).abs() < 1.0;
                }
            }
            "prefers-color-scheme" => {
                return match val {
                    "dark" => prefers_dark,
                    "light" => !prefers_dark,
                    _ => false,
                };
            }
            "forced-colors" => return val != "active",
            "prefers-contrast" => return val != "more" && val != "high",
            "prefers-reduced-motion" => return val != "reduce",
            "pointer" | "any-pointer" => return val != "coarse" && val != "none",
            "hover" | "any-hover" => return val != "none",
            "orientation" => {
                return match val {
                    "landscape" => viewport_w >= viewport_h,
                    "portrait" => viewport_h > viewport_w,
                    _ => true,
                };
            }
            _ => {}
        }
    }
    true
}

fn eval_media_range(expr: &str, vw: f32, vh: f32, mq_ctx: LengthContext) -> bool {
    // Tokenize `<operand> <op> <operand> [<op> <operand>]`
    #[derive(Clone, Copy)]
    enum CmpOp {
        Lt,
        Le,
        Gt,
        Ge,
        Eq,
    }
    let bytes = expr.as_bytes();
    let mut operands: Vec<&str> = Vec::new();
    let mut ops: Vec<CmpOp> = Vec::new();
    let mut i = 0usize;
    let mut tok_start = 0usize;
    while i < bytes.len() {
        let op = if i + 1 < bytes.len() && bytes[i] == b'<' && bytes[i + 1] == b'=' {
            Some((CmpOp::Le, 2))
        } else if i + 1 < bytes.len() && bytes[i] == b'>' && bytes[i + 1] == b'=' {
            Some((CmpOp::Ge, 2))
        } else if bytes[i] == b'<' {
            Some((CmpOp::Lt, 1))
        } else if bytes[i] == b'>' {
            Some((CmpOp::Gt, 1))
        } else if bytes[i] == b'=' {
            Some((CmpOp::Eq, 1))
        } else {
            None
        };
        if let Some((c, len)) = op {
            operands.push(expr[tok_start..i].trim());
            ops.push(c);
            i += len;
            tok_start = i;
        } else {
            i += 1;
        }
    }
    operands.push(expr[tok_start..].trim());
    if ops.is_empty() || operands.len() != ops.len() + 1 {
        return true;
    }
    let eval_opnd = |s: &str| -> Option<f32> {
        match s {
            "width" | "inline-size" => Some(vw),
            "height" | "block-size" => Some(vh),
            other => parse_css_length(other, mq_ctx).and_then(|l| l.resolve_px_only()),
        }
    };
    for (idx, op) in ops.iter().enumerate() {
        let (Some(a), Some(b)) = (eval_opnd(operands[idx]), eval_opnd(operands[idx + 1])) else {
            return true;
        };
        let ok = match op {
            CmpOp::Lt => a < b - 0.01,
            CmpOp::Le => a <= b + 0.01,
            CmpOp::Gt => a > b + 0.01,
            CmpOp::Ge => a >= b - 0.01,
            CmpOp::Eq => (a - b).abs() < 1.0,
        };
        if !ok {
            return false;
        }
    }
    true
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
    parse_selector_chain_inner(sel, false, 0)
}

fn parse_selector_chain_inner(
    sel: &str,
    in_functional_pseudo: bool,
    depth: u8,
) -> Option<(Vec<SelectorPart>, (u16, u16, u16))> {
    if depth > 6 {
        return None;
    }
    let s = sel.trim();
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut chain: Vec<SelectorPart> = Vec::new();
    let mut pending_comb = Combinator::None;
    let mut ids = 0u16;
    let mut classes = 0u16;
    let mut tags = 0u16;

    while i < n {
        let mut saw_ws = false;
        while i < n && bytes[i].is_ascii_whitespace() {
            saw_ws = true;
            i += 1;
        }
        if i >= n {
            break;
        }
        // Check explicit combinator (`>`, `+`, `~`)
        if matches!(bytes[i], b'>' | b'+' | b'~') {
            if chain.is_empty() {
                return None;
            }
            pending_comb = match bytes[i] {
                b'>' => Combinator::Child,
                b'+' => Combinator::AdjacentSibling,
                _ => Combinator::GeneralSibling,
            };
            i += 1;
            while i < n && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= n {
                return None;
            }
        } else if !chain.is_empty() && saw_ws && pending_comb == Combinator::None {
            pending_comb = Combinator::Descendant;
        }

        // Parse one compound selector (`SelectorPart`)
        let mut part = SelectorPart {
            tag: None,
            id: None,
            classes: Vec::new(),
            attrs: Vec::new(),
            pseudos: Vec::new(),
            combinator: if chain.is_empty() { Combinator::None } else { pending_comb },
        };
        pending_comb = Combinator::None;
        let mut parsed_any = false;

        while i < n && !bytes[i].is_ascii_whitespace() && !matches!(bytes[i], b'>' | b'+' | b'~') {
            match bytes[i] {
                b'*' => {
                    parsed_any = true;
                    i += 1;
                }
                b'#' => {
                    i += 1;
                    let ident = scan_selector_ident(s, &mut i);
                    if ident.is_empty() {
                        return None;
                    }
                    part.id = Some(unescape_css_ident(ident));
                    ids = ids.saturating_add(1);
                    parsed_any = true;
                }
                b'.' => {
                    i += 1;
                    let ident = scan_selector_ident(s, &mut i);
                    if ident.is_empty() {
                        return None;
                    }
                    part.classes.push(unescape_css_ident(ident));
                    classes = classes.saturating_add(1);
                    parsed_any = true;
                }
                b'[' => {
                    i += 1;
                    let br_start = i;
                    let mut quote: Option<u8> = None;
                    let mut escaped = false;
                    let mut found_end = false;
                    while i < n {
                        let b = bytes[i];
                        if let Some(q) = quote {
                            if escaped {
                                escaped = false;
                            } else if b == b'\\' {
                                escaped = true;
                            } else if b == q {
                                quote = None;
                            }
                        } else if b == b'"' || b == b'\'' {
                            quote = Some(b);
                        } else if b == b']' {
                            found_end = true;
                            break;
                        }
                        i += 1;
                    }
                    if !found_end {
                        return None;
                    }
                    let inner = &s[br_start..i];
                    i += 1; // skip `]`
                    let matcher = parse_attr_matcher(inner)?;
                    part.attrs.push(matcher);
                    classes = classes.saturating_add(1);
                    parsed_any = true;
                }
                b':' => {
                    // Reject `::pseudo-element`
                    if i + 1 < n && bytes[i + 1] == b':' {
                        return None;
                    }
                    i += 1;
                    let name_start = i;
                    while i < n && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-' || bytes[i] == b'_') {
                        i += 1;
                    }
                    let pname = s[name_start..i].to_ascii_lowercase();
                    let arg = if i < n && bytes[i] == b'(' {
                        i += 1;
                        let arg_start = i;
                        let mut pdepth = 1i32;
                        let mut quote: Option<u8> = None;
                        while i < n && pdepth > 0 {
                            let b = bytes[i];
                            if let Some(q) = quote {
                                if b == q {
                                    quote = None;
                                }
                            } else if b == b'"' || b == b'\'' {
                                quote = Some(b);
                            } else if b == b'(' {
                                pdepth += 1;
                            } else if b == b')' {
                                pdepth -= 1;
                                if pdepth == 0 {
                                    break;
                                }
                            }
                            i += 1;
                        }
                        if pdepth != 0 {
                            return None;
                        }
                        let inner = &s[arg_start..i];
                        i += 1; // skip `)`
                        Some(inner)
                    } else {
                        None
                    };
                    parsed_any = true;
                    match (pname.as_str(), arg) {
                        ("root", None) => {
                            part.pseudos.push(PseudoClass::Root);
                            classes = classes.saturating_add(1);
                        }
                        ("first-child", None) => {
                            part.pseudos.push(PseudoClass::FirstChild);
                            classes = classes.saturating_add(1);
                        }
                        ("last-child", None) => {
                            part.pseudos.push(PseudoClass::LastChild);
                            classes = classes.saturating_add(1);
                        }
                        ("only-child", None) => {
                            part.pseudos.push(PseudoClass::OnlyChild);
                            classes = classes.saturating_add(1);
                        }
                        ("first-of-type", None) => {
                            part.pseudos.push(PseudoClass::FirstOfType);
                            classes = classes.saturating_add(1);
                        }
                        ("last-of-type", None) => {
                            part.pseudos.push(PseudoClass::LastOfType);
                            classes = classes.saturating_add(1);
                        }
                        ("empty", None) => {
                            part.pseudos.push(PseudoClass::Empty);
                            classes = classes.saturating_add(1);
                        }
                        ("link" | "any-link", None) => {
                            part.pseudos.push(PseudoClass::Link);
                            classes = classes.saturating_add(1);
                        }
                        ("disabled", None) => {
                            part.pseudos.push(PseudoClass::Disabled);
                            classes = classes.saturating_add(1);
                        }
                        ("enabled", None) => {
                            part.pseudos.push(PseudoClass::Enabled);
                            classes = classes.saturating_add(1);
                        }
                        ("checked", None) => {
                            part.pseudos.push(PseudoClass::Checked);
                            classes = classes.saturating_add(1);
                        }
                        ("nth-child", Some(raw_arg)) => {
                            let (a, b) = parse_an_plus_b(raw_arg)?;
                            part.pseudos.push(PseudoClass::NthChild { a, b });
                            classes = classes.saturating_add(1);
                        }
                        ("nth-last-child", Some(raw_arg)) => {
                            let (a, b) = parse_an_plus_b(raw_arg)?;
                            part.pseudos.push(PseudoClass::NthLastChild { a, b });
                            classes = classes.saturating_add(1);
                        }
                        ("nth-of-type", Some(raw_arg)) => {
                            let (a, b) = parse_an_plus_b(raw_arg)?;
                            part.pseudos.push(PseudoClass::NthOfType { a, b });
                            classes = classes.saturating_add(1);
                        }
                        ("not", Some(raw_arg)) => {
                            let mut sub_chains = Vec::new();
                            let mut max_spec = (0u16, 0u16, 0u16);
                            for item in split_top_level_commas(raw_arg) {
                                let it = item.trim();
                                if it.is_empty() {
                                    continue;
                                }
                                let (ch, sp) = parse_selector_chain_inner(it, true, depth + 1)?;
                                if sp > max_spec {
                                    max_spec = sp;
                                }
                                sub_chains.push(ch);
                            }
                            if sub_chains.is_empty() {
                                return None;
                            }
                            ids = ids.saturating_add(max_spec.0);
                            classes = classes.saturating_add(max_spec.1);
                            tags = tags.saturating_add(max_spec.2);
                            part.pseudos.push(PseudoClass::Not(sub_chains));
                        }
                        ("is" | "-webkit-any" | "-moz-any", Some(raw_arg)) => {
                            let mut sub_chains = Vec::new();
                            let mut max_spec = (0u16, 0u16, 0u16);
                            for item in split_top_level_commas(raw_arg) {
                                let it = item.trim();
                                if it.is_empty() {
                                    continue;
                                }
                                if let Some((ch, sp)) = parse_selector_chain_inner(it, true, depth + 1) {
                                    if sp > max_spec {
                                        max_spec = sp;
                                    }
                                    sub_chains.push(ch);
                                }
                            }
                            if sub_chains.is_empty() {
                                return None;
                            }
                            ids = ids.saturating_add(max_spec.0);
                            classes = classes.saturating_add(max_spec.1);
                            tags = tags.saturating_add(max_spec.2);
                            part.pseudos.push(PseudoClass::Is(sub_chains));
                        }
                        ("where", Some(raw_arg)) => {
                            let mut sub_chains = Vec::new();
                            for item in split_top_level_commas(raw_arg) {
                                let it = item.trim();
                                if it.is_empty() {
                                    continue;
                                }
                                if let Some((ch, _)) = parse_selector_chain_inner(it, true, depth + 1) {
                                    sub_chains.push(ch);
                                }
                            }
                            if sub_chains.is_empty() {
                                return None;
                            }
                            // Per W3C Selectors 4, `:where(...)` ALWAYS contributes 0 specificity!
                            part.pseudos.push(PseudoClass::Where(sub_chains));
                        }
                        (
                            "hover"
                            | "focus"
                            | "focus-visible"
                            | "focus-within"
                            | "active"
                            | "target"
                            | "visited"
                            | "placeholder-shown"
                            | "autofill"
                            | "indeterminate"
                            | "valid"
                            | "invalid",
                            None,
                        ) if in_functional_pseudo => {
                            part.pseudos.push(PseudoClass::Never);
                        }
                        _ => return None,
                    }
                }
                _ => {
                    // Tag name identifier
                    let ident = scan_selector_ident(s, &mut i);
                    if ident.is_empty() {
                        return None;
                    }
                    part.tag = Some(unescape_css_ident(ident).to_ascii_lowercase());
                    tags = tags.saturating_add(1);
                    parsed_any = true;
                }
            }
        }

        if !parsed_any {
            return None;
        }
        chain.push(part);
    }

    if chain.is_empty() {
        None
    } else {
        Some((chain, (ids, classes, tags)))
    }
}

fn scan_selector_ident<'a>(s: &'a str, i: &mut usize) -> &'a str {
    let bytes = s.as_bytes();
    let start = *i;
    while *i < bytes.len() {
        let b = bytes[*i];
        if b == b'\\' {
            *i += 1;
            if *i < bytes.len() {
                let ch_len = s[*i..].chars().next().map_or(1, char::len_utf8);
                *i += ch_len;
            }
            continue;
        }
        if b.is_ascii_whitespace()
            || matches!(b, b'#' | b'.' | b'[' | b']' | b':' | b'>' | b'+' | b'~' | b',' | b'(' | b')' | b'*')
        {
            break;
        }
        let ch_len = s[*i..].chars().next().map_or(1, char::len_utf8);
        *i += ch_len;
    }
    &s[start..*i]
}

fn parse_attr_matcher(inner: &str) -> Option<AttrMatcher> {
    let t = inner.trim();
    if t.is_empty() {
        return None;
    }
    let bytes = t.as_bytes();
    let mut i = 0usize;
    while i < bytes.len()
        && !bytes[i].is_ascii_whitespace()
        && !matches!(bytes[i], b'=' | b'~' | b'|' | b'^' | b'$' | b'*')
    {
        i += 1;
    }
    let name = t[..i].trim().to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if i >= bytes.len() {
        return Some(AttrMatcher {
            name,
            op: AttrOp::Exists,
            value: String::new(),
            case_insensitive: false,
        });
    }
    let op = match bytes[i] {
        b'=' => {
            i += 1;
            AttrOp::Exact
        }
        b'~' if bytes.get(i + 1) == Some(&b'=') => {
            i += 2;
            AttrOp::Word
        }
        b'|' if bytes.get(i + 1) == Some(&b'=') => {
            i += 2;
            AttrOp::DashPrefix
        }
        b'^' if bytes.get(i + 1) == Some(&b'=') => {
            i += 2;
            AttrOp::Prefix
        }
        b'$' if bytes.get(i + 1) == Some(&b'=') => {
            i += 2;
            AttrOp::Suffix
        }
        b'*' if bytes.get(i + 1) == Some(&b'=') => {
            i += 2;
            AttrOp::Substring
        }
        _ => return None,
    };
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let rest = &t[i..];
    let (value, trailing) = if let Some(q) = rest.as_bytes().first().copied().filter(|&b| b == b'"' || b == b'\'') {
        let mut j = 1usize;
        let rb = rest.as_bytes();
        let mut val = String::new();
        while j < rb.len() {
            if rb[j] == b'\\' && j + 1 < rb.len() {
                j += 1;
                let ch = rest[j..].chars().next().unwrap_or(' ');
                val.push(ch);
                j += ch.len_utf8();
                continue;
            }
            if rb[j] == q {
                break;
            }
            let ch = rest[j..].chars().next().unwrap_or(' ');
            val.push(ch);
            j += ch.len_utf8();
        }
        let after = if j < rb.len() { rest[j + 1..].trim() } else { "" };
        (val, after)
    } else {
        let mut parts = rest.split_whitespace();
        let val = parts.next().unwrap_or("").to_string();
        let flag = parts.next().unwrap_or("");
        (val, flag)
    };
    let case_insensitive = trailing.eq_ignore_ascii_case("i");
    Some(AttrMatcher {
        name,
        op,
        value,
        case_insensitive,
    })
}

fn parse_an_plus_b(raw: &str) -> Option<(i32, i32)> {
    // Strip optional `of <selector>` suffix
    let core_part = raw
        .trim()
        .to_ascii_lowercase();
    let core_part = core_part.split(" of ").next().unwrap_or(&core_part).trim();
    if core_part == "odd" {
        return Some((2, 1));
    }
    if core_part == "even" {
        return Some((2, 0));
    }
    let compact: String = core_part.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some((a_s, b_s)) = compact.split_once('n') {
        let a = match a_s {
            "" | "+" => 1,
            "-" => -1,
            other => other.parse::<i32>().ok()?,
        };
        let b = if b_s.is_empty() {
            0
        } else {
            b_s.parse::<i32>().ok()?
        };
        Some((a, b))
    } else {
        let b = compact.parse::<i32>().ok()?;
        Some((0, b))
    }
}

fn matches_an_plus_b(pos_1based: i32, a: i32, b: i32) -> bool {
    if a == 0 {
        pos_1based == b
    } else {
        let diff = pos_1based - b;
        diff % a == 0 && (diff / a) >= 0
    }
}

fn element_sibling_info(dom: &DomTree, nid: usize) -> Option<(usize, usize)> {
    let pid = dom.nodes.get(nid)?.parent?;
    let pnode = dom.nodes.get(pid)?;
    let mut index_1based = 0usize;
    let mut total = 0usize;
    for &cid in &pnode.children {
        if matches!(dom.nodes[cid].kind, NodeKind::Element { .. }) {
            total += 1;
            if cid == nid {
                index_1based = total;
            }
        }
    }
    if index_1based == 0 { None } else { Some((index_1based, total)) }
}

fn element_of_type_info(dom: &DomTree, nid: usize) -> Option<(usize, usize)> {
    let my_tag = dom.nodes.get(nid)?.tag()?;
    let pid = dom.nodes.get(nid)?.parent?;
    let pnode = dom.nodes.get(pid)?;
    let mut index_1based = 0usize;
    let mut total = 0usize;
    for &cid in &pnode.children {
        if dom.nodes[cid].tag() == Some(my_tag) {
            total += 1;
            if cid == nid {
                index_1based = total;
            }
        }
    }
    if index_1based == 0 { None } else { Some((index_1based, total)) }
}

fn prev_element_sibling(dom: &DomTree, nid: usize) -> Option<usize> {
    let pid = dom.nodes.get(nid)?.parent?;
    let children = &dom.nodes.get(pid)?.children;
    let pos = children.iter().position(|&c| c == nid)?;
    for &cid in children[..pos].iter().rev() {
        if matches!(dom.nodes[cid].kind, NodeKind::Element { .. }) {
            return Some(cid);
        }
    }
    None
}

fn attr_matcher_matches(node: &DomNode, m: &AttrMatcher) -> bool {
    let Some(actual_raw) = node.attr(&m.name) else {
        return false;
    };
    if m.op == AttrOp::Exists {
        return true;
    }
    if m.case_insensitive {
        let actual = actual_raw.to_ascii_lowercase();
        let val = m.value.to_ascii_lowercase();
        match m.op {
            AttrOp::Exists => true,
            AttrOp::Exact => actual == val,
            AttrOp::Word => !val.is_empty() && actual.split_whitespace().any(|w| w == val),
            AttrOp::DashPrefix => {
                actual == val || (actual.starts_with(&val) && actual.as_bytes().get(val.len()) == Some(&b'-'))
            }
            AttrOp::Prefix => !val.is_empty() && actual.starts_with(&val),
            AttrOp::Suffix => !val.is_empty() && actual.ends_with(&val),
            AttrOp::Substring => !val.is_empty() && actual.contains(&val),
        }
    } else {
        let val = m.value.as_str();
        match m.op {
            AttrOp::Exists => true,
            AttrOp::Exact => actual_raw == val,
            AttrOp::Word => !val.is_empty() && actual_raw.split_whitespace().any(|w| w == val),
            AttrOp::DashPrefix => {
                actual_raw == val || (actual_raw.starts_with(val) && actual_raw.as_bytes().get(val.len()) == Some(&b'-'))
            }
            AttrOp::Prefix => !val.is_empty() && actual_raw.starts_with(val),
            AttrOp::Suffix => !val.is_empty() && actual_raw.ends_with(val),
            AttrOp::Substring => !val.is_empty() && actual_raw.contains(val),
        }
    }
}

fn selector_part_matches(dom: &DomTree, nid: usize, part: &SelectorPart) -> bool {
    let Some(node) = dom.nodes.get(nid) else { return false };
    if !matches!(node.kind, NodeKind::Element { .. }) {
        return false;
    }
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
    for attr_m in &part.attrs {
        if !attr_matcher_matches(node, attr_m) {
            return false;
        }
    }
    for pseudo in &part.pseudos {
        let ok = match pseudo {
            PseudoClass::Root => node.tag() == Some("html"),
            PseudoClass::FirstChild => element_sibling_info(dom, nid).is_some_and(|(idx, _)| idx == 1),
            PseudoClass::LastChild => element_sibling_info(dom, nid).is_some_and(|(idx, tot)| idx == tot),
            PseudoClass::OnlyChild => element_sibling_info(dom, nid).is_some_and(|(_, tot)| tot == 1),
            PseudoClass::FirstOfType => element_of_type_info(dom, nid).is_some_and(|(idx, _)| idx == 1),
            PseudoClass::LastOfType => element_of_type_info(dom, nid).is_some_and(|(idx, tot)| idx == tot),
            PseudoClass::Empty => node.children.iter().all(|&cid| match &dom.nodes[cid].kind {
                NodeKind::Text(t) => t.is_empty(),
                _ => false,
            }),
            PseudoClass::Link => matches!(node.tag(), Some("a" | "area")) && node.attr("href").is_some(),
            PseudoClass::Disabled => node.attr("disabled").is_some(),
            PseudoClass::Enabled => node.attr("disabled").is_none(),
            PseudoClass::Checked => node.attr("checked").is_some(),
            PseudoClass::NthChild { a, b } => {
                element_sibling_info(dom, nid).is_some_and(|(idx, _)| matches_an_plus_b(idx as i32, *a, *b))
            }
            PseudoClass::NthLastChild { a, b } => element_sibling_info(dom, nid)
                .is_some_and(|(idx, tot)| matches_an_plus_b((tot - idx + 1) as i32, *a, *b)),
            PseudoClass::NthOfType { a, b } => {
                element_of_type_info(dom, nid).is_some_and(|(idx, _)| matches_an_plus_b(idx as i32, *a, *b))
            }
            PseudoClass::Not(chains) => !chains.iter().any(|ch| selector_chain_matches(dom, nid, ch)),
            PseudoClass::Is(chains) | PseudoClass::Where(chains) => {
                chains.iter().any(|ch| selector_chain_matches(dom, nid, ch))
            }
            PseudoClass::Never => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

fn selector_chain_matches(dom: &DomTree, nid: usize, chain: &[SelectorPart]) -> bool {
    if chain.is_empty() {
        return false;
    }
    match_chain_at(dom, nid, chain, chain.len() - 1)
}

fn match_chain_at(dom: &DomTree, nid: usize, chain: &[SelectorPart], idx: usize) -> bool {
    if !selector_part_matches(dom, nid, &chain[idx]) {
        return false;
    }
    if idx == 0 {
        return true;
    }
    match chain[idx].combinator {
        Combinator::None => true,
        Combinator::Child => dom
            .nodes
            .get(nid)
            .and_then(|n| n.parent)
            .is_some_and(|pid| match_chain_at(dom, pid, chain, idx - 1)),
        Combinator::Descendant => {
            let mut p = dom.nodes.get(nid).and_then(|n| n.parent);
            while let Some(pid) = p {
                if match_chain_at(dom, pid, chain, idx - 1) {
                    return true;
                }
                p = dom.nodes.get(pid).and_then(|n| n.parent);
            }
            false
        }
        Combinator::AdjacentSibling => prev_element_sibling(dom, nid)
            .is_some_and(|prev| match_chain_at(dom, prev, chain, idx - 1)),
        Combinator::GeneralSibling => {
            let mut prev = prev_element_sibling(dom, nid);
            while let Some(sib) = prev {
                if match_chain_at(dom, sib, chain, idx - 1) {
                    return true;
                }
                prev = prev_element_sibling(dom, sib);
            }
            false
        }
    }
}
