# r/osdev & r/rust Deep-Dive Launch Post

## Title
`Ammqr OS v1.0 "Hyper-Native": From-scratch Rust Framekernel OS (x86_64 + ARM64) with CoW FS, 60 FPS Dual-Kawase Compositor, Prism3D, Ed25519 Atomic OTA, Capability Gate & Live WASM Demo`

---

## Body

After months of bare-metal debugging (including hunting down lost PIT interrupts under WHPX and migrating to a PIT-calibrated 1000 Hz Local APIC timer!), **Ammqr OS v1.0 "Hyper-Native"** is ready for the community to poke at, break, and build on.

- **Try it live in your browser (Rust -> WASM + WebGL2):** https://ammqr.org/try
- **Interactive Docs, Syscall ABI & Benchmarks:** https://ammqr.org/docs
- **Official Orb Store (10 dual-arch `.aqp` apps):** https://ammqr.org/store
- **Bare-Metal UEFI ISOs (`x86_64` & `ARM64`):** https://ammqr.org/download

### Architecture Highlights (Why Rust Shines Here)

We adopted a **Framekernel** split:
- `kernel/frame` holds the minimal `unsafe` hardware abstraction layer (4-level paging + W^X, GDT/TSS/IDT, AArch64 EL1 vectors & GICv2, SMP startup, PCIe/VirtIO DMA, `SYSCALL`/`SYSRET` & `SVC #0`).
- `kernel/src`, `aqfs/`, `prism/`, `apps/`, and `sdk-aqc/` enforce **`#![deny(unsafe_code)]`**.

### What's Actually Working & Tested (`cargo xtask test`)

1. **AQFS (Copy-on-Write File System):** Dual alternating atomic superblocks, FNV-1a block verification, 32 on-disk snapshots browsable in `Chronos`, and a persistent inverted index (`Spot`) answering disk-wide searches in **~200 µs**.
2. **Prism Compositor + Prism3D:** Damage-rect dirty tracking, write-combining framebuffer + `rep movsq` blits, VirtIO-GPU command queues, 64-bit SWAR SIMD / NEON 2-pass **Dual-Kawase frosted glass**, Window Snap, 4 virtual Spaces, and a Z-buffered perspective 3D engine (`Prism3D`). Idle desktop sits at **< 2% CPU** and **~48 MiB RAM**.
3. **Cortex Micro-Intelligence (< 256 KiB):** Pure Markov-chain + frequency prefetcher that runs strictly in CPU `idle` to pre-load hot `.aqp` packages & AQFS blocks and RLE32-compress sleeping window layers.
4. **Cryptographic Trust & Sandboxing (`#![no_std]` `ed25519-dalek`):**
   - All `.aqp` packages and `https://ammqr.org/api/v1/ota/latest` manifests are verified against our embedded Ed25519 release root key + SHA-256.
   - **`sys update` / `Update Manager`**: Downloads and stages kernel updates into a new AQFS CoW generation, increments a boot attempt counter, and automatically rolls back to the last healthy generation on boot failure.
   - **Syscall Capability Gate**: Enforces `Network`, `UserFiles` (`/home/user`), `Audio`, and `Screen` permissions with a Frosted Glass modal (`Allow (Y)` / `Deny (N)`), persisted in `/etc/caps.conf` and toggleable live in `SysTune`.
5. **Linuxulator & Mesh Compute:** Translates static Linux x86_64/ARM64 syscalls (`read`, `write`, `openat`, `mmap`, `brk`, `ioctl`, `futex`, `uname`, `clock_gettime`, `exit_group`) natively, plus distributes compute workloads across peers on the local network (`mesh compute`).
6. **Zero-Friction 5-Minute SDK:** Because `ammqr-aqc` compiles cleanly to `wasm32-unknown-unknown`, anyone on Linux or macOS can install the cross-compiler in one line without installing a nightly Rust toolchain:
   ```sh
   curl -fsSL https://ammqr.org/install-sdk.sh | sh
   aqc init myapp && cd myapp
   aqc main.aq --arch x86_64 -o myapp-x86_64.aqp
   aqc main.aq --arch arm64  -o myapp-arm64.aqp
   ```

Happy to answer deep questions about the scheduler, VirtIO-GPU, WHPX APIC calibration, CoW superblock recovery, or `#![no_std]` Ed25519 verification!
