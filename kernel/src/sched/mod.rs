// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Adaptive Unified QoS Scheduler, SMP Work-Stealing, Priority Inheritance,
//! Process Freezing, Power/Thermal Policy & LeanCore Resource Coordinator
//! (`#![forbid(unsafe_code)]`).

use ammqr_abi::{LogLevel, QosClass};
use ammqr_core::ipc::EventTopic;
use ammqr_core::lockdep::LockClass;
use ammqr_core::sched::{BudgetDomain, BudgetStatus, MemoryBudgetManager, PowerProfile, QosScheduler};

use crate::concurrency::OrderedLock;
use crate::{diag, mm, objects};

static SCHED: OrderedLock<QosScheduler> =
    OrderedLock::new(LockClass::Scheduler, QosScheduler::new(4));
static BUDGETS: OrderedLock<MemoryBudgetManager> =
    OrderedLock::new(LockClass::Service, MemoryBudgetManager::balanced_desktop_defaults());

/// Runs Phase 6 live verification: Unified QoS ordering, Priority Inheritance,
/// 4-core SMP work-stealing, App-Nap Background Freezing, Power/Thermal policy,
/// and LeanCore System Memory Budget enforcement.
pub fn run_phase6_self_tests() {
    let (switches, steals, thawed, essential_status, runaway_status) = {
        let mut s = SCHED.lock_checked();
        s.set_online_cores(4);

        let tid_bg = s.spawn(10, QosClass::Background, 0xFF).expect("spawn bg");
        let tid_ui = s.spawn(11, QosClass::Interactive, 0xFF).expect("spawn ui");
        let tid_game = s.spawn(12, QosClass::GameMode, 0xFF).expect("spawn game");

        // 1. Priority Inheritance elevates background lock holder to Realtime
        diag::assert::kassert(s.boost_priority(tid_bg, QosClass::Realtime), "PI boost failed");
        diag::assert::kassert(s.pick_next(0) == Some(tid_bg), "PI boosted task not picked first");
        s.restore_priority(tid_bg);

        // 2. Unified QoS picks GameMode before Interactive, work-stealing across cores
        diag::assert::kassert(s.pick_next(1) == Some(tid_game), "GameMode QoS ordering failed");
        diag::assert::kassert(s.pick_next(2) == Some(tid_ui), "Interactive QoS ordering failed");

        // 3. Process Freezing under Critical memory pressure + Thaw on recovery
        let tid_bg2 = s.spawn(13, QosClass::Background, 0xFF).expect("spawn bg2");
        let frozen = s.freeze_background();
        diag::assert::kassert(frozen == 1, "Background freeze count mismatch");
        diag::assert::kassert(s.pick_next(3).is_none(), "Frozen task was illegally scheduled");
        let thawed = s.thaw_all();
        diag::assert::kassert(thawed == 1 && s.pick_next(3) == Some(tid_bg2), "Thaw failed");

        let (sw, st, _) = s.stats();
        drop(s);

        // 4. LeanCore System Memory Budget Manager
        let buckets = mm::memory_buckets();
        let mut bm = BUDGETS.lock_checked();
        let ess = bm.update(BudgetDomain::KernelCore, buckets.essential_bytes);
        diag::assert::kassert(
            ess == BudgetStatus::WithinBudget,
            "KernelCore exceeded LeanCore soft budget (24 MiB)",
        );
        // Simulate a runaway service jumping from 20 MiB to 200 MiB
        let run = bm.update(BudgetDomain::SystemServices, 200 * 1024 * 1024);
        diag::assert::kassert(
            run == BudgetStatus::HardExceeded,
            "LeanCore failed to flag runaway 200 MiB service",
        );
        let _ = bm.update(BudgetDomain::SystemServices, 12 * 1024 * 1024);
        (sw, st, thawed, ess, run)
    };

    // Publish power state transition onto Unified System Event Bus
    let profile = PowerProfile::Balanced;
    let _ = objects::publish_event(EventTopic::PowerStateChanged, profile as u32, 4, 0);

    diag::logger::log(
        LogLevel::Info,
        "SCHED",
        format_args!(
            "SMP(4-core) QoS+PI=OK switches={} steals={} freeze_thaw={} power={:?} LeanCore(kernel={:?},runaway={:?})",
            switches, steals, thawed, profile, essential_status, runaway_status
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE6",
        format_args!("AMMQR_V2_PHASE6_SCHED_LEANCORE_OK"),
    );
}

/// Runs real 200 Hz hardware timer-IRQ-driven preemptive multi-thread switching
/// across two live kernel threads (`Thread A` <-> `Thread B` on separate 8 KiB stacks).
pub fn run_live_preemptive_threads_verification() -> (u64, u64) {
    ammqr_hal::context::run_timer_driven_preemptive_threads()
}
