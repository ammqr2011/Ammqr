import test from 'node:test';
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import http from 'node:http';
import { PassThrough } from 'node:stream';
import WebSocket from 'ws';
import { loadConfig } from '../src/config.mjs';
import { isPrivateOrLoopbackIp, validatePublicHttpUrl, openValidatedUrlStream } from '../src/ssrf.mjs';
import { validateUploadHeader } from '../src/validate.mjs';
import { SessionManager } from '../src/sessions.mjs';
import { CompatManager, mapKeyMsgToCdp } from '../src/compat.mjs';
import { createServer } from '../src/server.mjs';
import { createBottleHttpProxy, createCompatHttpProxy, attachBottleWsUpgradeProxy } from '../../express-proxy.mjs';

function buildPe({ machine = 0x8664, chars = 0x0022, subsystem = 2, extraBytes = 8192 } = {}) {
  const peOff = 0x80;
  const optSize = machine === 0x8664 ? 240 : 224;
  const baseLen = peOff + 24 + optSize + 40 + 64;
  const b = Buffer.alloc(baseLen + extraBytes);
  b.write('MZ', 0, 'latin1');
  b.writeUInt32LE(peOff, 0x3c);
  b.write('PE\0\0', peOff, 'latin1');
  b.writeUInt16LE(machine, peOff + 4);
  b.writeUInt16LE(1, peOff + 6);
  b.writeUInt16LE(optSize, peOff + 20);
  b.writeUInt16LE(chars, peOff + 22);
  b.writeUInt16LE(machine === 0x8664 ? 0x20b : 0x10b, peOff + 24);
  b.writeUInt16LE(subsystem, peOff + 24 + 68);
  // Deterministic payload pattern after PE header so byte-exact streaming can be asserted
  for (let i = baseLen; i < b.length; i++) b[i] = (i * 31) & 0xff;
  return b;
}

function createMockRuntime() {
  const running = new Set();
  const started = [];
  const removed = [];
  const receivedBinaries = new Map(); // id -> Buffer[]

  return {
    running,
    started,
    removed,
    receivedBinaries,
    async ping() { return '29.9.3-mock'; },
    async listManaged() { return []; },
    async start({ id }) {
      await new Promise((r) => setTimeout(r, 15));
      running.add(id);
      started.push(id);
      return id;
    },
    async remove(id) {
      running.delete(id);
      removed.push(id);
      return true;
    },
    async execIn(id, argv, { input = null } = {}) {
      if (argv[0] === 'test' && argv[2] === '/session/ready') {
        return { code: running.has(id) ? 0 : 1, stdout: Buffer.alloc(0), stderr: Buffer.alloc(0) };
      }
      if (argv[0] === '/opt/bridge/receive-and-run.sh') {
        const list = receivedBinaries.get(id) || [];
        list.push(Buffer.from(input || Buffer.alloc(0)));
        receivedBinaries.set(id, list);
        return { code: 0, stdout: Buffer.from('launched\n'), stderr: Buffer.alloc(0) };
      }
      return { code: 0, stdout: Buffer.alloc(0), stderr: Buffer.alloc(0) };
    },
    spawnIn(id, argv, { stdin = false } = {}) {
      const p = new EventEmitter();
      p.stdout = new PassThrough();
      p.stderr = new PassThrough();
      p.kill = () => { p.emit('close', 0); };
      if (stdin) {
        p.stdin = new PassThrough();
        const chunks = [];
        p.stdin.on('data', (c) => chunks.push(Buffer.from(c)));
        p.stdin.on('end', () => {
          const list = receivedBinaries.get(id) || [];
          list.push(Buffer.concat(chunks));
          receivedBinaries.set(id, list);
          p.stdout.end('launched\n');
          setImmediate(() => p.emit('close', 0));
        });
      } else {
        p.stdin = null;
      }
      return p;
    },
  };
}

const silentLog = { info() {}, warn() {}, error() {} };

