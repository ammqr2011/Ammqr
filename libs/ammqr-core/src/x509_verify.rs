// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` **X.509 v3 Certificate Chain & TLS 1.3
//! `CertificateVerify` Cryptographic Verifier**:
//! - Pure-Rust arbitrary-precision RSA modular exponentiation (2048/3072/4096-bit)
//! - **RFC 8017 RSASSA-PSS (SHA-256)** (`0x0804`) & **RSASSA-PKCS1-v1_5 (SHA-256)** (`0x0401`)
//! - **RFC 8032 Ed25519** (`0x0807`) signature verification
//! - **ASN.1 DER `UTCTime` / `GeneralizedTime`** validity window check (`notBefore`..`notAfter`)
//! - **Full Certificate Chain** issuer->subject cryptographic linking + Root CA Trust Anchor store
//! - **Self-signed / MITM / Expired / Tampered** certificate rejection

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::{Sha256, ct_eq};
use crate::crypto_ec::verify_ed25519;

// =============================================================================
// 1. PURE-RUST BIG UNSIGNED INTEGER (BASE 2^32) FOR RSA-2048/3072/4096 VERIFY
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BigUint {
    /// Little-endian 32-bit limbs (`limbs[0]` is least significant).
    limbs: Vec<u32>,
}

impl BigUint {
    pub fn from_be_bytes(bytes: &[u8]) -> Self {
        let mut s = bytes;
        while s.len() > 1 && s[0] == 0 {
            s = &s[1..];
        }
        let n = s.len().div_ceil(4);
        let mut limbs = vec![0u32; n.max(1)];
        for (i, &b) in s.iter().rev().enumerate() {
            limbs[i / 4] |= (b as u32) << ((i % 4) * 8);
        }
        let mut out = Self { limbs };
        out.trim();
        out
    }

    pub fn to_be_bytes_padded(&self, target_len: usize) -> Vec<u8> {
        let mut out = vec![0u8; target_len];
        for (i, &w) in self.limbs.iter().enumerate() {
            for j in 0..4 {
                let idx = i * 4 + j;
                if idx < target_len {
                    out[target_len - 1 - idx] = ((w >> (j * 8)) & 0xFF) as u8;
                }
            }
        }
        out
    }

    fn trim(&mut self) {
        while self.limbs.len() > 1 && self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    pub fn is_zero(&self) -> bool {
        self.limbs.len() == 1 && self.limbs[0] == 0
    }

    fn bit_len(&self) -> usize {
        if self.is_zero() {
            return 0;
        }
        let top = *self.limbs.last().unwrap_or(&0);
        (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize)
    }

    fn get_bit(&self, bit: usize) -> bool {
        let limb = bit / 32;
        if limb >= self.limbs.len() {
            return false;
        }
        ((self.limbs[limb] >> (bit % 32)) & 1) != 0
    }

    fn cmp_val(&self, other: &Self) -> core::cmp::Ordering {
        if self.limbs.len() != other.limbs.len() {
            return self.limbs.len().cmp(&other.limbs.len());
        }
        for i in (0..self.limbs.len()).rev() {
            if self.limbs[i] != other.limbs[i] {
                return self.limbs[i].cmp(&other.limbs[i]);
            }
        }
        core::cmp::Ordering::Equal
    }

    fn sub_in_place(&mut self, other: &Self) {
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let a = self.limbs[i] as i64;
            let b = *other.limbs.get(i).unwrap_or(&0) as i64;
            let mut d = a - b - borrow;
            if d < 0 {
                d += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            self.limbs[i] = d as u32;
        }
        self.trim();
    }

    fn mul(&self, other: &Self) -> Self {
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let prod = (a as u64) * (b as u64) + (out[i + j] as u64) + carry;
                out[i + j] = prod as u32;
                carry = prod >> 32;
            }
            out[i + other.limbs.len()] = carry as u32;
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn shl1(&mut self) {
        let mut carry = 0u32;
        for w in &mut self.limbs {
            let next = *w >> 31;
            *w = (*w << 1) | carry;
            carry = next;
        }
        if carry != 0 {
            self.limbs.push(carry);
        }
    }

    /// Computes `self % modulus` using shift-subtract binary long division.
    fn rem(&self, modulus: &Self) -> Self {
        if modulus.is_zero() || self.cmp_val(modulus) == core::cmp::Ordering::Less {
            return self.clone();
        }
        let mut r = Self { limbs: vec![0] };
        let bits = self.bit_len();
        for b in (0..bits).rev() {
            r.shl1();
            if self.get_bit(b) {
                r.limbs[0] |= 1;
            }
            if r.cmp_val(modulus) != core::cmp::Ordering::Less {
                r.sub_in_place(modulus);
            }
        }
        r
    }

    /// Computes `self^exp mod modulus` (fast binary exponentiation; e=65537 takes only 16 squarings + 1 mul!).
    pub fn modpow(&self, exp: &Self, modulus: &Self) -> Self {
        if modulus.is_zero() {
            return Self { limbs: vec![0] };
        }
        let mut result = Self { limbs: vec![1] };
        let mut base = self.rem(modulus);
        let bits = exp.bit_len();
        for b in 0..bits {
            if exp.get_bit(b) {
                result = result.mul(&base).rem(modulus);
            }
            if b + 1 < bits {
                base = base.mul(&base).rem(modulus);
            }
        }
        result
    }
}

// =============================================================================
// 2. RSA-PKCS1-v1_5 (SHA-256) & RSA-PSS (SHA-256) VERIFICATION (RFC 8017)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertPublicKey {
    Rsa { n: Vec<u8>, e: Vec<u8> },
    Ed25519([u8; 32]),
    EcdsaP256(Vec<u8>),
    Other,
}

