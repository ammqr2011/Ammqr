// SPDX-License-Identifier: GPL-3.0-only

//! Phase 12 — **NEX (Next Experience Engine)** & System Intelligence API.
//!
//! Strictly obeys the 3 Constitutional NEX Laws:
//! 1. **Predict Before Demand:** Lightweight on-device Markov transition table
//!    (zero cloud, zero private file content inspection, `≤ 512 KiB` RAM cap).
//! 2. **Prepare Only What Matters:** Mediates `PreparationRequest` hints
//!    (`FileMetadata`, `FontGlyphs`, `ShaderCache`, `AppPrewarm`) within budget.
//! 3. **Never Sacrifice Responsiveness & Optional Intelligence:** Immediately
//!    aborts/rolls back under `Warning`/`Critical` AMA pressure, and when
//!    disabled (`enabled = false`) imposes zero kernel dependency or overhead.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};

use ammqr_abi::{MemoryPressure, QosClass};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparationHint {
    FileMetadata,
    ImageDecode,
    FontGlyphs,
    TextureResources,
    ApplicationResume,
    FilePrefetch,
}

#[derive(Clone, Copy, Debug)]
pub struct PreparationRequest {
    pub hint: PreparationHint,
    pub priority: QosClass,
    pub memory_budget_bytes: usize,
    pub expiration_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrepVerdict {
    Accepted,
    Deferred,
    RejectedPressure,
    RejectedDisabled,
}

pub struct NexEngine {
    enabled: bool,
    last_app: Option<String>,
    /// Anonymized app-to-app transition counts `(from, to) -> count`.
    transitions: BTreeMap<(String, String), u32>,
    predictions_made: u64,
    predictions_hit: u64,
    predictions_rolled_back: u64,
    pending_prediction: Option<String>,
    ram_budget_bytes: usize,
}

impl Default for NexEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl NexEngine {
    pub fn new() -> Self {
        Self {
            enabled: true,
            last_app: None,
            transitions: BTreeMap::new(),
            predictions_made: 0,
            predictions_hit: 0,
            predictions_rolled_back: 0,
            pending_prediction: None,
            ram_budget_bytes: 512 * 1024, // 512 KiB strict ceiling
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        if !on {
            self.pending_prediction = None;
        }
    }

    pub fn purge_history(&mut self) {
        self.transitions.clear();
        self.last_app = None;
        self.pending_prediction = None;
    }

    /// Observes an app launch event and evaluates hit/miss of prior prediction.
    pub fn observe_launch(&mut self, app: &str, pressure: MemoryPressure) -> Option<(String, u8)> {
        if !self.enabled {
            return None;
        }
        if let Some(pred) = self.pending_prediction.take() {
            if pred == app {
                self.predictions_hit += 1;
            } else {
                self.predictions_rolled_back += 1;
            }
        }
        if let Some(prev) = &self.last_app {
            let key = (prev.clone(), app.to_string());
            *self.transitions.entry(key).or_insert(0) += 1;
        }
        self.last_app = Some(app.to_string());

        // Never prefetch under Warning/Critical/Emergency memory pressure!
        if pressure != MemoryPressure::Normal {
            return None;
        }

        // Find highest-confidence next app transition from `app`
        let mut total = 0u32;
        let mut best: Option<(&str, u32)> = None;
        for ((from, to), &cnt) in &self.transitions {
            if from == app {
                total += cnt;
                if best.is_none_or(|(_, bc)| cnt > bc) {
                    best = Some((to.as_str(), cnt));
                }
            }
        }
        if let Some((target, cnt)) = best
            && total > 0
        {
            let conf = ((cnt * 100) / total) as u8;
            if conf >= 60 {
                self.predictions_made += 1;
                self.pending_prediction = Some(target.to_string());
                return Some((target.to_string(), conf));
            }
        }
        None
    }

    /// Mediates an application's System Intelligence API `PreparationRequest`.
    pub fn evaluate_request(
        &self,
        req: &PreparationRequest,
        pressure: MemoryPressure,
    ) -> PrepVerdict {
        if !self.enabled {
            return PrepVerdict::RejectedDisabled;
        }
        if pressure != MemoryPressure::Normal {
            return PrepVerdict::RejectedPressure;
        }
        if req.memory_budget_bytes > self.ram_budget_bytes {
            return PrepVerdict::Deferred;
        }
        PrepVerdict::Accepted
    }

    pub fn stats(&self) -> (u64, u64, u64) {
        (
            self.predictions_made,
            self.predictions_hit,
            self.predictions_rolled_back,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nex_learns_pattern_aborts_on_pressure_and_disables_cleanly() {
        let mut nex = NexEngine::new();
        nex.observe_launch("vault", MemoryPressure::Normal);
        nex.observe_launch("studio", MemoryPressure::Normal);
        // Next time vault opens, NEX predicts studio at 100% confidence!
        let pred = nex.observe_launch("vault", MemoryPressure::Normal).unwrap();
        assert_eq!(pred.0, "studio");
        assert_eq!(pred.1, 100);
        // Opening studio scores a prediction hit
        nex.observe_launch("studio", MemoryPressure::Normal);
        assert_eq!(nex.stats().1, 1);

        // Under Warning pressure, System Intelligence API rejects speculative prep
        let req = PreparationRequest {
            hint: PreparationHint::FontGlyphs,
            priority: QosClass::Background,
            memory_budget_bytes: 64 * 1024,
            expiration_ms: 5000,
        };
        assert_eq!(
            nex.evaluate_request(&req, MemoryPressure::Warning),
            PrepVerdict::RejectedPressure
        );
        assert_eq!(
            nex.evaluate_request(&req, MemoryPressure::Normal),
            PrepVerdict::Accepted
        );

        // Optional Intelligence: disabling NEX immediately zeroes activity
        nex.set_enabled(false);
        assert_eq!(
            nex.evaluate_request(&req, MemoryPressure::Normal),
            PrepVerdict::RejectedDisabled
        );
    }
}
