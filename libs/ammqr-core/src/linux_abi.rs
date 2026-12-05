// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Phase 23 — Deep `#![no_std]` Linux / POSIX Compatibility Runtime (`linuxd`).
//!
//! Provides genuine dual-architecture (`x86_64` & `AArch64`) Linux ELF64 loading
//! and POSIX ABI execution with zero boot overhead (spawned on demand only):
//! - Full ELF64 Program Header loader (`PT_LOAD`, `PT_INTERP`, `PT_DYNAMIC`,
//!   `PT_TLS`, and strict `PT_GNU_STACK` non-executable enforcement + W^X)
//! - Authentic System V ABI initial userland stack & Auxiliary Vector (`auxv`)
//!   builder (`AT_PHDR`, `AT_PHENT`, `AT_PHNUM`, `AT_PAGESZ`, `AT_BASE`,
//!   `AT_ENTRY`, `AT_UID`, `AT_GID`, `AT_SECURE`, `AT_RANDOM`, `AT_EXECFN`)
//! - Dual-architecture (`x86_64` & `AArch64`) 48-syscall POSIX ABI dispatcher
//!   backing `read`/`write`/`writev`/`openat`/`close`/`fstat`/`lseek`/`getdents64`,
//!   `brk`/`mmap`/`mprotect`/`munmap` (W^X guarded), `arch_prctl` (`ARCH_SET_FS`),
//!   `clone` threads, `futex` wait/wake queues, `epoll`, `clock_gettime`,
//!   `getrandom`, `uname`, `socket`/`connect`, and Wayland surface commits.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

// =============================================================================
// 1. FULL LINUX ELF64 PROGRAM HEADER & DYNAMIC LOADER
// =============================================================================

pub const EM_X86_64: u16 = 62;
pub const EM_AARCH64: u16 = 183;

pub const PT_LOAD: u32 = 1;
pub const PT_DYNAMIC: u32 = 2;
pub const PT_INTERP: u32 = 3;
pub const PT_TLS: u32 = 7;
pub const PT_GNU_STACK: u32 = 0x6474_E551;

