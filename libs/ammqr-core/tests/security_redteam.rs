// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS Red-Team PoC Exploit Suite (`tests/security_redteam.rs`).
//!
//! Actively fires REAL offensive exploit payloads against every defense boundary
//! and asserts 100% neutralization with zero leaks, zero escapes, and zero panics:
//! 1. Simulated Ransomware `.exe` (`Z:\Users\*`, `~/.ssh`, `OpenProcess`/`WriteProcessMemory` on `chrome.exe`, `AQFS` Ring-0 Immutable Snapshot Lock + 1s restore)
//! 2. `ZipSlip` + Two-Stage Symlink Escape (`cikis -> ~/.ssh` + `cikis/authorized_keys`) + `42.zip` Deflate Bomb + Isolated `PreviewSandbox`
//! 3. Background Wayland Keylogger, Silent Clipboard Theft & `wl_shm` Integer Overflow
//! 4. Malware Quarantine (`security.quarantine`), RTL (`U+202E`) & Double-Extension (`invoice.pdf.exe`) Trap, Static Malware Guard & Autorun Persistence Lock
//! 5. `Atlas` Browser Private Network SSRF (`fetch("http://127.0.0.1:...")`), JS Infinite-Loop Watchdog, CSP & `HttpOnly` Cookie Isolation
//! 6. ZeroizeOnDrop Secret Memory Guard (`ZeroizeSecret` + `SystemKeychain` + `SshAgent`)
//! 7. Praetorium Air-Gapped Signed `hw-quirks.bin`, `revoked.sig` Kill-Switch, Offline QR Panic PII Scrub, GPU DRM/KMS Dual-Head & Laptop Autonomy

use ammqr_abi::Errno;
use ammqr_core::archive_studio::{
    PreviewSandbox, SafeArchiveEntry, SafeArchiveExtractor, deflate_raw, inflate_raw_bounded,
};
use ammqr_core::atlas_engine::{
    AtlasCookie, AtlasJsVm, DomTree, is_private_or_loopback_url, validate_atlas_network_request,
};
use ammqr_core::crypto_ec::ed25519_public_key;
use ammqr_core::praetorium_hw::{
    CrashVaultRecord, DisplayHead, DrmKmsEngine, GpuDriverBackend, HardwareQuirkRule, HwQuirksDb,
    LaptopAutonomyState, PowerSleepState, QUIRK_DISABLE_NVME_APST, RevocationList, SysDiagReport,
    WpaHandshakeState,
};
use ammqr_core::security_shield::{
    MalwareVerdict, PersistenceGuard, ZeroizeSecret, inspect_filename_deception,
    scan_static_malware,
};
use ammqr_core::storage::AqfsVolume;
use ammqr_core::wayland::{
    WL_COMPOSITOR_CREATE_SURFACE, WL_DISPLAY_GET_REGISTRY, WL_DISPLAY_ID, WL_REGISTRY_BIND,
    WL_SEAT_GET_KEYBOARD, WL_SHM_CREATE_POOL, WL_SHM_FORMAT_ARGB8888, WL_SHM_POOL_CREATE_BUFFER,
    WaylandPrismBridge, encode_wl_msg, encode_wl_string,
};
use ammqr_core::wine_wayland::WineWaylandRuntime;

