// SPDX-License-Identifier: GPL-3.0-only

//! Unified `~/Desktop` & `Files -> Desktop` Workspace Engine for Ammqr OS.
//!
//! Single source of truth synced live between the Desktop wallpaper canvas, `Files -> Desktop`,
//! `Bottles Program Scanner` shortcuts, and the persistent `Dock` pin shelf.
//! Zero filename whitelists: Windows executable shortcuts are identified strictly by binary
//! magic bytes (`MZ+PE` / `CFB MSI`) or registered Bottle `installed_win_path` metadata, and
//! preserve their real extracted `.rsrc` RGBA icons.


use ammqr_core::files_engine::{FileKind, FilesEngine, SortColumn};
use ammqr_core::pe_loader::identify_binary;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesktopItemKind {
    Folder {
        silver: bool,
    },
    WinExe {
        exe_cmd: String,
        engine_hint: String,
    },
    AqpApp {
        icon_slot: usize,
        app_idx: Option<usize>,
        pkg_cmd: String,
    },
    ImageFile {
        accent: u32,
        rot_deg: u16,
    },
    DocFile {
        accent: u32,
    },
}

impl DesktopItemKind {
    pub fn sort_rank(&self) -> u8 {
        match self {
            Self::Folder { .. } => 0,
            Self::WinExe { .. } => 1,
            Self::AqpApp { .. } => 2,
            Self::ImageFile { .. } => 3,
            Self::DocFile { .. } => 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DesktopIcon {
    pub id: u32,
    pub fs_node_id: Option<u32>,
    pub name: String,
    pub kind: DesktopItemKind,
    pub icon_rgba: Option<(u32, u32, Vec<u8>)>,
    pub installed_win_path: Option<String>,
    pub bottle_slug: Option<String>,
    pub x: f32,
    pub y: f32,
    pub target_x: f32,
    target_y_val: f32,
    pub target_y: f32,
    pub scale_anim: f32,
    pub selected: bool,
    pub created_order: u32,
    pub preview: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopIconSize {
    Small,
    Medium,
    Large,
}

impl DesktopIconSize {
    pub fn icon_px(self) -> f32 {
        match self {
            Self::Small => 40.0,
            Self::Medium => 52.0,
            Self::Large => 64.0,
        }
    }

    pub fn cell_dims(self) -> (i32, i32) {
        match self {
            Self::Small => (88, 86),
            Self::Medium => (104, 102),
            Self::Large => (120, 116),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesktopSortMode {
    Name,
    Kind,
    DateAdded,
}

impl DesktopSortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Kind => "Kind",
            Self::DateAdded => "Date",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Kind,
            Self::Kind => Self::DateAdded,
            Self::DateAdded => Self::Name,
        }
    }
}

#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct DockPinnedShortcut {
    pub name: String,
    pub icon_slot: usize,
    pub is_win_exe: bool,
    pub app_idx: Option<usize>,
    pub launch_cmd: String,
    pub fs_node_id: Option<u32>,
    pub installed_win_path: Option<String>,
    pub bottle_slug: Option<String>,
    pub icon_rgba: Option<(u32, u32, Vec<u8>)>,
}

pub struct DesktopWorkspace {
    pub items: Vec<DesktopIcon>,
    pub next_id: u32,
    pub icon_size: DesktopIconSize,
    pub anim_icon_px: f32,
    pub auto_arrange: bool,
    pub show_icons: bool,
    pub sort_mode: DesktopSortMode,
    pub pinned_dock: Vec<DockPinnedShortcut>,
}

const GRID_ORIGIN_X: i32 = 22;
const GRID_ORIGIN_Y: i32 = 46;
const GRID_MAX_Y: i32 = 590;

impl DesktopWorkspace {
    pub fn new_empty() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
            icon_size: DesktopIconSize::Medium,
            anim_icon_px: DesktopIconSize::Medium.icon_px(),
            auto_arrange: true,
            show_icons: true,
            sort_mode: DesktopSortMode::Kind,
            pinned_dock: Vec::new(),
        }
    }

    #[allow(dead_code)]
    pub fn new_seeded() -> Self {
        let mut ws = Self::new_empty();

        ws.push_seed(
            "Projects",
            DesktopItemKind::Folder { silver: false },
            "Project folders and workspace files.",
        );
        ws.push_seed(
            "Games",
            DesktopItemKind::Folder { silver: true },
            "Installed games and saved settings.",
        );
        ws.push_seed(
            "Design Notes.md",
            DesktopItemKind::DocFile { accent: 0x0A84FF },
            "Design Principles\n\nGood software feels quiet. Every control earns its place on screen, and complex tools stay out of sight until needed.",
        );
        ws.push_seed(
            "Sunset-Preview.png",
            DesktopItemKind::ImageFile {
                accent: 0xFF6B4A,
                rot_deg: 0,
            },
            "2560 × 1440 PNG image on Desktop.",
        );

        ws.layout_grid(true);
        ws
    }

    fn push_seed(&mut self, name: &str, kind: DesktopItemKind, preview: &str) {
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(DesktopIcon {
            id,
            fs_node_id: None,
            name: name.into(),
            kind,
            icon_rgba: None,
            installed_win_path: None,
            bottle_slug: None,
            x: GRID_ORIGIN_X as f32,
            y: GRID_ORIGIN_Y as f32,
            target_x: GRID_ORIGIN_X as f32,
            target_y_val: GRID_ORIGIN_Y as f32,
            target_y: GRID_ORIGIN_Y as f32,
            scale_anim: 1.0,
            selected: false,
            created_order: id,
            preview: preview.into(),
        });
    }

    fn desktop_kind_for_node(node: &ammqr_core::files_engine::FileNode) -> DesktopItemKind {
        let is_real_win_prog = node.installed_win_path.is_some()
            || node.is_win_exe
            || identify_binary(&node.content).is_windows_program();

        if node.kind == FileKind::Folder {
            return DesktopItemKind::Folder {
                silver: node.name.eq_ignore_ascii_case("Games"),
            };
        }
        if is_real_win_prog {
            let exe_cmd = node
                .installed_win_path
                .clone()
                .unwrap_or_else(|| node.name.clone());
            return DesktopItemKind::WinExe {
                exe_cmd,
                engine_hint: String::from("Windows application"),
            };
        }

        match node.kind {
            FileKind::Folder => DesktopItemKind::Folder { silver: false },
            FileKind::App => DesktopItemKind::AqpApp {
                icon_slot: node.icon_slot.unwrap_or(19),
                app_idx: node.app_idx,
                pkg_cmd: node.name.clone(),
            },
            FileKind::Image => DesktopItemKind::ImageFile {
                accent: node.image_accent,
                rot_deg: node.image_rotation_deg,
            },
            FileKind::Pdf => DesktopItemKind::DocFile { accent: 0xFF453A },
            FileKind::Code => DesktopItemKind::DocFile { accent: 0x30D158 },
            FileKind::Archive => DesktopItemKind::DocFile { accent: 0xFF9F0A },
            FileKind::Audio => DesktopItemKind::DocFile { accent: 0xBF5AF2 },
            FileKind::DiskImage => DesktopItemKind::DocFile { accent: 0x64D2FF },
            FileKind::Document | FileKind::Font | FileKind::Binary => {
                DesktopItemKind::DocFile { accent: 0x0A84FF }
            }
        }
    }

    /// Synchronizes Desktop wallpaper icons 1-to-1 with `FilesEngine::desktop_id` while
    /// preserving dragged icon coordinates, selection state, real `.rsrc` RGBA icons, and stable IDs.
    pub fn sync_from_files_engine(
        &mut self,
        engine: &FilesEngine,
        instant: bool,
        new_at: Option<(u32, i32, i32)>,
    ) {
        let child_ids = engine.children_sorted(engine.desktop_id, SortColumn::Name, true);
        let mut changed = false;

        let before_len = self.items.len();
        self.items
            .retain(|it| it.fs_node_id.is_none_or(|nid| child_ids.contains(&nid)));
        if self.items.len() != before_len {
            changed = true;
        }

        for nid in child_ids {
            let Some(node) = engine.nodes.get(&nid) else {
                continue;
            };
            let kind = Self::desktop_kind_for_node(node);
            let preview = if node.kind == FileKind::Folder {
                let c = engine.children_sorted(nid, SortColumn::Name, true).len();
                if c == 0 {
                    "Empty folder.".to_string()
                } else {
                    format!("{c} items inside.")
                }
            } else if let Some(ref wp) = node.installed_win_path {
                format!("Bottle program · {wp}")
            } else if matches!(kind, DesktopItemKind::WinExe { .. }) {
                format!(
                    "Windows binary · {}",
                    ammqr_core::files_engine::format_bytes_human(node.logical_bytes)
                )
            } else if node.kind == FileKind::Image {
                format!(
                    "Image · {}",
                    ammqr_core::files_engine::format_bytes_human(node.logical_bytes)
                )
            } else {
                let txt = node.content_text();
                if txt.is_empty() {
                    format!(
                        "{} · {}",
                        node.kind.label(),
                        ammqr_core::files_engine::format_bytes_human(node.logical_bytes)
                    )
                } else {
                    txt
                }
            };

            if let Some(existing) = self.items.iter_mut().find(|it| it.fs_node_id == Some(nid)) {
                existing.name = node.name.clone();
                existing.kind = kind;
                existing.icon_rgba = node.icon_rgba.clone();
                existing.installed_win_path = node.installed_win_path.clone();
                existing.bottle_slug = node.bottle_slug.clone();
                existing.preview = preview;
            } else {
                let id = self.next_id;
                self.next_id += 1;
                let custom_pos = new_at.and_then(|(target_nid, ax, ay)| {
                    if target_nid == nid {
                        Some((ax, ay))
                    } else {
                        None
                    }
                });
                let (tx, ty) = if !self.auto_arrange
                    && let Some((ax, ay)) = custom_pos
                {
                    let (cw, ch) = self.icon_size.cell_dims();
                    (
                        (ax - cw / 2).clamp(16, crate::gfx::view_w() as i32 - cw - 8) as f32,
                        (ay - ch / 2).clamp(38, GRID_MAX_Y - 64) as f32,
                    )
                } else {
                    self.grid_slot_pos(self.items.len())
                };
                self.items.push(DesktopIcon {
                    id,
                    fs_node_id: Some(nid),
                    name: node.name.clone(),
                    kind,
                    icon_rgba: node.icon_rgba.clone(),
                    installed_win_path: node.installed_win_path.clone(),
                    bottle_slug: node.bottle_slug.clone(),
                    x: tx,
                    y: ty,
                    target_x: tx,
                    target_y_val: ty,
                    target_y: ty,
                    scale_anim: if instant { 1.0 } else { 0.96 },
                    selected: false,
                    created_order: id,
                    preview,
                });
                if !self.auto_arrange && !instant {
                    self.snap_icon_to_grid(id);
                }
                changed = true;
            }
        }

        if instant {
            self.sort_and_arrange(self.sort_mode);
            self.layout_grid(true);
        } else if changed && self.auto_arrange {
            self.layout_grid(false);
        }
    }

    pub fn icon_id_for_fs_node(&self, fs_node_id: u32) -> Option<u32> {
        self.items
            .iter()
            .find(|it| it.fs_node_id == Some(fs_node_id))
            .map(|it| it.id)
    }

    pub fn selected_ids(&self) -> Vec<u32> {
        self.items
            .iter()
            .filter(|it| it.selected)
            .map(|it| it.id)
            .collect()
    }

    pub fn selected_fs_node_ids(&self) -> Vec<u32> {
        self.items
            .iter()
            .filter(|it| it.selected)
            .filter_map(|it| it.fs_node_id)
            .collect()
    }

    pub fn move_selection(&mut self, delta: i32) -> Option<u32> {
        if self.items.is_empty() {
            return None;
        }
        let cur_idx = self.items.iter().position(|it| it.selected);
        let next_idx = match cur_idx {
            Some(i) => ((i as i32 + delta).clamp(0, self.items.len() as i32 - 1)) as usize,
            None => 0,
        };
        let target_id = self.items[next_idx].id;
        self.select_only(Some(target_id));
        Some(target_id)
    }

    fn rows_per_col(&self) -> usize {
        let (_, ch) = self.icon_size.cell_dims();
        ((GRID_MAX_Y - GRID_ORIGIN_Y) / ch).max(1) as usize
    }

    fn grid_slot_pos(&self, slot_idx: usize) -> (f32, f32) {
        let (cw, ch) = self.icon_size.cell_dims();
        let rows = self.rows_per_col();
        let col = slot_idx / rows;
        let row = slot_idx % rows;
        let x = (GRID_ORIGIN_X + (col as i32) * cw).clamp(16, crate::gfx::view_w() as i32 - cw - 8);
        let y = (GRID_ORIGIN_Y + (row as i32) * ch).clamp(38, GRID_MAX_Y - 64);
        (x as f32, y as f32)
    }

    pub fn layout_grid(&mut self, instant: bool) {
        let count = self.items.len();
        for idx in 0..count {
            let (tx, ty) = self.grid_slot_pos(idx);
            self.items[idx].target_x = tx;
            self.items[idx].target_y_val = ty;
            self.items[idx].target_y = ty;
            if instant {
                self.items[idx].x = tx;
                self.items[idx].y = ty;
            }
        }
    }

    pub fn sort_and_arrange(&mut self, mode: DesktopSortMode) {
        self.sort_mode = mode;
        match mode {
            DesktopSortMode::Name => {
                self.items.sort_by_key(|a| a.name.to_ascii_lowercase());
            }
            DesktopSortMode::Kind => {
                self.items.sort_by(|a, b| {
                    a.kind
                        .sort_rank()
                        .cmp(&b.kind.sort_rank())
                        .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                });
            }
            DesktopSortMode::DateAdded => {
                self.items.sort_by_key(|a| a.created_order);
            }
        }
        self.layout_grid(false);
    }

    pub fn set_icon_size(&mut self, sz: DesktopIconSize) {
        self.icon_size = sz;
        if self.auto_arrange {
            self.layout_grid(false);
        } else {
            let ids: Vec<u32> = self.items.iter().map(|i| i.id).collect();
            for id in ids {
                self.snap_icon_to_grid(id);
            }
        }
    }

    pub fn snap_icon_to_grid(&mut self, id: u32) {
        let Some(pos) = self.items.iter().position(|it| it.id == id) else {
            return;
        };
        let (cw, ch) = self.icon_size.cell_dims();
        let cur_x = self.items[pos].x;
        let cur_y = self.items[pos].y;
        let max_col = ((crate::gfx::view_w() as i32 - GRID_ORIGIN_X - 8) / cw - 1).max(0);
        let col = (((cur_x - GRID_ORIGIN_X as f32) / cw as f32).round() as i32).clamp(0, max_col);
        let rows = self.rows_per_col() as i32;
        let row = (((cur_y - GRID_ORIGIN_Y as f32) / ch as f32).round() as i32).clamp(0, rows - 1);

        let mut best_tx = (GRID_ORIGIN_X + col * cw) as f32;
        let mut best_ty = (GRID_ORIGIN_Y + row * ch) as f32;

        let occupied = |tx: f32, ty: f32, items: &[DesktopIcon]| {
            items.iter().any(|o| {
                o.id != id && (o.target_x - tx).abs() < 24.0 && (o.target_y - ty).abs() < 24.0
            })
        };
        if occupied(best_tx, best_ty, &self.items) {
            for slot in 0..48usize {
                let (cx, cy) = self.grid_slot_pos(slot);
                if !occupied(cx, cy, &self.items) {
                    best_tx = cx;
                    best_ty = cy;
                    break;
                }
            }
        }
        let clamped_ty = best_ty.clamp(42.0, (crate::gfx::view_h() as i32 - 96 - ch).max(42) as f32);
        self.items[pos].target_x = best_tx.clamp(16.0, (crate::gfx::view_w() as i32 - cw - 8) as f32);
        self.items[pos].target_y_val = clamped_ty;
        self.items[pos].target_y = clamped_ty;
    }

    fn next_unique_name(&self, base: &str, ext: &str) -> String {
        let first = format!("{base}{ext}");
        if !self
            .items
            .iter()
            .any(|it| it.name.eq_ignore_ascii_case(&first))
        {
            return first;
        }
        for n in 2..=99 {
            let cand = format!("{base} {n}{ext}");
            if !self
                .items
                .iter()
                .any(|it| it.name.eq_ignore_ascii_case(&cand))
            {
                return cand;
            }
        }
        format!("{base}-{}{ext}", self.next_id)
    }

    fn place_new_item(
        &mut self,
        name: String,
        kind: DesktopItemKind,
        preview: String,
        at: Option<(i32, i32)>,
    ) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let (tx, ty) = if !self.auto_arrange
            && let Some((ax, ay)) = at
        {
            let (cw, ch) = self.icon_size.cell_dims();
            (
                (ax - cw / 2).clamp(16, crate::gfx::view_w() as i32 - cw - 8) as f32,
                (ay - ch / 2).clamp(38, GRID_MAX_Y - 64) as f32,
            )
        } else {
            self.grid_slot_pos(self.items.len())
        };
        for it in &mut self.items {
            it.selected = false;
        }
        self.items.push(DesktopIcon {
            id,
            fs_node_id: None,
            name,
            kind,
            icon_rgba: None,
            installed_win_path: None,
            bottle_slug: None,
            x: tx,
            y: ty,
            target_x: tx,
            target_y_val: ty,
            target_y: ty,
            scale_anim: 0.96,
            selected: true,
            created_order: id,
            preview,
        });
        if self.auto_arrange {
            self.layout_grid(false);
        } else {
            self.snap_icon_to_grid(id);
        }
        id
    }

