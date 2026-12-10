// In-memory abuse controls. Single-process broker => in-memory is sufficient; for multiple broker
// replicas put the limiter in Redis (not implemented – documented in README).
import net from 'node:net';

/** Sliding-window counter keyed by string. */
export class WindowLimiter {
  constructor({ windowMs, max, now = Date.now }) {
    this.windowMs = windowMs;
    this.max = max;
    this.now = now;
    this.hits = new Map(); // key -> number[] timestamps
  }
  /** weight: events to add (e.g. bytes). Returns {ok, retryAfterSec}. */
  take(key, weight = 1) {
    const t = this.now();
    const cutoff = t - this.windowMs;
    let arr = this.hits.get(key);
    if (!arr) { arr = []; this.hits.set(key, arr); }
    while (arr.length && arr[0].t <= cutoff) arr.shift();
    const used = arr.reduce((s, e) => s + e.w, 0);
    if (used + weight > this.max) {
      const retry = arr.length ? Math.ceil((arr[0].t + this.windowMs - t) / 1000) : Math.ceil(this.windowMs / 1000);
      return { ok: false, retryAfterSec: Math.max(1, retry) };
    }
    arr.push({ t, w: weight });
    return { ok: true, retryAfterSec: 0 };
  }
  purge() {
    const cutoff = this.now() - this.windowMs;
    for (const [k, arr] of this.hits) {
      while (arr.length && arr[0].t <= cutoff) arr.shift();
      if (!arr.length) this.hits.delete(k);
    }
  }
}

/** Counts concurrent things per key (sessions, websockets). */
export class ConcurrencyCounter {
  constructor() { this.m = new Map(); }
  get(key) { return this.m.get(key) ?? 0; }
  inc(key) { this.m.set(key, this.get(key) + 1); }
  dec(key) {
    const n = this.get(key) - 1;
    if (n <= 0) this.m.delete(key); else this.m.set(key, n);
  }
}

/** Normalise an address to a rate-limit bucket: IPv4 as-is, IPv6 by /64, v4-mapped unwrapped. */
export function ipBucket(addr) {
  if (!addr) return 'unknown';
  let a = addr.startsWith('::ffff:') && net.isIPv4(addr.slice(7)) ? addr.slice(7) : addr;
  a = a.split('%')[0];
  if (net.isIPv6(a)) {
    const groups = expandV6(a);
    return groups.slice(0, 4).join(':') + '::/64';
  }
  return a;
}

function expandV6(a) {
  const [head, tail = ''] = a.split('::');
  const h = head ? head.split(':') : [];
  const t = tail ? tail.split(':') : [];
  const fill = a.includes('::') ? Array(8 - h.length - t.length).fill('0') : [];
  return [...h, ...fill, ...t].map((g) => g.toLowerCase().replace(/^0+(?=.)/, ''));
}

/**
 * Client IP. X-Forwarded-For is honoured ONLY for `hops` trusted proxies: we take the entry that is
 * `hops` positions from the right (the one our outermost trusted proxy appended). Anything the
 * client put further left is ignored, so spoofing X-Forwarded-For does not evade limits.
 */
export function clientIp(req, hops) {
  const peer = req.socket?.remoteAddress ?? '';
  if (!hops) return peer;
  const xff = String(req.headers['x-forwarded-for'] ?? '').split(',').map((s) => s.trim()).filter(Boolean);
  if (xff.length < hops) return peer;
  return xff[xff.length - hops];
}
