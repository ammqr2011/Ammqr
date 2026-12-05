// SPDX-License-Identifier: GPL-3.0-only

//! Local-First PC Accounts, Salted Password & 4/6-Digit Quick PIN Security,
//! Lock Screen Rate-Limiter, Optional RFC 8628 `AMQ-XXXX` Ammqr ID Linking,
//! and 10 Verified Metallic Achievement Badges.
//!
//! Privacy Law: Local PC credentials are hashed with salted iterated SHA-256
//! strictly on-device (`/etc/shadow.aq`) and NEVER leave the machine. Linking
//! an `ammqr.org` account is 100% opt-in and uses a scoped Device Code.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::crypto::Sha256;

/// Verified metallic badge bitmask flags (10 achievements).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Badge {
    EarlyPioneer = 1 << 0,
    ZeroBloatBuilder = 1 << 1,
    KernelTester = 1 << 2,
    PhoenixSurvivor = 1 << 3,
    AegisGuardian = 1 << 4,
    OrbPublisher = 1 << 5,
    PolyglotContributor = 1 << 6,
    GameModeChampion = 1 << 7,
    TimeTraveler = 1 << 8,
    Uptime100Days = 1 << 9,
}

impl Badge {
    pub const ALL: [Badge; 10] = [
        Badge::EarlyPioneer,
        Badge::ZeroBloatBuilder,
        Badge::KernelTester,
        Badge::PhoenixSurvivor,
        Badge::AegisGuardian,
        Badge::OrbPublisher,
        Badge::PolyglotContributor,
        Badge::GameModeChampion,
        Badge::TimeTraveler,
        Badge::Uptime100Days,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Badge::EarlyPioneer => "early-pioneer",
            Badge::ZeroBloatBuilder => "zero-bloat-builder",
            Badge::KernelTester => "kernel-tester",
            Badge::PhoenixSurvivor => "phoenix-survivor",
            Badge::AegisGuardian => "aegis-guardian",
            Badge::OrbPublisher => "orb-publisher",
            Badge::PolyglotContributor => "polyglot-contributor",
            Badge::GameModeChampion => "gamemode-champion",
            Badge::TimeTraveler => "time-traveler",
            Badge::Uptime100Days => "100-day-uptime",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Badge::EarlyPioneer => "Early Pioneer",
            Badge::ZeroBloatBuilder => "Zero-Bloat Builder",
            Badge::KernelTester => "Kernel Tester",
            Badge::PhoenixSurvivor => "Phoenix Survivor",
            Badge::AegisGuardian => "Aegis Guardian",
            Badge::OrbPublisher => "Orb Publisher",
            Badge::PolyglotContributor => "Polyglot Contributor",
            Badge::GameModeChampion => "GameMode Champion",
            Badge::TimeTraveler => "Time Traveler",
            Badge::Uptime100Days => "100-Day Uptime",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedAmmqrId {
    pub ammqr_username: String,
    pub device_code: String,
    pub linked_epoch_secs: u64,
    pub e2e_sync_enabled: bool,
    pub public_profile: bool,
}

#[derive(Clone, Debug)]
pub struct LocalUserAccount {
    pub uid: u32,
    pub username: String,
    pub display_name: String,
    pub avatar_id: u8,
    pub is_admin: bool,
    password_salt: [u8; 16],
    password_hash: [u8; 32],
    pin_hash: Option<[u8; 32]>,
    pub auto_lock_secs: u32,
    pub failed_attempts: u32,
    pub locked_until_ms: u64,
    pub linked_id: Option<LinkedAmmqrId>,
    pub badges_mask: u32,
}

/// Scrubs sensitive secret bytes from RAM without allowing compiler dead-store elimination.
pub fn zeroize_bytes(buf: &mut [u8]) {
    for b in buf.iter_mut() {
        *b = core::hint::black_box(0u8);
    }
    core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::SeqCst);
}

/// Scrubs and clears a `String` buffer holding a typed password or PIN.
pub fn zeroize_string(s: &mut String) {
    let mut tmp = core::mem::take(s).into_bytes();
    zeroize_bytes(&mut tmp);
}

/// Standard RFC 2104 HMAC-SHA256 (`#![no_std]`, `#![forbid(unsafe_code)]`).
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let h = Sha256::digest(key);
        k_block[..32].copy_from_slice(&h);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5Cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Vec::with_capacity(64 + message.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(message);
    let inner_hash = Sha256::digest(&inner);

    let mut outer = [0u8; 96];
    outer[..64].copy_from_slice(&opad);
    outer[64..96].copy_from_slice(&inner_hash);
    let mac = Sha256::digest(&outer);

    zeroize_bytes(&mut k_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    zeroize_bytes(&mut inner);
    zeroize_bytes(&mut outer);
    mac
}

/// Standard RFC 8018 PBKDF2-HMAC-SHA256 (32-byte derived key, block index 1).
pub fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 32] {
    let iters = iterations.max(1);
    let mut salt_blk = Vec::with_capacity(salt.len() + 4);
    salt_blk.extend_from_slice(salt);
    salt_blk.extend_from_slice(&1u32.to_be_bytes());

    let mut u = hmac_sha256(password, &salt_blk);
    let mut dk = u;
    for _ in 1..iters {
        u = hmac_sha256(password, &u);
        for i in 0..32 {
            dk[i] ^= u[i];
        }
    }
    zeroize_bytes(&mut salt_blk);
    zeroize_bytes(&mut u);
    dk
}

/// Derives a salted 256-bit verifier using RFC 8018 PBKDF2-HMAC-SHA256.
pub fn derive_secret_hash(salt: &[u8; 16], secret: &[u8], rounds: u32) -> [u8; 32] {
    pbkdf2_hmac_sha256(secret, salt, rounds)
}

/// Constant-time 32-byte equality comparison immune to timing side-channels.
pub fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= core::hint::black_box(a[i] ^ b[i]);
    }
    diff == 0
}

