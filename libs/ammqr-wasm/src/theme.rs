// SPDX-License-Identifier: GPL-3.0-only

//! **Ammqr OS Unified Semantic Design System (`Slate × Canvas × Forest × HitOS`)**
//!
//! Single source of truth for Tri-Mode surfaces (`Day`, `Night`, `Midnight`),
//! 12 one-click curated OS Themes, 8 harmonious system accents, frosted glass
//! translucency, corner radii, typography scale, Dock style, and Top Bar layout.

use crate::text::FontFamily;

/// Three genuine semantic OS appearance modes (inspired by Slate Desktop One & HitOS 2.0):
/// - `Day`: Frosted ice-white porcelain (`#F4F7FB` glass, `#FFFFFF` bento cards, `#0F172A` ink)
/// - `Night`: Calm spatial graphite-slate (`#161A22` glass, `#1E2430` bento cards, `#F8FAFC` ink)
/// - `Midnight`: True OLED black (`#06070A` glass, `#0E1016` cards with crisp `1px` accent hairline)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Day = 0,
    Night = 1,
    Midnight = 2,
}

impl ThemeMode {
    pub const ALL: [Self; 3] = [Self::Day, Self::Night, Self::Midnight];

    pub fn label(self) -> &'static str {
        self.label_i18n(false)
    }

    pub fn label_i18n(self, tr: bool) -> &'static str {
        match (self, tr) {
            (Self::Day, false) => "Day",
            (Self::Night, false) => "Night",
            (Self::Midnight, false) => "Midnight",
            (Self::Day, true) => "Gündüz",
            (Self::Night, true) => "Gece",
            (Self::Midnight, true) => "Gece Yarısı",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Day => Self::Night,
            Self::Night => Self::Midnight,
            Self::Midnight => Self::Day,
        }
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Day,
            2 => Self::Midnight,
            _ => Self::Night,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DockStyle {
    SplitPill = 0,     // Slate Desktop One split utility + launcher floating capsules
    CenteredGlass = 1, // Unified centered floating glass pill
    Compact = 2,       // Low-profile minimal floating bar
}

impl DockStyle {
    pub const ALL: [Self; 3] = [Self::SplitPill, Self::CenteredGlass, Self::Compact];

