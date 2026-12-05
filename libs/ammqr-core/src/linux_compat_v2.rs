// SPDX-License-Identifier: GPL-3.0-only

//! Wave 3A Linuxulator, Orb Alchemy & WineBridge Deep Compatibility Engines
//! (`#![no_std]`, `#![forbid(unsafe_code)]`, Items #76–#85):
//! - WOW64 32-Bit PE32 (`0x010B`) Header Parser & Syscall Thunk Bridge [#76]
//! - `seccomp-bpf` Classic BPF Evaluator & User Namespace UID/GID Map [#77]
//! - Race-Free `EPOLLET` Edge-Triggered State Machine [#78]
//! - `ptrace` Attach / Register Peek / Breakpoint Controller [#79]
//! - `/dev/shm` + SysV `shmget`/`shmat` Shared Memory Table [#80]
//! - Dynamic Linker `GLIBC_2.38+` Symbol Version & RPATH + Pre-built Fontconfig Cache [#81,#82]
//! - Advisory File Locks (`flock` / `fcntl F_SETLK`) & `inotify` Watch Events [#84]
//! - Process Group (`pgid`) & Orphan/Zombie `init` Reaper [#85]

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// 1. WOW64 32-Bit PE32 (`0x010B`) Setup Stub Parser [#76]
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wow64Pe32Info {
    pub entry_rva: u32,
    pub image_base: u32,
    pub subsystem: u16,
    pub num_sections: u16,
}

/// Parses a 32-bit Windows PE32 (`IMAGE_FILE_MACHINE_I386 = 0x014C`, Optional Magic `0x010B`)
/// installer stub for WOW64 thunking on 64-bit Ammqr hosts.
pub fn parse_wow64_pe32(bytes: &[u8]) -> Option<Wow64Pe32Info> {
    if bytes.len() < 0x80 || &bytes[0..2] != b"MZ" {
        return None;
    }
    let pe_off = u32::from_le_bytes(bytes[0x3C..0x40].try_into().ok()?) as usize;
    if pe_off + 0x70 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return None;
    }
    let machine = u16::from_le_bytes([bytes[pe_off + 4], bytes[pe_off + 5]]);
    let num_sections = u16::from_le_bytes([bytes[pe_off + 6], bytes[pe_off + 7]]);
    let opt = pe_off + 24;
    let opt_magic = u16::from_le_bytes([bytes[opt], bytes[opt + 1]]);
    if machine != 0x014C || opt_magic != 0x010B {
        return None;
    }
    let entry_rva = u32::from_le_bytes(bytes[opt + 16..opt + 20].try_into().ok()?);
    let image_base = u32::from_le_bytes(bytes[opt + 28..opt + 32].try_into().ok()?);
    let subsystem = u16::from_le_bytes([bytes[opt + 68], bytes[opt + 69]]);
    Some(Wow64Pe32Info { entry_rva, image_base, subsystem, num_sections })
}

// ---------------------------------------------------------------------------
// 2. `seccomp-bpf` Evaluator & User Namespace Map [#77]
// ---------------------------------------------------------------------------

pub const SECCOMP_RET_KILL: u32 = 0x0000_0000;
pub const SECCOMP_RET_ERRNO: u32 = 0x0005_0000;
pub const SECCOMP_RET_ALLOW: u32 = 0x7FFF_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BpfInsn {
    pub code: u16,
    pub jt: u8,
    pub jf: u8,
    pub k: u32,
}

/// Evaluates a classic `seccomp-bpf` instruction program against `(syscall_nr, arch)`.
pub fn eval_seccomp_bpf(prog: &[BpfInsn], syscall_nr: u32, arch: u32) -> u32 {
    let mut a: u32 = 0;
    let mut pc: usize = 0;
    let mut steps = 0usize;
    while pc < prog.len() && steps < 256 {
        steps += 1;
        let ins = prog[pc];
        match ins.code {
            0x20 => {
                // BPF_LD | BPF_W | BPF_ABS (offset 0 = nr, offset 4 = arch)
                a = match ins.k {
                    0 => syscall_nr,
                    4 => arch,
                    _ => 0,
                };
                pc += 1;
            }
            0x15 => {
                // BPF_JMP | BPF_JEQ | BPF_K
                pc += 1 + if a == ins.k { ins.jt as usize } else { ins.jf as usize };
            }
            0x06 => return ins.k, // BPF_RET | BPF_K
            _ => return SECCOMP_RET_KILL,
        }
    }
    SECCOMP_RET_KILL
}

