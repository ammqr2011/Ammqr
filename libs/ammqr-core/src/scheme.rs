// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **Ammqr Scheme & Capability URL Router (`#![no_std]`, `0 unsafe`)**
//!
//! Inspired by Redox OS's *"Everything is a URL / Scheme"* architecture:
//! routes `file:`, `disk:`, `net:`, `proc:`, `display:`, `audio:`, `event:`, `sys:`
//! through capability-enforced security boundaries with full audit telemetry.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

pub const CAP_FILE: u32 = 1 << 0;
pub const CAP_DISK: u32 = 1 << 1;
pub const CAP_NET: u32 = 1 << 2;
pub const CAP_PROC: u32 = 1 << 3;
pub const CAP_DISPLAY: u32 = 1 << 4;
pub const CAP_AUDIO: u32 = 1 << 5;
pub const CAP_EVENT: u32 = 1 << 6;
pub const CAP_SYS: u32 = 1 << 7;
pub const CAP_ALL: u32 = 0xFF;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SchemeKind {
    File,
    Disk,
    Net,
    Proc,
    Display,
    Audio,
    Event,
    Sys,
}

impl SchemeKind {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "file" => Some(Self::File),
            "disk" => Some(Self::Disk),
            "net" => Some(Self::Net),
            "proc" => Some(Self::Proc),
            "display" => Some(Self::Display),
            "audio" => Some(Self::Audio),
            "event" => Some(Self::Event),
            "sys" => Some(Self::Sys),
            _ => None,
        }
    }

    pub fn required_cap(self) -> u32 {
        match self {
            Self::File => CAP_FILE,
            Self::Disk => CAP_DISK,
            Self::Net => CAP_NET,
            Self::Proc => CAP_PROC,
            Self::Display => CAP_DISPLAY,
            Self::Audio => CAP_AUDIO,
            Self::Event => CAP_EVENT,
            Self::Sys => CAP_SYS,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Disk => "disk",
            Self::Net => "net",
            Self::Proc => "proc",
            Self::Display => "display",
            Self::Audio => "audio",
            Self::Event => "event",
            Self::Sys => "sys",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemeUrl {
    pub scheme: SchemeKind,
    pub path: String,
}

impl SchemeUrl {
    /// Parses a Redox-style URL (`file:/home/user/a.txt`, `proc:health`, `disk:nvme0`).
    pub fn parse(raw: &str) -> Result<Self, Errno> {
        let trimmed = raw.trim();
        let (sc_str, rest) = trimmed.split_once(':').ok_or(Errno::Inval)?;
        let scheme = SchemeKind::from_name(&sc_str.to_ascii_lowercase()).ok_or(Errno::NoEnt)?;
        let clean = rest.trim_start_matches("//");
        Ok(Self {
            scheme,
            path: clean.to_string(),
        })
    }
}

/// Capability-checked unified scheme namespace & live resource store.
#[derive(Default)]
pub struct SchemeRouter {
    resources: BTreeMap<(SchemeKind, String), Vec<u8>>,
    pub calls_allowed: u64,
    pub calls_denied: u64,
}

impl SchemeRouter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn publish(&mut self, scheme: SchemeKind, path: &str, data: Vec<u8>) {
        self.resources.insert((scheme, path.to_string()), data);
    }

    pub fn read_url(&mut self, raw_url: &str, caller_caps: u32) -> Result<Vec<u8>, Errno> {
        let parsed = SchemeUrl::parse(raw_url)?;
        if (caller_caps & parsed.scheme.required_cap()) == 0 {
            self.calls_denied = self.calls_denied.saturating_add(1);
            return Err(Errno::Perm);
        }
        self.calls_allowed = self.calls_allowed.saturating_add(1);
        self.resources
            .get(&(parsed.scheme, parsed.path))
            .cloned()
            .ok_or(Errno::NoEnt)
    }

    pub fn write_url(&mut self, raw_url: &str, data: &[u8], caller_caps: u32) -> Result<usize, Errno> {
        let parsed = SchemeUrl::parse(raw_url)?;
        if (caller_caps & parsed.scheme.required_cap()) == 0 {
            self.calls_denied = self.calls_denied.saturating_add(1);
            return Err(Errno::Perm);
        }
        self.calls_allowed = self.calls_allowed.saturating_add(1);
        self.resources.insert((parsed.scheme, parsed.path), data.to_vec());
        Ok(data.len())
    }

    pub fn list_scheme(&self, scheme: SchemeKind) -> Vec<String> {
        self.resources
            .keys()
            .filter(|(s, _)| *s == scheme)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redox_style_scheme_router_enforces_capabilities() {
        let mut r = SchemeRouter::new();
        r.publish(SchemeKind::Proc, "cpuinfo", b"cores=4 arch=x86_64".to_vec());
        r.publish(SchemeKind::Disk, "nvme0", b"NVMe 1.4 32MiB".to_vec());

        assert_eq!(r.read_url("proc:cpuinfo", CAP_PROC).unwrap(), b"cores=4 arch=x86_64");
        // Sandboxed caller without CAP_DISK MUST be rejected (`Errno::Perm`)!
        assert_eq!(r.read_url("disk:nvme0", CAP_PROC | CAP_FILE), Err(Errno::Perm));
        assert_eq!(r.calls_denied, 1);
        assert_eq!(r.calls_allowed, 1);
    }
}
