// Isolated Chromium Compat-Tab Manager (CDP over WebSocket, zero external browser SDK deps).
//
// Renders heavy JS SPAs (code.visualstudio.com, google.com, github.com, etc.) inside a disposable
// headless Chromium profile, streams JPEG frames via CDP `Page.startScreencast` (binary 0x02),
// forwards real pointer/wheel/keyboard/navigation/resize events, intercepts downloads via
// `Browser.setDownloadBehavior` -> `{ type: 'download', url, filename, totalBytes }`, and enforces
// strict SSRF URL validation on every navigation and subresource request.
//
// Security invariant: never bypasses CAPTCHAs or anti-bot challenges; the user interacts with the
// real page directly inside Atlas.
import { spawn } from 'node:child_process';
import { createHash, randomBytes, timingSafeEqual } from 'node:crypto';
import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import WebSocket from 'ws';
import { encodeWindowFrame } from './protocol.mjs';
import { BrokerError } from './sessions.mjs';
import { validatePublicHttpUrl } from './ssrf.mjs';

const sha = (s) => createHash('sha256').update(s).digest();

const CHROME_CANDIDATES = [
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser',
  '/usr/bin/google-chrome',
  '/usr/bin/google-chrome-stable',
];

export function detectChromiumExecutable(cfg = {}, env = process.env) {
  const list = [cfg.chromeBin, env.CHROME_BIN, ...CHROME_CANDIDATES].filter(Boolean);
  for (const bin of list) {
    try {
      if (existsSync(bin)) return bin;
    } catch { /* ignore */ }
  }
  return null;
}

// Map common X11 keysyms (used by Bottle/Atlas WASM input) -> CDP Input.dispatchKeyEvent descriptors.
const X11_SPECIAL_KEYS = new Map([
  [0xff08, { key: 'Backspace', code: 'Backspace', vk: 8 }],
  [0xff09, { key: 'Tab', code: 'Tab', vk: 9 }],
  [0xff0d, { key: 'Enter', code: 'Enter', vk: 13, text: '\r' }],
  [0xff1b, { key: 'Escape', code: 'Escape', vk: 27 }],
  [0xffff, { key: 'Delete', code: 'Delete', vk: 46 }],
  [0xff50, { key: 'Home', code: 'Home', vk: 36 }],
  [0xff51, { key: 'ArrowLeft', code: 'ArrowLeft', vk: 37 }],
  [0xff52, { key: 'ArrowUp', code: 'ArrowUp', vk: 38 }],
  [0xff53, { key: 'ArrowRight', code: 'ArrowRight', vk: 39 }],
  [0xff54, { key: 'ArrowDown', code: 'ArrowDown', vk: 40 }],
  [0xff55, { key: 'PageUp', code: 'PageUp', vk: 33 }],
  [0xff56, { key: 'PageDown', code: 'PageDown', vk: 34 }],
  [0xff57, { key: 'End', code: 'End', vk: 35 }],
  [0xff63, { key: 'Insert', code: 'Insert', vk: 45 }],
  [0xffe1, { key: 'Shift', code: 'ShiftLeft', vk: 16, modBit: 8 }],
  [0xffe2, { key: 'Shift', code: 'ShiftRight', vk: 16, modBit: 8 }],
  [0xffe3, { key: 'Control', code: 'ControlLeft', vk: 17, modBit: 2 }],
  [0xffe4, { key: 'Control', code: 'ControlRight', vk: 17, modBit: 2 }],
  [0xffe9, { key: 'Alt', code: 'AltLeft', vk: 18, modBit: 1 }],
  [0xffea, { key: 'Alt', code: 'AltRight', vk: 18, modBit: 1 }],
  [0xffeb, { key: 'Meta', code: 'MetaLeft', vk: 91, modBit: 4 }],
  [0xffbe, { key: 'F1', code: 'F1', vk: 112 }],
  [0xffbf, { key: 'F2', code: 'F2', vk: 113 }],
  [0xffc0, { key: 'F3', code: 'F3', vk: 114 }],
  [0xffc1, { key: 'F4', code: 'F4', vk: 115 }],
  [0xffc2, { key: 'F5', code: 'F5', vk: 116 }],
  [0xffc3, { key: 'F6', code: 'F6', vk: 117 }],
  [0xffc4, { key: 'F7', code: 'F7', vk: 118 }],
  [0xffc5, { key: 'F8', code: 'F8', vk: 119 }],
  [0xffc6, { key: 'F9', code: 'F9', vk: 120 }],
  [0xffc7, { key: 'F10', code: 'F10', vk: 121 }],
  [0xffc8, { key: 'F11', code: 'F11', vk: 122 }],
  [0xffc9, { key: 'F12', code: 'F12', vk: 123 }],
]);

