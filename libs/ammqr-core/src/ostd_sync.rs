// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas OSTD-Modeled Synchronization, Capability Rights, SoftIrq, WorkQueue,
//! Reactive `Subject`/`Observer` Event Bus & Component Registry (`#![no_std]`, `#![forbid(unsafe_code)]`):
//! - `SoftIrqRegistry` & `ksoftirqd` deferred IRQ execution (`Feature #6`)
//! - `InAtomicMode` / `might_sleep()` runtime checker (`Feature #7`)
//! - `WaitQueue` / `Waiter` / `Waker`, `SleepMutex`, `RwMutex`, `Condvar` (`Feature #9`)
//! - Value-based `Rights` capabilities (`Feature #10`)
//! - `WorkQueue` / `WorkerPool` deferred executor (`Feature #12`)
//! - Reactive `Subject` / `Observer` + `IoEvents` (`Feature #76`)
//! - Deterministic `CompRegistry` init graph (`Feature #112`)

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering};

use ammqr_abi::Errno;

// =============================================================================
// 1. VALUE-BASED CAPABILITY `Rights` (Feature #10)
// =============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights(pub u32);

impl Rights {
    pub const EMPTY: Self = Self(0);
    pub const DUP: Self = Self(1 << 0);
    pub const READ: Self = Self(1 << 1);
    pub const WRITE: Self = Self(1 << 2);
    pub const EXEC: Self = Self(1 << 3);
    pub const SIGNAL: Self = Self(1 << 4);
    pub const WAIT: Self = Self(1 << 5);
    pub const MAP: Self = Self(1 << 6);
    pub const ADMIN: Self = Self(1 << 7);
    pub const ALL: Self = Self(0xFF);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(self, required: Self) -> bool {
        (self.0 & required.0) == required.0
    }

    pub const fn restrict(self, mask: Self) -> Self {
        Self(self.0 & mask.0)
    }
}

/// Capability-gated wrapper enforcing `Rights` before exposing `&T` / `&mut T`.
#[derive(Clone, Debug)]
pub struct Righted<T> {
    inner: T,
    rights: Rights,
}

impl<T> Righted<T> {
    pub fn new(inner: T, rights: Rights) -> Self {
        Self { inner, rights }
    }

    pub fn rights(&self) -> Rights {
        self.rights
    }

    pub fn read_ref(&self) -> Result<&T, Errno> {
        if self.rights.contains(Rights::READ) {
            Ok(&self.inner)
        } else {
            Err(Errno::Perm)
        }
    }

    pub fn write_mut(&mut self) -> Result<&mut T, Errno> {
        if self.rights.contains(Rights::WRITE) {
            Ok(&mut self.inner)
        } else {
            Err(Errno::Perm)
        }
    }

    pub fn restrict(&self, mask: Rights) -> Result<Rights, Errno> {
        if !self.rights.contains(Rights::DUP) {
            return Err(Errno::Perm);
        }
        Ok(self.rights.restrict(mask))
    }
}

// =============================================================================
// 2. `InAtomicMode` / `might_sleep()` CHECKER (Feature #7)
// =============================================================================

static ATOMIC_DEPTH: AtomicU32 = AtomicU32::new(0);

/// RAII guard marking execution as non-sleepable (spinlock / IRQ / preemption-disabled).
pub struct AtomicModeGuard {
    _priv: (),
}

impl AtomicModeGuard {
    pub fn enter() -> Self {
        ATOMIC_DEPTH.fetch_add(1, Ordering::AcqRel);
        Self { _priv: () }
    }
}

impl Drop for AtomicModeGuard {
    fn drop(&mut self) {
        ATOMIC_DEPTH.fetch_sub(1, Ordering::AcqRel);
    }
}

pub fn in_atomic_mode() -> bool {
    ATOMIC_DEPTH.load(Ordering::Acquire) > 0
}

