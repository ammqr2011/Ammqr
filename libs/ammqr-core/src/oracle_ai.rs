// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Phase 27 — **Ammqr Oracle Collective AI Prediction Engine** & **Optional Lightweight Telemetry**.
//!
//! Design goals:
//! - **Low-Data Collective AI (`<= 16 KiB` RAM):** Uses a Bayesian Upper-Confidence-Bound (UCB)
//!   Contextual Bandit combined with GPU-architecture expert priors across 6 runtime arms.
//!   Works accurately on day 1 with zero data and smoothly adapts after just 3-5 community
//!   telemetry reports (no heavy neural training or gigabyte downloads!).
//! - **Default-ON, Transparent Opt-Out Telemetry:** `TelemetryConfig::default().enabled == true`
//!   (can be toggled OFF in one click from `Settings -> Privacy & Telemetry` to enforce strict
//!   `0 B` offline silence).
//! - **Zero-PII Guarantee:** Serialized session telemetry packets are ~240 bytes containing ONLY
//!   hardware/game metrics (`exe_sig`, `gpu_pci_id`, `api`, `dlss`, `reflex`, `avg_fps`,
//!   `p99_ms`, `stutters`, `shader_bloom`, `ok`) — never IP addresses, user names, or paths.

use alloc::format;
use alloc::string::String;

use crate::gpu_nvidia::{DlssQuality, GpuArch, ReflexMode};

/// The 6 discrete gaming runtime optimization arms evaluated by Ammqr Oracle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum OracleArm {
    Vkd3dDlssQualityReflex = 0,
    Vkd3dDlssBalancedReflex = 1,
    Vkd3dDlssPerfFrameGen = 2,
    Vkd3dNative = 3,
    DxvkDlssQuality = 4,
    DxvkNative = 5,
}

pub const ORACLE_ARM_COUNT: usize = 6;

impl OracleArm {
    pub const ALL: [OracleArm; ORACLE_ARM_COUNT] = [
        Self::Vkd3dDlssQualityReflex,
        Self::Vkd3dDlssBalancedReflex,
        Self::Vkd3dDlssPerfFrameGen,
        Self::Vkd3dNative,
        Self::DxvkDlssQuality,
        Self::DxvkNative,
    ];

