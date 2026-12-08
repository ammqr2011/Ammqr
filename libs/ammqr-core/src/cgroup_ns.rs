// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Containerization Stack (`Features #40–#50`, `#![no_std]`, `#![forbid(unsafe_code)]`):
//! - **`CgroupFsV2`** unified hierarchy with `cpu`, `memory`, `pids`, & `cpuset` controllers (`#40–#44`)
//! - **`NsProxy`** isolating 6 Linux namespaces (`Mount`, `UTS`, `IPC`, `PID`, `User`, `Cgroup` — `#45–#48`)
//! - **`UserNamespace`** `/proc/<pid>/uid_map` & `gid_map` rootless translation (`#46`)
//! - **`UTSNamespace`** (`sethostname`/`setdomainname` — `#47`)
//! - **`pivot_root` / `chroot`** & Modern Linux Mount API (`fsopen`/`fsconfig`/`fsmount`/`move_mount`/`listmount` — `#49–#50`)

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::vfs_asteria::{MemFs, MountPropagation, MountTree};

// =============================================================================
// 1. CGROUPS V2 UNIFIED HIERARCHY (`cpu`, `memory`, `pids`, `cpuset`, #40–#44)
// =============================================================================

#[derive(Clone, Debug)]
pub struct CgroupV2Node {
    pub path: String,
    pub procs: BTreeSet<u32>,
    pub subtree_control: BTreeSet<String>,
    // `cpu` controller
    pub cpu_quota_us: Option<u64>,
    pub cpu_period_us: u64,
    pub cpu_weight: u32, // 1..=10000 (default 100)
    pub cpu_usage_us: u64,
    // `memory` controller
    pub memory_max: Option<u64>,
    pub memory_high: Option<u64>,
    pub memory_current: u64,
    pub memory_oom_events: u64,
    // `pids` controller
    pub pids_max: Option<u32>,
    // `cpuset` controller
    pub cpuset_cpus_mask: u64,
}

impl CgroupV2Node {
    fn new(path: &str, cpu_mask: u64) -> Self {
        Self {
            path: path.to_string(),
            procs: BTreeSet::new(),
            subtree_control: BTreeSet::new(),
            cpu_quota_us: None,
            cpu_period_us: 100_000,
            cpu_weight: 100,
            cpu_usage_us: 0,
            memory_max: None,
            memory_high: None,
            memory_current: 0,
            memory_oom_events: 0,
            pids_max: None,
            cpuset_cpus_mask: cpu_mask,
        }
    }
}

/// Live `CgroupFS v2` filesystem tree (`/sys/fs/cgroup`).
#[derive(Clone, Debug)]
pub struct CgroupFsV2 {
    nodes: BTreeMap<String, CgroupV2Node>,
    all_cpus_mask: u64,
}

impl Default for CgroupFsV2 {
    fn default() -> Self {
        Self::new(0b11)
    }
}

impl CgroupFsV2 {
    pub fn new(all_cpus_mask: u64) -> Self {
        let mut nodes = BTreeMap::new();
        nodes.insert(String::from("/"), CgroupV2Node::new("/", all_cpus_mask.max(1)));
        Self {
            nodes,
            all_cpus_mask: all_cpus_mask.max(1),
        }
    }

    fn ancestor_paths(cg_path: &str) -> Vec<String> {
        let p = MemFs::normalize(cg_path);
        let mut out = vec![p.clone()];
        let mut cur = p;
        while cur != "/" {
            let parent = match cur.rsplit_once('/') {
                Some(("", _)) | None => String::from("/"),
                Some((head, _)) => head.to_string(),
            };
            out.push(parent.clone());
            cur = parent;
        }
        out
    }

    fn subtree_pid_count(&self, anc_path: &str) -> u32 {
        let prefix = if anc_path == "/" {
            String::from("/")
        } else {
            format!("{anc_path}/")
        };
        let mut total = 0u32;
        for (k, node) in &self.nodes {
            if k == anc_path || k.starts_with(&prefix) {
                total = total.saturating_add(node.procs.len() as u32);
            }
        }
        total
    }

