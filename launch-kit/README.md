# Ammqr OS v1.0.0 — Global Launch Kit

Welcome to the official launch media and press kit for **Ammqr OS v1.0.0** (maintained by [**`ammqr2011`**](https://github.com/ammqr2011)) — a from-scratch, zero-telemetry, zero-unsafe-kernel, dual-architecture (`x86_64` + `ARM64`) Rust operating system.

- **GitHub Source Repository (Git LFS):** https://github.com/ammqr2011/Ammqr
- **Live Browser Demo (Zero Install WASM):** https://ammqr.org/try
- **Official Release Notes & Changelog:** https://ammqr.org/releases
- **Official Signed App Store (`.aqp` v2):** https://ammqr.org/store
- **Engineering Docs (Books I–V):** https://ammqr.org/docs
- **Bare-Metal UEFI ISOs + WebCrypto Verifier:** https://ammqr.org/download
- **Transparent Benchmarks (72/72 QEMU Gates):** https://ammqr.org/benchmarks

## Included Media Assets (Captured Live from Real QEMU Hardware Emulation)

| Asset | Spec | Usage |
|---|---|---|
| `ammqr-v1-trailer.mp4` | 1920×1080, 60 FPS, H.264 + 48 kHz Stereo Synth Soundtrack | YouTube, X/Twitter, Product Hunt, `ammqr.org` Hero |
| `demo.webm` | 1280×720, VP9 Web-Optimized | Web fallback, Fediverse, Blog embeds |
| `demo.gif` | 960×540, Palette-Optimized GIF | GitHub `README.md`, Reddit inline preview |
| `produce_trailer.py` | Fully automated QEMU + QMP `screendump` + Python DSP + `ffmpeg` pipeline | Reproducible video generation |

## Launch Copy & Community Threads

- **[SHOW_HN.md](SHOW_HN.md)** — Hacker News *Show HN* technical launch post + founder's first comment
- **[REDDIT_OSDEV_RUST.md](REDDIT_OSDEV_RUST.md)** — `r/osdev` and `r/rust` deep-dive architecture post
- **[X_THREAD.md](X_THREAD.md)** — 7-tweet X / Twitter launch thread with media cues

## Quick Reproduction

```bash
# 1. Clone with Git LFS
git lfs install && git clone https://github.com/ammqr2011/Ammqr.git && cd Ammqr

# 2. Run ADR-0001 zero-unsafe audit, 4-target Clippy & 72/72 Dual-Arch QEMU Gates
cargo run -p xtask -- clippy
cargo run -p xtask -- test

# 3. Build deterministic UEFI El Torito release ISOs & Ed25519-signed .aqp v2 packages
cargo run -p xtask -- release

# 4. Regenerate the 1080p 60 FPS launch trailer, WebM, and GIF directly from QEMU
python launch-kit/produce_trailer.py
```