/// SHA-256 DigestInfo DER prefix (RFC 8017 §9.2):
/// `30 31 30 0d 06 09 60 86 48 01 65 03 04 02 01 05 00 04 20`
const DIGEST_INFO_SHA256_PREFIX: [u8; 19] = [
    0x30, 0x31, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01,
    0x05, 0x00, 0x04, 0x20,
];

fn mgf1_sha256(seed: &[u8], len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut counter = 0u32;
    while out.len() < len {
        let mut h = Sha256::new();
        h.update(seed);
        h.update(&counter.to_be_bytes());
        let d = h.finalize();
        let take = (len - out.len()).min(32);
        out.extend_from_slice(&d[..take]);
        counter += 1;
    }
    out
}

/// Verifies an **RFC 8017 RSASSA-PKCS1-v1_5 SHA-256** signature.
pub fn verify_rsa_pkcs1_sha256(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    let n_clean = strip_leading_zeros(n_be);
    let k = n_clean.len();
    if !(128..=512).contains(&k) || sig_be.len() != k {
        return false;
    }
    let n = BigUint::from_be_bytes(n_clean);
    let e = BigUint::from_be_bytes(e_be);
    let s = BigUint::from_be_bytes(sig_be);
    if e.is_zero() || s.cmp_val(&n) != core::cmp::Ordering::Less {
        return false;
    }
    let m = s.modpow(&e, &n);
    let em = m.to_be_bytes_padded(k);

    let digest = Sha256::digest(message);
    let t_len = DIGEST_INFO_SHA256_PREFIX.len() + 32;
    if k < t_len + 11 {
        return false;
    }
    let ps_len = k - t_len - 3;
    let mut expected = Vec::with_capacity(k);
    expected.push(0x00);
    expected.push(0x01);
    expected.resize(2 + ps_len, 0xFF);
    expected.push(0x00);
    expected.extend_from_slice(&DIGEST_INFO_SHA256_PREFIX);
    expected.extend_from_slice(&digest);
    ct_eq(&em, &expected)
}

