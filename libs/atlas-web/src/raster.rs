// SPDX-License-Identifier: GPL-3.0-only

//! Real 2D Vector, SVG & Raster Image Engine powered by `resvg`/`usvg`, `tiny-skia`, and `image`
//! (compiles cleanly to both `wasm32-unknown-unknown` and native targets with 0 `unsafe`).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::css::Rgba;

#[cfg(all(feature = "native-raster", not(target_os = "none")))]
use std::collections::BTreeMap;
#[cfg(all(feature = "native-raster", not(target_os = "none")))]
use std::sync::{Mutex, OnceLock};

#[cfg(all(feature = "native-raster", not(target_os = "none")))]
type SvgCacheMap = BTreeMap<(u64, u32, u32), (u32, u32, Vec<u8>)>;

#[cfg(all(feature = "native-raster", not(target_os = "none")))]
fn svg_cache() -> &'static Mutex<SvgCacheMap> {
    static CACHE: OnceLock<Mutex<SvgCacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

#[cfg(all(feature = "native-raster", not(target_os = "none")))]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Restores case-sensitive SVG XML tag & attribute names and ensures `xmlns` is present.
pub fn normalize_svg_xml(svg_markup: &str) -> String {
    let mut xml = svg_markup.trim_start_matches('\u{FEFF}').trim().to_string();
    for (low, camel) in [
        (" viewbox=", " viewBox="),
        (" preserveaspectratio=", " preserveAspectRatio="),
        (" gradientunits=", " gradientUnits="),
        (" gradienttransform=", " gradientTransform="),
        (" patternunits=", " patternUnits="),
        (" patterntransform=", " patternTransform="),
        (" clippathunits=", " clipPathUnits="),
        (" spreadmethod=", " spreadMethod="),
        (" stddeviation=", " stdDeviation="),
        (" markerwidth=", " markerWidth="),
        (" markerheight=", " markerHeight="),
        (" refx=", " refX="),
        (" refy=", " refY="),
        ("<lineargradient", "<linearGradient"),
        ("</lineargradient>", "</linearGradient>"),
        ("<radialgradient", "<radialGradient"),
        ("</radialgradient>", "</radialGradient>"),
        ("<clippath", "<clipPath"),
        ("</clippath>", "</clipPath>"),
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

/// Converts `tiny-skia` premultiplied RGBA pixels into straight RGBA pixels.
#[cfg(feature = "native-raster")]
pub fn unpremultiply_pixmap_rgba(pm: &tiny_skia::Pixmap) -> Vec<u8> {
    let src = pm.data();
    let mut out = Vec::with_capacity(src.len());
    for px in src.as_chunks::<4>().0 {
        let a = px[3];
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            out.extend_from_slice(px);
        } else {
            let af = a as u32;
            let r = ((px[0] as u32 * 255 + af / 2) / af).min(255) as u8;
            let g = ((px[1] as u32 * 255 + af / 2) / af).min(255) as u8;
            let b = ((px[2] as u32 * 255 + af / 2) / af).min(255) as u8;
            out.extend_from_slice(&[r, g, b, a]);
        }
    }
    out
}

/// Rasterizes an `<svg>` XML fragment to straight RGBA pixels via `resvg` + `tiny-skia`.
#[cfg(all(feature = "native-raster", not(target_os = "none")))]
pub fn rasterize_svg_rgba(svg_markup: &str, max_w: u32, max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    let tw = max_w.clamp(1, 1024);
    let th = max_h.clamp(1, 1024);
    let key = (fnv1a_64(svg_markup.as_bytes()), tw, th);
    if let Ok(guard) = svg_cache().lock()
        && let Some(hit) = guard.get(&key)
    {
        return Some(hit.clone());
    }
    let xml = normalize_svg_xml(svg_markup);
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(&xml, &opts).ok()?;
    let sz = tree.size();
    let sw = sz.width().max(1.0);
    let sh = sz.height().max(1.0);
    let sx = (tw as f32) / sw;
    let sy = (th as f32) / sh;
    let scale = sx.min(sy).max(0.01);
    let pw = ((sw * scale) + 0.5) as u32;
    let ph = ((sh * scale) + 0.5) as u32;
    let pw = pw.clamp(1, 1024);
    let ph = ph.clamp(1, 1024);
    let mut pm = tiny_skia::Pixmap::new(pw, ph)?;
    let tf = tiny_skia::Transform::from_scale((pw as f32) / sw, (ph as f32) / sh);
    resvg::render(&tree, tf, &mut pm.as_mut());
    let rgba = unpremultiply_pixmap_rgba(&pm);
    let res = (pw, ph, rgba);
    if let Ok(mut guard) = svg_cache().lock() {
        if guard.len() >= 256 {
            guard.clear();
        }
        guard.insert(key, res.clone());
    }
    Some(res)
}

#[cfg(not(all(feature = "native-raster", not(target_os = "none"))))]
pub fn rasterize_svg_rgba(_svg_markup: &str, _max_w: u32, _max_h: u32) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/// Decodes raw SVG, PNG, JPEG, WebP, GIF, BMP, or ICO bytes into straight `(w, h, rgba)` pixels.
#[cfg(all(feature = "native-raster", not(target_os = "none")))]
pub fn decode_image_rgba(bytes: &[u8], max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.is_empty() {
        return None;
    }
    let limit = max_dim.clamp(16, 1024);
    // Sniff SVG XML (supporting leading UTF-8 BOM or whitespace or `<?xml`)
    let head_len = bytes.len().min(320);
    if let Ok(head_str) = core::str::from_utf8(&bytes[..head_len]) {
        let trimmed = head_str.trim_start_matches('\u{FEFF}').trim_start();
        if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg")) {
            let full = String::from_utf8_lossy(bytes);
            return rasterize_svg_rgba(&full, limit, limit);
        }
    } else if bytes.windows(4).take(256).any(|w| w.eq_ignore_ascii_case(b"<svg")) {
        let full = String::from_utf8_lossy(bytes);
        return rasterize_svg_rgba(&full, limit, limit);
    }

    let dyn_img = image::load_from_memory(bytes).ok()?;
    let (orig_w, orig_h) = (dyn_img.width(), dyn_img.height());
    if orig_w == 0 || orig_h == 0 {
        return None;
    }
    let resized = if orig_w > limit || orig_h > limit {
        dyn_img.resize(limit, limit, image::imageops::FilterType::Triangle)
    } else {
        dyn_img
    };
    let rgba8 = resized.to_rgba8();
    let (w, h) = rgba8.dimensions();
    Some((w, h, rgba8.into_raw()))
}

