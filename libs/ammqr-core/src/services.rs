// SPDX-License-Identifier: GPL-3.0-only

//! Phase 8 & 9 Core Engines (`#![no_std]` `#![forbid(unsafe_code)]`):
//! - ELF64 Header/Segment Validator (`x86_64` + `AArch64`, W^X enforced)
//! - On-Demand `initd` Service Orchestrator (DAG, IPC activation, backoff crash-loop breaker)
//! - Transactional `configd` Store (`Validate -> Prepare -> Commit -> Rollback`)
//! - Universal Permission Broker (`permd`: Allow/Deny/Ask/One-Shot/Timed/Revoke)
//! - Atomic A/B Update & Boot Health State Machine (`updated` + Auto-Rollback)

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::{BootSlot, Errno};

// ---------------------------------------------------------------------------
// 1. Dual-Arch ELF64 Loader Validator (W^X enforced)
// ---------------------------------------------------------------------------

pub const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
pub const EM_X86_64: u16 = 62;
pub const EM_AARCH64: u16 = 183;
pub const PT_LOAD: u32 = 1;
pub const PT_INTERP: u32 = 3;
pub const PF_X: u32 = 1;
pub const PF_W: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ElfSummary {
    pub machine: u16,
    pub entry: u64,
    pub load_segments: u16,
    pub dynamic_interp: bool,
}

pub fn validate_elf64(bytes: &[u8]) -> Result<ElfSummary, Errno> {
    if bytes.len() < 64 || bytes[0..4] != ELF_MAGIC || bytes[4] != 2 || bytes[5] != 1 {
        return Err(Errno::Inval);
    }
    let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    if machine != EM_X86_64 && machine != EM_AARCH64 {
        return Err(Errno::NotSupported);
    }
    let entry = u64::from_le_bytes(bytes[24..32].try_into().map_err(|_| Errno::Inval)?);
    let phoff = u64::from_le_bytes(bytes[32..40].try_into().map_err(|_| Errno::Inval)?) as usize;
    let phentsize = u16::from_le_bytes([bytes[54], bytes[55]]) as usize;
    let phnum = u16::from_le_bytes([bytes[56], bytes[57]]) as usize;

    let mut load_segments = 0u16;
    let mut dynamic_interp = false;

    for i in 0..phnum {
        let off = phoff.checked_add(i * phentsize).ok_or(Errno::Inval)?;
        if phentsize < 56 || off + 56 > bytes.len() {
            return Err(Errno::Inval);
        }
        let p_type = u32::from_le_bytes(bytes[off..off + 4].try_into().map_err(|_| Errno::Inval)?);
        let p_flags = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().map_err(|_| Errno::Inval)?);
        if p_type == PT_LOAD {
            if (p_flags & PF_W) != 0 && (p_flags & PF_X) != 0 {
                return Err(Errno::Perm); // Strict W^X enforcement
            }
            load_segments += 1;
        } else if p_type == PT_INTERP {
            dynamic_interp = true;
        }
    }

    Ok(ElfSummary {
        machine,
        entry,
        load_segments,
        dynamic_interp,
    })
}

// ---------------------------------------------------------------------------
// 2. On-Demand `initd` Service Orchestrator & Self-Healing Failure Domains
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivationMode {
    BootEssential,
    OnDemandIpc,
    OnDemandCompat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceState {
    Dormant,
    Running,
    Degraded,
    CrashLoopFallback,
}

#[derive(Clone, Debug)]
pub struct ServiceSpec {
    pub name: String,
    pub mode: ActivationMode,
    pub state: ServiceState,
    pub restarts: u32,
    pub max_restarts: u32,
    pub memory_budget_mib: u32,
    pub current_ram_mib: u32,
}

pub struct ServiceOrchestrator {
    services: Vec<ServiceSpec>,
}

impl Default for ServiceOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl ServiceOrchestrator {
    pub fn new() -> Self {
        Self {
            services: Vec::new(),
        }
    }

    pub fn register(&mut self, name: &str, mode: ActivationMode, budget_mib: u32, active_mib: u32) {
        let initial_state = match mode {
            ActivationMode::BootEssential => ServiceState::Running,
            ActivationMode::OnDemandIpc | ActivationMode::OnDemandCompat => ServiceState::Dormant,
        };
        let ram = if initial_state == ServiceState::Running {
            active_mib
        } else {
            0
        };
        self.services.push(ServiceSpec {
            name: name.to_string(),
            mode,
            state: initial_state,
            restarts: 0,
            max_restarts: 3,
            memory_budget_mib: budget_mib,
            current_ram_mib: ram,
        });
    }

    /// IPC/Socket activation: starts a dormant on-demand service in milliseconds.
    pub fn activate_on_demand(&mut self, name: &str, active_mib: u32) -> Result<ServiceState, Errno> {
        let s = self
            .services
            .iter_mut()
            .find(|s| s.name == name)
            .ok_or(Errno::NoEnt)?;
        if s.state == ServiceState::Dormant {
            s.state = ServiceState::Running;
            s.current_ram_mib = active_mib;
        }
        Ok(s.state)
    }

    /// Self-healing failure domain recovery: restarts crashed service up to `max_restarts`,
    /// then halts infinite crash loops cleanly into `CrashLoopFallback`.
    pub fn on_service_crash(&mut self, name: &str) -> Result<ServiceState, Errno> {
        let s = self
            .services
            .iter_mut()
            .find(|s| s.name == name)
            .ok_or(Errno::NoEnt)?;
        s.restarts += 1;
        if s.restarts <= s.max_restarts {
            s.state = ServiceState::Running;
        } else {
            s.state = ServiceState::CrashLoopFallback;
            s.current_ram_mib = 0;
        }
        Ok(s.state)
    }

    pub fn compat_boot_ram_mib(&self) -> u32 {
        self.services
            .iter()
            .filter(|s| s.mode == ActivationMode::OnDemandCompat)
            .map(|s| s.current_ram_mib)
            .sum()
    }

    pub fn running_count(&self) -> usize {
        self.services
            .iter()
            .filter(|s| s.state == ServiceState::Running)
            .count()
    }
}

// ---------------------------------------------------------------------------
// 3. Transactional Configuration Store (`configd`)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigVal {
    Bool(bool),
    Int(i64),
    Str(String),
}

