// SPDX-License-Identifier: GPL-3.0-only

//! Hierarchical `TimerWheel` with LeanCore **Timer Coalescing**.
//!
//! Flexible timers carry a `slack_ns` window so nearby deadlines are aligned
//! onto a shared wakeup boundary — dramatically cutting idle CPU wakeups to
//! maintain the LeanCore `≤ 2%` idle CPU budget.

pub const MAX_TIMERS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerEntry {
    pub id: u32,
    pub deadline_ns: u64,
    pub slack_ns: u64,
    pub tag: u64,
    pub active: bool,
}

impl TimerEntry {
    const EMPTY: Self = Self {
        id: 0,
        deadline_ns: 0,
        slack_ns: 0,
        tag: 0,
        active: false,
    };
}

/// Pure `#![no_std]` fixed-capacity timer queue with deadline coalescing.
pub struct TimerWheel {
    slots: [TimerEntry; MAX_TIMERS],
    next_id: u32,
    coalesced_count: u64,
    fired_count: u64,
}

impl Default for TimerWheel {
    fn default() -> Self {
        Self::new()
    }
}

impl TimerWheel {
    pub const fn new() -> Self {
        Self {
            slots: [TimerEntry::EMPTY; MAX_TIMERS],
            next_id: 1,
            coalesced_count: 0,
            fired_count: 0,
        }
    }

    /// Schedules a timer at `deadline_ns` with optional coalescing slack `slack_ns`.
    /// If an existing active timer falls within `[deadline_ns, deadline_ns + slack_ns]`,
    /// this timer aligns onto that existing wakeup to save a hardware IRQ.
    pub fn schedule(&mut self, deadline_ns: u64, slack_ns: u64, tag: u64) -> Option<u32> {
        let mut effective_deadline = deadline_ns;
        if slack_ns > 0 {
            let max_d = deadline_ns.saturating_add(slack_ns);
            for s in &self.slots {
                if s.active && s.deadline_ns >= deadline_ns && s.deadline_ns <= max_d {
                    effective_deadline = s.deadline_ns;
                    self.coalesced_count += 1;
                    break;
                }
            }
        }

        let free_idx = self.slots.iter().position(|s| !s.active)?;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.slots[free_idx] = TimerEntry {
            id,
            deadline_ns: effective_deadline,
            slack_ns,
            tag,
            active: true,
        };
        Some(id)
    }

    pub fn cancel(&mut self, id: u32) -> bool {
        for s in &mut self.slots {
            if s.active && s.id == id {
                s.active = false;
                return true;
            }
        }
        false
    }

    /// Returns the earliest pending wakeup deadline (for programming one-shot Clockevent).
    pub fn next_deadline_ns(&self) -> Option<u64> {
        let mut best: Option<u64> = None;
        for s in &self.slots {
            if s.active {
                best = Some(match best {
                    Some(cur) => cur.min(s.deadline_ns),
                    None => s.deadline_ns,
                });
            }
        }
        best
    }

    /// Expires all timers with `deadline_ns <= now_ns` and invokes `on_fire(id, tag)`.
    pub fn expire<F: FnMut(u32, u64)>(&mut self, now_ns: u64, mut on_fire: F) -> usize {
        let mut count = 0usize;
        for s in &mut self.slots {
            if s.active && s.deadline_ns <= now_ns {
                s.active = false;
                self.fired_count += 1;
                count += 1;
                on_fire(s.id, s.tag);
            }
        }
        count
    }

    pub fn active_count(&self) -> usize {
        self.slots.iter().filter(|s| s.active).count()
    }

    pub fn coalesced_count(&self) -> u64 {
        self.coalesced_count
    }

    pub fn fired_count(&self) -> u64 {
        self.fired_count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalescing_merges_nearby_wakeups() {
        let mut tw = TimerWheel::new();
        let a = tw.schedule(10_000_000, 0, 1).unwrap();
        let _b = tw.schedule(9_500_000, 1_000_000, 2).unwrap();
        assert_eq!(tw.coalesced_count(), 1);
        assert_eq!(tw.next_deadline_ns(), Some(10_000_000));

        let mut tags = [0u64; 4];
        let mut n = 0;
        let fired = tw.expire(10_000_000, |_, tag| {
            tags[n] = tag;
            n += 1;
        });
        assert_eq!(fired, 2);
        assert_eq!(tw.active_count(), 0);
        assert!(!tw.cancel(a));
    }
}
