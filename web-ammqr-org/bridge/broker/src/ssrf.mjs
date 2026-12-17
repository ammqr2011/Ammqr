// Strict SSRF shield + DNS-pinned streaming HTTP/HTTPS fetcher for Bottle `from-url` / `run-url`
// and Chromium Compat-Tab navigation guards.
import dns from 'node:dns';
import http from 'node:http';
import https from 'node:https';
import net from 'node:net';

const DEFAULT_UA =
  'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 AmmqrAtlas/4.0';

function isPrivateOrLoopbackIpv4(s) {
  const m = /^(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(s);
  if (!m) return true;
  const parts = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])];
  if (parts.some((n) => n < 0 || n > 255)) return true;
  const [a, b, c] = parts;
  if (a === 0 || a === 10 || a === 127) return true;
  if (a === 169 && b === 254) return true; // link-local & cloud metadata (169.254.169.254)
  if (a === 172 && b >= 16 && b <= 31) return true;
  if (a === 192 && b === 168) return true;
  if (a === 192 && b === 0 && (c === 0 || c === 2)) return true;
  if (a === 100 && b >= 64 && b <= 127) return true; // CGNAT
  if (a === 198 && (b === 18 || b === 19)) return true; // benchmark
  if (a === 198 && b === 51 && c === 100) return true; // TEST-NET-2
  if (a === 203 && b === 0 && c === 113) return true; // TEST-NET-3
  if (a >= 224) return true; // multicast & reserved
  return false;
}

function expandIpv6Hextets(raw) {
  let s = raw.replace(/^\[|\]$/g, '').split('%')[0].toLowerCase();
  const lastColon = s.lastIndexOf(':');
  if (lastColon !== -1 && s.slice(lastColon + 1).includes('.')) {
    const m = /^(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(s.slice(lastColon + 1));
    if (!m) return null;
    const nums = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])];
    if (nums.some((n) => n < 0 || n > 255)) return null;
    const hi = ((nums[0] << 8) | nums[1]).toString(16);
    const lo = ((nums[2] << 8) | nums[3]).toString(16);
    s = `${s.slice(0, lastColon + 1)}${hi}:${lo}`;
  }
  const halves = s.split('::');
  if (halves.length > 2) return null;
  const left = halves[0] ? halves[0].split(':') : [];
  const right = halves.length === 2 && halves[1] ? halves[1].split(':') : [];
  const missing = halves.length === 2 ? 8 - (left.length + right.length) : 0;
  if (missing < 0 || (halves.length === 1 && left.length !== 8)) return null;
  const full = [...left, ...Array(missing).fill('0'), ...right];
  if (full.length !== 8) return null;
  const out = [];
  for (const seg of full) {
    if (!/^[0-9a-f]{1,4}$/.test(seg)) return null;
    out.push(parseInt(seg, 16));
  }
  return out;
}

export function isPrivateOrLoopbackIp(ip) {
  const s = String(ip || '').trim().replace(/^\[|\]$/g, '').split('%')[0].toLowerCase();
  if (!s) return true;
  if (!s.includes(':')) return isPrivateOrLoopbackIpv4(s);
  const h = expandIpv6Hextets(s);
  if (!h) return true;
  const isV4Mapped = h[0] === 0 && h[1] === 0 && h[2] === 0 && h[3] === 0 && h[4] === 0 && h[5] === 0xffff;
  const isV4Compat = h[0] === 0 && h[1] === 0 && h[2] === 0 && h[3] === 0 && h[4] === 0 && h[5] === 0 && (h[6] !== 0 || h[7] > 1);
  const isV4Trans = h[0] === 0 && h[1] === 0 && h[2] === 0 && h[3] === 0 && h[4] === 0xffff && h[5] === 0;
  const isNat64 = h[0] === 0x0064 && h[1] === 0xff9b && h[2] === 0 && h[3] === 0 && h[4] === 0 && h[5] === 0;
  if (isV4Mapped || isV4Compat || isV4Trans || isNat64) {
    const v4 = `${h[6] >> 8}.${h[6] & 0xff}.${h[7] >> 8}.${h[7] & 0xff}`;
    return isPrivateOrLoopbackIpv4(v4);
  }
  // Allow ONLY global unicast 2000::/3, excluding docs (2001:db8::/32), Teredo (2001::/32), 6to4 (2002::/16).
  if ((h[0] & 0xe000) !== 0x2000) return true;
  if (h[0] === 0x2001 && (h[1] === 0x0db8 || h[1] === 0x0000)) return true;
  if (h[0] === 0x2002) return true;
  return false;
}

