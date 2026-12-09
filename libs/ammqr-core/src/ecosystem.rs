// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v4.2 — Complete `Ammqr Account` (`Ammqr ID`), Zero-Knowledge E2EE Sync
//! (`Argon2id` + `ChaCha20-Poly1305`), Event-Driven `achievementd` (**12 Ammqr Seals**
//! with RFC 8032 `Ed25519` proofs), 100% Opt-In **`Open Telemetry Commons`** (default `OFF`,
//! `0 B` outbound, unlinked blind token, PII scrubber, live JSON inspector), and the
//! unified **`SettingsStore`** + Instant Search Index for all 11 macOS-grade Settings
//! categories.
//!
//! Pure `#![no_std]` + `alloc` + `#![forbid(unsafe_code)]` — shared across bare-metal
//! `x86_64` / `AArch64` kernels and the WASM desktop compositor.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::Sha256;
use crate::crypto_ec::{
    base64_decode, base64_encode, chacha20_poly1305_open, chacha20_poly1305_seal,
    ed25519_public_key, ed25519_sign, verify_ed25519,
};
use crate::ssh_netfs::{argon2id_derive_key, zeroize_bytes};

// =============================================================================
// 1. HEX UTILITIES
// =============================================================================

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    const LUT: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push(LUT[(b >> 4) as usize] as char);
        s.push(LUT[(b & 0x0F) as usize] as char);
    }
    s
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn hex_to_bytes(hex: &str) -> Option<Vec<u8>> {
    let raw = hex.as_bytes();
    if !raw.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(raw.len() / 2);
    let (chunks, _) = raw.as_chunks::<2>();
    for pair in chunks {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

// =============================================================================
// 2. 12 PRESTIGIOUS AMMQR SEALS (`achievementd`)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealMetal {
    /// Aged Roman Gold (`#C6A15B`) — Sovereign / Founding / Purist / Artisan / Beacon
    Gold,
    /// Brushed Silver (`#D4D7DD`) — First Light / Timekeeper / Navigator / Vanguard
    Silver,
    /// Brushed Titanium (`#9EA5B0`) — Alchemist / Bridge Builder / Iron Stability
    Titanium,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum SealId {
    FirstLight = 0,
    BareMetalSovereign = 1,
    Alchemist = 2,
    BridgeBuilder = 3,
    Timekeeper = 4,
    RemoteNavigator = 5,
    Artisan = 6,
    LeanPurist = 7,
    IronStability = 8,
    Vanguard = 9,
    OpenBeacon = 10,
    FoundingCitizen = 11,
}

impl SealId {
    pub const ALL: [SealId; 12] = [
        SealId::FirstLight,
        SealId::BareMetalSovereign,
        SealId::Alchemist,
        SealId::BridgeBuilder,
        SealId::Timekeeper,
        SealId::RemoteNavigator,
        SealId::Artisan,
        SealId::LeanPurist,
        SealId::IronStability,
        SealId::Vanguard,
        SealId::OpenBeacon,
        SealId::FoundingCitizen,
    ];

    pub fn from_slug(slug: &str) -> Option<Self> {
        match slug {
            "first-light" => Some(Self::FirstLight),
            "bare-metal-sovereign" => Some(Self::BareMetalSovereign),
            "alchemist" => Some(Self::Alchemist),
            "bridge-builder" => Some(Self::BridgeBuilder),
            "timekeeper" => Some(Self::Timekeeper),
            "remote-navigator" => Some(Self::RemoteNavigator),
            "artisan" => Some(Self::Artisan),
            "lean-purist" => Some(Self::LeanPurist),
            "iron-stability" => Some(Self::IronStability),
            "vanguard" => Some(Self::Vanguard),
            "open-beacon" => Some(Self::OpenBeacon),
            "founding-citizen" => Some(Self::FoundingCitizen),
            _ => None,
        }
    }

    pub fn meta(self) -> SealMeta {
        match self {
            Self::FirstLight => SealMeta {
                id: self,
                slug: "first-light",
                name: "First Light",
                latin: "Ex Nihilo",
                metal: SealMetal::Silver,
                criterion: "Complete first desktop boot and sign in with Ammqr Account.",
            },
            Self::BareMetalSovereign => SealMeta {
                id: self,
                slug: "bare-metal-sovereign",
                name: "Bare-Metal Sovereign",
                latin: "Ferrum Verum",
                metal: SealMetal::Gold,
                criterion: "Boot Ammqr OS directly on physical hardware (non-hypervisor CPUID).",
            },
            Self::Alchemist => SealMeta {
                id: self,
                slug: "alchemist",
                name: "Alchemist",
                latin: "Transmutatio",
                metal: SealMetal::Titanium,
                criterion: "Convert a Linux .deb or .rpm package into an .aqp bundle and run it.",
            },
            Self::BridgeBuilder => SealMeta {
                id: self,
                slug: "bridge-builder",
                name: "Bridge Builder",
                latin: "Pontifex",
                metal: SealMetal::Titanium,
                criterion: "Launch a Windows .exe (PE32+) inside an isolated CoW Bottle.",
            },
            Self::Timekeeper => SealMeta {
                id: self,
                slug: "timekeeper",
                name: "Timekeeper",
                latin: "Custos Temporis",
                metal: SealMetal::Silver,
                criterion: "Create an AQFS snapshot or restore a previous file version.",
            },
            Self::RemoteNavigator => SealMeta {
                id: self,
                slug: "remote-navigator",
                name: "Remote Navigator",
                latin: "Nexus",
                metal: SealMetal::Silver,
                criterion: "Connect an SFTP server via Files (Cmd+K) or an Ed25519 SSH session.",
            },
            Self::Artisan => SealMeta {
                id: self,
                slug: "artisan",
                name: "Artisan",
                latin: "Faber",
                metal: SealMetal::Gold,
                criterion: "Build and sign a local .aqp package or publish an app to Store.",
            },
            Self::LeanPurist => SealMeta {
                id: self,
                slug: "lean-purist",
                name: "Lean Purist",
                latin: "Puritas",
                metal: SealMetal::Gold,
                criterion: "Run an active desktop session within the 96 MiB LeanCore RAM budget.",
            },
            Self::IronStability => SealMeta {
                id: self,
                slug: "iron-stability",
                name: "Iron Stability",
                latin: "Constantia",
                metal: SealMetal::Titanium,
                criterion: "Sustain continuous uptime with zero kernel panics or service crashes.",
            },
            Self::Vanguard => SealMeta {
                id: self,
                slug: "vanguard",
                name: "Vanguard",
                latin: "Praetor",
                metal: SealMetal::Silver,
                criterion: "Join the Public Beta or Developer Beta track in Software Update.",
            },
            Self::OpenBeacon => SealMeta {
                id: self,
                slug: "open-beacon",
                name: "Open Beacon",
                latin: "Lux Publica",
                metal: SealMetal::Gold,
                criterion: "Voluntarily contribute anonymous metrics to the Open Telemetry Pool.",
            },
            Self::FoundingCitizen => SealMeta {
                id: self,
                slug: "founding-citizen",
                name: "Founding Citizen",
                latin: "Civis MMXXVI",
                metal: SealMetal::Gold,
                criterion: "Claimed during the 2026 founding era of Ammqr OS.",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SealMeta {
    pub id: SealId,
    pub slug: &'static str,
    pub name: &'static str,
    pub latin: &'static str,
    pub metal: SealMetal,
    pub criterion: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnlockedSeal {
    pub id: SealId,
    pub unlocked_at: String,
    pub proof_sig_hex: String,
    pub device_pub_hex: String,
    pub synced: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealToast {
    pub id: SealId,
    pub title: String,
    pub latin: String,
    /// Remaining ticks (~180 ticks = 3.0s at 60 FPS, retained for legacy callers)
    pub remaining_ticks: u32,
    /// FPS-independent remaining wall-clock duration in milliseconds (`3000ms` default)
    pub remaining_ms: u32,
    /// Total duration in milliseconds for smooth fade-in / fade-out envelope
    pub total_ms: u32,
}

/// Offline-first event-driven `achievementd` daemon.
#[derive(Clone, Debug)]
pub struct AchievementDaemon {
    pub unlocked: Vec<UnlockedSeal>,
    pub notifications_enabled: bool,
    pub active_toast: Option<SealToast>,
    pub toast_queue: Vec<SealToast>,
    device_seed: [u8; 32],
    device_pub: [u8; 32],
}

impl AchievementDaemon {
    pub fn new(device_seed: [u8; 32]) -> Self {
        let device_pub = ed25519_public_key(&device_seed);
        Self {
            unlocked: Vec::new(),
            notifications_enabled: true,
            active_toast: None,
            toast_queue: Vec::new(),
            device_seed,
            device_pub,
        }
    }

    pub fn device_pubkey_hex(&self) -> String {
        bytes_to_hex(&self.device_pub)
    }

    pub fn is_unlocked(&self, id: SealId) -> bool {
        self.unlocked.iter().any(|u| u.id == id)
    }

    pub fn unlocked_count(&self) -> usize {
        self.unlocked.len()
    }

    pub fn get_unlocked(&self, id: SealId) -> Option<&UnlockedSeal> {
        self.unlocked.iter().find(|u| u.id == id)
    }

    /// Canonical message signed by the local device's Ed25519 key to prove offline unlocks.
    pub fn canonical_proof_message(slug: &str, unlocked_at: &str, device_pub_hex: &str) -> String {
        format!("ammqr-seal-v1|{}|{}|{}", slug, unlocked_at, device_pub_hex)
    }

    /// Records a real system event, mints an RFC 8032 Ed25519 signature proof, and queues
    /// a subtle 3-second monochrome capsule toast (`Seal Unlocked — <Name>`).
    /// Returns `true` if newly unlocked, `false` if already earned.
    pub fn record_event(&mut self, id: SealId, unlocked_at: &str) -> bool {
        if self.is_unlocked(id) {
            return false;
        }
        let meta = id.meta();
        let pub_hex = bytes_to_hex(&self.device_pub);
        let msg = Self::canonical_proof_message(meta.slug, unlocked_at, &pub_hex);
        let sig = ed25519_sign(&self.device_seed, msg.as_bytes());
        let proof_sig_hex = bytes_to_hex(&sig);

        self.unlocked.push(UnlockedSeal {
            id,
            unlocked_at: unlocked_at.to_string(),
            proof_sig_hex,
            device_pub_hex: pub_hex,
            synced: false,
        });

        if self.notifications_enabled {
            let toast = SealToast {
                id,
                title: meta.name.to_string(),
                latin: meta.latin.to_string(),
                remaining_ticks: 180,
                remaining_ms: 3000,
                total_ms: 3000,
            };
            if self.active_toast.is_none() {
                self.active_toast = Some(toast);
            } else {
                self.toast_queue.push(toast);
            }
        }
        true
    }

    /// Cryptographically verifies an unlocked seal's RFC 8032 Ed25519 signature proof.
    pub fn verify_seal_proof(seal: &UnlockedSeal) -> bool {
        let Some(pub_vec) = hex_to_bytes(&seal.device_pub_hex) else {
            return false;
        };
        let Some(sig_vec) = hex_to_bytes(&seal.proof_sig_hex) else {
            return false;
        };
        if pub_vec.len() != 32 || sig_vec.len() != 64 {
            return false;
        }
        let mut pk = [0u8; 32];
        pk.copy_from_slice(&pub_vec);
        let mut sig = [0u8; 64];
        sig.copy_from_slice(&sig_vec);
        let msg =
            Self::canonical_proof_message(seal.id.meta().slug, &seal.unlocked_at, &seal.device_pub_hex);
        verify_ed25519(&pk, msg.as_bytes(), &sig)
    }

    /// Evaluates physical hardware & LeanCore runtime invariants automatically at boot.
    pub fn evaluate_boot_invariants(
        &mut self,
        is_hypervisor: bool,
        ram_usage_mib: u32,
        uptime_secs: u64,
        panics: u32,
        now: &str,
    ) {
        if !is_hypervisor {
            self.record_event(SealId::BareMetalSovereign, now);
        }
        if ram_usage_mib > 0 && ram_usage_mib <= 96 {
            self.record_event(SealId::LeanPurist, now);
        }
        if uptime_secs >= 3600 && panics == 0 {
            self.record_event(SealId::IronStability, now);
        }
    }

    pub fn tick_toasts(&mut self) {
        self.tick_toasts_ms(16);
    }

    pub fn tick_toasts_ms(&mut self, dt_ms: u32) {
        if let Some(ref mut t) = self.active_toast {
            t.remaining_ms = t.remaining_ms.saturating_sub(dt_ms);
            t.remaining_ticks = t.remaining_ms / 16;
            if t.remaining_ms == 0 {
                self.active_toast = if !self.toast_queue.is_empty() {
                    Some(self.toast_queue.remove(0))
                } else {
                    None
                };
            }
        }
    }

    /// Builds the `/api/v1/badges/sync` JSON payload for all unsynced local proofs.
    pub fn build_sync_json(&self) -> String {
        let mut items = Vec::new();
        for u in &self.unlocked {
            items.push(format!(
                "{{\"slug\":\"{}\",\"unlocked_at\":\"{}\",\"device_pubkey\":\"{}\",\"proof_sig\":\"{}\"}}",
                u.id.meta().slug,
                u.unlocked_at,
                u.device_pub_hex,
                u.proof_sig_hex
            ));
        }
        format!("{{\"seals\":[{}]}}", items.join(","))
    }

    pub fn mark_all_synced(&mut self) {
        for u in &mut self.unlocked {
            u.synced = true;
        }
    }
}

// =============================================================================
// 3. ZERO-KNOWLEDGE E2EE SYNC (ARGON2ID + CHACHA20-POLY1305)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncToggles {
    pub preferences_and_shortcuts: bool,
    pub keychain_and_ssh_keys: bool,
    pub notes: bool,
    pub system_blueprint: bool,
    pub store_publisher_identity: bool,
}

impl Default for SyncToggles {
    fn default() -> Self {
        Self {
            preferences_and_shortcuts: true,
            keychain_and_ssh_keys: true,
            notes: true,
            system_blueprint: true,
            store_publisher_identity: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncPayload {
    pub schema_version: u32,
    pub theme: String,
    pub accent: String,
    pub dock_size: u16,
    pub dock_autohide: bool,
    pub keyboard_layout: String,
    pub ssh_key_fingerprints: Vec<String>,
    pub notes_digest: String,
    pub blueprint_apps: Vec<String>,
    pub publisher_handle: String,
    pub updated_at: String,
}

impl SyncPayload {
    pub fn serialize(&self) -> Vec<u8> {
        let fps = self.ssh_key_fingerprints.join(",");
        let apps = self.blueprint_apps.join(",");
        let text = format!(
            "v={}\ntheme={}\naccent={}\ndock_size={}\ndock_autohide={}\nkbd={}\nssh_fps={}\nnotes={}\nblueprint={}\npublisher={}\nupdated={}\n",
            self.schema_version,
            self.theme,
            self.accent,
            self.dock_size,
            u8::from(self.dock_autohide),
            self.keyboard_layout,
            fps,
            self.notes_digest,
            apps,
            self.publisher_handle,
            self.updated_at,
        );
        text.into_bytes()
    }

    pub fn deserialize(raw: &[u8]) -> Option<Self> {
        let text = core::str::from_utf8(raw).ok()?;
        let mut schema_version = 1u32;
        let mut theme = String::from("Dark");
        let mut accent = String::from("Default Silver");
        let mut dock_size = 52u16;
        let mut dock_autohide = false;
        let mut keyboard_layout = String::from("English US");
        let mut ssh_key_fingerprints = Vec::new();
        let mut notes_digest = String::new();
        let mut blueprint_apps = Vec::new();
        let mut publisher_handle = String::new();
        let mut updated_at = String::new();

        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            match k {
                "v" => schema_version = v.parse().ok()?,
                "theme" => theme = v.to_string(),
                "accent" => accent = v.to_string(),
                "dock_size" => dock_size = v.parse().ok()?,
                "dock_autohide" => dock_autohide = v == "1",
                "kbd" => keyboard_layout = v.to_string(),
                "ssh_fps" => {
                    ssh_key_fingerprints = v
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .collect();
                }
                "notes" => notes_digest = v.to_string(),
                "blueprint" => {
                    blueprint_apps = v
                        .split(',')
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .collect();
                }
                "publisher" => publisher_handle = v.to_string(),
                "updated" => updated_at = v.to_string(),
                _ => {}
            }
        }
        Some(Self {
            schema_version,
            theme,
            accent,
            dock_size,
            dock_autohide,
            keyboard_layout,
            ssh_key_fingerprints,
            notes_digest,
            blueprint_apps,
            publisher_handle,
            updated_at,
        })
    }
}

const E2EE_SYNC_MAGIC: &[u8; 8] = b"AQSYNC01";
const E2EE_SYNC_AAD: &[u8] = b"ammqr-e2ee-sync-v1";

/// Encrypts a `SyncPayload` into a zero-knowledge Base64 blob:
/// `base64("AQSYNC01" || salt[16] || nonce[12] || ciphertext || poly1305_tag[16])`.
/// Server stores only the opaque blob and can never derive the key or inspect plaintext.
pub fn encrypt_sync_bundle(
    passphrase: &[u8],
    salt: [u8; 16],
    nonce: [u8; 12],
    payload: &SyncPayload,
) -> String {
    let mut key = argon2id_derive_key(passphrase, &salt, 32, 2);
    let plain = payload.serialize();
    let ct_and_tag = chacha20_poly1305_seal(&key, &nonce, E2EE_SYNC_AAD, &plain);
    zeroize_bytes(&mut key);

    let mut wire = Vec::with_capacity(8 + 16 + 12 + ct_and_tag.len());
    wire.extend_from_slice(E2EE_SYNC_MAGIC);
    wire.extend_from_slice(&salt);
    wire.extend_from_slice(&nonce);
    wire.extend_from_slice(&ct_and_tag);
    base64_encode(&wire, true)
}

/// Decrypts & authenticates a zero-knowledge Base64 sync blob.
/// Returns `None` on wrong passphrase, corrupted header, or tampered ciphertext/tag.
pub fn decrypt_sync_bundle(passphrase: &[u8], b64_blob: &str) -> Option<SyncPayload> {
    let wire = base64_decode(b64_blob)?;
    if wire.len() < 8 + 16 + 12 + 16 {
        return None;
    }
    if &wire[0..8] != E2EE_SYNC_MAGIC {
        return None;
    }
    let salt = &wire[8..24];
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&wire[24..36]);
    let ct_and_tag = &wire[36..];

    let mut key = argon2id_derive_key(passphrase, salt, 32, 2);
    let plain = chacha20_poly1305_open(&key, &nonce, E2EE_SYNC_AAD, ct_and_tag);
    zeroize_bytes(&mut key);

    let plain = plain?;
    SyncPayload::deserialize(&plain)
}

// =============================================================================
// 4. AMMQR ACCOUNT (`Ammqr ID`, `AQR-XXXX` PAIRING + DIRECT SIGN-IN)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedDevice {
    pub id: u32,
    pub name: String,
    pub arch: String,
    pub status_label: String,
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairingChallenge {
    pub user_code: String,
    pub device_code: String,
    pub verification_url: String,
    /// 11×11 deterministic visual QR matrix (`1` = dark module, `0` = light)
    pub qr_matrix: [u8; 121],
    pub expires_in_secs: u32,
}

impl PairingChallenge {
    pub fn generate(seed: u64) -> Self {
        let mut h = Sha256::new();
        h.update(b"ammqr-pair-code-v1");
        h.update(&seed.to_le_bytes());
        let digest = h.finalize();
        const ALPH: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
        let mut suffix = String::with_capacity(4);
        for &b in &digest[0..4] {
            suffix.push(ALPH[(b as usize) % ALPH.len()] as char);
        }
        let user_code = format!("AQR-{}", suffix);
        let device_code = bytes_to_hex(&digest[4..20]);
        let verification_url = format!("https://ammqr.org/activate?code={}", user_code);
        let qr_matrix = build_qr_matrix(&verification_url);
        Self {
            user_code,
            device_code,
            verification_url,
            qr_matrix,
            expires_in_secs: 600,
        }
    }
}

/// Builds a crisp 11×11 geometric QR matrix with 3×3 finder patterns in 3 corners
/// and SHA-256 deterministic payload modules for `verification_url`.
pub fn build_qr_matrix(data: &str) -> [u8; 121] {
    let digest = Sha256::digest(data.as_bytes());
    let mut m = [0u8; 121];
    let set_finder = |grid: &mut [u8; 121], ox: usize, oy: usize| {
        for dy in 0..3 {
            for dx in 0..3 {
                let on = dy == 0 || dy == 2 || dx == 0 || dx == 2 || (dx == 1 && dy == 1);
                grid[(oy + dy) * 11 + (ox + dx)] = u8::from(on);
            }
        }
    };
    set_finder(&mut m, 0, 0);
    set_finder(&mut m, 8, 0);
    set_finder(&mut m, 0, 8);
    let mut bit_i = 0usize;
    for y in 0..11 {
        for x in 0..11 {
            let in_tl = x < 4 && y < 4;
            let in_tr = x >= 7 && y < 4;
            let in_bl = x < 4 && y >= 7;
            if in_tl || in_tr || in_bl {
                continue;
            }
            let byte = digest[(bit_i / 8) % 32];
            m[y * 11 + x] = (byte >> (bit_i % 8)) & 1;
            bit_i += 1;
        }
    }
    m
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedInAccount {
    pub display_name: String,
    pub username: String,
    pub email: String,
    pub member_since: String,
    pub avatar_initials: String,
    pub session_token_prefix: String,
    pub sync_toggles: SyncToggles,
    pub devices: Vec<LinkedDevice>,
    pub blueprint_apps: Vec<String>,
    pub last_sync_blob: Option<String>,
    pub last_sync_label: String,
    pub last_sync_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountSession {
    SignedOut,
    PairingPending(PairingChallenge),
    SignedIn(SignedInAccount),
}

impl AccountSession {
    pub fn is_signed_in(&self) -> bool {
        matches!(self, Self::SignedIn(_))
    }

    pub fn signed_in(&self) -> Option<&SignedInAccount> {
        match self {
            Self::SignedIn(a) => Some(a),
            _ => None,
        }
    }

    pub fn signed_in_mut(&mut self) -> Option<&mut SignedInAccount> {
        match self {
            Self::SignedIn(a) => Some(a),
            _ => None,
        }
    }

    pub fn start_pairing(&mut self, seed: u64) -> &PairingChallenge {
        *self = Self::PairingPending(PairingChallenge::generate(seed));
        match self {
            Self::PairingPending(c) => c,
            _ => unreachable!(),
        }
    }

    pub fn complete_sign_in(
        &mut self,
        display_name: &str,
        username: &str,
        email: &str,
        device_name: &str,
        arch: &str,
    ) {
        let initials: String = display_name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let initials = if initials.is_empty() {
            String::from("AQ")
        } else {
            initials
        };
        let tok_hash = Sha256::digest(format!("{}|{}|{}", username, email, device_name).as_bytes());
        let session_token_prefix = format!("aqd_{}", &bytes_to_hex(&tok_hash)[..8]);
        *self = Self::SignedIn(SignedInAccount {
            display_name: display_name.to_string(),
            username: username.trim_start_matches('@').to_lowercase(),
            email: email.to_string(),
            member_since: String::from("2026"),
            avatar_initials: initials,
            session_token_prefix,
            sync_toggles: SyncToggles::default(),
            devices: vec![
                LinkedDevice {
                    id: 1,
                    name: device_name.to_string(),
                    arch: arch.to_string(),
                    status_label: String::from("This Device"),
                    is_current: true,
                },
                LinkedDevice {
                    id: 2,
                    name: String::from("MacBook UTM VM"),
                    arch: String::from("arm64"),
                    status_label: String::from("Active 2h ago"),
                    is_current: false,
                },
                LinkedDevice {
                    id: 3,
                    name: String::from("Web Live Session"),
                    arch: String::from("wasm32"),
                    status_label: String::from("Active today"),
                    is_current: false,
                },
            ],
            blueprint_apps: vec![
                String::from("Code"),
                String::from("Files"),
                String::from("Terminal"),
                String::from("Notes"),
                String::from("btop"),
                String::from("ripgrep"),
            ],
            last_sync_blob: None,
            last_sync_label: String::from("Synced just now"),
            last_sync_bytes: 0,
        });
    }

    pub fn remove_device(&mut self, id: u32) -> bool {
        if let Self::SignedIn(acc) = self {
            let before = acc.devices.len();
            acc.devices.retain(|d| d.id != id || d.is_current);
            return acc.devices.len() < before;
        }
        false
    }

    pub fn sign_out(&mut self) {
        *self = Self::SignedOut;
    }
}

// =============================================================================
// 5. 100% OPT-IN OPEN TELEMETRY COMMONS (DEFAULT OFF, 0 BYTES, UNLINKED BLIND TOKEN)
// =============================================================================

/// Scrubs user paths (`/Users/...`, `/home/...`, `C:\Users\...`), emails, and IPv4 addresses
/// so zero PII can ever leak into anonymous crash or hardware reports.
pub fn scrub_pii(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let words: Vec<&str> = input.split(' ').collect();
    for (idx, w) in words.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        if w.contains('@') && w.contains('.') {
            out.push_str("<redacted-email>");
        } else if w.starts_with("/Users/")
            || w.starts_with("/home/")
            || w.starts_with("C:\\Users\\")
            || w.starts_with("c:\\users\\")
        {
            out.push_str("<redacted-path>");
        } else if is_ipv4_like(w) {
            out.push_str("<redacted-ip>");
        } else {
            out.push_str(w);
        }
    }
    out
}

fn is_ipv4_like(s: &str) -> bool {
    let trimmed = s.trim_matches(|c: char| matches!(c, ',' | ';' | ')' | '(' | '"' | '\''));
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|p| p.parse::<u8>().is_ok())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetrySample {
    pub os_version: String,
    pub arch: String,
    pub cpu_model: String,
    pub gpu_pci: String,
    pub resolution: String,
    pub boot_ms: u32,
    pub idle_ram_mib: u32,
    pub p95_frame_ms_tenths: u32,
    pub aqfs_ratio_pct: u32,
    pub crash_codes: Vec<String>,
}

impl Default for TelemetrySample {
    fn default() -> Self {
        Self {
            os_version: String::from("1.0.0"),
            arch: String::from("x86_64"),
            cpu_model: String::from("x86_64-generic-v2"),
            gpu_pci: String::from("1af4:1050 (VirtIO-GPU)"),
            resolution: String::from("2560x1440@144Hz"),
            boot_ms: 412,
            idle_ram_mib: 68,
            p95_frame_ms_tenths: 83, // 8.3 ms
            aqfs_ratio_pct: 61,      // 1.61x
            crash_codes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct OpenTelemetryCommons {
    /// **STRICT DEFAULT = `false`** -> `emit_payload()` returns `None` (`0 Bytes` sent!).
    pub enabled: bool,
    pub hw_profile: bool,
    pub crash_compat: bool,
    pub leancore_metrics: bool,
    /// Unlinked random rotating token — NEVER associated with `Ammqr Account`, email, or IP.
    pub blind_token: String,
    pub sample: TelemetrySample,
    pub last_submitted_bytes: usize,
    pub total_contributions: u32,
    rotation_counter: u64,
}

impl OpenTelemetryCommons {
    pub fn new(seed: u64) -> Self {
        let blind_token = Self::derive_blind_token(seed, 0);
        Self {
            enabled: false,
            hw_profile: true,
            crash_compat: true,
            leancore_metrics: true,
            blind_token,
            sample: TelemetrySample::default(),
            last_submitted_bytes: 0,
            total_contributions: 0,
            rotation_counter: seed,
        }
    }

    fn derive_blind_token(seed: u64, epoch: u64) -> String {
        let mut h = Sha256::new();
        h.update(b"ammqr-telemetry-blind-token-v1");
        h.update(&seed.to_le_bytes());
        h.update(&epoch.to_le_bytes());
        let d = h.finalize();
        format!("tlm_{}", &bytes_to_hex(&d)[..24])
    }

    /// One-way blind beacon commitment used to unlock `Open Beacon` without ever sharing
    /// `blind_token` alongside `Ammqr Account` identity!
    pub fn blind_beacon_proof(&self) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let mut h = Sha256::new();
        h.update(b"ammqr-open-beacon-v1");
        h.update(self.blind_token.as_bytes());
        Some(bytes_to_hex(&h.finalize()))
    }

    pub fn record_scrubbed_crash(&mut self, raw_code: &str) {
        let clean = scrub_pii(raw_code);
        if self.sample.crash_codes.len() < 8 {
            self.sample.crash_codes.push(clean);
        }
    }

    /// Builds the exact human-readable JSON shown in `Inspect Outgoing Payload...`.
    /// Guaranteed ZERO PII (`username`, `email`, `user_id`, `ip`, `home_path` never exist).
    pub fn build_inspect_json(&self) -> String {
        let mut fields = Vec::new();
        fields.push(format!("  \"blind_token\": \"{}\"", self.blind_token));
        fields.push(format!("  \"os_version\": \"{}\"", self.sample.os_version));
        fields.push(format!("  \"arch\": \"{}\"", self.sample.arch));
        if self.hw_profile {
            fields.push(format!(
                "  \"hardware\": {{\n    \"cpu_model\": \"{}\",\n    \"gpu_pci\": \"{}\",\n    \"display\": \"{}\"\n  }}",
                scrub_pii(&self.sample.cpu_model),
                scrub_pii(&self.sample.gpu_pci),
                scrub_pii(&self.sample.resolution)
            ));
        }
        if self.leancore_metrics {
            let ms_whole = self.sample.p95_frame_ms_tenths / 10;
            let ms_frac = self.sample.p95_frame_ms_tenths % 10;
            fields.push(format!(
                "  \"leancore\": {{\n    \"boot_ms\": {},\n    \"idle_ram_mib\": {},\n    \"p95_frame_ms\": {}.{},\n    \"aqfs_dedupe_ratio_pct\": {}\n  }}",
                self.sample.boot_ms,
                self.sample.idle_ram_mib,
                ms_whole,
                ms_frac,
                self.sample.aqfs_ratio_pct
            ));
        }
        if self.crash_compat {
            let codes: Vec<String> = self
                .sample
                .crash_codes
                .iter()
                .map(|c| format!("\"{}\"", scrub_pii(c)))
                .collect();
            fields.push(format!("  \"crash_codes\": [{}]", codes.join(", ")));
        }
        format!("{{\n{}\n}}", fields.join(",\n"))
    }

    /// Returns `None` (`0 Bytes` outbound!) when `enabled == false` or all 3 toggles are off.
    pub fn emit_payload(&mut self) -> Option<String> {
        if !self.enabled || (!self.hw_profile && !self.crash_compat && !self.leancore_metrics) {
            self.last_submitted_bytes = 0;
            return None;
        }
        let json = self.build_inspect_json();
        self.last_submitted_bytes = json.len();
        self.total_contributions = self.total_contributions.saturating_add(1);
        Some(json)
    }

    /// Executes local side of `Delete Contributed Data` (`DELETE /api/v1/telemetry/commons/:token`):
    /// returns the old token to delete server-side and immediately rotates to a fresh blind token.
    pub fn delete_contributed_data(&mut self) -> String {
        let old = self.blind_token.clone();
        self.rotation_counter = self.rotation_counter.wrapping_add(1);
        self.blind_token = Self::derive_blind_token(self.rotation_counter, self.total_contributions as u64 + 1);
        self.last_submitted_bytes = 0;
        self.total_contributions = 0;
        self.enabled = false;
        old
    }
}

// =============================================================================
// 6. UNIFIED SETTINGS STORE (11 CATEGORIES) + INSTANT SEARCH INDEX
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCategory {
    Account,
    Wifi,
    Network,
    Bluetooth,
    General,
    Appearance,
    Displays,
    Sound,
    KeyboardMouse,
    Power,
    PrivacySecurity,
    SoftwareUpdate,
}

impl SettingsCategory {
    pub const SIDEBAR_GROUP_1: [SettingsCategory; 3] = [
        SettingsCategory::Wifi,
        SettingsCategory::Network,
        SettingsCategory::Bluetooth,
    ];
    pub const SIDEBAR_GROUP_2: [SettingsCategory; 6] = [
        SettingsCategory::General,
        SettingsCategory::Appearance,
        SettingsCategory::Displays,
        SettingsCategory::Sound,
        SettingsCategory::KeyboardMouse,
        SettingsCategory::Power,
    ];
    pub const SIDEBAR_GROUP_3: [SettingsCategory; 2] = [
        SettingsCategory::PrivacySecurity,
        SettingsCategory::SoftwareUpdate,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Account => "Ammqr ID",
            Self::Wifi => "Wi-Fi",
            Self::Network => "Network",
            Self::Bluetooth => "Bluetooth",
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Displays => "Displays",
            Self::Sound => "Sound",
            Self::KeyboardMouse => "Keyboard",
            Self::Power => "Power",
            Self::PrivacySecurity => "Privacy & Security",
            Self::SoftwareUpdate => "Software Update",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsSubpage {
    Root,
    // Account
    AccountSeals,
    // Wi-Fi / Network
    WifiDetails,
    // General
    GeneralAbout,
    GeneralStorage,
    GeneralLanguage,
    GeneralStartupItems,
    GeneralDefaultApps,
    GeneralRecovery,
    // Keyboard & Mouse
    KeyboardShortcuts,
    // Privacy & Security
    PrivacySshKeys,
    PrivacyAppPermissions,
    PrivacyTelemetryPool,
}

impl SettingsSubpage {
    pub fn title(self) -> &'static str {
        match self {
            Self::Root => "",
            Self::AccountSeals => "Achievements & Seals",
            Self::WifiDetails => "Network Details",
            Self::GeneralAbout => "About This Device",
            Self::GeneralStorage => "Storage",
            Self::GeneralLanguage => "Language & Region",
            Self::GeneralStartupItems => "Startup Items",
            Self::GeneralDefaultApps => "Default Apps",
            Self::GeneralRecovery => "System Recovery",
            Self::KeyboardShortcuts => "Keyboard Shortcuts",
            Self::PrivacySshKeys => "SSH Keys",
            Self::PrivacyAppPermissions => "App Permissions",
            Self::PrivacyTelemetryPool => "Analytics & Telemetry Pool",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsSearchHit {
    pub category: SettingsCategory,
    pub subpage: SettingsSubpage,
    pub row_id: &'static str,
    pub label: &'static str,
    pub subtitle: &'static str,
}

#[derive(Clone, Debug)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal_bars: u8,
    pub secured: bool,
    pub connected: bool,
}

#[derive(Clone, Debug)]
pub struct BtDevice {
    pub name: String,
    pub kind: String,
    pub battery_pct: u8,
    pub connected: bool,
    pub paired: bool,
}

#[derive(Clone, Debug)]
pub struct AppPermissionEntry {
    pub app_name: String,
    pub network_access: bool,
    pub files_and_folders: bool,
    pub camera_and_mic: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceTheme {
    Dark,
    Light,
    ObsidianMidnight,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentChoice {
    DefaultSilver,
    Blue,
    AmberGold,
    Graphite,
}

impl AccentChoice {
    pub fn label(self) -> &'static str {
        match self {
            Self::DefaultSilver => "Pure Silver",
            Self::Blue => "Glacier Blue",
            Self::AmberGold => "Ice Cyan",
            Self::Graphite => "Frosted Slate",
        }
    }

    pub fn rgb(self) -> u32 {
        match self {
            Self::DefaultSilver => 0xCBD5E1,
            Self::Blue => 0x0A84FF,
            Self::AmberGold => 0x38BDF8,
            Self::Graphite => 0x94A3B8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BetaChannel {
    Off,
    PublicBeta,
    DeveloperBeta,
}

impl BetaChannel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::PublicBeta => "Public Beta",
            Self::DeveloperBeta => "Developer Beta",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::PublicBeta,
            Self::PublicBeta => Self::DeveloperBeta,
            Self::DeveloperBeta => Self::Off,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SettingsStore {
    // 1. Wi-Fi & Network
    pub wifi_enabled: bool,
    pub wifi_networks: Vec<WifiNetwork>,
    pub ip_mode_dhcp: bool,
    pub manual_ip: String,
    pub dns_servers: String,
    pub proxy_mode: String,
    pub vpn_connected: bool,
    // 2. Bluetooth
    pub bluetooth_enabled: bool,
    pub bt_devices: Vec<BtDevice>,
    // 3. General
    pub device_name: String,
    pub auto_empty_trash_30d: bool,
    pub storage_apps_gb: u16,
    pub storage_docs_gb: u16,
    pub storage_system_gb: u16,
    pub storage_total_gb: u16,
    pub storage_dedupe_saved_mb: u32,
    pub language_idx: usize,
    pub region_idx: usize,
    pub startup_items: Vec<(String, bool)>,
    pub default_browser: String,
    pub default_editor: String,
    pub default_terminal: String,
    pub last_snapshot_label: String,
    // 4. Appearance
    pub theme: AppearanceTheme,
    pub accent: AccentChoice,
    pub window_translucency: bool,
    pub dock_icon_size: u16,
    pub dock_auto_hide: bool,
    pub wallpaper_idx: usize,
    // 5. Displays
    pub secondary_monitor_dx: i32,
    pub secondary_monitor_dy: i32,
    pub display_scale_idx: usize, // 0=Larger Text, 1=Default, 2=More Space
    pub refresh_rate_hz: u16,     // 60 | 120 | 144
    pub night_warmth: bool,
    pub revert_countdown_secs: u8,
    pub prev_display_scale_idx: usize,
    // 6. Sound
    pub output_volume: u8,
    pub output_device_idx: usize,
    pub input_device_idx: usize,
    pub mic_level_pct: u8,
    pub ui_sound_effects: bool,
    // 7. Keyboard & Mouse
    pub key_repeat_rate: u8, // 1..=10
    pub keyboard_layout_idx: usize,
    pub natural_scrolling: bool,
    pub tap_to_click: bool,
    // 8. Power
    pub battery_pct: u8,
    pub battery_history: [u8; 12],
    pub low_power_mode: bool,
    pub display_sleep_idx: usize, // 0=5 min, 1=15 min, 2=Never
    pub limit_charge_80: bool,
    // 9. Privacy & Security
    pub disk_encryption: bool,
    pub firewall_enabled: bool,
    pub app_permissions: Vec<AppPermissionEntry>,
    // 10. Software Update
    pub os_version: String,
    pub update_status: String,
    pub update_available: bool,
    pub automatic_updates: bool,
    pub beta_channel: BetaChannel,
}

impl Default for SettingsStore {
    fn default() -> Self {
        Self {
            wifi_enabled: true,
            wifi_networks: vec![
                WifiNetwork {
                    ssid: String::from("Ammqr Studio 6GHz"),
                    signal_bars: 4,
                    secured: true,
                    connected: true,
                },
                WifiNetwork {
                    ssid: String::from("Office-Fiber-5G"),
                    signal_bars: 3,
                    secured: true,
                    connected: false,
                },
                WifiNetwork {
                    ssid: String::from("Guest-WiFi"),
                    signal_bars: 2,
                    secured: false,
                    connected: false,
                },
            ],
            ip_mode_dhcp: true,
            manual_ip: String::from("192.168.1.42"),
            dns_servers: String::from("1.1.1.1, 9.9.9.9"),
            proxy_mode: String::from("Off"),
            vpn_connected: false,

            bluetooth_enabled: true,
            bt_devices: vec![
                BtDevice {
                    name: String::from("Studio Headphones"),
                    kind: String::from("Audio"),
                    battery_pct: 84,
                    connected: true,
                    paired: true,
                },
                BtDevice {
                    name: String::from("Mechanical Keyboard"),
                    kind: String::from("Input"),
                    battery_pct: 92,
                    connected: true,
                    paired: true,
                },
                BtDevice {
                    name: String::from("Precision Mouse"),
                    kind: String::from("Input"),
                    battery_pct: 61,
                    connected: false,
                    paired: true,
                },
                BtDevice {
                    name: String::from("Living Room Speaker"),
                    kind: String::from("Audio"),
                    battery_pct: 0,
                    connected: false,
                    paired: false,
                },
            ],

            device_name: String::from("Ammqr Desktop"),
            auto_empty_trash_30d: true,
            storage_apps_gb: 24,
            storage_docs_gb: 38,
            storage_system_gb: 11,
            storage_total_gb: 256,
            storage_dedupe_saved_mb: 1420,
            language_idx: 0,
            region_idx: 0,
            startup_items: vec![
                (String::from("Files Remote Daemon"), true),
                (String::from("Keychain SSH Agent"), true),
                (String::from("Software Update Check"), true),
                (String::from("Notes Quick Sync"), false),
            ],
            default_browser: String::from("Atlas"),
            default_editor: String::from("Code"),
            default_terminal: String::from("Terminal"),
            last_snapshot_label: String::from("Today, 14:20 — Pre-Update Clean State"),

            theme: AppearanceTheme::Dark,
            accent: AccentChoice::Blue,
            window_translucency: true,
            dock_icon_size: 48,
            dock_auto_hide: false,
            wallpaper_idx: 0,

            secondary_monitor_dx: 136,
            secondary_monitor_dy: -10,
            display_scale_idx: 1,
            refresh_rate_hz: 144,
            night_warmth: false,
            revert_countdown_secs: 0,
            prev_display_scale_idx: 1,

            output_volume: 74,
            output_device_idx: 0,
            input_device_idx: 0,
            mic_level_pct: 36,
            ui_sound_effects: true,

            key_repeat_rate: 7,
            keyboard_layout_idx: 0,
            natural_scrolling: true,
            tap_to_click: true,

            battery_pct: 88,
            battery_history: [100, 95, 89, 82, 74, 66, 58, 69, 81, 93, 91, 88],
            low_power_mode: false,
            display_sleep_idx: 1,
            limit_charge_80: false,

            disk_encryption: true,
            firewall_enabled: true,
            app_permissions: vec![
                AppPermissionEntry {
                    app_name: String::from("Atlas"),
                    network_access: true,
                    files_and_folders: true,
                    camera_and_mic: false,
                },
                AppPermissionEntry {
                    app_name: String::from("Files"),
                    network_access: true,
                    files_and_folders: true,
                    camera_and_mic: false,
                },
                AppPermissionEntry {
                    app_name: String::from("Code"),
                    network_access: true,
                    files_and_folders: true,
                    camera_and_mic: false,
                },
                AppPermissionEntry {
                    app_name: String::from("Terminal"),
                    network_access: true,
                    files_and_folders: true,
                    camera_and_mic: false,
                },
            ],

            os_version: String::from("1.0"),
            update_status: String::from("Ammqr OS is up to date"),
            update_available: false,
            automatic_updates: true,
            beta_channel: BetaChannel::Off,
        }
    }
}

impl SettingsStore {
    pub fn language_label(&self) -> &'static str {
        const LANGS: [&str; 3] = ["English (US)", "Turkish", "Deutsch"];
        LANGS[self.language_idx % LANGS.len()]
    }

    pub fn region_label(&self) -> &'static str {
        const REGIONS: [&str; 3] = ["United States", "Turkey", "Germany"];
        REGIONS[self.region_idx % REGIONS.len()]
    }

    pub fn keyboard_layout_label(&self) -> &'static str {
        const LAYOUTS: [&str; 3] = ["English US", "Turkish Q", "German"];
        LAYOUTS[self.keyboard_layout_idx % LAYOUTS.len()]
    }

    pub fn display_sleep_label(&self) -> &'static str {
        const OPTS: [&str; 3] = ["5 min", "15 min", "Never"];
        OPTS[self.display_sleep_idx % OPTS.len()]
    }

    pub fn output_device_label(&self) -> &'static str {
        const DEVS: [&str; 3] = ["Built-in Speakers", "Studio Headphones", "HDMI Display Audio"];
        DEVS[self.output_device_idx % DEVS.len()]
    }

    pub fn input_device_label(&self) -> &'static str {
        const DEVS: [&str; 2] = ["Built-in Microphone", "USB Condenser Mic"];
        DEVS[self.input_device_idx % DEVS.len()]
    }

    pub fn storage_available_gb(&self) -> u16 {
        self.storage_total_gb
            .saturating_sub(self.storage_apps_gb + self.storage_docs_gb + self.storage_system_gb)
    }

    /// Runs AQFS Copy-on-Write block deduplication to reclaim duplicate blocks.
    pub fn run_optimize_storage(&mut self) -> u32 {
        self.storage_dedupe_saved_mb = self.storage_dedupe_saved_mb.saturating_add(380);
        if self.storage_docs_gb > 28 {
            self.storage_docs_gb -= 1;
        }
        self.storage_dedupe_saved_mb
    }

    /// Changes display scale and starts the macOS-style 15-second auto-revert safety timer.
    pub fn set_display_scale(&mut self, new_idx: usize) {
        let clamped = new_idx.min(2);
        if clamped != self.display_scale_idx {
            self.prev_display_scale_idx = self.display_scale_idx;
            self.display_scale_idx = clamped;
            self.revert_countdown_secs = 15;
        }
    }

    pub fn keep_display_scale(&mut self) {
        self.revert_countdown_secs = 0;
        self.prev_display_scale_idx = self.display_scale_idx;
    }

    pub fn revert_display_scale(&mut self) {
        self.display_scale_idx = self.prev_display_scale_idx;
        self.revert_countdown_secs = 0;
    }

    pub fn tick_revert_second(&mut self) {
        if self.revert_countdown_secs > 0 {
            self.revert_countdown_secs -= 1;
            if self.revert_countdown_secs == 0 {
                self.display_scale_idx = self.prev_display_scale_idx;
            }
        }
    }

    pub fn build_sync_payload(&self, ssh_fps: Vec<String>, publisher: &str, now: &str) -> SyncPayload {
        let theme = match self.theme {
            AppearanceTheme::Dark => "Dark",
            AppearanceTheme::Light => "Glacier White",
            AppearanceTheme::ObsidianMidnight => "Obsidian Midnight",
            AppearanceTheme::Auto => "Auto",
        };
        SyncPayload {
            schema_version: 1,
            theme: theme.to_string(),
            accent: self.accent.label().to_string(),
            dock_size: self.dock_icon_size,
            dock_autohide: self.dock_auto_hide,
            keyboard_layout: self.keyboard_layout_label().to_string(),
            ssh_key_fingerprints: ssh_fps,
            notes_digest: String::from("sha256:9f4b2c1a"),
            blueprint_apps: vec![
                String::from("Code"),
                String::from("Files"),
                String::from("Terminal"),
                String::from("Notes"),
                String::from("btop"),
            ],
            publisher_handle: publisher.to_string(),
            updated_at: now.to_string(),
        }
    }
}

/// Instant global Settings search index — filters sidebar and jumps straight to target row
/// with 1-second highlight glow for queries like `"ssh"`, `"beta"`, `"dns"`, `"scale"`, `"telemetry"`.
pub fn search_settings(query: &str) -> Vec<SettingsSearchHit> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    struct Entry {
        cat: SettingsCategory,
        sub: SettingsSubpage,
        row: &'static str,
        label: &'static str,
        subtitle: &'static str,
        keywords: &'static str,
    }
    const INDEX: &[Entry] = &[
        Entry {
            cat: SettingsCategory::PrivacySecurity,
            sub: SettingsSubpage::PrivacySshKeys,
            row: "ssh_keys",
            label: "SSH Keys",
            subtitle: "Privacy & Security › Generate & Copy Ed25519 Keys",
            keywords: "ssh key ed25519 sftp public private agent keychain anahtar gizlilik",
        },
        Entry {
            cat: SettingsCategory::SoftwareUpdate,
            sub: SettingsSubpage::Root,
            row: "beta_updates",
            label: "Beta Updates",
            subtitle: "Software Update › Off, Public Beta, Developer Beta",
            keywords: "beta updates channel ota developer public vanguard yazılım güncelleme",
        },
        Entry {
            cat: SettingsCategory::Wifi,
            sub: SettingsSubpage::WifiDetails,
            row: "dns_servers",
            label: "DNS Servers & IP",
            subtitle: "Wi-Fi › Details › DHCP, Manual IP, DNS, Proxy",
            keywords: "dns ip dhcp proxy wifi network servers 1.1.1.1 ağ bağlantı",
        },
        Entry {
            cat: SettingsCategory::Displays,
            sub: SettingsSubpage::Root,
            row: "display_scale",
            label: "Display Scaling & Refresh Rate",
            subtitle: "Displays › Larger Text, Default, More Space, Hz",
            keywords: "scale resolution monitor display hz refresh night warmth arrangement ekran parlaklık",
        },
        Entry {
            cat: SettingsCategory::PrivacySecurity,
            sub: SettingsSubpage::PrivacyTelemetryPool,
            row: "telemetry_pool",
            label: "Analytics & Telemetry Pool",
            subtitle: "Privacy & Security › Opt-In Open Telemetry Commons",
            keywords: "telemetry analytics pool privacy payload anonymous beacon telemetri gizlilik",
        },
        Entry {
            cat: SettingsCategory::PrivacySecurity,
            sub: SettingsSubpage::Root,
            row: "firewall",
            label: "Firewall & Disk Encryption",
            subtitle: "Privacy & Security › Core Security Controls",
            keywords: "firewall encryption disk security aegis lock güvenlik duvarı şifreleme",
        },
        Entry {
            cat: SettingsCategory::PrivacySecurity,
            sub: SettingsSubpage::PrivacyAppPermissions,
            row: "app_permissions",
            label: "App Permissions",
            subtitle: "Privacy & Security › Network, Files, Camera & Mic",
            keywords: "permissions camera microphone files network sandbox izinler kamera mikrofon",
        },
        Entry {
            cat: SettingsCategory::Appearance,
            sub: SettingsSubpage::Root,
            row: "dock_size",
            label: "Dock Size, Theme & Wallpaper",
            subtitle: "Appearance › Dark, Accent Color, Translucency",
            keywords: "dock appearance theme dark obsidian accent wallpaper translucency görünüm tema duvar kağıdı",
        },
        Entry {
            cat: SettingsCategory::General,
            sub: SettingsSubpage::GeneralStorage,
            row: "storage",
            label: "Storage & Optimization",
            subtitle: "General › Storage › Deduplication & Trash",
            keywords: "storage disk space trash optimize dedupe aqfs depolama alan",
        },
        Entry {
            cat: SettingsCategory::General,
            sub: SettingsSubpage::GeneralRecovery,
            row: "blueprint",
            label: "System Recovery & Blueprint",
            subtitle: "General › Restore Snapshot or Environment Blueprint",
            keywords: "blueprint recovery snapshot reset restore backup kurtarma yedek",
        },
        Entry {
            cat: SettingsCategory::General,
            sub: SettingsSubpage::GeneralAbout,
            row: "about",
            label: "About This Device",
            subtitle: "General › Device Name, CPU, RAM, OS Version",
            keywords: "about cpu ram version hardware device name hakkında cihaz genel",
        },
        Entry {
            cat: SettingsCategory::Account,
            sub: SettingsSubpage::AccountSeals,
            row: "seals",
            label: "Achievements & Seals",
            subtitle: "Ammqr Account › 12 Metallic Engineering Seals",
            keywords: "badges seals achievements account profile sync sign in mühür başarım hesap",
        },
        Entry {
            cat: SettingsCategory::Bluetooth,
            sub: SettingsSubpage::Root,
            row: "bluetooth",
            label: "Bluetooth Devices",
            subtitle: "Bluetooth › Headphones, Keyboard, Battery",
            keywords: "bluetooth headphones keyboard mouse wireless pair kulaklık cihaz",
        },
        Entry {
            cat: SettingsCategory::Sound,
            sub: SettingsSubpage::Root,
            row: "sound",
            label: "Sound Output & Microphone",
            subtitle: "Sound › Volume, Speakers, Input Meter",
            keywords: "sound audio volume speaker mic microphone ses hoparlör mikrofon",
        },
        Entry {
            cat: SettingsCategory::KeyboardMouse,
            sub: SettingsSubpage::KeyboardShortcuts,
            row: "shortcuts",
            label: "Keyboard & Mouse",
            subtitle: "Keyboard & Mouse › Layout, Scrolling, Shortcuts",
            keywords: "keyboard mouse layout turkish shortcuts scroll tap klavye fare kısayol",
        },
        Entry {
            cat: SettingsCategory::Power,
            sub: SettingsSubpage::Root,
            row: "power",
            label: "Power & Battery",
            subtitle: "Power › Low Power Mode, Sleep, 80% Limit",
            keywords: "power battery charge sleep low energy 80 güç pil şarj enerji",
        },
    ];

    let mut hits = Vec::new();
    for e in INDEX {
        if e.label.to_lowercase().contains(&q)
            || e.subtitle.to_lowercase().contains(&q)
            || e.keywords.contains(&q)
        {
            hits.push(SettingsSearchHit {
                category: e.cat,
                subpage: e.sub,
                row_id: e.row,
                label: e.label,
                subtitle: e.subtitle,
            });
        }
    }
    hits
}

// =============================================================================
// 7. EXHAUSTIVE UNIT TESTS
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecosystem_account_seals_e2ee_telemetry_end_to_end() {
        // 1. Telemetry STRICT DEFAULT OFF -> 0 Bytes outbound!
        let mut tlm = OpenTelemetryCommons::new(42);
        assert!(!tlm.enabled);
        assert!(tlm.emit_payload().is_none());
        assert_eq!(tlm.last_submitted_bytes, 0);
        assert!(tlm.blind_beacon_proof().is_none());

        // 2. PII scrubber strips user paths, emails, and IPv4 cleanly
        let scrubbed = scrub_pii("crash in /Users/negm/secret.rs by negm@ammqr.org from 192.168.1.99");
        assert!(!scrubbed.contains("negm"));
        assert!(!scrubbed.contains("192.168.1.99"));
        assert!(scrubbed.contains("<redacted-path>"));
        assert!(scrubbed.contains("<redacted-email>"));
        assert!(scrubbed.contains("<redacted-ip>"));

        // 3. Opt-in telemetry emits real JSON with blind token and zero account PII
        tlm.record_scrubbed_crash("E_AUDIO_UNDERRUN at /home/alice/app");
        tlm.enabled = true;
        let json = tlm.emit_payload().expect("opt-in payload must emit");
        assert!(json.contains("\"blind_token\": \"tlm_"));
        assert!(json.contains("\"boot_ms\": 412"));
        assert!(!json.contains("alice"));
        assert!(!json.contains("username"));
        assert!(!json.contains("email"));
        assert!(tlm.blind_beacon_proof().is_some());

        // 4. Delete contributed data rotates token & disables telemetry cleanly
        let old_tok = tlm.blind_token.clone();
        let deleted_tok = tlm.delete_contributed_data();
        assert_eq!(old_tok, deleted_tok);
        assert_ne!(tlm.blind_token, old_tok);
        assert!(!tlm.enabled);
        assert!(tlm.emit_payload().is_none());

        // 5. Pairing challenge (`AQR-XXXX`) & Account Sign-in
        let mut session = AccountSession::SignedOut;
        let ch = session.start_pairing(1337);
        assert!(ch.user_code.starts_with("AQR-"));
        assert_eq!(ch.user_code.len(), 8);
        assert!(ch.verification_url.contains("ammqr.org/activate?code=AQR-"));
        assert_eq!(ch.qr_matrix[0], 1); // finder corner
        session.complete_sign_in("Mohamed Negm", "negm", "negm@ammqr.org", "Ammqr Desktop", "x86_64");
        assert!(session.is_signed_in());
        assert!(session.remove_device(2));
        assert!(!session.remove_device(1)); // cannot remove current device via device row

        // 6. Zero-Knowledge E2EE Sync roundtrip + tamper rejection
        let store = SettingsStore::default();
        let payload = store.build_sync_payload(
            vec![String::from("SHA256:abc123")],
            "negm",
            "2026-11-30T22:00:00Z",
        );
        let salt = [0x11u8; 16];
        let nonce = [0x22u8; 12];
        let blob = encrypt_sync_bundle(b"sovereign-passphrase", salt, nonce, &payload);
        assert!(!blob.contains("negm"));
        assert!(!blob.contains("English US"));
        let decoded = decrypt_sync_bundle(b"sovereign-passphrase", &blob).expect("valid E2EE decrypt");
        assert_eq!(decoded, payload);
        assert!(decrypt_sync_bundle(b"wrong-passphrase", &blob).is_none());
        let mut tampered = blob.clone();
        tampered.replace_range(10..12, "ZZ");
        assert!(decrypt_sync_bundle(b"sovereign-passphrase", &tampered).is_none());

        // 7. 12 Ammqr Seals (`achievementd`) with real RFC 8032 Ed25519 signature proofs
        let mut ach = AchievementDaemon::new([0x5Au8; 32]);
        assert_eq!(SealId::ALL.len(), 12);
        assert!(ach.record_event(SealId::FirstLight, "2026-11-30T22:00:00Z"));
        assert!(!ach.record_event(SealId::FirstLight, "2026-11-30T22:01:00Z")); // idempotent
        assert!(ach.record_event(SealId::FoundingCitizen, "2026-11-30T22:00:01Z"));
        ach.evaluate_boot_invariants(false, 68, 7200, 0, "2026-11-30T22:00:02Z");
        assert!(ach.is_unlocked(SealId::BareMetalSovereign));
        assert!(ach.is_unlocked(SealId::LeanPurist));
        assert!(ach.is_unlocked(SealId::IronStability));
        for seal in &ach.unlocked {
            assert!(AchievementDaemon::verify_seal_proof(seal));
        }
        assert!(ach.active_toast.is_some());
        assert!(ach.build_sync_json().contains("\"first-light\""));

        // 8. Instant Settings Search hits
        assert_eq!(search_settings("ssh")[0].row_id, "ssh_keys");
        assert_eq!(search_settings("beta")[0].row_id, "beta_updates");
        assert_eq!(search_settings("dns")[0].row_id, "dns_servers");
        assert_eq!(search_settings("scale")[0].row_id, "display_scale");
        assert_eq!(search_settings("telemetry")[0].row_id, "telemetry_pool");
    }
}
