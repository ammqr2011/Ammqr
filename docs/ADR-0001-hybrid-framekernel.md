# ADR-0001: Hybrid Framekernel Architecture (`Mechanism ≠ Policy`)

- **Status:** Accepted & Enforced (`Ammqr OS v1.0.0`, 2026-12-08)
- **Applies to:** `hal/`, `kernel/`, `libs/ammqr-core/`, `libs/ammqr-abi/`, `libs/atlas-web/`

## Decision
Ammqr OS 1.0 uses a strict **OSTD Hybrid Framekernel** architecture across both `x86_64` and `ARM64 (AArch64)`:
1. All `unsafe` Rust and inline assembly live strictly inside the small, audited `hal/` crate. Every `unsafe` block carries an explicit `// SAFETY:` invariant covering thread-safety, interrupt-safety, and MMIO/DMA ownership.
2. All **29 safe kernel source files** under `kernel/src/` — plus `libs/ammqr-core/`, `libs/ammqr-abi/`, `libs/atlas-web/`, and `atlas/crates/*` — enforce `#![forbid(unsafe_code)]`, audited automatically on every build via token-aware AST scanning in `cargo run -p xtask -- clippy`.
3. Policy engines, user-facing daemons, and high-fault-risk subsystems (`initd`, `configd`, `permd`, `compositor`, `netd`, `audiod`, `devhostd`, `updated`, and on-demand Linux/Windows compatibility runtimes) run in isolated Ring-3/EL0 failure domains.

## Consequences
- Memory-safety bugs can only originate inside the audited `hal/` boundary.
- User-space faults and non-fatal Ring-3 exceptions are isolated cleanly via structured `OopsRecord` recovery without taking down the kernel.
- Zero IPC overhead on hot kernel paths (page faults, hardware COW `fork()`, Ring-3/EL0 zero-syscall `vDSO`, EEVDF + 4-class scheduling, VFS/AQFS v3 page cache), while retaining strong hardware isolation.