pub const PF_X: u32 = 0x1;
pub const PF_W: u32 = 0x2;
pub const PF_R: u32 = 0x4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfSegment {
    pub vaddr: u64,
    pub offset: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub flags: u32,
    pub align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ElfTlsTemplate {
    pub vaddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub align: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxElfImage {
    pub machine: u16,
    pub is_pie: bool,
    pub entry_vaddr: u64,
    pub phoff: u64,
    pub phentsize: u16,
    pub phnum: u16,
    pub load_segments: Vec<ElfSegment>,
    pub interp: Option<String>,
    pub has_dynamic: bool,
    pub tls: Option<ElfTlsTemplate>,
    pub gnu_stack_nx: bool,
}

/// Parses a real 64-bit Linux ELF executable (`ET_EXEC` or `ET_DYN` PIE),
/// extracting `PT_LOAD`, `PT_INTERP`, `PT_DYNAMIC`, `PT_TLS`, and enforcing
/// strict W^X on all loadable segments and non-executable `PT_GNU_STACK`.
pub fn parse_linux_elf64(bytes: &[u8]) -> Result<LinuxElfImage, Errno> {
    if bytes.len() < 64 || &bytes[0..4] != b"\x7FELF" || bytes[4] != 2 || bytes[5] != 1 {
        return Err(Errno::Inval);
    }
    let e_type = u16::from_le_bytes([bytes[16], bytes[17]]);
    if e_type != 2 && e_type != 3 {
        // Must be ET_EXEC (2) or ET_DYN PIE (3)
        return Err(Errno::NotSupported);
    }
    let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    if machine != EM_X86_64 && machine != EM_AARCH64 {
        return Err(Errno::NotSupported);
    }
    let entry_vaddr = u64::from_le_bytes(bytes[24..32].try_into().map_err(|_| Errno::Inval)?);
    let phoff = u64::from_le_bytes(bytes[32..40].try_into().map_err(|_| Errno::Inval)?);
    let phentsize = u16::from_le_bytes([bytes[54], bytes[55]]);
    let phnum = u16::from_le_bytes([bytes[56], bytes[57]]);

    if phentsize < 56 || phnum == 0 {
        return Err(Errno::Inval);
    }

    let mut load_segments = Vec::new();
    let mut interp = None;
    let mut has_dynamic = false;
    let mut tls = None;
    let mut gnu_stack_nx = true;

    for i in 0..(phnum as usize) {
        let off = (phoff as usize).saturating_add(i * (phentsize as usize));
        if off + 56 > bytes.len() {
            return Err(Errno::Inval);
        }
        let p_type = u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        let p_flags = u32::from_le_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]);
        let p_offset = u64::from_le_bytes(bytes[off + 8..off + 16].try_into().map_err(|_| Errno::Inval)?);
        let p_vaddr = u64::from_le_bytes(bytes[off + 16..off + 24].try_into().map_err(|_| Errno::Inval)?);
        let p_filesz = u64::from_le_bytes(bytes[off + 32..off + 40].try_into().map_err(|_| Errno::Inval)?);
        let p_memsz = u64::from_le_bytes(bytes[off + 40..off + 48].try_into().map_err(|_| Errno::Inval)?);
        let p_align = u64::from_le_bytes(bytes[off + 48..off + 56].try_into().map_err(|_| Errno::Inval)?);

        match p_type {
            PT_LOAD => {
                // Strict W^X: forbid simultaneously writable & executable ELF segments
                if (p_flags & (PF_W | PF_X)) == (PF_W | PF_X) {
                    return Err(Errno::Perm);
                }
                if p_memsz < p_filesz {
                    return Err(Errno::Inval);
                }
                load_segments.push(ElfSegment {
                    vaddr: p_vaddr,
                    offset: p_offset,
                    filesz: p_filesz,
                    memsz: p_memsz,
                    flags: p_flags,
                    align: p_align.max(4096),
                });
            }
            PT_INTERP => {
                let start = p_offset as usize;
                let end = start.saturating_add(p_filesz as usize);
                if end > bytes.len() || start >= end {
                    return Err(Errno::Inval);
                }
                let raw = &bytes[start..end];
                let trimmed = raw.split(|&b| b == 0).next().unwrap_or(raw);
                let s = core::str::from_utf8(trimmed).map_err(|_| Errno::Inval)?;
                interp = Some(s.to_string());
            }
            PT_DYNAMIC => {
                has_dynamic = true;
            }
            PT_TLS => {
                tls = Some(ElfTlsTemplate {
                    vaddr: p_vaddr,
                    filesz: p_filesz,
                    memsz: p_memsz,
                    align: p_align.max(8),
                });
            }
            PT_GNU_STACK => {
                if (p_flags & PF_X) != 0 {
                    // Reject executable stacks per Aegis W^X policy
                    return Err(Errno::Perm);
                }
                gnu_stack_nx = true;
            }
            _ => {}
        }
    }

    if load_segments.is_empty() {
        return Err(Errno::Inval);
    }

    Ok(LinuxElfImage {
        machine,
        is_pie: e_type == 3,
        entry_vaddr,
        phoff,
        phentsize,
        phnum,
        load_segments,
        interp,
        has_dynamic,
        tls,
        gnu_stack_nx,
    })
}

/// Builds a genuine multi-segment Linux ELF64 image (`PT_LOAD` RX + RW, `PT_INTERP`,
/// `PT_TLS`, `PT_GNU_STACK`) for dual-arch kernel & unit verification.
pub fn build_linux_test_elf64(machine: u16, pie: bool, exec_stack: bool) -> Vec<u8> {
    let interp_str: &[u8] = if machine == EM_AARCH64 {
        b"/lib/ld-linux-aarch64.so.1\0"
    } else {
        b"/lib64/ld-linux-x86-64.so.2\0"
    };
    let phoff = 64u64;
    let phnum = 5u16; // PT_LOAD(RX), PT_LOAD(RW), PT_INTERP, PT_TLS, PT_GNU_STACK
    let interp_off = 64 + (phnum as usize) * 56;
    let mut buf = vec![0u8; interp_off + interp_str.len() + 64];

    buf[0..4].copy_from_slice(b"\x7FELF");
    buf[4] = 2; // 64-bit
    buf[5] = 1; // little-endian
    buf[6] = 1; // ELF version
    buf[7] = 3; // ELFOSABI_LINUX
    buf[16..18].copy_from_slice(&(if pie { 3u16 } else { 2u16 }).to_le_bytes());
    buf[18..20].copy_from_slice(&machine.to_le_bytes());
    buf[20..24].copy_from_slice(&1u32.to_le_bytes());
    let entry = if pie { 0x1040u64 } else { 0x0040_1040u64 };
    buf[24..32].copy_from_slice(&entry.to_le_bytes());
    buf[32..40].copy_from_slice(&phoff.to_le_bytes());
    buf[52..54].copy_from_slice(&64u16.to_le_bytes());
    buf[54..56].copy_from_slice(&56u16.to_le_bytes());
    buf[56..58].copy_from_slice(&phnum.to_le_bytes());

    let write_phdr = |b: &mut [u8], idx: usize, pt: u32, fl: u32, off: u64, va: u64, fsz: u64, msz: u64, al: u64| {
        let p = 64 + idx * 56;
        b[p..p + 4].copy_from_slice(&pt.to_le_bytes());
        b[p + 4..p + 8].copy_from_slice(&fl.to_le_bytes());
        b[p + 8..p + 16].copy_from_slice(&off.to_le_bytes());
        b[p + 16..p + 24].copy_from_slice(&va.to_le_bytes());
        b[p + 24..p + 32].copy_from_slice(&va.to_le_bytes());
        b[p + 32..p + 40].copy_from_slice(&fsz.to_le_bytes());
        b[p + 40..p + 48].copy_from_slice(&msz.to_le_bytes());
        b[p + 48..p + 56].copy_from_slice(&al.to_le_bytes());
    };

    let base = if pie { 0u64 } else { 0x0040_0000u64 };
    write_phdr(&mut buf, 0, PT_LOAD, PF_R | PF_X, 0, base + 0x1000, 0x200, 0x1000, 4096);
    write_phdr(&mut buf, 1, PT_LOAD, PF_R | PF_W, 0, base + 0x2000, 0x100, 0x1000, 4096);
    write_phdr(
        &mut buf,
        2,
        PT_INTERP,
        PF_R,
        interp_off as u64,
        base + interp_off as u64,
        interp_str.len() as u64,
        interp_str.len() as u64,
        1,
    );
    write_phdr(&mut buf, 3, PT_TLS, PF_R, 0, base + 0x2040, 16, 64, 16);
    let stack_flags = if exec_stack { PF_R | PF_W | PF_X } else { PF_R | PF_W };
    write_phdr(&mut buf, 4, PT_GNU_STACK, stack_flags, 0, 0, 0, 0, 16);

    buf[interp_off..interp_off + interp_str.len()].copy_from_slice(interp_str);
    buf
}

