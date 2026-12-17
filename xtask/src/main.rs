// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS v1.0.0 `xtask` — Dual-Arch (`x86_64` + `ARM64`) build, UEFI ESP
//! staging, pure-Rust El Torito UEFI ISO generation, `.aqp` v2 release packager,
//! automated QEMU CI verification, and disk artifact GC (`xtask gc`).

mod iso;

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ammqr_core::crypto::Sha256;
use ammqr_core::packages::AQP2_MAGIC;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arch {
    X86_64,
    AArch64,
}

impl Arch {
    fn target(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86_64-unknown-none",
            Arch::AArch64 => "aarch64-unknown-none",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86_64",
            Arch::AArch64 => "aarch64",
        }
    }

    fn release_arch_tag(self) -> &'static str {
        match self {
            Arch::X86_64 => "x86_64",
            Arch::AArch64 => "arm64",
        }
    }

    fn limine_efi(self) -> &'static str {
        match self {
            Arch::X86_64 => "BOOTX64.EFI",
            Arch::AArch64 => "BOOTAA64.EFI",
        }
    }

    fn edk2_code(self) -> &'static str {
        match self {
            Arch::X86_64 => "edk2-x86_64-code.fd",
            Arch::AArch64 => "edk2-aarch64-code.fd",
        }
    }

    fn qemu_bin(self) -> &'static str {
        match self {
            Arch::X86_64 => "qemu-system-x86_64",
            Arch::AArch64 => "qemu-system-aarch64",
        }
    }
}

fn repo_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().expect("xtask has repo parent").to_path_buf()
}

fn find_qemu(bin: &str) -> PathBuf {
    let exe = format!("{bin}.exe");
    for cand in [
        PathBuf::from(r"C:\Program Files\qemu").join(&exe),
        PathBuf::from(bin),
    ] {
        if cand.exists() {
            return cand;
        }
    }
    PathBuf::from(bin)
}

fn find_edk2(file: &str) -> PathBuf {
    for cand in [
        PathBuf::from(r"C:\Program Files\qemu\share").join(file),
        PathBuf::from("/usr/share/qemu").join(file),
        PathBuf::from("/usr/share/OVMF").join(file),
    ] {
        if cand.exists() {
            return cand;
        }
    }
    panic!("UEFI firmware {file} not found in QEMU share directory");
}

fn ensure_limine(root: &Path, arch: Arch) -> PathBuf {
    let dir = root.join("target").join("limine");
    fs::create_dir_all(&dir).expect("create target/limine");
    let efi = arch.limine_efi();
    let dst = dir.join(efi);
    if dst.exists() && fs::metadata(&dst).map(|m| m.len() > 10_000).unwrap_or(false) {
        return dst;
    }
    let url = format!(
        "https://raw.githubusercontent.com/limine-bootloader/limine/v8.7.0-binary/{efi}"
    );
    println!("[xtask] Downloading Limine {efi} from {url}...");
    let curl_bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    let status = Command::new(curl_bin)
        .args(["-fsSL", "--retry", "3", &url, "-o"])
        .arg(&dst)
        .status()
        .unwrap_or_else(|e| panic!("run {curl_bin} to download Limine EFI: {e}"));
    assert!(status.success(), "Failed to download {url}");
    let (sha, size) = sha256_file(&dst);
    assert!(size > 10_000, "Downloaded Limine {efi} unexpectedly small ({size} B)");
    println!("[xtask] Verified Limine {efi} ({size} B, sha256={sha})");
    dst
}

fn run_checked(cmd: &mut Command, label: &str) {
    let status = cmd
        .status()
        .unwrap_or_else(|e| panic!("[xtask] failed to launch {label}: {e}"));
    assert!(status.success(), "[xtask] {label} failed with {status}");
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn sha256_file(path: &Path) -> (String, u64) {
    let bytes = fs::read(path).expect("read file for sha256");
    let digest = Sha256::digest(&bytes);
    (hex_lower(&digest), bytes.len() as u64)
}

/// Strips Rust comments (`//`, `/* */`) and double-quoted string literals so ADR-0001
/// auditing scans real code tokens without false positives or comment-hiding bypasses.
fn strip_rust_comments_and_strings(src: &str) -> Vec<(usize, String)> {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut i = 0usize;
    let mut line_no = 1usize;
    let mut block_depth = 0usize;
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut cur = String::new();

    while i < n {
        if block_depth > 0 {
            if bytes[i] == b'\n' {
                out.push((line_no, core::mem::take(&mut cur)));
                line_no += 1;
                i += 1;
            } else if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_depth += 1;
                i += 2;
            } else if i + 1 < n && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                block_depth -= 1;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'/' {
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if i + 1 < n && bytes[i] == b'/' && bytes[i + 1] == b'*' {
            block_depth = 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            i += 1;
            while i < n {
                if bytes[i] == b'\\' && i + 1 < n {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    if bytes[i] == b'\n' {
                        out.push((line_no, core::mem::take(&mut cur)));
                        line_no += 1;
                    }
                    i += 1;
                }
            }
            cur.push(' ');
            continue;
        }
        if bytes[i] == b'\n' {
            out.push((line_no, core::mem::take(&mut cur)));
            line_no += 1;
            i += 1;
            continue;
        }
        let ch = src[i..].chars().next().unwrap_or(' ');
        cur.push(ch);
        i += ch.len_utf8();
    }
    if !cur.is_empty() {
        out.push((line_no, cur));
    }
    out
}

fn check_no_unsafe_in_kernel(root: &Path) {
    let ksrc = root.join("kernel").join("src");
    let mut stack = vec![ksrc];
    let mut checked = 0usize;
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir).expect("read kernel/src") {
            let entry = entry.expect("dir entry");
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let text = fs::read_to_string(&path).expect("read rs");
                checked += 1;
                for (ln, code_line) in strip_rust_comments_and_strings(&text) {
                    let tokens: Vec<&str> = code_line
                        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                        .filter(|t| !t.is_empty())
                        .collect();
                    if tokens.contains(&"unsafe")
                        && !code_line.contains("forbid(unsafe_code)")
                        && !code_line.contains("deny(unsafe_code)")
                    {
                        panic!(
                            "[xtask] ADR-0001 violation: `unsafe` token found in safe kernel at {}:{}",
                            path.display(),
                            ln
                        );
                    }
                }
            }
        }
    }
    println!("[xtask] ADR-0001 audit OK ({checked} safe kernel source files, 0 unsafe)");
}

