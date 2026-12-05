# Ammqr OS v2 — Core Architecture Manifesto

> **Status:** Active Constitutional Spec (Locked 2026-11-29)
> **Identity:** Rust `no_std` Hybrid Framekernel · Dual-Arch (`x86_64` + `ARM64`) · **LeanCore** + **AMA** + **NEX** + **Obsidian & Titanium**
> **Philosophy:** *"Low Idle Footprint, High Performance Under Load — Zero Telemetry, Sovereign Computing."*

## 1. Architectural Differentiators

1. **Mechanism ≠ Policy:** The kernel implements deterministic, memory-safe mechanisms (page tables, capability validation, IPC channels, DMA/IOMMU domains, runqueues). Policy decisions (service orchestration, budgets, power/NEX heuristics, permissions UX, theming, window layouts) live in isolated Ring-3 self-healing failure domains.
2. **Everything Must Be Measurable:** Every subsystem ships with QEMU dual-arch CI tests and latency/memory benchmarks (`p50`/`p95`, Essential/Reclaimable/Temporary RAM, idle CPU, fault/reclaim rates). Features that degrade responsiveness or leak idle memory fail the CI gate.
3. **Optional Intelligence & On-Demand Compatibility:** **NEX** (Next Experience Engine) and compatibility runtimes (**Linux/POSIX**, **Wayland Bridge**, **Ammqr-Win PE32+ `.exe`**, **WASI**) are strictly optional. Disabling NEX leaves a 100% functional OS; compatibility layers consume **0 bytes** at boot and load strictly on demand inside Capability Sandboxes.

## 2. Kernel ↔ Userland Boundary (Hybrid Framekernel)

| Layer | Privilege | `unsafe` Policy | Components |
|---|---|---|---|
| **HAL / Frame (`hal/`)** | Ring 0 / EL1 | Confined & Contract-Documented | `arch/x86_64`, `arch/aarch64`, GDT/IDT/APIC, EL1/GIC, Paging, Context Switch, SMP/IPI, MMIO/DMA/IOMMU |
| **Safe Kernel (`kernel/`)** | Ring 0 / EL1 | **`#![forbid(unsafe_code)]`** | Concurrency/Lockdep/RCU, Timekeeping, **AMA** Memory Engine, Object/Handle/Capability Manager, IPC/Event Bus, Adaptive QoS Scheduler, LeanCore Budgets, Device Manager, VFS + CoW AQFS + Core Storage, Versioned Syscall ABI, Diagnostics |
| **System Services (`userland/services/`)** | Ring 3 / EL0 | Safe Rust (Failure Domains) | `initd`, `configd`, `permd`, `healthd`, `logd`, `compositor`, `netd`, `audiod`, `devhostd`, `nexd`, `updated`, `continuityd`, `pkgd` |
| **On-Demand Compat (`userland/compat/`)** | Ring 3 / EL0 | Capability Sandbox (0 B boot) | `linuxd`, `wayland-bridge`, `amwin` (PE32+/Win32/DX→VK), `wasid` |
| **Apps & SDK (`userland/apps/`, `libs/`)** | Ring 3 / EL0 | Capability Sandbox | `shellx`, `vault`, `monitor`, `settings`, `orb`, `gamehub`, `studio`, `mixer`, `installer`, `undo_center` |

## 3. LeanCore Resource Budgets & Hard CI Gates

RAM is accounted in three explicit buckets: **Essential**, **Reclaimable**, and **Temporary**.

| Profile / Gate | CI Ceiling | Notes |
|---|---|---|
| **Lean Boot (Essential RAM)** | `≤ 48 MiB` | `initd + configd + logd + shellx` on 512 MiB QEMU |
| **Minimal Desktop (Essential RAM)** | `≤ 96 MiB` | `compositor + shellx + vault` on 1 GiB QEMU |
| **Full Desktop Idle (Essential RAM)** | `≤ 160 MiB` | Full desktop suite excluding reclaimable cache |
| **On-Demand Compat Boot RAM** | `0 Bytes` | Zero memory reserved until `.exe`/Linux/WASM runs |
| **Idle CPU Usage** | `≤ 2%` | Measured over 5 s steady-state window |
| **Cold Boot to Interactive Desktop** | `≤ 1.5 s` | Post-UEFI to first rendered frame |
| **Compositor Frame Pacing (p95)** | `≤ 16.67 ms` (60 Hz) / `≤ 8.33 ms` (120 Hz) | Tear-free deadline scheduler |
| **Mandatory Cloud Telemetry** | `0 Bytes` | Audited by `netd` + `permd` firewall |

## 4. Visual Identity — "Obsidian & Titanium"

- **Anodized Obsidian Canvas:** `#0A0B0E`
- **Brushed Titanium Surface:** `#13161D` / Elevated `#1B202A`
- **Machined Specular Glass:** `rgba(19, 22, 29, 0.74)` with `1px` top specular edge `rgba(255, 255, 255, 0.10)`
- **Platinum Ink / Muted Titanium:** `#F2F4F8` / `#949BA8`
- **Signal Accents:** Tungsten Amber (`#F59E0B`) & Arctic Cyan (`#38BDF8`)
- **Inclusive Themes:** Optional High-Contrast Accessibility & Daylight Light themes + 10 native languages with full RTL mirroring.
