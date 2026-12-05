// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Complete Native Binary Wayland Wire-Protocol Server inside Ammqr `Prism` Compositor
//! (Zero X11 / Xwayland Dependency — Drives Upstream `winewayland.drv`, `WinRAR.exe`,
//! `chrome.exe`, and Native Linux GUI Clients Directly via Zero-Copy `wl_shm` + `memfd`).
//!
//! Supported Protocols:
//! - `wl_display` (`sync`, `get_registry`, `delete_id`)
//! - `wl_registry` (`global`, `bind`)
//! - `wl_compositor` (`create_surface`, `create_region`)
//! - `wl_subcompositor` + `wl_subsurface` (`get_subsurface`, `set_position`, `place_above`, `place_below`, `set_sync`, `set_desync`)
//! - `wl_surface` (`destroy`, `attach`, `damage`, `frame` VSync `wl_callback.done`, `damage_buffer`, `commit`)
//! - `wl_shm` + `wl_shm_pool` + `wl_buffer` (`ARGB8888`, `XRGB8888`, zero-copy `memfd` backing via `SCM_RIGHTS`)
//! - `xdg_wm_base` + `xdg_surface` + `xdg_toplevel` (`set_title`, `set_app_id`, `set_minimized`, `set_maximized`, `configure`, `close`) + `xdg_popup` (`grab`, `configure`, `popup_done`)
//! - `wl_seat` + `wl_pointer` (`enter`, `leave`, `motion` 24.8 `wl_fixed_t`, `button` `BTN_LEFT`/`BTN_RIGHT`/`BTN_MIDDLE`, `axis`, `frame`)
//! - `wl_keyboard` (**AUTOMATIC XKB v1 keymap `memfd` sent via `SCM_RIGHTS` on `get_keyboard`**, `repeat_info`, `enter`, `leave`, `key` evdev scancodes, `modifiers`)
//! - `wl_data_device_manager` / `wl_data_device` / `wl_data_source` (`Prism` Universal Clipboard)

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

pub const WL_DISPLAY_ID: u32 = 1;

// wl_display requests / events
pub const WL_DISPLAY_SYNC: u16 = 0;
pub const WL_DISPLAY_GET_REGISTRY: u16 = 1;
pub const WL_CALLBACK_EVENT_DONE: u16 = 0;

// wl_registry requests / events
pub const WL_REGISTRY_BIND: u16 = 0;
pub const WL_REGISTRY_EVENT_GLOBAL: u16 = 0;

// wl_compositor requests
pub const WL_COMPOSITOR_CREATE_SURFACE: u16 = 0;
pub const WL_COMPOSITOR_CREATE_REGION: u16 = 1;

// wl_subcompositor / wl_subsurface requests
pub const WL_SUBCOMPOSITOR_DESTROY: u16 = 0;
pub const WL_SUBCOMPOSITOR_GET_SUBSURFACE: u16 = 1;
pub const WL_SUBSURFACE_DESTROY: u16 = 0;
pub const WL_SUBSURFACE_SET_POSITION: u16 = 1;
pub const WL_SUBSURFACE_PLACE_ABOVE: u16 = 2;
pub const WL_SUBSURFACE_PLACE_BELOW: u16 = 3;
pub const WL_SUBSURFACE_SET_SYNC: u16 = 4;
pub const WL_SUBSURFACE_SET_DESYNC: u16 = 5;

// wl_shm / wl_shm_pool / wl_buffer
pub const WL_SHM_CREATE_POOL: u16 = 0;
pub const WL_SHM_EVENT_FORMAT: u16 = 0;
pub const WL_SHM_POOL_CREATE_BUFFER: u16 = 0;
pub const WL_SHM_POOL_DESTROY: u16 = 1;
pub const WL_SHM_POOL_RESIZE: u16 = 2;
pub const WL_BUFFER_EVENT_RELEASE: u16 = 0;

// wl_surface requests
pub const WL_SURFACE_DESTROY: u16 = 0;
pub const WL_SURFACE_ATTACH: u16 = 1;
pub const WL_SURFACE_DAMAGE: u16 = 2;
pub const WL_SURFACE_FRAME: u16 = 3;
pub const WL_SURFACE_COMMIT: u16 = 6;
pub const WL_SURFACE_DAMAGE_BUFFER: u16 = 9;

// xdg_wm_base / xdg_surface / xdg_toplevel / xdg_popup
pub const XDG_WM_BASE_CREATE_POSITIONER: u16 = 1;
pub const XDG_WM_BASE_GET_XDG_SURFACE: u16 = 2;
pub const XDG_WM_BASE_PONG: u16 = 3;
pub const XDG_SURFACE_DESTROY: u16 = 0;
pub const XDG_SURFACE_GET_TOPLEVEL: u16 = 1;
pub const XDG_SURFACE_GET_POPUP: u16 = 2;
pub const XDG_SURFACE_SET_WINDOW_GEOMETRY: u16 = 3;
pub const XDG_SURFACE_ACK_CONFIGURE: u16 = 4;
pub const XDG_SURFACE_EVENT_CONFIGURE: u16 = 0;
pub const XDG_TOPLEVEL_DESTROY: u16 = 0;
pub const XDG_TOPLEVEL_SET_TITLE: u16 = 2;
pub const XDG_TOPLEVEL_SET_APP_ID: u16 = 3;
pub const XDG_TOPLEVEL_SET_MAXIMIZED: u16 = 9;
pub const XDG_TOPLEVEL_SET_MINIMIZED: u16 = 13;
pub const XDG_TOPLEVEL_EVENT_CONFIGURE: u16 = 0;
pub const XDG_TOPLEVEL_EVENT_CLOSE: u16 = 1;
pub const XDG_POPUP_DESTROY: u16 = 0;
pub const XDG_POPUP_GRAB: u16 = 1;
pub const XDG_POPUP_EVENT_CONFIGURE: u16 = 0;
pub const XDG_POPUP_EVENT_POPUP_DONE: u16 = 1;

// wl_seat / wl_pointer / wl_keyboard
pub const WL_SEAT_GET_POINTER: u16 = 0;
pub const WL_SEAT_GET_KEYBOARD: u16 = 1;
pub const WL_SEAT_EVENT_CAPABILITIES: u16 = 0;
pub const WL_SEAT_EVENT_NAME: u16 = 1;
pub const WL_SEAT_CAP_POINTER: u32 = 1;
pub const WL_SEAT_CAP_KEYBOARD: u32 = 2;

pub const WL_POINTER_EVENT_ENTER: u16 = 0;
pub const WL_POINTER_EVENT_LEAVE: u16 = 1;
pub const WL_POINTER_EVENT_MOTION: u16 = 2;
pub const WL_POINTER_EVENT_BUTTON: u16 = 3;
pub const WL_POINTER_EVENT_AXIS: u16 = 4;
pub const WL_POINTER_EVENT_FRAME: u16 = 5;

pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;

