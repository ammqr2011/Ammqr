#!/usr/bin/env bash
# PID-1 child (under tini). Runs inside the disposable Bottle session container.
#   1. Starts headless Xvfb (:99) + sets Ammqr Obsidian backdrop + starts Openbox WM
#   2. Prepares per-session Bottle prefix (layer CoW ~0ms, or tmpfs copy if PREFIX_MODE=tmpfs)
#   3. Snapshots drive_c baseline (/session/baseline.lst) and starts persistent wineserver
#   4. Marks /session/ready and enforces hard SESSION_TTL backstop
set -eu

GEOM="${SCREEN_GEOMETRY:-1280x800x24}"
TTL="${SESSION_TTL:-600}"
MODE="${PREFIX_MODE:-layer}"
TEMPLATE="${PREFIX_TEMPLATE:-/opt/bottles/default-software}"

mkdir -p "$XDG_RUNTIME_DIR" /session/upload
mkdir -p -m 1777 /tmp/.X11-unix 2>/dev/null || true
chmod 700 "$XDG_RUNTIME_DIR" 2>/dev/null || true

# Start lightweight private PulseAudio null-sink for Wine audio streaming (zero host audio hardware needed).
if command -v pulseaudio >/dev/null 2>&1; then
  pulseaudio --daemonize=no --exit-idle-time=-1 --disallow-exit --disallow-module-loading=0 \
    --use-pid-file=yes --load="module-null-sink sink_name=ammqr_out sink_properties=device.description=AmmqrOut" \
    --load="module-native-protocol-unix" >/tmp/pulse.log 2>&1 &
  export PULSE_SINK=ammqr_out
fi

# Private unix-domain X11 display (-nolisten tcp).
Xvfb "$DISPLAY" -screen 0 "$GEOM" -nolisten tcp -ac +extension XTEST +extension RANDR >/tmp/xvfb.log 2>&1 &
for _ in $(seq 1 100); do
  xdpyinfo -display "$DISPLAY" >/dev/null 2>&1 && break
  sleep 0.1
done
xdpyinfo -display "$DISPLAY" >/dev/null 2>&1 || {
  echo "Xvfb failed to start"
  cat /tmp/xvfb.log 2>/dev/null || true
  exit 1
}

xsetroot -display "$DISPLAY" -solid "#0b1426" >/dev/null 2>&1 || true

if [ -f /opt/bridge/openbox-rc.xml ]; then
  openbox --config-file /opt/bridge/openbox-rc.xml >/tmp/openbox.log 2>&1 &
else
  openbox >/tmp/openbox.log 2>&1 &
fi

# In tmpfs mode (--read-only rootfs), copy pre-warmed template into writable WINEPREFIX.
if [ "$MODE" = "tmpfs" ] && [ "$WINEPREFIX" != "$TEMPLATE" ]; then
  rm -rf "$WINEPREFIX" 2>/dev/null || true
  mkdir -p "$(dirname "$WINEPREFIX")"
  cp -a "$TEMPLATE" "$WINEPREFIX"
fi

# Ensure standard user sync folders exist inside Bottle drive_c
mkdir -p "$WINEPREFIX/drive_c/users/wineuser/Desktop" \
         "$WINEPREFIX/drive_c/users/wineuser/Documents" \
         "$WINEPREFIX/drive_c/users/wineuser/Downloads" 2>/dev/null || true

# Record baseline listing of drive_c (relative paths, NUL separated) before user binaries run.
( cd "$WINEPREFIX/drive_c" && find . -xdev -type f -printf '%P\0' ) > /session/baseline.lst 2>/dev/null || : > /session/baseline.lst

# Keep wineserver warm for instant process launches across installer -> installed GUI app transitions.
wineserver -p >/dev/null 2>&1 || true

touch /session/ready

sleep "$TTL" &
wait $!
echo "session TTL (${TTL}s) reached; exiting"
wineserver -k 2>/dev/null || true
exit 0
