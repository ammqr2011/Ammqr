#!/usr/bin/env python3
"""Live Bottles Program Scanner.

Watches inside the Wine Bottle prefix while installers execute:
  - drive_c/Program Files
  - drive_c/Program Files (x86)
  - drive_c/ProgramData/Microsoft/Windows/Start Menu
  - drive_c/users/*/AppData/Roaming/Microsoft/Windows/Start Menu
  - drive_c/users/*/Desktop & drive_c/users/*/AppData/Local/Programs

Whenever a new GUI Windows executable (.exe, PE Subsystem == WINDOWS_GUI) finishes installing
(ignoring baseline files, uninstallers, setup stubs, and helper binaries):
  1. Resolves its display name from Start Menu .lnk shortcuts or PE RT_VERSION FileDescription
  2. Extracts its authentic .rsrc icon as an RGBA PNG (base64)
  3. Emits a JSON event on stdout:
     {"type":"program_installed","t":"program_installed","name":"...","winPath":"C:\\...","linuxPath":"...","iconPngBase64":"..."}
"""
import base64
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageDraw

WINEPREFIX = os.environ.get("WINEPREFIX", "/opt/bottles/default-software")
DRIVE_C = os.path.join(WINEPREFIX, "drive_c")
BASELINE_FILE = "/session/baseline.lst"

IGNORE_EXE_RE = re.compile(
    r"^(?:"
    r"unins\d*|uninstall.*|.*uninst.*|"
    r"setup.*|install(?:er)?|"
    r"vc_redist.*|vcredist.*|dxsetup|dotnet.*|ndp\d+.*|"
    r"crashpad.*|crashreporter.*|crash_handler.*|"
    r"updater.*|update|elevate|"
    r"7zg"
    r")\.exe$",
    re.IGNORECASE,
)

IGNORE_LNK_RE = re.compile(
    r"(?:uninstall|remove|readme|help|manual|license|website|visit|changelog|release\s*notes)",
    re.IGNORECASE,
)

WIN_EXE_ASCII_RE = re.compile(rb"[Cc]:\\[^\x00-\x1f\"<>|*?]{3,240}?\.exe", re.IGNORECASE)
WIN_EXE_UTF16_RE = re.compile(
    r"[Cc]:\\[^\x00-\x1f\"<>|*?]{3,240}?\.exe", re.IGNORECASE
)
WRESTOOL_NAME_RE = re.compile(r"--name=(?:'([^']+)'|\"([^\"]+)\"|(\S+))")


def load_baseline():
    s = set()
    if os.path.isfile(BASELINE_FILE):
        try:
            with open(BASELINE_FILE, "rb") as f:
                for item in f.read().split(b"\0"):
                    if item:
                        rel = item.decode("utf-8", "replace").replace("\\", "/").lstrip("./")
                        s.add(rel.lower())
        except Exception:
            pass
    return s


def is_gui_pe(path):
    """Returns True iff path is a valid PE32 or PE32+ executable (not DLL) with WINDOWS_GUI subsystem (2)."""
    try:
        with open(path, "rb") as f:
            head = f.read(4096)
        if len(head) < 0x80 or head[:2] != b"MZ":
            return False
        pe_off = struct.unpack_from("<I", head, 0x3C)[0]
        if pe_off < 0x40 or pe_off > 0x100000:
            return False
        if pe_off + 24 + 96 > len(head):
            with open(path, "rb") as f:
                f.seek(pe_off)
                pe_buf = f.read(24 + 128)
        else:
            pe_buf = head[pe_off : pe_off + 24 + 128]
        if len(pe_buf) < 24 + 70 or pe_buf[:4] != b"PE\x00\x00":
            return False
        machine, _n_sec, _ts, _sym, _nsym, opt_size, chars = struct.unpack_from("<HHIIIHH", pe_buf, 4)
        if machine not in (0x014C, 0x8664):
            return False
        if (chars & 0x0002) == 0 or (chars & 0x2000) != 0:
            return False
        if opt_size < 70:
            return False
        opt_magic = struct.unpack_from("<H", pe_buf, 24)[0]
        if opt_magic not in (0x10B, 0x20B):
            return False
        subsystem = struct.unpack_from("<H", pe_buf, 24 + 68)[0]
        return subsystem == 2
    except Exception:
        return False


