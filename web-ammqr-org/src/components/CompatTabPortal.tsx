import React, {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react';

const FRAME_JPEG = 0x01;
const FRAME_WINDOW_JPEG = 0x02;

interface CompatSessionCredentials {
  id: string;
  token: string;
  wsPath?: string;
  url?: string;
  width?: number;
  height?: number;
  expiresAt?: number;
}

export interface CompatPageMeta {
  canBack: boolean;
  canForward: boolean;
  loading: boolean;
}

export interface CompatTabPortalHandle {
  openUrl: (url: string, width: number, height: number, lang?: string) => Promise<void>;
  navBack: () => void;
  navForward: () => void;
  reload: (hard?: boolean) => void;
  closeSession: () => void;
  resizeRemote: (w: number, h: number) => void;
  syncLayout: (left: number, top: number, width: number, height: number, visible: boolean, radiusPx: number) => void;
  hasActiveSession: () => boolean;
}

export interface CompatTabPortalProps {
  apiBaseUrl?: string;
  wsBaseUrl?: string;
  onPageSynced?: (url: string, title: string, meta?: CompatPageMeta) => void;
  onDownloadDetected?: (url: string, filename: string, totalBytes: number) => void;
  onRaiseAtlas?: () => void;
  onStatusChange?: (state: 'idle' | 'connecting' | 'live' | 'error', message?: string) => void;
  onError?: (message: string, code?: string) => void;
}

function resolveCompatWsEndpoint(wsBaseUrl: string, creds: CompatSessionCredentials): string {
  const raw = creds.wsPath || `${wsBaseUrl.trim() || '/ws/compat'}?session=${encodeURIComponent(creds.id)}`;
  if (raw.startsWith('ws://') || raw.startsWith('wss://')) return raw;
  const path = raw.startsWith('/') ? raw : `/${raw}`;
  if (typeof window !== 'undefined') {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    return `${proto}//${window.location.host}${path}`;
  }
  return `ws://127.0.0.1:4490${path}`;
}

interface LayoutCache {
  show: boolean;
  left: string;
  top: string;
  width: string;
  height: string;
  rad: string;
}

interface HeldKeyInfo {
  key: string;
  code: string;
  keyCode: number;
}

/**
 * Rootless live Chromium Compat-Tab viewport overlay locked 1:1 inside the Atlas browser content rect.
 * Zero extra chrome, zero dark backdrop, rounded bottom corners matching Atlas.
 */
export const CompatTabPortal = forwardRef<CompatTabPortalHandle, CompatTabPortalProps>(
  function CompatTabPortal(
    {
      apiBaseUrl = '/api/v1/atlas/compat',
      wsBaseUrl = '/ws/compat',
      onPageSynced,
      onDownloadDetected,
      onRaiseAtlas,
      onStatusChange,
      onError,
    },
    ref,
  ) {
    const wrapRef = useRef<HTMLDivElement>(null);
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const ctxRef = useRef<CanvasRenderingContext2D | null>(null);
    const wsRef = useRef<WebSocket | null>(null);
    const credsRef = useRef<CompatSessionCredentials | null>(null);
    const startSeqRef = useRef<number>(0);

    const hasFrameRef = useRef<boolean>(false);
    const latestFrameRef = useRef<{ w: number; h: number; buf: ArrayBuffer } | null>(null);
    const decodingRef = useRef<boolean>(false);
    const pendingMoveRef = useRef<{ x: number; y: number } | null>(null);
    const moveRafRef = useRef<number | null>(null);
    const lastClickRef = useRef<{ ts: number; x: number; y: number }>({ ts: 0, x: -999, y: -999 });
    const suppressNextMuRef = useRef<boolean>(false);
    const lastResizeSentRef = useRef<{ w: number; h: number; ts: number }>({ w: 0, h: 0, ts: 0 });
    const heldKeysRef = useRef<Map<string, HeldKeyInfo>>(new Map());
    const lastLayoutRef = useRef<LayoutCache>({
      show: false,
      left: '',
      top: '',
      width: '',
      height: '',
      rad: '',
    });

    const [portalState, setPortalState] = useState<'idle' | 'connecting' | 'live' | 'error'>('idle');
    const [statusNote, setStatusNote] = useState<string>('');
    const portalStateRef = useRef<'idle' | 'connecting' | 'live' | 'error'>('idle');
    portalStateRef.current = portalState;

    const onPageSyncedRef = useRef(onPageSynced);
    onPageSyncedRef.current = onPageSynced;
    const onDownloadRef = useRef(onDownloadDetected);
    onDownloadRef.current = onDownloadDetected;
    const onRaiseRef = useRef(onRaiseAtlas);
    onRaiseRef.current = onRaiseAtlas;
    const onStatusRef = useRef(onStatusChange);
    onStatusRef.current = onStatusChange;
    const onErrRef = useRef(onError);
    onErrRef.current = onError;

    const setPhase = useCallback((next: 'idle' | 'connecting' | 'live' | 'error', note = '') => {
      portalStateRef.current = next;
      setPortalState(next);
      setStatusNote(note);
      onStatusRef.current?.(next, note || undefined);
    }, []);

    const sendWsJson = useCallback((payload: Record<string, unknown>): boolean => {
      const ws = wsRef.current;
      if (!ws || ws.readyState !== WebSocket.OPEN) return false;
      ws.send(JSON.stringify(payload));
      return true;
    }, []);

    const releaseHeldKeys = useCallback(() => {
      if (heldKeysRef.current.size === 0) return;
      for (const info of heldKeysRef.current.values()) {
        sendWsJson({
          t: 'ku',
          key: info.key,
          code: info.code,
          keyCode: info.keyCode,
          modifiers: 0,
        });
      }
      heldKeysRef.current.clear();
    }, [sendWsJson]);

    const deleteSessionRemote = useCallback(
      async (creds: CompatSessionCredentials | null) => {
        if (!creds) return;
        const base = apiBaseUrl.replace(/\/+$/, '');
        try {
          await fetch(`${base}/sessions/${encodeURIComponent(creds.id)}`, {
            method: 'DELETE',
            headers: { Authorization: `Bearer ${creds.token}` },
            keepalive: true,
          });
        } catch {
          // Best-effort cleanup
        }
      },
      [apiBaseUrl],
    );

    const teardownSession = useCallback(
      async (notifyRemoteDelete: boolean) => {
        releaseHeldKeys();
        if (moveRafRef.current !== null) {
          cancelAnimationFrame(moveRafRef.current);
          moveRafRef.current = null;
        }
        pendingMoveRef.current = null;
        hasFrameRef.current = false;
        latestFrameRef.current = null;
        lastResizeSentRef.current = { w: 0, h: 0, ts: 0 };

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
        setPhase('idle', '');
      },
      [deleteSessionRemote, releaseHeldKeys, setPhase],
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
              ctxRef.current = null;
            }
            let ctx = ctxRef.current;
            if (!ctx) {
              ctx = canvas.getContext('2d', { alpha: false });
              ctxRef.current = ctx;
            }
            if (ctx) {
              ctx.drawImage(img, 0, 0, targetW, targetH);
            }
            if (!hasFrameRef.current) {
              hasFrameRef.current = true;
              setPhase('live', '');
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
    }, [setPhase]);

    const connectWs = useCallback(
      (creds: CompatSessionCredentials, seq: number) => {
        const endpoint = resolveCompatWsEndpoint(wsBaseUrl, creds);
        const ws = new WebSocket(endpoint);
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
            if (ev.data.byteLength <= 6) return;
            const view = new DataView(ev.data);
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
            if (!hasFrameRef.current) {
              setPhase('connecting', 'Rendering page…');
            }
          } else if (kind === 'meta' || kind === 'nav' || kind === 'title' || kind === 'url') {
            const nextUrl = typeof msg.url === 'string' ? msg.url : '';
            const nextTitle = typeof msg.title === 'string' ? msg.title : '';
            if (nextUrl || nextTitle) {
              onPageSyncedRef.current?.(nextUrl, nextTitle, {
                canBack: Boolean(msg.canBack),
                canForward: Boolean(msg.canForward),
                loading: Boolean(msg.loading),
              });
            }
          } else if (kind === 'download') {
            const dlUrl = typeof msg.url === 'string' ? msg.url : '';
            const dlName = typeof msg.filename === 'string' ? msg.filename : 'download.bin';
            const totalBytes = Number(msg.totalBytes) || 0;
            if (dlUrl) {
              onDownloadRef.current?.(dlUrl, dlName, totalBytes);
            }
          } else if (kind === 'error') {
            const em = String(msg.message || 'Compat-Tab navigation error');
            const code = typeof msg.code === 'string' ? msg.code : undefined;
            onErrRef.current?.(em, code);
          } else if (kind === 'bye') {
            hasFrameRef.current = false;
            setPhase('idle', '');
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
      [pumpFrameDecode, setPhase, wsBaseUrl],
    );

    const resizeRemote = useCallback(
      (w: number, h: number) => {
        if (!wsRef.current || wsRef.current.readyState !== WebSocket.OPEN) return;
        const rw = Math.max(320, Math.min(1920, Math.round(w)));
        const rh = Math.max(240, Math.min(1200, Math.round(h)));
        const now = performance.now();
        const prev = lastResizeSentRef.current;
        if (Math.abs(rw - prev.w) < 8 && Math.abs(rh - prev.h) < 8) return;
        if (now - prev.ts < 120) return;
        lastResizeSentRef.current = { w: rw, h: rh, ts: now };
        sendWsJson({ t: 'resize', w: rw, h: rh });
      },
      [sendWsJson],
    );

    const openUrl = useCallback(
      async (url: string, width: number, height: number, lang?: string) => {
        const cleanUrl = String(url || '').trim();
        if (!cleanUrl) return;
        const reqW = Math.max(320, Math.min(1920, Math.round(width || 1024)));
        const reqH = Math.max(240, Math.min(1200, Math.round(height || 640)));

        // Reuse already-open Chromium Compat-Tab session via WS `nav`!
        if (wsRef.current && wsRef.current.readyState === WebSocket.OPEN) {
          resizeRemote(reqW, reqH);
          sendWsJson({ t: 'nav', url: cleanUrl });
          return;
        }

        const seq = ++startSeqRef.current;
        setPhase('connecting', 'Starting Chromium Compat-Tab…');
        await teardownSession(true);
        if (startSeqRef.current !== seq) return;
        setPhase('connecting', 'Starting Chromium Compat-Tab…');

        const base = apiBaseUrl.replace(/\/+$/, '');
        try {
          const res = await fetch(`${base}/sessions`, {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({
              url: cleanUrl,
              width: reqW,
              height: reqH,
              ...(lang ? { lang } : {}),
            }),
          });
          const data = (await res.json().catch(() => ({}))) as Record<string, unknown>;
          if (startSeqRef.current !== seq) {
            if (res.ok && typeof data.id === 'string' && typeof data.token === 'string') {
              void deleteSessionRemote({ id: data.id, token: data.token });
            }
            return;
          }
          if (!res.ok || typeof data.id !== 'string' || typeof data.token !== 'string') {
            const code = typeof data.code === 'string' ? data.code : `http_${res.status}`;
            const msg = String(data.message || data.error || `Compat-Tab HTTP ${res.status}`);
            setPhase('error', msg);
            onErrRef.current?.(msg, code);
            return;
          }
          const creds: CompatSessionCredentials = {
            id: data.id,
            token: data.token,
            wsPath: typeof data.wsPath === 'string' ? data.wsPath : undefined,
            url: typeof data.url === 'string' ? data.url : cleanUrl,
            width: typeof data.width === 'number' ? data.width : reqW,
            height: typeof data.height === 'number' ? data.height : reqH,
            expiresAt: typeof data.expiresAt === 'number' ? data.expiresAt : undefined,
          };
          credsRef.current = creds;
          lastResizeSentRef.current = { w: creds.width || reqW, h: creds.height || reqH, ts: performance.now() };
          connectWs(creds, seq);
        } catch (err) {
          if (startSeqRef.current !== seq) return;
          const msg = err instanceof Error ? err.message : 'Compat-Tab bridge unreachable';
          setPhase('error', msg);
          onErrRef.current?.(msg, 'network_error');
        }
      },
      [apiBaseUrl, connectWs, deleteSessionRemote, resizeRemote, sendWsJson, setPhase, teardownSession],
    );

    const navBack = useCallback(() => {
      sendWsJson({ t: 'back' });
    }, [sendWsJson]);

    const navForward = useCallback(() => {
      sendWsJson({ t: 'forward' });
    }, [sendWsJson]);

    const reload = useCallback(
      (hard?: boolean) => {
        sendWsJson(hard ? { t: 'reload', hard: true } : { t: 'reload' });
      },
      [sendWsJson],
    );

    const closeSession = useCallback(() => {
      startSeqRef.current += 1;
      void teardownSession(true);
    }, [teardownSession]);

    const syncLayout = useCallback(
      (left: number, top: number, width: number, height: number, visible: boolean, radiusPx: number) => {
        const el = wrapRef.current;
        if (!el) return;
        const prev = lastLayoutRef.current;
        const show =
          visible &&
          width > 20 &&
          height > 20 &&
          (hasFrameRef.current || portalStateRef.current === 'connecting');
        if (!show) {
          if (prev.show || el.style.visibility !== 'hidden') {
            el.style.visibility = 'hidden';
            el.style.pointerEvents = 'none';
            prev.show = false;
          }
          return;
        }
        const lStr = left.toFixed(2);
        const tStr = top.toFixed(2);
        const wStr = `${width.toFixed(2)}px`;
        const hStr = `${height.toFixed(2)}px`;
        const radStr = `${Math.max(0, radiusPx).toFixed(1)}px`;

        if (!prev.show) {
          el.style.visibility = 'visible';
          el.style.pointerEvents = 'auto';
          prev.show = true;
        }
        if (prev.left !== lStr || prev.top !== tStr) {
          el.style.transform = `translate3d(${lStr}px, ${tStr}px, 0)`;
          prev.left = lStr;
          prev.top = tStr;
        }
        if (prev.width !== wStr) {
          el.style.width = wStr;
          prev.width = wStr;
        }
        if (prev.height !== hStr) {
          el.style.height = hStr;
          prev.height = hStr;
        }
        if (prev.rad !== radStr) {
          el.style.borderBottomLeftRadius = radStr;
          el.style.borderBottomRightRadius = radStr;
          prev.rad = radStr;
        }
      },
      [],
    );

    useImperativeHandle(
      ref,
      () => ({
        openUrl,
        navBack,
        navForward,
        reload,
        closeSession,
        resizeRemote,
        syncLayout,
        hasActiveSession: () => Boolean(wsRef.current && wsRef.current.readyState === WebSocket.OPEN),
      }),
      [closeSession, navBack, navForward, openUrl, reload, resizeRemote, syncLayout],
    );

    useEffect(() => {
      return () => {
        startSeqRef.current += 1;
        void teardownSession(true);
      };
    }, [teardownSession]);

    const toRemoteCoords = useCallback((clientX: number, clientY: number) => {
      const c = canvasRef.current;
      if (!c) return { x: 0, y: 0 };
      const r = c.getBoundingClientRect();
      if (r.width <= 0 || r.height <= 0) return { x: 0, y: 0 };
      const cw = c.width || Math.round(r.width);
      const ch = c.height || Math.round(r.height);
      return {
        x: Math.max(0, Math.min(cw - 1, Math.round(((clientX - r.left) * cw) / r.width))),
        y: Math.max(0, Math.min(ch - 1, Math.round(((clientY - r.top) * ch) / r.height))),
      };
    }, []);

    // Non-passive native wheel listener so Chromium scrolling never leaks to the outer webpage
    useEffect(() => {
      const c = canvasRef.current;
      if (!c) return;
      const onNativeWheel = (e: WheelEvent) => {
        if (!hasFrameRef.current) return;
        e.preventDefault();
        e.stopPropagation();
        const pt = toRemoteCoords(e.clientX, e.clientY);
        const scale = e.deltaMode === 1 ? 24 : e.deltaMode === 2 ? 320 : 1;
        const dx = Math.round(e.deltaX * scale);
        const dy = Math.round(e.deltaY * scale);
        if (dx !== 0 || dy !== 0) {
          sendWsJson({ t: 'wh', x: pt.x, y: pt.y, dx, dy });
        }
      };
      c.addEventListener('wheel', onNativeWheel, { passive: false });
      return () => c.removeEventListener('wheel', onNativeWheel);
    }, [sendWsJson, toRemoteCoords]);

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
        e.preventDefault();
        e.stopPropagation();
        onRaiseRef.current?.();
        canvasRef.current?.focus({ preventScroll: true });
        if (!hasFrameRef.current) return;
        try {
          e.currentTarget.setPointerCapture(e.pointerId);
        } catch {
          // ignore
        }
        const pt = toRemoteCoords(e.clientX, e.clientY);
        const btn = e.button === 1 ? 1 : e.button === 2 ? 2 : 0;
        const now = performance.now();
        if (btn === 0) {
          const prev = lastClickRef.current;
          if (
            now - prev.ts < 350 &&
            Math.abs(pt.x - prev.x) <= 6 &&
            Math.abs(pt.y - prev.y) <= 6
          ) {
            lastClickRef.current = { ts: 0, x: -999, y: -999 };
            suppressNextMuRef.current = true;
            sendWsJson({ t: 'dc', b: 0, x: pt.x, y: pt.y });
            return;
          }
          lastClickRef.current = { ts: now, x: pt.x, y: pt.y };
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
        if (btn === 0 && suppressNextMuRef.current) {
          suppressNextMuRef.current = false;
          return;
        }
        sendWsJson({ t: 'mu', b: btn, x: pt.x, y: pt.y });
      },
      [sendWsJson, toRemoteCoords],
    );

    const onKeyDown = useCallback(
      (e: React.KeyboardEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        // Let native paste fire when user presses Ctrl/Cmd+V
        const isAltGr = e.getModifierState?.('AltGraph') || (e.ctrlKey && e.altKey);
        if ((e.ctrlKey || e.metaKey) && !isAltGr && e.key.toLowerCase() === 'v') {
          return;
        }
        e.preventDefault();
        e.stopPropagation();
        // CDP modifiers bitmask: Alt=1, Control=2, Meta=4, Shift=8
        const cdpMods =
          (e.altKey ? 1 : 0) |
          (e.ctrlKey ? 2 : 0) |
          (e.metaKey ? 4 : 0) |
          (e.shiftKey ? 8 : 0);
        const printable = e.key.length === 1;
        const shortcutActive = (e.ctrlKey || e.metaKey || (e.altKey && !isAltGr));
        const text = shortcutActive
          ? ''
          : printable
            ? e.key
            : e.key === 'Enter'
              ? '\r'
              : '';
        const keyCode = e.keyCode || (printable ? e.key.toUpperCase().charCodeAt(0) : 0);
        heldKeysRef.current.set(e.code, { key: e.key, code: e.code, keyCode });
        sendWsJson({
          t: 'kd',
          key: e.key,
          code: e.code,
          text,
          keyCode,
          modifiers: cdpMods,
        });
      },
      [sendWsJson],
    );

    const onKeyUp = useCallback(
      (e: React.KeyboardEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        const held = heldKeysRef.current.get(e.code);
        heldKeysRef.current.delete(e.code);
        e.preventDefault();
        e.stopPropagation();
        const cdpMods =
          (e.altKey ? 1 : 0) |
          (e.ctrlKey ? 2 : 0) |
          (e.metaKey ? 4 : 0) |
          (e.shiftKey ? 8 : 0);
        const keyCode = held?.keyCode ?? (e.keyCode || 0);
        sendWsJson({
          t: 'ku',
          key: held?.key ?? e.key,
          code: e.code,
          keyCode,
          modifiers: cdpMods,
        });
      },
      [sendWsJson],
    );

    const onPaste = useCallback(
      (e: React.ClipboardEvent<HTMLCanvasElement>) => {
        if (!hasFrameRef.current) return;
        const txt = e.clipboardData?.getData('text/plain');
        if (!txt) return;
        e.preventDefault();
        e.stopPropagation();
        sendWsJson({ t: 'text', text: txt.slice(0, 2048) });
      },
      [sendWsJson],
    );

    return (
      <div
        ref={wrapRef}
        data-compat-portal={portalState}
        style={{
          position: 'absolute',
          left: 0,
          top: 0,
          width: 0,
          height: 0,
          zIndex: 24,
          overflow: 'hidden',
          visibility: 'hidden',
          pointerEvents: 'none',
          willChange: 'transform, width, height',
        }}
      >
        <canvas
          ref={canvasRef}
          tabIndex={0}
          aria-label="Atlas Live Chromium Compat-Tab"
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
          onPointerCancel={onPointerUp}
          onKeyDown={onKeyDown}
          onKeyUp={onKeyUp}
          onPaste={onPaste}
          onBlur={releaseHeldKeys}
        />
        {portalState === 'connecting' && (
          <div
            style={{
              position: 'absolute',
              inset: 0,
              background: '#0d1320',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              pointerEvents: 'none',
            }}
          >
            <span
              className="mono"
              style={{
                padding: '7px 16px',
                borderRadius: 999,
                background: 'rgba(15, 23, 42, 0.92)',
                border: '1px solid rgba(56, 189, 248, 0.4)',
                color: '#e0f2fe',
                fontSize: '0.75rem',
                letterSpacing: '0.03em',
                boxShadow: '0 8px 24px rgba(0, 0, 0, 0.35)',
              }}
            >
              {statusNote || 'Starting Chromium Compat-Tab…'}
            </span>
          </div>
        )}
      </div>
    );
  },
);

export default CompatTabPortal;
