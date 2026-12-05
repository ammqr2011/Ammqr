#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-only
"""
Automated Launch Trailer Producer for Ammqr OS v1.0 "Hyper-Native".

1. Boots the real release `target/ammqr/ammqr-x86_64.iso` inside QEMU (UEFI/OVMF)
   with VirtIO-Blk AQFS disk, VirtIO-Net, VirtIO-Tablet, TCP serial, monitor & QMP.
2. Drives the live Prism desktop via serial + QMP + monitor `screendump` to capture
   real high-resolution PNG sequences across 7 showcase scenes.
3. Synthesizes a stereo 48 kHz electronic synthwave soundtrack (`soundtrack.wav`).
4. Uses `ffmpeg` to composite cyber-neon typography, smooth crossfade transitions,
   and audio into:
     - launch-kit/ammqr-v1-trailer.mp4  (1920x1080, 60 FPS, H.264 + AAC)
     - launch-kit/demo.webm             (1280x720, 30 FPS, VP9/Opus)
     - launch-kit/demo.gif              (960x540, 15 FPS, 2-pass palette GIF)
"""

from __future__ import annotations

import json
import math
import os
import platform
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LAUNCH_DIR = ROOT / "launch-kit"
ISO_PATH = ROOT / "target" / "ammqr" / "ammqr-x86_64.iso"

SERIAL_PORT = 4571
MONITOR_PORT = 4572
QMP_PORT = 4573


def find_ovmf() -> Path:
    candidates = [
        Path(r"C:\Program Files\qemu\share\edk2-x86_64-code.fd"),
        Path(r"C:\Program Files (x86)\qemu\share\edk2-x86_64-code.fd"),
        ROOT / "target" / "ammqr" / "x86_64" / "OVMF_CODE.fd",
        Path("/usr/share/OVMF/OVMF_CODE.fd"),
        Path("/usr/share/edk2/ovmf/OVMF_CODE.fd"),
        Path("/usr/share/qemu/edk2-x86_64-code.fd"),
        Path("/opt/homebrew/share/qemu/edk2-x86_64-code.fd"),
    ]
    for c in candidates:
        if c.exists():
            return c
    raise FileNotFoundError("UEFI OVMF firmware (edk2-x86_64-code.fd / OVMF_CODE.fd) not found")


def find_qemu() -> str:
    candidates = [
        shutil.which("qemu-system-x86_64"),
        r"C:\Program Files\qemu\qemu-system-x86_64.exe",
        r"C:\Program Files (x86)\qemu\qemu-system-x86_64.exe",
    ]
    for c in candidates:
        if c and Path(c).exists():
            return c
    raise FileNotFoundError("qemu-system-x86_64 not found")


def find_ffmpeg() -> str:
    ff = shutil.which("ffmpeg")
    if ff:
        return ff
    winget = Path.home() / "AppData" / "Local" / "Microsoft" / "WinGet" / "Links" / "ffmpeg.exe"
    if winget.exists():
        return str(winget)
    raise FileNotFoundError("ffmpeg not found in PATH")


def find_font() -> str:
    candidates = [
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
        r"C:\Windows\Fonts\consolab.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ]
    for p in candidates:
        if Path(p).exists():
            return p
    return ""


def ffmpeg_escape_path(p: str) -> str:
    return p.replace("\\", "/").replace(":", "\\:")


def connect_tcp(port: int, proc: subprocess.Popen, timeout: float = 20.0) -> socket.socket:
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"QEMU exited early with code {proc.returncode}")
        try:
            s = socket.create_connection(("127.0.0.1", port), timeout=2.0)
            s.settimeout(0.5)
            return s
        except OSError:
            time.sleep(0.15)
    raise TimeoutError(f"Could not connect to QEMU TCP port {port}")


