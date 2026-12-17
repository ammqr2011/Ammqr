// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Unified Event Multiplexer (`kqueue` / `kevent64` / `kevent_qos`)**
//! (`bsd/kern/kern_event.c`) & **Turnstile-Backed Fast Userspace Locks (`ulock` / `os_unfair_lock`)**
//! (`bsd/kern/sys_ulock.c`, `#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Unifies FD readiness, VNode filesystem mutation alerts, process lifecycle events,
//! signals, coalescing high-res timers, IPC port readiness, user triggers, and Jetsam
//! memory-pressure alerts under ONE O(1) kernel event queue with QoS propagation!

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

use ammqr_abi::{Errno, QosClass};

use crate::turnstile::{TurnstileKind, TurnstileTable, qos_rank};

// Event filter constants (matching XNU `sys/event.h` semantics)
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i16)]
pub enum EvFilter {
    Read = -1,
    Write = -2,
    Vnode = -4,
    Proc = -5,
    Signal = -6,
    Timer = -7,
    MachPort = -8,
    User = -10,
    MemoryStatus = -14,
}

// EV_ flags
pub const EV_ADD: u16 = 0x0001;
pub const EV_DELETE: u16 = 0x0002;
pub const EV_ENABLE: u16 = 0x0004;
pub const EV_ONESHOT: u16 = 0x0010;
pub const EV_CLEAR: u16 = 0x0020;

// VNode / Proc / MemoryStatus filter flags
pub const NOTE_DELETE: u32 = 0x0001;
pub const NOTE_WRITE: u32 = 0x0002;
pub const NOTE_EXTEND: u32 = 0x0004;
pub const NOTE_ATTRIB: u32 = 0x0008;
pub const NOTE_RENAME: u32 = 0x0020;
pub const NOTE_EXIT: u32 = 0x8000_0000;
pub const NOTE_FORK: u32 = 0x4000_0000;
pub const NOTE_EXEC: u32 = 0x2000_0000;
pub const NOTE_MEMORYSTATUS_PRESSURE_WARN: u32 = 0x0002;
pub const NOTE_MEMORYSTATUS_PRESSURE_CRITICAL: u32 = 0x0004;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KEventQos {
    pub ident: u64,
    pub filter: EvFilter,
    pub flags: u16,
    pub fflags: u32,
    pub data: i64,
    pub udata: u64,
    pub qos: QosClass,
}

impl KEventQos {
    pub const fn new(ident: u64, filter: EvFilter, flags: u16, fflags: u32, qos: QosClass) -> Self {
        Self {
            ident,
            filter,
            flags,
            fflags,
            data: 0,
            udata: 0,
            qos,
        }
    }
}

#[derive(Clone, Debug)]
struct KNote {
    ev: KEventQos,
    enabled: bool,
    pending_fflags: u32,
    pending_data: i64,
    triggered: bool,
    timer_deadline_ns: u64,
    timer_slack_ns: u64,
}

/// One XNU `kqueue` instance supporting QoS-ordered event delivery (`kevent_qos`).
#[derive(Clone, Debug)]
pub struct KQueue {
    pub id: u32,
    notes: BTreeMap<(EvFilter, u64), KNote>,
    ready_order: VecDeque<(EvFilter, u64)>,
    delivered_count: u64,
    peak_qos_delivered: QosClass,
}

impl Default for KQueue {
    fn default() -> Self {
        Self::new(0)
    }
}

impl KQueue {
    pub fn new(id: u32) -> Self {
        Self {
            id,
            notes: BTreeMap::new(),
            ready_order: VecDeque::new(),
            delivered_count: 0,
            peak_qos_delivered: QosClass::Background,
        }
    }

    /// Registers, updates, or deletes a filter (`kevent_qos` changelist).
    pub fn apply_change(&mut self, ev: KEventQos, now_ns: u64) -> Result<(), Errno> {
        let key = (ev.filter, ev.ident);
        if (ev.flags & EV_DELETE) != 0 {
            self.notes.remove(&key);
            self.ready_order.retain(|k| *k != key);
            return Ok(());
        }
        if (ev.flags & EV_ADD) != 0 {
            let deadline = if ev.filter == EvFilter::Timer {
                now_ns.saturating_add(ev.data.max(0) as u64)
            } else {
                0
            };
            self.notes.insert(
                key,
                KNote {
                    ev,
                    enabled: true,
                    pending_fflags: 0,
                    pending_data: 0,
                    triggered: false,
                    timer_deadline_ns: deadline,
                    timer_slack_ns: (ev.fflags as u64) * 1_000, // microseconds -> ns coalescing slack
                },
            );
            return Ok(());
        }
        if let Some(note) = self.notes.get_mut(&key)
            && (ev.flags & EV_ENABLE) != 0
        {
            note.enabled = true;
        }
        Ok(())
    }