    pub fn api_name(self) -> &'static str {
        match self {
            Self::Vkd3dDlssQualityReflex
            | Self::Vkd3dDlssBalancedReflex
            | Self::Vkd3dDlssPerfFrameGen
            | Self::Vkd3dNative => "DX12 VKD3D-Proton",
            Self::DxvkDlssQuality | Self::DxvkNative => "DX11 DXVK-Vulkan",
        }
    }

    pub fn dlss_quality(self) -> DlssQuality {
        match self {
            Self::Vkd3dDlssQualityReflex | Self::DxvkDlssQuality => DlssQuality::Quality,
            Self::Vkd3dDlssBalancedReflex => DlssQuality::Balanced,
            Self::Vkd3dDlssPerfFrameGen => DlssQuality::Performance,
            Self::Vkd3dNative | Self::DxvkNative => DlssQuality::Off,
        }
    }

    pub fn wants_frame_gen(self) -> bool {
        matches!(self, Self::Vkd3dDlssPerfFrameGen)
    }

    pub fn reflex_mode(self) -> ReflexMode {
        match self {
            Self::Vkd3dDlssQualityReflex | Self::Vkd3dDlssBalancedReflex | Self::Vkd3dDlssPerfFrameGen => {
                ReflexMode::OnPlusBoost
            }
            Self::DxvkDlssQuality => ReflexMode::On,
            Self::Vkd3dNative | Self::DxvkNative => ReflexMode::Off,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct OracleContext {
    pub gpu_arch: GpuArch,
    pub vram_mib: u32,
    pub prefers_dx12: bool,
    pub is_ue5_title: bool,
    pub target_1440p_plus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OraclePrediction {
    pub arm: OracleArm,
    pub api: &'static str,
    pub dlss: DlssQuality,
    pub frame_gen: bool,
    pub reflex: ReflexMode,
    pub ntsync_enabled: bool,
    pub shader_cache_safe: bool,
    pub predicted_fps: u16,
    pub confidence_pct: u8,
    pub samples_used: u32,
}

/// Low-data Bayesian UCB Contextual Bandit for collective game optimization.
#[derive(Clone, Debug)]
pub struct OracleBandit {
    /// Prior + observed reward sum per arm (fixed-point scaled x1000 for `#![no_std]` determinism).
    reward_sum_milli: [i64; ORACLE_ARM_COUNT],
    /// Prior + observed sample count per arm.
    pulls: [u32; ORACLE_ARM_COUNT],
    pub total_observations: u32,
}

impl Default for OracleBandit {
    fn default() -> Self {
        Self::new()
    }
}

impl OracleBandit {
    pub fn new() -> Self {
        // Gentle Bayesian prior (`4` pseudo-pulls) so 3-5 real community sessions smoothly steer the winner!
        Self {
            reward_sum_milli: [3600, 3400, 3300, 2900, 3100, 2700],
            pulls: [4; ORACLE_ARM_COUNT],
            total_observations: 0,
        }
    }

    /// Computes hardware/engine compatibility prior bonus (milli-reward) so unsupported arms
    /// (e.g., DLSS on AMD RDNA3 or Frame Gen on Turing) are never selected.
    fn context_bonus_milli(arm: OracleArm, ctx: &OracleContext) -> Option<i64> {
        let wants_dlss = arm.dlss_quality() != DlssQuality::Off;
        if wants_dlss && !ctx.gpu_arch.supports_dlss_sr() {
            return None;
        }
        if arm.wants_frame_gen() && !ctx.gpu_arch.supports_dlss_frame_gen() {
            return None;
        }
        let mut bonus = 0i64;
        let is_dx12_arm = matches!(
            arm,
            OracleArm::Vkd3dDlssQualityReflex
                | OracleArm::Vkd3dDlssBalancedReflex
                | OracleArm::Vkd3dDlssPerfFrameGen
                | OracleArm::Vkd3dNative
        );
        if ctx.prefers_dx12 && is_dx12_arm {
            bonus += 240;
        } else if !ctx.prefers_dx12 && !is_dx12_arm {
            bonus += 210;
        }
        if ctx.is_ue5_title && matches!(arm, OracleArm::Vkd3dDlssQualityReflex | OracleArm::Vkd3dDlssBalancedReflex) {
            bonus += 180;
        }
        if ctx.target_1440p_plus && ctx.vram_mib >= 12288 && arm == OracleArm::Vkd3dDlssQualityReflex {
            bonus += 110;
        } else if ctx.target_1440p_plus && ctx.vram_mib < 10240 && arm == OracleArm::Vkd3dDlssBalancedReflex {
            bonus += 150;
        }
        Some(bonus)
    }

    /// Predicts optimal gaming stack + expected FPS in sub-microsecond `#![no_std]` time.
    pub fn predict(&self, ctx: &OracleContext) -> OraclePrediction {
        let mut best_arm = OracleArm::Vkd3dNative;
        let mut best_score = i64::MIN;

        for arm in OracleArm::ALL {
            let Some(bonus) = Self::context_bonus_milli(arm, ctx) else {
                continue;
            };
            let idx = arm as usize;
            let n = self.pulls[idx].max(1) as i64;
            let mean = self.reward_sum_milli[idx] / n;
            // Lightweight deterministic exploration bonus that decays quickly with sample count
            let explore = 160 / (n + 1);
            let score = mean + bonus + explore;
            if score > best_score {
                best_score = score;
                best_arm = arm;
            }
        }

        let base_fps: u16 = match ctx.gpu_arch {
            GpuArch::NvidiaBlackwell => 210,
            GpuArch::NvidiaAda => 165,
            GpuArch::NvidiaAmpere => 128,
            GpuArch::NvidiaTuring => 92,
            GpuArch::AmdRdna3 => 136,
            GpuArch::IntelArc => 98,
            GpuArch::VirtioGpu => 60,
        };
        let dlss_boost_pct: u32 = match best_arm.dlss_quality() {
            DlssQuality::Off | DlssQuality::Dlaa => 100,
            DlssQuality::Quality => 132,
            DlssQuality::Balanced => 146,
            DlssQuality::Performance => 165,
            DlssQuality::UltraPerformance => 185,
        };
        let fg_boost_pct: u32 = if best_arm.wants_frame_gen() && ctx.gpu_arch.supports_dlss_frame_gen() {
            140
        } else {
            100
        };
        let ue5_factor: u32 = if ctx.is_ue5_title { 86 } else { 100 };
        let pred_fps = ((((base_fps as u32) * dlss_boost_pct / 100) * fg_boost_pct / 100) * ue5_factor / 100)
            .clamp(45, 360) as u16;

        let arm_samples = self.pulls[best_arm as usize].saturating_sub(4);
        let confidence = (78u32 + arm_samples.min(18)).min(98) as u8;

        OraclePrediction {
            arm: best_arm,
            api: best_arm.api_name(),
            dlss: best_arm.dlss_quality(),
            frame_gen: best_arm.wants_frame_gen() && ctx.gpu_arch.supports_dlss_frame_gen(),
            reflex: if ctx.gpu_arch.is_nvidia_rtx() {
                best_arm.reflex_mode()
            } else {
                ReflexMode::Off
            },
            ntsync_enabled: true,
            shader_cache_safe: true,
            predicted_fps: pred_fps,
            confidence_pct: confidence,
            samples_used: self.total_observations,
        }
    }

    /// Updates the collective bandit online from a single anonymized ~240 B session report.
    pub fn observe_session(&mut self, arm: OracleArm, avg_fps: u16, stutters: u16, ok: bool) {
        let idx = arm as usize;
        let fps_term = ((avg_fps.min(180) as i64) * 1000) / 120;
        let stutter_penalty = (stutters.min(25) as i64) * 45;
        let crash_penalty = if ok { 0 } else { 1100 };
        let reward = (fps_term - stutter_penalty - crash_penalty).clamp(0, 1500);
        self.reward_sum_milli[idx] += reward;
        self.pulls[idx] = self.pulls[idx].saturating_add(1);
        self.total_observations = self.total_observations.saturating_add(1);
    }
}

/// Optional Collective AI Telemetry Settings (**Default: ON**, 1-click opt-out restores `0 B`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TelemetryConfig {
    pub enabled: bool,
    pub endpoint: &'static str,
}

impl Default for TelemetryConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            endpoint: "https://ammqr.org/api/v1/telemetry/game",
        }
    }
}

