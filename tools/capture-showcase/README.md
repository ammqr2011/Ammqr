# Ammqr OS Automated Real QEMU 1920×1080 Showcase Capture

Boots the real compiled `x86_64` `ammqr-kernel` ELF inside QEMU + EDK2 UEFI + Limine at true `1920×1080x32` GOP resolution, drives all 8 OS scenes (`1..8`) deterministically over hardware UART, dumps the raw UEFI GOP framebuffer via QMP `screendump`, asserts `1920×1080` dimensions, pixel variance (`std_dev > 14.0`), and inter-scene uniqueness, and exports both lossless `.png` and optimized `.webp` screenshots into `output/`.

## Usage
```bash
python tools/capture-showcase/capture.py --rebuild
```
