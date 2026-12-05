// SPDX-License-Identifier: GPL-3.0-only

//! System Utility Helpers (hidden from consumer menus — backing Files & Settings):
//! - `Storage`: Disk usage & restore points
//! - `Clipboard`: Local clipboard history
//! - `Archive Utility`: Background archive extractor

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, draw_icon_check, draw_icon_folder_sm, draw_icon_pkg_sm,
    draw_rounded_border, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::widgets::{
    AZURE, BLOCK_BG, DEEP_BG, DIM, INK, MUTED, VERDIGRIS, accent_fg, draw_app_header,
    draw_neutral_btn, draw_pill_btn, draw_tab_pills,
};

pub struct SystemUtilsState {
    pub snapshots: Vec<(u32, String, &'static str)>,
    pub clips: Vec<(&'static str, String)>,
    pub clip_selected: usize,
    pub archive_idx: usize,
}

impl SystemUtilsState {
    pub fn new() -> Self {
        Self {
            snapshots: vec![
                (16, "Ammqr OS 3.9 baseline".into(), "Verified"),
                (15, "Before software update".into(), "Verified"),
                (14, "Initial workstation setup".into(), "Verified"),
            ],
            clips: vec![
                ("URL", "https://ammqr.org".into()),
                ("Text", "Design Principles — calm typography and whitespace".into()),
                ("Color", "#0A84FF".into()),
                ("Cmd", "pkg install neovim".into()),
            ],
            clip_selected: 0,
            archive_idx: 0,
        }
    }

    pub fn push_clip(&mut self, tag: &'static str, text: String) {
        self.clips.insert(0, (tag, text));
        self.clips.truncate(6);
        self.clip_selected = 0;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_diskcraft(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        ota_slot_b: bool,
        acc: u32,
        _acc_hi: u32,
    ) {
        let p_fg = accent_fg(acc);
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::DiskCraft.icon_idx(), "Storage", "", MUTED, acc);

        fill_rounded_rect(fb, wx + 24, wy + 56, ww - 48, 108, 12.0, BLOCK_BG, 235);
        draw_rounded_border(fb, wx + 24, wy + 56, ww - 48, 108, 12.0, 0xFFFFFF, 18);
        text.draw(fb, FontKind::SansSemiBold, 13, wx + 40, wy + 70, "Internal Storage · 1.4 GB used of 64 GB", INK, 248);
        let bw = ww - 80;
        let bx = wx + 40;
        let by = wy + 98;
        fill_rounded_rect(fb, bx, by, (bw * 16) / 100, 18, 5.0, if !ota_slot_b { acc } else { 0x353542 }, 245);
        fill_rounded_rect(fb, bx + (bw * 17) / 100, by, (bw * 16) / 100, 18, 5.0, if ota_slot_b { acc } else { 0x353542 }, 245);
        fill_rounded_rect(fb, bx + (bw * 34) / 100, by, (bw * 16) / 100, 18, 5.0, 0x5E81AC, 240);
        fill_rounded_rect(fb, bx + (bw * 51) / 100, by, (bw * 49) / 100, 18, 5.0, DEEP_BG, 235);
        text.draw(fb, FontKind::SansRegular, 11, bx, wy + 130, "System   Applications   Documents   Available (62.6 GB)", MUTED, 228);

        text.draw(fb, FontKind::SansSemiBold, 12, wx + 26, wy + 182, "Restore Points", INK, 245);
        for (si, (ep, label, meta)) in self.snapshots.iter().enumerate().take(4) {
            let sy = wy + 206 + (si as i32) * 54;
            fill_rounded_rect(fb, wx + 24, sy, ww - 48, 46, 10.0, BLOCK_BG, 232);
            draw_rounded_border(fb, wx + 24, sy, ww - 48, 46, 10.0, 0xFFFFFF, 16);
            draw_icon_check(fb, (wx + 38) as f32, (sy + 18) as f32, VERDIGRIS, 245);
            text.draw(fb, FontKind::SansRegular, 12, wx + 58, sy + 14, &format!("#{ep}"), MUTED, 235);
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 108, sy + 14, wx + ww - 140, label, INK, 248);
            text.draw(fb, FontKind::SansRegular, 11, wx + ww - 110, sy + 15, meta, MUTED, 230);
        }

        draw_pill_btn(fb, text, wx + 24, wy + wh - 52, 188, 34, "Create Restore Point", acc, p_fg, None);
        draw_neutral_btn(fb, text, wx + 224, wy + wh - 52, 168, 34, "Switch System Slot", false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_clipvault(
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
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::ClipVault.icon_idx(), "Clipboard", "", MUTED, acc);

        if self.clips.is_empty() {
            let msg = "Clipboard is Empty";
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, wx + (ww - mw) / 2, wy + wh / 2 - 12, msg, 0x71717A, 235);
        } else {
            for (ci, (tag, body)) in self.clips.iter().enumerate() {
                let cy = wy + 58 + (ci as i32) * 58;
                let active = ci == self.clip_selected;
                fill_rounded_rect(fb, wx + 24, cy, ww - 48, 50, 10.0, if active { 0xFFFFFF } else { BLOCK_BG }, if active { 22 } else { 232 });
                draw_rounded_border(fb, wx + 24, cy, ww - 48, 50, 10.0, 0xFFFFFF, if active { 30 } else { 16 });
                text.draw(fb, FontKind::SansSemiBold, 11, wx + 38, cy + 18, tag, MUTED, 235);
                text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 92, cy + 17, wx + ww - 42, body, INK, 248);
            }
        }

        draw_pill_btn(fb, text, wx + 24, wy + wh - 52, 164, 34, "Open in Terminal", acc, p_fg, None);
        draw_neutral_btn(fb, text, wx + 200, wy + wh - 52, 140, 34, "Clear History", false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_archivebox(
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
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::ArchiveBox.icon_idx(), "Archive Utility", "", MUTED, acc);
        draw_tab_pills(fb, text, wx + 24, wy + 52, 186, 10, &["Project.zip", "Photos.tar.zst", "Backup.rar"], self.archive_idx, acc);

        fill_rounded_rect(fb, wx + 24, wy + 96, ww - 48, wh - 160, 11.0, BLOCK_BG, 234);
        draw_rounded_border(fb, wx + 24, wy + 96, ww - 48, wh - 160, 11.0, 0xFFFFFF, 18);
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 38, wy + 110, "Contents", MUTED, 235);
        let members: &[(&str, &str, bool)] = match self.archive_idx {
            1 => &[
                ("studio-01.png", "2.4 MB", false),
                ("studio-02.png", "1.9 MB", false),
                ("renders/", "Folder", true),
            ],
            2 => &[
                ("notes.md", "14 KB", false),
                ("config.json", "2 KB", false),
                ("readme.txt", "4 KB", false),
            ],
            _ => &[
                ("src/", "Folder", true),
                ("Cargo.toml", "1 KB", false),
                ("README.md", "6 KB", false),
            ],
        };
        for (mi, (path, meta, is_dir)) in members.iter().enumerate() {
            let my = wy + 144 + (mi as i32) * 38;
            if *is_dir {
                draw_icon_folder_sm(fb, wx + 40, my + 2, 0x5E81AC, 240);
            } else {
                draw_icon_pkg_sm(fb, (wx + 47) as f32, (my + 8) as f32, MUTED, 235);
            }
            text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 66, my, wx + ww - 160, path, INK, 248);
            text.draw(fb, FontKind::SansRegular, 11, wx + ww - 120, my + 2, meta, MUTED, 225);
        }