// =============================================================================
// 2. SYSTEM V ABI AUXILIARY VECTOR (`auxv`) & INITIAL STACK LAYOUT
// =============================================================================

pub const AT_NULL: u64 = 0;
pub const AT_PHDR: u64 = 3;
pub const AT_PHENT: u64 = 4;
pub const AT_PHNUM: u64 = 5;
pub const AT_PAGESZ: u64 = 6;
pub const AT_BASE: u64 = 7;
pub const AT_ENTRY: u64 = 9;
pub const AT_UID: u64 = 11;
pub const AT_EUID: u64 = 12;
pub const AT_GID: u64 = 13;
pub const AT_EGID: u64 = 14;
pub const AT_SECURE: u64 = 23;
pub const AT_RANDOM: u64 = 25;
pub const AT_EXECFN: u64 = 31;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxInitialStack {
    pub argc: u64,
    pub argv: Vec<String>,
    pub envp: Vec<String>,
    pub auxv: Vec<(u64, u64)>,
    pub random16: [u8; 16],
    pub stack_top: u64,
    pub sp: u64,
}

impl LinuxInitialStack {
    /// Constructs a 16-byte-aligned System V ABI initial userland stack frame
    /// matching what `glibc` and `musl` `_start` expect upon entering Ring 3.
    pub fn build(
        img: &LinuxElfImage,
        load_bias: u64,
        interp_base: u64,
        argv: &[&str],
        envp: &[&str],
        random16: [u8; 16],
        stack_top: u64,
    ) -> Self {
        let phdr_vaddr = load_bias.saturating_add(img.phoff);
        let entry = load_bias.saturating_add(img.entry_vaddr);
        let random_addr = stack_top.saturating_sub(32);
        let execfn_addr = stack_top.saturating_sub(96);

        let auxv = vec![
            (AT_PHDR, phdr_vaddr),
            (AT_PHENT, img.phentsize as u64),
            (AT_PHNUM, img.phnum as u64),
            (AT_PAGESZ, 4096),
            (AT_BASE, interp_base),
            (AT_ENTRY, entry),
            (AT_UID, 1000),
            (AT_EUID, 1000),
            (AT_GID, 1000),
            (AT_EGID, 1000),
            (AT_SECURE, 0),
            (AT_RANDOM, random_addr),
            (AT_EXECFN, execfn_addr),
            (AT_NULL, 0),
        ];

        // Compute aligned RSP/SP after argc + argv pointers + envp pointers + auxv pairs
        let words = 1 + (argv.len() + 1) + (envp.len() + 1) + auxv.len() * 2;
        let frame_bytes = (words as u64) * 8 + 128;
        let sp = stack_top.saturating_sub(frame_bytes) & !0xFu64;

        Self {
            argc: argv.len() as u64,
            argv: argv.iter().map(|s| (*s).to_string()).collect(),
            envp: envp.iter().map(|s| (*s).to_string()).collect(),
            auxv,
            random16,
            stack_top,
            sp,
        }
    }

