// SPDX-License-Identifier: GPL-3.0-only

//! Live Search JSON parser & clean, ad-free Ladybird-style Search Engine Results Page (SERP) HTML generator.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchResultItem {
    pub title: String,
    pub url: String,
    pub domain: String,
    pub snippet: String,
}

/// Minimal zero-dependency JSON parser for `/api/v1/atlas/search` response:
/// `{"ok":true,"query":"...","engine":"DuckDuckGo","results":[{"title":"...","url":"...","domain":"...","snippet":"..."}]}`
pub fn parse_search_json(json: &str) -> (String, String, Vec<SearchResultItem>) {
    let query = extract_json_str(json, "query").unwrap_or_default();
    let engine = extract_json_str(json, "engine").unwrap_or_else(|| String::from("DuckDuckGo"));
    let mut items = Vec::new();

    if let Some(arr_start) = json.find("\"results\"")
        && let Some(bracket) = json[arr_start..].find('[')
    {
        let slice = &json[arr_start + bracket + 1..];
        let mut i = 0usize;
        let b = slice.as_bytes();
        while i < b.len() {
            if b[i] == b'{' {
                let obj_start = i;
                let mut depth = 0i32;
                let mut in_str = false;
                let mut esc = false;
                while i < b.len() {
                    let c = b[i];
                    if in_str {
                        if esc {
                            esc = false;
                        } else if c == b'\\' {
                            esc = true;
                        } else if c == b'"' {
                            in_str = false;
                        }
                    } else if c == b'"' {
                        in_str = true;
                    } else if c == b'{' {
                        depth += 1;
                    } else if c == b'}' {
                        depth -= 1;
                        if depth == 0 {
                            let obj = &slice[obj_start..=i];
                            let title = extract_json_str(obj, "title").unwrap_or_default();
                            let url = extract_json_str(obj, "url").unwrap_or_default();
                            let domain = extract_json_str(obj, "domain").unwrap_or_default();
                            let snippet = extract_json_str(obj, "snippet").unwrap_or_default();
                            if !title.is_empty() && !url.is_empty() {
                                items.push(SearchResultItem {
                                    title,
                                    url,
                                    domain,
                                    snippet,
                                });
                            }
                            break;
                        }
                    }
                    i += 1;
                }
            } else if b[i] == b']' {
                break;
            }
            i += 1;
        }
    }

    (query, engine, items)
}

fn extract_json_str(obj: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let pos = obj.find(&needle)?;
    let after = &obj[pos + needle.len()..];
    let colon = after.find(':')?;
    let val_start = after[colon + 1..].find('"')?;
    let rest = &after[colon + 1 + val_start + 1..];
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        if c == '"' {
            return Some(out);
        }
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('n') => out.push(' '),
                Some('r') => {}
                Some('t') => out.push(' '),
                Some('u') => {
                    let mut hex = String::new();
                    for _ in 0..4 {
                        if let Some(h) = chars.next() {
                            hex.push(h);
                        }
                    }
                    if let Ok(cp) = u32::from_str_radix(&hex, 16) {
                        if (0xD800..=0xDBFF).contains(&cp) {
                            // Handle UTF-16 surrogate pair (`\uD83D\uDE80`) cleanly
                            let mut clone_it = chars.clone();
                            if clone_it.next() == Some('\\') && clone_it.next() == Some('u') {
                                let mut lo_hex = String::new();
                                for _ in 0..4 {
                                    if let Some(h) = clone_it.next() {
                                        lo_hex.push(h);
                                    }
                                }
                                if let Ok(lo) = u32::from_str_radix(&lo_hex, 16)
                                    && (0xDC00..=0xDFFF).contains(&lo)
                                {
                                    chars = clone_it;
                                    let combined = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    if let Some(uc) = char::from_u32(combined) {
                                        out.push(uc);
                                    }
                                }
                            }
                        } else if let Some(uc) = char::from_u32(cp) {
                            out.push(uc);
                        }
                    }
                }
                Some(o) => out.push(o),
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    None
}

