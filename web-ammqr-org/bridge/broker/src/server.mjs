import http from 'node:http';
import { readFileSync } from 'node:fs';
import { WebSocketServer } from 'ws';
import { validateUpload, parseArgs, safeDisplayName } from './validate.mjs';
import { WindowLimiter, ConcurrencyCounter, ipBucket, clientIp } from './ratelimit.mjs';
import { BrokerError } from './sessions.mjs';
import { CompatManager } from './compat.mjs';

const ID_RE = /^\/sessions\/([0-9a-f]{24})(\/[a-z-]+(?:\/[a-z-]+)?)?$/;
const COMPAT_ID_RE = /^\/compat\/sessions\/([0-9a-f]{24})$/;
const API_PREFIX = '/api/v1/bottle';
const COMPAT_API_PREFIX = '/api/v1/atlas/compat';

function stripApiPrefix(pathname) {
  if (pathname === API_PREFIX) return '/';
  if (pathname.startsWith(API_PREFIX + '/')) return pathname.slice(API_PREFIX.length);
  if (pathname === COMPAT_API_PREFIX) return '/compat';
  if (pathname.startsWith(COMPAT_API_PREFIX + '/')) return '/compat' + pathname.slice(COMPAT_API_PREFIX.length);
  return pathname;
}

function matchWsUpgrade(rawUrl) {
  const u = new URL(rawUrl, 'http://x');
  const p = stripApiPrefix(u.pathname);
  const mStream = /^\/sessions\/([0-9a-f]{24})\/stream$/.exec(p);
  if (mStream) return { matched: true, kind: 'bottle', id: mStream[1] };
  const mBottleId = /^\/ws\/bottle\/([0-9a-f]{24})$/.exec(u.pathname);
  if (mBottleId) return { matched: true, kind: 'bottle', id: mBottleId[1] };
  if (u.pathname === '/ws/bottle' || u.pathname === '/ws/bottle/') {
    const qId = u.searchParams.get('session') || u.searchParams.get('id') || '';
    if (qId && !/^[0-9a-f]{24}$/.test(qId)) return { matched: false, kind: null, id: null };
    return { matched: true, kind: 'bottle', id: qId || null };
  }
  const mCompatId = /^\/ws\/compat\/([0-9a-f]{24})$/.exec(u.pathname);
  if (mCompatId) return { matched: true, kind: 'compat', id: mCompatId[1] };
  if (u.pathname === '/ws/compat' || u.pathname === '/ws/compat/') {
    const qId = u.searchParams.get('session') || u.searchParams.get('id') || '';
    if (qId && !/^[0-9a-f]{24}$/.test(qId)) return { matched: false, kind: null, id: null };
    return { matched: true, kind: 'compat', id: qId || null };
  }
  return { matched: false, kind: null, id: null };
}