export function mapKeyMsgToCdp(msg) {
  if (typeof msg.key === 'string' && msg.key.length > 0 && msg.key.length <= 32) {
    const printable = msg.key.length === 1;
    return {
      key: msg.key,
      code: typeof msg.code === 'string' ? msg.code.slice(0, 32) : (printable ? '' : msg.key),
      text: typeof msg.text === 'string' ? msg.text.slice(0, 16) : (printable ? msg.key : (msg.key === 'Enter' ? '\r' : '')),
      vk: Number.isInteger(msg.keyCode) ? msg.keyCode : (printable ? msg.key.toUpperCase().charCodeAt(0) : 0),
      modBit: msg.key === 'Alt' ? 1 : msg.key === 'Control' ? 2 : msg.key === 'Meta' ? 4 : msg.key === 'Shift' ? 8 : 0,
    };
  }
  const ks = msg.ks;
  if (!Number.isInteger(ks)) return null;
  if (X11_SPECIAL_KEYS.has(ks)) {
    const d = X11_SPECIAL_KEYS.get(ks);
    return { key: d.key, code: d.code, text: d.text || '', vk: d.vk, modBit: d.modBit || 0 };
  }
  if ((ks >= 0x20 && ks <= 0x7e) || (ks >= 0xa0 && ks <= 0xff)) {
    const ch = String.fromCharCode(ks);
    return { key: ch, code: '', text: ch, vk: ch.toUpperCase().charCodeAt(0), modBit: 0 };
  }
  if (ks >= 0x01000100 && ks <= 0x0110ffff) {
    const ch = String.fromCodePoint(ks - 0x01000000);
    return { key: ch, code: '', text: ch, vk: 0, modBit: 0 };
  }
  return null;
}

function sanitizeDownloadFilename(raw, fallbackUrl) {
  let name = String(raw || '').trim();
  if (!name && fallbackUrl) {
    try {
      name = decodeURIComponent(new URL(fallbackUrl).pathname.split('/').filter(Boolean).pop() || '');
    } catch { /* ignore */ }
  }
  name = name.replace(/[\\/\x00-\x1f:*?"<>|]/g, '_').replace(/^\.+/, '').slice(0, 120);
  return name || 'download.bin';
}

function fetchLocalJson(port, pathname) {
  return new Promise((resolve, reject) => {
    const req = http.get({ host: '127.0.0.1', port, path: pathname, timeout: 5000 }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        try {
          resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
        } catch (e) {
          reject(e);
        }
      });
    });
    req.on('error', reject);
    req.on('timeout', () => req.destroy(new Error('CDP HTTP timeout')));
  });
}

/** Minimal CDP WebSocket client (zero external dependencies beyond `ws`). */
class CdpClient {
  constructor(ws) {
    this.ws = ws;
    this.nextId = 1;
    this.pending = new Map();
    this.listeners = new Map();
    this.closed = false;

    ws.on('message', (data) => {
      let msg;
      try { msg = JSON.parse(data.toString('utf8')); } catch { return; }
      if (typeof msg.id === 'number') {
        const p = this.pending.get(msg.id);
        if (!p) return;
        this.pending.delete(msg.id);
        if (msg.error) p.reject(new Error(msg.error.message || 'CDP error'));
        else p.resolve(msg.result || {});
      } else if (typeof msg.method === 'string') {
        const set = this.listeners.get(msg.method);
        if (set) {
          for (const fn of set) {
            try { fn(msg.params || {}); } catch { /* ignore */ }
          }
        }
      }
    });

    const onClose = () => {
      if (this.closed) return;
      this.closed = true;
      for (const p of this.pending.values()) p.reject(new Error('CDP connection closed'));
      this.pending.clear();
      const set = this.listeners.get('__close__');
      if (set) for (const fn of set) { try { fn(); } catch { /* ignore */ } }
    };
    ws.on('close', onClose);
    ws.on('error', onClose);
  }

  on(method, fn) {
    let set = this.listeners.get(method);
    if (!set) { set = new Set(); this.listeners.set(method, set); }
    set.add(fn);
  }

