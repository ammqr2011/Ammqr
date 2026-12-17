#!/usr/bin/env python3
"""Rootless active-window-cropped X11 capture agent for Ammqr OS Seamless Bottles.

Eliminates the black 1024x768 virtual monitor box and Openbox chrome:
  1. Inspects mapped viewable Win32 windows on DISPLAY=:99 (managed clients + active popups/menus).
  2. Computes the tight bounding box (bx, by, bw, bh) of visible Win32 windows + active window title.
  3. Atomically writes /tmp/win_crop.json so input-agent.py maps client-relative clicks 1:1.
  4. Grabs ONLY (bx, by, bw, bh) via X11 GetImage, skips identical frames via CRC32, encodes crisp
     4:4:4 JPEG via Pillow, and writes length-prefixed `AM` packets to stdout:
       Header (11 bytes): b"AM" | u8 kind (1=JPEG frame, 2=JSON meta) | u16 w | u16 h | u32 len
       Payload (len bytes): JPEG bytes (kind=1) or UTF-8 JSON window_geom (kind=2)
"""
import io
import json
import os
import struct
import subprocess
import sys
import threading
import time
import zlib

from PIL import Image
from Xlib import X, Xatom, display, error

try:
    import numpy as _np
    from turbojpeg import TurboJPEG, TJPF_BGRX, TJSAMP_420, TJSAMP_444
    _TURBO = TurboJPEG()
except Exception:
    _np = None
    _TURBO = None
    TJPF_BGRX = TJSAMP_420 = TJSAMP_444 = None

SCREEN_W, SCREEN_H = [
    int(v) for v in os.environ.get("SCREEN_GEOMETRY", "1280x800x24").split("x")[:2]
]
TARGET_FPS = max(5, min(60, int(os.environ.get("CAPTURE_FPS", "30"))))
ACTIVE_FPS = max(30, TARGET_FPS)
IDLE_FPS = min(12, TARGET_FPS)
JPEG_QUALITY = max(55, min(95, int(os.environ.get("CAPTURE_JPEG_QUALITY", "84"))))
MOTION_JPEG_QUALITY = max(65, JPEG_QUALITY - 8)
CROP_PATH = "/tmp/win_crop.json"
CLIP_ECHO_PATH = "/tmp/clip_echo.txt"
WINEPREFIX = os.environ.get("WINEPREFIX", "/opt/bottles/default-software")

d = display.Display()
root = d.screen().root

ATOM_CLIENT_LIST_STACKING = d.intern_atom("_NET_CLIENT_LIST_STACKING")
ATOM_CLIENT_LIST = d.intern_atom("_NET_CLIENT_LIST")
ATOM_ACTIVE_WINDOW = d.intern_atom("_NET_ACTIVE_WINDOW")
ATOM_NET_WM_NAME = d.intern_atom("_NET_WM_NAME")
ATOM_UTF8_STRING = d.intern_atom("UTF8_STRING")
ATOM_WM_WINDOW_TYPE = d.intern_atom("_NET_WM_WINDOW_TYPE")
ATOM_TYPE_DESKTOP = d.intern_atom("_NET_WM_WINDOW_TYPE_DESKTOP")
ATOM_TYPE_DOCK = d.intern_atom("_NET_WM_WINDOW_TYPE_DOCK")
ATOM_WM_STATE = d.intern_atom("_NET_WM_STATE")
ATOM_STATE_HIDDEN = d.intern_atom("_NET_WM_STATE_HIDDEN")
ATOM_WM_TRANSIENT_FOR = d.intern_atom("WM_TRANSIENT_FOR")

OUT = sys.stdout.buffer
OUT_LOCK = threading.Lock()
_centered_transients = set()


def write_packet(kind: int, w: int, h: int, payload: bytes) -> None:
    hdr = b"AM" + struct.pack(">BHHI", kind, w & 0xFFFF, h & 0xFFFF, len(payload))
    with OUT_LOCK:
        OUT.write(hdr)
        OUT.write(payload)
        OUT.flush()


def write_crop_file(info: dict) -> None:
    tmp = CROP_PATH + ".tmp"
    try:
        with open(tmp, "w", encoding="utf-8") as f:
            json.dump(info, f, separators=(",", ":"))
        os.replace(tmp, CROP_PATH)
    except OSError:
        pass