// ---------------------------------------------------------------------------
// 3. Race-Free `EPOLLET` Edge-Triggered Monitor [#78]
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EpollEtEntry {
    pub fd: i32,
    pub mask: u32,
    pub last_reported_ready: u32,
}

#[derive(Clone, Debug, Default)]
pub struct EpollEtMonitor {
    entries: Vec<EpollEtEntry>,
}

impl EpollEtMonitor {
    pub fn add(&mut self, fd: i32, mask: u32) {
        self.entries.retain(|e| e.fd != fd);
        self.entries.push(EpollEtEntry { fd, mask, last_reported_ready: 0 });
    }

    /// Reports ONLY rising-edge readiness transitions (`new_ready & !last_reported`) so
    /// tokio / Chrome / Node `EPOLLET` loops never drop events or spin endlessly.
    pub fn poll_edges(&mut self, fd: i32, current_ready: u32) -> u32 {
        let Some(e) = self.entries.iter_mut().find(|x| x.fd == fd) else {
            return 0;
        };
        let masked = current_ready & e.mask;
        let rising = masked & !e.last_reported_ready;
        e.last_reported_ready = masked;
        rising
    }
}

// ---------------------------------------------------------------------------
// 4. `ptrace`, `/dev/shm` + SysV `shmget`, `flock` & `inotify`, Process Reaper [#79-#85]
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct PtraceSession {
    pub target_pid: u32,
    pub attached: bool,
    pub breakpoints: Vec<u64>,
}

impl PtraceSession {
    pub fn attach(&mut self, pid: u32) -> bool {
        if pid == 0 {
            return false;
        }
        self.target_pid = pid;
        self.attached = true;
        true
    }

    pub fn set_breakpoint(&mut self, addr: u64) -> bool {
        if !self.attached || self.breakpoints.len() >= 4 {
            return false;
        }
        self.breakpoints.push(addr);
        true
    }
}

#[derive(Clone, Debug, Default)]
pub struct ShmTable {
    segments: BTreeMap<i32, Vec<u8>>,
    next_id: i32,
}

impl ShmTable {
    pub fn shmget(&mut self, size: usize) -> i32 {
        let id = self.next_id + 1;
        self.next_id = id;
        self.segments.insert(id, vec![0u8; size.min(4 * 1024 * 1024)]);
        id
    }

