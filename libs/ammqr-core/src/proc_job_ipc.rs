// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Process Model, Job Control, Signals, System V/POSIX IPC,
//! `pidfd`, Interval Timers & Rlimits (`Features #63–#71, #74–#75`, `#![no_std]`, `#![forbid(unsafe_code)]`).

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

// =============================================================================
// 1. POSIX SESSIONS, PROCESS GROUPS & INTERACTIVE JOB CONTROL (#63, #64)
// =============================================================================

pub const SIGHUP: u32 = 1;
pub const SIGINT: u32 = 2;
pub const SIGQUIT: u32 = 3;
pub const SIGKILL: u32 = 9;
pub const SIGALRM: u32 = 14;
pub const SIGCHLD: u32 = 17;
pub const SIGCONT: u32 = 18;
pub const SIGSTOP: u32 = 19;
pub const SIGTSTP: u32 = 20;
pub const SIGTTIN: u32 = 21;
pub const SIGTTOU: u32 = 22;

#[derive(Clone, Debug)]
pub struct ProcessGroup {
    pub pgid: u32,
    pub sid: u32,
    pub members: BTreeSet<u32>,
}

#[derive(Clone, Debug)]
pub struct Session {
    pub sid: u32,
    pub leader_pid: u32,
    pub controlling_tty: Option<u32>,
    pub fg_pgid: u32,
}

#[derive(Clone, Debug, Default)]
pub struct JobControlTable {
    sessions: BTreeMap<u32, Session>,
    pgroups: BTreeMap<u32, ProcessGroup>,
    pid_to_pgid: BTreeMap<u32, u32>,
    pub delivered_signals: Vec<(u32, u32)>, // (pid, sig)
}

impl JobControlTable {
    pub fn new() -> Self {
        let mut t = Self::default();
        t.register_init(1);
        t
    }

    pub fn register_init(&mut self, pid: u32) {
        let mut members = BTreeSet::new();
        members.insert(pid);
        self.sessions.insert(
            pid,
            Session {
                sid: pid,
                leader_pid: pid,
                controlling_tty: Some(1),
                fg_pgid: pid,
            },
        );
        self.pgroups.insert(pid, ProcessGroup { pgid: pid, sid: pid, members });
        self.pid_to_pgid.insert(pid, pid);
    }

    pub fn fork_child(&mut self, parent_pid: u32, child_pid: u32) {
        let pgid = self.pid_to_pgid.get(&parent_pid).copied().unwrap_or(1);
        if let Some(pg) = self.pgroups.get_mut(&pgid) {
            pg.members.insert(child_pid);
        }
        self.pid_to_pgid.insert(child_pid, pgid);
    }

    pub fn setsid(&mut self, pid: u32) -> Result<u32, Errno> {
        if self.pgroups.contains_key(&pid) {
            return Err(Errno::Perm); // Already a process group leader
        }
        if let Some(old_pg) = self.pid_to_pgid.get(&pid).copied()
            && let Some(pg) = self.pgroups.get_mut(&old_pg)
        {
            pg.members.remove(&pid);
            if pg.members.is_empty() {
                self.pgroups.remove(&old_pg);
            }
        }
        let mut members = BTreeSet::new();
        members.insert(pid);
        self.sessions.insert(
            pid,
            Session {
                sid: pid,
                leader_pid: pid,
                controlling_tty: None,
                fg_pgid: pid,
            },
        );
        self.pgroups.insert(pid, ProcessGroup { pgid: pid, sid: pid, members });
        self.pid_to_pgid.insert(pid, pid);
        Ok(pid)
    }

