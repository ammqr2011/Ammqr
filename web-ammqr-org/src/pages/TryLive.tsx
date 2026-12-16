import React, { useCallback, useEffect, useRef, useState } from 'react';
import { Box, LayoutGrid, Lock, Maximize2, Monitor, MousePointer2, RotateCcw, Search, Smartphone, Upload, Wifi } from 'lucide-react';
import { ArchFrame } from '../components/CodexOrnaments';
import { useI18n } from '../i18n/I18nContext';
import type { InstalledBottleProgram } from '../components/LiveBottleWindow';
import { LiveBottlePortal, type BottleSyncFolder, type LiveBottlePortalHandle, type RemoteWindowGeom } from '../components/LiveBottlePortal';
import { WasmX86Surface } from '../components/WasmX86Surface';

interface WasmExports {
  memory: WebAssembly.Memory;
  wasm_init: () => void;
  wasm_framebuffer_ptr: () => number;
  wasm_wallpaper_ptr?: () => number;
  wasm_notify_wallpaper_ready?: () => void;
  wasm_icons_ptr?: () => number;
  wasm_notify_icons_ready?: () => void;
  wasm_open_app?: (appId: number) => void;
  wasm_toggle_atrium?: () => void;
  wasm_audio_state?: () => number;
  wasm_cursor_kind?: () => number;
  wasm_width: () => number;
  wasm_height: () => number;
  wasm_tick: (dt: number) => void;
  wasm_mouse_down: (x: number, y: number, btn: number) => void;
  wasm_mouse_move: (x: number, y: number) => void;
  wasm_mouse_up: (x: number, y: number, btn: number) => void;
  wasm_mouse_wheel?: (x: number, y: number, deltaY: number) => void;
  wasm_key_char: (ch: number) => void;
  wasm_set_locale: (idx: number) => void;
  wasm_set_theme: (idx: number) => void;
  wasm_run_cmd_preset: (idx: number) => void;
  wasm_telemetry_ptr?: () => number;
  wasm_telemetry_len?: () => number;
  wasm_clear_telemetry?: () => void;
  wasm_set_clock?: (weekday: number, hour: number, min: number, sec: number) => void;
  wasm_atlas_pending_url_ptr?: () => number;
  wasm_atlas_pending_url_len?: () => number;
  wasm_atlas_clear_pending_url?: () => void;
  wasm_atlas_alloc_rx?: (len: number) => number;
  wasm_atlas_nav_gen?: () => number;
  wasm_atlas_accept_lang_idx?: () => number;
  wasm_atlas_deliver_html?: (urlLen: number, htmlLen: number) => void;
  wasm_atlas_deliver_error?: (urlLen: number, errLen: number) => void;
  wasm_atlas_deliver_search?: (urlLen: number, jsonLen: number) => void;
  wasm_atlas_record_asset_error?: (urlLen: number, errLen: number) => void;
  wasm_atlas_log_net_timing?: (urlLen: number, status: number, wireBytes: number, durationMs: number, startMs: number, kindCode: number) => void;
  wasm_atlas_log_net_meta?: (urlLen: number, ctypeLen: number, reqHLen: number, respHLen: number, previewLen: number) => void;
  wasm_atlas_set_cookies_from_host?: (hostLen: number, cookiesLen: number) => void;
  wasm_atlas_cookie_header_len?: (urlLen: number) => number;
  wasm_atlas_cookie_header_ptr?: () => number;
  wasm_atlas_pending_js_fetch_len?: () => number;
  wasm_atlas_pending_js_fetch_ptr?: () => number;
  wasm_atlas_pop_js_fetch?: () => void;
  wasm_atlas_deliver_js_fetch?: (urlLen: number, bodyLen: number) => void;
  wasm_atlas_next_asset_kind?: () => number;
  wasm_atlas_next_asset_url_ptr?: () => number;
  wasm_atlas_next_asset_url_len?: () => number;
  wasm_atlas_pop_asset?: () => void;
  wasm_atlas_next_svg_xml_len?: () => number;
  wasm_atlas_next_svg_key_ptr?: () => number;
  wasm_atlas_next_svg_key_len?: () => number;
  wasm_atlas_next_svg_xml_ptr?: () => number;
  wasm_atlas_pop_svg?: () => void;
  wasm_atlas_deliver_css?: (urlLen: number, cssLen: number) => void;
  wasm_atlas_deliver_image?: (urlLen: number, imgW: number, imgH: number, rgbaLen: number) => void;
  wasm_atlas_deliver_script?: (urlLen: number, jsLen: number) => void;
  wasm_wine_alloc_exe?: (len: number) => number;
  wasm_wine_load_exe?: (nameLen: number, binLen: number) => number;
  wasm_wine_open_bottles?: () => void;
  wasm_clipboard_alloc?: (len: number) => number;
  wasm_clipboard_paste?: (len: number) => void;
  wasm_clipboard_out_ptr?: () => number;
  wasm_clipboard_out_len?: () => number;
  wasm_clipboard_clear_out?: () => void;
  wasm_export_state_ptr?: () => number;
  wasm_export_state_len?: () => number;
  wasm_import_state_alloc?: (len: number) => number;
  wasm_import_state_apply?: (len: number) => number;
  wasm_a11y_announce_len?: () => number;
  wasm_a11y_announce_ptr?: () => number;
  wasm_a11y_clear?: () => void;
  wasm_import_host_file_alloc?: (len: number) => number;
  wasm_import_host_file_apply?: (nameLen: number, dataLen: number) => number;
  wasm_vfs_import_folder_file?: (folderCode: number, nameLen: number, dataLen: number) => number;
  wasm_store_pending_dl_url_ptr?: () => number;
  wasm_store_pending_dl_url_len?: () => number;
  wasm_store_pending_dl_name_ptr?: () => number;
  wasm_store_pending_dl_name_len?: () => number;
  wasm_store_clear_pending_dl?: () => void;
  wasm_store_dl_progress?: (pct: number) => void;
  wasm_store_dl_error?: () => void;
  wasm_store_dl_finish?: (nameLen: number, binLen: number) => number;
  wasm_live_cpu_pct?: () => number;
  wasm_live_ram_mib?: () => number;
  wasm_bottle_pending_exec_seq?: () => number;
  wasm_bottle_pending_exec_json_ptr?: () => number;
  wasm_bottle_pending_exec_json_len?: () => number;
  wasm_bottle_pending_exec_bytes_ptr?: () => number;
  wasm_bottle_pending_exec_bytes_len?: () => number;
  wasm_bottle_ack_exec?: () => void;
  wasm_bottle_pending_action_ptr?: () => number;
  wasm_bottle_pending_action_len?: () => number;
  wasm_bottle_ack_action?: () => void;
  wasm_bottle_client_rect_x?: () => number;
  wasm_bottle_client_rect_y?: () => number;
  wasm_bottle_client_rect_w?: () => number;
  wasm_bottle_client_rect_h?: () => number;
  wasm_bottle_portal_visible?: () => number;
  wasm_bottle_raise_runner?: () => void;
  wasm_bottle_set_bridge_status?: (code: number, fps: number) => void;
  wasm_bottle_alloc_in?: (len: number) => number;
  wasm_bottle_sync_remote_geom?: (winW: number, winH: number, titleLen: number, resizable: number) => void;
  wasm_bottle_close_runner_from_host?: () => void;
  wasm_bottle_register_installed_app?: (nameLen: number, winPathLen: number, iconW: number, iconH: number, rgbaLen: number) => number;
  wasm_atlas_download_progress?: (nameLen: number, received: number, total: number) => void;
  wasm_atlas_download_finish?: (nameLen: number, binLen: number) => number;
}

const LOCALE_TO_IDX: Record<string, number> = {
  en: 0,
  tr: 1,
  'zh-CN': 2,
  es: 3,
  ar: 4,
  de: 5,
  fr: 6,
  ja: 7,
  ru: 8,
  'pt-BR': 9,
};

const STATE_STORAGE_KEY = 'ammqr_os_v7_state';

const TRACK_CHORDS: number[][] = [
  [220.0, 277.18, 329.63], // A major ambient
  [196.0, 246.94, 293.66], // G major glacier
  [174.61, 220.0, 261.63], // F major calm
  [146.83, 220.0, 293.66], // D5 crystalline
];

