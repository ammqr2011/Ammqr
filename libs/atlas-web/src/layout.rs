// SPDX-License-Identifier: GPL-3.0-only

//! Ladybird `LibWeb/Layout` modeled 4-Context Layout Engine:
//! - Block Formatting Context (`BFC`: `mx-auto` centering, `max-width`, `space-y`, asymmetric padding/margin)
//! - Inline Formatting Context (`IFC`: horizontal line boxes, word wrapping, inline badges/links/icons/buttons)
//! - Flex Formatting Context (`Flexbox`: intrinsic child width, `flex-row`/`flex-col`, `justify-between`/`center`/`end`, `items-center`, `flex-1`, `shrink-0`, `flex-wrap`)
//! - Grid Formatting Context (`CSS Grid`: `grid-cols-1..12`, `col-span-*`, `col-span-full`, equal row card heights)
//! - Positioned overlays (`relative` + `absolute` badges without distorting normal flow; strict culling of hidden & closed `fixed` modals).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::css::{AlignItems, ComputedStyle, Display, FlexDir, Justify, Position, Rgba, StyleContext, TextAlign};
use crate::dom::{DomTree, NodeKind, collapse_whitespace};
use crate::paint::{PaintList, PaintOp, RenderDiagnostic};
use crate::resolve_url;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKind {
    Link,
    Button,
    Input,
}

#[derive(Clone, Debug)]
pub struct HitTarget {
    pub kind: HitKind,
    pub node_id: usize,
    pub dom_id: Option<String>,
    pub href: Option<String>,
    pub onclick: Option<String>,
    pub form_action: Option<String>,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Debug)]
pub struct InspectBox {
    pub node_id: usize,
    pub tag: String,
    pub dom_id: Option<String>,
    pub class_preview: String,
    pub href_or_src: Option<String>,
    pub text_preview: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub display: Display,
    pub font_size: u16,
    pub font_weight: u16,
    pub color: Rgba,
    pub bg: Option<Rgba>,
    pub pad: [i32; 4], // top, right, bottom, left
    pub mar: [i32; 4], // top, right, bottom, left
    pub border_radius: i32,
}

#[derive(Clone, Debug)]
pub struct LayoutResult {
    pub page_bg: Rgba,
    pub content_height: i32,
    pub paint_ops: Vec<PaintOp>,
    pub hit_targets: Vec<HitTarget>,
    pub inspect_boxes: Vec<InspectBox>,
    pub anchor_offsets: BTreeMap<String, i32>,
    pub inline_svgs: Vec<(String, String)>,
    pub rasterized_images: BTreeMap<String, (u32, u32, Vec<u8>)>,
    pub diagnostics: Vec<RenderDiagnostic>,
}

/// Exact ASCII (`0x20..=0x7E`) advance widths in thousandths of em extracted directly from
/// embedded `Inter-Regular.ttf` (weight 400) so `estimate_text_width` matches `TextEngine` within ±1px!
const INTER_REG_ADV: [u16; 95] = [
    281, 288, 466, 633, 642, 982, 644, 300, 365, 365, 501, 662, 288, 460, 288, 360,
    631, 407, 610, 618, 646, 593, 620, 566, 619, 620, 288, 302, 662, 662, 662, 511,
    966, 690, 654, 730, 722, 601, 590, 746, 743, 269, 571, 672, 565, 903, 753, 765,
    639, 765, 644, 642, 646, 744, 690, 985, 682, 679, 629, 365, 360, 365, 471, 456,
    323, 562, 612, 571, 612, 583, 370, 613, 591, 242, 242, 549, 242, 876, 591, 600,
    612, 612, 376, 528, 327, 591, 562, 818, 546, 562, 552, 426, 333, 426, 662,
];

/// Exact ASCII (`0x20..=0x7E`) advance widths in thousandths of em extracted directly from
/// embedded `Inter-SemiBold.ttf` (weight 600).
const INTER_SEMI_ADV: [u16; 95] = [
    252, 321, 523, 644, 650, 1004, 663, 326, 373, 373, 540, 673, 319, 465, 319, 379,
    660, 423, 623, 636, 666, 612, 640, 576, 640, 640, 319, 329, 673, 673, 673, 543,
    999, 728, 659, 737, 722, 605, 588, 749, 746, 277, 580, 703, 565, 922, 759, 769,
    645, 773, 652, 650, 660, 736, 728, 1020, 720, 713, 652, 373, 379, 373, 481, 469,
    351, 574, 624, 583, 624, 591, 389, 625, 612, 262, 262, 569, 262, 900, 612, 609,
    624, 624, 397, 549, 353, 612, 587, 839, 569, 588, 566, 455, 359, 455, 673,
];

/// Fast `#![no_std]` proportional text width estimator calibrated 1:1 to embedded `Inter` web fonts.
pub fn estimate_text_width(text: &str, font_size: u16, bold: bool, mono: bool) -> i32 {
    if text.is_empty() {
        return 0;
    }
    let fs = (font_size.max(9)) as f32;
    if mono {
        let count = text.chars().count() as f32;
        return ((count * fs * 0.60) + 0.99) as i32;
    }
    let table = if bold { &INTER_SEMI_ADV } else { &INTER_REG_ADV };
    let mut milli_em = 0u32;
    for ch in text.chars() {
        let cp = ch as u32;
        if (32..=126).contains(&cp) {
            let adv = table[(cp - 32) as usize];
            // Match TextEngine space minimum (`0.28em`)
            milli_em += if cp == 32 { adv.max(280) } else { adv } as u32;
        } else {
            milli_em += match ch {
                'ı' | 'İ' => 260,
                'ç' | 'ğ' | 'ö' | 'ş' | 'ü' => 590,
                'Ç' | 'Ğ' | 'Ö' | 'Ş' | 'Ü' => 730,
                '\u{00A0}' => 280,
                _ => 610,
            };
        }
    }
    let px = (milli_em as f32) * fs / 1000.0;
    ((px + 0.99) as i32).max(1)
}

/// Wraps text into crisp lines fitting `max_w`, returning `(lines, total_height)`.
fn wrap_text_lines(
    text: &str,
    max_w: i32,
    font_size: u16,
    bold: bool,
    mono: bool,
    line_height_x10: u16,
    nowrap: bool,
) -> (Vec<String>, i32) {
    let lh = (((font_size as i32) * (line_height_x10.max(11) as i32)) / 10).max(font_size as i32 + 4);
    let clean = collapse_whitespace(text);
    if clean.is_empty() {
        return (Vec::new(), 0);
    }
    if nowrap || max_w <= 24 {
        return (alloc::vec![clean], lh);
    }
    let mut lines = Vec::new();
    for para in clean.split('\n') {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else {
                let mut cand = String::with_capacity(cur.len() + 1 + word.len());
                cand.push_str(&cur);
                cand.push(' ');
                cand.push_str(word);
                if estimate_text_width(&cand, font_size, bold, mono) <= max_w {
                    cur = cand;
                } else {
                    lines.push(cur);
                    cur = word.to_string();
                }
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    let h = (lines.len() as i32) * lh;
    (lines, h)
}

struct LayoutCtx<'a> {
    dom: &'a DomTree,
    styles: &'a StyleContext,
    image_dims: &'a BTreeMap<String, (u32, u32)>,
    base_url: &'a str,
    paint: PaintList,
    hits: Vec<HitTarget>,
    inspect_boxes: Vec<InspectBox>,
    anchor_offsets: BTreeMap<String, i32>,
    inline_svgs: Vec<(String, String)>,
    rasterized_images: BTreeMap<String, (u32, u32, Vec<u8>)>,
    diagnostics: Vec<RenderDiagnostic>,
    measure_cache: BTreeMap<(usize, i32), i32>,
    dry_run: bool,
}

pub fn layout_and_paint(
    dom: &DomTree,
    styles: &StyleContext,
    image_dims: &BTreeMap<String, (u32, u32)>,
    base_url: &str,
    viewport_w: i32,
) -> LayoutResult {
    let vw = viewport_w.max(320);

    // Resolve authentic page canvas background from `html` -> `body` (defaults to crisp `#FFFFFF`!)
    let html_nid = dom.find_first_tag("html");
    let body_nid = dom.find_first_tag("body");
    let html_style = html_nid.map(|id| styles.compute_style(dom, id, None));
    let body_style = body_nid.map(|id| styles.compute_style(dom, id, html_style.as_ref()));

    let page_bg = body_style
        .as_ref()
        .and_then(|s| s.bg)
        .filter(|c| c.a > 0)
        .or_else(|| html_style.as_ref().and_then(|s| s.bg).filter(|c| c.a > 0))
        .unwrap_or(Rgba::WHITE);

    let mut ctx = LayoutCtx {
        dom,
        styles,
        image_dims,
        base_url,
        paint: PaintList::new(),
        hits: Vec::new(),
        inspect_boxes: Vec::new(),
        anchor_offsets: BTreeMap::new(),
        inline_svgs: Vec::new(),
        rasterized_images: BTreeMap::new(),
        diagnostics: Vec::new(),
        measure_cache: BTreeMap::new(),
        dry_run: false,
    };

    let root_nid = body_nid.or(html_nid).unwrap_or(0);
    let root_style = body_style
        .or(html_style)
        .unwrap_or_else(|| ComputedStyle::inherit_from(None));

    let mut cur_y = root_style.pad_t + root_style.mar_t;
    let body_w = root_style
        .width_px
        .unwrap_or(vw)
        .min(root_style.max_width_px.unwrap_or(vw))
        .min(vw)
        .max(160);
    let body_x = if (root_style.margin_auto_x || (root_style.margin_auto_l && root_style.margin_auto_r)) && body_w < vw {
        (vw - body_w) / 2
    } else {
        root_style.mar_l
    };
    let inner_x = body_x + root_style.pad_l;
    let inner_w = (body_w - root_style.pad_l - root_style.pad_r).max(160);

    ctx.layout_children_flow(root_nid, &root_style, inner_x, &mut cur_y, inner_w, None);

    let content_height = (cur_y + root_style.pad_b + 32).max(240);
    LayoutResult {
        page_bg,
        content_height,
        paint_ops: ctx.paint.ops,
        hit_targets: ctx.hits,
        inspect_boxes: ctx.inspect_boxes,
        anchor_offsets: ctx.anchor_offsets,
        inline_svgs: ctx.inline_svgs,
        rasterized_images: ctx.rasterized_images,
        diagnostics: ctx.diagnostics,
    }
}

/// Extracts the best URL candidate from an HTML5 `srcset` attribute without splitting inside
/// `data:image/*;base64,...` or Cloudflare/Cloudinary comma-containing CDN transform paths!
pub fn first_srcset_url(srcset: &str) -> Option<&str> {
    let s = srcset.trim_start();
    if s.is_empty() {
        return None;
    }
    // In HTML5 srcset syntax, a URL starts at non-whitespace (ignoring leading commas) and runs until whitespace
    // (or end of string); for non-data URLs a trailing comma right after the URL separates candidates.
    let s = s.trim_start_matches(',');
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    let end = s.find(char::is_whitespace).unwrap_or(s.len());
    let candidate = if s.starts_with("data:") {
        &s[..end]
    } else {
        s[..end].trim_end_matches(',')
    };
    if candidate.is_empty() { None } else { Some(candidate) }
}

/// Resolves image `src` from `<img src/data-src/srcset>` or enclosing `<picture><source srcset>` (supporting WebP & `data:image/*`!).
pub fn resolve_image_src(dom: &DomTree, nid: usize, base_url: &str) -> Option<String> {
    let node = dom.nodes.get(nid)?;
    if node.tag() == Some("picture") {
        // Prefer `<source type="image/webp" srcset>` or first `<source srcset>`, else child `<img>`
        let mut fallback_source: Option<&str> = None;
        let mut fallback_img: Option<usize> = None;
        for &cid in &node.children {
            let Some(cn) = dom.nodes.get(cid) else { continue };
            match cn.tag() {
                Some("source") => {
                    if let Some(u) = cn.attr("srcset").and_then(first_srcset_url) {
                        if cn.attr("type").is_some_and(|t| t.contains("webp") || t.contains("svg") || t.contains("png")) {
                            return if u.starts_with("data:") { Some(u.to_string()) } else { resolve_url(base_url, u) };
                        }
                        if fallback_source.is_none() {
                            fallback_source = Some(u);
                        }
                    }
                }
                Some("img") => fallback_img = Some(cid),
                _ => {}
            }
        }
        if let Some(u) = fallback_source {
            return if u.starts_with("data:") { Some(u.to_string()) } else { resolve_url(base_url, u) };
        }
        if let Some(iid) = fallback_img {
            return resolve_image_src(dom, iid, base_url);
        }
        return None;
    }
    let raw = node
        .attr("src")
        .filter(|s| !s.trim().is_empty())
        .or_else(|| node.attr("data-src").filter(|s| !s.trim().is_empty()))
        .or_else(|| node.attr("srcset").and_then(first_srcset_url))?;
    let trimmed = raw.trim();
    if trimmed.starts_with("data:image/") {
        return Some(trimmed.to_string());
    }
    resolve_url(base_url, trimmed)
}

#[inline]
fn round_i32(v: f32) -> i32 {
    if v >= 0.0 { (v + 0.5) as i32 } else { (v - 0.5) as i32 }
}

fn parse_svg_dims(node: &crate::dom::DomNode, st: &ComputedStyle) -> (i32, i32) {
    let attr_w = node.attr("width").and_then(|s| s.trim_end_matches("px").parse::<f32>().ok()).map(round_i32);
    let attr_h = node.attr("height").and_then(|s| s.trim_end_matches("px").parse::<f32>().ok()).map(round_i32);
    let vb = node.attr("viewbox").or_else(|| node.attr("viewBox")).and_then(|v| {
        let nums: Vec<f32> = v.split([' ', ',']).filter(|s| !s.is_empty()).filter_map(|s| s.parse::<f32>().ok()).collect();
        if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
            Some((nums[2], nums[3]))
        } else {
            None
        }
    });
    let explicit_w = st.width_px.or(attr_w);
    let explicit_h = st.height_px.or(attr_h);
    let (raw_w, raw_h) = match (explicit_w, explicit_h, vb) {
        (Some(w), Some(h), _) => (w as f32, h as f32),
        (Some(w), None, Some((vw, vh))) => (w as f32, (w as f32) * (vh / vw)),
        (None, Some(h), Some((vw, vh))) => ((h as f32) * (vw / vh), h as f32),
        (Some(w), None, None) => (w as f32, w as f32),
        (None, Some(h), None) => (h as f32, h as f32),
        (None, None, Some((vw, vh))) if vw >= 128.0 && (vw - vh).abs() < 4.0 => (24.0, 24.0),
        (None, None, Some((vw, vh))) => (vw, vh),
        (None, None, None) => (20.0, 20.0),
    };
    let max_scale = (360.0 / raw_w.max(1.0)).min(240.0 / raw_h.max(1.0)).min(1.0);
    let sw = round_i32(raw_w * max_scale).clamp(10, 360);
    let sh = round_i32(raw_h * max_scale).clamp(10, 240);
    (sw, sh)
}

