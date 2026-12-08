// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Kernel Security Stack (`Features #77–#82, #84–#85`, `#![no_std]`, `#![forbid(unsafe_code)]`):
//! - Full **POSIX Credentials** (`ruid/euid/suid/fsuid`, `rgid/egid/sgid/fsgid`, `groups`, `no_new_privs` — `#77, #85`)
//! - **41-Bit Linux Capabilities** (`Permitted`, `Effective`, `Inheritable`, `Bounding`, `Ambient`) + file caps (`#78, #79`)
//! - **Linux `SecureBits`** (`NOROOT`, `NO_SETUID_FIXUP`, `KEEP_CAPS`, `NO_CAP_AMBIENT_RAISE` — `#80`)
//! - Pluggable **`LSM` Hook Framework** + **`Yama` LSM (`ptrace_scope 0..3`)** (`#81, #82`)
//! - Confidential Computing **`TSM` Attestation & Measurement Registers** (`RTMR0..3`, `#84`)

use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::crypto::Sha256;

// =============================================================================
// 1. 41-BIT LINUX CAPABILITIES & SECUREBITS (#78, #79, #80)
// =============================================================================

pub const CAP_CHOWN: u32 = 0;
pub const CAP_DAC_OVERRIDE: u32 = 1;
pub const CAP_FOWNER: u32 = 3;
pub const CAP_KILL: u32 = 5;
pub const CAP_SETGID: u32 = 6;
pub const CAP_SETUID: u32 = 7;
pub const CAP_SETPCAP: u32 = 8;
pub const CAP_NET_BIND_SERVICE: u32 = 10;
pub const CAP_NET_ADMIN: u32 = 12;
pub const CAP_SYS_CHROOT: u32 = 18;
pub const CAP_SYS_PTRACE: u32 = 19;
pub const CAP_SYS_ADMIN: u32 = 21;
pub const CAP_SYS_BOOT: u32 = 22;
pub const CAP_LAST_CAP: u32 = 40;
pub const CAP_FULL_MASK: u64 = (1u64 << (CAP_LAST_CAP + 1)) - 1;

pub const SECBIT_NOROOT: u32 = 1 << 0;
pub const SECBIT_NOROOT_LOCKED: u32 = 1 << 1;
pub const SECBIT_NO_SETUID_FIXUP: u32 = 1 << 2;
pub const SECBIT_KEEP_CAPS: u32 = 1 << 4;
pub const SECBIT_NO_CAP_AMBIENT_RAISE: u32 = 1 << 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapSet {
    pub permitted: u64,
    pub effective: u64,
    pub inheritable: u64,
    pub bounding: u64,
    pub ambient: u64,
}

impl CapSet {
    pub const fn root() -> Self {
        Self {
            permitted: CAP_FULL_MASK,
            effective: CAP_FULL_MASK,
            inheritable: 0,
            bounding: CAP_FULL_MASK,
            ambient: 0,
        }
    }

    pub const fn empty() -> Self {
        Self {
            permitted: 0,
            effective: 0,
            inheritable: 0,
            bounding: CAP_FULL_MASK,
            ambient: 0,
        }
    }

    pub const fn has_effective(&self, cap: u32) -> bool {
        cap <= CAP_LAST_CAP && (self.effective & (1u64 << cap)) != 0
    }

    pub fn drop_bounding(&mut self, cap: u32) -> Result<(), Errno> {
        if cap > CAP_LAST_CAP {
            return Err(Errno::Inval);
        }
        if !self.has_effective(CAP_SETPCAP) {
            return Err(Errno::Perm);
        }
        self.bounding &= !(1u64 << cap);
        Ok(())
    }

    pub fn capset(&mut self, eff: u64, perm: u64, inh: u64) -> Result<(), Errno> {
        let eff = eff & CAP_FULL_MASK;
        let perm = perm & CAP_FULL_MASK;
        let inh = inh & CAP_FULL_MASK;
        if (perm & !self.permitted) != 0 || (eff & !perm) != 0 {
            return Err(Errno::Perm);
        }
        // Linux capabilities(7): adding new bits to `inheritable` requires them in `permitted`
        // (or `CAP_SETPCAP` AND present in `bounding`).
        let added_inh = inh & !self.inheritable;
        if added_inh != 0 {
            if self.has_effective(CAP_SETPCAP) {
                if (added_inh & !(self.permitted | self.bounding)) != 0 {
                    return Err(Errno::Perm);
                }
            } else if (added_inh & !self.permitted) != 0 {
                return Err(Errno::Perm);
            }
        }
        self.permitted = perm;
        self.effective = eff;
        self.inheritable = inh;
        self.ambient &= self.permitted & self.inheritable;
        Ok(())
    }

