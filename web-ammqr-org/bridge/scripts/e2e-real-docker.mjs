#!/usr/bin/env node
/**
 * Real End-to-End Smoke & E2E Verification Suite against REAL Docker containers.
 *
 * Exercises the full production pipeline locally (NO connection to any external/production VDS):
 *   Client (fetch + WebSocket)
 *     -> express-proxy.mjs (/api/v1/bottle/* & /ws/bottle)
 *     -> Bottle Broker (127.0.0.1:4490)
 *     -> Disposable air-gapped Docker container (ammqr-bottle-session:latest, --network none)
 *
 * Verifies:
 *   1. Magic-byte rejection of disguised non-PE payloads (`fake.exe`).
 *   2. Real `7z2409-x64.exe` (PE32+ x86_64) upload -> `7-Zip Setup` GUI renders -> saves `proof_7zip_setup.png`.
 *   3. WebSocket XTEST input clicks/triggers `Install` -> `C:\Program Files\7-Zip\7zFM.exe` installed
 *      AND live `program_installed` WebSocket event fires with real `.rsrc` RGBA PNG icon (`proof_7zfm_icon.png`).
 *   4. WebSocket `launch_installed` launches `C:\Program Files\7-Zip\7zFM.exe` -> `7-Zip File Manager` GUI opens
 *      -> saves `proof_7zfm_gui.png`.
 *   5. Real `.7z` archive creation (`37 7a bc af 27 1c` magic) & extraction round-trip inside the live Bottle.
 *   6. Real `putty.exe` upload to a fresh Bottle session -> `PuTTY Configuration` GUI opens
 *      -> saves `proof_putty_gui.png`.
 *   7. Full disposable container teardown (`0` orphan `ammqr-bottle-*` containers remaining).
 */
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { createRequire } from 'node:module';

import { loadConfig } from '../broker/src/config.mjs';
import { DockerRuntime } from '../broker/src/docker.mjs';
import { SessionManager } from '../broker/src/sessions.mjs';
import { createServer } from '../broker/src/server.mjs';
import { createBottleHttpProxy, attachBottleWsUpgradeProxy } from '../express-proxy.mjs';

const requireFromBroker = createRequire(new URL('../broker/package.json', import.meta.url));
const WebSocket = requireFromBroker('ws');

const BRIDGE_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SCRATCH_DIR = path.join(BRIDGE_DIR, 'scratch');

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha256Hex = (buf) => createHash('sha256').update(buf).digest('hex');

async function waitFor(label, fn, { timeoutMs = 30_000, intervalMs = 450 } = {}) {
  const deadline = Date.now() + timeoutMs;
  let lastVal;
  while (Date.now() < deadline) {
    lastVal = await fn();
    if (lastVal) return lastVal;
    await sleep(intervalMs);
  }
  throw new Error(`Timed out waiting for ${label} (last=${JSON.stringify(lastVal)})`);
}

function sendKeyTap(ws, keysym) {
  ws.send(JSON.stringify({ t: 'kd', ks: keysym }));
  setTimeout(() => {
    if (ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ t: 'ku', ks: keysym }));
    }
  }, 45);
}

