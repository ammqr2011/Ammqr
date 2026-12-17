// SPDX-License-Identifier: GPL-3.0-only

//! **Atlas v3 — Ladybird-Modeled Ultra-Simple Browser Chrome & `LibGfx` Display-List Painter**
//!
//! Modeled directly on `LadybirdBrowser/ladybird` (`UI/Qt/BrowserWindow`, `Tab`, `LocationEdit`):
//! - **Row 1 (34px):** Minimal top tab strip (`[Tab ×] [+]`) — zero tab-group/profile clutter.
//! - **Row 2 (40px):** Clean single toolbar (`[←] [→] [↻] [Direct Inline LocationEdit ★] [≡]`).
//! - **Direct Inline Address/Search Bar:** Click or press `Ctrl+L` to type directly in the bar
//!   with lightweight Ladybird autocomplete dropdown below (NO dark blocking modal!).
//! - **Authentic Full-Bleed Web Viewport:** Renders `atlas_web::PaintOp` display lists with true
//!   page background (`#FFFFFF` / custom), directional borders, gradients, soft shadows,
//!   `object-cover`/`object-contain` rounded images, Lucide vector icons, and interactive hits.

use ammqr_core::atlas_browser_state::{AtlasDrawerPanel, AtlasEcosystemV2, DevToolsTab};
use ammqr_core::atlas_engine::{AtlasBrowserEngine, AtlasTab, NetworkLogEntry, extract_display_domain, extract_reader_article};
use ammqr_core::atlas_web::{Display as WebDisplay, HitKind, InspectBox, PaintOp, Rgba, TextAlign};

use crate::gfx::{BottomCornerBackdrop, draw_aa_line, draw_progress_pie, draw_rounded_border, draw_soft_shadow, draw_sym_chevron_left, draw_sym_chevron_right, draw_sym_refresh, draw_sym_search_sm, draw_sym_spinner, fill_aa_circle, fill_rect_alpha, fill_rounded_rect, fill_vibrancy_glass};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::draw_toggle_themed;

const TAB_BAR_H: i32 = 34;
const NAV_BAR_H: i32 = 40;
const CHROME_TOP_H: i32 = TAB_BAR_H + NAV_BAR_H; // 74px total ultra-clean Ladybird chrome
const DEVTOOLS_DEFAULT_H: i32 = 268;
// Matches `DevToolsTab::ALL = [Elements, Network, Console, Doctor, Security, Settings]`
const DEVTOOLS_TAB_WIDTHS: [i32; 6] = [74, 72, 68, 106, 68, 68];

#[derive(Clone, Debug)]
pub struct AtlasContextMenu {
    pub rx: i32,
    pub ry: i32,
    pub hit_node_id: Option<usize>,
    pub hit_label: String,
    pub hit_href: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct AtlasAction {
    pub toast: Option<String>,
    pub launch_wine_exe: Option<String>,
    pub copy_text: Option<String>,
    pub open_files_dir: Option<String>,
    pub cancel_download_url: Option<String>,
}

/// Theme-adaptive palette for the Ladybird browser chrome ONLY (never alters webpage colors!).
/// Derived directly from the OS `ThemePalette` (`Day`, `Night`, `Midnight OLED`, `Forest`, `Canvas Warm`, `Nord`).
#[derive(Clone, Copy)]
struct ChromePalette {
    bar_bg: u32,
    bar_alpha: u8,
    tab_active_bg: u32,
    tab_idle_bg: u32,
    field_bg: u32,
    field_border: u32,
    field_border_a: u8,
    divider: u32,
    divider_a: u8,
    ink: u32,
    sub: u32,
    muted: u32,
    ink_on_accent: u32,
    menu_bg: u32,
    menu_hover: u32,
    start_bg: u32,
    start_card: u32,
    accent: u32,
    status_green: u32,
    status_amber: u32,
    status_red: u32,
    radius: f32,
    is_light: bool,
}

impl ChromePalette {
    fn from_theme(pal: &ThemePalette, private: bool) -> Self {
        if private {
            Self {
                bar_bg: 0x1A132B,
                bar_alpha: 246,
                tab_active_bg: 0x291E45,
                tab_idle_bg: 0x140E22,
                field_bg: 0x120D1F,
                field_border: 0x7C5CE6,
                field_border_a: 185,
                divider: 0x4A357A,
                divider_a: 190,
                ink: 0xF5F3FF,
                sub: 0xC4B5FD,
                muted: 0x9483B8,
                ink_on_accent: pal.ink_on_accent,
                menu_bg: 0x1D1530,
                menu_hover: 0x2E224D,
                start_bg: 0x130E20,
                start_card: 0x211838,
                accent: 0xA78BFA,
                status_green: pal.status_green,
                status_amber: pal.status_amber,
                status_red: pal.status_red,
                radius: pal.radius,
                is_light: false,
            }
        } else {
            Self {
                bar_bg: pal.sidebar_bg,
                bar_alpha: pal.window_alpha.max(228),
                tab_active_bg: if pal.is_light { 0xFFFFFF } else { pal.window_bg },
                tab_idle_bg: pal.pill_bg,
                field_bg: if pal.is_light { 0xFFFFFF } else { pal.input_bg },
                field_border: pal.card_border,
                field_border_a: if pal.is_light { 62 } else { pal.card_border_alpha.max(36) },
                divider: pal.divider,
                divider_a: if pal.is_light { 42 } else { pal.divider_alpha.max(28) },
                ink: pal.ink_primary,
                sub: pal.ink_secondary,
                muted: pal.ink_tertiary,
                ink_on_accent: pal.ink_on_accent,
                menu_bg: pal.card_bg,
                menu_hover: pal.card_hover,
                start_bg: pal.window_bg,
                start_card: pal.card_bg,
                accent: pal.accent,
                status_green: pal.status_green,
                status_amber: pal.status_amber,
                status_red: pal.status_red,
                radius: pal.radius,
                is_light: pal.is_light,
            }
        }
    }
}

pub struct AtlasAppState {
    pub engine: AtlasBrowserEngine,
    pub eco: AtlasEcosystemV2,
    /// True when the user is typing directly inside the Ladybird inline LocationEdit bar.
    pub url_bar_focused: bool,
    pub url_bar_select_all: bool,
    pub url_bar_text: String,
    pub autocomplete_idx: Option<usize>,
    /// True when the user clicked the centered search box on the clean Start Page.
    pub start_box_focused: bool,
    /// Single clean `[ ≡ ]` Ladybird menu popover toggle.
    pub menu_open: bool,
    /// Webpage right-click context menu (`Inspect Element`, `Network Monitor`, `Console`, etc.)
    pub ctx_menu: Option<AtlasContextMenu>,
    /// Chrome-style `[↖]` interactive Inspect Element hover/click picker!
    pub inspect_picker_active: bool,
    /// Currently selected DOM node ID in DevTools `Elements` inspector (highlighted live on page!).
    pub selected_inspect_node: Option<usize>,
    /// Network tab resource filter: `0=All, 1=Doc, 2=CSS, 3=Img, 4=JS, 5=Bin`
    pub network_filter: u8,
    /// Selected row index inside Network waterfall table.
    pub selected_net_idx: Option<usize>,
    /// Network right-side inspector sub-tab: `0=Headers, 1=Preview, 2=Timing`
    pub net_detail_tab: u8,
    /// Drag-resizable DevTools height (`176..=420`)
    pub devtools_h: i32,
    pub dragging_devtools: bool,
    /// DevTools `Elements` live inline CSS/text editor state
    pub elem_edit_active: bool,
    /// `0=color, 1=background, 2=font-size, 3=text`
    pub elem_edit_field: u8,
    pub elem_edit_buf: String,
    /// DevTools `Console` Up/Down command history
    pub console_history: Vec<String>,
    pub console_hist_pos: Option<usize>,
    pub last_light_mode: bool,
    pub last_locale: usize,
    pub last_window_h: i32,
    pub tick_ms: u64,
    pub devtools_scroll: usize,
    pub last_viewport_healed_count: u32,
    pub last_viewport_healed_samples: Vec<(u32, &'static str)>,
    /// Live Chromium Compat-Tab state (activated for `google.com`, `code.visualstudio.com`, heavy SPAs or manually!)
    pub compat_active: bool,
    pub compat_url: String,
    pub compat_gen: u32,
    pub compat_nav_cmd: u32, // 0=none, 1=back, 2=forward, 3=reload
    pub compat_viewport_rect_cached: (i32, i32, i32, i32),
    /// Bottom-left link hover URL preview & active Find-in-Page match cursor
    #[allow(dead_code)]
    pub hovered_href: String,
    pub find_active_idx: usize,
    pub find_total_matches: usize,
}

impl Default for AtlasAppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AtlasAppState {
    pub fn new() -> Self {
        Self {
            engine: AtlasBrowserEngine::new(),
            eco: AtlasEcosystemV2::new(),
            url_bar_focused: false,
            url_bar_select_all: false,
            url_bar_text: String::new(),
            autocomplete_idx: None,
            start_box_focused: false,
            menu_open: false,
            ctx_menu: None,
            inspect_picker_active: false,
            selected_inspect_node: None,
            network_filter: 0,
            selected_net_idx: None,
            net_detail_tab: 0,
            devtools_h: DEVTOOLS_DEFAULT_H,
            dragging_devtools: false,
            elem_edit_active: false,
            elem_edit_field: 0,
            elem_edit_buf: String::new(),
            console_history: Vec::new(),
            console_hist_pos: None,
            last_light_mode: false,
            last_locale: 0,
            last_window_h: 584,
            tick_ms: 0,
            devtools_scroll: 0,
            last_viewport_healed_count: 0,
            last_viewport_healed_samples: Vec::new(),
            compat_active: false,
            compat_url: String::new(),
            compat_gen: 0,
            compat_nav_cmd: 0,
            compat_viewport_rect_cached: (0, 0, 0, 0),
            hovered_href: String::new(),
            find_active_idx: 0,
            find_total_matches: 0,
        }
    }

    /// Exact viewport `(x, y, w, h)` for `CompatTabPortal` overlay inside the Atlas window.
    #[allow(dead_code)]
    pub fn compat_viewport_rect(&self, wx: i32, wy: i32, ww: i32, wh: i32) -> (i32, i32, i32, i32) {
        let dev_h = self.active_devtools_h(wh);
        let vw = self.viewport_width(ww);
        let vh = (wh - CHROME_TOP_H - dev_h).max(120);
        (wx + 1, wy + CHROME_TOP_H, (vw - 2).max(160), (vh - 2).max(120))
    }

    pub fn activate_compat_tab(&mut self, url: &str) {
        if url.starts_with("http://") || url.starts_with("https://") {
            self.compat_active = true;
            self.compat_url = url.to_string();
            self.compat_gen = self.compat_gen.wrapping_add(1);
            let tab = self.engine.current_mut();
            tab.url = url.to_string();
            tab.is_start_page = false;
            tab.is_loading = false;
            tab.tls_secure = url.starts_with("https://");
        }
    }

    pub fn deactivate_compat_tab(&mut self) {
        self.compat_active = false;
        self.compat_url.clear();
    }

    pub fn tick(&mut self, dt_ms: u32) {
        self.tick_ms = self.tick_ms.wrapping_add(dt_ms as u64);
        self.engine.tick_loading(dt_ms);
    }

    #[inline]
    fn visible_doc_h(&self, vh: i32) -> i32 {
        let zp = (self.eco.zoom_pct as i32).clamp(75, 150);
        ((vh * 100) / zp).max(80)
    }

    fn tab_width(&self, ww: i32) -> i32 {
        let tab_count = self.engine.tabs.len().max(1) as i32;
        let max_tabs_area = (ww - 130).max(180);
        172.min((max_tabs_area / tab_count).max(92))
    }

    pub fn has_floating_overlay(&self) -> bool {
        self.menu_open
            || self.ctx_menu.is_some()
            || self.engine.downloads_open
            || (self.url_bar_focused && !self.url_bar_text.is_empty())
    }

    fn hit_inspect_box(&self, doc_x: i32, doc_y: i32) -> Option<&InspectBox> {
        let mut best: Option<(i64, usize, &InspectBox)> = None;
        for (i, b) in self.engine.current().web_render.inspect_boxes.iter().enumerate() {
            if doc_x >= b.x && doc_x <= b.x + b.w && doc_y >= b.y && doc_y <= b.y + b.h {
                let area = (b.w.max(1) as i64) * (b.h.max(1) as i64);
                let replace = match best {
                    None => true,
                    Some((ba, bi, _)) => area < ba || (area == ba && i > bi),
                };
                if replace {
                    best = Some((area, i, b));
                }
            }
        }
        best.map(|(_, _, b)| b)
    }

    #[inline]
    pub fn active_devtools_h(&self, wh: i32) -> i32 {
        if self.engine.devtools_open {
            self.devtools_h.clamp(176, (wh - CHROME_TOP_H - 120).clamp(176, 420))
        } else {
            0
        }
    }

    pub fn on_mouse_move(&mut self, _x: i32, y: i32, _wx: i32, wy: i32, _ww: i32, wh: i32) {
        if self.dragging_devtools && self.engine.devtools_open {
            let ry = y - wy;
            let new_h = (wh - ry).clamp(176, (wh - CHROME_TOP_H - 120).clamp(176, 420));
            self.devtools_h = new_h;
        }
    }

    pub fn on_mouse_up(&mut self) {
        self.dragging_devtools = false;
    }

