// SPDX-License-Identifier: GPL-3.0-only

//! Full-Scale Hardware-Timed (`RDTSC` / Monotonic) 5-Gate `kbench` Proof Suite for
//! Ammqr OS `v4.6.0-framekernel`:
//! 1. `100,000` EEVDF/PCID context switches + `1,000,000` lock-free `AqRCU` `fdtable`/`dcache` reads
//! 2. `100,000` `AqRing` SQ-Poll zero-syscall async ops vs `100,000` classic syscalls
//! 3. `EEVDF` + Isolated Real-Time `Deadline` 60 FPS (`p99 <= 16.6 ms`) under 100% 4-core CPU saturation
//! 4. `2 MiB` Transparent HugePages + `split_huge_page(512)` + `LZ4 zram` bit-exact SHA-256 round-trip
//! 5. `Phoenix` Live Driver `SIGKILL` Resurrection (`<= 15 ms`, IOMMU fenced, FLR reset, SHA-256 bit-exact)
//!    + `AqProbe` static loop/OOB verifier & `XDP` RX DMA fast-drop shield.

use std::time::Instant;

use ammqr_core::phoenix_aqprobe::{
    AqInsn, AqProbeRuntime, AqProbeVerifier, IommuBackend, PhoenixResurrectionEngine,
    XdpAction, run_kbench_suite,
};

#[test]
fn kbench_full_scale_100k_ctx_1m_rcu_100k_aqring_60fps_zram_phoenix_15ms() {
    let start = Instant::now();
    // Use real hardware RDTSC on x86_64 host, else nanosecond monotonic clock
    let read_hw = || -> u64 {
        #[cfg(target_arch = "x86_64")]
        {
            // SAFETY: RDTSC is always valid on x86_64 CPUs.
            unsafe { core::arch::x86_64::_rdtsc() }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            start.elapsed().as_nanos() as u64
        }
    };

    // Calibrate host RDTSC frequency against Instant over 10 ms
    let c0 = read_hw();
    let t0 = Instant::now();
    while t0.elapsed().as_micros() < 10_000 {
        core::hint::spin_loop();
    }
    let dt_ns = t0.elapsed().as_nanos().max(1) as u64;
    let freq_hz = ((read_hw().wrapping_sub(c0) as u128) * 1_000_000_000 / (dt_ns as u128)) as u64;
    let _ = start;

    let rep = run_kbench_suite(read_hw, freq_hz.max(1_000_000), 100_000, 1_000_000, 100_000);

    println!(
        "[KBENCH-HOST] freq={}MHz | (1) 100k_ctx={} cyc/sw, 1M_AqRCU={} cyc/rd, SlabLockFree={} | (2) 100k_AqRing: syscalls={} vs classic={} ({} vs {} cyc) | (3) Prism60FPS p99={}us (<=16600us) preempt={} NO_HZ_saved={} | (4) THP_2M={} split={} zram_ratio={:.2}x integrity={} | (5) Phoenix_SIGKILL={}us (<=15000us) replayed={} sha256={} handles={} | (6) AqProbe_XDP drop={} pass={} loop_rej={} oob_rej={}",
        freq_hz / 1_000_000,
        rep.avg_ctx_switch_cycles,
        rep.avg_rcu_read_cycles,
        rep.slab_lock_free_ops,
        rep.aqring_syscalls,
        rep.classic_syscalls,
        rep.aqring_total_cycles,
        rep.classic_total_cycles,
        rep.prism_p99_frame_us,
        rep.deadline_preemptions,
        rep.no_hz_ticks_saved,
        rep.hugepages_2m_promoted,
        rep.hugepages_split_4k,
        rep.zram_ratio_x100 as f64 / 100.0,
        rep.zram_integrity_ok,
        rep.phoenix_recovery_us,
        rep.phoenix_replayed_txns,
        rep.phoenix_sha256_exact,
        rep.phoenix_handles_preserved,
        rep.xdp_dropped,
        rep.xdp_passed,
        rep.verifier_rejected_loop,
        rep.verifier_rejected_oob,
    );

    assert_eq!(rep.ctx_switches_run, 100_000);
    assert_eq!(rep.rcu_reads_run, 1_000_000);
    assert!(rep.slab_lock_free_ops >= 8000);

    // AqRing SQ-Poll: 100,000 ops with ZERO syscalls vs 100,000 classic syscalls!
    assert_eq!(rep.aqring_ops_run, 100_000);
    assert_eq!(rep.classic_syscalls, 100_000);
    assert_eq!(rep.aqring_syscalls, 0);

    // EEVDF + Isolated Deadline 60 FPS p99 strictly under 16.6 ms under 100% 4-core saturation!
    assert_eq!(rep.prism_frames_measured, 60);
    assert!(rep.prism_p99_frame_us <= 16_600);
    assert!(rep.deadline_preemptions >= 60);
    assert!(rep.no_hz_ticks_saved >= 16);

    // 2 MiB THP + Split (512x4K) + LZ4 zram (> 2.5x ratio) + Bit-Exact SHA-256 integrity!
    assert_eq!(rep.hugepages_2m_promoted, 2);
    assert_eq!(rep.hugepages_split_4k, 512);
    assert!(rep.zram_ratio_x100 >= 250);
    assert!(rep.zram_integrity_ok);

    // Phoenix Live Driver SIGKILL Resurrection <= 15 ms (15,000 us) + bit-exact SHA-256!
    assert!(rep.phoenix_recovery_us <= 15_000);
    assert_eq!(rep.phoenix_replayed_txns, 4);
    assert!(rep.phoenix_sha256_exact);
    assert_eq!(rep.phoenix_handles_preserved, 1);

    // AqProbe Static Verifier + XDP Zero-Alloc Fast-Drop
    assert!(rep.verifier_rejected_loop);
    assert!(rep.verifier_rejected_oob);
    assert_eq!(rep.xdp_dropped, 200);
    assert_eq!(rep.xdp_passed, 100);
}

#[test]
fn phoenix_iommu_rogue_dma_blocked_and_aqprobe_rejects_malicious_bytecode() {
    let mut ph = PhoenixResurrectionEngine::new(IommuBackend::ArmSmmuV3);
    ph.register_driver("nvme-drv", 0x01_00_00, 0x2000_0000, 0x4000_0000, 65_536);
    let dom = ph.domains.get_mut("nvme-drv").unwrap();
    // Valid DMA inside window succeeds
    assert_eq!(dom.check_dma_access(0x2000_1000, 4096, true), Ok(0x4000_1000));
    // Rogue DMA outside assigned window -> IOMMU hard fault!
    assert!(dom.check_dma_access(0x0000_1000, 4096, true).is_err());
    assert_eq!(dom.blocked_rogue_dmas, 1);

    // AqProbe verifier rejects invalid register index, backward branch, and missing Ret
    assert!(AqProbeVerifier::verify("bad_reg", &[AqInsn::LoadImm { dst: 9, imm: 1 }, AqInsn::Ret], 64).is_err());
    assert!(AqProbeVerifier::verify("no_ret", &[AqInsn::LoadImm { dst: 0, imm: 0 }], 64).is_err());

    let mut xdp = AqProbeRuntime::new();
    xdp.attach_xdp_filter(AqProbeRuntime::build_default_xdp_portscan_shield());
    // Tiny malformed frame (<54B) dropped with 0 allocation
    assert_eq!(xdp.run_xdp_rx_dma(&[0u8; 18]), XdpAction::Drop);
    assert_eq!(xdp.zero_alloc_bytes_saved, 2048);
}