    pub fn raise_ambient(&mut self, cap: u32, secure_bits: u32) -> Result<(), Errno> {
        if cap > CAP_LAST_CAP {
            return Err(Errno::Inval);
        }
        if (secure_bits & SECBIT_NO_CAP_AMBIENT_RAISE) != 0 {
            return Err(Errno::Perm);
        }
        let bit = 1u64 << cap;
        if (self.permitted & bit) == 0 || (self.inheritable & bit) == 0 {
            return Err(Errno::Perm);
        }
        self.ambient |= bit;
        Ok(())
    }
}

/// Full POSIX process credentials (`ruid/euid/suid/fsuid`, `rgid/egid/sgid/fsgid`, `CapSet`, `SecureBits`).
#[derive(Clone, Debug)]
pub struct Credentials {
    pub ruid: u32,
    pub euid: u32,
    pub suid: u32,
    pub fsuid: u32,
    pub rgid: u32,
    pub egid: u32,
    pub sgid: u32,
    pub fsgid: u32,
    pub groups: BTreeSet<u32>,
    pub caps: CapSet,
    pub secure_bits: u32,
    pub no_new_privs: bool,
    pub dumpable: bool,
}

impl Credentials {
    pub fn root() -> Self {
        Self {
            ruid: 0, euid: 0, suid: 0, fsuid: 0,
            rgid: 0, egid: 0, sgid: 0, fsgid: 0,
            groups: BTreeSet::new(),
            caps: CapSet::root(),
            secure_bits: 0,
            no_new_privs: false,
            dumpable: true,
        }
    }

    pub fn unprivileged(uid: u32, gid: u32) -> Self {
        let mut groups = BTreeSet::new();
        groups.insert(gid);
        Self {
            ruid: uid, euid: uid, suid: uid, fsuid: uid,
            rgid: gid, egid: gid, sgid: gid, fsgid: gid,
            groups,
            caps: CapSet::empty(),
            secure_bits: 0,
            no_new_privs: false,
            dumpable: true,
        }
    }

    pub fn setresuid(&mut self, r: Option<u32>, e: Option<u32>, s: Option<u32>) -> Result<(), Errno> {
        let priv_ok = self.caps.has_effective(CAP_SETUID);
        let allowed = |v: u32| priv_ok || v == self.ruid || v == self.euid || v == self.suid;
        if let Some(v) = r && !allowed(v) { return Err(Errno::Perm); }
        if let Some(v) = e && !allowed(v) { return Err(Errno::Perm); }
        if let Some(v) = s && !allowed(v) { return Err(Errno::Perm); }
        let old_ruid = self.ruid;
        let old_euid = self.euid;
        let old_suid = self.suid;
        if let Some(v) = r { self.ruid = v; }
        if let Some(v) = e { self.euid = v; self.fsuid = v; }
        if let Some(v) = s { self.suid = v; }
        // Linux commoncap: any UID transition drops ambient capabilities unless NO_SETUID_FIXUP.
        if (self.ruid != old_ruid || self.euid != old_euid || self.suid != old_suid)
            && (self.secure_bits & SECBIT_NO_SETUID_FIXUP) == 0
        {
            self.caps.ambient = 0;
        }
        // Drop effective caps when leaving root unless SECBIT_KEEP_CAPS / NO_SETUID_FIXUP!
        if old_euid == 0 && self.euid != 0 && (self.secure_bits & SECBIT_NO_SETUID_FIXUP) == 0 {
            self.caps.effective = 0;
            self.caps.ambient = 0;
            if (self.secure_bits & SECBIT_KEEP_CAPS) == 0 {
                self.caps.permitted = 0;
            }
        }
        Ok(())
    }

    /// Applies Linux `execve` `setuid`/`setgid` & file capability (`security.capability`) elevation!
    /// Strictly blocked when `PR_SET_NO_NEW_PRIVS` is enabled (`Feature #79, #85`) — non-ambient
    /// capabilities are still dropped across `execve` per Linux `capabilities(7)`!
    pub fn apply_execve_file_caps(&mut self, file_uid: u32, is_suid: bool, file_perm_caps: u64, file_eff: bool) {
        if self.no_new_privs {
            let keep = self.caps.ambient & self.caps.bounding;
            self.caps.permitted = keep;
            self.caps.effective = keep;
            return;
        }
        if is_suid {
            if file_uid != self.ruid {
                self.dumpable = false;
                self.caps.ambient = 0; // Ambient caps MUST NOT survive privileged setuid execve!
            }
            self.euid = file_uid;
            self.suid = file_uid;
            self.fsuid = file_uid;
        }
        let gained = (file_perm_caps & self.caps.bounding) | self.caps.ambient;
        if (gained & !self.caps.permitted) != 0 {
            self.dumpable = false;
        }
        if self.euid == 0 && (self.secure_bits & SECBIT_NOROOT) == 0 {
            self.caps.permitted = self.caps.bounding;
            self.caps.effective = self.caps.permitted;
        } else {
            self.caps.permitted = gained;
            self.caps.effective = if file_eff { gained } else { self.caps.ambient };
        }
    }
}

