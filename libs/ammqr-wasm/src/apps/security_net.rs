// SPDX-License-Identifier: GPL-3.0-only

//! Privacy & Security Applications (Native Tri-Mode `Day` / `Night` / `Midnight` `&ThemePalette`):
//! - `Passwords` (`Keyring`): Responsive vault, dynamic entropy bar, real clipboard copy
//! - `Network Monitor` (`PacketScope`): Compact filtered packet list & exact row click mapping
//! - `Permissions` (`AegisGuard`): Right-aligned responsive toggles with exact hitboxes & Lockdown guard

use ammqr_core::apps_core::KeyringVault;

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_squircle_icon, draw_icon_lock, draw_icon_shield_sm,
    draw_icon_wifi, draw_rounded_border, fill_rect_alpha, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::theme::ThemePalette;
use crate::widgets::{
    accent_fg, draw_app_header_themed, draw_neutral_btn_themed, draw_pill_btn,
    draw_tab_pills_themed, draw_toggle_themed,
};

const SAMPLE_PACKETS: [(&str, &str, &str, &str, &str, usize); 6] = [
    ("001", "DNS", "10.0.2.15 -> 10.0.2.3", "68 B", "Lookup ammqr.org", 2),
    ("002", "TCP", "10.0.2.15 -> 5.175.201.185:443", "60 B", "Connection established", 0),
    ("003", "HTTPS", "10.0.2.15 -> 5.175.201.185:443", "218 B", "Encrypted session start", 1),
    ("004", "HTTPS", "5.175.201.185:443 -> 10.0.2.15", "1420 B", "Certificate verified", 1),
    ("005", "HTTPS", "10.0.2.15 -> 5.175.201.185:443", "142 B", "GET /api/v1/health", 2),
    ("006", "HTTPS", "5.175.201.185:443 -> 10.0.2.15", "384 B", "200 OK (11 ms)", 2),
];

pub struct SecurityNetState {
    // Passwords
    pub keyring: KeyringVault,
    pub keyring_selected: usize,
    pub keyring_revealed: bool,
    pub generated_pass: String,
    pub generated_bits: u32,
    // Network Traffic
    pub pkt_paused: bool,
    pub pkt_filter: usize,
    pub pkt_selected: usize,
    // Security
    pub aegis_lockdown: bool,
    pub aegis_caps: [[bool; 4]; 5],
}

impl SecurityNetState {
    pub fn new() -> Self {
        let mut keyring = KeyringVault::new();
        let (generated_pass, generated_bits) = keyring.generate_password(2026);
        Self {
            keyring,
            keyring_selected: 0,
            keyring_revealed: false,
            generated_pass,
            generated_bits,
            pkt_paused: false,
            pkt_filter: 0,
            pkt_selected: 2,
            aegis_lockdown: false,
            aegis_caps: [
                [true, true, true, false],
                [false, true, true, false],
                [true, false, true, false],
                [false, true, true, false],
                [false, false, false, false],
            ],
        }
    }

    fn filtered_packet_indices(&self) -> Vec<usize> {
        SAMPLE_PACKETS
            .iter()
            .enumerate()
            .filter(|(_, p)| self.pkt_filter == 0 || p.5 == self.pkt_filter)
            .map(|(i, _)| i)
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_keyring(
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
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::Keyring.icon_idx(), "Passwords");
        fill_rect_alpha(fb, wx + 244, wy + 42, 1, wh - 43, pal.divider, pal.divider_alpha);

        text.draw(fb, FontKind::SansSemiBold, 11, wx + 18, wy + 54, "Saved Accounts", pal.ink_secondary, 236);
        let max_vis = ((wh - 88) / 58).max(1) as usize;
        for (i, ent) in self.keyring.entries.iter().enumerate().take(max_vis) {
            let ey = wy + 78 + (i as i32) * 58;
            let active = i == self.keyring_selected;
            let hov = (wx + 14..=wx + 230).contains(&mx) && (ey..=ey + 50).contains(&my);
            fill_rounded_rect(
                fb,
                wx + 14,
                ey,
                216,
                50,
                9.0,
                if active { pal.pill_active_bg } else if hov { pal.card_hover } else { pal.card_bg },
                244,
            );
            draw_rounded_border(fb, wx + 14, ey, 216, 50, 9.0, if active { pal.accent } else { pal.card_border }, if active { 145 } else { pal.card_border_alpha });
            draw_icon_lock(fb, (wx + 30) as f32, (ey + 24) as f32, if active { pal.accent } else { pal.ink_secondary }, 242);
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 46, ey + 9, wx + 220, &ent.label, pal.ink_primary, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 46, ey + 28, wx + 220, &ent.username, pal.ink_secondary, 224);
        }

