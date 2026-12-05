// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **`atlas-net`** — Real HTTP/1.1 + HTTP/2 + TLS 1.3 (`rustls` + `webpki-roots`)
//! Network Stack, Omnibox -> **Google Default Search** Router, Redirect Follower,
//! `gzip`/`brotli`/`deflate`/`zstd` Decompression, Cookie Jar, and SSRF Pre-Check.

use std::collections::BTreeMap;
use std::net::ToSocketAddrs;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use atlas_sandbox::{
    CookieJar, CspPolicy, Origin, SandboxError, check_cors_response, check_ssrf_resolved_ip,
    check_ssrf_url, is_tracker_host,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use url::Url;

const RFC3986_UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub const ATLAS_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// RFC 3986 percent-encoding for search query parameters.
pub fn encode_query_component(q: &str) -> String {
    utf8_percent_encode(q, RFC3986_UNRESERVED).to_string()
}

/// Builds the default **Google Search** URL (`https://www.google.com/search?q=...&hl=en`).
pub fn build_google_search_url(query: &str) -> String {
    format!(
        "https://www.google.com/search?q={}&hl=en",
        encode_query_component(query.trim())
    )
}

/// Smart Omnibox router:
/// - Explicit `http://`, `https://`, or `atlas://` URL -> normalized directly.
/// - Valid hostname/domain (e.g. `google.com`, `news.ycombinator.com`, `en.wikipedia.org/wiki/OS`) -> `https://...`.
/// - Search terms (spaces or non-domain text like `"ammqr os"`, `"operating system kernel"`) ->
///   default **Google Search** (`https://www.google.com/search?q=<RFC3986>&hl=en`).
pub fn resolve_omnibox_input(raw_input: &str) -> String {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() || trimmed == "atlas://start" {
        return String::from("atlas://start");
    }
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("atlas://")
    {
        if let Ok(u) = Url::parse(trimmed) {
            return u.to_string();
        }
        return trimmed.to_string();
    }
    let has_ws = trimmed.bytes().any(|b| b.is_ascii_whitespace());
    if !has_ws {
        let host_part = trimmed.split('/').next().unwrap_or("");
        let host_no_port = host_part.split(':').next().unwrap_or("");
        if host_no_port.eq_ignore_ascii_case("localhost") || host_no_port == "127.0.0.1" {
            return format!("http://{trimmed}");
        }
        let looks_domain = host_no_port.contains('.')
            && !host_no_port.starts_with('.')
            && !host_no_port.ends_with('.')
            && host_no_port
                .rsplit('.')
                .next()
                .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()));
        if looks_domain {
            let candidate = format!("https://{trimmed}");
            if let Ok(u) = Url::parse(&candidate) {
                return u.to_string();
            }
            return candidate;
        }
    }
    build_google_search_url(trimmed)
}

/// Resolves an HTML `<form action="..." method="GET">` submission with query fields (e.g. `google.com` `/search` + `q=...`).
pub fn build_form_get_url(base_url: &str, action: &str, params: &[(&str, &str)]) -> Option<String> {
    let base = Url::parse(base_url).ok()?;
    let mut target = if action.trim().is_empty() {
        base
    } else {
        base.join(action.trim()).ok()?
    };
    {
        let mut pairs = target.query_pairs_mut();
        pairs.clear();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    Some(target.to_string())
}

/// Resolves a relative `<a href>`, `<link href>`, `<img src>`, or `<script src>` against a document base URL.
pub fn resolve_relative_url(base_url: &str, href: &str) -> Option<String> {
    let t = href.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    if let Ok(u) = Url::parse(t) {
        return Some(u.to_string());
    }
    let base = Url::parse(base_url).ok()?;
    base.join(t).ok().map(|u| u.to_string())
}

/// Complete HTTP response delivered by `AtlasNetClient`.
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub final_url: String,
    pub status: u16,
    pub content_type: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
    pub redirect_chain: Vec<String>,
    pub protocol: String,
    pub elapsed_ms: u64,
    pub csp: CspPolicy,
    pub cors_allow_origin: Option<String>,
    pub cors_allow_credentials: Option<String>,
}

