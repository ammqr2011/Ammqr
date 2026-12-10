import React, {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  AlertTriangle,
  Box,
  Cpu,
  HardDrive,
  Loader2,
  Maximize2,
  Minimize2,
  Play,
  Power,
  ShieldCheck,
  Sparkles,
  Upload,
  WifiOff,
  X,
} from 'lucide-react';

export interface InstalledBottleProgram {
  type: 'program_installed';
  name: string;
  winPath: string;
  linuxPath: string;
  iconPngBase64: string;
}

export interface BottleSessionCredentials {
  id: string;
  token: string;
  wsUrl?: string;
  wsPath?: string;
  stream?: string;
  name?: string;
  kind?: 'exe' | 'msi';
  arch?: string;
  sha256?: string;
  size?: number;
  expiresAt?: number;
  screen?: { w: number; h: number };
}

export interface LiveBottleWindowHandle {
  launchInstalled: (winPath: string) => boolean;
  uploadAndStart: (file: File) => Promise<BottleSessionCredentials | null>;
  endSession: () => void;
  focusCanvas: () => void;
}

export interface LiveBottleWindowProps {
  /** Pre-created session credentials (optional if `initialFile` is provided or user drops a binary). */
  session?: BottleSessionCredentials | null;
  /** Real Windows `.exe` or `.msi` File to upload to the Bottle Broker and execute immediately. */
  initialFile?: File | null;
  /** HTTP base URL for Bottle Broker REST endpoints (defaults to `/api/v1/bottle`). */
  apiBaseUrl?: string;
  /** WebSocket URL or path for the live Bottle stream (defaults to `/ws/bottle`). */
  wsBaseUrl?: string;
  /** Optional window title override in the Ammqr Prism chrome bar. */
  title?: string;
  /** Fired as soon as the live Bottles Program Scanner detects a newly installed GUI `.exe`. */
  onProgramInstalled?: (prog: InstalledBottleProgram) => void;
  /** Optional declarative prop to launch an installed program inside the active Bottle. */
  launchRequest?: { winPath: string; nonce?: string | number } | null;
  /** Fired when the user closes the Prism window or terminates the disposable container. */
  onClose?: (reason?: string) => void;
  /** Fired once the remote X11/Wine stream sends its `ready` handshake. */
  onSessionReady?: (info: {
    id: string;
    w: number;
    h: number;
    fps: number;
    arch?: string;
    sha256?: string;
  }) => void;
  className?: string;
  style?: React.CSSProperties;
}

const FRAME_JPEG = 0x01;

const CODE_KEYSYMS: Record<string, number> = {
  ShiftLeft: 0xffe1,
  ShiftRight: 0xffe2,
  ControlLeft: 0xffe3,
  ControlRight: 0xffe4,
  CapsLock: 0xffe5,
  AltLeft: 0xffe9,
  AltRight: 0xffea,
  MetaLeft: 0xffeb,
  MetaRight: 0xffec,
};

const KEY_KEYSYMS: Record<string, number> = {
  Backspace: 0xff08,
  Tab: 0xff09,
  Enter: 0xff0d,
  Pause: 0xff13,
  ScrollLock: 0xff14,
  Escape: 0xff1b,
  Delete: 0xffff,
  Home: 0xff50,
  ArrowLeft: 0xff51,
  ArrowUp: 0xff52,
  ArrowRight: 0xff53,
  ArrowDown: 0xff54,
  PageUp: 0xff55,
  PageDown: 0xff56,
  End: 0xff57,
  Insert: 0xff63,
  NumLock: 0xff7f,
  F1: 0xffbe,
  F2: 0xffbf,
  F3: 0xffc0,
  F4: 0xffc1,
  F5: 0xffc2,
  F6: 0xffc3,
  F7: 0xffc4,
  F8: 0xffc5,
  F9: 0xffc6,
  F10: 0xffc7,
  F11: 0xffc8,
  F12: 0xffc9,
  Shift: 0xffe1,
  Control: 0xffe3,
  Alt: 0xffe9,
  AltGraph: 0xffea,
  Meta: 0xffeb,
};

export function domKeyToX11Keysym(e: { key: string; code: string }): number | null {
  if (e.code in CODE_KEYSYMS) return CODE_KEYSYMS[e.code];
  if (e.key in KEY_KEYSYMS) return KEY_KEYSYMS[e.key];
  if (e.key && [...e.key].length === 1) {
    const cp = e.key.codePointAt(0);
    if (cp === undefined) return null;
    if ((cp >= 0x20 && cp <= 0x7e) || (cp >= 0xa0 && cp <= 0xff)) return cp;
    if (cp >= 0x100 && cp <= 0x10ffff) return 0x01000000 | cp;
  }
  return null;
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
  if (base.startsWith('ws://') || base.startsWith('wss://')) {
    return appendSession(base);
  }
  if (base.startsWith('http://') || base.startsWith('https://')) {
    const wsProto = base.startsWith('https://') ? 'wss://' : 'ws://';
    return appendSession(wsProto + base.slice(base.indexOf('://') + 3));
  }
  if (typeof window !== 'undefined') {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const path = base.startsWith('/') ? base : `/${base}`;
    return appendSession(`${proto}//${window.location.host}${path}`);
  }
  return appendSession(`ws://127.0.0.1:4490${base.startsWith('/') ? base : `/${base}`}`);
}