#[cfg(not(all(feature = "native-raster", not(target_os = "none"))))]
pub fn decode_image_rgba(_bytes: &[u8], _max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    None
}

/// Decodes `data:image/...` URIs (both `;base64,` and percent/UTF-8 SVG data URIs) into RGBA pixels.
#[cfg(all(feature = "native-raster", not(target_os = "none")))]
pub fn decode_data_uri_rgba(data_uri: &str, max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    let rest = data_uri.trim().strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let meta_low = meta.to_ascii_lowercase();
    if meta_low.ends_with(";base64") {
        let raw = decode_base64_clean(payload)?;
        decode_image_rgba(&raw, max_dim)
    } else {
        let decoded = percent_decode_bytes(payload);
        decode_image_rgba(&decoded, max_dim)
    }
}

#[cfg(not(all(feature = "native-raster", not(target_os = "none"))))]
pub fn decode_data_uri_rgba(_data_uri: &str, _max_dim: u32) -> Option<(u32, u32, Vec<u8>)> {
    None
}

#[cfg(all(feature = "native-raster", not(target_os = "none")))]
fn percent_decode_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

#[cfg(all(feature = "native-raster", not(target_os = "none")))]
fn decode_base64_clean(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            break;
        }
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Anti-aliased 2D vector rounded box + linear gradient + border stroke rendered via `tiny-skia`.
#[cfg(feature = "native-raster")]
#[allow(clippy::too_many_arguments)]
pub fn rasterize_aa_rounded_box(
    w: u32,
    h: u32,
    radius: f32,
    fill: Option<Rgba>,
    gradient: Option<(Rgba, Rgba, bool)>,
    border_w: f32,
    border_col: Option<Rgba>,
) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    let path = build_rounded_rect_path(0.5, 0.5, (w as f32 - 1.0).max(1.0), (h as f32 - 1.0).max(1.0), radius)?;

    if let Some((from, to, horiz)) = gradient {
        let end = if horiz {
            tiny_skia::Point::from_xy(w as f32, 0.0)
        } else {
            tiny_skia::Point::from_xy(0.0, h as f32)
        };
        let stops = alloc::vec![
            tiny_skia::GradientStop::new(0.0, tiny_skia::Color::from_rgba8(from.r, from.g, from.b, from.a)),
            tiny_skia::GradientStop::new(1.0, tiny_skia::Color::from_rgba8(to.r, to.g, to.b, to.a)),
        ];
        if let Some(shader) = tiny_skia::LinearGradient::new(
            tiny_skia::Point::from_xy(0.0, 0.0),
            end,
            stops,
            tiny_skia::SpreadMode::Pad,
            tiny_skia::Transform::identity(),
        ) {
            let paint = tiny_skia::Paint {
                shader,
                anti_alias: true,
                ..tiny_skia::Paint::default()
            };
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        }
    } else if let Some(c) = fill {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(c.r, c.g, c.b, c.a);
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
    }

    if border_w > 0.0
        && let Some(bc) = border_col
        && bc.a > 0
    {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(bc.r, bc.g, bc.b, bc.a);
        paint.anti_alias = true;
        let stroke = tiny_skia::Stroke {
            width: border_w,
            ..tiny_skia::Stroke::default()
        };
        pm.stroke_path(&path, &paint, &stroke, tiny_skia::Transform::identity(), None);
    }

    Some(unpremultiply_pixmap_rgba(&pm))
}