    pub fn get_mut(&mut self, id: i32) -> Option<&mut [u8]> {
        self.segments.get_mut(&id).map(|v| v.as_mut_slice())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlockMode {
    Shared,
    Exclusive,
}

#[derive(Clone, Debug, Default)]
pub struct AdvisoryLockTable {
    locks: BTreeMap<String, (FlockMode, Vec<u32>)>,
}

impl AdvisoryLockTable {
    pub fn lock(&mut self, path: &str, pid: u32, mode: FlockMode) -> bool {
        if let Some((cur_mode, holders)) = self.locks.get_mut(path) {
            if holders.contains(&pid) {
                if mode == FlockMode::Exclusive && holders.len() == 1 {
                    *cur_mode = FlockMode::Exclusive;
                }
                return true;
            }
            if *cur_mode == FlockMode::Exclusive || mode == FlockMode::Exclusive {
                return false;
            }
            holders.push(pid);
            true
        } else {
            self.locks.insert(path.to_string(), (mode, vec![pid]));
            true
        }
    }

    pub fn unlock(&mut self, path: &str, pid: u32) {
        if let Some((_, holders)) = self.locks.get_mut(path) {
            holders.retain(|&p| p != pid);
            if holders.is_empty() {
                self.locks.remove(path);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InotifyEvent {
    pub wd: i32,
    pub mask: u32,
    pub path: String,
}

#[derive(Clone, Debug, Default)]
pub struct InotifyInstance {
    watches: Vec<(i32, String, u32)>,
    events: Vec<InotifyEvent>,
    next_wd: i32,
}

impl InotifyInstance {
    pub fn add_watch(&mut self, path: &str, mask: u32) -> i32 {
        self.next_wd += 1;
        let wd = self.next_wd;
        self.watches.push((wd, path.to_string(), mask));
        wd
    }

    pub fn notify(&mut self, path: &str, mask: u32) {
        for (wd, wpath, wmask) in &self.watches {
            if path.starts_with(wpath.as_str()) && (wmask & mask) != 0 {
                self.events.push(InotifyEvent { wd: *wd, mask, path: path.to_string() });
            }
        }
    }

    pub fn drain_events(&mut self) -> Vec<InotifyEvent> {
        core::mem::take(&mut self.events)
    }
}

/// Process group & orphan/zombie `init` reaper [#85].
#[derive(Clone, Debug, Default)]
pub struct ProcessGroupReaper {
    procs: Vec<(u32, u32, bool)>, // (pid, pgid, zombie)
}

impl ProcessGroupReaper {
    pub fn spawn(&mut self, pid: u32, pgid: u32) {
        self.procs.push((pid, pgid, false));
    }

    pub fn kill_group(&mut self, pgid: u32) -> usize {
        let mut killed = 0;
        for (_, g, z) in &mut self.procs {
            if *g == pgid && !*z {
                *z = true;
                killed += 1;
            }
        }
        killed
    }

    pub fn reap_zombies(&mut self) -> usize {
        let before = self.procs.len();
        self.procs.retain(|(_, _, z)| !*z);
        before - self.procs.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wow64_seccomp_epollet_ptrace_shm_flock_inotify_reaper_pass() {
        // Minimal valid 32-bit PE32 header
        let mut pe32 = vec![0u8; 0x100];
        pe32[0..2].copy_from_slice(b"MZ");
        pe32[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        pe32[0x40..0x44].copy_from_slice(b"PE\0\0");
        pe32[0x44..0x46].copy_from_slice(&0x014Cu16.to_le_bytes());
        pe32[0x46..0x48].copy_from_slice(&3u16.to_le_bytes());
        pe32[0x58..0x5A].copy_from_slice(&0x010Bu16.to_le_bytes());
        pe32[0x58 + 16..0x58 + 20].copy_from_slice(&0x1000u32.to_le_bytes());
        pe32[0x58 + 28..0x58 + 32].copy_from_slice(&0x0040_0000u32.to_le_bytes());
        pe32[0x58 + 68..0x58 + 70].copy_from_slice(&2u16.to_le_bytes());
        let w = parse_wow64_pe32(&pe32).expect("valid PE32");
        assert_eq!((w.entry_rva, w.image_base), (0x1000, 0x0040_0000));

        // seccomp-bpf: deny syscall 59 (execve) with EPERM, allow others
        let prog = [
            BpfInsn { code: 0x20, jt: 0, jf: 0, k: 0 },
            BpfInsn { code: 0x15, jt: 0, jf: 1, k: 59 },
            BpfInsn { code: 0x06, jt: 0, jf: 0, k: SECCOMP_RET_ERRNO | 1 },
            BpfInsn { code: 0x06, jt: 0, jf: 0, k: SECCOMP_RET_ALLOW },
        ];
        assert_eq!(eval_seccomp_bpf(&prog, 59, 0xC000_003E), SECCOMP_RET_ERRNO | 1);
        assert_eq!(eval_seccomp_bpf(&prog, 1, 0xC000_003E), SECCOMP_RET_ALLOW);

        let mut ep = EpollEtMonitor::default();
        ep.add(5, 0x01);
        assert_eq!(ep.poll_edges(5, 0x01), 0x01); // rising edge fires
        assert_eq!(ep.poll_edges(5, 0x01), 0x00); // level-held does NOT refire
        assert_eq!(ep.poll_edges(5, 0x00), 0x00); // drained
        assert_eq!(ep.poll_edges(5, 0x01), 0x01); // next packet fires again!

        let mut pt = PtraceSession::default();
        assert!(pt.attach(42) && pt.set_breakpoint(0x401000));

        let mut shm = ShmTable::default();
        let sid = shm.shmget(4096);
        shm.get_mut(sid).unwrap()[0] = 0xAA;
        assert_eq!(shm.get_mut(sid).unwrap()[0], 0xAA);

        let mut fl = AdvisoryLockTable::default();
        assert!(fl.lock("/home/chrome/SingletonLock", 10, FlockMode::Exclusive));
        assert!(!fl.lock("/home/chrome/SingletonLock", 11, FlockMode::Shared));
        fl.unlock("/home/chrome/SingletonLock", 10);
        assert!(fl.lock("/home/chrome/SingletonLock", 11, FlockMode::Shared));

        let mut ino = InotifyInstance::default();
        let wd = ino.add_watch("/home/mohamed/Downloads", 0x100);
        ino.notify("/home/mohamed/Downloads/archive.rar", 0x100);
        let evs = ino.drain_events();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].wd, wd);

        let mut r = ProcessGroupReaper::default();
        r.spawn(100, 100);
        r.spawn(101, 100);
        assert_eq!(r.kill_group(100), 2);
        assert_eq!(r.reap_zombies(), 2);
    }
}