  send(method, params = {}) {
    if (this.closed || this.ws.readyState !== 1) {
      return Promise.reject(new Error('CDP closed'));
    }
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (this.pending.delete(id)) reject(new Error(`CDP timeout: ${method}`));
      }, 10_000);
      this.pending.set(id, {
        resolve: (v) => { clearTimeout(timer); resolve(v); },
        reject: (e) => { clearTimeout(timer); reject(e); },
      });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }

  close() {
    this.closed = true;
    try { this.ws.close(); } catch { /* ignore */ }
  }
}

async function launchSystemChromium({ chromeBin, width, height, lang, userDataDir }) {
  const args = [
    '--headless=new',
    '--disable-gpu',
    '--disable-dev-shm-usage',
    '--disable-extensions',
    '--disable-background-networking',
    '--disable-sync',
    '--disable-translate',
    '--no-first-run',
    '--no-default-browser-check',
    '--metrics-recording-only',
    '--mute-audio',
    '--remote-debugging-address=127.0.0.1',
    '--remote-debugging-port=0',
    `--user-data-dir=${userDataDir}`,
    `--window-size=${width},${height}`,
    `--lang=${lang}`,
    'about:blank',
  ];
  if (process.getuid?.() === 0 || process.env.BRIDGE_CHROME_NO_SANDBOX === '1') {
    args.unshift('--no-sandbox', '--disable-setuid-sandbox');
  }

  const proc = spawn(chromeBin, args, {
    stdio: ['ignore', 'ignore', 'pipe'],
    windowsHide: true,
  });

  // Wait for `DevTools listening on ws://127.0.0.1:<port>/devtools/browser/<guid>` on stderr.
  const debugPort = await new Promise((resolve, reject) => {
    let stderrBuf = '';
    let settled = false;
    const timer = setTimeout(() => {
      if (!settled) {
        settled = true;
        try { proc.kill('SIGKILL'); } catch { /* ignore */ }
        reject(new Error('Chromium did not expose CDP debugging port in time.'));
      }
    }, 15_000);

    proc.stderr.on('data', (chunk) => {
      if (settled) return;
      stderrBuf += chunk.toString('utf8');
      if (stderrBuf.length > 32768) stderrBuf = stderrBuf.slice(-16384);
      const m = /DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)\/devtools\/browser\//.exec(stderrBuf);
      if (m) {
        settled = true;
        clearTimeout(timer);
        resolve(Number(m[1]));
      }
    });
    proc.on('error', (e) => {
      if (!settled) {
        settled = true;
        clearTimeout(timer);
        reject(e);
      }
    });
    proc.on('exit', (code) => {
      if (!settled) {
        settled = true;
        clearTimeout(timer);
        reject(new Error(`Chromium exited early (${code}): ${stderrBuf.slice(-240)}`));
      }
    });
  });

  // Discover the initial page target WebSocket URL.
  let pageWsUrl = null;
  for (let i = 0; i < 20; i++) {
    try {
      const targets = await fetchLocalJson(debugPort, '/json/list');
      const page = Array.isArray(targets) ? targets.find((t) => t.type === 'page' && t.webSocketDebuggerUrl) : null;
      if (page) {
        pageWsUrl = page.webSocketDebuggerUrl;
        break;
      }
    } catch { /* retry */ }
    await new Promise((r) => setTimeout(r, 150));
  }
  if (!pageWsUrl) {
    try { proc.kill('SIGKILL'); } catch { /* ignore */ }
    throw new Error('Could not find Chromium CDP page target.');
  }

  const cdpWs = await new Promise((resolve, reject) => {
    const ws = new WebSocket(pageWsUrl, { perMessageDeflate: false });
    const t = setTimeout(() => { ws.terminate(); reject(new Error('CDP WS open timeout')); }, 8000);
    ws.once('open', () => { clearTimeout(t); resolve(ws); });
    ws.once('error', (e) => { clearTimeout(t); reject(e); });
  });

  const cdp = new CdpClient(cdpWs);
  return {
    cdp,
    close: async () => {
      try { await cdp.send('Browser.close'); } catch { /* ignore */ }
      cdp.close();
      try { proc.kill('SIGTERM'); } catch { /* ignore */ }
      setTimeout(() => { try { proc.kill('SIGKILL'); } catch { /* ignore */ } }, 1500).unref?.();
    },
  };
}