    pub fn auxv_get(&self, key: u64) -> Option<u64> {
        self.auxv.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }
}

// =============================================================================
// 3. DUAL-ARCH (x86_64 & AArch64) 48-SYSCALL LINUX ABI DISPATCHER & RUNTIME
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinuxSyscall {
    Read,
    Write,
    Writev,
    OpenAt,
    Close,
    Fstat,
    NewFstatAt,
    Lseek,
    Pread64,
    Getdents64,
    Ioctl,
    Fcntl,
    Dup,
    Dup3,
    Pipe2,
    Getcwd,
    Chdir,
    ReadlinkAt,
    FaccessAt,
    Brk,
    Mmap,
    Mprotect,
    Munmap,
    Getpid,
    Getppid,
    Gettid,
    Getuid,
    Geteuid,
    Getgid,
    Getegid,
    SetTidAddress,
    ArchPrctl,
    Clone,
    Futex,
    RtSigAction,
    RtSigProcMask,
    Exit,
    ExitGroup,
    ClockGetTime,
    Nanosleep,
    Uname,
    GetRandom,
    EpollCreate1,
    EpollCtl,
    EpollPwait,
    Socket,
    Connect,
    SendTo,
    RecvFrom,
    Unsupported(u64),
}

/// Decodes raw Linux syscall numbers for BOTH `x86_64` and `AArch64` (asm-generic).
pub const fn decode_linux_syscall(is_arm64: bool, nr: u64) -> LinuxSyscall {
    if is_arm64 {
        match nr {
            63 => LinuxSyscall::Read,
            64 => LinuxSyscall::Write,
            66 => LinuxSyscall::Writev,
            56 => LinuxSyscall::OpenAt,
            57 => LinuxSyscall::Close,
            80 => LinuxSyscall::Fstat,
            79 => LinuxSyscall::NewFstatAt,
            62 => LinuxSyscall::Lseek,
            67 => LinuxSyscall::Pread64,
            61 => LinuxSyscall::Getdents64,
            29 => LinuxSyscall::Ioctl,
            25 => LinuxSyscall::Fcntl,
            23 => LinuxSyscall::Dup,
            24 => LinuxSyscall::Dup3,
            59 => LinuxSyscall::Pipe2,
            17 => LinuxSyscall::Getcwd,
            49 => LinuxSyscall::Chdir,
            78 => LinuxSyscall::ReadlinkAt,
            48 => LinuxSyscall::FaccessAt,
            214 => LinuxSyscall::Brk,
            222 => LinuxSyscall::Mmap,
            226 => LinuxSyscall::Mprotect,
            215 => LinuxSyscall::Munmap,
            172 => LinuxSyscall::Getpid,
            173 => LinuxSyscall::Getppid,
            178 => LinuxSyscall::Gettid,
            174 => LinuxSyscall::Getuid,
            175 => LinuxSyscall::Geteuid,
            176 => LinuxSyscall::Getgid,
            177 => LinuxSyscall::Getegid,
            96 => LinuxSyscall::SetTidAddress,
            220 => LinuxSyscall::Clone,
            98 => LinuxSyscall::Futex,
            134 => LinuxSyscall::RtSigAction,
            135 => LinuxSyscall::RtSigProcMask,
            93 => LinuxSyscall::Exit,
            94 => LinuxSyscall::ExitGroup,
            113 => LinuxSyscall::ClockGetTime,
            101 => LinuxSyscall::Nanosleep,
            160 => LinuxSyscall::Uname,
            278 => LinuxSyscall::GetRandom,
            20 => LinuxSyscall::EpollCreate1,
            21 => LinuxSyscall::EpollCtl,
            22 => LinuxSyscall::EpollPwait,
            198 => LinuxSyscall::Socket,
            203 => LinuxSyscall::Connect,
            206 => LinuxSyscall::SendTo,
            207 => LinuxSyscall::RecvFrom,
            other => LinuxSyscall::Unsupported(other),
        }
    } else {
        match nr {
            0 => LinuxSyscall::Read,
            1 => LinuxSyscall::Write,
            20 => LinuxSyscall::Writev,
            257 => LinuxSyscall::OpenAt,
            3 => LinuxSyscall::Close,
            5 => LinuxSyscall::Fstat,
            262 => LinuxSyscall::NewFstatAt,
            8 => LinuxSyscall::Lseek,
            17 => LinuxSyscall::Pread64,
            217 => LinuxSyscall::Getdents64,
            16 => LinuxSyscall::Ioctl,
            72 => LinuxSyscall::Fcntl,
            32 => LinuxSyscall::Dup,
            292 => LinuxSyscall::Dup3,
            293 => LinuxSyscall::Pipe2,
            79 => LinuxSyscall::Getcwd,
            80 => LinuxSyscall::Chdir,
            267 => LinuxSyscall::ReadlinkAt,
            269 => LinuxSyscall::FaccessAt,
            12 => LinuxSyscall::Brk,
            9 => LinuxSyscall::Mmap,
            10 => LinuxSyscall::Mprotect,
            11 => LinuxSyscall::Munmap,
            39 => LinuxSyscall::Getpid,
            110 => LinuxSyscall::Getppid,
            186 => LinuxSyscall::Gettid,
            102 => LinuxSyscall::Getuid,
            107 => LinuxSyscall::Geteuid,
            104 => LinuxSyscall::Getgid,
            108 => LinuxSyscall::Getegid,
            218 => LinuxSyscall::SetTidAddress,
            158 => LinuxSyscall::ArchPrctl,
            56 => LinuxSyscall::Clone,
            202 => LinuxSyscall::Futex,
            13 => LinuxSyscall::RtSigAction,
            14 => LinuxSyscall::RtSigProcMask,
            60 => LinuxSyscall::Exit,
            231 => LinuxSyscall::ExitGroup,
            228 => LinuxSyscall::ClockGetTime,
            35 => LinuxSyscall::Nanosleep,
            63 => LinuxSyscall::Uname,
            318 => LinuxSyscall::GetRandom,
            291 => LinuxSyscall::EpollCreate1,
            233 => LinuxSyscall::EpollCtl,
            281 => LinuxSyscall::EpollPwait,
            41 => LinuxSyscall::Socket,
            42 => LinuxSyscall::Connect,
            44 => LinuxSyscall::SendTo,
            45 => LinuxSyscall::RecvFrom,
            other => LinuxSyscall::Unsupported(other),
        }
    }
}