test('config.mjs defaults: 512 MiB maxUploadBytes, warmPoolSize=1, compatEnabled=true, compatMaxSessions=2', () => {
  const def = loadConfig({});
  assert.equal(def.maxUploadBytes, 512 * 1024 * 1024);
  assert.equal(def.warmPoolSize, 1);
  assert.equal(def.compatEnabled, true);
  assert.equal(def.compatMaxSessions, 2);

  const testCfg = loadConfig({
    BRIDGE_WARM_POOL: '0',
    BRIDGE_COMPAT_ENABLED: 'false',
    BRIDGE_COMPAT_MAX_SESSIONS: '4',
    BRIDGE_MAX_UPLOAD_BYTES: String(256 * 1024 * 1024),
  });
  assert.equal(testCfg.warmPoolSize, 0);
  assert.equal(testCfg.compatEnabled, false);
  assert.equal(testCfg.compatMaxSessions, 4);
  assert.equal(testCfg.maxUploadBytes, 256 * 1024 * 1024);
});

test('ssrf.mjs blocks loopback, RFC1918, metadata, IPv6-mapped, non-80/443 ports, and DNS rebinding', async () => {
  assert.equal(isPrivateOrLoopbackIp('127.0.0.1'), true);
  assert.equal(isPrivateOrLoopbackIp('169.254.169.254'), true);
  assert.equal(isPrivateOrLoopbackIp('10.1.2.3'), true);
  assert.equal(isPrivateOrLoopbackIp('172.16.0.1'), true);
  assert.equal(isPrivateOrLoopbackIp('192.168.0.1'), true);
  assert.equal(isPrivateOrLoopbackIp('::1'), true);
  assert.equal(isPrivateOrLoopbackIp('::ffff:127.0.0.1'), true);
  assert.equal(isPrivateOrLoopbackIp('64:ff9b::10.0.0.1'), true);
  assert.equal(isPrivateOrLoopbackIp('93.184.216.34'), false);

  const blocked = [
    'http://127.0.0.1/test.exe',
    'http://169.254.169.254/latest/meta-data/',
    'http://[::1]/x.exe',
    'http://[::ffff:127.0.0.1]/x.exe',
    'http://localhost/x.exe',
    'http://sub.localhost/x.exe',
    'file:///etc/passwd',
    'chrome://settings',
    'http://93.184.216.34:8080/x.exe',
    'https://user:pass@93.184.216.34/x.exe',
  ];
  for (const u of blocked) {
    const r = await validatePublicHttpUrl(u);
    assert.equal(r.ok, false, `expected blocked: ${u}`);
  }

  // DNS rebinding / mixed public+private answer must be rejected
  const rebind = await validatePublicHttpUrl('https://evil.example.com/app.exe', {
    lookup: async () => [{ address: '93.184.216.34', family: 4 }, { address: '127.0.0.1', family: 4 }],
  });
  assert.equal(rebind.ok, false);

  // Clean public DNS answer succeeds and pins the validated IP
  const ok = await validatePublicHttpUrl('https://code.visualstudio.com/sha/download', {
    lookup: async () => [{ address: '13.107.246.40', family: 4 }],
  });
  assert.equal(ok.ok, true);
  assert.equal(ok.pinned.address, '13.107.246.40');
});