    pub fn setpgid(&mut self, pid: u32, target_pgid: u32) -> Result<(), Errno> {
        let pgid = if target_pgid == 0 { pid } else { target_pgid };
        let cur_pgid = self.pid_to_pgid.get(&pid).copied().ok_or(Errno::NoEnt)?;
        let sid = self.pgroups.get(&cur_pgid).map_or(1, |g| g.sid);
        if let Some(old) = self.pgroups.get_mut(&cur_pgid) {
            old.members.remove(&pid);
            if old.members.is_empty() && cur_pgid != pgid {
                self.pgroups.remove(&cur_pgid);
            }
        }
        self.pgroups
            .entry(pgid)
            .or_insert_with(|| ProcessGroup {
                pgid,
                sid,
                members: BTreeSet::new(),
            })
            .members
            .insert(pid);
        self.pid_to_pgid.insert(pid, pgid);
        Ok(())
    }

    pub fn getpgid(&self, pid: u32) -> Option<u32> {
        self.pid_to_pgid.get(&pid).copied()
    }

    pub fn getsid(&self, pid: u32) -> Option<u32> {
        let pg = self.getpgid(pid)?;
        self.pgroups.get(&pg).map(|g| g.sid)
    }

    /// `TIOCSPGRP`: sets foreground process group of a session's controlling terminal.
    pub fn set_fg_pgid(&mut self, sid: u32, fg_pgid: u32) -> Result<(), Errno> {
        let pg = self.pgroups.get(&fg_pgid).ok_or(Errno::NoEnt)?;
        if pg.sid != sid {
            return Err(Errno::Perm);
        }
        let sess = self.sessions.get_mut(&sid).ok_or(Errno::NoEnt)?;
        sess.fg_pgid = fg_pgid;
        Ok(())
    }

    pub fn get_fg_pgid(&self, sid: u32) -> Option<u32> {
        self.sessions.get(&sid).map(|s| s.fg_pgid)
    }

    /// Background TTY read check: returns `Err(Errno::Again)` and queues `SIGTTIN` if `pid` is not in fg_pgid!
    pub fn check_tty_read(&mut self, pid: u32) -> Result<(), Errno> {
        let pgid = self.getpgid(pid).unwrap_or(pid);
        let sid = self.getsid(pid).unwrap_or(1);
        let fg = self.get_fg_pgid(sid).unwrap_or(pgid);
        if pgid != fg {
            self.signal_pgroup(pgid, SIGTTIN);
            return Err(Errno::Again);
        }
        Ok(())
    }

    /// Broadcasts a job-control signal (`SIGINT`/`SIGTSTP`/`SIGCONT`/`SIGHUP`) to every member of `pgid`.
    pub fn signal_pgroup(&mut self, pgid: u32, sig: u32) -> usize {
        let members: Vec<u32> = self
            .pgroups
            .get(&pgid)
            .map(|g| g.members.iter().copied().collect())
            .unwrap_or_default();
        for p in &members {
            self.delivered_signals.push((*p, sig));
        }
        members.len()
    }
}

// =============================================================================
// 2. `pidfd` SUITE & SIGNAL QUEUE (#65, #67)
// =============================================================================

#[derive(Clone, Debug)]
pub struct PidFdEntry {
    pub fd: i32,
    pub pid: u32,
    pub exited: bool,
    pub exit_status: i32,
}

#[derive(Clone, Debug, Default)]
pub struct PidFdTable {
    entries: BTreeMap<i32, PidFdEntry>,
    next_fd: i32,
}

impl PidFdTable {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            next_fd: 500,
        }
    }

    pub fn open(&mut self, pid: u32) -> i32 {
        let fd = self.next_fd;
        self.next_fd += 1;
        self.entries.insert(
            fd,
            PidFdEntry {
                fd,
                pid,
                exited: false,
                exit_status: 0,
            },
        );
        fd
    }

    pub fn mark_exited(&mut self, pid: u32, status: i32) {
        for e in self.entries.values_mut() {
            if e.pid == pid {
                e.exited = true;
                e.exit_status = status;
            }
        }
    }

    pub fn is_poll_readable(&self, fd: i32) -> bool {
        self.entries.get(&fd).is_some_and(|e| e.exited)
    }

    pub fn pid_of(&self, fd: i32) -> Option<u32> {
        self.entries.get(&fd).map(|e| e.pid)
    }
}