    pub fn add_folder(&mut self, at: Option<(i32, i32)>) -> u32 {
        let name = self.next_unique_name("New Folder", "");
        self.place_new_item(
            name,
            DesktopItemKind::Folder { silver: false },
            "Empty folder.".to_string(),
            at,
        )
    }

    #[allow(dead_code)]
    pub fn add_doc_file(&mut self, at: Option<(i32, i32)>) -> u32 {
        let name = self.next_unique_name("Document", ".md");
        self.place_new_item(
            name,
            DesktopItemKind::DocFile { accent: 0x0A84FF },
            "Untitled document.".to_string(),
            at,
        )
    }

    pub fn add_or_focus_shortcut(&mut self, name: &str, kind: DesktopItemKind, preview: &str) -> u32 {
        if let Some(existing) = self
            .items
            .iter_mut()
            .find(|it| it.name.eq_ignore_ascii_case(name))
        {
            existing.scale_anim = 0.72;
            existing.selected = true;
            return existing.id;
        }
        self.place_new_item(name.into(), kind, preview.into(), None)
    }

    pub fn duplicate_icon(&mut self, id: u32) -> Option<u32> {
        let orig = self.items.iter().find(|it| it.id == id)?.clone();
        let (base, ext) = match orig.name.rsplit_once('.') {
            Some((b, e)) if !matches!(orig.kind, DesktopItemKind::Folder { .. }) => {
                (b, format!(".{e}"))
            }
            _ => (orig.name.as_str(), String::new()),
        };
        let new_name = self.next_unique_name(&format!("{base} Copy"), &ext);
        let new_id = self.place_new_item(new_name, orig.kind, orig.preview, None);
        if let Some(it) = self.items.iter_mut().find(|i| i.id == new_id) {
            it.icon_rgba = orig.icon_rgba;
            it.installed_win_path = orig.installed_win_path;
            it.bottle_slug = orig.bottle_slug;
        }
        Some(new_id)
    }

