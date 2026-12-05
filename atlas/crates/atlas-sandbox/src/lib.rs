// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **`atlas-sandbox`** — Military-Grade Browser Security Shield & Origin Isolation:
//! 1. **Per-Origin Isolation (`Origin`)**: `(scheme, host, port)` tuple enforcement
//! 2. **Strict Same-Origin Policy (SOP) & CORS Validator** (`Access-Control-Allow-Origin`)
//! 3. **Private-IP & Localhost SSRF Shield** (hostname + resolved IPv4/IPv6 + IPv4-mapped IPv6!)
//! 4. **Origin-Scoped RFC 6265 Cookie Jar** (`HttpOnly` strictly invisible to `document.cookie`,
//!    `Secure`, `SameSite=Strict|Lax|None`, `Domain`, `Path`, `Max-Age`)
//! 5. **Content-Security-Policy (`CSP`) Parser & Enforcer** (`default-src`, `script-src`, `connect-src`, `img-src`, `style-src`)
//! 6. **CPU Watchdog + Heap Cap + W^X Discipline (`SandboxLimits`: 96 MiB heap, 1 MiB stack, 2000 ms timeout, 0 RWX pages)**
//! 7. **Default-On Privacy Shield** (tracker & ad telemetry domain blocker)

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use url::Url;

/// Per-tab hard sandbox execution limits (Bölüm 5.4 & 5.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SandboxLimits {
    /// Hard JS VM heap ceiling per tab/origin (`96 MiB`).
    pub max_heap_bytes: usize,
    /// Hard JS call stack limit (`1 MiB` / recursion cap).
    pub max_stack_bytes: usize,
    /// Maximum continuous JS execution time before Watchdog interrupt (`2000 ms`).
    pub max_exec_ms: u64,
    /// Maximum loop iterations per single script execution before Watchdog trips.
    pub max_loop_iterations: u64,
    /// Maximum JS recursion depth before stack overflow trap.
    pub max_recursion_depth: usize,
    /// Strict W^X enforcement: zero Writable+Executable JIT pages permitted.
    pub wx_enforced: bool,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            max_heap_bytes: 96 * 1024 * 1024,
            max_stack_bytes: 1024 * 1024,
            max_exec_ms: 2000,
            max_loop_iterations: 2_500_000,
            max_recursion_depth: 256,
            wx_enforced: true,
        }
    }
}

/// RFC 6454 Web Origin Tuple `(scheme, host, port)` or opaque origin.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Origin {
    Tuple {
        scheme: String,
        host: String,
        port: u16,
    },
    Opaque,
}

impl Origin {
    pub fn from_url_str(raw: &str) -> Self {
        match Url::parse(raw) {
            Ok(u) => Self::from_url(&u),
            Err(_) => Self::Opaque,
        }
    }

    pub fn from_url(url: &Url) -> Self {
        let scheme = url.scheme().to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Self::Opaque;
        }
        let Some(host) = url.host_str() else {
            return Self::Opaque;
        };
        let port = url
            .port_or_known_default()
            .unwrap_or(if scheme == "https" { 443 } else { 80 });
        Self::Tuple {
            scheme,
            host: host.to_ascii_lowercase(),
            port,
        }
    }

    pub fn is_same_origin(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Tuple {
                    scheme: s1,
                    host: h1,
                    port: p1,
                },
                Self::Tuple {
                    scheme: s2,
                    host: h2,
                    port: p2,
                },
            ) => s1 == s2 && h1 == h2 && p1 == p2,
            _ => false,
        }
    }

    pub fn is_loopback(&self) -> bool {
        match self {
            Self::Tuple { host, .. } => {
                host == "localhost"
                    || host == "127.0.0.1"
                    || host == "[::1]"
                    || host == "::1"
                    || host.starts_with("127.")
            }
            Self::Opaque => false,
        }
    }

    pub fn serialize(&self) -> String {
        match self {
            Self::Opaque => String::from("null"),
            Self::Tuple { scheme, host, port } => {
                let default_port = (*scheme == "https" && *port == 443) || (*scheme == "http" && *port == 80);
                if default_port {
                    format!("{scheme}://{host}")
                } else {
                    format!("{scheme}://{host}:{port}")
                }
            }
        }
    }
}

