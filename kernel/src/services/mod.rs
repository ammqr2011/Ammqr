// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Phases 8 & 9 Kernel Verification & Contracts (`#![forbid(unsafe_code)]`):
//! - ELF64 Dual-Arch W^X Validator
//! - On-Demand `initd` Service Orchestrator (0 B boot compat cost + crash-loop breaker)
//! - Transactional `configd` (`Validate -> Commit -> Rollback`)
//! - FIPS 180-4 SHA-256 & Verified / Measured Boot PCR Trust Chain
//! - Universal Permission Broker (`permd`) & Atomic A/B Update Auto-Rollback (`updated`)

use alloc::string::String;

use ammqr_abi::{BootSlot, Errno, LogLevel};
use ammqr_core::crypto::{MeasuredBootLog, Sha256};
use ammqr_core::services::{
    AbUpdateState, ActivationMode, ConfigStore, ConfigVal, EM_AARCH64, EM_X86_64, PF_W, PF_X,
    PT_INTERP, PT_LOAD, PermGrant, PermResource, PermissionBroker, ServiceOrchestrator,
    ServiceState, validate_elf64,
};

use crate::diag;

fn make_test_elf(machine: u16, p_flags: u32, with_interp: bool) -> [u8; 192] {
    let mut img = [0u8; 192];
    img[0..4].copy_from_slice(&[0x7F, b'E', b'L', b'F']);
    img[4] = 2; // ELF64
    img[5] = 1; // Little-endian
    img[18..20].copy_from_slice(&machine.to_le_bytes());
    img[24..32].copy_from_slice(&0x0040_1000u64.to_le_bytes()); // entry
    img[32..40].copy_from_slice(&64u64.to_le_bytes()); // phoff = 64
    img[54..56].copy_from_slice(&56u16.to_le_bytes()); // phentsize = 56
    let phnum: u16 = if with_interp { 2 } else { 1 };
    img[56..58].copy_from_slice(&phnum.to_le_bytes());

    // Program Header 0: PT_LOAD
    img[64..68].copy_from_slice(&PT_LOAD.to_le_bytes());
    img[68..72].copy_from_slice(&p_flags.to_le_bytes());
    // Program Header 1: PT_INTERP (dynamic ELF linker)
    if with_interp {
        img[120..124].copy_from_slice(&PT_INTERP.to_le_bytes());
    }
    img
}