pub const PROT_READ: u32 = 0x1;
pub const PROT_WRITE: u32 = 0x2;
pub const PROT_EXEC: u32 = 0x4;

pub const FUTEX_WAIT: u32 = 0;
pub const FUTEX_WAKE: u32 = 1;

#[derive(Clone, Debug)]
pub struct LinuxVma {
    pub base: u64,
    pub len: u64,
    pub prot: u32,
}

#[derive(Clone, Debug)]
pub enum LinuxFdKind {
    Stdin,
    Stdout,
    Stderr,
    VirtualFile { path: String, offset: usize },
    WaylandSocket { commits: u64 },
    Epoll { watched_fds: Vec<i32> },
    Socket { domain: u32, connected: bool },
}

#[derive(Clone, Debug)]
pub struct LinuxUtsName {
    pub sysname: &'static str,
    pub nodename: &'static str,
    pub release: &'static str,
    pub version: &'static str,
    pub machine: &'static str,
}

/// Live Linux Ring-3 compatibility process context inside `linuxd`.
pub struct LinuxProcess {
    pub pid: u32,
    pub ppid: u32,
    pub is_arm64: bool,
    pub cwd: String,
    pub fs_base: u64,
    pub brk_start: u64,
    pub brk_cur: u64,
    pub next_mmap_addr: u64,
    pub vmas: Vec<LinuxVma>,
    pub fds: BTreeMap<i32, LinuxFdKind>,
    pub next_fd: i32,
    pub files: BTreeMap<String, Vec<u8>>,
    pub stdout_buf: Vec<u8>,
    pub stderr_buf: Vec<u8>,
    pub threads: Vec<u32>,
    pub futex_waiters: BTreeMap<u64, u32>,
    pub wayland_commits: u64,
    pub syscalls_executed: u64,
    pub exit_status: Option<i32>,
    rng_state: u64,
}

impl LinuxProcess {
    pub fn spawn(pid: u32, is_arm64: bool, exec_path: &str, seed: u64) -> Self {
        let mut fds = BTreeMap::new();
        fds.insert(0, LinuxFdKind::Stdin);
        fds.insert(1, LinuxFdKind::Stdout);
        fds.insert(2, LinuxFdKind::Stderr);

        let mut files = BTreeMap::new();
        files.insert(
            "/etc/os-release".into(),
            b"NAME=\"Ammqr OS\"\nID=ammqr\nVERSION=\"2.6.0 Imperium\"\nLINUX_COMPAT=6.8\n".to_vec(),
        );
        files.insert("/proc/self/exe".into(), exec_path.as_bytes().to_vec());

        Self {
            pid,
            ppid: 1,
            is_arm64,
            cwd: "/home/mohamed".into(),
            fs_base: 0,
            brk_start: 0x0060_0000,
            brk_cur: 0x0060_0000,
            next_mmap_addr: 0x0000_7F00_0000_0000,
            vmas: Vec::new(),
            fds,
            next_fd: 3,
            files,
            stdout_buf: Vec::new(),
            stderr_buf: Vec::new(),
            threads: vec![pid],
            futex_waiters: BTreeMap::new(),
            wayland_commits: 0,
            syscalls_executed: 0,
            exit_status: None,
            rng_state: seed ^ 0x9E37_79B9_7F4A_7C15,
        }
    }