/// Security violation reason returned whenever `atlas-sandbox` blocks an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SandboxError {
    BlockedScheme(String),
    SsrfPrivateTarget(String),
    SameOriginViolation {
        page_origin: String,
        target_origin: String,
    },
    CorsRejected {
        page_origin: String,
        target_url: String,
        acao: Option<String>,
    },
    CspViolation {
        directive: String,
        target_url: String,
    },
    TrackerBlocked(String),
    WatchdogTimeout {
        elapsed_ms: u64,
        limit_ms: u64,
    },
    MemoryLimitExceeded {
        limit_bytes: usize,
    },
}

impl std::fmt::Display for SandboxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BlockedScheme(s) => write!(f, "Sandbox blocked forbidden URL scheme: {s}"),
            Self::SsrfPrivateTarget(t) => write!(f, "SSRF Shield blocked private/localhost target: {t}"),
            Self::SameOriginViolation {
                page_origin,
                target_origin,
            } => write!(f, "Same-Origin Policy denied access from {page_origin} to {target_origin}"),
            Self::CorsRejected {
                page_origin,
                target_url,
                acao,
            } => write!(
                f,
                "CORS blocked cross-origin fetch from {page_origin} to {target_url} (ACAO={acao:?})"
            ),
            Self::CspViolation {
                directive,
                target_url,
            } => write!(f, "CSP directive `{directive}` blocked {target_url}"),
            Self::TrackerBlocked(h) => write!(f, "Privacy Shield blocked tracker host: {h}"),
            Self::WatchdogTimeout {
                elapsed_ms,
                limit_ms,
            } => write!(
                f,
                "JS Watchdog terminated runaway script ({elapsed_ms} ms >= {limit_ms} ms limit)"
            ),
            Self::MemoryLimitExceeded { limit_bytes } => {
                write!(f, "JS Heap ceiling exceeded ({} MiB max)", limit_bytes / (1024 * 1024))
            }
        }
    }
}

impl std::error::Error for SandboxError {}

/// Returns `true` if `ip` belongs to loopback, RFC 1918 private, link-local, CGNAT, or unspecified ranges.
pub fn is_private_or_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_ipv4(v4),
        IpAddr::V6(v6) => is_private_ipv6(v6),
    }
}

fn is_private_ipv4(v4: Ipv4Addr) -> bool {
    let [a, b, _, _] = v4.octets();
    v4.is_loopback()              // 127.0.0.0/8
        || v4.is_private()        // 10/8, 172.16/12, 192.168/16
        || v4.is_link_local()     // 169.254.0.0/16 (AWS/cloud metadata!)
        || v4.is_unspecified()    // 0.0.0.0
        || v4.is_broadcast()      // 255.255.255.255
        || v4.is_multicast()      // 224.0.0.0/4
        || a == 0                 // 0.0.0.0/8
        || (a == 100 && (64..=127).contains(&b)) // 100.64.0.0/10 CGNAT
        || (a == 192 && b == 0)   // 192.0.0.0/24 & TEST-NET
        || (a == 198 && (b == 18 || b == 19)) // Benchmark
}

fn is_private_ipv6(v6: Ipv6Addr) -> bool {
    if let Some(mapped) = v6.to_ipv4_mapped() {
        return is_private_ipv4(mapped);
    }
    let seg0 = v6.segments()[0];
    v6.is_loopback()               // ::1
        || v6.is_unspecified()     // ::
        || v6.is_multicast()       // ff00::/8
        || (seg0 & 0xfe00) == 0xfc00 // fc00::/7 Unique Local
        || (seg0 & 0xffc0) == 0xfe80 // fe80::/10 Link-Local
}