    pub fn label_i18n(self, tr: bool) -> &'static str {
        match (self, tr) {
            (Self::SplitPill, false) => "Split Pill",
            (Self::CenteredGlass, false) => "Centered",
            (Self::Compact, false) => "Compact",
            (Self::SplitPill, true) => "Ayrık Hap",
            (Self::CenteredGlass, true) => "Ortalı",
            (Self::Compact, true) => "Kompakt",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TopBarStyle {
    FloatingPills = 0, // Forest OS × Canvas OS detached translucent top pills
    UnifiedGlass = 1,  // Edge-to-edge frosted top bar
}

impl TopBarStyle {
    pub const ALL: [Self; 2] = [Self::FloatingPills, Self::UnifiedGlass];

    pub fn label_i18n(self, tr: bool) -> &'static str {
        match (self, tr) {
            (Self::FloatingPills, false) => "Floating Pills",
            (Self::UnifiedGlass, false) => "Unified Bar",
            (Self::FloatingPills, true) => "Yüzen Haplar",
            (Self::UnifiedGlass, true) => "Bütün Çubuk",
        }
    }
}

/// Curated system accent color (calibrated separately for crisp WCAG-AA contrast on Light & Dark).
#[derive(Clone, Copy, Debug)]
pub struct AccentSpec {
    pub name: &'static str,
    pub light_rgb: u32,    // Darker/saturated for Day (Light) contrast
    pub dark_rgb: u32,     // Luminous for Night/Midnight (Dark) contrast
    pub hi_rgb: u32,       // Highlight/active hover tint
    pub ink_on_accent: u32,
}

pub const ACCENTS: [AccentSpec; 8] = [
    AccentSpec { name: "Slate Blue",  light_rgb: 0x2563EB, dark_rgb: 0x60A5FA, hi_rgb: 0x93C5FD, ink_on_accent: 0x071320 },
    AccentSpec { name: "Glacier Sky", light_rgb: 0x0369A1, dark_rgb: 0x38BDF8, hi_rgb: 0x7DD3FC, ink_on_accent: 0x071320 },
    AccentSpec { name: "Forest Lime", light_rgb: 0x3F6212, dark_rgb: 0xBBFF00, hi_rgb: 0xD9F99D, ink_on_accent: 0x061C12 },
    AccentSpec { name: "Lavender",    light_rgb: 0x7C3AED, dark_rgb: 0xB8A5FF, hi_rgb: 0xDDD6FE, ink_on_accent: 0x130E26 },
    AccentSpec { name: "Mint",        light_rgb: 0x047857, dark_rgb: 0x34D399, hi_rgb: 0x6EE7B7, ink_on_accent: 0x061A14 },
    AccentSpec { name: "Canvas Coral",light_rgb: 0xC2410C, dark_rgb: 0xFB923C, hi_rgb: 0xFDBA74, ink_on_accent: 0x1E0D05 },
    AccentSpec { name: "Rose",        light_rgb: 0xBE123C, dark_rgb: 0xFB7185, hi_rgb: 0xFDA4AF, ink_on_accent: 0x1F060D },
    AccentSpec { name: "Graphite",    light_rgb: 0x475569, dark_rgb: 0xCBD5E1, hi_rgb: 0xF1F5F9, ink_on_accent: 0x0F172A },
];

/// 12 One-Click Curated OS Themes displayed in the Slate-style `2×6` Appearance Themes Grid!
#[derive(Clone, Copy, Debug)]
pub struct OsThemePreset {
    pub name: &'static str,
    pub mode: ThemeMode,
    pub accent_idx: usize,
    pub wallpaper_idx: usize,
    pub swatch_top: u32,
    pub swatch_bot: u32,
    pub swatch_orb: u32,
    pub surface_tint_override: Option<u32>, // Optional Forest teal / Canvas sage surface tint!
}

pub const OS_THEMES: [OsThemePreset; 12] = [
    OsThemePreset {
        name: "Day",
        mode: ThemeMode::Day,
        accent_idx: 0,
        wallpaper_idx: 0,
        swatch_top: 0x3B82C4,
        swatch_bot: 0x66C7DA,
        swatch_orb: 0xD9F0FA,
        surface_tint_override: None,
    },
    OsThemePreset {
        name: "Night",
        mode: ThemeMode::Night,
        accent_idx: 1,
        wallpaper_idx: 1,
        swatch_top: 0x161D2B,
        swatch_bot: 0x2A3950,
        swatch_orb: 0x4E77A8,
        surface_tint_override: None,
    },
    OsThemePreset {
        name: "Midnight",
        mode: ThemeMode::Midnight,
        accent_idx: 3,
        wallpaper_idx: 2,
        swatch_top: 0x06070C,
        swatch_bot: 0x161426,
        swatch_orb: 0x8B6FE8,
        surface_tint_override: None,
    },
    OsThemePreset {
        name: "Forest",
        mode: ThemeMode::Night,
        accent_idx: 2,
        wallpaper_idx: 3,
        swatch_top: 0x002E2E,
        swatch_bot: 0x0A5E58,
        swatch_orb: 0x67E8B5,
        surface_tint_override: Some(0x0A2626),
    },
    OsThemePreset {
        name: "Canvas",
        mode: ThemeMode::Night,
        accent_idx: 5,
        wallpaper_idx: 4,
        swatch_top: 0xE0A890,
        swatch_bot: 0xC66E56,
        swatch_orb: 0xF5D2BF,
        surface_tint_override: Some(0x16201E),
    },
    OsThemePreset {
        name: "HitOS",
        mode: ThemeMode::Day,
        accent_idx: 3,
        wallpaper_idx: 5,
        swatch_top: 0xEAE6FB,
        swatch_bot: 0xC8BCFA,
        swatch_orb: 0xFFFFFF,
        surface_tint_override: Some(0xF6F4FC),
    },
    OsThemePreset {
        name: "Nord",
        mode: ThemeMode::Night,
        accent_idx: 1,
        wallpaper_idx: 6,
        swatch_top: 0x1E2634,
        swatch_bot: 0x3B5368,
        swatch_orb: 0x88C0D0,
        surface_tint_override: None,
    },
    OsThemePreset {
        name: "Ocean",
        mode: ThemeMode::Night,
        accent_idx: 0,
        wallpaper_idx: 7,
        swatch_top: 0x0B1E40,
        swatch_bot: 0x1B5CB8,
        swatch_orb: 0x60A5FA,
        surface_tint_override: None,
    },
    OsThemePreset {
        name: "Sunset",
        mode: ThemeMode::Night,
        accent_idx: 6,
        wallpaper_idx: 8,
        swatch_top: 0x2E1A3B,
        swatch_bot: 0xDB7C6C,
        swatch_orb: 0xFDE08D,
        surface_tint_override: None,
    },
    OsThemePreset {
        name: "Sage",
        mode: ThemeMode::Night,
        accent_idx: 4,
        wallpaper_idx: 9,
        swatch_top: 0x132220,
        swatch_bot: 0x2C4D46,
        swatch_orb: 0x6EE7B7,
        surface_tint_override: Some(0x13211F),
    },
    OsThemePreset {
        name: "Blush",
        mode: ThemeMode::Day,
        accent_idx: 6,
        wallpaper_idx: 10,
        swatch_top: 0xFCE7F3,
        swatch_bot: 0xF9A8D4,
        swatch_orb: 0xFFF1F2,
        surface_tint_override: Some(0xFCF3F7),
    },
    OsThemePreset {
        name: "Studio",
        mode: ThemeMode::Night,
        accent_idx: 7,
        wallpaper_idx: 11,
        swatch_top: 0x18191D,
        swatch_bot: 0x32353D,
        swatch_orb: 0x94A3B8,
        surface_tint_override: None,
    },
];

/// Complete live user personalization state shared across Settings, Shell, Dock, TopBar & Control Center.
#[derive(Clone, Debug)]
pub struct UiDesignConfig {
    pub active_theme_idx: usize,
    pub mode: ThemeMode,
    pub accent_idx: usize,
    pub wallpaper_idx: usize,
    pub glass_opacity: u8,         // 168 (airy frosted) .. 252 (solid matte)
    pub corner_radius: f32,        // 8.0 (Sharp), 16.0 (Smooth), 22.0 (Fluid)
    pub font_family: FontFamily,   // Plus Jakarta Sans / Inter
    pub font_scale_mode: u8,       // 0 = Compact, 1 = Balanced, 2 = Large
    pub dock_style: DockStyle,     // SplitPill / CenteredGlass / Compact
    pub dock_icon_size: u16,       // 36..=56 px (live!)
    pub dock_magnify: bool,
    pub dock_auto_hide: bool,
    pub topbar_style: TopBarStyle, // FloatingPills / UnifiedGlass
    pub desktop_widgets: bool,     // Canvas OS floating clock + status widgets on desktop
    pub night_warmth: bool,        // Live warm amber screen filter
    pub brightness_pct: u8,        // 45..=100% live screen luminance filter
    pub surface_tint_override: Option<u32>,
    pub high_contrast: bool,       // Systemic WCAG high-contrast rims, dividers & secondary ink
    pub reduced_motion: bool,      // Disables window/dock/Mission Control transition animations
}

impl Default for UiDesignConfig {
    fn default() -> Self {
        Self::from_theme(0) // Default: Slate Day-Night? Start on Night (idx 1) or Day (idx 0)
    }
}

impl UiDesignConfig {
    pub fn new_default() -> Self {
        // Default to crisp **Night** (`Slate Night`) with Split Pill Dock + Floating Top Pills + Plus Jakarta Sans!
        Self::from_theme(1)
    }