test('SessionManager warm standby pool claims container instantly, replenishes within maxSessions, and cleans up on shutdown', async () => {
  const cfg = loadConfig({ BRIDGE_WARM_POOL: '1', BRIDGE_MAX_SESSIONS: '2' });
  cfg.reaperIntervalMs = 60_000;
  cfg.firstConnectMs = 60_000;
  const rt = createMockRuntime();
  const mgr = new SessionManager({ cfg, runtime: rt, log: silentLog });

  try {
    await mgr.init();
    // Wait briefly for background standby container to finish starting
    for (let i = 0; i < 30 && mgr.stats().warmReady < 1; i++) {
      await new Promise((r) => setTimeout(r, 10));
    }
    assert.equal(mgr.stats().warmReady, 1);
    assert.equal(rt.started.length, 1);
    const warmId = mgr.warmPool[0].id;

    // Claiming warm container in create() must be instant and reuse warmId
    const pe = buildPe({ extraBytes: 1024 });
    const info = { ...validateUploadHeader(pe), sha256: '0'.repeat(64), size: pe.length };
    const t0 = Date.now();
    const res1 = await mgr.create({ ip: '1.1.1.1', upload: pe, info, args: [], name: 'vscode.exe' });
    const elapsed = Date.now() - t0;
    assert.equal(res1.id, warmId, 'should claim pre-warmed container');
    assert.equal(res1.warmHit, true);
    assert.ok(elapsed < 500, `warm claim took ${elapsed}ms (expected <500ms)`);

    // Background replenishment should warm 1 new standby (sessions=1 + warm=1 <= maxSessions=2)
    for (let i = 0; i < 30 && mgr.stats().warmReady < 1; i++) {
      await new Promise((r) => setTimeout(r, 10));
    }
    assert.equal(mgr.stats().warmReady, 1);
    assert.equal(mgr.totalContainers(), 2);

    // Second session fills maxSessions=2 -> pool must NOT spawn a 3rd container!
    const res2 = await mgr.create({ ip: '2.2.2.2', upload: pe, info, args: [], name: 'app2.exe' });
    assert.equal(res2.warmHit, true);
    await new Promise((r) => setTimeout(r, 40));
    assert.equal(mgr.stats().sessions, 2);
    assert.equal(mgr.stats().warmReady, 0);
    assert.equal(mgr.totalContainers(), 2);

    // Destroy 1 session -> warm pool replenishes back to 1
    await mgr.destroy(res2.id, 'ended');
    for (let i = 0; i < 30 && mgr.stats().warmReady < 1; i++) {
      await new Promise((r) => setTimeout(r, 10));
    }
    assert.equal(mgr.stats().warmReady, 1);
  } finally {
    await mgr.shutdown();
  }
  // Every started container (active + standby) must be removed cleanly on shutdown!
  assert.equal(rt.running.size, 0);
  assert.equal(mgr.stats().sessions, 0);
  assert.equal(mgr.stats().warmReady, 0);
});