    /// Fires an event into matching knotes (`VNode`, `Proc`, `MachPort`, `Read`, `MemoryStatus`, `User`).
    pub fn trigger(
        &mut self,
        filter: EvFilter,
        ident: u64,
        fflags: u32,
        data: i64,
        override_qos: Option<QosClass>,
    ) -> bool {
        let key = (filter, ident);
        let Some(note) = self.notes.get_mut(&key) else {
            return false;
        };
        if !note.enabled {
            return false;
        }
        // Check interest bitmask when fflags were requested on registration
        if note.ev.fflags != 0 && fflags != 0 && (note.ev.fflags & fflags) == 0 {
            return false;
        }
        note.pending_fflags |= fflags;
        note.pending_data = data;
        if let Some(q) = override_qos
            && qos_rank(q) > qos_rank(note.ev.qos)
        {
            note.ev.qos = q;
        }
        if !note.triggered {
            note.triggered = true;
            self.ready_order.push_back(key);
        }
        true
    }

    /// Expires all `EVFILT_TIMER` knotes whose coalesced deadline `<= now_ns`.
    pub fn poll_timers(&mut self, now_ns: u64) -> usize {
        let mut fired = 0usize;
        let keys: Vec<(EvFilter, u64)> = self
            .notes
            .iter()
            .filter_map(|(&k, n)| {
                if k.0 == EvFilter::Timer && n.enabled && now_ns >= n.timer_deadline_ns {
                    Some(k)
                } else {
                    None
                }
            })
            .collect();
        for key in keys {
            if let Some(note) = self.notes.get_mut(&key) {
                note.pending_data += 1;
                if !note.triggered {
                    note.triggered = true;
                    self.ready_order.push_back(key);
                    fired += 1;
                }
                if (note.ev.flags & EV_ONESHOT) == 0 && note.ev.data > 0 {
                    note.timer_deadline_ns = now_ns
                        .saturating_add(note.ev.data as u64)
                        .saturating_add(note.timer_slack_ns / 2);
                }
            }
        }
        fired
    }

    /// Drains up to `max_events` triggered events sorted by highest `QosClass` first
    /// (`kevent_qos` QoS-propagating wakeup!), returning `(events, highest_wakeup_qos)`.
    pub fn drain_qos(&mut self, max_events: usize) -> (Vec<KEventQos>, QosClass) {
        let mut collected = Vec::new();
        while collected.len() < max_events {
            let Some(key) = self.ready_order.pop_front() else {
                break;
            };
            let remove_oneshot = {
                let Some(note) = self.notes.get_mut(&key) else {
                    continue;
                };
                if !note.triggered {
                    continue;
                }
                let mut out = note.ev;
                out.fflags = note.pending_fflags;
                out.data = note.pending_data;
                collected.push(out);
                note.triggered = false;
                if (note.ev.flags & EV_CLEAR) != 0 {
                    note.pending_fflags = 0;
                    note.pending_data = 0;
                }
                (note.ev.flags & EV_ONESHOT) != 0
            };
            if remove_oneshot {
                self.notes.remove(&key);
            }
        }
        // Deliver highest-QoS events first so Workloops run interactive/realtime work immediately!
        collected.sort_by_key(|a| core::cmp::Reverse(qos_rank(a.qos)));
        let wake_qos = collected
            .first()
            .map(|e| e.qos)
            .unwrap_or(QosClass::Background);
        self.delivered_count += collected.len() as u64;
        if qos_rank(wake_qos) > qos_rank(self.peak_qos_delivered) {
            self.peak_qos_delivered = wake_qos;
        }
        (collected, wake_qos)
    }

    pub fn registered_count(&self) -> usize {
        self.notes.len()
    }

    pub fn delivered_count(&self) -> u64 {
        self.delivered_count
    }
}

// =============================================================================
// XNU `ulock_wait` / `ulock_wake` (`UL_UNFAIR_LOCK` WITH TURNSTILE PI!)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UlockOp {
    CompareAndWait = 1,
    UnfairLock = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UlockWaitResult {
    pub blocked: bool,
    pub owner_promoted_to: Option<QosClass>,
}

/// XNU `sys_ulock.c`-modeled fast userspace synchronization registry wired directly
/// to `TurnstileTable` so `os_unfair_lock` contention automatically donates QoS!
#[derive(Clone, Debug, Default)]
pub struct UlockTable {
    turnstiles: TurnstileTable,
    waits: u64,
    wakes: u64,
}

impl UlockTable {
    pub const fn new() -> Self {
        Self {
            turnstiles: TurnstileTable::new(),
            waits: 0,
            wakes: 0,
        }
    }

    /// Computes a deterministic wait object key `(aspace_id << 48) ^ uaddr`.
    #[inline]
    fn key(aspace_id: u64, uaddr: u64) -> u64 {
        (aspace_id.wrapping_mul(0x9E37_79B9_7F4A_7C15)) ^ uaddr
    }