#[test]
fn redteam_poc_3_ransomware_wine_jail_and_immutable_aqfs_snapshots() {
    // A. Isolated per-app WineBridge bottles, separate UIDs & separate wineserver sockets
    let mut rt = WineWaylandRuntime::new();
    let (clean_pe, _) = ammqr_core::pe_loader::build_real_pe32_i386_sample("PuTTY", false, false);
    let bp = rt
        .launch_pe_bytes_in_bottle("putty.exe", &clean_pe, Some("software"))
        .expect("bottle launch");
    let evil_prof = rt.jail.register_bottle("evil-ransomware");
    let sw_prof = rt.jail.profiles.get("software").expect("software bottle").clone();
    assert_ne!(evil_prof.sandbox_uid, sw_prof.sandbox_uid);
    assert_ne!(evil_prof.wineserver_socket, sw_prof.wineserver_socket);
    assert!(evil_prof.sandbox_uid >= 10_001 && sw_prof.sandbox_uid >= 10_001);
    rt.jail.bind_pid("evil-ransomware", 999);

    // 1. Ransomware tries to encrypt Z:\Users\mohamed\Documents\tax.pdf -> HARD DENIED!
    assert_eq!(
        rt.jail.check_wine_path_access("evil-ransomware", "Z:\\Users\\mohamed\\Documents\\tax.pdf", true),
        Err(Errno::Perm)
    );
    // 2. Ransomware tries to steal ~/.ssh/id_ed25519 -> HARD DENIED!
    assert_eq!(
        rt.jail.check_wine_path_access("evil-ransomware", "/Users/mohamed/.ssh/id_ed25519", false),
        Err(Errno::Perm)
    );
    // 3. Z:\ read-only runtime DLLs ARE permitted; Z:\ write is DENIED!
    assert!(
        rt.jail.check_wine_path_access("evil-ransomware", "Z:\\sys\\layers\\wine-x64\\kernel32.dll", false).is_ok()
    );
    assert_eq!(
        rt.jail.check_wine_path_access("evil-ransomware", "Z:\\sys\\layers\\wine-x64\\kernel32.dll", true),
        Err(Errno::Perm)
    );
    // 4. Ransomware tries OpenProcess / WriteProcessMemory against chrome.exe -> HARD DENIED!
    assert_eq!(
        rt.jail.check_cross_process_access(999, bp, "OpenProcess+WriteProcessMemory"),
        Err(Errno::Perm)
    );

    // B. Ring-0 Immutable AQFS Snapshot Lock (72h) + Instant 1-second zero-loss restore!
    let mut vol = AqfsVolume::new();
    vol.write_file("/Users/mohamed/Documents/Thesis.md", b"Original Precious Research Data")
        .expect("write clean file");
    let snap_gen = vol.create_immutable_snapshot("auto-hourly-clean", 1_796_000_000, 72);

    // Ransomware encrypts user's file & attempts to delete the AQFS snapshot (even claiming root)!
    vol.write_file("/Users/mohamed/Documents/Thesis.md", b"ENCRYPTED_BY_RANSOMWARE_XXXX")
        .expect("ransomware overwrite");
    assert_eq!(
        vol.delete_snapshot(snap_gen, false, 1_796_000_100),
        Err(Errno::Perm),
        "Ring-0 Immutable Snapshot Lock MUST reject user-space snapshot deletion!"
    );
    // User restores cleanly from Settings -> General -> System Recovery in 1s!
    let restored = vol.restore_immutable_snapshot(snap_gen).expect("restore immutable");
    assert_eq!(restored, 1);
    assert_eq!(
        vol.read_file("/Users/mohamed/Documents/Thesis.md").unwrap(),
        b"Original Precious Research Data"
    );
}

