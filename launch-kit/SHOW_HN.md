# Show HN Launch Copy

## Title (under 80 chars)
`Show HN: Ammqr OS v1.0 – A from-scratch Rust OS (x86_64 + ARM64), live in WASM`

## URL
`https://ammqr.org/try`

---

## Founder's First Comment (Post immediately after submission)

Hi HN!

I've been building **Ammqr OS** from scratch in Rust (no Linux, no BSD, no NT — our own kernel, file system, TCP/IP stack, compositor, package format, and compiler) and today v1.0 "Hyper-Native" is live.

You can try it immediately in your browser with zero download at **https://ammqr.org/try** (real Rust `ammqr-prism` + `ammqr-aqc` compiled to WebAssembly, rendered over WebGL2 with a pre-warmed `ammqr-state.bin` snapshot), or flash the bare-metal UEFI ISOs (`x86_64` and `ARM64`) from **https://ammqr.org/download**.

### Why build another OS from scratch?
Modern desktop OSes eat 4–8 GB of RAM at idle running telemetry and opaque background services, rely on decades of unsafe C, and make everyday tasks (like searching files or rolling back a broken update) fragile. I wanted to see how small, fast, and sovereign a complete desktop + developer OS could be if every layer was designed together from first principles in safe Rust.

### Key technical highlights in v1.0
1. **Framekernel Architecture (`#![deny(unsafe_code)]`)**: All unsafe hardware manipulation (page tables, IDT/GICv2, APIC/ARM generic timer, PCIe, VirtIO) lives inside a tiny audited `kernel/frame` crate. The filesystem, compositor, TCP/IP stack, scheduler, apps, and crypto run in 100% safe Rust.
2. **AQFS (Copy-on-Write FS) + 32-Generation Time Machine + 200 µs Spot Search**: Nothing is overwritten in place. Dual alternating superblocks with FNV-1a checksums guarantee crash consistency; every write creates a browsable snapshot (`Chronos` app / `undo` / `restore ~1`), and a persistent on-disk inverted index answers full-text queries in ~200 µs.
3. **Prism Compositor + Dual-Kawase Frosted Glass + Prism3D**: Damage-tracked 60 FPS compositor using cached window layers, 64-bit SWAR SIMD / NEON Dual-Kawase blur, VirtIO-GPU command queues, Window Snap, 4 virtual Spaces, and a built-in Z-buffered 3D engine (`Prism3D`). Idle desktop uses **< 2% CPU** and **~48 MiB RAM**.
4. **Cortex Zero-Overhead Predictive Prefetcher**: Instead of burning GBs of VRAM on an LLM, Cortex uses a capped 256 KiB Markov-chain + recency engine that only runs during CPU `idle` to pre-warm frequently opened `.aqp` packages/AQFS blocks and RLE32-compress background window layers.
5. **Ed25519 Security Lock, Atomic CoW OTA & Syscall Capability Gate**: Every `.aqp` package and OTA manifest (`https://ammqr.org/api/v1/ota/latest`) is verified in `#![no_std]` with `ed25519-dalek` + SHA-256. Updates stage into a new AQFS CoW generation and auto-rollback if boot health checks fail. Syscalls touching `/home/user`, networking, or audio pass through a macOS-style Frosted Glass permission modal persisted in `/etc/caps.conf` and editable live in `SysTune`.
6. **Linuxulator + Mesh Compute + Portable 5-Minute SDK**: Static Linux x86_64/ARM64 ELF64 binaries run via live syscall translation. You can install the cross-platform `aqc` compiler (WASM-backed, zero Rust toolchain needed on host) in 5 seconds:
   ```sh
   curl -fsSL https://ammqr.org/install-sdk.sh | sh
   ```
7. **Live Orb Store (`https://ammqr.org/store`)**: Ships with 10 official `@ammqr`-signed native x86_64 + ARM64 `.aqp` apps (`HyperCube3D`, `PixelForge`, `WaveDeck`, `NetPulse`, `ArcPack`, `DocView`, `GitLite`, `SysTune`, `DataGrid`, `ChronoTask`) that install directly inside the OS via `orb install <app>` or the graphical `Orb` store.

Everything is **GPL-3.0-only** open source, verified by an automated multi-arch QEMU/QMP test suite (`cargo xtask test`). I'd love feedback on the framekernel boundaries, AQFS CoW design, or the WASM live demo!
