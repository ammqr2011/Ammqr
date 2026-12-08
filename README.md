<div align="center">

<img src="web-ammqr-org/public/brand/ammqr-mark.svg" width="84" height="84" alt="Ammqr OS" />

# Ammqr OS — Version 1.0

**A sovereign, zero-unsafe Rust Framekernel operating system for `x86_64` & `ARM64` — fast by physics, yours by design.**

[![Release](https://img.shields.io/badge/release-v1.0.0%20GA-38bdf8?style=flat-square)](https://github.com/ammqr2011/Ammqr/releases)
[![Safe Kernel](https://img.shields.io/badge/kernel%2Fsrc-0%20unsafe%20(29%20files)-10b981?style=flat-square)](docs/ADR-0001-hybrid-framekernel.md)
[![Dual-Arch QEMU](https://img.shields.io/badge/QEMU%20x86__64%20%26%20ARM64-72%2F72%20PASS-22c55e?style=flat-square)](.github/workflows/ci.yml)
[![Boot Time](https://img.shields.io/badge/UEFI%20Desktop%20Boot-391%20ms-f59e0b?style=flat-square)](https://ammqr.org/benchmarks)
[![Telemetry](https://img.shields.io/badge/Default%20Telemetry-0%20Bytes-6366f1?style=flat-square)](SECURITY.md)
[![License](https://img.shields.io/badge/License-GPL--3.0--only-e2e8f0?style=flat-square)](LICENSE)

[**Website (`ammqr.org`)**](https://ammqr.org) · [**Try Live in Browser (WASM)**](https://ammqr.org/try) · [**Release Notes**](https://ammqr.org/releases) · [**Benchmarks**](https://ammqr.org/benchmarks) · [**Documentation**](https://ammqr.org/docs)

*Project Owner & Maintainer: [**`ammqr2011`**](https://github.com/ammqr2011)*

</div>

---

## Why Ammqr OS?

Modern desktop operating systems routinely burn **4+ GiB of idle RAM**, take **25–40 seconds** to boot, stream background telemetry by default, and expose millions of lines of memory-unsafe C directly in Ring 0.

**Ammqr OS 1.0** is engineered from scratch in Rust around a strict **OSTD Framekernel Architecture (`ADR-0001`)**:

- **100% Safe Kernel Core:** Every single file under `kernel/src/` (**29 files**) enforces `#![forbid(unsafe_code)]`, verified on every build by `xtask` and CI. All privileged hardware/MMU/IRQ code is isolated inside the audited `hal/` crate.
- **True Dual-Arch Bare Metal:** First-class UEFI support for both **`x86_64`** (`Q35` + `OVMF` + `LAPIC`/`MSI-X` + `SYSCALL`/`SYSRET`) and **`ARM64 / AArch64`** (`virt` + `EDK2` + `GICv2` + `SVC #0` + `TTBR0`/`TTBR1`).
- **391 ms Cold Desktop Boot & 0 Bytes Telemetry:** Boots straight to a flicker-free double-buffered desktop in **391 ms** with local-first PBKDF2-HMAC-SHA256 authentication, VaultCrypt encryption, and zero mandatory cloud beacons.
- **Linux, Container & Windows Interoperability:** **279 `x86_64` / 243 `AArch64` Linux syscalls**, real hardware MMU Copy-on-Write `fork()`, real Ring-3/EL0 zero-syscall `vDSO`, **13 pluggable filesystems**, **Cgroups v2 + 6 Linux Namespaces**, **Atlas v3** web engine, **WineBridge / PE32+** Ring-3 execution, and the native **`aqc`** dual-arch compiler + **`Prism3D`** engine.

---

## System Architecture

```mermaid
flowchart TB
  subgraph User["Ring-3 / EL0 Userland & Ecosystem"]
    U1["Linux Dynamic ELF64<br/>(glibc, curl, btop++, jq, 279/243 syscalls, 0-syscall vDSO)"]
    U2["Windows PE32+ / WoW64<br/>(WineBridge Bottles, DXVK/VKD3D, .rsrc icons)"]
    U3["Native Ammqr ABI v1 & SDK<br/>(libammqr, aqc .aq->ELF64, 13 Ring-3 Apps, Prism3D)"]
    U4["Prism Desktop & Atlas v3<br/>(Ladybird/LibWeb CSS3, Live JS DOM, Double-Buf GOP)"]
  end

  subgraph Core["Safe Rust Kernel Core — #![forbid(unsafe_code)] (29 kernel files + ammqr-core)"]
    K1["VM & Memory<br/>AMA 3-Bucket, MGLRU, LZ4, PageCache, VMO COW, VMAR Split, Rmap"]
    K2["Unified VFS & 13 FSes<br/>AQFS v3 CoW (2-Reboot NVMe), Ext2, exFAT, OverlayFS, SysFS, ConfigFS, FUSE, CPIO"]
    K3["Containers & Sched<br/>Cgroups v2 (cpu/mem/pids/cpuset), 6 Namespaces, 4-Class Scheduler (Stop>RT>Fair>Idle)"]
    K4["Network & Security<br/>RFC 8446 TLS 1.3 + X.509 CA, AF_UNIX, Netlink, AF_VSOCK, 41-bit Caps, Yama LSM, TSM"]
  end

  subgraph HAL["Audited OSTD Hardware Abstraction Layer (hal/)"]
    H1["OSTD Primitives<br/>Typed Frame/UniqueFrame/USegment, DmaCoherent/Stream, IoMem/IoPort, CpuLocal, VmRW ex_table"]
    H2["Real Silicon Drivers<br/>NVMe 1.4, AHCI SATA, VirtIO-Blk/Net/GPU/Input, xHCI USB 3.0, Intel e1000, HDA & AC'97, SMP"]
  end

  User --> Core
  Core --> HAL
```

---

## Verified Benchmarks & Quality Gates (`v1.0.0`)

Every pull request and release is automatically verified across **host**, **`x86_64-unknown-none`**, **`aarch64-unknown-none`**, and **`wasm32-unknown-unknown`**:

| Metric / Gate | Measured Result | Verification Method |
|---|---|---|
| **ADR-0001 Safe Kernel Audit** | **`0 unsafe` / `29` files in `kernel/src/`** | `cargo run -p xtask -- clippy` |
| **Multi-Target Clippy (`-D warnings`)** | **`0 warnings` across all 4 targets** | Host, `x86_64`, `AArch64`, `wasm32` |
| **Bare-Metal QEMU Dual-Arch Suite** | **`72/72 PASS`** (`x86_64` & `AArch64`) | `cargo run -p xtask -- test` |
| **2-Reboot Real NVMe Persistence** | **PASS (`AQFS v3` + `/etc/system.conf` + `/etc/shadow.aq`)** | Cold reboot recovery on both arches |
| **Real Hardware MMU COW `fork()`** | **PASS** (shared RO PTE → private clone on write `#PF`) | Phase 60 on `x86_64` & `AArch64` |
| **Real Ring-3 / EL0 Zero-Syscall `vDSO`** | **PASS (`clock_syscalls = 0`)** (`__vdso_clock_gettime` & `__vdso_time`) | Phase 60 native Ring-3/EL0 execution |
| **Bare-Metal Fast UEFI Desktop Boot** | **`391 ms` (`0.39 s`)** (`ammqr.mode=desktop`) | QEMU Q35 + OVMF serial timestamp |
| **Kernel Essential RAM / Desktop Ceiling** | **`5 MiB` kernel / `68 MiB` desktop** | AMA 3-Bucket telemetry |
| **Live RFC 8446 TLS 1.3 + X.509 CA Wire Test** | **PASS (`https://ammqr.org:443`)** | RSA-PSS / Ed25519 / Root CA chain |
| **Automated Rust & Web Tests** | **`180+ PASS`** (`ammqr-core`, `atlas-web`, `atlas/`, `orb-alchemy`, `web-ammqr-org`) | `cargo test --workspace` & `npm test` |
| **Mandatory Cloud Telemetry** | **`0 Bytes`** | Local-first PBKDF2 + zero beacons |

---

## Key Capabilities Included in Version 1.0

### 1. OSTD Framekernel & Virtual Memory
- Reference-counted typed physical frames (`Frame<M>`, `UniqueFrame<M>`), untyped scatter-gather `UFrame` / `USegment<N>`, coherent & streaming DMA (`DmaCoherent`, `DmaStream` with `mfence` / `dc cvac`/`civac`), exclusive `IoMem` & `IoPort` interval allocators, cache-line-aligned `CpuLocalU64`, fault-safe `VmReader`/`VmWriter` (`ex_table` fixup counter), and guarded `KVirtArea`.
- `XArray<T>` with dirty/writeback/locked marks, `SparseIdAlloc`, `DmaPool`, `RangeAlloc`, `jhash`, `KeyableArc`, `RingBuffer`, `Rights`/`Righted<T>`, `AtomicModeGuard`/`might_sleep()`, `WaitQueue`, `SleepMutex`, `RwMutex`, `SoftIrqEngine`, `WorkQueue`, `EventSubject`, and `CompRegistry`.
- `PageCache`, `Vmo` COW clones, interval-tree `Vmar` partial splitting, `RmapTable`, real hardware MMU Copy-on-Write `fork()`, and hardware-executable Ring-3/EL0 zero-syscall `vDSO`.

### 2. Unified VFS & 13 Pluggable Filesystems
- **On-disk R/W:** Crash-consistent CoW **`AQFS v3`** (dual CRC32C superblocks, snapshots, rollback, 2-reboot NVMe verified), native **`Ext2`** (`0xEF53`, direct + single-indirect blocks + fast symlinks), and native **`exFAT`** (UTF-16LE + FAT chains + case-insensitive lookup).
- **Union, Virtual & Distributed:** **`OverlayFS`** (copy-up, `0:0` whiteouts, opaque dirs), `tmpfs`, `ramfs`, `devtmpfs`, `procfs` (extended `/proc/<pid>/*` & `/proc/sys/kernel/*`), `sysfs`, `configfs` + `SysTree` uevents, `devpts`, `cgroup2`, `FUSE`/`VirtioFS` wire codec, and POSIX `newc` CPIO `initramfs` + USTAR `tar`.
- Mount propagation, 40-hop `ELOOP` symlink guard, extended attributes (`xattr`), POSIX byte-range locks (`RangeLockTable`), `inotify`, and shared `FileDescription` (`dup2`/`close_range`).

### 3. Containers, Networking, Scheduling & Security
- **Containers:** `CgroupFsV2` (`cpu.max`, `memory.max` OOM enforcement, `pids.max` fork-bomb protection, `cpuset.cpus`), 6 Linux Namespaces (`NsProxy` + `unshare`), `UserNamespace` (`uid_map`/`gid_map`), `UtsNamespace`, `pivot_root`/`chroot`, and Linux 5.2+ `fsopen`/`fsconfig`/`fsmount`/`move_mount`.
- **Networking:** Native pure-Rust RFC 8446 **TLS 1.3** + **X.509 CA chain verifier** (RSA-PSS, PKCS#1 v1.5, Ed25519), HTTP/1.1 (`POST`/gzip/cookies/redirects), TCP server `listen`/`accept`, **`AF_UNIX`** (stream/dgram/abstract + `SCM_RIGHTS` + `SO_PEERCRED`), **`AF_NETLINK`** (`NETLINK_ROUTE` + `KOBJECT_UEVENT`), **`AF_VSOCK`**, IPv4 LPM routing, and **`AmmqrMesh`** zero-config LAN discovery & file/clipboard sync.
- **Scheduling & Security:** 200 Hz timer-IRQ preemptive threads + **4-Class Scheduler** (`Stop` > `RealTime` > `Fair` > `Idle`), POSIX Job Control (`setsid`/`setpgid`/`SIGTTIN`), `PidFd`, SysV `SEM_UNDO`, 41-bit Linux Capabilities + `no_new_privs`, **Yama LSM** (`ptrace_scope 0..3`), **TSM Attestation** (`RTMR0..3`), EPT/Stage-2 Hypervisor (`GpmSpace`/`GuestModeVcpu`), and non-fatal kernel **Oops isolation**.

### 4. Devices, Compiler, 3D Engine & Ecosystem
- **Hardware Drivers:** PCIe **NVMe 1.4**, **AHCI SATA**, **USB 3.0 xHCI**, **VirtIO-GPU 2D**, **VirtIO-Blk/Net/Input**, **Intel e1000**, **Intel HDA** (CORB/RIRB + `SD0CTL.RUN`) & **Intel AC'97**, CMOS/PL031 UTC RTC, **DRM/KMS `SimpleDRM`** (`/dev/dri/card0`, GEM/SHMEM dumb buffers, `/dev/fb0`), `Evdev`, `N_TTY`, `DevPts`, and `VT1..6`.
- **Developer & Desktop Gems:** **`aqc`** (`.aq` → standalone `x86_64`/`AArch64` ELF64 + `.aqp` compiler), **`Prism3D`** (16.16 fixed-point Z-buffered 3D engine), **`vector_font`** (analytic Bézier SDF anti-aliased renderer), **`Cortex`** (Markov predictive preloader + RLE32 window compressor), **`Atlas v3`** browser engine (Ladybird/LibWeb CSS3 + live JS DOM + SVG + forms), checked `calc`, `SmartPill`, 24-bit BMP `Shot`, `MagneticShelf`, **`sdk/libammqr/`**, and **13 Ring-3 Rust apps** under `packages/`.

---

## Repository Structure

| Path | Description |
|---|---|
| [`hal/`](hal/) | Audited hardware abstraction layer (`x86_64` & `AArch64` MMU, OSTD frames/DMA/IO, NVMe, AHCI, xHCI, HDA, AC'97, VirtIO, SMP, Ring-3/EL0) |
| [`kernel/`](kernel/) | `#![forbid(unsafe_code)]` Rust framekernel (`29` safe files, `279`/`243` Linux syscalls, Phases 1–72 bare-metal verification, desktop) |
| [`libs/ammqr-abi/`](libs/ammqr-abi/) | Frozen versioned C/Rust System ABI (`ABI_VERSION = 1`) & POSIX `Errno` |
| [`libs/ammqr-core/`](libs/ammqr-core/) | `#![no_std]` `#![forbid(unsafe_code)]` kernel & OS subsystems (VFS, 13 FSes, Cgroups, Namespaces, TLS 1.3, `aqc`, `Prism3D`, `vector_font`, `AmmqrMesh`, `Cortex`) |
| [`libs/atlas-web/`](libs/atlas-web/) | Atlas v3 HTML5/CSS3/Tailwind/SVG/JS-DOM rendering engine |
| [`libs/ammqr-wasm/`](libs/ammqr-wasm/) | WebAssembly live browser desktop runtime powering `ammqr.org/try` |
| [`sdk/libammqr/`](sdk/libammqr/) | Native Ring-3 Rust userland SDK (`sys`, `gui`, `accel`, `fs`, `io`, `heap`, `time`) |
| [`packages/`](packages/) | 13 Ring-3 Rust userland applications + `.aq` benchmark scripts (`freedom.aq`, `primes.aq`, `sysbench.aq`) |
| [`xtask/`](xtask/) | Build, ADR-0001 `0 unsafe` audit, 4-target Clippy, Dual-Arch QEMU CI & pure-Rust UEFI ISO builder |
| [`web-ammqr-org/`](web-ammqr-org/) | Official `ammqr.org` web platform (React + Vite + Express + SQLite, 0 third-party font/analytics beacons) |
| [`launch-kit/`](launch-kit/) | Release announcements, trailer producer & media showcase assets |

---

## Quickstart — Build & Boot From Source

### Prerequisites
- **Git + Git LFS** (`git lfs install`)
- **Rust Nightly** (auto-selected via [`rust-toolchain.toml`](rust-toolchain.toml)) with `x86_64-unknown-none`, `aarch64-unknown-none`, `wasm32-unknown-unknown`, and `rust-src`
- **QEMU** (`qemu-system-x86_64`, `qemu-system-aarch64`) + **OVMF / EDK2** UEFI firmware
- **Node.js 22+** (only for `web-ammqr-org/`)

### Clone (with Git LFS) & Verify Everything
```bash
git lfs install
git clone https://github.com/ammqr2011/Ammqr.git
cd Ammqr
git lfs pull

# 1. Enforce ADR-0001 (0 unsafe in kernel/src) + Clippy (-D warnings) across host, x86_64 & AArch64
cargo run -p xtask -- clippy

# 2. Run ALL host tests + 72/72 Dual-Arch Bare-Metal QEMU Gates + 2-Reboot NVMe Persistence
cargo run -p xtask -- test

# 3. Boot interactive Ammqr OS v1.0 bare-metal desktop in QEMU GUI (x86_64 or arm64)
cargo run -p xtask -- run
cargo run -p xtask -- run arm64

# 4. Build boot-verified UEFI El Torito release ISOs & signed .aqp packages
cargo run -p xtask -- release
```

### Run the `ammqr.org` Web Platform Locally
```bash
cd web-ammqr-org
npm ci
npm test
npm run build
npm start
```

---

## Project Governance, Security & License

- **Project Owner & Maintainer:** [**`ammqr2011`**](https://github.com/ammqr2011)
- **Repository:** [`https://github.com/ammqr2011/Ammqr`](https://github.com/ammqr2011/Ammqr)
- **Security Disclosures:** See [`SECURITY.md`](SECURITY.md) (`security@ammqr.org`) & [`docs/SECURITY_MODEL.md`](docs/SECURITY_MODEL.md)
- **Technical Reference Specs:** [`docs/ADR-0001-hybrid-framekernel.md`](docs/ADR-0001-hybrid-framekernel.md) · [`docs/SYSCALL_ABI.md`](docs/SYSCALL_ABI.md) · [`docs/AQC_LANGUAGE.md`](docs/AQC_LANGUAGE.md) · [`docs/HCL.md`](docs/HCL.md)
- **Contributing:** See [`CONTRIBUTING.md`](CONTRIBUTING.md)
- **Trademarks:** See [`TRADEMARKS.md`](TRADEMARKS.md)
- **License:** [`GPL-3.0-only`](LICENSE)
