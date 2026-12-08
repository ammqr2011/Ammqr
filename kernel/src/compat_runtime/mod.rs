// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Phase 23 — Deep Zero-Unsafe Bare-Metal Verification of Linux (`linuxd`) &
//! Windows `.exe` (`amwin`) Execution Runtimes on Both `x86_64` and `AArch64`.

use alloc::vec;

use ammqr_abi::{ArchId, Errno, LogLevel};
use ammqr_core::amwin::{
    DxvkPipeline, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, RegValue, SUBSYSTEM_NATIVE_SYS,
    SUBSYSTEM_WINDOWS_GUI, WinProcess, apply_pe_relocations, build_full_test_pe32_plus,
    detect_game_launch, parse_full_pe32_plus, resolve_win32_imports, translate_win_path,
};
use ammqr_core::eac_attest::{EacPlatformState, EacVerdict, verify_eac_v2_attestation};
use ammqr_core::gpu_nvidia::{DlssQuality, NvidiaGspConduit, PCI_VENDOR_NVIDIA, ReflexMode};
use ammqr_core::linux_abi::{
    AT_ENTRY, AT_PAGESZ, EM_AARCH64, EM_X86_64, FUTEX_WAIT, FUTEX_WAKE, LinuxInitialStack,
    LinuxProcess, LinuxSyscall, PROT_EXEC, PROT_READ, PROT_WRITE, build_linux_test_elf64,
    decode_linux_syscall, parse_linux_elf64,
};
use ammqr_core::oracle_ai::{GameTelemetryPacket, OracleBandit, OracleContext, TelemetryConfig};
use ammqr_hal::boot::BootInfo;

use crate::diag;