def get_window_title(win) -> str:
    try:
        prop = win.get_full_property(ATOM_NET_WM_NAME, ATOM_UTF8_STRING)
        if prop and prop.value:
            val = prop.value
            if isinstance(val, bytes):
                return val.decode("utf-8", "replace").strip()
            return str(val).strip()
    except Exception:
        pass
    try:
        name = win.get_wm_name()
        if isinstance(name, bytes):
            return name.decode("utf-8", "replace").strip()
        if isinstance(name, str):
            return name.strip()
    except Exception:
        pass
    return ""


def is_window_resizable(win) -> bool:
    try:
        hints = win.get_wm_normal_hints()
        if not hints:
            return True
        flags = getattr(hints, "flags", 0) or 0
        min_w = getattr(hints, "min_width", 0) or 0
        min_h = getattr(hints, "min_height", 0) or 0
        max_w = getattr(hints, "max_width", 0) or 0
        max_h = getattr(hints, "max_height", 0) or 0
        # PMinSize=16, PMaxSize=32: fixed-size dialog when min == max > 0
        if (flags & 16) and (flags & 32) and min_w > 0 and max_w > 0 and min_w == max_w and min_h == max_h:
            return False
    except Exception:
        pass
    return True


def is_hidden_or_desktop(win) -> bool:
    try:
        wt = win.get_full_property(ATOM_WM_WINDOW_TYPE, Xatom.ATOM)
        if wt and wt.value:
            for a in wt.value:
                if a in (ATOM_TYPE_DESKTOP, ATOM_TYPE_DOCK):
                    return True
        st = win.get_full_property(ATOM_WM_STATE, Xatom.ATOM)
        if st and st.value and ATOM_STATE_HIDDEN in st.value:
            return True
    except Exception:
        pass
    return False


def get_managed_windows():
    wids = []
    for atom in (ATOM_CLIENT_LIST_STACKING, ATOM_CLIENT_LIST):
        try:
            prop = root.get_full_property(atom, Xatom.WINDOW)
            if prop and prop.value:
                wids = [int(w) for w in prop.value if int(w) > 0]
                if wids:
                    break
        except Exception:
            pass
    active_wid = 0
    try:
        ap = root.get_full_property(ATOM_ACTIVE_WINDOW, Xatom.WINDOW)
        if ap and ap.value:
            active_wid = int(ap.value[0])
    except Exception:
        pass
    return wids, active_wid


def get_transient_for(win) -> int:
    try:
        prop = win.get_full_property(ATOM_WM_TRANSIENT_FOR, Xatom.WINDOW)
        if prop and prop.value:
            return int(prop.value[0])
    except Exception:
        pass
    return 0


