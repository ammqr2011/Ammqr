// Broker configuration – every knob is an env var with a conservative default.
export function loadConfig(env = process.env) {
  const int = (name, def, { min = -Infinity, max = Infinity } = {}) => {
    const raw = env[name];
    if (raw === undefined || raw === '') return def;
    const n = Number(raw);
    if (!Number.isFinite(n) || n < min || n > max) {
      throw new Error(`Invalid ${name}=${raw} (expected number in [${min}, ${max}])`);
    }
    return n;
  };
  const str = (name, def) => (env[name] === undefined || env[name] === '' ? def : env[name]);
  const bool = (name, def) => {
    const raw = env[name];
    if (raw === undefined || raw === '') return def;
    const low = String(raw).trim().toLowerCase();
    if (low === '1' || low === 'true' || low === 'yes') return true;
    if (low === '0' || low === 'false' || low === 'no') return false;
    throw new Error(`Invalid ${name}=${raw} (expected boolean)`);
  };
  const list = (name, def) => str(name, def).split(',').map((s) => s.trim()).filter(Boolean);

  const screen = str('BRIDGE_SCREEN', '1280x800');
  const m = /^(\d{3,4})x(\d{3,4})$/.exec(screen);
  if (!m) throw new Error(`Invalid BRIDGE_SCREEN=${screen}`);
  const prefixMode = str('BRIDGE_PREFIX_MODE', 'layer');
  if (prefixMode !== 'layer' && prefixMode !== 'tmpfs') {
    throw new Error(`Invalid BRIDGE_PREFIX_MODE=${prefixMode} (expected 'layer' or 'tmpfs')`);
  }
  return {
    host: str('BRIDGE_HOST', '127.0.0.1'),
    port: int('BRIDGE_PORT', 4490, { min: 1, max: 65535 }),

    // --- CORS / WebSocket Origin allow-list (never '*') ---
    allowedOrigins: list(
      'BRIDGE_ALLOWED_ORIGINS',
      'https://ammqr.org,https://www.ammqr.org,http://localhost:5173,http://127.0.0.1:5173,http://localhost:3000,http://127.0.0.1:3000,http://localhost:4173,http://127.0.0.1:4173,http://localhost:4490,http://127.0.0.1:4490',
    ),

    // --- upload & URL-fetch limits ---
    maxUploadBytes: int('BRIDGE_MAX_UPLOAD_BYTES', 512 * 1024 * 1024, { min: 1024, max: 1024 * 1024 * 1024 }),
    maxConcurrentUploads: int('BRIDGE_MAX_CONCURRENT_UPLOADS', 4, { min: 1 }),
    uploadTimeoutMs: int('BRIDGE_UPLOAD_TIMEOUT_MS', 60_000, { min: 1000 }),
    urlIdleTimeoutMs: int('BRIDGE_URL_IDLE_TIMEOUT_MS', 60_000, { min: 1000 }),
    allowArgs: str('BRIDGE_ALLOW_ARGS', '0') === '1',
    denySha256File: str('BRIDGE_DENY_SHA256_FILE', ''),

    // --- sessions & warm standby pool ---
    maxSessions: int('BRIDGE_MAX_SESSIONS', 4, { min: 1 }),
    maxSessionsPerIp: int('BRIDGE_MAX_SESSIONS_PER_IP', 2, { min: 1 }),
    warmPoolSize: int('BRIDGE_WARM_POOL', 1, { min: 0, max: 8 }),
    sessionTtlSec: int('BRIDGE_SESSION_TTL_SEC', 300, { min: 30, max: 3600 }),
    disconnectGraceMs: int('BRIDGE_DISCONNECT_GRACE_MS', 15_000, { min: 0 }),
    firstConnectMs: int('BRIDGE_FIRST_CONNECT_MS', 45_000, { min: 1000 }),
    startTimeoutMs: int('BRIDGE_START_TIMEOUT_MS', 60_000, { min: 5000 }),
    reaperIntervalMs: int('BRIDGE_REAPER_INTERVAL_MS', 10_000, { min: 500 }),

    // --- Chromium Compat-Tab sessions ---
    compatEnabled: bool('BRIDGE_COMPAT_ENABLED', true),
    compatMaxSessions: int('BRIDGE_COMPAT_MAX_SESSIONS', 2, { min: 1, max: 16 }),
    compatTtlSec: int('BRIDGE_COMPAT_TTL_SEC', 300, { min: 30, max: 3600 }),
    chromeBin: str('CHROME_BIN', ''),

    // --- rate limits (per client IP; IPv6 is bucketed by /64) ---
    rateCreatePerMin: int('BRIDGE_RATE_CREATE_PER_MIN', 4, { min: 1 }),
    rateCreatePerHour: int('BRIDGE_RATE_CREATE_PER_HOUR', 12, { min: 1 }),
    rateBytesPerHour: int('BRIDGE_RATE_BYTES_PER_HOUR', 2 * 1024 * 1024 * 1024, { min: 1 }),
    rateRequestsPerMin: int('BRIDGE_RATE_REQUESTS_PER_MIN', 300, { min: 1 }),
    wsMaxPerIp: int('BRIDGE_WS_MAX_PER_IP', 4, { min: 1 }),
    wsMaxMsgsPerSec: int('BRIDGE_WS_MAX_MSGS_PER_SEC', 240, { min: 10 }),
    trustProxyHops: int('BRIDGE_TRUST_PROXY_HOPS', 0, { min: 0, max: 5 }),

    // --- container runtime ---
    dockerBin: str('BRIDGE_DOCKER_BIN', 'docker'),
    image: str('BRIDGE_SESSION_IMAGE', 'ammqr-bottle-session:latest'),
    containerPrefix: str('BRIDGE_CONTAINER_PREFIX', 'ammqr-bottle-'),
    prefixMode,
    tmpfsNoOwner: str('BRIDGE_TMPFS_NO_OWNER', '0') === '1',
    network: str('BRIDGE_CONTAINER_NETWORK', 'none'),
    dockerRuntime: str('BRIDGE_DOCKER_RUNTIME', ''),
    memoryMb: int('BRIDGE_CONTAINER_MEMORY_MB', 1536, { min: 256 }),
    tmpfsMb: int('BRIDGE_CONTAINER_TMPFS_MB', 1024, { min: 256 }),
    cpus: str('BRIDGE_CONTAINER_CPUS', '1.5'),
    pidsLimit: int('BRIDGE_CONTAINER_PIDS', 256, { min: 32 }),
    screen: { w: Number(m[1]), h: Number(m[2]) },
    fps: int('BRIDGE_FPS', 30, { min: 1, max: 60 }),
    jpegQuality: int('BRIDGE_JPEG_QUALITY', 6, { min: 2, max: 31 }),
    captureJpegQuality: int('BRIDGE_CAPTURE_JPEG_QUALITY', 84, { min: 55, max: 95 }),
    maxFrameBytes: int('BRIDGE_MAX_FRAME_BYTES', 4 * 1024 * 1024, { min: 65536 }),
    wsMaxBufferedBytes: int('BRIDGE_WS_MAX_BUFFERED', 1024 * 1024, { min: 65536 }),
  };
}
