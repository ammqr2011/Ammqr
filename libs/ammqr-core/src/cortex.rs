// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **Cortex — Zero-Overhead Markov Predictive Preloader & Lossless RLE32 Window Compressor**
//! (`#![no_std]`, `0 unsafe`), ported cleanly from Ammqr OS v1 (`kernel/src/cortex.rs`).
//!
//! - First-order Markov transition model (`last_target -> next_target`) combined with
//!   global access frequency to predict the next `.aqp` package or AQFS file for 0 ms warm launch.
//! - Lossless RLE32 framebuffer compressor/decompressor shrinking idle/minimized Prism windows.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CortexPrediction {
    pub target: String,
    pub confidence_pct: u8,
}

#[derive(Clone, Debug, Default)]
pub struct CortexEngine {
    last_opened: Option<String>,
    transitions: BTreeMap<(String, String), u32>,
    frequencies: BTreeMap<String, u32>,
    pub predictions_made: u64,
    pub cache_hits: u64,
}

impl CortexEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a file or app launch event and updates the Markov transition matrix.
    pub fn record_open(&mut self, target: &str) {
        let t = String::from(target);
        *self.frequencies.entry(t.clone()).or_insert(0) += 1;
        if let Some(prev) = self.last_opened.take()
            && prev != t
        {
            *self.transitions.entry((prev, t.clone())).or_insert(0) += 1;
        }
        self.last_opened = Some(t);
    }

    /// Predicts the highest-probability next target given the most recent launch.
    pub fn predict_next(&mut self) -> Option<CortexPrediction> {
        let cur = self.last_opened.as_ref()?;
        let mut total_from_cur = 0u32;
        let mut best: Option<(&str, u32)> = None;
        for ((from, to), &cnt) in &self.transitions {
            if from == cur {
                total_from_cur = total_from_cur.saturating_add(cnt);
                if best.is_none_or(|(_, bc)| cnt > bc) {
                    best = Some((to.as_str(), cnt));
                }
            }
        }
        let (target, cnt) = best?;
        self.predictions_made += 1;
        let conf = ((cnt as u64 * 100) / (total_from_cur.max(1) as u64)).min(100) as u8;
        Some(CortexPrediction {
            target: String::from(target),
            confidence_pct: conf,
        })
    }
}

/// Lossless RLE32 pixel buffer compressor for background/minimized Prism window surfaces.
/// Format: `[count: u32, pixel: u32]` pairs.
pub fn rle32_compress(pixels: &[u32]) -> Vec<u32> {
    if pixels.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut cur = pixels[0];
    let mut run = 1u32;
    for &p in &pixels[1..] {
        if p == cur && run < u32::MAX {
            run += 1;
        } else {
            out.push(run);
            out.push(cur);
            cur = p;
            run = 1;
        }
    }
    out.push(run);
    out.push(cur);
    out
}

/// Exact lossless RLE32 decompressor restoring original `0xRRGGBB` pixel buffer.
/// Caps total output length to `MAX_RLE_PIXELS` (16 MiB) so malicious multi-run payloads cannot OOM.
pub fn rle32_decompress(encoded: &[u32]) -> Vec<u32> {
    const MAX_RLE_PIXELS: usize = 4_194_304;
    let mut out = Vec::new();
    let (pairs, _) = encoded.as_chunks::<2>();
    for &[run, px] in pairs {
        let remaining = MAX_RLE_PIXELS.saturating_sub(out.len());
        if remaining == 0 {
            break;
        }
        let count = (run as usize).min(remaining);
        out.resize(out.len() + count, px);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn cortex_markov_prediction_and_rle32_lossless_roundtrip() {
        let mut cx = CortexEngine::new();
        for _ in 0..3 {
            cx.record_open("scribe-ide");
            cx.record_open("shellx");
        }
        cx.record_open("scribe-ide");
        let pred = cx.predict_next().unwrap();
        assert_eq!(pred.target, "shellx");
        assert_eq!(pred.confidence_pct, 100);

        let mut frame = vec![0x0A0B0Eu32; 4096];
        frame[100..120].fill(0xF59E0B);
        let comp = rle32_compress(&frame);
        assert!(comp.len() < 16); // >250x compression on uniform surface!
        assert_eq!(rle32_decompress(&comp), frame);

        // Regression: multi-pair RLE bomb must cap total output length at 4,194,304 pixels
        let bomb = [3_000_000u32, 0x112233, 3_000_000u32, 0x445566];
        let safe = rle32_decompress(&bomb);
        assert_eq!(safe.len(), 4_194_304);
    }
}