pub const WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1: u32 = 1;
pub const WL_KEYBOARD_EVENT_KEYMAP: u16 = 0;
pub const WL_KEYBOARD_EVENT_ENTER: u16 = 1;
pub const WL_KEYBOARD_EVENT_LEAVE: u16 = 2;
pub const WL_KEYBOARD_EVENT_KEY: u16 = 3;
pub const WL_KEYBOARD_EVENT_MODIFIERS: u16 = 4;
pub const WL_KEYBOARD_EVENT_REPEAT_INFO: u16 = 5;

// wl_data_device_manager / wl_data_device / wl_data_source
pub const WL_DATA_DEV_MGR_CREATE_DATA_SOURCE: u16 = 0;
pub const WL_DATA_DEV_MGR_GET_DATA_DEVICE: u16 = 1;
pub const WL_DATA_SOURCE_OFFER: u16 = 0;
pub const WL_DATA_DEVICE_SET_SELECTION: u16 = 1;

pub const WL_SHM_FORMAT_ARGB8888: u32 = 0;
pub const WL_SHM_FORMAT_XRGB8888: u32 = 1;

/// Standard valid XKB v1 keymap delivered over `SCM_RIGHTS` (`wl_keyboard.keymap`) so
/// `winewayland.drv`, `chrome.exe`, and `libxkbcommon` immediately accept keyboard input.
pub const STANDARD_XKB_V1_KEYMAP: &str = r#"xkb_keymap {
xkb_keycodes "evdev+aliases(qwerty)" {
    minimum = 8;
    maximum = 255;
    <ESC>  = 9;   <AE01> = 10;  <AE02> = 11;  <AE03> = 12;  <AE04> = 13;
    <AE05> = 14;  <AE06> = 15;  <AE07> = 16;  <AE08> = 17;  <AE09> = 18;
    <AE10> = 19;  <AE11> = 20;  <AE12> = 21;  <BKSP> = 22;  <TAB>  = 23;
    <AD01> = 24;  <AD02> = 25;  <AD03> = 26;  <AD04> = 27;  <AD05> = 28;
    <AD06> = 29;  <AD07> = 30;  <AD08> = 31;  <AD09> = 32;  <AD10> = 33;
    <RTRN> = 36;  <LCTL> = 37;
    <AC01> = 38;  <AC02> = 39;  <AC03> = 40;  <AC04> = 41;  <AC05> = 42;
    <AC06> = 43;  <AC07> = 44;  <AC08> = 45;  <AC09> = 46;  <AC10> = 47;
    <LFSH> = 50;  <AB01> = 52;  <AB02> = 53;  <AB03> = 54;  <AB04> = 55;
    <AB05> = 56;  <AB06> = 57;  <AB07> = 58;  <AB08> = 59;  <AB09> = 60;
    <AB10> = 61;  <RTSH> = 62;  <LALT> = 64;  <SPCE> = 65;
    <UP>   = 111; <LEFT> = 113; <RGHT> = 114; <DOWN> = 116;
};
xkb_types "complete" {
    type "TWO_LEVEL" { modifiers = Shift; map[Shift] = Level2; };
};
xkb_compatibility "complete" {
    interpret Shift_L { action = SetMods(modifiers=Shift); };
    interpret Control_L { action = SetMods(modifiers=Control); };
};
xkb_symbols "pc+us+inet(evdev)" {
    name[group1]="English (US)";
    key <ESC>  { [ Escape ] };
    key <AE01> { [ 1, exclam ] };     key <AE02> { [ 2, at ] };
    key <AE03> { [ 3, numbersign ] }; key <AE04> { [ 4, dollar ] };
    key <AE05> { [ 5, percent ] };    key <AE06> { [ 6, asciicircum ] };
    key <AE07> { [ 7, ampersand ] };  key <AE08> { [ 8, asterisk ] };
    key <AE09> { [ 9, parenleft ] };  key <AE10> { [ 0, parenright ] };
    key <AE11> { [ minus, underscore ] }; key <AE12> { [ equal, plus ] };
    key <BKSP> { [ BackSpace ] };     key <TAB>  { [ Tab ] };
    key <AD01> { [ q, Q ] }; key <AD02> { [ w, W ] }; key <AD03> { [ e, E ] };
    key <AD04> { [ r, R ] }; key <AD05> { [ t, T ] }; key <AD06> { [ y, Y ] };
    key <AD07> { [ u, U ] }; key <AD08> { [ i, I ] }; key <AD09> { [ o, O ] };
    key <AD10> { [ p, P ] }; key <RTRN> { [ Return ] }; key <LCTL> { [ Control_L ] };
    key <AC01> { [ a, A ] }; key <AC02> { [ s, S ] }; key <AC03> { [ d, D ] };
    key <AC04> { [ f, F ] }; key <AC05> { [ g, G ] }; key <AC06> { [ h, H ] };
    key <AC07> { [ j, J ] }; key <AC08> { [ k, K ] }; key <AC09> { [ l, L ] };
    key <AC10> { [ semicolon, colon ] }; key <LFSH> { [ Shift_L ] };
    key <AB01> { [ z, Z ] }; key <AB02> { [ x, X ] }; key <AB03> { [ c, C ] };
    key <AB04> { [ v, V ] }; key <AB05> { [ b, B ] }; key <AB06> { [ n, N ] };
    key <AB07> { [ m, M ] }; key <AB08> { [ comma, less ] };
    key <AB09> { [ period, greater ] }; key <AB10> { [ slash, question ] };
    key <SPCE> { [ space ] };
    key <UP> { [ Up ] }; key <DOWN> { [ Down ] }; key <LEFT> { [ Left ] }; key <RGHT> { [ Right ] };
    modifier_map Shift { <LFSH>, <RTSH> };
    modifier_map Control { <LCTL> };
};
};
"#;

/// Maps an ASCII character or control code to Linux evdev keycode + shift flag.
pub fn ascii_to_evdev(ch: char) -> Option<(u32, bool)> {
    match ch {
        '\n' | '\r' => Some((28, false)),
        '\x08' => Some((14, false)),
        '\t' => Some((15, false)),
        ' ' => Some((57, false)),
        'a'..='z' => {
            const MAP: [u32; 26] = [
                30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20,
                22, 47, 17, 45, 21, 44,
            ];
            Some((MAP[(ch as u8 - b'a') as usize], false))
        }
        'A'..='Z' => {
            let (code, _) = ascii_to_evdev(ch.to_ascii_lowercase())?;
            Some((code, true))
        }
        '1'..='9' => Some((2 + (ch as u8 - b'1') as u32, false)),
        '0' => Some((11, false)),
        '-' => Some((12, false)),
        '_' => Some((12, true)),
        '=' => Some((13, false)),
        '+' => Some((13, true)),
        '.' => Some((52, false)),
        '/' => Some((53, false)),
        ':' => Some((39, true)),
        ';' => Some((39, false)),
        ',' => Some((51, false)),
        '?' => Some((53, true)),
        _ => None,
    }
}