// =============================================================================
// 2. PLUGGABLE `LSM` HOOKS & `Yama` PTRACE SCOPE (`0..3`, #81, #82)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YamaScope {
    Classic = 0,          // Any same-UID process may ptrace
    RestrictedParent = 1, // Only direct ancestor or CAP_SYS_PTRACE
    AdminOnly = 2,        // Only CAP_SYS_PTRACE
    NoAttach = 3,         // Ptrace completely disabled system-wide!
}

#[derive(Clone, Debug)]
pub struct LsmSecurityEngine {
    pub yama_scope: YamaScope,
    pub checks_passed: u64,
    pub checks_denied: u64,
}

impl Default for LsmSecurityEngine {
    fn default() -> Self {
        Self {
            yama_scope: YamaScope::RestrictedParent,
            checks_passed: 0,
            checks_denied: 0,
        }
    }
}

impl LsmSecurityEngine {
    /// LSM `ptrace_access_check` hook combining Capability + Yama LSM policy!
    pub fn check_ptrace(
        &mut self,
        tracer: &Credentials,
        target: &Credentials,
        tracer_is_ancestor: bool,
    ) -> Result<(), Errno> {
        let has_cap = tracer.caps.has_effective(CAP_SYS_PTRACE);
        let same_creds = tracer.euid == target.ruid
            && tracer.euid == target.euid
            && tracer.euid == target.suid
            && tracer.egid == target.rgid
            && tracer.egid == target.egid
            && tracer.egid == target.sgid
            && (target.caps.permitted & !tracer.caps.permitted) == 0;
        let base_ok = has_cap || (same_creds && target.dumpable);
        let yama_ok = match self.yama_scope {
            YamaScope::Classic => base_ok,
            YamaScope::RestrictedParent => has_cap || (base_ok && tracer_is_ancestor),
            YamaScope::AdminOnly => has_cap,
            YamaScope::NoAttach => false,
        };
        if yama_ok {
            self.checks_passed += 1;
            Ok(())
        } else {
            self.checks_denied += 1;
            Err(Errno::Perm)
        }
    }
}

// =============================================================================
// 3. CONFIDENTIAL COMPUTING `TSM` ATTESTATION & RTMRs (`#84`)
// =============================================================================

#[derive(Clone, Debug)]
pub struct TsmAttestation {
    pub provider: &'static str,
    pub rtmr: [[u8; 32]; 4],
    pub generation: u64,
}

impl Default for TsmAttestation {
    fn default() -> Self {
        Self {
            provider: "ammqr_tsm_v11",
            rtmr: [[0u8; 32]; 4],
            generation: 1,
        }
    }
}

impl TsmAttestation {
    /// Extends Runtime Measurement Register `idx` (`RTMR = SHA256(RTMR || measurement)`).
    pub fn extend_mr(&mut self, idx: usize, measurement: &[u8]) -> Result<[u8; 32], Errno> {
        if idx >= 4 {
            return Err(Errno::Inval);
        }
        let mut h = Sha256::new();
        h.update(&self.rtmr[idx]);
        h.update(measurement);
        self.rtmr[idx] = h.finalize();
        self.generation += 1;
        Ok(self.rtmr[idx])
    }

