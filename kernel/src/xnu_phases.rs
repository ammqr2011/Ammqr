// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **Ammqr OS XNU-Parity Kernel Verification Gates (Phases 73–78, `#![forbid(unsafe_code)]`)**
//!
//! Exercises all 6 XNU-grade kernel phases live on BOTH `x86_64` and `AArch64` bare metal / QEMU:
//! - **Phase 73 (P1):** Per-CPU SMP, Reschedule IPIs, AP Clutch/Edge scheduler + Workloop, 3-hop Turnstiles, `KMutex`
//! - **Phase 74 (P2):** Dynamic `kalloc_type` segregated zones + zero-on-free, live `#PF` LZ4 VM Compressor,
//!   20-band `Jetsam` + `Ledger`, zero-syscall `Commpage`, `16 KiB` granule, `MAP_JIT`
//! - **Phase 75 (P3):** Unified `kqueue`/`kevent_qos`, Turnstile `ulock`, OOL Zero-Copy + `PortGuard`/`EXC_GUARD`
//!   + `Voucher` + `DeadName` + `Corpse` Mach-class IPC
//! - **Phase 76 (P4):** Live `IORegistry` + `/proc/ioreg`, PCIe MSI/MSI-X probe, `IOPMrootDomain` sleep/wake/assertions,
//!   hardware `IOMMU` domain fencing, Ring-3 `DriverKit` (`dext`)
//! - **Phase 77 (P5):** `UBC` zero-copy `read`/`mmap`, O(1) CoW `clonefile`, `xattr`, `FSEvents`, `SSV` + Firmlinks,
//!   `MACF`/Seatbelt + `AMFI` per-page tamper kill, hardware `KPTI` shadow CR3, `KASLR`, ARM64 `PAC`/`BTI`
//! - **Phase 78 (P6):** Dual-stack `IPv6` + `NDP`, `TCP CUBIC` + `SACK`, stateful `PF`, `utun0`, `Skywalk` zero-copy ring,
//!   live `kdebug`/`os_signpost` `/proc/ktrace`, `AqProbe` XDP filter, zero-fork `posix_spawn`

use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::{Errno, LogLevel, MemoryPressure, QosClass};
use ammqr_hal::boot::BootInfo;

use crate::concurrency::KMutex;
use crate::{diag, drivers, mm, objects, sched, time};

pub fn run_phases_73_to_78(boot: &BootInfo) {
    verify_phase73_smp_clutch_turnstiles();
    verify_phase74_kalloc_compressor_jetsam_commpage();
    verify_phase75_kqueue_ulock_mach_ipc();
    verify_phase76_ioregistry_power_msix_iommu_driverkit();
    verify_phase77_ubc_fsevents_ssv_macf_kpti_pac(boot);
    verify_phase78_ipv6_cubic_pf_skywalk_kdebug_spawn();
}

