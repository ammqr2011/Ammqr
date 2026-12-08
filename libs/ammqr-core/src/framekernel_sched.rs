// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS v4.6 Hybrid Framekernel Core — Pillar 1 & Pillar 2:
//! 1. **EEVDF + Isolated Real-Time Deadline (`SCHED_DEADLINE`) Hybrid Scheduler**
//!    with Per-CPU Runqueues, Cache-Aware Work Stealing, and Tickless Idle (`NO_HZ`).
//! 2. **Lock-Free SMP Scalability**: Per-CPU Magazine Slab Allocator (`0` locks on
//!    local fast path) and Safe Rust Epoch-Based RCU (`AqRCU`) applied to:
//!    - Lock-free `RcuFdTable` (`read`/`write`/`poll` zero-lock atomic lookup),
//!    - Lock-free `RcuDcache` (RCU Path Walk),
//!    - Lock-free `RcuProcessCapTable` (PID/TID + Capability verification).

#![forbid(unsafe_code)]

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

// =============================================================================
// 1. EEVDF + REAL-TIME DEADLINE HYBRID SCHEDULER + WORK STEALING + NO_HZ
// =============================================================================

pub const MAX_SMP_CPUS: usize = 16;
pub const NICE_0_WEIGHT: u64 = 1024;
pub const CACHE_HOT_NS: u64 = 500_000; // 500 us cache-hot migration barrier

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedClass {
    /// Isolated Real-Time EDF/CBS Deadline lane (`Prism` compositor 16.6ms, `Audio` 5ms).
    Deadline {
        runtime_ns: u64,
        deadline_ns: u64,
        period_ns: u64,
    },
    /// Earliest Eligible Virtual Deadline First (`EEVDF`) fair scheduler.
    Eevdf {
        weight: u64,
        slice_ns: u64,
    },
}

#[derive(Clone, Debug)]
pub struct HybridTask {
    pub tid: u32,
    pub name: String,
    pub class: SchedClass,
    pub cpu_affinity_mask: u64,
    pub mm_pcid_tag: u16,
    /// EEVDF virtual runtime (`v_i`) in nanoseconds.
    pub vruntime_ns: u64,
    /// EEVDF virtual deadline (`vd_i = v_i + slice * W0 / w_i`).
    pub vdeadline_ns: u64,
    /// Active CBS Deadline budget remaining in current period.
    pub dl_remaining_ns: u64,
    /// Next absolute deadline timestamp (`ns`).
    pub dl_abs_deadline_ns: u64,
    /// Next period replenishment timestamp (`ns`).
    pub dl_next_period_ns: u64,
    /// Last execution timestamp (`ns`) for cache-hot work-stealing protection.
    pub last_run_ns: u64,
    /// Measured dispatch latency samples (`ns`) for Deadline jitter audit.
    pub max_wakeup_latency_ns: u64,
    pub dispatches: u64,
    pub runnable: bool,
}

impl HybridTask {
    pub fn new_eevdf(tid: u32, name: &str, weight: u64, slice_ns: u64, mm_pcid_tag: u16) -> Self {
        let w = weight.max(16);
        let sl = slice_ns.max(100_000);
        let vd = (sl.saturating_mul(NICE_0_WEIGHT)) / w;
        Self {
            tid,
            name: String::from(name),
            class: SchedClass::Eevdf { weight: w, slice_ns: sl },
            cpu_affinity_mask: u64::MAX,
            mm_pcid_tag,
            vruntime_ns: 0,
            vdeadline_ns: vd,
            dl_remaining_ns: 0,
            dl_abs_deadline_ns: 0,
            dl_next_period_ns: 0,
            last_run_ns: 0,
            max_wakeup_latency_ns: 0,
            dispatches: 0,
            runnable: true,
        }
    }

