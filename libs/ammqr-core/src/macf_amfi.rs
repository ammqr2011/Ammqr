// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Mandatory Access Control Framework (`security/mac_framework.c`)**,
//! **Seatbelt Sandbox Profiles**, and **AMFI Per-Page Code Signing & Entitlements**
//! (`#![no_std]`, `#![forbid(unsafe_code)]`).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::crypto::Sha256;

/// Code-signing enforcement flags matching XNU `cs_blobs.h`.
pub const CS_VALID: u32 = 0x0001;
pub const CS_HARD: u32 = 0x0100;
pub const CS_KILL: u32 = 0x0200;
pub const CS_RESTRICT: u32 = 0x0800;
pub const CS_ENFORCEMENT: u32 = 0x1000;

#[derive(Clone, Debug)]
pub struct SeatbeltProfile {
    pub profile_name: String,
    pub allow_read_prefixes: Vec<String>,
    pub allow_write_prefixes: Vec<String>,
    pub allow_network: bool,
    pub allow_ipc_services: BTreeSet<String>,
    pub allow_ptrace: bool,
    pub allow_jit: bool,
    pub entitlements: BTreeSet<String>,
}

impl SeatbeltProfile {
    pub fn unrestricted() -> Self {
        Self {
            profile_name: String::from("platform-root"),
            allow_read_prefixes: alloc::vec![String::from("/")],
            allow_write_prefixes: alloc::vec![String::from("/")],
            allow_network: true,
            allow_ipc_services: BTreeSet::new(),
            allow_ptrace: true,
            allow_jit: true,
            entitlements: BTreeSet::new(),
        }
    }

    pub fn strict_app_sandbox(app_name: &str, app_data_prefix: &str, allow_net: bool) -> Self {
        Self {
            profile_name: String::from(app_name),
            allow_read_prefixes: alloc::vec![
                String::from("/System/Library"),
                String::from("/usr/lib"),
                String::from(app_data_prefix),
                String::from("/tmp"),
            ],
            allow_write_prefixes: alloc::vec![String::from(app_data_prefix), String::from("/tmp")],
            allow_network: allow_net,
            allow_ipc_services: BTreeSet::new(),
            allow_ptrace: false,
            allow_jit: false,
            entitlements: BTreeSet::new(),
        }
    }

    fn path_allowed(prefixes: &[String], path: &str) -> bool {
        prefixes.iter().any(|p| p == "/" || path == p.as_str() || path.starts_with(p.as_str()))
    }
}

/// AMFI Code Directory storing per-4K-page SHA-256 hashes + Entitlements for an executable image.
#[derive(Clone, Debug)]
pub struct CodeDirectory {
    pub image_id: u64,
    pub team_id: String,
    pub cs_flags: u32,
    pub page_hashes: Vec<[u8; 32]>,
    pub entitlements: BTreeSet<String>,
    pub cd_hash: [u8; 32],
}

impl CodeDirectory {
    /// Signs an executable image buffer into 4 KiB page SHA-256 slots + canonical `cd_hash`.
    pub fn sign_image(image_id: u64, team_id: &str, image: &[u8], entitlements: &[&str]) -> Self {
        let mut page_hashes = Vec::new();
        let mut hash_concat = Vec::new();
        for chunk in image.chunks(4096) {
            let h = Sha256::digest(chunk);
            page_hashes.push(h);
            hash_concat.extend_from_slice(&h);
        }
        let cd_hash = Sha256::digest(&hash_concat);
        let mut ents = BTreeSet::new();
        for &e in entitlements {
            ents.insert(String::from(e));
        }
        Self {
            image_id,
            team_id: String::from(team_id),
            cs_flags: CS_VALID | CS_HARD | CS_KILL | CS_ENFORCEMENT,
            page_hashes,
            entitlements: ents,
            cd_hash,
        }
    }