/// Validates a target URL BEFORE network connection for SSRF & forbidden schemes.
/// If `page_origin` is an external (non-loopback) origin, ALL private IPs and `localhost` are STRICTLY rejected.
/// Even for a local loopback page, private RFC 1918 LAN targets (`192.168.x.x`, `10.x.x.x`, `169.254.x.x`) and
/// `file://` are strictly rejected; only exact same-origin loopback is permitted when `allow_same_origin_loopback` is true.
pub fn check_ssrf_url(
    raw_url: &str,
    page_origin: Option<&Origin>,
    allow_same_origin_loopback: bool,
) -> Result<Url, SandboxError> {
    let trimmed = raw_url.trim();
    let low = trimmed.to_ascii_lowercase();
    if low.starts_with("javascript:")
        || low.starts_with("file:")
        || low.starts_with("ftp:")
        || low.starts_with("vbscript:")
    {
        return Err(SandboxError::BlockedScheme(trimmed.to_string()));
    }
    let parsed = Url::parse(trimmed).map_err(|_| SandboxError::BlockedScheme(trimmed.to_string()))?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(SandboxError::BlockedScheme(scheme.to_string()));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| SandboxError::BlockedScheme(trimmed.to_string()))?
        .to_ascii_lowercase();

    let target_origin = Origin::from_url(&parsed);
    let same_origin_loopback_ok = allow_same_origin_loopback
        && target_origin.is_loopback()
        && page_origin.is_some_and(|po| po.is_loopback() && po.is_same_origin(&target_origin));

    if !same_origin_loopback_ok {
        if host == "localhost"
            || host.ends_with(".localhost")
            || host.ends_with(".local")
            || host.ends_with(".internal")
            || host == "0.0.0.0"
            || host == "[::1]"
            || host == "::1"
        {
            return Err(SandboxError::SsrfPrivateTarget(host));
        }
        let clean_ip_str = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = clean_ip_str.parse::<IpAddr>()
            && is_private_or_loopback_ip(ip)
        {
            return Err(SandboxError::SsrfPrivateTarget(ip.to_string()));
        }
    }
    Ok(parsed)
}

/// Validates a DNS-resolved IP address against the SSRF Shield (defeats DNS rebinding to `127.0.0.1` / `192.168.x.x`!).
pub fn check_ssrf_resolved_ip(
    ip: IpAddr,
    target_url: &Url,
    page_origin: Option<&Origin>,
    allow_same_origin_loopback: bool,
) -> Result<(), SandboxError> {
    if !is_private_or_loopback_ip(ip) {
        return Ok(());
    }
    let target_origin = Origin::from_url(target_url);
    let same_origin_loopback_ok = allow_same_origin_loopback
        && ip.is_loopback()
        && target_origin.is_loopback()
        && page_origin.is_some_and(|po| po.is_loopback() && po.is_same_origin(&target_origin));
    if same_origin_loopback_ok {
        return Ok(());
    }
    Err(SandboxError::SsrfPrivateTarget(format!(
        "{} resolved to private IP {ip}",
        target_url.host_str().unwrap_or("unknown")
    )))
}

/// Validates Same-Origin Policy & CORS response header (`Access-Control-Allow-Origin`) for `fetch()` / `XHR`.
pub fn check_cors_response(
    page_origin: &Origin,
    target_url: &Url,
    acao_header: Option<&str>,
    include_credentials: bool,
    acac_header: Option<&str>,
) -> Result<(), SandboxError> {
    let target_origin = Origin::from_url(target_url);
    if page_origin.is_same_origin(&target_origin) {
        return Ok(());
    }
    let page_ser = page_origin.serialize();
    match acao_header.map(str::trim) {
        Some("*") if !include_credentials => Ok(()),
        Some(allowed) if allowed.eq_ignore_ascii_case(&page_ser) => {
            if include_credentials {
                if acac_header.is_some_and(|v| v.trim().eq_ignore_ascii_case("true")) {
                    Ok(())
                } else {
                    Err(SandboxError::CorsRejected {
                        page_origin: page_ser,
                        target_url: target_url.to_string(),
                        acao: Some(allowed.to_string()),
                    })
                }
            } else {
                Ok(())
            }
        }
        other => Err(SandboxError::CorsRejected {
            page_origin: page_ser,
            target_url: target_url.to_string(),
            acao: other.map(String::from),
        }),
    }
}

