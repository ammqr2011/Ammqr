// SPDX-License-Identifier: GPL-3.0-only

//! Kernel invariant assertions and KASAN-lite redzone poisoning helpers.

pub const KASAN_REDZONE_BYTE: u8 = 0xFA;
pub const KASAN_FREED_BYTE: u8 = 0xFD;

#[inline]
pub fn kassert(cond: bool, msg: &str) {
    if !cond {
        panic!("kassert failed: {}", msg);
    }
}

/// Validates redzone poisoning on a guarded slab buffer (no-alloc smoke check).
pub fn kasan_poison_and_verify(buf: &mut [u8]) {
    kassert(buf.len() >= 16, "kasan buffer too small");
    let rz = 8usize;
    let payload_end = buf.len() - rz;
    for b in &mut buf[..rz] {
        *b = KASAN_REDZONE_BYTE;
    }
    for b in &mut buf[payload_end..] {
        *b = KASAN_REDZONE_BYTE;
    }
    for (i, b) in buf[rz..payload_end].iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(37);
    }
    for &b in &buf[..rz] {
        kassert(b == KASAN_REDZONE_BYTE, "KASAN-lite left redzone corrupted");
    }
    for &b in &buf[payload_end..] {
        kassert(b == KASAN_REDZONE_BYTE, "KASAN-lite right redzone corrupted");
    }
    for b in &mut buf[rz..payload_end] {
        *b = KASAN_FREED_BYTE;
    }
}