    pub fn from_theme(idx: usize) -> Self {
        let i = idx.min(OS_THEMES.len() - 1);
        let p = OS_THEMES[i];
        Self {
            active_theme_idx: i,
            mode: p.mode,
            accent_idx: p.accent_idx,
            wallpaper_idx: p.wallpaper_idx,
            glass_opacity: match p.mode {
                ThemeMode::Day => 224,
                ThemeMode::Night => 222,
                ThemeMode::Midnight => 240,
            },
            corner_radius: 16.0,
            font_family: FontFamily::PlusJakartaSans,
            font_scale_mode: 1,
            dock_style: DockStyle::SplitPill,
            dock_icon_size: 44,
            dock_magnify: true,
            dock_auto_hide: false,
            topbar_style: TopBarStyle::FloatingPills,
            desktop_widgets: true,
            night_warmth: false,
            brightness_pct: 100,
            surface_tint_override: p.surface_tint_override,
            high_contrast: false,
            reduced_motion: false,
        }
    }

    pub fn apply_theme_preset(&mut self, idx: usize) {
        let i = idx.min(OS_THEMES.len() - 1);
        let p = OS_THEMES[i];
        self.active_theme_idx = i;
        self.mode = p.mode;
        self.accent_idx = p.accent_idx;
        self.wallpaper_idx = p.wallpaper_idx;
        self.surface_tint_override = p.surface_tint_override;
        self.glass_opacity = match p.mode {
            ThemeMode::Day => 224,
            ThemeMode::Night => 222,
            ThemeMode::Midnight => 242,
        };
    }

