// SPDX-License-Identifier: GPL-3.0-only

//! Pure `#![forbid(unsafe_code)]` ChaCha20 CSPRNG seeded from hardware entropy
//! (`RDRAND`/`RDSEED` or ARM `RNDR`), CPU timestamp jitter, and `BootInfo`.

use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use ammqr_hal::boot::BootInfo;

static SEEDED: AtomicBool = AtomicBool::new(false);
static STATE_KEY: [AtomicU64; 4] = [
    AtomicU64::new(0x243F_6A88_85A3_08D3),
    AtomicU64::new(0x1319_8A2E_0370_7344),
    AtomicU64::new(0xA409_3822_299F_31D0),
    AtomicU64::new(0x082E_FA98_EC4E_6C89),
];
static COUNTER: AtomicU64 = AtomicU64::new(1);

#[inline]
fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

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

fn chacha20_block(key: [u64; 4], counter: u64) -> [u32; 16] {
    let mut state = [
        0x6170_7865,
        0x3320_646E,
        0x7962_2D32,
        0x6B20_6574,
        key[0] as u32,
        (key[0] >> 32) as u32,
        key[1] as u32,
        (key[1] >> 32) as u32,
        key[2] as u32,
        (key[2] >> 32) as u32,
        key[3] as u32,
        (key[3] >> 32) as u32,
        counter as u32,
        (counter >> 32) as u32,
        0xA55A_5AA5,
        0x3C69_C396,
    ];
    let orig = state;
    for _ in 0..10 {
        quarter_round(&mut state, 0, 4, 8, 12);
        quarter_round(&mut state, 1, 5, 9, 13);
        quarter_round(&mut state, 2, 6, 10, 14);
        quarter_round(&mut state, 3, 7, 11, 15);
        quarter_round(&mut state, 0, 5, 10, 15);
        quarter_round(&mut state, 1, 6, 11, 12);
        quarter_round(&mut state, 2, 7, 8, 13);
        quarter_round(&mut state, 3, 4, 9, 14);
    }
    for i in 0..16 {
        state[i] = state[i].wrapping_add(orig[i]);
    }
    state
}

pub fn init(boot: &BootInfo) {
    let mut seed = [
        mix64(boot.hhdm_offset ^ boot.total_usable_bytes),
        mix64(boot.kernel_virt_start ^ boot.kernel_virt_end),
        mix64(boot.rsdp_addr.unwrap_or(0x55AA_AA55) ^ (boot.mem_count as u64)),
        mix64(boot.dtb_virt_addr.unwrap_or(0xCAFE_BABE) as u64),
    ];

    for slot in &mut seed {
        if let Some(hw) = ammqr_hal::hw_random_u64() {
            *slot ^= mix64(hw);
        }
        // Sample timestamp jitter across short spin windows.
        let t0 = ammqr_hal::read_timestamp();
        for _ in 0..32 {
            core::hint::spin_loop();
        }
        let t1 = ammqr_hal::read_timestamp();
        *slot = mix64(*slot ^ t0 ^ t1.rotate_left(17));
    }

    for (dst, val) in STATE_KEY.iter().zip(seed.iter()) {
        dst.store(*val, Ordering::Release);
    }
    SEEDED.store(true, Ordering::Release);
}

pub fn next_u64() -> u64 {
    let ctr = COUNTER.fetch_add(1, Ordering::Relaxed);
    let key = [
        STATE_KEY[0].load(Ordering::Acquire),
        STATE_KEY[1].load(Ordering::Acquire),
        STATE_KEY[2].load(Ordering::Acquire),
        STATE_KEY[3].load(Ordering::Acquire),
    ];
    let block = chacha20_block(key, ctr);
    let mut out = (block[0] as u64) | ((block[1] as u64) << 32);
    if !SEEDED.load(Ordering::Relaxed) {
        out ^= mix64(ammqr_hal::read_timestamp());
    }
    out
}
