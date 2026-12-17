#!/usr/bin/env bash
# Invoked by the broker via `docker exec -i <c> /opt/bridge/receive-and-run.sh <exe|msi|console> [args...]`.
# Reads the uploaded/streamed binary from STDIN into /session/upload (server-chosen filename; client name is
# never used for paths), then launches it inside the live Wine Bottle display (:99), detached.
set -eu

KIND="${1:-}"
shift || true
EXTRA=0
BASE_KIND="$KIND"
case "$KIND" in
  exe-extra) EXTRA=1; BASE_KIND=exe; DEST="/session/upload/extra-$$.exe" ;;
  console-extra) EXTRA=1; BASE_KIND=console; DEST="/session/upload/extra-$$.exe" ;;
  msi-extra) EXTRA=1; BASE_KIND=msi; DEST="/session/upload/extra-$$.msi" ;;
  exe|console) DEST=/session/upload/input.exe ;;
  msi) DEST=/session/upload/input.msi ;;
  *) echo "bad kind" >&2; exit 64 ;;
esac

[ -f /session/ready ] || { echo "session not ready" >&2; exit 75; }
if [ "$EXTRA" -eq 0 ]; then
  [ ! -e /session/launched ] || { echo "already launched" >&2; exit 73; }
fi

cleanup_part() {
  rm -f "$DEST.part" 2>/dev/null || true
}
trap cleanup_part INT TERM HUP

umask 077
head -c "${MAX_UPLOAD_BYTES:-536870912}" > "$DEST.part"
[ -s "$DEST.part" ] || { cleanup_part; echo "empty upload" >&2; exit 65; }
mv "$DEST.part" "$DEST"
trap - INT TERM HUP
chmod 0755 "$DEST"
touch /session/launched

# Clean execution hints for Electron installers & apps (e.g. VSCode*, Code.exe) under headless Wine64.
UPLOAD_NAME_LC="$(printf '%s' "${BOTTLE_UPLOAD_NAME:-}" | tr '[:upper:]' '[:lower:]')"
IS_VSCODE_OR_ELECTRON=0
IS_DIRECT_ELECTRON_APP=0
case "$UPLOAD_NAME_LC" in
  code.exe|"code - insiders.exe"|codium.exe|electron.exe)
    IS_VSCODE_OR_ELECTRON=1
    IS_DIRECT_ELECTRON_APP=1
    ;;
  vscode*|*vscode*|*electron*)
    IS_VSCODE_OR_ELECTRON=1
    ;;
esac

if [ "$IS_VSCODE_OR_ELECTRON" -eq 1 ]; then
  export ELECTRON_DISABLE_SANDBOX=1
  export LIBGL_ALWAYS_SOFTWARE=1
  export CHROMIUM_FLAGS="--no-sandbox --disable-gpu"
fi

EXTRA_FLAGS=()
if [ "$IS_DIRECT_ELECTRON_APP" -eq 1 ]; then
  EXTRA_FLAGS=(--no-sandbox --disable-gpu)
fi

cd /session/upload
if [ "$BASE_KIND" = "msi" ]; then
  setsid nohup wine msiexec /i "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
elif [ "$BASE_KIND" = "console" ]; then
  setsid nohup wineconsole "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
else
  setsid nohup wine "$DEST" "${EXTRA_FLAGS[@]}" "$@" >/tmp/wine.log 2>&1 </dev/null &
fi
echo launched