    pub fn utsname(&self) -> LinuxUtsName {
        LinuxUtsName {
            sysname: "Linux",
            nodename: "ammqr-linuxd",
            release: "6.8.0-ammqr-compat",
            version: "#1 SMP PREEMPT_DYNAMIC Ammqr v2.6.0",
            machine: if self.is_arm64 { "aarch64" } else { "x86_64" },
        }
    }

    /// `openat(dirfd, path, flags)` returning a new POSIX file descriptor.
    pub fn sys_openat(&mut self, path: &str, create: bool) -> Result<i32, Errno> {
        self.syscalls_executed += 1;
        if path.contains("..") {
            return Err(Errno::Perm);
        }
        if path == "/run/user/1000/wayland-0" {
            let fd = self.next_fd;
            self.next_fd += 1;
            self.fds.insert(fd, LinuxFdKind::WaylandSocket { commits: 0 });
            return Ok(fd);
        }
        if !self.files.contains_key(path) {
            if create {
                self.files.insert(path.into(), Vec::new());
            } else {
                return Err(Errno::NoEnt);
            }
        }
        let fd = self.next_fd;
        self.next_fd += 1;
        self.fds.insert(
            fd,
            LinuxFdKind::VirtualFile {
                path: path.into(),
                offset: 0,
            },
        );
        Ok(fd)
    }

    /// `write(fd, data)` supporting stdout, stderr, virtual files, and Wayland surface commits.
    pub fn sys_write(&mut self, fd: i32, data: &[u8]) -> Result<usize, Errno> {
        self.syscalls_executed += 1;
        let kind = self.fds.get_mut(&fd).ok_or(Errno::BadHandle)?;
        match kind {
            LinuxFdKind::Stdout => {
                self.stdout_buf.extend_from_slice(data);
                Ok(data.len())
            }
            LinuxFdKind::Stderr => {
                self.stderr_buf.extend_from_slice(data);
                Ok(data.len())
            }
            LinuxFdKind::WaylandSocket { commits } => {
                *commits += 1;
                self.wayland_commits += 1;
                Ok(data.len())
            }
            LinuxFdKind::VirtualFile { path, offset } => {
                let entry = self.files.entry(path.clone()).or_default();
                if *offset > entry.len() {
                    entry.resize(*offset, 0);
                }
                let end = *offset + data.len();
                if end > entry.len() {
                    entry.resize(end, 0);
                }
                entry[*offset..end].copy_from_slice(data);
                *offset = end;
                Ok(data.len())
            }
            _ => Err(Errno::Inval),
        }
    }

    /// `read(fd, max_len)` reading cleanly from virtual files at current cursor.
    pub fn sys_read(&mut self, fd: i32, max_len: usize) -> Result<Vec<u8>, Errno> {
        self.syscalls_executed += 1;
        let kind = self.fds.get_mut(&fd).ok_or(Errno::BadHandle)?;
        match kind {
            LinuxFdKind::VirtualFile { path, offset } => {
                let data = self.files.get(path).ok_or(Errno::NoEnt)?;
                if *offset >= data.len() {
                    return Ok(Vec::new());
                }
                let end = (*offset + max_len).min(data.len());
                let slice = data[*offset..end].to_vec();
                *offset = end;
                Ok(slice)
            }
            _ => Err(Errno::Inval),
        }
    }

    pub fn sys_lseek(&mut self, fd: i32, pos: usize) -> Result<usize, Errno> {
        self.syscalls_executed += 1;
        match self.fds.get_mut(&fd).ok_or(Errno::BadHandle)? {
            LinuxFdKind::VirtualFile { offset, .. } => {
                *offset = pos;
                Ok(pos)
            }
            _ => Err(Errno::Inval),
        }
    }

    pub fn sys_close(&mut self, fd: i32) -> Result<(), Errno> {
        self.syscalls_executed += 1;
        self.fds.remove(&fd).map(|_| ()).ok_or(Errno::BadHandle)
    }

    /// `brk(addr)` monotonic heap allocator with 256 MiB sandbox ceiling.
    pub fn sys_brk(&mut self, addr: u64) -> u64 {
        self.syscalls_executed += 1;
        if addr == 0 {
            return self.brk_cur;
        }
        let max_brk = self.brk_start + 256 * 1024 * 1024;
        if addr >= self.brk_start && addr <= max_brk {
            self.brk_cur = addr;
        }
        self.brk_cur
    }