    /// Syncs `PartitionedCookieJar` <-> `AtlasJsV2` around JS execution on the live `web_dom`.
    pub fn run_js_on_active_tab(&mut self, code: &str, is_console: bool, ww: i32) -> String {
        let cur_url = self.engine.current().url.clone();
        let dom_host = extract_display_domain(&cur_url);
        let cookie_hdr = self.eco.active_cookie_jar().js_document_cookie(&dom_host, &dom_host);
        self.eco.js_v2.cookie_header = cookie_hdr;
        self.eco.js_v2.dom_dirty = false;
        let scaled_vw = ((self.viewport_width(ww) * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
        let out = {
            let web_dom = &mut self.engine.current_mut().web_dom;
            if is_console {
                self.eco.js_v2.eval_console(code, web_dom)
            } else {
                self.eco.js_v2.exec(code, web_dom).to_repr_string()
            }
        };
        let new_cookies: Vec<String> = std::mem::take(&mut self.eco.js_v2.pending_set_cookies);
        for sc in new_cookies {
            self.eco.active_cookie_jar_mut().apply_set_cookie(&dom_host, &dom_host, &sc);
        }
        if self.eco.js_v2.dom_dirty {
            self.engine.current_mut().relayout(scaled_vw);
            self.engine.enqueue_missing_assets_for_current();
            self.eco.js_v2.dom_dirty = false;
        }
        out
    }

    /// Right-click anywhere inside Atlas opens the Chrome/Safari-grade webpage context menu!
    pub fn on_right_click(&mut self, x: i32, y: i32, wx: i32, wy: i32, ww: i32, wh: i32) {
        self.menu_open = false;
        self.engine.downloads_open = false;
        self.url_bar_focused = false;
        self.start_box_focused = false;
        let rx = x - wx;
        let ry = y - wy;
        let dev_h = self.active_devtools_h(wh);
        let dr_w = self.right_drawer_w();
        if ry <= CHROME_TOP_H || ry >= wh - dev_h || rx >= ww - dr_w {
            self.ctx_menu = None;
            return;
        }
        let lx = (rx - 1).max(0);
        let ly = (ry - CHROME_TOP_H - 1).max(0);
        let zp = (self.eco.zoom_pct as i32).clamp(75, 150);
        let doc_x = (lx * 100) / zp;
        let doc_y = (ly * 100) / zp + self.engine.current().scroll_y;
        let (hit_node_id, hit_label) = if let Some(b) = self.hit_inspect_box(doc_x, doc_y) {
            let lbl = if let Some(ref id) = b.dom_id {
                format!("<{}#{}>", b.tag, id)
            } else if !b.class_preview.is_empty() {
                format!("<{}.{}>", b.tag, b.class_preview)
            } else {
                format!("<{}>", b.tag)
            };
            (Some(b.node_id), lbl)
        } else {
            (None, String::from("<body>"))
        };
        let hit_href = self
            .engine
            .current()
            .web_render
            .hit_targets
            .iter()
            .find(|h| {
                matches!(h.kind, HitKind::Link)
                    && doc_x >= h.x
                    && doc_x <= h.x + h.w
                    && doc_y >= h.y
                    && doc_y <= h.y + h.h
            })
            .and_then(|h| h.href.clone());
        let mw = 248;
        let item_count = if hit_href.is_some() { 10 } else { 8 };
        let mh = 12 + item_count * 29;
        let clamped_rx = rx.clamp(8, (ww - mw - 8).max(8));
        let clamped_ry = ry.clamp(CHROME_TOP_H + 4, (wh - mh - 8).max(CHROME_TOP_H + 4));
        self.ctx_menu = Some(AtlasContextMenu {
            rx: clamped_rx,
            ry: clamped_ry,
            hit_node_id,
            hit_label,
            hit_href,
        });
    }

    fn scroll_elements_to_node(&mut self, target_nid: usize) {
        let rows = self.engine.current().web_dom.devtools_dom_rows(180);
        if let Some(pos) = rows.iter().position(|r| r.node_id == target_nid) {
            self.devtools_scroll = pos.saturating_sub(3);
        }
    }

    pub fn is_toolbar_draggable_area(&self, rx: i32, ry: i32, ww: i32) -> bool {
        if ry > TAB_BAR_H {
            return false;
        }
        let tw = self.tab_width(ww);
        let tabs_end = 76 + (self.engine.tabs.len() as i32) * tw + 34;
        rx > tabs_end && rx < ww - 16
    }

    fn right_drawer_w(&self) -> i32 {
        if self.eco.active_drawer == AtlasDrawerPanel::None { 0 } else { 264 }
    }

    pub fn viewport_width(&self, ww: i32) -> i32 {
        let base = (ww - self.right_drawer_w() - 2).max(320);
        if self.eco.split_view.active && self.engine.tabs.len() >= 2 {
            (base / 2 - 2).max(260)
        } else {
            base
        }
    }

    pub fn is_text_focused(&self) -> bool {
        self.url_bar_focused
            || self.start_box_focused
            || self.engine.find_open
            || self.eco.console_focused
            || self.elem_edit_active
    }

    pub fn cursor_kind_at(&self, mx: i32, my: i32, wx: i32, wy: i32, ww: i32, wh: i32) -> u32 {
        let rx = mx - wx;
        let ry = my - wy;
        // Address bar -> I-beam (6)
        if (TAB_BAR_H + 6..=TAB_BAR_H + 34).contains(&ry) && (112..=ww - 188).contains(&rx) {
            return 6;
        }
        // Page viewport links -> pointer (5), inputs -> text (6)
        let dr_w = self.right_drawer_w();
        let dev_h = self.active_devtools_h(wh);
        let vx = wx + 1;
        let vy = wy + CHROME_TOP_H + 1;
        let vw = (ww - dr_w - 2).max(240);
        let vh = (wh - CHROME_TOP_H - 2 - dev_h).max(120);
        if mx >= vx && mx <= vx + vw && my >= vy && my <= vy + vh {
            let tab = self.engine.current();
            if !tab.is_start_page && !self.compat_active {
                let zp = (self.eco.zoom_pct as i32).clamp(75, 150);
                let doc_x = (((mx - vx) as i64) * 100 / (zp as i64)) as i32;
                let doc_y = tab.scroll_y + (((my - vy) as i64) * 100 / (zp as i64)) as i32;
                for h in tab.web_render.hit_targets.iter().rev() {
                    if doc_x >= h.x && doc_x <= h.x + h.w && doc_y >= h.y && doc_y <= h.y + h.h {
                        if matches!(h.kind, ammqr_core::atlas_web::HitKind::Input) {
                            return 6;
                        }
                        if h.href.is_some() || h.onclick.is_some() {
                            return 5;
                        }
                    }
                }
            }
        }
        0
    }

    pub fn relayout_visible(&mut self, ww: i32) {
        let vw = self.viewport_width(ww);
        let scaled_vw = ((vw * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
        let vh = self.engine.last_viewport_h.max(240);
        self.engine.last_viewport_w = scaled_vw;
        self.engine.current_mut().relayout_with_viewport(scaled_vw, vh);
        if self.eco.split_view.active && self.eco.split_view.secondary_tab_idx < self.engine.tabs.len() {
            let sec = self.eco.split_view.secondary_tab_idx;
            if sec != self.engine.active_tab {
                self.engine.tabs[sec].relayout_with_viewport(scaled_vw, vh);
            }
        }
        self.engine.enqueue_missing_assets_for_current();
    }

    pub fn toggle_split_view(&mut self, ww: i32) -> bool {
        self.eco.split_view.active = !self.eco.split_view.active;
        if self.eco.split_view.active && self.engine.tabs.len() < 2 {
            self.engine.new_tab();
            self.eco.split_view.secondary_tab_idx = self.engine.tabs.len() - 1;
            self.engine.active_tab = 0;
        }
        self.relayout_visible(ww);
        self.eco.split_view.active
    }

    pub fn navigate_smart(&mut self, raw: &str, ww: i32) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        // Handle `atlas://settings` cleanly by opening the Settings drawer / DevTools Settings tab!
        if trimmed.eq_ignore_ascii_case("atlas://settings") {
            self.url_bar_focused = false;
            self.url_bar_select_all = false;
            self.start_box_focused = false;
            self.menu_open = false;
            self.eco.active_drawer = AtlasDrawerPanel::Settings;
            self.relayout_visible(ww);
            return;
        }
        // Handle same-page `#anchor` or `currentBaseUrl#anchor` smooth scroll (including `#` -> top & percent-encoded IDs)!
        let cur_base = self.engine.current().url.split('#').next().unwrap_or("").trim_end_matches('/');
        let same_page_anchor: Option<String> = if let Some(a) = trimmed.strip_prefix('#') {
            Some(percent_decode_utf8(a))
        } else if let Some((base, frag)) = trimmed.split_once('#')
            && !cur_base.is_empty()
            && base.trim_end_matches('/').eq_ignore_ascii_case(cur_base)
        {
            Some(percent_decode_utf8(frag))
        } else {
            None
        };
        if let Some(anchor) = same_page_anchor {
            self.url_bar_focused = false;
            self.url_bar_select_all = false;
            self.start_box_focused = false;
            self.menu_open = false;
            if anchor.is_empty() {
                self.engine.current_mut().scroll_y = 0;
                return;
            }
            let target_y = self
                .engine
                .current()
                .web_render
                .anchor_offsets
                .get(&anchor)
                .copied()
                .or_else(|| {
                    self.engine.current().web_dom.get_element_by_id(&anchor).and_then(|nid| {
                        self.engine
                            .current()
                            .web_render
                            .hit_targets
                            .iter()
                            .find(|h| h.node_id == nid)
                            .map(|h| h.y)
                    })
                });
            if let Some(ty) = target_y {
                let dev_h = self.active_devtools_h(self.last_window_h);
                let vh = (self.last_window_h - CHROME_TOP_H - 2 - dev_h).max(160);
                let vis_doc = self.visible_doc_h(vh);
                let max_s = (self.engine.current().content_height - vis_doc).max(0);
                self.engine.current_mut().scroll_y = ty.clamp(0, max_s);
            }
            return;
        }
        self.url_bar_focused = false;
        self.url_bar_select_all = false;
        self.autocomplete_idx = None;
        self.start_box_focused = false;
        self.menu_open = false;
        self.ctx_menu = None;
        self.inspect_picker_active = false;
        self.selected_inspect_node = None;
        self.selected_net_idx = None;
        self.engine.command_bar_open = false;
        self.devtools_scroll = 0;

        // Resolve directly through selected SearchEngine (Google default — ZERO DuckDuckGo hijack!)
        let resolved = self.eco.resolve_smart_omnibox(trimmed);
        let should_compat = resolved.starts_with("http")
            && ammqr_core::atlas_browser_state::recommends_compat_tab(&resolved);
        let scaled_vw = ((self.viewport_width(ww) * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
        self.engine.navigate(&resolved, scaled_vw);
        if should_compat {
            self.compat_active = true;
            self.compat_url = resolved.clone();
            self.compat_gen = self.compat_gen.wrapping_add(1);
        } else {
            self.compat_active = false;
            self.compat_url.clear();
        }
        let title = self.engine.current().title.clone();
        let final_u = self.engine.current().url.clone();
        self.eco.record_visit(&title, &final_u);
    }

    fn focus_url_bar(&mut self) {
        self.menu_open = false;
        self.engine.downloads_open = false;
        self.start_box_focused = false;
        self.url_bar_focused = true;
        self.autocomplete_idx = None;
        let cur = self.engine.current();
        self.url_bar_text = if cur.is_start_page {
            String::new()
        } else if let Some(q) = extract_search_query_display(&cur.url) {
            q
        } else {
            cur.url.clone()
        };
        self.url_bar_select_all = !self.url_bar_text.is_empty();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        fb: &mut [u8],
        blur: &[u8],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        theme_pal: &ThemePalette,
        mx: i32,
        my: i32,
    ) {
        self.last_light_mode = theme_pal.is_light;
        self.last_window_h = wh;
        text.set_auto_heal_glyphs(self.eco.settings.auto_heal_glyphs);
        let pal = ChromePalette::from_theme(theme_pal, self.eco.private_window);
        let accent = pal.accent;

        // Auto-relayout if window width changed (e.g. Maximize / Snap / Corner Resize!)
        let expected_vw = ((self.viewport_width(ww) * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
        if !self.engine.current().is_start_page && (self.engine.last_viewport_w - expected_vw).abs() > 4 {
            self.relayout_visible(ww);
        }

        // Capture exact backdrop behind the two bottom rounded corners BEFORE drawing viewport/drawers
        // so scrolled webpages, DevTools & Settings NEVER poke sharp 90° square corners past `pal.radius`!
        let corners = BottomCornerBackdrop::capture(fb, wx, wy, ww, wh, pal.radius);

        // Clean frosted glass window frame matching OS Tri-Mode (`Day` / `Night` / `Midnight OLED` / `Forest` / `Canvas`)
        fill_vibrancy_glass(
            fb,
            blur,
            wx,
            wy,
            ww,
            wh,
            pal.radius,
            pal.bar_bg,
            pal.bar_alpha,
            theme_pal.border,
            theme_pal.border_alpha,
        );

        // 1. Minimal Ladybird Tab Strip (`34px`)
        self.draw_tab_strip(fb, text, wx, wy, ww, accent, pal, mx, my);

        // 2. Single Clean Navigation Toolbar (`40px`) + Direct DevTools (`</>`) & Settings (`⚙`) pills
        self.draw_nav_toolbar(fb, text, wx, wy + TAB_BAR_H, ww, accent, pal, mx, my);

        // Crisp 1px chrome bottom divider + Sleek Modern 2px Animated Loading Shimmer Progress Bar
        fill_rect_alpha(fb, wx + 1, wy + CHROME_TOP_H, ww - 2, 1, pal.divider, pal.divider_a);
        let cur_loading = self.engine.current().is_loading;
        let cur_prog = self.engine.current().load_progress;
        if cur_loading {
            let pw = (((ww - 2) as f32) * cur_prog.clamp(0.08, 0.96)) as i32;
            fill_rect_alpha(fb, wx + 1, wy + CHROME_TOP_H - 1, pw, 2, accent, 255);
            fill_rect_alpha(fb, (wx + 1 + pw - 22).max(wx + 1), wy + CHROME_TOP_H - 1, 22.min(pw), 2, 0xFFFFFF, 140);
        }

        // 3. Full-Bleed Web Viewport (wrapped in per-viewport glyph audit for 100% accurate Render Doctor!)
        let dr_w = self.right_drawer_w();
        let dev_h = self.active_devtools_h(wh);
        let vx = wx + 1;
        let vy = wy + CHROME_TOP_H + 1;
        let vw = (ww - dr_w - 2).max(240);
        let vh = (wh - CHROME_TOP_H - 2 - dev_h).max(120);
        self.engine.last_viewport_h = vh;
        self.compat_viewport_rect_cached = (vx, vy, vw, vh);

        text.begin_viewport_glyph_audit();
        if self.eco.split_view.active && self.engine.tabs.len() >= 2 && self.eco.split_view.secondary_tab_idx < self.engine.tabs.len() {
            let left_w = (vw / 2) - 1;
            let right_x = vx + left_w + 2;
            let right_w = vw - left_w - 2;
            let active_idx = self.engine.active_tab;
            let sec_idx = if self.eco.split_view.secondary_tab_idx == active_idx {
                (active_idx + 1) % self.engine.tabs.len()
            } else {
                self.eco.split_view.secondary_tab_idx
            };
            if self.engine.tabs[active_idx].is_start_page {
                self.draw_start_page(fb, text, vx, vy, left_w, vh, accent, pal, mx, my);
            } else {
                self.draw_web_viewport_for_tab(fb, text, active_idx, vx, vy, left_w, vh, accent, pal, mx, my);
            }
            fill_rect_alpha(fb, vx + left_w, vy, 2, vh, pal.divider, pal.divider_a);
            if self.engine.tabs[sec_idx].is_start_page {
                self.draw_start_page(fb, text, right_x, vy, right_w, vh, accent, pal, mx, my);
            } else {
                self.draw_web_viewport_for_tab(fb, text, sec_idx, right_x, vy, right_w, vh, accent, pal, mx, my);
            }
        } else if self.engine.current().is_start_page {
            self.draw_start_page(fb, text, vx, vy, vw, vh, accent, pal, mx, my);
        } else if self.engine.current().reader_mode {
            self.draw_reader_mode(fb, text, vx, vy, vw, vh, pal);
        } else if self.compat_active && !self.compat_url.is_empty() {
            // Sleek backdrop behind the seamless rootless Live Chromium Compat-Tab canvas overlay!
            fill_rect_alpha(fb, vx, vy, vw, vh, pal.start_bg, 255);
            let msg = if self.last_locale == 1 {
                "Canlı Chromium Motoru bağlanıyor..."
            } else {
                "Connecting Live Chromium Engine..."
            };
            let mw = text.measure(FontKind::SansSemiBold, 14, msg);
            text.draw(fb, FontKind::SansSemiBold, 14, vx + (vw - mw) / 2, vy + vh / 2 - 18, msg, pal.ink, 235);
            let uw = text.measure(FontKind::MonoRegular, 11, &self.compat_url).min(vw - 48);
            text.draw_clipped(
                fb,
                FontKind::MonoRegular,
                11,
                vx + (vw - uw) / 2,
                vy + vh / 2 + 6,
                vx + vw - 24,
                &self.compat_url,
                pal.muted,
                215,
            );
        } else {
            self.draw_web_viewport(fb, text, vx, vy, vw, vh, accent, pal, mx, my);
        }
        text.end_viewport_glyph_audit();
        self.last_viewport_healed_count = text.viewport_healed_count;
        self.last_viewport_healed_samples = text.viewport_healed_samples.clone();

        // 4. Optional Right Drawer (Bookmarks / History / Privacy / Atlas Settings)
        if dr_w > 0 {
            self.draw_right_drawer(fb, text, wx + ww - dr_w, vy, dr_w - 1, vh, accent, pal, theme_pal, mx, my);
        }

        // 5. Optional Bottom DevTools Drawer (Render Doctor / Elements / Console / Network / Settings / Security)
        if dev_h > 0 {
            self.draw_devtools_drawer(fb, text, wx + 1, wy + wh - dev_h, ww - 2, dev_h - 1, accent, pal, mx, my);
        }

        // Mask bottom-left & bottom-right corners back to backdrop so rounded frame is razor-clean!
        corners.restore_mask(fb);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_strip(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        accent: u32,
        pal: ChromePalette,
        mx: i32,
        my: i32,
    ) {
        let mut tx = wx + 76; // Clears macOS traffic lights cleanly
        let tab_w = self.tab_width(ww);
        let is_tr = self.last_locale == 1;

        for (i, tab) in self.engine.tabs.iter().enumerate() {
            let active = i == self.engine.active_tab;
            let tab_hov = mx >= tx && mx < tx + tab_w - 4 && my >= wy + 4 && my < wy + TAB_BAR_H;
            let close_hov = mx >= tx + tab_w - 24 && mx < tx + tab_w - 4 && my >= wy + 8 && my < wy + 28;
            if active {
                fill_rounded_rect(fb, tx, wy + 5, tab_w - 4, TAB_BAR_H - 5, 8.0, pal.tab_active_bg, 255);
                draw_rounded_border(fb, tx, wy + 5, tab_w - 4, TAB_BAR_H - 5, 8.0, pal.divider, pal.divider_a.max(60));
            } else {
                fill_rounded_rect(
                    fb,
                    tx,
                    wy + 7,
                    tab_w - 4,
                    TAB_BAR_H - 9,
                    7.0,
                    if tab_hov { pal.menu_hover } else { pal.tab_idle_bg },
                    if tab_hov { 220 } else { 155 },
                );
            }
            // Real site favicon (14x14 rounded RGBA from `tab.loaded_images`), animated spinner, or clean dot!
            let dot_col = if active { accent } else { pal.muted };
            if tab.is_loading {
                draw_sym_spinner(fb, (tx + 13) as f32, (wy + 18) as f32, 4.2, self.tick_ms, accent);
            } else if let Some(ref fav_url) = tab.web_render.favicon_url
                && let Some((iw, ih, rgba)) = tab.loaded_images.get(fav_url)
                && *iw > 0
                && *ih > 0
            {
                blit_web_image_clipped(
                    fb,
                    tx + 6,
                    wy + 11,
                    14,
                    14,
                    3,
                    *iw,
                    *ih,
                    rgba,
                    false,
                    tx + 4,
                    wy + 6,
                    tx + tab_w - 22,
                    wy + TAB_BAR_H - 2,
                );
            } else {
                fill_aa_circle(fb, (tx + 13) as f32, (wy + 18) as f32, 3.2, dot_col, 235);
            }
            let label = if tab.title.is_empty() || tab.title == "New Tab" {
                if is_tr { "Yeni Sekme" } else { "New Tab" }
            } else {
                tab.title.as_str()
            };
            text.draw_clipped(
                fb,
                if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                11,
                tx + 24,
                wy + 11,
                tx + tab_w - 28,
                label,
                if active { pal.ink } else { pal.sub },
                250,
            );
            if close_hov {
                fill_aa_circle(fb, (tx + tab_w - 15) as f32, (wy + 17) as f32, 7.5, pal.menu_hover, 235);
            }
            text.draw(fb, FontKind::SansRegular, 10, tx + tab_w - 18, wy + 11, "x", if close_hov { pal.ink } else { pal.muted }, 225);
            tx += tab_w;
        }

        // `+` New Tab button right beside last tab
        if tx + 28 < wx + ww - 12 {
            let plus_hov = mx >= tx + 2 && mx <= tx + 26 && my >= wy + 7 && my <= wy + 29;
            fill_rounded_rect(
                fb,
                tx + 2,
                wy + 7,
                24,
                22,
                6.0,
                if plus_hov { pal.menu_hover } else { pal.tab_idle_bg },
                if plus_hov { 240 } else { 175 },
            );
            text.draw(fb, FontKind::SansSemiBold, 14, tx + 9, wy + 9, "+", if plus_hov { pal.ink } else { pal.sub }, 245);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_nav_toolbar(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        wx: i32,
        y: i32,
        ww: i32,
        accent: u32,
        pal: ChromePalette,
        mx: i32,
        my: i32,
    ) {
        fill_rect_alpha(fb, wx + 1, y, ww - 2, NAV_BAR_H, pal.tab_active_bg, 255);
        let cur = self.engine.current();

        // Back / Forward / Reload-or-Stop (`wx + 12 .. wx + 102`) with tactile hover capsules
        let can_back = !cur.history_back.is_empty();
        let can_fwd = !cur.history_fwd.is_empty();
        let in_nav_y = my >= y + 6 && my <= y + 34;
        if can_back && in_nav_y && mx >= wx + 10 && mx <= wx + 38 {
            fill_rounded_rect(fb, wx + 11, y + 6, 26, 28, 7.0, pal.menu_hover, 220);
        }
        if can_fwd && in_nav_y && mx >= wx + 39 && mx <= wx + 66 {
            fill_rounded_rect(fb, wx + 39, y + 6, 26, 28, 7.0, pal.menu_hover, 220);
        }
        if in_nav_y && mx >= wx + 67 && mx <= wx + 98 {
            fill_rounded_rect(fb, wx + 69, y + 6, 26, 28, 7.0, pal.menu_hover, 220);
        }
        draw_sym_chevron_left(fb, (wx + 24) as f32, (y + 20) as f32, if can_back { pal.ink } else { pal.muted }, if can_back { 245 } else { 110 });
        draw_sym_chevron_right(fb, (wx + 52) as f32, (y + 20) as f32, if can_fwd { pal.ink } else { pal.muted }, if can_fwd { 245 } else { 110 });
        if cur.is_loading {
            draw_aa_line(fb, (wx + 77) as f32, (y + 15) as f32, (wx + 87) as f32, (y + 25) as f32, 1.5, pal.ink, 240);
            draw_aa_line(fb, (wx + 87) as f32, (y + 15) as f32, (wx + 77) as f32, (y + 25) as f32, 1.5, pal.ink, 240);
        } else {
            draw_sym_refresh(fb, (wx + 82) as f32, (y + 20) as f32, pal.sub, 235);
        }

        // Full-Width Clean Inline `LocationEdit` + `[↓ Downloads]` + `[⚡ Live]` + `[</> Inspect]` + `[⚙]` + `[ ≡ ]`
        let bar_x = wx + 104;
        let bar_w = (ww - 334).max(160);
        let bar_y = y + 6;
        let bar_h = 28;
        fill_rounded_rect(fb, bar_x, bar_y, bar_w, bar_h, 8.0, pal.field_bg, 255);
        if self.url_bar_focused {
            draw_rounded_border(fb, bar_x, bar_y, bar_w, bar_h, 8.0, accent, 240);
        } else {
            draw_rounded_border(fb, bar_x, bar_y, bar_w, bar_h, 8.0, pal.field_border, pal.field_border_a);
        }

        // Left icon inside address bar: animated loading spinner, green TLS dot, or search glass
        if cur.is_loading {
            draw_sym_spinner(fb, (bar_x + 14) as f32, (bar_y + 14) as f32, 5.0, self.tick_ms, accent);
        } else if cur.is_start_page || cur.url.starts_with("atlas://search") || self.url_bar_focused {
            draw_sym_search_sm(fb, (bar_x + 15) as f32, (bar_y + 14) as f32, pal.muted, 220);
        } else if cur.tls_secure {
            fill_aa_circle(fb, (bar_x + 14) as f32, (bar_y + 14) as f32, 4.0, pal.status_green, 240);
        } else {
            fill_aa_circle(fb, (bar_x + 14) as f32, (bar_y + 14) as f32, 4.0, pal.status_amber, 240);
        }

        // Inline editable URL / Search text (localized + right-tail scrolling so caret NEVER clips off-screen!)
        let is_tr = self.last_locale == 1;
        let top_bar_editing = self.url_bar_focused && !self.start_box_focused;
        let (mut display_txt, txt_col) = if top_bar_editing {
            if self.url_bar_text.is_empty() {
                (String::from("|"), pal.ink)
            } else if self.url_bar_select_all {
                (self.url_bar_text.clone(), pal.ink)
            } else {
                (format!("{}|", self.url_bar_text), pal.ink)
            }
        } else if cur.is_start_page {
            (
                String::from(if is_tr { "Web'de ara veya adres yaz..." } else { "Search the web or enter URL..." }),
                pal.muted,
            )
        } else if let Some(q) = extract_search_query_display(&cur.url) {
            (q, pal.ink)
        } else {
            let shown = cur
                .url
                .strip_prefix("https://")
                .unwrap_or(&cur.url)
                .trim_end_matches('/');
            (shown.to_string(), pal.ink)
        };
        let avail_url_w = (bar_w - 60).max(80);
        if top_bar_editing && text.measure(FontKind::SansRegular, 12, &display_txt) > avail_url_w {
            let chars: Vec<char> = display_txt.chars().collect();
            let mut start = 1usize;
            while start < chars.len() {
                let tail: String = chars[start..].iter().collect();
                if text.measure(FontKind::SansRegular, 12, &tail) <= avail_url_w {
                    display_txt = tail;
                    break;
                }
                start += 1;
            }
        }
        if top_bar_editing && self.url_bar_select_all && !self.url_bar_text.is_empty() {
            let sel_w = text.measure(FontKind::SansRegular, 12, &display_txt).min(avail_url_w);
            fill_rounded_rect(fb, bar_x + 26, bar_y + 4, sel_w + 6, 20, 4.0, accent, 82);
        }
        text.draw_clipped(
            fb,
            FontKind::SansRegular,
            12,
            bar_x + 28,
            bar_y + 7,
            bar_x + bar_w - 30,
            &display_txt,
            txt_col,
            252,
        );

        // Trailing toggleable bookmark star inside `LocationEdit`
        let is_bm = !cur.is_start_page && self.eco.bookmarks.iter().any(|b| b.url == cur.url);
        let star_hov = in_nav_y && mx >= bar_x + bar_w - 28 && mx <= bar_x + bar_w;
        if star_hov {
            fill_rounded_rect(fb, bar_x + bar_w - 26, bar_y + 3, 22, 22, 5.0, pal.menu_hover, 210);
        }
        let star_col = if is_bm { pal.status_amber } else if star_hov { pal.ink } else { pal.muted };
        draw_vector_star(fb, (bar_x + bar_w - 15) as f32, (bar_y + 14) as f32, 6.0, star_col, is_bm);

        // Toolbar Downloads button (`wx + ww - 222`, 28px) with active download badge/progress
        let dl_x = wx + ww - 222;
        let by = y + 6;
        let dl_hov = in_nav_y && mx >= dl_x && mx <= dl_x + 28;
        let has_active_dl = self.eco.downloads_v2.iter().any(|d| !d.complete);
        fill_rounded_rect(
            fb,
            dl_x,
            by,
            28,
            28,
            7.0,
            if self.engine.downloads_open { accent } else if dl_hov { pal.menu_hover } else { pal.tab_idle_bg },
            if self.engine.downloads_open { 242 } else if dl_hov { 235 } else { 165 },
        );
        let dl_col = if self.engine.downloads_open { pal.ink_on_accent } else if has_active_dl { accent } else { pal.ink };
        draw_aa_line(fb, (dl_x + 14) as f32, (by + 7) as f32, (dl_x + 14) as f32, (by + 17) as f32, 1.3, dl_col, 245);
        draw_aa_line(fb, (dl_x + 10) as f32, (by + 13) as f32, (dl_x + 14) as f32, (by + 18) as f32, 1.3, dl_col, 245);
        draw_aa_line(fb, (dl_x + 18) as f32, (by + 13) as f32, (dl_x + 14) as f32, (by + 18) as f32, 1.3, dl_col, 245);
        draw_aa_line(fb, (dl_x + 9) as f32, (by + 21) as f32, (dl_x + 19) as f32, (by + 21) as f32, 1.3, dl_col, 235);
        if !self.eco.downloads_v2.is_empty() {
            fill_aa_circle(fb, (dl_x + 23) as f32, (by + 5) as f32, 3.2, if has_active_dl { accent } else { pal.status_green }, 250);
        }

        // Toolbar Live Chromium Compat-Tab toggle (`wx + ww - 190`, 28px)
        let cp_x = wx + ww - 190;
        let cp_hov = in_nav_y && mx >= cp_x && mx <= cp_x + 28;
        fill_rounded_rect(
            fb,
            cp_x,
            by,
            28,
            28,
            7.0,
            if self.compat_active { pal.status_green } else if cp_hov { pal.menu_hover } else { pal.tab_idle_bg },
            if self.compat_active || cp_hov { 235 } else { 165 },
        );
        let cp_col = if self.compat_active { 0x052E16 } else { pal.ink };
        let cp_lbl = "CR";
        let cp_tw = text.measure(FontKind::MonoMedium, 9, cp_lbl);
        text.draw(fb, FontKind::MonoMedium, 9, cp_x + (28 - cp_tw) / 2, by + 9, cp_lbl, cp_col, 250);

        // Direct Chrome-grade `[ </> Inspect ]` DevTools pill with WCAG-AA `ink_on_accent`!
        let dt_x = wx + ww - 156;
        let dt_w = 80;
        let dt_hov = in_nav_y && mx >= dt_x && mx <= dt_x + dt_w;
        fill_rounded_rect(
            fb,
            dt_x,
            by,
            dt_w,
            28,
            7.0,
            if self.engine.devtools_open { accent } else if dt_hov { pal.menu_hover } else { pal.tab_idle_bg },
            if self.engine.devtools_open { 242 } else if dt_hov { 235 } else { 175 },
        );
        if !self.engine.devtools_open {
            draw_rounded_border(fb, dt_x, by, dt_w, 28, 7.0, pal.divider, pal.divider_a.max(45));
        }
        let dt_lbl = if is_tr { "</> İncele" } else { "</> Inspect" };
        let dt_tw = text.measure(FontKind::SansSemiBold, 10, dt_lbl);
        text.draw(
            fb,
            FontKind::SansSemiBold,
            10,
            dt_x + (dt_w - dt_tw) / 2,
            by + 8,
            dt_lbl,
            if self.engine.devtools_open { pal.ink_on_accent } else { pal.ink },
            250,
        );
        let issue_cnt = cur.failed_assets.len() + cur.web_render.diagnostics.iter().filter(|d| d.severity > 0).count();
        if issue_cnt > 0 || self.last_viewport_healed_count > 0 {
            let dot_c = if issue_cnt > 0 { pal.status_amber } else { pal.status_green };
            fill_aa_circle(fb, (dt_x + dt_w - 5) as f32, (by + 5) as f32, 3.0, dot_c, 250);
        }

        // Direct Atlas Settings button (crisp 8-tooth vector gear!) with WCAG-AA `ink_on_accent`!
        let st_x = wx + ww - 72;
        let st_open = self.eco.active_drawer == AtlasDrawerPanel::Settings;
        let st_hov = in_nav_y && mx >= st_x && mx <= st_x + 28;
        fill_rounded_rect(
            fb,
            st_x,
            by,
            28,
            28,
            7.0,
            if st_open { accent } else if st_hov { pal.menu_hover } else { pal.tab_idle_bg },
            if st_open { 242 } else if st_hov { 235 } else { 165 },
        );
        let gcol = if st_open { pal.ink_on_accent } else { pal.ink };
        draw_vector_gear(fb, (st_x + 14) as f32, (by + 14) as f32, 5.2, gcol, 245);

        // Far-right single clean `[ ≡ ]` Menu button
        let menu_x = wx + ww - 40;
        let menu_hov = in_nav_y && mx >= menu_x && mx <= menu_x + 28;
        if self.menu_open || menu_hov {
            fill_rounded_rect(fb, menu_x, by, 28, 28, 7.0, if self.menu_open { pal.tab_idle_bg } else { pal.menu_hover }, 235);
        }
        for row in 0..3 {
            fill_rect_alpha(fb, menu_x + 7, by + 9 + row * 5, 14, 2, pal.ink, 230);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_start_page(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        accent: u32,
        pal: ChromePalette,
        mx: i32,
        my: i32,
    ) {
        fill_rect_alpha(fb, vx, vy, vw, vh, pal.start_bg, 255);
        let cx = vx + vw / 2;
        let cy = vy + (vh / 2) - 108;

        let is_tr = self.last_locale == 1;
        let title = if self.eco.private_window {
            if is_tr { "Atlas Gizli" } else { "Atlas Private" }
        } else {
            "Atlas"
        };
        let tw = text.measure(FontKind::SansSemiBold, 34, title);
        text.draw(fb, FontKind::SansSemiBold, 34, cx - tw / 2, cy, title, pal.ink, 255);

        // Clean centered direct Search / URL Box
        let bar_w = 500.min(vw - 64);
        let bx = cx - bar_w / 2;
        let by = cy + 56;
        if !pal.is_light {
            draw_soft_shadow(fb, bx, by, bar_w, 44, 12.0);
        } else {
            fill_rounded_rect(fb, bx, by + 2, bar_w, 44, 12.0, 0x0F172A, 14);
        }
        fill_rounded_rect(fb, bx, by, bar_w, 44, 12.0, pal.field_bg, 255);
        draw_rounded_border(
            fb,
            bx,
            by,
            bar_w,
            44,
            12.0,
            if self.start_box_focused { accent } else { pal.field_border },
            if self.start_box_focused { 240 } else { pal.field_border_a.max(60) },
        );
        draw_sym_search_sm(fb, (bx + 18) as f32, (by + 22) as f32, pal.muted, 235);
        let (box_txt, box_col) = if self.start_box_focused {
            if self.url_bar_text.is_empty() {
                (String::from("|"), pal.ink)
            } else {
                (format!("{}|", self.url_bar_text), pal.ink)
            }
        } else {
            (
                String::from(if is_tr {
                    "Web'de ara veya adres yaz (ör. google.com)"
                } else {
                    "Search the web or enter URL (e.g. google.com, mbaai.com.tr)"
                }),
                pal.muted,
            )
        };
        text.draw_clipped(fb, FontKind::SansRegular, 13, bx + 38, by + 14, bx + bar_w - 18, &box_txt, box_col, 250);

        // Clean 5-Shortcut Minimal Row with tactile hover lift
        let count = self.eco.bookmarks.len().min(5);
        let gap = 18;
        let tile_w = 88;
        let total_w = (count as i32) * tile_w + ((count as i32) - 1) * gap;
        let fx0 = cx - total_w / 2;
        let fy = by + 68;
        let chip_cols = [0xC2410C, 0x0284C7, 0x64748B, 0x16A34A, 0x7C3AED];

        for (i, bm) in self.eco.bookmarks.iter().take(count).enumerate() {
            let x = fx0 + (i as i32) * (tile_w + gap);
            let tile_hov = mx >= x + 12 && mx <= x + 76 && my >= fy && my <= fy + 76;
            let col = chip_cols[i % chip_cols.len()];
            fill_rounded_rect(fb, x + 18, fy, 52, 52, 13.0, if tile_hov { pal.menu_hover } else { pal.start_card }, 255);
            draw_rounded_border(fb, x + 18, fy, 52, 52, 13.0, if tile_hov { accent } else { pal.divider }, if tile_hov { 200 } else { pal.divider_a.max(60) });
            let mw = text.measure(FontKind::SansSemiBold, 15, &bm.mono);
            text.draw(fb, FontKind::SansSemiBold, 15, x + 44 - mw / 2, fy + 17, &bm.mono, col, 252);
            let lw = text.measure(FontKind::SansRegular, 11, &bm.title);
            text.draw_clipped(fb, FontKind::SansRegular, 11, (x + 44 - lw / 2).max(x), fy + 60, x + tile_w, &bm.title, if tile_hov { pal.ink } else { pal.sub }, 245);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_web_viewport(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        accent: u32,
        pal: ChromePalette,
        mx: i32,
        my: i32,
    ) {
        self.draw_web_viewport_for_tab(fb, text, self.engine.active_tab, vx, vy, vw, vh, accent, pal, mx, my);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_web_viewport_for_tab(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        tab_idx: usize,
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        accent: u32,
        pal: ChromePalette,
        mx: i32,
        my: i32,
    ) {
        let tab = &self.engine.tabs[tab_idx.min(self.engine.tabs.len() - 1)];
        let scroll = tab.scroll_y;
        let render = &tab.web_render;
        let dark_override = self.eco.auto_dark_reader;
        let zp = (self.eco.zoom_pct as i32).clamp(75, 150);
        let sc = |v: i32| -> i32 { (v * zp) / 100 };

        // 1. Fill full viewport with authentic webpage background (pure `#FFFFFF` on light sites like `mbaai.com.tr`!)
        let canvas_bg = if dark_override && is_light_rgb(render.page_bg) {
            0x0F172A
        } else {
            render.page_bg.to_u32()
        };
        fill_rect_alpha(fb, vx, vy, vw, vh, canvas_bg, 255);

        let base_clip = (
            vx.max(0),
            vy.max(0),
            (vx + vw).min(crate::gfx::view_w() as i32),
            (vy + vh).min(crate::gfx::view_h() as i32),
        );
        let (mut clip_x0, mut clip_y0, mut clip_x1, mut clip_y1) = base_clip;
        let mut clip_stack: Vec<(i32, i32, i32, i32)> = Vec::new();
        let find_q = self.engine.find_query.trim().to_lowercase();
        let mut find_matches: usize = 0;

        // 2. Execute z-ordered `LibGfx` Display List (`PaintOp`) strictly clipped to viewport!
        for op in &render.paint_ops {
            match op {
                PaintOp::PushClip { x, y, w, h } => {
                    clip_stack.push((clip_x0, clip_y0, clip_x1, clip_y1));
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    clip_x0 = clip_x0.max(sx);
                    clip_y0 = clip_y0.max(sy);
                    clip_x1 = clip_x1.min(sx + sc(*w));
                    clip_y1 = clip_y1.min(sy + sc(*h));
                }
                PaintOp::PopClip => {
                    if let Some(prev) = clip_stack.pop() {
                        clip_x0 = prev.0;
                        clip_y0 = prev.1;
                        clip_x1 = prev.2;
                        clip_y1 = prev.3;
                    } else {
                        clip_x0 = base_clip.0;
                        clip_y0 = base_clip.1;
                        clip_x1 = base_clip.2;
                        clip_y1 = base_clip.3;
                    }
                }
                PaintOp::DrawSvgShape { x, y, w, h, kind, color } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w);
                    let sh = sc(*h);
                    let x0 = sx.min(sx + sw);
                    let x1 = sx.max(sx + sw);
                    let y0 = sy.min(sy + sh);
                    let y1 = sy.max(sy + sh);
                    if y1 < clip_y0 || y0 >= clip_y1 || x1 < clip_x0 || x0 >= clip_x1 {
                        continue;
                    }
                    match *kind {
                        0 => fill_rect_clipped(fb, sx, sy, sw, sh, *color, clip_x0, clip_y0, clip_x1, clip_y1),
                        1 => {
                            let r = (sw.min(sh) as f32) * 0.5;
                            let cx = (sx as f32) + (sw as f32) * 0.5;
                            let cy = (sy as f32) + (sh as f32) * 0.5;
                            if y0 >= clip_y0 && y1 <= clip_y1 && x0 >= clip_x0 && x1 <= clip_x1 {
                                fill_aa_circle(fb, cx, cy, r.max(1.0), color.to_u32(), color.a);
                            } else {
                                fill_rect_clipped(fb, sx, sy, sw, sh, *color, clip_x0, clip_y0, clip_x1, clip_y1);
                            }
                        }
                        _ => {
                            if y0 >= clip_y0 && y1 <= clip_y1 && x0 >= clip_x0 && x1 <= clip_x1 {
                                draw_aa_line(fb, sx as f32, sy as f32, (sx + sw) as f32, (sy + sh) as f32, 1.35, color.to_u32(), color.a);
                            }
                        }
                    }
                }
                PaintOp::FillRect { x, y, w, h, color } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w);
                    let sh = sc(*h);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    let c = maybe_dark_bg(*color, dark_override);
                    fill_rect_clipped(fb, sx, sy, sw, sh, c, clip_x0, clip_y0, clip_x1, clip_y1);
                }
                PaintOp::FillRoundedRect { x, y, w, h, radius, color } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w);
                    let sh = sc(*h);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    let c = maybe_dark_bg(*color, dark_override);
                    if sy >= clip_y0 && sy + sh <= clip_y1 && sx >= clip_x0 && sx + sw <= clip_x1 {
                        fill_rounded_rect(fb, sx, sy, sw, sh, sc(*radius) as f32, c.to_u32(), c.a);
                    } else {
                        fill_rect_clipped(fb, sx, sy, sw, sh, c, clip_x0, clip_y0, clip_x1, clip_y1);
                    }
                }
                PaintOp::FillLinearGradient { x, y, w, h, radius, from, to, horizontal } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w);
                    let sh = sc(*h);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    fill_gradient_clipped(fb, sx, sy, sw, sh, sc(*radius), *from, *to, *horizontal, clip_x0, clip_y0, clip_x1, clip_y1);
                }
                PaintOp::BoxShadow { x, y, w, h, radius, level } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w);
                    let sh = sc(*h);
                    if sy + sh + 8 < clip_y0 || sy - 4 >= clip_y1 || sx + sw + 8 < clip_x0 || sx - 4 >= clip_x1 {
                        continue;
                    }
                    let alpha = level.saturating_mul(10).min(28);
                    let ox = sx + 1;
                    let oy = sy + 2;
                    if oy >= clip_y0 && oy + sh <= clip_y1 && ox >= clip_x0 && ox + sw <= clip_x1 {
                        fill_rounded_rect(fb, ox, oy, sw, sh, sc(*radius) as f32, 0x0F172A, alpha);
                    }
                }
                PaintOp::StrokeRoundedBorder { x, y, w, h, radius, color, .. } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w);
                    let sh = sc(*h);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    if sy >= clip_y0 && sy + sh <= clip_y1 && sx >= clip_x0 && sx + sw <= clip_x1 {
                        draw_rounded_border(fb, sx, sy, sw, sh, sc(*radius) as f32, color.to_u32(), color.a);
                    } else {
                        fill_rect_clipped(fb, sx, sy, sw, 1, *color, clip_x0, clip_y0, clip_x1, clip_y1);
                        fill_rect_clipped(fb, sx, sy + sh - 1, sw, 1, *color, clip_x0, clip_y0, clip_x1, clip_y1);
                        fill_rect_clipped(fb, sx, sy, 1, sh, *color, clip_x0, clip_y0, clip_x1, clip_y1);
                        fill_rect_clipped(fb, sx + sw - 1, sy, 1, sh, *color, clip_x0, clip_y0, clip_x1, clip_y1);
                    }
                }
                PaintOp::BorderSide { x, y, w, h, color } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w).max(1);
                    let sh = sc(*h).max(1);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    fill_rect_clipped(fb, sx, sy, sw, sh, *color, clip_x0, clip_y0, clip_x1, clip_y1);
                }
                PaintOp::DrawText {
                    x,
                    y,
                    max_w,
                    text: txt,
                    color,
                    font_size,
                    bold,
                    monospace,
                    underline,
                    align,
                } => {
                    let sy = vy + sc(*y - scroll);
                    let fsz = (((*font_size as u32) * (zp as u32)) / 100).clamp(10, 42) as u16;
                    // Pixel-accurate Y clipping (never culls `y = 0` top-bar lines like `mbaai.com.tr`'s announcement strip!)
                    if sy + (fsz as i32) + 4 <= clip_y0 || sy >= clip_y1 {
                        continue;
                    }
                    text.set_clip_y(clip_y0, clip_y1);
                    let fk = if *monospace {
                        FontKind::MonoRegular
                    } else if *bold {
                        FontKind::WebSansBold
                    } else {
                        FontKind::WebSansRegular
                    };
                    let smw = sc(*max_w);
                    let need_measure = !matches!(align, TextAlign::Left) || *underline || !find_q.is_empty();
                    let measured = if need_measure { text.measure(fk, fsz, txt) } else { 0 };
                    let sx = match align {
                        TextAlign::Left => vx + sc(*x),
                        TextAlign::Center => vx + sc(*x) + ((smw - measured) / 2).max(0),
                        TextAlign::Right => vx + sc(*x) + (smw - measured).max(0),
                    };
                    let right_clip = (vx + sc(*x) + smw).min(clip_x1 - 2);
                    if !find_q.is_empty() && txt.to_lowercase().contains(&find_q) {
                        find_matches += 1;
                        fill_rect_clipped(fb, sx - 2, sy - 1, measured + 4, (fsz as i32) + 4, Rgba::from_hex_alpha(0xFACC15, 110), clip_x0, clip_y0, clip_x1, clip_y1);
                    }
                    let fg = if dark_override && !is_light_rgb(*color) { 0xE2E8F0 } else { color.to_u32() };
                    text.draw_clipped(fb, fk, fsz, sx, sy, right_clip, txt, fg, color.a);
                    text.clear_clip_y();
                    if *underline {
                        let uw = measured.min((right_clip - sx).max(0));
                        fill_rect_clipped(fb, sx, sy + (fsz as i32) + 2, uw, 1, Rgba::from_hex_alpha(fg, 190), clip_x0, clip_y0, clip_x1, clip_y1);
                    }
                }
                PaintOp::DrawImage {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    resolved_url,
                    alt,
                    object_cover,
                } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w).max(1);
                    let sh = sc(*h).max(1);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    if let Some((iw, ih, rgba)) = tab.loaded_images.get(resolved_url)
                        && *iw > 0
                        && *ih > 0
                    {
                        blit_web_image_clipped(
                            fb,
                            sx,
                            sy,
                            sw,
                            sh,
                            sc(*radius),
                            *iw,
                            *ih,
                            rgba,
                            *object_cover,
                            clip_x0,
                            clip_y0,
                            clip_x1,
                            clip_y1,
                        );
                    } else if alt.eq_ignore_ascii_case("google") && sw >= 120 && sh >= 36 {
                        // Crisp native multicolor vector Google wordmark before async SVG/PNG finishes (and on bare-metal!)
                        let letters = [
                            ("G", 0x4285F4u32),
                            ("o", 0xEA4335u32),
                            ("o", 0xFBBC05u32),
                            ("g", 0x4285F4u32),
                            ("l", 0x34A853u32),
                            ("e", 0xEA4335u32),
                        ];
                        let fsz = ((sh as f32) * 0.62).clamp(28.0, 44.0) as u16;
                        let total_w: i32 = letters.iter().map(|(ch, _)| text.measure(FontKind::SansSemiBold, fsz, ch)).sum();
                        let mut lx = sx + ((sw - total_w) / 2).max(0);
                        let ly = sy + ((sh - fsz as i32) / 2).max(0);
                        text.set_clip_y(clip_y0, clip_y1);
                        for (ch, col) in letters {
                            text.draw_clipped(fb, FontKind::SansSemiBold, fsz, lx, ly, clip_x1, ch, col, 255);
                            lx += text.measure(FontKind::SansSemiBold, fsz, ch);
                        }
                        text.clear_clip_y();
                    } else if !resolved_url.starts_with("svg://") {
                        // Subtle light skeleton while external image loads (<150ms); inline SVGs stay clean until rasterized!
                        fill_rect_clipped(fb, sx, sy, sw, sh, Rgba::rgb(0xEFECE7), clip_x0, clip_y0, clip_x1, clip_y1);
                        if sh >= 36 && !alt.is_empty() && sy + 12 >= clip_y0 && sy + 26 < clip_y1 {
                            text.draw_clipped(fb, FontKind::SansRegular, 11, sx + 10, sy + (sh / 2) - 6, (sx + sw - 8).min(clip_x1), alt, 0x78716C, 210);
                        }
                    }
                }
                PaintOp::DrawLucideIcon { x, y, size, name, color } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let ssz = sc(*size).max(10);
                    if sy < clip_y0 || sy + ssz > clip_y1 || sx < clip_x0 || sx + ssz > clip_x1 {
                        continue;
                    }
                    draw_lucide_glyph(fb, sx, sy, ssz, name, color.to_u32(), color.a);
                }
                PaintOp::DrawInput {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    field_key,
                    placeholder,
                    bg,
                    border,
                    color,
                } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w).max(24);
                    let sh = sc(*h).max(20);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    let focused = self.eco.form_state.focused_field.as_deref() == Some(field_key.as_str());
                    let typed = self.eco.form_state.value_of(field_key);
                    let shown = if !typed.is_empty() {
                        if focused { format!("{typed}|") } else { typed.to_string() }
                    } else if focused {
                        String::from("|")
                    } else {
                        placeholder.clone()
                    };
                    let vy0 = sy.max(clip_y0);
                    let vy1 = (sy + sh).min(clip_y1);
                    let vx0 = sx.max(clip_x0);
                    let vx1 = (sx + sw).min(clip_x1);
                    if vy1 > vy0 && vx1 > vx0 {
                        if sy >= clip_y0 && sy + sh <= clip_y1 {
                            if bg.a > 0 {
                                fill_rounded_rect(fb, sx, sy, sw, sh, sc(*radius) as f32, bg.to_u32(), bg.a);
                            }
                            if focused {
                                draw_rounded_border(fb, sx, sy, sw, sh, sc(*radius) as f32, accent, 235);
                            } else if border.a > 0 {
                                draw_rounded_border(fb, sx, sy, sw, sh, sc(*radius) as f32, border.to_u32(), border.a);
                            }
                        } else if bg.a > 0 {
                            fill_rect_alpha(fb, vx0, vy0, vx1 - vx0, vy1 - vy0, bg.to_u32(), bg.a);
                        }
                        let ty = sy + (sh - 14) / 2;
                        if ty >= clip_y0 && ty + 14 <= clip_y1 {
                            let col = if typed.is_empty() && !focused { 0x94A3B8 } else { color.to_u32() };
                            text.draw_clipped(fb, FontKind::WebSansRegular, 12, sx + 10, ty, (sx + sw - 8).min(clip_x1), &shown, col, 245);
                        }
                    }
                }
            }
        }

        // 2b. Live Chrome-Grade Element Inspector Box-Model Overlay (hover picker OR selected `Elements` node!)
        if tab_idx == self.engine.active_tab
            && self.engine.devtools_open
            && (self.inspect_picker_active || self.eco.devtools_tab == DevToolsTab::Elements)
        {
            let target_box: Option<&InspectBox> = if self.inspect_picker_active
                && mx >= vx
                && mx < vx + vw
                && my >= vy
                && my < vy + vh
            {
                let doc_x = ((mx - vx) * 100) / zp;
                let doc_y = ((my - vy) * 100) / zp + scroll;
                self.hit_inspect_box(doc_x, doc_y)
            } else if let Some(sel_nid) = self.selected_inspect_node {
                render.inspect_boxes.iter().find(|b| b.node_id == sel_nid)
            } else {
                None
            };
            if let Some(b) = target_box {
                let sx = vx + sc(b.x);
                let sy = vy + sc(b.y - scroll);
                let sw = sc(b.w).max(2);
                let sh = sc(b.h).max(2);
                if sy + sh >= clip_y0 && sy < clip_y1 && sx + sw >= clip_x0 && sx < clip_x1 {
                    // Subtle green padding band if padding exists
                    let pt = sc(b.pad[0]);
                    let pr = sc(b.pad[1]);
                    let pb = sc(b.pad[2]);
                    let pl = sc(b.pad[3]);
                    if pt + pr + pb + pl > 0 {
                        fill_rect_clipped(fb, sx, sy, sw, sh, Rgba::from_hex_alpha(0x22C55E, 52), clip_x0, clip_y0, clip_x1, clip_y1);
                        let ix = sx + pl;
                        let iy = sy + pt;
                        let iw = (sw - pl - pr).max(1);
                        let ih = (sh - pt - pb).max(1);
                        fill_rect_clipped(fb, ix, iy, iw, ih, Rgba::from_hex_alpha(0x38BDF8, 72), clip_x0, clip_y0, clip_x1, clip_y1);
                    } else {
                        fill_rect_clipped(fb, sx, sy, sw, sh, Rgba::from_hex_alpha(0x38BDF8, 64), clip_x0, clip_y0, clip_x1, clip_y1);
                    }
                    // Crisp 1px `#0EA5E9` outline
                    fill_rect_clipped(fb, sx, sy, sw, 1, Rgba::rgb(0x0EA5E9), clip_x0, clip_y0, clip_x1, clip_y1);
                    fill_rect_clipped(fb, sx, sy + sh - 1, sw, 1, Rgba::rgb(0x0EA5E9), clip_x0, clip_y0, clip_x1, clip_y1);
                    fill_rect_clipped(fb, sx, sy, 1, sh, Rgba::rgb(0x0EA5E9), clip_x0, clip_y0, clip_x1, clip_y1);
                    fill_rect_clipped(fb, sx + sw - 1, sy, 1, sh, Rgba::rgb(0x0EA5E9), clip_x0, clip_y0, clip_x1, clip_y1);

                    // Floating Chrome tooltip badge (`input.lsb · 122 × 30`)
                    let tag_badge = if let Some(ref id) = b.dom_id {
                        format!("{}#{} · {} × {}", b.tag, id, b.w, b.h)
                    } else if !b.class_preview.is_empty() {
                        format!("{}.{} · {} × {}", b.tag, b.class_preview, b.w, b.h)
                    } else {
                        format!("{} · {} × {}", b.tag, b.w, b.h)
                    };
                    let bw = (text.measure(FontKind::MonoMedium, 10, &tag_badge) + 14).min(vw - 12);
                    let bh = 20;
                    let bx_tip = sx.clamp(clip_x0 + 4, (clip_x1 - bw - 4).max(clip_x0 + 4));
                    let by_tip = if sy - bh - 4 >= clip_y0 {
                        sy - bh - 4
                    } else {
                        (sy + sh + 4).min(clip_y1 - bh - 4).max(clip_y0 + 2)
                    };
                    fill_rounded_rect(fb, bx_tip, by_tip, bw, bh, 5.0, 0x0F172A, 240);
                    draw_rounded_border(fb, bx_tip, by_tip, bw, bh, 5.0, 0x38BDF8, 220);
                    text.draw_clipped(fb, FontKind::MonoMedium, 10, bx_tip + 7, by_tip + 4, bx_tip + bw - 6, &tag_badge, 0xE0F2FE, 255);
                }
            }
        }

        // 3. Subtle Ladybird Vertical Scrollbar Thumb (zoom-accurate + hover highlight!)
        let vis_doc = self.visible_doc_h(vh);
        if tab.content_height > vis_doc + 12 && vh > 16 {
            let track_h = (vh - 12).max(28);
            let min_thumb = 24i64.min(track_h as i64);
            let thumb_h = ((vis_doc as i64 * track_h as i64) / tab.content_height.max(1) as i64)
                .clamp(min_thumb, track_h as i64) as i32;
            let max_scroll = (tab.content_height - vis_doc).max(1);
            let thumb_y = vy + 6 + ((scroll.clamp(0, max_scroll) as i64 * (track_h - thumb_h).max(0) as i64) / max_scroll as i64) as i32;
            let sb_hov = mx >= vx + vw - 14 && mx <= vx + vw && my >= vy && my <= vy + vh;
            fill_rounded_rect(
                fb,
                vx + vw - if sb_hov { 10 } else { 9 },
                thumb_y,
                if sb_hov { 6 } else { 5 },
                thumb_h,
                3.0,
                pal.muted,
                if sb_hov { 185 } else { 125 },
            );
        }

        // 3b. Bottom-Left Link Hover URL Preview Pill (Safari / Chrome style!)
        if mx >= vx && mx <= vx + vw && my >= vy && my <= vy + vh {
            let doc_x = (((mx - vx) as i64) * 100 / (zp as i64)) as i32;
            let doc_y = scroll + (((my - vy) as i64) * 100 / (zp as i64)) as i32;
            if let Some(href) = tab
                .web_render
                .hit_targets
                .iter()
                .rev()
                .find(|h| {
                    h.href.is_some()
                        && doc_x >= h.x
                        && doc_x <= h.x + h.w
                        && doc_y >= h.y
                        && doc_y <= h.y + h.h
                })
                .and_then(|h| h.href.as_deref())
            {
                let max_pw = (vw - 36).min(460);
                let pw = (text.measure(FontKind::MonoRegular, 10, href) + 18).min(max_pw);
                let ph = 20;
                let px = vx + 6;
                let py = vy + vh - ph - 4;
                fill_rounded_rect(fb, px, py, pw, ph, 5.0, pal.menu_bg, 240);
                draw_rounded_border(fb, px, py, pw, ph, 5.0, pal.divider, pal.divider_a.max(60));
                text.draw_clipped(
                    fb,
                    FontKind::MonoRegular,
                    10,
                    px + 8,
                    py + 4,
                    px + pw - 8,
                    href,
                    pal.sub,
                    245,
                );
            }
        }

        // 4. Floating `Ctrl+F` Find-in-Page Pill Overlay (native ThemePalette + localized!)
        if self.engine.find_open {
            let is_tr = self.last_locale == 1;
            let fw = 276.min(vw - 24);
            let fx = vx + vw - fw - 18;
            let fy = vy + 10;
            draw_soft_shadow(fb, fx, fy, fw, 34, 10.0);
            fill_rounded_rect(fb, fx, fy, fw, 34, 10.0, pal.menu_bg, 250);
            draw_rounded_border(fb, fx, fy, fw, 34, 10.0, accent, 220);
            let shown = if self.engine.find_query.is_empty() {
                String::from(if is_tr { "Sayfada bul... |" } else { "Find in page... |" })
            } else {
                format!("{}|", self.engine.find_query)
            };
            let badge = if self.engine.find_query.is_empty() {
                String::from("Esc")
            } else if is_tr {
                format!("{find_matches} eşleşme")
            } else {
                format!("{find_matches} hit")
            };
            let bw = text.measure(FontKind::MonoRegular, 10, &badge);
            text.draw_clipped(
                fb,
                FontKind::SansRegular,
                12,
                fx + 12,
                fy + 9,
                fx + fw - bw - 20,
                &shown,
                if self.engine.find_query.is_empty() { pal.muted } else { pal.ink },
                250,
            );
            text.draw(fb, FontKind::MonoRegular, 10, fx + fw - bw - 12, fy + 10, &badge, accent, 240);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_reader_mode(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        pal: ChromePalette,
    ) {
        fill_rect_alpha(fb, vx, vy, vw, vh, pal.start_bg, 255);
        let tab = self.engine.current();
        let art = extract_reader_article(&tab.dom, &tab.url);
        let col_w = 620.min(vw - 56);
        let cx = vx + (vw - col_w) / 2;
        let mut y = vy + 28 - tab.scroll_y;
        if y >= vy && y <= vy + vh - 28 {
            text.draw_clipped(fb, FontKind::SansSemiBold, 24, cx, y, cx + col_w, &art.title, pal.ink, 255);
        }
        y += 38;
        if y >= vy && y <= vy + vh - 2 {
            fill_rect_alpha(fb, cx, y, col_w, 1, pal.divider, 255);
        }
        y += 18;
        for (is_h, txt) in &art.blocks {
            if y > vy + vh - 24 {
                break;
            }
            if *is_h {
                if y >= vy {
                    text.draw_clipped(fb, FontKind::SansSemiBold, 16, cx, y, cx + col_w, txt, pal.ink, 250);
                }
                y += 28;
            } else {
                let max_chars = (col_w / 7).max(30) as usize;
                let mut line = String::new();
                for word in txt.split_whitespace() {
                    if !line.is_empty() && line.len() + 1 + word.len() > max_chars {
                        if y >= vy + 4 && y <= vy + vh - 18 {
                            text.draw_clipped(fb, FontKind::SansRegular, 13, cx, y, cx + col_w, &line, pal.sub, 245);
                        }
                        y += 22;
                        line.clear();
                    }
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(word);
                }
                if !line.is_empty() {
                    if y >= vy + 4 && y <= vy + vh - 18 {
                        text.draw_clipped(fb, FontKind::SansRegular, 13, cx, y, cx + col_w, &line, pal.sub, 245);
                    }
                    y += 28;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_right_drawer(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        accent: u32,
        pal: ChromePalette,
        theme_pal: &ThemePalette,
        mx: i32,
        my: i32,
    ) {
        let is_tr = self.last_locale == 1;
        fill_rect_alpha(fb, x, y, 1, h, pal.divider, pal.divider_a.max(40));
        fill_rect_alpha(fb, x + 1, y, w - 1, h, pal.bar_bg, 255);
        let title = match self.eco.active_drawer {
            AtlasDrawerPanel::Bookmarks => if is_tr { "Yer İmleri" } else { "Bookmarks" },
            AtlasDrawerPanel::History => if is_tr { "Geçmiş" } else { "History" },
            AtlasDrawerPanel::PrivacyShield => if is_tr { "Gizlilik Kalkanı" } else { "Privacy Shield" },
            AtlasDrawerPanel::Settings => if is_tr { "Atlas Ayarları" } else { "Atlas Settings" },
            _ => "Panel",
        };
        text.draw(fb, FontKind::SansSemiBold, 13, x + 14, y + 12, title, pal.ink, 255);
        let close_hov = mx >= x + w - 30 && mx <= x + w - 6 && my >= y + 6 && my <= y + 30;
        if close_hov {
            fill_rounded_rect(fb, x + w - 28, y + 8, 20, 20, 6.0, pal.menu_hover, 225);
        }
        text.draw(fb, FontKind::SansRegular, 12, x + w - 22, y + 12, "x", if close_hov { pal.ink } else { pal.muted }, 235);
        fill_rect_alpha(fb, x + 12, y + 36, w - 24, 1, pal.divider, pal.divider_a.max(40));

        let mut cy = y + 46;
        match self.eco.active_drawer {
            AtlasDrawerPanel::Bookmarks => {
                for bm in self.eco.bookmarks.iter().take(8) {
                    if cy + 42 > y + h - 4 { break; }
                    let hov = mx >= x + 12 && mx <= x + w - 12 && my >= cy && my <= cy + 42;
                    fill_rounded_rect(fb, x + 12, cy, w - 24, 42, 8.0, if hov { pal.menu_hover } else { pal.start_card }, 255);
                    draw_rounded_border(fb, x + 12, cy, w - 24, 42, 8.0, if hov { accent } else { pal.divider }, if hov { 160 } else { pal.divider_a.max(45) });
                    text.draw_clipped(fb, FontKind::SansSemiBold, 12, x + 22, cy + 7, x + w - 20, &bm.title, pal.ink, 250);
                    text.draw_clipped(fb, FontKind::MonoRegular, 9, x + 22, cy + 24, x + w - 20, &bm.url, pal.muted, 230);
                    cy += 48;
                }
            }
            AtlasDrawerPanel::History => {
                for h_it in self.eco.history.iter().take(7) {
                    if cy + 42 > y + h - 4 { break; }
                    let hov = mx >= x + 12 && mx <= x + w - 12 && my >= cy && my <= cy + 42;
                    fill_rounded_rect(fb, x + 12, cy, w - 24, 42, 8.0, if hov { pal.menu_hover } else { pal.start_card }, 255);
                    draw_rounded_border(fb, x + 12, cy, w - 24, 42, 8.0, if hov { accent } else { pal.divider }, if hov { 160 } else { pal.divider_a.max(45) });
                    text.draw_clipped(fb, FontKind::SansSemiBold, 11, x + 22, cy + 7, x + w - 20, &h_it.title, pal.ink, 250);
                    text.draw_clipped(fb, FontKind::MonoRegular, 9, x + 22, cy + 24, x + w - 20, &h_it.url, pal.muted, 230);
                    cy += 48;
                }
            }
            AtlasDrawerPanel::Settings => {
                let compact = h < 380;
                let row_h = if compact { 36 } else { 44 };
                let stride = if compact { 40 } else { 50 };
                let s = &self.eco.settings;
                // (label, subtitle, toggle_opt, is_zoom_row)
                let rows: [(&str, String, Option<bool>, bool); 6] = [
                    (
                        if is_tr { "'?' Glif Onarımı" } else { "Auto-Heal '?' Glyphs" },
                        if s.auto_heal_glyphs { if is_tr { "Aktif" } else { "Active" } } else { if is_tr { "Kapalı" } else { "Off" } }.into(),
                        Some(s.auto_heal_glyphs),
                        false,
                    ),
                    (
                        if is_tr { "Yerel SVG & WebP" } else { "Native SVG & WebP" },
                        if s.native_svg_webp { if is_tr { "Aktif" } else { "Active" } } else { if is_tr { "Kapalı" } else { "Off" } }.into(),
                        Some(s.native_svg_webp),
                        false,
                    ),
                    (
                        if is_tr { "Site Dili" } else { "Site Language" },
                        s.lang_label().into(),
                        None,
                        false,
                    ),
                    (
                        if is_tr { "Sayfa Yakınlaştırma" } else { "Page Zoom" },
                        format!("{}%", self.eco.zoom_pct),
                        None,
                        true,
                    ),
                    (
                        if is_tr { "Koyu Site Okuyucu" } else { "Dark Site Reader" },
                        if self.eco.auto_dark_reader { if is_tr { "Açık" } else { "On" } } else { if is_tr { "Özgün" } else { "Original" } }.into(),
                        Some(self.eco.auto_dark_reader),
                        false,
                    ),
                    (
                        if is_tr { "Arama Motoru" } else { "Search Engine" },
                        self.eco.search_engine.label().into(),
                        None,
                        false,
                    ),
                ];
                for (lbl, val, toggle_opt, is_zoom) in rows {
                    if cy + row_h <= y + h - 4 {
                        let hov = mx >= x + 12 && mx <= x + w - 12 && my >= cy && my <= cy + row_h;
                        fill_rounded_rect(fb, x + 12, cy, w - 24, row_h, 9.0, if hov { pal.menu_hover } else { pal.start_card }, 255);
                        draw_rounded_border(fb, x + 12, cy, w - 24, row_h, 9.0, if hov { accent } else { pal.divider }, if hov { 150 } else { pal.divider_a.max(45) });
                        let right_pad = if toggle_opt.is_some() { 58 } else if is_zoom { 72 } else { 20 };
                        text.draw_clipped(fb, FontKind::SansMedium, if compact { 10 } else { 11 }, x + 20, cy + if compact { 4 } else { 7 }, x + w - right_pad, lbl, pal.ink, 250);
                        text.draw_clipped(
                            fb,
                            FontKind::MonoRegular,
                            if compact { 9 } else { 10 },
                            x + 20,
                            cy + if compact { 19 } else { 24 },
                            x + w - right_pad,
                            &val,
                            if toggle_opt.unwrap_or(true) { accent } else { pal.muted },
                            240,
                        );
                        if let Some(on) = toggle_opt {
                            draw_toggle_themed(fb, theme_pal, x + w - 56, cy + (row_h - 22) / 2, on, accent);
                        } else if is_zoom {
                            // Explicit clickable `[-]` and `[+]` zoom pills!
                            let btn_y = cy + (row_h - 22) / 2;
                            let m_x = x + w - 68;
                            let p_x = x + w - 40;
                            let m_hov = mx >= m_x && mx <= m_x + 24 && my >= btn_y && my <= btn_y + 22;
                            let p_hov = mx >= p_x && mx <= p_x + 24 && my >= btn_y && my <= btn_y + 22;
                            fill_rounded_rect(fb, m_x, btn_y, 24, 22, 6.0, if m_hov { accent } else { pal.tab_idle_bg }, 240);
                            draw_rounded_border(fb, m_x, btn_y, 24, 22, 6.0, pal.divider, pal.divider_a.max(45));
                            text.draw(fb, FontKind::SansSemiBold, 13, m_x + 9, btn_y + 3, "-", if m_hov { pal.ink_on_accent } else { pal.ink }, 252);
                            fill_rounded_rect(fb, p_x, btn_y, 24, 22, 6.0, if p_hov { accent } else { pal.tab_idle_bg }, 240);
                            draw_rounded_border(fb, p_x, btn_y, 24, 22, 6.0, pal.divider, pal.divider_a.max(45));
                            text.draw(fb, FontKind::SansSemiBold, 13, p_x + 8, btn_y + 3, "+", if p_hov { pal.ink_on_accent } else { pal.ink }, 252);
                        }
                    }
                    cy += stride;
                }
                let btn_h = if compact { 28 } else { 34 };
                if cy + 4 + btn_h <= y + h - 4 {
                    let b_hov = mx >= x + 12 && mx <= x + w - 12 && my >= cy + 4 && my <= cy + 4 + btn_h;
                    fill_rounded_rect(fb, x + 12, cy + 4, w - 24, btn_h, 9.0, accent, if b_hov { 255 } else { 238 });
                    let bt = if is_tr { "Render Doctor'ı Aç (F12)" } else { "Open Render Doctor (F12)" };
                    let bw = text.measure(FontKind::SansSemiBold, if compact { 10 } else { 11 }, bt);
                    text.draw(fb, FontKind::SansSemiBold, if compact { 10 } else { 11 }, x + (w - bw) / 2, cy + 4 + (btn_h - 13) / 2, bt, pal.ink_on_accent, 255);
                }
            }
            _ => {
                let s1 = if is_tr {
                    format!("Engellenen İzleyici: {}", self.engine.current().trackers_blocked)
                } else {
                    format!("Trackers Blocked: {}", self.engine.current().trackers_blocked)
                };
                let s2 = if is_tr {
                    format!("Kalkan Düzeyi: {}", self.eco.privacy.level.label())
                } else {
                    format!("Shield Level: {}", self.eco.privacy.level.label())
                };
                text.draw(fb, FontKind::SansRegular, 12, x + 14, cy, &s1, pal.ink, 245);
                text.draw(fb, FontKind::SansRegular, 12, x + 14, cy + 24, &s2, pal.sub, 245);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_devtools_drawer(
        &self,
        fb: &mut [u8],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        accent: u32,
        pal: ChromePalette,
        mx: i32,
        my: i32,
    ) {
        let is_tr = self.last_locale == 1;
        fill_rect_alpha(fb, x, y, w, h, pal.bar_bg, 255);
        fill_rect_alpha(fb, x, y, w, 1, pal.divider, pal.divider_a.max(55));
        // Subtle drag-resize pill centered on top divider
        let pill_hov = (my - y).abs() <= 4 && mx >= x && mx <= x + w;
        fill_rounded_rect(
            fb,
            x + (w - 40) / 2,
            y + 1,
            40,
            3,
            1.5,
            if self.dragging_devtools || pill_hov { accent } else { pal.muted },
            if self.dragging_devtools || pill_hov { 220 } else { 110 },
        );

        // 1. Leftmost Chrome-style `[↖]` Inspect Element Picker toggle button (`x + 10 .. x + 36`)
        let pick_x = x + 10;
        let pick_y = y + 5;
        let pick_hov = mx >= pick_x && mx <= pick_x + 26 && my >= pick_y && my <= pick_y + 22;
        fill_rounded_rect(
            fb,
            pick_x,
            pick_y,
            26,
            22,
            6.0,
            if self.inspect_picker_active {
                accent
            } else if pick_hov {
                pal.menu_hover
            } else {
                pal.tab_idle_bg
            },
            if self.inspect_picker_active { 248 } else { 215 },
        );
        draw_rounded_border(
            fb,
            pick_x,
            pick_y,
            26,
            22,
            6.0,
            if self.inspect_picker_active { accent } else { pal.divider },
            if self.inspect_picker_active { 240 } else { pal.divider_a.max(45) },
        );
        let pcol = if self.inspect_picker_active { pal.ink_on_accent } else { pal.ink };
        // Crisp 1.5px vector inspect box + cursor arrow inside `[↖]`
        draw_rounded_border(fb, pick_x + 5, pick_y + 4, 11, 9, 2.0, pcol, 220);
        draw_aa_line(fb, (pick_x + 12) as f32, (pick_y + 10) as f32, (pick_x + 20) as f32, (pick_y + 17) as f32, 1.5, pcol, 245);
        draw_aa_line(fb, (pick_x + 12) as f32, (pick_y + 10) as f32, (pick_x + 17) as f32, (pick_y + 10) as f32, 1.4, pcol, 245);
        draw_aa_line(fb, (pick_x + 12) as f32, (pick_y + 10) as f32, (pick_x + 12) as f32, (pick_y + 15) as f32, 1.4, pcol, 245);

        // 2. Chrome DevTools Tabs (`Elements | Network | Console | Render Doctor | Security | Settings`)
        let mut tx = x + 42;
        let cur = self.engine.current();
        for (ti, dt) in DevToolsTab::ALL.iter().enumerate() {
            let act = self.eco.devtools_tab == *dt;
            let lw = DEVTOOLS_TAB_WIDTHS[ti];
            let hov = mx >= tx && mx <= tx + lw && my >= y + 5 && my <= y + 27;
            if act {
                fill_rounded_rect(fb, tx, y + 5, lw, 22, 6.0, pal.tab_active_bg, 255);
                draw_rounded_border(fb, tx, y + 5, lw, 22, 6.0, accent, 215);
            } else if hov {
                fill_rounded_rect(fb, tx, y + 5, lw, 22, 6.0, pal.menu_hover, 210);
            }
            let lbl = match dt {
                DevToolsTab::Elements => if is_tr { "Öğeler" } else { "Elements" },
                DevToolsTab::Network => if is_tr { "Ağ" } else { "Network" },
                DevToolsTab::Console => if is_tr { "Konsol" } else { "Console" },
                DevToolsTab::Doctor => if is_tr { "Render Doktoru" } else { "Render Doctor" },
                DevToolsTab::Security => if is_tr { "Güvenlik" } else { "Security" },
                DevToolsTab::Settings => if is_tr { "Ayarlar" } else { "Settings" },
            };
            let lbl_w = text.measure(FontKind::SansSemiBold, 11, lbl);
            text.draw_clipped(
                fb,
                FontKind::SansSemiBold,
                11,
                tx + ((lw - lbl_w) / 2).max(5),
                y + 10,
                tx + lw - 4,
                lbl,
                if act || hov { pal.ink } else { pal.muted },
                250,
            );
            tx += lw + 6;
        }
        // Subtle live telemetry pill right of tabs (`DOM: N · Req: M`)
        if tx + 150 < x + w - 40 {
            let stat = format!("DOM {} · Req {}", cur.web_dom.nodes.len(), cur.net_log.len());
            let sw = text.measure(FontKind::MonoRegular, 10, &stat);
            text.draw(fb, FontKind::MonoRegular, 10, x + w - 42 - sw, y + 10, &stat, pal.muted, 215);
        }
        // Close `×` button on far right of DevTools header!
        let close_hov = mx >= x + w - 34 && mx <= x + w - 8 && my >= y + 5 && my <= y + 27;
        fill_rounded_rect(fb, x + w - 32, y + 5, 22, 22, 6.0, if close_hov { pal.menu_hover } else { pal.tab_idle_bg }, 215);
        text.draw(fb, FontKind::SansSemiBold, 11, x + w - 24, y + 9, "x", pal.ink, 240);
        fill_rect_alpha(fb, x, y + 31, w, 1, pal.divider, pal.divider_a.max(45));

        let by = y + 36;
        let body_h = (h - 38).max(80);
        match self.eco.devtools_tab {
            DevToolsTab::Elements => {
                // Real Chrome 2-Pane Split: Left Scrollable Syntax-Colored DOM Tree | Right Computed Styles & Box Model!
                let split_x = x + ((w * 56) / 100).clamp(260, w - 210);
                fill_rect_alpha(fb, split_x, y + 32, 1, h - 32, pal.divider, pal.divider_a.max(50));

                // Left pane: scrollable DOM nodes
                let rows = cur.web_dom.devtools_dom_rows(180);
                let row_h = 17;
                let max_vis = ((body_h - 6) / row_h).max(4) as usize;
                let start_idx = self.devtools_scroll.min(rows.len().saturating_sub(max_vis));
                let tag_col = if pal.is_light { 0x0369A1 } else { 0x38BDF8 };
                let id_col = if pal.is_light { 0xB45309 } else { 0xFBBF24 };
                let cls_col = if pal.is_light { 0x6D28D9 } else { 0xC084FC };
                let txt_col = if pal.is_light { 0x334155 } else { 0xCBD5E1 };

                let active_sel = self.selected_inspect_node.or_else(|| {
                    cur.web_render
                        .inspect_boxes
                        .iter()
                        .find(|b| matches!(b.tag.as_str(), "h1" | "input" | "button" | "a" | "img"))
                        .or_else(|| cur.web_render.inspect_boxes.first())
                        .map(|b| b.node_id)
                });

                for (vi, row) in rows.iter().skip(start_idx).take(max_vis).enumerate() {
                    let ry = by + (vi as i32) * row_h;
                    let is_sel = active_sel == Some(row.node_id);
                    let hov = mx >= x + 4 && mx < split_x - 4 && my >= ry && my < ry + row_h;
                    if is_sel {
                        fill_rounded_rect(fb, x + 6, ry, split_x - x - 12, row_h - 1, 4.0, accent, if pal.is_light { 36 } else { 52 });
                        fill_rect_alpha(fb, x + 6, ry + 2, 2, row_h - 5, accent, 250);
                    } else if hov {
                        fill_rounded_rect(fb, x + 6, ry, split_x - x - 12, row_h - 1, 4.0, pal.menu_hover, 175);
                    }
                    let mut rx_cur = x + 12 + (row.depth as i32) * 11;
                    let max_r = split_x - 10;
                    if row.is_text {
                        let q = format!("\"{}\"", row.text_snippet);
                        text.draw_clipped(fb, FontKind::MonoRegular, 10, rx_cur, ry + 3, max_r, &q, txt_col, 235);
                    } else {
                        let open = format!("<{}", row.tag);
                        text.draw_clipped(fb, FontKind::MonoMedium, 10, rx_cur, ry + 3, max_r, &open, tag_col, 252);
                        rx_cur += text.measure(FontKind::MonoMedium, 10, &open);
                        if !row.id_attr.is_empty() && rx_cur < max_r - 12 {
                            let id_s = format!(" #{}", row.id_attr);
                            text.draw_clipped(fb, FontKind::MonoRegular, 10, rx_cur, ry + 3, max_r, &id_s, id_col, 248);
                            rx_cur += text.measure(FontKind::MonoRegular, 10, &id_s);
                        }
                        if !row.classes.is_empty() && rx_cur < max_r - 12 {
                            let cl_s = format!(" .{}", row.classes.replace(' ', "."));
                            text.draw_clipped(fb, FontKind::MonoRegular, 10, rx_cur, ry + 3, max_r, &cl_s, cls_col, 235);
                            rx_cur += text.measure(FontKind::MonoRegular, 10, &cl_s);
                        }
                        if rx_cur < max_r - 6 {
                            text.draw_clipped(fb, FontKind::MonoMedium, 10, rx_cur, ry + 3, max_r, ">", tag_col, 250);
                            rx_cur += text.measure(FontKind::MonoMedium, 10, ">");
                        }
                        if !row.text_snippet.is_empty() && rx_cur < max_r - 18 {
                            let sn = format!(" {} </{}>", row.text_snippet, row.tag);
                            text.draw_clipped(fb, FontKind::MonoRegular, 10, rx_cur, ry + 3, max_r, &sn, pal.muted, 225);
                        }
                    }
                }

                // Right pane: Concentric 4-Layer Box Model Diagram + Computed Styles + Live Inline Edit!
                let rx0 = split_x + 12;
                let rw = (x + w - rx0 - 10).max(160);
                let computed = active_sel.and_then(|nid| cur.web_render.inspect_boxes.iter().find(|b| b.node_id == nid));
                if let Some(b) = computed {
                    let sel_hdr = if let Some(ref id) = b.dom_id {
                        format!("{}#{}", b.tag, id)
                    } else if !b.class_preview.is_empty() {
                        format!("{}.{}", b.tag, b.class_preview)
                    } else {
                        format!("<{}>", b.tag)
                    };
                    text.draw_clipped(fb, FontKind::SansSemiBold, 11, rx0, by + 2, rx0 + rw, &sel_hdr, accent, 255);

                    // Concentric 4-Layer Chrome Box Model Diagram (Margin -> Border -> Padding -> Content)
                    let bm_y = by + 20;
                    let bm_h = 66;
                    // Layer 1: Margin (amber)
                    fill_rounded_rect(fb, rx0, bm_y, rw, bm_h, 6.0, 0xF97316, if pal.is_light { 42 } else { 52 });
                    draw_rounded_border(fb, rx0, bm_y, rw, bm_h, 6.0, 0xF97316, 150);
                    text.draw(fb, FontKind::MonoRegular, 8, rx0 + 5, bm_y + 2, "margin", 0xF97316, 220);
                    let mt = format!("{}", b.mar[0]);
                    let mb = format!("{}", b.mar[2]);
                    let ml = format!("{}", b.mar[3]);
                    let mr = format!("{}", b.mar[1]);
                    let mtw = text.measure(FontKind::MonoRegular, 8, &mt);
                    let mbw = text.measure(FontKind::MonoRegular, 8, &mb);
                    let mrw = text.measure(FontKind::MonoRegular, 8, &mr);
                    text.draw(fb, FontKind::MonoRegular, 8, rx0 + (rw - mtw) / 2, bm_y + 2, &mt, pal.ink, 230);
                    text.draw(fb, FontKind::MonoRegular, 8, rx0 + (rw - mbw) / 2, bm_y + bm_h - 10, &mb, pal.ink, 230);
                    text.draw(fb, FontKind::MonoRegular, 8, rx0 + 6, bm_y + bm_h / 2 - 4, &ml, pal.ink, 230);
                    text.draw(fb, FontKind::MonoRegular, 8, rx0 + rw - mrw - 6, bm_y + bm_h / 2 - 4, &mr, pal.ink, 230);

                    // Layer 2: Border (yellow)
                    let bd_x = rx0 + 22;
                    let bd_y = bm_y + 11;
                    let bd_w = (rw - 44).max(80);
                    let bd_h = bm_h - 22;
                    fill_rounded_rect(fb, bd_x, bd_y, bd_w, bd_h, 4.0, 0xEAB308, if pal.is_light { 38 } else { 44 });
                    draw_rounded_border(fb, bd_x, bd_y, bd_w, bd_h, 4.0, 0xEAB308, 155);

                    // Layer 3: Padding (emerald)
                    let pd_x = bd_x + 8;
                    let pd_y = bd_y + 4;
                    let pd_w = (bd_w - 16).max(64);
                    let pd_h = (bd_h - 8).max(28);
                    fill_rounded_rect(fb, pd_x, pd_y, pd_w, pd_h, 4.0, 0x22C55E, if pal.is_light { 44 } else { 52 });
                    draw_rounded_border(fb, pd_x, pd_y, pd_w, pd_h, 4.0, 0x22C55E, 165);
                    let pt = format!("{}", b.pad[0]);
                    let pl = format!("{}", b.pad[3]);
                    let pr = format!("{}", b.pad[1]);
                    let prw = text.measure(FontKind::MonoRegular, 8, &pr);
                    text.draw(fb, FontKind::MonoRegular, 8, pd_x + 4, pd_y + pd_h / 2 - 4, &pl, pal.ink, 230);
                    text.draw(fb, FontKind::MonoRegular, 8, pd_x + pd_w - prw - 4, pd_y + pd_h / 2 - 4, &pr, pal.ink, 230);
                    if pd_h >= 34 {
                        let ptw = text.measure(FontKind::MonoRegular, 8, &pt);
                        text.draw(fb, FontKind::MonoRegular, 8, pd_x + (pd_w - ptw) / 2, pd_y + 1, &pt, pal.ink, 220);
                    }

                    // Layer 4: Content W × H (sky blue)
                    let ct_x = pd_x + 20;
                    let ct_y = pd_y + 9;
                    let ct_w = (pd_w - 40).max(40);
                    let ct_h = (pd_h - 18).max(16);
                    fill_rounded_rect(fb, ct_x, ct_y, ct_w, ct_h, 3.0, 0x38BDF8, if pal.is_light { 76 } else { 84 });
                    draw_rounded_border(fb, ct_x, ct_y, ct_w, ct_h, 3.0, 0x38BDF8, 200);
                    let dim_s = format!("{} × {}", b.w, b.h);
                    let dsw = text.measure(FontKind::MonoMedium, 9, &dim_s);
                    text.draw_clipped(fb, FontKind::MonoMedium, 9, ct_x + ((ct_w - dsw) / 2).max(2), ct_y + ((ct_h - 11) / 2).max(1), ct_x + ct_w - 2, &dim_s, pal.ink, 255);

                    // Live Inline CSS / Text Edit Bar (click any pill to edit live!)
                    let ed_y = bm_y + bm_h + 6;
                    let edit_pills: [(&str, u8); 4] = [
                        ("color", 0),
                        ("bg", 1),
                        ("size", 2),
                        ("text", 3),
                    ];
                    let mut ex_p = rx0;
                    for (plbl, pfid) in edit_pills {
                        let active_f = self.elem_edit_active && self.elem_edit_field == pfid;
                        let pw_p = 44;
                        if ex_p + pw_p > rx0 + rw {
                            break;
                        }
                        let phov = mx >= ex_p && mx <= ex_p + pw_p && my >= ed_y && my <= ed_y + 18;
                        fill_rounded_rect(
                            fb,
                            ex_p,
                            ed_y,
                            pw_p,
                            18,
                            4.0,
                            if active_f { accent } else if phov { pal.menu_hover } else { pal.tab_idle_bg },
                            if active_f { 245 } else { 205 },
                        );
                        let lw = text.measure(FontKind::MonoMedium, 9, plbl);
                        text.draw(fb, FontKind::MonoMedium, 9, ex_p + (pw_p - lw) / 2, ed_y + 4, plbl, if active_f { pal.ink_on_accent } else { pal.ink }, 250);
                        ex_p += pw_p + 4;
                    }
                    let mut py_c = ed_y + 23;
                    if self.elem_edit_active && py_c + 22 <= y + h - 4 {
                        let prop_name = match self.elem_edit_field {
                            0 => "color",
                            1 => "background",
                            2 => "font-size",
                            _ => "text",
                        };
                        fill_rounded_rect(fb, rx0, py_c, rw, 21, 5.0, pal.field_bg, 255);
                        draw_rounded_border(fb, rx0, py_c, rw, 21, 5.0, accent, 230);
                        let ed_txt = format!("{prop_name}: {}|  [Enter]", self.elem_edit_buf);
                        text.draw_clipped(fb, FontKind::MonoRegular, 10, rx0 + 8, py_c + 5, rx0 + rw - 6, &ed_txt, pal.ink, 255);
                        py_c += 25;
                    }

                    let disp_str = match b.display {
                        WebDisplay::Block => "block",
                        WebDisplay::Inline => "inline",
                        WebDisplay::InlineBlock => "inline-block",
                        WebDisplay::Flex => "flex",
                        WebDisplay::InlineFlex => "inline-flex",
                        WebDisplay::Grid => "grid",
                        WebDisplay::Contents => "contents",
                        WebDisplay::None => "none",
                    };
                    let prop_rows: [(&str, String, Option<Rgba>); 6] = [
                        ("display", String::from(disp_str), None),
                        ("font", format!("Inter {}px · w{}", b.font_size, b.font_weight), None),
                        ("color", format!("#{:06X}", b.color.to_u32()), Some(b.color)),
                        (
                            "background",
                            match b.bg {
                                Some(c) if c.a > 0 => format!("#{:06X}", c.to_u32()),
                                _ => String::from("transparent"),
                            },
                            b.bg.filter(|c| c.a > 0),
                        ),
                        ("radius", format!("{}px", b.border_radius), None),
                        (
                            "attr",
                            b.href_or_src.clone().unwrap_or_else(|| {
                                if b.text_preview.is_empty() {
                                    String::from("—")
                                } else {
                                    format!("\"{}\"", b.text_preview)
                                }
                            }),
                            None,
                        ),
                    ];
                    for (k, val, swatch) in prop_rows {
                        if py_c + 15 > y + h - 4 {
                            break;
                        }
                        text.draw(fb, FontKind::MonoRegular, 10, rx0, py_c, k, pal.muted, 235);
                        let mut vx_c = rx0 + 78;
                        if let Some(sw) = swatch {
                            fill_rounded_rect(fb, vx_c, py_c + 1, 10, 10, 2.0, sw.to_u32(), 255);
                            draw_rounded_border(fb, vx_c, py_c + 1, 10, 10, 2.0, pal.divider, 180);
                            vx_c += 15;
                        }
                        text.draw_clipped(fb, FontKind::MonoMedium, 10, vx_c, py_c, rx0 + rw, &val, pal.ink, 248);
                        py_c += 17;
                    }
                } else {
                    let hint = if is_tr {
                        "Bir öğe seçin veya sol üstteki [↖] İncele aracını tıklayın."
                    } else {
                        "Click any DOM node or toggle [↖] Inspect Element on the page."
                    };
                    text.draw_clipped(fb, FontKind::SansRegular, 11, rx0, by + 16, rx0 + rw, hint, pal.muted, 230);
                }
            }
            DevToolsTab::Network => {
                // Real Chrome Network Waterfall Table: Filter Pills + Column Headers + Proportional Waterfall Bars!
                let filters: [(&str, u8); 6] = [
                    (if is_tr { "Tümü" } else { "All" }, 0),
                    ("Doc", 1),
                    ("CSS", 2),
                    ("Img", 3),
                    ("JS", 4),
                    ("Bin", 5),
                ];
                let mut fx = x + 12;
                for (flbl, fid) in filters {
                    let active = self.network_filter == fid;
                    let fw = 40;
                    let fhov = mx >= fx && mx <= fx + fw && my >= by && my <= by + 20;
                    fill_rounded_rect(
                        fb,
                        fx,
                        by,
                        fw,
                        20,
                        5.0,
                        if active { accent } else if fhov { pal.menu_hover } else { pal.tab_idle_bg },
                        if active { 242 } else { 195 },
                    );
                    let lw = text.measure(FontKind::SansSemiBold, 9, flbl);
                    text.draw(
                        fb,
                        FontKind::SansSemiBold,
                        9,
                        fx + (fw - lw) / 2,
                        by + 5,
                        flbl,
                        if active { pal.ink_on_accent } else { pal.ink },
                        250,
                    );
                    fx += fw + 5;
                }
                // `[Clear]` button
                let clr_x = fx + 4;
                let clr_w = 46;
                let clr_hov = mx >= clr_x && mx <= clr_x + clr_w && my >= by && my <= by + 20;
                fill_rounded_rect(fb, clr_x, by, clr_w, 20, 5.0, if clr_hov { pal.menu_hover } else { pal.tab_idle_bg }, 205);
                draw_rounded_border(fb, clr_x, by, clr_w, 20, 5.0, pal.divider, pal.divider_a.max(50));
                let clbl = if is_tr { "Temizle" } else { "Clear" };
                let clw = text.measure(FontKind::SansMedium, 9, clbl);
                text.draw(fb, FontKind::SansMedium, 9, clr_x + (clr_w - clw) / 2, by + 5, clbl, pal.sub, 240);

                // Filtered list & summary totals
                let filtered: Vec<&NetworkLogEntry> = cur
                    .net_log
                    .iter()
                    .filter(|r| matches_net_filter(r, self.network_filter))
                    .collect();
                let total_bytes: usize = filtered.iter().map(|r| r.bytes).sum();
                let max_end_ms: u32 = filtered
                    .iter()
                    .map(|r| r.start_ms.saturating_add(r.duration_ms.max(1)))
                    .max()
                    .unwrap_or(100)
                    .max(20);
                let summary = format!(
                    "{} req · {} · {} ms",
                    filtered.len(),
                    format_bytes_compact(total_bytes),
                    max_end_ms
                );
                let smw = text.measure(FontKind::MonoRegular, 10, &summary);
                text.draw(fb, FontKind::MonoRegular, 10, x + w - smw - 14, by + 4, &summary, pal.sub, 235);

                // Table & optional Right-Side Request Inspector (`Headers | Preview | Timing`)
                let sel_req = self.selected_net_idx.and_then(|si| filtered.get(si).copied());
                let split_net = sel_req.is_some() && w >= 620;
                let table_w = if split_net { ((w * 52) / 100).clamp(280, w - 260) } else { w - 16 };
                let table_right = x + 8 + table_w;

                // Table Column Headers (`by + 25 .. by + 43`)
                let hdr_y = by + 25;
                fill_rect_alpha(fb, x + 8, hdr_y, table_w, 18, pal.start_card, 235);
                fill_rect_alpha(fb, x + 8, hdr_y + 18, table_w, 1, pal.divider, pal.divider_a.max(45));
                let wf_w = if split_net { 0 } else { ((table_w * 24) / 100).clamp(110, 220) };
                let col_wf = table_right - wf_w - 6;
                let col_tm = if split_net { table_right - 52 } else { col_wf - 58 };
                let col_sz = col_tm - 62;
                let col_ty = col_sz - 40;
                let col_st = col_ty - 46;
                text.draw(fb, FontKind::SansSemiBold, 9, x + 14, hdr_y + 4, if is_tr { "Ad" } else { "Name" }, pal.muted, 240);
                text.draw(fb, FontKind::SansSemiBold, 9, col_st, hdr_y + 4, if is_tr { "Durum" } else { "Status" }, pal.muted, 240);
                text.draw(fb, FontKind::SansSemiBold, 9, col_ty, hdr_y + 4, if is_tr { "Tür" } else { "Type" }, pal.muted, 240);
                text.draw(fb, FontKind::SansSemiBold, 9, col_sz, hdr_y + 4, if is_tr { "Boyut" } else { "Size" }, pal.muted, 240);
                text.draw(fb, FontKind::SansSemiBold, 9, col_tm, hdr_y + 4, if is_tr { "Süre" } else { "Time" }, pal.muted, 240);
                if !split_net {
                    text.draw(fb, FontKind::SansSemiBold, 9, col_wf, hdr_y + 4, "Waterfall", pal.muted, 240);
                }

                // Scrollable Request Rows (`hdr_y + 20 .. y + h - 24`)
                let row_h = 18;
                let avail_rows_h = (y + h - 24 - (hdr_y + 20)).max(row_h);
                let max_vis = (avail_rows_h / row_h).max(1) as usize;
                let start_idx = self.devtools_scroll.min(filtered.len().saturating_sub(max_vis));
                for (vi, req) in filtered.iter().skip(start_idx).take(max_vis).enumerate() {
                    let abs_idx = start_idx + vi;
                    let ry = hdr_y + 20 + (vi as i32) * row_h;
                    let is_sel = self.selected_net_idx == Some(abs_idx);
                    let hov = mx >= x + 8 && mx <= table_right && my >= ry && my < ry + row_h;
                    if is_sel {
                        fill_rect_alpha(fb, x + 8, ry, table_w, row_h, accent, if pal.is_light { 36 } else { 54 });
                    } else if hov {
                        fill_rect_alpha(fb, x + 8, ry, table_w, row_h, pal.menu_hover, 185);
                    } else if vi % 2 == 1 {
                        fill_rect_alpha(fb, x + 8, ry, table_w, row_h, pal.start_card, 105);
                    }
                    let name = extract_net_name(&req.url);
                    let st_col = if req.blocked || req.status == 0 || req.status >= 400 {
                        pal.status_red
                    } else if req.status >= 300 {
                        pal.status_amber
                    } else {
                        pal.status_green
                    };
                    let st_txt = if req.blocked && req.status == 0 {
                        String::from("BLK")
                    } else if req.status == 0 {
                        String::from("ERR")
                    } else {
                        format!("{}", req.status)
                    };
                    let ty_col = match req.resource_type.as_str() {
                        "Doc" => 0x38BDF8,
                        "CSS" => 0xA78BFA,
                        "Img" => 0x34D399,
                        "JS" => 0xFBBF24,
                        "Bin" => 0x22D3EE,
                        _ => pal.muted,
                    };
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, ry + 3, col_st - 8, &name, if req.blocked { pal.status_red } else { pal.ink }, 248);
                    text.draw(fb, FontKind::MonoMedium, 10, col_st, ry + 3, &st_txt, st_col, 250);
                    text.draw(fb, FontKind::MonoRegular, 10, col_ty, ry + 3, &req.resource_type, ty_col, 240);
                    text.draw(fb, FontKind::MonoRegular, 10, col_sz, ry + 3, &format_bytes_compact(req.bytes), pal.sub, 235);
                    let tm_s = if req.duration_ms > 0 { format!("{}ms", req.duration_ms) } else { String::from("—") };
                    text.draw(fb, FontKind::MonoRegular, 10, col_tm, ry + 3, &tm_s, pal.sub, 235);

                    if !split_net {
                        // Proportional Waterfall Timing Bar
                        let track_x = col_wf;
                        let track_w = (wf_w - 6).max(40);
                        fill_rect_alpha(fb, track_x, ry + 8, track_w, 2, pal.divider, 60);
                        let bar_off = ((req.start_ms as i64 * track_w as i64) / max_end_ms as i64).clamp(0, (track_w - 6) as i64) as i32;
                        let bar_len = ((req.duration_ms.max(1) as i64 * track_w as i64) / max_end_ms as i64)
                            .clamp(6, (track_w - bar_off).max(6) as i64) as i32;
                        let bar_col = if req.blocked { pal.status_red } else { ty_col };
                        fill_rounded_rect(fb, track_x + bar_off, ry + 5, bar_len, 8, 3.0, bar_col, 232);
                    }
                }

                // Right-Side Request Inspector (`Headers | Preview | Timing`) when a row is selected!
                if split_net && let Some(req) = sel_req {
                    let ix = table_right + 8;
                    let iw = (x + w - ix - 8).max(200);
                    fill_rect_alpha(fb, table_right + 3, hdr_y, 1, (y + h - 24) - hdr_y, pal.divider, pal.divider_a.max(60));
                    fill_rect_alpha(fb, ix, hdr_y, iw, 20, pal.start_card, 240);
                    fill_rect_alpha(fb, ix, hdr_y + 20, iw, 1, pal.divider, pal.divider_a.max(45));

                    let sub_tabs: [(&str, u8); 3] = [
                        (if is_tr { "Başlıklar" } else { "Headers" }, 0),
                        (if is_tr { "Önizleme" } else { "Preview" }, 1),
                        (if is_tr { "Zamanlama" } else { "Timing" }, 2),
                    ];
                    let mut stx = ix + 4;
                    for (slbl, sid) in sub_tabs {
                        let sw = 66;
                        let act_s = self.net_detail_tab == sid;
                        if act_s {
                            fill_rounded_rect(fb, stx, hdr_y + 2, sw, 16, 4.0, accent, 235);
                        }
                        let lw = text.measure(FontKind::SansSemiBold, 9, slbl);
                        text.draw(fb, FontKind::SansSemiBold, 9, stx + (sw - lw) / 2, hdr_y + 5, slbl, if act_s { pal.ink_on_accent } else { pal.sub }, 250);
                        stx += sw + 4;
                    }
                    // Close inspector `[x]`
                    text.draw(fb, FontKind::SansSemiBold, 10, ix + iw - 14, hdr_y + 4, "x", pal.muted, 235);

                    let mut cy = hdr_y + 26;
                    let max_y = y + h - 26;
                    match self.net_detail_tab {
                        0 => {
                            // Headers tab: General + Response Headers + Request Headers
                            let gen_lines = [
                                format!("URL: {}", req.url),
                                format!("Status: {} {}  ·  Type: {}  ·  {}", req.method, req.status, if req.content_type.is_empty() { req.resource_type.as_str() } else { req.content_type.as_str() }, format_bytes_compact(req.bytes)),
                            ];
                            for gl in &gen_lines {
                                if cy + 14 > max_y { break; }
                                text.draw_clipped(fb, FontKind::MonoMedium, 9, ix + 6, cy, ix + iw - 4, gl, accent, 245);
                                cy += 14;
                            }
                            if cy + 14 <= max_y {
                                text.draw(fb, FontKind::SansSemiBold, 9, ix + 6, cy + 2, "Response Headers", pal.muted, 240);
                                cy += 15;
                            }
                            if req.resp_headers.is_empty() {
                                if cy + 14 <= max_y {
                                    text.draw(fb, FontKind::MonoRegular, 9, ix + 10, cy, "(no upstream response headers captured)", pal.muted, 210);
                                    cy += 14;
                                }
                            } else {
                                for (hk, hv) in &req.resp_headers {
                                    if cy + 13 > max_y { break; }
                                    let line = format!("{hk}: {hv}");
                                    text.draw_clipped(fb, FontKind::MonoRegular, 9, ix + 10, cy, ix + iw - 4, &line, pal.ink, 240);
                                    cy += 13;
                                }
                            }
                            if !req.req_headers.is_empty() && cy + 26 <= max_y {
                                cy += 3;
                                text.draw(fb, FontKind::SansSemiBold, 9, ix + 6, cy, "Request Headers", pal.muted, 240);
                                cy += 14;
                                for (hk, hv) in &req.req_headers {
                                    if cy + 13 > max_y { break; }
                                    let line = format!("{hk}: {hv}");
                                    text.draw_clipped(fb, FontKind::MonoRegular, 9, ix + 10, cy, ix + iw - 4, &line, pal.sub, 235);
                                    cy += 13;
                                }
                            }
                        }
                        1 => {
                            // Preview tab: formatted response body snippet or asset metadata
                            if req.response_preview.is_empty() {
                                let info = format!(
                                    "{} · {} · {} bytes",
                                    req.resource_type,
                                    if req.content_type.is_empty() { "binary/asset" } else { req.content_type.as_str() },
                                    req.bytes
                                );
                                text.draw_clipped(fb, FontKind::MonoRegular, 10, ix + 8, cy + 4, ix + iw - 6, &info, pal.sub, 235);
                            } else {
                                for ln in req.response_preview.lines().take(12) {
                                    if cy + 13 > max_y { break; }
                                    text.draw_clipped(fb, FontKind::MonoRegular, 9, ix + 8, cy, ix + iw - 4, ln, pal.ink, 242);
                                    cy += 13;
                                }
                            }
                        }
                        _ => {
                            // Timing tab: visual timing breakdown bar + metrics
                            let metrics = [
                                format!("Queued / Start Offset : {} ms", req.start_ms),
                                format!("Total Transfer Time   : {} ms", req.duration_ms),
                                format!("Protocol / Cache      : {} ({})", req.protocol, if req.from_cache { "cache" } else { "network" }),
                                format!("Transferred Payload   : {} ({} B)", format_bytes_compact(req.bytes), req.bytes),
                            ];
                            for m in &metrics {
                                if cy + 16 > max_y { break; }
                                text.draw_clipped(fb, FontKind::MonoRegular, 10, ix + 8, cy, ix + iw - 6, m, pal.ink, 245);
                                cy += 16;
                            }
                            if cy + 20 <= max_y {
                                let tw_bar = (iw - 20).max(60);
                                fill_rounded_rect(fb, ix + 8, cy + 6, tw_bar, 10, 4.0, pal.start_card, 240);
                                let off = ((req.start_ms as i64 * tw_bar as i64) / max_end_ms as i64).clamp(0, (tw_bar - 10) as i64) as i32;
                                let len = ((req.duration_ms.max(1) as i64 * tw_bar as i64) / max_end_ms as i64).clamp(10, (tw_bar - off).max(10) as i64) as i32;
                                fill_rounded_rect(fb, ix + 8 + off, cy + 6, len, 10, 4.0, accent, 245);
                            }
                        }
                    }
                }

                // Bottom URL Detail Footer (`y + h - 22`)
                let foot_y = y + h - 21;
                fill_rect_alpha(fb, x + 8, foot_y - 2, w - 16, 1, pal.divider, pal.divider_a.max(40));
                let detail = self
                    .selected_net_idx
                    .and_then(|si| filtered.get(si))
                    .map(|r| format!("{} {}  ·  {}  ·  {}  ·  {} ms", r.method, r.url, r.protocol, format_bytes_compact(r.bytes), r.duration_ms))
                    .unwrap_or_else(|| {
                        if is_tr {
                            String::from("Başlık ve önizleme için bir isteğe tıklayın · Kaydırmak için fare tekerleğini kullanın")
                        } else {
                            String::from("Click any request row to inspect Headers, Preview & Timing · Scroll wheel to browse")
                        }
                    });
                text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, foot_y + 2, x + w - 14, &detail, pal.muted, 235);
            }
            DevToolsTab::Doctor => {
                let svg_healed = cur.web_render.inline_svgs.len();
                let lucide_cnt = cur
                    .web_render
                    .paint_ops
                    .iter()
                    .filter(|op| matches!(op, PaintOp::DrawLucideIcon { .. }))
                    .count();
                let img_loaded = cur.loaded_images.len();
                let img_failed = cur.failed_assets.len();
                let glyph_healed = self.last_viewport_healed_count;
                let summary = format!(
                    "Render Doctor  ·  Auto-Heal '?': {} ({} healed)  ·  Img/WebP: {} ok / {} err  ·  SVGs: {}  ·  Lucide: {}",
                    if self.eco.settings.auto_heal_glyphs { "ON" } else { "OFF" },
                    glyph_healed,
                    img_loaded,
                    img_failed,
                    svg_healed,
                    lucide_cnt,
                );
                text.draw_clipped(fb, FontKind::MonoMedium, 10, x + 14, by + 2, x + w - 198, &summary, accent, 250);

                // Action pills: `[Heal: ON]` & `[Fix & Reload]` (centered text + WCAG-AA contrast!)
                let heal_on = self.eco.settings.auto_heal_glyphs;
                let hl_lbl = if heal_on { "Heal: ON" } else { "Heal: OFF" };
                fill_rounded_rect(fb, x + w - 188, by - 1, 84, 22, 6.0, if heal_on { pal.status_green } else { pal.tab_idle_bg }, 240);
                let hlw = text.measure(FontKind::SansSemiBold, 9, hl_lbl);
                text.draw(fb, FontKind::SansSemiBold, 9, x + w - 188 + (84 - hlw) / 2, by + 4, hl_lbl, if heal_on { 0x052E16 } else { pal.ink }, 255);

                let fr_lbl = if is_tr { "Onar & Yenile" } else { "Fix & Reload" };
                fill_rounded_rect(fb, x + w - 98, by - 1, 86, 22, 6.0, accent, 242);
                let frw = text.measure(FontKind::SansSemiBold, 9, fr_lbl);
                text.draw(fb, FontKind::SansSemiBold, 9, x + w - 98 + (86 - frw) / 2, by + 4, fr_lbl, pal.ink_on_accent, 255);

                let mut diag_rows: Vec<(u32, String)> = Vec::new();
                for &(cp, strat) in &self.last_viewport_healed_samples {
                    diag_rows.push((pal.status_green, format!("[HEALED GLYPH] U+{cp:04X} (would render '?') -> resolved via {strat}")));
                }
                for (u, reason) in &cur.failed_assets {
                    diag_rows.push((pal.status_amber, format!("[ASSET ERROR] {reason} -> {u}")));
                }
                for diag in &cur.web_render.diagnostics {
                    let col = if diag.auto_healed { pal.status_green } else if diag.severity >= 2 { pal.status_red } else { pal.status_amber };
                    let tag = if diag.auto_healed { "HEALED" } else { "AUDIT" };
                    diag_rows.push((col, format!("[{tag} · {}] {} — {}", diag.kind, diag.element, diag.detail)));
                }
                let max_vis_rows = ((h - 68) / 17).max(4) as usize;
                let mut row_y = by + 26;
                if diag_rows.is_empty() {
                    let ok_msg = if is_tr {
                        "Tüm glifler, SVG'ler, WebP görselleri ve CSS kutuları doğrulandı (0 çözülmemiş '?' karakteri)."
                    } else {
                        "All glyphs, SVGs, WebP images & CSS boxes verified clean (0 unresolved '?' characters)."
                    };
                    text.draw_clipped(fb, FontKind::SansMedium, 11, x + 14, row_y + 4, x + w - 16, ok_msg, pal.status_green, 248);
                } else {
                    let start_idx = self.devtools_scroll.min(diag_rows.len().saturating_sub(max_vis_rows));
                    for (col, msg) in diag_rows.iter().skip(start_idx).take(max_vis_rows) {
                        text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, row_y, x + w - 16, msg, *col, 245);
                        row_y += 17;
                    }
                }
            }
            DevToolsTab::Settings => {
                let s = &self.eco.settings;
                let items = [
                    (format!("1. Auto-Heal Missing '?' Glyphs: {}", if s.auto_heal_glyphs { "Enabled (JetBrainsMono + Vector)" } else { "Disabled" }), s.auto_heal_glyphs),
                    (format!("2. Native SVG & WebP Rasterizer: {}", if s.native_svg_webp { "Enabled" } else { "Disabled" }), s.native_svg_webp),
                    (format!("3. Accept-Language Header: {}  (click to cycle)", s.lang_label()), true),
                    (format!("4. Page Zoom: {}%  (click to cycle 90/100/110/125%)", self.eco.zoom_pct), true),
                    (format!("5. Dark Site Reader: {}", if self.eco.auto_dark_reader { "Forced Dark" } else { "Authentic Site Colors" }), self.eco.auto_dark_reader),
                    (format!("6. Tracker Shield & Search: {} · {}", self.eco.privacy.level.label(), self.eco.search_engine.label()), true),
                ];
                for (i, (line, on)) in items.iter().enumerate() {
                    let ry = by + (i as i32) * 24;
                    let hov = mx >= x + 12 && mx <= x + w - 12 && my >= ry && my <= ry + 21;
                    fill_rounded_rect(fb, x + 12, ry, w - 24, 21, 5.0, if hov { pal.menu_hover } else { pal.start_card }, 240);
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 20, ry + 4, x + w - 22, line, if *on { pal.ink } else { pal.muted }, 248);
                }
            }
            DevToolsTab::Console => {
                // Console mini toolbar (`[Clear]`, history count, live web_dom badge)
                let clr_w = 50;
                let clr_hov = mx >= x + 12 && mx <= x + 12 + clr_w && my >= by && my <= by + 18;
                fill_rounded_rect(fb, x + 12, by, clr_w, 18, 5.0, if clr_hov { pal.menu_hover } else { pal.tab_idle_bg }, 215);
                draw_rounded_border(fb, x + 12, by, clr_w, 18, 5.0, pal.divider, pal.divider_a.max(45));
                let clbl = if is_tr { "Temizle" } else { "Clear" };
                let clw = text.measure(FontKind::SansMedium, 9, clbl);
                text.draw(fb, FontKind::SansMedium, 9, x + 12 + (clr_w - clw) / 2, by + 4, clbl, pal.sub, 240);
                let hint = format!(
                    "AtlasJsV2 (live web_dom · ↑↓ history: {})",
                    self.console_history.len()
                );
                text.draw_clipped(fb, FontKind::MonoRegular, 9, x + 70, by + 4, x + w - 14, &hint, pal.muted, 215);

                let logs = &self.eco.js_v2.console;
                let max_c = ((h - 98) / 16).max(3) as usize;
                let start = logs.len().saturating_sub(max_c);
                for (i, entry) in logs[start..].iter().enumerate() {
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, x + 14, by + 22 + (i as i32) * 16, x + w - 14, &entry.text, if entry.is_error { pal.status_red } else { pal.ink }, 245);
                }
                let iy = y + h - 30;
                fill_rounded_rect(fb, x + 12, iy, w - 24, 24, 6.0, pal.field_bg, 255);
                draw_rounded_border(fb, x + 12, iy, w - 24, 24, 6.0, if self.eco.console_focused { accent } else { pal.field_border }, if self.eco.console_focused { 220 } else { pal.field_border_a });
                let prompt = if self.eco.console_input.is_empty() && !self.eco.console_focused {
                    String::from(if is_tr { "> JavaScript çalıştır (ör. document.title)..." } else { "> Evaluate JavaScript (e.g. document.title)..." })
                } else {
                    format!("> {}{}", self.eco.console_input, if self.eco.console_focused { "|" } else { "" })
                };
                text.draw_clipped(fb, FontKind::MonoRegular, 11, x + 20, iy + 6, x + w - 20, &prompt, pal.ink, 250);
            }
            DevToolsTab::Security => {
                let origin = extract_display_domain(&cur.url);
                let tls_txt = if cur.tls_secure { "TLS 1.3 Verified (HTTPS)" } else { "Cleartext HTTP" };
                let lines = [
                    format!("Origin: {origin}  ·  Transport: {tls_txt}"),
                    String::from("Engine: Atlas-LibWeb v3 (html5ever + cssparser + Taffy + resvg + Inter Web Typography)"),
                    format!("Privacy Shield: {}  ·  Trackers Blocked: {}  ·  Cookies: {}", self.eco.privacy.level.label(), cur.trackers_blocked, self.eco.active_cookie_jar().cookies.len()),
                    format!("Layout Boxes: {} inspectable  ·  PaintOps: {}  ·  Loaded Images: {}", cur.web_render.inspect_boxes.len(), cur.web_render.paint_ops.len(), cur.loaded_images.len()),
                ];
                for (i, line) in lines.iter().enumerate() {
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, by + 4 + (i as i32) * 22, x + w - 14, line, if i == 0 { accent } else { pal.sub }, 245);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_overlays(
        &self,
        fb: &mut [u8],
        _blur: &[u8],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        _wh: i32,
        theme_pal: &ThemePalette,
        mx: i32,
        my: i32,
    ) {
        let pal = ChromePalette::from_theme(theme_pal, self.eco.private_window);
        let acc = pal.accent;
        let is_tr = self.last_locale == 1;

        // 1. Clean Ladybird Inline Autocomplete Dropdown (keyboard Up/Down + mouse hover!)
        if self.url_bar_focused && !self.url_bar_text.is_empty() {
            let bar_x = wx + 104;
            let bar_w = (ww - 270).max(180);
            let suggs = self.build_suggestions(&self.url_bar_text);
            if !suggs.is_empty() {
                let row_h = 34;
                let ph = 8 + (suggs.len() as i32) * row_h;
                let py = wy + CHROME_TOP_H;
                draw_soft_shadow(fb, bar_x, py, bar_w, ph, 10.0);
                fill_rounded_rect(fb, bar_x, py, bar_w, ph, 10.0, pal.menu_bg, 255);
                draw_rounded_border(fb, bar_x, py, bar_w, ph, 10.0, pal.divider, pal.divider_a.max(60));
                let sel_idx = self.autocomplete_idx.unwrap_or(0).min(suggs.len() - 1);
                for (i, (label, _url, kind)) in suggs.iter().enumerate() {
                    let ry = py + 4 + (i as i32) * row_h;
                    let hov = mx >= bar_x + 4 && mx <= bar_x + bar_w - 4 && my >= ry && my < ry + row_h;
                    if i == sel_idx || hov {
                        fill_rounded_rect(fb, bar_x + 4, ry, bar_w - 8, row_h - 2, 7.0, pal.menu_hover, 255);
                    }
                    let kw = text.measure(FontKind::SansSemiBold, 10, kind);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, bar_x + 14, ry + 9, bar_x + bar_w - kw - 24, label, pal.ink, 250);
                    text.draw(fb, FontKind::SansSemiBold, 10, bar_x + bar_w - kw - 14, ry + 11, kind, if i == sel_idx { acc } else { pal.muted }, 235);
                }
            }
        }

        // 2. Clean Ladybird `[ ≡ ]` Hamburger Menu Popover (hover + EN/TR localized!)
        if self.menu_open {
            let mw = 236;
            let items = self.menu_items();
            let mh = 12 + (items.len() as i32) * 32;
            let menu_x = wx + ww - mw - 10;
            let menu_y = wy + CHROME_TOP_H + 2;
            draw_soft_shadow(fb, menu_x, menu_y, mw, mh, 12.0);
            fill_rounded_rect(fb, menu_x, menu_y, mw, mh, 12.0, pal.menu_bg, 255);
            draw_rounded_border(fb, menu_x, menu_y, mw, mh, 12.0, pal.divider, pal.divider_a.max(60));
            for (i, (label, badge)) in items.iter().enumerate() {
                let ry = menu_y + 6 + (i as i32) * 32;
                let hov = mx >= menu_x + 6 && mx <= menu_x + mw - 6 && my >= ry && my < ry + 30;
                if hov {
                    fill_rounded_rect(fb, menu_x + 6, ry, mw - 12, 30, 7.0, pal.menu_hover, 240);
                }
                text.draw(fb, FontKind::SansRegular, 12, menu_x + 14, ry + 8, label, pal.ink, 250);
                if !badge.is_empty() {
                    let bw = text.measure(FontKind::MonoRegular, 10, badge);
                    text.draw(fb, FontKind::MonoRegular, 10, menu_x + mw - bw - 14, ry + 9, badge, pal.muted, 235);
                }
            }
        }

        // 3. Downloads Popover (up to 4 real downloads with live progress pie & 1-click native Open!)
        if self.engine.downloads_open {
            let shown = self.eco.downloads_v2.len().clamp(1, 4) as i32;
            let pw = 352;
            let ph = 52 + shown * 62;
            let px = wx + ww - pw - 18;
            let py = wy + CHROME_TOP_H + 4;
            draw_soft_shadow(fb, px, py, pw, ph, 12.0);
            fill_rounded_rect(fb, px, py, pw, ph, 12.0, pal.menu_bg, 255);
            draw_rounded_border(fb, px, py, pw, ph, 12.0, pal.divider, pal.divider_a.max(60));
            text.draw(fb, FontKind::SansSemiBold, 12, px + 14, py + 12, if is_tr { "İndirilenler" } else { "Downloads" }, pal.ink, 255);
            if !self.eco.downloads_v2.is_empty() {
                let clr_lbl = if is_tr { "Temizle" } else { "Clear" };
                let cw = text.measure(FontKind::SansMedium, 10, clr_lbl) + 12;
                let cx_b = px + pw - cw - 12;
                fill_rounded_rect(fb, cx_b, py + 8, cw, 20, 6.0, pal.tab_idle_bg, 220);
                text.draw(fb, FontKind::SansMedium, 10, cx_b + 6, py + 12, clr_lbl, pal.sub, 240);
            }
            fill_rect_alpha(fb, px + 14, py + 34, pw - 28, 1, pal.divider, pal.divider_a.max(40));
            if self.eco.downloads_v2.is_empty() {
                let empty = if is_tr { "Henüz indirme yok" } else { "No downloads yet" };
                text.draw(fb, FontKind::SansRegular, 11, px + 16, py + 52, empty, pal.muted, 220);
            } else {
                for (i, dl) in self.eco.downloads_v2.iter().take(4).enumerate() {
                    let ry = py + 44 + (i as i32) * 62;
                    let pct: u8 = if dl.complete {
                        100
                    } else if let Some(p) = dl.done_bytes.saturating_mul(100).checked_div(dl.total_bytes) {
                        p.min(99) as u8
                    } else {
                        35
                    };
                    let ring_col = if dl.complete { pal.status_green } else { acc };
                    draw_progress_pie(fb, (px + 26) as f32, (ry + 22) as f32, 9.0, pct, ring_col);
                    text.draw_clipped(fb, FontKind::SansSemiBold, 12, px + 44, ry + 6, px + pw - 96, &dl.filename, pal.ink, 250);
                    let sz = if dl.complete {
                        format!(
                            "{:.2} MB · {}",
                            (dl.total_bytes as f32) / 1_048_576.0,
                            if is_tr { "İndirildi" } else { "Ready" }
                        )
                    } else if dl.total_bytes > 0 {
                        format!(
                            "{:.2} / {:.2} MB ({pct}%)",
                            (dl.done_bytes as f32) / 1_048_576.0,
                            (dl.total_bytes as f32) / 1_048_576.0
                        )
                    } else {
                        format!("{:.2} MB…", (dl.done_bytes as f32) / 1_048_576.0)
                    };
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, px + 44, ry + 24, px + pw - 96, &sz, pal.muted, 230);
                    if dl.complete {
                        fill_rounded_rect(fb, px + pw - 86, ry + 16, 74, 24, 11.0, acc, 250);
                        let lbl = if dl.is_windows_exe {
                            if is_tr { "Aç" } else { "Open" }
                        } else if is_tr {
                            "Göster"
                        } else {
                            "Files"
                        };
                        let lw = text.measure(FontKind::SansSemiBold, 11, lbl);
                        text.draw(fb, FontKind::SansSemiBold, 11, px + pw - 86 + (74 - lw) / 2, ry + 21, lbl, pal.ink_on_accent, 255);
                    } else {
                        fill_rounded_rect(fb, px + pw - 86, ry + 16, 74, 24, 11.0, pal.status_red, 210);
                        let lbl = if is_tr { "İptal" } else { "Cancel" };
                        let lw = text.measure(FontKind::SansSemiBold, 10, lbl);
                        text.draw(fb, FontKind::SansSemiBold, 10, px + pw - 86 + (74 - lw) / 2, ry + 22, lbl, 0xFFFFFF, 255);
                    }
                }
            }
        }

        // 4. Right-Click Webpage Context Menu (with Link Actions + Live Chromium Toggle!)
        if let Some(ref cm) = self.ctx_menu {
            let mw = 248;
            let mut items: Vec<(&str, &str)> = Vec::with_capacity(10);
            if cm.hit_href.is_some() {
                if is_tr {
                    items.push(("Bağlantıyı Yeni Sekmede Aç", ""));
                    items.push(("Bağlantı Adresini Kopyala", ""));
                } else {
                    items.push(("Open Link in New Tab", ""));
                    items.push(("Copy Link Address", ""));
                }
            }
            if is_tr {
                items.push(("Öğeyi İncele", "F12"));
                items.push(("Ağ İzleyici (Network)", ""));
                items.push(("JavaScript Konsolu", ""));
                items.push((if self.compat_active { "Yerel Atlas Motoruna Geç" } else { "Canlı Chromium Kipinde Aç" }, "CR"));
                items.push(("Sayfayı Yenile", "Ctrl+R"));
                items.push(("Geri", "Alt+←"));
                items.push(("İleri", "Alt+→"));
                items.push(("Sayfa Adresini Kopyala", ""));
            } else {
                items.push(("Inspect Element", "F12"));
                items.push(("Network Monitor", ""));
                items.push(("JavaScript Console", ""));
                items.push((if self.compat_active { "Switch to Native Atlas Engine" } else { "Open in Live Chromium Mode" }, "CR"));
                items.push(("Reload Page", "Ctrl+R"));
                items.push(("Back", "Alt+←"));
                items.push(("Forward", "Alt+→"));
                items.push(("Copy Page URL", ""));
            }
            let mh = 12 + (items.len() as i32) * 29;
            let cx = wx + cm.rx;
            let cy = wy + cm.ry;
            draw_soft_shadow(fb, cx, cy, mw, mh, 12.0);
            fill_rounded_rect(fb, cx, cy, mw, mh, 12.0, pal.menu_bg, 255);
            draw_rounded_border(fb, cx, cy, mw, mh, 12.0, pal.divider, pal.divider_a.max(65));
            let insp_idx = if cm.hit_href.is_some() { 2 } else { 0 };
            for (i, (lbl, badge)) in items.iter().enumerate() {
                let ry = cy + 6 + (i as i32) * 29;
                let hov = mx >= cx + 6 && mx <= cx + mw - 6 && my >= ry && my < ry + 27;
                if hov {
                    fill_rounded_rect(fb, cx + 6, ry, mw - 12, 27, 7.0, if i == insp_idx { acc } else { pal.menu_hover }, if i == insp_idx { 235 } else { 240 });
                }
                let col_txt = if hov && i == insp_idx { pal.ink_on_accent } else if i == insp_idx { acc } else { pal.ink };
                text.draw_clipped(
                    fb,
                    if i == insp_idx { FontKind::SansSemiBold } else { FontKind::SansRegular },
                    12,
                    cx + 14,
                    ry + 7,
                    cx + mw - 58,
                    lbl,
                    col_txt,
                    252,
                );
                let b_txt = if i == insp_idx { cm.hit_label.as_str() } else { *badge };
                if !b_txt.is_empty() {
                    let bw = text.measure(FontKind::MonoRegular, 9, b_txt).min(78);
                    text.draw_clipped(
                        fb,
                        FontKind::MonoRegular,
                        9,
                        cx + mw - bw - 12,
                        ry + 9,
                        cx + mw - 10,
                        b_txt,
                        if hov && i == insp_idx { pal.ink_on_accent } else { pal.muted },
                        235,
                    );
                }
            }
        }
    }

    fn build_suggestions(&self, raw: &str) -> Vec<(String, String, &'static str)> {
        let q = raw.trim();
        let low = q.to_ascii_lowercase();
        let is_tr = self.last_locale == 1;
        let mut out = Vec::new();
        if !q.is_empty() {
            let looks_url = !q.contains(' ') && q.contains('.');
            if looks_url {
                let dest = if q.starts_with("http") { q.to_string() } else { format!("https://{q}") };
                out.push((format!("{}{q}", if is_tr { "Siteye git: " } else { "Go to: " }), dest, "URL"));
            }
            out.push((
                format!("{}{q}", if is_tr { "Ara: " } else { "Search: " }),
                self.eco.resolve_smart_omnibox(q),
                self.eco.search_engine.label(),
            ));
        }
        for bm in &self.eco.bookmarks {
            if out.len() >= 5 {
                break;
            }
            if bm.title.to_ascii_lowercase().contains(&low) || bm.url.to_ascii_lowercase().contains(&low) {
                out.push((
                    format!("{} — {}", bm.title, extract_display_domain(&bm.url)),
                    bm.url.clone(),
                    if is_tr { "Yer İmi" } else { "Bookmark" },
                ));
            }
        }
        out
    }

    fn menu_items(&self) -> Vec<(String, String)> {
        let is_tr = self.last_locale == 1;
        if is_tr {
            vec![
                (String::from("Yeni Sekme"), String::from("Ctrl+T")),
                (
                    String::from(if self.eco.private_window { "Gizli Moddan Çık" } else { "Gizli Mod" }),
                    String::new(),
                ),
                (String::from("Yakınlaştır (+)"), format!("{}%", self.eco.zoom_pct)),
                (String::from("Uzaklaştır (-)"), String::from("-10%")),
                (String::from("Yakınlaştırmayı Sıfırla"), String::from("100%")),
                (String::from("Yer İmleri"), String::new()),
                (String::from("Geçmiş"), String::new()),
                (String::from("İndirilenler"), String::new()),
                (
                    String::from(if self.engine.devtools_open { "Geliştirici Araçlarını Kapat" } else { "Render Doctor / DevTools" }),
                    String::from("F12"),
                ),
                (String::from("Atlas Ayarları"), String::new()),
                (
                    String::from(if self.eco.auto_dark_reader { "Site Renkleri: Koyu" } else { "Site Renkleri: Özgün" }),
                    String::new(),
                ),
                (String::from("Tarama Verilerini Temizle"), String::new()),
            ]
        } else {
            vec![
                (String::from("New Tab"), String::from("Ctrl+T")),
                (
                    String::from(if self.eco.private_window { "Exit Private Mode" } else { "Private Mode" }),
                    String::new(),
                ),
                (String::from("Zoom In (+)"), format!("{}%", self.eco.zoom_pct)),
                (String::from("Zoom Out (-)"), String::from("-10%")),
                (String::from("Zoom Reset"), String::from("100%")),
                (String::from("Bookmarks"), String::new()),
                (String::from("History"), String::new()),
                (String::from("Downloads"), String::new()),
                (
                    String::from(if self.engine.devtools_open { "Close DevTools" } else { "Render Doctor / DevTools" }),
                    String::from("F12"),
                ),
                (String::from("Atlas Settings"), String::new()),
                (
                    String::from(if self.eco.auto_dark_reader { "Site Colors: Dark" } else { "Site Colors: Original" }),
                    String::new(),
                ),
                (String::from("Clear Browsing Data"), String::new()),
            ]
        }
    }

    pub fn on_mouse_down(&mut self, x: i32, y: i32, wx: i32, wy: i32, ww: i32, wh: i32) -> AtlasAction {
        let mut act = AtlasAction::default();
        let rx = x - wx;
        let ry = y - wy;
        let vw = self.viewport_width(ww);
        self.eco.console_focused = false;

        // 0. Right-Click Webpage Context Menu clicks (supports Link Actions + Live Chromium Toggle!)
        if let Some(cm) = self.ctx_menu.take() {
            let mw = 248;
            let has_link = cm.hit_href.is_some();
            let count = if has_link { 10 } else { 8 };
            let mh = 12 + count * 29;
            if rx >= cm.rx && rx <= cm.rx + mw && ry >= cm.ry && ry <= cm.ry + mh {
                let raw_idx = ((ry - (cm.ry + 6)) / 29).clamp(0, count - 1) as usize;
                let scaled_vw = ((vw * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
                if has_link && raw_idx == 0 {
                    if let Some(href) = cm.hit_href {
                        self.engine.new_tab();
                        self.navigate_smart(&href, ww);
                    }
                    return act;
                }
                if has_link && raw_idx == 1 {
                    if let Some(href) = cm.hit_href {
                        act.copy_text = Some(href.clone());
                        act.toast = Some(format!("Copied link: {href}"));
                    }
                    return act;
                }
                let idx = if has_link { raw_idx - 2 } else { raw_idx };
                match idx {
                    0 => {
                        self.engine.devtools_open = true;
                        self.eco.devtools_tab = DevToolsTab::Elements;
                        self.inspect_picker_active = false;
                        self.selected_inspect_node = cm.hit_node_id;
                        if let Some(nid) = cm.hit_node_id {
                            self.scroll_elements_to_node(nid);
                        } else {
                            self.devtools_scroll = 0;
                        }
                    }
                    1 => {
                        self.engine.devtools_open = true;
                        self.eco.devtools_tab = DevToolsTab::Network;
                        self.devtools_scroll = 0;
                    }
                    2 => {
                        self.engine.devtools_open = true;
                        self.eco.devtools_tab = DevToolsTab::Console;
                        self.eco.console_focused = true;
                    }
                    3 => {
                        if self.compat_active {
                            self.deactivate_compat_tab();
                            act.toast = Some(String::from("Switched to native Atlas engine"));
                        } else {
                            let u = self.engine.current().url.clone();
                            self.activate_compat_tab(&u);
                            act.toast = Some(String::from("Live Chromium Compat-Tab active"));
                        }
                    }
                    4 => {
                        let u = self.engine.current().url.clone();
                        self.navigate_smart(&u, ww);
                    }
                    5 => {
                        self.engine.go_back(scaled_vw);
                    }
                    6 => {
                        self.engine.go_forward(scaled_vw);
                    }
                    7 => {
                        let u = self.engine.current().url.clone();
                        act.copy_text = Some(u.clone());
                        act.toast = Some(format!("Copied: {u}"));
                    }
                    _ => {}
                }
            }
            return act;
        }

        // 1. Clean Ladybird `[ ≡ ]` Menu clicks
        if self.menu_open {
            let mw = 228;
            let items = self.menu_items();
            let mh = 12 + (items.len() as i32) * 32;
            let mx = ww - mw - 10;
            let my = CHROME_TOP_H + 2;
            self.menu_open = false;
            if rx >= mx && rx <= mx + mw && ry >= my && ry <= my + mh {
                let idx = ((ry - (my + 6)) / 32) as usize;
                match idx {
                    0 => {
                        self.engine.new_tab();
                        self.focus_url_bar();
                    }
                    1 => {
                        let on = self.eco.toggle_private_mode();
                        act.toast = Some(String::from(if on { "Private Mode active" } else { "Private Mode closed" }));
                    }
                    2 => {
                        self.eco.zoom_pct = (self.eco.zoom_pct + 10).min(150);
                        self.relayout_visible(ww);
                    }
                    3 => {
                        self.eco.zoom_pct = self.eco.zoom_pct.saturating_sub(10).max(75);
                        self.relayout_visible(ww);
                    }
                    4 => {
                        self.eco.zoom_pct = 100;
                        self.relayout_visible(ww);
                    }
                    5 => {
                        self.eco.toggle_drawer(AtlasDrawerPanel::Bookmarks);
                        self.relayout_visible(ww);
                    }
                    6 => {
                        self.eco.toggle_drawer(AtlasDrawerPanel::History);
                        self.relayout_visible(ww);
                    }
                    7 => {
                        self.engine.downloads_open = true;
                    }
                    8 => {
                        self.engine.devtools_open = !self.engine.devtools_open;
                        if self.engine.devtools_open {
                            self.eco.devtools_tab = DevToolsTab::Elements;
                            self.devtools_scroll = 0;
                        }
                    }
                    9 => {
                        self.eco.toggle_drawer(AtlasDrawerPanel::Settings);
                        self.relayout_visible(ww);
                    }
                    10 => {
                        self.eco.auto_dark_reader = !self.eco.auto_dark_reader;
                    }
                    11 => {
                        self.eco.clear_browsing_data();
                        act.toast = Some(String::from("Browsing data cleared"));
                    }
                    _ => {}
                }
            }
            return act;
        }

        // 2. Downloads Popover clicks (Clear, Cancel active, 1-click Open .exe in Bottle OR show in Files!)
        if self.engine.downloads_open {
            let pw = 352;
            let px = ww - pw - 18;
            let py = CHROME_TOP_H + 4;
            if !self.eco.downloads_v2.is_empty() && rx >= px + pw - 84 && rx <= px + pw - 10 && ry >= py + 4 && ry <= py + 32 {
                self.eco.downloads_v2.clear();
                act.toast = Some(String::from("Downloads cleared"));
                return act;
            }
            for (i, dl) in self.eco.downloads_v2.iter().take(4).enumerate() {
                let dly = py + 44 + (i as i32) * 62;
                if (px + pw - 96..=px + pw - 10).contains(&rx) && (dly + 10..=dly + 46).contains(&ry) {
                    if dl.complete {
                        if dl.is_windows_exe {
                            act.launch_wine_exe = Some(dl.filename.clone());
                            act.toast = Some(format!("Opening {}", dl.filename));
                        } else {
                            act.open_files_dir = Some(String::from("Downloads"));
                            act.toast = Some(format!("Showing {} in Downloads", dl.filename));
                        }
                        self.engine.downloads_open = false;
                        return act;
                    } else {
                        let u = dl.url.clone();
                        act.cancel_download_url = Some(u);
                        self.eco.downloads_v2.remove(i);
                        act.toast = Some(String::from("Download canceled"));
                        return act;
                    }
                }
            }
            self.engine.downloads_open = false;
            return act;
        }

        // 3. Inline Autocomplete Dropdown clicks (directly below URL bar!)
        if self.url_bar_focused && !self.url_bar_text.is_empty() {
            let bar_x = 104;
            let bar_w = (ww - 334).max(160);
            let suggs = self.build_suggestions(&self.url_bar_text);
            let ph = 8 + (suggs.len() as i32) * 34;
            if rx >= bar_x && rx <= bar_x + bar_w && ry >= CHROME_TOP_H && ry <= CHROME_TOP_H + ph {
                let idx = ((ry - (CHROME_TOP_H + 4)) / 34) as usize;
                if let Some((_, url, _)) = suggs.get(idx) {
                    let target = url.clone();
                    self.navigate_smart(&target, ww);
                }
                return act;
            }
        }

        // 4. Minimal Tab Strip clicks (`ry <= TAB_BAR_H`)
        if ry <= TAB_BAR_H {
            self.url_bar_focused = false;
            self.start_box_focused = false;
            let tab_count = self.engine.tabs.len().max(1) as i32;
            let tab_w = self.tab_width(ww);
            if rx >= 76 {
                let idx = ((rx - 76) / tab_w) as usize;
                if idx < self.engine.tabs.len() {
                    let local_x = (rx - 76) % tab_w;
                    if local_x >= tab_w - 24 && self.engine.tabs.len() > 1 {
                        self.engine.close_tab(idx);
                    } else {
                        self.engine.active_tab = idx;
                        self.relayout_visible(ww);
                    }
                } else if rx <= 76 + tab_count * tab_w + 32 {
                    self.engine.new_tab();
                    self.focus_url_bar();
                }
            }
            return act;
        }

        // 5. Minimal Navigation Toolbar clicks (`TAB_BAR_H < ry <= CHROME_TOP_H`)
        if ry <= CHROME_TOP_H {
            let bar_x = 104;
            let bar_w = (ww - 334).max(160);
            let scaled_vw = ((vw * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
            if (10..=38).contains(&rx) {
                self.url_bar_focused = false;
                if self.compat_active {
                    self.compat_nav_cmd = 1;
                } else {
                    self.engine.go_back(scaled_vw);
                }
            } else if (39..=66).contains(&rx) {
                self.url_bar_focused = false;
                if self.compat_active {
                    self.compat_nav_cmd = 2;
                } else {
                    self.engine.go_forward(scaled_vw);
                }
            } else if (67..=98).contains(&rx) {
                self.url_bar_focused = false;
                if self.compat_active {
                    self.compat_nav_cmd = 3;
                } else if self.engine.current().is_loading {
                    self.engine.current_mut().is_loading = false;
                    self.engine.current_mut().load_progress = 0.0;
                    self.engine.pending_fetch_url = None;
                    self.engine.nav_gen = self.engine.nav_gen.saturating_add(1);
                } else {
                    let u = self.engine.current().url.clone();
                    self.navigate_smart(&u, ww);
                }
            } else if (ww - 224..=ww - 194).contains(&rx) {
                // Direct `[↓]` Downloads Popover button!
                self.url_bar_focused = false;
                self.menu_open = false;
                self.engine.downloads_open = !self.engine.downloads_open;
            } else if (ww - 192..=ww - 160).contains(&rx) {
                // Direct `[CR]` Live Chromium Compat-Tab toggle button!
                self.url_bar_focused = false;
                if self.compat_active {
                    self.deactivate_compat_tab();
                    act.toast = Some(String::from("Switched to native Atlas engine"));
                } else {
                    let u = self.engine.current().url.clone();
                    if u.starts_with("http://") || u.starts_with("https://") {
                        self.activate_compat_tab(&u);
                        act.toast = Some(String::from("Live Chromium Compat-Tab active"));
                    } else {
                        self.activate_compat_tab("https://www.google.com/");
                        act.toast = Some(String::from("Opened Google in Live Chromium"));
                    }
                }
            } else if (ww - 158..=ww - 74).contains(&rx) {
                // Direct `[ </> Inspect ]` DevTools toggle button!
                self.url_bar_focused = false;
                self.engine.devtools_open = !self.engine.devtools_open;
                if self.engine.devtools_open {
                    self.eco.devtools_tab = DevToolsTab::Elements;
                    self.devtools_scroll = 0;
                } else {
                    self.inspect_picker_active = false;
                }
            } else if (ww - 73..=ww - 44).contains(&rx) {
                // Direct `⚙` Atlas Settings drawer button!
                self.url_bar_focused = false;
                self.eco.toggle_drawer(AtlasDrawerPanel::Settings);
                self.relayout_visible(ww);
            } else if rx >= ww - 43 {
                self.url_bar_focused = false;
                self.menu_open = !self.menu_open;
            } else if (bar_x + bar_w - 28..=bar_x + bar_w).contains(&rx) {
                let cur_url = self.engine.current().url.clone();
                let cur_title = self.engine.current().title.clone();
                let is_start = self.engine.current().is_start_page;
                if !is_start {
                    if let Some(pos) = self.eco.bookmarks.iter().position(|b| b.url == cur_url) {
                        self.eco.bookmarks.remove(pos);
                        act.toast = Some(String::from("Bookmark removed"));
                    } else if self.eco.add_bookmark(&cur_title, &cur_url) {
                        act.toast = Some(format!("Bookmarked: {cur_title}"));
                    }
                }
            } else if (bar_x..=bar_x + bar_w).contains(&rx) {
                self.focus_url_bar();
            }
            return act;
        }

        // Clicking below toolbar unfocuses inline URL bar unless clicking Start Page search box
        self.url_bar_focused = false;
        self.start_box_focused = false;

        // 6. Chrome-Grade DevTools Drawer clicks (drag splitter, `[↖]`, Tabs, `Elements` live edit, `Network` Headers/Preview/Timing, `Doctor`, `Console`, `Settings`)
        let dev_h = self.active_devtools_h(wh);
        if dev_h > 0 && ry >= wh - dev_h - 4 {
            let dy = ry - (wh - dev_h);
            if (-4..=4).contains(&dy) {
                self.dragging_devtools = true;
                return act;
            }
            if dy <= 32 {
                if rx >= ww - 36 {
                    self.engine.devtools_open = false;
                    self.inspect_picker_active = false;
                    self.elem_edit_active = false;
                    return act;
                }
                // Leftmost `[↖]` Inspect Element Picker toggle (`rx 10..=38`)
                if (10..=38).contains(&rx) {
                    self.inspect_picker_active = !self.inspect_picker_active;
                    if self.inspect_picker_active {
                        self.eco.devtools_tab = DevToolsTab::Elements;
                        act.toast = Some(String::from(if self.last_locale == 1 {
                            "Öğe seçici aktif: incelemek için sayfada bir öğeye tıklayın"
                        } else {
                            "Inspect picker active: click any element on the page"
                        }));
                    }
                    return act;
                }
                // Pixel-exact match with `DEVTOOLS_TAB_WIDTHS` starting at `x + 42` in `draw_devtools_drawer`!
                let mut cur_x = 43;
                for (i, &w_tab) in DEVTOOLS_TAB_WIDTHS.iter().enumerate() {
                    if rx >= cur_x && rx <= cur_x + w_tab {
                        self.eco.devtools_tab = DevToolsTab::ALL[i];
                        self.devtools_scroll = 0;
                        self.elem_edit_active = false;
                        return act;
                    }
                    cur_x += w_tab + 6;
                }
            } else if self.eco.devtools_tab == DevToolsTab::Elements && dy >= 36 {
                let split_x = ((ww * 56) / 100).clamp(260, ww - 210);
                if rx < split_x {
                    let row_idx = self.devtools_scroll + ((dy - 36) / 17) as usize;
                    let rows = self.engine.current().web_dom.devtools_dom_rows(180);
                    if let Some(row) = rows.get(row_idx) {
                        self.selected_inspect_node = Some(row.node_id);
                        self.elem_edit_active = false;
                    }
                } else if (126..=150).contains(&dy) {
                    // Live inline CSS/text edit pills (`color`, `bg`, `size`, `text`)
                    let rx0 = split_x + 12;
                    let mut ex_p = rx0;
                    for pfid in 0..4u8 {
                        if rx >= ex_p && rx <= ex_p + 44 {
                            let active_nid = self.selected_inspect_node.or_else(|| {
                                self.engine
                                    .current()
                                    .web_render
                                    .inspect_boxes
                                    .iter()
                                    .find(|b| matches!(b.tag.as_str(), "h1" | "input" | "button" | "a" | "img"))
                                    .or_else(|| self.engine.current().web_render.inspect_boxes.first())
                                    .map(|b| b.node_id)
                            });
                            if let Some(nid) = active_nid {
                                self.selected_inspect_node = Some(nid);
                                self.elem_edit_field = pfid;
                                self.elem_edit_active = true;
                                self.eco.console_focused = false;
                                let preset = self
                                    .engine
                                    .current()
                                    .web_render
                                    .inspect_boxes
                                    .iter()
                                    .find(|b| b.node_id == nid)
                                    .map(|b| match pfid {
                                        0 => format!("#{:06X}", b.color.to_u32()),
                                        1 => b.bg.filter(|c| c.a > 0).map(|c| format!("#{:06X}", c.to_u32())).unwrap_or_else(|| String::from("#0F172A")),
                                        2 => format!("{}px", b.font_size),
                                        _ => b.text_preview.clone(),
                                    })
                                    .unwrap_or_default();
                                self.elem_edit_buf = preset;
                            }
                            return act;
                        }
                        ex_p += 48;
                    }
                }
            } else if self.eco.devtools_tab == DevToolsTab::Network && dy >= 34 {
                if dy <= 58 {
                    // Filter pills (`All | Doc | CSS | Img | JS | Bin`) & `[Clear]`
                    let mut fx = 13;
                    for fid in 0..6u8 {
                        if rx >= fx && rx <= fx + 40 {
                            self.network_filter = fid;
                            self.devtools_scroll = 0;
                            self.selected_net_idx = None;
                            return act;
                        }
                        fx += 45;
                    }
                    if rx >= fx + 4 && rx <= fx + 52 {
                        self.engine.current_mut().net_log.clear();
                        self.selected_net_idx = None;
                        self.devtools_scroll = 0;
                        return act;
                    }
                } else {
                    let split_net = self.selected_net_idx.is_some() && ww >= 620;
                    let table_w = if split_net { ((ww * 52) / 100).clamp(280, ww - 260) } else { ww - 16 };
                    let table_right = 8 + table_w;
                    if split_net && rx > table_right + 4 && (60..=82).contains(&dy) {
                        // Right-Side Inspector sub-tabs (`Headers | Preview | Timing`) & `[x]`
                        let ix = table_right + 8;
                        let iw = (ww - ix - 8).max(200);
                        if rx >= ix + iw - 22 {
                            self.selected_net_idx = None;
                            return act;
                        }
                        let mut stx = ix + 4;
                        for sid in 0..3u8 {
                            if rx >= stx && rx <= stx + 66 {
                                self.net_detail_tab = sid;
                                return act;
                            }
                            stx += 70;
                        }
                    } else if rx <= table_right && dy >= 80 && dy < dev_h - 24 {
                        let vis_i = ((dy - 80) / 18) as usize;
                        let abs_i = self.devtools_scroll + vis_i;
                        let cnt = self
                            .engine
                            .current()
                            .net_log
                            .iter()
                            .filter(|r| matches_net_filter(r, self.network_filter))
                            .count();
                        if abs_i < cnt {
                            self.selected_net_idx = Some(abs_i);
                        }
                    }
                }
            } else if self.eco.devtools_tab == DevToolsTab::Doctor && (34..=64).contains(&dy) {
                if (ww - 190..=ww - 100).contains(&rx) {
                    self.eco.settings.auto_heal_glyphs = !self.eco.settings.auto_heal_glyphs;
                    act.toast = Some(String::from(if self.eco.settings.auto_heal_glyphs {
                        "Auto-Heal '?' Glyphs enabled"
                    } else {
                        "Auto-Heal '?' Glyphs disabled"
                    }));
                } else if rx >= ww - 99 {
                    // Genuine Auto-Repair: enable glyph heal + SVG/WebP, clear failed assets & reload cleanly!
                    self.eco.settings.auto_heal_glyphs = true;
                    self.eco.settings.native_svg_webp = true;
                    self.engine.current_mut().failed_assets.clear();
                    self.devtools_scroll = 0;
                    let u = self.engine.current().url.clone();
                    if self.engine.current().is_start_page {
                        self.relayout_visible(ww);
                    } else {
                        self.navigate_smart(&u, ww);
                    }
                    act.toast = Some(String::from("Render Doctor: Auto-Heal enabled & reloading"));
                }
            } else if self.eco.devtools_tab == DevToolsTab::Settings && dy >= 36 {
                let row = ((dy - 36) / 24) as usize;
                match row {
                    0 => self.eco.settings.auto_heal_glyphs = !self.eco.settings.auto_heal_glyphs,
                    1 => {
                        self.eco.settings.native_svg_webp = !self.eco.settings.native_svg_webp;
                        if self.eco.settings.native_svg_webp {
                            self.engine.enqueue_missing_assets_for_current();
                        }
                    }
                    2 => {
                        self.eco.settings.accept_lang_idx = (self.eco.settings.accept_lang_idx + 1) % 4;
                        if !self.engine.current().is_start_page {
                            let u = self.engine.current().url.clone();
                            self.navigate_smart(&u, ww);
                        }
                    }
                    3 => {
                        self.eco.zoom_pct = match self.eco.zoom_pct {
                            90 => 100,
                            100 => 110,
                            110 => 125,
                            _ => 90,
                        };
                        self.relayout_visible(ww);
                    }
                    4 => self.eco.auto_dark_reader = !self.eco.auto_dark_reader,
                    5 => self.eco.search_engine = self.eco.search_engine.next(),
                    _ => {}
                }
            } else if self.eco.devtools_tab == DevToolsTab::Console {
                if (34..=56).contains(&dy) && (12..=64).contains(&rx) {
                    self.eco.js_v2.clear_console();
                    act.toast = Some(String::from("Console cleared"));
                } else if dy >= dev_h - 36 {
                    self.eco.console_focused = true;
                    self.elem_edit_active = false;
                }
            }
            return act;
        }

        // 7. Right Drawer clicks (Bookmarks / History / Atlas Settings)
        let dr_w = self.right_drawer_w();
        let vy = CHROME_TOP_H + 1;
        if dr_w > 0 && rx >= ww - dr_w {
            let dy = ry - vy;
            if dy <= 34 && rx >= ww - 34 {
                self.eco.active_drawer = AtlasDrawerPanel::None;
                self.relayout_visible(ww);
                return act;
            }
            let vh_dr = (wh - CHROME_TOP_H - 2 - dev_h).max(120);
            match self.eco.active_drawer {
                AtlasDrawerPanel::Bookmarks if dy >= 46 => {
                    let idx = ((dy - 46) / 48) as usize;
                    if let Some(bm) = self.eco.bookmarks.get(idx).cloned() {
                        self.navigate_smart(&bm.url, ww);
                    }
                }
                AtlasDrawerPanel::History if dy >= 46 => {
                    let idx = ((dy - 46) / 48) as usize;
                    if let Some(h_it) = self.eco.history.get(idx).cloned() {
                        self.navigate_smart(&h_it.url, ww);
                    }
                }
                AtlasDrawerPanel::Settings if dy >= 46 => {
                    let compact = vh_dr < 380;
                    let stride = if compact { 40 } else { 50 };
                    let btn_top = 46 + 6 * stride + 4;
                    let btn_bot = btn_top + if compact { 28 } else { 34 };
                    if dy < 46 + 6 * stride {
                        let idx = ((dy - 46) / stride) as usize;
                        match idx {
                            0 => self.eco.settings.auto_heal_glyphs = !self.eco.settings.auto_heal_glyphs,
                            1 => {
                                self.eco.settings.native_svg_webp = !self.eco.settings.native_svg_webp;
                                if self.eco.settings.native_svg_webp {
                                    self.engine.enqueue_missing_assets_for_current();
                                }
                            }
                            2 => {
                                self.eco.settings.accept_lang_idx = (self.eco.settings.accept_lang_idx + 1) % 4;
                                if !self.engine.current().is_start_page {
                                    let u = self.engine.current().url.clone();
                                    self.navigate_smart(&u, ww);
                                    act.toast = Some(format!("Reloading site in {}", self.eco.settings.lang_label()));
                                }
                            }
                            3 => {
                                // Explicit `[-]` (right-68..right-44) vs `[+]` (right-40..right-16) hitboxes!
                                let dr_right = ww - 1;
                                self.eco.zoom_pct = if rx < dr_right - 42 {
                                    self.eco.zoom_pct.saturating_sub(10).max(75)
                                } else {
                                    (self.eco.zoom_pct + 10).min(150)
                                };
                                self.relayout_visible(ww);
                            }
                            4 => self.eco.auto_dark_reader = !self.eco.auto_dark_reader,
                            5 => self.eco.search_engine = self.eco.search_engine.next(),
                            _ => {}
                        }
                    } else if (btn_top..=btn_bot).contains(&dy) {
                        self.engine.devtools_open = true;
                        self.eco.devtools_tab = DevToolsTab::Doctor;
                    }
                }
                _ => {}
            }
            return act;
        }

        // 8. Clean Start Page centered Search Box & 5 Shortcut clicks
        let mut lx = rx - 1;
        let ly = ry - vy;
        let stage_w = (ww - dr_w - 2).max(240);
        // Handle Split View right-pane clicks seamlessly!
        let mut target_tab_idx = self.engine.active_tab;
        if self.eco.split_view.active && self.engine.tabs.len() >= 2 {
            let left_w = (stage_w / 2) - 1;
            if lx > left_w + 2 {
                lx -= left_w + 2;
                let sec = if self.eco.split_view.secondary_tab_idx == self.engine.active_tab {
                    (self.engine.active_tab + 1) % self.engine.tabs.len()
                } else {
                    self.eco.split_view.secondary_tab_idx.min(self.engine.tabs.len() - 1)
                };
                target_tab_idx = sec;
                self.engine.active_tab = sec;
            }
        }
        let vh = (wh - CHROME_TOP_H - 2 - dev_h).max(120);
        // Interactive vertical scrollbar track click-to-jump!
        let pane_w = if self.eco.split_view.active { (stage_w / 2) - 1 } else { stage_w };
        if !self.engine.tabs[target_tab_idx].is_start_page && lx >= pane_w - 14 && lx <= pane_w {
            let vis_doc = self.visible_doc_h(vh);
            let max_s = (self.engine.tabs[target_tab_idx].content_height - vis_doc).max(0);
            if max_s > 0 {
                let frac = ((ly - 6).max(0) as f32 / (vh - 12).max(1) as f32).clamp(0.0, 1.0);
                self.engine.tabs[target_tab_idx].scroll_y = ((max_s as f32) * frac) as i32;
            }
            return act;
        }
        if self.engine.current().is_start_page {
            let cy = (vh / 2) - 108;
            let bar_w = 500.min(pane_w - 64);
            let bx = (pane_w - bar_w) / 2;
            if (cy + 54..=cy + 102).contains(&ly) && (bx..=bx + bar_w).contains(&lx) {
                self.start_box_focused = true;
                self.url_bar_focused = true;
                self.url_bar_text.clear();
                return act;
            }
            let fy = cy + 124;
            let count = self.eco.bookmarks.len().min(5) as i32;
            if count > 0 && (fy..=fy + 84).contains(&ly) {
                let total_w = count * 88 + (count - 1) * 18;
                let fx0 = (pane_w - total_w) / 2;
                if lx >= fx0 && lx <= fx0 + total_w {
                    let idx = ((lx - fx0) / (88 + 18)).clamp(0, count - 1) as usize;
                    if let Some(bm) = self.eco.bookmarks.get(idx).cloned() {
                        self.navigate_smart(&bm.url, ww);
                    }
                }
            }
            return act;
        }

        // 9. Interactive Inspect Element Picker OR Web Page Hits (`<a>`, `<button>`, `<input>`) (zoom-accurate)!
        let zp = (self.eco.zoom_pct as i32).clamp(75, 150);
        let doc_x = (lx * 100) / zp;
        let doc_y = (ly * 100) / zp + self.engine.current().scroll_y;
        if self.inspect_picker_active {
            self.inspect_picker_active = false;
            self.engine.devtools_open = true;
            self.eco.devtools_tab = DevToolsTab::Elements;
            if let Some(b) = self.hit_inspect_box(doc_x, doc_y) {
                let nid = b.node_id;
                let tag_lbl = b.tag.clone();
                self.selected_inspect_node = Some(nid);
                self.scroll_elements_to_node(nid);
                act.toast = Some(format!("Inspected <{tag_lbl}>"));
            }
            return act;
        }
        let hit = self
            .engine
            .current()
            .web_render
            .hit_targets
            .iter()
            .rev()
            .find(|h| doc_x >= h.x && doc_x <= h.x + h.w && doc_y >= h.y && doc_y <= h.y + h.h)
            .cloned();
        if let Some(h) = hit {
            match h.kind {
                HitKind::Input => {
                    let fkey = h.dom_id.unwrap_or_else(|| format!("input_{}", h.node_id));
                    self.eco.form_state.focus(&fkey);
                }
                HitKind::Link | HitKind::Button => {
                    self.eco.form_state.focused_field = None;
                    let mut handled_js = false;
                    if let Some(js) = h.onclick {
                        handled_js = self.engine.current_mut().click_web_onclick(&js, vw);
                    }
                    if let Some(href) = h.href {
                        self.navigate_smart(&href, ww);
                    } else if let Some(form_act) = h.form_action {
                        let fields: Vec<(String, String)> = self
                            .eco
                            .form_state
                            .values
                            .iter()
                            .map(|(k, v)| (k.clone(), v.clone()))
                            .collect();
                        let submit_url = AtlasTab::build_form_submit_url(&form_act, &fields);
                        self.navigate_smart(&submit_url, ww);
                    } else if let Some(dom_id) = h.dom_id {
                        let _ = self.engine.current_mut().click_element(&dom_id, vw);
                        let fired = {
                            let web_dom = &mut self.engine.current_mut().web_dom;
                            self.eco.js_v2.dispatch_event(&dom_id, "click", web_dom)
                        };
                        if fired || !handled_js {
                            self.engine.current_mut().relayout(vw);
                        }
                    }
                }
            }
        } else {
            self.eco.form_state.focused_field = None;
        }
        act
    }

    pub fn on_mouse_wheel(&mut self, rx: i32, ry: i32, ww: i32, wh: i32, delta_y: i32) {
        let dev_h = self.active_devtools_h(wh);
        // Scroll DevTools Elements / Network / Render Doctor drawer when pointer is over it!
        if dev_h > 0 && ry >= wh - dev_h {
            if delta_y > 0 {
                self.devtools_scroll = self.devtools_scroll.saturating_add(2).min(160);
            } else if delta_y < 0 {
                self.devtools_scroll = self.devtools_scroll.saturating_sub(2);
            }
            return;
        }
        let vh = (wh - CHROME_TOP_H - 2 - dev_h).max(160);
        let vis_doc = self.visible_doc_h(vh);
        let step = delta_y.clamp(-110, 110);
        let step = if step == 0 { 0 } else if step.abs() < 24 { step.signum() * 32 } else { step };
        // Split View right-pane scrolling!
        let dr_w = self.right_drawer_w();
        let stage_w = (ww - dr_w - 2).max(240);
        let target_idx = if self.eco.split_view.active && self.engine.tabs.len() >= 2 && rx > stage_w / 2 {
            if self.eco.split_view.secondary_tab_idx == self.engine.active_tab {
                (self.engine.active_tab + 1) % self.engine.tabs.len()
            } else {
                self.eco.split_view.secondary_tab_idx.min(self.engine.tabs.len() - 1)
            }
        } else {
            self.engine.active_tab.min(self.engine.tabs.len() - 1)
        };
        let max_s = (self.engine.tabs[target_idx].content_height - vis_doc).max(0);
        let s = &mut self.engine.tabs[target_idx].scroll_y;
        *s = (*s + step).clamp(0, max_s);
    }

    pub fn on_key_char(&mut self, ch: u32, ww: i32) -> AtlasAction {
        let mut act = AtlasAction::default();
        match ch {
            0xE02A => {
                // `F12` toggles Chrome-grade Atlas DevTools (`Elements / Network / Console / Render Doctor`)!
                self.engine.devtools_open = !self.engine.devtools_open;
                if self.engine.devtools_open {
                    self.devtools_scroll = 0;
                } else {
                    self.inspect_picker_active = false;
                }
                return act;
            }
            0xE021 => {
                // `Ctrl+L` focuses Ladybird inline LocationEdit immediately!
                self.focus_url_bar();
                return act;
            }
            0xE014 => {
                // `Ctrl+T` opens a clean new tab and focuses address bar
                self.engine.new_tab();
                self.focus_url_bar();
                return act;
            }
            0xE022 => {
                let idx = self.engine.active_tab;
                let closed_u = self.engine.current().url.clone();
                if closed_u.starts_with("http") {
                    self.eco.closed_tab_urls.push(closed_u);
                    if self.eco.closed_tab_urls.len() > 20 {
                        self.eco.closed_tab_urls.remove(0);
                    }
                }
                self.engine.close_tab(idx);
                return act;
            }
            0xE03A => {
                // `Ctrl+A` -> Select all inside URL bar!
                if self.url_bar_focused && !self.url_bar_text.is_empty() {
                    self.url_bar_select_all = true;
                }
                return act;
            }
            0xE03D => {
                // `Ctrl+Tab` -> Next tab
                let n = self.engine.tabs.len().max(1);
                self.engine.active_tab = (self.engine.active_tab + 1) % n;
                return act;
            }
            0xE03E => {
                // `Ctrl+Shift+Tab` -> Previous tab
                let n = self.engine.tabs.len().max(1);
                self.engine.active_tab = (self.engine.active_tab + n - 1) % n;
                return act;
            }
            0xE03C => {
                // `Ctrl+Shift+T` -> Reopen last closed tab!
                if let Some(u) = self.eco.closed_tab_urls.pop() {
                    self.engine.new_tab();
                    self.navigate_smart(&u, ww);
                    act.toast = Some(String::from("Reopened closed tab"));
                }
                return act;
            }
            0xE041 => {
                // `Ctrl++` Zoom In
                self.eco.zoom_pct = (self.eco.zoom_pct + 10).min(150);
                self.relayout_visible(ww);
                act.toast = Some(format!("Zoom: {}%", self.eco.zoom_pct));
                return act;
            }
            0xE042 => {
                // `Ctrl+-` Zoom Out
                self.eco.zoom_pct = self.eco.zoom_pct.saturating_sub(10).max(75);
                self.relayout_visible(ww);
                act.toast = Some(format!("Zoom: {}%", self.eco.zoom_pct));
                return act;
            }
            0xE043 => {
                // `Ctrl+0` Zoom Reset
                self.eco.zoom_pct = 100;
                self.relayout_visible(ww);
                act.toast = Some(String::from("Zoom: 100%"));
                return act;
            }
            0xE032 => {
                // `Alt+Left` Back
                if self.compat_active {
                    self.compat_nav_cmd = 1;
                } else {
                    let vw = ((self.viewport_width(ww) * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
                    self.engine.go_back(vw);
                }
                return act;
            }
            0xE033 => {
                // `Alt+Right` Forward
                if self.compat_active {
                    self.compat_nav_cmd = 2;
                } else {
                    let vw = ((self.viewport_width(ww) * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
                    self.engine.go_forward(vw);
                }
                return act;
            }
            0xE023 => {
                self.engine.find_open = !self.engine.find_open;
                self.find_active_idx = 0;
                return act;
            }
            0xE024 | 0xE044 => {
                // `Ctrl+R` / `F5` Reload
                if self.compat_active {
                    self.compat_nav_cmd = 3;
                } else {
                    let u = self.engine.current().url.clone();
                    self.navigate_smart(&u, ww);
                }
                return act;
            }
            _ => {}
        }

        // 0. `Escape` cleanly dismisses floating `[ ≡ ]` menu, context menu, inspect picker or Downloads popover
        if ch == 27 && (self.menu_open || self.ctx_menu.is_some() || self.inspect_picker_active || self.engine.downloads_open) {
            self.menu_open = false;
            self.ctx_menu = None;
            self.inspect_picker_active = false;
            self.engine.downloads_open = false;
            return act;
        }

        let is_printable = |c: u32| {
            (0x20..=0x7E).contains(&c) || (c >= 0xA0 && !(0xE000..=0xF8FF).contains(&c))
        };

        // 1. Direct Inline Ladybird Address/Search Bar typing (UTF-8 + Ctrl+L Select-All + Up/Down Autocomplete!)
        if self.url_bar_focused || self.start_box_focused {
            if ch == 27 {
                self.url_bar_focused = false;
                self.url_bar_select_all = false;
                self.autocomplete_idx = None;
                self.start_box_focused = false;
            } else if ch == 0xE02B {
                self.url_bar_select_all = true;
            } else if ch == 16 && !self.url_bar_text.is_empty() {
                let n = self.build_suggestions(&self.url_bar_text).len();
                if n > 0 {
                    let cur = self.autocomplete_idx.unwrap_or(0);
                    self.autocomplete_idx = Some(if cur == 0 { n - 1 } else { cur - 1 });
                }
            } else if ch == 17 && !self.url_bar_text.is_empty() {
                let n = self.build_suggestions(&self.url_bar_text).len();
                if n > 0 {
                    let cur = self.autocomplete_idx.map(|v| (v + 1) % n).unwrap_or(0);
                    self.autocomplete_idx = Some(cur);
                }
            } else if ch == 18 || ch == 19 {
                self.url_bar_select_all = false;
            } else if ch == 13 {
                let target = if let Some(idx) = self.autocomplete_idx {
                    let suggs = self.build_suggestions(&self.url_bar_text);
                    suggs.get(idx).map(|(_, u, _)| u.clone()).unwrap_or_else(|| self.url_bar_text.clone())
                } else {
                    self.url_bar_text.clone()
                };
                self.url_bar_focused = false;
                self.url_bar_select_all = false;
                self.autocomplete_idx = None;
                self.start_box_focused = false;
                self.navigate_smart(&target, ww);
            } else if ch == 8 {
                self.autocomplete_idx = None;
                if self.url_bar_select_all {
                    self.url_bar_text.clear();
                    self.url_bar_select_all = false;
                } else {
                    self.url_bar_text.pop();
                }
            } else if is_printable(ch)
                && let Some(c) = char::from_u32(ch)
                && !c.is_control()
            {
                self.autocomplete_idx = None;
                if self.url_bar_select_all {
                    self.url_bar_text.clear();
                    self.url_bar_select_all = false;
                }
                if self.url_bar_text.chars().count() < 160 {
                    self.url_bar_text.push(c);
                }
            }
            return act;
        }

        // 2a. DevTools Elements Live Inline CSS / Text Edit typing!
        if self.engine.devtools_open && self.eco.devtools_tab == DevToolsTab::Elements && self.elem_edit_active {
            if ch == 27 {
                self.elem_edit_active = false;
            } else if ch == 0xE02B {
                self.elem_edit_buf.clear();
            } else if ch == 13 {
                if let Some(nid) = self.selected_inspect_node {
                    let val = self.elem_edit_buf.trim().to_string();
                    match self.elem_edit_field {
                        0 => self.engine.current_mut().web_dom.set_inline_style_prop(nid, "color", &val),
                        1 => self.engine.current_mut().web_dom.set_inline_style_prop(nid, "background-color", &val),
                        2 => self.engine.current_mut().web_dom.set_inline_style_prop(nid, "font-size", &val),
                        _ => self.engine.current_mut().web_dom.set_text_content(nid, &val),
                    }
                    self.relayout_visible(ww);
                    act.toast = Some(format!("Live DOM updated -> {val}"));
                }
                self.elem_edit_active = false;
            } else if ch == 8 {
                self.elem_edit_buf.pop();
            } else if is_printable(ch)
                && self.elem_edit_buf.chars().count() < 96
                && let Some(c) = char::from_u32(ch)
                && !c.is_control()
            {
                self.elem_edit_buf.push(c);
            }
            return act;
        }

        // 2. DevTools Console REPL typing (executes directly on live `tab.web_dom` + Up/Down history!)
        if self.engine.devtools_open && self.eco.devtools_tab == DevToolsTab::Console && self.eco.console_focused {
            if ch == 27 {
                self.eco.console_focused = false;
            } else if ch == 0xE02B {
                self.eco.console_input.clear();
            } else if ch == 16 && !self.console_history.is_empty() {
                let next_i = match self.console_hist_pos {
                    None => self.console_history.len() - 1,
                    Some(p) => p.saturating_sub(1),
                };
                self.console_hist_pos = Some(next_i);
                self.eco.console_input = self.console_history[next_i].clone();
            } else if ch == 17 && !self.console_history.is_empty() {
                if let Some(p) = self.console_hist_pos {
                    if p + 1 < self.console_history.len() {
                        self.console_hist_pos = Some(p + 1);
                        self.eco.console_input = self.console_history[p + 1].clone();
                    } else {
                        self.console_hist_pos = None;
                        self.eco.console_input.clear();
                    }
                }
            } else if ch == 13 {
                let expr = self.eco.console_input.clone();
                self.eco.console_input.clear();
                self.console_hist_pos = None;
                if !expr.trim().is_empty() {
                    if self.console_history.last().map(String::as_str) != Some(expr.trim()) {
                        self.console_history.push(expr.trim().to_string());
                        if self.console_history.len() > 40 {
                            self.console_history.remove(0);
                        }
                    }
                    let res = self.run_js_on_active_tab(&expr, true, ww);
                    act.toast = Some(format!("JS -> {res}"));
                }
            } else if ch == 8 {
                self.eco.console_input.pop();
            } else if is_printable(ch)
                && self.eco.console_input.len() < 160
                && let Some(c) = char::from_u32(ch)
                && !c.is_control()
            {
                self.eco.console_input.push(c);
            }
            return act;
        }

        // 2b. Floating `Ctrl+F` Find-in-Page typing (searches ENTIRE document including off-screen + Enter jumps & scrolls!)
        if self.engine.find_open {
            if ch == 27 {
                self.engine.find_open = false;
                self.engine.find_query.clear();
                self.find_active_idx = 0;
                self.find_total_matches = 0;
            } else if ch == 13 || ch == 17 || ch == 16 {
                let q_low = crate::text_input::tr_lowercase(&self.engine.find_query);
                if !q_low.is_empty() {
                    let match_ys: Vec<i32> = self
                        .engine
                        .current()
                        .web_render
                        .paint_ops
                        .iter()
                        .filter_map(|op| match op {
                            PaintOp::DrawText { y, text: txt, .. } if crate::text_input::tr_contains_ci(txt, &q_low) => Some(*y),
                            _ => None,
                        })
                        .collect();
                    self.find_total_matches = match_ys.len();
                    if !match_ys.is_empty() {
                        self.find_active_idx = if ch == 16 {
                            if self.find_active_idx == 0 { match_ys.len() - 1 } else { self.find_active_idx - 1 }
                        } else {
                            (self.find_active_idx + 1) % match_ys.len()
                        };
                        let target_y = (match_ys[self.find_active_idx] - 90).max(0);
                        let max_s = (self.engine.current().content_height - 200).max(0);
                        self.engine.current_mut().scroll_y = target_y.clamp(0, max_s);
                    }
                }
            } else if ch == 0xE02B {
                // Keep text on Ctrl+A (do not wipe!)
            } else if ch == 8 {
                self.engine.find_query.pop();
                self.find_active_idx = 0;
            } else if is_printable(ch)
                && self.engine.find_query.chars().count() < 64
                && let Some(c) = char::from_u32(ch)
                && !c.is_control()
            {
                self.engine.find_query.push(c);
                self.find_active_idx = 0;
            }
            return act;
        }

        // 3. In-page `<input>` form typing (Enter submits real `<form action>` if present!)
        if self.eco.form_state.focused_field.is_some() {
            if ch == 27 {
                self.eco.form_state.focused_field = None;
            } else if ch == 13 {
                let key = self.eco.form_state.focused_field.clone().unwrap_or_default();
                let val = self.eco.form_state.value_of(&key).to_string();
                let form_action = self
                    .engine
                    .current()
                    .web_render
                    .hit_targets
                    .iter()
                    .find(|h| h.dom_id.as_deref() == Some(key.as_str()) || h.form_action.is_some())
                    .and_then(|h| h.form_action.clone());
                self.eco.form_state.focused_field = None;
                if let Some(act_url) = form_action {
                    let fields: Vec<(String, String)> = self
                        .eco
                        .form_state
                        .values
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect();
                    let submit_url = AtlasTab::build_form_submit_url(&act_url, &fields);
                    self.navigate_smart(&submit_url, ww);
                } else if !val.trim().is_empty() {
                    self.navigate_smart(&val, ww);
                }
            } else if ch == 8 {
                self.eco.form_state.backspace();
            } else if is_printable(ch)
                && let Some(c) = char::from_u32(ch)
                && !c.is_control()
            {
                self.eco.form_state.type_char(c);
            }
            return act;
        }

        // 4. Keyboard scroll (zoom-accurate Up/Down/PageUp/PageDown/Home/End) or start typing on Start Page!
        let dev_h = self.active_devtools_h(self.last_window_h);
        let vh = (self.last_window_h - CHROME_TOP_H - 2 - dev_h).max(160);
        let vis_doc = self.visible_doc_h(vh);
        let max_s = (self.engine.current().content_height - vis_doc).max(0);
        if ch == 16 {
            let s = &mut self.engine.current_mut().scroll_y;
            *s = (*s - 56).max(0);
        } else if ch == 17 {
            let s = &mut self.engine.current_mut().scroll_y;
            *s = (*s + 56).min(max_s);
        } else if ch == 0xE02D {
            let s = &mut self.engine.current_mut().scroll_y;
            *s = (*s - (vh - 40).max(120)).max(0);
        } else if ch == 0xE02E {
            let s = &mut self.engine.current_mut().scroll_y;
            *s = (*s + (vh - 40).max(120)).min(max_s);
        } else if ch == 0xE02F {
            self.engine.current_mut().scroll_y = 0;
        } else if ch == 0xE030 {
            self.engine.current_mut().scroll_y = max_s;
        } else if self.engine.current().is_start_page
            && is_printable(ch)
            && let Some(c) = char::from_u32(ch)
            && !c.is_control()
        {
            self.start_box_focused = true;
            self.url_bar_focused = false;
            self.url_bar_select_all = false;
            self.url_bar_text.clear();
            self.url_bar_text.push(c);
        }
        act
    }
}

fn matches_net_filter(req: &NetworkLogEntry, filter: u8) -> bool {
    match filter {
        1 => req.resource_type == "Doc",
        2 => req.resource_type == "CSS",
        3 => req.resource_type == "Img",
        4 => req.resource_type == "JS",
        5 => req.resource_type == "Bin",
        _ => true,
    }
}

fn extract_net_name(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("svg://") {
        return format!("svg/{rest}");
    }
    if url.starts_with("data:image/") {
        return String::from("data:image/...");
    }
    let clean = url.split('#').next().unwrap_or(url);
    let no_qs = clean.split('?').next().unwrap_or(clean);
    if let Some((_, after)) = no_qs.split_once("://") {
        if let Some((host, path)) = after.split_once('/') {
            let trimmed = path.trim_end_matches('/');
            if trimmed.is_empty() {
                return format!("{host}/");
            }
            if let Some(last) = trimmed.rsplit('/').next()
                && !last.is_empty()
            {
                return last.to_string();
            }
            return format!("{host}/");
        }
        return format!("{after}/");
    }
    no_qs.to_string()
}

fn format_bytes_compact(bytes: usize) -> String {
    if bytes == 0 {
        String::from("0 B")
    } else if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        let kb10 = (bytes * 10) / 1024;
        format!("{}.{} KB", kb10 / 10, kb10 % 10)
    } else {
        let mb100 = (bytes as u64 * 100) / (1024 * 1024);
        format!("{}.{:02} MB", mb100 / 100, mb100 % 100)
    }
}

fn is_light_rgb(c: Rgba) -> bool {
    let lum = (c.r as u32) * 299 + (c.g as u32) * 587 + (c.b as u32) * 114;
    lum > 180_000
}

fn maybe_dark_bg(c: Rgba, dark_override: bool) -> Rgba {
    if dark_override && is_light_rgb(c) && c.a > 120 {
        Rgba::from_hex_alpha(0x1E293B, c.a)
    } else {
        c
    }
}

#[allow(dead_code)]
fn extract_google_search_query(url: &str) -> Option<String> {
    let low = url.to_ascii_lowercase();
    let after = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://"))?;
    let (host, rest) = after.split_once('/')?;
    if !(host.starts_with("www.google.") || host.starts_with("google.")) {
        return None;
    }
    if !rest.starts_with("search?") {
        return None;
    }
    let orig_qs = url.split_once('?')?.1;
    for pair in orig_qs.split('&') {
        if let Some(raw) = pair.strip_prefix("q=") {
            return Some(percent_decode_utf8(raw));
        }
    }
    None
}

fn extract_search_query_display(url: &str) -> Option<String> {
    let qs = url.strip_prefix("atlas://search?")?;
    for pair in qs.split('&') {
        if let Some(raw) = pair.strip_prefix("q=") {
            return Some(percent_decode_utf8(raw));
        }
    }
    None
}

fn percent_decode_utf8(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        if b[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(b[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[allow(clippy::too_many_arguments)]
fn fill_rect_clipped(
    fb: &mut [u8],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    c: Rgba,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
) {
    if c.a == 0 || w <= 0 || h <= 0 {
        return;
    }
    let x0 = x.max(cx0);
    let y0 = y.max(cy0);
    let x1 = (x + w).min(cx1);
    let y1 = (y + h).min(cy1);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    fill_rect_alpha(fb, x0, y0, x1 - x0, y1 - y0, c.to_u32(), c.a);
}

#[allow(clippy::too_many_arguments)]
fn fill_gradient_clipped(
    fb: &mut [u8],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    from: Rgba,
    to: Rgba,
    horizontal: bool,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
) {
    crate::gfx::fill_linear_gradient_clipped(
        fb,
        x,
        y,
        w,
        h,
        radius,
        (from.r, from.g, from.b, from.a),
        (to.r, to.g, to.b, to.a),
        horizontal,
        cx0,
        cy0,
        cx1,
        cy1,
    );
}

/// Crisp aspect-preserving (`object-cover` center-crop or `object-contain`) rounded-corner image blitter!
#[allow(clippy::too_many_arguments)]
fn blit_web_image_clipped(
    fb: &mut [u8],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    iw: u32,
    ih: u32,
    rgba: &[u8],
    object_cover: bool,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
) {
    crate::gfx::blit_rgba_web_image_clipped(fb, x, y, w, h, radius, iw, ih, rgba, object_cover, cx0, cy0, cx1, cy1);
}

/// Clean anti-aliased Lucide vector icon glyphs (`<i data-lucide="...">`) — 25+ crisp vector paths (zero diagonal dashes!).
fn draw_lucide_glyph(fb: &mut [u8], x: i32, y: i32, size: i32, name: &str, col: u32, a: u8) {
    let cx = x as f32 + (size as f32) * 0.5;
    let cy = y as f32 + (size as f32) * 0.5;
    let r = (size as f32) * 0.36;
    match name {
        "arrow-right" => {
            draw_aa_line(fb, cx - r, cy, cx + r, cy, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.25, cy - r * 0.7, cx + r, cy, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.25, cy + r * 0.7, cx + r, cy, 1.4, col, a);
        }
        "arrow-up-right" => {
            draw_aa_line(fb, cx - r * 0.75, cy + r * 0.75, cx + r * 0.75, cy - r * 0.75, 1.4, col, a);
            draw_aa_line(fb, cx - r * 0.05, cy - r * 0.75, cx + r * 0.75, cy - r * 0.75, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.75, cy - r * 0.75, cx + r * 0.75, cy + r * 0.05, 1.4, col, a);
        }
        "alert-circle" => {
            draw_rounded_border(fb, x + 2, y + 2, (size - 4).max(8), (size - 4).max(8), (size as f32) * 0.48, col, a);
            draw_aa_line(fb, cx, cy - r * 0.45, cx, cy + r * 0.12, 1.5, col, a);
            fill_aa_circle(fb, cx, cy + r * 0.50, 1.3, col, a);
        }
        "file-bar-chart" | "file-bar-chart-2" => {
            draw_rounded_border(fb, x + 3, y + 2, (size - 6).max(6), (size - 4).max(8), 2.5, col, a);
            draw_aa_line(fb, cx - r * 0.35, cy + r * 0.55, cx - r * 0.35, cy + r * 0.05, 1.4, col, a);
            draw_aa_line(fb, cx, cy + r * 0.55, cx, cy - r * 0.35, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.35, cy + r * 0.55, cx + r * 0.35, cy - r * 0.10, 1.4, col, a);
        }
        "package-check" => {
            draw_rounded_border(fb, x + 2, y + 3, (size - 4).max(8), (size - 6).max(6), 2.5, col, a);
            draw_aa_line(fb, cx - r * 0.4, cy + r * 0.05, cx - r * 0.05, cy + r * 0.4, 1.4, col, a);
            draw_aa_line(fb, cx - r * 0.05, cy + r * 0.4, cx + r * 0.5, cy - r * 0.25, 1.4, col, a);
        }
        "wrench" => {
            draw_aa_line(fb, cx - r * 0.65, cy + r * 0.65, cx + r * 0.35, cy - r * 0.35, 1.6, col, a);
            draw_rounded_border(fb, (cx + r * 0.05) as i32, (cy - r * 0.85) as i32, (r * 0.85).max(5.0) as i32, (r * 0.85).max(5.0) as i32, r * 0.4, col, a);
        }
        "chevron-down" => {
            draw_aa_line(fb, cx - r * 0.75, cy - r * 0.25, cx, cy + r * 0.45, 1.4, col, a);
            draw_aa_line(fb, cx, cy + r * 0.45, cx + r * 0.75, cy - r * 0.25, 1.4, col, a);
        }
        "chevron-right" => {
            draw_aa_line(fb, cx - r * 0.25, cy - r * 0.7, cx + r * 0.45, cy, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.45, cy, cx - r * 0.25, cy + r * 0.7, 1.4, col, a);
        }
        "check" | "check-circle" | "check-circle-2" | "check-square" | "book-open-check" => {
            draw_rounded_border(fb, x + 2, y + 2, (size - 4).max(8), (size - 4).max(8), (size as f32) * 0.42, col, a / 2);
            draw_aa_line(fb, cx - r * 0.55, cy + r * 0.05, cx - r * 0.1, cy + r * 0.52, 1.5, col, a);
            draw_aa_line(fb, cx - r * 0.1, cy + r * 0.52, cx + r * 0.65, cy - r * 0.42, 1.5, col, a);
        }
        "phone" | "phone-call" => {
            // Crisp curved handset C-arc (stays sharp and recognizable even at 12x12px!)
            let sw = if size <= 14 { 1.15 } else { 1.45 };
            draw_aa_line(fb, cx - r * 0.62, cy - r * 0.68, cx - r * 0.25, cy - r * 0.35, sw, col, a);
            draw_aa_line(fb, cx - r * 0.62, cy - r * 0.68, cx - r * 0.52, cy + r * 0.05, sw, col, a);
            draw_aa_line(fb, cx - r * 0.52, cy + r * 0.05, cx - r * 0.05, cy + r * 0.52, sw, col, a);
            draw_aa_line(fb, cx - r * 0.05, cy + r * 0.52, cx + r * 0.68, cy + r * 0.62, sw, col, a);
            draw_aa_line(fb, cx + r * 0.35, cy + r * 0.25, cx + r * 0.68, cy + r * 0.62, sw, col, a);
            if size >= 14 {
                draw_aa_line(fb, cx + r * 0.22, cy - r * 0.58, cx + r * 0.58, cy - r * 0.22, 1.0, col, a);
            }
        }
        "mail" | "send" => {
            draw_rounded_border(fb, x + 2, y + 3, (size - 4).max(8), (size - 6).max(6), 2.0, col, a);
            draw_aa_line(fb, x as f32 + 3.0, y as f32 + 4.5, cx, cy + 1.0, 1.2, col, a);
            draw_aa_line(fb, (x + size) as f32 - 3.0, y as f32 + 4.5, cx, cy + 1.0, 1.2, col, a);
        }
        "calendar" | "clock" => {
            draw_rounded_border(fb, x + 2, y + 2, (size - 4).max(8), (size - 4).max(8), 3.0, col, a);
            draw_aa_line(fb, cx, cy - r * 0.45, cx, cy, 1.3, col, a);
            draw_aa_line(fb, cx, cy, cx + r * 0.45, cy + r * 0.2, 1.3, col, a);
        }
        "cpu" | "layout-grid" | "package" | "school" => {
            draw_rounded_border(fb, x + 3, y + 3, (size - 6).max(6), (size - 6).max(6), 2.5, col, a);
            draw_aa_line(fb, cx, y as f32 + 3.5, cx, (y + size) as f32 - 3.5, 1.1, col, a);
            draw_aa_line(fb, x as f32 + 3.5, cy, (x + size) as f32 - 3.5, cy, 1.1, col, a);
        }
        "shield" | "shield-check" | "award" | "trophy" => {
            draw_aa_line(fb, cx, cy - r, cx + r * 0.8, cy - r * 0.55, 1.4, col, a);
            draw_aa_line(fb, cx, cy - r, cx - r * 0.8, cy - r * 0.55, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.8, cy - r * 0.55, cx + r * 0.55, cy + r * 0.45, 1.4, col, a);
            draw_aa_line(fb, cx - r * 0.8, cy - r * 0.55, cx - r * 0.55, cy + r * 0.45, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.55, cy + r * 0.45, cx, cy + r, 1.4, col, a);
            draw_aa_line(fb, cx - r * 0.55, cy + r * 0.45, cx, cy + r, 1.4, col, a);
        }
        "users" | "user" | "message-circle" => {
            draw_rounded_border(fb, (cx - r * 0.5) as i32, (cy - r * 0.85) as i32, (r * 1.0).max(5.0) as i32, (r * 1.0).max(5.0) as i32, r * 0.5, col, a);
            draw_aa_line(fb, cx - r * 0.8, cy + r * 0.7, cx + r * 0.8, cy + r * 0.7, 1.4, col, a);
        }
        "map-pin" | "eye" => {
            draw_rounded_border(fb, (cx - r * 0.7) as i32, (cy - r * 0.7) as i32, (r * 1.4).max(6.0) as i32, (r * 1.4).max(6.0) as i32, r * 0.7, col, a);
            fill_aa_circle(fb, cx, cy, (r * 0.28).max(1.8), col, a);
        }
        "x" => {
            draw_aa_line(fb, cx - r * 0.6, cy - r * 0.6, cx + r * 0.6, cy + r * 0.6, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.6, cy - r * 0.6, cx - r * 0.6, cy + r * 0.6, 1.4, col, a);
        }
        "sparkles" => {
            draw_aa_line(fb, cx, cy - r * 0.85, cx, cy + r * 0.85, 1.3, col, a);
            draw_aa_line(fb, cx - r * 0.85, cy, cx + r * 0.85, cy, 1.3, col, a);
            draw_aa_line(fb, cx - r * 0.45, cy - r * 0.45, cx + r * 0.45, cy + r * 0.45, 1.0, col, a);
            draw_aa_line(fb, cx + r * 0.45, cy - r * 0.45, cx - r * 0.45, cy + r * 0.45, 1.0, col, a);
        }
        "menu" => {
            draw_aa_line(fb, cx - r, cy - r * 0.55, cx + r, cy - r * 0.55, 1.4, col, a);
            draw_aa_line(fb, cx - r, cy, cx + r, cy, 1.4, col, a);
            draw_aa_line(fb, cx - r, cy + r * 0.55, cx + r, cy + r * 0.55, 1.4, col, a);
        }
        _ => {
            // Crisp outline ring + center dot for any other Lucide icon
            draw_rounded_border(fb, x + 3, y + 3, (size - 6).max(6), (size - 6).max(6), (size as f32) * 0.35, col, a);
            fill_aa_circle(fb, cx, cy, (r * 0.25).max(1.8), col, a);
        }
    }
}

/// Crisp 8-tooth anti-aliased vector Settings Gear icon (never renders as a flat circle-dot!).
fn draw_vector_gear(fb: &mut [u8], cx: f32, cy: f32, r: f32, col: u32, a: u8) {
    let tooth_in = r * 0.78;
    let tooth_out = r * 1.24;
    for i in 0..8 {
        let ang = (i as f32) * core::f32::consts::FRAC_PI_4;
        let cos_a = ang.cos();
        let sin_a = ang.sin();
        draw_aa_line(
            fb,
            cx + tooth_in * cos_a,
            cy + tooth_in * sin_a,
            cx + tooth_out * cos_a,
            cy + tooth_out * sin_a,
            1.6,
            col,
            a,
        );
    }
    let outer_d = ((r * 1.65) as i32).max(6);
    draw_rounded_border(
        fb,
        (cx - (outer_d as f32) * 0.5) as i32,
        (cy - (outer_d as f32) * 0.5) as i32,
        outer_d,
        outer_d,
        (outer_d as f32) * 0.5,
        col,
        a,
    );
    fill_aa_circle(fb, cx, cy, (r * 0.36).max(1.6), col, a);
}

/// Crisp 5-point anti-aliased vector bookmark star (never relies on missing Unicode TTF glyphs!).
fn draw_vector_star(fb: &mut [u8], cx: f32, cy: f32, outer_r: f32, col: u32, filled: bool) {
    let inner_r = outer_r * 0.44;
    let mut pts = [(0.0f32, 0.0f32); 10];
    for (i, pt) in pts.iter_mut().enumerate() {
        let ang = -core::f32::consts::FRAC_PI_2 + (i as f32) * core::f32::consts::PI / 5.0;
        let r = if i % 2 == 0 { outer_r } else { inner_r };
        *pt = (cx + r * ang.cos(), cy + r * ang.sin());
    }
    if filled {
        fill_aa_circle(fb, cx, cy, inner_r * 0.95, col, 240);
    }
    for i in 0..10 {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % 10];
        draw_aa_line(fb, x0, y0, x1, y1, if filled { 1.5 } else { 1.2 }, col, 235);
    }
}