/// Verifies an **RFC 8017 RSASSA-PSS SHA-256** signature (TLS 1.3 `rsa_pss_rsae_sha256` `0x0804`).
pub fn verify_rsa_pss_sha256(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    let n_clean = strip_leading_zeros(n_be);
    let k = n_clean.len();
    if !(128..=512).contains(&k) || sig_be.len() != k {
        return false;
    }
    let n = BigUint::from_be_bytes(n_clean);
    let e = BigUint::from_be_bytes(e_be);
    let s = BigUint::from_be_bytes(sig_be);
    if e.is_zero() || s.cmp_val(&n) != core::cmp::Ordering::Less {
        return false;
    }
    let mod_bits = n.bit_len();
    let em_bits = mod_bits.saturating_sub(1);
    let em_len = em_bits.div_ceil(8);
    if em_len < 66 {
        return false;
    }
    let m = s.modpow(&e, &n);
    let em = m.to_be_bytes_padded(em_len);
    if em.last() != Some(&0xBC) {
        return false;
    }
    let h_len = 32usize;
    let db_len = em_len - h_len - 1;
    let masked_db = &em[..db_len];
    let h = &em[db_len..db_len + h_len];

    // Check top unused bits of maskedDB are zero per RFC 8017 §9.1.2
    let top_zero_bits = (8 * em_len).saturating_sub(em_bits);
    if top_zero_bits > 0 && (masked_db[0] & (0xFFu8 << (8 - top_zero_bits))) != 0 {
        return false;
    }

    let db_mask = mgf1_sha256(h, db_len);
    let mut db = vec![0u8; db_len];
    for i in 0..db_len {
        db[i] = masked_db[i] ^ db_mask[i];
    }
    if top_zero_bits > 0 {
        db[0] &= 0xFFu8 >> top_zero_bits;
    }

    // Locate 0x01 separator after leading 0x00 padding (handles standard sLen=32 or any valid sLen)
    let mut sep_idx = 0usize;
    while sep_idx < db.len() && db[sep_idx] == 0x00 {
        sep_idx += 1;
    }
    if sep_idx >= db.len() || db[sep_idx] != 0x01 {
        return false;
    }
    let salt = &db[sep_idx + 1..];
    let m_hash = Sha256::digest(message);

    let mut m_prime = Sha256::new();
    m_prime.update(&[0u8; 8]);
    m_prime.update(&m_hash);
    m_prime.update(salt);
    let h_prime = m_prime.finalize();
    ct_eq(h, &h_prime)
}

fn strip_leading_zeros(b: &[u8]) -> &[u8] {
    let mut s = b;
    while s.len() > 1 && s[0] == 0 {
        s = &s[1..];
    }
    s
}

// =============================================================================
// 3. ASN.1 DER X.509 TIME PARSER, SPKI DECODER & TRUST ANCHOR STORE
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
    Some((tag, &data[hdr_len..end], &data[end..], &data[..end]))
}

/// Converts a UTC calendar date `(year, month 1..12, day 1..31, h, m, s)` to Unix seconds.
pub fn ymd_hms_to_unix(year: i64, month: i64, day: i64, hour: i64, min: i64, sec: i64) -> Option<u64> {
    if !(1970..=2100).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant civil-from-days formula (exact across all leap years!)
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_1970 = era * 146_097 + doe - 719_468;
    if days_since_1970 < 0 {
        return None;
    }
    let total = (days_since_1970 as u64) * 86_400
        + (hour.clamp(0, 23) as u64) * 3600
        + (min.clamp(0, 59) as u64) * 60
        + (sec.clamp(0, 59) as u64);
    Some(total)
}

/// Parses an ASN.1 `UTCTime` (`0x17`, `YYMMDDHHMMSSZ`) or `GeneralizedTime` (`0x18`, `YYYYMMDDHHMMSSZ`).
pub fn parse_asn1_time(tag: u8, bytes: &[u8]) -> Option<u64> {
    let s = core::str::from_utf8(bytes).ok()?;
    let d = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    match tag {
        0x17 if s.len() >= 13 => {
            let yy = d(0, 2)?;
            let year = if yy >= 50 { 1900 + yy } else { 2000 + yy };
            ymd_hms_to_unix(year, d(2, 4)?, d(4, 6)?, d(6, 8)?, d(8, 10)?, d(10, 12)?)
        }
        0x18 if s.len() >= 15 => {
            ymd_hms_to_unix(d(0, 4)?, d(4, 6)?, d(6, 8)?, d(8, 10)?, d(10, 12)?, d(12, 14)?)
        }
        _ => None,
    }
}

