import { randomBytes, createHash, timingSafeEqual } from 'node:crypto';
import { AmFrameSplitter } from './mjpeg.mjs';
import {
  encodeFrame,
  encodeWindowFrame,
  encodeAudioFrame,
  parseClientMessage,
  validateWinExePath,
  validateRelativeDriveCPath,
  validateSyncFolder,
} from './protocol.mjs';
import { ConcurrencyCounter } from './ratelimit.mjs';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (s) => createHash('sha256').update(s).digest();

export class BrokerError extends Error {
  constructor(status, code, message, extra = {}) {
    super(message);
    this.status = status; this.code = code; this.extra = extra;
  }
}

export class SessionManager {
  constructor({ cfg, runtime, log = console }) {
    this.cfg = cfg;
    this.rt = runtime;
    this.log = log;
    this.sessions = new Map();
    this.perIp = new ConcurrencyCounter();
    this.reaper = null;
    this.closing = false;
  }

  // ---------------------------------------------------------------- lifecycle
  async init() {
    await this.reapOrphans(true);
    this.reaper = setInterval(() => this.reapOrphans(false).catch((e) => this.log.error('reaper', e.message)), this.cfg.reaperIntervalMs);
    this.reaper.unref?.();
  }

  async reapOrphans(all) {
    const list = await this.rt.listManaged();
    const nowSec = Date.now() / 1000;
    for (const c of list) {
      const known = c.id && this.sessions.has(c.id);
      const expired = c.expires && c.expires + 30 < nowSec;
      if (all ? !known : (!known || expired)) {
        this.log.warn?.(`reaping orphan container ${c.name}`);
        await this.rt.remove(c.id || c.name);
      }
    }
  }

  async shutdown() {
    this.closing = true;
    clearInterval(this.reaper);
    await Promise.all([...this.sessions.keys()].map((id) => this.destroy(id, 'shutdown')));
  }

  stats() {
    return { sessions: this.sessions.size, max: this.cfg.maxSessions };
  }

  // ---------------------------------------------------------------- create
  /**
   * @param {{ip:string, upload:Buffer, info:object, args:string[], name:string}} p  (already validated)
   */
  async create({ ip, upload, info, args, name }) {
    if (this.closing) throw new BrokerError(503, 'shutting_down', 'Broker is shutting down.');
    // If this IP already reached its concurrency cap, immediately reap any detached (grace-period)
    // session owned by the same IP so uploading/switching to a new .exe never hits a 15s cooldown 429.
    if (this.perIp.get(ip) >= this.cfg.maxSessionsPerIp) {
      const detachedIds = [];
      for (const [sid, sess] of this.sessions.entries()) {
        if (sess.ip === ip && !sess.ws && !sess.destroyed) detachedIds.push(sid);
      }
      for (const sid of detachedIds) {
        await this.destroy(sid, 'replaced');
      }
    }
    if (this.sessions.size >= this.cfg.maxSessions) {
      throw new BrokerError(503, 'capacity', 'All sandbox slots are busy. Try again shortly.', { retryAfterSec: 30 });
    }
    if (this.perIp.get(ip) >= this.cfg.maxSessionsPerIp) {
      throw new BrokerError(429, 'ip_concurrency', 'You already have maximum running sandbox sessions.', { retryAfterSec: 30 });
    }

    const id = randomBytes(12).toString('hex');
    const token = randomBytes(24).toString('base64url');
    const createdAt = Date.now();
    const expiresAt = createdAt + this.cfg.sessionTtlSec * 1000;
    const s = {
      id, ip, tokenHash: sha(token), createdAt, expiresAt,
      kind: info.kind, arch: info.arch, subsystem: info.subsystem ?? 'gui',
      sha256: info.sha256, size: info.size, name,
      state: 'starting',
      ws: null, capture: null, input: null, scanner: null, scannerBuf: '',
      installedPrograms: [], installedKeys: new Set(),
      seq: 0, audioSeq: 0, lastSent: null, latest: null, lastGeom: null,
      timers: new Set(), disconnectTimer: null, firstConnectTimer: null, destroyed: false,
    };
    this.sessions.set(id, s);
    this.perIp.inc(ip);

    try {
      await this.rt.start({ id, ttlSec: this.cfg.sessionTtlSec + 10, expiresAtEpoch: Math.floor(expiresAt / 1000) });
      await this.waitReady(id);
      const runKind = info.kind === 'exe' && info.subsystem === 'console' ? 'console' : info.kind;
      const r = await this.rt.execIn(id, ['/opt/bridge/receive-and-run.sh', runKind, ...args], {
        input: upload, timeoutMs: this.cfg.uploadTimeoutMs,
      });
      if (r.code !== 0) throw new Error(`launch failed (code ${r.code}): ${r.stderr.toString().slice(0, 300)}`);
      s.state = 'running';
      this.startScanner(s);
    } catch (e) {
      this.log.error(`session ${id} start failed: ${e.message}`);
      await this.destroy(id, 'start_failed');
      throw new BrokerError(502, 'start_failed', 'Could not start the sandbox container.');
    }

    s.hardTtl = setTimeout(() => this.destroy(id, 'ttl'), Math.max(0, expiresAt - Date.now()));
    s.firstConnectTimer = setTimeout(() => this.destroy(id, 'never_connected'), this.cfg.firstConnectMs);
    return { id, token, s };
  }

