// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` Constant-Time Elliptic Curve & AEAD Primitives:
//! - **RFC 7748 X25519** Diffie-Hellman key exchange over $\text{GF}(2^{255}-19)$
//! - **RFC 8439 ChaCha20-Poly1305** AEAD (`TLS_CHACHA20_POLY1305_SHA256`)
//! - **RFC 8032 Ed25519** Cryptographic Signature Verification (for OTA manifests & `.aqp` v2)

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use crate::crypto::{Sha512, ct_eq};

// =============================================================================
// 1. FIELD ARITHMETIC OVER GF(2^255 - 19) (16 x 16-bit Signed Limbs)
// =============================================================================

type Fe = [i64; 16];

const FE_ZERO: Fe = [0; 16];
const FE_ONE: Fe = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const FE_121665: Fe = [0xDB41, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

// Ed25519 curve constants (twisted Edwards: -x^2 + y^2 = 1 + d*x^2*y^2 mod p)
const FE_D: Fe = [
    0x78a3, 0x1359, 0x4dca, 0x75eb, 0xd8ab, 0x4141, 0x0a4d, 0x0070, 0xe898, 0x7779, 0x4079,
    0x8cc7, 0xfe73, 0x2b6f, 0x6cee, 0x5203,
];
const FE_D2: Fe = [
    0xf159, 0x26b2, 0x9b94, 0xebd6, 0xb156, 0x8283, 0x149a, 0x00e0, 0xd130, 0xeef3, 0x80f2,
    0x198e, 0xfce7, 0x56df, 0xd9dc, 0x2406,
];
const FE_BX: Fe = [
    0xd51a, 0x8f25, 0x2d60, 0xc956, 0xa7b2, 0x9525, 0xc760, 0x692c, 0xdc5c, 0xfdd6, 0xe231,
    0xc0a4, 0x53fe, 0xcd6e, 0x36d3, 0x2169,
];
const FE_BY: Fe = [
    0x6658, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666, 0x6666,
    0x6666, 0x6666, 0x6666, 0x6666, 0x6666,
];
const FE_SQRT_M1: Fe = [
    0xa0b0, 0x4a0e, 0x1b27, 0xc4ee, 0xe478, 0xad2f, 0x1806, 0x2f43, 0xd7a7, 0x3dfb, 0x0099,
    0x2b4d, 0xdf0b, 0x4fc1, 0x2480, 0x2b83,
];

#[inline]
fn fe_carry(o: &mut Fe) {
    for i in 0..16 {
        o[i] += 1 << 16;
        let c = o[i] >> 16;
        if i < 15 {
            o[i + 1] += c - 1;
        } else {
            o[0] += 38 * (c - 1);
        }
        o[i] -= c << 16;
    }
}

#[inline]
fn fe_cswap(p: &mut Fe, q: &mut Fe, b: u8) {
    let c = !(i64::from(b).wrapping_sub(1));
    for i in 0..16 {
        let t = c & (p[i] ^ q[i]);
        p[i] ^= t;
        q[i] ^= t;
    }
}

#[inline]
fn fe_add(a: &Fe, b: &Fe) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = a[i] + b[i];
    }
    o
}

#[inline]
fn fe_sub(a: &Fe, b: &Fe) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = a[i] - b[i];
    }
    o
}

fn fe_mul(a: &Fe, b: &Fe) -> Fe {
    let mut t = [0i64; 31];
    for i in 0..16 {
        for j in 0..16 {
            t[i + j] += a[i] * b[j];
        }
    }
    let mut o = [0i64; 16];
    for i in 0..15 {
        o[i] = t[i] + 38 * t[i + 16];
    }
    o[15] = t[15];
    fe_carry(&mut o);
    fe_carry(&mut o);
    o
}

#[inline]
fn fe_sq(a: &Fe) -> Fe {
    fe_mul(a, a)
}

fn fe_inv(a: &Fe) -> Fe {
    let mut c = *a;
    for i in (0..=253).rev() {
        c = fe_sq(&c);
        if i != 2 && i != 4 {
            c = fe_mul(&c, a);
        }
    }
    c
}

/// Computes $a^{(p-5)/8} = a^{2^{252}-3} \bmod p$.
fn fe_pow2523(a: &Fe) -> Fe {
    let mut c = *a;
    for i in (0..=250).rev() {
        c = fe_sq(&c);
        if i != 1 {
            c = fe_mul(&c, a);
        }
    }
    c
}

fn fe_unpack(n: &[u8; 32]) -> Fe {
    let mut o = [0i64; 16];
    for i in 0..16 {
        o[i] = i64::from(n[2 * i]) + (i64::from(n[2 * i + 1]) << 8);
    }
    o[15] &= 0x7FFF;
    o
}

fn fe_pack(n: &Fe) -> [u8; 32] {
    let mut t = *n;
    fe_carry(&mut t);
    fe_carry(&mut t);
    fe_carry(&mut t);
    let mut m = [0i64; 16];
    for _ in 0..2 {
        m[0] = t[0] - 0xFFED;
        for i in 1..15 {
            m[i] = t[i] - 0xFFFF - ((m[i - 1] >> 16) & 1);
            m[i - 1] &= 0xFFFF;
        }
        m[15] = t[15] - 0x7FFF - ((m[14] >> 16) & 1);
        let borrow = ((m[15] >> 16) & 1) as u8;
        m[14] &= 0xFFFF;
        fe_cswap(&mut t, &mut m, 1 - borrow);
    }
    let mut out = [0u8; 32];
    for i in 0..16 {
        out[2 * i] = (t[i] & 0xFF) as u8;
        out[2 * i + 1] = ((t[i] >> 8) & 0xFF) as u8;
    }
    out
}