    pub fn mkdir(&mut self, cg_path: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(cg_path);
        if self.nodes.contains_key(&p) {
            return Err(Errno::Exist);
        }
        let parent = match p.rsplit_once('/') {
            Some(("", _)) | None => String::from("/"),
            Some((head, _)) => head.to_string(),
        };
        let parent_cpus = self
            .nodes
            .get(&parent)
            .ok_or(Errno::NoEnt)?
            .cpuset_cpus_mask;
        self.nodes.insert(p.clone(), CgroupV2Node::new(&p, parent_cpus));
        Ok(())
    }

    pub fn rmdir(&mut self, cg_path: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(cg_path);
        if p == "/" {
            return Err(Errno::Busy);
        }
        let node = self.nodes.get(&p).ok_or(Errno::NoEnt)?;
        if !node.procs.is_empty() {
            return Err(Errno::Busy);
        }
        let child_prefix = format!("{p}/");
        if self.nodes.keys().any(|k| k.starts_with(&child_prefix)) {
            return Err(Errno::Busy);
        }
        self.nodes.remove(&p);
        Ok(())
    }

    /// Writes a cgroup v2 control file (`cgroup.procs`, `cgroup.subtree_control`, `cpu.max`,
    /// `cpu.weight`, `memory.max`, `memory.high`, `pids.max`, `cpuset.cpus`).
    pub fn write_control(&mut self, cg_path: &str, file: &str, value: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(cg_path);
        let val = value.trim();
        match file {
            "cgroup.procs" => {
                let pid = val.parse::<u32>().map_err(|_| Errno::Inval)?;
                if !self.nodes.contains_key(&p) {
                    return Err(Errno::NoEnt);
                }
                let already_here = self.nodes.get(&p).is_some_and(|n| n.procs.contains(&pid));
                if !already_here {
                    // Enforce hierarchical `pids.max` across target and every ancestor!
                    for anc in Self::ancestor_paths(&p) {
                        if let Some(an) = self.nodes.get(&anc)
                            && let Some(limit) = an.pids_max
                            && self.subtree_pid_count(&anc) >= limit
                        {
                            return Err(Errno::Again);
                        }
                    }
                }
                for n in self.nodes.values_mut() {
                    n.procs.remove(&pid);
                }
                if let Some(n) = self.nodes.get_mut(&p) {
                    n.procs.insert(pid);
                }
                Ok(())
            }
            "cgroup.subtree_control" => {
                let n = self.nodes.get_mut(&p).ok_or(Errno::NoEnt)?;
                for tok in val.split_whitespace() {
                    if let Some(add) = tok.strip_prefix('+') {
                        if matches!(add, "cpu" | "memory" | "pids" | "cpuset") {
                            n.subtree_control.insert(add.to_string());
                        } else {
                            return Err(Errno::Inval);
                        }
                    } else if let Some(rem) = tok.strip_prefix('-') {
                        n.subtree_control.remove(rem);
                    }
                }
                Ok(())
            }
            "cpu.max" => {
                let n = self.nodes.get_mut(&p).ok_or(Errno::NoEnt)?;
                let mut parts = val.split_whitespace();
                let q = parts.next().ok_or(Errno::Inval)?;
                n.cpu_quota_us = if q == "max" { None } else { Some(q.parse().map_err(|_| Errno::Inval)?) };
                if let Some(per) = parts.next() {
                    n.cpu_period_us = per.parse::<u64>().map_err(|_| Errno::Inval)?.max(1000);
                }
                Ok(())
            }
            "cpu.weight" => {
                let w = val.parse::<u32>().map_err(|_| Errno::Inval)?;
                if !(1..=10_000).contains(&w) {
                    return Err(Errno::Inval);
                }
                self.nodes.get_mut(&p).ok_or(Errno::NoEnt)?.cpu_weight = w;
                Ok(())
            }
            "memory.max" => {
                let n = self.nodes.get_mut(&p).ok_or(Errno::NoEnt)?;
                n.memory_max = if val == "max" { None } else { Some(val.parse().map_err(|_| Errno::Inval)?) };
                Ok(())
            }
            "memory.high" => {
                let n = self.nodes.get_mut(&p).ok_or(Errno::NoEnt)?;
                n.memory_high = if val == "max" { None } else { Some(val.parse().map_err(|_| Errno::Inval)?) };
                Ok(())
            }
            "pids.max" => {
                let n = self.nodes.get_mut(&p).ok_or(Errno::NoEnt)?;
                n.pids_max = if val == "max" { None } else { Some(val.parse().map_err(|_| Errno::Inval)?) };
                Ok(())
            }
            "cpuset.cpus" => {
                let mut mask = 0u64;
                for part in val.split(',') {
                    let pt = part.trim();
                    if let Some((a, b)) = pt.split_once('-') {
                        let s: u32 = a.parse().map_err(|_| Errno::Inval)?;
                        let e: u32 = b.parse().map_err(|_| Errno::Inval)?;
                        for c in s..=e.min(63) {
                            mask |= 1u64 << c;
                        }
                    } else if !pt.is_empty() {
                        let c: u32 = pt.parse().map_err(|_| Errno::Inval)?;
                        if c < 64 {
                            mask |= 1u64 << c;
                        }
                    }
                }
                let eff = mask & self.all_cpus_mask;
                if eff == 0 {
                    return Err(Errno::Inval);
                }
                self.nodes.get_mut(&p).ok_or(Errno::NoEnt)?.cpuset_cpus_mask = eff;
                Ok(())
            }
            _ => Err(Errno::NoEnt),
        }
    }

