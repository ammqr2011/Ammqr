import test from 'node:test';
import assert from 'node:assert/strict';
import http from 'node:http';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import WebSocket from 'ws';
import { parseClientMessage, validateWinExePath } from '../src/protocol.mjs';
import { validateUpload } from '../src/validate.mjs';
import { createServer } from '../src/server.mjs';
import { loadConfig } from '../src/config.mjs';
import { createBottleHttpProxy, attachBottleWsUpgradeProxy } from '../../express-proxy.mjs';
function buildPe({ machine = 0x8664, chars = 0x0022, subsystem = 2, magic, sections = 1 } = {}) {
  const peOff = 0x80;
  const optSize = machine === 0x8664 ? 240 : 224;
  const b = Buffer.alloc(peOff + 24 + optSize + sections * 40 + 64);
  b.write('MZ', 0, 'latin1');
  b.writeUInt32LE(peOff, 0x3c);
  b.write('PE\0\0', peOff, 'latin1');
  b.writeUInt16LE(machine, peOff + 4);
  b.writeUInt16LE(sections, peOff + 6);
  b.writeUInt16LE(optSize, peOff + 20);
  b.writeUInt16LE(chars, peOff + 22);
  b.writeUInt16LE(magic ?? (machine === 0x8664 ? 0x20b : 0x10b), peOff + 24);
  b.writeUInt16LE(subsystem, peOff + 24 + 68);
  return b;
}

const screen = { w: 1024, h: 768 };

test('protocol: launch_installed and double-click validation', () => {
  const ok = parseClientMessage(
    JSON.stringify({ type: 'launch_installed', winPath: 'C:\\Program Files\\7-Zip\\7zFM.exe' }),
    screen,
  );
  assert.equal(ok.ok, true);
  assert.equal(ok.msg.t, 'launch_installed');
  assert.equal(ok.msg.winPath, 'C:\\Program Files\\7-Zip\\7zFM.exe');

  const okX86 = parseClientMessage(
    JSON.stringify({ type: 'launch_installed', winPath: 'c:/Program Files (x86)/PuTTY/putty.exe' }),
    screen,
  );
  assert.equal(okX86.ok, true);
  assert.equal(okX86.msg.winPath, 'C:\\Program Files (x86)\\PuTTY\\putty.exe');

  for (const bad of [
    'C:\\Program Files\\..\\windows\\cmd.exe',
    '/etc/passwd',
    'Z:\\bin\\sh.exe',
    'C:\\Program Files\\7-Zip\\7z.dll',
    'C:\\Program Files\\7-Zip\\7zFM.exe;whoami',
    '',
  ]) {
    assert.equal(validateWinExePath(bad), null, `expected reject: ${bad}`);
    assert.equal(
      parseClientMessage(JSON.stringify({ type: 'launch_installed', winPath: bad }), screen).ok,
      false,
    );
  }

  const dc = parseClientMessage(JSON.stringify({ t: 'dc', b: 0, x: 512, y: 384 }), screen);
  assert.equal(dc.ok, true);
  assert.deepEqual(dc.msg, { t: 'dc', b: 1, x: 512, y: 384 });
});

const realPutty = fileURLToPath(new URL('../../scratch/putty.exe', import.meta.url));
test('REAL PuTTY executable is accepted by magic-byte PE validator', { skip: !existsSync(realPutty) && 'scratch/putty.exe missing' }, () => {
  const r = validateUpload(readFileSync(realPutty));
  assert.equal(r.ok, true);
  assert.equal(r.kind, 'exe');
  assert.equal(r.subsystem, 'gui');
  assert.ok(r.arch === 'x64' || r.arch === 'x86');
});

