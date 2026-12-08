// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` **RFC 8446 TLS 1.3** Client State Machine
//! (`TLS_CHACHA20_POLY1305_SHA256` `0x1303` + `X25519` `0x001D`) with ASN.1 DER X.509
//! Certificate Chain Parsing and RFC 6125 Subject Alternative Name (`SAN`) Verification.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::crypto::{Sha256, ct_eq, hkdf_expand_label, hkdf_extract, hmac_sha256};
use crate::crypto_ec::{
    chacha20_poly1305_open, chacha20_poly1305_seal, x25519_diffie_hellman, x25519_public_key,
};
use crate::x509_verify::{
    CertPublicKey, ChainVerifyError, verify_tls13_certificate_verify, verify_x509_chain,
};

pub const TLS_CONTENT_CHANGE_CIPHER_SPEC: u8 = 20;
pub const TLS_CONTENT_ALERT: u8 = 21;
pub const TLS_CONTENT_HANDSHAKE: u8 = 22;
pub const TLS_CONTENT_APPLICATION_DATA: u8 = 23;

pub const TLS_CIPHER_CHACHA20_POLY1305_SHA256: u16 = 0x1303;
pub const TLS_GROUP_X25519: u16 = 0x001D;

/// RFC 8446 §4.1.3 special ServerHello random indicating HelloRetryRequest.
const HELLO_RETRY_RANDOM: [u8; 32] = [
    0xCF, 0x21, 0xAD, 0x74, 0xE5, 0x9A, 0x61, 0x11, 0xBE, 0x1D, 0x8C, 0x02, 0x1E, 0x65, 0xB8,
    0x91, 0xC2, 0xA2, 0x11, 0x16, 0x7A, 0xBB, 0x8C, 0x5E, 0x07, 0x9E, 0x09, 0xE2, 0xC8, 0xA8,
    0x33, 0x9C,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TlsError {
    Alert(u8, u8),
    UnexpectedRecord(u8),
    MalformedHandshake(&'static str),
    UnsupportedCipher(u16),
    UnsupportedVersion,
    HelloRetryUnsupported,
    KeyExchangeFailed,
    DecryptFailed,
    BadFinishedMac,
    HostnameMismatch,
    MalformedCertificate,
    SelfSignedUntrusted,
    UntrustedIssuer,
    CertificateExpired,
    CertificateNotYetValid,
    BadChainSignature,
    BadCertificateVerify,
    NotEstablished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X509LeafInfo {
    pub subject_cn: String,
    pub issuer_cn: String,
    pub san_dns: Vec<String>,
    pub matched_name: String,
    pub spki_sha256: [u8; 32],
    pub der_len: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsState {
    Init,
    AwaitServerHello,
    AwaitServerFinished,
    Established,
    Closed,
}

/// Strict RFC 8446 §2 encrypted server handshake message ordering state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServerHsStage {
    ExpectEncryptedExtensions,
    ExpectCertificate,
    ExpectCertificateVerify,
    ExpectFinished,
    Done,
}

struct TrafficKeys {
    key: [u8; 32],
    iv: [u8; 12],
    seq: u64,
}

impl TrafficKeys {
    fn from_secret(secret: &[u8; 32]) -> Self {
        let mut key = [0u8; 32];
        let mut iv = [0u8; 12];
        hkdf_expand_label(secret, b"key", b"", &mut key);
        hkdf_expand_label(secret, b"iv", b"", &mut iv);
        Self { key, iv, seq: 0 }
    }

    fn next_nonce(&mut self) -> [u8; 12] {
        let mut nonce = self.iv;
        let seq_be = self.seq.to_be_bytes();
        for i in 0..8 {
            nonce[4 + i] ^= seq_be[i];
        }
        self.seq = self.seq.wrapping_add(1);
        nonce
    }
}

pub struct Tls13Client {
    hostname: String,
    client_priv: [u8; 32],
    state: TlsState,
    hs_stage: ServerHsStage,
    transcript: Sha256,
    handshake_secret: [u8; 32],
    c_hs_secret: [u8; 32],
    s_hs_secret: [u8; 32],
    c_hs_keys: Option<TrafficKeys>,
    s_hs_keys: Option<TrafficKeys>,
    c_app_keys: Option<TrafficKeys>,
    s_app_keys: Option<TrafficKeys>,
    wire_rx: Vec<u8>,
    hs_reasm: Vec<u8>,
    tx_pending: Vec<u8>,
    app_rx: Vec<u8>,
    peer_closed: bool,
    peer_cert: Option<X509LeafInfo>,
    peer_leaf_pk: Option<CertPublicKey>,
    cert_verify_ok: bool,
    cert_verify_alg: u16,
    cipher_suite: u16,
    now_unix: u64,
}

impl Tls13Client {
    /// Creates a new RFC 8446 TLS 1.3 client bound to `hostname`.
    /// `client_random` and `ephemeral_priv` MUST come from a hardware CSPRNG.
    pub fn new(hostname: &str, client_random: [u8; 32], ephemeral_priv: [u8; 32]) -> Self {
        Self::new_with_time(hostname, client_random, ephemeral_priv, 0)
    }

    /// Creates a TLS 1.3 client with explicit UTC Unix timestamp for X.509 expiry verification.
    pub fn new_with_time(
        hostname: &str,
        client_random: [u8; 32],
        ephemeral_priv: [u8; 32],
        now_unix: u64,
    ) -> Self {
        let mut cli = Self {
            hostname: String::from(hostname),
            client_priv: ephemeral_priv,
            state: TlsState::Init,
            hs_stage: ServerHsStage::ExpectEncryptedExtensions,
            transcript: Sha256::new(),
            handshake_secret: [0; 32],
            c_hs_secret: [0; 32],
            s_hs_secret: [0; 32],
            c_hs_keys: None,
            s_hs_keys: None,
            c_app_keys: None,
            s_app_keys: None,
            wire_rx: Vec::new(),
            hs_reasm: Vec::new(),
            tx_pending: Vec::new(),
            app_rx: Vec::new(),
            peer_closed: false,
            peer_cert: None,
            peer_leaf_pk: None,
            cert_verify_ok: false,
            cert_verify_alg: 0,
            cipher_suite: 0,
            now_unix,
        };
        cli.queue_client_hello(client_random);
        cli
    }

    pub fn state(&self) -> TlsState {
        self.state
    }

    pub fn is_established(&self) -> bool {
        self.state == TlsState::Established
    }

    pub fn is_peer_closed(&self) -> bool {
        self.peer_closed || self.state == TlsState::Closed
    }

    pub fn peer_cert(&self) -> Option<&X509LeafInfo> {
        self.peer_cert.as_ref()
    }

    pub fn cipher_suite(&self) -> u16 {
        self.cipher_suite
    }

    pub fn cert_verify_alg(&self) -> u16 {
        self.cert_verify_alg
    }

    /// Drains all outbound TLS records ready to transmit over TCP.
    pub fn take_tx_bytes(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.tx_pending)
    }

    /// Drains decrypted application plaintext received from the peer.
    pub fn take_app_rx(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.app_rx)
    }

    fn queue_client_hello(&mut self, client_random: [u8; 32]) {
        let pub_key = x25519_public_key(&self.client_priv);
        // Deterministic non-zero 32-byte legacy_session_id for RFC 8446 middlebox compatibility
        let session_id = Sha256::digest(&client_random);

        let mut exts = Vec::with_capacity(128 + self.hostname.len());
        // 0x0000: server_name (SNI)
        let host_b = self.hostname.as_bytes();
        let sni_entry_len = (3 + host_b.len()) as u16;
        let sni_list_len = 2 + sni_entry_len;
        exts.extend_from_slice(&0x0000u16.to_be_bytes());
        exts.extend_from_slice(&sni_list_len.to_be_bytes());
        exts.extend_from_slice(&sni_entry_len.to_be_bytes());
        exts.push(0x00);
        exts.extend_from_slice(&(host_b.len() as u16).to_be_bytes());
        exts.extend_from_slice(host_b);

        // 0x002B: supported_versions = TLS 1.3 (0x0304)
        exts.extend_from_slice(&[0x00, 0x2B, 0x00, 0x03, 0x02, 0x03, 0x04]);

        // 0x000A: supported_groups = x25519 (0x001D)
        exts.extend_from_slice(&[0x00, 0x0A, 0x00, 0x04, 0x00, 0x02, 0x00, 0x1D]);

        // 0x000D: signature_algorithms
        // rsa_pss_rsae_sha256 (0x0804), ecdsa_secp256r1_sha256 (0x0403),
        // ed25519 (0x0807), rsa_pss_rsae_sha384 (0x0805), rsa_pkcs1_sha256 (0x0401)
        exts.extend_from_slice(&[
            0x00, 0x0D, 0x00, 0x0C, 0x00, 0x0A, 0x08, 0x04, 0x04, 0x03, 0x08, 0x07, 0x08, 0x05,
            0x04, 0x01,
        ]);

        // 0x0033: key_share = x25519 (0x001D, len 32)
        exts.extend_from_slice(&0x0033u16.to_be_bytes());
        exts.extend_from_slice(&38u16.to_be_bytes());
        exts.extend_from_slice(&36u16.to_be_bytes());
        exts.extend_from_slice(&TLS_GROUP_X25519.to_be_bytes());
        exts.extend_from_slice(&32u16.to_be_bytes());
        exts.extend_from_slice(&pub_key);

        let mut body = Vec::with_capacity(96 + exts.len());
        body.extend_from_slice(&[0x03, 0x03]); // legacy_version TLS 1.2
        body.extend_from_slice(&client_random);
        body.push(32);
        body.extend_from_slice(&session_id);
        body.extend_from_slice(&2u16.to_be_bytes());
        body.extend_from_slice(&TLS_CIPHER_CHACHA20_POLY1305_SHA256.to_be_bytes());
        body.extend_from_slice(&[0x01, 0x00]); // legacy_compression_methods = null
        body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
        body.extend_from_slice(&exts);

        let mut hs = Vec::with_capacity(4 + body.len());
        hs.push(0x01); // ClientHello
        let blen = body.len();
        hs.push(((blen >> 16) & 0xFF) as u8);
        hs.push(((blen >> 8) & 0xFF) as u8);
        hs.push((blen & 0xFF) as u8);
        hs.extend_from_slice(&body);

        self.transcript.update(&hs);

        self.tx_pending.push(TLS_CONTENT_HANDSHAKE);
        self.tx_pending.extend_from_slice(&[0x03, 0x01]);
        self.tx_pending.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        self.tx_pending.extend_from_slice(&hs);
        self.state = TlsState::AwaitServerHello;
    }

    /// Feeds raw bytes received from TCP into the TLS 1.3 state machine.
    pub fn feed_wire_bytes(&mut self, data: &[u8]) -> Result<(), TlsError> {
        self.wire_rx.extend_from_slice(data);

        while self.wire_rx.len() >= 5 {
            let ctype = self.wire_rx[0];
            let rec_len = u16::from_be_bytes([self.wire_rx[3], self.wire_rx[4]]) as usize;
            if rec_len > 18432 {
                return Err(TlsError::MalformedHandshake("record exceeds RFC 8446 max"));
            }
            if self.wire_rx.len() < 5 + rec_len {
                break;
            }
            let mut hdr = [0u8; 5];
            hdr.copy_from_slice(&self.wire_rx[0..5]);
            let payload: Vec<u8> = self.wire_rx[5..5 + rec_len].to_vec();
            self.wire_rx.drain(0..5 + rec_len);

            self.handle_record(ctype, &hdr, &payload)?;
        }
        Ok(())
    }

    fn handle_record(&mut self, ctype: u8, hdr: &[u8; 5], payload: &[u8]) -> Result<(), TlsError> {
        if ctype == TLS_CONTENT_CHANGE_CIPHER_SPEC {
            return Ok(()); // Ignored in TLS 1.3 per RFC 8446 §5
        }
        if ctype == TLS_CONTENT_ALERT {
            if payload.len() >= 2 {
                if payload[0] == 1 && payload[1] == 0 {
                    self.peer_closed = true;
                    return Ok(());
                }
                return Err(TlsError::Alert(payload[0], payload[1]));
            }
            return Err(TlsError::Alert(2, 10));
        }

        match self.state {
            TlsState::AwaitServerHello => {
                if ctype != TLS_CONTENT_HANDSHAKE {
                    return Err(TlsError::UnexpectedRecord(ctype));
                }
                self.process_server_hello(payload)
            }
            TlsState::AwaitServerFinished => {
                if ctype != TLS_CONTENT_APPLICATION_DATA {
                    return Err(TlsError::UnexpectedRecord(ctype));
                }
                let keys = self.s_hs_keys.as_mut().ok_or(TlsError::DecryptFailed)?;
                let nonce = keys.next_nonce();
                let mut inner =
                    chacha20_poly1305_open(&keys.key, &nonce, hdr, payload).ok_or(TlsError::DecryptFailed)?;
                let inner_type = strip_inner_plaintext(&mut inner).ok_or(TlsError::DecryptFailed)?;
                if inner_type == TLS_CONTENT_ALERT {
                    if inner.len() >= 2 {
                        return Err(TlsError::Alert(inner[0], inner[1]));
                    }
                    return Err(TlsError::Alert(2, 10));
                }
                if inner_type != TLS_CONTENT_HANDSHAKE {
                    return Err(TlsError::UnexpectedRecord(inner_type));
                }
                self.hs_reasm.extend_from_slice(&inner);
                self.drain_encrypted_handshake()
            }
            TlsState::Established => {
                if ctype != TLS_CONTENT_APPLICATION_DATA {
                    return Err(TlsError::UnexpectedRecord(ctype));
                }
                let keys = self.s_app_keys.as_mut().ok_or(TlsError::DecryptFailed)?;
                let nonce = keys.next_nonce();
                let mut inner =
                    chacha20_poly1305_open(&keys.key, &nonce, hdr, payload).ok_or(TlsError::DecryptFailed)?;
                let inner_type = strip_inner_plaintext(&mut inner).ok_or(TlsError::DecryptFailed)?;
                match inner_type {
                    TLS_CONTENT_APPLICATION_DATA => {
                        self.app_rx.extend_from_slice(&inner);
                        Ok(())
                    }
                    TLS_CONTENT_HANDSHAKE => {
                        // Post-handshake messages (e.g., Nginx NewSessionTicket) are valid & ignored
                        Ok(())
                    }
                    TLS_CONTENT_ALERT => {
                        if inner.len() >= 2 && inner[1] == 0 {
                            self.peer_closed = true;
                            self.state = TlsState::Closed;
                            Ok(())
                        } else if inner.len() >= 2 {
                            Err(TlsError::Alert(inner[0], inner[1]))
                        } else {
                            self.peer_closed = true;
                            Ok(())
                        }
                    }
                    other => Err(TlsError::UnexpectedRecord(other)),
                }
            }
            TlsState::Init | TlsState::Closed => Ok(()),
        }
    }

    fn process_server_hello(&mut self, hs: &[u8]) -> Result<(), TlsError> {
        if hs.len() < 42 || hs[0] != 0x02 {
            return Err(TlsError::MalformedHandshake("expected ServerHello"));
        }
        let body_len = ((hs[1] as usize) << 16) | ((hs[2] as usize) << 8) | (hs[3] as usize);
        if 4 + body_len > hs.len() {
            return Err(TlsError::MalformedHandshake("truncated ServerHello"));
        }
        let msg = &hs[..4 + body_len];
        let body = &msg[4..];
        if body.len() < 38 || body[0..2] != [0x03, 0x03] {
            return Err(TlsError::MalformedHandshake("invalid ServerHello legacy_version"));
        }
        if body[2..34] == HELLO_RETRY_RANDOM {
            return Err(TlsError::HelloRetryUnsupported);
        }
        let sid_len = body[34] as usize;
        let off = 35 + sid_len;
        if off + 5 > body.len() {
            return Err(TlsError::MalformedHandshake("ServerHello session_id overflow"));
        }
        if body[off + 2] != 0 {
            return Err(TlsError::MalformedHandshake("non-null legacy_compression_method"));
        }
        let cipher = u16::from_be_bytes([body[off], body[off + 1]]);
        if cipher != TLS_CIPHER_CHACHA20_POLY1305_SHA256 {
            return Err(TlsError::UnsupportedCipher(cipher));
        }
        self.cipher_suite = cipher;
        let exts_len = u16::from_be_bytes([body[off + 3], body[off + 4]]) as usize;
        if off + 5 + exts_len > body.len() {
            return Err(TlsError::MalformedHandshake("ServerHello exts overflow"));
        }
        let mut exts = &body[off + 5..off + 5 + exts_len];
        let mut saw_tls13 = false;
        let mut server_x25519 = None;
        while exts.len() >= 4 {
            let etype = u16::from_be_bytes([exts[0], exts[1]]);
            let elen = u16::from_be_bytes([exts[2], exts[3]]) as usize;
            if 4 + elen > exts.len() {
                break;
            }
            let eval = &exts[4..4 + elen];
            if etype == 0x002B && eval == [0x03, 0x04] {
                saw_tls13 = true;
            } else if etype == 0x0033 && eval.len() == 36 {
                let grp = u16::from_be_bytes([eval[0], eval[1]]);
                let klen = u16::from_be_bytes([eval[2], eval[3]]);
                if grp == TLS_GROUP_X25519 && klen == 32 {
                    let mut pk = [0u8; 32];
                    pk.copy_from_slice(&eval[4..36]);
                    server_x25519 = Some(pk);
                }
            }
            exts = &exts[4 + elen..];
        }
        if !saw_tls13 {
            return Err(TlsError::UnsupportedVersion);
        }
        let peer_pub = server_x25519.ok_or(TlsError::KeyExchangeFailed)?;
        let shared =
            x25519_diffie_hellman(&self.client_priv, &peer_pub).ok_or(TlsError::KeyExchangeFailed)?;

        self.transcript.update(msg);
        let ch_sh_hash = self.transcript.clone().finalize();

        let empty_hash = Sha256::digest(b"");
        let early_secret = hkdf_extract(&[0u8; 32], &[0u8; 32]);
        let mut derived_early = [0u8; 32];
        hkdf_expand_label(&early_secret, b"derived", &empty_hash, &mut derived_early);

        self.handshake_secret = hkdf_extract(&derived_early, &shared);
        hkdf_expand_label(&self.handshake_secret, b"c hs traffic", &ch_sh_hash, &mut self.c_hs_secret);
        hkdf_expand_label(&self.handshake_secret, b"s hs traffic", &ch_sh_hash, &mut self.s_hs_secret);

        self.c_hs_keys = Some(TrafficKeys::from_secret(&self.c_hs_secret));
        self.s_hs_keys = Some(TrafficKeys::from_secret(&self.s_hs_secret));
        self.hs_stage = ServerHsStage::ExpectEncryptedExtensions;
        self.state = TlsState::AwaitServerFinished;
        Ok(())
    }

    fn drain_encrypted_handshake(&mut self) -> Result<(), TlsError> {
        while self.hs_reasm.len() >= 4 {
            let htype = self.hs_reasm[0];
            let hlen = ((self.hs_reasm[1] as usize) << 16)
                | ((self.hs_reasm[2] as usize) << 8)
                | (self.hs_reasm[3] as usize);
            if self.hs_reasm.len() < 4 + hlen {
                break;
            }
            let full_msg: Vec<u8> = self.hs_reasm[..4 + hlen].to_vec();
            self.hs_reasm.drain(0..4 + hlen);
            let body = &full_msg[4..];

            match (self.hs_stage, htype) {
                (ServerHsStage::ExpectEncryptedExtensions, 8) => {
                    // EncryptedExtensions (RFC 8446 §4.3.1 — MUST be first encrypted handshake msg)
                    self.transcript.update(&full_msg);
                    self.hs_stage = ServerHsStage::ExpectCertificate;
                }
                (ServerHsStage::ExpectCertificate, 13) => {
                    // Optional CertificateRequest before server Certificate
                    self.transcript.update(&full_msg);
                }
                (ServerHsStage::ExpectCertificate, 11) => {
                    // Certificate: parse full chain, verify Root CA + BasicConstraints + expiry + signatures + SAN
                    let (leaf_info, leaf_pk) =
                        parse_and_verify_tls13_certificate_message(body, &self.hostname, self.now_unix)?;
                    self.peer_cert = Some(leaf_info);
                    self.peer_leaf_pk = Some(leaf_pk);
                    self.transcript.update(&full_msg);
                    self.hs_stage = ServerHsStage::ExpectCertificateVerify;
                }
                (ServerHsStage::ExpectCertificateVerify, 15) => {
                    // CertificateVerify (RFC 8446 §4.4.3): cryptographically verify server signature!
                    if body.len() < 4 {
                        return Err(TlsError::MalformedHandshake("short CertificateVerify"));
                    }
                    let alg = u16::from_be_bytes([body[0], body[1]]);
                    let sig_len = u16::from_be_bytes([body[2], body[3]]) as usize;
                    if 4 + sig_len > body.len() {
                        return Err(TlsError::MalformedHandshake("truncated CertificateVerify sig"));
                    }
                    let sig = &body[4..4 + sig_len];
                    let pre_cv_hash = self.transcript.clone().finalize();
                    let leaf_pk = self.peer_leaf_pk.as_ref().ok_or(TlsError::MalformedCertificate)?;
                    if !verify_tls13_certificate_verify(leaf_pk, alg, &pre_cv_hash, sig) {
                        return Err(TlsError::BadCertificateVerify);
                    }
                    self.cert_verify_alg = alg;
                    self.cert_verify_ok = true;
                    self.transcript.update(&full_msg);
                    self.hs_stage = ServerHsStage::ExpectFinished;
                }
                (ServerHsStage::ExpectFinished, 20) => {
                    // Server Finished: verify HMAC-SHA256 over transcript BEFORE Server Finished!
                    if body.len() != 32 {
                        return Err(TlsError::BadFinishedMac);
                    }
                    let pre_sf_hash = self.transcript.clone().finalize();
                    let mut s_fin_key = [0u8; 32];
                    hkdf_expand_label(&self.s_hs_secret, b"finished", b"", &mut s_fin_key);
                    let expected = hmac_sha256(&s_fin_key, &pre_sf_hash);
                    if !ct_eq(&expected, body) {
                        return Err(TlsError::BadFinishedMac);
                    }
                    if self.peer_cert.is_none() || !self.cert_verify_ok {
                        return Err(TlsError::BadCertificateVerify);
                    }

                    // Update transcript with Server Finished -> derive Application Secrets
                    self.transcript.update(&full_msg);
                    let sf_hash = self.transcript.clone().finalize();

                    let empty_hash = Sha256::digest(b"");
                    let mut derived_hs = [0u8; 32];
                    hkdf_expand_label(&self.handshake_secret, b"derived", &empty_hash, &mut derived_hs);
                    let master_secret = hkdf_extract(&derived_hs, &[0u8; 32]);

                    let mut c_app_secret = [0u8; 32];
                    let mut s_app_secret = [0u8; 32];
                    hkdf_expand_label(&master_secret, b"c ap traffic", &sf_hash, &mut c_app_secret);
                    hkdf_expand_label(&master_secret, b"s ap traffic", &sf_hash, &mut s_app_secret);
                    self.c_app_keys = Some(TrafficKeys::from_secret(&c_app_secret));
                    self.s_app_keys = Some(TrafficKeys::from_secret(&s_app_secret));

                    // Emit ChangeCipherSpec (middlebox compat) + Encrypted Client Finished
                    let mut c_fin_key = [0u8; 32];
                    hkdf_expand_label(&self.c_hs_secret, b"finished", b"", &mut c_fin_key);
                    let c_verify = hmac_sha256(&c_fin_key, &sf_hash);
                    let mut c_fin_inner = Vec::with_capacity(37);
                    c_fin_inner.extend_from_slice(&[20, 0, 0, 32]);
                    c_fin_inner.extend_from_slice(&c_verify);
                    c_fin_inner.push(TLS_CONTENT_HANDSHAKE);

                    self.tx_pending.extend_from_slice(&[
                        TLS_CONTENT_CHANGE_CIPHER_SPEC,
                        0x03,
                        0x03,
                        0x00,
                        0x01,
                        0x01,
                    ]);
                    let c_hs = self.c_hs_keys.as_mut().ok_or(TlsError::DecryptFailed)?;
                    let rec = seal_tls13_record(c_hs, &c_fin_inner);
                    self.tx_pending.extend_from_slice(&rec);
                    self.hs_stage = ServerHsStage::Done;
                    self.state = TlsState::Established;
                    break;
                }
                _ => {
                    return Err(TlsError::MalformedHandshake(
                        "unexpected or out-of-order TLS 1.3 handshake message",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Encrypts application bytes into TLS 1.3 `ApplicationData` records and queues them for TX.
    pub fn write_app_data(&mut self, data: &[u8]) -> Result<(), TlsError> {
        if self.state != TlsState::Established {
            return Err(TlsError::NotEstablished);
        }
        let keys = self.c_app_keys.as_mut().ok_or(TlsError::NotEstablished)?;
        for chunk in data.chunks(16384) {
            let mut inner = Vec::with_capacity(chunk.len() + 1);
            inner.extend_from_slice(chunk);
            inner.push(TLS_CONTENT_APPLICATION_DATA);
            let rec = seal_tls13_record(keys, &inner);
            self.tx_pending.extend_from_slice(&rec);
        }
        Ok(())
    }

    /// Queues an encrypted TLS 1.3 `close_notify` alert.
    pub fn queue_close_notify(&mut self) {
        if self.state == TlsState::Established
            && let Some(keys) = self.c_app_keys.as_mut()
        {
            let inner = [1u8, 0u8, TLS_CONTENT_ALERT];
            let rec = seal_tls13_record(keys, &inner);
            self.tx_pending.extend_from_slice(&rec);
            self.state = TlsState::Closed;
        }
    }
}

fn seal_tls13_record(keys: &mut TrafficKeys, inner_plaintext: &[u8]) -> Vec<u8> {
    let ct_len = inner_plaintext.len() + 16;
    let hdr = [
        TLS_CONTENT_APPLICATION_DATA,
        0x03,
        0x03,
        ((ct_len >> 8) & 0xFF) as u8,
        (ct_len & 0xFF) as u8,
    ];
    let nonce = keys.next_nonce();
    let ct = chacha20_poly1305_seal(&keys.key, &nonce, &hdr, inner_plaintext);
    let mut rec = Vec::with_capacity(5 + ct.len());
    rec.extend_from_slice(&hdr);
    rec.extend_from_slice(&ct);
    rec
}

fn strip_inner_plaintext(buf: &mut Vec<u8>) -> Option<u8> {
    while let Some(&last) = buf.last() {
        buf.pop();
        if last != 0 {
            return Some(last);
        }
    }
    None
}

// =============================================================================
// ASN.1 DER X.509 LEAF PARSER & RFC 6125 HOSTNAME / SAN VALIDATOR
// =============================================================================

type DerTlv<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);

fn read_der_tlv(data: &[u8]) -> Option<DerTlv<'_>> {
    if data.len() < 2 {
        return None;
    }
    let tag = data[0];
    let l0 = data[1];
    let (len, hdr_len) = if (l0 & 0x80) == 0 {
        (l0 as usize, 2usize)
    } else {
        let nbytes = (l0 & 0x7F) as usize;
        if nbytes == 0 || nbytes > 4 || 2 + nbytes > data.len() {
            return None;
        }
        let mut len = 0usize;
        for i in 0..nbytes {
            len = (len << 8) | (data[2 + i] as usize);
        }
        (len, 2 + nbytes)
    };
    let end = hdr_len.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    let raw_tlv = &data[..end];
    let val = &data[hdr_len..end];
    let rest = &data[end..];
    Some((tag, val, rest, raw_tlv))
}

fn extract_cn_from_name(name_seq: &[u8]) -> String {
    // Name ::= SEQUENCE OF RelativeDistinguishedName (SET OF AttributeTypeAndValue)
    let mut cur = name_seq;
    while !cur.is_empty() {
        let Some((tag, set_val, rest, _)) = read_der_tlv(cur) else {
            break;
        };
        cur = rest;
        if tag != 0x31 {
            continue;
        }
        let mut set_cur = set_val;
        while !set_cur.is_empty() {
            let Some((stag, atv_val, srest, _)) = read_der_tlv(set_cur) else {
                break;
            };
            set_cur = srest;
            if stag != 0x30 {
                continue;
            }
            let Some((oid_tag, oid_val, after_oid, _)) = read_der_tlv(atv_val) else {
                continue;
            };
            // OID 2.5.4.3 = commonName ([0x55, 0x04, 0x03])
            if oid_tag == 0x06 && oid_val == [0x55, 0x04, 0x03]
                && let Some((_, str_val, _, _)) = read_der_tlv(after_oid)
                && let Ok(s) = core::str::from_utf8(str_val)
            {
                return s.to_string();
            }
        }
    }
    String::new()
}

fn extract_san_dns_names(exts_seq: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut cur = exts_seq;
    while !cur.is_empty() {
        let Some((tag, ext_val, rest, _)) = read_der_tlv(cur) else {
            break;
        };
        cur = rest;
        if tag != 0x30 {
            continue;
        }
        let Some((oid_tag, oid_val, mut after_oid, _)) = read_der_tlv(ext_val) else {
            continue;
        };
        // OID 2.5.29.17 = subjectAltName ([0x55, 0x1D, 0x11])
        if oid_tag == 0x06 && oid_val == [0x55, 0x1D, 0x11] {
            // Optional BOOLEAN critical
            if let Some((nt, _, nr, _)) = read_der_tlv(after_oid)
                && nt == 0x01
            {
                after_oid = nr;
            }
            if let Some((0x04, octets, _, _)) = read_der_tlv(after_oid)
                && let Some((0x30, mut gen_names, _, _)) = read_der_tlv(octets)
            {
                while !gen_names.is_empty() {
                    let Some((gtag, gval, grest, _)) = read_der_tlv(gen_names) else {
                        break;
                    };
                    gen_names = grest;
                    // [2] IMPLICIT IA5String = dNSName (tag 0x82)
                    if gtag == 0x82
                        && let Ok(dns) = core::str::from_utf8(gval)
                    {
                        names.push(dns.to_string());
                    }
                }
            }
        }
    }
    names
}

/// Parses an X.509 DER leaf certificate and verifies RFC 6125 hostname matching.
pub fn parse_x509_leaf(der: &[u8], expected_host: &str) -> Result<X509LeafInfo, TlsError> {
    let (0x30, cert_val, _, _) = read_der_tlv(der).ok_or(TlsError::MalformedCertificate)? else {
        return Err(TlsError::MalformedCertificate);
    };
    let (0x30, mut tbs, _, _) = read_der_tlv(cert_val).ok_or(TlsError::MalformedCertificate)? else {
        return Err(TlsError::MalformedCertificate);
    };

    // Optional [0] EXPLICIT version
    if let Some((0xA0, _, rest, _)) = read_der_tlv(tbs) {
        tbs = rest;
    }
    // serialNumber
    let (_, _, rest, _) = read_der_tlv(tbs).ok_or(TlsError::MalformedCertificate)?;
    // signature AlgorithmIdentifier
    let (_, _, rest, _) = read_der_tlv(rest).ok_or(TlsError::MalformedCertificate)?;
    // issuer Name
    let (0x30, issuer_val, rest, _) = read_der_tlv(rest).ok_or(TlsError::MalformedCertificate)?
    else {
        return Err(TlsError::MalformedCertificate);
    };
    let issuer_cn = extract_cn_from_name(issuer_val);
    // validity
    let (_, _, rest, _) = read_der_tlv(rest).ok_or(TlsError::MalformedCertificate)?;
    // subject Name
    let (0x30, subject_val, rest, _) = read_der_tlv(rest).ok_or(TlsError::MalformedCertificate)?
    else {
        return Err(TlsError::MalformedCertificate);
    };
    let subject_cn = extract_cn_from_name(subject_val);
    // subjectPublicKeyInfo
    let (0x30, _, mut rest, spki_raw) = read_der_tlv(rest).ok_or(TlsError::MalformedCertificate)?
    else {
        return Err(TlsError::MalformedCertificate);
    };
    let spki_sha256 = Sha256::digest(spki_raw);

    let mut san_dns = Vec::new();
    while !rest.is_empty() {
        let Some((tag, val, next, _)) = read_der_tlv(rest) else {
            break;
        };
        rest = next;
        if tag == 0xA3
            && let Some((0x30, exts_val, _, _)) = read_der_tlv(val)
        {
            san_dns = extract_san_dns_names(exts_val);
        }
    }

    let matched = match_rfc6125_hostname(expected_host, &san_dns, &subject_cn)
        .ok_or(TlsError::HostnameMismatch)?;

    Ok(X509LeafInfo {
        subject_cn,
        issuer_cn,
        san_dns,
        matched_name: matched,
        spki_sha256,
        der_len: der.len(),
    })
}

fn parse_and_verify_tls13_certificate_message(
    body: &[u8],
    expected_host: &str,
    now_unix: u64,
) -> Result<(X509LeafInfo, CertPublicKey), TlsError> {
    if body.len() < 4 {
        return Err(TlsError::MalformedCertificate);
    }
    let ctx_len = body[0] as usize;
    let off = 1 + ctx_len;
    if off + 3 > body.len() {
        return Err(TlsError::MalformedCertificate);
    }
    let list_len = ((body[off] as usize) << 16)
        | ((body[off + 1] as usize) << 8)
        | (body[off + 2] as usize);
    if off + 3 + list_len > body.len() || list_len < 5 {
        return Err(TlsError::MalformedCertificate);
    }
    let mut list = &body[off + 3..off + 3 + list_len];
    let mut der_certs: Vec<&[u8]> = Vec::new();
    while list.len() >= 5 {
        let cert_len = ((list[0] as usize) << 16) | ((list[1] as usize) << 8) | (list[2] as usize);
        if 3 + cert_len + 2 > list.len() || cert_len == 0 {
            break;
        }
        let cert_der = &list[3..3 + cert_len];
        let ext_len = u16::from_be_bytes([list[3 + cert_len], list[4 + cert_len]]) as usize;
        if 5 + cert_len + ext_len > list.len() {
            break;
        }
        der_certs.push(cert_der);
        list = &list[5 + cert_len + ext_len..];
    }
    if der_certs.is_empty() {
        return Err(TlsError::MalformedCertificate);
    }
    let leaf_info = parse_x509_leaf(der_certs[0], expected_host)?;
    let leaf_pk = verify_x509_chain(&der_certs, now_unix).map_err(|e| match e {
        ChainVerifyError::MalformedCert => TlsError::MalformedCertificate,
        ChainVerifyError::SelfSignedUntrusted => TlsError::SelfSignedUntrusted,
        ChainVerifyError::Expired => TlsError::CertificateExpired,
        ChainVerifyError::NotYetValid => TlsError::CertificateNotYetValid,
        ChainVerifyError::NotACa | ChainVerifyError::BrokenChainLink | ChainVerifyError::BadChainSignature => {
            TlsError::BadChainSignature
        }
        ChainVerifyError::UntrustedRootCa => TlsError::UntrustedIssuer,
    })?;
    Ok((leaf_info, leaf_pk))
}

/// RFC 6125 hostname matching (exact or left-most single-label wildcard `*.example.com`).
pub fn match_rfc6125_hostname(
    host: &str,
    san_dns: &[String],
    subject_cn: &str,
) -> Option<String> {
    if !san_dns.is_empty() {
        for pat in san_dns {
            if dns_pattern_matches(pat, host) {
                return Some(pat.clone());
            }
        }
        None
    } else if !subject_cn.is_empty() && dns_pattern_matches(subject_cn, host) {
        Some(String::from(subject_cn))
    } else {
        None
    }
}

pub fn dns_pattern_matches(pattern: &str, host: &str) -> bool {
    if pattern.eq_ignore_ascii_case(host) {
        return true;
    }
    if let Some(suffix) = pattern.strip_prefix("*.")
        && let Some((first_label, rest)) = host.split_once('.')
        && !first_label.is_empty()
        && !first_label.contains('.')
        && rest.eq_ignore_ascii_case(suffix)
    {
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6125_san_wildcard_and_client_hello_framing() {
        let sans = alloc::vec![String::from("*.ammqr.org"), String::from("ammqr.org")];
        assert_eq!(
            match_rfc6125_hostname("ammqr.org", &sans, "webdisk.ammqr.org"),
            Some(String::from("ammqr.org"))
        );
        assert_eq!(
            match_rfc6125_hostname("cdn.ammqr.org", &sans, ""),
            Some(String::from("*.ammqr.org"))
        );
        assert_eq!(match_rfc6125_hostname("a.b.ammqr.org", &sans, ""), None);
        assert_eq!(match_rfc6125_hostname("evil.org", &sans, ""), None);

        let mut cli = Tls13Client::new("ammqr.org", [0x11; 32], [0x22; 32]);
        assert_eq!(cli.state(), TlsState::AwaitServerHello);
        let ch = cli.take_tx_bytes();
        assert_eq!(ch[0], TLS_CONTENT_HANDSHAKE);
        assert_eq!(ch[5], 0x01); // ClientHello
        assert!(ch.windows(9).any(|w| w == b"ammqr.org"));
    }

    #[test]
    fn tls13_strict_handshake_fsm_rejects_out_of_order_and_duplicate_messages() {
        let mut cli = Tls13Client::new("ammqr.org", [0x11; 32], [0x22; 32]);
        cli.state = TlsState::AwaitServerFinished;
        cli.hs_stage = ServerHsStage::ExpectEncryptedExtensions;

        // Receiving Certificate (11) BEFORE EncryptedExtensions (8) MUST fail!
        cli.hs_reasm.extend_from_slice(&[11, 0, 0, 4, 0, 0, 0, 0]);
        assert!(matches!(
            cli.drain_encrypted_handshake(),
            Err(TlsError::MalformedHandshake(_))
        ));

        // Receiving duplicate EncryptedExtensions (8, then 8 again) MUST fail!
        cli.hs_reasm.clear();
        cli.hs_stage = ServerHsStage::ExpectEncryptedExtensions;
        cli.hs_reasm.extend_from_slice(&[8, 0, 0, 2, 0, 0]);
        cli.hs_reasm.extend_from_slice(&[8, 0, 0, 2, 0, 0]);
        assert!(matches!(
            cli.drain_encrypted_handshake(),
            Err(TlsError::MalformedHandshake(_))
        ));
    }

    #[test]
    #[ignore = "live network wire test against https://ammqr.org:443"]
    fn live_tls13_https_and_ed25519_ota_against_ammqr_org() {
        extern crate std;
        use std::io::{Read, Write};
        use std::net::TcpStream;
        use std::time::Duration;

        use crate::crypto_ec::{decode_hex_array, verify_ed25519};
        use crate::http::{
            build_http_get, extract_json_object_raw, extract_json_str, http_response_is_complete,
            parse_http_response,
        };

        fn https_get(path: &str) -> (X509LeafInfo, crate::http::HttpResponse) {
            let mut tcp = TcpStream::connect("ammqr.org:443").expect("tcp connect ammqr.org:443");
            tcp.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut cli = Tls13Client::new("ammqr.org", [0x5Au8; 32], [0xA5u8; 32]);
            let ch = cli.take_tx_bytes();
            tcp.write_all(&ch).unwrap();

            let mut buf = [0u8; 4096];
            while !cli.is_established() {
                let n = tcp.read(&mut buf).expect("read handshake");
                assert!(n > 0, "EOF during TLS handshake");
                cli.feed_wire_bytes(&buf[..n]).expect("TLS handshake failed");
                let tx = cli.take_tx_bytes();
                if !tx.is_empty() {
                    tcp.write_all(&tx).unwrap();
                }
            }

            let req = build_http_get("ammqr.org", path, "Ammqr-OS-TLS13-Test/3.0.0");
            cli.write_app_data(&req).unwrap();
            let tx = cli.take_tx_bytes();
            tcp.write_all(&tx).unwrap();

            let mut http_raw = Vec::new();
            while !cli.is_peer_closed() && !http_response_is_complete(&http_raw) {
                match tcp.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        cli.feed_wire_bytes(&buf[..n]).expect("TLS decrypt failed");
                        http_raw.extend_from_slice(&cli.take_app_rx());
                    }
                    Err(_) => break,
                }
            }
            let cert = cli.peer_cert().cloned().expect("peer cert");
            let resp = parse_http_response(&http_raw).expect("parse HTTP response");
            (cert, resp)
        }

        // 1. Live HTTPS /api/v1/health
        let (cert, health) = https_get("/api/v1/health");
        assert_eq!(health.status_code, 200);
        assert_eq!(cert.matched_name, "ammqr.org");
        let hbody = health.body_str().unwrap();
        assert!(hbody.contains("\"service\":\"ammqr.org\""), "body={hbody}");

        // 2. Live HTTPS /api/v1/ota/manifest + REAL Ed25519 signature verification!
        let (_, ota) = https_get("/api/v1/ota/manifest?arch=x86_64");
        assert_eq!(ota.status_code, 200);
        let obody = ota.body_str().unwrap();
        let manifest_raw = extract_json_object_raw(obody, "manifest").expect("manifest json");
        let sig_hex = extract_json_str(obody, "signature_hex").expect("signature_hex");
        let pk_hex = extract_json_str(obody, "public_key_hex").expect("public_key_hex");
        let pk: [u8; 32] = decode_hex_array(pk_hex).expect("pk hex");
        let sig: [u8; 64] = decode_hex_array(sig_hex).expect("sig hex");
        assert!(
            verify_ed25519(&pk, manifest_raw.as_bytes(), &sig),
            "Live Ed25519 OTA manifest signature verification FAILED!"
        );
    }
}
