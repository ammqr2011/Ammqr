#!/usr/bin/env bash
# One visible top-level X window title per line.
set -u
for w in $(xdotool search --onlyvisible --name '' 2>/dev/null); do
  n=$(xdotool getwindowname "$w" 2>/dev/null || true)
  [ -n "$n" ] && printf '%s\n' "$n"
done
exit 0
