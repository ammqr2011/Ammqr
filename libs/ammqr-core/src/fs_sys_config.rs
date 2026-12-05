// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled **`SysFS` (`/sys`)**, **`ConfigFS` (`/sys/kernel/config`)** &
//! Unified **`SysTree` Device Model** (`Features #33, #34, #97`, `#![no_std]`, `#![forbid(unsafe_code)]`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::vfs_asteria::MemFs;

#[derive(Clone, Debug)]
pub struct SysAttr {
    pub value: Vec<u8>,
    pub writable: bool,
}

#[derive(Clone, Debug)]
pub struct SysDeviceEntry {
    pub subsystem: String,
    pub devname: String,
    pub syspath: String,
    pub major: u32,
    pub minor: u32,
}

/// Unified `SysFS` (`/sys`) + `ConfigFS` (`/sys/kernel/config`) + `DeviceModel` tree.
#[derive(Clone, Debug)]
pub struct SysConfigTree {
    attrs: BTreeMap<String, SysAttr>,
    config_groups: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
    devices: Vec<SysDeviceEntry>,
    uevents: Vec<String>,
}

impl Default for SysConfigTree {
    fn default() -> Self {
        Self::new()
    }
}

impl SysConfigTree {
    pub fn new() -> Self {
        let mut s = Self {
            attrs: BTreeMap::new(),
            config_groups: BTreeMap::new(),
            devices: Vec::new(),
            uevents: Vec::new(),
        };
        s.set_attr("/sys/kernel/ostype", b"Ammqr\n", false);
        s.set_attr("/sys/kernel/osrelease", b"6.12.0-ammqr-v11.0.0\n", false);
        s.set_attr("/sys/power/state", b"freeze mem disk\n", true);
        s.config_groups
            .insert(String::from("/sys/kernel/config/tsm"), BTreeMap::new());
        s
    }

    pub fn set_attr(&mut self, path: &str, val: &[u8], writable: bool) {
        self.attrs.insert(
            MemFs::normalize(path),
            SysAttr {
                value: val.to_vec(),
                writable,
            },
        );
    }

    pub fn read_sysfs(&self, path: &str) -> Result<&[u8], Errno> {
        let p = MemFs::normalize(path);
        if let Some(a) = self.attrs.get(&p) {
            return Ok(&a.value);
        }
        // Check configfs leaf attributes (`/sys/kernel/config/<group>/<attr>`)
        if let Some((grp, leaf)) = p.rsplit_once('/')
            && let Some(g) = self.config_groups.get(grp)
            && let Some(val) = g.get(leaf)
        {
            return Ok(val);
        }
        Err(Errno::NoEnt)
    }

    pub fn write_sysfs(&mut self, path: &str, data: &[u8]) -> Result<(), Errno> {
        let p = MemFs::normalize(path);
        if let Some(a) = self.attrs.get_mut(&p) {
            if !a.writable {
                return Err(Errno::Perm);
            }
            a.value = data.to_vec();
            return Ok(());
        }
        if let Some((grp, leaf)) = p.rsplit_once('/')
            && let Some(g) = self.config_groups.get_mut(grp)
        {
            g.insert(leaf.to_string(), data.to_vec());
            return Ok(());
        }
        Err(Errno::NoEnt)
    }

    /// `ConfigFS` userspace `mkdir /sys/kernel/config/<subsys>/<item>` (`Feature #34`).
    pub fn configfs_mkdir(&mut self, path: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(path);
        if !p.starts_with("/sys/kernel/config/") {
            return Err(Errno::Perm);
        }
        if self.config_groups.contains_key(&p) {
            return Err(Errno::Exist);
        }
        let mut attrs = BTreeMap::new();
        if p.starts_with("/sys/kernel/config/tsm/report") {
            attrs.insert(String::from("provider"), b"ammqr_tsm_v11\n".to_vec());
            attrs.insert(String::from("generation"), b"1\n".to_vec());
        }
        self.config_groups.insert(p, attrs);
        Ok(())
    }

    pub fn configfs_rmdir(&mut self, path: &str) -> Result<(), Errno> {
        let p = MemFs::normalize(path);
        self.config_groups.remove(&p).map(|_| ()).ok_or(Errno::NoEnt)
    }

    /// Registers a hardware device into `/sys/devices`, `/sys/class/<subsys>/<dev>` & emits a kobject `uevent`!
    pub fn register_device(&mut self, subsystem: &str, devname: &str, major: u32, minor: u32) -> String {
        let syspath = format!("/sys/class/{subsystem}/{devname}");
        let dev_str = format!("{major}:{minor}\n");
        let uev = format!(
            "ACTION=add\0DEVPATH={syspath}\0SUBSYSTEM={subsystem}\0DEVNAME={devname}\0MAJOR={major}\0MINOR={minor}\0"
        );
        self.set_attr(&format!("{syspath}/dev"), dev_str.as_bytes(), false);
        self.set_attr(&format!("{syspath}/uevent"), uev.as_bytes(), true);
        self.devices.push(SysDeviceEntry {
            subsystem: subsystem.to_string(),
            devname: devname.to_string(),
            syspath,
            major,
            minor,
        });
        self.uevents.push(uev.clone());
        uev
    }

    pub fn device_count(&self) -> usize {
        self.devices.len()
    }

    pub fn drain_uevents(&mut self) -> Vec<String> {
        core::mem::take(&mut self.uevents)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sysfs_configfs_and_device_model_uevents() {
        let mut tree = SysConfigTree::new();
        assert_eq!(tree.read_sysfs("/sys/kernel/ostype").unwrap(), b"Ammqr\n");
        assert_eq!(tree.write_sysfs("/sys/kernel/ostype", b"x"), Err(Errno::Perm));

        tree.configfs_mkdir("/sys/kernel/config/tsm/report0").unwrap();
        assert_eq!(
            tree.read_sysfs("/sys/kernel/config/tsm/report0/provider").unwrap(),
            b"ammqr_tsm_v11\n"
        );
        tree.write_sysfs("/sys/kernel/config/tsm/report0/inblob", b"nonce_64b").unwrap();
        assert_eq!(
            tree.read_sysfs("/sys/kernel/config/tsm/report0/inblob").unwrap(),
            b"nonce_64b"
        );

        let ev = tree.register_device("drm", "card0", 226, 0);
        assert!(ev.contains("SUBSYSTEM=drm") && ev.contains("MAJOR=226"));
        assert_eq!(tree.read_sysfs("/sys/class/drm/card0/dev").unwrap(), b"226:0\n");
        assert_eq!(tree.drain_uevents().len(), 1);
    }
}