    /// Charges memory bytes hierarchically to `cg_path` and every ancestor,
    /// enforcing `memory.max` atomically along the full cgroup v2 ancestry!
    pub fn charge_memory(&mut self, cg_path: &str, bytes: u64) -> Result<(), Errno> {
        let p = MemFs::normalize(cg_path);
        if !self.nodes.contains_key(&p) {
            return Err(Errno::NoEnt);
        }
        let chain = Self::ancestor_paths(&p);
        for anc in &chain {
            if let Some(n) = self.nodes.get(anc)
                && let Some(limit) = n.memory_max
                && n.memory_current.saturating_add(bytes) > limit
            {
                if let Some(nm) = self.nodes.get_mut(anc) {
                    nm.memory_oom_events += 1;
                }
                return Err(Errno::NoMem);
            }
        }
        for anc in &chain {
            if let Some(n) = self.nodes.get_mut(anc) {
                n.memory_current = n.memory_current.saturating_add(bytes);
            }
        }
        Ok(())
    }

    /// Validates whether `cg_path` (and every ancestor) permits spawning another child PID under `pids.max`!
    pub fn check_fork_allowed(&self, cg_path: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(cg_path);
        if !self.nodes.contains_key(&p) {
            return Err(Errno::NoEnt);
        }
        for anc in Self::ancestor_paths(&p) {
            if let Some(n) = self.nodes.get(&anc)
                && let Some(limit) = n.pids_max
                && self.subtree_pid_count(&anc) >= limit
            {
                return Err(Errno::Again);
            }
        }
        Ok(())
    }

    pub fn read_control(&self, cg_path: &str, file: &str) -> Result<String, Errno> {
        let p = MemFs::normalize(cg_path);
        let n = self.nodes.get(&p).ok_or(Errno::NoEnt)?;
        match file {
            "cgroup.controllers" => Ok(String::from("cpuset cpu memory pids\n")),
            "cgroup.subtree_control" => {
                let s: Vec<&str> = n.subtree_control.iter().map(String::as_str).collect();
                Ok(format!("{}\n", s.join(" ")))
            }
            "cgroup.procs" => {
                let mut s = String::new();
                for pid in &n.procs {
                    s.push_str(&format!("{pid}\n"));
                }
                Ok(s)
            }
            "cpu.max" => match n.cpu_quota_us {
                Some(q) => Ok(format!("{q} {}\n", n.cpu_period_us)),
                None => Ok(format!("max {}\n", n.cpu_period_us)),
            },
            "cpu.weight" => Ok(format!("{}\n", n.cpu_weight)),
            "cpu.stat" => Ok(format!("usage_usec {}\n", n.cpu_usage_us)),
            "memory.current" => Ok(format!("{}\n", n.memory_current)),
            "memory.max" => match n.memory_max {
                Some(m) => Ok(format!("{m}\n")),
                None => Ok(String::from("max\n")),
            },
            "memory.events" => Ok(format!("oom {}\noom_kill {}\n", n.memory_oom_events, n.memory_oom_events)),
            "pids.current" => Ok(format!("{}\n", n.procs.len())),
            "pids.max" => match n.pids_max {
                Some(m) => Ok(format!("{m}\n")),
                None => Ok(String::from("max\n")),
            },
            "cpuset.cpus.effective" => {
                let mut cpus = Vec::new();
                for i in 0..64 {
                    if (n.cpuset_cpus_mask & (1u64 << i)) != 0 {
                        cpus.push(format!("{i}"));
                    }
                }
                Ok(format!("{}\n", cpus.join(",")))
            }
            _ => Err(Errno::NoEnt),
        }
    }
}

