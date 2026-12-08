# Changelog — Ammqr OS

All notable changes to **Ammqr OS** (maintained by [**`ammqr2011`**](https://github.com/ammqr2011)) are documented in this file.
The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

---

## [1.0.0] — Public Open-Source Release (30-Push Hardening Milestone) — 2026-12-08

**First public open-source release of Ammqr OS** at [`https://github.com/ammqr2011/Ammqr`](https://github.com/ammqr2011/Ammqr) — passing **72/72 Dual-Arch Bare-Metal QEMU Gates** (`x86_64` & `AArch64` + 2-Reboot NVMe Persistence) with **`0 unsafe`** across all 29 safe kernel files, **`0` Clippy warnings** across 4 targets, **180+ automated Rust & Web tests**, and **10/10 Tier-1 i18n parity**.

### Added & Hardened — 30-Push `v1.0.0` Engineering Milestone
- **HAL, Memory & Hardware Parity (`hal/`):** `x86_64` MMIO `PWT|PCD` cacheability, `AArch64` Break-Before-Make paging, SMP TLB shootdown & physical frame reclamation, normalized `ESR_EL1` exception decoding, SMP AP security/PCID parity, ARMv8.5 `RNDR`, GICv3 system registers, DTB discovery, ACPI S5 power-off, `x86_64` PCIe ECAM, NVMe 4Kn deadlock & NVM Flush fixes, GOP double-buffer bypass, and HDA/e1000/VirtIO/xHCI upgrades.
- **Kernel Diagnostics, Syscalls, Net & `aqsh` (`kernel/src/`):** Lock-safe `try_lock` `dmesg` ring buffer, structured `OopsRecord` wired to user faults, 5×7 GOP panic card, `epoll_wait`/`epoll_pwait2`, `readv`/`writev`/`preadv`/`pwritev`, `kill`/`tgkill`, `openat2`/`faccessat2`, `unlink`/`rename`, `mremap`, `futex -ETIMEDOUT`, `O_CLOEXEC`/`O_RDONLY`/`O_APPEND`, refcounted sockets, AArch64 16B signal frame alignment, ICMP ping, live `NetStats`, DNS TTLs, TCP `SynReceived`/`WSOPT`/backlog fixes, chunked HTTPS, random salt/nonce `/etc/shadow.aq`, and upgraded `aqsh` (`>>`, `aqc`, `uptime`, `free`, `dmesg`, `lspci`, `ping`, `sysctl`, `sha256`).
- **Core Crypto, LSM, FS, `aqc`, `Prism3D` & Subsystems (`libs/ammqr-core/`):** Pure-Rust ECDSA P-256 & SHA-384/RSA-PSS-384/512 verification, strict CA anchor pinning & TLS 1.3 handshake FSM; `CapSet`/`execve` capability hardening, hierarchical Cgroups v2 & write-once UserNS maps; Ext2/exFAT/OverlayFS/AQFS v3 reliability fixes; `aqc` lexical scoping, `i64::MIN` division guard, bitwise ops, `&&`/`||`, `for`/`break`/`continue`, `+=/-=`, stack arrays; `Prism3D` `i128` rasterizer, perspective-correct `1/z` depth, Sutherland-Hodgman near-plane clipping, `Vec3::normalize` & Turkish/European `vector_font` Unicode glyphs; `amwin`/`atlas_js`/`VMO`/`DRM`/`PTY`/`AF_UNIX`/`AF_VSOCK`/`RR`/`Cortex`/`Mesh`/`USTAR`/`Deflate` fixes + 4 new core test suites (**160/160 `ammqr-core` tests PASS**).
- **Atlas v3, WASM Live Desktop, SDK & CLI:** Nested CSS `var()` resolution, fixed-height `overflow: hidden` & CSS Grid layout fixes, inline JS `.style.display` & HTML5 entities (`atlas-web`); UTF-8 hex panic fix, DOM cycle prevention & persistent SVG cache (`atlas/`); Atlas v3 scrollbar clamp & Reader Mode fixes (`atlas_ui.rs`); unified bidirectional clipboard + Unicode paste, ShellX `cd`/`ls`/`aqc`/`calc`/`>` redirection + rebuilt 1.8 MB Git LFS `ammqr-web-live.wasm`; hardened `sdk/libammqr` (`write_all`, checked heap, UTF-8 GUI, standalone `[workspace]`) and `orb-alchemy` TOML escaping + `inspect`/`verify`/`extract` CLI.
- **Web Platform (`ammqr.org`), CI & Docs:** Closed `/api/v1/atlas/asset` JS/SVG CSP bypass, added API rate limits & `TRUST_PROXY` IP handling, added native `node --test` suite (`11/11 PASS`), completed all **672 missing Tier-1 i18n keys** across 8 languages + fixed `pt-PT`/`pt-BR` normalization, code-split all routes via `React.lazy` (eliminating >500 KB chunk), added `ErrorBoundary`, `NotFound` + genuine HTTP 404, WebCrypto client-side ISO SHA-256 verifier, Benchmarks filter/JSON/Markdown export, global `Ctrl/⌘+K` command palette + `?` shortcuts modal, Docs Book V + hash sync, PWA manifest, cross-platform `xtask` + `SOURCE_DATE_EPOCH` ISO timestamps + token-aware ADR-0001 audit, and dedicated `AQC_LANGUAGE.md`, `SYSCALL_ABI.md`, and `SECURITY_MODEL.md` specs.

### Added — OSTD Framekernel, VM & Real Hardware `vDSO` (Phases 59–60)
- **OSTD HAL Primitives (`hal/`):** Typed reference-counted `Frame<M>` & `UniqueFrame<M>`, untyped `UFrame`/`USegment<N>`, `DmaCoherent` & `DmaStream` (`mfence` / `dc cvac`+`civac`), exclusive interval-checked `IoMem` & `IoPort`, cache-line-padded `CpuLocalU64`, fault-safe `VmReader`/`VmWriter` (`ex_table` fixup counter), and guarded `KVirtArea`.
- **Core Data Structures & Sync (`ammqr-core`):** `XArray<T>` with marks, `SparseIdAlloc`, `DmaPool`, `RangeAlloc`, `RangeCounter`, `jhash`, `KeyableArc`, `RingBuffer`, `Rights`/`Righted<T>`, `AtomicModeGuard`/`might_sleep()`, `WaitQueue`, `SleepMutex`, `RwMutex`, `SoftIrqEngine`, `WorkQueue`, `EventSubject`, and `CompRegistry`.
- **Virtual Memory, Real Hardware COW `fork()` & Ring-3/EL0 Zero-Syscall `vDSO`:** `PageCache`, `Vmo` COW clones, interval-tree `Vmar` splitting, `RmapTable`, `PT_INTERP`/shebang loader, real hardware MMU Copy-on-Write `fork()` PTE sharing & `#PF` cloning, and real hardware Ring-3 (`x86_64`) / EL0 (`AArch64`) zero-syscall `__vdso_clock_gettime` & `__vdso_time`.

### Added — Unified VFS, 13 Filesystems & Containers (Phases 61–64)
- **On-Disk R/W Filesystems:** Native **`Ext2`** (`0xEF53`, direct + single-indirect blocks + fast symlinks + cold remount) and native **`exFAT`** (UTF-16LE + FAT chains + case-insensitive lookup + cold remount), joining 2-reboot NVMe-persistent **`AQFS v3`**.
- **Union, Virtual & Host FSes:** **`OverlayFS`** (copy-up, `0:0` whiteout, opaque dirs), `MountTree` (13 FSes + propagation), 40-hop `ELOOP` symlink guard, `XattrStore`, POSIX `RangeLockTable`, `InotifyHub`, shared `PosixFileTable` (`dup2`/`close_range`), `SysFS`/`ConfigFS` + `SysTree` uevents, `VirtioFsClient` FUSE wire codec, and POSIX `newc` CPIO `initramfs` unpacker.
- **Containers:** `CgroupFsV2` (`cpu`, `memory` OOM, `pids` fork-bomb block, `cpuset`), 6 Linux Namespaces (`NsProxy` + `unshare`), `UserNamespace` (`uid_map`/`gid_map`), `UtsNamespace`, `pivot_root`/`chroot`, and Linux 5.2+ `fsopen`/`fsconfig`/`fsmount`/`move_mount`.

### Added — Networking, Scheduling, Security, Devices & 279 Syscalls (Phases 65–70)
- **Networking:** `AF_UNIX` (stream/dgram/abstract + `SCM_RIGHTS` + `SCM_CREDENTIALS` + `SO_PEERCRED`), `AF_NETLINK` (`NETLINK_ROUTE` + `KOBJECT_UEVENT`), `AF_VSOCK` credit streams, IPv4 LPM routing, privileged port guard, and full `SocketOptions`.
- **Process, IPC & Scheduling:** POSIX Job Control (`setsid`/`setpgid`/`TIOCSPGRP`/`SIGTTIN`), `PidFd`, `SignalQueue`, SysV `SEM_UNDO`, POSIX semaphores, interval timers, `RlimitTable`, **4-Class Scheduler** (`Stop` > `RealTime` > `Fair` > `Idle`), `LoadAvg`, and `SyscallProfiler`.
- **Security & Hypervisor:** 41-bit POSIX Capabilities + file caps + `no_new_privs` + `SecureBits`, `LsmSecurityEngine` + **Yama LSM** (`ptrace_scope 0..3`), `TsmAttestation` (`RTMR0..3`), and EPT/Stage-2 `GpmSpace` + `GuestModeVcpu`.
- **Devices & Linux ABI:** `/dev/dri/card0` `SimpleDRM` + GEM/SHMEM dumb buffers, `/dev/fb0`, `EvdevDevice`, `NTtyLineDiscipline`, `DevPtsManager`, `VtManager` (`/dev/tty1..6`), **279 `x86_64` & 243 `AArch64` mapped Linux syscalls**, extended `/proc/<pid>/*` & `/proc/sys/kernel/*`, `sys:coverage`, and non-fatal kernel **Oops isolation**.

### Added — Developer Toolchain, 3D/Vector Graphics, Mesh & SDK (Phases 71–72)
- **`aqc` Dual-Arch Compiler:** Compiles `.aq` programs natively into standalone static `x86_64` & `AArch64` ELF64 binaries + `.aqp` packages (also available in bare-metal `aqsh`).
- **`Prism3D` & `vector_font`:** 16.16 fixed-point Z-buffered 3D renderer and analytic Bézier SDF anti-aliased proportional vector font rasterizer.
- **Intel ICH `AC'97` PCI Audio Driver** complementing Intel HDA (`CORB`/`RIRB` + `SD0CTL.RUN`).
- **`AmmqrMesh`**, **`Cortex`** (Markov predictive preloader + RLE32 compressor), checked **`calc`**, **`SmartPill`**, syntax highlighter, POSIX USTAR **`tar`**, 24-bit BMP **`Shot`**, **`MagneticShelf`**, **`sdk/libammqr/`**, **13 Ring-3 Rust apps** (`packages/`), and **`launch-kit/`**.

### Added — Web Platform (`ammqr.org`) & GitHub Launch Infrastructure
- Dedicated **Release Notes (`/releases` & `/changelog`)** page with category filters, verified hardware proofs, and `GET /api/v1/changelog`.
- GitHub links (`https://github.com/ammqr2011/Ammqr`) integrated across Navbar, Footer, Home, Download, Docs, Legal, and Report Issue, with `ammqr2011` attribution.
- Full **Git LFS** support (`.gitattributes`), fixed nightly + LFS GitHub Actions CI, and PR/Issue templates.
- Unified `v1.0.0` / `72/72` / `29 files` / `391 ms` boot metrics across all frontend pages, SSR route SEO, and 10 Tier-1 i18n dictionaries.

---

## Internal Engineering Foundations Included in `1.0.0`

- **Phases 55–58 (`v10.0.0-ironclad`):** Real TLS 1.3 X.509 RSA-PSS/PKCS#1 v1.5/Ed25519 Root CA verification, HTTP POST/gzip/CookieJar/Redirects, TCP `listen`/`accept`, PCIe xHCI USB 3.0, VirtIO-GPU 2D scanout, Intel HDA CORB/RIRB, CMOS/PL031 UTC RTC, 200 Hz preemptive kernel threads, Ring-3/EL0 Windows PE32+ `.exe` IAT execution, double-buffered 6-app desktop with Shift/Arrows/TR-Q keyboard, and Atlas v3 interactive forms/live JS DOM/SVG/tables.
- **Phases 50–54 (`v8.0`–`v9.0`):** Atlas v3 Ladybird/LibWeb CSS3/Tailwind engine, real NVMe/AHCI/e1000/VirtIO-Input drivers, 2-reboot persistent `AQFS v3`, active SMP AP work queues, Redox-style `SchemeRouter`, and `AqRing` batched block I/O.
- **Phases 1–49 (`v2.0`–`v7.0`):** ADR-0001 `0 unsafe` Framekernel, AMA 3-bucket memory + 4-gen MGLRU + LZ4, EEVDF scheduler, PCID/ASID, 2 MiB THP, WineBridge v2 Bottles, Orb Alchemy Ed25519 notary, unmodified Debian `curl`/`btop++`/`jq` Ring-3 execution, and WebAssembly live desktop.