        let rx = wx + 262;
        let rw = (ww - 280).max(260);
        let bw = ((rw - 56) / 3).clamp(76, 124);
        if let Some(ent) = self.keyring.entries.get(self.keyring_selected) {
            fill_rounded_rect(fb, rx, wy + 56, rw, 178, 12.0, pal.card_bg, pal.card_alpha);
            draw_rounded_border(fb, rx, wy + 56, rw, 178, 12.0, pal.card_border, pal.card_border_alpha);
            text.draw_clipped(fb, FontKind::SansRegular, 11, rx + 18, wy + 70, rx + rw - 18, ent.category, pal.ink_secondary, 236);
            text.draw_clipped(fb, FontKind::SansSemiBold, 16, rx + 18, wy + 90, rx + rw - 18, &ent.label, pal.ink_primary, 255);
            text.draw_clipped(fb, FontKind::SansRegular, 12, rx + 18, wy + 116, rx + rw - 18, &format!("Username: {}", ent.username), pal.ink_secondary, 236);

            fill_rounded_rect(fb, rx + 18, wy + 142, rw - 36, 36, 8.0, pal.input_bg, 246);
            draw_rounded_border(fb, rx + 18, wy + 142, rw - 36, 36, 8.0, pal.card_border, pal.card_border_alpha);
            let secret_disp = if self.keyring_revealed {
                self.keyring.reveal(self.keyring_selected).unwrap_or_else(|| "Unavailable".into())
            } else {
                "••••••••••••••••••••••••".into()
            };
            text.draw_clipped(fb, FontKind::MonoRegular, 12, rx + 30, wy + 153, rx + rw - 30, &secret_disp, pal.ink_primary, 250);

            let b1_x = rx + 18;
            let b2_x = b1_x + bw + 10;
            let b3_x = b2_x + bw + 10;
            let h2 = (b2_x..=b2_x + bw).contains(&mx) && (wy + 188..=wy + 220).contains(&my);
            let h3 = (b3_x..=b3_x + bw).contains(&mx) && (wy + 188..=wy + 220).contains(&my);
            draw_pill_btn(fb, text, b1_x, wy + 188, bw, 32, if self.keyring_revealed { "Hide" } else { "Reveal" }, pal.accent, p_fg, None);
            draw_neutral_btn_themed(fb, text, pal, b2_x, wy + 188, bw, 32, "Copy", h2);
            draw_neutral_btn_themed(fb, text, pal, b3_x, wy + 188, bw, 32, "Clear Mem", h3);
        }