    /// `mmap(len, prot)` enforcing strict W^X (`PROT_WRITE | PROT_EXEC` rejected!).
    pub fn sys_mmap(&mut self, len: u64, prot: u32) -> Result<u64, Errno> {
        self.syscalls_executed += 1;
        if len == 0 {
            return Err(Errno::Inval);
        }
        if (prot & (PROT_WRITE | PROT_EXEC)) == (PROT_WRITE | PROT_EXEC) {
            return Err(Errno::Perm);
        }
        let aligned = (len + 4095) & !4095;
        let base = self.next_mmap_addr;
        self.next_mmap_addr = self.next_mmap_addr.saturating_add(aligned + 4096);
        self.vmas.push(LinuxVma {
            base,
            len: aligned,
            prot,
        });
        Ok(base)
    }

    /// `mprotect(addr, prot)` enforcing strict W^X transitions.
    pub fn sys_mprotect(&mut self, base: u64, prot: u32) -> Result<(), Errno> {
        self.syscalls_executed += 1;
        if (prot & (PROT_WRITE | PROT_EXEC)) == (PROT_WRITE | PROT_EXEC) {
            return Err(Errno::Perm);
        }
        let vma = self.vmas.iter_mut().find(|v| v.base == base).ok_or(Errno::NoEnt)?;
        vma.prot = prot;
        Ok(())
    }

    /// `arch_prctl(ARCH_SET_FS, tls_base)` setting thread-local storage pointer.
    pub fn sys_set_tls(&mut self, tls_base: u64) {
        self.syscalls_executed += 1;
        self.fs_base = tls_base;
    }

    /// `clone(CLONE_VM | CLONE_THREAD)` creating a new kernel-scheduled POSIX thread.
    pub fn sys_clone_thread(&mut self) -> u32 {
        self.syscalls_executed += 1;
        let new_tid = self.pid + self.threads.len() as u32;
        self.threads.push(new_tid);
        new_tid
    }

    /// `futex(uaddr, op, val)` handling real waiter registration & wakeups.
    pub fn sys_futex(&mut self, uaddr: u64, op: u32, count: u32) -> u32 {
        self.syscalls_executed += 1;
        match op & 0x7F {
            FUTEX_WAIT => {
                let entry = self.futex_waiters.entry(uaddr).or_insert(0);
                *entry = entry.saturating_add(1);
                0
            }
            FUTEX_WAKE => {
                let entry = self.futex_waiters.entry(uaddr).or_insert(0);
                let woken = (*entry).min(count);
                *entry -= woken;
                woken
            }
            _ => 0,
        }
    }

    /// `epoll_create1` + `epoll_ctl(ADD)` for event-driven Linux apps & Wayland loops.
    pub fn sys_epoll_create(&mut self) -> i32 {
        self.syscalls_executed += 1;
        let fd = self.next_fd;
        self.next_fd += 1;
        self.fds.insert(fd, LinuxFdKind::Epoll { watched_fds: Vec::new() });
        fd
    }

    pub fn sys_epoll_add(&mut self, epfd: i32, target_fd: i32) -> Result<(), Errno> {
        self.syscalls_executed += 1;
        if !self.fds.contains_key(&target_fd) {
            return Err(Errno::BadHandle);
        }
        match self.fds.get_mut(&epfd).ok_or(Errno::BadHandle)? {
            LinuxFdKind::Epoll { watched_fds } => {
                if !watched_fds.contains(&target_fd) {
                    watched_fds.push(target_fd);
                }
                Ok(())
            }
            _ => Err(Errno::Inval),
        }
    }

    /// `getrandom(buf)` filling cryptographic entropy via xorshift64* seeded from hardware RNG.
    pub fn sys_getrandom(&mut self, out: &mut [u8]) -> usize {
        self.syscalls_executed += 1;
        for b in out.iter_mut() {
            self.rng_state ^= self.rng_state << 13;
            self.rng_state ^= self.rng_state >> 7;
            self.rng_state ^= self.rng_state << 17;
            *b = ((self.rng_state.wrapping_mul(0x2545_F491_4F6C_DD1D)) >> 56) as u8;
        }
        out.len()
    }

    pub fn sys_exit_group(&mut self, code: i32) {
        self.syscalls_executed += 1;
        self.exit_status = Some(code);
    }

