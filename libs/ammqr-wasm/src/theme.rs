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
        match self {
            Self::Day => "Day",
            Self::Night => "Night",
            Self::Midnight => "Midnight",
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

    pub fn label(self) -> &'static str {
        match self {
            Self::SplitPill => "Split Pill",
            Self::CenteredGlass => "Centered",
            Self::Compact => "Compact",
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

    pub fn label(self) -> &'static str {
        match self {
            Self::FloatingPills => "Floating Pills",
            Self::UnifiedGlass => "Unified Bar",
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
    AccentSpec { name: "Slate Blue",  light_rgb: 0x2563EB, dark_rgb: 0x3B82F6, hi_rgb: 0x60A5FA, ink_on_accent: 0xFFFFFF },
    AccentSpec { name: "Glacier Sky", light_rgb: 0x0284C7, dark_rgb: 0x38BDF8, hi_rgb: 0x7DD3FC, ink_on_accent: 0x071320 },
    AccentSpec { name: "Forest Lime", light_rgb: 0x4D7C0F, dark_rgb: 0xBBFF00, hi_rgb: 0xD9F99D, ink_on_accent: 0x061C12 },
    AccentSpec { name: "Lavender",    light_rgb: 0x7C3AED, dark_rgb: 0xB8A5FF, hi_rgb: 0xDDD6FE, ink_on_accent: 0x130E26 },
    AccentSpec { name: "Mint",        light_rgb: 0x059669, dark_rgb: 0x34D399, hi_rgb: 0x6EE7B7, ink_on_accent: 0x061A14 },
    AccentSpec { name: "Canvas Coral",light_rgb: 0xEA580C, dark_rgb: 0xFB923C, hi_rgb: 0xFDBA74, ink_on_accent: 0x1E0D05 },
    AccentSpec { name: "Rose",        light_rgb: 0xE11D48, dark_rgb: 0xFB7185, hi_rgb: 0xFDA4AF, ink_on_accent: 0x1F060D },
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
        swatch_top: 0x2B1914,
        swatch_bot: 0xD98B72,
        swatch_orb: 0xF3B99E,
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
        surface_tint_override: None,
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
        surface_tint_override: None,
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
    pub glass_opacity: u8,         // 170 (airy frosted) .. 252 (solid matte)
    pub corner_radius: f32,        // 8.0 (Sharp), 14.0 (Smooth), 20.0 (Fluid)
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
        let card_radius = (radius - 4.0).clamp(8.0, 16.0);
        let glass_a = cfg.glass_opacity.clamp(168, 252);

        match cfg.mode {
            ThemeMode::Day => Self {
                mode: ThemeMode::Day,
                is_light: true,
                is_oled: false,
                radius,
                card_radius,

                window_bg: 0xF3F7FB,
                window_alpha: glass_a.max(216),
                sidebar_bg: 0xE9F0F7,
                sidebar_alpha: glass_a.saturating_sub(10).max(204),
                card_bg: 0xFFFFFF,
                card_alpha: 242,
                card_elevated: 0xF1F5F9,
                card_hover: 0xE6EEF8,
                input_bg: 0xE8EFF7,
                control_track: 0xCBD5E1,
                pill_bg: 0xE6EDF5,
                pill_active_bg: 0xDCE8F8,

                border: 0xFFFFFF,
                border_alpha: 195,
                card_border: 0xCBD5E1,
                card_border_alpha: 135,
                divider: 0xCBD5E1,
                divider_alpha: 115,

                ink_primary: 0x0F172A,
                ink_secondary: 0x475569,
                ink_tertiary: 0x64748B,
                ink_on_accent: 0xFFFFFF,

                accent,
                accent_hi: acc_spec.hi_rgb,
                accent_soft: accent,
                accent_soft_alpha: 30,
                status_green: 0x059669,
                status_amber: 0xD97706,
                status_red: 0xDC2626,

                topbar_bg: 0xF6F9FD,
                topbar_alpha: 212,
                topbar_rim: 0xFFFFFF,
                topbar_rim_alpha: 180,
                dock_bg: 0xF4F8FC,
                dock_alpha: 214,
                dock_rim: 0xFFFFFF,
                dock_rim_alpha: 195,
            },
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
                    sidebar_alpha: glass_a.saturating_sub(14).max(176),
                    card_bg,
                    card_alpha: 234,
                    card_elevated: card_el,
                    card_hover: card_hov,
                    input_bg: lighten_rgb(win_bg, 8),
                    control_track: lighten_rgb(win_bg, 30),
                    pill_bg: card_el,
                    pill_active_bg: lighten_rgb(win_bg, 32),

                    border: 0xFFFFFF,
                    border_alpha: 32,
                    card_border: 0xFFFFFF,
                    card_border_alpha: 22,
                    divider: 0xFFFFFF,
                    divider_alpha: 20,

                    ink_primary: 0xF8FAFC,
                    ink_secondary: 0x94A3B8,
                    ink_tertiary: 0x64748B,
                    ink_on_accent: acc_spec.ink_on_accent,

                    accent,
                    accent_hi: acc_spec.hi_rgb,
                    accent_soft: accent,
                    accent_soft_alpha: 38,
                    status_green: 0x34D399,
                    status_amber: 0xFBBF24,
                    status_red: 0xF87171,

                    topbar_bg: win_bg,
                    topbar_alpha: 202,
                    topbar_rim: 0xFFFFFF,
                    topbar_rim_alpha: 34,
                    dock_bg: win_bg,
                    dock_alpha: 208,
                    dock_rim: 0xFFFFFF,
                    dock_rim_alpha: 36,
                }
            }
            ThemeMode::Midnight => Self {
                mode: ThemeMode::Midnight,
                is_light: false,
                is_oled: true,
                radius,
                card_radius,

                window_bg: 0x06070B,
                window_alpha: glass_a.max(232),
                sidebar_bg: 0x0A0C11,
                sidebar_alpha: glass_a.max(224),
                card_bg: 0x0F1118,
                card_alpha: 246,
                card_elevated: 0x161923,
                card_hover: 0x1D2130,
                input_bg: 0x12151E,
                control_track: 0x242938,
                pill_bg: 0x141720,
                pill_active_bg: 0x1F2433,

                // HitOS 2.0 Black Mode signature: delicate accent-tinted crisp 1px hairline!
                border: accent,
                border_alpha: 72,
                card_border: accent,
                card_border_alpha: 46,
                divider: 0xFFFFFF,
                divider_alpha: 22,

                ink_primary: 0xFFFFFF,
                ink_secondary: 0xA1A1AA,
                ink_tertiary: 0x71717A,
                ink_on_accent: acc_spec.ink_on_accent,

                accent,
                accent_hi: acc_spec.hi_rgb,
                accent_soft: accent,
                accent_soft_alpha: 42,
                status_green: 0x34D399,
                status_amber: 0xFBBF24,
                status_red: 0xF87171,

                topbar_bg: 0x080A0F,
                topbar_alpha: 224,
                topbar_rim: accent,
                topbar_rim_alpha: 68,
                dock_bg: 0x080A0F,
                dock_alpha: 228,
                dock_rim: accent,
                dock_rim_alpha: 76,
            },
        }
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