pub fn run_phase8_9_self_tests() {
    // --- PHASE 8: Dual-Arch ELF64 Validator (W^X) + On-Demand initd + Transactional configd ---
    let elf_x64 = make_test_elf(EM_X86_64, PF_X, true);
    let sum_x64 = validate_elf64(&elf_x64).expect("valid x86_64 dynamic ELF64");
    diag::assert::kassert(sum_x64.dynamic_interp && sum_x64.load_segments == 1, "x86_64 ELF mismatch");

    let elf_arm = make_test_elf(EM_AARCH64, PF_X, true);
    let sum_arm = validate_elf64(&elf_arm).expect("valid AArch64 dynamic ELF64");
    diag::assert::kassert(sum_arm.machine == EM_AARCH64, "AArch64 ELF mismatch");

    let elf_wx = make_test_elf(EM_X86_64, PF_W | PF_X, false);
    diag::assert::kassert(validate_elf64(&elf_wx) == Err(Errno::Perm), "ELF W^X not rejected");

    let mut initd = ServiceOrchestrator::new();
    initd.register("configd", ActivationMode::BootEssential, 16, 4);
    initd.register("permd", ActivationMode::BootEssential, 12, 3);
    initd.register("netd", ActivationMode::OnDemandIpc, 24, 8);
    initd.register("audiod", ActivationMode::OnDemandIpc, 16, 6);
    initd.register("linuxd", ActivationMode::OnDemandCompat, 128, 24);
    initd.register("amwin", ActivationMode::OnDemandCompat, 256, 48);
    initd.register("wasid", ActivationMode::OnDemandCompat, 64, 12);

    // LeanCore Invariant: On-Demand compatibility runtimes consume strictly 0 B at boot!
    diag::assert::kassert(
        initd.compat_boot_ram_mib() == 0,
        "On-demand compat runtimes consumed boot RAM",
    );
    diag::assert::kassert(
        initd.activate_on_demand("netd", 8) == Ok(ServiceState::Running),
        "On-demand IPC activation failed",
    );
    // Self-healing failure domain: recover 3x then break infinite crash loop
    for _ in 0..3 {
        diag::assert::kassert(
            initd.on_service_crash("netd") == Ok(ServiceState::Running),
            "Service self-heal failed",
        );
    }
    diag::assert::kassert(
        initd.on_service_crash("netd") == Ok(ServiceState::CrashLoopFallback),
        "Crash-loop circuit breaker failed",
    );

    let mut cfg = ConfigStore::new();
    cfg.begin_tx().expect("cfg begin_tx");
    cfg.set_staged("/ui/theme", ConfigVal::Str(String::from("obsidian-titanium")))
        .expect("cfg set theme");
    cfg.set_staged("/nex/enabled", ConfigVal::Bool(true))
        .expect("cfg set nex");
    diag::assert::kassert(
        cfg.set_staged("bad key", ConfigVal::Bool(false)) == Err(Errno::Inval),
        "Invalid config schema key accepted",
    );
    let v2 = cfg.commit_tx().expect("cfg commit");
    diag::assert::kassert(v2 == 2, "configd version bump failed");
    let v1 = cfg.rollback_version().expect("cfg rollback");
    diag::assert::kassert(v1 == 1 && cfg.get("/ui/theme").is_none(), "configd rollback failed");

    diag::logger::log(
        LogLevel::Info,
        "INIT",
        format_args!(
            "ELF64(x86_64+ARM64+W^X=OK) initd(running={} compat_boot_ram=0B heal=OK) configd(tx+rollback=OK)",
            initd.running_count()
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE8",
        format_args!("AMMQR_V2_PHASE8_ABI_INIT_CFG_OK"),
    );

    // --- PHASE 9: FIPS SHA-256, Measured Boot PCR, Universal Permission Broker & Atomic A/B Rollback ---
    let sha_abc = Sha256::digest(b"abc");
    diag::assert::kassert(
        sha_abc[0] == 0xba && sha_abc[1] == 0x78 && sha_abc[31] == 0xad,
        "FIPS 180-4 SHA-256 self-test failed",
    );
    let mut pcr = MeasuredBootLog::new();
    pcr.extend(0, b"UEFI-SecureBoot");
    pcr.extend(1, b"Limine-v8.7");
    let pcr_k = pcr.extend(2, b"Ammqr-Kernel-v2");

    let mut permd = PermissionBroker::new();
    permd.set_grant("nexd", PermResource::Network, PermGrant::Deny);
    permd.set_grant("recorder", PermResource::Microphone, PermGrant::OneShot { used: false });
    permd.set_grant("screen_cap", PermResource::Screen, PermGrant::Timed { expires_at_ms: 5000 });
    diag::assert::kassert(!permd.check("nexd", PermResource::Network, 100), "nexd must have 0 network access");
    diag::assert::kassert(permd.check("recorder", PermResource::Microphone, 100), "OneShot first check failed");
    diag::assert::kassert(!permd.check("recorder", PermResource::Microphone, 101), "OneShot allowed twice");
    diag::assert::kassert(permd.check("screen_cap", PermResource::Screen, 4000), "Timed grant failed before expiry");
    diag::assert::kassert(!permd.check("screen_cap", PermResource::Screen, 6000), "Timed grant did not expire");
    diag::assert::kassert(permd.on_app_exit("recorder") == 1, "Transient grant not revoked on app exit");

    let mut ab = AbUpdateState::new(20);
    // Anti-rollback MUST block older security version 19
    diag::assert::kassert(
        ab.stage_update(19) == Err(Errno::IntegrityFailed),
        "Anti-rollback failed to reject downgrade",
    );
    // Stage valid v21 into SlotB, then simulate 2 failed boots -> automatic rollback to SlotA!
    diag::assert::kassert(ab.stage_update(21) == Ok(BootSlot::SlotB), "Stage SlotB failed");
    diag::assert::kassert(ab.on_boot_failure() == BootSlot::SlotB, "First attempt should retry SlotB");
    diag::assert::kassert(ab.on_boot_failure() == BootSlot::SlotA, "Auto-rollback to SlotA failed");
    diag::assert::kassert(ab.rollbacks == 1, "Rollback counter mismatch");

    diag::logger::log(
        LogLevel::Info,
        "SEC",
        format_args!(
            "SHA256=FIPS-OK MeasuredPCR[2]={:02x}{:02x}{:02x}{:02x} permd(0-net-nexd+oneshot+timed=OK) A/B(anti_rollback+auto_rollback={})",
            pcr_k[0], pcr_k[1], pcr_k[2], pcr_k[3], ab.rollbacks
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE9", format_args!("AMMQR_V2_PHASE9_SEC_AB_OK"));
}