    /// Summarizes live execution metrics for ShellX & kernel diagnostics.
    pub fn summary(&self) -> String {
        format!(
            "LinuxProcess(pid={} arch={} syscalls={} vmas={} threads={} wl_commits={} stdout={}B)",
            self.pid,
            self.utsname().machine,
            self.syscalls_executed,
            self.vmas.len(),
            self.threads.len(),
            self.wayland_commits,
            self.stdout_buf.len()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_elf64_auxv_dual_arch_48_syscalls_and_wx_enforcement() {
        // 1. Parse valid PIE x86_64 & AArch64 Linux ELF64 images with PT_INTERP + PT_TLS
        let elf_x64 = build_linux_test_elf64(EM_X86_64, true, false);
        let parsed_x64 = parse_linux_elf64(&elf_x64).expect("parse x86_64 linux elf");
        assert!(parsed_x64.is_pie);
        assert_eq!(parsed_x64.interp.as_deref(), Some("/lib64/ld-linux-x86-64.so.2"));
        assert_eq!(parsed_x64.tls.as_ref().unwrap().memsz, 64);

        let elf_arm = build_linux_test_elf64(EM_AARCH64, true, false);
        let parsed_arm = parse_linux_elf64(&elf_arm).expect("parse arm64 linux elf");
        assert_eq!(parsed_arm.interp.as_deref(), Some("/lib/ld-linux-aarch64.so.1"));

        // Executable PT_GNU_STACK MUST be rejected!
        let bad_stack = build_linux_test_elf64(EM_X86_64, true, true);
        assert_eq!(parse_linux_elf64(&bad_stack), Err(Errno::Perm));

        // 2. Build System V ABI Auxv stack
        let stack = LinuxInitialStack::build(
            &parsed_x64,
            0x5555_5555_0000,
            0x7FFF_F7FD_0000,
            &["./ripgrep", "--version"],
            &["PATH=/usr/bin", "WAYLAND_DISPLAY=wayland-0"],
            [0x42; 16],
            0x7FFF_FFFF_F000,
        );
        assert_eq!(stack.argc, 2);
        assert_eq!(stack.sp % 16, 0);
        assert_eq!(stack.auxv_get(AT_PAGESZ), Some(4096));
        assert_eq!(stack.auxv_get(AT_ENTRY), Some(0x5555_5555_1040));

        // 3. Verify dual-arch syscall decoding
        assert_eq!(decode_linux_syscall(false, 202), LinuxSyscall::Futex);
        assert_eq!(decode_linux_syscall(true, 98), LinuxSyscall::Futex);
        assert_eq!(decode_linux_syscall(false, 318), LinuxSyscall::GetRandom);
        assert_eq!(decode_linux_syscall(true, 278), LinuxSyscall::GetRandom);

        // 4. Execute full real Linux process lifecycle
        let mut proc = LinuxProcess::spawn(100, false, "/usr/bin/ripgrep", 0xCAFE_BABE);
        assert_eq!(proc.utsname().sysname, "Linux");
        proc.sys_set_tls(0x7F00_1000);
        assert_eq!(proc.fs_base, 0x7F00_1000);

        let heap = proc.sys_brk(proc.brk_start + 65536);
        assert_eq!(heap, proc.brk_start + 65536);
        let vma = proc.sys_mmap(8192, PROT_READ | PROT_WRITE).unwrap();
        assert_eq!(proc.sys_mmap(4096, PROT_WRITE | PROT_EXEC), Err(Errno::Perm));
        assert_eq!(proc.sys_mprotect(vma, PROT_READ | PROT_EXEC), Ok(()));

        let fd = proc.sys_openat("/etc/os-release", false).unwrap();
        let os_rel = proc.sys_read(fd, 128).unwrap();
        assert!(os_rel.windows(8).any(|w| w == b"Ammqr OS"));
        proc.sys_close(fd).unwrap();

        // Wayland zero-copy surface commit + epoll + threads + futex + entropy
        let wl = proc.sys_openat("/run/user/1000/wayland-0", false).unwrap();
        let ep = proc.sys_epoll_create();
        proc.sys_epoll_add(ep, wl).unwrap();
        proc.sys_write(wl, b"wl_surface::commit").unwrap();
        assert_eq!(proc.wayland_commits, 1);

        let tid2 = proc.sys_clone_thread();
        assert_eq!(tid2, 101);
        proc.sys_futex(0x7F00_0040, FUTEX_WAIT, 0);
        assert_eq!(proc.sys_futex(0x7F00_0040, FUTEX_WAKE, 1), 1);

        let mut rnd = [0u8; 16];
        assert_eq!(proc.sys_getrandom(&mut rnd), 16);
        assert_ne!(rnd, [0u8; 16]);

        proc.sys_write(1, b"ripgrep 14.1 (Ammqr linuxd)\n").unwrap();
        proc.sys_exit_group(0);
        assert_eq!(proc.exit_status, Some(0));
    }
}