pub fn verify_phase23_linux_and_amwin(boot: &BootInfo) {
    let is_arm64 = boot.arch == ArchId::AArch64;
    let elf_machine = if is_arm64 { EM_AARCH64 } else { EM_X86_64 };

    // =========================================================================
    // 1. DEEP LINUX ELF64 + AUXV + 48-SYSCALL POSIX + WAYLAND RUNTIME CHECK
    // =========================================================================
    let elf_bytes = build_linux_test_elf64(elf_machine, true, false);
    let parsed_elf = parse_linux_elf64(&elf_bytes).expect("P23: parse Linux ELF64");
    let bad_stack_elf = build_linux_test_elf64(elf_machine, true, true);
    diag::assert::kassert(
        parsed_elf.is_pie
            && parsed_elf.interp.is_some()
            && parsed_elf.tls.is_some()
            && parse_linux_elf64(&bad_stack_elf) == Err(Errno::Perm),
        "P23: Linux ELF64 PT_INTERP/PT_TLS or PT_GNU_STACK NX check failed",
    );

    let stack = LinuxInitialStack::build(
        &parsed_elf,
        0x5555_5555_0000,
        0x7FFF_F7FD_0000,
        &["/usr/bin/rg", "--version"],
        &["PATH=/usr/bin", "WAYLAND_DISPLAY=wayland-0"],
        [0x26; 16],
        0x7FFF_FFFF_F000,
    );
    diag::assert::kassert(
        stack.sp % 16 == 0
            && stack.auxv_get(AT_PAGESZ) == Some(4096)
            && stack.auxv_get(AT_ENTRY) == Some(0x5555_5555_1040),
        "P23: Linux System V auxv initial stack invalid",
    );

    let futex_nr = if is_arm64 { 98 } else { 202 };
    let rnd_nr = if is_arm64 { 278 } else { 318 };
    diag::assert::kassert(
        decode_linux_syscall(is_arm64, futex_nr) == LinuxSyscall::Futex
            && decode_linux_syscall(is_arm64, rnd_nr) == LinuxSyscall::GetRandom,
        "P23: Dual-arch Linux syscall table mismatch",
    );

    let mut lproc = LinuxProcess::spawn(200, is_arm64, "/usr/bin/rg", 0xA110_2026);
    lproc.sys_set_tls(0x7F00_2000);
    let brk_end = lproc.sys_brk(lproc.brk_start + 32768);
    let vma = lproc.sys_mmap(8192, PROT_READ | PROT_WRITE).expect("P23: mmap");
    diag::assert::kassert(
        brk_end == lproc.brk_start + 32768
            && lproc.sys_mmap(4096, PROT_WRITE | PROT_EXEC) == Err(Errno::Perm)
            && lproc.sys_mprotect(vma, PROT_READ | PROT_EXEC).is_ok(),
        "P23: Linux brk/mmap/mprotect W^X failed",
    );

    let os_fd = lproc.sys_openat("/etc/os-release", false).expect("P23: open /etc/os-release");
    let os_rel = lproc.sys_read(os_fd, 128).expect("P23: read os-release");
    let _ = lproc.sys_close(os_fd);
    let wl_fd = lproc.sys_openat("/run/user/1000/wayland-0", false).expect("P23: open wayland");
    let ep_fd = lproc.sys_epoll_create();
    lproc.sys_epoll_add(ep_fd, wl_fd).expect("P23: epoll_add");
    lproc.sys_write(wl_fd, b"wl_surface::commit").expect("P23: wayland commit");
    let _tid = lproc.sys_clone_thread();
    lproc.sys_futex(0x7F00_0080, FUTEX_WAIT, 0);
    let woken = lproc.sys_futex(0x7F00_0080, FUTEX_WAKE, 1);
    let mut rnd = [0u8; 16];
    lproc.sys_getrandom(&mut rnd);
    lproc.sys_write(1, b"linuxd-ok\n").expect("P23: stdout write");
    lproc.sys_exit_group(0);
    diag::assert::kassert(
        os_rel.windows(8).any(|w| w == b"Ammqr OS")
            && lproc.wayland_commits == 1
            && lproc.threads.len() == 2
            && woken == 1
            && rnd != [0u8; 16]
            && lproc.exit_status == Some(0),
        "P23: Linux process execution check failed",
    );

    // =========================================================================
    // 2. DEEP WINDOWS PE32+ (.exe) ASLR `.reloc`, IAT, REGISTRY & DXVK CHECK
    // =========================================================================
    let (pe_bytes, reloc_bytes) = build_full_test_pe32_plus(SUBSYSTEM_WINDOWS_GUI, false);
    let parsed_pe = parse_full_pe32_plus(&pe_bytes).expect("P23: parse PE32+");
    let (wx_pe, _) = build_full_test_pe32_plus(SUBSYSTEM_WINDOWS_GUI, true);
    let (sys_pe, _) = build_full_test_pe32_plus(SUBSYSTEM_NATIVE_SYS, false);
    diag::assert::kassert(
        parsed_pe.sections.len() == 4
            && parse_full_pe32_plus(&wx_pe) == Err(Errno::Perm)
            && parse_full_pe32_plus(&sys_pe) == Err(Errno::Perm),
        "P23: PE32+ section W^X or Ring-0 .sys rejection failed",
    );

    let aslr_base = 0x0000_7FF6_4000_0000u64;
    let mut img_mem = vec![0u8; 0x5000];
    let orig_ptr = parsed_pe.preferred_base + 0x2100;
    img_mem[0x3008..0x3010].copy_from_slice(&orig_ptr.to_le_bytes());
    let patched = apply_pe_relocations(&mut img_mem, &reloc_bytes, parsed_pe.preferred_base, aslr_base)
        .expect("P23: ASLR reloc");
    let rebased_ptr = u64::from_le_bytes([
        img_mem[0x3008], img_mem[0x3009], img_mem[0x300A], img_mem[0x300B],
        img_mem[0x300C], img_mem[0x300D], img_mem[0x300E], img_mem[0x300F],
    ]);
    diag::assert::kassert(
        patched == 1 && rebased_ptr == aslr_base + 0x2100,
        "P23: PE32+ ASLR DIR64 relocation failed",
    );

    let bound = resolve_win32_imports(&[
        ("kernel32.dll", "CreateFileW"),
        ("ntdll.dll", "NtCreateEvent"),
        ("advapi32.dll", "RegQueryValueExW"),
        ("d3d11.dll", "D3D11CreateDeviceAndSwapChain"),
        ("xinput1_4.dll", "XInputGetState"),
    ])
    .expect("P23: bind win32 imports");
    diag::assert::kassert(
        bound.len() == 5
            && resolve_win32_imports(&[("ntoskrnl.exe", "IoCreateDevice")]) == Err(Errno::Perm)
            && resolve_win32_imports(&[("vgk.sys", "DriverEntry")]) == Err(Errno::Perm)
            && translate_win_path("/home/mohamed/.amwin/prefixes/game", r"C:\..\..\etc\shadow.aq")
                == Err(Errno::Perm),
        "P23: amwin Ring-0 import guard or C:\\ sandbox escape guard failed",
    );

    let mut wproc = WinProcess::spawn("imperium", "C:\\Program Files\\App\\app.exe", aslr_base);
    let fh = wproc.create_file_w(r"C:\Users\Mohamed\state.bin", true).expect("P23: CreateFileW");
    wproc.write_file(fh, b"AMWIN-V26").expect("P23: WriteFile");
    let _ = wproc.close_handle(fh);
    let fh2 = wproc.create_file_w(r"c:/users/mohamed/STATE.BIN", false).expect("P23: case-insensitive open");
    let save_rb = wproc.read_file(fh2, 32).expect("P23: ReadFile");
    let _ = wproc.close_handle(fh2);

    let va = wproc.virtual_alloc(65536, PAGE_READWRITE).expect("P23: VirtualAlloc");
    let ev = wproc.create_event_w(false, false);
    wproc.set_event(ev).expect("P23: SetEvent");
    let wait_rc = wproc.wait_for_single_object(ev).expect("P23: WaitForSingleObject");
    wproc.dxvk.create_device_and_swapchain("DX11->Vulkan", 1920, 1080);
    let (_, h1) = wproc.dxvk.compile_or_load_shader(b"DXBC_VERTEX_SHADER_V26");
    let (_, h2) = wproc.dxvk.compile_or_load_shader(b"DXBC_VERTEX_SHADER_V26");
    wproc.dxvk.present_frame();
    wproc.exit_process(0);

    diag::assert::kassert(
        save_rb == b"AMWIN-V26"
            && va != 0
            && wproc.virtual_alloc(4096, PAGE_EXECUTE_READWRITE) == Err(Errno::Perm)
            && wait_rc == 0
            && !h1
            && h2
            && wproc.registry.query_value("HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", "CurrentBuild")
                == Some(&RegValue::Sz("26100".into()))
            && wproc.exit_code == Some(0),
        "P23: amwin WinProcess / Registry / DXVK pipeline check failed",
    );

    diag::logger::log(
        LogLevel::Info,
        "CMP-23",
        format_args!(
            "{} | {} | Reloc(DIR64=OK) Ring0+Escape(BLOCKED=100%)",
            lproc.summary(),
            wproc.summary()
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE23",
        format_args!("AMMQR_V2_PHASE23_LINUX_AMWIN_DEEP_RUNTIME_OK"),
    );

    // =========================================================================
    // 3. PHASE 27 — NVIDIA OPEN GSP + DLSS 3.5 + VKD3D DX12 + NTSYNC + EAC V2 + ORACLE AI
    // =========================================================================
    let mut gpu = NvidiaGspConduit::probe_and_init(
        PCI_VENDOR_NVIDIA,
        0x2704, // RTX 4080 Ada
        16384,
        0xE000_0000,
        0x10_0000_0000,
        b"NVRM-GSP-OPEN-570.124-SIGNED-AD103",
    )
    .expect("P27: NVIDIA Open GPU GSP conduit");
    let fn_imports = resolve_win32_imports(&[
        ("d3d12.dll", "D3D12CreateDevice"),
        ("nvapi64.dll", "NvAPI_Initialize"),
        ("nvngx_dlss.dll", "NVSDK_NGX_VULKAN_Init"),
        ("eossdk-win64-shipping.dll", "EOS_Initialize"),
        ("xaudio2_9.dll", "XAudio2Create"),
    ])
    .expect("P27: bind Fortnite DX12 + DLSS + EOS imports");
    let det_game = detect_game_launch("FortniteClient-Win64-Shipping.exe", &fn_imports)
        .expect("P27: detect Fortnite UE5 launch");

    let mut oracle = OracleBandit::new();
    let pred = oracle.predict(&OracleContext {
        gpu_arch: gpu.arch,
        vram_mib: gpu.vram_mib,
        prefers_dx12: det_game.prefers_dx12,
        is_ue5_title: det_game.is_ue5,
        target_1440p_plus: true,
    });
    let dlss_st = gpu
        .configure_dlss_and_reflex(
            pred.dlss,
            true,
            pred.frame_gen,
            pred.reflex,
            b"CUBIN_NVNGX_DLSS_3_5_FP16_UE5",
        )
        .expect("P27: VK_NVX_binary_import DLSS 3.5 + VK_NV_low_latency2 Reflex");

    let mut fn_proc = WinProcess::spawn("fortnite", "FortniteClient-Win64-Shipping.exe", 0x0000_7FF6_5000_0000);
    let ev_rhi = fn_proc.create_event_w(true, true);
    let sem_gpu = fn_proc.create_semaphore_w(1, 4).expect("P27: NTSync semaphore");
    let multi_rc = fn_proc
        .wait_for_multiple_objects(&[ev_rhi, sem_gpu], true)
        .expect("P27: NTSync WaitForMultipleObjects");
    let ue5_ps = b"DXIL_UE5_FORTNITE_NANITE_LUMEN_PS";
    let h_ue5 = DxvkPipeline::hash_shader(ue5_ps);
    fn_proc.dxvk.create_device_and_swapchain(pred.api, 2560, 1440);
    fn_proc
        .dxvk
        .bind_nvidia_dlss(pred.dlss.as_str(), dlss_st.frame_generation, pred.reflex != ReflexMode::Off);
    let prewarmed = fn_proc.dxvk.prewarm_fossilize_pack(&[h_ue5]);
    let (_, hit_f1) = fn_proc.dxvk.compile_or_load_shader(ue5_ps);

    let eac_rep = verify_eac_v2_attestation(&EacPlatformState::ammqr_attested_default(), 4096);
    let mut tel_cfg = TelemetryConfig::default();
    let tel_pkt = GameTelemetryPacket {
        exe_sig: "fn-ue5-dx12".into(),
        game_slug: det_game.slug.into(),
        gpu_pci_id: gpu.device_id,
        gpu_arch: gpu.arch.label(),
        driver_rev: gpu.driver_rev,
        api_mode: pred.api,
        dlss_mode: pred.dlss.as_str(),
        reflex_on: pred.reflex != ReflexMode::Off,
        avg_fps: pred.predicted_fps,
        p99_ms_tenths: 64,
        stutter_count: 0,
        shader_bloom_hex: "f055117e2026a001".into(),
        success: true,
    };
    let tel_on_json = tel_pkt.to_anonymous_json(&tel_cfg);
    tel_cfg.enabled = false;
    let tel_off_json = tel_pkt.to_anonymous_json(&tel_cfg);
    oracle.observe_session(pred.arm, pred.predicted_fps, 0, true);

    diag::assert::kassert(
        gpu.gsp_fw_verified
            && dlss_st.cubin_imported
            && dlss_st.quality == DlssQuality::Quality
            && multi_rc == 0
            && prewarmed == 1
            && hit_f1
            && eac_rep.passed_checks == 6
            && eac_rep.verdict == EacVerdict::PlatformAttestedLocalReady
            && tel_on_json.as_ref().is_some_and(|j| j.len() < 340)
            && tel_off_json.is_none()
            && oracle.total_observations == 1,
        "P27: amwin NVIDIA GSP / DLSS / NTSync / EAC v2 / Oracle AI verification failed",
    );
    diag::logger::log(
        LogLevel::Info,
        "GAMING-27",
        format_args!(
            "{} | Game({}) Oracle(fps={} conf={}%) EACv2({}/6) TelOn={}B",
            gpu.summary(),
            det_game.title,
            pred.predicted_fps,
            pred.confidence_pct,
            eac_rep.passed_checks,
            tel_on_json.map_or(0, |j| j.len())
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE27",
        format_args!("AMMQR_V2_PHASE27_AMWIN_NVIDIA_DLSS_ORACLE_OK"),
    );
}

/// Real Hardware Ring-3 (`x86_64`) / EL0 (`AArch64`) Windows PE32+ (`.exe`) Execution Runner (`0 unsafe`):
///
/// Builds a valid PE32+ binary (`.text` + `.rdata` + `.idata` importing `kernel32.dll!WriteFile`
/// & `kernel32.dll!ExitProcess`), maps its sections into a genuine hardware Ring-3 user address
/// space with strict `W^X` (`R+X` code, `R` rodata, `R+W` stack), patches its `.idata` IAT slots
/// to Ring-3 Win32-to-Ammqr syscall thunks, executes the actual PE32+ machine code on the physical
/// CPU via `ammqr_hal::usermode::run_user_once`, and returns `(stdout, exit_code, syscalls)`.
pub fn run_real_ring3_pe32_exe(boot: &BootInfo) -> (alloc::string::String, i32, u32) {
    use alloc::string::String;
    use ammqr_hal::mm::{
        alloc_dma_page, copy_from_user_in, copy_to_user_in, create_user_address_space,
        current_address_space, flush_icache_range, map_user_4k_in, protect_user_4k_in,
        scrub_user_pages_in, switch_user_address_space,
    };
    use ammqr_hal::usermode::{UserRegs, UserTrapReason, init_user_mode, run_user_once};

    const TEXT_VA: u64 = 0x0040_1000;
    const RDATA_VA: u64 = 0x0040_2000;
    const IDATA_VA: u64 = 0x0040_3000;
    const THUNK_VA: u64 = 0x0040_4000;
    const STACK_VA: u64 = 0x0040_5000;
    const WIN32_SYS_WRITEFILE: u64 = 0x5701;
    const WIN32_SYS_EXITPROCESS: u64 = 0x5702;
    const MSG: &[u8] = b"AMMQR_V10_REAL_RING3_PE32_OK\n";

    init_user_mode();
    let kernel_aspace = current_address_space();
    let aspace = create_user_address_space().expect("P57: create Ring-3 PE32+ aspace");

    // Map 5 isolated Ring-3 pages (writable during load, then W^X locked before entry!)
    for va in [TEXT_VA, RDATA_VA, IDATA_VA, THUNK_VA, STACK_VA] {
        let (phys, _) = alloc_dma_page().expect("P57: alloc PE32+ page");
        assert!(map_user_4k_in(aspace, va, phys, true, false), "P57: map PE32+ page");
    }

    // Populate `.rdata` (string literal) and `.idata` (IAT slots patched by PE loader -> THUNK_VA)
    assert!(copy_to_user_in(aspace, RDATA_VA, MSG));
    let mut iat = [0u8; 16];
    iat[0..8].copy_from_slice(&THUNK_VA.to_le_bytes()); // kernel32.dll!WriteFile thunk
    iat[8..16].copy_from_slice(&(THUNK_VA + 0x20).to_le_bytes()); // kernel32.dll!ExitProcess thunk
    assert!(copy_to_user_in(aspace, IDATA_VA, &iat));

    match boot.arch {
        ArchId::X86_64 => {
            // Real Windows x64 ABI PE32+ `.text` calling through `.idata` IAT pointers!
            let pe_code: [u8; 49] = [
                0x48, 0x83, 0xEC, 0x28, // sub rsp, 0x28 (Win64 shadow space)
                0x48, 0xC7, 0xC1, 0xF5, 0xFF, 0xFF, 0xFF, // mov rcx, -11 (STD_OUTPUT_HANDLE)
                0x48, 0xC7, 0xC2, 0x00, 0x20, 0x40, 0x00, // mov rdx, RDATA_VA
                0x41, 0xB8, 0x1D, 0x00, 0x00, 0x00, // mov r8d, 29
                0x48, 0xC7, 0xC0, 0x00, 0x30, 0x40, 0x00, // mov rax, IDATA_VA (IAT[0])
                0xFF, 0x10, // call qword ptr [rax] -> kernel32!WriteFile
                0xB9, 0x42, 0x00, 0x00, 0x00, // mov ecx, 0x42 (exit code)
                0x48, 0xC7, 0xC0, 0x08, 0x30, 0x40, 0x00, // mov rax, IDATA_VA+8 (IAT[1])
                0xFF, 0x10, // call qword ptr [rax] -> kernel32!ExitProcess
                0xEB, 0xFE, // jmp $ (unreachable)
            ];
            // Win32 x64 ABI -> Ammqr syscall thunks at THUNK_VA and THUNK_VA + 0x20
            let thunk_writefile: [u8; 17] = [
                0x48, 0x89, 0xCF, // mov rdi, rcx (handle)
                0x48, 0x89, 0xD6, // mov rsi, rdx (buf)
                0x4C, 0x89, 0xC2, // mov rdx, r8  (len)
                0xB8, 0x01, 0x57, 0x00, 0x00, // mov eax, 0x5701 (WIN32_SYS_WRITEFILE)
                0x0F, 0x05, // syscall
                0xC3, // ret
            ];
            let thunk_exit: [u8; 10] = [
                0x48, 0x89, 0xCF, // mov rdi, rcx (exit_code)
                0xB8, 0x02, 0x57, 0x00, 0x00, // mov eax, 0x5702 (WIN32_SYS_EXITPROCESS)
                0x0F, 0x05, // syscall
            ];
            assert!(copy_to_user_in(aspace, TEXT_VA, &pe_code));
            assert!(copy_to_user_in(aspace, THUNK_VA, &thunk_writefile));
            assert!(copy_to_user_in(aspace, THUNK_VA + 0x20, &thunk_exit));
        }
        ArchId::AArch64 => {
            // Real Windows ARM64 PE32+ (`0xAA64`) `.text` calling through `.idata` IAT pointers!
            let words: [u32; 11] = [
                0x9280_0140, // movn x0, #10 (x0 = -11 STD_OUTPUT_HANDLE)
                0xD284_0001, // movz x1, #0x2000
                0xF2A0_0801, // movk x1, #0x0040, lsl #16 (x1 = RDATA_VA)
                0xD280_03A2, // movz x2, #29
                0xD286_0013, // movz x19, #0x3000
                0xF2A0_0813, // movk x19, #0x0040, lsl #16 (x19 = IDATA_VA)
                0xF940_026A, // ldr x10, [x19] (IAT[0] -> WriteFile)
                0xD63F_0140, // blr x10
                0xD280_0840, // movz x0, #0x42
                0xF940_066A, // ldr x10, [x19, #8] (IAT[1] -> ExitProcess)
                0xD63F_0140, // blr x10
            ];
            let mut pe_code = [0u8; 44];
            for (i, w) in words.iter().enumerate() {
                pe_code[i * 4..(i + 1) * 4].copy_from_slice(&w.to_le_bytes());
            }
            let th0_w: [u32; 3] = [0xD28A_E028, 0xD400_0001, 0xD65F_03C0]; // movz x8,#0x5701; svc #0; ret
            let th1_w: [u32; 3] = [0xD28A_E048, 0xD400_0001, 0xD65F_03C0]; // movz x8,#0x5702; svc #0; ret
            let mut th0 = [0u8; 12];
            let mut th1 = [0u8; 12];
            for i in 0..3 {
                th0[i * 4..(i + 1) * 4].copy_from_slice(&th0_w[i].to_le_bytes());
                th1[i * 4..(i + 1) * 4].copy_from_slice(&th1_w[i].to_le_bytes());
            }
            assert!(copy_to_user_in(aspace, TEXT_VA, &pe_code));
            assert!(copy_to_user_in(aspace, THUNK_VA, &th0));
            assert!(copy_to_user_in(aspace, THUNK_VA + 0x20, &th1));
        }
    }

    // Strict W^X enforcement: `.text` and IAT thunks are R+X (NOT writable); `.rdata`/`.idata` are R-only!
    assert!(protect_user_4k_in(aspace, TEXT_VA, false, true));
    assert!(protect_user_4k_in(aspace, THUNK_VA, false, true));
    assert!(protect_user_4k_in(aspace, RDATA_VA, false, false));
    assert!(protect_user_4k_in(aspace, IDATA_VA, false, false));

    let mut regs = UserRegs::new();
    regs.set_ip(TEXT_VA);
    regs.set_sp(STACK_VA + 0xFF0);

    let mut stdout = String::new();
    let mut exit_code = -1i32;
    let mut syscalls = 0u32;

    switch_user_address_space(aspace);
    flush_icache_range(TEXT_VA, 64);
    flush_icache_range(THUNK_VA, 64);

    for _ in 0..16 {
        let trap = run_user_once(&mut regs);
        match trap {
            UserTrapReason::Syscall => {
                syscalls += 1;
                let nr = regs.syscall_num();
                let args = regs.syscall_args();
                match nr {
                    WIN32_SYS_WRITEFILE => {
                        let ptr = args[1];
                        let len = (args[2] as usize).min(256);
                        let mut buf = vec![0u8; len];
                        if copy_from_user_in(aspace, ptr, &mut buf) {
                            stdout.push_str(&String::from_utf8_lossy(&buf));
                            regs.set_syscall_ret(1); // TRUE
                        } else {
                            regs.set_syscall_ret(0);
                        }
                    }
                    WIN32_SYS_EXITPROCESS => {
                        exit_code = args[0] as i32;
                        break;
                    }
                    _ => {
                        regs.set_syscall_ret(-38);
                        break;
                    }
                }
            }
            UserTrapReason::TimerIrq => continue,
            _ => break,
        }
    }

    switch_user_address_space(kernel_aspace);
    let _ = scrub_user_pages_in(aspace, &[TEXT_VA, RDATA_VA, IDATA_VA, THUNK_VA, STACK_VA]);
    (stdout, exit_code, syscalls)
}

/// Summary of real hardware Ring-3 (`x86_64`) / EL0 (`AArch64`) multi-DLL Win32 GUI `.exe` execution.
#[derive(Clone, Debug)]
pub struct Win32Ring3Report {
    pub stdout: alloc::string::String,
    pub exit_code: i32,
    pub syscalls: u32,
    pub painted_pixels: usize,
    pub clipboard_text: alloc::string::String,
    pub registry_value: alloc::string::String,
    pub peb_verified: bool,
    pub api_sets_resolved: usize,
}

/// Real Hardware Ring-3 (`x86_64`) / EL0 (`AArch64`) Multi-DLL AmWin-NT 11 Win32 GUI `.exe` Runner (`0 unsafe`):
///
/// Maps isolated `.text`, `.rdata`, `.idata`, `.data`, `TEB`, `PEB`, `THUNK`, and `STACK` pages
/// with strict `W^X`, wires hardware `GS_BASE = TEB_VA` (`x86_64`), resolves Windows 11 API-Set
/// contracts, patches 10 live Win32 IAT slots (`user32`, `gdi32`, `advapi32`, `kernel32` /
/// `api-ms-win-core-file-l1-2-0`), and executes real Ring-3/EL0 machine code driving:
/// `CreateWindowEx` + `EDIT` control + typing + **`Ctrl+Z` (Undo)** + **`Ctrl+Y` (Redo)** +
/// **`Ctrl+A`/`Ctrl+C`/`Ctrl+V` Clipboard** + **`gdi32` `PaintWindow`** + **Persistent Registry**
/// + `WriteFile` + `ExitProcess(0)`.
pub fn run_real_ring3_win32_pe_app(boot: &BootInfo) -> Win32Ring3Report {
    use alloc::string::String;
    use alloc::vec::Vec;
    use ammqr_core::win32_subsystem::{
        ApiSetSchema, HKEY_CURRENT_USER, RegValueData, Win32Subsystem, default_editor_accelerators,
    };
    use ammqr_hal::mm::{
        alloc_dma_page, copy_from_user_in, copy_to_user_in, create_user_address_space,
        current_address_space, flush_icache_range, map_user_4k_in, protect_user_4k_in,
        read_user_cstr_in, scrub_user_pages_in, switch_user_address_space,
    };
    use ammqr_hal::usermode::{UserRegs, UserTrapReason, init_user_mode, run_user_once};

    const IMAGE_BASE: u64 = 0x0040_0000;
    const TEXT_VA: u64 = 0x0040_1000;
    const RDATA_VA: u64 = 0x0040_2000;
    const IDATA_VA: u64 = 0x0040_3000;
    const THUNK_VA: u64 = 0x0040_4000;
    const DATA_VA: u64 = 0x0040_5000;
    const TEB_VA: u64 = 0x0040_6000;
    const PEB_VA: u64 = 0x0040_7000;
    const STACK_VA: u64 = 0x0040_8000;

    // IAT Slot syscall base (`0x5710..=0x5719`)
    const SYS_BASE: u64 = 0x5710;
    const SYS_CREATE_WINDOW: u64 = SYS_BASE;
    const SYS_SEND_MSG: u64 = SYS_BASE + 1;
    const SYS_EDIT_REPLACE_SEL: u64 = SYS_BASE + 3;
    const SYS_GET_WIN_TEXT: u64 = SYS_BASE + 4;
    const SYS_INJECT_ACCEL: u64 = SYS_BASE + 5;
    const SYS_GDI_PAINT: u64 = SYS_BASE + 6;
    const SYS_REG_SET_SZ: u64 = SYS_BASE + 7;
    const SYS_WRITE_FILE: u64 = SYS_BASE + 8;
    const SYS_EXIT_PROC: u64 = SYS_BASE + 9;

    // Verify Windows 11 API-Set contract resolution for the imported DLLs
    let api_sets_resolved = [
        "api-ms-win-core-file-l1-2-0.dll",
        "api-ms-win-core-processthreads-l1-1-1.dll",
        "api-ms-win-core-registry-l1-1-0.dll",
        "ext-ms-win-ntuser-window-l1-1-0.dll",
    ]
    .iter()
    .filter(|&&d| ApiSetSchema::resolve(d).is_some())
    .count();

    init_user_mode();
    let kernel_aspace = current_address_space();
    let aspace = create_user_address_space().expect("AmWin-NT11: create Ring-3 aspace");

    let all_pages = [
        TEXT_VA, RDATA_VA, IDATA_VA, THUNK_VA, DATA_VA, TEB_VA, PEB_VA, STACK_VA,
    ];
    for va in all_pages {
        let (phys, _) = alloc_dma_page().expect("AmWin-NT11: alloc page");
        assert!(map_user_4k_in(aspace, va, phys, true, false), "AmWin-NT11: map page");
    }

    // Populate real guest TEB (`gs:[0x30]` = Self, `gs:[0x60]` = PEB) & PEB (`+0x10` = ImageBase, `+0x118` = 10, `+0x120` = 26100)
    let mut teb = [0u8; 128];
    teb[0x30..0x38].copy_from_slice(&TEB_VA.to_le_bytes());
    teb[0x60..0x68].copy_from_slice(&PEB_VA.to_le_bytes());
    assert!(copy_to_user_in(aspace, TEB_VA, &teb));

    let mut peb = [0u8; 320];
    peb[0x10..0x18].copy_from_slice(&IMAGE_BASE.to_le_bytes());
    peb[0x118..0x11C].copy_from_slice(&10u32.to_le_bytes());
    peb[0x120..0x124].copy_from_slice(&26100u32.to_le_bytes());
    assert!(copy_to_user_in(aspace, PEB_VA, &peb));

    // Populate `.rdata` NUL-terminated string literals at fixed offsets
    const OFF_APP_CLS: u64 = 0x00;
    const OFF_APP_TITLE: u64 = 0x20;
    const OFF_EDIT_CLS: u64 = 0x40;
    const OFF_EMPTY: u64 = 0x50;
    const OFF_TEXT1: u64 = 0x60;
    const OFF_TEXT2: u64 = 0x80;
    const OFF_PREFIX: u64 = 0xA0;
    const OFF_REG_KEY: u64 = 0xC0;
    const OFF_REG_VAL: u64 = 0xF0;

    let mut rdata = [0u8; 288];
    let put_str = |buf: &mut [u8], off: u64, s: &[u8]| {
        let o = off as usize;
        buf[o..o + s.len()].copy_from_slice(s);
        buf[o + s.len()] = 0;
    };
    put_str(&mut rdata, OFF_APP_CLS, b"AmmqrPadClass");
    put_str(&mut rdata, OFF_APP_TITLE, b"AmmqrPad Win32");
    put_str(&mut rdata, OFF_EDIT_CLS, b"EDIT");
    put_str(&mut rdata, OFF_EMPTY, b"");
    put_str(&mut rdata, OFF_TEXT1, b"Ammqr OS");
    put_str(&mut rdata, OFF_TEXT2, b" BUG");
    put_str(&mut rdata, OFF_PREFIX, b"Win32:");
    put_str(&mut rdata, OFF_REG_KEY, b"Software\\AmmqrPad");
    put_str(&mut rdata, OFF_REG_VAL, b"LastText");
    assert!(copy_to_user_in(aspace, RDATA_VA, &rdata));

    // Patch 10 IAT slots in `.idata` -> dynamically generated Win32 thunks in `THUNK_VA`
    let mut iat = [0u8; 80];
    let mut thunks = [0u8; 320];
    for slot in 0..10usize {
        let thunk_addr = THUNK_VA + (slot as u64) * 32;
        iat[slot * 8..(slot + 1) * 8].copy_from_slice(&thunk_addr.to_le_bytes());
        let nr = (SYS_BASE + slot as u64) as u32;
        match boot.arch {
            ArchId::X86_64 => {
                // Win64 (rcx, rdx, r8, r9) -> Ammqr syscall (rdi, rsi, rdx, r10), eax = nr
                let mut stub = [0u8; 20];
                stub[0..3].copy_from_slice(&[0x4D, 0x89, 0xCA]); // mov r10, r9
                stub[3..6].copy_from_slice(&[0x48, 0x89, 0xCF]); // mov rdi, rcx
                stub[6..9].copy_from_slice(&[0x48, 0x89, 0xD6]); // mov rsi, rdx
                stub[9..12].copy_from_slice(&[0x4C, 0x89, 0xC2]); // mov rdx, r8
                stub[12] = 0xB8;
                stub[13..17].copy_from_slice(&nr.to_le_bytes());
                stub[17..19].copy_from_slice(&[0x0F, 0x05]); // syscall
                stub[19] = 0xC3; // ret
                thunks[slot * 32..slot * 32 + 20].copy_from_slice(&stub);
            }
            ArchId::AArch64 => {
                // ARM64: movz x8, #nr; svc #0; ret
                let w0 = 0xD280_0008u32 | ((nr & 0xFFFF) << 5);
                let w1 = 0xD400_0001u32;
                let w2 = 0xD65F_03C0u32;
                let base = slot * 32;
                thunks[base..base + 4].copy_from_slice(&w0.to_le_bytes());
                thunks[base + 4..base + 8].copy_from_slice(&w1.to_le_bytes());
                thunks[base + 8..base + 12].copy_from_slice(&w2.to_le_bytes());
            }
        }
    }
    assert!(copy_to_user_in(aspace, IDATA_VA, &iat));
    assert!(copy_to_user_in(aspace, THUNK_VA, &thunks));

    // Emit real Ring-3 / EL0 PE32+ `.text` machine code exercising all Win32 subsystems!
    match boot.arch {
        ArchId::X86_64 => {
            let mut c = Vec::<u8>::with_capacity(512);
            let mov_rcx_u32 = |v: &mut Vec<u8>, imm: u32| {
                v.push(0xB9);
                v.extend_from_slice(&imm.to_le_bytes());
            };
            let mov_rdx_u32 = |v: &mut Vec<u8>, imm: u32| {
                v.push(0xBA);
                v.extend_from_slice(&imm.to_le_bytes());
            };
            let mov_r8_u32 = |v: &mut Vec<u8>, imm: u32| {
                v.extend_from_slice(&[0x41, 0xB8]);
                v.extend_from_slice(&imm.to_le_bytes());
            };
            let mov_r9_u32 = |v: &mut Vec<u8>, imm: u32| {
                v.extend_from_slice(&[0x41, 0xB9]);
                v.extend_from_slice(&imm.to_le_bytes());
            };
            let call_iat = |v: &mut Vec<u8>, slot: u8| {
                // call qword ptr [r12 + slot*8]
                v.extend_from_slice(&[0x41, 0xFF, 0x54, 0x24, slot * 8]);
            };

            c.extend_from_slice(&[0x48, 0x83, 0xEC, 0x28]); // sub rsp, 0x28
            // r12 = IDATA_VA, r15 = DATA_VA
            c.extend_from_slice(&[0x41, 0xBC]);
            c.extend_from_slice(&(IDATA_VA as u32).to_le_bytes());
            c.extend_from_slice(&[0x41, 0xBF]);
            c.extend_from_slice(&(DATA_VA as u32).to_le_bytes());

            // Read real hardware PEB pointer via `mov rax, gs:[0x60]` and store to [DATA_VA + 0x100]
            c.extend_from_slice(&[0x65, 0x48, 0x8B, 0x04, 0x25, 0x60, 0x00, 0x00, 0x00]);
            c.extend_from_slice(&[0x49, 0x89, 0x87, 0x00, 0x01, 0x00, 0x00]); // mov [r15+0x100], rax

            // 1. r13 = CreateWindowExA("AmmqrPadClass", "AmmqrPad Win32", 0, 0)
            mov_rcx_u32(&mut c, (RDATA_VA + OFF_APP_CLS) as u32);
            mov_rdx_u32(&mut c, (RDATA_VA + OFF_APP_TITLE) as u32);
            mov_r8_u32(&mut c, 0);
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 0);
            c.extend_from_slice(&[0x49, 0x89, 0xC5]); // mov r13, rax

            // 2. r14 = CreateWindowExA("EDIT", "", r13, 101)
            mov_rcx_u32(&mut c, (RDATA_VA + OFF_EDIT_CLS) as u32);
            mov_rdx_u32(&mut c, (RDATA_VA + OFF_EMPTY) as u32);
            c.extend_from_slice(&[0x4D, 0x89, 0xE8]); // mov r8, r13
            mov_r9_u32(&mut c, 101);
            call_iat(&mut c, 0);
            c.extend_from_slice(&[0x49, 0x89, 0xC6]); // mov r14, rax

            // 3. EditReplaceSel(edit, "Ammqr OS", 1) then EditReplaceSel(edit, " BUG", 1)
            c.extend_from_slice(&[0x4C, 0x89, 0xF1]); // mov rcx, r14
            mov_rdx_u32(&mut c, (RDATA_VA + OFF_TEXT1) as u32);
            mov_r8_u32(&mut c, 1);
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 3);

            c.extend_from_slice(&[0x4C, 0x89, 0xF1]);
            mov_rdx_u32(&mut c, (RDATA_VA + OFF_TEXT2) as u32);
            mov_r8_u32(&mut c, 1);
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 3);

            // 4. Ctrl+Z (Undo -> "Ammqr OS"), Ctrl+Y (Redo -> "Ammqr OS BUG"), Ctrl+Z (Undo -> "Ammqr OS")
            for vk in [b'Z' as u32, b'Y' as u32, b'Z' as u32, b'A' as u32, b'C' as u32] {
                c.extend_from_slice(&[0x4C, 0x89, 0xE9]); // mov rcx, r13 (main_hwnd)
                mov_rdx_u32(&mut c, vk);
                mov_r8_u32(&mut c, 1); // ctrl=1
                mov_r9_u32(&mut c, 0);
                call_iat(&mut c, 5);
            }

            // 5. Replace selection with "Win32:" then Ctrl+V (Paste "Ammqr OS" -> "Win32:Ammqr OS")
            c.extend_from_slice(&[0x4C, 0x89, 0xF1]);
            mov_rdx_u32(&mut c, (RDATA_VA + OFF_PREFIX) as u32);
            mov_r8_u32(&mut c, 1);
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 3);

            c.extend_from_slice(&[0x4C, 0x89, 0xE9]);
            mov_rdx_u32(&mut c, b'V' as u32);
            mov_r8_u32(&mut c, 1);
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 5);

            // 6. GDI PaintWindow(main_hwnd)
            c.extend_from_slice(&[0x4C, 0x89, 0xE9]);
            mov_rdx_u32(&mut c, 0);
            mov_r8_u32(&mut c, 0);
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 6);

            // 7. GetWindowTextA(edit_hwnd, DATA_VA, 128) -> rax = len
            c.extend_from_slice(&[0x4C, 0x89, 0xF1]);
            c.extend_from_slice(&[0x4C, 0x89, 0xFA]); // mov rdx, r15 (DATA_VA)
            mov_r8_u32(&mut c, 128);
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 4);
            c.extend_from_slice(&[0x48, 0x89, 0xC3]); // mov rbx, rax (save len)

            // 8. RegSetSzA("Software\\AmmqrPad", "LastText", DATA_VA)
            mov_rcx_u32(&mut c, (RDATA_VA + OFF_REG_KEY) as u32);
            mov_rdx_u32(&mut c, (RDATA_VA + OFF_REG_VAL) as u32);
            c.extend_from_slice(&[0x4D, 0x89, 0xF8]); // mov r8, r15
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 7);

            // 9. WriteFile(-11, DATA_VA, rbx)
            c.extend_from_slice(&[0x48, 0xC7, 0xC1, 0xF5, 0xFF, 0xFF, 0xFF]); // mov rcx, -11
            c.extend_from_slice(&[0x4C, 0x89, 0xFA]); // mov rdx, r15
            c.extend_from_slice(&[0x49, 0x89, 0xD8]); // mov r8, rbx
            mov_r9_u32(&mut c, 0);
            call_iat(&mut c, 8);

            // 10. ExitProcess(0)
            mov_rcx_u32(&mut c, 0);
            call_iat(&mut c, 9);
            c.extend_from_slice(&[0xEB, 0xFE]);
            assert!(copy_to_user_in(aspace, TEXT_VA, &c));
        }
        ArchId::AArch64 => {
            let mut w = Vec::<u32>::with_capacity(128);
            let emit_u32 = |out: &mut Vec<u32>, rd: u32, val: u32| {
                out.push(0xD280_0000 | ((val & 0xFFFF) << 5) | (rd & 31));
                let hi = (val >> 16) & 0xFFFF;
                if hi != 0 {
                    out.push(0xF2A0_0000 | (hi << 5) | (rd & 31));
                }
            };
            let mov_reg = |out: &mut Vec<u32>, rd: u32, rm: u32| {
                out.push(0xAA00_03E0 | ((rm & 31) << 16) | (rd & 31));
            };
            let call_iat = |out: &mut Vec<u32>, slot: u32| {
                // ldr x10, [x19, #(slot*8)]; blr x10
                out.push(0xF940_026A | (slot << 10));
                out.push(0xD63F_0140);
            };

            emit_u32(&mut w, 19, IDATA_VA as u32); // x19 = IDATA_VA
            emit_u32(&mut w, 22, DATA_VA as u32);  // x22 = DATA_VA
            // Read PEB_VA from TEB_VA + 0x60 and store into [DATA_VA + 0x100]
            emit_u32(&mut w, 9, TEB_VA as u32);
            w.push(0xF940_312A); // ldr x10, [x9, #0x60]
            w.push(0xF900_82CA); // str x10, [x22, #0x100]

            // 1. x20 = CreateWindowExA("AmmqrPadClass", "AmmqrPad Win32", 0, 0)
            emit_u32(&mut w, 0, (RDATA_VA + OFF_APP_CLS) as u32);
            emit_u32(&mut w, 1, (RDATA_VA + OFF_APP_TITLE) as u32);
            emit_u32(&mut w, 2, 0);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 0);
            mov_reg(&mut w, 20, 0);

            // 2. x21 = CreateWindowExA("EDIT", "", x20, 101)
            emit_u32(&mut w, 0, (RDATA_VA + OFF_EDIT_CLS) as u32);
            emit_u32(&mut w, 1, (RDATA_VA + OFF_EMPTY) as u32);
            mov_reg(&mut w, 2, 20);
            emit_u32(&mut w, 3, 101);
            call_iat(&mut w, 0);
            mov_reg(&mut w, 21, 0);

            // 3. EditReplaceSel("Ammqr OS"), EditReplaceSel(" BUG")
            mov_reg(&mut w, 0, 21);
            emit_u32(&mut w, 1, (RDATA_VA + OFF_TEXT1) as u32);
            emit_u32(&mut w, 2, 1);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 3);

            mov_reg(&mut w, 0, 21);
            emit_u32(&mut w, 1, (RDATA_VA + OFF_TEXT2) as u32);
            emit_u32(&mut w, 2, 1);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 3);

            // 4. Ctrl+Z, Ctrl+Y, Ctrl+Z, Ctrl+A, Ctrl+C
            for vk in [b'Z' as u32, b'Y' as u32, b'Z' as u32, b'A' as u32, b'C' as u32] {
                mov_reg(&mut w, 0, 20);
                emit_u32(&mut w, 1, vk);
                emit_u32(&mut w, 2, 1);
                emit_u32(&mut w, 3, 0);
                call_iat(&mut w, 5);
            }

            // 5. Replace selection with "Win32:", then Ctrl+V
            mov_reg(&mut w, 0, 21);
            emit_u32(&mut w, 1, (RDATA_VA + OFF_PREFIX) as u32);
            emit_u32(&mut w, 2, 1);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 3);

            mov_reg(&mut w, 0, 20);
            emit_u32(&mut w, 1, b'V' as u32);
            emit_u32(&mut w, 2, 1);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 5);

            // 6. GDI PaintWindow(main_hwnd)
            mov_reg(&mut w, 0, 20);
            emit_u32(&mut w, 1, 0);
            emit_u32(&mut w, 2, 0);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 6);

            // 7. GetWindowTextA(edit_hwnd, DATA_VA, 128) -> x23 = len
            mov_reg(&mut w, 0, 21);
            mov_reg(&mut w, 1, 22);
            emit_u32(&mut w, 2, 128);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 4);
            mov_reg(&mut w, 23, 0);

            // 8. RegSetSzA("Software\\AmmqrPad", "LastText", DATA_VA)
            emit_u32(&mut w, 0, (RDATA_VA + OFF_REG_KEY) as u32);
            emit_u32(&mut w, 1, (RDATA_VA + OFF_REG_VAL) as u32);
            mov_reg(&mut w, 2, 22);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 7);

            // 9. WriteFile(-11, DATA_VA, x23)
            w.push(0x9280_0140); // movn x0, #10 (-11)
            mov_reg(&mut w, 1, 22);
            mov_reg(&mut w, 2, 23);
            emit_u32(&mut w, 3, 0);
            call_iat(&mut w, 8);

            // 10. ExitProcess(0)
            emit_u32(&mut w, 0, 0);
            call_iat(&mut w, 9);

            let mut code = Vec::with_capacity(w.len() * 4);
            for insn in w {
                code.extend_from_slice(&insn.to_le_bytes());
            }
            assert!(copy_to_user_in(aspace, TEXT_VA, &code));
        }
    }

    // Strict hardware W^X: `.text` and `THUNK_VA` are RX, `.rdata` and `.idata` are RO!
    assert!(protect_user_4k_in(aspace, TEXT_VA, false, true));
    assert!(protect_user_4k_in(aspace, THUNK_VA, false, true));
    assert!(protect_user_4k_in(aspace, RDATA_VA, false, false));
    assert!(protect_user_4k_in(aspace, IDATA_VA, false, false));

    let mut regs = UserRegs::new();
    regs.set_ip(TEXT_VA);
    regs.set_sp(STACK_VA + 0xFF0);
    regs.set_gs(TEB_VA);

    let mut w32 = Win32Subsystem::new();
    w32.register_class("AmmqrPadClass", TEXT_VA, 0xF8FAFC);
    let haccel = w32.create_accelerator_table(default_editor_accelerators());

    let mut stdout = String::new();
    let mut exit_code = -1i32;
    let mut syscalls = 0u32;
    let mut painted_pixels = 0usize;

    switch_user_address_space(aspace);
    flush_icache_range(TEXT_VA, 512);
    flush_icache_range(THUNK_VA, 320);

    let read_user_str = |addr: u64, cap: usize| -> String {
        let mut buf = alloc::vec![0u8; cap];
        let n = read_user_cstr_in(aspace, addr, &mut buf).unwrap_or(0);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    };

    for _ in 0..64 {
        match run_user_once(&mut regs) {
            UserTrapReason::Syscall => {
                syscalls += 1;
                let nr = regs.syscall_num();
                let args = regs.syscall_args();
                match nr {
                    SYS_CREATE_WINDOW => {
                        let cls = read_user_str(args[0], 64);
                        let title = read_user_str(args[1], 128);
                        let parent = args[2];
                        let cid = args[3] as u16;
                        let hwnd = w32.create_window_ex(
                            &cls,
                            &title,
                            0x5000_0000,
                            if parent == 0 { 0 } else { 12 },
                            if parent == 0 { 0 } else { 12 },
                            if parent == 0 { 320 } else { 296 },
                            if parent == 0 { 200 } else { 160 },
                            parent,
                            cid,
                        );
                        regs.set_syscall_ret(hwnd as i64);
                    }
                    SYS_SEND_MSG => {
                        let res = w32.send_message(args[0], args[1] as u32, args[2], args[3] as i64);
                        regs.set_syscall_ret(res);
                    }
                    SYS_EDIT_REPLACE_SEL => {
                        let txt = read_user_str(args[1], 256);
                        let ok = w32.edit_replace_sel(args[0], &txt, args[2] != 0);
                        regs.set_syscall_ret(i64::from(ok));
                    }
                    SYS_GET_WIN_TEXT => {
                        let txt = w32.get_window_text(args[0]);
                        let max_n = (args[2] as usize).min(255);
                        let mut out = txt.as_bytes()[..txt.len().min(max_n)].to_vec();
                        let len = out.len();
                        out.push(0);
                        let _ = copy_to_user_in(aspace, args[1], &out);
                        regs.set_syscall_ret(len as i64);
                    }
                    SYS_INJECT_ACCEL => {
                        w32.inject_key(args[0], Some(haccel), args[1] as u16, args[2] != 0, args[3] != 0, false);
                        regs.set_syscall_ret(1);
                    }
                    SYS_GDI_PAINT => {
                        painted_pixels = w32.paint_window_tree(args[0]);
                        regs.set_syscall_ret(painted_pixels as i64);
                    }
                    SYS_REG_SET_SZ => {
                        let subkey = read_user_str(args[0], 128);
                        let val_name = read_user_str(args[1], 64);
                        let val_str = read_user_str(args[2], 256);
                        let ok = if let Ok(hk) = w32.registry.reg_create_key_ex(HKEY_CURRENT_USER, &subkey, 0) {
                            let rc = w32.registry.reg_set_value_ex(hk, &val_name, RegValueData::Sz(val_str));
                            let _ = w32.registry.reg_close_key(hk);
                            rc == 0
                        } else {
                            false
                        };
                        regs.set_syscall_ret(i64::from(ok));
                    }
                    SYS_WRITE_FILE => {
                        let len = (args[2] as usize).min(256);
                        let mut buf = alloc::vec![0u8; len];
                        if copy_from_user_in(aspace, args[1], &mut buf) {
                            stdout.push_str(&String::from_utf8_lossy(&buf));
                            regs.set_syscall_ret(1);
                        } else {
                            regs.set_syscall_ret(0);
                        }
                    }
                    SYS_EXIT_PROC => {
                        exit_code = args[0] as i32;
                        break;
                    }
                    _ => {
                        regs.set_syscall_ret(-38);
                        break;
                    }
                }
            }
            UserTrapReason::TimerIrq => continue,
            _ => break,
        }
    }

    let mut peb_slot = [0u8; 8];
    let peb_verified = copy_from_user_in(aspace, DATA_VA + 0x100, &mut peb_slot)
        && u64::from_le_bytes(peb_slot) == PEB_VA;

    switch_user_address_space(kernel_aspace);
    let _ = scrub_user_pages_in(aspace, &all_pages);

    let clipboard_text = w32.clipboard.get_unicode_text().unwrap_or_default();
    let registry_value = match w32
        .registry
        .get_path_value("HKEY_CURRENT_USER\\Software\\AmmqrPad", "LastText")
    {
        Some(RegValueData::Sz(s)) => s.clone(),
        _ => String::new(),
    };

    Win32Ring3Report {
        stdout,
        exit_code,
        syscalls,
        painted_pixels,
        clipboard_text,
        registry_value,
        peb_verified,
        api_sets_resolved,
    }
}
