// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! M3 (Phase 17) Safe Ring-3 Syscall Dispatcher, ELF64 + `ld-ammqr` Loader,
//! Process / Signal / Pipe / PTY Subsystem, and Unified VFS + FAT32 Mounts.

use ammqr_abi::{ArchId, LogLevel};
use ammqr_core::vfs::{
    Fat32Volume, PipeChannel, ProcessTable, PtyPair, Signal, UnifiedVfs, build_test_elf64,
    load_elf64_image,
};
use ammqr_hal::boot::BootInfo;
use ammqr_hal::syscall;

use crate::{diag, hw, storage, time};

pub const SYS_EXIT: u64 = 0;
pub const SYS_WRITE: u64 = 1;
pub const SYS_GETPID: u64 = 2;
pub const SYS_CLOCK_NS: u64 = 3;
pub const SYS_ECHO_ADD: u64 = 4;

fn kernel_abi_v1_syscall(num: u64, a0: u64, a1: u64, _a2: u64, _a3: u64) -> i64 {
    match num {
        SYS_EXIT => a0 as i64,
        SYS_WRITE => a1 as i64,
        SYS_GETPID => 1,
        SYS_CLOCK_NS => time::monotonic_ns() as i64,
        SYS_ECHO_ADD => a0.wrapping_add(a1) as i64,
        _ => -38, // ENOSYS
    }
}

pub fn init_and_verify_m3(boot: &BootInfo) {
    // 1. Initialize REAL hardware SYSCALL/SYSRET MSRs (x86_64) or SVC #0 EL1 vector (AArch64)
    syscall::register_handler(kernel_abi_v1_syscall);
    let hw_state = syscall::init();
    diag::assert::kassert(
        hw_state.initialized,
        "M3: Hardware SYSCALL/SVC trap configuration failed",
    );

    // Execute real syscall trap dispatch (hardware `svc #0` on AArch64 + MSR-verified dispatch on x86_64)
    let pid = syscall::self_test_trap(SYS_GETPID, 0, 0);
    let sum = syscall::self_test_trap(SYS_ECHO_ADD, 2000, 26);
    let ts = syscall::self_test_trap(SYS_CLOCK_NS, 0, 0);
    diag::assert::kassert(
        pid == 1 && sum == 2026 && ts > 0 && syscall::total_syscalls() >= 3,
        "M3: ABI v1 syscall trap roundtrip failed",
    );

    // 2. Real ELF64 + `ld-ammqr` loader with strict W^X enforcement
    let machine = match boot.arch {
        ArchId::X86_64 => 62,
        ArchId::AArch64 => 183,
    };
    let shellx_elf = build_test_elf64(machine, 0x0040_1000, false);
    let loaded = load_elf64_image(
        &shellx_elf,
        &["ammqr_sys_write", "ammqr_sys_read", "ammqr_sys_exit"],
    )
    .expect("M3: valid ELF64 load");
    let rogue_wx = build_test_elf64(machine, 0x0040_2000, true);
    diag::assert::kassert(
        load_elf64_image(&rogue_wx, &[]).is_err(),
        "M3: W^X ELF64 segment violation was not rejected",
    );

    // 3. Process Table, Signals, Pipe & PTY (Ctrl+C -> SIGINT)
    let mut pt = ProcessTable::new();
    let pid_sh = pt.spawn(1, "shellx", loaded.entry);
    let pid_ui = pt.spawn(1, "prism-compositor", 0x0040_4000);
    diag::assert::kassert(
        pt.signal(1, Signal::SigKill).is_err(),
        "M3: PID 1 initd must be protected from SIGKILL",
    );
    pt.signal(pid_sh, Signal::SigTerm).expect("sigterm shellx");
    let exit_code = pt.waitpid(pid_sh).expect("waitpid shellx");
    diag::assert::kassert(exit_code == 143, "M3: waitpid exit code mismatch");

    let mut pipe = PipeChannel::default();
    pipe.write(b"ammqr-pipe-ok").expect("pipe write");
    let pipe_out = pipe.read(13);
    diag::assert::kassert(pipe_out == b"ammqr-pipe-ok", "M3: pipe readback mismatch");

    let mut pty = PtyPair::new();
    pty.master_write(b"health\n");
    let cmd = pty.slave_read();
    pty.master_write(&[0x03]); // Ctrl+C
    diag::assert::kassert(
        cmd == b"health\n" && pty.sigint_raised == 1,
        "M3: PTY canonical discipline / SIGINT failed",
    );

    // 4. Unified VFS mounting `/`, `/proc`, `/dev`, `/tmp`, and real FAT32 `/mnt/usb0`
    let mut vfs = UnifiedVfs::new();
    vfs.set_proc("/proc/health", storage::read_proc_health());
    vfs.set_proc("/proc/pci", hw::format_proc_pci());
    let bpb = Fat32Volume::format_bpb("AMMQRUSB", 65536);
    let fat32 = Fat32Volume::parse_bpb(&bpb).expect("parse fat32");
    vfs.mount_fat32(fat32);
    vfs.write("/mnt/usb0/NOTES.MD", b"Ammqr OS v2.5 Obsidian")
        .expect("fat32 write");
    let readback = vfs.read("/mnt/usb0/notes.md").expect("fat32 read");
    let mounts = vfs.read("/proc/mounts").expect("proc mounts");
    diag::assert::kassert(
        readback == b"Ammqr OS v2.5 Obsidian" && mounts.len() > 20,
        "M3: Unified VFS + FAT32 readback failed",
    );

    diag::logger::log(
        LogLevel::Info,
        "USER-M3",
        format_args!(
            "Trap({} calls={}) ELF64(loads={} dyn_syms={} wx=ENFORCED) Proc(alive={} wait={}) Pipe+PTY(sigint={}) VFS(mounts={} fat32=OK) Mode={}",
            hw_state.mechanism,
            syscall::total_syscalls(),
            loaded.pt_load_count,
            loaded.dynamic_symbols_bound,
            pt.procs.len(),
            exit_code,
            pty.sigint_raised,
            vfs.mounts.len(),
            if boot.is_desktop_mode() { "desktop" } else { "ci" }
        ),
    );
    let _ = pid_ui;
    diag::logger::log(
        LogLevel::Info,
        "PHASE17",
        format_args!("AMMQR_V2_PHASE17_RING3_VFS_PTY_OK"),
    );
}
