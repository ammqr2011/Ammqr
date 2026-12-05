#!/usr/bin/env python3
"""
Generates a 56.0-second 48 kHz 16-bit stereo crystalline obsidian-sapphire
cinematic soundtrack synchronized to the exact 6 scene cuts of Ammqr OS 1.0:
  0.0s  Scene 1 - Light From Obsidian
  8.0s  Scene 2 - Crafted Around You
 17.0s  Scene 3 - Uncompromising Power
 28.0s  Scene 4 - Universal Without Bloat
 39.0s  Scene 5 - Radical Sovereignty
 48.0s  Scene 6 - Hero Finale (Ammqr OS 1.0)
"""

import math
import struct
import wave
from pathlib import Path

SR = 48_000
DUR = 56.0
N = int(SR * DUR)

OUT = Path(__file__).resolve().parents[1] / "assets" / "soundtrack.wav"


def note_hz(midi: float) -> float:
    return 440.0 * (2.0 ** ((midi - 69.0) / 12.0))


def generate():
    OUT.parent.mkdir(parents=True, exist_ok=True)
    left = [0.0] * N
    right = [0.0] * N

    # Harmonic pad progression (start_s, end_s, midi notes)
    chords = [
        (0.0, 8.6, [36, 43, 50, 55, 62]),      # Csus2 obsidian emergence
        (7.8, 17.6, [43, 50, 55, 59, 66]),     # Gmaj7 warm crafting bloom
        (16.8, 28.6, [38, 45, 52, 57, 64]),    # Dsus2 power precision
        (27.8, 39.6, [40, 47, 54, 59, 66]),    # Em9 open universal glass
        (38.8, 48.6, [41, 48, 55, 60, 64]),    # Fmaj9 sovereign depth
        (47.8, 56.0, [36, 43, 48, 55, 60, 67]),# Cmaj hero resolution
    ]

    # 1. Velvet layered stereo sine+triangle pads with gentle crossfade envelopes
    for s0, s1, notes in chords:
        i0 = max(0, int(s0 * SR))
        i1 = min(N, int(s1 * SR))
        span = max(1, i1 - i0)
        fade_in = int(1.6 * SR)
        fade_out = int(1.8 * SR)
        for ni, m in enumerate(notes):
            f = note_hz(m)
            # Slight stereo detune for lush wide soundstage
            fl = f * (1.0 - 0.0014 * ((ni % 3) - 1))
            fr = f * (1.0 + 0.0014 * ((ni % 3) - 1))
            amp = 0.14 if ni < 2 else (0.085 if ni < 4 else 0.055)
            w1l = 2.0 * math.pi * fl / SR
            w1r = 2.0 * math.pi * fr / SR
            for idx in range(i0, i1):
                k = idx - i0
                if k < fade_in:
                    env = 0.5 - 0.5 * math.cos(math.pi * k / fade_in)
                elif k > span - fade_out:
                    rem = span - k
                    env = 0.5 - 0.5 * math.cos(math.pi * rem / fade_out)
                else:
                    env = 1.0
                # Gentle harmonic shimmer LFO
                shimmer = 0.88 + 0.12 * math.sin(2.0 * math.pi * 0.22 * (idx / SR) + ni)
                vl = (math.sin(w1l * idx) + 0.18 * math.sin(2.0 * w1l * idx)) * amp * env * shimmer
                vr = (math.sin(w1r * idx) + 0.18 * math.sin(2.0 * w1r * idx)) * amp * env * shimmer
                left[idx] += vl
                right[idx] += vr

    # 2. Crystalline glass bell chimes at scene cuts & key visual moments
    chimes = [
        (0.4, 74, 0.22, -0.25), (1.1, 81, 0.16, 0.30), (3.8, 79, 0.15, 0.0),
        (8.0, 74, 0.24, -0.35), (8.45, 78, 0.18, 0.25), (9.0, 83, 0.15, 0.45),
        (13.0, 79, 0.14, -0.20),
        (17.0, 76, 0.25, 0.0), (17.35, 81, 0.18, -0.35), (21.5, 86, 0.16, 0.35),
        (25.0, 81, 0.15, -0.20),
        (28.0, 79, 0.24, -0.30), (28.5, 83, 0.19, 0.30), (33.0, 86, 0.15, 0.10),
        (39.0, 77, 0.24, 0.20), (39.5, 84, 0.19, -0.25), (43.5, 81, 0.15, 0.30),
        (48.0, 72, 0.28, 0.0), (48.4, 79, 0.22, -0.30), (48.8, 84, 0.22, 0.30),
        (50.2, 91, 0.18, 0.0),
    ]
    for t0, midi, amp, pan in chimes:
        i0 = int(t0 * SR)
        dur_s = 3.2
        i1 = min(N, i0 + int(dur_s * SR))
        f = note_hz(midi)
        w1 = 2.0 * math.pi * f / SR
        w2 = 2.0 * math.pi * (f * 2.756) / SR  # metallic crystal overtone
        pl = math.sqrt(0.5 * (1.0 - pan))
        pr = math.sqrt(0.5 * (1.0 + pan))
        for idx in range(i0, i1):
            dt = (idx - i0) / SR
            atk = min(1.0, dt / 0.012)
            dec = math.exp(-dt * 1.85)
            dec2 = math.exp(-dt * 5.2)
            val = amp * atk * (math.sin(w1 * (idx - i0)) * dec + 0.22 * math.sin(w2 * (idx - i0)) * dec2)
            left[idx] += val * pl
            right[idx] += val * pr

    # 3. Subtle precision glass pulse during Scene 3 (17s..28s) & Scene 4 (28s..38.5s)
    t_tick = 17.25
    step_i = 0
    while t_tick < 38.5:
        i0 = int(t_tick * SR)
        i1 = min(N, i0 + int(0.14 * SR))
        f = 110.0 if (step_i % 4 == 0) else 220.0
        amp = 0.11 if (step_i % 4 == 0) else 0.045
        w = 2.0 * math.pi * f / SR
        pan = -0.2 if (step_i % 2 == 0) else 0.2
        pl = math.sqrt(0.5 * (1.0 - pan))
        pr = math.sqrt(0.5 * (1.0 + pan))
        for idx in range(i0, i1):
            dt = (idx - i0) / SR
            env = math.exp(-dt * 32.0)
            v = amp * env * math.sin(w * (idx - i0))
            left[idx] += v * pl
            right[idx] += v * pr
        t_tick += 0.5
        step_i += 1

    # 4. Soft airy sub-whoosh transitions into each scene cut
    for cut in [8.0, 17.0, 28.0, 39.0, 48.0]:
        i0 = max(0, int((cut - 0.65) * SR))
        i1 = min(N, int((cut + 0.55) * SR))
        mid = int(cut * SR)
        for idx in range(i0, i1):
            d = (idx - mid) / (0.60 * SR)
            env = math.exp(-d * d * 4.5)
            freq = 62.0 + 48.0 * (1.0 - abs(d))
            v = 0.16 * env * math.sin(2.0 * math.pi * freq * (idx / SR))
            left[idx] += v
            right[idx] += v

    # 5. Master fade-in (0.4s), master fade-out (2.0s), gentle soft-clip & -1.5 dBFS normalize
    fin = int(0.45 * SR)
    fout = int(2.2 * SR)
    peak = 1e-6
    for i in range(N):
        g = 1.0
        if i < fin:
            g = i / fin
        elif i > N - fout:
            g = (N - i) / fout
        left[i] = math.tanh(left[i] * g * 1.15)
        right[i] = math.tanh(right[i] * g * 1.15)
        peak = max(peak, abs(left[i]), abs(right[i]))

    scale = 0.84 / peak
    pcm = bytearray(N * 4)
    for i in range(N):
        sl = max(-32767, min(32767, int(left[i] * scale * 32767.0)))
        sr = max(-32767, min(32767, int(right[i] * scale * 32767.0)))
        struct.pack_into("<hh", pcm, i * 4, sl, sr)

    with wave.open(str(OUT), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(SR)
        wf.writeframes(pcm)

    print(f"[audio] Generated {OUT} ({OUT.stat().st_size / (1024*1024):.2f} MiB, {DUR:.1f}s @ {SR}Hz stereo)")


if __name__ == "__main__":
    generate()
