// WebSocket protocol v1.
//
// Client -> server: TEXT frames, JSON.
//   {"t":"hello","v":1,"token":"<session token>","id":"<optional 24-hex id>"}  must be first, within 5 s
//   {"t":"mm","x":int,"y":int}                                                 pointer move (screen coordinates)
//   {"t":"md","b":0|1|2,"x":int,"y":int}                                       button down (DOM MouseEvent.button)
//   {"t":"mu","b":0|1|2,"x":int,"y":int}                                       button up
//   {"t":"dc","b":0|1|2,"x":int,"y":int}                                       double-click
//   {"t":"wh","dy":int}                                                        wheel (sign only is used)
//   {"t":"kd","ks":int} / {"t":"ku","ks":int}                                  X11 keysym down / up
//   {"type":"launch_installed","winPath":"C:\\Program Files\\7-Zip\\7zFM.exe"} launch installed GUI program
//   {"t":"ping"}                                                               keep-alive -> {"t":"pong"}
//   {"t":"end"}                                                                user ends the session
//
// Server -> client:
//   TEXT JSON:  {"t":"ready","type":"ready","v":1,"w":W,"h":H,"fps":N,"expiresAt":ms,"kind":"exe|msi","sha256":"..."}
//               {"type":"program_installed","t":"program_installed","name":"...","winPath":"C:\\...","linuxPath":"...","iconPngBase64":"..."}
//               {"type":"program_launched","t":"program_launched","winPath":"C:\\...","linuxPath":"..."}
//               {"type":"window_geom","t":"window_geom","w":W,"h":H,"title":"...","count":N,"resizable":bool}
//               {"t":"ttl","type":"ttl","remainingMs":N}
//               {"t":"error","type":"error","code":"...","message":"..."}
//               {"t":"bye","type":"bye","reason":"ttl|ended|exited|shutdown|error"}
//               {"t":"pong","type":"pong"}
//   BINARY:     byte0 = 0x01 (JPEG full frame) | uint32 BE frame sequence | JPEG bytes
//               byte0 = 0x02 (JPEG cropped rootless window) | uint32 BE seq | uint16 BE w | uint16 BE h | JPEG bytes

export const FRAME_JPEG = 0x01;
export const FRAME_WINDOW_JPEG = 0x02;
export const FRAME_AUDIO = 0x03;
export const MAX_INPUT_MSG = 256;
export const MAX_CONTROL_MSG = 512;
export const MAX_CLIP_CHARS = 32768;
export const MAX_CLIENT_MSG = 65536;

const isInt = (v) => Number.isInteger(v) && Math.abs(v) < 1_000_000;
const KS_OK = (ks) =>
  Number.isInteger(ks) &&
  ((ks >= 0x20 && ks <= 0x7e) || (ks >= 0xa0 && ks <= 0xff) || (ks >= 0xff00 && ks <= 0xffff) ||
    (ks >= 0x01000100 && ks <= 0x0110ffff));