    pub fn remove_icon(&mut self, id: u32) -> Option<String> {
        let pos = self.items.iter().position(|it| it.id == id)?;
        let removed = self.items.remove(pos);
        if self.auto_arrange {
            self.layout_grid(false);
        }
        Some(removed.name)
    }

    pub fn pin_to_dock(&mut self, shortcut: DockPinnedShortcut) -> bool {
        if self
            .pinned_dock
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(&shortcut.name))
        {
            return false;
        }
        if self.pinned_dock.len() >= 4 {
            self.pinned_dock.remove(0);
        }
        self.pinned_dock.push(shortcut);
        true
    }

    pub fn unpin_from_dock(&mut self, name: &str) -> bool {
        let before = self.pinned_dock.len();
        self.pinned_dock
            .retain(|p| !p.name.eq_ignore_ascii_case(name));
        self.pinned_dock.len() < before
    }

    pub fn is_pinned_on_dock(&self, name: &str) -> bool {
        self.pinned_dock
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(name))
    }

    pub fn hit_test(&self, x: i32, y: i32) -> Option<u32> {
        if !self.show_icons {
            return None;
        }
        let (cw, ch) = self.icon_size.cell_dims();
        for it in self.items.iter().rev() {
            let ix = it.x.round() as i32;
            let iy = it.y.round() as i32;
            if (ix..=ix + cw - 8).contains(&x) && (iy..=iy + ch - 6).contains(&y) {
                return Some(it.id);
            }
        }
        None
    }

    pub fn select_only(&mut self, id: Option<u32>) {
        for it in &mut self.items {
            it.selected = id == Some(it.id);
        }
    }

    pub fn select_in_rect(&mut self, rx0: i32, ry0: i32, rx1: i32, ry1: i32) {
        let min_x = rx0.min(rx1) as f32;
        let max_x = rx0.max(rx1) as f32;
        let min_y = ry0.min(ry1) as f32;
        let max_y = ry0.max(ry1) as f32;
        let (cw, ch) = self.icon_size.cell_dims();
        for it in &mut self.items {
            let cx = it.x + (cw as f32) * 0.45;
            let cy = it.y + (ch as f32) * 0.45;
            it.selected = cx >= min_x && cx <= max_x && cy >= min_y && cy <= max_y;
        }
    }

    pub fn tick(&mut self, dt_ms: u32) {
        let dt = (dt_ms.clamp(1, 33) as f32) / 1000.0;
        let ease = (dt * 15.0).min(1.0);
        let target_px = self.icon_size.icon_px();
        self.anim_icon_px += (target_px - self.anim_icon_px) * ease;
        for it in &mut self.items {
            let _ = it.target_y_val;
            it.x += (it.target_x - it.x) * ease;
            it.y += (it.target_y - it.y) * ease;
            if (it.target_x - it.x).abs() < 0.3 {
                it.x = it.target_x;
            }
            if (it.target_y - it.y).abs() < 0.3 {
                it.y = it.target_y;
            }
            it.scale_anim += (1.0 - it.scale_anim) * (dt * 14.0).min(1.0);
            if (1.0 - it.scale_anim).abs() < 0.01 {
                it.scale_anim = 1.0;
            }
        }
    }
}
