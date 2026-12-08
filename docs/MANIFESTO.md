# Ammqr OS v1.0.0 — Core Architecture Manifesto

> **Status:** Active Constitutional Spec (`v1.0.0 GA`)
> **Identity:** Rust `no_std` OSTD Hybrid Framekernel · Dual-Arch (`x86_64` + `ARM64`) · **LeanCore** + **AMA** + **Prism Desktop**
> **Philosophy:** *"Fast by physics. Yours by design. Zero telemetry, sovereign computing."*

## 1. Architectural Differentiators

1. **Mechanism ≠ Policy (`ADR-0001`):** All `unsafe` hardware primitives live in `hal/`. All **29 safe kernel files** (`kernel/src/`) enforce `#![forbid(unsafe_code)]`, delivering deterministic mechanisms (page tables, COW `fork()`, zero-syscall `vDSO`, capability validation, IPC, DMA/IOMMU, 4-class + EEVDF scheduling, 13 VFS filesystems). Policy and desktop subsystems run in isolated Ring-3/EL0 failure domains.
2. **Everything Must Be Measurable:** Every release passes **72/72 Dual-Arch Bare-Metal QEMU Gates** (`x86_64` & `AArch64` + 2-Reboot NVMe Persistence), **0 Clippy warnings (`-D warnings`)** across 4 targets, and **160+ automated tests**.
3. **Zero Telemetry & On-Demand Compatibility:** Mandatory cloud telemetry is **0 Bytes**. Linux (`279`/`243` syscalls, Cgroups v2, 6 Namespaces), Windows (`WineBridge v2` PE32+), and local predictive preloading (`Cortex`) consume **0 Bytes** until invoked.

## 2. Kernel ↔ Userland Boundary (OSTD Framekernel)

| Layer | Privilege | `unsafe` Policy | Components |
|---|---|---|---|
| **OSTD HAL (`hal/`)** | Ring 0 / EL1 | Confined & `// SAFETY:`-Audited | `arch/x86_64`, `arch/aarch64`, MMIO/ECAM, GDT/IDT/APIC/GICv2-v3, DTB/ACPI S5, Paging/TLB shootdown, SMP, NVMe/AHCI/xHCI/HDA/AC'97/e1000/VirtIO |
| **Safe Kernel (`kernel/src/`)** | Ring 0 / EL1 | **`#![forbid(unsafe_code)]` (29 files)** | AMA Memory + MGLRU + LZ4 zram, Hardware COW `fork()` & `vDSO`, 13 VFS Filesystems (AQFS v3/Ext2/exFAT/OverlayFS/SysFS/ConfigFS/FUSE/CPIO), Cgroups v2 & 6 Namespaces, 4-Class Scheduler, RFC 8446 TLS 1.3 + X.509 CA, 41-bit Caps + Yama LSM + TSM, `aqsh` & `OopsRecord` |
| **Core & Web (`libs/`)** | Shared `no_std` | **`#![forbid(unsafe_code)]`** | `ammqr-abi` (ABI v1), `ammqr-core` (`aqc`, `Prism3D`, `vector_font`, `AmmqrMesh`, `Cortex`), `atlas-web` (Atlas v3 HTML5/CSS3/JS DOM), `ammqr-wasm` |
| **Userland & SDK (`sdk/`, `packages/`)** | Ring 3 / EL0 | Capability Sandbox | `sdk/libammqr`, 13 native Ring-3 apps, `linuxd`, `WineBridge v2` Bottles, `orb-alchemy` |

## 3. Verified v1.0.0 Resource Budgets & Hard CI Gates

| Profile / Gate | CI Ceiling | Measured (`v1.0.0`) |
|---|---|---|
| **Kernel Essential RAM (Boot)** | `≤ 48 MiB` | **`5 MiB`** |
| **Desktop Ceiling (Essential RAM)** | `≤ 96 MiB` | **`68 MiB`** |
| **On-Demand Compat Boot RAM** | `0 Bytes` | **`0 Bytes`** |
| **Fast Cold UEFI Desktop Boot** | `≤ 1.00 s` | **`391 ms (0.39 s)`** |
| **ADR-0001 Safe Kernel Audit** | `0 unsafe` | **`0 unsafe / 29 files`** |
| **Dual-Arch Bare-Metal QEMU Gates** | `72/72` | **`72/72 PASS` (`x86_64` & `AArch64`)** |
| **Mandatory Cloud Telemetry** | `0 Bytes` | **`0 Bytes`** |
