import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, before, describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = path.resolve(__dirname, '..');

// Isolate SQLite storage inside a temporary directory before loading server/index.mjs
const tmpDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'ammqr-web-test-'));
process.env.DATA_DIR = tmpDataDir;
process.env.NODE_ENV = 'test';
process.env.TRUST_PROXY = '0';

const FORBIDDEN_CODENAME = ['project', 'asteria'].join(' ');
const srvMod = await import('../server/index.mjs');
const {
  startServer,
  db,
  getClientIp,
  isPrivateOrLoopbackIp,
  assertPublicAtlasUrl,
  ScopedCookieJar,
  ATLAS_ASSET_ALLOWED_MIME,
  ATLAS_DOWNLOAD_MAX_BYTES,
  ATLAS_UA,
  neutralizeAssetContentType,
  sanitizeAtlasReferer,
} = srvMod;

let server;
let baseUrl;

before(async () => {
  server = await startServer(0, '127.0.0.1');
  const addr = server.address();
  baseUrl = `http://127.0.0.1:${addr.port}`;
});

after(async () => {
  if (server) {
    await new Promise((resolve) => server.close(resolve));
  }
  try {
    db.close();
  } catch {
    // ignore
  }
  fs.rmSync(tmpDataDir, { recursive: true, force: true });
});

