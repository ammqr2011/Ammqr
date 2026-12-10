# Ammqr OS Live Wine64/WoW64 Bottle Execution Bridge (`ammqr.org/try`)

Real Windows `.exe` (`PE32` 32-bit / `PE32+` 64-bit) and `.msi` (`OLE2` Windows Installer CLSID) execution backend for `ammqr.org/try`.

Instead of faking Win32 execution in browser WASM, the Bottle Bridge validates uploaded binaries strictly by **magic bytes & PE/OLE2 structure**, boots a disposable, air-gapped Docker container (`--network none --cap-drop ALL --security-opt no-new-privileges`) running **Xvfb + Openbox + Wine 9.0 (`wine64` + `wine32` WoW64)** with a pre-warmed Windows 10 Bottle prefix, streams live window pixels over WebSocket, forwards low-latency XTEST mouse & keyboard input, and scans `C:\Program Files`, `C:\Program Files (x86)`, and `Start Menu` in real time to emit newly installed GUI shortcuts with authentic `.rsrc` RGBA PNG icons.

---

## Architecture & Security Controls

1. **Content-Only Magic-Byte Validation (`broker/src/validate.mjs`)**
   - Client filenames and `Content-Type` headers are **never** trusted or used for filesystem paths.
   - **PE Executables (`MZ` + `PE\0\0`)**: verifies `e_lfanew`, machine architecture (`0x8664` x64 / `0x014c` x86), optional header magic (`0x20b` PE32+ / `0x10b` PE32), section table bounds, rejects DLLs (`IMAGE_FILE_DLL`), and requires `IMAGE_SUBSYSTEM_WINDOWS_GUI` (`2`) or `IMAGE_SUBSYSTEM_WINDOWS_CUI` (`3`).
   - **MSI Packages (`D0 CF 11 E0 A1 B1 1A E1`)**: parses the OLE2 Compound File Binary root directory entry and verifies the exact Windows Installer CLSID `{000C1084-0000-0000-C000-000000000046}` (rejecting `.doc`/`.xls`, `.msp` patches, and `.mst` transforms).
   - Optional SHA-256 deny-list (`BRIDGE_DENY_SHA256_FILE`, hot-reloaded on `SIGHUP`) and hard upload byte cap (`BRIDGE_MAX_UPLOAD_BYTES`, default `64 MiB`).

2. **Disposable Container Isolation (`broker/src/docker.mjs`)**
   - Every browser upload runs in its own single-use container (`ammqr-bottle-<24-hex>`):
     - `--network none` (zero internet or LAN egress/ingress; broker communicates solely via `docker exec` stdio pipes using argv arrays — never a shell)
     - `--cap-drop ALL` and `--security-opt no-new-privileges`
     - Unprivileged UID/GID `10001:10001` (`wineuser`)
     - Hard cgroup quotas: `--memory 1536m --memory-swap 1536m`, `--cpus 1.5`, `--pids-limit 256`, `--ulimit core=0`, `--ulimit nofile=2048:2048`
     - `BRIDGE_PREFIX_MODE=layer` (default ~0ms OverlayFS CoW clone of `/opt/bottles/default-software`) or `BRIDGE_PREFIX_MODE=tmpfs` (`--read-only` rootfs with RAM-capped tmpfs Bottle)
   - Multi-layered cleanup: immediate `docker rm -f` on WebSocket disconnect grace (`15s`), hard session TTL (`300s`), in-container `entrypoint.sh` TTL backstop, and periodic orphan reaper scanning label `ammqr.bridge=1`.

3. **Abuse & Rate Protections (`broker/src/ratelimit.mjs`, `broker/src/server.mjs`)**
   - Per-IP (IPv4 exact, IPv6 `/64` prefix) sliding-window limiters on session creation/min, session creation/hour, total uploaded bytes/hour, HTTP requests/min, concurrent active sessions/IP, concurrent WebSockets/IP, and WebSocket input messages/sec (`240 msg/s`).
   - Strict `Origin` allow-list on both HTTP CORS and WebSocket `Upgrade`.
   - Spoof-proof `X-Forwarded-For` parsing controlled by `BRIDGE_TRUST_PROXY_HOPS`.