def parse_lnk_target(lnk_path):
    """Extracts target C:\\...\\.exe relative path (under drive_c) from a Windows .lnk shortcut."""
    try:
        with open(lnk_path, "rb") as f:
            data = f.read(65536)
        if len(data) < 76 or data[:4] != b"\x4c\x00\x00\x00":
            return None
        candidates = []
        for m in WIN_EXE_ASCII_RE.finditer(data):
            candidates.append(m.group(0).decode("latin1", "ignore"))
        try:
            u16 = data.decode("utf-16le", "ignore")
            for m in WIN_EXE_UTF16_RE.finditer(u16):
                candidates.append(m.group(0))
        except Exception:
            pass
        for win_p in candidates:
            rel = win_p[3:].replace("\\", "/").strip("/")
            resolved = resolve_case_insensitive(DRIVE_C, rel)
            if resolved and os.path.isfile(resolved):
                actual_rel = os.path.relpath(resolved, DRIVE_C).replace("\\", "/")
                return actual_rel
    except Exception:
        pass
    return None


def resolve_case_insensitive(root, rel_posix):
    cur = root
    for part in [p for p in rel_posix.split("/") if p and p != "."]:
        if part == "..":
            return None
        exact = os.path.join(cur, part)
        if os.path.exists(exact):
            cur = exact
            continue
        try:
            entries = os.listdir(cur)
        except OSError:
            return None
        low = part.lower()
        match = next((e for e in entries if e.lower() == low), None)
        if match is None:
            return None
        cur = os.path.join(cur, match)
    return cur


def extract_version_string(exe_path, key_name):
    """Extracts UTF-16LE StringFileInfo value (e.g. FileDescription) from PE RT_VERSION resource."""
    try:
        r = subprocess.run(
            ["wrestool", "-x", "--raw", "-t", "16", exe_path],
            capture_output=True,
            timeout=4,
        )
        raw = r.stdout
        if not raw or len(raw) < 32:
            return None
        needle = (key_name + "\x00").encode("utf-16le")
        idx = raw.find(needle)
        if idx < 6:
            return None
        struct_start = idx - 6
        w_len, w_val_len, _w_type = struct.unpack_from("<HHH", raw, struct_start)
        k_end = idx + len(needle)
        # Align to 4-byte boundary relative to String struct start
        rel = k_end - struct_start
        val_off = struct_start + ((rel + 3) & ~3)
        while val_off + 2 <= len(raw) and val_off < struct_start + max(w_len, 256) and raw[val_off : val_off + 2] == b"\x00\x00":
            val_off += 2
        max_end = min(len(raw), val_off + max(w_val_len * 2, 256))
        chars = []
        pos = val_off
        while pos + 2 <= max_end:
            ch = struct.unpack_from("<H", raw, pos)[0]
            if ch == 0:
                break
            chars.append(chr(ch))
            pos += 2
        val = "".join(chars).strip()
        return val if val else None
    except Exception:
        return None


def resolve_program_name(exe_path, shortcut_title):
    if shortcut_title and not IGNORE_LNK_RE.search(shortcut_title):
        return shortcut_title.strip()
    for field in ("FileDescription", "ProductName"):
        desc = extract_version_string(exe_path, field)
        if desc and len(desc) >= 2 and not desc.lower().endswith(".exe"):
            return desc
    stem = os.path.splitext(os.path.basename(exe_path))[0]
    parent = os.path.basename(os.path.dirname(exe_path))
    if parent and parent.lower() not in ("program files", "program files (x86)", "bin") and stem.lower() in ("app", "main", "launcher"):
        return parent
    return stem