    /// Implements `ulock_wait(UL_UNFAIR_LOCK | UL_COMPARE_AND_WAIT)`:
    /// Atomically verifies `*uaddr == expected` (passed as `current_word`); if matched,
    /// blocks `waiter_tid` on the Turnstile owned by `owner_tid` (for `UnfairLock`),
    /// propagating priority transitively!
    #[allow(clippy::too_many_arguments)]
    pub fn ulock_wait(
        &mut self,
        aspace_id: u64,
        uaddr: u64,
        op: UlockOp,
        current_word: u32,
        expected_word: u32,
        waiter_tid: u32,
        waiter_qos: QosClass,
        owner_tid: Option<u32>,
    ) -> UlockWaitResult {
        if current_word != expected_word {
            return UlockWaitResult {
                blocked: false,
                owner_promoted_to: None,
            };
        }
        let obj = Self::key(aspace_id, uaddr);
        let eff_owner = match op {
            UlockOp::UnfairLock => owner_tid,
            UlockOp::CompareAndWait => None,
        };
        let updates = self.turnstiles.block_waiter(
            obj,
            TurnstileKind::UserUlock,
            eff_owner,
            waiter_tid,
            waiter_qos,
        );
        self.waits += 1;
        let owner_promoted_to = eff_owner.and_then(|o| {
            updates
                .iter()
                .find(|(tid, _)| *tid == o)
                .map(|(_, q)| *q)
        });
        UlockWaitResult {
            blocked: true,
            owner_promoted_to,
        }
    }

    /// Implements `ulock_wake`: wakes either the highest-QoS waiter (`wake_all = false`,
    /// handing off lock ownership for `UnfairLock`) or all waiters (`wake_all = true`).
    pub fn ulock_wake(
        &mut self,
        aspace_id: u64,
        uaddr: u64,
        op: UlockOp,
        wake_all: bool,
    ) -> Vec<u32> {
        let obj = Self::key(aspace_id, uaddr);
        if wake_all {
            let woken = self.turnstiles.wake_all(obj);
            self.wakes += woken.len() as u64;
            woken
        } else if let Some((tid, _)) = self
            .turnstiles
            .wake_one(obj, op == UlockOp::UnfairLock)
        {
            self.wakes += 1;
            alloc::vec![tid]
        } else {
            Vec::new()
        }
    }

    pub fn effective_qos(&self, tid: u32) -> QosClass {
        self.turnstiles.effective_qos(tid)
    }

    pub fn stats(&self) -> (u64, u64) {
        (self.waits, self.wakes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kqueue_multiplexes_vnode_timer_port_and_memorystatus_by_qos() {
        let mut kq = KQueue::new(1);
        kq.apply_change(
            KEventQos::new(10, EvFilter::Vnode, EV_ADD | EV_CLEAR, NOTE_WRITE | NOTE_RENAME, QosClass::Background),
            1_000,
        ).unwrap();
        kq.apply_change(
            KEventQos::new(20, EvFilter::MachPort, EV_ADD, 0, QosClass::Interactive),
            1_000,
        ).unwrap();
        kq.apply_change(
            KEventQos::new(30, EvFilter::MemoryStatus, EV_ADD | EV_ONESHOT, NOTE_MEMORYSTATUS_PRESSURE_CRITICAL, QosClass::Realtime),
            1_000,
        ).unwrap();
        let mut timer = KEventQos::new(40, EvFilter::Timer, EV_ADD, 500, QosClass::Normal);
        timer.data = 5_000;
        kq.apply_change(timer, 1_000).unwrap();

        assert!(kq.trigger(EvFilter::Vnode, 10, NOTE_WRITE, 1, None));
        assert!(kq.trigger(EvFilter::MachPort, 20, 0, 64, None));
        assert!(kq.trigger(EvFilter::MemoryStatus, 30, NOTE_MEMORYSTATUS_PRESSURE_CRITICAL, 1, None));
        assert_eq!(kq.poll_timers(7_000), 1);

        let (evs, wake_qos) = kq.drain_qos(8);
        assert_eq!(evs.len(), 4);
        assert_eq!(wake_qos, QosClass::Realtime);
        // Must be ordered strictly highest QoS first!
        assert_eq!(evs[0].filter, EvFilter::MemoryStatus);
        assert_eq!(evs[1].filter, EvFilter::MachPort);
        assert_eq!(evs[2].filter, EvFilter::Timer);
        assert_eq!(evs[3].filter, EvFilter::Vnode);
        // ONESHOT MemoryStatus filter auto-removed!
        assert_eq!(kq.registered_count(), 3);
    }

    #[test]
    fn ulock_unfair_lock_donates_qos_via_turnstile() {
        let mut ul = UlockTable::new();
        let res = ul.ulock_wait(
            1,
            0x7000_1000,
            UlockOp::UnfairLock,
            5,
            5,
            99,
            QosClass::Realtime,
            Some(5),
        );
        assert!(res.blocked);
        assert_eq!(res.owner_promoted_to, Some(QosClass::Realtime));
        assert_eq!(ul.effective_qos(5), QosClass::Realtime);

        let woken = ul.ulock_wake(1, 0x7000_1000, UlockOp::UnfairLock, false);
        assert_eq!(woken, alloc::vec![99]);
        assert_eq!(ul.effective_qos(5), QosClass::Normal);
    }
}