/// Phase 73 (XNU P1): Per-CPU SMP, Reschedule IPIs, Live AP Clutch/Edge + Workloops, 3-hop Turnstiles.
fn verify_phase73_smp_clutch_turnstiles() {
    use ammqr_core::lockdep::LockClass;
    use ammqr_core::sched_clutch::ClutchEdgeScheduler;
    use ammqr_core::turnstile::TurnstileKind;

    diag::kdebug::signpost_start(0x73, ammqr_hal::smp::online_cpus() as u64, 0);

    let online = ammqr_hal::smp::online_cpus().max(1);
    sched::init_clutch_edge_smp(online);
    for i in 0..4u64 {
        let qos = if i == 0 { QosClass::Realtime } else { QosClass::Interactive };
        let _ = sched::enqueue_workloop(1, qos, 0x100 + i);
    }

    // Fire real hardware Reschedule IPIs (`VEC_IPI_RESCHED` / GIC SGI 1) to wake AP cores!
    let resched_acks = ammqr_hal::smp::send_resched_ipi_all();
    if online > 1 {
        let deadline = time::monotonic_ns().saturating_add(300_000_000);
        while ammqr_hal::smp::ap_sched_ticks_total() == 0 && time::monotonic_ns() < deadline {
            core::hint::spin_loop();
        }
        diag::assert::kassert(
            resched_acks >= 1,
            "P73: Hardware Reschedule IPI received 0 ACKs from AP cores",
        );
        diag::assert::kassert(
            ammqr_hal::smp::ap_sched_ticks_total() >= 1,
            "P73: Secondary AP core failed to execute live Clutch/Workloop scheduler tick",
        );
    }

    // 3-hop Transitive Turnstile Priority Inheritance inside Clutch+Edge heterogeneous scheduler
    let mut ce = ClutchEdgeScheduler::new_heterogeneous(2, 2);
    let tg_bg = ce.create_thread_group("BackgroundIndexer", false);
    let tg_mid = ce.create_thread_group("VfsWorker", true);
    let tg_rt = ce.create_thread_group("AudioRealtime", true);
    let t_low = ce.spawn_thread(tg_bg, "bg-0", QosClass::Background, u64::MAX);
    let t_mid = ce.spawn_thread(tg_mid, "vfs-0", QosClass::Normal, u64::MAX);
    let t_high = ce.spawn_thread(tg_rt, "audio-0", QosClass::Realtime, u64::MAX);

    // t_mid waits on Lock B (t_low); t_high waits on Lock A (t_mid) -> t_low promoted to Realtime!
    ce.block_on_turnstile(9002, TurnstileKind::KernelMutex, Some(t_low), t_mid);
    ce.block_on_turnstile(9001, TurnstileKind::UserUlock, Some(t_mid), t_high);
    diag::assert::kassert(
        ce.thread(t_low).unwrap().effective_qos == QosClass::Realtime
            && ce.thread(t_mid).unwrap().effective_qos == QosClass::Realtime,
        "P73: 3-hop Turnstile transitive PI failed",
    );
    // Promoted t_low runs immediately on P-core CPU 0!
    diag::assert::kassert(ce.pick_next_for_cpu(0) == Some(t_low), "P73: Promoted thread not picked on P-core");
    ce.finish_quantum(0, 200_000);
    diag::assert::kassert(ce.wake_from_turnstile(9002, true) == Some(t_mid), "P73: Lock B wake failed");
    diag::assert::kassert(
        ce.thread(t_low).unwrap().effective_qos == QosClass::Background,
        "P73: Lock B release did not restore Background QoS",
    );
    diag::assert::kassert(ce.wake_from_turnstile(9001, true) == Some(t_high), "P73: Lock A wake failed");

    // Per-CPU KMutex sleep-check & ownership tracking
    let km = KMutex::new(LockClass::Service, 0x55AA, 42u64);
    diag::assert::kassert(km.object_id() == 0x55AA, "P73: KMutex object_id mismatch");
    {
        let mut g = km.lock(t_high).expect("P73: KMutex lock");
        diag::assert::kassert(km.owner_tid() == Some(t_high), "P73: KMutex owner mismatch");
        *g += 8;
    }
    diag::assert::kassert(km.owner_tid().is_none(), "P73: KMutex owner not cleared");

    let live_clutch = sched::clutch_stats().map(|s| s.online_cpus).unwrap_or(0);
    let wl_dispatched = sched::workloop_dispatched();
    let st = ce.stats();
    diag::kdebug::signpost_end(0x73, resched_acks, st.turnstile_propagations);
    diag::logger::log(
        LogLevel::Info,
        "XNU-P1",
        format_args!(
            "SMP(online={} live_clutch={} resched_ipi={} ap_ticks={} workloop={}) ClutchEdge(P={} E={} pi_hops={}) KMutex=OK",
            online,
            live_clutch,
            resched_acks,
            ammqr_hal::smp::ap_sched_ticks_total(),
            wl_dispatched,
            st.p_cores,
            st.e_cores,
            st.turnstile_propagations
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE73", format_args!("AMMQR_XNU_P1_SMP_TURNSTILE_OK"));
}

/// Phase 74 (XNU P2): Dynamic `kalloc_type`, live `#PF` LZ4 VM Compressor, 20-Band `Jetsam`+`Ledger`,
/// Zero-Syscall `Commpage`, ARM64 `16 KiB` Granule, `MAP_JIT`.
fn verify_phase74_kalloc_compressor_jetsam_commpage() {
    use ammqr_core::commpage::{COMMPAGE_USER_VA, CommpageHeader};
    use ammqr_core::ledger_jetsam::{
        JETSAM_BAND_BACKGROUND, JETSAM_BAND_FOREGROUND_APP, JetsamAction,
    };
    use ammqr_hal::heap::KallocZoneBox;

    diag::kdebug::signpost_start(0x74, 0, 0);

    // 1. XNU `kalloc_type` segregated zones + zero-on-free + >256 KiB large-block recycling
    let z_a = KallocZoneBox::<[u64; 8]>::try_new(1, [0x1111; 8]).expect("P74: kalloc_type zone 1");
    let z_b = KallocZoneBox::<[u64; 8]>::try_new(2, [0x2222; 8]).expect("P74: kalloc_type zone 2");
    diag::assert::kassert(z_a.addr() != z_b.addr(), "P74: distinct kalloc_type zones collided");
    let freed_addr = z_a.addr();
    drop(z_a); // Zero-on-free + return to zone 1 free list!
    let z_a2 = KallocZoneBox::<[u64; 8]>::try_new(1, [0x3333; 8]).expect("P74: zone 1 reuse");
    diag::assert::kassert(z_a2.addr() == freed_addr, "P74: zone 1 failed O(1) segregated reuse");
    drop(z_a2);
    drop(z_b);

    // Large >256 KiB block alloc + drop -> MUST be recycled instead of leaked!
    let big1 = vec![0xA5u8; 300 * 1024];
    diag::assert::kassert(big1[0] == 0xA5 && big1[300 * 1024 - 1] == 0xA5, "P74: large alloc");
    drop(big1);
    let hstats = ammqr_hal::heap::stats();
    diag::assert::kassert(
        hstats.typed_hits >= 1 && hstats.large_reclaimed >= 1 && hstats.zeroed_on_free_bytes > 0,
        "P74: kalloc_type / large-reclaim / zero-on-free metrics missing",
    );

    // 2. Real Hardware PTE Live VM Compressor Pageout -> Transparent Decompress-on-#PF!
    let aspace = ammqr_hal::mm::create_user_address_space().expect("P74: user aspace");
    let test_va: u64 = 0x0000_0000_0600_0000;
    let phys = mm::alloc_frame().expect("P74: frame");
    let mut seed = vec![0x3Cu8; 4096];
    seed[0..30].copy_from_slice(b"AMMQR_XNU_LIVE_COMPRESS_PF_OK!");
    diag::assert::kassert(ammqr_hal::mm::write_frame(phys, 0, &seed), "P74: write seed");
    diag::assert::kassert(
        ammqr_hal::mm::map_user_4k_in(aspace, test_va, phys, true, false),
        "P74: map user page",
    );
    diag::assert::kassert(
        mm::pageout_user_va(aspace, test_va, true),
        "P74: live VM compressor pageout failed",
    );
    diag::assert::kassert(
        ammqr_hal::mm::translate_user_in(aspace, test_va).is_none(),
        "P74: compressed page still present in hardware PTE!",
    );
    // Simulate hardware `#PF` touching `test_va` -> transparently decompresses exact bytes!
    diag::assert::kassert(
        mm::try_fault_in_compressed_page(aspace, test_va + 128),
        "P74: live VM compressor #PF decompress failed",
    );
    let mut restored = [0u8; 30];
    diag::assert::kassert(
        ammqr_hal::mm::copy_from_user_in(aspace, test_va, &mut restored)
            && &restored == b"AMMQR_XNU_LIVE_COMPRESS_PF_OK!",
        "P74: decompressed page content mismatch!",
    );

    // 3. Zero-Syscall Commpage mapped read-only at COMMPAGE_USER_VA + MAP_JIT + 16K Granule probe
    diag::assert::kassert(mm::map_commpage_into_user(aspace), "P74: map commpage");
    let mut cp_raw = [0u8; 72];
    diag::assert::kassert(
        ammqr_hal::mm::copy_from_user_in(aspace, COMMPAGE_USER_VA, &mut cp_raw),
        "P74: read commpage from user aspace",
    );
    let cp_hdr = CommpageHeader::from_bytes(&cp_raw).expect("P74: parse commpage header");
    diag::assert::kassert(cp_hdr.timer_freq_hz > 0 && cp_hdr.online_cpus >= 1, "P74: commpage invalid");

    let jit_va: u64 = 0x0000_0000_0601_0000;
    let jit_phys = mm::alloc_frame().expect("P74: jit frame");
    diag::assert::kassert(ammqr_hal::mm::map_user_4k_in(aspace, jit_va, jit_phys, true, false), "P74: map jit");
    diag::assert::kassert(ammqr_hal::mm::toggle_user_jit_page_in(aspace, jit_va, true), "P74: MAP_JIT -> RX");
    diag::assert::kassert(ammqr_hal::mm::toggle_user_jit_page_in(aspace, jit_va, false), "P74: MAP_JIT -> RW");
    let (granule, hw_16k) = ammqr_hal::mm::probe_page_granule();

    // 4. 20-Band Jetsam + Per-Task Ledger Voucher CPU Billing
    mm::jetsam_register_task(901, "atlas-fg", JETSAM_BAND_FOREGROUND_APP, 64 << 20, 128 << 20);
    mm::jetsam_register_task(902, "bg-sync", JETSAM_BAND_BACKGROUND, 16 << 20, 32 << 20);
    mm::jetsam_update_memory(901, 40 << 20, 4 << 20, 2 << 20);
    mm::jetsam_update_memory(902, 40 << 20, 0, 0); // Exceeds 32 MiB hard limit!
    mm::jetsam_bill_voucher_cpu(901, 750_000);
    let act = mm::jetsam_evaluate(MemoryPressure::Critical);
    diag::assert::kassert(
        matches!(act, JetsamAction::Kill { pid: 902, highwater: true, .. }),
        "P74: Jetsam did not enforce highwater kill on Background band 902",
    );

    let cst = mm::vm_compressor_stats();
    diag::kdebug::signpost_end(0x74, cst.decompress_ops, hstats.zeroed_on_free_bytes);
    diag::logger::log(
        LogLevel::Info,
        "XNU-P2",
        format_args!(
            "kalloc_type(arenas={} typed_hits={} large_reclaimed={} zeroed={}KiB) VmCompress(ops={}/{} reclaimed={}) Commpage=OK Granule={:?}(hw16k={}) Jetsam(kills={})",
            hstats.arena_count,
            hstats.typed_hits,
            hstats.large_reclaimed,
            hstats.zeroed_on_free_bytes / 1024,
            cst.compress_ops,
            cst.decompress_ops,
            cst.segments_reclaimed,
            granule,
            hw_16k,
            mm::jetsam_stats().kills
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE74", format_args!("AMMQR_XNU_P2_VM_COMPRESS_JETSAM_OK"));
}

/// Phase 75 (XNU P3): Unified `kqueue`/`kevent_qos`, Turnstile `ulock`, OOL Zero-Copy + `PortGuard` + `Voucher` + `Corpse` IPC.
fn verify_phase75_kqueue_ulock_mach_ipc() {
    use ammqr_core::kqueue::{
        EV_ADD, EV_CLEAR, EvFilter, KEventQos, NOTE_MEMORYSTATUS_PRESSURE_WARN, NOTE_WRITE, UlockOp,
    };
    use ammqr_core::mach_ipc::{
        CorpseNotice, ExceptionKind, IpcOolRegion, MachIpcMsg, PortGuard, PortNotification,
        PortRight,
    };

    diag::kdebug::signpost_start(0x75, 0, 0);
    let now = time::monotonic_ns();

    // 1. Mach-Class Guarded Port + 4 MiB OOL Zero-Copy + Voucher waking kqueue `EVFILT_MACHPORT`!
    let guard = PortGuard {
        guard_id: 0xAA55_1234_5678_9ABC,
        strict_reply: true,
        immovable_receive: true,
    };
    let srv_port = objects::alloc_mach_port(10, Some(guard));
    objects::mach_request_dead_name(srv_port, 20).expect("P75: dead_name watch");

    objects::kqueue_apply(
        KEventQos::new(100, EvFilter::Vnode, EV_ADD | EV_CLEAR, NOTE_WRITE, QosClass::Background),
        now,
    ).expect("P75: kq vnode");
    objects::kqueue_apply(
        KEventQos::new(srv_port as u64, EvFilter::MachPort, EV_ADD, 0, QosClass::Normal),
        now,
    ).expect("P75: kq port");
    objects::kqueue_apply(
        KEventQos::new(
            1,
            EvFilter::MemoryStatus,
            EV_ADD,
            NOTE_MEMORYSTATUS_PRESSURE_WARN,
            QosClass::Interactive,
        ),
        now,
    ).expect("P75: kq memstatus");

    let voucher = objects::mach_create_voucher(20, QosClass::Realtime, 2, 1000);
    objects::mach_send(
        srv_port,
        PortRight::Send,
        MachIpcMsg {
            msg_id: 700,
            reply_port: None,
            inline_payload: b"surface-commit".to_vec(),
            ool_regions: vec![IpcOolRegion {
                vmo_id: 404,
                offset: 0,
                byte_len: 4 * 1024 * 1024,
                copy_on_write: true,
                deallocate_sender: false,
            }],
            voucher: Some(voucher),
        },
    ).expect("P75: mach_send OOL+Voucher");

    objects::kqueue_trigger(EvFilter::Vnode, 100, NOTE_WRITE, 1, None);
    objects::kqueue_trigger(EvFilter::MemoryStatus, 1, NOTE_MEMORYSTATUS_PRESSURE_WARN, 1, None);

    let (evs, wake_qos) = objects::kqueue_drain_qos(8);
    diag::assert::kassert(evs.len() == 3 && wake_qos == QosClass::Realtime, "P75: kevent_qos order/QoS failed");
    diag::assert::kassert(evs[0].filter == EvFilter::MachPort, "P75: Realtime Voucher port must wake first!");

    let (_, rx) = objects::mach_recv(srv_port).expect("P75: mach_recv");
    diag::assert::kassert(rx.ool_regions[0].byte_len == 4 * 1024 * 1024, "P75: OOL size mismatch");

    // 2. Port Guard violation (`EXC_GUARD`) + valid destroy (`DeadName`)
    diag::assert::kassert(
        objects::mach_destroy_port(srv_port, 99, Some(0xBAD)) == Err(Errno::Perm),
        "P75: PortGuard failed to block forged destroy",
    );
    diag::assert::kassert(
        matches!(objects::mach_pop_notification(), Some(PortNotification::GuardViolation { .. })),
        "P75: EXC_GUARD notification missing",
    );
    objects::mach_destroy_port(srv_port, 10, Some(guard.guard_id)).expect("P75: valid guarded destroy");
    diag::assert::kassert(
        matches!(objects::mach_pop_notification(), Some(PortNotification::DeadName { .. })),
        "P75: DeadName notification missing",
    );

    // 3. Corpse crash snapshot port delivery
    let crash_port = objects::alloc_mach_port(1, None);
    objects::mach_register_exception_port(88, ExceptionKind::CorpseNotify, crash_port);
    diag::assert::kassert(
        objects::mach_raise_corpse(CorpseNotice {
            crashed_pid: 88,
            crashed_tid: 89,
            exception: ExceptionKind::BadAccess,
            fault_addr: 0xDEAD,
            fault_ip: 0x402000,
            cow_vmo_id: 500,
            backtrace: vec![0x402000, 0x401000],
        }),
        "P75: Corpse notice not delivered",
    );
    let (_, cmsg) = objects::mach_recv(crash_port).expect("P75: recv corpse");
    diag::assert::kassert(cmsg.msg_id == ExceptionKind::CorpseNotify as u32, "P75: corpse msg_id");

    // 4. Turnstile-backed `ulock` (`UL_UNFAIR_LOCK`)
    let ures = objects::ulock_wait(1, 0x7000_2000, UlockOp::UnfairLock, 7, 7, 50, QosClass::Realtime, Some(7));
    diag::assert::kassert(
        ures.blocked && ures.owner_promoted_to == Some(QosClass::Realtime),
        "P75: ulock Turnstile priority donation failed",
    );
    let woken = objects::ulock_wake(1, 0x7000_2000, UlockOp::UnfairLock, false);
    diag::assert::kassert(woken == vec![50], "P75: ulock wake failed");

    let ist = objects::mach_ipc_stats();
    diag::kdebug::signpost_end(0x75, ist.ool_zero_copy_bytes, ist.guard_violations_caught);
    diag::logger::log(
        LogLevel::Info,
        "XNU-P3",
        format_args!(
            "kqueue(qos={:?} evs={}) ulock_PI=OK MachIPC(ool={}MiB vouchers={} guards={} dead={} corpses={})",
            wake_qos,
            evs.len(),
            ist.ool_zero_copy_bytes / (1024 * 1024),
            ist.vouchers_propagated,
            ist.guard_violations_caught,
            ist.dead_name_notifications,
            ist.corpses_captured
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE75", format_args!("AMMQR_XNU_P3_KQUEUE_IPC_OK"));
}

/// Phase 76 (XNU P4): Live `IORegistry`, `IOPMrootDomain` Sleep/Wake/Assertions, PCIe `MSI/MSI-X`,
/// Hardware `IOMMU` Domain Fencing, and Ring-3 `DriverKit` (`dext`).
fn verify_phase76_ioregistry_power_msix_iommu_driverkit() {
    use ammqr_core::ioregistry::{PowerAssertionKind, SystemSleepState};

    diag::kdebug::signpost_start(0x76, 0, 0);

    let (entries, matched, msi_devs) = drivers::populate_live_ioregistry();
    let tree = drivers::format_proc_ioreg();
    diag::assert::kassert(
        entries >= 3 && matched >= 2 && tree.contains("AmmqrPlatformExpert"),
        "P76: Live IORegistry tree missing real hardware nodes",
    );

    // Power assertion blocks S3 sleep; releasing runs leaf->root D3Cold sleep & root->leaf D0 wake!
    let (slept, woke) = drivers::with_ioreg_and_pm(|reg, pm| {
        let aid = pm.create_assertion(1, PowerAssertionKind::PreventIdleSleep, "Active NVMe Flush");
        diag::assert::kassert(
            pm.request_sleep(reg, SystemSleepState::S3SuspendToRam) == Err(Errno::Busy),
            "P76: PowerAssertion did not block S3 sleep",
        );
        diag::assert::kassert(pm.release_assertion(aid), "P76: release assertion");
        let s = pm.request_sleep(reg, SystemSleepState::S3SuspendToRam).expect("P76: sleep");
        let w = pm.resume_from_sleep(reg);
        (s, w)
    })
    .expect("P76: IORegistry/PM uninitialized");
    diag::assert::kassert(slept == woke && slept == entries, "P76: sleep/wake node mismatch");

    // Hardware IOMMU BDF domain binding + rogue DMA fence + Ring-3 DriverKit BAR enforcement
    let dom = ammqr_hal::iommu::bind_bdf_domain(0x0018, 0x1000_0000, 0x0010_0000).expect("P76: iommu bind");
    diag::assert::kassert(ammqr_hal::iommu::validate_dma_window(dom, 0x1000_1000, 4096), "P76: valid DMA");
    diag::assert::kassert(!ammqr_hal::iommu::validate_dma_window(dom, 0x0000_1000, 4096), "P76: rogue DMA");
    diag::assert::kassert(ammqr_hal::iommu::fence_domain(dom, true), "P76: fence domain");
    diag::assert::kassert(!ammqr_hal::iommu::validate_dma_window(dom, 0x1000_1000, 4096), "P76: fenced DMA");
    let _ = ammqr_hal::iommu::fence_domain(dom, false);

    let dext_restarts = drivers::with_driverkit(|dk| {
        let id = dk.spawn_dext("AmmqrNvmeDext", 3001, 2, 0x0018, 0xFE00_0000, 0x4000, dom, 1, 48);
        diag::assert::kassert(dk.check_bar_access(id, 0xFE00_0100, 4), "P76: valid dext BAR");
        diag::assert::kassert(!dk.check_bar_access(id, 0x0000_0000, 4), "P76: rogue dext BAR");
        diag::assert::kassert(dk.on_dext_crash_and_restart(id, 3002), "P76: dext restart");
        dk.session(id).unwrap().restarts
    });
    diag::assert::kassert(dext_restarts == 1, "P76: DriverKit restart count mismatch");

    let iommu_inf = ammqr_hal::iommu::info();
    diag::kdebug::signpost_end(0x76, entries as u64, msi_devs as u64);
    diag::logger::log(
        LogLevel::Info,
        "XNU-P4",
        format_args!(
            "IORegistry(nodes={} matched={} msi_devs={}) PM(sleep/wake={}) IOMMU({:?} domains={}) DriverKit(restarts={})",
            entries,
            matched,
            msi_devs,
            slept,
            iommu_inf.kind,
            iommu_inf.domains_bound,
            dext_restarts
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE76", format_args!("AMMQR_XNU_P4_IOREG_DRIVERKIT_OK"));
}

/// Phase 77 (XNU P5): `UBC` + `clonefile` + `xattr` + `FSEvents` + `SSV`/Firmlinks, `MACF`/Seatbelt
/// + `AMFI` per-page tamper kill, hardware `KPTI`, `KASLR`, and ARM64 `PAC`/`BTI`.
fn verify_phase77_ubc_fsevents_ssv_macf_kpti_pac(_boot: &BootInfo) {
    use ammqr_core::macf_amfi::{CodeDirectory, MacfEngine, SeatbeltProfile};
    use ammqr_core::ubc_fsevents::UnifiedBufferCache;

    diag::kdebug::signpost_start(0x77, 0, 0);
    let now = time::monotonic_ns();

    // 1. UBC + SSV + Firmlinks + O(1) CoW clonefile + xattr + FSEvents
    let mut ubc = UnifiedBufferCache::new();
    ubc.write("/System/Library/Core/ammqr.sys", 0, b"AMMQR_SIGNED_SYSTEM", now).expect("P77: sys write");
    let ssv_root = ubc.seal_system_volume();
    diag::assert::kassert(ssv_root != [0u8; 32], "P77: SSV seal empty");
    diag::assert::kassert(
        ubc.write("/System/Library/Core/ammqr.sys", 0, b"TAMPER", now) == Err(Errno::Perm),
        "P77: SSV failed to block write to sealed /System",
    );

    ubc.write("/Users/ammar/app.dat", 0, b"UBC_ZERO_COPY_DATA", now).expect("P77: firmlink write");
    ubc.set_xattr("/Users/ammar/app.dat", "com.ammqr.cs", b"verified", now).expect("P77: xattr");
    let _ = ubc.clonefile("/Users/ammar/app.dat", "/Users/ammar/app-cow.dat", now).expect("P77: clonefile");
    let p1 = ubc.mmap_page("/Users/ammar/app.dat", 0).expect("P77: mmap src");
    let p2 = ubc.mmap_page("/Users/ammar/app-cow.dat", 0).expect("P77: mmap dst");
    diag::assert::kassert(Arc::ptr_eq(&p1, &p2), "P77: clonefile did not share zero-copy Arc page!");
    ubc.write("/Users/ammar/app-cow.dat", 4, b"COW_SPLIT", now).expect("P77: cow write");
    let fsevents = ubc.drain_fsevents(0);
    diag::assert::kassert(ubc.stats().cow_splits == 1 && fsevents.len() >= 4, "P77: UBC/FSEvents mismatch");

    // 2. MACF / Seatbelt + AMFI Per-Page Signing & Tamper Kill
    let mut macf = MacfEngine::new();
    macf.bind_profile(77, SeatbeltProfile::strict_app_sandbox("sandbox-app", "/Users/ammar/Sandbox", false));
    diag::assert::kassert(macf.check_vnode_open(77, "/Users/ammar/Sandbox/ok.txt", true).is_ok(), "P77: sb allow");
    diag::assert::kassert(macf.check_vnode_open(77, "/etc/shadow.aq", false) == Err(Errno::Perm), "P77: sb deny");
    diag::assert::kassert(macf.check_socket_connect(77) == Err(Errno::Perm), "P77: sb net deny");

    let mut code = vec![0x90u8; 8192];
    code[0..8].copy_from_slice(b"AMFI_OK!");
    macf.bind_code_directory(77, CodeDirectory::sign_image(7, "AMMQR", &code, &["com.ammqr.jit"]));
    diag::assert::kassert(macf.amfi_verify_exec_page(77, 0, &code[0..4096]).is_ok(), "P77: AMFI valid page");
    let mut bad_page = code[4096..8192].to_vec();
    bad_page[5] ^= 0x80;
    diag::assert::kassert(
        macf.amfi_verify_exec_page(77, 1, &bad_page) == Err(Errno::IntegrityFailed),
        "P77: AMFI failed to kill tampered exec page!",
    );

    // 3. Hardware KPTI Shadow Page-Table Root + KASLR Slide + ARM64 PAC/BTI probe
    let u_aspace = ammqr_hal::mm::create_user_address_space().expect("P77: aspace for KPTI");
    let kpti = ammqr_hal::mm::create_kpti_shadow_root(u_aspace).expect("P77: KPTI shadow root");
    diag::assert::kassert(
        kpti.user_root_phys != kpti.kernel_root_phys && kpti.user_pcid != kpti.kernel_pcid,
        "P77: KPTI shadow root/PCID invalid",
    );
    let (has_pac, has_bti, pac_seeded) =
        ammqr_hal::probe_and_init_pac_bti(diag::entropy::next_u64(), diag::entropy::next_u64());

    diag::kdebug::signpost_end(0x77, kpti.kernel_entries_stripped as u64, macf.stats().amfi_tamper_kills);
    diag::logger::log(
        LogLevel::Info,
        "XNU-P5",
        format_args!(
            "UBC(clones={} cow={} fsevents={} ssv_blocks={}) MACF(denied={} amfi_kills={}) KPTI(stripped={} pcid={}/{}) KASLR={:#x} PAC={}/BTI={}/seeded={}",
            ubc.stats().shared_cow_clones,
            ubc.stats().cow_splits,
            fsevents.len(),
            ubc.stats().ssv_write_blocks,
            macf.stats().checks_denied,
            macf.stats().amfi_tamper_kills,
            kpti.kernel_entries_stripped,
            kpti.kernel_pcid,
            kpti.user_pcid,
            mm::kaslr_slide(),
            has_pac,
            has_bti,
            pac_seeded
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE77", format_args!("AMMQR_XNU_P5_UBC_MACF_KPTI_OK"));
}

/// Phase 78 (XNU P6): Dual-Stack `IPv6` + `NDP`, `TCP CUBIC` + `SACK`, Stateful `PF`, `utun0`,
/// `Skywalk` Zero-Copy Ring, Live `kdebug`/`os_signpost` `/proc/ktrace`, `AqProbe` XDP, and `posix_spawn`.
fn verify_phase78_ipv6_cubic_pf_skywalk_kdebug_spawn() {
    use ammqr_core::kdebug_corpse::{PosixSpawnAttr, PosixSpawnRequest, SpawnFileAction, plan_posix_spawn};
    use ammqr_core::net_ipv6_skywalk::{
        IPV6_NEXT_ICMPV6, Ipv6Addr, PfAction, PfDirection, PfFirewall, PfRule, SackBlock,
        SkywalkChannel, SkywalkDescriptor, TcpCubicEngine, UtunDevice, build_ndp_router_solicitation,
        ipv6_pseudo_checksum, parse_ipv6_packet,
    };

    diag::kdebug::signpost_start(0x78, 0, 0);

    // 1. IPv6 SLAAC + NDP Router Solicitation
    let mac = [0x52, 0x54, 0x00, 0xAA, 0xBB, 0x01];
    let ll = Ipv6Addr::slaac_link_local(mac);
    let rs = build_ndp_router_solicitation(ll, mac);
    let (hdr, payload) = parse_ipv6_packet(&rs).expect("P78: IPv6 parse");
    diag::assert::kassert(
        ipv6_pseudo_checksum(hdr.src, hdr.dst, IPV6_NEXT_ICMPV6, payload) == 0,
        "P78: ICMPv6 checksum invalid",
    );

    // 2. TCP CUBIC + SACK + Fast Retransmit + RFC 6298 RTT
    let mut cubic = TcpCubicEngine::new(1400);
    cubic.update_rtt(15_000);
    cubic.on_ack(2800, 100, &[SackBlock { left_edge: 1400, right_edge: 2800 }]);
    let _ = cubic.on_dup_ack(120);
    let _ = cubic.on_dup_ack(121);
    diag::assert::kassert(cubic.on_dup_ack(122) && cubic.fast_retransmits == 1, "P78: CUBIC fast retransmit");

    // 3. Stateful PF Firewall + utun0 + Skywalk Zero-Copy Ring
    let mut pf = PfFirewall::new();
    pf.add_rule(PfRule { action: PfAction::Block, direction: PfDirection::Inbound, proto: None, dst_port: None, keep_state: false });
    pf.add_rule(PfRule { action: PfAction::Pass, direction: PfDirection::Outbound, proto: Some(6), dst_port: Some(443), keep_state: true });
    diag::assert::kassert(pf.evaluate(PfDirection::Inbound, 6, 443, 55000, 1) == PfAction::Block, "P78: PF block");
    diag::assert::kassert(pf.evaluate(PfDirection::Outbound, 6, 55000, 443, 2) == PfAction::Pass, "P78: PF out");
    diag::assert::kassert(pf.evaluate(PfDirection::Inbound, 6, 443, 55000, 3) == PfAction::Pass, "P78: PF state");

    let mut utun = UtunDevice::new(0, 1500);
    utun.inject_from_kernel(rs).expect("P78: utun tx");
    diag::assert::kassert(utun.daemon_read().is_some(), "P78: utun rx");

    let mut sw = SkywalkChannel::new(16);
    let slot = sw.alloc_slot().expect("P78: skywalk slot");
    sw.slot_buf_mut(slot).unwrap()[..16].copy_from_slice(b"AMMQR_SKYWALK_V1");
    sw.submit_tx(SkywalkDescriptor { slot_idx: slot, len: 16, flags: 0 }).expect("P78: sw tx");
    let _ = sw.complete_tx_to_rx().expect("P78: sw loopback");
    let rx = sw.pop_rx().expect("P78: sw rx");
    diag::assert::kassert(&sw.slot_buf(rx.slot_idx).unwrap()[..16] == b"AMMQR_SKYWALK_V1", "P78: sw data");
    sw.recycle_slot(rx.slot_idx);

    // 4. Zero-Fork `posix_spawn` + Live `kdebug` `/proc/ktrace` timeline!
    let spawn_req = PosixSpawnRequest {
        path: String::from("/usr/bin/atlas"),
        argv: vec![String::from("atlas")],
        envp: Vec::new(),
        file_actions: vec![SpawnFileAction::Close(3)],
        attr: PosixSpawnAttr {
            qos_class: QosClass::Interactive,
            jetsam_band: 100,
            start_suspended: false,
            seatbelt_profile: Some(String::from("atlas")),
            cpu_affinity_mask: u64::MAX,
        },
    };
    let spawn_res = plan_posix_spawn(500, &spawn_req).expect("P78: posix_spawn");
    diag::assert::kassert(spawn_res.fork_pages_copied == 0, "P78: posix_spawn copied fork pages!");

    diag::kdebug::signpost_end(0x78, sw.zero_copy_packets, diag::kdebug::total_events());
    let ktrace = diag::kdebug::format_proc_ktrace(16);
    diag::assert::kassert(
        diag::kdebug::total_events() >= 12 && ktrace.contains("START") && ktrace.contains("END"),
        "P78: kdebug /proc/ktrace timeline missing signposts",
    );

    diag::logger::log(
        LogLevel::Info,
        "XNU-P6",
        format_args!(
            "IPv6+NDP=OK CUBIC(cwnd={} rto={}ms fr={}) PF(blk={} state={}) utun0=OK Skywalk(pkts={}) kdebug(evts={}) posix_spawn(fork_pages=0)",
            cubic.cwnd,
            cubic.rto_ms,
            cubic.fast_retransmits,
            pf.blocked,
            pf.state_hits,
            sw.zero_copy_packets,
            diag::kdebug::total_events()
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE78", format_args!("AMMQR_XNU_P6_SKYWALK_KDEBUG_OK"));
}