class QemuController:
    def __init__(self, work_dir: Path):
        self.work_dir = work_dir
        self.disk_path = work_dir / "trailer-aqfs.img"
        with open(self.disk_path, "wb") as f:
            f.truncate(64 * 1024 * 1024)

        qemu = find_qemu()
        cmd = [
            qemu,
            "-M", "q35",
            "-m", "512M",
            "-smp", "4",
            "-no-reboot",
            "-display", "none",
        ]
        if platform.system() == "Windows":
            cmd += ["-accel", "whpx,kernel-irqchip=off", "-cpu", "qemu64,-svm", "-accel", "tcg,thread=multi"]
        elif platform.system() == "Linux" and Path("/dev/kvm").exists():
            cmd += ["-accel", "kvm", "-cpu", "host", "-accel", "tcg,thread=multi"]
        else:
            cmd += ["-accel", "tcg,thread=multi"]

        ovmf = find_ovmf()
        cmd += [
            "-drive", f"if=pflash,format=raw,readonly=on,file={ovmf}",
            "-cdrom", str(ISO_PATH),
            "-drive", f"file={self.disk_path},if=none,format=raw,id=aqdisk",
            "-device", "virtio-blk-pci,drive=aqdisk,disable-legacy=off,disable-modern=on",
            "-netdev", "user,id=n0",
            "-device", "virtio-net-pci,netdev=n0,disable-legacy=off,disable-modern=on",
            "-device", "virtio-tablet-pci,disable-legacy=off,disable-modern=on",
            "-serial", f"tcp:127.0.0.1:{SERIAL_PORT},server,nowait",
            "-monitor", f"tcp:127.0.0.1:{MONITOR_PORT},server,nowait",
            "-qmp", f"tcp:127.0.0.1:{QMP_PORT},server,nowait",
        ]

        print("[trailer] Booting real Ammqr OS v1.0 ISO in QEMU...")
        self.proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.serial = connect_tcp(SERIAL_PORT, self.proc)
        self.monitor = connect_tcp(MONITOR_PORT, self.proc)
        self.qmp = connect_tcp(QMP_PORT, self.proc)

        # Drain monitor banner and handshake QMP
        self._drain(self.monitor)
        self._drain(self.qmp)
        self.qmp_exec({"execute": "qmp_capabilities"})

        self.serial_lines: list[str] = []
        self._stop = False
        self._reader = threading.Thread(target=self._read_serial, daemon=True)
        self._reader.start()

    def _drain(self, sock: socket.socket) -> None:
        try:
            sock.recv(4096)
        except OSError:
            pass

    def _read_serial(self) -> None:
        buf = b""
        while not self._stop:
            try:
                chunk = self.serial.recv(2048)
                if not chunk:
                    break
                buf += chunk
                while b"\n" in buf:
                    line, buf = buf.split(b"\n", 1)
                    txt = line.decode("utf-8", errors="ignore").strip()
                    if txt:
                        self.serial_lines.append(txt)
            except OSError:
                continue

    def wait_serial(self, needle: str, timeout: float = 45.0) -> None:
        deadline = time.time() + timeout
        idx = 0
        while time.time() < deadline:
            while idx < len(self.serial_lines):
                line = self.serial_lines[idx]
                idx += 1
                if needle in line:
                    print(f"[trailer] Matched serial: {needle}")
                    return
            time.sleep(0.1)
        raise TimeoutError(f"Timed out waiting for '{needle}' in serial output")

    def send_cmd(self, cmd: str, pause: float = 0.8) -> None:
        self.serial.sendall((cmd + "\n").encode("utf-8"))
        time.sleep(pause)

    def mon_cmd(self, cmd: str) -> None:
        self.monitor.sendall((cmd + "\n").encode("utf-8"))
        time.sleep(0.08)
        self._drain(self.monitor)

    def send_keys(self, text: str) -> None:
        for ch in text:
            key = {
                " ": "spc",
                "/": "slash",
                "-": "minus",
                ".": "dot",
                "|": "shift-backslash",
                "\n": "ret",
            }.get(ch, ch.lower())
            self.mon_cmd(f"sendkey {key}")
            time.sleep(0.05)

    def qmp_exec(self, payload: dict) -> None:
        self.qmp.sendall((json.dumps(payload) + "\r\n").encode("utf-8"))
        time.sleep(0.04)
        self._drain(self.qmp)

    def tablet_move(self, x: int, y: int, w: int = 1280, h: int = 800) -> None:
        ax = int((x * 0x7FFF + w - 2) / (w - 1))
        ay = int((y * 0x7FFF + h - 2) / (h - 1))
        self.qmp_exec({
            "execute": "input-send-event",
            "arguments": {
                "events": [
                    {"type": "abs", "data": {"axis": "x", "value": ax}},
                    {"type": "abs", "data": {"axis": "y", "value": ay}},
                ]
            },
        })

    def tablet_btn(self, down: bool) -> None:
        self.qmp_exec({
            "execute": "input-send-event",
            "arguments": {
                "events": [{"type": "btn", "data": {"down": down, "button": "left"}}]
            },
        })

    def screendump(self, out_path: Path) -> None:
        if out_path.exists():
            out_path.unlink()
        p = str(out_path).replace("\\", "/")
        self.mon_cmd(f"screendump {p} -f png")
        deadline = time.time() + 8.0
        while time.time() < deadline:
            if out_path.exists() and out_path.stat().st_size > 1000:
                time.sleep(0.08)
                return
            time.sleep(0.05)
        raise TimeoutError(f"screendump did not produce {out_path}")

    def close(self) -> None:
        self._stop = True
        for s in (self.serial, self.monitor, self.qmp):
            try:
                s.close()
            except OSError:
                pass
        try:
            self.proc.kill()
            self.proc.wait(timeout=5)
        except Exception:
            pass


