// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Clutch + Edge Hierarchical SMP Scheduler** (`osfmk/kern/sched_clutch.c`,
//! `sched_edge.c`) & **QoS Workloop Thread Pool** (`#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Architecture:
//! 1. **3-Level Clutch Hierarchy:**
//!    `SchedBucket` (Realtime > GameMode > Interactive > Normal > Background)
//!    -> `ThreadGroup` (application/daemon isolation, dynamic interactivity score `0..=100`,
//!    App-Nap freeze state, Ledger energy/CPU attribution)
//!    -> `ClutchThread` (base QoS + Turnstile effective QoS, CPU affinity, last core)
//! 2. **Edge Multi-Cluster Router:**
//!    Partitions online CPUs into heterogeneous `Performance (P)` and `Efficiency (E)`
//!    clusters, routing foreground/interactive/realtime thread groups to P-cores and
//!    background/batch thread groups to E-cores, with spillover migration and cache-hot protection.
//! 3. **WorkloopPool (GCD-style kernel/user dynamic worker pool):**
//!    Queues async work items tagged with `QosClass`, automatically waking or scaling
//!    workers at the exact event QoS class.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;

use ammqr_abi::QosClass;

use crate::turnstile::{TurnstileKind, TurnstileTable, qos_rank};

pub const MAX_CLUTCH_CPUS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreCluster {
    Performance = 0,
    Efficiency = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadState {
    Runnable,
    Running { cpu: usize },
    Blocked { object_id: u64 },
    Frozen,
    Exited,
}

#[derive(Clone, Debug)]
pub struct ThreadGroup {
    pub tgid: u32,
    pub name: String,
    pub interactivity_score: u8, // 0..=100 (XNU Clutch interactivity heuristic)
    pub cpu_time_ns: u64,
    pub sleep_time_ns: u64,
    pub frozen: bool,
    pub preferred_cluster: CoreCluster,
}

impl ThreadGroup {
    pub fn new(tgid: u32, name: &str, interactive: bool) -> Self {
        Self {
            tgid,
            name: String::from(name),
            interactivity_score: if interactive { 85 } else { 35 },
            cpu_time_ns: 0,
            sleep_time_ns: 0,
            frozen: false,
            preferred_cluster: if interactive {
                CoreCluster::Performance
            } else {
                CoreCluster::Efficiency
            },
        }
    }

    /// Recomputes XNU Clutch interactivity score (`sleep / (cpu + sleep)` weighted 0..100).
    pub fn update_interactivity(&mut self) {
        let total = self.cpu_time_ns.saturating_add(self.sleep_time_ns);
        if total == 0 {
            return;
        }
        let ratio = ((self.sleep_time_ns as u128).saturating_mul(100) / (total as u128)) as u8;
        self.interactivity_score = ratio.min(100);
        self.preferred_cluster = if self.interactivity_score >= 55 {
            CoreCluster::Performance
        } else {
            CoreCluster::Efficiency
        };
    }
}

#[derive(Clone, Debug)]
pub struct ClutchThread {
    pub tid: u32,
    pub tgid: u32,
    pub name: String,
    pub base_qos: QosClass,
    pub effective_qos: QosClass,
    pub state: ThreadState,
    pub cpu_affinity_mask: u64,
    pub last_cpu: usize,
    pub vruntime_ns: u64,
    pub slice_ns: u64,
    pub dispatches: u64,
}

impl ClutchThread {
    #[inline]
    pub fn bucket_weight(&self) -> u64 {
        match self.effective_qos {
            QosClass::Realtime => 4096,
            QosClass::GameMode => 2048,
            QosClass::Interactive => 1024,
            QosClass::Normal => 512,
            QosClass::Background => 128,
            QosClass::Idle => 64,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CpuTopologySlot {
    pub cpu_id: usize,
    pub online: bool,
    pub cluster: CoreCluster,
    pub current_tid: Option<u32>,
    pub dispatches: u64,
    pub edge_migrations: u64,
}

impl CpuTopologySlot {
    const fn offline(cpu_id: usize) -> Self {
        Self {
            cpu_id,
            online: false,
            cluster: CoreCluster::Performance,
            current_tid: None,
            dispatches: 0,
            edge_migrations: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClutchEdgeStats {
    pub online_cpus: usize,
    pub p_cores: usize,
    pub e_cores: usize,
    pub thread_groups: usize,
    pub total_threads: usize,
    pub total_dispatches: u64,
    pub p_core_dispatches: u64,
    pub e_core_dispatches: u64,
    pub edge_migrations: u64,
    pub turnstile_propagations: u64,
}

/// Unified XNU `Clutch` + `Edge` SMP Scheduler coupled directly to `TurnstileTable`.
#[derive(Clone, Debug)]
pub struct ClutchEdgeScheduler {
    cpus: [CpuTopologySlot; MAX_CLUTCH_CPUS],
    groups: BTreeMap<u32, ThreadGroup>,
    threads: BTreeMap<u32, ClutchThread>,
    pub turnstiles: TurnstileTable,
    next_tid: u32,
    next_tgid: u32,
    p_core_dispatches: u64,
    e_core_dispatches: u64,
    edge_migrations: u64,
}

impl Default for ClutchEdgeScheduler {
    fn default() -> Self {
        Self::new_heterogeneous(2, 2)
    }
}

impl ClutchEdgeScheduler {
    /// Creates an Edge topology with `p_cores` Performance cores followed by `e_cores` Efficiency cores.
    pub fn new_heterogeneous(p_cores: usize, e_cores: usize) -> Self {
        let mut cpus = [CpuTopologySlot::offline(0); MAX_CLUTCH_CPUS];
        let p = p_cores.min(MAX_CLUTCH_CPUS);
        let e = e_cores.min(MAX_CLUTCH_CPUS.saturating_sub(p));
        for (i, slot) in cpus.iter_mut().enumerate() {
            slot.cpu_id = i;
            if i < p {
                slot.online = true;
                slot.cluster = CoreCluster::Performance;
            } else if i < p + e {
                slot.online = true;
                slot.cluster = CoreCluster::Efficiency;
            }
        }
        Self {
            cpus,
            groups: BTreeMap::new(),
            threads: BTreeMap::new(),
            turnstiles: TurnstileTable::new(),
            next_tid: 1,
            next_tgid: 1,
            p_core_dispatches: 0,
            e_core_dispatches: 0,
            edge_migrations: 0,
        }
    }

    pub fn configure_online_cpus(&mut self, total_online: usize) {
        let total = total_online.clamp(1, MAX_CLUTCH_CPUS);
        // Split heterogeneous topology cleanly: >=2 cores => upper half E-cores, lower half P-cores
        let p_cores = if total <= 1 { 1 } else { total.div_ceil(2) };
        for (i, slot) in self.cpus.iter_mut().enumerate() {
            slot.online = i < total;
            slot.cluster = if i < p_cores {
                CoreCluster::Performance
            } else {
                CoreCluster::Efficiency
            };
        }
    }

    pub fn create_thread_group(&mut self, name: &str, interactive: bool) -> u32 {
        let tgid = self.next_tgid;
        self.next_tgid += 1;
        self.groups.insert(tgid, ThreadGroup::new(tgid, name, interactive));
        tgid
    }

    pub fn spawn_thread(
        &mut self,
        tgid: u32,
        name: &str,
        base_qos: QosClass,
        cpu_affinity_mask: u64,
    ) -> u32 {
        self.groups.entry(tgid).or_insert_with(|| {
            ThreadGroup::new(
                tgid,
                name,
                qos_rank(base_qos) >= qos_rank(QosClass::Interactive),
            )
        });
        let tid = self.next_tid;
        self.next_tid += 1;
        self.turnstiles.register_thread(tid, base_qos);
        let preferred_cpu = self.select_target_cpu_for(tgid, base_qos, cpu_affinity_mask);
        let slice_ns = match base_qos {
            QosClass::Realtime => 2_000_000,
            QosClass::GameMode => 4_000_000,
            QosClass::Interactive => 6_000_000,
            QosClass::Normal => 10_000_000,
            QosClass::Background => 16_000_000,
            QosClass::Idle => 20_000_000,
        };
        self.threads.insert(
            tid,
            ClutchThread {
                tid,
                tgid,
                name: String::from(name),
                base_qos,
                effective_qos: base_qos,
                state: ThreadState::Runnable,
                cpu_affinity_mask,
                last_cpu: preferred_cpu,
                vruntime_ns: 0,
                slice_ns,
                dispatches: 0,
            },
        );
        tid
    }

    /// Determines ideal Edge cluster (`Performance` vs `Efficiency`) for a thread.
    pub fn preferred_cluster(&self, tgid: u32, eff_qos: QosClass) -> CoreCluster {
        if qos_rank(eff_qos) >= qos_rank(QosClass::Interactive) {
            return CoreCluster::Performance;
        }
        if eff_qos == QosClass::Background || eff_qos == QosClass::Idle {
            return CoreCluster::Efficiency;
        }
        self.groups
            .get(&tgid)
            .map(|g| g.preferred_cluster)
            .unwrap_or(CoreCluster::Performance)
    }

    fn select_target_cpu_for(&self, tgid: u32, qos: QosClass, mask: u64) -> usize {
        let want = self.preferred_cluster(tgid, qos);
        // First look for an online idle core in the preferred cluster
        for slot in &self.cpus {
            if slot.online && slot.cluster == want && ((mask >> slot.cpu_id) & 1) != 0 && slot.current_tid.is_none() {
                return slot.cpu_id;
            }
        }
        // Second: any online core in preferred cluster
        for slot in &self.cpus {
            if slot.online && slot.cluster == want && ((mask >> slot.cpu_id) & 1) != 0 {
                return slot.cpu_id;
            }
        }
        // Fallback: any online allowed core (Edge spillover!)
        for slot in &self.cpus {
            if slot.online && ((mask >> slot.cpu_id) & 1) != 0 {
                return slot.cpu_id;
            }
        }
        0
    }

    /// Blocks `waiter_tid` on `object_id` owned by `owner_tid`, immediately applying
    /// XNU Turnstile transitive priority inheritance to the scheduler's live threads!
    pub fn block_on_turnstile(
        &mut self,
        object_id: u64,
        kind: TurnstileKind,
        owner_tid: Option<u32>,
        waiter_tid: u32,
    ) {
        let Some(base_qos) = self.threads.get(&waiter_tid).map(|t| t.base_qos) else {
            return;
        };
        if let Some(t) = self.threads.get_mut(&waiter_tid) {
            if let ThreadState::Running { cpu } = t.state
                && cpu < MAX_CLUTCH_CPUS
                && self.cpus[cpu].current_tid == Some(waiter_tid)
            {
                self.cpus[cpu].current_tid = None;
            }
            t.state = ThreadState::Blocked { object_id };
        }
        let updates = self
            .turnstiles
            .block_waiter(object_id, kind, owner_tid, waiter_tid, base_qos);
        self.apply_pi_updates(&updates);
    }

    /// Wakes the highest-QoS waiter on `object_id` and restores priorities cleanly.
    pub fn wake_from_turnstile(&mut self, object_id: u64, transfer_ownership: bool) -> Option<u32> {
        let (tid, updates) = self.turnstiles.wake_one(object_id, transfer_ownership)?;
        if let Some(t) = self.threads.get_mut(&tid)
            && matches!(t.state, ThreadState::Blocked { .. })
        {
            t.state = ThreadState::Runnable;
        }
        self.apply_pi_updates(&updates);
        Some(tid)
    }

    fn apply_pi_updates(&mut self, updates: &[(u32, QosClass)]) {
        for &(tid, new_qos) in updates {
            if let Some(t) = self.threads.get_mut(&tid) {
                t.effective_qos = new_qos;
            }
        }
    }

    /// Freezes (`App-Nap`) or thaws an entire `ThreadGroup` cleanly.
    pub fn set_group_frozen(&mut self, tgid: u32, frozen: bool) -> usize {
        if let Some(g) = self.groups.get_mut(&tgid) {
            g.frozen = frozen;
        }
        let mut changed = 0usize;
        for t in self.threads.values_mut() {
            if t.tgid == tgid {
                if frozen && t.state == ThreadState::Runnable {
                    t.state = ThreadState::Frozen;
                    changed += 1;
                } else if !frozen && t.state == ThreadState::Frozen {
                    t.state = ThreadState::Runnable;
                    changed += 1;
                }
            }
        }
        changed
    }

    /// Accounts `elapsed_ns` to the thread currently running on `cpu_id` and yields it back to Runnable.
    pub fn finish_quantum(&mut self, cpu_id: usize, elapsed_ns: u64) {
        if cpu_id >= MAX_CLUTCH_CPUS {
            return;
        }
        let Some(tid) = self.cpus[cpu_id].current_tid.take() else {
            return;
        };
        if let Some(t) = self.threads.get_mut(&tid) {
            let scaled = (elapsed_ns.saturating_mul(1024)) / t.bucket_weight().max(1);
            t.vruntime_ns = t.vruntime_ns.saturating_add(scaled);
            if matches!(t.state, ThreadState::Running { .. }) {
                t.state = ThreadState::Runnable;
            }
            if let Some(g) = self.groups.get_mut(&t.tgid) {
                g.cpu_time_ns = g.cpu_time_ns.saturating_add(elapsed_ns);
                g.update_interactivity();
            }
        }
    }

    /// Picks the next best thread to run on `cpu_id` using Clutch Bucket -> ThreadGroup
    /// interactivity -> Edge Cluster affinity -> EEVDF `vruntime_ns`.
    pub fn pick_next_for_cpu(&mut self, cpu_id: usize) -> Option<u32> {
        if cpu_id >= MAX_CLUTCH_CPUS || !self.cpus[cpu_id].online {
            return None;
        }
        let cpu_cluster = self.cpus[cpu_id].cluster;
        let mut best_tid: Option<u32> = None;
        let mut best_key: (u8, u8, u8, u64) = (0, 0, 0, u64::MAX);

        for t in self.threads.values() {
            if t.state != ThreadState::Runnable {
                continue;
            }
            if ((t.cpu_affinity_mask >> cpu_id) & 1) == 0 {
                continue;
            }
            let grp_frozen = self.groups.get(&t.tgid).map(|g| g.frozen).unwrap_or(false);
            if grp_frozen {
                continue;
            }
            let want_cluster = self.preferred_cluster(t.tgid, t.effective_qos);
            // Edge score: 2 = exact cluster match, 1 = P-core spillover for Background if nothing else,
            // 0 = E-core spillover for Realtime/Interactive only if all P-cores are busy!
            let cluster_match: u8 = if want_cluster == cpu_cluster {
                2
            } else if cpu_cluster == CoreCluster::Performance {
                1
            } else {
                // Only spill Interactive/Realtime onto E-core if all P-cores are busy
                let any_p_idle = self
                    .cpus
                    .iter()
                    .any(|c| c.online && c.cluster == CoreCluster::Performance && c.current_tid.is_none());
                if any_p_idle {
                    continue;
                }
                0
            };

            let rank = qos_rank(t.effective_qos);
            let interact = self
                .groups
                .get(&t.tgid)
                .map(|g| g.interactivity_score)
                .unwrap_or(50);
            let candidate = (rank, cluster_match, interact, t.vruntime_ns);
            let better = match best_tid {
                None => true,
                Some(_) => {
                    candidate.0 > best_key.0
                        || (candidate.0 == best_key.0 && candidate.1 > best_key.1)
                        || (candidate.0 == best_key.0 && candidate.1 == best_key.1 && candidate.2 > best_key.2)
                        || (candidate.0 == best_key.0
                            && candidate.1 == best_key.1
                            && candidate.2 == best_key.2
                            && candidate.3 < best_key.3)
                }
            };
            if better {
                best_tid = Some(t.tid);
                best_key = candidate;
            }
        }

        let tid = best_tid?;
        if let Some(t) = self.threads.get_mut(&tid) {
            if t.last_cpu != cpu_id && t.dispatches > 0 {
                self.edge_migrations += 1;
                self.cpus[cpu_id].edge_migrations += 1;
            }
            t.last_cpu = cpu_id;
            t.state = ThreadState::Running { cpu: cpu_id };
            t.dispatches += 1;
        }
        self.cpus[cpu_id].current_tid = Some(tid);
        self.cpus[cpu_id].dispatches += 1;
        match cpu_cluster {
            CoreCluster::Performance => self.p_core_dispatches += 1,
            CoreCluster::Efficiency => self.e_core_dispatches += 1,
        }
        Some(tid)
    }

    pub fn thread(&self, tid: u32) -> Option<&ClutchThread> {
        self.threads.get(&tid)
    }

    pub fn stats(&self) -> ClutchEdgeStats {
        let mut online = 0usize;
        let mut p_cores = 0usize;
        let mut e_cores = 0usize;
        for c in &self.cpus {
            if c.online {
                online += 1;
                match c.cluster {
                    CoreCluster::Performance => p_cores += 1,
                    CoreCluster::Efficiency => e_cores += 1,
                }
            }
        }
        ClutchEdgeStats {
            online_cpus: online,
            p_cores,
            e_cores,
            thread_groups: self.groups.len(),
            total_threads: self.threads.len(),
            total_dispatches: self.p_core_dispatches + self.e_core_dispatches,
            p_core_dispatches: self.p_core_dispatches,
            e_core_dispatches: self.e_core_dispatches,
            edge_migrations: self.edge_migrations,
            turnstile_propagations: self.turnstiles.stats().total_propagations,
        }
    }
}

// =============================================================================
// XNU GCD WORKLOOP / DYNAMIC QOS WORKQUEUE POOL
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkloopItem {
    pub id: u64,
    pub workloop_id: u32,
    pub qos: QosClass,
    pub tag: u64,
}

#[derive(Clone, Debug, Default)]
pub struct WorkloopPool {
    queues: [VecDeque<WorkloopItem>; 5], // 0=Bg, 1=Normal, 2=Interactive, 3=GameMode, 4=Realtime
    next_id: u64,
    dispatched: u64,
    active_workers: usize,
    max_workers: usize,
}

impl WorkloopPool {
    pub fn new(max_workers: usize) -> Self {
        Self {
            queues: [
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::new(),
            ],
            next_id: 1,
            dispatched: 0,
            active_workers: 0,
            max_workers: max_workers.max(1),
        }
    }

    fn lane(qos: QosClass) -> usize {
        match qos {
            QosClass::Idle | QosClass::Background => 0,
            QosClass::Normal => 1,
            QosClass::Interactive => 2,
            QosClass::GameMode => 3,
            QosClass::Realtime => 4,
        }
    }

    pub fn enqueue(&mut self, workloop_id: u32, qos: QosClass, tag: u64) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.queues[Self::lane(qos)].push_back(WorkloopItem {
            id,
            workloop_id,
            qos,
            tag,
        });
        if self.active_workers < self.max_workers {
            self.active_workers += 1;
        }
        id
    }

    /// Dequeues the highest-QoS pending workloop item (`Realtime` down to `Background`).
    pub fn pop_highest_qos(&mut self) -> Option<WorkloopItem> {
        for lane in (0..5).rev() {
            if let Some(item) = self.queues[lane].pop_front() {
                self.dispatched += 1;
                return Some(item);
            }
        }
        None
    }

    pub fn pending(&self) -> usize {
        self.queues.iter().map(VecDeque::len).sum()
    }

    pub fn dispatched(&self) -> u64 {
        self.dispatched
    }

    pub fn active_workers(&self) -> usize {
        self.active_workers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_routes_interactive_to_p_cores_and_background_to_e_cores() {
        let mut sched = ClutchEdgeScheduler::new_heterogeneous(2, 2); // CPU 0,1 = P; CPU 2,3 = E
        let tg_ui = sched.create_thread_group("PrismCompositor", true);
        let tg_idx = sched.create_thread_group("SpotlightIndexer", false);

        let tid_ui = sched.spawn_thread(tg_ui, "prism-main", QosClass::Interactive, u64::MAX);
        let tid_bg = sched.spawn_thread(tg_idx, "md-index", QosClass::Background, u64::MAX);

        // E-core (CPU 2) must pick Background, never stealing Interactive while P-cores are idle!
        assert_eq!(sched.pick_next_for_cpu(2), Some(tid_bg));
        // P-core (CPU 0) picks Interactive immediately!
        assert_eq!(sched.pick_next_for_cpu(0), Some(tid_ui));

        let st = sched.stats();
        assert_eq!(st.p_core_dispatches, 1);
        assert_eq!(st.e_core_dispatches, 1);
    }

    #[test]
    fn clutch_turnstile_promotes_background_holder_onto_p_core() {
        let mut sched = ClutchEdgeScheduler::new_heterogeneous(2, 2);
        let tg_bg = sched.create_thread_group("BgSync", false);
        let tg_rt = sched.create_thread_group("AudioIO", true);

        let t_bg = sched.spawn_thread(tg_bg, "bg-worker", QosClass::Background, u64::MAX);
        let t_rt = sched.spawn_thread(tg_rt, "audio-rt", QosClass::Realtime, u64::MAX);

        // Realtime thread blocks on lock owned by Background thread -> Background gets promoted to Realtime!
        sched.block_on_turnstile(777, TurnstileKind::KernelMutex, Some(t_bg), t_rt);
        assert_eq!(sched.thread(t_bg).unwrap().effective_qos, QosClass::Realtime);
        // Promoted thread is now eligible for P-core immediate dispatch!
        assert_eq!(sched.pick_next_for_cpu(0), Some(t_bg));
        sched.finish_quantum(0, 500_000);

        // Unlock hands off to Realtime thread and restores Background thread!
        assert_eq!(sched.wake_from_turnstile(777, true), Some(t_rt));
        assert_eq!(sched.thread(t_bg).unwrap().effective_qos, QosClass::Background);
        assert_eq!(sched.pick_next_for_cpu(0), Some(t_rt));
    }

    #[test]
    fn workloop_pool_dispatches_strictly_by_qos() {
        let mut wl = WorkloopPool::new(4);
        wl.enqueue(1, QosClass::Background, 10);
        wl.enqueue(2, QosClass::Realtime, 99);
        wl.enqueue(3, QosClass::Interactive, 50);
        assert_eq!(wl.pop_highest_qos().unwrap().tag, 99);
        assert_eq!(wl.pop_highest_qos().unwrap().tag, 50);
        assert_eq!(wl.pop_highest_qos().unwrap().tag, 10);
    }
}
