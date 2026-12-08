// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **`atlas-paint`** — Real Display List & Software 2D Vector/Raster Engine (`tiny-skia` +
//! `resvg` `<svg>` + `image` PNG/JPEG/WebP/GIF + `fontdue` TrueType Glyph Rasterizer).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use atlas_css::{BackgroundImage, BoxShadow, Color, GradientStop};
use atlas_layout::{BoxKind, FontStore, LayoutBox, LayoutTree, Rect};
use tiny_skia::{
    FillRule, FilterQuality, GradientStop as SkStop, LinearGradient, Mask, Paint, Path as SkPath,
    PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, SpreadMode, Stroke, Transform,
};

/// Decoded image & rasterized SVG asset cache keyed by resolved URL / content hash.
#[derive(Default)]
pub struct DecodedAssetCache {
    pub images: HashMap<String, Pixmap>,
    svgs: Mutex<HashMap<(u64, u32, u32), Pixmap>>,
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

impl DecodedAssetCache {
    /// Returns a cached rasterized `<svg>` pixmap across frames, rendering via `resvg` only on miss.
    pub fn get_or_render_svg(&self, markup: &str, target_w: u32, target_h: u32) -> Pixmap {
        let key = (fnv1a_64(markup.as_bytes()), target_w, target_h);
        if let Ok(cache) = self.svgs.lock()
            && let Some(existing) = cache.get(&key)
        {
            return existing.clone();
        }
        let rendered = render_svg_to_pixmap(markup, target_w, target_h)
            .unwrap_or_else(|| Pixmap::new(1, 1).expect("1x1 fallback pixmap"));
        if let Ok(mut cache) = self.svgs.lock() {
            if cache.len() >= 256 {
                cache.clear();
            }
            cache.insert(key, rendered.clone());
        }
        rendered
    }

    pub fn cached_svg_count(&self) -> usize {
        self.svgs.lock().map(|c| c.len()).unwrap_or(0)
    }

    pub fn decode_and_insert(&mut self, key: String, bytes: &[u8]) -> Option<(f32, f32)> {
        // Support inline SVG files delivered via `<img src="...svg">` as well!
        if bytes.starts_with(b"<svg") || bytes.starts_with(b"<?xml") {
            let markup = String::from_utf8_lossy(bytes);
            if let Some(pm) = render_svg_to_pixmap(&markup, 256, 256) {
                let sz = (pm.width() as f32, pm.height() as f32);
                self.images.insert(key, pm);
                return Some(sz);
            }
        }
        let img = image::load_from_memory(bytes).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return None;
        }
        let mut pm = Pixmap::new(w, h)?;
        let dst = pm.data_mut();
        for (i, px) in img.pixels().enumerate() {
            let [r, g, b, a] = px.0;
            // Premultiply RGBA for tiny-skia!
            let af = a as f32 / 255.0;
            dst[i * 4] = (r as f32 * af).round() as u8;
            dst[i * 4 + 1] = (g as f32 * af).round() as u8;
            dst[i * 4 + 2] = (b as f32 * af).round() as u8;
            dst[i * 4 + 3] = a;
        }
        self.images.insert(key, pm);
        Some((w as f32, h as f32))
    }
}

fn normalize_svg_xml(svg_markup: &str) -> String {
    let mut xml = svg_markup.trim().to_string();
    // Restore case-sensitive SVG XML attributes lowercased by HTML5 parsing!
    for (low, camel) in [
        (" viewbox=", " viewBox="),
        (" preserveaspectratio=", " preserveAspectRatio="),
        (" gradientunits=", " gradientUnits="),
        (" gradienttransform=", " gradientTransform="),
        (" patternunits=", " patternUnits="),
        (" clippathunits=", " clipPathUnits="),
        (" spreadmethod=", " spreadMethod="),
        (" lineargradient", " linearGradient"),
        (" radialgradient", " radialGradient"),
        (" clippath", " clipPath"),
    ] {
        if xml.contains(low) {
            xml = xml.replace(low, camel);
        }
    }
    if !xml.contains("xmlns=")
        && let Some(pos) = xml.find("<svg")
    {
        xml.insert_str(pos + 4, r#" xmlns="http://www.w3.org/2000/svg""#);
    }
    xml
}

/// Parses and rasterizes an `<svg>...</svg>` fragment using real `resvg` + `usvg`!
pub fn render_svg_to_pixmap(svg_markup: &str, max_w: u32, max_h: u32) -> Option<Pixmap> {
    let xml = normalize_svg_xml(svg_markup);
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&xml, &opts).ok()?;
    let sz = tree.size();
    let sw = sz.width().max(1.0);
    let sh = sz.height().max(1.0);
    let target_w = max_w.clamp(1, 1024) as f32;
    let target_h = max_h.clamp(1, 1024) as f32;
    let scale = (target_w / sw).min(target_h / sh);
    let pw = (sw * scale).ceil().max(1.0) as u32;
    let ph = (sh * scale).ceil().max(1.0) as u32;
    let mut pm = Pixmap::new(pw, ph)?;
    let tf = Transform::from_scale(scale, scale);
    resvg::render(&tree, tf, &mut pm.as_mut());
    Some(pm)
}

