// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS v2 — Safe Kernel Core (`#![deny(unsafe_code)]` at entry shim,
//! `#![forbid(unsafe_code)]` across every subsystem module).
//!
//! Per ADR-0001, zero `unsafe` code is permitted anywhere in `kernel/src/`. All
//! hardware operations cross the audited `ammqr-hal` boundary.

#![no_std]
#![no_main]
#![deny(unsafe_code)]

extern crate alloc;

mod compat_runtime;
mod concurrency;
mod desktop;
mod diag;
mod drivers;
mod ecosystem;
mod hw;
mod linux_exec;
mod mm;
mod net;
mod objects;
mod pkg_bridge;
mod resilience;
mod sched;
mod services;
mod storage;
mod time;
mod userland;
mod xnu_phases;

use ammqr_abi::{ABI_VERSION, ArchId, LogLevel};
use ammqr_core::lockdep::{LockClass, LockViolation};
use ammqr_hal::boot::{BootInfo, MemoryKind};

use concurrency::{GLOBAL_RCU, IrqContextGuard, OrderedLock, PreemptGuard, SpscRingU64};
use time::ClockDomain;

const PHASE1_PASS_MARKER: &str = "AMMQR_V2_PHASE1_BOOT_OK";
const PHASE2_PASS_MARKER: &str = "AMMQR_V2_PHASE2_GATE_OK";

ammqr_hal::entry!(kernel_main);

