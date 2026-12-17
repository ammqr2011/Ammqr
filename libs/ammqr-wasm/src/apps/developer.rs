// SPDX-License-Identifier: GPL-3.0-only

//! Developer Applications (Native Tri-Mode `Day` / `Night` / `Midnight` `&ThemePalette`):
//! - `Code`: Clean editor with vibrancy sidebar, bottom-rounded canvas, scrolling, caret & `Git` tab
//! - `Tables`: Interactive SQL table viewer with highlighted preset tabs, caret & scrolling
//! - `Binary Inspector` (`HexLab`) & `HTTP Client` (`ApiBench`)

use ammqr_core::apps_core::{HexDecoder, MiniSqlEngine, SqlResult, SyntaxHighlighter, TokenKind};
use ammqr_core::http::build_http_get;
use ammqr_core::tls13::Tls13Client;

use crate::app_registry::AppId;
use crate::gfx::{ICON_ATLAS_LEN, draw_aa_line, draw_rounded_border, fill_aa_circle, fill_bottom_rounded_rect, fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass_left_rounded};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{
    accent_fg, draw_app_header_themed, draw_neutral_btn_themed, draw_pill_btn,
    draw_tab_pills_themed,
};

fn is_printable_unicode(c: u32) -> bool {
    (0x20..=0x7E).contains(&c) || (c >= 0xA0 && !(0xE000..=0xF8FF).contains(&c))
}

#[derive(Clone, Debug)]
pub struct CodeDocument {
    pub name: String,
    pub content: String,
    pub fs_node_id: Option<u32>,
    pub remote_mount_id: Option<u32>,
    pub remote_host: Option<String>,
    pub remote_path: Option<String>,
    pub dirty: bool,
    pub cursor_byte: usize,
    pub undo_stack: Vec<(String, usize)>,
    pub redo_stack: Vec<(String, usize)>,
    pub select_all: bool,
}

impl CodeDocument {
    pub fn clamp_cursor(&mut self) {
        let mut c = self.cursor_byte.min(self.content.len());
        while c > 0 && !self.content.is_char_boundary(c) {
            c -= 1;
        }
        self.cursor_byte = c;
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= 48 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push((self.content.clone(), self.cursor_byte));
        self.redo_stack.clear();
    }

    fn cursor_line_col(&self) -> (usize, usize) {
        let c = self.cursor_byte.min(self.content.len());
        let before = &self.content[..c];
        let line = before.bytes().filter(|&b| b == b'\n').count();
        let line_start = before.rfind('\n').map(|p| p + 1).unwrap_or(0);
        let col = before[line_start..].chars().count();
        (line, col)
    }

    fn set_cursor_line_col(&mut self, target_line: usize, target_col: usize) {
        let mut cur_line = 0usize;
        let mut line_start = 0usize;
        for (idx, ch) in self.content.char_indices() {
            if cur_line == target_line {
                line_start = idx;
                break;
            }
            if ch == '\n' {
                cur_line += 1;
                line_start = idx + 1;
            }
        }
        if cur_line < target_line {
            self.cursor_byte = self.content.len();
            return;
        }
        let line_end = self.content[line_start..]
            .find('\n')
            .map(|r| line_start + r)
            .unwrap_or(self.content.len());
        let mut byte_pos = line_start;
        for (ci, (off, _)) in self.content[line_start..line_end].char_indices().enumerate() {
            if ci == target_col {
                byte_pos = line_start + off;
                self.cursor_byte = byte_pos;
                return;
            }
            byte_pos = line_start + off;
        }
        let _ = byte_pos;
        self.cursor_byte = line_end;
    }
}

pub struct DeveloperState {
    // Code (Editor + Integrated Source Control + Remote SFTP Atomic Save)
    pub code_tab: usize, // 0 = Files, 1 = Git
    pub forge_files: Vec<CodeDocument>,
    pub active_file: usize,
    pub active_commit: usize,
    pub code_scroll: usize,
    pub code_sidebar_scroll: usize,
    pub find_open: bool,
    pub find_query: String,
    pub replace_open: bool,
    pub replace_query: String,
    pub replace_focus: bool,
    pub next_untitled_seq: u32,
    // Internal Inspector States
    pub hex_kind: usize,
    pub hex_scroll: usize,
    pub api_preset: usize,
    pub api_method_post: bool,
    pub api_sent_count: u32,
    pub api_last_wire_bytes: usize,
    // Tables
    pub sql_engine: MiniSqlEngine,
    pub sql_query: String,
    pub sql_res: SqlResult,
    pub sql_preset: Option<usize>,
    pub sql_scroll: usize,
}

impl DeveloperState {
    pub fn new() -> Self {
        let sql_engine = MiniSqlEngine::new();
        let init_q = "SELECT * FROM packages WHERE source=apt".to_string();
        let sql_res = sql_engine.execute(&init_q);
        let init_aq = String::from("// Ammqr Native Source (.aq) — click Run to compile via AQC!\nfn main() {\n    let answer = 21 + 21;\n    return answer;\n}\n");
        let init_rs = String::from("use std::time::Duration;\n\npub fn main() {\n    let app = \"Ammqr Studio\";\n    let frame_ms = Duration::from_millis(16);\n    println!(\"{app} ready ({frame_ms:?})\");\n}\n");
        let init_js = String::from("// Runs live in AtlasJsV2!\nconst nums = [2, 4, 6, 8];\nconst total = nums.map(x => x * 2).join(', ');\nconsole.log('Doubled:', total);\ntotal\n");
        let init_toml = String::from("[package]\nname = \"studio-app\"\nversion = \"1.0.0\"\nedition = \"2024\"\n\n[profile.release]\nlto = \"thin\"\nstrip = \"symbols\"\n");
        let init_json = String::from("{\n  \"name\": \"Ammqr Studio\",\n  \"version\": \"1.0.0\",\n  \"theme\": \"tri-mode\",\n  \"autosave\": true\n}\n");
        Self {
            code_tab: 0,
            forge_files: vec![
                CodeDocument {
                    name: "hello.aq".into(),
                    cursor_byte: init_aq.len(),
                    content: init_aq,
                    fs_node_id: None,
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                    undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
                },
                CodeDocument {
                    name: "main.rs".into(),
                    cursor_byte: init_rs.len(),
                    content: init_rs,
                    fs_node_id: None,
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                    undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
                },
                CodeDocument {
                    name: "demo.js".into(),
                    cursor_byte: init_js.len(),
                    content: init_js,
                    fs_node_id: None,
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                    undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
                },
                CodeDocument {
                    name: "Cargo.toml".into(),
                    cursor_byte: init_toml.len(),
                    content: init_toml,
                    fs_node_id: None,
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                    undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
                },
                CodeDocument {
                    name: "config.json".into(),
                    cursor_byte: init_json.len(),
                    content: init_json,
                    fs_node_id: None,
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                    undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
                },
            ],
            active_file: 0,
            active_commit: 0,
            code_scroll: 0,
            code_sidebar_scroll: 0,
            find_open: false,
            find_query: String::new(),
            replace_open: false,
            replace_query: String::new(),
            replace_focus: false,
            next_untitled_seq: 1,
            hex_kind: 0,
            hex_scroll: 0,
            api_preset: 0,
            api_method_post: false,
            api_sent_count: 1,
            api_last_wire_bytes: 184,
            sql_engine,
            sql_query: init_q,
            sql_res,
            sql_preset: Some(0),
            sql_scroll: 0,
        }
    }