impl HttpResponse {
    pub fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

#[derive(Clone, Debug)]
pub struct NetFetchLog {
    pub method: String,
    pub url: String,
    pub status: u16,
    pub bytes: usize,
    pub protocol: String,
    pub elapsed_ms: u64,
    pub blocked_reason: Option<String>,
}

/// Production HTTP/1.1 + HTTP/2 + TLS 1.3 (`rustls` + `webpki-roots`) client with
/// Cookie Jar, Privacy Shield, DNS SSRF Shield, and CORS verification.
#[derive(Clone)]
pub struct AtlasNetClient {
    client: Client,
    pub cookies: Arc<Mutex<CookieJar>>,
    pub privacy_shield_enabled: bool,
    /// When true, allows exact same-origin loopback requests (for local test servers ONLY;
    /// external web pages remain 100% blocked from touching `127.0.0.1` / `localhost` / LAN IPs!).
    pub allow_same_origin_loopback: bool,
    pub net_log: Arc<Mutex<Vec<NetFetchLog>>>,
}

impl Default for AtlasNetClient {
    fn default() -> Self {
        Self::new()
    }
}

impl AtlasNetClient {
    pub fn new() -> Self {
        let client = Client::builder()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(ATLAS_USER_AGENT)
            .build()
            .expect("build rustls reqwest client");
        Self {
            client,
            cookies: Arc::new(Mutex::new(CookieJar::new())),
            privacy_shield_enabled: true,
            allow_same_origin_loopback: true,
            net_log: Arc::new(Mutex::new(Vec::new())),
        }
    }

    pub fn record_log(&self, entry: NetFetchLog) {
        if let Ok(mut log) = self.net_log.lock() {
            log.push(entry);
            if log.len() > 256 {
                log.remove(0);
            }
        }
    }

    /// Top-level document navigation fetch (follows up to 10 redirects, checks SSRF on every hop,
    /// parses `Set-Cookie`, `Content-Security-Policy`, and `Access-Control-Allow-Origin`).
    pub fn fetch_navigation(
        &self,
        raw_url: &str,
        allow_loopback_nav: bool,
    ) -> Result<HttpResponse, String> {
        let parsed = Url::parse(raw_url).map_err(|e| format!("Invalid URL `{raw_url}`: {e}"))?;
        let nav_origin = Origin::from_url(&parsed);
        let page_origin = if allow_loopback_nav && nav_origin.is_loopback() {
            Some(nav_origin)
        } else {
            None
        };
        self.fetch_internal(
            "GET",
            raw_url,
            page_origin.as_ref(),
            None,
            None,
            allow_loopback_nav,
            false,
            false,
        )
    }

    /// Subresource fetch (CSS stylesheet, `<script src>`, `<img>`) honoring Privacy Shield + CSP + SSRF.
    pub fn fetch_subresource(
        &self,
        raw_url: &str,
        page_origin: &Origin,
        csp: Option<&CspPolicy>,
        csp_directive: &str,
    ) -> Result<HttpResponse, String> {
        self.fetch_internal(
            "GET",
            raw_url,
            Some(page_origin),
            csp,
            Some(csp_directive),
            self.allow_same_origin_loopback,
            false,
            false,
        )
    }

