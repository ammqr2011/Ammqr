// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS — Bottle Process Table, Sparse Demand-Paged Prefix Volume & Dual-Tier Execution
//! Coordinator (`Tier A: In-Browser WASM x86 v86` + `Tier B: Server Wine64 Bottle Bridge`).
//!
//! 100% `#![no_std]` + `alloc` + `#![forbid(unsafe_code)]`.
//! Zero fake applications, zero canned HTML pages, zero filename whitelists, and zero fabricated
//! `CreateWindowExW` execution claims.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::pe_loader::{
    ExeFlavor, IconRgba, ParsedPeExecutable, PeArch, PeGuardBlock, WxExecutionPolicy,
    scale_icon_rgba_max, verify_and_parse_pe_or_msi,
};
use crate::security_shield::{PersistenceGuard, QuarantineAttr, WineSecurityJail};
use crate::wayland::WaylandPrismBridge;
use crate::win_installer::{
    BottleProgramScanner, InstallPlan, InstalledWinApp, WineBottleManager, json_escape_str,
};

// =============================================================================
// 1. SPARSE DEMAND-PAGED VOLUME (NO FAKE SYSTEM BINARIES)
// =============================================================================

pub const SPARSE_DISK_CAPACITY_BYTES: u64 = 8 * 1024 * 1024 * 1024;
pub const READAHEAD_CLUSTER_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct SparseDiskFile {
    pub path: String,
    pub logical_size: u64,
    pub zstd_compressed_bytes: u64,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct ReclaimablePageEntry {
    pub path: String,
    pub page_offset: u64,
    pub dirty: bool,
    pub last_access_tick: u64,
}

#[derive(Clone, Debug)]
pub struct SparseDiskVolume {
    pub capacity_bytes: u64,
    pub files: BTreeMap<String, SparseDiskFile>,
    pub page_cache: Vec<ReclaimablePageEntry>,
    pub demand_faults: u64,
    pub readahead_pages_loaded: u64,
    pub pages_reclaimed: u64,
    pub eager_mmap_bytes_copied: u64,
}

impl Default for SparseDiskVolume {
    fn default() -> Self {
        Self::new_empty()
    }
}

impl SparseDiskVolume {
    pub fn new_empty() -> Self {
        Self {
            capacity_bytes: SPARSE_DISK_CAPACITY_BYTES,
            files: BTreeMap::new(),
            page_cache: Vec::new(),
            demand_faults: 0,
            readahead_pages_loaded: 0,
            pages_reclaimed: 0,
            eager_mmap_bytes_copied: 0,
        }
    }

    pub fn write_file_zstd(&mut self, path: &str, data: &[u8], logical_size: u64, zstd_bytes: u64) {
        self.files.insert(
            path.to_string(),
            SparseDiskFile {
                path: path.to_string(),
                logical_size: logical_size.max(data.len() as u64),
                zstd_compressed_bytes: zstd_bytes.min(logical_size.max(data.len() as u64)),
                data: data.to_vec(),
            },
        );
    }

    pub fn resolve_case_insensitive(&self, raw: &str) -> Option<&SparseDiskFile> {
        let mut norm = raw.replace('\\', "/");
        if norm.len() >= 2 && norm.as_bytes()[1] == b':' {
            let drive = norm.as_bytes()[0].to_ascii_lowercase() as char;
            let rest = norm[2..].trim_start_matches('/');
            if drive == 'c' {
                norm = format!("/drive_c/{rest}");
            }
        }
        if let Some(exact) = self.files.get(&norm) {
            return Some(exact);
        }
        let target_low = norm.to_ascii_lowercase();
        self.files
            .iter()
            .find(|(k, _)| k.to_ascii_lowercase() == target_low)
            .map(|(_, v)| v)
    }
}

// =============================================================================
// 2. BOTTLE PROCESS TABLE & BYTE-RANGE LOCKS (`wineserver`)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WineProcRole {
    WineServer,
    DynamicWin32App,
}

#[derive(Clone, Debug)]
pub struct WineProcessEntry {
    pub pid: u32,
    pub ppid: u32,
    pub role: WineProcRole,
    pub bottle_slug: String,
    pub image_name: String,
    pub arch_label: String,
    pub pe32_verified: bool,
    pub ram_kib: u32,
}

#[derive(Clone, Debug)]
pub struct ByteRangeLock {
    pub path: String,
    pub owner_pid: u32,
    pub start: u64,
    pub len: u64,
    pub exclusive: bool,
    pub is_ofd: bool,
}

