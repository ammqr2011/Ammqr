// SPDX-License-Identifier: GPL-3.0-only

//! Browser & Privacy Applications:
//! - `Atlas`: Calm, private web browser
//! - Internal security/network helpers (hidden from consumer menus)

use ammqr_core::apps_core::KeyringVault;

use crate::app_registry::AppId;
use crate::gfx::{
    FB_LEN, ICON_ATLAS_LEN, blit_squircle_icon, draw_icon_lock, draw_icon_shield_sm,
    draw_icon_wifi, draw_rounded_border, fill_rect_alpha, fill_rounded_rect,
};
use crate::text::{FontKind, TextEngine};
use crate::widgets::{
    BLOCK_BG, CRIMSON, DEEP_BG, DIM, INK, MUTED, VERDIGRIS, accent_fg, draw_app_header,
    draw_neutral_btn, draw_pill_btn, draw_tab_pills, draw_toggle,
};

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

    #[allow(clippy::too_many_arguments)]
    pub fn draw_keyring(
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
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::Keyring.icon_idx(), "Passwords", "", MUTED, acc);
        fill_rect_alpha(fb, wx + 244, wy + 42, 1, wh - 43, 0xFFFFFF, 16);

        text.draw(fb, FontKind::SansSemiBold, 11, wx + 18, wy + 54, "Saved Accounts", MUTED, 230);
        for (i, ent) in self.keyring.entries.iter().enumerate().take(6) {
            let ey = wy + 78 + (i as i32) * 58;
            let active = i == self.keyring_selected;
            if active {
                fill_rounded_rect(fb, wx + 14, ey, 216, 50, 9.0, 0xFFFFFF, 22);
            } else {
                fill_rounded_rect(fb, wx + 14, ey, 216, 50, 9.0, BLOCK_BG, 215);
            }
            draw_icon_lock(fb, (wx + 30) as f32, (ey + 24) as f32, if active { INK } else { MUTED }, 240);
            text.draw_clipped(fb, FontKind::SansSemiBold, 12, wx + 46, ey + 9, wx + 220, &ent.label, INK, 248);
            text.draw_clipped(fb, FontKind::SansRegular, 10, wx + 46, ey + 28, wx + 220, &ent.username, MUTED, 218);
        }

        let rx = wx + 262;
        let rw = ww - 280;
        if let Some(ent) = self.keyring.entries.get(self.keyring_selected) {
            fill_rounded_rect(fb, rx, wy + 56, rw, 178, 12.0, BLOCK_BG, 235);
            draw_rounded_border(fb, rx, wy + 56, rw, 178, 12.0, 0xFFFFFF, 18);
            text.draw(fb, FontKind::SansRegular, 11, rx + 18, wy + 70, ent.category, MUTED, 230);
            text.draw(fb, FontKind::SansSemiBold, 16, rx + 18, wy + 90, &ent.label, INK, 255);
            text.draw(fb, FontKind::SansRegular, 12, rx + 18, wy + 116, &format!("Username: {}", ent.username), MUTED, 230);

            fill_rounded_rect(fb, rx + 18, wy + 142, rw - 36, 36, 8.0, DEEP_BG, 235);
            let secret_disp = if self.keyring_revealed {
                self.keyring.reveal(self.keyring_selected).unwrap_or_else(|| "Unavailable".into())
            } else {
                "••••••••••••••••••••••••".into()
            };
            text.draw_clipped(fb, FontKind::MonoRegular, 12, rx + 30, wy + 153, rx + rw - 30, &secret_disp, INK, 248);

            draw_pill_btn(fb, text, rx + 18, wy + 188, 124, 32, if self.keyring_revealed { "Hide" } else { "Reveal" }, acc, p_fg, None);
            draw_neutral_btn(fb, text, rx + 152, wy + 188, 124, 32, "Copy", false);
            draw_neutral_btn(fb, text, rx + 286, wy + 188, 124, 32, "Clear Memory", false);
        }

        fill_rounded_rect(fb, rx, wy + 252, rw, 198, 12.0, BLOCK_BG, 235);
        draw_rounded_border(fb, rx, wy + 252, rw, 198, 12.0, 0xFFFFFF, 18);
        text.draw(fb, FontKind::SansSemiBold, 13, rx + 18, wy + 268, "Password Generator", INK, 248);
        fill_rounded_rect(fb, rx + 18, wy + 298, rw - 36, 40, 8.0, DEEP_BG, 240);
        text.draw_clipped(fb, FontKind::MonoMedium, 14, rx + 30, wy + 311, rx + rw - 30, &self.generated_pass, VERDIGRIS, 255);
        fill_rounded_rect(fb, rx + 18, wy + 352, rw - 36, 8, 4.0, DEEP_BG, 245);
        fill_rounded_rect(fb, rx + 18, wy + 352, ((rw - 36) * 92) / 100, 8, 4.0, VERDIGRIS, 245);
        draw_pill_btn(fb, text, rx + 18, wy + 378, 152, 34, "Generate", acc, p_fg, None);
        draw_neutral_btn(fb, text, rx + 182, wy + 378, 160, 34, "Save Password", false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_packetscope(
        &self,
        fb: &mut [u8; FB_LEN],
        text: &mut TextEngine,
        atlas: &[u8; ICON_ATLAS_LEN],
        atlas_ready: bool,
        wx: i32,
        wy: i32,
        ww: i32,
        wh: i32,
        tick_ms: u64,
        acc: u32,
        _acc_hi: u32,
    ) {
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::PacketScope.icon_idx(), "Network Monitor", "", MUTED, acc);
        draw_tab_pills(fb, text, wx + 22, wy + 52, 138, 8, &["All Traffic", "Encrypted", "DNS / Web"], self.pkt_filter, acc);
        draw_neutral_btn(fb, text, wx + ww - 130, wy + 52, 108, 28, if self.pkt_paused { "Resume" } else { "Pause" }, false);

        let pkts = [
            ("001", "DNS", "10.0.2.15 -> 10.0.2.3", "68 B", "Lookup ammqr.org", 2),
            ("002", "TCP", "10.0.2.15 -> 5.175.201.185:443", "60 B", "Connection established", 0),
            ("003", "HTTPS", "10.0.2.15 -> 5.175.201.185:443", "218 B", "Encrypted session start", 1),
            ("004", "HTTPS", "5.175.201.185:443 -> 10.0.2.15", "1420 B", "Certificate verified", 1),
            ("005", "HTTPS", "10.0.2.15 -> 5.175.201.185:443", "142 B", "GET /api/v1/health", 2),
            ("006", "HTTPS", "5.175.201.185:443 -> 10.0.2.15", "384 B", "200 OK (11 ms)", 2),
        ];

        fill_rounded_rect(fb, wx + 22, wy + 90, ww - 44, 214, 11.0, BLOCK_BG, 234);
        draw_rounded_border(fb, wx + 22, wy + 90, ww - 44, 214, 11.0, 0xFFFFFF, 18);
        text.draw(fb, FontKind::SansRegular, 11, wx + 36, wy + 100, "No.   Protocol  Connection                      Size    Details", DIM, 230);
        fill_rect_alpha(fb, wx + 24, wy + 118, ww - 48, 1, 0xFFFFFF, 14);

        let pulse = if self.pkt_paused { 0 } else { ((tick_ms / 900) % 6) as usize };
        for (pi, p) in pkts.iter().enumerate() {
            if self.pkt_filter == 1 && p.5 != 1 {
                continue;
            }
            if self.pkt_filter == 2 && p.5 != 2 {
                continue;
            }
            let py = wy + 124 + (pi as i32) * 29;
            let sel = pi == self.pkt_selected;
            if sel {
                fill_rounded_rect(fb, wx + 28, py, ww - 56, 25, 6.0, acc, 36);
            } else if pi == pulse {
                fill_rounded_rect(fb, wx + 28, py, ww - 56, 25, 6.0, 0xFFFFFF, 12);
            }
            let line = format!("{:<5} {:<9} {:<31} {:<7} {}", p.0, p.1, p.2, p.3, p.4);
            text.draw_clipped(fb, FontKind::MonoRegular, 10, wx + 36, py + 6, wx + ww - 34, &line, INK, 240);
        }

        let sel_p = pkts[self.pkt_selected.min(5)];
        fill_rounded_rect(fb, wx + 22, wy + 318, ww - 44, wh - 338, 11.0, BLOCK_BG, 235);
        draw_rounded_border(fb, wx + 22, wy + 318, ww - 44, wh - 338, 11.0, 0xFFFFFF, 18);
        draw_icon_wifi(fb, (wx + 42) as f32, (wy + 338) as f32, MUTED, 235);
        text.draw(fb, FontKind::SansSemiBold, 13, wx + 60, wy + 330, &format!("Packet #{} · {} ({})", sel_p.0, sel_p.1, sel_p.3), INK, 250);
        text.draw(fb, FontKind::SansRegular, 12, wx + 36, wy + 364, &format!("Route: {}", sel_p.2), MUTED, 235);
        text.draw(fb, FontKind::SansRegular, 12, wx + 36, wy + 390, &format!("Summary: {}", sel_p.4), INK, 240);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_aegis_guard(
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
        draw_app_header(fb, text, atlas, atlas_ready, wx, wy, ww, AppId::AegisGuard.icon_idx(), "Permissions", "", MUTED, acc);

        fill_rounded_rect(fb, wx + 22, wy + 54, ww - 44, 62, 11.0, BLOCK_BG, 235);
        draw_rounded_border(fb, wx + 22, wy + 54, ww - 44, 62, 11.0, 0xFFFFFF, 18);
        draw_icon_shield_sm(fb, (wx + 48) as f32, (wy + 85) as f32, 11.0, MUTED, VERDIGRIS);
        text.draw(fb, FontKind::SansSemiBold, 14, wx + 72, wy + 65, if self.aegis_lockdown { "Lockdown Mode Active" } else { "App Isolation Active" }, INK, 250);
        text.draw(fb, FontKind::SansRegular, 11, wx + 72, wy + 87, "Control which apps can access the network, files, and hardware.", MUTED, 228);
        draw_pill_btn(fb, text, wx + ww - 166, wy + 68, 130, 34, if self.aegis_lockdown { "Disable" } else { "Lockdown" }, if self.aegis_lockdown { VERDIGRIS } else { CRIMSON }, 0xFFFFFF, None);

        fill_rounded_rect(fb, wx + 22, wy + 130, ww - 44, 244, 11.0, BLOCK_BG, 234);
        draw_rounded_border(fb, wx + 22, wy + 130, ww - 44, 244, 11.0, 0xFFFFFF, 18);
        text.draw(fb, FontKind::SansRegular, 11, wx + 38, wy + 142, "Application", DIM, 235);
        for (ci, clbl) in ["Network", "Files", "Display", "USB"].iter().enumerate() {
            text.draw(fb, FontKind::SansRegular, 11, wx + 362 + (ci as i32) * 96, wy + 142, clbl, DIM, 235);
        }
        fill_rect_alpha(fb, wx + 24, wy + 162, ww - 48, 1, 0xFFFFFF, 14);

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
                blit_squircle_icon(fb, wx + 34, ry + 5, 26, 6.0, atlas, *icon_slot, atlas_ready, 0xFFFFFF, 28);
            } else {
                fill_rounded_rect(fb, wx + 34, ry + 5, 26, 26, 6.0, 0x2B161A, 245);
                draw_icon_shield_sm(fb, (wx + 47) as f32, (ry + 18) as f32, 7.5, CRIMSON, CRIMSON);
            }
            text.draw(fb, FontKind::SansSemiBold, 12, wx + 68, ry + 2, name, if ri == 4 { CRIMSON } else { INK }, 248);
            text.draw(fb, FontKind::SansRegular, 10, wx + 68, ry + 19, sub, DIM, 220);
            for ci in 0..4 {
                let on = !self.aegis_lockdown && self.aegis_caps[ri][ci];
                draw_toggle(fb, wx + 360 + (ci as i32) * 96, ry + 7, on, if ri == 4 { CRIMSON } else { acc });
            }
        }
        let _ = wh;
    }

    pub fn on_mouse_down(&mut self, app: AppId, rx: i32, ry: i32, ww: i32, tick_ms: u64) -> (Option<String>, Option<String>) {
        match app {
            AppId::Keyring => {
                if rx < 244 && ry >= 78 {
                    let idx = ((ry - 78) / 58) as usize;
                    if idx < self.keyring.entries.len() {
                        self.keyring_selected = idx;
                        self.keyring_revealed = false;
                    }
                } else if (186..=222).contains(&ry) {
                    if (280..=404).contains(&rx) {
                        self.keyring_revealed = !self.keyring_revealed;
                    } else if (414..=538).contains(&rx) {
                        if let Some(sec) = self.keyring.reveal(self.keyring_selected) {
                            return (Some("Copied to Clipboard".into()), Some(sec));
                        }
                    } else if (548..=672).contains(&rx) {
                        self.keyring_revealed = false;
                        return (Some("Cleared from memory".into()), None);
                    }
                } else if (376..=416).contains(&ry) {
                    if (280..=432).contains(&rx) {
                        let (pw, bits) = self.keyring.generate_password(tick_ms);
                        self.generated_pass = pw;
                        self.generated_bits = bits;
                        return (Some("Generated new password".into()), None);
                    } else if (444..=604).contains(&rx) && self.keyring.entries.len() < 6 {
                        let n = self.keyring.entries.len() + 1;
                        let pw = self.generated_pass.clone();
                        self.keyring.add_entry(&format!("Saved Account #{n}"), "mohamed@ammqr", "Account", &pw);
                        self.keyring_selected = self.keyring.entries.len() - 1;
                        return (Some("Password saved".into()), None);
                    }
                }
            }
            AppId::PacketScope => {
                if (50..=84).contains(&ry) {
                    if (ww - 130..=ww - 22).contains(&rx) {
                        self.pkt_paused = !self.pkt_paused;
                    } else {
                        for fi in 0..3 {
                            let tx = 22 + (fi as i32) * 146;
                            if (tx..=tx + 138).contains(&rx) {
                                self.pkt_filter = fi;
                            }
                        }
                    }
                } else if (122..=300).contains(&ry) {
                    let row = ((ry - 122) / 29) as usize;
                    if row < 6 {
                        self.pkt_selected = row;
                    }
                }
            }
            AppId::AegisGuard => {
                if (66..=104).contains(&ry) && (ww - 166..=ww - 36).contains(&rx) {
                    self.aegis_lockdown = !self.aegis_lockdown;
                    return (Some(if self.aegis_lockdown { "Lockdown Mode enabled".into() } else { "Lockdown Mode disabled".into() }), None);
                }
                if (170..=370).contains(&ry) && rx >= 354 {
                    let ri = ((ry - 170) / 40) as usize;
                    let ci = ((rx - 360) / 96) as usize;
                    if ri < 4 && ci < 4 {
                        self.aegis_caps[ri][ci] = !self.aegis_caps[ri][ci];
                        return (Some("Permission updated".into()), None);
                    }
                }
            }
            _ => {}
        }
        (None, None)
    }
}
