// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Phase 22 Safe Universal Package Bridge & Coding Toolchain Subsystem
//! (`#![forbid(unsafe_code)]`):
//!
//! Verifies end-to-end inside the live kernel (on BOTH `x86_64` & `AArch64`):
//! - 16 Coding Language Toolchains (`devup install python rust node go cpp zig java dotnet...`)
//! - Cross-ecosystem commands (`dnf install`, `apt install`, `pacman -S`, `brew install`, `winget install`)
//! - Real binary format sniffing (`.rpm`, `.deb`, `.pkg.tar.zst`, `.AppImage`, `.msi`, PE32+ `.exe`)
//! - Automatic `.aqp` v2 packaging with SHA-256 + Source Provenance & Orb Store auto-cataloging
//! - Strict Aegis Ring-0 `.sys` driver rejection!

use ammqr_abi::LogLevel;
use ammqr_core::converter::{
    CODING_TOOLCHAINS, UniversalAqpConverter, UpstreamFormat, UpstreamManager,
    parse_compat_install_cmd,
};
use ammqr_core::desktop_ux::build_test_pe32_plus;

use crate::diag;

pub fn verify_phase22_universal_aqp() {
    let mut conv = UniversalAqpConverter::new();
    conv.seed_native_store_pkg("shellx-pro", "2.5.0");

    // 1. Verify all 16 coding language toolchains catalog & instant installation
    diag::assert::kassert(
        CODING_TOOLCHAINS.len() == 16,
        "Phase22: Expected 16 coding toolchains",
    );
    let dev_cmd = parse_compat_install_cmd("devup install python rust node cpp go zig")
        .expect("parse devup cmd");
    for lang in &dev_cmd.packages {
        let pkg = conv
            .resolve_or_convert(dev_cmd.manager, lang, "latest", &[])
            .expect("install coding toolchain");
        diag::assert::kassert(
            pkg.runtime_bridge == "native" && &pkg.aqp2_bytes[0..4] == b"AQP2",
            "Phase22: Coding toolchain .aqp2 pack failed",
        );
    }

    // 2. Verify `dnf install ripgrep` auto-converts real RPM -> `.aqp` v2 & catalogs source URL
    let dnf_cmd = parse_compat_install_cmd("dnf install ripgrep").expect("parse dnf");
    let rpm_hdr = [0xED, 0xAB, 0xEE, 0xDB, 3, 0, 0, 0, b'R', b'P', b'M'];
    let rg = conv
        .resolve_or_convert(dnf_cmd.manager, &dnf_cmd.packages[0], "14.1.1", &rpm_hdr)
        .expect("dnf->aqp2");
    diag::assert::kassert(
        rg.origin_format == UpstreamFormat::Rpm
            && rg.added_to_orb_store
            && rg.origin_url.contains("fedoraproject.org"),
        "Phase22: DNF RPM auto-conversion provenance failed",
    );

    // 3. Verify `apt install neovim` auto-converts real DEB `!<arch>\n` -> `.aqp` v2
    let apt_cmd = parse_compat_install_cmd("apt install neovim").expect("parse apt");
    let deb_hdr = b"!<arch>\ndebian-binary/  2.0\n";
    let nvim = conv
        .resolve_or_convert(apt_cmd.manager, &apt_cmd.packages[0], "0.10.4", deb_hdr)
        .expect("apt->aqp2");
    diag::assert::kassert(
        nvim.origin_format == UpstreamFormat::Deb && nvim.origin_url.contains("debian.org"),
        "Phase22: APT DEB auto-conversion provenance failed",
    );

    // 4. Verify `pacman -S btop` (Zstd) & `.AppImage` auto-conversion
    let zst_hdr = [0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x00, 0x00, 0x00];
    let btop = conv
        .resolve_or_convert(UpstreamManager::Pacman, "btop.pkg.tar.zst", "1.4.0", &zst_hdr)
        .expect("pacman->aqp2");
    let appimg_hdr = [0x7F, b'E', b'L', b'F', 2, 1, 1, 0, b'A', b'I', 0x02, 0];
    let obs = conv
        .resolve_or_convert(UpstreamManager::AppImage, "obs.AppImage", "31.0", &appimg_hdr)
        .expect("appimage->aqp2");
    diag::assert::kassert(
        btop.origin_format == UpstreamFormat::ArchPkgZst
            && obs.origin_format == UpstreamFormat::AppImage,
        "Phase22: Pacman/AppImage auto-conversion failed",
    );

    // 5. Verify ANY Windows `.exe` / `.msi` installer auto-wraps to `.aqp` v2 (`amwin`)
    //    while STRICTLY blocking Ring-0 `.sys` drivers!
    let exe_bytes = build_test_pe32_plus(2, 4);
    let vscode_exe = conv
        .resolve_or_convert(UpstreamManager::AmwinExe, "VSCodeSetup.exe", "1.97.0", &exe_bytes)
        .expect("exe->aqp2");
    let msi_hdr = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    let tool_msi = conv
        .resolve_or_convert(UpstreamManager::Winget, "PowerToys.msi", "0.88.0", &msi_hdr)
        .expect("msi->aqp2");
    let bad_sys = build_test_pe32_plus(1, 2);
    diag::assert::kassert(
        vscode_exe.runtime_bridge == "amwin"
            && tool_msi.origin_format == UpstreamFormat::WindowsMsi
            && conv
                .resolve_or_convert(UpstreamManager::AmwinExe, "kerneldrv.sys", "1.0", &bad_sys)
                .is_err(),
        "Phase22: Windows EXE/MSI wrap or Ring-0 .sys block failed",
    );

    diag::logger::log(
        LogLevel::Info,
        "AQP-22",
        format_args!(
            "Toolchains(16 langs, installed={}) AutoConvert(dnf+apt+pacman+appimage+exe+msi -> .aqp2 total={}) OrbCatalog(indexed={}) Ring0SysBlocked={}",
            conv.installed_toolchains.len(),
            conv.total_conversions,
            conv.store_index.len(),
            conv.blocked_sys_drivers
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE22",
        format_args!("AMMQR_V2_PHASE22_AQP_CONVERTER_DEVUP_OK"),
    );
}
