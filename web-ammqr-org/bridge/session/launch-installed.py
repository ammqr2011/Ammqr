#!/usr/bin/env python3
"""Launches an installed Windows executable inside the active Wine Bottle session.

Usage: launch-installed.py "C:\\Program Files\\7-Zip\\7zFM.exe"

Security invariants:
  - Invoked via argv array (never through a shell).
  - Rejects traversal (`..`), non-C: paths, non-.exe targets, symlinks escaping drive_c, and non-PE files.
  - Resolves path components case-insensitively under $WINEPREFIX/drive_c.
  - Spawns `wine <resolved_linux_path>` detached on DISPLAY=:99 with cwd set to the executable's directory.
"""
import json
import os
import subprocess
import sys

WINEPREFIX = os.environ.get("WINEPREFIX", "/opt/bottles/default-software")
DRIVE_C = os.path.join(WINEPREFIX, "drive_c")


def fail(code, msg):
    sys.stderr.write(json.dumps({"ok": False, "code": code, "message": msg}) + "\n")
    sys.exit(1)


def resolve_under_drive_c(win_path):
    if not isinstance(win_path, str) or len(win_path) < 6 or len(win_path) > 260:
        fail("bad_path", "Invalid Windows path length.")
    if "\x00" in win_path or any(ord(c) < 32 for c in win_path):
        fail("bad_path", "Control characters not allowed.")
    norm = win_path.replace("/", "\\")
    if not (norm.startswith("C:\\") or norm.startswith("c:\\")):
        fail("bad_drive", "Only C:\\ paths inside the Bottle are allowed.")
    if not norm.lower().endswith(".exe"):
        fail("not_exe", "Target must be a .exe program.")

    parts = [p for p in norm[3:].split("\\") if p]
    if not parts or any(p in (".", "..") for p in parts):
        fail("traversal", "Invalid path segments.")

    real_drive_c = os.path.realpath(DRIVE_C)
    cur = real_drive_c
    for part in parts:
        exact = os.path.join(cur, part)
        if os.path.exists(exact):
            cur = exact
        else:
            try:
                entries = os.listdir(cur)
            except OSError:
                fail("not_found", f"Directory not found while resolving {win_path}")
            low = part.lower()
            match = next((e for e in entries if e.lower() == low), None)
            if match is None:
                fail("not_found", f"Executable not found: {win_path}")
            cur = os.path.join(cur, match)

    real_target = os.path.realpath(cur)
    if not (real_target.startswith(real_drive_c + os.sep) and os.path.isfile(real_target)):
        fail("outside_prefix", "Target escapes drive_c or is not a regular file.")

    try:
        with open(real_target, "rb") as f:
            magic = f.read(2)
        if magic != b"MZ":
            fail("not_pe", "Target file does not have MZ PE magic bytes.")
    except OSError:
        fail("unreadable", "Could not read executable.")

    return real_target


ELECTRON_EXE_NAMES = {
    "code.exe",
    "code - insiders.exe",
    "codium.exe",
    "vscodium.exe",
    "cursor.exe",
    "electron.exe",
}


def is_electron_app(linux_path, app_dir):
    base = os.path.basename(linux_path).lower()
    if base in ELECTRON_EXE_NAMES or base.startswith("vscode"):
        return True
    markers = (
        os.path.join(app_dir, "resources", "app.asar"),
        os.path.join(app_dir, "resources", "electron.asar"),
        os.path.join(app_dir, "chrome_100_percent.pak"),
        os.path.join(app_dir, "v8_context_snapshot.bin"),
        os.path.join(app_dir, "snapshot_blob.bin"),
    )
    return any(os.path.exists(p) for p in markers)


def main():
    if len(sys.argv) != 2:
        fail("usage", "Expected single winPath argument.")
    win_path = sys.argv[1]
    linux_path = resolve_under_drive_c(win_path)
    app_dir = os.path.dirname(linux_path)

    electron = is_electron_app(linux_path, app_dir)
    cmd = ["wine", linux_path]
    env = os.environ.copy()
    if electron:
        cmd.extend(["--no-sandbox", "--disable-gpu"])
        env["ELECTRON_DISABLE_SANDBOX"] = "1"
        env["LIBGL_ALWAYS_SOFTWARE"] = "1"

    log_f = open("/tmp/wine-launched.log", "ab")
    proc = subprocess.Popen(
        cmd,
        cwd=app_dir,
        env=env,
        stdin=subprocess.DEVNULL,
        stdout=log_f,
        stderr=subprocess.STDOUT,
        start_new_session=True,
    )
    sys.stdout.write(
        json.dumps({
            "ok": True,
            "pid": proc.pid,
            "winPath": win_path,
            "linuxPath": linux_path,
            "electron": electron,
        })
        + "\n"
    )
    sys.stdout.flush()


if __name__ == "__main__":
    main()