fn fe_is_nonzero(a: &Fe) -> bool {
    let b = fe_pack(a);
    !ct_eq(&b, &[0u8; 32])
}

fn fe_parity(a: &Fe) -> u8 {
    fe_pack(a)[0] & 1
}

// =============================================================================
// 2. RFC 7748 X25519 DIFFIE-HELLMAN
// =============================================================================

/// RFC 7748 X25519 scalar multiplication `X25519(scalar, u_coord)`.
pub fn x25519_scalarmult(scalar: &[u8; 32], u_coord: &[u8; 32]) -> [u8; 32] {
    let mut z = *scalar;
    z[0] &= 248;
    z[31] &= 127;
    z[31] |= 64;

    let x = fe_unpack(u_coord);
    let mut a = FE_ONE;
    let mut b = x;
    let mut c = FE_ZERO;
    let mut d = FE_ONE;

    for i in (0..=254).rev() {
        let bit = (z[i >> 3] >> (i & 7)) & 1;
        fe_cswap(&mut a, &mut b, bit);
        fe_cswap(&mut c, &mut d, bit);

        let e = fe_add(&a, &c);
        a = fe_sub(&a, &c);
        c = fe_add(&b, &d);
        b = fe_sub(&b, &d);

        let f = fe_sq(&e);
        let g = fe_sq(&a);
        a = fe_mul(&c, &a);
        c = fe_mul(&b, &e);

        let e_new = fe_add(&a, &c);
        a = fe_sub(&a, &c);
        b = fe_sq(&a);
        c = fe_sub(&f, &g);
        a = fe_mul(&c, &FE_121665);
        a = fe_add(&a, &f);
        c = fe_mul(&c, &a);
        a = fe_mul(&f, &g);
        d = fe_mul(&b, &x);
        b = fe_sq(&e_new);

        fe_cswap(&mut a, &mut b, bit);
        fe_cswap(&mut c, &mut d, bit);
    }

    let inv_c = fe_inv(&c);
    let res = fe_mul(&a, &inv_c);
    fe_pack(&res)
}

/// Computes the X25519 public key for a 32-byte private scalar.
pub fn x25519_public_key(private_key: &[u8; 32]) -> [u8; 32] {
    let mut base = [0u8; 32];
    base[0] = 9;
    x25519_scalarmult(private_key, &base)
}

/// Computes the X25519 shared secret, rejecting all-zero low-order points per RFC 7748 §6.1.
pub fn x25519_diffie_hellman(private_key: &[u8; 32], peer_public: &[u8; 32]) -> Option<[u8; 32]> {
    let shared = x25519_scalarmult(private_key, peer_public);
    if ct_eq(&shared, &[0u8; 32]) {
        None
    } else {
        Some(shared)
    }
}

// =============================================================================
// 3. RFC 8439 CHACHA20-POLY1305 AEAD
// =============================================================================

#[inline]
fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(16);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(12);

    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(8);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(7);
}

fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut state = [0u32; 16];
    state[0] = 0x6170_7865;
    state[1] = 0x3320_646e;
    state[2] = 0x7962_2d32;
    state[3] = 0x6b20_6574;
    for i in 0..8 {
        state[4 + i] = u32::from_le_bytes([
            key[4 * i],
            key[4 * i + 1],
            key[4 * i + 2],
            key[4 * i + 3],
        ]);
    }
    state[12] = counter;
    for i in 0..3 {
        state[13 + i] = u32::from_le_bytes([
            nonce[4 * i],
            nonce[4 * i + 1],
            nonce[4 * i + 2],
            nonce[4 * i + 3],
        ]);
    }

    let mut work = state;
    for _ in 0..10 {
        quarter_round(&mut work, 0, 4, 8, 12);
        quarter_round(&mut work, 1, 5, 9, 13);
        quarter_round(&mut work, 2, 6, 10, 14);
        quarter_round(&mut work, 3, 7, 11, 15);
        quarter_round(&mut work, 0, 5, 10, 15);
        quarter_round(&mut work, 1, 6, 11, 12);
        quarter_round(&mut work, 2, 7, 8, 13);
        quarter_round(&mut work, 3, 4, 9, 14);
    }

    let mut out = [0u8; 64];
    for i in 0..16 {
        let v = work[i].wrapping_add(state[i]);
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

fn chacha20_xor(key: &[u8; 32], counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    let mut ctr = counter;
    for chunk in data.chunks_mut(64) {
        let ks = chacha20_block(key, ctr, nonce);
        for (dst, &k) in chunk.iter_mut().zip(ks.iter()) {
            *dst ^= k;
        }
        ctr = ctr.wrapping_add(1);
    }
}

/// Pure `#![no_std]` RFC 8439 Poly1305 authenticator (5 x 26-bit limbs mod $2^{130}-5$).
struct Poly1305 {
    r: [u64; 5],
    s: [u32; 4],
    h: [u64; 5],
    buf: [u8; 16],
    buf_len: usize,
}

impl Poly1305 {
    fn new(key: &[u8; 32]) -> Self {
        let t0 = u32::from_le_bytes([key[0], key[1], key[2], key[3]]) & 0x0FFF_FFFF;
        let t1 = u32::from_le_bytes([key[4], key[5], key[6], key[7]]) & 0x0FFF_FFFC;
        let t2 = u32::from_le_bytes([key[8], key[9], key[10], key[11]]) & 0x0FFF_FFFC;
        let t3 = u32::from_le_bytes([key[12], key[13], key[14], key[15]]) & 0x0FFF_FFFC;

        let r0 = u64::from(t0 & 0x03FF_FFFF);
        let r1 = u64::from((t0 >> 26) | ((t1 << 6) & 0x03FF_FFFF));
        let r2 = u64::from((t1 >> 20) | ((t2 << 12) & 0x03FF_FFFF));
        let r3 = u64::from((t2 >> 14) | ((t3 << 18) & 0x03FF_FFFF));
        let r4 = u64::from(t3 >> 8);

        let s = [
            u32::from_le_bytes([key[16], key[17], key[18], key[19]]),
            u32::from_le_bytes([key[20], key[21], key[22], key[23]]),
            u32::from_le_bytes([key[24], key[25], key[26], key[27]]),
            u32::from_le_bytes([key[28], key[29], key[30], key[31]]),
        ];

        Self {
            r: [r0, r1, r2, r3, r4],
            s,
            h: [0; 5],
            buf: [0; 16],
            buf_len: 0,
        }
    }

    fn process_block(&mut self, block: &[u8], is_final_partial: bool) {
        let mut b = [0u8; 17];
        b[..block.len()].copy_from_slice(block);
        if is_final_partial {
            b[block.len()] = 1;
        } else {
            b[16] = 1;
        }
        let t0 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let t1 = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let t2 = u32::from_le_bytes([b[8], b[9], b[10], b[11]]);
        let t3 = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
        let hi = u64::from(b[16]);

        self.h[0] += u64::from(t0 & 0x03FF_FFFF);
        self.h[1] += u64::from((t0 >> 26) | ((t1 << 6) & 0x03FF_FFFF));
        self.h[2] += u64::from((t1 >> 20) | ((t2 << 12) & 0x03FF_FFFF));
        self.h[3] += u64::from((t2 >> 14) | ((t3 << 18) & 0x03FF_FFFF));
        self.h[4] += u64::from(t3 >> 8) | (hi << 24);

        let [r0, r1, r2, r3, r4] = self.r;
        let s1 = r1 * 5;
        let s2 = r2 * 5;
        let s3 = r3 * 5;
        let s4 = r4 * 5;

        let [h0, h1, h2, h3, h4] = self.h;
        let d0 = u128::from(h0) * u128::from(r0)
            + u128::from(h1) * u128::from(s4)
            + u128::from(h2) * u128::from(s3)
            + u128::from(h3) * u128::from(s2)
            + u128::from(h4) * u128::from(s1);
        let mut d1 = u128::from(h0) * u128::from(r1)
            + u128::from(h1) * u128::from(r0)
            + u128::from(h2) * u128::from(s4)
            + u128::from(h3) * u128::from(s3)
            + u128::from(h4) * u128::from(s2);
        let mut d2 = u128::from(h0) * u128::from(r2)
            + u128::from(h1) * u128::from(r1)
            + u128::from(h2) * u128::from(r0)
            + u128::from(h3) * u128::from(s4)
            + u128::from(h4) * u128::from(s3);
        let mut d3 = u128::from(h0) * u128::from(r3)
            + u128::from(h1) * u128::from(r2)
            + u128::from(h2) * u128::from(r1)
            + u128::from(h3) * u128::from(r0)
            + u128::from(h4) * u128::from(s4);
        let mut d4 = u128::from(h0) * u128::from(r4)
            + u128::from(h1) * u128::from(r3)
            + u128::from(h2) * u128::from(r2)
            + u128::from(h3) * u128::from(r1)
            + u128::from(h4) * u128::from(r0);

        let mut c = d0 >> 26;
        let mut h0 = (d0 as u64) & 0x03FF_FFFF;
        d1 += c;
        c = d1 >> 26;
        let mut h1 = (d1 as u64) & 0x03FF_FFFF;
        d2 += c;
        c = d2 >> 26;
        let h2 = (d2 as u64) & 0x03FF_FFFF;
        d3 += c;
        c = d3 >> 26;
        let h3 = (d3 as u64) & 0x03FF_FFFF;
        d4 += c;
        c = d4 >> 26;
        let h4 = (d4 as u64) & 0x03FF_FFFF;

        h0 += (c as u64) * 5;
        let c2 = h0 >> 26;
        h0 &= 0x03FF_FFFF;
        h1 += c2;

        self.h = [h0, h1, h2, h3, h4];
    }

    fn update(&mut self, mut data: &[u8]) {
        if self.buf_len > 0 {
            let take = (16 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 16 {
                let blk = self.buf;
                self.process_block(&blk, false);
                self.buf_len = 0;
            }
        }
        while data.len() >= 16 {
            self.process_block(&data[..16], false);
            data = &data[16..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 16] {
        if self.buf_len > 0 {
            let len = self.buf_len;
            let blk = self.buf;
            self.process_block(&blk[..len], true);
            self.buf_len = 0;
        }

        let [mut h0, mut h1, mut h2, mut h3, mut h4] = self.h;
        let mut c = h1 >> 26;
        h1 &= 0x03FF_FFFF;
        h2 += c;
        c = h2 >> 26;
        h2 &= 0x03FF_FFFF;
        h3 += c;
        c = h3 >> 26;
        h3 &= 0x03FF_FFFF;
        h4 += c;
        c = h4 >> 26;
        h4 &= 0x03FF_FFFF;
        h0 += c * 5;
        c = h0 >> 26;
        h0 &= 0x03FF_FFFF;
        h1 += c;

        // Compute g = h - (2^130 - 5) = h + 5 - 2^130
        let mut g0 = h0 + 5;
        c = g0 >> 26;
        g0 &= 0x03FF_FFFF;
        let mut g1 = h1 + c;
        c = g1 >> 26;
        g1 &= 0x03FF_FFFF;
        let mut g2 = h2 + c;
        c = g2 >> 26;
        g2 &= 0x03FF_FFFF;
        let mut g3 = h3 + c;
        c = g3 >> 26;
        g3 &= 0x03FF_FFFF;
        let g4 = h4.wrapping_add(c).wrapping_sub(1 << 26);

        // Select h if g4 borrowed (bit 63 set), else g
        let mask = (g4 >> 63).wrapping_sub(1);
        let nmask = !mask;
        h0 = (h0 & nmask) | (g0 & mask);
        h1 = (h1 & nmask) | (g1 & mask);
        h2 = (h2 & nmask) | (g2 & mask);
        h3 = (h3 & nmask) | (g3 & mask);
        h4 = (h4 & nmask) | (g4 & mask);

        // Repack into 4 x u32 + add s mod 2^128
        let mut f0 = ((h0 | (h1 << 26)) & 0xFFFF_FFFF) + u64::from(self.s[0]);
        let mut f1 = (((h1 >> 6) | (h2 << 20)) & 0xFFFF_FFFF) + u64::from(self.s[1]) + (f0 >> 32);
        let mut f2 = (((h2 >> 12) | (h3 << 14)) & 0xFFFF_FFFF) + u64::from(self.s[2]) + (f1 >> 32);
        let f3 = (((h3 >> 18) | (h4 << 8)) & 0xFFFF_FFFF) + u64::from(self.s[3]) + (f2 >> 32);
        f0 &= 0xFFFF_FFFF;
        f1 &= 0xFFFF_FFFF;
        f2 &= 0xFFFF_FFFF;

        let mut tag = [0u8; 16];
        tag[0..4].copy_from_slice(&(f0 as u32).to_le_bytes());
        tag[4..8].copy_from_slice(&(f1 as u32).to_le_bytes());
        tag[8..12].copy_from_slice(&(f2 as u32).to_le_bytes());
        tag[12..16].copy_from_slice(&(f3 as u32).to_le_bytes());
        tag
    }
}

fn poly1305_aead_tag(key: &[u8; 32], nonce: &[u8; 12], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let otk_blk = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&otk_blk[..32]);

    let zeros = [0u8; 16];
    let mut poly = Poly1305::new(&otk);
    poly.update(aad);
    let aad_pad = (16 - (aad.len() % 16)) % 16;
    if aad_pad > 0 {
        poly.update(&zeros[..aad_pad]);
    }
    poly.update(ciphertext);
    let ct_pad = (16 - (ciphertext.len() % 16)) % 16;
    if ct_pad > 0 {
        poly.update(&zeros[..ct_pad]);
    }
    poly.update(&(aad.len() as u64).to_le_bytes());
    poly.update(&(ciphertext.len() as u64).to_le_bytes());
    poly.finalize()
}

/// RFC 8439 ChaCha20-Poly1305 AEAD encryption returning `ciphertext || 16-byte tag`.
pub fn chacha20_poly1305_seal(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> Vec<u8> {
    let mut out = vec![0u8; plaintext.len() + 16];
    out[..plaintext.len()].copy_from_slice(plaintext);
    chacha20_xor(key, 1, nonce, &mut out[..plaintext.len()]);
    let tag = poly1305_aead_tag(key, nonce, aad, &out[..plaintext.len()]);
    out[plaintext.len()..].copy_from_slice(&tag);
    out
}

/// RFC 8439 ChaCha20-Poly1305 AEAD decryption verifying the trailing 16-byte tag in constant time.
pub fn chacha20_poly1305_open(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext_and_tag: &[u8],
) -> Option<Vec<u8>> {
    if ciphertext_and_tag.len() < 16 {
        return None;
    }
    let ct_len = ciphertext_and_tag.len() - 16;
    let ct = &ciphertext_and_tag[..ct_len];
    let given_tag = &ciphertext_and_tag[ct_len..];
    let expected_tag = poly1305_aead_tag(key, nonce, aad, ct);
    if !ct_eq(&expected_tag, given_tag) {
        return None;
    }
    let mut pt = ct.to_vec();
    chacha20_xor(key, 1, nonce, &mut pt);
    Some(pt)
}

// =============================================================================
// 4. RFC 8032 ED25519 SIGNATURE VERIFICATION
// =============================================================================

/// Group order L = 2^252 + 27742317777372353535851937790883648493 (little-endian).
const ED25519_L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde,
    0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x10,
];

/// Field prime p = 2^255 - 19 (little-endian).
const FIELD_P: [u8; 32] = [
    0xed, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
    0xff, 0x7f,
];

fn le32_lt(a: &[u8; 32], b: &[u8; 32]) -> bool {
    for i in (0..32).rev() {
        if a[i] != b[i] {
            return a[i] < b[i];
        }
    }
    false
}

/// Reduces a 64-byte little-endian integer modulo the Ed25519 subgroup order L.
fn reduce_mod_l(input: &[u8; 64]) -> [u8; 32] {
    let mut x = [0i64; 64];
    for i in 0..64 {
        x[i] = i64::from(input[i]);
    }
    for i in (32..=63).rev() {
        let mut carry = 0i64;
        for j in (i - 32)..(i - 12) {
            x[j] += carry - 16 * x[i] * i64::from(ED25519_L[j - (i - 32)]);
            carry = (x[j] + 128) >> 8;
            x[j] -= carry << 8;
        }
        x[i - 12] += carry;
        x[i] = 0;
    }
    let mut carry = 0i64;
    for j in 0..32 {
        x[j] += carry - (x[31] >> 4) * i64::from(ED25519_L[j]);
        carry = x[j] >> 8;
        x[j] &= 255;
    }
    for j in 0..32 {
        x[j] -= carry * i64::from(ED25519_L[j]);
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        if i < 31 {
            x[i + 1] += x[i] >> 8;
        }
        out[i] = (x[i] & 255) as u8;
    }
    out
}

/// Extended twisted Edwards point `(X, Y, Z, T)` with `x = X/Z`, `y = Y/Z`, `x*y = T/Z`.
#[derive(Clone, Copy)]
struct EdPoint {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}

impl EdPoint {
    fn identity() -> Self {
        Self {
            x: FE_ZERO,
            y: FE_ONE,
            z: FE_ONE,
            t: FE_ZERO,
        }
    }

    fn basepoint() -> Self {
        Self {
            x: FE_BX,
            y: FE_BY,
            z: FE_ONE,
            t: fe_mul(&FE_BX, &FE_BY),
        }
    }

    fn cswap(p: &mut Self, q: &mut Self, b: u8) {
        fe_cswap(&mut p.x, &mut q.x, b);
        fe_cswap(&mut p.y, &mut q.y, b);
        fe_cswap(&mut p.z, &mut q.z, b);
        fe_cswap(&mut p.t, &mut q.t, b);
    }

    fn add(p: &Self, q: &Self) -> Self {
        let a = fe_sub(&p.y, &p.x);
        let t = fe_sub(&q.y, &q.x);
        let a = fe_mul(&a, &t);

        let b = fe_add(&p.x, &p.y);
        let t = fe_add(&q.x, &q.y);
        let b = fe_mul(&b, &t);

        let c = fe_mul(&p.t, &q.t);
        let c = fe_mul(&c, &FE_D2);

        let d = fe_mul(&p.z, &q.z);
        let d = fe_add(&d, &d);

        let e = fe_sub(&b, &a);
        let f = fe_sub(&d, &c);
        let g = fe_add(&d, &c);
        let h = fe_add(&b, &a);

        Self {
            x: fe_mul(&e, &f),
            y: fe_mul(&h, &g),
            z: fe_mul(&g, &f),
            t: fe_mul(&e, &h),
        }
    }

    fn negate(&self) -> Self {
        Self {
            x: fe_sub(&FE_ZERO, &self.x),
            y: self.y,
            z: self.z,
            t: fe_sub(&FE_ZERO, &self.t),
        }
    }

    fn scalar_mult(&self, scalar: &[u8; 32]) -> Self {
        let mut p = Self::identity();
        let mut q = *self;
        for i in (0..=255).rev() {
            let b = (scalar[i >> 3] >> (i & 7)) & 1;
            Self::cswap(&mut p, &mut q, b);
            q = Self::add(&q, &p);
            p = Self::add(&p, &p);
            Self::cswap(&mut p, &mut q, b);
        }
        p
    }

    fn pack(&self) -> [u8; 32] {
        let zi = fe_inv(&self.z);
        let tx = fe_mul(&self.x, &zi);
        let ty = fe_mul(&self.y, &zi);
        let mut r = fe_pack(&ty);
        r[31] ^= fe_parity(&tx) << 7;
        r
    }

    fn unpack(s: &[u8; 32]) -> Option<Self> {
        let mut y_bytes = *s;
        let x_sign = y_bytes[31] >> 7;
        y_bytes[31] &= 0x7F;
        if !le32_lt(&y_bytes, &FIELD_P) {
            return None; // Non-canonical y >= p rejected per RFC 8032 §5.1.3
        }
        let y = fe_unpack(&y_bytes);
        let y2 = fe_sq(&y);
        let u = fe_sub(&y2, &FE_ONE); // y^2 - 1
        let v = fe_add(&fe_mul(&y2, &FE_D), &FE_ONE); // d*y^2 + 1
        let v2 = fe_sq(&v);
        let v3 = fe_mul(&v2, &v);
        let uv3 = fe_mul(&u, &v3);
        let uv7 = fe_mul(&uv3, &fe_sq(&v2));
        let mut x = fe_mul(&uv3, &fe_pow2523(&uv7));

        let vx2 = fe_mul(&fe_sq(&x), &v);
        let check_pos = fe_sub(&vx2, &u);
        if fe_is_nonzero(&check_pos) {
            let check_neg = fe_add(&vx2, &u);
            if fe_is_nonzero(&check_neg) {
                return None; // Not on curve
            }
            x = fe_mul(&x, &FE_SQRT_M1);
        }
        if !fe_is_nonzero(&x) && x_sign == 1 {
            return None; // Negative zero x rejected per RFC 8032 §5.1.3
        }
        if fe_parity(&x) != x_sign {
            x = fe_sub(&FE_ZERO, &x);
        }
        Some(Self {
            x,
            y,
            z: FE_ONE,
            t: fe_mul(&x, &y),
        })
    }
}

/// Verifies an **RFC 8032 Ed25519** signature (`sig: [u8; 64]`) over `msg`
/// using the 32-byte public key `pubkey`.
pub fn verify_ed25519(pubkey: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let mut r_bytes = [0u8; 32];
    let mut s_bytes = [0u8; 32];
    r_bytes.copy_from_slice(&sig[0..32]);
    s_bytes.copy_from_slice(&sig[32..64]);

    // RFC 8032 §5.1.7: S must be strictly less than L (prevents signature malleability)
    if !le32_lt(&s_bytes, &ED25519_L) {
        return false;
    }

    let Some(a_point) = EdPoint::unpack(pubkey) else {
        return false;
    };

    // h = SHA-512(R || A || M) mod L
    let mut sha = Sha512::new();
    sha.update(&r_bytes);
    sha.update(pubkey);
    sha.update(msg);
    let h_digest = sha.finalize();
    let h_scalar = reduce_mod_l(&h_digest);

    // Check [S]B - [h]A == R (strictly encoded)
    let sb = EdPoint::basepoint().scalar_mult(&s_bytes);
    let neg_ha = a_point.negate().scalar_mult(&h_scalar);
    let r_check = EdPoint::add(&sb, &neg_ha).pack();
    ct_eq(&r_check, &r_bytes)
}

/// Derives the 32-byte **RFC 8032 Ed25519** public key from a 32-byte secret seed.
pub fn ed25519_public_key(seed: &[u8; 32]) -> [u8; 32] {
    let h = Sha512::digest(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&h[0..32]);
    a[0] &= 248;
    a[31] &= 63;
    a[31] |= 64;
    EdPoint::basepoint().scalar_mult(&a).pack()
}

/// Computes an **RFC 8032 Ed25519** deterministic signature (`[u8; 64]`) over `msg`
/// using the 32-byte secret `seed`.
pub fn ed25519_sign(seed: &[u8; 32], msg: &[u8]) -> [u8; 64] {
    let h = Sha512::digest(seed);
    let mut a = [0u8; 32];
    a.copy_from_slice(&h[0..32]);
    a[0] &= 248;
    a[31] &= 63;
    a[31] |= 64;
    let prefix = &h[32..64];
    let pk = EdPoint::basepoint().scalar_mult(&a).pack();

    // r = SHA-512(prefix || msg) mod L
    let mut r_sha = Sha512::new();
    r_sha.update(prefix);
    r_sha.update(msg);
    let r = reduce_mod_l(&r_sha.finalize());
    let r_enc = EdPoint::basepoint().scalar_mult(&r).pack();

    // k = SHA-512(R || A || msg) mod L
    let mut k_sha = Sha512::new();
    k_sha.update(&r_enc);
    k_sha.update(&pk);
    k_sha.update(msg);
    let k = reduce_mod_l(&k_sha.finalize());

    // S = (r + k * a) mod L (exact 64-byte little-endian schoolbook multiply-add)
    let mut prod = [0u64; 64];
    for i in 0..32 {
        prod[i] = u64::from(r[i]);
    }
    for i in 0..32 {
        let ki = u64::from(k[i]);
        for j in 0..32 {
            prod[i + j] += ki * u64::from(a[j]);
        }
    }
    let mut carry = 0u64;
    let mut wide = [0u8; 64];
    for i in 0..64 {
        let v = prod[i] + carry;
        wide[i] = (v & 0xFF) as u8;
        carry = v >> 8;
    }
    let s = reduce_mod_l(&wide);

    let mut sig = [0u8; 64];
    sig[0..32].copy_from_slice(&r_enc);
    sig[32..64].copy_from_slice(&s);
    sig
}

/// Pure `#![no_std]` standard RFC 4648 Base64 encoder (with `=` padding when `pad == true`).
pub fn base64_encode(input: &[u8], pad: bool) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < input.len() {
        let b0 = u32::from(input[i]);
        let b1 = if i + 1 < input.len() { u32::from(input[i + 1]) } else { 0 };
        let b2 = if i + 2 < input.len() { u32::from(input[i + 2]) } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if i + 1 < input.len() {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else if pad {
            out.push('=');
        }
        if i + 2 < input.len() {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else if pad {
            out.push('=');
        }
        i += 3;
    }
    out
}

/// Pure `#![no_std]` RFC 4648 Base64 decoder (ignores ASCII whitespace/newlines).
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut vals = Vec::with_capacity(s.len());
    let mut pad = 0usize;
    for b in s.bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            pad += 1;
            vals.push(0u8);
            continue;
        }
        if pad > 0 {
            return None;
        }
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        vals.push(v);
    }
    if !vals.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity((vals.len() / 4) * 3);
    for chunk in vals.as_chunks::<4>().0 {
        let t = (u32::from(chunk[0]) << 18)
            | (u32::from(chunk[1]) << 12)
            | (u32::from(chunk[2]) << 6)
            | u32::from(chunk[3]);
        out.push(((t >> 16) & 0xFF) as u8);
        out.push(((t >> 8) & 0xFF) as u8);
        out.push((t & 0xFF) as u8);
    }
    for _ in 0..pad.min(2) {
        out.pop();
    }
    Some(out)
}

// =============================================================================
// 4. PURE FIPS 197 AES-128 / AES-256 + NIST SP 800-38D AES-GCM AEAD
// =============================================================================

const AES_SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const AES_RCON: [u8; 11] = [0x00, 0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x1b, 0x36];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ (if (x & 0x80) != 0 { 0x1b } else { 0 })
}