export function createServer({ cfg, manager, compatManager = null, log = console }) {
  const compat = compatManager ?? new CompatManager({ cfg, log });
  const limReq = new WindowLimiter({ windowMs: 60_000, max: cfg.rateRequestsPerMin });
  const limCreateMin = new WindowLimiter({ windowMs: 60_000, max: cfg.rateCreatePerMin });
  const limCreateHour = new WindowLimiter({ windowMs: 3_600_000, max: cfg.rateCreatePerHour });
  const limBytes = new WindowLimiter({ windowMs: 3_600_000, max: cfg.rateBytesPerHour });
  const wsPerIp = new ConcurrencyCounter();
  let uploads = 0;
  let denySha = loadDeny(cfg.denySha256File, log);
  const purge = setInterval(() => [limReq, limCreateMin, limCreateHour, limBytes].forEach((l) => l.purge()), 60_000);
  purge.unref?.();
  process.on?.('SIGHUP', () => { denySha = loadDeny(cfg.denySha256File, log); });

  const originAllowed = (o) => !o || cfg.allowedOrigins.includes(o);

  function cors(req, res) {
    const o = req.headers.origin;
    res.setHeader('Vary', 'Origin');
    if (o && cfg.allowedOrigins.includes(o)) {
      res.setHeader('Access-Control-Allow-Origin', o);
      res.setHeader('Access-Control-Allow-Headers', 'Authorization, Content-Type, X-Filename, X-Folder, X-Run-Args');
      res.setHeader('Access-Control-Allow-Methods', 'GET, POST, DELETE, OPTIONS');
      res.setHeader('Access-Control-Expose-Headers', 'Retry-After');
      res.setHeader('Access-Control-Max-Age', '600');
    }
    res.setHeader('X-Content-Type-Options', 'nosniff');
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('Cross-Origin-Resource-Policy', 'same-site');
  }

  const json = (res, status, obj, headers = {}) => {
    const body = JSON.stringify(obj);
    res.writeHead(status, { 'Content-Type': 'application/json; charset=utf-8', 'Content-Length': Buffer.byteLength(body), ...headers });
    res.end(body);
  };
  const err = (res, status, code, message, extra = {}) => {
    const headers = extra.retryAfterSec ? { 'Retry-After': String(extra.retryAfterSec) } : {};
    json(res, status, { ok: false, code, message, ...extra }, headers);
  };

  function bearer(req) {
    const h = req.headers.authorization ?? '';
    return h.startsWith('Bearer ') ? h.slice(7).trim() : '';
  }

  async function readBody(req, max, idleTimeoutMs) {
    return new Promise((resolve, reject) => {
      const chunks = []; let n = 0; let done = false;
      let timer = null;
      const fin = (fn, v) => { if (!done) { done = true; clearTimeout(timer); fn(v); } };
      const arm = () => {
        clearTimeout(timer);
        timer = setTimeout(() => { fin(reject, new BrokerError(408, 'upload_timeout', 'Upload timed out.')); req.destroy(); }, idleTimeoutMs);
      };
      arm();
      req.on('data', (c) => {
        arm();
        n += c.length;
        if (n > max) { fin(reject, new BrokerError(413, 'too_large', `Upload exceeds ${max} bytes.`)); req.pause(); return; }
        chunks.push(c);
      });
      req.on('end', () => fin(resolve, Buffer.concat(chunks)));
      req.on('error', (e) => fin(reject, e));
      req.on('aborted', () => fin(reject, new BrokerError(400, 'aborted', 'Upload aborted.')));
    });
  }

  async function readJsonBody(req, maxBytes = 8192, timeoutMs = 10_000) {
    const raw = await readBody(req, maxBytes, timeoutMs);
    if (!raw.length) return {};
    try {
      const parsed = JSON.parse(raw.toString('utf8'));
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        throw new BrokerError(400, 'bad_json', 'JSON object expected.');
      }
      return parsed;
    } catch (e) {
      if (e instanceof BrokerError) throw e;
      throw new BrokerError(400, 'bad_json', 'Invalid JSON body.');
    }
  }

  async function handle(req, res) {
    cors(req, res);
    const ip = ipBucket(clientIp(req, cfg.trustProxyHops));
    const url = new URL(req.url, 'http://x');
    const path = stripApiPrefix(url.pathname);

    if (req.method === 'OPTIONS') { res.writeHead(204); return res.end(); }
    if (!originAllowed(req.headers.origin)) return err(res, 403, 'origin', 'Origin not allowed.');

    const rl = limReq.take(ip);
    if (!rl.ok) return err(res, 429, 'rate_limited', 'Too many requests.', { retryAfterSec: rl.retryAfterSec });

    if (req.method === 'GET' && (path === '/healthz' || path === '/health')) {
      const v = await manager.rt.ping().catch(() => null);
      return json(res, v ? 200 : 503, {
        ok: !!v,
        docker: v,
        image: cfg.image,
        ...manager.stats(),
        compat: compat.stats(),
      });
    }

    // --- Isolated Chromium Compat-Tab routes (/compat/* and /api/v1/atlas/compat/*) ---
    if (req.method === 'GET' && (path === '/compat/health' || path === '/compat/status')) {
      return json(res, 200, { ok: true, ...compat.stats() });
    }
    if (req.method === 'POST' && path === '/compat/sessions') {
      const a = limCreateMin.take(ip);
      if (!a.ok) return err(res, 429, 'rate_limited', 'Too many session requests; slow down.', { retryAfterSec: a.retryAfterSec });
      const body = await readJsonBody(req, 8192, 10_000);
      const created = await compat.create({
        url: body.url,
        width: body.width,
        height: body.height,
        lang: body.lang,
        ip,
      });
      return json(res, 201, created);
    }
    const cm = COMPAT_ID_RE.exec(path);
    if (cm) {
      const cs = compat.authenticate(cm[1], bearer(req));
      if (!cs) return err(res, 401, 'unauthorized', 'Unknown Compat-Tab session or bad token.');
      if (req.method === 'DELETE') {
        await compat.destroy(cs.id, 'ended');
        return json(res, 200, { ok: true });
      }
      return err(res, 405, 'method_not_allowed', 'Method not allowed.');
    }

    // --- Live Wine Bottle routes (/sessions/* and /api/v1/bottle/sessions/*) ---
    if (req.method === 'POST' && path === '/sessions') return createSession(req, res, ip);
    if (req.method === 'POST' && path === '/sessions/from-url') return createSessionFromUrlRoute(req, res, ip);

    const m = ID_RE.exec(path);
    if (!m) return err(res, 404, 'not_found', 'Not found.');
    const tok = bearer(req);
    const s = manager.authenticate(m[1], tok);
    if (!s) return err(res, 401, 'unauthorized', 'Unknown session or bad token.');
    const sub = m[2] ?? '';

    if (req.method === 'GET' && sub === '') return json(res, 200, { ok: true, ...manager.publicInfo(s) });
    if (req.method === 'DELETE' && sub === '') { await manager.destroy(s.id, 'ended'); return json(res, 200, { ok: true }); }
    if (req.method === 'GET' && sub === '/programs') {
      return json(res, 200, { ok: true, programs: s.installedPrograms });
    }
    if (req.method === 'POST' && sub === '/launch') {
      const payload = await readJsonBody(req, 2048, 5000);
      const launched = await manager.launchInstalled(s, payload?.winPath);
      return json(res, 200, { ok: true, ...launched });
    }
    if (req.method === 'POST' && sub === '/run-exe') {
      return runExtraExe(req, res, ip, s);
    }
    if (req.method === 'POST' && sub === '/run-url') {
      return runUrlInSessionRoute(req, res, ip, s, tok);
    }
    if (req.method === 'POST' && sub === '/files/upload') {
      const body = await readBody(req, 16 * 1024 * 1024, 30_000);
      const folder = String(req.headers['x-folder'] ?? 'Downloads');
      const filename = safeDisplayName(req.headers['x-filename']);
      const uploaded = await manager.uploadUserFile(s, folder, filename, body);
      return json(res, 200, uploaded);
    }
    if (req.method === 'GET' && sub === '/files/download') {
      const relPath = String(url.searchParams.get('path') ?? '');
      const file = await manager.downloadUserFile(s, relPath);
      const safeName = file.name.replace(/["\\\r\n]/g, '_');
      res.writeHead(200, {
        'Content-Type': 'application/octet-stream',
        'Content-Length': file.data.length,
        'Content-Disposition': `attachment; filename="${safeName}"`,
      });
      return res.end(file.data);
    }
    if (req.method === 'GET' && sub === '/files') {
      const prefix = (url.searchParams.get('prefix') ?? '').slice(0, 200);
      if (prefix.includes('\0') || /(^|[\\/])\.\.([\\/]|$)/.test(prefix)) return err(res, 400, 'bad_prefix', 'Invalid prefix.');
      const r = await manager.files(s, { newOnly: url.searchParams.get('new') === '1', prefix });
      return json(res, 200, { ok: true, root: 'drive_c', ...r });
    }
    if (req.method === 'GET' && sub === '/screenshot') {
      const png = await manager.screenshot(s);
      res.writeHead(200, { 'Content-Type': 'image/png', 'Content-Length': png.length });
      return res.end(png);
    }
    if (req.method === 'GET' && sub === '/windows') return json(res, 200, { ok: true, windows: await manager.windows(s) });
    return err(res, 404, 'not_found', 'Not found.');
  }

  async function createSession(req, res, ip) {
    const a = limCreateMin.take(ip);
    if (!a.ok) return err(res, 429, 'rate_limited', 'Too many upload attempts; slow down.', { retryAfterSec: a.retryAfterSec });

    const declared = Number(req.headers['content-length']);
    if (Number.isFinite(declared) && declared > cfg.maxUploadBytes) {
      res.setHeader('Connection', 'close');
      return err(res, 413, 'too_large', `Upload exceeds ${cfg.maxUploadBytes} bytes.`);
    }
    if (uploads >= cfg.maxConcurrentUploads) return err(res, 503, 'busy', 'Too many uploads in progress.', { retryAfterSec: 5 });

    uploads++;
    let body;
    try {
      body = await readBody(req, cfg.maxUploadBytes, cfg.uploadTimeoutMs);
    } finally { uploads--; }

    // Type is decided strictly by MAGIC BYTES / PE / MSI OLE2 CLSID structure, never by filename.
    const info = validateUpload(body);
    if (!info.ok) return err(res, info.code === 'empty' ? 400 : 415, info.code, info.message);
    if (denySha.has(info.sha256)) return err(res, 403, 'denied', 'This file is blocked.');

    const parsed = parseArgs(req.headers['x-run-args']);
    if (!parsed.ok) return err(res, 400, 'bad_args', 'Run arguments rejected.');
    if (parsed.args.length && !cfg.allowArgs) return err(res, 400, 'args_disabled', 'Run arguments are disabled on this broker.');

    const h = limCreateHour.take(ip);
    if (!h.ok) return err(res, 429, 'rate_limited', 'Hourly sandbox quota reached.', { retryAfterSec: h.retryAfterSec });
    const b = limBytes.take(ip, body.length);
    if (!b.ok) return err(res, 429, 'rate_limited', 'Hourly upload-volume quota reached.', { retryAfterSec: b.retryAfterSec });

    const { id, token, s } = await manager.create({
      ip, upload: body, info, args: parsed.args, name: safeDisplayName(req.headers['x-filename']),
    });
    log.info?.(`session ${id} created ip=${ip} kind=${info.kind} arch=${info.arch} size=${info.size} sha256=${info.sha256}`);
    return json(res, 201, {
      ok: true,
      id,
      token,
      stream: `/sessions/${id}/stream`,
      wsPath: `/ws/bottle?session=${id}`,
      ...manager.publicInfo(s),
      limits: { memoryMb: cfg.memoryMb, cpus: cfg.cpus, pids: cfg.pidsLimit, network: cfg.network, ttlSec: cfg.sessionTtlSec },
    });
  }

  async function createSessionFromUrlRoute(req, res, ip) {
    const a = limCreateMin.take(ip);
    if (!a.ok) return err(res, 429, 'rate_limited', 'Too many session creation attempts; slow down.', { retryAfterSec: a.retryAfterSec });

    const body = await readJsonBody(req, 8192, 10_000);
    const targetUrl = String(body.url || '').trim();
    if (!targetUrl) return err(res, 400, 'bad_url', 'Missing url field.');

    const rawArgs = typeof body.args === 'string' ? body.args : (typeof req.headers['x-run-args'] === 'string' ? req.headers['x-run-args'] : '');
    const parsed = parseArgs(rawArgs);
    if (!parsed.ok) return err(res, 400, 'bad_args', 'Run arguments rejected.');
    if (parsed.args.length && !cfg.allowArgs) return err(res, 400, 'args_disabled', 'Run arguments are disabled on this broker.');

    const h = limCreateHour.take(ip);
    if (!h.ok) return err(res, 429, 'rate_limited', 'Hourly sandbox quota reached.', { retryAfterSec: h.retryAfterSec });

    if (uploads >= cfg.maxConcurrentUploads) return err(res, 503, 'busy', 'Too many transfers in progress.', { retryAfterSec: 5 });

    uploads++;
    let created;
    try {
      created = await manager.createSessionFromUrl({
        url: targetUrl,
        filename: body.filename ? String(body.filename) : undefined,
        clientIp: ip,
        mode: typeof body.mode === 'string' ? body.mode.slice(0, 24) : 'gui',
        args: parsed.args,
        denySha,
      });
    } finally { uploads--; }

    limBytes.take(ip, created.totalBytes || 0);
    const { s, id, token, wsPath, filename, totalBytes, arch, kind, sha256 } = created;
    return json(res, 201, {
      ok: true,
      id,
      token,
      stream: `/sessions/${id}/stream`,
      wsPath,
      filename,
      totalBytes,
      arch,
      kind,
      sha256,
      ...(s ? manager.publicInfo(s) : {}),
      limits: { memoryMb: cfg.memoryMb, cpus: cfg.cpus, pids: cfg.pidsLimit, network: cfg.network, ttlSec: cfg.sessionTtlSec },
    });
  }

  async function runExtraExe(req, res, ip, s) {
    const declared = Number(req.headers['content-length']);
    if (Number.isFinite(declared) && declared > cfg.maxUploadBytes) {
      res.setHeader('Connection', 'close');
      return err(res, 413, 'too_large', `Upload exceeds ${cfg.maxUploadBytes} bytes.`);
    }
    if (uploads >= cfg.maxConcurrentUploads) return err(res, 503, 'busy', 'Too many uploads in progress.', { retryAfterSec: 5 });

    uploads++;
    let body;
    try {
      body = await readBody(req, cfg.maxUploadBytes, cfg.uploadTimeoutMs);
    } finally { uploads--; }

    const info = validateUpload(body);
    if (!info.ok) return err(res, info.code === 'empty' ? 400 : 415, info.code, info.message);
    if (denySha.has(info.sha256)) return err(res, 403, 'denied', 'This file is blocked.');

    const parsed = parseArgs(req.headers['x-run-args']);
    if (!parsed.ok) return err(res, 400, 'bad_args', 'Run arguments rejected.');
    if (parsed.args.length && !cfg.allowArgs) return err(res, 400, 'args_disabled', 'Run arguments are disabled on this broker.');

    const b = limBytes.take(ip, body.length);
    if (!b.ok) return err(res, 429, 'rate_limited', 'Hourly upload-volume quota reached.', { retryAfterSec: b.retryAfterSec });

    const updated = await manager.runAdditionalExe(s, {
      upload: body,
      info,
      args: parsed.args,
      name: safeDisplayName(req.headers['x-filename']),
    });
    return json(res, 200, { ok: true, warmReuse: true, ...updated });
  }

  async function runUrlInSessionRoute(req, res, ip, s, tok) {
    const body = await readJsonBody(req, 8192, 10_000);
    const targetUrl = String(body.url || '').trim();
    if (!targetUrl) return err(res, 400, 'bad_url', 'Missing url field.');

    const rawArgs = typeof body.args === 'string' ? body.args : (typeof req.headers['x-run-args'] === 'string' ? req.headers['x-run-args'] : '');
    const parsed = parseArgs(rawArgs);
    if (!parsed.ok) return err(res, 400, 'bad_args', 'Run arguments rejected.');
    if (parsed.args.length && !cfg.allowArgs) return err(res, 400, 'args_disabled', 'Run arguments are disabled on this broker.');

    if (uploads >= cfg.maxConcurrentUploads) return err(res, 503, 'busy', 'Too many transfers in progress.', { retryAfterSec: 5 });

    uploads++;
    let updated;
    try {
      updated = await manager.runUrlInSession(s.id, tok, {
        url: targetUrl,
        filename: body.filename ? String(body.filename) : undefined,
        args: parsed.args,
        denySha,
      });
    } finally { uploads--; }

    limBytes.take(ip, updated.totalBytes || 0);
    return json(res, 200, { ok: true, warmReuse: true, ...updated });
  }

  const server = http.createServer((req, res) => {
    handle(req, res).catch((e) => {
      if (e instanceof BrokerError) {
        if (!res.headersSent) err(res, e.status, e.code, e.message, e.extra);
        return;
      }
      log.error(`unhandled: ${e?.stack ?? e}`);
      if (!res.headersSent) err(res, 500, 'internal', 'Internal error.');
    });
  });
  server.headersTimeout = 15_000;
  // Rely on per-stream idle timeouts instead of a rigid total request cap so 250-512 MiB transfers succeed cleanly.
  server.requestTimeout = 0;

  const wss = new WebSocketServer({ noServer: true, maxPayload: 65536, perMessageDeflate: false });
  server.on('upgrade', (req, socket, head) => {
    const ip = ipBucket(clientIp(req, cfg.trustProxyHops));
    const reject = (status, msg) => { socket.write(`HTTP/1.1 ${status} ${msg}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n`); socket.destroy(); };
    const up = matchWsUpgrade(req.url);
    if (!up.matched) return reject(404, 'Not Found');
    if (!originAllowed(req.headers.origin)) return reject(403, 'Forbidden');
    if (!limReq.take(ip).ok) return reject(429, 'Too Many Requests');
    if (wsPerIp.get(ip) >= cfg.wsMaxPerIp) return reject(429, 'Too Many Requests');
    wsPerIp.inc(ip);
    let released = false;
    const release = () => { if (!released) { released = true; wsPerIp.dec(ip); } };
    socket.on('close', release);
    wss.handleUpgrade(req, socket, head, (ws) => onSocket(ws, up.kind, up.id, ip));
  });

  function onSocket(ws, wsKind, urlSessionId, ip) {
    // Authentication: the first message must be {"t":"hello","v":1,"token":...} within 5 s.
    const timer = setTimeout(() => ws.close(4401, 'hello timeout'), 5000);
    ws.once('message', (data, isBinary) => {
      clearTimeout(timer);
      const msg = isBinary ? null : JSON.parse(safeText(data) || 'null');
      const kind = msg?.t ?? msg?.type;
      const bodyId = typeof msg?.id === 'string' ? msg.id : (typeof msg?.sessionId === 'string' ? msg.sessionId : null);
      const targetId = urlSessionId || (bodyId && /^[0-9a-f]{24}$/.test(bodyId) ? bodyId : null);
      if (urlSessionId && bodyId && bodyId !== urlSessionId) {
        ws.close(4401, 'session mismatch');
        return;
      }
      if (kind !== 'hello' || msg?.v !== 1 || !targetId) {
        ws.close(4401, 'unauthorized');
        return;
      }
      if (wsKind === 'compat') {
        const cs = compat.authenticate(targetId, msg.token);
        if (!cs) { ws.close(4401, 'unauthorized'); return; }
        compat.attach(cs, ws, ip);
        return;
      }
      const s = manager.authenticate(targetId, msg.token);
      if (!s) { ws.close(4401, 'unauthorized'); return; }
      manager.attach(s, ws, ip);
    });
    ws.on('error', () => {});
  }

  function safeText(data) {
    const t = data.toString('utf8');
    if (t.length > 512) return '';
    try { JSON.parse(t); return t; } catch { return ''; }
  }

  return { server, compat, close: () => { clearInterval(purge); wss.close(); server.close(); } };
}

function loadDeny(file, log) {
  if (!file) return new Set();
  try {
    return new Set(readFileSync(file, 'utf8').split(/\r?\n/).map((l) => l.trim().toLowerCase()).filter((l) => /^[0-9a-f]{64}$/.test(l)));
  } catch (e) {
    log.warn?.(`could not read deny list ${file}: ${e.message}`);
    return new Set();
  }
}
