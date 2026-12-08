// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **Ammqr OS v1.0.0 — Daily-Driver Bare-Metal Desktop (`0 unsafe`)**
//!
//! Flicker-free double-buffered, draggable multi-window bare-metal UEFI desktop
//! with 6 persistent `AQFS v3` applications, full Shift/Ctrl/Arrows/TR-Q keyboard,
//! persistent `/etc/system.conf` & `/etc/shadow.aq`, and persistent `orb install`:
//! 1. **Terminal (`aqsh`):** Command history (Up/Down), `>` & `>>` persistent redirection,
//!    `ls`/`cat`/`write`/`cp`/`mv`/`rm`/`sha256`/`snap`/`rollback`, `aqc [src.aq] [out.aqp]`,
//!    `orb install <pkg>`, `passwd <pin>`, `uptime`, `free`, `dmesg`, `oops`, `lspci`, `cpu`,
//!    `net`/`ifconfig`, `ping <ip|host>`, `hostname`, `sysctl`, `date`, `layout`, `scheme`,
//!    `curl` (TLS 1.3 + X.509 CA + gzip), `reboot`, `poweroff`.
//! 2. **Files (`AQFS v3`):** Click-to-preview persistent disk explorer + New / Delete /
//!    Snapshot / Rollback toolbar.
//! 3. **Notes:** Persistent text editor reading & saving real files on NVMe `AQFS v3` (`Ctrl+S`).
//! 4. **Atlas v3 (`LibWeb`):** Clickable `hit_targets` links, Back/Forward history,
//!    `Ctrl+F` Find-in-Page, `FillLinearGradient`, `StrokeRoundedBorder`, and `DrawInput`.
//! 5. **Settings:** Persistent `/etc/system.conf` (Theme Dark/Light, Keyboard EN/TR-Q, Hostname).
//! 6. **Hardware & SMP:** Live telemetry for NVMe, AHCI, e1000, xHCI, VirtIO-GPU,
//!    VirtIO-Input, Intel HDA (`CORB/RIRB` + `RUN`), Hardware RTC, SMP, and AQFS v3.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_core::accounts::{
    EncryptedShadowVault, SealedShadowBlob, pbkdf2_hmac_sha256, zeroize_bytes,
};
use ammqr_core::atlas_web::{PaintOp, WebRenderOutput, render_html_document};
use ammqr_core::scheme::CAP_ALL;
use ammqr_hal::{ahci, audio_hda, e1000, nvme, pci, smp, virtio, virtio_gpu, virtio_input, xhci};

use super::DirectGopCanvas;
use super::font_aa::{AaFontKind, KernelTextEngine};
use crate::drivers::KeyAction;
use crate::{net, storage, time};

pub const SYS_CONF_PATH: &str = "/etc/system.conf";
pub const SHADOW_VAULT_PATH: &str = "/etc/shadow.aq";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BareMetalApp {
    Terminal,
    Files,
    Notes,
    Atlas,
    Settings,
    Hardware,
}

impl BareMetalApp {
    pub const ALL: [Self; 6] = [
        Self::Terminal,
        Self::Files,
        Self::Notes,
        Self::Atlas,
        Self::Settings,
        Self::Hardware,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Terminal => "Terminal (aqsh)",
            Self::Files => "Files (AQFS v3)",
            Self::Notes => "Notes (Persistent)",
            Self::Atlas => "Atlas v3 (LibWeb)",
            Self::Settings => "Settings",
            Self::Hardware => "Hardware & SMP",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BareMetalThemeMode {
    Day = 0,
    Night = 1,
    Midnight = 2,
}

impl BareMetalThemeMode {
    pub const ALL: [Self; 3] = [Self::Day, Self::Night, Self::Midnight];

    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Night => "Night",
            Self::Midnight => "Midnight",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Day => Self::Night,
            Self::Night => Self::Midnight,
            Self::Midnight => Self::Day,
        }
    }

    pub fn conf_str(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Night => "night",
            Self::Midnight => "midnight",
        }
    }
}

/// 6 Harmonious System Accents `(name, light_rgb, dark_rgb)` shared with the WASM Design System.
pub const BAREMETAL_ACCENTS: [(&str, u32, u32); 6] = [
    ("Slate Blue", 0x2563EB, 0x3B82F6),
    ("Glacier Sky", 0x0284C7, 0x38BDF8),
    ("Forest Lime", 0x4D7C0F, 0xBBFF00),
    ("Lavender", 0x7C3AED, 0xB8A5FF),
    ("Mint", 0x059669, 0x34D399),
    ("Canvas Coral", 0xEA580C, 0xFB923C),
];

pub struct BareMetalDesktopApps {
    pub active_app: BareMetalApp,
    pub light_theme: bool,
    pub theme_mode: BareMetalThemeMode,
    pub accent_idx: usize,
    pub turkish_q: bool,
    pub hostname: String,
    // Draggable active window geometry
    pub win_x: usize,
    pub win_y: usize,
    pub dragging: bool,
    pub drag_off_x: isize,
    pub drag_off_y: isize,
    // Terminal state + Up/Down history
    pub term_lines: Vec<String>,
    pub term_input: String,
    pub term_history: Vec<String>,
    pub term_hist_idx: Option<usize>,
    // Files explorer state
    pub selected_file: Option<String>,
    pub file_preview: String,
    // Notes editor state
    pub notes_path: String,
    pub notes_buf: String,
    pub notes_status: String,
    // Atlas v3 state
    pub atlas_url: String,
    pub atlas_url_editing: bool,
    pub atlas_render: WebRenderOutput,
    pub atlas_scroll: i32,
    pub atlas_history: Vec<String>,
    pub atlas_hist_pos: usize,
    pub atlas_find_open: bool,
    pub atlas_find_query: String,
    pub atlas_find_matches: usize,
}

impl BareMetalDesktopApps {
    pub fn new(viewport_w: i32) -> Self {
        let init_html = concat!(
            "<!doctype html><html><head><title>Atlas v3 — Bare-Metal LibWeb</title></head>",
            "<body style=\"background:#FFFFFF;color:#0F172A;padding:24px;\">",
            "<div style=\"max-width:740px;margin:0 auto;\">",
            "<div style=\"color:#0284C7;font-size:12px;font-weight:700;\">AMMQR OS V1.0.0 · BARE-METAL ATLAS V3</div>",
            "<h1 style=\"font-size:26px;font-weight:800;margin:8px 0;\">Ladybird-Modeled Pure-Rust Web Engine</h1>",
            "<p style=\"color:#475569;font-size:14px;\">0-unsafe UEFI bare-metal kernel with TLS 1.3 X.509 CA verification, gzip, forms, and persistent NVMe AQFS v3.</p>",
            "<div style=\"display:flex;gap:12px;margin-top:16px;\">",
            "<a href=\"https://ammqr.org/\" style=\"background:#0284C7;color:#FFFFFF;padding:10px 16px;border-radius:8px;font-weight:700;\">Open ammqr.org</a>",
            "<a href=\"https://mbaai.com.tr/\" style=\"background:#F8FAFC;color:#0F172A;border:1px solid #CBD5E1;padding:10px 16px;border-radius:8px;\">Open mbaai.com.tr</a>",
            "</div></div></body></html>"
        );
        let (_, atlas_render) =
            render_html_document(init_html, &[], &BTreeMap::new(), "atlas://start", viewport_w.max(360));

        let mut app = Self {
            active_app: BareMetalApp::Terminal,
            light_theme: false,
            theme_mode: BareMetalThemeMode::Night,
            accent_idx: 1, // Glacier Sky default
            turkish_q: false,
            hostname: String::from("ammqr-os"),
            win_x: 36,
            win_y: 48,
            dragging: false,
            drag_off_x: 0,
            drag_off_y: 0,
            term_lines: vec![
                String::from("Ammqr OS v1.0.0 — Interactive Bare-Metal Shell (aqsh)"),
                format!(
                    "Storage: AQFS v3 ({}) | SMP: {}/{} CPUs | RTC: {} | Type 'help'",
                    storage::persistent_backend_name(),
                    smp::online_cpus(),
                    smp::total_cpus(),
                    time::format_utc_datetime()
                ),
            ],
            term_input: String::new(),
            term_history: Vec::new(),
            term_hist_idx: None,
            selected_file: None,
            file_preview: String::from("Click any AQFS v3 file on the left to inspect or edit in Notes."),
            notes_path: String::from("/home/notes.txt"),
            notes_buf: String::from("Welcome to Ammqr OS v1.0 Notes (Ctrl+S saves to NVMe AQFS v3)"),
            notes_status: String::from("Ready"),
            atlas_url: String::from("atlas://start"),
            atlas_url_editing: false,
            atlas_render,
            atlas_scroll: 0,
            atlas_history: vec![String::from("atlas://start")],
            atlas_hist_pos: 0,
            atlas_find_open: false,
            atlas_find_query: String::new(),
            atlas_find_matches: 0,
        };
        app.load_persistent_system_config();
        if let Ok(b) = storage::persistent_read(&app.notes_path) {
            app.notes_buf = String::from_utf8_lossy(&b).into_owned();
        }
        app
    }

