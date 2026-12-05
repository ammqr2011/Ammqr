// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Phases 10–14 Integrated Ecosystem Verification (`#![forbid(unsafe_code)]`):
//! - Phase 10: `netd` Firewall (0 telemetry), `audiod` Mixer/Routing, `continuityd` Consent
//! - Phase 11: Obsidian & Titanium Theme, 10 Languages, Arabic Shaping + RTL, 8 Keyboards, A11yTree
//! - Phase 12: Optional NEX Predictor + Pressure Gate + System Intelligence API
//! - Phase 13: On-Demand Binfmt (`ELF64`, `PE32+ .exe` `amwin`, `WASM`) + GameMode Prefix
//! - Phase 14: `.aqp` v2 Signed Package Manager + 10 Flagship Built-In Apps

use ammqr_abi::{Errno, LogLevel, MemoryPressure, QosClass};
use ammqr_core::compat::{
    BinaryFormat, IMAGE_FILE_MACHINE_AMD64, PE32_PLUS_MAGIC, PosixOp,
    SUBSYSTEM_NATIVE_KERNEL_DRIVER, SUBSYSTEM_WINDOWS_GUI, WinPrefix, detect_binary_format,
    parse_pe32_plus, translate_linux_syscall, validate_wasm_module,
};
use ammqr_core::io_services::{
    AudioEngine, AudioOutput, NetworkFirewall, seal_continuity_clipboard,
};
use ammqr_core::nex::{NexEngine, PrepVerdict, PreparationHint, PreparationRequest};
use ammqr_core::packages::{AQP2_MAGIC, Aqp2Package, BUILTIN_APPS, PackageManager};
use ammqr_core::ui_i18n::{
    A11yRole, A11yTree, KeyboardLayout, Locale, ThemeMode, ThemePalette, UiKey, mirror_x,
    shape_arabic,
};
use ammqr_hal::boot::BootInfo;

use crate::diag;