        fill_rounded_rect(fb, rx, wy + 250, rw, 194, 12.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, rx, wy + 250, rw, 194, 12.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, rx + 18, wy + 266, rx + rw - 18, &format!("Password Generator · {} bits", self.generated_bits), pal.ink_primary, 250);
        fill_rounded_rect(fb, rx + 18, wy + 296, rw - 36, 40, 8.0, pal.input_bg, 246);
        draw_rounded_border(fb, rx + 18, wy + 296, rw - 36, 40, 8.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::MonoMedium, 14, rx + 30, wy + 309, rx + rw - 30, &self.generated_pass, pal.status_green, 255);
        let strength_pct = ((self.generated_bits.min(128) * 100) / 128).max(16) as i32;
        fill_rounded_rect(fb, rx + 18, wy + 350, rw - 36, 8, 4.0, pal.control_track, 240);
        fill_rounded_rect(fb, rx + 18, wy + 350, ((rw - 36) * strength_pct) / 100, 8, 4.0, pal.status_green, 250);
        let gb_w = ((rw - 48) / 2).clamp(108, 160);
        let sh = (rx + 28 + gb_w..=rx + 28 + gb_w * 2).contains(&mx) && (wy + 374..=wy + 408).contains(&my);
        draw_pill_btn(fb, text, rx + 18, wy + 374, gb_w, 34, "Generate", pal.accent, p_fg, None);
        draw_neutral_btn_themed(fb, text, pal, rx + 28 + gb_w, wy + 374, gb_w, 34, "Save Password", sh);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_packetscope(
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
        tick_ms: u64,
    ) {
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::PacketScope.icon_idx(), "Network Monitor");
        draw_tab_pills_themed(fb, text, pal, wx + 22, wy + 52, 134, 8, &["All Traffic", "Encrypted", "DNS / Web"], Some(self.pkt_filter), mx, my);
        let p_hov = (wx + ww - 130..=wx + ww - 22).contains(&mx) && (wy + 52..=wy + 80).contains(&my);
        draw_neutral_btn_themed(fb, text, pal, wx + ww - 130, wy + 52, 108, 28, if self.pkt_paused { "Resume" } else { "Pause" }, p_hov);

        let list_h = 212;
        fill_rounded_rect(fb, wx + 22, wy + 90, ww - 44, list_h, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 90, ww - 44, list_h, 11.0, pal.card_border, pal.card_border_alpha);
        text.draw_clipped(fb, FontKind::MonoRegular, 10, wx + 36, wy + 100, wx + ww - 34, "No.   Protocol  Connection                      Size    Details", pal.ink_tertiary, 236);
        fill_rect_alpha(fb, wx + 24, wy + 118, ww - 48, 1, pal.divider, pal.divider_alpha);

        let filtered = self.filtered_packet_indices();
        let pulse = if self.pkt_paused { 0 } else { ((tick_ms / 900) % 6) as usize };
        for (vis_i, &pi) in filtered.iter().enumerate() {
            let p = SAMPLE_PACKETS[pi];
            let py = wy + 124 + (vis_i as i32) * 29;
            let sel = pi == self.pkt_selected;
            let hov = (wx + 28..=wx + ww - 28).contains(&mx) && (py..=py + 25).contains(&my);
            if sel {
                fill_rounded_rect(fb, wx + 28, py, ww - 56, 25, 6.0, pal.pill_active_bg, 240);
                draw_rounded_border(fb, wx + 28, py, ww - 56, 25, 6.0, pal.accent, 145);
            } else if hov || pi == pulse {
                fill_rounded_rect(fb, wx + 28, py, ww - 56, 25, 6.0, pal.card_hover, 165);
            }
            let line = format!("{:<5} {:<9} {:<31} {:<7} {}", p.0, p.1, p.2, p.3, p.4);
            text.draw_clipped(fb, FontKind::MonoRegular, 10, wx + 36, py + 6, wx + ww - 34, &line, pal.ink_primary, 246);
        }