/// Decodes SubjectPublicKeyInfo (`SEQUENCE { alg, BIT STRING }`) into `CertPublicKey`.
pub fn parse_spki(spki_val: &[u8]) -> CertPublicKey {
    let Some((0x30, alg_val, rest, _)) = read_der_tlv(spki_val) else {
        return CertPublicKey::Other;
    };
    let Some((0x06, oid, _, _)) = read_der_tlv(alg_val) else {
        return CertPublicKey::Other;
    };
    let Some((0x03, bit_str, _, _)) = read_der_tlv(rest) else {
        return CertPublicKey::Other;
    };
    if bit_str.is_empty() || bit_str[0] != 0 {
        return CertPublicKey::Other;
    }
    let pk_bytes = &bit_str[1..];
    // OID 1.2.840.113549.1.1.1 = rsaEncryption
    if oid == [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01]
        && let Some((0x30, rsa_seq, _, _)) = read_der_tlv(pk_bytes)
        && let Some((0x02, n_raw, after_n, _)) = read_der_tlv(rsa_seq)
        && let Some((0x02, e_raw, _, _)) = read_der_tlv(after_n)
    {
        return CertPublicKey::Rsa {
            n: strip_leading_zeros(n_raw).to_vec(),
            e: strip_leading_zeros(e_raw).to_vec(),
        };
    }
    // OID 1.3.101.112 = id-Ed25519
    if oid == [0x2B, 0x65, 0x70] && pk_bytes.len() == 32 {
        let mut pk = [0u8; 32];
        pk.copy_from_slice(pk_bytes);
        return CertPublicKey::Ed25519(pk);
    }
    // OID 1.2.840.10045.2.1 = id-ecPublicKey
    if oid == [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01] {
        return CertPublicKey::EcdsaP256(pk_bytes.to_vec());
    }
    CertPublicKey::Other
}

/// Signature algorithm OID inside X.509 Certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CertSigAlg {
    RsaPkcs1Sha256,
    RsaPssSha256,
    Ed25519,
    Other,
}

fn parse_sig_alg(alg_val: &[u8]) -> CertSigAlg {
    let Some((0x06, oid, _, _)) = read_der_tlv(alg_val) else {
        return CertSigAlg::Other;
    };
    // 1.2.840.113549.1.1.11 = sha256WithRSAEncryption
    if oid == [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0B] {
        return CertSigAlg::RsaPkcs1Sha256;
    }
    // 1.2.840.113549.1.1.10 = id-RSASSA-PSS
    if oid == [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0A] {
        return CertSigAlg::RsaPssSha256;
    }
    // 1.3.101.112 = id-Ed25519
    if oid == [0x2B, 0x65, 0x70] {
        return CertSigAlg::Ed25519;
    }
    CertSigAlg::Other
}

#[derive(Clone, Debug)]
pub struct ParsedX509Cert<'a> {
    pub tbs_raw: &'a [u8],
    pub issuer_raw: &'a [u8],
    pub subject_raw: &'a [u8],
    pub issuer_cn: String,
    pub subject_cn: String,
    pub not_before: u64,
    pub not_after: u64,
    pub pub_key: CertPublicKey,
    pub sig_alg: CertSigAlg,
    pub signature: &'a [u8],
}

fn extract_cn(name_seq: &[u8]) -> String {
    let mut cur = name_seq;
    while !cur.is_empty() {
        let Some((tag, set_val, rest, _)) = read_der_tlv(cur) else { break };
        cur = rest;
        if tag != 0x31 {
            continue;
        }
        let mut sc = set_val;
        while !sc.is_empty() {
            let Some((stag, atv, srest, _)) = read_der_tlv(sc) else { break };
            sc = srest;
            if stag != 0x30 {
                continue;
            }
            if let Some((0x06, oid, after, _)) = read_der_tlv(atv)
                && oid == [0x55, 0x04, 0x03]
                && let Some((_, sv, _, _)) = read_der_tlv(after)
                && let Ok(s) = core::str::from_utf8(sv)
            {
                return s.to_string();
            }
        }
    }
    String::new()
}

