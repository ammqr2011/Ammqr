# Ammqr OS v1.0.0 ABI Stability & Semantic Versioning Contract

## Semantic Versioning (`MAJOR.MINOR.PATCH`)
- **MAJOR (`1.x`):** Breaking syscall ABI or on-disk AQFS v3 format bump (never breaks prior ABI without a dual-dispatch shim).
- **MINOR:** Backwards-compatible new syscalls, hardware drivers, Prism3D/Atlas features, or Orb Alchemy layers (`1.0.0` → `1.1.0`).
- **PATCH:** Security patches, bug fixes, and performance improvements with identical ABI (`1.0.0` → `1.0.1`).

## Frozen System ABI v1 (`libs/ammqr-abi/src/lib.rs`)
- `ABI_VERSION = 1` is frozen across all `1.x` releases.
- All IPC/syscall structs use `#[repr(C)]` with explicit fixed-width fields (`u8`, `u32`, `u64`, `i32`) identical across `x86_64` and `AArch64`.
- **Capability Handles (`HandleId(u32)`):** 24-bit slot index + 8-bit generation counter; stale handles always fail with `Errno::BadHandle (-9)`.
- **Rights (`Rights(u32)`):** Strictly monotonic attenuation (`Rights::attenuate`). Processes can narrow rights before `TRANSFER`, never escalate.
- **Native Syscalls:** `sys_write`, `sys_read`, `sys_ipc_send`, `sys_vm_map`, `sys_handle_attenuate`, `sys_aqfs_snapshot`, plus the Ring-3 SDK (`sdk/libammqr`).
- **Linux & Windows Interoperability:** **279 `x86_64` / 243 `AArch64` Linux syscalls** (including `mmap`/`mremap`/`mprotect`/`munmap`, `epoll_wait`/`epoll_pwait2`, `readv`/`writev`/`preadv`/`pwritev`, `futex`, `clone3`, `kill`/`tgkill`, `openat2`/`faccessat2`, `unlink`/`rename`, `rt_sigaction`/`rt_sigreturn`, `seccomp`, `ptrace`, `AF_UNIX`/`AF_NETLINK`/`AF_VSOCK`, and zero-syscall `vDSO`) remain backward-compatible across `1.x`. See [SYSCALL_ABI.md](SYSCALL_ABI.md) for the complete reference.