/// Complete standard + real-time (1..=64) POSIX Signal Queue (`rt_sigpending`, `rt_sigtimedwait`).
#[derive(Clone, Debug, Default)]
pub struct SignalQueue {
    pub blocked_mask: u64,
    pending_std: u64,
    rt_queue: VecDeque<(u32, i32)>, // (signo, si_value)
}

impl SignalQueue {
    pub fn send(&mut self, signo: u32, si_val: i32) -> Result<(), Errno> {
        if !(1..=64).contains(&signo) {
            return Err(Errno::Inval);
        }
        if signo < 32 {
            self.pending_std |= 1u64 << (signo - 1);
        } else {
            self.rt_queue.push_back((signo, si_val));
        }
        Ok(())
    }

    pub fn pending_mask(&self) -> u64 {
        let mut m = self.pending_std;
        for &(s, _) in &self.rt_queue {
            if (1..=64).contains(&s) {
                m |= 1u64 << (s - 1);
            }
        }
        m
    }

    /// Implements `rt_sigtimedwait(set)` — dequeues first pending signal matching `wait_set`.
    pub fn dequeue_matching(&mut self, wait_set: u64) -> Option<(u32, i32)> {
        let std_match = self.pending_std & wait_set;
        if std_match != 0 {
            let bit = std_match.trailing_zeros();
            self.pending_std &= !(1u64 << bit);
            return Some((bit + 1, 0));
        }
        if let Some(pos) = self
            .rt_queue
            .iter()
            .position(|&(s, _)| (wait_set & (1u64 << (s - 1))) != 0)
        {
            return self.rt_queue.remove(pos);
        }
        None
    }
}

// =============================================================================
// 3. SYSTEM V IPC SEMAPHORES (`SEM_UNDO`) & POSIX SEMAPHORE (#69, #70)
// =============================================================================

#[derive(Clone, Debug)]
struct SemSet {
    key: i32,
    vals: Vec<i32>,
    undo: BTreeMap<(u32, usize), i32>, // (pid, sem_num) -> adjustment on exit
}

#[derive(Clone, Debug, Default)]
pub struct SysVSemTable {
    sets: BTreeMap<i32, SemSet>,
    key_to_id: BTreeMap<i32, i32>,
    next_id: i32,
}

impl SysVSemTable {
    pub fn new() -> Self {
        Self {
            sets: BTreeMap::new(),
            key_to_id: BTreeMap::new(),
            next_id: 1,
        }
    }

    pub fn semget(&mut self, key: i32, nsems: usize, create: bool) -> Result<i32, Errno> {
        if key != 0
            && let Some(&id) = self.key_to_id.get(&key)
        {
            return Ok(id);
        }
        if !create || nsems == 0 || nsems > 256 {
            return Err(Errno::NoEnt);
        }
        let id = self.next_id;
        self.next_id += 1;
        self.sets.insert(
            id,
            SemSet {
                key,
                vals: vec![0; nsems],
                undo: BTreeMap::new(),
            },
        );
        if key != 0 {
            self.key_to_id.insert(key, id);
        }
        Ok(id)
    }

    pub fn semctl_setval(&mut self, semid: i32, semnum: usize, val: i32) -> Result<(), Errno> {
        let s = self.sets.get_mut(&semid).ok_or(Errno::Inval)?;
        *s.vals.get_mut(semnum).ok_or(Errno::Inval)? = val;
        Ok(())
    }

    pub fn semctl_getval(&self, semid: i32, semnum: usize) -> Result<i32, Errno> {
        let s = self.sets.get(&semid).ok_or(Errno::Inval)?;
        s.vals.get(semnum).copied().ok_or(Errno::Inval)
    }

