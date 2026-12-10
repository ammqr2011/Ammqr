// SPDX-License-Identifier: GPL-3.0-only

//! Modular Dispatcher for the 20 First-Party Ammqr OS v3.1 Sovereign Applications.

pub mod atlas_ui;
pub mod calc_engine;
pub mod calc_ui;
pub mod clock_math;
pub mod developer;
pub mod files_ui;
pub mod media_creative;
pub mod productivity;
pub mod security_net;
pub mod settings_ui;
pub mod setup_studio_ui;
pub mod system_utils;
pub mod wine_ui;

use ammqr_core::files_engine::FilesEngine;

use crate::app_registry::AppId;
use crate::gfx::{FB_LEN, ICON_ATLAS_LEN};
use crate::text::TextEngine;
use crate::theme::ThemePalette;

use self::developer::DeveloperState;
use self::media_creative::MediaCreativeState;
use self::productivity::ProductivityState;
use self::security_net::SecurityNetState;
use self::system_utils::SystemUtilsState;

pub struct AppEventResult {
    pub toast: Option<String>,
    pub shell_cmd: Option<String>,
    pub new_accent: Option<usize>,
    pub toggle_slot_b: bool,
    pub set_volume_pct: Option<u8>,
    pub copy_text: Option<String>,
    pub mark_dirty: bool,
}

pub struct ExtraAppsState {
    pub prod: ProductivityState,
    pub dev: DeveloperState,
    pub sec: SecurityNetState,
    pub media: MediaCreativeState,
    pub sys: SystemUtilsState,
}

impl ExtraAppsState {
    pub fn new() -> Self {
        Self {
            prod: ProductivityState::new(),
            dev: DeveloperState::new(),
            sec: SecurityNetState::new(),
            media: MediaCreativeState::new(),
            sys: SystemUtilsState::new(),
        }
    }

    pub fn tick(&mut self, dt_ms: u32, tick_ms: u64) {
        self.prod.tick(dt_ms);
        self.media.tick(tick_ms);
    }

