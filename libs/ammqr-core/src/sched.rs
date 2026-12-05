// SPDX-License-Identifier: GPL-3.0-only

//! Adaptive Unified QoS + EEVDF (Earliest Eligible Virtual Deadline First)
//! Scheduler, SMP Work Stealing, Priority Inheritance, Anti-Starvation Aging,
//! Process Freezing, Power/Thermal Policy, and LeanCore Memory Budget Manager.

use ammqr_abi::QosClass;

pub const MAX_TASKS: usize = 64;
pub const MAX_CORES: usize = 8;
const BASE_WEIGHT: u64 = 4;
const STARVATION_AGING_ROUNDS: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Free,
    Ready,
    Running,
    Blocked,
    Frozen,
    Exited,
}

#[derive(Clone, Copy, Debug)]
pub struct TaskEntry {
    pub tid: u32,
    pub pid: u32,
    pub base_qos: QosClass,
    pub effective_qos: QosClass, // Elevated temporarily under Priority Inheritance
    pub state: TaskState,
    pub core_affinity: u8,       // Bitmask of permitted CPUs
    pub assigned_core: u8,
    pub cpu_ns: u64,
    pub vruntime_ns: u64,
    pub virtual_deadline_ns: u64,
    pub wait_ticks: u32,
    pub slice_remaining_us: u32,
}

impl TaskEntry {
    const EMPTY: Self = Self {
        tid: 0,
        pid: 0,
        base_qos: QosClass::Normal,
        effective_qos: QosClass::Normal,
        state: TaskState::Free,
        core_affinity: 0xFF,
        assigned_core: 0,
        cpu_ns: 0,
        vruntime_ns: 0,
        virtual_deadline_ns: 0,
        wait_ticks: 0,
        slice_remaining_us: 4000,
    };
}

/// Multi-core Adaptive QoS + EEVDF Scheduler with Virtual Deadline Fairness,
/// Anti-Starvation Aging, Priority Inheritance, Background Freezing, and Work Stealing.
pub struct QosScheduler {
    tasks: [TaskEntry; MAX_TASKS],
    next_tid: u32,
    online_cores: u8,
    min_vruntime_ns: u64,
    context_switches: u64,
    steals: u64,
    frozen_count: usize,
}

impl Default for QosScheduler {
    fn default() -> Self {
        Self::new(1)
    }
}

impl QosScheduler {
    pub const fn new(online_cores: u8) -> Self {
        Self {
            tasks: [TaskEntry::EMPTY; MAX_TASKS],
            next_tid: 1,
            online_cores: if online_cores == 0 { 1 } else { online_cores },
            min_vruntime_ns: 0,
            context_switches: 0,
            steals: 0,
            frozen_count: 0,
        }
    }

    pub fn set_online_cores(&mut self, cores: u8) {
        self.online_cores = cores.clamp(1, MAX_CORES as u8);
    }

    const fn weight_for_qos(qos: QosClass) -> u64 {
        match qos {
            QosClass::Realtime => 16,
            QosClass::GameMode => 12,
            QosClass::Interactive => 8,
            QosClass::Normal => 4,
            QosClass::Background => 2,
            QosClass::Idle => 1,
        }
    }

    const fn weighted_slice_ns(qos: QosClass) -> u64 {
        let slice_ns = (Self::slice_for_qos(qos) as u64) * 1000;
        let w = Self::weight_for_qos(qos);
        slice_ns * BASE_WEIGHT / w
    }

    const fn aged_qos(base: QosClass, wait_ticks: u32) -> QosClass {
        if wait_ticks < STARVATION_AGING_ROUNDS {
            return base;
        }
        match base {
            QosClass::Idle => QosClass::Background,
            QosClass::Background => QosClass::Normal,
            QosClass::Normal => QosClass::Interactive,
            other => other,
        }
    }

    pub fn spawn(&mut self, pid: u32, qos: QosClass, affinity: u8) -> Option<u32> {
        let slot = self.tasks.iter_mut().find(|t| t.state == TaskState::Free)?;
        let tid = self.next_tid;
        self.next_tid += 1;
        let core = (tid as u8) % self.online_cores;
        let vstart = self.min_vruntime_ns;
        *slot = TaskEntry {
            tid,
            pid,
            base_qos: qos,
            effective_qos: qos,
            state: TaskState::Ready,
            core_affinity: if affinity == 0 { 0xFF } else { affinity },
            assigned_core: core,
            cpu_ns: 0,
            vruntime_ns: vstart,
            virtual_deadline_ns: vstart.saturating_add(Self::weighted_slice_ns(qos)),
            wait_ticks: 0,
            slice_remaining_us: Self::slice_for_qos(qos),
        };
        Some(tid)
    }