def inspect_visible_windows():
    """Returns (bx, by, bw, bh, active_wid, top_wid, title, count, resizable, win_summary)."""
    managed_wids, active_wid = get_managed_windows()
    boxes = []
    managed_visible = []
    rect_by_wid = {}

    for wid in managed_wids:
        try:
            win = d.create_resource_object("window", wid)
            attr = win.get_attributes()
            if attr.map_state != X.IsViewable or attr.win_class != X.InputOutput:
                continue
            if is_hidden_or_desktop(win):
                continue
            geom = win.get_geometry()
            if geom.width < 32 or geom.height < 20:
                continue
            pos = root.translate_coords(win, 0, 0)
            trans_parent = get_transient_for(win)
            # Auto-center transient dialogs (Save As / Extract / Add to Archive) cleanly over parent!
            if trans_parent > 0 and wid not in _centered_transients and trans_parent in rect_by_wid:
                px1, py1, px2, py2 = rect_by_wid[trans_parent]
                nx = max(0, min(SCREEN_W - geom.width, px1 + ((px2 - px1) - geom.width) // 2))
                ny = max(0, min(SCREEN_H - geom.height, py1 + ((py2 - py1) - geom.height) // 2))
                try:
                    win.configure(x=nx, y=ny)
                    d.sync()
                    pos = root.translate_coords(win, 0, 0)
                except Exception:
                    pass
                _centered_transients.add(wid)
            x1 = max(0, min(SCREEN_W, pos.x))
            y1 = max(0, min(SCREEN_H, pos.y))
            x2 = max(0, min(SCREEN_W, pos.x + geom.width))
            y2 = max(0, min(SCREEN_H, pos.y + geom.height))
            if x2 - x1 < 32 or y2 - y1 < 20:
                continue
            rect_by_wid[wid] = (x1, y1, x2, y2)
            boxes.append((x1, y1, x2, y2))
            managed_visible.append((wid, win, x2 - x1, y2 - y1, trans_parent))
        except (error.BadWindow, error.BadMatch, error.BadDrawable):
            continue
        except Exception:
            continue

    if len(_centered_transients) > 64:
        alive = {w[0] for w in managed_visible}
        _centered_transients.intersection_update(alive)

    # Also include viewable override_redirect popups/dropdowns/context menus when a managed app is open
    try:
        children = root.query_tree().children
        managed_set = set(managed_wids)
        for ch in children:
            if ch.id in managed_set:
                continue
            try:
                attr = ch.get_attributes()
                if attr.map_state != X.IsViewable or attr.win_class != X.InputOutput:
                    continue
                if not attr.override_redirect:
                    continue
                geom = ch.get_geometry()
                if geom.width < 24 or geom.height < 18:
                    continue
                if geom.width >= SCREEN_W - 2 and geom.height >= SCREEN_H - 2:
                    continue
                x1 = max(0, min(SCREEN_W, geom.x))
                y1 = max(0, min(SCREEN_H, geom.y))
                x2 = max(0, min(SCREEN_W, geom.x + geom.width))
                y2 = max(0, min(SCREEN_H, geom.y + geom.height))
                if x2 - x1 >= 24 and y2 - y1 >= 18:
                    boxes.append((x1, y1, x2, y2))
            except (error.BadWindow, error.BadMatch, error.BadDrawable):
                continue
            except Exception:
                continue
    except Exception:
        pass

    if not boxes:
        return (0, 0, 0, 0, 0, 0, "", 0, False, [])

    bx1 = min(b[0] for b in boxes)
    by1 = min(b[1] for b in boxes)
    bx2 = max(b[2] for b in boxes)
    by2 = max(b[3] for b in boxes)
    bw = max(0, bx2 - bx1)
    bh = max(0, by2 - by1)

    chosen_wid = 0
    chosen_win = None
    for wid, win, _w, _h, _tp in managed_visible:
        if wid == active_wid:
            chosen_wid = wid
            chosen_win = win
            break
    if chosen_win is None and managed_visible:
        chosen_wid, chosen_win, _, _, _ = managed_visible[-1]

    # Prefer topmost transient dialog for `close_active` so closing a Save As / Extract dialog never kills parent app!
    top_wid = chosen_wid
    for wid, _win, _w, _h, tp in reversed(managed_visible):
        if tp > 0:
            top_wid = wid
            break

    win_summary = [
        {"wid": wid, "title": get_window_title(win)[:64], "transient": tp > 0}
        for wid, win, _w, _h, tp in managed_visible[:8]
    ]
    title = get_window_title(chosen_win) if chosen_win is not None else ""
    resizable = is_window_resizable(chosen_win) if chosen_win is not None else False
    return (bx1, by1, bw, bh, chosen_wid, top_wid, title, len(boxes), resizable, win_summary)


def start_background_watchers() -> None:
    # 1. X11 Clipboard watcher -> emits kind=3 JSON packet on change
    def clip_loop():
        last_clip = ""
        while True:
            time.sleep(0.45)
            try:
                res = subprocess.run(
                    ["xclip", "-o", "-selection", "clipboard"],
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                    timeout=1.5,
                )
                if res.returncode != 0:
                    continue
                txt = res.stdout.decode("utf-8", "replace")[:32768]
                if not txt or txt == last_clip:
                    continue
                # Suppress echo of clipboard text just injected from host
                try:
                    if os.path.exists(CLIP_ECHO_PATH):
                        with open(CLIP_ECHO_PATH, "r", encoding="utf-8") as ef:
                            if ef.read() == txt:
                                last_clip = txt
                                continue
                except OSError:
                    pass
                last_clip = txt
                evt = {"type": "clipboard", "t": "clipboard", "text": txt}
                write_packet(3, 0, 0, json.dumps(evt, separators=(",", ":")).encode("utf-8"))
            except Exception:
                pass

    # 2. Bidirectional user-folder watcher (Desktop, Documents, Downloads) -> emits kind=4 JSON packet
    def file_watch_loop():
        sync_dirs = [
            ("Downloads", "users/wineuser/Downloads"),
            ("Desktop", "users/wineuser/Desktop"),
            ("Documents", "users/wineuser/Documents"),
        ]
        seen = {}
        # Snapshot initial state cleanly
        for folder, rel_dir in sync_dirs:
            full_dir = os.path.join(WINEPREFIX, "drive_c", rel_dir)
            if not os.path.isdir(full_dir):
                continue
            for fn in os.listdir(full_dir):
                p = os.path.join(full_dir, fn)
                if os.path.isfile(p):
                    try:
                        st = os.stat(p)
                        seen[(folder, fn)] = (st.st_size, st.st_mtime_ns)
                    except OSError:
                        pass
        while True:
            time.sleep(0.85)
            for folder, rel_dir in sync_dirs:
                full_dir = os.path.join(WINEPREFIX, "drive_c", rel_dir)
                if not os.path.isdir(full_dir):
                    continue
                try:
                    names = os.listdir(full_dir)
                except OSError:
                    continue
                for fn in names:
                    low = fn.lower()
                    if fn.startswith(".") or low in ("desktop.ini", "thumbs.db") or low.endswith((".tmp", ".lnk", ".part")):
                        continue
                    p = os.path.join(full_dir, fn)
                    if not os.path.isfile(p):
                        continue
                    try:
                        st = os.stat(p)
                    except OSError:
                        continue
                    if st.st_size <= 0 or st.st_size > 16 * 1024 * 1024:
                        continue
                    sig = (st.st_size, st.st_mtime_ns)
                    if seen.get((folder, fn)) == sig:
                        continue
                    seen[(folder, fn)] = sig
                    # Skip echo of files just uploaded from Ammqr OS host
                    marker = f"/tmp/host_sync_{folder}_{fn}"
                    if os.path.exists(marker):
                        try:
                            os.remove(marker)
                        except OSError:
                            pass
                        continue
                    evt = {
                        "type": "file_changed",
                        "t": "file_changed",
                        "folder": folder,
                        "name": fn,
                        "relPath": f"{rel_dir}/{fn}",
                        "size": st.st_size,
                    }
                    write_packet(4, 0, 0, json.dumps(evt, separators=(",", ":")).encode("utf-8"))

    # 3. PulseAudio null-sink PCM streamer (24kHz mono s16le, silence-gated -> kind=5)
    def audio_loop():
        while True:
            time.sleep(1.5)
            try:
                proc = subprocess.Popen(
                    ["parec", "--format=s16le", "--rate=24000", "--channels=1", "-d", "ammqr_out.monitor", "--latency-msec=40"],
                    stdout=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                )
            except Exception:
                return
            chunk_bytes = 1920  # 40ms @ 24000 Hz * 2 bytes
            try:
                while proc.stdout:
                    raw = proc.stdout.read(chunk_bytes)
                    if not raw or len(raw) < 64:
                        break
                    # Fast peak silence gate (skip quiet frames so zero bandwidth is wasted!)
                    samples = struct.unpack(f"<{len(raw)//2}h", raw)
                    peak = max((abs(s) for s in samples[::4]), default=0)
                    if peak > 96:
                        write_packet(5, 24000, 1, raw)
            except Exception:
                pass
            finally:
                try:
                    proc.terminate()
                except Exception:
                    pass

    for fn in (clip_loop, file_watch_loop, audio_loop):
        t = threading.Thread(target=fn, daemon=True)
        t.start()


def grab_cropped_rgb(bx: int, by: int, bw: int, bh: int):
    raw = root.get_image(bx, by, bw, bh, X.ZPixmap, 0xFFFFFFFF).data
    if isinstance(raw, str):
        raw = raw.encode("latin1")
    return raw


def encode_jpeg_frame(raw: bytes, bw: int, bh: int, high_motion: bool) -> bytes:
    quality = MOTION_JPEG_QUALITY if high_motion else JPEG_QUALITY
    if _TURBO is not None and _np is not None:
        try:
            arr = _np.frombuffer(raw, dtype=_np.uint8).reshape((bh, bw, 4))
            samp = TJSAMP_420 if high_motion else TJSAMP_444
            return _TURBO.encode(arr, quality=quality, pixel_format=TJPF_BGRX, jpeg_subsample=samp)
        except Exception:
            pass
    img = Image.frombuffer("RGB", (bw, bh), raw, "raw", "BGRX", 0, 1)
    buf = io.BytesIO()
    img.save(buf, format="JPEG", quality=quality, subsampling=2 if high_motion else 0)
    return buf.getvalue()


def main() -> None:
    active_interval = 1.0 / float(ACTIVE_FPS)
    idle_interval = 1.0 / float(max(5, IDLE_FPS))
    last_meta = None
    last_crc = None
    last_sent_at = 0.0
    last_change_at = 0.0
    last_size = (0, 0)
    motion_streak = 0
    needs_crisp_refine = False

    start_background_watchers()

    # Emit initial zero-window geometry so host shows sleek native loading state (zero black box).
    init_meta = {"type": "window_geom", "t": "window_geom", "w": 0, "h": 0, "title": "", "count": 0, "resizable": False, "windows": []}
    write_crop_file({"x": 0, "y": 0, "w": 0, "h": 0, "wid": 0, "top_wid": 0, "resizable": False, "count": 0})
    write_packet(2, 0, 0, json.dumps(init_meta, separators=(",", ":")).encode("utf-8"))
    last_meta = (0, 0, 0, 0, 0, 0, "", 0, False, 0)

    while True:
        t0 = time.monotonic()
        pixel_changed = False
        try:
            bx, by, bw, bh, active_wid, top_wid, title, count, resizable, win_summary = inspect_visible_windows()
            geom_key = (bx, by, bw, bh, active_wid, top_wid, title, count, resizable, len(win_summary))

            if geom_key != last_meta:
                write_crop_file({
                    "x": bx,
                    "y": by,
                    "w": bw,
                    "h": bh,
                    "wid": active_wid,
                    "top_wid": top_wid,
                    "resizable": resizable,
                    "count": count,
                })
                meta_obj = {
                    "type": "window_geom",
                    "t": "window_geom",
                    "w": bw,
                    "h": bh,
                    "title": title[:140],
                    "count": count,
                    "resizable": resizable,
                    "windows": win_summary,
                }
                write_packet(2, bw, bh, json.dumps(meta_obj, separators=(",", ":")).encode("utf-8"))
                last_meta = geom_key
                # Force fresh frame immediately after geometry change
                last_crc = None
                pixel_changed = True

            if count > 0 and bw >= 24 and bh >= 18:
                raw = grab_cropped_rgb(bx, by, bw, bh)
                crc = zlib.crc32(raw)
                now = time.monotonic()
                changed = crc != last_crc or (bw, bh) != last_size
                if changed:
                    pixel_changed = True
                    if (now - last_change_at) < 0.25:
                        motion_streak = min(motion_streak + 1, 30)
                    else:
                        motion_streak = 1
                    last_change_at = now
                    high_motion = motion_streak >= 2
                    jpeg = encode_jpeg_frame(raw, bw, bh, high_motion=high_motion)
                    write_packet(1, bw, bh, jpeg)
                    last_crc = crc
                    last_size = (bw, bh)
                    last_sent_at = now
                    needs_crisp_refine = high_motion
                elif needs_crisp_refine and (now - last_change_at) >= 0.18:
                    # Motion settled -> emit one razor-sharp 4:4:4 still frame
                    motion_streak = 0
                    jpeg = encode_jpeg_frame(raw, bw, bh, high_motion=False)
                    write_packet(1, bw, bh, jpeg)
                    last_sent_at = now
                    needs_crisp_refine = False
                elif (now - last_sent_at) >= 2.0:
                    motion_streak = 0
                    jpeg = encode_jpeg_frame(raw, bw, bh, high_motion=False)
                    write_packet(1, bw, bh, jpeg)
                    last_sent_at = now
                    needs_crisp_refine = False
        except (BrokenPipeError, KeyboardInterrupt):
            break
        except (error.BadMatch, error.BadWindow, error.BadDrawable):
            pass
        except Exception as e:
            print(f"capture-agent error: {e}", file=sys.stderr, flush=True)
            time.sleep(0.08)

        now_end = time.monotonic()
        elapsed = now_end - t0
        # Adaptive 30 FPS when pixels change (stay hot for 0.6s after last change), relaxed idle poll when static
        target_interval = active_interval if (pixel_changed or (now_end - last_change_at) < 0.6) else idle_interval
        sleep_s = target_interval - elapsed
        if sleep_s > 0.002:
            time.sleep(sleep_s)


if __name__ == "__main__":
    main()
