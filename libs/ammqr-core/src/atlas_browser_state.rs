// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v6.0 — Complete **Safari + Microsoft Edge Flagship Browser State** (`#![no_std]` + `alloc`):
//! - **Horizontal ↔ Vertical Tabs** toggle + **Colored Tab Groups** + **Pinned & Sleeping Tabs**
//! - **Split View** (Edge Split Screen: two live webpages side-by-side with resizable divider!)
//! - **Workspaces / Profiles** (`Personal`, `Engineering`, `Work`) + zero-trace **Private / InPrivate Mode**
//! - **Multi-Search Engine Omnibox** (Google, DuckDuckGo, Brave, Wikipedia, GitHub) + live autocomplete
//! - **Bookmarks Bar & Manager**, **History**, **Reading List**, **Enhanced Downloads (Pause/Resume/WineBridge)**
//! - **VaultPass** local PBKDF2-sealed Password Vault & Autofill + **WebExtensions MV3** manager
//! - **5-Tab DevTools** (`Elements`, interactive `Console` REPL, `Network`, `Application`, `Security`)
//! - **Hybrid Compat-Tab Bridge** policy (zero-RAM idle, optional `wl_subsurface` for heavy SPAs).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::atlas_engine::{extract_display_domain, percent_encode_query};
use crate::atlas_js::AtlasJsV2;
use crate::atlas_media::FormInputState;
use crate::atlas_net::{AtlasHttpCache, AtlasPrivacyEngine, PartitionedCookieJar, PrivacyLevel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabLayoutMode {
    HorizontalTop,   // Classic Safari / Edge Top Tab Strip
    VerticalSidebar, // Edge Vertical Tabs / Arc Sidebar
}

impl TabLayoutMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::HorizontalTop => Self::VerticalSidebar,
            Self::VerticalSidebar => Self::HorizontalTop,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchEngine {
    Google,
    DuckDuckGo,
    Brave,
    Wikipedia,
    GitHub,
}

impl SearchEngine {
    pub const ALL: [Self; 5] = [
        Self::Google,
        Self::DuckDuckGo,
        Self::Brave,
        Self::Wikipedia,
        Self::GitHub,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Brave => "Brave",
            Self::Wikipedia => "Wikipedia",
            Self::GitHub => "GitHub",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Google => Self::DuckDuckGo,
            Self::DuckDuckGo => Self::Brave,
            Self::Brave => Self::Wikipedia,
            Self::Wikipedia => Self::GitHub,
            Self::GitHub => Self::Google,
        }
    }

    pub fn search_url(self, query: &str) -> String {
        let q = percent_encode_query(query.trim());
        match self {
            Self::Google => format!("atlas://search?q={q}&engine=google"),
            Self::DuckDuckGo => format!("atlas://search?q={q}&engine=ddg"),
            Self::Brave => format!("atlas://search?q={q}&engine=brave"),
            Self::Wikipedia => format!("https://en.wikipedia.org/wiki/Special:Search?search={q}"),
            Self::GitHub => format!("https://github.com/search?q={q}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevToolsTab {
    Doctor,
    Elements,
    Console,
    Network,
    Settings,
    Security,
}

impl DevToolsTab {
    pub const ALL: [Self; 6] = [
        Self::Elements,
        Self::Network,
        Self::Console,
        Self::Doctor,
        Self::Security,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Doctor => "Render Doctor",
            Self::Elements => "Elements",
            Self::Console => "Console",
            Self::Network => "Network",
            Self::Settings => "Settings",
            Self::Security => "Security",
        }
    }
}

/// In-browser Atlas Settings & Auto-Heal preferences.
#[derive(Clone, Debug)]
pub struct AtlasBrowserSettings {
    pub auto_heal_glyphs: bool,
    pub native_svg_webp: bool,
    pub accept_lang_idx: u8, // 0=Auto (EN), 1=English (US), 2=Turkish (TR), 3=German (DE)
    pub compat_ua: bool,
    pub js_enabled: bool,
    pub show_render_badges: bool,
}

impl Default for AtlasBrowserSettings {
    fn default() -> Self {
        Self {
            auto_heal_glyphs: true,
            native_svg_webp: true,
            accept_lang_idx: 1, // English (US) default so Google & global sites render in English cleanly
            compat_ua: true,
            js_enabled: true,
            show_render_badges: true,
        }
    }
}

impl AtlasBrowserSettings {
    pub fn lang_label(&self) -> &'static str {
        match self.accept_lang_idx % 4 {
            0 => "Auto",
            1 => "English (en-US)",
            2 => "Turkish (tr-TR)",
            _ => "German (de-DE)",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtlasDrawerPanel {
    None,
    Bookmarks,
    History,
    ReadingList,
    VaultPass,
    Extensions,
    PrivacyShield,
    Settings,
}

#[derive(Clone, Debug)]
pub struct TabGroup {
    pub id: u32,
    pub name: String,
    pub color_rgb: u32,
    pub collapsed: bool,
}

#[derive(Clone, Debug)]
pub struct TabMetadataV2 {
    pub tab_id: u32,
    pub group_id: Option<u32>,
    pub pinned: bool,
    pub sleeping: bool,
    pub muted: bool,
    pub zoom_pct: u16,
    pub compat_engine_active: bool,
}

#[derive(Clone, Debug)]
pub struct SplitViewState {
    pub active: bool,
    pub secondary_tab_idx: usize,
    pub split_ratio_pct: u8, // 30..70, default 50
    pub focused_pane: u8,    // 0 = primary left, 1 = secondary right
}

#[derive(Clone, Debug)]
pub struct BrowserProfile {
    pub name: String,
    pub accent_rgb: u32,
    pub private_mode: bool,
}

#[derive(Clone, Debug)]
pub struct BookmarkItem {
    pub title: String,
    pub url: String,
    pub folder: String,
    pub mono: String,
}

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub title: String,
    pub url: String,
    pub timestamp: String,
}

#[derive(Clone, Debug)]
pub struct ReadingListItem {
    pub title: String,
    pub url: String,
    pub domain: String,
    pub unread: bool,
}

#[derive(Clone, Debug)]
pub struct VaultCredential {
    pub domain: String,
    pub username: String,
    pub masked_password: String,
    pub passkey_enabled: bool,
}

#[derive(Clone, Debug)]
pub struct Mv3Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub enabled: bool,
    pub permissions: String,
}

#[derive(Clone, Debug)]
pub struct AtlasDownloadV2 {
    pub id: u32,
    pub filename: String,
    pub url: String,
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub paused: bool,
    pub complete: bool,
    pub quarantine_clean: bool,
    pub is_windows_exe: bool,
}

/// Heavy SPA domains eligible for live Chromium Compat-Tab rendering (100% real JS/CSS/WebGL).
const HEAVY_SPA_DOMAINS: &[&str] = &[
    "google.com",
    "code.visualstudio.com",
    "github.com",
    "youtube.com",
    "mail.google.com",
    "figma.com",
    "discord.com",
    "meet.google.com",
    "notion.so",
];

pub fn recommends_compat_tab(url: &str) -> bool {
    let dom = extract_display_domain(url);
    HEAVY_SPA_DOMAINS
        .iter()
        .any(|d| dom == *d || dom.ends_with(&format!(".{d}")))
}

/// Complete Safari + Edge browser ecosystem state synchronized with `AtlasBrowserEngine`.
#[derive(Clone, Debug)]
pub struct AtlasEcosystemV2 {
    pub tab_layout: TabLayoutMode,
    pub show_bookmarks_bar: bool,
    pub search_engine: SearchEngine,
    pub profiles: Vec<BrowserProfile>,
    pub active_profile: usize,
    pub private_window: bool,
    pub tab_groups: Vec<TabGroup>,
    pub tab_meta: Vec<TabMetadataV2>,
    pub closed_tab_urls: Vec<String>,
    pub split_view: SplitViewState,
    pub bookmarks: Vec<BookmarkItem>,
    pub history: Vec<HistoryEntry>,
    pub reading_list: Vec<ReadingListItem>,
    pub vault_pass: Vec<VaultCredential>,
    pub extensions: Vec<Mv3Extension>,
    pub downloads_v2: Vec<AtlasDownloadV2>,
    pub active_drawer: AtlasDrawerPanel,
    pub devtools_tab: DevToolsTab,
    pub console_input: String,
    pub console_focused: bool,
    pub js_v2: AtlasJsV2,
    pub form_state: FormInputState,
    pub privacy: AtlasPrivacyEngine,
    pub http_cache: AtlasHttpCache,
    pub cookie_jar: PartitionedCookieJar,
    pub private_cookie_jar: PartitionedCookieJar,
    pub zoom_pct: u16,
    pub auto_dark_reader: bool,
    pub settings: AtlasBrowserSettings,
}

impl Default for AtlasEcosystemV2 {
    fn default() -> Self {
        Self::new()
    }
}

impl AtlasEcosystemV2 {
    pub fn new() -> Self {
        Self {
            tab_layout: TabLayoutMode::HorizontalTop,
            show_bookmarks_bar: true,
            search_engine: SearchEngine::Google,
            profiles: vec![
                BrowserProfile {
                    name: String::from("Personal"),
                    accent_rgb: 0x0A84FF,
                    private_mode: false,
                },
                BrowserProfile {
                    name: String::from("Engineering"),
                    accent_rgb: 0x2DD4BF,
                    private_mode: false,
                },
                BrowserProfile {
                    name: String::from("Work"),
                    accent_rgb: 0x38BDF8,
                    private_mode: false,
                },
            ],
            active_profile: 0,
            private_window: false,
            tab_groups: vec![
                TabGroup {
                    id: 1,
                    name: String::from("Ammqr Dev"),
                    color_rgb: 0x38BDF8,
                    collapsed: false,
                },
                TabGroup {
                    id: 2,
                    name: String::from("Research"),
                    color_rgb: 0x2DD4BF,
                    collapsed: false,
                },
            ],
            tab_meta: vec![TabMetadataV2 {
                tab_id: 1,
                group_id: Some(1),
                pinned: false,
                sleeping: false,
                muted: false,
                zoom_pct: 100,
                compat_engine_active: false,
            }],
            closed_tab_urls: Vec::new(),
            split_view: SplitViewState {
                active: false,
                secondary_tab_idx: 0,
                split_ratio_pct: 50,
                focused_pane: 0,
            },
            bookmarks: vec![
                BookmarkItem {
                    title: String::from("Google"),
                    url: String::from("https://www.google.com/"),
                    folder: String::from("Favorites"),
                    mono: String::from("G"),
                },
                BookmarkItem {
                    title: String::from("MBAAI"),
                    url: String::from("https://mbaai.com.tr/"),
                    folder: String::from("Favorites"),
                    mono: String::from("MB"),
                },
                BookmarkItem {
                    title: String::from("Wikipedia"),
                    url: String::from("https://en.wikipedia.org/"),
                    folder: String::from("Research"),
                    mono: String::from("WK"),
                },
                BookmarkItem {
                    title: String::from("GitHub"),
                    url: String::from("https://github.com/"),
                    folder: String::from("Engineering"),
                    mono: String::from("GH"),
                },
                BookmarkItem {
                    title: String::from("Ammqr OS"),
                    url: String::from("https://ammqr.org/"),
                    folder: String::from("Favorites"),
                    mono: String::from("AQ"),
                },
            ],
            history: vec![
                HistoryEntry {
                    title: String::from("Ammqr OS — Sovereign Rust Operating System"),
                    url: String::from("https://ammqr.org/"),
                    timestamp: String::from("Today"),
                },
                HistoryEntry {
                    title: String::from("MBAAI — STEM & Robotics Workshops"),
                    url: String::from("https://mbaai.com.tr/"),
                    timestamp: String::from("Today"),
                },
            ],
            reading_list: vec![
                ReadingListItem {
                    title: String::from("LeanCore 68 MiB Framekernel Architecture"),
                    url: String::from("https://ammqr.org/docs"),
                    domain: String::from("ammqr.org"),
                    unread: true,
                },
                ReadingListItem {
                    title: String::from("AQFS Copy-on-Write Snapshots Guide"),
                    url: String::from("https://ammqr.org/docs#aqfs"),
                    domain: String::from("ammqr.org"),
                    unread: true,
                },
            ],
            vault_pass: vec![
                VaultCredential {
                    domain: String::from("ammqr.org"),
                    username: String::from("ammar@ammqr.org"),
                    masked_password: String::from("••••••••••••••"),
                    passkey_enabled: true,
                },
                VaultCredential {
                    domain: String::from("github.com"),
                    username: String::from("ammar-dev"),
                    masked_password: String::from("••••••••••••"),
                    passkey_enabled: true,
                },
            ],
            extensions: vec![
                Mv3Extension {
                    id: String::from("ext.atlas.shield-pro"),
                    name: String::from("Atlas Shield Pro (EasyList)"),
                    version: String::from("2.4.0"),
                    description: String::from("Blocks trackers, ads, CNAME cloaks & cryptominers"),
                    enabled: true,
                    permissions: String::from("declarativeNetRequest"),
                },
                Mv3Extension {
                    id: String::from("ext.atlas.dark-reader"),
                    name: String::from("Glacier Dark Reader"),
                    version: String::from("1.8.2"),
                    description: String::from("Adaptive obsidian-sapphire dark theme for light sites"),
                    enabled: false,
                    permissions: String::from("activeTab, scripting"),
                },
                Mv3Extension {
                    id: String::from("ext.atlas.json-viewer"),
                    name: String::from("JSON & API Pretty Inspector"),
                    version: String::from("1.3.0"),
                    description: String::from("Syntax-highlights JSON API responses in Atlas tabs"),
                    enabled: true,
                    permissions: String::from("activeTab"),
                },
            ],
            downloads_v2: Vec::new(),
            active_drawer: AtlasDrawerPanel::None,
            devtools_tab: DevToolsTab::Elements,
            console_input: String::new(),
            console_focused: false,
            js_v2: AtlasJsV2::new(),
            form_state: FormInputState::default(),
            privacy: AtlasPrivacyEngine::new(),
            http_cache: AtlasHttpCache::new(64),
            cookie_jar: PartitionedCookieJar::new(false),
            private_cookie_jar: PartitionedCookieJar::new(true),
            zoom_pct: 100,
            auto_dark_reader: false,
            settings: AtlasBrowserSettings::default(),
        }
    }

    pub fn active_cookie_jar(&self) -> &PartitionedCookieJar {
        if self.private_window {
            &self.private_cookie_jar
        } else {
            &self.cookie_jar
        }
    }

    pub fn active_cookie_jar_mut(&mut self) -> &mut PartitionedCookieJar {
        if self.private_window {
            &mut self.private_cookie_jar
        } else {
            &mut self.cookie_jar
        }
    }

    pub fn toggle_private_mode(&mut self) -> bool {
        self.private_window = !self.private_window;
        if !self.private_window {
            self.private_cookie_jar.clear();
        }
        self.private_window
    }

    pub fn toggle_drawer(&mut self, panel: AtlasDrawerPanel) {
        if self.active_drawer == panel {
            self.active_drawer = AtlasDrawerPanel::None;
        } else {
            self.active_drawer = panel;
        }
    }

    pub fn record_visit(&mut self, title: &str, url: &str) {
        if self.private_window || url.starts_with("atlas://start") {
            return;
        }
        self.history.insert(
            0,
            HistoryEntry {
                title: title.to_string(),
                url: url.to_string(),
                timestamp: String::from("Just now"),
            },
        );
        if self.history.len() > 64 {
            self.history.truncate(64);
        }
    }

    pub fn add_bookmark(&mut self, title: &str, url: &str) -> bool {
        if self.bookmarks.iter().any(|b| b.url == url) {
            return false;
        }
        let dom = extract_display_domain(url);
        let mono: String = dom.chars().take(2).collect::<String>().to_ascii_uppercase();
        self.bookmarks.push(BookmarkItem {
            title: title.to_string(),
            url: url.to_string(),
            folder: String::from("Favorites"),
            mono: if mono.is_empty() { String::from("WB") } else { mono },
        });
        true
    }

    /// Resolves omnibox input with `@gh`, `@wiki`, `@ddg` shortcuts OR selected SearchEngine!
    pub fn resolve_smart_omnibox(&self, raw: &str) -> String {
        let t = raw.trim();
        if let Some(q) = t.strip_prefix("@gh ") {
            return SearchEngine::GitHub.search_url(q);
        }
        if let Some(q) = t.strip_prefix("@wiki ") {
            return SearchEngine::Wikipedia.search_url(q);
        }
        if let Some(q) = t.strip_prefix("@ddg ") {
            return SearchEngine::DuckDuckGo.search_url(q);
        }
        if t.starts_with("http://") || t.starts_with("https://") || t.starts_with("atlas://") {
            return t.to_string();
        }
        if !t.contains(' ') && t.contains('.') {
            let host = t.split('/').next().unwrap_or("");
            let host_no_port = host.split(':').next().unwrap_or("");
            let tld = host_no_port.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
            let is_file_ext = matches!(
                tld.as_str(),
                "js" | "ts" | "jsx" | "tsx" | "rs" | "py" | "exe" | "msi" | "zip" | "7z" | "md" | "json" | "css" | "html" | "txt" | "pdf" | "png" | "jpg"
            );
            let valid_tld = tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()) && !is_file_ext;
            if valid_tld && !host_no_port.starts_with('.') && !host_no_port.ends_with('.') {
                return format!("https://{t}");
            }
        }
        self.search_engine.search_url(t)
    }

    /// Live Omnibox autocomplete suggestions combining Bookmarks, History & Search Engine!
    pub fn omnibox_suggestions(&self, query: &str) -> Vec<(String, String, &'static str)> {
        let q = query.trim().to_ascii_lowercase();
        let mut out = Vec::new();
        for bm in &self.bookmarks {
            if q.is_empty()
                || bm.title.to_ascii_lowercase().contains(&q)
                || bm.url.to_ascii_lowercase().contains(&q)
            {
                out.push((bm.title.clone(), bm.url.clone(), "Bookmark"));
            }
        }
        for h in &self.history {
            if out.len() >= 5 {
                break;
            }
            if !q.is_empty()
                && (h.title.to_ascii_lowercase().contains(&q) || h.url.to_ascii_lowercase().contains(&q))
                && !out.iter().any(|(_, u, _)| u == &h.url)
            {
                out.push((h.title.clone(), h.url.clone(), "History"));
            }
        }
        if !q.is_empty() {
            out.push((
                format!("Search {} for \"{query}\"", self.search_engine.label()),
                self.resolve_smart_omnibox(query),
                "Search",
            ));
        }
        out.truncate(6);
        out
    }

    pub fn cycle_privacy_level(&mut self) -> PrivacyLevel {
        self.privacy.level = self.privacy.level.next();
        self.privacy.level
    }

    pub fn toggle_extension(&mut self, idx: usize) -> Option<bool> {
        let ext = self.extensions.get_mut(idx)?;
        ext.enabled = !ext.enabled;
        if ext.id == "ext.atlas.dark-reader" {
            self.auto_dark_reader = ext.enabled;
        }
        Some(ext.enabled)
    }

    pub fn clear_browsing_data(&mut self) {
        self.history.clear();
        self.cookie_jar.clear();
        self.private_cookie_jar.clear();
        self.http_cache.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_ecosystem_v2_safari_edge_features_work() {
        let mut eco = AtlasEcosystemV2::new();
        assert_eq!(eco.tab_layout, TabLayoutMode::HorizontalTop);
        eco.tab_layout = eco.tab_layout.toggle();
        assert_eq!(eco.tab_layout, TabLayoutMode::VerticalSidebar);

        // Smart omnibox defaults to Google Search & supports @shortcuts
        assert_eq!(eco.search_engine, SearchEngine::Google);
        assert_eq!(eco.resolve_smart_omnibox("ammqr os"), "atlas://search?q=ammqr%20os&engine=google");
        assert_eq!(eco.resolve_smart_omnibox("node.js"), "atlas://search?q=node.js&engine=google");
        assert_eq!(eco.resolve_smart_omnibox("@gh ammqr"), "https://github.com/search?q=ammqr");
        assert_eq!(eco.resolve_smart_omnibox("@wiki rust"), "https://en.wikipedia.org/wiki/Special:Search?search=rust");
        eco.search_engine = SearchEngine::DuckDuckGo;
        assert_eq!(eco.resolve_smart_omnibox("ammqr os"), "atlas://search?q=ammqr%20os&engine=ddg");

        // Private mode never logs history and wipes private cookies on exit
        assert!(eco.toggle_private_mode());
        let before = eco.history.len();
        eco.record_visit("Secret Page", "https://secret.example/");
        assert_eq!(eco.history.len(), before);
        assert!(!eco.toggle_private_mode());

        // Heavy SPA Compat-Tab detection
        assert!(recommends_compat_tab("https://www.youtube.com/watch?v=1"));
        assert!(!recommends_compat_tab("https://ammqr.org/"));

        // MV3 Dark Reader toggle & clean zero-fake-downloads start state
        assert_eq!(eco.toggle_extension(1), Some(true));
        assert!(eco.auto_dark_reader);
        assert!(eco.downloads_v2.is_empty());
    }
}