pub struct ConfigStore {
    version: u64,
    committed: BTreeMap<String, ConfigVal>,
    history: Vec<(u64, BTreeMap<String, ConfigVal>)>,
    staged: Option<BTreeMap<String, ConfigVal>>,
}

impl Default for ConfigStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ConfigStore {
    pub fn new() -> Self {
        Self {
            version: 1,
            committed: BTreeMap::new(),
            history: Vec::new(),
            staged: None,
        }
    }

    pub fn begin_tx(&mut self) -> Result<(), Errno> {
        if self.staged.is_some() {
            return Err(Errno::Busy);
        }
        self.staged = Some(self.committed.clone());
        Ok(())
    }

    pub fn set_staged(&mut self, key: &str, val: ConfigVal) -> Result<(), Errno> {
        // Schema validation: keys must be hierarchical `/domain/name`, non-empty
        if !key.starts_with('/') || key.len() < 3 || key.contains(' ') {
            return Err(Errno::Inval);
        }
        let tx = self.staged.as_mut().ok_or(Errno::Inval)?;
        tx.insert(key.to_string(), val);
        Ok(())
    }

    pub fn commit_tx(&mut self) -> Result<u64, Errno> {
        let next = self.staged.take().ok_or(Errno::Inval)?;
        self.history.push((self.version, self.committed.clone()));
        self.committed = next;
        self.version += 1;
        Ok(self.version)
    }

    pub fn abort_tx(&mut self) {
        self.staged = None;
    }

    pub fn rollback_version(&mut self) -> Result<u64, Errno> {
        let (prev_ver, prev_map) = self.history.pop().ok_or(Errno::NoEnt)?;
        self.committed = prev_map;
        self.version = prev_ver;
        Ok(self.version)
    }

    pub fn get(&self, key: &str) -> Option<&ConfigVal> {
        self.committed.get(key)
    }

    pub fn version(&self) -> u64 {
        self.version
    }
}

// ---------------------------------------------------------------------------
// 4. Universal Permission Broker (`permd`) & Atomic A/B Update Engine (`updated`)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PermResource {
    Files,
    Network,
    Audio,
    Microphone,
    Camera,
    Screen,
    Location,
    Notifications,
    Devices,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermGrant {
    Allow,
    Deny,
    AskEveryTime,
    OneShot { used: bool },
    Timed { expires_at_ms: u64 },
}

pub struct PermissionBroker {
    grants: BTreeMap<(String, PermResource), PermGrant>,
}

impl Default for PermissionBroker {
    fn default() -> Self {
        Self::new()
    }
}

impl PermissionBroker {
    pub fn new() -> Self {
        Self {
            grants: BTreeMap::new(),
        }
    }

    pub fn set_grant(&mut self, app: &str, res: PermResource, grant: PermGrant) {
        self.grants.insert((app.to_string(), res), grant);
    }

    pub fn check(&mut self, app: &str, res: PermResource, now_ms: u64) -> bool {
        let key = (app.to_string(), res);
        match self.grants.get_mut(&key) {
            Some(PermGrant::Allow) => true,
            Some(PermGrant::OneShot { used }) => {
                if *used {
                    false
                } else {
                    *used = true;
                    true
                }
            }
            Some(PermGrant::Timed { expires_at_ms }) => now_ms <= *expires_at_ms,
            _ => false,
        }
    }

    /// Automatically revokes transient (OneShot / Timed) grants when an app exits.
    pub fn on_app_exit(&mut self, app: &str) -> usize {
        let to_remove: Vec<(String, PermResource)> = self
            .grants
            .iter()
            .filter(|((a, _), g)| {
                a == app && matches!(g, PermGrant::OneShot { .. } | PermGrant::Timed { .. })
            })
            .map(|(k, _)| k.clone())
            .collect();
        let n = to_remove.len();
        for k in to_remove {
            self.grants.remove(&k);
        }
        n
    }
}