/// Built-in default-on Privacy Shield tracker/telemetry domain filter.
pub fn is_tracker_host(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    const BLOCKED: &[&str] = &[
        "google-analytics.com",
        "googletagmanager.com",
        "doubleclick.net",
        "googlesyndication.com",
        "googleadservices.com",
        "connect.facebook.net",
        "scorecardresearch.com",
        "hotjar.com",
        "mixpanel.com",
        "segment.io",
        "amplitude.com",
        "ads.twitter.com",
        "adservice.google.com",
        "analytics.tiktok.com",
        "clarity.ms",
    ];
    BLOCKED
        .iter()
        .any(|d| h == *d || h.ends_with(&format!(".{d}")))
}

// =============================================================================
// RFC 6265 ORIGIN-SCOPED COOKIE JAR (`HttpOnly` + `Secure` + `SameSite` ARMOR)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SameSite {
    Strict,
    Lax,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub host_only: bool,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: SameSite,
    pub max_age: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct CookieJar {
    pub cookies: Vec<Cookie>,
}

impl CookieJar {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses a `Set-Cookie` header received over HTTP (allowed to set `HttpOnly` & `Secure`).
    pub fn set_from_http_header(&mut self, request_url: &Url, header_val: &str) {
        self.insert_cookie(request_url, header_val, true);
    }

    /// Parses a cookie assignment from JS `document.cookie = "..."`.
    /// Per RFC 6265 §5.3, JavaScript CANNOT overwrite an existing `HttpOnly` cookie and CANNOT create an `HttpOnly` cookie.
    pub fn set_from_document_js(&mut self, page_url: &Url, assignment: &str) {
        self.insert_cookie(page_url, assignment, false);
    }

    fn insert_cookie(&mut self, url: &Url, raw: &str, from_http: bool) {
        let mut parts = raw.split(';');
        let Some(first) = parts.next() else {
            return;
        };
        let Some((k, v)) = first.split_once('=') else {
            return;
        };
        let name = k.trim().to_string();
        let value = v.trim().to_string();
        if name.is_empty() {
            return;
        }
        let req_host = url.host_str().unwrap_or("").to_ascii_lowercase();
        if req_host.is_empty() {
            return;
        }
        let mut domain = req_host.clone();
        let mut host_only = true;
        let mut path = default_cookie_path(url.path());
        let mut secure = false;
        let mut http_only = false;
        let mut same_site = SameSite::Lax;
        let mut max_age: Option<i64> = None;

        for attr in parts {
            let a = attr.trim();
            if a.is_empty() {
                continue;
            }
            if let Some((ak, av)) = a.split_once('=') {
                let ak_l = ak.trim().to_ascii_lowercase();
                let av_t = av.trim();
                match ak_l.as_str() {
                    "domain" => {
                        let d = av_t.trim_start_matches('.').to_ascii_lowercase();
                        if !d.is_empty() && domain_matches(&req_host, &d) {
                            domain = d;
                            host_only = false;
                        }
                    }
                    "path" => {
                        if av_t.starts_with('/') {
                            path = av_t.to_string();
                        }
                    }
                    "max-age" => {
                        if let Ok(secs) = av_t.parse::<i64>() {
                            max_age = Some(secs);
                        }
                    }
                    "samesite" => {
                        same_site = match av_t.to_ascii_lowercase().as_str() {
                            "strict" => SameSite::Strict,
                            "none" => SameSite::None,
                            _ => SameSite::Lax,
                        };
                    }
                    _ => {}
                }
            } else {
                match a.to_ascii_lowercase().as_str() {
                    "secure" => secure = true,
                    "httponly" if from_http => http_only = true,
                    _ => {}
                }
            }
        }

        // Non-HTTPS cannot set Secure cookies
        if secure && url.scheme() != "https" {
            return;
        }
        // JS cannot overwrite an existing HttpOnly cookie!
        if !from_http
            && self
                .cookies
                .iter()
                .any(|c| c.name == name && c.domain == domain && c.path == path && c.http_only)
        {
            return;
        }
        // Remove previous cookie with same (name, domain, path)
        self.cookies
            .retain(|c| !(c.name == name && c.domain == domain && c.path == path));

        if max_age.is_some_and(|m| m <= 0) {
            return;
        }

        self.cookies.push(Cookie {
            name,
            value,
            domain,
            host_only,
            path,
            secure,
            http_only,
            same_site,
            max_age,
        });
    }