    /// Generates a signed-format TSM attestation report binding a 64-byte user nonce + all 4 RTMRs.
    pub fn generate_report(&self, nonce_inblob: &[u8]) -> Vec<u8> {
        let mut h = Sha256::new();
        h.update(b"AMMQR_TSM_REPORT_V11");
        h.update(nonce_inblob);
        for mr in &self.rtmr {
            h.update(mr);
        }
        let digest = h.finalize();
        let mut out = vec![0u8; 64];
        out[0..16].copy_from_slice(b"AMMQR_TSM_QUOTE1");
        out[16..48].copy_from_slice(&digest);
        out[48..56].copy_from_slice(&self.generation.to_le_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_41bit_caps_no_new_privs_yama_lsm_and_tsm() {
        let mut u = Credentials::unprivileged(1000, 1000);
        // File capability CAP_NET_BIND_SERVICE elevates when no_new_privs is false
        u.apply_execve_file_caps(1000, false, 1u64 << CAP_NET_BIND_SERVICE, true);
        assert!(u.caps.has_effective(CAP_NET_BIND_SERVICE));

        // PR_SET_NO_NEW_PRIVS blocks setuid root elevation!
        let mut locked = Credentials::unprivileged(1000, 1000);
        locked.no_new_privs = true;
        locked.apply_execve_file_caps(0, true, CAP_FULL_MASK, true);
        assert_eq!(locked.euid, 1000);
        assert!(!locked.caps.has_effective(CAP_SYS_ADMIN));

        // Yama RestrictedParent blocks non-ancestor ptrace but allows parent!
        let mut lsm = LsmSecurityEngine::default();
        assert_eq!(lsm.check_ptrace(&u, &locked, false), Err(Errno::Perm));
        assert!(lsm.check_ptrace(&u, &locked, true).is_ok());
        lsm.yama_scope = YamaScope::NoAttach;
        assert_eq!(lsm.check_ptrace(&Credentials::root(), &locked, true), Err(Errno::Perm));

        let mut tsm = TsmAttestation::default();
        let m0 = tsm.extend_mr(0, b"kernel_v11_hash").unwrap();
        assert_ne!(m0, [0u8; 32]);
        let rep = tsm.generate_report(b"challenge_nonce");
        assert!(rep.starts_with(b"AMMQR_TSM_QUOTE1"));
    }

    #[test]
    fn sec_lsm_regression_blocks_unprivileged_ptrace_on_setuid_root_child() {
        let parent = Credentials::unprivileged(1000, 1000);
        let mut child = Credentials::unprivileged(1000, 1000);
        child.apply_execve_file_caps(0, true, 0, false);
        assert!(!child.dumpable);
        let mut lsm = LsmSecurityEngine::default();
        assert_eq!(lsm.check_ptrace(&parent, &child, true), Err(Errno::Perm));
        lsm.yama_scope = YamaScope::Classic;
        assert_eq!(lsm.check_ptrace(&parent, &child, true), Err(Errno::Perm));
    }

    #[test]
    fn capset_inheritable_no_new_privs_drop_and_ambient_clearing() {
        // 1. Unprivileged process CANNOT add arbitrary inheritable caps via capset()
        let mut caps = CapSet::empty();
        assert_eq!(caps.capset(0, 0, 1u64 << CAP_SYS_ADMIN), Err(Errno::Perm));

        // 2. Even with CAP_SETPCAP, inheritable bits outside bounding set MUST fail
        let mut root_caps = CapSet::root();
        root_caps.drop_bounding(CAP_SYS_ADMIN).unwrap();
        root_caps.permitted &= !(1u64 << CAP_SYS_ADMIN);
        root_caps.effective &= !(1u64 << CAP_SYS_ADMIN);
        assert_eq!(
            root_caps.capset(root_caps.effective, root_caps.permitted, 1u64 << CAP_SYS_ADMIN),
            Err(Errno::Perm)
        );

        // 3. Under no_new_privs, execve MUST drop non-ambient capabilities instead of leaking them
        let mut nnp = Credentials::unprivileged(1000, 1000);
        nnp.caps.permitted = (1u64 << CAP_NET_BIND_SERVICE) | (1u64 << CAP_NET_ADMIN);
        nnp.caps.effective = nnp.caps.permitted;
        nnp.caps.inheritable = 1u64 << CAP_NET_BIND_SERVICE;
        nnp.caps.raise_ambient(CAP_NET_BIND_SERVICE, nnp.secure_bits).unwrap();
        nnp.no_new_privs = true;
        nnp.apply_execve_file_caps(0, true, CAP_FULL_MASK, true);
        assert_eq!(nnp.euid, 1000);
        assert!(nnp.caps.has_effective(CAP_NET_BIND_SERVICE));
        assert!(!nnp.caps.has_effective(CAP_NET_ADMIN));

        // 4. setresuid / setuid execve MUST clear ambient caps
        let mut su = Credentials::root();
        su.caps.inheritable = 1u64 << CAP_NET_BIND_SERVICE;
        su.caps.raise_ambient(CAP_NET_BIND_SERVICE, su.secure_bits).unwrap();
        su.setresuid(Some(1000), Some(1000), Some(1000)).unwrap();
        assert_eq!(su.caps.ambient, 0);
    }
}