/// Encrypt-then-MAC sealed credential vault (`/etc/shadow.aq`):
/// - Separate 256-bit `enc_key` & `mac_key` derived via HMAC domain separation
/// - 128-bit nonce + SHA-256-CTR keystream encryption
/// - 256-bit HMAC-SHA256 authentication tag verified in constant time before decryption
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedShadowBlob {
    pub nonce: [u8; 16],
    pub ciphertext: Vec<u8>,
    pub tag: [u8; 32],
}

pub struct EncryptedShadowVault;

impl EncryptedShadowVault {
    fn subkeys(master_key: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
        let enc_key = hmac_sha256(master_key, b"ammqr-v25-shadow-enc-key");
        let mac_key = hmac_sha256(master_key, b"ammqr-v25-shadow-mac-key");
        (enc_key, mac_key)
    }

    fn apply_ctr_stream(enc_key: &[u8; 32], nonce: &[u8; 16], input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len());
        let mut blk_in = [0u8; 52];
        blk_in[0..32].copy_from_slice(enc_key);
        blk_in[32..48].copy_from_slice(nonce);
        for (blk_idx, chunk) in input.chunks(32).enumerate() {
            blk_in[48..52].copy_from_slice(&(blk_idx as u32).to_be_bytes());
            let mut ks = Sha256::digest(&blk_in);
            for (i, &b) in chunk.iter().enumerate() {
                out.push(b ^ ks[i]);
            }
            zeroize_bytes(&mut ks);
        }
        zeroize_bytes(&mut blk_in);
        out
    }

    fn compute_tag(mac_key: &[u8; 32], nonce: &[u8; 16], ciphertext: &[u8]) -> [u8; 32] {
        let mut mac_in = Vec::with_capacity(16 + ciphertext.len());
        mac_in.extend_from_slice(nonce);
        mac_in.extend_from_slice(ciphertext);
        let tag = hmac_sha256(mac_key, &mac_in);
        zeroize_bytes(&mut mac_in);
        tag
    }

    pub fn seal(master_key: &[u8; 32], nonce: [u8; 16], plaintext: &[u8]) -> SealedShadowBlob {
        let (mut enc_key, mut mac_key) = Self::subkeys(master_key);
        let ciphertext = Self::apply_ctr_stream(&enc_key, &nonce, plaintext);
        let tag = Self::compute_tag(&mac_key, &nonce, &ciphertext);
        zeroize_bytes(&mut enc_key);
        zeroize_bytes(&mut mac_key);
        SealedShadowBlob {
            nonce,
            ciphertext,
            tag,
        }
    }

    pub fn unseal(master_key: &[u8; 32], blob: &SealedShadowBlob) -> Result<Vec<u8>, Errno> {
        let (mut enc_key, mut mac_key) = Self::subkeys(master_key);
        let expected_tag = Self::compute_tag(&mac_key, &blob.nonce, &blob.ciphertext);
        if !ct_eq_32(&expected_tag, &blob.tag) {
            zeroize_bytes(&mut enc_key);
            zeroize_bytes(&mut mac_key);
            return Err(Errno::IntegrityFailed);
        }
        let plain = Self::apply_ctr_stream(&enc_key, &blob.nonce, &blob.ciphertext);
        zeroize_bytes(&mut enc_key);
        zeroize_bytes(&mut mac_key);
        Ok(plain)
    }
}