    pub fn new_deadline(
        tid: u32,
        name: &str,
        runtime_ns: u64,
        deadline_ns: u64,
        period_ns: u64,
        mm_pcid_tag: u16,
    ) -> Self {
        Self {
            tid,
            name: String::from(name),
            class: SchedClass::Deadline {
                runtime_ns,
                deadline_ns,
                period_ns,
            },
            cpu_affinity_mask: u64::MAX,
            mm_pcid_tag,
            vruntime_ns: 0,
            vdeadline_ns: 0,
            dl_remaining_ns: runtime_ns,
            dl_abs_deadline_ns: deadline_ns,
            dl_next_period_ns: period_ns,
            last_run_ns: 0,
            max_wakeup_latency_ns: 0,
            dispatches: 0,
            runnable: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CpuRunqueue {
    pub cpu_id: usize,
    pub deadline_lane: Vec<HybridTask>,
    pub eevdf_lane: Vec<HybridTask>,
    pub avg_vruntime_ns: u64,
    pub active_pcid_tag: u16,
    pub tick_armed: bool,
    pub tickless_no_hz_entries: u64,
    pub no_hz_ticks_saved: u64,
    pub context_switches: u64,
    pub zero_flush_pcid_switches: u64,
    pub work_steals_in: u64,
    pub cache_hot_skips: u64,
}

impl CpuRunqueue {
    pub fn new(cpu_id: usize) -> Self {
        Self {
            cpu_id,
            deadline_lane: Vec::new(),
            eevdf_lane: Vec::new(),
            avg_vruntime_ns: 0,
            active_pcid_tag: 0,
            tick_armed: true,
            tickless_no_hz_entries: 0,
            no_hz_ticks_saved: 0,
            context_switches: 0,
            zero_flush_pcid_switches: 0,
            work_steals_in: 0,
            cache_hot_skips: 0,
        }
    }

    /// Recomputes weighted mean virtual time `V` for EEVDF eligibility (`v_i <= V`).
    pub fn update_avg_vruntime(&mut self) {
        let mut total_w: u128 = 0;
        let mut weighted_v: u128 = 0;
        for t in &self.eevdf_lane {
            if !t.runnable {
                continue;
            }
            if let SchedClass::Eevdf { weight, .. } = t.class {
                total_w += weight as u128;
                weighted_v += (weight as u128) * (t.vruntime_ns as u128);
            }
        }
        if let Some(avg) = weighted_v.checked_div(total_w) {
            self.avg_vruntime_ns = avg as u64;
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DispatchResult {
    pub cpu_id: usize,
    pub tid: u32,
    pub is_deadline: bool,
    pub pcid_tag: u16,
    pub zero_flush_tlb: bool,
    pub slice_executed_ns: u64,
}

/// Multi-core Hybrid EEVDF + Real-Time Deadline Scheduler with Cache-Aware Work Stealing
/// and Tickless Idle (`NO_HZ`).
pub struct HybridEevdfScheduler {
    pub cpus: Vec<CpuRunqueue>,
    pub now_ns: u64,
    pub total_steals: u64,
    pub total_deadline_preemptions: u64,
}

impl HybridEevdfScheduler {
    pub fn new(num_cpus: usize) -> Self {
        let n = num_cpus.clamp(1, MAX_SMP_CPUS);
        let mut cpus = Vec::with_capacity(n);
        for i in 0..n {
            cpus.push(CpuRunqueue::new(i));
        }
        Self {
            cpus,
            now_ns: 0,
            total_steals: 0,
            total_deadline_preemptions: 0,
        }
    }

    /// Enqueues a task onto its preferred CPU (balancing least-loaded compatible CPU).
    pub fn enqueue(&mut self, mut task: HybridTask, preferred_cpu: Option<usize>) -> usize {
        let target = if let Some(c) = preferred_cpu {
            c % self.cpus.len()
        } else {
            // Pick least-loaded CPU permitted by `cpu_affinity_mask`.
            let mut best = 0usize;
            let mut best_load = usize::MAX;
            for (idx, rq) in self.cpus.iter().enumerate() {
                if (task.cpu_affinity_mask & (1u64 << idx)) == 0 {
                    continue;
                }
                let load = rq.deadline_lane.len() * 4 + rq.eevdf_lane.len();
                if load < best_load {
                    best_load = load;
                    best = idx;
                }
            }
            best
        };
        let rq = &mut self.cpus[target];
        rq.tick_armed = true;
        match task.class {
            SchedClass::Deadline { .. } => rq.deadline_lane.push(task),
            SchedClass::Eevdf { weight, slice_ns } => {
                // Place newly enqueued task at current weighted average `V` (zero lag)
                if task.vruntime_ns < rq.avg_vruntime_ns {
                    task.vruntime_ns = rq.avg_vruntime_ns;
                }
                task.vdeadline_ns = task
                    .vruntime_ns
                    .saturating_add((slice_ns.saturating_mul(NICE_0_WEIGHT)) / weight.max(1));
                rq.eevdf_lane.push(task);
                rq.update_avg_vruntime();
            }
        }
        target
    }

    /// Replenishes CBS Deadline budgets whenever a period elapses.
    pub fn replenish_deadlines(&mut self, now_ns: u64) {
        self.now_ns = now_ns;
        for rq in &mut self.cpus {
            for t in &mut rq.deadline_lane {
                if let SchedClass::Deadline {
                    runtime_ns,
                    deadline_ns,
                    period_ns,
                } = t.class
                    && now_ns >= t.dl_next_period_ns
                {
                    t.dl_remaining_ns = runtime_ns;
                    t.dl_abs_deadline_ns = now_ns.saturating_add(deadline_ns);
                    t.dl_next_period_ns = now_ns.saturating_add(period_ns);
                    t.runnable = true;
                    rq.tick_armed = true;
                }
            }
        }
    }

    /// Cache-Aware Work Stealing: checks L3-sibling CPU (`cpu ^ 1`) first, refusing to
    /// migrate cache-hot tasks (`now_ns - last_run_ns < CACHE_HOT_NS`) or affinity-pinned tasks.
    pub fn try_cache_aware_steal(&mut self, thief_cpu: usize) -> bool {
        let n = self.cpus.len();
        if n <= 1 || thief_cpu >= n {
            return false;
        }
        // Build probe order: L3 cache sibling (`cpu ^ 1`) first, then other cores.
        let mut order = Vec::with_capacity(n - 1);
        let sibling = thief_cpu ^ 1;
        if sibling < n && sibling != thief_cpu {
            order.push(sibling);
        }
        for c in 0..n {
            if c != thief_cpu && c != sibling {
                order.push(c);
            }
        }
        let now = self.now_ns;
        let mut stolen: Option<HybridTask> = None;
        for victim in order {
            let vq = &mut self.cpus[victim];
            if vq.eevdf_lane.len() <= 1 {
                continue;
            }
            let mut pick_idx: Option<usize> = None;
            for (i, t) in vq.eevdf_lane.iter().enumerate() {
                if !t.runnable || (t.cpu_affinity_mask & (1u64 << thief_cpu)) == 0 {
                    continue;
                }
                if now.saturating_sub(t.last_run_ns) < CACHE_HOT_NS && t.last_run_ns > 0 {
                    vq.cache_hot_skips += 1;
                    continue;
                }
                pick_idx = Some(i);
                break;
            }
            if let Some(idx) = pick_idx {
                stolen = Some(vq.eevdf_lane.remove(idx));
                vq.update_avg_vruntime();
                break;
            }
        }
        if let Some(task) = stolen {
            let tq = &mut self.cpus[thief_cpu];
            tq.eevdf_lane.push(task);
            tq.update_avg_vruntime();
            tq.work_steals_in += 1;
            tq.tick_armed = true;
            self.total_steals += 1;
            true
        } else {
            false
        }
    }

    /// Runs one scheduling quantum on `cpu_id`:
    /// 1) Isolated **Real-Time Deadline Lane** (`SCHED_DEADLINE` EDF) ALWAYS wins first;
    /// 2) Otherwise **EEVDF** selects the eligible task (`v_i <= V`) with earliest `vdeadline_ns`;
    /// 3) If empty, attempts **Cache-Aware Work Stealing**;
    /// 4) If still idle, enters **Tickless Idle (`NO_HZ`)** stopping periodic timer interrupts!
    pub fn schedule_tick(&mut self, cpu_id: usize, quantum_ns: u64) -> Option<DispatchResult> {
        if cpu_id >= self.cpus.len() {
            return None;
        }
        let now = self.now_ns;

        // 1. Isolated Real-Time Deadline lane (EDF: earliest absolute deadline with budget > 0)
        let dl_pick = self.cpus[cpu_id]
            .deadline_lane
            .iter()
            .enumerate()
            .filter(|(_, t)| t.runnable && t.dl_remaining_ns > 0)
            .min_by_key(|(_, t)| t.dl_abs_deadline_ns)
            .map(|(i, _)| i);

        if let Some(idx) = dl_pick {
            let has_eevdf = !self.cpus[cpu_id].eevdf_lane.is_empty();
            let rq = &mut self.cpus[cpu_id];
            let t = &mut rq.deadline_lane[idx];
            let exec_ns = quantum_ns.min(t.dl_remaining_ns);
            t.dl_remaining_ns = t.dl_remaining_ns.saturating_sub(exec_ns);
            t.last_run_ns = now;
            t.dispatches += 1;
            if t.dl_remaining_ns == 0 {
                t.runnable = false; // Yield cleanly until next period replenishment
            }
            let tid = t.tid;
            let tag = t.mm_pcid_tag;
            let zero_flush = tag != 0;
            rq.active_pcid_tag = tag;
            rq.context_switches += 1;
            if zero_flush {
                rq.zero_flush_pcid_switches += 1;
            }
            if has_eevdf {
                self.total_deadline_preemptions += 1;
            }
            return Some(DispatchResult {
                cpu_id,
                tid,
                is_deadline: true,
                pcid_tag: tag,
                zero_flush_tlb: zero_flush,
                slice_executed_ns: exec_ns,
            });
        }

        // 2. If local EEVDF lane is empty, attempt Cache-Aware Work Stealing first
        if self.cpus[cpu_id].eevdf_lane.iter().all(|t| !t.runnable) {
            let _ = self.try_cache_aware_steal(cpu_id);
        }

        // 3. EEVDF selection: among eligible tasks (`vruntime <= avg_vruntime`), pick min `vdeadline`
        self.cpus[cpu_id].update_avg_vruntime();
        let avg_v = self.cpus[cpu_id].avg_vruntime_ns;
        let eevdf_pick = self.cpus[cpu_id]
            .eevdf_lane
            .iter()
            .enumerate()
            .filter(|(_, t)| t.runnable && t.vruntime_ns <= avg_v)
            .min_by_key(|(_, t)| t.vdeadline_ns)
            .map(|(i, _)| i)
            .or_else(|| {
                // Fallback if rounding shifted all tasks by 1 ns: pick lowest vruntime runnable
                self.cpus[cpu_id]
                    .eevdf_lane
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.runnable)
                    .min_by_key(|(_, t)| t.vruntime_ns)
                    .map(|(i, _)| i)
            });

        if let Some(idx) = eevdf_pick {
            let rq = &mut self.cpus[cpu_id];
            let t = &mut rq.eevdf_lane[idx];
            let (weight, slice_ns) = match t.class {
                SchedClass::Eevdf { weight, slice_ns } => (weight.max(1), slice_ns),
                _ => (NICE_0_WEIGHT, quantum_ns),
            };
            let delta_v = (quantum_ns.saturating_mul(NICE_0_WEIGHT)) / weight;
            t.vruntime_ns = t.vruntime_ns.saturating_add(delta_v.max(1));
            t.vdeadline_ns = t
                .vruntime_ns
                .saturating_add((slice_ns.saturating_mul(NICE_0_WEIGHT)) / weight);
            t.last_run_ns = now;
            t.dispatches += 1;
            let tid = t.tid;
            let tag = t.mm_pcid_tag;
            let zero_flush = tag != 0;
            rq.active_pcid_tag = tag;
            rq.context_switches += 1;
            if zero_flush {
                rq.zero_flush_pcid_switches += 1;
            }
            rq.update_avg_vruntime();
            return Some(DispatchResult {
                cpu_id,
                tid,
                is_deadline: false,
                pcid_tag: tag,
                zero_flush_tlb: zero_flush,
                slice_executed_ns: quantum_ns,
            });
        }

        // 4. Tickless Idle (`NO_HZ`): disarm periodic ticks on idle CPU!
        let rq = &mut self.cpus[cpu_id];
        if rq.tick_armed {
            rq.tick_armed = false;
            rq.tickless_no_hz_entries += 1;
        }
        rq.no_hz_ticks_saved += 1;
        None
    }
}

// =============================================================================
// 2. LOCK-FREE PER-CPU MAGAZINE SLAB ALLOCATOR (`0` LOCKS ON FAST PATH)
// =============================================================================

pub const MAGAZINE_CAPACITY: usize = 64;

#[derive(Clone, Debug)]
pub struct CpuSlabMagazine {
    pub loaded: Vec<u64>,
    pub previous: Vec<u64>,
    pub fast_path_allocs: u64,
    pub fast_path_frees: u64,
    pub depot_refills: u64,
}

impl CpuSlabMagazine {
    fn new() -> Self {
        Self {
            loaded: Vec::with_capacity(MAGAZINE_CAPACITY),
            previous: Vec::with_capacity(MAGAZINE_CAPACITY),
            fast_path_allocs: 0,
            fast_path_frees: 0,
            depot_refills: 0,
        }
    }
}

/// Per-CPU Magazine Slab Cache (`Bonwick / VMem Magazine Layer`):
/// Every CPU allocates and frees objects from its private `loaded` / `previous`
/// magazines with **0 spinlock contention**, swapping with the shared depot only
/// when a full 64-object magazine empties or overflows.
pub struct PerCpuMagazineSlab {
    pub obj_size: usize,
    pub per_cpu: Vec<CpuSlabMagazine>,
    pub depot_full: Vec<Vec<u64>>,
    pub next_slab_addr: u64,
    pub total_lock_free_ops: u64,
    pub total_depot_swaps: u64,
}

impl PerCpuMagazineSlab {
    pub fn new(obj_size: usize, num_cpus: usize, base_addr: u64) -> Self {
        let n = num_cpus.clamp(1, MAX_SMP_CPUS);
        let mut per_cpu = Vec::with_capacity(n);
        let mut cursor = base_addr;
        for _ in 0..n {
            let mut mag = CpuSlabMagazine::new();
            // Pre-warm each CPU's local magazine so first 64 allocs hit 0-lock fast path!
            for _ in 0..MAGAZINE_CAPACITY {
                mag.loaded.push(cursor);
                cursor = cursor.wrapping_add(obj_size as u64);
            }
            per_cpu.push(mag);
        }
        Self {
            obj_size: obj_size.max(16),
            per_cpu,
            depot_full: Vec::new(),
            next_slab_addr: cursor,
            total_lock_free_ops: 0,
            total_depot_swaps: 0,
        }
    }

    #[inline]
    pub fn alloc(&mut self, cpu_id: usize) -> u64 {
        let idx = cpu_id % self.per_cpu.len();
        let mag = &mut self.per_cpu[idx];
        if let Some(addr) = mag.loaded.pop() {
            mag.fast_path_allocs += 1;
            self.total_lock_free_ops += 1;
            return addr;
        }
        if !mag.previous.is_empty() {
            core::mem::swap(&mut mag.loaded, &mut mag.previous);
            let addr = mag.loaded.pop().unwrap_or(0);
            mag.fast_path_allocs += 1;
            self.total_lock_free_ops += 1;
            return addr;
        }
        // Slow path: refill full magazine from depot or fresh buddy slab page
        mag.depot_refills += 1;
        self.total_depot_swaps += 1;
        if let Some(full_mag) = self.depot_full.pop() {
            mag.loaded = full_mag;
        } else {
            for _ in 0..MAGAZINE_CAPACITY {
                mag.loaded.push(self.next_slab_addr);
                self.next_slab_addr = self.next_slab_addr.wrapping_add(self.obj_size as u64);
            }
        }
        mag.loaded.pop().unwrap_or(0)
    }

    #[inline]
    pub fn free(&mut self, cpu_id: usize, addr: u64) {
        let idx = cpu_id % self.per_cpu.len();
        let mag = &mut self.per_cpu[idx];
        if mag.loaded.len() < MAGAZINE_CAPACITY {
            mag.loaded.push(addr);
            mag.fast_path_frees += 1;
            self.total_lock_free_ops += 1;
            return;
        }
        if mag.previous.is_empty() {
            core::mem::swap(&mut mag.loaded, &mut mag.previous);
            mag.loaded.push(addr);
            mag.fast_path_frees += 1;
            self.total_lock_free_ops += 1;
            return;
        }
        // Push full magazine back to central depot
        let full = core::mem::replace(
            &mut mag.previous,
            Vec::with_capacity(MAGAZINE_CAPACITY),
        );
        self.depot_full.push(full);
        self.total_depot_swaps += 1;
        core::mem::swap(&mut mag.loaded, &mut mag.previous);
        mag.loaded.push(addr);
    }
}

// =============================================================================
// 3. SAFE EPOCH-BASED READ-COPY-UPDATE (`AqRCU`) + 3 LOCK-FREE HOT PATHS
// =============================================================================

/// Safe `#![forbid(unsafe_code)]` Epoch-Based Read-Copy-Update (`AqRCU`) domain.
/// Readers acquire **ZERO spinlocks** — only recording an atomic epoch pin while
/// reading an immutable `Arc<T>` snapshot. Writers publish a new `Arc<T>` copy,
/// advance the global epoch, and defer old snapshot reclamation until all CPUs
/// leave older epochs (`grace period complete`).
pub struct AqRcuDomain<T> {
    global_epoch: AtomicU64,
    reader_epochs: [AtomicU64; MAX_SMP_CPUS],
    current: Arc<T>,
    retired: Vec<(u64, Arc<T>)>,
    pub lock_free_reads: AtomicU64,
    pub rcu_updates: u64,
    pub reclaimed_snapshots: u64,
}

const READER_INACTIVE: u64 = u64::MAX;

impl<T> AqRcuDomain<T> {
    pub fn new(initial: T) -> Self {
        Self {
            global_epoch: AtomicU64::new(1),
            reader_epochs: core::array::from_fn(|_| AtomicU64::new(READER_INACTIVE)),
            current: Arc::new(initial),
            retired: Vec::new(),
            lock_free_reads: AtomicU64::new(0),
            rcu_updates: 0,
            reclaimed_snapshots: 0,
        }
    }

    /// Lock-free RCU read-side critical section: ZERO spinlocks, atomic epoch pin only!
    #[inline]
    pub fn read_lock_free<R>(&self, cpu_id: usize, f: impl FnOnce(&T) -> R) -> R {
        let slot = cpu_id % MAX_SMP_CPUS;
        let ep = self.global_epoch.load(Ordering::Acquire);
        self.reader_epochs[slot].store(ep, Ordering::Release);
        let out = f(&self.current);
        self.reader_epochs[slot].store(READER_INACTIVE, Ordering::Release);
        self.lock_free_reads.fetch_add(1, Ordering::Relaxed);
        out
    }

    /// Publishes a replacement immutable snapshot (`Copy-Update`), advancing the epoch
    /// and reclaiming every retired generation whose grace period has completed.
    pub fn publish_update(&mut self, next_val: T) -> usize {
        let old_epoch = self.global_epoch.fetch_add(1, Ordering::AcqRel);
        let old_arc = core::mem::replace(&mut self.current, Arc::new(next_val));
        self.retired.push((old_epoch, old_arc));
        self.rcu_updates += 1;
        self.reclaim_grace_period()
    }

    /// Reclaims all retired snapshots strictly older than the minimum active reader epoch.
    pub fn reclaim_grace_period(&mut self) -> usize {
        let mut min_active = u64::MAX;
        for slot in &self.reader_epochs {
            let e = slot.load(Ordering::Acquire);
            if e < min_active {
                min_active = e;
            }
        }
        let before = self.retired.len();
        self.retired.retain(|(ep, _)| *ep >= min_active);
        let freed = before.saturating_sub(self.retired.len());
        self.reclaimed_snapshots += freed as u64;
        freed
    }

    pub fn active_epoch(&self) -> u64 {
        self.global_epoch.load(Ordering::Acquire)
    }

    pub fn pending_retired(&self) -> usize {
        self.retired.len()
    }
}

/// Hot Path 1: Per-Process Lock-Free Open File Descriptor Table (`fdtable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RcuFdEntry {
    pub fd: i32,
    pub inode_id: u64,
    pub flags: u32,
    pub offset: u64,
    pub shadow_handle_id: u64,
}

pub struct RcuFdTable {
    pub rcu: AqRcuDomain<Vec<Option<RcuFdEntry>>>,
}

impl RcuFdTable {
    pub fn new(capacity: usize) -> Self {
        Self {
            rcu: AqRcuDomain::new(vec![None; capacity.max(64)]),
        }
    }

    /// Zero-spinlock FD lookup used on every `read`/`write`/`poll` hot path!
    #[inline]
    pub fn lookup_lock_free(&self, cpu_id: usize, fd: i32) -> Option<RcuFdEntry> {
        if fd < 0 {
            return None;
        }
        self.rcu
            .read_lock_free(cpu_id, |tbl| tbl.get(fd as usize).and_then(|e| e.clone()))
    }

    pub fn install_fd(&mut self, entry: RcuFdEntry) {
        let mut next = (*self.rcu.current).clone();
        let idx = entry.fd.max(0) as usize;
        if idx >= next.len() {
            next.resize(idx + 32, None);
        }
        next[idx] = Some(entry);
        self.rcu.publish_update(next);
    }

    pub fn close_fd(&mut self, fd: i32) {
        if fd < 0 {
            return;
        }
        let mut next = (*self.rcu.current).clone();
        if let Some(slot) = next.get_mut(fd as usize) {
            *slot = None;
        }
        self.rcu.publish_update(next);
    }
}

/// Hot Path 2: Lock-Free VFS Directory Entry Cache (`dcache` — RCU Path Walk).
#[derive(Clone, Debug)]
pub struct DcacheNode {
    pub inode_id: u64,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub children: BTreeMap<String, u64>,
}

pub struct RcuDcache {
    pub rcu: AqRcuDomain<BTreeMap<u64, DcacheNode>>,
    pub walk_hits: AtomicUsize,
}

impl RcuDcache {
    pub fn new() -> Self {
        let mut root_map = BTreeMap::new();
        root_map.insert(
            1,
            DcacheNode {
                inode_id: 1,
                is_dir: true,
                size_bytes: 0,
                children: BTreeMap::new(),
            },
        );
        Self {
            rcu: AqRcuDomain::new(root_map),
            walk_hits: AtomicUsize::new(0),
        }
    }

    pub fn insert_path(&mut self, path: &str, inode_id: u64, is_dir: bool, size_bytes: u64) {
        let mut next = (*self.rcu.current).clone();
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let mut parent = 1u64;
        let mut next_synthetic = 10_000u64 + next.len() as u64;
        for (i, seg) in parts.iter().enumerate() {
            let is_last = i + 1 == parts.len();
            let child_id = if let Some(existing) = next.get(&parent).and_then(|n| n.children.get(*seg).copied()) {
                existing
            } else {
                let id = if is_last {
                    inode_id
                } else {
                    next_synthetic += 1;
                    next_synthetic
                };
                if let Some(pnode) = next.get_mut(&parent) {
                    pnode.children.insert(String::from(*seg), id);
                }
                next.insert(
                    id,
                    DcacheNode {
                        inode_id: id,
                        is_dir: if is_last { is_dir } else { true },
                        size_bytes: if is_last { size_bytes } else { 0 },
                        children: BTreeMap::new(),
                    },
                );
                id
            };
            parent = child_id;
        }
        self.rcu.publish_update(next);
    }

    /// Lock-free RCU Path Walk (`/Users/mohamed/Documents/report.pdf` -> `inode_id`).
    #[inline]
    pub fn walk_path_lock_free(&self, cpu_id: usize, path: &str) -> Option<u64> {
        let out = self.rcu.read_lock_free(cpu_id, |nodes| {
            let mut cur = 1u64;
            for seg in path.split('/').filter(|s| !s.is_empty()) {
                let node = nodes.get(&cur)?;
                cur = *node.children.get(seg)?;
            }
            Some(cur)
        });
        if out.is_some() {
            self.walk_hits.fetch_add(1, Ordering::Relaxed);
        }
        out
    }
}

impl Default for RcuDcache {
    fn default() -> Self {
        Self::new()
    }
}

/// Hot Path 3: Lock-Free Process/Thread Lookup & Capability Verification Table.
pub const CAP_FS_READ: u64 = 1 << 0;
pub const CAP_FS_WRITE: u64 = 1 << 1;
pub const CAP_NET_CLIENT: u64 = 1 << 2;
pub const CAP_IPC_SEND: u64 = 1 << 3;
pub const CAP_AQRING_SQPOLL: u64 = 1 << 4;
pub const CAP_DRIVER_DMA: u64 = 1 << 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcCapEntry {
    pub pid: u32,
    pub uid: u32,
    pub cap_mask: u64,
    pub pcid_tag: u16,
}

pub struct RcuProcessCapTable {
    pub rcu: AqRcuDomain<BTreeMap<u32, ProcCapEntry>>,
}

impl RcuProcessCapTable {
    pub fn new() -> Self {
        Self {
            rcu: AqRcuDomain::new(BTreeMap::new()),
        }
    }

    pub fn register_process(&mut self, entry: ProcCapEntry) {
        let mut next = (*self.rcu.current).clone();
        next.insert(entry.pid, entry);
        self.rcu.publish_update(next);
    }

    /// Zero-spinlock Capability check on every syscall / IPC / AqRing gate!
    #[inline]
    pub fn check_cap_lock_free(&self, cpu_id: usize, pid: u32, required_cap: u64) -> bool {
        self.rcu.read_lock_free(cpu_id, |tbl| {
            tbl.get(&pid)
                .map(|p| (p.cap_mask & required_cap) == required_cap)
                .unwrap_or(false)
        })
    }
}

impl Default for RcuProcessCapTable {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eevdf_deadline_no_hz_slab_rcu_dcache_and_cap_table_work() {
        let mut sched = HybridEevdfScheduler::new(2);
        sched.enqueue(HybridTask::new_eevdf(10, "worker", 1024, 4_000_000, 1), Some(0));
        sched.enqueue(
            HybridTask::new_deadline(1, "prism", 2_000_000, 16_000_000, 16_000_000, 2),
            Some(0),
        );
        // Deadline preempts EEVDF on CPU 0; idle CPU 1 saves NO_HZ ticks
        let pick0 = sched.schedule_tick(0, 500_000).unwrap();
        assert_eq!(pick0.tid, 1);
        assert!(sched.schedule_tick(1, 500_000).is_none());
        assert_eq!(sched.cpus[1].no_hz_ticks_saved, 1);

        // Per-CPU Magazine Slab lock-free alloc + free
        let mut slab = PerCpuMagazineSlab::new(64, 2, 0x1000_0000);
        let obj = slab.alloc(0);
        assert!(obj >= 0x1000_0000);
        slab.free(0, obj);
        assert!(slab.total_lock_free_ops >= 2);

        // Lock-free RCU Dcache path walk
        let mut dcache = RcuDcache::new();
        dcache.insert_path("/etc/ammqr/config.toml", 77, false, 512);
        assert_eq!(dcache.walk_path_lock_free(0, "/etc/ammqr/config.toml"), Some(77));
        assert_eq!(dcache.walk_path_lock_free(0, "/etc/missing"), None);

        // Lock-free RCU Capability table
        let mut caps = RcuProcessCapTable::new();
        caps.register_process(ProcCapEntry {
            pid: 55,
            uid: 1000,
            cap_mask: CAP_FS_READ | CAP_IPC_SEND,
            pcid_tag: 5,
        });
        assert!(caps.check_cap_lock_free(0, 55, CAP_FS_READ));
        assert!(!caps.check_cap_lock_free(0, 55, CAP_DRIVER_DMA));
    }
}