    /// XNU `cs_validate_page` per-page signature check performed right on executable `#PF` page-in!
    pub fn verify_page(&self, page_index: usize, page_bytes: &[u8]) -> Result<(), Errno> {
        let expected = self.page_hashes.get(page_index).ok_or(Errno::IntegrityFailed)?;
        let actual = Sha256::digest(page_bytes);
        if &actual == expected {
            Ok(())
        } else {
            Err(Errno::IntegrityFailed)
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MacfStats {
    pub checks_passed: u64,
    pub checks_denied: u64,
    pub amfi_pages_verified: u64,
    pub amfi_tamper_kills: u64,
}

/// Kernel Mandatory Access Control Framework (`MACF`) + Seatbelt + AMFI policy gate.
#[derive(Clone, Debug, Default)]
pub struct MacfEngine {
    profiles: BTreeMap<u32, SeatbeltProfile>,
    code_dirs: BTreeMap<u32, CodeDirectory>,
    checks_passed: u64,
    checks_denied: u64,
    amfi_pages_verified: u64,
    amfi_tamper_kills: u64,
}

impl MacfEngine {
    pub const fn new() -> Self {
        Self {
            profiles: BTreeMap::new(),
            code_dirs: BTreeMap::new(),
            checks_passed: 0,
            checks_denied: 0,
            amfi_pages_verified: 0,
            amfi_tamper_kills: 0,
        }
    }

    pub fn bind_profile(&mut self, pid: u32, profile: SeatbeltProfile) {
        self.profiles.insert(pid, profile);
    }

    pub fn bind_code_directory(&mut self, pid: u32, cd: CodeDirectory) {
        self.code_dirs.insert(pid, cd);
    }

    pub fn check_vnode_open(&mut self, pid: u32, path: &str, write: bool) -> Result<(), Errno> {
        let Some(prof) = self.profiles.get(&pid) else {
            self.checks_passed += 1;
            return Ok(());
        };
        let ok = if write {
            SeatbeltProfile::path_allowed(&prof.allow_write_prefixes, path)
        } else {
            SeatbeltProfile::path_allowed(&prof.allow_read_prefixes, path)
        };
        if ok {
            self.checks_passed += 1;
            Ok(())
        } else {
            self.checks_denied += 1;
            Err(Errno::Perm)
        }
    }

    pub fn check_socket_connect(&mut self, pid: u32) -> Result<(), Errno> {
        let Some(prof) = self.profiles.get(&pid) else {
            self.checks_passed += 1;
            return Ok(());
        };
        if prof.allow_network {
            self.checks_passed += 1;
            Ok(())
        } else {
            self.checks_denied += 1;
            Err(Errno::Perm)
        }
    }

    pub fn check_entitlement(&mut self, pid: u32, entitlement: &str) -> Result<(), Errno> {
        let has_cd = self
            .code_dirs
            .get(&pid)
            .is_some_and(|cd| cd.entitlements.contains(entitlement));
        let has_prof = self
            .profiles
            .get(&pid)
            .is_some_and(|p| p.entitlements.contains(entitlement));
        if has_cd || has_prof {
            self.checks_passed += 1;
            Ok(())
        } else {
            self.checks_denied += 1;
            Err(Errno::Perm)
        }
    }

    /// AMFI page-in validation (`cs_validate_page`): rejects tampered executable pages with `CS_KILL`!
    pub fn amfi_verify_exec_page(
        &mut self,
        pid: u32,
        page_index: usize,
        page_bytes: &[u8],
    ) -> Result<(), Errno> {
        let Some(cd) = self.code_dirs.get_mut(&pid) else {
            return Ok(());
        };
        match cd.verify_page(page_index, page_bytes) {
            Ok(()) => {
                self.amfi_pages_verified += 1;
                Ok(())
            }
            Err(e) => {
                cd.cs_flags &= !CS_VALID;
                self.amfi_tamper_kills += 1;
                self.checks_denied += 1;
                Err(e)
            }
        }
    }

    pub fn stats(&self) -> MacfStats {
        MacfStats {
            checks_passed: self.checks_passed,
            checks_denied: self.checks_denied,
            amfi_pages_verified: self.amfi_pages_verified,
            amfi_tamper_kills: self.amfi_tamper_kills,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seatbelt_macf_and_amfi_per_page_tamper_kill() {
        let mut macf = MacfEngine::new();
        let prof = SeatbeltProfile::strict_app_sandbox("notes-app", "/Users/ammar/Notes", false);
        macf.bind_profile(42, prof);

        assert!(macf.check_vnode_open(42, "/Users/ammar/Notes/todo.md", true).is_ok());
        assert_eq!(macf.check_vnode_open(42, "/etc/shadow.aq", false), Err(Errno::Perm));
        assert_eq!(macf.check_socket_connect(42), Err(Errno::Perm));

        let mut img = alloc::vec![0x90u8; 8192];
        img[0..8].copy_from_slice(b"ELF_CODE");
        let cd = CodeDirectory::sign_image(1, "AMMQR_PLATFORM", &img, &["com.ammqr.jit"]);
        macf.bind_code_directory(42, cd);

        assert!(macf.check_entitlement(42, "com.ammqr.jit").is_ok());
        assert_eq!(macf.check_entitlement(42, "com.ammqr.root-raw-disk"), Err(Errno::Perm));
        assert!(macf.amfi_verify_exec_page(42, 0, &img[0..4096]).is_ok());

        // Single-bit tamper in executable page 1 MUST fail AMFI check!
        let mut tampered = img[4096..8192].to_vec();
        tampered[17] ^= 0x01;
        assert_eq!(macf.amfi_verify_exec_page(42, 1, &tampered), Err(Errno::IntegrityFailed));
        assert_eq!(macf.stats().amfi_tamper_kills, 1);
    }
}