fn aes_expand_key(key: &[u8]) -> ([[u8; 16]; 15], usize) {
    let nk = key.len() / 4; // 4 (AES-128) or 8 (AES-256)
    let nr = nk + 6; // 10 or 14
    let mut w = [[0u8; 4]; 60];
    for i in 0..nk {
        w[i] = [key[4 * i], key[4 * i + 1], key[4 * i + 2], key[4 * i + 3]];
    }
    for i in nk..4 * (nr + 1) {
        let mut temp = w[i - 1];
        if i % nk == 0 {
            temp = [
                AES_SBOX[temp[1] as usize] ^ AES_RCON[i / nk],
                AES_SBOX[temp[2] as usize],
                AES_SBOX[temp[3] as usize],
                AES_SBOX[temp[0] as usize],
            ];
        } else if nk > 6 && i % nk == 4 {
            for b in &mut temp {
                *b = AES_SBOX[*b as usize];
            }
        }
        for k in 0..4 {
            w[i][k] = w[i - nk][k] ^ temp[k];
        }
    }
    let mut rk = [[0u8; 16]; 15];
    for r in 0..=nr {
        for c in 0..4 {
            rk[r][c * 4..c * 4 + 4].copy_from_slice(&w[r * 4 + c]);
        }
    }
    (rk, nr)
}

