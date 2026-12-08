// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled **4-Class Modular Scheduler Hierarchy** (`Stop` > `RealTime` > `Fair` > `Idle`),
//! **Exponential-Decay `LoadAvg`**, & **Syscall Telemetry Profiler** (`Features #72, #73, #107, #118`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ammqr_abi::Errno;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SchedPolicy {
    Normal = 0,
    Fifo = 1,
    RoundRobin = 2,
    Batch = 3,
    Idle = 5,
    Stop = 99,
}

#[derive(Clone, Debug)]
pub struct SchedEntity {
    pub tid: u32,
    pub policy: SchedPolicy,
    pub rt_priority: u8,  // 1..=99 for FIFO/RR
    pub nice: i8,         // -20..=+19 for Normal/Batch
    pub vruntime_ns: u64, // Fair class EEVDF virtual runtime
    pub cpu_affinity_mask: u64,
    pub ioprio: u16,
    pub runnable: bool,
    pub rr_seq: u64,
}

impl SchedEntity {
    pub fn fair(tid: u32, nice: i8) -> Self {
        Self {
            tid,
            policy: SchedPolicy::Normal,
            rt_priority: 0,
            nice: nice.clamp(-20, 19),
            vruntime_ns: 0,
            cpu_affinity_mask: u64::MAX,
            ioprio: (2 << 13) | 4, // IOPRIO_CLASS_BE, level 4
            runnable: true,
            rr_seq: 0,
        }
    }

    pub fn weight(&self) -> u64 {
        // Exact Linux `sched_prio_to_weight` table for nice -20..=+19 (strictly monotonic; nice 0 = 1024)
        const PRIO_TO_WEIGHT: [u64; 40] = [
            88761, 71755, 56483, 46273, 36291, 29154, 23254, 18705, 14949, 11916,
            9548,  7620,  6100,  4904,  3906,  3121,  2501,  1991,  1586,  1277,
            1024,  820,   655,   526,   423,   335,   272,   215,   172,   137,
            110,   87,    70,    56,    45,    36,    29,    23,    18,    15,
        ];
        let idx = (self.nice.clamp(-20, 19) + 20) as usize;
        PRIO_TO_WEIGHT[idx]
    }
}

/// 4-Class Linux/Asterinas Modular Scheduler (`Stop` > `RealTime` > `Fair` > `Idle`, `#72, #73`).
#[derive(Clone, Debug, Default)]
pub struct FourClassScheduler {
    tasks: BTreeMap<u32, SchedEntity>,
    pub load_1m_fp: u32,  // fixed-point * 100
    pub load_5m_fp: u32,
    pub load_15m_fp: u32,
    pub total_picks: u64,
    rr_clock: u64,
}

impl FourClassScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&mut self, ent: SchedEntity) {
        self.tasks.insert(ent.tid, ent);
    }

    pub fn set_scheduler(&mut self, tid: u32, policy: SchedPolicy, rt_prio: u8) -> Result<(), Errno> {
        let t = self.tasks.get_mut(&tid).ok_or(Errno::NoEnt)?;
        match policy {
            SchedPolicy::Fifo | SchedPolicy::RoundRobin => {
                if !(1..=99).contains(&rt_prio) {
                    return Err(Errno::Inval);
                }
                t.policy = policy;
                t.rt_priority = rt_prio;
            }
            _ => {
                t.policy = policy;
                t.rt_priority = 0;
            }
        }
        Ok(())
    }

    pub fn set_nice(&mut self, tid: u32, nice: i8) -> Result<(), Errno> {
        let t = self.tasks.get_mut(&tid).ok_or(Errno::NoEnt)?;
        t.nice = nice.clamp(-20, 19);
        Ok(())
    }

    pub fn set_affinity(&mut self, tid: u32, mask: u64) -> Result<(), Errno> {
        if mask == 0 {
            return Err(Errno::Inval);
        }
        self.tasks.get_mut(&tid).ok_or(Errno::NoEnt)?.cpu_affinity_mask = mask;
        Ok(())
    }

    pub fn set_ioprio(&mut self, tid: u32, ioprio: u16) -> Result<(), Errno> {
        self.tasks.get_mut(&tid).ok_or(Errno::NoEnt)?.ioprio = ioprio;
        Ok(())
    }

    /// Strict 4-class selection for `cpu_id`: `Stop` -> highest `RT` -> lowest `vruntime` `Fair` -> `Idle`!
    pub fn pick_next(&mut self, cpu_id: u32) -> Option<u32> {
        let cpu_bit = 1u64 << (cpu_id % 64);
        let eligible: Vec<&SchedEntity> = self
            .tasks
            .values()
            .filter(|t| t.runnable && (t.cpu_affinity_mask & cpu_bit) != 0)
            .collect();

        // 1. Stop class (highest: CPU hotplug/migration)
        if let Some(t) = eligible.iter().find(|t| t.policy == SchedPolicy::Stop) {
            self.total_picks += 1;
            return Some(t.tid);
        }
        // 2. RealTime class (`SCHED_FIFO` / `SCHED_RR`, highest rt_priority wins; equal-priority RR rotates!)
        if let Some((tid, policy)) = eligible
            .iter()
            .filter(|t| matches!(t.policy, SchedPolicy::Fifo | SchedPolicy::RoundRobin))
            .max_by_key(|t| (t.rt_priority, u64::MAX - t.rr_seq, u32::MAX - t.tid))
            .map(|t| (t.tid, t.policy))
        {
            if policy == SchedPolicy::RoundRobin {
                self.rr_clock = self.rr_clock.wrapping_add(1);
                if let Some(task) = self.tasks.get_mut(&tid) {
                    task.rr_seq = self.rr_clock;
                }
            }
            self.total_picks += 1;
            return Some(tid);
        }
        // 3. Fair class (`SCHED_NORMAL` / `SCHED_BATCH`, lowest vruntime wins!)
        if let Some(t) = eligible
            .iter()
            .filter(|t| matches!(t.policy, SchedPolicy::Normal | SchedPolicy::Batch))
            .min_by_key(|t| (t.vruntime_ns, t.tid))
        {
            self.total_picks += 1;
            return Some(t.tid);
        }
        // 4. Idle class
        let idle = eligible.iter().find(|t| t.policy == SchedPolicy::Idle).map(|t| t.tid);
        if idle.is_some() {
            self.total_picks += 1;
        }
        idle
    }

    /// Charges actual CPU delta to `tid`, advancing Fair `vruntime` inversely proportional to `nice` weight.
    pub fn charge_runtime(&mut self, tid: u32, delta_ns: u64) {
        if let Some(t) = self.tasks.get_mut(&tid) {
            let w = t.weight().max(1);
            t.vruntime_ns = t.vruntime_ns.saturating_add((delta_ns * 1024) / w);
        }
    }

    /// Updates exponential-decay 1m/5m/15m Load Average (`Feature #107`).
    pub fn sample_loadavg(&mut self) {
        let active = (self.tasks.values().filter(|t| t.runnable).count() as u32) * 100;
        self.load_1m_fp = (self.load_1m_fp * 92 + active * 8) / 100;
        self.load_5m_fp = (self.load_5m_fp * 98 + active * 2) / 100;
        self.load_15m_fp = (self.load_15m_fp * 99 + active) / 100;
    }

    pub fn format_proc_loadavg(&self) -> String {
        let runnable = self.tasks.values().filter(|t| t.runnable).count().max(1);
        let total = self.tasks.len().max(1);
        format!(
            "{}.{:02} {}.{:02} {}.{:02} {}/{} {}\n",
            self.load_1m_fp / 100,
            self.load_1m_fp % 100,
            self.load_5m_fp / 100,
            self.load_5m_fp % 100,
            self.load_15m_fp / 100,
            self.load_15m_fp % 100,
            runnable,
            total,
            total
        )
    }
}

