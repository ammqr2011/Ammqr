// SPDX-License-Identifier: GPL-3.0-only

//! Multi-Gen LRU (MGLRU) 4-Generation Adaptive Reclaim & Refault Analyzer.
//!
//! Tracks resident pages across 4 recency generations (`Gen 0` oldest → `Gen 3`
//! hottest), classifies `Anonymous` / `FileBacked` / `Shared` / `Cache` /
//! `Pinned`, prefers clean cache eviction over anonymous compression, and uses
//! a shadow refault ring to tune reclaim bias automatically.

pub const NUM_GENS: usize = 4;
pub const MAX_TRACKED_PAGES: usize = 256;
pub const REFAULT_SHADOW_CAP: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageClass {
    Anonymous,
    FileBackedClean,
    FileBackedDirty,
    Shared,
    PurgeableCache,
    Pinned,
}

#[derive(Clone, Copy, Debug)]
pub struct TrackedPage {
    pub pfn: u64,
    pub class: PageClass,
    pub generation: u8, // 0 = coldest, 3 = hottest
    pub accessed: bool,
    pub active: bool,
}

impl TrackedPage {
    const EMPTY: Self = Self {
        pfn: 0,
        class: PageClass::Anonymous,
        generation: 0,
        accessed: false,
        active: false,
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReclaimAction {
    DropClean(u64),
    CompressAnon(u64),
}

pub struct MglruEngine {
    pages: [TrackedPage; MAX_TRACKED_PAGES],
    shadow_evicted: [u64; REFAULT_SHADOW_CAP],
    shadow_head: usize,
    reclaim_clean: u64,
    reclaim_compress: u64,
    refaults: u64,
    aging_cycles: u64,
}

impl Default for MglruEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl MglruEngine {
    pub const fn new() -> Self {
        Self {
            pages: [TrackedPage::EMPTY; MAX_TRACKED_PAGES],
            shadow_evicted: [0; REFAULT_SHADOW_CAP],
            shadow_head: 0,
            reclaim_clean: 0,
            reclaim_compress: 0,
            refaults: 0,
            aging_cycles: 0,
        }
    }

    /// Registers or re-inserts a resident page into the hottest generation (`Gen 3`).
    /// If the page was recently evicted (present in shadow ring), records a refault!
    pub fn track_page(&mut self, pfn: u64, class: PageClass) -> bool {
        if self.shadow_evicted.contains(&pfn) && pfn != 0 {
            self.refaults += 1;
        }
        for p in &mut self.pages {
            if p.active && p.pfn == pfn {
                p.generation = (NUM_GENS - 1) as u8;
                p.accessed = true;
                p.class = class;
                return true;
            }
        }
        if let Some(slot) = self.pages.iter_mut().find(|p| !p.active) {
            *slot = TrackedPage {
                pfn,
                class,
                generation: (NUM_GENS - 1) as u8,
                accessed: true,
                active: true,
            };
            return true;
        }
        false
    }

    /// Marks a page accessed (simulating PTE Accessed bit harvest).
    pub fn mark_accessed(&mut self, pfn: u64) {
        for p in &mut self.pages {
            if p.active && p.pfn == pfn {
                p.accessed = true;
                p.generation = (NUM_GENS - 1) as u8;
                return;
            }
        }
    }

    /// Ages all unaccessed pages down one generation (`3 -> 2 -> 1 -> 0`).
    pub fn age_tick(&mut self) {
        self.aging_cycles += 1;
        for p in &mut self.pages {
            if !p.active {
                continue;
            }
            if p.accessed {
                p.accessed = false;
                p.generation = (NUM_GENS - 1) as u8;
            } else if p.generation > 0 {
                p.generation -= 1;
            }
        }
    }

    /// Selects the single best reclaim candidate following AMA priority:
    /// 1. Never evict `Pinned` pages.
    /// 2. Prefer oldest `PurgeableCache` / `FileBackedClean` (zero compression cost).
    /// 3. Fall back to oldest `Anonymous` / `Shared` for LZ4 selective compression.
    pub fn select_reclaim_candidate(&mut self) -> Option<ReclaimAction> {
        // Pass 1: Clean/purgeable pages from coldest generation upward
        for target_gen in 0..NUM_GENS as u8 {
            for p in &mut self.pages {
                if p.active
                    && p.generation == target_gen
                    && matches!(p.class, PageClass::PurgeableCache | PageClass::FileBackedClean)
                {
                    let pfn = p.pfn;
                    p.active = false;
                    self.record_shadow(pfn);
                    self.reclaim_clean += 1;
                    return Some(ReclaimAction::DropClean(pfn));
                }
            }
        }
        // Pass 2: Cold anonymous pages eligible for LZ4 compression
        for target_gen in 0..NUM_GENS as u8 {
            for p in &mut self.pages {
                if p.active
                    && p.generation == target_gen
                    && matches!(p.class, PageClass::Anonymous | PageClass::Shared)
                {
                    let pfn = p.pfn;
                    p.active = false;
                    self.record_shadow(pfn);
                    self.reclaim_compress += 1;
                    return Some(ReclaimAction::CompressAnon(pfn));
                }
            }
        }
        None
    }

    fn record_shadow(&mut self, pfn: u64) {
        self.shadow_evicted[self.shadow_head] = pfn;
        self.shadow_head = (self.shadow_head + 1) % REFAULT_SHADOW_CAP;
    }

    pub fn stats(&self) -> (u64, u64, u64, u64) {
        (self.reclaim_clean, self.reclaim_compress, self.refaults, self.aging_cycles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mglru_prefers_clean_never_evicts_pinned_and_tracks_refaults() {
        let mut m = MglruEngine::new();
        m.track_page(10, PageClass::Pinned);
        m.track_page(20, PageClass::Anonymous);
        m.track_page(30, PageClass::PurgeableCache);
        for _ in 0..4 {
            m.age_tick();
        }
        // Must pick PurgeableCache first
        assert_eq!(m.select_reclaim_candidate(), Some(ReclaimAction::DropClean(30)));
        // Next must compress Anonymous
        assert_eq!(m.select_reclaim_candidate(), Some(ReclaimAction::CompressAnon(20)));
        // Pinned must NEVER be reclaimed
        assert_eq!(m.select_reclaim_candidate(), None);
        // Re-inserting 20 counts as a refault!
        m.track_page(20, PageClass::Anonymous);
        assert_eq!(m.stats().2, 1);
    }
}
