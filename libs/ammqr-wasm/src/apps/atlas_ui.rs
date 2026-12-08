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
use ammqr_core::atlas_engine::{AtlasBrowserEngine, AtlasTab, extract_display_domain, extract_reader_article};
use ammqr_core::atlas_web::{HitKind, PaintOp, Rgba, TextAlign};

use crate::gfx::{
    FB_LEN, HEIGHT, WIDTH, draw_aa_line, draw_progress_pie, draw_rounded_border, draw_soft_shadow,
    draw_sym_chevron_left, draw_sym_chevron_right, draw_sym_refresh, draw_sym_search_sm,
    fill_aa_circle, fill_rect_alpha, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};

const TAB_BAR_H: i32 = 34;
const NAV_BAR_H: i32 = 40;
const CHROME_TOP_H: i32 = TAB_BAR_H + NAV_BAR_H; // 74px total ultra-clean Ladybird chrome
const DEVTOOLS_TAB_WIDTHS: [i32; 6] = [106, 74, 68, 70, 70, 68];

#[derive(Clone, Debug, Default)]
pub struct AtlasAction {
    pub toast: Option<String>,
    pub launch_wine_exe: Option<String>,
}

/// Theme-adaptive palette for the Ladybird browser chrome ONLY (never alters webpage colors!).
#[derive(Clone, Copy)]
struct ChromePalette {
    bar_bg: u32,
    tab_active_bg: u32,
    tab_idle_bg: u32,
    field_bg: u32,
    field_border: u32,
    divider: u32,
    ink: u32,
    sub: u32,
    muted: u32,
    menu_bg: u32,
    menu_hover: u32,
    start_bg: u32,
    start_card: u32,
}

