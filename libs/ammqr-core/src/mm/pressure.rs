// SPDX-License-Identifier: GPL-3.0-only

//! Hybrid Apple Memory Pressure + Linux PSI (`some` / `full`) Coordinator and
//! Windows-inspired Per-Process Working Set & Budget enforcement.

use ammqr_abi::{MemoryBuckets, MemoryPressure};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PsiMetrics {
    /// Permille (0..=1000) of time at least one task stalled waiting on memory.
    pub mem_some_permille: u16,
    /// Permille (0..=1000) of time all non-idle tasks stalled waiting on memory.
    pub mem_full_permille: u16,
    pub cpu_some_permille: u16,
    pub io_some_permille: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyDecision {
    pub pressure: MemoryPressure,
    pub trim_reclaimable_cache: bool,
    pub notify_user_apps: bool,
    pub run_compression: bool,
    pub freeze_low_priority_bg: bool,
    pub enforce_hard_budgets: bool,
}

/// Evaluates system memory pressure from BOTH free/reclaimable headroom AND
/// Linux PSI stall rates (never relying solely on naive free-RAM percentage).
pub fn evaluate_pressure(buckets: &MemoryBuckets, psi: &PsiMetrics) -> PolicyDecision {
    let available = buckets.free_bytes.saturating_add(buckets.reclaimable_bytes);
    let avail_pct = available
        .saturating_mul(100)
        .checked_div(buckets.total_bytes)
        .unwrap_or(100) as u32;

    let pressure = if avail_pct <= 5 || psi.mem_full_permille >= 400 {
        MemoryPressure::Emergency
    } else if avail_pct <= 12 || psi.mem_some_permille >= 250 {
        MemoryPressure::Critical
    } else if avail_pct <= 25 || psi.mem_some_permille >= 80 {
        MemoryPressure::Warning
    } else {
        MemoryPressure::Normal
    };

    match pressure {
        MemoryPressure::Normal => PolicyDecision {
            pressure,
            trim_reclaimable_cache: false,
            notify_user_apps: false,
            run_compression: false,
            freeze_low_priority_bg: false,
            enforce_hard_budgets: false,
        },
        MemoryPressure::Warning => PolicyDecision {
            pressure,
            trim_reclaimable_cache: true,
            notify_user_apps: true,
            run_compression: false,
            freeze_low_priority_bg: false,
            enforce_hard_budgets: false,
        },
        MemoryPressure::Critical => PolicyDecision {
            pressure,
            trim_reclaimable_cache: true,
            notify_user_apps: true,
            run_compression: true,
            freeze_low_priority_bg: true,
            enforce_hard_budgets: false,
        },
        MemoryPressure::Emergency => PolicyDecision {
            pressure,
            trim_reclaimable_cache: true,
            notify_user_apps: true,
            run_compression: true,
            freeze_low_priority_bg: true,
            enforce_hard_budgets: true,
        },
    }
}

/// Windows-inspired per-process Working Set & LeanCore budget profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessMemoryProfile {
    pub pid: u32,
    pub virtual_bytes: u64,
    pub resident_bytes: u64,
    pub compressed_bytes: u64,
    pub shared_bytes: u64,
    pub private_bytes: u64,
    pub soft_limit_bytes: u64,
    pub hard_limit_bytes: u64,
    pub pinned_quota_bytes: u64,
    pub compression_eligible: bool,
}

impl ProcessMemoryProfile {
    pub fn exceeds_soft_limit(&self) -> bool {
        self.soft_limit_bytes > 0 && self.resident_bytes > self.soft_limit_bytes
    }

    pub fn exceeds_hard_limit(&self) -> bool {
        self.hard_limit_bytes > 0 && self.resident_bytes > self.hard_limit_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_transitions_combine_headroom_and_psi() {
        let total = 512 * 1024 * 1024;
        let normal = MemoryBuckets {
            total_bytes: total,
            free_bytes: 300 * 1024 * 1024,
            essential_bytes: 40 * 1024 * 1024,
            reclaimable_bytes: 100 * 1024 * 1024,
            ..Default::default()
        };
        assert_eq!(evaluate_pressure(&normal, &PsiMetrics::default()).pressure, MemoryPressure::Normal);

        // Even with plenty of RAM, high PSI stall escalates to Critical!
        let high_psi = PsiMetrics {
            mem_some_permille: 300,
            ..Default::default()
        };
        let dec = evaluate_pressure(&normal, &high_psi);
        assert_eq!(dec.pressure, MemoryPressure::Critical);
        assert!(dec.run_compression && dec.freeze_low_priority_bg);

        let emergency = MemoryBuckets {
            total_bytes: total,
            free_bytes: 8 * 1024 * 1024,
            reclaimable_bytes: 8 * 1024 * 1024,
            essential_bytes: 496 * 1024 * 1024,
            ..Default::default()
        };
        let dec2 = evaluate_pressure(&emergency, &PsiMetrics::default());
        assert_eq!(dec2.pressure, MemoryPressure::Emergency);
        assert!(dec2.enforce_hard_budgets);
    }
}