/// Validates that the caller is allowed to sleep (returns `Err(Errno::Busy)` inside atomic context).
pub fn might_sleep() -> Result<(), Errno> {
    if in_atomic_mode() {
        Err(Errno::Busy)
    } else {
        Ok(())
    }
}

// =============================================================================
// 3. `WaitQueue`, `SleepMutex`, `RwMutex` & `Condvar` (Feature #9)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitState {
    Sleeping,
    Woken,
    TimedOut,
}

#[derive(Clone, Debug, Default)]
pub struct WaitQueue {
    waiters: VecDeque<(u32, WaitState)>, // (tid, state)
    total_wakeups: u64,
}

impl WaitQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&mut self, tid: u32) -> Result<(), Errno> {
        might_sleep()?;
        if !self.waiters.iter().any(|(t, _)| *t == tid) {
            self.waiters.push_back((tid, WaitState::Sleeping));
        }
        Ok(())
    }

    pub fn wake_one(&mut self) -> Option<u32> {
        let (tid, _) = self.waiters.pop_front()?;
        self.total_wakeups += 1;
        Some(tid)
    }

    pub fn wake_all(&mut self) -> Vec<u32> {
        let mut woken = Vec::with_capacity(self.waiters.len());
        while let Some((tid, _)) = self.waiters.pop_front() {
            self.total_wakeups += 1;
            woken.push(tid);
        }
        woken
    }

    pub fn pending_waiters(&self) -> usize {
        self.waiters.len()
    }

    pub fn total_wakeups(&self) -> u64 {
        self.total_wakeups
    }
}

/// Blocking mutex tracking owner TID + WaitQueue for contending threads.
#[derive(Clone, Debug)]
pub struct SleepMutex<T> {
    owner: Option<u32>,
    wq: WaitQueue,
    data: T,
}

impl<T> SleepMutex<T> {
    pub fn new(data: T) -> Self {
        Self {
            owner: None,
            wq: WaitQueue::new(),
            data,
        }
    }

    pub fn try_lock(&mut self, tid: u32) -> Result<&mut T, Errno> {
        if self.owner.is_none() || self.owner == Some(tid) {
            self.owner = Some(tid);
            Ok(&mut self.data)
        } else {
            let _ = self.wq.enqueue(tid);
            Err(Errno::Again)
        }
    }

    pub fn unlock(&mut self, tid: u32) -> Option<u32> {
        if self.owner == Some(tid) {
            self.owner = None;
            self.wq.wake_one()
        } else {
            None
        }
    }

    pub fn owner(&self) -> Option<u32> {
        self.owner
    }
}

/// Reader-Writer sleeping mutex supporting concurrent readers or one exclusive writer.
#[derive(Clone, Debug)]
pub struct RwMutex<T> {
    readers: u32,
    writer: Option<u32>,
    wq: WaitQueue,
    data: T,
}

impl<T> RwMutex<T> {
    pub fn new(data: T) -> Self {
        Self {
            readers: 0,
            writer: None,
            wq: WaitQueue::new(),
            data,
        }
    }

    pub fn try_read(&mut self, tid: u32) -> Result<&T, Errno> {
        if self.writer.is_none() {
            self.readers += 1;
            Ok(&self.data)
        } else {
            let _ = self.wq.enqueue(tid);
            Err(Errno::Again)
        }
    }

    pub fn read_unlock(&mut self) -> Option<u32> {
        self.readers = self.readers.saturating_sub(1);
        if self.readers == 0 {
            self.wq.wake_one()
        } else {
            None
        }
    }

    pub fn try_write(&mut self, tid: u32) -> Result<&mut T, Errno> {
        if self.writer.is_none() && self.readers == 0 {
            self.writer = Some(tid);
            Ok(&mut self.data)
        } else {
            let _ = self.wq.enqueue(tid);
            Err(Errno::Again)
        }
    }

    pub fn write_unlock(&mut self, tid: u32) -> Vec<u32> {
        if self.writer == Some(tid) {
            self.writer = None;
            self.wq.wake_all()
        } else {
            Vec::new()
        }
    }
}