    pub fn palette(&self) -> ThemePalette {
        ThemePalette::resolve(self)
    }
}

/// Resolved semantic color & material tokens for the current frame.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct ThemePalette {
    pub mode: ThemeMode,
    pub is_light: bool,
    pub is_oled: bool,
    pub radius: f32,
    pub card_radius: f32,

    // Frosted Glass & Surfaces
    pub window_bg: u32,
    pub window_alpha: u8,
    pub sidebar_bg: u32,
    pub sidebar_alpha: u8,
    pub card_bg: u32,
    pub card_alpha: u8,
    pub card_elevated: u32,
    pub card_hover: u32,
    pub input_bg: u32,
    pub control_track: u32,
    pub pill_bg: u32,
    pub pill_active_bg: u32,

    // Borders & Dividers
    pub border: u32,
    pub border_alpha: u8,
    pub card_border: u32,
    pub card_border_alpha: u8,
    pub divider: u32,
    pub divider_alpha: u8,

    // Typography Ink
    pub ink_primary: u32,
    pub ink_secondary: u32,
    pub ink_tertiary: u32,
    pub ink_on_accent: u32,

    // Accent & Semantic Status
    pub accent: u32,
    pub accent_hi: u32,
    pub accent_soft: u32,
    pub accent_soft_alpha: u8,
    pub status_green: u32,
    pub status_amber: u32,
    pub status_red: u32,

    // Shell Chrome (Floating Top Pills & Split Dock)
    pub topbar_bg: u32,
    pub topbar_alpha: u8,
    pub topbar_rim: u32,
    pub topbar_rim_alpha: u8,
    pub dock_bg: u32,
    pub dock_alpha: u8,
    pub dock_rim: u32,
    pub dock_rim_alpha: u8,
}