impl<'a> LayoutCtx<'a> {
    /// Computes intrinsic horizontal content width of an element (crucial for Flexbox navbars,
    /// inline buttons, pill links, and badges so they fit tightly instead of stretching 100%!).
    fn measure_intrinsic_width(&self, nid: usize, parent_style: &ComputedStyle, max_w: i32) -> i32 {
        let Some(node) = self.dom.nodes.get(nid) else { return 0 };
        match &node.kind {
            NodeKind::Text(t) => {
                let clean = collapse_whitespace(t);
                let disp = if parent_style.text_upper { clean.to_uppercase() } else { clean };
                estimate_text_width(&disp, parent_style.font_size, parent_style.font_weight >= 600, parent_style.monospace)
                    .min(max_w)
            }
            NodeKind::Document => max_w,
            NodeKind::Element { tag, .. } => {
                let st = self.styles.compute_style(self.dom, nid, Some(parent_style));
                if st.display == Display::None {
                    return 0;
                }
                if let Some(wpx) = st.width_px {
                    return wpx.min(max_w);
                }
                if let Some(pct) = st.width_pct {
                    return (((max_w as f32) * pct / 100.0) as i32).min(max_w);
                }
                if tag == "img" || tag == "picture" {
                    let (iw, _) = self.compute_image_size(nid, &st, max_w);
                    return iw;
                }
                if tag == "svg" {
                    let (sw, _) = parse_svg_dims(node, &st);
                    return sw.min(max_w);
                }
                if node.data_lucide().is_some() {
                    return st.width_px.or(st.height_px).unwrap_or(16).clamp(12, 64);
                }
                if matches!(tag.as_str(), "input" | "select" | "textarea") {
                    let itype = node.attr("type").unwrap_or("text").to_ascii_lowercase();
                    if itype == "hidden" {
                        return 0;
                    }
                    if itype == "submit" || itype == "button" {
                        let lbl = node.attr("value").unwrap_or("Submit");
                        let bw = estimate_text_width(lbl, st.font_size, st.font_weight >= 600, false) + 32;
                        return bw.clamp(72.min(max_w.max(1)), max_w.max(1));
                    }
                    if itype == "checkbox" || itype == "radio" {
                        return 18.min(max_w.max(1));
                    }
                    let size_w = node
                        .attr("size")
                        .and_then(|s| s.parse::<i32>().ok())
                        .map(|n| (n * 8).clamp(120, 520));
                    return st.width_px.or(size_w).unwrap_or(240).min(max_w);
                }
                let pad_x = st.pad_l + st.pad_r;
                let raw_kids = self.visible_children(nid);
                let kids = self.flatten_contents_children(&raw_kids, &st, 0);
                if kids.is_empty() {
                    return pad_x;
                }
                if matches!(st.display, Display::Flex | Display::InlineFlex) && st.flex_dir == FlexDir::Row {
                    let mut sum = pad_x + 6;
                    let mut count = 0i32;
                    for &cid in &kids {
                        let cw = self.measure_intrinsic_width(cid, &st, (max_w - pad_x).max(40));
                        if cw > 0 {
                            if count > 0 {
                                sum += st.gap_x.max(4);
                            }
                            sum += cw;
                            count += 1;
                        }
                    }
                    return sum.min(st.max_width_px.unwrap_or(max_w)).min(max_w);
                }
                // Sum consecutive inline-level siblings (e.g. Google's `Gmail` + `Images` `.gb_ea` inline-blocks
                // or `[9-dots] + [Sign in]` inside `.gb_1d`), while taking max across stacked block children!
                let mut child_max = 0i32;
                let mut cur_inline_w = 0i32;
                let mut inline_items = 0i32;
                let mut has_el_child = false;
                let child_avail = (max_w - pad_x).max(40);
                for &cid in &kids {
                    match &self.dom.nodes[cid].kind {
                        NodeKind::Text(t) => {
                            let clean = collapse_whitespace(t);
                            if !clean.is_empty() {
                                let tw_c = estimate_text_width(&clean, st.font_size, st.font_weight >= 600, st.monospace);
                                if inline_items > 0 {
                                    cur_inline_w += 4;
                                }
                                cur_inline_w += tw_c;
                                inline_items += 1;
                            }
                        }
                        NodeKind::Element { tag: ctag, .. } => {
                            if ctag == "br" {
                                child_max = child_max.max(cur_inline_w);
                                cur_inline_w = 0;
                                inline_items = 0;
                                continue;
                            }
                            let cst = self.styles.compute_style(self.dom, cid, Some(&st));
                            if cst.display == Display::None || cst.visibility_hidden || cst.opacity < 3
                                || matches!(cst.position, Position::Absolute | Position::Fixed)
                            {
                                continue;
                            }
                            has_el_child = true;
                            let cw = self.measure_intrinsic_width(cid, &st, child_avail);
                            if cst.is_inline_level() {
                                if inline_items > 0 && cw > 0 {
                                    cur_inline_w += 6;
                                }
                                cur_inline_w += cw + cst.mar_l + cst.mar_r;
                                if cw > 0 {
                                    inline_items += 1;
                                }
                            } else {
                                child_max = child_max.max(cur_inline_w);
                                cur_inline_w = 0;
                                inline_items = 0;
                                child_max = child_max.max(cw + cst.mar_l + cst.mar_r);
                            }
                        }
                        NodeKind::Document => {}
                    }
                }
                child_max = child_max.max(cur_inline_w);
                let txt = self.dom.text_content(nid);
                let disp = if st.text_upper { txt.to_uppercase() } else { txt };
                let has_bold_child = st.font_weight >= 600
                    || kids.iter().any(|&c| {
                        matches!(self.dom.nodes[c].kind, NodeKind::Element { .. })
                            && self.styles.compute_style(self.dom, c, Some(&st)).font_weight >= 600
                    });
                let tw = estimate_text_width(&disp, st.font_size, has_bold_child, st.monospace);
                let has_icon = kids.iter().any(|&c| {
                    self.dom.nodes[c].data_lucide().is_some()
                        || matches!(self.dom.nodes[c].tag(), Some("img" | "svg" | "picture"))
                });
                let icon_extra = if has_icon && tw > 0 { 22 } else { 0 };
                let content_w = if has_el_child {
                    child_max.max(tw + icon_extra)
                } else {
                    tw + icon_extra
                };
                (content_w + pad_x + 4)
                    .min(st.max_width_px.unwrap_or(max_w))
                    .min(max_w)
            }
        }
    }

    fn has_non_shrinking_descendant(&self, nid: usize, parent_st: &ComputedStyle, depth: u8) -> bool {
        if depth > 3 {
            return false;
        }
        let Some(node) = self.dom.nodes.get(nid) else { return false };
        if !matches!(node.kind, NodeKind::Element { .. }) {
            return false;
        }
        let st = self.styles.compute_style(self.dom, nid, Some(parent_st));
        if st.display == Display::None {
            return false;
        }
        // Explicit `min-w-0` or `overflow-hidden` (`truncate`) containers MUST stay shrinkable!
        if st.min_width_px == Some(0) || st.overflow_hidden {
            return false;
        }
        let is_styled_pill_link = node.tag() == Some("a")
            && st.bg.is_some_and(|c| c.a > 0)
            && (st.pad_l + st.pad_r >= 16);
        if st.flex_shrink == 0.0
            || st.nowrap
            || is_styled_pill_link
            || matches!(node.tag(), Some("button" | "input" | "textarea"))
        {
            return true;
        }
        node.children.iter().any(|&c| self.has_non_shrinking_descendant(c, &st, depth + 1))
    }

    fn flatten_contents_children(&self, kids: &[usize], parent_st: &ComputedStyle, depth: u8) -> Vec<usize> {
        let mut out = Vec::with_capacity(kids.len());
        for &cid in kids {
            if depth < 4
                && matches!(self.dom.nodes[cid].kind, NodeKind::Element { .. })
                && self.styles.compute_style(self.dom, cid, Some(parent_st)).display == Display::Contents
            {
                let sub = self.visible_children(cid);
                let cst = self.styles.compute_style(self.dom, cid, Some(parent_st));
                out.extend(self.flatten_contents_children(&sub, &cst, depth + 1));
            } else {
                out.push(cid);
            }
        }
        out
    }

    fn compute_image_size(&self, nid: usize, st: &ComputedStyle, avail_w: i32) -> (i32, i32) {
        let node = &self.dom.nodes[nid];
        let resolved = resolve_image_src(self.dom, nid, self.base_url);
        let nat = resolved.as_ref().and_then(|u| self.image_dims.get(u).copied());
        let img_node = if node.tag() == Some("picture") {
            node.children.iter().find_map(|&c| self.dom.nodes.get(c).filter(|n| n.tag() == Some("img"))).unwrap_or(node)
        } else {
            node
        };
        let attr_w = img_node.attr("width").and_then(|s| s.trim_end_matches("px").parse::<i32>().ok());
        let attr_h = img_node.attr("height").and_then(|s| s.trim_end_matches("px").parse::<i32>().ok());

        let aspect = st.aspect_ratio.or_else(|| {
            nat.map(|(nw, nh)| (nw as f32) / (nh.max(1) as f32))
                .or(match (attr_w, attr_h) {
                    (Some(aw), Some(ah)) if ah > 0 => Some((aw as f32) / (ah as f32)),
                    _ => None,
                })
        });

        let full_w = st.width_pct.is_some_and(|p| p >= 90.0);
        let mut w = if let Some(wpx) = st.width_px {
            wpx.min(avail_w)
        } else if let Some(pct) = st.width_pct {
            (((avail_w as f32) * pct / 100.0) as i32).clamp(24, avail_w.max(24))
        } else if let Some(hpx) = st.height_px {
            // E.g. `<img class="h-10 w-auto">` navbar logo -> keep natural aspect ratio!
            let r = aspect.unwrap_or(2.8);
            ((hpx as f32) * r) as i32
        } else if let Some(aw) = attr_w {
            aw.min(avail_w)
        } else if let Some((nw, _)) = nat {
            (nw as i32).min(avail_w)
        } else if self.dom.has_ancestor_tag(nid, &["header", "nav", "button"]) {
            24.min(avail_w)
        } else {
            avail_w.min(112)
        };
        w = w.clamp(16.min(avail_w.max(1)), avail_w.max(16));

        let mut h = if let Some(hpx) = st.height_px {
            hpx
        } else if let Some(r) = aspect {
            ((w as f32) / r.max(0.25)) as i32
        } else if let Some(ah) = attr_h {
            ah
        } else if full_w {
            (w * 3 / 4).clamp(160, 380)
        } else if self.dom.has_ancestor_tag(nid, &["header", "nav", "button"]) {
            24
        } else {
            (w * 2 / 3).clamp(32, 160)
        };
        h = h.clamp(14, 460);
        (w, h)
    }

    fn visible_children(&self, nid: usize) -> Vec<usize> {
        let Some(node) = self.dom.nodes.get(nid) else { return Vec::new() };
        // HTML5 `<details>` without `open` attribute only displays its `<summary>` child!
        let closed_details = node.tag() == Some("details") && node.attr("open").is_none();
        node.children
            .iter()
            .copied()
            .filter(|&cid| match &self.dom.nodes[cid].kind {
                NodeKind::Text(t) => !closed_details && !t.trim().is_empty(),
                NodeKind::Element { tag, .. } => {
                    if closed_details {
                        tag == "summary"
                    } else {
                        !matches!(tag.as_str(), "head" | "script" | "style" | "meta" | "link" | "title" | "noscript" | "template")
                    }
                }
                NodeKind::Document => !closed_details,
            })
            .collect()
    }

    fn emit_box_decorations(&mut self, x: i32, y: i32, w: i32, h: i32, st: &ComputedStyle) {
        if w <= 0 || h <= 0 {
            return;
        }
        let rad = st.border_radius.min(h / 2).min(w / 2);
        if st.shadow_level > 0 {
            self.paint.push(PaintOp::BoxShadow {
                x,
                y,
                w,
                h,
                radius: rad,
                level: st.shadow_level,
            });
        }
        if let Some((from, to, horiz)) = st.bg_gradient {
            self.paint.push(PaintOp::FillLinearGradient {
                x,
                y,
                w,
                h,
                radius: rad,
                from,
                to,
                horizontal: horiz,
            });
        } else if let Some(mut bg) = st.bg
            && bg.a > 0
        {
            if st.opacity < 255 {
                bg.a = ((bg.a as u16 * st.opacity as u16) / 255) as u8;
            }
            if rad > 0 {
                self.paint.push(PaintOp::FillRoundedRect { x, y, w, h, radius: rad, color: bg });
            } else {
                self.paint.push(PaintOp::FillRect { x, y, w, h, color: bg });
            }
        }
        let bcol = st.border_color.unwrap_or(Rgba::rgb(0xE5E7EB));
        let all_equal = st.border_t > 0
            && st.border_t == st.border_r
            && st.border_r == st.border_b
            && st.border_b == st.border_l
            && st.border_l_color.is_none();
        if all_equal {
            self.paint.push(PaintOp::StrokeRoundedBorder {
                x,
                y,
                w,
                h,
                radius: rad,
                width: st.border_t,
                color: bcol,
            });
        } else {
            if st.border_t > 0 {
                self.paint.push(PaintOp::BorderSide { x, y, w, h: st.border_t, color: bcol });
            }
            if st.border_b > 0 {
                self.paint.push(PaintOp::BorderSide { x, y: y + h - st.border_b, w, h: st.border_b, color: bcol });
            }
            if st.border_l > 0 {
                let lc = st.border_l_color.unwrap_or(bcol);
                self.paint.push(PaintOp::BorderSide { x, y, w: st.border_l, h, color: lc });
            }
            if st.border_r > 0 {
                self.paint.push(PaintOp::BorderSide { x: x + w - st.border_r, y, w: st.border_r, h, color: bcol });
            }
        }
    }

