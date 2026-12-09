// SPDX-License-Identifier: GPL-3.0-only
#![no_std]
#![forbid(unsafe_code)]

//! **Atlas Web (`atlas-web` v3.0)** — Ladybird-modeled modular clean-room web engine
//! written in 100% safe `#![no_std]` Rust (`0 unsafe`), powering both Ammqr OS bare-metal
//! (`x86_64` / `AArch64`) and `ammqr.org/try` WebAssembly.
//!
//! Architecture mirrored from `LadybirdBrowser/ladybird`:
//! - `dom`    -> `LibWeb/HTML` + `LibWeb/DOM` (HTML5 tokenizer, entity decoder, DOM tree)
//! - `css`    -> `LibWeb/CSS`  (CSS3 cascade, specificity, `@media`, `:root`/`var()`, Tailwind JIT + `tailwind.config`)
//! - `layout` -> `LibWeb/Layout` (BFC, IFC line boxes, Flexbox, CSS Grid, `relative`/`absolute` positioning)
//! - `paint`  -> `LibWeb/Painting` + `LibGfx` (z-ordered display list, directional borders, gradients, images, Lucide SVG)
//! - `search` -> Live DuckDuckGo/Web search result JSON parser & clean native SERP renderer.

extern crate alloc;

pub mod css;
pub mod dom;
pub mod layout;
pub mod paint;
pub mod search;

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use css::{ComputedStyle, CssRule, Display, Rgba, StyleContext, TextAlign};
pub use dom::{DomNode, DomTree, NodeKind, decode_html_entities, parse_html5};
pub use layout::{HitKind, HitTarget, LayoutResult};
pub use paint::{PaintList, PaintOp, RenderDiagnostic};
pub use search::{SearchResultItem, build_search_page_html, build_search_page_html_localized, parse_search_json};

/// Rendered document snapshot produced by `AtlasWebDocument::render()`.
#[derive(Clone, Debug)]
pub struct WebRenderOutput {
    pub title: String,
    pub page_bg: Rgba,
    pub content_height: i32,
    pub paint_ops: Vec<PaintOp>,
    pub hit_targets: Vec<HitTarget>,
    pub anchor_offsets: BTreeMap<String, i32>,
    pub inline_svgs: Vec<(String, String)>,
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
    let dom = parse_html5(html);
    let out = render_dom_tree(&dom, extra_css, image_dims, base_url, viewport_w);
    (dom, out)
}

/// Re-renders an already-parsed (and potentially JS/DOM-mutated) `DomTree`.
pub fn render_dom_tree(
    dom: &DomTree,
    extra_css: &[String],
    image_dims: &BTreeMap<String, (u32, u32)>,
    base_url: &str,
    viewport_w: i32,
) -> WebRenderOutput {
    let vw = viewport_w.max(320);

    // 1. Collect inline `<style>` + external stylesheets + `tailwind.config` theme tokens
    let mut style_ctx = StyleContext::new(vw);
    for raw_js in dom.collect_tag_raw_text("script") {
        style_ctx.parse_tailwind_config(&raw_js);
    }
    for raw_css in dom.collect_tag_raw_text("style") {
        style_ctx.add_stylesheet(&raw_css);
    }
    for ext in extra_css {
        style_ctx.add_stylesheet(ext);
    }

    // 2. Discover external stylesheets, images, and same-origin data scripts
    let mut external_stylesheets = Vec::new();
    let mut external_images = Vec::new();
    let mut external_scripts = Vec::new();
    let mut trackers_blocked = 0u32;

    for node in &dom.nodes {
        if dom.has_ancestor_tag(node.id, &["noscript", "template"]) {
            continue;
        }
        let Some(tag) = node.tag() else { continue };
        match tag {
            "link" => {
                let is_css = node
                    .attr("rel")
                    .is_some_and(|r| r.to_ascii_lowercase().contains("stylesheet"));
                if is_css
                    && let Some(href) = node.attr("href")
                    && let Some(resolved) = resolve_url(base_url, href)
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
                if let Some(resolved) = layout::resolve_image_src(dom, node.id, base_url) {
                    if is_known_tracker(&resolved) {
                        trackers_blocked += 1;
                    } else if !external_images.contains(&resolved) {
                        external_images.push(resolved);
                    }
                }
            }
            "script" => {
                if let Some(src) = node.attr("src")
                    && let Some(resolved) = resolve_url(base_url, src)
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

    // 3. Layout + Display List generation (Ladybird BFC + IFC + Flex + Grid -> PaintList)
    let layout_res = layout::layout_and_paint(dom, &style_ctx, image_dims, base_url, vw);

    // Also queue any `background-image: url(...)` discovered during layout!
    for op in &layout_res.paint_ops {
        if let PaintOp::DrawImage { resolved_url, .. } = op
            && !resolved_url.is_empty()
            && !resolved_url.starts_with("svg://")
            && !is_known_tracker(resolved_url)
            && !external_images.contains(resolved_url)
        {
            external_images.push(resolved_url.clone());
        }
    }

    WebRenderOutput {
        title: dom.title(),
        page_bg: layout_res.page_bg,
        content_height: layout_res.content_height,
        paint_ops: layout_res.paint_ops,
        hit_targets: layout_res.hit_targets,
        anchor_offsets: layout_res.anchor_offsets,
        inline_svgs: layout_res.inline_svgs,
        diagnostics: layout_res.diagnostics,
        external_stylesheets,
        external_images,
        external_scripts,
        trackers_blocked,
    }
}

/// Resolves relative URLs (`assets/logo.png`, `/img/a.jpg`, `//cdn...`) against `base_url`.
pub fn resolve_url(base_url: &str, raw: &str) -> Option<String> {
    let s = raw.trim();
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
          <div class="gb_a F6Q4e R0DW9c"><a href="/mail">Gmail</a></div>
          <div id="logo"><svg width="272" height="92" viewBox="0 0 272 92"><path d="M10 10 L260 80" fill="#4285F4"/></svg></div>
          <form action="/search">
            <div style="display:flex"><div style="flex:1"><textarea name="q" aria-label="Search"></textarea></div></div>
            <center><input type="submit" value="Google Search" /></center>
          </form>
          <section id="features"><picture><source type="image/webp" srcset="hero.webp"><img src="hero.png" alt="Hero"></picture></section>
        </body></html>"##;
        let (_, out) = render_html_document(google_html, &[], &BTreeMap::new(), "https://www.google.com/", 1080);
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("Gmail"))), "Google Gmail link must survive <noscript> style & case-sensitive classes & pseudo-selector rejection!");
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawInput { placeholder, w, .. } if placeholder == "Search" && *w >= 200)), "Google search box must expand via flex:1!");
        assert!(out.paint_ops.iter().any(|op| matches!(op, PaintOp::DrawText { text, .. } if text.contains("Google Search"))), "Google Search submit button must render!");
        assert!(!out.inline_svgs.is_empty(), "Google inline <svg> logo must be queued for native SVG rasterization!");
        assert!(out.external_images.iter().any(|u| u.ends_with("/hero.webp")), "<picture><source type=image/webp> must discover WebP URL!");
        assert!(out.anchor_offsets.contains_key("features"), "#features anchor offset must be recorded!");
    }
}