export class CompatManager {
  constructor({ cfg, log = console, chromeBin = undefined, launcher = launchSystemChromium, validateUrl = validatePublicHttpUrl } = {}) {
    this.cfg = cfg;
    this.log = log;
    this.chromeBin = chromeBin !== undefined ? chromeBin : detectChromiumExecutable(cfg);
    this.launcher = launcher;
    this.validateUrl = validateUrl;
    this.sessions = new Map();
    this.closing = false;
  }

  isAvailable() {
    return Boolean(this.cfg.compatEnabled) && Boolean(this.chromeBin);
  }

  stats() {
    return {
      enabled: Boolean(this.cfg.compatEnabled),
      available: this.isAvailable(),
      sessions: this.sessions.size,
      max: this.cfg.compatMaxSessions ?? 2,
    };
  }

  authenticate(id, token) {
    const s = this.sessions.get(id);
    if (!s || s.destroyed || typeof token !== 'string' || !token) return null;
    const h = sha(token);
    if (h.length !== s.tokenHash.length) return null;
    return timingSafeEqual(h, s.tokenHash) ? s : null;
  }

  async create({ url, width = 1280, height = 800, lang = 'en-US', ip = 'unknown' }) {
    if (this.closing) {
      throw new BrokerError(503, 'shutting_down', 'Broker is shutting down.');
    }
    if (!this.isAvailable()) {
      throw new BrokerError(
        503,
        'compat_unavailable',
        'Isolated Chromium Compat-Tab runtime is not available on this host.',
      );
    }
    const maxSess = this.cfg.compatMaxSessions ?? 2;
    if (this.sessions.size >= maxSess) {
      throw new BrokerError(503, 'capacity', 'All Compat-Tab browser slots are busy.', { retryAfterSec: 15 });
    }

    const check = await this.validateUrl(url);
    if (!check.ok) {
      throw new BrokerError(check.code === 'bad_url' ? 400 : 403, check.code || 'ssrf_blocked', check.message || 'URL blocked by SSRF shield.');
    }

    const cleanW = Math.max(320, Math.min(1920, Math.round(Number(width) || 1280)));
    const cleanH = Math.max(240, Math.min(1200, Math.round(Number(height) || 800)));
    const cleanLang = String(lang || 'en-US').replace(/[^A-Za-z0-9_-]/g, '').slice(0, 16) || 'en-US';
    const initialUrl = check.parsed.toString();

    const id = randomBytes(12).toString('hex');
    const token = randomBytes(24).toString('base64url');
    const createdAt = Date.now();
    const ttlSec = this.cfg.compatTtlSec ?? 300;
    const expiresAt = createdAt + ttlSec * 1000;
    const tmpBase = mkdtempSync(path.join(os.tmpdir(), `ammqr-compat-${id.slice(0, 8)}-`));
    const userDataDir = path.join(tmpBase, 'profile');
    const downloadDir = path.join(tmpBase, 'downloads');

    const s = {
      id,
      ip,
      tokenHash: sha(token),
      createdAt,
      expiresAt,
      url: initialUrl,
      title: '',
      canBack: false,
      canForward: false,
      loading: true,
      width: cleanW,
      height: cleanH,
      lang: cleanLang,
      tmpBase,
      userDataDir,
      downloadDir,
      browser: null,
      cdp: null,
      ws: null,
      seq: 0,
      mouseButtons: 0,
      keyModifiers: 0,
      lastMouseX: 0,
      lastMouseY: 0,
      hostAllowCache: new Map(), // host -> expireMs (30s)
      pendingDownloads: new Map(),
      hardTtl: null,
      firstConnectTimer: null,
      destroyed: false,
    };
    this.sessions.set(id, s);

    try {
      const browser = await this.launcher({
        chromeBin: this.chromeBin,
        width: cleanW,
        height: cleanH,
        lang: cleanLang,
        userDataDir,
        downloadDir,
        url: initialUrl,
      });
      s.browser = browser;
      s.cdp = browser.cdp;
      await this.setupCdpSession(s);
      await s.cdp.send('Page.navigate', { url: initialUrl });
    } catch (e) {
      this.log.error?.(`compat ${id} launch failed: ${e?.message || e}`);
      await this.destroy(id, 'launch_failed');
      if (e instanceof BrokerError) throw e;
      throw new BrokerError(502, 'compat_launch_failed', 'Failed to start isolated Chromium session.');
    }

    s.hardTtl = setTimeout(() => this.destroy(id, 'ttl'), ttlSec * 1000);
    s.hardTtl.unref?.();
    s.firstConnectTimer = setTimeout(() => this.destroy(id, 'never_connected'), this.cfg.firstConnectMs ?? 45_000);
    s.firstConnectTimer.unref?.();

    this.log.info?.(`compat ${id} created ip=${ip} url=${initialUrl} ${cleanW}x${cleanH}`);
    return {
      ok: true,
      id,
      token,
      wsPath: `/ws/compat?session=${id}`,
      url: initialUrl,
      width: cleanW,
      height: cleanH,
      expiresAt,
    };
  }

