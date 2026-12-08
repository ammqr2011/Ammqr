# r/osdev & r/rust Deep-Dive Launch Post

## Title
`Ammqr OS v1.0.0: Zero-unsafe Rust OSTD Framekernel OS (x86_64 & ARM64) — Hardware COW fork(), 0-syscall vDSO, 13 FSes, 279/243 Linux syscalls, aqc compiler & 72/72 QEMU gates`

---

## Body

**Ammqr OS v1.0.0** is now open source (`GPL-3.0-only`, maintained by `ammqr2011`) and passes **72/72 Dual-Arch Bare-Metal QEMU Gates** on both `x86_64` (Q35 + OVMF + NVMe) and `AArch64` (virt + EDK2 + NVMe).

- **GitHub Source (Git LFS + CI):** https://github.com/ammqr2011/Ammqr
- **Try Live in Browser (Rust → WASM):** https://ammqr.org/try
- **Release Notes & Serial Proofs:** https://ammqr.org/releases
- **Docs & Reference Specs (Books I–V):** https://ammqr.org/docs
- **UEFI ISOs + Local WebCrypto SHA-256 Verifier:** https://ammqr.org/download

### Architecture Highlights (Why Rust Shines Here)

We enforce a strict **OSTD Hybrid Framekernel** split (`docs/ADR-0001-hybrid-framekernel.md`):
- `hal/` confines 100% of `unsafe` hardware access (`x86_64` 4-level paging with `PWT|PCD` MMIO + SMP TLB shootdown, `AArch64` Break-Before-Make + GICv2/v3 + DTB discovery + PSCI/ACPI S5, NVMe 1.4 4Kn, AHCI, xHCI USB 3.0, VirtIO-GPU/Blk/Net/Input, Intel e1000, HDA & AC'97).
- All **29 files under `kernel/src/`** plus `libs/ammqr-core/`, `libs/ammqr-abi/`, `libs/atlas-web/`, and `atlas/crates/*` enforce **`#![forbid(unsafe_code)]`**, verified by a token-aware audit in `cargo run -p xtask -- clippy`.

### Verified Working Today (`cargo run -p xtask -- test`)

1. **Real Hardware COW `fork()` & Zero-Syscall Ring-3/EL0 `vDSO`:** Genuine page-table RO sharing cloned lazily on `#PF`, plus 2-page ELF64 `vDSO` executing `__vdso_clock_gettime` & `__vdso_time` with `clock_syscalls == 0`.
2. **13 Pluggable Filesystems + Containers:** 2-reboot NVMe-persistent CoW **AQFS v3**, on-disk R/W **Ext2** (indirect blocks + fast symlinks), on-disk R/W **exFAT** (UTF-16LE + FAT chains), **OverlayFS**, `SysFS`/`ConfigFS`, `FUSE`, `CPIO`, hierarchical **Cgroups v2**, and **6 Linux Namespaces** with write-once UserNS UID/GID maps.
3. **279 `x86_64` / 243 `AArch64` Syscalls & Real Upstream Binaries:** `epoll_wait`/`epoll_pwait2`, `readv`/`writev`/`preadv`/`pwritev`, `futex` (`-ETIMEDOUT`), `mremap`, `kill`/`tgkill`, `openat2`/`faccessat2`, `AF_UNIX` (`SCM_RIGHTS` + `SO_PEERCRED`), `AF_NETLINK`, `AF_VSOCK` — running unmodified Debian `curl 8.14.1` and `btop++ v1.3.2` in QEMU.
4. **Pure-Rust Crypto & Security (`#![forbid(unsafe_code)]`):** RFC 8446 TLS 1.3 + X.509 CA verifier (ECDSA P-256, RSA-PSS SHA-256/384/512, Ed25519), 41-bit POSIX Capabilities, Yama LSM (`ptrace_scope 0..3`), TSM Attestation (`RTMR0..3`), non-fatal `OopsRecord` isolation, and WineBridge `Z:\` isolation.
5. **Native `aqc` Compiler, `Prism3D` & `sdk/libammqr`:** Compiles `.aq` (bitwise, `&&`/`||`, `for`/`break`/`continue`, `+=/-=`, stack arrays) directly to standalone `x86_64`/`AArch64` ELF64 + `.aqp`, alongside perspective-correct fixed-point `Prism3D`, SDF `vector_font`, and `orb-alchemy inspect|verify|extract`.

Reproduce everything from source in two commands:
```bash
git lfs install && git clone https://github.com/ammqr2011/Ammqr.git && cd Ammqr
cargo run -p xtask -- clippy && cargo run -p xtask -- test
```
Happy to dive deep into the OSTD framekernel boundary, AArch64 Break-Before-Make paging, NVMe 2-reboot persistence, or pure-Rust TLS 1.3!