    const fn slice_for_qos(qos: QosClass) -> u32 {
        match qos {
            QosClass::Realtime => 1000,    // 1 ms tight preemption quantum
            QosClass::GameMode => 2000,    // 2 ms low-jitter frame pacing
            QosClass::Interactive => 3000, // 3 ms UI responsiveness
            QosClass::Normal => 6000,
            QosClass::Background => 10_000,
            QosClass::Idle => 16_000,
        }
    }

    #[inline]
    fn is_better_candidate(cand: &TaskEntry, best: &TaskEntry) -> bool {
        let cq = Self::aged_qos(cand.effective_qos, cand.wait_ticks);
        let bq = Self::aged_qos(best.effective_qos, best.wait_ticks);
        if cq != bq {
            return cq > bq;
        }
        if cand.virtual_deadline_ns != best.virtual_deadline_ns {
            return cand.virtual_deadline_ns < best.virtual_deadline_ns;
        }
        cand.wait_ticks > best.wait_ticks
    }

    /// Selects the highest-QoS, earliest-virtual-deadline Ready task for `core`,
    /// with anti-starvation aging and work stealing from overloaded sibling cores.
    pub fn pick_next(&mut self, core: u8) -> Option<u32> {
        let core_bit = 1u8.wrapping_shl(core as u32);
        let mut best_local: Option<usize> = None;
        let mut best_steal: Option<usize> = None;

        for (i, t) in self.tasks.iter().enumerate() {
            if t.state != TaskState::Ready || (t.core_affinity & core_bit) == 0 {
                continue;
            }
            if t.assigned_core == core {
                if best_local.is_none_or(|bi| Self::is_better_candidate(t, &self.tasks[bi])) {
                    best_local = Some(i);
                }
            } else if best_steal.is_none_or(|bi| Self::is_better_candidate(t, &self.tasks[bi])) {
                best_steal = Some(i);
            }
        }

        let (idx, stolen) = match (best_local, best_steal) {
            (Some(i), _) => (i, false),
            (None, Some(i)) => (i, true),
            (None, None) => return None,
        };
        for (i, t) in self.tasks.iter_mut().enumerate() {
            if i == idx {
                t.state = TaskState::Running;
                t.wait_ticks = 0;
                if stolen {
                    t.assigned_core = core;
                }
            } else if t.state == TaskState::Ready {
                t.wait_ticks = t.wait_ticks.saturating_add(1);
            }
        }
        if stolen {
            self.steals += 1;
        }
        self.context_switches += 1;
        Some(self.tasks[idx].tid)
    }

    /// Accounts `elapsed_ns` of execution for `tid`, advances its EEVDF virtual
    /// runtime & virtual deadline, and requeues it as `Ready` for fair preemption.
    pub fn account_and_requeue(&mut self, tid: u32, elapsed_ns: u64) -> bool {
        let Some(t) = self
            .tasks
            .iter_mut()
            .find(|t| t.tid == tid && matches!(t.state, TaskState::Running | TaskState::Ready))
        else {
            return false;
        };
        t.cpu_ns = t.cpu_ns.saturating_add(elapsed_ns);
        let w = Self::weight_for_qos(t.effective_qos);
        let delta_v = elapsed_ns.saturating_mul(BASE_WEIGHT).div_ceil(w).max(1);
        t.vruntime_ns = t.vruntime_ns.saturating_add(delta_v);
        t.virtual_deadline_ns = t
            .vruntime_ns
            .saturating_add(Self::weighted_slice_ns(t.effective_qos));
        t.slice_remaining_us = Self::slice_for_qos(t.effective_qos);
        t.state = TaskState::Ready;
        t.wait_ticks = 0;

        // Track monotonic floor of vruntime across runnable tasks
        let mut floor: Option<u64> = None;
        for task in &self.tasks {
            if matches!(task.state, TaskState::Ready | TaskState::Running) {
                floor = Some(floor.map_or(task.vruntime_ns, |f| f.min(task.vruntime_ns)));
            }
        }
        if let Some(f) = floor
            && f > self.min_vruntime_ns
        {
            self.min_vruntime_ns = f;
        }
        true
    }

