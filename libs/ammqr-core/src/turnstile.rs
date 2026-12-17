// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Turnstiles** (`osfmk/kern/turnstile.c`, `#![no_std]`, `#![forbid(unsafe_code)]`):
//!
//! Solves multi-hop priority & QoS inversion across blocking mutexes, `ulock`s,
//! IPC ports, and workloops via **transitive priority inheritance chains**:
//!
//!   `T_high (Realtime)` waits on `Lock A` (owned by `T_mid`)
//!     -> `T_mid` waits on `Lock B` (owned by `T_low`)
//!       -> `TurnstileTable` walks the dependency chain (cycle-safe, max depth 16)
//!          and promotes BOTH `T_mid` and `T_low` to `Realtime` immediately!
//!
//! When `T_low` releases `Lock B` or transfers ownership to `T_mid`, effective
//! priorities recompute cleanly back down to each thread's base QoS (or the
//! highest remaining waiter across any other Turnstiles that thread still owns).

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use ammqr_abi::QosClass;

pub const MAX_TURNSTILE_CHAIN_DEPTH: usize = 16;

/// Numeric priority weight for `QosClass` comparison (higher = more urgent).
#[inline]
pub const fn qos_rank(q: QosClass) -> u8 {
    match q {
        QosClass::Idle => 0,
        QosClass::Background => 10,
        QosClass::Normal => 30,
        QosClass::Interactive => 60,
        QosClass::GameMode => 80,
        QosClass::Realtime => 96,
    }
}

