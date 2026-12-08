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
  ATLAS_ASSET_ALLOWED_MIME,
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

  it('atlas/asset allowlist forbids executable JS MIME types and getClientIp ignores spoofed XFF', () => {
    assert.ok(!ATLAS_ASSET_ALLOWED_MIME.includes('application/javascript'));
    assert.ok(!ATLAS_ASSET_ALLOWED_MIME.includes('text/javascript'));

    const fakeReq = {
      headers: { 'x-forwarded-for': '1.2.3.4' },
      socket: { remoteAddress: '127.0.0.1' },
    };
    assert.equal(getClientIp(fakeReq), '127.0.0.1');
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