def synthesize_soundtrack(wav_path: Path, duration_sec: float = 34.0) -> None:
    """Generates a modern stereo 48 kHz cyber-synthwave soundtrack with zero external deps."""
    sr = 48000
    n_samples = int(sr * duration_sec)
    bpm = 118.0
    beat_len = 60.0 / bpm
    sixteenth = beat_len / 4.0

    # A minor -> F major -> C major -> G major progression (Hz)
    chords = [
        (110.00, 220.00, 261.63, 329.63, 440.00),  # Am
        (87.31,  174.61, 220.00, 261.63, 349.23),  # F
        (130.81, 261.63, 329.63, 392.00, 523.25),  # C
        (98.00,  196.00, 246.94, 293.66, 392.00),  # G
    ]
    arp_pattern = [1, 2, 3, 4, 3, 2, 4, 2, 1, 3, 4, 3, 2, 4, 3, 1]

    print(f"[trailer] Synthesizing {duration_sec:.1f}s stereo electronic soundtrack -> {wav_path.name}...")
    frames = bytearray(n_samples * 4)
    two_pi = 2.0 * math.pi

    for i in range(n_samples):
        t = i / sr
        bar = int(t / (beat_len * 4.0))
        chord = chords[bar % len(chords)]
        beat_pos = (t % beat_len) / beat_len
        step = int(t / sixteenth)
        step_pos = (t % sixteenth) / sixteenth

        # Master envelope
        env = 1.0
        if t < 1.5:
            env = t / 1.5
        elif t > duration_sec - 2.5:
            env = max(0.0, (duration_sec - t) / 2.5)

        # Warm detuned saw-like pad (L/R stereo width)
        pad_l = 0.0
        pad_r = 0.0
        for f in chord[1:4]:
            pad_l += math.sin(two_pi * f * t) + 0.35 * math.sin(two_pi * (f * 2.003) * t)
            pad_r += math.sin(two_pi * (f * 0.998) * t) + 0.35 * math.sin(two_pi * (f * 1.997) * t)
        pad_l *= 0.075
        pad_r *= 0.075

        # Punchy bass pulse on 8th notes
        bass_f = chord[0]
        bass_env = math.exp(-5.5 * ((t % (beat_len * 0.5)) / (beat_len * 0.5)))
        bass = (math.sin(two_pi * bass_f * t) + 0.4 * math.sin(two_pi * bass_f * 2.0 * t)) * bass_env * 0.24

        # Four-on-the-floor kick drum (after 2s intro)
        kick = 0.0
        if t > 2.0 and beat_pos < 0.28:
            kf = 135.0 * math.exp(-16.0 * beat_pos) + 42.0
            kick = math.sin(two_pi * kf * beat_pos * beat_len) * math.exp(-11.0 * beat_pos) * 0.34

        # Crisp neon synth arpeggio (after 3.5s)
        arp_l = 0.0
        arp_r = 0.0
        if t > 3.5:
            af = chord[arp_pattern[step % len(arp_pattern)]] * (2.0 if (step % 8 == 7) else 1.0)
            ae = math.exp(-6.5 * step_pos) * 0.16
            sig = math.sin(two_pi * af * t) + 0.3 * math.sin(two_pi * af * 3.0 * t)
            pan = 0.5 + 0.35 * math.sin(step * 0.7)
            arp_l = sig * ae * (1.0 - pan * 0.5)
            arp_r = sig * ae * (0.5 + pan * 0.5)

        l = max(-0.92, min(0.92, (pad_l + bass + kick + arp_l) * env))
        r = max(-0.92, min(0.92, (pad_r + bass + kick + arp_r) * env))
        struct.pack_into("<hh", frames, i * 4, int(l * 32767), int(r * 32767))

    with wave.open(str(wav_path), "wb") as wf:
        wf.setnchannels(2)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(frames)