4. **Live `Bottles Program Scanner` (`session/scanner.py` & `session/launch-installed.py`)**
   - Continuously watches `drive_c/Program Files`, `drive_c/Program Files (x86)`, `Start Menu`, and `Desktop` against the pre-launch `/session/baseline.lst` snapshot.
   - Detects newly installed GUI `.exe` binaries (`Subsystem == 2`, ignoring `Uninstall.exe`, setup stubs, and helpers), resolves human titles from Start Menu `.lnk` shortcuts or PE `RT_VERSION` `FileDescription`, extracts the primary `RT_GROUP_ICON` from `.rsrc` as an RGBA PNG, and emits:
     ```json
     {
       "type": "program_installed",
       "name": "7-Zip File Manager",
       "winPath": "C:\\Program Files\\7-Zip\\7zFM.exe",
       "linuxPath": "/opt/bottles/default-software/drive_c/Program Files/7-Zip/7zFM.exe",
       "iconPngBase64": "iVBORw0KGgo..."
     }
     ```
   - Sending `{ "type": "launch_installed", "winPath": "C:\\Program Files\\7-Zip\\7zFM.exe" }` on the active WebSocket launches the newly installed application inside the same live Bottle.

---

## Running Locally with Docker Compose

From `web-ammqr-org/bridge`:

```bash
# 1. Build the pre-warmed Wine64 + Wine32 (WoW64) Bottle image and Broker image
docker compose build

# 2. Start the local Bottle Broker on 127.0.0.1:4490
docker compose up -d bottle-broker

# 3. Verify health
curl http://127.0.0.1:4490/healthz
```

Or run the broker directly on Node.js 20+ during local development:

```bash
docker build -t ammqr-bottle-session:latest .
cd broker
npm test
BRIDGE_PORT=4490 npm start
```

---

## Wiring into Express (`web-ammqr-org/server/index.mjs`) & React (`TryLive.tsx`)

### Express + HTTP Upgrade Proxy (`bridge/express-proxy.mjs`)

```js
import { registerBottleProxy } from '../bridge/express-proxy.mjs';

// Registers `/api/v1/bottle/*` streaming HTTP proxy and `/ws/bottle` WebSocket upgrade tunnel:
registerBottleProxy(app, server, {
  brokerHost: process.env.BOTTLE_BROKER_HOST || '127.0.0.1',
  brokerPort: Number(process.env.BOTTLE_BROKER_PORT || 4490),
});
```

### React Prism Window (`src/components/LiveBottleWindow.tsx`)

```tsx
import LiveBottleWindow, { InstalledBottleProgram } from '../components/LiveBottleWindow';

<LiveBottleWindow
  initialFile={uploadedExeFile}
  apiBaseUrl="/api/v1/bottle"
  wsBaseUrl="/ws/bottle"
  onProgramInstalled={(prog: InstalledBottleProgram) => {
    // Add shortcut with `data:image/png;base64,${prog.iconPngBase64}` to Desktop / Applications
  }}
  onClose={() => setUploadedExeFile(null)}
/>
```

---

## Production Nginx Reverse-Proxy Snippet (`ammqr.org`)

Keep `bottle-broker` bound strictly to `127.0.0.1:4490` via `docker-compose.yml` (`BRIDGE_TRUST_PROXY_HOPS=1`) and add the following locations inside the `ammqr.org` `server { ... }` block:

```nginx
# REST & binary .exe/.msi uploads -> Bottle Broker
location /api/v1/bottle/ {
    client_max_body_size 65m;
    proxy_request_buffering off;
    proxy_buffering off;
    proxy_read_timeout 90s;
    proxy_send_timeout 90s;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_pass http://127.0.0.1:4490;
}

# Live 60 FPS Bottle stream & XTEST input WebSocket
location /ws/bottle {
    proxy_http_version 1.1;
    proxy_buffering off;
    proxy_cache off;
    proxy_read_timeout 360s;
    proxy_send_timeout 360s;
    proxy_set_header Upgrade $http_upgrade;
    proxy_set_header Connection "upgrade";
    proxy_set_header Host $host;
    proxy_set_header Origin $http_origin;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_pass http://127.0.0.1:4490;
}
```
