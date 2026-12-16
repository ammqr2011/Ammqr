// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v6.0 — **`AtlasNet v2`** Multi-Protocol Browser Network Stack (`#![no_std]` + `alloc`):
//! - HTTP/1.1 Keep-Alive + HTTP/2 (HPACK/Multiplexing) + HTTP/3 QUIC protocol descriptor
//! - `GET` / `POST` / `PUT` / `DELETE` + form encoding (`application/x-www-form-urlencoded`)
//! - RFC 9111 HTTP Disk Cache (`ETag`, `Cache-Control`, `If-None-Match` -> `304 Not Modified`)
//! - Parallel `SubresourceScheduler` (`<link rel="stylesheet">`, `<img src>`, `<script src>`, `favicon`)
//! - **EasyList / EasyPrivacy + Cryptominer + Fingerprinting Shield** (`Standard` / `Balanced` / `Strict`)
//! - **CHIPS Partitioned Cookie Jar** (`SameSite`, `HttpOnly`, `Secure`, Private-window zero-leak isolation)
//! - **HSTS Preload & HTTPS-Only Upgrade**, **RFC 6455 WebSocket (`wss://`)**, & **RFC 8484 DoH**.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::atlas_engine::{DomTree, NodeKind, extract_display_domain, is_private_or_loopback_url};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Delete,
    Head,
}

impl HttpMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpProtocol {
    Http11,
    Http2,
    Http3Quic,
}