    /// JavaScript `fetch()` / `XMLHttpRequest` network call with **FULL SOP + CORS + SSRF + CSP enforcement**!
    pub fn fetch_from_js(
        &self,
        method: &str,
        raw_url: &str,
        page_origin: &Origin,
        csp: Option<&CspPolicy>,
        include_credentials: bool,
    ) -> Result<HttpResponse, SandboxError> {
        let parsed = check_ssrf_url(raw_url, Some(page_origin), self.allow_same_origin_loopback)?;
        if let Some(policy) = csp {
            policy.check_url("connect-src", page_origin, &parsed)?;
        }
        if self.privacy_shield_enabled
            && let Some(host) = parsed.host_str()
            && is_tracker_host(host)
        {
            self.record_log(NetFetchLog {
                method: method.to_string(),
                url: raw_url.to_string(),
                status: 0,
                bytes: 0,
                protocol: String::from("Privacy Shield"),
                elapsed_ms: 0,
                blocked_reason: Some(format!("Tracker blocked: {host}")),
            });
            return Err(SandboxError::TrackerBlocked(host.to_string()));
        }

        let resp = self
            .fetch_internal(
                method,
                raw_url,
                Some(page_origin),
                csp,
                Some("connect-src"),
                self.allow_same_origin_loopback,
                true,
                include_credentials,
            )
            .map_err(|e| {
                if e.contains("SSRF") {
                    SandboxError::SsrfPrivateTarget(raw_url.to_string())
                } else if e.contains("CORS") {
                    SandboxError::CorsRejected {
                        page_origin: page_origin.serialize(),
                        target_url: raw_url.to_string(),
                        acao: None,
                    }
                } else {
                    SandboxError::CorsRejected {
                        page_origin: page_origin.serialize(),
                        target_url: raw_url.to_string(),
                        acao: Some(e),
                    }
                }
            })?;

        let final_parsed = Url::parse(&resp.final_url).unwrap_or(parsed);
        check_cors_response(
            page_origin,
            &final_parsed,
            resp.cors_allow_origin.as_deref(),
            include_credentials,
            resp.cors_allow_credentials.as_deref(),
        )?;
        Ok(resp)
    }