    /// Lays out children inside a Block Formatting Context, automatically grouping consecutive
    /// inline-level children into horizontal Inline Formatting Context (IFC) line boxes!
    fn layout_children_flow(
        &mut self,
        parent_nid: usize,
        parent_st: &ComputedStyle,
        x: i32,
        y: &mut i32,
        w: i32,
        inherited_href: Option<&str>,
    ) {
        let kids = self.visible_children(parent_nid);
        let mut idx = 0usize;
        let mut block_count = 0usize;

        while idx < kids.len() {
            let cid = kids[idx];
            // Never lay out `position: absolute` / `fixed` elements inside normal block/inline flow!
            if matches!(self.dom.nodes[cid].kind, NodeKind::Element { .. }) {
                let cst = self.styles.compute_style(self.dom, cid, Some(parent_st));
                if cst.display == Display::None || matches!(cst.position, Position::Absolute | Position::Fixed) {
                    idx += 1;
                    continue;
                }
            }
            if self.is_child_inline(cid, parent_st) {
                // Gather consecutive inline run (skipping `Display::None` e.g. `<br class="sm:hidden">` so hidden nodes never split lines!)
                let mut run_ids: Vec<usize> = Vec::new();
                while idx < kids.len() {
                    let k = kids[idx];
                    if matches!(self.dom.nodes[k].kind, NodeKind::Element { .. }) {
                        let kst = self.styles.compute_style(self.dom, k, Some(parent_st));
                        if kst.display == Display::None || matches!(kst.position, Position::Absolute | Position::Fixed) {
                            idx += 1;
                            continue;
                        }
                    }
                    if self.is_child_inline(k, parent_st) {
                        run_ids.push(k);
                        idx += 1;
                    } else {
                        break;
                    }
                }
                if !run_ids.is_empty() {
                    if block_count > 0 && parent_st.space_y > 0 {
                        *y += parent_st.space_y;
                    }
                    self.layout_inline_run(&run_ids, parent_st, x, y, w, inherited_href);
                    block_count += 1;
                }
            } else {
                if block_count > 0 && parent_st.space_y > 0 {
                    *y += parent_st.space_y;
                }
                self.layout_node(cid, parent_st, x, y, w, inherited_href);
                block_count += 1;
                idx += 1;
            }
        }
    }

    fn is_child_inline(&self, nid: usize, parent_st: &ComputedStyle) -> bool {
        match &self.dom.nodes[nid].kind {
            NodeKind::Text(_) => true,
            NodeKind::Element { tag, .. } => {
                let st = self.styles.compute_style(self.dom, nid, Some(parent_st));
                if st.display == Display::None || matches!(st.position, Position::Absolute | Position::Fixed) {
                    return false;
                }
                if tag == "br" {
                    return true;
                }
                st.is_inline_level()
            }
            NodeKind::Document => false,
        }
    }

    /// True horizontal **Inline Formatting Context (IFC)** line-box layout!
    /// Recursively checks whether an inline node or any of its descendants needs Rich IFC
    /// (links, buttons, images, SVGs, Lucide icons, visual boxes, padding, or distinct color/weight).
    fn has_rich_inline_descendant(&self, nid: usize, parent_st: &ComputedStyle, depth: usize) -> bool {
        if depth > 6 {
            return false;
        }
        let Some(node) = self.dom.nodes.get(nid) else { return false };
        match &node.kind {
            NodeKind::Element { tag, .. } => {
                let st = self.styles.compute_style(self.dom, nid, Some(parent_st));
                if st.display == Display::None || st.visibility_hidden || st.opacity < 3 {
                    return false;
                }
                if matches!(tag.as_str(), "a" | "button" | "img" | "picture" | "svg" | "input" | "select" | "br")
                    || node.data_lucide().is_some()
                    || st.has_visual_box()
                    || st.pad_l > 0
                    || st.pad_t > 0
                    || matches!(st.display, Display::InlineBlock | Display::InlineFlex)
                    || st.color != parent_st.color
                    || st.font_weight != parent_st.font_weight
                    || st.monospace != parent_st.monospace
                    || st.underline != parent_st.underline
                {
                    return true;
                }
                node.children.iter().any(|&c| self.has_rich_inline_descendant(c, &st, depth + 1))
            }
            _ => false,
        }
    }

    fn layout_inline_run(
        &mut self,
        run: &[usize],
        parent_st: &ComputedStyle,
        x: i32,
        y: &mut i32,
        w: i32,
        inherited_href: Option<&str>,
    ) {
        // Fast path ONLY when all children and descendants are pure text with identical style
        // (never flattens nested `<span><a>...</a></span>` like Hacker News story titles or Wikipedia links!)
        let has_box_inline = run.iter().any(|&cid| self.has_rich_inline_descendant(cid, parent_st, 0));

        if !has_box_inline {
            let mut joined = String::new();
            for &cid in run {
                let piece = match &self.dom.nodes[cid].kind {
                    NodeKind::Text(t) => t.clone(),
                    NodeKind::Element { .. } => self.dom.text_content(cid),
                    NodeKind::Document => String::new(),
                };
                if !piece.is_empty() {
                    if !joined.is_empty() && !joined.ends_with(' ') && !piece.starts_with(' ') {
                        joined.push(' ');
                    }
                    joined.push_str(&piece);
                }
            }
            let disp = if parent_st.text_upper { joined.to_uppercase() } else { joined };
            let bold = parent_st.font_weight >= 600;
            let (lines, total_h) = wrap_text_lines(
                &disp,
                w,
                parent_st.font_size,
                bold,
                parent_st.monospace,
                parent_st.line_height_x10,
                parent_st.nowrap,
            );
            let lh = if lines.is_empty() { 0 } else { total_h / (lines.len() as i32) };
            for (li, ln) in lines.into_iter().enumerate() {
                let ly = *y + (li as i32) * lh;
                self.paint.push(PaintOp::DrawText {
                    x,
                    y: ly,
                    max_w: w,
                    text: ln,
                    color: parent_st.color,
                    font_size: parent_st.font_size,
                    bold,
                    monospace: parent_st.monospace,
                    underline: parent_st.underline,
                    align: parent_st.text_align,
                });
            }
            *y += total_h;
            return;
        }

        // Rich IFC: recursively flow inline items (`<a>`, `<span>`, `<b>`, `<img>`, `<svg>`, `<i data-lucide>`, text)
        // side-by-side in the SAME line box without boxing nested `<span><a>` into fixed rectangles!
        let mut line_op_start = self.paint.ops.len();
        let mut line_hit_start = self.hits.len();
        let mut line_box_start = self.inspect_boxes.len();
        let mut cur_x = x;
        let mut line_h = (((parent_st.font_size as i32) * (parent_st.line_height_x10.max(12) as i32)) / 10).max(18);
        let max_x = x + w;

        self.flow_inline_nodes(
            run,
            parent_st,
            x,
            y,
            w,
            max_x,
            &mut cur_x,
            &mut line_h,
            &mut line_op_start,
            &mut line_hit_start,
            &mut line_box_start,
            inherited_href,
            0,
        );

        // Center the final line when `parent_st.text_align == TextAlign::Center` (e.g. Google `<center>` logo & buttons!)
        if parent_st.text_align == TextAlign::Center && cur_x > x {
            let used_w = (cur_x - x).max(0);
            let dx = (w - used_w) / 2;
            if dx > 2 {
                shift_paint_ops_x(&mut self.paint.ops[line_op_start..], dx);
                for h in &mut self.hits[line_hit_start..] {
                    h.x += dx;
                }
                for b in &mut self.inspect_boxes[line_box_start..] {
                    b.x += dx;
                }
            }
        }
        *y += line_h + 4;
    }