impl ChromePalette {
    fn for_mode(light_mode: bool, private: bool) -> Self {
        if private {
            Self {
                bar_bg: 0x1A132B,
                tab_active_bg: 0x291E45,
                tab_idle_bg: 0x140E22,
                field_bg: 0x120D1F,
                field_border: 0x5B3EA8,
                divider: 0x322452,
                ink: 0xF5F3FF,
                sub: 0xC4B5FD,
                muted: 0x9483B8,
                menu_bg: 0x1D1530,
                menu_hover: 0x2E224D,
                start_bg: 0x130E20,
                start_card: 0x211838,
            }
        } else if light_mode {
            Self {
                bar_bg: 0xF1F5F9,
                tab_active_bg: 0xFFFFFF,
                tab_idle_bg: 0xE2E8F0,
                field_bg: 0xFFFFFF,
                field_border: 0xCBD5E1,
                divider: 0xE2E8F0,
                ink: 0x0F172A,
                sub: 0x475569,
                muted: 0x64748B,
                menu_bg: 0xFFFFFF,
                menu_hover: 0xF1F5F9,
                start_bg: 0xF8FAFC,
                start_card: 0xFFFFFF,
            }
        } else {
            Self {
                bar_bg: 0x151B28,
                tab_active_bg: 0x222C3F,
                tab_idle_bg: 0x111722,
                field_bg: 0x0D131F,
                field_border: 0x2B3952,
                divider: 0x243147,
                ink: 0xF1F5F9,
                sub: 0xCBD5E1,
                muted: 0x8B9BB4,
                menu_bg: 0x182132,
                menu_hover: 0x24334D,
                start_bg: 0x0F1623,
                start_card: 0x182234,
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
    /// True when the user clicked the centered search box on the clean Start Page.
    pub start_box_focused: bool,
    /// Single clean `[ ≡ ]` Ladybird menu popover toggle.
    pub menu_open: bool,
    pub last_light_mode: bool,
    pub last_locale: usize,
    pub last_window_h: i32,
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
            start_box_focused: false,
            menu_open: false,
            last_light_mode: false,
            last_locale: 0,
            last_window_h: 584,
        }
    }

    pub fn tick(&mut self, dt_ms: u32) {
        self.engine.tick_loading(dt_ms);
    }

    fn tab_width(&self, ww: i32) -> i32 {
        let tab_count = self.engine.tabs.len().max(1) as i32;
        let max_tabs_area = (ww - 130).max(180);
        172.min((max_tabs_area / tab_count).max(92))
    }

    pub fn has_floating_overlay(&self) -> bool {
        self.menu_open
            || self.engine.downloads_open
            || (self.url_bar_focused && !self.url_bar_text.is_empty())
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

    pub fn relayout_visible(&mut self, ww: i32) {
        let vw = self.viewport_width(ww);
        let scaled_vw = ((vw * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
        self.engine.last_viewport_w = scaled_vw;
        self.engine.current_mut().relayout(scaled_vw);
        if self.eco.split_view.active && self.eco.split_view.secondary_tab_idx < self.engine.tabs.len() {
            let sec = self.eco.split_view.secondary_tab_idx;
            if sec != self.engine.active_tab {
                self.engine.tabs[sec].relayout(scaled_vw);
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
                let dev_h = if self.engine.devtools_open { 206 } else { 0 };
                let vh = (self.last_window_h - CHROME_TOP_H - 2 - dev_h).max(160);
                let max_s = (self.engine.current().content_height - vh).max(0);
                self.engine.current_mut().scroll_y = ty.clamp(0, max_s);
            }
            return;
        }
        self.url_bar_focused = false;
        self.url_bar_select_all = false;
        self.start_box_focused = false;
        self.menu_open = false;
        self.engine.command_bar_open = false;

        let resolved = self.eco.resolve_smart_omnibox(trimmed);
        let scaled_vw = ((self.viewport_width(ww) * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
        self.engine.navigate(&resolved, scaled_vw);
        let title = self.engine.current().title.clone();
        let final_u = self.engine.current().url.clone();
        self.eco.record_visit(&title, &final_u);
    }

    fn focus_url_bar(&mut self) {
        self.menu_open = false;
        self.engine.downloads_open = false;
        self.start_box_focused = false;
        self.url_bar_focused = true;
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
        fb: &mut [u8; FB_LEN],
        _blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        accent: u32,
        light_mode: bool,
    ) {
        self.last_light_mode = light_mode;
        self.last_window_h = wh;
        text.set_auto_heal_glyphs(self.eco.settings.auto_heal_glyphs);
        let pal = ChromePalette::for_mode(light_mode, self.eco.private_window);

        // Auto-relayout if window width changed (e.g. Maximize / Snap / Corner Resize!)
        let expected_vw = ((self.viewport_width(ww) * 100) / (self.eco.zoom_pct as i32).clamp(75, 150)).max(320);
        if !self.engine.current().is_start_page && (self.engine.last_viewport_w - expected_vw).abs() > 4 {
            self.relayout_visible(ww);
        }

        // Clean window background base (rounded frame)
        fill_rounded_rect(fb, wx, wy, ww, wh, 14.0, pal.bar_bg, 255);

        // 1. Minimal Ladybird Tab Strip (`34px`)
        self.draw_tab_strip(fb, text, wx, wy, ww, accent, pal);

        // 2. Single Clean Navigation Toolbar (`40px`) + Direct DevTools (`</>`) & Settings (`⚙`) pills
        self.draw_nav_toolbar(fb, text, wx, wy + TAB_BAR_H, ww, accent, pal);

        // Crisp 1px chrome bottom divider + Sleek Modern 2px Animated Loading Shimmer Progress Bar (NO primitive Loading screen!)
        fill_rect_alpha(fb, wx + 1, wy + CHROME_TOP_H, ww - 2, 1, pal.divider, 255);
        let cur_loading = self.engine.current().is_loading;
        let cur_prog = self.engine.current().load_progress;
        if cur_loading {
            let pw = (((ww - 2) as f32) * cur_prog.clamp(0.08, 0.96)) as i32;
            fill_rect_alpha(fb, wx + 1, wy + CHROME_TOP_H - 1, pw, 2, accent, 255);
            // Leading subtle luminous tip
            fill_rect_alpha(fb, (wx + 1 + pw - 22).max(wx + 1), wy + CHROME_TOP_H - 1, 22.min(pw), 2, 0xFFFFFF, 140);
        }

        // 3. Full-Bleed Web Viewport (supports Split View side-by-side too!)
        let dr_w = self.right_drawer_w();
        let dev_h = if self.engine.devtools_open { 206 } else { 0 };
        let vx = wx + 1;
        let vy = wy + CHROME_TOP_H + 1;
        let vw = (ww - dr_w - 2).max(240);
        let vh = (wh - CHROME_TOP_H - 2 - dev_h).max(120);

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
                self.draw_start_page(fb, text, vx, vy, left_w, vh, accent, pal);
            } else {
                self.draw_web_viewport_for_tab(fb, text, active_idx, vx, vy, left_w, vh, accent);
            }
            fill_rect_alpha(fb, vx + left_w, vy, 2, vh, pal.divider, 255);
            if self.engine.tabs[sec_idx].is_start_page {
                self.draw_start_page(fb, text, right_x, vy, right_w, vh, accent, pal);
            } else {
                self.draw_web_viewport_for_tab(fb, text, sec_idx, right_x, vy, right_w, vh, accent);
            }
        } else if self.engine.current().is_start_page {
            self.draw_start_page(fb, text, vx, vy, vw, vh, accent, pal);
        } else if self.engine.current().reader_mode {
            self.draw_reader_mode(fb, text, vx, vy, vw, vh, pal);
        } else {
            self.draw_web_viewport(fb, text, vx, vy, vw, vh, accent);
        }

        // 4. Optional Right Drawer (only when opened from `[ ≡ ]` menu: Bookmarks / History / Privacy)
        if dr_w > 0 {
            self.draw_right_drawer(fb, text, wx + ww - dr_w, vy, dr_w - 1, vh, accent, pal);
        }

        // 5. Optional Bottom DevTools Drawer (only when toggled via `[ ≡ ]` -> Inspect / DevTools)
        if dev_h > 0 {
            self.draw_devtools_drawer(fb, text, wx + 1, wy + wh - dev_h, ww - 2, dev_h - 1, accent, pal);
        }

        // Crisp subtle window rim
        draw_rounded_border(fb, wx, wy, ww, wh, 14.0, pal.divider, 220);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_tab_strip(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        accent: u32,
        pal: ChromePalette,
    ) {
        let mut tx = wx + 76; // Clears macOS traffic lights cleanly
        let tab_w = self.tab_width(ww);

        for (i, tab) in self.engine.tabs.iter().enumerate() {
            let active = i == self.engine.active_tab;
            if active {
                fill_rounded_rect(fb, tx, wy + 5, tab_w - 4, TAB_BAR_H - 5, 8.0, pal.tab_active_bg, 255);
                draw_rounded_border(fb, tx, wy + 5, tab_w - 4, TAB_BAR_H - 5, 8.0, pal.divider, 180);
            } else {
                fill_rounded_rect(fb, tx, wy + 7, tab_w - 4, TAB_BAR_H - 9, 7.0, pal.tab_idle_bg, 150);
            }
            // Minimal favicon dot
            let dot_col = if active { accent } else { pal.muted };
            fill_aa_circle(fb, (tx + 13) as f32, (wy + 18) as f32, 3.2, dot_col, 235);
            let label = if tab.title.is_empty() { "New Tab" } else { tab.title.as_str() };
            text.draw_clipped(
                fb,
                if active { FontKind::SansSemiBold } else { FontKind::SansRegular },
                11,
                tx + 22,
                wy + 11,
                tx + tab_w - 28,
                label,
                if active { pal.ink } else { pal.sub },
                250,
            );
            text.draw(fb, FontKind::SansRegular, 10, tx + tab_w - 18, wy + 11, "x", pal.muted, 210);
            tx += tab_w;
        }

        // `+` New Tab button right beside last tab
        if tx + 28 < wx + ww - 12 {
            fill_rounded_rect(fb, tx + 2, wy + 7, 24, 22, 6.0, pal.tab_idle_bg, 180);
            text.draw(fb, FontKind::SansSemiBold, 14, tx + 9, wy + 9, "+", pal.sub, 240);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_nav_toolbar(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        y: i32,
        ww: i32,
        accent: u32,
        pal: ChromePalette,
    ) {
        fill_rect_alpha(fb, wx + 1, y, ww - 2, NAV_BAR_H, pal.tab_active_bg, 255);
        let cur = self.engine.current();

        // Back / Forward / Reload (`wx + 12 .. wx + 102`)
        let can_back = !cur.history_back.is_empty();
        let can_fwd = !cur.history_fwd.is_empty();
        draw_sym_chevron_left(fb, (wx + 24) as f32, (y + 20) as f32, if can_back { pal.ink } else { pal.muted }, if can_back { 245 } else { 110 });
        draw_sym_chevron_right(fb, (wx + 52) as f32, (y + 20) as f32, if can_fwd { pal.ink } else { pal.muted }, if can_fwd { 245 } else { 110 });
        draw_sym_refresh(fb, (wx + 82) as f32, (y + 20) as f32, pal.sub, 235);

        // Full-Width Clean Inline `LocationEdit` (`wx + 104 .. wx + ww - 116`) + DevTools `</>` + Settings + `[ ≡ ]`
        let bar_x = wx + 104;
        let bar_w = (ww - 220).max(200);
        let bar_y = y + 6;
        let bar_h = 28;
        fill_rounded_rect(fb, bar_x, bar_y, bar_w, bar_h, 8.0, pal.field_bg, 255);
        if self.url_bar_focused {
            draw_rounded_border(fb, bar_x, bar_y, bar_w, bar_h, 8.0, accent, 240);
        } else {
            draw_rounded_border(fb, bar_x, bar_y, bar_w, bar_h, 8.0, pal.field_border, 220);
        }

        // Left icon inside address bar: loading accent ring, green TLS dot, or search glass
        if cur.is_loading {
            fill_aa_circle(fb, (bar_x + 14) as f32, (bar_y + 14) as f32, 4.5, accent, 245);
        } else if cur.is_start_page || cur.url.starts_with("atlas://search") || self.url_bar_focused {
            draw_sym_search_sm(fb, (bar_x + 15) as f32, (bar_y + 14) as f32, pal.muted, 220);
        } else if cur.tls_secure {
            fill_aa_circle(fb, (bar_x + 14) as f32, (bar_y + 14) as f32, 4.0, 0x10B981, 240);
        } else {
            fill_aa_circle(fb, (bar_x + 14) as f32, (bar_y + 14) as f32, 4.0, 0xF59E0B, 240);
        }

        // Inline editable URL / Search text (localized cleanly — NEVER mirrors when Start Page box is focused!)
        let is_tr = self.last_locale == 1;
        let top_bar_editing = self.url_bar_focused && !self.start_box_focused;
        let (display_txt, txt_col) = if top_bar_editing {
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
        if top_bar_editing && self.url_bar_select_all && !self.url_bar_text.is_empty() {
            let sel_w = text.measure(FontKind::SansRegular, 12, &display_txt).min(bar_w - 60);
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

        // Trailing bookmark star inside `LocationEdit`
        let is_bm = !cur.is_start_page && self.eco.bookmarks.iter().any(|b| b.url == cur.url);
        let star_col = if is_bm { 0xF59E0B } else { pal.muted };
        draw_vector_star(fb, (bar_x + bar_w - 15) as f32, (bar_y + 14) as f32, 6.0, star_col, is_bm);

        // Direct DevTools Render Doctor button (`</>`)
        let dt_x = wx + ww - 106;
        let my = y + 6;
        fill_rounded_rect(fb, dt_x, my, 30, 28, 7.0, if self.engine.devtools_open { accent } else { pal.tab_idle_bg }, if self.engine.devtools_open { 235 } else { 150 });
        text.draw(fb, FontKind::MonoMedium, 10, dt_x + 5, my + 8, "</>", if self.engine.devtools_open { 0xFFFFFF } else { pal.ink }, 245);
        // Subtle green/amber diagnostic indicator dot when Render Doctor healed or spotted issues
        let issue_cnt = cur.failed_assets.len() + cur.web_render.diagnostics.iter().filter(|d| d.severity > 0).count();
        if issue_cnt > 0 || text.healed_glyph_count > 0 {
            let dot_c = if issue_cnt > 0 { 0xF59E0B } else { 0x10B981 };
            fill_aa_circle(fb, (dt_x + 26) as f32, (my + 5) as f32, 3.0, dot_c, 250);
        }

        // Direct Atlas Settings button (crisp 8-tooth vector gear!)
        let st_x = wx + ww - 72;
        let st_open = self.eco.active_drawer == AtlasDrawerPanel::Settings;
        fill_rounded_rect(fb, st_x, my, 28, 28, 7.0, if st_open { accent } else { pal.tab_idle_bg }, if st_open { 235 } else { 150 });
        let gcol = if st_open { 0xFFFFFF } else { pal.ink };
        draw_vector_gear(fb, (st_x + 14) as f32, (my + 14) as f32, 5.2, gcol, 240);

        // Far-right single clean `[ ≡ ]` Menu button
        let mx = wx + ww - 40;
        if self.menu_open {
            fill_rounded_rect(fb, mx, my, 28, 28, 7.0, pal.tab_idle_bg, 240);
        }
        for row in 0..3 {
            fill_rect_alpha(fb, mx + 7, my + 9 + row * 5, 14, 2, pal.ink, 225);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_start_page(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        accent: u32,
        pal: ChromePalette,
    ) {
        fill_rect_alpha(fb, vx, vy, vw, vh, pal.start_bg, 255);
        let cx = vx + vw / 2;
        let cy = vy + (vh / 2) - 108;

        // Clean minimalist Atlas wordmark
        let title = if self.eco.private_window { "Atlas Private" } else { "Atlas" };
        let tw = text.measure(FontKind::SansSemiBold, 34, title);
        text.draw(fb, FontKind::SansSemiBold, 34, cx - tw / 2, cy, title, pal.ink, 255);

        // Clean centered direct Search / URL Box
        let bar_w = 500.min(vw - 64);
        let bx = cx - bar_w / 2;
        let by = cy + 56;
        if !self.last_light_mode {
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
            240,
        );
        draw_sym_search_sm(fb, (bx + 18) as f32, (by + 22) as f32, pal.muted, 235);
        let is_tr = self.last_locale == 1;
        // Only mirror typed text in Start Box when Start Box itself is focused (fixes duplicate mirroring!)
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

        // Clean 5-Shortcut Minimal Row (zero marketing noise, zero telemetry strip!)
        let count = self.eco.bookmarks.len().min(5);
        let gap = 18;
        let tile_w = 88;
        let total_w = (count as i32) * tile_w + ((count as i32) - 1) * gap;
        let fx0 = cx - total_w / 2;
        let fy = by + 68;
        let chip_cols = [0xC2410C, 0x0284C7, 0x334155, 0x16A34A, 0x7C3AED];

        for (i, bm) in self.eco.bookmarks.iter().take(count).enumerate() {
            let x = fx0 + (i as i32) * (tile_w + gap);
            let col = chip_cols[i % chip_cols.len()];
            fill_rounded_rect(fb, x + 18, fy, 52, 52, 13.0, pal.start_card, 255);
            draw_rounded_border(fb, x + 18, fy, 52, 52, 13.0, pal.divider, 210);
            let mw = text.measure(FontKind::SansSemiBold, 15, &bm.mono);
            text.draw(fb, FontKind::SansSemiBold, 15, x + 44 - mw / 2, fy + 17, &bm.mono, col, 252);
            let lw = text.measure(FontKind::SansRegular, 11, &bm.title);
            text.draw_clipped(fb, FontKind::SansRegular, 11, (x + 44 - lw / 2).max(x), fy + 60, x + tile_w, &bm.title, pal.sub, 245);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_web_viewport(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        accent: u32,
    ) {
        self.draw_web_viewport_for_tab(fb, text, self.engine.active_tab, vx, vy, vw, vh, accent);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_web_viewport_for_tab(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        tab_idx: usize,
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        accent: u32,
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
            (vx + vw).min(WIDTH as i32),
            (vy + vh).min(HEIGHT as i32),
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
                PaintOp::FillLinearGradient { x, y, w, h, from, to, horizontal, .. } => {
                    let sx = vx + sc(*x);
                    let sy = vy + sc(*y - scroll);
                    let sw = sc(*w);
                    let sh = sc(*h);
                    if sy + sh < clip_y0 || sy >= clip_y1 || sx + sw < clip_x0 || sx >= clip_x1 {
                        continue;
                    }
                    fill_gradient_clipped(fb, sx, sy, sw, sh, *from, *to, *horizontal, clip_x0, clip_y0, clip_x1, clip_y1);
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
                        FontKind::SansSemiBold
                    } else {
                        FontKind::SansRegular
                    };
                    let smw = sc(*max_w);
                    let measured = text.measure(fk, fsz, txt);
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
                    if sy + ssz < clip_y0 || sy >= clip_y1 || sx + ssz < clip_x0 || sx >= clip_x1 {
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
                            fill_rounded_rect(fb, sx, sy, sw, sh, sc(*radius) as f32, bg.to_u32(), bg.a);
                            draw_rounded_border(fb, sx, sy, sw, sh, sc(*radius) as f32, if focused { accent } else { border.to_u32() }, 235);
                        } else {
                            fill_rect_alpha(fb, vx0, vy0, vx1 - vx0, vy1 - vy0, bg.to_u32(), bg.a);
                        }
                        let ty = sy + (sh - 14) / 2;
                        if ty >= clip_y0 && ty + 14 <= clip_y1 {
                            let col = if typed.is_empty() && !focused { 0x94A3B8 } else { color.to_u32() };
                            text.draw_clipped(fb, FontKind::SansRegular, 12, sx + 10, ty, (sx + sw - 8).min(clip_x1), &shown, col, 245);
                        }
                    }
                }
            }
        }

        // 3. Subtle Ladybird Vertical Scrollbar Thumb
        if tab.content_height > vh + 12 && vh > 16 {
            let track_h = (vh - 12).max(28);
            let min_thumb = 24i64.min(track_h as i64);
            let thumb_h = ((vh as i64 * track_h as i64) / tab.content_height.max(1) as i64)
                .clamp(min_thumb, track_h as i64) as i32;
            let max_scroll = (tab.content_height - vh).max(1);
            let thumb_y = vy + 6 + ((scroll as i64 * (track_h - thumb_h).max(0) as i64) / max_scroll as i64) as i32;
            fill_rounded_rect(fb, vx + vw - 9, thumb_y, 5, thumb_h, 2.5, 0x64748B, 120);
        }

        // 4. Floating `Ctrl+F` Find-in-Page Pill Overlay
        if self.engine.find_open {
            let pal = ChromePalette::for_mode(self.last_light_mode, self.eco.private_window);
            let fw = 276.min(vw - 24);
            let fx = vx + vw - fw - 18;
            let fy = vy + 10;
            draw_soft_shadow(fb, fx, fy, fw, 34, 10.0);
            fill_rounded_rect(fb, fx, fy, fw, 34, 10.0, pal.menu_bg, 250);
            draw_rounded_border(fb, fx, fy, fw, 34, 10.0, accent, 220);
            let shown = if self.engine.find_query.is_empty() {
                String::from("Find in page... |")
            } else {
                format!("{}|", self.engine.find_query)
            };
            let badge = if self.engine.find_query.is_empty() {
                String::from("Esc")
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
        fb: &mut [u8; FB_LEN],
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
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        _accent: u32,
        pal: ChromePalette,
    ) {
        fill_rect_alpha(fb, x, y, 1, h, pal.divider, 255);
        fill_rect_alpha(fb, x + 1, y, w - 1, h, pal.menu_bg, 255);
        let title = match self.eco.active_drawer {
            AtlasDrawerPanel::Bookmarks => "Bookmarks",
            AtlasDrawerPanel::History => "History",
            AtlasDrawerPanel::PrivacyShield => "Privacy Shield",
            AtlasDrawerPanel::Settings => "Atlas Settings",
            _ => "Panel",
        };
        text.draw(fb, FontKind::SansSemiBold, 13, x + 14, y + 12, title, pal.ink, 255);
        text.draw(fb, FontKind::SansRegular, 12, x + w - 22, y + 12, "x", pal.muted, 230);
        fill_rect_alpha(fb, x + 12, y + 36, w - 24, 1, pal.divider, 255);

        let mut cy = y + 46;
        match self.eco.active_drawer {
            AtlasDrawerPanel::Bookmarks => {
                for bm in self.eco.bookmarks.iter().take(8) {
                    fill_rounded_rect(fb, x + 12, cy, w - 24, 42, 8.0, pal.start_card, 255);
                    draw_rounded_border(fb, x + 12, cy, w - 24, 42, 8.0, pal.divider, 200);
                    text.draw_clipped(fb, FontKind::SansSemiBold, 12, x + 22, cy + 7, x + w - 20, &bm.title, pal.ink, 250);
                    text.draw_clipped(fb, FontKind::MonoRegular, 9, x + 22, cy + 24, x + w - 20, &bm.url, pal.muted, 230);
                    cy += 48;
                }
            }
            AtlasDrawerPanel::History => {
                for h_it in self.eco.history.iter().take(7) {
                    fill_rounded_rect(fb, x + 12, cy, w - 24, 42, 8.0, pal.start_card, 255);
                    draw_rounded_border(fb, x + 12, cy, w - 24, 42, 8.0, pal.divider, 200);
                    text.draw_clipped(fb, FontKind::SansSemiBold, 11, x + 22, cy + 7, x + w - 20, &h_it.title, pal.ink, 250);
                    text.draw_clipped(fb, FontKind::MonoRegular, 9, x + 22, cy + 24, x + w - 20, &h_it.url, pal.muted, 230);
                    cy += 48;
                }
            }
            AtlasDrawerPanel::Settings => {
                let compact = h < 380;
                let row_h = if compact { 34 } else { 42 };
                let stride = if compact { 38 } else { 48 };
                let s = &self.eco.settings;
                let rows: [(&str, String, bool); 6] = [
                    ("Auto-Heal '?' Glyphs", if s.auto_heal_glyphs { "Active".into() } else { "Off".into() }, s.auto_heal_glyphs),
                    ("Native SVG & WebP", if s.native_svg_webp { "Active".into() } else { "Off".into() }, s.native_svg_webp),
                    ("Site Language", s.lang_label().into(), true),
                    ("Page Zoom", format!("{}% (- / +)", self.eco.zoom_pct), true),
                    ("Dark Site Reader", if self.eco.auto_dark_reader { "On".into() } else { "Original".into() }, self.eco.auto_dark_reader),
                    ("Search Engine", self.eco.search_engine.label().into(), true),
                ];
                for (lbl, val, on) in rows {
                    if cy + row_h <= y + h - 4 {
                        fill_rounded_rect(fb, x + 12, cy, w - 24, row_h, 8.0, pal.start_card, 255);
                        draw_rounded_border(fb, x + 12, cy, w - 24, row_h, 8.0, pal.divider, 200);
                        text.draw_clipped(fb, FontKind::SansMedium, if compact { 10 } else { 11 }, x + 20, cy + if compact { 4 } else { 6 }, x + w - 20, lbl, pal.ink, 250);
                        text.draw_clipped(fb, FontKind::MonoRegular, if compact { 9 } else { 10 }, x + 20, cy + if compact { 18 } else { 23 }, x + w - 20, &val, if on { _accent } else { pal.muted }, 240);
                    }
                    cy += stride;
                }
                let btn_h = if compact { 26 } else { 34 };
                if cy + 4 + btn_h <= y + h - 4 {
                    fill_rounded_rect(fb, x + 12, cy + 4, w - 24, btn_h, 8.0, _accent, 235);
                    let bt = "Open Render Doctor (F12)";
                    let bw = text.measure(FontKind::SansSemiBold, if compact { 10 } else { 11 }, bt);
                    text.draw(fb, FontKind::SansSemiBold, if compact { 10 } else { 11 }, x + (w - bw) / 2, cy + if compact { 10 } else { 15 }, bt, 0xFFFFFF, 255);
                }
            }
            _ => {
                let s1 = format!("Trackers Blocked: {}", self.engine.current().trackers_blocked);
                let s2 = format!("Shield Level: {}", self.eco.privacy.level.label());
                text.draw(fb, FontKind::SansRegular, 12, x + 14, cy, &s1, pal.ink, 245);
                text.draw(fb, FontKind::SansRegular, 12, x + 14, cy + 24, &s2, pal.sub, 245);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_devtools_drawer(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        accent: u32,
        pal: ChromePalette,
    ) {
        fill_rect_alpha(fb, x, y, w, h, pal.menu_bg, 255);
        fill_rect_alpha(fb, x, y, w, 1, pal.divider, 255);

        let mut tx = x + 14;
        for (ti, dt) in DevToolsTab::ALL.iter().enumerate() {
            let act = self.eco.devtools_tab == *dt;
            let lw = DEVTOOLS_TAB_WIDTHS[ti];
            if act {
                fill_rounded_rect(fb, tx, y + 5, lw, 22, 6.0, pal.tab_idle_bg, 255);
                draw_rounded_border(fb, tx, y + 5, lw, 22, 6.0, accent, 200);
            }
            let lbl_w = text.measure(FontKind::SansSemiBold, 11, dt.label());
            text.draw_clipped(fb, FontKind::SansSemiBold, 11, tx + ((lw - lbl_w) / 2).max(6), y + 10, tx + lw - 4, dt.label(), if act { pal.ink } else { pal.muted }, 250);
            tx += lw + 6;
        }
        // Close `×` button on far right of DevTools header!
        fill_rounded_rect(fb, x + w - 32, y + 5, 22, 22, 6.0, pal.tab_idle_bg, 190);
        text.draw(fb, FontKind::SansSemiBold, 11, x + w - 24, y + 9, "x", pal.ink, 240);
        fill_rect_alpha(fb, x, y + 31, w, 1, pal.divider, 255);

        let by = y + 38;
        match self.eco.devtools_tab {
            DevToolsTab::Doctor => {
                let cur = self.engine.current();
                let svg_healed = cur.web_render.inline_svgs.len();
                let lucide_cnt = cur
                    .web_render
                    .paint_ops
                    .iter()
                    .filter(|op| matches!(op, PaintOp::DrawLucideIcon { .. }))
                    .count();
                let img_loaded = cur.loaded_images.len();
                let img_failed = cur.failed_assets.len();
                let glyph_healed = text.healed_glyph_count;
                let summary = format!(
                    "Render Doctor  ·  Auto-Heal '?': {} ({} healed)  ·  Img/WebP: {} ok / {} err  ·  SVGs: {}  ·  Lucide: {}",
                    if self.eco.settings.auto_heal_glyphs { "ON" } else { "OFF" },
                    glyph_healed,
                    img_loaded,
                    img_failed,
                    svg_healed,
                    lucide_cnt,
                );
                text.draw_clipped(fb, FontKind::MonoMedium, 10, x + 14, by, x + w - 196, &summary, accent, 250);

                // Action pills: `[Toggle Auto-Heal]` & `[Re-Render & Fix]`
                fill_rounded_rect(fb, x + w - 186, by - 2, 86, 20, 6.0, if self.eco.settings.auto_heal_glyphs { 0x10B981 } else { pal.tab_idle_bg }, 235);
                text.draw(fb, FontKind::SansSemiBold, 9, x + w - 178, by + 3, if self.eco.settings.auto_heal_glyphs { "Heal: ON" } else { "Heal: OFF" }, if self.eco.settings.auto_heal_glyphs { 0xFFFFFF } else { pal.ink }, 255);
                fill_rounded_rect(fb, x + w - 94, by - 2, 82, 20, 6.0, accent, 235);
                text.draw(fb, FontKind::SansSemiBold, 9, x + w - 84, by + 3, "Fix & Reload", 0xFFFFFF, 255);

                let mut row_y = by + 24;
                let mut shown = 0usize;
                let healed_snap: Vec<(u32, &'static str)> = text.healed_glyph_samples.iter().take(3).copied().collect();
                for (cp, strat) in healed_snap {
                    let msg = format!("[HEALED GLYPH] U+{cp:04X} (would render '?') -> resolved via {strat}");
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, row_y, x + w - 16, &msg, 0x10B981, 245);
                    row_y += 17;
                    shown += 1;
                }
                for (u, reason) in cur.failed_assets.iter().take(3) {
                    let msg = format!("[ASSET ERROR] {reason} -> {u}");
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, row_y, x + w - 16, &msg, 0xF59E0B, 245);
                    row_y += 17;
                    shown += 1;
                }
                for diag in cur.web_render.diagnostics.iter().take(4usize.saturating_sub(shown)) {
                    let col = if diag.auto_healed { 0x10B981 } else if diag.severity >= 2 { 0xEF4444 } else { 0xF59E0B };
                    let tag = if diag.auto_healed { "HEALED" } else { "AUDIT" };
                    let msg = format!("[{tag} · {}] {} — {}", diag.kind, diag.element, diag.detail);
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, row_y, x + w - 16, &msg, col, 242);
                    row_y += 17;
                    shown += 1;
                }
                if shown == 0 {
                    text.draw(fb, FontKind::SansMedium, 11, x + 14, row_y + 6, "All glyphs, SVGs, WebP images & CSS boxes verified clean (0 unresolved '?' characters).", 0x10B981, 245);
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
                    fill_rounded_rect(fb, x + 12, ry, w - 24, 21, 5.0, pal.start_card, 235);
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 20, ry + 4, x + w - 22, line, if *on { pal.ink } else { pal.muted }, 248);
                }
            }
            DevToolsTab::Elements => {
                let info = format!(
                    "DOM Nodes: {}  ·  PaintOps: {}  ·  Images Loaded: {}  ·  PageBg: #{:06X}",
                    self.engine.current().web_dom.nodes.len(),
                    self.engine.current().web_render.paint_ops.len(),
                    self.engine.current().loaded_images.len(),
                    self.engine.current().web_render.page_bg.to_u32()
                );
                text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, by, x + w - 14, &info, accent, 245);
                for (i, line) in self.engine.current().dom.format_devtools_tree(6).iter().enumerate() {
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 14, by + 20 + (i as i32) * 16, x + w - 14, line, pal.sub, 240);
                }
            }
            DevToolsTab::Console => {
                let logs = &self.eco.js_v2.console;
                let start = logs.len().saturating_sub(5);
                for (i, entry) in logs[start..].iter().enumerate() {
                    text.draw_clipped(fb, FontKind::MonoRegular, 11, x + 14, by + (i as i32) * 17, x + w - 14, &entry.text, if entry.is_error { 0xEF4444 } else { pal.ink }, 245);
                }
                let iy = y + h - 30;
                fill_rounded_rect(fb, x + 12, iy, w - 24, 24, 6.0, pal.field_bg, 255);
                draw_rounded_border(fb, x + 12, iy, w - 24, 24, 6.0, if self.eco.console_focused { accent } else { pal.field_border }, 220);
                let prompt = if self.eco.console_input.is_empty() && !self.eco.console_focused {
                    String::from("> Evaluate JavaScript...")
                } else {
                    format!("> {}{}", self.eco.console_input, if self.eco.console_focused { "|" } else { "" })
                };
                text.draw_clipped(fb, FontKind::MonoRegular, 11, x + 20, iy + 6, x + w - 20, &prompt, pal.ink, 250);
            }
            DevToolsTab::Network => {
                for (i, req) in self.engine.current().net_log.iter().take(7).enumerate() {
                    let ry = by + (i as i32) * 17;
                    let col = if req.blocked { 0xEF4444 } else { 0x10B981 };
                    let st = format!("{} · {} B · {}", req.status, req.bytes, req.protocol);
                    text.draw(fb, FontKind::MonoRegular, 10, x + 14, ry, &st, col, 245);
                    text.draw_clipped(fb, FontKind::MonoRegular, 10, x + 210, ry, x + w - 14, &req.url, pal.sub, 235);
                }
            }
            _ => {
                let msg = format!(
                    "Origin: {} · Engine: Atlas-LibWeb v3 (Ladybird-modeled pure Rust, 0 unsafe)",
                    extract_display_domain(&self.engine.current().url)
                );
                text.draw_clipped(fb, FontKind::MonoRegular, 11, x + 14, by, x + w - 14, &msg, pal.sub, 245);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_overlays(
        &self,
        fb: &mut [u8; FB_LEN],
        _blur: &[u8; FB_LEN],
        text: &mut TextEngine,
        wx: i32,
        wy: i32,
        ww: i32,
        _wh: i32,
        acc: u32,
    ) {
        let pal = ChromePalette::for_mode(self.last_light_mode, self.eco.private_window);

        // 1. Clean Ladybird Inline Autocomplete Dropdown (anchored directly below LocationEdit — NOT a dark modal!)
        if self.url_bar_focused && !self.url_bar_text.is_empty() {
            let bar_x = wx + 104;
            let bar_w = (ww - 220).max(200);
            let suggs = self.build_suggestions(&self.url_bar_text);
            if !suggs.is_empty() {
                let row_h = 34;
                let ph = 8 + (suggs.len() as i32) * row_h;
                let py = wy + CHROME_TOP_H;
                draw_soft_shadow(fb, bar_x, py, bar_w, ph, 10.0);
                fill_rounded_rect(fb, bar_x, py, bar_w, ph, 10.0, pal.menu_bg, 255);
                draw_rounded_border(fb, bar_x, py, bar_w, ph, 10.0, pal.divider, 235);
                for (i, (label, _url, kind)) in suggs.iter().enumerate() {
                    let ry = py + 4 + (i as i32) * row_h;
                    if i == 0 {
                        fill_rounded_rect(fb, bar_x + 4, ry, bar_w - 8, row_h - 2, 7.0, pal.menu_hover, 255);
                    }
                    let kw = text.measure(FontKind::SansSemiBold, 10, kind);
                    text.draw_clipped(fb, FontKind::SansRegular, 12, bar_x + 14, ry + 9, bar_x + bar_w - kw - 24, label, pal.ink, 250);
                    text.draw(fb, FontKind::SansSemiBold, 10, bar_x + bar_w - kw - 14, ry + 11, kind, if i == 0 { acc } else { pal.muted }, 235);
                }
            }
        }

        // 2. Clean Ladybird `[ ≡ ]` Hamburger Menu Popover
        if self.menu_open {
            let mw = 228;
            let items = self.menu_items();
            let mh = 12 + (items.len() as i32) * 32;
            let mx = wx + ww - mw - 10;
            let my = wy + CHROME_TOP_H + 2;
            draw_soft_shadow(fb, mx, my, mw, mh, 12.0);
            fill_rounded_rect(fb, mx, my, mw, mh, 12.0, pal.menu_bg, 255);
            draw_rounded_border(fb, mx, my, mw, mh, 12.0, pal.divider, 240);
            for (i, (label, badge)) in items.iter().enumerate() {
                let ry = my + 6 + (i as i32) * 32;
                text.draw(fb, FontKind::SansRegular, 12, mx + 14, ry + 8, label, pal.ink, 250);
                if !badge.is_empty() {
                    let bw = text.measure(FontKind::MonoRegular, 10, badge);
                    text.draw(fb, FontKind::MonoRegular, 10, mx + mw - bw - 14, ry + 9, badge, pal.muted, 235);
                }
            }
        }

        // 3. Downloads Popover (preserves 1-click "Open WineBridge" for `.exe`!)
        if self.engine.downloads_open {
            let pw = 342;
            let ph = 176;
            let px = wx + ww - pw - 18;
            let py = wy + CHROME_TOP_H + 4;
            draw_soft_shadow(fb, px, py, pw, ph, 12.0);
            fill_rounded_rect(fb, px, py, pw, ph, 12.0, pal.menu_bg, 255);
            draw_rounded_border(fb, px, py, pw, ph, 12.0, pal.divider, 240);
            text.draw(fb, FontKind::SansSemiBold, 12, px + 14, py + 12, "Downloads", pal.ink, 255);
            fill_rect_alpha(fb, px + 14, py + 34, pw - 28, 1, pal.divider, 255);
            for (i, dl) in self.eco.downloads_v2.iter().take(2).enumerate() {
                let ry = py + 44 + (i as i32) * 62;
                draw_progress_pie(fb, (px + 26) as f32, (ry + 22) as f32, 9.0, 100, 0x10B981);
                text.draw_clipped(fb, FontKind::SansSemiBold, 12, px + 44, ry + 6, px + pw - 16, &dl.filename, pal.ink, 250);
                let sz = format!("{:.1} MB · Verified", (dl.total_bytes as f32) / 1_000_000.0);
                text.draw(fb, FontKind::MonoRegular, 10, px + 44, ry + 24, &sz, pal.muted, 230);
                if dl.is_windows_exe {
                    fill_rounded_rect(fb, px + pw - 134, ry + 18, 120, 22, 11.0, acc, 250);
                    text.draw(fb, FontKind::SansSemiBold, 10, px + pw - 124, ry + 23, "Open WineBridge", 0xFFFFFF, 255);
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

    pub fn on_mouse_down(&mut self, x: i32, y: i32, wx: i32, wy: i32, ww: i32, wh: i32) -> AtlasAction {
        let mut act = AtlasAction::default();
        let rx = x - wx;
        let ry = y - wy;
        let vw = self.viewport_width(ww);
        self.eco.console_focused = false;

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
                            self.eco.devtools_tab = DevToolsTab::Doctor;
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

        // 2. Downloads Popover clicks (1-click Open `.exe` in WineBridge!)
        if self.engine.downloads_open {
            let pw = 342;
            let px = ww - pw - 18;
            let py = CHROME_TOP_H + 4;
            for (i, dl) in self.eco.downloads_v2.iter().take(2).enumerate() {
                let dly = py + 44 + (i as i32) * 62;
                if dl.is_windows_exe
                    && (px + pw - 134..=px + pw - 14).contains(&rx)
                    && (dly + 14..=dly + 42).contains(&ry)
                {
                    act.launch_wine_exe = Some(dl.filename.clone());
                    act.toast = Some(format!("Launching {} in WineBridge v2", dl.filename));
                    self.engine.downloads_open = false;
                    return act;
                }
            }
            self.engine.downloads_open = false;
            return act;
        }

        // 3. Inline Autocomplete Dropdown clicks (directly below URL bar!)
        if self.url_bar_focused && !self.url_bar_text.is_empty() {
            let bar_x = 104;
            let bar_w = (ww - 220).max(200);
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
            let bar_w = (ww - 220).max(200);
            if (10..=38).contains(&rx) {
                self.url_bar_focused = false;
                self.engine.go_back(vw);
            } else if (39..=66).contains(&rx) {
                self.url_bar_focused = false;
                self.engine.go_forward(vw);
            } else if (67..=98).contains(&rx) {
                self.url_bar_focused = false;
                let u = self.engine.current().url.clone();
                self.navigate_smart(&u, ww);
            } else if (ww - 108..=ww - 74).contains(&rx) {
                // Direct `</>` DevTools Render Doctor button!
                self.url_bar_focused = false;
                self.engine.devtools_open = !self.engine.devtools_open;
                if self.engine.devtools_open {
                    self.eco.devtools_tab = DevToolsTab::Doctor;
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
                let cur = self.engine.current();
                if !cur.is_start_page && self.eco.add_bookmark(&cur.title, &cur.url) {
                    act.toast = Some(format!("Bookmarked: {}", cur.title));
                }
            } else if (bar_x..=bar_x + bar_w).contains(&rx) {
                self.focus_url_bar();
            }
            return act;
        }

        // Clicking below toolbar unfocuses inline URL bar unless clicking Start Page search box
        self.url_bar_focused = false;
        self.start_box_focused = false;

        // 6. DevTools clicks (including Render Doctor actions, Settings toggles & Close `×`!)
        let dev_h = if self.engine.devtools_open { 206 } else { 0 };
        if dev_h > 0 && ry >= wh - dev_h {
            let dy = ry - (wh - dev_h);
            if dy <= 32 {
                if rx >= ww - 36 {
                    self.engine.devtools_open = false;
                    return act;
                }
                // Pixel-exact match with `DEVTOOLS_TAB_WIDTHS` in `draw_devtools_drawer`!
                let mut cur_x = 15;
                for (i, &w_tab) in DEVTOOLS_TAB_WIDTHS.iter().enumerate() {
                    if rx >= cur_x && rx <= cur_x + w_tab {
                        self.eco.devtools_tab = DevToolsTab::ALL[i];
                        return act;
                    }
                    cur_x += w_tab + 6;
                }
            } else if self.eco.devtools_tab == DevToolsTab::Doctor && (34..=62).contains(&dy) {
                if (ww - 190..=ww - 98).contains(&rx) {
                    self.eco.settings.auto_heal_glyphs = !self.eco.settings.auto_heal_glyphs;
                    act.toast = Some(String::from(if self.eco.settings.auto_heal_glyphs {
                        "Auto-Heal '?' Glyphs enabled"
                    } else {
                        "Auto-Heal '?' Glyphs disabled"
                    }));
                } else if rx >= ww - 96 {
                    let u = self.engine.current().url.clone();
                    self.navigate_smart(&u, ww);
                    act.toast = Some(String::from("Re-rendering page with Render Doctor Auto-Heal"));
                }
            } else if self.eco.devtools_tab == DevToolsTab::Settings && dy >= 36 {
                let row = ((dy - 36) / 24) as usize;
                match row {
                    0 => self.eco.settings.auto_heal_glyphs = !self.eco.settings.auto_heal_glyphs,
                    1 => self.eco.settings.native_svg_webp = !self.eco.settings.native_svg_webp,
                    2 => self.eco.settings.accept_lang_idx = (self.eco.settings.accept_lang_idx + 1) % 4,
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
            } else if self.eco.devtools_tab == DevToolsTab::Console && dy >= dev_h - 36 {
                self.eco.console_focused = true;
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
                    let stride = if compact { 38 } else { 48 };
                    let btn_top = 46 + 6 * stride + 4;
                    let btn_bot = btn_top + if compact { 26 } else { 34 };
                    if dy < 46 + 6 * stride {
                        let idx = ((dy - 46) / stride) as usize;
                        match idx {
                            0 => self.eco.settings.auto_heal_glyphs = !self.eco.settings.auto_heal_glyphs,
                            1 => self.eco.settings.native_svg_webp = !self.eco.settings.native_svg_webp,
                            2 => self.eco.settings.accept_lang_idx = (self.eco.settings.accept_lang_idx + 1) % 4,
                            3 => {
                                self.eco.zoom_pct = if rx < ww - dr_w / 2 {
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
        let lx = rx - 1;
        let ly = ry - vy;
        let stage_w = (ww - dr_w - 2).max(240);
        if self.engine.current().is_start_page {
            let vh = (wh - CHROME_TOP_H - 2 - dev_h).max(120);
            let cy = (vh / 2) - 108;
            let bar_w = 500.min(stage_w - 64);
            let bx = (stage_w - bar_w) / 2;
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
                let fx0 = (stage_w - total_w) / 2;
                if lx >= fx0 && lx <= fx0 + total_w {
                    let idx = ((lx - fx0) / (88 + 18)).clamp(0, count - 1) as usize;
                    if let Some(bm) = self.eco.bookmarks.get(idx).cloned() {
                        self.navigate_smart(&bm.url, ww);
                    }
                }
            }
            return act;
        }

        // 9. Interactive Web Page Hits (`<a>`, `<button>`, `<input>`) from `atlas_web` Layout (zoom-accurate)!
        let zp = (self.eco.zoom_pct as i32).clamp(75, 150);
        let doc_x = (lx * 100) / zp;
        let doc_y = (ly * 100) / zp + self.engine.current().scroll_y;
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
                        let dom = &mut self.engine.current_mut().dom;
                        let _ = self.eco.js_v2.dispatch_event(&dom_id, "click", dom);
                        if !handled_js {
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

    pub fn on_mouse_wheel(&mut self, _rx: i32, _ww: i32, delta_y: i32) {
        let dev_h = if self.engine.devtools_open { 206 } else { 0 };
        let vh = (self.last_window_h - CHROME_TOP_H - 2 - dev_h).max(160);
        let step = delta_y.clamp(-110, 110);
        let step = if step == 0 { 0 } else if step.abs() < 24 { step.signum() * 32 } else { step };
        let max_s = (self.engine.current().content_height - vh).max(0);
        let s = &mut self.engine.current_mut().scroll_y;
        *s = (*s + step).clamp(0, max_s);
    }

    pub fn on_key_char(&mut self, ch: u32, ww: i32) -> AtlasAction {
        let mut act = AtlasAction::default();
        match ch {
            0xE02A => {
                // `F12` toggles Atlas DevTools Render Doctor immediately!
                self.engine.devtools_open = !self.engine.devtools_open;
                if self.engine.devtools_open {
                    self.eco.devtools_tab = DevToolsTab::Doctor;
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
                self.engine.close_tab(idx);
                return act;
            }
            0xE023 => {
                self.engine.find_open = !self.engine.find_open;
                return act;
            }
            0xE024 => {
                let u = self.engine.current().url.clone();
                self.navigate_smart(&u, ww);
                return act;
            }
            _ => {}
        }

        // 0. `Escape` cleanly dismisses floating `[ ≡ ]` menu or Downloads popover
        if ch == 27 && (self.menu_open || self.engine.downloads_open) {
            self.menu_open = false;
            self.engine.downloads_open = false;
            return act;
        }

        let is_printable = |c: u32| {
            (0x20..=0x7E).contains(&c) || (c >= 0xA0 && !(0xE000..=0xF8FF).contains(&c))
        };

        // 1. Direct Inline Ladybird Address/Search Bar typing (supports UTF-8 Turkish chars & Ctrl+L Select-All!)
        if self.url_bar_focused || self.start_box_focused {
            if ch == 27 {
                self.url_bar_focused = false;
                self.url_bar_select_all = false;
                self.start_box_focused = false;
            } else if ch == 0xE02B {
                // `Ctrl+A` selects all text cleanly for immediate replacement
                self.url_bar_select_all = true;
            } else if ch == 18 || ch == 19 {
                self.url_bar_select_all = false;
            } else if ch == 13 {
                let q = self.url_bar_text.clone();
                self.url_bar_focused = false;
                self.url_bar_select_all = false;
                self.start_box_focused = false;
                self.navigate_smart(&q, ww);
            } else if ch == 8 {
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

        // 2. DevTools Console REPL typing
        if self.engine.devtools_open && self.eco.devtools_tab == DevToolsTab::Console && self.eco.console_focused {
            if ch == 27 {
                self.eco.console_focused = false;
            } else if ch == 0xE02B {
                self.eco.console_input.clear();
            } else if ch == 13 {
                let expr = self.eco.console_input.clone();
                self.eco.console_input.clear();
                let vw = self.viewport_width(ww);
                let dom = &mut self.engine.current_mut().dom;
                let res = self.eco.js_v2.eval_console(&expr, dom);
                self.engine.current_mut().relayout(vw);
                act.toast = Some(format!("JS -> {res}"));
            } else if ch == 8 {
                self.eco.console_input.pop();
            } else if is_printable(ch)
                && self.eco.console_input.len() < 120
                && let Some(c) = char::from_u32(ch)
                && !c.is_control()
            {
                self.eco.console_input.push(c);
            }
            return act;
        }

        // 2b. Floating `Ctrl+F` Find-in-Page typing
        if self.engine.find_open {
            if ch == 27 {
                self.engine.find_open = false;
                self.engine.find_query.clear();
            } else if ch == 0xE02B {
                self.engine.find_query.clear();
            } else if ch == 8 {
                self.engine.find_query.pop();
            } else if is_printable(ch)
                && self.engine.find_query.chars().count() < 64
                && let Some(c) = char::from_u32(ch)
                && !c.is_control()
            {
                self.engine.find_query.push(c);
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

        // 4. Keyboard scroll (Up=16, Down=17, PageUp=0xE02D, PageDown=0xE02E, Home=0xE02F, End=0xE030) or start typing on Start Page!
        let dev_h = if self.engine.devtools_open { 206 } else { 0 };
        let vh = (self.last_window_h - CHROME_TOP_H - 2 - dev_h).max(160);
        let max_s = (self.engine.current().content_height - vh).max(0);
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
    fb: &mut [u8; FB_LEN],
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
    fb: &mut [u8; FB_LEN],
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    from: Rgba,
    to: Rgba,
    horizontal: bool,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
) {
    let x0 = x.max(cx0);
    let y0 = y.max(cy0);
    let x1 = (x + w).min(cx1);
    let y1 = (y + h).min(cy1);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let denom = if horizontal { w.max(1) } else { h.max(1) };
    for py in y0..y1 {
        let row_off = (py as usize) * WIDTH * 4;
        for px in x0..x1 {
            let t = if horizontal { px - x } else { py - y }.clamp(0, denom);
            let r = (from.r as i32 + ((to.r as i32 - from.r as i32) * t) / denom) as u32;
            let g = (from.g as i32 + ((to.g as i32 - from.g as i32) * t) / denom) as u32;
            let b = (from.b as i32 + ((to.b as i32 - from.b as i32) * t) / denom) as u32;
            let a = (from.a as i32 + ((to.a as i32 - from.a as i32) * t) / denom).clamp(0, 255) as u32;
            if a == 0 {
                continue;
            }
            let d = row_off + (px as usize) * 4;
            let inv = 255 - a;
            fb[d] = ((r * a + fb[d] as u32 * inv) / 255) as u8;
            fb[d + 1] = ((g * a + fb[d + 1] as u32 * inv) / 255) as u8;
            fb[d + 2] = ((b * a + fb[d + 2] as u32 * inv) / 255) as u8;
        }
    }
}

/// Crisp aspect-preserving (`object-cover` center-crop or `object-contain`) rounded-corner image blitter!
#[allow(clippy::too_many_arguments)]
fn blit_web_image_clipped(
    fb: &mut [u8; FB_LEN],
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
    if w <= 0 || h <= 0 || iw == 0 || ih == 0 {
        return;
    }
    let dx0 = x.max(cx0);
    let dy0 = y.max(cy0);
    let dx1 = (x + w).min(cx1);
    let dy1 = (y + h).min(cy1);
    if dx1 <= dx0 || dy1 <= dy0 {
        return;
    }
    let rad = (radius.min(w / 2).min(h / 2)).max(0) as f32;
    let src_aspect = (iw as f32) / (ih as f32);
    let dst_aspect = (w as f32) / (h as f32);

    // Compute true aspect-preserving bounds: `object-cover` crops source; `object-contain` letterboxes cleanly inside `(x, y, w, h)`!
    let (dst_x, dst_y, dst_w, dst_h, src_x0, src_y0, src_w, src_h) = if object_cover {
        if src_aspect > dst_aspect {
            let sw = (ih as f32) * dst_aspect;
            (x, y, w, h, ((iw as f32 - sw) * 0.5).max(0.0), 0.0, sw.min(iw as f32), ih as f32)
        } else {
            let sh = (iw as f32) / dst_aspect;
            (x, y, w, h, 0.0, ((ih as f32 - sh) * 0.5).max(0.0), iw as f32, sh.min(ih as f32))
        }
    } else if (src_aspect - dst_aspect).abs() > 0.03 {
        if src_aspect > dst_aspect {
            let fh = ((w as f32) / src_aspect).round().clamp(1.0, h as f32) as i32;
            (x, y + (h - fh) / 2, w, fh, 0.0, 0.0, iw as f32, ih as f32)
        } else {
            let fw = ((h as f32) * src_aspect).round().clamp(1.0, w as f32) as i32;
            (x + (w - fw) / 2, y, fw, h, 0.0, 0.0, iw as f32, ih as f32)
        }
    } else {
        (x, y, w, h, 0.0, 0.0, iw as f32, ih as f32)
    };
    let dx0 = dst_x.max(cx0);
    let dy0 = dst_y.max(cy0);
    let dx1 = (dst_x + dst_w).min(cx1);
    let dy1 = (dst_y + dst_h).min(cy1);
    if dx1 <= dx0 || dy1 <= dy0 {
        return;
    }

    for py in dy0..dy1 {
        let ly = (py - dst_y) as f32;
        let sy = (src_y0 + (ly * src_h) / (dst_h as f32)).clamp(0.0, (ih - 1) as f32) as usize;
        let row_off = (py as usize) * WIDTH * 4;
        for px in dx0..dx1 {
            let lx = (px - dst_x) as f32;
            // Smooth rounded-corner clip
            if rad > 1.0 {
                let mut corner_d = 0.0f32;
                let rx = if lx < rad {
                    rad - lx
                } else if lx > (dst_w as f32 - rad) {
                    lx - (dst_w as f32 - rad)
                } else {
                    0.0
                };
                let ry = if ly < rad {
                    rad - ly
                } else if ly > (dst_h as f32 - rad) {
                    ly - (dst_h as f32 - rad)
                } else {
                    0.0
                };
                if rx > 0.0 && ry > 0.0 {
                    corner_d = (rx * rx + ry * ry).sqrt() - rad;
                }
                if corner_d > 0.5 {
                    continue;
                }
            }
            let sx = (src_x0 + (lx * src_w) / (dst_w as f32)).clamp(0.0, (iw - 1) as f32) as usize;
            let s_off = (sy * (iw as usize) + sx) * 4;
            if s_off + 3 < rgba.len() {
                let a = rgba[s_off + 3] as u32;
                if a > 4 {
                    let d = row_off + (px as usize) * 4;
                    if a >= 250 {
                        fb[d] = rgba[s_off];
                        fb[d + 1] = rgba[s_off + 1];
                        fb[d + 2] = rgba[s_off + 2];
                    } else {
                        let inv = 255 - a;
                        fb[d] = ((rgba[s_off] as u32 * a + fb[d] as u32 * inv) / 255) as u8;
                        fb[d + 1] = ((rgba[s_off + 1] as u32 * a + fb[d + 1] as u32 * inv) / 255) as u8;
                        fb[d + 2] = ((rgba[s_off + 2] as u32 * a + fb[d + 2] as u32 * inv) / 255) as u8;
                    }
                }
            }
        }
    }
}

/// Clean anti-aliased Lucide vector icon glyphs (`<i data-lucide="...">`) — 25+ crisp vector paths (zero diagonal dashes!).
fn draw_lucide_glyph(fb: &mut [u8; FB_LEN], x: i32, y: i32, size: i32, name: &str, col: u32, a: u8) {
    let cx = x as f32 + (size as f32) * 0.5;
    let cy = y as f32 + (size as f32) * 0.5;
    let r = (size as f32) * 0.36;
    match name {
        "arrow-right" | "arrow-up-right" => {
            draw_aa_line(fb, cx - r, cy, cx + r, cy, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.25, cy - r * 0.7, cx + r, cy, 1.4, col, a);
            draw_aa_line(fb, cx + r * 0.25, cy + r * 0.7, cx + r, cy, 1.4, col, a);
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
fn draw_vector_gear(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, r: f32, col: u32, a: u8) {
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
fn draw_vector_star(fb: &mut [u8; FB_LEN], cx: f32, cy: f32, outer_r: f32, col: u32, filled: bool) {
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