    pub fn audio_state_word(&self, sonata_open: bool, master_vol_pct: u32) -> u32 {
        let playing = u32::from(sonata_open && self.media.audio_playing);
        let track = (self.media.audio_track as u32) & 0xF;
        let vol = ((self.media.audio_volume.min(100) * master_vol_pct.min(100)) / 100).min(100);
        playing | (track << 1) | (vol << 8)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        app: AppId,
        fb: &mut [u8; FB_LEN],
        blur: &[u8; FB_LEN],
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
        clock_hms: (u64, u64, u64),
        ota_slot_b: bool,
        files_engine: &FilesEngine,
        host_date: Option<(i32, u32, u32)>,
        host_utc_offset_min: i32,
        locale: usize,
    ) {
        match app {
            AppId::CodexNotes => self.prod.draw_codex_notes(fb, blur, text, pal, wx, wy, ww, wh, mx, my, clock_hms, locale),
            AppId::LedgerCalc => self.prod.draw_ledger_calc(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my, locale),
            AppId::Chronos => self.prod.draw_chronos(
                fb,
                text,
                atlas,
                atlas_ready,
                pal,
                wx,
                wy,
                ww,
                wh,
                mx,
                my,
                clock_hms,
                host_date,
                host_utc_offset_min,
                locale,
            ),
            AppId::FolioReader => self.prod.draw_folio_reader(fb, blur, text, pal, wx, wy, ww, wh, mx, my, files_engine, locale),
            AppId::Agenda => self.prod.draw_agenda(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my, tick_ms, locale),
            AppId::ForgeIde => self.dev.draw_forge_ide(fb, blur, text, pal, wx, wy, ww, wh, mx, my, tick_ms, None),
            AppId::GitGraph => self.dev.draw_forge_ide(fb, blur, text, pal, wx, wy, ww, wh, mx, my, tick_ms, Some(1)),
            AppId::HexLab => self.dev.draw_hexlab(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::ApiBench => self.dev.draw_apibench(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::SqlVault => self.dev.draw_sqlvault(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my, tick_ms),
            AppId::Keyring => self.sec.draw_keyring(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::PacketScope => self.sec.draw_packetscope(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my, tick_ms),
            AppId::AegisGuard => self.sec.draw_aegis_guard(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::PrismGallery => self.media.draw_prism_gallery(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::CanvasStudio => self.media.draw_canvas_studio(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::SonataAudio => self.media.draw_sonata_audio(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::DiskCraft => self.sys.draw_diskcraft(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my, ota_slot_b),
            AppId::ClipVault => self.sys.draw_clipvault(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            AppId::ArchiveBox => self.sys.draw_archivebox(fb, text, atlas, atlas_ready, pal, wx, wy, ww, wh, mx, my),
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn on_mouse_down(
        &mut self,
        app: AppId,
        rx: i32,
        ry: i32,
        ww: i32,
        wh: i32,
        tick_ms: u64,
        files_engine: &FilesEngine,
        host_date: Option<(i32, u32, u32)>,
        locale: usize,
    ) -> AppEventResult {
        let mut res = AppEventResult {
            toast: None,
            shell_cmd: None,
            new_accent: None,
            toggle_slot_b: false,
            set_volume_pct: None,
            copy_text: None,
            mark_dirty: false,
        };
        match app {
            AppId::CodexNotes | AppId::LedgerCalc | AppId::Chronos | AppId::FolioReader | AppId::Agenda => {
                let out = self.prod.on_mouse_down(app, rx, ry, ww, wh, files_engine, host_date, locale);
                res.toast = out.toast;
                res.mark_dirty = out.mark_dirty;
                if let Some(c) = out.copy_text {
                    self.sys.push_clip("CALC", c.clone());
                    res.copy_text = Some(c);
                }
            }
            AppId::ForgeIde | AppId::GitGraph | AppId::HexLab | AppId::ApiBench | AppId::SqlVault => {
                let (t, cmd) = self.dev.on_mouse_down(app, rx, ry, ww, wh);
                res.toast = t;
                res.shell_cmd = cmd;
            }
            AppId::Keyring | AppId::PacketScope | AppId::AegisGuard => {
                let (t, clip) = self.sec.on_mouse_down(app, rx, ry, ww, tick_ms);
                res.toast = t;
                if let Some(c) = clip {
                    self.sys.push_clip("SEC", c.clone());
                    res.copy_text = Some(c);
                }
            }
            AppId::PrismGallery | AppId::CanvasStudio | AppId::SonataAudio => {
                let (t, acc, vol) = self.media.on_mouse_down(app, rx, ry, ww, wh);
                res.toast = t;
                res.new_accent = acc;
                res.set_volume_pct = vol;
            }
            AppId::DiskCraft | AppId::ClipVault | AppId::ArchiveBox => {
                let (t, cmd, clip, slot) = self.sys.on_mouse_down(app, rx, ry, ww, wh);
                res.toast = t;
                res.shell_cmd = cmd;
                res.copy_text = clip;
                res.toggle_slot_b = slot;
            }
            _ => {}
        }
        res
    }

    pub fn on_mouse_wheel(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, wh: i32, delta_y: i32) {
        match app {
            AppId::CodexNotes | AppId::LedgerCalc | AppId::FolioReader | AppId::Agenda => {
                self.prod.on_mouse_wheel(app, rx, ry, ww, wh, delta_y);
            }
            AppId::ForgeIde | AppId::GitGraph | AppId::HexLab | AppId::SqlVault => {
                self.dev.on_mouse_wheel(app, rx, delta_y);
            }
            _ => {}
        }
    }

    pub fn on_mouse_move(&mut self, app: AppId, rx: i32, ry: i32) {
        match app {
            AppId::CanvasStudio => self.media.on_mouse_move(rx, ry),
            AppId::LedgerCalc => self.prod.on_mouse_move(app, rx, ry),
            _ => {}
        }
    }

    pub fn on_mouse_up(&mut self) {
        self.media.on_mouse_up();
        self.prod.on_mouse_up();
    }

    pub fn on_key_char(&mut self, app: AppId, ch: u32, locale: usize) -> bool {
        match app {
            AppId::CodexNotes | AppId::LedgerCalc | AppId::Agenda => self.prod.on_key_char(app, ch, locale),
            AppId::ForgeIde | AppId::SqlVault => self.dev.on_key_char(app, ch),
            AppId::CanvasStudio if ch == 0xE017 => self.media.undo_canvas(),
            _ => false,
        }
    }
}