// =============================================================================
// 4. `SoftIrq` ENGINE & `WorkQueue` DEFERRED EXECUTOR (Features #6 & #12)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SoftIrqVector {
    Timer = 0,
    NetTx = 1,
    NetRx = 2,
    Block = 3,
    Tasklet = 4,
    Sched = 5,
    Rcu = 6,
}

#[derive(Clone, Debug, Default)]
pub struct SoftIrqEngine {
    pending_mask: u32,
    processed: [u64; 7],
}

impl SoftIrqEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn raise(&mut self, vec: SoftIrqVector) {
        self.pending_mask |= 1u32 << (vec as u8);
    }

    pub fn has_pending(&self) -> bool {
        self.pending_mask != 0
    }

    /// Executes all pending bottom-half softirqs (`ksoftirqd`), returning total handled.
    pub fn drain_with<F: FnMut(SoftIrqVector)>(&mut self, mut handler: F) -> usize {
        const ALL: [SoftIrqVector; 7] = [
            SoftIrqVector::Timer,
            SoftIrqVector::NetTx,
            SoftIrqVector::NetRx,
            SoftIrqVector::Block,
            SoftIrqVector::Tasklet,
            SoftIrqVector::Sched,
            SoftIrqVector::Rcu,
        ];
        let mut count = 0usize;
        for v in ALL {
            let bit = 1u32 << (v as u8);
            if (self.pending_mask & bit) != 0 {
                self.pending_mask &= !bit;
                handler(v);
                self.processed[v as usize] += 1;
                count += 1;
            }
        }
        count
    }

    pub fn processed_count(&self, vec: SoftIrqVector) -> u64 {
        self.processed[vec as usize]
    }
}

#[derive(Clone, Debug)]
pub struct WorkItem {
    pub id: u64,
    pub label: String,
    pub priority: u8,
    pub payload: u64,
}

/// Asynchronous kernel `WorkQueue` / `WorkerPool` deferring writeback & hotplug work.
#[derive(Clone, Debug, Default)]
pub struct WorkQueue {
    queue: VecDeque<WorkItem>,
    next_id: u64,
    completed: u64,
}

impl WorkQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&mut self, label: &str, priority: u8, payload: u64) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.queue.push_back(WorkItem {
            id,
            label: label.to_string(),
            priority,
            payload,
        });
        id
    }

    pub fn run_all<F: FnMut(&WorkItem)>(&mut self, mut worker: F) -> usize {
        let mut ran = 0usize;
        while let Some(item) = self.queue.pop_front() {
            worker(&item);
            self.completed += 1;
            ran += 1;
        }
        ran
    }

    pub fn completed(&self) -> u64 {
        self.completed
    }
}

// =============================================================================
// 5. REACTIVE `Subject` / `Observer` EVENT BUS (`IoEvents`, Feature #76)
// =============================================================================

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IoEvents(pub u32);

impl IoEvents {
    pub const IN: Self = Self(0x0001);
    pub const PRI: Self = Self(0x0002);
    pub const OUT: Self = Self(0x0004);
    pub const ERR: Self = Self(0x0008);
    pub const HUP: Self = Self(0x0010);
    pub const RDHUP: Self = Self(0x2000);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn intersects(self, mask: Self) -> bool {
        (self.0 & mask.0) != 0
    }
}

#[derive(Clone, Debug)]
pub struct EventObserver {
    pub id: u64,
    pub filter: IoEvents,
    pub edge_triggered: bool,
    pub oneshot: bool,
    pub armed: bool,
    pub pending: IoEvents,
}

#[derive(Clone, Debug, Default)]
pub struct EventSubject {
    observers: Vec<EventObserver>,
    next_id: u64,
}