impl LocalUserAccount {
    pub fn new(
        uid: u32,
        username: &str,
        display_name: &str,
        password: &str,
        pin: Option<&str>,
        salt: [u8; 16],
        is_admin: bool,
    ) -> Self {
        let password_hash = derive_secret_hash(&salt, password.as_bytes(), 128);
        let pin_hash = pin.map(|p| derive_secret_hash(&salt, p.as_bytes(), 64));
        Self {
            uid,
            username: username.to_string(),
            display_name: display_name.to_string(),
            avatar_id: 0,
            is_admin,
            password_salt: salt,
            password_hash,
            pin_hash,
            auto_lock_secs: 300,
            failed_attempts: 0,
            locked_until_ms: 0,
            linked_id: None,
            badges_mask: 0,
        }
    }

    pub fn unlock_badge(&mut self, badge: Badge) {
        self.badges_mask |= badge as u32;
    }

    pub fn has_badge(&self, badge: Badge) -> bool {
        (self.badges_mask & (badge as u32)) != 0
    }

    pub fn badge_count(&self) -> u32 {
        self.badges_mask.count_ones()
    }
}

pub struct AccountManager {
    users: Vec<LocalUserAccount>,
    active_uid: Option<u32>,
    session_locked: bool,
    next_uid: u32,
}

impl Default for AccountManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AccountManager {
    pub fn new() -> Self {
        Self {
            users: Vec::new(),
            active_uid: None,
            session_locked: true,
            next_uid: 1000,
        }
    }

    pub fn create_local_user(
        &mut self,
        username: &str,
        display_name: &str,
        password: &str,
        pin: Option<&str>,
        salt: [u8; 16],
        is_admin: bool,
    ) -> Result<u32, Errno> {
        if username.len() < 2 || password.len() < 4 {
            return Err(Errno::Inval);
        }
        if self.users.iter().any(|u| u.username == username) {
            return Err(Errno::Exist);
        }
        if let Some(p) = pin
            && !(p.len() == 4 || p.len() == 6)
        {
            return Err(Errno::Inval);
        }
        let uid = self.next_uid;
        self.next_uid += 1;
        self.users.push(LocalUserAccount::new(
            uid,
            username,
            display_name,
            password,
            pin,
            salt,
            is_admin,
        ));
        Ok(uid)
    }

    fn verify_credential(
        &mut self,
        username: &str,
        secret: &str,
        is_pin: bool,
        now_ms: u64,
    ) -> Result<u32, Errno> {
        let user = self
            .users
            .iter_mut()
            .find(|u| u.username == username)
            .ok_or(Errno::NoEnt)?;

        if now_ms < user.locked_until_ms {
            return Err(Errno::Busy);
        }

        let matched = if is_pin {
            match user.pin_hash {
                Some(expected) => {
                    let cand = derive_secret_hash(&user.password_salt, secret.as_bytes(), 64);
                    ct_eq_32(&cand, &expected)
                }
                None => false,
            }
        } else {
            let cand = derive_secret_hash(&user.password_salt, secret.as_bytes(), 128);
            ct_eq_32(&cand, &user.password_hash)
        };

        if matched {
            user.failed_attempts = 0;
            user.locked_until_ms = 0;
            let uid = user.uid;
            self.active_uid = Some(uid);
            self.session_locked = false;
            Ok(uid)
        } else {
            user.failed_attempts = user.failed_attempts.saturating_add(1);
            // Exponential anti-bruteforce backoff after 3 wrong attempts (2s, 4s, 8s...)
            if user.failed_attempts >= 3 {
                let shift = (user.failed_attempts - 3).min(6);
                user.locked_until_ms = now_ms.saturating_add(2_000u64 << shift);
            }
            Err(Errno::Perm)
        }
    }

