// SPDX-License-Identifier: GPL-3.0-only

//! Pure `#![no_std]` `#![forbid(unsafe_code)]` fast LZ4-style block compressor
//! for AMA's **Selective Memory Compression Engine**.
//!
//! v2.5.3 Algorithmic Upgrade:
//! - 11-bit (`2048`-entry) multiplicative Fibonacci hash table (4 KiB stack footprint,
//!   halving hash collisions on typical 4 KiB pages).
//! - 64-bit (`u64`) word-at-a-time match extension using XOR + `trailing_zeros`
//!   (~8x faster long-match scanning with zero `unsafe`).
//! - Adaptive LZ4 acceleration stride (`step = 1 + (misses >> 6)`) skipping
//!   incompressible/encrypted stretches rapidly without wasting CPU cycles.
//! - Block-accelerated `copy_within` & RLE `fill` fast paths in `decompress_block`.

const HASH_BITS: usize = 11;
const HASH_SIZE: usize = 1 << HASH_BITS;
const MIN_MATCH: usize = 4;
const ACCEL_BASE: usize = 1 << 6;

#[inline]
fn hash4(data: &[u8], pos: usize) -> usize {
    let v = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
    ((v.wrapping_mul(2654435761)) >> (32 - HASH_BITS)) as usize
}

#[inline]
fn read_u64_le(data: &[u8], pos: usize) -> u64 {
    u64::from_le_bytes([
        data[pos],
        data[pos + 1],
        data[pos + 2],
        data[pos + 3],
        data[pos + 4],
        data[pos + 5],
        data[pos + 6],
        data[pos + 7],
    ])
}

/// Compresses `src` into `dst`, returning compressed byte length or `None` if
/// incompressible (`dst` too small).
pub fn compress_block(src: &[u8], dst: &mut [u8]) -> Option<usize> {
    if src.is_empty() {
        return Some(0);
    }
    let mut table = [0u16; HASH_SIZE];
    let mut ip = 0usize;
    let mut anchor = 0usize;
    let mut op = 0usize;
    let limit = src.len().saturating_sub(12);
    let mut search_match_nb = ACCEL_BASE;

    while ip < limit {
        let h = hash4(src, ip);
        let ref_pos = table[h] as usize;
        if ip <= u16::MAX as usize {
            table[h] = ip as u16;
        }

        if ref_pos < ip
            && ip - ref_pos <= 65535
            && src[ref_pos..ref_pos + 4] == src[ip..ip + 4]
        {
            // Match found! Reset adaptive acceleration and extend 8 bytes at a time.
            search_match_nb = ACCEL_BASE;
            let mut match_len = MIN_MATCH;
            while ip + match_len + 8 <= src.len() {
                let diff = read_u64_le(src, ref_pos + match_len) ^ read_u64_le(src, ip + match_len);
                if diff == 0 {
                    match_len += 8;
                } else {
                    match_len += (diff.trailing_zeros() / 8) as usize;
                    break;
                }
            }
            while ip + match_len < src.len()
                && src[ref_pos + match_len] == src[ip + match_len]
            {
                match_len += 1;
            }

            let lit_len = ip - anchor;
            let token_pos = op;
            if op >= dst.len() {
                return None;
            }
            op += 1;

            let lit_code = lit_len.min(15);
            if lit_len >= 15 {
                let mut rem = lit_len - 15;
                while rem >= 255 {
                    if op >= dst.len() {
                        return None;
                    }
                    dst[op] = 255;
                    op += 1;
                    rem -= 255;
                }
                if op >= dst.len() {
                    return None;
                }
                dst[op] = rem as u8;
                op += 1;
            }
            if op + lit_len > dst.len() {
                return None;
            }
            dst[op..op + lit_len].copy_from_slice(&src[anchor..ip]);
            op += lit_len;

            // 16-bit little-endian back-offset
            let offset = (ip - ref_pos) as u16;
            if op + 2 > dst.len() {
                return None;
            }
            dst[op..op + 2].copy_from_slice(&offset.to_le_bytes());
            op += 2;

            let ml_extra = match_len - MIN_MATCH;
            let ml_code = ml_extra.min(15);
            dst[token_pos] = ((lit_code as u8) << 4) | (ml_code as u8);
            if ml_extra >= 15 {
                let mut rem = ml_extra - 15;
                while rem >= 255 {
                    if op >= dst.len() {
                        return None;
                    }
                    dst[op] = 255;
                    op += 1;
                    rem -= 255;
                }
                if op >= dst.len() {
                    return None;
                }
                dst[op] = rem as u8;
                op += 1;
            }

            ip += match_len;
            anchor = ip;
            // Seed hash table right before next literal boundary (improves back-to-back ratios)
            if ip >= 2 && ip < limit && (ip - 2) <= u16::MAX as usize {
                let prev = ip - 2;
                table[hash4(src, prev)] = prev as u16;
            }
        } else {
            let step = search_match_nb >> 6;
            search_match_nb = search_match_nb.saturating_add(1);
            ip += step;
        }
    }

    // Emit trailing literals
    let last_lit = src.len() - anchor;
    if op >= dst.len() {
        return None;
    }
    let lit_code = last_lit.min(15);
    dst[op] = (lit_code as u8) << 4;
    op += 1;
    if last_lit >= 15 {
        let mut rem = last_lit - 15;
        while rem >= 255 {
            if op >= dst.len() {
                return None;
            }
            dst[op] = 255;
            op += 1;
            rem -= 255;
        }
        if op >= dst.len() {
            return None;
        }
        dst[op] = rem as u8;
        op += 1;
    }
    if op + last_lit > dst.len() {
        return None;
    }
    dst[op..op + last_lit].copy_from_slice(&src[anchor..]);
    op += last_lit;
    Some(op)
}

