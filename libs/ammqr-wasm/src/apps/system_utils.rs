// SPDX-License-Identifier: GPL-3.0-only

//! System Utility Helpers (Native Tri-Mode `Day` / `Night` / `Midnight` `&ThemePalette`):
//! - `Storage` (`DiskCraft`): Disk usage & dynamic restore point list
//! - `Clipboard` (`ClipVault`): Safe button-first hitboxes, real clipboard copy & history clear
//! - `Archive Utility` (`ArchiveBox`): Responsive tab track & named extraction feedback

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, draw_icon_check, draw_icon_folder_sm, draw_icon_pkg_sm,
    draw_rounded_border, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{
    accent_fg, draw_app_header_themed, draw_neutral_btn_themed, draw_pill_btn,
    draw_tab_pills_themed,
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
                (16, "Ammqr OS 1.0 baseline".into(), "Verified"),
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
        self.clips.truncate(8);
        self.clip_selected = 0;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_diskcraft(
        &self,
        fb: &mut [u8; FB_LEN],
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
        ota_slot_b: bool,
    ) {
        let p_fg = accent_fg(pal.accent);
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::DiskCraft.icon_idx(), "Storage");

        fill_rounded_rect(fb, wx + 24, wy + 56, ww - 48, 108, 12.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 24, wy + 56, ww - 48, 108, 12.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 40, wy + 70, wx + ww - 40, "Internal Storage · 1.4 GB used of 64 GB", pal.ink_primary, 250);
        let bw = (ww - 80).max(160);
        let bx = wx + 40;
        let by = wy + 98;
        fill_rounded_rect(fb, bx, by, (bw * 16) / 100, 18, 5.0, if !ota_slot_b { pal.accent } else { pal.control_track }, 245);
        fill_rounded_rect(fb, bx + (bw * 17) / 100, by, (bw * 16) / 100, 18, 5.0, if ota_slot_b { pal.accent } else { pal.control_track }, 245);
        fill_rounded_rect(fb, bx + (bw * 34) / 100, by, (bw * 16) / 100, 18, 5.0, pal.status_green, 240);
        fill_rounded_rect(fb, bx + (bw * 51) / 100, by, (bw * 49) / 100, 18, 5.0, pal.input_bg, 240);
        text.draw_clipped(fb, FontKind::SansRegular, 11, bx, wy + 130, wx + ww - 36, "System   Applications   Documents   Available (62.6 GB)", pal.ink_secondary, 232);

        text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 26, wy + 182, wx + ww - 26, "Restore Points", pal.ink_primary, 248);
        let max_snaps = ((wh - 270) / 54).max(1) as usize;
        for (si, (ep, label, meta)) in self.snapshots.iter().take(max_snaps).enumerate() {
            let sy = wy + 206 + (si as i32) * 54;
            fill_rounded_rect(fb, wx + 24, sy, ww - 48, 46, 10.0, pal.card_bg, pal.card_alpha);
            draw_rounded_border(fb, wx + 24, sy, ww - 48, 46, 10.0, pal.card_border, pal.card_border_alpha);
            draw_icon_check(fb, (wx + 38) as f32, (sy + 18) as f32, pal.status_green, 245);
            text.draw(fb, FontKind::MonoRegular, 12, wx + 58, sy + 14, &format!("#{ep}"), pal.ink_secondary, 238);
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 108, sy + 14, wx + ww - 130, label, pal.ink_primary, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 11, wx + ww - 110, sy + 15, wx + ww - 34, meta, pal.ink_secondary, 232);
        }

        let s_hov = (wx + 224..=wx + 392).contains(&mx) && (wy + wh - 52..=wy + wh - 18).contains(&my);
        draw_pill_btn(fb, text, wx + 24, wy + wh - 52, 188, 34, "Create Restore Point", pal.accent, p_fg, None);
        draw_neutral_btn_themed(fb, text, pal, wx + 224, wy + wh - 52, 168, 34, "Switch System Slot", s_hov);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_clipvault(
        &self,
        fb: &mut [u8; FB_LEN],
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
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::ClipVault.icon_idx(), "Clipboard");

        if self.clips.is_empty() {
            let msg = "Clipboard is Empty";
            let mw = text.measure(FontKind::SansRegular, 14, msg);
            text.draw(fb, FontKind::SansRegular, 14, wx + (ww - mw) / 2, wy + wh / 2 - 12, msg, pal.ink_tertiary, 235);
        } else {
            let max_vis = ((wh - 124) / 58).max(1) as usize;
            for (ci, (tag, body)) in self.clips.iter().take(max_vis).enumerate() {
                let cy = wy + 58 + (ci as i32) * 58;
                let active = ci == self.clip_selected;
                let hov = (wx + 24..=wx + ww - 24).contains(&mx) && (cy..=cy + 50).contains(&my);
                fill_rounded_rect(
                    fb,
                    wx + 24,
                    cy,
                    ww - 48,
                    50,
                    10.0,
                    if active { pal.pill_active_bg } else if hov { pal.card_hover } else { pal.card_bg },
                    244,
                );
                draw_rounded_border(fb, wx + 24, cy, ww - 48, 50, 10.0, if active { pal.accent } else { pal.card_border }, if active { 145 } else { pal.card_border_alpha });
                text.draw(fb, FontKind::SansSemiBold, 11, wx + 38, cy + 18, tag, if active { pal.accent } else { pal.ink_secondary }, 240);
                text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 92, cy + 17, wx + ww - 42, body, pal.ink_primary, 250);
            }
        }

        let by = wy + wh - 52;
        let c_hov = (wx + 196..=wx + 336).contains(&mx) && (by..=by + 34).contains(&my);
        draw_pill_btn(fb, text, wx + 24, by, 160, 34, "Copy Selected", pal.accent, p_fg, None);
        draw_neutral_btn_themed(fb, text, pal, wx + 196, by, 140, 34, "Clear History", c_hov);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_archivebox(
        &self,
        fb: &mut [u8; FB_LEN],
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
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::ArchiveBox.icon_idx(), "Archive Utility");
        let tab_w = ((ww - 72) / 3).clamp(110, 186);
        draw_tab_pills_themed(fb, text, pal, wx + 24, wy + 52, tab_w, 10, &["Project.zip", "Photos.tar.zst", "Backup.rar"], Some(self.archive_idx), mx, my);

        let box_h = (wh - 160).max(110);
        fill_rounded_rect(fb, wx + 24, wy + 96, ww - 48, box_h, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 24, wy + 96, ww - 48, box_h, 11.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::SansSemiBold, 11, wx + 38, wy + 110, wx + ww - 38, "Contents", pal.ink_secondary, 238);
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
            let my_row = wy + 144 + (mi as i32) * 38;
            if my_row + 26 > wy + 96 + box_h {
                break;
            }
            if *is_dir {
                draw_icon_folder_sm(fb, wx + 40, my_row + 2, pal.accent, 242);
            } else {
                draw_icon_pkg_sm(fb, (wx + 47) as f32, (my_row + 8) as f32, pal.ink_secondary, 238);
            }
            text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 66, my_row, wx + ww - 140, path, pal.ink_primary, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 11, wx + ww - 120, my_row + 2, wx + ww - 34, meta, pal.ink_secondary, 232);
        }

        draw_pill_btn(fb, text, wx + 24, wy + wh - 52, 168, 34, "Extract Archive", pal.accent, p_fg, None);
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, wh: i32) -> (Option<String>, Option<String>, Option<String>, bool) {
        match app {
            AppId::DiskCraft => {
                if (wh - 54..=wh - 14).contains(&ry) {
                    if (24..=212).contains(&rx) {
                        let next_ep = self.snapshots.first().map(|s| s.0 + 1).unwrap_or(17);
                        self.snapshots.insert(0, (next_ep, "Manual restore point".into(), "Verified"));
                        self.snapshots.truncate(6);
                        return (Some(format!("Created restore point #{next_ep}")), None, None, false);
                    } else if (224..=392).contains(&rx) {
                        return (Some("Switched system slot".into()), None, None, true);
                    }
                }
            }
            AppId::ClipVault => {
                // Check bottom buttons FIRST so they are NEVER shadowed by list hitbox on short windows!
                if (wh - 54..=wh - 14).contains(&ry) {
                    if (24..=184).contains(&rx) {
                        if let Some((tag, txt)) = self.clips.get(self.clip_selected).cloned() {
                            if tag == "Cmd" {
                                return (Some("Copied & ran in Terminal".into()), Some(txt.clone()), Some(txt), false);
                            }
                            return (Some("Copied selection to Clipboard".into()), None, Some(txt), false);
                        }
                    } else if (196..=336).contains(&rx) && !self.clips.is_empty() {
                        self.clips.clear();
                        self.clip_selected = 0;
                        return (Some("Clipboard cleared".into()), None, None, false);
                    }
                } else if ry >= 58 && ry < wh - 66 && (24..=ww - 24).contains(&rx) {
                    let ci = ((ry - 58) / 58) as usize;
                    if ci < self.clips.len() {
                        self.clip_selected = ci;
                    }
                }
            }
            AppId::ArchiveBox => {
                let tab_w = ((ww - 72) / 3).clamp(110, 186);
                if (50..=84).contains(&ry) {
                    for ai in 0..3 {
                        let tx = 24 + (ai as i32) * (tab_w + 10);
                        if (tx..=tx + tab_w).contains(&rx) {
                            self.archive_idx = ai;
                        }
                    }
                } else if (wh - 54..=wh - 14).contains(&ry) && (24..=192).contains(&rx) {
                    let names = ["Project.zip", "Photos.tar.zst", "Backup.rar"];
                    let name = names[self.archive_idx.min(2)];
                    return (Some(format!("Extracted {name} to Downloads")), None, None, false);
                }
            }
            _ => {}
        }
        (None, None, None, false)
    }
}