/// Queries the intrinsic size of an `<svg>` element via `resvg::usvg`.
pub fn measure_svg_intrinsic(svg_markup: &str) -> Option<(f32, f32)> {
    let xml = normalize_svg_xml(svg_markup);
    let open_tag = xml.split('>').next().unwrap_or("");
    let has_explicit_dim = open_tag.contains(" width=") || open_tag.contains(" height=");
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&xml, &opts).ok()?;
    let sz = tree.size();
    if sz.width() > 0.5 && sz.height() > 0.5 {
        // Material Symbols / icon SVGs with large coordinate viewBoxes (e.g. 960x960) and no width/height
        // default to standard 24x24 CSS icon size unless styled otherwise!
        if !has_explicit_dim && (sz.width() >= 400.0 || sz.height() >= 400.0) {
            return Some((24.0, 24.0));
        }
        Some((sz.width(), sz.height()))
    } else {
        None
    }
}

type GlyphKey = (char, u16, bool, bool);
type RasterizedGlyph = (fontdue::Metrics, Vec<u8>);

/// Cached rasterized TrueType glyphs for high-speed software compositing.
#[derive(Default)]
pub struct GlyphCache {
    glyphs: HashMap<GlyphKey, RasterizedGlyph>,
}

impl GlyphCache {
    pub fn get<'a>(
        &'a mut self,
        fonts: &FontStore,
        ch: char,
        px: f32,
        bold: bool,
        mono: bool,
    ) -> &'a (fontdue::Metrics, Vec<u8>) {
        let key = (ch, (px.clamp(8.0, 96.0) * 2.0).round() as u16, bold, mono);
        self.glyphs.entry(key).or_insert_with(|| {
            let font = fonts.select(bold, mono);
            font.rasterize(ch, px.clamp(8.0, 96.0))
        })
    }
}

pub fn sk_color(c: Color, opacity: f32) -> tiny_skia::Color {
    let a = ((c.a as f32 / 255.0) * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    tiny_skia::Color::from_rgba(
        c.r as f32 / 255.0,
        c.g as f32 / 255.0,
        c.b as f32 / 255.0,
        a,
    )
    .unwrap_or(tiny_skia::Color::TRANSPARENT)
}

pub fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<SkPath> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
    let mut pb = PathBuilder::new();
    if r <= 0.25 {
        pb.push_rect(tiny_skia::Rect::from_xywh(x, y, w, h)?);
        return pb.finish();
    }
    let k = r * 0.552_284_8;
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

#[allow(clippy::too_many_arguments)]
pub fn fill_rounded_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    color: Color,
    opacity: f32,
    clip: Option<&Mask>,
) {
    if color.a == 0 || opacity <= 0.001 || w <= 0.0 || h <= 0.0 {
        return;
    }
    if let Some(path) = rounded_rect_path(x, y, w, h, radius) {
        let mut paint = Paint::default();
        paint.set_color(sk_color(color, opacity));
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), clip);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn stroke_rounded_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    stroke_w: f32,
    color: Color,
    opacity: f32,
    clip: Option<&Mask>,
) {
    if color.a == 0 || stroke_w <= 0.05 || opacity <= 0.001 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let inset = stroke_w * 0.5;
    if let Some(path) = rounded_rect_path(
        x + inset,
        y + inset,
        (w - stroke_w).max(0.5),
        (h - stroke_w).max(0.5),
        (radius - inset).max(0.0),
    ) {
        let mut paint = Paint::default();
        paint.set_color(sk_color(color, opacity));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_w,
            ..Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, Transform::identity(), clip);
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_gradient(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    bg: &BackgroundImage,
    opacity: f32,
    clip: Option<&Mask>,
) {
    let Some(path) = rounded_rect_path(x, y, w, h, radius) else {
        return;
    };
    let build_stops = |stops: &[GradientStop]| -> Vec<SkStop> {
        let n = stops.len().max(2);
        stops
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let p = s.pos.unwrap_or_else(|| i as f32 / (n - 1) as f32);
                SkStop::new(p.clamp(0.0, 1.0), sk_color(s.color, opacity))
            })
            .collect()
    };

    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };

    match bg {
        BackgroundImage::LinearGradient { angle_deg, stops } => {
            let rad = (angle_deg - 90.0).to_radians();
            let dx = rad.cos();
            let dy = rad.sin();
            let cx = x + w * 0.5;
            let cy = y + h * 0.5;
            let half = (w.abs() * dx.abs() + h.abs() * dy.abs()) * 0.5;
            let p0 = Point::from_xy(cx - dx * half, cy - dy * half);
            let p1 = Point::from_xy(cx + dx * half, cy + dy * half);
            if let Some(sh) = LinearGradient::new(p0, p1, build_stops(stops), SpreadMode::Pad, Transform::identity()) {
                paint.shader = sh;
                pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), clip);
            }
        }
        BackgroundImage::RadialGradient { stops } => {
            let cx = x + w * 0.5;
            let cy = y + h * 0.5;
            let r = w.max(h) * 0.55;
            let c = Point::from_xy(cx, cy);
            if let Some(sh) = RadialGradient::new(c, c, r.max(1.0), build_stops(stops), SpreadMode::Pad, Transform::identity()) {
                paint.shader = sh;
                pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), clip);
            }
        }
        BackgroundImage::None => {}
    }
}

