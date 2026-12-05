// SPDX-License-Identifier: GPL-3.0-only

//! Developer Applications:
//! - `Code`: Clean editor with full-height sidebar & integrated `Source Control` tab
//! - `Tables`: Clean interactive table & query viewer
//! - Internal inspector helpers (kept hidden from consumer menus)

use ammqr_core::apps_core::{HexDecoder, MiniSqlEngine, SqlResult, SyntaxHighlighter, TokenKind};
use ammqr_core::http::build_http_get;
use ammqr_core::tls13::Tls13Client;

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, draw_aa_line, draw_rounded_border, fill_aa_circle, fill_rect_alpha,
    fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::widgets::{
    AZURE, BLOCK_BG, CRIMSON, DEEP_BG, DIM, INK, MUTED, VERDIGRIS, accent_fg, draw_app_header,
    draw_neutral_btn, draw_pill_btn, draw_tab_pills,
};

#[derive(Clone, Debug)]
pub struct CodeDocument {
    pub name: String,
    pub content: String,
    pub remote_mount_id: Option<u32>,
    pub remote_host: Option<String>,
    pub remote_path: Option<String>,
    pub dirty: bool,
}

pub struct DeveloperState {
    // Code (Editor + Integrated Source Control + Remote SFTP Atomic Save)
    pub code_tab: usize, // 0 = Files, 1 = Source Control
    pub forge_files: Vec<CodeDocument>,
    pub active_file: usize,
    pub active_commit: usize,
    // Internal Inspector States
    pub hex_kind: usize,
    pub api_preset: usize,
    pub api_method_post: bool,
    pub api_sent_count: u32,
    // Tables
    pub sql_engine: MiniSqlEngine,
    pub sql_query: String,
    pub sql_res: SqlResult,
}