  async setupCdpSession(s) {
    const cdp = s.cdp;
    await cdp.send('Page.enable');
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width: s.width,
      height: s.height,
      deviceScaleFactor: 1,
      mobile: false,
    });

    // Enforce SSRF protection on EVERY browser request & redirect inside Chromium.
    await cdp.send('Fetch.enable', {
      patterns: [{ urlPattern: '*', requestStage: 'Request' }],
    });
    cdp.on('Fetch.requestPaused', async ({ requestId, request }) => {
      const reqUrl = String(request?.url || '');
      try {
        if (reqUrl === 'about:blank' || reqUrl.startsWith('data:') || reqUrl.startsWith('blob:')) {
          await cdp.send('Fetch.continueRequest', { requestId });
          return;
        }
        let allowed = false;
        let parsed;
        try { parsed = new URL(reqUrl); } catch { parsed = null; }
        const cacheKey = parsed ? `${parsed.protocol}//${parsed.host}` : '';
        const cachedExp = cacheKey ? s.hostAllowCache.get(cacheKey) : 0;
        if (cachedExp && cachedExp > Date.now() && (parsed.protocol === 'http:' || parsed.protocol === 'https:')) {
          allowed = true;
        } else {
          const check = await this.validateUrl(reqUrl);
          allowed = Boolean(check.ok);
          if (allowed && cacheKey) {
            if (s.hostAllowCache.size > 256) s.hostAllowCache.clear();
            s.hostAllowCache.set(cacheKey, Date.now() + 30_000);
          }
        }
        if (allowed) {
          await cdp.send('Fetch.continueRequest', { requestId });
        } else {
          await cdp.send('Fetch.failRequest', { requestId, errorReason: 'BlockedByClient' });
        }
      } catch { /* session closing or request already handled */ }
    });

    // Real download interception: forward download URL + filename to Atlas client and cancel Chrome disk write.
    try {
      await cdp.send('Browser.setDownloadBehavior', {
        behavior: 'allowAndName',
        downloadPath: s.downloadDir,
        eventsEnabled: true,
      });
    } catch {
      try {
        await cdp.send('Page.setDownloadBehavior', {
          behavior: 'deny',
        });
      } catch { /* ignore */ }
    }

    cdp.on('Browser.downloadWillBegin', async ({ guid, url, suggestedFilename }) => {
      const dlUrl = String(url || '');
      const filename = sanitizeDownloadFilename(suggestedFilename, dlUrl);
      const check = await this.validateUrl(dlUrl).catch(() => ({ ok: false }));
      // Cancel browser-side file write so Atlas/Bottle streams the file cleanly without double-downloading.
      if (guid) {
        cdp.send('Browser.cancelDownload', { guid }).catch(() => {});
      }
      if (!check.ok) {
        if (s.ws) {
          this.sendJson(s.ws, { type: 'error', t: 'error', code: 'ssrf_blocked', message: 'Blocked download from non-public URL.' });
        }
        return;
      }
      const evt = {
        type: 'download',
        t: 'download',
        url: check.parsed.toString(),
        filename,
        totalBytes: 0,
      };
      s.pendingDownloads.set(guid || filename, evt);
      if (s.ws) this.sendJson(s.ws, evt);
    });

    cdp.on('Browser.downloadProgress', ({ guid, totalBytes }) => {
      if (!guid || !s.pendingDownloads.has(guid)) return;
      const prev = s.pendingDownloads.get(guid);
      if (Number.isFinite(totalBytes) && totalBytes > 0 && prev.totalBytes === 0) {
        prev.totalBytes = totalBytes;
      }
    });

    // Navigation & loading metadata updates -> emit `meta` JSON to Atlas client.
    const refreshMeta = async (loadingOverride = null) => {
      if (s.destroyed) return;
      if (typeof loadingOverride === 'boolean') s.loading = loadingOverride;
      try {
        const hist = await cdp.send('Page.getNavigationHistory');
        const idx = Number(hist?.currentIndex ?? 0);
        const entries = Array.isArray(hist?.entries) ? hist.entries : [];
        const cur = entries[idx];
        if (cur) {
          if (cur.url && cur.url !== 'about:blank') s.url = cur.url;
          s.title = String(cur.title || '').slice(0, 200);
        }
        s.canBack = idx > 0;
        s.canForward = idx >= 0 && idx + 1 < entries.length;
      } catch { /* ignore */ }
      if (s.ws) {
        this.sendJson(s.ws, {
          type: 'meta',
          t: 'meta',
          title: s.title,
          url: s.url,
          canBack: s.canBack,
          canForward: s.canForward,
          loading: s.loading,
        });
      }
    };

    cdp.on('Page.frameStartedLoading', () => { refreshMeta(true); });
    cdp.on('Page.frameStoppedLoading', () => { refreshMeta(false); });
    cdp.on('Page.frameNavigated', ({ frame }) => {
      if (!frame?.parentId && frame?.url && frame.url !== 'about:blank') {
        s.url = frame.url;
        refreshMeta(null);
      }
    });
    cdp.on('Page.navigatedWithinDocument', ({ url }) => {
      if (url && url !== 'about:blank') {
        s.url = url;
        refreshMeta(false);
      }
    });
    cdp.on('Page.loadEventFired', () => { refreshMeta(false); });

    // Screencast frames -> binary 0x02 (`encodeWindowFrame`) over WS!
    cdp.on('Page.screencastFrame', ({ data, metadata, sessionId }) => {
      cdp.send('Page.screencastFrameAck', { sessionId }).catch(() => {});
      const ws = s.ws;
      if (!ws || ws.readyState !== 1) return;
      if (ws.bufferedAmount > (this.cfg.wsMaxBufferedBytes ?? 1024 * 1024)) return;
      if (typeof data !== 'string' || !data) return;
      const jpeg = Buffer.from(data, 'base64');
      const w = Math.max(1, Math.min(4096, Math.round(metadata?.deviceWidth || s.width)));
      const h = Math.max(1, Math.min(4096, Math.round(metadata?.deviceHeight || s.height)));
      ws.send(encodeWindowFrame(++s.seq, w, h, jpeg), { binary: true });
    });

    cdp.on('__close__', () => {
      if (!s.destroyed) this.destroy(s.id, 'browser_closed');
    });
  }

  async startScreencast(s) {
    if (s.destroyed || !s.cdp) return;
    const seqBefore = s.seq;
    try {
      await s.cdp.send('Page.startScreencast', {
        format: 'jpeg',
        quality: 82,
        maxWidth: s.width,
        maxHeight: s.height,
        everyNthFrame: 1,
      });
      // Kick an immediate frame if the page already finished painting before WS attached
      setTimeout(async () => {
        if (s.destroyed || !s.cdp || !s.ws || s.ws.readyState !== 1 || s.seq !== seqBefore) return;
        try {
          const snap = await s.cdp.send('Page.captureScreenshot', { format: 'jpeg', quality: 82 });
          if (snap?.data && !s.destroyed && s.ws && s.ws.readyState === 1 && s.seq === seqBefore) {
            const jpeg = Buffer.from(snap.data, 'base64');
            s.ws.send(encodeWindowFrame(++s.seq, s.width, s.height, jpeg), { binary: true });
          }
        } catch { /* ignore */ }
      }, 350).unref?.();
    } catch (e) {
      this.log.warn?.(`compat ${s.id} startScreencast: ${e?.message || e}`);
    }
  }

  attach(s, ws) {
    if (s.destroyed) { ws.close(1011, 'gone'); return false; }
    if (s.ws) {
      this.sendJson(ws, { type: 'error', t: 'error', code: 'busy', message: 'Compat-Tab session already has a viewer.' });
      ws.close(1008, 'busy');
      return false;
    }
    s.ws = ws;
    clearTimeout(s.firstConnectTimer);

    this.sendJson(ws, {
      type: 'ready',
      t: 'ready',
      v: 1,
      id: s.id,
      url: s.url,
      w: s.width,
      h: s.height,
      expiresAt: s.expiresAt,
    });
    this.sendJson(ws, {
      type: 'meta',
      t: 'meta',
      title: s.title,
      url: s.url,
      canBack: s.canBack,
      canForward: s.canForward,
      loading: s.loading,
    });

    this.startScreencast(s);

    let windowStart = Date.now();
    let count = 0;
    const maxPerSec = this.cfg.wsMaxMsgsPerSec ?? 240;

    ws.on('message', (data, isBinary) => {
      if (isBinary) { ws.close(1003, 'text only'); return; }
      const nowMs = Date.now();
      if (nowMs - windowStart >= 1000) { windowStart = nowMs; count = 0; }
      if (++count > maxPerSec) { ws.close(1008, 'rate'); return; }
      const raw = data.toString('utf8');
      if (raw.length > 8192) return;
      let msg;
      try { msg = JSON.parse(raw); } catch { return; }
      if (!msg || typeof msg !== 'object' || Array.isArray(msg)) return;
      this.handleClientCommand(s, msg).catch((e) => {
        this.log.warn?.(`compat ${s.id} cmd error: ${e?.message || e}`);
      });
    });

    const onDisconnect = () => {
      if (s.ws === ws) s.ws = null;
      // Clean browser close on disconnect!
      this.destroy(s.id, 'disconnect');
    };
    ws.on('close', onDisconnect);
    ws.on('error', onDisconnect);
    return true;
  }

  async handleClientCommand(s, msg) {
    if (s.destroyed || !s.cdp) return;
    const kind = typeof msg.t === 'string' ? msg.t : (typeof msg.type === 'string' ? msg.type : '');
    const cdp = s.cdp;
    const clampX = (v) => Math.max(0, Math.min(s.width - 1, Math.round(Number(v) || 0)));
    const clampY = (v) => Math.max(0, Math.min(s.height - 1, Math.round(Number(v) || 0)));
    const btnName = (b) => (b === 1 ? 'middle' : b === 2 ? 'right' : 'left');
    const btnMask = (b) => (b === 1 ? 4 : b === 2 ? 2 : 1);

    switch (kind) {
      case 'ping':
        if (s.ws) this.sendJson(s.ws, { type: 'pong', t: 'pong' });
        return;

      case 'end':
        await this.destroy(s.id, 'ended');
        return;

      case 'nav': {
        const target = String(msg.url || '').trim();
        const check = await this.validateUrl(target);
        if (!check.ok) {
          if (s.ws) {
            this.sendJson(s.ws, {
              type: 'error',
              t: 'error',
              code: check.code || 'ssrf_blocked',
              message: check.message || 'Navigation URL blocked by SSRF shield.',
            });
          }
          return;
        }
        await cdp.send('Page.navigate', { url: check.parsed.toString() });
        return;
      }

      case 'back':
      case 'forward': {
        const hist = await cdp.send('Page.getNavigationHistory');
        const idx = Number(hist?.currentIndex ?? 0);
        const entries = Array.isArray(hist?.entries) ? hist.entries : [];
        const nextIdx = kind === 'back' ? idx - 1 : idx + 1;
        if (nextIdx >= 0 && nextIdx < entries.length) {
          await cdp.send('Page.navigateToHistoryEntry', { entryId: entries[nextIdx].id });
        }
        return;
      }

      case 'reload':
        await cdp.send('Page.reload', { ignoreCache: Boolean(msg.hard) });
        return;

      case 'resize': {
        const nw = Math.max(320, Math.min(1920, Math.round(Number(msg.w ?? msg.width) || s.width)));
        const nh = Math.max(240, Math.min(1200, Math.round(Number(msg.h ?? msg.height) || s.height)));
        if (nw === s.width && nh === s.height) return;
        s.width = nw;
        s.height = nh;
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width: nw,
          height: nh,
          deviceScaleFactor: 1,
          mobile: false,
        });
        await cdp.send('Page.stopScreencast').catch(() => {});
        await this.startScreencast(s);
        return;
      }

      case 'mm': {
        const x = clampX(msg.x);
        const y = clampY(msg.y);
        s.lastMouseX = x;
        s.lastMouseY = y;
        await cdp.send('Input.dispatchMouseEvent', {
          type: 'mouseMoved',
          x,
          y,
          buttons: s.mouseButtons,
          modifiers: s.keyModifiers,
        });
        return;
      }

      case 'md': {
        const x = clampX(msg.x);
        const y = clampY(msg.y);
        const b = Number.isInteger(msg.b) ? msg.b : 0;
        s.lastMouseX = x;
        s.lastMouseY = y;
        s.mouseButtons |= btnMask(b);
        await cdp.send('Input.dispatchMouseEvent', {
          type: 'mousePressed',
          button: btnName(b),
          x,
          y,
          clickCount: 1,
          buttons: s.mouseButtons,
          modifiers: s.keyModifiers,
        });
        return;
      }

      case 'mu': {
        const x = clampX(msg.x);
        const y = clampY(msg.y);
        const b = Number.isInteger(msg.b) ? msg.b : 0;
        s.lastMouseX = x;
        s.lastMouseY = y;
        s.mouseButtons &= ~btnMask(b);
        await cdp.send('Input.dispatchMouseEvent', {
          type: 'mouseReleased',
          button: btnName(b),
          x,
          y,
          clickCount: 1,
          buttons: s.mouseButtons,
          modifiers: s.keyModifiers,
        });
        return;
      }

      case 'dc': {
        const x = clampX(msg.x);
        const y = clampY(msg.y);
        const b = Number.isInteger(msg.b) ? msg.b : 0;
        await cdp.send('Input.dispatchMouseEvent', {
          type: 'mousePressed',
          button: btnName(b),
          x,
          y,
          clickCount: 2,
          modifiers: s.keyModifiers,
        });
        await cdp.send('Input.dispatchMouseEvent', {
          type: 'mouseReleased',
          button: btnName(b),
          x,
          y,
          clickCount: 2,
          modifiers: s.keyModifiers,
        });
        return;
      }

      case 'wh': {
        const x = msg.x !== undefined ? clampX(msg.x) : s.lastMouseX;
        const y = msg.y !== undefined ? clampY(msg.y) : s.lastMouseY;
        const dx = Math.max(-1000, Math.min(1000, Math.round(Number(msg.dx) || 0)));
        const rawDy = Number(msg.dy) || 0;
        // Scale tiny -1/+1 ticks to smooth pixels, keep larger DOM deltaY as-is.
        const dy = Math.abs(rawDy) <= 3 && rawDy !== 0
          ? rawDy * 100
          : Math.max(-1000, Math.min(1000, Math.round(rawDy)));
        if (dx === 0 && dy === 0) return;
        await cdp.send('Input.dispatchMouseEvent', {
          type: 'mouseWheel',
          x,
          y,
          deltaX: dx,
          deltaY: dy,
          modifiers: s.keyModifiers,
        });
        return;
      }

      case 'kd':
      case 'ku': {
        const k = mapKeyMsgToCdp(msg);
        if (!k) return;
        if (k.modBit) {
          if (kind === 'kd') s.keyModifiers |= k.modBit;
          else s.keyModifiers &= ~k.modBit;
        }
        const mods = Number.isInteger(msg.modifiers) ? msg.modifiers : s.keyModifiers;
        if (kind === 'kd') {
          await cdp.send('Input.dispatchKeyEvent', {
            type: k.text ? 'keyDown' : 'rawKeyDown',
            key: k.key,
            code: k.code,
            text: k.text || undefined,
            unmodifiedText: k.text || undefined,
            windowsVirtualKeyCode: k.vk || undefined,
            nativeVirtualKeyCode: k.vk || undefined,
            modifiers: mods,
          });
        } else {
          await cdp.send('Input.dispatchKeyEvent', {
            type: 'keyUp',
            key: k.key,
            code: k.code,
            windowsVirtualKeyCode: k.vk || undefined,
            nativeVirtualKeyCode: k.vk || undefined,
            modifiers: mods,
          });
        }
        return;
      }

      case 'text':
      case 'insert_text': {
        if (typeof msg.text === 'string' && msg.text.length > 0 && msg.text.length <= 2048) {
          await cdp.send('Input.insertText', { text: msg.text });
        }
        return;
      }

      default:
        return;
    }
  }

  sendJson(ws, obj) {
    if (ws && ws.readyState === 1) ws.send(JSON.stringify(obj));
  }

  async destroy(id, reason = 'ended') {
    const s = this.sessions.get(id);
    if (!s || s.destroyed) return;
    s.destroyed = true;
    clearTimeout(s.hardTtl);
    clearTimeout(s.firstConnectTimer);
    if (s.ws) {
      this.sendJson(s.ws, { type: 'bye', t: 'bye', reason });
      try { s.ws.close(1000, reason); } catch { /* ignore */ }
      s.ws = null;
    }
    this.sessions.delete(id);
    try { await s.browser?.close?.(); } catch { /* ignore */ }
    try { rmSync(s.tmpBase, { recursive: true, force: true }); } catch { /* ignore */ }
    this.log.info?.(`compat ${id} destroyed: ${reason}`);
  }

  async shutdown() {
    this.closing = true;
    await Promise.all([...this.sessions.keys()].map((id) => this.destroy(id, 'shutdown')));
  }
}