fn draw_box_shadow(
    pm: &mut Pixmap,
    r: Rect,
    radius: f32,
    shadow: BoxShadow,
    opacity: f32,
    clip: Option<&Mask>,
) {
    let steps = if shadow.blur > 2.0 { 4 } else { 1 };
    for i in 0..steps {
        let t = (i + 1) as f32 / steps as f32;
        let expand = shadow.spread + shadow.blur * t * 0.55;
        let step_alpha = (1.0 / steps as f32) * (1.15 - t * 0.55) * opacity;
        fill_rounded_rect(
            pm,
            r.x + shadow.offset_x - expand * 0.5,
            r.y + shadow.offset_y - expand * 0.5,
            r.w + expand,
            r.h + expand,
            radius + expand * 0.35,
            shadow.color,
            step_alpha,
            clip,
        );
    }
}

/// Renders crisp TrueType text directly into a `tiny_skia::Pixmap` with clipping & alpha blending.
#[allow(clippy::too_many_arguments)]
pub fn draw_text_on_pixmap(
    pm: &mut Pixmap,
    fonts: &FontStore,
    cache: &mut GlyphCache,
    text: &str,
    x: f32,
    y: f32,
    font_size: f32,
    color: Color,
    opacity: f32,
    bold: bool,
    mono: bool,
    clip_rect: Option<Rect>,
) {
    if text.is_empty() || color.a == 0 || opacity <= 0.001 {
        return;
    }
    let (ascent, _) = fonts.line_metrics(font_size, bold, mono);
    let baseline_y = y + ascent;
    let pw = pm.width() as i32;
    let ph = pm.height() as i32;
    let alpha_scale = (color.a as f32 / 255.0) * opacity.clamp(0.0, 1.0);
    let sr = color.r as f32;
    let sg = color.g as f32;
    let sb = color.b as f32;

    let mut pen_x = x;
    let data = pm.data_mut();

    for ch in text.chars() {
        let (metrics, bitmap) = cache.get(fonts, ch, font_size, bold, mono);
        let gx0 = (pen_x + metrics.xmin as f32).round() as i32;
        let gy0 = (baseline_y - metrics.height as f32 - metrics.ymin as f32).round() as i32;
        let gw = metrics.width as i32;
        let gh = metrics.height as i32;

        if gw > 0 && gh > 0 {
            for row in 0..gh {
                let py = gy0 + row;
                if py < 0 || py >= ph {
                    continue;
                }
                if let Some(cr) = clip_rect
                    && ((py as f32) < cr.y || (py as f32) > cr.y + cr.h)
                {
                    continue;
                }
                for col in 0..gw {
                    let px = gx0 + col;
                    if px < 0 || px >= pw {
                        continue;
                    }
                    if let Some(cr) = clip_rect
                        && ((px as f32) < cr.x || (px as f32) > cr.x + cr.w)
                    {
                        continue;
                    }
                    let cov = bitmap[(row * gw + col) as usize];
                    if cov == 0 {
                        continue;
                    }
                    let sa = (cov as f32 / 255.0) * alpha_scale;
                    let idx = ((py * pw + px) * 4) as usize;
                    // Source-over blending on premultiplied RGBA pixmap
                    let inv = 1.0 - sa;
                    let dr = data[idx] as f32;
                    let dg = data[idx + 1] as f32;
                    let db = data[idx + 2] as f32;
                    let da = data[idx + 3] as f32;
                    data[idx] = (sr * sa + dr * inv).min(255.0) as u8;
                    data[idx + 1] = (sg * sa + dg * inv).min(255.0) as u8;
                    data[idx + 2] = (sb * sa + db * inv).min(255.0) as u8;
                    data[idx + 3] = (255.0 * sa + da * inv).min(255.0) as u8;
                }
            }
        }
        pen_x += metrics.advance_width;
    }
}

