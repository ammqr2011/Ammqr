#!/usr/bin/env bash
# Invoked by the broker via `docker exec -i <c> /opt/bridge/receive-and-run.sh <exe|msi|console> [args...]`.
# Reads the uploaded binary from STDIN into /session/upload (server-chosen filename; client name is
# never consulted), then launches it inside the live Wine Bottle display (:99), detached.
set -eu

KIND="${1:-}"
shift || true
case "$KIND" in
  exe|console) DEST=/session/upload/input.exe ;;
  msi) DEST=/session/upload/input.msi ;;
  *) echo "bad kind" >&2; exit 64 ;;
esac

[ -f /session/ready ] || { echo "session not ready" >&2; exit 75; }
[ ! -e /session/launched ] || { echo "already launched" >&2; exit 73; }

umask 077
head -c "${MAX_UPLOAD_BYTES:-134217728}" > "$DEST.part"
mv "$DEST.part" "$DEST"
chmod 0755 "$DEST"
touch /session/launched

cd /session/upload
if [ "$KIND" = "msi" ]; then
  setsid nohup wine msiexec /i "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
elif [ "$KIND" = "console" ]; then
  setsid nohup wineconsole "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
else
  setsid nohup wine "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
fi
echo launched
