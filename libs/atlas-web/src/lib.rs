// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(target_os = "none", no_std)]

//! **Atlas Web (`atlas-web` v3.0)** — Ladybird-modeled modular clean-room web engine
//! written in 100% safe `#![no_std]` Rust (`0 unsafe`), powering both Ammqr OS bare-metal
//! (`x86_64` / `AArch64`) and `ammqr.org/try` WebAssembly.
//!
//! Architecture mirrored from `LadybirdBrowser/ladybird`:
//! - `dom`    -> `LibWeb/HTML` + `LibWeb/DOM` (HTML5 tokenizer, entity decoder, DOM tree)
//! - `css`    -> `LibWeb/CSS`  (CSS3 cascade, specificity, `@media`, `:root`/`var()`, Tailwind JIT + `tailwind.config`)
//! - `layout` -> `LibWeb/Layout` (BFC, IFC line boxes, Flexbox, CSS Grid, `relative`/`absolute` positioning)
//! - `paint`  -> `LibWeb/Painting` + `LibGfx` (z-ordered display list, directional borders, gradients, images, Lucide SVG)
//! - `search` -> Live Google/Web search result JSON parser & clean native SERP renderer.

extern crate alloc;

pub mod css;
pub mod dom;
pub mod layout;
pub mod paint;
pub mod raster;
pub mod search;

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use css::{BoxSizing, ComputedStyle, CssLength, CssRule, Display, LengthContext, Rgba, StyleContext, TextAlign};
pub use dom::{DevToolsDomRow, DomNode, DomTree, NodeKind, decode_html_entities, parse_html5};
pub use layout::{HitKind, HitTarget, InspectBox, LayoutResult};
pub use paint::{PaintList, PaintOp, RenderDiagnostic};
pub use raster::{decode_data_uri_rgba, decode_image_rgba, rasterize_aa_rounded_box, rasterize_svg_rgba};
pub use search::{SearchResultItem, build_search_page_html, build_search_page_html_localized, parse_search_json};

/// Rendered document snapshot produced by `AtlasWebDocument::render()`.
#[derive(Clone, Debug)]
pub struct WebRenderOutput {
    pub title: String,
    pub favicon_url: Option<String>,
    pub page_bg: Rgba,
    pub content_height: i32,
    pub paint_ops: Vec<PaintOp>,
    pub hit_targets: Vec<HitTarget>,
    pub inspect_boxes: Vec<InspectBox>,
    pub anchor_offsets: BTreeMap<String, i32>,
    pub inline_svgs: Vec<(String, String)>,
    pub rasterized_images: BTreeMap<String, (u32, u32, Vec<u8>)>,
    pub diagnostics: Vec<RenderDiagnostic>,
    pub external_stylesheets: Vec<String>,
    pub external_images: Vec<String>,
    pub external_scripts: Vec<String>,
    pub trackers_blocked: u32,
}

/// High-level entry point: parses HTML5, extracts `<style>` + `tailwind.config` + external
/// CSS rules, runs full CSS3 cascade + BFC/IFC/Flex/Grid layout, and emits a `PaintList`.
pub fn render_html_document(
    html: &str,
    extra_css: &[String],
    image_dims: &BTreeMap<String, (u32, u32)>,
    base_url: &str,
    viewport_w: i32,
) -> (DomTree, WebRenderOutput) {
    render_html_document_with_viewport(html, extra_css, image_dims, base_url, viewport_w, 620)
}

/// High-level entry point with explicit viewport width AND height.
pub fn render_html_document_with_viewport(
    html: &str,
    extra_css: &[String],
    image_dims: &BTreeMap<String, (u32, u32)>,
    base_url: &str,
    viewport_w: i32,
    viewport_h: i32,
) -> (DomTree, WebRenderOutput) {
    let dom = parse_html5(html);
    let out = render_dom_tree_with_dims_and_viewport(&dom, extra_css, image_dims, base_url, viewport_w, viewport_h);
    (dom, out)
}

/// Re-renders an already-parsed (and potentially JS/DOM-mutated) `DomTree` using default viewport height (`620px`).
pub fn render_dom_tree(
    dom: &DomTree,
    extra_css: &[String],
    image_dims: &BTreeMap<String, (u32, u32)>,
    base_url: &str,
    viewport_w: i32,
) -> WebRenderOutput {
    render_dom_tree_with_dims_and_viewport(dom, extra_css, image_dims, base_url, viewport_w, 620)
}

/// Re-renders an already-parsed `DomTree` with explicit viewport width & height (`vw`, `vh`, `dvh`, `@media`).
pub fn render_dom_tree_with_viewport(
    dom: &DomTree,
    viewport_w: i32,
    viewport_h: i32,
    base_url: &str,
    stylesheets: &[String],
) -> WebRenderOutput {
    render_dom_tree_with_dims_and_viewport(dom, stylesheets, &BTreeMap::new(), base_url, viewport_w, viewport_h)
}

