#!/usr/bin/env python3
"""Input agent: reads newline-delimited JSON from stdin and injects X11 events via XTEST.

Defense-in-depth: re-validates every message inside the container and never invokes shells/commands.

Supported shapes:
  {"t":"mm","x":int,"y":int}               pointer move
  {"t":"md","b":1|2|3,"x":int,"y":int}     button down (moves pointer first)
  {"t":"mu","b":1|2|3,"x":int,"y":int}     button up
  {"t":"dc","b":1|2|3,"x":int,"y":int}     double-click (two rapid press/release pairs)
  {"t":"wh","dy":int}                      wheel; dy<0 up (button 4), dy>0 down (button 5)
  {"t":"kd","ks":int} / {"t":"ku","ks":int} X11 keysym down / up (with automatic shifted keysym handling)
"""
import json
import os
import sys
import time

from Xlib import X, XK, display
from Xlib.ext import xtest

W, H = [int(v) for v in os.environ.get("SCREEN_GEOMETRY", "1024x768x24").split("x")[:2]]
d = display.Display()
pressed = set()
synth_shifted = set()

SHIFT_L_KC = d.keysym_to_keycode(XK.XK_Shift_L)
SHIFT_R_KC = d.keysym_to_keycode(XK.XK_Shift_R)


def ks_ok(ks):
    return isinstance(ks, int) and not isinstance(ks, bool) and (
        0x20 <= ks <= 0x7E
        or 0xA0 <= ks <= 0xFF
        or 0xFF00 <= ks <= 0xFFFF
        or 0x01000100 <= ks <= 0x0110FFFF
    )


def clamp(v, hi):
    return max(0, min(hi - 1, v))


def move(x, y):
    xtest.fake_input(d, X.MotionNotify, x=clamp(x, W), y=clamp(y, H))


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
            if len(line) > 512:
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
