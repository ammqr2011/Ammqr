// SPDX-License-Identifier: GPL-3.0-only

//! Ammqr OS v4.0 `Files` Application — macOS Sequoia Finder + Marta/Transmit UI.
//!
//! Zero stubs, 100% English Progressive Disclosure:
//! - Full-height vibrancy sidebar (`Favorites`, `Locations` with `⏏`, `Tags` 7 pastel dots, `Smart Folders`)
//! - Ghost Tab Bar (hidden with 1 tab; appears cleanly on `Cmd+T` / middle-click)
//! - Split View (`Dual Pane`, `Cmd+D`, `Tab` switches focus)
//! - 4 Real Views (`Icons`, `List` with inline tree disclosure & sorting, `Miller Columns` with live preview column, `Gallery` with filmstrip)
//! - Interactive `24px` bottom `Path Bar` + status bar + optional `48-128px` icon slider
//! - Context-aware `Quick Actions`, Enriched `Space` Preview, `Batch Rename`, `Previous Versions`, `Connect to Server (Cmd+K)`,
//!   Smart Conflict Resolver, Smart Safe Eject, Transfers Progress Pie Popover, and `Get Info` (`Optimize Storage`).

use std::collections::BTreeMap;

use ammqr_core::apps_core::{SyntaxHighlighter, TokenKind};
use ammqr_core::files_engine::{
    BatchRenameMode, ConflictResolution, EjectBlocked, FileKind, FileNode, FilesEngine,
    FilesViewMode, FsFormat, LocationKind, MountedLocation, NodeId, SearchScope, SortColumn,
    TAG_COLORS, TAG_NAMES, compute_batch_name, format_bytes_human, split_stem_ext,
};
use ammqr_core::ssh_netfs::{
    KnownHostVerify, NetFsDaemon, RemoteProtocol, Ssh2Server, SshAuthMethod, SshConnectError,
    parse_server_url,
};

use crate::gfx::{ICON_ATLAS_LEN, blit_rgba_squircle_icon, blit_squircle_icon, draw_aa_line, draw_checkbox_themed, draw_file_icon_scaled_themed, draw_folder_icon_scaled, draw_icon_file_sm, draw_icon_folder_sm, draw_icon_search, draw_progress_pie, draw_rounded_border, draw_soft_shadow, draw_subtle_shadow, draw_sym_apps, draw_sym_chevron_down, draw_sym_chevron_left, draw_sym_chevron_right, draw_sym_clock_sm, draw_sym_columns, draw_sym_desktop, draw_sym_doc, draw_sym_download, draw_sym_drive, draw_sym_eject, draw_sym_gallery, draw_sym_grid, draw_sym_list, draw_sym_server, draw_sym_shield, draw_sym_smart_folder, draw_sym_spinner, draw_sym_trash, draw_win_exe_icon, fill_aa_circle, fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass, fill_vibrancy_glass_left_rounded};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{AZURE, CRIMSON, VERDIGRIS, draw_neutral_btn_themed, draw_pill_btn};

const SIDEBAR_W: i32 = 188;
const TOOLBAR_H: i32 = 48;
const TABBAR_H: i32 = 28;
const PATHBAR_H: i32 = 26;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaneSource {
    Folder(NodeId),
    Recents,
    Tag(usize),
    SmartFolder(u32),
}

#[derive(Clone, Debug)]
pub struct PaneState {
    pub source: PaneSource,
    pub back_stack: Vec<PaneSource>,
    pub forward_stack: Vec<PaneSource>,
    pub selected_ids: Vec<NodeId>,
    pub expanded_folders: Vec<NodeId>,
    pub scroll_row: usize,
    pub sort_col: SortColumn,
    pub sort_asc: bool,
    pub icon_px: i32,
}

impl PaneState {
    pub fn new(folder_id: NodeId) -> Self {
        Self {
            source: PaneSource::Folder(folder_id),
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            selected_ids: Vec::new(),
            expanded_folders: Vec::new(),
            scroll_row: 0,
            sort_col: SortColumn::Name,
            sort_asc: true,
            icon_px: 58,
        }
    }

    pub fn navigate(&mut self, next: PaneSource) {
        if self.source != next {
            self.back_stack.push(self.source.clone());
            if self.back_stack.len() > 24 {
                self.back_stack.remove(0);
            }
            self.forward_stack.clear();
            self.source = next;
            self.selected_ids.clear();
            self.scroll_row = 0;
        }
    }

    pub fn go_back(&mut self) -> bool {
        if let Some(prev) = self.back_stack.pop() {
            self.forward_stack.push(self.source.clone());
            self.source = prev;
            self.selected_ids.clear();
            self.scroll_row = 0;
            true
        } else {
            false
        }
    }

    pub fn go_forward(&mut self) -> bool {
        if let Some(next) = self.forward_stack.pop() {
            self.back_stack.push(self.source.clone());
            self.source = next;
            self.selected_ids.clear();
            self.scroll_row = 0;
            true
        } else {
            false
        }
    }

    pub fn primary_selected(&self) -> Option<NodeId> {
        self.selected_ids.first().copied()
    }
}

#[derive(Clone, Debug)]
pub struct FilesTab {
    pub view_mode: FilesViewMode,
    pub dual_pane: bool,
    pub active_pane: usize,
    pub panes: [PaneState; 2],
}

impl FilesTab {
    pub fn new(primary_folder: NodeId, secondary_folder: NodeId) -> Self {
        Self {
            view_mode: FilesViewMode::Icons,
            dual_pane: false,
            active_pane: 0,
            panes: [PaneState::new(primary_folder), PaneState::new(secondary_folder)],
        }
    }

    pub fn active(&self) -> &PaneState {
        &self.panes[self.active_pane.min(1)]
    }

    pub fn active_mut(&mut self) -> &mut PaneState {
        &mut self.panes[self.active_pane.min(1)]
    }
}

#[derive(Clone, Debug)]
pub enum FilesOverlay {
    SpacePreview {
        node_id: NodeId,
        zoom_pct: u16,
        pdf_page: usize,
        audio_playing: bool,
        audio_pct: u8,
    },
    BatchRename {
        ids: Vec<NodeId>,
        mode_idx: usize, // 0=Format Counter, 1=Replace Text, 2=Add Text
        find_text: String,
        replace_text: String,
        base_text: String,
        as_prefix: bool,
    },
    PreviousVersions {
        node_id: NodeId,
        selected_idx: usize,
    },
    ConnectServer {
        url_input: String,
        list_tab: usize, // 0=Favorites, 1=Recent, 2=SSH Config
        show_hint: bool,
        error_msg: String,
    },
    VerifyServerIdentity {
        url_input: String,
        host: String,
        port: u16,
        key_type: String,
        fingerprint: String,
        expected_fp: Option<String>,
        pub_blob: Vec<u8>,
        mitm_changed: bool,
    },
    ServerAuth {
        url_input: String,
        host: String,
        port: u16,
        as_guest: bool,
        user_name: String,
        use_ssh_key: bool,
        password_input: String,
        passphrase_input: String,
        selected_key_idx: usize,
        remember_keychain: bool,
        focus_field: u8, // 0=Name, 1=Password/Passphrase
        error_msg: String,
    },
    ConflictDialog {
        apply_to_all: bool,
    },
    SmartEjectAlert(EjectBlocked),
    GetInfo {
        node_id: NodeId,
        optimize_msg: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct FilesContextMenu {
    pub open: bool,
    pub x: i32,
    pub y: i32,
    pub target_node: Option<NodeId>,
    pub quick_actions_open: bool,
}

#[derive(Clone, Debug)]
pub struct DragState {
    pub node_ids: Vec<NodeId>,
    pub origin_x: i32,
    pub origin_y: i32,
    pub moved: bool,
    pub hover_target: Option<NodeId>,
    pub hover_tab: Option<usize>,
    pub hover_ms: u32,
}

/// Actions returned from `FilesAppState` up to the `Desktop` compositor (`lib.rs`).
#[derive(Default)]
pub struct FilesAction {
    pub toast: Option<String>,
    pub open_app: Option<usize>,
    pub open_terminal_at: Option<String>,
    pub open_ssh_terminal: Option<(u32, String)>, // (mount_id, remote_dir)
    pub open_code_file: Option<(String, String)>,
    pub open_code_remote: Option<(u32, String, String, String)>, // (mount_id, remote_path, filename, content)
    pub open_note_file: Option<(String, String)>,
    pub open_preview_node: Option<NodeId>,
    pub launch_vfs_node: Option<NodeId>,
    pub install_exe: Option<(String, usize)>,
    pub set_wallpaper_accent: Option<usize>,
    pub copy_clipboard: Option<String>,
    pub export_host_file: Option<(String, Vec<u8>)>,
}

pub struct FilesAppState {
    pub engine: FilesEngine,
    pub netfs: NetFsDaemon,
    pub remote_node_map: BTreeMap<NodeId, (u32, String)>, // NodeId -> (mount_id, remote_path)
    pub loc_to_mount: BTreeMap<u32, u32>,                 // FilesEngine LocationId -> NetFs MountId
    pub loading_dir_ms: u32,
    pub ui_tick_ms: u32,
    pub tabs: Vec<FilesTab>,
    pub active_tab: usize,
    // Collapsible & Scrollable Sidebar Sections
    pub fav_open: bool,
    pub loc_open: bool,
    pub tags_open: bool,
    pub sidebar_scroll: i32,
    // Search Bar (expands scope bar ONLY when active/non-empty)
    pub search_focused: bool,
    pub search_query: String,
    pub search_scope: SearchScope,
    // Inline Rename (stem-only with select-all highlight!)
    pub renaming_node: Option<NodeId>,
    pub rename_stem_buf: String,
    pub rename_ext: String,
    pub rename_select_all: bool,
    pub batch_rename_field: u8,
    // Cached exact breadcrumb hitboxes, sidebar drop targets & live slider drag
    pub path_crumbs: std::cell::RefCell<Vec<(i32, i32, NodeId)>>,
    pub sidebar_drop_rects: std::cell::RefCell<Vec<(i32, i32, NodeId)>>,
    pub dragging_icon_slider: bool,
    pub last_rename_box: std::cell::RefCell<Option<(i32, i32, i32, i32)>>,
    // Popovers & Overlays
    pub ctx_menu: FilesContextMenu,
    pub overlay: Option<FilesOverlay>,
    pub space_preview_anim: f32,
    pub closing_preview: Option<(FilesOverlay, f32)>,
    pub transfers_popover_open: bool,
    pub history_popover_open: bool,
    // Selection & Drag / Spring-Loaded / Type-Ahead
    pub marquee_start: Option<(i32, i32)>,
    pub marquee_cur: Option<(i32, i32)>,
    pub drag: Option<DragState>,
    pub type_ahead_buf: String,
    pub type_ahead_ms: u32,
    pub last_click_node: Option<NodeId>,
    pub last_click_ms: u64,
    // Hover coordinates inside screen space
    pub mouse_x: i32,
    pub mouse_y: i32,
    pub locale: usize,
    // Cross-folder file clipboard (Copy / Cut -> Paste)
    pub clipboard_ids: Vec<NodeId>,
    pub clipboard_cut: bool,
    pub last_icon_cols: std::cell::Cell<usize>,
    #[allow(clippy::type_complexity)]
    pub pe_icon_cache: std::cell::RefCell<BTreeMap<(NodeId, usize), Option<(u32, u32, Vec<u8>)>>>,
}

impl FilesAppState {
    pub fn new() -> Self {
        let engine = FilesEngine::new_seeded();
        let init_tab = FilesTab::new(engine.applications_id, engine.documents_id);
        Self {
            engine,
            netfs: NetFsDaemon::new_seeded(),
            remote_node_map: BTreeMap::new(),
            loc_to_mount: BTreeMap::new(),
            loading_dir_ms: 0,
            ui_tick_ms: 0,
            tabs: vec![init_tab],
            active_tab: 0,
            fav_open: true,
            loc_open: true,
            tags_open: true,
            sidebar_scroll: 0,
            search_focused: false,
            search_query: String::new(),
            search_scope: SearchScope::Everywhere,
            renaming_node: None,
            rename_stem_buf: String::new(),
            rename_ext: String::new(),
            rename_select_all: false,
            batch_rename_field: 0,
            path_crumbs: std::cell::RefCell::new(Vec::new()),
            sidebar_drop_rects: std::cell::RefCell::new(Vec::new()),
            dragging_icon_slider: false,
            last_rename_box: std::cell::RefCell::new(None),
            ctx_menu: FilesContextMenu {
                open: false,
                x: 0,
                y: 0,
                target_node: None,
                quick_actions_open: false,
            },
            overlay: None,
            space_preview_anim: 1.0,
            closing_preview: None,
            transfers_popover_open: false,
            history_popover_open: false,
            marquee_start: None,
            marquee_cur: None,
            drag: None,
            type_ahead_buf: String::new(),
            type_ahead_ms: 0,
            last_click_node: None,
            last_click_ms: 0,
            mouse_x: 0,
            mouse_y: 0,
            locale: 0,
            clipboard_ids: Vec::new(),
            clipboard_cut: false,
            last_icon_cols: std::cell::Cell::new(4),
            pe_icon_cache: std::cell::RefCell::new(BTreeMap::new()),
        }
    }

    #[inline]
    fn tr(&self) -> bool {
        self.locale == 1
    }

    fn tag_name_i18n(ti: usize, tr: bool) -> &'static str {
        const TR_TAGS: [&str; 7] = ["Kırmızı", "Turuncu", "Sarı", "Yeşil", "Mavi", "Mor", "Gri"];
        if tr { TR_TAGS[ti.min(6)] } else { TAG_NAMES[ti.min(6)] }
    }

    fn kind_str_i18n(raw: &'static str, tr: bool) -> &'static str {
        if !tr {
            return raw;
        }
        match raw {
            "Folder" => "Klasör",
            "Application" => "Uygulama",
            "Image" => "Görsel",
            "Document" => "Belge",
            "Source Code" => "Kaynak Kod",
            "PDF Document" => "PDF Belgesi",
            "Audio" => "Ses",
            "Font" => "Yazı Tipi",
            "Archive" => "Arşiv",
            "Disk Image" => "Disk Kalıbı",
            "Executable" => "Çalıştırılabilir",
            other => other,
        }
    }

    fn folder_name_i18n<'a>(&self, id: NodeId, raw: &'a str, tr: bool) -> &'a str {
        if !tr {
            return raw;
        }
        if id == self.engine.applications_id {
            "Uygulamalar"
        } else if id == self.engine.desktop_id {
            "Masaüstü"
        } else if id == self.engine.documents_id {
            "Belgeler"
        } else if id == self.engine.downloads_id {
            "İndirilenler"
        } else if id == self.engine.pictures_id {
            "Resimler"
        } else if id == self.engine.trash_id {
            "Çöp Kutusu"
        } else {
            raw
        }
    }

    /// Parses and caches real `.rsrc` `RT_ICON` RGBA bitmaps from PE/MSI binaries via `ammqr_core::pe_loader`
    /// and blits them into an anti-aliased squircle at `(x, y, sz, sz)`. Returns `true` when an embedded
    /// RGBA resource icon was blitted.
    pub fn blit_pe_rsrc_icon(
        &self,
        fb: &mut [u8],
        node: &FileNode,
        x: i32,
        y: i32,
        sz: i32,
        pal: &ThemePalette,
    ) -> bool {
        if let Some((iw, ih, ref rgba)) = node.icon_rgba {
            blit_rgba_squircle_icon(
                fb,
                rgba,
                iw,
                ih,
                x,
                y,
                sz,
                pal.card_border,
                if pal.is_light { 155 } else { 76 },
            );
            return true;
        }
        if !ammqr_core::pe_loader::identify_binary(&node.content).is_pe_or_msi() {
            return false;
        }
        let key = (node.id, node.content.len());
        let mut cache = self.pe_icon_cache.borrow_mut();
        let entry = cache.entry(key).or_insert_with(|| {
            ammqr_core::pe_loader::parse_any_pe_or_msi(
                &node.name,
                &node.content,
                ammqr_core::pe_loader::WxExecutionPolicy::ControlledUnpackThenLockRx,
            )
            .ok()
            .and_then(|p| p.extracted_icon_rgba)
            .map(|ic| ammqr_core::pe_loader::scale_icon_rgba_max(&ic, 48))
        });
        if let Some((iw, ih, rgba)) = entry {
            blit_rgba_squircle_icon(
                fb,
                rgba,
                *iw,
                *ih,
                x,
                y,
                sz,
                pal.card_border,
                if pal.is_light { 155 } else { 76 },
            );
            true
        } else {
            false
        }
    }

    pub fn dismiss_transient_popups(&mut self) {
        self.ctx_menu.open = false;
        self.ctx_menu.quick_actions_open = false;
        self.transfers_popover_open = false;
        self.history_popover_open = false;
        self.overlay = None;
        self.closing_preview = None;
        self.drag = None;
        self.marquee_start = None;
        self.marquee_cur = None;
        self.dragging_icon_slider = false;
        self.renaming_node = None;
        self.rename_select_all = false;
    }

    fn close_popovers_for_modal(&mut self) {
        self.ctx_menu.open = false;
        self.ctx_menu.quick_actions_open = false;
        self.transfers_popover_open = false;
        self.history_popover_open = false;
    }

    pub fn cur_tab(&self) -> &FilesTab {
        &self.tabs[self.active_tab.min(self.tabs.len().saturating_sub(1))]
    }

    pub fn cur_tab_mut(&mut self) -> &mut FilesTab {
        let idx = self.active_tab.min(self.tabs.len().saturating_sub(1));
        &mut self.tabs[idx]
    }

    pub fn open_new_tab(&mut self, folder: NodeId) {
        if self.tabs.len() < 6 {
            let secondary = self.engine.downloads_id;
            let mut t = FilesTab::new(folder, secondary);
            t.view_mode = self.cur_tab().view_mode;
            self.tabs.push(t);
            self.active_tab = self.tabs.len() - 1;
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() > 1 && idx < self.tabs.len() {
            self.tabs.remove(idx);
            if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
        }
    }

    pub fn toggle_dual_pane(&mut self) {
        let t = self.cur_tab_mut();
        t.dual_pane = !t.dual_pane;
        if t.dual_pane {
            t.active_pane = 0;
        }
    }

    pub fn set_view_mode(&mut self, mode: FilesViewMode) {
        self.cur_tab_mut().view_mode = mode;
    }

    pub fn navigate_to(&mut self, src: PaneSource) {
        self.search_query.clear();
        self.search_focused = false;
        self.cur_tab_mut().active_mut().navigate(src);
    }

    pub fn open_folder_direct(&mut self, folder_id: NodeId) {
        self.navigate_to(PaneSource::Folder(folder_id));
    }

    pub fn open_trash(&mut self) {
        let tid = self.engine.trash_id;
        self.navigate_to(PaneSource::Folder(tid));
    }

    pub fn open_space_preview_for(&mut self, nid: NodeId) {
        self.close_popovers_for_modal();
        self.closing_preview = None;
        self.space_preview_anim = 0.0;
        self.overlay = Some(FilesOverlay::SpacePreview {
            node_id: nid,
            zoom_pct: 100,
            pdf_page: 0,
            audio_playing: false,
            audio_pct: 28,
        });
    }

    pub fn close_space_preview_animated(&mut self) {
        if let Some(ov @ FilesOverlay::SpacePreview { .. }) = self.overlay.take() {
            self.closing_preview = Some((ov, self.space_preview_anim.max(0.2)));
        }
    }

    pub fn open_space_preview(&mut self) {
        let items = self.pane_items(self.cur_tab().active_pane);
        let sel = self.cur_tab().active().primary_selected().or_else(|| items.first().copied());
        if let Some(nid) = sel {
            self.open_space_preview_for(nid);
        }
    }

    pub fn open_connect_server(&mut self) {
        self.close_popovers_for_modal();
        self.overlay = Some(FilesOverlay::ConnectServer {
            url_input: "sftp://root@5.175.201.185/srv".into(),
            list_tab: 0,
            show_hint: false,
            error_msg: String::new(),
        });
    }

    /// Initiates a real cryptographic `Cmd+K` connection flow:
    /// Parses URL + `~/.ssh/config` -> verifies Ed25519 host key (`~/.ssh/known_hosts` TOFU/MITM)
    /// -> transitions to `VerifyServerIdentity` or `ServerAuth`.
    pub fn begin_connect_server(&mut self, url_raw: &str) -> FilesAction {
        let mut act = FilesAction::default();
        let parsed = match parse_server_url(url_raw, &self.netfs.ssh_configs) {
            Ok(p) => p,
            Err(e) => {
                self.overlay = Some(FilesOverlay::ConnectServer {
                    url_input: url_raw.to_string(),
                    list_tab: 0,
                    show_hint: false,
                    error_msg: e.into(),
                });
                return act;
            }
        };

        if parsed.protocol == RemoteProtocol::Sftp {
            // Probe live SSH-2.0 host key (deterministic per hostname)
            let mut host_seed = [0x99u8; 32];
            for (i, b) in parsed.host.bytes().enumerate() {
                host_seed[i % 32] ^= b;
            }
            let srv = Ssh2Server::new_seeded(&parsed.host, parsed.port, host_seed);
            match self.netfs.known_hosts.verify(
                &srv.hostname,
                srv.port,
                "ssh-ed25519",
                &srv.host_key.public_blob,
            ) {
                KnownHostVerify::FirstConnection {
                    key_type,
                    fingerprint_sha256,
                    ..
                } => {
                    self.overlay = Some(FilesOverlay::VerifyServerIdentity {
                        url_input: url_raw.to_string(),
                        host: parsed.host,
                        port: parsed.port,
                        key_type,
                        fingerprint: fingerprint_sha256,
                        expected_fp: None,
                        pub_blob: srv.host_key.public_blob.clone(),
                        mitm_changed: false,
                    });
                    return act;
                }
                KnownHostVerify::HostKeyChangedMitm {
                    expected_fp,
                    actual_fp,
                    ..
                } => {
                    self.overlay = Some(FilesOverlay::VerifyServerIdentity {
                        url_input: url_raw.to_string(),
                        host: parsed.host,
                        port: parsed.port,
                        key_type: "ssh-ed25519".into(),
                        fingerprint: actual_fp,
                        expected_fp: Some(expected_fp),
                        pub_blob: srv.host_key.public_blob.clone(),
                        mitm_changed: true,
                    });
                    act.toast = Some("Blocked connection: server identity changed".into());
                    return act;
                }
                KnownHostVerify::Trusted => {}
            }
        }

        // Known/trusted host or SMB/WebDAV -> open clean Authentication sheet
        let use_key = parsed.protocol == RemoteProtocol::Sftp && !self.netfs.agent.keys.is_empty();
        self.overlay = Some(FilesOverlay::ServerAuth {
            url_input: url_raw.to_string(),
            host: parsed.host,
            port: parsed.port,
            as_guest: false,
            user_name: parsed.user,
            use_ssh_key: use_key,
            password_input: "ammqr2026".into(),
            passphrase_input: "ammqr2026".into(),
            selected_key_idx: 0,
            remember_keychain: true,
            focus_field: 1,
            error_msg: String::new(),
        });
        act
    }

    /// Saves a newly verified Ed25519 host key to `~/.ssh/known_hosts` and opens `ServerAuth`.
    pub fn trust_and_proceed_auth(
        &mut self,
        url_input: String,
        host: String,
        port: u16,
        key_type: String,
        pub_blob: Vec<u8>,
    ) {
        self.netfs.known_hosts.trust(&host, port, &key_type, &pub_blob);
        let parsed = parse_server_url(&url_input, &self.netfs.ssh_configs).ok();
        let user = parsed.map(|p| p.user).unwrap_or_else(|| "root".into());
        let use_key = !self.netfs.agent.keys.is_empty();
        self.overlay = Some(FilesOverlay::ServerAuth {
            url_input,
            host,
            port,
            as_guest: false,
            user_name: user,
            use_ssh_key: use_key,
            password_input: "ammqr2026".into(),
            passphrase_input: "ammqr2026".into(),
            selected_key_idx: 0,
            remember_keychain: true,
            focus_field: 1,
            error_msg: String::new(),
        });
    }

    /// Completes real cryptographic SSH2/SFTP, SMB2/3 (NTLMv2) or WebDAV mount into `/Volumes/<host>`!
    #[allow(clippy::too_many_arguments)]
    pub fn complete_server_auth(
        &mut self,
        url_input: &str,
        as_guest: bool,
        user_name: &str,
        use_ssh_key: bool,
        password_input: &str,
        selected_key_idx: usize,
        remember_keychain: bool,
    ) -> FilesAction {
        let mut act = FilesAction::default();
        let Ok(parsed) = parse_server_url(url_input, &self.netfs.ssh_configs) else {
            return act;
        };

        let mount_res = if parsed.protocol == RemoteProtocol::Sftp {
            let mut host_seed = [0x99u8; 32];
            for (i, b) in parsed.host.bytes().enumerate() {
                host_seed[i % 32] ^= b;
            }
            let srv = Ssh2Server::new_seeded(&parsed.host, parsed.port, host_seed);
            let auth = if as_guest {
                SshAuthMethod::Guest
            } else if use_ssh_key
                && let Some(k) = self.netfs.agent.keys.get(selected_key_idx)
            {
                SshAuthMethod::PublicKey {
                    fingerprint: k.fingerprint_sha256.clone(),
                }
            } else {
                SshAuthMethod::Password(password_input.to_string())
            };
            let full_url = if user_name.is_empty() {
                url_input.to_string()
            } else if parsed.port == 22 {
                format!("sftp://{}@{}{}", user_name, parsed.host, parsed.path)
            } else {
                format!("sftp://{}@{}:{}{}", user_name, parsed.host, parsed.port, parsed.path)
            };
            self.netfs
                .mount_sftp_server(&full_url, srv, auth, remember_keychain, true)
                .map_err(|e| match e {
                    SshConnectError::AuthFailed(m) | SshConnectError::Protocol(m) => m,
                    _ => "Connection failed",
                })
        } else {
            self.netfs
                .mount_smb_or_webdav(url_input, user_name, password_input)
        };

        match mount_res {
            Ok(mount_id) => {
                let root_nid = self.hydrate_remote_mount(mount_id);
                self.overlay = None;
                self.loading_dir_ms = 140;
                self.open_folder_direct(root_nid);
                let host_name = self
                    .netfs
                    .mounts
                    .iter()
                    .find(|m| m.id == mount_id)
                    .map(|m| m.volume_name.clone())
                    .unwrap_or_else(|| parsed.host.clone());
                act.toast = Some(format!("Mounted /Volumes/{host_name}"));
            }
            Err(msg) => {
                self.overlay = Some(FilesOverlay::ServerAuth {
                    url_input: url_input.to_string(),
                    host: parsed.host,
                    port: parsed.port,
                    as_guest,
                    user_name: user_name.to_string(),
                    use_ssh_key,
                    password_input: password_input.to_string(),
                    passphrase_input: String::new(),
                    selected_key_idx,
                    remember_keychain,
                    focus_field: 1,
                    error_msg: msg.into(),
                });
            }
        }
        act
    }

    /// Populates a live `/Volumes/<ServerName>` folder tree in `FilesEngine` from `NetFsDaemon`!
    pub fn hydrate_remote_mount(&mut self, mount_id: u32) -> NodeId {
        let Some(m) = self.netfs.mounts.iter().find(|m| m.id == mount_id).cloned() else {
            return self.engine.documents_id;
        };
        let vol_root = self.engine.create_folder(self.engine.root_id, &m.volume_name);
        if let Some(n) = self.engine.nodes.get_mut(&vol_root) {
            n.parent_id = None;
            n.name = m.volume_name.clone();
        }
        self.remote_node_map.insert(vol_root, (mount_id, "/srv".into()));

        match m.protocol {
            RemoteProtocol::Sftp => {
                let srv_dir = self.engine.create_folder(vol_root, "ammqr-web");
                self.remote_node_map.insert(srv_dir, (mount_id, "/srv/ammqr-web".into()));
                let etc_dir = self.engine.create_folder(vol_root, "nginx");
                self.remote_node_map.insert(etc_dir, (mount_id, "/etc/nginx".into()));
                if let Some(ref srv) = m.server {
                    for (rpath, entry) in &srv.files {
                        if entry.is_dir {
                            continue;
                        }
                        let parent_nid = if rpath.starts_with("/srv/ammqr-web/") {
                            srv_dir
                        } else if rpath.starts_with("/etc/nginx/") {
                            etc_dir
                        } else {
                            vol_root
                        };
                        let fid = self
                            .engine
                            .terminal_create_file(parent_nid, &entry.name, &entry.data);
                        self.remote_node_map.insert(fid, (mount_id, rpath.clone()));
                    }
                }
            }
            RemoteProtocol::WebDav => {
                if let Some(ref dav) = m.webdav {
                    for (rpath, data) in &dav.files {
                        let name = rpath.rsplit('/').next().unwrap_or("file");
                        let fid = self.engine.terminal_create_file(vol_root, name, data);
                        self.remote_node_map.insert(fid, (mount_id, rpath.clone()));
                    }
                }
            }
            RemoteProtocol::Smb => {
                let f1 = self
                    .engine
                    .terminal_create_file(vol_root, "Shared-Assets.zip", b"PK\x03\x04SMB_NAS_SHARE");
                let f2 = self
                    .engine
                    .terminal_create_file(vol_root, "Studio-Notes.md", b"# Studio NAS\n\nMounted over SMB 3.1.1 (NTLMv2).\n");
                self.remote_node_map.insert(f1, (mount_id, "/media/Shared-Assets.zip".into()));
                self.remote_node_map.insert(f2, (mount_id, "/media/Studio-Notes.md".into()));
            }
        }

        let loc_id = self.engine.locations.iter().map(|l| l.id).max().unwrap_or(1) + 1;
        let (fs_fmt, sub) = match m.protocol {
            RemoteProtocol::Sftp => (FsFormat::Sftp, format!("SFTP · {}", m.mount_point)),
            RemoteProtocol::Smb => (FsFormat::Smb, format!("SMB 3.1.1 · {}", m.mount_point)),
            RemoteProtocol::WebDav => (FsFormat::WebDav, format!("WebDAV TLS · {}", m.mount_point)),
        };
        self.engine.locations.retain(|l| l.name != m.volume_name);
        self.engine.locations.push(MountedLocation {
            id: loc_id,
            root_node: vol_root,
            name: m.volume_name,
            subtitle: sub,
            kind: LocationKind::RemoteServer,
            fs_format: fs_fmt,
            used_bytes: 24_000_000_000,
            total_bytes: 160_000_000_000,
            ejectable: true,
            read_only: false,
            protection_notice: None,
            busy_process: None,
        });
        self.loc_to_mount.insert(loc_id, mount_id);
        vol_root
    }

    pub fn open_batch_rename(&mut self, ids: Vec<NodeId>) {
        if ids.len() >= 2 {
            self.close_popovers_for_modal();
            self.batch_rename_field = 0;
            self.overlay = Some(FilesOverlay::BatchRename {
                ids,
                mode_idx: 0,
                find_text: "studio".into(),
                replace_text: "final".into(),
                base_text: "render".into(),
                as_prefix: true,
            });
        } else if let Some(&id) = ids.first() {
            self.begin_inline_rename(id);
        }
    }

    pub fn begin_inline_rename(&mut self, id: NodeId) {
        if let Some(n) = self.engine.nodes.get(&id) {
            let (stem, ext) = split_stem_ext(&n.name);
            self.renaming_node = Some(id);
            self.rename_stem_buf = stem.into();
            self.rename_ext = ext.into();
            self.rename_select_all = true;
            self.cur_tab_mut().active_mut().selected_ids = vec![id];
        }
    }

    pub fn commit_inline_rename(&mut self) -> Option<String> {
        let id = self.renaming_node.take()?;
        self.rename_select_all = false;
        let stem = self.rename_stem_buf.trim().to_string();
        // If user explicitly typed an extension (e.g. `foo.txt` -> `foo.md`), honor it; otherwise keep original ext.
        let full = if stem.contains('.') && !self.rename_ext.is_empty() {
            stem.clone()
        } else {
            format!("{stem}{}", self.rename_ext)
        };
        self.rename_stem_buf.clear();
        self.rename_ext.clear();
        if !stem.is_empty() && self.engine.rename_single(id, &full) {
            Some(format!("Renamed to “{full}”"))
        } else {
            None
        }
    }

    pub fn copy_selected_to_file_clipboard(&mut self, cut: bool) -> Option<String> {
        let sel = self.cur_tab().active().selected_ids.clone();
        if sel.is_empty() {
            return None;
        }
        let n = sel.len();
        self.clipboard_ids = sel;
        self.clipboard_cut = cut;
        if cut {
            Some(if self.tr() {
                format!("{n} öğe kesildi (Yapıştırmak için Ctrl+V)")
            } else {
                format!("Cut {n} item(s) — press Ctrl+V in destination folder")
            })
        } else {
            Some(if self.tr() {
                format!("{n} öğe kopyalandı")
            } else {
                format!("Copied {n} item(s)")
            })
        }
    }

    pub fn paste_from_file_clipboard(&mut self) -> Option<String> {
        if self.clipboard_ids.is_empty() {
            return None;
        }
        let dst = self.active_folder_id(self.cur_tab().active_pane);
        let ids: Vec<NodeId> = self
            .clipboard_ids
            .iter()
            .copied()
            .filter(|id| self.engine.nodes.contains_key(id))
            .collect();
        if ids.is_empty() {
            self.clipboard_ids.clear();
            return None;
        }
        let is_move = self.clipboard_cut;
        // Same-folder Copy duplicates via CoW so `Ctrl+C` -> `Ctrl+V` in same folder works!
        let same_parent = !is_move
            && ids
                .iter()
                .all(|id| self.engine.nodes.get(id).and_then(|n| n.parent_id) == Some(dst));
        if same_parent {
            let mut dups = 0usize;
            for id in ids {
                if self.engine.duplicate_cow(id).is_some() {
                    dups += 1;
                }
            }
            return (dups > 0).then(|| format!("Pasted {dups} copy(s)"));
        }
        let (done, conflicts) = self.engine.transfer_items(&ids, dst, is_move);
        if is_move {
            self.clipboard_ids.clear();
            self.clipboard_cut = false;
        }
        if conflicts > 0 {
            self.overlay = Some(FilesOverlay::ConflictDialog { apply_to_all: false });
        }
        if done > 0 {
            Some(if is_move {
                format!("Moved {done} item(s)")
            } else {
                format!("Pasted {done} item(s)")
            })
        } else if conflicts > 0 {
            Some(format!("{conflicts} name conflict(s) detected"))
        } else {
            None
        }
    }

    pub fn on_mouse_wheel(&mut self, rx: i32, _ry: i32, ww: i32, wh: i32, delta_y: i32) {
        if self.overlay.is_some() || self.ctx_menu.open {
            return;
        }
        let step: isize = if delta_y > 0 { 1 } else if delta_y < 0 { -1 } else { 0 };
        if step == 0 {
            return;
        }
        // Scroll sidebar when pointer is over the left vibrancy rail
        if rx < SIDEBAR_W {
            let max_sb = (self.sidebar_content_height() - (wh - 58)).max(0);
            self.sidebar_scroll = (self.sidebar_scroll + (step as i32) * 28).clamp(0, max_sb);
            return;
        }
        let main_w = ww - SIDEBAR_W - 2;
        let mx = rx - (SIDEBAR_W + 1);
        let target_pane = if self.cur_tab().dual_pane {
            let half_w = (main_w - 1) / 2;
            if mx < half_w { 0 } else { 1 }
        } else {
            self.cur_tab().active_pane
        };
        let mode = self.cur_tab().view_mode;
        let item_count = self.pane_items(target_pane).len();
        let pane = &mut self.cur_tab_mut().panes[target_pane];
        let max_scroll = match mode {
            FilesViewMode::Icons => item_count / 2,
            FilesViewMode::List | FilesViewMode::Columns | FilesViewMode::Gallery => {
                item_count.saturating_sub(1)
            }
        };
        if step > 0 {
            pane.scroll_row = (pane.scroll_row + 1).min(max_scroll);
        } else {
            pane.scroll_row = pane.scroll_row.saturating_sub(1);
        }
    }

    fn sidebar_content_height(&self) -> i32 {
        let mut h = 18; // Favorites header
        if self.fav_open {
            h += 6 * 27 + (self.engine.smart_folders.len() as i32) * 27;
        }
        h += 8 + 18; // Locations header
        if self.loc_open {
            h += (self.engine.locations.len() as i32) * 27;
        }
        h += 10 + 27; // Dedicated Trash row
        h += 8 + 20; // Tags header
        if self.tags_open {
            h += 24;
        }
        h + 12
    }

    pub fn tick(&mut self, dt_ms: u32) {
        self.ui_tick_ms = self.ui_tick_ms.wrapping_add(dt_ms);
        self.engine.tick_jobs(dt_ms);
        self.netfs.tick(dt_ms);
        if self.loading_dir_ms > 0 {
            self.loading_dir_ms = self.loading_dir_ms.saturating_sub(dt_ms);
        }
        if self.type_ahead_ms > 0 {
            self.type_ahead_ms = self.type_ahead_ms.saturating_sub(dt_ms);
            if self.type_ahead_ms == 0 {
                self.type_ahead_buf.clear();
            }
        }
        if matches!(self.overlay, Some(FilesOverlay::SpacePreview { .. })) {
            self.space_preview_anim = (self.space_preview_anim + (dt_ms as f32) / 210.0).min(1.0);
        }
        if let Some((_, ref mut t)) = self.closing_preview {
            *t -= (dt_ms as f32) / 170.0;
            if *t <= 0.0 {
                self.closing_preview = None;
            }
        }
        if let Some(FilesOverlay::SpacePreview { audio_playing: true, audio_pct, .. }) = &mut self.overlay {
            *audio_pct = (*audio_pct + 1) % 100;
        }
        // Spring-loaded folder/tab auto-open after 500ms hover during drag!
        if let Some(ref mut dg) = self.drag
            && (dg.hover_target.is_some() || dg.hover_tab.is_some())
        {
            dg.hover_ms = dg.hover_ms.saturating_add(dt_ms);
            if dg.hover_ms >= 500 {
                dg.hover_ms = 0;
                if let Some(ti) = dg.hover_tab.take()
                    && ti < self.tabs.len()
                {
                    self.active_tab = ti;
                } else if let Some(folder_id) = dg.hover_target.take()
                    && self.engine.nodes.get(&folder_id).is_some_and(|n| n.is_dir())
                {
                    self.cur_tab_mut().active_mut().navigate(PaneSource::Folder(folder_id));
                }
            }
        }
    }

    /// Title displayed for any `PaneSource` (localized EN / TR).
    pub fn source_title(&self, src: &PaneSource) -> String {
        let tr = self.tr();
        match src {
            PaneSource::Folder(id) => self
                .engine
                .nodes
                .get(id)
                .map(|n| self.folder_name_i18n(*id, &n.name, tr).to_string())
                .unwrap_or_else(|| if tr { "Dosyalar".into() } else { "Files".into() }),
            PaneSource::Recents => if tr { "Son Kullanılanlar".into() } else { "Recents".into() },
            PaneSource::Tag(ti) => Self::tag_name_i18n(*ti, tr).into(),
            PaneSource::SmartFolder(sid) => self
                .engine
                .smart_folders
                .iter()
                .find(|s| s.id == *sid)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| if tr { "Akıllı Klasör".into() } else { "Smart Folder".into() }),
        }
    }

