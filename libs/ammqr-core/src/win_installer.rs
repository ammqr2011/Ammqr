// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS — Isolated Bottles Manager (`Software`, `Gaming`, `Sandbox` templates),
//! `bottle.yml` Serializer, MS-SHLLINK (`.lnk`) Parser & Live `drive_c` Program Scanner.
//!
//! Reference architecture: `github.com/bottlesdevs/Bottles` (`bottle.yml`, environments,
//! dependencies, prefix lifecycle, program scanner) and `github.com/wine-mirror/wine`.
//! 100% `#![no_std]` + `alloc` + `#![forbid(unsafe_code)]`. Zero filename/product whitelists.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::pe_loader::{
    BinaryKind, ExeFlavor, IconRgba, ParsedPeExecutable, PeArch, SUBSYSTEM_NATIVE_SYS,
    WxExecutionPolicy, identify_binary, scale_icon_rgba_max, verify_and_parse_pe_or_msi,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BottleEnvironment {
    Software,
    Gaming,
    Sandbox,
}

impl BottleEnvironment {
    pub const ALL: [Self; 3] = [Self::Software, Self::Gaming, Self::Sandbox];

    pub fn label(self) -> &'static str {
        match self {
            Self::Software => "Software",
            Self::Gaming => "Gaming",
            Self::Sandbox => "Sandbox",
        }
    }

    pub fn default_slug(self) -> &'static str {
        match self {
            Self::Software => "software",
            Self::Gaming => "gaming",
            Self::Sandbox => "sandbox",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Software => "Win32/Win64 desktop apps · VC++ + CoreFonts",
            Self::Gaming => "DirectX 11/12 -> DXVK + VKD3D · NTSync",
            Self::Sandbox => "Isolated zero-network prefix for untrusted exes",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowsVersionProfile {
    Windows11_24H2, // Build 26100
    Windows10_22H2, // Build 19045
    Windows7Sp1,    // Build 7601 (legacy Win32 apps)
}

impl WindowsVersionProfile {
    pub fn label(self) -> &'static str {
        match self {
            Self::Windows11_24H2 => "Windows 11 24H2 (26100)",
            Self::Windows10_22H2 => "Windows 10 22H2 (19045)",
            Self::Windows7Sp1 => "Windows 7 SP1 (7601)",
        }
    }

    pub fn yml_code(self) -> &'static str {
        match self {
            Self::Windows11_24H2 => "win11",
            Self::Windows10_22H2 => "win10",
            Self::Windows7Sp1 => "win7",
        }
    }

    pub fn build_number(self) -> &'static str {
        match self {
            Self::Windows11_24H2 => "26100",
            Self::Windows10_22H2 => "19045",
            Self::Windows7Sp1 => "7601",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Windows11_24H2 => Self::Windows10_22H2,
            Self::Windows10_22H2 => Self::Windows7Sp1,
            Self::Windows7Sp1 => Self::Windows11_24H2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphicsBackend {
    DxvkVulkan,
    Vkd3dProtonDx12,
    WineD3dOpenGl,
    SoftwareSwiftShader,
}

impl GraphicsBackend {
    pub fn label(self) -> &'static str {
        match self {
            Self::DxvkVulkan => "DXVK (DX9/10/11 -> Vulkan)",
            Self::Vkd3dProtonDx12 => "VKD3D-Proton (DX12 -> Vulkan)",
            Self::WineD3dOpenGl => "WineD3D (OpenGL Compat)",
            Self::SoftwareSwiftShader => "SwiftShader (CPU Fallback)",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::DxvkVulkan => Self::Vkd3dProtonDx12,
            Self::Vkd3dProtonDx12 => Self::WineD3dOpenGl,
            Self::WineD3dOpenGl => Self::SoftwareSwiftShader,
            Self::SoftwareSwiftShader => Self::DxvkVulkan,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DllOverrideMode {
    BuiltinThenNative,
    NativeThenBuiltin,
    BuiltinOnly,
    NativeOnly,
}

impl DllOverrideMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::BuiltinThenNative => "builtin,native",
            Self::NativeThenBuiltin => "native,builtin",
            Self::BuiltinOnly => "builtin",
            Self::NativeOnly => "native",
        }
    }

    pub fn short_code(self) -> &'static str {
        match self {
            Self::BuiltinThenNative => "b,n",
            Self::NativeThenBuiltin => "n,b",
            Self::BuiltinOnly => "b",
            Self::NativeOnly => "n",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::BuiltinThenNative => Self::NativeThenBuiltin,
            Self::NativeThenBuiltin => Self::BuiltinOnly,
            Self::BuiltinOnly => Self::NativeOnly,
            Self::NativeOnly => Self::BuiltinThenNative,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BottleRuntimeComponent {
    VcRun2022,
    DotNet8,
    Dxvk,
    Vkd3dProton,
    CoreFonts,
    D3dCompiler47,
}

impl BottleRuntimeComponent {
    pub const ALL: [Self; 6] = [
        Self::VcRun2022,
        Self::DotNet8,
        Self::Dxvk,
        Self::Vkd3dProton,
        Self::CoreFonts,
        Self::D3dCompiler47,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::VcRun2022 => "vcrun2022",
            Self::DotNet8 => "dotnet8",
            Self::Dxvk => "dxvk",
            Self::Vkd3dProton => "vkd3d",
            Self::CoreFonts => "corefonts",
            Self::D3dCompiler47 => "d3dcompiler_47",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::VcRun2022 => "VC++ 2015-2022 Redist",
            Self::DotNet8 => ".NET 8 Desktop Runtime",
            Self::Dxvk => "DXVK 2.5 Vulkan",
            Self::Vkd3dProton => "VKD3D-Proton DX12",
            Self::CoreFonts => "CoreFonts + Inter/Liberation",
            Self::D3dCompiler47 => "d3dcompiler_47.dll",
        }
    }
}

#[derive(Clone, Debug)]
pub struct InstalledWinApp {
    pub slug: String,
    pub display_name: String,
    pub publisher: String,
    pub version: String,
    pub bottle_slug: String,
    pub exe_win_path: String,
    pub arch: PeArch,
    pub flavor: ExeFlavor,
    pub sha256_prefix: String,
    pub desktop_shortcut: bool,
    pub icon_rgba: Option<IconRgba>,
    /// Real PE/MSI binary bytes if imported or installed from local VFS; `None` when discovered
    /// inside a remote server-side Wine64 Bottle `drive_c` (launched via `exe_win_path`).
    pub pe_bytes: Option<Vec<u8>>,
    pub vfs_node_id: Option<u32>,
    pub pre_install_snapshot_id: u64,
    pub installed_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct WineBottle {
    pub slug: String,
    pub title: String,
    pub environment: BottleEnvironment,
    pub root_aqfs_path: String,
    pub win_version: WindowsVersionProfile,
    pub graphics: GraphicsBackend,
    pub retina_dpi: bool,
    pub ntsync_enabled: bool,
    pub network_isolated: bool,
    pub dll_overrides: BTreeMap<String, DllOverrideMode>,
    pub components: Vec<BottleRuntimeComponent>,
    pub virtual_files: BTreeMap<String, Vec<u8>>,
    pub uninstall_registry: BTreeMap<String, String>,
    pub snapshot_epoch: u64,
    pub disk_used_mib: u32,
}

impl WineBottle {
    pub const MANAGED_DLL_KEYS: [&str; 6] = [
        "d3d11.dll",
        "dxgi.dll",
        "d3d12.dll",
        "vcruntime140.dll",
        "msvcp140.dll",
        "winhttp.dll",
    ];

    pub fn from_template(
        env: BottleEnvironment,
        custom_slug: Option<&str>,
        custom_title: Option<&str>,
    ) -> Self {
        let slug = custom_slug.unwrap_or_else(|| env.default_slug());
        let title = custom_title.unwrap_or_else(|| env.label());
        let mut dll_overrides = BTreeMap::new();
        match env {
            BottleEnvironment::Software => {
                dll_overrides.insert(String::from("d3d11.dll"), DllOverrideMode::NativeThenBuiltin);
                dll_overrides.insert(String::from("dxgi.dll"), DllOverrideMode::NativeThenBuiltin);
                dll_overrides.insert(String::from("d3d12.dll"), DllOverrideMode::BuiltinThenNative);
                dll_overrides.insert(
                    String::from("vcruntime140.dll"),
                    DllOverrideMode::NativeThenBuiltin,
                );
                dll_overrides.insert(
                    String::from("msvcp140.dll"),
                    DllOverrideMode::NativeThenBuiltin,
                );
                dll_overrides.insert(
                    String::from("winhttp.dll"),
                    DllOverrideMode::BuiltinThenNative,
                );
                Self {
                    slug: slug.to_string(),
                    title: title.to_string(),
                    environment: env,
                    root_aqfs_path: format!("/Users/mohamed/.amwin/bottles/{slug}"),
                    win_version: WindowsVersionProfile::Windows11_24H2,
                    graphics: GraphicsBackend::DxvkVulkan,
                    retina_dpi: true,
                    ntsync_enabled: true,
                    network_isolated: false,
                    dll_overrides,
                    components: vec![
                        BottleRuntimeComponent::VcRun2022,
                        BottleRuntimeComponent::CoreFonts,
                        BottleRuntimeComponent::Dxvk,
                    ],
                    virtual_files: BTreeMap::new(),
                    uninstall_registry: BTreeMap::new(),
                    snapshot_epoch: 1,
                    disk_used_mib: 64,
                }
            }
            BottleEnvironment::Gaming => {
                dll_overrides.insert(String::from("d3d11.dll"), DllOverrideMode::NativeOnly);
                dll_overrides.insert(String::from("dxgi.dll"), DllOverrideMode::NativeOnly);
                dll_overrides.insert(String::from("d3d12.dll"), DllOverrideMode::NativeThenBuiltin);
                dll_overrides.insert(
                    String::from("vcruntime140.dll"),
                    DllOverrideMode::NativeThenBuiltin,
                );
                dll_overrides.insert(
                    String::from("msvcp140.dll"),
                    DllOverrideMode::NativeThenBuiltin,
                );
                dll_overrides.insert(
                    String::from("winhttp.dll"),
                    DllOverrideMode::BuiltinThenNative,
                );
                Self {
                    slug: slug.to_string(),
                    title: title.to_string(),
                    environment: env,
                    root_aqfs_path: format!("/Users/mohamed/.amwin/bottles/{slug}"),
                    win_version: WindowsVersionProfile::Windows11_24H2,
                    graphics: GraphicsBackend::Vkd3dProtonDx12,
                    retina_dpi: true,
                    ntsync_enabled: true,
                    network_isolated: false,
                    dll_overrides,
                    components: vec![
                        BottleRuntimeComponent::VcRun2022,
                        BottleRuntimeComponent::Dxvk,
                        BottleRuntimeComponent::Vkd3dProton,
                        BottleRuntimeComponent::D3dCompiler47,
                        BottleRuntimeComponent::CoreFonts,
                    ],
                    virtual_files: BTreeMap::new(),
                    uninstall_registry: BTreeMap::new(),
                    snapshot_epoch: 1,
                    disk_used_mib: 128,
                }
            }
            BottleEnvironment::Sandbox => {
                for key in Self::MANAGED_DLL_KEYS {
                    dll_overrides.insert(String::from(key), DllOverrideMode::BuiltinOnly);
                }
                Self {
                    slug: slug.to_string(),
                    title: title.to_string(),
                    environment: env,
                    root_aqfs_path: format!("/Users/mohamed/.amwin/bottles/{slug}"),
                    win_version: WindowsVersionProfile::Windows10_22H2,
                    graphics: GraphicsBackend::SoftwareSwiftShader,
                    retina_dpi: true,
                    ntsync_enabled: false,
                    network_isolated: true,
                    dll_overrides,
                    components: vec![BottleRuntimeComponent::CoreFonts],
                    virtual_files: BTreeMap::new(),
                    uninstall_registry: BTreeMap::new(),
                    snapshot_epoch: 1,
                    disk_used_mib: 42,
                }
            }
        }
    }

    pub fn new_default(slug: &str, title: &str) -> Self {
        Self::from_template(BottleEnvironment::Software, Some(slug), Some(title))
    }

    pub fn has_component(&self, comp: BottleRuntimeComponent) -> bool {
        self.components.contains(&comp)
    }

    pub fn toggle_component(&mut self, comp: BottleRuntimeComponent) -> bool {
        if let Some(pos) = self.components.iter().position(|&c| c == comp) {
            self.components.remove(pos);
            self.disk_used_mib = self.disk_used_mib.saturating_sub(18);
            false
        } else {
            self.components.push(comp);
            self.disk_used_mib = self.disk_used_mib.saturating_add(18);
            true
        }
    }

    pub fn set_dll_override(&mut self, dll: &str, mode: DllOverrideMode) {
        self.dll_overrides.insert(dll.to_ascii_lowercase(), mode);
    }

    pub fn cycle_dll_override(&mut self, dll: &str) -> DllOverrideMode {
        let key = dll.to_ascii_lowercase();
        let next = self
            .dll_overrides
            .get(&key)
            .copied()
            .unwrap_or(DllOverrideMode::BuiltinThenNative)
            .next();
        self.dll_overrides.insert(key, next);
        next
    }

    pub fn take_cow_snapshot(&mut self) -> u64 {
        self.snapshot_epoch += 1;
        self.snapshot_epoch
    }

    /// Resets prefix state (`drive_c` virtual files & uninstall registry) back to clean template baseline.
    pub fn reset_prefix(&mut self) -> u64 {
        let fresh = Self::from_template(
            self.environment,
            Some(&self.slug.clone()),
            Some(&self.title.clone()),
        );
        self.virtual_files.clear();
        self.uninstall_registry.clear();
        self.dll_overrides = fresh.dll_overrides;
        self.components = fresh.components;
        self.win_version = fresh.win_version;
        self.graphics = fresh.graphics;
        self.disk_used_mib = fresh.disk_used_mib;
        self.snapshot_epoch += 1;
        self.snapshot_epoch
    }

    /// Serializes a real `bottle.yml` configuration modeled on `bottlesdevs/Bottles`.
    pub fn to_bottle_yml(&self, bottle_apps: &[&InstalledWinApp]) -> String {
        let mut yml = String::new();
        yml.push_str(&format!("Name: {}\n", self.title));
        yml.push_str("Arch: win64\n");
        yml.push_str(&format!("Environment: {}\n", self.environment.label()));
        yml.push_str("Runner: wine-10.0-amd64-wow64\n");
        yml.push_str(&format!("Path: {}\n", self.slug));
        yml.push_str(&format!("Windows: {}\n", self.win_version.yml_code()));
        yml.push_str(&format!(
            "DXVK: {}\n",
            self.has_component(BottleRuntimeComponent::Dxvk)
        ));
        yml.push_str(&format!(
            "VKD3D: {}\n",
            self.has_component(BottleRuntimeComponent::Vkd3dProton)
        ));
        yml.push_str(&format!(
            "Sync: {}\n",
            if self.ntsync_enabled { "ntsync" } else { "esync" }
        ));
        yml.push_str(&format!("Sandbox_Network_Isolated: {}\n", self.network_isolated));
        yml.push_str("DLL_Overrides:\n");
        for (dll, mode) in &self.dll_overrides {
            yml.push_str(&format!("  {}: {}\n", dll, mode.short_code()));
        }
        yml.push_str("Installed_Dependencies:\n");
        for comp in &self.components {
            yml.push_str(&format!("- {}\n", comp.id()));
        }
        yml.push_str("External_Programs:\n");
        for app in bottle_apps {
            yml.push_str(&format!(
                "  {}:\n    name: {}\n    path: {}\n",
                app.slug, app.display_name, app.exe_win_path
            ));
        }
        yml
    }
}

#[derive(Clone, Debug)]
pub struct InstallPlan {
    pub parsed: ParsedPeExecutable,
    pub raw_bytes: Vec<u8>,
    pub target_bottle_slug: String,
    pub install_dir_win: String,
    pub create_desktop_shortcut: bool,
    pub pin_to_dock: bool,
    pub recommended_backend: GraphicsBackend,
    pub recommended_components: Vec<BottleRuntimeComponent>,
}

/// Newly discovered Windows executable inside `drive_c` (from `BottleProgramScanner` or live bridge).
#[derive(Clone, Debug)]
pub struct DiscoveredProgram {
    pub display_name: String,
    pub publisher: String,
    pub version: String,
    pub bottle_slug: String,
    pub exe_win_path: String,
    pub arch: PeArch,
    pub flavor: ExeFlavor,
    pub sha256_prefix: String,
    pub icon_rgba: Option<IconRgba>,
    pub pe_bytes: Option<Vec<u8>>,
    pub size_bytes: u64,
}

/// Central Bottle + Installed Windows Application registry (`~/.amwin/bottles/`).
#[derive(Clone, Debug)]
pub struct WineBottleManager {
    pub bottles: Vec<WineBottle>,
    pub apps: Vec<InstalledWinApp>,
    pub total_clean_uninstalls: u32,
}

impl Default for WineBottleManager {
    fn default() -> Self {
        Self::new_seeded()
    }
}

impl WineBottleManager {
    /// Seeds the 3 clean Bottle templates (`Software`, `Gaming`, `Sandbox`) with ZERO fake pre-installed apps.
    pub fn new_seeded() -> Self {
        Self {
            bottles: vec![
                WineBottle::from_template(BottleEnvironment::Software, None, None),
                WineBottle::from_template(BottleEnvironment::Gaming, None, None),
                WineBottle::from_template(BottleEnvironment::Sandbox, None, None),
            ],
            apps: Vec::new(),
            total_clean_uninstalls: 0,
        }
    }

    pub fn create_bottle_from_template(
        &mut self,
        env: BottleEnvironment,
        custom_title: Option<&str>,
    ) -> usize {
        let base_slug = env.default_slug();
        let mut n = 2u32;
        let mut slug = match custom_title {
            Some(t) if !t.trim().is_empty() => slugify(t),
            _ => format!("{base_slug}-2"),
        };
        while self.bottles.iter().any(|b| b.slug == slug) {
            n += 1;
            slug = format!("{base_slug}-{n}");
        }
        let title = match custom_title {
            Some(t) if !t.trim().is_empty() => t.trim().to_string(),
            _ => format!("{} #{n}", env.label()),
        };
        let b = WineBottle::from_template(env, Some(&slug), Some(&title));
        self.bottles.push(b);
        self.bottles.len() - 1
    }

    pub fn default_bottle_for_flavor(&self, flavor: ExeFlavor) -> String {
        let want = match flavor {
            ExeFlavor::GameEngine { .. } => "gaming",
            _ => "software",
        };
        if self.bottles.iter().any(|b| b.slug == want) {
            want.to_string()
        } else {
            self.bottles
                .first()
                .map(|b| b.slug.clone())
                .unwrap_or_else(|| String::from("software"))
        }
    }

    pub fn plan_install_from_bytes(
        &self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<InstallPlan, Errno> {
        let parsed = verify_and_parse_pe_or_msi(
            filename,
            bytes,
            WxExecutionPolicy::ControlledUnpackThenLockRx,
        )
        .map_err(|b| {
            if b.is_security_threat {
                Errno::Perm
            } else {
                Errno::Inval
            }
        })?;
        if parsed.is_dll {
            return Err(Errno::Inval);
        }
        let app_title = parsed.display_name();
        let (bottle_slug, backend) = match parsed.flavor {
            ExeFlavor::GameEngine {
                prefers_dx12: true, ..
            } => (
                self.default_bottle_for_flavor(parsed.flavor),
                GraphicsBackend::Vkd3dProtonDx12,
            ),
            ExeFlavor::GameEngine {
                prefers_dx12: false,
                ..
            } => (
                self.default_bottle_for_flavor(parsed.flavor),
                GraphicsBackend::DxvkVulkan,
            ),
            _ => (
                self.default_bottle_for_flavor(parsed.flavor),
                GraphicsBackend::DxvkVulkan,
            ),
        };
        let mut comps = vec![
            BottleRuntimeComponent::VcRun2022,
            BottleRuntimeComponent::CoreFonts,
        ];
        if parsed.flavor == ExeFlavor::DotNetManaged {
            comps.push(BottleRuntimeComponent::DotNet8);
        }
        if matches!(
            parsed.flavor,
            ExeFlavor::GameEngine {
                prefers_dx12: true,
                ..
            }
        ) {
            comps.push(BottleRuntimeComponent::Vkd3dProton);
        } else {
            comps.push(BottleRuntimeComponent::Dxvk);
        }
        let prog_dir = if parsed.arch == PeArch::X86Wow64 {
            "C:\\Program Files (x86)"
        } else {
            "C:\\Program Files"
        };
        Ok(InstallPlan {
            install_dir_win: format!("{prog_dir}\\{app_title}"),
            target_bottle_slug: bottle_slug,
            create_desktop_shortcut: true,
            pin_to_dock: false,
            recommended_backend: backend,
            recommended_components: comps,
            raw_bytes: bytes.to_vec(),
            parsed,
        })
    }

    /// Registers a local PE binary inside a Bottle (preserving real `raw_bytes` and scaled `.rsrc` icon).
    pub fn execute_install(&mut self, plan: &InstallPlan) -> Result<InstalledWinApp, Errno> {
        if !plan.parsed.security.allowed || plan.parsed.is_dll {
            return Err(Errno::Perm);
        }
        let b_idx = if let Some(i) = self
            .bottles
            .iter()
            .position(|b| b.slug == plan.target_bottle_slug)
        {
            i
        } else {
            let mut b =
                WineBottle::new_default(&plan.target_bottle_slug, &plan.target_bottle_slug);
            b.graphics = plan.recommended_backend;
            self.bottles.push(b);
            self.bottles.len() - 1
        };

        let bottle = &mut self.bottles[b_idx];
        let snap_id = bottle.take_cow_snapshot();
        for &comp in &plan.recommended_components {
            if !bottle.has_component(comp) {
                bottle.components.push(comp);
            }
        }
        let title = plan.parsed.display_name();
        let slug = slugify(&title);
        let base_fname = plan
            .parsed
            .filename
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&plan.parsed.filename);
        let exe_path = format!("{}\\{base_fname}", plan.install_dir_win);
        bottle
            .virtual_files
            .insert(exe_path.clone(), plan.raw_bytes.clone());
        bottle.uninstall_registry.insert(
            slug.clone(),
            format!("{}\\Uninstall.exe", plan.install_dir_win),
        );
        bottle.disk_used_mib = bottle
            .disk_used_mib
            .saturating_add(((plan.parsed.file_size / (1024 * 1024)) as u32).max(1));

        let scaled_icon = plan
            .parsed
            .extracted_icon_rgba
            .as_ref()
            .map(|ic| scale_icon_rgba_max(ic, 48));

        let app = InstalledWinApp {
            slug: slug.clone(),
            display_name: title,
            publisher: plan
                .parsed
                .company_name
                .clone()
                .unwrap_or_else(|| String::from("Unknown Publisher")),
            version: plan
                .parsed
                .file_version
                .clone()
                .unwrap_or_else(|| String::from("1.0")),
            bottle_slug: bottle.slug.clone(),
            exe_win_path: exe_path,
            arch: plan.parsed.arch,
            flavor: plan.parsed.flavor,
            sha256_prefix: plan.parsed.sha256_hex.chars().take(12).collect(),
            desktop_shortcut: plan.create_desktop_shortcut,
            icon_rgba: scaled_icon,
            pe_bytes: Some(plan.raw_bytes.clone()),
            vfs_node_id: None,
            pre_install_snapshot_id: snap_id,
            installed_bytes: (plan.parsed.file_size as u64).max(512),
        };
        if let Some(existing) = self.apps.iter_mut().find(|a| a.slug == slug) {
            *existing = app.clone();
        } else {
            self.apps.push(app.clone());
        }
        Ok(app)
    }

    /// Registers or updates a program discovered by `BottleProgramScanner` in `drive_c`.
    pub fn register_discovered_program(&mut self, prog: DiscoveredProgram) -> InstalledWinApp {
        let b_idx = self
            .bottles
            .iter()
            .position(|b| b.slug == prog.bottle_slug)
            .unwrap_or(0);
        let bottle_slug = self
            .bottles
            .get(b_idx)
            .map(|b| b.slug.clone())
            .unwrap_or_else(|| String::from("software"));
        let snap_id = self
            .bottles
            .get(b_idx)
            .map(|b| b.snapshot_epoch)
            .unwrap_or(1);

        let slug = slugify(&format!("{}-{}", bottle_slug, prog.display_name));
        let scaled_icon = prog
            .icon_rgba
            .as_ref()
            .map(|ic| scale_icon_rgba_max(ic, 48));

        let app = InstalledWinApp {
            slug: slug.clone(),
            display_name: prog.display_name,
            publisher: prog.publisher,
            version: prog.version,
            bottle_slug,
            exe_win_path: prog.exe_win_path.clone(),
            arch: prog.arch,
            flavor: prog.flavor,
            sha256_prefix: prog.sha256_prefix,
            desktop_shortcut: true,
            icon_rgba: scaled_icon,
            pe_bytes: prog.pe_bytes,
            vfs_node_id: None,
            pre_install_snapshot_id: snap_id,
            installed_bytes: prog.size_bytes.max(4096),
        };
        if let Some(existing) = self.apps.iter_mut().find(|a| {
            a.slug == slug
                || (a.bottle_slug == app.bottle_slug
                    && a.exe_win_path.eq_ignore_ascii_case(&app.exe_win_path))
        }) {
            let keep_icon = app.icon_rgba.clone().or_else(|| existing.icon_rgba.clone());
            let keep_bytes = app.pe_bytes.clone().or_else(|| existing.pe_bytes.clone());
            *existing = app.clone();
            existing.icon_rgba = keep_icon;
            existing.pe_bytes = keep_bytes;
            return existing.clone();
        }
        self.apps.push(app.clone());
        app
    }

    pub fn find_app(&self, query: &str) -> Option<&InstalledWinApp> {
        let q = query.trim();
        let q_slug = slugify(q);
        self.apps.iter().find(|a| {
            a.slug == q_slug
                || a.display_name.eq_ignore_ascii_case(q)
                || a.exe_win_path.eq_ignore_ascii_case(q)
                || a.exe_win_path
                    .rsplit(['\\', '/'])
                    .next()
                    .is_some_and(|base| base.eq_ignore_ascii_case(q))
        })
    }

    /// Resets a Bottle to its clean template and removes all installed programs registered to it.
    pub fn reset_bottle(&mut self, bottle_slug: &str) -> Result<(u64, Vec<InstalledWinApp>), Errno> {
        let bottle = self
            .bottles
            .iter_mut()
            .find(|b| b.slug == bottle_slug)
            .ok_or(Errno::NoEnt)?;
        let new_epoch = bottle.reset_prefix();
        let mut removed = Vec::new();
        let mut kept = Vec::new();
        for app in self.apps.drain(..) {
            if app.bottle_slug == bottle_slug {
                removed.push(app);
            } else {
                kept.push(app);
            }
        }
        self.apps = kept;
        Ok((new_epoch, removed))
    }

    /// Clean Zero-Leftover Uninstall: removes app payload, uninstall registry key, and reclaims bottle space.
    pub fn clean_uninstall(&mut self, app_slug: &str) -> Result<InstalledWinApp, Errno> {
        let pos = self
            .apps
            .iter()
            .position(|a| a.slug == app_slug)
            .ok_or(Errno::NoEnt)?;
        let removed = self.apps.remove(pos);
        if let Some(bottle) = self
            .bottles
            .iter_mut()
            .find(|b| b.slug == removed.bottle_slug)
        {
            bottle.virtual_files.remove(&removed.exe_win_path);
            bottle.uninstall_registry.remove(&removed.slug);
            let reclaim_mib = ((removed.installed_bytes / 1_048_576) as u32).max(1);
            bottle.disk_used_mib = bottle.disk_used_mib.saturating_sub(reclaim_mib);
        }
        self.total_clean_uninstalls += 1;
        Ok(removed)
    }
}

pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let trimmed = out.trim_end_matches('-').to_string();
    if trimmed.is_empty() {
        String::from("win-app")
    } else {
        trimmed
    }
}

// =============================================================================
// MS-SHLLINK (`.lnk`) BINARY PARSER & `Bottles Program Scanner`
// =============================================================================

/// MS-SHLLINK magic: `HeaderSize == 0x0000_004C` + CLSID `00021401-0000-0000-C000-000000000046`.
pub const SHLLINK_HEADER_SIZE: u32 = 0x0000_004C;
pub const SHLLINK_CLSID: [u8; 16] = [
    0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46,
];

fn lnk_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn lnk_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn lnk_ansi_z(b: &[u8], off: usize) -> Option<String> {
    let tail = b.get(off..)?;
    let end = tail.iter().position(|&c| c == 0).unwrap_or(tail.len());
    let slice = &tail[..end];
    match core::str::from_utf8(slice) {
        Ok(s) => Some(s.to_string()),
        Err(_) => Some(slice.iter().map(|&c| c as char).collect()),
    }
}

fn lnk_utf16_z(b: &[u8], off: usize) -> Option<String> {
    let tail = b.get(off..)?;
    let units: Vec<u16> = tail
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .take(512)
        .collect();
    (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
}

/// Parses a real Windows Shell Link (`.lnk`, `[MS-SHLLINK]`) binary and extracts its target
/// local Windows path (`LocalBasePath` + `CommonPathSuffix`, e.g. `"C:\\Program Files\\7-Zip\\7zFM.exe"`).
pub fn parse_ms_shllink_target(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 0x4C || lnk_u32(bytes, 0)? != SHLLINK_HEADER_SIZE {
        return None;
    }
    if bytes.get(4..20)? != SHLLINK_CLSID.as_slice() {
        return None;
    }
    let flags = lnk_u32(bytes, 0x14)?;
    let has_idlist = (flags & 0x01) != 0;
    let has_link_info = (flags & 0x02) != 0;
    let mut pos = 0x4Cusize;
    if has_idlist {
        let idlist_sz = lnk_u16(bytes, pos)? as usize;
        pos = pos.checked_add(2)?.checked_add(idlist_sz)?;
    }
    if has_link_info {
        let info_sz = lnk_u32(bytes, pos)? as usize;
        let hdr_sz = lnk_u32(bytes, pos.checked_add(4)?)? as usize;
        let info_flags = lnk_u32(bytes, pos.checked_add(8)?)?;
        let info = bytes.get(pos..pos.checked_add(info_sz)?)?;
        if (info_flags & 0x01) != 0 {
            // VolumeIDAndLocalBasePath present
            if hdr_sz >= 0x24
                && let (Some(lb_u), Some(cs_u)) = (lnk_u32(info, 28), lnk_u32(info, 32))
                && lb_u > 0
                && let Some(mut base) = lnk_utf16_z(info, lb_u as usize)
            {
                if cs_u > 0
                    && let Some(suf) = lnk_utf16_z(info, cs_u as usize)
                    && !suf.is_empty()
                {
                    if !base.ends_with('\\') && !suf.starts_with('\\') {
                        base.push('\\');
                    }
                    base.push_str(&suf);
                }
                if !base.is_empty() {
                    return Some(base);
                }
            }
            let lb_off = lnk_u32(info, 16)? as usize;
            let cs_off = lnk_u32(info, 24)? as usize;
            if lb_off > 0
                && let Some(mut base) = lnk_ansi_z(info, lb_off)
            {
                if cs_off > 0
                    && let Some(suf) = lnk_ansi_z(info, cs_off)
                    && !suf.is_empty()
                {
                    if !base.ends_with('\\') && !suf.starts_with('\\') {
                        base.push('\\');
                    }
                    base.push_str(&suf);
                }
                if !base.is_empty() {
                    return Some(base);
                }
            }
        }
    }
    None
}

/// Builds a structurally valid `[MS-SHLLINK]` `.lnk` file pointing to `target_win_path`.
/// TEST FIXTURE ONLY — never used at runtime!
pub fn build_ms_shllink_fixture(target_win_path: &str) -> Vec<u8> {
    let mut out = vec![0u8; 0x4C];
    out[0..4].copy_from_slice(&SHLLINK_HEADER_SIZE.to_le_bytes());
    out[4..20].copy_from_slice(&SHLLINK_CLSID);
    // LinkFlags = HasLinkInfo (0x02)
    out[0x14..0x18].copy_from_slice(&0x02u32.to_le_bytes());

    // LinkInfo block (HeaderSize = 0x1C, LinkInfoFlags = VolumeIDAndLocalBasePath = 0x01)
    let vol_id: [u8; 17] = [
        17, 0, 0, 0, // VolumeIDSize = 17
        3, 0, 0, 0, // DriveType = DRIVE_FIXED
        0x12, 0x34, 0x56, 0x78, // Serial
        16, 0, 0, 0, // VolumeLabelOffset = 16
        0, // empty NUL label
    ];
    let hdr_sz = 0x1Cusize;
    let vol_off = hdr_sz;
    let base_off = vol_off + vol_id.len();
    let mut base_bytes = target_win_path.as_bytes().to_vec();
    base_bytes.push(0);
    let suffix_off = base_off + base_bytes.len();
    let info_sz = suffix_off + 1;

    let mut info = vec![0u8; info_sz];
    info[0..4].copy_from_slice(&(info_sz as u32).to_le_bytes());
    info[4..8].copy_from_slice(&(hdr_sz as u32).to_le_bytes());
    info[8..12].copy_from_slice(&1u32.to_le_bytes()); // VolumeIDAndLocalBasePath
    info[12..16].copy_from_slice(&(vol_off as u32).to_le_bytes());
    info[16..20].copy_from_slice(&(base_off as u32).to_le_bytes());
    info[24..28].copy_from_slice(&(suffix_off as u32).to_le_bytes());
    info[vol_off..vol_off + vol_id.len()].copy_from_slice(&vol_id);
    info[base_off..base_off + base_bytes.len()].copy_from_slice(&base_bytes);
    info[suffix_off] = 0;

    out.extend_from_slice(&info);
    out
}

/// One `drive_c`-relative file entry inspected by [`BottleProgramScanner`].
#[derive(Clone, Debug)]
pub struct DriveCScanEntry {
    /// Path relative to `drive_c` (e.g. `"Program Files/7-Zip/7zFM.exe"` or
    /// `"ProgramData/Microsoft/Windows/Start Menu/Programs/7-Zip/7-Zip File Manager.lnk"`).
    pub rel_path: String,
    pub size: u64,
    pub is_new: bool,
    pub bytes: Option<Vec<u8>>,
}

/// Watches `drive_c/Program Files`, `drive_c/Program Files (x86)`, `Start Menu/Programs`, and
/// `users/*/AppData/Local/Programs` to auto-discover newly installed Windows applications
/// (modeled on `bottlesdevs/Bottles` program scanner).
#[derive(Clone, Debug, Default)]
pub struct BottleProgramScanner {
    pub baseline_rel_paths: BTreeSet<String>,
    pub registered_win_paths: BTreeSet<String>,
}

impl BottleProgramScanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn normalize_rel(raw: &str) -> String {
        let mut s = raw.trim().replace('\\', "/");
        if s.len() >= 2 && s.as_bytes()[1] == b':' {
            s = s[2..].to_string();
        }
        s.trim_start_matches("./")
            .trim_start_matches('/')
            .to_string()
    }

    pub fn rel_to_win_path(rel: &str) -> String {
        let clean = Self::normalize_rel(rel);
        format!("C:\\{}", clean.replace('/', "\\"))
    }

    pub fn record_baseline(&mut self, rel_paths: &[&str]) {
        for p in rel_paths {
            self.baseline_rel_paths
                .insert(Self::normalize_rel(p).to_ascii_lowercase());
        }
    }

    fn is_watched_program_dir(rel_low: &str) -> bool {
        if rel_low.starts_with("windows/")
            || rel_low.starts_with("program files/common files/")
            || rel_low.starts_with("program files (x86)/common files/")
            || rel_low.starts_with("program files/internet explorer/")
            || rel_low.starts_with("program files (x86)/internet explorer/")
            || rel_low.starts_with("program files/windows nt/")
            || rel_low.starts_with("program files (x86)/windows nt/")
        {
            return false;
        }
        rel_low.starts_with("program files/")
            || rel_low.starts_with("program files (x86)/")
            || (rel_low.starts_with("users/") && rel_low.contains("/appdata/local/programs/"))
    }

    fn is_start_menu_lnk(rel_low: &str) -> bool {
        rel_low.ends_with(".lnk") && rel_low.contains("/start menu/programs/")
    }

    /// Structural filter skipping installer/uninstaller maintenance stubs (NEVER product names!).
    fn is_uninstaller_or_helper_stem(stem_low: &str) -> bool {
        stem_low.starts_with("unins0")
            || stem_low == "uninstall"
            || stem_low == "uninst"
            || stem_low.starts_with("uninst-")
            || stem_low == "crashreporter"
            || stem_low == "crashsender"
    }

    fn friendly_title_from_rel(rel: &str) -> String {
        let norm = Self::normalize_rel(rel);
        let parts: Vec<&str> = norm.split('/').collect();
        let file = parts.last().copied().unwrap_or(rel);
        let stem = match file.rfind('.') {
            Some(i) if i > 0 => &file[..i],
            _ => file,
        };
        // If inside `Program Files/<VendorOrApp>/<exe>`, include folder name if stem is short/cryptic
        if parts.len() >= 3 && stem.len() <= 5 {
            let folder = parts[1];
            if !folder.eq_ignore_ascii_case(stem) {
                return format!("{folder} ({stem})");
            }
        }
        stem.to_string()
    }

    /// Scans `drive_c` entries (with optional `.lnk` and PE byte payloads) and returns newly
    /// installed Windows applications ready for Desktop / Files / Bottles registration.
    pub fn scan_drive_c(
        &mut self,
        bottle_slug: &str,
        entries: &[DriveCScanEntry],
    ) -> Vec<DiscoveredProgram> {
        // 1. Collect Start Menu `.lnk` shortcuts -> friendly display titles!
        let mut lnk_titles_by_win_path: BTreeMap<String, String> = BTreeMap::new();
        let mut lnk_unresolved_names: Vec<(String, String)> = Vec::new(); // (folder_hint_low, friendly_title)

        for e in entries {
            let norm = Self::normalize_rel(&e.rel_path);
            let low = norm.to_ascii_lowercase();
            if !e.is_new || self.baseline_rel_paths.contains(&low) {
                continue;
            }
            if Self::is_start_menu_lnk(&low) {
                let file = norm.rsplit('/').next().unwrap_or(&norm);
                let title = file
                    .strip_suffix(".lnk")
                    .or_else(|| file.strip_suffix(".LNK"))
                    .unwrap_or(file)
                    .trim();
                if title.is_empty() || Self::is_uninstaller_or_helper_stem(&title.to_ascii_lowercase()) {
                    continue;
                }
                if let Some(ref b) = e.bytes
                    && let Some(target_win) = parse_ms_shllink_target(b)
                {
                    lnk_titles_by_win_path.insert(target_win.to_ascii_lowercase(), title.to_string());
                } else {
                    // Folder under `Start Menu/Programs/<Group>/<Title>.lnk` helps label path-only diffs
                    let parts: Vec<&str> = norm.split('/').collect();
                    if parts.len() >= 2 {
                        let group = parts[parts.len() - 2].to_ascii_lowercase();
                        lnk_unresolved_names.push((group, title.to_string()));
                    }
                }
            }
        }

        // 2. Inspect candidate executables under watched `Program Files` / `Program Files (x86)` / `AppData\Local\Programs`
        let mut out = Vec::new();
        for e in entries {
            let norm = Self::normalize_rel(&e.rel_path);
            let low = norm.to_ascii_lowercase();
            if !e.is_new || self.baseline_rel_paths.contains(&low) || !Self::is_watched_program_dir(&low) {
                continue;
            }
            let file_name = norm.rsplit('/').next().unwrap_or(&norm);
            let stem = match file_name.rfind('.') {
                Some(i) if i > 0 => &file_name[..i],
                _ => file_name,
            };
            if Self::is_uninstaller_or_helper_stem(&stem.to_ascii_lowercase()) {
                continue;
            }

            let win_path = Self::rel_to_win_path(&norm);
            let win_low = win_path.to_ascii_lowercase();
            if self.registered_win_paths.contains(&win_low) {
                continue;
            }

            if let Some(ref bytes) = e.bytes {
                // Strict magic-byte check: MUST be a non-DLL, non-Ring0 PE executable!
                let BinaryKind::Pe {
                    arch,
                    is_dll: false,
                    subsystem,
                } = identify_binary(bytes)
                else {
                    continue;
                };
                if subsystem == SUBSYSTEM_NATIVE_SYS {
                    continue;
                }
                let Ok(parsed) = verify_and_parse_pe_or_msi(
                    file_name,
                    bytes,
                    WxExecutionPolicy::ControlledUnpackThenLockRx,
                ) else {
                    continue;
                };
                if parsed.is_dll {
                    continue;
                }
                let display_name = lnk_titles_by_win_path
                    .get(&win_low)
                    .cloned()
                    .or_else(|| {
                        parsed
                            .file_description
                            .as_ref()
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_else(|| parsed.display_name());
                let icon = parsed
                    .extracted_icon_rgba
                    .as_ref()
                    .map(|ic| scale_icon_rgba_max(ic, 48));

                self.registered_win_paths.insert(win_low);
                out.push(DiscoveredProgram {
                    display_name,
                    publisher: parsed
                        .company_name
                        .unwrap_or_else(|| String::from("Installed via Wine")),
                    version: parsed.file_version.unwrap_or_else(|| String::from("1.0")),
                    bottle_slug: bottle_slug.to_string(),
                    exe_win_path: win_path,
                    arch,
                    flavor: parsed.flavor,
                    sha256_prefix: parsed.sha256_hex.chars().take(12).collect(),
                    icon_rgba: icon,
                    pe_bytes: Some(bytes.clone()),
                    size_bytes: bytes.len() as u64,
                });
            } else {
                // Lightweight path-only diff from remote Wine64 container `list-files.sh`
                if !low.ends_with(".exe") {
                    continue;
                }
                let arch = if low.starts_with("program files (x86)/") {
                    PeArch::X86Wow64
                } else {
                    PeArch::X86_64
                };
                let mut display_name = lnk_titles_by_win_path
                    .get(&win_low)
                    .cloned()
                    .unwrap_or_else(|| Self::friendly_title_from_rel(&norm));
                if !lnk_titles_by_win_path.contains_key(&win_low) {
                    let parts: Vec<&str> = low.split('/').collect();
                    if parts.len() >= 2
                        && let Some(pos) = lnk_unresolved_names
                            .iter()
                            .position(|(grp, _)| *grp == parts[1])
                    {
                        let (_, title) = lnk_unresolved_names.remove(pos);
                        display_name = title;
                    }
                }
                self.registered_win_paths.insert(win_low);
                out.push(DiscoveredProgram {
                    display_name,
                    publisher: String::from("Wine Bottle Prefix"),
                    version: String::from("1.0"),
                    bottle_slug: bottle_slug.to_string(),
                    exe_win_path: win_path,
                    arch,
                    flavor: ExeFlavor::NativeGui,
                    sha256_prefix: String::from("drive_c"),
                    icon_rgba: None,
                    pe_bytes: None,
                    size_bytes: e.size.max(4096),
                });
            }
        }
        out
    }
}

// =============================================================================
// `#![no_std]` JSON HELPERS FOR WASM <-> `TryLive.tsx` BRIDGE FFI
// =============================================================================

pub fn json_escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Extracts a string value for `"key": "value"` from a flat JSON object, properly unescaping `\\` and `\"`.
pub fn json_extract_str(json: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let mut search_from = 0usize;
    while let Some(rel) = json[search_from..].find(&pat) {
        let after_key = search_from + rel + pat.len();
        let rest = json[after_key..].trim_start();
        if let Some(after_colon) = rest.strip_prefix(':') {
            let val_rest = after_colon.trim_start();
            if let Some(str_body) = val_rest.strip_prefix('"') {
                let mut out = String::new();
                let mut chars = str_body.chars();
                while let Some(c) = chars.next() {
                    if c == '"' {
                        return Some(out);
                    }
                    if c == '\\' {
                        match chars.next()? {
                            '"' => out.push('"'),
                            '\\' => out.push('\\'),
                            '/' => out.push('/'),
                            'n' => out.push('\n'),
                            'r' => out.push('\r'),
                            't' => out.push('\t'),
                            other => out.push(other),
                        }
                    } else {
                        out.push(c);
                    }
                }
                return None;
            }
        }
        search_from = after_key;
    }
    None
}

pub fn json_extract_u64(json: &str, key: &str) -> Option<u64> {
    let pat = format!("\"{key}\"");
    let pos = json.find(&pat)?;
    let rest = json[pos + pat.len()..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u64>().ok()
}

pub fn json_extract_bool(json: &str, key: &str) -> Option<bool> {
    let pat = format!("\"{key}\"");
    let pos = json.find(&pat)?;
    let rest = json[pos + pat.len()..].trim_start().strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn decode_base64_simple(input: &str) -> Option<Vec<u8>> {
    let s = input
        .trim()
        .strip_prefix("data:image/png;base64,")
        .or_else(|| input.trim().strip_prefix("data:image/x-icon;base64,"))
        .unwrap_or(input.trim());
    if s.is_empty() {
        return None;
    }
    let val = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity((s.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u8;
    for &b in s.as_bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let v = val(b)?;
        buf = (buf << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

/// Parses a `program_installed` JSON payload from `TryLive.tsx` into a [`DiscoveredProgram`].
pub fn parse_program_installed_json(
    json: &str,
    icon_rgba: Option<IconRgba>,
) -> Option<DiscoveredProgram> {
    let win_path = json_extract_str(json, "installedWinPath")
        .or_else(|| json_extract_str(json, "winPath"))
        .or_else(|| json_extract_str(json, "path"))?;
    if win_path.trim().is_empty() {
        return None;
    }
    let resolved_icon = icon_rgba.or_else(|| {
        let b64 = json_extract_str(json, "iconPngBase64")
            .or_else(|| json_extract_str(json, "iconBase64"))?;
        let raw = decode_base64_simple(&b64)?;
        crate::pe_loader::decode_png_rgba(&raw)
            .or_else(|| crate::pe_loader::decode_ico_file_best(&raw))
            .map(|ic| scale_icon_rgba_max(&ic, 48))
    });
    let display_name = json_extract_str(json, "displayName")
        .or_else(|| json_extract_str(json, "name"))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            let base = win_path.rsplit(['\\', '/']).next().unwrap_or(&win_path);
            base.strip_suffix(".exe")
                .or_else(|| base.strip_suffix(".EXE"))
                .unwrap_or(base)
                .to_string()
        });
    let bottle_slug = json_extract_str(json, "bottleId")
        .or_else(|| json_extract_str(json, "bottle"))
        .unwrap_or_else(|| String::from("software"));
    let arch = match json_extract_str(json, "arch").as_deref() {
        Some("x86") | Some("i386") | Some("0x014c") => PeArch::X86Wow64,
        Some("msi") => PeArch::MsiPackage,
        _ => {
            if win_path.to_ascii_lowercase().contains("program files (x86)") {
                PeArch::X86Wow64
            } else {
                PeArch::X86_64
            }
        }
    };
    let publisher =
        json_extract_str(json, "publisher").unwrap_or_else(|| String::from("Wine Bottle Prefix"));
    let version = json_extract_str(json, "version").unwrap_or_else(|| String::from("1.0"));
    let size_bytes = json_extract_u64(json, "size").unwrap_or(512 * 1024);

    Some(DiscoveredProgram {
        display_name,
        publisher,
        version,
        bottle_slug,
        exe_win_path: win_path,
        arch,
        flavor: ExeFlavor::NativeGui,
        sha256_prefix: json_extract_str(json, "sha256")
            .map(|h| h.chars().take(12).collect())
            .unwrap_or_else(|| String::from("bottle_live")),
        icon_rgba: resolved_icon,
        pe_bytes: None,
        size_bytes,
    })
}

/// Parses the broker `/files?new=1` response JSON (`{"files":[{"path":"...","size":123,"new":true}, ...]}`)
/// into [`DriveCScanEntry`] records for [`BottleProgramScanner`].
pub fn parse_broker_files_diff_json(json: &str) -> Vec<DriveCScanEntry> {
    let mut out = Vec::new();
    let mut rest = json;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let obj = &rest[open..=open + 1 + close];
        if let Some(path) = json_extract_str(obj, "path") {
            let size = json_extract_u64(obj, "size").unwrap_or(0);
            let is_new = json_extract_bool(obj, "new").unwrap_or(true);
            out.push(DriveCScanEntry {
                rel_path: path,
                size,
                is_new,
                bytes: None,
            });
        }
        rest = &after_open[close + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use crate::pe_loader::{build_real_msi_package_sample, build_real_pe32_i386_sample};

    #[test]
    fn clean_seeded_bottles_have_three_templates_and_zero_fake_apps() {
        let mut mgr = WineBottleManager::new_seeded();
        assert_eq!(mgr.bottles.len(), 3);
        assert_eq!(mgr.bottles[0].environment, BottleEnvironment::Software);
        assert_eq!(mgr.bottles[1].environment, BottleEnvironment::Gaming);
        assert_eq!(mgr.bottles[2].environment, BottleEnvironment::Sandbox);
        assert!(mgr.bottles[2].network_isolated);
        assert!(mgr.apps.is_empty(), "No fake WinRAR/Chrome apps may be seeded!");

        let yml = mgr.bottles[0].to_bottle_yml(&[]);
        assert!(yml.contains("Environment: Software"));
        assert!(yml.contains("Arch: win64"));

        let (nsis_bytes, _) = build_real_pe32_i386_sample("Portable Utility", true, false);
        let plan = mgr.plan_install_from_bytes("tool.exe", &nsis_bytes).unwrap();
        let app = mgr.execute_install(&plan).unwrap();
        assert_eq!(app.pe_bytes.as_deref(), Some(nsis_bytes.as_slice()));
        assert_eq!(mgr.apps.len(), 1);

        let msi_bytes = build_real_msi_package_sample("Demo Package");
        let msi_plan = mgr.plan_install_from_bytes("demo.msi", &msi_bytes).unwrap();
        let _ = mgr.execute_install(&msi_plan).unwrap();
        assert_eq!(mgr.apps.len(), 2);

        // Resetting the Software bottle wipes its installed programs cleanly!
        let (epoch, removed) = mgr.reset_bottle("software").unwrap();
        assert!(epoch >= 2);
        assert_eq!(removed.len(), 2);
        assert!(mgr.apps.is_empty());
    }

    #[test]
    fn ms_shllink_and_program_scanner_discover_real_putty_and_7zip() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../web-ammqr-org/bridge/scratch");
        let putty_bytes = std::fs::read(root.join("putty.exe")).expect("read putty.exe");
        let sz_bytes = std::fs::read(root.join("7z2409-x64.exe")).expect("read 7z2409-x64.exe");

        // 1. Verify MS-SHLLINK (.lnk) binary parser roundtrip
        let lnk = build_ms_shllink_fixture("C:\\Program Files\\PuTTY\\putty.exe");
        assert_eq!(
            parse_ms_shllink_target(&lnk).as_deref(),
            Some("C:\\Program Files\\PuTTY\\putty.exe")
        );

        // 2. Run BottleProgramScanner over drive_c containing Start Menu .lnk + real putty.exe + uninstaller stub + system file
        let mut scanner = BottleProgramScanner::new();
        scanner.record_baseline(&["Program Files/Common Files/System/ole32.dll"]);

        let entries = vec![
            DriveCScanEntry {
                rel_path: String::from(
                    "ProgramData/Microsoft/Windows/Start Menu/Programs/PuTTY/PuTTY SSH Client.lnk",
                ),
                size: lnk.len() as u64,
                is_new: true,
                bytes: Some(lnk),
            },
            DriveCScanEntry {
                rel_path: String::from("Program Files/PuTTY/putty.exe"),
                size: putty_bytes.len() as u64,
                is_new: true,
                bytes: Some(putty_bytes),
            },
            DriveCScanEntry {
                rel_path: String::from("Program Files/PuTTY/unins000.exe"),
                size: sz_bytes.len() as u64,
                is_new: true,
                bytes: Some(sz_bytes),
            },
            DriveCScanEntry {
                rel_path: String::from("windows/system32/notepad.exe"),
                size: 4096,
                is_new: true,
                bytes: None,
            },
        ];

        let found = scanner.scan_drive_c("software", &entries);
        assert_eq!(found.len(), 1, "Only real putty.exe should be registered (not unins000 or windows/system32)");
        assert_eq!(found[0].display_name, "PuTTY SSH Client");
        assert_eq!(found[0].exe_win_path, "C:\\Program Files\\PuTTY\\putty.exe");
        let icon = found[0]
            .icon_rgba
            .as_ref()
            .expect("Scanner must extract real PuTTY .rsrc icon");
        assert!(icon.0 <= 48 && icon.1 <= 48 && !icon.2.is_empty());

        // Re-scanning identical drive_c produces 0 duplicates
        assert!(scanner.scan_drive_c("software", &entries).is_empty());

        // 3. Broker `/files?new=1` JSON diff + `program_installed` JSON parser
        let broker_json = r#"{"files":[{"path":"Program Files/7-Zip/7zFM.exe","size":884736,"new":true},{"path":"Program Files/7-Zip/Uninstall.exe","size":65536,"new":true}],"total":2}"#;
        let diff_entries = parse_broker_files_diff_json(broker_json);
        let diff_found = scanner.scan_drive_c("software", &diff_entries);
        assert_eq!(diff_found.len(), 1);
        assert_eq!(
            diff_found[0].exe_win_path,
            "C:\\Program Files\\7-Zip\\7zFM.exe"
        );

        let evt_json = r#"{"displayName":"7-Zip File Manager","installedWinPath":"C:\\Program Files\\7-Zip\\7zFM.exe","bottleId":"software","arch":"x64","publisher":"Igor Pavlov","version":"24.09"}"#;
        let evt_prog = parse_program_installed_json(evt_json, None).expect("parse program_installed");
        assert_eq!(evt_prog.display_name, "7-Zip File Manager");
        assert_eq!(
            evt_prog.exe_win_path,
            "C:\\Program Files\\7-Zip\\7zFM.exe"
        );
    }
}