impl ThemePalette {
    pub fn resolve(cfg: &UiDesignConfig) -> Self {
        let acc_spec = ACCENTS[cfg.accent_idx.min(ACCENTS.len() - 1)];
        let is_light = cfg.mode == ThemeMode::Day;
        let accent = if is_light { acc_spec.light_rgb } else { acc_spec.dark_rgb };
        let radius = cfg.corner_radius.clamp(8.0, 22.0);
        let card_radius = (radius - 3.0).clamp(5.0, 16.0);
        let glass_a = cfg.glass_opacity.clamp(168, 252);
        // Linearly remap full 168..=252 slider span for Day & Midnight so there is zero dead zone!
        let glass_t = (glass_a.saturating_sub(168) as u32 * 255) / 84;
        let day_win_a = (188 + (glass_t * 64) / 255) as u8;
        let day_sb_a = (176 + (glass_t * 68) / 255) as u8;
        let day_bar_a = (184 + (glass_t * 64) / 255) as u8;
        let night_bar_a = (172 + (glass_t * 72) / 255) as u8;
        let mid_win_a = (196 + (glass_t * 56) / 255) as u8;
        let mid_sb_a = (188 + (glass_t * 60) / 255) as u8;
        let mid_bar_a = (192 + (glass_t * 58) / 255) as u8;

        let mut pal = match cfg.mode {
            ThemeMode::Day => {
                let win_bg = cfg.surface_tint_override.unwrap_or(0xF3F7FB);
                let sb_bg = darken_rgb(win_bg, 8);
                Self {
                    mode: ThemeMode::Day,
                    is_light: true,
                    is_oled: false,
                    radius,
                    card_radius,

                    window_bg: win_bg,
                    window_alpha: day_win_a,
                    sidebar_bg: sb_bg,
                    sidebar_alpha: day_sb_a,
                    card_bg: 0xFFFFFF,
                    card_alpha: 244,
                    card_elevated: darken_rgb(win_bg, 3),
                    card_hover: darken_rgb(win_bg, 12),
                    input_bg: darken_rgb(win_bg, 9),
                    control_track: 0xCBD5E1,
                    pill_bg: darken_rgb(win_bg, 10),
                    pill_active_bg: 0xEEF2F7,

                    // Crisp slate-tinted specular border so Day windows stay legible on bright wallpapers
                    border: 0x94A3B8,
                    border_alpha: 132,
                    card_border: 0xCBD5E1,
                    card_border_alpha: 150,
                    divider: 0xCBD5E1,
                    divider_alpha: 125,

                    ink_primary: 0x0F172A,
                    ink_secondary: 0x475569,
                    ink_tertiary: 0x52627A,
                    ink_on_accent: 0xFFFFFF,

                    accent,
                    accent_hi: acc_spec.hi_rgb,
                    accent_soft: accent,
                    accent_soft_alpha: 30,
                    status_green: 0x059669,
                    status_amber: 0xD97706,
                    status_red: 0xDC2626,

                    topbar_bg: lighten_rgb(win_bg, 3),
                    topbar_alpha: day_bar_a,
                    topbar_rim: 0x94A3B8,
                    topbar_rim_alpha: 118,
                    dock_bg: lighten_rgb(win_bg, 1),
                    dock_alpha: day_bar_a.saturating_add(4).min(250),
                    dock_rim: 0x94A3B8,
                    dock_rim_alpha: 128,
                }
            }
            ThemeMode::Night => {
                let win_bg = cfg.surface_tint_override.unwrap_or(0x161A22);
                let sb_bg = darken_rgb(win_bg, 6);
                let card_bg = lighten_rgb(win_bg, 11);
                let card_el = lighten_rgb(win_bg, 19);
                let card_hov = lighten_rgb(win_bg, 26);
                Self {
                    mode: ThemeMode::Night,
                    is_light: false,
                    is_oled: false,
                    radius,
                    card_radius,

                    window_bg: win_bg,
                    window_alpha: glass_a,
                    sidebar_bg: sb_bg,
                    sidebar_alpha: glass_a.saturating_sub(14).max(160),
                    card_bg,
                    card_alpha: 234,
                    card_elevated: card_el,
                    card_hover: card_hov,
                    input_bg: lighten_rgb(win_bg, 8),
                    control_track: lighten_rgb(win_bg, 30),
                    pill_bg: card_el,
                    pill_active_bg: lighten_rgb(win_bg, 25),

                    border: 0xFFFFFF,
                    border_alpha: 34,
                    card_border: 0xFFFFFF,
                    card_border_alpha: 24,
                    divider: 0xFFFFFF,
                    divider_alpha: 20,

                    ink_primary: 0xF8FAFC,
                    ink_secondary: 0x9CA9BE,
                    ink_tertiary: 0x94A3B8,
                    ink_on_accent: acc_spec.ink_on_accent,

                    accent,
                    accent_hi: acc_spec.hi_rgb,
                    accent_soft: accent,
                    accent_soft_alpha: 38,
                    status_green: 0x34D399,
                    status_amber: 0xFBBF24,
                    status_red: 0xF87171,

                    topbar_bg: win_bg,
                    topbar_alpha: night_bar_a,
                    topbar_rim: 0xFFFFFF,
                    topbar_rim_alpha: 36,
                    dock_bg: win_bg,
                    dock_alpha: night_bar_a.saturating_add(6).min(250),
                    dock_rim: 0xFFFFFF,
                    dock_rim_alpha: 38,
                }
            }
            ThemeMode::Midnight => Self {
                mode: ThemeMode::Midnight,
                is_light: false,
                is_oled: true,
                radius,
                card_radius,

                window_bg: 0x06070B,
                window_alpha: mid_win_a,
                sidebar_bg: 0x0A0C11,
                sidebar_alpha: mid_sb_a,
                card_bg: 0x0F1118,
                card_alpha: 246,
                card_elevated: 0x161923,
                card_hover: 0x1D2130,
                input_bg: 0x12151E,
                control_track: 0x242938,
                pill_bg: 0x141720,
                pill_active_bg: 0x1F2433,

                // Neutral specular obsidian hairlines (reserving accent strictly for active controls/selections!)
                border: 0xFFFFFF,
                border_alpha: 38,
                card_border: 0xFFFFFF,
                card_border_alpha: 24,
                divider: 0xFFFFFF,
                divider_alpha: 22,

                ink_primary: 0xFFFFFF,
                ink_secondary: 0xB4B7C5,
                ink_tertiary: 0x94A3B8,
                ink_on_accent: acc_spec.ink_on_accent,

                accent,
                accent_hi: acc_spec.hi_rgb,
                accent_soft: accent,
                accent_soft_alpha: 42,
                status_green: 0x34D399,
                status_amber: 0xFBBF24,
                status_red: 0xF87171,

                topbar_bg: 0x080A0F,
                topbar_alpha: mid_bar_a,
                topbar_rim: 0xFFFFFF,
                topbar_rim_alpha: 38,
                dock_bg: 0x080A0F,
                dock_alpha: mid_bar_a.saturating_add(4).min(252),
                dock_rim: 0xFFFFFF,
                dock_rim_alpha: 42,
            },
        };

        if cfg.high_contrast {
            pal.window_alpha = pal.window_alpha.max(248);
            pal.sidebar_alpha = pal.sidebar_alpha.max(246);
            pal.card_alpha = 255;
            pal.topbar_alpha = pal.topbar_alpha.max(248);
            pal.dock_alpha = pal.dock_alpha.max(248);
            if pal.is_light {
                pal.border = 0x475569;
                pal.border_alpha = 225;
                pal.card_border = 0x64748B;
                pal.card_border_alpha = 215;
                pal.divider = 0x64748B;
                pal.divider_alpha = 185;
                pal.topbar_rim = 0x475569;
                pal.topbar_rim_alpha = 215;
                pal.dock_rim = 0x475569;
                pal.dock_rim_alpha = 215;
                pal.ink_secondary = 0x1E293B;
                pal.ink_tertiary = 0x334155;
            } else {
                pal.border_alpha = 196;
                pal.card_border_alpha = 142;
                pal.divider_alpha = 108;
                pal.topbar_rim_alpha = 172;
                pal.dock_rim_alpha = 178;
                pal.ink_secondary = 0xE2E8F0;
                pal.ink_tertiary = 0xCBD5E1;
            }
        }
        pal
    }
}

#[inline]
pub fn darken_rgb(rgb: u32, delta: u8) -> u32 {
    let r = ((rgb >> 16) & 0xFF).saturating_sub(delta as u32);
    let g = ((rgb >> 8) & 0xFF).saturating_sub(delta as u32);
    let b = (rgb & 0xFF).saturating_sub(delta as u32);
    (r << 16) | (g << 8) | b
}

#[inline]
pub fn lighten_rgb(rgb: u32, delta: u8) -> u32 {
    let r = (((rgb >> 16) & 0xFF) + delta as u32).min(255);
    let g = (((rgb >> 8) & 0xFF) + delta as u32).min(255);
    let b = ((rgb & 0xFF) + delta as u32).min(255);
    (r << 16) | (g << 8) | b
}