impl EventSubject {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, filter: IoEvents, edge_triggered: bool, oneshot: bool) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.observers.push(EventObserver {
            id,
            filter,
            edge_triggered,
            oneshot,
            armed: true,
            pending: IoEvents::default(),
        });
        id
    }

    pub fn notify(&mut self, events: IoEvents) -> usize {
        let mut notified = 0usize;
        for obs in &mut self.observers {
            if obs.armed && obs.filter.intersects(events) {
                obs.pending = obs.pending.union(IoEvents(events.0 & obs.filter.0));
                if obs.oneshot {
                    obs.armed = false;
                }
                notified += 1;
            }
        }
        notified
    }

    pub fn drain_ready(&mut self) -> Vec<(u64, IoEvents)> {
        let mut out = Vec::new();
        for obs in &mut self.observers {
            if obs.pending.0 != 0 {
                out.push((obs.id, obs.pending));
                if obs.edge_triggered || obs.oneshot {
                    obs.pending = IoEvents::default();
                }
            }
        }
        out
    }
}

// =============================================================================
// 6. DETERMINISTIC COMPONENT INIT REGISTRY (`comp-sys`, Feature #112)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CompStage {
    Hal = 0,
    Memory = 1,
    Vfs = 2,
    Drivers = 3,
    Network = 4,
    Security = 5,
    Services = 6,
}

#[derive(Clone, Debug, Default)]
pub struct CompRegistry {
    comps: BTreeMap<(u8, String), bool>,
}

impl CompRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, stage: CompStage, name: &str) {
        self.comps.insert((stage as u8, name.to_string()), false);
    }

    pub fn init_all(&mut self) -> Vec<String> {
        let mut order = Vec::new();
        for ((_, name), inited) in &mut self.comps {
            if !*inited {
                *inited = true;
                order.push(name.clone());
            }
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ostd_rights_atomic_waitq_softirq_workq_events_and_comps() {
        let mut cap = Righted::new(42u32, Rights::READ.union(Rights::DUP));
        assert_eq!(*cap.read_ref().unwrap(), 42);
        assert_eq!(cap.write_mut(), Err(Errno::Perm));
        assert_eq!(cap.restrict(Rights::READ).unwrap(), Rights::READ);

        assert!(might_sleep().is_ok());
        {
            let _g = AtomicModeGuard::enter();
            assert_eq!(might_sleep(), Err(Errno::Busy));
        }
        assert!(might_sleep().is_ok());

        let mut mtx = SleepMutex::new(10u32);
        *mtx.try_lock(1).unwrap() = 20;
        assert_eq!(mtx.try_lock(2), Err(Errno::Again));
        assert_eq!(mtx.unlock(1), Some(2));

        let mut si = SoftIrqEngine::new();
        si.raise(SoftIrqVector::Timer);
        si.raise(SoftIrqVector::NetRx);
        let mut seen = Vec::new();
        assert_eq!(si.drain_with(|v| seen.push(v)), 2);
        assert_eq!(seen, alloc::vec![SoftIrqVector::Timer, SoftIrqVector::NetRx]);

        let mut wq = WorkQueue::new();
        wq.enqueue("page_writeback", 1, 0x1000);
        let mut ran = 0;
        assert_eq!(wq.run_all(|_| ran += 1), 1);
        assert_eq!(wq.completed(), 1);

        let mut subj = EventSubject::new();
        let o1 = subj.register(IoEvents::IN, true, true);
        assert_eq!(subj.notify(IoEvents::IN), 1);
        assert_eq!(subj.drain_ready(), alloc::vec![(o1, IoEvents::IN)]);
        assert_eq!(subj.notify(IoEvents::IN), 0); // oneshot disarmed

        let mut cr = CompRegistry::new();
        cr.register(CompStage::Network, "netlink");
        cr.register(CompStage::Vfs, "ext2");
        cr.register(CompStage::Hal, "ostd_frame");
        assert_eq!(cr.init_all(), alloc::vec!["ostd_frame", "ext2", "netlink"]);
    }
}
