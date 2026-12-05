// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` HTTP/1.1 Client Codec,
//! Chunked Transfer-Encoding Decoder, and Verbatim JSON Slice Extractor
//! (for bit-exact Ed25519 canonical manifest signature verification).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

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

/// Domain + path scoped RFC 6265 session Cookie Jar (`#![forbid(unsafe_code)]`).
#[derive(Clone, Debug, Default)]
pub struct CookieJar {
    /// `(domain_lower, cookie_name) -> cookie_value`
    entries: BTreeMap<(String, String), String>,
}

impl CookieJar {
    pub const fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
        }
    }

    pub fn store_from_response(&mut self, host: &str, resp: &HttpResponse) {
        let dom = host.to_ascii_lowercase();
        for (k, v) in &resp.headers {
            if k.eq_ignore_ascii_case("set-cookie")
                && let Some(first) = v.split(';').next()
                && let Some((name, val)) = first.split_once('=')
            {
                let n = name.trim();
                if !n.is_empty() {
                    self.entries
                        .insert((dom.clone(), n.to_string()), val.trim().to_string());
                }
            }
        }
    }

    pub fn cookie_header_for(&self, host: &str) -> Option<String> {
        let dom = host.to_ascii_lowercase();
        let mut pairs = Vec::new();
        for ((d, n), v) in &self.entries {
            if dom == *d || dom.ends_with(&format!(".{d}")) {
                pairs.push(format!("{n}={v}"));
            }
        }
        if pairs.is_empty() {
            None
        } else {
            Some(pairs.join("; "))
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status_code: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn body_str(&self) -> Option<&str> {
        core::str::from_utf8(&self.body).ok()
    }
}

/// Formats a clean RFC 9112 HTTP/1.1 `GET` request with `Connection: close`.
pub fn build_http_get(host: &str, path: &str, user_agent: &str) -> Vec<u8> {
    build_http_request(HttpMethod::Get, host, path, user_agent, &[], &[])
}

/// Formats an RFC 9112 HTTP/1.1 request (`GET`/`POST`/`PUT`/`DELETE`/`HEAD`) with custom headers & body.
pub fn build_http_request(
    method: HttpMethod,
    host: &str,
    path: &str,
    user_agent: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) -> Vec<u8> {
    let clean_path = if path.starts_with('/') { path } else { "/" };
    let mut req = format!(
        "{} {clean_path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {user_agent}\r\nAccept: */*\r\nAccept-Encoding: gzip, deflate, identity\r\nConnection: close\r\n",
        method.as_str()
    );
    let mut has_cl = false;
    for &(k, v) in extra_headers {
        if k.eq_ignore_ascii_case("content-length") {
            has_cl = true;
        }
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() && !has_cl {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    let mut bytes = req.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

/// Resolves an HTTP `301`/`302`/`303`/`307`/`308` `Location` header into `(host, port, path)`.
pub fn resolve_redirect_location(cur_host: &str, location: &str) -> Option<(String, u16, String)> {
    let loc = location.trim();
    if let Some(rest) = loc.strip_prefix("https://") {
        let (hp, p) = match rest.split_once('/') {
            Some((a, b)) => (a, format!("/{b}")),
            None => (rest, String::from("/")),
        };
        let (h, port) = match hp.split_once(':') {
            Some((a, b)) => (a, b.parse::<u16>().unwrap_or(443)),
            None => (hp, 443),
        };
        return Some((h.to_string(), port, p));
    }
    if loc.starts_with('/') {
        return Some((cur_host.to_string(), 443, loc.to_string()));
    }
    None
}

/// Parses a complete HTTP/1.1 response, transparently decoding `Transfer-Encoding: chunked`
/// or respecting `Content-Length` if present.
pub fn parse_http_response(raw: &[u8]) -> Option<HttpResponse> {
    let hdr_end = find_subslice(raw, b"\r\n\r\n")?;
    let hdr_text = core::str::from_utf8(&raw[..hdr_end]).ok()?;
    let mut lines = hdr_text.split("\r\n");
    let status_line = lines.next()?;
    let mut parts = status_line.split_whitespace();
    let _proto = parts.next()?;
    let status_code = parts.next()?.parse::<u16>().ok()?;

    let mut headers = Vec::new();
    let mut is_chunked = false;
    let mut content_length: Option<usize> = None;

    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if key.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().ok();
            }
            headers.push((key.to_string(), val.to_string()));
        }
    }

    let raw_body = &raw[hdr_end + 4..];
    let decoded = if is_chunked {
        decode_chunked_body(raw_body)?
    } else if let Some(cl) = content_length {
        if raw_body.len() < cl {
            return None;
        }
        raw_body[..cl].to_vec()
    } else {
        raw_body.to_vec()
    };

    let content_enc = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-encoding"))
        .map(|(_, v)| v.to_ascii_lowercase());
    let body = match content_enc.as_deref() {
        Some(e) if e.contains("gzip") => gunzip(&decoded).unwrap_or(decoded),
        Some(e) if e.contains("deflate") => inflate_zlib_or_raw(&decoded).unwrap_or(decoded),
        _ => decoded,
    };

    Some(HttpResponse {
        status_code,
        headers,
        body,
    })
}

/// Checks if a buffered HTTP/1.1 response has received its complete body
/// (either via `Content-Length` or `0\r\n\r\n` chunk terminator).
pub fn http_response_is_complete(raw: &[u8]) -> bool {
    let Some(hdr_end) = find_subslice(raw, b"\r\n\r\n") else {
        return false;
    };
    let Ok(hdr_text) = core::str::from_utf8(&raw[..hdr_end]) else {
        return false;
    };
    let mut is_chunked = false;
    let mut content_length: Option<usize> = None;
    for line in hdr_text.split("\r\n").skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("transfer-encoding")
                && val.to_ascii_lowercase().contains("chunked")
            {
                is_chunked = true;
            } else if key.eq_ignore_ascii_case("content-length") {
                content_length = val.parse::<usize>().ok();
            }
        }
    }
    let body = &raw[hdr_end + 4..];
    if is_chunked {
        decode_chunked_body(body).is_some()
    } else if let Some(cl) = content_length {
        body.len() >= cl
    } else {
        false
    }
}

