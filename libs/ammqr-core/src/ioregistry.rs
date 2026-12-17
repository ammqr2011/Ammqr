// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Live `IORegistry` (`iokit/Kernel/IORegistryEntry.cpp`)**,
//! **`IOPMrootDomain` Power Management Plane (`S0ix`/`S3`/`D0..D3cold`/DVFS/`PowerAssertion`)**,
//! and **Isolated Ring-3 `DriverKit` (`dext`) Coordinator** (`#![no_std]`, `#![forbid(unsafe_code)]`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ammqr_abi::Errno;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevicePowerState {
    D0Active = 0,
    D1LowPower = 1,
    D2Standby = 2,
    D3Hot = 3,
    D3Cold = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemSleepState {
    S0Working,
    S0ixModernStandby,
    S3SuspendToRam,
    S5SoftOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAssertionKind {
    PreventIdleSleep,
    PreventDisplaySleep,
    HighPerfBurst,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IoPropVal {
    U64(u64),
    Str(String),
    Bool(bool),
}

#[derive(Clone, Debug)]
pub struct IoRegistryEntry {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub name: String,
    pub class_name: String,
    pub vendor_id: u16,
    pub device_id: u16,
    pub bdf: u32,
    pub matched_driver: Option<String>,
    pub probe_score: u32,
    pub msi_vectors: u16,
    pub power_state: DevicePowerState,
    pub props: BTreeMap<String, IoPropVal>,
    pub children: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct DriverPersonality {
    pub driver_name: String,
    pub match_vendor: Option<u16>,
    pub match_class: Option<String>,
    pub probe_score: u32,
    pub userspace_dext: bool,
}

/// XNU `IORegistry` dual-plane (`DevicePlane` + `PowerPlane`) live device tree & driver matcher.
#[derive(Clone, Debug, Default)]
pub struct IoRegistry {
    entries: BTreeMap<u32, IoRegistryEntry>,
    personalities: Vec<DriverPersonality>,
    root_id: u32,
    next_id: u32,
    hotplug_events: u64,
}

impl IoRegistry {
    pub fn new() -> Self {
        let mut reg = Self {
            entries: BTreeMap::new(),
            personalities: Vec::new(),
            root_id: 1,
            next_id: 2,
            hotplug_events: 0,
        };
        reg.entries.insert(
            1,
            IoRegistryEntry {
                id: 1,
                parent_id: None,
                name: String::from("AmmqrPlatformExpert"),
                class_name: String::from("IOPlatformExpertDevice"),
                vendor_id: 0,
                device_id: 0,
                bdf: 0,
                matched_driver: Some(String::from("AmmqrPlatformExpert")),
                probe_score: 1000,
                msi_vectors: 0,
                power_state: DevicePowerState::D0Active,
                props: BTreeMap::new(),
                children: Vec::new(),
            },
        );
        reg
    }

    pub fn root_id(&self) -> u32 {
        self.root_id
    }

    pub fn register_driver(&mut self, personality: DriverPersonality) {
        self.personalities.push(personality);
    }

    /// Attaches a new hardware node into `IORegistry`, runs highest-`probe_score` driver matching,
    /// and returns `(node_id, matched_driver_name)`.
    #[allow(clippy::too_many_arguments)]
    pub fn attach_device(
        &mut self,
        parent_id: u32,
        name: &str,
        class_name: &str,
        vendor_id: u16,
        device_id: u16,
        bdf: u32,
        msi_vectors: u16,
    ) -> (u32, Option<String>) {
        let id = self.next_id;
        self.next_id += 1;

        let mut best: Option<(&DriverPersonality, u32)> = None;
        for p in &self.personalities {
            let vendor_ok = p.match_vendor.is_none_or(|v| v == vendor_id);
            let class_ok = p
                .match_class
                .as_ref()
                .is_none_or(|c| c.as_str() == class_name);
            if vendor_ok && class_ok {
                let better = best.is_none_or(|(_, sc)| p.probe_score > sc);
                if better {
                    best = Some((p, p.probe_score));
                }
            }
        }

        let (matched_driver, probe_score) = match best {
            Some((p, sc)) => (Some(p.driver_name.clone()), sc),
            None => (None, 0),
        };

        let entry = IoRegistryEntry {
            id,
            parent_id: Some(parent_id),
            name: String::from(name),
            class_name: String::from(class_name),
            vendor_id,
            device_id,
            bdf,
            matched_driver: matched_driver.clone(),
            probe_score,
            msi_vectors,
            power_state: DevicePowerState::D0Active,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        self.entries.insert(id, entry);
        if let Some(parent) = self.entries.get_mut(&parent_id) {
            parent.children.push(id);
        }
        self.hotplug_events += 1;
        (id, matched_driver)
    }

    pub fn set_property(&mut self, id: u32, key: &str, val: IoPropVal) {
        if let Some(e) = self.entries.get_mut(&id) {
            e.props.insert(String::from(key), val);
        }
    }

    pub fn detach_device(&mut self, id: u32) -> bool {
        if id == self.root_id {
            return false;
        }
        let Some(removed) = self.entries.remove(&id) else {
            return false;
        };
        if let Some(pid) = removed.parent_id
            && let Some(parent) = self.entries.get_mut(&pid)
        {
            parent.children.retain(|&c| c != id);
        }
        self.hotplug_events += 1;
        true
    }

    /// Returns leaf-first post-order traversal for dependency-safe power sleep (`D0 -> D3cold`),
    /// and reverse (root-first) for wake (`D3cold -> D0`).
    pub fn post_order_ids(&self) -> Vec<u32> {
        let mut out = Vec::new();
        self.walk_post(self.root_id, &mut out);
        out
    }

    fn walk_post(&self, id: u32, out: &mut Vec<u32>) {
        if let Some(e) = self.entries.get(&id) {
            for &ch in &e.children {
                self.walk_post(ch, out);
            }
            out.push(id);
        }
    }

    pub fn set_device_power(&mut self, id: u32, state: DevicePowerState) {
        if let Some(e) = self.entries.get_mut(&id) {
            e.power_state = state;
        }
    }

    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    pub fn matched_count(&self) -> usize {
        self.entries
            .values()
            .filter(|e| e.matched_driver.is_some())
            .count()
    }

    /// Formats a live `/proc/ioreg` tree dump (like macOS `ioreg -l`).
    pub fn format_tree(&self) -> String {
        let mut out = String::new();
        self.fmt_node(self.root_id, 0, &mut out);
        out
    }

    fn fmt_node(&self, id: u32, depth: usize, out: &mut String) {
        let Some(e) = self.entries.get(&id) else {
            return;
        };
        for _ in 0..depth {
            out.push_str("  ");
        }
        let drv = e.matched_driver.as_deref().unwrap_or("unmatched");
        out.push_str(&format!(
            "+-o {} <class {}, vid={:#06x}, did={:#06x}, drv={}, msi={}, {:?}>\n",
            e.name, e.class_name, e.vendor_id, e.device_id, drv, e.msi_vectors, e.power_state
        ));
        for &ch in &e.children {
            self.fmt_node(ch, depth + 1, out);
        }
    }
}

// =============================================================================
// XNU `IOPMrootDomain` POWER MANAGEMENT PLANE & DVFS
// =============================================================================

#[derive(Clone, Debug)]
pub struct PowerAssertion {
    pub id: u64,
    pub owner_pid: u32,
    pub kind: PowerAssertionKind,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct IoPmRootDomain {
    pub system_state: SystemSleepState,
    pub dvfs_pstate_pct: u8, // 20..=100% CPU frequency target
    pub thermal_throttle_pct: u8,
    assertions: BTreeMap<u64, PowerAssertion>,
    next_assertion_id: u64,
    pub sleep_cycles: u64,
    pub last_sleep_order: Vec<u32>,
    pub last_wake_order: Vec<u32>,
}

impl Default for IoPmRootDomain {
    fn default() -> Self {
        Self::new()
    }
}

impl IoPmRootDomain {
    pub fn new() -> Self {
        Self {
            system_state: SystemSleepState::S0Working,
            dvfs_pstate_pct: 100,
            thermal_throttle_pct: 0,
            assertions: BTreeMap::new(),
            next_assertion_id: 1,
            sleep_cycles: 0,
            last_sleep_order: Vec::new(),
            last_wake_order: Vec::new(),
        }
    }

    pub fn create_assertion(
        &mut self,
        owner_pid: u32,
        kind: PowerAssertionKind,
        reason: &str,
    ) -> u64 {
        let id = self.next_assertion_id;
        self.next_assertion_id += 1;
        self.assertions.insert(
            id,
            PowerAssertion {
                id,
                owner_pid,
                kind,
                reason: String::from(reason),
            },
        );
        id
    }

    pub fn release_assertion(&mut self, id: u64) -> bool {
        self.assertions.remove(&id).is_some()
    }

    pub fn idle_sleep_blocked(&self) -> bool {
        self.assertions
            .values()
            .any(|a| a.kind == PowerAssertionKind::PreventIdleSleep)
    }

    /// Transitions the entire `IoRegistry` tree in strict leaf-to-root dependency order
    /// into `S0ix`/`S3` (rejected if any active `PreventIdleSleep` assertion is held!).
    pub fn request_sleep(
        &mut self,
        reg: &mut IoRegistry,
        target: SystemSleepState,
    ) -> Result<usize, Errno> {
        if self.idle_sleep_blocked() {
            return Err(Errno::Busy);
        }
        let order = reg.post_order_ids();
        let dev_state = match target {
            SystemSleepState::S0ixModernStandby => DevicePowerState::D3Hot,
            _ => DevicePowerState::D3Cold,
        };
        for &id in &order {
            reg.set_device_power(id, dev_state);
        }
        self.last_sleep_order = order;
        self.system_state = target;
        self.dvfs_pstate_pct = 20;
        Ok(self.last_sleep_order.len())
    }

    /// Wakes the entire `IoRegistry` tree in strict root-to-leaf reverse dependency order!
    pub fn resume_from_sleep(&mut self, reg: &mut IoRegistry) -> usize {
        let mut wake_order = reg.post_order_ids();
        wake_order.reverse();
        for &id in &wake_order {
            reg.set_device_power(id, DevicePowerState::D0Active);
        }
        self.last_wake_order = wake_order;
        self.system_state = SystemSleepState::S0Working;
        self.dvfs_pstate_pct = 100u8.saturating_sub(self.thermal_throttle_pct).max(25);
        self.sleep_cycles += 1;
        self.last_wake_order.len()
    }
}

// =============================================================================
// XNU `DriverKit` (`dext`) ISOLATED RING-3 USERSPACE DRIVER RUNTIME
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DextState {
    Running,
    Crashed,
    Restarted,
}

#[derive(Clone, Debug)]
pub struct DextSession {
    pub dext_id: u32,
    pub name: String,
    pub user_pid: u32,
    pub registry_node_id: u32,
    pub bdf: u32,
    pub allowed_bar_phys: u64,
    pub allowed_bar_len: usize,
    pub iommu_domain_id: u16,
    pub ipc_port_id: u32,
    pub msi_vector: u8,
    pub state: DextState,
    pub restarts: u32,
}

#[derive(Clone, Debug, Default)]
pub struct DriverKitManager {
    sessions: BTreeMap<u32, DextSession>,
    next_id: u32,
}

impl DriverKitManager {
    pub const fn new() -> Self {
        Self {
            sessions: BTreeMap::new(),
            next_id: 1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_dext(
        &mut self,
        name: &str,
        user_pid: u32,
        registry_node_id: u32,
        bdf: u32,
        allowed_bar_phys: u64,
        allowed_bar_len: usize,
        iommu_domain_id: u16,
        ipc_port_id: u32,
        msi_vector: u8,
    ) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.sessions.insert(
            id,
            DextSession {
                dext_id: id,
                name: String::from(name),
                user_pid,
                registry_node_id,
                bdf,
                allowed_bar_phys,
                allowed_bar_len,
                iommu_domain_id,
                ipc_port_id,
                msi_vector,
                state: DextState::Running,
                restarts: 0,
            },
        );
        id
    }

    /// Verifies a Ring-3 DriverKit BAR MMIO access strictly against its assigned PCIe BAR window.
    pub fn check_bar_access(&self, dext_id: u32, phys: u64, len: usize) -> bool {
        let Some(s) = self.sessions.get(&dext_id) else {
            return false;
        };
        if s.state == DextState::Crashed || len == 0 {
            return false;
        }
        let end = match phys.checked_add(len as u64) {
            Some(e) => e,
            None => return false,
        };
        phys >= s.allowed_bar_phys && end <= s.allowed_bar_phys.saturating_add(s.allowed_bar_len as u64)
    }

    /// Handles a crashed Ring-3 `dext` without ever panicking Ring-0, assigning a fresh PID!
    pub fn on_dext_crash_and_restart(&mut self, dext_id: u32, new_user_pid: u32) -> bool {
        let Some(s) = self.sessions.get_mut(&dext_id) else {
            return false;
        };
        s.state = DextState::Crashed;
        s.user_pid = new_user_pid;
        s.restarts += 1;
        s.state = DextState::Restarted;
        true
    }

    pub fn session(&self, dext_id: u32) -> Option<&DextSession> {
        self.sessions.get(&dext_id)
    }

    pub fn count(&self) -> usize {
        self.sessions.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioregistry_matching_power_plane_assertions_and_driverkit() {
        let mut reg = IoRegistry::new();
        reg.register_driver(DriverPersonality {
            driver_name: String::from("GenericPci"),
            match_vendor: None,
            match_class: None,
            probe_score: 100,
            userspace_dext: false,
        });
        reg.register_driver(DriverPersonality {
            driver_name: String::from("AmmqrNvmeDext"),
            match_vendor: None,
            match_class: Some(String::from("NVMe")),
            probe_score: 900,
            userspace_dext: true,
        });

        let root = reg.root_id();
        let (bus_id, _) = reg.attach_device(root, "PCI0", "PCI-Bridge", 0x8086, 0x29C0, 0, 0);
        let (nvme_id, drv) = reg.attach_device(bus_id, "nvme0", "NVMe", 0x1B36, 0x0010, 0x0018, 4);
        assert_eq!(drv.as_deref(), Some("AmmqrNvmeDext"));
        assert!(reg.format_tree().contains("AmmqrNvmeDext"));

        let mut pm = IoPmRootDomain::new();
        let assert_id = pm.create_assertion(42, PowerAssertionKind::PreventIdleSleep, "Downloading VS Code");
        assert_eq!(pm.request_sleep(&mut reg, SystemSleepState::S0ixModernStandby), Err(Errno::Busy));
        assert!(pm.release_assertion(assert_id));

        assert_eq!(pm.request_sleep(&mut reg, SystemSleepState::S3SuspendToRam), Ok(3));
        // Leaf `nvme0` MUST sleep before `PCI0` and `root`!
        assert_eq!(pm.last_sleep_order[0], nvme_id);
        assert_eq!(pm.last_sleep_order[2], root);

        assert_eq!(pm.resume_from_sleep(&mut reg), 3);
        // Root MUST wake before `PCI0` and `nvme0`!
        assert_eq!(pm.last_wake_order[0], root);
        assert_eq!(pm.last_wake_order[2], nvme_id);

        let mut dk = DriverKitManager::new();
        let did = dk.spawn_dext("AmmqrNvmeDext", 2001, nvme_id, 0x0018, 0xFE00_0000, 0x4000, 1, 7, 48);
        assert!(dk.check_bar_access(did, 0xFE00_1000, 4));
        assert!(!dk.check_bar_access(did, 0x1000, 4)); // Rogue MMIO rejected!
        assert!(dk.on_dext_crash_and_restart(did, 2002));
        assert_eq!(dk.session(did).unwrap().restarts, 1);
    }
}