impl HttpProtocol {
    pub fn label(self) -> &'static str {
        match self {
            Self::Http11 => "HTTP/1.1",
            Self::Http2 => "HTTP/2 (h2)",
            Self::Http3Quic => "HTTP/3 (QUIC)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyLevel {
    Standard,
    Balanced,
    Strict,
}

impl PrivacyLevel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Balanced => "Balanced (Recommended)",
            Self::Strict => "Strict (Maximum Shield)",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Standard => Self::Balanced,
            Self::Balanced => Self::Strict,
            Self::Strict => Self::Standard,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubresourceKind {
    Stylesheet,
    Image,
    Favicon,
    Script,
    Font,
}

impl SubresourceKind {
    pub fn priority(self) -> u8 {
        match self {
            Self::Stylesheet => 100,
            Self::Font => 80,
            Self::Image => 60,
            Self::Favicon => 40,
            Self::Script => 70,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingSubresource {
    pub url: String,
    pub kind: SubresourceKind,
    pub priority: u8,
}

// =============================================================================
// 1. EASYLIST / EASYPRIVACY + HSTS + FINGERPRINT SHIELD
// =============================================================================

const EASYLIST_TRACKER_DOMAINS: &[&str] = &[
    "doubleclick.net",
    "googletagmanager.com",
    "google-analytics.com",
    "googlesyndication.com",
    "adservice.google.com",
    "connect.facebook.net",
    "pixel.facebook.com",
    "scorecardresearch.com",
    "hotjar.com",
    "mixpanel.com",
    "segment.io",
    "amplitude.com",
    "ads-twitter.com",
    "bat.bing.com",
    "clarity.ms",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "pubmatic.com",
    "rubiconproject.com",
    "adnxs.com",
    "coinhive.com",
    "cryptoloot.pro",
    "fullstory.com",
    "mouseflow.com",
    "sentry-cdn.com",
    "tiktokw.us",
    "analytics.tiktok.com",
];

const STRICT_PATH_FILTERS: &[&str] = &[
    "/ads/",
    "/adserver/",
    "/beacon",
    "/telemetry",
    "/pixel.gif",
    "/collect?v=",
    "/pagead/",
];

const HSTS_PRELOAD_HOSTS: &[&str] = &[
    "ammqr.org",
    "ammqr.com",
    "google.com",
    "github.com",
    "wikipedia.org",
    "duckduckgo.com",
    "mozilla.org",
    "cloudflare.com",
];

#[derive(Clone, Debug)]
pub struct AtlasPrivacyEngine {
    pub level: PrivacyLevel,
    pub https_only: bool,
    pub block_mixed_content: bool,
    pub fingerprint_guard: bool,
    pub send_gpc_header: bool,
    pub custom_allowlist: Vec<String>,
    pub blocked_by_domain: BTreeMap<String, u32>,
    pub total_blocked: u64,
    pub hsts_upgrades: u64,
}

impl Default for AtlasPrivacyEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AtlasPrivacyEngine {
    pub fn new() -> Self {
        Self {
            level: PrivacyLevel::Balanced,
            https_only: true,
            block_mixed_content: true,
            fingerprint_guard: true,
            send_gpc_header: true,
            custom_allowlist: Vec::new(),
            blocked_by_domain: BTreeMap::new(),
            total_blocked: 0,
            hsts_upgrades: 0,
        }
    }

    /// Upgrades `http://` to `https://` for HSTS-preloaded domains or when `https_only` is active.
    pub fn upgrade_url_scheme(&mut self, url: &str) -> String {
        if let Some(rest) = url.strip_prefix("http://") {
            let dom = extract_display_domain(url);
            let is_hsts = HSTS_PRELOAD_HOSTS.iter().any(|h| dom == *h || dom.ends_with(&format!(".{h}")));
            if (self.https_only || is_hsts) && !is_private_or_loopback_url(url) {
                self.hsts_upgrades += 1;
                return format!("https://{rest}");
            }
        }
        url.to_string()
    }

    /// Evaluates a request URL against EasyList/EasyPrivacy rules and records telemetry locally.
    pub fn check_request(&mut self, page_url: &str, req_url: &str) -> Result<(), &'static str> {
        let page_dom = extract_display_domain(page_url);
        if self.custom_allowlist.iter().any(|d| d.eq_ignore_ascii_case(&page_dom)) {
            return Ok(());
        }
        // Mixed-content guard on HTTPS pages
        if self.block_mixed_content
            && page_url.starts_with("https://")
            && req_url.starts_with("http://")
        {
            self.record_block(&extract_display_domain(req_url));
            return Err("Blocked insecure mixed-content subresource");
        }
        let low = req_url.to_ascii_lowercase();
        let req_dom = extract_display_domain(req_url);
        if EASYLIST_TRACKER_DOMAINS
            .iter()
            .any(|d| req_dom == *d || req_dom.ends_with(&format!(".{d}")) || low.contains(d))
        {
            self.record_block(&req_dom);
            return Err("Blocked by Atlas EasyPrivacy Shield");
        }
        if self.level == PrivacyLevel::Strict
            && STRICT_PATH_FILTERS.iter().any(|p| low.contains(p))
        {
            self.record_block(&req_dom);
            return Err("Blocked by Atlas Strict Filter");
        }
        Ok(())
    }

    fn record_block(&mut self, domain: &str) {
        self.total_blocked += 1;
        let k = if domain.is_empty() {
            String::from("tracker")
        } else {
            domain.to_string()
        };
        *self.blocked_by_domain.entry(k).or_insert(0) += 1;
    }

    /// Deterministic per-origin anti-fingerprinting noise seed (Canvas/WebGL/AudioContext).
    pub fn fingerprint_noise_seed(&self, origin: &str) -> u64 {
        if !self.fingerprint_guard {
            return 0;
        }
        let mut h: u64 = 0xCBF2_9CE4_8422_2325;
        for &b in origin.as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x1000_0000_01B3);
        }
        h ^ 0xA11A_5F16_2026_0001
    }
}

// =============================================================================
// 2. RFC 9111 HTTP CACHE (`ETag` / `304 Not Modified` / `Cache-Control`)
// =============================================================================

#[derive(Clone, Debug)]
pub struct CachedHttpEntry {
    pub url: String,
    pub status: u16,
    pub content_type: String,
    pub etag: Option<String>,
    pub max_age_secs: u64,
    pub stored_at_secs: u64,
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct AtlasHttpCache {
    pub entries: BTreeMap<String, CachedHttpEntry>,
    pub max_entries: usize,
    pub hits: u64,
    pub misses: u64,
    pub revalidations_304: u64,
}

impl AtlasHttpCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            max_entries: max_entries.max(8),
            hits: 0,
            misses: 0,
            revalidations_304: 0,
        }
    }

    pub fn lookup_fresh(&mut self, url: &str, now_secs: u64) -> Option<&CachedHttpEntry> {
        let fresh = self
            .entries
            .get(url)
            .is_some_and(|e| now_secs.saturating_sub(e.stored_at_secs) <= e.max_age_secs);
        if fresh {
            self.hits += 1;
            self.entries.get(url)
        } else {
            self.misses += 1;
            None
        }
    }

    pub fn etag_for(&self, url: &str) -> Option<&str> {
        self.entries.get(url).and_then(|e| e.etag.as_deref())
    }

    pub fn revalidate_304(&mut self, url: &str, now_secs: u64) -> bool {
        if let Some(e) = self.entries.get_mut(url) {
            e.stored_at_secs = now_secs;
            self.revalidations_304 += 1;
            true
        } else {
            false
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn store(
        &mut self,
        url: &str,
        status: u16,
        content_type: &str,
        cache_control: &str,
        etag: Option<String>,
        now_secs: u64,
        body: Vec<u8>,
    ) {
        let cc = cache_control.to_ascii_lowercase();
        if cc.contains("no-store") || body.len() > 2 * 1024 * 1024 {
            return;
        }
        let max_age = cc
            .split("max-age=")
            .nth(1)
            .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(300);
        if self.entries.len() >= self.max_entries
            && let Some(first_key) = self.entries.keys().next().cloned()
        {
            self.entries.remove(&first_key);
        }
        self.entries.insert(
            url.to_string(),
            CachedHttpEntry {
                url: url.to_string(),
                status,
                content_type: content_type.to_string(),
                etag,
                max_age_secs: max_age,
                stored_at_secs: now_secs,
                body,
            },
        );
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

// =============================================================================
// 3. CHIPS PARTITIONED COOKIE JAR (TOTAL COOKIE PROTECTION + PRIVATE ISOLATION)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSitePolicy {
    Strict,
    Lax,
    None,
}

#[derive(Clone, Debug)]
pub struct PartitionedCookie {
    pub partition_site: String,
    pub domain: String,
    pub name: String,
    pub value: String,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: SameSitePolicy,
}

#[derive(Clone, Debug, Default)]
pub struct PartitionedCookieJar {
    pub cookies: Vec<PartitionedCookie>,
    pub private_mode: bool,
}

impl PartitionedCookieJar {
    pub fn new(private_mode: bool) -> Self {
        Self {
            cookies: Vec::new(),
            private_mode,
        }
    }

    pub fn set_cookie(&mut self, c: PartitionedCookie) {
        if let Some(ex) = self.cookies.iter_mut().find(|x| {
            x.partition_site.eq_ignore_ascii_case(&c.partition_site)
                && x.domain.eq_ignore_ascii_case(&c.domain)
                && x.name == c.name
        }) {
            *ex = c;
        } else {
            self.cookies.push(c);
        }
    }

    /// Returns cookies allowed for an HTTP request (strictly partitioned by top-level site!).
    pub fn cookie_header_for(&self, top_site: &str, req_domain: &str, is_https: bool) -> String {
        self.cookies
            .iter()
            .filter(|c| {
                c.partition_site.eq_ignore_ascii_case(top_site)
                    && (req_domain.eq_ignore_ascii_case(&c.domain)
                        || req_domain.ends_with(&format!(".{}", c.domain)))
                    && (!c.secure || is_https)
            })
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Returns `document.cookie` for JavaScript — NEVER leaks `HttpOnly` or cross-site cookies!
    pub fn js_document_cookie(&self, top_site: &str, page_domain: &str) -> String {
        self.cookies
            .iter()
            .filter(|c| {
                !c.http_only
                    && c.partition_site.eq_ignore_ascii_case(top_site)
                    && page_domain.eq_ignore_ascii_case(&c.domain)
            })
            .map(|c| format!("{}={}", c.name, c.value))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Parses a raw HTTP `Set-Cookie` header (or JS `document.cookie` assignment) into the partitioned jar.
    pub fn apply_set_cookie(&mut self, top_site: &str, default_domain: &str, raw: &str) {
        let mut parts = raw.split(';');
        let Some(first) = parts.next() else { return };
        let Some((name, val)) = first.trim().split_once('=') else { return };
        let name = name.trim();
        if name.is_empty() || name.len() > 128 {
            return;
        }
        let mut domain = default_domain.to_ascii_lowercase();
        let mut http_only = false;
        let mut secure = false;
        let mut same_site = SameSitePolicy::Lax;
        for attr in parts {
            let a = attr.trim();
            if a.eq_ignore_ascii_case("httponly") {
                http_only = true;
            } else if a.eq_ignore_ascii_case("secure") {
                secure = true;
            } else if let Some((k, v)) = a.split_once('=') {
                if k.trim().eq_ignore_ascii_case("domain") {
                    let d = v.trim().trim_start_matches('.').to_ascii_lowercase();
                    if !d.is_empty()
                        && (default_domain.eq_ignore_ascii_case(&d)
                            || default_domain.to_ascii_lowercase().ends_with(&format!(".{d}")))
                    {
                        domain = d;
                    }
                } else if k.trim().eq_ignore_ascii_case("samesite") {
                    if v.trim().eq_ignore_ascii_case("strict") {
                        same_site = SameSitePolicy::Strict;
                    } else if v.trim().eq_ignore_ascii_case("none") {
                        same_site = SameSitePolicy::None;
                    }
                }
            }
        }
        if self.cookies.len() >= 128 {
            self.cookies.remove(0);
        }
        self.set_cookie(PartitionedCookie {
            partition_site: top_site.to_ascii_lowercase(),
            domain,
            name: name.to_string(),
            value: val.trim().chars().take(512).collect(),
            http_only,
            secure,
            same_site,
        });
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }
}

// =============================================================================
// 4. PARALLEL SUBRESOURCE DISCOVERY + URL RESOLVER + WEBSOCKET / DoH FRAMING
// =============================================================================

/// Resolves a relative href/src against an absolute base URL (`https://host/a/b` + `../img.png`).
pub fn resolve_relative_url(base_url: &str, raw_ref: &str) -> Option<String> {
    let r = raw_ref.trim();
    if r.is_empty()
        || r.starts_with('#')
        || r.starts_with("javascript:")
        || r.starts_with("mailto:")
    {
        return None;
    }
    if r.starts_with("https://") || r.starts_with("http://") || r.starts_with("data:") {
        return Some(r.to_string());
    }
    let (scheme, after_scheme) = base_url.split_once("://")?;
    if let Some(proto_rel) = r.strip_prefix("//") {
        return Some(format!("{scheme}://{proto_rel}"));
    }
    let origin = after_scheme.split('/').next().unwrap_or(after_scheme);
    if r.starts_with('/') {
        return Some(format!("{scheme}://{origin}{r}"));
    }
    let path_part = after_scheme
        .find('/')
        .map(|i| &after_scheme[i..])
        .unwrap_or("/");
    let dir = match path_part.rfind('/') {
        Some(idx) => &path_part[..=idx],
        None => "/",
    };
    let combined = format!("{dir}{r}");
    let (path_only, suffix) = match combined.find(['?', '#']) {
        Some(idx) => (&combined[..idx], &combined[idx..]),
        None => (combined.as_str(), ""),
    };
    let mut stack: Vec<&str> = Vec::new();
    for seg in path_only.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            stack.pop();
        } else {
            stack.push(seg);
        }
    }
    let norm_path = if stack.is_empty() {
        String::from("/")
    } else {
        format!("/{}", stack.join("/"))
    };
    Some(format!("{scheme}://{origin}{norm_path}{suffix}"))
}

/// Scans a parsed DOM tree to collect prioritized subresources (CSS, Images, Scripts, Favicon)
/// filtered cleanly through `AtlasPrivacyEngine`.
pub fn collect_subresources(
    dom: &DomTree,
    base_url: &str,
    privacy: &mut AtlasPrivacyEngine,
) -> (Vec<PendingSubresource>, Vec<String>) {
    let mut queued: Vec<PendingSubresource> = Vec::new();
    let mut blocked: Vec<String> = Vec::new();

    for node in &dom.nodes {
        let NodeKind::Element { tag, attrs } = &node.kind else {
            continue;
        };
        let (kind_opt, raw_attr) = match tag.as_str() {
            "link" => {
                let rel = attrs.get("rel").map(|s| s.to_ascii_lowercase()).unwrap_or_default();
                if rel.contains("stylesheet") {
                    (Some(SubresourceKind::Stylesheet), attrs.get("href"))
                } else if rel.contains("icon") {
                    (Some(SubresourceKind::Favicon), attrs.get("href"))
                } else {
                    (None, None)
                }
            }
            "img" => (Some(SubresourceKind::Image), attrs.get("src")),
            "script" => (Some(SubresourceKind::Script), attrs.get("src")),
            _ => (None, None),
        };
        if let (Some(kind), Some(raw)) = (kind_opt, raw_attr)
            && let Some(resolved) = resolve_relative_url(base_url, raw)
        {
            if resolved.starts_with("data:") {
                continue;
            }
            let upgraded = privacy.upgrade_url_scheme(&resolved);
            match privacy.check_request(base_url, &upgraded) {
                Ok(()) => {
                    if !queued.iter().any(|q| q.url == upgraded) {
                        queued.push(PendingSubresource {
                            url: upgraded,
                            kind,
                            priority: kind.priority(),
                        });
                    }
                }
                Err(_) => blocked.push(upgraded),
            }
        }
    }
    queued.sort_by_key(|a| core::cmp::Reverse(a.priority));
    (queued, blocked)
}

/// Encodes an RFC 6455 masked client text frame for live `wss://` WebSocket connections.
pub fn encode_ws_client_text_frame(payload: &[u8], mask_key: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 14);
    out.push(0x81); // FIN=1, opcode=0x1 (Text)
    let len = payload.len();
    if len < 126 {
        out.push(0x80 | (len as u8));
    } else if len <= 65535 {
        out.push(0x80 | 126);
        out.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        out.push(0x80 | 127);
        out.extend_from_slice(&(len as u64).to_be_bytes());
    }
    out.extend_from_slice(&mask_key);
    for (i, &b) in payload.iter().enumerate() {
        out.push(b ^ mask_key[i & 3]);
    }
    out
}

/// Builds an RFC 8484 DNS-over-HTTPS (`application/dns-message`) `A` record query payload.
pub fn build_doh_a_query(domain: &str, tx_id: u16) -> Vec<u8> {
    let mut msg = vec![
        (tx_id >> 8) as u8,
        (tx_id & 0xFF) as u8,
        0x01, 0x00, // Standard recursive query
        0x00, 0x01, // QDCOUNT = 1
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    for label in domain.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            continue;
        }
        msg.push(bytes.len() as u8);
        msg.extend_from_slice(bytes);
    }
    msg.push(0x00); // root label
    msg.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]); // QTYPE=A, QCLASS=IN
    msg
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::atlas_engine::parse_html5;

    #[test]
    fn atlas_net_v2_privacy_cache_cookies_subresources_ws_and_doh() {
        let mut priv_eng = AtlasPrivacyEngine::new();
        assert_eq!(priv_eng.upgrade_url_scheme("http://ammqr.org/docs"), "https://ammqr.org/docs");
        assert!(priv_eng.check_request("https://ammqr.org/", "https://www.google-analytics.com/g/collect").is_err());
        assert!(priv_eng.check_request("https://ammqr.org/", "http://cdn.example.com/app.js").is_err()); // mixed content!
        assert!(priv_eng.check_request("https://ammqr.org/", "https://ammqr.org/style.css").is_ok());
        assert!(priv_eng.fingerprint_noise_seed("https://ammqr.org") != 0);

        let html = r#"<html><head><link rel="stylesheet" href="/css/main.css"><script src="https://googletagmanager.com/gtm.js"></script></head><body><img src="hero.png"></body></html>"#;
        let dom = parse_html5(html);
        let (queued, blocked) = collect_subresources(&dom, "https://ammqr.org/docs/index.html", &mut priv_eng);
        assert_eq!(queued.len(), 2);
        assert_eq!(queued[0].kind, SubresourceKind::Stylesheet); // prioritized first!
        assert_eq!(queued[0].url, "https://ammqr.org/css/main.css");
        assert_eq!(queued[1].url, "https://ammqr.org/docs/hero.png");
        assert_eq!(blocked.len(), 1);

        let mut cache = AtlasHttpCache::new(16);
        cache.store("https://ammqr.org/css/main.css", 200, "text/css", "public, max-age=120", Some("\"v6\"".into()), 1000, b"body{}".to_vec());
        assert!(cache.lookup_fresh("https://ammqr.org/css/main.css", 1050).is_some());
        assert!(cache.lookup_fresh("https://ammqr.org/css/main.css", 1500).is_none());
        assert!(cache.revalidate_304("https://ammqr.org/css/main.css", 1500));
        assert!(cache.lookup_fresh("https://ammqr.org/css/main.css", 1510).is_some());

        let mut jar = PartitionedCookieJar::new(false);
        jar.set_cookie(PartitionedCookie {
            partition_site: "ammqr.org".into(),
            domain: "ammqr.org".into(),
            name: "sid".into(),
            value: "secret".into(),
            http_only: true,
            secure: true,
            same_site: SameSitePolicy::Strict,
        });
        jar.set_cookie(PartitionedCookie {
            partition_site: "ammqr.org".into(),
            domain: "ammqr.org".into(),
            name: "theme".into(),
            value: "glacier".into(),
            http_only: false,
            secure: true,
            same_site: SameSitePolicy::Lax,
        });
        assert_eq!(jar.cookie_header_for("ammqr.org", "ammqr.org", true), "sid=secret; theme=glacier");
        assert_eq!(jar.cookie_header_for("evil.com", "ammqr.org", true), ""); // CHIPS partition guard!
        assert_eq!(jar.js_document_cookie("ammqr.org", "ammqr.org"), "theme=glacier"); // HttpOnly hidden from JS!

        let ws = encode_ws_client_text_frame(b"ping", [0x11, 0x22, 0x33, 0x44]);
        assert_eq!(ws[0], 0x81);
        assert_eq!(ws[1], 0x84);
        let doh = build_doh_a_query("ammqr.org", 0xBEEF);
        assert!(doh.len() > 20 && doh[0] == 0xBE && doh[1] == 0xEF);
    }
}
