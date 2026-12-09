// SPDX-License-Identifier: GPL-3.0-only

//! Unified Clean-Name Application Registry for Ammqr OS (`v3.9.0-clarity`).
//! Internal enum identifiers preserve compile stability while 100% of user-facing
//! names follow pure macOS Sequoia "Invisible Technology" clarity (zero CamelCase/jargon).

pub const APP_COUNT: usize = 26;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub enum AppId {
    // Core
    ShellX = 0,       // Terminal
    Vault = 1,        // Files
    Settings = 2,     // Settings
    Orb = 3,          // Store
    XRay = 4,         // (Consolidated into Activity)
    Monitor = 5,      // Activity
    // Productivity
    CodexNotes = 6,   // Notes
    LedgerCalc = 7,   // Calculator
    Chronos = 8,      // Clock
    FolioReader = 9,  // Preview
    Agenda = 10,      // Reminders
    // Developer
    ForgeIde = 11,    // Code (includes Source Control)
    GitGraph = 12,    // (Consolidated into Code)
    HexLab = 13,      // (Expert tool, hidden from consumer list)
    ApiBench = 14,    // (Expert tool, hidden from consumer list)
    SqlVault = 15,    // Tables
    // Web & Security
    Keyring = 16,     // Passwords (hidden from main clutter)
    PacketScope = 17, // (Consolidated into Activity -> Network)
    AegisGuard = 18,  // (Consolidated into Settings -> Privacy & Security)
    NavisBrowser = 19, // Atlas
    // Media & Creative
    PrismGallery = 20, // (Consolidated into Preview)
    CanvasStudio = 21, // Canvas
    SonataAudio = 22,  // Music
    // Utilities
    DiskCraft = 23,   // Disks
    ClipVault = 24,   // (Invisible clipboard service)
    ArchiveBox = 25,  // (Invisible archive service)
}

impl AppId {
    #[allow(dead_code)]
    pub const ALL: [AppId; APP_COUNT] = [
        AppId::ShellX,
        AppId::Vault,
        AppId::Settings,
        AppId::Orb,
        AppId::XRay,
        AppId::Monitor,
        AppId::CodexNotes,
        AppId::LedgerCalc,
        AppId::Chronos,
        AppId::FolioReader,
        AppId::Agenda,
        AppId::ForgeIde,
        AppId::GitGraph,
        AppId::HexLab,
        AppId::ApiBench,
        AppId::SqlVault,
        AppId::Keyring,
        AppId::PacketScope,
        AppId::AegisGuard,
        AppId::NavisBrowser,
        AppId::PrismGallery,
        AppId::CanvasStudio,
        AppId::SonataAudio,
        AppId::DiskCraft,
        AppId::ClipVault,
        AppId::ArchiveBox,
    ];

