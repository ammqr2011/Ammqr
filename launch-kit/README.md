# Ammqr OS v1.0 "Hyper-Native" — Global Launch Kit

Welcome to the official launch media and press kit for **Ammqr OS v1.0 "Hyper-Native"** — a from-scratch, zero-telemetry, multi-architecture (`x86_64` + `ARM64`) Rust operating system.

- **Live Browser Demo (Zero Install):** https://ammqr.org/try
- **Official Orb App Store:** https://ammqr.org/store
- **5-Minute SDK & Docs:** https://ammqr.org/docs
- **Bare-Metal UEFI ISOs:** https://ammqr.org/download
- **1-Line Portable SDK:** `curl -fsSL https://ammqr.org/install-sdk.sh | sh`

## Included Media Assets (Captured Live from Real QEMU Hardware Emulation)

| Asset | Spec | Usage |
|---|---|---|
| `ammqr-v1-trailer.mp4` | 1920×1080, 60 FPS, H.264 + 48 kHz Stereo Synth Soundtrack | YouTube, X/Twitter, Product Hunt, `ammqr.org` Hero |
| `demo.webm` | 1280×720, VP9 Web-Optimized | Web fallback, Fediverse, Blog embeds |
| `demo.gif` | 960×540, Palette-Optimized GIF | GitHub `README.md`, Reddit inline preview |
| `produce_trailer.py` | Fully automated QEMU + QMP `screendump` + Python DSP + `ffmpeg` pipeline | Reproducible video generation from `ammqr-x86_64.iso` |

## Launch Copy & Community Threads

- **[SHOW_HN.md](SHOW_HN.md)** — Hacker News *Show HN* technical launch post + founder's first comment
- **[REDDIT_OSDEV_RUST.md](REDDIT_OSDEV_RUST.md)** — `r/osdev` and `r/rust` deep-dive architecture post
- **[X_THREAD.md](X_THREAD.md)** — 7-tweet high-impact X / Twitter launch thread with media cues

## Quick Reproduction

```bash
# Build release ISOs + Ed25519-signed .aqp packages
cargo xtask iso --release

# Regenerate the 1080p 60 FPS launch trailer, WebM, and GIF directly from QEMU
python launch-kit/produce_trailer.py
```
