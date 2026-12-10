#!/usr/bin/env bash
# Prints NUL-separated triples: relpath \0 size \0 mtime-epoch \0
# Only regular files under drive_c (symlinks are neither followed nor listed).
# Filtering, caps and the "new since baseline" diff (/session/baseline.lst) are done by the broker.
set -eu
cd "$WINEPREFIX/drive_c"
find . -xdev -type f -printf '%P\0%s\0%T@\0' 2>/dev/null | head -z -n 90000