/**
 * Strictly validates that `rawUrl` is a public HTTP/HTTPS URL on an allowlisted port (80/443)
 * whose hostname resolves exclusively to public, non-private, non-loopback, non-metadata IPs.
 */
export async function validatePublicHttpUrl(
  rawUrl,
  { lookup = dns.promises.lookup, allowPorts = [80, 443] } = {},
) {
  if (typeof rawUrl !== 'string' || !rawUrl.trim() || rawUrl.length > 2048) {
    return { ok: false, code: 'bad_url', message: 'Invalid or missing URL.' };
  }
  let parsed;
  try {
    parsed = new URL(rawUrl.trim());
  } catch {
    return { ok: false, code: 'bad_url', message: 'Malformed URL.' };
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return { ok: false, code: 'ssrf_blocked', message: 'Only public http:// and https:// URLs are allowed.' };
  }
  if (parsed.username || parsed.password) {
    return { ok: false, code: 'ssrf_blocked', message: 'URL credentials are not allowed.' };
  }
  if (parsed.port) {
    const portNum = Number(parsed.port);
    if (!Number.isInteger(portNum) || !allowPorts.includes(portNum)) {
      return { ok: false, code: 'ssrf_blocked', message: `Port ${parsed.port} is blocked by SSRF policy.` };
    }
  }
  const host = parsed.hostname.replace(/^\[|\]$/g, '').replace(/\.+$/, '').toLowerCase();
  if (
    !host ||
    host === 'localhost' ||
    host.endsWith('.localhost') ||
    host.endsWith('.local') ||
    host.endsWith('.internal') ||
    host.endsWith('.localdomain') ||
    host === 'metadata.google.internal'
  ) {
    return { ok: false, code: 'ssrf_blocked', message: 'Localhost/private hostname blocked by SSRF policy.' };
  }
  if (net.isIP(host) || /^[0-9.]+$/.test(host) || host.includes(':')) {
    if (isPrivateOrLoopbackIp(host)) {
      return { ok: false, code: 'ssrf_blocked', message: 'Private/loopback/metadata IP blocked by SSRF policy.' };
    }
    const family = host.includes(':') ? 6 : 4;
    const pinned = { address: host, family };
    return { ok: true, parsed, resolved: [pinned], pinned };
  }
  let addrs;
  try {
    addrs = await lookup(host, { all: true });
  } catch (e) {
    return { ok: false, code: 'dns_failed', message: `DNS resolution failed for ${host}: ${e?.code || e?.message || 'error'}` };
  }
  if (!Array.isArray(addrs) || addrs.length === 0) {
    return { ok: false, code: 'dns_failed', message: `No DNS records found for ${host}.` };
  }
  for (const a of addrs) {
    if (!a?.address || isPrivateOrLoopbackIp(a.address)) {
      return { ok: false, code: 'ssrf_blocked', message: 'Resolved IP address blocked by SSRF policy.' };
    }
  }
  return { ok: true, parsed, resolved: addrs, pinned: addrs[0] };
}