    pub fn task_cpu_ns(&self, tid: u32) -> Option<u64> {
        self.tasks
            .iter()
            .find(|t| t.tid == tid && t.state != TaskState::Free)
            .map(|t| t.cpu_ns)
    }

    /// Priority Inheritance: boosts lock holder `tid` up to waiter's `boost_qos`.
    pub fn boost_priority(&mut self, tid: u32, boost_qos: QosClass) -> bool {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.tid == tid && t.state != TaskState::Free) {
            if boost_qos > t.effective_qos {
                t.effective_qos = boost_qos;
                t.virtual_deadline_ns = t
                    .vruntime_ns
                    .saturating_add(Self::weighted_slice_ns(boost_qos));
            }
            return true;
        }
        false
    }

    pub fn restore_priority(&mut self, tid: u32) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.tid == tid) {
            t.effective_qos = t.base_qos;
            t.virtual_deadline_ns = t
                .vruntime_ns
                .saturating_add(Self::weighted_slice_ns(t.base_qos));
        }
    }

    /// Freezes all `Background` / `Idle` tasks under AMA Critical memory or thermal pressure.
    pub fn freeze_background(&mut self) -> usize {
        let mut count = 0;
        for t in &mut self.tasks {
            if t.state == TaskState::Ready
                && matches!(t.base_qos, QosClass::Background | QosClass::Idle)
            {
                t.state = TaskState::Frozen;
                count += 1;
            }
        }
        self.frozen_count += count;
        count
    }

    /// Thaws all frozen tasks once pressure returns to `Normal`.
    pub fn thaw_all(&mut self) -> usize {
        let mut count = 0;
        for t in &mut self.tasks {
            if t.state == TaskState::Frozen {
                t.state = TaskState::Ready;
                t.vruntime_ns = t.vruntime_ns.max(self.min_vruntime_ns);
                t.virtual_deadline_ns = t
                    .vruntime_ns
                    .saturating_add(Self::weighted_slice_ns(t.effective_qos));
                count += 1;
            }
        }
        self.frozen_count = self.frozen_count.saturating_sub(count);
        count
    }

    pub fn stats(&self) -> (u64, u64, usize) {
        (self.context_switches, self.steals, self.frozen_count)
    }
}

/// LeanCore System Memory Budget categories.
#[repr(usize)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetDomain {
    KernelCore = 0,
    DeviceServices = 1,
    SystemServices = 2,
    FileCache = 3,
    CompressionPool = 4,
    UserApps = 5,
}

#[derive(Clone, Copy, Debug)]
pub struct BudgetSlot {
    pub soft_bytes: u64,
    pub hard_bytes: u64,
    pub current_bytes: u64,
    pub violations: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BudgetStatus {
    WithinBudget,
    SoftExceeded,
    HardExceeded,
}

/// LeanCore System Memory Budget Manager enforcing Balanced Desktop-First ceilings.
pub struct MemoryBudgetManager {
    slots: [BudgetSlot; 6],
}

impl Default for MemoryBudgetManager {
    fn default() -> Self {
        Self::balanced_desktop_defaults()
    }
}

impl MemoryBudgetManager {
    pub const fn balanced_desktop_defaults() -> Self {
        const MIB: u64 = 1024 * 1024;
        Self {
            slots: [
                // KernelCore: <= 24 MiB soft, 48 MiB hard
                BudgetSlot { soft_bytes: 24 * MIB, hard_bytes: 48 * MIB, current_bytes: 0, violations: 0 },
                // DeviceServices: <= 16 MiB soft, 32 MiB hard
                BudgetSlot { soft_bytes: 16 * MIB, hard_bytes: 32 * MIB, current_bytes: 0, violations: 0 },
                // SystemServices: <= 48 MiB soft, 96 MiB hard
                BudgetSlot { soft_bytes: 48 * MIB, hard_bytes: 96 * MIB, current_bytes: 0, violations: 0 },
                // FileCache: opportunistic reclaimable
                BudgetSlot { soft_bytes: 128 * MIB, hard_bytes: 256 * MIB, current_bytes: 0, violations: 0 },
                // CompressionPool: pressure-dependent cap
                BudgetSlot { soft_bytes: 64 * MIB, hard_bytes: 128 * MIB, current_bytes: 0, violations: 0 },
                // UserApps: dynamic
                BudgetSlot { soft_bytes: 256 * MIB, hard_bytes: 1024 * MIB, current_bytes: 0, violations: 0 },
            ],
        }
    }

