# ADR-0001: Hybrid Framekernel Architecture (`Mechanism ≠ Policy`)

- **Status:** Accepted (2026-11-29)
- **Applies to:** `hal/`, `kernel/`, `userland/`

## Decision
Ammqr OS v2 uses a **Hybrid Framekernel** architecture across both `x86_64` and `ARM64 (AArch64)`:
1. All `unsafe` Rust and inline assembly live strictly inside the thin `hal/` crate. Every `unsafe` block must carry an explicit `// SAFETY:` contract stating its thread-safety, interrupt-safety, and ownership invariants.
2. `kernel/` enforces `#![forbid(unsafe_code)]` crate-wide (verified at compile time and CI). It hosts performance-critical mechanisms: Concurrency/Lockdep, Timekeeping, AMA Memory Engine, Object/Handle/Capability Manager, IPC/Event Bus, Adaptive QoS Scheduler, Device/DMA/IOMMU Manager, VFS/CoW AQFS, and core block storage drivers.
3. Policy engines, user-facing daemons, and high-fault-risk drivers (`initd`, `configd`, `permd`, `compositor`, `netd`, `audiod`, `devhostd`, `nexd`, `updated`, `continuityd`, and on-demand compatibility runtimes) run in isolated Ring-3/EL0 processes as self-healing **Failure Domains**.

## Consequences
- Memory-safety bugs can only originate inside the small, auditable `hal/` crate.
- Crashing `compositor`, `netd`, `audiod`, `devhostd`, or `configd` never panics the kernel; `healthd` + `initd` recover the domain with backoff and fallback protection.
- Zero IPC overhead on hot kernel paths (page faults, CoW, scheduling, VFS/AQFS page cache), while maintaining strong hardware isolation for external-facing subsystems.