    pub fn open_local_file(&mut self, name: String, content: String) {
        self.open_vfs_file(None, name, content);
    }

    pub fn open_vfs_file(&mut self, fs_node_id: Option<u32>, name: String, content: String) {
        self.code_tab = 0;
        self.code_scroll = 0;
        let len = content.len();
        if let Some(pos) = self.forge_files.iter().position(|d| {
            d.remote_mount_id.is_none()
                && ((fs_node_id.is_some() && d.fs_node_id == fs_node_id) || d.name == name)
        }) {
            self.forge_files[pos].content = content;
            self.forge_files[pos].fs_node_id = fs_node_id.or(self.forge_files[pos].fs_node_id);
            self.forge_files[pos].cursor_byte = len;
            self.forge_files[pos].dirty = false;
            self.active_file = pos;
            return;
        }
        self.forge_files.push(CodeDocument {
            name,
            content,
            fs_node_id,
            remote_mount_id: None,
            remote_host: None,
            remote_path: None,
            dirty: false,
            cursor_byte: len,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
        });
        self.active_file = self.forge_files.len() - 1;
    }

    pub fn new_untitled_file(&mut self) {
        let name = format!("untitled_{}.aq", self.next_untitled_seq);
        self.next_untitled_seq = self.next_untitled_seq.saturating_add(1);
        let body = String::from("// New Ammqr script\nfn main() {\n    return 0;\n}\n");
        let len = body.len();
        self.forge_files.push(CodeDocument {
            name,
            content: body,
            fs_node_id: None,
            remote_mount_id: None,
            remote_host: None,
            remote_path: None,
            dirty: true,
            cursor_byte: len,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
        });
        self.code_tab = 0;
        self.active_file = self.forge_files.len() - 1;
        self.code_scroll = 0;
    }

    pub fn open_remote_file(
        &mut self,
        mount_id: u32,
        host: String,
        remote_path: String,
        name: String,
        content: String,
    ) {
        self.code_tab = 0;
        self.code_scroll = 0;
        let len = content.len();
        if let Some(pos) = self
            .forge_files
            .iter()
            .position(|d| d.remote_mount_id == Some(mount_id) && d.remote_path.as_deref() == Some(remote_path.as_str()))
        {
            self.forge_files[pos].content = content;
            self.forge_files[pos].cursor_byte = len;
            self.forge_files[pos].dirty = false;
            self.active_file = pos;
            return;
        }
        self.forge_files.push(CodeDocument {
            name,
            content,
            fs_node_id: None,
            remote_mount_id: Some(mount_id),
            remote_host: Some(host),
            remote_path: Some(remote_path),
            dirty: false,
            cursor_byte: len,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            select_all: false,
        });
        self.active_file = self.forge_files.len() - 1;
    }

    pub fn should_show_save(&self) -> bool {
        self.code_tab == 0
            && self
                .forge_files
                .get(self.active_file)
                .is_some_and(|d| d.dirty || d.remote_mount_id.is_some())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_forge_ide(
        &self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tick_ms: u64,
        tab_override: Option<usize>,
    ) {
        let active_tab = tab_override.unwrap_or(self.code_tab);
        let p_fg = accent_fg(pal.accent);
        let sb_w = 204;

        // Full-Height Single-Pass Vibrancy Left Sidebar (exact window radius on left corners!)
        fill_vibrancy_glass_left_rounded(
            fb,
            blur,
            wx,
            wy,
            sb_w,
            wh,
            pal.radius,
            pal.sidebar_bg,
            pal.sidebar_alpha,
        );
        fill_rect_alpha(fb, wx + sb_w, wy + 1, 1, wh - 2, pal.divider, pal.divider_alpha);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 82, wy + 13, wx + sb_w - 36, "Code", pal.ink_primary, 248);
        // `+` New File buffer button in sidebar top-right
        let new_hov = (wx + sb_w - 30..=wx + sb_w - 10).contains(&mx) && (wy + 10..=wy + 30).contains(&my);
        fill_rounded_rect(fb, wx + sb_w - 30, wy + 10, 20, 20, 5.0, if new_hov { pal.card_hover } else { pal.pill_bg }, 225);
        text.draw(fb, FontKind::SansSemiBold, 13, wx + sb_w - 24, wy + 11, "+", pal.ink_primary, 245);

        // Sidebar Mode Switcher: `Files` | `Git`
        fill_rounded_rect(fb, wx + 12, wy + 50, sb_w - 24, 28, 8.0, pal.pill_bg, 244);
        draw_rounded_border(fb, wx + 12, wy + 50, sb_w - 24, 28, 8.0, pal.card_border, pal.card_border_alpha);
        for (ti, lbl) in ["Files", "Git"].iter().enumerate() {
            let tw = (sb_w - 28) / 2;
            let tx = wx + 14 + (ti as i32) * tw;
            let active = active_tab == ti;
            let hov = (tx..=tx + tw).contains(&mx) && (wy + 52..=wy + 76).contains(&my);
            if active {
                fill_rounded_rect(fb, tx, wy + 52, tw, 24, 6.0, pal.card_bg, 252);
                draw_rounded_border(fb, tx, wy + 52, tw, 24, 6.0, pal.card_border, pal.card_border_alpha);
            } else if hov {
                fill_rounded_rect(fb, tx, wy + 52, tw, 24, 6.0, pal.card_hover, 185);
            }
            let mw = text.measure(FontKind::SansSemiBold, 11, lbl);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                11,
                tx + ((tw - mw) / 2).max(4),
                wy + 57,
                tx + tw - 2,
                lbl,
                if active { pal.ink_primary } else { pal.ink_secondary },
                if active { 255 } else { 232 },
            );
        }