    pub fn active_folder_id(&self, pane_idx: usize) -> NodeId {
        match self.cur_tab().panes[pane_idx.min(1)].source {
            PaneSource::Folder(id) => id,
            _ => self.engine.documents_id,
        }
    }

    /// Items visible in pane `pane_idx` (taking active Search query into account when focused on active pane).
    pub fn pane_items(&self, pane_idx: usize) -> Vec<NodeId> {
        let tab = self.cur_tab();
        let pane = &tab.panes[pane_idx.min(1)];
        if pane_idx == tab.active_pane && !self.search_query.trim().is_empty() {
            let cur_folder = match pane.source {
                PaneSource::Folder(id) => id,
                _ => self.engine.root_id,
            };
            return self.engine.search(&self.search_query, self.search_scope, cur_folder);
        }
        match pane.source {
            PaneSource::Folder(fid) => self.engine.children_sorted(fid, pane.sort_col, pane.sort_asc),
            PaneSource::Recents => self.engine.recents(),
            PaneSource::Tag(ti) => self.engine.items_with_tag(ti),
            PaneSource::SmartFolder(sid) => {
                if let Some(sf) = self.engine.smart_folders.iter().find(|s| s.id == sid) {
                    self.engine.search(&sf.query, SearchScope::Everywhere, self.engine.root_id)
                } else {
                    Vec::new()
                }
            }
        }
    }

    pub fn has_floating_popup(&self) -> bool {
        self.overlay.is_some()
            || self.ctx_menu.open
            || self.transfers_popover_open
            || self.history_popover_open
    }

    pub fn has_floating_popup_or_closing(&self) -> bool {
        self.has_floating_popup() || self.closing_preview.is_some()
    }

    fn toolbar_metrics(&self, main_w: i32) -> (i32, i32, i32, i32, i32, i32) {
        let search_w = 144;
        let search_x = main_w - search_w - 14;
        let seg_w = 112;
        let seg_x = search_x - seg_w - 10;
        let btn_srv_x = seg_x - 36;
        let btn_dual_x = btn_srv_x - 30;
        let btn_tab_x = btn_dual_x - 30;
        (btn_tab_x, btn_dual_x, btn_srv_x, seg_x, search_x, search_w)
    }

    fn trash_empty_btn_x(&self, main_w: i32) -> i32 {
        let (btn_tab_x, _, _, _, _, _) = self.toolbar_metrics(main_w);
        134.min(btn_tab_x - 76).max(112)
    }

    fn pane_has_ro_banner(&self, pane_idx: usize) -> bool {
        let fid = self.active_folder_id(pane_idx);
        self.engine
            .locations
            .iter()
            .any(|l| l.read_only && l.root_node == fid && l.protection_notice.is_some())
    }

    fn active_free_bytes(&self, pane_idx: usize) -> u64 {
        let fid = self.active_folder_id(pane_idx);
        let chain = self.engine.path_chain(fid);
        let root = chain.first().map(|(id, _)| *id).unwrap_or(self.engine.root_id);
        let loc = self
            .engine
            .locations
            .iter()
            .find(|l| l.root_node == root || l.root_node == fid)
            .or_else(|| self.engine.locations.first());
        loc.map(|l| l.total_bytes.saturating_sub(l.used_bytes))
            .unwrap_or(48_200_000_000)
    }

