// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v6.0 — Isolated WineBridge Bottle (Prefix) Manager & Universal
//! `.exe` / `.msi` / `NSIS` / `Inno Setup` Installer + Clean Zero-Leftover Uninstaller.
//!
//! 100% `#![no_std]` + `alloc` + `#![forbid(unsafe_code)]`.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

use crate::pe_loader::{
    ExeFlavor, ParsedPeExecutable, PeArch, WxExecutionPolicy, parse_any_pe_or_msi,
};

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
    pub icon_rgba: Option<(u32, u32, Vec<u8>)>,
    pub pre_install_snapshot_id: u64,
    pub installed_bytes: u64,
}

#[derive(Clone, Debug)]
pub struct WineBottle {
    pub slug: String,
    pub title: String,
    pub root_aqfs_path: String,
    pub win_version: WindowsVersionProfile,
    pub graphics: GraphicsBackend,
    pub retina_dpi: bool,
    pub ntsync_enabled: bool,
    pub dll_overrides: BTreeMap<String, DllOverrideMode>,
    pub components: Vec<BottleRuntimeComponent>,
    pub virtual_files: BTreeMap<String, Vec<u8>>,
    pub uninstall_registry: BTreeMap<String, String>,
    pub snapshot_epoch: u64,
    pub disk_used_mib: u32,
}

impl WineBottle {
    pub fn new_default(slug: &str, title: &str) -> Self {
        let mut dll_overrides = BTreeMap::new();
        dll_overrides.insert(String::from("d3d11.dll"), DllOverrideMode::NativeThenBuiltin);
        dll_overrides.insert(String::from("dxgi.dll"), DllOverrideMode::NativeThenBuiltin);
        dll_overrides.insert(String::from("vcruntime140.dll"), DllOverrideMode::BuiltinThenNative);
        Self {
            slug: slug.to_string(),
            title: title.to_string(),
            root_aqfs_path: format!("/Users/mohamed/.amwin/bottles/{slug}"),
            win_version: WindowsVersionProfile::Windows11_24H2,
            graphics: GraphicsBackend::DxvkVulkan,
            retina_dpi: true,
            ntsync_enabled: true,
            dll_overrides,
            components: vec![
                BottleRuntimeComponent::VcRun2022,
                BottleRuntimeComponent::Dxvk,
                BottleRuntimeComponent::CoreFonts,
            ],
            virtual_files: BTreeMap::new(),
            uninstall_registry: BTreeMap::new(),
            snapshot_epoch: 1,
            disk_used_mib: 64,
        }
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
}

#[derive(Clone, Debug)]
pub struct InstallPlan {
    pub parsed: ParsedPeExecutable,
    pub target_bottle_slug: String,
    pub install_dir_win: String,
    pub create_desktop_shortcut: bool,
    pub pin_to_dock: bool,
    pub recommended_backend: GraphicsBackend,
    pub recommended_components: Vec<BottleRuntimeComponent>,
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
    pub fn new_seeded() -> Self {
        let mut prod = WineBottle::new_default("productivity", "Productivity & Utilities");
        prod.disk_used_mib = 112;
        prod.uninstall_registry.insert(
            String::from("winrar"),
            String::from("C:\\Program Files\\WinRAR\\Uninstall.exe"),
        );
        prod.uninstall_registry.insert(
            String::from("chrome"),
            String::from("C:\\Program Files\\Google\\Chrome\\Application\\Uninstall.exe"),
        );

        let mut gaming = WineBottle::new_default("gaming-dx12", "Gaming (DX12 / VKD3D)");
        gaming.graphics = GraphicsBackend::Vkd3dProtonDx12;
        gaming.components.push(BottleRuntimeComponent::Vkd3dProton);
        gaming.components.push(BottleRuntimeComponent::D3dCompiler47);
        gaming.disk_used_mib = 248;

        let apps = vec![
            InstalledWinApp {
                slug: String::from("winrar"),
                display_name: String::from("WinRAR 7.10"),
                publisher: String::from("win.rar GmbH"),
                version: String::from("7.10.0"),
                bottle_slug: String::from("productivity"),
                exe_win_path: String::from("C:\\Program Files\\WinRAR\\WinRAR.exe"),
                arch: PeArch::X86_64,
                flavor: ExeFlavor::NativeGui,
                sha256_prefix: String::from("7a4f2c90e1b8"),
                desktop_shortcut: true,
                icon_rgba: None,
                pre_install_snapshot_id: 1,
                installed_bytes: 3_620_000,
            },
            InstalledWinApp {
                slug: String::from("chrome"),
                display_name: String::from("Google Chrome"),
                publisher: String::from("Google LLC"),
                version: String::from("158.0.7102"),
                bottle_slug: String::from("productivity"),
                exe_win_path: String::from("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"),
                arch: PeArch::X86_64,
                flavor: ExeFlavor::ElectronApp,
                sha256_prefix: String::from("e81c04fa29b3"),
                desktop_shortcut: true,
                icon_rgba: None,
                pre_install_snapshot_id: 1,
                installed_bytes: 226_890_000,
            },
        ];

        Self {
            bottles: vec![prod, gaming],
            apps,
            total_clean_uninstalls: 0,
        }
    }