    pub fn update(&mut self, domain: BudgetDomain, bytes: u64) -> BudgetStatus {
        let s = &mut self.slots[domain as usize];
        s.current_bytes = bytes;
        if bytes > s.hard_bytes {
            s.violations += 1;
            BudgetStatus::HardExceeded
        } else if bytes > s.soft_bytes {
            BudgetStatus::SoftExceeded
        } else {
            BudgetStatus::WithinBudget
        }
    }

    pub fn current(&self, domain: BudgetDomain) -> u64 {
        self.slots[domain as usize].current_bytes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerProfile {
    Eco,
    Balanced,
    Performance,
    GameMode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qos_priority_inheritance_work_steal_and_freeze() {
        let mut sched = QosScheduler::new(4);
        let bg = sched.spawn(10, QosClass::Background, 0xFF).unwrap();
        let ui = sched.spawn(11, QosClass::Interactive, 0xFF).unwrap();
        let game = sched.spawn(12, QosClass::GameMode, 0xFF).unwrap();

        // Boost background lock-holder up to Realtime (Priority Inheritance)
        assert!(sched.boost_priority(bg, QosClass::Realtime));
        // Core 0 picks Realtime-boosted bg first (stealing if needed)
        assert_eq!(sched.pick_next(0), Some(bg));
        sched.restore_priority(bg);
        // Next highest QoS is GameMode > Interactive
        assert_eq!(sched.pick_next(1), Some(game));
        assert_eq!(sched.pick_next(2), Some(ui));

        // Spawn another background task and freeze it under Critical pressure
        let bg2 = sched.spawn(13, QosClass::Background, 0xFF).unwrap();
        assert_eq!(sched.freeze_background(), 1);
        assert_eq!(sched.pick_next(3), None);
        assert_eq!(sched.thaw_all(), 1);
        assert_eq!(sched.pick_next(3), Some(bg2));
    }

    #[test]
    fn leancore_budget_detects_runaway_service() {
        let mut bm = MemoryBudgetManager::balanced_desktop_defaults();
        assert_eq!(bm.update(BudgetDomain::SystemServices, 20 * 1024 * 1024), BudgetStatus::WithinBudget);
        assert_eq!(bm.update(BudgetDomain::SystemServices, 200 * 1024 * 1024), BudgetStatus::HardExceeded);
    }

    #[test]
    fn eevdf_fairness_eliminates_same_qos_starvation() {
        let mut sched = QosScheduler::new(1);
        let t1 = sched.spawn(1, QosClass::Normal, 0x01).unwrap();
        let t2 = sched.spawn(2, QosClass::Normal, 0x01).unwrap();
        let t3 = sched.spawn(3, QosClass::Normal, 0x01).unwrap();

        for _ in 0..30 {
            let tid = sched.pick_next(0).unwrap();
            assert!(sched.account_and_requeue(tid, 1_000_000));
        }

        // All 3 equal-QoS tasks must receive exactly 10 ms each (zero index-bias starvation)
        assert_eq!(sched.task_cpu_ns(t1), Some(10_000_000));
        assert_eq!(sched.task_cpu_ns(t2), Some(10_000_000));
        assert_eq!(sched.task_cpu_ns(t3), Some(10_000_000));
    }

    #[test]
    fn anti_starvation_aging_runs_waiting_background_task() {
        let mut sched = QosScheduler::new(1);
        let normal = sched.spawn(10, QosClass::Normal, 0x01).unwrap();
        let bg = sched.spawn(11, QosClass::Background, 0x01).unwrap();

        let mut bg_runs = 0u32;
        for _ in 0..24 {
            let tid = sched.pick_next(0).unwrap();
            if tid == bg {
                bg_runs += 1;
            }
            sched.account_and_requeue(tid, 2_000_000);
        }
        assert!(sched.task_cpu_ns(normal).unwrap() > sched.task_cpu_ns(bg).unwrap());
        assert!(bg_runs >= 1, "waiting background task must be aged and scheduled, got {bg_runs}");
    }
}