    /// Returns the `Cookie:` HTTP request header (includes `HttpOnly`, enforces `Secure`, `Domain`, `Path`, `SameSite`).
    pub fn http_cookie_header(&self, url: &Url, is_same_site: bool) -> Option<String> {
        let pairs = self.matching_pairs(url, true, is_same_site);
        if pairs.is_empty() {
            None
        } else {
            Some(pairs.join("; "))
        }
    }

    /// Returns the `document.cookie` string visible to JavaScript:
    /// **STRICTLY EXCLUDES ALL `HttpOnly` COOKIES!**
    pub fn document_cookie_string(&self, page_url: &Url) -> String {
        self.matching_pairs(page_url, false, true).join("; ")
    }

    fn matching_pairs(&self, url: &Url, include_http_only: bool, is_same_site: bool) -> Vec<String> {
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        let req_path = url.path();
        let is_https = url.scheme() == "https";
        let mut out = Vec::new();
        for c in &self.cookies {
            if c.http_only && !include_http_only {
                continue;
            }
            if c.secure && !is_https {
                continue;
            }
            if !is_same_site && c.same_site != SameSite::None {
                continue;
            }
            let host_ok = if c.host_only {
                host == c.domain
            } else {
                domain_matches(&host, &c.domain)
            };
            if host_ok && path_matches(req_path, &c.path) {
                out.push(format!("{}={}", c.name, c.value));
            }
        }
        out
    }
}

fn default_cookie_path(uri_path: &str) -> String {
    if !uri_path.starts_with('/') {
        return String::from("/");
    }
    match uri_path.rfind('/') {
        Some(0) | None => String::from("/"),
        Some(idx) => uri_path[..idx].to_string(),
    }
}

fn domain_matches(host: &str, domain: &str) -> bool {
    host == domain || host.ends_with(&format!(".{domain}"))
}

fn path_matches(req_path: &str, cookie_path: &str) -> bool {
    if req_path == cookie_path {
        return true;
    }
    if req_path.starts_with(cookie_path) {
        if cookie_path.ends_with('/') {
            return true;
        }
        if req_path.as_bytes().get(cookie_path.len()) == Some(&b'/') {
            return true;
        }
    }
    false
}

// =============================================================================
// CONTENT-SECURITY-POLICY (CSP) PARSER & ENFORCER
// =============================================================================

#[derive(Clone, Debug, Default)]
pub struct CspPolicy {
    pub directives: BTreeMap<String, Vec<String>>,
}