async function main() {
  console.log('=== Ammqr Bottle Bridge: REAL Docker End-to-End Verification ===');

  const cfg = loadConfig();
  cfg.host = '127.0.0.1';
  cfg.port = 4490;
  cfg.image = process.env.BRIDGE_SESSION_IMAGE || 'ammqr-bottle-session:latest';
  cfg.allowedOrigins = ['http://127.0.0.1', 'http://localhost:5173', 'https://ammqr.org'];
  cfg.trustProxyHops = 1;
  cfg.rateCreatePerMin = 10;
  cfg.maxSessionsPerIp = 4;

  const rt = new DockerRuntime(cfg);
  const dockerVer = await rt.ping();
  assert.ok(dockerVer, 'Docker daemon must be reachable');
  console.log(`[1/7] Docker Engine verified: v${dockerVer} (image=${cfg.image})`);

  const manager = new SessionManager({ cfg, runtime: rt, log: console });
  await manager.init();
  const broker = createServer({ cfg, manager, log: console });
  await new Promise((resolve) => broker.server.listen(cfg.port, cfg.host, resolve));

  // Front-door server running express-proxy.mjs (/api/v1/bottle/* and /ws/bottle) -> 127.0.0.1:4490
  const bottleHttpProxy = createBottleHttpProxy({ brokerHost: '127.0.0.1', brokerPort: cfg.port });
  const frontServer = http.createServer((req, res) => {
    if (req.url?.startsWith('/api/v1/bottle')) {
      req.originalUrl = req.url;
      bottleHttpProxy(req, res);
    } else {
      res.writeHead(404).end('not found');
    }
  });
  const detachWs = attachBottleWsUpgradeProxy(frontServer, { brokerHost: '127.0.0.1', brokerPort: cfg.port });
  await new Promise((resolve) => frontServer.listen(0, '127.0.0.1', resolve));
  const frontPort = frontServer.address().port;
  const apiBase = `http://127.0.0.1:${frontPort}/api/v1/bottle`;
  const wsBase = `ws://127.0.0.1:${frontPort}/ws/bottle`;

  try {
    // Health & Magic-byte check
    const healthRes = await fetch(`${apiBase}/healthz`);
    assert.equal(healthRes.status, 200);
    const health = await healthRes.json();
    assert.equal(health.ok, true);

    const fakeRes = await fetch(`${apiBase}/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/octet-stream', 'X-Filename': 'totally-legit.exe' },
      body: Buffer.from('#!/bin/sh\necho masquerading-as-exe\n'.repeat(8)),
    });
    assert.equal(fakeRes.status, 415, 'Disguised non-PE file named .exe must be rejected with 415');
    console.log('[2/7] Magic-byte gate verified (disguised script named .exe rejected HTTP 415)');

    // -------------------------------------------------------------------------
    // SESSION 1: REAL 7-Zip 24.09 x64 Installer -> Install -> Program Scanner -> 7zFM.exe -> .7z round-trip
    // -------------------------------------------------------------------------
    const sevenZipBytes = readFileSync(path.join(SCRATCH_DIR, '7z2409-x64.exe'));
    const sevenZipSha = sha256Hex(sevenZipBytes);
    console.log(`[3/7] Uploading REAL 7z2409-x64.exe (${sevenZipBytes.length} bytes, sha256=${sevenZipSha})...`);

    const s1Res = await fetch(`${apiBase}/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/octet-stream', 'X-Filename': '7z2409-x64.exe' },
      body: sevenZipBytes,
    });
    assert.equal(s1Res.status, 201, `Expected 201 creating 7-Zip session, got ${s1Res.status}`);
    const s1 = await s1Res.json();
    assert.equal(s1.ok, true);
    assert.equal(s1.kind, 'exe');
    // Note: official 7z2409-x64.exe uses a 32-bit PE32 (WoW64) SFX GUI stub that installs 64-bit PE32+ (0x8664) 7zFM.exe!
    assert.ok(s1.arch === 'x86' || s1.arch === 'x64');
    assert.equal(s1.sha256, sevenZipSha);

    const s1Headers = { Authorization: `Bearer ${s1.token}` };
    const wsEvents = [];
    let binaryFrames = 0;
    let firstFrameBytes = 0;

    const ws1 = new WebSocket(`${wsBase}?session=${s1.id}`, {
      headers: { Origin: 'http://127.0.0.1' },
    });

    await new Promise((resolve, reject) => {
      ws1.on('open', () => {
        ws1.send(JSON.stringify({ t: 'hello', v: 1, token: s1.token }));
      });
      ws1.on('message', (data, isBinary) => {
        if (isBinary) {
          const buf = Buffer.from(data);
          if (buf[0] === 0x01 && buf[5] === 0xff && buf[6] === 0xd8) {
            binaryFrames++;
            if (!firstFrameBytes) firstFrameBytes = buf.length - 5;
          }
          return;
        }
        const msg = JSON.parse(data.toString('utf8'));
        wsEvents.push(msg);
        if (msg.t === 'ready') resolve();
      });
      ws1.on('error', reject);
    });

    // Wait for 7-Zip Setup window to map & render on Xvfb :99
    const setupWins = await waitFor('7-Zip Setup X11 window', async () => {
      const r = await fetch(`${apiBase}/sessions/${s1.id}/windows`, { headers: s1Headers });
      const j = await r.json();
      return j.windows?.some((w) => /7-Zip/i.test(w)) ? j.windows : null;
    }, { timeoutMs: 25_000 });
    await sleep(1200); // allow full Win32 dialog controls & fonts to settle
    await waitFor('at least 1 MJPEG binary frame over /ws/bottle', () => binaryFrames > 0);
    console.log(`      7-Zip Setup visible windows: ${JSON.stringify(setupWins)} (streamed ${binaryFrames} frames, first=${firstFrameBytes}B)`);

    const setupPngRes = await fetch(`${apiBase}/sessions/${s1.id}/screenshot`, { headers: s1Headers });
    assert.equal(setupPngRes.status, 200);
    const setupPng = Buffer.from(await setupPngRes.arrayBuffer());
    assert.ok(setupPng.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])));
    const proofSetupPath = path.join(SCRATCH_DIR, 'proof_7zip_setup.png');
    writeFileSync(proofSetupPath, setupPng);
    console.log(`      Saved proof_7zip_setup.png (${setupPng.length} bytes, sha256=${sha256Hex(setupPng)})`);

    // Trigger `Install` button over WebSocket input channel (XK_Return = 0xff0d activates IDOK default Install button)
    console.log('[4/7] Sending Enter (XK_Return 0xff0d) over /ws/bottle to click `Install` in 7-Zip Setup...');
    sendKeyTap(ws1, 0xff0d);

    const installedEvt = await waitFor('program_installed WebSocket event for 7zFM.exe', () => {
      return wsEvents.find(
        (e) => e.type === 'program_installed' && /7zFM\.exe$/i.test(e.winPath),
      );
    }, { timeoutMs: 25_000, intervalMs: 350 });

    assert.equal(installedEvt.winPath, 'C:\\Program Files\\7-Zip\\7zFM.exe');
    assert.ok(installedEvt.iconPngBase64.length > 100, 'Extracted .rsrc icon PNG base64 must be non-empty');
    const iconPngBuf = Buffer.from(installedEvt.iconPngBase64, 'base64');
    assert.ok(
      iconPngBuf.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])),
      'Extracted icon must be a valid PNG',
    );
    const proofIconPath = path.join(SCRATCH_DIR, 'proof_7zfm_icon.png');
    writeFileSync(proofIconPath, iconPngBuf);
    console.log(`      program_installed FIRED: name="${installedEvt.name}", winPath="${installedEvt.winPath}", iconPng=${iconPngBuf.length}B`);

    // Verify installed files in drive_c via /files?new=1
    const filesRes = await fetch(`${apiBase}/sessions/${s1.id}/files?new=1&prefix=Program%20Files/7-Zip`, {
      headers: s1Headers,
    });
    const filesJson = await filesRes.json();
    assert.ok(
      filesJson.files.some((f) => f.path === 'Program Files/7-Zip/7zFM.exe' && f.size > 200_000),
      'drive_c/Program Files/7-Zip/7zFM.exe must exist on disk',
    );

    // Close the completed 7-Zip Setup dialog (Close button is now focused default button)
    await sleep(600);
    sendKeyTap(ws1, 0xff0d);
    await sleep(500);

    // Send `launch_installed` over the live WebSocket to open 7-Zip File Manager!
    console.log('[5/7] Sending `{ type: "launch_installed", winPath: "C:\\\\Program Files\\\\7-Zip\\\\7zFM.exe" }` over WebSocket...');
    ws1.send(
      JSON.stringify({
        type: 'launch_installed',
        winPath: 'C:\\Program Files\\7-Zip\\7zFM.exe',
      }),
    );

    await waitFor('program_launched acknowledgement', () =>
      wsEvents.find((e) => e.type === 'program_launched' && /7zFM\.exe$/i.test(e.winPath)),
    );

    const fmWins = await waitFor('7-Zip File Manager GUI window', async () => {
      const r = await fetch(`${apiBase}/sessions/${s1.id}/windows`, { headers: s1Headers });
      const j = await r.json();
      // 7zFM window title is typically "C:\Program Files\7-Zip\" or contains "7-Zip" (not "Setup")
      const nonSetup = (j.windows || []).filter((w) => !/Setup/i.test(w) && (/7-Zip/i.test(w) || /^[A-Z]:\\/i.test(w)));
      return nonSetup.length > 0 ? j.windows : null;
    }, { timeoutMs: 20_000 });
    await sleep(1400); // allow toolbar bitmaps & listview rows to finish painting
    console.log(`      7-Zip File Manager visible windows: ${JSON.stringify(fmWins)}`);

    const fmPngRes = await fetch(`${apiBase}/sessions/${s1.id}/screenshot`, { headers: s1Headers });
    assert.equal(fmPngRes.status, 200);
    const fmPng = Buffer.from(await fmPngRes.arrayBuffer());
    const proofFmPath = path.join(SCRATCH_DIR, 'proof_7zfm_gui.png');
    writeFileSync(proofFmPath, fmPng);
    console.log(`      Saved proof_7zfm_gui.png (${fmPng.length} bytes, sha256=${sha256Hex(fmPng)})`);

    // Create & extract a real .7z archive inside the running Bottle using the newly installed 7-Zip!
    console.log('      Testing real .7z archive creation & extraction inside the live Bottle...');
    const archiveTestScript = [
      'set -eu',
      'mkdir -p "$WINEPREFIX/drive_c/bottle_proof/in" "$WINEPREFIX/drive_c/bottle_proof/out"',
      'printf "Ammqr OS Live Wine64 Bottle 7z roundtrip proof!\\n" > "$WINEPREFIX/drive_c/bottle_proof/in/manifest.txt"',
      'head -c 4096 /opt/bottles/default-software/system.reg > "$WINEPREFIX/drive_c/bottle_proof/in/sample.dat"',
      'ORIG_SHA=$(sha256sum "$WINEPREFIX/drive_c/bottle_proof/in/manifest.txt" | awk "{print \\$1}")',
      'DAT_SHA=$(sha256sum "$WINEPREFIX/drive_c/bottle_proof/in/sample.dat" | awk "{print \\$1}")',
      'wine "C:\\\\Program Files\\\\7-Zip\\\\7z.exe" a -t7z "C:\\\\bottle_proof\\\\archive.7z" "C:\\\\bottle_proof\\\\in\\\\*" >/tmp/7z-pack.log 2>&1',
      'MAGIC=$(head -c 6 "$WINEPREFIX/drive_c/bottle_proof/archive.7z" | od -An -tx1 | tr -d " \\n")',
      '[ "$MAGIC" = "377abcaf271c" ] || { echo "BAD_7Z_MAGIC:$MAGIC" >&2; exit 1; }',
      'wine "C:\\\\Program Files\\\\7-Zip\\\\7z.exe" x "C:\\\\bottle_proof\\\\archive.7z" "-oC:\\\\bottle_proof\\\\out" -y >/tmp/7z-unpack.log 2>&1',
      'OUT_SHA=$(sha256sum "$WINEPREFIX/drive_c/bottle_proof/out/manifest.txt" | awk "{print \\$1}")',
      'OUT_DAT_SHA=$(sha256sum "$WINEPREFIX/drive_c/bottle_proof/out/sample.dat" | awk "{print \\$1}")',
      '[ "$ORIG_SHA" = "$OUT_SHA" ] && [ "$DAT_SHA" = "$OUT_DAT_SHA" ]',
      'ARCHIVE_SIZE=$(stat -c %s "$WINEPREFIX/drive_c/bottle_proof/archive.7z")',
      'printf "{\\"ok\\":true,\\"magic\\":\\"%s\\",\\"archiveBytes\\":%s,\\"manifestSha256\\":\\"%s\\",\\"sampleSha256\\":\\"%s\\"}\\n" "$MAGIC" "$ARCHIVE_SIZE" "$OUT_SHA" "$OUT_DAT_SHA"',
    ].join('\n');

    const archRun = await rt.execIn(s1.id, ['bash', '-c', archiveTestScript], { timeoutMs: 25_000 });
    assert.equal(archRun.code, 0, `7z archive test failed: ${archRun.stderr.toString('utf8')}`);
    const archProof = JSON.parse(archRun.stdout.toString('utf8').trim());
    assert.equal(archProof.ok, true);
    assert.equal(archProof.magic, '377abcaf271c');
    console.log(`      Real .7z archive round-trip VERIFIED: ${JSON.stringify(archProof)}`);

    ws1.close();
    const del1 = await fetch(`${apiBase}/sessions/${s1.id}`, { method: 'DELETE', headers: s1Headers });
    assert.equal(del1.status, 200);

    // -------------------------------------------------------------------------
    // SESSION 2: REAL PuTTY (`scratch/putty.exe`) -> `PuTTY Configuration` GUI
    // -------------------------------------------------------------------------
    const puttyBytes = readFileSync(path.join(SCRATCH_DIR, 'putty.exe'));
    const puttySha = sha256Hex(puttyBytes);
    console.log(`[6/7] Uploading REAL putty.exe (${puttyBytes.length} bytes, sha256=${puttySha}) to fresh Bottle...`);

    const s2Res = await fetch(`${apiBase}/sessions`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/octet-stream', 'X-Filename': 'putty.exe' },
      body: puttyBytes,
    });
    assert.equal(s2Res.status, 201);
    const s2 = await s2Res.json();
    assert.equal(s2.ok, true);
    assert.equal(s2.kind, 'exe');
    assert.equal(s2.sha256, puttySha);

    const s2Headers = { Authorization: `Bearer ${s2.token}` };
    let puttyFrames = 0;
    const ws2 = new WebSocket(`${wsBase}?session=${s2.id}`, {
      headers: { Origin: 'http://127.0.0.1' },
    });
    await new Promise((resolve, reject) => {
      ws2.on('open', () => ws2.send(JSON.stringify({ t: 'hello', v: 1, token: s2.token })));
      ws2.on('message', (data, isBinary) => {
        if (isBinary) {
          puttyFrames++;
          return;
        }
        const msg = JSON.parse(data.toString('utf8'));
        if (msg.t === 'ready') resolve();
      });
      ws2.on('error', reject);
    });

    const puttyWins = await waitFor('PuTTY Configuration X11 window', async () => {
      const r = await fetch(`${apiBase}/sessions/${s2.id}/windows`, { headers: s2Headers });
      const j = await r.json();
      return j.windows?.some((w) => /PuTTY/i.test(w)) ? j.windows : null;
    }, { timeoutMs: 25_000 });
    await sleep(1400);
    await waitFor('PuTTY MJPEG stream frames', () => puttyFrames > 0);
    console.log(`      PuTTY visible windows: ${JSON.stringify(puttyWins)} (streamed ${puttyFrames} frames)`);

    const puttyPngRes = await fetch(`${apiBase}/sessions/${s2.id}/screenshot`, { headers: s2Headers });
    assert.equal(puttyPngRes.status, 200);
    const puttyPng = Buffer.from(await puttyPngRes.arrayBuffer());
    const proofPuttyPath = path.join(SCRATCH_DIR, 'proof_putty_gui.png');
    writeFileSync(proofPuttyPath, puttyPng);
    console.log(`      Saved proof_putty_gui.png (${puttyPng.length} bytes, sha256=${sha256Hex(puttyPng)})`);

    ws2.close();
    const del2 = await fetch(`${apiBase}/sessions/${s2.id}`, { method: 'DELETE', headers: s2Headers });
    assert.equal(del2.status, 200);

    // -------------------------------------------------------------------------
    // Verify 0 orphan containers left behind
    // -------------------------------------------------------------------------
    const remaining = await rt.listManaged();
    assert.equal(remaining.length, 0, `Expected 0 leftover session containers, found ${JSON.stringify(remaining)}`);
    console.log('[7/7] Teardown verified: 0 leftover ammqr-bottle-* containers.');

    const summary = {
      ok: true,
      dockerEngine: dockerVer,
      image: cfg.image,
      sevenZipInstaller: { bytes: sevenZipBytes.length, sha256: sevenZipSha, arch: s1.arch },
      programInstalledEvent: {
        name: installedEvt.name,
        winPath: installedEvt.winPath,
        linuxPath: installedEvt.linuxPath,
        iconPngBytes: iconPngBuf.length,
        iconPngSha256: sha256Hex(iconPngBuf),
      },
      archiveRoundTrip: archProof,
      puttyExecutable: { bytes: puttyBytes.length, sha256: puttySha, arch: s2.arch },
      proofs: {
        sevenZipSetupPng: { path: proofSetupPath, bytes: setupPng.length, sha256: sha256Hex(setupPng) },
        sevenZipFileManagerPng: { path: proofFmPath, bytes: fmPng.length, sha256: sha256Hex(fmPng) },
        sevenZipExtractedIconPng: { path: proofIconPath, bytes: iconPngBuf.length, sha256: sha256Hex(iconPngBuf) },
        puttyGuiPng: { path: proofPuttyPath, bytes: puttyPng.length, sha256: sha256Hex(puttyPng) },
      },
    };
    writeFileSync(path.join(SCRATCH_DIR, 'e2e-proof-report.json'), JSON.stringify(summary, null, 2));
    console.log('\n=== ALL REAL DOCKER E2E CHECKS PASSED ===');
    console.log(JSON.stringify(summary, null, 2));
  } finally {
    detachWs();
    frontServer.close();
    broker.close();
    await manager.shutdown();
  }
}

main().catch((err) => {
  console.error('E2E FAILURE:', err);
  process.exit(1);
});