  async waitReady(id) {
    const deadline = Date.now() + this.cfg.startTimeoutMs;
    while (Date.now() < deadline) {
      const r = await this.rt.execIn(id, ['test', '-f', '/session/ready'], { timeoutMs: 5000 }).catch(() => ({ code: 1 }));
      if (r.code === 0) return;
      await sleep(300);
    }
    throw new Error('container did not become ready in time');
  }

  // ---------------------------------------------------------------- lookup/auth
  authenticate(id, token) {
    const s = this.sessions.get(id);
    if (!s || s.destroyed || typeof token !== 'string' || !token) return null;
    const h = sha(token);
    if (h.length !== s.tokenHash.length) return null;
    return timingSafeEqual(h, s.tokenHash) ? s : null;
  }

  publicInfo(s) {
    return {
      id: s.id, state: s.state, kind: s.kind, arch: s.arch, subsystem: s.subsystem,
      sha256: s.sha256, size: s.size, name: s.name,
      createdAt: s.createdAt, expiresAt: s.expiresAt, screen: this.cfg.screen,
      installedCount: s.installedPrograms.length,
    };
  }

  // ---------------------------------------------------------------- queries & actions
  async screenshot(s) {
    const r = await this.rt.execIn(s.id, ['import', '-display', ':99', '-window', 'root', 'png:-'], { timeoutMs: 15_000, maxBytes: 16 * 1024 * 1024 });
    if (r.code !== 0) throw new BrokerError(502, 'screenshot_failed', 'Screenshot failed.');
    return r.stdout;
  }

  async windows(s) {
    const r = await this.rt.execIn(s.id, ['/opt/bridge/list-windows.sh'], { timeoutMs: 10_000, maxBytes: 256 * 1024 });
    if (r.code !== 0) throw new BrokerError(502, 'windows_failed', 'Window listing failed.');
    return r.stdout.toString('utf8').split('\n').filter(Boolean).slice(0, 200);
  }

  async files(s, { newOnly = false, prefix = '', limit = 2000 } = {}) {
    const [lst, base] = await Promise.all([
      this.rt.execIn(s.id, ['/opt/bridge/list-files.sh'], { timeoutMs: 20_000, maxBytes: 32 * 1024 * 1024 }),
      this.rt.execIn(s.id, ['cat', '/session/baseline.lst'], { timeoutMs: 10_000, maxBytes: 32 * 1024 * 1024 }),
    ]);
    if (lst.code !== 0) throw new BrokerError(502, 'files_failed', 'File listing failed.');
    const baseline = new Set(base.stdout.toString('utf8').split('\0').filter(Boolean));
    const parts = lst.stdout.toString('utf8').split('\0');
    const want = prefix.replace(/\\/g, '/').replace(/^\/+/, '').toLowerCase();
    const out = [];
    let total = 0;
    for (let i = 0; i + 2 < parts.length; i += 3) {
      const path = parts[i];
      if (!path) continue;
      const isNew = !baseline.has(path);
      if (newOnly && !isNew) continue;
      if (want && !path.toLowerCase().startsWith(want)) continue;
      total++;
      if (out.length < limit) out.push({ path, size: Number(parts[i + 1]) || 0, mtime: Math.floor(Number(parts[i + 2]) || 0), new: isNew });
    }
    return { files: out, total, truncated: total > out.length };
  }

