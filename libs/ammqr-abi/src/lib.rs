// SPDX-License-Identifier: GPL-3.0-only

//! Versioned C/Rust System ABI (`ABI_VERSION = 1`) — single source of truth
//! shared between the Ammqr OS v2 kernel and Ring-3 userland.
//!
//! Every struct exported across the syscall boundary uses `#[repr(C)]` with
//! explicit padding and fixed-width types so both `x86_64` and `ARM64` share
//! identical binary layouts.

#![no_std]
#![forbid(unsafe_code)]

/// Frozen major ABI version. Breaking layout changes bump this constant and
/// preserve backward compatibility via versioned dispatch.
pub const ABI_VERSION: u32 = 1;

/// Standard Ammqr error codes (returned as negative `isize` across syscalls).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Errno {
    Ok = 0,
    Perm = -1,
    NoEnt = -2,
    Srch = -3,
    Intr = -4,
    Io = -5,
    BadHandle = -9,
    Again = -11,
    NoMem = -12,
    Access = -13,
    Fault = -14,
    Busy = -16,
    Exist = -17,
    NoDev = -19,
    NotDir = -20,
    IsDir = -21,
    Inval = -22,
    NoSpace = -28,
    ReadOnly = -30,
    Pipe = -32,
    Range = -34,
    NoSys = -38,
    NotEmpty = -39,
    Loop = -40,
    OpNotSupp = -95,
    AddrInUse = -98,
    NotConn = -107,
    TimedOut = -110,
    ConnRefused = -111,
    PeerClosed = -125,
    NotSupported = -134,
    QuotaExceeded = -135,
    IntegrityFailed = -136,
}

impl Errno {
    #[inline]
    pub const fn as_isize(self) -> isize {
        self as i32 as isize
    }
}

/// Active A/B boot slot identifier for Atomic System Updates.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootSlot {
    SlotA = 0,
    SlotB = 1,
    Recovery = 2,
}

/// Architecture identifier exposed in `SysInfo` and ABI manifests.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchId {
    X86_64 = 1,
    AArch64 = 2,
}

/// Structured kernel/service log severity.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Trace = 0,
    Debug = 1,
    Info = 2,
    Warn = 3,
    Error = 4,
    Fatal = 5,
}

impl LogLevel {
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Trace => "TRACE",
            Self::Debug => "DEBUG",
            Self::Info => "INFO ",
            Self::Warn => "WARN ",
            Self::Error => "ERROR",
            Self::Fatal => "FATAL",
        }
    }
}

/// LeanCore 3-bucket physical memory accounting snapshot (in bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryBuckets {
    pub total_bytes: u64,
    pub free_bytes: u64,
    /// Irreducible baseline: kernel, core drivers, init, active private pages.
    pub essential_bytes: u64,
    /// Opportunistic caches (page cache, purgeable) reclaimable under pressure.
    pub reclaimable_bytes: u64,
    /// Transient buffers (compression pool, in-flight I/O).
    pub temporary_bytes: u64,
    /// Compressed anonymous pages stored in AMA pool.
    pub compressed_bytes: u64,
}

/// Hybrid Apple Pressure + Linux PSI system memory pressure state.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryPressure {
    Normal = 0,
    Warning = 1,
    Critical = 2,
    Emergency = 3,
}

/// Unified Resource QoS classes shared by Scheduler, AMA, GPU, and Block I/O.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum QosClass {
    Idle = 0,
    Background = 1,
    Normal = 2,
    Interactive = 3,
    GameMode = 4,
    Realtime = 5,
}

/// 32-bit Capability Rights bitmask attached to every user handle.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights(pub u32);

impl Rights {
    pub const NONE: Self = Self(0);
    pub const READ: Self = Self(1 << 0);
    pub const WRITE: Self = Self(1 << 1);
    pub const EXEC: Self = Self(1 << 2);
    pub const MAP: Self = Self(1 << 3);
    pub const DUPLICATE: Self = Self(1 << 4);
    pub const TRANSFER: Self = Self(1 << 5);
    pub const SIGNAL: Self = Self(1 << 6);
    pub const WAIT: Self = Self(1 << 7);
    pub const MANAGE: Self = Self(1 << 8);
    pub const INSPECT: Self = Self(1 << 9);
    pub const ALL: Self = Self(0x3FF);

    #[inline]
    pub const fn contains(self, needed: Self) -> bool {
        (self.0 & needed.0) == needed.0
    }

    /// Attenuates (strictly narrows) rights; never grants new bits.
    #[inline]
    pub const fn attenuate(self, mask: Self) -> Self {
        Self(self.0 & mask.0)
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Generation-tagged user handle identifier (`index: u24 | gen: u8`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HandleId(pub u32);

impl HandleId {
    pub const INVALID: Self = Self(0);

    #[inline]
    pub const fn new(index: u32, generation: u8) -> Self {
        Self(((generation as u32) << 24) | (index & 0x00FF_FFFF))
    }

    #[inline]
    pub const fn index(self) -> usize {
        (self.0 & 0x00FF_FFFF) as usize
    }

    #[inline]
    pub const fn generation(self) -> u8 {
        (self.0 >> 24) as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rights_attenuation_never_escalates() {
        let base = Rights::READ.union(Rights::TRANSFER);
        let child = base.attenuate(Rights::READ.union(Rights::WRITE));
        assert!(child.contains(Rights::READ));
        assert!(!child.contains(Rights::WRITE));
        assert!(!child.contains(Rights::TRANSFER));
    }

    #[test]
    fn handle_id_roundtrip() {
        let h = HandleId::new(42, 7);
        assert_eq!(h.index(), 42);
        assert_eq!(h.generation(), 7);
    }
}