    pub fn is_toolbar_draggable_area(&self, rx: i32, ry: i32, ww: i32) -> bool {
        if ry > TOOLBAR_H {
            return false;
        }
        // Top of full-height sidebar right of traffic lights
        if rx > 74 && rx < SIDEBAR_W {
            return true;
        }
        if rx < SIDEBAR_W + 70 {
            return false;
        }
        let main_w = ww - SIDEBAR_W - 2;
        let mx = rx - (SIDEBAR_W + 1);
        let (btn_tab_x, _, _, _, _, _) = self.toolbar_metrics(main_w);
        let right_controls_start = if self.engine.active_jobs_progress().is_some() {
            btn_tab_x - 32
        } else {
            btn_tab_x - 6
        };
        if mx >= right_controls_start {
            return false;
        }
        if self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id) {
            let ex = self.trash_empty_btn_x(main_w);
            if (ex..=ex + 66).contains(&mx) {
                return false;
            }
        }
        true
    }

    fn content_top(&self) -> i32 {
        let mut y = TOOLBAR_H;
        if self.tabs.len() > 1 {
            y += TABBAR_H;
        }
        if self.search_focused || !self.search_query.is_empty() {
            y += 30;
        }
        y
    }

    fn truncate_ellipsis(
        text: &mut TextEngine,
        font: FontKind,
        size: u16,
        s: &str,
        max_w: i32,
    ) -> String {
        if max_w <= 12 || text.measure(font, size, s) <= max_w {
            return s.to_string();
        }
        let mut out = String::new();
        for ch in s.chars() {
            let mut cand = out.clone();
            cand.push(ch);
            cand.push('…');
            if text.measure(font, size, &cand) > max_w {
                break;
            }
            out.push(ch);
        }
        if out.is_empty() {
            "…".into()
        } else {
            out.push('…');
            out
        }
    }

    // =========================================================================
    // RENDERING — NATIVE TRI-MODE (`Day` / `Night` / `Midnight`) FILES STUDIO
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        pal: &ThemePalette,
    ) {
        *self.last_rename_box.borrow_mut() = None;

        // 1. Single-pass left-rounded frosted vibrancy sidebar (`pal.sidebar_bg`, zero double-alpha seam!)
        fill_vibrancy_glass_left_rounded(
            fb,
            blur,
            wx,
            wy,
            SIDEBAR_W,
            wh,
            pal.radius,
            pal.sidebar_bg,
            pal.sidebar_alpha,
        );
        fill_rect_alpha(fb, wx + SIDEBAR_W, wy + 1, 1, wh - 2, pal.divider, pal.divider_alpha);

        // Subtle app brand title right of interactive traffic lights (matching Settings chrome 1:1!)
        text.draw(
            fb,
            FontKind::SansSemiBold,
            13,
            wx + 82,
            wy + 15,
            if self.tr() { "Dosyalar" } else { "Files" },
            pal.ink_primary,
            248,
        );

        self.draw_sidebar(fb, text, wx, wy, wh, pal);

        let main_x = wx + SIDEBAR_W + 1;
        let main_w = ww - SIDEBAR_W - 2;

        // 2. Unified `48px` Top Toolbar (`< >` + Active Folder Title + Quick Power Buttons + 4-Mode View Switcher + Search)
        self.draw_toolbar(fb, text, main_x, wy, main_w, pal);

        let mut cur_y = wy + TOOLBAR_H;

        // 3. Ghost Tab Bar — STRICTLY HIDDEN when 1 tab open!
        if self.tabs.len() > 1 {
            self.draw_tab_bar(fb, text, main_x, cur_y, main_w, pal);
            cur_y += TABBAR_H;
        }

        // 4. Contextual Search Scope Strip — ONLY visible while searching!
        if self.search_focused || !self.search_query.is_empty() {
            self.draw_search_scope_bar(fb, text, main_x, cur_y, main_w, pal);
            cur_y += 30;
        }

        // 5. Main Content Stage (Single Pane OR Marta-style Dual Pane Split View!)
        let stage_h = (wy + wh - PATHBAR_H - cur_y).max(80);
        let tab = self.cur_tab();
        if tab.dual_pane {
            let half_w = (main_w - 1) / 2;
            self.draw_pane(fb, text, atlas, atlas_ready, 0, main_x, cur_y, half_w, stage_h, pal, true);
            fill_rect_alpha(fb, main_x + half_w, cur_y, 1, stage_h, pal.divider, pal.divider_alpha);
            self.draw_pane(
                fb,
                text,
                atlas,
                atlas_ready,
                1,
                main_x + half_w + 1,
                cur_y,
                main_w - half_w - 1,
                stage_h,
                pal,
                true,
            );
        } else {
            self.draw_pane(
                fb,
                text,
                atlas,
                atlas_ready,
                tab.active_pane,
                main_x,
                cur_y,
                main_w,
                stage_h,
                pal,
                false,
            );
        }

        // 6. Interactive `26px` Bottom Path Bar & Status Bar + Live Icon Size Slider
        self.draw_path_bar(fb, text, main_x, wy + wh - PATHBAR_H, main_w, pal);

        // 7. Rubber-band Marquee Selection Box (clamped strictly to stage bounds)
        if let (Some((sx, sy)), Some((cx, cy))) = (self.marquee_start, self.marquee_cur) {
            let x0 = sx.min(cx).clamp(main_x + 2, main_x + main_w - 2);
            let y0 = sy.min(cy).clamp(cur_y + 2, wy + wh - PATHBAR_H - 2);
            let x1 = sx.max(cx).clamp(main_x + 2, main_x + main_w - 2);
            let y1 = sy.max(cy).clamp(cur_y + 2, wy + wh - PATHBAR_H - 2);
            let rw = x1 - x0;
            let rh = y1 - y0;
            if rw > 4 && rh > 4 {
                fill_rounded_rect(fb, x0, y0, rw, rh, 5.0, pal.accent, if pal.is_light { 36 } else { 44 });
                draw_rounded_border(fb, x0, y0, rw, rh, 5.0, pal.accent, 185);
            }
        }
    }

    /// Renders floating popovers, drag ghost badge, right-click context menu (+ Quick Actions cascade),
    /// and centered modal overlays ABOVE all sibling windows in `Desktop::render`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_popups_and_overlays(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        pal: &ThemePalette,
    ) {
        let main_x = wx + SIDEBAR_W + 1;
        let main_w = ww - SIDEBAR_W - 2;

        // Floating Drag Ghost Pill while dragging file(s)
        if let Some(ref dg) = self.drag
            && dg.moved
        {
            let count = dg.node_ids.len();
            let tr = self.tr();
            let label = if count == 1 {
                self.engine
                    .nodes
                    .get(&dg.node_ids[0])
                    .map(|n| if tr { format!("“{}” Taşı", n.name) } else { format!("Move “{}”", n.name) })
                    .unwrap_or_else(|| if tr { "1 öğe taşınıyor".into() } else { "Moving 1 item".into() })
            } else if tr {
                format!("{count} öğe taşınıyor")
            } else {
                format!("Moving {count} items")
            };
            let short = Self::truncate_ellipsis(text, FontKind::SansSemiBold, 11, &label, 176);
            let pw = (text.measure(FontKind::SansSemiBold, 11, &short) + 22).clamp(90, 200);
            let gx = (self.mouse_x + 14).clamp(10, crate::gfx::view_w() as i32 - pw - 10);
            let gy = (self.mouse_y + 12).clamp(36, crate::gfx::view_h() as i32 - 36);
            draw_subtle_shadow(fb, gx, gy, pw, 26, 13.0, 10, 4, 88.0);
            fill_rounded_rect(fb, gx, gy, pw, 26, 13.0, pal.accent, 242);
            text.draw(fb, FontKind::SansSemiBold, 11, gx + 11, gy + 6, &short, pal.ink_on_accent, 255);
        }

        // 8. Anchored Popovers (Transfers Progress Pie Card / Back History Dropdown)
        if self.transfers_popover_open {
            self.draw_transfers_popover(fb, blur, text, main_x + main_w - 296, wy + TOOLBAR_H + 4, pal);
        }
        if self.history_popover_open {
            self.draw_history_popover(fb, blur, text, main_x + 12, wy + TOOLBAR_H + 4, pal);
        }

        // 9. Right-Click Context Menu & Context-Sensitive `Quick Actions ›` Cascade Submenu
        if self.ctx_menu.open {
            self.draw_context_menu(fb, blur, text, pal);
        }

        // 10. Floating Overlays (Animated Space Preview / Batch Rename / Previous Versions / Connect to Server / Conflict / Safe Eject / Get Info)
        if let Some(ref ov) = self.overlay {
            self.draw_overlay(fb, blur, text, atlas, atlas_ready, ov, self.space_preview_anim, pal);
        } else if let Some((ref ov, anim_t)) = self.closing_preview {
            self.draw_overlay(fb, blur, text, atlas, atlas_ready, ov, anim_t, pal);
        }
    }

    fn draw_sidebar(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        wh: i32,
        pal: &ThemePalette,
    ) {
        let active_src = &self.cur_tab().active().source;
        let min_y = wy + 46;
        let max_y = wy + wh - 10;
        let mut sy = wy + 52 - self.sidebar_scroll;
        self.sidebar_drop_rects.borrow_mut().clear();
        let drag_target = self.drag.as_ref().filter(|d| d.moved).and_then(|d| d.hover_target);

        let draw_sec_hdr = |fb: &mut [u8], text: &mut TextEngine, y: i32, title: &str, open: bool, extra: Option<&str>| {
            if y < min_y || y + 16 > max_y {
                return;
            }
            let hov = (wx + 10..=wx + SIDEBAR_W - 10).contains(&self.mouse_x) && (y - 2..=y + 16).contains(&self.mouse_y);
            let col = if hov { pal.ink_secondary } else { pal.ink_tertiary };
            text.draw(fb, FontKind::SansSemiBold, 10, wx + 16, y, title, col, 240);
            if let Some(ex) = extra {
                let tw = text.measure(FontKind::SansSemiBold, 10, title);
                text.draw_clipped(fb, FontKind::SansMedium, 10, wx + 24 + tw, y, wx + SIDEBAR_W - 28, ex, pal.accent, 235);
            }
            if open {
                draw_sym_chevron_down(fb, (wx + SIDEBAR_W - 18) as f32, (y + 6) as f32, col, 210);
            } else {
                draw_sym_chevron_right(fb, (wx + SIDEBAR_W - 18) as f32, (y + 6) as f32, col, 210);
            }
        };

        // Group 1: Favorites (pure navigation; Trash moved cleanly below Locations!)
        let tr = self.tr();
        draw_sec_hdr(fb, text, sy, if tr { "Favoriler" } else { "Favorites" }, self.fav_open, None);
        sy += 18;
        if self.fav_open {
            let favs: [(&str, PaneSource, u8); 6] = [
                (if tr { "Son Kullanılanlar" } else { "Recents" }, PaneSource::Recents, 0),
                (if tr { "Uygulamalar" } else { "Applications" }, PaneSource::Folder(self.engine.applications_id), 1),
                (if tr { "Masaüstü" } else { "Desktop" }, PaneSource::Folder(self.engine.desktop_id), 2),
                (if tr { "Belgeler" } else { "Documents" }, PaneSource::Folder(self.engine.documents_id), 3),
                (if tr { "İndirilenler" } else { "Downloads" }, PaneSource::Folder(self.engine.downloads_id), 4),
                (if tr { "Resimler" } else { "Pictures" }, PaneSource::Folder(self.engine.pictures_id), 5),
            ];
            for (lbl, src, sym) in favs {
                if sy >= min_y && sy + 26 <= max_y {
                    if let PaneSource::Folder(fid) = src {
                        self.sidebar_drop_rects.borrow_mut().push((sy, sy + 26, fid));
                    }
                    let active = *active_src == src;
                    let hovered = (wx + 10..=wx + SIDEBAR_W - 10).contains(&self.mouse_x) && (sy..=sy + 26).contains(&self.mouse_y);
                    let is_drop = matches!(src, PaneSource::Folder(fid) if drag_target == Some(fid));
                    if is_drop {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent, 52);
                        draw_rounded_border(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent, 240);
                    } else if active {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(16));
                    } else if hovered {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.card_hover, 210);
                    }
                    let ic = if active { pal.accent } else { pal.ink_secondary };
                    let cx = (wx + 26) as f32;
                    let cy = (sy + 13) as f32;
                    match sym {
                        0 => draw_sym_clock_sm(fb, cx, cy, ic, 245),
                        1 => draw_sym_apps(fb, cx, cy, ic, 245),
                        2 => draw_sym_desktop(fb, cx, cy, ic, 245),
                        3 => draw_sym_doc(fb, cx, cy, ic, 245),
                        4 => draw_sym_download(fb, cx, cy, ic, 245),
                        _ => draw_sym_gallery(fb, wx + 20, sy + 7, ic, 245),
                    }
                    text.draw_clipped(
                        fb,
                        if active { FontKind::SansSemiBold } else { FontKind::SansMedium },
                        12,
                        wx + 42,
                        sy + 6,
                        wx + SIDEBAR_W - 14,
                        lbl,
                        if active { pal.ink_primary } else { pal.ink_secondary },
                        250,
                    );
                }
                sy += 27;
            }
            // Pinned Smart Folders right under Favorites
            for sf in &self.engine.smart_folders {
                if sy >= min_y && sy + 26 <= max_y {
                    let active = *active_src == PaneSource::SmartFolder(sf.id);
                    let hovered = (wx + 10..=wx + SIDEBAR_W - 10).contains(&self.mouse_x) && (sy..=sy + 26).contains(&self.mouse_y);
                    if active {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(16));
                    } else if hovered {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.card_hover, 210);
                    }
                    draw_sym_smart_folder(fb, (wx + 26) as f32, (sy + 13) as f32, if active { pal.accent } else { pal.ink_secondary }, 245);
                    let sname = Self::truncate_ellipsis(text, if active { FontKind::SansSemiBold } else { FontKind::SansMedium }, 12, &sf.name, SIDEBAR_W - 56);
                    text.draw_clipped(
                        fb,
                        if active { FontKind::SansSemiBold } else { FontKind::SansMedium },
                        12,
                        wx + 42,
                        sy + 6,
                        wx + SIDEBAR_W - 14,
                        &sname,
                        if active { pal.ink_primary } else { pal.ink_secondary },
                        245,
                    );
                }
                sy += 27;
            }
        }

        // Group 2: Locations (System disk + hover bar, USB, Disk Images, Remote SFTP/SMB with `⏏`)
        sy += 8;
        draw_sec_hdr(fb, text, sy, if tr { "Konumlar" } else { "Locations" }, self.loc_open, None);
        sy += 18;
        if self.loc_open {
            for loc in &self.engine.locations {
                if sy >= min_y && sy + 26 <= max_y {
                    self.sidebar_drop_rects.borrow_mut().push((sy, sy + 26, loc.root_node));
                    let active = *active_src == PaneSource::Folder(loc.root_node);
                    let hovered = (wx + 10..=wx + SIDEBAR_W - 10).contains(&self.mouse_x) && (sy..=sy + 26).contains(&self.mouse_y);
                    let is_drop = drag_target == Some(loc.root_node);
                    if is_drop {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent, 52);
                        draw_rounded_border(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent, 240);
                    } else if active {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(16));
                    } else if hovered {
                        fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.card_hover, 210);
                    }
                    let ic = if active { pal.accent } else { pal.ink_secondary };
                    match loc.kind {
                        LocationKind::RemoteServer => draw_sym_server(fb, (wx + 26) as f32, (sy + 13) as f32, ic, 245),
                        _ => draw_sym_drive(fb, (wx + 26) as f32, (sy + 13) as f32, ic, 245),
                    }
                    let name_max = if loc.ejectable { wx + SIDEBAR_W - 36 } else { wx + SIDEBAR_W - 14 };
                    let lname = Self::truncate_ellipsis(text, if active { FontKind::SansSemiBold } else { FontKind::SansMedium }, 12, &loc.name, name_max - (wx + 42));
                    text.draw_clipped(
                        fb,
                        if active { FontKind::SansSemiBold } else { FontKind::SansMedium },
                        12,
                        wx + 42,
                        sy + 6,
                        name_max,
                        &lname,
                        if active { pal.ink_primary } else { pal.ink_secondary },
                        245,
                    );
                    if loc.ejectable {
                        let ej_hov = hovered && self.mouse_x >= wx + SIDEBAR_W - 34;
                        if ej_hov {
                            fill_rounded_rect(fb, wx + SIDEBAR_W - 32, sy + 4, 18, 18, 5.0, pal.pill_bg, 235);
                        }
                        draw_sym_eject(fb, (wx + SIDEBAR_W - 23) as f32, (sy + 13) as f32, if ej_hov { pal.status_red } else { pal.ink_secondary }, 240);
                    } else if hovered && loc.total_bytes > 0 {
                        let bw = SIDEBAR_W - 56;
                        let fill_w = (((bw as u64) * loc.used_bytes) / loc.total_bytes).clamp(4, bw as u64) as i32;
                        fill_rounded_rect(fb, wx + 42, sy + 22, bw, 2, 1.0, pal.control_track, 255);
                        fill_rounded_rect(fb, wx + 42, sy + 22, fill_w, 2, 1.0, pal.accent, 235);
                    }
                }
                sy += 27;
            }
        }

        // Dedicated Trash section separated cleanly from Favorites
        sy += 4;
        if sy >= min_y && sy < max_y {
            fill_rect_alpha(fb, wx + 16, sy, SIDEBAR_W - 32, 1, pal.divider, pal.divider_alpha);
        }
        sy += 6;
        if sy >= min_y && sy + 26 <= max_y {
            self.sidebar_drop_rects.borrow_mut().push((sy, sy + 26, self.engine.trash_id));
            let trash_src = PaneSource::Folder(self.engine.trash_id);
            let active = *active_src == trash_src;
            let hovered = (wx + 10..=wx + SIDEBAR_W - 10).contains(&self.mouse_x) && (sy..=sy + 26).contains(&self.mouse_y);
            let is_drop = drag_target == Some(self.engine.trash_id);
            if is_drop {
                fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.status_red, 56);
                draw_rounded_border(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.status_red, 240);
            } else if active {
                fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(16));
            } else if hovered {
                fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 8.0, pal.card_hover, 210);
            }
            let trash_count = self.engine.children_sorted(self.engine.trash_id, SortColumn::Name, true).len();
            draw_sym_trash(fb, (wx + 26) as f32, (sy + 13) as f32, if active { pal.accent } else { pal.ink_secondary }, 245);
            text.draw(fb, if active { FontKind::SansSemiBold } else { FontKind::SansMedium }, 12, wx + 42, sy + 6, if tr { "Çöp Kutusu" } else { "Trash" }, if active { pal.ink_primary } else { pal.ink_secondary }, 250);
            if trash_count > 0 {
                let cnt_s = format!("{trash_count}");
                let cw = text.measure(FontKind::SansSemiBold, 10, &cnt_s);
                fill_rounded_rect(fb, wx + SIDEBAR_W - 24 - cw, sy + 6, cw + 10, 14, 7.0, pal.pill_bg, 235);
                text.draw(fb, FontKind::SansSemiBold, 10, wx + SIDEBAR_W - 19 - cw, sy + 7, &cnt_s, pal.ink_secondary, 235);
            }
        }
        sy += 27;

        // Group 3: Tags (7 minimalist pastel dots with live hover name feedback!)
        sy += 8;
        let mut hovered_tag_lbl: Option<&str> = None;
        if self.tags_open {
            let dot_y = sy + 20;
            if (dot_y - 10..=dot_y + 10).contains(&self.mouse_y) {
                for ti in 0..TAG_NAMES.len() {
                    let tx = wx + 22 + (ti as i32) * 23;
                    if (tx - 9..=tx + 9).contains(&self.mouse_x) {
                        hovered_tag_lbl = Some(Self::tag_name_i18n(ti, tr));
                        break;
                    }
                }
            }
        }
        draw_sec_hdr(fb, text, sy, if tr { "Etiketler" } else { "Tags" }, self.tags_open, hovered_tag_lbl);
        sy += 20;
        if self.tags_open && sy - 7 >= min_y && sy + 9 <= max_y {
            for (ti, &col) in TAG_COLORS.iter().enumerate() {
                let tx = wx + 22 + (ti as i32) * 23;
                let active = *active_src == PaneSource::Tag(ti);
                let hov = (tx - 9..=tx + 9).contains(&self.mouse_x) && (sy - 9..=sy + 9).contains(&self.mouse_y);
                if active || hov {
                    draw_rounded_border(fb, tx - 8, sy - 8, 16, 16, 8.0, if active { pal.accent } else { pal.ink_secondary }, if active { 235 } else { 145 });
                }
                fill_aa_circle(fb, tx as f32, sy as f32, 4.8, col, 250);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toolbar(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        mx: i32,
        wy: i32,
        mw: i32,
        pal: &ThemePalette,
    ) {
        fill_rect_alpha(fb, mx, wy + TOOLBAR_H, mw, 1, pal.divider, pal.divider_alpha);
        let tab = self.cur_tab();
        let pane = tab.active();

        // `< >` History Arrow Pills (matching Settings back-button tactility!)
        let can_back = !pane.back_stack.is_empty();
        let can_fwd = !pane.forward_stack.is_empty();
        let back_hov = can_back && (mx + 12..=mx + 38).contains(&self.mouse_x) && (wy + 11..=wy + 37).contains(&self.mouse_y);
        let fwd_hov = can_fwd && (mx + 42..=mx + 68).contains(&self.mouse_x) && (wy + 11..=wy + 37).contains(&self.mouse_y);
        fill_rounded_rect(fb, mx + 12, wy + 11, 26, 26, 7.0, if back_hov { pal.card_hover } else { pal.pill_bg }, if can_back { 220 } else { 120 });
        draw_rounded_border(fb, mx + 12, wy + 11, 26, 26, 7.0, pal.card_border, if can_back { pal.card_border_alpha } else { 14 });
        draw_sym_chevron_left(fb, (mx + 25) as f32, (wy + 24) as f32, if can_back { pal.ink_primary } else { pal.ink_tertiary }, if can_back { 245 } else { 140 });

        fill_rounded_rect(fb, mx + 42, wy + 11, 26, 26, 7.0, if fwd_hov { pal.card_hover } else { pal.pill_bg }, if can_fwd { 220 } else { 120 });
        draw_rounded_border(fb, mx + 42, wy + 11, 26, 26, 7.0, pal.card_border, if can_fwd { pal.card_border_alpha } else { 14 });
        draw_sym_chevron_right(fb, (mx + 55) as f32, (wy + 24) as f32, if can_fwd { pal.ink_primary } else { pal.ink_tertiary }, if can_fwd { 245 } else { 140 });

        let (rel_tab_x, rel_dual_x, rel_srv_x, rel_seg_x, rel_search_x, search_w) = self.toolbar_metrics(mw);
        let btn_tab_x = mx + rel_tab_x;
        let btn_dual_x = mx + rel_dual_x;
        let btn_srv_x = mx + rel_srv_x;
        let seg_x = mx + rel_seg_x;
        let search_x = mx + rel_search_x;
        let seg_w = 112;

        // Bold 15px Active Folder Title
        let title = self.source_title(&pane.source);
        let in_trash = pane.source == PaneSource::Folder(self.engine.trash_id);
        let title_max = if in_trash {
            mx + self.trash_empty_btn_x(mw) - 8
        } else {
            btn_tab_x - if self.engine.active_jobs_progress().is_some() { 38 } else { 14 }
        };
        let trunc_title = Self::truncate_ellipsis(text, FontKind::SansSemiBold, 15, &title, (title_max - (mx + 78)).max(44));
        text.draw_clipped(fb, FontKind::SansSemiBold, 15, mx + 78, wy + 15, title_max, &trunc_title, pal.ink_primary, 255);

        // Inside Trash ONLY: single clean `Empty` secondary button with exact synchronized bounds
        if in_trash {
            let ex = mx + self.trash_empty_btn_x(mw);
            let hov = (ex..=ex + 64).contains(&self.mouse_x) && (wy + 11..=wy + 37).contains(&self.mouse_y);
            draw_neutral_btn_themed(fb, text, pal, ex, wy + 11, 64, 26, if self.tr() { "Boşalt" } else { "Empty" }, hov);
        }

        // Minimal `18px` Circular Progress Pie ONLY when background jobs are active!
        if let Some(pct) = self.engine.active_jobs_progress() {
            let px = (btn_tab_x - 18) as f32;
            let py = (wy + 24) as f32;
            draw_progress_pie(fb, px, py, 9.0, pct, pal.accent);
        }

        // Discoverable Power-Action Icon Buttons (`New Tab +` | `Dual Pane ◫` | `Connect to Server`)
        let tab_hov = (btn_tab_x..=btn_tab_x + 26).contains(&self.mouse_x) && (wy + 12..=wy + 36).contains(&self.mouse_y);
        fill_rounded_rect(fb, btn_tab_x, wy + 12, 26, 24, 7.0, if tab_hov { pal.card_hover } else { pal.pill_bg }, 230);
        draw_rounded_border(fb, btn_tab_x, wy + 12, 26, 24, 7.0, pal.card_border, pal.card_border_alpha);
        draw_aa_line(fb, (btn_tab_x + 9) as f32, (wy + 24) as f32, (btn_tab_x + 17) as f32, (wy + 24) as f32, 0.9, pal.ink_primary, 235);
        draw_aa_line(fb, (btn_tab_x + 13) as f32, (wy + 20) as f32, (btn_tab_x + 13) as f32, (wy + 28) as f32, 0.9, pal.ink_primary, 235);

        let dual_hov = (btn_dual_x..=btn_dual_x + 26).contains(&self.mouse_x) && (wy + 12..=wy + 36).contains(&self.mouse_y);
        let dual_on = tab.dual_pane;
        fill_rounded_rect(fb, btn_dual_x, wy + 12, 26, 24, 7.0, if dual_on { pal.accent } else if dual_hov { pal.card_hover } else { pal.pill_bg }, 238);
        draw_rounded_border(fb, btn_dual_x, wy + 12, 26, 24, 7.0, if dual_on { pal.accent } else { pal.card_border }, if dual_on { 200 } else { pal.card_border_alpha });
        let dual_ic = if dual_on { pal.ink_on_accent } else { pal.ink_primary };
        draw_rounded_border(fb, btn_dual_x + 6, wy + 18, 14, 12, 2.5, dual_ic, 235);
        fill_rect_alpha(fb, btn_dual_x + 13, wy + 18, 1, 12, dual_ic, 235);

        let srv_hov = (btn_srv_x..=btn_srv_x + 26).contains(&self.mouse_x) && (wy + 12..=wy + 36).contains(&self.mouse_y);
        fill_rounded_rect(fb, btn_srv_x, wy + 12, 26, 24, 7.0, if srv_hov { pal.card_hover } else { pal.pill_bg }, 230);
        draw_rounded_border(fb, btn_srv_x, wy + 12, 26, 24, 7.0, pal.card_border, pal.card_border_alpha);
        draw_sym_server(fb, (btn_srv_x + 13) as f32, (wy + 24) as f32, pal.ink_primary, 235);

        // 4-Mode View Switcher Segment (`Icons` | `List` | `Columns` | `Gallery`)
        fill_rounded_rect(fb, seg_x, wy + 12, seg_w, 24, 7.0, pal.input_bg, 242);
        draw_rounded_border(fb, seg_x, wy + 12, seg_w, 24, 7.0, pal.card_border, pal.card_border_alpha);
        let active_m = match tab.view_mode {
            FilesViewMode::Icons => 0,
            FilesViewMode::List => 1,
            FilesViewMode::Columns => 2,
            FilesViewMode::Gallery => 3,
        };
        if (seg_x..=seg_x + seg_w).contains(&self.mouse_x) && (wy + 12..=wy + 36).contains(&self.mouse_y) {
            let hm = ((self.mouse_x - seg_x) / 28).clamp(0, 3);
            if hm != active_m {
                fill_rounded_rect(fb, seg_x + 2 + hm * 27, wy + 14, 26, 20, 5.0, pal.card_hover, 180);
            }
        }
        fill_rounded_rect(fb, seg_x + 2 + active_m * 27, wy + 14, 26, 20, 5.0, pal.pill_active_bg, 252);
        draw_rounded_border(fb, seg_x + 2 + active_m * 27, wy + 14, 26, 20, 5.0, pal.card_border, pal.card_border_alpha);
        draw_sym_grid(fb, seg_x + 9, wy + 18, if active_m == 0 { pal.ink_primary } else { pal.ink_secondary }, 245);
        draw_sym_list(fb, seg_x + 36, wy + 18, if active_m == 1 { pal.ink_primary } else { pal.ink_secondary }, 245);
        draw_sym_columns(fb, seg_x + 63, wy + 18, if active_m == 2 { pal.ink_primary } else { pal.ink_secondary }, 245);
        draw_sym_gallery(fb, seg_x + 90, wy + 18, if active_m == 3 { pal.ink_primary } else { pal.ink_secondary }, 245);

        // Expandable Clean Search Input Box (with blinking caret!)
        fill_rounded_rect(fb, search_x, wy + 12, search_w, 24, 7.0, pal.input_bg, 244);
        draw_rounded_border(
            fb,
            search_x,
            wy + 12,
            search_w,
            24,
            7.0,
            if self.search_focused { pal.accent } else { pal.card_border },
            if self.search_focused { 195 } else { pal.card_border_alpha },
        );
        draw_icon_search(fb, (search_x + 13) as f32, (wy + 23) as f32, 3.8, pal.ink_secondary, 230);
        if self.search_query.is_empty() {
            text.draw(fb, FontKind::SansRegular, 11, search_x + 25, wy + 17, if self.tr() { "Ara" } else { "Search" }, pal.ink_tertiary, 225);
            if self.search_focused && (self.ui_tick_ms / 480).is_multiple_of(2) {
                fill_rect_alpha(fb, search_x + 25, wy + 17, 1, 13, pal.accent, 245);
            }
        } else {
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                11,
                search_x + 24,
                wy + 17,
                search_x + search_w - 22,
                &self.search_query,
                pal.ink_primary,
                252,
            );
            if self.search_focused && (self.ui_tick_ms / 480).is_multiple_of(2) {
                let qw = text.measure(FontKind::SansRegular, 11, &self.search_query);
                let cx = (search_x + 25 + qw).min(search_x + search_w - 22);
                fill_rect_alpha(fb, cx, wy + 17, 1, 13, pal.accent, 245);
            }
            // Crisp clickable `×` clear button inside Search box
            let cx = (search_x + search_w - 11) as f32;
            let cy = (wy + 24) as f32;
            fill_aa_circle(fb, cx, cy, 6.0, pal.pill_bg, 245);
            draw_aa_line(fb, cx - 2.3, cy - 2.3, cx + 2.3, cy + 2.3, 0.8, pal.ink_secondary, 240);
            draw_aa_line(fb, cx + 2.3, cy - 2.3, cx - 2.3, cy + 2.3, 0.8, pal.ink_secondary, 240);
        }
    }

    fn draw_tab_bar(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        mx: i32,
        ty: i32,
        mw: i32,
        pal: &ThemePalette,
    ) {
        fill_rect_alpha(fb, mx, ty, mw, TABBAR_H, pal.sidebar_bg, if pal.is_light { 215 } else { 225 });
        fill_rect_alpha(fb, mx, ty + TABBAR_H - 1, mw, 1, pal.divider, pal.divider_alpha);
        let n = self.tabs.len().max(1) as i32;
        let avail = (mw - 34).max(48);
        let tw = (avail / n).clamp(48, 220).min(avail / n);
        for (i, t) in self.tabs.iter().enumerate() {
            let tx = mx + (i as i32) * tw;
            let active = i == self.active_tab;
            let hovered = (tx..tx + tw).contains(&self.mouse_x) && (ty..ty + TABBAR_H).contains(&self.mouse_y);
            if active {
                fill_rect_alpha(fb, tx, ty, tw, TABBAR_H - 1, pal.card_bg, 250);
                fill_rect_alpha(fb, tx, ty, tw, 2, pal.accent, 225);
            } else if hovered {
                fill_rect_alpha(fb, tx, ty, tw, TABBAR_H - 1, pal.card_hover, 185);
            }
            if i > 0 {
                fill_rect_alpha(fb, tx, ty + 4, 1, TABBAR_H - 9, pal.divider, pal.divider_alpha);
            }
            let lbl = self.source_title(&t.active().source);
            let font = if active { FontKind::SansSemiBold } else { FontKind::SansRegular };
            let short = Self::truncate_ellipsis(text, font, 11, &lbl, (tw - 30).max(20));
            let lw = text.measure(font, 11, &short).min(tw - 26);
            text.draw_clipped(
                fb,
                font,
                11,
                tx + ((tw - lw) / 2).max(6),
                ty + 7,
                tx + tw - 22,
                &short,
                if active { pal.ink_primary } else { pal.ink_secondary },
                if active { 252 } else { 225 },
            );
            // Subtle close `×` on active OR hovered tab!
            if active || hovered {
                let cx = tx + tw - 13;
                let cy = ty + 14;
                let close_hov = hovered && self.mouse_x >= tx + tw - 22;
                if close_hov {
                    fill_aa_circle(fb, cx as f32, cy as f32, 6.5, pal.pill_bg, 240);
                }
                let xcol = if close_hov { pal.ink_primary } else { pal.ink_secondary };
                draw_aa_line(fb, (cx - 3) as f32, (cy - 3) as f32, (cx + 3) as f32, (cy + 3) as f32, 0.8, xcol, 230);
                draw_aa_line(fb, (cx + 3) as f32, (cy - 3) as f32, (cx - 3) as f32, (cy + 3) as f32, 0.8, xcol, 230);
            }
        }
        // Subtle `+` new tab button at far right
        let px = mx + mw - 18;
        let plus_hov = (mx + mw - 30..=mx + mw - 4).contains(&self.mouse_x) && (ty..ty + TABBAR_H).contains(&self.mouse_y);
        if plus_hov {
            fill_rounded_rect(fb, px - 9, ty + 5, 18, 18, 5.0, pal.card_hover, 230);
        }
        draw_aa_line(fb, (px - 4) as f32, (ty + 14) as f32, (px + 4) as f32, (ty + 14) as f32, 0.9, pal.ink_secondary, 240);
        draw_aa_line(fb, px as f32, (ty + 10) as f32, px as f32, (ty + 18) as f32, 0.9, pal.ink_secondary, 240);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_search_scope_bar(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        mx: i32,
        sy: i32,
        mw: i32,
        pal: &ThemePalette,
    ) {
        fill_rect_alpha(fb, mx, sy, mw, 30, pal.sidebar_bg, if pal.is_light { 215 } else { 232 });
        fill_rect_alpha(fb, mx, sy + 29, mw, 1, pal.divider, pal.divider_alpha);
        let tr = self.tr();
        text.draw(fb, FontKind::SansMedium, 11, mx + 14, sy + 8, if tr { "Arama:" } else { "Search:" }, pal.ink_secondary, 235);

        let cur_name = self.source_title(&self.cur_tab().active().source);
        let pills = [
            (if tr { "Her Yerde" } else { "Everywhere" }, self.search_scope == SearchScope::Everywhere, 82),
            (cur_name.as_str(), self.search_scope == SearchScope::CurrentFolder, 108),
        ];
        let mut px = mx + 64;
        for (lbl, act, pw) in pills {
            if act {
                fill_rounded_rect(fb, px, sy + 4, pw, 22, 6.0, pal.accent, 242);
            } else {
                fill_rounded_rect(fb, px, sy + 4, pw, 22, 6.0, pal.pill_bg, 230);
                draw_rounded_border(fb, px, sy + 4, pw, 22, 6.0, pal.card_border, pal.card_border_alpha);
            }
            let short = Self::truncate_ellipsis(text, FontKind::SansSemiBold, 11, lbl, pw - 12);
            let lw = text.measure(FontKind::SansSemiBold, 11, &short).min(pw - 10);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                11,
                px + (pw - lw) / 2,
                sy + 8,
                px + pw - 5,
                &short,
                if act { pal.ink_on_accent } else { pal.ink_primary },
                250,
            );
            px += pw + 8;
        }

        // Right clean `Save` button -> pins live Smart Folder to Sidebar!
        if !self.search_query.trim().is_empty() {
            let hov = (mx + mw - 72..=mx + mw - 12).contains(&self.mouse_x) && (sy + 4..=sy + 26).contains(&self.mouse_y);
            draw_neutral_btn_themed(fb, text, pal, mx + mw - 72, sy + 4, 60, 22, if tr { "Kaydet" } else { "Save" }, hov);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pane(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        pal: &ThemePalette,
        show_dual_header: bool,
    ) {
        let tab = self.cur_tab();
        let is_active = !show_dual_header || tab.active_pane == pane_idx;
        let mut y0 = py;
        let mut h0 = ph;

        if show_dual_header {
            fill_rect_alpha(
                fb,
                px,
                py,
                pw,
                24,
                if is_active { pal.card_bg } else { pal.sidebar_bg },
                238,
            );
            if is_active {
                fill_rect_alpha(fb, px, py, pw, 2, pal.accent, 235);
            }
            let title = self.source_title(&tab.panes[pane_idx].source);
            let short = Self::truncate_ellipsis(text, FontKind::SansSemiBold, 11, &title, pw - 24);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                11,
                px + 12,
                py + 6,
                px + pw - 12,
                &short,
                if is_active { pal.ink_primary } else { pal.ink_secondary },
                248,
            );
            fill_rect_alpha(fb, px, py + 23, pw, 1, pal.divider, pal.divider_alpha);
            y0 += 24;
            h0 -= 24;
        }

        // Read-only NTFS Fast Startup protection banner when inside a protected volume
        let fid = self.active_folder_id(pane_idx);
        if let Some(loc) = self.engine.locations.iter().find(|l| l.read_only && l.root_node == fid)
            && let Some(ref notice) = loc.protection_notice
        {
            fill_rect_alpha(
                fb,
                px,
                y0,
                pw,
                26,
                if pal.is_light { 0xFEF3C7 } else { 0x2B2216 },
                242,
            );
            fill_rect_alpha(fb, px, y0 + 25, pw, 1, pal.status_amber, 90);
            text.draw_clipped(
                fb,
                FontKind::SansMedium,
                11,
                px + 14,
                y0 + 6,
                px + pw - 14,
                notice,
                if pal.is_light { 0x92400E } else { 0xFFD60A },
                250,
            );
            y0 += 26;
            h0 -= 26;
        }

        match tab.view_mode {
            FilesViewMode::Icons => {
                self.draw_icons_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, pal, is_active);
            }
            FilesViewMode::List => {
                self.draw_list_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, pal, is_active);
            }
            FilesViewMode::Columns => {
                self.draw_miller_columns_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, pal, is_active);
            }
            FilesViewMode::Gallery => {
                self.draw_gallery_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, pal, is_active);
            }
        }

        // Non-blocking lightweight loading indicator when refreshing a remote directory (never blocks UI!)
        if self.loading_dir_ms > 0 && self.remote_node_map.contains_key(&fid) {
            let bw = 132;
            let bx = px + pw - bw - 14;
            let by = y0 + 10;
            fill_rounded_rect(fb, bx, by, bw, 24, 12.0, pal.card_bg, 240);
            draw_rounded_border(fb, bx, by, bw, 24, 12.0, pal.card_border, pal.card_border_alpha);
            draw_sym_spinner(fb, (bx + 14) as f32, (by + 12) as f32, 5.5, self.netfs.now_ms, pal.accent);
            text.draw(fb, FontKind::SansMedium, 10, bx + 26, by + 6, "Syncing remote...", pal.ink_secondary, 240);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scrollbar(
        fb: &mut [u8],
        x: i32,
        y: i32,
        h: i32,
        scroll: usize,
        visible: usize,
        total: usize,
        pal: &ThemePalette,
    ) {
        if total <= visible || h < 28 {
            return;
        }
        let thumb_h = ((h * visible as i32) / total.max(1) as i32).clamp(22, h - 8);
        let max_scroll = total.saturating_sub(visible).max(1);
        let frac = (scroll.min(max_scroll) as f32) / (max_scroll as f32);
        let thumb_y = y + ((h - thumb_h) as f32 * frac).round() as i32;
        fill_rounded_rect(fb, x, y, 4, h, 2.0, pal.control_track, if pal.is_light { 120 } else { 95 });
        fill_rounded_rect(fb, x, thumb_y, 4, thumb_h, 2.0, pal.ink_tertiary, 185);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icons_view(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        pal: &ThemePalette,
        is_active: bool,
    ) {
        let items = self.pane_items(pane_idx);
        let pane = &self.cur_tab().panes[pane_idx];
        if items.is_empty() {
            let tr = self.tr();
            let msg = if pane.source == PaneSource::Folder(self.engine.trash_id) {
                if tr { "Çöp Kutusu Boş" } else { "Trash is Empty" }
            } else if !self.search_query.is_empty() {
                if tr { "Sonuç Yok" } else { "No Results" }
            } else if tr {
                "Dosya Yok"
            } else {
                "No Files"
            };
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, px + (pw - mw) / 2, py + ph / 2 - 8, msg, pal.ink_tertiary, 235);
            return;
        }

        let ic_sz = pane.icon_px.clamp(48, 96);
        let cell_w = (ic_sz + 84).max(146);
        let cell_h = ic_sz + 48;
        let cols = ((pw - 24) / cell_w).max(2);
        self.last_icon_cols.set(cols as usize);
        let actual_cell_w = (pw - 24) / cols;
        let visible_rows = ((ph - 16) / cell_h).max(1) as usize;
        let total_rows = items.len().div_ceil(cols as usize);
        let skip_items = pane.scroll_row.saturating_mul(cols as usize);

        for (ei, &nid) in items.iter().skip(skip_items).enumerate() {
            let Some(node) = self.engine.nodes.get(&nid) else {
                continue;
            };
            let col = (ei as i32) % cols;
            let row = (ei as i32) / cols;
            let cx = px + 12 + col * actual_cell_w;
            let cy = py + 14 + row * cell_h;
            if cy + cell_h - 14 > py + ph {
                break;
            }
            let selected = pane.selected_ids.contains(&nid);
            let hovered = (cx + 6..=cx + actual_cell_w - 6).contains(&self.mouse_x)
                && (cy - 4..=cy + cell_h - 12).contains(&self.mouse_y);
            let is_drop = node.is_dir()
                && self.drag.as_ref().is_some_and(|d| d.moved && d.hover_target == Some(nid));
            if is_drop {
                fill_rounded_rect(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, pal.accent, 52);
                draw_rounded_border(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, pal.accent, 245);
            } else if selected {
                if is_active {
                    fill_rounded_rect(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(24));
                    draw_rounded_border(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, pal.accent, if pal.is_light { 165 } else { 135 });
                } else {
                    fill_rounded_rect(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, pal.pill_bg, 210);
                    draw_rounded_border(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, pal.card_border, pal.card_border_alpha);
                }
            } else if hovered {
                fill_rounded_rect(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, pal.card_hover, 165);
            }
            let ix = cx + (actual_cell_w - ic_sz) / 2;
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, ix, cy + 4, ic_sz, pal);
            if node.hidden {
                // Subtle translucent veil over hidden dotfiles so they read clearly as hidden
                fill_rounded_rect(fb, ix - 2, cy + 2, ic_sz + 4, ic_sz + 4, 10.0, pal.window_bg, 96);
            }

            // Inline stem-only rename box (themed with select-all highlight + blinking caret!)
            let label_y = cy + ic_sz + 12;
            if self.renaming_node == Some(nid) {
                let shown = format!("{}{}", self.rename_stem_buf, self.rename_ext);
                let text_w = text.measure(FontKind::SansMedium, 11, &shown);
                let bw = (text_w + 18).clamp((actual_cell_w - 10).max(96), actual_cell_w + 26);
                let bx = (cx + (actual_cell_w - bw) / 2).clamp(px + 6, px + pw - bw - 6);
                *self.last_rename_box.borrow_mut() = Some((bx, label_y - 3, bw, 22));
                fill_rounded_rect(fb, bx, label_y - 3, bw, 22, 6.0, pal.card_bg, 254);
                draw_rounded_border(fb, bx, label_y - 3, bw, 22, 6.0, pal.accent, 240);
                let stem_w = text.measure(FontKind::SansMedium, 11, &self.rename_stem_buf).min(bw - 12);
                if self.rename_select_all && !self.rename_stem_buf.is_empty() {
                    fill_rounded_rect(fb, bx + 4, label_y - 1, (stem_w + 4).min(bw - 8), 18, 3.5, pal.accent, if pal.is_light { 75 } else { 115 });
                }
                text.draw_clipped(fb, FontKind::SansMedium, 11, bx + 6, label_y + 1, bx + bw - 6, &shown, pal.ink_primary, 255);
                if !self.rename_select_all && (self.ui_tick_ms / 500).is_multiple_of(2) {
                    let caret_x = (bx + 6 + stem_w).min(bx + bw - 6);
                    fill_rect_alpha(fb, caret_x, label_y, 1, 14, pal.accent, 255);
                }
            } else {
                let tag_w = self.tag_dots_width(node.tags);
                let max_lw = (actual_cell_w - 14 - tag_w).max(48);
                let display_name = Self::truncate_ellipsis(text, FontKind::SansMedium, 12, &node.name, max_lw);
                let lw = text.measure(FontKind::SansMedium, 12, &display_name).min(max_lw);
                let start_x = cx + (actual_cell_w - (lw + tag_w)) / 2;
                self.draw_stacked_tags(fb, start_x, label_y + 7, node.tags);
                text.draw_clipped(
                    fb,
                    FontKind::SansMedium,
                    12,
                    start_x + tag_w,
                    label_y,
                    cx + actual_cell_w - 4,
                    &display_name,
                    if node.hidden { pal.ink_tertiary } else { pal.ink_primary },
                    if node.hidden { 195 } else { 250 },
                );
            }
        }

        Self::draw_scrollbar(fb, px + pw - 7, py + 8, ph - 16, pane.scroll_row, visible_rows, total_rows, pal);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_list_view(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        pal: &ThemePalette,
        is_active: bool,
    ) {
        let pane = &self.cur_tab().panes[pane_idx];
        let rows = if pane_idx == self.cur_tab().active_pane && !self.search_query.trim().is_empty() {
            let ids = self.pane_items(pane_idx);
            ids.into_iter()
                .filter_map(|id| {
                    let n = self.engine.nodes.get(&id)?;
                    Some(ammqr_core::files_engine::VirtualListRow {
                        node_id: n.id,
                        depth: 0,
                        is_dir: n.is_dir(),
                        expanded: false,
                        name: n.name.clone(),
                        modified_label: n.modified_label.clone(),
                        size_label: n.format_size(),
                        kind_label: n.kind.label(),
                        tags: n.tags,
                        hidden: n.hidden,
                        icon_slot: n.icon_slot,
                        is_win_exe: n.is_win_exe,
                    })
                })
                .collect()
        } else if let PaneSource::Folder(fid) = pane.source {
            self.engine.list_rows(fid, &pane.expanded_folders, pane.sort_col, pane.sort_asc)
        } else {
            let ids = self.pane_items(pane_idx);
            ids.into_iter()
                .filter_map(|id| {
                    let n = self.engine.nodes.get(&id)?;
                    Some(ammqr_core::files_engine::VirtualListRow {
                        node_id: n.id,
                        depth: 0,
                        is_dir: n.is_dir(),
                        expanded: false,
                        name: n.name.clone(),
                        modified_label: n.modified_label.clone(),
                        size_label: n.format_size(),
                        kind_label: n.kind.label(),
                        tags: n.tags,
                        hidden: n.hidden,
                        icon_slot: n.icon_slot,
                        is_win_exe: n.is_win_exe,
                    })
                })
                .collect()
        };

        if rows.is_empty() {
            let tr = self.tr();
            let msg = if pane.source == PaneSource::Folder(self.engine.trash_id) {
                if tr { "Çöp Kutusu Boş" } else { "Trash is Empty" }
            } else if !self.search_query.is_empty() {
                if tr { "Sonuç Yok" } else { "No Results" }
            } else if tr {
                "Dosya Yok"
            } else {
                "No Files"
            };
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, px + (pw - mw) / 2, py + ph / 2 - 8, msg, pal.ink_tertiary, 235);
            return;
        }

        // Clickable Sortable Column Headers (`Name` | `Date Modified` | `Size` | `Kind`) — clean breakpoints for Dual-Pane!
        let show_kind = pw >= 560;
        let show_date = pw >= 440;
        let col_kind_x = px + pw - 104;
        let col_size_x = if show_kind { px + pw - 178 } else { px + pw - 82 };
        let col_date_x = col_size_x - 114;

        let draw_hdr = |fb: &mut [u8], text: &mut TextEngine, x: i32, lbl: &str, col: SortColumn| {
            let active = pane.sort_col == col;
            text.draw(
                fb,
                if active { FontKind::SansSemiBold } else { FontKind::SansMedium },
                11,
                x,
                py + 7,
                lbl,
                if active { pal.ink_primary } else { pal.ink_tertiary },
                240,
            );
            if active {
                let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
                let cx = (x + lw + 8) as f32;
                let cy = (py + 12) as f32;
                if pane.sort_asc {
                    draw_aa_line(fb, cx - 3.0, cy + 1.5, cx, cy - 1.5, 0.85, pal.accent, 235);
                    draw_aa_line(fb, cx, cy - 1.5, cx + 3.0, cy + 1.5, 0.85, pal.accent, 235);
                } else {
                    draw_aa_line(fb, cx - 3.0, cy - 1.5, cx, cy + 1.5, 0.85, pal.accent, 235);
                    draw_aa_line(fb, cx, cy + 1.5, cx + 3.0, cy - 1.5, 0.85, pal.accent, 235);
                }
            }
        };

        let tr = self.tr();
        draw_hdr(fb, text, px + 26, if tr { "Ad" } else { "Name" }, SortColumn::Name);
        if show_date {
            draw_hdr(fb, text, col_date_x, if tr { "Değiştirilme" } else { "Date Modified" }, SortColumn::DateModified);
        }
        draw_hdr(fb, text, col_size_x, if tr { "Boyut" } else { "Size" }, SortColumn::Size);
        if show_kind {
            draw_hdr(fb, text, col_kind_x, if tr { "Tür" } else { "Kind" }, SortColumn::Kind);
        }
        fill_rect_alpha(fb, px + 10, py + 24, pw - 20, 1, pal.divider, pal.divider_alpha);

        // Virtualized O(visible_rows) row slice!
        let row_h = 30;
        let max_rows = ((ph - 30) / row_h).max(1) as usize;
        let start = pane.scroll_row.min(rows.len().saturating_sub(1));
        for (vi, r) in rows.iter().skip(start).take(max_rows).enumerate() {
            let ry = py + 28 + (vi as i32) * row_h;
            let sel = pane.selected_ids.contains(&r.node_id);
            let hov = (px + 8..=px + pw - 12).contains(&self.mouse_x) && (ry..=ry + row_h - 2).contains(&self.mouse_y);
            let is_drop = r.is_dir
                && self.drag.as_ref().is_some_and(|d| d.moved && d.hover_target == Some(r.node_id));
            if is_drop {
                fill_rounded_rect(fb, px + 8, ry, pw - 20, row_h - 2, 7.0, pal.accent, 54);
                draw_rounded_border(fb, px + 8, ry, pw - 20, row_h - 2, 7.0, pal.accent, 245);
            } else if sel {
                if is_active {
                    fill_rounded_rect(fb, px + 8, ry, pw - 20, row_h - 2, 7.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(24));
                    draw_rounded_border(fb, px + 8, ry, pw - 20, row_h - 2, 7.0, pal.accent, if pal.is_light { 150 } else { 120 });
                } else {
                    fill_rounded_rect(fb, px + 8, ry, pw - 20, row_h - 2, 7.0, pal.pill_bg, 210);
                }
            } else if hov {
                fill_rounded_rect(fb, px + 8, ry, pw - 20, row_h - 2, 7.0, pal.card_hover, 175);
            } else if vi % 2 == 1 {
                fill_rounded_rect(fb, px + 8, ry, pw - 20, row_h - 2, 7.0, pal.card_bg, if pal.is_light { 140 } else { 85 });
            }
            let indent = (r.depth as i32) * 16;
            let ix = px + 26 + indent;

            if r.is_dir {
                if r.expanded {
                    draw_sym_chevron_down(fb, (ix - 10) as f32, (ry + 14) as f32, pal.ink_secondary, 235);
                } else {
                    draw_sym_chevron_right(fb, (ix - 10) as f32, (ry + 14) as f32, pal.ink_secondary, 235);
                }
                draw_icon_folder_sm(fb, ix, ry + 8, 0x3B82F6, 245);
            } else if r.is_win_exe {
                let blitted = self
                    .engine
                    .nodes
                    .get(&r.node_id)
                    .is_some_and(|node| self.blit_pe_rsrc_icon(fb, node, ix - 1, ry + 5, 18, pal));
                if !blitted {
                    draw_win_exe_icon(fb, ix - 1, ry + 5, 18, pal.accent, false);
                }
            } else if let Some(slot) = r.icon_slot {
                blit_squircle_icon(fb, ix - 1, ry + 5, 18, 4.5, atlas, slot, atlas_ready, 0xFFFFFF, 26);
            } else if let Some(node) = self.engine.nodes.get(&r.node_id) {
                self.draw_node_mini_icon(fb, node, ix - 1, ry + 5, 19, pal);
            } else if r.name.ends_with(".png") || r.name.ends_with(".jpg") || r.name.ends_with(".webp") {
                draw_image_artwork(fb, &r.name, pal.accent, 0, ix - 1, ry + 5, 19, 19, 4.0);
            } else {
                draw_icon_file_sm(fb, ix + 1, ry + 7, pal.ink_secondary, 235);
            }

            let name_max = if show_date { col_date_x - 14 } else { col_size_x - 14 };
            if self.renaming_node == Some(r.node_id) {
                let bw = (name_max - ix - 22).max(120);
                *self.last_rename_box.borrow_mut() = Some((ix + 22, ry + 4, bw, 20));
                fill_rounded_rect(fb, ix + 22, ry + 4, bw, 20, 5.0, pal.card_bg, 254);
                draw_rounded_border(fb, ix + 22, ry + 4, bw, 20, 5.0, pal.accent, 240);
                let shown = format!("{}{}", self.rename_stem_buf, self.rename_ext);
                let stem_w = text.measure(FontKind::SansMedium, 12, &self.rename_stem_buf).min(bw - 10);
                if self.rename_select_all && !self.rename_stem_buf.is_empty() {
                    fill_rounded_rect(fb, ix + 25, ry + 6, (stem_w + 4).min(bw - 6), 16, 3.0, pal.accent, if pal.is_light { 75 } else { 115 });
                }
                text.draw_clipped(fb, FontKind::SansMedium, 12, ix + 26, ry + 7, name_max - 4, &shown, pal.ink_primary, 255);
                if !self.rename_select_all && (self.ui_tick_ms / 500).is_multiple_of(2) {
                    let caret_x = (ix + 26 + stem_w).min(ix + 22 + bw - 5);
                    fill_rect_alpha(fb, caret_x, ry + 7, 1, 14, pal.accent, 255);
                }
            } else {
                let tag_w = self.tag_dots_width(r.tags);
                let max_name_w = (name_max - (ix + 24) - tag_w - 6).max(32);
                let shown = Self::truncate_ellipsis(text, FontKind::SansMedium, 12, &r.name, max_name_w);
                text.draw_clipped(
                    fb,
                    FontKind::SansMedium,
                    12,
                    ix + 24,
                    ry + 7,
                    name_max - tag_w,
                    &shown,
                    if r.hidden { pal.ink_tertiary } else { pal.ink_primary },
                    if r.hidden { 195 } else { 250 },
                );
                let nw = text.measure(FontKind::SansMedium, 12, &shown).min(max_name_w);
                self.draw_stacked_tags(fb, ix + 28 + nw, ry + 14, r.tags);
            }

            if show_date {
                text.draw_clipped(fb, FontKind::SansRegular, 11, col_date_x, ry + 8, col_size_x - 8, &r.modified_label, pal.ink_secondary, 225);
            }
            text.draw_clipped(fb, FontKind::SansRegular, 11, col_size_x, ry + 8, if show_kind { col_kind_x - 8 } else { px + pw - 16 }, &r.size_label, pal.ink_secondary, 225);
            if show_kind {
                text.draw_clipped(fb, FontKind::SansRegular, 11, col_kind_x, ry + 8, px + pw - 16, Self::kind_str_i18n(r.kind_label, tr), pal.ink_tertiary, 225);
            }
        }

        Self::draw_scrollbar(fb, px + pw - 7, py + 28, ph - 34, start, max_rows, rows.len(), pal);
    }

    /// Signature macOS Finder **Miller Columns (`Cmd+3`)** with multi-column hierarchy & Live Preview Column!
    #[allow(clippy::too_many_arguments)]
    fn draw_miller_columns_view(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        pal: &ThemePalette,
        is_active: bool,
    ) {
        let pane = &self.cur_tab().panes[pane_idx];
        let preview_w = (pw / 3).clamp(186, 240);
        let cols_total_w = pw - preview_w;
        let max_r = ((ph - 12) / 28).max(1) as usize;

        // Flat single column for virtual sources (`Recents`, `Tag`, `SmartFolder`, `Trash`) or active Search!
        let is_virtual = !matches!(pane.source, PaneSource::Folder(fid) if fid != self.engine.trash_id)
            || (pane_idx == self.cur_tab().active_pane && !self.search_query.trim().is_empty());

        if is_virtual {
            let items = self.pane_items(pane_idx);
            let start = pane.scroll_row.min(items.len().saturating_sub(1));
            if items.is_empty() {
                let msg = if pane.source == PaneSource::Folder(self.engine.trash_id) {
                    "Trash is Empty"
                } else {
                    "No Files"
                };
                let mw = text.measure(FontKind::SansRegular, 13, msg);
                text.draw(fb, FontKind::SansRegular, 13, px + (cols_total_w - mw) / 2, py + ph / 2 - 8, msg, pal.ink_tertiary, 235);
            } else {
                for (ri, &cid) in items.iter().skip(start).take(max_r).enumerate() {
                    let Some(n) = self.engine.nodes.get(&cid) else { continue; };
                    let ry = py + 8 + (ri as i32) * 28;
                    let is_hl = pane.selected_ids.contains(&cid);
                    self.draw_miller_row(fb, text, atlas, atlas_ready, n, px, ry, cols_total_w - 8, is_hl, true, is_active, pal);
                }
                Self::draw_scrollbar(fb, px + cols_total_w - 7, py + 8, ph - 16, start, max_r, items.len(), pal);
            }
        } else {
            let active_folder = self.active_folder_id(pane_idx);
            let chain = self.engine.path_chain(active_folder);
            let num_cols = if cols_total_w >= 420 { 3 } else { 2 };
            let col_w = cols_total_w / num_cols;

            let mut col_folders: Vec<(NodeId, Option<NodeId>)> = Vec::new();
            let chain_len = chain.len();
            let start_idx = chain_len.saturating_sub(num_cols as usize);
            for i in start_idx..chain_len {
                let fid = chain[i].0;
                let next_sel = if i + 1 < chain_len {
                    Some(chain[i + 1].0)
                } else {
                    pane.primary_selected()
                };
                col_folders.push((fid, next_sel));
            }

            for (ci, (fid, hl_id)) in col_folders.iter().enumerate() {
                let cx = px + (ci as i32) * col_w;
                if ci > 0 {
                    fill_rect_alpha(fb, cx, py, 1, ph, pal.divider, pal.divider_alpha);
                }
                let is_leaf_col = ci + 1 == col_folders.len();
                let children = self.engine.children_sorted(*fid, pane.sort_col, pane.sort_asc);
                let start = if is_leaf_col { pane.scroll_row.min(children.len().saturating_sub(1)) } else { 0 };
                for (ri, &cid) in children.iter().skip(start).take(max_r).enumerate() {
                    let Some(n) = self.engine.nodes.get(&cid) else { continue; };
                    let ry = py + 8 + (ri as i32) * 28;
                    let is_hl = if is_leaf_col {
                        pane.selected_ids.contains(&cid)
                    } else {
                        *hl_id == Some(cid)
                    };
                    self.draw_miller_row(fb, text, atlas, atlas_ready, n, cx, ry, col_w - if is_leaf_col { 6 } else { 0 }, is_hl, is_leaf_col, is_active, pal);
                }
                if is_leaf_col {
                    Self::draw_scrollbar(fb, cx + col_w - 6, py + 8, ph - 16, start, max_r, children.len(), pal);
                }
            }
        }

        // Rightmost Live Preview & Quick Info Column (macOS Signature!)
        let prx = px + cols_total_w;
        fill_rect_alpha(fb, prx, py, 1, ph, pal.divider, pal.divider_alpha);
        let preview_id = pane
            .primary_selected()
            .or_else(|| self.pane_items(pane_idx).first().copied());
        if let Some(nid) = preview_id
            && let Some(node) = self.engine.nodes.get(&nid)
        {
            let thumb_sz = 92;
            let tx = prx + (preview_w - thumb_sz) / 2;
            let ty = py + 24;
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, tx, ty, thumb_sz, pal);

            let tr = self.tr();
            let short_name = Self::truncate_ellipsis(text, FontKind::SansSemiBold, 14, &node.name, preview_w - 24);
            let nw = text.measure(FontKind::SansSemiBold, 14, &short_name).min(preview_w - 24);
            text.draw_clipped(fb, FontKind::SansSemiBold, 14, prx + (preview_w - nw) / 2, ty + thumb_sz + 16, prx + preview_w - 12, &short_name, pal.ink_primary, 255);
            let sub = format!("{}  ·  {}", Self::kind_str_i18n(node.kind.label(), tr), node.format_size());
            let short_sub = Self::truncate_ellipsis(text, FontKind::SansRegular, 11, &sub, preview_w - 24);
            let sw = text.measure(FontKind::SansRegular, 11, &short_sub).min(preview_w - 24);
            text.draw_clipped(fb, FontKind::SansRegular, 11, prx + (preview_w - sw) / 2, ty + thumb_sz + 36, prx + preview_w - 12, &short_sub, pal.ink_secondary, 235);

            fill_rect_alpha(fb, prx + 18, ty + thumb_sz + 62, preview_w - 36, 1, pal.divider, pal.divider_alpha);
            let info_y = ty + thumb_sz + 74;
            let sz_str = node.format_size();
            let info = [
                (if tr { "Değiştirilme" } else { "Modified" }, node.modified_label.as_str()),
                (if tr { "Boyut" } else { "Size" }, sz_str.as_str()),
                (if tr { "Sürümler" } else { "Versions" }, if node.versions.is_empty() { if tr { "Güncel" } else { "Current" } } else if tr { "Anlık görüntüler" } else { "Snapshots ready" }),
            ];
            for (ii, (k, v)) in info.iter().enumerate() {
                let iy = info_y + (ii as i32) * 24;
                if iy + 20 > py + ph - 52 {
                    break;
                }
                text.draw(fb, FontKind::SansRegular, 11, prx + 18, iy, k, pal.ink_tertiary, 230);
                let vw = text.measure(FontKind::SansMedium, 11, v);
                text.draw_clipped(fb, FontKind::SansMedium, 11, (prx + preview_w - 18 - vw).max(prx + 86), iy, prx + preview_w - 16, v, pal.ink_secondary, 240);
            }
            let btn_hov = (prx + 20..=prx + preview_w - 20).contains(&self.mouse_x) && (py + ph - 44..=py + ph - 16).contains(&self.mouse_y);
            draw_neutral_btn_themed(fb, text, pal, prx + 20, py + ph - 44, preview_w - 40, 28, if tr { "Önizleme (Boşluk)" } else { "Preview (Space)" }, btn_hov);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_miller_row(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        n: &FileNode,
        cx: i32,
        ry: i32,
        col_w: i32,
        is_hl: bool,
        is_leaf_col: bool,
        is_active: bool,
        pal: &ThemePalette,
    ) {
        let hov = (cx + 6..=cx + col_w - 6).contains(&self.mouse_x) && (ry..=ry + 25).contains(&self.mouse_y);
        if is_hl {
            if is_leaf_col && is_active {
                fill_rounded_rect(fb, cx + 6, ry, col_w - 12, 25, 6.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(24));
                draw_rounded_border(fb, cx + 6, ry, col_w - 12, 25, 6.0, pal.accent, 145);
            } else {
                fill_rounded_rect(fb, cx + 6, ry, col_w - 12, 25, 6.0, pal.pill_bg, 220);
            }
        } else if hov {
            fill_rounded_rect(fb, cx + 6, ry, col_w - 12, 25, 6.0, pal.card_hover, 175);
        }
        if n.is_dir() {
            draw_icon_folder_sm(fb, cx + 14, ry + 6, 0x3B82F6, 245);
        } else if n.is_win_exe {
            if !self.blit_pe_rsrc_icon(fb, n, cx + 13, ry + 4, 17, pal) {
                draw_win_exe_icon(fb, cx + 13, ry + 4, 17, pal.accent, false);
            }
        } else if let Some(slot) = n.icon_slot {
            blit_squircle_icon(fb, cx + 13, ry + 4, 17, 4.0, atlas, slot, atlas_ready, 0xFFFFFF, 26);
        } else {
            self.draw_node_mini_icon(fb, n, cx + 13, ry + 4, 18, pal);
        }
        if is_leaf_col && self.renaming_node == Some(n.id) {
            let bw = (col_w - 46).max(60);
            *self.last_rename_box.borrow_mut() = Some((cx + 34, ry + 3, bw, 19));
            fill_rounded_rect(fb, cx + 34, ry + 3, bw, 19, 4.0, pal.card_bg, 254);
            draw_rounded_border(fb, cx + 34, ry + 3, bw, 19, 4.0, pal.accent, 240);
            let shown = format!("{}{}", self.rename_stem_buf, self.rename_ext);
            let stem_w = text.measure(FontKind::SansMedium, 11, &self.rename_stem_buf).min(bw - 8);
            if self.rename_select_all && !self.rename_stem_buf.is_empty() {
                fill_rounded_rect(fb, cx + 36, ry + 5, (stem_w + 4).min(bw - 4), 15, 2.5, pal.accent, if pal.is_light { 75 } else { 115 });
            }
            text.draw_clipped(fb, FontKind::SansMedium, 11, cx + 38, ry + 6, cx + 34 + bw - 4, &shown, pal.ink_primary, 255);
            if !self.rename_select_all && (self.ui_tick_ms / 500).is_multiple_of(2) {
                fill_rect_alpha(fb, (cx + 38 + stem_w).min(cx + 34 + bw - 4), ry + 6, 1, 13, pal.accent, 255);
            }
            return;
        }
        let right_pad = if n.is_dir() {
            22
        } else if n.tags != 0 {
            18 + self.tag_dots_width(n.tags)
        } else {
            12
        };
        let font = if is_hl { FontKind::SansSemiBold } else { FontKind::SansMedium };
        let short = Self::truncate_ellipsis(text, font, 12, &n.name, (col_w - 36 - right_pad).max(24));
        text.draw_clipped(
            fb,
            font,
            12,
            cx + 36,
            ry + 5,
            cx + col_w - right_pad,
            &short,
            if n.hidden { pal.ink_tertiary } else { pal.ink_primary },
            if n.hidden { 190 } else { 250 },
        );
        if n.is_dir() {
            draw_sym_chevron_right(fb, (cx + col_w - 14) as f32, (ry + 12) as f32, if is_hl { pal.ink_primary } else { pal.ink_tertiary }, 225);
        } else if n.tags != 0 {
            let tw = self.tag_dots_width(n.tags);
            self.draw_stacked_tags(fb, cx + col_w - 12 - tw, ry + 12, n.tags);
        }
    }

    /// **Gallery View (`Cmd+4`)**: High-res preview stage above + scrollable horizontal filmstrip below!
    #[allow(clippy::too_many_arguments)]
    fn draw_gallery_view(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        pal: &ThemePalette,
        is_active: bool,
    ) {
        let items = self.pane_items(pane_idx);
        let pane = &self.cur_tab().panes[pane_idx];
        if items.is_empty() {
            let msg = if pane.source == PaneSource::Folder(self.engine.trash_id) {
                "Trash is Empty"
            } else {
                "No Files"
            };
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, px + (pw - mw) / 2, py + ph / 2 - 8, msg, pal.ink_tertiary, 235);
            return;
        }
        let sel_id = pane.primary_selected().unwrap_or(items[0]);
        let strip_h = 92;
        let max_card_h = (ph - strip_h - 46).max(68);
        let card_h = max_card_h.min(280);

        // Top Stage: Large Crisp Preview Card (zero caption overlap with filmstrip!)
        if let Some(node) = self.engine.nodes.get(&sel_id) {
            let card_w = (pw - 48).min(540);
            let cx = px + (pw - card_w) / 2;
            let cy = py + 12;
            fill_rounded_rect(fb, cx, cy, card_w, card_h, 12.0, pal.card_bg, pal.card_alpha);
            draw_rounded_border(fb, cx, cy, card_w, card_h, 12.0, pal.card_border, pal.card_border_alpha);

            let th_sz = (card_h - 32).clamp(52, 152);
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, cx + (card_w - th_sz) / 2, cy + (card_h - th_sz) / 2, th_sz, pal);

            let cap_y = cy + card_h + 8;
            if self.renaming_node == Some(sel_id) {
                let shown = format!("{}{}", self.rename_stem_buf, self.rename_ext);
                let bw = (text.measure(FontKind::SansMedium, 12, &shown) + 24).clamp(140, 300);
                let bx = px + (pw - bw) / 2;
                *self.last_rename_box.borrow_mut() = Some((bx, cap_y - 2, bw, 22));
                fill_rounded_rect(fb, bx, cap_y - 2, bw, 22, 6.0, pal.card_bg, 254);
                draw_rounded_border(fb, bx, cap_y - 2, bw, 22, 6.0, pal.accent, 240);
                text.draw_clipped(fb, FontKind::SansMedium, 12, bx + 8, cap_y + 2, bx + bw - 8, &shown, pal.ink_primary, 255);
            } else {
                let meta = format!("{}  ·  {}  ·  {}", node.name, node.format_size(), node.modified_label);
                let short = Self::truncate_ellipsis(text, FontKind::SansMedium, 12, &meta, pw - 36);
                let mw = text.measure(FontKind::SansMedium, 12, &short).min(pw - 32);
                text.draw_clipped(fb, FontKind::SansMedium, 12, px + (pw - mw) / 2, cap_y, px + pw - 16, &short, pal.ink_primary, 248);
            }
        }

        // Bottom Scrollable Horizontal Filmstrip
        let sy = py + ph - strip_h;
        fill_rect_alpha(fb, px + 12, sy, pw - 24, 1, pal.divider, pal.divider_alpha);
        let tile_w = 78;
        let max_tiles = ((pw - 28) / (tile_w + 8)).max(1) as usize;
        let start = pane.scroll_row.min(items.len().saturating_sub(max_tiles));
        for (i, &nid) in items.iter().skip(start).take(max_tiles).enumerate() {
            let Some(node) = self.engine.nodes.get(&nid) else { continue; };
            let tx = px + 14 + (i as i32) * (tile_w + 8);
            let ty = sy + 10;
            let act = nid == sel_id;
            let hov = (tx..=tx + tile_w).contains(&self.mouse_x) && (ty..=ty + 72).contains(&self.mouse_y);
            let tile_fill = if act {
                if is_active { pal.accent_soft } else { pal.pill_bg }
            } else if hov {
                pal.card_hover
            } else {
                pal.card_bg
            };
            fill_rounded_rect(fb, tx, ty, tile_w, 72, 9.0, tile_fill, if act { pal.accent_soft_alpha.saturating_add(24) } else { pal.card_alpha });
            draw_rounded_border(fb, tx, ty, tile_w, 72, 9.0, if act && is_active { pal.accent } else { pal.card_border }, if act { 200 } else { pal.card_border_alpha });
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, tx + 17, ty + 8, 44, pal);
            let short = Self::truncate_ellipsis(text, FontKind::SansMedium, 10, &node.name, tile_w - 10);
            let lw = text.measure(FontKind::SansMedium, 10, &short).min(tile_w - 8);
            text.draw_clipped(fb, FontKind::SansMedium, 10, tx + (tile_w - lw) / 2, ty + 55, tx + tile_w - 4, &short, if act { pal.ink_primary } else { pal.ink_secondary }, 245);
        }
        // Subtle overflow chevron indicators on scrollable filmstrip
        if start > 0 {
            draw_sym_chevron_left(fb, (px + 7) as f32, (sy + 46) as f32, pal.ink_secondary, 220);
        }
        if start + max_tiles < items.len() {
            draw_sym_chevron_right(fb, (px + pw - 8) as f32, (sy + 46) as f32, pal.ink_secondary, 220);
        }
    }

    /// Draws rich Tri-Mode miniature thumbnails (images w/ rotation, PDF page, code snippet, font `Aa`, audio waves, disc, tactile zipper archive, folder).
    #[allow(clippy::too_many_arguments)]
    fn draw_node_thumbnail(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        node: &FileNode,
        x: i32,
        y: i32,
        sz: i32,
        pal: &ThemePalette,
    ) {
        let r = (sz as f32 * 0.16).clamp(5.0, 14.0);
        let sheet_bg = if pal.is_light { 0xFFFFFF } else { pal.card_bg };
        let sheet_rim = pal.card_border;
        let sheet_rim_a = if pal.is_light { 185 } else { pal.card_border_alpha.max(36) };
        match node.kind {
            FileKind::Folder => {
                draw_folder_icon_scaled(fb, x, y, sz, false);
            }
            FileKind::App => {
                if node.is_win_exe {
                    if !self.blit_pe_rsrc_icon(fb, node, x, y, sz, pal) {
                        draw_win_exe_icon(fb, x, y, sz, pal.accent, false);
                    }
                } else {
                    let slot = node.icon_slot.unwrap_or(1);
                    blit_squircle_icon(fb, x, y, sz, (sz as f32) * 0.22, atlas, slot, atlas_ready, 0xFFFFFF, 34);
                }
            }
            FileKind::Image => {
                draw_image_artwork(fb, &node.name, node.image_accent, node.image_rotation_deg, x, y, sz, sz, r);
            }
            FileKind::Pdf => {
                fill_rounded_rect(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, sheet_bg, 252);
                draw_rounded_border(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, sheet_rim, sheet_rim_a);
                fill_rounded_rect(fb, x + sz / 5, y + sz / 5, (sz * 6) / 10, (sz / 6).max(6), 2.5, CRIMSON, 225);
                for li in 0..3 {
                    fill_rect_alpha(fb, x + sz / 5, y + (sz * 48) / 100 + li * (sz / 8).max(5), (sz * 5) / 10, 2, pal.ink_tertiary, 190);
                }
            }
            FileKind::Code => {
                let code_bg = if pal.is_light { 0x1E293B } else { 0x141925 };
                fill_rounded_rect(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, code_bg, 252);
                draw_rounded_border(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, sheet_rim, sheet_rim_a);
                let lines = [(0x38BDF8, 45), (0x34D399, 55), (0xE2E8F0, 38), (0xC084FC, 48)];
                for (li, (c, pct)) in lines.iter().enumerate() {
                    fill_rect_alpha(fb, x + sz / 5, y + sz / 4 + (li as i32) * (sz / 7).max(5), (sz * pct) / 100, 2, *c, 235);
                }
            }
            FileKind::Font => {
                fill_rounded_rect(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, sheet_bg, 252);
                draw_rounded_border(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, sheet_rim, sheet_rim_a);
                let fsz = (sz / 3).clamp(12, 26) as u16;
                let aw = text.measure(FontKind::SansSemiBold, fsz, "Aa");
                text.draw(fb, FontKind::SansSemiBold, fsz, x + (sz - aw) / 2, y + (sz - fsz as i32) / 2, "Aa", pal.ink_primary, 248);
            }
            FileKind::Audio => {
                fill_rounded_rect(fb, x, y, sz, sz, r, sheet_bg, 252);
                draw_rounded_border(fb, x, y, sz, sz, r, sheet_rim, sheet_rim_a);
                let heights = [30, 62, 85, 50, 72, 36];
                let bw = (sz / 12).max(2);
                let gap = (sz / 9).max(4);
                let start_x = x + (sz - gap * 5 - bw) / 2;
                for (bi, &hp) in heights.iter().enumerate() {
                    let bh = ((sz * hp) / 160).max(4);
                    fill_rounded_rect(fb, start_x + (bi as i32) * gap, y + (sz - bh) / 2, bw, bh, 1.5, pal.accent, 235);
                }
            }
            FileKind::DiskImage => {
                let disc_bg = if pal.is_light { 0xE2E8F0 } else { 0x262B38 };
                fill_rounded_rect(fb, x + 2, y + 2, sz - 4, sz - 4, (sz as f32) * 0.5, disc_bg, 250);
                draw_rounded_border(fb, x + 2, y + 2, sz - 4, sz - 4, (sz as f32) * 0.5, sheet_rim, sheet_rim_a);
                let ir = (sz / 3).max(10);
                fill_rounded_rect(fb, x + (sz - ir) / 2, y + (sz - ir) / 2, ir, ir, (ir as f32) * 0.5, pal.window_bg, 240);
                draw_rounded_border(fb, x + (sz - ir) / 2, y + (sz - ir) / 2, ir, ir, (ir as f32) * 0.5, pal.ink_tertiary, 195);
            }
            FileKind::Archive => {
                // Sculpted tactile archive box with metallic zipper seam + pull tab + amber badge!
                let ax = x + sz / 10;
                let aw = (sz * 8) / 10;
                fill_rounded_rect(fb, ax, y, aw, sz, r * 0.72, sheet_bg, 252);
                draw_rounded_border(fb, ax, y, aw, sz, r * 0.72, sheet_rim, sheet_rim_a);
                let band_h = (sz / 5).max(8);
                fill_rounded_rect(fb, ax + 4, y + sz - band_h - 4, aw - 8, band_h, 3.0, pal.status_amber, if pal.is_light { 210 } else { 195 });
                let zx = x + sz / 2;
                let teeth_end = y + sz - band_h - 10;
                fill_rect_alpha(fb, zx - 1, y + 5, 2, (teeth_end - (y + 5)).max(4), pal.divider, 190);
                let step = (sz / 10).max(4);
                let mut ty = y + 6;
                let mut left = true;
                while ty < teeth_end - 4 {
                    fill_rect_alpha(fb, if left { zx - 4 } else { zx + 1 }, ty, 3, 2, pal.ink_secondary, 225);
                    left = !left;
                    ty += step;
                }
                // Metallic zipper slider pull tab
                fill_rounded_rect(fb, zx - 4, (teeth_end - 4).max(y + 10), 8, 9, 2.5, pal.ink_secondary, 240);
                fill_rounded_rect(fb, zx - 2, (teeth_end - 1).max(y + 13), 4, 3, 1.0, sheet_bg, 240);
            }
            FileKind::Binary if node.is_win_exe => {
                if !self.blit_pe_rsrc_icon(fb, node, x, y, sz, pal) {
                    draw_win_exe_icon(fb, x, y, sz, pal.accent, false);
                }
            }
            _ => {
                draw_file_icon_scaled_themed(fb, x, y, sz, pal.accent, pal.is_light);
            }
        }
    }

    /// Compact `18–20px` per-file-type mini icon for `List` and `Miller Columns` views.
    fn draw_node_mini_icon(&self, fb: &mut [u8], node: &FileNode, x: i32, y: i32, sz: i32, pal: &ThemePalette) {
        let bg = if pal.is_light { 0xFFFFFF } else { pal.card_bg };
        let rim = pal.card_border;
        let rim_a = if pal.is_light { 175 } else { pal.card_border_alpha.max(32) };
        match node.kind {
            FileKind::Image => {
                draw_image_artwork(fb, &node.name, node.image_accent, node.image_rotation_deg, x, y, sz, sz, 4.0);
            }
            FileKind::Pdf => {
                fill_rounded_rect(fb, x + 2, y, sz - 4, sz, 3.0, bg, 250);
                draw_rounded_border(fb, x + 2, y, sz - 4, sz, 3.0, rim, rim_a);
                fill_rect_alpha(fb, x + 4, y + 4, sz - 8, 3, CRIMSON, 225);
                fill_rect_alpha(fb, x + 4, y + 10, sz - 9, 2, pal.ink_tertiary, 185);
                fill_rect_alpha(fb, x + 4, y + 14, sz - 11, 2, pal.ink_tertiary, 150);
            }
            FileKind::Code => {
                fill_rounded_rect(fb, x + 1, y, sz - 2, sz, 3.5, 0x161E2E, 250);
                draw_rounded_border(fb, x + 1, y, sz - 2, sz, 3.5, rim, rim_a);
                fill_rect_alpha(fb, x + 4, y + 5, 7, 2, 0x38BDF8, 240);
                fill_rect_alpha(fb, x + 4, y + 9, 10, 2, 0x34D399, 235);
                fill_rect_alpha(fb, x + 4, y + 13, 8, 2, 0xC084FC, 230);
            }
            FileKind::Archive => {
                fill_rounded_rect(fb, x + 2, y, sz - 4, sz, 3.0, bg, 250);
                draw_rounded_border(fb, x + 2, y, sz - 4, sz, 3.0, rim, rim_a);
                fill_rect_alpha(fb, x + sz / 2 - 1, y + 3, 2, sz - 8, pal.ink_secondary, 220);
                fill_rect_alpha(fb, x + 4, y + sz - 5, sz - 8, 3, pal.status_amber, 235);
            }
            FileKind::Audio => {
                fill_rounded_rect(fb, x, y, sz, sz, 4.0, bg, 250);
                draw_rounded_border(fb, x, y, sz, sz, 4.0, rim, rim_a);
                for (i, h) in [5, 11, 8, 12, 6].iter().enumerate() {
                    fill_rect_alpha(fb, x + 3 + (i as i32) * 3, y + (sz - h) / 2, 2, *h, pal.accent, 240);
                }
            }
            FileKind::DiskImage => {
                fill_rounded_rect(fb, x + 1, y + 1, sz - 2, sz - 2, (sz as f32) * 0.5, bg, 248);
                draw_rounded_border(fb, x + 1, y + 1, sz - 2, sz - 2, (sz as f32) * 0.5, rim, rim_a);
                fill_aa_circle(fb, (x + sz / 2) as f32, (y + sz / 2) as f32, 2.5, pal.window_bg, 250);
            }
            FileKind::Font => {
                fill_rounded_rect(fb, x + 1, y, sz - 2, sz, 3.5, bg, 250);
                draw_rounded_border(fb, x + 1, y, sz - 2, sz, 3.5, rim, rim_a);
                fill_rect_alpha(fb, x + 5, y + 5, sz - 10, 2, pal.ink_primary, 225);
                fill_rect_alpha(fb, x + sz / 2 - 1, y + 7, 2, sz - 11, pal.ink_primary, 225);
            }
            _ => {
                draw_icon_file_sm(fb, x + 2, y + 2, pal.ink_secondary, 235);
            }
        }
    }

    fn tag_dots_width(&self, tags: u8) -> i32 {
        let c = tags.count_ones() as i32;
        if c == 0 { 0 } else { 10 + (c.min(3) - 1) * 5 + 4 }
    }

    fn draw_stacked_tags(&self, fb: &mut [u8], x: i32, cy: i32, tags: u8) {
        if tags == 0 {
            return;
        }
        let mut drawn = 0i32;
        for (ti, &col) in TAG_COLORS.iter().enumerate() {
            if (tags & (1u8 << ti)) != 0 && drawn < 3 {
                fill_aa_circle(fb, (x + 4 + drawn * 5) as f32, cy as f32, 3.6, col, 248);
                drawn += 1;
            }
        }
    }

    fn draw_path_bar(&self, fb: &mut [u8], text: &mut TextEngine, mx: i32, py: i32, mw: i32, pal: &ThemePalette) {
        fill_rect_alpha(fb, mx, py, mw, PATHBAR_H, pal.sidebar_bg, if pal.is_light { 195 } else { 200 });
        fill_rect_alpha(fb, mx, py, mw, 1, pal.divider, pal.divider_alpha);
        let tab = self.cur_tab();
        let pane = tab.active();

        // Right Status (`X items · real free space`) + Continuous Icon Size Slider in Icon View
        let tr = self.tr();
        let count = self.pane_items(tab.active_pane).len();
        let sel_n = pane.selected_ids.len();
        let free_str = format_bytes_human(self.active_free_bytes(tab.active_pane));
        let status = if sel_n > 0 {
            if tr {
                format!("{sel_n} / {count} seçili  ·  {free_str} boş")
            } else {
                format!("{sel_n} of {count} selected  ·  {free_str} available")
            }
        } else if tr {
            format!("{count} öğe  ·  {free_str} boş")
        } else {
            format!("{count} item{}  ·  {free_str} available", if count == 1 { "" } else { "s" })
        };
        let sw = text.measure(FontKind::SansRegular, 11, &status);
        let right_pad = if tab.view_mode == FilesViewMode::Icons { 102 } else { 14 };
        let status_x = mx + mw - sw - right_pad;

        // Left Interactive Breadcrumbs with cached exact hit rects (ZERO click drift + ZERO collision with status!)
        let mut crumbs = self.path_crumbs.borrow_mut();
        crumbs.clear();
        let mut cx = mx + 12;
        let max_x = (status_x - 16).max(mx + 64);
        match pane.source {
            PaneSource::Folder(fid) => {
                let chain = self.engine.path_chain(fid);
                for (i, (cid, name)) in chain.iter().enumerate() {
                    if i > 0 {
                        if cx + 11 > max_x {
                            break;
                        }
                        text.draw(fb, FontKind::SansRegular, 10, cx, py + 7, "›", pal.ink_tertiary, 220);
                        cx += 11;
                    }
                    let is_last = i + 1 == chain.len();
                    let loc_name = self.folder_name_i18n(*cid, name, tr);
                    let nw = text.measure(if is_last { FontKind::SansMedium } else { FontKind::SansRegular }, 11, loc_name);
                    if cx + nw > max_x {
                        let short = Self::truncate_ellipsis(text, FontKind::SansMedium, 11, loc_name, (max_x - cx).max(20));
                        let short_w = text.measure(FontKind::SansMedium, 11, &short);
                        text.draw_clipped(fb, FontKind::SansMedium, 11, cx, py + 6, max_x, &short, if is_last { pal.ink_primary } else { pal.ink_secondary }, 240);
                        crumbs.push((cx - mx, cx - mx + short_w, *cid));
                        break;
                    }
                    let hov = !is_last && (cx - 3..=cx + nw + 3).contains(&self.mouse_x) && (py..=py + PATHBAR_H).contains(&self.mouse_y);
                    if hov {
                        fill_rounded_rect(fb, cx - 4, py + 4, nw + 8, 18, 5.0, pal.card_hover, 220);
                    }
                    text.draw(
                        fb,
                        if is_last { FontKind::SansMedium } else { FontKind::SansRegular },
                        11,
                        cx,
                        py + 6,
                        loc_name,
                        if is_last || hov { pal.ink_primary } else { pal.ink_secondary },
                        if is_last { 250 } else { 230 },
                    );
                    crumbs.push((cx - mx, cx - mx + nw, *cid));
                    cx += nw + 6;
                }
            }
            _ => {
                let lbl = self.source_title(&pane.source);
                text.draw_clipped(fb, FontKind::SansMedium, 11, cx, py + 6, max_x, &lbl, pal.ink_secondary, 235);
            }
        }
        drop(crumbs);

        text.draw(fb, FontKind::SansRegular, 11, status_x, py + 6, &status, pal.ink_tertiary, 235);

        if tab.view_mode == FilesViewMode::Icons {
            let sx = mx + mw - 84;
            let track_w = 68;
            fill_rounded_rect(fb, sx, py + 11, track_w, 4, 2.0, pal.control_track, 255);
            let frac = ((pane.icon_px - 48).clamp(0, 48) * track_w) / 48;
            if frac > 0 {
                fill_rounded_rect(fb, sx, py + 11, frac.max(4), 4, 2.0, pal.accent, 240);
            }
            let kx = (sx + frac).clamp(sx + 4, sx + track_w - 4) as f32;
            fill_aa_circle(fb, kx, (py + 13) as f32, 6.2, if pal.is_light { 0xFFFFFF } else { pal.ink_primary }, 255);
            draw_rounded_border(fb, (kx - 6.0) as i32, py + 7, 12, 12, 6.0, pal.card_border, pal.card_border_alpha.max(120));
        }
    }

    fn draw_transfers_popover(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        px: i32,
        py: i32,
        pal: &ThemePalette,
    ) {
        let pw = 282;
        let ph = 128;
        draw_soft_shadow(fb, px, py, pw, ph, 12.0);
        fill_vibrancy_glass(fb, blur, px, py, pw, ph, 12.0, pal.window_bg, 246, pal.border, pal.border_alpha);
        text.draw(fb, FontKind::SansSemiBold, 12, px + 14, py + 12, "File Transfers", pal.ink_primary, 252);
        if let Some(job) = self.engine.jobs.iter().rev().find(|j| !j.cancelled) {
            text.draw_clipped(fb, FontKind::SansMedium, 12, px + 14, py + 36, px + pw - 14, &job.label, pal.ink_primary, 245);
            let pct = job.progress_pct();
            let meta = if job.done {
                "Completed".to_string()
            } else if job.paused {
                format!("Paused · {pct}%")
            } else {
                format!("{} MB/s  ·  {}s remaining", job.speed_mbs, job.eta_secs())
            };
            text.draw(fb, FontKind::SansRegular, 11, px + 14, py + 54, &meta, pal.ink_secondary, 230);
            fill_rounded_rect(fb, px + 14, py + 76, pw - 28, 4, 2.0, pal.control_track, 255);
            fill_rounded_rect(fb, px + 14, py + 76, ((pw - 28) * pct as i32) / 100, 4, 2.0, pal.accent, 250);
            let p_hov = (px + 14..=px + 96).contains(&self.mouse_x) && (py + 92..=py + 116).contains(&self.mouse_y);
            let c_hov = (px + 104..=px + 186).contains(&self.mouse_x) && (py + 92..=py + 116).contains(&self.mouse_y);
            draw_neutral_btn_themed(fb, text, pal, px + 14, py + 92, 82, 24, if job.paused { "Resume" } else { "Pause" }, p_hov);
            draw_neutral_btn_themed(fb, text, pal, px + 104, py + 92, 82, 24, "Cancel", c_hov);
        } else {
            text.draw(fb, FontKind::SansRegular, 12, px + 14, py + 52, "No active transfers", pal.ink_secondary, 230);
        }
    }

    fn draw_history_popover(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        px: i32,
        py: i32,
        pal: &ThemePalette,
    ) {
        let back = &self.cur_tab().active().back_stack;
        let rows = back.len().clamp(1, 5);
        let pw = 190;
        let ph = 14 + (rows as i32) * 26;
        draw_soft_shadow(fb, px, py, pw, ph, 10.0);
        fill_vibrancy_glass(fb, blur, px, py, pw, ph, 10.0, pal.window_bg, 246, pal.border, pal.border_alpha);
        if back.is_empty() {
            text.draw(fb, FontKind::SansRegular, 11, px + 12, py + 12, "No history", pal.ink_secondary, 225);
        } else {
            for (i, src) in back.iter().rev().take(5).enumerate() {
                let ry = py + 7 + (i as i32) * 26;
                let hov = (px + 6..=px + pw - 6).contains(&self.mouse_x) && (ry..=ry + 24).contains(&self.mouse_y);
                if hov {
                    fill_rounded_rect(fb, px + 6, ry, pw - 12, 24, 6.0, pal.accent, 236);
                }
                let lbl = self.source_title(src);
                text.draw_clipped(
                    fb,
                    FontKind::SansMedium,
                    12,
                    px + 12,
                    ry + 5,
                    px + pw - 12,
                    &lbl,
                    if hov { pal.ink_on_accent } else { pal.ink_primary },
                    248,
                );
            }
        }
    }

    fn draw_context_menu(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
    ) {
        let mx = self.ctx_menu.x;
        let my = self.ctx_menu.y;
        let mw = 224;
        let is_item = self.ctx_menu.target_node.is_some();
        let mh = if is_item { 390 } else { 250 };

        draw_soft_shadow(fb, mx, my, mw, mh, 12.0);
        fill_vibrancy_glass(fb, blur, mx, my, mw, mh, 12.0, pal.window_bg, 246, pal.border, pal.border_alpha);

        let rmy = self.mouse_y - my;
        let in_x = (mx + 6..=mx + mw - 6).contains(&self.mouse_x);

        let draw_row = |fb: &mut [u8], text: &mut TextEngine, ry: i32, lbl: &str, right: &str, col: u32, hov: bool| {
            if hov {
                fill_rounded_rect(fb, mx + 6, my + ry, mw - 12, 24, 6.0, pal.accent, 238);
            }
            text.draw(fb, FontKind::SansMedium, 12, mx + 14, my + ry + 5, lbl, if hov { pal.ink_on_accent } else { col }, 252);
            if !right.is_empty() {
                let rw = text.measure(FontKind::SansRegular, 10, right);
                text.draw(fb, FontKind::SansRegular, 10, mx + mw - rw - 12, my + ry + 6, right, if hov { pal.ink_on_accent } else { pal.ink_tertiary }, 230);
            }
        };

        let tr = self.tr();
        if let Some(nid) = self.ctx_menu.target_node {
            let in_trash = self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id);
            let multi_n = self.cur_tab().active().selected_ids.len();
            let rename_lbl = if multi_n >= 2 {
                if tr { format!("{multi_n} Öğeyi Adlandır...") } else { format!("Rename {multi_n} Items...") }
            } else if tr {
                "Yeniden Adlandır".into()
            } else {
                "Rename".into()
            };

            // Safe macOS/Windows ordering: Open & Preview first, Copy/Cut/Export/Rename in middle, Trash isolated at bottom!
            draw_row(fb, text, 8, if tr { "Aç" } else { "Open" }, "Enter", pal.ink_primary, in_x && (8..=32).contains(&rmy));
            draw_row(fb, text, 34, if tr { "Önizleme" } else { "Preview" }, if tr { "Boşluk" } else { "Space" }, pal.ink_primary, in_x && (34..=58).contains(&rmy));
            fill_rect_alpha(fb, mx + 12, my + 62, mw - 24, 1, pal.divider, pal.divider_alpha);
            draw_row(fb, text, 66, if tr { "Kopyala" } else { "Copy" }, "Ctrl+C", pal.ink_primary, in_x && (66..=90).contains(&rmy));
            draw_row(fb, text, 92, if tr { "Kes" } else { "Cut" }, "Ctrl+X", pal.ink_primary, in_x && (92..=116).contains(&rmy));
            draw_row(fb, text, 118, if tr { "Bilgisayara İndir" } else { "Export to Host PC" }, "", pal.ink_primary, in_x && (118..=142).contains(&rmy));
            fill_rect_alpha(fb, mx + 12, my + 146, mw - 24, 1, pal.divider, pal.divider_alpha);
            draw_row(fb, text, 150, if tr { "Bilgi Ver" } else { "Get Info" }, "", pal.ink_primary, in_x && (150..=174).contains(&rmy));
            draw_row(fb, text, 176, &rename_lbl, "F2", pal.ink_primary, in_x && (176..=200).contains(&rmy));
            draw_row(fb, text, 202, if tr { "Sıkıştır" } else { "Compress" }, "", pal.ink_primary, in_x && (202..=226).contains(&rmy));
            draw_row(fb, text, 228, if tr { "Çoğalt" } else { "Duplicate" }, "", pal.ink_primary, in_x && (228..=252).contains(&rmy));
            draw_row(fb, text, 254, if tr { "Hızlı Eylemler" } else { "Quick Actions" }, "›", pal.ink_primary, (in_x && (254..=278).contains(&rmy)) || self.ctx_menu.quick_actions_open);
            draw_row(fb, text, 280, if tr { "Önceki Sürümler..." } else { "Previous Versions..." }, "", pal.ink_primary, in_x && (280..=304).contains(&rmy));
            fill_rect_alpha(fb, mx + 12, my + 308, mw - 24, 1, pal.divider, pal.divider_alpha);
            draw_row(
                fb,
                text,
                312,
                if in_trash {
                    if tr { "Geri Koy" } else { "Put Back" }
                } else if tr {
                    "Çöp Kutusuna Taşı"
                } else {
                    "Move to Trash"
                },
                "Del",
                if in_trash { pal.ink_primary } else { pal.status_red },
                in_x && (312..=336).contains(&rmy),
            );
            fill_rect_alpha(fb, mx + 12, my + 340, mw - 24, 1, pal.divider, pal.divider_alpha);

            // Bottom 7 Pastel Tag Dots with hover tag label!
            let mut hov_tag: Option<&str> = None;
            let ty = my + 372;
            if (ty - 10..=ty + 10).contains(&self.mouse_y) {
                for ti in 0..TAG_NAMES.len() {
                    let tx = mx + 24 + (ti as i32) * 28;
                    if (tx - 11..=tx + 11).contains(&self.mouse_x) {
                        hov_tag = Some(Self::tag_name_i18n(ti, tr));
                        break;
                    }
                }
            }
            text.draw(fb, FontKind::SansSemiBold, 10, mx + 14, my + 346, if tr { "Etiketler" } else { "Tags" }, pal.ink_tertiary, 230);
            if let Some(tn) = hov_tag {
                let tw = text.measure(FontKind::SansMedium, 10, tn);
                text.draw(fb, FontKind::SansMedium, 10, mx + mw - 14 - tw, my + 346, tn, pal.accent, 240);
            }
            let node_tags = self.engine.nodes.get(&nid).map(|n| n.tags).unwrap_or(0);
            for (ti, &col) in TAG_COLORS.iter().enumerate() {
                let tx = mx + 24 + (ti as i32) * 28;
                let has = (node_tags & (1u8 << ti)) != 0;
                let hov = (tx - 11..=tx + 11).contains(&self.mouse_x) && (ty - 10..=ty + 10).contains(&self.mouse_y);
                if has || hov {
                    draw_rounded_border(fb, tx - 8, ty - 8, 16, 16, 8.0, if has { pal.ink_primary } else { pal.accent }, 235);
                }
                fill_aa_circle(fb, tx as f32, ty as f32, 5.5, col, 250);
            }

            // Context-Aware `Quick Actions ›` Submenu (clamped cleanly above Dock!)
            if self.ctx_menu.quick_actions_open {
                let actions = self.quick_action_items(nid);
                let sw = 188;
                let sh = 12 + (actions.len() as i32) * 26;
                let sx = if mx + mw + sw + 8 < crate::gfx::view_w() as i32 { mx + mw + 4 } else { mx - sw - 4 };
                let sy = (my + 248).clamp(36, crate::gfx::view_h() as i32 - sh - 86);
                draw_soft_shadow(fb, sx, sy, sw, sh, 10.0);
                fill_vibrancy_glass(fb, blur, sx, sy, sw, sh, 10.0, pal.window_bg, 248, pal.border, pal.border_alpha);
                let s_in_x = (sx + 6..=sx + sw - 6).contains(&self.mouse_x);
                for (ai, albl) in actions.iter().enumerate() {
                    let ary = 6 + (ai as i32) * 26;
                    let hov = s_in_x && (sy + ary..=sy + ary + 24).contains(&self.mouse_y);
                    if hov {
                        fill_rounded_rect(fb, sx + 6, sy + ary, sw - 12, 24, 6.0, pal.accent, 238);
                    }
                    text.draw(fb, FontKind::SansMedium, 12, sx + 14, sy + ary + 5, albl, if hov { pal.ink_on_accent } else { pal.ink_primary }, 252);
                }
            }
        } else {
            // Empty canvas context menu
            let in_trash = self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id);
            draw_row(fb, text, 8, if tr { "Yeni Klasör" } else { "New Folder" }, "", pal.ink_primary, in_x && (8..=32).contains(&rmy));
            draw_row(fb, text, 34, if tr { "Yeni Dosya" } else { "New File" }, "", pal.ink_primary, in_x && (34..=58).contains(&rmy));
            let paste_lbl = if self.clipboard_ids.is_empty() {
                if tr { "Yapıştır" } else { "Paste" }.to_string()
            } else if self.clipboard_cut {
                if tr { format!("Buraya Taşı ({})", self.clipboard_ids.len()) } else { format!("Move {} Item(s) Here", self.clipboard_ids.len()) }
            } else if tr {
                format!("Yapıştır ({})", self.clipboard_ids.len())
            } else {
                format!("Paste {} Item(s)", self.clipboard_ids.len())
            };
            draw_row(
                fb,
                text,
                60,
                &paste_lbl,
                "Ctrl+V",
                if self.clipboard_ids.is_empty() { pal.ink_tertiary } else { pal.ink_primary },
                !self.clipboard_ids.is_empty() && in_x && (60..=84).contains(&rmy),
            );
            fill_rect_alpha(fb, mx + 12, my + 88, mw - 24, 1, pal.divider, pal.divider_alpha);
            let sort_lbl = match self.cur_tab().active().sort_col {
                SortColumn::Name => if tr { "Sırala: Ad" } else { "Sort: Name" },
                SortColumn::Size => if tr { "Sırala: Boyut" } else { "Sort: Size" },
                SortColumn::DateModified => if tr { "Sırala: Tarih" } else { "Sort: Date" },
                SortColumn::Kind => if tr { "Sırala: Tür" } else { "Sort: Kind" },
            };
            draw_row(fb, text, 92, sort_lbl, "↻", pal.ink_primary, in_x && (92..=116).contains(&rmy));
            let dual_lbl = if self.cur_tab().dual_pane {
                if tr { "Tek Bölme" } else { "Single Pane" }
            } else if tr {
                "Çift Bölme"
            } else {
                "Dual Pane"
            };
            draw_row(fb, text, 118, dual_lbl, "Cmd+D", pal.ink_primary, in_x && (118..=142).contains(&rmy));
            draw_row(fb, text, 144, if tr { "Yeni Sekme" } else { "New Tab" }, "Cmd+T", pal.ink_primary, in_x && (144..=168).contains(&rmy));
            draw_row(fb, text, 170, if tr { "Klasörde Terminal Aç" } else { "New Terminal at Folder" }, "", pal.ink_primary, in_x && (170..=194).contains(&rmy));
            let hid_lbl = if self.engine.show_hidden {
                if tr { "Gizli Dosyaları Gizle" } else { "Hide Hidden Files" }
            } else if tr {
                "Gizli Dosyaları Göster"
            } else {
                "Show Hidden Files"
            };
            draw_row(fb, text, 196, hid_lbl, "", pal.ink_primary, in_x && (196..=220).contains(&rmy));
            if in_trash {
                draw_row(fb, text, 222, if tr { "Çöp Kutusunu Boşalt" } else { "Empty Trash" }, "", pal.status_red, in_x && (222..=244).contains(&rmy));
            } else {
                draw_row(fb, text, 222, if tr { "Sunucuya Bağlan..." } else { "Connect to Server..." }, "Cmd+K", pal.ink_primary, in_x && (222..=244).contains(&rmy));
            }
        }
    }

    pub fn quick_action_items(&self, nid: NodeId) -> Vec<&'static str> {
        let multi = self.cur_tab().active().selected_ids.len() >= 2;
        if multi {
            return vec!["Create PDF", "Copy Path"];
        }
        if self.remote_node_map.contains_key(&nid) {
            return if self.engine.nodes.get(&nid).is_some_and(|n| n.is_dir()) {
                vec!["Open in Terminal", "Open in Code", "Copy Path"]
            } else {
                vec!["Open in Code", "Open in Terminal", "Copy Path"]
            };
        }
        match self.engine.nodes.get(&nid).map(|n| n.kind) {
            Some(FileKind::Image) => vec![
                "Rotate Left",
                "Convert to WebP",
                "Convert to PNG",
                "Optimize File Size",
                "Set Desktop Picture",
            ],
            Some(FileKind::Folder) => vec!["New Terminal at Folder", "Open in Code", "Copy Path"],
            _ => vec!["Optimize File Size", "Create PDF", "Copy Path"],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_wrapped_lines(
        fb: &mut [u8],
        text: &mut TextEngine,
        bx: i32,
        mut cy: i32,
        bw: i32,
        max_y: i32,
        raw: &str,
        pal: &ThemePalette,
    ) {
        let max_w = (bw - 44).max(120);
        for (li, line) in raw.lines().enumerate() {
            if cy + 20 > max_y {
                break;
            }
            if line.trim().is_empty() {
                cy += 10;
                continue;
            }
            let (font, fsz, col, line_step) = if li == 0 {
                (FontKind::SansSemiBold, 15, pal.ink_primary, 26)
            } else {
                (FontKind::SansRegular, 13, pal.ink_secondary, 21)
            };
            let mut buf = String::new();
            for word in line.split_whitespace() {
                let cand = if buf.is_empty() { word.to_string() } else { format!("{buf} {word}") };
                if text.measure(font, fsz, &cand) > max_w && !buf.is_empty() {
                    if cy + line_step > max_y {
                        break;
                    }
                    text.draw_clipped(fb, font, fsz, bx + 22, cy, bx + bw - 22, &buf, col, 248);
                    cy += line_step;
                    buf = word.to_string();
                } else {
                    buf = cand;
                }
            }
            if !buf.is_empty() && cy + 16 <= max_y {
                text.draw_clipped(fb, font, fsz, bx + 22, cy, bx + bw - 22, &buf, col, 248);
                cy += line_step;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_overlay(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        ov: &FilesOverlay,
        preview_anim: f32,
        pal: &ThemePalette,
    ) {
        let acc = pal.accent;
        let acc_hi = pal.accent_hi;
        let p_fg = pal.ink_on_accent;
        let scrim_col = if pal.is_light { 0x0F172A } else { 0x030712 };
        let scrim_a: u8 = if pal.is_light { 58 } else { 108 };

        match ov {
            FilesOverlay::SpacePreview { node_id, zoom_pct, pdf_page, audio_playing, audio_pct } => {
                let Some(node) = self.engine.nodes.get(node_id) else {
                    return;
                };
                let t = preview_anim.clamp(0.02, 1.0);
                let inv = 1.0 - t;
                let ease = (1.0 - inv * inv * inv)
                    + 0.028 * (t * std::f32::consts::PI).sin() * (1.0 - t * 0.4);
                let sc = (0.76 + 0.24 * ease).clamp(0.76, 1.022);
                let pw = ((580.0 * sc).round() as i32).max(260);
                let ph = ((400.0 * sc).round() as i32).max(180);
                let px = 640 - pw / 2;
                let py = 348 - ph / 2 + ((1.0 - ease.min(1.0)) * 22.0).round() as i32;
                let dim_a = (t * (scrim_a as f32)).round().clamp(0.0, 128.0) as u8;
                let glass_a = (t * 248.0).round().clamp(16.0, 248.0) as u8;

                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, dim_a);
                draw_soft_shadow(fb, px, py, pw, ph, 16.0);
                fill_vibrancy_glass(fb, blur, px, py, pw, ph, 16.0, pal.window_bg, glass_a, pal.border, pal.border_alpha);
                if t < 0.22 {
                    return;
                }

                // Slim Header: Crisp Close `×` left + Filename + `Open in Preview` top-right
                let close_cx = (px + 22) as f32;
                let close_cy = (py + 22) as f32;
                let close_hov = (px + 12..=px + 32).contains(&self.mouse_x) && (py + 12..=py + 32).contains(&self.mouse_y);
                fill_aa_circle(fb, close_cx, close_cy, 9.0, if close_hov { pal.card_hover } else { pal.pill_bg }, glass_a);
                draw_aa_line(fb, close_cx - 3.0, close_cy - 3.0, close_cx + 3.0, close_cy + 3.0, 0.9, pal.ink_primary, glass_a);
                draw_aa_line(fb, close_cx + 3.0, close_cy - 3.0, close_cx - 3.0, close_cy + 3.0, 0.9, pal.ink_primary, glass_a);
                text.draw_clipped(fb, FontKind::SansSemiBold, 14, px + 38, py + 14, px + pw - 154, &node.name, pal.ink_primary, glass_a);
                draw_pill_btn(
                    fb,
                    text,
                    px + pw - 138,
                    py + 9,
                    124,
                    26,
                    if self.tr() { "Önizlemede Aç" } else { "Open in Preview" },
                    acc,
                    p_fg,
                    None,
                );
                fill_rect_alpha(fb, px + 1, py + 44, pw - 2, 1, pal.divider, pal.divider_alpha);

                let (bx, by, bw, bh) = (px + 16, py + 56, pw - 32, ph - 72);
                fill_rounded_rect(fb, bx, by, bw, bh, 12.0, pal.card_bg, glass_a);
                draw_rounded_border(fb, bx, by, bw, bh, 12.0, pal.card_border, pal.card_border_alpha);

                match node.kind {
                    FileKind::Image => {
                        let img_w = ((320 * (*zoom_pct as i32)) / 100).clamp(180, bw - 36);
                        let img_h = ((216 * (*zoom_pct as i32)) / 100).clamp(124, bh - 62);
                        let ix = bx + (bw - img_w) / 2;
                        let iy = by + (bh - 46 - img_h) / 2 + 4;
                        draw_image_artwork(fb, &node.name, node.image_accent, node.image_rotation_deg, ix, iy, img_w, img_h, 10.0);
                        let m_hov = (bx + bw / 2 - 78..=bx + bw / 2 - 42).contains(&self.mouse_x) && (by + bh - 36..=by + bh - 12).contains(&self.mouse_y);
                        let p_hov = (bx + bw / 2 + 42..=bx + bw / 2 + 78).contains(&self.mouse_x) && (by + bh - 36..=by + bh - 12).contains(&self.mouse_y);
                        draw_neutral_btn_themed(fb, text, pal, bx + bw / 2 - 78, by + bh - 36, 36, 24, "-", m_hov);
                        let zl = format!("{zoom_pct}%");
                        let zw = text.measure(FontKind::SansMedium, 11, &zl);
                        text.draw(fb, FontKind::SansMedium, 11, bx + bw / 2 - zw / 2, by + bh - 30, &zl, pal.ink_secondary, 240);
                        draw_neutral_btn_themed(fb, text, pal, bx + bw / 2 + 42, by + bh - 36, 36, 24, "+", p_hov);
                    }
                    FileKind::Pdf => {
                        let total = node.pdf_pages.len().max(1);
                        let page_i = (*pdf_page).min(total - 1);
                        let ptext = node.pdf_pages.get(page_i).map(String::as_str).unwrap_or("PDF Document");
                        Self::draw_wrapped_lines(fb, text, bx, by + 20, bw, by + bh - 46, ptext, pal);
                        let pv_hov = (bx + bw / 2 - 110..=bx + bw / 2 - 46).contains(&self.mouse_x) && (by + bh - 36..=by + bh - 12).contains(&self.mouse_y);
                        let nx_hov = (bx + bw / 2 + 46..=bx + bw / 2 + 110).contains(&self.mouse_x) && (by + bh - 36..=by + bh - 12).contains(&self.mouse_y);
                        draw_neutral_btn_themed(fb, text, pal, bx + bw / 2 - 110, by + bh - 36, 64, 24, "Prev", pv_hov);
                        let pl = format!("Page {} / {total}", page_i + 1);
                        let plw = text.measure(FontKind::SansMedium, 11, &pl);
                        text.draw(fb, FontKind::SansMedium, 11, bx + bw / 2 - plw / 2, by + bh - 30, &pl, pal.ink_secondary, 240);
                        draw_neutral_btn_themed(fb, text, pal, bx + bw / 2 + 46, by + bh - 36, 64, 24, "Next", nx_hov);
                    }
                    FileKind::Audio => {
                        let heights = [28, 56, 84, 62, 92, 48, 76, 64, 88, 42, 68, 34];
                        let sx = bx + (bw - 12 * 22) / 2;
                        for (i, &hp) in heights.iter().enumerate() {
                            let bh_bar = if *audio_playing { (hp * 9) / 10 } else { hp / 2 };
                            fill_rounded_rect(fb, sx + (i as i32) * 22, by + 132 - bh_bar / 2, 12, bh_bar, 4.0, acc, 235);
                        }
                        fill_rounded_rect(fb, bx + 48, by + bh - 76, bw - 96, 4, 2.0, pal.control_track, 255);
                        fill_rounded_rect(fb, bx + 48, by + bh - 76, ((bw - 96) * (*audio_pct as i32)) / 100, 4, 2.0, acc, 250);
                        draw_pill_btn(fb, text, bx + bw / 2 - 48, by + bh - 56, 96, 30, if *audio_playing { "Pause" } else { "Play" }, acc, p_fg, None);
                    }
                    FileKind::Font => {
                        text.draw(fb, FontKind::SansSemiBold, 34, bx + 28, by + 26, "Aa Bb Cc 123", pal.ink_primary, 255);
                        text.draw(fb, FontKind::SansRegular, 15, bx + 28, by + 84, "The quick brown fox jumps over the lazy dog.", pal.ink_secondary, 248);
                        text.draw(fb, FontKind::SansRegular, 12, bx + 28, by + 114, "ABCDEFGHIJKLMNOPQRSTUVWXYZ  0123456789", pal.ink_tertiary, 235);
                        let lbl = if node.font_installed { "Font Installed" } else { "Install Font" };
                        draw_pill_btn(
                            fb,
                            text,
                            bx + 28,
                            by + bh - 52,
                            132,
                            32,
                            lbl,
                            if node.font_installed { pal.pill_bg } else { acc },
                            if node.font_installed { pal.ink_secondary } else { p_fg },
                            None,
                        );
                    }
                    FileKind::Archive => {
                        text.draw(fb, FontKind::SansRegular, 11, bx + 20, by + 14, "Archive contents — extract any single item without unpacking all:", pal.ink_secondary, 235);
                        if node.archive_members.is_empty() {
                            let msg = "Empty archive (0 items)";
                            let mw = text.measure(FontKind::SansRegular, 13, msg);
                            text.draw(fb, FontKind::SansRegular, 13, bx + (bw - mw) / 2, by + bh / 2 - 8, msg, pal.ink_tertiary, 235);
                        } else {
                            for (mi, (mname, msz)) in node.archive_members.iter().take(6).enumerate() {
                                let ry = by + 42 + (mi as i32) * 42;
                                fill_rounded_rect(fb, bx + 16, ry, bw - 32, 34, 8.0, pal.input_bg, 240);
                                draw_rounded_border(fb, bx + 16, ry, bw - 32, 34, 8.0, pal.card_border, pal.card_border_alpha);
                                draw_sym_doc(fb, (bx + 30) as f32, (ry + 17) as f32, pal.ink_secondary, 235);
                                text.draw_clipped(fb, FontKind::SansMedium, 12, bx + 46, ry + 10, bx + bw - 160, mname, pal.ink_primary, 250);
                                let sz_s = format_bytes_human(*msz);
                                text.draw(fb, FontKind::SansRegular, 11, bx + bw - 156, ry + 11, &sz_s, pal.ink_secondary, 225);
                                let eh = (bx + bw - 92..=bx + bw - 24).contains(&self.mouse_x) && (ry + 5..=ry + 29).contains(&self.mouse_y);
                                draw_neutral_btn_themed(fb, text, pal, bx + bw - 92, ry + 5, 68, 24, "Extract", eh);
                            }
                        }
                    }
                    FileKind::Code => {
                        let txt = node.content_text();
                        let kw_c = if pal.is_light { 0x7C3AED } else { acc_hi };
                        let ty_c = if pal.is_light { 0x0369A1 } else { AZURE };
                        let st_c = if pal.is_light { 0x047857 } else { VERDIGRIS };
                        let nu_c = if pal.is_light { 0xB91C1C } else { CRIMSON };
                        for (li, line) in txt.lines().take(12).enumerate() {
                            let ly = by + 20 + (li as i32) * 22;
                            if ly + 16 > by + bh - 12 {
                                break;
                            }
                            let mut tx = bx + 20;
                            for (tok, kind) in SyntaxHighlighter::tokenize_line(line) {
                                let col = match kind {
                                    TokenKind::Keyword => kw_c,
                                    TokenKind::TypeName => ty_c,
                                    TokenKind::StringLit => st_c,
                                    TokenKind::Number => nu_c,
                                    TokenKind::Comment => pal.ink_tertiary,
                                    _ => pal.ink_primary,
                                };
                                text.draw_clipped(fb, FontKind::MonoRegular, 12, tx, ly, bx + bw - 18, &tok, col, 248);
                                tx += text.measure(FontKind::MonoRegular, 12, &tok);
                            }
                        }
                    }
                    _ => {
                        let txt = node.content_text();
                        let max_y = if self.remote_node_map.contains_key(node_id) { by + bh - 30 } else { by + bh - 14 };
                        Self::draw_wrapped_lines(fb, text, bx, by + 18, bw, max_y, &txt, pal);
                        if self.remote_node_map.contains_key(node_id) {
                            text.draw(fb, FontKind::SansRegular, 10, bx + 20, by + bh - 20, "Streamed range-read (no full download required)", pal.ink_tertiary, 235);
                        }
                    }
                }
            }
            FilesOverlay::BatchRename { ids, mode_idx, find_text, replace_text, base_text, as_prefix } => {
                let (dx, dy, dw, dh) = (410, 192, 460, 296);
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, pal.window_bg, 248, pal.border, pal.border_alpha);
                text.draw(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, &format!("Rename {} Items", ids.len()), pal.ink_primary, 255);

                // Mode Switcher (`Format` | `Replace Text` | `Add Text`)
                let modes = ["Format", "Replace Text", "Add Text"];
                for (mi, lbl) in modes.iter().enumerate() {
                    let bx = dx + 22 + (mi as i32) * 140;
                    let act = *mode_idx == mi;
                    fill_rounded_rect(fb, bx, dy + 50, 132, 28, 7.0, if act { acc } else { pal.pill_bg }, 245);
                    if !act {
                        draw_rounded_border(fb, bx, dy + 50, 132, 28, 7.0, pal.card_border, pal.card_border_alpha);
                    }
                    let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
                    text.draw(fb, FontKind::SansSemiBold, 11, bx + (132 - lw) / 2, dy + 57, lbl, if act { p_fg } else { pal.ink_primary }, 252);
                }

                // Live Editable Input Fields + Live Preview Example
                let mode = match *mode_idx {
                    1 => BatchRenameMode::ReplaceText { find: find_text.clone(), replace: replace_text.clone() },
                    2 => BatchRenameMode::AddText { text: base_text.clone(), as_prefix: *as_prefix },
                    _ => BatchRenameMode::FormatCounter { base: base_text.clone(), start_num: 1, zero_pad: 3 },
                };
                fill_rounded_rect(fb, dx + 22, dy + 92, dw - 44, 116, 10.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, dx + 22, dy + 92, dw - 44, 116, 10.0, pal.card_border, pal.card_border_alpha);

                let caret_on = (self.ui_tick_ms / 480).is_multiple_of(2);
                if *mode_idx == 1 {
                    text.draw(fb, FontKind::SansMedium, 11, dx + 34, dy + 105, "Find", pal.ink_secondary, 235);
                    fill_rounded_rect(fb, dx + 102, dy + 100, dw - 138, 24, 6.0, pal.input_bg, 248);
                    draw_rounded_border(fb, dx + 102, dy + 100, dw - 138, 24, 6.0, if self.batch_rename_field == 0 { acc } else { pal.card_border }, if self.batch_rename_field == 0 { 200 } else { pal.card_border_alpha });
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 110, dy + 105, dx + dw - 42, find_text, pal.ink_primary, 250);
                    if self.batch_rename_field == 0 && caret_on {
                        let tw = text.measure(FontKind::SansRegular, 12, find_text);
                        fill_rect_alpha(fb, (dx + 111 + tw).min(dx + dw - 42), dy + 105, 1, 14, acc, 250);
                    }

                    text.draw(fb, FontKind::SansMedium, 11, dx + 34, dy + 137, "Replace", pal.ink_secondary, 235);
                    fill_rounded_rect(fb, dx + 102, dy + 132, dw - 138, 24, 6.0, pal.input_bg, 248);
                    draw_rounded_border(fb, dx + 102, dy + 132, dw - 138, 24, 6.0, if self.batch_rename_field == 1 { acc } else { pal.card_border }, if self.batch_rename_field == 1 { 200 } else { pal.card_border_alpha });
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 110, dy + 137, dx + dw - 42, replace_text, pal.ink_primary, 250);
                    if self.batch_rename_field == 1 && caret_on {
                        let tw = text.measure(FontKind::SansRegular, 12, replace_text);
                        fill_rect_alpha(fb, (dx + 111 + tw).min(dx + dw - 42), dy + 137, 1, 14, acc, 250);
                    }
                } else {
                    let lbl = if *mode_idx == 2 { "Text" } else { "Prefix" };
                    text.draw(fb, FontKind::SansMedium, 11, dx + 34, dy + 108, lbl, pal.ink_secondary, 235);
                    let field_w = if *mode_idx == 2 { 196 } else { dw - 138 };
                    fill_rounded_rect(fb, dx + 102, dy + 102, field_w, 26, 6.0, pal.input_bg, 248);
                    draw_rounded_border(fb, dx + 102, dy + 102, field_w, 26, 6.0, acc, 200);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 110, dy + 108, dx + 102 + field_w - 8, base_text, pal.ink_primary, 250);
                    if caret_on {
                        let tw = text.measure(FontKind::SansRegular, 12, base_text);
                        fill_rect_alpha(fb, (dx + 111 + tw).min(dx + 102 + field_w - 6), dy + 108, 1, 14, acc, 250);
                    }
                    if *mode_idx == 2 {
                        let pos_lbl = if *as_prefix { "Before Name" } else { "After Name" };
                        draw_neutral_btn_themed(fb, text, pal, dx + 308, dy + 102, 116, 26, pos_lbl, false);
                    } else {
                        text.draw(fb, FontKind::SansRegular, 11, dx + 34, dy + 140, "Appends zero-padded counter (001, 002, ...)", pal.ink_tertiary, 230);
                    }
                }

                let sample_orig = ids.first().and_then(|id| self.engine.nodes.get(id)).map(|n| n.name.as_str()).unwrap_or("photo.png");
                let sample_new = compute_batch_name(sample_orig, 0, &mode);
                text.draw_clipped(fb, FontKind::SansMedium, 12, dx + 34, dy + 178, dx + dw - 34, &format!("Example: {sample_new}"), pal.accent, 245);

                let c_hov = (dx + dw - 196..=dx + dw - 114).contains(&self.mouse_x) && (dy + dh - 50..=dy + dh - 18).contains(&self.mouse_y);
                draw_neutral_btn_themed(fb, text, pal, dx + dw - 196, dy + dh - 50, 82, 32, "Cancel", c_hov);
                draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 50, 82, 32, "Rename", acc, p_fg, None);
            }
            FilesOverlay::PreviousVersions { node_id, selected_idx } => {
                let Some(node) = self.engine.nodes.get(node_id) else {
                    return;
                };
                let (dx, dy, dw, dh) = (350, 166, 580, 360);
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, pal.window_bg, 248, pal.border, pal.border_alpha);
                text.draw_clipped(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, dx + dw - 22, &format!("Previous Versions — {}", node.name), pal.ink_primary, 255);
                fill_rect_alpha(fb, dx + 1, dy + 48, dw - 2, 1, pal.divider, pal.divider_alpha);

                if node.versions.is_empty() {
                    let msg = "No previous versions yet";
                    let mw = text.measure(FontKind::SansRegular, 13, msg);
                    text.draw(fb, FontKind::SansRegular, 13, dx + (dw - mw) / 2, dy + 168, msg, pal.ink_secondary, 235);
                } else {
                    for (vi, snap) in node.versions.iter().enumerate().take(5) {
                        let ry = dy + 62 + (vi as i32) * 52;
                        let act = *selected_idx == vi;
                        fill_rounded_rect(
                            fb,
                            dx + 18,
                            ry,
                            186,
                            44,
                            8.0,
                            if act { pal.accent_soft } else { pal.card_bg },
                            if act { pal.accent_soft_alpha.saturating_add(24) } else { pal.card_alpha },
                        );
                        draw_rounded_border(
                            fb,
                            dx + 18,
                            ry,
                            186,
                            44,
                            8.0,
                            if act { acc } else { pal.card_border },
                            if act { 170 } else { pal.card_border_alpha },
                        );
                        text.draw_clipped(fb, FontKind::SansSemiBold, 12, dx + 28, ry + 7, dx + 196, &snap.timestamp_label, pal.ink_primary, 250);
                        text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 28, ry + 24, dx + 196, &snap.summary, pal.ink_secondary, 230);
                    }
                    let snap = &node.versions[(*selected_idx).min(node.versions.len() - 1)];
                    fill_rounded_rect(fb, dx + 218, dy + 62, dw - 236, 226, 10.0, pal.card_bg, pal.card_alpha);
                    draw_rounded_border(fb, dx + 218, dy + 62, dw - 236, 226, 10.0, pal.card_border, pal.card_border_alpha);
                    let txt = String::from_utf8_lossy(&snap.content);
                    Self::draw_wrapped_lines(fb, text, dx + 214, dy + 74, dw - 228, dy + 282, &txt, pal);
                }
                let c_hov = (dx + dw - 196..=dx + dw - 114).contains(&self.mouse_x) && (dy + dh - 50..=dy + dh - 18).contains(&self.mouse_y);
                draw_neutral_btn_themed(fb, text, pal, dx + dw - 196, dy + dh - 50, 82, 32, "Cancel", c_hov);
                if !node.versions.is_empty() {
                    draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 50, 82, 32, "Restore", acc, p_fg, None);
                }
            }
            FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg } => {
                let (dx, dy, dw, dh) = (410, 174, 460, 326);
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, pal.window_bg, 248, pal.border, pal.border_alpha);
                text.draw(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, "Connect to Server", pal.ink_primary, 255);
                text.draw(fb, FontKind::SansMedium, 11, dx + 22, dy + 42, "Server Address", pal.ink_secondary, 235);

                let input_w = dw - 82;
                fill_rounded_rect(fb, dx + 22, dy + 60, input_w, 32, 8.0, pal.input_bg, 250);
                draw_rounded_border(fb, dx + 22, dy + 60, input_w, 32, 8.0, acc, 195);
                text.draw_clipped(fb, FontKind::MonoRegular, 12, dx + 32, dy + 69, dx + 22 + input_w - 10, url_input, pal.ink_primary, 252);
                if (self.ui_tick_ms / 480).is_multiple_of(2) {
                    let uw = text.measure(FontKind::MonoRegular, 12, url_input);
                    fill_rect_alpha(fb, (dx + 33 + uw).min(dx + 22 + input_w - 8), dy + 69, 1, 14, acc, 250);
                }

                let plus_x = dx + 22 + input_w + 8;
                let plus_hov = (plus_x..=plus_x + 30).contains(&self.mouse_x) && (dy + 60..=dy + 92).contains(&self.mouse_y);
                fill_rounded_rect(fb, plus_x, dy + 60, 30, 32, 8.0, if plus_hov { pal.card_hover } else { pal.pill_bg }, 246);
                draw_rounded_border(fb, plus_x, dy + 60, 30, 32, 8.0, pal.card_border, pal.card_border_alpha);
                draw_aa_line(fb, (plus_x + 10) as f32, (dy + 76) as f32, (plus_x + 20) as f32, (dy + 76) as f32, 0.9, pal.ink_primary, 240);
                draw_aa_line(fb, (plus_x + 15) as f32, (dy + 71) as f32, (plus_x + 15) as f32, (dy + 81) as f32, 0.9, pal.ink_primary, 240);

                // Clean segmented selector: `Favorite Servers` | `Recent` | `SSH Config`
                let tabs = ["Favorite Servers", "Recent", "SSH Config"];
                let seg_y = dy + 104;
                fill_rounded_rect(fb, dx + 22, seg_y, dw - 44, 26, 7.0, pal.input_bg, 244);
                draw_rounded_border(fb, dx + 22, seg_y, dw - 44, 26, 7.0, pal.card_border, pal.card_border_alpha);
                let tw = (dw - 48) / 3;
                for (ti, lbl) in tabs.iter().enumerate() {
                    let tx = dx + 24 + (ti as i32) * tw;
                    let act = *list_tab == ti;
                    if act {
                        fill_rounded_rect(fb, tx, seg_y + 2, tw, 22, 5.5, pal.pill_active_bg, 252);
                        draw_rounded_border(fb, tx, seg_y + 2, tw, 22, 5.5, pal.card_border, pal.card_border_alpha);
                    }
                    let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
                    text.draw(fb, FontKind::SansSemiBold, 10, tx + (tw - lw) / 2, seg_y + 7, lbl, if act { pal.ink_primary } else { pal.ink_secondary }, 245);
                }

                // Server list box
                let list_y = dy + 138;
                let list_h = 112;
                fill_rounded_rect(fb, dx + 22, list_y, dw - 44, list_h, 9.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, dx + 22, list_y, dw - 44, list_h, 9.0, pal.card_border, pal.card_border_alpha);
                match *list_tab {
                    0 => {
                        for (i, fav) in self.netfs.favorite_servers.iter().take(4).enumerate() {
                            let ry = list_y + 8 + (i as i32) * 26;
                            if fav == url_input {
                                fill_rounded_rect(fb, dx + 28, ry - 2, dw - 56, 22, 5.0, pal.accent_soft, pal.accent_soft_alpha.saturating_add(20));
                            }
                            draw_sym_server(fb, (dx + 38) as f32, (ry + 8) as f32, pal.ink_secondary, 220);
                            text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 52, ry + 2, dx + dw - 32, fav, pal.ink_primary, 245);
                        }
                    }
                    1 => {
                        for (i, rec) in self.netfs.recent_servers.iter().take(4).enumerate() {
                            let ry = list_y + 8 + (i as i32) * 26;
                            draw_sym_clock_sm(fb, (dx + 38) as f32, (ry + 8) as f32, pal.ink_secondary, 220);
                            text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 52, ry + 2, dx + dw - 32, rec, pal.ink_primary, 245);
                        }
                    }
                    _ => {
                        for (i, cfg) in self.netfs.ssh_configs.iter().take(3).enumerate() {
                            let ry = list_y + 8 + (i as i32) * 34;
                            draw_sym_server(fb, (dx + 38) as f32, (ry + 11) as f32, acc, 235);
                            text.draw(fb, FontKind::SansSemiBold, 11, dx + 52, ry + 1, &cfg.alias, pal.ink_primary, 250);
                            let sub = if let Some(ref pj) = cfg.proxy_jump {
                                format!("{}@{}:{} · via {}", cfg.user, cfg.hostname, cfg.port, pj)
                            } else {
                                format!("{}@{}:{}", cfg.user, cfg.hostname, cfg.port)
                            };
                            text.draw_clipped(fb, FontKind::SansRegular, 10, dx + 52, ry + 15, dx + dw - 32, &sub, pal.ink_secondary, 230);
                        }
                    }
                }

                if !error_msg.is_empty() {
                    text.draw_clipped(fb, FontKind::SansMedium, 11, dx + 22, dy + dh - 68, dx + dw - 22, error_msg, pal.status_red, 250);
                } else if *show_hint {
                    text.draw_clipped(
                        fb,
                        FontKind::SansRegular,
                        10,
                        dx + 22,
                        dy + dh - 68,
                        dx + dw - 22,
                        "sftp://user@host:2222/path · smb://host/share · davs://host/dav",
                        pal.ink_secondary,
                        235,
                    );
                }

                // Bottom-left quiet `[?]` help button + bottom-right `[Cancel]` & `[Connect]`
                fill_aa_circle(fb, (dx + 34) as f32, (dy + dh - 33) as f32, 11.0, pal.pill_bg, 245);
                draw_rounded_border(fb, dx + 23, dy + dh - 44, 22, 22, 11.0, pal.card_border, pal.card_border_alpha);
                text.draw(fb, FontKind::SansSemiBold, 11, dx + 31, dy + dh - 40, "?", pal.ink_secondary, 245);
                let c_hov = (dx + dw - 196..=dx + dw - 114).contains(&self.mouse_x) && (dy + dh - 48..=dy + dh - 18).contains(&self.mouse_y);
                draw_neutral_btn_themed(fb, text, pal, dx + dw - 196, dy + dh - 48, 82, 30, "Cancel", c_hov);
                draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 48, 82, 30, "Connect", acc, p_fg, None);
            }
            FilesOverlay::VerifyServerIdentity {
                host,
                key_type,
                fingerprint,
                expected_fp,
                mitm_changed,
                ..
            } => {
                let (dx, dy, dw, dh) = (410, 194, 460, if *mitm_changed { 276 } else { 248 });
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(
                    fb,
                    blur,
                    dx,
                    dy,
                    dw,
                    dh,
                    14.0,
                    pal.window_bg,
                    250,
                    if *mitm_changed { pal.status_red } else { pal.border },
                    if *mitm_changed { 150 } else { pal.border_alpha },
                );

                let ic_col = if *mitm_changed { pal.status_red } else { acc };
                draw_sym_shield(fb, (dx + 34) as f32, (dy + 34) as f32, ic_col, 248);
                let title = if *mitm_changed { "Server Identity Changed" } else { "Verify Server Identity" };
                text.draw(fb, FontKind::SansSemiBold, 15, dx + 56, dy + 24, title, if *mitm_changed { pal.status_red } else { pal.ink_primary }, 255);

                let msg = if *mitm_changed {
                    format!("The host key for “{host}” changed unexpectedly. Connection blocked to protect against tampering.")
                } else {
                    format!("The authenticity of “{host}” cannot be verified. Do you want to trust this server?")
                };
                let mut wlines: Vec<String> = Vec::new();
                let mut cur = String::new();
                for word in msg.split_whitespace() {
                    if !cur.is_empty() && cur.len() + 1 + word.len() > 54 {
                        wlines.push(cur);
                        cur = word.to_string();
                    } else {
                        if !cur.is_empty() { cur.push(' '); }
                        cur.push_str(word);
                    }
                }
                if !cur.is_empty() { wlines.push(cur); }
                for (li, l) in wlines.iter().take(2).enumerate() {
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 22, dy + 60 + (li as i32) * 18, dx + dw - 22, l, pal.ink_secondary, 242);
                }

                let fy = dy + 106;
                let fh = if *mitm_changed { 96 } else { 70 };
                fill_rounded_rect(fb, dx + 22, fy, dw - 44, fh, 10.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, dx + 22, fy, dw - 44, fh, 10.0, pal.card_border, pal.card_border_alpha);
                text.draw(fb, FontKind::SansRegular, 10, dx + 34, fy + 10, &format!("Key Type: {key_type}"), pal.ink_tertiary, 235);
                let fp_lbl = if *mitm_changed { "Received Fingerprint" } else { "Fingerprint" };
                text.draw(fb, FontKind::SansSemiBold, 11, dx + 34, fy + 28, fp_lbl, pal.ink_primary, 245);
                text.draw_clipped(fb, FontKind::MonoRegular, 11, dx + 34, fy + 46, dx + dw - 34, fingerprint, if *mitm_changed { pal.status_red } else { acc }, 250);
                if let Some(exp) = expected_fp {
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, dx + 34, fy + 70, dx + dw - 34, &format!("Expected: {exp}"), pal.ink_secondary, 230);
                }

                if *mitm_changed {
                    draw_pill_btn(fb, text, dx + dw - 110, dy + dh - 48, 88, 30, "Close", pal.status_red, 0xFFFFFF, None);
                } else {
                    let c_hov = (dx + dw - 236..=dx + dw - 150).contains(&self.mouse_x) && (dy + dh - 48..=dy + dh - 18).contains(&self.mouse_y);
                    draw_neutral_btn_themed(fb, text, pal, dx + dw - 236, dy + dh - 48, 86, 30, "Cancel", c_hov);
                    draw_pill_btn(fb, text, dx + dw - 140, dy + dh - 48, 118, 30, "Trust & Connect", acc, p_fg, None);
                }
            }
            FilesOverlay::ServerAuth {
                host,
                as_guest,
                user_name,
                use_ssh_key,
                password_input,
                passphrase_input,
                selected_key_idx,
                remember_keychain,
                focus_field,
                error_msg,
                ..
            } => {
                let (dx, dy, dw, dh) = (410, 164, 460, 344);
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, pal.window_bg, 250, pal.border, pal.border_alpha);
                text.draw_clipped(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, dx + dw - 22, &format!("Connect to “{host}”"), pal.ink_primary, 255);

                // Connect As: [Registered User | Guest]
                text.draw(fb, FontKind::SansMedium, 11, dx + 22, dy + 48, "Connect As", pal.ink_secondary, 235);
                fill_rounded_rect(fb, dx + 106, dy + 42, 224, 26, 7.0, pal.input_bg, 245);
                draw_rounded_border(fb, dx + 106, dy + 42, 224, 26, 7.0, pal.card_border, pal.card_border_alpha);
                for (ci, lbl) in ["Registered User", "Guest"].iter().enumerate() {
                    let act = (*as_guest && ci == 1) || (!*as_guest && ci == 0);
                    let cx = dx + 108 + (ci as i32) * 110;
                    if act {
                        fill_rounded_rect(fb, cx, dy + 44, 110, 22, 5.5, pal.pill_active_bg, 252);
                        draw_rounded_border(fb, cx, dy + 44, 110, 22, 5.5, pal.card_border, pal.card_border_alpha);
                    }
                    let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
                    text.draw(fb, FontKind::SansSemiBold, 10, cx + (110 - lw) / 2, dy + 49, lbl, if act { pal.ink_primary } else { pal.ink_secondary }, 245);
                }

                let caret_on = (self.ui_tick_ms / 480).is_multiple_of(2);
                if !*as_guest {
                    // Name field
                    text.draw(fb, FontKind::SansMedium, 11, dx + 22, dy + 84, "Name", pal.ink_secondary, 235);
                    fill_rounded_rect(fb, dx + 106, dy + 78, dw - 128, 28, 7.0, pal.input_bg, 248);
                    draw_rounded_border(fb, dx + 106, dy + 78, dw - 128, 28, 7.0, if *focus_field == 0 { acc } else { pal.card_border }, if *focus_field == 0 { 195 } else { pal.card_border_alpha });
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 116, dy + 85, dx + dw - 30, user_name, pal.ink_primary, 252);
                    if *focus_field == 0 && caret_on {
                        let nw = text.measure(FontKind::SansRegular, 12, user_name);
                        fill_rect_alpha(fb, (dx + 117 + nw).min(dx + dw - 30), dy + 85, 1, 14, acc, 250);
                    }

                    // Auth Method: [Password | SSH Key]
                    text.draw(fb, FontKind::SansMedium, 11, dx + 22, dy + 122, "Method", pal.ink_secondary, 235);
                    fill_rounded_rect(fb, dx + 106, dy + 116, 184, 26, 7.0, pal.input_bg, 245);
                    draw_rounded_border(fb, dx + 106, dy + 116, 184, 26, 7.0, pal.card_border, pal.card_border_alpha);
                    for (mi, lbl) in ["Password", "SSH Key"].iter().enumerate() {
                        let act = (*use_ssh_key && mi == 1) || (!*use_ssh_key && mi == 0);
                        let mx = dx + 108 + (mi as i32) * 90;
                        if act {
                            fill_rounded_rect(fb, mx, dy + 118, 90, 22, 5.5, acc, 242);
                        }
                        let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
                        text.draw(fb, FontKind::SansSemiBold, 10, mx + (90 - lw) / 2, dy + 123, lbl, if act { p_fg } else { pal.ink_secondary }, 248);
                    }

                    if *use_ssh_key {
                        text.draw(fb, FontKind::SansMedium, 11, dx + 22, dy + 158, "Key", pal.ink_secondary, 235);
                        fill_rounded_rect(fb, dx + 106, dy + 152, dw - 128, 52, 8.0, pal.card_bg, pal.card_alpha);
                        draw_rounded_border(fb, dx + 106, dy + 152, dw - 128, 52, 8.0, pal.card_border, pal.card_border_alpha);
                        if let Some(kp) = self.netfs.agent.keys.get(*selected_key_idx).or_else(|| self.netfs.agent.keys.first()) {
                            text.draw_clipped(fb, FontKind::SansSemiBold, 12, dx + 116, dy + 160, dx + dw - 30, &format!("~/.ssh/{} ({})", kp.name, kp.key_type.label()), pal.ink_primary, 250);
                            text.draw_clipped(fb, FontKind::MonoRegular, 10, dx + 116, dy + 180, dx + dw - 30, &kp.fingerprint_sha256, pal.ink_secondary, 230);
                            if kp.encrypted {
                                text.draw(fb, FontKind::SansMedium, 11, dx + 22, dy + 220, "Passphrase", pal.ink_secondary, 235);
                                fill_rounded_rect(fb, dx + 106, dy + 214, dw - 128, 28, 7.0, pal.input_bg, 248);
                                draw_rounded_border(fb, dx + 106, dy + 214, dw - 128, 28, 7.0, if *focus_field == 1 { acc } else { pal.card_border }, if *focus_field == 1 { 195 } else { pal.card_border_alpha });
                                let masked = "•".repeat(passphrase_input.len());
                                text.draw(fb, FontKind::SansRegular, 13, dx + 116, dy + 220, &masked, pal.ink_primary, 250);
                                if *focus_field == 1 && caret_on {
                                    let mw = text.measure(FontKind::SansRegular, 13, &masked);
                                    fill_rect_alpha(fb, (dx + 117 + mw).min(dx + dw - 30), dy + 221, 1, 14, acc, 250);
                                }
                            }
                        } else {
                            text.draw(fb, FontKind::SansRegular, 11, dx + 116, dy + 170, "No keys found in ~/.ssh/", pal.ink_secondary, 230);
                        }
                    } else {
                        text.draw(fb, FontKind::SansMedium, 11, dx + 22, dy + 162, "Password", pal.ink_secondary, 235);
                        fill_rounded_rect(fb, dx + 106, dy + 156, dw - 128, 28, 7.0, pal.input_bg, 248);
                        draw_rounded_border(fb, dx + 106, dy + 156, dw - 128, 28, 7.0, if *focus_field == 1 { acc } else { pal.card_border }, if *focus_field == 1 { 195 } else { pal.card_border_alpha });
                        let masked = "•".repeat(password_input.len());
                        text.draw(fb, FontKind::SansRegular, 13, dx + 116, dy + 162, &masked, pal.ink_primary, 250);
                        if *focus_field == 1 && caret_on {
                            let mw = text.measure(FontKind::SansRegular, 13, &masked);
                            fill_rect_alpha(fb, (dx + 117 + mw).min(dx + dw - 30), dy + 163, 1, 14, acc, 250);
                        }
                    }

                    draw_checkbox_themed(fb, dx + 106, dy + 256, *remember_keychain, acc, p_fg, pal.input_bg, pal.card_border, pal.card_border_alpha);
                    text.draw(fb, FontKind::SansRegular, 12, dx + 130, dy + 257, "Remember in Keychain", pal.ink_primary, 245);
                } else {
                    text.draw(fb, FontKind::SansRegular, 12, dx + 22, dy + 96, "Connect with read-only guest access (no credentials stored).", pal.ink_secondary, 235);
                }

                if !error_msg.is_empty() {
                    text.draw_clipped(fb, FontKind::SansMedium, 11, dx + 22, dy + dh - 68, dx + dw - 22, error_msg, pal.status_red, 250);
                }
                let c_hov = (dx + dw - 196..=dx + dw - 114).contains(&self.mouse_x) && (dy + dh - 48..=dy + dh - 18).contains(&self.mouse_y);
                draw_neutral_btn_themed(fb, text, pal, dx + dw - 196, dy + dh - 48, 82, 30, "Cancel", c_hov);
                draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 48, 82, 30, "Connect", acc, p_fg, None);
            }
            FilesOverlay::ConflictDialog { apply_to_all } => {
                let Some(c) = self.engine.pending_conflicts.first() else {
                    return;
                };
                let (dx, dy, dw, dh) = (450, 230, 380, 206);
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, pal.window_bg, 250, pal.border, pal.border_alpha);
                let headline = format!("“{}” already exists in this location.", c.name);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, dx + 20, dy + 22, dx + dw - 20, &headline, pal.ink_primary, 255);
                text.draw(fb, FontKind::SansRegular, 12, dx + 20, dy + 48, "Do you want to replace it or keep both files?", pal.ink_secondary, 235);

                draw_checkbox_themed(fb, dx + 20, dy + 92, *apply_to_all, acc, p_fg, pal.input_bg, pal.card_border, pal.card_border_alpha);
                text.draw(fb, FontKind::SansRegular, 12, dx + 44, dy + 93, "Apply to all", pal.ink_primary, 245);

                let kb_hov = (dx + 20..=dx + 122).contains(&self.mouse_x) && (dy + dh - 48..=dy + dh - 18).contains(&self.mouse_y);
                let st_hov = (dx + 132..=dx + 228).contains(&self.mouse_x) && (dy + dh - 48..=dy + dh - 18).contains(&self.mouse_y);
                draw_neutral_btn_themed(fb, text, pal, dx + 20, dy + dh - 48, 102, 30, "Keep Both", kb_hov);
                draw_neutral_btn_themed(fb, text, pal, dx + 132, dy + dh - 48, 96, 30, "Stop", st_hov);
                draw_pill_btn(fb, text, dx + 238, dy + dh - 48, 122, 30, "Replace", acc, p_fg, None);
            }
            FilesOverlay::SmartEjectAlert(blocked) => {
                let (dx, dy, dw, dh) = (480, 236, 320, 198);
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, pal.window_bg, 250, pal.border, pal.border_alpha);
                draw_sym_eject(fb, (dx + dw / 2) as f32, (dy + 34) as f32, pal.ink_primary, 245);
                let title = format!("“{}” is in use.", blocked.volume_name);
                let tw = text.measure(FontKind::SansSemiBold, 14, &title);
                text.draw(fb, FontKind::SansSemiBold, 14, dx + (dw - tw) / 2, dy + 58, &title, pal.ink_primary, 255);
                let sub = format!("{} is using this disk.", blocked.process_name);
                let sw = text.measure(FontKind::SansRegular, 12, &sub);
                text.draw(fb, FontKind::SansRegular, 12, dx + (dw - sw) / 2, dy + 84, &sub, pal.ink_secondary, 240);

                let c_hov = (dx + 18..=dx + 132).contains(&self.mouse_x) && (dy + dh - 48..=dy + dh - 18).contains(&self.mouse_y);
                draw_neutral_btn_themed(fb, text, pal, dx + 18, dy + dh - 48, 114, 30, "Cancel", c_hov);
                draw_pill_btn(fb, text, dx + 142, dy + dh - 48, 160, 30, "Close & Eject", acc, p_fg, None);
            }
            FilesOverlay::GetInfo { node_id, optimize_msg } => {
                let Some(node) = self.engine.nodes.get(node_id) else {
                    return;
                };
                let (dx, dy, dw, dh) = (420, 174, 440, 336);
                fill_rect_alpha(fb, 0, 0, crate::gfx::view_w() as i32, crate::gfx::view_h() as i32, scrim_col, scrim_a);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, pal.window_bg, 250, pal.border, pal.border_alpha);
                self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, dx + 22, dy + 20, 48, pal);
                text.draw_clipped(fb, FontKind::SansSemiBold, 15, dx + 82, dy + 24, dx + dw - 24, &node.name, pal.ink_primary, 255);
                text.draw(fb, FontKind::SansRegular, 12, dx + 82, dy + 46, &format!("{}  ·  {}", node.kind.label(), node.format_size()), pal.ink_secondary, 235);

                fill_rounded_rect(fb, dx + 22, dy + 84, dw - 44, 152, 10.0, pal.card_bg, pal.card_alpha);
                draw_rounded_border(fb, dx + 22, dy + 84, dw - 44, 152, 10.0, pal.card_border, pal.card_border_alpha);
                let where_s = self.engine.unix_path(node.parent_id.unwrap_or(self.engine.root_id));
                let phys_s = if node.physical_bytes == 0 && node.logical_bytes > 0 {
                    "0 B (Zero-copy clone)".into()
                } else {
                    format_bytes_human(node.physical_bytes)
                };
                let sz_str = node.format_size();
                let rows = [
                    ("Where", where_s.as_str()),
                    ("Size", sz_str.as_str()),
                    ("On Disk", phys_s.as_str()),
                    ("Modified", node.modified_label.as_str()),
                    ("Versions", if node.versions.is_empty() { "Current only" } else { "Snapshots available" }),
                ];
                for (ri, (k, v)) in rows.iter().enumerate() {
                    let ry = dy + 96 + (ri as i32) * 27;
                    text.draw(fb, FontKind::SansRegular, 12, dx + 34, ry, k, pal.ink_secondary, 235);
                    text.draw_clipped(fb, FontKind::SansMedium, 12, dx + 128, ry, dx + dw - 34, v, pal.ink_primary, 248);
                }

                if let Some(msg) = optimize_msg {
                    text.draw_clipped(fb, FontKind::SansMedium, 11, dx + 24, dy + 248, dx + dw - 24, msg, pal.status_green, 245);
                }
                let o_hov = (dx + 22..=dx + 178).contains(&self.mouse_x) && (dy + dh - 50..=dy + dh - 18).contains(&self.mouse_y);
                draw_neutral_btn_themed(fb, text, pal, dx + 22, dy + dh - 50, 156, 32, "Optimize Storage", o_hov);
                draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 50, 82, 32, "Done", acc, p_fg, None);
            }
        }
    }

    // =========================================================================
    // INTERACTION HANDLERS (MOUSE, DRAG, KEYBOARD SHORTCUTS)
    // =========================================================================

    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_down(
        &mut self,
        screen_x: i32,
        screen_y: i32,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        button: u32,
        tick_ms: u64,
    ) -> FilesAction {
        self.mouse_x = screen_x;
        self.mouse_y = screen_y;
        let mut act = FilesAction::default();

        // 1. Active Overlays
        if let Some(ov) = self.overlay.clone() {
            return self.handle_overlay_click(screen_x, screen_y, ov);
        }

        // 2. Active Right-Click Context Menu (+ Quick Actions submenu)
        if self.ctx_menu.open {
            if let Some(res) = self.handle_context_menu_click(screen_x, screen_y) {
                return res;
            }
            self.ctx_menu.open = false;
            self.ctx_menu.quick_actions_open = false;
        }

        // Keep inline rename active when clicking inside its text input box; commit when clicking outside
        if self.renaming_node.is_some() {
            if let Some((bx, by, bw, bh)) = *self.last_rename_box.borrow()
                && (bx..=bx + bw).contains(&screen_x)
                && (by..=by + bh).contains(&screen_y)
            {
                self.rename_select_all = false;
                return act;
            }
            if let Some(msg) = self.commit_inline_rename() {
                act.toast = Some(msg);
            }
        }

        let rx = screen_x - wx;
        let ry = screen_y - wy;
        let main_w = ww - SIDEBAR_W - 2;

        // 3. Transfers / History Popovers
        if self.transfers_popover_open {
            let px = wx + SIDEBAR_W + 1 + main_w - 296;
            let py = wy + TOOLBAR_H + 4;
            if (px..=px + 282).contains(&screen_x) && (py..=py + 128).contains(&screen_y) {
                if (py + 90..=py + 118).contains(&screen_y)
                    && let Some(job) = self.engine.jobs.iter_mut().rev().find(|j| !j.cancelled)
                {
                    if (px + 14..=px + 96).contains(&screen_x) {
                        job.paused = !job.paused;
                    } else if (px + 104..=px + 186).contains(&screen_x) {
                        job.cancelled = true;
                    }
                }
                return act;
            }
            self.transfers_popover_open = false;
        }
        if self.history_popover_open {
            let px = wx + SIDEBAR_W + 13;
            let py = wy + TOOLBAR_H + 4;
            let back_len = self.cur_tab().active().back_stack.len().clamp(1, 5);
            if (px..=px + 190).contains(&screen_x) && (py..=py + 14 + (back_len as i32) * 26).contains(&screen_y) {
                let row = ((screen_y - py - 7) / 26).max(0) as usize;
                let target = self.cur_tab().active().back_stack.iter().rev().nth(row).cloned();
                self.history_popover_open = false;
                if let Some(src) = target {
                    self.navigate_to(src);
                }
                return act;
            }
            self.history_popover_open = false;
        }

        // 4. Full-Height Sidebar Clicks
        if rx < SIDEBAR_W {
            return self.handle_sidebar_click(rx, ry);
        }

        let mx = rx - (SIDEBAR_W + 1);

        // 5. Toolbar Clicks (`ry <= TOOLBAR_H`)
        if ry <= TOOLBAR_H {
            if (10..=39).contains(&mx) {
                if button == 2 {
                    self.history_popover_open = !self.history_popover_open;
                } else {
                    self.cur_tab_mut().active_mut().go_back();
                }
                return act;
            }
            if (41..=70).contains(&mx) {
                self.cur_tab_mut().active_mut().go_forward();
                return act;
            }
            let (btn_tab_x, btn_dual_x, btn_srv_x, seg_x, search_x, search_w) = self.toolbar_metrics(main_w);
            let seg_w = 112;

            // Trash `Empty` button (exact synced X bounds)
            if self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id) {
                let ex = self.trash_empty_btn_x(main_w);
                if (ex..=ex + 64).contains(&mx) && (10..=38).contains(&ry) {
                    let n = self.engine.empty_trash();
                    act.toast = Some(if n > 0 { format!("Emptied Trash ({n} items)") } else { "Trash is already empty".into() });
                    return act;
                }
            }
            // Progress Pie Click -> Transfers Popover
            if self.engine.active_jobs_progress().is_some() && (btn_tab_x - 30..=btn_tab_x - 6).contains(&mx) {
                self.transfers_popover_open = !self.transfers_popover_open;
                return act;
            }
            // Power Toolbar Actions: New Tab | Dual Pane | Connect to Server
            if (btn_tab_x..=btn_tab_x + 26).contains(&mx) && (10..=38).contains(&ry) {
                let fid = self.active_folder_id(self.cur_tab().active_pane);
                self.open_new_tab(fid);
                return act;
            }
            if (btn_dual_x..=btn_dual_x + 26).contains(&mx) && (10..=38).contains(&ry) {
                self.toggle_dual_pane();
                return act;
            }
            if (btn_srv_x..=btn_srv_x + 26).contains(&mx) && (10..=38).contains(&ry) {
                self.open_connect_server();
                return act;
            }
            // 4-Mode View Picker
            if (seg_x..=seg_x + seg_w).contains(&mx) && (10..=38).contains(&ry) {
                let mi = ((mx - seg_x) / 28).clamp(0, 3);
                let mode = match mi {
                    0 => FilesViewMode::Icons,
                    1 => FilesViewMode::List,
                    2 => FilesViewMode::Columns,
                    _ => FilesViewMode::Gallery,
                };
                self.set_view_mode(mode);
                return act;
            }
            // Search Box Focus & `×` Clear Button
            if (search_x..=search_x + search_w).contains(&mx) && (10..=38).contains(&ry) {
                if !self.search_query.is_empty() && mx >= search_x + search_w - 22 {
                    self.search_query.clear();
                    self.search_focused = false;
                } else {
                    self.search_focused = true;
                }
                return act;
            }
            self.search_focused = false;
            return act;
        }

        let mut y_cursor = TOOLBAR_H;

        // 6. Ghost Tab Bar Clicks (clamped strictly to real tabs; close `×` works on hovered OR active tab!)
        if self.tabs.len() > 1 {
            if ry < y_cursor + TABBAR_H {
                if mx >= main_w - 30 {
                    let fid = self.active_folder_id(self.cur_tab().active_pane);
                    self.open_new_tab(fid);
                    return act;
                }
                let n = self.tabs.len().max(1) as i32;
                let avail = (main_w - 34).max(48);
                let tw = (avail / n).clamp(48, 220).min(avail / n);
                if mx >= 0 && mx < n * tw {
                    let ti = (mx / tw) as usize;
                    let local_x = mx - (ti as i32) * tw;
                    if local_x >= tw - 22 {
                        self.close_tab(ti);
                    } else {
                        self.active_tab = ti;
                    }
                }
                return act;
            }
            y_cursor += TABBAR_H;
        }

        // 7. Search Scope Bar Clicks
        if self.search_focused || !self.search_query.is_empty() {
            if ry < y_cursor + 30 {
                if (64..=142).contains(&mx) {
                    self.search_scope = SearchScope::Everywhere;
                } else if (150..=254).contains(&mx) {
                    self.search_scope = SearchScope::CurrentFolder;
                } else if mx >= main_w - 70 && !self.search_query.trim().is_empty() {
                    let q = self.search_query.trim().to_string();
                    let label = format!("Smart: {}", q.chars().take(12).collect::<String>());
                    let sid = self.engine.save_smart_folder(&label, &q);
                    self.navigate_to(PaneSource::SmartFolder(sid));
                    act.toast = Some(format!("Saved Smart Folder “{label}”"));
                }
                return act;
            }
            y_cursor += 30;
        }

        // 8. Interactive Bottom Path Bar & Continuous Icon Size Slider (`ry >= wh - PATHBAR_H`)
        if ry >= wh - PATHBAR_H {
            if self.cur_tab().view_mode == FilesViewMode::Icons && mx >= main_w - 92 {
                self.dragging_icon_slider = true;
                let f = ((mx - (main_w - 84)).clamp(0, 68) * 48) / 68;
                self.cur_tab_mut().active_mut().icon_px = 48 + f;
                return act;
            }
            let hit_crumb = self
                .path_crumbs
                .borrow()
                .iter()
                .find(|(x0, x1, _)| (x0 - 3..=x1 + 3).contains(&mx))
                .map(|(_, _, cid)| *cid);
            if let Some(cid) = hit_crumb {
                self.open_folder_direct(cid);
                return act;
            }
            return act;
        }

        // 9. Main Stage Pane Hit-Testing (Single OR Dual Pane + NTFS RO Banner Offset!)
        self.search_focused = false;
        let stage_h = (wh - PATHBAR_H - y_cursor).max(80);
        let (pane_idx, pane_x, pane_w, mut local_y_off) = if self.cur_tab().dual_pane {
            let half_w = (main_w - 1) / 2;
            if mx < half_w {
                self.cur_tab_mut().active_pane = 0;
                (0, 0, half_w, 24)
            } else {
                self.cur_tab_mut().active_pane = 1;
                (1, half_w + 1, main_w - half_w - 1, 24)
            }
        } else {
            (self.cur_tab().active_pane, 0, main_w, 0)
        };
        if self.pane_has_ro_banner(pane_idx) {
            local_y_off += 26;
        }

        let pmx = mx - pane_x;
        let pmy = ry - y_cursor - local_y_off;
        if pmy < 0 {
            return act;
        }
        let ph = (stage_h - local_y_off).max(40);

        let clicked_node = self.hit_test_pane(pane_idx, pmx, pmy, pane_w, ph, button);
        if button == 2 {
            if let Some(nid) = clicked_node {
                let sel = &mut self.cur_tab_mut().panes[pane_idx].selected_ids;
                if !sel.contains(&nid) {
                    sel.clear();
                    sel.push(nid);
                }
            }
            let mh = if clicked_node.is_some() { 312 } else { 198 };
            self.ctx_menu = FilesContextMenu {
                open: true,
                x: screen_x.clamp(14, crate::gfx::view_w() as i32 - 238),
                y: screen_y.clamp(36, crate::gfx::view_h() as i32 - mh - 86),
                target_node: clicked_node,
                quick_actions_open: false,
            };
            return act;
        }

        // Middle-click on folder opens in a NEW Ghost Tab!
        if button == 1
            && let Some(nid) = clicked_node
            && self.engine.nodes.get(&nid).is_some_and(|n| n.is_dir())
        {
            self.open_new_tab(nid);
            return act;
        }

        if let Some(nid) = clicked_node {
            let is_double = self.last_click_node == Some(nid) && tick_ms.saturating_sub(self.last_click_ms) <= 460;
            self.last_click_node = Some(nid);
            self.last_click_ms = tick_ms;
            let sel = &mut self.cur_tab_mut().panes[pane_idx].selected_ids;
            let already_multi = sel.len() > 1 && sel.contains(&nid);
            if !already_multi || is_double {
                sel.clear();
                sel.push(nid);
            }
            let drag_ids = sel.clone();
            if is_double {
                return self.activate_node(nid);
            }
            self.drag = Some(DragState {
                node_ids: drag_ids,
                origin_x: screen_x,
                origin_y: screen_y,
                moved: false,
                hover_target: None,
                hover_tab: None,
                hover_ms: 0,
            });
        } else {
            self.last_click_node = None;
            self.cur_tab_mut().panes[pane_idx].selected_ids.clear();
            self.marquee_start = Some((screen_x, screen_y));
            self.marquee_cur = Some((screen_x, screen_y));
        }
        act
    }

    fn hit_test_pane(&mut self, pane_idx: usize, pmx: i32, pmy: i32, pw: i32, ph: i32, button: u32) -> Option<NodeId> {
        let mode = self.cur_tab().view_mode;
        match mode {
            FilesViewMode::Icons => {
                let items = self.pane_items(pane_idx);
                let pane = &self.cur_tab().panes[pane_idx];
                let ic_sz = pane.icon_px.clamp(48, 96);
                let cell_w = (ic_sz + 84).max(146);
                let cell_h = ic_sz + 48;
                let cols = ((pw - 24) / cell_w).max(2);
        self.last_icon_cols.set(cols as usize);
                let actual_cell_w = (pw - 24) / cols;
                let skip_items = pane.scroll_row.saturating_mul(cols as usize);
                for (ei, &nid) in items.iter().skip(skip_items).enumerate() {
                    let col = (ei as i32) % cols;
                    let row = (ei as i32) / cols;
                    let cx = 12 + col * actual_cell_w;
                    let cy = 14 + row * cell_h;
                    if cy + cell_h - 14 > ph {
                        break;
                    }
                    if (cx..=cx + actual_cell_w).contains(&pmx) && (cy..=cy + cell_h - 6).contains(&pmy) {
                        return Some(nid);
                    }
                }
                None
            }
            FilesViewMode::List => {
                let show_kind = pw >= 560;
                let show_date = pw >= 440;
                let col_kind_x = pw - 104;
                let col_size_x = if show_kind { pw - 178 } else { pw - 82 };
                let col_date_x = col_size_x - 114;

                // Sortable Column Headers (`pmy < 24`, left-click only!)
                if pmy < 24 {
                    if button == 0 {
                        let col = if show_kind && pmx >= col_kind_x {
                            SortColumn::Kind
                        } else if pmx >= col_size_x {
                            SortColumn::Size
                        } else if show_date && pmx >= col_date_x {
                            SortColumn::DateModified
                        } else {
                            SortColumn::Name
                        };
                        let pane = &mut self.cur_tab_mut().panes[pane_idx];
                        if pane.sort_col == col {
                            pane.sort_asc = !pane.sort_asc;
                        } else {
                            pane.sort_col = col;
                            pane.sort_asc = true;
                        }
                    }
                    return None;
                }
                let pane = &self.cur_tab().panes[pane_idx];
                let rows = if pane_idx == self.cur_tab().active_pane && !self.search_query.trim().is_empty() {
                    self.pane_items(pane_idx)
                        .into_iter()
                        .filter_map(|id| {
                            let n = self.engine.nodes.get(&id)?;
                            Some(ammqr_core::files_engine::VirtualListRow {
                                node_id: n.id,
                                depth: 0,
                                is_dir: n.is_dir(),
                                expanded: false,
                                name: n.name.clone(),
                                modified_label: n.modified_label.clone(),
                                size_label: n.format_size(),
                                kind_label: n.kind.label(),
                                tags: n.tags,
                                hidden: n.hidden,
                                icon_slot: n.icon_slot,
                                is_win_exe: n.is_win_exe,
                            })
                        })
                        .collect()
                } else if let PaneSource::Folder(fid) = pane.source {
                    self.engine.list_rows(fid, &pane.expanded_folders, pane.sort_col, pane.sort_asc)
                } else {
                    self.pane_items(pane_idx)
                        .into_iter()
                        .filter_map(|id| {
                            let n = self.engine.nodes.get(&id)?;
                            Some(ammqr_core::files_engine::VirtualListRow {
                                node_id: n.id,
                                depth: 0,
                                is_dir: n.is_dir(),
                                expanded: false,
                                name: n.name.clone(),
                                modified_label: n.modified_label.clone(),
                                size_label: n.format_size(),
                                kind_label: n.kind.label(),
                                tags: n.tags,
                                hidden: n.hidden,
                                icon_slot: n.icon_slot,
                                is_win_exe: n.is_win_exe,
                            })
                        })
                        .collect()
                };
                if pmy < 28 {
                    return None;
                }
                let row_idx = pane.scroll_row + ((pmy - 28) / 30) as usize;
                let r = rows.get(row_idx)?;
                let arrow_x = 16 + (r.depth as i32) * 16;
                if button == 0 && r.is_dir && (arrow_x - 8..=arrow_x + 12).contains(&pmx) {
                    let exp = &mut self.cur_tab_mut().panes[pane_idx].expanded_folders;
                    if let Some(pos) = exp.iter().position(|&id| id == r.node_id) {
                        exp.remove(pos);
                    } else {
                        exp.push(r.node_id);
                    }
                    return None;
                }
                Some(r.node_id)
            }
            FilesViewMode::Columns => {
                let preview_w = (pw / 3).clamp(186, 240);
                let cols_total_w = pw - preview_w;
                if pmx >= cols_total_w {
                    if button == 0 && pmy >= ph - 48 {
                        self.open_space_preview();
                    }
                    return None;
                }
                let pane = &self.cur_tab().panes[pane_idx];
                let is_virtual = !matches!(pane.source, PaneSource::Folder(fid) if fid != self.engine.trash_id)
                    || (pane_idx == self.cur_tab().active_pane && !self.search_query.trim().is_empty());
                if is_virtual {
                    let items = self.pane_items(pane_idx);
                    let start = pane.scroll_row.min(items.len().saturating_sub(1));
                    let ri = start + ((pmy - 8) / 28).max(0) as usize;
                    return items.get(ri).copied();
                }
                let num_cols = if cols_total_w >= 420 { 3 } else { 2 };
                let col_w = cols_total_w / num_cols;
                let active_folder = self.active_folder_id(pane_idx);
                let chain = self.engine.path_chain(active_folder);
                let start_idx = chain.len().saturating_sub(num_cols as usize);
                let visible_cols = chain.len() - start_idx;
                let col_idx = (pmx / col_w).clamp(0, num_cols - 1) as usize;
                let fid = chain.get(start_idx + col_idx)?.0;
                let is_leaf_col = col_idx + 1 == visible_cols;
                let children = self.engine.children_sorted(fid, pane.sort_col, pane.sort_asc);
                let start = if is_leaf_col { pane.scroll_row.min(children.len().saturating_sub(1)) } else { 0 };
                let ri = start + ((pmy - 8) / 28).max(0) as usize;
                let cid = *children.get(ri)?;
                if button == 0 && self.engine.nodes.get(&cid).is_some_and(|n| n.is_dir()) {
                    self.cur_tab_mut().panes[pane_idx].navigate(PaneSource::Folder(cid));
                }
                Some(cid)
            }
            FilesViewMode::Gallery => {
                let items = self.pane_items(pane_idx);
                let strip_y = ph - 92;
                if pmy >= strip_y {
                    let tile_w = 78;
                    let max_tiles = ((pw - 28) / (tile_w + 8)).max(1) as usize;
                    let start = self.cur_tab().panes[pane_idx].scroll_row.min(items.len().saturating_sub(max_tiles));
                    let idx = start + ((pmx - 14) / (tile_w + 8)).max(0) as usize;
                    return items.get(idx).copied();
                }
                self.cur_tab().panes[pane_idx].primary_selected().or_else(|| items.first().copied())
            }
        }
    }

    fn handle_sidebar_click(&mut self, rx: i32, ry: i32) -> FilesAction {
        let mut act = FilesAction::default();
        if ry < 46 {
            return act;
        }
        let mut sy = 52 - self.sidebar_scroll;
        if (sy..=sy + 16).contains(&ry) {
            self.fav_open = !self.fav_open;
            return act;
        }
        sy += 18;
        if self.fav_open {
            let favs = [
                PaneSource::Recents,
                PaneSource::Folder(self.engine.applications_id),
                PaneSource::Folder(self.engine.desktop_id),
                PaneSource::Folder(self.engine.documents_id),
                PaneSource::Folder(self.engine.downloads_id),
                PaneSource::Folder(self.engine.pictures_id),
            ];
            for src in favs {
                if (sy..=sy + 26).contains(&ry) {
                    self.navigate_to(src);
                    return act;
                }
                sy += 27;
            }
            let sf_ids: Vec<u32> = self.engine.smart_folders.iter().map(|s| s.id).collect();
            for sid in sf_ids {
                if (sy..=sy + 26).contains(&ry) {
                    self.navigate_to(PaneSource::SmartFolder(sid));
                    return act;
                }
                sy += 27;
            }
        }
        sy += 8;
        if (sy..=sy + 16).contains(&ry) {
            self.loc_open = !self.loc_open;
            return act;
        }
        sy += 18;
        if self.loc_open {
            let locs = self.engine.locations.clone();
            for loc in locs {
                if (sy..=sy + 26).contains(&ry) {
                    if loc.ejectable && rx >= SIDEBAR_W - 34 {
                        if let Some(mid) = self.loc_to_mount.remove(&loc.id) {
                            let _ = self.netfs.eject_mount(mid);
                            self.engine.locations.retain(|l| l.id != loc.id);
                            if self.cur_tab().active().source == PaneSource::Folder(loc.root_node) {
                                self.open_folder_direct(self.engine.documents_id);
                            }
                            act.toast = Some(format!("Disconnected “{}”", loc.name));
                        } else {
                            match self.engine.try_eject_location(loc.id, false) {
                                Ok(name) => {
                                    if self.cur_tab().active().source == PaneSource::Folder(loc.root_node) {
                                        self.open_folder_direct(self.engine.documents_id);
                                    }
                                    act.toast = Some(format!("Ejected “{name}”"));
                                }
                                Err(blocked) => {
                                    self.close_popovers_for_modal();
                                    self.overlay = Some(FilesOverlay::SmartEjectAlert(blocked));
                                }
                            }
                        }
                    } else {
                        self.open_folder_direct(loc.root_node);
                    }
                    return act;
                }
                sy += 27;
            }
        }
        // Dedicated Trash row (divider + 27px row)
        sy += 10;
        if (sy..=sy + 26).contains(&ry) {
            self.open_trash();
            return act;
        }
        sy += 27;

        sy += 8;
        if (sy..=sy + 16).contains(&ry) {
            self.tags_open = !self.tags_open;
            return act;
        }
        sy += 20;
        if self.tags_open && (sy - 10..=sy + 12).contains(&ry) {
            for ti in 0..7 {
                let tx = 22 + (ti as i32) * 23;
                if (tx - 10..=tx + 10).contains(&rx) {
                    self.navigate_to(PaneSource::Tag(ti));
                    return act;
                }
            }
        }
        act
    }

    fn handle_context_menu_click(&mut self, x: i32, y: i32) -> Option<FilesAction> {
        let mx = self.ctx_menu.x;
        let my = self.ctx_menu.y;
        let mw = 224;
        let mut act = FilesAction::default();

        // Check `Quick Actions ›` cascade submenu first if open!
        if self.ctx_menu.quick_actions_open
            && let Some(nid) = self.ctx_menu.target_node
        {
            let actions = self.quick_action_items(nid);
            let sw = 188;
            let sh = 12 + (actions.len() as i32) * 26;
            let sx = if mx + mw + sw + 8 < crate::gfx::view_w() as i32 { mx + mw + 4 } else { mx - sw - 4 };
            let sy = (my + 248).clamp(36, crate::gfx::view_h() as i32 - sh - 86);
            if (sx..=sx + sw).contains(&x) && (sy..=sy + sh).contains(&y) {
                let ai = ((y - sy - 6) / 26).clamp(0, actions.len().saturating_sub(1) as i32) as usize;
                let chosen = actions[ai];
                self.ctx_menu.open = false;
                self.ctx_menu.quick_actions_open = false;
                return Some(self.execute_quick_action(nid, chosen));
            }
        }

        let mh = if self.ctx_menu.target_node.is_some() { 390 } else { 250 };
        if !(mx..=mx + mw).contains(&x) || !(my..=my + mh).contains(&y) {
            return None;
        }
        let ry = y - my;
        let rx = x - mx;

        if let Some(nid) = self.ctx_menu.target_node {
            let in_trash = self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id);
            let sel = self.cur_tab().active().selected_ids.clone();
            if (8..=32).contains(&ry) {
                self.ctx_menu.open = false;
                return Some(self.activate_node(nid));
            } else if (34..=58).contains(&ry) {
                self.ctx_menu.open = false;
                self.open_space_preview_for(nid);
                return Some(act);
            } else if (66..=90).contains(&ry) {
                self.ctx_menu.open = false;
                if sel.is_empty() {
                    self.cur_tab_mut().active_mut().selected_ids = vec![nid];
                }
                act.toast = self.copy_selected_to_file_clipboard(false);
                return Some(act);
            } else if (92..=116).contains(&ry) {
                self.ctx_menu.open = false;
                if sel.is_empty() {
                    self.cur_tab_mut().active_mut().selected_ids = vec![nid];
                }
                act.toast = self.copy_selected_to_file_clipboard(true);
                return Some(act);
            } else if (118..=142).contains(&ry) {
                self.ctx_menu.open = false;
                if let Some(n) = self.engine.nodes.get(&nid) {
                    if !n.is_dir() {
                        act.export_host_file = Some((n.name.clone(), n.content.clone()));
                        act.toast = Some(format!("Exporting “{}” to host PC...", n.name));
                    } else {
                        act.toast = Some("Compress folder to .zip first to export".into());
                    }
                }
                return Some(act);
            } else if (150..=174).contains(&ry) {
                self.close_popovers_for_modal();
                self.overlay = Some(FilesOverlay::GetInfo { node_id: nid, optimize_msg: None });
                return Some(act);
            } else if (176..=200).contains(&ry) {
                self.ctx_menu.open = false;
                let ids = if sel.is_empty() { vec![nid] } else { sel };
                self.open_batch_rename(ids);
                return Some(act);
            } else if (202..=226).contains(&ry) {
                self.ctx_menu.open = false;
                let ids = if sel.is_empty() { vec![nid] } else { sel };
                if let Some(n) = self.engine.nodes.get(&nid).cloned() {
                    let parent = n.parent_id.unwrap_or(self.engine.documents_id);
                    if let Some(zid) = self.engine.compress_nodes_to_zip(&ids, parent)
                        && let Some(zn) = self.engine.nodes.get(&zid)
                    {
                        act.toast = Some(format!(
                            "Compressed {} item(s) -> “{}” ({})",
                            ids.len(),
                            zn.name,
                            zn.format_size()
                        ));
                    }
                }
                return Some(act);
            } else if (228..=252).contains(&ry) {
                self.ctx_menu.open = false;
                if let Some(dup_id) = self.engine.duplicate_cow(nid)
                    && let Some(dn) = self.engine.nodes.get(&dup_id)
                {
                    act.toast = Some(format!("Duplicated “{}”", dn.name));
                }
                return Some(act);
            } else if (254..=278).contains(&ry) {
                self.ctx_menu.quick_actions_open = !self.ctx_menu.quick_actions_open;
                return Some(act);
            } else if (280..=304).contains(&ry) {
                self.close_popovers_for_modal();
                self.overlay = Some(FilesOverlay::PreviousVersions { node_id: nid, selected_idx: 0 });
                return Some(act);
            } else if (312..=336).contains(&ry) {
                self.ctx_menu.open = false;
                let ids = if sel.is_empty() { vec![nid] } else { sel };
                if in_trash {
                    self.engine.put_back(&ids);
                    act.toast = Some("Put back to original folder".into());
                } else {
                    self.engine.move_to_trash(&ids);
                    act.toast = Some("Moved to Trash".into());
                }
                return Some(act);
            } else if (356..=388).contains(&ry) {
                for (ti, tag_name) in TAG_NAMES.iter().enumerate() {
                    let tx = 24 + (ti as i32) * 28;
                    if (tx - 13..=tx + 13).contains(&rx) {
                        self.engine.toggle_tag(nid, ti);
                        self.ctx_menu.open = false;
                        act.toast = Some(format!("Toggled {tag_name} tag"));
                        return Some(act);
                    }
                }
            }
            // Consume dead-gap clicks strictly inside menu so clicks NEVER fall through to items behind!
            Some(act)
        } else {
            self.ctx_menu.open = false;
            let in_trash = self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id);
            let cur_fid = self.active_folder_id(self.cur_tab().active_pane);
            if (8..=32).contains(&ry) {
                let fid = self.engine.create_folder(cur_fid, "Untitled Folder");
                self.begin_inline_rename(fid);
            } else if (34..=58).contains(&ry) {
                let fid = self.engine.create_document(cur_fid, "Untitled.txt", b"");
                self.begin_inline_rename(fid);
            } else if (60..=84).contains(&ry) {
                act.toast = self.paste_from_file_clipboard();
            } else if (92..=116).contains(&ry) {
                let p = self.cur_tab_mut().active_mut();
                p.sort_col = match p.sort_col {
                    SortColumn::Name => SortColumn::DateModified,
                    SortColumn::DateModified => SortColumn::Size,
                    SortColumn::Size => SortColumn::Kind,
                    SortColumn::Kind => SortColumn::Name,
                };
                act.toast = Some(format!("Sorted by {:?}", p.sort_col));
            } else if (118..=142).contains(&ry) {
                self.toggle_dual_pane();
            } else if (144..=168).contains(&ry) {
                self.open_new_tab(cur_fid);
            } else if (170..=194).contains(&ry) {
                act.open_terminal_at = Some(self.engine.unix_path(cur_fid));
            } else if (196..=220).contains(&ry) {
                self.engine.show_hidden = !self.engine.show_hidden;
            } else if (222..=244).contains(&ry) {
                if in_trash {
                    let removed = self.engine.empty_trash();
                    self.cur_tab_mut().active_mut().selected_ids.clear();
                    act.toast = Some(if removed > 0 {
                        format!("Emptied Trash ({removed} item(s) permanently deleted)")
                    } else {
                        "Trash is already empty".into()
                    });
                } else {
                    self.open_connect_server();
                }
            }
            Some(act)
        }
    }

    fn execute_quick_action(&mut self, nid: NodeId, action: &str) -> FilesAction {
        let mut act = FilesAction::default();
        let cur_fid = self.active_folder_id(self.cur_tab().active_pane);
        match action {
            "Rotate Left" => {
                if self.engine.quick_action_rotate_left(nid).is_some() {
                    act.toast = Some("Rotated image 90° left".into());
                }
            }
            "Convert to WebP" => {
                if let Some(cid) = self.engine.quick_action_convert_image(nid, "webp")
                    && let Some(n) = self.engine.nodes.get(&cid)
                {
                    act.toast = Some(format!("Created “{}”", n.name));
                }
            }
            "Convert to PNG" => {
                if let Some(cid) = self.engine.quick_action_convert_image(nid, "png")
                    && let Some(n) = self.engine.nodes.get(&cid)
                {
                    act.toast = Some(format!("Created “{}”", n.name));
                }
            }
            "Optimize File Size" => {
                if let Some((b, a)) = self.engine.quick_action_optimize_size(nid) {
                    act.toast = Some(format!("Optimized: {} → {}", format_bytes_human(b), format_bytes_human(a)));
                }
            }
            "Set Desktop Picture" => {
                act.set_wallpaper_accent = Some(0);
                act.toast = Some("Updated desktop picture".into());
            }
            "Create PDF" => {
                let ids = {
                    let s = self.cur_tab().active().selected_ids.clone();
                    if s.is_empty() { vec![nid] } else { s }
                };
                if let Some(pid) = self.engine.quick_action_create_pdf(&ids, cur_fid)
                    && let Some(n) = self.engine.nodes.get(&pid)
                {
                    act.toast = Some(format!("Created “{}”", n.name));
                }
            }
            "New Terminal at Folder" | "Open in Terminal" => {
                if let Some((mid, rpath)) = self.remote_node_map.get(&nid).cloned() {
                    let dir = if self.engine.nodes.get(&nid).is_some_and(|n| n.is_dir()) {
                        rpath
                    } else {
                        ammqr_core::ssh_netfs::parent_remote_path(&rpath)
                    };
                    act.open_ssh_terminal = Some((mid, dir));
                } else {
                    act.open_terminal_at = Some(self.engine.unix_path(nid));
                }
            }
            "Open in Code" => {
                if let Some((mid, rpath)) = self.remote_node_map.get(&nid).cloned() {
                    if let Some(n) = self.engine.nodes.get(&nid) {
                        act.open_code_remote = Some((mid, rpath, n.name.clone(), n.content_text()));
                    }
                } else if let Some(n) = self.engine.nodes.get(&nid) {
                    act.open_code_file = Some((n.name.clone(), n.content_text()));
                }
            }
            "Copy Path" => {
                let p = self.engine.unix_path(nid);
                act.copy_clipboard = Some(p.clone());
                act.toast = Some(format!("Copied “{p}”"));
            }
            _ => {}
        }
        act
    }

    pub fn activate_node(&mut self, nid: NodeId) -> FilesAction {
        let mut act = FilesAction::default();
        let Some(node) = self.engine.nodes.get(&nid).cloned() else {
            return act;
        };
        if node.installed_win_path.is_some()
            || ammqr_core::pe_loader::identify_binary(&node.content).is_windows_program()
            || node.is_win_exe
        {
            act.launch_vfs_node = Some(nid);
            return act;
        }
        match node.kind {
            FileKind::Folder => {
                self.open_folder_direct(nid);
            }
            FileKind::App => {
                if let Some(ai) = node.app_idx {
                    act.open_app = Some(ai);
                }
            }
            FileKind::DiskImage => {
                if let Some(loc_id) = self.engine.mount_disk_image(nid)
                    && let Some(loc) = self.engine.locations.iter().find(|l| l.id == loc_id).cloned()
                {
                    self.open_folder_direct(loc.root_node);
                    act.toast = Some(format!("Mounted “{}”", loc.name));
                }
            }
            FileKind::Archive => {
                match self.engine.extract_archive_node(nid) {
                    Ok((folder_id, count)) => {
                        let fname = self
                            .engine
                            .nodes
                            .get(&folder_id)
                            .map(|n| n.name.clone())
                            .unwrap_or_else(|| String::from("Extracted"));
                        self.open_folder_direct(folder_id);
                        act.toast = Some(format!("Extracted {count} file(s) -> “{fname}”"));
                    }
                    Err("7z_bottle_required") => {
                        self.engine.populate_archive_members(nid);
                        self.open_space_preview_for(nid);
                        act.toast = Some(String::from("7z archive inspected — use 7-Zip File Manager (Bottles) for LZMA2 extraction"));
                    }
                    Err(e) => {
                        self.open_space_preview_for(nid);
                        act.toast = Some(format!("Archive inspect: {e}"));
                    }
                }
            }
            FileKind::Code => {
                if let Some((mid, rpath)) = self.remote_node_map.get(&nid).cloned() {
                    act.open_code_remote = Some((mid, rpath, node.name.clone(), node.content_text()));
                } else {
                    act.open_code_file = Some((node.name.clone(), node.content_text()));
                }
            }
            FileKind::Document => {
                act.open_note_file = Some((node.name.clone(), node.content_text()));
            }
            _ => {
                self.open_space_preview_for(nid);
            }
        }
        act
    }

    fn handle_overlay_click(&mut self, x: i32, y: i32, ov: FilesOverlay) -> FilesAction {
        let mut act = FilesAction::default();
        match ov {
            FilesOverlay::SpacePreview { node_id, mut zoom_pct, mut pdf_page, mut audio_playing, audio_pct } => {
                let (px, py, pw, ph) = (350, 148, 580, 400);
                if !(px..=px + pw).contains(&x) || !(py..=py + ph).contains(&y) {
                    self.close_space_preview_animated();
                    return act;
                }
                if (px + 10..=px + 34).contains(&x) && (py + 10..=py + 34).contains(&y) {
                    self.close_space_preview_animated();
                    return act;
                }
                if (px + pw - 140..=px + pw - 12).contains(&x) && (py + 8..=py + 38).contains(&y) {
                    self.close_space_preview_animated();
                    act.open_preview_node = Some(node_id);
                    act.open_app = Some(9); // Preview app
                    return act;
                }
                let (bx, by, bw, bh) = (px + 16, py + 56, pw - 32, ph - 72);
                if let Some(node) = self.engine.nodes.get(&node_id).cloned() {
                    match node.kind {
                        FileKind::Image if (by + bh - 40..=by + bh - 8).contains(&y) => {
                            if (bx + bw / 2 - 80..=bx + bw / 2 - 40).contains(&x) {
                                zoom_pct = zoom_pct.saturating_sub(20).max(60);
                            } else if (bx + bw / 2 + 40..=bx + bw / 2 + 80).contains(&x) {
                                zoom_pct = (zoom_pct + 20).min(140);
                            }
                            self.overlay = Some(FilesOverlay::SpacePreview { node_id, zoom_pct, pdf_page, audio_playing, audio_pct });
                        }
                        FileKind::Pdf if (by + bh - 40..=by + bh - 8).contains(&y) => {
                            let total = node.pdf_pages.len().max(1);
                            if (bx + bw / 2 - 112..=bx + bw / 2 - 44).contains(&x) {
                                pdf_page = pdf_page.saturating_sub(1);
                            } else if (bx + bw / 2 + 44..=bx + bw / 2 + 112).contains(&x) {
                                pdf_page = (pdf_page + 1).min(total - 1);
                            }
                            self.overlay = Some(FilesOverlay::SpacePreview { node_id, zoom_pct, pdf_page, audio_playing, audio_pct });
                        }
                        FileKind::Audio if (by + bh - 60..=by + bh - 22).contains(&y) => {
                            audio_playing = !audio_playing;
                            self.overlay = Some(FilesOverlay::SpacePreview { node_id, zoom_pct, pdf_page, audio_playing, audio_pct });
                        }
                        FileKind::Font if (by + bh - 56..=by + bh - 18).contains(&y) => {
                            if self.engine.install_font(node_id) {
                                act.toast = Some(format!("Installed font “{}”", node.name));
                            }
                        }
                        FileKind::Archive if !node.archive_members.is_empty() && y >= by + 42 && x >= bx + bw - 96 => {
                            let mi = ((y - (by + 42)) / 42).max(0) as usize;
                            let dst = self.engine.desktop_id;
                            if let Some(eid) = self.engine.extract_archive_member(node_id, mi, dst)
                                && let Some(en) = self.engine.nodes.get(&eid)
                            {
                                act.toast = Some(format!("Extracted “{}” to Desktop", en.name));
                            }
                        }
                        _ => {}
                    }
                }
            }
            FilesOverlay::BatchRename { ids, mut mode_idx, find_text, replace_text, base_text, mut as_prefix } => {
                let (dx, dy, dw, dh) = (410, 192, 460, 296);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dy + 48..=dy + 80).contains(&y) {
                    for mi in 0..3 {
                        let bx = dx + 22 + (mi as i32) * 140;
                        if (bx..=bx + 132).contains(&x) {
                            mode_idx = mi;
                            self.batch_rename_field = 0;
                            self.overlay = Some(FilesOverlay::BatchRename { ids, mode_idx, find_text, replace_text, base_text, as_prefix });
                            return act;
                        }
                    }
                } else if mode_idx == 1 && (dy + 98..=dy + 126).contains(&y) && (dx + 100..=dx + dw - 34).contains(&x) {
                    self.batch_rename_field = 0;
                } else if mode_idx == 1 && (dy + 130..=dy + 158).contains(&y) && (dx + 100..=dx + dw - 34).contains(&x) {
                    self.batch_rename_field = 1;
                } else if mode_idx == 2 && (dy + 100..=dy + 130).contains(&y) && (dx + 306..=dx + 426).contains(&x) {
                    as_prefix = !as_prefix;
                    self.overlay = Some(FilesOverlay::BatchRename { ids, mode_idx, find_text, replace_text, base_text, as_prefix });
                    return act;
                } else if (dy + dh - 52..=dy + dh - 14).contains(&y) {
                    if (dx + dw - 196..=dx + dw - 114).contains(&x) {
                        self.overlay = None;
                    } else if (dx + dw - 104..=dx + dw - 22).contains(&x) {
                        let mode = match mode_idx {
                            1 => BatchRenameMode::ReplaceText { find: find_text, replace: replace_text },
                            2 => BatchRenameMode::AddText { text: base_text, as_prefix },
                            _ => BatchRenameMode::FormatCounter { base: base_text, start_num: 1, zero_pad: 3 },
                        };
                        let n = self.engine.apply_batch_rename(&ids, &mode);
                        self.overlay = None;
                        act.toast = Some(format!("Renamed {n} items (Cmd+Z to undo)"));
                    }
                }
            }
            FilesOverlay::PreviousVersions { node_id, mut selected_idx } => {
                let (dx, dy, dw, dh) = (350, 166, 580, 360);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dx + 18..=dx + 204).contains(&x) && y >= dy + 62 && y <= dy + 300 {
                    selected_idx = ((y - (dy + 62)) / 52).max(0) as usize;
                    self.overlay = Some(FilesOverlay::PreviousVersions { node_id, selected_idx });
                } else if (dy + dh - 52..=dy + dh - 14).contains(&y) {
                    if (dx + dw - 196..=dx + dw - 114).contains(&x) {
                        self.overlay = None;
                    } else if (dx + dw - 104..=dx + dw - 22).contains(&x) {
                        if self.engine.restore_version(node_id, selected_idx) {
                            act.toast = Some("Restored previous version".into());
                        }
                        self.overlay = None;
                    }
                }
            }
            FilesOverlay::ConnectServer { mut url_input, mut list_tab, mut show_hint, .. } => {
                let (dx, dy, dw, dh) = (410, 174, 460, 326);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                let input_w = dw - 82;
                let plus_x = dx + 22 + input_w + 8;
                if (plus_x..=plus_x + 30).contains(&x) && (dy + 60..=dy + 92).contains(&y) {
                    if self.netfs.add_favorite(&url_input) {
                        act.toast = Some("Added to Favorite Servers".into());
                    }
                    return act;
                }
                if (dy + 102..=dy + 132).contains(&y) && (dx + 22..=dx + dw - 22).contains(&x) {
                    let tw = (dw - 48) / 3;
                    list_tab = (((x - (dx + 24)) / tw).clamp(0, 2)) as usize;
                    self.overlay = Some(FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg: String::new() });
                    return act;
                }
                let list_y = dy + 138;
                if (list_y..=list_y + 112).contains(&y) && (dx + 22..=dx + dw - 22).contains(&x) {
                    match list_tab {
                        0 => {
                            let idx = ((y - (list_y + 6)) / 26).max(0) as usize;
                            if let Some(fav) = self.netfs.favorite_servers.get(idx).cloned() {
                                url_input = fav;
                            }
                        }
                        1 => {
                            let idx = ((y - (list_y + 6)) / 26).max(0) as usize;
                            if let Some(rec) = self.netfs.recent_servers.get(idx).cloned() {
                                url_input = rec;
                            }
                        }
                        _ => {
                            let idx = ((y - (list_y + 6)) / 34).max(0) as usize;
                            if let Some(cfg) = self.netfs.ssh_configs.get(idx) {
                                url_input = cfg.sftp_url();
                            }
                        }
                    }
                    self.overlay = Some(FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg: String::new() });
                    return act;
                }
                if (dx + 18..=dx + 50).contains(&x) && (dy + dh - 50..=dy + dh - 14).contains(&y) {
                    show_hint = !show_hint;
                    self.overlay = Some(FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg: String::new() });
                    return act;
                }
                if (dy + dh - 50..=dy + dh - 14).contains(&y) {
                    if (dx + dw - 196..=dx + dw - 114).contains(&x) {
                        self.overlay = None;
                    } else if (dx + dw - 104..=dx + dw - 22).contains(&x) {
                        return self.begin_connect_server(&url_input);
                    }
                }
            }
            FilesOverlay::VerifyServerIdentity {
                url_input,
                host,
                port,
                key_type,
                pub_blob,
                mitm_changed,
                ..
            } => {
                let (dx, dy, dw, dh) = (410, 194, 460, if mitm_changed { 276 } else { 248 });
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dy + dh - 50..=dy + dh - 14).contains(&y) {
                    if mitm_changed {
                        if (dx + dw - 110..=dx + dw - 22).contains(&x) {
                            self.overlay = None;
                        }
                    } else if (dx + dw - 236..=dx + dw - 150).contains(&x) {
                        self.overlay = None;
                    } else if (dx + dw - 140..=dx + dw - 22).contains(&x) {
                        self.trust_and_proceed_auth(url_input, host, port, key_type, pub_blob);
                        act.toast = Some("Server identity trusted".into());
                    }
                }
            }
            FilesOverlay::ServerAuth {
                url_input,
                host,
                port,
                mut as_guest,
                user_name,
                mut use_ssh_key,
                password_input,
                passphrase_input,
                mut selected_key_idx,
                mut remember_keychain,
                mut focus_field,
                ..
            } => {
                let (dx, dy, dw, dh) = (410, 164, 460, 344);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dy + 40..=dy + 70).contains(&y) && (dx + 106..=dx + 330).contains(&x) {
                    as_guest = x >= dx + 218;
                    self.overlay = Some(FilesOverlay::ServerAuth {
                        url_input, host, port, as_guest, user_name, use_ssh_key, password_input,
                        passphrase_input, selected_key_idx, remember_keychain, focus_field, error_msg: String::new(),
                    });
                    return act;
                }
                if !as_guest {
                    if (dy + 76..=dy + 108).contains(&y) && (dx + 106..=dx + dw - 22).contains(&x) {
                        focus_field = 0;
                    } else if (dy + 114..=dy + 144).contains(&y) && (dx + 106..=dx + 290).contains(&x) {
                        use_ssh_key = x >= dx + 198;
                    } else if use_ssh_key && (dy + 150..=dy + 206).contains(&y) && (dx + 106..=dx + dw - 22).contains(&x) {
                        if !self.netfs.agent.keys.is_empty() {
                            selected_key_idx = (selected_key_idx + 1) % self.netfs.agent.keys.len();
                        }
                    } else if (dy + 154..=dy + 244).contains(&y) && (dx + 106..=dx + dw - 22).contains(&x) {
                        focus_field = 1;
                    } else if (dy + 250..=dy + 278).contains(&y) && (dx + 106..=dx + 280).contains(&x) {
                        remember_keychain = !remember_keychain;
                    }
                }
                if (dy + dh - 50..=dy + dh - 14).contains(&y) {
                    if (dx + dw - 196..=dx + dw - 114).contains(&x) {
                        self.overlay = None;
                        return act;
                    }
                    if (dx + dw - 104..=dx + dw - 22).contains(&x) {
                        let key_encrypted = use_ssh_key
                            && !as_guest
                            && self
                                .netfs
                                .agent
                                .keys
                                .get(selected_key_idx)
                                .or_else(|| self.netfs.agent.keys.first())
                                .is_some_and(|k| k.encrypted);
                        if key_encrypted && passphrase_input.is_empty() {
                            self.overlay = Some(FilesOverlay::ServerAuth {
                                url_input, host, port, as_guest, user_name, use_ssh_key, password_input,
                                passphrase_input, selected_key_idx, remember_keychain, focus_field: 1,
                                error_msg: "Passphrase required to unlock SSH key".into(),
                            });
                            return act;
                        }
                        return self.complete_server_auth(
                            &url_input,
                            as_guest,
                            &user_name,
                            use_ssh_key,
                            &password_input,
                            selected_key_idx,
                            remember_keychain,
                        );
                    }
                }
                self.overlay = Some(FilesOverlay::ServerAuth {
                    url_input, host, port, as_guest, user_name, use_ssh_key, password_input,
                    passphrase_input, selected_key_idx, remember_keychain, focus_field, error_msg: String::new(),
                });
            }
            FilesOverlay::ConflictDialog { mut apply_to_all } => {
                let (dx, dy, dw, dh) = (450, 230, 380, 206);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dy + 86..=dy + 112).contains(&y) && (dx + 20..=dx + 160).contains(&x) {
                    apply_to_all = !apply_to_all;
                    self.overlay = Some(FilesOverlay::ConflictDialog { apply_to_all });
                } else if (dy + dh - 50..=dy + dh - 14).contains(&y) {
                    let res = if (dx + 20..=dx + 122).contains(&x) {
                        Some(ConflictResolution::KeepBoth)
                    } else if (dx + 132..=dx + 228).contains(&x) {
                        Some(ConflictResolution::Stop)
                    } else if (dx + 238..=dx + 360).contains(&x) {
                        Some(ConflictResolution::Replace)
                    } else {
                        None
                    };
                    if let Some(action) = res {
                        self.engine.resolve_conflict(action, apply_to_all);
                        if self.engine.pending_conflicts.is_empty() {
                            self.overlay = None;
                        }
                        act.toast = Some("Conflict resolved".into());
                    }
                }
            }
            FilesOverlay::SmartEjectAlert(blocked) => {
                let (dx, dy, dw, dh) = (480, 236, 320, 198);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dy + dh - 50..=dy + dh - 14).contains(&y) {
                    if (dx + 18..=dx + 132).contains(&x) {
                        self.overlay = None;
                    } else if (dx + 142..=dx + 302).contains(&x) {
                        let _ = self.engine.try_eject_location(blocked.location_id, true);
                        self.overlay = None;
                        act.toast = Some(format!("Safely ejected “{}”", blocked.volume_name));
                    }
                }
            }
            FilesOverlay::GetInfo { node_id, .. } => {
                let (dx, dy, dw, dh) = (420, 174, 440, 336);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dy + dh - 52..=dy + dh - 14).contains(&y) {
                    if (dx + 22..=dx + 178).contains(&x) {
                        let (cnt, saved) = self.engine.optimize_storage_reflink(node_id);
                        let msg = if cnt > 0 {
                            format!("Optimized {cnt} duplicate file(s) — saved {}", format_bytes_human(saved))
                        } else {
                            "Storage is already optimized (0 duplicates found)".into()
                        };
                        self.overlay = Some(FilesOverlay::GetInfo { node_id, optimize_msg: Some(msg) });
                    } else if (dx + dw - 104..=dx + dw - 22).contains(&x) {
                        self.overlay = None;
                    }
                }
            }
        }
        act
    }

    pub fn on_mouse_move(&mut self, screen_x: i32, screen_y: i32, wx: i32, wy: i32, ww: i32, wh: i32) {
        self.mouse_x = screen_x;
        self.mouse_y = screen_y;

        // Live 60 FPS continuous Bottom Path Bar Icon Size Slider drag!
        if self.dragging_icon_slider {
            let main_w = ww - SIDEBAR_W - 2;
            let mx = screen_x - (wx + SIDEBAR_W + 1);
            let f = ((mx - (main_w - 84)).clamp(0, 68) * 48) / 68;
            self.cur_tab_mut().active_mut().icon_px = 48 + f;
            return;
        }

        // Live Rubber-Band Marquee multi-select inside active pane!
        if let Some((sx, sy)) = self.marquee_start {
            self.marquee_cur = Some((screen_x, screen_y));
            let main_x = wx + SIDEBAR_W + 1;
            let main_w = ww - SIDEBAR_W - 2;
            let cur_y = wy + self.content_top();
            let stage_h = (wy + wh - PATHBAR_H - cur_y).max(80);
            let tab = self.cur_tab();
            let ap = tab.active_pane;
            let (px, pw, mut y0) = if tab.dual_pane {
                let half_w = (main_w - 1) / 2;
                if ap == 0 {
                    (main_x, half_w, cur_y + 24)
                } else {
                    (main_x + half_w + 1, main_w - half_w - 1, cur_y + 24)
                }
            } else {
                (main_x, main_w, cur_y)
            };
            if self.pane_has_ro_banner(ap) {
                y0 += 26;
            }
            let ph = (cur_y + stage_h - y0).max(40);
            let mx0 = sx.min(screen_x);
            let my0 = sy.min(screen_y);
            let mx1 = sx.max(screen_x);
            let my1 = sy.max(screen_y);
            if (mx1 - mx0) > 6 || (my1 - my0) > 6 {
                let items = self.pane_items(ap);
                let mode = self.cur_tab().view_mode;
                let mut hit_ids = Vec::new();
                match mode {
                    FilesViewMode::Icons => {
                        let pane = &self.cur_tab().panes[ap];
                        let ic_sz = pane.icon_px.clamp(48, 96);
                        let cell_w = (ic_sz + 84).max(146);
                        let cell_h = ic_sz + 48;
                        let cols = ((pw - 24) / cell_w).max(2);
        self.last_icon_cols.set(cols as usize);
                        let actual_cell_w = (pw - 24) / cols;
                        let skip_items = pane.scroll_row.saturating_mul(cols as usize);
                        for (ei, &nid) in items.iter().skip(skip_items).enumerate() {
                            let col = (ei as i32) % cols;
                            let row = (ei as i32) / cols;
                            let cx = px + 12 + col * actual_cell_w;
                            let cy = y0 + 14 + row * cell_h;
                            if cy + cell_h - 14 > y0 + ph {
                                break;
                            }
                            if cx + actual_cell_w - 6 >= mx0 && cx + 6 <= mx1 && cy + cell_h - 8 >= my0 && cy <= my1 {
                                hit_ids.push(nid);
                            }
                        }
                    }
                    FilesViewMode::List => {
                        let start = self.cur_tab().panes[ap].scroll_row;
                        let max_rows = ((ph - 30) / 30).max(1) as usize;
                        for (vi, &nid) in items.iter().skip(start).take(max_rows).enumerate() {
                            let ry = y0 + 28 + (vi as i32) * 30;
                            if ry + 28 >= my0 && ry <= my1 && px + pw >= mx0 && px <= mx1 {
                                hit_ids.push(nid);
                            }
                        }
                    }
                    _ => {}
                }
                self.cur_tab_mut().panes[ap].selected_ids = hit_ids;
            }
        }

        // Track Quick Actions hover cascade inside context menu (auto-close when moving to other rows!)
        if self.ctx_menu.open
            && let Some(nid) = self.ctx_menu.target_node
        {
            let mx = self.ctx_menu.x;
            let my = self.ctx_menu.y;
            let mw = 224;
            let on_qa_row = (mx..=mx + mw).contains(&screen_x) && (my + 170..=my + 194).contains(&screen_y);
            if on_qa_row {
                self.ctx_menu.quick_actions_open = true;
            } else if self.ctx_menu.quick_actions_open {
                let actions = self.quick_action_items(nid);
                let sw = 188;
                let sh = 12 + (actions.len() as i32) * 26;
                let sx = if mx + mw + sw + 8 < crate::gfx::view_w() as i32 { mx + mw + 4 } else { mx - sw - 4 };
                let sy = (my + 166).clamp(36, crate::gfx::view_h() as i32 - sh - 86);
                let in_sub = (sx - 6..=sx + sw).contains(&screen_x) && (sy..=sy + sh).contains(&screen_y);
                let in_menu_other_row = (mx..=mx + mw).contains(&screen_x) && (my..=my + 312).contains(&screen_y);
                if !in_sub && in_menu_other_row {
                    self.ctx_menu.quick_actions_open = false;
                }
            }
        }

        // Spring-loaded tab hover tracking, 5px drag threshold, and real drop-target resolution (Sidebar / Breadcrumbs / Same-Pane Folders / Dual Pane!)
        let drag_moved = if let Some(ref mut dg) = self.drag {
            if !dg.moved
                && ((screen_x - dg.origin_x).abs() > 5 || (screen_y - dg.origin_y).abs() > 5)
            {
                dg.moved = true;
            }
            if dg.moved && self.tabs.len() > 1 {
                let ty = wy + TOOLBAR_H;
                if (ty..=ty + TABBAR_H).contains(&screen_y) && screen_x > wx + SIDEBAR_W {
                    let mw = ww - SIDEBAR_W - 2;
                    let n = self.tabs.len() as i32;
                    let avail = (mw - 34).max(48);
                    let tw = (avail / n).clamp(48, 220).min(avail / n);
                    let ti = ((screen_x - (wx + SIDEBAR_W + 1)) / tw).clamp(0, n - 1) as usize;
                    if ti != self.active_tab {
                        dg.hover_tab = Some(ti);
                    }
                } else {
                    dg.hover_tab = None;
                }
            }
            dg.moved
        } else {
            false
        };

        if drag_moved {
            let drag_ids = self.drag.as_ref().map(|d| d.node_ids.clone()).unwrap_or_default();
            let rx = screen_x - wx;
            let ry = screen_y - wy;
            let main_w = ww - SIDEBAR_W - 2;
            let mx = rx - (SIDEBAR_W + 1);
            let mut resolved_target: Option<NodeId> = None;

            // 1. Sidebar Favorites / Locations / Trash drop targets
            if (8..=SIDEBAR_W - 8).contains(&rx) {
                resolved_target = self
                    .sidebar_drop_rects
                    .borrow()
                    .iter()
                    .find(|(y0, y1, _)| screen_y >= *y0 && screen_y <= *y1)
                    .map(|(_, _, fid)| *fid);
            }
            // 2. Specific Bottom Path Bar breadcrumb drop target
            else if mx >= 0 && mx <= main_w && ry >= wh - PATHBAR_H && ry <= wh {
                resolved_target = self
                    .path_crumbs
                    .borrow()
                    .iter()
                    .find(|(x0, x1, _)| (x0 - 4..=x1 + 4).contains(&mx))
                    .map(|(_, _, cid)| *cid);
            }
            // 3. Same-pane hovered folder item OR opposite Dual-Pane folder
            else if mx >= 0 && mx <= main_w && ry > self.content_top() && ry < wh - PATHBAR_H {
                let y_cursor = self.content_top();
                let stage_h = (wh - PATHBAR_H - y_cursor).max(80);
                let (pane_idx, pane_x, pane_w, local_y_off) = if self.cur_tab().dual_pane {
                    let half_w = (main_w - 1) / 2;
                    if mx < half_w {
                        (0, 0, half_w, 24)
                    } else {
                        (1, half_w + 1, main_w - half_w - 1, 24)
                    }
                } else {
                    (self.cur_tab().active_pane, 0, main_w, 0)
                };
                let pmx = mx - pane_x;
                let pmy = ry - y_cursor - local_y_off;
                if let Some(hit_id) = self.hit_test_pane(pane_idx, pmx, pmy, pane_w, stage_h - local_y_off, 0)
                    && !drag_ids.contains(&hit_id)
                    && self.engine.nodes.get(&hit_id).is_some_and(|n| n.is_dir())
                {
                    resolved_target = Some(hit_id);
                } else if self.cur_tab().dual_pane && pane_idx != self.cur_tab().active_pane {
                    resolved_target = Some(self.active_folder_id(pane_idx));
                }
            }

            if let Some(ref mut dg) = self.drag
                && dg.hover_target != resolved_target
            {
                dg.hover_target = resolved_target;
                dg.hover_ms = 0;
            }
        }
    }

    pub fn on_mouse_up(&mut self, screen_x: i32, screen_y: i32, wx: i32, wy: i32, ww: i32, wh: i32) -> FilesAction {
        let mut act = FilesAction::default();
        self.dragging_icon_slider = false;
        self.marquee_start = None;
        self.marquee_cur = None;

        // Complete drag-and-drop onto Sidebar folder/Trash, Same-Pane subfolder, Path Bar breadcrumb, OR Dual Pane!
        if let Some(dg) = self.drag.take()
            && dg.moved
        {
            let rx = screen_x - wx;
            let ry = screen_y - wy;
            let main_w = ww - SIDEBAR_W - 2;
            let mx = rx - (SIDEBAR_W + 1);
            let mut drop_dst = dg.hover_target;
            if drop_dst.is_none() && mx >= 0 && mx <= main_w && ry >= wh - PATHBAR_H && ry <= wh {
                drop_dst = self
                    .path_crumbs
                    .borrow()
                    .iter()
                    .find(|(x0, x1, _)| (x0 - 4..=x1 + 4).contains(&mx))
                    .map(|(_, _, cid)| *cid)
                    .or_else(|| {
                        if let PaneSource::Folder(fid) = self.cur_tab().active().source {
                            let chain = self.engine.path_chain(fid);
                            if chain.len() >= 2 { Some(chain[chain.len() - 2].0) } else { None }
                        } else {
                            None
                        }
                    });
            }
            if let Some(dst_id) = drop_dst {
                if dst_id == self.engine.trash_id {
                    self.engine.move_to_trash(&dg.node_ids);
                    act.toast = Some(format!("Moved {} item(s) to Trash", dg.node_ids.len()));
                } else if !dg.node_ids.contains(&dst_id) {
                    let dst_name = self
                        .engine
                        .nodes
                        .get(&dst_id)
                        .map(|n| n.name.clone())
                        .unwrap_or_else(|| String::from("folder"));
                    let (ok, conf) = self.engine.transfer_items(&dg.node_ids, dst_id, true);
                    if conf > 0 {
                        self.close_popovers_for_modal();
                        self.overlay = Some(FilesOverlay::ConflictDialog { apply_to_all: false });
                    } else if ok > 0 {
                        act.toast = Some(format!("Moved {ok} item(s) -> “{dst_name}”"));
                    }
                }
            }
        }
        act
    }

    pub fn on_key_char(&mut self, ch: u32) -> FilesAction {
        let mut act = FilesAction::default();
        let is_printable_unicode = |c: u32| {
            c == 0xE020
                || (0x20..=0x7E).contains(&c)
                || (c >= 0xA0 && !(0xE000..=0xF8FF).contains(&c))
        };
        let to_text_char = |c: u32| -> Option<char> {
            if c == 0xE020 { Some(' ') } else { char::from_u32(c) }
        };

        // Escape cancels everything cleanly (with smooth spring zoom-out for SpacePreview!)
        if ch == 27 {
            if matches!(self.overlay, Some(FilesOverlay::SpacePreview { .. })) {
                self.close_space_preview_animated();
            } else {
                self.overlay = None;
            }
            self.ctx_menu.open = false;
            self.ctx_menu.quick_actions_open = false;
            self.drag = None;
            self.dragging_icon_slider = false;
            self.renaming_node = None;
            self.rename_select_all = false;
            self.transfers_popover_open = false;
            self.history_popover_open = false;
            self.search_focused = false;
            return act;
        }

        // Active Modal Overlays ALWAYS intercept keys BEFORE global Files shortcuts (so F2/Cmd+Z/Cmd+1..4 never leak behind modals!)
        if let Some(ov) = self.overlay.clone() {
            match ov {
                FilesOverlay::BatchRename { ids, mode_idx, mut find_text, mut replace_text, mut base_text, as_prefix } => {
                    if ch == 13 {
                        let mode = match mode_idx {
                            1 => BatchRenameMode::ReplaceText { find: find_text, replace: replace_text },
                            2 => BatchRenameMode::AddText { text: base_text, as_prefix },
                            _ => BatchRenameMode::FormatCounter { base: base_text, start_num: 1, zero_pad: 3 },
                        };
                        let n = self.engine.apply_batch_rename(&ids, &mode);
                        self.overlay = None;
                        act.toast = Some(format!("Renamed {n} items (Cmd+Z to undo)"));
                        return act;
                    } else if ch == 9 && mode_idx == 1 {
                        self.batch_rename_field = 1 - self.batch_rename_field;
                    } else if ch == 8 {
                        if mode_idx == 1 {
                            if self.batch_rename_field == 0 {
                                find_text.pop();
                            } else {
                                replace_text.pop();
                            }
                        } else {
                            base_text.pop();
                        }
                    } else if is_printable_unicode(ch) && let Some(c) = to_text_char(ch) {
                        if mode_idx == 1 {
                            if self.batch_rename_field == 0 && find_text.chars().count() < 28 {
                                find_text.push(c);
                            } else if self.batch_rename_field == 1 && replace_text.chars().count() < 28 {
                                replace_text.push(c);
                            }
                        } else if base_text.chars().count() < 28 {
                            base_text.push(c);
                        }
                    }
                    self.overlay = Some(FilesOverlay::BatchRename { ids, mode_idx, find_text, replace_text, base_text, as_prefix });
                    return act;
                }
                FilesOverlay::ConnectServer { mut url_input, list_tab, show_hint, .. } => {
                    if ch == 13 {
                        return self.begin_connect_server(&url_input);
                    } else if ch == 8 {
                        url_input.pop();
                        self.overlay = Some(FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg: String::new() });
                    } else if is_printable_unicode(ch) && url_input.len() < 54 && let Some(c) = to_text_char(ch) {
                        url_input.push(c);
                        self.overlay = Some(FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg: String::new() });
                    }
                    return act;
                }
                FilesOverlay::VerifyServerIdentity { url_input, host, port, key_type, pub_blob, mitm_changed, .. } => {
                    if ch == 13 && !mitm_changed {
                        self.trust_and_proceed_auth(url_input, host, port, key_type, pub_blob);
                        act.toast = Some("Server identity trusted".into());
                    }
                    return act;
                }
                FilesOverlay::ServerAuth {
                    url_input, host, port, as_guest, mut user_name, use_ssh_key,
                    mut password_input, mut passphrase_input, selected_key_idx, remember_keychain, mut focus_field, ..
                } => {
                    if ch == 9 && !as_guest {
                        focus_field = 1 - focus_field;
                    } else if ch == 13 {
                        let key_encrypted = use_ssh_key
                            && !as_guest
                            && self
                                .netfs
                                .agent
                                .keys
                                .get(selected_key_idx)
                                .or_else(|| self.netfs.agent.keys.first())
                                .is_some_and(|k| k.encrypted);
                        if key_encrypted && passphrase_input.is_empty() {
                            self.overlay = Some(FilesOverlay::ServerAuth {
                                url_input, host, port, as_guest, user_name, use_ssh_key,
                                password_input, passphrase_input, selected_key_idx, remember_keychain,
                                focus_field: 1, error_msg: "Passphrase required to unlock SSH key".into(),
                            });
                            return act;
                        }
                        return self.complete_server_auth(
                            &url_input, as_guest, &user_name, use_ssh_key,
                            &password_input, selected_key_idx, remember_keychain,
                        );
                    } else if ch == 8 {
                        if focus_field == 0 {
                            user_name.pop();
                        } else if use_ssh_key {
                            passphrase_input.pop();
                        } else {
                            password_input.pop();
                        }
                    } else if is_printable_unicode(ch) && let Some(c) = to_text_char(ch) {
                        if focus_field == 0 && user_name.len() < 28 {
                            user_name.push(c);
                        } else if use_ssh_key && passphrase_input.len() < 28 {
                            passphrase_input.push(c);
                        } else if !use_ssh_key && password_input.len() < 28 {
                            password_input.push(c);
                        }
                    }
                    self.overlay = Some(FilesOverlay::ServerAuth {
                        url_input, host, port, as_guest, user_name, use_ssh_key,
                        password_input, passphrase_input, selected_key_idx, remember_keychain,
                        focus_field, error_msg: String::new(),
                    });
                    return act;
                }
                FilesOverlay::SpacePreview { node_id, .. } => {
                    if ch == 0xE020 {
                        return act;
                    }
                    if ch == 32 {
                        self.close_space_preview_animated();
                        return act;
                    }
                    if ch == 16 || ch == 17 || ch == 18 || ch == 19 {
                        let items = self.pane_items(self.cur_tab().active_pane);
                        if let Some(pos) = items.iter().position(|&id| id == node_id) {
                            let next_pos = if ch == 16 || ch == 18 {
                                pos.saturating_sub(1)
                            } else {
                                (pos + 1).min(items.len().saturating_sub(1))
                            };
                            let next_id = items[next_pos];
                            self.cur_tab_mut().active_mut().selected_ids = vec![next_id];
                            self.overlay = Some(FilesOverlay::SpacePreview {
                                node_id: next_id,
                                zoom_pct: 100,
                                pdf_page: 0,
                                audio_playing: false,
                                audio_pct: 28,
                            });
                        }
                    }
                    return act;
                }
                _ => return act,
            }
        }

        // Inline Stem-Only Rename Input (checked BEFORE global shortcuts so typing/F2/arrows work cleanly!)
        if self.renaming_node.is_some() {
            if ch == 13 {
                if let Some(msg) = self.commit_inline_rename() {
                    act.toast = Some(msg);
                }
            } else if ch == 8 || ch == 0xE01C {
                if self.rename_select_all {
                    self.rename_stem_buf.clear();
                    self.rename_select_all = false;
                } else {
                    self.rename_stem_buf.pop();
                }
            } else if ch == 18 || ch == 19 {
                self.rename_select_all = false;
            } else if is_printable_unicode(ch)
                && let Some(c) = to_text_char(ch)
            {
                if self.rename_select_all {
                    self.rename_stem_buf.clear();
                    self.rename_select_all = false;
                }
                if self.rename_stem_buf.chars().count() < 48 {
                    self.rename_stem_buf.push(c);
                }
            }
            return act;
        }

        // Search Input (checked BEFORE global shortcuts!)
        if self.search_focused {
            if ch == 13 {
                self.search_focused = false;
                let items = self.pane_items(self.cur_tab().active_pane);
                if let Some(&first) = items.first() {
                    self.cur_tab_mut().active_mut().selected_ids = vec![first];
                }
            } else if ch == 8 {
                self.search_query.pop();
            } else if is_printable_unicode(ch)
                && self.search_query.chars().count() < 44
                && let Some(c) = to_text_char(ch)
            {
                self.search_query.push(c);
            }
            return act;
        }

        // Global Files Shortcuts
        match ch {
            0xE001 => { self.set_view_mode(FilesViewMode::Icons); return act; }
            0xE002 => { self.set_view_mode(FilesViewMode::List); return act; }
            0xE003 => { self.set_view_mode(FilesViewMode::Columns); return act; }
            0xE004 => { self.set_view_mode(FilesViewMode::Gallery); return act; }
            0xE014 => {
                let fid = self.active_folder_id(self.cur_tab().active_pane);
                self.open_new_tab(fid);
                return act;
            }
            0xE015 => {
                self.toggle_dual_pane();
                return act;
            }
            0xE016 => {
                self.open_connect_server();
                return act;
            }
            0xE017 => {
                if let Some(msg) = self.engine.undo() {
                    act.toast = Some(msg);
                }
                return act;
            }
            0xE018 => {
                if let Some(msg) = self.engine.redo() {
                    act.toast = Some(msg);
                }
                return act;
            }
            0xE019 => {
                self.engine.show_hidden = !self.engine.show_hidden;
                return act;
            }
            0xE01A => {
                if let Some(nid) = self.cur_tab().active().primary_selected() {
                    self.begin_inline_rename(nid);
                }
                return act;
            }
            0xE023 => {
                self.search_focused = true;
                return act;
            }
            0xE03A => {
                let all = self.pane_items(self.cur_tab().active_pane);
                self.cur_tab_mut().active_mut().selected_ids = all;
                return act;
            }
            0xE01C => {
                let sel = self.cur_tab().active().selected_ids.clone();
                let in_trash = self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id);
                if !sel.is_empty() {
                    if in_trash {
                        let mut removed = 0usize;
                        for id in &sel {
                            if self.engine.nodes.remove(id).is_some() {
                                removed += 1;
                            }
                        }
                        self.cur_tab_mut().active_mut().selected_ids.clear();
                        if removed > 0 {
                            act.toast = Some(format!("Permanently deleted {removed} item(s)"));
                        }
                    } else {
                        let moved = self.engine.move_to_trash(&sel);
                        self.cur_tab_mut().active_mut().selected_ids.clear();
                        if moved > 0 {
                            act.toast = Some(if moved == 1 {
                                "Moved to Trash (Cmd+Z to undo)".into()
                            } else {
                                format!("Moved {moved} items to Trash")
                            });
                        }
                    }
                }
                return act;
            }
            _ => {}
        }

        // Ignore held/auto-repeated Space (`0xE020`) outside text fields so Preview NEVER flickers!
        if ch == 0xE020 {
            return act;
        }

        // Backspace navigates up to parent folder!
        if ch == 8 {
            if let PaneSource::Folder(fid) = self.cur_tab().active().source
                && let Some(pid) = self.engine.nodes.get(&fid).and_then(|n| n.parent_id)
            {
                self.open_folder_direct(pid);
                self.cur_tab_mut().active_mut().selected_ids = vec![fid];
            }
            return act;
        }

        // Tab switches active Dual Pane!
        if ch == 9 && self.cur_tab().dual_pane {
            let t = self.cur_tab_mut();
            t.active_pane = 1 - t.active_pane;
            return act;
        }

        // Fresh Space opens rich Preview!
        if ch == 32 {
            self.open_space_preview();
            return act;
        }

        // Enter opens the selected folder or file (F2 renames)!
        if ch == 13 {
            if let Some(nid) = self.cur_tab().active().primary_selected() {
                return self.activate_node(nid);
            }
            return act;
        }

        // Arrow Keys (`16`=Up, `17`=Down, `18`=Left, `19`=Right) for Miller Columns / Icons / List / Gallery!
        if (16..=19).contains(&ch) {
            let ap = self.cur_tab().active_pane;
            let mode = self.cur_tab().view_mode;
            let items = self.pane_items(ap);
            if ch == 18 && mode == FilesViewMode::Columns {
                if let PaneSource::Folder(fid) = self.cur_tab().active().source
                    && let Some(pid) = self.engine.nodes.get(&fid).and_then(|n| n.parent_id)
                {
                    self.open_folder_direct(pid);
                    self.cur_tab_mut().active_mut().selected_ids = vec![fid];
                }
                return act;
            }
            if ch == 19 && mode == FilesViewMode::Columns {
                if let Some(nid) = self.cur_tab().active().primary_selected()
                    && self.engine.nodes.get(&nid).is_some_and(|n| n.is_dir())
                {
                    self.open_folder_direct(nid);
                }
                return act;
            }
            if !items.is_empty() {
                let cur_pos = self
                    .cur_tab()
                    .active()
                    .primary_selected()
                    .and_then(|s| items.iter().position(|&id| id == s));
                let cols = if mode == FilesViewMode::Icons {
                    self.last_icon_cols.get().max(1)
                } else {
                    1
                };
                let next_pos = match (cur_pos, ch) {
                    (Some(p), 16) => p.saturating_sub(cols),
                    (Some(p), 17) => (p + cols).min(items.len() - 1),
                    (Some(p), 18) => p.saturating_sub(1),
                    (Some(p), 19) => (p + 1).min(items.len() - 1),
                    _ => 0,
                };
                self.cur_tab_mut().active_mut().selected_ids = vec![items[next_pos]];
            }
            return act;
        }

        // Type-Ahead Select (e.g. typing "de" jumps straight to "Design Notes.md"!)
        if (0x21..=0x7E).contains(&ch) && let Some(c) = char::from_u32(ch) {
            self.type_ahead_buf.push(c.to_ascii_lowercase());
            self.type_ahead_ms = 1100;
            let ap = self.cur_tab().active_pane;
            let items = self.pane_items(ap);
            if let Some(&hit) = items.iter().find(|&&id| {
                self.engine
                    .nodes
                    .get(&id)
                    .is_some_and(|n| n.name.to_ascii_lowercase().starts_with(&self.type_ahead_buf))
            }) {
                self.cur_tab_mut().active_mut().selected_ids = vec![hit];
            }
        }
        act
    }
}