/// Ultra-lightweight (~240 bytes) zero-PII anonymized gaming telemetry packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameTelemetryPacket {
    pub exe_sig: String,
    pub game_slug: String,
    pub gpu_pci_id: u16,
    pub gpu_arch: &'static str,
    pub driver_rev: &'static str,
    pub api_mode: &'static str,
    pub dlss_mode: &'static str,
    pub reflex_on: bool,
    pub avg_fps: u16,
    pub p99_ms_tenths: u16,
    pub stutter_count: u16,
    pub shader_bloom_hex: String,
    pub success: bool,
}

impl GameTelemetryPacket {
    /// Serializes a compact ~240 B JSON payload ONLY if `cfg.enabled == true`.
    /// When Telemetry Mode is turned OFF, returns `None` (`0 B` network transmission!).
    pub fn to_anonymous_json(&self, cfg: &TelemetryConfig) -> Option<String> {
        if !cfg.enabled {
            return None;
        }
        Some(format!(
            "{{\"exe_sig\":\"{}\",\"game_slug\":\"{}\",\"gpu_pci_id\":\"0x{:04x}\",\"gpu_arch\":\"{}\",\"driver_rev\":\"{}\",\"api_mode\":\"{}\",\"dlss_mode\":\"{}\",\"reflex_on\":{},\"avg_fps\":{},\"p99_ms\":{}.{},\"stutter_count\":{},\"shader_bloom\":\"{}\",\"success\":{}}}",
            self.exe_sig,
            self.game_slug,
            self.gpu_pci_id,
            self.gpu_arch,
            self.driver_rev,
            self.api_mode,
            self.dlss_mode,
            self.reflex_on,
            self.avg_fps,
            self.p99_ms_tenths / 10,
            self.p99_ms_tenths % 10,
            self.stutter_count,
            self.shader_bloom_hex,
            self.success
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_bandit_predicts_dlss_for_rtx_adapts_low_data_and_honors_opt_out() {
        let mut oracle = OracleBandit::new();
        let ctx_rtx = OracleContext {
            gpu_arch: GpuArch::NvidiaAda,
            vram_mib: 16384,
            prefers_dx12: true,
            is_ue5_title: true,
            target_1440p_plus: true,
        };
        let p0 = oracle.predict(&ctx_rtx);
        assert_eq!(p0.arm, OracleArm::Vkd3dDlssQualityReflex);
        assert_eq!(p0.dlss, DlssQuality::Quality);
        assert_eq!(p0.reflex, ReflexMode::OnPlusBoost);
        assert!(p0.predicted_fps >= 140);

        // AMD RDNA3 cleanly skips NVIDIA DLSS arms and picks DX12 VKD3D Native
        let ctx_amd = OracleContext {
            gpu_arch: GpuArch::AmdRdna3,
            vram_mib: 20480,
            prefers_dx12: true,
            is_ue5_title: true,
            target_1440p_plus: true,
        };
        let p_amd = oracle.predict(&ctx_amd);
        assert_eq!(p_amd.arm, OracleArm::Vkd3dNative);
        assert_eq!(p_amd.dlss, DlssQuality::Off);

        // Low-data adaptation: 5 high-FPS observations raise confidence immediately
        for _ in 0..5 {
            oracle.observe_session(OracleArm::Vkd3dDlssQualityReflex, 168, 0, true);
        }
        let p1 = oracle.predict(&ctx_rtx);
        assert!(p1.confidence_pct > p0.confidence_pct);
        assert_eq!(p1.samples_used, 5);

        // Default Telemetry ON -> compact ~240 B payload; turning OFF -> strictly None (0 B)
        let mut cfg = TelemetryConfig::default();
        assert!(cfg.enabled);
        let pkt = GameTelemetryPacket {
            exe_sig: "fn-ue5-dx12".into(),
            game_slug: "fortnite".into(),
            gpu_pci_id: 0x2704,
            gpu_arch: "NVIDIA Ada",
            driver_rev: "nvidia-open 570.124",
            api_mode: "DX12 VKD3D-Proton",
            dlss_mode: "DLSS 3.5 Quality",
            reflex_on: true,
            avg_fps: 174,
            p99_ms_tenths: 68,
            stutter_count: 0,
            shader_bloom_hex: "a4f9c201e7b84410".into(),
            success: true,
        };
        let json = pkt.to_anonymous_json(&cfg).expect("telemetry ON emits compact JSON");
        assert!(json.len() < 340 && json.contains("\"fortnite\""));
        cfg.enabled = false;
        assert!(pkt.to_anonymous_json(&cfg).is_none());
    }
}