        draw_pill_btn(fb, text, wx + 24, wy + wh - 52, 168, 34, "Extract Archive", acc, p_fg, None);
        let _ = (AZURE, DIM);
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, wh: i32) -> (Option<String>, Option<String>, bool) {
        match app {
            AppId::DiskCraft => {
                if (wh - 54..=wh - 14).contains(&ry) {
                    if (24..=212).contains(&rx) {
                        let next_ep = self.snapshots.first().map(|s| s.0 + 1).unwrap_or(17);
                        self.snapshots.insert(0, (next_ep, "Manual restore point".into(), "Verified"));
                        self.snapshots.truncate(5);
                        return (Some(format!("Created restore point #{next_ep}")), None, false);
                    } else if (224..=392).contains(&rx) {
                        return (Some("Switched system slot".into()), None, true);
                    }
                }
            }
            AppId::ClipVault => {
                if (58..=400).contains(&ry) {
                    let ci = ((ry - 58) / 58) as usize;
                    if ci < self.clips.len() {
                        self.clip_selected = ci;
                    }
                } else if (wh - 54..=wh - 14).contains(&ry) {
                    if (24..=188).contains(&rx) {
                        if let Some((_, txt)) = self.clips.get(self.clip_selected) {
                            return (Some("Sent to Terminal".into()), Some(txt.clone()), false);
                        }
                    } else if (200..=340).contains(&rx) {
                        self.clips.clear();
                        return (Some("Clipboard cleared".into()), None, false);
                    }
                }
            }
            AppId::ArchiveBox => {
                if (50..=84).contains(&ry) {
                    for ai in 0..3 {
                        let tx = 24 + (ai as i32) * 196;
                        if (tx..=tx + 186).contains(&rx) {
                            self.archive_idx = ai;
                        }
                    }
                } else if (wh - 54..=wh - 14).contains(&ry) && (24..=192).contains(&rx) {
                    return (Some("Extracted archive".into()), None, false);
                }
            }
            _ => {}
        }
        (None, None, false)
    }
}
