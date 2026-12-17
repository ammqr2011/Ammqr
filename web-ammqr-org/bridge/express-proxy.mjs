/**
 * Zero-dependency Express 5 + Node http.Server reverse-proxy helper for the Live Wine Bottle Broker
 * and Isolated Chromium Compat-Tab Bridge.
 *
 * Proxies:
 *   - HTTP REST & raw binary PE/MSI uploads / URL runs: `/api/v1/bottle/*`       -> `http://127.0.0.1:4490/api/v1/bottle/*`
 *   - Isolated Chromium Compat-Tab sessions:            `/api/v1/atlas/compat/*` -> `http://127.0.0.1:4490/api/v1/atlas/compat/*`
 *   - WebSocket Bottle stream & XTEST input:            `/ws/bottle`             -> `ws://127.0.0.1:4490/ws/bottle`
 *   - WebSocket Compat-Tab screencast & CDP input:      `/ws/compat`             -> `ws://127.0.0.1:4490/ws/compat`
 *
 * Example wiring in `web-ammqr-org/server/index.mjs`:
 *   import { registerBottleProxy } from '../bridge/express-proxy.mjs';
 *   // Mount before `app.use('/api', notFound)` (ideally before `express.json()`, though both work):
 *   const detachWs = registerBottleProxy(app, httpServer, { brokerHost: '127.0.0.1', brokerPort: 4490 });
 */
import http from 'node:http';
import net from 'node:net';

const FORWARDED_REQ_HEADERS = [
  'authorization',
  'content-type',
  'content-length',
  'origin',
  'x-filename',
  'x-folder',
  'x-run-args',
  'accept',
  'user-agent',
];

const HOP_BY_HOP_HEADERS = new Set([
  'connection',
  'keep-alive',
  'proxy-authenticate',
  'proxy-authorization',
  'te',
  'trailer',
  'transfer-encoding',
  'upgrade',
]);

function buildForwardedFor(req) {
  const peer = req.socket?.remoteAddress || '';
  const existing = req.headers['x-forwarded-for'];
  if (existing && peer) return `${existing}, ${peer}`;
  return existing || peer || '127.0.0.1';
}

/**
 * Creates an Express middleware forwarding `/api/v1/bottle/*` (or `/api/v1/atlas/compat/*`)
 * requests — including streaming up to 512 MiB raw `.exe` / `.msi` uploads and `from-url` / `run-url`
 * streaming sessions — directly to the local Bridge Broker (`127.0.0.1:4490`).
 *
 * @param {{ brokerHost?: string, brokerPort?: number, timeoutMs?: number, unavailableCode?: string, serviceLabel?: string }} [options]
 */
export function createBottleHttpProxy(options = {}) {
  const brokerHost = options.brokerHost || process.env.BOTTLE_BROKER_HOST || '127.0.0.1';
  const brokerPort = Number(options.brokerPort || process.env.BOTTLE_BROKER_PORT || 4490);
  const timeoutMs = Number(options.timeoutMs || 180_000);
  const unavailableCode = options.unavailableCode || 'broker_unavailable';
  const serviceLabel = options.serviceLabel || 'Live Wine Bottle Broker';

  return function bottleHttpProxyMiddleware(req, res) {
    const upstreamPath = req.originalUrl || req.url || '/';
    const headers = {
      host: `${brokerHost}:${brokerPort}`,
      'x-forwarded-for': buildForwardedFor(req),
      'x-forwarded-proto': req.protocol || (req.socket?.encrypted ? 'https' : 'http'),
    };
    for (const h of FORWARDED_REQ_HEADERS) {
      if (req.headers[h] !== undefined) headers[h] = req.headers[h];
    }

    // If mounted after express.json() and body was already parsed into an object, re-encode cleanly.
    let preParsedBody = null;
    if (req.readableEnded && req.body !== undefined && req.body !== null) {
      if (Buffer.isBuffer(req.body)) {
        preParsedBody = req.body;
      } else if (typeof req.body === 'object') {
        preParsedBody = Buffer.from(JSON.stringify(req.body), 'utf8');
        headers['content-type'] = 'application/json; charset=utf-8';
      } else if (typeof req.body === 'string') {
        preParsedBody = Buffer.from(req.body, 'utf8');
      }
      if (preParsedBody) headers['content-length'] = String(preParsedBody.length);
    }

    const upstreamReq = http.request(
      {
        host: brokerHost,
        port: brokerPort,
        method: req.method,
        path: upstreamPath,
        headers,
        timeout: timeoutMs,
      },
      (upstreamRes) => {
        const outHeaders = {};
        for (const [k, v] of Object.entries(upstreamRes.headers)) {
          if (!HOP_BY_HOP_HEADERS.has(k.toLowerCase()) && v !== undefined) {
            outHeaders[k] = v;
          }
        }
        res.writeHead(upstreamRes.statusCode || 502, outHeaders);
        upstreamRes.pipe(res);
      },
    );

    upstreamReq.on('timeout', () => {
      upstreamReq.destroy(new Error(`${serviceLabel} upstream timeout`));
    });

    upstreamReq.on('error', (err) => {
      if (res.headersSent) {
        res.destroy();
        return;
      }
      const status = err.code === 'ECONNREFUSED' ? 503 : 502;
      const body = JSON.stringify({
        ok: false,
        code: status === 503 ? unavailableCode : 'broker_gateway_error',
        message:
          status === 503
            ? `${serviceLabel} (${brokerHost}:${brokerPort}) is offline.`
            : `Error communicating with ${serviceLabel}.`,
      });
      res.writeHead(status, {
        'Content-Type': 'application/json; charset=utf-8',
        'Content-Length': Buffer.byteLength(body),
        'Cache-Control': 'no-store',
      });
      res.end(body);
    });

    req.on('aborted', () => upstreamReq.destroy());

    if (preParsedBody) {
      upstreamReq.end(preParsedBody);
    } else {
      req.pipe(upstreamReq);
    }
  };
}