/// Full-featured DOM renderer accepting explicit viewport width/height, external stylesheets, and decoded `image_dims`.
pub fn render_dom_tree_with_dims_and_viewport(
    dom: &DomTree,
    extra_css: &[String],
    image_dims: &BTreeMap<String, (u32, u32)>,
    base_url: &str,
    viewport_w: i32,
    viewport_h: i32,
) -> WebRenderOutput {
    let vw = viewport_w.max(320);
    let vh = viewport_h.max(200);
    let effective_base = dom.effective_base_url(base_url);

    // 1. Collect inline `<style>` + external stylesheets + `tailwind.config` theme tokens
    let mut style_ctx = StyleContext::with_viewport(vw, vh);
    for raw_js in dom.collect_tag_raw_text("script") {
        style_ctx.parse_tailwind_config(&raw_js);
    }
    let inline_styles = dom.collect_tag_raw_text("style");
    let mut all_raw_refs: Vec<&str> = Vec::with_capacity(inline_styles.len() + extra_css.len());
    for raw_css in &inline_styles {
        all_raw_refs.push(raw_css.as_str());
    }
    for ext in extra_css {
        all_raw_refs.push(ext.as_str());
    }
    style_ctx.detect_prefers_dark(dom, &all_raw_refs);

    for raw_css in &inline_styles {
        style_ctx.add_stylesheet(raw_css);
    }
    for ext in extra_css {
        style_ctx.add_stylesheet(ext);
    }

    // 2. Discover external stylesheets (`<link rel="stylesheet">`, `<link rel="preload" as="style">`, `@import url(...)`),
    //    images (`<img>`, `<picture><source media>`, `srcset`), and same-origin scripts
    let mut external_stylesheets = Vec::new();
    let mut external_images = Vec::new();
    let mut external_scripts = Vec::new();
    let mut trackers_blocked = 0u32;

    let allow_img_url = |u: &str| -> bool {
        if u.starts_with("data:") {
            !cfg!(feature = "native-raster") && u.starts_with("data:image/")
        } else {
            true
        }
    };

    // Queue CSS `@import url(...)` sub-stylesheets discovered during stylesheet parsing
    for imp in &style_ctx.imported_urls {
        if let Some(resolved) = resolve_url(&effective_base, imp)
            && !resolved.contains("fonts.googleapis.com")
        {
            if is_known_tracker(&resolved) {
                trackers_blocked += 1;
            } else if !external_stylesheets.contains(&resolved) {
                external_stylesheets.push(resolved);
            }
        }
    }

    for node in &dom.nodes {
        if dom.has_ancestor_tag(node.id, &["noscript", "template"]) {
            continue;
        }
        let Some(tag) = node.tag() else { continue };
        match tag {
            "link" => {
                if node.attr("disabled").is_some() {
                    continue;
                }
                if let Some(media) = node.attr("media") {
                    let ml = media.trim();
                    if !ml.is_empty() && !css::eval_media_query(ml, vw, vh, style_ctx.prefers_dark) {
                        continue;
                    }
                }
                let is_css = node.attr("rel").is_some_and(|r| {
                    let rl = r.to_ascii_lowercase();
                    let has_stylesheet = rl.split_whitespace().any(|tok| tok == "stylesheet");
                    let is_preload_style = rl.split_whitespace().any(|tok| tok == "preload")
                        && node
                            .attr("as")
                            .is_some_and(|a| a.trim().eq_ignore_ascii_case("style"));
                    has_stylesheet || is_preload_style
                });
                if is_css
                    && let Some(href) = node.attr("href")
                    && let Some(resolved) = resolve_url(&effective_base, href)
                    && !resolved.contains("fonts.googleapis.com")
                {
                    if is_known_tracker(&resolved) {
                        trackers_blocked += 1;
                    } else if !external_stylesheets.contains(&resolved) {
                        external_stylesheets.push(resolved);
                    }
                }
            }
            "img" | "picture" => {
                // Skip fallback `<img>` inside `<picture>` so we don't redundantly fetch both WebP and PNG!
                if tag == "img" && dom.has_ancestor_tag(node.id, &["picture"]) {
                    continue;
                }
                if let Some(resolved) = layout::resolve_image_src_for_viewport(
                    dom,
                    node.id,
                    &effective_base,
                    vw,
                    vh,
                    style_ctx.prefers_dark,
                ) && allow_img_url(&resolved)
                {
                    if is_known_tracker(&resolved) {
                        trackers_blocked += 1;
                    } else if !external_images.contains(&resolved) {
                        external_images.push(resolved);
                    }
                }
            }
            "script" => {
                if let Some(src) = node.attr("src")
                    && let Some(resolved) = resolve_url(&effective_base, src)
                {
                    if is_known_tracker(&resolved) {
                        trackers_blocked += 1;
                    } else if !resolved.contains("tailwindcss.com")
                        && !resolved.contains("lucide")
                        && !external_scripts.contains(&resolved)
                    {
                        external_scripts.push(resolved);
                    }
                }
            }
            _ => {}
        }
    }

    // 3. Layout + Display List generation (html5ever + cssparser + Taffy Flex/Grid + resvg/tiny-skia)
    let mut layout_res = layout::layout_and_paint_with_viewport(dom, &style_ctx, image_dims, &effective_base, vw, vh);

    // Discover & resolve `<link rel="icon">` (or fallback `<origin>/favicon.ico`)
    let favicon_url = if let Some(raw_fav) = dom.discover_favicon_href() {
        if raw_fav.starts_with("data:image/") {
            if !layout_res.rasterized_images.contains_key(&raw_fav)
                && let Some(dec) = raster::decode_data_uri_rgba(&raw_fav, 64)
            {
                layout_res.rasterized_images.insert(raw_fav.clone(), dec);
            }
            Some(raw_fav)
        } else {
            resolve_url(&effective_base, &raw_fav)
        }
    } else if effective_base.starts_with("https://") || effective_base.starts_with("http://") {
        resolve_url(&effective_base, "/favicon.ico")
    } else {
        None
    };
    if let Some(ref fav) = favicon_url
        && allow_img_url(fav)
        && !is_known_tracker(fav)
        && !external_images.contains(fav)
    {
        external_images.push(fav.clone());
    }

    // Also queue any `background-image: url(...)` (and `data:image/*` when `native-raster` is disabled) discovered during layout!
    for op in &layout_res.paint_ops {
        if let PaintOp::DrawImage { resolved_url, .. } = op
            && !resolved_url.is_empty()
            && !resolved_url.starts_with("svg://")
            && allow_img_url(resolved_url)
            && !is_known_tracker(resolved_url)
            && !external_images.contains(resolved_url)
        {
            external_images.push(resolved_url.clone());
        }
    }

    WebRenderOutput {
        title: dom.title(),
        favicon_url,
        page_bg: layout_res.page_bg,
        content_height: layout_res.content_height,
        paint_ops: layout_res.paint_ops,
        hit_targets: layout_res.hit_targets,
        inspect_boxes: layout_res.inspect_boxes,
        anchor_offsets: layout_res.anchor_offsets,
        inline_svgs: layout_res.inline_svgs,
        rasterized_images: layout_res.rasterized_images,
        diagnostics: layout_res.diagnostics,
        external_stylesheets,
        external_images,
        external_scripts,
        trackers_blocked,
    }
}

/// Resolves relative URLs (`assets/logo.png`, `/img/a.jpg`, `//cdn...`) against `base_url`,
/// decoding any HTML character references (`&#x3D;` -> `=`, `&amp;` -> `&`) when present.
pub fn resolve_url(base_url: &str, raw: &str) -> Option<String> {
    let decoded_owned: String;
    let s = if raw.contains("&#") || raw.contains("&amp;") {
        decoded_owned = decode_html_entities(raw);
        decoded_owned.trim()
    } else {
        raw.trim()
    };
    if s.is_empty()
        || s.starts_with('#')
        || s.starts_with("javascript:")
        || s.starts_with("mailto:")
        || s.starts_with("tel:")
        || s.starts_with("data:")
    {
        return None;
    }
    if s.starts_with("https://") || s.starts_with("http://") || s.starts_with("atlas://") {
        return Some(s.to_string());
    }
    if let Some(rest) = s.strip_prefix("//") {
        return Some(alloc::format!("https://{rest}"));
    }
    let base_clean = base_url
        .split('#')
        .next()
        .unwrap_or(base_url)
        .split('?')
        .next()
        .unwrap_or(base_url);
    let (scheme, after) = base_clean.split_once("://")?;
    let origin_end = after.find('/').unwrap_or(after.len());
    let origin = &after[..origin_end];
    if s.starts_with('/') {
        return Some(alloc::format!("{scheme}://{origin}{s}"));
    }
    let path_part = &after[origin_end..];
    let dir = match path_part.rfind('/') {
        Some(pos) => &path_part[..=pos],
        None => "/",
    };
    let (rel_path, rel_tail) = match s.find(['?', '#']) {
        Some(idx) => (&s[..idx], &s[idx..]),
        None => (s, ""),
    };
    let mut segs: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for part in rel_path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                segs.pop();
            }
            other => segs.push(other),
        }
    }
    let joined = segs.join("/");
    Some(alloc::format!("{scheme}://{origin}/{joined}{rel_tail}"))
}