test('express-proxy.mjs tunnels /api/v1/bottle/* HTTP uploads and /ws/bottle WebSocket streams', async () => {
  const cfg = loadConfig({ BRIDGE_WARM_POOL: '0' });
  cfg.allowedOrigins = ['http://127.0.0.1'];
  cfg.trustProxyHops = 1;

  // Mock runtime + lightweight fake SessionManager to test HTTP + WS proxy end-to-end without Docker
  const sessions = new Map();
  let launchedWinPath = null;
  const fakeManager = {
    rt: { ping: async () => '29.9.3-mock' },
    stats: () => ({ sessions: sessions.size, max: 4 }),
    publicInfo: (s) => ({
      id: s.id,
      state: 'running',
      kind: s.kind,
      arch: s.arch,
      sha256: s.sha256,
      size: s.size,
      name: s.name,
      createdAt: s.createdAt,
      expiresAt: s.expiresAt,
      screen,
    }),
    create: async ({ info, name }) => {
      const id = 'a1b2c3d4e5f6a1b2c3d4e5f6';
      const token = 'secret-test-token-123';
      const s = {
        id,
        token,
        kind: info.kind,
        arch: info.arch,
        sha256: info.sha256,
        size: info.size,
        name,
        createdAt: Date.now(),
        expiresAt: Date.now() + 60_000,
        installedPrograms: [
          {
            type: 'program_installed',
            t: 'program_installed',
            name: '7-Zip File Manager',
            winPath: 'C:\\Program Files\\7-Zip\\7zFM.exe',
            linuxPath: '/opt/bottles/default-software/drive_c/Program Files/7-Zip/7zFM.exe',
            iconPngBase64: 'iVBORw0KGgo=',
          },
        ],
      };
      sessions.set(id, s);
      return { id, token, s };
    },
    authenticate: (id, tok) => {
      const s = sessions.get(id);
      return s && s.token === tok ? s : null;
    },
    attach: (s, ws) => {
      ws.send(JSON.stringify({ t: 'ready', type: 'ready', v: 1, w: 1024, h: 768, fps: 30, expiresAt: s.expiresAt }));
      for (const p of s.installedPrograms) ws.send(JSON.stringify(p));
      ws.on('message', (raw) => {
        const parsed = parseClientMessage(raw.toString('utf8'), screen);
        if (parsed.ok && parsed.msg.t === 'launch_installed') {
          launchedWinPath = parsed.msg.winPath;
          ws.send(JSON.stringify({ type: 'program_launched', t: 'program_launched', winPath: launchedWinPath }));
        }
      });
      return true;
    },
    launchInstalled: async (_s, winPath) => ({ ok: true, winPath }),
    destroy: async (id) => { sessions.delete(id); },
  };

  const broker = createServer({ cfg, manager: fakeManager, log: { info() {}, warn() {}, error() {} } });
  await new Promise((r) => broker.server.listen(0, '127.0.0.1', r));
  const brokerPort = broker.server.address().port;

  // Front-door HTTP server running express-proxy.mjs
  const httpProxy = createBottleHttpProxy({ brokerHost: '127.0.0.1', brokerPort });
  const frontServer = http.createServer((req, res) => {
    if (req.url?.startsWith('/api/v1/bottle')) {
      req.originalUrl = req.url;
      httpProxy(req, res);
    } else {
      res.writeHead(404).end();
    }
  });
  const detachWs = attachBottleWsUpgradeProxy(frontServer, { brokerHost: '127.0.0.1', brokerPort });
  await new Promise((r) => frontServer.listen(0, '127.0.0.1', r));
  const frontPort = frontServer.address().port;

  try {
    // 1. Health check through /api/v1/bottle/healthz
    const hRes = await fetch(`http://127.0.0.1:${frontPort}/api/v1/bottle/healthz`);
    assert.equal(hRes.status, 200);
    const hJson = await hRes.json();
    assert.equal(hJson.ok, true);
    assert.equal(hJson.docker, '29.9.3-mock');

    // 2. Upload PE binary through /api/v1/bottle/sessions
    const pe = buildPe();
    const cRes = await fetch(`http://127.0.0.1:${frontPort}/api/v1/bottle/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/octet-stream', 'X-Filename': '7z2409-x64.exe' },
      body: pe,
    });
    assert.equal(cRes.status, 201);
    const created = await cRes.json();
    assert.equal(created.ok, true);
    assert.equal(created.wsPath, `/ws/bottle?session=${created.id}`);

    // 3. Connect WebSocket through /ws/bottle?session=<id> and test program_installed + launch_installed
    const events = [];
    await new Promise((resolve, reject) => {
      const ws = new WebSocket(`ws://127.0.0.1:${frontPort}${created.wsPath}`, {
        headers: { Origin: 'http://127.0.0.1' },
      });
      ws.on('open', () => {
        ws.send(JSON.stringify({ t: 'hello', v: 1, token: created.token }));
      });
      ws.on('message', (data) => {
        const msg = JSON.parse(data.toString('utf8'));
        events.push(msg);
        if (msg.type === 'program_installed') {
          ws.send(JSON.stringify({ type: 'launch_installed', winPath: msg.winPath }));
        } else if (msg.type === 'program_launched') {
          ws.close();
          resolve();
        }
      });
      ws.on('error', reject);
    });

    assert.ok(events.some((e) => e.type === 'ready'));
    assert.ok(events.some((e) => e.type === 'program_installed' && e.name === '7-Zip File Manager'));
    assert.equal(launchedWinPath, 'C:\\Program Files\\7-Zip\\7zFM.exe');
  } finally {
    detachWs();
    frontServer.close();
    broker.close();
  }
});