/**
 * Express middleware forwarding `/api/v1/atlas/compat/*` to the Bridge Broker, cleanly reporting
 * `{ ok: false, code: 'compat_unavailable' }` when the broker is offline.
 */
export function createCompatHttpProxy(options = {}) {
  return createBottleHttpProxy({
    ...options,
    unavailableCode: options.unavailableCode || 'compat_unavailable',
    serviceLabel: options.serviceLabel || 'Isolated Chromium Compat-Tab Bridge',
  });
}

function isBottleWsPath(rawUrl) {
  if (typeof rawUrl !== 'string') return false;
  const qIdx = rawUrl.indexOf('?');
  const pathname = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
  return (
    pathname === '/ws/bottle' ||
    pathname.startsWith('/ws/bottle/') ||
    pathname === '/ws/compat' ||
    pathname.startsWith('/ws/compat/') ||
    /^\/api\/v1\/bottle\/sessions\/[0-9a-f]{24}\/stream$/.test(pathname)
  );
}

/**
 * Attaches a low-latency raw TCP WebSocket upgrade tunnel on a Node `http.Server` for `/ws/bottle`.
 * Uses TCP_NODELAY (`setNoDelay(true)`) on both legs for 60 FPS frame & XTEST input responsiveness.
 *
 * @param {import('node:http').Server} httpServer
 * @param {{ brokerHost?: string, brokerPort?: number }} [options]
 * @returns {() => void} detach function
 */
export function attachBottleWsUpgradeProxy(httpServer, options = {}) {
  const brokerHost = options.brokerHost || process.env.BOTTLE_BROKER_HOST || '127.0.0.1';
  const brokerPort = Number(options.brokerPort || process.env.BOTTLE_BROKER_PORT || 4490);

  const onUpgrade = (req, socket, head) => {
    if (!isBottleWsPath(req.url)) return;

    socket.setNoDelay?.(true);
    const upstream = net.connect(brokerPort, brokerHost, () => {
      upstream.setNoDelay(true);
      const lines = [`${req.method || 'GET'} ${req.url} HTTP/${req.httpVersion || '1.1'}`];
      const xff = buildForwardedFor(req);
      let sawXff = false;
      const raw = req.rawHeaders || [];
      for (let i = 0; i + 1 < raw.length; i += 2) {
        const k = raw[i];
        const v = raw[i + 1];
        const low = k.toLowerCase();
        if (low === 'host') {
          lines.push(`Host: ${brokerHost}:${brokerPort}`);
        } else if (low === 'x-forwarded-for') {
          lines.push(`X-Forwarded-For: ${xff}`);
          sawXff = true;
        } else {
          lines.push(`${k}: ${v}`);
        }
      }
      if (!sawXff) lines.push(`X-Forwarded-For: ${xff}`);
      lines.push('', '');
      upstream.write(lines.join('\r\n'));
      if (head && head.length > 0) upstream.write(head);

      upstream.pipe(socket);
      socket.pipe(upstream);
    });

    let closed = false;
    const teardown = () => {
      if (closed) return;
      closed = true;
      upstream.destroy();
      socket.destroy();
    };

    upstream.on('error', () => {
      if (!closed && socket.writable) {
        try {
          socket.write(
            'HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\nContent-Length: 0\r\n\r\n',
          );
        } catch { /* ignore */ }
      }
      teardown();
    });
    socket.on('error', teardown);
    upstream.on('close', teardown);
    socket.on('close', teardown);
  };

  httpServer.on('upgrade', onUpgrade);
  return () => httpServer.off('upgrade', onUpgrade);
}

/**
 * Convenience helper registering `/api/v1/bottle` + `/api/v1/atlas/compat` HTTP proxies on
 * Express `app` and `/ws/bottle` + `/ws/compat` WebSocket upgrade proxies on `httpServer`.
 *
 * @param {import('express').Express} app
 * @param {import('node:http').Server | null} [httpServer]
 * @param {{ mountPath?: string, compatMountPath?: string, brokerHost?: string, brokerPort?: number }} [options]
 */
export function registerBottleProxy(app, httpServer = null, options = {}) {
  const mountPath = options.mountPath || '/api/v1/bottle';
  const compatMountPath = options.compatMountPath || '/api/v1/atlas/compat';
  app.use(mountPath, createBottleHttpProxy(options));
  app.use(compatMountPath, createCompatHttpProxy(options));
  if (httpServer) {
    return attachBottleWsUpgradeProxy(httpServer, options);
  }
  return () => {};
}