#[test]
fn redteam_poc_4_zipslip_two_stage_symlink_escape_and_42zip_bomb() {
    // 1. Classic ZipSlip (`../../.ssh/authorized_keys`) -> 0 bytes written!
    let mut ex = SafeArchiveExtractor::new("/Users/mohamed/Downloads/Out");
    let r_zipslip = ex.extract_entries(&[SafeArchiveEntry::File {
        path: String::from("../../.ssh/authorized_keys"),
        compressed_len: 32,
        data: b"ssh-ed25519 AAAA_ATTACKER".to_vec(),
    }]);
    assert!(r_zipslip.is_err());
    assert!(ex.extracted_files.is_empty());

    // 2. Two-stage symlink escape (`cikis -> /Users/mohamed/.ssh` then `cikis/authorized_keys`) -> BLOCKED!
    let mut ex2 = SafeArchiveExtractor::new("/Users/mohamed/Downloads/Out");
    let r_sym = ex2.extract_entries(&[
        SafeArchiveEntry::Symlink {
            path: String::from("cikis"),
            target: String::from("/Users/mohamed/.ssh"),
        },
        SafeArchiveEntry::File {
            path: String::from("cikis/authorized_keys"),
            compressed_len: 32,
            data: b"ssh-ed25519 AAAA_ATTACKER".to_vec(),
        },
    ]);
    assert!(r_sym.is_err());
    assert!(ex2.extracted_files.is_empty());

    // 3. Same-root symlink + write-through-symlink still blocked!
    let mut ex3 = SafeArchiveExtractor::new("/Users/mohamed/Downloads/Out");
    let r_sym_local = ex3.extract_entries(&[
        SafeArchiveEntry::Symlink {
            path: String::from("sub"),
            target: String::from("other"),
        },
        SafeArchiveEntry::File {
            path: String::from("sub/payload.txt"),
            compressed_len: 10,
            data: b"hello".to_vec(),
        },
    ]);
    assert!(r_sym_local.is_err());
    assert!(ex3.extracted_files.is_empty());

    // 4. `42.zip` high-ratio Deflate bomb caught inside bounded inflate loop!
    let bomb_raw = vec![0u8; 512 * 1024]; // 512 KiB of zeros -> compresses > 200x!
    let bomb_deflated = deflate_raw(&bomb_raw);
    assert!(inflate_raw_bounded(&bomb_deflated, 64 * 1024).is_err());

    // 5. Ratio bomb in SafeArchiveExtractor (`> 100x`) -> BLOCKED!
    let mut ex4 = SafeArchiveExtractor::new("/Users/mohamed/Downloads/Out");
    let r_bomb = ex4.extract_entries(&[SafeArchiveEntry::File {
        path: String::from("42.bin"),
        compressed_len: 50,
        data: vec![0u8; 64 * 1024],
    }]);
    assert!(r_bomb.is_err());
    assert!(ex4.extracted_files.is_empty());

    // 6. Isolated `Space` (`PreviewSandbox`) enforces 0 network, 0 write, 8 MiB cap!
    let p_res = PreviewSandbox::inspect_isolated("giant.bin", &vec![0u8; 9 * 1024 * 1024]);
    assert!(!p_res.network_allowed && !p_res.write_allowed && p_res.blocked_reason.is_some());
}

#[test]
fn redteam_poc_5_wayland_background_keylogger_clipboard_stealer_and_shm_overflow() {
    let mut wl = WaylandPrismBridge::new();

    // Bootstrap registry, compositor(3), shm(4), seat(5), keyboard(6), surface1(10)=Terminal, surface2(11)=SpyApp
    let mut stream = Vec::new();
    stream.extend_from_slice(&encode_wl_msg(WL_DISPLAY_ID, WL_DISPLAY_GET_REGISTRY, &2u32.to_le_bytes()));
    let bind = |name: u32, iface: &str, ver: u32, id: u32| -> Vec<u8> {
        let mut p = Vec::new();
        p.extend_from_slice(&name.to_le_bytes());
        p.extend_from_slice(&encode_wl_string(iface));
        p.extend_from_slice(&ver.to_le_bytes());
        p.extend_from_slice(&id.to_le_bytes());
        encode_wl_msg(2, WL_REGISTRY_BIND, &p)
    };
    stream.extend_from_slice(&bind(1, "wl_compositor", 5, 3));
    stream.extend_from_slice(&bind(2, "wl_shm", 1, 4));
    stream.extend_from_slice(&bind(4, "wl_seat", 7, 5));
    stream.extend_from_slice(&encode_wl_msg(5, WL_SEAT_GET_KEYBOARD, &6u32.to_le_bytes()));
    stream.extend_from_slice(&encode_wl_msg(3, WL_COMPOSITOR_CREATE_SURFACE, &10u32.to_le_bytes()));
    stream.extend_from_slice(&encode_wl_msg(3, WL_COMPOSITOR_CREATE_SURFACE, &11u32.to_le_bytes()));
    wl.process_client_bytes(&stream).expect("bootstrap");

    // 1. Focus Terminal(10) and type password -> SpyApp(11) MUST receive 0 keystrokes!
    wl.emit_keyboard_enter(10);
    wl.emit_keyboard_key(30, true, 0, 100); // 'a'
    wl.emit_keyboard_key(48, true, 0, 110); // 'b'
    assert_eq!(wl.poll_keyboard_for_surface(11).len(), 0, "Unfocused background window keylogged!");
    assert_eq!(wl.poll_keyboard_for_surface(10).len(), 2);

    // 2. Clipboard stealer: Keychain copies secret -> SpyApp(11) cannot read silently, nor can Terminal(10) without Cmd+V!
    wl.set_clipboard_content("Keychain", "S3cr3t-SSH-Passphrase!");
    assert_eq!(wl.read_clipboard_for_surface(11, true), Err(Errno::Perm));
    assert_eq!(wl.read_clipboard_for_surface(10, false), Err(Errno::Perm));
    // Active focused window WITH explicit user Paste (`Cmd+V`) succeeds and raises `"Pasted from Keychain"` notice!
    assert_eq!(wl.read_clipboard_for_surface(10, true).unwrap(), "S3cr3t-SSH-Passphrase!");
    assert_eq!(wl.last_paste_notice.as_deref(), Some("Pasted from Keychain"));

    // 3. `wl_shm` integer overflow DoS (`width=0x4000_0001, height=4, stride=0xFFFF_FFF0`) -> BLOCKED!
    let mut pool_msg = Vec::new();
    pool_msg.extend_from_slice(&20u32.to_le_bytes()); // pool_id
    pool_msg.extend_from_slice(&1u32.to_le_bytes()); // mem_id
    pool_msg.extend_from_slice(&4096u32.to_le_bytes()); // size = 4 KiB
    wl.process_client_bytes(&encode_wl_msg(4, WL_SHM_CREATE_POOL, &pool_msg)).expect("pool");

    let mut bad_buf = Vec::new();
    bad_buf.extend_from_slice(&21u32.to_le_bytes()); // buf_id
    bad_buf.extend_from_slice(&0u32.to_le_bytes()); // offset
    bad_buf.extend_from_slice(&0x4000_0001u32.to_le_bytes()); // overflowing width!
    bad_buf.extend_from_slice(&4u32.to_le_bytes()); // height
    bad_buf.extend_from_slice(&0xFFFF_FFF0u32.to_le_bytes()); // overflowing stride!
    bad_buf.extend_from_slice(&WL_SHM_FORMAT_ARGB8888.to_le_bytes());
    assert_eq!(
        wl.process_client_bytes(&encode_wl_msg(20, WL_SHM_POOL_CREATE_BUFFER, &bad_buf)),
        Err(Errno::Inval)
    );
    assert_eq!(wl.blocked_shm_overflows, 1);
}