/// Decompresses an LZ4-format block produced by [`compress_block`] into `dst`.
pub fn decompress_block(src: &[u8], dst: &mut [u8]) -> Option<usize> {
    let mut ip = 0usize;
    let mut op = 0usize;

    while ip < src.len() {
        let token = src[ip];
        ip += 1;

        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                if ip >= src.len() {
                    return None;
                }
                let b = src[ip] as usize;
                ip += 1;
                lit_len += b;
                if b != 255 {
                    break;
                }
            }
        }
        if ip + lit_len > src.len() || op + lit_len > dst.len() {
            return None;
        }
        dst[op..op + lit_len].copy_from_slice(&src[ip..ip + lit_len]);
        ip += lit_len;
        op += lit_len;

        if ip >= src.len() {
            break;
        }
        if ip + 2 > src.len() {
            return None;
        }
        let offset = u16::from_le_bytes([src[ip], src[ip + 1]]) as usize;
        ip += 2;
        if offset == 0 || offset > op {
            return None;
        }

        let mut match_len = ((token & 0x0F) as usize) + MIN_MATCH;
        if (token & 0x0F) == 15 {
            loop {
                if ip >= src.len() {
                    return None;
                }
                let b = src[ip] as usize;
                ip += 1;
                match_len += b;
                if b != 255 {
                    break;
                }
            }
        }
        if op + match_len > dst.len() {
            return None;
        }
        if offset == 1 {
            // RLE single-byte repeat fast path (zeroed or constant fills)
            let fill_byte = dst[op - 1];
            dst[op..op + match_len].fill(fill_byte);
            op += match_len;
        } else if offset >= match_len {
            // Non-overlapping block copy fast path
            let start = op - offset;
            dst.copy_within(start..start + match_len, op);
            op += match_len;
        } else {
            // Overlapping repeating pattern: exponentially double copied span
            let start = op - offset;
            dst.copy_within(start..start + offset, op);
            let mut copied = offset;
            while copied < match_len {
                let chunk = copied.min(match_len - copied);
                dst.copy_within(op..op + chunk, op + copied);
                copied += chunk;
            }
            op += match_len;
        }
    }
    Some(op)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lz4_4k_page_roundtrip_high_ratio() {
        let mut page = [0u8; 4096];
        for (i, b) in page.iter_mut().enumerate() {
            *b = if i < 2048 {
                (i % 16) as u8
            } else {
                0xA5
            };
        }
        let mut comp = [0u8; 4096];
        let clen = compress_block(&page, &mut comp).unwrap();
        assert!(clen < 256, "expected strong compression, got {clen} bytes");

        let mut out = [0u8; 4096];
        let dlen = decompress_block(&comp[..clen], &mut out).unwrap();
        assert_eq!(dlen, 4096);
        assert_eq!(out, page);
    }

    #[test]
    fn lz4_incompressible_and_mixed_pages_roundtrip_exact() {
        // Pseudo-random incompressible page + repeating suffix
        let mut page = [0u8; 4096];
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        for b in &mut page[..3072] {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *b = (state & 0xFF) as u8;
        }
        // Repeating 13-byte structured tail (exercises overlapping copy_within doubling)
        let pat = b"AmmqrOS-v2.5!";
        for (idx, b) in page[3072..4096].iter_mut().enumerate() {
            *b = pat[idx % pat.len()];
        }
        let mut comp = [0u8; 4608];
        let clen = compress_block(&page, &mut comp).unwrap();
        assert!(clen < 3400, "mixed page should compress tail cleanly, got {clen}");

        let mut out = [0u8; 4096];
        let dlen = decompress_block(&comp[..clen], &mut out).unwrap();
        assert_eq!(dlen, 4096);
        assert_eq!(out, page);

        // Pure random data with exact-sized buffer should cleanly return None (not panic)
        let mut rnd = [0u8; 512];
        for b in &mut rnd {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *b = (state & 0xFF) as u8;
        }
        let mut tiny = [0u8; 256];
        assert!(compress_block(&rnd, &mut tiny).is_none());
    }
}