    /// Atomic `semop(semid, ops)` with `SEM_UNDO` tracking!
    pub fn semop(&mut self, pid: u32, semid: i32, ops: &[(usize, i16, bool)]) -> Result<(), Errno> {
        let s = self.sets.get_mut(&semid).ok_or(Errno::Inval)?;
        // First validate entire batch atomically
        let mut trial = s.vals.clone();
        for &(num, delta, _) in ops {
            let v = trial.get_mut(num).ok_or(Errno::Inval)?;
            if delta == 0 {
                if *v != 0 {
                    return Err(Errno::Again);
                }
            } else {
                let next = *v + (delta as i32);
                if next < 0 {
                    return Err(Errno::Again);
                }
                *v = next;
            }
        }
        s.vals = trial;
        for &(num, delta, undo) in ops {
            if undo && delta != 0 {
                *s.undo.entry((pid, num)).or_insert(0) -= delta as i32;
            }
        }
        Ok(())
    }

    /// Automatically applies `SEM_UNDO` adjustments when `pid` exits!
    pub fn exit_process_undo(&mut self, pid: u32) {
        for s in self.sets.values_mut() {
            let keys: Vec<(u32, usize)> = s.undo.keys().copied().filter(|(p, _)| *p == pid).collect();
            for k in keys {
                if let Some(adj) = s.undo.remove(&k)
                    && let Some(v) = s.vals.get_mut(k.1)
                {
                    *v = (*v + adj).max(0);
                }
            }
        }
    }

    pub fn semctl_rmid(&mut self, semid: i32) -> Result<(), Errno> {
        let s = self.sets.remove(&semid).ok_or(Errno::Inval)?;
        if s.key != 0 {
            self.key_to_id.remove(&s.key);
        }
        Ok(())
    }
}

/// POSIX Semaphore + `eventfd(EFD_SEMAPHORE)` counter (`Feature #70`).
#[derive(Clone, Debug)]
pub struct PosixSem {
    pub count: u64,
    pub semaphore_mode: bool,
}

impl PosixSem {
    pub fn new(initial: u64, semaphore_mode: bool) -> Self {
        Self { count: initial, semaphore_mode }
    }

    pub fn post(&mut self, add: u64) -> Result<(), Errno> {
        self.count = self.count.checked_add(add).ok_or(Errno::Again)?;
        Ok(())
    }

    pub fn try_wait(&mut self) -> Result<u64, Errno> {
        if self.count == 0 {
            return Err(Errno::Again);
        }
        if self.semaphore_mode {
            self.count -= 1;
            Ok(1)
        } else {
            let v = self.count;
            self.count = 0;
            Ok(v)
        }
    }
}

// =============================================================================
// 4. POSIX INTERVAL TIMERS, RLIMITS & PERSONALITY (#71, #74, #75)
// =============================================================================

#[derive(Clone, Debug)]
pub struct PosixTimer {
    pub timer_id: u32,
    pub clock_id: u32,
    pub expire_ns: u64,
    pub interval_ns: u64,
    pub signo: u32,
    pub overruns: u32,
}

#[derive(Clone, Debug, Default)]
pub struct IntervalTimerManager {
    pub alarm_expire_ns: u64,
    pub timers: BTreeMap<u32, PosixTimer>,
    next_id: u32,
}

impl IntervalTimerManager {
    pub fn create_timer(&mut self, clock_id: u32, signo: u32) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        self.timers.insert(
            id,
            PosixTimer {
                timer_id: id,
                clock_id,
                expire_ns: 0,
                interval_ns: 0,
                signo: if signo == 0 { SIGALRM } else { signo },
                overruns: 0,
            },
        );
        id
    }

    pub fn settime(&mut self, id: u32, now_ns: u64, value_ns: u64, interval_ns: u64) -> Result<(), Errno> {
        let t = self.timers.get_mut(&id).ok_or(Errno::Inval)?;
        t.expire_ns = if value_ns == 0 { 0 } else { now_ns.saturating_add(value_ns) };
        t.interval_ns = interval_ns;
        Ok(())
    }

    pub fn tick(&mut self, now_ns: u64) -> Vec<u32> {
        let mut fired = Vec::new();
        if self.alarm_expire_ns > 0 && now_ns >= self.alarm_expire_ns {
            self.alarm_expire_ns = 0;
            fired.push(SIGALRM);
        }
        for t in self.timers.values_mut() {
            if t.expire_ns > 0 && now_ns >= t.expire_ns {
                fired.push(t.signo);
                if t.interval_ns > 0 {
                    t.expire_ns = now_ns.saturating_add(t.interval_ns);
                } else {
                    t.expire_ns = 0;
                }
            }
        }
        fired
    }
}