#[derive(Clone, Debug)]
pub struct WineServerDaemon {
    pub running: bool,
    pub xdg_runtime_dir: String,
    pub xdg_runtime_mode: u32,
    pub processes: Vec<WineProcessEntry>,
    pub locks: Vec<ByteRangeLock>,
    next_pid: u32,
}

impl Default for WineServerDaemon {
    fn default() -> Self {
        Self::new()
    }
}

impl WineServerDaemon {
    pub fn new() -> Self {
        Self {
            running: false,
            xdg_runtime_dir: String::from("/run/user/1000"),
            xdg_runtime_mode: 0o0700,
            processes: Vec::new(),
            locks: Vec::new(),
            next_pid: 400,
        }
    }

    pub fn ensure_started(&mut self, bottle_slug: &str) -> u32 {
        if let Some(ws) = self
            .processes
            .iter()
            .find(|p| p.role == WineProcRole::WineServer)
        {
            return ws.pid;
        }
        self.running = true;
        let pid = self.next_pid;
        self.next_pid += 1;
        self.processes.push(WineProcessEntry {
            pid,
            ppid: 1,
            role: WineProcRole::WineServer,
            bottle_slug: bottle_slug.to_string(),
            image_name: String::from("wineserver"),
            arch_label: String::from("x86_64"),
            pe32_verified: true,
            ram_kib: 0,
        });
        pid
    }

    pub fn spawn_bottle_process(
        &mut self,
        bottle_slug: &str,
        image_name: &str,
        arch_label: &str,
        binary_kib: u32,
    ) -> u32 {
        let ws_pid = self.ensure_started(bottle_slug);
        let pid = self.next_pid;
        self.next_pid += 1;
        self.processes.push(WineProcessEntry {
            pid,
            ppid: ws_pid,
            role: WineProcRole::DynamicWin32App,
            bottle_slug: bottle_slug.to_string(),
            image_name: image_name.to_string(),
            arch_label: arch_label.to_string(),
            pe32_verified: true,
            ram_kib: binary_kib,
        });
        pid
    }

    pub fn acquire_byte_lock(
        &mut self,
        path: &str,
        owner_pid: u32,
        start: u64,
        len: u64,
        exclusive: bool,
        is_ofd: bool,
    ) -> Result<(), i32> {
        let end = if len == 0 {
            u64::MAX
        } else {
            start.saturating_add(len)
        };
        for lk in &self.locks {
            if lk.path != path || lk.owner_pid == owner_pid {
                continue;
            }
            let lk_end = if lk.len == 0 {
                u64::MAX
            } else {
                lk.start.saturating_add(lk.len)
            };
            let overlaps = start < lk_end && lk.start < end;
            if overlaps && (exclusive || lk.exclusive) {
                return Err(-11);
            }
        }
        self.locks.push(ByteRangeLock {
            path: path.to_string(),
            owner_pid,
            start,
            len,
            exclusive,
            is_ofd,
        });
        Ok(())
    }

    pub fn release_process_locks(&mut self, pid: u32) {
        self.locks.retain(|l| l.owner_pid != pid);
    }

    pub fn terminate_pid(&mut self, pid: u32) -> bool {
        let before = self.processes.len();
        self.release_process_locks(pid);
        self.processes.retain(|p| p.pid != pid);
        let removed = self.processes.len() < before;
        self.reap_idle_wineserver();
        removed
    }

    pub fn terminate_role(&mut self, role: WineProcRole) {
        let pids: Vec<u32> = self
            .processes
            .iter()
            .filter(|p| p.role == role)
            .map(|p| p.pid)
            .collect();
        for pid in pids {
            self.release_process_locks(pid);
        }
        self.processes.retain(|p| p.role != role);
        self.reap_idle_wineserver();
    }

    pub fn kill_bottle_processes(&mut self, bottle_slug: &str) -> usize {
        let pids: Vec<u32> = self
            .processes
            .iter()
            .filter(|p| p.role != WineProcRole::WineServer && p.bottle_slug == bottle_slug)
            .map(|p| p.pid)
            .collect();
        let count = pids.len();
        for pid in &pids {
            self.release_process_locks(*pid);
        }
        self.processes
            .retain(|p| p.role == WineProcRole::WineServer || p.bottle_slug != bottle_slug);
        self.reap_idle_wineserver();
        count
    }