fn is_known_tracker(url: &str) -> bool {
    let low = url.to_ascii_lowercase();
    const TRACKERS: &[&str] = &[
        "google-analytics.com",
        "googletagmanager.com",
        "doubleclick.net",
        "connect.facebook.net",
        "pixel.facebook.com",
        "hotjar.com",
        "clarity.ms",
        "adservice.google.com",
        "googlesyndication.com",
    ];
    TRACKERS.iter().any(|t| low.contains(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladybird_libweb_css3_tailwind_flex_grid_and_hidden_culling() {
        let html = r##"<!doctype html><html><head><title>MBAAI Layout Proof</title>
        <style>
          body { background-color: #FFFFFF; color: #1C1713; }
          .btn-primary { background: #C2410C; color: #FFFFFF; padding: 10px 18px; border-radius: 10px; }
        </style>
        <script>
          tailwind.config = {
            theme: { extend: { colors: { mbaai: { dark: '#1C1713', brand: '#C2410C', surface: '#FBF8F4' } } } }
          };
        </script></head><body>
          <header class="bg-white border-b border-stone-200">
            <div class="max-w-7xl mx-auto px-6 h-16 flex items-center justify-between gap-6">
              <a href="/" class="font-bold text-mbaai-dark">MBAAI</a>
              <nav class="hidden md:flex items-center gap-6">
                <a href="#kapsam">Kapsam</a>
                <a href="#katalog">Atölyeler</a>
                <a href="#sss">SSS</a>
              </nav>
              <a href="#iletisim" class="btn-primary">Teklif Al</a>
            </div>
          </header>
          <section class="bg-mbaai-surface py-12">
            <div class="max-w-7xl mx-auto px-6 grid lg:grid-cols-12 gap-8">
              <div class="lg:col-span-7"><h1 class="text-4xl font-bold text-mbaai-dark">STEM Atölyeleri</h1></div>
              <div class="lg:col-span-5"><img src="assets/img/hero.jpg" class="w-full aspect-[4/3] rounded-2xl object-cover" alt="Hero"></div>
            </div>
          </section>
          <div class="fixed inset-0 hidden"><span>HIDDEN MODAL MUST NOT APPEAR</span></div>
        </body></html>"##;

        let (_, out) = render_html_document(html, &[], &BTreeMap::new(), "https://mbaai.com.tr/", 1080);
        assert_eq!(out.title, "MBAAI Layout Proof");
        assert_eq!(out.page_bg, Rgba::WHITE, "Light website must keep pure white canvas!");
        // Hidden modal must produce ZERO text paint ops!
        assert!(
            !out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("HIDDEN MODAL"))),
            "Hidden fixed modal must be strictly culled!"
        );
        // Header links (`Kapsam`, `Atölyeler`, `SSS`) must be laid out HORIZONTALLY on the same row!
        let find_text = |needle: &str| {
            out.paint_ops.iter().find_map(|op| match op {
                PaintOp::DrawText { x, y, text, .. } if text.contains(needle) => Some((*x, *y)),
                _ => None,
            })
        };
        let (x1, y1) = find_text("Kapsam").expect("Kapsam nav link missing");
        let (x2, y2) = find_text("Atölyeler").expect("Atölyeler nav link missing");
        let (x3, y3) = find_text("SSS").expect("SSS nav link missing");
        assert!(x2 > x1 && x3 > x2, "Nav links must flow horizontally: ({x1},{y1}) -> ({x2},{y2}) -> ({x3},{y3})");
        assert!((y1 - y2).abs() <= 4 && (y2 - y3).abs() <= 4, "Nav links must sit on same horizontal row!");

        // Hero 12-col grid: H1 on left (col-span-7), Hero image on right (col-span-5)!
        let (hx, hy) = find_text("STEM").expect("Hero H1 missing");
        let (ix, iy) = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawImage { x, y, resolved_url, .. } if resolved_url.contains("hero.jpg") => Some((*x, *y)),
            _ => None,
        }).expect("Hero image missing");
        assert!(ix > hx + 200, "Hero image must sit in right column beside headline (hx={hx}, ix={ix})!");
        assert!((iy - hy).abs() <= 40, "Hero image and headline must share top grid row (hy={hy}, iy={iy})!");

        // Search JSON + SERP HTML roundtrip
        let sample_json = r#"{"ok":true,"query":"mbaai robotik","engine":"DuckDuckGo","results":[{"title":"MBAAI | STEM","url":"https://mbaai.com.tr/","domain":"mbaai.com.tr","snippet":"Okulunuzda STEM ve robotik atölyeleri."}]}"#;
        let (q, eng, items) = parse_search_json(sample_json);
        assert_eq!(q, "mbaai robotik");
        assert_eq!(eng, "DuckDuckGo");
        assert_eq!(items.len(), 1);
        let serp = build_search_page_html(&q, &eng, &items, false);
        let (_, serp_out) = render_html_document(&serp, &[], &BTreeMap::new(), "atlas://search?q=mbaai", 1000);
        assert!(serp_out.hit_targets.iter().any(|h| h.href.as_deref() == Some("https://mbaai.com.tr/")));
    }

    #[test]
    fn v10_inline_js_dom_table_svg_clip_and_form_hit_targets() {
        let html = r##"<!doctype html><html><body>
          <div style="overflow: hidden; width: 320px;">
            <p id="status">Initial</p>
            <button id="go" onclick="document.getElementById('status').textContent = 'Clicked v10'; document.getElementById('status').classList.add('active');">Go</button>
          </div>
          <form action="https://ammqr.org/search">
            <input id="q" name="q" placeholder="Search" />
            <button type="submit">Submit</button>
          </form>
          <table>
            <tr><th>Arch</th><th>Status</th></tr>
            <tr><td>x86_64</td><td>PASS</td></tr>
          </table>
          <svg width="40" height="40"><rect x="2" y="2" width="16" height="16" fill="#0A84FF"/><circle cx="28" cy="20" r="8" fill="#10B981"/></svg>
        </body></html>"##;

        let (mut dom, out) = render_html_document(html, &[], &BTreeMap::new(), "https://ammqr.org/", 960);
        // 1. PushClip / PopClip emitted for overflow: hidden
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::PushClip { .. })));
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::PopClip)));
        // 2. Inline <svg> emitted real DrawSvgShape primitives
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawSvgShape { kind: 0, .. })));
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawSvgShape { kind: 1, .. })));
        // 3. Table cells laid out horizontally on same row
        let cell_arch = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, y, text, .. } if text == "Arch" => Some((*x, *y)),
            _ => None,
        }).expect("Arch cell missing");
        let cell_status = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, y, text, .. } if text == "Status" => Some((*x, *y)),
            _ => None,
        }).expect("Status cell missing");
        assert!(cell_status.0 > cell_arch.0 && (cell_status.1 - cell_arch.1).abs() <= 4);
        // 4. Form submit button & input inherit form_action
        assert!(out.hit_targets.iter().any(|h| h.form_action.as_deref() == Some("https://ammqr.org/search")));
        // 5. Clicking button executes onclick inline JS on live DomTree -> re-layout shows 'Clicked v10'!
        let btn_js = out.hit_targets.iter().find_map(|h| h.onclick.clone()).expect("onclick missing");
        assert!(dom.execute_inline_js(&btn_js));
        let out2 = render_dom_tree(&dom, &[], &BTreeMap::new(), "https://ammqr.org/", 960);
        assert!(out2.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("Clicked v10"))));
    }

    #[test]
    fn atlas_web_regression_utf8_css_small_img_clamp_and_resolve_url() {
        // 1. Non-ASCII 3-byte hex color & Unicode Tailwind comments must NEVER panic
        assert!(css::parse_color("#✓").is_none());
        assert!(css::parse_color("#éa").is_none());
        let mut sc = css::StyleContext::new(1024);
        sc.parse_tailwind_config("tailwind.config = { colors: { /* yeşil ✓ */ brand: '#fff' } }");

        // 2. Narrow max-width < 24px on w-full img must NOT panic in Ord::clamp
        let html = r#"<html><body><img class="block w-full max-w-[16px]" src="icon.png"></body></html>"#;
        let (_dom, out) = render_html_document(html, &[], &BTreeMap::new(), "https://example.com/", 800);
        assert!(out.content_height > 0);

        // 3. resolve_url must strip ?query/#hash from base and normalize ../
        assert_eq!(
            resolve_url("https://a.com/search?u=https://b/c", "style.css").as_deref(),
            Some("https://a.com/style.css")
        );
        assert_eq!(
            resolve_url("https://a.com/docs/v1/intro.html", "../assets/logo.png?v=1").as_deref(),
            Some("https://a.com/docs/assets/logo.png?v=1")
        );
    }

    #[test]
    fn nested_css_vars_grid_no_trailing_gap_overflow_height_and_inline_js_display() {
        // 1. Nested var() fallback & rgb() comma inside var() fallback
        let html = r##"<!doctype html><html><head><style>
          :root { --accent: #10B981; }
          .nested { color: var(--missing, var(--accent, #FF0000)); }
          .rgb-fb { background-color: var(--absent, rgb(12, 34, 56)); }
        </style></head><body>
          <div id="box" class="nested rgb-fb">NestedVar</div>
        </body></html>"##;
        let (_, out) = render_html_document(html, &[], &BTreeMap::new(), "https://ammqr.org/", 800);
        assert!(out.paint_ops.iter().any(|op| matches!(
            op,
            PaintOp::DrawText { text, color, .. }
                if text.contains("NestedVar") && *color == Rgba::rgb(0x10B981)
        )));
        assert!(out.paint_ops.iter().any(|op| matches!(
            op,
            PaintOp::FillRect { color, .. } | PaintOp::FillRoundedRect { color, .. }
                if *color == Rgba::rgb(0x0C2238)
        )));

        // 2. Fixed-height overflow:hidden container must NOT inflate layout height past 40px
        let clip_html = r#"<html><body>
          <div style="overflow: hidden; height: 40px;">
            <p>Line 1</p><p>Line 2</p><p>Line 3</p><p>Line 4</p><p>Line 5</p>
          </div>
          <p id="after">AfterClip</p>
        </body></html>"#;
        let (_, clip_out) = render_html_document(clip_html, &[], &BTreeMap::new(), "https://ammqr.org/", 800);
        let after_y = clip_out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { y, text, .. } if text.contains("AfterClip") => Some(*y),
            _ => None,
        }).expect("AfterClip missing");
        assert!(after_y < 90, "overflow:hidden fixed-height box must not create giant gap (after_y={after_y})");

        // 3. CSS Grid with exact full row must NOT add phantom trailing gap-y
        let grid_html = r#"<html><body>
          <div class="grid grid-cols-2 gap-16">
            <div style="height: 30px;">A</div>
            <div style="height: 30px;">B</div>
          </div>
          <p>AfterGrid</p>
        </body></html>"#;
        let (_, grid_out) = render_html_document(grid_html, &[], &BTreeMap::new(), "https://ammqr.org/", 800);
        let after_grid_y = grid_out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { y, text, .. } if text.contains("AfterGrid") => Some(*y),
            _ => None,
        }).expect("AfterGrid missing");
        assert!(after_grid_y <= 60, "Grid must not emit phantom trailing gap-y (after_grid_y={after_grid_y})");

        // 4. Inline JS supports quoted semicolons and .style.display = 'none'
        let js_html = r#"<html><body><p id="msg">Before</p><p id="hide_me">Visible</p></body></html>"#;
        let (mut dom, _) = render_html_document(js_html, &[], &BTreeMap::new(), "https://ammqr.org/", 800);
        assert!(dom.execute_inline_js("document.getElementById('msg').textContent = 'A; B'; document.getElementById('hide_me').style.display = 'none';"));
        let out_after = render_dom_tree(&dom, &[], &BTreeMap::new(), "https://ammqr.org/", 800);
        assert!(out_after.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("A; B"))));
        assert!(!out_after.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("Visible"))));

        // 5. Extended HTML5 entities & surrogate-pair JSON search decoding
        assert_eq!(decode_html_entities("&ldquo;Ammqr&rdquo; 25&deg;C &euro;0 &plusmn;1"), "“Ammqr” 25°C €0 ±1");
        let sj = r#"{"query":"rocket","engine":"DDG","results":[{"title":"Launch \uD83D\uDE80","url":"https://ammqr.org","domain":"ammqr.org","snippet":"OK"}]}"#;
        let (_, _, items) = parse_search_json(sj);
        assert_eq!(items.len(), 1);
        assert!(items[0].title.contains('🚀'));
    }

    #[test]
    fn google_noscript_guard_custom_vars_case_svg_webp_picture_and_anchors() {
        // 1. Exact Google `<noscript><style>table,div,span,p{display:none}</style></noscript>` MUST NOT hide page!
        let google_html = r##"<!doctype html><html><head><title>Google</title><style>
          :root { --xhUGwc: #FFFFFF; --YLNNHc: #1F1F1F; }
          body { background: var(--xhUGwc); color: var(--YLNNHc); }
          .gb_A { display: none; }
          .gb_a { display: flex; }
          .F6Q4e::-webkit-scrollbar { display: none; }
          .R0DW9c:not(.vpR9sb) { display: none; }
        </style></head><body>
          <noscript><style>table,div,span,p{display:none}</style></noscript>
          <div class="gb_a F6Q4e R0DW9c vpR9sb"><a href="/mail">Gmail</a></div>
          <div class="R0DW9c"><span>HiddenByNotSelector</span></div>
          <div id="logo"><svg width="272" height="92" viewBox="0 0 272 92"><path d="M10 10 L260 80" fill="#4285F4"/></svg></div>
          <form action="/search">
            <div style="display:flex"><div style="flex:1"><textarea name="q" aria-label="Search"></textarea></div></div>
            <center><input type="submit" value="Google Search" /></center>
          </form>
          <section id="features"><picture><source type="image/webp" srcset="hero.webp"><img src="hero.png" alt="Hero"></picture></section>
        </body></html>"##;
        let (_, out) = render_html_document(google_html, &[], &BTreeMap::new(), "https://www.google.com/", 1080);
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("Gmail"))), "Google Gmail link must survive <noscript> style & case-sensitive classes & :not(.vpR9sb)!");
        assert!(!out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("HiddenByNotSelector"))), ".R0DW9c:not(.vpR9sb) must hide element lacking .vpR9sb!");
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawInput { placeholder, w, .. } if placeholder == "Search" && *w >= 200)), "Google search box must expand via flex:1!");
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("Google Search"))), "Google Search submit button must render!");
        assert!(!out.inline_svgs.is_empty(), "Google inline <svg> logo must be queued for native SVG rasterization!");
        #[cfg(feature = "native-raster")]
        assert!(!out.rasterized_images.is_empty(), "Google inline <svg> logo must be rasterized via resvg + tiny-skia!");
        assert!(out.external_images.iter().any(|u| u.ends_with("/hero.webp")), "<picture><source type=image/webp> must discover WebP URL!");
        assert!(out.anchor_offsets.contains_key("features"), "#features anchor offset must be recorded!");
    }

    #[test]
    fn taffy_flex_grid_html5ever_cssparser_resvg_and_unified_table_columns() {
        let html = r##"<!doctype html><html><head>
          <title>Blitz Stack Integration</title>
          <link rel="icon" type="image/svg+xml" href="/favicon.svg">
          <link rel="stylesheet" href="/active.css">
          <link rel="stylesheet" href="/disabled-dark.css" disabled>
          <link rel="stylesheet" href="/print.css" media="print">
          <style>
            :root { --nav-gap: 16px; }
            .theme-scope { --pill-bg: #1D4ED8; }
            .bar { display: flex; align-items: center; gap: var(--nav-gap); height: calc(32px + 16px); }
            .push-right { margin-left: auto; background: var(--pill-bg); color: #fff !important; padding: 6px 14px; }
            .push-right { color: #000; }
            .wiki-grid { display: grid; grid-template-columns: 200px minmax(0, 1fr); gap: 20px; }
          </style>
        </head><body>
          <div class="theme-scope">
            <div class="bar">
              <span>Brand</span>
              <svg width="24" height="24" viewBox="0 0 24 24"><path d="M4 12 L10 18 L20 6" stroke="#10B981" stroke-width="2" fill="none"/></svg>
              <a href="/login" class="push-right">Sign in</a>
            </div>
          </div>
          <div class="wiki-grid">
            <aside>SidebarNav</aside>
            <main>ArticleBody</main>
          </div>
          <table cellspacing="1" cellpadding="6">
            <tr><th width="60">Link</th><th width="140">Windows</th></tr>
            <tr><td><a href="/a/7z2409-x64.exe">Download</a></td><td>64-bit x64</td></tr>
          </table>
        </body></html>"##;

        let (_, out) = render_html_document(html, &[], &BTreeMap::new(), "https://www.7-zip.org/", 1000);
        assert_eq!(out.favicon_url.as_deref(), Some("https://www.7-zip.org/favicon.svg"));
        assert_eq!(out.external_stylesheets, alloc::vec![String::from("https://www.7-zip.org/active.css")]);

        // Taffy margin-left: auto pushes "Sign in" to the right edge of 1000px flex bar, and !important keeps white text
        let brand_x = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, .. } if text == "Brand" => Some(*x),
            _ => None,
        }).expect("Brand missing");
        let (signin_x, signin_col) = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, color, .. } if text == "Sign in" => Some((*x, *color)),
            _ => None,
        }).expect("Sign in missing");
        assert!(signin_x > brand_x + 700, "Taffy margin-left:auto must push Sign in right (brand_x={brand_x}, signin_x={signin_x})");
        assert_eq!(signin_col, Rgba::WHITE, "!important must override later non-important rule");

        // Taffy asymmetric grid-template-columns: 200px minmax(0, 1fr)
        let side_x = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, .. } if text == "SidebarNav" => Some(*x),
            _ => None,
        }).expect("SidebarNav missing");
        let main_x = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, .. } if text == "ArticleBody" => Some(*x),
            _ => None,
        }).expect("ArticleBody missing");
        assert!(main_x >= side_x + 215, "Taffy 200px + 20px gap grid track must place main column >= 220px (side_x={side_x}, main_x={main_x})");

        // resvg + tiny-skia rasterized complex <path> SVG and AA rounded box helper
        #[cfg(feature = "native-raster")]
        {
            assert!(out.rasterized_images.values().any(|(w, h, px)| *w == 24 && *h == 24 && px.len() == 24 * 24 * 4));
            let aa_box = rasterize_aa_rounded_box(48, 24, 8.0, Some(Rgba::rgb(0x0EA5E9)), None, 1.5, Some(Rgba::WHITE))
                .expect("tiny-skia AA rounded box must rasterize");
            assert_eq!(aa_box.len(), 48 * 24 * 4);
        }

        // Unified multi-row table column alignment: "64-bit x64" column X must align with "Windows" header column X!
        let win_hdr_x = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, .. } if text == "Windows" => Some(*x),
            _ => None,
        }).expect("Windows header missing");
        let win_cell_x = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, .. } if text == "64-bit x64" => Some(*x),
            _ => None,
        }).expect("64-bit x64 cell missing");
        assert_eq!(win_hdr_x, win_cell_x, "Multi-row table column solver must align header and data cells on identical X!");
    }

    #[test]
    fn google_buttons_header_and_7zip_typography_and_inspect_boxes() {
        // 1. Google real button (.ds > .lsbb > input.lsb) & top-right header (Gmail, Images, 9-dots, Sign in pill)
        let google_html = r##"<!doctype html><html><head><style>
            .gb_oe { height: 48px; display: flex; align-items: center; justify-content: flex-end; white-space: nowrap; }
            .gb_R { padding-right: 15px; }
            .gb_ea { display: inline-block; padding-left: 15px; }
            .gb_1d { float: right; }
            .gb_Hd { display: inline; padding-left: 4px; }
            a.gb_bb { border-radius: 100px; background: #0b57d0; color: #fff; display: inline-block; font-size: 14px; font-weight: 500; min-height: 40px; padding: 10px 24px; text-align: center; white-space: normal; }
            .ds { display: inline-block; margin: 3px 0 4px; margin-left: 4px; }
            .lsbb { background: #f3f5f6; border: solid 1px; border-color: #d2d2d2 #70757a #70757a #d2d2d2; height: 30px; display: block; }
            .lsb { background: url(/images/nav_logo229.png) 0 -261px repeat-x; color: #1f1f1f; border: none; height: 30px; margin: 0; font: 15px sans-serif; }
        </style></head><body>
            <div class="gb_oe">
              <div><div class="gb_R"><div class="gb_ea"><a href="https://mail.google.com">Gmail</a></div><div class="gb_ea"><a href="https://www.google.com/imghp">Images</a></div></div></div>
              <div class="gb_1d"><div class="gb_Hd"><svg width="24" height="24" viewBox="0 0 24 24"><circle cx="12" cy="12" r="4" fill="#5f6368"/></svg></div><a class="gb_bb" href="/login"><span>Sign in</span></a></div>
            </div>
            <center>
              <span class="ds"><span class="lsbb"><input class="lsb" value="Google Search" type="submit"></span></span>
              <span class="ds"><span class="lsbb"><input class="lsb" value="I'm Feeling Lucky" type="submit"></span></span>
            </center>
        </body></html>"##;
        let (_, gout) = render_html_document(google_html, &[], &BTreeMap::new(), "https://www.google.com/", 1024);

        // Gmail and Images must sit side-by-side horizontally (same row, Images to right of Gmail)
        let (gx, gy) = gout.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, y, text, .. } if text == "Gmail" => Some((*x, *y)),
            _ => None,
        }).expect("Gmail missing");
        let (ix, iy) = gout.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, y, text, .. } if text == "Images" => Some((*x, *y)),
            _ => None,
        }).expect("Images missing");
        assert!(ix > gx + 20 && (iy - gy).abs() <= 4, "Gmail ({gx},{gy}) and Images ({ix},{iy}) must be horizontal!");

        // "Sign in" must stay on ONE single line inside a wide pill (NOT wrapped into "Sign" + "in" blue circle!)
        let has_single_signin = gout.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text == "Sign in"));
        assert!(has_single_signin, "Google Sign in pill must stay single-line!");
        let signin_box = gout.inspect_boxes.iter().find(|b| b.tag == "a" && b.class_preview.contains("gb_bb")).expect("Sign in InspectBox missing");
        assert!(signin_box.w >= 85 && signin_box.h <= 46, "Sign in pill must be horizontal pill, got {}x{}", signin_box.w, signin_box.h);

        // Two `.lsbb > input.lsb` buttons must emit ONLY 2 total borders (one per .lsbb, ZERO duplicate inner input borders!)
        let border_cnt = gout.paint_ops.iter().filter(|op| matches!(op, PaintOp::StrokeRoundedBorder { .. })).count();
        assert_eq!(border_cnt, 2, "Google .lsbb > input.lsb must NOT double-box buttons (got {border_cnt} borders)");

        // 2. 7-Zip real CSS percentage typography + tight inline <b> spacing!
        let sz_css = "BODY { color: black; background-color: white; font-family: Verdana, Arial, Helvetica; font-size: 80% } \
                      TD { font-size: 80% } H1 { text-align: center; font-size: 140% } H2 { text-align: center; font-size: 120% }";
        let sz_html = "<!DOCTYPE HTML><html><body><table><tr><td><table><tr><td>\
                       <h1>7-Zip</h1>\
                       <p><b>7-Zip</b> is a file archiver with a high compression ratio.</p>\
                       <p><b>Download 7-Zip 26.06 (2026-11-06) for Windows x64 (64-bit)</b>:</p>\
                       </td></tr></table></td></tr></table></body></html>";
        let (_, zout) = render_html_document(sz_html, &[String::from(sz_css)], &BTreeMap::new(), "https://www.7-zip.org/", 960);
        let h1_op = zout.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { text, font_size, bold, .. } if text == "7-Zip" && *font_size >= 18 => Some((*font_size, *bold)),
            _ => None,
        }).expect("7-Zip H1 missing");
        assert!((20..=26).contains(&h1_op.0) && h1_op.1, "7-Zip H1 must be crisp bold 20..26px (got {:?})", h1_op);

        let b_x = zout.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, bold, .. } if text == "7-Zip" && *bold => Some(*x),
            _ => None,
        }).expect("bold 7-Zip missing");
        let after_x = zout.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { x, text, .. } if text.starts_with("is a file archiver") => Some(*x),
            _ => None,
        }).expect("body text after <b>7-Zip</b> missing");
        assert!(after_x - b_x <= 46, "Gap after <b>7-Zip</b> must be tight Inter width (delta={})", after_x - b_x);
        assert!(!zout.inspect_boxes.is_empty(), "InspectBox list must be populated for DevTools!");
    }

    #[test]
    fn vscode_viewport_math_hf_column_hf_edge_and_viewport_units() {
        // Exact `code.visualstudio.com` fluid layout grid CSS custom property math!
        let html = r##"<!doctype html><html><head><style>
          :root {
            color-scheme: dark;
            --hf-column: min(1200px, max(min(100vw - 48px, 560px), 66vw));
            --hf-edge: max(24px, calc((100vw - var(--hf-column)) / 2));
          }
          body { margin: 0; background: #0d1117; color: #e6edf3; }
          .shell {
            display: grid;
            grid-template-columns: var(--hf-edge) var(--hf-column) var(--hf-edge);
          }
          .hero {
            grid-column: 2 / 3;
            height: 50dvh;
            background: #161b22;
          }
          .clamped { width: clamp(200px, 50%, 600px); height: 25vh; }
          .mixed-pct { width: calc(100% - 80px); height: 40px; }
          @media (width >= 768px) {
            .mq-wide { color: #38bdf8; }
          }
          @media (prefers-color-scheme: dark) {
            .dark-only { color: #a78bfa; }
          }
        </style></head><body>
          <div class="shell">
            <div class="hero" id="hero">
              <h1 class="mq-wide dark-only">Visual Studio Code</h1>
              <div class="clamped" id="clamped">Clamped</div>
              <div class="mixed-pct" id="mixed">MixedPct</div>
            </div>
          </div>
        </body></html>"##;

        let dom = parse_html5(html);
        // At 1440x900:
        //   --hf-column = min(1200, max(min(1392, 560), 950.4)) = 950.4 -> 950px
        //   --hf-edge   = max(24, (1440 - 950.4) / 2) = 244.8 -> 245px
        //   50dvh       = 450px, 25vh = 225px
        let out = render_dom_tree_with_viewport(&dom, 1440, 900, "https://code.visualstudio.com/", &[]);
        assert_eq!(out.page_bg, Rgba::rgb(0x0D1117));

        let hero_box = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("hero")).expect("hero box missing");
        assert!((hero_box.x - 245).abs() <= 2, "hero x must match --hf-edge (~245px), got {}", hero_box.x);
        assert!((hero_box.w - 950).abs() <= 2, "hero w must match --hf-column (~950px, NOT clamped to avail_w/2!), got {}", hero_box.w);
        assert!((hero_box.h - 450).abs() <= 2, "hero h must match 50dvh of 900px (450px), got {}", hero_box.h);

        let clamped_box = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("clamped")).expect("clamped box missing");
        // 50% of 950 = 475px (between 200 and 600), 25vh of 900 = 225px
        assert!((clamped_box.w - 475).abs() <= 2, "clamp(200px, 50%, 600px) on 950px must be ~475px, got {}", clamped_box.w);
        assert!((clamped_box.h - 225).abs() <= 2, "25vh on 900px must be 225px, got {}", clamped_box.h);

        let mixed_box = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("mixed")).expect("mixed box missing");
        assert!((mixed_box.w - 870).abs() <= 2, "calc(100% - 80px) on 950px must be 870px, got {}", mixed_box.w);

        // Both `@media (width >= 768px)` AND `@media (prefers-color-scheme: dark)` applied (dark color-scheme root!)
        let title_col = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawText { text, color, .. } if text.contains("Visual Studio Code") => Some(*color),
            _ => None,
        }).expect("title missing");
        assert_eq!(title_col, Rgba::rgb(0xA78BFA), "Dark root must activate @media (prefers-color-scheme: dark)!");

        // At narrow 500x700: --hf-column = min(1200, max(min(452, 560), 330)) = 452px, --hf-edge = max(24, 24) = 24px
        let out_sm = render_dom_tree_with_viewport(&dom, 500, 700, "https://code.visualstudio.com/", &[]);
        let hero_sm = out_sm.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("hero")).expect("hero sm missing");
        assert!((hero_sm.x - 24).abs() <= 2, "narrow --hf-edge must be 24px, got {}", hero_sm.x);
        assert!((hero_sm.w - 452).abs() <= 2, "narrow --hf-column must be 452px, got {}", hero_sm.w);
    }

    #[test]
    fn modern_css_selectors_and_tailwind_non_clobbering() {
        let html = r##"<!doctype html><html><head><style>
          /* Author classes that collide with Tailwind utility names MUST NOT be clobbered! */
          .fixed { position: relative; color: #10B981; }
          .border { border-bottom: 2px solid #EF4444; }
          .card.rounded { border-radius: 20px; background: #1E293B; color: #FFFFFF; }
          #nav .flex { display: block; }

          /* Modern Selectors 4: :not(), :is(), :where(), :first-child, :last-child, :nth-child, +, ~, attr ops */
          :where(.spec-test) { color: #FF0000; }
          .spec-test { color: #22C55E; }
          li:first-child { color: #2563EB; }
          li:last-child { color: #D97706; }
          li:nth-child(2n) { color: #9333EA; }
          h2 + p { color: #0EA5E9; }
          h2 ~ span.sib { color: #EC4899; }
          a[href*="vscode"] { color: #0078D4; }
          a[href^="https://docs"] { color: #059669; }
          a[href$=".zip"] { color: #B45309; }
          span[data-tags~="featured"] { color: #7C3AED; }
          span[lang|="en"] { color: #0891B2; }
          :is(.alpha, .beta):not(.muted) { color: #F43F5E; }
        </style></head><body>
          <div class="fixed border" id="auth-box">AuthorBox</div>
          <div class="card rounded" id="card-rounded">CardRounded</div>
          <div id="nav"><div class="flex" id="nav-flex"><span>RowA</span><div>RowB</div></div></div>
          <p class="spec-test">WhereZeroSpec</p>
          <ul>
            <li>Item1</li>
            <li>Item2</li>
            <li>Item3</li>
            <li>Item4</li>
          </ul>
          <h2>Heading</h2>
          <p>AdjacentP</p>
          <div>Spacer</div>
          <span class="sib">GeneralSib</span>
          <a href="https://code.visualstudio.com/vscode-insiders">AttrContains</a>
          <a href="https://docs.example.com/guide">AttrPrefix</a>
          <a href="/files/archive.zip">AttrSuffix</a>
          <span data-tags="new featured top">AttrWord</span>
          <span lang="en-US">AttrDash</span>
          <div class="beta">IsNotActive</div>
          <div class="beta muted">IsNotMuted</div>
        </body></html>"##;

        let (_, out) = render_html_document(html, &[], &BTreeMap::new(), "https://example.com/", 960);
        let text_color = |needle: &str| {
            out.paint_ops.iter().find_map(|op| match op {
                PaintOp::DrawText { text, color, .. } if text == needle => Some(*color),
                _ => None,
            })
        };

        // Tailwind non-clobbering: `.fixed` stayed relative (in flow, green), `.card.rounded` kept 20px radius,
        // `#nav .flex` stayed Display::Block!
        assert_eq!(text_color("AuthorBox"), Some(Rgba::rgb(0x10B981)));
        let card_box = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("card-rounded")).expect("card-rounded missing");
        assert_eq!(card_box.border_radius, 20, "Author .card.rounded radius 20px must beat Tailwind .rounded (5px)!");
        let nav_flex = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("nav-flex")).expect("nav-flex missing");
        assert_eq!(nav_flex.display, Display::Block, "Author #nav .flex display:block must beat Tailwind .flex!");
        // Author `.border { border-bottom: 2px solid #EF4444 }` must emit ONLY bottom border, NO phantom Tailwind all-4-sides border!
        assert!(
            !out.paint_ops.iter().any(|op| matches!(op, PaintOp::StrokeRoundedBorder { .. })),
            "Author standalone .border must NOT trigger Tailwind 4-sided StrokeRoundedBorder!"
        );

        // Selectors 4 accuracy
        assert_eq!(text_color("WhereZeroSpec"), Some(Rgba::rgb(0x22C55E)));
        assert_eq!(text_color("Item1"), Some(Rgba::rgb(0x2563EB)));
        assert_eq!(text_color("Item2"), Some(Rgba::rgb(0x9333EA)));
        assert_eq!(text_color("Item4"), Some(Rgba::rgb(0x9333EA))); // 2n matches 4th child too (later rule wins on equal spec!)
        assert_eq!(text_color("AdjacentP"), Some(Rgba::rgb(0x0EA5E9)));
        assert_eq!(text_color("GeneralSib"), Some(Rgba::rgb(0xEC4899)));
        assert_eq!(text_color("AttrContains"), Some(Rgba::rgb(0x0078D4)));
        assert_eq!(text_color("AttrPrefix"), Some(Rgba::rgb(0x059669)));
        assert_eq!(text_color("AttrSuffix"), Some(Rgba::rgb(0xB45309)));
        assert_eq!(text_color("AttrWord"), Some(Rgba::rgb(0x7C3AED)));
        assert_eq!(text_color("AttrDash"), Some(Rgba::rgb(0x0891B2)));
        assert_eq!(text_color("IsNotActive"), Some(Rgba::rgb(0xF43F5E)));
        assert_ne!(text_color("IsNotMuted"), Some(Rgba::rgb(0xF43F5E)));
    }

    #[test]
    fn fixed_navbar_preserved_modals_hidden_absolute_cb_zindex_and_skip_link_transform() {
        let html = r##"<!doctype html><html><head><style>
          body { margin: 0; }
          .skip { position: fixed; top: 0; left: 0; transform: translateY(-200%); }
          .topbar { position: fixed; top: 0; left: 0; right: 0; height: 54px; background: #111827; color: #FFFFFF; z-index: 50; }
          .modal-bg { position: fixed; inset: 0; background: rgba(0,0,0,0.6); }
          .modal-hidden { position: fixed; top: 0; left: 0; height: 48px; opacity: 0; }
          .modal-vis { position: fixed; top: 0; left: 0; height: 48px; visibility: hidden; }
          .stage { position: relative; margin-top: 60px; width: 400px; height: 200px; background: #F1F5F9; }
          .static-wrap { position: static; padding: 20px; }
          .scrim { position: absolute; inset: 0; background: rgba(15, 23, 42, 0.25); z-index: 1; }
          .badge-hi { position: absolute; top: 10px; right: 10px; z-index: 10; color: #FFFFFF; }
          .badge-lo { position: absolute; top: 10px; right: 10px; z-index: 2; color: #000000; }
          .abs-img { position: absolute; width: 80px; height: 80px; }
          .root-abs { position: absolute; top: 8px; right: 12px; color: #16A34A; }
        </style></head><body>
          <a href="#main" class="skip">SkipToContent</a>
          <div class="topbar" id="topbar"><span>TopNavBrand</span></div>
          <div class="modal-bg"><span>BackdropModalText</span></div>
          <div class="modal-hidden"><span>OpacityZeroModal</span></div>
          <div class="modal-vis"><span>VisibilityHiddenModal</span></div>
          <div class="root-abs">RootAbsChild</div>
          <main id="main">
            <div class="stage">
              <div class="static-wrap">
                <div class="scrim"><span>ScrimOverlay</span></div>
                <div class="badge-hi">HighZ</div>
                <div class="badge-lo">LowZ</div>
                <img class="abs-img" src="badge.png" alt="AbsImg">
              </div>
            </div>
          </main>
        </body></html>"##;

        let (_, out) = render_html_document_with_viewport(html, &[], &BTreeMap::new(), "https://example.com/", 1000, 700);
        let has_text = |s: &str| out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains(s)));

        // Visible fixed navbar (`height <= 160px`) renders at top of viewport!
        assert!(has_text("TopNavBrand"), "Visible position:fixed navbar must be rendered!");
        let topbar = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("topbar")).expect("topbar box missing");
        assert_eq!(topbar.y, 0);
        assert_eq!(topbar.w, 1000);
        assert_eq!(topbar.h, 54);

        // Skip-link (`translateY(-200%)`) & invisible/backdrop fixed modals MUST stay hidden!
        assert!(!has_text("SkipToContent"), "transform: translateY(-200%) skip link must be hidden!");
        assert!(!has_text("BackdropModalText"), "Fullscreen fixed inset:0 backdrop must be hidden!");
        assert!(!has_text("OpacityZeroModal"), "opacity:0 fixed modal must be hidden!");
        assert!(!has_text("VisibilityHiddenModal"), "visibility:hidden fixed modal must be hidden!");

        // Root viewport absolute `<body>` child renders!
        assert!(has_text("RootAbsChild"), "position:absolute child of <body> must render!");

        // Non-gradient `inset: 0` overlay & `<img>` without top/bottom MUST NOT be dropped!
        assert!(has_text("ScrimOverlay"), "inset:0 overlay without gradient must NOT be dropped!");
        assert!(
            out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawImage { resolved_url, .. } if resolved_url.ends_with("/badge.png"))),
            "position:absolute <img> without top/bottom must NOT be dropped!"
        );

        // z-index ordering: LowZ (z=2) must paint BEFORE HighZ (z=10)!
        let lo_idx = out.paint_ops.iter().position(|op| matches!(op, PaintOp::DrawText { text, .. } if text == "LowZ")).expect("LowZ missing");
        let hi_idx = out.paint_ops.iter().position(|op| matches!(op, PaintOp::DrawText { text, .. } if text == "HighZ")).expect("HighZ missing");
        assert!(lo_idx < hi_idx, "Lower z-index ({lo_idx}) must paint before higher z-index ({hi_idx})!");
    }

    #[test]
    fn taffy_flex_basis_50pct_repeat_grid_tracks_aspect_ratio_colors_and_subresources() {
        let html = r##"<!doctype html><html><head>
          <base href="https://cdn.example.com/v2/">
          <link rel="preload" as="style" href="theme.css?v&#x3D;42&amp;mode&#x3D;full">
          <style>
            @import url("extra.css?k&#x3D;1");
            @import url("print-only.css") print;
            body { margin: 0; color: #1E40AF; }
            .row50 { display: flex; width: 800px; }
            .col50 { flex: 0 0 50%; max-width: 50%; }
            .grid2 { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px 20px; width: 820px; }
            .span-all { grid-column: 1 / -1; }
            .ratio-box { width: 320px; aspect-ratio: 16 / 9; background: color-mix(in srgb, currentColor 50%, white); }
            .oklch-box { background: oklch(0.65 0.2 250); color: #fff; height: 30px; }
            .tall-hero { width: 600px; height: 640px; }
            .big-svg { width: 520px; height: 340px; }
          </style>
        </head><body>
          <header><img id="hdr-logo" src="logo.png" width="160" height="44" alt="Logo"></header>
          <div class="row50">
            <div class="col50" id="c1">ColOne</div>
            <div class="col50" id="c2">ColTwo</div>
          </div>
          <div class="grid2">
            <div class="span-all" id="gspan">FullRow</div>
            <div id="ga">CellA</div>
            <div id="gb">CellB</div>
          </div>
          <div class="ratio-box" id="rbox">Ratio16x9</div>
          <div class="oklch-box" id="obox">OklchColor</div>
          <img class="tall-hero" id="hero-img" src="hero.png" alt="Hero">
          <svg class="big-svg icon-cls" id="big-svg" viewBox="0 0 520 340"><path d="M0 0 L520 340" stroke="#0EA5E9" stroke-width="4"/></svg>
          <picture>
            <source media="(max-width: 500px)" srcset="mobile.webp">
            <source media="(min-width: 768px)" srcset="desk-480.webp 480w, desk-1200.webp 1200w">
            <img src="fallback.png" alt="Pic">
          </picture>
          <img src="data:image/svg+xml,%3Csvg%20xmlns%3D%22http%3A//www.w3.org/2000/svg%22%20width%3D%2216%22%20height%3D%2216%22%3E%3Crect%20width%3D%2216%22%20height%3D%2216%22%20fill%3D%22%230A84FF%22/%3E%3C/svg%3E" width="16" height="16" alt="DataImg">
        </body></html>"##;

        let (dom, out) = render_html_document_with_viewport(html, &[], &BTreeMap::new(), "https://example.com/page.html", 1024, 768);

        // 1. `<base href>` + `<link rel="preload" as="style">` + `@import url(...)` + `&#x3D;` hex entity decoding!
        assert!(
            out.external_stylesheets.contains(&String::from("https://cdn.example.com/v2/theme.css?v=42&mode=full")),
            "preload as=style + <base href> + &#x3D; must resolve cleanly: {:?}",
            out.external_stylesheets
        );
        assert!(
            out.external_stylesheets.contains(&String::from("https://cdn.example.com/v2/extra.css?k=1")),
            "@import url(...) must be extracted and &#x3D; decoded: {:?}",
            out.external_stylesheets
        );
        assert!(
            !out.external_stylesheets.iter().any(|u| u.contains("print-only.css")),
            "@import print must be skipped!"
        );

        // 2. `flex: 0 0 50%; max-width: 50%;` on 800px row -> two 400px columns!
        let c1 = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("c1")).expect("c1 missing");
        let c2 = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("c2")).expect("c2 missing");
        assert!((c1.w - 400).abs() <= 2 && (c2.w - 400).abs() <= 2, "flex: 0 0 50% must give 400px each, got {} & {}", c1.w, c2.w);
        assert!((c2.x - c1.x - 400).abs() <= 2, "c2 must sit directly right of c1 (c1.x={}, c2.x={})", c1.x, c2.x);

        // 3. `repeat(2, minmax(0, 1fr))` + `gap: 10px 20px` + `grid-column: 1 / -1` on 820px grid -> 400px + 20px + 400px!
        let gspan = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("gspan")).expect("gspan missing");
        let ga = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("ga")).expect("ga missing");
        let gb = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("gb")).expect("gb missing");
        assert!((gspan.w - 820).abs() <= 2, "grid-column: 1 / -1 must span full 820px, got {}", gspan.w);
        assert!((ga.w - 400).abs() <= 2 && (gb.w - 400).abs() <= 2, "repeat(2, minmax(0, 1fr)) with 20px col-gap must give 400px each, got {} & {}", ga.w, gb.w);
        assert!((gb.x - ga.x - 420).abs() <= 2, "20px col-gap must place CellB at +420px");

        // 4. Standard CSS `aspect-ratio: 16 / 9` + `color-mix(in srgb, currentColor 50%, white)` + `oklch(...)`!
        let rbox = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("rbox")).expect("rbox missing");
        assert!((rbox.h - 180).abs() <= 2, "320px at aspect-ratio: 16/9 must be 180px tall, got {}", rbox.h);
        let rbg = rbox.bg.expect("color-mix background missing");
        // 50% #1E40AF (30,64,175) + 50% #FFFFFF (255,255,255) = ~(143, 160, 215)
        assert!((rbg.r as i32 - 143).abs() <= 3 && (rbg.b as i32 - 215).abs() <= 3, "color-mix with currentColor wrong: {:?}", rbg);
        let obox = out.inspect_boxes.iter().find(|b| b.dom_id.as_deref() == Some("obox")).expect("obox missing");
        assert!(obox.bg.is_some_and(|c| c.b > c.r && c.a == 255), "oklch(0.65 0.2 250) must decode to bluish sRGB: {:?}", obox.bg);

        // 5. `<img>` & `<svg>` clamps removed (640px hero height, 160x44 header logo, 520x340 SVG),
        //    and `<svg>` preserves `class` & does NOT force root `fill=` on stroke-only SVG!
        let logo_img = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawImage { w, h, resolved_url, .. } if resolved_url.ends_with("/logo.png") => Some((*w, *h)),
            _ => None,
        }).expect("header logo missing");
        assert_eq!(logo_img, (160, 44), "Header logo must NOT be squished to 24x24!");
        let hero_img = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawImage { w, h, resolved_url, .. } if resolved_url.ends_with("/hero.png") => Some((*w, *h)),
            _ => None,
        }).expect("hero img missing");
        assert_eq!(hero_img, (600, 640), "Hero image height 640px must NOT be clamped to 460px!");
        let svg_op = out.paint_ops.iter().find_map(|op| match op {
            PaintOp::DrawImage { w, h, resolved_url, .. } if resolved_url.starts_with("svg://inline/") => Some((*w, *h)),
            _ => None,
        }).expect("big svg missing");
        assert_eq!(svg_op, (520, 340), "SVG 520x340 must NOT be clamped to 360x240!");

        let svg_nid = dom.get_element_by_id("big-svg").expect("big-svg nid");
        let svg_xml = dom.serialize_svg_standalone(svg_nid, "#1E40AF", 520, 340);
        assert!(svg_xml.contains("class=\"big-svg icon-cls\""), "SVG class attribute must be preserved: {svg_xml}");
        assert!(!svg_xml.contains("fill=\"#1E40AF\""), "Stroke-only SVG must NOT receive forced root fill=: {svg_xml}");

        // 6. `<picture><source media="...">` + best `srcset` candidate (1200w for 1024px viewport!)
        assert!(
            out.external_images.iter().any(|u| u == "https://cdn.example.com/v2/desk-1200.webp"),
            "<picture> media + best srcset must pick desk-1200.webp: {:?}",
            out.external_images
        );
        assert!(
            !out.external_images.iter().any(|u| u.contains("mobile.webp")),
            "non-matching (max-width: 500px) <source> must be skipped!"
        );

        // 7. `data:image/*` must NOT be skipped when `native-raster` is disabled!
        #[cfg(not(feature = "native-raster"))]
        assert!(
            out.external_images.iter().any(|u| u.starts_with("data:image/svg+xml,")),
            "data:image/* must be preserved in external_images when native-raster is disabled!"
        );

        // 8. Default search engine is now `"Google"` while explicit `"DuckDuckGo"` remains backward-compatible!
        let (q_def, eng_def, _) = parse_search_json(r#"{"ok":true,"query":"rust lang","results":[]}"#);
        assert_eq!(q_def, "rust lang");
        assert_eq!(eng_def, "Google", "parse_search_json default engine must be Google!");
        let (_, eng_ddg, _) = parse_search_json(r#"{"ok":true,"query":"rust","engine":"DuckDuckGo","results":[]}"#);
        assert_eq!(eng_ddg, "DuckDuckGo");
    }
}