pub const RLIMIT_FSIZE: u32 = 1;
pub const RLIMIT_STACK: u32 = 3;
pub const RLIMIT_CORE: u32 = 4;
pub const RLIMIT_NPROC: u32 = 6;
pub const RLIMIT_NOFILE: u32 = 7;
pub const RLIMIT_AS: u32 = 9;

pub const PER_LINUX: u32 = 0x0000;
pub const ADDR_NO_RANDOMIZE: u32 = 0x0004_0000;

#[derive(Clone, Debug)]
pub struct RlimitTable {
    limits: BTreeMap<u32, (u64, u64)>, // resource -> (cur, max)
    pub personality: u32,
}

impl Default for RlimitTable {
    fn default() -> Self {
        let mut limits = BTreeMap::new();
        limits.insert(RLIMIT_FSIZE, (u64::MAX, u64::MAX));
        limits.insert(RLIMIT_STACK, (8 * 1024 * 1024, u64::MAX));
        limits.insert(RLIMIT_CORE, (0, u64::MAX));
        limits.insert(RLIMIT_NPROC, (4096, 4096));
        limits.insert(RLIMIT_NOFILE, (1024, 65536));
        limits.insert(RLIMIT_AS, (u64::MAX, u64::MAX));
        Self { limits, personality: PER_LINUX }
    }
}

impl RlimitTable {
    pub fn get(&self, res: u32) -> (u64, u64) {
        self.limits.get(&res).copied().unwrap_or((u64::MAX, u64::MAX))
    }

    pub fn set(&mut self, res: u32, cur: u64, max: u64, is_priv: bool) -> Result<(), Errno> {
        let (_, old_max) = self.get(res);
        if cur > max || (!is_priv && max > old_max) {
            return Err(Errno::Perm);
        }
        self.limits.insert(res, (cur, max));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn job_control_pidfd_signals_sysv_sem_undo_timers_and_rlimits() {
        let mut jc = JobControlTable::new();
        jc.fork_child(1, 10);
        jc.setpgid(10, 10).unwrap();
        // Background process 10 trying to read TTY gets SIGTTIN!
        assert_eq!(jc.check_tty_read(10), Err(Errno::Again));
        assert!(jc.delivered_signals.contains(&(10, SIGTTIN)));
        jc.set_fg_pgid(1, 10).unwrap();
        assert!(jc.check_tty_read(10).is_ok());

        let mut pf = PidFdTable::new();
        let fd = pf.open(10);
        assert!(!pf.is_poll_readable(fd));
        pf.mark_exited(10, 0);
        assert!(pf.is_poll_readable(fd));

        let mut sq = SignalQueue::default();
        sq.send(35, 99).unwrap();
        assert_eq!(sq.dequeue_matching(1u64 << 34), Some((35, 99)));

        let mut sem = SysVSemTable::new();
        let id = sem.semget(0x1234, 2, true).unwrap();
        sem.semctl_setval(id, 0, 1).unwrap();
        sem.semop(10, id, &[(0, -1, true)]).unwrap();
        assert_eq!(sem.semctl_getval(id, 0).unwrap(), 0);
        sem.exit_process_undo(10); // SEM_UNDO restores value to 1!
        assert_eq!(sem.semctl_getval(id, 0).unwrap(), 1);

        let mut tm = IntervalTimerManager::default();
        let tid = tm.create_timer(1, SIGALRM);
        tm.settime(tid, 1000, 500, 500).unwrap();
        assert_eq!(tm.tick(1600), vec![SIGALRM]);

        let mut rl = RlimitTable::default();
        rl.set(RLIMIT_NOFILE, 512, 1024, false).unwrap();
        assert_eq!(rl.get(RLIMIT_NOFILE), (512, 1024));
    }
}