test('createSessionFromUrl and runUrlInSession stream PE over redirects with zero RAM buffering and reject non-PE/SSRF', async () => {
  const pe1 = buildPe({ machine: 0x8664, extraBytes: 32 * 1024 });
  const pe2 = buildPe({ machine: 0x014c, extraBytes: 16 * 1024 });

  // Local test file server with a 302 redirect hop + chunked PE body + HTML error page
  const fileSrv = http.createServer((req, res) => {
    if (req.url === '/download/vscode') {
      res.writeHead(302, { Location: '/cdn/VSCodeUserSetup-x64-1.99.exe' });
      return res.end();
    }
    if (req.url === '/cdn/VSCodeUserSetup-x64-1.99.exe') {
      res.writeHead(200, {
        'Content-Type': 'application/octet-stream',
        'Content-Length': String(pe1.length),
        'Content-Disposition': 'attachment; filename="VSCodeUserSetup-x64-1.99.exe"',
      });
      // Stream in 4 KiB chunks to verify zero-buffering streaming pipeline
      let off = 0;
      const sendNext = () => {
        if (off >= pe1.length) return res.end();
        res.write(pe1.subarray(off, off + 4096));
        off += 4096;
        setImmediate(sendNext);
      };
      return sendNext();
    }
    if (req.url === '/cdn/extra-tool.exe') {
      res.writeHead(200, { 'Content-Type': 'application/octet-stream', 'Content-Length': String(pe2.length) });
      return res.end(pe2);
    }
    if (req.url === '/not-a-pe') {
      res.writeHead(200, { 'Content-Type': 'text/html' });
      return res.end('<html><body>Not a Windows binary!</body></html>'.repeat(200));
    }
    res.writeHead(404).end();
  });
  await new Promise((r) => fileSrv.listen(0, '127.0.0.1', r));
  const filePort = fileSrv.address().port;

  // Test-only DI validator that allows ONLY our local test file server port, while keeping real SSRF checks for everything else
  const testOpenStream = (url, opts) =>
    openValidatedUrlStream(url, {
      ...opts,
      validateUrl: async (u) => {
        const p = new URL(u);
        if (p.hostname === '127.0.0.1' && Number(p.port) === filePort) {
          return { ok: true, parsed: p, pinned: { address: '127.0.0.1', family: 4 } };
        }
        return validatePublicHttpUrl(u);
      },
    });

  const cfg = loadConfig({ BRIDGE_WARM_POOL: '0' });
  cfg.allowedOrigins = ['http://127.0.0.1'];
  cfg.firstConnectMs = 60_000;
  const rt = createMockRuntime();
  const mgr = new SessionManager({ cfg, runtime: rt, log: silentLog, openUrlStream: testOpenStream });
  const broker = createServer({ cfg, manager: mgr, log: silentLog });
  await new Promise((r) => broker.server.listen(0, '127.0.0.1', r));
  const brokerPort = broker.server.address().port;

  try {
    // 1. SSRF URL rejected cleanly with 403
    const ssrfRes = await fetch(`http://127.0.0.1:${brokerPort}/api/v1/bottle/sessions/from-url`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: 'http://169.254.169.254/latest/meta-data/' }),
    });
    assert.equal(ssrfRes.status, 403);

    // 2. HTML page rejected with 415 BEFORE spawning any container
    const htmlRes = await fetch(`http://127.0.0.1:${brokerPort}/api/v1/bottle/sessions/from-url`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: `http://127.0.0.1:${filePort}/not-a-pe` }),
    });
    assert.equal(htmlRes.status, 415);
    assert.equal(rt.started.length, 0, 'non-PE URL must not spawn a container');

    // 3. Valid PE over 302 redirect streams byte-for-byte into receive-and-run.sh
    const okRes = await fetch(`http://127.0.0.1:${brokerPort}/api/v1/bottle/sessions/from-url`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: `http://127.0.0.1:${filePort}/download/vscode` }),
    });
    assert.equal(okRes.status, 201);
    const created = await okRes.json();
    assert.equal(created.ok, true);
    assert.equal(created.arch, 'x64');
    assert.equal(created.kind, 'exe');
    assert.equal(created.totalBytes, pe1.length);
    assert.equal(created.filename, 'VSCodeUserSetup-x64-1.99.exe');
    assert.equal(created.wsPath, `/ws/bottle?session=${created.id}`);
    assert.ok(rt.receivedBinaries.get(created.id)[0].equals(pe1), 'streamed bytes must match PE exactly');

    // 4. runUrlInSession streams a second x86 PE into the existing Bottle session
    const runRes = await fetch(`http://127.0.0.1:${brokerPort}/api/v1/bottle/sessions/${created.id}/run-url`, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'Authorization': `Bearer ${created.token}`,
      },
      body: JSON.stringify({ url: `http://127.0.0.1:${filePort}/cdn/extra-tool.exe`, filename: 'tool.exe' }),
    });
    assert.equal(runRes.status, 200);
    const ran = await runRes.json();
    assert.equal(ran.ok, true);
    assert.equal(ran.warmReuse, true);
    assert.equal(ran.arch, 'x86');
    assert.equal(ran.totalBytes, pe2.length);
    assert.ok(rt.receivedBinaries.get(created.id)[1].equals(pe2));

    // 5. Bad token rejected with 401
    const unauth = await fetch(`http://127.0.0.1:${brokerPort}/api/v1/bottle/sessions/${created.id}/run-url`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'Authorization': 'Bearer wrong-token' },
      body: JSON.stringify({ url: `http://127.0.0.1:${filePort}/cdn/extra-tool.exe` }),
    });
    assert.equal(unauth.status, 401);
  } finally {
    await mgr.shutdown();
    broker.close();
    fileSrv.close();
  }
});