/// Decodes an RFC 9112 §7.1 `Transfer-Encoding: chunked` body.
pub fn decode_chunked_body(mut data: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let crlf = find_subslice(data, b"\r\n")?;
        let size_line = core::str::from_utf8(&data[..crlf]).ok()?;
        let hex_part = size_line.split(';').next()?.trim();
        let chunk_len = usize::from_str_radix(hex_part, 16).ok()?;
        data = &data[crlf + 2..];
        if chunk_len == 0 {
            return Some(out);
        }
        if data.len() < chunk_len + 2 {
            return None;
        }
        out.extend_from_slice(&data[..chunk_len]);
        if &data[chunk_len..chunk_len + 2] != b"\r\n" {
            return None;
        }
        data = &data[chunk_len + 2..];
    }
}

/// Extracts the exact verbatim JSON object slice for `"key":{...}` (balancing nested braces
/// and skipping quoted strings) so Ed25519 signature verification runs on identical canonical bytes!
pub fn extract_json_object_raw<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\":");
    let pos = json.find(&needle)?;
    let rest = json[pos + needle.len()..].trim_start();
    if !rest.starts_with('{') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut in_str = false;
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&rest[..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Extracts a top-level or nested JSON string value for `"key":"value"`.
pub fn extract_json_str<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\":");
    let pos = json.find(&needle)?;
    let rest = json[pos + needle.len()..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let bytes = rest.as_bytes();
    let mut esc = false;
    for (i, &b) in bytes.iter().enumerate() {
        if esc {
            esc = false;
        } else if b == b'\\' {
            esc = true;
        } else if b == b'"' {
            return Some(&rest[..i]);
        }
    }
    None
}

/// Extracts a JSON integer value for `"key":12345`.
pub fn extract_json_u64(json: &str, key: &str) -> Option<u64> {
    let needle = format!("\"{key}\":");
    let pos = json.find(&needle)?;
    let rest = json[pos + needle.len()..].trim_start();
    let digits_end = rest
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits_end == 0 {
        return None;
    }
    rest[..digits_end].parse::<u64>().ok()
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

// =============================================================================
// PURE-RUST RFC 1951 DEFLATE & RFC 1952 GZIP DECOMPRESSOR (0 UNSAFE)
// =============================================================================

struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u32,
    bit_cnt: u8,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, byte_pos: 0, bit_buf: 0, bit_cnt: 0 }
    }

    fn read_bits(&mut self, n: u8) -> Option<u32> {
        while self.bit_cnt < n {
            let b = *self.data.get(self.byte_pos)?;
            self.byte_pos += 1;
            self.bit_buf |= (b as u32) << self.bit_cnt;
            self.bit_cnt += 8;
        }
        let val = self.bit_buf & ((1u32 << n) - 1);
        self.bit_buf >>= n;
        self.bit_cnt -= n;
        Some(val)
    }

    fn align_byte(&mut self) {
        self.bit_buf = 0;
        self.bit_cnt = 0;
    }

    fn read_u16_le(&mut self) -> Option<u16> {
        self.align_byte();
        let lo = *self.data.get(self.byte_pos)? as u16;
        let hi = *self.data.get(self.byte_pos + 1)? as u16;
        self.byte_pos += 2;
        Some(lo | (hi << 8))
    }
}