fn aes_encrypt_block(rk: &[[u8; 16]; 15], nr: usize, input: &[u8; 16]) -> [u8; 16] {
    let mut s = *input;
    for i in 0..16 {
        s[i] ^= rk[0][i];
    }
    for (round, round_key) in rk.iter().enumerate().take(nr + 1).skip(1) {
        // SubBytes
        for b in &mut s {
            *b = AES_SBOX[*b as usize];
        }
        // ShiftRows (column-major state)
        let t = s;
        s[1] = t[5]; s[5] = t[9]; s[9] = t[13]; s[13] = t[1];
        s[2] = t[10]; s[6] = t[14]; s[10] = t[2]; s[14] = t[6];
        s[3] = t[15]; s[7] = t[3]; s[11] = t[7]; s[15] = t[11];
        // MixColumns (all rounds except final)
        if round < nr {
            for c in 0..4 {
                let i = c * 4;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                let tx = a0 ^ a1 ^ a2 ^ a3;
                s[i] = a0 ^ tx ^ xtime(a0 ^ a1);
                s[i + 1] = a1 ^ tx ^ xtime(a1 ^ a2);
                s[i + 2] = a2 ^ tx ^ xtime(a2 ^ a3);
                s[i + 3] = a3 ^ tx ^ xtime(a3 ^ a0);
            }
        }
        for i in 0..16 {
            s[i] ^= round_key[i];
        }
    }
    s
}