  async launchInstalled(s, rawWinPath) {
    const cleanPath = validateWinExePath(rawWinPath);
    if (!cleanPath) {
      throw new BrokerError(400, 'bad_win_path', 'Invalid Windows executable path inside Bottle.');
    }
    const r = await this.rt.execIn(s.id, ['/opt/bridge/launch-installed.py', cleanPath], {
      timeoutMs: 10_000,
      maxBytes: 64 * 1024,
    });
    if (r.code !== 0) {
      let detail = 'Could not launch executable inside Bottle.';
      try {
        const parsed = JSON.parse(r.stderr.toString('utf8').trim());
        if (parsed?.message) detail = parsed.message;
      } catch { /* ignore */ }
      throw new BrokerError(404, 'launch_failed', detail);
    }
    let meta = { ok: true, winPath: cleanPath };
    try {
      meta = { ...meta, ...JSON.parse(r.stdout.toString('utf8').trim()) };
    } catch { /* ignore */ }
    if (s.ws) {
      this.sendJson(s.ws, {
        type: 'program_launched',
        t: 'program_launched',
        winPath: meta.winPath,
        linuxPath: meta.linuxPath ?? '',
      });
    }
    this.log.info?.(`session ${s.id} launched installed program: ${cleanPath}`);
    return meta;
  }

  async runAdditionalExe(s, { upload, info, args = [], name }) {
    if (s.destroyed) throw new BrokerError(410, 'gone', 'Session already ended.');
    const runKind = info.kind === 'exe' && info.subsystem === 'console'
      ? 'console-extra'
      : `${info.kind}-extra`;
    const r = await this.rt.execIn(s.id, ['/opt/bridge/receive-and-run.sh', runKind, ...args], {
      input: upload,
      timeoutMs: this.cfg.uploadTimeoutMs,
    });
    if (r.code !== 0) {
      throw new BrokerError(502, 'run_extra_failed', `Warm Bottle launch failed: ${r.stderr.toString().slice(0, 240)}`);
    }
    s.name = name;
    s.kind = info.kind;
    s.arch = info.arch;
    s.subsystem = info.subsystem ?? 'gui';
    s.sha256 = info.sha256;
    s.size = info.size;
    if (s.ws) {
      this.sendJson(s.ws, {
        type: 'program_launched',
        t: 'program_launched',
        name,
        kind: info.kind,
        arch: info.arch,
        warmReuse: true,
      });
    }
    this.log.info?.(`session ${s.id} warm-reused Bottle for "${name}" (${info.kind}/${info.arch})`);
    return this.publicInfo(s);
  }