#[cfg(not(feature = "native-raster"))]
#[allow(clippy::too_many_arguments)]
pub fn rasterize_aa_rounded_box(
    _w: u32,
    _h: u32,
    _radius: f32,
    _fill: Option<Rgba>,
    _gradient: Option<(Rgba, Rgba, bool)>,
    _border_w: f32,
    _border_col: Option<Rgba>,
) -> Option<Vec<u8>> {
    None
}

#[cfg(feature = "native-raster")]
fn build_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let rad = r.clamp(0.0, (w.min(h) * 0.5).max(0.0));
    let mut pb = tiny_skia::PathBuilder::new();
    if rad <= 0.5 {
        let rect = tiny_skia::Rect::from_xywh(x, y, w, h)?;
        pb.push_rect(rect);
        return pb.finish();
    }
    // Cubic Bezier circle constant k = 4 * (sqrt(2) - 1) / 3
    let k = 0.552_284_8 * rad;
    let x1 = x + w;
    let y1 = y + h;
    pb.move_to(x + rad, y);
    pb.line_to(x1 - rad, y);
    pb.cubic_to(x1 - rad + k, y, x1, y + rad - k, x1, y + rad);
    pb.line_to(x1, y1 - rad);
    pb.cubic_to(x1, y1 - rad + k, x1 - rad + k, y1, x1 - rad, y1);
    pb.line_to(x + rad, y1);
    pb.cubic_to(x + rad - k, y1, x, y1 - rad + k, x, y1 - rad);
    pb.line_to(x, y + rad);
    pb.cubic_to(x, y + rad - k, x + rad - k, y, x + rad, y);
    pb.close();
    pb.finish()
}