test('Compat-Tab returns compat_unavailable cleanly when Chromium is missing, and proxies CDP screencast/input/downloads when available', async () => {
  // Part A: No Chromium binary -> clean 503 compat_unavailable (no crash!)
  const cfgNoChrome = loadConfig({ BRIDGE_WARM_POOL: '0' });
  const compatMissing = new CompatManager({ cfg: cfgNoChrome, log: silentLog, chromeBin: null });
  const rt = createMockRuntime();
  const mgr = new SessionManager({ cfg: cfgNoChrome, runtime: rt, log: silentLog });
  const brokerNoChrome = createServer({ cfg: cfgNoChrome, manager: mgr, compatManager: compatMissing, log: silentLog });
  await new Promise((r) => brokerNoChrome.server.listen(0, '127.0.0.1', r));
  const noChromePort = brokerNoChrome.server.address().port;

  try {
    const r = await fetch(`http://127.0.0.1:${noChromePort}/api/v1/atlas/compat/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: 'https://code.visualstudio.com/' }),
    });
    assert.equal(r.status, 503);
    const body = await r.json();
    assert.equal(body.ok, false);
    assert.equal(body.code, 'compat_unavailable');
  } finally {
    brokerNoChrome.close();
  }

  // Part B: Mocked CDP browser end-to-end through express-proxy.mjs (/api/v1/atlas/compat/* + /ws/compat)
  const cdpCalls = [];
  let fakeCdpRef = null;
  let browserClosed = false;

  const mockLauncher = async () => {
    const listeners = new Map();
    const fakeCdp = {
      on(method, fn) {
        if (!listeners.has(method)) listeners.set(method, new Set());
        listeners.get(method).add(fn);
      },
      emit(method, params) {
        for (const fn of listeners.get(method) || []) fn(params);
      },
      async send(method, params = {}) {
        cdpCalls.push({ method, params });
        if (method === 'Page.getNavigationHistory') {
          return {
            currentIndex: 1,
            entries: [
              { id: 1, url: 'https://www.google.com/', title: 'Google' },
              { id: 2, url: 'https://code.visualstudio.com/', title: 'Visual Studio Code' },
            ],
          };
        }
        return {};
      },
      close() {},
    };
    fakeCdpRef = fakeCdp;
    return {
      cdp: fakeCdp,
      close: async () => { browserClosed = true; },
    };
  };

  const mockValidateUrl = async (raw) => {
    const p = new URL(raw);
    if (p.protocol !== 'http:' && p.protocol !== 'https:') return { ok: false, code: 'ssrf_blocked', message: 'Blocked scheme' };
    if (p.hostname === '127.0.0.1' || p.hostname === 'localhost') return { ok: false, code: 'ssrf_blocked', message: 'Blocked loopback' };
    return { ok: true, parsed: p, pinned: { address: '13.107.246.40', family: 4 } };
  };

  const cfg = loadConfig({ BRIDGE_WARM_POOL: '0' });
  cfg.allowedOrigins = ['http://127.0.0.1'];
  cfg.trustProxyHops = 1;
  const compatMgr = new CompatManager({
    cfg,
    log: silentLog,
    chromeBin: '/usr/bin/chromium-mock',
    launcher: mockLauncher,
    validateUrl: mockValidateUrl,
  });
  const broker = createServer({ cfg, manager: mgr, compatManager: compatMgr, log: silentLog });
  await new Promise((r) => broker.server.listen(0, '127.0.0.1', r));
  const brokerPort = broker.server.address().port;

  // Front-door proxy using express-proxy.mjs
  const compatProxy = createCompatHttpProxy({ brokerHost: '127.0.0.1', brokerPort });
  const frontSrv = http.createServer((req, res) => {
    if (req.url?.startsWith('/api/v1/atlas/compat')) {
      req.originalUrl = req.url;
      compatProxy(req, res);
    } else {
      res.writeHead(404).end();
    }
  });
  const detachWs = attachBottleWsUpgradeProxy(frontSrv, { brokerHost: '127.0.0.1', brokerPort });
  await new Promise((r) => frontSrv.listen(0, '127.0.0.1', r));
  const frontPort = frontSrv.address().port;

  try {
    // 1. SSRF block on compat create
    const badCreate = await fetch(`http://127.0.0.1:${frontPort}/api/v1/atlas/compat/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: 'file:///etc/passwd' }),
    });
    assert.equal(badCreate.status, 403);

    // 2. Create compat session cleanly
    const cRes = await fetch(`http://127.0.0.1:${frontPort}/api/v1/atlas/compat/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ url: 'https://code.visualstudio.com/', width: 1024, height: 700, lang: 'en-US' }),
    });
    assert.equal(cRes.status, 201);
    const created = await cRes.json();
    assert.equal(created.ok, true);
    assert.equal(created.wsPath, `/ws/compat?session=${created.id}`);

    // 3. Connect WS /ws/compat?session=<id> and test binary 0x02 frames, input, SSRF nav block, and download interception
    const jpegSample = Buffer.from([0xff, 0xd8, 0xaa, 0xbb, 0xff, 0xd9]);
    const gotJson = [];
    const gotBin = [];

    await new Promise((resolve, reject) => {
      const ws = new WebSocket(`ws://127.0.0.1:${frontPort}${created.wsPath}`, {
        headers: { Origin: 'http://127.0.0.1' },
      });
      ws.on('open', () => {
        ws.send(JSON.stringify({ t: 'hello', v: 1, token: created.token }));
      });
      ws.on('message', (data, isBinary) => {
        if (isBinary) {
          gotBin.push(Buffer.from(data));
          return;
        }
        const m = JSON.parse(data.toString('utf8'));
        gotJson.push(m);
        if (m.type === 'ready') {
          // Send real input + nav + resize + blocked SSRF nav
          ws.send(JSON.stringify({ t: 'mm', x: 100, y: 120 }));
          ws.send(JSON.stringify({ t: 'md', b: 0, x: 100, y: 120 }));
          ws.send(JSON.stringify({ t: 'mu', b: 0, x: 100, y: 120 }));
          ws.send(JSON.stringify({ t: 'wh', dy: 120, x: 100, y: 120 }));
          ws.send(JSON.stringify({ t: 'kd', ks: 0x41 }));
          ws.send(JSON.stringify({ t: 'ku', ks: 0x41 }));
          ws.send(JSON.stringify({ t: 'resize', w: 1200, h: 760 }));
          ws.send(JSON.stringify({ t: 'nav', url: 'http://127.0.0.1/secret' }));
          ws.send(JSON.stringify({ t: 'back' }));
          ws.send(JSON.stringify({ t: 'reload' }));

          // Emit a screencast frame + a download event from mock Chromium
          setTimeout(() => {
            fakeCdpRef.emit('Page.screencastFrame', {
              data: jpegSample.toString('base64'),
              metadata: { deviceWidth: 1200, deviceHeight: 760 },
              sessionId: 77,
            });
            fakeCdpRef.emit('Browser.downloadWillBegin', {
              guid: 'dl-1',
              url: 'https://vscode.download.prss.microsoft.com/VSCodeUserSetup-x64.exe',
              suggestedFilename: 'VSCodeUserSetup-x64.exe',
            });
          }, 30);
        }
        if (m.type === 'download') {
          ws.close();
          resolve();
        }
      });
      ws.on('error', reject);
    });

    // Verify 0x02 binary JPEG frame
    assert.ok(gotBin.length >= 1, 'should receive binary 0x02 screencast JPEG frame');
    assert.equal(gotBin[0][0], 0x02);
    assert.equal(gotBin[0].readUInt16BE(5), 1200);
    assert.equal(gotBin[0].readUInt16BE(7), 760);
    assert.ok(gotBin[0].subarray(9).equals(jpegSample));

    // Verify screencast ack, mouse/key/resize/back/reload, download event, and SSRF nav rejection
    assert.ok(cdpCalls.some((c) => c.method === 'Page.screencastFrameAck' && c.params.sessionId === 77));
    assert.ok(cdpCalls.some((c) => c.method === 'Input.dispatchMouseEvent' && c.params.type === 'mousePressed'));
    assert.ok(cdpCalls.some((c) => c.method === 'Input.dispatchKeyEvent' && c.params.key === 'A'));
    assert.ok(cdpCalls.some((c) => c.method === 'Browser.cancelDownload' && c.params.guid === 'dl-1'));
    assert.ok(!cdpCalls.some((c) => c.method === 'Page.navigate' && c.params.url?.includes('127.0.0.1')));
    assert.ok(gotJson.some((m) => m.type === 'error' && m.code === 'ssrf_blocked'));
    assert.ok(gotJson.some((m) => m.type === 'download' && m.filename === 'VSCodeUserSetup-x64.exe'));

    // Disconnect triggers clean browser close
    await new Promise((r) => setTimeout(r, 40));
    assert.equal(browserClosed, true);
    assert.equal(compatMgr.stats().sessions, 0);
  } finally {
    detachWs();
    frontSrv.close();
    await compatMgr.shutdown();
    broker.close();
  }
});

test('mapKeyMsgToCdp maps X11 keysyms and DOM keys accurately', () => {
  assert.equal(mapKeyMsgToCdp({ ks: 0xff0d }).key, 'Enter');
  assert.equal(mapKeyMsgToCdp({ ks: 0xff08 }).key, 'Backspace');
  assert.equal(mapKeyMsgToCdp({ ks: 0x61 }).text, 'a');
  assert.equal(mapKeyMsgToCdp({ key: 'ArrowDown', code: 'ArrowDown' }).key, 'ArrowDown');
});
