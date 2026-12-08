# Ammqr OS v1.0.0 — Security Architecture & Threat Model

**Maintainer:** `ammqr2011` · **Security Advisories:** [`SECURITY.md`](../SECURITY.md) (`security@ammqr.org`)

---

## 1. Memory Safety & ADR-0001 Framekernel Boundary
- **Zero `unsafe` Kernel Core:** All **29 files** under `kernel/src/` and all shared crates (`libs/ammqr-core/`, `libs/ammqr-abi/`, `libs/atlas-web/`, `atlas/crates/*`) compile with `#![forbid(unsafe_code)]`.
- **Confined HAL TCB:** Every hardware/MMU/IRQ `unsafe` operation is confined strictly to `hal/src/` with explicit `// SAFETY:` contracts and automated token-aware AST verification in `cargo run -p xtask -- clippy`.
- **Hardware Hardening:** Strict **W^X** page tables (NX/UXN/PXN on data/stack pages, no `W+X`), **SMEP/SMAP** (`x86_64`) and **PAN/PXN** (`AArch64`) enabled across both BSP and SMP AP cores, **PCID/ASID** address-space tagging, and non-fatal Ring-3 fault isolation via structured `OopsRecord`.

---

## 2. Cryptographic Primitives & Transport Security (`#![forbid(unsafe_code)]`)
Implemented in pure Rust under [`libs/ammqr-core/src/{crypto.rs, crypto_ec.rs, x509_verify.rs, tls13.rs}`](../libs/ammqr-core/src/):
- **Hashes & KDFs:** SHA-256, SHA-384, SHA-512, HMAC, HKDF (RFC 5869), PBKDF2-HMAC-SHA256 (with random per-user salt & nonce in `/etc/shadow.aq`), and `ZeroizeSecret` zero-on-drop memory buffers.
- **Asymmetric Verification:** RFC 8032 **Ed25519**, **X25519** (RFC 7748), **ECDSA P-256** (secp256r1 pure-Rust Jacobian scalar verification), and **RSA-PSS / PKCS#1 v1.5** (SHA-256/384/512).
- **X.509 & RFC 8446 TLS 1.3:** Strict Root CA trust-anchor pinning (`BasicConstraints CA:TRUE`, `KeyUsage`, SPKI pinning, RFC 6125 SAN wildcard matching, validity timestamp enforcement) and strict handshake FSM rejecting out-of-order or duplicate records.
- **Atomic A/B OTA & `.aqp` Supply Chain:** Detached Ed25519 signatures verified against pinned public keys with monotonic `security_version` anti-rollback enforcement and automatic Slot A/B fallback.

---

## 3. Process Isolation, Capabilities, LSM & Containers
- **41-Bit POSIX Capabilities (`sec_lsm.rs`):** Enforces `CapSet` bounding-set invariants, prevents ambient/inheritable privilege escalation, clears ambient sets on non-permitted drops, and enforces `no_new_privs` strictly across `execve`.
- **Yama LSM (`ptrace_scope` 0..3):** Blocks unauthorized cross-process `ptrace` attachment (including unprivileged tracing of `setuid` root children).
- **Hierarchical Cgroups v2 (`cgroup_ns.rs`):** Enforces `cpu.max`, `memory.max` OOM limits, `pids.max` fork-bomb caps, and `cpuset` inheritance cleanly up ancestor chains.
- **6 Linux Namespaces & UserNS:** Mount, PID, Net, IPC, UTS, and User namespaces with write-once `uid_map`/`gid_map`, overflow-safe UID translation, and sibling-escape-proof `pivot_root`.
- **TSM Confidential Attestation:** Software/TPM measurement register chain (`RTMR0..3`) and EPT/Stage-2 hypervisor isolation (`vm_hypervisor.rs`).

---

## 4. Compatibility Sandboxes & Malware Defense
- **WineBridge v2 Zero-Trust Jail (`security_shield.rs`):**
  - Strictly blocks Windows Ring-0 `.sys` drivers (`SUBSYSTEM_NATIVE` / `ntoskrnl.exe` imports) with `-EPERM`.
  - Locks `Z:\` read-only strictly to `/sys/layers/wine-x64/*`; forbids access to `~/.ssh`, `Keychain`, `/etc/shadow`, and AQFS snapshots.
  - Isolates each Windows bottle with its own sandbox UID (`>= 10001`), dedicated `wineserver` UNIX socket, cross-bottle `OpenProcess`/`WriteProcessMemory` blocking, and explicit single-file Powerbox portal grants.
- **Static Execution Guards:** Unicode BiDi RTL override (`U+202E`) and double-extension (`.pdf.exe`) deception detection, static malware heuristics, and `PersistenceGuard` blocking silent tampering with `.bashrc`/startup/Run keys.

---

## 5. `ammqr.org` Web Platform Hardening
- **0 Bytes External Beacons:** Self-hosted `.woff2` fonts; automated zero-beacon check in `web-ammqr-org/tests/server.test.mjs` and CI.
- **SSRF & CSP Isolation:** Atlas proxy enforces numeric IPv4/IPv6 public-IP allowlisting (blocking loopback, RFC1918, link-local metadata `169.254.169.254`, IPv4-mapped `::ffff:*`, NAT64 `64:ff9b::`), strips executable JS MIME types from `/api/v1/atlas/asset`, forces `Content-Security-Policy: sandbox; default-src 'none'`, and attaches `Content-Disposition: attachment` on proxied SVGs.
- **Anti-Abuse:** Sliding-window rate limiting on auth, i18n, and Atlas proxy endpoints, `TRUST_PROXY`-gated client IP resolution, `scrypt` + `timingSafeEqual` passwords, HttpOnly SameSite JWT cookies, and Praetorium hash-chained audit logs.