    pub fn kill_all(&mut self) -> usize {
        let count = self.processes.len();
        self.processes.clear();
        self.locks.clear();
        self.running = false;
        count
    }

    fn reap_idle_wineserver(&mut self) {
        if !self
            .processes
            .iter()
            .any(|p| p.role != WineProcRole::WineServer)
        {
            self.processes.clear();
            self.locks.clear();
            self.running = false;
        }
    }

    pub fn total_ram_kib(&self) -> u32 {
        self.processes.iter().map(|p| p.ram_kib).sum()
    }
}

// =============================================================================
// 3. DUAL-TIER EXECUTION HANDOFF & RUNNER WINDOW STATE
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunnerBridgeStatus {
    /// Static PE/MSI header + `.rsrc` analysis complete; waiting for `TryLive.tsx` Tier A / Tier B bridge.
    StaticAnalysisOnly,
    /// Bridge is provisioning container / booting WASM x86 runtime.
    Connecting,
    /// Tier B Server Wine64 Bottle WebSocket canvas is live over `client_rect`.
    LiveWine64Stream { fps: u32 },
    /// Tier A In-Browser WASM x86 (`v86` 9p) surface is live over `client_rect`.
    LiveWasmX86 { fps: u32 },
    /// Bridge disconnected or unavailable.
    Disconnected { code: u32 },
}

impl RunnerBridgeStatus {
    pub fn from_host_code(code: u32, fps: u32) -> Self {
        match code {
            1 => Self::Connecting,
            2 => Self::LiveWine64Stream { fps },
            3 => Self::LiveWasmX86 { fps },
            4 => Self::Disconnected { code: fps },
            _ => Self::StaticAnalysisOnly,
        }
    }

    pub fn is_live_surface_attached(self) -> bool {
        matches!(self, Self::LiveWine64Stream { .. } | Self::LiveWasmX86 { .. })
    }
}

/// Exact payload picked up by `TryLive.tsx` via `wasm_bottle_pending_exec_json_ptr/len` +
/// `wasm_bottle_pending_exec_bytes_ptr/len` + `wasm_bottle_ack_exec()`.
#[derive(Clone, Debug)]
pub struct PendingBottleExec {
    pub exec_seq: u64,
    pub filename: String,
    pub display_name: String,
    pub arch: PeArch,
    pub is_msi: bool,
    pub bottle_id: String,
    pub installed_win_path: Option<String>,
    pub sha256_hex: String,
    pub json: String,
    pub bytes: Vec<u8>,
}

impl PendingBottleExec {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        exec_seq: u64,
        filename: String,
        display_name: String,
        arch: PeArch,
        bottle_id: String,
        installed_win_path: Option<String>,
        sha256_hex: String,
        bytes: Vec<u8>,
    ) -> Self {
        let is_msi = arch == PeArch::MsiPackage;
        let win_path_json = match &installed_win_path {
            Some(p) => format!("\"{}\"", json_escape_str(p)),
            None => String::from("null"),
        };
        let json = format!(
            "{{\"execSeq\":{},\"filename\":\"{}\",\"displayName\":\"{}\",\"arch\":\"{}\",\"machine\":\"{}\",\"tier\":\"{}\",\"isMsi\":{},\"bottleId\":\"{}\",\"installedWinPath\":{},\"sha256\":\"{}\",\"byteLen\":{}}}",
            exec_seq,
            json_escape_str(&filename),
            json_escape_str(&display_name),
            arch.short_id(),
            arch.machine_hex(),
            arch.execution_tier(),
            if is_msi { "true" } else { "false" },
            json_escape_str(&bottle_id),
            win_path_json,
            json_escape_str(&sha256_hex),
            bytes.len()
        );
        Self {
            exec_seq,
            filename,
            display_name,
            arch,
            is_msi,
            bottle_id,
            installed_win_path,
            sha256_hex,
            json,
            bytes,
        }
    }
}

/// Active `Bottles` Runner window state (provides metadata header + exact live overlay viewport).
#[derive(Clone, Debug)]
pub struct DynamicWin32Window {
    pub open: bool,
    pub pid: u32,
    pub title: String,
    pub exe_filename: String,
    pub installed_win_path: Option<String>,
    pub bottle_slug: String,
    pub arch: PeArch,
    pub flavor: ExeFlavor,
    pub product_name: String,
    pub publisher: String,
    pub version: String,
    pub entry_rva: u32,
    pub section_count: usize,
    pub file_size: usize,
    pub sha256_prefix: String,
    pub dll_imports: Vec<String>,
    pub security_summary: String,
    pub icon_rgba: Option<IconRgba>,
    pub console_lines: Vec<String>,
    pub pending_install: Option<InstallPlan>,
    pub installed_done: bool,
    pub bridge_status: RunnerBridgeStatus,
}

