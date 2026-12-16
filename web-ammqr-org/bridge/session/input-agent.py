#!/usr/bin/env python3
"""Input agent: reads newline-delimited JSON from stdin and injects X11 events via XTEST.

Supports rootless seamless window cropping:
  - Reads /tmp/win_crop.json (written atomically by capture-agent.py) so client-relative
    coordinates (x, y) map 1:1 onto the active Wine window's exact screen coordinates.
  - Supports {"t":"resize","w":int,"h":int} to resize resizable Wine windows smoothly.
  - Supports {"t":"close_active"} to send clean ICCCM WM_DELETE_WINDOW to the active window.

Defense-in-depth: re-validates every message inside the container and never invokes shells/commands.
"""
import json
import os
import subprocess
import sys
import time

from Xlib import X, XK, display, protocol
from Xlib.ext import xtest

W, H = [int(v) for v in os.environ.get("SCREEN_GEOMETRY", "1280x800x24").split("x")[:2]]
CROP_PATH = "/tmp/win_crop.json"
CLIP_ECHO_PATH = "/tmp/clip_echo.txt"

d = display.Display()
root = d.screen().root
ATOM_WM_PROTOCOLS = d.intern_atom("WM_PROTOCOLS")
ATOM_WM_DELETE_WINDOW = d.intern_atom("WM_DELETE_WINDOW")

pressed = set()
synth_shifted = set()

SHIFT_L_KC = d.keysym_to_keycode(XK.XK_Shift_L)
SHIFT_R_KC = d.keysym_to_keycode(XK.XK_Shift_R)

_crop_cache = {"x": 0, "y": 0, "w": 0, "h": 0, "wid": 0, "resizable": False, "count": 0}
_crop_mtime = 0


def load_crop():
    global _crop_cache, _crop_mtime
    try:
        st = os.stat(CROP_PATH)
        if st.st_mtime_ns != _crop_mtime:
            with open(CROP_PATH, "r", encoding="utf-8") as f:
                data = json.load(f)
            if isinstance(data, dict):
                _crop_cache = data
                _crop_mtime = st.st_mtime_ns
    except Exception:
        pass
    return _crop_cache


def ks_ok(ks):
    return isinstance(ks, int) and not isinstance(ks, bool) and (
        0x20 <= ks <= 0x7E
        or 0xA0 <= ks <= 0xFF
        or 0xFF00 <= ks <= 0xFFFF
        or 0x01000100 <= ks <= 0x0110FFFF
    )


def clamp(v, hi):
    return max(0, min(hi - 1, v))


def map_coords(x, y):
    crop = load_crop()
    cx = int(crop.get("x", 0) or 0)
    cy = int(crop.get("y", 0) or 0)
    cw = int(crop.get("w", 0) or 0)
    ch = int(crop.get("h", 0) or 0)
    if cw > 0 and ch > 0:
        sx = clamp(cx + max(0, min(cw - 1, x)), W)
        sy = clamp(cy + max(0, min(ch - 1, y)), H)
        return (sx, sy)
    return (clamp(x, W), clamp(y, H))


def move(x, y):
    sx, sy = map_coords(x, y)
    xtest.fake_input(d, X.MotionNotify, x=sx, y=sy)


def resolve_keycode(ks):
    """Returns (keycode, needs_temp_shift)."""
    entries = list(d.keysym_to_keycodes(ks) or [])
    if not entries:
        kc = d.keysym_to_keycode(ks)
        return (kc, False)
    shift_held = (SHIFT_L_KC and SHIFT_L_KC in pressed) or (SHIFT_R_KC and SHIFT_R_KC in pressed)
    for kc, col in entries:
        if col == (1 if shift_held else 0):
            return (kc, False)
    kc, col = entries[0]
    needs_shift = (col == 1) and not shift_held and bool(SHIFT_L_KC)
    return (kc, needs_shift)


def resize_active(rw, rh):
    crop = load_crop()
    wid = int(crop.get("wid", 0) or 0)
    if wid <= 0 or not crop.get("resizable", False):
        return
    nw = max(240, min(W, rw))
    nh = max(160, min(H, rh))
    try:
        win = d.create_resource_object("window", wid)
        win.configure(width=nw, height=nh)
        d.sync()
    except Exception:
        pass