def fallback_icon_png_b64():
    img = Image.new("RGBA", (48, 48), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    draw.rounded_rectangle((2, 2, 45, 45), radius=10, fill=(14, 165, 233, 255), outline=(125, 211, 252, 255), width=2)
    draw.rectangle((12, 14, 36, 34), fill=(11, 20, 38, 240), outline=(248, 250, 252, 255), width=1)
    draw.line((12, 19, 36, 19), fill=(56, 189, 248, 255), width=2)
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return base64.b64encode(buf.getvalue()).decode("ascii")


def ico_bytes_to_rgba_png_b64(ico_bytes):
    if not ico_bytes:
        return None
    # Primary path: Pillow ICO decoder (supports both Vista+ PNG frames and classic DIB BMP frames)
    try:
        im = Image.open(io.BytesIO(ico_bytes))
        chosen = None
        if hasattr(im, "ico"):
            sizes = list(im.ico.sizes())
            if sizes:
                in_range = [s for s in sizes if s[0] <= 128 and s[1] <= 128]
                best = max(in_range or sizes, key=lambda s: s[0] * s[1])
                chosen = im.ico.getimage(best).convert("RGBA")
        if chosen is None:
            chosen = im.convert("RGBA")
        if chosen.width > 96 or chosen.height > 96:
            resample = getattr(Image, "Resampling", Image).LANCZOS
            chosen = chosen.resize((64, 64), resample)
        out = io.BytesIO()
        chosen.save(out, format="PNG")
        png = out.getvalue()
        if png.startswith(b"\x89PNG\r\n\x1a\n"):
            return base64.b64encode(png).decode("ascii")
    except Exception:
        pass

    # Secondary path: icotool -x extraction into temp dir
    tmpdir = tempfile.mkdtemp(prefix="ico-")
    try:
        ico_file = os.path.join(tmpdir, "app.ico")
        with open(ico_file, "wb") as f:
            f.write(ico_bytes)
        subprocess.run(["icotool", "-x", "-o", tmpdir, ico_file], capture_output=True, timeout=4)
        pngs = [os.path.join(tmpdir, p) for p in os.listdir(tmpdir) if p.lower().endswith(".png")]
        if pngs:
            best_png = max(pngs, key=lambda p: os.path.getsize(p))
            with Image.open(best_png) as pim:
                rgba = pim.convert("RGBA")
                if rgba.width > 96 or rgba.height > 96:
                    resample = getattr(Image, "Resampling", Image).LANCZOS
                    rgba = rgba.resize((64, 64), resample)
                out = io.BytesIO()
                rgba.save(out, format="PNG")
                return base64.b64encode(out.getvalue()).decode("ascii")
    except Exception:
        pass
    finally:
        shutil.rmtree(tmpdir, ignore_errors=True)
    return None


def extract_icon_png_b64(exe_path):
    """Extracts the primary RT_GROUP_ICON (type 14) from PE .rsrc and returns RGBA PNG base64."""
    try:
        ls = subprocess.run(["wrestool", "-l", "-t", "14", exe_path], capture_output=True, text=True, timeout=4)
        first_name = None
        for line in ls.stdout.splitlines():
            m = WRESTOOL_NAME_RE.search(line)
            if m:
                first_name = m.group(1) or m.group(2) or m.group(3)
                break
        cmd = ["wrestool", "-x", "-t", "14"]
        if first_name:
            cmd.extend(["-n", first_name])
        cmd.append(exe_path)
        ex = subprocess.run(cmd, capture_output=True, timeout=4)
        b64 = ico_bytes_to_rgba_png_b64(ex.stdout)
        if b64:
            return b64
        if first_name:
            ex2 = subprocess.run(["wrestool", "-x", "-t", "14", exe_path], capture_output=True, timeout=4)
            b64 = ico_bytes_to_rgba_png_b64(ex2.stdout)
            if b64:
                return b64
    except Exception:
        pass
    return fallback_icon_png_b64()


def collect_shortcut_titles(baseline):
    """Maps drive_c-relative lowercase exe path -> human display title from Start Menu / Desktop .lnk files."""
    roots = [
        os.path.join(DRIVE_C, "ProgramData", "Microsoft", "Windows", "Start Menu"),
        os.path.join(DRIVE_C, "users"),
    ]
    titles = {}
    for root in roots:
        if not os.path.isdir(root):
            continue
        for dirpath, dirnames, filenames in os.walk(root):
            # Under users/, only traverse Desktop and Start Menu trees
            if root.endswith("users"):
                rel_u = os.path.relpath(dirpath, root).replace("\\", "/")
                parts = rel_u.split("/")
                if len(parts) >= 2 and parts[1].lower() not in ("desktop", "appdata", "start menu"):
                    dirnames[:] = []
                    continue
            for fn in filenames:
                if not fn.lower().endswith(".lnk"):
                    continue
                full = os.path.join(dirpath, fn)
                rel = os.path.relpath(full, DRIVE_C).replace("\\", "/")
                if rel.lower() in baseline:
                    continue
                title = os.path.splitext(fn)[0].strip()
                if not title or IGNORE_LNK_RE.search(title):
                    continue
                target_rel = parse_lnk_target(full)
                if target_rel:
                    titles[target_rel.lower()] = title
    return titles


def iter_candidate_exes():
    roots = [
        os.path.join(DRIVE_C, "Program Files"),
        os.path.join(DRIVE_C, "Program Files (x86)"),
    ]
    users_dir = os.path.join(DRIVE_C, "users")
    if os.path.isdir(users_dir):
        try:
            for u in os.listdir(users_dir):
                for sub in (
                    os.path.join(users_dir, u, "AppData", "Local", "Programs"),
                    os.path.join(users_dir, u, "Desktop"),
                ):
                    if os.path.isdir(sub):
                        roots.append(sub)
        except OSError:
            pass

    for root in roots:
        if not os.path.isdir(root):
            continue
        for dirpath, _dirnames, filenames in os.walk(root):
            for fn in filenames:
                if fn.lower().endswith(".exe"):
                    yield os.path.join(dirpath, fn)


def main():
    baseline = load_baseline()
    emitted = set()
    ignored = set()
    pending = {}  # rel_low -> (size, mtime_ns)

    while True:
        try:
            lnk_titles = collect_shortcut_titles(baseline)
            seen_now = set()

            for full in iter_candidate_exes():
                try:
                    rel = os.path.relpath(full, DRIVE_C).replace("\\", "/")
                except ValueError:
                    continue
                rel_low = rel.lower()
                if rel_low in baseline or rel_low in emitted or rel_low in ignored:
                    continue
                fn = os.path.basename(full)
                if IGNORE_EXE_RE.match(fn):
                    ignored.add(rel_low)
                    continue
                try:
                    st = os.stat(full)
                except OSError:
                    continue
                if st.st_size < 2048:
                    continue
                seen_now.add(rel_low)
                sig = (st.st_size, st.st_mtime_ns)
                if pending.get(rel_low) != sig:
                    pending[rel_low] = sig
                    continue

                # File size & mtime have settled across consecutive scans
                pending.pop(rel_low, None)
                if not is_gui_pe(full):
                    ignored.add(rel_low)
                    continue

                name = resolve_program_name(full, lnk_titles.get(rel_low))
                icon_b64 = extract_icon_png_b64(full)
                win_path = "C:\\" + rel.replace("/", "\\")
                evt = {
                    "type": "program_installed",
                    "t": "program_installed",
                    "name": name,
                    "winPath": win_path,
                    "linuxPath": full,
                    "iconPngBase64": icon_b64,
                }
                sys.stdout.write(json.dumps(evt) + "\n")
                sys.stdout.flush()
                emitted.add(rel_low)

            for k in list(pending):
                if k not in seen_now:
                    pending.pop(k, None)
        except Exception as e:
            sys.stderr.write(f"scanner warning: {e}\n")
            sys.stderr.flush()

        time.sleep(0.45)


if __name__ == "__main__":
    main()
