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
import sys
import time
import zlib

from PIL import Image
from Xlib import X, Xatom, display, error

SCREEN_W, SCREEN_H = [
    int(v) for v in os.environ.get("SCREEN_GEOMETRY", "1024x768x24").split("x")[:2]
]
TARGET_FPS = max(5, min(60, int(os.environ.get("CAPTURE_FPS", "25"))))
JPEG_QUALITY = max(55, min(95, int(os.environ.get("CAPTURE_JPEG_QUALITY", "84"))))
CROP_PATH = "/tmp/win_crop.json"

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

OUT = sys.stdout.buffer


def write_packet(kind: int, w: int, h: int, payload: bytes) -> None:
    hdr = b"AM" + struct.pack(">BHHI", kind, w & 0xFFFF, h & 0xFFFF, len(payload))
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


def inspect_visible_windows():
    """Returns (bx, by, bw, bh, active_wid, title, count, resizable)."""
    managed_wids, active_wid = get_managed_windows()
    boxes = []
    managed_visible = []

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
            x1 = max(0, min(SCREEN_W, pos.x))
            y1 = max(0, min(SCREEN_H, pos.y))
            x2 = max(0, min(SCREEN_W, pos.x + geom.width))
            y2 = max(0, min(SCREEN_H, pos.y + geom.height))
            if x2 - x1 < 32 or y2 - y1 < 20:
                continue
            boxes.append((x1, y1, x2, y2))
            managed_visible.append((wid, win, x2 - x1, y2 - y1))
        except (error.BadWindow, error.BadMatch, error.BadDrawable):
            continue
        except Exception:
            continue

    # Also include viewable override_redirect popups/dropdowns/context menus when a managed app is open
    # (or standalone Wine splash/override windows if no managed window matched yet).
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
                # Skip tiny tray/helper windows and full-screen Openbox background guards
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
        return (0, 0, 0, 0, 0, "", 0, False)

    bx1 = min(b[0] for b in boxes)
    by1 = min(b[1] for b in boxes)
    bx2 = max(b[2] for b in boxes)
    by2 = max(b[3] for b in boxes)
    bw = max(0, bx2 - bx1)
    bh = max(0, by2 - by1)

    chosen_wid = 0
    chosen_win = None
    for wid, win, _w, _h in managed_visible:
        if wid == active_wid:
            chosen_wid = wid
            chosen_win = win
            break
    if chosen_win is None and managed_visible:
        chosen_wid, chosen_win, _, _ = managed_visible[-1]

    title = get_window_title(chosen_win) if chosen_win is not None else ""
    resizable = is_window_resizable(chosen_win) if chosen_win is not None else False
    return (bx1, by1, bw, bh, chosen_wid, title, len(boxes), resizable)


def grab_cropped_rgb(bx: int, by: int, bw: int, bh: int):
    raw = root.get_image(bx, by, bw, bh, X.ZPixmap, 0xFFFFFFFF).data
    if isinstance(raw, str):
        raw = raw.encode("latin1")
    return raw


def main() -> None:
    frame_interval = 1.0 / float(TARGET_FPS)
    last_meta = None
    last_crc = None
    last_sent_at = 0.0
    last_size = (0, 0)

    # Emit initial zero-window geometry so host shows sleek native loading state (zero black box).
    init_meta = {"type": "window_geom", "t": "window_geom", "w": 0, "h": 0, "title": "", "count": 0, "resizable": False}
    write_crop_file({"x": 0, "y": 0, "w": 0, "h": 0, "wid": 0, "resizable": False, "count": 0})
    write_packet(2, 0, 0, json.dumps(init_meta, separators=(",", ":")).encode("utf-8"))
    last_meta = (0, 0, 0, 0, 0, "", 0, False)

    while True:
        t0 = time.monotonic()
        try:
            geom_tuple = inspect_visible_windows()
            bx, by, bw, bh, active_wid, title, count, resizable = geom_tuple

            if geom_tuple != last_meta:
                write_crop_file({
                    "x": bx,
                    "y": by,
                    "w": bw,
                    "h": bh,
                    "wid": active_wid,
                    "resizable": resizable,
                    "count": count,
                })
                meta = {
                    "type": "window_geom",
                    "t": "window_geom",
                    "w": bw,
                    "h": bh,
                    "title": title[:140],
                    "count": count,
                    "resizable": resizable,
                }
                write_packet(2, bw, bh, json.dumps(meta, separators=(",", ":")).encode("utf-8"))
                last_meta = geom_tuple
                # Force fresh frame immediately after geometry change
                last_crc = None

            if count > 0 and bw >= 24 and bh >= 18:
                raw = grab_cropped_rgb(bx, by, bw, bh)
                crc = zlib.crc32(raw)
                now = time.monotonic()
                if crc != last_crc or (bw, bh) != last_size or (now - last_sent_at) >= 2.0:
                    img = Image.frombuffer("RGB", (bw, bh), raw, "raw", "BGRX", 0, 1)
                    buf = io.BytesIO()
                    img.save(buf, format="JPEG", quality=JPEG_QUALITY, subsampling=0)
                    jpeg = buf.getvalue()
                    write_packet(1, bw, bh, jpeg)
                    last_crc = crc
                    last_size = (bw, bh)
                    last_sent_at = now
        except (BrokenPipeError, KeyboardInterrupt):
            break
        except (error.BadMatch, error.BadWindow, error.BadDrawable):
            pass
        except Exception as e:
            print(f"capture-agent error: {e}", file=sys.stderr, flush=True)
            time.sleep(0.08)

        elapsed = time.monotonic() - t0
        sleep_s = frame_interval - elapsed
        if sleep_s > 0.002:
            time.sleep(sleep_s)


if __name__ == "__main__":
    main()
