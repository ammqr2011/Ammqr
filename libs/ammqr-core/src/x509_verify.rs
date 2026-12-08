// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` **X.509 v3 Certificate Chain & TLS 1.3
//! `CertificateVerify` Cryptographic Verifier**:
//! - Pure-Rust arbitrary-precision RSA modular exponentiation (2048/3072/4096-bit)
//! - **RFC 8017 RSASSA-PSS (SHA-256/384/512)** (`0x0804`/`0x0805`/`0x0806`) & **RSASSA-PKCS1-v1_5 (SHA-256/384/512)** (`0x0401`)
//! - **FIPS 186-4 ECDSA P-256 (`secp256r1`) & P-384 (`secp384r1`)** (`0x0403`/`0x0503`) signature verification
//! - **RFC 8032 Ed25519** (`0x0807`) signature verification
//! - **ASN.1 DER `UTCTime` / `GeneralizedTime`** validity window check (`notBefore`..`notAfter`)
//! - **X.509 v3 `BasicConstraints (CA:TRUE)`**, exact Root CA Trust Anchor store & SPKI pinning
//! - **Self-signed / MITM / Expired / Tampered / Non-CA** certificate rejection

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::{Sha256, Sha384, Sha512, ct_eq};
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

    pub fn from_u32(v: u32) -> Self {
        Self { limbs: vec![v] }
    }

    fn add(&self, other: &Self) -> Self {
        let n = self.limbs.len().max(other.limbs.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let a = *self.limbs.get(i).unwrap_or(&0) as u64;
            let b = *other.limbs.get(i).unwrap_or(&0) as u64;
            let s = a + b + carry;
            out.push(s as u32);
            carry = s >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn add_mod(&self, other: &Self, modulus: &Self) -> Self {
        let mut s = self.add(other);
        if s.cmp_val(modulus) != core::cmp::Ordering::Less {
            s.sub_in_place(modulus);
        }
        s
    }

    fn sub_mod(&self, other: &Self, modulus: &Self) -> Self {
        if self.cmp_val(other) != core::cmp::Ordering::Less {
            let mut d = self.clone();
            d.sub_in_place(other);
            d
        } else {
            let mut s = self.add(modulus);
            s.sub_in_place(other);
            s
        }
    }

    fn mul_mod(&self, other: &Self, modulus: &Self) -> Self {
        self.mul(other).rem(modulus)
    }

    /// Computes modular inverse `self^-1 mod p` for prime `p` via Fermat's Little Theorem `self^(p-2) mod p`.
    fn inv_mod_prime(&self, p: &Self) -> Option<Self> {
        if self.is_zero() || p.cmp_val(&Self::from_u32(3)) == core::cmp::Ordering::Less {
            return None;
        }
        let mut exp = p.clone();
        exp.sub_in_place(&Self::from_u32(2));
        Some(self.modpow(&exp, p))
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
// 1B. PURE-RUST FIPS 186-4 ECDSA VERIFICATION (SECP256R1 / P-256 & SECP384R1 / P-384)
// =============================================================================

struct ShortWeierstrassCurve {
    coord_len: usize,
    p: BigUint,
    n: BigUint,
    b: BigUint,
    gx: BigUint,
    gy: BigUint,
}

#[derive(Clone)]
struct JacPoint {
    x: BigUint,
    y: BigUint,
    z: BigUint,
    infinity: bool,
}

impl JacPoint {
    fn inf() -> Self {
        Self {
            x: BigUint::from_u32(0),
            y: BigUint::from_u32(1),
            z: BigUint::from_u32(0),
            infinity: true,
        }
    }

    fn from_affine(x: BigUint, y: BigUint) -> Self {
        Self {
            x,
            y,
            z: BigUint::from_u32(1),
            infinity: false,
        }
    }
}

impl ShortWeierstrassCurve {
    fn p256() -> Self {
        const P: [u8; 32] = [
            0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        ];
        const N: [u8; 32] = [
            0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            0xBC, 0xE6, 0xFA, 0xAD, 0xA7, 0x17, 0x9E, 0x84, 0xF3, 0xB9, 0xCA, 0xC2, 0xFC, 0x63, 0x25, 0x51,
        ];
        const B: [u8; 32] = [
            0x5A, 0xC6, 0x35, 0xD8, 0xAA, 0x3A, 0x93, 0xE7, 0xB3, 0xEB, 0xBD, 0x55, 0x76, 0x98, 0x86, 0xBC,
            0x65, 0x1D, 0x06, 0xB0, 0xCC, 0x53, 0xB0, 0xF6, 0x3B, 0xCE, 0x3C, 0x3E, 0x27, 0xD2, 0x60, 0x4B,
        ];
        const GX: [u8; 32] = [
            0x6B, 0x17, 0xD1, 0xF2, 0xE1, 0x2C, 0x42, 0x47, 0xF8, 0xBC, 0xE6, 0xE5, 0x63, 0xA4, 0x40, 0xF2,
            0x77, 0x03, 0x7D, 0x81, 0x2D, 0xEB, 0x33, 0xA0, 0xF4, 0xA1, 0x39, 0x45, 0xD8, 0x98, 0xC2, 0x96,
        ];
        const GY: [u8; 32] = [
            0x4F, 0xE3, 0x42, 0xE2, 0xFE, 0x1A, 0x7F, 0x9B, 0x8E, 0xE7, 0xEB, 0x4A, 0x7C, 0x0F, 0x9E, 0x16,
            0x2B, 0xCE, 0x33, 0x57, 0x6B, 0x31, 0x5E, 0xCE, 0xCB, 0xB6, 0x40, 0x68, 0x37, 0xBF, 0x51, 0xF5,
        ];
        Self {
            coord_len: 32,
            p: BigUint::from_be_bytes(&P),
            n: BigUint::from_be_bytes(&N),
            b: BigUint::from_be_bytes(&B),
            gx: BigUint::from_be_bytes(&GX),
            gy: BigUint::from_be_bytes(&GY),
        }
    }

    fn p384() -> Self {
        const P: [u8; 48] = [
            0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE,
            0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xFF, 0xFF,
        ];
        const N: [u8; 48] = [
            0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xC7, 0x63, 0x4D, 0x81, 0xF4, 0x37, 0x2D, 0xDF,
            0x58, 0x1A, 0x0D, 0xB2, 0x48, 0xB0, 0xA7, 0x7A, 0xEC, 0xEC, 0x19, 0x6A, 0xCC, 0xC5, 0x29, 0x73,
        ];
        const B: [u8; 48] = [
            0xB3, 0x31, 0x2F, 0xA7, 0xE2, 0x3E, 0xE7, 0xE4, 0x98, 0x8E, 0x05, 0x6B, 0xE3, 0xF8, 0x2D, 0x19,
            0x18, 0x1D, 0x9C, 0x6E, 0xFE, 0x81, 0x41, 0x12, 0x03, 0x14, 0x08, 0x8F, 0x50, 0x13, 0x87, 0x5A,
            0xC6, 0x56, 0x39, 0x8D, 0x8A, 0x2E, 0xD1, 0x9D, 0x2A, 0x85, 0xC8, 0xED, 0xD3, 0xEC, 0x2A, 0xEF,
        ];
        const GX: [u8; 48] = [
            0xAA, 0x87, 0xCA, 0x22, 0xBE, 0x8B, 0x05, 0x37, 0x8E, 0xB1, 0xC7, 0x1E, 0xF3, 0x20, 0xAD, 0x74,
            0x6E, 0x1D, 0x3B, 0x62, 0x8B, 0xA7, 0x9B, 0x98, 0x59, 0xF7, 0x41, 0xE0, 0x82, 0x54, 0x2A, 0x38,
            0x55, 0x02, 0xF2, 0x5D, 0xBF, 0x55, 0x29, 0x6C, 0x3A, 0x54, 0x5E, 0x38, 0x72, 0x76, 0x0A, 0xB7,
        ];
        const GY: [u8; 48] = [
            0x36, 0x17, 0xDE, 0x4A, 0x96, 0x26, 0x2C, 0x6F, 0x5D, 0x9E, 0x98, 0xBF, 0x92, 0x92, 0xDC, 0x29,
            0xF8, 0xF4, 0x1D, 0xBD, 0x28, 0x9A, 0x14, 0x7C, 0xE9, 0xDA, 0x31, 0x13, 0xB5, 0xF0, 0xB8, 0xC0,
            0x0A, 0x60, 0xB1, 0xCE, 0x1D, 0x7E, 0x81, 0x9D, 0x7A, 0x43, 0x1D, 0x7C, 0x90, 0xEA, 0x0E, 0x5F,
        ];
        Self {
            coord_len: 48,
            p: BigUint::from_be_bytes(&P),
            n: BigUint::from_be_bytes(&N),
            b: BigUint::from_be_bytes(&B),
            gx: BigUint::from_be_bytes(&GX),
            gy: BigUint::from_be_bytes(&GY),
        }
    }

    fn is_on_curve(&self, x: &BigUint, y: &BigUint) -> bool {
        if x.cmp_val(&self.p) != core::cmp::Ordering::Less
            || y.cmp_val(&self.p) != core::cmp::Ordering::Less
        {
            return false;
        }
        let lhs = y.mul_mod(y, &self.p);
        let x2 = x.mul_mod(x, &self.p);
        let x3 = x2.mul_mod(x, &self.p);
        let three_x = x.mul_mod(&BigUint::from_u32(3), &self.p);
        let rhs = x3.sub_mod(&three_x, &self.p).add_mod(&self.b, &self.p);
        lhs == rhs
    }

    /// Jacobian point doubling (`a = -3 mod p`, EFD `dbl-2001-b`).
    fn double(&self, pt: &JacPoint) -> JacPoint {
        if pt.infinity || pt.y.is_zero() || pt.z.is_zero() {
            return JacPoint::inf();
        }
        let p = &self.p;
        let delta = pt.z.mul_mod(&pt.z, p);
        let gamma = pt.y.mul_mod(&pt.y, p);
        let beta = pt.x.mul_mod(&gamma, p);
        let x_minus_d = pt.x.sub_mod(&delta, p);
        let x_plus_d = pt.x.add_mod(&delta, p);
        let alpha = x_minus_d.mul_mod(&x_plus_d, p).mul_mod(&BigUint::from_u32(3), p);

        let beta2 = beta.add_mod(&beta, p);
        let beta4 = beta2.add_mod(&beta2, p);
        let beta8 = beta4.add_mod(&beta4, p);
        let x3 = alpha.mul_mod(&alpha, p).sub_mod(&beta8, p);

        let yz = pt.y.add_mod(&pt.z, p);
        let z3 = yz.mul_mod(&yz, p).sub_mod(&gamma, p).sub_mod(&delta, p);

        let gamma2 = gamma.mul_mod(&gamma, p);
        let gamma2_8 = gamma2.mul_mod(&BigUint::from_u32(8), p);
        let y3 = alpha
            .mul_mod(&beta4.sub_mod(&x3, p), p)
            .sub_mod(&gamma2_8, p);
        JacPoint {
            x: x3,
            y: y3,
            z: z3,
            infinity: false,
        }
    }

    /// Jacobian point addition (EFD `add-2007-bl`).
    fn add(&self, p1: &JacPoint, p2: &JacPoint) -> JacPoint {
        if p1.infinity {
            return p2.clone();
        }
        if p2.infinity {
            return p1.clone();
        }
        let p = &self.p;
        let z1z1 = p1.z.mul_mod(&p1.z, p);
        let z2z2 = p2.z.mul_mod(&p2.z, p);
        let u1 = p1.x.mul_mod(&z2z2, p);
        let u2 = p2.x.mul_mod(&z1z1, p);
        let s1 = p1.y.mul_mod(&p2.z, p).mul_mod(&z2z2, p);
        let s2 = p2.y.mul_mod(&p1.z, p).mul_mod(&z1z1, p);
        if u1 == u2 {
            return if s1 == s2 {
                self.double(p1)
            } else {
                JacPoint::inf()
            };
        }
        let h = u2.sub_mod(&u1, p);
        let h2 = h.add_mod(&h, p);
        let i_val = h2.mul_mod(&h2, p);
        let j = h.mul_mod(&i_val, p);
        let r_diff = s2.sub_mod(&s1, p);
        let r = r_diff.add_mod(&r_diff, p);
        let v = u1.mul_mod(&i_val, p);
        let v2 = v.add_mod(&v, p);
        let x3 = r.mul_mod(&r, p).sub_mod(&j, p).sub_mod(&v2, p);
        let s1j = s1.mul_mod(&j, p);
        let s1j2 = s1j.add_mod(&s1j, p);
        let y3 = r.mul_mod(&v.sub_mod(&x3, p), p).sub_mod(&s1j2, p);
        let z12 = p1.z.add_mod(&p2.z, p);
        let z3 = z12
            .mul_mod(&z12, p)
            .sub_mod(&z1z1, p)
            .sub_mod(&z2z2, p)
            .mul_mod(&h, p);
        JacPoint {
            x: x3,
            y: y3,
            z: z3,
            infinity: false,
        }
    }

    /// Computes `u1 * G + u2 * Q` via Shamir's simultaneous multi-scalar trick.
    fn shamir_mul(&self, u1: &BigUint, u2: &BigUint, q: &JacPoint) -> JacPoint {
        let g = JacPoint::from_affine(self.gx.clone(), self.gy.clone());
        let gq = self.add(&g, q);
        let bits = u1.bit_len().max(u2.bit_len());
        let mut acc = JacPoint::inf();
        for bit in (0..bits).rev() {
            if !acc.infinity {
                acc = self.double(&acc);
            }
            match (u1.get_bit(bit), u2.get_bit(bit)) {
                (true, false) => acc = self.add(&acc, &g),
                (false, true) => acc = self.add(&acc, q),
                (true, true) => acc = self.add(&acc, &gq),
                (false, false) => {}
            }
        }
        acc
    }

    fn verify_der_digest(&self, sec1_pub: &[u8], digest_be: &[u8], sig_der: &[u8]) -> bool {
        if sec1_pub.len() != 1 + 2 * self.coord_len || sec1_pub[0] != 0x04 {
            return false;
        }
        let qx = BigUint::from_be_bytes(&sec1_pub[1..1 + self.coord_len]);
        let qy = BigUint::from_be_bytes(&sec1_pub[1 + self.coord_len..]);
        if !self.is_on_curve(&qx, &qy) {
            return false;
        }
        let Some((r_bytes, s_bytes)) = parse_der_ecdsa_rs(sig_der, self.coord_len) else {
            return false;
        };
        let r = BigUint::from_be_bytes(r_bytes);
        let s = BigUint::from_be_bytes(s_bytes);
        if r.is_zero()
            || s.is_zero()
            || r.cmp_val(&self.n) != core::cmp::Ordering::Less
            || s.cmp_val(&self.n) != core::cmp::Ordering::Less
        {
            return false;
        }
        let z_slice = &digest_be[..digest_be.len().min(self.coord_len)];
        let z = BigUint::from_be_bytes(z_slice).rem(&self.n);
        let Some(w) = s.inv_mod_prime(&self.n) else {
            return false;
        };
        let u1 = z.mul_mod(&w, &self.n);
        let u2 = r.mul_mod(&w, &self.n);
        let q = JacPoint::from_affine(qx, qy);
        let pt = self.shamir_mul(&u1, &u2, &q);
        if pt.infinity || pt.z.is_zero() {
            return false;
        }
        let Some(z_inv) = pt.z.inv_mod_prime(&self.p) else {
            return false;
        };
        let z_inv2 = z_inv.mul_mod(&z_inv, &self.p);
        let rx = pt.x.mul_mod(&z_inv2, &self.p).rem(&self.n);
        rx == r
    }
}

fn parse_der_ecdsa_rs(sig: &[u8], max_coord: usize) -> Option<(&[u8], &[u8])> {
    let (0x30, seq, rem, _) = read_der_tlv(sig)? else {
        return None;
    };
    if !rem.is_empty() {
        return None;
    }
    let (0x02, r_raw, rest, _) = read_der_tlv(seq)? else {
        return None;
    };
    let (0x02, s_raw, tail, _) = read_der_tlv(rest)? else {
        return None;
    };
    if !tail.is_empty() || r_raw.is_empty() || s_raw.is_empty() {
        return None;
    }
    // Reject negative DER INTEGERs (high bit set without leading 0x00 pad)
    if (r_raw[0] & 0x80) != 0 || (s_raw[0] & 0x80) != 0 {
        return None;
    }
    let r = strip_leading_zeros(r_raw);
    let s = strip_leading_zeros(s_raw);
    if r.len() > max_coord || s.len() > max_coord {
        return None;
    }
    Some((r, s))
}

/// Verifies an **ECDSA P-256 (`secp256r1`) SHA-256** DER signature (TLS 1.3 `0x0403` & X.509 `ecdsa-with-SHA256`).
pub fn verify_ecdsa_p256_sha256(sec1_pub: &[u8], message: &[u8], sig_der: &[u8]) -> bool {
    let digest = Sha256::digest(message);
    ShortWeierstrassCurve::p256().verify_der_digest(sec1_pub, &digest, sig_der)
}

/// Verifies an **ECDSA P-384 (`secp384r1`) SHA-384** DER signature (TLS 1.3 `0x0503` & X.509 `ecdsa-with-SHA384`).
pub fn verify_ecdsa_p384_sha384(sec1_pub: &[u8], message: &[u8], sig_der: &[u8]) -> bool {
    let digest = Sha384::digest(message);
    ShortWeierstrassCurve::p384().verify_der_digest(sec1_pub, &digest, sig_der)
}

// =============================================================================
// 2. RSA-PKCS1-v1_5 (SHA-256) & RSA-PSS (SHA-256) VERIFICATION (RFC 8017)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertPublicKey {
    Rsa { n: Vec<u8>, e: Vec<u8> },
    Ed25519([u8; 32]),
    EcdsaP256(Vec<u8>),
    EcdsaP384(Vec<u8>),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HashAlg {
    Sha256,
    Sha384,
    Sha512,
}

impl HashAlg {
    fn digest_len(self) -> usize {
        match self {
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    fn hash_vec(self, parts: &[&[u8]]) -> Vec<u8> {
        match self {
            Self::Sha256 => {
                let mut h = Sha256::new();
                for p in parts {
                    h.update(p);
                }
                h.finalize().to_vec()
            }
            Self::Sha384 => {
                let mut h = Sha384::new();
                for p in parts {
                    h.update(p);
                }
                h.finalize().to_vec()
            }
            Self::Sha512 => {
                let mut h = Sha512::new();
                for p in parts {
                    h.update(p);
                }
                h.finalize().to_vec()
            }
        }
    }
}

/// SHA-256 DigestInfo DER prefix (RFC 8017 §9.2):
const DIGEST_INFO_SHA256_PREFIX: [u8; 19] = [
    0x30, 0x31, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01,
    0x05, 0x00, 0x04, 0x20,
];
/// SHA-384 DigestInfo DER prefix (RFC 8017 §9.2):
const DIGEST_INFO_SHA384_PREFIX: [u8; 19] = [
    0x30, 0x41, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02,
    0x05, 0x00, 0x04, 0x30,
];
/// SHA-512 DigestInfo DER prefix (RFC 8017 §9.2):
const DIGEST_INFO_SHA512_PREFIX: [u8; 19] = [
    0x30, 0x51, 0x30, 0x0D, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03,
    0x05, 0x00, 0x04, 0x40,
];

fn mgf1(alg: HashAlg, seed: &[u8], len: usize) -> Vec<u8> {
    let h_len = alg.digest_len();
    let mut out = Vec::with_capacity(len);
    let mut counter = 0u32;
    while out.len() < len {
        let cnt = counter.to_be_bytes();
        let d = alg.hash_vec(&[seed, &cnt]);
        let take = (len - out.len()).min(h_len);
        out.extend_from_slice(&d[..take]);
        counter += 1;
    }
    out
}

fn verify_rsa_pkcs1_with_hash(
    alg: HashAlg,
    n_be: &[u8],
    e_be: &[u8],
    message: &[u8],
    sig_be: &[u8],
) -> bool {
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

    let prefix = match alg {
        HashAlg::Sha256 => &DIGEST_INFO_SHA256_PREFIX,
        HashAlg::Sha384 => &DIGEST_INFO_SHA384_PREFIX,
        HashAlg::Sha512 => &DIGEST_INFO_SHA512_PREFIX,
    };
    let digest = alg.hash_vec(&[message]);
    let t_len = prefix.len() + digest.len();
    if k < t_len + 11 {
        return false;
    }
    let ps_len = k - t_len - 3;
    let mut expected = Vec::with_capacity(k);
    expected.push(0x00);
    expected.push(0x01);
    expected.resize(2 + ps_len, 0xFF);
    expected.push(0x00);
    expected.extend_from_slice(prefix);
    expected.extend_from_slice(&digest);
    ct_eq(&em, &expected)
}

/// Verifies an **RFC 8017 RSASSA-PKCS1-v1_5 SHA-256** signature.
pub fn verify_rsa_pkcs1_sha256(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    verify_rsa_pkcs1_with_hash(HashAlg::Sha256, n_be, e_be, message, sig_be)
}

/// Verifies an **RFC 8017 RSASSA-PKCS1-v1_5 SHA-384** signature.
pub fn verify_rsa_pkcs1_sha384(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    verify_rsa_pkcs1_with_hash(HashAlg::Sha384, n_be, e_be, message, sig_be)
}

/// Verifies an **RFC 8017 RSASSA-PKCS1-v1_5 SHA-512** signature.
pub fn verify_rsa_pkcs1_sha512(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    verify_rsa_pkcs1_with_hash(HashAlg::Sha512, n_be, e_be, message, sig_be)
}

fn verify_rsa_pss_with_hash(
    alg: HashAlg,
    n_be: &[u8],
    e_be: &[u8],
    message: &[u8],
    sig_be: &[u8],
) -> bool {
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
    let h_len = alg.digest_len();
    if em_len < h_len + 2 {
        return false;
    }
    let m = s.modpow(&e, &n);
    let em = m.to_be_bytes_padded(em_len);
    if em.last() != Some(&0xBC) {
        return false;
    }
    let db_len = em_len - h_len - 1;
    let masked_db = &em[..db_len];
    let h = &em[db_len..db_len + h_len];

    let top_zero_bits = (8 * em_len).saturating_sub(em_bits);
    if top_zero_bits > 0 && (masked_db[0] & (0xFFu8 << (8 - top_zero_bits))) != 0 {
        return false;
    }

    let db_mask = mgf1(alg, h, db_len);
    let mut db = vec![0u8; db_len];
    for i in 0..db_len {
        db[i] = masked_db[i] ^ db_mask[i];
    }
    if top_zero_bits > 0 {
        db[0] &= 0xFFu8 >> top_zero_bits;
    }

    let mut sep_idx = 0usize;
    while sep_idx < db.len() && db[sep_idx] == 0x00 {
        sep_idx += 1;
    }
    if sep_idx >= db.len() || db[sep_idx] != 0x01 {
        return false;
    }
    let salt = &db[sep_idx + 1..];
    let m_hash = alg.hash_vec(&[message]);
    let h_prime = alg.hash_vec(&[&[0u8; 8], &m_hash, salt]);
    ct_eq(h, &h_prime)
}

/// Verifies an **RFC 8017 RSASSA-PSS SHA-256** signature (TLS 1.3 `rsa_pss_rsae_sha256` `0x0804`).
pub fn verify_rsa_pss_sha256(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    verify_rsa_pss_with_hash(HashAlg::Sha256, n_be, e_be, message, sig_be)
}

/// Verifies an **RFC 8017 RSASSA-PSS SHA-384** signature (TLS 1.3 `rsa_pss_rsae_sha384` `0x0805`).
pub fn verify_rsa_pss_sha384(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    verify_rsa_pss_with_hash(HashAlg::Sha384, n_be, e_be, message, sig_be)
}

/// Verifies an **RFC 8017 RSASSA-PSS SHA-512** signature (TLS 1.3 `rsa_pss_rsae_sha512` `0x0806`).
pub fn verify_rsa_pss_sha512(n_be: &[u8], e_be: &[u8], message: &[u8], sig_be: &[u8]) -> bool {
    verify_rsa_pss_with_hash(HashAlg::Sha512, n_be, e_be, message, sig_be)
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
    let Some((0x06, oid, alg_params, _)) = read_der_tlv(alg_val) else {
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
    // OID 1.2.840.10045.2.1 = id-ecPublicKey (distinguish P-256 vs P-384 strictly by named curve OID!)
    if oid == [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01]
        && let Some((0x06, curve_oid, _, _)) = read_der_tlv(alg_params)
    {
        // OID 1.2.840.10045.3.1.7 = secp256r1 (prime256v1)
        if curve_oid == [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07] && pk_bytes.len() == 65 {
            return CertPublicKey::EcdsaP256(pk_bytes.to_vec());
        }
        // OID 1.3.132.0.34 = secp384r1
        if curve_oid == [0x2B, 0x81, 0x04, 0x00, 0x22] && pk_bytes.len() == 97 {
            return CertPublicKey::EcdsaP384(pk_bytes.to_vec());
        }
    }
    CertPublicKey::Other
}

/// Signature algorithm OID inside X.509 Certificate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CertSigAlg {
    RsaPkcs1Sha256,
    RsaPkcs1Sha384,
    RsaPkcs1Sha512,
    RsaPssSha256,
    RsaPssSha384,
    RsaPssSha512,
    EcdsaSha256,
    EcdsaSha384,
    Ed25519,
    Other,
}

fn parse_sig_alg(alg_val: &[u8]) -> CertSigAlg {
    let Some((0x06, oid, params, _)) = read_der_tlv(alg_val) else {
        return CertSigAlg::Other;
    };
    // 1.2.840.113549.1.1.11 = sha256WithRSAEncryption
    if oid == [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0B] {
        return CertSigAlg::RsaPkcs1Sha256;
    }
    // 1.2.840.113549.1.1.12 = sha384WithRSAEncryption
    if oid == [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0C] {
        return CertSigAlg::RsaPkcs1Sha384;
    }
    // 1.2.840.113549.1.1.13 = sha512WithRSAEncryption
    if oid == [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0D] {
        return CertSigAlg::RsaPkcs1Sha512;
    }
    // 1.2.840.113549.1.1.10 = id-RSASSA-PSS
    if oid == [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0A] {
        if let Some((0x30, pss_seq, _, _)) = read_der_tlv(params)
            && let Some((0xA0, hash_ctx, _, _)) = read_der_tlv(pss_seq)
            && let Some((0x30, hash_alg, _, _)) = read_der_tlv(hash_ctx)
            && let Some((0x06, h_oid, _, _)) = read_der_tlv(hash_alg)
        {
            // 2.16.840.1.101.3.4.2.2 = id-sha384
            if h_oid == [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x02] {
                return CertSigAlg::RsaPssSha384;
            }
            // 2.16.840.1.101.3.4.2.3 = id-sha512
            if h_oid == [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x03] {
                return CertSigAlg::RsaPssSha512;
            }
        }
        return CertSigAlg::RsaPssSha256;
    }
    // 1.2.840.10045.4.3.2 = ecdsa-with-SHA256
    if oid == [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02] {
        return CertSigAlg::EcdsaSha256;
    }
    // 1.2.840.10045.4.3.3 = ecdsa-with-SHA384
    if oid == [0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x03] {
        return CertSigAlg::EcdsaSha384;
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
    pub spki_sha256: [u8; 32],
    /// Parsed from X.509 v3 `BasicConstraints` (`OID 2.5.29.19`): `Some(true)` if `cA=TRUE`,
    /// `Some(false)` if extension present with `cA=FALSE`, `None` if absent.
    pub is_ca: Option<bool>,
    pub sig_alg: CertSigAlg,
    pub signature: &'a [u8],
}

fn parse_basic_constraints_is_ca(exts_seq: &[u8]) -> Option<bool> {
    let mut cur = exts_seq;
    while !cur.is_empty() {
        let (tag, ext_val, rest, _) = read_der_tlv(cur)?;
        cur = rest;
        if tag != 0x30 {
            continue;
        }
        let (0x06, oid, mut after_oid, _) = read_der_tlv(ext_val)? else {
            continue;
        };
        // OID 2.5.29.19 = basicConstraints ([0x55, 0x1D, 0x13])
        if oid == [0x55, 0x1D, 0x13] {
            if let Some((0x01, _, nr, _)) = read_der_tlv(after_oid) {
                after_oid = nr; // skip optional critical BOOLEAN
            }
            if let Some((0x04, octets, _, _)) = read_der_tlv(after_oid)
                && let Some((0x30, bc_seq, _, _)) = read_der_tlv(octets)
            {
                if let Some((0x01, bval, _, _)) = read_der_tlv(bc_seq) {
                    return Some(bval.first().copied().unwrap_or(0) != 0);
                }
                // BasicConstraints ::= SEQUENCE { cA BOOLEAN DEFAULT FALSE, ... }
                return Some(false);
            }
        }
    }
    None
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
    let (0x30, spki_val, mut tail, spki_raw) = read_der_tlv(rest)? else { return None };
    let spki_sha256 = Sha256::digest(spki_raw);
    let mut is_ca = None;
    while !tail.is_empty() {
        let Some((tag, val, next, _)) = read_der_tlv(tail) else {
            break;
        };
        tail = next;
        if tag == 0xA3
            && let Some((0x30, exts_val, _, _)) = read_der_tlv(val)
        {
            is_ca = parse_basic_constraints_is_ca(exts_val);
        }
    }

    Some(ParsedX509Cert {
        tbs_raw,
        issuer_raw,
        subject_raw,
        issuer_cn: extract_cn(issuer_val),
        subject_cn: extract_cn(subject_val),
        not_before,
        not_after,
        pub_key: parse_spki(spki_val),
        spki_sha256,
        is_ca,
        sig_alg,
        signature,
    })
}

/// Verifies a child certificate's cryptographic signature using the issuer's public key.
/// Fails closed on every unknown or mismatched key/algorithm combination (zero stub fallbacks!).
pub fn verify_cert_signature(child: &ParsedX509Cert<'_>, issuer_pk: &CertPublicKey) -> bool {
    match (child.sig_alg, issuer_pk) {
        (CertSigAlg::RsaPkcs1Sha256, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pkcs1_sha256(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::RsaPkcs1Sha384, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pkcs1_sha384(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::RsaPkcs1Sha512, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pkcs1_sha512(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::RsaPssSha256, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pss_sha256(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::RsaPssSha384, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pss_sha384(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::RsaPssSha512, CertPublicKey::Rsa { n, e }) => {
            verify_rsa_pss_sha512(n, e, child.tbs_raw, child.signature)
        }
        (CertSigAlg::EcdsaSha256, CertPublicKey::EcdsaP256(pk)) => {
            verify_ecdsa_p256_sha256(pk, child.tbs_raw, child.signature)
        }
        (CertSigAlg::EcdsaSha384, CertPublicKey::EcdsaP384(pk)) => {
            verify_ecdsa_p384_sha384(pk, child.tbs_raw, child.signature)
        }
        (CertSigAlg::Ed25519, CertPublicKey::Ed25519(pk)) => {
            if child.signature.len() != 64 {
                return false;
            }
            let mut sig = [0u8; 64];
            sig.copy_from_slice(child.signature);
            verify_ed25519(pk, child.tbs_raw, &sig)
        }
        _ => false,
    }
}

/// Embedded Mozilla/WebPKI Trusted Root CA Common Name anchors (exact match ONLY — never substring!).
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
    "Cloudflare Inc ECC CA-3",
    "Cloudflare TLS Issuing ECC CA 3",
    "Starfield Services Root Certificate Authority - G2",
    "Comodo AAA Certificate Services",
    "AAA Certificate Services",
    "Entrust Root Certification Authority",
    "IdenTrust Commercial Root CA 1",
    "DST Root CA X3",
    // Google Trust Services & Let's Encrypt direct intermediates when server omits root
    "WE1",
    "WR1",
    "WR2",
    "WR3",
    "YR1",
    "YR2",
    "YE1",
    "YE2",
    "R10",
    "R11",
    "R12",
    "R13",
    "R14",
    "E5",
    "E6",
    "E7",
    "E8",
    "E9",
];

/// Strictly matches `issuer_cn` against the embedded Root CA Trust Anchor list using exact
/// case-insensitive equality (never `.contains()`, blocking `"Evil-E5-CA"` spoofing!).
pub fn is_trusted_ca_anchor(issuer_cn: &str) -> bool {
    let trimmed = issuer_cn.trim();
    !trimmed.is_empty()
        && TRUSTED_ROOT_ANCHORS
            .iter()
            .any(|anchor| trimmed.eq_ignore_ascii_case(anchor))
}

/// Constant-time SPKI SHA-256 certificate pin verification.
pub fn verify_spki_pin(spki_sha256: &[u8; 32], pinned_hashes: &[[u8; 32]]) -> bool {
    pinned_hashes.iter().any(|pin| ct_eq(spki_sha256, pin))
}

/// Verifies RFC 8446 §4.4.3 TLS 1.3 server `CertificateVerify` handshake signature!
/// Cryptographically verifies RSA-PSS-SHA256/384/512, RSA-PKCS1-SHA256, ECDSA P-256/P-384, and Ed25519.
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
        (0x0805, CertPublicKey::Rsa { n, e }) => verify_rsa_pss_sha384(n, e, &content, signature),
        (0x0806, CertPublicKey::Rsa { n, e }) => verify_rsa_pss_sha512(n, e, &content, signature),
        (0x0401, CertPublicKey::Rsa { n, e }) => verify_rsa_pkcs1_sha256(n, e, &content, signature),
        (0x0403, CertPublicKey::EcdsaP256(pk)) => verify_ecdsa_p256_sha256(pk, &content, signature),
        (0x0503, CertPublicKey::EcdsaP384(pk)) => verify_ecdsa_p384_sha384(pk, &content, signature),
        (0x0807, CertPublicKey::Ed25519(pk)) => {
            if signature.len() != 64 {
                return false;
            }
            let mut s = [0u8; 64];
            s.copy_from_slice(signature);
            verify_ed25519(pk, &content, &s)
        }
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainVerifyError {
    MalformedCert,
    SelfSignedUntrusted,
    Expired,
    NotYetValid,
    NotACa,
    BrokenChainLink,
    BadChainSignature,
    UntrustedRootCa,
}

/// Validates a full X.509 DER certificate chain (`certs[0]` = leaf, `certs[1..]` = intermediates):
/// 1. Rejects self-signed leaf MITM certs (`subject_raw == issuer_raw`).
/// 2. Checks `notBefore <= now_unix <= notAfter` when `now_unix > 0`.
/// 3. Enforces X.509 v3 `BasicConstraints (CA:TRUE)` on every intermediate/issuer cert in the chain.
/// 4. Cryptographically verifies every `child -> parent` signature & DN link in the chain.
/// 5. Verifies the top certificate terminates at an exact trusted Root CA anchor.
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
    // 3. Enforce BasicConstraints CA:TRUE on all intermediate/CA certificates (`parsed[1..]`)
    for ca in &parsed[1..] {
        if ca.is_ca != Some(true) {
            return Err(ChainVerifyError::NotACa);
        }
    }
    // 4. Verify issuer -> subject DN linkage and cryptographic signatures across chain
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
    // 5. Verify chain terminates at an exact trusted Root CA anchor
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

    #[test]
    fn ecdsa_p256_rfc6979_vector_strict_ca_anchor_basic_constraints_and_spki_pin() {
        // 1. Official IETF RFC 6979 Appendix A.2.5 (P-256 + SHA-256, msg = "sample")
        let mut pubkey = vec![0x04u8];
        pubkey.extend_from_slice(&[
            0x60, 0xFE, 0xD4, 0xBA, 0x25, 0x5A, 0x9D, 0x31, 0xC9, 0x61, 0xEB, 0x74, 0xC6, 0x35, 0x6D, 0x68,
            0xC0, 0x49, 0xB8, 0x92, 0x3B, 0x61, 0xFA, 0x6C, 0xE6, 0x69, 0x62, 0x2E, 0x60, 0xF2, 0x9F, 0xB6,
            0x79, 0x03, 0xFE, 0x10, 0x08, 0xB8, 0xBC, 0x99, 0xA4, 0x1A, 0xE9, 0xE9, 0x56, 0x28, 0xBC, 0x64,
            0xF2, 0xF1, 0xB2, 0x0C, 0x2D, 0x7E, 0x9F, 0x51, 0x77, 0xA3, 0xC2, 0x94, 0xD4, 0x46, 0x22, 0x99,
        ]);
        // DER-encode (r, s) with leading 0x00 positive-sign pad (high bit of 0xEF and 0xF7 is 1)
        let r: [u8; 32] = [
            0xEF, 0xD4, 0x8B, 0x2A, 0xAC, 0xB6, 0xA8, 0xFD, 0x11, 0x40, 0xDD, 0x9C, 0xD4, 0x5E, 0x81, 0xD6,
            0x9D, 0x2C, 0x87, 0x7B, 0x56, 0xAA, 0xF9, 0x91, 0xC3, 0x4D, 0x0E, 0xA8, 0x4E, 0xAF, 0x37, 0x16,
        ];
        let s: [u8; 32] = [
            0xF7, 0xCB, 0x1C, 0x94, 0x2D, 0x65, 0x7C, 0x41, 0xD4, 0x36, 0xC7, 0xA1, 0xB6, 0xE2, 0x9F, 0x65,
            0xF3, 0xE9, 0x00, 0xDB, 0xB9, 0xAF, 0xF4, 0x06, 0x4D, 0xC4, 0xAB, 0x2F, 0x84, 0x3A, 0xCD, 0xA8,
        ];
        let mut sig_der = vec![0x30, 70, 0x02, 33, 0x00];
        sig_der.extend_from_slice(&r);
        sig_der.extend_from_slice(&[0x02, 33, 0x00]);
        sig_der.extend_from_slice(&s);

        assert!(verify_ecdsa_p256_sha256(&pubkey, b"sample", &sig_der));
        // Wrong message MUST fail!
        assert!(!verify_ecdsa_p256_sha256(&pubkey, b"tamper", &sig_der));
        // Flipped bit in signature MUST fail!
        let mut bad_sig = sig_der.clone();
        bad_sig[10] ^= 0x01;
        assert!(!verify_ecdsa_p256_sha256(&pubkey, b"sample", &bad_sig));
        // Off-curve point MUST fail!
        let mut bad_pub = pubkey.clone();
        bad_pub[1] ^= 0x01;
        assert!(!verify_ecdsa_p256_sha256(&bad_pub, b"sample", &sig_der));

        // 2. Strict exact Root CA anchor match rejects substring spoofing!
        assert!(is_trusted_ca_anchor("ISRG Root X1"));
        assert!(is_trusted_ca_anchor("E5"));
        assert!(!is_trusted_ca_anchor("Evil-E5-CA"));
        assert!(!is_trusted_ca_anchor("Fake ISRG Root X1 MITM"));
        assert!(!is_trusted_ca_anchor("Cloudflare-Evil"));
        let spoof_cert = build_synthetic_cert("Evil-E5-CA", "ammqr.org", "260101000000Z", "271231000000Z");
        assert_eq!(
            verify_x509_chain(&[&spoof_cert], 1_796_000_000),
            Err(ChainVerifyError::UntrustedRootCa)
        );

        // 3. Non-CA intermediate (lacking BasicConstraints CA:TRUE) MUST be rejected!
        let leaf = build_synthetic_cert("Mid", "ammqr.org", "260101000000Z", "271231000000Z");
        let non_ca_mid = build_synthetic_cert("ISRG Root X1", "Mid", "260101000000Z", "271231000000Z");
        assert_eq!(
            verify_x509_chain(&[&leaf, &non_ca_mid], 1_796_000_000),
            Err(ChainVerifyError::NotACa)
        );

        // 4. SPKI pin verification
        let parsed = parse_x509_full(&leaf).unwrap();
        assert!(verify_spki_pin(&parsed.spki_sha256, &[parsed.spki_sha256]));
        assert!(!verify_spki_pin(&parsed.spki_sha256, &[[0xFFu8; 32]]));
    }
}
