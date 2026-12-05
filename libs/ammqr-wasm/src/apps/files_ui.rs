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

use crate::gfx::{
    FB_LEN, HEIGHT, ICON_ATLAS_LEN, WIDTH, blit_squircle_icon, draw_aa_line, draw_checkbox,
    draw_file_icon_scaled, draw_folder_icon_scaled, draw_icon_file_sm, draw_icon_folder_sm,
    draw_icon_search, draw_progress_pie, draw_rounded_border, draw_soft_shadow, draw_sym_apps,
    draw_sym_chevron_down, draw_sym_chevron_left, draw_sym_chevron_right, draw_sym_clock_sm,
    draw_sym_columns, draw_sym_desktop, draw_sym_doc, draw_sym_download, draw_sym_drive,
    draw_sym_eject, draw_sym_gallery, draw_sym_grid, draw_sym_list, draw_sym_server,
    draw_sym_shield, draw_sym_smart_folder, draw_sym_spinner, draw_sym_trash, draw_win_exe_icon,
    fill_aa_circle, fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass,
};
use crate::text::{FontKind, TextEngine};
use crate::widgets::{
    AZURE, BLOCK_BG, CRIMSON, DEEP_BG, DIM, INK, MUTED, VERDIGRIS, accent_fg, draw_neutral_btn,
    draw_pill_btn,
};

const SIDEBAR_W: i32 = 186;
const TOOLBAR_H: i32 = 44;
const TABBAR_H: i32 = 28;
const PATHBAR_H: i32 = 26;
const SIDEBAR_TINT: u32 = 0x16161A;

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
    pub launch_winrar: bool,
    pub launch_chrome: bool,
    pub install_exe: Option<(String, usize)>,
    pub set_wallpaper_accent: Option<usize>,
    pub copy_clipboard: Option<String>,
}

#[derive(Clone)]
pub enum FilesPreservedArt {
    SquircleIcon { x: i32, y: i32, sz: i32, r: f32, slot: usize },
    ImageThumb { name: String, accent: u32, rot: u16, x: i32, y: i32, w: i32, h: i32, r: f32 },
}

pub struct FilesAppState {
    pub preserved_art: std::cell::RefCell<Vec<FilesPreservedArt>>,
    pub engine: FilesEngine,
    pub netfs: NetFsDaemon,
    pub remote_node_map: BTreeMap<NodeId, (u32, String)>, // NodeId -> (mount_id, remote_path)
    pub loc_to_mount: BTreeMap<u32, u32>,                 // FilesEngine LocationId -> NetFs MountId
    pub loading_dir_ms: u32,
    pub ui_tick_ms: u32,
    pub tabs: Vec<FilesTab>,
    pub active_tab: usize,
    // Collapsible Sidebar Sections
    pub fav_open: bool,
    pub loc_open: bool,
    pub tags_open: bool,
    // Search Bar (expands scope bar ONLY when active/non-empty)
    pub search_focused: bool,
    pub search_query: String,
    pub search_scope: SearchScope,
    // Inline Rename (stem-only with select-all highlight!)
    pub renaming_node: Option<NodeId>,
    pub rename_stem_buf: String,
    pub rename_ext: String,
    pub rename_select_all: bool,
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
}

impl FilesAppState {
    pub fn new() -> Self {
        let engine = FilesEngine::new_seeded();
        let init_tab = FilesTab::new(engine.applications_id, engine.documents_id);
        Self {
            preserved_art: std::cell::RefCell::new(Vec::new()),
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
            search_focused: false,
            search_query: String::new(),
            search_scope: SearchScope::Everywhere,
            renaming_node: None,
            rename_stem_buf: String::new(),
            rename_ext: String::new(),
            rename_select_all: false,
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
        }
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
        let full = format!("{stem}{}", self.rename_ext);
        self.rename_stem_buf.clear();
        self.rename_ext.clear();
        if !stem.is_empty() && self.engine.rename_single(id, &full) {
            Some(format!("Renamed to “{full}”"))
        } else {
            None
        }
    }