/// Kernel Syscall & Coverage Telemetry Profiler (`sys:coverage`, Feature `#118`).
#[derive(Clone, Debug, Default)]
pub struct SyscallProfiler {
    counts: BTreeMap<u64, (u64, u64)>, // nr -> (invocations, total_ns)
}

impl SyscallProfiler {
    pub fn record(&mut self, nr: u64, dur_ns: u64) {
        let e = self.counts.entry(nr).or_insert((0, 0));
        e.0 += 1;
        e.1 = e.1.saturating_add(dur_ns);
    }

    pub fn unique_syscalls_hit(&self) -> usize {
        self.counts.len()
    }

    pub fn format_report(&self) -> String {
        let total_calls: u64 = self.counts.values().map(|(c, _)| *c).sum();
        format!(
            "SYSCALL_COVERAGE unique={} total_calls={}\n",
            self.counts.len(),
            total_calls
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_class_scheduler_strict_hierarchy_loadavg_and_profiler() {
        let mut s = FourClassScheduler::new();
        s.enqueue(SchedEntity::fair(10, 0));
        let mut idle = SchedEntity::fair(11, 19);
        idle.policy = SchedPolicy::Idle;
        s.enqueue(idle);
        s.enqueue(SchedEntity::fair(12, -10));
        s.set_scheduler(12, SchedPolicy::Fifo, 80).unwrap();
        // RT FIFO beats Fair and Idle!
        assert_eq!(s.pick_next(0), Some(12));

        let mut stop = SchedEntity::fair(1, 0);
        stop.policy = SchedPolicy::Stop;
        s.enqueue(stop);
        // Stop beats RT!
        assert_eq!(s.pick_next(0), Some(1));

        s.sample_loadavg();
        assert!(s.format_proc_loadavg().contains('/'));

        let mut prof = SyscallProfiler::default();
        prof.record(1, 120);
        prof.record(228, 35);
        assert_eq!(prof.unique_syscalls_hit(), 2);

        // Equal-priority SCHED_RR tasks must rotate fairly instead of starving higher TIDs
        let mut rr = FourClassScheduler::new();
        rr.enqueue(SchedEntity::fair(20, 0));
        rr.enqueue(SchedEntity::fair(21, 0));
        rr.enqueue(SchedEntity::fair(22, 0));
        rr.set_scheduler(20, SchedPolicy::RoundRobin, 50).unwrap();
        rr.set_scheduler(21, SchedPolicy::RoundRobin, 50).unwrap();
        rr.set_scheduler(22, SchedPolicy::RoundRobin, 50).unwrap();
        assert_eq!(rr.pick_next(0), Some(20));
        assert_eq!(rr.pick_next(0), Some(21));
        assert_eq!(rr.pick_next(0), Some(22));
        assert_eq!(rr.pick_next(0), Some(20));

        // Regression: nice -20..+19 weights must be strictly decreasing (no -4..-1 inversion!)
        for n in -20i8..19 {
            assert!(
                SchedEntity::fair(1, n).weight() > SchedEntity::fair(2, n + 1).weight(),
                "priority inversion between nice {n} and {}",
                n + 1
            );
        }
        assert_eq!(SchedEntity::fair(1, 0).weight(), 1024);
    }
}