def make_scene_clip(
    ffmpeg: str,
    input_spec: list[str],
    out_mp4: Path,
    duration: float,
    title: str,
    subtitle: str,
    font_path: str,
    zoom_in: bool = True,
) -> None:
    """Renders a crisp 1920x1080 60 FPS scene clip with cyber-neon lower-third caption."""
    font_opt = f"fontfile='{ffmpeg_escape_path(font_path)}':" if font_path else ""
    safe_title = title.replace("'", "\\'").replace(":", "\\:")
    safe_sub = subtitle.replace("'", "\\'").replace(":", "\\:")

    scale_filter = (
        "scale=1920:1080:force_original_aspect_ratio=decrease,"
        "pad=1920:1080:(ow-iw)/2:(oh-ih)/2:color=#050814,"
        "setsar=1,fps=60"
    )
    if zoom_in:
        # Subtle smooth cinematic zoom (1.00 -> 1.045)
        frames = int(duration * 60)
        scale_filter = (
            "scale=2112:1188:force_original_aspect_ratio=decrease,"
            "pad=2112:1188:(ow-iw)/2:(oh-ih)/2:color=#050814,"
            f"zoompan=z='min(zoom+0.00018,1.06)':x='iw/2-(iw/zoom/2)':y='ih/2-(ih/zoom/2)':d={frames}:s=1920x1080:fps=60"
        )

    vf = (
        f"{scale_filter},"
        # Subtle dark neon lower-third bar
        "drawbox=x=0:y=936:w=1920:h=144:color=0x050918@0.78:t=fill,"
        "drawbox=x=0:y=936:w=1920:h=3:color=0x22D3EE@0.95:t=fill,"
        f"drawtext={font_opt}expansion=none:text='{safe_title}':x=72:y=960:fontsize=40:fontcolor=0xFFFFFF,"
        f"drawtext={font_opt}expansion=none:text='{safe_sub}':x=72:y=1016:fontsize=24:fontcolor=0x22D3EE"
    )
    in_args = [a for a in input_spec]
    if zoom_in and len(in_args) >= 2 and in_args[0] == "-loop":
        in_args = in_args[2:]
    cmd = [
        ffmpeg, "-y",
        *in_args,
        "-t", f"{duration:.2f}",
        "-vf", vf,
        "-c:v", "libx264", "-preset", "medium", "-crf", "17",
        "-pix_fmt", "yuv420p", "-r", "60",
        str(out_mp4),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"ffmpeg failed ({res.returncode}): {res.stderr[-800:]}")