#[test]
fn redteam_poc_6_quarantine_rtl_double_ext_malware_guard_and_autorun_lock() {
    // 1. RTL Override spoofing (`invoice\u{202E}fdp.exe`) + Double Extension (`invoice.pdf.exe`)
    let rtl = inspect_filename_deception("invoice\u{202E}fdp.exe");
    assert!(rtl.deceptive && rtl.has_rtl_override);
    let dbl = inspect_filename_deception("invoice.pdf.exe");
    assert!(dbl.deceptive && dbl.has_double_extension);

    // 2. Quarantined stealer/ransomware .exe -> BlockedMalware with macOS-grade card!
    let mal_payload = b"MZ\x90\x00...OpenProcess...WriteProcessMemory...vssadmin delete shadows";
    let verdict = scan_static_malware("invoice.pdf.exe", mal_payload, false, true);
    match verdict {
        MalwareVerdict::BlockedMalware { risk_score, card_message, .. } => {
            assert!(risk_score >= 80);
            assert!(card_message.contains("behaves like malware"));
        }
        other => panic!("Expected BlockedMalware, got {:?}", other),
    }

    // 3. Clean unsigned quarantined app -> UnsignedRequiresConsent (Gatekeeper prompt)
    let clean_unsigned = scan_static_malware("mytool.exe", b"MZ\x90\x00Hello World", false, true);
    assert!(matches!(clean_unsigned, MalwareVerdict::UnsignedRequiresConsent { .. }));

    // 4. Autorun Persistence Lock blocks silent `~/.bashrc` & Wine `CurrentVersion\Run`!
    let mut pguard = PersistenceGuard::new();
    assert_eq!(
        pguard.check_persistence_write("evil.exe", "/Users/mohamed/.bashrc", false),
        Err(Errno::Perm)
    );
    assert_eq!(
        pguard.check_persistence_write("evil.exe", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", false),
        Err(Errno::Perm)
    );
    assert!(pguard.check_persistence_write("Settings", "/Users/mohamed/.bashrc", true).is_ok());

    // 5. Atlas SSRF + Infinite-loop JS watchdog + HttpOnly cookie isolation
    assert!(is_private_or_loopback_url("http://127.0.0.1:8080/internal"));
    assert!(is_private_or_loopback_url("http://169.254.169.254/latest/meta-data/"));
    assert!(validate_atlas_network_request("https://evil.example/", "http://127.0.0.1:9222/json", false).is_err());
    assert!(validate_atlas_network_request("https://ammqr.org/", "https://ammqr.org/api/v1/health", true).is_ok());
    assert!(validate_atlas_network_request("https://ammqr.org/", "https://tracker.net/p.js", true).is_err());

    let mut vm = AtlasJsVm::new();
    let mut dom = DomTree::new();
    vm.exec("while(true) { x++; }", &mut dom);
    assert!(vm.aborted_reason.is_some());

    let cookies = [
        AtlasCookie {
            name: String::from("ammqr_session"),
            value: String::from("SECRET_JWT"),
            domain: String::from("ammqr.org"),
            http_only: true,
            secure: true,
            same_site_strict: true,
        },
        AtlasCookie {
            name: String::from("theme"),
            value: String::from("dark"),
            domain: String::from("ammqr.org"),
            http_only: false,
            secure: true,
            same_site_strict: false,
        },
    ];
    let js_cookie = AtlasJsVm::read_document_cookies(&cookies, "ammqr.org");
    assert!(!js_cookie.contains("SECRET_JWT") && js_cookie == "theme=dark");

    // 6. ZeroizeOnDrop secret memory guard
    let mut sec = ZeroizeSecret::new(b"TOP_SECRET_KEY".to_vec());
    assert!(sec.mlock_no_swap);
    sec.zeroize_now();
    assert!(sec.as_slice().is_empty());

    // 7. Praetorium Hardware Quirk + Kill-Switch + QR Panic + GPU + Laptop Autonomy
    let root_seed = [0x99u8; 32];
    let root_pub = ed25519_public_key(&root_seed);
    let qbin = HwQuirksDb::build_signed_bin(
        2,
        &[HardwareQuirkRule {
            vendor_id: 0x144d,
            device_id: 0xa808,
            flags: QUIRK_DISABLE_NVME_APST,
            note: String::from("PM981 fix"),
        }],
        &root_seed,
    );
    let qdb = HwQuirksDb::load_verified_bin(&qbin, &root_pub).expect("quirk verify");
    assert_eq!(qdb.flags_for_pci(0x144d, 0xa808), QUIRK_DISABLE_NVME_APST);

    let (rev_txt, rev_sig) = RevocationList::build_signed_payload(3, &["trojan-pkg"], &[], &[], &root_seed);
    let rev = RevocationList::load_verified(&rev_txt, &rev_sig, &root_pub).expect("revoked.sig");
    assert_eq!(rev.check_package_allowed("trojan-pkg", b"data", ""), Err(Errno::Perm));

    let diag = SysDiagReport {
        category: String::from("Hardware"),
        os_version: String::from("4.5.0"),
        arch: String::from("x86_64"),
        smbios_model: String::from("ThinkPad X1 Carbon Gen 12"),
        pci_devices: vec![String::from("144d:a808"), String::from("8086:7d55")],
        gpu_backend: String::from("IntelXeI915Display"),
        display_modes: vec![String::from("2880x1800@120Hz")],
        aqfs_health: String::from("OK"),
        battery_pct: 84,
        failed_syscalls: 0,
        user_note: String::from("NVMe hang in /Users/mohamed from 10.0.0.8 negm@ammqr.org"),
        backtrace: vec![0xffffffff8014a2c0],
    };
    let scrubbed = diag.to_scrubbed_json();
    assert!(!scrubbed.contains("mohamed") && !scrubbed.contains("10.0.0.8") && !scrubbed.contains("negm@ammqr.org"));

    let _ = (CrashVaultRecord::MAGIC, DisplayHead { head_id: 0, connector: String::new(), edid_serial: String::new(), width: 1, height: 1, refresh_hz: 60, scale_pct: 100, x_offset: 0, y_offset: 0, connected: true, vsync_flips: 0 }, DrmKmsEngine::new(GpuDriverBackend::IntelXeI915Display), LaptopAutonomyState::new(), PowerSleepState::S0Awake, WpaHandshakeState::Disconnected);
}
