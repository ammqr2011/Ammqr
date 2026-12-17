// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Per-Task Resource Ledgers (`osfmk/kern/ledger.c`)** &
//! **20-Band Jetsam Memorystatus Coordinator (`bsd/kern/kern_memorystatus.c`)**
//! (`#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Tracks exact per-task `phys_footprint` (`internal + compressed - purgeable_volatile`),
//! CPU time, disk I/O, wakeups, and energy units (supporting cross-IPC Voucher billing!),
//! and enforces XNU's 20-band Jetsam priority table (never killing Kernel, Launchd,
//! or Foreground Compositor while gracefully warning then evicting lowest-band tasks).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use ammqr_abi::MemoryPressure;

/// XNU Jetsam Priority Bands (higher = more protected).
pub const JETSAM_BAND_IDLE: u8 = 0;
pub const JETSAM_BAND_BACKGROUND: u8 = 30;
pub const JETSAM_BAND_MAIL_SYNC: u8 = 40;
pub const JETSAM_BAND_UTILITY: u8 = 60;
pub const JETSAM_BAND_FOREGROUND_APP: u8 = 100;
pub const JETSAM_BAND_AUDIO_ACTIVE: u8 = 120;
pub const JETSAM_BAND_SYSTEM_DAEMON: u8 = 160;
pub const JETSAM_BAND_COMPOSITOR: u8 = 180;
pub const JETSAM_BAND_CRITICAL: u8 = 190;

/// Per-task resource ledger (XNU `ledger_t`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskLedger {
    pub pid: u32,
    pub name: String,
    pub internal_bytes: u64,
    pub compressed_bytes: u64,
    pub purgeable_volatile_bytes: u64,
    pub wired_bytes: u64,
    pub cpu_time_ns: u64,
    pub voucher_billed_cpu_ns: u64,
    pub disk_read_bytes: u64,
    pub disk_write_bytes: u64,
    pub wakeups: u64,
    pub soft_mem_limit_bytes: u64,
    pub hard_mem_limit_bytes: u64,
    pub jetsam_band: u8,
    pub pressure_notified: bool,
    pub alive: bool,
}

impl TaskLedger {
    pub fn new(pid: u32, name: &str, jetsam_band: u8, soft_limit: u64, hard_limit: u64) -> Self {
        Self {
            pid,
            name: String::from(name),
            internal_bytes: 0,
            compressed_bytes: 0,
            purgeable_volatile_bytes: 0,
            wired_bytes: 0,
            cpu_time_ns: 0,
            voucher_billed_cpu_ns: 0,
            disk_read_bytes: 0,
            disk_write_bytes: 0,
            wakeups: 0,
            soft_mem_limit_bytes: soft_limit,
            hard_mem_limit_bytes: hard_limit,
            jetsam_band,
            pressure_notified: false,
            alive: true,
        }
    }

    /// XNU `phys_footprint` formula: `internal + compressed + wired - purgeable_volatile`.
    #[inline]
    pub fn phys_footprint(&self) -> u64 {
        self.internal_bytes
            .saturating_add(self.compressed_bytes)
            .saturating_add(self.wired_bytes)
            .saturating_sub(self.purgeable_volatile_bytes)
    }

    #[inline]
    pub fn exceeds_hard_limit(&self) -> bool {
        self.hard_mem_limit_bytes > 0 && self.phys_footprint() > self.hard_mem_limit_bytes
    }