function formatDuration(ms: number): string {
  const totalSec = Math.max(0, Math.ceil(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  return `${m}:${s < 10 ? '0' : ''}${s}`;
}

export const LiveBottleWindow = forwardRef<LiveBottleWindowHandle, LiveBottleWindowProps>(
  function LiveBottleWindow(
    {
      session: externalSession = null,
      initialFile = null,
      apiBaseUrl = '/api/v1/bottle',
      wsBaseUrl = '/ws/bottle',
      title,
      onProgramInstalled,
      launchRequest = null,
      onClose,
      onSessionReady,
      className,
      style,
    },
    ref,
  ) {
    const rootRef = useRef<HTMLDivElement>(null);
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const fileInputRef = useRef<HTMLInputElement>(null);
    const wsRef = useRef<WebSocket | null>(null);
    const activeCredsRef = useRef<BottleSessionCredentials | null>(null);

    const [activeSession, setActiveSession] = useState<BottleSessionCredentials | null>(externalSession);
    const [phase, setPhase] = useState<'idle' | 'uploading' | 'connecting' | 'live' | 'ended' | 'error'>(
      externalSession ? 'connecting' : initialFile ? 'uploading' : 'idle',
    );
    const [errorMessage, setErrorMessage] = useState<string>('');
    const [endReason, setEndReason] = useState<string>('');
    const [screenSize, setScreenSize] = useState<{ w: number; h: number }>(
      externalSession?.screen ?? { w: 1024, h: 768 },
    );
    const [streamFps, setStreamFps] = useState<number>(0);
    const [targetFps, setTargetFps] = useState<number>(60);
    const [rttMs, setRttMs] = useState<number | null>(null);
    const [remainingMs, setRemainingMs] = useState<number | null>(null);
    const [maximized, setMaximized] = useState<boolean>(false);
    const [dragOver, setDragOver] = useState<boolean>(false);
    const [installedPrograms, setInstalledPrograms] = useState<InstalledBottleProgram[]>([]);
    const [launchingPath, setLaunchingPath] = useState<string | null>(null);

    // Refs for stable callbacks and zero-churn 60 FPS frame pipeline
    const onProgramInstalledRef = useRef(onProgramInstalled);
    onProgramInstalledRef.current = onProgramInstalled;
    const onSessionReadyRef = useRef(onSessionReady);
    onSessionReadyRef.current = onSessionReady;
    const onCloseRef = useRef(onClose);
    onCloseRef.current = onClose;

    const screenSizeRef = useRef(screenSize);
    screenSizeRef.current = screenSize;

    const notifiedInstalledRef = useRef<Set<string>>(new Set());
    const heldKeysymsRef = useRef<Map<string, number>>(new Map());
    const pendingMoveRef = useRef<{ x: number; y: number } | null>(null);
    const moveRafRef = useRef<number | null>(null);
    const clickTimestampsRef = useRef<number[]>([]);
    const uploadedFileRef = useRef<File | null>(null);

    const latestJpegRef = useRef<ArrayBuffer | null>(null);
    const decodingRef = useRef<boolean>(false);
    const frameTimesRef = useRef<number[]>([]);
    const pingSentAtRef = useRef<number>(0);

    const sendWsJson = useCallback((payload: Record<string, unknown>): boolean => {
      const ws = wsRef.current;
      if (!ws || ws.readyState !== WebSocket.OPEN) return false;
      ws.send(JSON.stringify(payload));
      return true;
    }, []);

    const releaseAllKeys = useCallback(() => {
      if (heldKeysymsRef.current.size === 0) return;
      for (const ks of heldKeysymsRef.current.values()) {
        sendWsJson({ t: 'ku', ks });
      }
      heldKeysymsRef.current.clear();
    }, [sendWsJson]);

    const pumpFrameDecode = useCallback(() => {
      if (decodingRef.current) return;
      const nextJpeg = latestJpegRef.current;
      if (!nextJpeg) return;
      latestJpegRef.current = null;
      decodingRef.current = true;

      const blob = new Blob([nextJpeg], { type: 'image/jpeg' });
      createImageBitmap(blob)
        .then((bitmap) => {
          requestAnimationFrame(() => {
            const canvas = canvasRef.current;
            if (canvas) {
              if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
                canvas.width = bitmap.width;
                canvas.height = bitmap.height;
              }
              const ctx = canvas.getContext('2d', { alpha: false });
              ctx?.drawImage(bitmap, 0, 0);
            }
            bitmap.close();

            const now = performance.now();
            const times = frameTimesRef.current;
            times.push(now);
            while (times.length > 0 && now - times[0] > 1000) times.shift();
            setStreamFps(times.length);

            decodingRef.current = false;
            if (latestJpegRef.current) pumpFrameDecode();
          });
        })
        .catch(() => {
          decodingRef.current = false;
          if (latestJpegRef.current) pumpFrameDecode();
        });
    }, []);

    const uploadAndStart = useCallback(
      async (file: File): Promise<BottleSessionCredentials | null> => {
        setErrorMessage('');
        setEndReason('');
        setInstalledPrograms([]);
        notifiedInstalledRef.current.clear();
        setPhase('uploading');

        try {
          const cleanBase = apiBaseUrl.replace(/\/+$/, '');
          const buf = await file.arrayBuffer();
          const res = await fetch(`${cleanBase}/sessions`, {
            method: 'POST',
            headers: {
              'Content-Type': 'application/octet-stream',
              'X-Filename': file.name.replace(/[^\x20-\x7E]/g, '_').slice(0, 64),
            },
            body: buf,
          });
          const data = (await res.json().catch(() => null)) as
            | (BottleSessionCredentials & { ok?: boolean; message?: string })
            | null;
          if (!res.ok || !data?.ok || !data.id || !data.token) {
            throw new Error(data?.message || `Upload rejected (HTTP ${res.status}).`);
          }
          const creds: BottleSessionCredentials = {
            id: data.id,
            token: data.token,
            wsPath: data.wsPath,
            stream: data.stream,
            name: data.name || file.name,
            kind: data.kind,
            arch: data.arch,
            sha256: data.sha256,
            size: data.size ?? file.size,
            expiresAt: data.expiresAt,
            screen: data.screen,
          };
          activeCredsRef.current = creds;
          setActiveSession(creds);
          if (creds.screen) setScreenSize(creds.screen);
          if (creds.expiresAt) setRemainingMs(Math.max(0, creds.expiresAt - Date.now()));
          setPhase('connecting');
          return creds;
        } catch (err) {
          const msg = err instanceof Error ? err.message : 'Could not start Wine Bottle session.';
          setErrorMessage(msg);
          setPhase('error');
          return null;
        }
      },
      [apiBaseUrl],
    );

    const endSession = useCallback(() => {
      releaseAllKeys();
      sendWsJson({ t: 'end' });
      try {
        wsRef.current?.close(1000, 'ended');
      } catch {
        // ignore
      }
      wsRef.current = null;
      const creds = activeCredsRef.current;
      if (creds) {
        const cleanBase = apiBaseUrl.replace(/\/+$/, '');
        void fetch(`${cleanBase}/sessions/${creds.id}`, {
          method: 'DELETE',
          headers: { Authorization: `Bearer ${creds.token}` },
        }).catch(() => {});
      }
      setPhase('ended');
      setEndReason('ended');
    }, [apiBaseUrl, releaseAllKeys, sendWsJson]);

    const launchInstalled = useCallback(
      (winPath: string): boolean => {
        if (!winPath) return false;
        setLaunchingPath(winPath);
        const sent = sendWsJson({ type: 'launch_installed', winPath });
        setTimeout(() => setLaunchingPath((cur) => (cur === winPath ? null : cur)), 900);
        canvasRef.current?.focus({ preventScroll: true });
        return sent;
      },
      [sendWsJson],
    );

    useImperativeHandle(
      ref,
      () => ({
        launchInstalled,
        uploadAndStart,
        endSession,
        focusCanvas: () => canvasRef.current?.focus({ preventScroll: true }),
      }),
      [endSession, launchInstalled, uploadAndStart],
    );

    // Sync external `session` prop
    useEffect(() => {
      if (!externalSession) return;
      if (activeCredsRef.current?.id === externalSession.id) return;
      activeCredsRef.current = externalSession;
      setActiveSession(externalSession);
      setInstalledPrograms([]);
      notifiedInstalledRef.current.clear();
      if (externalSession.screen) setScreenSize(externalSession.screen);
      setPhase('connecting');
    }, [externalSession]);

    // Auto-upload `initialFile` when passed or changed
    useEffect(() => {
      if (!initialFile || uploadedFileRef.current === initialFile) return;
      uploadedFileRef.current = initialFile;
      void uploadAndStart(initialFile);
    }, [initialFile, uploadAndStart]);

    // Declarative `launchRequest` support
    const lastLaunchKeyRef = useRef<string>('');
    useEffect(() => {
      if (!launchRequest?.winPath || phase !== 'live') return;
      const key = `${launchRequest.winPath}::${launchRequest.nonce ?? ''}`;
      if (lastLaunchKeyRef.current === key) return;
      lastLaunchKeyRef.current = key;
      launchInstalled(launchRequest.winPath);
    }, [launchInstalled, launchRequest, phase]);

    // WebSocket lifecycle for active session
    useEffect(() => {
      if (!activeSession?.id || !activeSession?.token) return undefined;
      activeCredsRef.current = activeSession;
      let cancelled = false;

      const wsUrl = resolveWsEndpoint(wsBaseUrl, activeSession);
      const ws = new WebSocket(wsUrl);
      ws.binaryType = 'arraybuffer';
      wsRef.current = ws;
      setPhase('connecting');

      ws.onopen = () => {
        if (cancelled) return;
        ws.send(
          JSON.stringify({
            t: 'hello',
            v: 1,
            id: activeSession.id,
            token: activeSession.token,
          }),
        );
      };

      ws.onmessage = (ev) => {
        if (cancelled) return;
        if (ev.data instanceof ArrayBuffer) {
          const bytes = new Uint8Array(ev.data);
          if (bytes.length > 5 && bytes[0] === FRAME_JPEG) {
            latestJpegRef.current = ev.data.slice(5);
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
        const kind = (msg.type ?? msg.t) as string | undefined;
        if (kind === 'ready') {
          const w = typeof msg.w === 'number' ? msg.w : 1024;
          const h = typeof msg.h === 'number' ? msg.h : 768;
          const fps = typeof msg.fps === 'number' ? msg.fps : 60;
          setScreenSize({ w, h });
          setTargetFps(fps);
          if (typeof msg.expiresAt === 'number') {
            setRemainingMs(Math.max(0, msg.expiresAt - Date.now()));
          }
          setPhase('live');
          setTimeout(() => canvasRef.current?.focus({ preventScroll: true }), 30);
          onSessionReadyRef.current?.({
            id: activeSession.id,
            w,
            h,
            fps,
            arch: typeof msg.arch === 'string' ? msg.arch : activeSession.arch,
            sha256: typeof msg.sha256 === 'string' ? msg.sha256 : activeSession.sha256,
          });
        } else if (kind === 'program_installed') {
          const prog: InstalledBottleProgram = {
            type: 'program_installed',
            name: String(msg.name ?? 'Installed Application'),
            winPath: String(msg.winPath ?? ''),
            linuxPath: String(msg.linuxPath ?? ''),
            iconPngBase64: String(msg.iconPngBase64 ?? ''),
          };
          if (!prog.winPath) return;
          const dedupKey = prog.winPath.toLowerCase();
          setInstalledPrograms((prev) =>
            prev.some((p) => p.winPath.toLowerCase() === dedupKey) ? prev : [...prev, prog],
          );
          if (!notifiedInstalledRef.current.has(dedupKey)) {
            notifiedInstalledRef.current.add(dedupKey);
            onProgramInstalledRef.current?.(prog);
          }
        } else if (kind === 'ttl') {
          if (typeof msg.remainingMs === 'number') setRemainingMs(msg.remainingMs);
        } else if (kind === 'pong') {
          if (pingSentAtRef.current > 0) {
            setRttMs(Math.max(1, Math.round(performance.now() - pingSentAtRef.current)));
          }
        } else if (kind === 'bye') {
          const reason = typeof msg.reason === 'string' ? msg.reason : 'ended';
          setEndReason(reason);
          setPhase('ended');
        } else if (kind === 'error') {
          setErrorMessage(String(msg.message ?? 'Remote Bottle stream error.'));
          setPhase('error');
        }
      };

      ws.onerror = () => {
        if (cancelled) return;
        setErrorMessage((prev) => prev || 'Could not connect to Live Wine Bottle WebSocket (/ws/bottle).');
      };

      ws.onclose = (ev) => {
        if (cancelled) return;
        if (wsRef.current === ws) wsRef.current = null;
        if (ev.code === 4401) {
          setErrorMessage('Bottle session token expired or unauthorized.');
          setPhase('error');
        } else {
          setPhase((cur) => (cur === 'error' ? 'error' : 'ended'));
          setEndReason((cur) => cur || ev.reason || 'disconnected');
        }
      };

      const pingTimer = window.setInterval(() => {
        if (ws.readyState === WebSocket.OPEN) {
          pingSentAtRef.current = performance.now();
          ws.send(JSON.stringify({ t: 'ping' }));
        }
      }, 4000);

      const ttlLocalTimer = window.setInterval(() => {
        setRemainingMs((prev) => (prev !== null ? Math.max(0, prev - 1000) : null));
      }, 1000);

      return () => {
        cancelled = true;
        window.clearInterval(pingTimer);
        window.clearInterval(ttlLocalTimer);
        if (moveRafRef.current !== null) {
          cancelAnimationFrame(moveRafRef.current);
          moveRafRef.current = null;
        }
        try {
          ws.close(1000, 'unmount');
        } catch {
          // ignore
        }
      };
    }, [activeSession, pumpFrameDecode, wsBaseUrl]);

    // Non-passive wheel handler + global blur key release
    useEffect(() => {
      const canvas = canvasRef.current;
      if (!canvas) return undefined;

      const onWheel = (e: WheelEvent) => {
        if (phase !== 'live') return;
        e.preventDefault();
        e.stopPropagation();
        if (e.deltaY === 0) return;
        sendWsJson({ t: 'wh', dy: e.deltaY < 0 ? -1 : 1 });
      };

      const onWindowBlur = () => releaseAllKeys();

      canvas.addEventListener('wheel', onWheel, { passive: false });
      window.addEventListener('blur', onWindowBlur);
      return () => {
        canvas.removeEventListener('wheel', onWheel);
        window.removeEventListener('blur', onWindowBlur);
      };
    }, [phase, releaseAllKeys, sendWsJson]);

    const toRemoteCoords = useCallback(
      (clientX: number, clientY: number): { x: number; y: number } => {
        const canvas = canvasRef.current;
        const { w, h } = screenSizeRef.current;
        if (!canvas) return { x: 0, y: 0 };
        const rect = canvas.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return { x: 0, y: 0 };
        const x = Math.round(((clientX - rect.left) * w) / rect.width);
        const y = Math.round(((clientY - rect.top) * h) / rect.height);
        return {
          x: Math.max(0, Math.min(w - 1, x)),
          y: Math.max(0, Math.min(h - 1, y)),
        };
      },
      [],
    );

    const flushPendingMove = useCallback(() => {
      if (moveRafRef.current !== null) {
        cancelAnimationFrame(moveRafRef.current);
        moveRafRef.current = null;
      }
      pendingMoveRef.current = null;
    }, []);

    const handlePointerMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
      if (phase !== 'live') return;
      pendingMoveRef.current = toRemoteCoords(e.clientX, e.clientY);
      if (moveRafRef.current === null) {
        moveRafRef.current = requestAnimationFrame(() => {
          moveRafRef.current = null;
          const pt = pendingMoveRef.current;
          pendingMoveRef.current = null;
          if (pt) sendWsJson({ t: 'mm', x: pt.x, y: pt.y });
        });
      }
    };

    const handlePointerDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
      canvasRef.current?.focus({ preventScroll: true });
      if (phase !== 'live') return;
      e.preventDefault();
      try {
        e.currentTarget.setPointerCapture(e.pointerId);
      } catch {
        // ignore
      }
      flushPendingMove();
      const btn = e.button === 0 || e.button === 1 || e.button === 2 ? e.button : 0;
      const pt = toRemoteCoords(e.clientX, e.clientY);
      if (btn === 0) {
        const now = performance.now();
        clickTimestampsRef.current = [...clickTimestampsRef.current.filter((t) => now - t < 450), now];
      }
      sendWsJson({ t: 'md', b: btn, x: pt.x, y: pt.y });
    };

    const handlePointerUp = (e: React.PointerEvent<HTMLCanvasElement>) => {
      if (phase !== 'live') return;
      e.preventDefault();
      flushPendingMove();
      const btn = e.button === 0 || e.button === 1 || e.button === 2 ? e.button : 0;
      const pt = toRemoteCoords(e.clientX, e.clientY);
      sendWsJson({ t: 'mu', b: btn, x: pt.x, y: pt.y });
    };

    const handleDoubleClick = (e: React.MouseEvent<HTMLCanvasElement>) => {
      if (phase !== 'live') return;
      e.preventDefault();
      // If two real pointerdowns already occurred within 450ms, Wine already received native Win32 double-click.
      // Only synthesize `dc` for programmatic/touch double-tap gestures that didn't emit two pointerdowns.
      const now = performance.now();
      const recent = clickTimestampsRef.current.filter((t) => now - t < 450);
      if (recent.length >= 2) return;
      const pt = toRemoteCoords(e.clientX, e.clientY);
      sendWsJson({ t: 'dc', b: 0, x: pt.x, y: pt.y });
    };

    const handleKeyDown = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
      if (phase !== 'live') return;
      e.preventDefault();
      e.stopPropagation();
      const ks = domKeyToX11Keysym(e);
      if (ks === null) return;
      const mapKey = e.code || e.key;
      heldKeysymsRef.current.set(mapKey, ks);
      sendWsJson({ t: 'kd', ks });
    };

    const handleKeyUp = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
      if (phase !== 'live') return;
      e.preventDefault();
      e.stopPropagation();
      const mapKey = e.code || e.key;
      const ks = heldKeysymsRef.current.get(mapKey) ?? domKeyToX11Keysym(e);
      heldKeysymsRef.current.delete(mapKey);
      if (ks !== null) sendWsJson({ t: 'ku', ks });
    };

    const handleCloseClick = () => {
      endSession();
      onCloseRef.current?.('closed');
    };

    const toggleFullscreen = async () => {
      if (typeof document !== 'undefined' && document.fullscreenElement === rootRef.current) {
        await document.exitFullscreen?.().catch(() => {});
        setMaximized(false);
        return;
      }
      setMaximized((m) => !m);
      setTimeout(() => canvasRef.current?.focus({ preventScroll: true }), 20);
    };

    const displayTitle = useMemo(() => {
      if (title) return title;
      if (activeSession?.name) return `Bottles Live · ${activeSession.name}`;
      return 'Ammqr Prism · Live Wine64/WoW64 Bottle';
    }, [activeSession?.name, title]);

    const archBadge = useMemo(() => {
      if (!activeSession?.arch) return 'Wine 9.0 WoW64';
      return activeSession.arch === 'x64'
        ? 'PE32+ x86_64 (wine64)'
        : activeSession.arch === 'x86'
          ? 'PE32 x86 (WoW64)'
          : 'MSI Installer';
    }, [activeSession?.arch]);

    return (
      <div
        ref={rootRef}
        className={className}
        style={{
          display: 'flex',
          flexDirection: 'column',
          borderRadius: maximized ? 0 : 14,
          overflow: 'hidden',
          background: 'var(--glass-strong, rgba(8, 16, 32, 0.96))',
          border: '1px solid var(--border-strong, rgba(56, 189, 248, 0.38))',
          boxShadow: '0 28px 72px rgba(1, 5, 16, 0.82), inset 0 1px 0 rgba(255, 255, 255, 0.08)',
          backdropFilter: 'blur(18px)',
          color: 'var(--ink, #f8fafc)',
          ...(maximized
            ? {
                position: 'fixed',
                inset: 12,
                zIndex: 90,
              }
            : {
                position: 'relative',
                width: '100%',
              }),
          ...style,
        }}
        onDragOver={(e) => {
          e.preventDefault();
          if (!dragOver) setDragOver(true);
        }}
        onDragLeave={() => setDragOver(false)}
        onDrop={(e) => {
          e.preventDefault();
          setDragOver(false);
          const f = e.dataTransfer?.files?.[0];
          if (f) void uploadAndStart(f);
        }}
      >
        {/* Ammqr Prism Window Titlebar */}
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: 12,
            padding: '10px 14px',
            background: 'linear-gradient(180deg, rgba(17, 32, 60, 0.94) 0%, rgba(8, 16, 32, 0.96) 100%)',
            borderBlockEnd: '1px solid var(--border, rgba(148, 197, 255, 0.14))',
            userSelect: 'none',
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                width: 26,
                height: 26,
                borderRadius: 7,
                background: 'rgba(14, 165, 233, 0.16)',
                border: '1px solid rgba(56, 189, 248, 0.36)',
                color: 'var(--glacier, #38bdf8)',
                flexShrink: 0,
              }}
            >
              <Box size={14} />
            </span>
            <div style={{ minWidth: 0 }}>
              <div
                style={{
                  fontSize: '0.84rem',
                  fontWeight: 600,
                  letterSpacing: '0.01em',
                  whiteSpace: 'nowrap',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                }}
              >
                {displayTitle}
              </div>
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 8,
                  fontSize: '0.7rem',
                  color: 'var(--muted, #94a3b8)',
                  fontFamily: "'JetBrains Mono', monospace",
                }}
              >
                <span>{archBadge}</span>
                <span>·</span>
                <span>
                  {screenSize.w}×{screenSize.h}
                </span>
                {activeSession?.sha256 && (
                  <>
                    <span>·</span>
                    <span title={`SHA-256: ${activeSession.sha256}`}>
                      sha256:{activeSession.sha256.slice(0, 10)}…
                    </span>
                  </>
                )}
              </div>
            </div>
          </div>

          {/* Live Sandbox Telemetry & Prism Window Controls */}
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexShrink: 0 }}>
            <span
              title="Container runs completely air-gapped (--network none --cap-drop ALL)"
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 5,
                padding: '3px 8px',
                borderRadius: 999,
                fontSize: '0.68rem',
                fontFamily: "'JetBrains Mono', monospace",
                background: 'rgba(45, 212, 191, 0.12)',
                border: '1px solid rgba(45, 212, 191, 0.32)',
                color: 'var(--verdigris, #2dd4bf)',
              }}
            >
              <WifiOff size={11} /> NET:NONE
            </span>

            {phase === 'live' && (
              <span
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 6,
                  padding: '3px 8px',
                  borderRadius: 999,
                  fontSize: '0.68rem',
                  fontFamily: "'JetBrains Mono', monospace",
                  background: 'rgba(14, 165, 233, 0.12)',
                  border: '1px solid rgba(56, 189, 248, 0.28)',
                  color: 'var(--ice, #7dd3fc)',
                }}
              >
                <Cpu size={11} />
                <span>{streamFps > 0 ? `${streamFps} FPS` : `≤${targetFps} FPS`}</span>
                {rttMs !== null && <span>· {rttMs}ms</span>}
                {remainingMs !== null && <span>· TTL {formatDuration(remainingMs)}</span>}
              </span>
            )}

            <button
              type="button"
              onClick={() => fileInputRef.current?.click()}
              title="Upload another Windows .exe or .msi into a fresh isolated Bottle"
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 5,
                padding: '4px 9px',
                borderRadius: 7,
                fontSize: '0.73rem',
                fontWeight: 500,
                background: 'rgba(148, 197, 255, 0.08)',
                border: '1px solid rgba(148, 197, 255, 0.18)',
                color: 'var(--ink, #f8fafc)',
                cursor: 'pointer',
              }}
            >
              <Upload size={12} /> .EXE / .MSI
            </button>
            <input
              ref={fileInputRef}
              type="file"
              accept=".exe,.msi"
              style={{ display: 'none' }}
              onChange={(e) => {
                const f = e.target.files?.[0];
                if (f) void uploadAndStart(f);
                e.target.value = '';
              }}
            />

            <button
              type="button"
              onClick={() => void toggleFullscreen()}
              aria-label={maximized ? 'Restore Prism window' : 'Maximize Prism window'}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                width: 26,
                height: 26,
                borderRadius: 7,
                background: 'rgba(148, 197, 255, 0.08)',
                border: '1px solid rgba(148, 197, 255, 0.16)',
                color: 'var(--ink, #f8fafc)',
                cursor: 'pointer',
              }}
            >
              {maximized ? <Minimize2 size={13} /> : <Maximize2 size={13} />}
            </button>

            <button
              type="button"
              onClick={handleCloseClick}
              aria-label="Terminate Bottle session and close window"
              title="Destroy disposable container and close Prism window"
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                justifyContent: 'center',
                width: 26,
                height: 26,
                borderRadius: 7,
                background: 'rgba(251, 113, 133, 0.14)',
                border: '1px solid rgba(251, 113, 133, 0.34)',
                color: 'var(--crimson, #fb7185)',
                cursor: 'pointer',
              }}
            >
              <X size={13} />
            </button>
          </div>
        </div>

        {/* Remote Wine64/WoW64 X11 Framebuffer Viewport */}
        <div
          style={{
            position: 'relative',
            flex: 1,
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            background: '#060c1a',
            minHeight: 380,
            outline: dragOver ? '2px solid #38bdf8' : 'none',
          }}
        >
          <canvas
            ref={canvasRef}
            width={screenSize.w}
            height={screenSize.h}
            tabIndex={0}
            aria-label="Live Wine64 Bottle Remote Window Stream"
            style={{
              display: phase === 'live' ? 'block' : 'none',
              width: '100%',
              height: 'auto',
              maxHeight: maximized ? 'calc(100vh - 130px)' : '74vh',
              aspectRatio: `${screenSize.w} / ${screenSize.h}`,
              objectFit: 'contain',
              outline: 'none',
              userSelect: 'none',
              cursor: 'default',
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              canvasRef.current?.focus({ preventScroll: true });
            }}
            onPointerMove={handlePointerMove}
            onPointerDown={handlePointerDown}
            onPointerUp={handlePointerUp}
            onPointerCancel={handlePointerUp}
            onDoubleClick={handleDoubleClick}
            onKeyDown={handleKeyDown}
            onKeyUp={handleKeyUp}
            onBlur={releaseAllKeys}
          />

          {phase === 'idle' && (
            <div
              style={{
                padding: '36px 24px',
                textAlign: 'center',
                maxWidth: 460,
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 14,
              }}
            >
              <span
                style={{
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 6,
                  padding: '4px 10px',
                  borderRadius: 999,
                  fontSize: '0.72rem',
                  fontFamily: "'JetBrains Mono', monospace",
                  background: 'rgba(14, 165, 233, 0.14)',
                  border: '1px solid rgba(56, 189, 248, 0.34)',
                  color: 'var(--glacier, #38bdf8)',
                }}
              >
                <ShieldCheck size={13} /> DISPOSABLE WINE64 + WOW64 SANDBOX
              </span>
              <h3 style={{ margin: 0, fontSize: '1.18rem', fontWeight: 600 }}>
                Drop a Real Windows <code>.exe</code> or <code>.msi</code> Binary
              </h3>
              <p style={{ margin: 0, fontSize: '0.85rem', color: 'var(--muted, #94a3b8)', lineHeight: 1.55 }}>
                Validated strictly by PE32/PE32+ &amp; OLE2 MSI magic bytes, executed inside an ephemeral
                network-isolated container (<code>wine64</code> + <code>wine32</code> + Xvfb), and streamed
                live to this Prism window.
              </p>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => fileInputRef.current?.click()}
                style={{ marginTop: 4 }}
              >
                <Upload size={14} /> Select Windows Executable (.exe / .msi)
              </button>
            </div>
          )}

          {(phase === 'uploading' || phase === 'connecting') && (
            <div
              style={{
                padding: '36px 24px',
                textAlign: 'center',
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 12,
              }}
            >
              <Loader2 size={28} style={{ color: 'var(--glacier, #38bdf8)', animation: 'spin 1s linear infinite' }} />
              <div style={{ fontSize: '0.94rem', fontWeight: 600 }}>
                {phase === 'uploading'
                  ? 'Verifying PE/MSI Magic Bytes & Spawning Disposable Bottle…'
                  : 'Connecting Live X11/Wine64 Framebuffer Stream (/ws/bottle)…'}
              </div>
              <div
                style={{
                  fontSize: '0.76rem',
                  color: 'var(--muted, #94a3b8)',
                  fontFamily: "'JetBrains Mono', monospace",
                }}
              >
                --network none · --cap-drop ALL · 1.5 vCPU · 1536 MiB RAM · Pre-warmed Win10 Bottle
              </div>
            </div>
          )}

          {phase === 'ended' && (
            <div
              style={{
                padding: '32px 24px',
                textAlign: 'center',
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 12,
              }}
            >
              <Power size={24} style={{ color: 'var(--muted, #94a3b8)' }} />
              <div style={{ fontSize: '0.96rem', fontWeight: 600 }}>
                Disposable Bottle Session Destroyed ({endReason || 'ended'})
              </div>
              <div style={{ fontSize: '0.82rem', color: 'var(--muted, #94a3b8)', maxWidth: 400 }}>
                Container memory, writable overlay layers, and uploaded binaries have been permanently wiped.
              </div>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => fileInputRef.current?.click()}
              >
                <Upload size={13} /> Launch New Bottle Session
              </button>
            </div>
          )}

          {phase === 'error' && (
            <div
              style={{
                padding: '32px 24px',
                textAlign: 'center',
                maxWidth: 440,
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 12,
              }}
            >
              <AlertTriangle size={24} style={{ color: 'var(--crimson, #fb7185)' }} />
              <div style={{ fontSize: '0.95rem', fontWeight: 600, color: 'var(--crimson, #fb7185)' }}>
                Bottle Execution Rejected
              </div>
              <div style={{ fontSize: '0.83rem', color: 'var(--muted, #94a3b8)', lineHeight: 1.5 }}>
                {errorMessage}
              </div>
              <button
                type="button"
                className="btn btn-ghost"
                onClick={() => fileInputRef.current?.click()}
              >
                <Upload size={13} /> Try Another Binary
              </button>
            </div>
          )}
        </div>

        {/* Live Bottles Program Scanner Dock (auto-appears when installers create new GUI .exe apps) */}
        {installedPrograms.length > 0 && (
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              flexWrap: 'wrap',
              gap: 10,
              padding: '8px 14px',
              background: 'rgba(11, 20, 38, 0.96)',
              borderBlockStart: '1px solid var(--border, rgba(148, 197, 255, 0.14))',
            }}
          >
            <span
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 5,
                fontSize: '0.72rem',
                fontWeight: 600,
                color: 'var(--verdigris, #2dd4bf)',
                fontFamily: "'JetBrains Mono', monospace",
              }}
            >
              <Sparkles size={12} /> INSTALLED IN BOTTLE:
            </span>

            {installedPrograms.map((prog) => {
              const isLaunching = launchingPath === prog.winPath;
              return (
                <button
                  key={prog.winPath}
                  type="button"
                  onClick={() => launchInstalled(prog.winPath)}
                  title={`Launch ${prog.winPath} inside this live Bottle`}
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: 7,
                    padding: '4px 10px 4px 6px',
                    borderRadius: 8,
                    background: isLaunching
                      ? 'rgba(14, 165, 233, 0.28)'
                      : 'rgba(14, 165, 233, 0.12)',
                    border: '1px solid rgba(56, 189, 248, 0.36)',
                    color: 'var(--ink, #f8fafc)',
                    fontSize: '0.76rem',
                    fontWeight: 500,
                    cursor: 'pointer',
                  }}
                >
                  {prog.iconPngBase64 ? (
                    <img
                      src={`data:image/png;base64,${prog.iconPngBase64}`}
                      alt=""
                      width={18}
                      height={18}
                      style={{ borderRadius: 3, objectFit: 'contain' }}
                    />
                  ) : (
                    <HardDrive size={14} />
                  )}
                  <span>{prog.name}</span>
                  <Play size={11} style={{ color: 'var(--glacier, #38bdf8)' }} />
                </button>
              );
            })}
          </div>
        )}
      </div>
    );
  },
);

export default LiveBottleWindow;
