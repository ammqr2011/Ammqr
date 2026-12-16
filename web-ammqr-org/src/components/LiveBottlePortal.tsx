import React, {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react';
import { domKeyToX11Keysym, type BottleSessionCredentials, type InstalledBottleProgram } from './LiveBottleWindow';

const FRAME_JPEG = 0x01;
const FRAME_WINDOW_JPEG = 0x02;

export interface RemoteWindowGeom {
  w: number;
  h: number;
  title: string;
  count: number;
  resizable: boolean;
}

export interface LiveBottlePortalHandle {
  startBinary: (filename: string, bytes: Uint8Array) => Promise<void>;
  launchInstalled: (winPath: string) => boolean;
  closeActiveWindow: () => void;
  terminateSession: () => void;
  resizeRemote: (w: number, h: number) => void;
  syncLayout: (left: number, top: number, width: number, height: number, visible: boolean, radiusPx: number) => void;
  hasActiveSession: () => boolean;
}

export interface LiveBottlePortalProps {
  apiBaseUrl?: string;
  wsBaseUrl?: string;
  onStatusChange?: (code: number, fps: number) => void;
  onWindowGeom?: (geom: RemoteWindowGeom) => void;
  onWindowClosed?: () => void;
  onProgramInstalled?: (prog: InstalledBottleProgram) => void;
  onRaiseWindow?: () => void;
  onError?: (message: string) => void;
}

function resolveWsEndpoint(wsBaseUrl: string, creds: BottleSessionCredentials): string {
  if (creds.wsUrl) return creds.wsUrl;
  const base = wsBaseUrl.trim() || '/ws/bottle';
  const appendSession = (raw: string) => {
    const sep = raw.includes('?') ? '&' : '?';
    return raw.includes('session=') || raw.includes('/stream') || raw.endsWith(`/${creds.id}`)
      ? raw
      : `${raw}${sep}session=${encodeURIComponent(creds.id)}`;
  };
  if (base.startsWith('ws://') || base.startsWith('wss://')) return appendSession(base);
  if (typeof window !== 'undefined') {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const path = base.startsWith('/') ? base : `/${base}`;
    return appendSession(`${proto}//${window.location.host}${path}`);
  }
  return appendSession(`ws://127.0.0.1:4490${base.startsWith('/') ? base : `/${base}`}`);
}

/**
 * Seamless rootless Wine64/WoW64 viewport portal locked 1:1 inside the native Ammqr OS Prism window.
 * Renders ZERO extra window chrome, ZERO black virtual monitor void, and ZERO full-screen dark backdrop.
 */
export const LiveBottlePortal = forwardRef<LiveBottlePortalHandle, LiveBottlePortalProps>(
  function LiveBottlePortal(
    {
      apiBaseUrl = '/api/v1/bottle',
      wsBaseUrl = '/ws/bottle',
      onStatusChange,
      onWindowGeom,
      onWindowClosed,
      onProgramInstalled,
      onRaiseWindow,
      onError,
    },
    ref,
  ) {
    const wrapRef = useRef<HTMLDivElement>(null);
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const wsRef = useRef<WebSocket | null>(null);
    const credsRef = useRef<BottleSessionCredentials | null>(null);
    const installedCountRef = useRef<number>(0);
    const notifiedInstalledRef = useRef<Set<string>>(new Set());

    const hasFrameRef = useRef<boolean>(false);
    const hadWindowRef = useRef<boolean>(false);
    const remoteGeomRef = useRef<RemoteWindowGeom>({ w: 0, h: 0, title: '', count: 0, resizable: false });
    const latestFrameRef = useRef<{ w: number; h: number; buf: ArrayBuffer } | null>(null);
    const decodingRef = useRef<boolean>(false);
    const frameTimesRef = useRef<number[]>([]);
    const lastFpsPushRef = useRef<number>(0);

    const heldKeysymsRef = useRef<Map<string, number>>(new Map());
    const pendingMoveRef = useRef<{ x: number; y: number } | null>(null);
    const moveRafRef = useRef<number | null>(null);
    const clickTimestampsRef = useRef<number[]>([]);
    const lastResizeSentRef = useRef<{ w: number; h: number; ts: number }>({ w: 0, h: 0, ts: 0 });
    const startSeqRef = useRef<number>(0);

    const [portalMeta, setPortalMeta] = useState<{ state: string; title: string; w: number; h: number }>({
      state: 'idle',
      title: '',
      w: 0,
      h: 0,
    });

    const onStatusRef = useRef(onStatusChange);
    onStatusRef.current = onStatusChange;
    const onGeomRef = useRef(onWindowGeom);
    onGeomRef.current = onWindowGeom;
    const onClosedRef = useRef(onWindowClosed);
    onClosedRef.current = onWindowClosed;
    const onInstalledRef = useRef(onProgramInstalled);
    onInstalledRef.current = onProgramInstalled;
    const onRaiseRef = useRef(onRaiseWindow);
    onRaiseRef.current = onRaiseWindow;
    const onErrRef = useRef(onError);
    onErrRef.current = onError;

    const sendWsJson = useCallback((payload: Record<string, unknown>): boolean => {
      const ws = wsRef.current;
      if (!ws || ws.readyState !== WebSocket.OPEN) return false;
      ws.send(JSON.stringify(payload));
      return true;
    }, []);

    const releaseHeldKeys = useCallback(() => {
      if (heldKeysymsRef.current.size === 0) return;
      for (const ks of heldKeysymsRef.current.values()) {
        sendWsJson({ t: 'ku', ks });
      }
      heldKeysymsRef.current.clear();
    }, [sendWsJson]);

    const deleteSessionRemote = useCallback(
      async (creds: BottleSessionCredentials | null) => {
        if (!creds) return;
        const base = apiBaseUrl.replace(/\/+$/, '');
        try {
          await fetch(`${base}/sessions/${encodeURIComponent(creds.id)}`, {
            method: 'DELETE',
            headers: { Authorization: `Bearer ${creds.token}` },
          });
        } catch {
          // Best-effort cleanup
        }
      },
      [apiBaseUrl],
    );

    const teardownCurrentSession = useCallback(
      async (notifyRemoteDelete: boolean) => {
        releaseHeldKeys();
        if (moveRafRef.current !== null) {
          cancelAnimationFrame(moveRafRef.current);
          moveRafRef.current = null;
        }
        pendingMoveRef.current = null;
        hasFrameRef.current = false;
        hadWindowRef.current = false;
        latestFrameRef.current = null;
        remoteGeomRef.current = { w: 0, h: 0, title: '', count: 0, resizable: false };
        installedCountRef.current = 0;
        notifiedInstalledRef.current.clear();

        const ws = wsRef.current;
        wsRef.current = null;
        if (ws) {
          try {
            if (ws.readyState === WebSocket.OPEN) {
              ws.send(JSON.stringify({ t: 'end' }));
            }
            ws.close(1000, 'ended');
          } catch {
            // ignore
          }
        }
        const prev = credsRef.current;
        credsRef.current = null;
        if (notifyRemoteDelete && prev) {
          await deleteSessionRemote(prev);
        }
        setPortalMeta({ state: 'idle', title: '', w: 0, h: 0 });
      },
      [deleteSessionRemote, releaseHeldKeys],
    );

    const pumpFrameDecode = useCallback(() => {
      if (decodingRef.current || !latestFrameRef.current) return;
      const canvas = canvasRef.current;
      if (!canvas) return;
      const item = latestFrameRef.current;
      latestFrameRef.current = null;
      decodingRef.current = true;

      const blob = new Blob([item.buf], { type: 'image/jpeg' });
      const drawBitmap = (img: ImageBitmap | HTMLImageElement, closeAfter: boolean) => {
        try {
          const nw = 'width' in img ? img.width : item.w;
          const nh = 'height' in img ? img.height : item.h;
          const targetW = item.w > 0 ? item.w : nw;
          const targetH = item.h > 0 ? item.h : nh;
          if (targetW > 0 && targetH > 0) {
            if (canvas.width !== targetW || canvas.height !== targetH) {
              canvas.width = targetW;
              canvas.height = targetH;
            }
            const ctx = canvas.getContext('2d', { alpha: false });
            if (ctx) {
              ctx.drawImage(img, 0, 0, targetW, targetH);
            }
            const first = !hasFrameRef.current;
            hasFrameRef.current = true;
            const now = performance.now();
            const times = frameTimesRef.current;
            times.push(now);
            while (times.length > 0 && now - times[0] > 1000) times.shift();
            if (first || now - lastFpsPushRef.current > 500) {
              lastFpsPushRef.current = now;
              onStatusRef.current?.(2, Math.max(1, times.length));
              if (first) {
                setPortalMeta((m) => ({ ...m, state: 'live', w: targetW, h: targetH }));
              }
            }
          }
        } finally {
          if (closeAfter && 'close' in img && typeof img.close === 'function') {
            img.close();
          }
          decodingRef.current = false;
          if (latestFrameRef.current) pumpFrameDecode();
        }
      };

      if (typeof createImageBitmap === 'function') {
        createImageBitmap(blob)
          .then((bmp) => drawBitmap(bmp, true))
          .catch(() => {
            decodingRef.current = false;
            if (latestFrameRef.current) pumpFrameDecode();
          });
      } else {
        const url = URL.createObjectURL(blob);
        const im = new Image();
        im.onload = () => {
          URL.revokeObjectURL(url);
          drawBitmap(im, false);
        };
        im.onerror = () => {
          URL.revokeObjectURL(url);
          decodingRef.current = false;
          if (latestFrameRef.current) pumpFrameDecode();
        };
        im.src = url;
      }
    }, []);

    const connectWs = useCallback(
      (creds: BottleSessionCredentials, seq: number) => {
        const url = resolveWsEndpoint(wsBaseUrl, creds);
        const ws = new WebSocket(url);
        ws.binaryType = 'arraybuffer';
        wsRef.current = ws;

        const pingTimer = window.setInterval(() => {
          if (ws.readyState === WebSocket.OPEN) {
            ws.send(JSON.stringify({ t: 'ping' }));
          }
        }, 15_000);

        ws.onopen = () => {
          if (startSeqRef.current !== seq) {
            ws.close(1000, 'superseded');
            return;
          }
          ws.send(JSON.stringify({ t: 'hello', v: 1, token: creds.token, id: creds.id }));
        };

        ws.onmessage = (ev) => {
          if (startSeqRef.current !== seq) return;
          if (ev.data instanceof ArrayBuffer) {
            const view = new DataView(ev.data);
            if (ev.data.byteLength <= 6) return;
            const frameType = view.getUint8(0);
            if (frameType === FRAME_WINDOW_JPEG && ev.data.byteLength > 9) {
              const fw = view.getUint16(5, false);
              const fh = view.getUint16(7, false);
              latestFrameRef.current = { w: fw, h: fh, buf: ev.data.slice(9) };
              pumpFrameDecode();
            } else if (frameType === FRAME_JPEG) {
              latestFrameRef.current = { w: 0, h: 0, buf: ev.data.slice(5) };
              pumpFrameDecode();
            }
            return;
          }
          if (typeof ev.data !== 'string') return;
          let msg: Record<string, unknown>;
          try {
            msg = JSON.parse(ev.data) as Record<string, unknown>;
          } catch {
            return;
          }
          const kind = String(msg.type || msg.t || '');
          if (kind === 'ready') {
            onStatusRef.current?.(1, 0);
            setPortalMeta((m) => ({ ...m, state: 'connecting' }));
          } else if (kind === 'window_geom') {
            const geom: RemoteWindowGeom = {
              w: Number(msg.w) || 0,
              h: Number(msg.h) || 0,
              title: String(msg.title || ''),
              count: Number(msg.count) || 0,
              resizable: Boolean(msg.resizable),
            };
            remoteGeomRef.current = geom;
            if (geom.count > 0 && geom.w >= 24 && geom.h >= 18) {
              hadWindowRef.current = true;
              onGeomRef.current?.(geom);
              setPortalMeta({ state: hasFrameRef.current ? 'live' : 'connecting', title: geom.title, w: geom.w, h: geom.h });
            } else if (geom.count === 0 && hadWindowRef.current) {
              hadWindowRef.current = false;
              hasFrameRef.current = false;
              setPortalMeta({ state: 'idle', title: '', w: 0, h: 0 });
              onClosedRef.current?.();
            }
          } else if (kind === 'program_installed') {
            const winPath = String(msg.winPath || '');
            const key = winPath.toLowerCase();
            if (winPath && !notifiedInstalledRef.current.has(key)) {
              notifiedInstalledRef.current.add(key);
              installedCountRef.current += 1;
              onInstalledRef.current?.({
                type: 'program_installed',
                name: String(msg.name || winPath),
                winPath,
                linuxPath: String(msg.linuxPath || ''),
                iconPngBase64: String(msg.iconPngBase64 || ''),
              });
            }
          } else if (kind === 'error') {
            const em = String(msg.message || 'Bottle execution error');
            onStatusRef.current?.(4, 1);
            onErrRef.current?.(em);
          } else if (kind === 'bye') {
            hasFrameRef.current = false;
            onStatusRef.current?.(4, 0);
          }
        };

        ws.onclose = () => {
          window.clearInterval(pingTimer);
          if (wsRef.current === ws) {
            wsRef.current = null;
          }
        };

        ws.onerror = () => {
          window.clearInterval(pingTimer);
        };
      },
      [pumpFrameDecode, wsBaseUrl],
    );

    const startBinary = useCallback(
      async (filename: string, bytes: Uint8Array) => {
        const seq = ++startSeqRef.current;
        onStatusRef.current?.(1, 0);
        setPortalMeta({ state: 'uploading', title: filename, w: 0, h: 0 });

        await teardownCurrentSession(true);
        if (startSeqRef.current !== seq) return;

        const base = apiBaseUrl.replace(/\/+$/, '');
        const cleanName = filename.replace(/[\r\n]/g, '').slice(0, 120) || 'program.exe';
        try {
          const uploadBytes = new Uint8Array(bytes.byteLength);
          uploadBytes.set(bytes);
          const res = await fetch(`${base}/sessions`, {
            method: 'POST',
            headers: {
              'Content-Type': 'application/octet-stream',
              'X-Filename': cleanName,
            },
            body: uploadBytes,
          });
          const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
          if (startSeqRef.current !== seq) {
            if (res.ok && typeof data.id === 'string' && typeof data.token === 'string') {
              void deleteSessionRemote({ id: data.id, token: data.token });
            }
            return;
          }
          if (!res.ok || !data.id || !data.token) {
            const msg = String(data.message || data.error || `HTTP ${res.status}`);
            onStatusRef.current?.(4, res.status || 500);
            onErrRef.current?.(msg);
            setPortalMeta({ state: 'error', title: msg, w: 0, h: 0 });
            return;
          }
          const creds: BottleSessionCredentials = {
            id: String(data.id),
            token: String(data.token),
            wsUrl: typeof data.wsUrl === 'string' ? data.wsUrl : undefined,
            name: String(data.name || cleanName),
            kind: data.kind === 'msi' ? 'msi' : 'exe',
            arch: typeof data.arch === 'string' ? data.arch : undefined,
            sha256: typeof data.sha256 === 'string' ? data.sha256 : undefined,
            size: typeof data.size === 'number' ? data.size : bytes.byteLength,
            expiresAt: typeof data.expiresAt === 'number' ? data.expiresAt : undefined,
          };
          credsRef.current = creds;
          connectWs(creds, seq);
        } catch (err) {
          if (startSeqRef.current !== seq) return;
          const msg = err instanceof Error ? err.message : 'Bottle bridge unreachable';
          onStatusRef.current?.(4, 502);
          onErrRef.current?.(msg);
          setPortalMeta({ state: 'error', title: msg, w: 0, h: 0 });
        }
      },
      [apiBaseUrl, connectWs, deleteSessionRemote, teardownCurrentSession],
    );

    const launchInstalled = useCallback(
      (winPath: string): boolean => {
        if (!wsRef.current || wsRef.current.readyState !== WebSocket.OPEN) return false;
        hasFrameRef.current = false;
        hadWindowRef.current = false;
        onStatusRef.current?.(1, 0);
        setPortalMeta((m) => ({ ...m, state: 'connecting', title: winPath }));
        return sendWsJson({ type: 'launch_installed', winPath });
      },
      [sendWsJson],
    );

    const closeActiveWindow = useCallback(() => {
      releaseHeldKeys();
      hasFrameRef.current = false;
      hadWindowRef.current = false;
      if (installedCountRef.current > 0 && wsRef.current?.readyState === WebSocket.OPEN) {
        // Keep the Bottle prefix warm so newly installed apps (e.g. 7-Zip File Manager) launch instantaneously!
        sendWsJson({ t: 'close_active' });
        setPortalMeta((m) => ({ ...m, state: 'warm' }));
      } else {
        void teardownCurrentSession(true);
      }
    }, [releaseHeldKeys, sendWsJson, teardownCurrentSession]);

    const terminateSession = useCallback(() => {
      void teardownCurrentSession(true);
    }, [teardownCurrentSession]);

    const resizeRemote = useCallback(
      (w: number, h: number) => {
        if (!remoteGeomRef.current.resizable || !hasFrameRef.current) return;
        const rw = Math.round(w);
        const rh = Math.round(h);
        if (rw < 240 || rh < 160) return;
        const now = performance.now();
        const prev = lastResizeSentRef.current;
        if (Math.abs(rw - prev.w) < 6 && Math.abs(rh - prev.h) < 6) return;
        if (now - prev.ts < 90) return;
        lastResizeSentRef.current = { w: rw, h: rh, ts: now };
        sendWsJson({ t: 'resize', w: rw, h: rh });
      },
      [sendWsJson],
    );

    const syncLayout = useCallback(
      (left: number, top: number, width: number, height: number, visible: boolean, radiusPx: number) => {
        const el = wrapRef.current;
        if (!el) return;
        const show = visible && hasFrameRef.current && width > 20 && height > 20;
        if (!show) {
          if (el.style.visibility !== 'hidden') {
            el.style.visibility = 'hidden';
            el.style.pointerEvents = 'none';
          }
          return;
        }
        el.style.visibility = 'visible';
        el.style.pointerEvents = 'auto';
        el.style.transform = `translate3d(${left.toFixed(2)}px, ${top.toFixed(2)}px, 0)`;
        el.style.width = `${width.toFixed(2)}px`;
        el.style.height = `${height.toFixed(2)}px`;
        const rad = `${Math.max(0, radiusPx).toFixed(1)}px`;
        el.style.borderBottomLeftRadius = rad;
        el.style.borderBottomRightRadius = rad;
      },
      [],
    );

    useImperativeHandle(
      ref,
      () => ({
        startBinary,
        launchInstalled,
        closeActiveWindow,
        terminateSession,
        resizeRemote,
        syncLayout,
        hasActiveSession: () => Boolean(wsRef.current && wsRef.current.readyState === WebSocket.OPEN),
      }),
      [closeActiveWindow, launchInstalled, resizeRemote, startBinary, syncLayout, terminateSession],
    );

    useEffect(() => {
      return () => {
        void teardownCurrentSession(true);
      };
    }, [teardownCurrentSession]);

    const toRemoteCoords = useCallback((clientX: number, clientY: number) => {
      const c = canvasRef.current;
      if (!c) return { x: 0, y: 0 };
      const r = c.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0 || c.width <= 0 || c.height <= 0) return { x: 0, y: 0 };
      return {
        x: Math.max(0, Math.min(c.width - 1, Math.round(((clientX - r.left) * c.width) / r.width))),
        y: Math.max(0, Math.min(c.height - 1, Math.round(((clientY - r.top) * c.height) / r.height))),
      };
    }, []);

    const flushPendingMove = useCallback(() => {
      moveRafRef.current = null;
      const pt = pendingMoveRef.current;
      if (!pt) return;
      pendingMoveRef.current = null;
      sendWsJson({ t: 'mm', x: pt.x, y: pt.y });
    }, [sendWsJson]);

    const onPointerMove = useCallback(
      (e: React.PointerEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        pendingMoveRef.current = toRemoteCoords(e.clientX, e.clientY);
        if (moveRafRef.current === null) {
          moveRafRef.current = requestAnimationFrame(flushPendingMove);
        }
      },
      [flushPendingMove, toRemoteCoords],
    );

    const onPointerDown = useCallback(
      (e: React.PointerEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        e.preventDefault();
        e.stopPropagation();
        onRaiseRef.current?.();
        canvasRef.current?.focus({ preventScroll: true });
        try {
          e.currentTarget.setPointerCapture(e.pointerId);
        } catch {
          // ignore
        }
        const pt = toRemoteCoords(e.clientX, e.clientY);
        const btn = e.button === 1 ? 1 : e.button === 2 ? 2 : 0;
        const now = performance.now();
        if (btn === 0) {
          const hist = clickTimestampsRef.current;
          if (hist.length > 0 && now - hist[hist.length - 1] < 360) {
            hist.length = 0;
            sendWsJson({ t: 'dc', b: 0, x: pt.x, y: pt.y });
            return;
          }
          hist.push(now);
          if (hist.length > 4) hist.shift();
        }
        sendWsJson({ t: 'md', b: btn, x: pt.x, y: pt.y });
      },
      [sendWsJson, toRemoteCoords],
    );

    const onPointerUp = useCallback(
      (e: React.PointerEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        e.preventDefault();
        e.stopPropagation();
        const pt = toRemoteCoords(e.clientX, e.clientY);
        const btn = e.button === 1 ? 1 : e.button === 2 ? 2 : 0;
        sendWsJson({ t: 'mu', b: btn, x: pt.x, y: pt.y });
      },
      [sendWsJson, toRemoteCoords],
    );

    const onWheel = useCallback(
      (e: React.WheelEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        e.preventDefault();
        e.stopPropagation();
        if (e.deltaY !== 0) {
          sendWsJson({ t: 'wh', dy: e.deltaY < 0 ? -1 : 1 });
        }
      },
      [sendWsJson],
    );

    const onKeyDown = useCallback(
      (e: React.KeyboardEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        const ks = domKeyToX11Keysym(e);
        if (ks === null) return;
        e.preventDefault();
        e.stopPropagation();
        heldKeysymsRef.current.set(e.code, ks);
        sendWsJson({ t: 'kd', ks });
      },
      [sendWsJson],
    );

    const onKeyUp = useCallback(
      (e: React.KeyboardEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        const ks = heldKeysymsRef.current.get(e.code) ?? domKeyToX11Keysym(e);
        heldKeysymsRef.current.delete(e.code);
        if (ks === null) return;
        e.preventDefault();
        e.stopPropagation();
        sendWsJson({ t: 'ku', ks });
      },
      [sendWsJson],
    );

    return (
      <div
        ref={wrapRef}
        data-bottle-portal={portalMeta.state}
        data-bottle-title={portalMeta.title}
        data-bottle-size={`${portalMeta.w}x${portalMeta.h}`}
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          width: 0,
          height: 0,
          zIndex: 25,
          overflow: 'hidden',
          visibility: 'hidden',
          pointerEvents: 'none',
          willChange: 'transform, width, height',
        }}
      >
        <canvas
          ref={canvasRef}
          tabIndex={0}
          aria-label={portalMeta.title || 'Running Windows application'}
          style={{
            display: 'block',
            width: '100%',
            height: '100%',
            outline: 'none',
            cursor: 'default',
            userSelect: 'none',
          }}
          onContextMenu={(e) => e.preventDefault()}
          onPointerMove={onPointerMove}
          onPointerDown={onPointerDown}
          onPointerUp={onPointerUp}
          onWheel={onWheel}
          onKeyDown={onKeyDown}
          onKeyUp={onKeyUp}
          onBlur={releaseHeldKeys}
        />
      </div>
    );
  },
);

export default LiveBottlePortal;