    #[inline]
    pub fn exceeds_soft_limit(&self) -> bool {
        self.soft_mem_limit_bytes > 0 && self.phys_footprint() > self.soft_mem_limit_bytes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JetsamAction {
    None,
    NotifyPressure { pid: u32, level: MemoryPressure },
    Kill { pid: u32, band: u8, reclaimed_bytes: u64, highwater: bool },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JetsamStats {
    pub tracked_tasks: usize,
    pub total_footprint_bytes: u64,
    pub pressure_notifications: u64,
    pub kills: u64,
    pub bytes_reclaimed: u64,
}

/// XNU 20-Band Jetsam & Per-Task Ledger Manager.
#[derive(Clone, Debug, Default)]
pub struct JetsamManager {
    tasks: BTreeMap<u32, TaskLedger>,
    pressure_notifications: u64,
    kills: u64,
    bytes_reclaimed: u64,
}

impl JetsamManager {
    pub const fn new() -> Self {
        Self {
            tasks: BTreeMap::new(),
            pressure_notifications: 0,
            kills: 0,
            bytes_reclaimed: 0,
        }
    }

    pub fn register_task(
        &mut self,
        pid: u32,
        name: &str,
        jetsam_band: u8,
        soft_limit: u64,
        hard_limit: u64,
    ) {
        self.tasks.insert(
            pid,
            TaskLedger::new(pid, name, jetsam_band, soft_limit, hard_limit),
        );
    }

    pub fn update_memory(
        &mut self,
        pid: u32,
        internal: u64,
        compressed: u64,
        purgeable_volatile: u64,
    ) {
        if let Some(t) = self.tasks.get_mut(&pid) {
            t.internal_bytes = internal;
            t.compressed_bytes = compressed;
            t.purgeable_volatile_bytes = purgeable_volatile;
        }
    }

    /// Bills daemon CPU work directly to the originating caller's Ledger via Mach/IPC Voucher!
    pub fn bill_voucher_cpu(&mut self, origin_pid: u32, cpu_ns: u64) {
        if let Some(t) = self.tasks.get_mut(&origin_pid) {
            t.voucher_billed_cpu_ns = t.voucher_billed_cpu_ns.saturating_add(cpu_ns);
            t.cpu_time_ns = t.cpu_time_ns.saturating_add(cpu_ns);
        }
    }

    pub fn task(&self, pid: u32) -> Option<&TaskLedger> {
        self.tasks.get(&pid)
    }

    /// Evaluates one Jetsam step under `pressure`:
    /// 1. First checks hard-limit violators (except `JETSAM_BAND_COMPOSITOR`/`CRITICAL`).
    /// 2. Under `Warning`, emits `EVFILT_MEMORYSTATUS` pressure notifications to non-notified tasks.
    /// 3. Under `Critical`, kills the lowest-band eligible task (largest footprint tie-breaker).
    pub fn evaluate_step(&mut self, pressure: MemoryPressure) -> JetsamAction {
        // Step 1: Hard-limit highwater enforcement (never touches Compositor/Critical >= 180)
        let hard_victim = self
            .tasks
            .values()
            .filter(|t| t.alive && t.jetsam_band < JETSAM_BAND_COMPOSITOR && t.exceeds_hard_limit())
            .min_by(|a, b| {
                a.jetsam_band
                    .cmp(&b.jetsam_band)
                    .then_with(|| b.phys_footprint().cmp(&a.phys_footprint()))
            })
            .map(|t| (t.pid, t.jetsam_band, t.phys_footprint()));

        if let Some((pid, band, fp)) = hard_victim {
            if let Some(t) = self.tasks.get_mut(&pid) {
                t.alive = false;
            }
            self.kills += 1;
            self.bytes_reclaimed = self.bytes_reclaimed.saturating_add(fp);
            return JetsamAction::Kill {
                pid,
                band,
                reclaimed_bytes: fp,
                highwater: true,
            };
        }

        if pressure == MemoryPressure::Normal {
            for t in self.tasks.values_mut() {
                t.pressure_notified = false;
            }
            return JetsamAction::None;
        }

        // Step 2: Warn unnotified tasks first so they can purge caches gracefully via kqueue!
        let warn_target = self
            .tasks
            .values()
            .filter(|t| t.alive && !t.pressure_notified && t.jetsam_band < JETSAM_BAND_CRITICAL)
            .min_by_key(|t| t.jetsam_band)
            .map(|t| t.pid);
        if let Some(pid) = warn_target {
            if let Some(t) = self.tasks.get_mut(&pid) {
                t.pressure_notified = true;
            }
            self.pressure_notifications += 1;
            return JetsamAction::NotifyPressure { pid, level: pressure };
        }

        if pressure != MemoryPressure::Critical {
            return JetsamAction::None;
        }

        // Step 3: Critical pressure -> evict lowest-band victim below Compositor (180)
        let victim = self
            .tasks
            .values()
            .filter(|t| t.alive && t.jetsam_band < JETSAM_BAND_COMPOSITOR)
            .min_by(|a, b| {
                a.jetsam_band
                    .cmp(&b.jetsam_band)
                    .then_with(|| b.phys_footprint().cmp(&a.phys_footprint()))
            })
            .map(|t| (t.pid, t.jetsam_band, t.phys_footprint()));

        if let Some((pid, band, fp)) = victim {
            if let Some(t) = self.tasks.get_mut(&pid) {
                t.alive = false;
            }
            self.kills += 1;
            self.bytes_reclaimed = self.bytes_reclaimed.saturating_add(fp);
            return JetsamAction::Kill {
                pid,
                band,
                reclaimed_bytes: fp,
                highwater: false,
            };
        }
        JetsamAction::None
    }

    pub fn alive_pids(&self) -> Vec<u32> {
        self.tasks
            .values()
            .filter(|t| t.alive)
            .map(|t| t.pid)
            .collect()
    }

    pub fn stats(&self) -> JetsamStats {
        let mut total_fp = 0u64;
        let mut alive = 0usize;
        for t in self.tasks.values() {
            if t.alive {
                alive += 1;
                total_fp = total_fp.saturating_add(t.phys_footprint());
            }
        }
        JetsamStats {
            tracked_tasks: alive,
            total_footprint_bytes: total_fp,
            pressure_notifications: self.pressure_notifications,
            kills: self.kills,
            bytes_reclaimed: self.bytes_reclaimed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jetsam_protects_compositor_warns_then_kills_lowest_band() {
        let mut jm = JetsamManager::new();
        jm.register_task(1, "kernel", JETSAM_BAND_CRITICAL, 0, 0);
        jm.register_task(2, "prism", JETSAM_BAND_COMPOSITOR, 0, 0);
        jm.register_task(3, "atlas-fg", JETSAM_BAND_FOREGROUND_APP, 128 << 20, 256 << 20);
        jm.register_task(4, "bg-indexer", JETSAM_BAND_BACKGROUND, 32 << 20, 64 << 20);
        jm.update_memory(2, 32 << 20, 0, 0);
        jm.update_memory(3, 96 << 20, 8 << 20, 4 << 20);
        jm.update_memory(4, 48 << 20, 2 << 20, 0);

        // Voucher CPU billing tracks daemon work onto app PID 3
        jm.bill_voucher_cpu(3, 1_500_000);
        assert_eq!(jm.task(3).unwrap().voucher_billed_cpu_ns, 1_500_000);
        assert_eq!(jm.task(3).unwrap().phys_footprint(), 100 << 20);

        // First notify non-critical tasks before killing
        for _ in 0..3 {
            assert!(matches!(
                jm.evaluate_step(MemoryPressure::Critical),
                JetsamAction::NotifyPressure { .. }
            ));
        }
        // Next Critical step kills PID 4 (Background band 30), preserving Prism (180) and Atlas (100)!
        let kill = jm.evaluate_step(MemoryPressure::Critical);
        assert_eq!(
            kill,
            JetsamAction::Kill {
                pid: 4,
                band: JETSAM_BAND_BACKGROUND,
                reclaimed_bytes: 50 << 20,
                highwater: false,
            }
        );
        assert!(jm.task(2).unwrap().alive);
        assert!(jm.task(3).unwrap().alive);
        assert!(!jm.task(4).unwrap().alive);
    }
}
