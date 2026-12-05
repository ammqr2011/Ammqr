#!/usr/bin/env python3
"""
tools/capture-showcase/capture.py

Boots the REAL compiled `ammqr-kernel` (x86_64 UEFI via OVMF + Limine) in QEMU
at true 1920x1080 32bpp GOP resolution, cycles deterministically through all 8
live Ammqr OS 1.0 showcase scenes via hardware UART/QMP, dumps raw UEFI GOP
framebuffers via QEMU QMP `screendump`, validates resolution & pixel variance
(zero blank/black/duplicate frames), and exports lossless `.png` + web-ready `.webp`!
"""

import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = Path(__file__).resolve().parent / "output"
SCENES = [
    (1, "01-desktop-fluent"),
    (2, "02-installer-disk"),
    (3, "03-oobe-personalize"),
    (4, "04-terminal-ssh-split"),
    (5, "05-files-miller-sftp"),
    (6, "06-atlas-live-web"),
    (7, "07-settings-ecosystem"),
    (8, "08-compatibility-apps"),
]


def find_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def find_qemu() -> str:
    for cand in [r"C:\Program Files\qemu\qemu-system-x86_64.exe", "qemu-system-x86_64"]:
        if os.path.exists(cand) or shutil.which(cand):
            return cand
    raise FileNotFoundError("qemu-system-x86_64 not found")


def find_edk2() -> str:
    for cand in [
        r"C:\Program Files\qemu\share\edk2-x86_64-code.fd",
        "/usr/share/qemu/edk2-x86_64-code.fd",
        "/usr/share/OVMF/OVMF_CODE.fd",
    ]:
        if os.path.exists(cand):
            return cand
    raise FileNotFoundError("edk2-x86_64-code.fd not found")


def parse_ppm_metrics(ppm_path: Path) -> tuple[int, int, float, bytes]:
    raw = ppm_path.read_bytes()
    idx = 0
    tokens = []
    while len(tokens) < 4:
        while idx < len(raw) and raw[idx] in b" \t\r\n":
            idx += 1
        if raw[idx] == ord("#"):
            while idx < len(raw) and raw[idx] != ord("\n"):
                idx += 1
            continue
        start = idx
        while idx < len(raw) and raw[idx] not in b" \t\r\n":
            idx += 1
        tokens.append(raw[start:idx].decode("ascii"))
    assert tokens[0] == "P6", f"Expected P6 PPM, got {tokens[0]}"
    w, h, maxv = int(tokens[1]), int(tokens[2]), int(tokens[3])
    assert maxv == 255
    idx += 1  # single whitespace byte after maxval
    pixels = raw[idx : idx + w * h * 3]
    # Sample every 97th byte for fast accurate luminance variance & perceptual hash
    sample = pixels[::97]
    mean = sum(sample) / len(sample)
    var = sum((b - mean) ** 2 for b in sample) / len(sample)
    std_dev = var ** 0.5
    digest_sample = pixels[::4093]
    return w, h, std_dev, digest_sample


class QmpClient:
    def __init__(self, port: int):
        self.sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.sock.settimeout(15.0)
        for _ in range(80):
            try:
                self.sock.connect(("127.0.0.1", port))
                break
            except OSError:
                time.sleep(0.1)
        self._buf = b""
        greeting = self._recv_json()
        assert "QMP" in greeting, f"Unexpected QMP greeting: {greeting}"
        self.cmd("qmp_capabilities")

    def _recv_json(self) -> dict:
        while b"\n" not in self._buf:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise EOFError("QMP closed")
            self._buf += chunk
        line, self._buf = self._buf.split(b"\n", 1)
        return json.loads(line.decode("utf-8"))

    def cmd(self, execute: str, arguments: dict | None = None) -> dict:
        payload = {"execute": execute}
        if arguments:
            payload["arguments"] = arguments
        self.sock.sendall((json.dumps(payload) + "\n").encode("utf-8"))
        while True:
            msg = self._recv_json()
            if "return" in msg or "error" in msg:
                if "error" in msg:
                    raise RuntimeError(f"QMP error for {execute}: {msg}")
                return msg

    def close(self):
        try:
            self.cmd("quit")
        except Exception:
            pass
        try:
            self.sock.close()
        except Exception:
            pass


def stage_showcase_esp(kernel_elf: Path) -> Path:
    esp = ROOT / "target" / "esp-showcase" / "x86_64"
    efi_boot = esp / "EFI" / "BOOT"
    boot_dir = esp / "boot"
    limine_dir = boot_dir / "limine"
    efi_boot.mkdir(parents=True, exist_ok=True)
    limine_dir.mkdir(parents=True, exist_ok=True)

    limine_efi = ROOT / "target" / "limine" / "BOOTX64.EFI"
    assert limine_efi.exists(), f"Missing {limine_efi} — run xtask once first"
    shutil.copy2(limine_efi, efi_boot / "BOOTX64.EFI")
    shutil.copy2(kernel_elf, boot_dir / "ammqr-kernel")

    conf = (
        "timeout: 0\n"
        "serial: yes\n"
        "interface_resolution: 1920x1080\n\n"
        "/Ammqr OS 1.0 Showcase\n"
        "    protocol: limine\n"
        "    path: boot():/boot/ammqr-kernel\n"
        "    resolution: 1920x1080x32\n"
        "    cmdline: ammqr.mode=desktop desktop-showcase\n"
    )
    (limine_dir / "limine.conf").write_text(conf, encoding="utf-8")
    (esp / "limine.conf").write_text(conf, encoding="utf-8")
    return esp