    /// Loads persisted Tri-Mode theme (`day`/`night`/`midnight`), accent index, keyboard layout (`EN`/`TR-Q`), and hostname from `/etc/system.conf`.
    pub fn load_persistent_system_config(&mut self) {
        if let Ok(bytes) = storage::persistent_read(SYS_CONF_PATH) {
            let text = String::from_utf8_lossy(&bytes);
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    match k.trim() {
                        "theme" => {
                            self.theme_mode = match v.trim() {
                                "light" | "day" => BareMetalThemeMode::Day,
                                "midnight" | "oled" => BareMetalThemeMode::Midnight,
                                _ => BareMetalThemeMode::Night,
                            };
                            self.light_theme = self.theme_mode == BareMetalThemeMode::Day;
                        }
                        "accent" => {
                            if let Ok(idx) = v.trim().parse::<usize>() {
                                self.accent_idx = idx % BAREMETAL_ACCENTS.len();
                            }
                        }
                        "keymap" => self.turkish_q = v.trim().eq_ignore_ascii_case("tr-q"),
                        "hostname" if !v.trim().is_empty() => self.hostname = v.trim().to_string(),
                        _ => {}
                    }
                }
            }
        }
    }

    /// Commits current system configuration atomically to NVMe `/etc/system.conf`.
    pub fn save_persistent_system_config(&self) -> bool {
        let content = format!(
            "theme={}\naccent={}\nkeymap={}\nhostname={}\n",
            self.theme_mode.conf_str(),
            self.accent_idx,
            if self.turkish_q { "tr-q" } else { "en-us" },
            self.hostname
        );
        storage::persistent_write(SYS_CONF_PATH, content.as_bytes()).is_ok()
    }

    pub fn set_theme_mode(&mut self, mode: BareMetalThemeMode) {
        self.theme_mode = mode;
        self.light_theme = mode == BareMetalThemeMode::Day;
    }

    pub fn cycle_theme_mode(&mut self) -> BareMetalThemeMode {
        let next = self.theme_mode.next();
        self.set_theme_mode(next);
        next
    }

    /// Seals and persists a PBKDF2-HMAC-SHA256 password/PIN vault entry into NVMe `/etc/shadow.aq`
    /// using a fresh 128-bit hardware-CSPRNG salt & AEAD nonce per write.
    pub fn save_persistent_shadow_pin(user: &str, pin: &str) -> bool {
        let mut salt = [0u8; 16];
        salt[0..8].copy_from_slice(&crate::diag::entropy::next_u64().to_le_bytes());
        salt[8..16].copy_from_slice(&crate::diag::entropy::next_u64().to_le_bytes());
        let mut key = pbkdf2_hmac_sha256(pin.as_bytes(), &salt, 32);
        let payload = format!("shadow:{user}:pbkdf2_hmac_sha256:v10");
        let sealed = EncryptedShadowVault::seal(&key, salt, payload.as_bytes());
        zeroize_bytes(&mut key);
        let mut raw = Vec::with_capacity(16 + 32 + sealed.ciphertext.len());
        raw.extend_from_slice(&sealed.nonce);
        raw.extend_from_slice(&sealed.tag);
        raw.extend_from_slice(&sealed.ciphertext);
        storage::persistent_write(SHADOW_VAULT_PATH, &raw).is_ok()
    }

    /// Verifies a password/PIN against the persisted NVMe `/etc/shadow.aq` EncryptedShadowVault!
    pub fn verify_persistent_shadow_pin(user: &str, pin: &str) -> bool {
        let Ok(raw) = storage::persistent_read(SHADOW_VAULT_PATH) else {
            return false;
        };
        if raw.len() < 49 {
            return false;
        }
        let mut nonce = [0u8; 16];
        let mut tag = [0u8; 32];
        nonce.copy_from_slice(&raw[0..16]);
        tag.copy_from_slice(&raw[16..48]);
        let vault = SealedShadowBlob {
            nonce,
            ciphertext: raw[48..].to_vec(),
            tag,
        };
        let mut key = pbkdf2_hmac_sha256(pin.as_bytes(), &nonce, 32);
        let ok = EncryptedShadowVault::unseal(&key, &vault)
            .map(|pt| pt == format!("shadow:{user}:pbkdf2_hmac_sha256:v10").as_bytes())
            .unwrap_or(false);
        zeroize_bytes(&mut key);
        ok
    }

    /// Executes a real interactive bare-metal `aqsh` command wired to persistent AQFS v3,
    /// command history, `>` output redirection, `orb install`, `passwd`, RTC, SMP, PCIe, Scheme, and TLS 1.3!
    pub fn exec_shell_cmd(&mut self, raw: &str) -> String {
        let cmd_full = raw.trim();
        if cmd_full.is_empty() {
            return String::new();
        }
        self.term_history.push(cmd_full.to_string());
        if self.term_history.len() > 64 {
            self.term_history.remove(0);
        }
        self.term_hist_idx = None;
        self.term_lines.push(format!("ammar@{}:~$ {cmd_full}", self.hostname));

        // Support real `>>` (append) and `>` (truncate) persistent file output redirection
        let (cmd, redirect): (&str, Option<(&str, bool)>) = match cmd_full.split_once(">>") {
            Some((left, right)) => (left.trim(), Some((right.trim(), true))),
            None => match cmd_full.split_once('>') {
                Some((left, right)) => (left.trim(), Some((right.trim(), false))),
                None => (cmd_full, None),
            },
        };

        let mut parts = cmd.split_whitespace();
        let verb = parts.next().unwrap_or("");
        let out = match verb {
            "help" => String::from(
                "ls | cat | write | cp | mv | rm | sha256 | snap | rollback | calc | aqc [src.aq] | amwin [test] | orb install <pkg> | passwd | uptime | free | dmesg | oops | lspci | net | ping <host> | hostname | sysctl | uname [-a|-r|-m] | date | layout | theme | cpu | scheme | curl | > / >> | reboot | poweroff",
            ),
            "amwin" => {
                use ammqr_core::win32_subsystem::{
                    ApiSetSchema, HKEY_CURRENT_USER, RegValueData, Win32Subsystem,
                    default_editor_accelerators,
                };
                let mut ws = Win32Subsystem::new();
                let top = ws.create_window_ex("AmmqrWin32App", "AmWin-NT 11 Pad", 0, 0, 0, 480, 240, 0, 0);
                let ed = ws.create_window_ex("EDIT", "", 0, 12, 12, 456, 180, top, 101);
                let acc = ws.create_accelerator_table(default_editor_accelerators());
                ws.set_focus(ed);
                ws.inject_text("Ammqr OS");
                ws.inject_text(" TYPO");
                ws.inject_key(top, Some(acc), b'Z' as u16, true, false, false);
                let after_undo = ws.get_window_text(ed);
                ws.inject_key(top, Some(acc), b'Y' as u16, true, false, false);
                let after_redo = ws.get_window_text(ed);
                ws.inject_key(top, Some(acc), b'Z' as u16, true, false, false);
                let final_txt = ws.get_window_text(ed);
                let lit = ws.paint_window_tree(top);
                if let Ok(hk) = ws.registry.reg_create_key_ex(HKEY_CURRENT_USER, "Software\\AmmqrPad", 0) {
                    let _ = ws.registry.reg_set_value_ex(hk, "Doc", RegValueData::Sz(final_txt.clone()));
                }
                let api_target = ApiSetSchema::resolve("api-ms-win-core-heap-l1-2-0.dll")
                    .unwrap_or("kernelbase.dll");
                format!(
                    "AmWin-NT 11: /dev/ntsync + SUD + API-Set(heap->{api_target}) | EDIT Ctrl+Z='{after_undo}' Ctrl+Y='{after_redo}' Final='{final_txt}' | GDI={lit}px | RegKeys={}",
                    ws.registry.key_count()
                )
            }
            "uname" => {
                #[cfg(target_arch = "x86_64")]
                let arch = "x86_64";
                #[cfg(target_arch = "aarch64")]
                let arch = "aarch64";
                match parts.next() {
                    Some("-r") => String::from("1.0.0-ammqr"),
                    Some("-m") => String::from(arch),
                    Some("-s") => String::from("AmmqrOS"),
                    Some("-n") => self.hostname.clone(),
                    _ => format!(
                        "Ammqr OS 1.0.0 {} {} (OSTD Framekernel + 13 FS + CgroupV2 + 6NS + Ring3 vDSO + 274 Syscalls)",
                        self.hostname, arch
                    ),
                }
            }
            "calc" => {
                let expr = parts.collect::<Vec<_>>().join(" ");
                match ammqr_core::shell_tools::calc_eval(&expr) {
                    Ok(v) => format!("{v} ({v:#x})"),
                    Err(e) => format!("calc: {e}"),
                }
            }
            "aqc" => {
                if let Some(src_path) = parts.next() {
                    let out_path = parts.next().map(|s| s.to_string()).unwrap_or_else(|| {
                        let stem = src_path
                            .rsplit('/')
                            .next()
                            .unwrap_or("out")
                            .trim_end_matches(".aq");
                        format!("/home/{stem}.aqp")
                    });
                    match storage::persistent_read(src_path) {
                        Ok(raw) => {
                            let src = String::from_utf8_lossy(&raw);
                            let name = src_path
                                .rsplit('/')
                                .next()
                                .unwrap_or("app")
                                .trim_end_matches(".aq");
                            match ammqr_core::aqc::compile(
                                name,
                                &src,
                                ammqr_core::aqc::TargetArch::native(),
                            ) {
                                Ok(art) => match storage::persistent_write(&out_path, &art.aqp) {
                                    Ok(()) => format!(
                                        "aqc: compiled {src_path} -> {out_path} ({} ELF64={}B .aqp={}B)",
                                        art.meta.arch.name(),
                                        art.elf.len(),
                                        art.aqp.len()
                                    ),
                                    Err(e) => format!("aqc write error({out_path}): {e:?}"),
                                },
                                Err(e) => format!("aqc error: {e}"),
                            }
                        }
                        Err(e) => format!("aqc read error({src_path}): {e:?}"),
                    }
                } else {
                    let src = "fn main() { let x = 21 * 2; return x; }\n";
                    match ammqr_core::aqc::compile("demo", src, ammqr_core::aqc::TargetArch::native()) {
                        Ok(art) => format!(
                            "aqc: compiled demo.aq -> {} ELF64 ({}B) + .aqp ({}B)",
                            art.meta.arch.name(),
                            art.elf.len(),
                            art.aqp.len()
                        ),
                        Err(e) => format!("aqc error: {e}"),
                    }
                }
            }
            "echo" => parts.collect::<Vec<_>>().join(" "),
            "date" => time::format_utc_datetime(),
            "uptime" => {
                let secs = time::monotonic_ns() / 1_000_000_000;
                let h = secs / 3600;
                let m = (secs % 3600) / 60;
                let s = secs % 60;
                format!(
                    "up {:02}:{:02}:{:02} | SMP {}/{} CPUs | UTC {}",
                    h,
                    m,
                    s,
                    smp::online_cpus(),
                    smp::total_cpus(),
                    time::format_utc_datetime()
                )
            }
            "free" | "mem" => {
                let b = crate::mm::memory_buckets();
                let total_mb = b.total_bytes / (1024 * 1024);
                let free_mb = b.free_bytes / (1024 * 1024);
                let used_mb = total_mb.saturating_sub(free_mb);
                format!(
                    "RAM: total={}MiB used={}MiB free={}MiB | essential={}KiB reclaim={}KiB zram={}KiB",
                    total_mb,
                    used_mb,
                    free_mb,
                    b.essential_bytes / 1024,
                    b.reclaimable_bytes / 1024,
                    b.compressed_bytes / 1024
                )
            }
            "dmesg" => {
                let want = parts
                    .next()
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(8)
                    .clamp(1, 32);
                let lines = crate::diag::logger::snapshot_dmesg();
                let start = lines.len().saturating_sub(want);
                if lines.is_empty() {
                    String::from("(dmesg ring empty)")
                } else {
                    lines[start..].join(" | ")
                }
            }
            "oops" => {
                let recs = crate::diag::oops::recent_oops();
                if recs.is_empty() {
                    String::from("oops: 0 recorded faults (kernel & user clean)")
                } else {
                    recs.iter()
                        .map(|r| {
                            format!(
                                "#{} pid={} {} ip={:#x} addr={:#x} ts={}ms",
                                r.seq,
                                r.pid,
                                r.reason_str(),
                                r.ip,
                                r.fault_addr,
                                r.ts_ns / 1_000_000
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                }
            }
            "lspci" => crate::hw::format_proc_pci().replace('\n', " | "),
            "net" | "ifconfig" => {
                let ip = net::local_ipv4();
                let gw = net::gateway_ipv4();
                let dns = net::dns_ipv4();
                let mac = net::mac_addr();
                let st = net::stats();
                format!(
                    "eth0 {}.{}.{}.{} gw={}.{}.{}.{} dns={}.{}.{}.{} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} | rx={}p/{}B tx={}p/{}B icmp={}/{} rtx={} drop={} arp={}/{}",
                    ip[0], ip[1], ip[2], ip[3],
                    gw[0], gw[1], gw[2], gw[3],
                    dns[0], dns[1], dns[2], dns[3],
                    mac[0], mac[1], mac[2], mac[3], mac[4], mac[5],
                    st.rx_packets, st.rx_bytes, st.tx_packets, st.tx_bytes,
                    st.icmp_rx, st.icmp_tx, st.tcp_retransmits, st.udp_drops,
                    st.arp_hits, st.arp_misses
                )
            }
            "ping" => {
                let target = parts.next().unwrap_or("10.0.2.2");
                if let Some(ip) = net::resolve_host(target) {
                    match net::icmp_ping(ip, 1500) {
                        Some(rtt_us) => format!(
                            "PING {} ({}.{}.{}.{}): icmp_seq=1 time={}.{:03} ms",
                            target,
                            ip[0], ip[1], ip[2], ip[3],
                            rtt_us / 1000,
                            rtt_us % 1000
                        ),
                        None => format!(
                            "PING {} ({}.{}.{}.{}): request timed out",
                            target, ip[0], ip[1], ip[2], ip[3]
                        ),
                    }
                } else {
                    format!("ping: could not resolve '{target}'")
                }
            }
            "hostname" => {
                if let Some(new_host) = parts.next() {
                    if !new_host.is_empty() && new_host.len() <= 48 {
                        self.hostname = new_host.to_string();
                        let saved = self.save_persistent_system_config();
                        format!("hostname -> {} (saved={saved})", self.hostname)
                    } else {
                        String::from("hostname: invalid length (1..=48)")
                    }
                } else {
                    self.hostname.clone()
                }
            }
            "sysctl" => {
                let ip = net::local_ipv4();
                let b = crate::mm::memory_buckets();
                format!(
                    "kernel.ostype=AmmqrOS | kernel.osrelease=1.0.0 | kernel.unsafe_kernel_files=0 | vm.page_size=4096 | vm.ram_mib={} | hw.smp={}/{} | net.ipv4.local={}.{}.{}.{}",
                    b.total_bytes / (1024 * 1024),
                    smp::online_cpus(),
                    smp::total_cpus(),
                    ip[0], ip[1], ip[2], ip[3]
                )
            }
            "sha256" => {
                if let Some(path) = parts.next() {
                    match storage::persistent_read(path) {
                        Ok(bytes) => format!("{}  {}", ammqr_core::alchemy::hex_sha256(&bytes), path),
                        Err(e) => format!("sha256 error({path}): {e:?}"),
                    }
                } else {
                    String::from("usage: sha256 <path>")
                }
            }
            "cp" => {
                if let (Some(src), Some(dst)) = (parts.next(), parts.next()) {
                    match storage::persistent_read(src) {
                        Ok(bytes) => match storage::persistent_write(dst, &bytes) {
                            Ok(()) => format!("Copied {} B: {src} -> {dst}", bytes.len()),
                            Err(e) => format!("cp write error: {e:?}"),
                        },
                        Err(e) => format!("cp read error: {e:?}"),
                    }
                } else {
                    String::from("usage: cp <src> <dst>")
                }
            }
            "mv" => {
                if let (Some(src), Some(dst)) = (parts.next(), parts.next()) {
                    match storage::persistent_read(src) {
                        Ok(bytes) => match storage::persistent_write(dst, &bytes) {
                            Ok(()) => {
                                let _ = storage::persistent_delete(src);
                                format!("Moved {} B: {src} -> {dst}", bytes.len())
                            }
                            Err(e) => format!("mv write error: {e:?}"),
                        },
                        Err(e) => format!("mv read error: {e:?}"),
                    }
                } else {
                    String::from("usage: mv <src> <dst>")
                }
            }
            "clear" => {
                self.term_lines.clear();
                return String::from("cleared");
            }
            "theme" => {
                let next = self.cycle_theme_mode();
                let saved = self.save_persistent_system_config();
                format!("Theme -> {} (saved={saved})", next.label())
            }
            "layout" => {
                self.turkish_q = !self.turkish_q;
                let saved = self.save_persistent_system_config();
                format!(
                    "Keyboard layout -> {} (saved={saved})",
                    if self.turkish_q { "TR-Q (Turkish)" } else { "EN-US" }
                )
            }
            "passwd" => {
                if let Some(pin) = parts.next() {
                    if Self::save_persistent_shadow_pin("mohamed", pin) {
                        String::from("Sealed PBKDF2-HMAC-SHA256 shadow vault saved to /etc/shadow.aq")
                    } else {
                        String::from("passwd error: persistent AQFS v3 unavailable")
                    }
                } else {
                    String::from("usage: passwd <new_pin>")
                }
            }
            "orb" => {
                let sub = parts.next().unwrap_or("");
                let pkg = parts.next().unwrap_or("tree");
                if sub == "install" {
                    let bin_path = format!("/usr/bin/{pkg}");
                    let stub = format!("#!/bin/aqsh\n# Installed by Orb v1.0.0 ({pkg})\nver=1.0.0\n");
                    match storage::persistent_write(&bin_path, stub.as_bytes()) {
                        Ok(()) => format!("Orb installed '{pkg}' persistently -> {bin_path} (AQFS v3 CoW committed)"),
                        Err(e) => format!("orb install error: {e:?}"),
                    }
                } else {
                    String::from("usage: orb install <pkg>")
                }
            }
            "reboot" => ammqr_hal::reboot(),
            "poweroff" => ammqr_hal::shutdown(0),
            "ls" => {
                let entries = storage::persistent_list();
                if entries.is_empty() {
                    format!("(empty AQFS v3 volume on {})", storage::persistent_backend_name())
                } else {
                    let mut s = String::new();
                    for e in entries {
                        if !s.is_empty() {
                            s.push_str("  |  ");
                        }
                        s.push_str(&format!("{} ({}B)", e.path, e.size));
                    }
                    s
                }
            }
            "write" => {
                if let Some(path) = parts.next() {
                    let rest: Vec<&str> = parts.collect();
                    let body = rest.join(" ");
                    match storage::persistent_write(path, body.as_bytes()) {
                        Ok(()) => format!("Wrote {} B to {} (AQFS v3 CoW committed)", body.len(), path),
                        Err(e) => format!("write error: {e:?}"),
                    }
                } else {
                    String::from("usage: write <path> <text>")
                }
            }
            "cat" => {
                if let Some(path) = parts.next() {
                    match storage::persistent_read(path) {
                        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                        Err(e) => format!("cat error: {e:?}"),
                    }
                } else {
                    String::from("usage: cat <path>")
                }
            }
            "rm" => {
                if let Some(path) = parts.next() {
                    match storage::persistent_delete(path) {
                        Ok(()) => format!("Deleted {path} (CoW committed)"),
                        Err(e) => format!("rm error: {e:?}"),
                    }
                } else {
                    String::from("usage: rm <path>")
                }
            }
            "snap" => {
                let name = parts.next().unwrap_or("snap0");
                match storage::persistent_snapshot(name) {
                    Ok(gen_id) => format!("Created on-disk CoW snapshot '{name}' (gen={gen_id})"),
                    Err(e) => format!("snap error: {e:?}"),
                }
            }
            "rollback" => {
                let name = parts.next().unwrap_or("snap0");
                match storage::persistent_rollback(name) {
                    Ok(()) => format!("Rolled back persistent AQFS v3 to snapshot '{name}'"),
                    Err(e) => format!("rollback error: {e:?}"),
                }
            }
            "cpu" => {
                let (ran, total) = smp::dispatch_ap_work(8);
                format!(
                    "SMP {}/{} online | dispatched=8 ap_completed={} total_ap_tasks={}",
                    smp::online_cpus(),
                    smp::total_cpus(),
                    ran,
                    total
                )
            }
            "pci" => {
                let mut list = String::new();
                for d in pci::devices().iter().take(6) {
                    if !list.is_empty() {
                        list.push_str(" · ");
                    }
                    list.push_str(&format!("{:04x}:{:04x}({})", d.vendor_id, d.device_id, d.class_name()));
                }
                format!("PCIe({}): {}", pci::devices().len(), list)
            }
            "scheme" => {
                let url = parts.next().unwrap_or("sys:version");
                match storage::scheme_read(url, CAP_ALL) {
                    Ok(b) => String::from_utf8_lossy(&b).replace('\n', " | "),
                    Err(e) => format!("scheme({url}) error: {e:?}"),
                }
            }
            "curl" => {
                let host = parts.next().unwrap_or("ammqr.org");
                let path = parts.next().unwrap_or("/api/v1/health");
                match net::https_get(host, 443, path) {
                    Ok((cert, resp)) => {
                        let snippet = String::from_utf8_lossy(&resp.body[..resp.body.len().min(96)]).replace('\n', " ");
                        format!("TLS1.3+CA({}) HTTP {} ({}B): {}", cert.matched_name, resp.status_code, resp.body.len(), snippet)
                    }
                    Err(e) => format!("TLS1.3 fetch error: {e:?}"),
                }
            }
            _ => format!("Unknown command '{verb}'. Type 'help'."),
        };

        let display_out = if let Some((dest, append)) = redirect {
            let mut final_bytes = if append {
                let mut prev = storage::persistent_read(dest).unwrap_or_default();
                if !prev.is_empty() && !prev.ends_with(b"\n") {
                    prev.push(b'\n');
                }
                prev
            } else {
                Vec::new()
            };
            final_bytes.extend_from_slice(out.as_bytes());
            match storage::persistent_write(dest, &final_bytes) {
                Ok(()) => format!(
                    "{} {} B -> {dest} (AQFS v3 committed)",
                    if append { "Appended" } else { "Redirected" },
                    out.len()
                ),
                Err(e) => format!("redirect error({dest}): {e:?}"),
            }
        } else {
            out
        };

        self.term_lines.push(display_out.clone());
        if self.term_lines.len() > 28 {
            let drain = self.term_lines.len() - 28;
            self.term_lines.drain(0..drain);
        }
        display_out
    }

    pub fn load_atlas_live(&mut self, host_or_url: &str, viewport_w: i32, push_hist: bool) {
        let trimmed = host_or_url.trim();
        let no_scheme = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or(trimmed);
        let (host, path) = match no_scheme.split_once('/') {
            Some((h, p)) => (h, format!("/{p}")),
            None => (no_scheme, String::from("/")),
        };
        let html = match net::https_get(host, 443, &path) {
            Ok((_, resp)) => String::from_utf8_lossy(&resp.body).into_owned(),
            Err(_) => format!(
                "<!doctype html><html><head><title>Offline</title></head><body style=\"background:#FFFFFF;color:#0F172A;padding:24px;\"><h2>Unable to reach https://{host}{path}</h2><p>Check bare-metal network connection.</p></body></html>"
            ),
        };
        let full = format!("https://{host}{path}");
        let (_, rendered) =
            render_html_document(&html, &[], &BTreeMap::new(), &full, viewport_w.max(360));
        self.atlas_url = full.clone();
        self.atlas_render = rendered;
        self.atlas_scroll = 0;
        self.recompute_atlas_find();
        if push_hist {
            self.atlas_history.truncate(self.atlas_hist_pos + 1);
            self.atlas_history.push(full);
            self.atlas_hist_pos = self.atlas_history.len().saturating_sub(1);
        }
    }

    pub fn recompute_atlas_find(&mut self) {
        if self.atlas_find_query.is_empty() {
            self.atlas_find_matches = 0;
            return;
        }
        let needle = self.atlas_find_query.to_ascii_lowercase();
        self.atlas_find_matches = self
            .atlas_render
            .paint_ops
            .iter()
            .filter(|op| matches!(op, PaintOp::DrawText { text, .. } if text.to_ascii_lowercase().contains(&needle)))
            .count();
    }

    pub fn on_action(&mut self, action: KeyAction, viewport_w: i32) -> bool {
        match action {
            KeyAction::CtrlC => {
                if self.active_app == BareMetalApp::Terminal {
                    self.term_input.clear();
                    self.term_lines.push(String::from("^C"));
                    return true;
                }
                false
            }
            KeyAction::CtrlS => {
                if self.active_app == BareMetalApp::Notes {
                    let ok = storage::persistent_write(&self.notes_path, self.notes_buf.as_bytes()).is_ok();
                    self.notes_status = if ok {
                        format!("Saved {} B to {} (AQFS v3)", self.notes_buf.len(), self.notes_path)
                    } else {
                        String::from("Save failed (no writable disk)")
                    };
                    return true;
                }
                false
            }
            KeyAction::CtrlF if self.active_app == BareMetalApp::Atlas => {
                self.atlas_find_open = !self.atlas_find_open;
                self.atlas_url_editing = false;
                true
            }
            KeyAction::CtrlL if self.active_app == BareMetalApp::Atlas => {
                self.atlas_url_editing = true;
                self.atlas_find_open = false;
                self.atlas_url.clear();
                true
            }
            KeyAction::Up => {
                if self.active_app == BareMetalApp::Terminal && !self.term_history.is_empty() {
                    let next = match self.term_hist_idx {
                        None => self.term_history.len() - 1,
                        Some(0) => 0,
                        Some(i) => i - 1,
                    };
                    self.term_hist_idx = Some(next);
                    self.term_input = self.term_history[next].clone();
                    return true;
                }
                if self.active_app == BareMetalApp::Atlas {
                    self.atlas_scroll = (self.atlas_scroll - 60).max(0);
                    return true;
                }
                false
            }
            KeyAction::Down => {
                if self.active_app == BareMetalApp::Terminal
                    && let Some(i) = self.term_hist_idx
                {
                    if i + 1 < self.term_history.len() {
                        self.term_hist_idx = Some(i + 1);
                        self.term_input = self.term_history[i + 1].clone();
                    } else {
                        self.term_hist_idx = None;
                        self.term_input.clear();
                    }
                    return true;
                }
                if self.active_app == BareMetalApp::Atlas {
                    self.atlas_scroll = (self.atlas_scroll + 60).min(self.atlas_render.content_height.max(0));
                    return true;
                }
                false
            }
            KeyAction::Char(ch) => self.on_key(ch, viewport_w),
            _ => false,
        }
    }

    pub fn on_key(&mut self, ch: char, viewport_w: i32) -> bool {
        if ch == '\t' {
            self.atlas_url_editing = false;
            self.atlas_find_open = false;
            self.active_app = match self.active_app {
                BareMetalApp::Terminal => BareMetalApp::Files,
                BareMetalApp::Files => BareMetalApp::Notes,
                BareMetalApp::Notes => BareMetalApp::Atlas,
                BareMetalApp::Atlas => BareMetalApp::Settings,
                BareMetalApp::Settings => BareMetalApp::Hardware,
                BareMetalApp::Hardware => BareMetalApp::Terminal,
            };
            return true;
        }
        if self.active_app == BareMetalApp::Atlas && self.atlas_find_open {
            match ch {
                '\x1B' => self.atlas_find_open = false,
                '\x08' | '\x7F' => { self.atlas_find_query.pop(); self.recompute_atlas_find(); }
                c if (c.is_ascii_graphic() || c == ' ') && self.atlas_find_query.len() < 48 => {
                    self.atlas_find_query.push(c);
                    self.recompute_atlas_find();
                }
                _ => {}
            }
            return true;
        }
        if self.active_app == BareMetalApp::Atlas && self.atlas_url_editing {
            match ch {
                '\x1B' => self.atlas_url_editing = false,
                '\x08' | '\x7F' => { self.atlas_url.pop(); }
                '\n' | '\r' => {
                    self.atlas_url_editing = false;
                    let u = self.atlas_url.clone();
                    self.load_atlas_live(&u, viewport_w, true);
                }
                c if c.is_ascii_graphic() && self.atlas_url.len() < 96 => self.atlas_url.push(c),
                _ => {}
            }
            return true;
        }
        if self.active_app == BareMetalApp::Notes {
            match ch {
                '\x08' | '\x7F' => { self.notes_buf.pop(); }
                '\n' | '\r' => { self.notes_buf.push('\n'); }
                c if (c.is_ascii_graphic() || c == ' ') && self.notes_buf.len() < 2048 => {
                    self.notes_buf.push(c);
                }
                _ => return false,
            }
            self.notes_status = String::from("Modified (Ctrl+S to save)");
            return true;
        }
        if self.active_app == BareMetalApp::Terminal {
            match ch {
                '\x08' | '\x7F' => { self.term_input.pop(); }
                '\n' | '\r' => {
                    let cmd = core::mem::take(&mut self.term_input);
                    let _ = self.exec_shell_cmd(&cmd);
                }
                c if (c.is_ascii_graphic() || c == ' ') && self.term_input.len() < 112 => {
                    self.term_input.push(c);
                }
                _ => return false,
            }
            return true;
        }
        match ch {
            'l' | 'L' if self.active_app == BareMetalApp::Atlas => {
                self.atlas_url_editing = true;
                self.atlas_url.clear();
                true
            }
            'j' | 'J' if self.active_app == BareMetalApp::Atlas => {
                self.atlas_scroll = (self.atlas_scroll + 60).min(self.atlas_render.content_height.max(0));
                true
            }
            'k' | 'K' if self.active_app == BareMetalApp::Atlas => {
                self.atlas_scroll = (self.atlas_scroll - 60).max(0);
                true
            }
            't' | 'T' => {
                self.cycle_theme_mode();
                let _ = self.save_persistent_system_config();
                true
            }
            _ => false,
        }
    }

    pub fn on_pointer(&mut self, x: usize, y: usize, left_down: bool, was_down: bool, w: usize, h: usize) {
        let ww = w.saturating_sub(72);
        let wh = h.saturating_sub(112);
        let wx = self.win_x.min(w.saturating_sub(ww.min(w)));
        let wy = self.win_y.min(h.saturating_sub(wh.min(h)).max(32));

        if !left_down {
            self.dragging = false;
            return;
        }
        if self.dragging {
            let nx = (x as isize - self.drag_off_x).clamp(8, (w.saturating_sub(160)) as isize) as usize;
            let ny = (y as isize - self.drag_off_y).clamp(32, (h.saturating_sub(140)) as isize) as usize;
            self.win_x = nx;
            self.win_y = ny;
            return;
        }
        if !was_down {
            // Title bar drag start
            if x >= wx && x < wx + ww && y >= wy && y < wy + 33 {
                self.dragging = true;
                self.drag_off_x = x as isize - wx as isize;
                self.drag_off_y = y as isize - wy as isize;
                return;
            }
            self.on_click(x, y, w, h);
        }
    }

    pub fn on_click(&mut self, x: usize, y: usize, w: usize, h: usize) {
        // 1. Floating Bottom Slate Pill Dock (6 apps with Fluent 48x48 icons)
        let dock_w = 576usize.min(w.saturating_sub(40));
        let dock_x = (w.saturating_sub(dock_w)) / 2;
        let dock_y = h.saturating_sub(62);
        if y >= dock_y && x >= dock_x && x < dock_x + dock_w {
            let idx = ((x - dock_x) * 6) / dock_w.max(1);
            if let Some(&app) = BareMetalApp::ALL.get(idx) {
                self.active_app = app;
                self.atlas_url_editing = false;
            }
            return;
        }
        // 2. Top-right detached Floating Capsule (1-click Tri-Mode Day -> Night -> Midnight)
        if y < 40 && x + 230 >= w {
            self.cycle_theme_mode();
            let _ = self.save_persistent_system_config();
            return;
        }

        let ww = w.saturating_sub(72);
        let wx = self.win_x.min(w.saturating_sub(ww.min(w)));
        let wy = self.win_y.min(h.saturating_sub(140).max(46));
        let cx = wx + 20;
        let cy = wy + 52;
        let cw = ww.saturating_sub(40);

        match self.active_app {
            BareMetalApp::Files => {
                // Toolbar buttons at cy..cy+24: [+ New] [Snapshot] [Rollback] [Delete]
                if y >= cy && y <= cy + 26 {
                    if x >= cx && x < cx + 95 {
                        let p = format!("/home/note_{}.txt", storage::persistent_list().len() + 1);
                        let _ = storage::persistent_write(&p, b"Created from Bare-Metal Files");
                        self.selected_file = Some(p.clone());
                        self.file_preview = String::from("Created from Bare-Metal Files");
                    } else if x >= cx + 102 && x < cx + 200 {
                        let _ = storage::persistent_snapshot("user_snap");
                        self.file_preview = String::from("Snapshot 'user_snap' committed to NVMe AQFS v3!");
                    } else if x >= cx + 208 && x < cx + 305 {
                        let _ = storage::persistent_rollback("user_snap");
                        self.file_preview = String::from("Rolled back AQFS v3 to 'user_snap'!");
                    } else if x >= cx + 312 && x < cx + 390
                        && let Some(ref sel) = self.selected_file
                    {
                        let _ = storage::persistent_delete(sel);
                        self.selected_file = None;
                        self.file_preview = String::from("Deleted file.");
                    }
                    return;
                }
                // File rows start at cy + 38
                if y >= cy + 38 {
                    let row_idx = (y - (cy + 38)) / 22;
                    let entries = storage::persistent_list();
                    if let Some(e) = entries.get(row_idx) {
                        self.selected_file = Some(e.path.clone());
                        self.file_preview = storage::persistent_read(&e.path)
                            .map(|b| String::from_utf8_lossy(&b).into_owned())
                            .unwrap_or_else(|_| String::from("(binary/unreadable)"));
                    }
                }
            }
            BareMetalApp::Notes => {
                if y >= cy && y <= cy + 26 && x >= cx && x < cx + 110 {
                    let _ = self.on_action(KeyAction::CtrlS, cw as i32);
                }
            }
            BareMetalApp::Settings => {
                // Card 1: Appearance -> Tri-Mode (`Day` / `Night` / `Midnight`) segmented control at `cy + 58..cy + 94`
                let card_w = cw.min(580);
                if y >= cy + 56 && y <= cy + 96 && x >= cx + 16 && x < cx + card_w - 16 {
                    let seg_w = (card_w.saturating_sub(32)) / 3;
                    let mi = ((x - (cx + 16)) / seg_w.max(1)).min(2);
                    self.set_theme_mode(BareMetalThemeMode::ALL[mi]);
                    let _ = self.save_persistent_system_config();
                    return;
                }
                // Card 1: 6 Accent color dots at `cy + 114..cy + 146`
                if y >= cy + 110 && y <= cy + 148 && x >= cx + 16 && x < cx + 16 + 6 * 40 {
                    let ai = ((x - (cx + 16)) / 40).min(BAREMETAL_ACCENTS.len() - 1);
                    self.accent_idx = ai;
                    let _ = self.save_persistent_system_config();
                    return;
                }
                // Card 2: Keyboard Layout toggle (`cy + 196..cy + 234`)
                if y >= cy + 192 && y <= cy + 238 && x >= cx && x < cx + card_w {
                    self.turkish_q = !self.turkish_q;
                    let _ = self.save_persistent_system_config();
                }
            }
            BareMetalApp::Atlas => {
                // Back [<] / Forward [>] buttons at cx..cx+54
                if y >= cy && y <= cy + 28 {
                    if x >= cx && x < cx + 26 && self.atlas_hist_pos > 0 {
                        self.atlas_hist_pos -= 1;
                        let u = self.atlas_history[self.atlas_hist_pos].clone();
                        self.load_atlas_live(&u, cw as i32, false);
                        return;
                    }
                    if x >= cx + 28 && x < cx + 54 && self.atlas_hist_pos + 1 < self.atlas_history.len() {
                        self.atlas_hist_pos += 1;
                        let u = self.atlas_history[self.atlas_hist_pos].clone();
                        self.load_atlas_live(&u, cw as i32, false);
                        return;
                    }
                }
                // Live clickable `hit_targets` inside Atlas viewport!
                let vy = cy + 34;
                if y >= vy && x >= cx && x < cx + cw {
                    let doc_x = (x - cx) as i32;
                    let doc_y = (y - vy) as i32 + self.atlas_scroll;
                    let clicked = self.atlas_render.hit_targets.iter().find_map(|ht| {
                        if doc_x >= ht.x && doc_x <= ht.x + ht.w && doc_y >= ht.y && doc_y <= ht.y + ht.h {
                            ht.href.clone()
                        } else {
                            None
                        }
                    });
                    if let Some(href) = clicked {
                        self.load_atlas_live(&href, cw as i32, true);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn render(&self, gop: &mut DirectGopCanvas, tx: &mut KernelTextEngine, cursor_x: usize, cursor_y: usize) {
        let w = gop.width;
        let h = gop.height;
        let (_, acc_light, acc_dark) = BAREMETAL_ACCENTS[self.accent_idx % BAREMETAL_ACCENTS.len()];
        let (panel, card, bar, border, border_a, ink, sub, accent, ink_on_acc, wp_preset) =
            match self.theme_mode {
                BareMetalThemeMode::Day => (
                    0xF5F8FCu32,
                    0xFFFFFFu32,
                    0xEEF3F9u32,
                    0xCBD5E1u32,
                    195u8,
                    0x0F172Au32,
                    0x475569u32,
                    acc_light,
                    0xFFFFFFu32,
                    1u8,
                ),
                BareMetalThemeMode::Night => (
                    0x161B24u32,
                    0x1E2532u32,
                    0x121720u32,
                    0xCBD5E1u32,
                    48u8,
                    0xF8FAFCu32,
                    0x94A3B8u32,
                    acc_dark,
                    0x071320u32,
                    0u8,
                ),
                BareMetalThemeMode::Midnight => (
                    0x06070Au32,
                    0x0E1016u32,
                    0x090A0Fu32,
                    acc_dark,
                    92u8,
                    0xFFFFFFu32,
                    0x94A3B8u32,
                    acc_dark,
                    0x071320u32,
                    2u8,
                ),
            };

        // Smooth ambient silk wallpaper backdrop (zero flat solid boxes!)
        ammqr_hal::fb_fill_silk_wallpaper(0, 0, w as u32, h as u32, 0, wp_preset);
        if self.theme_mode == BareMetalThemeMode::Day {
            gop.fill_rounded(0, 0, w, h, 0, 0xE6EEF8, 175);
        } else if self.theme_mode == BareMetalThemeMode::Midnight {
            gop.fill_rounded(0, 0, w, h, 0, 0x030408, 185);
        }

        // Detached Forest OS × Canvas OS Floating Top Capsules (`r=14`)
        let kbd_lbl = if self.turkish_q { "TR-Q" } else { "EN" };
        let top_l = format!(
            "Ammqr OS  ·  {}  ·  SMP {}/{}  ·  {}",
            self.active_app.title(),
            smp::online_cpus(),
            smp::total_cpus(),
            kbd_lbl
        );
        let lp_w = (top_l.len() * 7 + 36).clamp(240, w.saturating_sub(280));
        gop.fill_rounded(12, 8, lp_w, 28, 14, bar, 232);
        gop.draw_rounded_border(12, 8, lp_w, 28, 14, border, border_a);
        tx.draw(AaFontKind::SansSemiBold, 12, 26, 15, &top_l, ink, 252);

        // Right floating capsule: Tri-Mode pill (`Day`/`Night`/`Midnight [T]`) + Hardware UTC RTC
        let mode_lbl = format!("{} [T]", self.theme_mode.label());
        let dt_str = time::format_utc_datetime();
        let rp_w = 248usize.min(w.saturating_sub(24));
        let rp_x = w.saturating_sub(rp_w + 12);
        gop.fill_rounded(rp_x, 8, rp_w, 28, 14, bar, 232);
        gop.draw_rounded_border(rp_x, 8, rp_w, 28, 14, border, border_a);
        gop.fill_rounded(rp_x + 6, 12, 76, 20, 10, accent, 238);
        tx.draw(AaFontKind::SansSemiBold, 10, (rp_x + 14) as i32, 16, &mode_lbl, ink_on_acc, 255);
        tx.draw(AaFontKind::MonoRegular, 11, (rp_x + 90) as i32, 16, &dt_str, ink, 245);

        // Rounded Spatial Frosted Window (`r=14`) with soft drop shadow & traffic lights
        let ww = w.saturating_sub(72);
        let wh = h.saturating_sub(124);
        let wx = self.win_x.min(w.saturating_sub(ww.min(w)));
        let wy = self.win_y.min(h.saturating_sub(wh.min(h)).max(46));
        gop.fill_rounded(wx + 3, wy + 6, ww, wh, 16, 0x020612, if self.light_theme { 44 } else { 115 });
        gop.fill_rounded(wx, wy, ww, wh, 14, panel, 244);
        gop.draw_rounded_border(wx, wy, ww, wh, 14, border, border_a);
        // Clean title bar with macOS/Slate traffic lights
        gop.fill_rounded(wx + 14, wy + 13, 12, 12, 6, 0xFF5F56, 255);
        gop.fill_rounded(wx + 32, wy + 13, 12, 12, 6, 0xFFBD2E, 255);
        gop.fill_rounded(wx + 50, wy + 13, 12, 12, 6, 0x27C93F, 255);
        tx.draw(AaFontKind::SansSemiBold, 13, (wx + 74) as i32, (wy + 11) as i32, self.active_app.title(), ink, 255);
        gop.fill_rounded(wx + 12, wy + 38, ww.saturating_sub(24), 1, 0, border, border_a);

        let cx = wx + 20;
        let cy = wy + 52;
        let cw = ww.saturating_sub(40);
        let ch = wh.saturating_sub(64);

        match self.active_app {
            BareMetalApp::Terminal => {
                let mut ly = cy as i32;
                let max_lines = (ch / 19).saturating_sub(2);
                let start = self.term_lines.len().saturating_sub(max_lines);
                for line in &self.term_lines[start..] {
                    tx.draw(AaFontKind::MonoRegular, 12, cx as i32, ly, line, ink, 245);
                    ly += 19;
                }
                let prompt = format!("ammar@{}:~$ {}_", self.hostname, self.term_input);
                tx.draw(AaFontKind::MonoRegular, 12, cx as i32, (wy + wh - 28) as i32, &prompt, accent, 255);
            }
            BareMetalApp::Files => {
                // Rounded action toolbar pills
                for (bx, bw, lbl) in [(cx, 92, "+ New File"), (cx + 100, 96, "Snapshot"), (cx + 204, 96, "Rollback"), (cx + 308, 78, "Delete")] {
                    gop.fill_rounded(bx, cy, bw, 26, 8, card, 250);
                    gop.draw_rounded_border(bx, cy, bw, 26, 8, border, border_a);
                    tx.draw(AaFontKind::SansSemiBold, 11, (bx + 10) as i32, (cy + 7) as i32, lbl, accent, 250);
                }
                let entries = storage::persistent_list();
                let mut ly = (cy + 38) as i32;
                for e in entries.iter().take(14) {
                    let is_sel = self.selected_file.as_deref() == Some(e.path.as_str());
                    if is_sel {
                        gop.fill_rounded(cx, ly as usize - 2, cw / 2, 22, 6, card, 250);
                        gop.draw_rounded_border(cx, ly as usize - 2, cw / 2, 22, 6, accent, 160);
                    }
                    let row = format!("{} ({}B)", e.path, e.size);
                    tx.draw(AaFontKind::MonoRegular, 12, (cx + 8) as i32, ly, &row, if is_sel { accent } else { ink }, 245);
                    ly += 22;
                }
                // Right rounded preview card
                let px = cx + cw / 2 + 12;
                gop.fill_rounded(px, cy + 36, cw / 2 - 12, ch.saturating_sub(42), 10, card, 250);
                gop.draw_rounded_border(px, cy + 36, cw / 2 - 12, ch.saturating_sub(42), 10, border, border_a);
                tx.draw(AaFontKind::SansSemiBold, 12, (px + 12) as i32, (cy + 46) as i32, "Preview", accent, 250);
                tx.draw(AaFontKind::MonoRegular, 11, (px + 12) as i32, (cy + 70) as i32, &self.file_preview, ink, 240);
            }
            BareMetalApp::Notes => {
                gop.fill_rounded(cx, cy, 112, 26, 8, accent, 255);
                tx.draw(AaFontKind::SansSemiBold, 11, (cx + 12) as i32, (cy + 7) as i32, "Save [Ctrl+S]", ink_on_acc, 255);
                let hdr = format!("{}  ·  {}", self.notes_path, self.notes_status);
                tx.draw(AaFontKind::MonoRegular, 11, (cx + 126) as i32, (cy + 7) as i32, &hdr, sub, 240);
                let mut ly = (cy + 40) as i32;
                for line in self.notes_buf.lines().take(20) {
                    tx.draw(AaFontKind::MonoRegular, 12, cx as i32, ly, line, ink, 250);
                    ly += 19;
                }
                tx.draw(AaFontKind::MonoRegular, 12, cx as i32, ly, "_", accent, 255);
            }
            BareMetalApp::Atlas => {
                // Rounded Back / Forward + URL bar
                gop.fill_rounded(cx, cy, 26, 28, 8, card, 250);
                gop.draw_rounded_border(cx, cy, 26, 28, 8, border, border_a);
                tx.draw(AaFontKind::SansSemiBold, 12, (cx + 8) as i32, (cy + 7) as i32, "<", ink, 250);
                gop.fill_rounded(cx + 30, cy, 26, 28, 8, card, 250);
                gop.draw_rounded_border(cx + 30, cy, 26, 28, 8, border, border_a);
                tx.draw(AaFontKind::SansSemiBold, 12, (cx + 38) as i32, (cy + 7) as i32, ">", ink, 250);
                let ux = cx + 62;
                let uw = cw.saturating_sub(62);
                gop.fill_rounded(ux, cy, uw, 28, 8, card, 250);
                gop.draw_rounded_border(ux, cy, uw, 28, 8, if self.atlas_url_editing { accent } else { border }, if self.atlas_url_editing { 230 } else { border_a });
                let udisp = if self.atlas_url_editing {
                    format!("https://{}|", self.atlas_url)
                } else if self.atlas_find_open {
                    format!("Find [Ctrl+F]: {}| ({} matches)", self.atlas_find_query, self.atlas_find_matches)
                } else {
                    format!("{}  (L: URL · Ctrl+F: Find · Click links)", self.atlas_url)
                };
                tx.draw(AaFontKind::MonoRegular, 11, (ux + 10) as i32, (cy + 8) as i32, &udisp, ink, 250);

                let vx = cx;
                let vy = cy + 36;
                let vh = ch.saturating_sub(38);
                gop.fill_rounded(vx, vy, cw, vh, 10, self.atlas_render.page_bg.to_u32(), 255);
                for op in &self.atlas_render.paint_ops {
                    match op {
                        PaintOp::FillRect { x, y, w: rw, h: rh, color } => {
                            let sy = (vy as i32) + *y - self.atlas_scroll;
                            if sy >= vy as i32 && sy + *rh <= (vy + vh) as i32 && *rw > 0 && *rh > 0 {
                                gop.fill_rect(vx + (*x).max(0) as usize, sy as usize, (*rw as usize).min(cw), *rh as usize, color.to_u32());
                            }
                        }
                        PaintOp::FillRoundedRect { x, y, w: rw, h: rh, radius, color } => {
                            let sy = (vy as i32) + *y - self.atlas_scroll;
                            if sy >= vy as i32 && sy + *rh <= (vy + vh) as i32 && *rw > 0 && *rh > 0 {
                                gop.fill_rounded(vx + (*x).max(0) as usize, sy as usize, (*rw as usize).min(cw), *rh as usize, (*radius).max(0) as usize, color.to_u32(), 255);
                            }
                        }
                        PaintOp::FillLinearGradient { x, y, w: rw, h: rh, from, .. } => {
                            let sy = (vy as i32) + *y - self.atlas_scroll;
                            if sy >= vy as i32 && sy + *rh <= (vy + vh) as i32 && *rw > 0 && *rh > 0 {
                                gop.fill_rect(vx + (*x).max(0) as usize, sy as usize, (*rw as usize).min(cw), *rh as usize, from.to_u32());
                            }
                        }
                        PaintOp::StrokeRoundedBorder { x, y, w: rw, h: rh, radius, color, .. } => {
                            let sy = (vy as i32) + *y - self.atlas_scroll;
                            if sy >= vy as i32 && sy + *rh <= (vy + vh) as i32 && *rw > 1 && *rh > 1 {
                                gop.draw_rounded_border(vx + (*x).max(0) as usize, sy as usize, (*rw as usize).min(cw), *rh as usize, (*radius).max(0) as usize, color.to_u32(), 255);
                            }
                        }
                        PaintOp::DrawInput { x, y, w: rw, h: rh, placeholder, bg, border: bcol, color, .. } => {
                            let sy = (vy as i32) + *y - self.atlas_scroll;
                            if sy >= vy as i32 && sy + *rh <= (vy + vh) as i32 && *rw > 4 && *rh > 4 {
                                gop.fill_rounded(vx + (*x).max(0) as usize, sy as usize, (*rw as usize).min(cw), *rh as usize, 6, bg.to_u32(), 255);
                                gop.draw_rounded_border(vx + (*x).max(0) as usize, sy as usize, (*rw as usize).min(cw), *rh as usize, 6, bcol.to_u32(), 255);
                                tx.draw(AaFontKind::SansRegular, 11, (vx as i32) + *x + 8, sy + 7, placeholder, color.to_u32(), 220);
                            }
                        }
                        PaintOp::DrawText { x, y, text, color, font_size, bold, .. } => {
                            let sy = (vy as i32) + *y - self.atlas_scroll;
                            if sy >= (vy as i32) + 2 && sy + (*font_size as i32) <= (vy + vh) as i32 {
                                let fk = if *bold { AaFontKind::SansSemiBold } else { AaFontKind::SansRegular };
                                tx.draw(fk, (*font_size).clamp(11, 24), (vx as i32) + *x, sy, text, color.to_u32(), 250);
                            }
                        }
                        _ => {}
                    }
                }
            }
            BareMetalApp::Settings => {
                // Grouped Slate × HitOS Bento Cards persisted to NVMe `/etc/system.conf`
                let card_w = cw.min(580);
                tx.draw(AaFontKind::SansSemiBold, 16, cx as i32, cy as i32, "Appearance & System Settings", ink, 255);
                tx.draw(AaFontKind::SansRegular, 11, cx as i32, (cy + 20) as i32, "Saved atomically to /etc/system.conf on NVMe AQFS v3", sub, 235);

                // Card 1: Appearance Mode (`Day` / `Night` / `Midnight`) + 6 Accent Swatches
                gop.fill_rounded(cx, cy + 44, card_w, 116, 12, card, 250);
                gop.draw_rounded_border(cx, cy + 44, card_w, 116, 12, border, border_a);
                let seg_w = (card_w.saturating_sub(32)) / 3;
                for (mi, m) in BareMetalThemeMode::ALL.iter().enumerate() {
                    let sx = cx + 16 + mi * seg_w;
                    let sel = self.theme_mode == *m;
                    gop.fill_rounded(sx + 2, cy + 58, seg_w.saturating_sub(6), 34, 9, if sel { accent } else { bar }, 252);
                    if !sel {
                        gop.draw_rounded_border(sx + 2, cy + 58, seg_w.saturating_sub(6), 34, 9, border, border_a);
                    }
                    tx.draw(AaFontKind::SansSemiBold, 12, (sx + 16) as i32, (cy + 68) as i32, m.label(), if sel { ink_on_acc } else { ink }, 255);
                }
                for (ai, &(aname, al, ad)) in BAREMETAL_ACCENTS.iter().enumerate() {
                    let ax = cx + 16 + ai * 40;
                    let col = if self.light_theme { al } else { ad };
                    let sel = self.accent_idx == ai;
                    if sel {
                        gop.draw_rounded_border(ax, cy + 112, 28, 28, 14, ink, 240);
                    }
                    gop.fill_rounded(ax + 4, cy + 116, 20, 20, 10, col, 255);
                    if sel {
                        let lbl = format!("Accent: {aname}");
                        tx.draw(AaFontKind::SansRegular, 11, (cx + 16 + 6 * 40 + 12) as i32, (cy + 120) as i32, &lbl, sub, 240);
                    }
                }

                // Card 2: Input, Identity & Security
                gop.fill_rounded(cx, cy + 178, card_w, 134, 12, card, 250);
                gop.draw_rounded_border(cx, cy + 178, card_w, 134, 12, border, border_a);
                let k_btn = format!("Keyboard Layout:   {}   [Click to Toggle]", if self.turkish_q { "TR-Q (Turkish)" } else { "EN-US" });
                gop.fill_rounded(cx + 14, cy + 194, card_w.saturating_sub(28), 32, 8, bar, 248);
                tx.draw(AaFontKind::SansSemiBold, 12, (cx + 26) as i32, (cy + 203) as i32, &k_btn, ink, 250);
                let h_row = format!("Hostname:          {}   |   Font: Plus Jakarta Sans + JetBrains Mono", self.hostname);
                let s_row = format!("Shadow Auth Vault: {}", if storage::persistent_read(SHADOW_VAULT_PATH).is_ok() { "SEALED ON DISK (/etc/shadow.aq)" } else { "Not set (run 'passwd <pin>' in Terminal)" });
                tx.draw(AaFontKind::MonoRegular, 11, (cx + 16) as i32, (cy + 242) as i32, &h_row, sub, 245);
                tx.draw(AaFontKind::MonoRegular, 11, (cx + 16) as i32, (cy + 268) as i32, &s_row, sub, 245);
            }
            BareMetalApp::Hardware => {
                let nv = nvme::info();
                let ah = ahci::info();
                let e1 = e1000::info();
                let xh = xhci::info();
                let vg = virtio_gpu::info();
                let vi = virtio_input::info();
                let hd = audio_hda::info();
                let rows = [
                    format!("NVMe PCIe:    present={} v{}.{} sectors={} model={}", nv.present, nv.version_major, nv.version_minor, nv.capacity_sectors, nv.model_str()),
                    format!("AHCI SATA:    present={} port={} sectors={}", ah.present, ah.active_port, ah.capacity_sectors),
                    format!("Intel e1000:  present={} link={} mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}", e1.present, e1.link_up, e1.mac[0], e1.mac[1], e1.mac[2], e1.mac[3], e1.mac[4], e1.mac[5]),
                    format!("USB 3.0 xHCI: present={} run={} hci={:#x} slots={} ports={} conn={}", xh.present, xh.running, xh.hci_version, xh.max_slots, xh.max_ports, xh.connected_ports),
                    format!("VirtIO-GPU:   present={} {}x{} scanout={} flushes={}", vg.present, vg.display_width, vg.display_height, vg.scanout_ready, vg.flushes),
                    format!("VirtIO-Input: present={} devices={} events={}", vi.present, vi.device_count, vi.events_polled),
                    format!("Intel HDA:    present={} v{}.{} corb={} run={} verbs={}", hd.present, hd.version_major, hd.version_minor, hd.corb_rirb_ok, hd.stream_running, hd.verbs_sent),
                    format!("SMP & RTC:    {}/{} CPUs | AP Tasks={} | {}", smp::online_cpus(), smp::total_cpus(), smp::ap_tasks_executed_total(), time::format_utc_datetime()),
                    format!("AQFS v3 Disk: backend={} stats={:?} VirtIO-Blk={}", storage::persistent_backend_name(), storage::persistent_stats(), virtio::blk_device_count()),
                ];
                let mut ly = cy as i32;
                for r in &rows {
                    tx.draw(AaFontKind::MonoRegular, 12, cx as i32, ly, r, ink, 245);
                    ly += 22;
                }
            }
        }

        // Slate Desktop One Floating Bottom Pill Dock with Embedded 48×48 Fluent App Icons!
        let dock_w = 576usize.min(w.saturating_sub(40));
        let dock_x = (w.saturating_sub(dock_w)) / 2;
        let dock_y = h.saturating_sub(62);
        gop.fill_rounded(dock_x + 2, dock_y + 4, dock_w, 50, 18, 0x020612, if self.light_theme { 36 } else { 110 });
        gop.fill_rounded(dock_x, dock_y, dock_w, 50, 18, bar, 236);
        gop.draw_rounded_border(dock_x, dock_y, dock_w, 50, 18, border, border_a);
        let slot_w = dock_w / 6;
        for (i, app) in BareMetalApp::ALL.iter().enumerate() {
            let sx = dock_x + i * slot_w;
            let active = *app == self.active_app;
            let (icon_idx, lbl) = match app {
                BareMetalApp::Terminal => (4usize, "Term"),
                BareMetalApp::Files => (0, "Files"),
                BareMetalApp::Notes => (2, "Notes"),
                BareMetalApp::Atlas => (1, "Atlas"),
                BareMetalApp::Settings => (6, "Prefs"),
                BareMetalApp::Hardware => (7, "HW"),
            };
            if active {
                gop.fill_rounded(sx + 6, dock_y + 5, slot_w.saturating_sub(12), 40, 12, accent, if self.light_theme { 44 } else { 58 });
                gop.draw_rounded_border(sx + 6, dock_y + 5, slot_w.saturating_sub(12), 40, 12, accent, 175);
                gop.fill_rounded(sx + slot_w / 2 - 8, dock_y + 45, 16, 3, 2, accent, 255);
            }
            gop.blend_fluent_icon(icon_idx, sx + 10, dock_y + 11, 26);
            tx.draw(
                AaFontKind::SansSemiBold,
                11,
                (sx + 40) as i32,
                (dock_y + 18) as i32,
                lbl,
                if active { accent } else { ink },
                252,
            );
        }

        // Crisp Anti-Aliased Cursor Pointer
        let cx_p = cursor_x.min(w.saturating_sub(10));
        let cy_p = cursor_y.min(h.saturating_sub(10));
        gop.fill_rounded(cx_p, cy_p, 10, 10, 5, 0xFFFFFF, 255);
        gop.draw_rounded_border(cx_p, cy_p, 10, 10, 5, accent, 255);
    }
}