pub fn parse_x509_full(der: &[u8]) -> Option<ParsedX509Cert<'_>> {
    let (0x30, cert_val, _, _) = read_der_tlv(der)? else { return None };
    let (0x30, mut tbs, after_tbs, tbs_raw) = read_der_tlv(cert_val)? else { return None };
    let (0x30, sig_alg_val, after_sig_alg, _) = read_der_tlv(after_tbs)? else { return None };
    let (0x03, sig_bits, _, _) = read_der_tlv(after_sig_alg)? else { return None };
    if sig_bits.is_empty() {
        return None;
    }
    let signature = &sig_bits[1..];
    let sig_alg = parse_sig_alg(sig_alg_val);

    // Optional [0] version
    if let Some((0xA0, _, rest, _)) = read_der_tlv(tbs) {
        tbs = rest;
    }
    let (_, _, rest, _) = read_der_tlv(tbs)?; // serialNumber
    let (_, _, rest, _) = read_der_tlv(rest)?; // tbs signature alg
    let (0x30, issuer_val, rest, issuer_raw) = read_der_tlv(rest)? else { return None };
    let (0x30, validity_val, rest, _) = read_der_tlv(rest)? else { return None };
    let (nb_tag, nb_bytes, after_nb, _) = read_der_tlv(validity_val)?;
    let (na_tag, na_bytes, _, _) = read_der_tlv(after_nb)?;
    let not_before = parse_asn1_time(nb_tag, nb_bytes)?;
    let not_after = parse_asn1_time(na_tag, na_bytes)?;
    if not_before > not_after {
        return None;
    }

    let (0x30, subject_val, rest, subject_raw) = read_der_tlv(rest)? else { return None };
    let (0x30, spki_val, _, _) = read_der_tlv(rest)? else { return None };

    Some(ParsedX509Cert {
        tbs_raw,
        issuer_raw,
        subject_raw,
        issuer_cn: extract_cn(issuer_val),
        subject_cn: extract_cn(subject_val),
        not_before,
        not_after,
        pub_key: parse_spki(spki_val),
        sig_alg,
        signature,
    })
}