impl CspPolicy {
    pub fn parse(header: &str) -> Self {
        let mut directives = BTreeMap::new();
        for part in header.split(';') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut toks = trimmed.split_whitespace();
            if let Some(name) = toks.next() {
                let vals: Vec<String> = toks.map(|s| s.to_ascii_lowercase()).collect();
                directives.insert(name.to_ascii_lowercase(), vals);
            }
        }
        Self { directives }
    }

    pub fn is_empty(&self) -> bool {
        self.directives.is_empty()
    }

    fn effective_sources(&self, directive: &str) -> Option<&[String]> {
        self.directives
            .get(directive)
            .or_else(|| self.directives.get("default-src"))
            .map(Vec::as_slice)
    }

    pub fn allows_inline_script(&self) -> bool {
        let Some(srcs) = self.effective_sources("script-src") else {
            return true;
        };
        if srcs.iter().any(|s| s == "'none'") {
            return false;
        }
        srcs.iter().any(|s| s == "'unsafe-inline'")
    }

    pub fn check_url(
        &self,
        directive: &str,
        page_origin: &Origin,
        target_url: &Url,
    ) -> Result<(), SandboxError> {
        let Some(srcs) = self.effective_sources(directive) else {
            return Ok(());
        };
        if srcs.iter().any(|s| s == "'none'") {
            return Err(SandboxError::CspViolation {
                directive: directive.to_string(),
                target_url: target_url.to_string(),
            });
        }
        let target_origin = Origin::from_url(target_url);
        let target_host = target_url.host_str().unwrap_or("").to_ascii_lowercase();
        let target_scheme = format!("{}:", target_url.scheme());

        for src in srcs {
            if src == "*" {
                return Ok(());
            }
            if src == "'self'" && page_origin.is_same_origin(&target_origin) {
                return Ok(());
            }
            if src == &target_scheme {
                return Ok(());
            }
            let clean = src
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/');
            if let Some(wildcard) = clean.strip_prefix("*.") {
                if target_host == wildcard || target_host.ends_with(&format!(".{wildcard}")) {
                    return Ok(());
                }
            } else if clean == target_host || src == &target_origin.serialize().to_ascii_lowercase() {
                return Ok(());
            }
        }
        Err(SandboxError::CspViolation {
            directive: directive.to_string(),
            target_url: target_url.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_ssrf_sop_cors_httponly_and_csp_enforced() {
        let ext = Origin::from_url_str("https://untrusted.example/page");
        // 1. SSRF Shield blocks localhost, 127.0.0.1, 192.168.1.1, 10.0.0.1, 169.254.169.254, ::1, file://
        for bad in [
            "http://127.0.0.1:80/admin",
            "http://localhost:3000/secret",
            "http://192.168.1.1/router",
            "http://10.0.0.1/internal",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]:8080/",
            "file:///etc/passwd",
            "javascript:alert(1)",
        ] {
            assert!(
                check_ssrf_url(bad, Some(&ext), false).is_err(),
                "SSRF shield MUST block {bad}"
            );
        }
        // DNS rebinding IP check blocks resolved loopback/private IPs!
        let rebind_url = Url::parse("https://rebind.evil.test/api").unwrap();
        assert!(check_ssrf_resolved_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), &rebind_url, Some(&ext), false).is_err());
        assert!(check_ssrf_resolved_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 0, 5)), &rebind_url, Some(&ext), false).is_err());
        assert!(check_ssrf_resolved_ip(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)), &rebind_url, Some(&ext), false).is_ok());

        // 2. SOP + CORS rejects missing/mismatched ACAO and permits exact match / wildcard
        let other = Url::parse("https://api.victim.org/private").unwrap();
        assert!(check_cors_response(&ext, &other, None, false, None).is_err());
        assert!(check_cors_response(&ext, &other, Some("https://other.org"), false, None).is_err());
        assert!(check_cors_response(&ext, &other, Some("*"), false, None).is_ok());
        assert!(check_cors_response(&ext, &other, Some("*"), true, Some("true")).is_err());
        assert!(check_cors_response(&ext, &other, Some("https://untrusted.example"), true, Some("true")).is_ok());

        // 3. HttpOnly Cookie Armor: completely invisible to document.cookie, sent over HTTP!
        let mut jar = CookieJar::new();
        let page = Url::parse("https://bank.example/dashboard").unwrap();
        jar.set_from_http_header(&page, "session_secret=TOP_SECRET_999; HttpOnly; Secure; SameSite=Strict");
        jar.set_from_http_header(&page, "theme=dark; Path=/");
        let js_visible = jar.document_cookie_string(&page);
        assert!(js_visible.contains("theme=dark"));
        assert!(!js_visible.contains("session_secret"), "HttpOnly MUST NEVER leak to document.cookie!");
        // JS cannot overwrite an HttpOnly cookie!
        jar.set_from_document_js(&page, "session_secret=HIJACKED");
        assert!(!jar.document_cookie_string(&page).contains("HIJACKED"));
        let http_hdr = jar.http_cookie_header(&page, true).unwrap();
        assert!(http_hdr.contains("session_secret=TOP_SECRET_999"));

        // 4. CSP enforcement
        let csp = CspPolicy::parse("default-src 'self'; connect-src https://api.good.org; script-src 'self'");
        assert!(!csp.allows_inline_script());
        assert!(csp.check_url("connect-src", &ext, &Url::parse("https://api.good.org/v1").unwrap()).is_ok());
        assert!(csp.check_url("connect-src", &ext, &Url::parse("https://evil.org/exfil").unwrap()).is_err());
    }
}