  async uploadUserFile(s, folder, filename, buf) {
    if (s.destroyed) throw new BrokerError(410, 'gone', 'Session already ended.');
    const cleanFolder = validateSyncFolder(folder);
    if (!cleanFolder) throw new BrokerError(400, 'bad_folder', 'Allowed folders: Downloads, Desktop, Documents.');
    const baseName = String(filename || 'file.bin')
      .replace(/\\/g, '/')
      .split('/')
      .pop()
      .replace(/[\x00-\x1f:*?"<>|]/g, '_')
      .trim()
      .slice(0, 120);
    if (!baseName || baseName === '.' || baseName === '..') {
      throw new BrokerError(400, 'bad_filename', 'Invalid file name.');
    }
    if (!Buffer.isBuffer(buf) || buf.length === 0) {
      throw new BrokerError(400, 'empty_file', 'Empty file.');
    }
    if (buf.length > 16 * 1024 * 1024) {
      throw new BrokerError(413, 'too_large', 'Sync file exceeds 16 MiB.');
    }
    const py = [
      'import os, sys',
      'folder, name = sys.argv[1], sys.argv[2]',
      'prefix = os.environ.get("WINEPREFIX", "/opt/bottles/default-software")',
      'dst_dir = os.path.join(prefix, "drive_c", "users", "wineuser", folder)',
      'os.makedirs(dst_dir, exist_ok=True)',
      'marker = f"/tmp/host_sync_{folder}_{name}"',
      'open(marker, "wb").close()',
      'data = sys.stdin.buffer.read()',
      'dst = os.path.join(dst_dir, name)',
      'tmp = dst + ".tmp"',
      'with open(tmp, "wb") as f: f.write(data)',
      'os.replace(tmp, dst)',
      'print(len(data))',
    ].join('; ');
    const r = await this.rt.execIn(s.id, ['python3', '-c', py, cleanFolder, baseName], {
      input: buf,
      timeoutMs: 20_000,
      maxBytes: 4096,
    });
    if (r.code !== 0) {
      throw new BrokerError(502, 'upload_sync_failed', `Bottle file sync failed: ${r.stderr.toString().slice(0, 200)}`);
    }
    return {
      ok: true,
      folder: cleanFolder,
      name: baseName,
      relPath: `users/wineuser/${cleanFolder}/${baseName}`,
      size: buf.length,
    };
  }

  async downloadUserFile(s, relPath) {
    if (s.destroyed) throw new BrokerError(410, 'gone', 'Session already ended.');
    const cleanRel = validateRelativeDriveCPath(relPath);
    if (!cleanRel) throw new BrokerError(400, 'bad_path', 'Invalid Bottle file path.');
    const py = [
      'import os, sys',
      'rel = sys.argv[1]',
      'prefix = os.environ.get("WINEPREFIX", "/opt/bottles/default-software")',
      'base = os.path.realpath(os.path.join(prefix, "drive_c"))',
      'target = os.path.realpath(os.path.join(base, rel))',
      'if not target.startswith(base + os.sep) or not os.path.isfile(target): sys.exit(44)',
      'sz = os.path.getsize(target)',
      'if sz > 16 * 1024 * 1024: sys.exit(45)',
      'with open(target, "rb") as f: sys.stdout.buffer.write(f.read())',
    ].join('; ');
    const r = await this.rt.execIn(s.id, ['python3', '-c', py, cleanRel], {
      timeoutMs: 15_000,
      maxBytes: 16 * 1024 * 1024 + 4096,
    });
    if (r.code === 44) throw new BrokerError(404, 'not_found', 'File not found in Bottle.');
    if (r.code === 45) throw new BrokerError(413, 'too_large', 'File exceeds 16 MiB sync limit.');
    if (r.code !== 0) throw new BrokerError(502, 'download_sync_failed', 'Could not read Bottle file.');
    return { name: cleanRel.split('/').pop() || 'file.bin', data: r.stdout };
  }

  // ---------------------------------------------------------------- Bottles Program Scanner
  startScanner(s) {
    if (s.scanner || s.destroyed) return;
    s.scanner = this.rt.spawnIn(s.id, ['/opt/bridge/scanner.py']);
    s.scanner.stdout.on('data', (chunk) => {
      s.scannerBuf += chunk.toString('utf8');
      if (s.scannerBuf.length > 2 * 1024 * 1024) {
        s.scannerBuf = '';
        return;
      }
      let nl;
      while ((nl = s.scannerBuf.indexOf('\n')) >= 0) {
        const line = s.scannerBuf.slice(0, nl).trim();
        s.scannerBuf = s.scannerBuf.slice(nl + 1);
        if (!line) continue;
        try {
          const evt = JSON.parse(line);
          if (evt?.type === 'program_installed' && typeof evt.winPath === 'string' && typeof evt.name === 'string') {
            const key = evt.winPath.toLowerCase();
            if (s.installedKeys.has(key)) continue;
            s.installedKeys.add(key);
            const prog = {
              type: 'program_installed',
              t: 'program_installed',
              name: String(evt.name).slice(0, 120),
              winPath: String(evt.winPath).slice(0, 260),
              linuxPath: String(evt.linuxPath ?? '').slice(0, 512),
              iconPngBase64: String(evt.iconPngBase64 ?? ''),
            };
            s.installedPrograms.push(prog);
            this.log.info?.(`session ${s.id} program_installed: "${prog.name}" -> ${prog.winPath}`);
            if (s.ws) this.sendJson(s.ws, prog);
          }
        } catch (e) {
          this.log.warn?.(`session ${s.id} scanner parse error: ${e.message}`);
        }
      }
    });
    s.scanner.stderr.on('data', (d) => this.log.warn?.(`session ${s.id} scanner: ${d.toString().trim().slice(0, 200)}`));
    s.scanner.on('close', () => { s.scanner = null; });
  }

  // ---------------------------------------------------------------- streaming
  attach(s, ws, ip) {
    void ip;
    if (s.destroyed) { ws.close(1011, 'gone'); return false; }
    if (s.ws) { this.sendJson(ws, { t: 'error', type: 'error', code: 'busy', message: 'Session already has a viewer.' }); ws.close(1008, 'busy'); return false; }
    s.ws = ws;
    clearTimeout(s.firstConnectTimer);
    clearTimeout(s.disconnectTimer);
    this.startPipes(s);
    this.startScanner(s);

    this.sendJson(ws, {
      t: 'ready', type: 'ready', v: 1,
      id: s.id, name: s.name, arch: s.arch,
      w: this.cfg.screen.w, h: this.cfg.screen.h, fps: this.cfg.fps,
      rootless: true,
      expiresAt: s.expiresAt, kind: s.kind, sha256: s.sha256,
    });
    if (s.lastGeom) this.sendJson(ws, s.lastGeom);
    if (s.lastSent) this.sendFrame(s, s.lastSent, true);
    for (const prog of s.installedPrograms) {
      this.sendJson(ws, prog);
    }

    s.ttlTick = setInterval(() => this.sendJson(ws, { t: 'ttl', type: 'ttl', remainingMs: Math.max(0, s.expiresAt - Date.now()) }), 5000);
    s.flushTick = setInterval(() => { if (s.latest) this.sendFrame(s, s.latest); }, 50);

    let windowStart = Date.now(); let count = 0;
    ws.on('message', (data, isBinary) => {
      if (isBinary) { ws.close(1003, 'text only'); return; }
      const nowMs = Date.now();
      if (nowMs - windowStart >= 1000) { windowStart = nowMs; count = 0; }
      if (++count > this.cfg.wsMaxMsgsPerSec) { ws.close(1008, 'rate'); return; }
      const p = parseClientMessage(data.toString('utf8'), this.cfg.screen);
      if (!p.ok) return;
      const m = p.msg;
      if (p.input) {
        this.writeInput(s, m);
      } else if (m.t === 'launch_installed') {
        this.launchInstalled(s, m.winPath).catch((e) => {
          this.sendJson(ws, {
            t: 'error',
            type: 'error',
            code: e.code ?? 'launch_failed',
            message: e.message ?? 'Could not launch program.',
          });
        });
      } else if (m.t === 'ping') {
        this.sendJson(ws, { t: 'pong', type: 'pong' });
      } else if (m.t === 'end') {
        this.destroy(s.id, 'ended');
      }
    });
    const onGone = () => this.detach(s, ws);
    ws.on('close', onGone);
    ws.on('error', onGone);
    return true;
  }

  detach(s, ws) {
    if (s.ws !== ws) return;
    s.ws = null;
    clearInterval(s.ttlTick); clearInterval(s.flushTick);
    if (s.destroyed) return;
    clearTimeout(s.disconnectTimer);
    s.disconnectTimer = setTimeout(() => this.destroy(s.id, 'disconnect'), this.cfg.disconnectGraceMs);
  }

  startPipes(s) {
    if (s.capture) return;
    const c = this.cfg;
    s.capture = this.rt.spawnIn(s.id, ['/opt/bridge/capture-agent.py']);
    const splitter = new AmFrameSplitter(({ kind, w, h, payload }) => {
      if (kind === 1) {
        this.onFrame(s, { w, h, jpeg: payload });
      } else if (kind === 2) {
        try {
          const geom = JSON.parse(payload.toString('utf8'));
          s.lastGeom = geom;
          if (geom.count === 0) {
            s.lastSent = null;
            s.latest = null;
          }
          if (s.ws) this.sendJson(s.ws, geom);
        } catch (e) {
          this.log.warn?.(`session ${s.id}: bad geom json: ${e.message}`);
        }
      } else if (kind === 3 || kind === 4) {
        try {
          const evt = JSON.parse(payload.toString('utf8'));
          if (s.ws) this.sendJson(s.ws, evt);
        } catch (e) {
          this.log.warn?.(`session ${s.id}: bad watcher json (kind=${kind}): ${e.message}`);
        }
      } else if (kind === 5) {
        const ws = s.ws;
        if (ws && ws.readyState === 1 && ws.bufferedAmount < c.wsMaxBufferedBytes) {
          ws.send(encodeAudioFrame(++s.audioSeq, payload, w || 24000, h || 1), { binary: true });
        }
      }
    }, {
      maxFrameBytes: c.maxFrameBytes,
      onError: (e) => this.log.warn?.(`session ${s.id}: ${e.message}`),
    });
    s.capture.stdout.on('data', (d) => splitter.push(d));
    s.capture.stderr.on('data', (d) => this.log.warn?.(`session ${s.id} capture: ${d.toString().trim().slice(0, 200)}`));
    s.capture.on('close', (code) => {
      if (!s.destroyed) {
        this.log.warn?.(`session ${s.id}: capture exited (${code})`);
        if (s.ws) this.sendJson(s.ws, { t: 'error', type: 'error', code: 'capture_exited', message: 'Screen capture stopped.' });
        this.destroy(s.id, 'capture_exited');
      }
    });

    s.input = this.rt.spawnIn(s.id, ['/opt/bridge/input-agent.py'], { stdin: true });
    s.input.stdin.on('error', () => {});
    s.input.stdout.on('data', () => {});
    s.input.stderr.on('data', (d) => this.log.warn?.(`session ${s.id} input: ${d.toString().trim().slice(0, 200)}`));
    s.input.on('close', () => { s.input = null; });
  }

  onFrame(s, frame) {
    const jpeg = Buffer.isBuffer(frame) ? frame : frame.jpeg;
    const w = Buffer.isBuffer(frame) ? 0 : frame.w;
    const h = Buffer.isBuffer(frame) ? 0 : frame.h;
    if (s.lastSent && s.lastSent.w === w && s.lastSent.h === h && s.lastSent.jpeg.equals(jpeg)) {
      s.latest = null;
      return;
    }
    const item = { w, h, jpeg };
    s.latest = item;
    this.sendFrame(s, item);
  }

  sendFrame(s, item, force = false) {
    const ws = s.ws;
    if (!ws || ws.readyState !== 1) return;
    if (!force && ws.bufferedAmount > this.cfg.wsMaxBufferedBytes) return;
    const wire = item.w > 0 && item.h > 0
      ? encodeWindowFrame(++s.seq, item.w, item.h, item.jpeg)
      : encodeFrame(++s.seq, item.jpeg);
    ws.send(wire, { binary: true });
    s.lastSent = item;
    if (s.latest === item) s.latest = null;
  }

  writeInput(s, m) {
    const p = s.input;
    if (!p || !p.stdin.writable) return;
    if (m.t === 'mm' && p.stdin.writableLength > 32 * 1024) return;
    p.stdin.write(JSON.stringify(m) + '\n');
  }

  sendJson(ws, obj) {
    if (ws.readyState === 1) ws.send(JSON.stringify(obj));
  }

  // ---------------------------------------------------------------- teardown
  async destroy(id, reason) {
    const s = this.sessions.get(id);
    if (!s || s.destroyed) return;
    s.destroyed = true;
    s.state = 'destroyed';
    for (const k of ['hardTtl', 'firstConnectTimer', 'disconnectTimer']) clearTimeout(s[k]);
    clearInterval(s.ttlTick); clearInterval(s.flushTick);
    try { s.capture?.kill('SIGKILL'); } catch { /* already gone */ }
    try { s.input?.kill('SIGKILL'); } catch { /* already gone */ }
    try { s.scanner?.kill('SIGKILL'); } catch { /* already gone */ }
    if (s.ws) {
      this.sendJson(s.ws, { t: 'bye', type: 'bye', reason });
      try { s.ws.close(1000, reason); } catch { /* ignore */ }
      s.ws = null;
    }
    this.log.info?.(`session ${id} destroyed: ${reason}`);
    try { await this.rt.remove(id); } catch (e) { this.log.error(`remove ${id}: ${e.message}`); }
    this.sessions.delete(id);
    this.perIp.dec(s.ip);
  }
}