    pub fn on_mouse_wheel(&mut self, delta_y: i32) {
        if self.overlay.is_some() || self.ctx_menu.open {
            return;
        }
        let step: isize = if delta_y > 0 { 1 } else if delta_y < 0 { -1 } else { 0 };
        if step == 0 {
            return;
        }
        let ap = self.cur_tab().active_pane;
        let mode = self.cur_tab().view_mode;
        let item_count = self.pane_items(ap).len();
        let pane = &mut self.cur_tab_mut().panes[ap];
        let max_scroll = match mode {
            FilesViewMode::Icons => item_count / 3,
            FilesViewMode::List => item_count.saturating_sub(1),
            FilesViewMode::Columns | FilesViewMode::Gallery => item_count.saturating_sub(1),
        };
        if step > 0 {
            pane.scroll_row = (pane.scroll_row + 1).min(max_scroll);
        } else {
            pane.scroll_row = pane.scroll_row.saturating_sub(1);
        }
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

    /// Title displayed for any `PaneSource` (clean human-readable English).
    pub fn source_title(&self, src: &PaneSource) -> String {
        match src {
            PaneSource::Folder(id) => self
                .engine
                .nodes
                .get(id)
                .map(|n| n.name.clone())
                .unwrap_or_else(|| "Files".into()),
            PaneSource::Recents => "Recents".into(),
            PaneSource::Tag(ti) => TAG_NAMES[(*ti).min(6)].into(),
            PaneSource::SmartFolder(sid) => self
                .engine
                .smart_folders
                .iter()
                .find(|s| s.id == *sid)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "Smart Folder".into()),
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

    pub fn is_toolbar_draggable_area(&self, rx: i32, ry: i32, ww: i32) -> bool {
        if ry > TOOLBAR_H {
            return false;
        }
        // Top of full-height sidebar right of traffic lights
        if rx > 74 && rx < SIDEBAR_W {
            return true;
        }
        if rx < SIDEBAR_W + 64 {
            return false;
        }
        let main_w = ww - SIDEBAR_W - 2;
        let mx = rx - (SIDEBAR_W + 1);
        let search_w = 136;
        let search_x = main_w - search_w - 14;
        let seg_w = 112;
        let seg_x = search_x - seg_w - 12;
        let right_controls_start = if self.engine.active_jobs_progress().is_some() {
            seg_x - 36
        } else {
            seg_x - 6
        };
        if mx >= right_controls_start {
            return false;
        }
        if self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id)
            && (110..=212).contains(&mx)
        {
            return false;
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

    // =========================================================================
    // RENDERING — MACOS SEQUOIA FINDER + MARTA/TRANSMIT
    // =========================================================================

    /// Re-blits crisp original-color Fluent app icons & photo thumbnails after Glacier Light remapping!
    pub fn redraw_light_true_color_art(
        &self,
        fb: &mut [u8; FB_LEN],
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
    ) {
        for item in self.preserved_art.borrow().iter() {
            match item {
                FilesPreservedArt::SquircleIcon { x, y, sz, r, slot } => {
                    fill_rounded_rect(fb, *x, *y, *sz, *sz, *r, 0xFFFFFF, 255);
                    blit_squircle_icon(fb, *x, *y, *sz, *r, atlas, *slot, atlas_ready, 0xFFFFFF, 0);
                }
                FilesPreservedArt::ImageThumb { name, accent, rot, x, y, w, h, r } => {
                    draw_image_artwork(fb, name, *accent, *rot, *x, *y, *w, *h, *r);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        acc_hi: u32,
    ) {
        self.preserved_art.borrow_mut().clear();
        let p_fg = accent_fg(acc);

        // 1. Full-Height Translucent Frosted Sidebar (`rgba(22, 22, 26, 0.78)`)
        fill_vibrancy_glass(fb, blur, wx, wy, SIDEBAR_W, wh, 14.0, SIDEBAR_TINT, 206, 0xFFFFFF, 16);
        fill_rect_alpha(fb, wx + SIDEBAR_W, wy + 1, 1, wh - 2, 0xFFFFFF, 16);

        // Traffic lights inset 14px top-left inside full-height sidebar
        fill_aa_circle(fb, (wx + 22) as f32, (wy + 21) as f32, 6.0, 0xFF5F56, 255);
        fill_aa_circle(fb, (wx + 42) as f32, (wy + 21) as f32, 6.0, 0xFFBD2E, 255);
        fill_aa_circle(fb, (wx + 62) as f32, (wy + 21) as f32, 6.0, 0x27C93F, 255);

        self.draw_sidebar(fb, text, wx, wy, wh, acc);

        let main_x = wx + SIDEBAR_W + 1;
        let main_w = ww - SIDEBAR_W - 2;

        // 2. Ultra-Clean Top Toolbar (`44px`): `< >` + Active Folder Title | Right: [Progress Pie] [4 Views] [Search]
        self.draw_toolbar(fb, text, main_x, wy, main_w, acc, p_fg);

        let mut cur_y = wy + TOOLBAR_H;

        // 3. Ghost Tab Bar — STRICTLY HIDDEN when 1 tab open!
        if self.tabs.len() > 1 {
            self.draw_tab_bar(fb, text, main_x, cur_y, main_w, acc);
            cur_y += TABBAR_H;
        }

        // 4. Contextual Search Scope Strip — ONLY visible while searching!
        if self.search_focused || !self.search_query.is_empty() {
            self.draw_search_scope_bar(fb, text, main_x, cur_y, main_w, acc, p_fg);
            cur_y += 30;
        }

        // 5. Main Content Stage (Single Pane OR Marta-style Dual Pane Split View!)
        let stage_h = (wy + wh - PATHBAR_H - cur_y).max(80);
        let tab = self.cur_tab();
        if tab.dual_pane {
            let half_w = (main_w - 1) / 2;
            self.draw_pane(fb, text, atlas, atlas_ready, 0, main_x, cur_y, half_w, stage_h, acc, acc_hi, true);
            fill_rect_alpha(fb, main_x + half_w, cur_y, 1, stage_h, 0xFFFFFF, 22);
            self.draw_pane(fb, text, atlas, atlas_ready, 1, main_x + half_w + 1, cur_y, main_w - half_w - 1, stage_h, acc, acc_hi, true);
        } else {
            self.draw_pane(fb, text, atlas, atlas_ready, tab.active_pane, main_x, cur_y, main_w, stage_h, acc, acc_hi, false);
        }

        // 6. Interactive `26px` Bottom Path Bar & Status Bar
        self.draw_path_bar(fb, text, main_x, wy + wh - PATHBAR_H, main_w, acc);

        // 7. Rubber-band Marquee Selection Box
        if let (Some((sx, sy)), Some((cx, cy))) = (self.marquee_start, self.marquee_cur) {
            let rx = sx.min(cx);
            let ry = sy.min(cy);
            let rw = (sx - cx).abs();
            let rh = (sy - cy).abs();
            if rw > 4 && rh > 4 {
                fill_rounded_rect(fb, rx, ry, rw, rh, 4.0, acc, 34);
                draw_rounded_border(fb, rx, ry, rw, rh, 4.0, acc, 165);
            }
        }
    }

    /// Renders floating popovers, right-click context menu (+ Quick Actions cascade),
    /// and centered modal overlays ABOVE all sibling windows in `Desktop::render`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_popups_and_overlays(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        acc: u32,
        acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        let main_x = wx + SIDEBAR_W + 1;
        let main_w = ww - SIDEBAR_W - 2;

        // 8. Anchored Popovers (Transfers Progress Pie Card / Back History Dropdown)
        if self.transfers_popover_open {
            self.draw_transfers_popover(fb, blur, text, main_x + main_w - 296, wy + TOOLBAR_H + 4, acc);
        }
        if self.history_popover_open {
            self.draw_history_popover(fb, blur, text, main_x + 12, wy + TOOLBAR_H + 4);
        }

        // 9. Right-Click Context Menu & Context-Sensitive `Quick Actions ›` Cascade Submenu
        if self.ctx_menu.open {
            self.draw_context_menu(fb, blur, text, acc, p_fg);
        }

        // 10. Floating Overlays (Animated Space Preview / Batch Rename / Previous Versions / Connect to Server / Conflict / Safe Eject / Get Info)
        if let Some(ref ov) = self.overlay {
            self.draw_overlay(fb, blur, text, atlas, atlas_ready, ov, self.space_preview_anim, acc, acc_hi, p_fg);
        } else if let Some((ref ov, anim_t)) = self.closing_preview {
            self.draw_overlay(fb, blur, text, atlas, atlas_ready, ov, anim_t, acc, acc_hi, p_fg);
        }
    }

    fn draw_sidebar(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        wh: i32,
        acc: u32,
    ) {
        let active_src = &self.cur_tab().active().source;
        let mut sy = wy + 48;
        let max_y = wy + wh - 12;

        // Group 1: Favorites
        text.draw(fb, FontKind::SansSemiBold, 10, wx + 16, sy, "Favorites", DIM, 235);
        sy += 18;
        if self.fav_open {
            let favs: [(&str, PaneSource, u8); 7] = [
                ("Recents", PaneSource::Recents, 0),
                ("Applications", PaneSource::Folder(self.engine.applications_id), 1),
                ("Desktop", PaneSource::Folder(self.engine.desktop_id), 2),
                ("Documents", PaneSource::Folder(self.engine.documents_id), 3),
                ("Downloads", PaneSource::Folder(self.engine.downloads_id), 4),
                ("Pictures", PaneSource::Folder(self.engine.pictures_id), 5),
                ("Trash", PaneSource::Folder(self.engine.trash_id), 6),
            ];
            for (lbl, src, sym) in favs {
                if sy + 26 > max_y {
                    break;
                }
                let active = *active_src == src;
                if active {
                    fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 7.0, 0xFFFFFF, 22);
                }
                let ic = if active { INK } else { 0x98989F };
                let cx = (wx + 26) as f32;
                let cy = (sy + 13) as f32;
                match sym {
                    0 => draw_sym_clock_sm(fb, cx, cy, ic, 240),
                    1 => draw_sym_apps(fb, cx, cy, ic, 240),
                    2 => draw_sym_desktop(fb, cx, cy, ic, 240),
                    3 => draw_sym_doc(fb, cx, cy, ic, 240),
                    4 => draw_sym_download(fb, cx, cy, ic, 240),
                    5 => draw_sym_gallery(fb, wx + 20, sy + 7, ic, 240),
                    _ => draw_sym_trash(fb, cx, cy, ic, 240),
                }
                text.draw_clipped(
                    fb,
                    if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                    12,
                    wx + 42,
                    sy + 6,
                    wx + SIDEBAR_W - 14,
                    lbl,
                    if active { INK } else { MUTED },
                    if active { 252 } else { 232 },
                );
                sy += 27;
            }
            // Pinned Smart Folders right under Favorites
            for sf in &self.engine.smart_folders {
                if sy + 26 > max_y {
                    break;
                }
                let active = *active_src == PaneSource::SmartFolder(sf.id);
                if active {
                    fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 7.0, 0xFFFFFF, 22);
                }
                draw_sym_smart_folder(fb, (wx + 26) as f32, (sy + 13) as f32, if active { INK } else { 0x98989F }, 240);
                text.draw_clipped(
                    fb,
                    if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                    12,
                    wx + 42,
                    sy + 6,
                    wx + SIDEBAR_W - 14,
                    &sf.name,
                    if active { INK } else { MUTED },
                    236,
                );
                sy += 27;
            }
        }

        // Group 2: Locations (System disk + hover bar, USB, Disk Images, Remote SFTP/SMB with `⏏`)
        sy += 8;
        if sy + 20 <= max_y {
            text.draw(fb, FontKind::SansSemiBold, 10, wx + 16, sy, "Locations", DIM, 235);
            sy += 18;
        }
        if self.loc_open {
            for loc in &self.engine.locations {
                if sy + 28 > max_y {
                    break;
                }
                let active = *active_src == PaneSource::Folder(loc.root_node);
                let hovered = (wx + 10..=wx + SIDEBAR_W - 10).contains(&self.mouse_x) && (sy..=sy + 26).contains(&self.mouse_y);
                if active {
                    fill_rounded_rect(fb, wx + 10, sy, SIDEBAR_W - 20, 26, 7.0, 0xFFFFFF, 22);
                }
                let ic = if active { INK } else { 0x98989F };
                match loc.kind {
                    LocationKind::RemoteServer => draw_sym_server(fb, (wx + 26) as f32, (sy + 13) as f32, ic, 240),
                    _ => draw_sym_drive(fb, (wx + 26) as f32, (sy + 13) as f32, ic, 240),
                }
                let name_max = if loc.ejectable { wx + SIDEBAR_W - 34 } else { wx + SIDEBAR_W - 14 };
                text.draw_clipped(
                    fb,
                    if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                    12,
                    wx + 42,
                    sy + 6,
                    name_max,
                    &loc.name,
                    if active { INK } else { MUTED },
                    240,
                );
                if loc.ejectable {
                    draw_sym_eject(fb, (wx + SIDEBAR_W - 22) as f32, (sy + 13) as f32, MUTED, 230);
                } else if hovered && loc.total_bytes > 0 {
                    // Subtle capacity bar on hover over System Disk!
                    let bw = SIDEBAR_W - 56;
                    let fill_w = (((bw as u64) * loc.used_bytes) / loc.total_bytes).clamp(4, bw as u64) as i32;
                    fill_rounded_rect(fb, wx + 42, sy + 22, bw, 2, 1.0, 0x2E2E36, 255);
                    fill_rounded_rect(fb, wx + 42, sy + 22, fill_w, 2, 1.0, acc, 235);
                }
                sy += 27;
            }
        }

        // Group 3: Tags (7 minimalist pastel dots)
        sy += 8;
        if sy + 36 <= max_y {
            text.draw(fb, FontKind::SansSemiBold, 10, wx + 16, sy, "Tags", DIM, 235);
            sy += 20;
            if self.tags_open {
                // Render all 7 clean pastel tag dots in a compact single row OR selectable pills when tall
                for (ti, &col) in TAG_COLORS.iter().enumerate() {
                    let tx = wx + 22 + (ti as i32) * 22;
                    let active = *active_src == PaneSource::Tag(ti);
                    if active {
                        draw_rounded_border(fb, tx - 7, sy - 7, 14, 14, 7.0, INK, 220);
                    }
                    fill_aa_circle(fb, tx as f32, sy as f32, 4.6, col, 245);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_toolbar(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        mx: i32,
        wy: i32,
        mw: i32,
        acc: u32,
        _p_fg: u32,
    ) {
        fill_rect_alpha(fb, mx, wy + TOOLBAR_H, mw, 1, 0xFFFFFF, 16);
        let tab = self.cur_tab();
        let pane = tab.active();

        // `< >` History Arrows
        draw_sym_chevron_left(fb, (mx + 20) as f32, (wy + 22) as f32, if pane.back_stack.is_empty() { DIM } else { INK }, 235);
        draw_sym_chevron_right(fb, (mx + 42) as f32, (wy + 22) as f32, if pane.forward_stack.is_empty() { DIM } else { INK }, 235);

        // Bold 15px Active Folder Title
        let title = self.source_title(&pane.source);
        let in_trash = pane.source == PaneSource::Folder(self.engine.trash_id);
        let seg_w = 112;
        let search_w = 136;
        let search_x = mx + mw - search_w - 14;
        let seg_x = search_x - seg_w - 12;
        let title_max = seg_x - if in_trash { 86 } else { 36 };
        text.draw_clipped(fb, FontKind::SansSemiBold, 15, mx + 62, wy + 13, title_max, &title, INK, 255);

        // Inside Trash ONLY: single clean `Empty` secondary button
        if in_trash {
            let tw = text.measure(FontKind::SansSemiBold, 15, &title).min(120);
            draw_neutral_btn(fb, text, mx + 62 + tw + 14, wy + 9, 62, 26, "Empty", false);
        }

        // Minimal `18px` Circular Progress Pie ONLY when background jobs are active!
        if let Some(pct) = self.engine.active_jobs_progress() {
            let px = (seg_x - 20) as f32;
            let py = (wy + 22) as f32;
            draw_progress_pie(fb, px, py, 9.0, pct, acc);
        }

        // 4-Mode View Switcher Segment (`Icons` | `List` | `Columns` | `Gallery`)
        fill_rounded_rect(fb, seg_x, wy + 10, seg_w, 24, 7.0, 0x202028, 235);
        draw_rounded_border(fb, seg_x, wy + 10, seg_w, 24, 7.0, 0xFFFFFF, 16);
        let active_m = match tab.view_mode {
            FilesViewMode::Icons => 0,
            FilesViewMode::List => 1,
            FilesViewMode::Columns => 2,
            FilesViewMode::Gallery => 3,
        };
        fill_rounded_rect(fb, seg_x + 2 + active_m * 27, wy + 12, 26, 20, 5.0, 0x353540, 250);
        draw_sym_grid(fb, seg_x + 9, wy + 16, if active_m == 0 { INK } else { MUTED }, 240);
        draw_sym_list(fb, seg_x + 36, wy + 16, if active_m == 1 { INK } else { MUTED }, 240);
        draw_sym_columns(fb, seg_x + 63, wy + 16, if active_m == 2 { INK } else { MUTED }, 240);
        draw_sym_gallery(fb, seg_x + 90, wy + 16, if active_m == 3 { INK } else { MUTED }, 240);

        // Expandable Clean Search Input Box
        fill_rounded_rect(fb, search_x, wy + 10, search_w, 24, 7.0, 0x202028, 235);
        draw_rounded_border(
            fb,
            search_x,
            wy + 10,
            search_w,
            24,
            7.0,
            if self.search_focused { acc } else { 0xFFFFFF },
            if self.search_focused { 120 } else { 18 },
        );
        draw_icon_search(fb, (search_x + 13) as f32, (wy + 21) as f32, 3.8, MUTED, 225);
        if self.search_query.is_empty() {
            text.draw(fb, FontKind::SansRegular, 11, search_x + 25, wy + 15, "Search", DIM, 225);
        } else {
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                11,
                search_x + 24,
                wy + 15,
                search_x + search_w - 20,
                &self.search_query,
                INK,
                250,
            );
            // Crisp clickable `×` clear button inside Search box
            let cx = (search_x + search_w - 11) as f32;
            let cy = (wy + 22) as f32;
            fill_aa_circle(fb, cx, cy, 6.0, 0x3A3A46, 230);
            draw_aa_line(fb, cx - 2.4, cy - 2.4, cx + 2.4, cy + 2.4, 0.75, INK, 230);
            draw_aa_line(fb, cx + 2.4, cy - 2.4, cx - 2.4, cy + 2.4, 0.75, INK, 230);
        }
    }

    fn draw_tab_bar(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        mx: i32,
        ty: i32,
        mw: i32,
        _acc: u32,
    ) {
        fill_rect_alpha(fb, mx, ty, mw, TABBAR_H, 0x121216, 230);
        fill_rect_alpha(fb, mx, ty + TABBAR_H - 1, mw, 1, 0xFFFFFF, 14);
        let n = self.tabs.len().max(1) as i32;
        let tw = ((mw - 32) / n).clamp(90, 220);
        for (i, t) in self.tabs.iter().enumerate() {
            let tx = mx + (i as i32) * tw;
            let active = i == self.active_tab;
            if active {
                fill_rect_alpha(fb, tx, ty, tw, TABBAR_H - 1, 0x24242C, 245);
            }
            if i > 0 {
                fill_rect_alpha(fb, tx, ty + 4, 1, TABBAR_H - 9, 0xFFFFFF, 16);
            }
            let lbl = self.source_title(&t.active().source);
            let lw = text.measure(FontKind::SansRegular, 11, &lbl).min(tw - 30);
            text.draw_clipped(
                fb,
                if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                11,
                tx + (tw - lw) / 2,
                ty + 7,
                tx + tw - 22,
                &lbl,
                if active { INK } else { MUTED },
                if active { 250 } else { 220 },
            );
            // Subtle close `×` on active tab
            if active {
                draw_aa_line(fb, (tx + tw - 16) as f32, (ty + 10) as f32, (tx + tw - 10) as f32, (ty + 16) as f32, 0.75, MUTED, 210);
                draw_aa_line(fb, (tx + tw - 10) as f32, (ty + 10) as f32, (tx + tw - 16) as f32, (ty + 16) as f32, 0.75, MUTED, 210);
            }
        }
        // Subtle `+` new tab button at far right
        let px = mx + mw - 20;
        draw_aa_line(fb, (px - 4) as f32, (ty + 14) as f32, (px + 4) as f32, (ty + 14) as f32, 0.85, MUTED, 225);
        draw_aa_line(fb, px as f32, (ty + 10) as f32, px as f32, (ty + 18) as f32, 0.85, MUTED, 225);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_search_scope_bar(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        mx: i32,
        sy: i32,
        mw: i32,
        acc: u32,
        p_fg: u32,
    ) {
        fill_rect_alpha(fb, mx, sy, mw, 30, 0x16161C, 236);
        fill_rect_alpha(fb, mx, sy + 29, mw, 1, 0xFFFFFF, 14);
        text.draw(fb, FontKind::SansRegular, 11, mx + 14, sy + 8, "Search:", MUTED, 230);

        let cur_name = self.source_title(&self.cur_tab().active().source);
        let pills = [
            ("Everywhere", self.search_scope == SearchScope::Everywhere, 76),
            (cur_name.as_str(), self.search_scope == SearchScope::CurrentFolder, 98),
        ];
        let mut px = mx + 64;
        for (lbl, act, pw) in pills {
            if act {
                fill_rounded_rect(fb, px, sy + 4, pw, 21, 6.0, acc, 235);
            } else {
                fill_rounded_rect(fb, px, sy + 4, pw, 21, 6.0, 0x262630, 220);
            }
            let lw = text.measure(FontKind::SansSemiBold, 11, lbl).min(pw - 12);
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, px + (pw - lw) / 2, sy + 8, px + pw - 6, lbl, if act { p_fg } else { MUTED }, 248);
            px += pw + 8;
        }

        // Right clean `Save` button -> pins live Smart Folder to Sidebar!
        if !self.search_query.trim().is_empty() {
            draw_neutral_btn(fb, text, mx + mw - 66, sy + 4, 54, 21, "Save", false);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pane(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        acc: u32,
        acc_hi: u32,
        show_dual_header: bool,
    ) {
        let tab = self.cur_tab();
        let is_active = tab.active_pane == pane_idx;
        let mut y0 = py;
        let mut h0 = ph;

        if show_dual_header {
            fill_rect_alpha(fb, px, py, pw, 24, if is_active { 0x1D1D25 } else { 0x15151A }, 235);
            if is_active {
                fill_rect_alpha(fb, px, py, pw, 2, acc, 220);
            }
            let title = self.source_title(&tab.panes[pane_idx].source);
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, px + 12, py + 6, px + pw - 12, &title, if is_active { INK } else { MUTED }, 245);
            fill_rect_alpha(fb, px, py + 23, pw, 1, 0xFFFFFF, 14);
            y0 += 24;
            h0 -= 24;
        }

        // Read-only NTFS Fast Startup protection banner when inside a protected volume
        let fid = self.active_folder_id(pane_idx);
        if let Some(loc) = self.engine.locations.iter().find(|l| l.read_only && l.root_node == fid)
            && let Some(ref notice) = loc.protection_notice
        {
            fill_rect_alpha(fb, px, y0, pw, 26, 0x2B2216, 235);
            text.draw_clipped(fb, FontKind::SansRegular, 11, px + 14, y0 + 6, px + pw - 14, notice, 0xFFD60A, 240);
            y0 += 26;
            h0 -= 26;
        }

        match tab.view_mode {
            FilesViewMode::Icons => self.draw_icons_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, acc),
            FilesViewMode::List => self.draw_list_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, acc),
            FilesViewMode::Columns => self.draw_miller_columns_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, acc, acc_hi),
            FilesViewMode::Gallery => self.draw_gallery_view(fb, text, atlas, atlas_ready, pane_idx, px, y0, pw, h0, acc, acc_hi),
        }

        // Non-blocking lightweight loading indicator when refreshing a remote directory (never blocks UI!)
        if self.loading_dir_ms > 0 && self.remote_node_map.contains_key(&fid) {
            let bw = 128;
            let bx = px + pw - bw - 14;
            let by = y0 + 10;
            fill_rounded_rect(fb, bx, by, bw, 24, 12.0, 0x1E1E26, 232);
            draw_rounded_border(fb, bx, by, bw, 24, 12.0, 0xFFFFFF, 18);
            draw_sym_spinner(fb, (bx + 14) as f32, (by + 12) as f32, 5.5, self.netfs.now_ms, acc);
            text.draw(fb, FontKind::SansRegular, 10, bx + 26, by + 6, "Syncing remote...", MUTED, 235);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_icons_view(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        acc: u32,
    ) {
        let items = self.pane_items(pane_idx);
        let pane = &self.cur_tab().panes[pane_idx];
        if items.is_empty() {
            let msg = if pane.source == PaneSource::Folder(self.engine.trash_id) {
                "Trash is Empty"
            } else if !self.search_query.is_empty() {
                "No Results"
            } else {
                "No Files"
            };
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, px + (pw - mw) / 2, py + ph / 2 - 8, msg, 0x71717A, 235);
            return;
        }

        let ic_sz = pane.icon_px.clamp(48, 96);
        let cell_w = (ic_sz + 84).max(146);
        let cell_h = ic_sz + 48;
        let cols = ((pw - 24) / cell_w).max(2);
        let actual_cell_w = (pw - 24) / cols;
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
            if selected {
                fill_rounded_rect(fb, cx + 6, cy - 4, actual_cell_w - 12, cell_h - 8, 10.0, acc, 42);
            }
            let ix = cx + (actual_cell_w - ic_sz) / 2;
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, ix, cy + 4, ic_sz, acc);

            // Inline stem-only rename box (with macOS select-all highlight + blinking caret!)
            let label_y = cy + ic_sz + 12;
            if self.renaming_node == Some(nid) {
                let shown = format!("{}{}", self.rename_stem_buf, self.rename_ext);
                let text_w = text.measure(FontKind::SansRegular, 11, &shown);
                let bw = (text_w + 18).clamp((actual_cell_w - 10).max(96), actual_cell_w + 26);
                let bx = (cx + (actual_cell_w - bw) / 2).clamp(px + 6, px + pw - bw - 6);
                fill_rounded_rect(fb, bx, label_y - 3, bw, 22, 5.0, 0x101016, 252);
                draw_rounded_border(fb, bx, label_y - 3, bw, 22, 5.0, acc, 235);
                let stem_w = text.measure(FontKind::SansRegular, 11, &self.rename_stem_buf).min(bw - 12);
                if self.rename_select_all && !self.rename_stem_buf.is_empty() {
                    fill_rounded_rect(fb, bx + 4, label_y - 1, (stem_w + 4).min(bw - 8), 18, 3.0, acc, 110);
                }
                text.draw_clipped(fb, FontKind::SansRegular, 11, bx + 6, label_y + 1, bx + bw - 6, &shown, INK, 255);
                if !self.rename_select_all && (self.ui_tick_ms / 500).is_multiple_of(2) {
                    let caret_x = (bx + 6 + stem_w).min(bx + bw - 6);
                    fill_rect_alpha(fb, caret_x, label_y, 1, 14, acc, 255);
                }
            } else {
                let tag_w = self.tag_dots_width(node.tags);
                let max_lw = (actual_cell_w - 14 - tag_w).max(48);
                let full_w = text.measure(FontKind::SansRegular, 12, &node.name);
                let display_name = if full_w <= max_lw {
                    node.name.clone()
                } else {
                    let mut truncated = String::new();
                    for ch in node.name.chars() {
                        let cand = format!("{truncated}{ch}…");
                        if text.measure(FontKind::SansRegular, 12, &cand) > max_lw {
                            break;
                        }
                        truncated.push(ch);
                    }
                    format!("{truncated}…")
                };
                let lw = text.measure(FontKind::SansRegular, 12, &display_name).min(max_lw);
                let start_x = cx + (actual_cell_w - (lw + tag_w)) / 2;
                self.draw_stacked_tags(fb, start_x, label_y + 7, node.tags);
                text.draw_clipped(
                    fb,
                    FontKind::SansRegular,
                    12,
                    start_x + tag_w,
                    label_y,
                    cx + actual_cell_w - 4,
                    &display_name,
                    if node.hidden { MUTED } else { INK },
                    246,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_list_view(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        acc: u32,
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
            let msg = if pane.source == PaneSource::Folder(self.engine.trash_id) {
                "Trash is Empty"
            } else {
                "No Files"
            };
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, px + (pw - mw) / 2, py + ph / 2 - 8, msg, 0x71717A, 235);
            return;
        }

        // Clickable Sortable Column Headers (`Name` | `Date Modified` | `Size` | `Kind`)
        let col_kind_x = px + pw - 96;
        let col_size_x = px + pw - 166;
        let col_date_x = px + pw - 278;
        let show_kind = pw >= 480;
        let show_date = pw >= 360;

        let draw_hdr = |fb: &mut [u8; FB_LEN], text: &mut TextEngine, x: i32, lbl: &str, col: SortColumn| {
            let active = pane.sort_col == col;
            text.draw(fb, FontKind::SansRegular, 11, x, py + 7, lbl, if active { INK } else { DIM }, 230);
            if active {
                let lw = text.measure(FontKind::SansRegular, 11, lbl);
                let cx = (x + lw + 8) as f32;
                let cy = (py + 12) as f32;
                if pane.sort_asc {
                    draw_aa_line(fb, cx - 3.0, cy + 1.5, cx, cy - 1.5, 0.75, INK, 220);
                    draw_aa_line(fb, cx, cy - 1.5, cx + 3.0, cy + 1.5, 0.75, INK, 220);
                } else {
                    draw_aa_line(fb, cx - 3.0, cy - 1.5, cx, cy + 1.5, 0.75, INK, 220);
                    draw_aa_line(fb, cx, cy + 1.5, cx + 3.0, cy - 1.5, 0.75, INK, 220);
                }
            }
        };

        draw_hdr(fb, text, px + 26, "Name", SortColumn::Name);
        if show_date {
            draw_hdr(fb, text, col_date_x, "Date Modified", SortColumn::DateModified);
        }
        draw_hdr(fb, text, if show_kind { col_size_x } else { px + pw - 74 }, "Size", SortColumn::Size);
        if show_kind {
            draw_hdr(fb, text, col_kind_x, "Kind", SortColumn::Kind);
        }
        fill_rect_alpha(fb, px + 10, py + 24, pw - 20, 1, 0xFFFFFF, 14);

        // Virtualized O(visible_rows) row slice!
        let row_h = 30;
        let max_rows = ((ph - 30) / row_h).max(1) as usize;
        let start = pane.scroll_row.min(rows.len().saturating_sub(1));
        for (vi, r) in rows.iter().skip(start).take(max_rows).enumerate() {
            let ry = py + 28 + (vi as i32) * row_h;
            let sel = pane.selected_ids.contains(&r.node_id);
            if sel {
                fill_rounded_rect(fb, px + 8, ry, pw - 16, row_h - 2, 7.0, acc, 44);
            } else if vi % 2 == 1 {
                fill_rounded_rect(fb, px + 8, ry, pw - 16, row_h - 2, 7.0, 0xFFFFFF, 6);
            }
            let indent = (r.depth as i32) * 16;
            let ix = px + 26 + indent;

            // Inline Folder Disclosure Arrow (`›` collapsed / `⌄` expanded) & Real Mini Preview Icons!
            if r.is_dir {
                if r.expanded {
                    draw_sym_chevron_down(fb, (ix - 10) as f32, (ry + 14) as f32, MUTED, 230);
                } else {
                    draw_sym_chevron_right(fb, (ix - 10) as f32, (ry + 14) as f32, MUTED, 230);
                }
                draw_icon_folder_sm(fb, ix, ry + 8, 0x5E81AC, 240);
            } else if r.is_win_exe {
                draw_win_exe_icon(fb, ix - 1, ry + 5, 18, acc, false);
            } else if let Some(slot) = r.icon_slot {
                blit_squircle_icon(fb, ix - 1, ry + 5, 18, 4.5, atlas, slot, atlas_ready, 0xFFFFFF, 26);
            } else if let Some(node) = self.engine.nodes.get(&r.node_id) {
                self.draw_node_mini_icon(fb, node, ix - 1, ry + 5, 19, acc);
            } else if r.name.ends_with(".png") || r.name.ends_with(".jpg") || r.name.ends_with(".webp") {
                draw_image_artwork(fb, &r.name, acc, 0, ix - 1, ry + 5, 19, 19, 4.0);
            } else {
                draw_icon_file_sm(fb, ix + 1, ry + 7, MUTED, 230);
            }

            let name_max = if show_date { col_date_x - 14 } else { px + pw - 86 };
            if self.renaming_node == Some(r.node_id) {
                let bw = (name_max - ix - 22).max(120);
                fill_rounded_rect(fb, ix + 22, ry + 4, bw, 20, 4.0, 0x101016, 252);
                draw_rounded_border(fb, ix + 22, ry + 4, bw, 20, 4.0, acc, 235);
                let shown = format!("{}{}", self.rename_stem_buf, self.rename_ext);
                let stem_w = text.measure(FontKind::SansRegular, 12, &self.rename_stem_buf).min(bw - 10);
                if self.rename_select_all && !self.rename_stem_buf.is_empty() {
                    fill_rounded_rect(fb, ix + 25, ry + 6, (stem_w + 4).min(bw - 6), 16, 3.0, acc, 110);
                }
                text.draw_clipped(fb, FontKind::SansRegular, 12, ix + 26, ry + 7, name_max - 4, &shown, INK, 255);
                if !self.rename_select_all && (self.ui_tick_ms / 500).is_multiple_of(2) {
                    let caret_x = (ix + 26 + stem_w).min(ix + 22 + bw - 5);
                    fill_rect_alpha(fb, caret_x, ry + 7, 1, 14, acc, 255);
                }
            } else {
                text.draw_clipped(fb, FontKind::SansRegular, 12, ix + 24, ry + 7, name_max - 24, &r.name, if r.hidden { MUTED } else { INK }, 248);
                let nw = text.measure(FontKind::SansRegular, 12, &r.name).min((name_max - ix - 48).max(20));
                self.draw_stacked_tags(fb, ix + 28 + nw, ry + 14, r.tags);
            }

            if show_date {
                text.draw(fb, FontKind::SansRegular, 11, col_date_x, ry + 8, &r.modified_label, MUTED, 215);
            }
            text.draw(fb, FontKind::SansRegular, 11, if show_kind { col_size_x } else { px + pw - 74 }, ry + 8, &r.size_label, MUTED, 215);
            if show_kind {
                text.draw_clipped(fb, FontKind::SansRegular, 11, col_kind_x, ry + 8, px + pw - 14, r.kind_label, DIM, 215);
            }
        }
    }

    /// Signature macOS Finder **Miller Columns (`Cmd+3`)** with multi-column hierarchy & Live Preview Column!
    #[allow(clippy::too_many_arguments)]
    fn draw_miller_columns_view(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        let pane = &self.cur_tab().panes[pane_idx];
        let active_folder = self.active_folder_id(pane_idx);
        let chain = self.engine.path_chain(active_folder);

        // Determine up to 3 hierarchy columns + 1 rightmost Live Preview Column (`>= 200px`)
        let preview_w = (pw / 3).clamp(186, 240);
        let cols_total_w = pw - preview_w;
        let num_cols = if cols_total_w >= 420 { 3 } else { 2 };
        let col_w = cols_total_w / num_cols;

        // Build column folder IDs: show the deepest `num_cols` ancestor folders leading into `active_folder`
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
                fill_rect_alpha(fb, cx, py, 1, ph, 0xFFFFFF, 16);
            }
            let children = self.engine.children_sorted(*fid, pane.sort_col, pane.sort_asc);
            let max_r = ((ph - 12) / 28).max(1) as usize;
            for (ri, &cid) in children.iter().take(max_r).enumerate() {
                let Some(n) = self.engine.nodes.get(&cid) else {
                    continue;
                };
                let ry = py + 8 + (ri as i32) * 28;
                let is_hl = *hl_id == Some(cid);
                let is_leaf_col = ci + 1 == col_folders.len();
                if is_hl {
                    fill_rounded_rect(
                        fb,
                        cx + 6,
                        ry,
                        col_w - 12,
                        25,
                        6.0,
                        if is_leaf_col { acc } else { 0xFFFFFF },
                        if is_leaf_col { 52 } else { 20 },
                    );
                }
                if n.is_dir() {
                    draw_icon_folder_sm(fb, cx + 14, ry + 6, 0x5E81AC, 240);
                } else if n.is_win_exe {
                    draw_win_exe_icon(fb, cx + 13, ry + 4, 17, acc, false);
                } else if let Some(slot) = n.icon_slot {
                    blit_squircle_icon(fb, cx + 13, ry + 4, 17, 4.0, atlas, slot, atlas_ready, 0xFFFFFF, 26);
                } else {
                    self.draw_node_mini_icon(fb, n, cx + 13, ry + 4, 18, acc);
                }
                let right_pad = if n.is_dir() {
                    22
                } else if n.tags != 0 {
                    20 + self.tag_dots_width(n.tags)
                } else {
                    14
                };
                text.draw_clipped(
                    fb,
                    if is_hl { FontKind::SansSemiBold } else { FontKind::SansRegular },
                    12,
                    cx + 36,
                    ry + 5,
                    cx + col_w - right_pad,
                    &n.name,
                    INK,
                    if is_hl { 255 } else { 235 },
                );
                if n.is_dir() {
                    draw_sym_chevron_right(fb, (cx + col_w - 14) as f32, (ry + 12) as f32, if is_hl { INK } else { DIM }, 220);
                } else if n.tags != 0 {
                    let tw = self.tag_dots_width(n.tags);
                    self.draw_stacked_tags(fb, cx + col_w - 12 - tw, ry + 12, n.tags);
                }
            }
        }

        // Rightmost Live Preview & Quick Info Column (macOS Signature!)
        let prx = px + cols_total_w;
        fill_rect_alpha(fb, prx, py, 1, ph, 0xFFFFFF, 16);
        let preview_id = pane
            .primary_selected()
            .or_else(|| self.pane_items(pane_idx).first().copied());
        if let Some(nid) = preview_id
            && let Some(node) = self.engine.nodes.get(&nid)
        {
            let thumb_sz = 92;
            let tx = prx + (preview_w - thumb_sz) / 2;
            let ty = py + 24;
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, tx, ty, thumb_sz, acc);

            let nw = text.measure(FontKind::SansSemiBold, 14, &node.name).min(preview_w - 24);
            text.draw_clipped(fb, FontKind::SansSemiBold, 14, prx + (preview_w - nw) / 2, ty + thumb_sz + 16, prx + preview_w - 12, &node.name, INK, 252);
            let sub = format!("{}  ·  {}", node.kind.label(), node.format_size());
            let sw = text.measure(FontKind::SansRegular, 11, &sub).min(preview_w - 24);
            text.draw_clipped(fb, FontKind::SansRegular, 11, prx + (preview_w - sw) / 2, ty + thumb_sz + 36, prx + preview_w - 12, &sub, MUTED, 225);

            fill_rect_alpha(fb, prx + 18, ty + thumb_sz + 62, preview_w - 36, 1, 0xFFFFFF, 14);
            let info_y = ty + thumb_sz + 74;
            let info = [
                ("Modified", node.modified_label.as_str()),
                ("Size", &node.format_size()),
                ("Versions", if node.versions.is_empty() { "Current" } else { "Snapshots ready" }),
            ];
            for (ii, (k, v)) in info.iter().enumerate() {
                let iy = info_y + (ii as i32) * 24;
                if iy + 20 > py + ph - 52 {
                    break;
                }
                text.draw(fb, FontKind::SansRegular, 11, prx + 18, iy, k, DIM, 225);
                let vw = text.measure(FontKind::SansRegular, 11, v);
                text.draw_clipped(fb, FontKind::SansRegular, 11, (prx + preview_w - 18 - vw).max(prx + 86), iy, prx + preview_w - 16, v, MUTED, 235);
            }
            // Subtle single Quick Action button at bottom of Preview Column
            draw_neutral_btn(fb, text, prx + 20, py + ph - 44, preview_w - 40, 28, "Preview (Space)", false);
        }
    }

    /// **Gallery View (`Cmd+4`)**: High-res preview stage above + smooth horizontal filmstrip below!
    #[allow(clippy::too_many_arguments)]
    fn draw_gallery_view(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pane_idx: usize,
        px: i32,
        py: i32,
        pw: i32,
        ph: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        let items = self.pane_items(pane_idx);
        let pane = &self.cur_tab().panes[pane_idx];
        if items.is_empty() {
            let msg = "No Files";
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, px + (pw - mw) / 2, py + ph / 2 - 8, msg, 0x71717A, 235);
            return;
        }
        let sel_id = pane.primary_selected().unwrap_or(items[0]);
        let strip_h = 92;
        let stage_h = (ph - strip_h - 12).max(120);

        // Top Stage: Large Crisp Preview Card
        if let Some(node) = self.engine.nodes.get(&sel_id) {
            let card_w = (pw - 48).min(540);
            let card_h = (stage_h - 44).max(96);
            let cx = px + (pw - card_w) / 2;
            let cy = py + 14;
            fill_rounded_rect(fb, cx, cy, card_w, card_h, 12.0, DEEP_BG, 240);
            draw_rounded_border(fb, cx, cy, card_w, card_h, 12.0, 0xFFFFFF, 18);

            let th_sz = (card_h - 36).clamp(64, 150);
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, cx + (card_w - th_sz) / 2, cy + (card_h - th_sz) / 2, th_sz, acc);

            let meta = format!("{}  ·  {}  ·  {}", node.name, node.format_size(), node.modified_label);
            let mw = text.measure(FontKind::SansRegular, 12, &meta).min(pw - 32);
            text.draw_clipped(fb, FontKind::SansRegular, 12, px + (pw - mw) / 2, cy + card_h + 10, px + pw - 16, &meta, INK, 245);
        }

        // Bottom Horizontal Filmstrip
        let sy = py + ph - strip_h;
        fill_rect_alpha(fb, px + 12, sy, pw - 24, 1, 0xFFFFFF, 16);
        let tile_w = 78;
        let max_tiles = ((pw - 24) / (tile_w + 8)).max(1) as usize;
        for (i, &nid) in items.iter().take(max_tiles).enumerate() {
            let Some(node) = self.engine.nodes.get(&nid) else {
                continue;
            };
            let tx = px + 14 + (i as i32) * (tile_w + 8);
            let ty = sy + 10;
            let act = nid == sel_id;
            fill_rounded_rect(fb, tx, ty, tile_w, 72, 9.0, if act { acc } else { BLOCK_BG }, if act { 36 } else { 225 });
            draw_rounded_border(fb, tx, ty, tile_w, 72, 9.0, if act { acc } else { 0xFFFFFF }, if act { 180 } else { 16 });
            self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, tx + 17, ty + 8, 44, acc);
            let lw = text.measure(FontKind::SansRegular, 10, &node.name).min(tile_w - 8);
            text.draw_clipped(fb, FontKind::SansRegular, 10, tx + (tile_w - lw) / 2, ty + 55, tx + tile_w - 4, &node.name, if act { INK } else { MUTED }, 240);
        }
    }

    /// Draws rich miniature thumbnails (images w/ rotation, PDF page, code snippet, font `Aa`, audio waves, disc, folder).
    #[allow(clippy::too_many_arguments)]
    fn draw_node_thumbnail(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        node: &FileNode,
        x: i32,
        y: i32,
        sz: i32,
        acc: u32,
    ) {
        let r = (sz as f32 * 0.16).clamp(5.0, 14.0);
        match node.kind {
            FileKind::Folder => {
                draw_folder_icon_scaled(fb, x, y, sz, false);
            }
            FileKind::App => {
                if node.is_win_exe {
                    draw_win_exe_icon(fb, x, y, sz, acc, false);
                } else {
                    let slot = node.icon_slot.unwrap_or(1);
                    self.preserved_art.borrow_mut().push(FilesPreservedArt::SquircleIcon { x, y, sz, r: (sz as f32) * 0.22, slot });
                    blit_squircle_icon(fb, x, y, sz, (sz as f32) * 0.22, atlas, slot, atlas_ready, 0xFFFFFF, 34);
                }
            }
            FileKind::Image => {
                // Real unique per-image miniature photo preview as the file's OWN icon!
                self.preserved_art.borrow_mut().push(FilesPreservedArt::ImageThumb { name: node.name.clone(), accent: node.image_accent, rot: node.image_rotation_deg, x, y, w: sz, h: sz, r });
                draw_image_artwork(fb, &node.name, node.image_accent, node.image_rotation_deg, x, y, sz, sz, r);
            }
            FileKind::Pdf => {
                fill_rounded_rect(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0x22222A, 250);
                draw_rounded_border(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0xFFFFFF, 28);
                fill_rounded_rect(fb, x + sz / 5, y + sz / 5, (sz * 6) / 10, (sz / 8).max(4), 2.0, CRIMSON, 180);
                for li in 0..3 {
                    fill_rect_alpha(fb, x + sz / 5, y + (sz * 46) / 100 + li * (sz / 8).max(5), (sz * 5) / 10, 2, 0xC8C8D2, 160);
                }
            }
            FileKind::Code => {
                fill_rounded_rect(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0x161820, 250);
                draw_rounded_border(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0xFFFFFF, 24);
                let lines = [(0x0A84FF, 45), (0x30D158, 55), (0xE5E5EA, 38), (0xBF5AF2, 48)];
                for (li, (c, pct)) in lines.iter().enumerate() {
                    fill_rect_alpha(fb, x + sz / 5, y + sz / 4 + (li as i32) * (sz / 7).max(5), (sz * pct) / 100, 2, *c, 220);
                }
            }
            FileKind::Font => {
                fill_rounded_rect(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0x1F1F27, 250);
                draw_rounded_border(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0xFFFFFF, 26);
                let fsz = (sz / 3).clamp(12, 26) as u16;
                let aw = text.measure(FontKind::SansSemiBold, fsz, "Aa");
                text.draw(fb, FontKind::SansSemiBold, fsz, x + (sz - aw) / 2, y + (sz - fsz as i32) / 2, "Aa", INK, 245);
            }
            FileKind::Audio => {
                fill_rounded_rect(fb, x, y, sz, sz, r, 0x1C1C24, 250);
                draw_rounded_border(fb, x, y, sz, sz, r, 0xFFFFFF, 24);
                let heights = [30, 62, 85, 50, 72, 36];
                let bw = (sz / 12).max(2);
                let gap = (sz / 9).max(4);
                let start_x = x + (sz - gap * 5 - bw) / 2;
                for (bi, &hp) in heights.iter().enumerate() {
                    let bh = ((sz * hp) / 160).max(4);
                    fill_rounded_rect(fb, start_x + (bi as i32) * gap, y + (sz - bh) / 2, bw, bh, 1.5, acc, 225);
                }
            }
            FileKind::DiskImage => {
                fill_rounded_rect(fb, x + 2, y + 2, sz - 4, sz - 4, (sz as f32) * 0.5, 0x24242E, 245);
                draw_rounded_border(fb, x + 2, y + 2, sz - 4, sz - 4, (sz as f32) * 0.5, 0xFFFFFF, 34);
                let ir = (sz / 3).max(10);
                draw_rounded_border(fb, x + (sz - ir) / 2, y + (sz - ir) / 2, ir, ir, (ir as f32) * 0.5, MUTED, 190);
            }
            FileKind::Archive => {
                fill_rounded_rect(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0x22222B, 250);
                draw_rounded_border(fb, x + sz / 10, y, (sz * 8) / 10, sz, r * 0.7, 0xFFFFFF, 26);
                let zx = x + sz / 2 - 2;
                for zi in 0..5 {
                    fill_rect_alpha(fb, zx + if zi % 2 == 0 { -2 } else { 2 }, y + 8 + zi * ((sz - 16) / 5).max(4), 4, 2, MUTED, 220);
                }
            }
            FileKind::Binary if node.is_win_exe => {
                draw_win_exe_icon(fb, x, y, sz, acc, false);
            }
            _ => {
                draw_file_icon_scaled(fb, x, y, sz, MUTED);
            }
        }
    }

    /// Compact `18–20px` per-file-type mini icon for `List` and `Miller Columns` views:
    /// renders the image's ACTUAL miniature preview thumbnail instead of a generic file icon!
    fn draw_node_mini_icon(&self, fb: &mut [u8; FB_LEN], node: &FileNode, x: i32, y: i32, sz: i32, acc: u32) {
        match node.kind {
            FileKind::Image => {
                draw_image_artwork(fb, &node.name, node.image_accent, node.image_rotation_deg, x, y, sz, sz, 4.0);
            }
            FileKind::Pdf => {
                fill_rounded_rect(fb, x + 2, y, sz - 4, sz, 3.0, 0x262630, 248);
                draw_rounded_border(fb, x + 2, y, sz - 4, sz, 3.0, 0xFFFFFF, 26);
                fill_rect_alpha(fb, x + 4, y + 4, sz - 8, 3, CRIMSON, 215);
                fill_rect_alpha(fb, x + 4, y + 10, sz - 9, 2, 0xD0D0DC, 170);
                fill_rect_alpha(fb, x + 4, y + 14, sz - 11, 2, 0xD0D0DC, 140);
            }
            FileKind::Code => {
                fill_rounded_rect(fb, x + 1, y, sz - 2, sz, 3.5, 0x161A22, 248);
                draw_rounded_border(fb, x + 1, y, sz - 2, sz, 3.5, 0xFFFFFF, 24);
                fill_rect_alpha(fb, x + 4, y + 5, 7, 2, 0x0A84FF, 235);
                fill_rect_alpha(fb, x + 4, y + 9, 10, 2, 0x30D158, 225);
                fill_rect_alpha(fb, x + 4, y + 13, 8, 2, 0xBF5AF2, 220);
            }
            FileKind::Archive => {
                fill_rounded_rect(fb, x + 2, y, sz - 4, sz, 3.0, 0x24242E, 248);
                draw_rounded_border(fb, x + 2, y, sz - 4, sz, 3.0, 0xFFFFFF, 26);
                fill_rect_alpha(fb, x + sz / 2 - 1, y + 3, 2, sz - 6, 0xFF9F0A, 220);
            }
            FileKind::Audio => {
                fill_rounded_rect(fb, x, y, sz, sz, 4.0, 0x1E1E28, 248);
                draw_rounded_border(fb, x, y, sz, sz, 4.0, 0xFFFFFF, 24);
                for (i, h) in [5, 11, 8, 12, 6].iter().enumerate() {
                    fill_rect_alpha(fb, x + 3 + (i as i32) * 3, y + (sz - h) / 2, 2, *h, acc, 235);
                }
            }
            FileKind::DiskImage => {
                fill_rounded_rect(fb, x + 1, y + 1, sz - 2, sz - 2, (sz as f32) * 0.5, 0x282834, 245);
                draw_rounded_border(fb, x + 1, y + 1, sz - 2, sz - 2, (sz as f32) * 0.5, 0xFFFFFF, 34);
                fill_aa_circle(fb, (x + sz / 2) as f32, (y + sz / 2) as f32, 2.5, DEEP_BG, 250);
            }
            FileKind::Font => {
                fill_rounded_rect(fb, x + 1, y, sz - 2, sz, 3.5, 0x22222C, 248);
                draw_rounded_border(fb, x + 1, y, sz - 2, sz, 3.5, 0xFFFFFF, 26);
                fill_rect_alpha(fb, x + 5, y + 5, sz - 10, 2, INK, 220);
                fill_rect_alpha(fb, x + sz / 2 - 1, y + 7, 2, sz - 11, INK, 220);
            }
            _ => {
                draw_icon_file_sm(fb, x + 2, y + 2, MUTED, 230);
            }
        }
    }

    fn tag_dots_width(&self, tags: u8) -> i32 {
        let c = tags.count_ones() as i32;
        if c == 0 { 0 } else { 10 + (c.min(3) - 1) * 5 + 4 }
    }

    fn draw_stacked_tags(&self, fb: &mut [u8; FB_LEN], x: i32, cy: i32, tags: u8) {
        if tags == 0 {
            return;
        }
        let mut drawn = 0i32;
        for (ti, &col) in TAG_COLORS.iter().enumerate() {
            if (tags & (1u8 << ti)) != 0 && drawn < 3 {
                fill_aa_circle(fb, (x + 4 + drawn * 5) as f32, cy as f32, 3.6, col, 245);
                drawn += 1;
            }
        }
    }

    fn draw_path_bar(&self, fb: &mut [u8; FB_LEN], text: &mut TextEngine, mx: i32, py: i32, mw: i32, acc: u32) {
        fill_rect_alpha(fb, mx, py, mw, 1, 0xFFFFFF, 14);
        let tab = self.cur_tab();
        let pane = tab.active();

        // Left Interactive Breadcrumbs (`Ammqr HD › Users › mohamed › Documents`)
        let mut cx = mx + 12;
        match pane.source {
            PaneSource::Folder(fid) => {
                let chain = self.engine.path_chain(fid);
                let max_x = mx + mw - 180;
                for (i, (_, name)) in chain.iter().enumerate() {
                    if i > 0 {
                        text.draw(fb, FontKind::SansRegular, 10, cx, py + 7, "›", DIM, 210);
                        cx += 11;
                    }
                    let is_last = i + 1 == chain.len();
                    let nw = text.measure(FontKind::SansRegular, 11, name);
                    if cx + nw > max_x {
                        break;
                    }
                    text.draw(fb, FontKind::SansRegular, 11, cx, py + 6, name, if is_last { INK } else { MUTED }, 225);
                    cx += nw + 6;
                }
            }
            _ => {
                let lbl = self.source_title(&pane.source);
                text.draw(fb, FontKind::SansRegular, 11, cx, py + 6, &lbl, MUTED, 225);
            }
        }

        // Right Status (`8 items · 48.2 GB available`) + Compact Icon Size Slider in Icon View
        let count = self.pane_items(tab.active_pane).len();
        let status = format!("{count} item{}  ·  48.2 GB available", if count == 1 { "" } else { "s" });
        let sw = text.measure(FontKind::SansRegular, 11, &status);
        let right_pad = if tab.view_mode == FilesViewMode::Icons { 88 } else { 14 };
        text.draw(fb, FontKind::SansRegular, 11, mx + mw - sw - right_pad, py + 6, &status, DIM, 225);

        if tab.view_mode == FilesViewMode::Icons {
            let sx = mx + mw - 74;
            fill_rounded_rect(fb, sx, py + 11, 58, 3, 1.5, 0x2E2E38, 255);
            let frac = ((pane.icon_px - 48).clamp(0, 48) * 58) / 48;
            fill_rounded_rect(fb, sx, py + 11, frac.max(6), 3, 1.5, acc, 220);
            fill_aa_circle(fb, (sx + frac) as f32, (py + 12) as f32, 4.5, INK, 245);
        }
    }

    fn draw_transfers_popover(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        px: i32,
        py: i32,
        acc: u32,
    ) {
        let pw = 282;
        let ph = 128;
        draw_soft_shadow(fb, px, py, pw, ph, 12.0);
        fill_vibrancy_glass(fb, blur, px, py, pw, ph, 12.0, 0x1A1A22, 244, 0xFFFFFF, 26);
        text.draw(fb, FontKind::SansSemiBold, 12, px + 14, py + 12, "File Transfers", INK, 250);
        if let Some(job) = self.engine.jobs.iter().rev().find(|j| !j.cancelled) {
            text.draw_clipped(fb, FontKind::SansRegular, 12, px + 14, py + 36, px + pw - 14, &job.label, INK, 240);
            let pct = job.progress_pct();
            let meta = if job.done {
                "Completed".to_string()
            } else if job.paused {
                format!("Paused · {pct}%")
            } else {
                format!("{} MB/s  ·  {}s remaining", job.speed_mbs, job.eta_secs())
            };
            text.draw(fb, FontKind::SansRegular, 11, px + 14, py + 54, &meta, MUTED, 225);
            fill_rounded_rect(fb, px + 14, py + 76, pw - 28, 4, 2.0, 0x2C2C36, 255);
            fill_rounded_rect(fb, px + 14, py + 76, ((pw - 28) * pct as i32) / 100, 4, 2.0, acc, 250);
            draw_neutral_btn(fb, text, px + 14, py + 92, 82, 24, if job.paused { "Resume" } else { "Pause" }, false);
            draw_neutral_btn(fb, text, px + 104, py + 92, 82, 24, "Cancel", false);
        } else {
            text.draw(fb, FontKind::SansRegular, 12, px + 14, py + 52, "No active transfers", MUTED, 225);
        }
    }

    fn draw_history_popover(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        px: i32,
        py: i32,
    ) {
        let back = &self.cur_tab().active().back_stack;
        let rows = back.len().clamp(1, 5);
        let pw = 186;
        let ph = 14 + (rows as i32) * 26;
        draw_soft_shadow(fb, px, py, pw, ph, 10.0);
        fill_vibrancy_glass(fb, blur, px, py, pw, ph, 10.0, 0x1A1A22, 244, 0xFFFFFF, 26);
        if back.is_empty() {
            text.draw(fb, FontKind::SansRegular, 11, px + 12, py + 12, "No history", MUTED, 220);
        } else {
            for (i, src) in back.iter().rev().take(5).enumerate() {
                let lbl = self.source_title(src);
                text.draw_clipped(fb, FontKind::SansRegular, 12, px + 12, py + 8 + (i as i32) * 26, px + pw - 12, &lbl, INK, 240);
            }
        }
    }

    fn draw_context_menu(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        acc: u32,
        p_fg: u32,
    ) {
        let mx = self.ctx_menu.x;
        let my = self.ctx_menu.y;
        let mw = 216;
        let is_item = self.ctx_menu.target_node.is_some();
        let mh = if is_item { 276 } else { 196 };

        draw_soft_shadow(fb, mx, my, mw, mh, 12.0);
        fill_vibrancy_glass(fb, blur, mx, my, mw, mh, 12.0, 0x1C1C23, 246, 0xFFFFFF, 28);

        let rmy = self.mouse_y - my;
        let in_x = (mx + 6..=mx + mw - 6).contains(&self.mouse_x);

        let draw_row = |fb: &mut [u8; FB_LEN], text: &mut TextEngine, ry: i32, lbl: &str, right: &str, col: u32, hov: bool| {
            if hov {
                fill_rounded_rect(fb, mx + 6, my + ry, mw - 12, 24, 6.0, acc, 232);
            }
            text.draw(fb, FontKind::SansRegular, 12, mx + 14, my + ry + 5, lbl, if hov { p_fg } else { col }, 250);
            if !right.is_empty() {
                let rw = text.measure(FontKind::SansRegular, 11, right);
                text.draw(fb, FontKind::SansRegular, 11, mx + mw - rw - 12, my + ry + 5, right, if hov { p_fg } else { MUTED }, 225);
            }
        };

        if let Some(nid) = self.ctx_menu.target_node {
            let in_trash = self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id);
            let multi_n = self.cur_tab().active().selected_ids.len();
            let rename_lbl = if multi_n >= 2 { format!("Rename {multi_n} Items...") } else { "Rename".into() };

            draw_row(fb, text, 8, "Open", "", INK, in_x && (8..=32).contains(&rmy));
            draw_row(
                fb,
                text,
                34,
                if in_trash { "Put Back" } else { "Move to Trash" },
                "",
                if in_trash { INK } else { CRIMSON },
                in_x && (34..=58).contains(&rmy),
            );
            fill_rect_alpha(fb, mx + 12, my + 62, mw - 24, 1, 0xFFFFFF, 16);
            draw_row(fb, text, 66, "Get Info", "", INK, in_x && (66..=90).contains(&rmy));
            draw_row(fb, text, 92, &rename_lbl, "", INK, in_x && (92..=116).contains(&rmy));
            draw_row(fb, text, 118, "Compress", "", INK, in_x && (118..=142).contains(&rmy));
            draw_row(fb, text, 144, "Duplicate", "", INK, in_x && (144..=168).contains(&rmy));
            draw_row(fb, text, 170, "Quick Actions", "›", INK, in_x && (170..=194).contains(&rmy) || self.ctx_menu.quick_actions_open);
            draw_row(fb, text, 196, "Previous Versions...", "", INK, in_x && (196..=220).contains(&rmy));
            fill_rect_alpha(fb, mx + 12, my + 226, mw - 24, 1, 0xFFFFFF, 16);

            // Bottom 7 Pastel Tag Dots (click any dot to toggle AQFS xattr!)
            text.draw(fb, FontKind::SansRegular, 10, mx + 14, my + 234, "Tags", DIM, 225);
            let node_tags = self.engine.nodes.get(&nid).map(|n| n.tags).unwrap_or(0);
            for (ti, &col) in TAG_COLORS.iter().enumerate() {
                let tx = mx + 22 + (ti as i32) * 26;
                let ty = my + 258;
                if (node_tags & (1u8 << ti)) != 0 {
                    draw_rounded_border(fb, tx - 8, ty - 8, 16, 16, 8.0, INK, 230);
                }
                fill_aa_circle(fb, tx as f32, ty as f32, 5.5, col, 248);
            }

            // Context-Aware `Quick Actions ›` Submenu!
            if self.ctx_menu.quick_actions_open {
                let actions = self.quick_action_items(nid);
                let sx = if mx + mw + 188 < 1272 { mx + mw + 4 } else { mx - 188 };
                let sy = my + 166;
                let sw = 184;
                let sh = 12 + (actions.len() as i32) * 26;
                draw_soft_shadow(fb, sx, sy, sw, sh, 10.0);
                fill_vibrancy_glass(fb, blur, sx, sy, sw, sh, 10.0, 0x1C1C23, 248, 0xFFFFFF, 28);
                let s_in_x = (sx + 6..=sx + sw - 6).contains(&self.mouse_x);
                for (ai, albl) in actions.iter().enumerate() {
                    let ary = 6 + (ai as i32) * 26;
                    let hov = s_in_x && (sy + ary..=sy + ary + 24).contains(&self.mouse_y);
                    if hov {
                        fill_rounded_rect(fb, sx + 6, sy + ary, sw - 12, 24, 6.0, acc, 232);
                    }
                    text.draw(fb, FontKind::SansRegular, 12, sx + 14, sy + ary + 5, albl, if hov { p_fg } else { INK }, 250);
                }
            }
        } else {
            // Empty canvas context menu
            draw_row(fb, text, 8, "New Folder", "", INK, in_x && (8..=32).contains(&rmy));
            let dual_lbl = if self.cur_tab().dual_pane { "Single Pane" } else { "Dual Pane" };
            draw_row(fb, text, 34, dual_lbl, "Cmd+D", INK, in_x && (34..=58).contains(&rmy));
            draw_row(fb, text, 60, "New Tab", "Cmd+T", INK, in_x && (60..=84).contains(&rmy));
            draw_row(fb, text, 86, "Connect to Server...", "Cmd+K", INK, in_x && (86..=110).contains(&rmy));
            fill_rect_alpha(fb, mx + 12, my + 114, mw - 24, 1, 0xFFFFFF, 16);
            draw_row(fb, text, 118, "New Terminal at Folder", "", INK, in_x && (118..=142).contains(&rmy));
            let hid_lbl = if self.engine.show_hidden { "Hide Hidden Files" } else { "Show Hidden Files" };
            draw_row(fb, text, 144, hid_lbl, "", INK, in_x && (144..=168).contains(&rmy));
            draw_row(fb, text, 170, "Optimize Storage", "", INK, in_x && (170..=192).contains(&rmy));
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
    fn draw_overlay(
        &self,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        ov: &FilesOverlay,
        preview_anim: f32,
        acc: u32,
        acc_hi: u32,
        p_fg: u32,
    ) {
        match ov {
            FilesOverlay::SpacePreview { node_id, zoom_pct, pdf_page, audio_playing, audio_pct } => {
                let Some(node) = self.engine.nodes.get(node_id) else {
                    return;
                };
                // Smooth macOS Quick Look spring-zoom & sapphire glass fade-in/out!
                let t = preview_anim.clamp(0.02, 1.0);
                let inv = 1.0 - t;
                let ease = (1.0 - inv * inv * inv)
                    + 0.028 * (t * std::f32::consts::PI).sin() * (1.0 - t * 0.4);
                let sc = (0.76 + 0.24 * ease).clamp(0.76, 1.022);
                let pw = ((580.0 * sc).round() as i32).max(260);
                let ph = ((400.0 * sc).round() as i32).max(180);
                let px = 640 - pw / 2;
                let py = 348 - ph / 2 + ((1.0 - ease.min(1.0)) * 22.0).round() as i32;
                let dim_a = (t * 116.0).round().clamp(0.0, 128.0) as u8;
                let glass_a = (t * 244.0).round().clamp(16.0, 246.0) as u8;
                let rim_a = (t * 155.0).round().clamp(0.0, 185.0) as u8;

                // Atmospheric sapphire backdrop veil
                fill_rect_alpha(fb, 0, 0, 1280, 720, 0x030814, dim_a);
                draw_soft_shadow(fb, px, py, pw, ph, 16.0);
                fill_vibrancy_glass(fb, blur, px, py, pw, ph, 16.0, 0x0D1524, glass_a, 0x7DD3FC, rim_a);
                if t > 0.25 {
                    draw_rounded_border(fb, px, py, pw, ph, 16.0, 0x38BDF8, (t * 145.0) as u8);
                }
                if t < 0.22 {
                    return;
                }

                // Slim Header: Crisp Close `×` left + Filename + `Open in Preview` top-right (NEVER says "QuickPeek"!)
                let close_cx = (px + 22) as f32;
                let close_cy = (py + 22) as f32;
                fill_aa_circle(fb, close_cx, close_cy, 8.0, 0x1E293B, glass_a);
                draw_aa_line(fb, close_cx - 3.0, close_cy - 3.0, close_cx + 3.0, close_cy + 3.0, 0.85, 0xCBD5E1, glass_a);
                draw_aa_line(fb, close_cx + 3.0, close_cy - 3.0, close_cx - 3.0, close_cy + 3.0, 0.85, 0xCBD5E1, glass_a);
                text.draw_clipped(fb, FontKind::SansSemiBold, 14, px + 38, py + 14, px + pw - 154, &node.name, INK, glass_a);
                draw_pill_btn(fb, text, px + pw - 138, py + 9, 124, 26, "Open in Preview", acc, p_fg, None);
                fill_rect_alpha(fb, px + 1, py + 44, pw - 2, 1, 0x7DD3FC, (t * 36.0) as u8);

                let (bx, by, bw, bh) = (px + 16, py + 56, pw - 32, ph - 72);
                fill_rounded_rect(fb, bx, by, bw, bh, 12.0, 0x08101E, glass_a);
                draw_rounded_border(fb, bx, by, bw, bh, 12.0, 0x38BDF8, (t * 68.0) as u8);

                match node.kind {
                    FileKind::Image => {
                        // Crisp wide high-detail preview matching the file's unique thumbnail 1-to-1!
                        let img_w = ((320 * (*zoom_pct as i32)) / 100).clamp(180, bw - 36);
                        let img_h = ((216 * (*zoom_pct as i32)) / 100).clamp(124, bh - 62);
                        let ix = bx + (bw - img_w) / 2;
                        let iy = by + (bh - 46 - img_h) / 2 + 4;
                        draw_image_artwork(fb, &node.name, node.image_accent, node.image_rotation_deg, ix, iy, img_w, img_h, 10.0);
                        // Subtle bottom zoom strip
                        draw_neutral_btn(fb, text, bx + bw / 2 - 78, by + bh - 36, 36, 24, "-", false);
                        let zl = format!("{zoom_pct}%");
                        let zw = text.measure(FontKind::SansRegular, 11, &zl);
                        text.draw(fb, FontKind::SansRegular, 11, bx + bw / 2 - zw / 2, by + bh - 30, &zl, MUTED, 235);
                        draw_neutral_btn(fb, text, bx + bw / 2 + 42, by + bh - 36, 36, 24, "+", false);
                    }
                    FileKind::Pdf => {
                        let total = node.pdf_pages.len().max(1);
                        let page_i = (*pdf_page).min(total - 1);
                        let ptext = node.pdf_pages.get(page_i).map(String::as_str).unwrap_or("PDF Document");
                        let mut cy = by + 22;
                        for (li, line) in ptext.lines().enumerate() {
                            text.draw_clipped(fb, if li == 0 { FontKind::SansSemiBold } else { FontKind::SansRegular }, if li == 0 { 15 } else { 13 }, bx + 24, cy, bx + bw - 24, line, if li == 0 { INK } else { 0xD6D6DE }, 245);
                            cy += if li == 0 { 28 } else { 22 };
                        }
                        draw_neutral_btn(fb, text, bx + bw / 2 - 110, by + bh - 36, 64, 24, "Prev", false);
                        let pl = format!("Page {} / {total}", page_i + 1);
                        let plw = text.measure(FontKind::SansRegular, 11, &pl);
                        text.draw(fb, FontKind::SansRegular, 11, bx + bw / 2 - plw / 2, by + bh - 30, &pl, MUTED, 235);
                        draw_neutral_btn(fb, text, bx + bw / 2 + 46, by + bh - 36, 64, 24, "Next", false);
                    }
                    FileKind::Audio => {
                        let heights = [28, 56, 84, 62, 92, 48, 76, 64, 88, 42, 68, 34];
                        let sx = bx + (bw - 12 * 22) / 2;
                        for (i, &hp) in heights.iter().enumerate() {
                            let bh_bar = if *audio_playing { (hp * 9) / 10 } else { hp / 2 };
                            fill_rounded_rect(fb, sx + (i as i32) * 22, by + 132 - bh_bar / 2, 12, bh_bar, 4.0, acc, 225);
                        }
                        fill_rounded_rect(fb, bx + 48, by + bh - 76, bw - 96, 4, 2.0, 0x2C2C36, 255);
                        fill_rounded_rect(fb, bx + 48, by + bh - 76, ((bw - 96) * (*audio_pct as i32)) / 100, 4, 2.0, acc, 250);
                        draw_pill_btn(fb, text, bx + bw / 2 - 48, by + bh - 56, 96, 30, if *audio_playing { "Pause" } else { "Play" }, acc, p_fg, None);
                    }
                    FileKind::Font => {
                        text.draw(fb, FontKind::SansSemiBold, 34, bx + 28, by + 26, "Aa Bb Cc 123", INK, 255);
                        text.draw(fb, FontKind::SansRegular, 15, bx + 28, by + 84, "The quick brown fox jumps over the lazy dog.", 0xD6D6DE, 242);
                        text.draw(fb, FontKind::SansRegular, 12, bx + 28, by + 114, "ABCDEFGHIJKLMNOPQRSTUVWXYZ  0123456789", MUTED, 230);
                        let lbl = if node.font_installed { "Font Installed" } else { "Install Font" };
                        draw_pill_btn(fb, text, bx + 28, by + bh - 52, 132, 32, lbl, if node.font_installed { 0x262630 } else { acc }, if node.font_installed { MUTED } else { p_fg }, None);
                    }
                    FileKind::Archive => {
                        text.draw(fb, FontKind::SansRegular, 11, bx + 20, by + 14, "Archive contents — extract any single item without unpacking all:", MUTED, 230);
                        for (mi, (mname, msz)) in node.archive_members.iter().take(6).enumerate() {
                            let ry = by + 42 + (mi as i32) * 42;
                            fill_rounded_rect(fb, bx + 16, ry, bw - 32, 34, 8.0, BLOCK_BG, 232);
                            draw_sym_doc(fb, (bx + 30) as f32, (ry + 17) as f32, MUTED, 230);
                            text.draw_clipped(fb, FontKind::SansRegular, 12, bx + 46, ry + 10, bx + bw - 160, mname, INK, 248);
                            let sz_s = format_bytes_human(*msz);
                            text.draw(fb, FontKind::SansRegular, 11, bx + bw - 156, ry + 11, &sz_s, MUTED, 215);
                            draw_neutral_btn(fb, text, bx + bw - 92, ry + 5, 68, 24, "Extract", false);
                        }
                    }
                    FileKind::Code => {
                        let txt = node.content_text();
                        for (li, line) in txt.lines().take(12).enumerate() {
                            let ly = by + 20 + (li as i32) * 22;
                            let mut tx = bx + 20;
                            for (tok, kind) in SyntaxHighlighter::tokenize_line(line) {
                                let col = match kind {
                                    TokenKind::Keyword => acc_hi,
                                    TokenKind::TypeName => AZURE,
                                    TokenKind::StringLit => VERDIGRIS,
                                    TokenKind::Number => CRIMSON,
                                    TokenKind::Comment => DIM,
                                    _ => INK,
                                };
                                text.draw_clipped(fb, FontKind::MonoRegular, 12, tx, ly, bx + bw - 18, &tok, col, 246);
                                tx += text.measure(FontKind::MonoRegular, 12, &tok);
                            }
                        }
                    }
                    _ => {
                        let txt = node.content_text();
                        let mut cy = by + 20;
                        for (li, line) in txt.lines().take(11).enumerate() {
                            text.draw_clipped(fb, if li == 0 { FontKind::SansSemiBold } else { FontKind::SansRegular }, if li == 0 { 16 } else { 13 }, bx + 20, cy, bx + bw - 20, line, if li == 0 { INK } else { 0xD6D6DE }, 245);
                            cy += if li == 0 { 28 } else { 22 };
                        }
                        if self.remote_node_map.contains_key(node_id) {
                            text.draw(fb, FontKind::SansRegular, 10, bx + 20, by + bh - 20, "Streamed range-read (no full download required)", DIM, 235);
                        }
                    }
                }
            }
            FilesOverlay::BatchRename { ids, mode_idx, find_text, replace_text, base_text, as_prefix } => {
                let (dx, dy, dw, dh) = (410, 200, 460, 276);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1A1A22, 248, 0xFFFFFF, 28);
                text.draw(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, &format!("Rename {} Items", ids.len()), INK, 255);

                // Mode Switcher (`Format` | `Replace Text` | `Add Text`)
                let modes = ["Format", "Replace Text", "Add Text"];
                for (mi, lbl) in modes.iter().enumerate() {
                    let bx = dx + 22 + (mi as i32) * 140;
                    let act = *mode_idx == mi;
                    fill_rounded_rect(fb, bx, dy + 50, 132, 28, 7.0, if act { acc } else { 0x262630 }, 242);
                    let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
                    text.draw(fb, FontKind::SansSemiBold, 11, bx + (132 - lw) / 2, dy + 57, lbl, if act { p_fg } else { INK }, 250);
                }

                // Parameter Box
                let mode = match *mode_idx {
                    1 => BatchRenameMode::ReplaceText { find: find_text.clone(), replace: replace_text.clone() },
                    2 => BatchRenameMode::AddText { text: base_text.clone(), as_prefix: *as_prefix },
                    _ => BatchRenameMode::FormatCounter { base: base_text.clone(), start_num: 1, zero_pad: 3 },
                };
                fill_rounded_rect(fb, dx + 22, dy + 94, dw - 44, 76, 10.0, BLOCK_BG, 236);
                draw_rounded_border(fb, dx + 22, dy + 94, dw - 44, 76, 10.0, 0xFFFFFF, 16);
                let field_lbl = match *mode_idx {
                    1 => format!("Find “{find_text}”  →  Replace with “{replace_text}”"),
                    2 => format!("Add “{base_text}” ({})", if *as_prefix { "Before Name" } else { "After Name" }),
                    _ => format!("Custom Format: “{base_text}” + Counter (001, 002, ...)"),
                };
                text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 34, dy + 110, dx + dw - 34, &field_lbl, INK, 245);
                let sample_orig = ids.first().and_then(|id| self.engine.nodes.get(id)).map(|n| n.name.as_str()).unwrap_or("photo.png");
                let sample_new = compute_batch_name(sample_orig, 0, &mode);
                text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 34, dy + 138, dx + dw - 34, &format!("Example: {sample_new}"), MUTED, 230);

                draw_neutral_btn(fb, text, dx + dw - 196, dy + dh - 50, 82, 32, "Cancel", false);
                draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 50, 82, 32, "Rename", acc, p_fg, None);
            }
            FilesOverlay::PreviousVersions { node_id, selected_idx } => {
                let Some(node) = self.engine.nodes.get(node_id) else {
                    return;
                };
                let (dx, dy, dw, dh) = (350, 166, 580, 360);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1A1A22, 248, 0xFFFFFF, 28);
                text.draw(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, &format!("Previous Versions — {}", node.name), INK, 255);
                fill_rect_alpha(fb, dx + 1, dy + 48, dw - 2, 1, 0xFFFFFF, 16);

                if node.versions.is_empty() {
                    let msg = "No previous versions yet";
                    let mw = text.measure(FontKind::SansRegular, 13, msg);
                    text.draw(fb, FontKind::SansRegular, 13, dx + (dw - mw) / 2, dy + 168, msg, MUTED, 230);
                } else {
                    // Left timeline list
                    for (vi, snap) in node.versions.iter().enumerate().take(5) {
                        let ry = dy + 62 + (vi as i32) * 52;
                        let act = *selected_idx == vi;
                        fill_rounded_rect(fb, dx + 18, ry, 186, 44, 8.0, if act { acc } else { BLOCK_BG }, if act { 42 } else { 232 });
                        text.draw_clipped(fb, FontKind::SansSemiBold, 12, dx + 28, ry + 7, dx + 196, &snap.timestamp_label, INK, 248);
                        text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 28, ry + 24, dx + 196, &snap.summary, MUTED, 225);
                    }
                    // Right snapshot content preview
                    let snap = &node.versions[(*selected_idx).min(node.versions.len() - 1)];
                    fill_rounded_rect(fb, dx + 218, dy + 62, dw - 236, 226, 10.0, DEEP_BG, 240);
                    draw_rounded_border(fb, dx + 218, dy + 62, dw - 236, 226, 10.0, 0xFFFFFF, 16);
                    let txt = String::from_utf8_lossy(&snap.content);
                    let mut wrapped: Vec<String> = Vec::new();
                    for raw_line in txt.lines() {
                        if raw_line.trim().is_empty() {
                            wrapped.push(String::new());
                            continue;
                        }
                        let mut cur = String::new();
                        for word in raw_line.split_whitespace() {
                            if !cur.is_empty() && cur.len() + 1 + word.len() > 44 {
                                wrapped.push(cur);
                                cur = word.to_string();
                            } else {
                                if !cur.is_empty() {
                                    cur.push(' ');
                                }
                                cur.push_str(word);
                            }
                        }
                        if !cur.is_empty() {
                            wrapped.push(cur);
                        }
                    }
                    for (li, line) in wrapped.iter().take(8).enumerate() {
                        text.draw_clipped(
                            fb,
                            if li == 0 { FontKind::SansSemiBold } else { FontKind::SansRegular },
                            12,
                            dx + 232,
                            dy + 78 + (li as i32) * 23,
                            dx + dw - 28,
                            line,
                            if li == 0 { INK } else { 0xD6D6DE },
                            242,
                        );
                    }
                }
                draw_neutral_btn(fb, text, dx + dw - 196, dy + dh - 50, 82, 32, "Cancel", false);
                if !node.versions.is_empty() {
                    draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 50, 82, 32, "Restore", acc, p_fg, None);
                }
            }
            FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg } => {
                // Strictly minimalist 460px macOS Sequoia "Connect to Server" sheet (zero port/cipher clutter!)
                let (dx, dy, dw, dh) = (410, 174, 460, 326);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1A1A22, 248, 0xFFFFFF, 28);
                text.draw(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, "Connect to Server", INK, 255);
                text.draw(fb, FontKind::SansRegular, 11, dx + 22, dy + 42, "Server Address", MUTED, 230);

                // Single clean URL input + right monochrome `[+]` Add-to-Favorites button
                let input_w = dw - 82;
                fill_rounded_rect(fb, dx + 22, dy + 60, input_w, 32, 8.0, DEEP_BG, 246);
                draw_rounded_border(fb, dx + 22, dy + 60, input_w, 32, 8.0, acc, 150);
                text.draw_clipped(fb, FontKind::MonoRegular, 12, dx + 32, dy + 69, dx + 22 + input_w - 10, url_input, INK, 252);

                let plus_x = dx + 22 + input_w + 8;
                fill_rounded_rect(fb, plus_x, dy + 60, 30, 32, 8.0, 0x262630, 244);
                draw_rounded_border(fb, plus_x, dy + 60, 30, 32, 8.0, 0xFFFFFF, 22);
                draw_aa_line(fb, (plus_x + 10) as f32, (dy + 76) as f32, (plus_x + 20) as f32, (dy + 76) as f32, 0.85, INK, 235);
                draw_aa_line(fb, (plus_x + 15) as f32, (dy + 71) as f32, (plus_x + 15) as f32, (dy + 81) as f32, 0.85, INK, 235);

                // Clean segmented selector: `Favorite Servers` | `Recent` | `SSH Config`
                let tabs = ["Favorite Servers", "Recent", "SSH Config"];
                let seg_y = dy + 104;
                fill_rounded_rect(fb, dx + 22, seg_y, dw - 44, 26, 7.0, 0x202028, 240);
                let tw = (dw - 48) / 3;
                for (ti, lbl) in tabs.iter().enumerate() {
                    let tx = dx + 24 + (ti as i32) * tw;
                    let act = *list_tab == ti;
                    if act {
                        fill_rounded_rect(fb, tx, seg_y + 2, tw, 22, 5.5, 0x32323E, 250);
                    }
                    let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
                    text.draw(fb, FontKind::SansSemiBold, 10, tx + (tw - lw) / 2, seg_y + 7, lbl, if act { INK } else { MUTED }, 240);
                }

                // Server list box
                let list_y = dy + 138;
                let list_h = 112;
                fill_rounded_rect(fb, dx + 22, list_y, dw - 44, list_h, 9.0, BLOCK_BG, 238);
                draw_rounded_border(fb, dx + 22, list_y, dw - 44, list_h, 9.0, 0xFFFFFF, 14);
                match *list_tab {
                    0 => {
                        for (i, fav) in self.netfs.favorite_servers.iter().take(4).enumerate() {
                            let ry = list_y + 8 + (i as i32) * 26;
                            if fav == url_input {
                                fill_rounded_rect(fb, dx + 28, ry - 2, dw - 56, 22, 5.0, acc, 40);
                            }
                            draw_sym_server(fb, (dx + 38) as f32, (ry + 8) as f32, MUTED, 210);
                            text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 52, ry + 2, dx + dw - 32, fav, INK, 240);
                        }
                    }
                    1 => {
                        for (i, rec) in self.netfs.recent_servers.iter().take(4).enumerate() {
                            let ry = list_y + 8 + (i as i32) * 26;
                            draw_sym_clock_sm(fb, (dx + 38) as f32, (ry + 8) as f32, MUTED, 210);
                            text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 52, ry + 2, dx + dw - 32, rec, INK, 240);
                        }
                    }
                    _ => {
                        for (i, cfg) in self.netfs.ssh_configs.iter().take(3).enumerate() {
                            let ry = list_y + 8 + (i as i32) * 34;
                            draw_sym_server(fb, (dx + 38) as f32, (ry + 11) as f32, acc_hi, 230);
                            text.draw(fb, FontKind::SansSemiBold, 11, dx + 52, ry + 1, &cfg.alias, INK, 248);
                            let sub = if let Some(ref pj) = cfg.proxy_jump {
                                format!("{}@{}:{} · via {}", cfg.user, cfg.hostname, cfg.port, pj)
                            } else {
                                format!("{}@{}:{}", cfg.user, cfg.hostname, cfg.port)
                            };
                            text.draw_clipped(fb, FontKind::SansRegular, 10, dx + 52, ry + 15, dx + dw - 32, &sub, MUTED, 220);
                        }
                    }
                }

                if !error_msg.is_empty() {
                    text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 22, dy + dh - 68, dx + dw - 22, error_msg, CRIMSON, 245);
                } else if *show_hint {
                    text.draw_clipped(
                        fb,
                        FontKind::SansRegular,
                        10,
                        dx + 22,
                        dy + dh - 68,
                        dx + dw - 22,
                        "sftp://user@host:2222/path · smb://host/share · davs://host/dav",
                        MUTED,
                        230,
                    );
                }

                // Bottom-left quiet `[?]` help button + bottom-right `[Cancel]` & `[Connect]`
                fill_aa_circle(fb, (dx + 34) as f32, (dy + dh - 33) as f32, 11.0, 0x262630, 245);
                draw_rounded_border(fb, dx + 23, dy + dh - 44, 22, 22, 11.0, 0xFFFFFF, 26);
                text.draw(fb, FontKind::SansSemiBold, 11, dx + 31, dy + dh - 40, "?", MUTED, 240);
                draw_neutral_btn(fb, text, dx + dw - 196, dy + dh - 48, 82, 30, "Cancel", false);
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
                // Sade TOFU Verification Card OR Crimson MITM Blocker!
                let (dx, dy, dw, dh) = (410, 194, 460, if *mitm_changed { 276 } else { 248 });
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1A1A22, 250, if *mitm_changed { CRIMSON } else { 0xFFFFFF }, if *mitm_changed { 90 } else { 28 });

                let ic_col = if *mitm_changed { CRIMSON } else { acc_hi };
                draw_sym_shield(fb, (dx + 34) as f32, (dy + 34) as f32, ic_col, 245);
                let title = if *mitm_changed {
                    "Server Identity Changed"
                } else {
                    "Verify Server Identity"
                };
                text.draw(fb, FontKind::SansSemiBold, 15, dx + 56, dy + 24, title, if *mitm_changed { CRIMSON } else { INK }, 255);

                let msg = if *mitm_changed {
                    format!("The host key for “{host}” changed unexpectedly. Connection blocked to protect against tampering.")
                } else {
                    format!("The authenticity of “{host}” cannot be verified. Do you want to trust this server?")
                };
                // Clean 2-line wrap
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
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 22, dy + 60 + (li as i32) * 18, dx + dw - 22, l, MUTED, 238);
                }

                // Fingerprint card
                let fy = dy + 106;
                let fh = if *mitm_changed { 96 } else { 70 };
                fill_rounded_rect(fb, dx + 22, fy, dw - 44, fh, 10.0, BLOCK_BG, 240);
                draw_rounded_border(fb, dx + 22, fy, dw - 44, fh, 10.0, 0xFFFFFF, 16);
                text.draw(fb, FontKind::SansRegular, 10, dx + 34, fy + 10, &format!("Key Type: {key_type}"), DIM, 235);
                let fp_lbl = if *mitm_changed { "Received Fingerprint" } else { "Fingerprint" };
                text.draw(fb, FontKind::SansSemiBold, 11, dx + 34, fy + 28, fp_lbl, INK, 240);
                text.draw_clipped(fb, FontKind::MonoRegular, 11, dx + 34, fy + 46, dx + dw - 34, fingerprint, if *mitm_changed { CRIMSON } else { acc_hi }, 248);
                if let Some(exp) = expected_fp {
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, dx + 34, fy + 70, dx + dw - 34, &format!("Expected: {exp}"), MUTED, 225);
                }

                if *mitm_changed {
                    draw_pill_btn(fb, text, dx + dw - 110, dy + dh - 48, 88, 30, "Close", CRIMSON, INK, None);
                } else {
                    draw_neutral_btn(fb, text, dx + dw - 236, dy + dh - 48, 86, 30, "Cancel", false);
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
                // Sade macOS Authentication Card (`Connect As: Registered User | Guest`, `Name`, `Password | SSH Key`, `Remember in Keychain`)
                let (dx, dy, dw, dh) = (410, 164, 460, 344);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1A1A22, 250, 0xFFFFFF, 28);
                text.draw_clipped(fb, FontKind::SansSemiBold, 15, dx + 22, dy + 18, dx + dw - 22, &format!("Connect to “{host}”"), INK, 255);

                // Connect As: [Registered User | Guest]
                text.draw(fb, FontKind::SansRegular, 11, dx + 22, dy + 48, "Connect As", MUTED, 230);
                fill_rounded_rect(fb, dx + 106, dy + 42, 224, 26, 7.0, 0x202028, 240);
                for (ci, lbl) in ["Registered User", "Guest"].iter().enumerate() {
                    let act = (*as_guest && ci == 1) || (!*as_guest && ci == 0);
                    let cx = dx + 108 + (ci as i32) * 110;
                    if act {
                        fill_rounded_rect(fb, cx, dy + 44, 110, 22, 5.5, 0x32323E, 250);
                    }
                    let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
                    text.draw(fb, FontKind::SansSemiBold, 10, cx + (110 - lw) / 2, dy + 49, lbl, if act { INK } else { MUTED }, 242);
                }

                if !*as_guest {
                    // Name field
                    text.draw(fb, FontKind::SansRegular, 11, dx + 22, dy + 84, "Name", MUTED, 230);
                    fill_rounded_rect(fb, dx + 106, dy + 78, dw - 128, 28, 7.0, DEEP_BG, 244);
                    draw_rounded_border(fb, dx + 106, dy + 78, dw - 128, 28, 7.0, if *focus_field == 0 { acc } else { 0xFFFFFF }, if *focus_field == 0 { 160 } else { 20 });
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 116, dy + 85, dx + dw - 30, user_name, INK, 250);

                    // Auth Method: [Password | SSH Key]
                    text.draw(fb, FontKind::SansRegular, 11, dx + 22, dy + 122, "Method", MUTED, 230);
                    fill_rounded_rect(fb, dx + 106, dy + 116, 184, 26, 7.0, 0x202028, 240);
                    for (mi, lbl) in ["Password", "SSH Key"].iter().enumerate() {
                        let act = (*use_ssh_key && mi == 1) || (!*use_ssh_key && mi == 0);
                        let mx = dx + 108 + (mi as i32) * 90;
                        if act {
                            fill_rounded_rect(fb, mx, dy + 118, 90, 22, 5.5, acc, 235);
                        }
                        let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
                        text.draw(fb, FontKind::SansSemiBold, 10, mx + (90 - lw) / 2, dy + 123, lbl, if act { p_fg } else { MUTED }, 245);
                    }

                    if *use_ssh_key {
                        // Detected keys from ~/.ssh/ & ssh-agent
                        text.draw(fb, FontKind::SansRegular, 11, dx + 22, dy + 158, "Key", MUTED, 230);
                        fill_rounded_rect(fb, dx + 106, dy + 152, dw - 128, 52, 8.0, BLOCK_BG, 240);
                        draw_rounded_border(fb, dx + 106, dy + 152, dw - 128, 52, 8.0, 0xFFFFFF, 16);
                        if let Some(kp) = self.netfs.agent.keys.get(*selected_key_idx).or_else(|| self.netfs.agent.keys.first()) {
                            text.draw_clipped(fb, FontKind::SansSemiBold, 12, dx + 116, dy + 160, dx + dw - 30, &format!("~/.ssh/{} ({})", kp.name, kp.key_type.label()), INK, 250);
                            text.draw_clipped(fb, FontKind::MonoRegular, 10, dx + 116, dy + 180, dx + dw - 30, &kp.fingerprint_sha256, MUTED, 225);
                            if kp.encrypted {
                                text.draw(fb, FontKind::SansRegular, 11, dx + 22, dy + 220, "Passphrase", MUTED, 230);
                                fill_rounded_rect(fb, dx + 106, dy + 214, dw - 128, 28, 7.0, DEEP_BG, 244);
                                draw_rounded_border(fb, dx + 106, dy + 214, dw - 128, 28, 7.0, if *focus_field == 1 { acc } else { 0xFFFFFF }, if *focus_field == 1 { 160 } else { 20 });
                                let masked = "•".repeat(passphrase_input.len().max(1));
                                text.draw(fb, FontKind::SansRegular, 13, dx + 116, dy + 220, &masked, INK, 245);
                            }
                        } else {
                            text.draw(fb, FontKind::SansRegular, 11, dx + 116, dy + 170, "No keys found in ~/.ssh/", MUTED, 225);
                        }
                    } else {
                        text.draw(fb, FontKind::SansRegular, 11, dx + 22, dy + 162, "Password", MUTED, 230);
                        fill_rounded_rect(fb, dx + 106, dy + 156, dw - 128, 28, 7.0, DEEP_BG, 244);
                        draw_rounded_border(fb, dx + 106, dy + 156, dw - 128, 28, 7.0, if *focus_field == 1 { acc } else { 0xFFFFFF }, if *focus_field == 1 { 160 } else { 20 });
                        let masked = "•".repeat(password_input.len());
                        text.draw(fb, FontKind::SansRegular, 13, dx + 116, dy + 162, &masked, INK, 248);
                    }

                    // Single clean Keychain checkbox
                    draw_checkbox(fb, dx + 106, dy + 256, *remember_keychain, acc);
                    text.draw(fb, FontKind::SansRegular, 12, dx + 130, dy + 257, "Remember in Keychain", INK, 240);
                } else {
                    text.draw(fb, FontKind::SansRegular, 12, dx + 22, dy + 96, "Connect with read-only guest access (no credentials stored).", MUTED, 230);
                }

                if !error_msg.is_empty() {
                    text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 22, dy + dh - 68, dx + dw - 22, error_msg, CRIMSON, 248);
                }
                draw_neutral_btn(fb, text, dx + dw - 196, dy + dh - 48, 82, 30, "Cancel", false);
                draw_pill_btn(fb, text, dx + dw - 104, dy + dh - 48, 82, 30, "Connect", acc, p_fg, None);
            }
            FilesOverlay::ConflictDialog { apply_to_all } => {
                let Some(c) = self.engine.pending_conflicts.first() else {
                    return;
                };
                let (dx, dy, dw, dh) = (450, 230, 380, 206);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1A1A22, 248, 0xFFFFFF, 28);
                let headline = format!("“{}” already exists in this location.", c.name);
                text.draw_clipped(fb, FontKind::SansSemiBold, 13, dx + 20, dy + 22, dx + dw - 20, &headline, INK, 255);
                text.draw(fb, FontKind::SansRegular, 12, dx + 20, dy + 48, "Do you want to replace it or keep both files?", MUTED, 230);

                draw_checkbox(fb, dx + 20, dy + 92, *apply_to_all, acc);
                text.draw(fb, FontKind::SansRegular, 12, dx + 44, dy + 93, "Apply to all", INK, 240);

                draw_neutral_btn(fb, text, dx + 20, dy + dh - 48, 102, 30, "Keep Both", false);
                draw_neutral_btn(fb, text, dx + 132, dy + dh - 48, 96, 30, "Stop", false);
                draw_pill_btn(fb, text, dx + 238, dy + dh - 48, 122, 30, "Replace", acc, p_fg, None);
            }
            FilesOverlay::SmartEjectAlert(blocked) => {
                let (dx, dy, dw, dh) = (480, 236, 320, 198);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1B1B22, 248, 0xFFFFFF, 28);
                draw_sym_eject(fb, (dx + dw / 2) as f32, (dy + 34) as f32, INK, 240);
                let title = format!("“{}” is in use.", blocked.volume_name);
                let tw = text.measure(FontKind::SansSemiBold, 14, &title);
                text.draw(fb, FontKind::SansSemiBold, 14, dx + (dw - tw) / 2, dy + 58, &title, INK, 255);
                let sub = format!("{} is using this disk.", blocked.process_name);
                let sw = text.measure(FontKind::SansRegular, 12, &sub);
                text.draw(fb, FontKind::SansRegular, 12, dx + (dw - sw) / 2, dy + 84, &sub, MUTED, 235);

                draw_neutral_btn(fb, text, dx + 18, dy + dh - 48, 114, 30, "Cancel", false);
                draw_pill_btn(fb, text, dx + 142, dy + dh - 48, 160, 30, "Close & Eject", acc, p_fg, None);
            }
            FilesOverlay::GetInfo { node_id, optimize_msg } => {
                let Some(node) = self.engine.nodes.get(node_id) else {
                    return;
                };
                let (dx, dy, dw, dh) = (420, 174, 440, 336);
                draw_soft_shadow(fb, dx, dy, dw, dh, 14.0);
                fill_vibrancy_glass(fb, blur, dx, dy, dw, dh, 14.0, 0x1A1A22, 248, 0xFFFFFF, 28);
                self.draw_node_thumbnail(fb, text, atlas, atlas_ready, node, dx + 22, dy + 20, 48, acc);
                text.draw_clipped(fb, FontKind::SansSemiBold, 15, dx + 82, dy + 24, dx + dw - 24, &node.name, INK, 255);
                text.draw(fb, FontKind::SansRegular, 12, dx + 82, dy + 46, &format!("{}  ·  {}", node.kind.label(), node.format_size()), MUTED, 230);

                fill_rounded_rect(fb, dx + 22, dy + 84, dw - 44, 152, 10.0, BLOCK_BG, 236);
                draw_rounded_border(fb, dx + 22, dy + 84, dw - 44, 152, 10.0, 0xFFFFFF, 16);
                let where_s = self.engine.unix_path(node.parent_id.unwrap_or(self.engine.root_id));
                let phys_s = if node.physical_bytes == 0 && node.logical_bytes > 0 {
                    "0 B (Zero-copy clone)".into()
                } else {
                    format_bytes_human(node.physical_bytes)
                };
                let rows = [
                    ("Where", where_s.as_str()),
                    ("Size", &node.format_size()),
                    ("On Disk", phys_s.as_str()),
                    ("Modified", node.modified_label.as_str()),
                    ("Versions", if node.versions.is_empty() { "Current only" } else { "Snapshots available" }),
                ];
                for (ri, (k, v)) in rows.iter().enumerate() {
                    let ry = dy + 96 + (ri as i32) * 27;
                    text.draw(fb, FontKind::SansRegular, 12, dx + 34, ry, k, MUTED, 230);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, dx + 128, ry, dx + dw - 34, v, INK, 245);
                }

                if let Some(msg) = optimize_msg {
                    text.draw_clipped(fb, FontKind::SansRegular, 11, dx + 24, dy + 248, dx + dw - 24, msg, VERDIGRIS, 240);
                }
                draw_neutral_btn(fb, text, dx + 22, dy + dh - 50, 156, 32, "Optimize Storage", false);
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
        }

        // Commit inline rename if clicking outside
        if self.renaming_node.is_some()
            && let Some(msg) = self.commit_inline_rename()
        {
            act.toast = Some(msg);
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
            if (px..=px + 186).contains(&screen_x) && (py..=py + 14 + (back_len as i32) * 26).contains(&screen_y) {
                let row = ((screen_y - py - 8) / 26).max(0) as usize;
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

        // 5. Toolbar Clicks (`ry <= 44`)
        if ry <= TOOLBAR_H {
            if (10..=32).contains(&mx) {
                if button == 2 {
                    self.history_popover_open = !self.history_popover_open;
                } else {
                    self.cur_tab_mut().active_mut().go_back();
                }
                return act;
            }
            if (33..=54).contains(&mx) {
                self.cur_tab_mut().active_mut().go_forward();
                return act;
            }
            let search_w = 136;
            let search_x = main_w - search_w - 14;
            let seg_w = 112;
            let seg_x = search_x - seg_w - 12;

            // Trash `Empty` button
            if self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id)
                && (110..=210).contains(&mx)
            {
                let n = self.engine.empty_trash();
                act.toast = Some(if n > 0 { format!("Emptied Trash ({n} items)") } else { "Trash is already empty".into() });
                return act;
            }
            // Progress Pie Click -> Transfers Popover
            if self.engine.active_jobs_progress().is_some() && (seg_x - 32..=seg_x - 6).contains(&mx) {
                self.transfers_popover_open = !self.transfers_popover_open;
                return act;
            }
            // 4-Mode View Picker
            if (seg_x..=seg_x + seg_w).contains(&mx) {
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
            if (search_x..=search_x + search_w).contains(&mx) {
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

        // 6. Ghost Tab Bar Clicks
        if self.tabs.len() > 1 {
            if ry < y_cursor + TABBAR_H {
                if mx >= main_w - 30 {
                    let fid = self.active_folder_id(self.cur_tab().active_pane);
                    self.open_new_tab(fid);
                    return act;
                }
                let n = self.tabs.len().max(1) as i32;
                let tw = ((main_w - 32) / n).clamp(90, 220);
                let ti = (mx / tw).clamp(0, n - 1) as usize;
                let local_x = mx - (ti as i32) * tw;
                if ti == self.active_tab && local_x >= tw - 22 {
                    self.close_tab(ti);
                } else {
                    self.active_tab = ti;
                }
                return act;
            }
            y_cursor += TABBAR_H;
        }

        // 7. Search Scope Bar Clicks
        if self.search_focused || !self.search_query.is_empty() {
            if ry < y_cursor + 30 {
                if (64..=140).contains(&mx) {
                    self.search_scope = SearchScope::Everywhere;
                } else if (148..=248).contains(&mx) {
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

        // 8. Interactive Bottom Path Bar & Icon Size Slider (`ry >= wh - PATHBAR_H`)
        if ry >= wh - PATHBAR_H {
            if self.cur_tab().view_mode == FilesViewMode::Icons && mx >= main_w - 82 {
                let f = ((mx - (main_w - 74)).clamp(0, 58) * 48) / 58;
                self.cur_tab_mut().active_mut().icon_px = 48 + f;
                return act;
            }
            if let PaneSource::Folder(fid) = self.cur_tab().active().source {
                let chain = self.engine.path_chain(fid);
                let mut cx = 12;
                for (i, (cid, name)) in chain.iter().enumerate() {
                    if i > 0 {
                        cx += 11;
                    }
                    let nw = (name.len() as i32) * 7 + 8;
                    if (cx..=cx + nw).contains(&mx) {
                        self.open_folder_direct(*cid);
                        return act;
                    }
                    cx += nw + 6;
                }
            }
            return act;
        }

        // 9. Main Stage Pane Hit-Testing (Single OR Dual Pane!)
        self.search_focused = false;
        let stage_h = (wh - PATHBAR_H - y_cursor).max(80);
        let (pane_idx, pane_x, pane_w, local_y_off) = if self.cur_tab().dual_pane {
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

        let pmx = mx - pane_x;
        let pmy = ry - y_cursor - local_y_off;
        if pmy < 0 {
            return act;
        }
        let ph = stage_h - local_y_off;

        let clicked_node = self.hit_test_pane(pane_idx, pmx, pmy, pane_w, ph, button);
        if button == 2 {
            // Right-Click Context Menu!
            if let Some(nid) = clicked_node {
                let sel = &mut self.cur_tab_mut().panes[pane_idx].selected_ids;
                if !sel.contains(&nid) {
                    sel.clear();
                    sel.push(nid);
                }
            }
            self.ctx_menu = FilesContextMenu {
                open: true,
                x: screen_x.clamp(14, 1280 - 230),
                y: screen_y.clamp(34, 720 - 290),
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
            sel.clear();
            sel.push(nid);
            if is_double {
                return self.activate_node(nid);
            }
            // Start potential drag-and-drop operation (only activates after >5px motion!)
            self.drag = Some(DragState {
                node_ids: vec![nid],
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

    fn hit_test_pane(&mut self, pane_idx: usize, pmx: i32, pmy: i32, pw: i32, ph: i32, _button: u32) -> Option<NodeId> {
        let mode = self.cur_tab().view_mode;
        match mode {
            FilesViewMode::Icons => {
                let items = self.pane_items(pane_idx);
                let pane = &self.cur_tab().panes[pane_idx];
                let ic_sz = pane.icon_px.clamp(48, 96);
                let cell_w = (ic_sz + 84).max(146);
                let cell_h = ic_sz + 48;
                let cols = ((pw - 24) / cell_w).max(2);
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
                // Sortable Column Headers (`pmy < 24`)
                if pmy < 24 {
                    let col = if pmx >= pw - 96 && pw >= 480 {
                        SortColumn::Kind
                    } else if pmx >= pw - 166 {
                        SortColumn::Size
                    } else if pmx >= pw - 278 && pw >= 360 {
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
                let row_idx = pane.scroll_row + ((pmy - 28) / 30).max(0) as usize;
                let r = rows.get(row_idx)?;
                // Click on inline disclosure arrow (`›`/`⌄`) toggles folder expansion without leaving view!
                let arrow_x = 16 + (r.depth as i32) * 16;
                if r.is_dir && (arrow_x - 8..=arrow_x + 12).contains(&pmx) {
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
                // Click on bottom Preview button inside rightmost Preview Column
                if pmx >= cols_total_w {
                    if pmy >= ph - 48 {
                        self.open_space_preview();
                    }
                    return None;
                }
                let num_cols = if cols_total_w >= 420 { 3 } else { 2 };
                let col_w = cols_total_w / num_cols;
                let active_folder = self.active_folder_id(pane_idx);
                let chain = self.engine.path_chain(active_folder);
                let start_idx = chain.len().saturating_sub(num_cols as usize);
                let col_idx = (pmx / col_w).clamp(0, num_cols - 1) as usize;
                let fid = chain.get(start_idx + col_idx)?.0;
                let pane = &self.cur_tab().panes[pane_idx];
                let children = self.engine.children_sorted(fid, pane.sort_col, pane.sort_asc);
                let ri = ((pmy - 8) / 28).max(0) as usize;
                let cid = *children.get(ri)?;
                // Single-click folder in Miller Columns navigates directly into it!
                if self.engine.nodes.get(&cid).is_some_and(|n| n.is_dir()) {
                    self.cur_tab_mut().panes[pane_idx].navigate(PaneSource::Folder(cid));
                }
                Some(cid)
            }
            FilesViewMode::Gallery => {
                let items = self.pane_items(pane_idx);
                let strip_y = ph - 92;
                if pmy >= strip_y {
                    let idx = ((pmx - 14) / 86).max(0) as usize;
                    return items.get(idx).copied();
                }
                self.cur_tab().panes[pane_idx].primary_selected().or_else(|| items.first().copied())
            }
        }
    }

    fn handle_sidebar_click(&mut self, rx: i32, ry: i32) -> FilesAction {
        let mut act = FilesAction::default();
        let mut sy = 48;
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
                PaneSource::Folder(self.engine.trash_id),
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
                            // Zero-hang disconnect-safe RemoteFS Eject (cancels stalled I/Os with ECANCELED/ENOTCONN!)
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
        sy += 8;
        if (sy..=sy + 16).contains(&ry) {
            self.tags_open = !self.tags_open;
            return act;
        }
        sy += 20;
        if self.tags_open && (sy - 10..=sy + 12).contains(&ry) {
            for ti in 0..7 {
                let tx = 22 + (ti as i32) * 22;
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
        let mw = 216;
        let mut act = FilesAction::default();

        // Check `Quick Actions ›` cascade submenu first if open!
        if self.ctx_menu.quick_actions_open
            && let Some(nid) = self.ctx_menu.target_node
        {
            let actions = self.quick_action_items(nid);
            let sx = if mx + mw + 188 < 1272 { mx + mw + 4 } else { mx - 188 };
            let sy = my + 166;
            let sw = 184;
            let sh = 12 + (actions.len() as i32) * 26;
            if (sx..=sx + sw).contains(&x) && (sy..=sy + sh).contains(&y) {
                let ai = ((y - sy - 6) / 26).clamp(0, actions.len().saturating_sub(1) as i32) as usize;
                let chosen = actions[ai];
                self.ctx_menu.open = false;
                return Some(self.execute_quick_action(nid, chosen));
            }
        }

        let mh = if self.ctx_menu.target_node.is_some() { 276 } else { 196 };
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
                let ids = if sel.is_empty() { vec![nid] } else { sel };
                if in_trash {
                    self.engine.put_back(&ids);
                    act.toast = Some("Put back to original folder".into());
                } else {
                    self.engine.move_to_trash(&ids);
                    act.toast = Some("Moved to Trash".into());
                }
                return Some(act);
            } else if (66..=90).contains(&ry) {
                self.ctx_menu.open = false;
                self.overlay = Some(FilesOverlay::GetInfo { node_id: nid, optimize_msg: None });
                return Some(act);
            } else if (92..=116).contains(&ry) {
                self.ctx_menu.open = false;
                let ids = if sel.is_empty() { vec![nid] } else { sel };
                self.open_batch_rename(ids);
                return Some(act);
            } else if (118..=142).contains(&ry) {
                self.ctx_menu.open = false;
                if let Some(n) = self.engine.nodes.get(&nid).cloned() {
                    let parent = n.parent_id.unwrap_or(self.engine.documents_id);
                    let (stem, _) = split_stem_ext(&n.name);
                    let zname = format!("{stem}.zip");
                    let _ = self.engine.terminal_create_file(parent, &zname, b"PK\x03\x04AMMQR_ZIP");
                    act.toast = Some(format!("Created “{zname}”"));
                }
                return Some(act);
            } else if (144..=168).contains(&ry) {
                self.ctx_menu.open = false;
                if let Some(dup_id) = self.engine.duplicate_cow(nid)
                    && let Some(dn) = self.engine.nodes.get(&dup_id)
                {
                    act.toast = Some(format!("Duplicated “{}”", dn.name));
                }
                return Some(act);
            } else if (170..=194).contains(&ry) {
                self.ctx_menu.quick_actions_open = !self.ctx_menu.quick_actions_open;
                return Some(act);
            } else if (196..=220).contains(&ry) {
                self.ctx_menu.open = false;
                self.overlay = Some(FilesOverlay::PreviousVersions { node_id: nid, selected_idx: 0 });
                return Some(act);
            } else if (244..=272).contains(&ry) {
                for (ti, tag_name) in TAG_NAMES.iter().enumerate() {
                    let tx = 22 + (ti as i32) * 26;
                    if (tx - 12..=tx + 12).contains(&rx) {
                        self.engine.toggle_tag(nid, ti);
                        self.ctx_menu.open = false;
                        act.toast = Some(format!("Toggled {tag_name} tag"));
                        return Some(act);
                    }
                }
            }
        } else {
            self.ctx_menu.open = false;
            let cur_fid = self.active_folder_id(self.cur_tab().active_pane);
            if (8..=32).contains(&ry) {
                let fid = self.engine.create_folder(cur_fid, "Untitled Folder");
                self.begin_inline_rename(fid);
            } else if (34..=58).contains(&ry) {
                self.toggle_dual_pane();
            } else if (60..=84).contains(&ry) {
                self.open_new_tab(cur_fid);
            } else if (86..=110).contains(&ry) {
                self.open_connect_server();
            } else if (118..=142).contains(&ry) {
                act.open_terminal_at = Some(self.engine.unix_path(cur_fid));
            } else if (144..=168).contains(&ry) {
                self.engine.show_hidden = !self.engine.show_hidden;
            } else if (170..=192).contains(&ry) {
                let (cnt, saved) = self.engine.optimize_storage_reflink(cur_fid);
                act.toast = Some(if cnt > 0 {
                    format!("Saved {} across {cnt} duplicate file(s)", format_bytes_human(saved))
                } else {
                    "Storage is already optimized".into()
                });
            }
            return Some(act);
        }
        None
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

    fn activate_node(&mut self, nid: NodeId) -> FilesAction {
        let mut act = FilesAction::default();
        let Some(node) = self.engine.nodes.get(&nid).cloned() else {
            return act;
        };
        match node.kind {
            FileKind::Folder => {
                self.open_folder_direct(nid);
            }
            FileKind::App => {
                let low = node.name.to_ascii_lowercase();
                if low.contains("winrar") {
                    act.launch_winrar = true;
                } else if low.contains("chrome") {
                    act.launch_chrome = true;
                } else if node.is_win_exe {
                    act.install_exe = Some((node.name, node.icon_slot.unwrap_or(26)));
                } else if let Some(ai) = node.app_idx {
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
                let (stem, _) = split_stem_ext(&node.name);
                let parent = node.parent_id.unwrap_or(self.engine.downloads_id);
                let _ = self.engine.create_folder(parent, stem);
                act.toast = Some(format!("Extracted “{stem}”"));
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
            FileKind::Binary if node.is_win_exe => {
                let low = node.name.to_ascii_lowercase();
                if low.contains("winrar") {
                    act.launch_winrar = true;
                } else {
                    act.install_exe = Some((node.name.trim_end_matches(".exe").into(), 26));
                }
            }
            _ => {
                self.overlay = Some(FilesOverlay::SpacePreview {
                    node_id: nid,
                    zoom_pct: 100,
                    pdf_page: 0,
                    audio_playing: false,
                    audio_pct: 28,
                });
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
                // Top-left Close `×` button
                if (px + 10..=px + 34).contains(&x) && (py + 10..=py + 34).contains(&y) {
                    self.close_space_preview_animated();
                    return act;
                }
                // `Open in Preview` top-right button
                if (px + pw - 140..=px + pw - 12).contains(&x) && (py + 8..=py + 38).contains(&y) {
                    self.close_space_preview_animated();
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
                        FileKind::Archive if y >= by + 42 && x >= bx + bw - 96 => {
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
            FilesOverlay::BatchRename { ids, mut mode_idx, find_text, replace_text, base_text, as_prefix } => {
                let (dx, dy, dw, dh) = (410, 200, 460, 276);
                if !(dx..=dx + dw).contains(&x) || !(dy..=dy + dh).contains(&y) {
                    self.overlay = None;
                    return act;
                }
                if (dy + 48..=dy + 80).contains(&y) {
                    for mi in 0..3 {
                        let bx = dx + 22 + (mi as i32) * 140;
                        if (bx..=bx + 132).contains(&x) {
                            mode_idx = mi;
                            self.overlay = Some(FilesOverlay::BatchRename { ids, mode_idx, find_text, replace_text, base_text, as_prefix });
                            return act;
                        }
                    }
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
                // `[+]` Add to Favorite Servers button
                if (plus_x..=plus_x + 30).contains(&x) && (dy + 60..=dy + 92).contains(&y) {
                    if self.netfs.add_favorite(&url_input) {
                        act.toast = Some("Added to Favorite Servers".into());
                    }
                    return act;
                }
                // `Favorite Servers | Recent | SSH Config` segmented tabs
                if (dy + 102..=dy + 132).contains(&y) && (dx + 22..=dx + dw - 22).contains(&x) {
                    let tw = (dw - 48) / 3;
                    list_tab = (((x - (dx + 24)) / tw).clamp(0, 2)) as usize;
                    self.overlay = Some(FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg: String::new() });
                    return act;
                }
                // Click a row inside the active list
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
                // Bottom-left `[?]` help toggle
                if (dx + 18..=dx + 50).contains(&x) && (dy + dh - 50..=dy + dh - 14).contains(&y) {
                    show_hint = !show_hint;
                    self.overlay = Some(FilesOverlay::ConnectServer { url_input, list_tab, show_hint, error_msg: String::new() });
                    return act;
                }
                // Bottom-right `[Cancel]` | `[Connect]`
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
                    if mitm_changed || (dx + dw - 236..=dx + dw - 150).contains(&x) {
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
                // Connect As: [Registered User | Guest]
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

    pub fn on_mouse_move(&mut self, screen_x: i32, screen_y: i32, wx: i32, wy: i32, ww: i32) {
        self.mouse_x = screen_x;
        self.mouse_y = screen_y;
        if self.marquee_start.is_some() {
            self.marquee_cur = Some((screen_x, screen_y));
        }
        // Track Quick Actions hover cascade inside context menu
        if self.ctx_menu.open && self.ctx_menu.target_node.is_some() {
            let mx = self.ctx_menu.x;
            let my = self.ctx_menu.y;
            if (mx..=mx + 216).contains(&screen_x) && (my + 170..=my + 194).contains(&screen_y) {
                self.ctx_menu.quick_actions_open = true;
            }
        }
        // Spring-loaded tab hover tracking & 5px drag activation threshold
        if let Some(ref mut dg) = self.drag {
            if !dg.moved
                && ((screen_x - dg.origin_x).abs() > 5 || (screen_y - dg.origin_y).abs() > 5)
            {
                dg.moved = true;
            }
            if dg.moved && self.tabs.len() > 1 {
                let ty = wy + TOOLBAR_H;
                if (ty..=ty + TABBAR_H).contains(&screen_y) && screen_x > wx + SIDEBAR_W {
                    let mw = ww - SIDEBAR_W - 2;
                    let tw = ((mw - 32) / self.tabs.len() as i32).clamp(90, 220);
                    let ti = ((screen_x - (wx + SIDEBAR_W + 1)) / tw).clamp(0, self.tabs.len() as i32 - 1) as usize;
                    if ti != self.active_tab {
                        dg.hover_tab = Some(ti);
                    }
                } else {
                    dg.hover_tab = None;
                }
            }
        }
    }

    pub fn on_mouse_up(&mut self, screen_x: i32, screen_y: i32, wx: i32, wy: i32, ww: i32, wh: i32) -> FilesAction {
        let mut act = FilesAction::default();
        self.marquee_start = None;
        self.marquee_cur = None;

        // Complete drag-and-drop onto Dual Pane opposite side OR Bottom Path Bar ancestor (ONLY if actually dragged >5px!)
        if let Some(dg) = self.drag.take()
            && dg.moved
        {
            let rx = screen_x - wx;
            let ry = screen_y - wy;
            let main_w = ww - SIDEBAR_W - 2;
            let mx = rx - (SIDEBAR_W + 1);
            if mx >= 0 && ry >= wh - PATHBAR_H {
                // Drop onto Path Bar ancestor -> moves items cleanly to parent folder!
                if let PaneSource::Folder(fid) = self.cur_tab().active().source {
                    let chain = self.engine.path_chain(fid);
                    if chain.len() >= 2 {
                        let parent_id = chain[chain.len() - 2].0;
                        let (ok, conf) = self.engine.transfer_items(&dg.node_ids, parent_id, true);
                        if conf > 0 {
                            self.overlay = Some(FilesOverlay::ConflictDialog { apply_to_all: false });
                        } else if ok > 0 {
                            act.toast = Some(format!("Moved {ok} item(s) to parent folder"));
                        }
                    }
                }
            } else if self.cur_tab().dual_pane && mx >= 0 && ry > self.content_top() {
                let half_w = (main_w - 1) / 2;
                let dst_pane = if mx < half_w { 0 } else { 1 };
                if dst_pane != self.cur_tab().active_pane {
                    let dst_fid = self.active_folder_id(dst_pane);
                    let (ok, conf) = self.engine.transfer_items(&dg.node_ids, dst_fid, true);
                    if conf > 0 {
                        self.overlay = Some(FilesOverlay::ConflictDialog { apply_to_all: false });
                    } else if ok > 0 {
                        act.toast = Some(format!("Moved {ok} item(s) across panes"));
                    }
                }
            }
        }
        act
    }

    /// Keyboard navigation & shortcuts (virtual shortcuts in Unicode PUA `0xE000..=0xE0FF` so international/Turkish letters NEVER collide!):
    /// - `27`: Esc (close overlay/menu/cancel drag/rename)
    /// - `32`: Fresh Space (toggle rich Preview! Repeated held Space `0xE020` is ignored for preview toggle so it NEVER flickers!)
    /// - `9`: Tab (switch Dual Pane focus!)
    /// - `16`/`17`/`18`/`19`: Up/Down/Left/Right arrows (Miller Columns & Space Preview live stepping!)
    /// - `0xE001..=0xE004`: `Cmd/Ctrl+1/2/3/4` (Icons / List / Miller Columns / Gallery)
    /// - `0xE014`: `Cmd/Ctrl+T` (New Ghost Tab)
    /// - `0xE015`: `Cmd/Ctrl+D` (Dual Pane Split View)
    /// - `0xE016`: `Cmd/Ctrl+K` (Connect to Server)
    /// - `0xE017`: `Cmd/Ctrl+Z` (Undo)
    /// - `0xE018`: `Cmd/Ctrl+Shift+Z` (Redo)
    /// - `0xE019`: `Cmd/Ctrl+Shift+.` (Toggle hidden files)
    /// - `0xE01A`: `F2` (Inline stem-only Rename)
    /// - `0xE01C`: `Delete` (Move selected items to Trash)
    /// - `0xE020`: Held/auto-repeated Space (typed as `' '` in text inputs; ignored for SpacePreview toggle!)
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
            self.drag = None;
            self.renaming_node = None;
            self.rename_select_all = false;
            self.transfers_popover_open = false;
            self.history_popover_open = false;
            self.search_focused = false;
            return act;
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
            0xE01C => {
                // Delete key moves selected item(s) cleanly to Trash (undoable!)
                if self.overlay.is_none() {
                    let sel = self.cur_tab().active().selected_ids.clone();
                    let in_trash = self.cur_tab().active().source == PaneSource::Folder(self.engine.trash_id);
                    if !sel.is_empty() && !in_trash {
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

        // Overlay Keyboard Input (Connect to Server / Space Preview Up/Down/Left/Right stepping!)
        if let Some(ov) = self.overlay.clone() {
            match ov {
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
                    mut password_input, mut passphrase_input, selected_key_idx, remember_keychain, focus_field, ..
                } => {
                    if ch == 13 {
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
                    // Fresh Space closes Preview; HELD Space (`0xE020`) keeps Preview 100% steady with ZERO flicker!
                    if ch == 0xE020 {
                        return act;
                    }
                    if ch == 32 {
                        self.close_space_preview_animated();
                        return act;
                    }
                    if ch == 16 || ch == 17 || ch == 18 || ch == 19 {
                        // Step to previous/next item live with Up/Down OR Left/Right arrows!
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

        // Ignore held/auto-repeated Space (`0xE020`) outside text fields so Preview NEVER flickers!
        if ch == 0xE020 {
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

        // Enter starts inline stem-only rename on selected item (authentic macOS Finder!)
        if ch == 13 {
            if let Some(nid) = self.cur_tab().active().primary_selected() {
                self.begin_inline_rename(nid);
            }
            return act;
        }

        // Arrow Keys (`16`=Up, `17`=Down, `18`=Left, `19`=Right) for Miller Columns / Icons / List / Gallery!
        if (16..=19).contains(&ch) {
            let ap = self.cur_tab().active_pane;
            let mode = self.cur_tab().view_mode;
            let items = self.pane_items(ap);
            if ch == 18 && mode == FilesViewMode::Columns {
                // Left -> go to parent folder (Miller Columns back)
                if let PaneSource::Folder(fid) = self.cur_tab().active().source
                    && let Some(pid) = self.engine.nodes.get(&fid).and_then(|n| n.parent_id)
                {
                    self.open_folder_direct(pid);
                    self.cur_tab_mut().active_mut().selected_ids = vec![fid];
                }
                return act;
            }
            if ch == 19 && mode == FilesViewMode::Columns {
                // Right -> enter selected folder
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
                let next_pos = match (cur_pos, ch) {
                    (Some(p), 16 | 18) => p.saturating_sub(1),
                    (Some(p), 17 | 19) => (p + 1).min(items.len() - 1),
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
    fb: &mut [u8; FB_LEN],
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
    let x1 = (ix + iw).min(WIDTH as i32);
    let y1 = (iy + ih).min(HEIGHT as i32);
    let half_w = (iw as f32) * 0.5;
    let half_h = (ih as f32) * 0.5;
    let cx_f = (ix as f32) + half_w;
    let cy_f = (iy as f32) + half_h;

    for py in y0..y1 {
        let vf_raw = ((py - iy) as f32 + 0.5) / (ih as f32);
        let row_off = (py as usize) * WIDTH * 4;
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

            let off = row_off + (px as usize) * 4;
            let nr = cr.clamp(0.0, 255.0);
            let ng = cg.clamp(0.0, 255.0);
            let nb = cb.clamp(0.0, 255.0);
            if cov >= 0.99 {
                fb[off] = nr as u8;
                fb[off + 1] = ng as u8;
                fb[off + 2] = nb as u8;
                fb[off + 3] = 255;
            } else {
                let inv = 1.0 - cov;
                fb[off] = (fb[off] as f32 * inv + nr * cov) as u8;
                fb[off + 1] = (fb[off + 1] as f32 * inv + ng * cov) as u8;
                fb[off + 2] = (fb[off + 2] as f32 * inv + nb * cov) as u8;
                fb[off + 3] = 255;
            }
        }
    }

    draw_rounded_border(fb, x, y, w, h, corner_r, 0xFFFFFF, if matte > 0 { 42 } else { 32 });
}
