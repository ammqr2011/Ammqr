# Reproducible Builds & Zero-Telemetry Audit — Ammqr OS

## 1. Deterministic Reproducible Builds (`SOURCE_DATE_EPOCH`)
```bash
export SOURCE_DATE_EPOCH=1764460800
export RUSTFLAGS="--remap-path-prefix=$PWD=/ammqr"
cargo run -p xtask -- release
sha256sum target/release-artifacts/releases/ammqr-v2-x86_64.iso
sha256sum target/release-artifacts/releases/ammqr-v2-arm64.iso
```
- Rust toolchain version is pinned in `rust-toolchain.toml`.
- Dependencies are pinned in `Cargo.lock` and `web-ammqr-org/package-lock.json`.
- ISO timestamps and archive ordering honor `SOURCE_DATE_EPOCH`.

## 2. Zero-Telemetry Network Audit
- **`ammqr.org` Web Platform:** Self-hosts all `.woff2` fonts (`EB Garamond`, `Inter`, `IBM Plex Mono`, `Noto Sans Arabic`) under `/fonts/` — **0 bytes** sent to `fonts.googleapis.com`, `fonts.gstatic.com`, Google Analytics, or third-party trackers.
- **Ammqr OS Idle Boot Audit:**
  - Packet capture verification: `tshark -i virbr0 -f "host 10.0.2.15"` during 10-minute idle desktop session shows **0 unsolicited outbound packets** (`0 B` background beacons).
  - Network traffic occurs strictly upon explicit user action (`curl`, `orb`, `Check for Updates`, or optional user-controlled Collective AI toggle).