fn run_phase2_self_tests() {
    // 1. Validate 8-level Lock Hierarchy & Lockdep Inversion Detection
    let lock_vfs = OrderedLock::new(LockClass::Vfs, 10u32);
    let lock_vmm = OrderedLock::new(LockClass::Vmm, 20u32);
    let lock_pmm = OrderedLock::new(LockClass::Pmm, 30u32);

    {
        let g1 = lock_vfs.lock_checked();
        let g2 = lock_vmm.lock_checked();
        let g3 = lock_pmm.lock_checked();
        diag::assert::kassert(*g1 + *g2 + *g3 == 60, "OrderedLock values mismatch");
        // Intentionally test hierarchy inversion (Pmm -> Vmm) — MUST be rejected!
        let inv = lock_vmm.lock();
        diag::assert::kassert(
            matches!(
                inv,
                Err(LockViolation::HierarchyInversion {
                    held: LockClass::Pmm,
                    requested: LockClass::Vmm
                })
            ),
            "Lockdep failed to catch Pmm->Vmm hierarchy inversion",
        );
    }

    // 2. Validate interrupt-context guard rejects sleeping locks
    {
        let _irq = IrqContextGuard::enter();
        diag::assert::kassert(concurrency::in_interrupt(), "in_interrupt() false inside IRQ guard");
        let sleep_err = concurrency::check_sleeping_acquire(LockClass::Vfs);
        diag::assert::kassert(
            matches!(sleep_err, Err(LockViolation::SleepInInterrupt { .. })),
            "Lockdep failed to catch sleeping lock in interrupt context",
        );
    }
    diag::assert::kassert(!concurrency::in_interrupt(), "IRQ nesting did not unwind");

    // 3. Validate preemption guard & RCU read-mostly grace period
    {
        let _pg = PreemptGuard::disable();
        diag::assert::kassert(concurrency::in_atomic(), "in_atomic() false under PreemptGuard");
        let _rcu = GLOBAL_RCU.read_lock();
    }
    let prev_epoch = GLOBAL_RCU.epoch();
    let next_epoch = GLOBAL_RCU.synchronize();
    diag::assert::kassert(next_epoch == prev_epoch + 1, "RCU grace period failed to advance");

    // 4. Validate zero-alloc lock-free SPSC ring
    static IRQ_EVENTS: SpscRingU64<16> = SpscRingU64::new();
    for i in 1..=8u64 {
        diag::assert::kassert(IRQ_EVENTS.push(i * 100), "SpscRing push failed");
    }
    let mut sum = 0u64;
    while let Some(v) = IRQ_EVENTS.pop() {
        sum += v;
    }
    diag::assert::kassert(sum == 3600, "SpscRing FIFO sum mismatch");

    // 5. Validate Advanced Timekeeping (5 Clock Domains + Timer Coalescing + Suspend drift + Trace)
    diag::trace::set_enabled(true);
    let t0 = time::monotonic_ns();
    for _ in 0..8 {
        let s0 = time::monotonic_ns();
        for _ in 0..256 {
            core::hint::spin_loop();
        }
        let s1 = time::monotonic_ns();
        diag::trace::record_span(s0, s1);
    }
    let t1 = time::monotonic_ns();
    diag::assert::kassert(t1 > t0, "Monotonic clock did not advance");

    let _m = time::now_ns(ClockDomain::Monotonic);
    let _c = time::now_ns(ClockDomain::CpuClock);
    let _h = time::now_ns(ClockDomain::HighRes);
    time::adjust_wall_clock_ns(1_000);
    time::adjust_wall_clock_ns(-1_000);
    let wall_secs = time::now_ns(ClockDomain::WallClock) / 1_000_000_000;
    let boot_before = time::now_ns(ClockDomain::BootTime);
    time::on_resume(5_000_000_000); // Simulate 5s suspend
    let boot_after = time::now_ns(ClockDomain::BootTime);
    diag::assert::kassert(
        boot_after >= boot_before + 5_000_000_000,
        "BootTime did not account for suspend duration",
    );

    // Timer Coalescing check: two timers within slack align to a single wakeup
    // (generous 40ms window avoids QEMU TCG host scheduling jitter between calls)
    let _id1 = time::schedule_timer(40_000_000, 0, 11).expect("timer 1");
    let _id2 = time::schedule_timer(10_000_000, 40_000_000, 22).expect("timer 2");
    let far_future = time::monotonic_ns().saturating_add(120_000_000);
    let mut tag_sum = 0u64;
    let (fired, coalesced) = time::poll_timers(far_future, |_, tag| tag_sum += tag);
    diag::assert::kassert(fired == 2 && tag_sum == 33, "TimerWheel did not expire both timers");
    diag::assert::kassert(coalesced >= 1, "Timer Coalescing did not merge wakeups");

    let (acquires, violations, edges) = concurrency::lockdep_stats();
    let (samples, p50, p95, max_ns) = diag::trace::summary();
    diag::trace::set_enabled(false);

    diag::logger::log(
        LogLevel::Info,
        "CONC",
        format_args!(
            "Lockdep OK (acquires={} caught_test_violations={} edges={}) RCU_epoch={} SPSC=OK",
            acquires, violations, edges, next_epoch
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "TIME",
        format_args!(
            "freq={}Hz mono_dt={}ns wall_epoch={}s coalesced={} trace(n={} p50={}ns p95={}ns max={}ns)",
            time::freq_hz(),
            t1.saturating_sub(t0),
            wall_secs,
            coalesced,
            samples,
            p50,
            p95,
            max_ns
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE2", format_args!("{}", PHASE2_PASS_MARKER));
}

fn kernel_main(boot: &'static BootInfo) -> ! {
    // Obsidian & Titanium animated UEFI Boot Loading Splash (0 B heap)
    desktop::paint_boot_splash(boot, 10, "BOOTING KERNEL & HAL...");

    time::init();

    diag::logger::log(
        LogLevel::Info,
        "BOOT",
        format_args!(
            "Ammqr OS v1.0.0 (ABI v{}) starting on {:?}",
            ABI_VERSION, boot.arch
        ),
    );

    let cpu = ammqr_hal::cpu_info();
    diag::logger::log(
        LogLevel::Info,
        "CPU",
        format_args!(
            "vendor={} simd={} nx={} inv_timer={} freq={}Hz hw_rng={}",
            cpu.vendor_str(),
            cpu.has_simd,
            cpu.has_nx,
            cpu.has_invariant_timer,
            time::freq_hz(),
            cpu.has_hw_rng
        ),
    );

    let kernel_bytes = boot.kernel_virt_end.saturating_sub(boot.kernel_virt_start);
    let usable_mib = boot.total_usable_bytes / (1024 * 1024);
    let total_mib = boot.total_ram_bytes / (1024 * 1024);
    let usable_regions = boot
        .memory_map()
        .iter()
        .filter(|r| r.kind == MemoryKind::Usable)
        .count();

    diag::logger::log(
        LogLevel::Info,
        "MEM",
        format_args!(
            "Limine rev_ok={} hhdm={:#x} kernel={} KiB regions={} (usable={}) RAM={}/{} MiB",
            boot.limine_rev_ok,
            boot.hhdm_offset,
            kernel_bytes / 1024,
            boot.mem_count,
            usable_regions,
            usable_mib,
            total_mib
        ),
    );

    if let Some(fb) = boot.framebuffer {
        diag::logger::log(
            LogLevel::Info,
            "GPU",
            format_args!(
                "UEFI GOP {}x{} {}bpp pitch={}",
                fb.width, fb.height, fb.bpp, fb.pitch
            ),
        );
    }

    diag::entropy::init(boot);
    let r0 = diag::entropy::next_u64();
    let r1 = diag::entropy::next_u64();
    diag::assert::kassert(r0 != r1, "CSPRNG produced duplicate 64-bit outputs");
    diag::assert::kassert(boot.hhdm_offset != 0, "Limine HHDM offset missing");
    diag::assert::kassert(boot.total_usable_bytes >= 16 * 1024 * 1024, "Insufficient usable RAM");

    let mut kasan_buf = [0u8; 64];
    diag::assert::kasan_poison_and_verify(&mut kasan_buf);

    let sentinel_ptr = match boot.arch {
        ArchId::X86_64 => 0xFFFF_8000_0000_1234usize,
        ArchId::AArch64 => 0xFFFF_8000_0000_5678usize,
    };
    ammqr_hal::set_cpu_local_ptr(sentinel_ptr);
    diag::assert::kassert(
        ammqr_hal::get_cpu_local_ptr() == sentinel_ptr,
        "CPU-local pointer round-trip failed",
    );
    ammqr_hal::set_cpu_local_ptr(0);

    let mut frames = [0u64; 8];
    let depth = ammqr_hal::walk_stack(&mut frames);

    diag::logger::log(
        LogLevel::Info,
        "DIAG",
        format_args!(
            "CSPRNG={:#018x} kasan_lite=OK cpulocal=OK stack_depth={} log_entries={}",
            r0,
            depth,
            diag::logger::count()
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE1",
        format_args!("{} (slot={:?})", PHASE1_PASS_MARKER, boot.slot),
    );

    // Fast <1.5s Production Bare-Metal Desktop Boot (`ammqr.mode=desktop`)
    // Skips Phases 2..54 CI self-test suite and mounts persistent AQFS v3 + interactive apps immediately!
    if boot.is_desktop_mode()
        && !boot.cmdline_str().contains("desktop-showcase")
        && !boot.cmdline_str().contains("run-self-tests")
    {
        desktop::paint_boot_splash(boot, 35, "INITIALIZING MEMORY, PCIE & SMP...");
        mm::init(boot);
        let _plat = hw::init_and_verify_m1(boot);
        desktop::paint_boot_splash(boot, 68, "MOUNTING PERSISTENT AQFS V3 & NETWORK...");
        let drv = drivers::init_and_verify_m2(boot);
        let _ = storage::mount_persistent_aqfs();
        storage::init_live_schemes();
        let _ = net::init_fast_for_desktop(drv.dhcp_ip);
        desktop::paint_boot_splash(boot, 100, "LAUNCHING AMMQR OS 1.0 DESKTOP...");
        desktop::enter_fast_baremetal_desktop(boot);
    }

    run_phase2_self_tests();
    desktop::paint_boot_splash(boot, 28, "INITIALIZING AMA MEMORY & PAGING...");

    mm::init(boot);
    mm::run_phase3_4_self_tests();
    desktop::paint_boot_splash(boot, 48, "STARTING AQFS V2, IOMMU & AEGIS...");

    objects::run_phase5_self_tests();
    sched::run_phase6_self_tests();
    storage::run_phase7_self_tests();
    services::run_phase8_9_self_tests();
    ecosystem::run_phase10_to_14_self_tests(boot);
    desktop::paint_boot_splash(boot, 72, "PROBING PCIE, SMP, VIRTIO & NETWORK...");
    let _plat = hw::init_and_verify_m1(boot);
    let drv = drivers::init_and_verify_m2(boot);
    desktop::paint_boot_splash(boot, 82, "CONNECTING LIVE TLS 1.3 & ED25519 OTA...");
    let _live_net = net::init_and_verify_phases_25_26(boot, drv.dhcp_ip);
    userland::init_and_verify_m3(boot);
    resilience::init_and_verify_m4();
    desktop::paint_boot_splash(boot, 96, "SEALING LOCAL CRYPTO VAULT...");
    desktop::verify_m5_to_m7_and_maybe_run_desktop(boot);

    ammqr_hal::shutdown(0)
}
