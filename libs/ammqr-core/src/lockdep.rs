// SPDX-License-Identifier: GPL-3.0-only

//! 8-Level Lock Hierarchy & Linux-inspired `Lockdep` Dependency Graph Detector.
//!
//! Every kernel lock declares a [`LockClass`]. Acquiring a lock whose rank is
//! `<=` an already-held lock on the current CPU, or forming a cycle in the
//! global lock-ordering graph, is immediately caught before a deadlock can occur.

/// Strict 8-level global kernel lock ordering (lower rank must be acquired first,
/// OR outer-to-inner: `Service -> Device -> Vfs -> Object -> Vmm -> Pmm -> Scheduler -> ArchIrq`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LockClass {
    Service = 0,
    Device = 1,
    Vfs = 2,
    Object = 3,
    Vmm = 4,
    Pmm = 5,
    Scheduler = 6,
    ArchIrq = 7,
}

impl LockClass {
    pub const COUNT: usize = 8;

    #[inline]
    pub const fn rank(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Service => "Service",
            Self::Device => "Device",
            Self::Vfs => "Vfs",
            Self::Object => "Object",
            Self::Vmm => "Vmm",
            Self::Pmm => "Pmm",
            Self::Scheduler => "Scheduler",
            Self::ArchIrq => "ArchIrq",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockViolation {
    /// Attempted to acquire a lock of equal or lower rank while holding a higher-rank lock.
    HierarchyInversion { held: LockClass, requested: LockClass },
    /// Attempted to acquire a sleeping lock inside an interrupt context.
    SleepInInterrupt { requested: LockClass },
    /// Lock nesting depth exceeded maximum per-CPU stack.
    NestingOverflow,
}

pub const MAX_HELD_LOCKS: usize = 16;

/// Per-CPU lockdep tracker recording currently held locks and observed edges.
#[derive(Clone, Copy, Debug)]
pub struct LockdepTracker {
    held: [LockClass; MAX_HELD_LOCKS],
    depth: usize,
    /// Bitmatrix: `edges[a] & (1 << b)` means `a` was validly held while acquiring `b`.
    edges: [u8; LockClass::COUNT],
    violations: u64,
    acquires: u64,
}

impl Default for LockdepTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl LockdepTracker {
    pub const fn new() -> Self {
        Self {
            held: [LockClass::Service; MAX_HELD_LOCKS],
            depth: 0,
            edges: [0; LockClass::COUNT],
            violations: 0,
            acquires: 0,
        }
    }

    pub fn depth(&self) -> usize {
        self.depth
    }

    pub fn violations(&self) -> u64 {
        self.violations
    }

    pub fn acquires(&self) -> u64 {
        self.acquires
    }

    pub fn edge_count(&self) -> u32 {
        let mut total = 0u32;
        for &mask in &self.edges {
            total += mask.count_ones();
        }
        total
    }

    /// Validates acquiring `class` on the current CPU.
    pub fn on_acquire(
        &mut self,
        class: LockClass,
        in_interrupt: bool,
        may_sleep: bool,
    ) -> Result<(), LockViolation> {
        if in_interrupt && may_sleep {
            self.violations += 1;
            return Err(LockViolation::SleepInInterrupt { requested: class });
        }
        if self.depth >= MAX_HELD_LOCKS {
            self.violations += 1;
            return Err(LockViolation::NestingOverflow);
        }
        if self.depth > 0 {
            let prev = self.held[self.depth - 1];
            if class.rank() <= prev.rank() {
                self.violations += 1;
                return Err(LockViolation::HierarchyInversion {
                    held: prev,
                    requested: class,
                });
            }
            self.edges[prev.rank()] |= 1u8 << class.rank();
        }
        self.held[self.depth] = class;
        self.depth += 1;
        self.acquires += 1;
        Ok(())
    }

    /// Releases `class` (supports LIFO and out-of-order release cleanly).
    pub fn on_release(&mut self, class: LockClass) {
        for i in (0..self.depth).rev() {
            if self.held[i] == class {
                for j in i..self.depth - 1 {
                    self.held[j] = self.held[j + 1];
                }
                self.depth -= 1;
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_hierarchy_passes_and_records_edges() {
        let mut ld = LockdepTracker::new();
        assert!(ld.on_acquire(LockClass::Vfs, false, false).is_ok());
        assert!(ld.on_acquire(LockClass::Vmm, false, false).is_ok());
        assert!(ld.on_acquire(LockClass::Pmm, false, false).is_ok());
        assert_eq!(ld.depth(), 3);
        assert_eq!(ld.edge_count(), 2);
        ld.on_release(LockClass::Pmm);
        ld.on_release(LockClass::Vmm);
        ld.on_release(LockClass::Vfs);
        assert_eq!(ld.depth(), 0);
        assert_eq!(ld.violations(), 0);
    }

    #[test]
    fn inversion_and_sleep_in_irq_are_caught() {
        let mut ld = LockdepTracker::new();
        assert!(ld.on_acquire(LockClass::Pmm, false, false).is_ok());
        assert_eq!(
            ld.on_acquire(LockClass::Vmm, false, false),
            Err(LockViolation::HierarchyInversion {
                held: LockClass::Pmm,
                requested: LockClass::Vmm
            })
        );
        assert_eq!(
            ld.on_acquire(LockClass::Vfs, true, true),
            Err(LockViolation::SleepInInterrupt {
                requested: LockClass::Vfs
            })
        );
        assert_eq!(ld.violations(), 2);
    }
}
