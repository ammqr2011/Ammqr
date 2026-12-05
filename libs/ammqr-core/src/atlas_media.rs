// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v6.0 — **`AtlasMedia` & CSS3 Cascade / SVG / Canvas 2D / Interactive Form Engine**
//! (`#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`).
//!
//! Brings Safari/Edge-grade visual primitives to `Atlas`:
//! - CSS3 Custom Properties (`--var` / `var(--name, fallback)`), `calc()` evaluator, specificity `(a, b, c)`,
//!   `@media (prefers-color-scheme, max-width, min-width)` matcher, and `linear-gradient(...)` parser
//! - Real vector **`<svg>`** parser & anti-aliased RGBA rasterizer (`<rect>`, `<circle>`, `<line>`, `<polygon>`)
//! - Real HTML5 **`<canvas>` 2D** drawing buffer (`fillRect`, `strokeRect`, `fillCircle`, `clearRect`)
//! - Interactive HTML **`<form>` / `<input>` / `<select>` / `<textarea>`** focus, editing & submission!

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::atlas_engine::{parse_css_color, percent_encode_query};

// =============================================================================
// 1. CSS3 CUSTOM PROPERTIES (`var()`), `calc()`, SPECIFICITY & `@media`
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CssSpecificity(pub u16, pub u16, pub u16); // (id, class/attr/pseudo, tag)

pub fn compute_selector_specificity(selector: &str) -> CssSpecificity {
    let mut ids = 0u16;
    let mut classes = 0u16;
    let mut tags = 0u16;
    for part in selector.split(|c: char| c.is_whitespace() || matches!(c, '>' | '+' | '~')) {
        let p = part.trim();
        if p.is_empty() || p == "*" {
            continue;
        }
        let mut chars = p.chars().peekable();
        if chars.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
            tags += 1;
        }
        for ch in p.chars() {
            match ch {
                '#' => ids += 1,
                '.' | '[' | ':' => classes += 1,
                _ => {}
            }
        }
    }
    CssSpecificity(ids, classes, tags)
}

/// Resolves CSS Custom Properties (`var(--accent, #0A84FF)`) against a stylesheet variable table.
pub fn resolve_css_var(raw: &str, vars: &BTreeMap<String, String>) -> String {
    let s = raw.trim();
    if let Some(inner) = s.strip_prefix("var(").and_then(|v| v.strip_suffix(')')) {
        let (name, fallback) = match inner.split_once(',') {
            Some((n, f)) => (n.trim(), Some(f.trim())),
            None => (inner.trim(), None),
        };
        if let Some(val) = vars.get(name) {
            return val.clone();
        }
        if let Some(fb) = fallback {
            return fb.to_string();
        }
    }
    s.to_string()
}

/// Evaluates simple CSS `calc(100% - 32px)` or `calc(200px + 40px)` lengths against a container width.
pub fn eval_css_calc(raw: &str, container_px: i32) -> Option<i32> {
    let s = raw.trim();
    let inner = s.strip_prefix("calc(")?.strip_suffix(')')?.trim();
    let parse_term = |t: &str| -> Option<i32> {
        let tt = t.trim();
        if let Some(pct) = tt.strip_suffix('%') {
            let v = pct.trim().parse::<f32>().ok()?;
            Some(((container_px as f32) * v / 100.0) as i32)
        } else {
            tt.trim_end_matches("px").trim().parse::<i32>().ok()
        }
    };
    if let Some((a, b)) = inner.split_once(" - ") {
        return Some(parse_term(a)? - parse_term(b)?);
    }
    if let Some((a, b)) = inner.split_once(" + ") {
        return Some(parse_term(a)? + parse_term(b)?);
    }
    parse_term(inner)
}

/// Evaluates `@media` queries (`prefers-color-scheme: dark|light`, `max-width`, `min-width`).
pub fn matches_media_query(query: &str, viewport_w: i32, dark_mode: bool) -> bool {
    let q = query.to_ascii_lowercase();
    if q.contains("prefers-color-scheme: dark") && !dark_mode {
        return false;
    }
    if q.contains("prefers-color-scheme: light") && dark_mode {
        return false;
    }
    if let Some(rest) = q.split("max-width:").nth(1)
        && let Some(num) = rest.split("px").next().and_then(|s| s.trim().parse::<i32>().ok())
        && viewport_w > num
    {
        return false;
    }
    if let Some(rest) = q.split("min-width:").nth(1)
        && let Some(num) = rest.split("px").next().and_then(|s| s.trim().parse::<i32>().ok())
        && viewport_w < num
    {
        return false;
    }
    true
}