    #[allow(clippy::too_many_arguments)]
    fn flow_inline_nodes(
        &mut self,
        nodes: &[usize],
        parent_st: &ComputedStyle,
        x: i32,
        y: &mut i32,
        w: i32,
        max_x: i32,
        cur_x: &mut i32,
        line_h: &mut i32,
        line_op_start: &mut usize,
        line_hit_start: &mut usize,
        line_box_start: &mut usize,
        inherited_href: Option<&str>,
        depth: u8,
    ) {
        if depth > 8 {
            return;
        }
        for &cid in nodes {
            let node = &self.dom.nodes[cid];
            match &node.kind {
                NodeKind::Text(t) => {
                    let clean = collapse_whitespace(t);
                    if clean.is_empty() {
                        if *cur_x > x && t.chars().any(char::is_whitespace) {
                            *cur_x += 4;
                        }
                        continue;
                    }
                    if *cur_x > x && t.starts_with(char::is_whitespace) {
                        *cur_x += 4;
                    }
                    let disp = if parent_st.text_upper { clean.to_uppercase() } else { clean };
                    let bold = parent_st.font_weight >= 600;
                    let tw = estimate_text_width(&disp, parent_st.font_size, bold, parent_st.monospace);
                    if *cur_x > x && *cur_x + tw > max_x && !parent_st.nowrap {
                        if parent_st.text_align == TextAlign::Center {
                            let dx = (w - (*cur_x - x).max(0)) / 2;
                            if dx > 2 {
                                shift_paint_ops_x(&mut self.paint.ops[*line_op_start..], dx);
                                for h in &mut self.hits[*line_hit_start..] { h.x += dx; }
                                for b in &mut self.inspect_boxes[*line_box_start..] { b.x += dx; }
                            }
                        }
                        *y += *line_h + 3;
                        *cur_x = x;
                        *line_h = (((parent_st.font_size as i32) * (parent_st.line_height_x10.max(12) as i32)) / 10).max(18);
                        *line_op_start = self.paint.ops.len();
                        *line_hit_start = self.hits.len();
                        *line_box_start = self.inspect_boxes.len();
                    }
                    let first_avail = (max_x - *cur_x).max(40);
                    let (lines, th) = wrap_text_lines_two_widths(
                        &disp,
                        first_avail,
                        w.max(40),
                        parent_st.font_size,
                        bold,
                        parent_st.monospace,
                        parent_st.line_height_x10,
                        parent_st.nowrap,
                    );
                    let lh = if lines.is_empty() { 18 } else { th / (lines.len() as i32) };
                    let start_draw_x = *cur_x;
                    let start_draw_y = *y;
                    for (li, ln) in lines.iter().enumerate() {
                        let lx = if li == 0 { *cur_x } else { x };
                        let ly = *y + (li as i32) * lh;
                        self.paint.push(PaintOp::DrawText {
                            x: lx,
                            y: ly,
                            max_w: (max_x - lx + 6).max(24),
                            text: ln.clone(),
                            color: parent_st.color,
                            font_size: parent_st.font_size,
                            bold,
                            monospace: parent_st.monospace,
                            underline: parent_st.underline,
                            align: TextAlign::Left,
                        });
                    }
                    if let Some(href) = inherited_href {
                        let hw = if lines.len() <= 1 { tw } else { w };
                        self.hits.push(HitTarget {
                            kind: HitKind::Link,
                            node_id: cid,
                            dom_id: None,
                            href: Some(href.to_string()),
                            onclick: None,
                            form_action: None,
                            x: start_draw_x,
                            y: start_draw_y,
                            w: hw.max(12),
                            h: th.max(16),
                        });
                    }
                    if lines.len() <= 1 {
                        let trailing = if t.ends_with(char::is_whitespace) { 4 } else { 0 };
                        *cur_x += tw + trailing;
                        *line_h = (*line_h).max(lh);
                    } else {
                        *y += th - lh;
                        let last_w = lines
                            .last()
                            .map(|l| estimate_text_width(l, parent_st.font_size, bold, parent_st.monospace))
                            .unwrap_or(0);
                        *cur_x = x + last_w + if t.ends_with(char::is_whitespace) { 4 } else { 0 };
                        *line_h = lh;
                        *line_op_start = self.paint.ops.len();
                        *line_hit_start = self.hits.len();
                        *line_box_start = self.inspect_boxes.len();
                    }
                }
                NodeKind::Element { tag, .. } => {
                    if tag == "br" {
                        if parent_st.text_align == TextAlign::Center && *cur_x > x {
                            let dx = (w - (*cur_x - x).max(0)) / 2;
                            if dx > 2 {
                                shift_paint_ops_x(&mut self.paint.ops[*line_op_start..], dx);
                                for h in &mut self.hits[*line_hit_start..] { h.x += dx; }
                                for b in &mut self.inspect_boxes[*line_box_start..] { b.x += dx; }
                            }
                        }
                        if *cur_x > x {
                            *y += *line_h + 2;
                        } else {
                            *y += 10;
                        }
                        *cur_x = x;
                        *line_h = (((parent_st.font_size as i32) * (parent_st.line_height_x10.max(12) as i32)) / 10).max(16);
                        *line_op_start = self.paint.ops.len();
                        *line_hit_start = self.hits.len();
                        *line_box_start = self.inspect_boxes.len();
                        continue;
                    }
                    let st = self.styles.compute_style(self.dom, cid, Some(parent_st));
                    if st.display == Display::None || st.visibility_hidden || st.opacity < 3 {
                        continue;
                    }
                    if let Some(icon_name) = node.data_lucide() {
                        let sz = st.width_px.or(st.height_px).unwrap_or(15).clamp(12, 24);
                        if *cur_x > x && *cur_x + sz > max_x {
                            *y += *line_h + 4;
                            *cur_x = x;
                            *line_op_start = self.paint.ops.len();
                            *line_hit_start = self.hits.len();
                        }
                        self.paint.push(PaintOp::DrawLucideIcon {
                            x: *cur_x,
                            y: *y + ((*line_h - sz) / 2).max(0),
                            size: sz,
                            name: icon_name.to_string(),
                            color: st.color,
                        });
                        *cur_x += sz + 5;
                        continue;
                    }
                    if tag == "img" || tag == "picture" {
                        let (iw, ih) = self.compute_image_size(cid, &st, w);
                        if *cur_x > x && *cur_x + iw > max_x {
                            *y += *line_h + 6;
                            *cur_x = x;
                            *line_op_start = self.paint.ops.len();
                            *line_hit_start = self.hits.len();
                        }
                        self.emit_image(cid, &st, parent_st, *cur_x, *y, iw, ih, inherited_href);
                        *cur_x += iw + 6;
                        *line_h = (*line_h).max(ih);
                        continue;
                    }
                    if tag == "svg" {
                        let (sw, sh) = parse_svg_dims(node, &st);
                        if *cur_x > x && *cur_x + sw > max_x {
                            *y += *line_h + 4;
                            *cur_x = x;
                            *line_op_start = self.paint.ops.len();
                            *line_hit_start = self.hits.len();
                        }
                        let mut sy_svg = *y + ((*line_h - sh) / 2).max(0);
                        self.layout_node(cid, parent_st, *cur_x, &mut sy_svg, sw, inherited_href);
                        *cur_x += sw + 5;
                        *line_h = (*line_h).max(sh);
                        continue;
                    }
                    // Pure inline container (`<span>`, `<a>`, `<b>`, `<strong>`, `<em>`, `<small>`) without visual box/padding:
                    if st.display == Display::Inline && !st.has_visual_box() && st.pad_l == 0 && st.pad_r == 0 && tag != "button" && tag != "input" {
                        let child_href = if tag == "a" {
                            node.attr("href").and_then(|h| {
                                let ht = h.trim();
                                if ht.starts_with('#') { Some(ht.to_string()) } else { resolve_url(self.base_url, ht) }
                            })
                        } else {
                            inherited_href.map(ToString::to_string)
                        };
                        if st.mar_l > 0 {
                            *cur_x += st.mar_l;
                        }
                        let kids_all: Vec<usize> = self.dom.nodes[cid].children.clone();
                        self.flow_inline_nodes(
                            &kids_all,
                            &st,
                            x,
                            y,
                            w,
                            max_x,
                            cur_x,
                            line_h,
                            line_op_start,
                            line_hit_start,
                            line_box_start,
                            child_href.as_deref(),
                            depth + 1,
                        );
                        if st.mar_r > 0 {
                            *cur_x += st.mar_r;
                        }
                        continue;
                    }
                    // Inline-block / inline-flex / styled button / input
                    let max_item_w = w.max(1);
                    let item_w = self.measure_intrinsic_width(cid, parent_st, max_item_w).clamp(12.min(max_item_w), max_item_w);
                    if *cur_x > x && *cur_x + item_w > max_x && !parent_st.nowrap {
                        if parent_st.text_align == TextAlign::Center {
                            let dx = (w - (*cur_x - x).max(0)) / 2;
                            if dx > 2 {
                                shift_paint_ops_x(&mut self.paint.ops[*line_op_start..], dx);
                                for h in &mut self.hits[*line_hit_start..] { h.x += dx; }
                                for b in &mut self.inspect_boxes[*line_box_start..] { b.x += dx; }
                            }
                        }
                        *y += *line_h + 6;
                        *cur_x = x;
                        *line_h = 18;
                        *line_op_start = self.paint.ops.len();
                        *line_hit_start = self.hits.len();
                        *line_box_start = self.inspect_boxes.len();
                    }
                    let mut item_y = *y;
                    self.layout_node(cid, parent_st, *cur_x, &mut item_y, item_w, inherited_href);
                    let used_h = (item_y - *y).max(18);
                    *cur_x += item_w + st.mar_r + 6;
                    *line_h = (*line_h).max(used_h);
                }
                NodeKind::Document => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_image(
        &mut self,
        nid: usize,
        st: &ComputedStyle,
        parent_st: &ComputedStyle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        inherited_href: Option<&str>,
    ) {
        let node = &self.dom.nodes[nid];
        let resolved = resolve_image_src(self.dom, nid, self.base_url).unwrap_or_default();
        if resolved.is_empty() && self.diagnostics.len() < 48 {
            self.diagnostics.push(RenderDiagnostic {
                kind: String::from("Image"),
                severity: 1,
                element: String::from("<img>"),
                detail: String::from("Image element missing valid src/srcset"),
                auto_healed: false,
            });
        }
        let img_node = if node.tag() == Some("picture") {
            node.children.iter().find_map(|&c| self.dom.nodes.get(c).filter(|n| n.tag() == Some("img"))).unwrap_or(node)
        } else {
            node
        };
        let alt = img_node.attr("alt").unwrap_or("").to_string();
        let eff_rad = if st.border_radius > 0 {
            st.border_radius
        } else if parent_st.overflow_hidden && parent_st.border_radius > 0 {
            parent_st.border_radius
        } else {
            0
        };
        if !self.dry_run
            && resolved.starts_with("data:image/")
            && !self.image_dims.contains_key(&resolved)
            && !self.rasterized_images.contains_key(&resolved)
            && let Some(dec) = crate::raster::decode_data_uri_rgba(&resolved, 512)
        {
            self.rasterized_images.insert(resolved.clone(), dec);
        }
        self.record_inspect_box(nid, st, x, y, w, h, inherited_href.or(if !resolved.is_empty() { Some(resolved.as_str()) } else { None }));
        self.paint.push(PaintOp::DrawImage {
            x,
            y,
            w,
            h,
            radius: eff_rad.min(w / 2).min(h / 2),
            resolved_url: resolved,
            alt,
            object_cover: st.object_cover,
        });
        if let Some(href) = inherited_href {
            self.hits.push(HitTarget {
                kind: HitKind::Link,
                node_id: nid,
                dom_id: node.dom_id().map(ToString::to_string),
                href: Some(href.to_string()),
                onclick: node.attr("onclick").map(ToString::to_string),
                form_action: None,
                x,
                y,
                w,
                h,
            });
        }
    }

    fn measure_subtree_height(&mut self, cid: usize, parent_st: &ComputedStyle, box_w: i32) -> i32 {
        let clamped_w = box_w.max(1);
        if let Some(&cached) = self.measure_cache.get(&(cid, clamped_w)) {
            return cached;
        }
        let saved_dry = self.dry_run;
        self.dry_run = true;
        let op_len = self.paint.ops.len();
        let hit_len = self.hits.len();
        let box_len = self.inspect_boxes.len();
        let svg_len = self.inline_svgs.len();
        let diag_len = self.diagnostics.len();
        let mut dummy_y = 0i32;
        self.layout_node_with_box(cid, parent_st, 0, &mut dummy_y, clamped_w, None, Some((0, clamped_w, None)));
        self.paint.ops.truncate(op_len);
        self.hits.truncate(hit_len);
        self.inspect_boxes.truncate(box_len);
        self.inline_svgs.truncate(svg_len);
        self.diagnostics.truncate(diag_len);
        self.dry_run = saved_dry;
        let h = dummy_y.max(0);
        if self.measure_cache.len() < 4096 {
            self.measure_cache.insert((cid, clamped_w), h);
        }
        h
    }

    #[allow(clippy::too_many_arguments)]
    fn record_inspect_box(
        &mut self,
        nid: usize,
        st: &ComputedStyle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        href_or_src: Option<&str>,
    ) {
        if self.dry_run || w <= 0 || h <= 0 || self.inspect_boxes.len() >= 512 {
            return;
        }
        let Some(node) = self.dom.nodes.get(nid) else { return };
        let Some(tag) = node.tag() else { return };
        let class_preview = node.classes().iter().take(3).cloned().collect::<Vec<_>>().join(".");
        let txt_raw = self.dom.text_content(nid);
        let text_preview: String = collapse_whitespace(&txt_raw).chars().take(40).collect();
        self.inspect_boxes.push(InspectBox {
            node_id: nid,
            tag: tag.to_string(),
            dom_id: node.dom_id().map(ToString::to_string),
            class_preview,
            href_or_src: href_or_src.map(ToString::to_string),
            text_preview,
            x,
            y,
            w,
            h,
            display: st.display,
            font_size: st.font_size,
            font_weight: st.font_weight,
            color: st.color,
            bg: st.bg,
            pad: [st.pad_t, st.pad_r, st.pad_b, st.pad_l],
            mar: [st.mar_t, st.mar_r, st.mar_b, st.mar_l],
            border_radius: st.border_radius,
        });
    }

    fn layout_node(
        &mut self,
        nid: usize,
        parent_st: &ComputedStyle,
        x: i32,
        y: &mut i32,
        avail_w: i32,
        inherited_href: Option<&str>,
    ) {
        self.layout_node_with_box(nid, parent_st, x, y, avail_w, inherited_href, None);
    }

    #[allow(clippy::too_many_arguments)]
    fn layout_node_with_box(
        &mut self,
        nid: usize,
        parent_st: &ComputedStyle,
        x: i32,
        y: &mut i32,
        avail_w: i32,
        inherited_href: Option<&str>,
        taffy_box: Option<(i32, i32, Option<i32>)>,
    ) {
        let node = &self.dom.nodes[nid];
        match &node.kind {
            NodeKind::Document => {
                self.layout_children_flow(nid, parent_st, x, y, avail_w, inherited_href);
            }
            NodeKind::Text(t) => {
                let (tx, tw) = match taffy_box {
                    Some((px, pw, _)) => (px, pw.max(1)),
                    None => (x, avail_w),
                };
                let disp = if parent_st.text_upper { t.to_uppercase() } else { t.clone() };
                let bold = parent_st.font_weight >= 600;
                let (lines, th) = wrap_text_lines(
                    &disp,
                    tw,
                    parent_st.font_size,
                    bold,
                    parent_st.monospace,
                    parent_st.line_height_x10,
                    parent_st.nowrap,
                );
                let lh = if lines.is_empty() { 0 } else { th / (lines.len() as i32) };
                for (li, ln) in lines.into_iter().enumerate() {
                    self.paint.push(PaintOp::DrawText {
                        x: tx,
                        y: *y + (li as i32) * lh,
                        max_w: tw,
                        text: ln,
                        color: parent_st.color,
                        font_size: parent_st.font_size,
                        bold,
                        monospace: parent_st.monospace,
                        underline: parent_st.underline,
                        align: parent_st.text_align,
                    });
                }
                *y += th;
            }
            NodeKind::Element { tag, .. } => {
                let mut st = self.styles.compute_style(self.dom, nid, Some(parent_st));
                if st.display == Display::None || st.visibility_hidden || st.opacity < 3 {
                    return;
                }
                if tag == "center" {
                    st.text_align = TextAlign::Center;
                }
                let (mar_t_eff, mar_b_eff) = if taffy_box.is_some() { (0, 0) } else { (st.mar_t, st.mar_b) };
                if !self.dry_run {
                    if let Some(id_str) = node.dom_id() {
                        self.anchor_offsets.entry(id_str.to_string()).or_insert(*y);
                    }
                    if tag == "a"
                        && let Some(name_str) = node.attr("name")
                        && !name_str.is_empty()
                    {
                        self.anchor_offsets.entry(name_str.to_string()).or_insert(*y);
                    }
                }
                // Hacker News crisp anti-aliased upvote triangle (`<div class="votearrow">`)
                if node.has_class("votearrow") {
                    const VOTE_KEY: &str = "svg://builtin/votearrow";
                    const VOTE_SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\" width=\"10\" height=\"10\"><polygon points=\"5,1 9.5,9 0.5,9\" fill=\"#828282\"/></svg>";
                    if !self.dry_run
                        && !self.rasterized_images.contains_key(VOTE_KEY)
                        && let Some(dec) = crate::raster::rasterize_svg_rgba(VOTE_SVG, 10, 10)
                    {
                        self.rasterized_images.insert(String::from(VOTE_KEY), dec);
                    }
                    let vx = if parent_st.text_align == TextAlign::Center && avail_w > 10 {
                        x + (avail_w - 10) / 2
                    } else {
                        x + 2
                    };
                    if self.rasterized_images.contains_key(VOTE_KEY) {
                        self.paint.push(PaintOp::DrawImage {
                            x: vx,
                            y: *y + 2,
                            w: 10,
                            h: 10,
                            radius: 0,
                            resolved_url: String::from(VOTE_KEY),
                            alt: String::from("▲"),
                            object_cover: false,
                        });
                    } else {
                        self.paint.push(PaintOp::DrawText {
                            x: vx,
                            y: *y,
                            max_w: 14,
                            text: String::from("^"),
                            color: Rgba::rgb(0x828282),
                            font_size: 11,
                            bold: true,
                            monospace: false,
                            underline: false,
                            align: TextAlign::Left,
                        });
                    }
                    *y += 13;
                    return;
                }
                // `display: contents` renders children directly into the parent flow without creating a box!
                if st.display == Display::Contents {
                    self.layout_children_flow(nid, &st, x, y, avail_w, inherited_href);
                    return;
                }
                // Closed/fullscreen fixed modal backdrops (`fixed inset-0`) must NOT dump onto normal flow
                if st.position == Position::Fixed && tag != "header" && tag != "nav" {
                    return;
                }
                if tag == "hr" {
                    *y += mar_t_eff;
                    let (hx, hw) = match taffy_box {
                        Some((px, pw, _)) => (px, pw.max(1)),
                        None => (x, avail_w),
                    };
                    self.paint.push(PaintOp::BorderSide {
                        x: hx,
                        y: *y,
                        w: hw,
                        h: 1,
                        color: st.border_color.unwrap_or(Rgba::rgb(0xCBD5E1)),
                    });
                    *y += 1 + mar_b_eff;
                    return;
                }
                if let Some(icon_name) = node.data_lucide() {
                    let sz = st.width_px.or(st.height_px).unwrap_or(16).clamp(12, 28);
                    let ix = taffy_box.map(|(px, _, _)| px).unwrap_or(x);
                    self.paint.push(PaintOp::DrawLucideIcon {
                        x: ix,
                        y: *y,
                        size: sz,
                        name: icon_name.to_string(),
                        color: st.color,
                    });
                    *y += sz + if taffy_box.is_some() { 0 } else { 2 };
                    return;
                }
                if tag == "svg" {
                    let (sw, sh) = parse_svg_dims(node, &st);
                    let sx_box = if let Some((px, pw, _)) = taffy_box {
                        if sw < pw && (st.margin_auto_x || parent_st.text_align == TextAlign::Center || parent_st.justify_items_center) {
                            px + (pw - sw) / 2
                        } else {
                            px
                        }
                    } else if (st.margin_auto_x || parent_st.text_align == TextAlign::Center || parent_st.justify_items_center) && sw < avail_w {
                        x + (avail_w - sw) / 2
                    } else {
                        x
                    };
                    let svg_alt = node
                        .attr("aria-label")
                        .or_else(|| node.attr("title"))
                        .unwrap_or("")
                        .to_string();
                    let has_complex = svg_has_complex_descendant(self.dom, nid, 0);
                    let col_hex = format!("#{:06X}", st.color.to_u32());
                    if has_complex {
                        let xml = self.dom.serialize_svg_standalone(nid, &col_hex, sw, sh);
                        // Deduplicate identical SVGs so repeated GitHub/icon SVGs rasterize ONCE!
                        let svg_key = if let Some((existing_k, _)) = self.inline_svgs.iter().find(|(_, existing_xml)| *existing_xml == xml) {
                            existing_k.clone()
                        } else {
                            let k = format!("svg://inline/{nid}");
                            if !self.dry_run {
                                if !self.rasterized_images.contains_key(&k)
                                    && let Some(dec) = crate::raster::rasterize_svg_rgba(&xml, sw as u32, sh as u32)
                                {
                                    self.rasterized_images.insert(k.clone(), dec);
                                }
                                if self.inline_svgs.len() < 128 {
                                    self.inline_svgs.push((k.clone(), xml));
                                }
                            }
                            k
                        };
                        self.paint.push(PaintOp::DrawImage {
                            x: sx_box,
                            y: *y,
                            w: sw,
                            h: sh,
                            radius: 0,
                            resolved_url: svg_key,
                            alt: svg_alt,
                            object_cover: false,
                        });
                        if let Some(href) = inherited_href {
                            self.hits.push(HitTarget {
                                kind: HitKind::Link,
                                node_id: nid,
                                dom_id: node.dom_id().map(ToString::to_string),
                                href: Some(href.to_string()),
                                onclick: node.attr("onclick").map(ToString::to_string),
                                form_action: None,
                                x: sx_box,
                                y: *y,
                                w: sw,
                                h: sh,
                            });
                        }
                        if !self.dry_run && self.diagnostics.len() < 48 {
                            self.diagnostics.push(RenderDiagnostic {
                                kind: String::from("InlineSVG"),
                                severity: 0,
                                element: format!("<svg {sw}x{sh}>"),
                                detail: String::from("Complex vector paths rasterized via resvg + tiny-skia"),
                                auto_healed: true,
                            });
                        }
                        *y += sh + if taffy_box.is_some() { 0 } else { 2 };
                        return;
                    }
                    let svg_key = format!("svg://inline/{nid}");
                    // Simple `<rect>`, `<circle>`, `<line>` primitives with viewBox + float coordinate scaling
                    let vb = node.attr("viewbox").or_else(|| node.attr("viewBox")).and_then(|v| {
                        let nums: Vec<f32> = v.split([' ', ',']).filter(|s| !s.is_empty()).filter_map(|s| s.parse::<f32>().ok()).collect();
                        if nums.len() >= 4 && nums[2] > 0.0 && nums[3] > 0.0 {
                            Some((nums[0], nums[1], nums[2], nums[3]))
                        } else {
                            None
                        }
                    });
                    let (vx0, vy0, scale_x, scale_y) = match vb {
                        Some((ox, oy, vw, vh)) => (ox, oy, (sw as f32) / vw, (sh as f32) / vh),
                        None => (0.0, 0.0, 1.0, 1.0),
                    };
                    let mut drew_primitive = false;
                    for &scid in &node.children {
                        if let Some(sn) = self.dom.nodes.get(scid)
                            && let Some(stag) = sn.tag()
                        {
                            let fill_none = sn.attr("fill").is_some_and(|f| f.trim().eq_ignore_ascii_case("none"));
                            let scol = if fill_none {
                                sn.attr("stroke").and_then(parse_simple_svg_color).unwrap_or(st.color)
                            } else {
                                sn.attr("fill").or_else(|| sn.attr("stroke")).and_then(parse_simple_svg_color).unwrap_or(st.color)
                            };
                            let pf = |k: &str, def: f32| -> f32 {
                                sn.attr(k).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok()).unwrap_or(def)
                            };
                            match stag {
                                "rect" => {
                                    let rx = round_i32((pf("x", 0.0) - vx0) * scale_x);
                                    let ry = round_i32((pf("y", 0.0) - vy0) * scale_y);
                                    let rw = round_i32(pf("width", sw as f32) * scale_x).max(1);
                                    let rh = round_i32(pf("height", sh as f32) * scale_y).max(1);
                                    self.paint.push(PaintOp::DrawSvgShape { x: sx_box + rx.clamp(0, sw), y: *y + ry.clamp(0, sh), w: rw.min(sw), h: rh.min(sh), kind: 0, color: scol });
                                    drew_primitive = true;
                                }
                                "circle" => {
                                    let cx = round_i32((pf("cx", (sw as f32) * 0.5) - vx0) * scale_x);
                                    let cy = round_i32((pf("cy", (sh as f32) * 0.5) - vy0) * scale_y);
                                    let r = round_i32(pf("r", (sw as f32) * 0.3) * scale_x.min(scale_y)).max(1);
                                    self.paint.push(PaintOp::DrawSvgShape { x: sx_box + (cx - r).max(0), y: *y + (cy - r).max(0), w: (r * 2).min(sw), h: (r * 2).min(sh), kind: 1, color: scol });
                                    drew_primitive = true;
                                }
                                "line" => {
                                    let x1 = round_i32((pf("x1", 0.0) - vx0) * scale_x);
                                    let y1 = round_i32((pf("y1", 0.0) - vy0) * scale_y);
                                    let x2 = round_i32((pf("x2", sw as f32) - vx0) * scale_x);
                                    let y2 = round_i32((pf("y2", sh as f32) - vy0) * scale_y);
                                    self.paint.push(PaintOp::DrawSvgShape { x: sx_box + x1, y: *y + y1, w: x2 - x1, h: y2 - y1, kind: 2, color: scol });
                                    drew_primitive = true;
                                }
                                _ => {}
                            }
                        }
                    }
                    if !drew_primitive {
                        let xml = self.dom.serialize_svg_standalone(nid, &col_hex, sw, sh);
                        if !self.dry_run {
                            if !self.rasterized_images.contains_key(&svg_key)
                                && let Some(dec) = crate::raster::rasterize_svg_rgba(&xml, sw as u32, sh as u32)
                            {
                                self.rasterized_images.insert(svg_key.clone(), dec);
                            }
                            if !self.inline_svgs.iter().any(|(k, _)| k == &svg_key) && self.inline_svgs.len() < 48 {
                                self.inline_svgs.push((svg_key.clone(), xml));
                            }
                        }
                        self.paint.push(PaintOp::DrawImage {
                            x: sx_box,
                            y: *y,
                            w: sw,
                            h: sh,
                            radius: 0,
                            resolved_url: svg_key,
                            alt: String::new(),
                            object_cover: false,
                        });
                    }
                    *y += sh + if taffy_box.is_some() { 0 } else { 2 };
                    return;
                }

                // Real W3C `<table>` -> `<tr>` -> `<td>`/`<th>` unified multi-row column-aligned table solver
                // (supports nested tables, `cellspacing`, `cellpadding`, `colspan`, `%` & `px` widths, shrink-to-fit tables, `<tr bgcolor>`, spacer rows!)
                if tag == "table" {
                    *y += mar_t_eff;
                    let max_tw = taffy_box.map(|(_, pw, _)| pw).unwrap_or((avail_w - st.mar_l - st.mar_r).max(24));
                    let cellspacing = node
                        .attr("cellspacing")
                        .and_then(|s| s.trim_end_matches("px").parse::<i32>().ok())
                        .unwrap_or(if node.attr("border").is_some_and(|b| b != "0") { 2 } else { 0 })
                        .clamp(0, 16);
                    let cellpadding = node
                        .attr("cellpadding")
                        .and_then(|s| s.trim_end_matches("px").parse::<i32>().ok())
                        .unwrap_or(1)
                        .clamp(0, 24);

                    let mut raw_rows: Vec<usize> = Vec::new();
                    collect_table_rows(self.dom, nid, &mut raw_rows);

                    // Pass 1: discover column count and aggregate unified per-column width constraints across ALL rows!
                    let mut visible_rows: Vec<(usize, ComputedStyle, Vec<usize>)> = Vec::with_capacity(raw_rows.len());
                    let mut num_cols = 0usize;
                    let mut has_pct_col = false;
                    for rid in raw_rows {
                        let mut r_st = self.styles.compute_style(self.dom, rid, Some(&st));
                        if r_st.display == Display::None {
                            continue;
                        }
                        if node.attr("align").is_none() && r_st.text_align == TextAlign::Center && self.dom.nodes[rid].attr("align").is_none() {
                            r_st.text_align = TextAlign::Left;
                        }
                        let cells: Vec<usize> = self.dom.nodes[rid]
                            .children
                            .iter()
                            .copied()
                            .filter(|&cid| matches!(self.dom.nodes[cid].tag(), Some("td" | "th")))
                            .collect();
                        let mut row_cols = 0usize;
                        for &cid in &cells {
                            let cspan = self.dom.nodes[cid]
                                .attr("colspan")
                                .and_then(|s| s.parse::<usize>().ok())
                                .unwrap_or(1)
                                .clamp(1, 24);
                            row_cols += cspan;
                        }
                        num_cols = num_cols.max(row_cols).min(24);
                        visible_rows.push((rid, r_st, cells));
                    }

                    let mut col_explicit_px = alloc::vec![0i32; num_cols];
                    let mut col_pct = alloc::vec![0.0f32; num_cols];
                    let mut col_pref_w = alloc::vec![0i32; num_cols];
                    let mut col_has_content = alloc::vec![false; num_cols];

                    if num_cols > 0 {
                        for (_, r_st, cells) in &visible_rows {
                            let mut col_idx = 0usize;
                            for &cid in cells {
                                if col_idx >= num_cols {
                                    break;
                                }
                                let cspan = self.dom.nodes[cid]
                                    .attr("colspan")
                                    .and_then(|s| s.parse::<usize>().ok())
                                    .unwrap_or(1)
                                    .clamp(1, num_cols - col_idx);
                                let cst = self.styles.compute_style(self.dom, cid, Some(r_st));
                                let pad_h = cst.pad_l.max(cellpadding) + cst.pad_r.max(cellpadding);
                                let intr = self.measure_intrinsic_width(cid, &cst, max_tw.max(40));
                                if intr > 2 {
                                    for flag in &mut col_has_content[col_idx..col_idx + cspan] {
                                        *flag = true;
                                    }
                                }
                                if cspan == 1 {
                                    if let Some(wpx) = cst.width_px {
                                        col_explicit_px[col_idx] = col_explicit_px[col_idx].max(wpx + cellpadding * 2);
                                    } else if let Some(pct) = cst.width_pct {
                                        col_pct[col_idx] = col_pct[col_idx].max(pct);
                                        has_pct_col = true;
                                    }
                                    let cell_want = if intr <= 2 { 0 } else { intr + pad_h + 4 };
                                    col_pref_w[col_idx] = col_pref_w[col_idx].max(cell_want);
                                } else if intr > 2 {
                                    let cur_span_sum: i32 = (col_idx..col_idx + cspan)
                                        .map(|k| col_explicit_px[k].max(col_pref_w[k]))
                                        .sum();
                                    let want = intr + pad_h + 4;
                                    if want > cur_span_sum {
                                        let add_each = (want - cur_span_sum + (cspan as i32) - 1) / (cspan as i32);
                                        for pref in &mut col_pref_w[col_idx..col_idx + cspan] {
                                            *pref += add_each;
                                        }
                                    }
                                }
                                col_idx += cspan;
                            }
                        }
                    }

                    let total_spacing = if num_cols > 0 {
                        cellspacing * ((num_cols as i32) + 1)
                    } else {
                        0
                    };
                    let has_explicit_table_w = st.width_px.is_some() || st.width_pct.is_some() || taffy_box.is_some();
                    let natural_cols_sum: i32 = (0..num_cols)
                        .map(|k| col_explicit_px[k].max(col_pref_w[k]).max(if col_has_content[k] { 18 } else { 8 }))
                        .sum();
                    let natural_table_w = (natural_cols_sum + total_spacing + st.pad_l + st.pad_r).clamp(24, max_tw.max(24));

                    let mut tw = if let Some((_, pw, _)) = taffy_box {
                        pw
                    } else if let Some(wpx) = st.width_px {
                        wpx.min(max_tw)
                    } else if let Some(pct) = st.width_pct {
                        (((avail_w as f32) * pct / 100.0) as i32).clamp(24, avail_w.max(24))
                    } else if has_pct_col {
                        max_tw
                    } else {
                        // Shrink-to-fit W3C auto table width (e.g. 7-zip download tables & HN story inner table!)
                        natural_table_w
                    };
                    if let Some(mw) = st.max_width_px {
                        tw = tw.min(mw);
                    }
                    tw = tw.max(24);

                    let tx = if let Some((px, _, _)) = taffy_box {
                        px
                    } else if (st.margin_auto_x || node.attr("align").is_some_and(|a| a.eq_ignore_ascii_case("center")) || parent_st.text_align == TextAlign::Center) && tw < avail_w {
                        x + (avail_w - tw) / 2
                    } else {
                        x + st.mar_l
                    };

                    // Pass 2: solve unified `col_widths[0..num_cols]` across the entire table!
                    let inner_tw = (tw - total_spacing - st.pad_l - st.pad_r).max(num_cols.max(1) as i32 * 12);
                    let mut col_widths = alloc::vec![0i32; num_cols];
                    let mut col_is_flex = alloc::vec![false; num_cols];
                    let mut fixed_sum = 0i32;
                    let mut flex_weight_sum = 0i32;

                    for k in 0..num_cols {
                        if col_pct[k] > 0.0 {
                            let pw = (((inner_tw as f32) * col_pct[k] / 100.0) as i32).max(16);
                            col_widths[k] = pw;
                            fixed_sum += pw;
                        } else if col_explicit_px[k] > 0 {
                            // Honor explicit px width while expanding enough to prevent mid-word clipping (e.g. 7-zip `Download` inside `width=60`)
                            let min_safe = col_pref_w[k].min(120);
                            let w_fixed = col_explicit_px[k].max(min_safe).min(inner_tw);
                            col_widths[k] = w_fixed;
                            fixed_sum += w_fixed;
                        } else if num_cols >= 2 && col_pref_w[k] <= 84 {
                            // Compact columns (`1.` rank, `▲` votearrow, `Y` logo, `login`) stay tightly fitted!
                            let w_compact = if col_pref_w[k] == 0 {
                                14
                            } else {
                                col_pref_w[k].clamp(16, 88)
                            };
                            col_widths[k] = w_compact;
                            fixed_sum += w_compact;
                        } else {
                            let weight = col_pref_w[k].max(64);
                            col_widths[k] = weight;
                            col_is_flex[k] = true;
                            flex_weight_sum += weight;
                        }
                    }

                    if flex_weight_sum > 0 && (has_explicit_table_w || has_pct_col || fixed_sum + flex_weight_sum > inner_tw) {
                        let rem = (inner_tw - fixed_sum).max(24);
                        for k in 0..num_cols {
                            if col_is_flex[k] {
                                col_widths[k] = (((rem as i64) * (col_widths[k] as i64)) / (flex_weight_sum as i64)).max(24) as i32;
                            }
                        }
                    }
                    let sum_cols: i32 = col_widths.iter().sum();
                    if sum_cols > inner_tw && sum_cols > 0 {
                        for cw in &mut col_widths {
                            *cw = (((*cw as i64) * (inner_tw as i64)) / (sum_cols as i64)).max(12) as i32;
                        }
                    } else if (has_explicit_table_w || has_pct_col) && sum_cols < inner_tw && num_cols > 0 {
                        // Distribute leftover slack to flex columns, or last column if all fixed
                        let slack = inner_tw - sum_cols;
                        let flex_cnt = col_is_flex.iter().filter(|&&f| f).count() as i32;
                        if flex_cnt > 0 {
                            let add = slack / flex_cnt;
                            for k in 0..num_cols {
                                if col_is_flex[k] {
                                    col_widths[k] += add;
                                }
                            }
                        } else {
                            col_widths[num_cols - 1] += slack;
                        }
                    } else if !has_explicit_table_w && !has_pct_col && num_cols > 0 {
                        tw = (sum_cols + total_spacing + st.pad_l + st.pad_r).max(24);
                    }

                    let has_table_border = st.border_b > 0 || st.border_t > 0 || node.attr("border").is_some_and(|b| b != "0");
                    let table_start_y = *y;
                    let table_bg_slot = self.paint.ops.len();
                    if st.bg.is_some_and(|c| c.a > 0) {
                        self.paint.push(PaintOp::FillRect { x: tx, y: table_start_y, w: tw, h: 0, color: Rgba::TRANSPARENT });
                    }

                    if cellspacing > 0 {
                        *y += cellspacing;
                    }
                    *y += st.pad_t;

                    for (_rid, r_st, cells) in visible_rows {
                        if cells.is_empty() {
                            *y += r_st.height_px.unwrap_or(0);
                            continue;
                        }
                        let row_y = *y;
                        let row_bg = r_st.bg.filter(|c| c.a > 0);
                        let mut row_h = r_st.height_px.unwrap_or(0);
                        let mut col_cursor = 0usize;
                        let mut cx = tx + st.pad_l + cellspacing;
                        let mut cell_bgs: Vec<(usize, i32, i32, Rgba)> = Vec::new();
                        let mut row_had_nonempty = false;

                        for cid in cells {
                            if col_cursor >= num_cols {
                                break;
                            }
                            let cspan = self.dom.nodes[cid]
                                .attr("colspan")
                                .and_then(|s| s.parse::<usize>().ok())
                                .unwrap_or(1)
                                .clamp(1, num_cols - col_cursor);
                            let col_w: i32 = col_widths[col_cursor..col_cursor + cspan].iter().sum::<i32>()
                                + cellspacing * ((cspan.saturating_sub(1)) as i32);

                            let is_th = self.dom.nodes[cid].tag() == Some("th");
                            let mut cst = self.styles.compute_style(self.dom, cid, Some(&r_st));
                            if let Some(al) = self.dom.nodes[cid].attr("align") {
                                cst.text_align = if al.eq_ignore_ascii_case("right") {
                                    TextAlign::Right
                                } else if al.eq_ignore_ascii_case("center") {
                                    TextAlign::Center
                                } else {
                                    TextAlign::Left
                                };
                            } else if is_th && self.dom.nodes[cid].attr("style").is_none_or(|s| !s.contains("text-align")) {
                                cst.text_align = TextAlign::Center;
                            }
                            if is_th {
                                if cst.bg.is_none() && row_bg.is_none() {
                                    cst.bg = Some(Rgba::rgb(0xF1F5F9));
                                }
                                if cst.font_weight < 600 {
                                    cst.font_weight = 700;
                                }
                            }
                            if let Some(cbg) = cst.bg.filter(|c| c.a > 0).or(row_bg) {
                                let slot = self.paint.ops.len();
                                self.paint.push(PaintOp::FillRect { x: cx, y: row_y, w: col_w, h: 0, color: Rgba::TRANSPARENT });
                                cell_bgs.push((slot, cx, col_w, cbg));
                            }
                            let pad_l = cst.pad_l.max(cellpadding);
                            let pad_r = cst.pad_r.max(cellpadding);
                            let pad_t = cst.pad_t.max(cellpadding);
                            let pad_b = cst.pad_b.max(cellpadding);
                            let mut cy = row_y + pad_t;
                            let has_el_kids = self.dom.nodes[cid]
                                .children
                                .iter()
                                .any(|&k| matches!(self.dom.nodes[k].kind, NodeKind::Element { .. }));
                            if has_el_kids {
                                row_had_nonempty = true;
                                self.layout_children_flow(
                                    cid,
                                    &cst,
                                    cx + pad_l,
                                    &mut cy,
                                    (col_w - pad_l - pad_r).max(12),
                                    inherited_href,
                                );
                            } else {
                                let cell_txt = self.dom.text_content(cid);
                                if !cell_txt.trim().is_empty() {
                                    row_had_nonempty = true;
                                    let fs = cst.font_size.clamp(11, 16);
                                    let (lines, th) = wrap_text_lines(
                                        &cell_txt,
                                        (col_w - pad_l - pad_r).max(12),
                                        fs,
                                        is_th || cst.font_weight >= 600,
                                        cst.monospace,
                                        13,
                                        cst.nowrap,
                                    );
                                    let lh = if lines.is_empty() { 16 } else { (th / (lines.len() as i32)).max(14) };
                                    for (li, line) in lines.iter().enumerate() {
                                        self.paint.push(PaintOp::DrawText {
                                            x: cx + pad_l,
                                            y: cy + (li as i32) * lh,
                                            max_w: (col_w - pad_l - pad_r).max(12),
                                            text: line.clone(),
                                            color: cst.color,
                                            font_size: fs,
                                            bold: is_th || cst.font_weight >= 600,
                                            monospace: cst.monospace,
                                            underline: cst.underline,
                                            align: cst.text_align,
                                        });
                                    }
                                    cy += th;
                                }
                            }
                            let min_cell_h = if row_had_nonempty { 16 } else { (pad_t + pad_b).max(2) };
                            let ch = (cy + pad_b - row_y).max(cst.height_px.unwrap_or(0)).max(min_cell_h);
                            if ch > row_h {
                                row_h = ch;
                            }
                            cx += col_w + cellspacing;
                            col_cursor += cspan;
                        }
                        for (slot, bx_c, bw_c, cbg) in cell_bgs {
                            self.paint.ops[slot] = PaintOp::FillRect { x: bx_c, y: row_y, w: bw_c, h: row_h, color: cbg };
                        }
                        if r_st.border_b > 0 || has_table_border {
                            self.paint.push(PaintOp::BorderSide {
                                x: tx,
                                y: row_y + row_h - 1,
                                w: tw,
                                h: 1,
                                color: st.border_color.unwrap_or(Rgba::rgb(0xCBD5E1)),
                            });
                        }
                        *y = row_y + row_h + cellspacing;
                    }
                    *y += st.pad_b;
                    if let Some(tbg) = st.bg.filter(|c| c.a > 0) {
                        self.paint.ops[table_bg_slot] = PaintOp::FillRect {
                            x: tx,
                            y: table_start_y,
                            w: tw,
                            h: (*y - table_start_y).max(0),
                            color: tbg,
                        };
                    }
                    *y += mar_b_eff + if taffy_box.is_some() { 0 } else { 2 };
                    return;
                }

                // Compute box horizontal bounds (`taffy_box`, `float: right`, `width`, `max-width`, `mx-auto` centering!)
                let (bx, box_w) = if let Some((px, pw, _)) = taffy_box {
                    (px, pw.max(1))
                } else {
                    let mut bw = if let Some(wpx) = st.width_px {
                        wpx.min(avail_w)
                    } else if let Some(pct) = st.width_pct {
                        (((avail_w as f32) * pct / 100.0) as i32).min(avail_w)
                    } else if st.float_right || st.float_left || matches!(st.display, Display::InlineBlock | Display::InlineFlex) {
                        self.measure_intrinsic_width(nid, parent_st, avail_w).min(avail_w)
                    } else {
                        (avail_w - st.mar_l - st.mar_r).max(24.min(avail_w.max(1)))
                    };
                    if let Some(mw) = st.max_width_px {
                        bw = bw.min(mw);
                    }
                    if let Some(minw) = st.min_width_px {
                        bw = bw.max(minw.min(avail_w));
                    }
                    let pos_x = if st.float_right && bw < avail_w {
                        x + (avail_w - bw - st.mar_r).max(0)
                    } else if (st.margin_auto_x || (st.margin_auto_l && st.margin_auto_r) || parent_st.justify_items_center) && bw < avail_w {
                        x + (avail_w - bw) / 2
                    } else if st.margin_auto_l && !st.margin_auto_r && bw < avail_w {
                        x + (avail_w - bw - st.mar_r).max(0)
                    } else {
                        x + st.mar_l
                    };
                    (pos_x, bw)
                };

                let link_href = if tag == "a" {
                    node.attr("href").and_then(|h| {
                        let ht = h.trim();
                        if ht.starts_with('#') {
                            Some(ht.to_string())
                        } else {
                            resolve_url(self.base_url, ht)
                        }
                    })
                } else {
                    inherited_href.map(ToString::to_string)
                };

                // `<img>` / `<picture>` leaf element
                if tag == "img" || tag == "picture" {
                    *y += mar_t_eff + st.pad_t;
                    let (iw, ih) = self.compute_image_size(nid, &st, box_w);
                    let ix = if taffy_box.is_none() && (st.margin_auto_x || parent_st.text_align == TextAlign::Center || parent_st.justify_items_center) && iw < avail_w {
                        x + (avail_w - iw) / 2
                    } else {
                        bx
                    };
                    self.emit_image(nid, &st, parent_st, ix, *y, iw, ih, link_href.as_deref());
                    *y += ih + st.pad_b + mar_b_eff;
                    return;
                }

                // `<input>` / `<select>` / `<textarea>` interactive form controls
                if matches!(tag.as_str(), "input" | "select" | "textarea") {
                    let itype = node.attr("type").unwrap_or("text").to_ascii_lowercase();
                    if itype == "hidden" {
                        return;
                    }
                    // Render `<input type="submit" value="Google Search">` cleanly without double-boxing parent `.lsbb`!
                    if itype == "submit" || itype == "button" || itype == "reset" {
                        let lbl = node.attr("value").unwrap_or("Submit");
                        let fsz = st.font_size.clamp(12, 15);
                        let max_bw = if taffy_box.is_some() { box_w.max(1) } else { avail_w.max(1) };
                        let bw = if taffy_box.is_some() {
                            box_w
                        } else {
                            (estimate_text_width(lbl, fsz, st.font_weight >= 600, false) + st.pad_l.max(12) + st.pad_r.max(12))
                                .clamp(68.min(max_bw), max_bw)
                        };
                        let bh = st.height_px.unwrap_or(32).clamp(24, 44);
                        let bxx = if taffy_box.is_none() && parent_st.text_align == TextAlign::Center && bw < avail_w {
                            x + (avail_w - bw) / 2
                        } else {
                            bx
                        };
                        *y += mar_t_eff;
                        let rad = st.border_radius.clamp(0, 12);
                        if st.border_none {
                            // CSS explicitly set `border: none` (e.g. Google's `.lsbb > input.lsb`):
                            // only paint fill if explicitly set; let parent `.lsbb` provide the single clean button frame!
                            if let Some(bg) = st.bg.filter(|c| c.a > 0) {
                                if rad > 0 {
                                    self.paint.push(PaintOp::FillRoundedRect { x: bxx, y: *y, w: bw, h: bh, radius: rad, color: bg });
                                } else {
                                    self.paint.push(PaintOp::FillRect { x: bxx, y: *y, w: bw, h: bh, color: bg });
                                }
                            }
                        } else {
                            let bg = st.bg.unwrap_or(Rgba::rgb(0xF3F5F6));
                            self.paint.push(PaintOp::FillRoundedRect { x: bxx, y: *y, w: bw, h: bh, radius: rad, color: bg });
                            self.paint.push(PaintOp::StrokeRoundedBorder {
                                x: bxx,
                                y: *y,
                                w: bw,
                                h: bh,
                                radius: rad,
                                width: 1,
                                color: st.border_color.unwrap_or(Rgba::rgb(0xCBD5E1)),
                            });
                        }
                        self.paint.push(PaintOp::DrawText {
                            x: bxx,
                            y: *y + ((bh - (fsz as i32)) / 2).max(1),
                            max_w: bw,
                            text: lbl.to_string(),
                            color: st.color,
                            font_size: fsz,
                            bold: st.font_weight >= 600,
                            monospace: false,
                            underline: false,
                            align: TextAlign::Center,
                        });
                        self.record_inspect_box(nid, &st, bxx, *y, bw, bh, None);
                        let form_act = find_enclosing_form_action(self.dom, nid, self.base_url);
                        self.hits.push(HitTarget {
                            kind: HitKind::Button,
                            node_id: nid,
                            dom_id: node.dom_id().map(ToString::to_string),
                            href: None,
                            onclick: node.attr("onclick").map(ToString::to_string),
                            form_action: form_act,
                            x: bxx,
                            y: *y,
                            w: bw,
                            h: bh,
                        });
                        *y += bh + mar_b_eff + if taffy_box.is_some() { 0 } else { 4 };
                        return;
                    }
                    *y += mar_t_eff;
                    let ih = if tag == "textarea" {
                        let rows = node.attr("rows").and_then(|r| r.parse::<i32>().ok()).unwrap_or(1);
                        st.height_px.unwrap_or(if rows <= 1 { 38 } else { 84 })
                    } else {
                        st.height_px.unwrap_or(34)
                    };
                    let fkey = node
                        .dom_id()
                        .or_else(|| node.attr("name"))
                        .map(ToString::to_string)
                        .unwrap_or_else(|| format!("input_{nid}"));
                    let placeholder = node
                        .attr("placeholder")
                        .or_else(|| node.attr("aria-label"))
                        .or_else(|| node.attr("title"))
                        .or_else(|| node.attr("value"))
                        .unwrap_or(if tag == "select" { "Select..." } else { "" })
                        .to_string();
                    let input_border = if st.border_t == 0 && st.border_r == 0 && st.border_b == 0 && st.border_l == 0 && node.attr("style").is_some_and(|s| s.contains("border:none") || s.contains("border:0")) {
                        Rgba::TRANSPARENT
                    } else {
                        st.border_color.unwrap_or(Rgba::rgb(0xCBD5E1))
                    };
                    self.record_inspect_box(nid, &st, bx, *y, box_w, ih, None);
                    self.paint.push(PaintOp::DrawInput {
                        x: bx,
                        y: *y,
                        w: box_w,
                        h: ih,
                        radius: st.border_radius.max(6),
                        field_key: fkey.clone(),
                        placeholder,
                        bg: st.bg.unwrap_or(Rgba::WHITE),
                        border: input_border,
                        color: st.color,
                    });
                    let form_act = find_enclosing_form_action(self.dom, nid, self.base_url);
                    self.hits.push(HitTarget {
                        kind: HitKind::Input,
                        node_id: nid,
                        dom_id: Some(fkey),
                        href: None,
                        onclick: node.attr("onclick").map(ToString::to_string),
                        form_action: form_act,
                        x: bx,
                        y: *y,
                        w: box_w,
                        h: ih,
                    });
                    *y += ih + mar_b_eff + if taffy_box.is_some() { 0 } else { 4 };
                    return;
                }

                // Container / Text / Flex / Grid element
                *y += mar_t_eff;
                let start_y = *y;
                // Reserve decoration slot BEFORE laying out children so box background paints behind children!
                let deco_start_idx = self.paint.ops.len();
                let need_bg = st.has_visual_box();
                if need_bg {
                    // Placeholder op replaced once height is known
                    self.paint.push(PaintOp::FillRect {
                        x: bx,
                        y: start_y,
                        w: box_w,
                        h: 0,
                        color: Rgba::TRANSPARENT,
                    });
                }

                let inner_x = bx + st.pad_l;
                let inner_w = (box_w - st.pad_l - st.pad_r).max(16);
                let mut cur_y = start_y + st.pad_t;

                let all_kids = self.visible_children(nid);
                // Separate normal-flow children from `position: absolute` overlay children!
                let mut normal_kids = Vec::new();
                let mut abs_kids = Vec::new();
                for &cid in &all_kids {
                    let is_abs = matches!(self.dom.nodes[cid].kind, NodeKind::Element { .. })
                        && self.styles.compute_style(self.dom, cid, Some(&st)).position == Position::Absolute;
                    if is_abs {
                        abs_kids.push(cid);
                    } else {
                        normal_kids.push(cid);
                    }
                }

                // Pure leaf button / link / text block fast path
                let only_text = !normal_kids.is_empty()
                    && normal_kids.iter().all(|&c| matches!(self.dom.nodes[c].kind, NodeKind::Text(_)));
                if only_text {
                    let raw = self.dom.text_content(nid);
                    let disp = if st.text_upper { raw.to_uppercase() } else { raw };
                    let bold = st.font_weight >= 600;
                    let (lines, th) = wrap_text_lines(
                        &disp,
                        inner_w,
                        st.font_size,
                        bold,
                        st.monospace,
                        st.line_height_x10,
                        st.nowrap,
                    );
                    let lh = if lines.is_empty() { 0 } else { th / (lines.len() as i32) };
                    let stretched_min_h = taffy_box.and_then(|(_, _, sh)| sh).unwrap_or(0);
                    let box_h = st
                        .height_px
                        .unwrap_or(th + st.pad_t + st.pad_b)
                        .max(st.min_height_px.unwrap_or(0))
                        .max(stretched_min_h)
                        .max(th + st.pad_t + st.pad_b);
                    let text_y0 = if st.height_px.is_some() || tag == "button" {
                        start_y + ((box_h - th) / 2).max(st.pad_t)
                    } else {
                        cur_y
                    };
                    let align = if tag == "button" { TextAlign::Center } else { st.text_align };
                    for (li, ln) in lines.into_iter().enumerate() {
                        self.paint.push(PaintOp::DrawText {
                            x: inner_x,
                            y: text_y0 + (li as i32) * lh,
                            max_w: inner_w,
                            text: ln,
                            color: st.color,
                            font_size: st.font_size,
                            bold,
                            monospace: st.monospace,
                            underline: st.underline,
                            align,
                        });
                    }
                    cur_y = start_y + box_h - st.pad_b;
                } else {
                    match st.display {
                        Display::Flex | Display::InlineFlex | Display::Grid => {
                            self.layout_flex_or_grid_taffy(
                                &normal_kids,
                                &st,
                                inner_x,
                                &mut cur_y,
                                inner_w,
                                link_href.as_deref(),
                            );
                        }
                        _ => {
                            self.layout_children_flow(nid, &st, inner_x, &mut cur_y, inner_w, link_href.as_deref());
                        }
                    }
                }

                let mut total_h = (cur_y + st.pad_b - start_y).max(st.pad_t + st.pad_b);
                if let Some(hpx) = st.height_px {
                    total_h = if st.overflow_hidden { hpx } else { total_h.max(hpx) };
                }
                if let Some(mh) = st.min_height_px {
                    total_h = total_h.max(mh);
                }
                if let Some((_, _, Some(sh))) = taffy_box
                    && !st.overflow_hidden
                {
                    total_h = total_h.max(sh);
                }
                if let Some(ratio) = st.aspect_ratio {
                    let target_h = ((box_w as f32) / ratio.max(0.25)) as i32;
                    total_h = total_h.max(target_h);
                }

                // Backfill box decorations cleanly BEFORE child paint ops!
                let mut child_clip_insert_idx = deco_start_idx;
                let bg_img_resolved = st
                    .bg_image_url
                    .as_deref()
                    .and_then(|u| if u.starts_with("data:image/") { Some(u.to_string()) } else { resolve_url(self.base_url, u) });
                if need_bg || bg_img_resolved.is_some() {
                    let mut deco_ctx = PaintList::new();
                    core::mem::swap(&mut self.paint, &mut deco_ctx);
                    if need_bg {
                        self.emit_box_decorations(bx, start_y, box_w, total_h, &st);
                    }
                    if let Some(bg_u) = bg_img_resolved {
                        if !self.dry_run
                            && bg_u.starts_with("data:image/")
                            && !self.rasterized_images.contains_key(&bg_u)
                            && let Some(dec) = crate::raster::decode_data_uri_rgba(&bg_u, 512)
                        {
                            self.rasterized_images.insert(bg_u.clone(), dec);
                        }
                        self.paint.push(PaintOp::DrawImage {
                            x: bx,
                            y: start_y,
                            w: box_w,
                            h: total_h,
                            radius: st.border_radius.min(box_w / 2).min(total_h / 2),
                            resolved_url: bg_u,
                            alt: String::new(),
                            object_cover: true,
                        });
                    }
                    let new_decos = core::mem::take(&mut self.paint.ops);
                    let deco_len = new_decos.len();
                    core::mem::swap(&mut self.paint, &mut deco_ctx);
                    if need_bg {
                        self.paint.ops.splice(deco_start_idx..=deco_start_idx, new_decos);
                    } else {
                        self.paint.ops.splice(deco_start_idx..deco_start_idx, new_decos);
                    }
                    child_clip_insert_idx = deco_start_idx + deco_len;
                }

                // Position `absolute` overlays INSIDE `relative` parent box (e.g. hero gradient scrim + badges!)
                for &acid in &abs_kids {
                    let ast = self.styles.compute_style(self.dom, acid, Some(&st));
                    if ast.display == Display::None {
                        continue;
                    }
                    // Full-bleed gradient scrim (`absolute inset-0 bg-gradient-to-t ...`)
                    if ast.top == Some(0) && ast.bottom == Some(0) && ast.left == Some(0) && ast.right == Some(0) {
                        if let Some((from, to, horiz)) = ast.bg_gradient {
                            self.paint.push(PaintOp::FillLinearGradient {
                                x: bx,
                                y: start_y,
                                w: box_w,
                                h: total_h,
                                radius: st.border_radius.min(box_w / 2).min(total_h / 2),
                                from,
                                to,
                                horizontal: horiz,
                            });
                        }
                        continue;
                    }
                    if self.dom.text_content(acid).trim().is_empty()
                        && ast.bottom.is_none()
                        && ast.top.is_none()
                        && ast.top_pct.is_none()
                    {
                        continue;
                    }
                    let aw = if ast.left.is_some() && ast.right.is_some() {
                        (box_w - ast.left.unwrap_or(0) - ast.right.unwrap_or(0)).max(60)
                    } else if let Some(wpx) = ast.width_px {
                        wpx.min(box_w.max(40))
                    } else {
                        self.measure_intrinsic_width(acid, &st, (box_w - 28).max(60))
                    };
                    let ax = if let Some(lp) = ast.left_pct {
                        (bx + round_i32((box_w as f32) * lp / 100.0)).clamp(bx, (bx + box_w - aw).max(bx))
                    } else if let Some(rp) = ast.right_pct {
                        (bx + box_w - round_i32((box_w as f32) * rp / 100.0) - aw).clamp(bx, (bx + box_w - aw).max(bx))
                    } else if let Some(l_off) = ast.left {
                        bx + l_off
                    } else if let Some(r_off) = ast.right {
                        (bx + box_w - r_off - aw).max(bx)
                    } else {
                        bx + 14
                    };
                    let op_s = self.paint.ops.len();
                    let hit_s = self.hits.len();
                    let mut ay = if let Some(tp) = ast.top_pct {
                        start_y + round_i32((total_h.max(240) as f32) * tp / 100.0)
                    } else if ast.bottom.is_some() {
                        start_y
                    } else {
                        start_y + ast.top.unwrap_or(12)
                    };
                    self.layout_node(acid, &st, ax, &mut ay, aw, link_href.as_deref());
                    // Measure true rendered height for `bottom: N` absolute overlays and align accurately to bottom edge!
                    if let Some(b_off) = ast.bottom {
                        let actual_h = (ay - start_y).max(20);
                        let target_y = (start_y + total_h - b_off - actual_h).max(start_y + 10);
                        let dy = target_y - start_y;
                        if dy > 0 {
                            shift_paint_ops_y(&mut self.paint.ops[op_s..], dy);
                            for h in &mut self.hits[hit_s..] {
                                h.y += dy;
                            }
                        }
                    }
                }

                // Wrap all child paint ops with `PushClip`/`PopClip` when `overflow: hidden`!
                if st.overflow_hidden && box_w > 0 && total_h > 0 && child_clip_insert_idx < self.paint.ops.len() {
                    let clip_h = st.height_px.unwrap_or(total_h);
                    self.paint.ops.insert(
                        child_clip_insert_idx,
                        PaintOp::PushClip {
                            x: bx,
                            y: start_y,
                            w: box_w,
                            h: clip_h,
                        },
                    );
                    self.paint.push(PaintOp::PopClip);
                }
                // Record inspectable layout box for DevTools Element Inspector & right-click Inspect Element!
                self.record_inspect_box(nid, &st, bx, start_y, box_w, total_h, link_href.as_deref());
                // Register hit targets for `<a>` and `<button>` (including `onclick` & enclosing `<form action>`)
                let onclick_attr = node.attr("onclick").map(ToString::to_string);
                let form_action = if tag == "button" {
                    find_enclosing_form_action(self.dom, nid, self.base_url)
                } else {
                    None
                };
                if tag == "a" && (link_href.is_some() || onclick_attr.is_some()) {
                    self.hits.push(HitTarget {
                        kind: HitKind::Link,
                        node_id: nid,
                        dom_id: node.dom_id().map(ToString::to_string),
                        href: link_href,
                        onclick: onclick_attr,
                        form_action: None,
                        x: bx,
                        y: start_y,
                        w: box_w,
                        h: total_h,
                    });
                } else if tag == "button" || onclick_attr.is_some() {
                    self.hits.push(HitTarget {
                        kind: HitKind::Button,
                        node_id: nid,
                        dom_id: node.dom_id().map(ToString::to_string),
                        href: link_href,
                        onclick: onclick_attr,
                        form_action,
                        x: bx,
                        y: start_y,
                        w: box_w,
                        h: total_h,
                    });
                }

                *y = start_y + total_h + mar_b_eff;
            }
        }
    }

    /// Real W3C CSS Flexbox & CSS Grid Layout powered by **`taffy::TaffyTree`** (`DioxusLabs/taffy` — Blitz's layout engine!).
    fn layout_flex_or_grid_taffy(
        &mut self,
        kids: &[usize],
        st: &ComputedStyle,
        x: i32,
        y: &mut i32,
        avail_w: i32,
        inherited_href: Option<&str>,
    ) {
        use taffy::style_helpers::{
            evenly_sized_tracks, flex as taffy_flex, length as taffy_len, span as taffy_span,
        };
        use taffy::{
            AlignItems as TaffyAlignItems, AvailableSpace, Dimension, Display as TaffyDisplay,
            FlexDirection, FlexWrap, GridPlacement, JustifyContent, LengthPercentage,
            LengthPercentageAuto, Line, NodeId, Rect, Size, Style as TaffyStyle, TaffyTree,
            TrackSizingFunction,
        };

        #[derive(Clone, Copy)]
        struct TaffyChildCtx {
            cid: usize,
            no_shrink: bool,
        }

        let flat_kids = self.flatten_contents_children(kids, st, 0);
        let is_grid = st.display == Display::Grid;
        let cols = st.grid_cols.clamp(1, 12);

        let mut tree: TaffyTree<TaffyChildCtx> = TaffyTree::with_capacity(flat_kids.len() + 1);
        let mut child_entries: Vec<(NodeId, usize)> = Vec::with_capacity(flat_kids.len());

        for &cid in &flat_kids {
            let mut item_style = TaffyStyle::default();
            let mut no_shrink = false;

            match &self.dom.nodes[cid].kind {
                NodeKind::Element { .. } => {
                    let cs = self.styles.compute_style(self.dom, cid, Some(st));
                    if cs.display == Display::None
                        || cs.visibility_hidden
                        || cs.opacity < 3
                        || matches!(cs.position, Position::Fixed | Position::Absolute)
                    {
                        continue;
                    }
                    no_shrink = cs.flex_shrink == 0.0
                        || (cs.nowrap && cs.min_width_px != Some(0) && !cs.overflow_hidden)
                        || self.has_non_shrinking_descendant(cid, st, 0);

                    item_style.margin = Rect {
                        left: if cs.margin_auto_x || cs.margin_auto_l {
                            LengthPercentageAuto::Auto
                        } else {
                            LengthPercentageAuto::Length(cs.mar_l as f32)
                        },
                        right: if cs.margin_auto_x || cs.margin_auto_r {
                            LengthPercentageAuto::Auto
                        } else {
                            LengthPercentageAuto::Length(cs.mar_r as f32)
                        },
                        top: LengthPercentageAuto::Length(cs.mar_t as f32),
                        bottom: LengthPercentageAuto::Length(cs.mar_b as f32),
                    };

                    item_style.size = Size {
                        width: if let Some(wpx) = cs.width_px {
                            Dimension::Length(wpx as f32)
                        } else if let Some(pct) = cs.width_pct {
                            Dimension::Percent(pct / 100.0)
                        } else {
                            Dimension::Auto
                        },
                        height: cs.height_px.map(|h| Dimension::Length(h as f32)).unwrap_or(Dimension::Auto),
                    };

                    item_style.min_size = Size {
                        width: if let Some(mw) = cs.min_width_px {
                            Dimension::Length(mw as f32)
                        } else if is_grid {
                            Dimension::Length(0.0)
                        } else {
                            Dimension::Auto
                        },
                        height: cs.min_height_px.map(|mh| Dimension::Length(mh as f32)).unwrap_or(Dimension::Auto),
                    };

                    item_style.max_size = Size {
                        width: cs.max_width_px.map(|mw| Dimension::Length(mw as f32)).unwrap_or(Dimension::Auto),
                        height: Dimension::Auto,
                    };
                    item_style.aspect_ratio = cs.aspect_ratio;

                    item_style.flex_grow = cs.flex_grow;
                    item_style.flex_shrink = if no_shrink { 0.0 } else { cs.flex_shrink };
                    if cs.flex_grow > 0.0 && cs.width_px.is_none() && cs.width_pct.is_none() {
                        item_style.flex_basis = Dimension::Length(0.0);
                    }

                    if is_grid {
                        let span_cols = if cs.col_span == 99 {
                            cols
                        } else {
                            cs.col_span.clamp(1, cols)
                        };
                        if span_cols > 1 {
                            item_style.grid_column = Line {
                                start: taffy_span(span_cols as u16),
                                end: GridPlacement::Auto,
                            };
                        }
                    }
                }
                NodeKind::Text(t) => {
                    if t.trim().is_empty() {
                        continue;
                    }
                    if is_grid {
                        item_style.min_size.width = Dimension::Length(0.0);
                    }
                }
                NodeKind::Document => continue,
            }

            if let Ok(leaf_id) = tree.new_leaf_with_context(item_style, TaffyChildCtx { cid, no_shrink }) {
                child_entries.push((leaf_id, cid));
            }
        }

        if child_entries.is_empty() {
            return;
        }

        let mut root_style = TaffyStyle {
            display: if is_grid { TaffyDisplay::Grid } else { TaffyDisplay::Flex },
            size: Size {
                width: Dimension::Length(avail_w.max(1) as f32),
                height: Dimension::Auto,
            },
            min_size: Size {
                width: Dimension::Auto,
                height: st
                    .height_px
                    .map(|hpx| Dimension::Length((hpx - st.pad_t - st.pad_b).max(0) as f32))
                    .unwrap_or(Dimension::Auto),
            },
            flex_direction: match st.flex_dir {
                FlexDir::Row => FlexDirection::Row,
                FlexDir::Column => FlexDirection::Column,
            },
            flex_wrap: if st.flex_wrap { FlexWrap::Wrap } else { FlexWrap::NoWrap },
            justify_content: Some(match st.justify {
                Justify::Start => JustifyContent::FlexStart,
                Justify::Center => JustifyContent::Center,
                Justify::End => JustifyContent::FlexEnd,
                Justify::SpaceBetween => JustifyContent::SpaceBetween,
                Justify::SpaceAround => JustifyContent::SpaceAround,
            }),
            align_items: Some(match st.align_items {
                AlignItems::Stretch => TaffyAlignItems::Stretch,
                AlignItems::Start => TaffyAlignItems::FlexStart,
                AlignItems::Center => TaffyAlignItems::Center,
                AlignItems::End => TaffyAlignItems::FlexEnd,
            }),
            gap: Size {
                width: LengthPercentage::Length(st.gap_x.max(0) as f32),
                height: LengthPercentage::Length(st.gap_y.max(0) as f32),
            },
            ..TaffyStyle::default()
        };

        if is_grid {
            if st.grid_col_tracks.len() == cols {
                let mut tracks: Vec<TrackSizingFunction> = Vec::with_capacity(cols);
                for &(fx, fr_val) in &st.grid_col_tracks {
                    if fx > 0 {
                        tracks.push(taffy_len(fx.min(avail_w / 2).max(40) as f32));
                    } else {
                        tracks.push(taffy_flex(fr_val.max(0.1)));
                    }
                }
                root_style.grid_template_columns = tracks;
            } else {
                root_style.grid_template_columns = evenly_sized_tracks(cols as u16);
            }
        }

        let child_node_ids: Vec<NodeId> = child_entries.iter().map(|(nid, _)| *nid).collect();
        let Ok(root_node) = tree.new_with_children(root_style, &child_node_ids) else {
            return;
        };

        let container_space = Size {
            width: AvailableSpace::Definite(avail_w.max(1) as f32),
            height: AvailableSpace::MaxContent,
        };

        let _ = tree.compute_layout_with_measure(
            root_node,
            container_space,
            |known_dims, avail_space, _node_id, node_ctx, _style| {
                let Some(item_ctx) = node_ctx else {
                    return Size::ZERO;
                };
                let cid = item_ctx.cid;
                let no_shrink = item_ctx.no_shrink;

                let target_w = if let Some(kw) = known_dims.width {
                    round_i32(kw).max(1)
                } else {
                    match avail_space.width {
                        AvailableSpace::MinContent if !no_shrink => {
                            let full_w = self.measure_intrinsic_width(cid, st, avail_w.max(1));
                            full_w.clamp(1, 48)
                        }
                        AvailableSpace::Definite(dw) => {
                            let max_av = round_i32(dw).max(1);
                            self.measure_intrinsic_width(cid, st, max_av).clamp(1, max_av)
                        }
                        _ => self.measure_intrinsic_width(cid, st, avail_w.max(1)).clamp(1, avail_w.max(1)),
                    }
                };

                let target_h = if let Some(kh) = known_dims.height {
                    kh
                } else {
                    self.measure_subtree_height(cid, st, target_w) as f32
                };

                Size {
                    width: target_w as f32,
                    height: target_h,
                }
            },
        );

        let start_y = *y;
        let mut max_bottom = start_y;
        let mut prev_x_end: Option<i32> = None;

        for (leaf_id, cid) in child_entries {
            let Ok(lay) = tree.layout(leaf_id) else {
                continue;
            };
            let placed_x = x + round_i32(lay.location.x);
            let placed_y = start_y + round_i32(lay.location.y);
            let placed_w = round_i32(lay.size.width).max(1);
            let placed_h = round_i32(lay.size.height).max(0);

            if st.divide_x
                && let Some(px_end) = prev_x_end
                && placed_x >= px_end
            {
                let div_x = (px_end + placed_x) / 2;
                self.paint.push(PaintOp::BorderSide {
                    x: div_x,
                    y: placed_y + 2,
                    w: 1,
                    h: placed_h.clamp(16, 40),
                    color: st.border_color.unwrap_or(Rgba::rgb(0xE7E5E4)),
                });
            }

            let mut cy = placed_y;
            self.layout_node_with_box(
                cid,
                st,
                placed_x,
                &mut cy,
                placed_w,
                inherited_href,
                Some((placed_x, placed_w, Some(placed_h))),
            );
            max_bottom = max_bottom.max(cy).max(placed_y + placed_h);
            prev_x_end = Some(placed_x + placed_w);
        }

        if let Ok(root_lay) = tree.layout(root_node) {
            max_bottom = max_bottom.max(start_y + round_i32(root_lay.size.height));
        }
        *y = max_bottom;
    }
}

fn shift_paint_ops_y(ops: &mut [PaintOp], dy: i32) {
    for op in ops {
        match op {
            PaintOp::FillRect { y, .. }
            | PaintOp::FillRoundedRect { y, .. }
            | PaintOp::FillLinearGradient { y, .. }
            | PaintOp::BoxShadow { y, .. }
            | PaintOp::StrokeRoundedBorder { y, .. }
            | PaintOp::BorderSide { y, .. }
            | PaintOp::DrawText { y, .. }
            | PaintOp::DrawImage { y, .. }
            | PaintOp::DrawLucideIcon { y, .. }
            | PaintOp::DrawInput { y, .. }
            | PaintOp::PushClip { y, .. }
            | PaintOp::DrawSvgShape { y, .. } => *y += dy,
            PaintOp::PopClip => {}
        }
    }
}

fn shift_paint_ops_x(ops: &mut [PaintOp], dx: i32) {
    for op in ops {
        match op {
            PaintOp::FillRect { x, .. }
            | PaintOp::FillRoundedRect { x, .. }
            | PaintOp::FillLinearGradient { x, .. }
            | PaintOp::BoxShadow { x, .. }
            | PaintOp::StrokeRoundedBorder { x, .. }
            | PaintOp::BorderSide { x, .. }
            | PaintOp::DrawText { x, .. }
            | PaintOp::DrawImage { x, .. }
            | PaintOp::DrawLucideIcon { x, .. }
            | PaintOp::DrawInput { x, .. }
            | PaintOp::PushClip { x, .. }
            | PaintOp::DrawSvgShape { x, .. } => *x += dx,
            PaintOp::PopClip => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn wrap_text_lines_two_widths(
    text: &str,
    first_w: i32,
    rest_w: i32,
    font_size: u16,
    bold: bool,
    monospace: bool,
    line_height_x10: u16,
    nowrap: bool,
) -> (Vec<String>, i32) {
    if nowrap || first_w >= rest_w {
        return wrap_text_lines(text, first_w.max(24), font_size, bold, monospace, line_height_x10, nowrap);
    }
    let clean = collapse_whitespace(text);
    if clean.is_empty() {
        return (Vec::new(), 0);
    }
    let lh = (((font_size as i32) * (line_height_x10.max(12) as i32)) / 10).max((font_size as i32) + 4);
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_limit = first_w.max(32);
    for word in clean.split_whitespace() {
        let cand = if cur.is_empty() {
            word.to_string()
        } else {
            let mut s = cur.clone();
            s.push(' ');
            s.push_str(word);
            s
        };
        if !cur.is_empty() && estimate_text_width(&cand, font_size, bold, monospace) > cur_limit {
            lines.push(cur);
            cur = word.to_string();
            cur_limit = rest_w.max(40);
        } else {
            cur = cand;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    let total_h = (lines.len() as i32) * lh;
    (lines, total_h)
}

fn collect_table_rows(dom: &DomTree, nid: usize, out: &mut Vec<usize>) {
    let Some(n) = dom.nodes.get(nid) else { return };
    for &cid in &n.children {
        match dom.nodes[cid].tag() {
            Some("tr") => out.push(cid),
            Some("thead" | "tbody" | "tfoot") => collect_table_rows(dom, cid, out),
            _ => {}
        }
    }
}

fn find_enclosing_form_action(dom: &DomTree, start_nid: usize, base_url: &str) -> Option<String> {
    let mut cur = dom.nodes.get(start_nid)?.parent;
    while let Some(pid) = cur {
        let n = dom.nodes.get(pid)?;
        if n.tag() == Some("form") {
            let raw = n.attr("action").unwrap_or("");
            if raw.is_empty() {
                return Some(base_url.to_string());
            }
            return resolve_url(base_url, raw).or_else(|| Some(raw.to_string()));
        }
        cur = n.parent;
    }
    None
}

fn svg_has_complex_descendant(dom: &DomTree, nid: usize, depth: u8) -> bool {
    if depth > 4 {
        return false;
    }
    let Some(node) = dom.nodes.get(nid) else { return false };
    for &scid in &node.children {
        if let Some(sn) = dom.nodes.get(scid)
            && let Some(t) = sn.tag()
        {
            if matches!(t, "path" | "g" | "polygon" | "polyline" | "ellipse" | "defs" | "use" | "symbol") {
                return true;
            }
            if svg_has_complex_descendant(dom, scid, depth + 1) {
                return true;
            }
        }
    }
    false
}

fn parse_simple_svg_color(s: &str) -> Option<Rgba> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix('#')
        && hex.len() == 6
    {
        return u32::from_str_radix(hex, 16).ok().map(Rgba::rgb);
    }
    match t.to_ascii_lowercase().as_str() {
        "red" => Some(Rgba::rgb(0xEF4444)),
        "blue" => Some(Rgba::rgb(0x0284C7)),
        "green" => Some(Rgba::rgb(0x16A34A)),
        "white" => Some(Rgba::WHITE),
        "black" => Some(Rgba::rgb(0x0F172A)),
        _ => None,
    }
}