export function extractFilenameFromDispositionOrUrl(disposition, finalUrl) {
  const d = String(disposition || '');
  let m = /filename\*\s*=\s*(?:UTF-8|utf-8)''([^;]+)/.exec(d);
  let name = '';
  if (m) {
    try { name = decodeURIComponent(m[1].trim()); } catch { name = m[1].trim(); }
  } else {
    m = /filename\s*=\s*"?([^";]+)"?/.exec(d);
    if (m) name = m[1].trim();
  }
  if (!name) {
    try {
      const p = new URL(finalUrl).pathname.split('/').filter(Boolean).pop() || '';
      name = decodeURIComponent(p);
    } catch { /* ignore */ }
  }
  name = name.replace(/[\\/\x00-\x1f:*?"<>|]/g, '_').replace(/^\.+/, '').slice(0, 120);
  return name || 'installer.exe';
}

function pinnedRequestOnce(parsed, pinned, { idleTimeoutMs, userAgent }) {
  return new Promise((resolve, reject) => {
    const isHttps = parsed.protocol === 'https:';
    const mod = isHttps ? https : http;
    const isIpLit = net.isIP(parsed.hostname.replace(/^\[|\]$/g, '')) !== 0;
    const reqOpts = {
      protocol: parsed.protocol,
      hostname: parsed.hostname,
      port: parsed.port || (isHttps ? 443 : 80),
      path: `${parsed.pathname || '/'}${parsed.search || ''}`,
      method: 'GET',
      headers: {
        'User-Agent': userAgent || DEFAULT_UA,
        'Accept': '*/*',
        'Accept-Encoding': 'identity',
      },
      lookup: (_host, opts, cb) => {
        if (typeof opts === 'function') return opts(null, pinned.address, pinned.family);
        if (opts && opts.all) return cb(null, [{ address: pinned.address, family: pinned.family }]);
        return cb(null, pinned.address, pinned.family);
      },
    };
    if (isHttps && !isIpLit) {
      reqOpts.servername = parsed.hostname;
    }
    let settled = false;
    const req = mod.request(reqOpts, (res) => {
      if (settled) {
        res.destroy();
        return;
      }
      settled = true;
      clearTimeout(connectTimer);
      resolve({ req, res });
    });
    const connectTimer = setTimeout(() => {
      if (!settled) {
        settled = true;
        const err = new Error('Upstream URL response timed out.');
        err.code = 'ETIMEDOUT';
        req.destroy(err);
        reject(err);
      }
    }, idleTimeoutMs);
    req.on('error', (err) => {
      clearTimeout(connectTimer);
      if (!settled) {
        settled = true;
        reject(err);
      }
    });
    req.end();
  });
}

/**
 * Opens a streaming HTTP/HTTPS response after SSRF-validating the initial URL and every
 * redirect hop (up to `maxRedirects`), using DNS pinning on each hop to eliminate TOCTOU.
 */
export async function openValidatedUrlStream(
  rawUrl,
  {
    maxRedirects = 10,
    maxBytes = 512 * 1024 * 1024,
    idleTimeoutMs = 60_000,
    lookup = dns.promises.lookup,
    allowPorts = [80, 443],
    userAgent = DEFAULT_UA,
    validateUrl = null,
  } = {},
) {
  let curUrl = rawUrl;
  let redirects = 0;

  while (redirects <= maxRedirects) {
    const check = validateUrl
      ? await validateUrl(curUrl)
      : await validatePublicHttpUrl(curUrl, { lookup, allowPorts });
    if (!check.ok) {
      const err = new Error(check.message || 'URL blocked by SSRF policy.');
      err.code = check.code || 'ssrf_blocked';
      err.status = check.code === 'bad_url' ? 400 : (check.code === 'dns_failed' ? 502 : 403);
      throw err;
    }

    const { req, res } = await pinnedRequestOnce(check.parsed, check.pinned, { idleTimeoutMs, userAgent });
    const status = res.statusCode || 0;

    if ([301, 302, 303, 307, 308].includes(status)) {
      const loc = res.headers.location;
      res.destroy();
      if (!loc) {
        const err = new Error(`Upstream redirect (${status}) missing Location header.`);
        err.code = 'bad_redirect';
        err.status = 502;
        throw err;
      }
      if (redirects >= maxRedirects) {
        const err = new Error(`Too many redirects (exceeded ${maxRedirects}).`);
        err.code = 'too_many_redirects';
        err.status = 502;
        throw err;
      }
      curUrl = new URL(loc, curUrl).toString();
      redirects += 1;
      continue;
    }

    if (status < 200 || status >= 300) {
      res.destroy();
      const err = new Error(`Upstream returned HTTP ${status}.`);
      err.code = 'upstream_http';
      err.status = 502;
      throw err;
    }

    const declared = Number(res.headers['content-length'] || 0);
    if (Number.isFinite(declared) && declared > maxBytes) {
      res.destroy();
      const err = new Error(`Remote file (${declared} bytes) exceeds maximum allowed ${maxBytes} bytes.`);
      err.code = 'too_large';
      err.status = 413;
      throw err;
    }

    const disposition = String(res.headers['content-disposition'] || '');
    const contentType = String(res.headers['content-type'] || 'application/octet-stream');
    const filename = extractFilenameFromDispositionOrUrl(disposition, curUrl);
    return {
      req,
      res,
      finalUrl: curUrl,
      contentLength: Number.isFinite(declared) && declared > 0 ? declared : 0,
      contentType,
      disposition,
      filename,
      redirects,
    };
  }

  const err = new Error(`Too many redirects (exceeded ${maxRedirects}).`);
  err.code = 'too_many_redirects';
  err.status = 502;
  throw err;
}