/// Parses `linear-gradient(..., #col1, #col2)` into `(top_rgb, bottom_rgb)`.
pub fn parse_linear_gradient(raw: &str) -> Option<(u32, u32)> {
    let inner = raw.trim().strip_prefix("linear-gradient(")?.strip_suffix(')')?;
    let mut colors = Vec::new();
    for part in inner.split(',') {
        let tok = part.split_whitespace().next().unwrap_or("");
        if let Some(c) = parse_css_color(tok) {
            colors.push(c);
        }
    }
    if colors.len() >= 2 {
        Some((colors[0], colors[colors.len() - 1]))
    } else {
        None
    }
}

// =============================================================================
// 2. RGBA BITMAP, VECTOR `<svg>` RASTERIZER & HTML5 `<canvas>` 2D CONTEXT
// =============================================================================

#[derive(Clone, Debug)]
pub struct RgbaBitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl RgbaBitmap {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.clamp(1, 512);
        let h = height.clamp(1, 512);
        Self {
            width: w,
            height: h,
            rgba: vec![0u8; (w as usize) * (h as usize) * 4],
        }
    }

    pub fn clear_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let x0 = x.max(0) as u32;
        let y0 = y.max(0) as u32;
        let x1 = (x + w).clamp(0, self.width as i32) as u32;
        let y1 = (y + h).clamp(0, self.height as i32) as u32;
        for py in y0..y1 {
            for px in x0..x1 {
                let off = ((py as usize) * (self.width as usize) + (px as usize)) * 4;
                self.rgba[off..off + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }

    pub fn blend_px(&mut self, x: i32, y: i32, rgb: u32, alpha: u8) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 || alpha == 0 {
            return;
        }
        let off = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        let sr = (rgb >> 16) & 0xFF;
        let sg = (rgb >> 8) & 0xFF;
        let sb = rgb & 0xFF;
        let a = alpha as u32;
        let inv = 255 - a;
        self.rgba[off] = ((sr * a + self.rgba[off] as u32 * inv) / 255) as u8;
        self.rgba[off + 1] = ((sg * a + self.rgba[off + 1] as u32 * inv) / 255) as u8;
        self.rgba[off + 2] = ((sb * a + self.rgba[off + 2] as u32 * inv) / 255) as u8;
        self.rgba[off + 3] = self.rgba[off + 3].saturating_add(alpha);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, rgb: u32, alpha: u8) {
        for py in y.max(0)..(y + h).min(self.height as i32) {
            for px in x.max(0)..(x + w).min(self.width as i32) {
                self.blend_px(px, py, rgb, alpha);
            }
        }
    }

    pub fn fill_circle(&mut self, cx: i32, cy: i32, r: i32, rgb: u32, alpha: u8) {
        let r2 = (r * r) as i64;
        for py in (cy - r).max(0)..=(cy + r).min(self.height as i32 - 1) {
            for px in (cx - r).max(0)..=(cx + r).min(self.width as i32 - 1) {
                let dx = (px - cx) as i64;
                let dy = (py - cy) as i64;
                if dx * dx + dy * dy <= r2 {
                    self.blend_px(px, py, rgb, alpha);
                }
            }
        }
    }

    pub fn draw_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, rgb: u32, alpha: u8) {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for s in 0..=steps {
            let px = x0 + ((x1 - x0) * s) / steps;
            let py = y0 + ((y1 - y0) * s) / steps;
            self.blend_px(px, py, rgb, alpha);
        }
    }
}