// =============================================================================
// 2. SIX LINUX NAMESPACES (`User`, `UTS`, `Mount`, `IPC`, `PID`, `Cgroup`, #45–#50)
// =============================================================================

pub const CLONE_NEWNS: u64 = 0x0002_0000;
pub const CLONE_NEWCGROUP: u64 = 0x0200_0000;
pub const CLONE_NEWUTS: u64 = 0x0400_0000;
pub const CLONE_NEWIPC: u64 = 0x0800_0000;
pub const CLONE_NEWUSER: u64 = 0x1000_0000;
pub const CLONE_NEWPID: u64 = 0x2000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdMapExtent {
    pub inside_id: u32,
    pub outside_id: u32,
    pub length: u32,
}

/// Rootless container `UserNamespace` (`uid_map` / `gid_map` translation, Feature `#46`).
#[derive(Clone, Debug)]
pub struct UserNamespace {
    pub ns_id: u64,
    pub uid_map: Vec<IdMapExtent>,
    pub gid_map: Vec<IdMapExtent>,
    pub uid_map_written: bool,
    pub gid_map_written: bool,
}

impl UserNamespace {
    pub fn initial() -> Self {
        Self {
            ns_id: 4026531837,
            uid_map: vec![IdMapExtent { inside_id: 0, outside_id: 0, length: u32::MAX }],
            gid_map: vec![IdMapExtent { inside_id: 0, outside_id: 0, length: u32::MAX }],
            uid_map_written: true,
            gid_map_written: true,
        }
    }

    pub fn new_child(ns_id: u64) -> Self {
        Self {
            ns_id,
            uid_map: Vec::new(),
            gid_map: Vec::new(),
            uid_map_written: false,
            gid_map_written: false,
        }
    }

    fn parse_id_map_extents(text: &str) -> Result<Vec<IdMapExtent>, Errno> {
        let mut extents: Vec<IdMapExtent> = Vec::new();
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() {
                continue;
            }
            let nums: Vec<u32> = t
                .split_whitespace()
                .map(|s| s.parse::<u32>())
                .collect::<Result<Vec<u32>, _>>()
                .map_err(|_| Errno::Inval)?;
            if nums.len() != 3 || nums[2] == 0 {
                return Err(Errno::Inval);
            }
            let max_u64 = u64::from(u32::MAX) + 1;
            let in_start = u64::from(nums[0]);
            let out_start = u64::from(nums[1]);
            let len = u64::from(nums[2]);
            let in_end = in_start + len;
            let out_end = out_start + len;
            if in_end > max_u64 || out_end > max_u64 {
                return Err(Errno::Inval);
            }
            // Reject overlapping inside or outside extents per Linux `user_namespaces(7)`
            for prev in &extents {
                let p_in_s = u64::from(prev.inside_id);
                let p_in_e = p_in_s + u64::from(prev.length);
                let p_out_s = u64::from(prev.outside_id);
                let p_out_e = p_out_s + u64::from(prev.length);
                if (in_start < p_in_e && p_in_s < in_end)
                    || (out_start < p_out_e && p_out_s < out_end)
                {
                    return Err(Errno::Inval);
                }
            }
            extents.push(IdMapExtent {
                inside_id: nums[0],
                outside_id: nums[1],
                length: nums[2],
            });
        }
        if extents.is_empty() {
            return Err(Errno::Inval);
        }
        Ok(extents)
    }

    fn map_id_in_extents(extents: &[IdMapExtent], inside_id: u32) -> Option<u32> {
        for e in extents {
            let inside_u64 = u64::from(inside_id);
            let start_u64 = u64::from(e.inside_id);
            let end_u64 = start_u64 + u64::from(e.length);
            if inside_u64 >= start_u64 && inside_u64 < end_u64 {
                return e.outside_id.checked_add(inside_id - e.inside_id);
            }
        }
        None
    }

    /// Write-once `/proc/<pid>/uid_map` setter enforcing non-overlapping extents.
    pub fn parse_and_set_uid_map(&mut self, text: &str) -> Result<(), Errno> {
        let extents = Self::parse_id_map_extents(text)?;
        if self.uid_map_written {
            return Err(Errno::Perm);
        }
        self.uid_map = extents;
        self.uid_map_written = true;
        Ok(())
    }

    /// Write-once `/proc/<pid>/gid_map` setter enforcing non-overlapping extents.
    pub fn parse_and_set_gid_map(&mut self, text: &str) -> Result<(), Errno> {
        let extents = Self::parse_id_map_extents(text)?;
        if self.gid_map_written {
            return Err(Errno::Perm);
        }
        self.gid_map = extents;
        self.gid_map_written = true;
        Ok(())
    }

    pub fn map_uid_to_host(&self, inside_uid: u32) -> Option<u32> {
        Self::map_id_in_extents(&self.uid_map, inside_uid)
    }

    pub fn map_gid_to_host(&self, inside_gid: u32) -> Option<u32> {
        Self::map_id_in_extents(&self.gid_map, inside_gid)
    }

    pub fn format_uid_map(&self) -> String {
        let mut s = String::new();
        for e in &self.uid_map {
            s.push_str(&format!("{:>10} {:>10} {:>10}\n", e.inside_id, e.outside_id, e.length));
        }
        s
    }

    pub fn format_gid_map(&self) -> String {
        let mut s = String::new();
        for e in &self.gid_map {
            s.push_str(&format!("{:>10} {:>10} {:>10}\n", e.inside_id, e.outside_id, e.length));
        }
        s
    }
}