def wait_for_serial_marker(ser: socket.socket, acc: bytearray, marker: bytes, timeout_s: float = 60.0):
    deadline = time.time() + timeout_s
    ser.settimeout(0.25)
    while time.time() < deadline:
        if marker in acc:
            return
        try:
            chunk = ser.recv(4096)
            if chunk:
                acc.extend(chunk)
                if marker in acc:
                    return
        except socket.timeout:
            continue
    tail = acc[-2000:].decode("utf-8", errors="replace")
    raise TimeoutError(f"Timeout waiting for {marker!r}.\nSerial tail:\n{tail}")


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    kernel_elf = ROOT / "kernel" / "target" / "x86_64-unknown-none" / "release" / "ammqr-kernel"
    if not kernel_elf.exists() or "--rebuild" in sys.argv:
        print("[capture] Building release x86_64 kernel...")
        subprocess.run(
            ["cargo", "+nightly", "build", "--release", "--target", "x86_64-unknown-none"],
            cwd=str(ROOT / "kernel"),
            check=True,
        )

    esp = stage_showcase_esp(kernel_elf)
    disk = ROOT / "target" / "alchemy-rootfs-x86_64.img"
    if not disk.exists():
        disk = ROOT / "target" / "ammqr-test-disk-x86_64.img"
    disk24 = ROOT / "target" / "ammqr-persistent-24g-x86_64.qcow2"
    assert disk.exists() and disk24.exists(), "Missing VirtIO disks in target/"

    qmp_port = find_free_port()
    ser_port = find_free_port()
    qemu = find_qemu()
    edk2 = find_edk2()

    cmd = [
        qemu,
        "-M", "q35",
        "-cpu", "qemu64,+pcid,+invpcid,+smep,+smap,+umip",
        "-m", "512M",
        "-smp", "2",
        "-display", "none",
        "-device", "VGA,edid=on,xres=1920,yres=1080,vgamem_mb=32",
        "-drive", f"if=pflash,format=raw,readonly=on,file={edk2}",
        "-drive", f"format=raw,file=fat:rw:{esp.as_posix()}",
        "-drive", f"file={disk.as_posix()},if=none,id=blk0,format=raw",
        "-device", "virtio-blk-pci,drive=blk0",
        "-drive", f"file={disk24.as_posix()},if=none,id=blk1,format=qcow2",
        "-device", "virtio-blk-pci,drive=blk1",
        "-netdev", "user,id=net0",
        "-device", "virtio-net-pci,netdev=net0",
        "-serial", f"tcp:127.0.0.1:{ser_port},server,nowait",
        "-qmp", f"tcp:127.0.0.1:{qmp_port},server,nowait",
        "-no-reboot",
    ]

    print(f"[capture] Booting real Ammqr OS 1.0 in QEMU (1920x1080 GOP, QMP={qmp_port}, SER={ser_port})...")
    proc = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    ser = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    qmp = None
    try:
        for _ in range(80):
            try:
                ser.connect(("127.0.0.1", ser_port))
                break
            except OSError:
                time.sleep(0.1)
        qmp = QmpClient(qmp_port)
        acc = bytearray()
        wait_for_serial_marker(ser, acc, b"AMMQR_SHOWCASE_SCENE_1_READY", timeout_s=75.0)
        print("[capture] Bare-metal kernel booted and painted Scene 1! Starting 8-scene capture...")

        prev_digests = {}
        report = []
        for idx, name in SCENES:
            marker = f"AMMQR_SHOWCASE_SCENE_{idx}_READY".encode("ascii")
            if idx > 1:
                ser.sendall(str(idx).encode("ascii"))
                wait_for_serial_marker(ser, acc, marker, timeout_s=20.0)
            time.sleep(0.18)  # allow final scanline flush
            ppm_path = OUT_DIR / f"{name}.ppm"
            png_path = OUT_DIR / f"{name}.png"
            webp_path = OUT_DIR / f"{name}.webp"
            qmp.cmd("screendump", {"filename": str(ppm_path).replace("\\", "/")})
            time.sleep(0.12)
            w, h, std_dev, sample = parse_ppm_metrics(ppm_path)
            assert (w, h) == (1920, 1080), f"{name}: expected 1920x1080, got {w}x{h}!"
            assert std_dev > 14.0, f"{name}: blank/flat frame detected (std_dev={std_dev:.2f})!"
            for prev_name, prev_sample in prev_digests.items():
                diff_cnt = sum(1 for a, b in zip(sample, prev_sample) if abs(a - b) > 4)
                assert diff_cnt > len(sample) * 0.05, f"{name} looks identical to {prev_name}!"
            prev_digests[name] = sample

            # Export lossless PNG & high-quality WebP
            subprocess.run(
                ["ffmpeg", "-y", "-loglevel", "error", "-i", str(ppm_path), str(png_path)],
                check=True,
            )
            subprocess.run(
                [
                    "ffmpeg", "-y", "-loglevel", "error",
                    "-i", str(png_path),
                    "-c:v", "libwebp", "-quality", "92", "-compression_level", "6",
                    str(webp_path),
                ],
                check=True,
            )
            ppm_path.unlink(missing_ok=True)
            info = {
                "scene": idx,
                "name": name,
                "resolution": f"{w}x{h}",
                "std_dev": round(std_dev, 2),
                "png_bytes": png_path.stat().st_size,
                "webp_bytes": webp_path.stat().st_size,
            }
            report.append(info)
            print(
                f"  [OK] {name}: {w}x{h} | std_dev={std_dev:.2f} | "
                f"PNG={info['png_bytes']//1024} KB | WebP={info['webp_bytes']//1024} KB"
            )

        (OUT_DIR / "manifest.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
        print(f"\n[capture] SUCCESS: All 8 real 1920x1080 QEMU screenshots saved in {OUT_DIR}")
    finally:
        if qmp is not None:
            qmp.close()
        try:
            ser.close()
        except Exception:
            pass
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=5)


if __name__ == "__main__":
    main()