fn ghash_mul(x: &[u8; 16], y: &[u8; 16]) -> [u8; 16] {
    let mut z = 0u128;
    let mut v = u128::from_be_bytes(*y);
    let xb = u128::from_be_bytes(*x);
    for i in 0..128 {
        if ((xb >> (127 - i)) & 1) != 0 {
            z ^= v;
        }
        let lsb = v & 1;
        v >>= 1;
        if lsb != 0 {
            v ^= 0xE100_0000_0000_0000_0000_0000_0000_0000u128;
        }
    }
    z.to_be_bytes()
}

fn ghash(h: &[u8; 16], aad: &[u8], ct: &[u8]) -> [u8; 16] {
    let mut y = [0u8; 16];
    let mut update_blocks = |data: &[u8]| {
        for chunk in data.chunks(16) {
            for (i, &b) in chunk.iter().enumerate() {
                y[i] ^= b;
            }
            y = ghash_mul(&y, h);
        }
    };
    update_blocks(aad);
    update_blocks(ct);
    let mut lens = [0u8; 16];
    lens[0..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    lens[8..16].copy_from_slice(&((ct.len() as u64) * 8).to_be_bytes());
    for i in 0..16 {
        y[i] ^= lens[i];
    }
    ghash_mul(&y, h)
}

/// Pure `#![no_std]` **AES-128-GCM / AES-256-GCM** (`key.len()` = 16 or 32) AEAD seal (`ciphertext || 16-byte tag`).
pub fn aes_gcm_seal(key: &[u8], nonce: &[u8; 12], aad: &[u8], plaintext: &[u8]) -> Vec<u8> {
    debug_assert!(key.len() == 16 || key.len() == 32);
    let (rk, nr) = aes_expand_key(key);
    let h = aes_encrypt_block(&rk, nr, &[0u8; 16]);
    let mut j0 = [0u8; 16];
    j0[0..12].copy_from_slice(nonce);
    j0[15] = 1;
    let s0 = aes_encrypt_block(&rk, nr, &j0);

    let mut out = Vec::with_capacity(plaintext.len() + 16);
    let mut ctr = 2u32;
    for chunk in plaintext.chunks(16) {
        let mut cb = j0;
        cb[12..16].copy_from_slice(&ctr.to_be_bytes());
        ctr = ctr.wrapping_add(1);
        let ks = aes_encrypt_block(&rk, nr, &cb);
        for (i, &p) in chunk.iter().enumerate() {
            out.push(p ^ ks[i]);
        }
    }
    let mut tag = ghash(&h, aad, &out);
    for i in 0..16 {
        tag[i] ^= s0[i];
    }
    out.extend_from_slice(&tag);
    out
}

/// Pure `#![no_std]` **AES-128-GCM / AES-256-GCM** AEAD open (verifies 16-byte tag in constant time).
pub fn aes_gcm_open(key: &[u8], nonce: &[u8; 12], aad: &[u8], ct_and_tag: &[u8]) -> Option<Vec<u8>> {
    if (key.len() != 16 && key.len() != 32) || ct_and_tag.len() < 16 {
        return None;
    }
    let (ct, tag_in) = ct_and_tag.split_at(ct_and_tag.len() - 16);
    let (rk, nr) = aes_expand_key(key);
    let h = aes_encrypt_block(&rk, nr, &[0u8; 16]);
    let mut j0 = [0u8; 16];
    j0[0..12].copy_from_slice(nonce);
    j0[15] = 1;
    let s0 = aes_encrypt_block(&rk, nr, &j0);

    let mut exp_tag = ghash(&h, aad, ct);
    for i in 0..16 {
        exp_tag[i] ^= s0[i];
    }
    if !ct_eq(&exp_tag, tag_in) {
        return None;
    }

    let mut plain = Vec::with_capacity(ct.len());
    let mut ctr = 2u32;
    for chunk in ct.chunks(16) {
        let mut cb = j0;
        cb[12..16].copy_from_slice(&ctr.to_be_bytes());
        ctr = ctr.wrapping_add(1);
        let ks = aes_encrypt_block(&rk, nr, &cb);
        for (i, &c) in chunk.iter().enumerate() {
            plain.push(c ^ ks[i]);
        }
    }
    Some(plain)
}

/// Parses a fixed-length lowercase/uppercase hex string into `[u8; N]`.
pub fn decode_hex_array<const N: usize>(hex: &str) -> Option<[u8; N]> {
    let bytes = hex.as_bytes();
    if bytes.len() != N * 2 {
        return None;
    }
    let mut out = [0u8; N];
    for i in 0..N {
        let hi = hex_nibble(bytes[2 * i])?;
        let lo = hex_nibble(bytes[2 * i + 1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

#[inline]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x25519_rfc7748_test_vectors() {
        // RFC 7748 §5.2 Vector 1
        let scalar: [u8; 32] =
            decode_hex_array("a546e36bf0527c9d3b16154b82465edd62144c0ac1fc5a18506a2244ba449ac4")
                .unwrap();
        let u_in: [u8; 32] =
            decode_hex_array("e6db6867583030db3594c1a424b15f7c726624ec26b3353b10a903a6d0ab1c4c")
                .unwrap();
        let expected: [u8; 32] =
            decode_hex_array("c3da55379de9c6908e94ea4df28d084f32eccf03491c71f754b4075577a28552")
                .unwrap();
        assert_eq!(x25519_scalarmult(&scalar, &u_in), expected);

        // RFC 7748 §6.1 Alice & Bob Diffie-Hellman exchange
        let alice_priv: [u8; 32] =
            decode_hex_array("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
                .unwrap();
        let alice_pub_exp: [u8; 32] =
            decode_hex_array("8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a")
                .unwrap();
        let bob_priv: [u8; 32] =
            decode_hex_array("5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb")
                .unwrap();
        let bob_pub_exp: [u8; 32] =
            decode_hex_array("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f")
                .unwrap();
        let shared_exp: [u8; 32] =
            decode_hex_array("4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742")
                .unwrap();

        let alice_pub = x25519_public_key(&alice_priv);
        let bob_pub = x25519_public_key(&bob_priv);
        assert_eq!(alice_pub, alice_pub_exp);
        assert_eq!(bob_pub, bob_pub_exp);
        assert_eq!(x25519_diffie_hellman(&alice_priv, &bob_pub), Some(shared_exp));
        assert_eq!(x25519_diffie_hellman(&bob_priv, &alice_pub), Some(shared_exp));
    }

    #[test]
    fn chacha20_poly1305_rfc8439_section_2_8_2_vector() {
        let key: [u8; 32] =
            decode_hex_array("808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f")
                .unwrap();
        let nonce: [u8; 12] = decode_hex_array("070000004041424344454647").unwrap();
        let aad: [u8; 12] = decode_hex_array("50515253c0c1c2c3c4c5c6c7").unwrap();
        let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

        let sealed = chacha20_poly1305_seal(&key, &nonce, &aad, plaintext);
        let exp_ct_prefix: [u8; 16] =
            decode_hex_array("d31a8d34648e60db7b86afbc53ef7ec2").unwrap();
        let exp_tag: [u8; 16] =
            decode_hex_array("1ae10b594f09e26a7e902ecbd0600691").unwrap();
        assert_eq!(&sealed[..16], &exp_ct_prefix);
        assert_eq!(&sealed[sealed.len() - 16..], &exp_tag);

        let opened = chacha20_poly1305_open(&key, &nonce, &aad, &sealed).expect("open valid");
        assert_eq!(opened.as_slice(), plaintext);

        // Tampering any byte must fail AEAD verification
        let mut tampered = sealed.clone();
        tampered[5] ^= 0x80;
        assert!(chacha20_poly1305_open(&key, &nonce, &aad, &tampered).is_none());
    }

    #[test]
    fn ed25519_rfc8032_section_7_1_vectors() {
        // Test 1: empty message
        let pk1: [u8; 32] =
            decode_hex_array("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
                .unwrap();
        let sig1: [u8; 64] = decode_hex_array(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155\
             5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        )
        .unwrap();
        assert!(verify_ed25519(&pk1, b"", &sig1));
        assert!(!verify_ed25519(&pk1, b"x", &sig1));

        // Test 2: 1-byte message 0x72
        let pk2: [u8; 32] =
            decode_hex_array("3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c")
                .unwrap();
        let sig2: [u8; 64] = decode_hex_array(
            "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da\
             085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
        )
        .unwrap();
        assert!(verify_ed25519(&pk2, &[0x72], &sig2));

        // Test 3: 2-byte message 0xaf82
        let pk3: [u8; 32] =
            decode_hex_array("fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025")
                .unwrap();
        let sig3: [u8; 64] = decode_hex_array(
            "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac\
             18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
        )
        .unwrap();
        assert!(verify_ed25519(&pk3, &[0xaf, 0x82], &sig3));

        // Malleated signature (bit flip in R or S) must fail
        let mut bad_sig = sig3;
        bad_sig[63] ^= 0x01;
        assert!(!verify_ed25519(&pk3, &[0xaf, 0x82], &bad_sig));

        // RFC 8032 §7.1 Signing Test Vectors 1 & 2 (exact byte-for-byte match!)
        let seed1: [u8; 32] =
            decode_hex_array("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
                .unwrap();
        assert_eq!(ed25519_public_key(&seed1), pk1);
        assert_eq!(ed25519_sign(&seed1, b""), sig1);

        let seed2: [u8; 32] =
            decode_hex_array("4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb")
                .unwrap();
        assert_eq!(ed25519_public_key(&seed2), pk2);
        assert_eq!(ed25519_sign(&seed2, &[0x72]), sig2);

        // NIST SP 800-38D AES-256-GCM & AES-128-GCM roundtrip + tamper detection
        let aes_key = [0x42u8; 32];
        let nonce = [0x11u8; 12];
        let sealed = aes_gcm_seal(&aes_key, &nonce, b"SSH-AAD", b"SFTP-v3-payload");
        assert_eq!(aes_gcm_open(&aes_key, &nonce, b"SSH-AAD", &sealed).unwrap(), b"SFTP-v3-payload");
        let mut bad = sealed.clone();
        bad[0] ^= 1;
        assert!(aes_gcm_open(&aes_key, &nonce, b"SSH-AAD", &bad).is_none());

        // Base64 roundtrip
        let b64 = base64_encode(b"openssh-key-v1\0", true);
        assert_eq!(base64_decode(&b64).unwrap(), b"openssh-key-v1\0");
    }
}