describe('ammqr.org API & security contracts', () => {
  it('GET /api/v1/health returns v1.0.0, 0 B telemetry & security headers', async () => {
    const res = await fetch(`${baseUrl}/api/v1/health`);
    assert.equal(res.status, 200);
    assert.equal(res.headers.get('x-content-type-options'), 'nosniff');
    assert.equal(res.headers.get('x-frame-options'), 'DENY');
    assert.ok(res.headers.get('content-security-policy')?.includes("default-src 'self'"));

    const body = await res.json();
    assert.equal(body.ok, true);
    assert.equal(body.version, '1.0.0');
    assert.equal(body.owner, 'ammqr2011');
    assert.equal(body.telemetry_bytes, 0);
    assert.ok(!JSON.stringify(body).toLowerCase().includes(FORBIDDEN_CODENAME));
  });

  it('GET /api/v1/changelog, /benchmarks and /releases return unified v1.0.0 metrics', async () => {
    const [ch, bm, rel] = await Promise.all([
      fetch(`${baseUrl}/api/v1/changelog`).then((r) => r.json()),
      fetch(`${baseUrl}/api/v1/benchmarks`).then((r) => r.json()),
      fetch(`${baseUrl}/api/v1/releases`).then((r) => r.json()),
    ]);
    assert.equal(ch.version, '1.0.0');
    assert.equal(ch.gates_passed, '72/72');
    assert.equal(ch.unsafe_in_kernel, 0);
    assert.equal(bm.gates_passed, '72/72');
    assert.equal(bm.telemetry_bytes, 0);
    assert.ok(Array.isArray(bm.metrics) && bm.metrics.length >= 15);
    assert.equal(rel.version, '1.0.0');
    assert.ok(!JSON.stringify([ch, bm, rel]).toLowerCase().includes(FORBIDDEN_CODENAME));
  });

  it('GET /api/v1/ota/manifest produces a valid Ed25519 signature over canonical JSON', async () => {
    const res = await fetch(`${baseUrl}/api/v1/ota/manifest?arch=x86_64&channel=stable`);
    assert.equal(res.status, 200);
    const data = await res.json();
    assert.equal(data.manifest.version, '1.0.0');
    assert.equal(data.signature_alg, 'Ed25519');
    assert.match(data.public_key_hex, /^[0-9a-f]{64}$/);
    assert.match(data.signature_hex, /^[0-9a-f]{128}$/);

    const spkiPrefix = Buffer.from('302a300506032b6570032100', 'hex');
    const pubDer = Buffer.concat([spkiPrefix, Buffer.from(data.public_key_hex, 'hex')]);
    const pubKey = crypto.createPublicKey({ key: pubDer, format: 'der', type: 'spki' });
    const ok = crypto.verify(
      null,
      Buffer.from(JSON.stringify(data.manifest), 'utf8'),
      pubKey,
      Buffer.from(data.signature_hex, 'hex'),
    );
    assert.equal(ok, true, 'OTA Ed25519 signature must verify cleanly');
  });

  it('SSRF protection blocks loopback, RFC1918, cloud metadata, IPv6 mapped & file:// URLs', async () => {
    const blockedUrls = [
      'http://127.0.0.1:4100/api/v1/health',
      'http://169.254.169.254/latest/meta-data/',
      'http://[::1]/secret',
      'http://[::ffff:127.0.0.1]/secret',
      'file:///etc/passwd',
    ];
    for (const u of blockedUrls) {
      const r1 = await fetch(`${baseUrl}/api/v1/atlas/fetch?url=${encodeURIComponent(u)}`);
      assert.equal(r1.status, 403, `atlas/fetch must reject ${u}`);
      const r2 = await fetch(`${baseUrl}/api/v1/atlas/asset?url=${encodeURIComponent(u)}`);
      assert.equal(r2.status, 403, `atlas/asset must reject ${u}`);
    }
    assert.equal(isPrivateOrLoopbackIp('127.0.0.1'), true);
    assert.equal(isPrivateOrLoopbackIp('10.0.0.1'), true);
    assert.equal(isPrivateOrLoopbackIp('172.16.5.1'), true);
    assert.equal(isPrivateOrLoopbackIp('192.168.1.1'), true);
    assert.equal(isPrivateOrLoopbackIp('::ffff:127.0.0.1'), true);
    assert.equal(isPrivateOrLoopbackIp('64:ff9b::10.0.0.1'), true);
    assert.equal(isPrivateOrLoopbackIp('93.184.216.34'), false);
  });

  it('atlas/asset allows fonts, neutralizes JS MIME types to text/plain, and getClientIp ignores spoofed XFF', () => {
    for (const fontMime of [
      'font/woff2',
      'font/woff',
      'font/ttf',
      'font/otf',
      'application/font-woff',
      'application/font-woff2',
    ]) {
      assert.ok(ATLAS_ASSET_ALLOWED_MIME.includes(fontMime), `expected font MIME ${fontMime} in allowlist`);
    }
    assert.ok(!ATLAS_ASSET_ALLOWED_MIME.includes('text/html'));
    assert.equal(neutralizeAssetContentType('application/javascript; charset=utf-8'), 'text/plain; charset=utf-8');
    assert.equal(neutralizeAssetContentType('text/javascript'), 'text/plain; charset=utf-8');
    assert.equal(neutralizeAssetContentType('application/x-javascript'), 'text/plain; charset=utf-8');
    assert.equal(neutralizeAssetContentType('font/woff2'), 'font/woff2');
    assert.equal(sanitizeAtlasReferer('https://code.visualstudio.com/download#win', 'https://cdn.example.com'), 'https://code.visualstudio.com/download');
    assert.equal(sanitizeAtlasReferer('http://127.0.0.1/secret', 'https://cdn.example.com'), 'https://cdn.example.com/');

    const fakeReq = {
      headers: { 'x-forwarded-for': '1.2.3.4' },
      socket: { remoteAddress: '127.0.0.1' },
    };
    assert.equal(getClientIp(fakeReq), '127.0.0.1');
  });

  it('supports 512 MiB downloads, desktop Chrome/Atlas UA, SSRF port allowlist & DNS pinning, and domain-scoped cookies', async () => {
    assert.equal(ATLAS_DOWNLOAD_MAX_BYTES, 512 * 1024 * 1024);
    assert.ok(ATLAS_UA.includes('Chrome/131.0.0.0') && ATLAS_UA.includes('AmmqrAtlas/4.0'));

    // SSRF port allowlist blocks non-80/443 ports and pins validated DNS IP
    const fakeDns = { promises: { lookup: async () => [{ address: '93.184.216.34', family: 4 }] } };
    const portBlocked = await assertPublicAtlasUrl('https://example.com:8443/app.exe', fakeDns);
    assert.equal(portBlocked.ok, false);
    assert.equal(portBlocked.blocked, 'port');
    const portOk = await assertPublicAtlasUrl('https://example.com:443/app.exe', fakeDns);
    assert.equal(portOk.ok, true);
    assert.equal(portOk.pinned.address, '93.184.216.34');
    assert.equal(typeof portOk.lookup, 'function');

    // ScopedCookieJar isolates cookies strictly by host/domain (zero cross-origin CDN leaks!)
    const jar = new ScopedCookieJar();
    jar.setFromHeaders('https://auth.example.com/login', [
      'sid=secret123; HttpOnly; Secure',
      'shared=ok; Domain=example.com; Path=/',
      'hijack=bad; Domain=otherdomain.net',
    ]);
    assert.ok(jar.getCookieHeader('https://auth.example.com/app').includes('sid=secret123'));
    assert.ok(jar.getCookieHeader('https://auth.example.com/app').includes('shared=ok'));
    assert.equal(jar.getCookieHeader('http://auth.example.com/app').includes('sid=secret123'), false, 'Secure cookie must not leak over HTTP');
    assert.equal(jar.getCookieHeader('https://sub.example.com/app').includes('sid=secret123'), false, 'host-only cookie must not leak to sibling subdomain');
    assert.ok(jar.getCookieHeader('https://sub.example.com/app').includes('shared=ok'));
    assert.equal(jar.getCookieHeader('https://cdn.otherdomain.net/VSCodeSetup.exe'), '', 'cookies must never leak to cross-origin CDN');
  });

  it('GET /api/v1/atlas/search defaults to Google (Compat-Tab directive when no API key) and never defaults to DuckDuckGo', async () => {
    const prevKey = process.env.GOOGLE_CSE_KEY;
    const prevCx = process.env.GOOGLE_CSE_CX;
    const prevSerper = process.env.SERPER_API_KEY;
    delete process.env.GOOGLE_CSE_KEY;
    delete process.env.GOOGLE_CSE_CX;
    delete process.env.SERPER_API_KEY;
    try {
      const r = await fetch(`${baseUrl}/api/v1/atlas/search?q=${encodeURIComponent('vscode download')}&lang=en`);
      assert.equal(r.status, 200);
      const data = await r.json();
      assert.equal(data.ok, true);
      assert.equal(data.engine, 'Google');
      assert.equal(data.useCompatTab, true);
      assert.equal(data.compatUrl, 'https://www.google.com/search?q=vscode%20download&hl=en');
      assert.ok(Array.isArray(data.results));

      const rTr = await fetch(`${baseUrl}/api/v1/atlas/search?q=ammqr&engine=google&lang=tr`);
      assert.equal(rTr.status, 200);
      const dataTr = await rTr.json();
      assert.equal(dataTr.engine, 'Google');
      assert.equal(dataTr.useCompatTab, true);
      assert.equal(dataTr.compatUrl, 'https://www.google.com/search?q=ammqr&hl=tr');
    } finally {
      if (prevKey !== undefined) process.env.GOOGLE_CSE_KEY = prevKey;
      if (prevCx !== undefined) process.env.GOOGLE_CSE_CX = prevCx;
      if (prevSerper !== undefined) process.env.SERPER_API_KEY = prevSerper;
    }
  });

  it('wires /api/v1/atlas/compat/* and /api/v1/bottle/sessions/from-url routes cleanly (never 404)', async () => {
    const compatRes = await fetch(`${baseUrl}/api/v1/atlas/compat/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: 'https://code.visualstudio.com/' }),
    });
    // When broker is offline in unit test env, proxy returns clean 503 compat_unavailable (or 201/503 if broker is up)
    assert.notEqual(compatRes.status, 404, '/api/v1/atlas/compat/sessions must be wired');
    const compatJson = await compatRes.json();
    assert.equal(typeof compatJson.ok, 'boolean');
    if (compatRes.status === 503) {
      assert.equal(compatJson.code, 'compat_unavailable');
    }

    const fromUrlRes = await fetch(`${baseUrl}/api/v1/bottle/sessions/from-url`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: 'http://127.0.0.1/blocked.exe' }),
    });
    assert.notEqual(fromUrlRes.status, 404, '/api/v1/bottle/sessions/from-url must be wired');
  });

  it('returns clean JSON 404 for unknown /api/* and 400 for malformed JSON body', async () => {
    const r404 = await fetch(`${baseUrl}/api/v1/does-not-exist`);
    assert.equal(r404.status, 404);
    const j404 = await r404.json();
    assert.equal(j404.ok, false);

    // Unknown SPA page route must return genuine HTTP 404 (no soft-404 HTTP 200)
    const rPage404 = await fetch(`${baseUrl}/non-existent-route-xyz`);
    assert.equal(rPage404.status, 404);
    const rHome = await fetch(`${baseUrl}/releases`);
    assert.equal(rHome.status, 200);

    const r400 = await fetch(`${baseUrl}/api/v1/auth/login`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: '{invalid-json',
    });
    assert.equal(r400.status, 400);
    const j400 = await r400.json();
    assert.equal(j400.ok, false);
  });

  it('serves robots.txt, sitemap.xml and Oracle stats cleanly', async () => {
    const [rob, sm, orc] = await Promise.all([
      fetch(`${baseUrl}/robots.txt`).then((r) => r.text()),
      fetch(`${baseUrl}/sitemap.xml`).then((r) => r.text()),
      fetch(`${baseUrl}/api/v1/oracle/stats`).then((r) => r.json()),
    ]);
    assert.ok(rob.includes('Sitemap:'));
    assert.ok(sm.includes('<urlset'));
    assert.equal(orc.ok, true);
    assert.ok(orc.games_indexed >= 5);
  });

  it('zero-beacon & zero-codename audit across index.html, src/ and server/', () => {
    const forbiddenBeacons = [
      'fonts.googleapis.com',
      'fonts.gstatic.com',
      'google-analytics.com',
      'googletagmanager.com',
      'doubleclick.net',
    ];
    const scanFiles = [path.join(WEB_ROOT, 'index.html')];
    const walk = (dir) => {
      for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, ent.name);
        if (ent.isDirectory()) walk(full);
        else if (/\.(ts|tsx|css|mjs)$/.test(ent.name)) scanFiles.push(full);
      }
    };
    walk(path.join(WEB_ROOT, 'src'));
    for (const f of scanFiles) {
      const txt = fs.readFileSync(f, 'utf8');
      for (const b of forbiddenBeacons) {
        assert.ok(!txt.includes(b), `Forbidden external beacon "${b}" found in ${f}`);
      }
      assert.ok(!txt.toLowerCase().includes(FORBIDDEN_CODENAME), `Stale codename found in ${f}`);
    }
    const serverFiles = fs
      .readdirSync(path.join(WEB_ROOT, 'server'))
      .filter((n) => n.endsWith('.mjs'))
      .map((n) => path.join(WEB_ROOT, 'server', n));
    for (const f of serverFiles) {
      const txt = fs.readFileSync(f, 'utf8').toLowerCase();
      assert.ok(!txt.includes(FORBIDDEN_CODENAME), `Stale codename found in ${f}`);
    }
  });
});