fn make_test_pe(machine: u16, subsystem: u16) -> [u8; 256] {
    let mut pe = [0u8; 256];
    pe[0..2].copy_from_slice(b"MZ");
    pe[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    pe[0x40..0x44].copy_from_slice(b"PE\0\0");
    pe[0x44..0x46].copy_from_slice(&machine.to_le_bytes());
    pe[0x46..0x48].copy_from_slice(&3u16.to_le_bytes());
    let opt = 0x44 + 20;
    pe[opt..opt + 2].copy_from_slice(&PE32_PLUS_MAGIC.to_le_bytes());
    pe[opt + 16..opt + 20].copy_from_slice(&0x1000u32.to_le_bytes());
    pe[opt + 24..opt + 32].copy_from_slice(&0x0001_4000_0000u64.to_le_bytes());
    pe[opt + 68..opt + 70].copy_from_slice(&subsystem.to_le_bytes());
    pe
}

pub fn run_phase10_to_14_self_tests(boot: &BootInfo) {
    // --- PHASE 10: netd Firewall, audiod PCM Mixer & continuityd ---
    let mut fw = NetworkFirewall::new();
    diag::assert::kassert(fw.filter_outbound("nexd") == Err(Errno::Perm), "Firewall allowed nexd");
    diag::assert::kassert(fw.filter_outbound("orb") == Ok(()), "Firewall blocked orb");
    diag::assert::kassert(fw.resolve_cached("ammqr.org") == Some([5, 175, 201, 185]), "DNS cache miss");

    let mut audio = AudioEngine::new();
    let s_game = audio.open_stream("gamehub", AudioOutput::Headphones, true);
    let _s_bg = audio.open_stream("mixer", AudioOutput::Speakers, false);
    audio.set_app_volume(s_game, 50);
    let mut mixed = [0i16; 4];
    audio.mix_for_output(AudioOutput::Headphones, &[(s_game, &[1000, -1000, 2000, 0])], &mut mixed);
    diag::assert::kassert(mixed == [400, -400, 800, 0], "AudioEngine PCM mix mismatch");

    diag::assert::kassert(
        seal_continuity_clipboard(false, 1, [9; 32], b"secret") == Err(Errno::Perm),
        "Continuity bypassed user consent",
    );
    let cont = seal_continuity_clipboard(true, 1, [9; 32], b"ammqr-v2").expect("continuity seal");
    diag::assert::kassert(cont.encrypted_len == 8, "Continuity len mismatch");
    let (fw_ok, fw_blk) = fw.stats();
    diag::logger::log(
        LogLevel::Info,
        "IO",
        format_args!(
            "netd(allow={} block={}) audiod(streams={} mix=OK) continuity(consent_gated=OK)",
            fw_ok, fw_blk, audio.stream_count()
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE10", format_args!("AMMQR_V2_PHASE10_IO_SERVICES_OK"));

    // --- PHASE 11: Obsidian & Titanium UI, 10 Languages, Arabic RTL Shaping, 8 Keyboards & A11y ---
    let pal = ThemePalette::for_mode(ThemeMode::ObsidianTitanium);
    if let Some(fb) = boot.framebuffer {
        // Draw machined Obsidian & Titanium Horizon bar + Tungsten Amber & Arctic Cyan indicators
        ammqr_hal::fb_fill_rect(0, 0, fb.width, 32, pal.surface_titanium);
        ammqr_hal::fb_fill_rect(0, 32, fb.width, 1, pal.specular_edge);
        ammqr_hal::fb_fill_rect(12, 10, 12, 12, pal.signal_amber);
        ammqr_hal::fb_fill_rect(fb.width.saturating_sub(24), 10, 12, 12, pal.signal_cyan);
    }

    diag::assert::kassert(Locale::ALL.len() == 10, "Must ship 10 Tier-1 locales");
    diag::assert::kassert(Locale::Ar.is_rtl() && !Locale::Tr.is_rtl(), "RTL detection mismatch");
    diag::assert::kassert(mirror_x(0, 1280, 16, 200, true) == 1064, "RTL mirror_x mismatch");
    let tr_title = Locale::Tr.tr(UiKey::SystemHealth);
    let zh_title = Locale::ZhCn.tr(UiKey::SystemHealth);
    let ar_shaped = shape_arabic(Locale::Ar.tr(UiKey::Welcome));
    diag::assert::kassert(tr_title.contains('ğ') && !zh_title.is_empty(), "Locale strings empty");
    diag::assert::kassert(shape_arabic("لا") == "\u{FEFB}", "Arabic Lam-Alef shaping failed");
    diag::assert::kassert(ar_shaped != Locale::Ar.tr(UiKey::Welcome), "Arabic shaping did not transform glyphs");

    diag::assert::kassert(KeyboardLayout::ALL.len() == 8, "Must ship 8 keyboard layouts");
    diag::assert::kassert(KeyboardLayout::TrQ.decode_scancode(0x1A) == Some('ğ'), "TR-Q layout mismatch");
    diag::assert::kassert(KeyboardLayout::Ar.decode_scancode(0x22) == Some('ل'), "AR layout mismatch");
    diag::assert::kassert(KeyboardLayout::UsQwerty.next() == KeyboardLayout::TrQ, "Alt+Shift cycle failed");

    let mut a11y = A11yTree::new();
    a11y.push(1, A11yRole::Window, "System Health", false);
    a11y.push(2, A11yRole::Button, "GameMode", true);
    a11y.push(3, A11yRole::Toggle, "High Contrast", true);
    diag::assert::kassert(a11y.focus_next().map(|n| n.id) == Some(2), "A11y Tab focus failed");

    diag::logger::log(
        LogLevel::Info,
        "UI",
        format_args!(
            "Obsidian(#{:06x}/#{:06x}) Locales={} ArabicShaping+RTL=OK Keyboards={} A11yNodes={}",
            pal.canvas_bg,
            pal.signal_amber,
            Locale::ALL.len(),
            KeyboardLayout::ALL.len(),
            a11y.count()
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE11",
        format_args!("AMMQR_V2_PHASE11_OBSIDIAN_I18N_RTL_A11Y_OK"),
    );

    // --- PHASE 12: Optional NEX Engine & System Intelligence API ---
    let mut nex = NexEngine::new();
    nex.observe_launch("vault", MemoryPressure::Normal);
    nex.observe_launch("studio", MemoryPressure::Normal);
    let pred = nex
        .observe_launch("vault", MemoryPressure::Normal)
        .expect("NEX should predict studio after vault");
    diag::assert::kassert(pred.0 == "studio" && pred.1 == 100, "NEX prediction mismatch");
    nex.observe_launch("studio", MemoryPressure::Normal);

    let req = PreparationRequest {
        hint: PreparationHint::TextureResources,
        priority: QosClass::Background,
        memory_budget_bytes: 128 * 1024,
        expiration_ms: 4000,
    };
    diag::assert::kassert(
        nex.evaluate_request(&req, MemoryPressure::Normal) == PrepVerdict::Accepted,
        "NEX rejected valid request under Normal pressure",
    );
    diag::assert::kassert(
        nex.evaluate_request(&req, MemoryPressure::Warning) == PrepVerdict::RejectedPressure,
        "NEX failed to yield under Warning pressure",
    );
    // Optional Intelligence Law: disabling NEX imposes 0 dependency & rejects prep
    nex.set_enabled(false);
    diag::assert::kassert(
        nex.evaluate_request(&req, MemoryPressure::Normal) == PrepVerdict::RejectedDisabled,
        "Disabled NEX still accepted request",
    );
    nex.purge_history();
    let (made, hits, rolled) = nex.stats();
    diag::logger::log(
        LogLevel::Info,
        "NEX",
        format_args!(
            "OptionalIntel(made={} hits={} rollback={}) PressureGate=OK Disable+Purge=OK",
            made, hits, rolled
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE12", format_args!("AMMQR_V2_PHASE12_NEX_INTEL_OK"));

    // --- PHASE 13: On-Demand Linux/Wayland, Windows PE32+ (.exe / GameMode) & WASI ---
    let game_pe = make_test_pe(IMAGE_FILE_MACHINE_AMD64, SUBSYSTEM_WINDOWS_GUI);
    diag::assert::kassert(
        detect_binary_format(&game_pe) == BinaryFormat::WindowsPe32Plus,
        "Binfmt failed to detect PE32+ .exe",
    );
    let pe_info = parse_pe32_plus(&game_pe).expect("parse valid Win64 GUI .exe");
    diag::assert::kassert(pe_info.is_gui && pe_info.entry_rva == 0x1000, "PE32+ metadata mismatch");

    let ring0_anticheat = make_test_pe(IMAGE_FILE_MACHINE_AMD64, SUBSYSTEM_NATIVE_KERNEL_DRIVER);
    diag::assert::kassert(
        parse_pe32_plus(&ring0_anticheat) == Err(Errno::Perm),
        "amwin failed to block Ring-0 native .sys driver",
    );
    let steam_prefix = WinPrefix::new_gaming_prefix("steam");
    diag::assert::kassert(
        steam_prefix.qos_class == QosClass::GameMode && steam_prefix.pause_nex_background,
        "GameMode QoS prefix misconfigured",
    );
    diag::assert::kassert(
        translate_linux_syscall(false, 257) == PosixOp::OpenAt
            && translate_linux_syscall(true, 56) == PosixOp::OpenAt,
        "Dual-arch Linux syscall translation mismatch",
    );
    diag::assert::kassert(
        validate_wasm_module(b"\x00asm\x01\x00\x00\x00") == Ok(1),
        "WASI module header validation failed",
    );
    diag::logger::log(
        LogLevel::Info,
        "COMPAT",
        format_args!(
            "Binfmt=OK amwin(PE32+=OK ring0_sys=BLOCKED prefix={} dx11={} qos={:?}) linuxd(x64+arm64)=OK wasid=OK",
            steam_prefix.name,
            steam_prefix.dll_overrides.get("d3d11.dll").map(|s| s.as_str()).unwrap_or(""),
            steam_prefix.qos_class
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE13",
        format_args!("AMMQR_V2_PHASE13_COMPAT_AMWIN_EXE_OK"),
    );

    // --- PHASE 14: .aqp v2 Signed Package Manager & 10 Flagship Built-In Apps ---
    diag::assert::kassert(&AQP2_MAGIC == b"AQP2" && BUILTIN_APPS.len() == 10, "App suite incomplete");
    let mut pm = PackageManager::new();
    let pkg = Aqp2Package::pack("hyperbench", "2.0.0", boot.arch, 0x05, b"AMMQR_NATIVE_ELF64");
    pm.install(pkg).expect("install signed aqp2");
    let mut bad = Aqp2Package::pack("tampered", "1.0.0", boot.arch, 0xFF, b"ORIG");
    bad.payload_bytes[0] ^= 0xFF;
    diag::assert::kassert(pm.install(bad) == Err(Errno::IntegrityFailed), "Tampered .aqp2 not rejected");
    diag::assert::kassert(pm.is_installed("hyperbench"), "Installed pkg missing");
    pm.remove("hyperbench").expect("clean remove");
    diag::assert::kassert(pm.count() == 0, "Package removal left residue");

    diag::logger::log(
        LogLevel::Info,
        "APPS",
        format_args!(
            "Suite({} flagship apps) pkgd(.aqp2 SHA256+tamper_reject+clean_remove=OK)",
            BUILTIN_APPS.len()
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE14",
        format_args!("AMMQR_V2_PHASE14_APPS_SDK_AQP2_OK"),
    );
}