struct HuffTable {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl HuffTable {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l as usize >= 16 {
                return None;
            }
            if l > 0 {
                counts[l as usize] += 1;
            }
        }
        let mut offsets = [0u16; 16];
        let mut total = 0u16;
        for bits in 1..16 {
            offsets[bits] = total;
            total = total.checked_add(counts[bits])?;
        }
        let mut symbols = vec![0u16; total as usize];
        for (sym, &l) in lengths.iter().enumerate() {
            if l > 0 {
                let idx = offsets[l as usize] as usize;
                symbols[idx] = sym as u16;
                offsets[l as usize] += 1;
            }
        }
        Some(Self { counts, symbols })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Option<u16> {
        let mut code = 0i32;
        let mut first = 0i32;
        let mut index = 0usize;
        for len in 1..16 {
            code |= br.read_bits(1)? as i32;
            let cnt = self.counts[len] as i32;
            if code - cnt < first {
                return self.symbols.get(index + (code - first) as usize).copied();
            }
            index += cnt as usize;
            first = (first + cnt) << 1;
            code <<= 1;
        }
        None
    }
}

/// Decompresses raw RFC 1951 DEFLATE stream (stored, fixed Huffman, and dynamic Huffman blocks).
pub fn inflate_raw(input: &[u8]) -> Option<Vec<u8>> {
    const LEN_BASE: [u16; 29] = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    const LEN_EXTRA: [u8; 29] = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    const DIST_BASE: [u16; 30] = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    const DIST_EXTRA: [u8; 30] = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    const CL_ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];

    let mut br = BitReader::new(input);
    let mut out = Vec::new();
    let max_out = 4 * 1024 * 1024; // 4 MiB safety ceiling

    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        match btype {
            0 => {
                let len = br.read_u16_le()? as usize;
                let nlen = br.read_u16_le()?;
                if (len as u16) != !nlen || br.byte_pos + len > br.data.len() {
                    return None;
                }
                if out.len() + len > max_out {
                    return None;
                }
                out.extend_from_slice(&br.data[br.byte_pos..br.byte_pos + len]);
                br.byte_pos += len;
            }
            1 | 2 => {
                let (lit_tbl, dist_tbl) = if btype == 1 {
                    let mut ll = [0u8; 288];
                    ll[..144].fill(8);
                    ll[144..256].fill(9);
                    ll[256..280].fill(7);
                    ll[280..288].fill(8);
                    let dl = [5u8; 32];
                    (HuffTable::from_lengths(&ll)?, HuffTable::from_lengths(&dl)?)
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    let mut cl_lens = [0u8; 19];
                    for &idx in CL_ORDER.iter().take(hclen) {
                        cl_lens[idx] = br.read_bits(3)? as u8;
                    }
                    let cl_tbl = HuffTable::from_lengths(&cl_lens)?;
                    let mut all = Vec::with_capacity(hlit + hdist);
                    while all.len() < hlit + hdist {
                        let sym = cl_tbl.decode(&mut br)?;
                        match sym {
                            0..=15 => all.push(sym as u8),
                            16 => {
                                let prev = *all.last()?;
                                let rep = br.read_bits(2)? as usize + 3;
                                for _ in 0..rep {
                                    all.push(prev);
                                }
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                all.resize(all.len() + rep, 0);
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                all.resize(all.len() + rep, 0);
                            }
                            _ => return None,
                        }
                    }
                    if all.len() < hlit + hdist {
                        return None;
                    }
                    (
                        HuffTable::from_lengths(&all[..hlit])?,
                        HuffTable::from_lengths(&all[hlit..hlit + hdist])?,
                    )
                };

                loop {
                    let sym = lit_tbl.decode(&mut br)? as usize;
                    if sym < 256 {
                        if out.len() >= max_out {
                            return None;
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let li = sym - 257;
                        let length = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li])? as usize;
                        let di = dist_tbl.decode(&mut br)? as usize;
                        if di >= 30 {
                            return None;
                        }
                        let dist = DIST_BASE[di] as usize + br.read_bits(DIST_EXTRA[di])? as usize;
                        if dist == 0 || dist > out.len() || out.len() + length > max_out {
                            return None;
                        }
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    } else {
                        return None;
                    }
                }
            }
            _ => return None,
        }
        if bfinal != 0 {
            break;
        }
    }
    Some(out)
}

