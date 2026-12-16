#!/usr/bin/env bash
# Invoked by the broker via `docker exec -i <c> /opt/bridge/receive-and-run.sh <exe|msi|console> [args...]`.
# Reads the uploaded binary from STDIN into /session/upload (server-chosen filename; client name is
# never consulted), then launches it inside the live Wine Bottle display (:99), detached.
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

umask 077
head -c "${MAX_UPLOAD_BYTES:-134217728}" > "$DEST.part"
mv "$DEST.part" "$DEST"
chmod 0755 "$DEST"
touch /session/launched

cd /session/upload
if [ "$BASE_KIND" = "msi" ]; then
  setsid nohup wine msiexec /i "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
elif [ "$BASE_KIND" = "console" ]; then
  setsid nohup wineconsole "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
else
  setsid nohup wine "$DEST" "$@" >/tmp/wine.log 2>&1 </dev/null &
fi
echo launched