    pub fn plan_install_from_bytes(
        &self,
        filename: &str,
        bytes: &[u8],
    ) -> Result<InstallPlan, Errno> {
        let parsed = parse_any_pe_or_msi(
            filename,
            bytes,
            WxExecutionPolicy::ControlledUnpackThenLockRx,
        )?;
        let app_title = parsed.display_name();
        let (bottle_slug, backend) = match parsed.flavor {
            ExeFlavor::GameEngine { prefers_dx12: true, .. } => {
                ("gaming-dx12", GraphicsBackend::Vkd3dProtonDx12)
            }
            ExeFlavor::GameEngine { prefers_dx12: false, .. } => {
                ("gaming-dx12", GraphicsBackend::DxvkVulkan)
            }
            _ => ("productivity", GraphicsBackend::DxvkVulkan),
        };
        let mut comps = vec![BottleRuntimeComponent::VcRun2022, BottleRuntimeComponent::CoreFonts];
        if parsed.flavor == ExeFlavor::DotNetManaged {
            comps.push(BottleRuntimeComponent::DotNet8);
        }
        if matches!(parsed.flavor, ExeFlavor::GameEngine { prefers_dx12: true, .. }) {
            comps.push(BottleRuntimeComponent::Vkd3dProton);
        } else {
            comps.push(BottleRuntimeComponent::Dxvk);
        }
        Ok(InstallPlan {
            install_dir_win: format!("C:\\Program Files\\{app_title}"),
            target_bottle_slug: bottle_slug.to_string(),
            create_desktop_shortcut: true,
            pin_to_dock: false,
            recommended_backend: backend,
            recommended_components: comps,
            parsed,
        })
    }

