# Ammqr OS v1.0.0 — System Call & Userland ABI Reference

**Source of Truth:**
- Native ABI v1: [`libs/ammqr-abi/src/lib.rs`](../libs/ammqr-abi/src/lib.rs)
- Linux Dual-Arch Dispatcher: [`kernel/src/linux_exec/mod.rs`](../kernel/src/linux_exec/mod.rs)
- Userland SDK: [`sdk/libammqr/src/`](../sdk/libammqr/src/)

---

## 1. Calling Conventions

| Architecture | Instruction | Syscall Nr | Arguments (`arg0..arg5`) | Return Value |
|---|---|---|---|---|
| **`x86_64`** | `SYSCALL` / `SYSRET` | `rax` | `rdi, rsi, rdx, r10, r8, r9` | `rax` (negative `-errno` on error) |
| **`AArch64`** | `SVC #0` / `ERET` | `x8` | `x0, x1, x2, x3, x4, x5` | `x0` (negative `-errno` on error) |

- Stack pointer `sp` is strictly **16-byte aligned** on entry, across signal frame delivery (including AArch64 `rt_sigframe`), and on Ring-3/EL0 return.
- User pointers are copied through fault-safe `VmReader`/`VmWriter` (`ex_table` fixups) so invalid user pointers return `-EFAULT` cleanly instead of panicking Ring 0.

---

## 2. Mapped Linux Syscall Coverage (`279` x86_64 / `243` AArch64)

### File, Directory & VFS I/O
- `openat`, `openat2`, `close`, `close_range`, `read`, `write`, `pread64`, `pwrite64`
- Scatter-gather vector I/O: **`readv`**, **`writev`**, **`preadv`**, **`pwritev`**
- `lseek`, `fstat`, `newfstatat`, `statx`, `faccessat`, **`faccessat2`**, `getdents64`, `readlinkat`
- Mutation & metadata: **`unlink`**, **`unlinkat`**, **`rename`**, **`renameat`**, **`renameat2`**, `mkdirat`, `fchmod`, `fchown`, `ftruncate`, `fsync`, `fdatasync`, `dup`, `dup2`, `dup3`, `fcntl`, `ioctl`
- Open-flag enforcement: `O_CLOEXEC` (closed automatically on `execve`), `O_RDONLY` (rejects writes with `-EBADF`), `O_APPEND` (atomic seek-to-end before writes), `O_NONBLOCK`, `O_CREAT`, `O_TRUNC`.
- Extended attributes (`getxattr`, `setxattr`, `listxattr`), POSIX range locks (`flock`, `F_SETLK`), `inotify_init1`/`inotify_add_watch`, Linux 5.2+ `fsopen`/`fsconfig`/`fsmount`/`move_mount`.

### Virtual Memory & Hardware COW `fork()`
- `brk`, `mmap`, `munmap`, `mprotect`, **`mremap`** (clean VMA growth/shrink/relocation), `madvise` (`MADV_DONTFORK`, `MADV_DONTNEED`), `memfd_create`, `shmget`/`shmat`/`shmdt`.
- Strict **W^X** policy: simultaneous `PROT_WRITE | PROT_EXEC` mappings are rejected with `-EPERM`.
- Real hardware MMU **Copy-on-Write `fork()`**: child shares read-only PTEs until first write `#PF` clones a private physical frame.

### Process, Threads, Signals & Synchronization
- `clone`, `clone3`, `fork`, `vfork`, `execve`, `wait4`, `waitid`, `exit`, `exit_group`, `getpid`, `getppid`, `gettid`, `setsid`, `setpgid`, `getpgid`
- Signals: `rt_sigaction`, `rt_sigprocmask`, `rt_sigreturn`, **`kill`**, **`tgkill`**, `tkill`, `sigaltstack`
- Synchronization & Polling: **`futex`** (proper `-ETIMEDOUT` on deadline expiry, `FUTEX_WAIT`/`FUTEX_WAKE`/`FUTEX_WAIT_BITSET`), **`epoll_create1`**, **`epoll_ctl`**, **`epoll_wait`**, **`epoll_pwait`**, **`epoll_pwait2`**, `poll`, `ppoll`, `select`, `eventfd2`, `timerfd_create`, `signalfd4`, `pipe2` (proper EOF when all write-ends close).
- Containers & Scheduling: `unshare`, `setns`, `pivot_root`, `chroot`, `sched_setscheduler`, `sched_getaffinity`, `sched_setaffinity`, `prctl`, `seccomp`, `ptrace`, `capget`, `capset`, `pidfd_open`, `pidfd_send_signal`.

### Networking & IPC
- `socket`, `bind`, `listen`, `accept`, `accept4`, `connect`, `sendto`, `recvfrom`, `sendmsg`, `recvmsg`, `shutdown`, `setsockopt`, `getsockopt`, `getsockname`, `getpeername`, `socketpair`
- Supported domains: `AF_INET` (TCP/UDP/ICMP + `WSOPT` + backlog), `AF_UNIX` (stream/dgram/seqpacket, abstract `\0name`, `SCM_RIGHTS`, `SO_PEERCRED`), `AF_NETLINK` (`NETLINK_ROUTE` + `KOBJECT_UEVENT`), `AF_VSOCK` (credit-controlled hypervisor streams).
- Refcounted socket descriptors: `dup`/`dup2` share the underlying kernel socket cleanly; transport teardown occurs only when the final reference closes.

---

## 3. Zero-Syscall Ring-3 / EL0 `vDSO`
Ammqr OS maps a 2-page ELF64 `vDSO` image directly into every Ring-3 (`x86_64`) and EL0 (`AArch64`) address space with a read-only shared kernel clock page:
- `__vdso_clock_gettime(CLOCK_REALTIME | CLOCK_MONOTONIC, ts)` — executes in user space with **`0` syscalls**.
- `__vdso_time(tloc)` — executes in user space with **`0` syscalls**.
- Verified live in Phase 60 on both `x86_64` and `AArch64` QEMU gates (`clock_syscalls == 0`).
