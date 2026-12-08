// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **`atlas-css`** — Standards CSS3 Parser (`cssparser`), Built-in `ua.css`, Full Selector Engine
//! (`*`, tag, `.class`, `#id`, `[attr]`, `' '`, `>`, `+`, `~`, `:hover/:focus/:active/:link/:visited`,
//! `:checked/:disabled/:first-child/:last-child/:nth-child(an+b)/:not(...)`, `::before`/`::after`),
//! Cascade + Specificity + `!important`, Inheritance, CSS Variables (`--prop` + nested `var()`),
//! `calc(...)` Math, `@media` Queries, Gradients, Shadows, and `querySelector`/`querySelectorAll`!

use std::collections::BTreeMap;

use atlas_html::{Document, NodeId, NodeKind};
use cssparser::{Parser, ParserInput, Token};

/// Complete standards User-Agent stylesheet (preserves white `#FFFFFF` page ground & `#000000` ink!).
pub const UA_CSS: &str = r#"
head, title, meta, link, style, script, noscript, template, source, param { display: none !important; }
html { display: block; background-color: transparent; color: #000000; font-size: 16px; line-height: 1.45; }
body { display: block; margin: 8px; background-color: transparent; }
div, section, article, main, header, footer, nav, aside, figure, figcaption, form, fieldset, details, summary, address { display: block; }
h1 { display: block; font-size: 32px; font-weight: 700; margin-top: 16px; margin-bottom: 12px; line-height: 1.2; }
h2 { display: block; font-size: 24px; font-weight: 700; margin-top: 14px; margin-bottom: 10px; line-height: 1.25; }
h3 { display: block; font-size: 19px; font-weight: 700; margin-top: 12px; margin-bottom: 8px; line-height: 1.3; }
h4 { display: block; font-size: 16px; font-weight: 700; margin-top: 10px; margin-bottom: 6px; }
h5 { display: block; font-size: 14px; font-weight: 700; margin-top: 8px; margin-bottom: 4px; }
h6 { display: block; font-size: 12px; font-weight: 700; margin-top: 8px; margin-bottom: 4px; }
p { display: block; margin-top: 8px; margin-bottom: 8px; }
blockquote { display: block; margin: 10px 24px; padding-left: 12px; border-left-width: 3px; border-left-color: #cbd5e1; color: #334155; }
pre { display: block; font-family: monospace; background-color: #f1f5f9; padding: 10px; border-radius: 6px; margin: 8px 0; overflow: auto; }
code { display: inline; font-family: monospace; font-size: 14px; }
ul, ol { display: block; margin-top: 8px; margin-bottom: 8px; padding-left: 24px; }
li { display: block; margin-top: 3px; margin-bottom: 3px; }
a { display: inline; color: #1a0dab; text-decoration: underline; }
a:visited { color: #681da8; }
b, strong { display: inline; font-weight: 700; }
i, em { display: inline; }
span, small, label, abbr, cite, mark, time, sub, sup { display: inline; }
small { font-size: 13px; }
hr { display: block; height: 1px; background-color: #cbd5e1; margin: 12px 0; }
table { display: table; border-collapse: collapse; margin: 6px 0; }
thead, tbody, tfoot { display: block; }
tr { display: table-row; }
td, th { display: table-cell; padding: 3px 6px; }
th { font-weight: 700; }
img, svg { display: inline-block; }
input, textarea, select { display: inline-block; padding: 6px 10px; border-width: 1px; border-color: #94a3b8; border-radius: 4px; background-color: #ffffff; color: #111827; font-size: 14px; }
button { display: inline-block; padding: 6px 14px; border-width: 1px; border-color: #cbd5e1; border-radius: 6px; background-color: #f1f5f9; color: #111827; font-size: 14px; font-weight: 500; }
center { display: block; text-align: center; }
"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const TRANSPARENT: Self = Self { r: 0, g: 0, b: 0, a: 0 };
    pub const BLACK: Self = Self { r: 0, g: 0, b: 0, a: 255 };
    pub const WHITE: Self = Self { r: 255, g: 255, b: 255, a: 255 };

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    pub fn to_css_string(self) -> String {
        if self.a == 255 {
            format!("rgb({}, {}, {})", self.r, self.g, self.b)
        } else {
            format!("rgba({}, {}, {}, {:.2})", self.r, self.g, self.b, self.a as f32 / 255.0)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GradientStop {
    pub color: Color,
    pub pos: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BackgroundImage {
    None,
    LinearGradient { angle_deg: f32, stops: Vec<GradientStop> },
    RadialGradient { stops: Vec<GradientStop> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShadow {
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Display {
    Block,
    Inline,
    InlineBlock,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    Table,
    TableRow,
    TableCell,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Static,
    Relative,
    Absolute,
    Fixed,
    Sticky,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoxSizing {
    ContentBox,
    BorderBox,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexDirection {
    Row,
    RowReverse,
    Column,
    ColumnReverse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexWrap {
    NoWrap,
    Wrap,
    WrapReverse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JustifyContent {
    FlexStart,
    FlexEnd,
    Center,
    SpaceBetween,
    SpaceAround,
    SpaceEvenly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlignItems {
    Stretch,
    FlexStart,
    FlexEnd,
    Center,
    Baseline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overflow {
    Visible,
    Hidden,
    Scroll,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextDecoration {
    None,
    Underline,
    LineThrough,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Auto,
    Px(f32),
    Pct(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum GridTrack {
    Px(f32),
    Pct(f32),
    Fr(f32),
    Auto,
    MinMax(Box<GridTrack>, Box<GridTrack>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaContext {
    pub viewport_w: f32,
    pub viewport_h: f32,
    pub prefers_dark: bool,
}

impl Default for MediaContext {
    fn default() -> Self {
        Self {
            viewport_w: 1280.0,
            viewport_h: 800.0,
            prefers_dark: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ComputedStyle {
    pub display: Display,
    pub position: Position,
    pub box_sizing: BoxSizing,
    pub visibility_hidden: bool,
    pub opacity: f32,
    pub z_index: i32,
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,

    pub width: Length,
    pub height: Length,
    pub min_width: Length,
    pub max_width: Length,
    pub min_height: Length,
    pub max_height: Length,

    pub top: Length,
    pub right: Length,
    pub bottom: Length,
    pub left: Length,

    pub margin_top: f32,
    pub margin_right: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub margin_left_auto: bool,
    pub margin_right_auto: bool,

    pub padding_top: f32,
    pub padding_right: f32,
    pub padding_bottom: f32,
    pub padding_left: f32,

    pub border_top_width: f32,
    pub border_right_width: f32,
    pub border_bottom_width: f32,
    pub border_left_width: f32,
    pub border_color: Color,
    pub border_radius: f32,

    pub background_color: Color,
    pub background_image: BackgroundImage,
    pub box_shadow: Option<BoxShadow>,

    pub color: Color,
    pub font_size: f32,
    pub font_weight: u16,
    pub font_monospace: bool,
    pub line_height: f32,
    pub text_align: TextAlign,
    pub text_decoration: TextDecoration,

    // Flexbox
    pub flex_direction: FlexDirection,
    pub flex_wrap: FlexWrap,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
    pub align_self: Option<AlignItems>,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: Length,
    pub row_gap: f32,
    pub column_gap: f32,

    // CSS Grid
    pub grid_template_columns: Vec<GridTrack>,
    pub grid_template_rows: Vec<GridTrack>,
    pub grid_column_start: Option<i16>,
    pub grid_column_end: Option<i16>,
    pub grid_row_start: Option<i16>,
    pub grid_row_end: Option<i16>,

    // Pseudo-elements & CSS Custom Properties (`--var`)
    pub before_content: Option<String>,
    pub after_content: Option<String>,
    pub custom_props: BTreeMap<String, String>,
    pub raw_props: BTreeMap<String, String>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            display: Display::Inline,
            position: Position::Static,
            box_sizing: BoxSizing::ContentBox,
            visibility_hidden: false,
            opacity: 1.0,
            z_index: 0,
            overflow_x: Overflow::Visible,
            overflow_y: Overflow::Visible,
            width: Length::Auto,
            height: Length::Auto,
            min_width: Length::Auto,
            max_width: Length::Auto,
            min_height: Length::Auto,
            max_height: Length::Auto,
            top: Length::Auto,
            right: Length::Auto,
            bottom: Length::Auto,
            left: Length::Auto,
            margin_top: 0.0,
            margin_right: 0.0,
            margin_bottom: 0.0,
            margin_left: 0.0,
            margin_left_auto: false,
            margin_right_auto: false,
            padding_top: 0.0,
            padding_right: 0.0,
            padding_bottom: 0.0,
            padding_left: 0.0,
            border_top_width: 0.0,
            border_right_width: 0.0,
            border_bottom_width: 0.0,
            border_left_width: 0.0,
            border_color: Color::rgb(203, 213, 225),
            border_radius: 0.0,
            background_color: Color::TRANSPARENT,
            background_image: BackgroundImage::None,
            box_shadow: None,
            color: Color::BLACK,
            font_size: 16.0,
            font_weight: 400,
            font_monospace: false,
            line_height: 1.45,
            text_align: TextAlign::Left,
            text_decoration: TextDecoration::None,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            justify_content: JustifyContent::FlexStart,
            align_items: AlignItems::Stretch,
            align_self: None,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Length::Auto,
            row_gap: 0.0,
            column_gap: 0.0,
            grid_template_columns: Vec::new(),
            grid_template_rows: Vec::new(),
            grid_column_start: None,
            grid_column_end: None,
            grid_row_start: None,
            grid_row_end: None,
            before_content: None,
            after_content: None,
            custom_props: BTreeMap::new(),
            raw_props: BTreeMap::new(),
        }
    }
}

impl ComputedStyle {
    pub fn inherit_from(parent: &Self) -> Self {
        Self {
            color: parent.color,
            font_size: parent.font_size,
            font_weight: parent.font_weight,
            font_monospace: parent.font_monospace,
            line_height: parent.line_height,
            text_align: parent.text_align,
            visibility_hidden: parent.visibility_hidden,
            custom_props: parent.custom_props.clone(),
            ..Self::default()
        }
    }

    pub fn get_property_value(&self, prop: &str) -> String {
        let p = prop.trim().to_ascii_lowercase();
        if p.starts_with("--") {
            return self.custom_props.get(&p).cloned().unwrap_or_default();
        }
        match p.as_str() {
            "color" => self.color.to_css_string(),
            "background-color" | "background" => self.background_color.to_css_string(),
            "font-size" => format!("{}px", self.font_size),
            "display" => format!("{:?}", self.display).to_ascii_lowercase(),
            "opacity" => format!("{}", self.opacity),
            _ => self.raw_props.get(&p).cloned().unwrap_or_default(),
        }
    }
}

/// Resolved computed styles for every `NodeId` in a `Document`.
#[derive(Clone, Debug, Default)]
pub struct StyleTree {
    pub styles: Vec<ComputedStyle>,
}

impl StyleTree {
    pub fn get(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.styles.get(id)
    }
}

// =============================================================================
// CSS3 SELECTOR AST, SPECIFICITY & MATCHING
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Specificity(pub u8, pub u16, pub u16, pub u16); // (inline, #id, .class/attr/pseudo, tag)

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttrOp {
    Exists,
    Exact(String),
    Prefix(String),
    Suffix(String),
    Contains(String),
    Word(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PseudoClass {
    Hover,
    Focus,
    Active,
    Link,
    Visited,
    Checked,
    Disabled,
    FirstChild,
    LastChild,
    NthChild(i32, i32), // a*n + b
    Not(Box<CompoundSelector>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PseudoElement {
    Before,
    After,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompoundSelector {
    pub universal: bool,
    pub tag: Option<String>,
    pub id: Option<String>,
    pub classes: Vec<String>,
    pub attrs: Vec<(String, AttrOp)>,
    pub pseudos: Vec<PseudoClass>,
    pub pseudo_el: Option<PseudoElement>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combinator {
    Descendant,      // ' '
    Child,           // '>'
    AdjacentSibling, // '+'
    GeneralSibling,  // '~'
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComplexSelector {
    pub parts: Vec<(Option<Combinator>, CompoundSelector)>,
    pub specificity: Specificity,
    pub pseudo_el: Option<PseudoElement>,
}

#[derive(Clone, Debug)]
pub struct Declaration {
    pub property: String,
    pub value: String,
    pub important: bool,
}

#[derive(Clone, Debug)]
pub struct CssRule {
    pub selectors: Vec<ComplexSelector>,
    pub declarations: Vec<Declaration>,
    pub is_ua: bool,
    pub order: usize,
}

pub fn parse_selector_list(input: &str) -> Vec<ComplexSelector> {
    let mut out = Vec::new();
    for raw in split_top_level(input, ',') {
        if let Some(sel) = parse_complex_selector(raw.trim()) {
            out.push(sel);
        }
    }
    out
}

fn split_top_level(s: &str, delim: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth_p = 0i32;
    let mut depth_b = 0i32;
    let mut in_q: Option<char> = None;
    let mut start = 0usize;
    for (i, ch) in s.char_indices() {
        if let Some(q) = in_q {
            if ch == q {
                in_q = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_q = Some(ch),
            '(' => depth_p += 1,
            ')' => depth_p = (depth_p - 1).max(0),
            '[' => depth_b += 1,
            ']' => depth_b = (depth_b - 1).max(0),
            c if c == delim && depth_p == 0 && depth_b == 0 => {
                out.push(&s[start..i]);
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

fn parse_complex_selector(s: &str) -> Option<ComplexSelector> {
    if s.is_empty() {
        return None;
    }
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut parts: Vec<(Option<Combinator>, CompoundSelector)> = Vec::new();
    let mut next_comb: Option<Combinator> = None;

    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        let mut depth_p = 0i32;
        let mut depth_b = 0i32;
        let mut in_q: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = in_q {
                if b == q {
                    in_q = None;
                }
                i += 1;
                continue;
            }
            match b {
                b'"' | b'\'' => {
                    in_q = Some(b);
                    i += 1;
                }
                b'(' => {
                    depth_p += 1;
                    i += 1;
                }
                b')' => {
                    depth_p = (depth_p - 1).max(0);
                    i += 1;
                }
                b'[' => {
                    depth_b += 1;
                    i += 1;
                }
                b']' => {
                    depth_b = (depth_b - 1).max(0);
                    i += 1;
                }
                b' ' | b'\t' | b'\n' | b'\r' | b'>' | b'+' | b'~' if depth_p == 0 && depth_b == 0 => {
                    break;
                }
                _ => i += 1,
            }
        }
        let tok = &s[start..i];
        if !tok.is_empty() {
            let comp = parse_compound_selector(tok)?;
            parts.push((next_comb.take(), comp));
        }
        let mut saw_ws = false;
        let mut explicit: Option<Combinator> = None;
        while i < bytes.len() {
            match bytes[i] {
                b' ' | b'\t' | b'\n' | b'\r' => {
                    saw_ws = true;
                    i += 1;
                }
                b'>' => {
                    explicit = Some(Combinator::Child);
                    i += 1;
                }
                b'+' => {
                    explicit = Some(Combinator::AdjacentSibling);
                    i += 1;
                }
                b'~' => {
                    explicit = Some(Combinator::GeneralSibling);
                    i += 1;
                }
                _ => break,
            }
        }
        if i < bytes.len() {
            next_comb = explicit.or(if saw_ws { Some(Combinator::Descendant) } else { None });
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut ids = 0u16;
    let mut cls = 0u16;
    let mut tags = 0u16;
    for (_, c) in &parts {
        add_compound_specificity(c, &mut ids, &mut cls, &mut tags);
    }
    let pseudo_el = parts.last().and_then(|(_, c)| c.pseudo_el);
    Some(ComplexSelector {
        parts,
        specificity: Specificity(0, ids, cls, tags),
        pseudo_el,
    })
}

fn add_compound_specificity(c: &CompoundSelector, ids: &mut u16, cls: &mut u16, tags: &mut u16) {
    if c.id.is_some() {
        *ids = ids.saturating_add(1);
    }
    *cls = cls
        .saturating_add(c.classes.len() as u16)
        .saturating_add(c.attrs.len() as u16);
    for p in &c.pseudos {
        match p {
            PseudoClass::Not(inner) => add_compound_specificity(inner, ids, cls, tags),
            _ => *cls = cls.saturating_add(1),
        }
    }
    if c.tag.is_some() {
        *tags = tags.saturating_add(1);
    }
    if c.pseudo_el.is_some() {
        *tags = tags.saturating_add(1);
    }
}

fn parse_compound_selector(s: &str) -> Option<CompoundSelector> {
    let mut c = CompoundSelector::default();
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'*' => {
                c.universal = true;
                i += 1;
            }
            b'#' => {
                i += 1;
                let st = i;
                while i < b.len() && !matches!(b[i], b'.' | b'#' | b'[' | b':') {
                    i += 1;
                }
                if i > st {
                    c.id = Some(s[st..i].to_string());
                }
            }
            b'.' => {
                i += 1;
                let st = i;
                while i < b.len() && !matches!(b[i], b'.' | b'#' | b'[' | b':') {
                    i += 1;
                }
                if i > st {
                    c.classes.push(s[st..i].to_string());
                }
            }
            b'[' => {
                i += 1;
                let st = i;
                while i < b.len() && b[i] != b']' {
                    i += 1;
                }
                let inner = s[st..i].trim();
                if i < b.len() {
                    i += 1;
                }
                if let Some((attr_name, op)) = parse_attr_selector(inner) {
                    c.attrs.push((attr_name, op));
                }
            }
            b':' => {
                let double = i + 1 < b.len() && b[i + 1] == b':';
                i += if double { 2 } else { 1 };
                let st = i;
                let mut depth = 0i32;
                while i < b.len() {
                    if b[i] == b'(' {
                        depth += 1;
                    } else if b[i] == b')' {
                        depth -= 1;
                        i += 1;
                        if depth <= 0 {
                            break;
                        }
                        continue;
                    } else if depth == 0 && matches!(b[i], b'.' | b'#' | b'[' | b':') {
                        break;
                    }
                    i += 1;
                }
                let raw_p = s[st..i].trim();
                let low = raw_p.to_ascii_lowercase();
                if low == "before" {
                    c.pseudo_el = Some(PseudoElement::Before);
                } else if low == "after" {
                    c.pseudo_el = Some(PseudoElement::After);
                } else if let Some(pc) = parse_pseudo_class(raw_p) {
                    c.pseudos.push(pc);
                }
            }
            _ => {
                let st = i;
                while i < b.len() && !matches!(b[i], b'.' | b'#' | b'[' | b':') {
                    i += 1;
                }
                if i > st {
                    c.tag = Some(s[st..i].to_ascii_lowercase());
                }
            }
        }
    }
    Some(c)
}

fn parse_attr_selector(inner: &str) -> Option<(String, AttrOp)> {
    for (sym, ctor) in [
        ("^=", 1u8),
        ("$=", 2u8),
        ("*=", 3u8),
        ("~=", 4u8),
        ("=", 0u8),
    ] {
        if let Some((k, v)) = inner.split_once(sym) {
            let key = k.trim().to_ascii_lowercase();
            let val = v
                .trim()
                .trim_matches('"')
                .trim_matches('\'')
                .to_string();
            let op = match ctor {
                1 => AttrOp::Prefix(val),
                2 => AttrOp::Suffix(val),
                3 => AttrOp::Contains(val),
                4 => AttrOp::Word(val),
                _ => AttrOp::Exact(val),
            };
            return Some((key, op));
        }
    }
    if !inner.is_empty() {
        Some((inner.to_ascii_lowercase(), AttrOp::Exists))
    } else {
        None
    }
}

fn parse_pseudo_class(raw: &str) -> Option<PseudoClass> {
    let low = raw.trim().to_ascii_lowercase();
    match low.as_str() {
        "hover" => Some(PseudoClass::Hover),
        "focus" | "focus-visible" => Some(PseudoClass::Focus),
        "active" => Some(PseudoClass::Active),
        "link" => Some(PseudoClass::Link),
        "visited" => Some(PseudoClass::Visited),
        "checked" => Some(PseudoClass::Checked),
        "disabled" => Some(PseudoClass::Disabled),
        "first-child" | "first-of-type" => Some(PseudoClass::FirstChild),
        "last-child" | "last-of-type" => Some(PseudoClass::LastChild),
        _ if low.starts_with("nth-child(") && low.ends_with(')') => {
            let arg = &low[10..low.len() - 1].trim();
            parse_an_plus_b(arg).map(|(a, b)| PseudoClass::NthChild(a, b))
        }
        _ if low.starts_with("not(") && low.ends_with(')') => {
            let arg = raw.trim()[4..raw.trim().len() - 1].trim();
            parse_compound_selector(arg).map(|c| PseudoClass::Not(Box::new(c)))
        }
        _ => None,
    }
}

fn parse_an_plus_b(s: &str) -> Option<(i32, i32)> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if clean == "odd" {
        return Some((2, 1));
    }
    if clean == "even" {
        return Some((2, 0));
    }
    if let Ok(b) = clean.parse::<i32>() {
        return Some((0, b));
    }
    if let Some((a_part, b_part)) = clean.split_once('n') {
        let a = match a_part {
            "" | "+" => 1,
            "-" => -1,
            other => other.parse::<i32>().ok()?,
        };
        let b = if b_part.is_empty() {
            0
        } else {
            b_part.parse::<i32>().ok()?
        };
        return Some((a, b));
    }
    None
}

pub fn match_complex_selector(doc: &Document, node_id: NodeId, sel: &ComplexSelector) -> bool {
    let Some((_, last)) = sel.parts.last() else {
        return false;
    };
    if !match_compound(doc, node_id, last) {
        return false;
    }
    match_parts_rev(doc, node_id, &sel.parts, sel.parts.len() - 1)
}

fn match_parts_rev(
    doc: &Document,
    cur: NodeId,
    parts: &[(Option<Combinator>, CompoundSelector)],
    idx: usize,
) -> bool {
    if idx == 0 {
        return true;
    }
    let comb = parts[idx].0.unwrap_or(Combinator::Descendant);
    let target = &parts[idx - 1].1;
    match comb {
        Combinator::Child => {
            let Some(p) = doc.node(cur).and_then(|n| n.parent) else {
                return false;
            };
            match_compound(doc, p, target) && match_parts_rev(doc, p, parts, idx - 1)
        }
        Combinator::Descendant => {
            let mut p = doc.node(cur).and_then(|n| n.parent);
            while let Some(pid) = p {
                if match_compound(doc, pid, target) && match_parts_rev(doc, pid, parts, idx - 1) {
                    return true;
                }
                p = doc.node(pid).and_then(|n| n.parent);
            }
            false
        }
        Combinator::AdjacentSibling => {
            if let Some(prev) = prev_element_sibling(doc, cur) {
                match_compound(doc, prev, target) && match_parts_rev(doc, prev, parts, idx - 1)
            } else {
                false
            }
        }
        Combinator::GeneralSibling => {
            let mut prev = prev_element_sibling(doc, cur);
            while let Some(sib) = prev {
                if match_compound(doc, sib, target) && match_parts_rev(doc, sib, parts, idx - 1) {
                    return true;
                }
                prev = prev_element_sibling(doc, sib);
            }
            false
        }
    }
}

fn prev_element_sibling(doc: &Document, id: NodeId) -> Option<NodeId> {
    let p = doc.node(id)?.parent?;
    let siblings = &doc.node(p)?.children;
    let pos = siblings.iter().position(|&c| c == id)?;
    siblings[..pos]
        .iter()
        .rev()
        .copied()
        .find(|&c| doc.node(c).is_some_and(|n| n.is_element()))
}

fn element_index_in_parent(doc: &Document, id: NodeId) -> Option<(usize, usize)> {
    let p = doc.node(id)?.parent?;
    let elems: Vec<NodeId> = doc
        .node(p)?
        .children
        .iter()
        .copied()
        .filter(|&c| doc.node(c).is_some_and(|n| n.is_element()))
        .collect();
    let idx = elems.iter().position(|&c| c == id)?;
    Some((idx + 1, elems.len()))
}

fn is_ancestor_or_self(doc: &Document, target: NodeId, mut cur: Option<NodeId>) -> bool {
    while let Some(id) = cur {
        if id == target {
            return true;
        }
        cur = doc.node(id).and_then(|n| n.parent);
    }
    false
}

fn match_compound(doc: &Document, id: NodeId, comp: &CompoundSelector) -> bool {
    let Some(node) = doc.node(id) else {
        return false;
    };
    let NodeKind::Element { tag, checked, .. } = &node.kind else {
        return false;
    };
    if let Some(t) = &comp.tag
        && tag != t
    {
        return false;
    }
    if let Some(want_id) = &comp.id
        && node.id_attr() != Some(want_id.as_str())
    {
        return false;
    }
    for cls in &comp.classes {
        if !node.has_class(cls) {
            return false;
        }
    }
    for (k, op) in &comp.attrs {
        let Some(val) = node.attr(k) else {
            return false;
        };
        let ok = match op {
            AttrOp::Exists => true,
            AttrOp::Exact(w) => val == w,
            AttrOp::Prefix(w) => val.starts_with(w.as_str()),
            AttrOp::Suffix(w) => val.ends_with(w.as_str()),
            AttrOp::Contains(w) => val.contains(w.as_str()),
            AttrOp::Word(w) => val.split_whitespace().any(|tok| tok == w),
        };
        if !ok {
            return false;
        }
    }
    for pc in &comp.pseudos {
        let ok = match pc {
            PseudoClass::Hover => is_ancestor_or_self(doc, id, doc.hovered_node),
            PseudoClass::Focus => doc.focused_node == Some(id),
            PseudoClass::Active => is_ancestor_or_self(doc, id, doc.active_node),
            PseudoClass::Link => tag == "a" && node.attr("href").is_some(),
            PseudoClass::Visited => false,
            PseudoClass::Checked => *checked,
            PseudoClass::Disabled => node.attr("disabled").is_some(),
            PseudoClass::FirstChild => element_index_in_parent(doc, id).is_some_and(|(idx, _)| idx == 1),
            PseudoClass::LastChild => element_index_in_parent(doc, id).is_some_and(|(idx, len)| idx == len),
            PseudoClass::NthChild(a, b) => element_index_in_parent(doc, id).is_some_and(|(idx, _)| {
                let n = idx as i32;
                if *a == 0 {
                    n == *b
                } else {
                    let diff = n - *b;
                    diff % *a == 0 && diff / *a >= 0
                }
            }),
            PseudoClass::Not(inner) => !match_compound(doc, id, inner),
        };
        if !ok {
            return false;
        }
    }
    true
}

/// Real CSS selector query (`document.querySelector` / `el.querySelector`).
pub fn query_selector(doc: &Document, scope: NodeId, selector: &str) -> Option<NodeId> {
    let sels = parse_selector_list(selector);
    if sels.is_empty() {
        return None;
    }
    let mut stack = Vec::new();
    if let Some(n) = doc.node(scope) {
        for &c in n.children.iter().rev() {
            stack.push(c);
        }
    }
    while let Some(id) = stack.pop() {
        if sels.iter().any(|s| match_complex_selector(doc, id, s)) {
            return Some(id);
        }
        if let Some(n) = doc.node(id) {
            for &c in n.children.iter().rev() {
                stack.push(c);
            }
        }
    }
    None
}

/// Real CSS selector query (`document.querySelectorAll` / `el.querySelectorAll`).
pub fn query_selector_all(doc: &Document, scope: NodeId, selector: &str) -> Vec<NodeId> {
    let sels = parse_selector_list(selector);
    if sels.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut stack = Vec::new();
    if let Some(n) = doc.node(scope) {
        for &c in n.children.iter().rev() {
            stack.push(c);
        }
    }
    while let Some(id) = stack.pop() {
        if sels.iter().any(|s| match_complex_selector(doc, id, s)) {
            out.push(id);
        }
        if let Some(n) = doc.node(id) {
            for &c in n.children.iter().rev() {
                stack.push(c);
            }
        }
    }
    out
}

// =============================================================================
// CSS3 STYLESHEET PARSER (`cssparser` TOKENIZER + `@media` + `@import` EXTRACTOR)
// =============================================================================

/// Extracts `@import url(...)` / `@import "..."` URLs from a stylesheet.
pub fn extract_css_imports(css: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut input = ParserInput::new(css);
    let mut p = Parser::new(&mut input);
    while let Ok(tok) = p.next() {
        if let Token::AtKeyword(kw) = tok
            && kw.eq_ignore_ascii_case("import")
        {
            while let Ok(t2) = p.next() {
                match t2 {
                    Token::QuotedString(s) | Token::UnquotedUrl(s) => {
                        out.push(s.to_string());
                        break;
                    }
                    Token::Function(f) if f.eq_ignore_ascii_case("url") => {
                        let _ = p.parse_nested_block(|sub| -> Result<(), cssparser::ParseError<'_, ()>> {
                            if let Ok(Token::QuotedString(u)) = sub.next() {
                                out.push(u.to_string());
                            }
                            Ok(())
                        });
                        break;
                    }
                    Token::Semicolon => break,
                    _ => {}
                }
            }
        }
    }
    out
}

pub fn parse_stylesheet(css: &str, media: &MediaContext, is_ua: bool, order_start: usize) -> Vec<CssRule> {
    let stripped = strip_css_comments(css);
    let mut rules = Vec::new();
    let mut order = order_start;
    parse_rule_block(&stripped, media, is_ua, &mut order, &mut rules);
    rules
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let b = css.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else {
            // Preserve valid UTF-8 chars cleanly
            if let Some(ch) = css[i..].chars().next() {
                out.push(ch);
                i += ch.len_utf8();
            } else {
                break;
            }
        }
    }
    out
}

fn parse_rule_block(
    s: &str,
    media: &MediaContext,
    is_ua: bool,
    order: &mut usize,
    out: &mut Vec<CssRule>,
) {
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let header_start = i;
        let mut in_q: Option<u8> = None;
        while i < bytes.len() {
            let b = bytes[i];
            if let Some(q) = in_q {
                if b == q {
                    in_q = None;
                }
                i += 1;
                continue;
            }
            if b == b'"' || b == b'\'' {
                in_q = Some(b);
                i += 1;
                continue;
            }
            if b == b'{' || b == b';' {
                break;
            }
            i += 1;
        }
        let header = s[header_start..i].trim();
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b';' {
            i += 1;
            continue;
        }
        // Matching `{ ... }` block
        i += 1;
        let body_start = i;
        let mut depth = 1i32;
        in_q = None;
        while i < bytes.len() && depth > 0 {
            let b = bytes[i];
            if let Some(q) = in_q {
                if b == q {
                    in_q = None;
                }
                i += 1;
                continue;
            }
            match b {
                b'"' | b'\'' => in_q = Some(b),
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            i += 1;
        }
        let body = &s[body_start..i.saturating_sub(1)];
        if header.starts_with('@') {
            let h_low = header.to_ascii_lowercase();
            if let Some(mq) = h_low.strip_prefix("@media") {
                if eval_media_query(mq.trim(), media) {
                    parse_rule_block(body, media, is_ua, order, out);
                }
            } else if h_low.starts_with("@supports") || h_low.starts_with("@layer") {
                parse_rule_block(body, media, is_ua, order, out);
            }
        } else if !header.is_empty() {
            let selectors = parse_selector_list(header);
            let declarations = parse_declarations(body);
            if !selectors.is_empty() && !declarations.is_empty() {
                *order += 1;
                out.push(CssRule {
                    selectors,
                    declarations,
                    is_ua,
                    order: *order,
                });
            }
        }
    }
}

pub fn eval_media_query(q: &str, media: &MediaContext) -> bool {
    if q.is_empty() || q == "all" || q == "screen" {
        return true;
    }
    if q.contains("print") && !q.contains("screen") && !q.contains("not print") {
        return false;
    }
    // Check all `(feature: value)` expressions joined by `and`
    for seg in q.split(',') {
        let mut seg_ok = true;
        let low = seg.trim().to_ascii_lowercase();
        if low.starts_with("print") {
            seg_ok = false;
        }
        let mut pos = 0usize;
        while let Some(open) = low[pos..].find('(') {
            let start = pos + open + 1;
            let Some(close) = low[start..].find(')') else {
                break;
            };
            let expr = low[start..start + close].trim();
            pos = start + close + 1;
            if let Some((k, v)) = expr.split_once(':') {
                let key = k.trim();
                let val = v.trim();
                match key {
                    "min-width" => {
                        if let Some(px) = parse_px_only(val)
                            && media.viewport_w < px
                        {
                            seg_ok = false;
                        }
                    }
                    "max-width" => {
                        if let Some(px) = parse_px_only(val)
                            && media.viewport_w > px
                        {
                            seg_ok = false;
                        }
                    }
                    "min-height" => {
                        if let Some(px) = parse_px_only(val)
                            && media.viewport_h < px
                        {
                            seg_ok = false;
                        }
                    }
                    "max-height" => {
                        if let Some(px) = parse_px_only(val)
                            && media.viewport_h > px
                        {
                            seg_ok = false;
                        }
                    }
                    "prefers-color-scheme"
                        if (val == "dark" && !media.prefers_dark)
                            || (val == "light" && media.prefers_dark) =>
                    {
                        seg_ok = false;
                    }
                    _ => {}
                }
            }
        }
        if seg_ok {
            return true;
        }
    }
    false
}

pub fn parse_declarations(body: &str) -> Vec<Declaration> {
    let mut out = Vec::new();
    for part in split_top_level(body, ';') {
        let trimmed = part.trim();
        let Some((prop, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let p = prop.trim();
        if p.is_empty() {
            continue;
        }
        let mut v = raw_val.trim();
        let mut important = false;
        if let Some(idx) = v.to_ascii_lowercase().rfind("!important") {
            important = true;
            v = v[..idx].trim();
        }
        let prop_name = if p.starts_with("--") {
            p.to_string()
        } else {
            p.to_ascii_lowercase()
        };
        out.push(Declaration {
            property: prop_name,
            value: v.to_string(),
            important,
        });
    }
    out
}

// =============================================================================
// CASCADE, SPECIFICITY, CSS VARIABLES (`var()`), `calc()` & COMPUTED STYLE TREE
// =============================================================================

pub fn compute_styles(
    doc: &Document,
    author_stylesheets: &[String],
    media: &MediaContext,
) -> StyleTree {
    let mut rules = parse_stylesheet(UA_CSS, media, true, 0);
    let mut order = rules.len() + 1;
    for sheet in author_stylesheets {
        let mut r = parse_stylesheet(sheet, media, false, order);
        order += r.len() + 1;
        rules.append(&mut r);
    }

    let mut styles = vec![ComputedStyle::default(); doc.nodes.len()];
    let root_font = 16.0f32;
    resolve_subtree(doc, doc.root, None, &rules, media, root_font, &mut styles);
    StyleTree { styles }
}

fn resolve_subtree(
    doc: &Document,
    id: NodeId,
    parent_style: Option<&ComputedStyle>,
    rules: &[CssRule],
    media: &MediaContext,
    root_font: f32,
    out: &mut [ComputedStyle],
) {
    let mut style = match parent_style {
        Some(ps) => ComputedStyle::inherit_from(ps),
        None => ComputedStyle::default(),
    };

    if let Some(node) = doc.node(id)
        && node.is_element()
    {
        // Collect all matched declarations with cascade sort key:
        // (important, !is_ua, specificity, order)
        type CascadeKey = (bool, bool, Specificity, usize);
        let mut matched: Vec<(CascadeKey, &Declaration, Option<PseudoElement>)> = Vec::new();
        for rule in rules {
            for sel in &rule.selectors {
                if match_complex_selector(doc, id, sel) {
                    for decl in &rule.declarations {
                        matched.push((
                            (decl.important, !rule.is_ua, sel.specificity, rule.order),
                            decl,
                            sel.pseudo_el,
                        ));
                    }
                }
            }
        }
        // Inline `style="..."` has specificity (1, 0, 0, 0)
        let inline_decls = node
            .attr("style")
            .map(parse_declarations)
            .unwrap_or_default();
        for (idx, decl) in inline_decls.iter().enumerate() {
            matched.push((
                (decl.important, true, Specificity(1, 0, 0, 0), usize::MAX - 1024 + idx),
                decl,
                None,
            ));
        }

        matched.sort_by_key(|(key, _, _)| *key);

        // Pass 1: Collect CSS Custom Properties (`--var`) first so `var()` works in any declaration order!
        for (_, decl, pel) in &matched {
            if pel.is_none() && decl.property.starts_with("--") {
                style
                    .custom_props
                    .insert(decl.property.clone(), decl.value.clone());
            }
        }

        // Presentational HTML attributes (`bgcolor`, `width`, `height`, `align`, `cellpadding`)
        apply_presentational_attrs(node, &mut style);

        // Pass 2: Apply all normal & pseudo-element declarations in cascade order
        let parent_fs = parent_style.map_or(16.0, |p| p.font_size);
        for (_, decl, pel) in &matched {
            if decl.property.starts_with("--") {
                continue;
            }
            let resolved = resolve_css_vars(&decl.value, &style.custom_props, 0);
            if let Some(pe) = pel {
                if decl.property == "content" {
                    let clean = unquote_css_string(&resolved);
                    match pe {
                        PseudoElement::Before => style.before_content = Some(clean),
                        PseudoElement::After => style.after_content = Some(clean),
                    }
                }
                continue;
            }
            apply_declaration(&mut style, &decl.property, &resolved, parent_fs, root_font, media);
        }
    }

    let next_root_font = if doc.node(id).and_then(|n| n.tag_name()) == Some("html") {
        style.font_size
    } else {
        root_font
    };
    out[id] = style;

    let children = doc.node(id).map(|n| n.children.clone()).unwrap_or_default();
    let cur_clone = out[id].clone();
    for child in children {
        resolve_subtree(doc, child, Some(&cur_clone), rules, media, next_root_font, out);
    }
}

fn apply_presentational_attrs(node: &atlas_html::DomNode, style: &mut ComputedStyle) {
    if let Some(bg) = node.attr("bgcolor")
        && let Some(c) = parse_color(bg, style.color)
    {
        style.background_color = c;
    }
    if let Some(w) = node.attr("width") {
        if let Some(p) = w.strip_suffix('%').and_then(|x| x.trim().parse::<f32>().ok()) {
            style.width = Length::Pct(p);
        } else if let Ok(px) = w.trim_end_matches("px").trim().parse::<f32>() {
            style.width = Length::Px(px);
        }
    }
    if let Some(h) = node.attr("height")
        && let Ok(px) = h.trim_end_matches("px").trim().parse::<f32>()
    {
        style.height = Length::Px(px);
    }
    if let Some(al) = node.attr("align") {
        match al.to_ascii_lowercase().as_str() {
            "center" => style.text_align = TextAlign::Center,
            "right" => style.text_align = TextAlign::Right,
            _ => {}
        }
    }
}

/// Recursively resolves nested `var(--custom-prop, fallback)` expressions (up to depth 16).
pub fn resolve_css_vars(val: &str, vars: &BTreeMap<String, String>, depth: u8) -> String {
    if depth >= 16 || !val.contains("var(") {
        return val.to_string();
    }
    let mut out = String::with_capacity(val.len());
    let mut i = 0usize;
    while let Some(pos) = val[i..].find("var(") {
        out.push_str(&val[i..i + pos]);
        let start = i + pos + 4;
        let mut d = 1i32;
        let mut j = start;
        let b = val.as_bytes();
        while j < b.len() && d > 0 {
            if b[j] == b'(' {
                d += 1;
            } else if b[j] == b')' {
                d -= 1;
            }
            j += 1;
        }
        let inner = &val[start..j.saturating_sub(1)];
        let (name, fallback) = match split_first_top_level_comma(inner) {
            Some((n, fb)) => (n.trim(), Some(fb.trim())),
            None => (inner.trim(), None),
        };
        if let Some(found) = vars.get(name) {
            out.push_str(&resolve_css_vars(found, vars, depth + 1));
        } else if let Some(fb) = fallback {
            out.push_str(&resolve_css_vars(fb, vars, depth + 1));
        }
        i = j;
    }
    out.push_str(&val[i..]);
    out
}

fn split_first_top_level_comma(s: &str) -> Option<(&str, &str)> {
    let mut d = 0i32;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => d += 1,
            ')' => d = (d - 1).max(0),
            ',' if d == 0 => return Some((&s[..i], &s[i + 1..])),
            _ => {}
        }
    }
    None
}

fn unquote_css_string(s: &str) -> String {
    let t = s.trim();
    let raw = if (t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')) {
        &t[1..t.len() - 1]
    } else if t == "none" || t == "normal" {
        return String::new();
    } else {
        t
    };
    // Unescape CSS hex escapes (e.g. `\a0` -> NBSP/space, `\2022` -> bullet)
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            i += 1;
            let start = i;
            while i < chars.len() && i - start < 6 && chars[i].is_ascii_hexdigit() {
                i += 1;
            }
            if i > start {
                let hex: String = chars[start..i].iter().collect();
                if let Ok(cp) = u32::from_str_radix(&hex, 16)
                    && let Some(ch) = char::from_u32(cp)
                {
                    out.push(if ch == '\u{00A0}' { ' ' } else { ch });
                }
                if i < chars.len() && chars[i] == ' ' {
                    i += 1;
                }
            } else {
                out.push(chars[i]);
                i += 1;
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

fn apply_declaration(
    style: &mut ComputedStyle,
    prop: &str,
    val: &str,
    parent_fs: f32,
    root_fs: f32,
    media: &MediaContext,
) {
    let v = val.trim();
    style.raw_props.insert(prop.to_string(), v.to_string());
    let low = v.to_ascii_lowercase();
    let em = style.font_size;

    match prop {
        "display" => {
            style.display = match low.as_str() {
                "none" => Display::None,
                "block" | "list-item" | "flow-root" => Display::Block,
                "inline" => Display::Inline,
                "inline-block" => Display::InlineBlock,
                "flex" => Display::Flex,
                "inline-flex" => Display::InlineFlex,
                "grid" => Display::Grid,
                "inline-grid" => Display::InlineGrid,
                "table" => Display::Table,
                "table-row" => Display::TableRow,
                "table-cell" => Display::TableCell,
                _ => style.display,
            };
        }
        "position" => {
            style.position = match low.as_str() {
                "relative" => Position::Relative,
                "absolute" => Position::Absolute,
                "fixed" => Position::Fixed,
                "sticky" => Position::Sticky,
                _ => Position::Static,
            };
        }
        "box-sizing" => {
            style.box_sizing = if low == "border-box" {
                BoxSizing::BorderBox
            } else {
                BoxSizing::ContentBox
            };
        }
        "visibility" => style.visibility_hidden = low == "hidden" || low == "collapse",
        "clip" | "clip-path" => {
            if low.contains("rect(1px") || low.contains("rect(0") || low.contains("inset(50%)") {
                style.display = Display::None;
            }
        }
        "opacity" => {
            if let Ok(o) = low.parse::<f32>() {
                style.opacity = o.clamp(0.0, 1.0);
            }
        }
        "z-index" => {
            if let Ok(z) = low.parse::<i32>() {
                style.z_index = z;
            }
        }
        "overflow" => {
            let ov = parse_overflow(&low);
            style.overflow_x = ov;
            style.overflow_y = ov;
        }
        "overflow-x" => style.overflow_x = parse_overflow(&low),
        "overflow-y" => style.overflow_y = parse_overflow(&low),

        "width" => style.width = parse_length(v, em, root_fs, media, media.viewport_w),
        "height" => style.height = parse_length(v, em, root_fs, media, media.viewport_h),
        "min-width" => style.min_width = parse_length(v, em, root_fs, media, media.viewport_w),
        "max-width" => style.max_width = parse_length(v, em, root_fs, media, media.viewport_w),
        "min-height" => style.min_height = parse_length(v, em, root_fs, media, media.viewport_h),
        "max-height" => style.max_height = parse_length(v, em, root_fs, media, media.viewport_h),
        "top" => style.top = parse_length(v, em, root_fs, media, media.viewport_h),
        "right" => style.right = parse_length(v, em, root_fs, media, media.viewport_w),
        "bottom" => style.bottom = parse_length(v, em, root_fs, media, media.viewport_h),
        "left" => style.left = parse_length(v, em, root_fs, media, media.viewport_w),

        "margin" => {
            let (t, r, b, l, la, ra) = parse_four_sides_margin(v, em, root_fs, media);
            style.margin_top = t;
            style.margin_right = r;
            style.margin_bottom = b;
            style.margin_left = l;
            style.margin_left_auto = la;
            style.margin_right_auto = ra;
        }
        "margin-top" => style.margin_top = eval_px(v, em, root_fs, media, media.viewport_h).unwrap_or(0.0),
        "margin-right" => {
            style.margin_right_auto = low == "auto";
            style.margin_right = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0);
        }
        "margin-bottom" => style.margin_bottom = eval_px(v, em, root_fs, media, media.viewport_h).unwrap_or(0.0),
        "margin-left" => {
            style.margin_left_auto = low == "auto";
            style.margin_left = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0);
        }

        "padding" => {
            let (t, r, b, l) = parse_four_sides_px(v, em, root_fs, media);
            style.padding_top = t;
            style.padding_right = r;
            style.padding_bottom = b;
            style.padding_left = l;
        }
        "padding-top" => style.padding_top = eval_px(v, em, root_fs, media, media.viewport_h).unwrap_or(0.0).max(0.0),
        "padding-right" => style.padding_right = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0).max(0.0),
        "padding-bottom" => style.padding_bottom = eval_px(v, em, root_fs, media, media.viewport_h).unwrap_or(0.0).max(0.0),
        "padding-left" => style.padding_left = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0).max(0.0),

        "border" => {
            if low == "none" || low == "0" {
                style.border_top_width = 0.0;
                style.border_right_width = 0.0;
                style.border_bottom_width = 0.0;
                style.border_left_width = 0.0;
            } else {
                for tok in split_ws_parens(v) {
                    if let Some(c) = parse_color(tok, style.color) {
                        style.border_color = c;
                    } else if let Some(px) = eval_px(tok, em, root_fs, media, media.viewport_w) {
                        style.border_top_width = px;
                        style.border_right_width = px;
                        style.border_bottom_width = px;
                        style.border_left_width = px;
                    }
                }
            }
        }
        "border-width" => {
            let (t, r, b, l) = parse_four_sides_px(v, em, root_fs, media);
            style.border_top_width = t;
            style.border_right_width = r;
            style.border_bottom_width = b;
            style.border_left_width = l;
        }
        "border-top-width" => style.border_top_width = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0),
        "border-right-width" => style.border_right_width = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0),
        "border-bottom-width" => style.border_bottom_width = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0),
        "border-left-width" => style.border_left_width = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0),
        "border-color" | "border-left-color" | "border-bottom-color" => {
            if let Some(c) = parse_color(v, style.color) {
                style.border_color = c;
            }
        }
        "border-bottom" => {
            for tok in split_ws_parens(v) {
                if let Some(c) = parse_color(tok, style.color) {
                    style.border_color = c;
                } else if let Some(px) = eval_px(tok, em, root_fs, media, media.viewport_w) {
                    style.border_bottom_width = px;
                }
            }
        }
        "border-radius" => {
            if let Some(first) = split_ws_parens(v).first() {
                if first.ends_with('%') {
                    style.border_radius = 999.0;
                } else if let Some(px) = eval_px(first, em, root_fs, media, media.viewport_w) {
                    style.border_radius = px.max(0.0);
                }
            }
        }

        "background-color" => {
            if let Some(c) = parse_color(v, style.color) {
                style.background_color = c;
            }
        }
        "background" | "background-image" => {
            if let Some(grad) = parse_gradient(v, style.color) {
                style.background_image = grad;
            } else if low == "none" {
                style.background_image = BackgroundImage::None;
                if prop == "background" {
                    style.background_color = Color::TRANSPARENT;
                }
            } else if let Some(c) = parse_color(v, style.color) {
                style.background_color = c;
                style.background_image = BackgroundImage::None;
            } else {
                // Shorthand e.g. `#fff url(...) no-repeat`
                for tok in split_ws_parens(v) {
                    if let Some(c) = parse_color(tok, style.color) {
                        style.background_color = c;
                        break;
                    }
                }
            }
        }
        "box-shadow" => {
            style.box_shadow = if low == "none" {
                None
            } else {
                parse_box_shadow(v, em, root_fs, media, style.color)
            };
        }

        "color" => {
            if let Some(c) = parse_color(v, style.color) {
                style.color = c;
            }
        }
        "font-size" => {
            if let Some(px) = match low.as_str() {
                "xx-small" => Some(10.0),
                "x-small" => Some(11.0),
                "small" => Some(13.0),
                "medium" => Some(16.0),
                "large" => Some(18.0),
                "x-large" => Some(24.0),
                "xx-large" => Some(32.0),
                _ => eval_px(v, parent_fs, root_fs, media, parent_fs),
            } {
                style.font_size = px.clamp(8.0, 96.0);
            }
        }
        "font-weight" => {
            style.font_weight = match low.as_str() {
                "bold" | "bolder" => 700,
                "normal" => 400,
                "lighter" => 300,
                _ => low.parse::<u16>().unwrap_or(style.font_weight),
            };
        }
        "font-family" => {
            style.font_monospace = low.contains("mono") || low.contains("consolas") || low.contains("courier");
        }
        "line-height" => {
            if let Ok(mult) = low.parse::<f32>() {
                style.line_height = mult.clamp(0.9, 3.0);
            } else if let Some(px) = eval_px(v, em, root_fs, media, em) {
                style.line_height = (px / em.max(8.0)).clamp(0.9, 3.0);
            }
        }
        "text-align" => {
            style.text_align = match low.as_str() {
                "center" => TextAlign::Center,
                "right" | "end" => TextAlign::Right,
                "justify" => TextAlign::Justify,
                _ => TextAlign::Left,
            };
        }
        "text-decoration" => {
            style.text_decoration = if low.contains("underline") {
                TextDecoration::Underline
            } else if low.contains("line-through") {
                TextDecoration::LineThrough
            } else {
                TextDecoration::None
            };
        }

        // Flexbox
        "flex-direction" => {
            style.flex_direction = match low.as_str() {
                "column" => FlexDirection::Column,
                "column-reverse" => FlexDirection::ColumnReverse,
                "row-reverse" => FlexDirection::RowReverse,
                _ => FlexDirection::Row,
            };
        }
        "flex-wrap" => {
            style.flex_wrap = match low.as_str() {
                "wrap" => FlexWrap::Wrap,
                "wrap-reverse" => FlexWrap::WrapReverse,
                _ => FlexWrap::NoWrap,
            };
        }
        "justify-content" => {
            style.justify_content = match low.as_str() {
                "center" => JustifyContent::Center,
                "flex-end" | "end" | "right" => JustifyContent::FlexEnd,
                "space-between" => JustifyContent::SpaceBetween,
                "space-around" => JustifyContent::SpaceAround,
                "space-evenly" => JustifyContent::SpaceEvenly,
                _ => JustifyContent::FlexStart,
            };
        }
        "align-items" => style.align_items = parse_align_items(&low),
        "align-self" => style.align_self = Some(parse_align_items(&low)),
        "flex-grow" => {
            if let Ok(g) = low.parse::<f32>() {
                style.flex_grow = g.max(0.0);
            }
        }
        "flex-shrink" => {
            if let Ok(s) = low.parse::<f32>() {
                style.flex_shrink = s.max(0.0);
            }
        }
        "flex-basis" => style.flex_basis = parse_length(v, em, root_fs, media, media.viewport_w),
        "flex" => {
            let parts = split_ws_parens(v);
            if parts.len() == 1 {
                if let Ok(g) = parts[0].parse::<f32>() {
                    style.flex_grow = g.max(0.0);
                    style.flex_shrink = 1.0;
                    style.flex_basis = Length::Px(0.0);
                } else if low == "none" {
                    style.flex_grow = 0.0;
                    style.flex_shrink = 0.0;
                    style.flex_basis = Length::Auto;
                }
            } else {
                if let Some(g) = parts.first().and_then(|x| x.parse::<f32>().ok()) {
                    style.flex_grow = g.max(0.0);
                }
                if let Some(s) = parts.get(1).and_then(|x| x.parse::<f32>().ok()) {
                    style.flex_shrink = s.max(0.0);
                }
                if let Some(b) = parts.get(2) {
                    style.flex_basis = parse_length(b, em, root_fs, media, media.viewport_w);
                }
            }
        }
        "gap" | "grid-gap" => {
            let parts = split_ws_parens(v);
            let r = parts
                .first()
                .and_then(|x| eval_px(x, em, root_fs, media, media.viewport_w))
                .unwrap_or(0.0)
                .max(0.0);
            let c = parts
                .get(1)
                .and_then(|x| eval_px(x, em, root_fs, media, media.viewport_w))
                .unwrap_or(r)
                .max(0.0);
            style.row_gap = r;
            style.column_gap = c;
        }
        "row-gap" | "grid-row-gap" => {
            style.row_gap = eval_px(v, em, root_fs, media, media.viewport_h).unwrap_or(0.0).max(0.0);
        }
        "column-gap" | "grid-column-gap" => {
            style.column_gap = eval_px(v, em, root_fs, media, media.viewport_w).unwrap_or(0.0).max(0.0);
        }

        // CSS Grid
        "grid-template-columns" => {
            style.grid_template_columns = parse_grid_tracks(v, em, root_fs, media);
        }
        "grid-template-rows" => {
            style.grid_template_rows = parse_grid_tracks(v, em, root_fs, media);
        }
        "grid-column" => {
            let (s, e) = parse_grid_line_pair(v);
            style.grid_column_start = s;
            style.grid_column_end = e;
        }
        "grid-row" => {
            let (s, e) = parse_grid_line_pair(v);
            style.grid_row_start = s;
            style.grid_row_end = e;
        }
        _ => {}
    }
}

fn parse_overflow(s: &str) -> Overflow {
    match s {
        "hidden" | "clip" => Overflow::Hidden,
        "scroll" => Overflow::Scroll,
        "auto" => Overflow::Auto,
        _ => Overflow::Visible,
    }
}

fn parse_align_items(s: &str) -> AlignItems {
    match s {
        "center" => AlignItems::Center,
        "flex-start" | "start" => AlignItems::FlexStart,
        "flex-end" | "end" => AlignItems::FlexEnd,
        "baseline" => AlignItems::Baseline,
        _ => AlignItems::Stretch,
    }
}

fn split_ws_parens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start: Option<usize> = None;
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => {
                if start.is_none() {
                    start = Some(i);
                }
                depth += 1;
            }
            ')' => depth = (depth - 1).max(0),
            c if c.is_ascii_whitespace() && depth == 0 => {
                if let Some(st) = start.take() {
                    out.push(&s[st..i]);
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(i);
                }
            }
        }
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    out
}

fn parse_px_only(s: &str) -> Option<f32> {
    let t = s.trim().to_ascii_lowercase();
    if let Some(x) = t.strip_suffix("px") {
        x.trim().parse::<f32>().ok()
    } else if let Some(x) = t.strip_suffix("em") {
        x.trim().parse::<f32>().ok().map(|v| v * 16.0)
    } else {
        t.parse::<f32>().ok()
    }
}

/// Evaluates CSS lengths including `calc(...)` expressions (`px`, `%`, `em`, `rem`, `vw`, `vh`, `vmin`, `vmax`, `ch`)!
pub fn eval_px(val: &str, em: f32, root_fs: f32, media: &MediaContext, pct_base: f32) -> Option<f32> {
    let t = val.trim();
    let low = t.to_ascii_lowercase();
    if low == "0" {
        return Some(0.0);
    }
    if low.starts_with("calc(") && low.ends_with(')') {
        return eval_calc_expr(&t[5..t.len() - 1], em, root_fs, media, pct_base);
    }
    if let Some(x) = low.strip_suffix("px") {
        x.trim().parse::<f32>().ok()
    } else if let Some(x) = low.strip_suffix("rem") {
        x.trim().parse::<f32>().ok().map(|v| v * root_fs)
    } else if let Some(x) = low.strip_suffix("em") {
        x.trim().parse::<f32>().ok().map(|v| v * em)
    } else if let Some(x) = low.strip_suffix("vw") {
        x.trim().parse::<f32>().ok().map(|v| v * media.viewport_w * 0.01)
    } else if let Some(x) = low.strip_suffix("vh") {
        x.trim().parse::<f32>().ok().map(|v| v * media.viewport_h * 0.01)
    } else if let Some(x) = low.strip_suffix("vmin") {
        x.trim().parse::<f32>().ok().map(|v| v * media.viewport_w.min(media.viewport_h) * 0.01)
    } else if let Some(x) = low.strip_suffix("vmax") {
        x.trim().parse::<f32>().ok().map(|v| v * media.viewport_w.max(media.viewport_h) * 0.01)
    } else if let Some(x) = low.strip_suffix("ch") {
        x.trim().parse::<f32>().ok().map(|v| v * em * 0.55)
    } else if let Some(x) = low.strip_suffix('%') {
        x.trim().parse::<f32>().ok().map(|v| v * pct_base * 0.01)
    } else {
        low.parse::<f32>().ok()
    }
}

fn eval_calc_expr(expr: &str, em: f32, root_fs: f32, media: &MediaContext, pct_base: f32) -> Option<f32> {
    let tokens = tokenize_calc(expr);
    let mut pos = 0usize;
    parse_calc_add(&tokens, &mut pos, em, root_fs, media, pct_base)
}

fn tokenize_calc(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let is_spaced_add_sub = (b[i] == b'+' || b[i] == b'-')
            && i > 0
            && b[i - 1].is_ascii_whitespace()
            && i + 1 < b.len()
            && b[i + 1].is_ascii_whitespace();
        if matches!(b[i], b'(' | b')' | b'*' | b'/') || is_spaced_add_sub {
            out.push((b[i] as char).to_string());
            i += 1;
        } else {
            let st = i;
            i += 1;
            while i < b.len() && !b[i].is_ascii_whitespace() && !matches!(b[i], b'(' | b')' | b'*' | b'/') {
                i += 1;
            }
            out.push(s[st..i].to_string());
        }
    }
    out
}

fn parse_calc_add(
    toks: &[String],
    pos: &mut usize,
    em: f32,
    rfs: f32,
    media: &MediaContext,
    pct_base: f32,
) -> Option<f32> {
    let mut lhs = parse_calc_mul(toks, pos, em, rfs, media, pct_base)?;
    while let Some(op) = toks.get(*pos) {
        if op == "+" {
            *pos += 1;
            lhs += parse_calc_mul(toks, pos, em, rfs, media, pct_base)?;
        } else if op == "-" {
            *pos += 1;
            lhs -= parse_calc_mul(toks, pos, em, rfs, media, pct_base)?;
        } else {
            break;
        }
    }
    Some(lhs)
}

fn parse_calc_mul(
    toks: &[String],
    pos: &mut usize,
    em: f32,
    rfs: f32,
    media: &MediaContext,
    pct_base: f32,
) -> Option<f32> {
    let mut lhs = parse_calc_atom(toks, pos, em, rfs, media, pct_base)?;
    while let Some(op) = toks.get(*pos) {
        if op == "*" {
            *pos += 1;
            lhs *= parse_calc_atom(toks, pos, em, rfs, media, pct_base)?;
        } else if op == "/" {
            *pos += 1;
            let rhs = parse_calc_atom(toks, pos, em, rfs, media, pct_base)?;
            if rhs.abs() > 1e-6 {
                lhs /= rhs;
            }
        } else {
            break;
        }
    }
    Some(lhs)
}

fn parse_calc_atom(
    toks: &[String],
    pos: &mut usize,
    em: f32,
    rfs: f32,
    media: &MediaContext,
    pct_base: f32,
) -> Option<f32> {
    let tok = toks.get(*pos)?;
    if tok == "(" {
        *pos += 1;
        let v = parse_calc_add(toks, pos, em, rfs, media, pct_base)?;
        if toks.get(*pos).is_some_and(|t| t == ")") {
            *pos += 1;
        }
        Some(v)
    } else {
        *pos += 1;
        eval_px(tok, em, rfs, media, pct_base)
    }
}

fn parse_length(val: &str, em: f32, root_fs: f32, media: &MediaContext, pct_base: f32) -> Length {
    let t = val.trim();
    let low = t.to_ascii_lowercase();
    if low == "auto" || low == "none" || low == "fit-content" || low == "max-content" {
        return Length::Auto;
    }
    if low.starts_with("calc(") && low.ends_with(')') {
        return eval_calc_expr(&t[5..t.len() - 1], em, root_fs, media, pct_base)
            .map(Length::Px)
            .unwrap_or(Length::Auto);
    }
    if let Some(p) = low.strip_suffix('%').and_then(|x| x.trim().parse::<f32>().ok()) {
        return Length::Pct(p);
    }
    eval_px(t, em, root_fs, media, pct_base)
        .map(Length::Px)
        .unwrap_or(Length::Auto)
}

fn parse_four_sides_px(v: &str, em: f32, rfs: f32, media: &MediaContext) -> (f32, f32, f32, f32) {
    let p: Vec<f32> = split_ws_parens(v)
        .iter()
        .filter_map(|t| eval_px(t, em, rfs, media, media.viewport_w))
        .collect();
    match p.len() {
        1 => (p[0], p[0], p[0], p[0]),
        2 => (p[0], p[1], p[0], p[1]),
        3 => (p[0], p[1], p[2], p[1]),
        4.. => (p[0], p[1], p[2], p[3]),
        _ => (0.0, 0.0, 0.0, 0.0),
    }
}

fn parse_four_sides_margin(
    v: &str,
    em: f32,
    rfs: f32,
    media: &MediaContext,
) -> (f32, f32, f32, f32, bool, bool) {
    let toks = split_ws_parens(v);
    let vals: Vec<(f32, bool)> = toks
        .iter()
        .map(|t| {
            if t.eq_ignore_ascii_case("auto") {
                (0.0, true)
            } else {
                (eval_px(t, em, rfs, media, media.viewport_w).unwrap_or(0.0), false)
            }
        })
        .collect();
    match vals.len() {
        1 => (vals[0].0, vals[0].0, vals[0].0, vals[0].0, vals[0].1, vals[0].1),
        2 => (vals[0].0, vals[1].0, vals[0].0, vals[1].0, vals[1].1, vals[1].1),
        3 => (vals[0].0, vals[1].0, vals[2].0, vals[1].0, vals[1].1, vals[1].1),
        4.. => (vals[0].0, vals[1].0, vals[2].0, vals[3].0, vals[3].1, vals[1].1),
        _ => (0.0, 0.0, 0.0, 0.0, false, false),
    }
}

fn parse_grid_tracks(v: &str, em: f32, rfs: f32, media: &MediaContext) -> Vec<GridTrack> {
    let mut out = Vec::new();
    for tok in split_ws_parens(v) {
        let low = tok.to_ascii_lowercase();
        if low.starts_with("repeat(") && low.ends_with(')') {
            let inner = &tok[7..tok.len() - 1];
            if let Some((cnt_s, pat)) = split_first_top_level_comma(inner) {
                let cnt = cnt_s.trim().parse::<usize>().unwrap_or(3).min(24);
                let sub = parse_grid_tracks(pat.trim(), em, rfs, media);
                for _ in 0..cnt {
                    out.extend(sub.iter().cloned());
                }
            }
        } else if low.starts_with("minmax(") && low.ends_with(')') {
            let inner = &tok[7..tok.len() - 1];
            if let Some((lo, hi)) = split_first_top_level_comma(inner) {
                let t_lo = parse_single_track(lo.trim(), em, rfs, media);
                let t_hi = parse_single_track(hi.trim(), em, rfs, media);
                out.push(GridTrack::MinMax(Box::new(t_lo), Box::new(t_hi)));
            }
        } else {
            out.push(parse_single_track(tok, em, rfs, media));
        }
    }
    out
}

fn parse_single_track(tok: &str, em: f32, rfs: f32, media: &MediaContext) -> GridTrack {
    let low = tok.trim().to_ascii_lowercase();
    if low == "auto" || low == "min-content" || low == "max-content" {
        GridTrack::Auto
    } else if let Some(fr) = low.strip_suffix("fr").and_then(|x| x.trim().parse::<f32>().ok()) {
        GridTrack::Fr(fr.max(0.01))
    } else if let Some(pct) = low.strip_suffix('%').and_then(|x| x.trim().parse::<f32>().ok()) {
        GridTrack::Pct(pct)
    } else if let Some(px) = eval_px(tok, em, rfs, media, media.viewport_w) {
        GridTrack::Px(px.max(0.0))
    } else {
        GridTrack::Auto
    }
}

fn parse_grid_line_pair(v: &str) -> (Option<i16>, Option<i16>) {
    if let Some((a, b)) = v.split_once('/') {
        let sa = a.trim().parse::<i16>().ok();
        let sb = if let Some(sp) = b.trim().strip_prefix("span ") {
            sp.trim().parse::<i16>().ok().map(|n| -n) // negative encodes span count cleanly!
        } else {
            b.trim().parse::<i16>().ok()
        };
        (sa, sb)
    } else if let Some(sp) = v.trim().strip_prefix("span ") {
        (None, sp.trim().parse::<i16>().ok().map(|n| -n))
    } else {
        (v.trim().parse::<i16>().ok(), None)
    }
}

pub fn parse_color(s: &str, current: Color) -> Option<Color> {
    let t = s.trim().to_ascii_lowercase();
    if t == "transparent" {
        return Some(Color::TRANSPARENT);
    }
    if t == "currentcolor" {
        return Some(current);
    }
    if let Some(hex) = t.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    if (t.starts_with("rgb(") || t.starts_with("rgba(")) && t.ends_with(')') {
        let inner = t.split_once('(')?.1.strip_suffix(')')?;
        return parse_rgb_func(inner);
    }
    if (t.starts_with("hsl(") || t.starts_with("hsla(")) && t.ends_with(')') {
        let inner = t.split_once('(')?.1.strip_suffix(')')?;
        return parse_hsl_func(inner);
    }
    named_color(&t)
}

fn parse_hex_color(h: &str) -> Option<Color> {
    if !h.is_ascii() {
        return None;
    }
    let b = h.as_bytes();
    let hex2 = |s: &str| u8::from_str_radix(s, 16).ok();
    match b.len() {
        3 => {
            let r = u8::from_str_radix(&h[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&h[1..2], 16).ok()? * 17;
            let bl = u8::from_str_radix(&h[2..3], 16).ok()? * 17;
            Some(Color::rgb(r, g, bl))
        }
        4 => {
            let r = u8::from_str_radix(&h[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&h[1..2], 16).ok()? * 17;
            let bl = u8::from_str_radix(&h[2..3], 16).ok()? * 17;
            let a = u8::from_str_radix(&h[3..4], 16).ok()? * 17;
            Some(Color::rgba(r, g, bl, a))
        }
        6 => Some(Color::rgb(hex2(&h[0..2])?, hex2(&h[2..4])?, hex2(&h[4..6])?)),
        8 => Some(Color::rgba(hex2(&h[0..2])?, hex2(&h[2..4])?, hex2(&h[4..6])?, hex2(&h[6..8])?)),
        _ => None,
    }
}

fn parse_rgb_func(inner: &str) -> Option<Color> {
    let normalized = inner.replace([',', '/'], " ");
    let nums: Vec<&str> = normalized.split_whitespace().collect();
    if nums.len() < 3 {
        return None;
    }
    let ch = |s: &str| -> Option<u8> {
        if let Some(p) = s.strip_suffix('%') {
            p.parse::<f32>().ok().map(|v| (v * 2.55).clamp(0.0, 255.0) as u8)
        } else {
            s.parse::<f32>().ok().map(|v| v.clamp(0.0, 255.0) as u8)
        }
    };
    let a = if let Some(as_str) = nums.get(3) {
        if let Some(p) = as_str.strip_suffix('%') {
            (p.parse::<f32>().ok()? * 2.55).clamp(0.0, 255.0) as u8
        } else {
            (as_str.parse::<f32>().ok()? * 255.0).clamp(0.0, 255.0) as u8
        }
    } else {
        255
    };
    Some(Color::rgba(ch(nums[0])?, ch(nums[1])?, ch(nums[2])?, a))
}

fn parse_hsl_func(inner: &str) -> Option<Color> {
    let normalized = inner.replace([',', '/'], " ");
    let nums: Vec<&str> = normalized.split_whitespace().collect();
    if nums.len() < 3 {
        return None;
    }
    let h = nums[0].trim_end_matches("deg").parse::<f32>().ok()?.rem_euclid(360.0) / 360.0;
    let s = (nums[1].trim_end_matches('%').parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0);
    let l = (nums[2].trim_end_matches('%').parse::<f32>().ok()? / 100.0).clamp(0.0, 1.0);
    let a = if let Some(as_str) = nums.get(3) {
        (as_str.parse::<f32>().ok()? * 255.0).clamp(0.0, 255.0) as u8
    } else {
        255
    };
    let hue2rgb = |p: f32, q: f32, mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let r = (hue2rgb(p, q, h + 1.0 / 3.0) * 255.0).round() as u8;
    let g = (hue2rgb(p, q, h) * 255.0).round() as u8;
    let b = (hue2rgb(p, q, h - 1.0 / 3.0) * 255.0).round() as u8;
    Some(Color::rgba(r, g, b, a))
}

fn named_color(name: &str) -> Option<Color> {
    Some(match name {
        "black" => Color::rgb(0, 0, 0),
        "white" => Color::rgb(255, 255, 255),
        "red" => Color::rgb(239, 68, 68),
        "green" => Color::rgb(22, 163, 74),
        "blue" => Color::rgb(37, 99, 235),
        "yellow" => Color::rgb(234, 179, 8),
        "orange" => Color::rgb(249, 115, 22),
        "purple" => Color::rgb(147, 51, 234),
        "cyan" | "aqua" => Color::rgb(6, 182, 212),
        "gray" | "grey" => Color::rgb(128, 128, 128),
        "lightgray" | "lightgrey" => Color::rgb(211, 211, 211),
        "darkgray" | "darkgrey" => Color::rgb(100, 116, 139),
        "navy" => Color::rgb(15, 23, 42),
        "teal" => Color::rgb(13, 148, 136),
        "silver" => Color::rgb(192, 192, 192),
        "maroon" => Color::rgb(128, 0, 0),
        "olive" => Color::rgb(128, 128, 0),
        "lime" => Color::rgb(0, 255, 0),
        "fuchsia" | "magenta" => Color::rgb(255, 0, 255),
        "indigo" => Color::rgb(79, 70, 229),
        "skyblue" => Color::rgb(135, 206, 235),
        "steelblue" => Color::rgb(70, 130, 180),
        "crimson" => Color::rgb(220, 20, 60),
        "gold" => Color::rgb(255, 215, 0),
        "beige" => Color::rgb(245, 245, 220),
        "ivory" => Color::rgb(255, 255, 240),
        "whitesmoke" => Color::rgb(245, 245, 245),
        _ => return None,
    })
}

fn parse_gradient(v: &str, current: Color) -> Option<BackgroundImage> {
    let low = v.trim().to_ascii_lowercase();
    if low.starts_with("linear-gradient(") && low.ends_with(')') {
        let inner = &v.trim()[16..v.trim().len() - 1];
        let parts = split_top_level(inner, ',');
        let mut angle_deg = 180.0f32;
        let mut start_idx = 0usize;
        if let Some(first) = parts.first() {
            let f = first.trim().to_ascii_lowercase();
            if let Some(deg) = f.strip_suffix("deg").and_then(|d| d.trim().parse::<f32>().ok()) {
                angle_deg = deg;
                start_idx = 1;
            } else if f.starts_with("to ") {
                angle_deg = match f.as_str() {
                    "to right" => 90.0,
                    "to left" => 270.0,
                    "to top" => 0.0,
                    "to bottom right" => 135.0,
                    "to bottom left" => 225.0,
                    _ => 180.0,
                };
                start_idx = 1;
            }
        }
        let mut stops = Vec::new();
        for p in &parts[start_idx..] {
            let toks = split_ws_parens(p.trim());
            if let Some(c) = toks.first().and_then(|t| parse_color(t, current)) {
                let pos = toks
                    .get(1)
                    .and_then(|t| t.strip_suffix('%'))
                    .and_then(|n| n.parse::<f32>().ok())
                    .map(|pct| (pct / 100.0).clamp(0.0, 1.0));
                stops.push(GradientStop { color: c, pos });
            }
        }
        if stops.len() >= 2 {
            return Some(BackgroundImage::LinearGradient { angle_deg, stops });
        }
    } else if low.starts_with("radial-gradient(") && low.ends_with(')') {
        let inner = &v.trim()[16..v.trim().len() - 1];
        let mut stops = Vec::new();
        for p in split_top_level(inner, ',') {
            let toks = split_ws_parens(p.trim());
            if let Some(c) = toks.first().and_then(|t| parse_color(t, current)) {
                stops.push(GradientStop { color: c, pos: None });
            }
        }
        if stops.len() >= 2 {
            return Some(BackgroundImage::RadialGradient { stops });
        }
    }
    None
}

fn parse_box_shadow(
    v: &str,
    em: f32,
    rfs: f32,
    media: &MediaContext,
    current: Color,
) -> Option<BoxShadow> {
    let first = split_top_level(v, ',').into_iter().next()?.trim();
    let mut nums = Vec::new();
    let mut color = Color::rgba(0, 0, 0, 64);
    for tok in split_ws_parens(first) {
        if tok.eq_ignore_ascii_case("inset") {
            continue;
        }
        if let Some(c) = parse_color(tok, current) {
            color = c;
        } else if let Some(px) = eval_px(tok, em, rfs, media, media.viewport_w) {
            nums.push(px);
        }
    }
    if nums.len() >= 2 {
        Some(BoxShadow {
            offset_x: nums[0],
            offset_y: nums[1],
            blur: nums.get(2).copied().unwrap_or(0.0).max(0.0),
            spread: nums.get(3).copied().unwrap_or(0.0),
            color,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css3_variables_calc_specificity_hover_nth_child_and_media() {
        let html = r#"<!doctype html><html><head><style>
            :root { --accent: #0ea5e9; --pad: 16px; }
            .box { width: calc(100% - 32px); padding: var(--pad); color: var(--missing, #1d4ed8); border-radius: 12px; }
            #hero.box { background: linear-gradient(135deg, #1d4ed8, #06b6d4); }
            .box:hover { background-color: #2dd4bf; }
            ul > li:nth-child(2n) { font-weight: 700; }
            @media (min-width: 800px) { .box { font-size: 20px; } }
        </style></head><body>
            <div id="hero" class="box">Hero</div>
            <ul><li>One</li><li id="li2">Two</li></ul>
        </body></html>"#;
        let mut doc = Document::parse_html(html);
        let sheets = doc.collect_style_texts();
        let media = MediaContext {
            viewport_w: 1000.0,
            viewport_h: 700.0,
            prefers_dark: false,
        };
        let tree = compute_styles(&doc, &sheets, &media);
        let hero = doc.get_element_by_id("hero").unwrap();
        let hs = tree.get(hero).unwrap();
        assert_eq!(hs.width, Length::Px(968.0)); // calc(100% - 32px) at 1000px!
        assert_eq!(hs.padding_top, 16.0);
        assert_eq!(hs.color, Color::rgb(0x1d, 0x4e, 0xd8));
        assert_eq!(hs.font_size, 20.0); // @media (min-width: 800px) matched!
        assert!(matches!(hs.background_image, BackgroundImage::LinearGradient { .. }));

        let li2 = doc.get_element_by_id("li2").unwrap();
        assert_eq!(tree.get(li2).unwrap().font_weight, 700);

        // Hover state triggers `:hover` rule!
        doc.hovered_node = Some(hero);
        let tree2 = compute_styles(&doc, &sheets, &media);
        assert_eq!(tree2.get(hero).unwrap().background_color, Color::rgb(0x2d, 0xd4, 0xbf));

        // Regression: non-ASCII 3/4/6/8-byte strings after '#' must return None, never panic
        assert_eq!(parse_color("#€", Color::BLACK), None);
        assert_eq!(parse_color("#ğü", Color::BLACK), None);
        assert_eq!(parse_color("#ğüşı", Color::BLACK), None);
        assert_eq!(parse_color("#0ea5e9", Color::BLACK), Some(Color::rgb(0x0e, 0xa5, 0xe9)));
    }
}