/// Atomic A/B System Update & Automatic Rollback state machine with anti-rollback counter.
#[derive(Clone, Copy, Debug)]
pub struct AbUpdateState {
    pub active_slot: BootSlot,
    pub pending_slot: Option<BootSlot>,
    pub security_version: u32,
    pub boot_attempts_left: u8,
    pub committed: bool,
    pub rollbacks: u32,
}

impl AbUpdateState {
    pub const fn new(security_version: u32) -> Self {
        Self {
            active_slot: BootSlot::SlotA,
            pending_slot: None,
            security_version,
            boot_attempts_left: 0,
            committed: true,
            rollbacks: 0,
        }
    }

    /// Stages a verified update into the inactive slot, enforcing anti-rollback security version.
    pub fn stage_update(&mut self, new_sec_version: u32) -> Result<BootSlot, Errno> {
        if new_sec_version < self.security_version {
            return Err(Errno::IntegrityFailed); // Anti-rollback protection!
        }
        let target = match self.active_slot {
            BootSlot::SlotA => BootSlot::SlotB,
            _ => BootSlot::SlotA,
        };
        self.pending_slot = Some(target);
        self.boot_attempts_left = 2;
        self.committed = false;
        self.active_slot = target;
        Ok(target)
    }

    /// Called after boot + critical system services health check succeeds.
    pub fn mark_boot_healthy(&mut self, new_sec_version: u32) {
        self.committed = true;
        self.pending_slot = None;
        self.boot_attempts_left = 0;
        if new_sec_version > self.security_version {
            self.security_version = new_sec_version;
        }
    }

    /// Called by bootloader/recovery when a pending slot fails to reach healthy state.
    pub fn on_boot_failure(&mut self) -> BootSlot {
        if !self.committed {
            if self.boot_attempts_left > 1 {
                self.boot_attempts_left -= 1;
            } else {
                // Exhausted attempts -> Automatic A/B Rollback to last known-good slot!
                self.active_slot = match self.active_slot {
                    BootSlot::SlotB => BootSlot::SlotA,
                    _ => BootSlot::SlotB,
                };
                self.pending_slot = None;
                self.committed = true;
                self.boot_attempts_left = 0;
                self.rollbacks += 1;
            }
        }
        self.active_slot
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initd_ondemand_self_heal_configd_permd_and_ab_rollback() {
        let mut initd = ServiceOrchestrator::new();
        initd.register("configd", ActivationMode::BootEssential, 16, 4);
        initd.register("netd", ActivationMode::OnDemandIpc, 24, 8);
        initd.register("amwin", ActivationMode::OnDemandCompat, 256, 48);
        assert_eq!(initd.compat_boot_ram_mib(), 0); // 0 B boot cost!
        assert_eq!(initd.running_count(), 1);
        assert_eq!(initd.activate_on_demand("netd", 8), Ok(ServiceState::Running));
        // Crash recovery up to 3x, then CrashLoopFallback
        assert_eq!(initd.on_service_crash("netd"), Ok(ServiceState::Running));
        assert_eq!(initd.on_service_crash("netd"), Ok(ServiceState::Running));
        assert_eq!(initd.on_service_crash("netd"), Ok(ServiceState::Running));
        assert_eq!(initd.on_service_crash("netd"), Ok(ServiceState::CrashLoopFallback));

        // Transactional configd
        let mut cfg = ConfigStore::new();
        cfg.begin_tx().unwrap();
        cfg.set_staged("/net/dns", ConfigVal::Str(String::from("1.1.1.1"))).unwrap();
        assert_eq!(cfg.set_staged("invalid key", ConfigVal::Bool(true)), Err(Errno::Inval));
        assert_eq!(cfg.commit_tx(), Ok(2));
        assert_eq!(cfg.rollback_version(), Ok(1));
        assert!(cfg.get("/net/dns").is_none());

        // Universal Permission Broker (One-Shot + Timed + auto-revoke on exit)
        let mut permd = PermissionBroker::new();
        permd.set_grant("nexd", PermResource::Network, PermGrant::Deny);
        assert!(!permd.check("nexd", PermResource::Network, 100));
        permd.set_grant("recorder", PermResource::Microphone, PermGrant::OneShot { used: false });
        assert!(permd.check("recorder", PermResource::Microphone, 100));
        assert!(!permd.check("recorder", PermResource::Microphone, 101));
        assert_eq!(permd.on_app_exit("recorder"), 1);

        // Atomic A/B Update + Anti-Rollback + Auto-Rollback
        let mut ab = AbUpdateState::new(10);
        assert_eq!(ab.stage_update(9), Err(Errno::IntegrityFailed));
        assert_eq!(ab.stage_update(11), Ok(BootSlot::SlotB));
        assert_eq!(ab.on_boot_failure(), BootSlot::SlotB);
        assert_eq!(ab.on_boot_failure(), BootSlot::SlotA); // Auto-rolled back!
        assert_eq!(ab.rollbacks, 1);
    }
}