impl DeveloperState {
    pub fn new() -> Self {
        let sql_engine = MiniSqlEngine::new();
        let init_q = "SELECT * FROM packages WHERE source=apt".to_string();
        let sql_res = sql_engine.execute(&init_q);
        Self {
            code_tab: 0,
            forge_files: vec![
                CodeDocument {
                    name: "main.rs".into(),
                    content: "use std::time::Duration;\n\npub fn main() {\n    let app = \"Ammqr Studio\";\n    let frame_ms = Duration::from_millis(16);\n    println!(\"{app} ready ({frame_ms:?})\");\n}\n".into(),
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                },
                CodeDocument {
                    name: "Cargo.toml".into(),
                    content: "[package]\nname = \"studio-app\"\nversion = \"1.0.0\"\nedition = \"2024\"\n\n[profile.release]\nlto = \"thin\"\nstrip = \"symbols\"\n".into(),
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                },
                CodeDocument {
                    name: "config.json".into(),
                    content: "{\n  \"name\": \"Ammqr Studio\",\n  \"version\": \"4.1.0\",\n  \"theme\": \"dark\",\n  \"autosave\": true\n}\n".into(),
                    remote_mount_id: None,
                    remote_host: None,
                    remote_path: None,
                    dirty: false,
                },
            ],
            active_file: 0,
            active_commit: 0,
            hex_kind: 0,
            api_preset: 0,
            api_method_post: false,
            api_sent_count: 1,
            sql_engine,
            sql_query: init_q,
            sql_res,
        }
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
        if let Some(pos) = self
            .forge_files
            .iter()
            .position(|d| d.remote_mount_id == Some(mount_id) && d.remote_path.as_deref() == Some(remote_path.as_str()))
        {
            self.forge_files[pos].content = content;
            self.forge_files[pos].dirty = false;
            self.active_file = pos;
            return;
        }
        self.forge_files.push(CodeDocument {
            name,
            content,
            remote_mount_id: Some(mount_id),
            remote_host: Some(host),
            remote_path: Some(remote_path),
            dirty: false,
        });
        self.active_file = self.forge_files.len() - 1;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_forge_ide(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        _atlas: &[u8; ICON_ATLAS_LEN],
        _atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        let sb_w = 204;

        // Full-Height Translucent Sidebar (traffic lights inset top-left)
        fill_rounded_rect(fb, wx + 1, wy + 1, sb_w - 1, wh - 2, 13.0, 0x18181D, 232);
        fill_rect_alpha(fb, wx + sb_w, wy + 1, 1, wh - 2, 0xFFFFFF, 16);
        fill_aa_circle(fb, (wx + 22) as f32, (wy + 21) as f32, 6.0, 0xFF5F56, 255);
        fill_aa_circle(fb, (wx + 42) as f32, (wy + 21) as f32, 6.0, 0xFFBD2E, 255);
        fill_aa_circle(fb, (wx + 62) as f32, (wy + 21) as f32, 6.0, 0x27C93F, 255);

        // Sidebar Mode Switcher: `Files` | `Git` (Integrated Source Control!)
        fill_rounded_rect(fb, wx + 12, wy + 50, sb_w - 24, 28, 8.0, 0x22222A, 235);
        draw_rounded_border(fb, wx + 12, wy + 50, sb_w - 24, 28, 8.0, 0xFFFFFF, 16);
        for (ti, lbl) in ["Files", "Source Control"].iter().enumerate() {
            let tw = (sb_w - 28) / 2;
            let tx = wx + 14 + (ti as i32) * tw;
            let active = self.code_tab == ti;
            if active {
                fill_rounded_rect(fb, tx, wy + 52, tw, 24, 6.0, 0x33333E, 250);
            }
            let mw = text.measure(FontKind::SansSemiBold, 10, lbl);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                10,
                tx + ((tw - mw) / 2).max(4),
                wy + 58,
                tx + tw - 2,
                lbl,
                if active { INK } else { MUTED },
                if active { 252 } else { 220 },
            );
        }

        type CommitRow<'a> = (&'a str, &'a str, &'a str, &'a [(&'a str, u32)]);
        let commits: [CommitRow<'_>; 4] = [
            (
                "3.9.0",
                "Simplify workspace & naming",
                "main · Today",
                &[
                    ("+ apps/files.rs     grid & list view", VERDIGRIS),
                    ("+ apps/settings.rs  network details", VERDIGRIS),
                    ("+ apps/code.rs      source control", VERDIGRIS),
                    ("- legacy toolbar badges & clutter", CRIMSON),
                ],
            ),
            (
                "3.8.0",
                "Monochrome icons & surfaces",
                "main · Yesterday",
                &[
                    ("+ gfx/symbols.rs    1.5px line icons", VERDIGRIS),
                    ("+ apps/notes.rs     borderless view", VERDIGRIS),
                    ("- multicolored legacy sidebar icons", CRIMSON),
                ],
            ),
            (
                "3.7.0",
                "Display scaling & hotplug",
                "main · 3 days ago",
                &[
                    ("+ display.rs        per-monitor DPI", VERDIGRIS),
                    ("+ hotplug.rs        debounce timer", VERDIGRIS),
                ],
            ),
            (
                "3.6.0",
                "Audio routing & controls",
                "main · Last week",
                &[
                    ("+ audio/mixer.rs    per-app volume", VERDIGRIS),
                    ("+ control_center.rs clean sliders", VERDIGRIS),
                ],
            ),
        ];

        // Right Pane Unified Header (`42px`)
        let rx = wx + sb_w + 1;
        let rw = ww - sb_w - 2;
        fill_rect_alpha(fb, rx, wy + 42, rw, 1, 0xFFFFFF, 16);

        if self.code_tab == 0 {
            let doc = &self.forge_files[self.active_file];
            let title_lbl = if doc.dirty { format!("{} •", doc.name) } else { doc.name.clone() };
            text.draw(fb, FontKind::SansSemiBold, 13, rx + 18, wy + 14, &title_lbl, INK, 250);
            if let (Some(host), Some(rpath)) = (&doc.remote_host, &doc.remote_path) {
                let tw = text.measure(FontKind::SansSemiBold, 13, &title_lbl);
                let meta = format!("Remote · {host} · {rpath}");
                text.draw_clipped(fb, FontKind::SansRegular, 11, rx + 28 + tw, wy + 15, wx + ww - 154, &meta, MUTED, 220);
                draw_neutral_btn(fb, text, wx + ww - 146, wy + 8, 62, 26, "Save", false);
            }
            fill_rounded_rect(fb, wx + ww - 76, wy + 8, 62, 26, 7.0, acc, 250);
            let rw_lbl = text.measure(FontKind::SansSemiBold, 11, "Run");
            text.draw(fb, FontKind::SansSemiBold, 11, wx + ww - 76 + (62 - rw_lbl) / 2, wy + 15, "Run", p_fg, 255);

            // Sidebar File List
            for (i, d) in self.forge_files.iter().enumerate() {
                let fy = wy + 92 + (i as i32) * 32;
                let active = i == self.active_file;
                if active {
                    fill_rounded_rect(fb, wx + 12, fy, sb_w - 24, 28, 7.0, 0xFFFFFF, 22);
                }
                let lbl = if d.remote_mount_id.is_some() {
                    format!("{} (SFTP)", d.name)
                } else {
                    d.name.clone()
                };
                text.draw_clipped(
                    fb,
                    if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                    12,
                    wx + 24,
                    fy + 7,
                    wx + sb_w - 16,
                    &lbl,
                    if active { INK } else { MUTED },
                    if active { 252 } else { 230 },
                );
            }

            // Borderless Quiet Editor Surface
            fill_rounded_rect(fb, rx, wy + 43, rw, wh - 44, 0.0, DEEP_BG, 232);
            for (li, line) in doc.content.lines().enumerate().take(18) {
                let ly = wy + 60 + (li as i32) * 23;
                let lno = format!("{:>2}", li + 1);
                text.draw(fb, FontKind::MonoRegular, 11, rx + 16, ly, &lno, DIM, 195);
                let mut tx = rx + 46;
                for (tok, kind) in SyntaxHighlighter::tokenize_line(line) {
                    let col = match kind {
                        TokenKind::Keyword => acc_hi,
                        TokenKind::TypeName => AZURE,
                        TokenKind::StringLit => VERDIGRIS,
                        TokenKind::Number => CRIMSON,
                        TokenKind::Comment => DIM,
                        TokenKind::Accent => acc,
                        TokenKind::Plain => INK,
                    };
                    text.draw_clipped(fb, FontKind::MonoRegular, 12, tx, ly, rx + rw - 16, &tok, col, 248);
                    tx += text.measure(FontKind::MonoRegular, 12, &tok);
                    if tx >= rx + rw - 18 {
                        break;
                    }
                }
            }
        } else {
            // Integrated Source Control View (replaces standalone GitGraph!)
            let (ver, msg, meta, diffs) = commits[self.active_commit.min(3)];
            text.draw(fb, FontKind::SansSemiBold, 13, rx + 18, wy + 14, "Source Control  ·  main", INK, 250);

            // Branch rail + commit items inside left sidebar
            draw_aa_line(fb, (wx + 24) as f32, (wy + 106) as f32, (wx + 24) as f32, (wy + 286) as f32, 1.5, MUTED, 150);
            for (ci, (cver, cmsg, _, _)) in commits.iter().enumerate() {
                let cy = wy + 92 + (ci as i32) * 58;
                let active = ci == self.active_commit;
                if active {
                    fill_rounded_rect(fb, wx + 10, cy, sb_w - 20, 50, 8.0, 0xFFFFFF, 22);
                }
                fill_aa_circle(fb, (wx + 24) as f32, (cy + 18) as f32, 4.5, if active { acc } else { MUTED }, 245);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 36, cy + 8, wx + sb_w - 16, cver, INK, 250);
                text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 36, cy + 26, wx + sb_w - 16, cmsg, MUTED, 220);
            }

            // Right Diff Canvas
            fill_rounded_rect(fb, rx, wy + 43, rw, wh - 44, 0.0, DEEP_BG, 232);
            text.draw(fb, FontKind::SansSemiBold, 16, rx + 24, wy + 64, msg, INK, 252);
            text.draw(fb, FontKind::SansRegular, 12, rx + 24, wy + 90, &format!("Commit {ver}  ·  {meta}"), MUTED, 225);
            fill_rect_alpha(fb, rx + 24, wy + 118, rw - 48, 1, 0xFFFFFF, 16);

            fill_rounded_rect(fb, rx + 24, wy + 134, rw - 48, 176, 10.0, BLOCK_BG, 235);
            draw_rounded_border(fb, rx + 24, wy + 134, rw - 48, 176, 10.0, 0xFFFFFF, 16);
            text.draw(fb, FontKind::SansSemiBold, 11, rx + 38, wy + 148, "Changed Files", MUTED, 235);
            for (di, (line, col)) in diffs.iter().enumerate() {
                text.draw_clipped(fb, FontKind::MonoRegular, 12, rx + 38, wy + 176 + (di as i32) * 30, rx + rw - 36, line, *col, 245);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_gitgraph(
        &self,
        fb: &mut [u8; FB_LEN],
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
        // Consolidated into Code (Source Control view)
        let mut clone = DeveloperState::new();
        clone.code_tab = 1;
        clone.active_commit = self.active_commit;
        clone.draw_forge_ide(fb, text, atlas, atlas_ready, wx, wy, ww, wh, acc, acc_hi);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_hexlab(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::HexLab.icon_idx(), "Binary Inspector", "", MUTED, acc);
        draw_tab_pills(fb, text, wx + 22, wy + 52, 180, 10, &["Executable A", "Executable B", "Package"], self.hex_kind, acc);

        let target = HexDecoder::build_target(self.hex_kind);
        let cw = (ww - 56) / 2;
        for (fi, (k, v)) in target.summary_fields.iter().enumerate() {
            let cx = wx + 22 + ((fi % 2) as i32) * (cw + 12);
            let cy = wy + 92 + ((fi / 2) as i32) * 48;
            fill_rounded_rect(fb, cx, cy, cw, 40, 9.0, BLOCK_BG, 220);
            text.draw(fb, FontKind::SansRegular, 10, cx + 12, cy + 6, k, MUTED, 230);
            text.draw_clipped(fb, FontKind::MonoRegular, 11, cx + 12, cy + 21, cx + cw - 10, v, INK, 248);
        }

        fill_rounded_rect(fb, wx + 22, wy + 196, ww - 44, wh - 216, 11.0, DEEP_BG, 236);
        draw_rounded_border(fb, wx + 22, wy + 196, ww - 44, wh - 216, 11.0, 0xFFFFFF, 18);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 36, wy + 208, &format!("{} ({} bytes)", target.name, target.bytes.len()), INK, 240);
        for (ri, row) in HexDecoder::format_hex_rows(&target.bytes, 11).iter().enumerate() {
            text.draw_clipped(fb, FontKind::MonoRegular, 11, wx + 36, wy + 234 + (ri as i32) * 22, wx + ww - 32, row, INK, 235);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_apibench(
        &self,
        fb: &mut [u8; FB_LEN],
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
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::ApiBench.icon_idx(), "HTTP Client", "", MUTED, acc);

        let presets = [
            ("/api/v1/health", "{\n  \"ok\": true,\n  \"service\": \"ammqr.org\",\n  \"version\": \"3.9.0\"\n}"),
            ("/api/v1/updates", "{\n  \"channel\": \"stable\",\n  \"version\": \"3.9.1\",\n  \"verified\": true\n}"),
            ("/api/v1/catalog", "{\n  \"apps\": 30,\n  \"status\": \"ready\"\n}"),
        ];
        draw_tab_pills(fb, text, wx + 22, wy + 52, 178, 10, &["Health", "Updates", "Catalog"], self.api_preset, acc);

        let (path, body) = presets[self.api_preset.min(2)];
        let method = if self.api_method_post { "POST" } else { "GET" };
        draw_neutral_btn(fb, text, wx + 22, wy + 92, 74, 34, method, false);
        fill_rounded_rect(fb, wx + 104, wy + 92, ww - 236, 34, 8.0, DEEP_BG, 235);
        draw_rounded_border(fb, wx + 104, wy + 92, ww - 236, 34, 8.0, 0xFFFFFF, 20);
        text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 118, wy + 102, wx + ww - 138, &format!("https://ammqr.org{path}"), INK, 248);
        draw_pill_btn(fb, text, wx + ww - 122, wy + 92, 100, 34, "Send", acc, p_fg, None);

        let req_wire = build_http_get("ammqr.org", path, "Ammqr/3.9");
        let mut cli = Tls13Client::new("ammqr.org", [0x31; 32], [0x5A; 32]);
        let _ = (cli.take_tx_bytes().len(), req_wire.len());

        fill_rounded_rect(fb, wx + 22, wy + 140, ww - 44, 48, 10.0, BLOCK_BG, 232);
        text.draw(fb, FontKind::SansRegular, 12, wx + 36, wy + 156, &format!("200 OK  ·  11 ms  ·  Request #{}", self.api_sent_count), VERDIGRIS, 245);

        fill_rounded_rect(fb, wx + 22, wy + 202, ww - 44, wh - 222, 11.0, DEEP_BG, 236);
        draw_rounded_border(fb, wx + 22, wy + 202, ww - 44, wh - 222, 11.0, 0xFFFFFF, 18);
        for (li, line) in body.lines().enumerate() {
            let col = if line.contains(':') { acc_hi } else { INK };
            text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 38, wy + 220 + (li as i32) * 24, wx + ww - 36, line, col, 245);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_sqlvault(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        acc: u32,
        _acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::SqlVault.icon_idx(), "Tables", "", MUTED, acc);

        let presets = ["Packages", "History", "Events", "All Tables"];
        draw_tab_pills(fb, text, wx + 22, wy + 52, 148, 8, &presets, 99, acc);

        fill_rounded_rect(fb, wx + 22, wy + 92, ww - 146, 36, 9.0, DEEP_BG, 236);
        draw_rounded_border(fb, wx + 22, wy + 92, ww - 146, 36, 9.0, 0xFFFFFF, 22);
        text.draw_clipped(fb, FontKind::MonoRegular, 12, wx + 34, wy + 103, wx + ww - 134, &self.sql_query, INK, 250);
        draw_pill_btn(fb, text, wx + ww - 114, wy + 92, 92, 36, "Run", acc, p_fg, None);

        fill_rounded_rect(fb, wx + 22, wy + 142, ww - 44, wh - 184, 11.0, BLOCK_BG, 234);
        draw_rounded_border(fb, wx + 22, wy + 142, ww - 44, wh - 184, 11.0, 0xFFFFFF, 18);
        let ncols = self.sql_res.columns.len().max(1) as i32;
        let cw = (ww - 68) / ncols;
        for (ci, col) in self.sql_res.columns.iter().enumerate() {
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, wx + 34 + (ci as i32) * cw, wy + 154, wx + 30 + ((ci as i32) + 1) * cw, col, MUTED, 235);
        }
        fill_rect_alpha(fb, wx + 24, wy + 174, ww - 48, 1, 0xFFFFFF, 14);
        for (ri, row) in self.sql_res.rows.iter().enumerate().take(10) {
            let ry = wy + 184 + (ri as i32) * 28;
            if ri % 2 == 1 {
                fill_rounded_rect(fb, wx + 28, ry - 4, ww - 56, 24, 5.0, 0xFFFFFF, 7);
            }
            for (ci, val) in row.iter().enumerate() {
                text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 34 + (ci as i32) * cw, ry, wx + 30 + ((ci as i32) + 1) * cw, val, INK, 242);
            }
        }
        text.draw(fb, FontKind::SansRegular, 11, wx + 26, wy + wh - 28, &self.sql_res.summary, MUTED, 225);
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, _wh: i32) -> (Option<String>, Option<String>) {
        match app {
            AppId::ForgeIde => {
                let sb_w = 204;
                // Top-right "Run" button in header -> execute active file cleanly in Terminal / AtlasJsV2!
                if ry <= 42 && rx >= ww - 84 && self.code_tab == 0 {
                    let fname = self
                        .forge_files
                        .get(self.active_file)
                        .map(|f| f.name.clone())
                        .unwrap_or_else(|| String::from("main.rs"));
                    let content = self
                        .forge_files
                        .get(self.active_file)
                        .map(|f| f.content.clone())
                        .unwrap_or_default();
                    let cmd = if fname.ends_with(".js") || fname.ends_with(".ts") {
                        format!("js {}", content.replace('\n', " "))
                    } else if fname.ends_with(".rs") {
                        String::from("fib")
                    } else {
                        format!("cat {fname}")
                    };
                    return (Some(format!("Running {fname}")), Some(cmd));
                }
                if rx < sb_w {
                    if (48..=80).contains(&ry) {
                        if rx < sb_w / 2 {
                            self.code_tab = 0;
                        } else {
                            self.code_tab = 1;
                        }
                        return (None, None);
                    }
                    if self.code_tab == 0 && ry >= 92 {
                        let fi = ((ry - 92) / 32) as usize;
                        if fi < self.forge_files.len() {
                            self.active_file = fi;
                        }
                    } else if self.code_tab == 1 && ry >= 92 {
                        let ci = ((ry - 92) / 58) as usize;
                        if ci < 4 {
                            self.active_commit = ci;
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
                if (50..=82).contains(&ry) {
                    for k in 0..3 {
                        let tx = 22 + (k as i32) * 190;
                        if (tx..=tx + 180).contains(&rx) {
                            self.hex_kind = k;
                        }
                    }
                }
            }
            AppId::ApiBench => {
                if (50..=82).contains(&ry) {
                    for p in 0..3 {
                        let tx = 22 + (p as i32) * 188;
                        if (tx..=tx + 178).contains(&rx) {
                            self.api_preset = p;
                        }
                    }
                } else if (90..=128).contains(&ry) {
                    if (22..=96).contains(&rx) {
                        self.api_method_post = !self.api_method_post;
                    } else if (ww - 122..=ww - 22).contains(&rx) {
                        self.api_sent_count += 1;
                        return (Some("200 OK (11 ms)".into()), None);
                    }
                }
            }
            AppId::SqlVault => {
                if (50..=82).contains(&ry) {
                    let qs = [
                        "SELECT * FROM packages WHERE source=apt",
                        "SELECT * FROM aqfs_epochs",
                        "SELECT * FROM audit_log",
                        "SHOW TABLES",
                    ];
                    for (i, q) in qs.iter().enumerate() {
                        let tx = 22 + (i as i32) * 156;
                        if (tx..=tx + 148).contains(&rx) {
                            self.sql_query = (*q).into();
                            self.sql_res = self.sql_engine.execute(&self.sql_query);
                            return (None, None);
                        }
                    }
                } else if (90..=130).contains(&ry) && (ww - 114..=ww - 22).contains(&rx) {
                    self.sql_res = self.sql_engine.execute(&self.sql_query);
                    return (Some(self.sql_res.summary.clone()), None);
                }
            }
            _ => {}
        }
        (None, None)
    }

    pub fn on_key_char(&mut self, app: AppId, ch: u32) {
        match app {
            AppId::ForgeIde => {
                let doc = &mut self.forge_files[self.active_file];
                if ch == 8 {
                    doc.content.pop();
                    doc.dirty = true;
                } else if ch == 13 {
                    doc.content.push('\n');
                    doc.dirty = true;
                } else if (0x20..=0x7E).contains(&ch)
                    && doc.content.len() < 1600
                    && let Some(c) = char::from_u32(ch)
                {
                    doc.content.push(c);
                    doc.dirty = true;
                }
            }
            AppId::SqlVault => {
                if ch == 13 {
                    self.sql_res = self.sql_engine.execute(&self.sql_query);
                } else if ch == 8 {
                    self.sql_query.pop();
                } else if (0x20..=0x7E).contains(&ch)
                    && self.sql_query.len() < 72
                    && let Some(c) = char::from_u32(ch)
                {
                    self.sql_query.push(c);
                }
            }
            _ => {}
        }
    }
}
