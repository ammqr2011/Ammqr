// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! M4 (Phase 18) Safe Kernel Resilience, Security & Acceleration Subsystem:
//! Phoenix `<10 ms` Watchdog, Aegis 5-Layer Defense, TensorHAL `/dev/accel`
//! Hardware SIMD Compute, and X-Ray Lock-Free Telemetry.

use ammqr_abi::LogLevel;
use ammqr_core::resilience::{
    AegisEngine, FaultDomain, PhoenixSupervisor, TccDecision, TccResource, XRaySample,
    XRayTelemetry,
};
use ammqr_hal::simd;

use crate::{diag, time};

pub fn init_and_verify_m4() {
    // 1. Phoenix Fault-Domain Watchdog (<10 ms crash recovery preserving IPC queues)
    let mut phoenix = PhoenixSupervisor::new();
    phoenix.enqueue_op(FaultDomain::Audio, 1);
    phoenix.enqueue_op(FaultDomain::Audio, 2);
    phoenix.enqueue_op(FaultDomain::Network, 3);

    let t0 = time::monotonic_ns();
    let rec_audio = phoenix
        .fault_inject_and_recover(FaultDomain::Audio, 1)
        .expect("phoenix audio recovery");
    let rec_net = phoenix
        .fault_inject_and_recover(FaultDomain::Network, 1)
        .expect("phoenix net recovery");
    let elapsed_us = time::monotonic_ns().saturating_sub(t0) / 1_000;
    diag::assert::kassert(
        rec_audio == 2 && rec_net == 1 && phoenix.all_healthy() && elapsed_us < 10_000,
        "M4: Phoenix sub-10ms recovery or IPC queue replay failed",
    );

    // 2. Aegis 5-Layer Defense (Gatekeeper + Immutable/Ransomware + TCC + NetGuard + HW 100%)
    let mut aegis = AegisEngine::new();
    diag::assert::kassert(
        aegis.gatekeeper_check(false).is_err() && aegis.gatekeeper_check(true).is_ok(),
        "M4: Aegis Layer-1 Gatekeeper failed",
    );
    diag::assert::kassert(
        aegis.monitor_fs_write(7, "/system/ammqr-kernel", false).is_err(),
        "M4: Aegis Layer-2 immutable root check failed",
    );
    let mut caught_ransomware = false;
    for _ in 0..24 {
        if aegis.monitor_fs_write(666, "/home/user/vault.locked", true).is_err() {
            caught_ransomware = true;
            break;
        }
    }
    diag::assert::kassert(
        caught_ransomware && aegis.auto_snapshots_triggered >= 1,
        "M4: Aegis Layer-2 ransomware guard failed to trigger snapshot",
    );
    aegis.set_tcc("capture", TccResource::ScreenCapture, TccDecision::AllowOnce);
    diag::assert::kassert(
        aegis.check_tcc("capture", TccResource::ScreenCapture).is_ok()
            && aegis.check_tcc("capture", TccResource::ScreenCapture).is_err(),
        "M4: Aegis Layer-3 TCC AllowOnce enforcement failed",
    );
    aegis.allow_net_port("orb", 443);
    diag::assert::kassert(
        aegis.check_outbound("orb", 443).is_ok() && aegis.check_outbound("nexd", 443).is_err(),
        "M4: Aegis Layer-4 NetGuard failed",
    );
    diag::assert::kassert(
        aegis.hw.score_pct() == 100,
        "M4: Aegis Layer-5 HW hardening score < 100%",
    );

    // 3. TensorHAL `/dev/accel` SIMD/NEON zero-copy vector & matrix compute
    let accel = simd::capabilities();
    let va = [2i8, -3, 4, 5, 1, 2, 3, 4];
    let vb = [3i8, 2, -1, 4, 5, 6, 7, 8];
    let dot = simd::dot_i8(&va, &vb);
    // 6 - 6 - 4 + 20 + 5 + 12 + 21 + 32 = 86
    let mat = [
        [1, 0, 0, 2],
        [0, 2, 0, 3],
        [0, 0, 3, 4],
        [0, 0, 0, 1],
    ];
    let mv = simd::matvec4_i32(&mat, &[10, 20, 30, 1]);
    diag::assert::kassert(
        dot == 86 && mv == [12, 43, 94, 1],
        "M4: TensorHAL /dev/accel SIMD/NEON compute verification failed",
    );

    // 4. X-Ray Lock-Free Telemetry Ring (0 bytes external telemetry)
    let mut xray = XRayTelemetry::new(32);
    xray.push(XRaySample {
        ts_ms: time::monotonic_ns() / 1_000_000,
        frame_us: 8_100,
        irq_delta: ammqr_hal::irq_timer_ticks() as u32,
        ram_used_mib: 12,
    });
    let bundle = xray.export_local_bundle(phoenix.total_recoveries, aegis.blocked_events);
    diag::assert::kassert(
        bundle.contains("external_telemetry_bytes=0"),
        "M4: X-Ray telemetry bundle invalid",
    );

    diag::logger::log(
        LogLevel::Info,
        "RES-M4",
        format_args!(
            "Phoenix(rec={} dt={}us replayed=3) Aegis(5-layer=100% blocked={} ransom_snap={}) TensorHAL({} {}b dot={}) XRay(0B_ext=OK)",
            phoenix.total_recoveries,
            elapsed_us,
            aegis.blocked_events,
            aegis.auto_snapshots_triggered,
            accel.backend,
            accel.vector_width_bits,
            dot
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE18",
        format_args!("AMMQR_V2_PHASE18_PHOENIX_AEGIS_TENSOR_XRAY_OK"),
    );
}