/// Isolated `UTSNamespace` (`sethostname` / `setdomainname`, Feature `#47`).
#[derive(Clone, Debug)]
pub struct UtsNamespace {
    pub ns_id: u64,
    pub hostname: String,
    pub domainname: String,
}

impl UtsNamespace {
    pub fn initial() -> Self {
        Self {
            ns_id: 4026531838,
            hostname: String::from("ammqr-ironclad"),
            domainname: String::from("localdomain"),
        }
    }
}

/// Modern Linux fd-based Mount API context (`fsopen` -> `fsconfig` -> `fsmount` -> `move_mount`, #50).
#[derive(Clone, Debug)]
pub struct FsMountContext {
    pub fs_type: String,
    pub source: String,
    pub read_only: bool,
    pub options: BTreeMap<String, String>,
    pub created: bool,
    pub mounted_at: Option<String>,
}

impl FsMountContext {
    pub fn fsopen(fs_type: &str, tree: &MountTree) -> Result<Self, Errno> {
        if !tree.registered_fs.contains(fs_type) {
            return Err(Errno::NoDev);
        }
        Ok(Self {
            fs_type: fs_type.to_string(),
            source: String::from("none"),
            read_only: false,
            options: BTreeMap::new(),
            created: false,
            mounted_at: None,
        })
    }

    pub fn fsconfig(&mut self, key: &str, val: Option<&str>) -> Result<(), Errno> {
        match key {
            "source" => {
                self.source = val.ok_or(Errno::Inval)?.to_string();
                Ok(())
            }
            "ro" => {
                self.read_only = true;
                Ok(())
            }
            "cmd_create" => {
                self.created = true;
                Ok(())
            }
            other => {
                self.options
                    .insert(other.to_string(), val.unwrap_or("").to_string());
                Ok(())
            }
        }
    }

    pub fn fsmount_and_move(&mut self, tree: &mut MountTree, target: &str) -> Result<u32, Errno> {
        if !self.created {
            return Err(Errno::Inval);
        }
        let mid = tree.mount(
            &self.source,
            target,
            &self.fs_type,
            self.read_only,
            MountPropagation::Private,
        )?;
        self.mounted_at = Some(MemFs::normalize(target));
        Ok(mid)
    }
}

/// Unified 6-Namespace `NsProxy` (`Mount`, `UTS`, `IPC`, `PID`, `User`, `Cgroup`, Features `#45–#49`).
#[derive(Clone, Debug)]
pub struct NsProxy {
    pub mount_ns_id: u64,
    pub ipc_ns_id: u64,
    pub pid_ns_id: u64,
    pub cgroup_ns_id: u64,
    pub uts: UtsNamespace,
    pub user: UserNamespace,
    pub mount_tree: MountTree,
    pub root_path: String,
    pub old_root_path: Option<String>,
    next_ns_id: u64,
}