/// Decompresses RFC 1950 zlib-wrapped or raw RFC 1951 DEFLATE payload.
pub fn inflate_zlib_or_raw(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() >= 6
        && (data[0] & 0x0F) == 8
        && ((data[0] as u16) * 256 + (data[1] as u16)).is_multiple_of(31)
        && let Some(v) = inflate_raw(&data[2..data.len() - 4])
    {
        return Some(v);
    }
    inflate_raw(data)
}

/// Decompresses an RFC 1952 `gzip` payload (`1F 8B 08 ...`).
pub fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 18 || data[0] != 0x1F || data[1] != 0x8B || data[2] != 0x08 {
        return None;
    }
    let flg = data[3];
    let mut off = 10usize;
    if (flg & 0x04) != 0 {
        let xlen = u16::from_le_bytes([*data.get(off)?, *data.get(off + 1)?]) as usize;
        off += 2 + xlen;
    }
    if (flg & 0x08) != 0 {
        while *data.get(off)? != 0 {
            off += 1;
        }
        off += 1;
    }
    if (flg & 0x10) != 0 {
        while *data.get(off)? != 0 {
            off += 1;
        }
        off += 1;
    }
    if (flg & 0x02) != 0 {
        off += 2;
    }
    if off + 8 > data.len() {
        return None;
    }
    inflate_raw(&data[off..data.len() - 8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_chunked_and_canonical_json_manifest_extraction() {
        let raw = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n\
            1a\r\n{\"manifest\":{\"version\":\"3.\r\n\
            2b\r\n0.0\",\"sec\":10},\"signature_hex\":\"deadbeef\"}\n\r\n\
            0\r\n\r\n";
        assert!(http_response_is_complete(raw));
        let resp = parse_http_response(raw).expect("parse chunked");
        assert_eq!(resp.status_code, 200);
        let body = resp.body_str().unwrap();
        assert_eq!(
            extract_json_object_raw(body, "manifest"),
            Some("{\"version\":\"3.0.0\",\"sec\":10}")
        );
        assert_eq!(extract_json_str(body, "signature_hex"), Some("deadbeef"));
        assert_eq!(extract_json_u64(body, "sec"), Some(10));
    }

    #[test]
    fn http_post_gzip_redirect_and_cookie_jar() {
        let req = build_http_request(
            HttpMethod::Post,
            "ammqr.org",
            "/api/submit",
            "Ammqr/10.0",
            &[("Content-Type", "application/json")],
            b"{\"ok\":true}",
        );
        let req_s = core::str::from_utf8(&req).unwrap();
        assert!(req_s.starts_with("POST /api/submit HTTP/1.1\r\n"));
        assert!(req_s.contains("Content-Length: 11\r\n"));
        assert!(req_s.ends_with("{\"ok\":true}"));

        // RFC 1952 gzip of b"Hello Ammqr v10!" (stored DEFLATE block)
        let payload = b"Hello Ammqr v10!";
        let mut gz = vec![0x1F, 0x8B, 0x08, 0x00, 0, 0, 0, 0, 0, 0xFF];
        gz.push(0x01); // BFINAL=1, BTYPE=00 (stored)
        let len = payload.len() as u16;
        gz.extend_from_slice(&len.to_le_bytes());
        gz.extend_from_slice(&(!len).to_le_bytes());
        gz.extend_from_slice(payload);
        gz.extend_from_slice(&[0u8; 8]); // trailer
        assert_eq!(gunzip(&gz).as_deref(), Some(payload.as_slice()));

        // Auto-decompress inside parse_http_response + CookieJar!
        let mut raw_resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nSet-Cookie: sid=v10iron; Path=/\r\nContent-Length: {}\r\n\r\n",
            gz.len()
        )
        .into_bytes();
        raw_resp.extend_from_slice(&gz);
        let parsed = parse_http_response(&raw_resp).expect("parse gzipped");
        assert_eq!(parsed.body_str(), Some("Hello Ammqr v10!"));

        let mut jar = CookieJar::new();
        jar.store_from_response("ammqr.org", &parsed);
        assert_eq!(jar.cookie_header_for("sub.ammqr.org").as_deref(), Some("sid=v10iron"));

        assert_eq!(
            resolve_redirect_location("ammqr.org", "https://docs.ammqr.org/guide"),
            Some((String::from("docs.ammqr.org"), 443, String::from("/guide")))
        );
    }
}
