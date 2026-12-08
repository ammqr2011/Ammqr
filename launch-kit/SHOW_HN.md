# Show HN Launch Copy

## Title (under 80 chars)
`Show HN: Ammqr OS v1.0 – Zero-unsafe Rust OS (x86_64 + ARM64), live in WASM`

## URL
`https://ammqr.org/try`

---

## Founder's First Comment (Post immediately after submission)

Hi HN!

I've been building **Ammqr OS** from scratch in Rust (no Linux kernel, no BSD, no NT — our own OSTD Framekernel, CoW filesystem, RFC 8446 TLS 1.3 stack, compositor, browser engine, package format, and native compiler) and today **v1.0.0** is open source under **GPL-3.0-only** at **https://github.com/ammqr2011/Ammqr**.

You can try it immediately in your browser with zero download at **https://ammqr.org/try** (real Rust WebAssembly desktop), inspect the full v1.0 release notes at **https://ammqr.org/releases**, or download/build the boot-verified UEFI ISOs (`x86_64` and `ARM64`) from **https://ammqr.org/download** (with a client-side WebCrypto SHA-256 verifier).

### Why build another OS from scratch?
Modern desktop OSes consume 4–8 GiB of RAM at idle streaming background telemetry, sit on tens of millions of lines of memory-unsafe C in Ring 0, and make basic system integrity fragile. I wanted to see how small, fast, and verifiable a complete desktop + developer OS could be when engineered from first principles in safe Rust.

### Key technical highlights in v1.0.0
1. **Strict OSTD Framekernel (`ADR-0001`, `0 unsafe` in `kernel/src/`):** All 29 kernel source files under `kernel/src/` enforce `#![forbid(unsafe_code)]`, audited automatically via `cargo run -p xtask -- clippy`. All privileged hardware/MMU/IRQ `unsafe` code is isolated inside `hal/`.
2. **Real Hardware MMU COW `fork()` & Ring-3/EL0 Zero-Syscall `vDSO`:** Verified live on both `x86_64` and `AArch64` QEMU — shared read-only PTEs clone lazily on write `#PF`, and `__vdso_clock_gettime` / `__vdso_time` run in user space with `clock_syscalls == 0`.
3. **13 Pluggable Filesystems & Containers:** 2-reboot NVMe-persistent CoW **AQFS v3**, native on-disk R/W **Ext2** (indirect blocks + fast symlinks), native **exFAT** (UTF-16LE + FAT chains), **OverlayFS** (copy-up/whiteout/opaque), `SysFS`/`ConfigFS`, `FUSE`/`VirtioFS`, `CPIO`, hierarchical **Cgroups v2**, and **6 Linux Namespaces** with write-once UserNS UID/GID maps.
4. **279 `x86_64` / 243 `AArch64` Linux Syscalls & WineBridge v2:** Unmodified Debian `curl 8.14.1` and `btop++ v1.3.2` run natively in Ring-3/EL0, alongside isolated PE32+ Windows bottles (`Z:\` locked strictly read-only, Ring-0 `.sys` drivers blocked).
5. **Pure-Rust RFC 8446 TLS 1.3 + X.509 CA + Ed25519 Atomic A/B OTA:** Zero-unsafe X25519, ChaCha20-Poly1305, ECDSA P-256, RSA-PSS (SHA-256/384/512), Ed25519, strict Root CA pinning, and atomic Slot A/B updates via `https://ammqr.org/api/v1/ota/manifest`.
6. **Built-in `aqc` Dual-Arch Compiler, `Prism3D` & `Atlas v3`:** Native `.aq` → static `x86_64`/`AArch64` ELF64 compiler (supporting bitwise ops, `&&`/`||`, `for`/`break`/`continue`, `+=/-=`, stack arrays), perspective-correct 16.16 fixed-point `Prism3D`, SDF `vector_font`, and Ladybird-modeled `Atlas v3` web engine.
7. **391 ms Cold UEFI Desktop Boot & 72/72 Dual-Arch QEMU Gates:** Verified automatically via `cargo run -p xtask -- test` across `x86_64` & `AArch64` + 2-Reboot NVMe persistence, with **0 Bytes** default telemetry.

Source & full technical specs (`ADR-0001`, `SYSCALL_ABI.md`, `AQC_LANGUAGE.md`, `SECURITY_MODEL.md`): **https://github.com/ammqr2011/Ammqr** — feedback welcome!