        type CommitRow<'a> = (&'a str, &'a str, &'a str, &'a [(&'a str, bool)]);
        let commits: [CommitRow<'_>; 4] = [
            (
                "1.0.0",
                "Native Tri-Mode UI & Visual Polish",
                "main · Today",
                &[
                    ("+ apps/files_ui.rs   Tri-Mode porcelain + tabs", true),
                    ("+ apps/settings.rs   tactile sliders & bento", true),
                    ("+ apps/developer.rs  editor scroll & syntax", true),
                    ("- legacy Day pixel inversion pass", false),
                ],
            ),
            (
                "0.9.8",
                "Atlas v3 CSS3/JS & Render Doctor",
                "main · Yesterday",
                &[
                    ("+ atlas-web/layout   grid & flex engine", true),
                    ("+ apps/atlas_ui.rs   F12 Render Doctor", true),
                    ("- raw HTML fallback banner", false),
                ],
            ),
            (
                "0.9.5",
                "Display scaling & hotplug",
                "main · 3 days ago",
                &[
                    ("+ display.rs         per-monitor DPI", true),
                    ("+ hotplug.rs         debounce timer", true),
                ],
            ),
            (
                "0.9.2",
                "Audio routing & controls",
                "main · Last week",
                &[
                    ("+ audio/mixer.rs     per-app volume", true),
                    ("+ control_center.rs  draggable sliders", true),
                ],
            ),
        ];

        // Right Pane Unified Header (`42px`) + Bottom-Rounded Editor Surface (zero square corner bleed!)
        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;
        fill_rect_alpha(fb, rx, wy + 41, rw, 1, pal.divider, pal.divider_alpha);

        let editor_bg = if pal.is_light {
            0xFFFFFF
        } else if pal.is_oled {
            0x06080E
        } else {
            0x0E131F
        };
        fill_bottom_rounded_rect(
            fb,
            rx,
            wy + 42,
            rw,
            wh - 43,
            (pal.radius - 1.0).max(0.0),
            editor_bg,
            248,
        );

        if active_tab == 0 {
            let Some(doc) = self.forge_files.get(self.active_file) else {
                return;
            };
            let title_lbl = if doc.dirty { format!("{} •", doc.name) } else { doc.name.clone() };
            let show_save = doc.dirty || doc.remote_mount_id.is_some();
            let title_clip = if show_save { wx + ww - 156 } else { wx + ww - 86 };
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + 18, wy + 13, title_clip, &title_lbl, pal.ink_primary, 252);
            if let (Some(host), Some(rpath)) = (&doc.remote_host, &doc.remote_path) {
                let tw = text.measure(FontKind::SansSemiBold, 13, &title_lbl);
                let meta = format!("Remote · {host} · {rpath}");
                text.draw_clipped(fb, FontKind::SansRegular, 11, rx + 28 + tw, wy + 14, wx + ww - 156, &meta, pal.ink_secondary, 228);
            }
            if show_save {
                let s_hov = (wx + ww - 146..=wx + ww - 84).contains(&mx) && (wy + 8..=wy + 34).contains(&my);
                draw_neutral_btn_themed(fb, text, pal, wx + ww - 146, wy + 8, 62, 26, "Save", s_hov);
            }
            let r_hov = (wx + ww - 76..=wx + ww - 14).contains(&mx) && (wy + 8..=wy + 34).contains(&my);
            fill_rounded_rect(fb, wx + ww - 76, wy + 8, 62, 26, 7.0, pal.accent, if r_hov { 255 } else { 244 });
            let rw_lbl = text.measure(FontKind::SansSemiBold, 11, "Run");
            text.draw(fb, FontKind::SansSemiBold, 11, wx + ww - 76 + (62 - rw_lbl) / 2, wy + 14, "Run", p_fg, 255);

            // Sidebar File List (scrollable & clipped cleanly to window height!)
            let vis_files = ((wh - 104) / 32).max(1) as usize;
            let sb_scroll = self.code_sidebar_scroll.min(self.forge_files.len().saturating_sub(vis_files));
            for (vi, d) in self.forge_files.iter().skip(sb_scroll).take(vis_files).enumerate() {
                let i = sb_scroll + vi;
                let fy = wy + 92 + (vi as i32) * 32;
                let active = i == self.active_file;
                let hov = (wx + 12..=wx + sb_w - 12).contains(&mx) && (fy..=fy + 28).contains(&my);
                if active {
                    fill_rounded_rect(fb, wx + 12, fy, sb_w - 24, 28, 7.0, pal.pill_active_bg, 242);
                    draw_rounded_border(fb, wx + 12, fy, sb_w - 24, 28, 7.0, pal.accent, if pal.is_light { 85 } else { 105 });
                } else if hov {
                    fill_rounded_rect(fb, wx + 12, fy, sb_w - 24, 28, 7.0, pal.card_hover, 185);
                }
                let lbl = if d.remote_mount_id.is_some() {
                    format!("{} (SFTP)", d.name)
                } else if d.dirty {
                    format!("{} •", d.name)
                } else {
                    d.name.clone()
                };
                text.draw_clipped(
                    fb,
                    if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                    12,
                    wx + 22,
                    fy + 7,
                    wx + sb_w - 32,
                    &lbl,
                    if active { pal.ink_primary } else { pal.ink_secondary },
                    if active { 255 } else { 232 },
                );
                if self.forge_files.len() > 1 && (active || hov) {
                    let chov = (wx + sb_w - 28..=wx + sb_w - 12).contains(&mx) && (fy + 4..=fy + 24).contains(&my);
                    text.draw(fb, FontKind::SansRegular, 10, wx + sb_w - 24, fy + 8, "x", if chov { pal.ink_primary } else { pal.ink_tertiary }, 220);
                }
            }

            // Optional `Ctrl+F` / `Ctrl+H` inline Find & Replace bar at top of editor canvas
            let find_h = if self.find_open { 32 } else { 0 };
            if self.find_open {
                fill_rect_alpha(fb, rx, wy + 42, rw, 31, pal.card_bg, 246);
                fill_rect_alpha(fb, rx, wy + 73, rw, 1, pal.divider, pal.divider_alpha);
                if self.replace_open {
                    let box_w = ((rw - 128) / 2).max(80);
                    fill_rounded_rect(fb, rx + 12, wy + 47, box_w, 22, 6.0, pal.input_bg, 255);
                    draw_rounded_border(fb, rx + 12, wy + 47, box_w, 22, 6.0, if !self.replace_focus { pal.accent } else { pal.card_border }, 215);
                    let fq_lbl = if self.find_query.is_empty() {
                        String::from("Find...")
                    } else if !self.replace_focus {
                        format!("{}|", self.find_query)
                    } else {
                        self.find_query.clone()
                    };
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, rx + 18, wy + 52, rx + 10 + box_w, &fq_lbl, pal.ink_primary, 248);

                    let rx2 = rx + 18 + box_w;
                    fill_rounded_rect(fb, rx2, wy + 47, box_w, 22, 6.0, pal.input_bg, 255);
                    draw_rounded_border(fb, rx2, wy + 47, box_w, 22, 6.0, if self.replace_focus { pal.accent } else { pal.card_border }, 215);
                    let rq_lbl = if self.replace_query.is_empty() {
                        String::from("Replace... (Enter)")
                    } else if self.replace_focus {
                        format!("{}|", self.replace_query)
                    } else {
                        self.replace_query.clone()
                    };
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, rx2 + 6, wy + 52, rx2 + box_w - 4, &rq_lbl, pal.ink_primary, 248);
                } else {
                    fill_rounded_rect(fb, rx + 12, wy + 47, (rw - 120).max(120), 22, 6.0, pal.input_bg, 255);
                    draw_rounded_border(fb, rx + 12, wy + 47, (rw - 120).max(120), 22, 6.0, pal.accent, 210);
                    let fq_lbl = if self.find_query.is_empty() {
                        String::from("Find in file... (Enter next, Ctrl+H replace, Esc close)")
                    } else {
                        format!("{}|", self.find_query)
                    };
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, rx + 20, wy + 52, rx + rw - 114, &fq_lbl, pal.ink_primary, 248);
                }
                let matches = if self.find_query.is_empty() {
                    0
                } else {
                    let ql = self.find_query.to_ascii_lowercase();
                    doc.content.to_ascii_lowercase().matches(&ql).count()
                };
                let mlbl = format!("{matches} hits");
                text.draw(fb, FontKind::MonoRegular, 10, rx + rw - 96, wy + 53, &mlbl, pal.accent, 240);
            }

            // Editor Lines with multi-language syntax highlighting, active-line highlight, Find match highlights & real cursor caret!
            let all_lines: Vec<&str> = doc.content.split('\n').collect();
            let status_h = 24;
            let text_top = wy + 54 + find_h;
            let vis_lines = ((wh - 58 - find_h - status_h) / 22).max(1) as usize;
            let max_scroll = all_lines.len().saturating_sub(vis_lines);
            let scroll = self.code_scroll.min(max_scroll);
            let (cur_line, cur_col) = doc.cursor_line_col();

            let (kw_col, ty_col, str_col, num_col, com_col) = if pal.is_light {
                (0x7C3AED, 0x0284C7, 0x059669, 0xDC2626, 0x64748B)
            } else {
                (pal.accent_hi, 0x38BDF8, 0x34D399, 0xFB7185, 0x64748B)
            };

            let find_low = if self.find_open && !self.find_query.is_empty() {
                Some(self.find_query.to_ascii_lowercase())
            } else {
                None
            };

            for (vi, line) in all_lines.iter().skip(scroll).take(vis_lines).enumerate() {
                let li = scroll + vi;
                let ly = text_top + (vi as i32) * 22;
                if li == cur_line {
                    fill_rect_alpha(fb, rx + 2, ly - 3, rw - 12, 21, pal.accent, if pal.is_light { 18 } else { 24 });
                }
                if let Some(ref fq) = find_low
                    && line.to_ascii_lowercase().contains(fq)
                {
                    fill_rect_alpha(fb, rx + 42, ly - 2, rw - 56, 19, 0xF59E0B, if pal.is_light { 44 } else { 38 });
                }
                let lno = format!("{:>3}", li + 1);
                text.draw(fb, FontKind::MonoRegular, 11, rx + 10, ly, &lno, if li == cur_line { pal.accent } else { pal.ink_tertiary }, 215);
                let mut tx = rx + 46;
                for (tok, kind) in SyntaxHighlighter::tokenize_line_for(&doc.name, line) {
                    let col = match kind {
                        TokenKind::Keyword => kw_col,
                        TokenKind::TypeName => ty_col,
                        TokenKind::StringLit => str_col,
                        TokenKind::Number => num_col,
                        TokenKind::Comment => com_col,
                        TokenKind::Accent => pal.accent,
                        TokenKind::Plain => pal.ink_primary,
                    };
                    text.draw_clipped(fb, FontKind::MonoRegular, 12, tx, ly, rx + rw - 16, &tok, col, 250);
                    tx += text.measure(FontKind::MonoRegular, 12, &tok);
                    if tx >= rx + rw - 18 {
                        break;
                    }
                }
                if li == cur_line && !self.find_open && (tick_ms / 500).is_multiple_of(2) {
                    let prefix_str: String = line.chars().take(cur_col).collect();
                    let cx = (rx + 46 + text.measure(FontKind::MonoRegular, 12, &prefix_str)).min(rx + rw - 16);
                    fill_rounded_rect(fb, cx, ly - 1, 2, 16, 1.0, pal.accent, 250);
                }
            }
            if max_scroll > 0 {
                let sb_x = rx + rw - 8;
                let sb_y = text_top - 2;
                let sb_h = (wh - 66 - find_h - status_h).max(24);
                fill_rounded_rect(fb, sb_x, sb_y, 4, sb_h, 2.0, pal.control_track, 110);
                let thumb_h = ((sb_h * vis_lines as i32) / all_lines.len().max(1) as i32).clamp(20, sb_h);
                let thumb_y = sb_y + ((sb_h - thumb_h) * scroll as i32) / max_scroll as i32;
                fill_rounded_rect(fb, sb_x, thumb_y, 4, thumb_h, 2.0, pal.ink_secondary, 175);
            }
            // Bottom IDE Status Bar (`Ln, Col · Language · VFS Sync · Ctrl+S / Ctrl+F / Ctrl+Z`)
            let st_y = wy + wh - status_h;
            fill_rect_alpha(fb, rx, st_y, rw, 1, pal.divider, pal.divider_alpha);
            let lang_lbl = if doc.name.ends_with(".aq") {
                "Ammqr (.aq)"
            } else if doc.name.ends_with(".rs") {
                "Rust"
            } else if doc.name.ends_with(".js") || doc.name.ends_with(".ts") {
                "JS/TS"
            } else if doc.name.ends_with(".py") {
                "Python"
            } else if doc.name.ends_with(".json") {
                "JSON"
            } else if doc.name.ends_with(".toml") {
                "TOML"
            } else if doc.name.ends_with(".sh") {
                "Shell"
            } else {
                "Plain"
            };
            let st_txt = format!(
                "Ln {}, Col {}  ·  {}  ·  {} bytes  ·  {}",
                cur_line + 1,
                cur_col + 1,
                lang_lbl,
                doc.content.len(),
                if doc.fs_node_id.is_some() { "AQFS Linked" } else if doc.dirty { "Modified (Ctrl+S)" } else { "Saved" }
            );
            text.draw_clipped(fb, FontKind::MonoRegular, 10, rx + 12, st_y + 6, rx + rw - 14, &st_txt, pal.ink_secondary, 232);
        } else {
            // Integrated Source Control View (zero per-frame allocation!)
            let (ver, msg, meta, diffs) = commits[self.active_commit.min(commits.len() - 1)];
            text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + 18, wy + 13, rx + rw - 16, "Source Control · main", pal.ink_primary, 252);

            let rail_end = wy + 92 + ((commits.len() - 1) as i32) * 58 + 18;
            draw_aa_line(fb, (wx + 24) as f32, (wy + 110) as f32, (wx + 24) as f32, rail_end as f32, 1.5, pal.divider, 210);
            for (ci, (cver, cmsg, _, _)) in commits.iter().enumerate() {
                let cy = wy + 92 + (ci as i32) * 58;
                if cy + 50 > wy + wh - 12 {
                    break;
                }
                let active = ci == self.active_commit;
                let hov = (wx + 10..=wx + sb_w - 10).contains(&mx) && (cy..=cy + 50).contains(&my);
                if active {
                    fill_rounded_rect(fb, wx + 10, cy, sb_w - 20, 50, 8.0, pal.pill_active_bg, 240);
                    draw_rounded_border(fb, wx + 10, cy, sb_w - 20, 50, 8.0, pal.accent, if pal.is_light { 85 } else { 105 });
                } else if hov {
                    fill_rounded_rect(fb, wx + 10, cy, sb_w - 20, 50, 8.0, pal.card_hover, 185);
                }
                fill_aa_circle(fb, (wx + 24) as f32, (cy + 18) as f32, 4.5, if active { pal.accent } else { pal.ink_tertiary }, 250);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 36, cy + 8, wx + sb_w - 16, cver, pal.ink_primary, 252);
                text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 36, cy + 26, wx + sb_w - 16, cmsg, pal.ink_secondary, 226);
            }

            text.draw_clipped(fb, FontKind::SansSemiBold, 16, rx + 24, wy + 64, rx + rw - 24, msg, pal.ink_primary, 255);
            let cmeta = format!("Commit {ver} · {meta}");
            text.draw_clipped(fb, FontKind::SansRegular, 12, rx + 24, wy + 90, rx + rw - 24, &cmeta, pal.ink_secondary, 232);
            fill_rect_alpha(fb, rx + 24, wy + 118, rw - 48, 1, pal.divider, pal.divider_alpha);

            let diff_h = (wh - 156).clamp(110, 210);
            fill_rounded_rect(fb, rx + 24, wy + 134, rw - 48, diff_h, 10.0, pal.card_bg, pal.card_alpha);
            draw_rounded_border(fb, rx + 24, wy + 134, rw - 48, diff_h, 10.0, pal.card_border, pal.card_border_alpha);
            text.draw(fb, FontKind::SansSemiBold, 11, rx + 38, wy + 148, "Changed Files", pal.ink_secondary, 240);
            for (di, (line, is_add)) in diffs.iter().enumerate() {
                let dy = wy + 176 + (di as i32) * 30;
                if dy + 20 > wy + 134 + diff_h {
                    break;
                }
                let col = if *is_add { pal.status_green } else { pal.status_red };
                text.draw_clipped(fb, FontKind::MonoRegular, 12, rx + 38, dy, rx + rw - 36, line, col, 248);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_hexlab(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
    ) {
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::HexLab.icon_idx(), "Binary Inspector");
        let tab_w = ((ww - 64) / 3).clamp(110, 180);
        draw_tab_pills_themed(fb, text, pal, wx + 22, wy + 52, tab_w, 10, &["Executable A", "Executable B", "Package"], Some(self.hex_kind), mx, my);

        let target = HexDecoder::build_target(self.hex_kind);
        let cw = (ww - 56) / 2;
        for (fi, (k, v)) in target.summary_fields.iter().enumerate() {
            let cx = wx + 22 + ((fi % 2) as i32) * (cw + 12);
            let cy = wy + 92 + ((fi / 2) as i32) * 48;
            fill_rounded_rect(fb, cx, cy, cw, 40, 9.0, pal.card_bg, pal.card_alpha);
            draw_rounded_border(fb, cx, cy, cw, 40, 9.0, pal.card_border, pal.card_border_alpha);
            text.draw_clipped(fb, FontKind::SansRegular, 10, cx + 12, cy + 6, cx + cw - 10, k, pal.ink_secondary, 236);
            text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 12, cy + 21, cx + cw - 10, v, pal.ink_primary, 250);
        }

        let box_h = (wh - 216).max(100);
        fill_rounded_rect(fb, wx + 22, wy + 196, ww - 44, box_h, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 196, ww - 44, box_h, 11.0, pal.card_border, pal.card_border_alpha);
        let hdr = format!("{} ({} bytes)", target.name, target.bytes.len());
        text.draw_clipped(fb, FontKind::SansSemiBold, 11, wx + 36, wy + 208, wx + ww - 36, &hdr, pal.ink_primary, 245);
        let all_rows = HexDecoder::format_hex_rows(&target.bytes, 64);
        let vis_rows = ((box_h - 44) / 22).max(1) as usize;
        let scroll = self.hex_scroll.min(all_rows.len().saturating_sub(vis_rows));
        for (ri, row) in all_rows.iter().skip(scroll).take(vis_rows).enumerate() {
            text.draw_clipped(fb, FontKind::MonoRegular, 11, wx + 36, wy + 234 + (ri as i32) * 22, wx + ww - 32, row, pal.ink_primary, 240);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_apibench(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::ApiBench.icon_idx(), "HTTP Client");

        let presets = [
            ("/api/v1/health", "{\n  \"ok\": true,\n  \"service\": \"ammqr.org\",\n  \"version\": \"1.0.0\"\n}"),
            ("/api/v1/updates", "{\n  \"channel\": \"stable\",\n  \"version\": \"1.0.1\",\n  \"verified\": true\n}"),
            ("/api/v1/catalog", "{\n  \"apps\": 26,\n  \"status\": \"ready\"\n}"),
        ];
        let tab_w = ((ww - 64) / 3).clamp(110, 178);
        draw_tab_pills_themed(fb, text, pal, wx + 22, wy + 52, tab_w, 10, &["Health", "Updates", "Catalog"], Some(self.api_preset), mx, my);

        let (path, body) = presets[self.api_preset.min(2)];
        let method = if self.api_method_post { "POST" } else { "GET" };
        let m_hov = (wx + 22..=wx + 96).contains(&mx) && (wy + 92..=wy + 126).contains(&my);
        draw_neutral_btn_themed(fb, text, pal, wx + 22, wy + 92, 74, 34, method, m_hov);
        fill_rounded_rect(fb, wx + 104, wy + 92, ww - 236, 34, 8.0, pal.input_bg, 246);
        draw_rounded_border(fb, wx + 104, wy + 92, ww - 236, 34, 8.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 118, wy + 102, wx + ww - 138, &format!("https://ammqr.org{path}"), pal.ink_primary, 250);
        draw_pill_btn(fb, text, wx + ww - 122, wy + 92, 100, 34, "Send", pal.accent, p_fg, None);

        fill_rounded_rect(fb, wx + 22, wy + 140, ww - 44, 48, 10.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 140, ww - 44, 48, 10.0, pal.card_border, pal.card_border_alpha);
        let status = format!("{method} 200 OK · 11 ms · {}B wire · Request #{}", self.api_last_wire_bytes, self.api_sent_count);
        text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 36, wy + 156, wx + ww - 36, &status, pal.status_green, 248);

        let body_h = (wh - 222).max(96);
        fill_rounded_rect(fb, wx + 22, wy + 202, ww - 44, body_h, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 202, ww - 44, body_h, 11.0, pal.card_border, pal.card_border_alpha);
        let max_lines = ((body_h - 24) / 24).max(1) as usize;
        for (li, line) in body.lines().take(max_lines).enumerate() {
            let col = if line.contains(':') { pal.accent } else { pal.ink_primary };
            text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 38, wy + 218 + (li as i32) * 24, wx + ww - 36, line, col, 248);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_sqlvault(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        pal: &ThemePalette,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        mx: i32,
        my: i32,
        tick_ms: u64,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::SqlVault.icon_idx(), "Tables");

        let presets = ["Packages", "History", "Events", "All Tables"];
        let tab_w = ((ww - 68) / 4).clamp(90, 148);
        draw_tab_pills_themed(fb, text, pal, wx + 22, wy + 52, tab_w, 8, &presets, self.sql_preset, mx, my);

        let q_w = (ww - 146).max(180);
        fill_rounded_rect(fb, wx + 22, wy + 92, q_w, 36, 9.0, pal.input_bg, 246);
        draw_rounded_border(fb, wx + 22, wy + 92, q_w, 36, 9.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 34, wy + 103, wx + 12 + q_w, &self.sql_query, pal.ink_primary, 252);
        if (tick_ms / 500).is_multiple_of(2) {
            let qw = text.measure(FontKind::MonoRegular, 12, &self.sql_query);
            let cx = (wx + 34 + qw + 1).min(wx + 14 + q_w);
            fill_rect_alpha(fb, cx, wy + 100, 1, 18, pal.accent, 245);
        }
        draw_pill_btn(fb, text, wx + ww - 114, wy + 92, 92, 36, "Run", pal.accent, p_fg, None);

        let tbl_h = (wh - 184).max(96);
        fill_rounded_rect(fb, wx + 22, wy + 142, ww - 44, tbl_h, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 142, ww - 44, tbl_h, 11.0, pal.card_border, pal.card_border_alpha);
        let ncols = self.sql_res.columns.len().max(1) as i32;
        let cw = (ww - 72) / ncols;
        for (ci, col) in self.sql_res.columns.iter().enumerate() {
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, wx + 34 + (ci as i32) * cw, wy + 154, wx + 30 + ((ci as i32) + 1) * cw, col, pal.ink_secondary, 242);
        }
        fill_rect_alpha(fb, wx + 24, wy + 174, ww - 48, 1, pal.divider, pal.divider_alpha);
        let vis_rows = ((tbl_h - 40) / 28).max(1) as usize;
        let max_scroll = self.sql_res.rows.len().saturating_sub(vis_rows);
        let scroll = self.sql_scroll.min(max_scroll);
        for (vi, row) in self.sql_res.rows.iter().skip(scroll).take(vis_rows).enumerate() {
            let ry = wy + 184 + (vi as i32) * 28;
            if (scroll + vi) % 2 == 1 {
                fill_rounded_rect(fb, wx + 28, ry - 4, ww - 60, 24, 5.0, pal.card_hover, if pal.is_light { 120 } else { 75 });
            }
            for (ci, val) in row.iter().enumerate() {
                text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 34 + (ci as i32) * cw, ry, wx + 30 + ((ci as i32) + 1) * cw, val, pal.ink_primary, 245);
            }
        }
        if max_scroll > 0 {
            let sb_x = wx + ww - 30;
            let sb_y = wy + 180;
            let sb_h = (tbl_h - 46).max(20);
            fill_rounded_rect(fb, sb_x, sb_y, 4, sb_h, 2.0, pal.control_track, 110);
            let thumb_h = ((sb_h * vis_rows as i32) / self.sql_res.rows.len().max(1) as i32).clamp(16, sb_h);
            let thumb_y = sb_y + ((sb_h - thumb_h) * scroll as i32) / max_scroll as i32;
            fill_rounded_rect(fb, sb_x, thumb_y, 4, thumb_h, 2.0, pal.ink_secondary, 170);
        }
        text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 26, wy + wh - 28, wx + ww - 26, &self.sql_res.summary, pal.ink_secondary, 236);
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, wh: i32) -> (Option<String>, Option<String>) {
        match app {
            AppId::ForgeIde => {
                let sb_w = 204;
                if (8..=34).contains(&ry) && (sb_w - 32..=sb_w - 8).contains(&rx) {
                    self.new_untitled_file();
                    return (Some(String::from("Created new file buffer")), None);
                }
                if (8..=34).contains(&ry) && (ww - 76..=ww - 14).contains(&rx) && self.code_tab == 0 {
                    let fname = self
                        .forge_files
                        .get(self.active_file)
                        .map(|f| f.name.clone())
                        .unwrap_or_else(|| String::from("hello.aq"));
                    let content = self
                        .forge_files
                        .get(self.active_file)
                        .map(|f| f.content.clone())
                        .unwrap_or_default();
                    let cmd = if fname.ends_with(".aq") {
                        format!("aqc_code {fname}|{}", content.replace('\n', "\\n"))
                    } else if fname.ends_with(".js") || fname.ends_with(".ts") {
                        let inline: String = content
                            .lines()
                            .map(str::trim)
                            .filter(|l| !l.is_empty() && !l.starts_with("//"))
                            .collect::<Vec<_>>()
                            .join("; ");
                        format!("js {inline}")
                    } else if fname.ends_with(".sh") {
                        content
                            .lines()
                            .map(str::trim)
                            .find(|l| !l.is_empty() && !l.starts_with('#'))
                            .unwrap_or("uname -a")
                            .to_string()
                    } else {
                        format!("aqc_code {fname}|{}", content.replace('\n', "\\n"))
                    };
                    return (Some(format!("Running {fname}")), Some(cmd));
                }
                if rx < sb_w {
                    if (48..=80).contains(&ry) {
                        self.code_tab = if rx < sb_w / 2 { 0 } else { 1 };
                        return (None, None);
                    }
                    if self.code_tab == 0 && ry >= 92 {
                        let vis_files = ((wh - 104) / 32).max(1) as usize;
                        let sb_scroll = self.code_sidebar_scroll.min(self.forge_files.len().saturating_sub(vis_files));
                        let fi = sb_scroll + ((ry - 92) / 32) as usize;
                        if fi < self.forge_files.len() {
                            if self.forge_files.len() > 1 && rx >= sb_w - 30 {
                                self.forge_files.remove(fi);
                                self.active_file = self.active_file.min(self.forge_files.len() - 1);
                                self.code_scroll = 0;
                                return (Some(String::from("Closed editor buffer")), None);
                            }
                            self.active_file = fi;
                            self.code_scroll = 0;
                            self.find_open = false;
                        }
                    } else if self.code_tab == 1 && ry >= 92 {
                        let ci = ((ry - 92) / 58) as usize;
                        if ci < 4 {
                            self.active_commit = ci;
                        }
                    }
                } else if self.code_tab == 0 && ry >= 48 && ry < wh - 24 {
                    // Click-to-place exact caret `(line, col)` inside editor canvas!
                    let find_h = if self.find_open { 32 } else { 0 };
                    if ry >= 54 + find_h {
                        self.find_open = false;
                        let clicked_row = ((ry - (54 + find_h)) / 22).max(0) as usize;
                        let target_line = self.code_scroll + clicked_row;
                        let char_w = 7.2f32;
                        let target_col = (((rx - (sb_w + 47)).max(0) as f32) / char_w).round() as usize;
                        if let Some(doc) = self.forge_files.get_mut(self.active_file) {
                            doc.set_cursor_line_col(target_line, target_col);
                        }
                    }
                }
            }
            AppId::GitGraph => {
                if rx < 204 && ry >= 92 {
                    let ci = ((ry - 92) / 58) as usize;
                    if ci < 4 {
                        self.active_commit = ci;
                    }
                }
            }
            AppId::HexLab => {
                let tab_w = ((ww - 64) / 3).clamp(110, 180);
                if (50..=82).contains(&ry) {
                    for k in 0..3 {
                        let tx = 22 + (k as i32) * (tab_w + 10);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.hex_kind = k;
                            self.hex_scroll = 0;
                        }
                    }
                }
            }
            AppId::ApiBench => {
                let tab_w = ((ww - 64) / 3).clamp(110, 178);
                if (50..=82).contains(&ry) {
                    for p in 0..3 {
                        let tx = 22 + (p as i32) * (tab_w + 10);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.api_preset = p;
                        }
                    }
                } else if (90..=128).contains(&ry) {
                    if (22..=96).contains(&rx) {
                        self.api_method_post = !self.api_method_post;
                    } else if (ww - 122..=ww - 22).contains(&rx) {
                        let paths = ["/api/v1/health", "/api/v1/updates", "/api/v1/catalog"];
                        let path = paths[self.api_preset.min(2)];
                        let req_wire = build_http_get("ammqr.org", path, "Ammqr/1.0");
                        let mut cli = Tls13Client::new("ammqr.org", [0x31; 32], [0x5A; 32]);
                        self.api_last_wire_bytes = cli.take_tx_bytes().len() + req_wire.len();
                        self.api_sent_count += 1;
                        return (Some("200 OK (11 ms)".into()), None);
                    }
                }
            }
            AppId::SqlVault => {
                let tab_w = ((ww - 68) / 4).clamp(90, 148);
                if (50..=82).contains(&ry) {
                    let qs = [
                        "SELECT * FROM packages WHERE source=apt",
                        "SELECT * FROM aqfs_epochs",
                        "SELECT * FROM audit_log",
                        "SHOW TABLES",
                    ];
                    for (i, q) in qs.iter().enumerate() {
                        let tx = 22 + (i as i32) * (tab_w + 8);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.sql_query = (*q).into();
                            self.sql_res = self.sql_engine.execute(&self.sql_query);
                            self.sql_preset = Some(i);
                            self.sql_scroll = 0;
                            return (None, None);
                        }
                    }
                } else if (90..=130).contains(&ry) && (ww - 114..=ww - 22).contains(&rx) {
                    self.sql_res = self.sql_engine.execute(&self.sql_query);
                    self.sql_scroll = 0;
                    return (Some(self.sql_res.summary.clone()), None);
                }
            }
            _ => {}
        }
        (None, None)
    }

    pub fn on_mouse_wheel(&mut self, app: AppId, rx: i32, delta_y: i32) {
        let up = delta_y < 0;
        match app {
            AppId::ForgeIde | AppId::GitGraph => {
                if rx < 204 {
                    if up {
                        self.code_sidebar_scroll = self.code_sidebar_scroll.saturating_sub(1);
                    } else {
                        self.code_sidebar_scroll = (self.code_sidebar_scroll + 1).min(self.forge_files.len().saturating_sub(1));
                    }
                } else if up {
                    self.code_scroll = self.code_scroll.saturating_sub(2);
                } else {
                    let lines = self
                        .forge_files
                        .get(self.active_file)
                        .map(|d| d.content.split('\n').count())
                        .unwrap_or(1);
                    self.code_scroll = (self.code_scroll + 2).min(lines.saturating_sub(1));
                }
            }
            AppId::HexLab => {
                if up {
                    self.hex_scroll = self.hex_scroll.saturating_sub(2);
                } else {
                    self.hex_scroll = (self.hex_scroll + 2).min(48);
                }
            }
            AppId::SqlVault => {
                if up {
                    self.sql_scroll = self.sql_scroll.saturating_sub(1);
                } else {
                    self.sql_scroll = (self.sql_scroll + 1).min(self.sql_res.rows.len().saturating_sub(1));
                }
            }
            _ => {}
        }
    }

    pub fn paste_at_cursor(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        if let Some(doc) = self.forge_files.get_mut(self.active_file) {
            doc.clamp_cursor();
            doc.push_undo();
            if doc.select_all {
                doc.content.clear();
                doc.cursor_byte = 0;
                doc.select_all = false;
            }
            let room = 65536usize.saturating_sub(doc.content.len());
            if room == 0 {
                return false;
            }
            let mut take_bytes = 0usize;
            for (bi, ch) in text.char_indices() {
                if bi + ch.len_utf8() > room {
                    break;
                }
                take_bytes = bi + ch.len_utf8();
            }
            let slice = &text[..take_bytes];
            doc.content.insert_str(doc.cursor_byte, slice);
            doc.cursor_byte += slice.len();
            doc.dirty = true;
            return true;
        }
        false
    }

    pub fn cut_active_line_or_all(&mut self) -> String {
        let Some(doc) = self.forge_files.get_mut(self.active_file) else {
            return String::new();
        };
        doc.clamp_cursor();
        doc.push_undo();
        if doc.select_all {
            doc.select_all = false;
            doc.cursor_byte = 0;
            doc.dirty = true;
            return std::mem::take(&mut doc.content);
        }
        let start = doc.content[..doc.cursor_byte].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let end = doc.content[doc.cursor_byte..]
            .find('\n')
            .map(|r| doc.cursor_byte + r + 1)
            .unwrap_or(doc.content.len());
        let cut = doc.content[start..end].to_string();
        doc.content.drain(start..end);
        doc.cursor_byte = start.min(doc.content.len());
        doc.dirty = true;
        cut
    }

    fn jump_next_find_match(&mut self) -> bool {
        if self.find_query.is_empty() {
            return false;
        }
        let Some(doc) = self.forge_files.get_mut(self.active_file) else {
            return false;
        };
        let ql = self.find_query.to_ascii_lowercase();
        let hay = doc.content.to_ascii_lowercase();
        let search_from = (doc.cursor_byte + 1).min(hay.len());
        let found = hay[search_from..]
            .find(&ql)
            .map(|rel| search_from + rel)
            .or_else(|| hay.find(&ql));
        if let Some(byte_pos) = found {
            doc.cursor_byte = byte_pos;
            doc.clamp_cursor();
            let (line, _) = doc.cursor_line_col();
            self.code_scroll = line.saturating_sub(4);
            return true;
        }
        false
    }

    pub fn on_key_char(&mut self, app: AppId, ch: u32) -> bool {
        match app {
            AppId::ForgeIde => {
                // `Ctrl+F` toggles Find-in-File bar
                if ch == 0xE023 {
                    self.find_open = !self.find_open;
                    self.replace_open = false;
                    self.replace_focus = false;
                    if !self.find_open {
                        self.find_query.clear();
                    }
                    return true;
                }
                // `Ctrl+H` toggles Find & Replace bar
                if ch == 0xE03B {
                    if self.find_open && self.replace_open {
                        self.find_open = false;
                        self.replace_open = false;
                        self.replace_focus = false;
                    } else {
                        self.find_open = true;
                        self.replace_open = true;
                        self.replace_focus = !self.find_query.is_empty();
                    }
                    return true;
                }
                if self.find_open {
                    if ch == 27 {
                        self.find_open = false;
                        self.replace_open = false;
                        self.replace_focus = false;
                        return true;
                    } else if ch == 9 && self.replace_open {
                        self.replace_focus = !self.replace_focus;
                        return true;
                    } else if ch == 13 {
                        if self.replace_open && self.replace_focus && !self.find_query.is_empty() {
                            if let Some(doc) = self.forge_files.get_mut(self.active_file)
                                && doc.content.contains(&self.find_query)
                            {
                                doc.push_undo();
                                doc.content = doc.content.replacen(&self.find_query, &self.replace_query, 1);
                                doc.clamp_cursor();
                                doc.dirty = true;
                            }
                            let _ = self.jump_next_find_match();
                        } else {
                            let _ = self.jump_next_find_match();
                        }
                        return true;
                    } else if ch == 8 {
                        if self.replace_open && self.replace_focus {
                            self.replace_query.pop();
                        } else {
                            self.find_query.pop();
                        }
                        return true;
                    } else if is_printable_unicode(ch)
                        && let Some(c) = char::from_u32(ch)
                    {
                        if self.replace_open && self.replace_focus {
                            if self.replace_query.chars().count() < 48 {
                                self.replace_query.push(c);
                            }
                        } else if self.find_query.chars().count() < 48 {
                            self.find_query.push(c);
                        }
                        return true;
                    }
                    return true;
                }
                if let Some(doc) = self.forge_files.get_mut(self.active_file) {
                    doc.clamp_cursor();
                    if ch == 0xE03A {
                        doc.select_all = true;
                        return true;
                    }
                    // `Ctrl+Z` Undo
                    if ch == 0xE017 {
                        if let Some((prev_content, prev_cur)) = doc.undo_stack.pop() {
                            doc.redo_stack.push((doc.content.clone(), doc.cursor_byte));
                            doc.content = prev_content;
                            doc.cursor_byte = prev_cur;
                            doc.select_all = false;
                            doc.clamp_cursor();
                            doc.dirty = true;
                            return true;
                        }
                        return false;
                    }
                    // `Ctrl+Y` / `Ctrl+Shift+Z` Redo
                    if ch == 0xE018 {
                        if let Some((next_content, next_cur)) = doc.redo_stack.pop() {
                            doc.undo_stack.push((doc.content.clone(), doc.cursor_byte));
                            doc.content = next_content;
                            doc.cursor_byte = next_cur;
                            doc.select_all = false;
                            doc.clamp_cursor();
                            doc.dirty = true;
                            return true;
                        }
                        return false;
                    }
                    if matches!(ch, 16..=19 | 0xE02D..=0xE030) {
                        doc.select_all = false;
                    }
                    // Cursor navigation: Up(16), Down(17), Left(18), Right(19), Home(0xE02F), End(0xE030), PgUp(0xE02D), PgDn(0xE02E)
                    if ch == 18 {
                        if doc.cursor_byte > 0 {
                            let mut p = doc.cursor_byte - 1;
                            while p > 0 && !doc.content.is_char_boundary(p) {
                                p -= 1;
                            }
                            doc.cursor_byte = p;
                        }
                        return true;
                    } else if ch == 19 {
                        if doc.cursor_byte < doc.content.len() {
                            let step = doc.content[doc.cursor_byte..].chars().next().map(char::len_utf8).unwrap_or(1);
                            doc.cursor_byte = (doc.cursor_byte + step).min(doc.content.len());
                        }
                        return true;
                    } else if ch == 16 {
                        let (l, c) = doc.cursor_line_col();
                        if l > 0 {
                            doc.set_cursor_line_col(l - 1, c);
                            if l - 1 < self.code_scroll {
                                self.code_scroll = l - 1;
                            }
                        }
                        return true;
                    } else if ch == 17 {
                        let (l, c) = doc.cursor_line_col();
                        let total = doc.content.split('\n').count();
                        if l + 1 < total {
                            doc.set_cursor_line_col(l + 1, c);
                            if l + 1 >= self.code_scroll + 16 {
                                self.code_scroll = self.code_scroll.saturating_add(1);
                            }
                        }
                        return true;
                    } else if ch == 0xE02F {
                        let (l, _) = doc.cursor_line_col();
                        doc.set_cursor_line_col(l, 0);
                        return true;
                    } else if ch == 0xE030 {
                        let (l, _) = doc.cursor_line_col();
                        doc.set_cursor_line_col(l, usize::MAX / 2);
                        return true;
                    } else if ch == 0xE02D {
                        self.code_scroll = self.code_scroll.saturating_sub(10);
                        let (l, c) = doc.cursor_line_col();
                        doc.set_cursor_line_col(l.saturating_sub(10), c);
                        return true;
                    } else if ch == 0xE02E {
                        let total = doc.content.split('\n').count();
                        self.code_scroll = (self.code_scroll + 10).min(total.saturating_sub(1));
                        let (l, c) = doc.cursor_line_col();
                        doc.set_cursor_line_col((l + 10).min(total.saturating_sub(1)), c);
                        return true;
                    } else if ch == 8 {
                        if doc.select_all {
                            doc.push_undo();
                            doc.content.clear();
                            doc.cursor_byte = 0;
                            doc.select_all = false;
                            doc.dirty = true;
                        } else if doc.cursor_byte > 0 {
                            doc.push_undo();
                            let mut prev = doc.cursor_byte - 1;
                            while prev > 0 && !doc.content.is_char_boundary(prev) {
                                prev -= 1;
                            }
                            doc.content.drain(prev..doc.cursor_byte);
                            doc.cursor_byte = prev;
                            doc.dirty = true;
                        }
                        return true;
                    } else if ch == 0xE01C {
                        if doc.select_all {
                            doc.push_undo();
                            doc.content.clear();
                            doc.cursor_byte = 0;
                            doc.select_all = false;
                            doc.dirty = true;
                        } else if doc.cursor_byte < doc.content.len() {
                            doc.push_undo();
                            let step = doc.content[doc.cursor_byte..].chars().next().map(char::len_utf8).unwrap_or(1);
                            doc.content.drain(doc.cursor_byte..doc.cursor_byte + step);
                            doc.dirty = true;
                        }
                        return true;
                    } else if ch == 9 {
                        if doc.content.len() < 65536 {
                            doc.push_undo();
                            if doc.select_all {
                                doc.content.clear();
                                doc.cursor_byte = 0;
                                doc.select_all = false;
                            }
                            doc.content.insert_str(doc.cursor_byte, "    ");
                            doc.cursor_byte += 4;
                            doc.dirty = true;
                        }
                        return true;
                    } else if ch == 13 {
                        if doc.content.len() < 65536 {
                            doc.push_undo();
                            if doc.select_all {
                                doc.content.clear();
                                doc.cursor_byte = 0;
                                doc.select_all = false;
                            }
                            let before = &doc.content[..doc.cursor_byte];
                            let line_start = before.rfind('\n').map(|p| p + 1).unwrap_or(0);
                            let indent: String = before[line_start..].chars().take_while(|&c| c == ' ').collect();
                            let ins = format!("\n{indent}");
                            doc.content.insert_str(doc.cursor_byte, &ins);
                            doc.cursor_byte += ins.len();
                            doc.dirty = true;
                        }
                        return true;
                    } else if (ch == 0xE020 || is_printable_unicode(ch))
                        && doc.content.len() < 65536
                        && let Some(c) = if ch == 0xE020 { Some(' ') } else { char::from_u32(ch) }
                    {
                        doc.push_undo();
                        if doc.select_all {
                            doc.content.clear();
                            doc.cursor_byte = 0;
                            doc.select_all = false;
                        }
                        doc.content.insert(doc.cursor_byte, c);
                        doc.cursor_byte += c.len_utf8();
                        doc.dirty = true;
                        return true;
                    }
                }
                false
            }
            AppId::SqlVault => {
                if ch == 13 {
                    self.sql_res = self.sql_engine.execute(&self.sql_query);
                    self.sql_scroll = 0;
                } else if ch == 8 {
                    self.sql_query.pop();
                    self.sql_preset = None;
                } else if is_printable_unicode(ch)
                    && self.sql_query.chars().count() < 128
                    && let Some(c) = char::from_u32(ch)
                {
                    self.sql_query.push(c);
                    self.sql_preset = None;
                }
                false
            }
            _ => false,
        }
    }
}
