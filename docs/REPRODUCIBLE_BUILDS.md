# Reproducible Builds & Zero-Telemetry Audit — Ammqr OS v1.0.0

## 1. Deterministic Reproducible Builds (`SOURCE_DATE_EPOCH`)
```bash
export SOURCE_DATE_EPOCH=1764460800
export RUSTFLAGS="--remap-path-prefix=$PWD=/ammqr"
cargo run -p xtask -- release
sha256sum target/release-artifacts/releases/ammqr-v1-x86_64.iso
sha256sum target/release-artifacts/releases/ammqr-v1-arm64.iso
```
- Rust toolchain version is pinned in `rust-toolchain.toml`.
- Dependencies are pinned in `Cargo.lock` and `web-ammqr-org/package-lock.json`.
- Pure-Rust ISO-9660 directory recording dates and Primary Volume Descriptor (PVD) creation/modification timestamps in `xtask/src/iso.rs` honor `SOURCE_DATE_EPOCH` deterministically.
- End users can verify downloaded `.iso` / `.aqp` SHA-256 checksums locally with `sha256sum`, `orb-alchemy verify`, or the 100% client-side WebCrypto verifier on `ammqr.org/download`.

## 2. Zero-Telemetry Network Audit
- **`ammqr.org` Web Platform:** Self-hosts all `.woff2` fonts under `/fonts/` — **0 bytes** sent to `fonts.googleapis.com`, `fonts.gstatic.com`, Google Analytics, or any third-party tracker. Verified automatically on every run of `npm test` (`web-ammqr-org/tests/server.test.mjs`) and GitHub Actions CI.
- **Ammqr OS Idle Boot Audit:**
  - Packet capture verification during an idle desktop session shows **0 unsolicited outbound packets** (`0 B` background beacons).
  - Network traffic occurs strictly upon explicit user action (`curl`, `ping`, `orb`, `ota check`, or explicit opt-in toggles).