/// Converts a numeric rank back to the nearest `QosClass`.
#[inline]
pub const fn rank_to_qos(r: u8) -> QosClass {
    if r >= 90 {
        QosClass::Realtime
    } else if r >= 75 {
        QosClass::GameMode
    } else if r >= 50 {
        QosClass::Interactive
    } else if r >= 20 {
        QosClass::Normal
    } else if r >= 5 {
        QosClass::Background
    } else {
        QosClass::Idle
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnstileKind {
    KernelMutex,
    UserUlock,
    IpcPort,
    Workloop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaiterNode {
    pub tid: u32,
    pub base_qos: QosClass,
    pub donated_qos: QosClass,
    pub seq: u64,
}

impl WaiterNode {
    #[inline]
    pub fn effective_rank(&self) -> u8 {
        qos_rank(self.base_qos).max(qos_rank(self.donated_qos))
    }

    #[inline]
    pub fn effective_qos(&self) -> QosClass {
        rank_to_qos(self.effective_rank())
    }
}

/// One XNU Turnstile attached to a contended lock, ulock, or IPC port.
#[derive(Clone, Debug)]
pub struct Turnstile {
    pub object_id: u64,
    pub kind: TurnstileKind,
    pub owner_tid: Option<u32>,
    pub waiters: Vec<WaiterNode>,
    pub peak_qos: QosClass,
}

impl Turnstile {
    pub fn new(object_id: u64, kind: TurnstileKind, owner_tid: Option<u32>) -> Self {
        Self {
            object_id,
            kind,
            owner_tid,
            waiters: Vec::new(),
            peak_qos: QosClass::Background,
        }
    }

    fn recompute_peak(&mut self) -> QosClass {
        let mut best = 0u8;
        for w in &self.waiters {
            let r = w.effective_rank();
            if r > best {
                best = r;
            }
        }
        self.peak_qos = if best == 0 {
            QosClass::Background
        } else {
            rank_to_qos(best)
        };
        self.peak_qos
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThreadPiState {
    pub tid: u32,
    pub base_qos: QosClass,
    pub effective_qos: QosClass,
    pub waiting_on: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurnstileStats {
    pub active_turnstiles: usize,
    pub total_propagations: u64,
    pub max_chain_depth_seen: u32,
    pub cycles_broken: u64,
    pub wakeups: u64,
}

/// Kernel-wide Turnstile registry managing transitive priority & QoS inheritance.
#[derive(Clone, Debug, Default)]
pub struct TurnstileTable {
    turnstiles: BTreeMap<u64, Turnstile>,
    threads: BTreeMap<u32, ThreadPiState>,
    next_seq: u64,
    total_propagations: u64,
    max_chain_depth_seen: u32,
    cycles_broken: u64,
    wakeups: u64,
}

impl TurnstileTable {
    pub const fn new() -> Self {
        Self {
            turnstiles: BTreeMap::new(),
            threads: BTreeMap::new(),
            next_seq: 1,
            total_propagations: 0,
            max_chain_depth_seen: 0,
            cycles_broken: 0,
            wakeups: 0,
        }
    }

    /// Registers or updates a thread's base QoS class.
    pub fn register_thread(&mut self, tid: u32, base_qos: QosClass) {
        self.threads
            .entry(tid)
            .and_modify(|t| {
                t.base_qos = base_qos;
                if qos_rank(t.effective_qos) < qos_rank(base_qos) {
                    t.effective_qos = base_qos;
                }
            })
            .or_insert(ThreadPiState {
                tid,
                base_qos,
                effective_qos: base_qos,
                waiting_on: None,
            });
    }

    /// Removes an exited thread cleanly from any waiters and ownership.
    pub fn unregister_thread(&mut self, tid: u32) {
        if let Some(st) = self.threads.remove(&tid)
            && let Some(obj) = st.waiting_on
        {
            self.cancel_wait(obj, tid);
        }
        let owned_objs: Vec<u64> = self
            .turnstiles
            .iter()
            .filter_map(|(&id, ts)| if ts.owner_tid == Some(tid) { Some(id) } else { None })
            .collect();
        for obj in owned_objs {
            self.set_owner(obj, None);
        }
    }

    /// Returns a thread's current effective QoS (base or Turnstile-inherited).
    pub fn effective_qos(&self, tid: u32) -> QosClass {
        self.threads
            .get(&tid)
            .map(|t| t.effective_qos)
            .unwrap_or(QosClass::Normal)
    }

    /// Ensures a turnstile exists for `object_id` with the given current owner.
    pub fn set_owner(&mut self, object_id: u64, owner_tid: Option<u32>) {
        let prev_owner = self.turnstiles.get(&object_id).and_then(|ts| ts.owner_tid);
        if let Some(ts) = self.turnstiles.get_mut(&object_id) {
            ts.owner_tid = owner_tid;
            if ts.waiters.is_empty() && ts.owner_tid.is_none() {
                self.turnstiles.remove(&object_id);
            }
        }
        if let Some(prev) = prev_owner {
            self.recompute_thread_and_chain(prev);
        }
        if let Some(new_own) = owner_tid {
            self.recompute_thread_and_chain(new_own);
        }
    }

    /// Blocks `waiter_tid` on `object_id` (owned by `owner_tid`), immediately
    /// propagating QoS transitively along the lock-dependency chain!
    /// Returns the list of `(tid, new_effective_qos)` updates so the scheduler can
    /// immediately re-bucket promoted threads.
    pub fn block_waiter(
        &mut self,
        object_id: u64,
        kind: TurnstileKind,
        owner_tid: Option<u32>,
        waiter_tid: u32,
        waiter_base_qos: QosClass,
    ) -> Vec<(u32, QosClass)> {
        self.register_thread(waiter_tid, waiter_base_qos);
        if let Some(own) = owner_tid {
            self.threads.entry(own).or_insert(ThreadPiState {
                tid: own,
                base_qos: QosClass::Normal,
                effective_qos: QosClass::Normal,
                waiting_on: None,
            });
        }

        let waiter_eff = self.effective_qos(waiter_tid);
        let seq = self.next_seq;
        self.next_seq += 1;

        let ts = self
            .turnstiles
            .entry(object_id)
            .or_insert_with(|| Turnstile::new(object_id, kind, owner_tid));
        if owner_tid.is_some() {
            ts.owner_tid = owner_tid;
        }
        if let Some(existing) = ts.waiters.iter_mut().find(|w| w.tid == waiter_tid) {
            existing.base_qos = waiter_base_qos;
            existing.donated_qos = waiter_eff;
        } else {
            ts.waiters.push(WaiterNode {
                tid: waiter_tid,
                base_qos: waiter_base_qos,
                donated_qos: waiter_eff,
                seq,
            });
        }
        ts.recompute_peak();

        if let Some(t) = self.threads.get_mut(&waiter_tid) {
            t.waiting_on = Some(object_id);
        }

        let Some(start_owner) = self.turnstiles.get(&object_id).and_then(|t| t.owner_tid) else {
            return Vec::new();
        };
        self.recompute_thread_and_chain(start_owner)
    }

    /// Wakes the highest-QoS (FIFO tie-broken) waiter on `object_id`, optionally
    /// transferring lock ownership directly to the woken waiter (fair handoff),
    /// and recalculates effective priorities for both old and new owners.
    pub fn wake_one(&mut self, object_id: u64, transfer_ownership: bool) -> Option<(u32, Vec<(u32, QosClass)>)> {
        let prev_owner = self.turnstiles.get(&object_id).and_then(|t| t.owner_tid);
        let woken = {
            let ts = self.turnstiles.get_mut(&object_id)?;
            if ts.waiters.is_empty() {
                return None;
            }
            let mut best_idx = 0usize;
            for i in 1..ts.waiters.len() {
                let a = ts.waiters[i];
                let b = ts.waiters[best_idx];
                if a.effective_rank() > b.effective_rank()
                    || (a.effective_rank() == b.effective_rank() && a.seq < b.seq)
                {
                    best_idx = i;
                }
            }
            let node = ts.waiters.remove(best_idx);
            if transfer_ownership {
                ts.owner_tid = Some(node.tid);
            } else {
                ts.owner_tid = None;
            }
            ts.recompute_peak();
            if ts.waiters.is_empty() && ts.owner_tid.is_none() {
                self.turnstiles.remove(&object_id);
            }
            node.tid
        };

        self.wakeups += 1;
        if let Some(t) = self.threads.get_mut(&woken) {
            t.waiting_on = None;
        }

        let mut updates = Vec::new();
        if let Some(prev) = prev_owner {
            updates.extend(self.recompute_thread_and_chain(prev));
        }
        updates.extend(self.recompute_thread_and_chain(woken));
        Some((woken, updates))
    }

    /// Wakes all waiters on `object_id` (e.g. `Condvar::notify_all` / `UL_WAKE_ALL`).
    pub fn wake_all(&mut self, object_id: u64) -> Vec<u32> {
        let mut out = Vec::new();
        while let Some((tid, _)) = self.wake_one(object_id, false) {
            out.push(tid);
        }
        out
    }

    /// Removes a specific waiter on timeout or signal interruption.
    pub fn cancel_wait(&mut self, object_id: u64, waiter_tid: u32) -> Vec<(u32, QosClass)> {
        let owner = self.turnstiles.get(&object_id).and_then(|t| t.owner_tid);
        if let Some(ts) = self.turnstiles.get_mut(&object_id) {
            ts.waiters.retain(|w| w.tid != waiter_tid);
            ts.recompute_peak();
            if ts.waiters.is_empty() && ts.owner_tid.is_none() {
                self.turnstiles.remove(&object_id);
            }
        }
        if let Some(t) = self.threads.get_mut(&waiter_tid)
            && t.waiting_on == Some(object_id)
        {
            t.waiting_on = None;
        }
        match owner {
            Some(o) => self.recompute_thread_and_chain(o),
            None => Vec::new(),
        }
    }

    /// Walks up to `MAX_TURNSTILE_CHAIN_DEPTH` hops from `start_tid`, recomputing each
    /// thread's `effective_qos = max(base_qos, max(peak_qos of all owned turnstiles))`
    /// and pushing changes into any turnstile that thread is itself blocked on!
    fn recompute_thread_and_chain(&mut self, start_tid: u32) -> Vec<(u32, QosClass)> {
        let mut updates = Vec::new();
        let mut visited = [0u32; MAX_TURNSTILE_CHAIN_DEPTH];
        let mut cur_tid = start_tid;

        for depth in 0..MAX_TURNSTILE_CHAIN_DEPTH {
            if visited[..depth].contains(&cur_tid) {
                self.cycles_broken += 1;
                break;
            }
            visited[depth] = cur_tid;

            let Some(base_qos) = self.threads.get(&cur_tid).map(|t| t.base_qos) else {
                break;
            };
            let mut best_rank = qos_rank(base_qos);
            for ts in self.turnstiles.values() {
                if ts.owner_tid == Some(cur_tid) && !ts.waiters.is_empty() {
                    let r = qos_rank(ts.peak_qos);
                    if r > best_rank {
                        best_rank = r;
                    }
                }
            }
            let new_eff = rank_to_qos(best_rank);
            let (changed, next_wait_obj) = {
                let st = self.threads.get_mut(&cur_tid).expect("thread exists");
                let ch = st.effective_qos != new_eff;
                st.effective_qos = new_eff;
                (ch, st.waiting_on)
            };
            if changed {
                self.total_propagations += 1;
                updates.push((cur_tid, new_eff));
            }
            if (depth as u32 + 1) > self.max_chain_depth_seen {
                self.max_chain_depth_seen = depth as u32 + 1;
            }

            let Some(wait_obj) = next_wait_obj else {
                break;
            };
            let next_owner = {
                let Some(ts) = self.turnstiles.get_mut(&wait_obj) else {
                    break;
                };
                if let Some(w) = ts.waiters.iter_mut().find(|w| w.tid == cur_tid) {
                    w.donated_qos = new_eff;
                }
                ts.recompute_peak();
                ts.owner_tid
            };
            match next_owner {
                Some(o) => cur_tid = o,
                None => break,
            }
        }
        updates
    }

    pub fn stats(&self) -> TurnstileStats {
        TurnstileStats {
            active_turnstiles: self.turnstiles.len(),
            total_propagations: self.total_propagations,
            max_chain_depth_seen: self.max_chain_depth_seen,
            cycles_broken: self.cycles_broken,
            wakeups: self.wakeups,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transitive_three_hop_priority_inheritance_and_restoration() {
        let mut tt = TurnstileTable::new();
        // T_low (Background) owns Lock B (id=200)
        // T_mid (Normal) owns Lock A (id=100) and blocks waiting on Lock B
        // T_high (Realtime) blocks waiting on Lock A
        tt.register_thread(1, QosClass::Background);
        tt.register_thread(2, QosClass::Normal);
        tt.register_thread(3, QosClass::Realtime);

        tt.block_waiter(200, TurnstileKind::KernelMutex, Some(1), 2, QosClass::Normal);
        assert_eq!(tt.effective_qos(1), QosClass::Normal);

        // Now Realtime T3 waits on Lock A owned by T2 -> must propagate through T2 all the way to T1!
        let updates = tt.block_waiter(100, TurnstileKind::UserUlock, Some(2), 3, QosClass::Realtime);
        assert!(updates.len() >= 2);
        assert_eq!(tt.effective_qos(2), QosClass::Realtime);
        assert_eq!(tt.effective_qos(1), QosClass::Realtime);
        assert!(tt.stats().max_chain_depth_seen >= 2);

        // T1 releases Lock B and hands ownership to T2 -> T1 drops cleanly back to Background!
        let (woken, _) = tt.wake_one(200, true).expect("wake T2");
        assert_eq!(woken, 2);
        assert_eq!(tt.effective_qos(1), QosClass::Background);
        assert_eq!(tt.effective_qos(2), QosClass::Realtime); // Still holds Lock A for T3!

        // T2 releases Lock A to T3 -> T2 drops back to Normal!
        let (woken2, _) = tt.wake_one(100, true).expect("wake T3");
        assert_eq!(woken2, 3);
        assert_eq!(tt.effective_qos(2), QosClass::Normal);
        assert_eq!(tt.effective_qos(3), QosClass::Realtime);
    }

    #[test]
    fn turnstile_breaks_deadlock_cycle_safely() {
        let mut tt = TurnstileTable::new();
        tt.register_thread(10, QosClass::Interactive);
        tt.register_thread(11, QosClass::Realtime);
        tt.block_waiter(1, TurnstileKind::KernelMutex, Some(11), 10, QosClass::Interactive);
        tt.block_waiter(2, TurnstileKind::KernelMutex, Some(10), 11, QosClass::Realtime);
        assert!(tt.stats().cycles_broken >= 1);
    }
}
