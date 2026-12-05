// SPDX-License-Identifier: GPL-3.0-only

//! Floating Titanium-Glass Dock Spring Physics, Parabolic Hover Magnification,
//! Launch Bounce & Zero-Idle-CPU Settling (`#![no_std]`).
//!
//! Also hosts Personalization schema (4 Built-In Studio Wallpapers + 4 Dynamic
//! Shaders + Custom Photo Path + 5 Accent Palettes + 3 Icon Styles).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockPosition {
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperPreset {
    ObsidianDunes = 0,
    TitaniumPrism = 1,
    ArcticSilk = 2,
    AlabasterDaylight = 3,
    DynamicNebula = 4,
    CustomFile = 5,
}

impl WallpaperPreset {
    pub const fn slug(self) -> &'static str {
        match self {
            WallpaperPreset::ObsidianDunes => "obsidian-dunes",
            WallpaperPreset::TitaniumPrism => "titanium-prism",
            WallpaperPreset::ArcticSilk => "arctic-silk",
            WallpaperPreset::AlabasterDaylight => "alabaster-daylight",
            WallpaperPreset::DynamicNebula => "dynamic-nebula",
            WallpaperPreset::CustomFile => "custom",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            WallpaperPreset::ObsidianDunes => "Obsidian Dunes",
            WallpaperPreset::TitaniumPrism => "Titanium Prism",
            WallpaperPreset::ArcticSilk => "Arctic Silk",
            WallpaperPreset::AlabasterDaylight => "Alabaster Daylight",
            WallpaperPreset::DynamicNebula => "Dynamic Nebula",
            WallpaperPreset::CustomFile => "Custom Image",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentColor {
    TungstenAmber = 0,
    ArcticCyan = 1,
    EmeraldPulse = 2,
    TitaniumSilver = 3,
    SolarRose = 4,
}

impl AccentColor {
    pub const fn rgb(self) -> u32 {
        match self {
            AccentColor::TungstenAmber => 0xF59E0B,
            AccentColor::ArcticCyan => 0x38BDF8,
            AccentColor::EmeraldPulse => 0x22C55E,
            AccentColor::TitaniumSilver => 0xCBD5E1,
            AccentColor::SolarRose => 0xF43F5E,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconPackStyle {
    TitaniumGlass,
    Monochrome,
    Compact,
}

#[derive(Clone, Debug)]
pub struct PersonalizationConfig {
    pub wallpaper: WallpaperPreset,
    pub custom_wallpaper_path: String,
    pub accent: AccentColor,
    pub icon_pack: IconPackStyle,
    pub glass_blur_px: u8,
    pub corner_radius_px: u8,
    pub auto_day_night: bool,
    pub reduced_motion: bool,
    pub font_scale_pct: u16,
}

impl Default for PersonalizationConfig {
    fn default() -> Self {
        Self {
            wallpaper: WallpaperPreset::ObsidianDunes,
            custom_wallpaper_path: String::new(),
            accent: AccentColor::TungstenAmber,
            icon_pack: IconPackStyle::TitaniumGlass,
            glass_blur_px: 22,
            corner_radius_px: 16,
            auto_day_night: false,
            reduced_motion: false,
            font_scale_pct: 100,
        }
    }
}

impl PersonalizationConfig {
    pub fn set_custom_wallpaper(&mut self, path: &str) {
        self.wallpaper = WallpaperPreset::CustomFile;
        self.custom_wallpaper_path = path.to_string();
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DockConfig {
    pub position: DockPosition,
    pub base_icon_px: f32,
    pub magnification_enabled: bool,
    pub max_magnification: f32,
    pub influence_radius_px: f32,
    pub auto_hide: bool,
    pub launch_bounce: bool,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            position: DockPosition::Bottom,
            base_icon_px: 48.0,
            magnification_enabled: true,
            max_magnification: 1.55,
            influence_radius_px: 135.0,
            auto_hide: false,
            launch_bounce: true,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DockIconState {
    pub scale: f32,
    pub scale_vel: f32,
    pub bounce_y: f32,
    pub bounce_vel: f32,
}

impl Default for DockIconState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            scale_vel: 0.0,
            bounce_y: 0.0,
            bounce_vel: 0.0,
        }
    }
}

/// Smooth cubic Hermite hover magnification curve (`1.0 ..= max_scale`).
pub fn parabolic_magnification(dist_px: f32, radius_px: f32, max_scale: f32) -> f32 {
    if radius_px <= 0.0 || dist_px < 0.0 || dist_px >= radius_px {
        return 1.0;
    }
    let norm = 1.0 - (dist_px / radius_px);
    let smooth = norm * norm * (3.0 - 2.0 * norm);
    1.0 + (max_scale - 1.0) * smooth
}

pub struct DockAnimator {
    pub config: DockConfig,
    pub icons: Vec<DockIconState>,
    pub hide_progress: f32, // 0.0 visible, 1.0 hidden
}

impl DockAnimator {
    pub fn new(icon_count: usize, config: DockConfig) -> Self {
        Self {
            config,
            icons: alloc::vec![DockIconState::default(); icon_count],
            hide_progress: 0.0,
        }
    }

    pub fn trigger_bounce(&mut self, index: usize) {
        if self.config.launch_bounce
            && let Some(ic) = self.icons.get_mut(index)
        {
            ic.bounce_vel = -260.0; // Upward spring impulse in px/s
        }
    }

    /// Advances critically damped springs by `dt_ms`. Returns `true` if any
    /// icon is still moving; returns `false` once settled so the compositor
    /// consumes **0% idle CPU**!
    pub fn step(&mut self, dt_ms: u32, hovered_local_x: Option<f32>, spacing_px: f32) -> bool {
        let dt = (dt_ms.clamp(1, 33) as f32) / 1000.0;
        let stiffness = 320.0f32;
        let damping = 34.0f32;
        let mut active = false;

        for (i, ic) in self.icons.iter_mut().enumerate() {
            let center_x = (i as f32) * spacing_px + spacing_px * 0.5;
            let target = match (self.config.magnification_enabled, hovered_local_x) {
                (true, Some(mx)) => {
                    let dist = if mx >= center_x {
                        mx - center_x
                    } else {
                        center_x - mx
                    };
                    parabolic_magnification(
                        dist,
                        self.config.influence_radius_px,
                        self.config.max_magnification,
                    )
                }
                _ => 1.0,
            };

            let force = (target - ic.scale) * stiffness - ic.scale_vel * damping;
            ic.scale_vel += force * dt;
            ic.scale += ic.scale_vel * dt;

            let d_scale = if target >= ic.scale {
                target - ic.scale
            } else {
                ic.scale - target
            };
            let abs_v = if ic.scale_vel >= 0.0 {
                ic.scale_vel
            } else {
                -ic.scale_vel
            };
            if d_scale < 0.002 && abs_v < 0.005 {
                ic.scale = target;
                ic.scale_vel = 0.0;
            } else {
                active = true;
            }

            // Launch bounce vertical damped spring back to y=0
            let b_force = -ic.bounce_y * 280.0 - ic.bounce_vel * 16.0;
            ic.bounce_vel += b_force * dt;
            ic.bounce_y += ic.bounce_vel * dt;
            if ic.bounce_y > 0.0 {
                ic.bounce_y = 0.0;
                ic.bounce_vel = -ic.bounce_vel * 0.35;
            }
            let abs_by = if ic.bounce_y >= 0.0 { ic.bounce_y } else { -ic.bounce_y };
            let abs_bv = if ic.bounce_vel >= 0.0 { ic.bounce_vel } else { -ic.bounce_vel };
            if abs_by < 0.2 && abs_bv < 2.0 {
                ic.bounce_y = 0.0;
                ic.bounce_vel = 0.0;
            } else {
                active = true;
            }
        }

        // Auto-hide slide
        let target_hide = if self.config.auto_hide && hovered_local_x.is_none() {
            1.0
        } else {
            0.0
        };
        let dh = target_hide - self.hide_progress;
        let abs_dh = if dh >= 0.0 { dh } else { -dh };
        if abs_dh < 0.005 {
            self.hide_progress = target_hide;
        } else {
            self.hide_progress += dh * (dt * 12.0).min(1.0);
            active = true;
        }

        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_spring_magnifies_smoothly_and_settles_to_zero_cpu() {
        let mut anim = DockAnimator::new(6, DockConfig::default());
        // Hover over icon 2 (center_x = 2*60 + 30 = 150)
        for _ in 0..40 {
            anim.step(16, Some(150.0), 60.0);
        }
        assert!(anim.icons[2].scale > 1.45);
        assert!(anim.icons[2].scale > anim.icons[1].scale);
        assert!(anim.icons[1].scale > anim.icons[5].scale);

        // Move pointer away + trigger bounce -> must converge & return false (0% idle CPU!)
        anim.trigger_bounce(2);
        let mut settled = false;
        for _ in 0..160 {
            if !anim.step(16, None, 60.0) {
                settled = true;
                break;
            }
        }
        assert!(settled, "Dock spring failed to settle to 0% idle CPU");
        assert!((anim.icons[2].scale - 1.0).abs() < 0.001);
        assert_eq!(anim.icons[2].bounce_y, 0.0);
    }
}
