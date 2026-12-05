// SPDX-License-Identifier: GPL-3.0-only

//! Zero-allocation nanosecond latency histogram (`p50` / `p95` / `max`) for
//! Ammqr's *"Everything Must Be Measurable"* diagnostic tracing layer.

/// Log2 nanosecond latency buckets (`<1us` .. `>=64ms`).
pub struct LatencyHistogram {
    buckets: [u64; 16],
    total: u64,
    max_ns: u64,
    sum_ns: u64,
}

impl Default for LatencyHistogram {
    fn default() -> Self {
        Self::new()
    }
}

impl LatencyHistogram {
    pub const fn new() -> Self {
        Self {
            buckets: [0; 16],
            total: 0,
            max_ns: 0,
            sum_ns: 0,
        }
    }

    pub fn record(&mut self, ns: u64) {
        let idx = if ns < 1000 {
            0
        } else {
            let us = ns / 1000;
            (64 - us.leading_zeros()).min(15) as usize
        };
        self.buckets[idx] += 1;
        self.total += 1;
        self.sum_ns = self.sum_ns.saturating_add(ns);
        if ns > self.max_ns {
            self.max_ns = ns;
        }
    }

    pub fn count(&self) -> u64 {
        self.total
    }

    pub fn max_ns(&self) -> u64 {
        self.max_ns
    }

    pub fn avg_ns(&self) -> u64 {
        self.sum_ns.checked_div(self.total).unwrap_or(0)
    }

    /// Returns upper bound in nanoseconds of the requested percentile (`0..=100`).
    pub fn percentile_ns(&self, pct: u64) -> u64 {
        if self.total == 0 {
            return 0;
        }
        let target = (self.total.saturating_mul(pct.min(100))).div_ceil(100).max(1);
        let mut acc = 0u64;
        for (i, &c) in self.buckets.iter().enumerate() {
            acc += c;
            if acc >= target {
                return if i == 0 { 1000 } else { (1u64 << i) * 1000 };
            }
        }
        self.max_ns
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn histogram_p50_p95() {
        let mut h = LatencyHistogram::new();
        for _ in 0..95 {
            h.record(800);
        }
        for _ in 0..5 {
            h.record(50_000);
        }
        assert_eq!(h.count(), 100);
        assert_eq!(h.percentile_ns(50), 1000);
        assert_eq!(h.max_ns(), 50_000);
    }
}