const WIN_EXE_PATH_RE = /^[Cc]:[\\/](?:[^\\/:*?"<>|\x00-\x1f]+[\\/])*[^\\/:*?"<>|\x00-\x1f]+\.[Ee][Xx][Ee]$/;

export function validateWinExePath(winPath) {
  if (typeof winPath !== 'string' || winPath.length < 6 || winPath.length > 260) return null;
  if (!WIN_EXE_PATH_RE.test(winPath)) return null;
  const norm = winPath.replace(/\//g, '\\');
  const segments = norm.slice(3).split('\\');
  if (segments.some((seg) => !seg || seg === '.' || seg === '..')) return null;
  return 'C:\\' + segments.join('\\');
}

const VALID_SYNC_FOLDERS = new Set(['Downloads', 'Desktop', 'Documents']);

export function validateSyncFolder(folder) {
  if (!folder) return 'Downloads';
  const clean = String(folder).trim();
  return VALID_SYNC_FOLDERS.has(clean) ? clean : null;
}

export function validateRelativeDriveCPath(rel) {
  if (typeof rel !== 'string') return null;
  const norm = rel.replace(/\\/g, '/').replace(/^\/+/, '');
  if (!norm || norm.length > 320 || /[\x00-\x1f]/.test(norm)) return null;
  const segs = norm.split('/');
  if (segs.some((seg) => !seg || seg === '.' || seg === '..' || /[:*?"<>|]/.test(seg))) return null;
  return segs.join('/');
}

/**
 * @returns {{ok:true,msg:object,input?:boolean}|{ok:false}} validated, normalised message.
 */
export function parseClientMessage(raw, screen) {
  if (typeof raw !== 'string' || raw.length === 0 || raw.length > MAX_CLIENT_MSG) return { ok: false };
  let m;
  try { m = JSON.parse(raw); } catch { return { ok: false }; }
  if (!m || typeof m !== 'object' || Array.isArray(m)) return { ok: false };
  const kind = typeof m.t === 'string' ? m.t : (typeof m.type === 'string' ? m.type : null);
  if (!kind) return { ok: false };

  // Strict ceilings: 256 B on pointer/key, 512 B on hello/launch_installed, 64 KiB on clipboard text.
  if (kind === 'clip') {
    if (raw.length > MAX_CLIENT_MSG) return { ok: false };
  } else if (kind === 'hello' || kind === 'launch_installed') {
    if (raw.length > MAX_CONTROL_MSG) return { ok: false };
  } else if (raw.length > MAX_INPUT_MSG) {
    return { ok: false };
  }

  const clamp = (v, hi) => Math.max(0, Math.min(hi - 1, v));
  switch (kind) {
    case 'hello': {
      if (m.v !== 1 || typeof m.token !== 'string' || m.token.length === 0 || m.token.length > 128) return { ok: false };
      const id = typeof m.id === 'string' ? m.id : (typeof m.sessionId === 'string' ? m.sessionId : undefined);
      if (id !== undefined && !/^[0-9a-f]{24}$/.test(id)) return { ok: false };
      return { ok: true, msg: { t: 'hello', token: m.token, ...(id ? { id } : {}) } };
    }
    case 'ping':
    case 'end':
      return { ok: true, msg: { t: kind } };
    case 'launch_installed': {
      const cleanPath = validateWinExePath(m.winPath);
      if (!cleanPath) return { ok: false };
      return { ok: true, msg: { t: 'launch_installed', type: 'launch_installed', winPath: cleanPath } };
    }
    case 'mm':
      if (!isInt(m.x) || !isInt(m.y)) return { ok: false };
      return { ok: true, msg: { t: 'mm', x: clamp(m.x, screen.w), y: clamp(m.y, screen.h) }, input: true };
    case 'md':
    case 'mu':
    case 'dc': {
      const btn = m.b === undefined && kind === 'dc' ? 0 : m.b;
      if (!isInt(m.x) || !isInt(m.y) || ![0, 1, 2].includes(btn)) return { ok: false };
      return { ok: true, msg: { t: kind, b: btn + 1, x: clamp(m.x, screen.w), y: clamp(m.y, screen.h) }, input: true };
    }
    case 'wh':
      if (!isInt(m.dy) || m.dy === 0) return { ok: false };
      return { ok: true, msg: { t: 'wh', dy: m.dy < 0 ? -1 : 1 }, input: true };
    case 'kd':
    case 'ku':
      if (!KS_OK(m.ks)) return { ok: false };
      return { ok: true, msg: { t: kind, ks: m.ks }, input: true };
    case 'resize':
      if (!isInt(m.w) || !isInt(m.h) || m.w < 160 || m.h < 120) return { ok: false };
      return {
        ok: true,
        msg: { t: 'resize', w: Math.max(240, Math.min(screen.w, m.w)), h: Math.max(160, Math.min(screen.h, m.h)) },
        input: true,
      };
    case 'close_active':
      return { ok: true, msg: { t: 'close_active' }, input: true };
    case 'clip': {
      if (typeof m.text !== 'string' || m.text.length > MAX_CLIP_CHARS) return { ok: false };
      return { ok: true, msg: { t: 'clip', text: m.text }, input: true };
    }
    default:
      return { ok: false };
  }
}

export function encodeFrame(seq, jpeg) {
  const head = Buffer.allocUnsafe(5);
  head[0] = FRAME_JPEG;
  head.writeUInt32BE(seq >>> 0, 1);
  return Buffer.concat([head, jpeg]);
}

export function encodeWindowFrame(seq, w, h, jpeg) {
  const head = Buffer.allocUnsafe(9);
  head[0] = FRAME_WINDOW_JPEG;
  head.writeUInt32BE(seq >>> 0, 1);
  head.writeUInt16BE(w & 0xffff, 5);
  head.writeUInt16BE(h & 0xffff, 7);
  return Buffer.concat([head, jpeg]);
}

export function encodeAudioFrame(seq, pcm, sampleRate = 24000, channels = 1) {
  const head = Buffer.allocUnsafe(8);
  head[0] = FRAME_AUDIO;
  head.writeUInt32BE(seq >>> 0, 1);
  head.writeUInt16BE(sampleRate & 0xffff, 5);
  head[7] = channels & 0xff;
  return Buffer.concat([head, pcm]);
}