def make_title_card(
    ffmpeg: str,
    out_mp4: Path,
    duration: float,
    eyebrow: str,
    headline: str,
    sub: str,
    font_path: str,
) -> None:
    font_opt = f"fontfile='{ffmpeg_escape_path(font_path)}':" if font_path else ""
    e = eyebrow.replace("'", "\\'").replace(":", "\\:")
    h = headline.replace("'", "\\'").replace(":", "\\:")
    s = sub.replace("'", "\\'").replace(":", "\\:")
    vf = (
        "drawbox=x=180:y=360:w=1560:h=360:color=0x0B1328@0.92:t=fill,"
        "drawbox=x=180:y=360:w=1560:h=4:color=0x22D3EE@1.0:t=fill,"
        "drawbox=x=180:y=716:w=1560:h=4:color=0x8B5CF6@1.0:t=fill,"
        f"drawtext={font_opt}expansion=none:text='{e}':x=(w-text_w)/2:y=415:fontsize=28:fontcolor=0x22D3EE,"
        f"drawtext={font_opt}expansion=none:text='{h}':x=(w-text_w)/2:y=480:fontsize=76:fontcolor=0xFFFFFF,"
        f"drawtext={font_opt}expansion=none:text='{s}':x=(w-text_w)/2:y=595:fontsize=30:fontcolor=0xA78BFA,"
        "fade=t=in:st=0:d=0.6,fade=t=out:st=" + f"{max(0.5, duration - 0.6):.2f}:d=0.6"
    )
    cmd = [
        ffmpeg, "-y",
        "-f", "lavfi", "-i", f"color=c=#050814:s=1920x1080:r=60:d={duration:.2f}",
        "-vf", vf,
        "-c:v", "libx264", "-preset", "medium", "-crf", "17",
        "-pix_fmt", "yuv420p", "-r", "60",
        str(out_mp4),
    ]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def main() -> None:
    if not ISO_PATH.exists():
        raise FileNotFoundError(f"Release ISO not found at {ISO_PATH}. Run `cargo xtask iso --release` first.")
    find_ovmf()

    LAUNCH_DIR.mkdir(parents=True, exist_ok=True)
    ffmpeg = find_ffmpeg()
    font_path = find_font()
    print(f"[trailer] Using ffmpeg={ffmpeg}, font={font_path or 'default'}")

    with tempfile.TemporaryDirectory(prefix="ammqr-trailer-") as tmp_str:
        tmp = Path(tmp_str)
        shots = tmp / "shots"
        clips_dir = tmp / "clips"
        shots.mkdir()
        clips_dir.mkdir()

        # ------------------------------------------------------------------
        # 1. Capture REAL footage directly from live Ammqr OS in QEMU
        # ------------------------------------------------------------------
        qc = QemuController(tmp)
        try:
            qc.wait_serial("Ammqr: boot complete", timeout=60.0)
            time.sleep(2.6)

            # Scene 1: Fresh 60 FPS Prism Desktop + ShellX + Telemetry
            s1 = shots / "scene1_desktop.png"
            qc.screendump(s1)
            print("[trailer] Captured Scene 1: Prism 60 FPS Desktop")

            # Scene 2: Live Frosted Glass Window Dragging (14-frame real drag sequence!)
            drag_dir = shots / "drag"
            drag_dir.mkdir()
            qc.send_cmd("open vault", pause=1.0)
            # Drag Vault titlebar smoothly across wallpaper using VirtIO-Tablet
            qc.tablet_move(432, 131)
            time.sleep(0.15)
            qc.tablet_btn(True)
            time.sleep(0.1)
            for idx in range(16):
                nx = 432 + idx * 24
                ny = 131 + int(math.sin(idx * 0.45) * 45) + idx * 6
                qc.tablet_move(nx, ny)
                time.sleep(0.08)
                qc.screendump(drag_dir / f"f_{idx:03d}.png")
            qc.tablet_btn(False)
            time.sleep(0.4)
            print("[trailer] Captured Scene 2: Live Frosted Glass Drag (16 real frames)")

            # Scene 3: Pulse Spotlight (F1) + 200 us Spot Search
            qc.mon_cmd("sendkey f1")
            time.sleep(0.5)
            qc.send_keys("fibonacci")
            time.sleep(1.0)
            s3 = shots / "scene3_pulse.png"
            qc.screendump(s3)
            qc.mon_cmd("sendkey esc")
            time.sleep(0.4)
            print("[trailer] Captured Scene 3: Pulse 200 us Search")

            # Scene 4: Matrix 3D Surface (Prism3D real-time rotation frames)
            m3d_dir = shots / "matrix"
            m3d_dir.mkdir()
            qc.send_cmd("open matrix", pause=1.0)
            for idx in range(14):
                time.sleep(0.16)
                qc.screendump(m3d_dir / f"f_{idx:03d}.png")
            print("[trailer] Captured Scene 4: Matrix Prism3D (14 real animated frames)")

            # Scene 5: Orb Store + Live Ring-3 60 FPS Graphics App (orbit / astropulse)
            orb_dir = shots / "orb"
            orb_dir.mkdir()
            qc.send_cmd("open orb", pause=1.2)
            qc.send_cmd("open astropulse", pause=1.0)
            for idx in range(12):
                time.sleep(0.14)
                qc.screendump(orb_dir / f"f_{idx:03d}.png")
            print("[trailer] Captured Scene 5: Orb Store + AstroPulse 60 FPS (12 frames)")

            # Scene 6: Chronos 32-Gen Time Machine + Scribe IDE
            qc.send_cmd("open chronos", pause=1.0)
            qc.send_cmd("open scribe /docs/example.rs", pause=1.0)
            s6 = shots / "scene6_chronos_scribe.png"
            qc.screendump(s6)
            print("[trailer] Captured Scene 6: Chronos Time Machine & Scribe IDE")

            # Scene 7: Atomic Ed25519 Update Manager + Frosted Glass Capability Gate Modal
            qc.send_cmd("open updater", pause=1.0)
            qc.send_cmd("caps prompt", pause=1.0)
            s7 = shots / "scene7_security.png"
            qc.screendump(s7)
            print("[trailer] Captured Scene 7: Update Manager + Frosted Glass Capability Gate")
        finally:
            qc.close()

        # ------------------------------------------------------------------
        # 2. Produce 1080p 60 FPS Scene Clips + Cyber-Neon Titles
        # ------------------------------------------------------------------
        print("[trailer] Rendering 1080p 60 FPS scenes with ffmpeg...")
        c0 = clips_dir / "00_intro.mp4"
        make_title_card(
            ffmpeg, c0, 3.2,
            "ZERO TELEMETRY  ·  PURE RUST  ·  x86_64 & ARM64",
            "AMMQR OS v1.0",
            "HYPER-NATIVE  ·  TAKE BACK YOUR HARDWARE",
            font_path,
        )

        c1 = clips_dir / "01_desktop.mp4"
        make_scene_clip(
            ffmpeg, ["-loop", "1", "-i", str(s1)], c1, 3.8,
            "PRISM COMPOSITOR  ·  60 FPS",
            "48 MiB Idle RAM  ·  < 2% Idle CPU  ·  Dual-Kawase Frosted Glass  ·  Cortex 256 KiB AI",
            font_path, zoom_in=True,
        )

        c2 = clips_dir / "02_drag.mp4"
        make_scene_clip(
            ffmpeg, ["-framerate", "5", "-i", str(drag_dir / "f_%03d.png")], c2, 3.2,
            "DIRTY-RECT WINDOWS & FROSTED GLASS",
            "Cached Back-Buffers  ·  VirtIO-GPU & SWAR SIMD  ·  Window Snap & 4 Spaces",
            font_path, zoom_in=False,
        )

        c3 = clips_dir / "03_pulse.mp4"
        make_scene_clip(
            ffmpeg, ["-loop", "1", "-i", str(s3)], c3, 3.6,
            "PULSE SPOTLIGHT  ·  200 us SEARCH",
            "Persistent Copy-on-Write AQFS Inverted Index  ·  Instant Math, Apps & Files",
            font_path, zoom_in=True,
        )

        c4 = clips_dir / "04_matrix3d.mp4"
        make_scene_clip(
            ffmpeg, ["-framerate", "4", "-i", str(m3d_dir / "f_%03d.png")], c4, 3.5,
            "PRISM3D ENGINE  ·  MATRIX 3D",
            "Built-in Z-Buffer, Perspective Projection & Shading  ·  Zero External GPU Bloat",
            font_path, zoom_in=False,
        )

        c5 = clips_dir / "05_orb_games.mp4"
        make_scene_clip(
            ffmpeg, ["-framerate", "4", "-i", str(orb_dir / "f_%03d.png")], c5, 3.2,
            "ORB APP STORE  ·  10 SIGNED NATIVE APPS",
            "Live ammqr.org Sync  ·  Ring-3 W^X Isolation  ·  x86_64 & ARM64 .aqp Packages",
            font_path, zoom_in=False,
        )

        c6 = clips_dir / "06_chronos.mp4"
        make_scene_clip(
            ffmpeg, ["-loop", "1", "-i", str(s6)], c6, 3.6,
            "CHRONOS TIME MACHINE & SCRIBE IDE",
            "32 Automatic Copy-on-Write Snapshots  ·  Built-in Native aqc Compiler",
            font_path, zoom_in=True,
        )

        c7 = clips_dir / "07_security.mp4"
        make_scene_clip(
            ffmpeg, ["-loop", "1", "-i", str(s7)], c7, 4.0,
            "ED25519 ATOMIC OTA & CAPABILITY GATE",
            "Auto-Rollback CoW Updates  ·  Frosted Glass Syscall Sandbox  ·  Linuxulator ABI",
            font_path, zoom_in=True,
        )

        c8 = clips_dir / "08_outro.mp4"
        make_title_card(
            ffmpeg, c8, 4.0,
            "TRY LIVE IN YOUR BROWSER — ZERO INSTALL",
            "AMMQR.ORG/TRY",
            "curl -fsSL https://ammqr.org/install-sdk.sh | sh  ·  GPL-3.0 OPEN SOURCE",
            font_path,
        )

        # ------------------------------------------------------------------
        # 3. Crossfade Concatenate + Synthesized Stereo Electronic Soundtrack
        # ------------------------------------------------------------------
        clips = [
            (c0, 3.2), (c1, 3.8), (c2, 3.2), (c3, 3.6), (c4, 3.5),
            (c5, 3.2), (c6, 3.6), (c7, 4.0), (c8, 4.0),
        ]
        fade = 0.45
        total_dur = sum(d for _, d in clips) - fade * (len(clips) - 1)

        wav_path = LAUNCH_DIR / "soundtrack.wav"
        synthesize_soundtrack(wav_path, duration_sec=total_dur + 0.5)

        inputs: list[str] = []
        for path, _ in clips:
            inputs += ["-i", str(path)]
        inputs += ["-i", str(wav_path)]

        filter_parts: list[str] = []
        cur_label = "[0:v]"
        offset = clips[0][1] - fade
        for idx in range(1, len(clips)):
            next_label = f"[{idx}:v]"
            out_label = "[vout]" if idx == len(clips) - 1 else f"[vx{idx}]"
            trans = ["fade", "slideleft", "fade", "wipeleft", "fade", "smoothleft", "fade", "fade"][idx - 1]
            filter_parts.append(
                f"{cur_label}{next_label}xfade=transition={trans}:duration={fade:.2f}:offset={offset:.2f}{out_label}"
            )
            cur_label = out_label
            offset += clips[idx][1] - fade

        trailer_mp4 = LAUNCH_DIR / "ammqr-v1-trailer.mp4"
        print(f"[trailer] Mastering 1080p 60 FPS trailer -> {trailer_mp4}")
        subprocess.run(
            [
                ffmpeg, "-y",
                *inputs,
                "-filter_complex", ";".join(filter_parts),
                "-map", "[vout]",
                "-map", f"{len(clips)}:a",
                "-c:v", "libx264", "-preset", "medium", "-crf", "18",
                "-pix_fmt", "yuv420p", "-r", "60",
                "-c:a", "aac", "-b:a", "192k",
                "-movflags", "+faststart",
                "-shortest",
                str(trailer_mp4),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

        # 4. Web-Optimized VP9 WebM
        demo_webm = LAUNCH_DIR / "demo.webm"
        print(f"[trailer] Encoding 720p WebM -> {demo_webm}")
        subprocess.run(
            [
                ffmpeg, "-y",
                "-i", str(trailer_mp4),
                "-vf", "scale=1280:720,fps=30",
                "-c:v", "libvpx-vp9", "-crf", "32", "-b:v", "0", "-deadline", "realtime", "-cpu-used", "6",
                "-c:a", "libopus", "-b:a", "128k",
                str(demo_webm),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

        # 5. Palette-Optimized GitHub GIF (fast highlight cut: scenes 1..7, 960x540 @ 12 FPS)
        demo_gif = LAUNCH_DIR / "demo.gif"
        palette = tmp / "palette.png"
        print(f"[trailer] Generating 2-pass palette GitHub GIF -> {demo_gif}")
        subprocess.run(
            [
                ffmpeg, "-y",
                "-ss", "3.0", "-t", "18.0",
                "-i", str(trailer_mp4),
                "-vf", "fps=12,scale=800:-1:flags=lanczos,palettegen=max_colors=128",
                str(palette),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        subprocess.run(
            [
                ffmpeg, "-y",
                "-ss", "3.0", "-t", "18.0",
                "-i", str(trailer_mp4),
                "-i", str(palette),
                "-lavfi", "fps=12,scale=800:-1:flags=lanczos[x];[x][1:v]paletteuse=dither=bayer:bayer_scale=3",
                str(demo_gif),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )

        for f in (trailer_mp4, demo_webm, demo_gif, wav_path):
            print(f"[trailer] DONE: {f.name:24s} ({f.stat().st_size / (1024 * 1024):.2f} MiB)")


if __name__ == "__main__":
    main()
