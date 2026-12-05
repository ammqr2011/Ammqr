# Ammqr OS ABI Stability & Semantic Versioning Contract

## Semantic Versioning (`MAJOR.MINOR.PATCH`)
- **MAJOR:** Breaking syscall ABI or on-disk AQFS format bump (never breaks prior ABI without dual-dispatch shim).
- **MINOR:** Backwards-compatible new syscalls, drivers, Prism features, or Orb Alchemy layers (`3.4.0` → `3.5.0`).
- **PATCH:** Security patches, bug fixes, and performance optimizations with identical ABI.

## Frozen System ABI v1 (`libs/ammqr-abi/src/lib.rs`)
- `ABI_VERSION = 1` is frozen across all `3.x` releases.
- All IPC/syscall structs use `#[repr(C)]` with explicit fixed-width fields (`u8`, `u32`, `u64`, `i32`) identical across `x86_64` and `AArch64`.
- **Capability Handles (`HandleId(u32)`):** 24-bit slot index + 8-bit generation counter; stale handles always fail with `Errno::BadHandle (-9)`.
- **Rights (`Rights(u32)`):** Strictly monotonic attenuation (`Rights::attenuate`). Processes can narrow rights before `TRANSFER`, never escalate.
- **Native Syscalls:**
  - `0x01` `sys_write(handle, ptr, len)`
  - `0x02` `sys_read(handle, ptr, len)`
  - `0x08` `sys_ipc_send(channel, msg_ptr, cap_handle)`
  - `0x10` `sys_vm_map(vaddr, len, prot_wx, flags)`
  - `0x14` `sys_handle_attenuate(handle, rights_mask)`
  - `0x20` `sys_aqfs_snapshot(label_ptr, label_len)`
- **Linuxulator / WineBridge Compatibility:** Standard Linux x86_64 & AArch64 syscall numbers (`mmap`, `mprotect`, `munmap`, `memfd_create`, `sendmsg`/`recvmsg` `SCM_RIGHTS`, `epoll_*`, `futex`, `clone3`, `rt_sigaction`/`rt_sigreturn`, `seccomp`, `ptrace`, `flock`, `inotify_*`, `shmget`) remain backward-compatible across `3.x`.