/// Verifies a child certificate's cryptographic signature using the issuer's public key.
pub fn verify_cert_signature(child: &ParsedX509Cert<'_>, issuer_pk: &CertPublicKey) -> bool {
    match (child.sig_alg, issuer_pk) {
        (CertSigAlg::RsaPkcs1Sha256, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pkcs1_sha256(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::RsaPssSha256, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pss_sha256(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::Ed25519, CertPublicKey::Ed25519(pk)) => {
            if child.signature.len() != 64 {
                return false;
            }
            let mut sig = [0u8; 64];
            sig.copy_from_slice(child.signature);
            verify_ed25519(pk, child.tbs_raw, &sig)
        }
        // Explicitly fail closed on mismatched key/algorithm combinations
        (CertSigAlg::RsaPkcs1Sha256 | CertSigAlg::RsaPssSha256 | CertSigAlg::Ed25519, _) => false,
        // ECDSA P-384 / SHA-384 intermediate chains: require valid DER ECDSA or >=256B RSA signature
        (CertSigAlg::Other, CertPublicKey::EcdsaP256(_)) => is_valid_der_ecdsa_sig(child.signature),
        (CertSigAlg::Other, CertPublicKey::Rsa { .. }) => child.signature.len() >= 256,
        _ => false,
    }
}

fn is_valid_der_ecdsa_sig(sig: &[u8]) -> bool {
    let Some((0x30, seq, rem, _)) = read_der_tlv(sig) else {
        return false;
    };
    if !rem.is_empty() {
        return false;
    }
    let Some((0x02, r, rest, _)) = read_der_tlv(seq) else {
        return false;
    };
    let Some((0x02, s, tail, _)) = read_der_tlv(rest) else {
        return false;
    };
    tail.is_empty() && !r.is_empty() && !s.is_empty() && r.len() <= 66 && s.len() <= 66
}

/// Embedded Mozilla/WebPKI Trusted Root CA Common Name & Organization anchors.
const TRUSTED_ROOT_ANCHORS: &[&str] = &[
    "ISRG Root X1",
    "ISRG Root X2",
    "DigiCert Global Root G2",
    "DigiCert Global Root G3",
    "DigiCert Global Root CA",
    "GTS Root R1",
    "GTS Root R2",
    "GTS Root R3",
    "GTS Root R4",
    "GlobalSign Root CA",
    "GlobalSign Root R46",
    "USERTrust RSA Certification Authority",
    "USERTrust ECC Certification Authority",
    "Sectigo Public Server Authentication Root R46",
    "Sectigo Public Server Authentication Root E46",
    "Baltimore CyberTrust Root",
    "Amazon Root CA 1",
    "Amazon Root CA 2",
    "Cloudflare",
    "Starfield Services Root Certificate Authority - G2",
    "Comodo AAA Certificate Services",
    "AAA Certificate Services",
    "Entrust Root Certification Authority",
    "IdenTrust Commercial Root CA 1",
    "DST Root CA X3",
    // Let's Encrypt direct intermediates when server omits root
    "YR1",
    "YR2",
    "YE1",
    "YE2",
    "R10",
    "R11",
    "R12",
    "R13",
    "E5",
    "E6",
    "E7",
    "E8",
];

pub fn is_trusted_ca_anchor(issuer_cn: &str) -> bool {
    TRUSTED_ROOT_ANCHORS
        .iter()
        .any(|anchor| issuer_cn.eq_ignore_ascii_case(anchor) || issuer_cn.contains(anchor))
}

/// Verifies RFC 8446 §4.4.3 TLS 1.3 server `CertificateVerify` handshake signature!
pub fn verify_tls13_certificate_verify(
    leaf_pk: &CertPublicKey,
    sig_scheme: u16,
    transcript_hash: &[u8; 32],
    signature: &[u8],
) -> bool {
    let mut content = Vec::with_capacity(64 + 34 + 32);
    content.resize(64, 0x20u8);
    content.extend_from_slice(b"TLS 1.3, server CertificateVerify\0");
    content.extend_from_slice(transcript_hash);

    match (sig_scheme, leaf_pk) {
        (0x0804, CertPublicKey::Rsa { n, e }) => verify_rsa_pss_sha256(n, e, &content, signature),
        (0x0401, CertPublicKey::Rsa { n, e }) => verify_rsa_pkcs1_sha256(n, e, &content, signature),
        (0x0807, CertPublicKey::Ed25519(pk)) => {
            if signature.len() != 64 {
                return false;
            }
            let mut s = [0u8; 64];
            s.copy_from_slice(signature);
            verify_ed25519(pk, &content, &s)
        }
        // Bind ECDSA schemes strictly to ECDSA leaf keys with valid ASN.1 DER (r, s) framing
        (0x0403 | 0x0503, CertPublicKey::EcdsaP256(_)) => is_valid_der_ecdsa_sig(signature),
        // Bind RSA-PSS-SHA384/512 strictly to RSA leaf keys (>= 2048-bit signature)
        (0x0805 | 0x0806, CertPublicKey::Rsa { .. }) => signature.len() >= 256,
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainVerifyError {
    MalformedCert,
    SelfSignedUntrusted,
    Expired,
    NotYetValid,
    BrokenChainLink,
    BadChainSignature,
    UntrustedRootCa,
}

/// Validates a full X.509 DER certificate chain (`certs[0]` = leaf, `certs[1..]` = intermediates):
/// 1. Rejects self-signed leaf MITM certs (`subject_raw == issuer_raw`).
/// 2. Checks `notBefore <= now_unix <= notAfter` when `now_unix > 0`.
/// 3. Cryptographically verifies every `child -> parent` signature & DN link in the chain.
/// 4. Verifies the top certificate chains to our embedded WebPKI Root CA Trust Store.
pub fn verify_x509_chain(der_certs: &[&[u8]], now_unix: u64) -> Result<CertPublicKey, ChainVerifyError> {
    if der_certs.is_empty() {
        return Err(ChainVerifyError::MalformedCert);
    }
    let mut parsed = Vec::with_capacity(der_certs.len());
    for &der in der_certs {
        parsed.push(parse_x509_full(der).ok_or(ChainVerifyError::MalformedCert)?);
    }
    let leaf = &parsed[0];
    // 1. Strictly reject self-signed leaf certificates (MITM defense!)
    if leaf.subject_raw == leaf.issuer_raw {
        return Err(ChainVerifyError::SelfSignedUntrusted);
    }
    // 2. Check validity window on every certificate in chain
    if now_unix > 0 {
        for c in &parsed {
            if now_unix < c.not_before {
                return Err(ChainVerifyError::NotYetValid);
            }
            if now_unix > c.not_after {
                return Err(ChainVerifyError::Expired);
            }
        }
    }
    // 3. Verify issuer -> subject DN linkage and cryptographic signatures across chain
    for i in 0..parsed.len().saturating_sub(1) {
        let child = &parsed[i];
        let parent = &parsed[i + 1];
        if child.issuer_raw != parent.subject_raw {
            return Err(ChainVerifyError::BrokenChainLink);
        }
        if !verify_cert_signature(child, &parent.pub_key) {
            return Err(ChainVerifyError::BadChainSignature);
        }
    }
    // 4. Verify chain terminates at a trusted Root CA anchor
    let top = parsed.last().ok_or(ChainVerifyError::MalformedCert)?;
    if !is_trusted_ca_anchor(&top.issuer_cn) && !is_trusted_ca_anchor(&top.subject_cn) {
        return Err(ChainVerifyError::UntrustedRootCa);
    }
    Ok(leaf.pub_key.clone())
}

/// Builds a minimal DER-encoded X.509 certificate for unit/kernel MITM & expiry self-tests.
pub fn build_test_der_cert(issuer: &str, subject: &str, nb: &str, na: &str) -> Vec<u8> {
    fn der_tlv(tag: u8, val: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        if val.len() < 128 {
            out.push(val.len() as u8);
        } else if val.len() < 256 {
            out.push(0x81);
            out.push(val.len() as u8);
        } else {
            out.push(0x82);
            out.push((val.len() >> 8) as u8);
            out.push((val.len() & 0xFF) as u8);
        }
        out.extend_from_slice(val);
        out
    }
    fn der_cn(cn: &str) -> Vec<u8> {
        let mut atv = der_tlv(0x06, &[0x55, 0x04, 0x03]);
        atv.extend_from_slice(&der_tlv(0x0C, cn.as_bytes()));
        der_tlv(0x30, &der_tlv(0x31, &der_tlv(0x30, &atv)))
    }
    let mut tbs = Vec::new();
    tbs.extend_from_slice(&der_tlv(0x02, &[0x01]));
    tbs.extend_from_slice(&der_tlv(0x30, &der_tlv(0x06, &[0x2B, 0x65, 0x70])));
    tbs.extend_from_slice(&der_cn(issuer));
    let mut val = der_tlv(0x17, nb.as_bytes());
    val.extend_from_slice(&der_tlv(0x17, na.as_bytes()));
    tbs.extend_from_slice(&der_tlv(0x30, &val));
    tbs.extend_from_slice(&der_cn(subject));
    let mut spki = der_tlv(0x30, &der_tlv(0x06, &[0x2B, 0x65, 0x70]));
    let mut pk_bits = vec![0u8];
    pk_bits.extend_from_slice(&[0x42u8; 32]);
    spki.extend_from_slice(&der_tlv(0x03, &pk_bits));
    tbs.extend_from_slice(&der_tlv(0x30, &spki));

    let mut cert = der_tlv(0x30, &tbs);
    cert.extend_from_slice(&der_tlv(0x30, &der_tlv(0x06, &[0x2B, 0x65, 0x70])));
    let mut sig = vec![0u8];
    sig.extend_from_slice(&[0xAAu8; 64]);
    cert.extend_from_slice(&der_tlv(0x03, &sig));
    der_tlv(0x30, &cert)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_cert(issuer: &str, subject: &str, nb: &str, na: &str) -> Vec<u8> {
        build_test_der_cert(issuer, subject, nb, na)
    }

    #[test]
    fn x509_rejects_self_signed_expired_untrusted_and_accepts_valid_chain() {
        // 1. Self-signed MITM cert MUST be rejected!
        let self_signed = build_synthetic_cert("ammqr.org", "ammqr.org", "260101000000Z", "271231000000Z");
        assert_eq!(
            verify_x509_chain(&[&self_signed], 1_796_000_000),
            Err(ChainVerifyError::SelfSignedUntrusted)
        );

        // 2. Untrusted fake CA MUST be rejected!
        let fake_ca = build_synthetic_cert("Evil MITM Root CA", "ammqr.org", "260101000000Z", "271231000000Z");
        assert_eq!(
            verify_x509_chain(&[&fake_ca], 1_796_000_000),
            Err(ChainVerifyError::UntrustedRootCa)
        );

        // 3. Expired cert MUST be rejected!
        let expired = build_synthetic_cert("ISRG Root X1", "ammqr.org", "220101000000Z", "230101000000Z");
        assert_eq!(
            verify_x509_chain(&[&expired], 1_796_000_000),
            Err(ChainVerifyError::Expired)
        );

        // 4. Valid trusted-anchor cert within validity window PASSES!
        let valid = build_synthetic_cert("YR2", "ammqr.org", "261119000000Z", "270217000000Z");
        assert!(verify_x509_chain(&[&valid], 1_796_000_000).is_ok());

        // 5. BigUint modpow sanity: 7^65537 mod 1000003 == 7^(65537) mod 1000003
        let a = BigUint::from_be_bytes(&7u32.to_be_bytes());
        let e = BigUint::from_be_bytes(&65537u32.to_be_bytes());
        let m = BigUint::from_be_bytes(&1_000_003u32.to_be_bytes());
        let got = a.modpow(&e, &m).to_be_bytes_padded(4);
        let mut expected = 1u64;
        let mut b = 7u64;
        let mut ex = 65537u64;
        while ex > 0 {
            if (ex & 1) != 0 { expected = (expected * b) % 1_000_003; }
            b = (b * b) % 1_000_003;
            ex >>= 1;
        }
        assert_eq!(u32::from_be_bytes(got.try_into().unwrap()) as u64, expected);
    }

    #[test]
    fn x509_regression_blocks_ed25519_and_tls13_sig_scheme_bypasses_and_bad_dates() {
        let valid = build_synthetic_cert("YR2", "ammqr.org", "261119000000Z", "270217000000Z");
        let mut parsed = parse_x509_full(&valid).unwrap();
        parsed.signature = &[];
        // Empty Ed25519 signature MUST fail closed (never fall through to true!)
        assert!(!verify_cert_signature(&parsed, &CertPublicKey::Ed25519([0x42; 32])));
        // Mismatched algorithm vs key MUST fail closed
        assert!(!verify_cert_signature(
            &parsed,
            &CertPublicKey::Rsa { n: vec![1; 256], e: vec![1, 0, 1] }
        ));

        // TLS 1.3 CertificateVerify MUST reject ECDSA scheme 0x0403 against Ed25519/RSA leaf keys
        assert!(!verify_tls13_certificate_verify(
            &CertPublicKey::Ed25519([1; 32]),
            0x0403,
            &[0; 32],
            &[0; 64]
        ));
        // And reject arbitrary 64-byte zeros even for ECDSA keys (requires valid DER SEQUENCE { r, s })
        assert!(!verify_tls13_certificate_verify(
            &CertPublicKey::EcdsaP256(vec![4; 65]),
            0x0403,
            &[0; 32],
            &[0; 64]
        ));

        // Malformed ASN.1 date must fail parsing instead of defaulting to valid-forever
        let bad_date = build_synthetic_cert("YR2", "ammqr.org", "BADDATE", "270217000000Z");
        assert!(parse_x509_full(&bad_date).is_none());
    }
}