impl Default for NsProxy {
    fn default() -> Self {
        Self::initial()
    }
}

impl NsProxy {
    pub fn initial() -> Self {
        Self {
            mount_ns_id: 4026531840,
            ipc_ns_id: 4026531839,
            pid_ns_id: 4026531836,
            cgroup_ns_id: 4026531835,
            uts: UtsNamespace::initial(),
            user: UserNamespace::initial(),
            mount_tree: MountTree::new(),
            root_path: String::from("/"),
            old_root_path: None,
            next_ns_id: 4026532000,
        }
    }

    fn alloc_ns_id(&mut self) -> u64 {
        let id = self.next_ns_id;
        self.next_ns_id += 1;
        id
    }

    /// Implements Linux `unshare(flags)` creating fresh isolated namespaces!
    pub fn unshare(&mut self, flags: u64) -> u32 {
        let mut created = 0u32;
        if (flags & CLONE_NEWNS) != 0 {
            self.mount_ns_id = self.alloc_ns_id();
            created += 1;
        }
        if (flags & CLONE_NEWUTS) != 0 {
            self.uts.ns_id = self.alloc_ns_id();
            created += 1;
        }
        if (flags & CLONE_NEWIPC) != 0 {
            self.ipc_ns_id = self.alloc_ns_id();
            created += 1;
        }
        if (flags & CLONE_NEWPID) != 0 {
            self.pid_ns_id = self.alloc_ns_id();
            created += 1;
        }
        if (flags & CLONE_NEWUSER) != 0 {
            let id = self.alloc_ns_id();
            self.user = UserNamespace::new_child(id);
            created += 1;
        }
        if (flags & CLONE_NEWCGROUP) != 0 {
            self.cgroup_ns_id = self.alloc_ns_id();
            created += 1;
        }
        created
    }

    /// Implements `pivot_root(new_root, put_old)` swapping the container's root filesystem!
    pub fn pivot_root(&mut self, new_root: &str, put_old: &str) -> Result<(), Errno> {
        let nr = MemFs::normalize(new_root);
        let po = MemFs::normalize(put_old);
        let inside_nr = po == nr
            || (po.starts_with(&nr) && po.as_bytes().get(nr.len()) == Some(&b'/'));
        if nr == "/" || !inside_nr {
            return Err(Errno::Inval);
        }
        self.old_root_path = Some(po);
        self.root_path = nr;
        Ok(())
    }

    pub fn chroot(&mut self, new_root: &str) -> Result<(), Errno> {
        self.root_path = MemFs::normalize(new_root);
        Ok(())
    }