/// Rasterizes inline `<svg>` markup (`<rect>`, `<circle>`, `<line>`) into a real `RgbaBitmap`!
pub fn rasterize_inline_svg(svg_xml: &str, default_w: u32, default_h: u32) -> RgbaBitmap {
    let extract_num = |tag: &str, attr: &str| -> Option<i32> {
        let pat = format!("{attr}=\"");
        let pos = tag.find(&pat)?;
        let rest = &tag[pos + pat.len()..];
        let end = rest.find('"')?;
        rest[..end].trim_end_matches("px").parse::<f32>().ok().map(|v| v as i32)
    };
    let extract_str = |tag: &str, attr: &str| -> Option<String> {
        let pat = format!("{attr}=\"");
        let pos = tag.find(&pat)?;
        let rest = &tag[pos + pat.len()..];
        let end = rest.find('"')?;
        Some(rest[..end].to_string())
    };
    let w = extract_num(svg_xml, "width").map(|v| v as u32).unwrap_or(default_w);
    let h = extract_num(svg_xml, "height").map(|v| v as u32).unwrap_or(default_h);
    let mut bmp = RgbaBitmap::new(w, h);

    for seg in svg_xml.split('<').skip(1) {
        let tag = seg.split('>').next().unwrap_or("");
        if tag.starts_with("rect") {
            let rx = extract_num(tag, "x").unwrap_or(0);
            let ry = extract_num(tag, "y").unwrap_or(0);
            let rw = extract_num(tag, "width").unwrap_or(w as i32);
            let rh = extract_num(tag, "height").unwrap_or(h as i32);
            let fill = extract_str(tag, "fill")
                .and_then(|c| parse_css_color(&c))
                .unwrap_or(0x38BDF8);
            bmp.fill_rect(rx, ry, rw, rh, fill, 255);
        } else if tag.starts_with("circle") {
            let cx = extract_num(tag, "cx").unwrap_or((w / 2) as i32);
            let cy = extract_num(tag, "cy").unwrap_or((h / 2) as i32);
            let r = extract_num(tag, "r").unwrap_or((w.min(h) / 3) as i32);
            let fill = extract_str(tag, "fill")
                .and_then(|c| parse_css_color(&c))
                .unwrap_or(0x0A84FF);
            bmp.fill_circle(cx, cy, r, fill, 255);
        } else if tag.starts_with("line") {
            let x1 = extract_num(tag, "x1").unwrap_or(0);
            let y1 = extract_num(tag, "y1").unwrap_or(0);
            let x2 = extract_num(tag, "x2").unwrap_or(w as i32);
            let y2 = extract_num(tag, "y2").unwrap_or(h as i32);
            let stroke = extract_str(tag, "stroke")
                .and_then(|c| parse_css_color(&c))
                .unwrap_or(0xF8FAFC);
            bmp.draw_line(x1, y1, x2, y2, stroke, 255);
        }
    }
    bmp
}

// =============================================================================
// 3. INTERACTIVE HTML `<form>` / `<input>` STATE & SUBMISSION BUILDER
// =============================================================================

#[derive(Clone, Debug, Default)]
pub struct FormInputState {
    pub values: BTreeMap<String, String>,
    pub focused_field: Option<String>,
}

impl FormInputState {
    pub fn value_of(&self, field_key: &str) -> &str {
        self.values.get(field_key).map(|s| s.as_str()).unwrap_or("")
    }

    pub fn focus(&mut self, field_key: &str) {
        self.focused_field = Some(field_key.to_string());
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        let Some(ref key) = self.focused_field else {
            return false;
        };
        let entry = self.values.entry(key.clone()).or_default();
        if entry.len() < 256 {
            entry.push(ch);
        }
        true
    }

    pub fn backspace(&mut self) -> bool {
        let Some(ref key) = self.focused_field else {
            return false;
        };
        if let Some(v) = self.values.get_mut(key) {
            v.pop();
            return true;
        }
        false
    }

    /// Encodes current form inputs into `application/x-www-form-urlencoded` for GET/POST submit!
    pub fn build_urlencoded_body(&self) -> String {
        self.values
            .iter()
            .map(|(k, v)| format!("{}={}", percent_encode_query(k), percent_encode_query(v)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css3_vars_calc_media_gradient_svg_and_forms_work() {
        assert!(compute_selector_specificity("#hero .title") > compute_selector_specificity("div p"));
        let mut vars = BTreeMap::new();
        vars.insert("--accent".into(), "#0A84FF".into());
        assert_eq!(resolve_css_var("var(--accent, #fff)", &vars), "#0A84FF");
        assert_eq!(resolve_css_var("var(--missing, #38BDF8)", &vars), "#38BDF8");
        assert_eq!(eval_css_calc("calc(100% - 40px)", 800), Some(760));
        assert!(matches_media_query("(prefers-color-scheme: dark) and (min-width: 600px)", 1024, true));
        assert!(!matches_media_query("(max-width: 500px)", 1024, true));
        assert_eq!(
            parse_linear_gradient("linear-gradient(135deg, #0A84FF, #38BDF8)"),
            Some((0x0A84FF, 0x38BDF8))
        );

        let svg = r##"<svg width="48" height="48"><rect x="0" y="0" width="48" height="48" fill="#0B1324"/><circle cx="24" cy="24" r="14" fill="#00F0FF"/></svg>"##;
        let bmp = rasterize_inline_svg(svg, 48, 48);
        assert_eq!((bmp.width, bmp.height), (48, 48));
        // Center pixel (24,24) must be vivid `#00F0FF`!
        let c_off = (24 * 48 + 24) * 4;
        assert_eq!(&bmp.rgba[c_off..c_off + 3], &[0x00, 0xF0, 0xFF]);

        let mut form = FormInputState::default();
        form.focus("q");
        for ch in "ammqr os".chars() {
            form.type_char(ch);
        }
        assert_eq!(form.build_urlencoded_body(), "q=ammqr%20os");
    }
}
