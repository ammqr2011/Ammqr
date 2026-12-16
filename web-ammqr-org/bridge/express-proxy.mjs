/**
 * Zero-dependency Express 5 + Node http.Server reverse-proxy helper for the Live Wine Bottle Broker.
 *
 * Proxies:
 *   - HTTP REST & raw binary PE/MSI uploads: `/api/v1/bottle/*`  -> `http://127.0.0.1:4490/api/v1/bottle/*`
 *   - WebSocket 60 FPS stream & XTEST input: `/ws/bottle`        -> `ws://127.0.0.1:4490/ws/bottle`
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
 * Creates an Express middleware forwarding `/api/v1/bottle/*` requests (including streaming 64 MiB
 * raw `.exe` / `.msi` uploads) directly to the local Bottle Broker (`127.0.0.1:4490`).
 *
 * @param {{ brokerHost?: string, brokerPort?: number, timeoutMs?: number }} [options]
 */
export function createBottleHttpProxy(options = {}) {
  const brokerHost = options.brokerHost || process.env.BOTTLE_BROKER_HOST || '127.0.0.1';
  const brokerPort = Number(options.brokerPort || process.env.BOTTLE_BROKER_PORT || 4490);
  const timeoutMs = Number(options.timeoutMs || 75_000);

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
      upstreamReq.destroy(new Error('Bottle broker upstream timeout'));
    });

    upstreamReq.on('error', (err) => {
      if (res.headersSent) {
        res.destroy();
        return;
      }
      const status = err.code === 'ECONNREFUSED' ? 503 : 502;
      const body = JSON.stringify({
        ok: false,
        code: status === 503 ? 'broker_unavailable' : 'broker_gateway_error',
        message:
          status === 503
            ? `Live Wine Bottle Broker (${brokerHost}:${brokerPort}) is offline.`
            : 'Error communicating with Live Wine Bottle Broker.',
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

function isBottleWsPath(rawUrl) {
  if (typeof rawUrl !== 'string') return false;
  const qIdx = rawUrl.indexOf('?');
  const pathname = qIdx >= 0 ? rawUrl.slice(0, qIdx) : rawUrl;
  return (
    pathname === '/ws/bottle' ||
    pathname.startsWith('/ws/bottle/') ||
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
 * Convenience helper registering both `/api/v1/bottle` HTTP proxy on Express `app` and
 * `/ws/bottle` WebSocket upgrade proxy on `httpServer` (if provided).
 *
 * @param {import('express').Express} app
 * @param {import('node:http').Server | null} [httpServer]
 * @param {{ mountPath?: string, brokerHost?: string, brokerPort?: number }} [options]
 */
export function registerBottleProxy(app, httpServer = null, options = {}) {
  const mountPath = options.mountPath || '/api/v1/bottle';
  app.use(mountPath, createBottleHttpProxy(options));
  if (httpServer) {
    return attachBottleWsUpgradeProxy(httpServer, options);
  }
  return () => {};
}