    /// Formats `/proc/<pid>/ns/*` symbolic link identifiers (`mnt:[...]`, `uts:[...]`, etc.).
    pub fn ns_link_target(&self, kind: &str) -> Option<String> {
        match kind {
            "mnt" => Some(format!("mnt:[{}]", self.mount_ns_id)),
            "uts" => Some(format!("uts:[{}]", self.uts.ns_id)),
            "ipc" => Some(format!("ipc:[{}]", self.ipc_ns_id)),
            "pid" => Some(format!("pid:[{}]", self.pid_ns_id)),
            "user" => Some(format!("user:[{}]", self.user.ns_id)),
            "cgroup" => Some(format!("cgroup:[{}]", self.cgroup_ns_id)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cgroup_v2_controllers_namespaces_user_map_pivot_root_and_fsopen() {
        let mut cg = CgroupFsV2::new(0b11);
        cg.mkdir("/container0").unwrap();
        cg.write_control("/", "cgroup.subtree_control", "+cpu +memory +pids +cpuset").unwrap();
        cg.write_control("/container0", "cpu.max", "50000 100000").unwrap();
        cg.write_control("/container0", "memory.max", "1048576").unwrap();
        cg.write_control("/container0", "pids.max", "1").unwrap();
        cg.write_control("/container0", "cpuset.cpus", "1").unwrap();
        cg.write_control("/container0", "cgroup.procs", "42").unwrap();
        // Second PID must be rejected by pids.max=1!
        assert_eq!(cg.write_control("/container0", "cgroup.procs", "43"), Err(Errno::Again));
        // Memory limit enforcement!
        assert!(cg.charge_memory("/container0", 512_000).is_ok());
        assert_eq!(cg.charge_memory("/container0", 600_000), Err(Errno::NoMem));
        assert!(cg.read_control("/container0", "memory.events").unwrap().contains("oom 1"));
        assert_eq!(cg.read_control("/container0", "cpuset.cpus.effective").unwrap(), "1\n");

        let mut ns = NsProxy::initial();
        assert_eq!(ns.unshare(CLONE_NEWUTS | CLONE_NEWUSER | CLONE_NEWNS), 3);
        ns.uts.hostname = String::from("oci-pod-01");
        ns.user.parse_and_set_uid_map("0 1000 65536\n").unwrap();
        assert_eq!(ns.user.map_uid_to_host(0), Some(1000));
        ns.pivot_root("/containers/rootfs", "/containers/rootfs/old_root").unwrap();

        let mut fctx = FsMountContext::fsopen("overlay", &ns.mount_tree).unwrap();
        fctx.fsconfig("source", Some("overlay")).unwrap();
        fctx.fsconfig("cmd_create", None).unwrap();
        let mid = fctx.fsmount_and_move(&mut ns.mount_tree, "/mnt/pod").unwrap();
        assert!(mid >= 2);
    }

    #[test]
    fn cgroup_ns_regression_blocks_uid_wraparound_and_pivot_root_sibling_escape() {
        let mut ns = NsProxy::initial();
        assert_eq!(ns.user.parse_and_set_uid_map("0 4294967290 100"), Err(Errno::Inval));
        assert_eq!(ns.user.parse_and_set_uid_map("0 junk 1000 10"), Err(Errno::Inval));
        assert_eq!(
            ns.pivot_root("/mnt/root", "/mnt/rootfs_evil"),
            Err(Errno::Inval)
        );
    }

    #[test]
    fn cgroup_v2_hierarchical_limits_rmdir_and_write_once_uid_gid_maps() {
        let mut cg = CgroupFsV2::new(0b1111);
        cg.mkdir("/pod").unwrap();
        cg.mkdir("/pod/app").unwrap();
        assert_eq!(cg.rmdir("/pod"), Err(Errno::Busy)); // Cannot rmdir non-empty parent!
        cg.write_control("/pod", "memory.max", "1000").unwrap();
        cg.write_control("/pod", "pids.max", "2").unwrap();
        cg.write_control("/pod/app", "cgroup.procs", "10").unwrap();
        cg.write_control("/pod/app", "cgroup.procs", "11").unwrap();
        // Ancestor /pod pids.max=2 blocks a 3rd PID in child /pod/app!
        assert_eq!(cg.check_fork_allowed("/pod/app"), Err(Errno::Again));
        assert_eq!(cg.write_control("/pod/app", "cgroup.procs", "12"), Err(Errno::Again));
        // Ancestor /pod memory.max=1000 blocks child charge > 1000 and charges ancestor!
        assert!(cg.charge_memory("/pod/app", 600).is_ok());
        assert_eq!(cg.read_control("/pod", "memory.current").unwrap(), "600\n");
        assert_eq!(cg.charge_memory("/pod/app", 500), Err(Errno::NoMem));
        assert!(cg.read_control("/pod", "memory.events").unwrap().contains("oom 1"));

        // Write-once non-overlapping UserNS uid_map & gid_map
        let mut child_ns = UserNamespace::new_child(100);
        // Overlapping inside extents rejected
        assert_eq!(
            child_ns.parse_and_set_uid_map("0 1000 100\n50 2000 100\n"),
            Err(Errno::Inval)
        );
        // Valid write succeeds once, second write returns EPERM!
        child_ns.parse_and_set_uid_map("0 10000 65536\n").unwrap();
        assert_eq!(child_ns.map_uid_to_host(42), Some(10042));
        assert_eq!(child_ns.parse_and_set_uid_map("0 20000 100\n"), Err(Errno::Perm));
        child_ns.parse_and_set_gid_map("0 20000 65536\n").unwrap();
        assert_eq!(child_ns.map_gid_to_host(7), Some(20007));
        assert_eq!(child_ns.parse_and_set_gid_map("0 30000 100\n"), Err(Errno::Perm));
    }
}