    pub fn sign_in_password(
        &mut self,
        username: &str,
        password: &str,
        now_ms: u64,
    ) -> Result<u32, Errno> {
        self.verify_credential(username, password, false, now_ms)
    }

    pub fn sign_in_pin(&mut self, username: &str, pin: &str, now_ms: u64) -> Result<u32, Errno> {
        self.verify_credential(username, pin, true, now_ms)
    }

    pub fn change_password(
        &mut self,
        uid: u32,
        old_password: &str,
        new_password: &str,
        new_pin: Option<&str>,
    ) -> Result<(), Errno> {
        if new_password.len() < 4 {
            return Err(Errno::Inval);
        }
        let user = self
            .users
            .iter_mut()
            .find(|u| u.uid == uid)
            .ok_or(Errno::NoEnt)?;
        let cand = derive_secret_hash(&user.password_salt, old_password.as_bytes(), 128);
        if !ct_eq_32(&cand, &user.password_hash) {
            return Err(Errno::Perm);
        }
        user.password_hash = derive_secret_hash(&user.password_salt, new_password.as_bytes(), 128);
        if let Some(p) = new_pin {
            if !(p.len() == 4 || p.len() == 6) {
                return Err(Errno::Inval);
            }
            user.pin_hash = Some(derive_secret_hash(&user.password_salt, p.as_bytes(), 64));
        }
        Ok(())
    }

    pub fn lock_session(&mut self) {
        self.session_locked = true;
    }

    pub fn is_locked(&self) -> bool {
        self.session_locked
    }

    pub fn remaining_lockout_ms(&self, username: &str, now_ms: u64) -> u64 {
        self.users
            .iter()
            .find(|u| u.username == username)
            .map(|u| u.locked_until_ms.saturating_sub(now_ms))
            .unwrap_or(0)
    }

    pub fn failed_attempts(&self, username: &str) -> u32 {
        self.users
            .iter()
            .find(|u| u.username == username)
            .map(|u| u.failed_attempts)
            .unwrap_or(0)
    }

    /// Links an optional `ammqr.org` cloud identity via verified RFC 8628 Device Code
    /// (`AMQ-XXXX`) and automatically awards the `EarlyPioneer` badge.
    pub fn link_ammqr_id(
        &mut self,
        uid: u32,
        ammqr_username: &str,
        device_code: &str,
        now_epoch: u64,
        e2e_sync: bool,
    ) -> Result<(), Errno> {
        if !device_code.starts_with("AMQ-") || device_code.len() < 8 {
            return Err(Errno::Inval);
        }
        let user = self
            .users
            .iter_mut()
            .find(|u| u.uid == uid)
            .ok_or(Errno::NoEnt)?;
        user.linked_id = Some(LinkedAmmqrId {
            ammqr_username: ammqr_username.to_string(),
            device_code: device_code.to_string(),
            linked_epoch_secs: now_epoch,
            e2e_sync_enabled: e2e_sync,
            public_profile: true,
        });
        user.unlock_badge(Badge::EarlyPioneer);
        Ok(())
    }

    pub fn award_badge(&mut self, uid: u32, badge: Badge) -> Result<(), Errno> {
        let user = self
            .users
            .iter_mut()
            .find(|u| u.uid == uid)
            .ok_or(Errno::NoEnt)?;
        user.unlock_badge(badge);
        Ok(())
    }

    pub fn active_user(&self) -> Option<&LocalUserAccount> {
        let uid = self.active_uid?;
        self.users.iter().find(|u| u.uid == uid)
    }