fn build_clip_mask(w: u32, h: u32, rect: Rect) -> Option<Mask> {
    let mut mask = Mask::new(w, h)?;
    let path = rounded_rect_path(rect.x, rect.y, rect.w, rect.h, 0.0)?;
    mask.fill_path(&path, FillRule::Winding, false, Transform::identity());
    Some(mask)
}

/// Renders a laid-out web page (`LayoutTree`) into a crisp `tiny_skia::Pixmap` (`width × height`)
/// at scroll offset `scroll_y`!
pub fn paint_page(
    layout: &LayoutTree,
    fonts: &FontStore,
    assets: &DecodedAssetCache,
    width: u32,
    height: u32,
    scroll_y: f32,
) -> Pixmap {
    let mut pm = Pixmap::new(width.max(1), height.max(1)).expect("allocate page pixmap");
    // CSS Backgrounds Level 3: propagate <body> canvas background if present, else pure #FFFFFF!
    let canvas_bg = layout
        .boxes
        .iter()
        .find(|b| b.tag == "body" && b.style.background_color.a > 0)
        .or_else(|| layout.boxes.iter().find(|b| b.tag == "html" && b.style.background_color.a > 0))
        .map(|b| sk_color(b.style.background_color, 1.0))
        .unwrap_or(tiny_skia::Color::WHITE);
    pm.fill(canvas_bg);

    let mut glyphs = GlyphCache::default();

    // Build sorted Display List honoring `(z_index, tree_order)`!
    let mut sorted: Vec<&LayoutBox> = layout.boxes.iter().collect();
    sorted.sort_by(|a, b| {
        a.z_index
            .cmp(&b.z_index)
            .then_with(|| a.tree_order.cmp(&b.tree_order))
    });

    let vp_h = height as f32;

    for bx in sorted {
        if bx.style.visibility_hidden || bx.style.opacity <= 0.001 {
            continue;
        }
        let shifted = Rect {
            x: bx.rect.x,
            y: bx.rect.y - scroll_y,
            w: bx.rect.w,
            h: bx.rect.h,
        };
        // Viewport culling for super fast rendering on long pages like Wikipedia!
        if shifted.y + shifted.h < -32.0 || shifted.y > vp_h + 32.0 {
            continue;
        }

        let shifted_clip = bx.clip_rect.map(|c| Rect {
            x: c.x,
            y: c.y - scroll_y,
            w: c.w,
            h: c.h,
        });
        let clip_mask = shifted_clip.and_then(|cr| build_clip_mask(width, height, cr));
        let cm = clip_mask.as_ref();
        let st = &bx.style;

        // 1. Box Shadow
        if let Some(sh) = st.box_shadow {
            draw_box_shadow(&mut pm, shifted, st.border_radius, sh, st.opacity, cm);
        }

        // 2. Background Color & Gradients
        if st.background_color.a > 0 {
            fill_rounded_rect(
                &mut pm,
                shifted.x,
                shifted.y,
                shifted.w,
                shifted.h,
                st.border_radius,
                st.background_color,
                st.opacity,
                cm,
            );
        }
        if !matches!(st.background_image, BackgroundImage::None) {
            fill_gradient(
                &mut pm,
                shifted.x,
                shifted.y,
                shifted.w,
                shifted.h,
                st.border_radius,
                &st.background_image,
                st.opacity,
                cm,
            );
        }

        // 3. Borders (uniform or per-side)
        let bw = st
            .border_top_width
            .max(st.border_right_width)
            .max(st.border_bottom_width)
            .max(st.border_left_width);
        if bw > 0.05 {
            if (st.border_top_width - st.border_bottom_width).abs() < 0.1
                && (st.border_left_width - st.border_right_width).abs() < 0.1
                && (st.border_top_width - st.border_left_width).abs() < 0.1
            {
                stroke_rounded_rect(
                    &mut pm,
                    shifted.x,
                    shifted.y,
                    shifted.w,
                    shifted.h,
                    st.border_radius,
                    bw,
                    st.border_color,
                    st.opacity,
                    cm,
                );
            } else {
                if st.border_top_width > 0.05 {
                    fill_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, st.border_top_width, 0.0, st.border_color, st.opacity, cm);
                }
                if st.border_bottom_width > 0.05 {
                    fill_rounded_rect(&mut pm, shifted.x, shifted.y + shifted.h - st.border_bottom_width, shifted.w, st.border_bottom_width, 0.0, st.border_color, st.opacity, cm);
                }
                if st.border_left_width > 0.05 {
                    fill_rounded_rect(&mut pm, shifted.x, shifted.y, st.border_left_width, shifted.h, 0.0, st.border_color, st.opacity, cm);
                }
                if st.border_right_width > 0.05 {
                    fill_rounded_rect(&mut pm, shifted.x + shifted.w - st.border_right_width, shifted.y, st.border_right_width, shifted.h, 0.0, st.border_color, st.opacity, cm);
                }
            }
        }

        // 4. Payload Rendering (Text, Image, SVG, Input, Button, HR)
        match &bx.kind {
            BoxKind::Container => {}
            BoxKind::Hr => {
                let c = if st.background_color.a > 0 {
                    st.background_color
                } else {
                    Color::rgb(203, 213, 225)
                };
                fill_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h.max(1.0), 0.0, c, st.opacity, cm);
            }
            BoxKind::InlineText(spans) => {
                for sp in spans {
                    let sy = sp.y - scroll_y;
                    if sy + sp.h < -16.0 || sy > vp_h + 16.0 {
                        continue;
                    }
                    if sp.bg_color.a > 0 {
                        fill_rounded_rect(&mut pm, sp.x, sy, sp.w, sp.h, 2.0, sp.bg_color, st.opacity, cm);
                    }
                    draw_text_on_pixmap(
                        &mut pm,
                        fonts,
                        &mut glyphs,
                        &sp.text,
                        sp.x,
                        sy,
                        sp.font_size,
                        sp.color,
                        st.opacity,
                        sp.bold,
                        sp.mono,
                        shifted_clip,
                    );
                    if sp.underline {
                        let (ascent, _) = fonts.line_metrics(sp.font_size, sp.bold, sp.mono);
                        fill_rounded_rect(
                            &mut pm,
                            sp.x,
                            sy + ascent + 2.0,
                            sp.w,
                            1.0,
                            0.0,
                            sp.color,
                            st.opacity * 0.85,
                            cm,
                        );
                    }
                    if sp.line_through {
                        fill_rounded_rect(
                            &mut pm,
                            sp.x,
                            sy + sp.h * 0.48,
                            sp.w,
                            1.0,
                            0.0,
                            sp.color,
                            st.opacity,
                            cm,
                        );
                    }
                }
            }
            BoxKind::Image { src } => {
                if let Some(img_pm) = assets.images.get(src) {
                    let sx = shifted.w / img_pm.width().max(1) as f32;
                    let sy = shifted.h / img_pm.height().max(1) as f32;
                    let tf = Transform::from_scale(sx, sy).post_translate(shifted.x, shifted.y);
                    let paint = PixmapPaint {
                        opacity: st.opacity,
                        quality: FilterQuality::Bilinear,
                        ..PixmapPaint::default()
                    };
                    pm.draw_pixmap(0, 0, img_pm.as_ref(), &paint, tf, cm);
                } else if shifted.w >= 12.0 && shifted.h >= 12.0 {
                    fill_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, 4.0, Color::rgb(241, 245, 249), st.opacity, cm);
                    stroke_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, 4.0, 1.0, Color::rgb(203, 213, 225), st.opacity, cm);
                }
            }
            BoxKind::Svg { markup } => {
                let target_w = shifted.w.ceil().clamp(8.0, 960.0) as u32;
                let target_h = shifted.h.ceil().clamp(8.0, 640.0) as u32;
                let entry = assets.get_or_render_svg(markup, target_w, target_h);
                if entry.width() > 1 || entry.height() > 1 {
                    let sx = shifted.w / entry.width() as f32;
                    let sy = shifted.h / entry.height() as f32;
                    let tf = Transform::from_scale(sx, sy).post_translate(shifted.x, shifted.y);
                    let paint = PixmapPaint {
                        opacity: st.opacity,
                        quality: FilterQuality::Bilinear,
                        ..PixmapPaint::default()
                    };
                    pm.draw_pixmap(0, 0, entry.as_ref(), &paint, tf, cm);
                }
            }
            BoxKind::Input {
                input_type,
                value,
                placeholder,
                focused,
                checked,
            } => {
                let rad = st.border_radius.max(4.0);
                if input_type == "checkbox" || input_type == "radio" {
                    let r = if input_type == "radio" { shifted.w * 0.5 } else { 3.0 };
                    let fill_c = if *checked { Color::rgb(14, 165, 233) } else { Color::WHITE };
                    fill_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, r, fill_c, st.opacity, cm);
                    stroke_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, r, 1.5, Color::rgb(100, 116, 139), st.opacity, cm);
                } else {
                    let bg = if st.background_color.a > 0 { st.background_color } else { Color::WHITE };
                    fill_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, rad, bg, st.opacity, cm);
                    let bc = if *focused { Color::rgb(14, 165, 233) } else { Color::rgb(148, 163, 184) };
                    stroke_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, rad, if *focused { 2.0 } else { 1.0 }, bc, st.opacity, cm);
                    let display_txt = if !value.is_empty() { value } else { placeholder };
                    let txt_color = if !value.is_empty() { st.color } else { Color::rgb(148, 163, 184) };
                    let inner_clip = Rect {
                        x: shifted.x + 8.0,
                        y: shifted.y,
                        w: (shifted.w - 16.0).max(4.0),
                        h: shifted.h,
                    };
                    draw_text_on_pixmap(
                        &mut pm,
                        fonts,
                        &mut glyphs,
                        display_txt,
                        shifted.x + 10.0,
                        shifted.y + (shifted.h - st.font_size * 1.2).max(2.0) * 0.5,
                        st.font_size,
                        txt_color,
                        st.opacity,
                        false,
                        false,
                        Some(inner_clip),
                    );
                }
            }
            BoxKind::Button { label } => {
                let rad = st.border_radius.max(6.0);
                if st.background_color.a == 0 && matches!(st.background_image, BackgroundImage::None) {
                    fill_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, rad, Color::rgb(241, 245, 249), st.opacity, cm);
                    stroke_rounded_rect(&mut pm, shifted.x, shifted.y, shifted.w, shifted.h, rad, 1.0, Color::rgb(203, 213, 225), st.opacity, cm);
                }
                let bold = st.font_weight >= 600;
                let tw = fonts.measure_text(label, st.font_size, bold, false);
                let tx = shifted.x + (shifted.w - tw).max(4.0) * 0.5;
                let ty = shifted.y + (shifted.h - st.font_size * 1.2).max(2.0) * 0.5;
                draw_text_on_pixmap(
                    &mut pm,
                    fonts,
                    &mut glyphs,
                    label,
                    tx,
                    ty,
                    st.font_size,
                    st.color,
                    st.opacity,
                    bold,
                    false,
                    shifted_clip,
                );
            }
        }
    }

    pm
}

pub fn save_pixmap_png(pm: &Pixmap, path: impl AsRef<Path>) -> Result<(), String> {
    pm.save_png(path).map_err(|e| format!("save_png failed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_asset_cache_persists_rasterized_svgs_across_frames() {
        let assets = DecodedAssetCache::default();
        let svg = r##"<svg width="32" height="32" viewBox="0 0 32 32"><rect width="32" height="32" fill="#0ea5e9"/></svg>"##;
        assert_eq!(assets.cached_svg_count(), 0);
        let pm1 = assets.get_or_render_svg(svg, 32, 32);
        assert_eq!(pm1.width(), 32);
        assert_eq!(assets.cached_svg_count(), 1);
        let pm2 = assets.get_or_render_svg(svg, 32, 32);
        assert_eq!(pm2.width(), 32);
        assert_eq!(assets.cached_svg_count(), 1);
        // Different target size caches a separate entry
        let pm3 = assets.get_or_render_svg(svg, 64, 64);
        assert_eq!(pm3.width(), 64);
        assert_eq!(assets.cached_svg_count(), 2);
    }
}