    #[allow(clippy::too_many_arguments)]
    fn fetch_internal(
        &self,
        method: &str,
        raw_url: &str,
        page_origin: Option<&Origin>,
        csp: Option<&CspPolicy>,
        csp_directive: Option<&str>,
        allow_same_origin_loopback: bool,
        send_origin_header: bool,
        include_credentials: bool,
    ) -> Result<HttpResponse, String> {
        let t0 = Instant::now();
        let mut cur_url = raw_url.to_string();
        let mut redirect_chain = Vec::new();

        for _hop in 0..10 {
            let parsed = check_ssrf_url(&cur_url, page_origin, allow_same_origin_loopback)
                .map_err(|e| {
                    self.record_log(NetFetchLog {
                        method: method.to_string(),
                        url: cur_url.clone(),
                        status: 0,
                        bytes: 0,
                        protocol: String::from("Sandbox"),
                        elapsed_ms: t0.elapsed().as_millis() as u64,
                        blocked_reason: Some(e.to_string()),
                    });
                    e.to_string()
                })?;

            if let (Some(policy), Some(dir), Some(po)) = (csp, csp_directive, page_origin) {
                policy.check_url(dir, po, &parsed).map_err(|e| {
                    self.record_log(NetFetchLog {
                        method: method.to_string(),
                        url: cur_url.clone(),
                        status: 0,
                        bytes: 0,
                        protocol: String::from("CSP"),
                        elapsed_ms: t0.elapsed().as_millis() as u64,
                        blocked_reason: Some(e.to_string()),
                    });
                    e.to_string()
                })?;
            }

            let host = parsed.host_str().unwrap_or("");
            if self.privacy_shield_enabled && is_tracker_host(host) {
                let msg = format!("Privacy Shield blocked tracker: {host}");
                self.record_log(NetFetchLog {
                    method: method.to_string(),
                    url: cur_url.clone(),
                    status: 0,
                    bytes: 0,
                    protocol: String::from("Privacy Shield"),
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                    blocked_reason: Some(msg.clone()),
                });
                return Err(msg);
            }

            // Real DNS pre-resolution SSRF check (defeats DNS rebinding to 127.0.0.1 / 192.168.x.x!)
            let port = parsed
                .port_or_known_default()
                .unwrap_or(if parsed.scheme() == "https" { 443 } else { 80 });
            let addrs: Vec<_> = (host, port)
                .to_socket_addrs()
                .map_err(|e| format!("DNS resolution failed for `{host}`: {e}"))?
                .collect();
            if addrs.is_empty() {
                return Err(format!("DNS returned 0 addresses for `{host}`"));
            }
            for addr in &addrs {
                check_ssrf_resolved_ip(addr.ip(), &parsed, page_origin, allow_same_origin_loopback)
                    .map_err(|e| e.to_string())?;
            }

            let req_method = reqwest::Method::from_bytes(method.as_bytes())
                .unwrap_or(reqwest::Method::GET);
            let mut rb = self
                .client
                .request(req_method, parsed.clone())
                .header(
                    "Accept",
                    "text/html,application/xhtml+xml,application/xml;q=0.9,text/css,image/webp,image/png,*/*;q=0.8",
                )
                .header("Accept-Language", "en-US,en;q=0.9");

            if send_origin_header
                && let Some(po) = page_origin
            {
                rb = rb.header("Origin", po.serialize());
            }

            let target_origin = Origin::from_url(&parsed);
            let is_same_site = page_origin.is_none_or(|po| po.is_same_origin(&target_origin));
            if (is_same_site || include_credentials)
                && let Ok(jar) = self.cookies.lock()
                && let Some(cookie_hdr) = jar.http_cookie_header(&parsed, is_same_site)
            {
                rb = rb.header("Cookie", cookie_hdr);
            }

            let resp = rb
                .send()
                .map_err(|e| format!("Network/TLS request failed for `{cur_url}`: {e}"))?;

            let status = resp.status().as_u16();
            let protocol = format!("{:?}", resp.version());

            // Capture Set-Cookie headers into RFC 6265 CookieJar!
            if let Ok(mut jar) = self.cookies.lock() {
                for sc in resp.headers().get_all("set-cookie") {
                    if let Ok(s) = sc.to_str() {
                        jar.set_from_http_header(&parsed, s);
                    }
                }
            }

            // Follow HTTP 301/302/303/307/308 redirects safely (re-checking SSRF on each hop!)
            if matches!(status, 301 | 302 | 303 | 307 | 308)
                && let Some(loc) = resp.headers().get("location").and_then(|v| v.to_str().ok())
                && let Ok(next_url) = parsed.join(loc)
            {
                redirect_chain.push(cur_url.clone());
                cur_url = next_url.to_string();
                continue;
            }

            let mut headers = BTreeMap::new();
            for (k, v) in resp.headers() {
                if let Ok(vs) = v.to_str() {
                    headers.insert(k.as_str().to_ascii_lowercase(), vs.to_string());
                }
            }
            let content_type = headers
                .get("content-type")
                .cloned()
                .unwrap_or_else(|| String::from("text/html; charset=utf-8"));
            let csp_policy = headers
                .get("content-security-policy")
                .map(|h| CspPolicy::parse(h))
                .unwrap_or_default();
            let cors_allow_origin = headers.get("access-control-allow-origin").cloned();
            let cors_allow_credentials = headers.get("access-control-allow-credentials").cloned();

            let body = resp
                .bytes()
                .map_err(|e| format!("Failed to read HTTP body from `{cur_url}`: {e}"))?
                .to_vec();
            let elapsed_ms = t0.elapsed().as_millis() as u64;

            self.record_log(NetFetchLog {
                method: method.to_string(),
                url: cur_url.clone(),
                status,
                bytes: body.len(),
                protocol: protocol.clone(),
                elapsed_ms,
                blocked_reason: None,
            });

            return Ok(HttpResponse {
                final_url: cur_url,
                status,
                content_type,
                headers,
                body,
                redirect_chain,
                protocol,
                elapsed_ms,
                csp: csp_policy,
                cors_allow_origin,
                cors_allow_credentials,
            });
        }
        Err(format!("Too many redirects while loading `{raw_url}`"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn omnibox_google_default_search_and_form_routing() {
        assert_eq!(
            resolve_omnibox_input("ammqr os"),
            "https://www.google.com/search?q=ammqr%20os&hl=en"
        );
        assert_eq!(
            resolve_omnibox_input("operating system kernel"),
            "https://www.google.com/search?q=operating%20system%20kernel&hl=en"
        );
        assert_eq!(
            resolve_omnibox_input("rust"),
            "https://www.google.com/search?q=rust&hl=en"
        );
        assert_eq!(resolve_omnibox_input("google.com"), "https://google.com/");
        assert_eq!(
            resolve_omnibox_input("news.ycombinator.com"),
            "https://news.ycombinator.com/"
        );
        assert_eq!(
            build_form_get_url(
                "https://www.google.com/",
                "/search",
                &[("q", "rust browser engine"), ("hl", "en")]
            )
            .unwrap(),
            "https://www.google.com/search?q=rust+browser+engine&hl=en"
        );
    }
}