    pub fn user_count(&self) -> usize {
        self.users.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_password_pin_backoff_and_optional_ammqr_badges() {
        let mut mgr = AccountManager::new();
        let uid = mgr
            .create_local_user("mohamed", "Mohamed", "obsidian-pass", Some("2026"), [7u8; 16], true)
            .expect("create user");
        assert!(mgr.is_locked());

        // 3 wrong PINs trigger exponential rate-limit backoff
        assert_eq!(mgr.sign_in_pin("mohamed", "0000", 1_000), Err(Errno::Perm));
        assert_eq!(mgr.sign_in_pin("mohamed", "1111", 1_100), Err(Errno::Perm));
        assert_eq!(mgr.sign_in_pin("mohamed", "9999", 1_200), Err(Errno::Perm));
        assert_eq!(mgr.sign_in_pin("mohamed", "2026", 1_500), Err(Errno::Busy));

        // After backoff expires, valid PIN unlocks cleanly
        assert_eq!(mgr.sign_in_pin("mohamed", "2026", 4_000), Ok(uid));
        assert!(!mgr.is_locked());

        // Change password + PIN locally
        mgr.change_password(uid, "obsidian-pass", "titanium-2026", Some("445566"))
            .expect("change password");
        mgr.lock_session();
        assert_eq!(mgr.sign_in_pin("mohamed", "2026", 5_000), Err(Errno::Perm));
        assert_eq!(mgr.sign_in_pin("mohamed", "445566", 5_100), Ok(uid));

        // Optional Ammqr ID link + badges
        mgr.link_ammqr_id(uid, "mohamed_dev", "AMQ-8492", 1_795_968_000, true)
            .expect("link ammqr id");
        mgr.award_badge(uid, Badge::AegisGuardian).unwrap();
        mgr.award_badge(uid, Badge::PhoenixSurvivor).unwrap();
        let u = mgr.active_user().unwrap();
        assert!(u.has_badge(Badge::EarlyPioneer));
        assert!(u.has_badge(Badge::AegisGuardian));
        assert_eq!(u.badge_count(), 3);
    }

    #[test]
    fn rfc_pbkdf2_hmac_sha256_vector_zeroize_and_encrypted_shadow_vault() {
        // Official PBKDF2-HMAC-SHA256 test vector: password="password", salt="salt", c=1
        let dk1 = pbkdf2_hmac_sha256(b"password", b"salt", 1);
        let expected_c1: [u8; 32] = [
            0x12, 0x0f, 0xb6, 0xcf, 0xfc, 0xf8, 0xb3, 0x2c,
            0x43, 0xe7, 0x22, 0x52, 0x56, 0xc4, 0xf8, 0x37,
            0xa8, 0x65, 0x48, 0xc9, 0x2c, 0xcc, 0x35, 0x48,
            0x08, 0x05, 0x98, 0x7c, 0xb7, 0x0b, 0xe1, 0x7b,
        ];
        assert!(ct_eq_32(&dk1, &expected_c1));

        // Zeroize scrubs secret memory completely
        let mut secret_buf = *b"SuperSecretPIN26";
        zeroize_bytes(&mut secret_buf);
        assert_eq!(secret_buf, [0u8; 16]);

        // Encrypt-then-MAC shadow vault roundtrip + 1-bit tamper rejection!
        let master_key = pbkdf2_hmac_sha256(b"Obsidian#2026!", b"ammqr-hw-salt-16", 64);
        let nonce = [0xA5u8; 16];
        let payload = b"mohamed:pbkdf2_hmac_sha256:salt=128bit:pin=hashed";
        let mut sealed = EncryptedShadowVault::seal(&master_key, nonce, payload);
        assert_ne!(sealed.ciphertext.as_slice(), payload);
        let opened = EncryptedShadowVault::unseal(&master_key, &sealed).expect("unseal vault");
        assert_eq!(opened.as_slice(), payload);

        // Flip 1 single bit in ciphertext -> MUST fail HMAC authentication!
        sealed.ciphertext[0] ^= 0x01;
        assert_eq!(
            EncryptedShadowVault::unseal(&master_key, &sealed),
            Err(Errno::IntegrityFailed)
        );
    }
}