    #[allow(dead_code)]
    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }

    pub fn icon_idx(self) -> usize {
        let i = self as usize;
        if i < 6 { i } else { i + 1 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppCategory {
    Core = 0,
    Productivity = 1,
    Developer = 2,
    Security = 3,
    Media = 4,
    Utilities = 5,
}

pub const CATEGORY_LABELS: [&str; 6] = [
    "All",
    "Productivity",
    "Developer",
    "Internet",
    "Creative",
    "Utilities",
];

#[derive(Clone, Copy)]
pub struct AppMeta {
    pub id: AppId,
    pub name: &'static str,
    pub short_name: &'static str,
    pub subtitle: &'static str,
    pub category: AppCategory,
    pub default_rect: (i32, i32, i32, i32),
    pub visible_in_apps: bool,
}

pub const APP_CATALOG: [AppMeta; APP_COUNT] = [
    // Core
    AppMeta { id: AppId::ShellX,       name: "Terminal",   short_name: "Terminal",   subtitle: "Command line",          category: AppCategory::Core,         default_rect: (134, 70, 560, 504), visible_in_apps: true },
    AppMeta { id: AppId::Vault,        name: "Files",      short_name: "Files",      subtitle: "Folders & files",       category: AppCategory::Core,         default_rect: (136, 54, 868, 536), visible_in_apps: true },
    AppMeta { id: AppId::Settings,     name: "Settings",   short_name: "Settings",   subtitle: "System preferences",    category: AppCategory::Core,         default_rect: (136, 42, 868, 586), visible_in_apps: true },
    AppMeta { id: AppId::Orb,          name: "Store",      short_name: "Store",      subtitle: "Discover & install",    category: AppCategory::Core,         default_rect: (272, 76, 736, 504), visible_in_apps: true },
    AppMeta { id: AppId::XRay,         name: "Activity",   short_name: "Activity",   subtitle: "System performance",    category: AppCategory::Utilities,    default_rect: (264, 74, 752, 504), visible_in_apps: false },
    AppMeta { id: AppId::Monitor,      name: "Activity",   short_name: "Activity",   subtitle: "CPU, RAM & network",    category: AppCategory::Utilities,    default_rect: (264, 74, 752, 504), visible_in_apps: true },
    // Productivity
    AppMeta { id: AppId::CodexNotes,   name: "Notes",      short_name: "Notes",      subtitle: "Notes & checklists",    category: AppCategory::Productivity, default_rect: (236, 72, 808, 508), visible_in_apps: true },
    AppMeta { id: AppId::LedgerCalc,   name: "Calculator", short_name: "Calculator", subtitle: "Math & graphing",       category: AppCategory::Productivity, default_rect: (356, 76, 568, 504), visible_in_apps: true },
    AppMeta { id: AppId::Chronos,      name: "Clock",      short_name: "Clock",      subtitle: "World clock & timer",   category: AppCategory::Productivity, default_rect: (256, 74, 768, 504), visible_in_apps: true },
    AppMeta { id: AppId::FolioReader,  name: "Preview",    short_name: "Preview",    subtitle: "Docs & images",         category: AppCategory::Productivity, default_rect: (224, 70, 832, 512), visible_in_apps: true },
    AppMeta { id: AppId::Agenda,       name: "Reminders",  short_name: "Reminders",  subtitle: "Lists & reminders",     category: AppCategory::Productivity, default_rect: (210, 72, 860, 508), visible_in_apps: true },
    // Developer
    AppMeta { id: AppId::ForgeIde,     name: "Code",       short_name: "Code",       subtitle: "Code & Git editor",     category: AppCategory::Developer,    default_rect: (212, 70, 856, 512), visible_in_apps: true },
    AppMeta { id: AppId::GitGraph,     name: "Code",       short_name: "Code",       subtitle: "Source control",        category: AppCategory::Developer,    default_rect: (212, 70, 856, 512), visible_in_apps: false },
    AppMeta { id: AppId::HexLab,       name: "Inspector",  short_name: "Inspector",  subtitle: "Binary inspector",      category: AppCategory::Developer,    default_rect: (224, 72, 832, 508), visible_in_apps: false },
    AppMeta { id: AppId::ApiBench,     name: "Requests",   short_name: "Requests",   subtitle: "Network requests",      category: AppCategory::Developer,    default_rect: (232, 74, 816, 504), visible_in_apps: false },
    AppMeta { id: AppId::SqlVault,     name: "Tables",     short_name: "Tables",     subtitle: "Data & sheets",         category: AppCategory::Productivity, default_rect: (228, 74, 824, 504), visible_in_apps: true },
    // Internet & Security
    AppMeta { id: AppId::Keyring,      name: "Passwords",  short_name: "Passwords",  subtitle: "Saved credentials",     category: AppCategory::Utilities,    default_rect: (246, 74, 788, 504), visible_in_apps: false },
    AppMeta { id: AppId::PacketScope,  name: "Activity",   short_name: "Activity",   subtitle: "Network activity",      category: AppCategory::Utilities,    default_rect: (264, 74, 752, 504), visible_in_apps: false },
    AppMeta { id: AppId::AegisGuard,   name: "Settings",   short_name: "Settings",   subtitle: "Privacy & Security",    category: AppCategory::Core,         default_rect: (244, 72, 792, 508), visible_in_apps: false },
    AppMeta { id: AppId::NavisBrowser, name: "Atlas",      short_name: "Atlas",      subtitle: "Web browser",           category: AppCategory::Security,     default_rect: (64, 42, 1152, 586), visible_in_apps: true },
    // Creative
    AppMeta { id: AppId::PrismGallery, name: "Preview",    short_name: "Preview",    subtitle: "Image viewer",          category: AppCategory::Media,        default_rect: (240, 74, 800, 504), visible_in_apps: false },
    AppMeta { id: AppId::CanvasStudio, name: "Canvas",     short_name: "Canvas",     subtitle: "Drawing & sketches",    category: AppCategory::Media,        default_rect: (252, 72, 776, 510), visible_in_apps: true },
    AppMeta { id: AppId::SonataAudio,  name: "Music",      short_name: "Music",      subtitle: "Audio & playback",      category: AppCategory::Media,        default_rect: (268, 76, 744, 500), visible_in_apps: true },
    // Utilities
    AppMeta { id: AppId::DiskCraft,    name: "Disks",      short_name: "Disks",      subtitle: "Storage & backups",     category: AppCategory::Utilities,    default_rect: (240, 74, 800, 504), visible_in_apps: false },
    AppMeta { id: AppId::ClipVault,    name: "Clipboard",  short_name: "Clipboard",  subtitle: "Clipboard history",     category: AppCategory::Utilities,    default_rect: (268, 76, 744, 500), visible_in_apps: false },
    AppMeta { id: AppId::ArchiveBox,   name: "Archive",    short_name: "Archive",    subtitle: "Archive service",       category: AppCategory::Utilities,    default_rect: (244, 74, 792, 504), visible_in_apps: false },
];

pub fn app_display_name(app: AppId, tr: bool) -> &'static str {
    if !tr {
        return APP_CATALOG[app as usize].short_name;
    }
    match app {
        AppId::ShellX => "Terminal",
        AppId::Vault => "Dosyalar",
        AppId::Settings | AppId::AegisGuard => "Ayarlar",
        AppId::Orb => "Mağaza",
        AppId::XRay | AppId::Monitor | AppId::PacketScope => "Etkinlik",
        AppId::CodexNotes => "Notlar",
        AppId::LedgerCalc => "Hesap Makinesi",
        AppId::Chronos => "Saat",
        AppId::FolioReader | AppId::PrismGallery => "Önizleme",
        AppId::Agenda => "Anımsatıcılar",
        AppId::ForgeIde | AppId::GitGraph => "Kod",
        AppId::HexLab => "İnceleyici",
        AppId::ApiBench => "İstekler",
        AppId::SqlVault => "Tablolar",
        AppId::Keyring => "Parolalar",
        AppId::NavisBrowser => "Atlas",
        AppId::CanvasStudio => "Tuval",
        AppId::SonataAudio => "Müzik",
        AppId::DiskCraft => "Diskler",
        AppId::ClipVault => "Pano",
        AppId::ArchiveBox => "Arşiv",
    }
}

pub fn app_subtitle_i18n(app: AppId, tr: bool) -> &'static str {
    if !tr {
        return APP_CATALOG[app as usize].subtitle;
    }
    match app {
        AppId::ShellX => "Komut satırı",
        AppId::Vault => "Klasör & dosyalar",
        AppId::Settings | AppId::AegisGuard => "Sistem tercihleri",
        AppId::Orb => "Uygulama keşfet",
        AppId::XRay | AppId::Monitor | AppId::PacketScope => "CPU, RAM & ağ",
        AppId::CodexNotes => "Not & listeler",
        AppId::LedgerCalc => "Matematik & grafik",
        AppId::Chronos => "Dünya saati & sayaç",
        AppId::FolioReader | AppId::PrismGallery => "Belge & görseller",
        AppId::Agenda => "Görev & takvim",
        AppId::ForgeIde | AppId::GitGraph => "Kod & Git editörü",
        AppId::HexLab => "İkili inceleyici",
        AppId::ApiBench => "Ağ istekleri",
        AppId::SqlVault => "Veri & tablolar",
        AppId::Keyring => "Kayıtlı parolalar",
        AppId::NavisBrowser => "Web tarayıcısı",
        AppId::CanvasStudio => "Çizim & eskiz",
        AppId::SonataAudio => "Ses & müzik",
        AppId::DiskCraft => "Depolama & yedek",
        AppId::ClipVault => "Pano geçmişi",
        AppId::ArchiveBox => "Arşiv servisi",
    }
}