fn esc_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Builds a crisp, fast, zero-ad native HTML5+CSS3 search results page rendered directly by `atlas-web`.
pub fn build_search_page_html(
    query: &str,
    engine: &str,
    results: &[SearchResultItem],
    dark_mode: bool,
) -> String {
    build_search_page_html_localized(query, engine, results, dark_mode, false)
}

/// Localized SERP builder (`turkish = false` -> clean English default, `turkish = true` -> Turkish).
pub fn build_search_page_html_localized(
    query: &str,
    engine: &str,
    results: &[SearchResultItem],
    dark_mode: bool,
    turkish: bool,
) -> String {
    let (bg, card_bg, border, ink, sub, link_col, dom_col) = if dark_mode {
        ("#0F172A", "#1E293B", "#334155", "#F8FAFC", "#CBD5E1", "#60A5FA", "#34D399")
    } else {
        ("#FFFFFF", "#F8FAFC", "#E2E8F0", "#0F172A", "#475569", "#1D4ED8", "#047857")
    };

    let q_esc = esc_html(query);
    let e_esc = esc_html(engine);
    let mut cards = String::new();
    if results.is_empty() {
        if turkish {
            cards.push_str(&format!(
                "<div class=\"card\"><h3>Sonuç bulunamadı: \"{q_esc}\"</h3><p>Farklı bir anahtar kelime deneyin veya doğrudan bir web adresi (ör. google.com) yazın.</p></div>"
            ));
        } else {
            cards.push_str(&format!(
                "<div class=\"card\"><h3>No results found for \"{q_esc}\"</h3><p>Try different keywords or enter a direct web address (e.g. google.com, wikipedia.org).</p></div>"
            ));
        }
    } else {
        for item in results {
            let t = esc_html(&item.title);
            let u = esc_html(&item.url);
            let d = esc_html(&item.domain);
            let sn = esc_html(&item.snippet);
            cards.push_str(&format!(
                "<article class=\"res\"><div class=\"dom\">{d}</div><a class=\"title\" href=\"{u}\">{t}</a><p class=\"snip\">{sn}</p></article>"
            ));
        }
    }
    let meta_line = if turkish {
        format!("{e_esc} · {} sonuç · Reklamsız canlı arama", results.len())
    } else {
        format!("{e_esc} · {} results · Ad-free live search", results.len())
    };

    format!(
        "<!doctype html><html><head><title>{q_esc} — Atlas Search</title><style>\
        body {{ background: {bg}; color: {ink}; margin: 0; padding: 0; }}\
        .top {{ background: {card_bg}; border-bottom: 1px solid {border}; padding: 18px 28px; }}\
        .wrap {{ max-width: 780px; margin: 0 auto; }}\
        .meta {{ font-size: 12px; color: {sub}; margin-top: 6px; }}\
        .list {{ max-width: 780px; margin: 0 auto; padding: 20px 28px 40px 28px; }}\
        .res {{ padding: 14px 0; border-bottom: 1px solid {border}; }}\
        .dom {{ font-size: 12px; color: {dom_col}; margin-bottom: 4px; }}\
        .title {{ font-size: 18px; font-weight: 700; color: {link_col}; display: block; margin-bottom: 5px; }}\
        .snip {{ font-size: 13px; color: {sub}; margin: 0; line-height: 1.5; }}\
        .card {{ background: {card_bg}; border: 1px solid {border}; border-radius: 12px; padding: 20px; }}\
        </style></head><body>\
        <header class=\"top\"><div class=\"wrap\">\
        <h2 style=\"margin:0; font-size:20px; font-weight:700;\">{q_esc}</h2>\
        <div class=\"meta\">{meta_line}</div>\
        </div></header>\
        <main class=\"list\">{cards}</main>\
        </body></html>"
    )
}