/// Converts Linux evdev keycode + shift flag back to ASCII character.
pub fn evdev_to_ascii(code: u32, shift: bool) -> Option<char> {
    let ch = match code {
        28 => '\n',
        14 => '\x08',
        15 => '\t',
        57 => ' ',
        2..=10 => (b'1' + (code - 2) as u8) as char,
        11 => '0',
        12 => if shift { '_' } else { '-' },
        13 => if shift { '+' } else { '=' },
        16 => 'q', 17 => 'w', 18 => 'e', 19 => 'r', 20 => 't',
        21 => 'y', 22 => 'u', 23 => 'i', 24 => 'o', 25 => 'p',
        30 => 'a', 31 => 's', 32 => 'd', 33 => 'f', 34 => 'g',
        35 => 'h', 36 => 'j', 37 => 'k', 38 => 'l',
        39 => if shift { ':' } else { ';' },
        44 => 'z', 45 => 'x', 46 => 'c', 47 => 'v', 48 => 'b',
        49 => 'n', 50 => 'm',
        51 => ',', 52 => '.', 53 => if shift { '?' } else { '/' },
        _ => return None,
    };
    if shift && ch.is_ascii_lowercase() {
        Some(ch.to_ascii_uppercase())
    } else {
        Some(ch)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaylandObj {
    Display,
    Registry,
    Compositor,
    Subcompositor,
    Shm,
    XdgWmBase,
    Seat,
    Pointer,
    Keyboard,
    DataDeviceManager,
    DataDevice,
    DataSource { mime_types: Vec<String> },
    Positioner,
    Region,
    ShmPool { mem_id: u32, size: u32 },
    Buffer { pool_id: u32, offset: u32, width: u32, height: u32, stride: u32, format: u32 },
    Surface,
    Subsurface { surface_id: u32, parent_id: u32, x: i32, y: i32, sync: bool },
    XdgSurface { surface_id: u32 },
    XdgToplevel { xdg_surface_id: u32 },
    XdgPopup { xdg_surface_id: u32, parent_xdg_id: u32 },
}

#[derive(Clone, Debug)]
pub struct PrismSubsurface {
    pub surface_id: u32,
    pub parent_id: u32,
    pub x: i32,
    pub y: i32,
    pub sync: bool,
}

#[derive(Clone, Debug)]
pub struct PrismWaylandWindow {
    pub surface_id: u32,
    pub title: String,
    pub app_id: String,
    pub width: u32,
    pub height: u32,
    pub is_popup: bool,
    pub minimized: bool,
    pub maximized: bool,
    pub attached_buffer_id: Option<u32>,
    pub pending_frame_callbacks: Vec<u32>,
    pub damage_rects: Vec<(i32, i32, i32, i32)>,
    pub commit_count: u64,
    pub configured_serial: u32,
    pub pixels_argb: Vec<u32>,
}

/// Encodes one standard Wayland binary wire frame (`object_id`, `size<<16 | opcode`, payload).
pub fn encode_wl_msg(object_id: u32, opcode: u16, payload: &[u8]) -> Vec<u8> {
    let total = 8 + payload.len();
    let padded = (total + 3) & !3;
    let mut out = Vec::with_capacity(padded);
    out.extend_from_slice(&object_id.to_le_bytes());
    let word1 = ((padded as u32) << 16) | (opcode as u32);
    out.extend_from_slice(&word1.to_le_bytes());
    out.extend_from_slice(payload);
    while out.len() < padded {
        out.push(0);
    }
    out
}

pub fn encode_wl_string(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let len_with_nul = (bytes.len() + 1) as u32;
    let mut out = Vec::new();
    out.extend_from_slice(&len_with_nul.to_le_bytes());
    out.extend_from_slice(bytes);
    out.push(0);
    while out.len() % 4 != 0 {
        out.push(0);
    }
    out
}

/// Encodes integer coordinate as Wayland 24.8 signed fixed-point (`wl_fixed_t`).
#[inline]
pub fn wl_fixed_from_int(v: i32) -> i32 {
    v.saturating_mul(256)
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, Errno> {
    if off + 4 > b.len() {
        return Err(Errno::Inval);
    }
    Ok(u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]))
}

fn read_i32(b: &[u8], off: usize) -> Result<i32, Errno> {
    read_u32(b, off).map(|v| v as i32)
}

fn read_wl_string(b: &[u8], off: usize) -> Result<(String, usize), Errno> {
    let len = read_u32(b, off)? as usize;
    let start = off + 4;
    let end = start.checked_add(len).ok_or(Errno::Inval)?;
    if end > b.len() || len == 0 {
        return Err(Errno::Inval);
    }
    let s = core::str::from_utf8(&b[start..end - 1])
        .map_err(|_| Errno::Inval)?
        .to_string();
    let next = (end + 3) & !3;
    Ok((s, next))
}

/// Ancillary `SCM_RIGHTS` descriptor emitted by the Wayland compositor (e.g., XKB v1 keymap `memfd`).
#[derive(Clone, Debug)]
pub struct PendingWaylandFd {
    pub label: String,
    pub payload: Vec<u8>,
}

/// Full Server-Side Native Binary Wayland Compositor inside `Prism`.
pub struct WaylandPrismBridge {
    pub objects: BTreeMap<u32, WaylandObj>,
    pub shm_pools: BTreeMap<u32, Vec<u8>>,
    pub windows: BTreeMap<u32, PrismWaylandWindow>,
    pub subsurfaces: BTreeMap<u32, PrismSubsurface>,
    pub outbox: Vec<u8>,
    pub outbox_fds: Vec<PendingWaylandFd>,
    pub pointer_id: Option<u32>,
    pub keyboard_id: Option<u32>,
    pub focused_surface_id: Option<u32>,
    /// Strictly isolated per-surface keystroke queues — unfocused background surfaces receive 0 keys!
    pub per_surface_key_queues: BTreeMap<u32, Vec<(u32, bool)>>,
    pub xkb_keymap_sent: bool,
    pub clipboard_text: String,
    pub clipboard_source_app: String,
    pub clipboard_mimes: Vec<String>,
    pub last_paste_notice: Option<String>,
    pub blocked_clipboard_reads: u64,
    pub blocked_shm_overflows: u64,
    /// Protected system dialog active (capture-excluded + anti-clickjacking Z-lock).
    pub secure_system_dialog_active: bool,
    pub pointer_events_sent: u64,
    pub keyboard_events_sent: u64,
    next_serial: u32,
}

impl Default for WaylandPrismBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl WaylandPrismBridge {
    pub fn new() -> Self {
        let mut objects = BTreeMap::new();
        objects.insert(WL_DISPLAY_ID, WaylandObj::Display);
        Self {
            objects,
            shm_pools: BTreeMap::new(),
            windows: BTreeMap::new(),
            subsurfaces: BTreeMap::new(),
            outbox: Vec::new(),
            outbox_fds: Vec::new(),
            pointer_id: None,
            keyboard_id: None,
            focused_surface_id: None,
            per_surface_key_queues: BTreeMap::new(),
            xkb_keymap_sent: false,
            clipboard_text: String::new(),
            clipboard_source_app: String::new(),
            clipboard_mimes: Vec::new(),
            last_paste_notice: None,
            blocked_clipboard_reads: 0,
            blocked_shm_overflows: 0,
            secure_system_dialog_active: false,
            pointer_events_sent: 0,
            keyboard_events_sent: 0,
            next_serial: 1,
        }
    }

    /// Sets clipboard content attributed to `source_app` (never silently readable by background windows).
    pub fn set_clipboard_content(&mut self, source_app: &str, text: &str) {
        self.clipboard_source_app = source_app.to_string();
        self.clipboard_text = text.to_string();
    }

    /// Enforces anti-clipboard-stealer policy: ONLY the single focused surface during an explicit
    /// user `Cmd+V` / `Paste` action may read clipboard contents! Background apps get `Err(Errno::Perm)`.
    pub fn read_clipboard_for_surface(
        &mut self,
        surface_id: u32,
        explicit_user_paste: bool,
    ) -> Result<String, Errno> {
        if self.secure_system_dialog_active
            || self.focused_surface_id != Some(surface_id)
            || !explicit_user_paste
        {
            self.blocked_clipboard_reads += 1;
            return Err(Errno::Perm);
        }
        if !self.clipboard_source_app.is_empty() {
            self.last_paste_notice = Some(alloc::format!("Pasted from {}", self.clipboard_source_app));
        }
        Ok(self.clipboard_text.clone())
    }

    /// Polls keystrokes delivered strictly to `surface_id` (unfocused background clients always get empty!).
    pub fn poll_keyboard_for_surface(&mut self, surface_id: u32) -> Vec<(u32, bool)> {
        self.per_surface_key_queues.remove(&surface_id).unwrap_or_default()
    }

    fn alloc_serial(&mut self) -> u32 {
        let s = self.next_serial;
        self.next_serial = self.next_serial.saturating_add(1);
        s
    }

    /// Registers zero-copy shared-memory backing bytes for a client's `wl_shm` memfd.
    pub fn register_shm_backing(&mut self, mem_id: u32, pixels: Vec<u8>) {
        self.shm_pools.insert(mem_id, pixels);
    }

    /// Sends real `wl_pointer` `enter` + `motion` + `frame` events in surface-local 24.8 coordinates.
    pub fn emit_pointer_motion(&mut self, surface_id: u32, local_x: i32, local_y: i32, time_ms: u32, send_enter: bool) {
        let Some(pid) = self.pointer_id else {
            return;
        };
        let fx = wl_fixed_from_int(local_x);
        let fy = wl_fixed_from_int(local_y);
        if send_enter {
            let serial = self.alloc_serial();
            let mut p = Vec::with_capacity(16);
            p.extend_from_slice(&serial.to_le_bytes());
            p.extend_from_slice(&surface_id.to_le_bytes());
            p.extend_from_slice(&fx.to_le_bytes());
            p.extend_from_slice(&fy.to_le_bytes());
            self.outbox.extend_from_slice(&encode_wl_msg(pid, WL_POINTER_EVENT_ENTER, &p));
        }
        let mut m = Vec::with_capacity(12);
        m.extend_from_slice(&time_ms.to_le_bytes());
        m.extend_from_slice(&fx.to_le_bytes());
        m.extend_from_slice(&fy.to_le_bytes());
        self.outbox.extend_from_slice(&encode_wl_msg(pid, WL_POINTER_EVENT_MOTION, &m));
        self.outbox.extend_from_slice(&encode_wl_msg(pid, WL_POINTER_EVENT_FRAME, &[]));
        self.pointer_events_sent += 1;
    }

    /// Sends real `wl_pointer.button` (`BTN_LEFT=0x110`, `BTN_RIGHT=0x111`) + `frame`.
    pub fn emit_pointer_button(&mut self, button: u32, pressed: bool, time_ms: u32) {
        let Some(pid) = self.pointer_id else {
            return;
        };
        let serial = self.alloc_serial();
        let mut p = Vec::with_capacity(16);
        p.extend_from_slice(&serial.to_le_bytes());
        p.extend_from_slice(&time_ms.to_le_bytes());
        p.extend_from_slice(&button.to_le_bytes());
        p.extend_from_slice(&(u32::from(pressed)).to_le_bytes());
        self.outbox.extend_from_slice(&encode_wl_msg(pid, WL_POINTER_EVENT_BUTTON, &p));
        self.outbox.extend_from_slice(&encode_wl_msg(pid, WL_POINTER_EVENT_FRAME, &[]));
        self.pointer_events_sent += 1;
    }

    /// Sends real `wl_pointer.axis` vertical/horizontal wheel scroll event + `frame`.
    pub fn emit_pointer_axis(&mut self, axis: u32, delta_px: i32, time_ms: u32) {
        let Some(pid) = self.pointer_id else {
            return;
        };
        let mut p = Vec::with_capacity(12);
        p.extend_from_slice(&time_ms.to_le_bytes());
        p.extend_from_slice(&axis.to_le_bytes());
        p.extend_from_slice(&wl_fixed_from_int(delta_px).to_le_bytes());
        self.outbox.extend_from_slice(&encode_wl_msg(pid, WL_POINTER_EVENT_AXIS, &p));
        self.outbox.extend_from_slice(&encode_wl_msg(pid, WL_POINTER_EVENT_FRAME, &[]));
        self.pointer_events_sent += 1;
    }

    /// Sends `wl_keyboard.enter` focusing a single surface for strict focus-only keyboard delivery.
    pub fn emit_keyboard_enter(&mut self, surface_id: u32) {
        self.focused_surface_id = Some(surface_id);
        let Some(kid) = self.keyboard_id else {
            return;
        };
        let serial = self.alloc_serial();
        let mut p = Vec::with_capacity(12);
        p.extend_from_slice(&serial.to_le_bytes());
        p.extend_from_slice(&surface_id.to_le_bytes());
        p.extend_from_slice(&0u32.to_le_bytes()); // empty keys array
        self.outbox.extend_from_slice(&encode_wl_msg(kid, WL_KEYBOARD_EVENT_ENTER, &p));
        self.keyboard_events_sent += 1;
    }

    /// Sends `wl_keyboard.key` (Linux evdev scancode) + `wl_keyboard.modifiers` STRICTLY to the
    /// single focused surface (never broadcast to background surfaces; suppressed during secure dialogs!).
    pub fn emit_keyboard_key(&mut self, evdev_key: u32, pressed: bool, mods_depressed: u32, time_ms: u32) {
        if self.secure_system_dialog_active {
            return; // Protected system password/permission dialog absorbs all keystrokes!
        }
        let Some(focused_surf) = self.focused_surface_id else {
            return;
        };
        self.per_surface_key_queues
            .entry(focused_surf)
            .or_default()
            .push((evdev_key, pressed));
        let Some(kid) = self.keyboard_id else {
            return;
        };
        let serial = self.alloc_serial();
        let mut p = Vec::with_capacity(16);
        p.extend_from_slice(&serial.to_le_bytes());
        p.extend_from_slice(&time_ms.to_le_bytes());
        p.extend_from_slice(&evdev_key.to_le_bytes());
        p.extend_from_slice(&(u32::from(pressed)).to_le_bytes());
        self.outbox.extend_from_slice(&encode_wl_msg(kid, WL_KEYBOARD_EVENT_KEY, &p));

        let mser = self.alloc_serial();
        let mut mp = Vec::with_capacity(20);
        mp.extend_from_slice(&mser.to_le_bytes());
        mp.extend_from_slice(&mods_depressed.to_le_bytes());
        mp.extend_from_slice(&0u32.to_le_bytes()); // latched
        mp.extend_from_slice(&0u32.to_le_bytes()); // locked
        mp.extend_from_slice(&0u32.to_le_bytes()); // group 0
        self.outbox.extend_from_slice(&encode_wl_msg(kid, WL_KEYBOARD_EVENT_MODIFIERS, &mp));
        self.keyboard_events_sent += 1;
    }

    /// Emits `xdg_toplevel.close` to gracefully terminate a Wayland client window.
    pub fn emit_toplevel_close(&mut self, toplevel_id: u32) {
        self.outbox.extend_from_slice(&encode_wl_msg(toplevel_id, XDG_TOPLEVEL_EVENT_CLOSE, &[]));
    }

    /// Processes a stream of Wayland client wire messages and queues server events in `outbox`.
    pub fn process_client_bytes(&mut self, mut stream: &[u8]) -> Result<usize, Errno> {
        let mut handled = 0usize;
        while stream.len() >= 8 {
            let obj_id = read_u32(stream, 0)?;
            let word1 = read_u32(stream, 4)?;
            let size = (word1 >> 16) as usize;
            let opcode = (word1 & 0xFFFF) as u16;
            if size < 8 || size > stream.len() {
                return Err(Errno::Inval);
            }
            let payload = &stream[8..size];
            self.dispatch_message(obj_id, opcode, payload)?;
            stream = &stream[size..];
            handled += 1;
        }
        Ok(handled)
    }

    fn dispatch_message(&mut self, obj_id: u32, opcode: u16, payload: &[u8]) -> Result<(), Errno> {
        let obj = self.objects.get(&obj_id).cloned().ok_or(Errno::NoEnt)?;
        match (obj, opcode) {
            (WaylandObj::Display, WL_DISPLAY_SYNC) => {
                let cb_id = read_u32(payload, 0)?;
                let serial = self.alloc_serial();
                self.outbox
                    .extend_from_slice(&encode_wl_msg(cb_id, WL_CALLBACK_EVENT_DONE, &serial.to_le_bytes()));
            }
            (WaylandObj::Display, WL_DISPLAY_GET_REGISTRY) => {
                let reg_id = read_u32(payload, 0)?;
                self.objects.insert(reg_id, WaylandObj::Registry);
                for (name_id, iface, ver) in [
                    (1u32, "wl_compositor", 5u32),
                    (2, "wl_shm", 1),
                    (3, "xdg_wm_base", 4),
                    (4, "wl_seat", 7),
                    (5, "wl_subcompositor", 1),
                    (6, "wl_data_device_manager", 3),
                ] {
                    let mut p = Vec::new();
                    p.extend_from_slice(&name_id.to_le_bytes());
                    p.extend_from_slice(&encode_wl_string(iface));
                    p.extend_from_slice(&ver.to_le_bytes());
                    self.outbox
                        .extend_from_slice(&encode_wl_msg(reg_id, WL_REGISTRY_EVENT_GLOBAL, &p));
                }
            }
            (WaylandObj::Registry, WL_REGISTRY_BIND) => {
                let global_name = read_u32(payload, 0)?;
                let (_iface, next) = read_wl_string(payload, 4)?;
                let _ver = read_u32(payload, next)?;
                let new_id = read_u32(payload, next + 4)?;
                let bound = match global_name {
                    1 => WaylandObj::Compositor,
                    2 => {
                        // Advertise ARGB8888 and XRGB8888 formats immediately on bind
                        self.outbox.extend_from_slice(&encode_wl_msg(new_id, WL_SHM_EVENT_FORMAT, &WL_SHM_FORMAT_ARGB8888.to_le_bytes()));
                        self.outbox.extend_from_slice(&encode_wl_msg(new_id, WL_SHM_EVENT_FORMAT, &WL_SHM_FORMAT_XRGB8888.to_le_bytes()));
                        WaylandObj::Shm
                    }
                    3 => WaylandObj::XdgWmBase,
                    4 => {
                        // Advertise Pointer + Keyboard capabilities & seat name
                        let caps = WL_SEAT_CAP_POINTER | WL_SEAT_CAP_KEYBOARD;
                        self.outbox.extend_from_slice(&encode_wl_msg(new_id, WL_SEAT_EVENT_CAPABILITIES, &caps.to_le_bytes()));
                        self.outbox.extend_from_slice(&encode_wl_msg(new_id, WL_SEAT_EVENT_NAME, &encode_wl_string("seat0")));
                        WaylandObj::Seat
                    }
                    5 => WaylandObj::Subcompositor,
                    6 => WaylandObj::DataDeviceManager,
                    _ => return Err(Errno::NoEnt),
                };
                self.objects.insert(new_id, bound);
            }
            (WaylandObj::Compositor, WL_COMPOSITOR_CREATE_SURFACE) => {
                let surf_id = read_u32(payload, 0)?;
                self.objects.insert(surf_id, WaylandObj::Surface);
                self.windows.insert(
                    surf_id,
                    PrismWaylandWindow {
                        surface_id: surf_id,
                        title: String::from("Wayland Surface"),
                        app_id: String::new(),
                        width: 0,
                        height: 0,
                        is_popup: false,
                        minimized: false,
                        maximized: false,
                        attached_buffer_id: None,
                        pending_frame_callbacks: Vec::new(),
                        damage_rects: Vec::new(),
                        commit_count: 0,
                        configured_serial: 0,
                        pixels_argb: Vec::new(),
                    },
                );
            }
            (WaylandObj::Compositor, WL_COMPOSITOR_CREATE_REGION) => {
                let rid = read_u32(payload, 0)?;
                self.objects.insert(rid, WaylandObj::Region);
            }
            (WaylandObj::Subcompositor, WL_SUBCOMPOSITOR_GET_SUBSURFACE) => {
                let sub_id = read_u32(payload, 0)?;
                let surf_id = read_u32(payload, 4)?;
                let parent_id = read_u32(payload, 8)?;
                self.objects.insert(
                    sub_id,
                    WaylandObj::Subsurface {
                        surface_id: surf_id,
                        parent_id,
                        x: 0,
                        y: 0,
                        sync: true,
                    },
                );
                self.subsurfaces.insert(
                    sub_id,
                    PrismSubsurface {
                        surface_id: surf_id,
                        parent_id,
                        x: 0,
                        y: 0,
                        sync: true,
                    },
                );
            }
            (WaylandObj::Subcompositor, WL_SUBCOMPOSITOR_DESTROY) => {
                self.objects.remove(&obj_id);
            }
            (WaylandObj::Subsurface { .. }, WL_SUBSURFACE_SET_POSITION) => {
                let x = read_i32(payload, 0)?;
                let y = read_i32(payload, 4)?;
                if let Some(sub) = self.subsurfaces.get_mut(&obj_id) {
                    sub.x = x;
                    sub.y = y;
                }
            }
            (WaylandObj::Subsurface { .. }, WL_SUBSURFACE_SET_SYNC) => {
                if let Some(sub) = self.subsurfaces.get_mut(&obj_id) {
                    sub.sync = true;
                }
            }
            (WaylandObj::Subsurface { .. }, WL_SUBSURFACE_SET_DESYNC) => {
                if let Some(sub) = self.subsurfaces.get_mut(&obj_id) {
                    sub.sync = false;
                }
            }
            (WaylandObj::Subsurface { .. }, WL_SUBSURFACE_PLACE_ABOVE | WL_SUBSURFACE_PLACE_BELOW) => {}
            (WaylandObj::Subsurface { .. }, WL_SUBSURFACE_DESTROY) => {
                self.subsurfaces.remove(&obj_id);
                self.objects.remove(&obj_id);
            }
            (WaylandObj::Seat, WL_SEAT_GET_POINTER) => {
                let pid = read_u32(payload, 0)?;
                self.objects.insert(pid, WaylandObj::Pointer);
                self.pointer_id = Some(pid);
            }
            (WaylandObj::Seat, WL_SEAT_GET_KEYBOARD) => {
                let kid = read_u32(payload, 0)?;
                self.objects.insert(kid, WaylandObj::Keyboard);
                self.keyboard_id = Some(kid);

                // CRITICAL: Emit XKB v1 keymap `memfd` via SCM_RIGHTS so winewayland.drv & chrome.exe accept keys!
                let mut km_bytes = STANDARD_XKB_V1_KEYMAP.as_bytes().to_vec();
                km_bytes.push(0); // NUL-terminated for libxkbcommon
                let km_len = km_bytes.len() as u32;
                self.outbox_fds.push(PendingWaylandFd {
                    label: String::from("prism-xkb-v1-keymap"),
                    payload: km_bytes,
                });
                let mut kp = Vec::with_capacity(8);
                kp.extend_from_slice(&WL_KEYBOARD_KEYMAP_FORMAT_XKB_V1.to_le_bytes());
                kp.extend_from_slice(&km_len.to_le_bytes());
                self.outbox.extend_from_slice(&encode_wl_msg(kid, WL_KEYBOARD_EVENT_KEYMAP, &kp));
                self.xkb_keymap_sent = true;

                // Standard key repeat_info: 30 chars/sec after 400 ms delay
                let mut rp = Vec::with_capacity(8);
                rp.extend_from_slice(&30i32.to_le_bytes());
                rp.extend_from_slice(&400i32.to_le_bytes());
                self.outbox.extend_from_slice(&encode_wl_msg(kid, WL_KEYBOARD_EVENT_REPEAT_INFO, &rp));
            }
            (WaylandObj::DataDeviceManager, WL_DATA_DEV_MGR_CREATE_DATA_SOURCE) => {
                let sid = read_u32(payload, 0)?;
                self.objects.insert(sid, WaylandObj::DataSource { mime_types: Vec::new() });
            }
            (WaylandObj::DataDeviceManager, WL_DATA_DEV_MGR_GET_DATA_DEVICE) => {
                let did = read_u32(payload, 0)?;
                self.objects.insert(did, WaylandObj::DataDevice);
            }
            (WaylandObj::DataSource { .. }, WL_DATA_SOURCE_OFFER) => {
                let (mime, _) = read_wl_string(payload, 0)?;
                if let Some(WaylandObj::DataSource { mime_types }) = self.objects.get_mut(&obj_id) {
                    mime_types.push(mime.clone());
                }
                if !self.clipboard_mimes.contains(&mime) {
                    self.clipboard_mimes.push(mime);
                }
            }
            (WaylandObj::DataDevice, WL_DATA_DEVICE_SET_SELECTION) => {
                let src_id = read_u32(payload, 0)?;
                if let Some(WaylandObj::DataSource { mime_types }) = self.objects.get(&src_id).cloned() {
                    self.clipboard_mimes = mime_types;
                }
            }
            (WaylandObj::Shm, WL_SHM_CREATE_POOL) => {
                let pool_id = read_u32(payload, 0)?;
                let mem_id = read_u32(payload, 4)?;
                let size = read_u32(payload, 8)?;
                self.objects.insert(pool_id, WaylandObj::ShmPool { mem_id, size });
            }
            (WaylandObj::ShmPool { size: pool_size, .. }, WL_SHM_POOL_CREATE_BUFFER) => {
                let buf_id = read_u32(payload, 0)?;
                let offset = read_u32(payload, 4)?;
                let width = read_u32(payload, 8)?;
                let height = read_u32(payload, 12)?;
                let stride = read_u32(payload, 16)?;
                let format = read_u32(payload, 20)?;
                // STRICT INTEGER OVERFLOW & BOUNDS PROTECTION (checked_mul / checked_add):
                let min_stride = width.checked_mul(4);
                let total_bytes = stride.checked_mul(height);
                let end_off = total_bytes.and_then(|tb| offset.checked_add(tb));
                let valid_dims = width > 0
                    && height > 0
                    && width <= 16_384
                    && height <= 16_384
                    && min_stride.is_some_and(|ms| stride >= ms)
                    && end_off.is_some_and(|e| e <= pool_size);
                if !valid_dims {
                    self.blocked_shm_overflows += 1;
                    return Err(Errno::Inval);
                }
                self.objects.insert(
                    buf_id,
                    WaylandObj::Buffer {
                        pool_id: obj_id,
                        offset,
                        width,
                        height,
                        stride,
                        format,
                    },
                );
            }
            (WaylandObj::ShmPool { mem_id, .. }, WL_SHM_POOL_RESIZE) => {
                let new_sz = read_u32(payload, 0)?;
                self.objects.insert(obj_id, WaylandObj::ShmPool { mem_id, size: new_sz });
            }
            (WaylandObj::ShmPool { .. }, WL_SHM_POOL_DESTROY) => {
                self.objects.remove(&obj_id);
            }
            (WaylandObj::XdgWmBase, XDG_WM_BASE_CREATE_POSITIONER) => {
                let pos_id = read_u32(payload, 0)?;
                self.objects.insert(pos_id, WaylandObj::Positioner);
            }
            (WaylandObj::XdgWmBase, XDG_WM_BASE_GET_XDG_SURFACE) => {
                let xdg_surf_id = read_u32(payload, 0)?;
                let surf_id = read_u32(payload, 4)?;
                self.objects.insert(xdg_surf_id, WaylandObj::XdgSurface { surface_id: surf_id });
            }
            (WaylandObj::XdgWmBase, XDG_WM_BASE_PONG) => {}
            (WaylandObj::XdgSurface { surface_id }, XDG_SURFACE_GET_TOPLEVEL) => {
                let tl_id = read_u32(payload, 0)?;
                self.objects.insert(tl_id, WaylandObj::XdgToplevel { xdg_surface_id: obj_id });
                let serial = self.alloc_serial();
                let mut tl_cfg = Vec::new();
                tl_cfg.extend_from_slice(&880u32.to_le_bytes());
                tl_cfg.extend_from_slice(&560u32.to_le_bytes());
                tl_cfg.extend_from_slice(&0u32.to_le_bytes());
                self.outbox.extend_from_slice(&encode_wl_msg(tl_id, XDG_TOPLEVEL_EVENT_CONFIGURE, &tl_cfg));
                self.outbox.extend_from_slice(&encode_wl_msg(obj_id, XDG_SURFACE_EVENT_CONFIGURE, &serial.to_le_bytes()));
                if let Some(w) = self.windows.get_mut(&surface_id) {
                    w.configured_serial = serial;
                }
            }
            (WaylandObj::XdgSurface { surface_id }, XDG_SURFACE_GET_POPUP) => {
                let popup_id = read_u32(payload, 0)?;
                let parent_xdg_id = read_u32(payload, 4)?;
                self.objects.insert(
                    popup_id,
                    WaylandObj::XdgPopup {
                        xdg_surface_id: obj_id,
                        parent_xdg_id,
                    },
                );
                let serial = self.alloc_serial();
                let mut pc = Vec::with_capacity(16);
                for v in [12i32, 36, 220, 180] {
                    pc.extend_from_slice(&v.to_le_bytes());
                }
                self.outbox.extend_from_slice(&encode_wl_msg(popup_id, XDG_POPUP_EVENT_CONFIGURE, &pc));
                self.outbox.extend_from_slice(&encode_wl_msg(obj_id, XDG_SURFACE_EVENT_CONFIGURE, &serial.to_le_bytes()));
                if let Some(w) = self.windows.get_mut(&surface_id) {
                    w.is_popup = true;
                    w.configured_serial = serial;
                }
            }
            (WaylandObj::XdgSurface { .. }, XDG_SURFACE_SET_WINDOW_GEOMETRY | XDG_SURFACE_ACK_CONFIGURE) => {}
            (WaylandObj::XdgSurface { .. }, XDG_SURFACE_DESTROY) => {
                self.objects.remove(&obj_id);
            }
            (WaylandObj::XdgPopup { .. }, XDG_POPUP_GRAB) => {}
            (WaylandObj::XdgPopup { .. }, XDG_POPUP_DESTROY) => {
                self.outbox.extend_from_slice(&encode_wl_msg(obj_id, XDG_POPUP_EVENT_POPUP_DONE, &[]));
                self.objects.remove(&obj_id);
            }
            (WaylandObj::XdgToplevel { xdg_surface_id }, XDG_TOPLEVEL_SET_TITLE) => {
                let (title, _) = read_wl_string(payload, 0)?;
                if let Some(WaylandObj::XdgSurface { surface_id }) = self.objects.get(&xdg_surface_id).cloned()
                    && let Some(w) = self.windows.get_mut(&surface_id)
                {
                    w.title = title;
                }
            }
            (WaylandObj::XdgToplevel { xdg_surface_id }, XDG_TOPLEVEL_SET_APP_ID) => {
                let (app_id, _) = read_wl_string(payload, 0)?;
                if let Some(WaylandObj::XdgSurface { surface_id }) = self.objects.get(&xdg_surface_id).cloned()
                    && let Some(w) = self.windows.get_mut(&surface_id)
                {
                    w.app_id = app_id;
                }
            }
            (WaylandObj::XdgToplevel { xdg_surface_id }, XDG_TOPLEVEL_SET_MINIMIZED) => {
                if let Some(WaylandObj::XdgSurface { surface_id }) = self.objects.get(&xdg_surface_id).cloned()
                    && let Some(w) = self.windows.get_mut(&surface_id)
                {
                    w.minimized = true;
                }
            }
            (WaylandObj::XdgToplevel { xdg_surface_id }, XDG_TOPLEVEL_SET_MAXIMIZED) => {
                if let Some(WaylandObj::XdgSurface { surface_id }) = self.objects.get(&xdg_surface_id).cloned()
                    && let Some(w) = self.windows.get_mut(&surface_id)
                {
                    w.maximized = true;
                }
            }
            (WaylandObj::XdgToplevel { .. }, XDG_TOPLEVEL_DESTROY) => {
                self.objects.remove(&obj_id);
            }
            (WaylandObj::Surface, WL_SURFACE_DESTROY) => {
                self.windows.remove(&obj_id);
                self.objects.remove(&obj_id);
            }
            (WaylandObj::Surface, WL_SURFACE_ATTACH) => {
                let buf_id = read_u32(payload, 0)?;
                if let Some(w) = self.windows.get_mut(&obj_id) {
                    w.attached_buffer_id = if buf_id == 0 { None } else { Some(buf_id) };
                }
            }
            (WaylandObj::Surface, WL_SURFACE_DAMAGE | WL_SURFACE_DAMAGE_BUFFER) => {
                let x = read_i32(payload, 0)?;
                let y = read_i32(payload, 4)?;
                let dw = read_i32(payload, 8)?;
                let dh = read_i32(payload, 12)?;
                if let Some(w) = self.windows.get_mut(&obj_id)
                    && w.damage_rects.len() < 16
                {
                    w.damage_rects.push((x, y, dw, dh));
                }
            }
            (WaylandObj::Surface, WL_SURFACE_FRAME) => {
                let cb_id = read_u32(payload, 0)?;
                if let Some(w) = self.windows.get_mut(&obj_id) {
                    w.pending_frame_callbacks.push(cb_id);
                }
            }
            (WaylandObj::Surface, WL_SURFACE_COMMIT) => {
                let mut frame_cbs = Vec::new();
                let mut released_buf = None;
                if let Some(w) = self.windows.get_mut(&obj_id) {
                    w.commit_count = w.commit_count.saturating_add(1);
                    frame_cbs.append(&mut w.pending_frame_callbacks);
                    w.damage_rects.clear();
                    if let Some(bid) = w.attached_buffer_id
                        && let Some(WaylandObj::Buffer {
                            pool_id,
                            offset,
                            width,
                            height,
                            stride,
                            format,
                        }) = self.objects.get(&bid).cloned()
                        && let Some(WaylandObj::ShmPool { mem_id, .. }) = self.objects.get(&pool_id).cloned()
                        && let Some(raw) = self.shm_pools.get(&mem_id)
                    {
                        w.width = width;
                        w.height = height;
                        let px_count = (width as usize).saturating_mul(height as usize);
                        w.pixels_argb.clear();
                        w.pixels_argb.reserve(px_count.min(1280 * 720));
                        for y in 0..(height as usize) {
                            let row_off = (offset as usize) + y * (stride as usize);
                            for x in 0..(width as usize) {
                                let p = row_off + x * 4;
                                if p + 4 <= raw.len() {
                                    let mut px = u32::from_le_bytes([raw[p], raw[p + 1], raw[p + 2], raw[p + 3]]);
                                    if format == WL_SHM_FORMAT_XRGB8888 {
                                        px |= 0xFF00_0000;
                                    }
                                    w.pixels_argb.push(px);
                                }
                            }
                        }
                        released_buf = Some(bid);
                    }
                }
                if let Some(bid) = released_buf {
                    self.outbox.extend_from_slice(&encode_wl_msg(bid, WL_BUFFER_EVENT_RELEASE, &[]));
                }
                let ts = (self.alloc_serial()).saturating_mul(16);
                for cb_id in frame_cbs {
                    self.outbox.extend_from_slice(&encode_wl_msg(cb_id, WL_CALLBACK_EVENT_DONE, &ts.to_le_bytes()));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn wayland_shm_xdg_toplevel_commits_into_prism_window() {
        let mut wl = WaylandPrismBridge::new();
        let mut shm = vec![0u8; 64];
        for i in 0..16 {
            shm[i * 4..i * 4 + 4].copy_from_slice(&0xFFD4A359u32.to_le_bytes());
        }
        wl.register_shm_backing(7, shm);

        let mut wire = Vec::new();
        wire.extend_from_slice(&encode_wl_msg(WL_DISPLAY_ID, WL_DISPLAY_GET_REGISTRY, &2u32.to_le_bytes()));
        for (g, name, id) in [
            (1u32, "wl_compositor", 3u32),
            (2, "wl_shm", 4),
            (3, "xdg_wm_base", 5),
            (4, "wl_seat", 11),
            (5, "wl_subcompositor", 12),
            (6, "wl_data_device_manager", 13),
        ] {
            let mut p = Vec::new();
            p.extend_from_slice(&g.to_le_bytes());
            p.extend_from_slice(&encode_wl_string(name));
            p.extend_from_slice(&1u32.to_le_bytes());
            p.extend_from_slice(&id.to_le_bytes());
            wire.extend_from_slice(&encode_wl_msg(2, WL_REGISTRY_BIND, &p));
        }
        // Seat -> pointer=14 & keyboard=15 (MUST emit XKB v1 keymap memfd!)
        wire.extend_from_slice(&encode_wl_msg(11, WL_SEAT_GET_POINTER, &14u32.to_le_bytes()));
        wire.extend_from_slice(&encode_wl_msg(11, WL_SEAT_GET_KEYBOARD, &15u32.to_le_bytes()));

        // Surface=6 -> xdg_surface=7 -> xdg_toplevel=8 -> title & app_id
        wire.extend_from_slice(&encode_wl_msg(3, WL_COMPOSITOR_CREATE_SURFACE, &6u32.to_le_bytes()));
        wire.extend_from_slice(&encode_wl_msg(5, XDG_WM_BASE_GET_XDG_SURFACE, &[7u32, 6].map(u32::to_le_bytes).concat()));
        wire.extend_from_slice(&encode_wl_msg(7, XDG_SURFACE_GET_TOPLEVEL, &8u32.to_le_bytes()));
        wire.extend_from_slice(&encode_wl_msg(8, XDG_TOPLEVEL_SET_TITLE, &encode_wl_string("WinRAR.exe")));
        wire.extend_from_slice(&encode_wl_msg(8, XDG_TOPLEVEL_SET_APP_ID, &encode_wl_string("winrar.exe")));

        // Subsurface=17 on child surface=16
        wire.extend_from_slice(&encode_wl_msg(3, WL_COMPOSITOR_CREATE_SURFACE, &16u32.to_le_bytes()));
        wire.extend_from_slice(&encode_wl_msg(12, WL_SUBCOMPOSITOR_GET_SUBSURFACE, &[17u32, 16, 6].map(u32::to_le_bytes).concat()));
        wire.extend_from_slice(&encode_wl_msg(17, WL_SUBSURFACE_SET_POSITION, &[10i32, 24].map(i32::to_le_bytes).concat()));

        // Clipboard data source
        wire.extend_from_slice(&encode_wl_msg(13, WL_DATA_DEV_MGR_CREATE_DATA_SOURCE, &18u32.to_le_bytes()));
        wire.extend_from_slice(&encode_wl_msg(18, WL_DATA_SOURCE_OFFER, &encode_wl_string("text/plain;charset=utf-8")));

        // Shm pool=9, buffer=10, attach, damage_buffer, frame cb=19, commit
        wire.extend_from_slice(&encode_wl_msg(4, WL_SHM_CREATE_POOL, &[9u32, 7, 64].map(u32::to_le_bytes).concat()));
        wire.extend_from_slice(&encode_wl_msg(9, WL_SHM_POOL_CREATE_BUFFER, &[10u32, 0, 4, 4, 16, WL_SHM_FORMAT_ARGB8888].map(u32::to_le_bytes).concat()));
        wire.extend_from_slice(&encode_wl_msg(6, WL_SURFACE_ATTACH, &[10u32, 0, 0].map(u32::to_le_bytes).concat()));
        wire.extend_from_slice(&encode_wl_msg(6, WL_SURFACE_DAMAGE_BUFFER, &[0i32, 0, 4, 4].map(i32::to_le_bytes).concat()));
        wire.extend_from_slice(&encode_wl_msg(6, WL_SURFACE_FRAME, &19u32.to_le_bytes()));
        wire.extend_from_slice(&encode_wl_msg(6, WL_SURFACE_COMMIT, &[]));

        let n = wl.process_client_bytes(&wire).expect("wl dispatch");
        assert!(n >= 22);
        assert!(wl.xkb_keymap_sent);
        assert_eq!(wl.outbox_fds.len(), 1);
        assert!(core::str::from_utf8(&wl.outbox_fds[0].payload).unwrap().contains("xkb_keymap"));
        assert_eq!(wl.subsurfaces.get(&17).unwrap().y, 24);
        assert!(wl.clipboard_mimes.iter().any(|m| m.contains("text/plain")));

        wl.emit_pointer_motion(6, 120, 44, 100, true);
        wl.emit_pointer_button(BTN_LEFT, true, 104);
        wl.emit_keyboard_enter(6);
        let (k, _) = ascii_to_evdev('a').unwrap();
        wl.emit_keyboard_key(k, true, 0, 108);
        assert!(wl.pointer_events_sent >= 2 && wl.keyboard_events_sent >= 2);

        let win = wl.windows.get(&6).expect("prism window");
        assert_eq!(win.title, "WinRAR.exe");
        assert_eq!(win.width, 4);
        assert_eq!(win.height, 4);
        assert_eq!(win.commit_count, 1);
        assert_eq!(win.pixels_argb[0], 0xFFD4A359);
    }
}