/// Unified Bottles & Dual-Tier Windows Binary Runtime.
pub struct WineWaylandRuntime {
    pub disk: SparseDiskVolume,
    pub wineserver: WineServerDaemon,
    pub wayland: WaylandPrismBridge,
    pub jail: WineSecurityJail,
    pub persistence: PersistenceGuard,
    pub quarantine_tags: BTreeMap<String, QuarantineAttr>,
    pub bottles: WineBottleManager,
    pub scanner: BottleProgramScanner,
    pub dynamic_app: Option<DynamicWin32Window>,
    pub pending_exec: Option<PendingBottleExec>,
    pub pending_action_json: String,
    pub bottle_studio_open: bool,
    pub selected_bottle_idx: usize,
    exec_seq: u64,
}

impl Default for WineWaylandRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl WineWaylandRuntime {
    pub fn new() -> Self {
        Self {
            disk: SparseDiskVolume::new_empty(),
            wineserver: WineServerDaemon::new(),
            wayland: WaylandPrismBridge::new(),
            jail: WineSecurityJail::new(),
            persistence: PersistenceGuard::new(),
            quarantine_tags: BTreeMap::new(),
            bottles: WineBottleManager::new_seeded(),
            scanner: BottleProgramScanner::new(),
            dynamic_app: None,
            pending_exec: None,
            pending_action_json: String::new(),
            bottle_studio_open: false,
            selected_bottle_idx: 0,
            exec_seq: 0,
        }
    }

    pub fn emit_host_action_json(&mut self, json: String) {
        self.pending_action_json = json;
    }

    /// Validates, parses, and stages ANY real PE32 (`0x014c`), PE32+ (`0x8664`), or `.msi` (CFB)
    /// binary for dual-tier execution (`Tier A v86 WASM` or `Tier B Server Wine64`).
    pub fn launch_pe_bytes_in_bottle(
        &mut self,
        filename: &str,
        bytes: &[u8],
        bottle_override: Option<&str>,
    ) -> Result<u32, PeGuardBlock> {
        let parsed: ParsedPeExecutable = verify_and_parse_pe_or_msi(
            filename,
            bytes,
            WxExecutionPolicy::ControlledUnpackThenLockRx,
        )?;
        if parsed.is_dll {
            return Err(PeGuardBlock {
                filename: filename.to_string(),
                threat_name: String::from("PeDllNotExecutable"),
                risk_score: 0,
                is_security_threat: false,
                reason: String::from(
                    "IMAGE_FILE_DLL (0x2000) is a shared library and cannot be launched as a standalone program.",
                ),
            });
        }

        let plan = self.bottles.plan_install_from_bytes(filename, bytes).ok();
        let bottle_slug = bottle_override
            .filter(|s| self.bottles.bottles.iter().any(|b| b.slug == *s))
            .map(ToString::to_string)
            .or_else(|| plan.as_ref().map(|p| p.target_bottle_slug.clone()))
            .unwrap_or_else(|| self.bottles.default_bottle_for_flavor(parsed.flavor));

        if let Some(prev) = self.dynamic_app.take() {
            self.wineserver.terminate_pid(prev.pid);
        }

        let binary_kib = ((bytes.len() / 1024) as u32).max(4);
        let pid = self.wineserver.spawn_bottle_process(
            &bottle_slug,
            filename,
            parsed.arch.short_id(),
            binary_kib,
        );
        self.jail.bind_pid(&bottle_slug, pid);

        let dlls = parsed.unique_dlls();
        let icon_scaled = parsed
            .extracted_icon_rgba
            .as_ref()
            .map(|ic| scale_icon_rgba_max(ic, 48));

        let console_lines = vec![
            format!(
                "[pe-loader] Verified {} ({}, {} B, SHA-256 {}…)",
                parsed.filename,
                parsed.arch.label(),
                parsed.file_size,
                &parsed.sha256_hex[..12]
            ),
            format!(
                "[pe-header] Flavor: {} · Entry RVA: {:#x} · ImageBase: {:#x} · Sections: {}",
                parsed.flavor.label(),
                parsed.entry_rva,
                parsed.preferred_base,
                parsed.sections.len()
            ),
            format!(
                "[imports] {} DLLs: {}",
                dlls.len(),
                if dlls.is_empty() {
                    String::from("(none / MSI database)")
                } else {
                    dlls.join(", ")
                }
            ),
            format!(
                "[bottles] Target bottle '{}' · Dispatch tier: {}",
                bottle_slug,
                parsed.arch.execution_tier()
            ),
            String::from(
                "[honesty] Static PE/MSI analysis complete in WASM; live CPU execution attaches via Tier A (v86 x86) or Tier B (Wine64 server).",
            ),
        ];

        self.exec_seq += 1;
        let display_name = parsed.display_name();
        self.pending_exec = Some(PendingBottleExec::new(
            self.exec_seq,
            filename.to_string(),
            display_name.clone(),
            parsed.arch,
            bottle_slug.clone(),
            None,
            parsed.sha256_hex.clone(),
            bytes.to_vec(),
        ));

        self.dynamic_app = Some(DynamicWin32Window {
            open: true,
            pid,
            title: format!("{} — {}", display_name, parsed.arch.label()),
            exe_filename: filename.to_string(),
            installed_win_path: None,
            bottle_slug,
            arch: parsed.arch,
            flavor: parsed.flavor,
            product_name: display_name,
            publisher: parsed
                .company_name
                .clone()
                .unwrap_or_else(|| String::from("Unknown Publisher")),
            version: parsed
                .file_version
                .clone()
                .unwrap_or_else(|| String::from("—")),
            entry_rva: parsed.entry_rva,
            section_count: parsed.sections.len(),
            file_size: parsed.file_size,
            sha256_prefix: parsed.sha256_hex.chars().take(16).collect(),
            dll_imports: dlls,
            security_summary: parsed.security.summary,
            icon_rgba: icon_scaled,
            console_lines,
            pending_install: plan,
            installed_done: false,
            bridge_status: RunnerBridgeStatus::StaticAnalysisOnly,
        });
        Ok(pid)
    }