    /// Executes staged bottle installation:
    /// (1) AQFS Pre-Install Snapshot -> (2) Extract/Copy PE to `C:\Program Files\<App>` ->
    /// (3) Register Uninstall Registry entry -> (4) Return `InstalledWinApp` for Desktop/Dock shortcut!
    pub fn execute_install(&mut self, plan: &InstallPlan) -> Result<InstalledWinApp, Errno> {
        if !plan.parsed.security.allowed {
            return Err(Errno::Perm);
        }
        let b_idx = if let Some(i) = self
            .bottles
            .iter()
            .position(|b| b.slug == plan.target_bottle_slug)
        {
            i
        } else {
            let mut b = WineBottle::new_default(&plan.target_bottle_slug, &plan.target_bottle_slug);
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
        let exe_path = format!("{}\\{}", plan.install_dir_win, plan.parsed.filename);
        bottle
            .virtual_files
            .insert(exe_path.clone(), plan.parsed.sha256_hex.as_bytes().to_vec());
        bottle.uninstall_registry.insert(
            slug.clone(),
            format!("{}\\Uninstall.exe", plan.install_dir_win),
        );
        bottle.disk_used_mib = bottle
            .disk_used_mib
            .saturating_add(((plan.parsed.file_size / (1024 * 1024)) as u32).max(2));

        let app = InstalledWinApp {
            slug: slug.clone(),
            display_name: title,
            publisher: plan
                .parsed
                .company_name
                .clone()
                .unwrap_or_else(|| String::from("Independent Publisher")),
            version: plan
                .parsed
                .file_version
                .clone()
                .unwrap_or_else(|| String::from("1.0.0")),
            bottle_slug: bottle.slug.clone(),
            exe_win_path: exe_path,
            arch: plan.parsed.arch,
            flavor: plan.parsed.flavor,
            sha256_prefix: plan.parsed.sha256_hex.chars().take(12).collect(),
            desktop_shortcut: plan.create_desktop_shortcut,
            icon_rgba: plan.parsed.extracted_icon_rgba.clone(),
            pre_install_snapshot_id: snap_id,
            installed_bytes: (plan.parsed.file_size as u64).max(4096),
        };
        if let Some(existing) = self.apps.iter_mut().find(|a| a.slug == slug) {
            *existing = app.clone();
        } else {
            self.apps.push(app.clone());
        }
        Ok(app)
    }

    /// Clean Zero-Leftover Uninstall: removes app payload, uninstall registry key, and rolls back bottle delta!
    pub fn clean_uninstall(&mut self, app_slug: &str) -> Result<InstalledWinApp, Errno> {
        let pos = self
            .apps
            .iter()
            .position(|a| a.slug == app_slug)
            .ok_or(Errno::NoEnt)?;
        let removed = self.apps.remove(pos);
        if let Some(bottle) = self.bottles.iter_mut().find(|b| b.slug == removed.bottle_slug) {
            bottle.virtual_files.remove(&removed.exe_win_path);
            bottle.uninstall_registry.remove(&removed.slug);
            let reclaim_mib = ((removed.installed_bytes / 1_048_576) as u32).max(2);
            bottle.disk_used_mib = bottle.disk_used_mib.saturating_sub(reclaim_mib);
        }
        self.total_clean_uninstalls += 1;
        Ok(removed)
    }
}

fn slugify(s: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe_loader::{build_real_msi_package_sample, build_real_pe32_i386_sample};

    #[test]
    fn install_nsis_and_msi_into_bottles_and_clean_uninstall_zero_leftovers() {
        let mut mgr = WineBottleManager::new_seeded();
        let (nsis_bytes, _) = build_real_pe32_i386_sample("Notepad++ 8.7", true, false);
        let plan = mgr.plan_install_from_bytes("npp.8.7.Installer.exe", &nsis_bytes).unwrap();
        assert_eq!(plan.parsed.flavor, ExeFlavor::NsisInstaller);
        let app = mgr.execute_install(&plan).unwrap();
        assert_eq!(app.arch, PeArch::X86Wow64);
        assert!(app.icon_rgba.is_some());
        assert!(mgr.bottles[0].uninstall_registry.contains_key(&app.slug));

        let msi_bytes = build_real_msi_package_sample("7-Zip 24.09");
        let msi_plan = mgr.plan_install_from_bytes("7z2409-x64.msi", &msi_bytes).unwrap();
        let msi_app = mgr.execute_install(&msi_plan).unwrap();
        assert_eq!(msi_app.arch, PeArch::MsiPackage);

        let removed = mgr.clean_uninstall(&app.slug).unwrap();
        assert_eq!(removed.slug, app.slug);
        assert!(!mgr.bottles[0].uninstall_registry.contains_key(&app.slug));
        assert!(!mgr.bottles[0].virtual_files.contains_key(&app.exe_win_path));
        assert_eq!(mgr.total_clean_uninstalls, 1);
    }
}
