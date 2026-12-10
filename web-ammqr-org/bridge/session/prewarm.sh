#!/usr/bin/env bash
# Build-time pre-warmer: initializes the 64-bit + 32-bit WoW64 Bottle prefix, installs crisp
# TrueType fonts (Liberation/DejaVu + optional corefonts), applies modern Win32 visual metrics,
# and records step-by-step verification in /opt/prefix-template-report.txt.
set -u

PREFIX="$1"
VERBS="${2:-corefonts}"
STRICT="${3:-0}"
REPORT=/opt/prefix-template-report.txt

export WINEPREFIX="$PREFIX"
export WINEDEBUG=-all
export WINEDLLOVERRIDES="winemenubuilder.exe=d;mscoree=d;mshtml=d"
export DISPLAY=:98

mkdir -p "$PREFIX" 2>/dev/null || { echo "cannot create $PREFIX"; exit 1; }
: > "$REPORT" 2>/dev/null || { echo "cannot write $REPORT"; exit 1; }

Xvfb :98 -screen 0 1024x768x24 -nolisten tcp >/dev/null 2>&1 &
XPID=$!
trap 'wineserver -k 2>/dev/null || true; kill $XPID 2>/dev/null || true' EXIT
for _ in $(seq 1 60); do
  xdpyinfo -display :98 >/dev/null 2>&1 && break
  sleep 0.2
done

FAILED=0
if wineboot --init >/tmp/wineboot.log 2>&1; then
  echo "OK wineboot --init" >> "$REPORT"
else
  echo "FAIL wineboot --init" >> "$REPORT"
  tail -n 10 /tmp/wineboot.log >> "$REPORT" 2>/dev/null || true
  FAILED=1
fi
wineserver -w 2>/dev/null || true

# Verify WoW64 (both 64-bit system32 and 32-bit syswow64 populated)
if [ -d "$PREFIX/drive_c/windows/system32" ] && [ -d "$PREFIX/drive_c/windows/syswow64" ]; then
  echo "OK wow64 (wine64 system32 + wine32 syswow64)" >> "$REPORT"
else
  echo "FAIL wow64 missing system32 or syswow64" >> "$REPORT"
  FAILED=1
fi

# Install sharp Liberation & DejaVu TrueType fonts directly into C:\windows\Fonts
FONTS_DST="$PREFIX/drive_c/windows/Fonts"
mkdir -p "$FONTS_DST"
FONT_COUNT=0
for src_dir in /usr/share/fonts/truetype/liberation2 /usr/share/fonts/truetype/liberation /usr/share/fonts/truetype/dejavu; do
  if [ -d "$src_dir" ]; then
    for f in "$src_dir"/*.ttf; do
      [ -f "$f" ] || continue
      cp -f "$f" "$FONTS_DST/" && FONT_COUNT=$((FONT_COUNT + 1))
    done
  fi
done
echo "OK truetype-fonts (${FONT_COUNT} Liberation/DejaVu .ttf files installed)" >> "$REPORT"

# Optional winetricks verbs (e.g. corefonts), guarded with a per-verb timeout so mirror stalls cannot hang builds.
for v in $VERBS; do
  if timeout 150 winetricks -q "$v" >/tmp/winetricks-"$v".log 2>&1; then
    echo "OK winetricks $v" >> "$REPORT"
  else
    echo "WARN winetricks $v skipped/fallback (Liberation2 metric-equivalent active)" >> "$REPORT"
    tail -n 5 /tmp/winetricks-"$v".log >> "$REPORT" 2>/dev/null || true
    if [ "$STRICT" = "1" ]; then
      FAILED=1
    fi
  fi
  wineserver -w 2>/dev/null || true
done

# Apply modern Win10 reporting, font substitutes, ClearType smoothing, and clean Win32 colors/metrics.
if wine regedit /S "$(dirname "$0")/theme.reg" >/tmp/regedit.log 2>&1; then
  echo "OK theme.reg" >> "$REPORT"
else
  echo "FAIL theme.reg" >> "$REPORT"
  FAILED=1
fi
wineserver -w 2>/dev/null || true
wineserver -k 2>/dev/null || true

# Clean transient build caches so each disposable container starts clean and compact.
rm -rf "$PREFIX"/dosdevices/*.log "$HOME/.cache/winetricks" /tmp/winetricks-*.log /tmp/wineboot.log /tmp/regedit.log 2>/dev/null || true

if [ "$FAILED" = "1" ] && [ "$STRICT" = "1" ]; then
  echo "STRICT_PREWARM=1 and a required step failed:"
  cat "$REPORT"
  exit 1
fi
exit 0