def close_active():
    crop = load_crop()
    # Close topmost transient dialog (Save As / Extract / Add to Archive) first without killing parent app!
    wid = int(crop.get("top_wid", 0) or crop.get("wid", 0) or 0)
    if wid <= 0:
        return
    try:
        win = d.create_resource_object("window", wid)
        ev = protocol.event.ClientMessage(
            window=win,
            client_type=ATOM_WM_PROTOCOLS,
            data=(32, [ATOM_WM_DELETE_WINDOW, X.CurrentTime, 0, 0, 0]),
        )
        win.send_event(ev, event_mask=X.NoEventMask)
        d.sync()
    except Exception:
        pass


def set_clipboard(text: str):
    if not isinstance(text, str):
        return
    clean = text[:32768]
    try:
        with open(CLIP_ECHO_PATH, "w", encoding="utf-8") as ef:
            ef.write(clean)
    except OSError:
        pass
    try:
        subprocess.run(
            ["xclip", "-i", "-selection", "clipboard"],
            input=clean.encode("utf-8"),
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=1.5,
        )
    except Exception:
        pass


def handle(m):
    t = m.get("t")
    if t in ("mm", "md", "mu", "dc"):
        x, y = m.get("x"), m.get("y")
        if not (isinstance(x, int) and isinstance(y, int)):
            return
        move(x, y)
        if t in ("md", "mu"):
            b = m.get("b")
            if b not in (1, 2, 3):
                return
            xtest.fake_input(d, X.ButtonPress if t == "md" else X.ButtonRelease, b)
        elif t == "dc":
            b = m.get("b", 1)
            if b not in (1, 2, 3):
                return
            xtest.fake_input(d, X.ButtonPress, b)
            xtest.fake_input(d, X.ButtonRelease, b)
            d.sync()
            time.sleep(0.03)
            xtest.fake_input(d, X.ButtonPress, b)
            xtest.fake_input(d, X.ButtonRelease, b)
    elif t == "wh":
        dy = m.get("dy")
        if not isinstance(dy, int) or dy == 0:
            return
        b = 4 if dy < 0 else 5
        xtest.fake_input(d, X.ButtonPress, b)
        xtest.fake_input(d, X.ButtonRelease, b)
    elif t in ("kd", "ku"):
        ks = m.get("ks")
        if not ks_ok(ks):
            return
        kc, needs_shift = resolve_keycode(ks)
        if not kc:
            return
        if t == "kd":
            if needs_shift and SHIFT_L_KC:
                xtest.fake_input(d, X.KeyPress, SHIFT_L_KC)
                synth_shifted.add(kc)
            xtest.fake_input(d, X.KeyPress, kc)
            pressed.add(kc)
        else:
            xtest.fake_input(d, X.KeyRelease, kc)
            pressed.discard(kc)
            if kc in synth_shifted and SHIFT_L_KC:
                synth_shifted.discard(kc)
                if SHIFT_L_KC not in pressed:
                    xtest.fake_input(d, X.KeyRelease, SHIFT_L_KC)
    elif t == "resize":
        rw, rh = m.get("w"), m.get("h")
        if isinstance(rw, int) and isinstance(rh, int):
            resize_active(rw, rh)
        return
    elif t == "close_active":
        close_active()
        return
    elif t == "clip":
        txt = m.get("text")
        if isinstance(txt, str):
            set_clipboard(txt)
        return
    d.sync()


def release_all():
    for kc in list(pressed) + ([SHIFT_L_KC] if synth_shifted and SHIFT_L_KC else []):
        try:
            xtest.fake_input(d, X.KeyRelease, kc)
        except Exception:
            pass
    d.sync()


def main():
    try:
        for line in sys.stdin:
            if len(line) > 65536:
                continue
            try:
                m = json.loads(line)
            except ValueError:
                continue
            if isinstance(m, dict):
                try:
                    handle(m)
                except Exception as e:
                    print("input-agent error: %s" % e, file=sys.stderr)
    finally:
        release_all()


if __name__ == "__main__":
    main()