/// Deterministic unique photographic/artistic pixel thumbnail renderer for EVERY image file
/// across `Files` (Icons, List `19px`, Miller Columns `18px`, Gallery, `Space` Preview) AND `Desktop`.
///
/// Each filename deterministically maps to a rich, unmistakable miniature scene (Bosphorus Sunset,
/// Alpine Twilight Mountains, Emerald Glass Prism, Amethyst Aurora Nebula, Arctic Midnight Moon,
/// or Obsidian Sapphire Silk) with authentic `0°/90°/180°/270°` rotation and a crisp macOS glass frame!
#[allow(clippy::too_many_arguments)]
pub fn draw_image_artwork(
    fb: &mut [u8],
    name: &str,
    accent: u32,
    rot_deg: u16,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    corner_r: f32,
) {
    if w < 6 || h < 6 {
        return;
    }

    // Determine distinct scene ID from filename so every image has its OWN recognizable artwork!
    let low = name.to_ascii_lowercase();
    let scene: u8 = if low.contains("sunset") || low.contains("istanbul") {
        0 // Warm Crimson-Gold Bosphorus Sunset + Skyline
    } else if low.contains("render_01") || low.contains("alpine") {
        1 // Alpine Twilight Mountain Peaks + Golden Horizon
    } else if low.contains("render_02") || low.contains("prism") || low.contains("emerald") {
        2 // Emerald Glass Crystal Prism + Refraction Beams
    } else if low.contains("render_03") || low.contains("aurora") || low.contains("nebula") {
        3 // Amethyst Aurora Nebula + Starfield
    } else if low.contains("midnight") || low.contains("horizon") || low.contains("ocean") {
        4 // Arctic Midnight Crescent Moon & Shimmering Sea
    } else if low.contains("studio preview") || low.contains("desk") || low.contains("wallpaper") {
        5 // Obsidian Sapphire Studio Silk Ribbon & Frosted Sphere
    } else {
        // Deterministic hash for any user-created / converted / virtualized image file
        let mut hsh = 2166136261u32;
        for b in low.bytes() {
            hsh ^= b as u32;
            hsh = hsh.wrapping_mul(16777619);
        }
        (hsh % 6) as u8
    };

    // Subtle photo matte border for medium/large thumbnails; edge-to-edge rounded icon for mini rows
    let matte = if w >= 36 && h >= 36 { 2 } else { 0 };
    if matte > 0 {
        fill_rounded_rect(fb, x, y, w, h, corner_r, 0xEAEAF0, 232);
    }
    let ix = x + matte;
    let iy = y + matte;
    let iw = (w - matte * 2).max(4);
    let ih = (h - matte * 2).max(4);
    let r = (corner_r - matte as f32 * 0.5).max(2.0);
    let rot = (rot_deg % 360) / 90;

    let ar = ((accent >> 16) & 0xFF) as f32;
    let ag = ((accent >> 8) & 0xFF) as f32;
    let ab = (accent & 0xFF) as f32;

    let x0 = ix.max(0);
    let y0 = iy.max(0);
    let x1 = (ix + iw).min(crate::gfx::view_w() as i32);
    let y1 = (iy + ih).min(crate::gfx::view_h() as i32);
    let half_w = (iw as f32) * 0.5;
    let half_h = (ih as f32) * 0.5;
    let cx_f = (ix as f32) + half_w;
    let cy_f = (iy as f32) + half_h;

    for py in y0..y1 {
        let vf_raw = ((py - iy) as f32 + 0.5) / (ih as f32);
        let dy_box = ((py as f32 + 0.5) - cy_f).abs() - (half_h - r);
        for px in x0..x1 {
            let dx_box = ((px as f32 + 0.5) - cx_f).abs() - (half_w - r);
            let sdf = (dx_box.max(0.0).hypot(dy_box.max(0.0))) + dx_box.max(dy_box).min(0.0) - r;
            if sdf > 0.75 {
                continue;
            }
            let cov = (0.75 - sdf).clamp(0.0, 1.0);

            let uf_raw = ((px - ix) as f32 + 0.5) / (iw as f32);
            // Apply exact 90-degree clockwise/CCW image rotation around center
            let (u, v) = match rot {
                1 => (vf_raw, 1.0 - uf_raw),
                2 => (1.0 - uf_raw, 1.0 - vf_raw),
                3 => (1.0 - vf_raw, uf_raw),
                _ => (uf_raw, vf_raw),
            };

            let (mut cr, mut cg, mut cb) = match scene {
                // Scene 0: Warm Crimson-Gold Bosphorus Sunset & Shimmering Water
                0 => {
                    if v < 0.62 {
                        let t = v / 0.62;
                        let mut r0 = 32.0 + t * 212.0;
                        let mut g0 = 24.0 + t * t * 128.0;
                        let mut b0 = 64.0 + (1.0 - t) * 72.0 - t * 22.0;
                        // Glowing Sun disc at (0.56, 0.44)
                        let sd = ((u - 0.56) * 1.15).hypot(v - 0.44);
                        if sd < 0.13 {
                            r0 = 255.0;
                            g0 = 236.0;
                            b0 = 172.0;
                        } else {
                            let halo = (1.0 - (sd * 2.3).min(1.0)).powi(2);
                            r0 += halo * 75.0;
                            g0 += halo * 52.0;
                            b0 += halo * 16.0;
                        }
                        // Dark foreground coastal ridge & dome silhouette near horizon
                        let ridge = 0.62
                            - 0.065 * (-(u - 0.24).powi(2) * 32.0).exp()
                            - 0.095 * (-(u - 0.28).powi(2) * 280.0).exp()
                            - 0.05 * (-(u - 0.80).powi(2) * 18.0).exp();
                        if v > ridge {
                            (22.0, 18.0, 32.0)
                        } else {
                            (r0, g0, b0)
                        }
                    } else {
                        // Deep dusk ocean + golden sun-path reflection ripples
                        let wt = (v - 0.62) / 0.38;
                        let shimmer = (1.0 - ((u - 0.56).abs() / (0.06 + wt * 0.16)).min(1.0)).powi(2);
                        let wave = 0.55 + 0.45 * ((v * 52.0 + u * 8.0).sin());
                        let r0 = 24.0 + (1.0 - wt) * 54.0 + shimmer * wave * 205.0;
                        let g0 = 22.0 + (1.0 - wt) * 28.0 + shimmer * wave * 145.0;
                        let b0 = 46.0 + wt * 14.0 + shimmer * wave * 42.0;
                        (r0, g0, b0)
                    }
                }
                // Scene 1: Alpine Twilight Mountain Peaks + Snow Ridges + Mirror Lake
                1 => {
                    let peak1 = 0.58 - 0.24 * (1.0 - ((u - 0.30).abs() * 3.4).min(1.0))
                        - 0.14 * (1.0 - ((u - 0.72).abs() * 3.8).min(1.0));
                    let peak2 = 0.68 - 0.20 * (1.0 - ((u - 0.54).abs() * 3.0).min(1.0));
                    if v < peak1.min(peak2) {
                        // Crisp twilight sapphire-to-peach sky
                        let t = (v / 0.60).clamp(0.0, 1.0);
                        let r0 = 18.0 + t * t * 140.0;
                        let g0 = 32.0 + t * 98.0;
                        let b0 = 78.0 + (1.0 - t) * 76.0 + t * 54.0;
                        (r0, g0, b0)
                    } else if v < 0.72 {
                        if v < peak2 {
                            // Far sunlit snow-capped ridge
                            let snow = if v - peak1 < 0.055 { 1.0 } else { 0.0 };
                            let lit = if u > 0.30 && u < 0.50 || u > 0.72 { 1.15 } else { 0.78 };
                            (
                                (52.0 + snow * 175.0) * lit,
                                (74.0 + snow * 165.0) * lit,
                                (118.0 + snow * 130.0) * lit,
                            )
                        } else {
                            // Near dramatic alpine peak
                            let snow = if v - peak2 < 0.045 { 1.0 } else { 0.0 };
                            let lit = if u > 0.54 { 1.18 } else { 0.72 };
                            (
                                (30.0 + snow * 188.0) * lit,
                                (44.0 + snow * 176.0) * lit,
                                (76.0 + snow * 145.0) * lit,
                            )
                        }
                    } else {
                        // Calm alpine reflection lake
                        let lt = (v - 0.72) / 0.28;
                        let ripple = 0.92 + 0.08 * (v * 64.0).sin();
                        (
                            (28.0 + (1.0 - lt) * 44.0) * ripple,
                            (58.0 + (1.0 - lt) * 62.0) * ripple,
                            (104.0 + (1.0 - lt) * 68.0) * ripple,
                        )
                    }
                }
                // Scene 2: Emerald Glass Crystal Prism + Volumetric Light Refraction
                2 => {
                    let diag1 = ((u * 0.85 - v * 0.65) + 0.08).abs();
                    let diag2 = ((u * 0.55 + v * 0.85) - 0.72).abs();
                    let beam1 = (1.0 - (diag1 * 3.8).min(1.0)).powi(2);
                    let beam2 = (1.0 - (diag2 * 4.5).min(1.0)).powi(2);
                    // Crisp glass triangle facet in center
                    let in_tri = v > 0.24 && v < 0.76 && (u - 0.5).abs() < (v - 0.24) * 0.62;
                    let edge = ((u - 0.5).abs() - (v - 0.24) * 0.62).abs();
                    let rim = if v > 0.23 && v < 0.77 && edge < 0.025 { 1.0 } else { 0.0 };
                    let mut r0 = 10.0 + beam1 * 28.0 + beam2 * 64.0;
                    let mut g0 = 26.0 + beam1 * 176.0 + beam2 * 130.0;
                    let mut b0 = 24.0 + beam1 * 124.0 + beam2 * 168.0;
                    if in_tri {
                        r0 += 28.0 + (0.76 - v) * 68.0;
                        g0 += 82.0 + (1.0 - u) * 58.0;
                        b0 += 76.0 + u * 86.0;
                    }
                    r0 += rim * 160.0;
                    g0 += rim * 220.0;
                    b0 += rim * 195.0;
                    (r0, g0, b0)
                }
                // Scene 3: Amethyst Aurora Nebula + Twinkling Starfield
                3 => {
                    let wave1 = 0.42 + 0.16 * (u * 5.2 - 0.5).sin();
                    let wave2 = 0.58 - 0.14 * (u * 4.1 + 1.1).cos();
                    let cur1 = (1.0 - ((v - wave1).abs() * 3.4).min(1.0)).powi(2);
                    let cur2 = (1.0 - ((v - wave2).abs() * 3.2).min(1.0)).powi(2);
                    let core = (1.0 - (u - 0.52).hypot(v - 0.48) * 1.65).clamp(0.0, 1.0).powi(2);
                    let mut r0 = 18.0 + cur1 * 178.0 + cur2 * 82.0 + core * 76.0;
                    let mut g0 = 14.0 + cur1 * 56.0 + cur2 * 138.0 + core * 36.0;
                    let mut b0 = 42.0 + cur1 * 210.0 + cur2 * 192.0 + core * 98.0;
                    // Subtle deterministic star sparkles
                    let star_hash = ((px as u32).wrapping_mul(374761393) ^ (py as u32).wrapping_mul(668265263)) & 0x3FF;
                    if star_hash == 7 && v < 0.78 {
                        r0 = 250.0;
                        g0 = 246.0;
                        b0 = 255.0;
                    }
                    (r0, g0, b0)
                }
                // Scene 4: Arctic Midnight Crescent Moon & Calm Indigo Sea
                4 => {
                    if v < 0.64 {
                        let t = v / 0.64;
                        let mut r0 = 12.0 + t * 26.0;
                        let mut g0 = 18.0 + t * 44.0;
                        let mut b0 = 42.0 + t * 68.0;
                        // Silver-white crescent moon at (0.70, 0.28)
                        let md = (u - 0.70).hypot(v - 0.28);
                        let shadow_d = (u - 0.745).hypot(v - 0.255);
                        if md < 0.115 && shadow_d > 0.095 {
                            r0 = 242.0;
                            g0 = 246.0;
                            b0 = 255.0;
                        } else {
                            let glow = (1.0 - (md * 2.8).min(1.0)).powi(2);
                            r0 += glow * 58.0;
                            g0 += glow * 78.0;
                            b0 += glow * 112.0;
                        }
                        // Soft icy iceberg ridge on horizon
                        let ice = 0.64 - 0.07 * (1.0 - ((u - 0.26).abs() * 5.0).min(1.0));
                        if v > ice {
                            (64.0, 92.0, 128.0)
                        } else {
                            (r0, g0, b0)
                        }
                    } else {
                        let wt = (v - 0.64) / 0.36;
                        let moon_col = (1.0 - ((u - 0.70).abs() / (0.04 + wt * 0.14)).min(1.0)).powi(2);
                        let wv = 0.55 + 0.45 * (v * 58.0).sin();
                        (
                            14.0 + moon_col * wv * 155.0,
                            26.0 + (1.0 - wt) * 28.0 + moon_col * wv * 175.0,
                            54.0 + (1.0 - wt) * 34.0 + moon_col * wv * 205.0,
                        )
                    }
                }
                // Scene 5: Obsidian Studio Silk Ribbon & Frosted Bokeh Sphere
                _ => {
                    let ribbon = 0.52 + 0.22 * (u * 3.8 - 0.7).sin() - 0.08 * u;
                    let dr = (v - ribbon).abs();
                    let fold = (1.0 - (dr * 3.4).min(1.0)).powi(2);
                    let sheen = (1.0 - (dr * 10.5).min(1.0)).powi(3);
                    let orb_d = (u - 0.34).hypot(v - 0.36);
                    let orb = if orb_d < 0.16 {
                        (1.0 - orb_d / 0.16).powf(0.6)
                    } else {
                        0.0
                    };
                    let r0 = 16.0 + fold * (ar * 0.38 + 24.0) + sheen * 110.0 + orb * 145.0;
                    let g0 = 18.0 + fold * (ag * 0.56 + 38.0) + sheen * 155.0 + orb * 175.0;
                    let b0 = 28.0 + fold * (ab * 0.85 + 56.0) + sheen * 225.0 + orb * 230.0;
                    (r0, g0, b0)
                }
            };

            // Subtle inner glass highlight along top edge for photographic depth
            if vf_raw < 0.08 {
                let top_hi = (1.0 - vf_raw / 0.08) * 24.0;
                cr += top_hi;
                cg += top_hi;
                cb += top_hi;
            }

            let nr = cr.clamp(0.0, 255.0) as u8;
            let ng = cg.clamp(0.0, 255.0) as u8;
            let nb = cb.clamp(0.0, 255.0) as u8;
            let a8 = if cov >= 0.99 { 255 } else { (cov * 255.0).round().clamp(0.0, 255.0) as u8 };
            crate::gfx::put_px_logical(fb, px, py, nr, ng, nb, a8);
        }
    }

    draw_rounded_border(fb, x, y, w, h, corner_r, 0xFFFFFF, if matte > 0 { 42 } else { 32 });
}
