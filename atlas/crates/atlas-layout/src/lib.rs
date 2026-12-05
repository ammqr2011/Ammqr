// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **`atlas-layout`** — Real CSS Layout Engine (`taffy` Flexbox + CSS Grid + Block/Table +
//! Inline Formatting Contexts + `fontdue` TrueType Text Shaping & Line Wrapping + `z-index`
//! Stacking + Hit Testing).

use std::collections::HashMap;
use std::path::Path;

use atlas_css::{
    AlignItems, BoxSizing, Color, ComputedStyle, Display, FlexDirection, FlexWrap, GridTrack,
    JustifyContent, Length, Overflow, Position, StyleTree, TextAlign, TextDecoration,
};
use atlas_html::{Document, NodeId, NodeKind};
use fontdue::{Font, FontSettings};
use taffy::prelude as tf;

/// Loaded TrueType font family set (`regular`, `bold`, `mono`) backed by `fontdue`.
pub struct FontStore {
    pub regular: Font,
    pub bold: Font,
    pub mono: Font,
}

impl FontStore {
    /// Loads crisp Windows/Linux system TrueType fonts with deterministic fallback.
    pub fn load_system() -> Self {
        let regular_bytes = load_first_existing(&[
            r"C:\Windows\Fonts\segoeui.ttf",
            r"C:\Windows\Fonts\arial.ttf",
            r"C:\Windows\Fonts\calibri.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        ])
        .expect("system sans-serif TrueType font must exist");

        let bold_bytes = load_first_existing(&[
            r"C:\Windows\Fonts\segoeuib.ttf",
            r"C:\Windows\Fonts\arialbd.ttf",
            r"C:\Windows\Fonts\calibrib.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        ])
        .unwrap_or_else(|| regular_bytes.clone());

        let mono_bytes = load_first_existing(&[
            r"C:\Windows\Fonts\consola.ttf",
            r"C:\Windows\Fonts\cour.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        ])
        .unwrap_or_else(|| regular_bytes.clone());

        let settings = FontSettings {
            scale: 40.0,
            ..FontSettings::default()
        };
        Self {
            regular: Font::from_bytes(regular_bytes, settings).expect("parse regular TTF"),
            bold: Font::from_bytes(bold_bytes, settings).expect("parse bold TTF"),
            mono: Font::from_bytes(mono_bytes, settings).expect("parse mono TTF"),
        }
    }

    pub fn select(&self, bold: bool, mono: bool) -> &Font {
        if mono {
            &self.mono
        } else if bold {
            &self.bold
        } else {
            &self.regular
        }
    }

    pub fn measure_text(&self, text: &str, px: f32, bold: bool, mono: bool) -> f32 {
        let font = self.select(bold, mono);
        let px = px.clamp(8.0, 96.0);
        let mut width = 0.0f32;
        for ch in text.chars() {
            let m = font.metrics(ch, px);
            width += m.advance_width;
        }
        width
    }

    pub fn line_metrics(&self, px: f32, bold: bool, mono: bool) -> (f32, f32) {
        let font = self.select(bold, mono);
        let px = px.clamp(8.0, 96.0);
        if let Some(lm) = font.horizontal_line_metrics(px) {
            (lm.ascent, lm.new_line_size.max(px * 1.25))
        } else {
            (px * 0.82, px * 1.35)
        }
    }
}

fn load_first_existing(paths: &[&str]) -> Option<Vec<u8>> {
    for p in paths {
        if Path::new(p).exists()
            && let Ok(bytes) = std::fs::read(p)
            && !bytes.is_empty()
        {
            return Some(bytes);
        }
    }
    None
}

/// Intrinsic `(width, height)` map for decoded images & SVGs keyed by DOM `NodeId`.
pub type IntrinsicSizeMap = HashMap<NodeId, (f32, f32)>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn intersect(self, other: Self) -> Self {
        let x1 = self.x.max(other.x);
        let y1 = self.y.max(other.y);
        let x2 = (self.x + self.w).min(other.x + other.w);
        let y2 = (self.y + self.h).min(other.y + other.h);
        Self {
            x: x1,
            y: y1,
            w: (x2 - x1).max(0.0),
            h: (y2 - y1).max(0.0),
        }
    }
}

/// A single styled inline run laid out at exact pixel coordinates inside a block/inline container.
#[derive(Clone, Debug)]
pub struct InlineSpan {
    pub node_id: NodeId,
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: Color,
    pub bg_color: Color,
    pub font_size: f32,
    pub bold: bool,
    pub mono: bool,
    pub underline: bool,
    pub line_through: bool,
    pub href: Option<String>,
}

/// Visual payload for a laid-out box.
#[derive(Clone, Debug)]
pub enum BoxKind {
    Container,
    InlineText(Vec<InlineSpan>),
    Image { src: String },
    Svg { markup: String },
    Input {
        input_type: String,
        value: String,
        placeholder: String,
        focused: bool,
        checked: bool,
    },
    Button { label: String },
    Hr,
}

/// Fully positioned layout box ready for `atlas-paint` display list generation & hit testing.
#[derive(Clone, Debug)]
pub struct LayoutBox {
    pub node_id: NodeId,
    pub tag: String,
    pub rect: Rect,
    pub content_rect: Rect,
    pub clip_rect: Option<Rect>,
    pub style: ComputedStyle,
    pub kind: BoxKind,
    pub href: Option<String>,
    pub z_index: i32,
    pub tree_order: usize,
}

/// Complete laid-out page geometry tree.
#[derive(Clone, Debug, Default)]
pub struct LayoutTree {
    pub boxes: Vec<LayoutBox>,
    pub node_rects: HashMap<NodeId, Rect>,
    pub content_width: f32,
    pub content_height: f32,
}

impl LayoutTree {
    /// Returns the topmost interactive or visible `LayoutBox` under `(x, y)` (document coordinates).
    pub fn hit_test(&self, x: f32, y: f32) -> Option<(NodeId, Option<String>)> {
        // Check clickable inline spans first (highest precision for links inside paragraphs!)
        let mut sorted: Vec<&LayoutBox> = self.boxes.iter().collect();
        sorted.sort_by(|a, b| {
            a.z_index
                .cmp(&b.z_index)
                .then_with(|| a.tree_order.cmp(&b.tree_order))
        });

        for bx in sorted.iter().rev() {
            if let Some(clip) = bx.clip_rect
                && !clip.contains(x, y)
            {
                continue;
            }
            if let BoxKind::InlineText(spans) = &bx.kind {
                for sp in spans.iter().rev() {
                    let r = Rect {
                        x: sp.x,
                        y: sp.y,
                        w: sp.w,
                        h: sp.h,
                    };
                    if r.contains(x, y) {
                        return Some((sp.node_id, sp.href.clone().or_else(|| bx.href.clone())));
                    }
                }
            }
            if bx.rect.contains(x, y)
                && matches!(
                    bx.kind,
                    BoxKind::Button { .. } | BoxKind::Input { .. } | BoxKind::Image { .. } | BoxKind::Svg { .. }
                )
            {
                return Some((bx.node_id, bx.href.clone()));
            }
        }

        // Fallback to topmost box containing point (preferring boxes with href or explicit id/button/a)
        for bx in sorted.iter().rev() {
            if let Some(clip) = bx.clip_rect
                && !clip.contains(x, y)
            {
                continue;
            }
            if bx.rect.contains(x, y) {
                return Some((bx.node_id, bx.href.clone()));
            }
        }
        None
    }

    pub fn bounding_rect(&self, node_id: NodeId) -> Rect {
        self.node_rects.get(&node_id).copied().unwrap_or_default()
    }
}

// =============================================================================
// INLINE FORMATTING ENGINE (STYLED WORD WRAPPING)
// =============================================================================

#[derive(Clone, Debug)]
struct RawInlinePiece {
    node_id: NodeId,
    text: String,
    color: Color,
    bg_color: Color,
    font_size: f32,
    bold: bool,
    mono: bool,
    underline: bool,
    line_through: bool,
    href: Option<String>,
    hard_break: bool,
    preformatted: bool,
}

fn collapse_ws(input: &str, preformatted: bool) -> String {
    if preformatted {
        return input.replace('\r', "");
    }
    let mut out = String::with_capacity(input.len());
    let mut prev_ws = false;
    for ch in input.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn collect_inline_pieces(
    doc: &Document,
    styles: &StyleTree,
    nodes: &[NodeId],
    inherited_href: Option<String>,
    preformatted: bool,
    out: &mut Vec<RawInlinePiece>,
) {
    for &id in nodes {
        let Some(node) = doc.node(id) else { continue };
        match &node.kind {
            NodeKind::Text(t) => {
                let st = node
                    .parent
                    .and_then(|p| styles.get(p))
                    .cloned()
                    .unwrap_or_default();
                if st.visibility_hidden {
                    continue;
                }
                let txt = collapse_ws(t, preformatted);
                if txt.is_empty() {
                    continue;
                }
                out.push(RawInlinePiece {
                    node_id: node.parent.unwrap_or(id),
                    text: txt,
                    color: st.color,
                    bg_color: st.background_color,
                    font_size: st.font_size.clamp(9.0, 72.0),
                    bold: st.font_weight >= 600,
                    mono: st.font_monospace,
                    underline: st.text_decoration == TextDecoration::Underline,
                    line_through: st.text_decoration == TextDecoration::LineThrough,
                    href: inherited_href.clone(),
                    hard_break: false,
                    preformatted,
                });
            }
            NodeKind::Element { tag, .. } => {
                if matches!(
                    tag.as_str(),
                    "style" | "script" | "noscript" | "head" | "title" | "meta" | "link" | "template" | "defs"
                ) {
                    continue;
                }
                let st = styles.get(id).cloned().unwrap_or_default();
                if st.display == Display::None || node.attr("hidden").is_some() {
                    continue;
                }
                if tag == "br" {
                    out.push(RawInlinePiece {
                        node_id: id,
                        text: String::new(),
                        color: st.color,
                        bg_color: Color::TRANSPARENT,
                        font_size: st.font_size,
                        bold: false,
                        mono: false,
                        underline: false,
                        line_through: false,
                        href: None,
                        hard_break: true,
                        preformatted,
                    });
                    continue;
                }
                let href = if tag == "a" {
                    node.attr("href").map(String::from).or_else(|| inherited_href.clone())
                } else {
                    inherited_href.clone()
                };
                if let Some(before) = &st.before_content
                    && !before.is_empty()
                {
                    out.push(RawInlinePiece {
                        node_id: id,
                        text: before.clone(),
                        color: st.color,
                        bg_color: Color::TRANSPARENT,
                        font_size: st.font_size,
                        bold: st.font_weight >= 600,
                        mono: st.font_monospace,
                        underline: false,
                        line_through: false,
                        href: href.clone(),
                        hard_break: false,
                        preformatted: false,
                    });
                }
                let is_pre = preformatted || tag == "pre";
                collect_inline_pieces(doc, styles, &node.children, href.clone(), is_pre, out);
                if let Some(after) = &st.after_content
                    && !after.is_empty()
                {
                    out.push(RawInlinePiece {
                        node_id: id,
                        text: after.clone(),
                        color: st.color,
                        bg_color: Color::TRANSPARENT,
                        font_size: st.font_size,
                        bold: st.font_weight >= 600,
                        mono: st.font_monospace,
                        underline: false,
                        line_through: false,
                        href,
                        hard_break: false,
                        preformatted: false,
                    });
                }
            }
            _ => {}
        }
    }
}

fn layout_inline_pieces(
    pieces: &[RawInlinePiece],
    max_width: f32,
    text_align: TextAlign,
    line_height_mult: f32,
    fonts: &FontStore,
) -> (Vec<InlineSpan>, f32, f32) {
    let max_w = max_width.max(24.0);
    let mut lines: Vec<Vec<InlineSpan>> = vec![Vec::new()];
    let mut line_x = 0.0f32;
    let mut line_h = 0.0f32;
    let mut line_heights: Vec<f32> = Vec::new();
    let mut max_line_w = 0.0f32;

    let flush_line = |lines: &mut Vec<Vec<InlineSpan>>,
                      line_heights: &mut Vec<f32>,
                      line_x: &mut f32,
                      line_h: &mut f32,
                      max_line_w: &mut f32,
                      fallback_h: f32| {
        if *line_x > *max_line_w {
            *max_line_w = *line_x;
        }
        line_heights.push((*line_h).max(fallback_h));
        lines.push(Vec::new());
        *line_x = 0.0;
        *line_h = 0.0;
    };

    for p in pieces {
        let base_h = (p.font_size * line_height_mult.clamp(1.1, 2.2)).max(p.font_size + 4.0);
        if p.hard_break {
            flush_line(&mut lines, &mut line_heights, &mut line_x, &mut line_h, &mut max_line_w, base_h);
            continue;
        }
        if p.preformatted {
            for (idx, raw_ln) in p.text.split('\n').enumerate() {
                if idx > 0 {
                    flush_line(&mut lines, &mut line_heights, &mut line_x, &mut line_h, &mut max_line_w, base_h);
                }
                if !raw_ln.is_empty() {
                    let w = fonts.measure_text(raw_ln, p.font_size, p.bold, p.mono);
                    lines.last_mut().unwrap().push(InlineSpan {
                        node_id: p.node_id,
                        text: raw_ln.to_string(),
                        x: line_x,
                        y: 0.0,
                        w,
                        h: base_h,
                        color: p.color,
                        bg_color: p.bg_color,
                        font_size: p.font_size,
                        bold: p.bold,
                        mono: p.mono,
                        underline: p.underline,
                        line_through: p.line_through,
                        href: p.href.clone(),
                    });
                    line_x += w;
                    line_h = line_h.max(base_h);
                }
            }
            continue;
        }

        // Tokenize into words preserving inter-word spaces cleanly
        let mut tokens: Vec<String> = Vec::new();
        let mut cur = String::new();
        for ch in p.text.chars() {
            if ch == ' ' {
                if !cur.is_empty() {
                    tokens.push(std::mem::take(&mut cur));
                }
                tokens.push(String::from(" "));
            } else {
                cur.push(ch);
            }
        }
        if !cur.is_empty() {
            tokens.push(cur);
        }

        for tok in tokens {
            if tok == " " && line_x == 0.0 {
                continue;
            }
            let w = fonts.measure_text(&tok, p.font_size, p.bold, p.mono);
            if line_x > 0.0 && line_x + w > max_w && tok != " " {
                flush_line(&mut lines, &mut line_heights, &mut line_x, &mut line_h, &mut max_line_w, base_h);
            }
            if tok == " " && line_x == 0.0 {
                continue;
            }
            // Merge adjacent spans on the same line with identical styling & node_id for crisp painting!
            let cur_line = lines.last_mut().unwrap();
            let merged = if let Some(prev) = cur_line.last_mut()
                && prev.node_id == p.node_id
                && prev.color == p.color
                && prev.bg_color == p.bg_color
                && (prev.font_size - p.font_size).abs() < 0.01
                && prev.bold == p.bold
                && prev.mono == p.mono
                && prev.underline == p.underline
                && prev.href == p.href
                && (prev.x + prev.w - line_x).abs() < 0.5
            {
                prev.text.push_str(&tok);
                prev.w += w;
                true
            } else {
                false
            };
            if !merged {
                cur_line.push(InlineSpan {
                    node_id: p.node_id,
                    text: tok,
                    x: line_x,
                    y: 0.0,
                    w,
                    h: base_h,
                    color: p.color,
                    bg_color: p.bg_color,
                    font_size: p.font_size,
                    bold: p.bold,
                    mono: p.mono,
                    underline: p.underline,
                    line_through: p.line_through,
                    href: p.href.clone(),
                });
            }
            line_x += w;
            line_h = line_h.max(base_h);
        }
    }

    if line_x > max_line_w {
        max_line_w = line_x;
    }
    if !lines.last().unwrap().is_empty() {
        line_heights.push(line_h.max(16.0));
    } else {
        lines.pop();
    }

    let mut out_spans = Vec::new();
    let mut y = 0.0f32;
    let align_w = if max_width.is_finite() {
        max_width
    } else {
        max_line_w
    };
    for (line, lh) in lines.into_iter().zip(line_heights.iter().copied()) {
        let lw = line
            .last()
            .map(|s| s.x + s.w)
            .unwrap_or(0.0);
        let dx = match text_align {
            TextAlign::Center => ((align_w - lw) * 0.5).max(0.0),
            TextAlign::Right => (align_w - lw).max(0.0),
            _ => 0.0,
        };
        for mut sp in line {
            sp.x += dx;
            sp.y = y + (lh - sp.h).max(0.0) * 0.5;
            out_spans.push(sp);
        }
        y += lh;
    }
    (out_spans, max_line_w.min(max_w), y)
}

// =============================================================================
// TAFFY TREE BUILDER & FULL LAYOUT PIPELINE
// =============================================================================

#[derive(Clone, Debug)]
enum TaffyLeafKind {
    Container {
        node_id: NodeId,
        href: Option<String>,
    },
    InlineFlow {
        owner_id: NodeId,
        pieces: Vec<RawInlinePiece>,
        text_align: TextAlign,
        line_height: f32,
        href: Option<String>,
        is_owner_box: bool,
    },
    Image {
        node_id: NodeId,
        src: String,
        intrinsic_w: f32,
        intrinsic_h: f32,
        href: Option<String>,
    },
    Svg {
        node_id: NodeId,
        markup: String,
        intrinsic_w: f32,
        intrinsic_h: f32,
        href: Option<String>,
    },
    Input {
        node_id: NodeId,
        input_type: String,
        value: String,
        placeholder: String,
        focused: bool,
        checked: bool,
        intrinsic_w: f32,
        intrinsic_h: f32,
    },
    Button {
        node_id: NodeId,
        label: String,
        font_size: f32,
        bold: bool,
        href: Option<String>,
    },
    Hr {
        node_id: NodeId,
    },
}

fn is_replaced_or_widget(tag: &str) -> bool {
    matches!(tag, "img" | "svg" | "input" | "textarea" | "button" | "select" | "hr")
}

fn is_inline_only_subtree(doc: &Document, styles: &StyleTree, children: &[NodeId]) -> bool {
    let mut has_visible_content = false;
    for &c in children {
        let Some(n) = doc.node(c) else { continue };
        match &n.kind {
            NodeKind::Text(t) => {
                if !t.trim().is_empty() {
                    has_visible_content = true;
                }
            }
            NodeKind::Element { tag, .. } => {
                let st = styles.get(c).cloned().unwrap_or_default();
                if st.display == Display::None || n.attr("hidden").is_some() {
                    continue;
                }
                if is_replaced_or_widget(tag) {
                    return false;
                }
                if st.display != Display::Inline {
                    return false;
                }
                if !is_inline_only_subtree(doc, styles, &n.children) && has_block_or_widget(doc, styles, &n.children) {
                    return false;
                }
                has_visible_content = true;
            }
            _ => {}
        }
    }
    has_visible_content
}

fn has_block_or_widget(doc: &Document, styles: &StyleTree, children: &[NodeId]) -> bool {
    for &c in children {
        let Some(n) = doc.node(c) else { continue };
        if let NodeKind::Element { tag, .. } = &n.kind {
            let st = styles.get(c).cloned().unwrap_or_default();
            if st.display == Display::None || n.attr("hidden").is_some() {
                continue;
            }
            if is_replaced_or_widget(tag) || st.display != Display::Inline {
                return true;
            }
            if has_block_or_widget(doc, styles, &n.children) {
                return true;
            }
        }
    }
    false
}

fn map_dim(l: Length) -> tf::Dimension {
    match l {
        Length::Auto => tf::Dimension::Auto,
        Length::Px(px) => tf::Dimension::Length(px.max(0.0)),
        Length::Pct(p) => tf::Dimension::Percent(p / 100.0),
    }
}

fn map_inset(l: Length) -> tf::LengthPercentageAuto {
    match l {
        Length::Auto => tf::LengthPercentageAuto::Auto,
        Length::Px(px) => tf::LengthPercentageAuto::Length(px),
        Length::Pct(p) => tf::LengthPercentageAuto::Percent(p / 100.0),
    }
}

fn map_track(tr: &GridTrack) -> tf::TrackSizingFunction {
    match tr {
        GridTrack::Px(px) => tf::length(*px),
        GridTrack::Pct(p) => tf::percent(*p / 100.0),
        GridTrack::Fr(f) => tf::fr(*f),
        GridTrack::Auto => tf::auto(),
        GridTrack::MinMax(a, b) => {
            let min = match a.as_ref() {
                GridTrack::Px(px) => tf::MinTrackSizingFunction::Fixed(tf::LengthPercentage::Length(*px)),
                GridTrack::Pct(p) => tf::MinTrackSizingFunction::Fixed(tf::LengthPercentage::Percent(*p / 100.0)),
                _ => tf::MinTrackSizingFunction::Auto,
            };
            let max = match b.as_ref() {
                GridTrack::Px(px) => tf::MaxTrackSizingFunction::Fixed(tf::LengthPercentage::Length(*px)),
                GridTrack::Pct(p) => tf::MaxTrackSizingFunction::Fixed(tf::LengthPercentage::Percent(*p / 100.0)),
                GridTrack::Fr(f) => tf::MaxTrackSizingFunction::Fraction(*f),
                _ => tf::MaxTrackSizingFunction::Auto,
            };
            tf::minmax(min, max)
        }
    }
}

fn parse_html_dim_attr(val: &str) -> Option<Length> {
    let t = val.trim();
    if let Some(p) = t.strip_suffix('%') {
        p.trim().parse::<f32>().ok().map(Length::Pct)
    } else if let Some(px) = t.strip_suffix("px") {
        px.trim().parse::<f32>().ok().map(Length::Px)
    } else {
        t.parse::<f32>().ok().map(Length::Px)
    }
}

fn build_taffy_style(
    doc: &Document,
    node_id: NodeId,
    st: &ComputedStyle,
    tag: &str,
    force_row_wrap: bool,
) -> tf::Style {
    let node = doc.node(node_id);
    let mut ts = tf::Style::default();

    // Honor legacy HTML `width` / `height` attributes (critical for Hacker News & Wikipedia tables!)
    let mut eff_w = st.width;
    let mut eff_h = st.height;
    if eff_w == Length::Auto
        && let Some(attr_w) = node.and_then(|n| n.attr("width")).and_then(parse_html_dim_attr)
    {
        eff_w = attr_w;
    }
    if eff_h == Length::Auto
        && let Some(attr_h) = node.and_then(|n| n.attr("height")).and_then(parse_html_dim_attr)
    {
        eff_h = attr_h;
    }

    ts.display = match st.display {
        Display::None => tf::Display::None,
        Display::Flex | Display::InlineFlex => tf::Display::Flex,
        Display::Grid | Display::InlineGrid => tf::Display::Grid,
        Display::Table | Display::TableRow | Display::TableCell => tf::Display::Flex,
        _ => {
            if force_row_wrap {
                tf::Display::Flex
            } else {
                tf::Display::Block
            }
        }
    };

    if matches!(st.display, Display::Table) {
        ts.flex_direction = tf::FlexDirection::Column;
    } else if matches!(st.display, Display::TableRow) {
        ts.flex_direction = tf::FlexDirection::Row;
        ts.align_items = Some(tf::AlignItems::FlexStart);
        if eff_w == Length::Auto {
            eff_w = Length::Pct(100.0);
        }
    } else if matches!(st.display, Display::TableCell) {
        ts.flex_direction = tf::FlexDirection::Column;
        ts.flex_shrink = 1.0;
        if eff_w == Length::Auto {
            ts.flex_grow = 0.0;
        }
    } else if force_row_wrap {
        ts.flex_direction = tf::FlexDirection::Row;
        ts.flex_wrap = tf::FlexWrap::Wrap;
        ts.align_items = Some(tf::AlignItems::Center);
        ts.gap = tf::Size {
            width: tf::LengthPercentage::Length(6.0),
            height: tf::LengthPercentage::Length(4.0),
        };
        if st.text_align == TextAlign::Center {
            ts.justify_content = Some(tf::JustifyContent::Center);
        }
    } else if matches!(st.display, Display::Flex | Display::InlineFlex) {
        ts.flex_direction = match st.flex_direction {
            FlexDirection::Row => tf::FlexDirection::Row,
            FlexDirection::RowReverse => tf::FlexDirection::RowReverse,
            FlexDirection::Column => tf::FlexDirection::Column,
            FlexDirection::ColumnReverse => tf::FlexDirection::ColumnReverse,
        };
        ts.flex_wrap = match st.flex_wrap {
            FlexWrap::NoWrap => tf::FlexWrap::NoWrap,
            FlexWrap::Wrap => tf::FlexWrap::Wrap,
            FlexWrap::WrapReverse => tf::FlexWrap::WrapReverse,
        };
        ts.justify_content = Some(match st.justify_content {
            JustifyContent::FlexStart => tf::JustifyContent::FlexStart,
            JustifyContent::FlexEnd => tf::JustifyContent::FlexEnd,
            JustifyContent::Center => tf::JustifyContent::Center,
            JustifyContent::SpaceBetween => tf::JustifyContent::SpaceBetween,
            JustifyContent::SpaceAround => tf::JustifyContent::SpaceAround,
            JustifyContent::SpaceEvenly => tf::JustifyContent::SpaceEvenly,
        });
        ts.align_items = Some(match st.align_items {
            AlignItems::Stretch => tf::AlignItems::Stretch,
            AlignItems::FlexStart => tf::AlignItems::FlexStart,
            AlignItems::FlexEnd => tf::AlignItems::FlexEnd,
            AlignItems::Center => tf::AlignItems::Center,
            AlignItems::Baseline => tf::AlignItems::Baseline,
        });
    } else if matches!(st.display, Display::Grid | Display::InlineGrid) {
        ts.grid_template_columns = st.grid_template_columns.iter().map(map_track).collect();
        ts.grid_template_rows = st.grid_template_rows.iter().map(map_track).collect();
        ts.align_items = Some(match st.align_items {
            AlignItems::Stretch => tf::AlignItems::Stretch,
            AlignItems::FlexStart => tf::AlignItems::FlexStart,
            AlignItems::FlexEnd => tf::AlignItems::FlexEnd,
            AlignItems::Center => tf::AlignItems::Center,
            AlignItems::Baseline => tf::AlignItems::Baseline,
        });
    }

    if let Some(aself) = st.align_self {
        ts.align_self = Some(match aself {
            AlignItems::Stretch => tf::AlignSelf::Stretch,
            AlignItems::FlexStart => tf::AlignSelf::FlexStart,
            AlignItems::FlexEnd => tf::AlignSelf::FlexEnd,
            AlignItems::Center => tf::AlignSelf::Center,
            AlignItems::Baseline => tf::AlignSelf::Baseline,
        });
    }

    ts.flex_grow = st.flex_grow;
    ts.flex_shrink = st.flex_shrink;
    ts.flex_basis = map_dim(st.flex_basis);

    if st.row_gap > 0.0 || st.column_gap > 0.0 {
        ts.gap = tf::Size {
            width: tf::LengthPercentage::Length(st.column_gap),
            height: tf::LengthPercentage::Length(st.row_gap),
        };
    }

    if let Some(gs) = st.grid_column_start {
        ts.grid_column.start = tf::GridPlacement::Line(gs.into());
    }
    if let Some(ge) = st.grid_column_end {
        ts.grid_column.end = tf::GridPlacement::Line(ge.into());
    }
    if let Some(rs) = st.grid_row_start {
        ts.grid_row.start = tf::GridPlacement::Line(rs.into());
    }
    if let Some(re) = st.grid_row_end {
        ts.grid_row.end = tf::GridPlacement::Line(re.into());
    }

    ts.box_sizing = match st.box_sizing {
        BoxSizing::ContentBox => tf::BoxSizing::ContentBox,
        BoxSizing::BorderBox => tf::BoxSizing::BorderBox,
    };

    ts.position = match st.position {
        Position::Absolute | Position::Fixed => tf::Position::Absolute,
        _ => tf::Position::Relative,
    };
    ts.inset = tf::Rect {
        left: map_inset(st.left),
        right: map_inset(st.right),
        top: map_inset(st.top),
        bottom: map_inset(st.bottom),
    };

    ts.size = tf::Size {
        width: map_dim(eff_w),
        height: map_dim(eff_h),
    };
    ts.min_size = tf::Size {
        width: map_dim(st.min_width),
        height: map_dim(st.min_height),
    };
    ts.max_size = tf::Size {
        width: map_dim(st.max_width),
        height: map_dim(st.max_height),
    };

    ts.margin = tf::Rect {
        left: if st.margin_left_auto || tag == "center" {
            tf::LengthPercentageAuto::Auto
        } else {
            tf::LengthPercentageAuto::Length(st.margin_left)
        },
        right: if st.margin_right_auto || tag == "center" {
            tf::LengthPercentageAuto::Auto
        } else {
            tf::LengthPercentageAuto::Length(st.margin_right)
        },
        top: tf::LengthPercentageAuto::Length(st.margin_top),
        bottom: tf::LengthPercentageAuto::Length(st.margin_bottom),
    };

    ts.padding = tf::Rect {
        left: tf::LengthPercentage::Length(st.padding_left),
        right: tf::LengthPercentage::Length(st.padding_right),
        top: tf::LengthPercentage::Length(st.padding_top),
        bottom: tf::LengthPercentage::Length(st.padding_bottom),
    };

    ts.border = tf::Rect {
        left: tf::LengthPercentage::Length(st.border_left_width),
        right: tf::LengthPercentage::Length(st.border_right_width),
        top: tf::LengthPercentage::Length(st.border_top_width),
        bottom: tf::LengthPercentage::Length(st.border_bottom_width),
    };

    ts.overflow = taffy::Point {
        x: match st.overflow_x {
            Overflow::Hidden => taffy::Overflow::Hidden,
            Overflow::Scroll | Overflow::Auto => taffy::Overflow::Scroll,
            Overflow::Visible => taffy::Overflow::Visible,
        },
        y: match st.overflow_y {
            Overflow::Hidden => taffy::Overflow::Hidden,
            Overflow::Scroll | Overflow::Auto => taffy::Overflow::Scroll,
            Overflow::Visible => taffy::Overflow::Visible,
        },
    };

    ts
}

fn enrich_legacy_style(doc: &Document, node_id: NodeId, mut st: ComputedStyle) -> ComputedStyle {
    if let Some(n) = doc.node(node_id) {
        if let Some(bg) = n.attr("bgcolor")
            && st.background_color.a == 0
            && let Some(c) = parse_hex_legacy(bg)
        {
            st.background_color = c;
        }
        if let Some(align) = n.attr("align") {
            match align.to_ascii_lowercase().as_str() {
                "center" => st.text_align = TextAlign::Center,
                "right" => st.text_align = TextAlign::Right,
                _ => {}
            }
        }
    }
    st
}

fn parse_hex_legacy(s: &str) -> Option<Color> {
    let t = s.trim().trim_start_matches('#');
    if t.len() == 6 {
        let r = u8::from_str_radix(&t[0..2], 16).ok()?;
        let g = u8::from_str_radix(&t[2..4], 16).ok()?;
        let b = u8::from_str_radix(&t[4..6], 16).ok()?;
        return Some(Color::rgb(r, g, b));
    }
    None
}

struct BuildCtx<'a> {
    doc: &'a Document,
    styles: &'a StyleTree,
    fonts: &'a FontStore,
    intrinsic: &'a IntrinsicSizeMap,
    taffy: tf::TaffyTree<TaffyLeafKind>,
}

impl<'a> BuildCtx<'a> {
    fn build_element(&mut self, node_id: NodeId, inherited_href: Option<String>) -> Option<tf::NodeId> {
        let node = self.doc.node(node_id)?;
        let tag = node.tag_name()?.to_string();
        let st = enrich_legacy_style(
            self.doc,
            node_id,
            self.styles.get(node_id).cloned().unwrap_or_default(),
        );
        if st.display == Display::None || node.attr("hidden").is_some() {
            return None;
        }
        if matches!(
            tag.as_str(),
            "head" | "script" | "style" | "noscript" | "template" | "meta" | "link" | "title"
        ) {
            return None;
        }
        if tag == "input"
            && node
                .attr("type")
                .is_some_and(|t| t.eq_ignore_ascii_case("hidden"))
        {
            return None;
        }

        let href = if tag == "a" {
            node.attr("href")
                .map(String::from)
                .or(inherited_href)
        } else {
            inherited_href
        };

        // Replaced & interactive widgets
        match tag.as_str() {
            "hr" => {
                let mut ts = build_taffy_style(self.doc, node_id, &st, &tag, false);
                ts.size.height = tf::Dimension::Length(1.0);
                return self
                    .taffy
                    .new_leaf_with_context(ts, TaffyLeafKind::Hr { node_id })
                    .ok();
            }
            "img" => {
                let src = node.attr("src").unwrap_or("").to_string();
                let (iw, ih) = self
                    .intrinsic
                    .get(&node_id)
                    .copied()
                    .unwrap_or_else(|| {
                        let w = node
                            .attr("width")
                            .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                            .unwrap_or(0.0);
                        let h = node
                            .attr("height")
                            .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                            .unwrap_or(0.0);
                        if w > 0.0 && h > 0.0 {
                            (w, h)
                        } else if src.is_empty() {
                            (0.0, 0.0)
                        } else {
                            (24.0, 24.0)
                        }
                    });
                if iw <= 0.5 && ih <= 0.5 {
                    return None;
                }
                let ts = build_taffy_style(self.doc, node_id, &st, &tag, false);
                return self
                    .taffy
                    .new_leaf_with_context(
                        ts,
                        TaffyLeafKind::Image {
                            node_id,
                            src,
                            intrinsic_w: iw,
                            intrinsic_h: ih,
                            href,
                        },
                    )
                    .ok();
            }
            "svg" => {
                let markup = self.doc.serialize_outer_html(node_id);
                let (iw, ih) = self
                    .intrinsic
                    .get(&node_id)
                    .copied()
                    .unwrap_or_else(|| {
                        let w = node
                            .attr("width")
                            .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                            .unwrap_or(92.0);
                        let h = node
                            .attr("height")
                            .and_then(|v| v.trim_end_matches("px").parse::<f32>().ok())
                            .unwrap_or(30.0);
                        (w.clamp(12.0, 480.0), h.clamp(12.0, 260.0))
                    });
                let mut ts = build_taffy_style(self.doc, node_id, &st, &tag, false);
                if matches!(st.max_height, Length::Pct(_)) {
                    ts.max_size.height = tf::Dimension::Auto;
                }
                if !matches!(st.width, Length::Px(_)) {
                    ts.size.width = tf::Dimension::Length(iw);
                }
                if !matches!(st.height, Length::Px(_)) {
                    ts.size.height = tf::Dimension::Length(ih);
                }
                ts.flex_shrink = 0.0;
                return self
                    .taffy
                    .new_leaf_with_context(
                        ts,
                        TaffyLeafKind::Svg {
                            node_id,
                            markup,
                            intrinsic_w: iw,
                            intrinsic_h: ih,
                            href,
                        },
                    )
                    .ok();
            }
            "input" | "textarea" => {
                let input_type = node
                    .attr("type")
                    .unwrap_or(if tag == "textarea" { "textarea" } else { "text" })
                    .to_ascii_lowercase();
                let value = self.doc.input_value(node_id);
                let placeholder = node.attr("placeholder").unwrap_or("").to_string();
                let focused = self.doc.focused_node == Some(node_id);
                let checked = match &node.kind {
                    NodeKind::Element { checked, .. } => *checked,
                    _ => false,
                };
                if input_type == "submit" || input_type == "button" {
                    let label = if value.is_empty() {
                        String::from("Submit")
                    } else {
                        value
                    };
                    let ts = build_taffy_style(self.doc, node_id, &st, "button", false);
                    return self
                        .taffy
                        .new_leaf_with_context(
                            ts,
                            TaffyLeafKind::Button {
                                node_id,
                                label,
                                font_size: st.font_size,
                                bold: st.font_weight >= 600,
                                href,
                            },
                        )
                        .ok();
                }
                let (iw, ih) = if input_type == "checkbox" || input_type == "radio" {
                    (16.0, 16.0)
                } else if tag == "textarea" {
                    (320.0, 84.0)
                } else {
                    (280.0, 34.0)
                };
                let ts = build_taffy_style(self.doc, node_id, &st, &tag, false);
                return self
                    .taffy
                    .new_leaf_with_context(
                        ts,
                        TaffyLeafKind::Input {
                            node_id,
                            input_type,
                            value,
                            placeholder,
                            focused,
                            checked,
                            intrinsic_w: iw,
                            intrinsic_h: ih,
                        },
                    )
                    .ok();
            }
            "button" => {
                let label = self.doc.text_content(node_id).trim().to_string();
                let ts = build_taffy_style(self.doc, node_id, &st, &tag, false);
                return self
                    .taffy
                    .new_leaf_with_context(
                        ts,
                        TaffyLeafKind::Button {
                            node_id,
                            label,
                            font_size: st.font_size,
                            bold: st.font_weight >= 600,
                            href,
                        },
                    )
                    .ok();
            }
            _ => {}
        }

        // Pure inline-only container -> single styled word-wrapping InlineFlow leaf!
        if !matches!(
            st.display,
            Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid | Display::Table | Display::TableRow
        ) && is_inline_only_subtree(self.doc, self.styles, &node.children)
        {
            let mut pieces = Vec::new();
            let pre = tag == "pre";
            if let Some(before) = &st.before_content
                && !before.is_empty()
            {
                pieces.push(RawInlinePiece {
                    node_id,
                    text: before.clone(),
                    color: st.color,
                    bg_color: Color::TRANSPARENT,
                    font_size: st.font_size,
                    bold: st.font_weight >= 600,
                    mono: st.font_monospace,
                    underline: false,
                    line_through: false,
                    href: href.clone(),
                    hard_break: false,
                    preformatted: false,
                });
            }
            collect_inline_pieces(self.doc, self.styles, &node.children, href.clone(), pre, &mut pieces);
            if let Some(after) = &st.after_content
                && !after.is_empty()
            {
                pieces.push(RawInlinePiece {
                    node_id,
                    text: after.clone(),
                    color: st.color,
                    bg_color: Color::TRANSPARENT,
                    font_size: st.font_size,
                    bold: st.font_weight >= 600,
                    mono: st.font_monospace,
                    underline: false,
                    line_through: false,
                    href: href.clone(),
                    hard_break: false,
                    preformatted: false,
                });
            }
            let ts = build_taffy_style(self.doc, node_id, &st, &tag, false);
            return self
                .taffy
                .new_leaf_with_context(
                    ts,
                    TaffyLeafKind::InlineFlow {
                        owner_id: node_id,
                        pieces,
                        text_align: st.text_align,
                        line_height: st.line_height,
                        href,
                        is_owner_box: true,
                    },
                )
                .ok();
        }

        // Mixed container (block/flex/grid/table/inline-with-widgets)
        let is_structured_container = matches!(
            st.display,
            Display::Flex
                | Display::InlineFlex
                | Display::Grid
                | Display::InlineGrid
                | Display::Table
                | Display::TableRow
        );

        let mut taffy_children: Vec<tf::NodeId> = Vec::new();
        let mut pending_inline: Vec<NodeId> = Vec::new();

        let flush_inline = |this: &mut Self,
                            pending: &mut Vec<NodeId>,
                            out_kids: &mut Vec<tf::NodeId>,
                            owner_id: NodeId,
                            owner_st: &ComputedStyle,
                            href_opt: &Option<String>| {
            if pending.is_empty() {
                return;
            }
            let batch = std::mem::take(pending);
            let mut pieces = Vec::new();
            collect_inline_pieces(this.doc, this.styles, &batch, href_opt.clone(), false, &mut pieces);
            if pieces.iter().any(|p| !p.text.trim().is_empty() || p.hard_break)
                && let Ok(leaf) = this.taffy.new_leaf_with_context(
                    tf::Style::default(),
                    TaffyLeafKind::InlineFlow {
                        owner_id,
                        pieces,
                        text_align: owner_st.text_align,
                        line_height: owner_st.line_height,
                        href: href_opt.clone(),
                        is_owner_box: false,
                    },
                )
            {
                out_kids.push(leaf);
            }
        };

        let mut all_children_are_inline_widgets = !is_structured_container && !node.children.is_empty();
        for &cid in &node.children {
            let Some(cn) = self.doc.node(cid) else { continue };
            match &cn.kind {
                NodeKind::Text(t) => {
                    if !t.trim().is_empty() {
                        pending_inline.push(cid);
                    }
                }
                NodeKind::Element { tag: ctag, .. } => {
                    let cst = self.styles.get(cid).cloned().unwrap_or_default();
                    if cst.display == Display::None || cn.attr("hidden").is_some() {
                        continue;
                    }
                    let is_pure_inline_el = !is_structured_container
                        && cst.display == Display::Inline
                        && !is_replaced_or_widget(ctag)
                        && !has_block_or_widget(self.doc, self.styles, &cn.children);

                    if is_pure_inline_el {
                        pending_inline.push(cid);
                    } else {
                        if !is_replaced_or_widget(ctag) && cst.display != Display::InlineBlock && cst.display != Display::Inline {
                            all_children_are_inline_widgets = false;
                        }
                        flush_inline(self, &mut pending_inline, &mut taffy_children, node_id, &st, &href);
                        if let Some(child_tf) = self.build_element(cid, href.clone()) {
                            taffy_children.push(child_tf);
                        }
                    }
                }
                _ => {}
            }
        }
        flush_inline(self, &mut pending_inline, &mut taffy_children, node_id, &st, &href);

        // If a form/div holds only inline buttons/inputs (like Google search buttons), lay them out in a wrapping row!
        let force_row = all_children_are_inline_widgets && taffy_children.len() > 1 && tag != "body" && tag != "html";
        let ts = build_taffy_style(self.doc, node_id, &st, &tag, force_row);
        let tnode = self
            .taffy
            .new_with_children(ts, &taffy_children)
            .ok()?;
        let _ = self.taffy.set_node_context(
            tnode,
            Some(TaffyLeafKind::Container {
                node_id,
                href,
            }),
        );
        Some(tnode)
    }

    #[allow(clippy::too_many_arguments)]
    fn collect_boxes(
        &self,
        tnode: tf::NodeId,
        origin_x: f32,
        origin_y: f32,
        clip: Option<Rect>,
        out: &mut Vec<LayoutBox>,
        node_rects: &mut HashMap<NodeId, Rect>,
        order: &mut usize,
    ) {
        let Ok(layout) = self.taffy.layout(tnode) else {
            return;
        };
        let x = origin_x + layout.location.x;
        let y = origin_y + layout.location.y;
        let w = layout.size.width;
        let h = layout.size.height;
        let rect = Rect { x, y, w, h };

        let content_rect = Rect {
            x: x + layout.border.left + layout.padding.left,
            y: y + layout.border.top + layout.padding.top,
            w: (w - layout.border.left - layout.border.right - layout.padding.left - layout.padding.right)
                .max(0.0),
            h: (h - layout.border.top - layout.border.bottom - layout.padding.top - layout.padding.bottom)
                .max(0.0),
        };

        let mut next_clip = clip;

        if let Some(ctx) = self.taffy.get_node_context(tnode) {
            match ctx {
                TaffyLeafKind::Container { node_id, href } => {
                    let st = enrich_legacy_style(
                        self.doc,
                        *node_id,
                        self.styles.get(*node_id).cloned().unwrap_or_default(),
                    );
                    let tag = self
                        .doc
                        .node(*node_id)
                        .and_then(|n| n.tag_name())
                        .unwrap_or("div")
                        .to_string();
                    node_rects.insert(*node_id, rect);
                    if matches!(st.overflow_x, Overflow::Hidden | Overflow::Scroll | Overflow::Auto)
                        || matches!(st.overflow_y, Overflow::Hidden | Overflow::Scroll | Overflow::Auto)
                    {
                        next_clip = Some(match clip {
                            Some(prev) => prev.intersect(rect),
                            None => rect,
                        });
                    }
                    *order += 1;
                    out.push(LayoutBox {
                        node_id: *node_id,
                        tag,
                        rect,
                        content_rect,
                        clip_rect: clip,
                        z_index: st.z_index,
                        style: st,
                        kind: BoxKind::Container,
                        href: href.clone(),
                        tree_order: *order,
                    });
                }
                TaffyLeafKind::InlineFlow {
                    owner_id,
                    pieces,
                    text_align,
                    line_height,
                    href,
                    is_owner_box,
                } => {
                    let st = enrich_legacy_style(
                        self.doc,
                        *owner_id,
                        self.styles.get(*owner_id).cloned().unwrap_or_default(),
                    );
                    let tag = self
                        .doc
                        .node(*owner_id)
                        .and_then(|n| n.tag_name())
                        .unwrap_or("p")
                        .to_string();
                    if *is_owner_box {
                        node_rects.insert(*owner_id, rect);
                    }
                    let (mut spans, _, _) = layout_inline_pieces(
                        pieces,
                        (content_rect.w + 2.5).max(24.0),
                        *text_align,
                        *line_height,
                        self.fonts,
                    );
                    for sp in &mut spans {
                        sp.x += content_rect.x;
                        sp.y += content_rect.y;
                        node_rects.entry(sp.node_id).or_insert(Rect {
                            x: sp.x,
                            y: sp.y,
                            w: sp.w,
                            h: sp.h,
                        });
                    }
                    let box_style = if *is_owner_box {
                        st.clone()
                    } else {
                        ComputedStyle {
                            color: st.color,
                            z_index: st.z_index,
                            opacity: st.opacity,
                            ..ComputedStyle::default()
                        }
                    };
                    let self_clip = if *is_owner_box
                        && (matches!(st.overflow_x, Overflow::Hidden | Overflow::Scroll | Overflow::Auto)
                            || matches!(st.overflow_y, Overflow::Hidden | Overflow::Scroll | Overflow::Auto))
                    {
                        Some(match clip {
                            Some(prev) => prev.intersect(content_rect),
                            None => content_rect,
                        })
                    } else {
                        clip
                    };
                    *order += 1;
                    out.push(LayoutBox {
                        node_id: *owner_id,
                        tag,
                        rect,
                        content_rect,
                        clip_rect: self_clip,
                        z_index: box_style.z_index,
                        style: box_style,
                        kind: BoxKind::InlineText(spans),
                        href: href.clone(),
                        tree_order: *order,
                    });
                }
                TaffyLeafKind::Image { node_id, src, href, .. } => {
                    let st = self.styles.get(*node_id).cloned().unwrap_or_default();
                    node_rects.insert(*node_id, rect);
                    *order += 1;
                    out.push(LayoutBox {
                        node_id: *node_id,
                        tag: String::from("img"),
                        rect,
                        content_rect,
                        clip_rect: clip,
                        z_index: st.z_index,
                        style: st,
                        kind: BoxKind::Image { src: src.clone() },
                        href: href.clone(),
                        tree_order: *order,
                    });
                }
                TaffyLeafKind::Svg { node_id, markup, href, .. } => {
                    let st = self.styles.get(*node_id).cloned().unwrap_or_default();
                    node_rects.insert(*node_id, rect);
                    *order += 1;
                    out.push(LayoutBox {
                        node_id: *node_id,
                        tag: String::from("svg"),
                        rect,
                        content_rect,
                        clip_rect: clip,
                        z_index: st.z_index,
                        style: st,
                        kind: BoxKind::Svg {
                            markup: markup.clone(),
                        },
                        href: href.clone(),
                        tree_order: *order,
                    });
                }
                TaffyLeafKind::Input {
                    node_id,
                    input_type,
                    value,
                    placeholder,
                    focused,
                    checked,
                    ..
                } => {
                    let st = self.styles.get(*node_id).cloned().unwrap_or_default();
                    node_rects.insert(*node_id, rect);
                    *order += 1;
                    out.push(LayoutBox {
                        node_id: *node_id,
                        tag: String::from("input"),
                        rect,
                        content_rect,
                        clip_rect: clip,
                        z_index: st.z_index,
                        style: st,
                        kind: BoxKind::Input {
                            input_type: input_type.clone(),
                            value: value.clone(),
                            placeholder: placeholder.clone(),
                            focused: *focused,
                            checked: *checked,
                        },
                        href: None,
                        tree_order: *order,
                    });
                }
                TaffyLeafKind::Button { node_id, label, href, .. } => {
                    let st = self.styles.get(*node_id).cloned().unwrap_or_default();
                    node_rects.insert(*node_id, rect);
                    *order += 1;
                    out.push(LayoutBox {
                        node_id: *node_id,
                        tag: String::from("button"),
                        rect,
                        content_rect,
                        clip_rect: clip,
                        z_index: st.z_index,
                        style: st,
                        kind: BoxKind::Button {
                            label: label.clone(),
                        },
                        href: href.clone(),
                        tree_order: *order,
                    });
                }
                TaffyLeafKind::Hr { node_id } => {
                    let st = self.styles.get(*node_id).cloned().unwrap_or_default();
                    node_rects.insert(*node_id, rect);
                    *order += 1;
                    out.push(LayoutBox {
                        node_id: *node_id,
                        tag: String::from("hr"),
                        rect,
                        content_rect,
                        clip_rect: clip,
                        z_index: st.z_index,
                        style: st,
                        kind: BoxKind::Hr,
                        href: None,
                        tree_order: *order,
                    });
                }
            }
        }

        if let Ok(children) = self.taffy.children(tnode) {
            for ch in children {
                self.collect_boxes(ch, x, y, next_clip, out, node_rects, order);
            }
        }
    }
}

/// Computes full CSS Flexbox + CSS Grid + Block + Inline + Table layout for a `Document`.
pub fn compute_layout(
    doc: &Document,
    styles: &StyleTree,
    fonts: &FontStore,
    viewport_w: f32,
    viewport_h: f32,
    intrinsic: &IntrinsicSizeMap,
) -> LayoutTree {
    let mut ctx = BuildCtx {
        doc,
        styles,
        fonts,
        intrinsic,
        taffy: tf::TaffyTree::new(),
    };

    let root_dom = doc
        .document_element()
        .or_else(|| doc.body())
        .unwrap_or(doc.root);
    let Some(root_tf) = ctx.build_element(root_dom, None) else {
        return LayoutTree {
            boxes: Vec::new(),
            node_rects: HashMap::new(),
            content_width: viewport_w,
            content_height: viewport_h,
        };
    };

    // Pin root `<html>` width to viewport width so percentage widths & centering resolve cleanly!
    if let Ok(mut rs) = ctx.taffy.style(root_tf).cloned() {
        rs.size.width = tf::Dimension::Length(viewport_w);
        rs.min_size.height = tf::Dimension::Length(viewport_h);
        let _ = ctx.taffy.set_style(root_tf, rs);
    }

    let available = tf::Size {
        width: tf::AvailableSpace::Definite(viewport_w),
        height: tf::AvailableSpace::MaxContent,
    };

    let fonts_ref = ctx.fonts;
    let _ = ctx.taffy.compute_layout_with_measure(
        root_tf,
        available,
        |known_dimensions, available_space, _node_id, node_context, _style| {
            let Some(leaf) = node_context else {
                return tf::Size::ZERO;
            };
            match leaf {
                TaffyLeafKind::InlineFlow {
                    pieces,
                    text_align,
                    line_height,
                    ..
                } => {
                    let max_w = known_dimensions.width.unwrap_or_else(|| match available_space.width {
                        tf::AvailableSpace::Definite(w) => w.max(24.0),
                        tf::AvailableSpace::MinContent => {
                            let mut widest = 32.0f32;
                            for p in pieces.iter() {
                                for word in p.text.split_whitespace() {
                                    let ww = fonts_ref.measure_text(word, p.font_size, p.bold, p.mono);
                                    if ww > widest {
                                        widest = ww;
                                    }
                                }
                            }
                            widest.min(viewport_w)
                        }
                        tf::AvailableSpace::MaxContent => viewport_w,
                    });
                    let (_, used_w, used_h) =
                        layout_inline_pieces(pieces, max_w, *text_align, *line_height, fonts_ref);
                    tf::Size {
                        width: known_dimensions.width.unwrap_or((used_w + 3.0).ceil()),
                        height: known_dimensions.height.unwrap_or(used_h.ceil()),
                    }
                }
                TaffyLeafKind::Image {
                    intrinsic_w,
                    intrinsic_h,
                    ..
                }
                | TaffyLeafKind::Svg {
                    intrinsic_w,
                    intrinsic_h,
                    ..
                } => {
                    let max_w = match available_space.width {
                        tf::AvailableSpace::Definite(w) => w.max(16.0),
                        _ => viewport_w,
                    };
                    let mut w = known_dimensions.width.unwrap_or(*intrinsic_w);
                    let mut h = known_dimensions.height.unwrap_or(*intrinsic_h);
                    if w > max_w && w > 0.0 {
                        let scale = max_w / w;
                        w = max_w;
                        if known_dimensions.height.is_none() {
                            h *= scale;
                        }
                    }
                    tf::Size { width: w, height: h }
                }
                TaffyLeafKind::Input {
                    intrinsic_w,
                    intrinsic_h,
                    ..
                } => tf::Size {
                    width: known_dimensions.width.unwrap_or(*intrinsic_w),
                    height: known_dimensions.height.unwrap_or(*intrinsic_h),
                },
                TaffyLeafKind::Button {
                    label,
                    font_size,
                    bold,
                    ..
                } => {
                    let tw = fonts_ref.measure_text(label, *font_size, *bold, false);
                    let (_, lh) = fonts_ref.line_metrics(*font_size, *bold, false);
                    tf::Size {
                        width: known_dimensions.width.unwrap_or(tw.max(32.0)),
                        height: known_dimensions.height.unwrap_or(lh.max(20.0)),
                    }
                }
                TaffyLeafKind::Hr { .. } => tf::Size {
                    width: known_dimensions.width.unwrap_or(viewport_w),
                    height: 1.0,
                },
                TaffyLeafKind::Container { .. } => tf::Size::ZERO,
            }
        },
    );

    let mut boxes = Vec::new();
    let mut node_rects = HashMap::new();
    let mut order = 0usize;
    ctx.collect_boxes(root_tf, 0.0, 0.0, None, &mut boxes, &mut node_rects, &mut order);

    let mut content_h = viewport_h;
    for b in &boxes {
        let bottom = b.rect.y + b.rect.h;
        if bottom > content_h {
            content_h = bottom;
        }
    }

    LayoutTree {
        boxes,
        node_rects,
        content_width: viewport_w,
        content_height: content_h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_css::{MediaContext, compute_styles};

    #[test]
    fn taffy_css_grid_and_flexbox_layout() {
        let html = r#"<!doctype html><html><head><style>
            .grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 16px; width: 932px; }
            .card { padding: 16px; border-radius: 12px; background-color: #f8fafc; }
        </style></head><body>
            <div class="grid">
                <div id="c1" class="card">Card One</div>
                <div id="c2" class="card">Card Two</div>
                <div id="c3" class="card">Card Three</div>
            </div>
        </body></html>"#;
        let doc = Document::parse_html(html);
        let sheets = doc.collect_style_texts();
        let styles = compute_styles(&doc, &sheets, &MediaContext::default());
        let fonts = FontStore::load_system();
        let layout = compute_layout(&doc, &styles, &fonts, 1280.0, 800.0, &IntrinsicSizeMap::new());

        let r1 = layout.bounding_rect(doc.get_element_by_id("c1").unwrap());
        let r2 = layout.bounding_rect(doc.get_element_by_id("c2").unwrap());
        let r3 = layout.bounding_rect(doc.get_element_by_id("c3").unwrap());
        assert!((r1.w - 300.0).abs() < 2.0, "expected 300px grid track, got {}", r1.w);
        assert!((r2.x - (r1.x + r1.w + 16.0)).abs() < 2.0);
        assert!((r3.x - (r2.x + r2.w + 16.0)).abs() < 2.0);
        assert!((r1.y - r2.y).abs() < 1.0);
    }
}