export const TryLivePage: React.FC = () => {
  const { lang, theme, t } = useI18n();
  const langRef = useRef(lang);
  const themeRef = useRef(theme);
  langRef.current = lang;
  themeRef.current = theme;
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const exeInputRef = useRef<HTMLInputElement>(null);
  const wasmRef = useRef<WasmExports | null>(null);
  const cursorPosRef = useRef({ x: 640, y: 360 });
  const audioRef = useRef<{
    ctx: AudioContext;
    gain: GainNode;
    oscs: OscillatorNode[];
    track: number;
  } | null>(null);
  const [dragOverExe, setDragOverExe] = useState(false);
  const [a11yText, setA11yText] = useState('');
  const bottlePortalRef = useRef<LiveBottlePortalHandle | null>(null);
  const largeFileMapRef = useRef<Map<string, File>>(new Map());
  const [x86Probe, setX86Probe] = useState<{ filename: string; bytes: Uint8Array } | null>(null);
  const [bottleInstalled, setBottleInstalled] = useState<string[]>([]);
  const [isMobileGuard, setIsMobileGuard] = useState<boolean>(() => {
    if (typeof window === 'undefined') return false;
    return window.innerWidth < 768 && window.matchMedia?.('(pointer: coarse)').matches;
  });
  const [status, setStatus] = useState<'loading' | 'ready' | 'error'>('loading');
  const [fps, setFps] = useState(60);
  const [cpuPct, setCpuPct] = useState<number>(2);
  const [ramMib, setRamMib] = useState<number>(48);
  const [bootMs, setBootMs] = useState<number | null>(null);
  const [suiteTab, setSuiteTab] = useState<string>('All');
  const [pointerLocked, setPointerLocked] = useState(false);
  const [kbdLocked, setKbdLocked] = useState(false);
  const [rangeOk, setRangeOk] = useState<boolean | null>(null);
  const [netProxyOk, setNetProxyOk] = useState<boolean | null>(null);
  const coiActive = typeof window !== 'undefined' && Boolean(window.crossOriginIsolated);

  const ensureWebAudio = () => {
    if (audioRef.current || typeof window === 'undefined') return;
    const AudioCtor = window.AudioContext || (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
    if (!AudioCtor) return;
    try {
      const ctx = new AudioCtor();
      const gain = ctx.createGain();
      gain.gain.value = 0;
      const filter = ctx.createBiquadFilter();
      filter.type = 'lowpass';
      filter.frequency.value = 920;
      filter.connect(gain);
      gain.connect(ctx.destination);
      const oscs = TRACK_CHORDS[0].map((freq, idx) => {
        const osc = ctx.createOscillator();
        osc.type = idx === 1 ? 'triangle' : 'sine';
        osc.frequency.value = freq;
        osc.detune.value = (idx - 1) * 4;
        osc.connect(filter);
        osc.start();
        return osc;
      });
      audioRef.current = { ctx, gain, oscs, track: 0 };
    } catch {
      // Browser blocked autoplay until next gesture
    }
  };

  const loadIconAtlasIntoWasm = (ex: WasmExports, isAlive: () => boolean) => {
    if (!ex.wasm_icons_ptr || !ex.wasm_notify_icons_ready) return;
    const img = new Image();
    img.crossOrigin = 'anonymous';
    img.onload = () => {
      if (!isAlive()) return;
      try {
        const aw = 576;
        const ah = 192;
        const off = document.createElement('canvas');
        off.width = aw;
        off.height = ah;
        const octx = off.getContext('2d');
        if (!octx) return;
        octx.drawImage(img, 0, 0, aw, ah);
        const px = octx.getImageData(0, 0, aw, ah).data;
        const dstPtr = ex.wasm_icons_ptr!();
        if (!dstPtr || !isAlive()) return;
        const dst = new Uint8Array(ex.memory.buffer, dstPtr, aw * ah * 4);
        dst.set(px);
        ex.wasm_notify_icons_ready!();
      } catch {
        // Procedural vector icons remain active as instant fallback
      }
    };
    img.src = '/live/ammqr-icons-atlas-v4.png?v=1.0.0';
  };

  const persistWasmState = (ex: WasmExports | null) => {
    if (!ex?.wasm_export_state_ptr || !ex?.wasm_export_state_len) return;
    try {
      const ptr = ex.wasm_export_state_ptr();
      const len = ex.wasm_export_state_len();
      if (len > 0 && len < 262144) {
        const bytes = new Uint8Array(ex.memory.buffer, ptr, len).slice();
        const snap = new TextDecoder().decode(bytes);
        if (snap.startsWith('V7STATE')) {
          localStorage.setItem(STATE_STORAGE_KEY, snap);
        }
      }
    } catch {
      // Storage quota or private browsing ignored cleanly
    }
  };

  const handleBottleStatus = useCallback((code: number, streamFps: number) => {
    wasmRef.current?.wasm_bottle_set_bridge_status?.(code, streamFps);
  }, []);

  const handleBottleWindowGeom = useCallback((geom: RemoteWindowGeom) => {
    const ex = wasmRef.current;
    if (!ex?.wasm_bottle_alloc_in || !ex?.wasm_bottle_sync_remote_geom) return;
    const tb = new TextEncoder().encode(geom.title || '');
    const ptr = ex.wasm_bottle_alloc_in(Math.max(1, tb.length));
    if (ptr && tb.length > 0) {
      new Uint8Array(ex.memory.buffer, ptr, tb.length).set(tb);
    }
    ex.wasm_bottle_sync_remote_geom(geom.w, geom.h, tb.length, geom.resizable ? 1 : 0);
  }, []);

  const handleBottleWindowClosed = useCallback(() => {
    wasmRef.current?.wasm_bottle_close_runner_from_host?.();
    canvasRef.current?.focus({ preventScroll: true });
  }, []);

  const handleBottleRaiseWindow = useCallback(() => {
    wasmRef.current?.wasm_bottle_raise_runner?.();
  }, []);

  const handleBottleRemoteClipboard = useCallback((text: string) => {
    navigator.clipboard?.writeText(text).catch(() => {});
    const ex = wasmRef.current;
    if (ex?.wasm_clipboard_alloc && ex?.wasm_clipboard_paste) {
      const bytes = new TextEncoder().encode(text.slice(0, 8192));
      const ptr = ex.wasm_clipboard_alloc(bytes.length);
      if (ptr) {
        new Uint8Array(ex.memory.buffer, ptr, bytes.length).set(bytes);
        ex.wasm_clipboard_paste(bytes.length);
      }
    }
  }, []);

  const handleBottleRemoteFileSynced = useCallback((folder: BottleSyncFolder, filename: string, bytes: Uint8Array) => {
    const ex = wasmRef.current;
    if (!ex?.wasm_import_host_file_alloc || !ex?.wasm_vfs_import_folder_file) return;
    const folderCode = folder === 'Desktop' ? 1 : folder === 'Documents' ? 2 : 0;
    const nb = new TextEncoder().encode(filename);
    const total = nb.length + bytes.byteLength;
    const ptr = ex.wasm_import_host_file_alloc(total);
    if (!ptr) return;
    const dst = new Uint8Array(ex.memory.buffer, ptr, total);
    dst.set(nb, 0);
    dst.set(bytes, nb.length);
    ex.wasm_vfs_import_folder_file(folderCode, nb.length, bytes.byteLength);
  }, []);

  const handleBottleProgramInstalled = useCallback((prog: InstalledBottleProgram) => {
    setBottleInstalled((cur) => (cur.includes(prog.winPath) ? cur : [...cur, prog.winPath]));
    const pushIntoWasm = (iw: number, ih: number, rgba: Uint8Array) => {
      const ex = wasmRef.current;
      if (!ex?.wasm_bottle_alloc_in || !ex?.wasm_bottle_register_installed_app) return;
      const enc = new TextEncoder();
      const nb = enc.encode(prog.name);
      const pb = enc.encode(prog.winPath);
      const total = nb.length + pb.length + rgba.length;
      const ptr = ex.wasm_bottle_alloc_in(total);
      if (!ptr) return;
      const dst = new Uint8Array(ex.memory.buffer, ptr, total);
      dst.set(nb, 0);
      dst.set(pb, nb.length);
      if (rgba.length > 0) dst.set(rgba, nb.length + pb.length);
      ex.wasm_bottle_register_installed_app(nb.length, pb.length, iw, ih, rgba.length);
    };
    if (!prog.iconPngBase64) {
      pushIntoWasm(0, 0, new Uint8Array(0));
      return;
    }
    const img = new Image();
    img.onload = () => {
      try {
        const sz = 48;
        const c = document.createElement('canvas');
        c.width = sz;
        c.height = sz;
        const cctx = c.getContext('2d');
        if (!cctx) {
          pushIntoWasm(0, 0, new Uint8Array(0));
          return;
        }
        cctx.clearRect(0, 0, sz, sz);
        cctx.drawImage(img, 0, 0, sz, sz);
        const px = cctx.getImageData(0, 0, sz, sz).data;
        pushIntoWasm(sz, sz, new Uint8Array(px.buffer, px.byteOffset, px.byteLength));
      } catch {
        pushIntoWasm(0, 0, new Uint8Array(0));
      }
    };
    img.onerror = () => pushIntoWasm(0, 0, new Uint8Array(0));
    img.src = `data:image/png;base64,${prog.iconPngBase64}`;
  }, []);

  useEffect(() => {
    if (isMobileGuard) return;
    let rafId = 0;
    let alive = true;
    let lastTs = performance.now();
    let frameCount = 0;
    let fpsWindowStart = performance.now();

    fetch('/live/ammqr-web-live.wasm?v=16.0.0&probe=range', { headers: { Range: 'bytes=0-63' } })
      .then((r) => {
        if (alive) setRangeOk(r.status === 206);
      })
      .catch(() => {
        if (alive) setRangeOk(false);
      });
    fetch('/api/v1/try/net-status')
      .then((r) => r.json())
      .then((d) => {
        if (alive) setNetProxyOk(Boolean(d?.ok));
      })
      .catch(() => {
        if (alive) setNetProxyOk(false);
      });

    const onBeforeUnload = () => persistWasmState(wasmRef.current);
    window.addEventListener('beforeunload', onBeforeUnload);

    async function boot() {
      const t0 = performance.now();
      try {
        const wasmUrl = '/live/ammqr-web-live.wasm?v=16.0.0';
        const resp = await fetch(wasmUrl);
        if (!resp.ok) throw new Error('WASM fetch failed');
        let instance: WebAssembly.Instance;
        if (typeof WebAssembly.instantiateStreaming === 'function') {
          try {
            const streamed = await WebAssembly.instantiateStreaming(resp.clone(), {});
            instance = streamed.instance;
          } catch {
            const bytes = await resp.arrayBuffer();
            const fallback = await WebAssembly.instantiate(bytes, {});
            instance = fallback.instance;
          }
        } else {
          const bytes = await resp.arrayBuffer();
          const fallback = await WebAssembly.instantiate(bytes, {});
          instance = fallback.instance;
        }
        if (!alive) return;
        const ex = instance.exports as unknown as WasmExports;
        wasmRef.current = ex;
        ex.wasm_init();

        // Restore persisted user state from localStorage if available
        try {
          const savedSnap = localStorage.getItem(STATE_STORAGE_KEY);
          if (savedSnap && savedSnap.startsWith('V7STATE') && ex.wasm_import_state_alloc && ex.wasm_import_state_apply) {
            const sb = new TextEncoder().encode(savedSnap);
            const ptr = ex.wasm_import_state_alloc(sb.length);
            if (ptr) {
              new Uint8Array(ex.memory.buffer, ptr, sb.length).set(sb);
              ex.wasm_import_state_apply(sb.length);
            }
          }
        } catch {
          // Ignore malformed storage
        }

        const syncLiveClock = () => {
          const d = new Date();
          ex.wasm_set_clock?.(d.getDay(), d.getHours(), d.getMinutes(), d.getSeconds());
        };
        syncLiveClock();
        let lastClockSyncMs = performance.now();
        let lastPersistMs = performance.now();
        let atlasFetchCtrl: AbortController | null = null;
        let atlasAssetCtrl: AbortController | null = null;
        let assetInFlightCount = 0;
        let svgInFlightCount = 0;

        const escapeHtmlSafe = (s: string) =>
          s
            .replace(/&/g, '&amp;')
            .replace(/</g, '&lt;')
            .replace(/>/g, '&gt;')
            .replace(/"/g, '&quot;')
            .replace(/'/g, '&#39;');

        const rasterizeDataUriToRgba = async (
          dataUri: string,
          maxW = 960,
          maxH = 640,
        ): Promise<{ w: number; h: number; rgba: Uint8ClampedArray } | null> => {
          const isSvg = dataUri.toLowerCase().startsWith('data:image/svg');
          const imgEl = await new Promise<HTMLImageElement>((resolve, reject) => {
            const el = new Image();
            el.decoding = 'async';
            el.onload = () => resolve(el);
            el.onerror = () => reject(new Error('data:image decode error'));
            el.src = dataUri;
          });
          const natW = imgEl.naturalWidth || imgEl.width || 48;
          const natH = imgEl.naturalHeight || imgEl.height || 48;
          const scale = Math.min(isSvg ? 2 : 1, maxW / Math.max(1, natW), maxH / Math.max(1, natH));
          const iw = Math.max(8, Math.min(maxW, Math.round(natW * scale)));
          const ih = Math.max(8, Math.min(maxH, Math.round(natH * scale)));
          const off = document.createElement('canvas');
          off.width = iw;
          off.height = ih;
          const octx = off.getContext('2d');
          if (!octx) return null;
          octx.clearRect(0, 0, iw, ih);
          octx.drawImage(imgEl, 0, 0, iw, ih);
          return { w: iw, h: ih, rgba: octx.getImageData(0, 0, iw, ih).data };
        };

        // Matches `AtlasBrowserSettings::accept_lang_idx`: 0=Auto, 1=English (en-US), 2=Turkish (tr-TR), 3=German (de-DE)
        const langTagForAtlas = () => {
          const idx = ex.wasm_atlas_accept_lang_idx?.() ?? 1;
          if (idx === 2) return 'tr-TR';
          if (idx === 3) return 'de-DE';
          if (idx === 0) {
            if (langRef.current === 'tr') return 'tr-TR';
            if (langRef.current === 'de') return 'de-DE';
          }
          return 'en-US';
        };

        let atlasNavStartMs = performance.now();

        const reportNetTiming = (
          reqUrl: string,
          status: number,
          wireBytes: number,
          t0: number,
          kindCode: number,
        ) => {
          if (!alive || !ex.wasm_atlas_alloc_rx || !ex.wasm_atlas_log_net_timing) return;
          const enc = new TextEncoder();
          const ub = enc.encode(reqUrl.slice(0, 1024));
          const rxPtr = ex.wasm_atlas_alloc_rx(ub.length);
          if (!rxPtr) return;
          new Uint8Array(ex.memory.buffer, rxPtr, ub.length).set(ub);
          const dur = Math.max(1, Math.round(performance.now() - t0));
          const startOff = Math.max(0, Math.round(t0 - atlasNavStartMs));
          ex.wasm_atlas_log_net_timing(ub.length, status, Math.max(0, wireBytes | 0), dur, startOff, kindCode);
        };

        const formatHeadersObj = (obj: Record<string, unknown> | null | undefined): string => {
          if (!obj || typeof obj !== 'object') return '';
          return Object.entries(obj)
            .slice(0, 20)
            .map(([k, v]) => `${k}: ${String(v ?? '').slice(0, 180)}`)
            .join('\n');
        };

        const reportNetMeta = (
          reqUrl: string,
          contentType: string,
          reqHeadersText: string,
          respHeadersText: string,
          previewText: string,
        ) => {
          if (!alive || !ex.wasm_atlas_alloc_rx || !ex.wasm_atlas_log_net_meta) return;
          const enc = new TextEncoder();
          const ub = enc.encode(reqUrl.slice(0, 1024));
          const cb = enc.encode(contentType.slice(0, 128));
          const rqb = enc.encode(reqHeadersText.slice(0, 1200));
          const rsb = enc.encode(respHeadersText.slice(0, 1600));
          const pb = enc.encode(previewText.slice(0, 1200));
          const total = ub.length + cb.length + rqb.length + rsb.length + pb.length;
          const rxPtr = ex.wasm_atlas_alloc_rx(total);
          if (!rxPtr) return;
          const dst = new Uint8Array(ex.memory.buffer, rxPtr, total);
          let off = 0;
          dst.set(ub, off); off += ub.length;
          dst.set(cb, off); off += cb.length;
          dst.set(rqb, off); off += rqb.length;
          dst.set(rsb, off); off += rsb.length;
          dst.set(pb, off);
          ex.wasm_atlas_log_net_meta(ub.length, cb.length, rqb.length, rsb.length, pb.length);
        };

        const readScopedCookieHeader = (targetUrl: string): string => {
          if (!alive || !ex.wasm_atlas_alloc_rx || !ex.wasm_atlas_cookie_header_len || !ex.wasm_atlas_cookie_header_ptr) {
            return '';
          }
          const ub = new TextEncoder().encode(targetUrl.slice(0, 1024));
          const p = ex.wasm_atlas_alloc_rx(ub.length);
          if (!p) return '';
          new Uint8Array(ex.memory.buffer, p, ub.length).set(ub);
          const len = ex.wasm_atlas_cookie_header_len(ub.length);
          if (len <= 0) return '';
          const cp = ex.wasm_atlas_cookie_header_ptr();
          return new TextDecoder().decode(new Uint8Array(ex.memory.buffer, cp, len).slice());
        };

        const storeHostSetCookies = (finalUrl: string, setCookies: unknown) => {
          if (!alive || !Array.isArray(setCookies) || setCookies.length === 0) return;
          if (!ex.wasm_atlas_alloc_rx || !ex.wasm_atlas_set_cookies_from_host) return;
          let host = '';
          try { host = new URL(finalUrl).hostname.toLowerCase(); } catch { return; }
          if (!host) return;
          const joined = setCookies.map((s) => String(s || '').trim()).filter(Boolean).join('\n');
          if (!joined) return;
          const enc = new TextEncoder();
          const hb = enc.encode(host);
          const cb = enc.encode(joined.slice(0, 2048));
          const p = ex.wasm_atlas_alloc_rx(hb.length + cb.length);
          if (!p) return;
          const dst = new Uint8Array(ex.memory.buffer, p, hb.length + cb.length);
          dst.set(hb, 0);
          dst.set(cb, hb.length);
          ex.wasm_atlas_set_cookies_from_host(hb.length, cb.length);
        };

        const reportAssetErr = (assetUrl: string, reason: string) => {
          if (!alive || !ex.wasm_atlas_alloc_rx || !ex.wasm_atlas_record_asset_error) return;
          const enc = new TextEncoder();
          const ub = enc.encode(assetUrl);
          const eb = enc.encode(reason.slice(0, 120));
          const rxPtr = ex.wasm_atlas_alloc_rx(ub.length + eb.length);
          if (!rxPtr) return;
          const dst = new Uint8Array(ex.memory.buffer, rxPtr, ub.length + eb.length);
          dst.set(ub, 0);
          dst.set(eb, ub.length);
          ex.wasm_atlas_record_asset_error(ub.length, eb.length);
        };

        const rasterizeBlobToRgba = async (
          blob: Blob,
          forceSvg: boolean,
          maxW = 960,
          maxH = 640,
        ): Promise<{ w: number; h: number; rgba: Uint8ClampedArray } | null> => {
          const isSvg = forceSvg || blob.type.toLowerCase().includes('svg');
          if (!isSvg && typeof createImageBitmap === 'function') {
            try {
              const bmp = await createImageBitmap(blob);
              try {
                const scale = Math.min(1, maxW / Math.max(1, bmp.width), maxH / Math.max(1, bmp.height));
                const iw = Math.max(8, Math.round(bmp.width * scale));
                const ih = Math.max(8, Math.round(bmp.height * scale));
                const off = document.createElement('canvas');
                off.width = iw;
                off.height = ih;
                const octx = off.getContext('2d');
                if (!octx) return null;
                octx.drawImage(bmp, 0, 0, iw, ih);
                return { w: iw, h: ih, rgba: octx.getImageData(0, 0, iw, ih).data };
              } finally {
                bmp.close();
              }
            } catch {
              // Fall back to HTMLImageElement (handles SVG, ICO, quirky WebP!)
            }
          }
          const objUrl = URL.createObjectURL(blob);
          try {
            const imgEl = await new Promise<HTMLImageElement>((resolve, reject) => {
              const el = new Image();
              el.decoding = 'async';
              el.onload = () => resolve(el);
              el.onerror = () => reject(new Error('Image decode error'));
              el.src = objUrl;
            });
            let natW = imgEl.naturalWidth || imgEl.width || 0;
            let natH = imgEl.naturalHeight || imgEl.height || 0;
            if (isSvg && (!natW || !natH)) {
              try {
                const svgTxt = await blob.text();
                const vb = svgTxt.match(/viewBox\s*=\s*["']\s*[-\d.]+\s+[-\d.]+\s+([\d.]+)\s+([\d.]+)\s*["']/i);
                if (vb) {
                  natW = Math.max(8, Math.round(parseFloat(vb[1]) || 48));
                  natH = Math.max(8, Math.round(parseFloat(vb[2]) || 48));
                }
              } catch {
                // Keep default
              }
            }
            natW = natW || 48;
            natH = natH || 48;
            const scale = Math.min(2, maxW / Math.max(1, natW), maxH / Math.max(1, natH));
            const effScale = isSvg ? scale : Math.min(1, scale);
            const iw = Math.max(8, Math.min(maxW, Math.round(natW * effScale)));
            const ih = Math.max(8, Math.min(maxH, Math.round(natH * effScale)));
            const off = document.createElement('canvas');
            off.width = iw;
            off.height = ih;
            const octx = off.getContext('2d');
            if (!octx) return null;
            octx.clearRect(0, 0, iw, ih);
            octx.drawImage(imgEl, 0, 0, iw, ih);
            return { w: iw, h: ih, rgba: octx.getImageData(0, 0, iw, ih).data };
          } finally {
            URL.revokeObjectURL(objUrl);
          }
        };

        const deliverRgbaToWasm = (urlKey: string, iw: number, ih: number, rgba: Uint8ClampedArray) => {
          if (!alive || !ex.wasm_atlas_alloc_rx || !ex.wasm_atlas_deliver_image) return;
          const enc = new TextEncoder();
          const ub = enc.encode(urlKey);
          const total = ub.length + rgba.length;
          const rxPtr = ex.wasm_atlas_alloc_rx(total);
          if (!rxPtr) return;
          const dst = new Uint8Array(ex.memory.buffer, rxPtr, total);
          dst.set(ub, 0);
          dst.set(rgba, ub.length);
          ex.wasm_atlas_deliver_image(ub.length, iw, ih, rgba.length);
        };
        ex.wasm_set_locale(LOCALE_TO_IDX[langRef.current] ?? 0);
        ex.wasm_set_theme(themeRef.current === 'daylight' ? 1 : themeRef.current === 'high-contrast' ? 2 : 0);

        const w = ex.wasm_width();
        const h = ex.wasm_height();
        loadIconAtlasIntoWasm(ex, () => alive);

        setBootMs(Math.max(1, Math.round(performance.now() - t0)));
        setStatus('ready');

        const canvas = canvasRef.current;
        if (!canvas) return;
        canvas.width = w;
        canvas.height = h;
        canvas.focus({ preventScroll: true });
        const ctx = canvas.getContext('2d');
        if (!ctx) return;

        const loop = (now: number) => {
          if (!alive) return;
          const dt = Math.min(50, Math.max(1, Math.round(now - lastTs)));
          lastTs = now;
          frameCount += 1;
          if (now - fpsWindowStart >= 1000) {
            setFps(Math.min(60, Math.round((frameCount * 1000) / (now - fpsWindowStart))));
            frameCount = 0;
            fpsWindowStart = now;
          }
          if (now - lastClockSyncMs >= 1000) {
            syncLiveClock();
            const liveCpu = ex.wasm_live_cpu_pct?.();
            if (typeof liveCpu === 'number' && Number.isFinite(liveCpu)) {
              setCpuPct(Math.max(1, Math.min(99, liveCpu)));
            }
            const wasmHeapMb = Math.max(1, Math.round(ex.memory.buffer.byteLength / 1048576));
            const osRamMb = ex.wasm_live_ram_mib?.() ?? wasmHeapMb;
            setRamMib(Math.max(wasmHeapMb, osRamMb));
            lastClockSyncMs = now;
          }
          if (now - lastPersistMs >= 3000) {
            persistWasmState(ex);
            lastPersistMs = now;
          }
          ex.wasm_tick(dt);

          // 1. Live WebAudio Sonata Ambient Synth Sync
          if (ex.wasm_audio_state && audioRef.current) {
            const word = ex.wasm_audio_state();
            const playing = (word & 1) !== 0;
            const track = ((word >> 1) & 0xf) % TRACK_CHORDS.length;
            const vol = ((word >> 8) & 0xff) / 100;
            const au = audioRef.current;
            if (au.ctx.state === 'suspended' && playing && vol > 0) {
              void au.ctx.resume().catch(() => {});
            }
            if (au.track !== track) {
              au.track = track;
              const chord = TRACK_CHORDS[track];
              au.oscs.forEach((osc, oi) => {
                osc.frequency.setTargetAtTime(chord[oi] ?? 220, au.ctx.currentTime, 0.08);
              });
            }
            const targetGain = playing ? Math.min(0.08, vol * 0.06) : 0;
            au.gain.gain.setTargetAtTime(targetGain, au.ctx.currentTime, 0.08);
          }

          // 2. Host Clipboard Outbox Sync (Ctrl+C inside OS -> Host Clipboard & active Bottle X11 clipboard)
          if (ex.wasm_clipboard_out_len && ex.wasm_clipboard_out_ptr && ex.wasm_clipboard_clear_out) {
            const clen = ex.wasm_clipboard_out_len();
            if (clen > 0 && clen < 65536) {
              const cptr = ex.wasm_clipboard_out_ptr();
              const cbytes = new Uint8Array(ex.memory.buffer, cptr, clen).slice();
              ex.wasm_clipboard_clear_out();
              const txt = new TextDecoder().decode(cbytes);
              navigator.clipboard?.writeText(txt).catch(() => {});
              bottlePortalRef.current?.sendClipboard(txt);
            }
          }

          // 3. Atlas v3 Main HTML & Live DuckDuckGo Search Proxy Fetch (abortable + nav_gen race guard + Accept-Language!)
          if (
            ex.wasm_atlas_pending_url_len &&
            ex.wasm_atlas_pending_url_ptr &&
            ex.wasm_atlas_clear_pending_url &&
            ex.wasm_atlas_alloc_rx &&
            ex.wasm_atlas_deliver_html
          ) {
            const ulen = ex.wasm_atlas_pending_url_len();
            if (ulen > 0 && ulen < 4096) {
              const uptr = ex.wasm_atlas_pending_url_ptr();
              const ubytes = new Uint8Array(ex.memory.buffer, uptr, ulen).slice();
              ex.wasm_atlas_clear_pending_url();
              const targetUrl = new TextDecoder().decode(ubytes);
              const reqGen = ex.wasm_atlas_nav_gen?.() ?? 0;
              const reqLang = langTagForAtlas();
              atlasFetchCtrl?.abort();
              atlasAssetCtrl?.abort();
              atlasAssetCtrl = new AbortController();
              const ctrl = new AbortController();
              atlasFetchCtrl = ctrl;
              const reqT0 = performance.now();
              if (targetUrl.startsWith('atlas://search?') && ex.wasm_atlas_deliver_search) {
                atlasNavStartMs = reqT0;
                const qs = targetUrl.slice('atlas://search?'.length);
                const params = new URLSearchParams(qs);
                const q = params.get('q') || '';
                fetch(`/api/v1/atlas/search?q=${encodeURIComponent(q)}&lang=${encodeURIComponent(reqLang)}`, { signal: ctrl.signal })
                  .then(async (r) => ({ status: r.status, jsonText: await r.text() }))
                  .then(({ status, jsonText }) => {
                    if (!alive || (ex.wasm_atlas_nav_gen && ex.wasm_atlas_nav_gen() !== reqGen)) return;
                    const enc = new TextEncoder();
                    const ub = enc.encode(targetUrl);
                    const jb = enc.encode(jsonText);
                    const total = ub.length + jb.length;
                    const rxPtr = ex.wasm_atlas_alloc_rx!(total);
                    if (!alive || !rxPtr) return;
                    const dst = new Uint8Array(ex.memory.buffer, rxPtr, total);
                    dst.set(ub, 0);
                    dst.set(jb, ub.length);
                    ex.wasm_atlas_deliver_search!(ub.length, jb.length);
                    reportNetTiming(targetUrl, status, jb.length, reqT0, 0);
                  })
                  .catch((err) => {
                    if (!alive || ctrl.signal.aborted || (ex.wasm_atlas_nav_gen && ex.wasm_atlas_nav_gen() !== reqGen) || !ex.wasm_atlas_deliver_error) return;
                    const enc = new TextEncoder();
                    const ub = enc.encode(targetUrl);
                    const eb = enc.encode(String(err?.message || 'Search proxy unavailable'));
                    const rxPtr = ex.wasm_atlas_alloc_rx!(ub.length + eb.length);
                    if (!rxPtr) return;
                    const dst = new Uint8Array(ex.memory.buffer, rxPtr, ub.length + eb.length);
                    dst.set(ub, 0);
                    dst.set(eb, ub.length);
                    ex.wasm_atlas_deliver_error(ub.length, eb.length);
                    reportNetTiming(targetUrl, 0, 0, reqT0, 0);
                  });
              } else {
                const isLikelyDownload = /\.(exe|msi|zip|7z|gz|dmg|deb|bin)(\?|$)/i.test(targetUrl);
                if (!isLikelyDownload) {
                  atlasNavStartMs = reqT0;
                }
                const scopedCookie = readScopedCookieHeader(targetUrl);
                const fetchOpts: RequestInit = { signal: ctrl.signal };
                if (scopedCookie) {
                  fetchOpts.headers = { 'X-Atlas-Cookie': scopedCookie };
                }
                fetch(`/api/v1/atlas/fetch?url=${encodeURIComponent(targetUrl)}&lang=${encodeURIComponent(reqLang)}`, fetchOpts)
                  .then(async (r) => ({ httpStatus: r.status, data: await r.json() }))
                  .then(async ({ httpStatus, data }) => {
                    if (!alive || (ex.wasm_atlas_nav_gen && ex.wasm_atlas_nav_gen() !== reqGen)) return;
                    if (data?.download && data?.downloadUrl && ex.wasm_import_host_file_alloc && ex.wasm_atlas_download_finish) {
                      const dlName = String(data.filename || 'download.bin').slice(0, 120);
                      const expectedTotal = Number(data.contentLength) || 0;
                      const enc = new TextEncoder();
                      const pushProg = (recv: number, tot: number) => {
                        if (!alive || !ex.wasm_atlas_download_progress || !ex.wasm_import_host_file_alloc) return;
                        const nb = enc.encode(dlName);
                        const p = ex.wasm_import_host_file_alloc(nb.length);
                        if (!p) return;
                        new Uint8Array(ex.memory.buffer, p, nb.length).set(nb);
                        ex.wasm_atlas_download_progress(nb.length, recv, tot);
                      };
                      pushProg(0, expectedTotal);
                      const dlRes = await fetch(String(data.downloadUrl), { signal: ctrl.signal });
                      if (!dlRes.ok || !dlRes.body) throw new Error(`Download HTTP ${dlRes.status}`);
                      const reader = dlRes.body.getReader();
                      const chunks: Uint8Array[] = [];
                      let received = 0;
                      let lastTick = performance.now();
                      for (;;) {
                        const { done, value } = await reader.read();
                        if (done) break;
                        if (!alive) return;
                        if (value) {
                          chunks.push(value);
                          received += value.byteLength;
                          const nowMs = performance.now();
                          if (nowMs - lastTick > 100) {
                            pushProg(received, expectedTotal || received);
                            lastTick = nowMs;
                          }
                        }
                      }
                      const merged = new Uint8Array(received);
                      let off = 0;
                      for (const c of chunks) {
                        merged.set(c, off);
                        off += c.byteLength;
                      }
                      const MAX_WASM_DL = 31 * 1024 * 1024;
                      const nameB = enc.encode(dlName);
                      const bodySlice = merged.byteLength > MAX_WASM_DL ? merged.subarray(0, MAX_WASM_DL) : merged;
                      if (merged.byteLength > MAX_WASM_DL) {
                        largeFileMapRef.current.set(dlName, new File([merged], dlName));
                      }
                      const ptr = ex.wasm_import_host_file_alloc(nameB.length + bodySlice.byteLength);
                      if (ptr) {
                        const dst = new Uint8Array(ex.memory.buffer, ptr, nameB.length + bodySlice.byteLength);
                        dst.set(nameB, 0);
                        dst.set(bodySlice, nameB.length);
                        ex.wasm_atlas_download_finish(nameB.length, bodySlice.byteLength);
                      }
                      reportNetTiming(targetUrl, dlRes.status, merged.byteLength, reqT0, 4);
                      return;
                    }
                    const enc = new TextEncoder();
                    const finalUrl = String(data?.final_url || targetUrl);
                    const html = data?.ok
                      ? String(data.html || '')
                      : `<html><head><title>Atlas Network Notice</title></head><body style="background:#FFFFFF;color:#0F172A;padding:36px;"><h1>Unable to load ${escapeHtmlSafe(finalUrl)}</h1><p>${escapeHtmlSafe(String(data?.error || 'Network request failed'))}</p></body></html>`;
                    const fb = enc.encode(finalUrl);
                    const hb = enc.encode(html);
                    const total = fb.length + hb.length;
                    const rxPtr = ex.wasm_atlas_alloc_rx!(total);
                    if (!alive || !rxPtr) return;
                    const dst = new Uint8Array(ex.memory.buffer, rxPtr, total);
                    dst.set(fb, 0);
                    dst.set(hb, fb.length);
                    ex.wasm_atlas_deliver_html!(fb.length, hb.length);
                    reportNetTiming(finalUrl, Number(data?.status) || (data?.ok ? httpStatus : 502), hb.length, reqT0, 0);
                    storeHostSetCookies(finalUrl, data?.setCookies);
                    reportNetMeta(
                      finalUrl,
                      String(data?.contentType || 'text/html; charset=utf-8'),
                      formatHeadersObj(data?.requestHeaders),
                      formatHeadersObj(data?.responseHeaders),
                      html.slice(0, 1100),
                    );
                  })
                  .catch((err) => {
                    if (!alive || ctrl.signal.aborted || (ex.wasm_atlas_nav_gen && ex.wasm_atlas_nav_gen() !== reqGen) || !ex.wasm_atlas_deliver_error) return;
                    const enc = new TextEncoder();
                    const ub = enc.encode(targetUrl);
                    const eb = enc.encode(String(err?.message || 'Network connection failed'));
                    const rxPtr = ex.wasm_atlas_alloc_rx!(ub.length + eb.length);
                    if (!rxPtr) return;
                    const dst = new Uint8Array(ex.memory.buffer, rxPtr, ub.length + eb.length);
                    dst.set(ub, 0);
                    dst.set(eb, ub.length);
                    ex.wasm_atlas_deliver_error(ub.length, eb.length);
                    reportNetTiming(targetUrl, 0, 0, reqT0, 0);
                  });
              }
            }
          }

          // 4. Atlas v3 Parallel Subresource Proxy Pipeline (CSS + HD RGBA WebP/PNG/SVG/data:image up to 512 KiB + Data Scripts, up to 6 concurrent!)
          if (
            ex.wasm_atlas_next_asset_kind &&
            ex.wasm_atlas_next_asset_url_ptr &&
            ex.wasm_atlas_next_asset_url_len &&
            ex.wasm_atlas_pop_asset &&
            ex.wasm_atlas_alloc_rx
          ) {
            while (assetInFlightCount < 6) {
              const kind = ex.wasm_atlas_next_asset_kind();
              if (kind !== 1 && kind !== 2 && kind !== 3) break;
              const alen = ex.wasm_atlas_next_asset_url_len();
              const maxUrlLen = kind === 2 ? 512 * 1024 : 4096;
              if (alen > 0 && alen < maxUrlLen) {
                const aptr = ex.wasm_atlas_next_asset_url_ptr();
                const abytes = new Uint8Array(ex.memory.buffer, aptr, alen).slice();
                ex.wasm_atlas_pop_asset();
                const assetUrl = new TextDecoder().decode(abytes);
                const reqGen = ex.wasm_atlas_nav_gen?.() ?? 0;
                const stillFresh = () => alive && (!ex.wasm_atlas_nav_gen || ex.wasm_atlas_nav_gen() === reqGen);
                assetInFlightCount += 1;
                if (kind === 2 && assetUrl.startsWith('data:image/')) {
                  // Decode data:image/* directly via HTMLImageElement (img-src data:, never violates strict connect-src 'self'!)
                  rasterizeDataUriToRgba(assetUrl)
                    .then((dec) => {
                      if (!stillFresh() || !dec) return;
                      deliverRgbaToWasm(assetUrl, dec.w, dec.h, dec.rgba);
                    })
                    .catch(() => {
                      if (stillFresh()) reportAssetErr(assetUrl.slice(0, 64), 'data:image decode failed');
                    })
                    .finally(() => {
                      assetInFlightCount = Math.max(0, assetInFlightCount - 1);
                    });
                  continue;
                }
                if (!atlasAssetCtrl) atlasAssetCtrl = new AbortController();
                const assetSignal = atlasAssetCtrl.signal;
                const assetT0 = performance.now();
                fetch(`/api/v1/atlas/asset?url=${encodeURIComponent(assetUrl)}`, { signal: assetSignal })
                  .then(async (r) => {
                    if (!stillFresh()) return;
                    if (!r.ok) {
                      reportAssetErr(assetUrl, `HTTP ${r.status}`);
                      reportNetTiming(assetUrl, r.status, 0, assetT0, kind);
                      return;
                    }
                    const enc = new TextEncoder();
                    const ub = enc.encode(assetUrl);
                    const upType = r.headers.get('x-atlas-upstream-type') || r.headers.get('content-type') || '';
                    let respHdrText = '';
                    const rawAtlasHdr = r.headers.get('x-atlas-headers');
                    if (rawAtlasHdr) {
                      try {
                        respHdrText = formatHeadersObj(JSON.parse(decodeURIComponent(rawAtlasHdr)));
                      } catch {
                        respHdrText = '';
                      }
                    }
                    if (kind === 1 && ex.wasm_atlas_deliver_css) {
                      const cssText = (await r.text()).slice(0, 256 * 1024);
                      if (!stillFresh()) return;
                      const cb = enc.encode(cssText);
                      const total = ub.length + cb.length;
                      const rxPtr = ex.wasm_atlas_alloc_rx!(total);
                      if (!stillFresh() || !rxPtr) return;
                      const dst = new Uint8Array(ex.memory.buffer, rxPtr, total);
                      dst.set(ub, 0);
                      dst.set(cb, ub.length);
                      ex.wasm_atlas_deliver_css(ub.length, cb.length);
                      reportNetTiming(assetUrl, r.status, cb.length, assetT0, 1);
                      reportNetMeta(assetUrl, upType || 'text/css', `GET ${assetUrl}`, respHdrText, cssText.slice(0, 1000));
                    } else if (kind === 2 && ex.wasm_atlas_deliver_image) {
                      const blob = await r.blob();
                      if (!stillFresh()) return;
                      const looksSvg =
                        blob.type.toLowerCase().includes('svg') ||
                        assetUrl.toLowerCase().split('?')[0].endsWith('.svg');
                      const dec = await rasterizeBlobToRgba(blob, looksSvg);
                      if (!stillFresh()) return;
                      if (!dec) {
                        reportAssetErr(assetUrl, 'image rasterization failed');
                        reportNetTiming(assetUrl, r.status, blob.size, assetT0, 2);
                        return;
                      }
                      deliverRgbaToWasm(assetUrl, dec.w, dec.h, dec.rgba);
                      reportNetTiming(assetUrl, r.status, blob.size, assetT0, 2);
                      reportNetMeta(assetUrl, upType || blob.type || 'image/*', `GET ${assetUrl}`, respHdrText, `Image ${dec.w}x${dec.h} (${blob.size} bytes)`);
                    } else if (kind === 3 && ex.wasm_atlas_deliver_script) {
                      const jsText = (await r.text()).slice(0, 256 * 1024);
                      if (!stillFresh()) return;
                      const jb = enc.encode(jsText);
                      const total = ub.length + jb.length;
                      const rxPtr = ex.wasm_atlas_alloc_rx!(total);
                      if (!stillFresh() || !rxPtr) return;
                      const dst = new Uint8Array(ex.memory.buffer, rxPtr, total);
                      dst.set(ub, 0);
                      dst.set(jb, ub.length);
                      ex.wasm_atlas_deliver_script(ub.length, jb.length);
                      reportNetTiming(assetUrl, r.status, jb.length, assetT0, 3);
                      reportNetMeta(assetUrl, upType || 'application/javascript', `GET ${assetUrl}`, respHdrText, jsText.slice(0, 1000));
                    }
                  })
                  .catch(() => {
                    if (stillFresh()) {
                      reportAssetErr(assetUrl, 'network fetch failed');
                      reportNetTiming(assetUrl, 0, 0, assetT0, kind);
                    }
                  })
                  .finally(() => {
                    assetInFlightCount = Math.max(0, assetInFlightCount - 1);
                  });
              } else {
                ex.wasm_atlas_pop_asset();
              }
            }
          }

          // 4b. Atlas v3 Native Inline `<svg>` Pixel-Perfect Rasterizer (Lucide icons, brand marks, Google logo!)
          if (
            ex.wasm_atlas_next_svg_xml_len &&
            ex.wasm_atlas_next_svg_key_ptr &&
            ex.wasm_atlas_next_svg_key_len &&
            ex.wasm_atlas_next_svg_xml_ptr &&
            ex.wasm_atlas_pop_svg
          ) {
            while (svgInFlightCount < 6) {
              const xlen = ex.wasm_atlas_next_svg_xml_len();
              if (xlen <= 0) break;
              const klen = ex.wasm_atlas_next_svg_key_len();
              const kptr = ex.wasm_atlas_next_svg_key_ptr();
              const xptr = ex.wasm_atlas_next_svg_xml_ptr();
              const keyBytes = new Uint8Array(ex.memory.buffer, kptr, klen).slice();
              const xmlBytes = new Uint8Array(ex.memory.buffer, xptr, xlen).slice();
              ex.wasm_atlas_pop_svg();
              const svgKey = new TextDecoder().decode(keyBytes);
              const svgXml = new TextDecoder().decode(xmlBytes);
              const reqGen = ex.wasm_atlas_nav_gen?.() ?? 0;
              svgInFlightCount += 1;
              const svgBlob = new Blob([svgXml], { type: 'image/svg+xml;charset=utf-8' });
              rasterizeBlobToRgba(svgBlob, true, 512, 320)
                .then((dec) => {
                  if (!alive || !dec || (ex.wasm_atlas_nav_gen && ex.wasm_atlas_nav_gen() !== reqGen)) return;
                  deliverRgbaToWasm(svgKey, dec.w, dec.h, dec.rgba);
                })
                .catch(() => {
                  if (alive && (!ex.wasm_atlas_nav_gen || ex.wasm_atlas_nav_gen() === reqGen)) {
                    reportAssetErr(svgKey, 'inline SVG decode error');
                  }
                })
                .finally(() => {
                  svgInFlightCount = Math.max(0, svgInFlightCount - 1);
                });
            }
          }

          // 4c. AtlasJsV2 Async `fetch(url)` Bridge (sandboxed via SSRF-guarded /api/v1/atlas/fetch)
          if (
            ex.wasm_atlas_pending_js_fetch_len &&
            ex.wasm_atlas_pending_js_fetch_ptr &&
            ex.wasm_atlas_pop_js_fetch &&
            ex.wasm_atlas_deliver_js_fetch &&
            ex.wasm_atlas_alloc_rx
          ) {
            const jflen = ex.wasm_atlas_pending_js_fetch_len();
            if (jflen > 0 && jflen < 2048) {
              const jfptr = ex.wasm_atlas_pending_js_fetch_ptr();
              const jfUrl = new TextDecoder().decode(new Uint8Array(ex.memory.buffer, jfptr, jflen).slice());
              ex.wasm_atlas_pop_js_fetch();
              const jfT0 = performance.now();
              const scopedCookie = readScopedCookieHeader(jfUrl);
              fetch(`/api/v1/atlas/fetch?url=${encodeURIComponent(jfUrl)}`, scopedCookie ? { headers: { 'X-Atlas-Cookie': scopedCookie } } : undefined)
                .then((r) => r.json())
                .then((data) => {
                  if (!alive || !ex.wasm_atlas_alloc_rx || !ex.wasm_atlas_deliver_js_fetch) return;
                  const bodyStr = String(data?.html || '').slice(0, 65536);
                  const enc = new TextEncoder();
                  const ub = enc.encode(jfUrl);
                  const bb = enc.encode(bodyStr);
                  const ptr = ex.wasm_atlas_alloc_rx(ub.length + bb.length);
                  if (!ptr) return;
                  const dst = new Uint8Array(ex.memory.buffer, ptr, ub.length + bb.length);
                  dst.set(ub, 0);
                  dst.set(bb, ub.length);
                  ex.wasm_atlas_deliver_js_fetch(ub.length, bb.length);
                  reportNetTiming(jfUrl, Number(data?.status) || 200, bb.length, jfT0, 3);
                  reportNetMeta(jfUrl, String(data?.contentType || 'text/plain'), formatHeadersObj(data?.requestHeaders), formatHeadersObj(data?.responseHeaders), bodyStr.slice(0, 900));
                })
                .catch(() => {
                  if (alive) reportNetTiming(jfUrl, 0, 0, jfT0, 3);
                });
            }
          }

          // 4d. Screen-Reader ARIA Live Announcements Bridge (WASM -> DOM `<div aria-live="polite">`)
          if (ex.wasm_a11y_announce_len && ex.wasm_a11y_announce_ptr && ex.wasm_a11y_clear) {
            const alen = ex.wasm_a11y_announce_len();
            if (alen > 0 && alen < 512) {
              const aptr = ex.wasm_a11y_announce_ptr();
              const msg = new TextDecoder().decode(new Uint8Array(ex.memory.buffer, aptr, alen).slice());
              ex.wasm_a11y_clear();
              setA11yText(msg);
            }
          }

          // 4e. Store 1-Click Official Windows .exe Live Download -> ~/Downloads -> Bottle Launch
          if (
            ex.wasm_store_pending_dl_url_len &&
            ex.wasm_store_pending_dl_url_ptr &&
            ex.wasm_store_pending_dl_name_len &&
            ex.wasm_store_pending_dl_name_ptr &&
            ex.wasm_store_clear_pending_dl &&
            ex.wasm_import_host_file_alloc &&
            ex.wasm_store_dl_finish
          ) {
            const sulen = ex.wasm_store_pending_dl_url_len();
            if (sulen > 0 && sulen < 2048) {
              const suptr = ex.wasm_store_pending_dl_url_ptr();
              const snlen = ex.wasm_store_pending_dl_name_len();
              const snptr = ex.wasm_store_pending_dl_name_ptr();
              const storeUrl = new TextDecoder().decode(new Uint8Array(ex.memory.buffer, suptr, sulen).slice());
              const storeFname =
                snlen > 0 && snlen < 256
                  ? new TextDecoder().decode(new Uint8Array(ex.memory.buffer, snptr, snlen).slice())
                  : 'installer.exe';
              ex.wasm_store_clear_pending_dl();
              fetch(`/api/v1/atlas/download?url=${encodeURIComponent(storeUrl)}&filename=${encodeURIComponent(storeFname)}`)
                .then(async (r) => {
                  if (!r.ok) throw new Error(`HTTP ${r.status}`);
                  const totalHdr = Number(r.headers.get('content-length')) || 0;
                  let full: Uint8Array;
                  if (r.body) {
                    const reader = r.body.getReader();
                    const chunks: Uint8Array[] = [];
                    let rec = 0;
                    for (;;) {
                      const { done, value } = await reader.read();
                      if (done) break;
                      if (value) {
                        chunks.push(value);
                        rec += value.byteLength;
                        if (alive && ex.wasm_store_dl_progress) {
                          const pct = totalHdr > 0 ? Math.min(98, Math.round((rec * 100) / totalHdr)) : Math.min(95, Math.round(rec / 24576));
                          ex.wasm_store_dl_progress(Math.max(4, pct));
                        }
                      }
                    }
                    full = new Uint8Array(rec);
                    let off = 0;
                    for (const ch of chunks) {
                      full.set(ch, off);
                      off += ch.byteLength;
                    }
                  } else {
                    full = new Uint8Array(await r.arrayBuffer());
                  }
                  if (!alive || !ex.wasm_import_host_file_alloc || !ex.wasm_store_dl_finish) return;
                  const nb = new TextEncoder().encode(storeFname);
                  const ptr = ex.wasm_import_host_file_alloc(nb.length + full.byteLength);
                  if (!ptr) {
                    ex.wasm_store_dl_error?.();
                    return;
                  }
                  const dst = new Uint8Array(ex.memory.buffer, ptr, nb.length + full.byteLength);
                  dst.set(nb, 0);
                  dst.set(full, nb.length);
                  ex.wasm_store_dl_finish(nb.length, full.byteLength);
                })
                .catch(() => {
                  if (alive) ex.wasm_store_dl_error?.();
                });
            }
          }

          // 5. Seamless Rootless Bottle Execution Queue (WASM -> LiveBottlePortal)
          if (
            ex.wasm_bottle_pending_exec_seq &&
            ex.wasm_bottle_pending_exec_json_ptr &&
            ex.wasm_bottle_pending_exec_json_len &&
            ex.wasm_bottle_pending_exec_bytes_ptr &&
            ex.wasm_bottle_pending_exec_bytes_len &&
            ex.wasm_bottle_ack_exec
          ) {
            const seq = ex.wasm_bottle_pending_exec_seq();
            if (seq > 0) {
              const jlen = ex.wasm_bottle_pending_exec_json_len();
              const jptr = ex.wasm_bottle_pending_exec_json_ptr();
              const blen = ex.wasm_bottle_pending_exec_bytes_len();
              const bptr = ex.wasm_bottle_pending_exec_bytes_ptr();
              const metaStr = jlen > 0 && jptr ? new TextDecoder().decode(new Uint8Array(ex.memory.buffer, jptr, jlen).slice()) : '{}';
              const binCopy = blen > 0 && bptr ? new Uint8Array(ex.memory.buffer, bptr, blen).slice() : new Uint8Array(0);
              ex.wasm_bottle_ack_exec();
              try {
                const meta = JSON.parse(metaStr) as {
                  filename?: string;
                  installedWinPath?: string | null;
                };
                const portal = bottlePortalRef.current;
                if (portal) {
                  if (meta.installedWinPath) {
                    const launched = portal.launchInstalled(meta.installedWinPath);
                    if (!launched && binCopy.byteLength >= 64) {
                      void portal.startBinary(meta.filename || 'app.exe', binCopy);
                    }
                  } else if (meta.filename && largeFileMapRef.current.has(meta.filename)) {
                    const fullFile = largeFileMapRef.current.get(meta.filename)!;
                    void fullFile.arrayBuffer().then((ab) => portal.startBinary(fullFile.name, new Uint8Array(ab)));
                  } else if (binCopy.byteLength >= 64) {
                    void portal.startBinary(meta.filename || 'program.exe', binCopy);
                  }
                }
              } catch {
                // Ignore malformed exec handoff json
              }
            }
          }

          if (
            ex.wasm_bottle_pending_action_len &&
            ex.wasm_bottle_pending_action_ptr &&
            ex.wasm_bottle_ack_action
          ) {
            const alen = ex.wasm_bottle_pending_action_len();
            if (alen > 0 && alen < 4096) {
              const aptr = ex.wasm_bottle_pending_action_ptr();
              const actStr = new TextDecoder().decode(new Uint8Array(ex.memory.buffer, aptr, alen).slice());
              ex.wasm_bottle_ack_action();
              try {
                const act = JSON.parse(actStr) as { action?: string };
                if (act.action === 'close_runner') {
                  bottlePortalRef.current?.closeActiveWindow();
                } else if (act.action === 'kill_all_processes' || act.action === 'reset_bottle') {
                  bottlePortalRef.current?.terminateSession();
                  if (act.action === 'reset_bottle') setBottleInstalled([]);
                } else if (act.action === 'pick_host_exe') {
                  exeInputRef.current?.click();
                }
              } catch {
                // Ignore malformed action json
              }
            }
          }

          // Clear telemetry queue locally without external POST (strict zero background telemetry!)
          if (ex.wasm_telemetry_len && ex.wasm_clear_telemetry && ex.wasm_telemetry_len() > 0) {
            ex.wasm_clear_telemetry();
          }

          const ptr = ex.wasm_framebuffer_ptr();
          const slice = new Uint8ClampedArray(ex.memory.buffer, ptr, w * h * 4);
          const img = new ImageData(slice, w, h);
          ctx.putImageData(img, 0, 0);

          // 6. Lock Seamless Rootless Bottle Portal 1:1 to Native Ammqr OS Prism Window Client Rect
          if (
            bottlePortalRef.current &&
            ex.wasm_bottle_portal_visible &&
            ex.wasm_bottle_client_rect_x &&
            ex.wasm_bottle_client_rect_y &&
            ex.wasm_bottle_client_rect_w &&
            ex.wasm_bottle_client_rect_h
          ) {
            const vis = ex.wasm_bottle_portal_visible() === 1;
            const cr = canvas.getBoundingClientRect();
            const sr = stageRef.current?.getBoundingClientRect();
            if (vis && cr.width > 0 && cr.height > 0 && sr) {
              const sx = cr.width / w;
              const sy = cr.height / h;
              const offX = cr.left - sr.left;
              const offY = cr.top - sr.top;
              const cx = ex.wasm_bottle_client_rect_x();
              const cy = ex.wasm_bottle_client_rect_y();
              const cw = ex.wasm_bottle_client_rect_w();
              const ch = ex.wasm_bottle_client_rect_h();
              bottlePortalRef.current.syncLayout(
                offX + cx * sx,
                offY + cy * sy,
                cw * sx,
                ch * sy,
                true,
                10 * sx,
              );
              bottlePortalRef.current.resizeRemote(cw, ch);
            } else {
              bottlePortalRef.current.syncLayout(0, 0, 0, 0, false, 0);
            }
          }

          rafId = requestAnimationFrame(loop);
        };
        rafId = requestAnimationFrame(loop);
      } catch {
        if (alive) setStatus('error');
      }
    }

    boot();
    return () => {
      alive = false;
      window.removeEventListener('beforeunload', onBeforeUnload);
      persistWasmState(wasmRef.current);
      cancelAnimationFrame(rafId);
      if (audioRef.current) {
        void audioRef.current.ctx.close().catch(() => {});
        audioRef.current = null;
      }
    };
  }, [isMobileGuard]);

  // Non-passive native wheel + Space-scroll capture guard on canvas (ZERO host page scroll leak!)
  useEffect(() => {
    const c = canvasRef.current;
    if (!c || isMobileGuard) return;
    const onNativeWheel = (e: WheelEvent) => {
      if (!wasmRef.current?.wasm_mouse_wheel) return;
      e.preventDefault();
      const rect = c.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const x = Math.round(((e.clientX - rect.left) * c.width) / rect.width);
      const y = Math.round(((e.clientY - rect.top) * c.height) / rect.height);
      wasmRef.current.wasm_mouse_wheel(x, y, Math.round(e.deltaY));
    };
    const onWindowKeyDown = (e: KeyboardEvent) => {
      const ae = document.activeElement;
      const isHostInput =
        ae &&
        (ae.tagName === 'INPUT' ||
          ae.tagName === 'TEXTAREA' ||
          ae.tagName === 'SELECT' ||
          (ae as HTMLElement).isContentEditable);
      if (isHostInput) return;
      if (e.code === 'Space' && wasmRef.current) {
        // Prevent outer webpage PageDown when Space is pressed for OS Quick Preview!
        e.preventDefault();
        if (ae !== c) {
          c.focus({ preventScroll: true });
          wasmRef.current.wasm_key_char(e.repeat ? 0xE020 : 32);
        }
      }
    };
    c.addEventListener('wheel', onNativeWheel, { passive: false });
    window.addEventListener('keydown', onWindowKeyDown, { capture: true });
    return () => {
      c.removeEventListener('wheel', onNativeWheel);
      window.removeEventListener('keydown', onWindowKeyDown, { capture: true });
    };
  }, [isMobileGuard]);

  // Synchronize Pointer Lock & Keyboard Lock states cleanly
  useEffect(() => {
    const onPlChange = () => {
      setPointerLocked(document.pointerLockElement === canvasRef.current);
    };
    const onFsChange = () => {
      if (!document.fullscreenElement) {
        const nav = navigator as Navigator & { keyboard?: { unlock?: () => void } };
        nav.keyboard?.unlock?.();
        setKbdLocked(false);
      }
    };
    document.addEventListener('pointerlockchange', onPlChange);
    document.addEventListener('fullscreenchange', onFsChange);
    return () => {
      document.removeEventListener('pointerlockchange', onPlChange);
      document.removeEventListener('fullscreenchange', onFsChange);
    };
  }, []);

  const enterFullscreenWithKeyboardLock = async () => {
    try {
      const target = stageRef.current || canvasRef.current;
      await target?.requestFullscreen?.();
      const nav = navigator as Navigator & {
        keyboard?: { lock?: (keys?: string[]) => Promise<void> };
      };
      if (nav.keyboard?.lock) {
        await nav.keyboard.lock(['AltLeft', 'AltRight', 'Tab', 'Space', 'Escape', 'KeyW', 'KeyT']);
        setKbdLocked(true);
      }
      canvasRef.current?.focus({ preventScroll: true });
    } catch {
      // Fallback: standard fullscreen without Keyboard Lock API
    }
  };

  const togglePointerLock = () => {
    if (document.pointerLockElement === canvasRef.current) {
      document.exitPointerLock?.();
    } else {
      canvasRef.current?.requestPointerLock?.();
    }
  };

  useEffect(() => {
    if (!wasmRef.current) return;
    if (lang in LOCALE_TO_IDX) {
      wasmRef.current.wasm_set_locale(LOCALE_TO_IDX[lang]);
    }
  }, [lang]);

  useEffect(() => {
    if (!wasmRef.current) return;
    wasmRef.current.wasm_set_theme(theme === 'daylight' ? 1 : theme === 'high-contrast' ? 2 : 0);
  }, [theme]);

  const toCanvasCoords = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const c = canvasRef.current;
    if (!c) return { x: 0, y: 0 };
    const rect = c.getBoundingClientRect();
    return {
      x: Math.round(((e.clientX - rect.left) * c.width) / rect.width),
      y: Math.round(((e.clientY - rect.top) * c.height) / rect.height),
    };
  };

  const pasteFromHostClipboard = async () => {
    const ex = wasmRef.current;
    if (!ex?.wasm_clipboard_alloc || !ex?.wasm_clipboard_paste) return;
    try {
      const txt = await navigator.clipboard?.readText?.();
      if (!txt) return;
      const bytes = new TextEncoder().encode(txt.slice(0, 8192));
      const ptr = ex.wasm_clipboard_alloc(bytes.length);
      if (ptr) {
        new Uint8Array(ex.memory.buffer, ptr, bytes.length).set(bytes);
        ex.wasm_clipboard_paste(bytes.length);
      }
    } catch {
      // Clipboard permission denied gracefully ignored
    }
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLCanvasElement>) => {
    if (!wasmRef.current) return;
    ensureWebAudio();
    const isAltGr = e.getModifierState?.('AltGraph') || (e.ctrlKey && e.altKey);
    const mod = (e.metaKey || e.ctrlKey) && !isAltGr;
    const low = e.key.toLowerCase();

    // Animated Keyboard Layout Switcher (`Alt+Shift`, guarded against `AltGr+Shift` / `Ctrl+Alt+Shift`!)
    if (!isAltGr && !e.ctrlKey && !e.metaKey && ((e.altKey && e.key === 'Shift') || (e.shiftKey && e.key === 'Alt'))) {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(0xE029);
      return;
    }

    // Atlas DevTools Render Doctor (`F12`)
    if (e.key === 'F12') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(0xE02A);
      return;
    }

    // Global Search (`Alt+Space` & `Ctrl+Space` / `Cmd+Space`) & Mission Control (`Alt+Tab` / `F3`)
    if ((e.altKey || e.ctrlKey || e.metaKey) && !isAltGr && e.code === 'Space') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(0xE02C);
      return;
    }
    if (e.altKey && e.key === 'Tab') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(0xE025);
      return;
    }
    if (e.key === 'F3') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(0xE026);
      return;
    }
    // Alt+F4 closes focused window; Alt+Arrow snaps/maximizes/restores focused window!
    if (e.altKey && !e.ctrlKey && !e.metaKey) {
      if (e.key === 'F4') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE031); return; }
      if (e.key === 'ArrowLeft') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE032); return; }
      if (e.key === 'ArrowRight') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE033); return; }
      if (e.key === 'ArrowUp') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE034); return; }
      if (e.key === 'ArrowDown') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE035); return; }
    }

    // Finder / Atlas / OS shortcuts (Unicode PUA 0xE000..=0xE0FF so international/Turkish letters NEVER collide!)
    if (mod) {
      if (low === 'a') {
        e.preventDefault();
        if (!e.repeat) wasmRef.current.wasm_key_char(0xE02B);
        return;
      }
      if (low === 'c') {
        e.preventDefault();
        if (!e.repeat) wasmRef.current.wasm_key_char(0xE028);
        return;
      }
      if (low === 'x') {
        e.preventDefault();
        if (!e.repeat) wasmRef.current.wasm_key_char(0xE037);
        return;
      }
      if (low === 'v') {
        e.preventDefault();
        if (!e.repeat) void pasteFromHostClipboard();
        return;
      }
      if (low === 'l') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE021); return; }
      if (low === 'w') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE022); return; }
      if (low === 'f') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE023); return; }
      if (low === 'r') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE024); return; }
      if (low === '1') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE001); return; }
      if (low === '2') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE002); return; }
      if (low === '3') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE003); return; }
      if (low === '4') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE004); return; }
      if (low === 't') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE014); return; }
      if (low === 'd') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE015); return; }
      if (low === 'k') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE016); return; }
      if (low === 's') { e.preventDefault(); if (!e.repeat) wasmRef.current.wasm_key_char(0xE01B); return; }
      if (low === 'z') {
        e.preventDefault();
        wasmRef.current.wasm_key_char(e.shiftKey ? 0xE018 : 0xE017);
        return;
      }
      if (low === 'y') {
        e.preventDefault();
        wasmRef.current.wasm_key_char(0xE018);
        return;
      }
      if (e.shiftKey && (e.key === '.' || e.code === 'Period')) {
        e.preventDefault();
        if (!e.repeat) wasmRef.current.wasm_key_char(0xE019);
        return;
      }
    }

    // Fresh Space (32) toggles Preview; held auto-repeat Space (0xE020) types space in text fields ONLY!
    if (e.code === 'Space') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(e.repeat ? 0xE020 : 32);
      return;
    }
    if (e.key === 'F2') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(0xE01A);
    } else if (e.key === 'Delete') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(0xE01C);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(13);
    } else if (e.key === 'Backspace') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(8);
    } else if (e.key === 'Tab') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(e.shiftKey ? 0xE036 : 9);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      if (!e.repeat) wasmRef.current.wasm_key_char(27);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(16);
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(17);
    } else if (e.key === 'ArrowLeft') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(18);
    } else if (e.key === 'PageUp') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(0xE02D);
    } else if (e.key === 'PageDown') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(0xE02E);
    } else if (e.key === 'Home') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(0xE02F);
    } else if (e.key === 'End') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(0xE030);
    } else if (e.key === 'ArrowRight') {
      e.preventDefault();
      wasmRef.current.wasm_key_char(19);
    } else if (e.key.length === 1 && !mod) {
      e.preventDefault();
      wasmRef.current.wasm_key_char(e.key.codePointAt(0) ?? e.key.charCodeAt(0));
    }
  };

  const trigger = (idx: number) => {
    ensureWebAudio();
    if (idx === 13) {
      try {
        localStorage.removeItem(STATE_STORAGE_KEY);
      } catch {
        // ignore
      }
    }
    wasmRef.current?.wasm_run_cmd_preset(idx);
    if (idx === 13) {
      wasmRef.current?.wasm_set_theme(theme === 'daylight' ? 1 : theme === 'high-contrast' ? 2 : 0);
    }
    canvasRef.current?.focus({ preventScroll: true });
  };

  const openWineBottles = () => {
    ensureWebAudio();
    wasmRef.current?.wasm_wine_open_bottles?.();
    canvasRef.current?.focus({ preventScroll: true });
  };

  const importHostFileIntoWasm = async (file: File) => {
    const ex = wasmRef.current;
    if (!ex) return;
    ensureWebAudio();
    try {
      const MAX_BYTES = 31 * 1024 * 1024;
      if (file.size > MAX_BYTES) {
        largeFileMapRef.current.set(file.name, file);
      } else {
        largeFileMapRef.current.delete(file.name);
      }
      const slice = file.size > MAX_BYTES ? file.slice(0, MAX_BYTES) : file;
      const binBytes = new Uint8Array(await slice.arrayBuffer());
      const nameBytes = new TextEncoder().encode(file.name);
      const total = nameBytes.length + binBytes.length;
      if (ex.wasm_import_host_file_alloc && ex.wasm_import_host_file_apply) {
        const ptr = ex.wasm_import_host_file_alloc(total);
        if (!ptr) return;
        const dst = new Uint8Array(ex.memory.buffer, ptr, total);
        dst.set(nameBytes, 0);
        dst.set(binBytes, nameBytes.length);
        ex.wasm_import_host_file_apply(nameBytes.length, binBytes.length);
        // Mirror non-executable user documents/archives into an active warm Bottle's Downloads folder!
        const isPeOrMsi = /\.(exe|msi|dll)$/i.test(file.name);
        if (!isPeOrMsi && bottlePortalRef.current?.hasActiveSession() && binBytes.byteLength <= 16 * 1024 * 1024) {
          void bottlePortalRef.current.uploadFileToBottle('Downloads', file.name, binBytes);
        }
      } else if (ex.wasm_wine_alloc_exe && ex.wasm_wine_load_exe) {
        const ptr = ex.wasm_wine_alloc_exe(total);
        if (!ptr) return;
        const dst = new Uint8Array(ex.memory.buffer, ptr, total);
        dst.set(nameBytes, 0);
        dst.set(binBytes, nameBytes.length);
        ex.wasm_wine_load_exe(nameBytes.length, binBytes.length);
      }
      canvasRef.current?.focus({ preventScroll: true });
    } catch {
      // Malformed or unreadable file safely ignored
    }
  };

  const openApp = (appId: number) => {
    ensureWebAudio();
    wasmRef.current?.wasm_open_app?.(appId);
    canvasRef.current?.focus({ preventScroll: true });
    stageRef.current?.scrollIntoView({ behavior: 'smooth', block: 'nearest' });
  };

  const toggleAtrium = () => {
    ensureWebAudio();
    wasmRef.current?.wasm_toggle_atrium?.();
    canvasRef.current?.focus({ preventScroll: true });
  };

  const allApps = [
    { id: 1, name: 'Files', icon: '/icons/vault.png?v=1.0.0', sub: 'Folders & documents', suite: 'Core' },
    { id: 19, name: 'Atlas', icon: '/icons/browser.png?v=1.0.0', sub: 'Web browser (CSS+Img)', suite: 'Core' },
    { id: 6, name: 'Notes', icon: '/icons/notes.png?v=1.0.0', sub: 'Notes & checklists', suite: 'Core' },
    { id: 11, name: 'Code', icon: '/icons/forge.png?v=1.0.0', sub: 'Editor, JS & Git', suite: 'Developer' },
    { id: 0, name: 'Terminal', icon: '/icons/shellx.png?v=1.0.0', sub: '30+ POSIX & JS cmds', suite: 'Developer' },
    { id: 3, name: 'Store', icon: '/icons/orb.png?v=1.0.0', sub: 'Apps & updates', suite: 'Core' },
    { id: 2, name: 'Settings', icon: '/icons/settings.png?v=1.0.0', sub: 'Light/Dark & prefs', suite: 'Core' },
    { id: 5, name: 'Activity', icon: '/icons/monitor.png?v=1.0.0', sub: 'CPU, memory & network', suite: 'Core' },
    { id: 9, name: 'Preview', icon: '/icons/reader.png?v=1.0.0', sub: 'Documents & media', suite: 'Productivity' },
    { id: 7, name: 'Calculator', icon: '/icons/calc.png?v=1.0.0', sub: 'Basic, Sci & Graph', suite: 'Productivity' },
    { id: 8, name: 'Clock', icon: '/icons/clock.png?v=1.0.0', sub: 'World clock & timer', suite: 'Productivity' },
    { id: 10, name: 'Reminders', icon: '/icons/tasks.png?v=1.0.0', sub: 'Tasks & checklists', suite: 'Productivity' },
    { id: 15, name: 'Tables', icon: '/icons/sqlvault.png', sub: 'Tables & SQL queries', suite: 'Developer' },
    { id: 21, name: 'Canvas', icon: '/icons/canvas.png', sub: 'Drawing & sketches', suite: 'Media' },
    { id: 22, name: 'Music', icon: '/icons/audio.png?v=1.0.0', sub: 'Live WebAudio synth', suite: 'Media' },
  ];

  const suiteTabs = ['All', 'Core', 'Productivity', 'Developer', 'Media'];
  const visibleApps = suiteTab === 'All' ? allApps : allApps.filter((a) => a.suite === suiteTab);

  const presets = [
    { label: 'Connect to Server (Cmd+K)', idx: 50, icon: '/icons/settings.png' },
    { label: 'Verify Identity (TOFU)', idx: 51, icon: '/icons/aegis.png' },
    { label: 'Server Auth (Keychain)', idx: 52, icon: '/icons/keyring.png' },
    { label: 'Remote SFTP + Quick Actions', idx: 53, icon: '/icons/vault.png' },
    { label: 'SSH Terminal + Atomic Code', idx: 54, icon: '/icons/shellx.png' },
    { label: 'Settings: SSH Keys', idx: 55, icon: '/icons/settings.png' },
    { label: 'Miller Columns (Cmd+3)', idx: 40, icon: '/icons/vault.png' },
    { label: 'Dual Pane + Tabs (Cmd+D)', idx: 41, icon: '/icons/vault.png' },
    { label: 'Gallery View (Cmd+4)', idx: 42, icon: '/icons/reader.png' },
    { label: 'Batch Rename', idx: 43, icon: '/icons/vault.png' },
    { label: 'Previous Versions', idx: 44, icon: '/icons/disks.png' },
    { label: 'Archive Preview (Space)', idx: 47, icon: '/icons/archives.png' },
    { label: 'Software Update', idx: 23, icon: '/icons/settings.png' },
    { label: 'Search (Alt+Space)', idx: 11, icon: '/icons/atrium.png' },
    { label: 'Control Center', idx: 34, icon: '/icons/settings.png' },
    { label: 'Reset State', idx: 13, icon: '/icons/disks.png' },
  ];

  return (
    <div className="container container-wide-stage page-pad">
      <div
        style={{
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'space-between',
          alignItems: 'flex-end',
          gap: 16,
          marginBlockEnd: 24,
        }}
      >
        <div>
          <div className="kicker-dot" style={{ marginBlockEnd: 10 }}>
            {t('try.kicker')}
          </div>
          <h1 className="editorial-h2" style={{ margin: 0 }}>
            {t('try.heading1')} <em>{t('try.heading2')}</em>
          </h1>
        </div>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10 }}>
          <button type="button" className="btn btn-ghost" onClick={() => trigger(28)}>
            <Monitor size={13} /> {t('try.btnDesktop')}
          </button>
          <button type="button" className="btn btn-ghost" onClick={() => trigger(29)}>
            <LayoutGrid size={13} /> {t('try.btnApps')}
          </button>
          <button type="button" className="btn btn-ghost" onClick={toggleAtrium}>
            <Search size={13} /> {t('try.btnSearch')}
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={openWineBottles}
            title="Open WineBridge v2 Bottles Studio (PE32 WoW64 / PE32+ / MSI / DXVK)"
          >
            <Box size={13} /> {t('try.btnBottles')}
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={() => exeInputRef.current?.click()}
            title="Import .exe, .msi, code, text or image directly into live OS RAM"
          >
            <Upload size={13} /> {t('try.btnImport')}
          </button>
          <input
            ref={exeInputRef}
            type="file"
            accept=".exe,.msi,.dll,.txt,.md,.rs,.py,.js,.ts,.json,.html,.css,.png,.jpg,.jpeg,.webp,.svg"
            style={{ display: 'none' }}
            onChange={(e) => {
              const f = e.target.files?.[0];
              if (f) void importHostFileIntoWasm(f);
              e.target.value = '';
            }}
          />
          <button type="button" className="btn btn-ghost" onClick={() => trigger(13)}>
            <RotateCcw size={13} /> {t('try.btnReset')}
          </button>
          <button
            type="button"
            className="btn btn-ghost"
            onClick={togglePointerLock}
            title="Lock pointer for 1:1 VirtIO-Tablet zero-drift cursor"
          >
            <MousePointer2 size={13} /> {pointerLocked ? t('try.btnCursorLocked') : t('try.btnPointerLock')}
          </button>
          <button
            type="button"
            className="btn btn-primary"
            onClick={enterFullscreenWithKeyboardLock}
            title="Fullscreen with Keyboard Lock API (captures Alt+Space, Space, Ctrl+W/T)"
          >
            <Maximize2 size={14} /> {kbdLocked ? t('try.btnFsLocked') : t('try.fullscreen')}
          </button>
        </div>
      </div>

      <ArchFrame>
        <div className="arena-telemetry">
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 14 }}>
            <span>
              CPU <strong style={{ color: 'var(--gold)' }}>{cpuPct}%</strong>
            </span>
            <span>
              RAM <strong style={{ color: 'var(--ink)' }}>{ramMib} MiB</strong>
            </span>
            <span>
              FPS <strong style={{ color: 'var(--verdigris)' }}>{fps}</strong>
            </span>
            <span>
              WARM BOOT <strong style={{ color: 'var(--ink)' }}>{bootMs !== null ? `${bootMs} ms` : '…'}</strong>
            </span>
            <span>
              COI/SAB{' '}
              <strong style={{ color: coiActive ? 'var(--verdigris)' : 'var(--gold)' }}>
                {coiActive ? 'ISOLATED' : 'STD'}
              </strong>
            </span>
            <span>
              RANGE 206{' '}
              <strong style={{ color: rangeOk ? 'var(--verdigris)' : 'var(--muted)' }}>
                {rangeOk === null ? '…' : rangeOk ? 'ACTIVE' : 'FULL'}
              </strong>
            </span>
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4 }}>
              <Wifi size={11} />
              <strong style={{ color: netProxyOk ? 'var(--verdigris)' : 'var(--muted)' }}>
                {netProxyOk ? 'NET PROXY' : 'LOCAL'}
              </strong>
            </span>
          </div>
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
            <Lock size={11} />
            <span>
              AMMQR OS 1.0 WASM32 · SANDBOXED
              {bottleInstalled.length > 0 ? ` · ${bottleInstalled.length} BOTTLE APP${bottleInstalled.length > 1 ? 'S' : ''}` : ''}
            </span>
          </div>
        </div>

        <div
          ref={stageRef}
          className="wasm-stage"
          style={{ position: 'relative', ...(dragOverExe ? { outline: '2px solid #38BDF8', boxShadow: '0 0 28px rgba(56,189,248,0.35)' } : {}) }}
          onDragOver={(e) => {
            e.preventDefault();
            if (!dragOverExe) setDragOverExe(true);
          }}
          onDragLeave={() => setDragOverExe(false)}
          onDrop={(e) => {
            e.preventDefault();
            setDragOverExe(false);
            const f = e.dataTransfer?.files?.[0];
            if (f) void importHostFileIntoWasm(f);
          }}
        >
          <div
            role="status"
            aria-live="polite"
            aria-atomic="true"
            style={{ position: 'absolute', width: 1, height: 1, overflow: 'hidden', clipPath: 'inset(50%)', whiteSpace: 'nowrap' }}
          >
            {a11yText}
          </div>
          <LiveBottlePortal
            ref={bottlePortalRef}
            onStatusChange={handleBottleStatus}
            onWindowGeom={handleBottleWindowGeom}
            onWindowClosed={handleBottleWindowClosed}
            onProgramInstalled={handleBottleProgramInstalled}
            onRemoteClipboard={handleBottleRemoteClipboard}
            onRemoteFileSynced={handleBottleRemoteFileSynced}
            onRaiseWindow={handleBottleRaiseWindow}
          />
          {x86Probe && (
            <div style={{ position: 'absolute', inset: 0, zIndex: 41, background: 'rgba(3,7,14,0.86)', display: 'flex', alignItems: 'center', justifyContent: 'center', padding: 12 }}>
              <WasmX86Surface
                filename={x86Probe.filename}
                binary={x86Probe.bytes}
                assetBaseUrl="/live/v86"
                mode="window"
                onClose={() => setX86Probe(null)}
                onEscalateToTierB={() => setX86Probe(null)}
              />
            </div>
          )}
          {isMobileGuard ? (
            <div
              style={{
                padding: '38px 24px',
                textAlign: 'center',
                background: 'var(--bg-deep)',
                minHeight: 340,
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                justifyContent: 'center',
                gap: 14,
              }}
            >
              <span className="pill-badge amber">
                <Smartphone size={13} /> MOBILE MEMORY GUARD ACTIVE
              </span>
              <h2 className="serif" style={{ margin: 0, fontSize: '1.6rem', fontWeight: 400 }}>
                Lightweight Tour Mode for Touch Devices
              </h2>
              <p style={{ margin: 0, maxWidth: 460, color: 'var(--muted)', fontSize: '0.92rem' }}>
                To protect mobile browser tabs from high framebuffer memory pressure, the full
                1280×720 Rust WebAssembly desktop pauses auto-boot on screens under 768px. Explore
                the 15-app suite below or launch the live runtime on demand.
              </p>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => setIsMobileGuard(false)}
              >
                Boot Full WASM Desktop Anyway (1.7 MiB)
              </button>
            </div>
          ) : (
            <>
              <canvas
                ref={canvasRef}
                tabIndex={0}
                aria-label="Ammqr OS Live WebAssembly Desktop"
                className="wasm-canvas"
                style={{ cursor: pointerLocked ? 'none' : 'default' }}
                onContextMenu={(e) => {
                  e.preventDefault();
                  canvasRef.current?.focus({ preventScroll: true });
                }}
                onPointerDown={(e) => {
                  ensureWebAudio();
                  canvasRef.current?.focus({ preventScroll: true });
                  try {
                    e.currentTarget.setPointerCapture(e.pointerId);
                  } catch {
                    // ignore if unsupported
                  }
                  const pos = pointerLocked ? cursorPosRef.current : toCanvasCoords(e);
                  cursorPosRef.current = pos;
                  wasmRef.current?.wasm_mouse_down(pos.x, pos.y, e.button);
                }}
                onPointerMove={(e) => {
                  let pos: { x: number; y: number };
                  if (pointerLocked) {
                    pos = {
                      x: Math.max(0, Math.min(1279, cursorPosRef.current.x + Math.round(e.movementX))),
                      y: Math.max(0, Math.min(719, cursorPosRef.current.y + Math.round(e.movementY))),
                    };
                  } else {
                    pos = toCanvasCoords(e);
                  }
                  cursorPosRef.current = pos;
                  wasmRef.current?.wasm_mouse_move(pos.x, pos.y);
                  if (!pointerLocked && canvasRef.current && wasmRef.current?.wasm_cursor_kind) {
                    const ck = wasmRef.current.wasm_cursor_kind();
                    canvasRef.current.style.cursor =
                      ck === 1 ? 'ew-resize'
                        : ck === 2 ? 'ns-resize'
                        : ck === 3 ? 'nwse-resize'
                        : ck === 4 ? 'nesw-resize'
                        : 'default';
                  }
                }}
                onPointerUp={(e) => {
                  const pos = pointerLocked ? cursorPosRef.current : toCanvasCoords(e);
                  wasmRef.current?.wasm_mouse_up(pos.x, pos.y, e.button);
                }}
                onPointerCancel={(e) => {
                  const pos = pointerLocked ? cursorPosRef.current : toCanvasCoords(e);
                  wasmRef.current?.wasm_mouse_up(pos.x, pos.y, e.button);
                }}
                onKeyDown={handleKeyDown}
              />
              {status !== 'ready' && (
                <div
                  style={{
                    position: 'absolute',
                    inset: 0,
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'center',
                    background: 'var(--bg-deep)',
                  }}
                >
                  <span className="pill-badge amber">
                    {status === 'loading' ? t('try.loading') : t('try.failed')}
                  </span>
                </div>
              )}
            </>
          )}
        </div>
      </ArchFrame>

      <div className="card" style={{ marginBlockStart: 20 }}>
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            justifyContent: 'space-between',
            alignItems: 'center',
            gap: 10,
            marginBlockEnd: 14,
          }}
        >
          <div className="field-label" style={{ margin: 0 }}>
            {t('try.appsHeading')}
          </div>
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
            {suiteTabs.map((tab) => (
              <button
                key={tab}
                type="button"
                className={suiteTab === tab ? 'btn btn-primary' : 'btn btn-ghost'}
                style={{ padding: '5px 11px', fontSize: '0.68rem' }}
                onClick={() => setSuiteTab(tab)}
              >
                {tab}
              </button>
            ))}
          </div>
        </div>
        <div
          style={{
            display: 'grid',
            gridTemplateColumns: 'repeat(auto-fill, minmax(168px, 1fr))',
            gap: 10,
            marginBlockEnd: 20,
          }}
        >
          {visibleApps.map((app) => (
            <button
              key={app.id}
              type="button"
              onClick={() => openApp(app.id)}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 11,
                padding: '9px 11px',
                background: 'var(--surface)',
                border: '1px solid var(--border)',
                borderRadius: 12,
                cursor: 'pointer',
                textAlign: 'left',
                color: 'var(--ink)',
              }}
            >
              <img
                src={app.icon}
                alt={`${app.name} app icon`}
                width={36}
                height={36}
                style={{
                  borderRadius: 9,
                  display: 'block',
                  flexShrink: 0,
                  border: '1px solid var(--border)',
                }}
              />
              <div style={{ minWidth: 0 }}>
                <div
                  style={{
                    fontSize: '0.84rem',
                    fontWeight: 600,
                    whiteSpace: 'nowrap',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                  }}
                >
                  {app.name}
                </div>
                <div className="mono" style={{ fontSize: '0.64rem', color: 'var(--gold)' }}>
                  {app.sub}
                </div>
              </div>
            </button>
          ))}
        </div>

        <div className="field-label">{t('try.controlsHeading')}</div>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginBlockEnd: 14 }}>
          {presets.map((p) => (
            <button
              key={p.label}
              type="button"
              className="btn btn-ghost"
              onClick={() => trigger(p.idx)}
              style={{ display: 'inline-flex', alignItems: 'center', gap: 7 }}
            >
              <img
                src={p.icon}
                alt=""
                width={16}
                height={16}
                style={{ borderRadius: 4, display: 'block', flexShrink: 0 }}
              />
              {p.label}
            </button>
          ))}
        </div>
        <div
          className="mono"
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            justifyContent: 'space-between',
            gap: 10,
            fontSize: '0.72rem',
            color: 'var(--dim)',
          }}
        >
          <span>{t('try.shortcutsHint')}</span>
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6, color: 'var(--dim)' }}>
            Isolated WASM32 Desktop · Rootless Bottle Bridge
          </span>
        </div>
      </div>
    </div>
  );
};