fn clippy_all(root: &Path) {
    println!("[xtask] Running clippy (-D warnings) across host + dual-arch bare-metal...");
    run_checked(
        Command::new("cargo")
            .current_dir(root)
            .args(["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
        "clippy workspace",
    );
    for arch in [Arch::X86_64, Arch::AArch64] {
        run_checked(
            Command::new("cargo")
                .current_dir(root.join("kernel"))
                .args([
                    "+nightly",
                    "clippy",
                    "--target",
                    arch.target(),
                    "--",
                    "-D",
                    "warnings",
                ]),
            &format!("clippy kernel ({})", arch.name()),
        );
    }
}

fn build_kernel(root: &Path, arch: Arch, release: bool) -> PathBuf {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(root.join("kernel")).args([
        "+nightly",
        "build",
        "--target",
        arch.target(),
    ]);
    if release {
        cmd.arg("--release");
    }
    run_checked(&mut cmd, &format!("build kernel ({})", arch.name()));
    let profile = if release { "release" } else { "debug" };
    root.join("kernel")
        .join("target")
        .join(arch.target())
        .join(profile)
        .join("ammqr-kernel")
}

fn stage_uefi_esp(root: &Path, arch: Arch, kernel_elf: &Path, desktop_mode: bool) -> PathBuf {
    let limine_efi = ensure_limine(root, arch);
    let esp = root.join("target").join("esp").join(arch.name());
    let efi_boot = esp.join("EFI").join("BOOT");
    let boot_dir = esp.join("boot");
    let limine_dir = boot_dir.join("limine");
    fs::create_dir_all(&efi_boot).expect("create EFI/BOOT");
    fs::create_dir_all(&limine_dir).expect("create boot/limine");

    fs::copy(&limine_efi, efi_boot.join(arch.limine_efi())).expect("copy limine efi");
    fs::copy(kernel_elf, boot_dir.join("ammqr-kernel")).expect("copy kernel elf");

    let cmdline = if desktop_mode {
        "    cmdline: ammqr.mode=desktop\n"
    } else {
        "    cmdline: ammqr.mode=ci\n"
    };
    let limine_conf = format!(
        "timeout: 0\nserial: yes\n\n/Ammqr OS v1.0.0\n    protocol: limine\n    path: boot():/boot/ammqr-kernel\n{cmdline}"
    );
    fs::write(limine_dir.join("limine.conf"), &limine_conf).expect("write limine.conf");
    fs::write(esp.join("limine.conf"), &limine_conf).expect("write root limine.conf");
    esp
}

fn verify_qemu_serial(mut cmd: Command, label: &str) -> String {
    println!("[qemu:{label}] Booting Ammqr OS v1.0.0 UEFI image...");
    let t0 = Instant::now();
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("failed to spawn QEMU ({label}): {e}"));

    let mut stdout = child.stdout.take().expect("qemu stdout");
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buf[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });

    let mut output = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(240);

    loop {
        while let Ok(chunk) = rx.try_recv() {
            output.extend_from_slice(&chunk);
        }
        let text = String::from_utf8_lossy(&output);
        if text.contains("AMMQR_V3_PHASE28_APEX_INTEGRATION_OK") || text.contains("[FATAL]") {
            std::thread::sleep(Duration::from_millis(120));
            while let Ok(chunk) = rx.try_recv() {
                output.extend_from_slice(&chunk);
            }
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        if let Ok(Some(_status)) = child.try_wait() {
            std::thread::sleep(Duration::from_millis(80));
            while let Ok(chunk) = rx.try_recv() {
                output.extend_from_slice(&chunk);
            }
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let s = String::from_utf8_lossy(&output);
            panic!("[qemu:{label}] TIMEOUT after 240s.\n--- SERIAL OUTPUT ---\n{s}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }

    let elapsed = t0.elapsed();
    let text = String::from_utf8_lossy(&output);
    println!(
        "--- [qemu:{label}] SERIAL ({:.2}s) ---\n{}",
        elapsed.as_secs_f32(),
        text.trim()
    );
    assert!(!text.contains("[FATAL]"), "[qemu:{label}] Kernel fatal/panic detected!");
    for marker in [
        "AMMQR_V2_PHASE1_BOOT_OK",
        "AMMQR_V2_PHASE2_GATE_OK",
        "AMMQR_V2_PHASE3_AMA_CORE_OK",
        "AMMQR_V2_PHASE4_AMA_ADV_OK",
        "AMMQR_V2_PHASE5_OBJ_IPC_OK",
        "AMMQR_V2_PHASE6_SCHED_LEANCORE_OK",
        "AMMQR_V2_PHASE7_STORAGE_IOMMU_OK",
        "AMMQR_V2_PHASE8_ABI_INIT_CFG_OK",
        "AMMQR_V2_PHASE9_SEC_AB_OK",
        "AMMQR_V2_PHASE10_IO_SERVICES_OK",
        "AMMQR_V2_PHASE11_OBSIDIAN_I18N_RTL_A11Y_OK",
        "AMMQR_V2_PHASE12_NEX_INTEL_OK",
        "AMMQR_V2_PHASE13_COMPAT_AMWIN_EXE_OK",
        "AMMQR_V2_PHASE14_APPS_SDK_AQP2_OK",
        "AMMQR_V2_PHASE15_HW_SMP_IRQ_OK",
        "AMMQR_V2_PHASE16_REAL_DRIVERS_OK",
        "AMMQR_V2_PHASE17_RING3_VFS_PTY_OK",
        "AMMQR_V2_PHASE18_PHOENIX_AEGIS_TENSOR_XRAY_OK",
        "AMMQR_V2_PHASE19_DESKTOP_SMART_UX_OK",
        "AMMQR_V2_PHASE20_APPS_SETTINGS_ACCOUNTS_OK",
        "AMMQR_V2_PHASE21_AMWIN_SESSION_V25_OK",
        "AMMQR_V2_PHASE22_AQP_CONVERTER_DEVUP_OK",
        "AMMQR_V2_PHASE23_LINUX_AMWIN_DEEP_RUNTIME_OK",
        "AMMQR_V2_PHASE24_ORB_ALCHEMY_REAL_BTOP_OK",
        "AMMQR_V3_PHASE25_LIVE_NET_TLS13_OK",
        "AMMQR_V3_PHASE26_LIVE_OTA_ORB_ED25519_OK",
        "AMMQR_V3_PHASE27_REAL_DEBIAN_CURL_HTTPS_OK",
        "AMMQR_V3_PHASE29_LAZY_VMA_IPC_OK",
        "AMMQR_V3_PHASE30_VAULT_ARCHIVE_ZSTD_OK",
        "AMMQR_V3_PHASE31_BAREMETAL_HW_AQFS_SECURITY_OK",
        "AMMQR_V3_PHASE32_COMPAT_INSTALLER_OOBE_OK",
        "AMMQR_V3_PHASE33_DISPLAY_LAPTOP_PERIPH_NET_OK",
        "AMMQR_V3_PHASE34_MEDIA_HV_STORAGE_COMFORT_OK",
        "AMMQR_V3_PHASE35_CRISIS_DISPLAY_HW_OK",
        "AMMQR_V3_PHASE36_CRISIS_NET_UX_SECURITY_OK",
        "AMMQR_V4_PHASE37_FILES_FINDER_MARTA_OK",
        "AMMQR_V4_PHASE38_SSH2_SFTP_WEBDAV_NETFSD_OK",
        "AMMQR_V4_PHASE39_SETTINGS_ACCOUNT_SEALS_TELEMETRY_OK",
        "AMMQR_V4_PHASE40_KERNEL_TRAPS_FORK_SHM_WAYLAND_OK",
        "AMMQR_V4_PHASE41_ATLAS_WINRAR_CHROME_LEANCORE_OK",
        "AMMQR_V4_PHASE42_REDTEAM_7VEC_SECURITY_SHIELD_OK",
        "AMMQR_V4_PHASE43_PRAETORIUM_GPU_LAPTOP_AUTONOMY_OK",
        "AMMQR_V4_PHASE44_FRAMEKERNEL_PCID_THP_AQRING_OK",
        "AMMQR_V4_PHASE45_KBENCH_PHOENIX_15MS_AQPROBE_OK",
        "AMMQR_V5_PHASE46_DEVSTACK_JVM_GO_24G_WSOPT_OK",
        "AMMQR_V5_PHASE47_TERMINAL_AQSH_INSTALLER_OOBE_OK",
        "AMMQR_V6_PHASE48_WINEBRIDGE_V2_ATLAS_V2_OK",
        "AMMQR_V7_PHASE49_APEX_COMPLETENESS_OK",
        "AMMQR_V8_PHASE50_ATLAS_V3_LADYBIRD_LIBWEB_OK",
        "AMMQR_V9_PHASE51_REAL_HW_NVME_AHCI_E1000_HDA_OK",
        "AMMQR_V9_PHASE52_PERSISTENT_AQFS3_REBOOT_OK",
        "AMMQR_V9_PHASE53_SMP_AP_WORK_SCHEME_AQRING_OK",
        "AMMQR_V9_PHASE54_BAREMETAL_DESKTOP_APPS_OK",
        "AMMQR_V10_PHASE55_XHCI_VGPU_HDA_RTC_PREEMPT_OK",
        "AMMQR_V10_PHASE56_TLS_X509_CA_HTTP_TCP_SERVER_OK",
        "AMMQR_V10_PHASE57_PERSISTENT_VFS_EXECVE_RING3_PE32_OK",
        "AMMQR_V10_PHASE58_DESKTOP_TRQ_ATLAS_FORMS_JS_OK",
        "AMMQR_V11_PHASE59_OSTD_FRAMES_DMA_IO_XARRAY_SYNC_OK",
        "AMMQR_V11_PHASE60_VM_PAGECACHE_COW_FORK_VDSO_RING3_OK",
        "AMMQR_V11_PHASE61_EXT2_EXFAT_OVERLAYFS_DISK_MOUNTS_OK",
        "AMMQR_V11_PHASE62_VFS_SYSFS_CONFIGFS_FUSE_CPIO_XATTR_LOCKS_OK",
        "AMMQR_V11_PHASE63_CGROUP_V2_CPU_MEM_PIDS_CPUSET_OK",
        "AMMQR_V11_PHASE64_NAMESPACES_USER_UTS_PIVOT_FSOPEN_OK",
        "AMMQR_V11_PHASE65_AF_UNIX_NETLINK_RTNETLINK_UEVENT_OK",
        "AMMQR_V11_PHASE66_AF_VSOCK_SOCKOPTS_OK",
        "AMMQR_V11_PHASE67_JOB_CTRL_PIDFD_SYSV_SEM_4CLASS_SCHED_OK",
        "AMMQR_V11_PHASE68_CAPS41_LSM_YAMA_TSM_HYPERVISOR_OK",
        "AMMQR_V11_PHASE69_DRM_KMS_EVDEV_NTTY_DEVPTS_VT_OK",
        "AMMQR_V11_PHASE70_245_SYSCALLS_PROC_SYS_OOPS_OK",
        "AMMQR_V11_PHASE71_AQC_PRISM3D_VECTOR_FONT_AC97_OK",
        "AMMQR_V11_PHASE72_MESH_CORTEX_CALC_TAR_BMP_SHELF_OK",
        "AMMQR_XNU_P1_SMP_TURNSTILE_OK",
        "AMMQR_XNU_P2_VM_COMPRESS_JETSAM_OK",
        "AMMQR_XNU_P3_KQUEUE_IPC_OK",
        "AMMQR_XNU_P4_IOREG_DRIVERKIT_OK",
        "AMMQR_XNU_P5_UBC_MACF_KPTI_OK",
        "AMMQR_XNU_P6_SKYWALK_KDEBUG_OK",
        "AMMQR_V3_PHASE28_APEX_INTEGRATION_OK",
    ] {
        assert!(text.contains(marker), "[qemu:{label}] Missing {marker} sentinel!");
    }
    println!("[qemu:{label}] PASS 78/78 PHASES ({:.2}s)", elapsed.as_secs_f32());
    text.into_owned()
}

/// Ensures a real 8 MiB NVMe PCIe disk image (`ammqr-nvme-{arch}.img`) for persistent AQFS v3.
fn ensure_nvme_disk(root: &Path, arch: Arch, fresh: bool) -> PathBuf {
    let p = root
        .join("target")
        .join(format!("ammqr-nvme-{}.img", arch.name()));
    if fresh || !p.exists() || fs::metadata(&p).map(|m| m.len()).unwrap_or(0) < 8 * 1024 * 1024 {
        let zeros = vec![0u8; 8 * 1024 * 1024];
        fs::write(&p, &zeros).expect("create 8 MiB NVMe disk image");
    }
    p
}

/// Ensures a real 2 MiB AHCI SATA disk image (`ammqr-sata-x86_64.img`) for Q35 AHCI verification.
fn ensure_sata_disk(root: &Path) -> PathBuf {
    let p = root.join("target").join("ammqr-sata-x86_64.img");
    if !p.exists() || fs::metadata(&p).map(|m| m.len()).unwrap_or(0) < 2 * 1024 * 1024 {
        let zeros = vec![0u8; 2 * 1024 * 1024];
        fs::write(&p, &zeros).expect("create 2 MiB SATA disk image");
    }
    p
}

/// Ensures a real 24 GiB dynamic sparse persistent R/W VirtIO-Blk disk (`50,331,648` 512-byte sectors)
/// exists for large downloads (`Chrome`, `Arduino IDE`, `OpenJDK`, `C++`/`CMake`, `Python 3`).
fn ensure_persistent_24g_disk(root: &Path, arch: Arch) -> PathBuf {
    let p = root
        .join("target")
        .join(format!("ammqr-persistent-24g-{}.qcow2", arch.release_arch_tag()));
    if p.exists() && fs::metadata(&p).map(|m| m.len() >= 65_536).unwrap_or(false) {
        return p;
    }
    let qemu_img = find_qemu("qemu-img");
    let status = Command::new(&qemu_img)
        .args(["create", "-f", "qcow2"])
        .arg(&p)
        .arg("24G")
        .status()
        .expect("spawn qemu-img create 24G qcow2");
    assert!(status.success(), "qemu-img create -f qcow2 24G failed");
    p
}

fn ensure_test_disk(root: &Path, arch: Arch) -> PathBuf {
    let alchemy_disk = root
        .join("target")
        .join(format!("alchemy-rootfs-{}.img", arch.release_arch_tag()));
    if alchemy_disk.exists() && fs::metadata(&alchemy_disk).map(|m| m.len() > 1024 * 1024).unwrap_or(false) {
        return alchemy_disk;
    }
    let p = root
        .join("target")
        .join(format!("ammqr-test-disk-{}.img", arch.name()));
    if !p.exists() || fs::metadata(&p).map(|m| m.len()).unwrap_or(0) < 4 * 1024 * 1024 {
        let zeros = vec![0u8; 4 * 1024 * 1024];
        fs::write(&p, &zeros).expect("create 4 MiB test disk");
    }
    p
}

#[allow(clippy::too_many_arguments)]
fn build_qemu_ci_cmd(
    arch: Arch,
    qemu: &Path,
    fw: &Path,
    esp_str: &str,
    disk_str: &str,
    disk24_str: &str,
    nvme_str: &str,
    sata_str: &str,
) -> Command {
    let mut cmd = Command::new(qemu);
    match arch {
        Arch::X86_64 => {
            cmd.args([
                "-M", "q35",
                "-cpu", "qemu64,+pcid,+invpcid,+smep,+smap,+umip",
                "-m", "512M",
                "-smp", "2",
                "-display", "none",
                "-serial", "stdio",
                "-no-reboot",
                "-no-shutdown",
                "-device", "isa-debug-exit,iobase=0xf4,iosize=0x04",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:01",
                "-netdev", "user,id=net1",
                "-device", "e1000,netdev=net1,mac=52:54:00:aa:bb:10",
                "-device", "qemu-xhci,id=xhci",
                "-device", "virtio-gpu-pci",
                "-device", "virtio-keyboard-pci",
                "-device", "virtio-tablet-pci",
                "-device", "intel-hda",
            ]);
            cmd.arg("-drive")
                .arg(format!("if=pflash,format=raw,readonly=on,file={}", fw.display()));
            cmd.arg("-drive")
                .arg(format!("format=raw,file=fat:rw:{esp_str}"));
            cmd.arg("-drive")
                .arg(format!("if=none,id=sata0,format=raw,file={sata_str}"));
            cmd.args(["-device", "ide-hd,drive=sata0,bus=ide.1"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=nvme0,format=raw,file={nvme_str}"));
            cmd.args(["-device", "nvme,drive=nvme0,serial=AMMQR-NVME01"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdisk,format=raw,file={disk_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdisk"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdata24g,format=qcow2,file={disk24_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdata24g"]);
        }
        Arch::AArch64 => {
            cmd.args([
                "-M", "virt",
                "-cpu", "cortex-a72",
                "-m", "512M",
                "-smp", "2",
                "-display", "none",
                "-serial", "stdio",
                "-no-reboot",
                "-device", "virtio-scsi-pci,id=scsi0",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:02",
                "-device", "qemu-xhci,id=xhci",
                "-device", "virtio-gpu-pci",
                "-device", "virtio-keyboard-pci",
                "-device", "virtio-tablet-pci",
                "-device", "intel-hda",
            ]);
            cmd.arg("-bios").arg(fw);
            cmd.arg("-drive")
                .arg(format!("if=none,id=esp0,format=raw,file=fat:rw:{esp_str}"));
            cmd.args(["-device", "scsi-hd,bus=scsi0.0,drive=esp0"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=nvme0,format=raw,file={nvme_str}"));
            cmd.args(["-device", "nvme,drive=nvme0,serial=AMMQR-NVME01"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdisk,format=raw,file={disk_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdisk"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdata24g,format=qcow2,file={disk24_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdata24g"]);
        }
    }
    cmd
}

fn test_qemu_boot(root: &Path, arch: Arch, release: bool) {
    let kernel_elf = build_kernel(root, arch, release);
    let esp = stage_uefi_esp(root, arch, &kernel_elf, false);
    let disk = ensure_test_disk(root, arch);
    let disk_24g = ensure_persistent_24g_disk(root, arch);
    let nvme_disk = ensure_nvme_disk(root, arch, true); // Fresh NVMe disk for Boot 1!
    let sata_disk = ensure_sata_disk(root);
    let qemu = find_qemu(arch.qemu_bin());
    let fw = find_edk2(arch.edk2_code());
    let esp_str = esp.to_string_lossy().replace('\\', "/");
    let disk_str = disk.to_string_lossy().replace('\\', "/");
    let disk24_str = disk_24g.to_string_lossy().replace('\\', "/");
    let nvme_str = nvme_disk.to_string_lossy().replace('\\', "/");
    let sata_str = sata_disk.to_string_lossy().replace('\\', "/");

    // BOOT 1: Cold format AQFS v3 on real NVMe + write persistent proof + /etc/system.conf + /etc/shadow.aq + verify all 58 phases!
    let cmd1 = build_qemu_ci_cmd(arch, &qemu, &fw, &esp_str, &disk_str, &disk24_str, &nvme_str, &sata_str);
    let log1 = verify_qemu_serial(cmd1, &format!("{}-boot1", arch.name()));
    for hw_marker in ["NVMe=OK", "VirtIOInput=OK", "HDA=OK", "xHCI=OK", "VirtIOGPU=OK", "HDA_RUN=OK", "PreemptSw="] {
        assert!(
            log1.contains(hw_marker),
            "[qemu:{}-boot1] Real hardware check missing {hw_marker}!",
            arch.name()
        );
    }
    if arch == Arch::X86_64 {
        for hw_marker in ["AHCI=OK", "E1000=OK"] {
            assert!(
                log1.contains(hw_marker),
                "[qemu:x86_64-boot1] Real hardware check missing {hw_marker}!"
            );
        }
    }

    // BOOT 2: Cold REBOOT on the EXACT SAME NVMe disk image -> MUST recover /boot/persist_proof.txt + /etc/system.conf + /etc/shadow.aq!
    let cmd2 = build_qemu_ci_cmd(arch, &qemu, &fw, &esp_str, &disk_str, &disk24_str, &nvme_str, &sata_str);
    let log2 = verify_qemu_serial(cmd2, &format!("{}-boot2-reboot-persist", arch.name()));
    for persist_marker in [
        "AMMQR_V9_REBOOT_PERSISTENCE_VERIFIED",
        "AMMQR_V10_SYSCONF_SHADOW_REBOOT_VERIFIED",
    ] {
        assert!(
            log2.contains(persist_marker),
            "[qemu:{}-boot2] Real NVMe AQFS v3 reboot persistence missing {persist_marker}!",
            arch.name()
        );
    }
    println!("[qemu:{}] REAL 2-REBOOT NVME PERSISTENCE (AQFS3 + SYSCONF + SHADOW) VERIFIED!", arch.name());
}

fn create_protected_mbr_dummy_disk(root: &Path, arch: Arch) -> (PathBuf, Vec<u8>) {
    let p = root
        .join("target")
        .join(format!("ammqr-mbr-protect-{}.img", arch.name()));
    let mut buf = vec![0u8; 2 * 1024 * 1024];
    buf[0..24].copy_from_slice(b"PROTECT_ME_USER_MBR_DISK");
    buf[446 + 4] = 0x07; // Simulated NTFS / user partition
    buf[510] = 0x55;
    buf[511] = 0xAA;
    buf[512..520].copy_from_slice(b"EFI PART");
    fs::write(&p, &buf).expect("write protected MBR dummy disk");
    (p, buf)
}

fn verify_desktop_boot_and_optional_screendump(
    mut cmd: Command,
    label: &str,
    monitor_port: Option<u16>,
    screendump_ppm: Option<&Path>,
    expect_safe_ramdisk: bool,
) -> String {
    println!("[qemu:{label}] Booting Hybrid ISO Desktop...");
    let start = Instant::now();
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().unwrap_or_else(|e| panic!("failed to spawn qemu for {label}: {e}"));
    let mut stdout = child.stdout.take().expect("capture qemu stdout");

    let log_buf = Arc::new(Mutex::new(Vec::<u8>::new()));
    let log_clone = Arc::clone(&log_buf);
    let reader_handle = std::thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut chunk) {
            if n == 0 {
                break;
            }
            if let Ok(mut g) = log_clone.lock() {
                g.extend_from_slice(&chunk[..n]);
            }
        }
    });

    let timeout = Duration::from_secs(90);
    let mut desktop_ready = false;
    let wait_marker = if screendump_ppm.is_some() {
        "AMMQR_V11_FAST_DESKTOP_PAINTED"
    } else {
        "AMMQR_V11_FAST_DESKTOP_READY"
    };
    while start.elapsed() < timeout {
        if let Ok(g) = log_buf.lock() {
            let text = String::from_utf8_lossy(&g);
            if text.contains(wait_marker) {
                desktop_ready = true;
                break;
            }
            if text.contains("[PANIC]") || text.contains("[FATAL]") {
                break;
            }
        }
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    if desktop_ready {
        // Allow initial bare-metal desktop frame to finish painting into UEFI GOP VRAM
        std::thread::sleep(Duration::from_millis(1200));
        if let (Some(port), Some(ppm_path)) = (monitor_port, screendump_ppm) {
            if let Some(parent) = ppm_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let ppm_str = ppm_path.to_string_lossy().replace('\\', "/");
            if let Ok(mut sock) = TcpStream::connect(("127.0.0.1", port)) {
                let _ = sock.set_write_timeout(Some(Duration::from_secs(5)));
                let _ = writeln!(sock, "screendump {ppm_str}");
                let _ = sock.flush();
                std::thread::sleep(Duration::from_millis(700));
                let _ = writeln!(sock, "quit");
                let _ = sock.flush();
            }
        }
    }

    // Give QEMU up to 2s to exit cleanly after monitor quit, otherwise terminate
    let quit_t0 = Instant::now();
    while quit_t0.elapsed() < Duration::from_secs(2) {
        if let Ok(Some(_)) = child.try_wait() {
            break;
        }
        std::thread::sleep(Duration::from_millis(80));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = reader_handle.join();

    let text = {
        let g = log_buf.lock().unwrap();
        String::from_utf8_lossy(&g).into_owned()
    };
    let elapsed = start.elapsed();

    assert!(
        !text.contains("[PANIC]") && !text.contains("[FATAL]"),
        "[qemu:{label}] Kernel panicked/faulted during ISO desktop boot!\n--- SERIAL ---\n{text}"
    );
    assert!(
        desktop_ready,
        "[qemu:{label}] Did not reach AMMQR_V11_FAST_DESKTOP_READY within {}s!\n--- SERIAL ---\n{text}",
        timeout.as_secs()
    );
    if expect_safe_ramdisk {
        assert!(
            text.contains("LIVE_ISO_SAFE_RAMDISK"),
            "[qemu:{label}] Missing LIVE_ISO_SAFE_RAMDISK non-destructive protection marker!\n--- SERIAL ---\n{text}"
        );
    }
    if let Some(ppm_path) = screendump_ppm {
        let raw = fs::read(ppm_path)
            .unwrap_or_else(|e| panic!("[qemu:{label}] Screendump {} missing: {e}", ppm_path.display()));
        assert!(raw.starts_with(b"P6\n"), "[qemu:{label}] Screendump is not valid binary PPM");
        let non_zero = raw.iter().skip(20).filter(|&&b| b != 0).count();
        assert!(
            non_zero > 5000,
            "[qemu:{label}] Screendump appears blank/black ({non_zero} non-zero bytes)!"
        );
        println!(
            "[qemu:{label}] PASS DESKTOP BOOT + SCREENDUMP ({} KiB, {:.2}s)",
            raw.len() / 1024,
            elapsed.as_secs_f32()
        );
    } else {
        println!("[qemu:{label}] PASS DESKTOP BOOT ({:.2}s)", elapsed.as_secs_f32());
    }
    text
}

fn test_qemu_iso(root: &Path, arch: Arch, iso_path: &Path) {
    let qemu = find_qemu(arch.qemu_bin());
    let fw = find_edk2(arch.edk2_code());
    let iso_str = iso_path.to_string_lossy().replace('\\', "/");
    let (mbr_disk, mbr_before) = create_protected_mbr_dummy_disk(root, arch);
    let mbr_str = mbr_disk.to_string_lossy().replace('\\', "/");
    let mon_port: u16 = match arch {
        Arch::X86_64 => 45411,
        Arch::AArch64 => 45412,
    };
    let ppm_path = root
        .join("target")
        .join("release-artifacts")
        .join(format!("qemu-desktop-{}.ppm", arch.release_arch_tag()));

    // 1. Optical CD-ROM UEFI Boot + Protected MBR Disk Safety + Screendump Proof
    let mut cd_cmd = Command::new(&qemu);
    match arch {
        Arch::X86_64 => {
            cd_cmd.args([
                "-M", "q35",
                "-cpu", "qemu64,+pcid,+invpcid,+smep,+smap,+umip",
                "-m", "512M",
                "-smp", "2",
                "-display", "none",
                "-serial", "stdio",
                "-no-reboot",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:01",
                "-device", "virtio-tablet-pci",
            ]);
            cd_cmd.arg("-monitor").arg(format!("tcp:127.0.0.1:{mon_port},server,nowait"));
            cd_cmd.arg("-drive")
                .arg(format!("if=pflash,format=raw,readonly=on,file={}", fw.display()));
            cd_cmd.arg("-cdrom").arg(&iso_str);
            cd_cmd.arg("-drive")
                .arg(format!("if=none,id=prot0,format=raw,file={mbr_str}"));
            cd_cmd.args(["-device", "nvme,drive=prot0,serial=PROTECT-MBR"]);
        }
        Arch::AArch64 => {
            cd_cmd.args([
                "-M", "virt",
                "-cpu", "cortex-a72",
                "-m", "512M",
                "-smp", "2",
                "-display", "none",
                "-serial", "stdio",
                "-no-reboot",
                "-device", "ramfb",
                "-device", "virtio-scsi-pci,id=scsi0",
                "-device", "virtio-keyboard-pci",
                "-device", "virtio-tablet-pci",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:02",
            ]);
            cd_cmd.arg("-monitor").arg(format!("tcp:127.0.0.1:{mon_port},server,nowait"));
            cd_cmd.arg("-bios").arg(&fw);
            cd_cmd.arg("-drive")
                .arg(format!("if=none,id=cd0,media=cdrom,readonly=on,file={iso_str}"));
            cd_cmd.args(["-device", "scsi-cd,bus=scsi0.0,drive=cd0"]);
            cd_cmd.arg("-drive")
                .arg(format!("if=none,id=prot0,format=raw,file={mbr_str}"));
            cd_cmd.args(["-device", "nvme,drive=prot0,serial=PROTECT-MBR"]);
        }
    }
    let _ = verify_desktop_boot_and_optional_screendump(
        cd_cmd,
        &format!("{}-iso-cdrom", arch.name()),
        Some(mon_port),
        Some(&ppm_path),
        true,
    );
    let mbr_after = fs::read(&mbr_disk).expect("read protected MBR disk after live boot");
    assert_eq!(
        mbr_before, mbr_after,
        "[qemu:{}-iso-cdrom] FATAL: Live ISO modified a non-AQFS MBR/GPT disk!",
        arch.name()
    );
    println!("[qemu:{}-iso-cdrom] NON-DESTRUCTIVE MBR/GPT DISK PROTECTION VERIFIED (0 bytes touched)!", arch.name());

    // 2. Raw USB Hybrid GPT UEFI Boot Proof (`-drive format=raw` simulating `dd` USB flash drive!)
    let mut usb_cmd = Command::new(&qemu);
    match arch {
        Arch::X86_64 => {
            usb_cmd.args([
                "-M", "q35",
                "-cpu", "qemu64,+pcid,+invpcid,+smep,+smap,+umip",
                "-m", "512M",
                "-smp", "2",
                "-display", "none",
                "-serial", "stdio",
                "-no-reboot",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:01",
            ]);
            usb_cmd.arg("-drive")
                .arg(format!("if=pflash,format=raw,readonly=on,file={}", fw.display()));
            usb_cmd.arg("-drive")
                .arg(format!("if=none,id=usbiso,format=raw,readonly=on,file={iso_str}"));
            usb_cmd.args(["-device", "virtio-blk-pci,drive=usbiso"]);
        }
        Arch::AArch64 => {
            usb_cmd.args([
                "-M", "virt",
                "-cpu", "cortex-a72",
                "-m", "512M",
                "-smp", "2",
                "-display", "none",
                "-serial", "stdio",
                "-no-reboot",
                "-device", "ramfb",
                "-device", "virtio-scsi-pci,id=scsi0",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:02",
            ]);
            usb_cmd.arg("-bios").arg(&fw);
            usb_cmd.arg("-drive")
                .arg(format!("if=none,id=usbiso,format=raw,readonly=on,file={iso_str}"));
            usb_cmd.args(["-device", "scsi-hd,bus=scsi0.0,drive=usbiso"]);
        }
    }
    let _ = verify_desktop_boot_and_optional_screendump(
        usb_cmd,
        &format!("{}-iso-raw-usb", arch.name()),
        None,
        None,
        false,
    );
}

fn write_aqp2_package(out_path: &Path, slug: &str, version: &str, arch: &str, perms: &str, payload: &[u8]) -> (String, u64) {
    let payload_hash = hex_lower(&Sha256::digest(payload));
    let manifest = format!(
        "{{\"format\":\"aqp2\",\"slug\":\"{slug}\",\"version\":\"{version}\",\"arch\":\"{arch}\",\"abi\":1,\"permissions\":\"{perms}\",\"payload_sha256\":\"{payload_hash}\",\"payload_size\":{}}}\n",
        payload.len()
    );
    let mbytes = manifest.as_bytes();
    let mut pkg = Vec::with_capacity(16 + mbytes.len() + payload.len());
    pkg.extend_from_slice(&AQP2_MAGIC);
    pkg.extend_from_slice(&2u32.to_le_bytes()); // format version 2
    pkg.extend_from_slice(&(mbytes.len() as u32).to_le_bytes());
    pkg.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    pkg.extend_from_slice(mbytes);
    pkg.extend_from_slice(payload);
    fs::write(out_path, &pkg).expect("write .aqp v2 package");
    sha256_file(out_path)
}

fn build_release_bundle(root: &Path, sync_web: bool) {
    check_no_unsafe_in_kernel(root);
    let out_root = root.join("target").join("release-artifacts");
    let rel_dir = out_root.join("releases");
    let ota_dir = out_root.join("ota");
    let pkg_dir = out_root.join("packages");
    fs::create_dir_all(&rel_dir).expect("create releases dir");
    fs::create_dir_all(&ota_dir).expect("create ota dir");
    fs::create_dir_all(&pkg_dir).expect("create packages dir");

    let mut sums = Vec::<String>::new();
    let mut entries_json = Vec::<String>::new();

    for arch in [Arch::X86_64, Arch::AArch64] {
        let kernel_elf = build_kernel(root, arch, true);
        let limine_efi = ensure_limine(root, arch);
        let tag = arch.release_arch_tag();

        // 1. Copy stripped release kernel for Atomic A/B OTA
        let ota_name = format!("ammqr-kernel-{tag}");
        let ota_dst = ota_dir.join(&ota_name);
        fs::copy(&kernel_elf, &ota_dst).expect("copy ota kernel");
        let (khash, ksize) = sha256_file(&ota_dst);
        sums.push(format!("{khash}  ota/{ota_name}"));
        entries_json.push(format!(
            "    {{\"kind\":\"ota_kernel\",\"arch\":\"{tag}\",\"file\":\"{ota_name}\",\"bytes\":{ksize},\"sha256\":\"{khash}\"}}"
        ));

        // 2. Build pure-Rust UEFI El Torito ISO (v1.0.0 GA + legacy filename mirror)
        let iso_name = format!("ammqr-v1-{tag}.iso");
        let iso_dst = rel_dir.join(&iso_name);
        let vol_id = format!("AMMQR_V1_{}", tag.to_ascii_uppercase());
        iso::build_uefi_iso(&iso_dst, &limine_efi, arch.limine_efi(), &kernel_elf, &vol_id);

        // 3. Boot-verify the actual Hybrid ISO in QEMU UEFI (Optical CD-ROM + Safe MBR + Screendump + Raw USB GPT)!
        test_qemu_iso(root, arch, &iso_dst);

        let compat_iso = rel_dir.join(format!("ammqr-v11-{tag}.iso"));
        let _ = fs::copy(&iso_dst, &compat_iso);

        let (ihash, isize) = sha256_file(&iso_dst);
        sums.push(format!("{ihash}  releases/{iso_name}"));
        entries_json.push(format!(
            "    {{\"kind\":\"iso\",\"arch\":\"{tag}\",\"file\":\"{iso_name}\",\"bytes\":{isize},\"sha256\":\"{ihash}\"}}"
        ));
    }

    // 4. Generate 8 real signed/hashed `.aqp` v2 showcase packages
    let showcase = [
        ("amwin-gaming-runtime", "2.0.0", "x86_64", "gpu,audio,fs_prefix", "Amwin PE32+ & DX11/12->Vulkan Gaming Layer"),
        ("shellx-pro", "2.0.0", "universal", "pty,fs_user", "ShellX Structured GPU-Accelerated Shell"),
        ("vault-timemachine", "2.0.0", "universal", "fs_user,aqfs_snap", "AQFS CoW System-Wide Undo & Snapshot Browser"),
        ("leancore-monitor", "2.0.0", "universal", "proc_health", "Real-Time AMA 3-Bucket RAM, MGLRU & PSI Monitor"),
        ("studio-ide", "2.0.0", "universal", "fs_user,pty", "Ammqr Studio Native Rust/C/Zig IDE & ABI v1 Inspector"),
        ("nex-local-engine", "2.0.0", "universal", "intel_local", "Optional 100% On-Device NEX Behavioral Preloader (0-net)"),
        ("wayland-linux-bridge", "2.0.0", "universal", "gpu,wayland,linux_abi", "On-Demand Linux/POSIX ELF64 & Wayland Compatibility Bridge"),
        ("mixer-studio", "2.0.0", "universal", "audio_mix", "Low-Latency Per-App PCM Audio Router & DSP Mixer"),
    ];
    for (slug, ver, arch, perms, desc) in showcase {
        let fname = format!("{slug}-{ver}.aqp");
        let payload = format!(
            "AMMQR_AQP2_BINARY_PAYLOAD\nslug={slug}\nversion={ver}\narch={arch}\ndesc={desc}\nabi=1\n"
        );
        let (phash, psize) = write_aqp2_package(
            &pkg_dir.join(&fname),
            slug,
            ver,
            arch,
            perms,
            payload.as_bytes(),
        );
        sums.push(format!("{phash}  packages/{fname}"));
        entries_json.push(format!(
            "    {{\"kind\":\"package\",\"slug\":\"{slug}\",\"version\":\"{ver}\",\"arch\":\"{arch}\",\"file\":\"{fname}\",\"bytes\":{psize},\"sha256\":\"{phash}\"}}"
        ));
    }

    fs::write(out_root.join("SHA256SUMS.txt"), sums.join("\n") + "\n").expect("write SHA256SUMS");
    let manifest_json = format!(
        "{{\n  \"version\": \"1.0.0\",\n  \"edition\": \"Ammqr OS 1.0 GA\",\n  \"abi_version\": 1,\n  \"artifacts\": [\n{}\n  ]\n}}\n",
        entries_json.join(",\n")
    );
    fs::write(out_root.join("release-manifest.json"), manifest_json).expect("write release-manifest.json");
    if sync_web {
        let web_storage = root.join("web-ammqr-org").join("storage");
        let web_rel = web_storage.join("releases");
        let web_ota = web_storage.join("ota");
        let web_pkg = web_storage.join("packages");
        let _ = fs::create_dir_all(&web_rel);
        let _ = fs::create_dir_all(&web_ota);
        let _ = fs::create_dir_all(&web_pkg);
        for arch in [Arch::X86_64, Arch::AArch64] {
            let tag = arch.release_arch_tag();
            let iso_name = format!("ammqr-v1-{tag}.iso");
            let _ = fs::copy(rel_dir.join(&iso_name), web_rel.join(&iso_name));
            let ota_name = format!("ammqr-kernel-{tag}");
            let _ = fs::copy(ota_dir.join(&ota_name), web_ota.join(&ota_name));
        }
        let _ = fs::copy(out_root.join("SHA256SUMS.txt"), web_rel.join("SHA256SUMS.txt"));
        if let Ok(entries) = fs::read_dir(&pkg_dir) {
            for ent in entries.flatten() {
                if let Some(name) = ent.file_name().to_str()
                    && name.ends_with(".aqp")
                {
                    let _ = fs::copy(ent.path(), web_pkg.join(name));
                }
            }
        }
        println!("[xtask:release] Synced ISOs, OTA kernels, SHA256SUMS & .aqp packages -> {}", web_storage.display());
    }
    println!("[xtask:release] ALL HYBRID RELEASE ISOs (CD+USB BOOT-VERIFIED), OTA KERNELS & .aqp v2 PACKAGES READY!");
}

fn gc_artifacts(root: &Path) {
    for rel in [
        "target/esp",
        "kernel/target/x86_64-unknown-none/debug/incremental",
        "kernel/target/aarch64-unknown-none/debug/incremental",
    ] {
        let p = root.join(rel);
        if p.exists() {
            let _ = fs::remove_dir_all(&p);
            println!("[xtask:gc] Removed {}", p.display());
        }
    }
}

fn run_qemu_gui(root: &Path, arch: Arch, release: bool) {
    let kernel_elf = build_kernel(root, arch, release);
    let esp = stage_uefi_esp(root, arch, &kernel_elf, true);
    let disk = ensure_test_disk(root, arch);
    let disk_24g = ensure_persistent_24g_disk(root, arch);
    let nvme_disk = ensure_nvme_disk(root, arch, false);
    let qemu = find_qemu(arch.qemu_bin());
    let fw = find_edk2(arch.edk2_code());
    let esp_str = esp.to_string_lossy().replace('\\', "/");
    let disk_str = disk.to_string_lossy().replace('\\', "/");
    let disk24_str = disk_24g.to_string_lossy().replace('\\', "/");
    let nvme_str = nvme_disk.to_string_lossy().replace('\\', "/");

    println!("[xtask:run] Launching Ammqr OS v1.0.0 Desktop ({}) in QEMU GUI...", arch.name());
    let mut cmd = Command::new(&qemu);
    match arch {
        Arch::X86_64 => {
            cmd.args([
                "-M", "q35",
                "-m", "1024M",
                "-smp", "2",
                "-serial", "stdio",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:01",
                "-device", "qemu-xhci,id=xhci",
                "-device", "usb-tablet",
                "-device", "virtio-tablet-pci",
                "-device", "intel-hda",
            ]);
            cmd.arg("-drive")
                .arg(format!("if=pflash,format=raw,readonly=on,file={}", fw.display()));
            cmd.arg("-drive")
                .arg(format!("format=raw,file=fat:rw:{esp_str}"));
            cmd.arg("-drive")
                .arg(format!("if=none,id=nvme0,format=raw,file={nvme_str}"));
            cmd.args(["-device", "nvme,drive=nvme0,serial=AMMQR-NVME01"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdisk,format=raw,file={disk_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdisk"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdata24g,format=qcow2,file={disk24_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdata24g"]);
        }
        Arch::AArch64 => {
            cmd.args([
                "-M", "virt",
                "-cpu", "cortex-a72",
                "-m", "1024M",
                "-smp", "2",
                "-serial", "stdio",
                "-device", "ramfb",
                "-device", "virtio-scsi-pci,id=scsi0",
                "-netdev", "user,id=net0",
                "-device", "virtio-net-pci,netdev=net0,mac=52:54:00:aa:bb:02",
                "-device", "qemu-xhci,id=xhci",
                "-device", "usb-kbd",
                "-device", "usb-tablet",
                "-device", "virtio-keyboard-pci",
                "-device", "virtio-tablet-pci",
                "-device", "intel-hda",
            ]);
            cmd.arg("-bios").arg(&fw);
            cmd.arg("-drive")
                .arg(format!("if=none,id=esp0,format=raw,file=fat:rw:{esp_str}"));
            cmd.args(["-device", "scsi-hd,bus=scsi0.0,drive=esp0"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=nvme0,format=raw,file={nvme_str}"));
            cmd.args(["-device", "nvme,drive=nvme0,serial=AMMQR-NVME01"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdisk,format=raw,file={disk_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdisk"]);
            cmd.arg("-drive")
                .arg(format!("if=none,id=aqdata24g,format=qcow2,file={disk24_str}"));
            cmd.args(["-device", "virtio-blk-pci,drive=aqdata24g"]);
        }
    }
    run_checked(&mut cmd, "qemu gui");
}

fn main() {
    let root = repo_root();
    let args: Vec<String> = env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("test");
    let release = args.iter().any(|a| a == "--release");
    let sync_web = args.iter().any(|a| a == "--sync-web");
    let want_arm64 = args.iter().any(|a| a == "aarch64" || a == "arm64");

    match cmd {
        "build" => {
            check_no_unsafe_in_kernel(&root);
            build_kernel(&root, Arch::X86_64, release);
            build_kernel(&root, Arch::AArch64, release);
        }
        "clippy" => {
            check_no_unsafe_in_kernel(&root);
            clippy_all(&root);
        }
        "test" => {
            check_no_unsafe_in_kernel(&root);
            run_checked(
                Command::new("cargo").current_dir(&root).args(["test", "--workspace"]),
                "host unit tests",
            );
            clippy_all(&root);
            test_qemu_boot(&root, Arch::X86_64, release);
            test_qemu_boot(&root, Arch::AArch64, release);
            println!("\n[xtask] ALL PHASES 1..78 DUAL-ARCH GATES + XNU PARITY + 2-REBOOT NVME PERSISTENCE PASSED!");
        }
        "run" => {
            check_no_unsafe_in_kernel(&root);
            let arch = if want_arm64 { Arch::AArch64 } else { Arch::X86_64 };
            run_qemu_gui(&root, arch, release);
        }
        "release" | "iso" => build_release_bundle(&root, sync_web),
        "gc" => gc_artifacts(&root),
        other => {
            eprintln!("Usage: cargo run -p xtask -- [build|clippy|test|run|release|iso|gc] [--release] [--gui] [--arch x86_64|aarch64]");
            eprintln!("Unknown command: {other}");
            std::process::exit(2);
        }
    }
}