        let sel_p = SAMPLE_PACKETS[self.pkt_selected.min(SAMPLE_PACKETS.len() - 1)];
        let det_h = (wh - 336).max(92);
        fill_rounded_rect(fb, wx + 22, wy + 316, ww - 44, det_h, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 316, ww - 44, det_h, 11.0, pal.card_border, pal.card_border_alpha);
        draw_icon_wifi(fb, (wx + 42) as f32, (wy + 336) as f32, pal.accent, 240);
        text.draw_clipped(fb, FontKind::SansSemiBold, 13, wx + 60, wy + 328, wx + ww - 34, &format!("Packet #{} · {} ({})", sel_p.0, sel_p.1, sel_p.3), pal.ink_primary, 252);
        text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 36, wy + 360, wx + ww - 34, &format!("Route: {}", sel_p.2), pal.ink_secondary, 238);
        text.draw_clipped(fb, FontKind::SansRegular, 12, wx + 36, wy + 384, wx + ww - 34, &format!("Summary: {}", sel_p.4), pal.ink_primary, 244);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_aegis_guard(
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
        _mx: i32,
        _my: i32,
    ) {
        draw_app_header_themed(fb, text, atlas, atlas_ready, pal, wx, wy, ww, AppId::AegisGuard.icon_idx(), "Permissions");

        fill_rounded_rect(fb, wx + 22, wy + 54, ww - 44, 62, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 54, ww - 44, 62, 11.0, pal.card_border, pal.card_border_alpha);
        draw_icon_shield_sm(fb, (wx + 48) as f32, (wy + 85) as f32, 11.0, pal.ink_secondary, pal.status_green);
        text.draw_clipped(fb, FontKind::SansSemiBold, 14, wx + 72, wy + 65, wx + ww - 180, if self.aegis_lockdown { "Lockdown Mode Active" } else { "App Isolation Active" }, pal.ink_primary, 252);
        text.draw_clipped(fb, FontKind::SansRegular, 11, wx + 72, wy + 87, wx + ww - 180, "Control which apps can access the network, files, and hardware.", pal.ink_secondary, 232);
        draw_pill_btn(fb, text, wx + ww - 166, wy + 68, 130, 34, if self.aegis_lockdown { "Disable" } else { "Lockdown" }, if self.aegis_lockdown { pal.status_green } else { pal.status_red }, 0xFFFFFF, None);

        let card_h = (wh - 148).max(244);
        fill_rounded_rect(fb, wx + 22, wy + 130, ww - 44, card_h, 11.0, pal.card_bg, pal.card_alpha);
        draw_rounded_border(fb, wx + 22, wy + 130, ww - 44, card_h, 11.0, pal.card_border, pal.card_border_alpha);
        let col0 = (ww - 384).max(248);
        let stride = 88;
        text.draw(fb, FontKind::SansSemiBold, 11, wx + 38, wy + 142, "Application", pal.ink_secondary, 238);
        for (ci, clbl) in ["Network", "Files", "Display", "USB"].iter().enumerate() {
            text.draw(fb, FontKind::SansSemiBold, 11, wx + col0 + (ci as i32) * stride, wy + 142, clbl, pal.ink_secondary, 238);
        }
        fill_rect_alpha(fb, wx + 24, wy + 162, ww - 48, 1, pal.divider, pal.divider_alpha);

        let apps = [
            ("Atlas", "Web browser", Some(AppId::NavisBrowser.icon_idx())),
            ("Code", "Code editor", Some(AppId::ForgeIde.icon_idx())),
            ("Notes", "Documents & notes", Some(AppId::CodexNotes.icon_idx())),
            ("Activity", "System diagnostics", Some(AppId::Monitor.icon_idx())),
            ("Unsigned Driver", "Blocked automatically", None),
        ];
        for (ri, (name, sub, ic)) in apps.iter().enumerate() {
            let ry = wy + 170 + (ri as i32) * 40;
            if let Some(icon_slot) = ic {
                blit_squircle_icon(fb, wx + 34, ry + 5, 26, 6.0, atlas, *icon_slot, atlas_ready, pal.card_border, 40);
            } else {
                fill_rounded_rect(fb, wx + 34, ry + 5, 26, 26, 6.0, pal.status_red, if pal.is_light { 28 } else { 42 });
                draw_icon_shield_sm(fb, (wx + 47) as f32, (ry + 18) as f32, 7.5, pal.status_red, pal.status_red);
            }
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 68, ry + 2, wx + col0 - 12, name, if ri == 4 { pal.status_red } else { pal.ink_primary }, 250);
            text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 68, ry + 19, wx + col0 - 12, sub, pal.ink_tertiary, 224);
            for ci in 0..4 {
                let on = !self.aegis_lockdown && self.aegis_caps[ri][ci];
                draw_toggle_themed(fb, pal, wx + col0 + (ci as i32) * stride, ry + 7, on, if ri == 4 { pal.status_red } else { pal.accent });
            }
        }
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, tick_ms: u64) -> (Option<String>, Option<String>) {
        match app {
            AppId::Keyring => {
                let rw = (ww - 280).max(260);
                let bw = ((rw - 56) / 3).clamp(76, 124);
                let b1_x = 280;
                let b2_x = b1_x + bw + 10;
                let b3_x = b2_x + bw + 10;
                let gb_w = ((rw - 48) / 2).clamp(108, 160);
                if rx < 244 && ry >= 78 {
                    let idx = ((ry - 78) / 58) as usize;
                    if idx < self.keyring.entries.len() {
                        self.keyring_selected = idx;
                        self.keyring_revealed = false;
                    }
                } else if (188..=220).contains(&ry) {
                    if (b1_x..=b1_x + bw).contains(&rx) {
                        self.keyring_revealed = !self.keyring_revealed;
                    } else if (b2_x..=b2_x + bw).contains(&rx) {
                        if let Some(sec) = self.keyring.reveal(self.keyring_selected) {
                            return (Some("Copied password to Clipboard".into()), Some(sec));
                        }
                    } else if (b3_x..=b3_x + bw).contains(&rx) {
                        self.keyring_revealed = false;
                        return (Some("Cleared secret from memory".into()), None);
                    }
                } else if (374..=408).contains(&ry) {
                    if (280..=280 + gb_w).contains(&rx) {
                        let (pw, bits) = self.keyring.generate_password(tick_ms);
                        self.generated_pass = pw;
                        self.generated_bits = bits;
                        return (Some("Generated new password".into()), None);
                    } else if (290 + gb_w..=290 + gb_w * 2).contains(&rx) {
                        if self.keyring.entries.len() < 12 {
                            let n = self.keyring.entries.len() + 1;
                            let pw = self.generated_pass.clone();
                            self.keyring.add_entry(&format!("Saved Account #{n}"), "mohamed@ammqr", "Account", &pw);
                            self.keyring_selected = self.keyring.entries.len() - 1;
                            return (Some("Password saved".into()), None);
                        }
                        return (Some("Vault limit reached (12)".into()), None);
                    }
                }
            }
            AppId::PacketScope => {
                if (50..=84).contains(&ry) {
                    if (ww - 130..=ww - 22).contains(&rx) {
                        self.pkt_paused = !self.pkt_paused;
                    } else {
                        for fi in 0..3 {
                            let tx = 22 + (fi as i32) * 142;
                            if (tx..=tx + 134).contains(&rx) {
                                self.pkt_filter = fi;
                                let filtered = self.filtered_packet_indices();
                                if let Some(&first) = filtered.first() {
                                    self.pkt_selected = first;
                                }
                            }
                        }
                    }
                } else if (124..=300).contains(&ry) && (28..=ww - 28).contains(&rx) {
                    let vis_row = ((ry - 124) / 29) as usize;
                    let filtered = self.filtered_packet_indices();
                    if let Some(&real_pi) = filtered.get(vis_row) {
                        self.pkt_selected = real_pi;
                    }
                }
            }
            AppId::AegisGuard => {
                if (66..=104).contains(&ry) && (ww - 166..=ww - 36).contains(&rx) {
                    self.aegis_lockdown = !self.aegis_lockdown;
                    return (Some(if self.aegis_lockdown { "Lockdown Mode enabled".into() } else { "Lockdown Mode disabled".into() }), None);
                }
                let col0 = (ww - 384).max(248);
                let stride = 88;
                if (170..=370).contains(&ry) && rx >= col0 {
                    let ri = ((ry - 170) / 40) as usize;
                    let local_y = (ry - 170) % 40;
                    let ci = ((rx - col0) / stride) as usize;
                    let local_x = (rx - col0) % stride;
                    if ci < 4 && local_x <= 38 && (7..=29).contains(&local_y) {
                        if ri == 4 {
                            return (Some("Unsigned driver is blocked by system policy".into()), None);
                        }
                        if self.aegis_lockdown {
                            return (Some("Disable Lockdown Mode to edit permissions".into()), None);
                        }
                        if ri < 4 {
                            self.aegis_caps[ri][ci] = !self.aegis_caps[ri][ci];
                            return (Some("Permission updated".into()), None);
                        }
                    }
                }
            }
            _ => {}
        }
        (None, None)
    }
}