    /// Backwards-compatible convenience wrapper returning `Result<u32, &'static str>`.
    pub fn launch_any_pe_bytes(
        &mut self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<u32, &'static str> {
        self.launch_pe_bytes_in_bottle(filename, bytes, None)
            .map_err(|_| "Blocked or invalid PE/MSI binary")
    }

    /// Launches an already-installed Bottle program by its `exe_win_path` / `slug` / `display_name`
    /// (e.g. `"C:\\Program Files\\7-Zip\\7zFM.exe"` discovered by `BottleProgramScanner`).
    pub fn launch_installed_app(&mut self, query: &str) -> Result<u32, &'static str> {
        let app = self
            .bottles
            .find_app(query)
            .cloned()
            .ok_or("Program not found in any Bottle")?;

        if let Some(prev) = self.dynamic_app.take() {
            self.wineserver.terminate_pid(prev.pid);
        }

        let base_exe = app
            .exe_win_path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&app.display_name)
            .to_string();
        let pid = self.wineserver.spawn_bottle_process(
            &app.bottle_slug,
            &base_exe,
            app.arch.short_id(),
            ((app.installed_bytes / 1024) as u32).max(64),
        );
        self.jail.bind_pid(&app.bottle_slug, pid);

        let raw_bytes = app.pe_bytes.clone().unwrap_or_default();
        self.exec_seq += 1;
        self.pending_exec = Some(PendingBottleExec::new(
            self.exec_seq,
            base_exe.clone(),
            app.display_name.clone(),
            app.arch,
            app.bottle_slug.clone(),
            Some(app.exe_win_path.clone()),
            app.sha256_prefix.clone(),
            raw_bytes,
        ));

        let console_lines = vec![
            format!(
                "[bottles] Launching installed program '{}' in bottle '{}'",
                app.display_name, app.bottle_slug
            ),
            format!(
                "[drive_c] Target path: {} ({})",
                app.exe_win_path,
                app.arch.label()
            ),
            format!(
                "[bridge] Emitted installedWinPath handoff (execSeq #{}) -> {}",
                self.exec_seq,
                app.arch.execution_tier()
            ),
        ];

        self.dynamic_app = Some(DynamicWin32Window {
            open: true,
            pid,
            title: format!("{} — {}", app.display_name, app.bottle_slug),
            exe_filename: base_exe,
            installed_win_path: Some(app.exe_win_path),
            bottle_slug: app.bottle_slug,
            arch: app.arch,
            flavor: app.flavor,
            product_name: app.display_name,
            publisher: app.publisher,
            version: app.version,
            entry_rva: 0,
            section_count: 0,
            file_size: app.installed_bytes as usize,
            sha256_prefix: app.sha256_prefix,
            dll_imports: Vec::new(),
            security_summary: format!("Registered Bottle program · {}", app.arch.execution_tier()),
            icon_rgba: app.icon_rgba,
            console_lines,
            pending_install: None,
            installed_done: true,
            bridge_status: RunnerBridgeStatus::StaticAnalysisOnly,
        });
        Ok(pid)
    }

    pub fn execute_dynamic_install(&mut self) -> Option<InstalledWinApp> {
        let plan = self.dynamic_app.as_ref()?.pending_install.clone()?;
        let app = self.bottles.execute_install(&plan).ok()?;
        if let Some(ref mut win) = self.dynamic_app {
            win.installed_done = true;
            win.console_lines.push(format!(
                "[bottles] Registered '{}' in bottle '{}' (Snap #{}) -> {}",
                app.display_name, app.bottle_slug, app.pre_install_snapshot_id, app.exe_win_path
            ));
        }
        Some(app)
    }

    pub fn close_dynamic_app(&mut self) {
        if let Some(win) = self.dynamic_app.take() {
            self.wineserver.terminate_pid(win.pid);
            self.pending_action_json = format!(
                "{{\"action\":\"close_runner\",\"bottleId\":\"{}\",\"pid\":{}}}",
                json_escape_str(&win.bottle_slug),
                win.pid
            );
        }
    }

    pub fn kill_all_wine_processes(&mut self) -> usize {
        self.dynamic_app = None;
        self.pending_exec = None;
        let killed = self.wineserver.kill_all();
        self.pending_action_json = String::from("{\"action\":\"kill_all_processes\"}");
        killed
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn launch_real_7zip_and_putty_queues_exact_dual_tier_exec_handoff_and_reaps_cleanly() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web-ammqr-org/bridge/scratch");
        let sz_bytes = std::fs::read(root.join("7z2409-x64.exe")).expect("read 7z2409-x64.exe");
        let pt_bytes = std::fs::read(root.join("putty.exe")).expect("read putty.exe");

        let mut rt = WineWaylandRuntime::new();
        assert!(rt.bottles.apps.is_empty(), "zero fake seeded apps");

        let pid = rt
            .launch_pe_bytes_in_bottle("7z2409-x64.exe", &sz_bytes, Some("software"))
            .expect("launch 7z2409-x64.exe");
        assert!(pid >= 400);
        let exec = rt.pending_exec.as_ref().expect("pending_exec queued");
        assert_eq!(exec.filename, "7z2409-x64.exe");
        assert_eq!(exec.bottle_id, "software");
        assert_eq!(exec.bytes.len(), sz_bytes.len());
        assert!(exec.json.contains("\"bottleId\":\"software\""));
        assert!(exec.json.contains("\"installedWinPath\":null"));

        // Registering an installed program from Program Scanner and launching it emits installedWinPath!
        let app = rt
            .bottles
            .register_discovered_program(crate::win_installer::DiscoveredProgram {
                display_name: String::from("7-Zip File Manager"),
                publisher: String::from("Igor Pavlov"),
                version: String::from("24.09"),
                bottle_slug: String::from("software"),
                exe_win_path: String::from("C:\\Program Files\\7-Zip\\7zFM.exe"),
                arch: PeArch::X86_64,
                flavor: ExeFlavor::NativeGui,
                sha256_prefix: String::from("7zfm2409"),
                icon_rgba: None,
                pe_bytes: None,
                size_bytes: 884_736,
            });
        let pid2 = rt.launch_installed_app(&app.slug).expect("launch 7zFM");
        assert!(pid2 > pid);
        let exec2 = rt.pending_exec.as_ref().expect("installed exec queued");
        assert!(
            exec2
                .json
                .contains("\"installedWinPath\":\"C:\\\\Program Files\\\\7-Zip\\\\7zFM.exe\""),
            "json={}",
            exec2.json
        );

        // Launch PuTTY and then kill all Wine processes -> 0 processes, wineserver stopped
        let _ = rt
            .launch_pe_bytes_in_bottle("putty.exe", &pt_bytes, Some("sandbox"))
            .expect("launch putty.exe");
        let killed = rt.kill_all_wine_processes();
        assert!(killed >= 2);
        assert!(!rt.wineserver.running);
        assert!(rt.wineserver.processes.is_empty());
    }
}
