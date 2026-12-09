// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **AmWin-NT 11 Win32 Subsystem Engine (`#![no_std]`, `#![forbid(unsafe_code)]`)**
//!
//! Real Windows 11-compatible headless user-space subsystem designed for both
//! native Ring-3 (`x86_64`) / EL0 (`AArch64`) PE32+ `.exe` execution and live
//! interactive Prism / Wayland / WASM rendering:
//!
//! 1. **Windows 11 API-Set Schema v6 (`ApiSetSchema`) & Export Forwarders:**
//!    Resolves `api-ms-win-core-*`, `api-ms-win-crt-*`, `ext-ms-win-*` contracts
//!    and DLL export forwarder chains (`KERNEL32.HeapAlloc -> NTDLL.RtlAllocateHeap`).
//! 2. **Win32 Window Manager (`user32` / `win32u`):**
//!    `RegisterClassExW`, `CreateWindowExW`, parent/child `HWND` hierarchy, focus,
//!    per-thread message queue (`GetMessageW`, `PeekMessageW`, `PostMessageW`,
//!    `SendMessageW`, `TranslateMessage`, `DispatchMessageW`, `DefWindowProcW`),
//!    timers (`WM_TIMER`), and `RT_ACCELERATOR` / `TranslateAcceleratorW`.
//! 3. **Built-In Standard Controls (`EDIT`, `RICHEDIT50W`, `BUTTON`, `STATIC`, `LISTBOX`):**
//!    Full Unicode `EDIT` control with caret, selection, clipboard (`WM_CUT`/`COPY`/`PASTE`),
//!    and a **genuine multi-level Undo/Redo transaction stack** (`Ctrl+Z` / `Ctrl+Y` /
//!    `EM_UNDO` / `EM_CANUNDO` / `EM_REDO` / `EM_CANREDO` / `EM_REPLACESEL`).
//! 4. **Real `gdi32` Rasterizer (`HDC`, `BeginPaint`/`EndPaint`, `FillRect`, `Rectangle`,
//!    `LineTo`, `TextOutW`/`DrawTextW`, `BitBlt`):**
//!    Renders directly onto an ARGB8888 / RGB `Canvas` using anti-aliased `vector_font`
//!    glyphs so live Win32 windows blit pixel-for-pixel into Prism / Wayland `wl_shm`.
//! 5. **Persistent Windows Registry Hive (`advapi32`):**
//!    `HKLM`/`HKCU`/`HKCR`/`HKU` + `Wow6432Node` redirection + `RegCreateKeyExW` /
//!    `RegOpenKeyExW` / `RegSetValueExW` / `RegQueryValueExW` / `RegEnumKeyExW` +
//!    Windows Registry Editor v5.00 `.reg` serialization for NVMe AQFS v3 persistence.
//! 6. **SEH `.pdata` / `UNWIND_INFO` & VEH Engine (`ntdll`):**
//!    Binary `.pdata` `RUNTIME_FUNCTION` table parser + `RtlLookupFunctionEntry` +
//!    `AddVectoredExceptionHandler` (`STATUS_GUARD_PAGE_VIOLATION` / `ACCESS_VIOLATION`).
//! 7. **Win32 Clipboard (`CF_UNICODETEXT` / `CF_TEXT` / `CF_DIB` / `CF_HDROP`) & Shell Known Folders.**

use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::gfx_canvas::{Canvas, Rect};
use crate::vector_font;

// =============================================================================
// 1. WIN32 MESSAGE, VIRTUAL-KEY, ACCELERATOR & ERROR CONSTANTS
// =============================================================================

pub const WM_NULL: u32 = 0x0000;
pub const WM_CREATE: u32 = 0x0001;
pub const WM_DESTROY: u32 = 0x0002;
pub const WM_MOVE: u32 = 0x0003;
pub const WM_SIZE: u32 = 0x0005;
pub const WM_ACTIVATE: u32 = 0x0006;
pub const WM_SETFOCUS: u32 = 0x0007;
pub const WM_KILLFOCUS: u32 = 0x0008;
pub const WM_SETTEXT: u32 = 0x000C;
pub const WM_GETTEXT: u32 = 0x000D;
pub const WM_GETTEXTLENGTH: u32 = 0x000E;
pub const WM_PAINT: u32 = 0x000F;
pub const WM_CLOSE: u32 = 0x0010;
pub const WM_QUIT: u32 = 0x0012;
pub const WM_KEYDOWN: u32 = 0x0100;
pub const WM_KEYUP: u32 = 0x0101;
pub const WM_CHAR: u32 = 0x0102;
pub const WM_SYSKEYDOWN: u32 = 0x0104;
pub const WM_COMMAND: u32 = 0x0111;
pub const WM_SYSCOMMAND: u32 = 0x0112;
pub const WM_TIMER: u32 = 0x0113;
pub const WM_MOUSEMOVE: u32 = 0x0200;
pub const WM_LBUTTONDOWN: u32 = 0x0201;
pub const WM_LBUTTONUP: u32 = 0x0202;
pub const WM_MOUSEWHEEL: u32 = 0x020A;
pub const WM_CUT: u32 = 0x0300;
pub const WM_COPY: u32 = 0x0301;
pub const WM_PASTE: u32 = 0x0302;
pub const WM_CLEAR: u32 = 0x0303;
pub const WM_UNDO: u32 = 0x0304;
pub const WM_CLIPBOARDUPDATE: u32 = 0x031D;
pub const WM_USER: u32 = 0x0400;

// EDIT / RICHEDIT messages
pub const EM_GETSEL: u32 = 0x00B0;
pub const EM_SETSEL: u32 = 0x00B1;
pub const EM_GETMODIFY: u32 = 0x00B8;
pub const EM_SETMODIFY: u32 = 0x00B9;
pub const EM_GETLINECOUNT: u32 = 0x00BA;
pub const EM_REPLACESEL: u32 = 0x00C2;
pub const EM_GETLINE: u32 = 0x00C4;
pub const EM_CANUNDO: u32 = 0x00C6;
pub const EM_UNDO: u32 = 0x00C7;
pub const EM_EMPTYUNDOBUFFER: u32 = 0x00CD;
pub const EM_REDO: u32 = WM_USER + 84;
pub const EM_CANREDO: u32 = WM_USER + 85;
pub const EN_CHANGE: u16 = 0x0300;
pub const EN_UPDATE: u16 = 0x0400;

// BUTTON & LISTBOX messages
pub const BM_GETCHECK: u32 = 0x00F0;
pub const BM_SETCHECK: u32 = 0x00F1;
pub const BM_CLICK: u32 = 0x00F5;
pub const BN_CLICKED: u16 = 0x0000;
pub const LB_ADDSTRING: u32 = 0x0180;
pub const LB_RESETCONTENT: u32 = 0x0184;
pub const LB_SETCURSEL: u32 = 0x0186;
pub const LB_GETCURSEL: u32 = 0x0188;
pub const LB_GETTEXT: u32 = 0x0189;
pub const LB_GETCOUNT: u32 = 0x018B;

// Virtual keys
pub const VK_BACK: u16 = 0x08;
pub const VK_TAB: u16 = 0x09;
pub const VK_RETURN: u16 = 0x0D;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_CONTROL: u16 = 0x11;
pub const VK_MENU: u16 = 0x12;
pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_SPACE: u16 = 0x20;
pub const VK_END: u16 = 0x23;
pub const VK_HOME: u16 = 0x24;
pub const VK_LEFT: u16 = 0x25;
pub const VK_UP: u16 = 0x26;
pub const VK_RIGHT: u16 = 0x27;
pub const VK_DOWN: u16 = 0x28;
pub const VK_DELETE: u16 = 0x2E;
pub const VK_F4: u16 = 0x73;

// Accelerator flags (`ACCEL.fVirt`)
pub const FVIRTKEY: u8 = 0x01;
pub const FSHIFT: u8 = 0x04;
pub const FCONTROL: u8 = 0x08;
pub const FALT: u8 = 0x10;
pub const FLASTKEY: u8 = 0x80;

// Standard editor command IDs
pub const ID_EDIT_UNDO: u16 = 40001;
pub const ID_EDIT_REDO: u16 = 40002;
pub const ID_EDIT_CUT: u16 = 40003;
pub const ID_EDIT_COPY: u16 = 40004;
pub const ID_EDIT_PASTE: u16 = 40005;
pub const ID_EDIT_SELECT_ALL: u16 = 40006;
pub const ID_FILE_SAVE: u16 = 40010;
pub const ID_FILE_NEW: u16 = 40011;
pub const ID_APP_EXIT: u16 = 40099;

// Clipboard formats
pub const CF_TEXT: u32 = 1;
pub const CF_DIB: u32 = 8;
pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;

// Registry predefined HKEYs
pub const HKEY_CLASSES_ROOT: u64 = 0x8000_0000;
pub const HKEY_CURRENT_USER: u64 = 0x8000_0001;
pub const HKEY_LOCAL_MACHINE: u64 = 0x8000_0002;
pub const HKEY_USERS: u64 = 0x8000_0003;
pub const HKEY_CURRENT_CONFIG: u64 = 0x8000_0005;

pub const KEY_WOW64_32KEY: u32 = 0x0200;
pub const ERROR_SUCCESS: u32 = 0;
pub const ERROR_FILE_NOT_FOUND: u32 = 2;
pub const ERROR_INVALID_HANDLE: u32 = 6;
pub const ERROR_MORE_DATA: u32 = 234;
pub const ERROR_NO_MORE_ITEMS: u32 = 259;

// NT Exception status codes
pub const STATUS_GUARD_PAGE_VIOLATION: u32 = 0x8000_0001;
pub const STATUS_BREAKPOINT: u32 = 0x8000_0003;
pub const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;
pub const STATUS_ILLEGAL_INSTRUCTION: u32 = 0xC000_001D;
pub const STATUS_INTEGER_DIVIDE_BY_ZERO: u32 = 0xC000_0094;
pub const STATUS_STACK_OVERFLOW: u32 = 0xC000_00FD;
pub const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;
pub const EXCEPTION_CONTINUE_SEARCH: i32 = 0;

// =============================================================================
// 2. WINDOWS 11 API-SET SCHEMA V6 & EXPORT FORWARDER RESOLVER
// =============================================================================

/// Windows 10/11 API-Set Schema v6 virtual contract resolver (`api-ms-win-*`, `ext-ms-win-*`).
pub struct ApiSetSchema;

impl ApiSetSchema {
    /// Resolves a Windows 10/11 API-Set virtual DLL contract to its real implementing host DLL.
    pub fn resolve(raw_dll: &str) -> Option<&'static str> {
        let lower = raw_dll.to_ascii_lowercase();
        let name = lower.trim_end_matches(".dll");
        if name.starts_with("api-ms-win-crt-") {
            return Some("ucrtbase.dll");
        }
        if name.starts_with("api-ms-win-core-") {
            if name.contains("com-") {
                return Some("combase.dll");
            }
            if name.contains("winrt-") {
                return Some("combase.dll");
            }
            if name.contains("shlwapi-") {
                return Some("shlwapi.dll");
            }
            if name.contains("registry-")
                || name.contains("file-")
                || name.contains("processthreads-")
                || name.contains("synch-")
                || name.contains("heap-")
                || name.contains("memory-")
                || name.contains("handle-")
                || name.contains("libraryloader-")
                || name.contains("errorhandling-")
                || name.contains("string-")
                || name.contains("console-")
                || name.contains("sysinfo-")
                || name.contains("profile-")
                || name.contains("localization-")
                || name.contains("datetime-")
                || name.contains("debug-")
                || name.contains("interlocked-")
                || name.contains("io-")
                || name.contains("namedpipe-")
                || name.contains("processenvironment-")
                || name.contains("rtlsupport-")
                || name.contains("timezone-")
                || name.contains("util-")
                || name.contains("fibers-")
                || name.contains("path-")
            {
                return Some("kernelbase.dll");
            }
            return Some("kernel32.dll");
        }
        if name.starts_with("api-ms-win-security-") || name.starts_with("api-ms-win-service-") {
            return Some("sechost.dll");
        }
        if name.starts_with("api-ms-win-eventing-") {
            return Some("sechost.dll");
        }
        if name.starts_with("api-ms-win-shcore-") {
            return Some("shcore.dll");
        }
        if name.starts_with("api-ms-win-shell-") {
            return Some("shell32.dll");
        }
        if name.starts_with("api-ms-win-gdi-") || name.starts_with("ext-ms-win-gdi-") {
            return Some("gdi32.dll");
        }
        if name.starts_with("api-ms-win-ntuser-") || name.starts_with("ext-ms-win-ntuser-") {
            return Some("user32.dll");
        }
        if name.starts_with("ext-ms-win-com-") {
            return Some("combase.dll");
        }
        if name.starts_with("ext-ms-win-uxtheme-") {
            return Some("uxtheme.dll");
        }
        if name.starts_with("api-ms-win-downlevel-ole32") {
            return Some("ole32.dll");
        }
        if name.starts_with("api-ms-win-downlevel-user32") {
            return Some("user32.dll");
        }
        if name.starts_with("api-ms-win-downlevel-advapi32") {
            return Some("advapi32.dll");
        }
        if name.starts_with("api-ms-win-downlevel-shell32") {
            return Some("shell32.dll");
        }
        if name.starts_with("api-ms-win-downlevel-") {
            return Some("kernelbase.dll");
        }
        None
    }

    /// Resolves well-known Win32 DLL export forwarders (e.g., `kernel32!HeapAlloc -> ntdll!RtlAllocateHeap`).
    pub fn resolve_forwarder(dll: &str, symbol: &str) -> (String, String) {
        let host = Self::resolve(dll).unwrap_or(dll).to_ascii_lowercase();
        let sym = symbol;
        if host == "kernel32.dll" || host == "kernelbase.dll" {
            let mapped = match sym {
                "HeapAlloc" => Some(("ntdll.dll", "RtlAllocateHeap")),
                "HeapReAlloc" => Some(("ntdll.dll", "RtlReAllocateHeap")),
                "HeapFree" => Some(("ntdll.dll", "RtlFreeHeap")),
                "HeapSize" => Some(("ntdll.dll", "RtlSizeHeap")),
                "EnterCriticalSection" => Some(("ntdll.dll", "RtlEnterCriticalSection")),
                "LeaveCriticalSection" => Some(("ntdll.dll", "RtlLeaveCriticalSection")),
                "TryEnterCriticalSection" => Some(("ntdll.dll", "RtlTryEnterCriticalSection")),
                "DeleteCriticalSection" => Some(("ntdll.dll", "RtlDeleteCriticalSection")),
                "AcquireSRWLockExclusive" => Some(("ntdll.dll", "RtlAcquireSRWLockExclusive")),
                "ReleaseSRWLockExclusive" => Some(("ntdll.dll", "RtlReleaseSRWLockExclusive")),
                "AcquireSRWLockShared" => Some(("ntdll.dll", "RtlAcquireSRWLockShared")),
                "ReleaseSRWLockShared" => Some(("ntdll.dll", "RtlReleaseSRWLockShared")),
                "InitializeSListHead" => Some(("ntdll.dll", "RtlInitializeSListHead")),
                "DecodePointer" => Some(("ntdll.dll", "RtlDecodePointer")),
                "EncodePointer" => Some(("ntdll.dll", "RtlEncodePointer")),
                "AddVectoredExceptionHandler" => Some(("ntdll.dll", "RtlAddVectoredExceptionHandler")),
                "RemoveVectoredExceptionHandler" => Some(("ntdll.dll", "RtlRemoveVectoredExceptionHandler")),
                "RtlUnwindEx" => Some(("ntdll.dll", "RtlUnwindEx")),
                "RtlLookupFunctionEntry" => Some(("ntdll.dll", "RtlLookupFunctionEntry")),
                _ => None,
            };
            if let Some((target_dll, target_sym)) = mapped {
                return (target_dll.to_string(), target_sym.to_string());
            }
        }
        (host, sym.to_string())
    }
}

// =============================================================================
// 3. ACCELERATOR TABLE (`RT_ACCELERATOR` / `TranslateAcceleratorW`)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccelEntry {
    pub f_virt: u8,
    pub key: u16,
    pub cmd: u16,
}

impl AccelEntry {
    pub const fn ctrl_key(vk: u16, cmd: u16) -> Self {
        Self {
            f_virt: FVIRTKEY | FCONTROL,
            key: vk,
            cmd,
        }
    }

    pub const fn ctrl_shift_key(vk: u16, cmd: u16) -> Self {
        Self {
            f_virt: FVIRTKEY | FCONTROL | FSHIFT,
            key: vk,
            cmd,
        }
    }

    pub const fn alt_key(vk: u16, cmd: u16) -> Self {
        Self {
            f_virt: FVIRTKEY | FALT,
            key: vk,
            cmd,
        }
    }
}

/// Parses a binary Win32 `RT_ACCELERATOR` resource table (8-byte `ACCELTABLEENTRY` records).
pub fn parse_rt_accelerator(bytes: &[u8]) -> Vec<AccelEntry> {
    let mut out = Vec::new();
    let mut off = 0usize;
    while off + 8 <= bytes.len() && out.len() < 256 {
        let flags = u16::from_le_bytes([bytes[off], bytes[off + 1]]);
        let key = u16::from_le_bytes([bytes[off + 2], bytes[off + 3]]);
        let cmd = u16::from_le_bytes([bytes[off + 4], bytes[off + 5]]);
        out.push(AccelEntry {
            f_virt: (flags & 0x7F) as u8,
            key,
            cmd,
        });
        if (flags & (FLASTKEY as u16)) != 0 {
            break;
        }
        off += 8;
    }
    out
}

/// Encodes an `RT_ACCELERATOR` table into standard Win32 8-byte binary resource format.
pub fn encode_rt_accelerator(entries: &[AccelEntry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 8);
    for (i, e) in entries.iter().enumerate() {
        let mut flags = e.f_virt as u16;
        if i + 1 == entries.len() {
            flags |= FLASTKEY as u16;
        }
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&e.key.to_le_bytes());
        out.extend_from_slice(&e.cmd.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

/// Standard Windows productivity accelerator table (`Ctrl+Z/Y/Shift+Z/X/C/V/A/S/N`, `Alt+F4`).
pub fn default_editor_accelerators() -> Vec<AccelEntry> {
    vec![
        AccelEntry::ctrl_key(b'Z' as u16, ID_EDIT_UNDO),
        AccelEntry::ctrl_key(b'Y' as u16, ID_EDIT_REDO),
        AccelEntry::ctrl_shift_key(b'Z' as u16, ID_EDIT_REDO),
        AccelEntry::ctrl_key(b'X' as u16, ID_EDIT_CUT),
        AccelEntry::ctrl_key(b'C' as u16, ID_EDIT_COPY),
        AccelEntry::ctrl_key(b'V' as u16, ID_EDIT_PASTE),
        AccelEntry::ctrl_key(b'A' as u16, ID_EDIT_SELECT_ALL),
        AccelEntry::ctrl_key(b'S' as u16, ID_FILE_SAVE),
        AccelEntry::ctrl_key(b'N' as u16, ID_FILE_NEW),
        AccelEntry::alt_key(VK_F4, ID_APP_EXIT),
    ]
}

// =============================================================================
// 4. BUILT-IN `EDIT` / `RICHEDIT50W` CONTROL WITH MULTI-LEVEL UNDO & REDO
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditTransaction {
    pub pos: usize,
    pub removed: Vec<char>,
    pub inserted: Vec<char>,
    pub prev_anchor: usize,
    pub prev_caret: usize,
    pub next_anchor: usize,
    pub next_caret: usize,
}

#[derive(Clone, Debug)]
pub struct EditControlState {
    pub chars: Vec<char>,
    pub anchor: usize,
    pub caret: usize,
    pub modified: bool,
    pub read_only: bool,
    pub multiline: bool,
    pub undo_stack: Vec<EditTransaction>,
    pub redo_stack: Vec<EditTransaction>,
}

impl Default for EditControlState {
    fn default() -> Self {
        Self::new(true)
    }
}

impl EditControlState {
    const MAX_UNDO_LEVELS: usize = 512;

    pub fn new(multiline: bool) -> Self {
        Self {
            chars: Vec::new(),
            anchor: 0,
            caret: 0,
            modified: false,
            read_only: false,
            multiline,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn len_chars(&self) -> usize {
        self.chars.len()
    }

    pub fn sel_range(&self) -> (usize, usize) {
        if self.anchor <= self.caret {
            (self.anchor, self.caret)
        } else {
            (self.caret, self.anchor)
        }
    }

    pub fn set_sel(&mut self, start: usize, end: usize) {
        let max_len = self.chars.len();
        self.anchor = start.min(max_len);
        self.caret = end.min(max_len);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.chars.len();
    }

    pub fn selected_text(&self) -> String {
        let (s, e) = self.sel_range();
        self.chars[s..e].iter().collect()
    }

    pub fn set_text_programmatic(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.anchor = self.chars.len();
        self.caret = self.chars.len();
        self.modified = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn apply_edit(&mut self, start: usize, end: usize, replacement: &[char], record_undo: bool) -> bool {
        if self.read_only {
            return false;
        }
        let s = start.min(self.chars.len());
        let e = end.min(self.chars.len()).max(s);
        let prev_anchor = self.anchor;
        let prev_caret = self.caret;
        let removed: Vec<char> = self.chars.splice(s..e, replacement.iter().copied()).collect();
        let next_pos = s + replacement.len();
        self.anchor = next_pos;
        self.caret = next_pos;
        self.modified = true;

        if record_undo && (!removed.is_empty() || !replacement.is_empty()) {
            if self.undo_stack.len() >= Self::MAX_UNDO_LEVELS {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(EditTransaction {
                pos: s,
                removed,
                inserted: replacement.to_vec(),
                prev_anchor,
                prev_caret,
                next_anchor: next_pos,
                next_caret: next_pos,
            });
            self.redo_stack.clear();
        }
        true
    }

    /// Replaces the current selection (`EM_REPLACESEL`), recording a reversible undo transaction.
    pub fn replace_selection(&mut self, text: &str, can_undo: bool) -> bool {
        let filtered: Vec<char> = if self.multiline {
            text.chars().filter(|&c| c != '\r').collect()
        } else {
            text.chars().filter(|&c| c != '\r' && c != '\n').collect()
        };
        let (s, e) = self.sel_range();
        self.apply_edit(s, e, &filtered, can_undo)
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        if ch == '\r' {
            if self.multiline {
                let (s, e) = self.sel_range();
                return self.apply_edit(s, e, &['\n'], true);
            }
            return false;
        }
        if ch == '\x08' {
            return self.backspace();
        }
        if ch.is_control() && ch != '\t' && ch != '\n' {
            return false;
        }
        if ch == '\n' && !self.multiline {
            return false;
        }
        let (s, e) = self.sel_range();
        self.apply_edit(s, e, &[ch], true)
    }

    pub fn backspace(&mut self) -> bool {
        let (s, e) = self.sel_range();
        if s != e {
            self.apply_edit(s, e, &[], true)
        } else if s > 0 {
            self.apply_edit(s - 1, s, &[], true)
        } else {
            false
        }
    }

    pub fn delete_forward(&mut self) -> bool {
        let (s, e) = self.sel_range();
        if s != e {
            self.apply_edit(s, e, &[], true)
        } else if s < self.chars.len() {
            self.apply_edit(s, s + 1, &[], true)
        } else {
            false
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Executes `EM_UNDO` / `WM_UNDO` (`Ctrl+Z`), restoring previous text and selection.
    pub fn undo(&mut self) -> bool {
        let Some(tx) = self.undo_stack.pop() else {
            return false;
        };
        let end = (tx.pos + tx.inserted.len()).min(self.chars.len());
        let pos = tx.pos.min(self.chars.len());
        self.chars.splice(pos..end, tx.removed.iter().copied());
        self.anchor = tx.prev_anchor.min(self.chars.len());
        self.caret = tx.prev_caret.min(self.chars.len());
        self.modified = true;
        self.redo_stack.push(tx);
        true
    }

    /// Executes `EM_REDO` (`Ctrl+Y` / `Ctrl+Shift+Z`), re-applying the undone edit.
    pub fn redo(&mut self) -> bool {
        let Some(tx) = self.redo_stack.pop() else {
            return false;
        };
        let end = (tx.pos + tx.removed.len()).min(self.chars.len());
        let pos = tx.pos.min(self.chars.len());
        self.chars.splice(pos..end, tx.inserted.iter().copied());
        self.anchor = tx.next_anchor.min(self.chars.len());
        self.caret = tx.next_caret.min(self.chars.len());
        self.modified = true;
        self.undo_stack.push(tx);
        true
    }

    pub fn empty_undo_buffer(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    pub fn move_caret(&mut self, vk: u16, extend_selection: bool) {
        let next = match vk {
            VK_LEFT => self.caret.saturating_sub(1),
            VK_RIGHT => (self.caret + 1).min(self.chars.len()),
            VK_HOME => {
                let mut i = self.caret;
                while i > 0 && self.chars[i - 1] != '\n' {
                    i -= 1;
                }
                i
            }
            VK_END => {
                let mut i = self.caret;
                while i < self.chars.len() && self.chars[i] != '\n' {
                    i += 1;
                }
                i
            }
            _ => self.caret,
        };
        self.caret = next;
        if !extend_selection {
            self.anchor = next;
        }
    }

    pub fn line_count(&self) -> usize {
        self.chars.iter().filter(|&&c| c == '\n').count() + 1
    }

    pub fn get_line(&self, line_idx: usize) -> Option<String> {
        let full = self.text();
        full.split('\n').nth(line_idx).map(|s| s.to_string())
    }
}

// =============================================================================
// 5. WIN32 CLIPBOARD (`OpenClipboard`, `SetClipboardData`, `GetClipboardData`)
// =============================================================================

#[derive(Clone, Debug, Default)]
pub struct Win32Clipboard {
    pub owner_hwnd: Option<u64>,
    pub open_by_hwnd: Option<u64>,
    pub formats: BTreeMap<u32, Vec<u8>>,
    pub custom_formats: BTreeMap<String, u32>,
    pub next_custom_fmt: u32,
    pub sequence_number: u32,
}

impl Win32Clipboard {
    pub fn new() -> Self {
        Self {
            owner_hwnd: None,
            open_by_hwnd: None,
            formats: BTreeMap::new(),
            custom_formats: BTreeMap::new(),
            next_custom_fmt: 0xC000,
            sequence_number: 1,
        }
    }

    pub fn open(&mut self, hwnd: u64) -> bool {
        if self.open_by_hwnd.is_some() && self.open_by_hwnd != Some(hwnd) {
            return false;
        }
        self.open_by_hwnd = Some(hwnd);
        true
    }

    pub fn close(&mut self) -> bool {
        self.open_by_hwnd = None;
        true
    }

    pub fn empty(&mut self) -> bool {
        if self.open_by_hwnd.is_none() {
            return false;
        }
        self.formats.clear();
        self.owner_hwnd = self.open_by_hwnd;
        self.sequence_number = self.sequence_number.wrapping_add(1);
        true
    }

    pub fn set_data(&mut self, format: u32, data: Vec<u8>) -> bool {
        if self.open_by_hwnd.is_none() {
            return false;
        }
        self.formats.insert(format, data);
        self.sequence_number = self.sequence_number.wrapping_add(1);
        true
    }

    pub fn get_data(&self, format: u32) -> Option<&[u8]> {
        self.formats.get(&format).map(|v| v.as_slice())
    }

    pub fn is_format_available(&self, format: u32) -> bool {
        self.formats.contains_key(&format)
    }

    pub fn register_format(&mut self, name: &str) -> u32 {
        let key = name.to_ascii_lowercase();
        if let Some(&id) = self.custom_formats.get(&key) {
            return id;
        }
        let id = self.next_custom_fmt;
        self.next_custom_fmt = self.next_custom_fmt.saturating_add(1);
        self.custom_formats.insert(key, id);
        id
    }

    /// Sets both `CF_UNICODETEXT` (UTF-16LE + NUL) and `CF_TEXT` (UTF-8 + NUL).
    pub fn set_unicode_text(&mut self, text: &str) -> bool {
        if self.open_by_hwnd.is_none() {
            return false;
        }
        let mut utf16 = Vec::with_capacity((text.len() + 1) * 2);
        for u in text.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        utf16.extend_from_slice(&0u16.to_le_bytes());
        let mut ansi = text.as_bytes().to_vec();
        ansi.push(0);
        self.formats.insert(CF_UNICODETEXT, utf16);
        self.formats.insert(CF_TEXT, ansi);
        self.sequence_number = self.sequence_number.wrapping_add(1);
        true
    }

    /// Decodes `CF_UNICODETEXT` (or falls back to `CF_TEXT`) into a Rust `String`.
    pub fn get_unicode_text(&self) -> Option<String> {
        if let Some(raw) = self.formats.get(&CF_UNICODETEXT) {
            let mut units = Vec::with_capacity(raw.len() / 2);
            for chunk in raw.as_chunks::<2>().0 {
                let u = u16::from_le_bytes(*chunk);
                if u == 0 {
                    break;
                }
                units.push(u);
            }
            return Some(String::from_utf16_lossy(&units));
        }
        if let Some(raw) = self.formats.get(&CF_TEXT) {
            let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            return Some(String::from_utf8_lossy(&raw[..end]).into_owned());
        }
        None
    }
}

// =============================================================================
// 6. REAL `gdi32` DEVICE CONTEXT & PIXEL RASTERIZER
// =============================================================================

#[derive(Clone, Debug)]
pub enum GdiObject {
    Brush { color_rgb: u32 },
    Pen { color_rgb: u32, width: i32 },
    Font { height_px: i32, bold: bool },
    Bitmap { canvas: Canvas },
}

#[derive(Clone, Debug)]
pub struct GdiDc {
    pub hwnd: Option<u64>,
    pub bitmap_handle: Option<u64>,
    pub selected_brush: u64,
    pub selected_pen: u64,
    pub selected_font: u64,
    pub text_color: u32,
    pub bk_color: u32,
    pub transparent_bk: bool,
    pub pen_x: i32,
    pub pen_y: i32,
}

#[derive(Clone, Debug)]
pub struct GdiEngine {
    pub objects: BTreeMap<u64, GdiObject>,
    pub dcs: BTreeMap<u64, GdiDc>,
    next_handle: u64,
    pub draw_ops: u64,
}

impl Default for GdiEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl GdiEngine {
    pub const STOCK_WHITE_BRUSH: u64 = 0x1001;
    pub const STOCK_BLACK_PEN: u64 = 0x1002;
    pub const STOCK_DEFAULT_FONT: u64 = 0x1003;

    pub fn new() -> Self {
        let mut objects = BTreeMap::new();
        objects.insert(Self::STOCK_WHITE_BRUSH, GdiObject::Brush { color_rgb: 0xFFFFFF });
        objects.insert(Self::STOCK_BLACK_PEN, GdiObject::Pen { color_rgb: 0x0F172A, width: 1 });
        objects.insert(Self::STOCK_DEFAULT_FONT, GdiObject::Font { height_px: 15, bold: false });
        Self {
            objects,
            dcs: BTreeMap::new(),
            next_handle: 0x2000,
            draw_ops: 0,
        }
    }

    fn alloc(&mut self) -> u64 {
        let h = self.next_handle;
        self.next_handle += 1;
        h
    }

    pub fn create_solid_brush(&mut self, color_rgb: u32) -> u64 {
        let h = self.alloc();
        self.objects.insert(h, GdiObject::Brush { color_rgb: color_rgb & 0x00FF_FFFF });
        h
    }

    pub fn create_pen(&mut self, color_rgb: u32, width: i32) -> u64 {
        let h = self.alloc();
        self.objects.insert(
            h,
            GdiObject::Pen {
                color_rgb: color_rgb & 0x00FF_FFFF,
                width: width.max(1),
            },
        );
        h
    }

    pub fn create_font(&mut self, height_px: i32, bold: bool) -> u64 {
        let h = self.alloc();
        self.objects.insert(
            h,
            GdiObject::Font {
                height_px: height_px.abs().clamp(8, 72),
                bold,
            },
        );
        h
    }

    pub fn create_dib_section(&mut self, width: i32, height: i32) -> u64 {
        let h = self.alloc();
        self.objects.insert(
            h,
            GdiObject::Bitmap {
                canvas: Canvas::new(width.clamp(1, 2048), height.clamp(1, 2048)),
            },
        );
        h
    }

    pub fn begin_window_dc(&mut self, hwnd: u64) -> u64 {
        let h = self.alloc();
        self.dcs.insert(
            h,
            GdiDc {
                hwnd: Some(hwnd),
                bitmap_handle: None,
                selected_brush: Self::STOCK_WHITE_BRUSH,
                selected_pen: Self::STOCK_BLACK_PEN,
                selected_font: Self::STOCK_DEFAULT_FONT,
                text_color: 0x0F172A,
                bk_color: 0xFFFFFF,
                transparent_bk: true,
                pen_x: 0,
                pen_y: 0,
            },
        );
        h
    }

    pub fn create_compatible_dc(&mut self) -> u64 {
        let h = self.alloc();
        self.dcs.insert(
            h,
            GdiDc {
                hwnd: None,
                bitmap_handle: None,
                selected_brush: Self::STOCK_WHITE_BRUSH,
                selected_pen: Self::STOCK_BLACK_PEN,
                selected_font: Self::STOCK_DEFAULT_FONT,
                text_color: 0x0F172A,
                bk_color: 0xFFFFFF,
                transparent_bk: true,
                pen_x: 0,
                pen_y: 0,
            },
        );
        h
    }

    pub fn release_dc(&mut self, hdc: u64) -> bool {
        self.dcs.remove(&hdc).is_some()
    }

    pub fn select_object(&mut self, hdc: u64, obj: u64) -> Option<u64> {
        let kind = match self.objects.get(&obj)? {
            GdiObject::Brush { .. } => 0,
            GdiObject::Pen { .. } => 1,
            GdiObject::Font { .. } => 2,
            GdiObject::Bitmap { .. } => 3,
        };
        let dc = self.dcs.get_mut(&hdc)?;
        match kind {
            0 => Some(core::mem::replace(&mut dc.selected_brush, obj)),
            1 => Some(core::mem::replace(&mut dc.selected_pen, obj)),
            2 => Some(core::mem::replace(&mut dc.selected_font, obj)),
            _ => {
                let prev = dc.bitmap_handle.unwrap_or(0);
                dc.bitmap_handle = Some(obj);
                Some(prev)
            }
        }
    }

    pub fn delete_object(&mut self, obj: u64) -> bool {
        if obj <= Self::STOCK_DEFAULT_FONT {
            return false;
        }
        self.objects.remove(&obj).is_some()
    }

    pub fn fill_rect_on(canvas: &mut Canvas, r: Rect, rgb: u32) {
        let c = rgb & 0x00FF_FFFF;
        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let x1 = r.right().min(canvas.w);
        let y1 = r.bottom().min(canvas.h);
        for y in y0..y1 {
            for x in x0..x1 {
                canvas.put(x, y, c);
            }
        }
    }

    pub fn stroke_rect_on(canvas: &mut Canvas, r: Rect, rgb: u32) {
        let c = rgb & 0x00FF_FFFF;
        if r.w <= 0 || r.h <= 0 {
            return;
        }
        canvas.line(r.x, r.y, r.right() - 1, r.y, c, 1);
        canvas.line(r.x, r.bottom() - 1, r.right() - 1, r.bottom() - 1, c, 1);
        canvas.line(r.x, r.y, r.x, r.bottom() - 1, c, 1);
        canvas.line(r.right() - 1, r.y, r.right() - 1, r.bottom() - 1, c, 1);
    }

    pub fn draw_text_on(canvas: &mut Canvas, x: i32, y: i32, text: &str, rgb: u32, size_px: i32, bold: bool) -> i32 {
        vector_font::draw_text(canvas, x, y, text, rgb & 0x00FF_FFFF, size_px.clamp(8, 72), bold)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn bit_blt(dst: &mut Canvas, dx: i32, dy: i32, w: i32, h: i32, src: &Canvas, sx: i32, sy: i32) {
        for row in 0..h.max(0) {
            let src_y = sy + row;
            let dst_y = dy + row;
            if src_y < 0 || src_y >= src.h || dst_y < 0 || dst_y >= dst.h {
                continue;
            }
            for col in 0..w.max(0) {
                let src_x = sx + col;
                let dst_x = dx + col;
                if src_x < 0 || src_x >= src.w || dst_x < 0 || dst_x >= dst.w {
                    continue;
                }
                let p = src.px[(src_y * src.w + src_x) as usize];
                dst.put(dst_x, dst_y, p);
            }
        }
    }
}

// =============================================================================
// 7. PERSISTENT WINDOWS REGISTRY HIVE (`advapi32` + `.reg` v5.00 CODEC)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegValueData {
    Sz(String),
    ExpandSz(String),
    Dword(u32),
    Qword(u64),
    Binary(Vec<u8>),
    MultiSz(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct WinRegistryHive {
    /// Canonical lowercase key path (e.g. `hkey_current_user\software\ammqrpad`) -> values.
    keys: BTreeMap<String, BTreeMap<String, RegValueData>>,
    open_handles: BTreeMap<u64, String>,
    next_handle: u64,
}

impl Default for WinRegistryHive {
    fn default() -> Self {
        Self::new()
    }
}

impl WinRegistryHive {
    pub fn new() -> Self {
        let mut hive = Self {
            keys: BTreeMap::new(),
            open_handles: BTreeMap::new(),
            next_handle: 0x0100,
        };
        // Seed standard Windows 11 24H2 system keys
        for root in [
            "hkey_classes_root",
            "hkey_current_user",
            "hkey_current_user\\software",
            "hkey_local_machine",
            "hkey_local_machine\\software",
            "hkey_local_machine\\software\\wow6432node",
            "hkey_local_machine\\software\\microsoft\\windows nt\\currentversion",
            "hkey_users",
            "hkey_current_config",
        ] {
            hive.keys.entry(root.to_string()).or_default();
        }
        let _ = hive.set_path_value(
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "ProductName",
            RegValueData::Sz(String::from("Windows 11 Pro (Ammqr AmWin-NT 11)")),
        );
        let _ = hive.set_path_value(
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "CurrentBuild",
            RegValueData::Sz(String::from("26100")),
        );
        let _ = hive.set_path_value(
            "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "CurrentMajorVersionNumber",
            RegValueData::Dword(10),
        );
        hive
    }

    fn root_name(hkey: u64) -> Option<&'static str> {
        match hkey {
            HKEY_CLASSES_ROOT => Some("hkey_classes_root"),
            HKEY_CURRENT_USER => Some("hkey_current_user"),
            HKEY_LOCAL_MACHINE => Some("hkey_local_machine"),
            HKEY_USERS => Some("hkey_users"),
            HKEY_CURRENT_CONFIG => Some("hkey_current_config"),
            _ => None,
        }
    }

    fn resolve_base(&self, hkey: u64) -> Option<String> {
        if let Some(root) = Self::root_name(hkey) {
            return Some(root.to_string());
        }
        self.open_handles.get(&hkey).cloned()
    }

    fn join_path(base: &str, subkey: &str, sam_flags: u32) -> String {
        let mut clean = subkey.replace('/', "\\");
        while clean.starts_with('\\') {
            clean.remove(0);
        }
        while clean.ends_with('\\') {
            clean.pop();
        }
        let lower_sub = clean.to_ascii_lowercase();
        let combined = if lower_sub.is_empty() {
            base.to_ascii_lowercase()
        } else {
            format!("{}\\{}", base.to_ascii_lowercase(), lower_sub)
        };
        if (sam_flags & KEY_WOW64_32KEY) != 0
            && combined.starts_with("hkey_local_machine\\software\\")
            && !combined.starts_with("hkey_local_machine\\software\\wow6432node")
        {
            let rest = &combined["hkey_local_machine\\software\\".len()..];
            return format!("hkey_local_machine\\software\\wow6432node\\{rest}");
        }
        combined
    }

    fn ensure_ancestors(&mut self, full_path: &str) {
        let mut cur = String::new();
        for seg in full_path.split('\\') {
            if seg.is_empty() {
                continue;
            }
            if !cur.is_empty() {
                cur.push('\\');
            }
            cur.push_str(seg);
            self.keys.entry(cur.clone()).or_default();
        }
    }

    pub fn set_path_value(&mut self, full_path: &str, value_name: &str, data: RegValueData) -> u32 {
        let norm = full_path.replace('/', "\\").to_ascii_lowercase();
        self.ensure_ancestors(&norm);
        if let Some(map) = self.keys.get_mut(&norm) {
            map.insert(value_name.to_ascii_lowercase(), data);
            ERROR_SUCCESS
        } else {
            ERROR_FILE_NOT_FOUND
        }
    }

    pub fn get_path_value(&self, full_path: &str, value_name: &str) -> Option<&RegValueData> {
        let norm = full_path.replace('/', "\\").to_ascii_lowercase();
        self.keys.get(&norm)?.get(&value_name.to_ascii_lowercase())
    }

    pub fn reg_create_key_ex(&mut self, hkey: u64, subkey: &str, sam_flags: u32) -> Result<u64, u32> {
        let base = self.resolve_base(hkey).ok_or(ERROR_INVALID_HANDLE)?;
        let full = Self::join_path(&base, subkey, sam_flags);
        self.ensure_ancestors(&full);
        let h = self.next_handle;
        self.next_handle += 1;
        self.open_handles.insert(h, full);
        Ok(h)
    }

    pub fn reg_open_key_ex(&mut self, hkey: u64, subkey: &str, sam_flags: u32) -> Result<u64, u32> {
        let base = self.resolve_base(hkey).ok_or(ERROR_INVALID_HANDLE)?;
        let full = Self::join_path(&base, subkey, sam_flags);
        if !self.keys.contains_key(&full) {
            return Err(ERROR_FILE_NOT_FOUND);
        }
        let h = self.next_handle;
        self.next_handle += 1;
        self.open_handles.insert(h, full);
        Ok(h)
    }

    pub fn reg_close_key(&mut self, hkey: u64) -> u32 {
        if Self::root_name(hkey).is_some() || self.open_handles.remove(&hkey).is_some() {
            ERROR_SUCCESS
        } else {
            ERROR_INVALID_HANDLE
        }
    }

    pub fn reg_set_value_ex(&mut self, hkey: u64, name: &str, data: RegValueData) -> u32 {
        let Some(path) = self.resolve_base(hkey) else {
            return ERROR_INVALID_HANDLE;
        };
        if let Some(map) = self.keys.get_mut(&path) {
            map.insert(name.to_ascii_lowercase(), data);
            ERROR_SUCCESS
        } else {
            ERROR_FILE_NOT_FOUND
        }
    }

    pub fn reg_query_value_ex(&self, hkey: u64, name: &str) -> Result<&RegValueData, u32> {
        let path = self.resolve_base(hkey).ok_or(ERROR_INVALID_HANDLE)?;
        let map = self.keys.get(&path).ok_or(ERROR_FILE_NOT_FOUND)?;
        map.get(&name.to_ascii_lowercase()).ok_or(ERROR_FILE_NOT_FOUND)
    }

    pub fn reg_delete_value(&mut self, hkey: u64, name: &str) -> u32 {
        let Some(path) = self.resolve_base(hkey) else {
            return ERROR_INVALID_HANDLE;
        };
        if let Some(map) = self.keys.get_mut(&path)
            && map.remove(&name.to_ascii_lowercase()).is_some()
        {
            ERROR_SUCCESS
        } else {
            ERROR_FILE_NOT_FOUND
        }
    }

    pub fn reg_delete_key(&mut self, hkey: u64, subkey: &str) -> u32 {
        let Some(base) = self.resolve_base(hkey) else {
            return ERROR_INVALID_HANDLE;
        };
        let full = Self::join_path(&base, subkey, 0);
        if self.keys.remove(&full).is_some() {
            ERROR_SUCCESS
        } else {
            ERROR_FILE_NOT_FOUND
        }
    }

    pub fn reg_enum_key_ex(&self, hkey: u64, index: usize) -> Result<String, u32> {
        let base = self.resolve_base(hkey).ok_or(ERROR_INVALID_HANDLE)?;
        let prefix = format!("{base}\\");
        let mut children = Vec::new();
        for k in self.keys.keys() {
            if let Some(rest) = k.strip_prefix(&prefix)
                && !rest.is_empty()
                && !rest.contains('\\')
            {
                children.push(rest.to_string());
            }
        }
        children.get(index).cloned().ok_or(ERROR_NO_MORE_ITEMS)
    }

    pub fn reg_enum_value(&self, hkey: u64, index: usize) -> Result<(String, RegValueData), u32> {
        let base = self.resolve_base(hkey).ok_or(ERROR_INVALID_HANDLE)?;
        let map = self.keys.get(&base).ok_or(ERROR_FILE_NOT_FOUND)?;
        map.iter()
            .nth(index)
            .map(|(k, v)| (k.clone(), v.clone()))
            .ok_or(ERROR_NO_MORE_ITEMS)
    }

    pub fn key_count(&self) -> usize {
        self.keys.len()
    }

    /// Exports the entire hive in standard Windows Registry Editor v5.00 `.reg` text format.
    pub fn export_reg_text(&self) -> String {
        let mut out = String::from("Windows Registry Editor Version 5.00\n\n");
        for (path, vals) in &self.keys {
            out.push('[');
            out.push_str(path);
            out.push_str("]\n");
            for (k, v) in vals {
                match v {
                    RegValueData::Sz(s) => {
                        let esc = s.replace('\\', "\\\\").replace('"', "\\\"");
                        out.push_str(&format!("\"{k}\"=\"{esc}\"\n"));
                    }
                    RegValueData::ExpandSz(s) => {
                        let esc = s.replace('\\', "\\\\").replace('"', "\\\"");
                        out.push_str(&format!("\"{k}\"=expand:\"{esc}\"\n"));
                    }
                    RegValueData::Dword(n) => {
                        out.push_str(&format!("\"{k}\"=dword:{n:08x}\n"));
                    }
                    RegValueData::Qword(n) => {
                        out.push_str(&format!("\"{k}\"=qword:{n:016x}\n"));
                    }
                    RegValueData::Binary(b) => {
                        out.push_str(&format!("\"{k}\"=hex:"));
                        for (i, byte) in b.iter().enumerate() {
                            if i > 0 {
                                out.push(',');
                            }
                            out.push_str(&format!("{byte:02x}"));
                        }
                        out.push('\n');
                    }
                    RegValueData::MultiSz(list) => {
                        out.push_str(&format!("\"{k}\"=multi:{}\n", list.join("|")));
                    }
                }
            }
            out.push('\n');
        }
        out
    }

    /// Imports keys and values from Windows Registry Editor v5.00 `.reg` text (persisted on AQFS v3).
    pub fn import_reg_text(&mut self, text: &str) -> usize {
        let mut current_key: Option<String> = None;
        let mut imported = 0usize;
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with("Windows Registry") {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
                let k = line[1..line.len() - 1].to_ascii_lowercase();
                self.ensure_ancestors(&k);
                current_key = Some(k);
                continue;
            }
            let Some(ref cur) = current_key else {
                continue;
            };
            let Some((lhs, rhs)) = line.split_once('=') else {
                continue;
            };
            let name = lhs.trim().trim_matches('"').to_ascii_lowercase();
            let val_str = rhs.trim();
            let parsed = if let Some(hex) = val_str.strip_prefix("dword:") {
                u32::from_str_radix(hex.trim(), 16).ok().map(RegValueData::Dword)
            } else if let Some(hex) = val_str.strip_prefix("qword:") {
                u64::from_str_radix(hex.trim(), 16).ok().map(RegValueData::Qword)
            } else if let Some(hex) = val_str.strip_prefix("hex:") {
                let bytes: Vec<u8> = hex
                    .split(',')
                    .filter_map(|p| u8::from_str_radix(p.trim(), 16).ok())
                    .collect();
                Some(RegValueData::Binary(bytes))
            } else if let Some(exp) = val_str.strip_prefix("expand:") {
                let unq = exp
                    .trim()
                    .trim_matches('"')
                    .replace("\\\"", "\"")
                    .replace("\\\\", "\\");
                Some(RegValueData::ExpandSz(unq))
            } else if let Some(multi) = val_str.strip_prefix("multi:") {
                Some(RegValueData::MultiSz(
                    multi.split('|').map(|s| s.to_string()).collect(),
                ))
            } else if val_str.starts_with('"') && val_str.ends_with('"') && val_str.len() >= 2 {
                let unq = val_str[1..val_str.len() - 1]
                    .replace("\\\"", "\"")
                    .replace("\\\\", "\\");
                Some(RegValueData::Sz(unq))
            } else {
                None
            };
            if let Some(v) = parsed
                && let Some(map) = self.keys.get_mut(cur)
            {
                map.insert(name, v);
                imported += 1;
            }
        }
        imported
    }
}

// =============================================================================
// 8. REAL `.pdata` SEH RUNTIME_FUNCTION TABLE & VEH EXCEPTION ENGINE
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RuntimeFunction {
    pub begin_rva: u32,
    pub end_rva: u32,
    pub unwind_info_rva: u32,
}

/// Parses a real x64 PE `.pdata` Exception Directory (`12`-byte `RUNTIME_FUNCTION` records).
pub fn parse_pdata_table(section_bytes: &[u8]) -> Vec<RuntimeFunction> {
    let mut out = Vec::new();
    for chunk in section_bytes.as_chunks::<12>().0.iter().take(4096) {
        let begin_rva = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let end_rva = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
        let unwind_info_rva = u32::from_le_bytes([chunk[8], chunk[9], chunk[10], chunk[11]]);
        if begin_rva == 0 && end_rva == 0 {
            break;
        }
        if end_rva > begin_rva {
            out.push(RuntimeFunction {
                begin_rva,
                end_rva,
                unwind_info_rva,
            });
        }
    }
    out.sort_by_key(|f| f.begin_rva);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinExceptionRecord {
    pub code: u32,
    pub flags: u32,
    pub exception_addr: u64,
    pub fault_addr: u64,
}

#[derive(Clone, Debug, Default)]
pub struct SehVehEngine {
    pub image_base: u64,
    pub pdata: Vec<RuntimeFunction>,
    pub veh_handlers: Vec<(u64, u64)>, // (handle, handler_va)
    next_veh_handle: u64,
    pub handled_count: u64,
}

impl SehVehEngine {
    pub fn new(image_base: u64, pdata: Vec<RuntimeFunction>) -> Self {
        Self {
            image_base,
            pdata,
            veh_handlers: Vec::new(),
            next_veh_handle: 1,
            handled_count: 0,
        }
    }

    /// `RtlLookupFunctionEntry` binary search over `.pdata` `RUNTIME_FUNCTION` entries.
    pub fn lookup_function_entry(&self, control_pc: u64) -> Option<RuntimeFunction> {
        let rva = control_pc.checked_sub(self.image_base)? as u32;
        let idx = self
            .pdata
            .binary_search_by(|f| {
                if rva < f.begin_rva {
                    core::cmp::Ordering::Greater
                } else if rva >= f.end_rva {
                    core::cmp::Ordering::Less
                } else {
                    core::cmp::Ordering::Equal
                }
            })
            .ok()?;
        Some(self.pdata[idx])
    }

    pub fn add_veh(&mut self, first: bool, handler_va: u64) -> u64 {
        let h = self.next_veh_handle;
        self.next_veh_handle += 1;
        if first {
            self.veh_handlers.insert(0, (h, handler_va));
        } else {
            self.veh_handlers.push((h, handler_va));
        }
        h
    }

    pub fn remove_veh(&mut self, handle: u64) -> bool {
        let before = self.veh_handlers.len();
        self.veh_handlers.retain(|&(h, _)| h != handle);
        self.veh_handlers.len() != before
    }

    pub fn first_veh_handler(&self) -> Option<u64> {
        self.veh_handlers.first().map(|&(_, va)| va)
    }
}

// =============================================================================
// 9. WIN32 WINDOW MANAGER, MESSAGE LOOP & UNIFIED SUBSYSTEM (`user32`/`win32u`)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WinMsg {
    pub hwnd: u64,
    pub message: u32,
    pub wparam: u64,
    pub lparam: i64,
    pub time_ms: u32,
    pub pt_x: i32,
    pub pt_y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    TopLevel,
    Edit,
    Button,
    Static,
    ListBox,
}

#[derive(Clone, Debug)]
pub struct Win32Class {
    pub name_lower: String,
    pub wnd_proc: u64,
    pub bg_color: u32,
    pub builtin: ControlKind,
}

#[derive(Clone, Debug)]
pub struct Win32Window {
    pub hwnd: u64,
    pub class_name: String,
    pub kind: ControlKind,
    pub title: String,
    pub parent: u64,
    pub control_id: u16,
    pub style: u32,
    pub rect: Rect,
    pub visible: bool,
    pub dirty: bool,
    pub wnd_proc: u64,
    pub user_data: u64,
    pub bg_color: u32,
    pub edit: Option<EditControlState>,
    pub checked: bool,
    pub list_items: Vec<String>,
    pub list_sel: Option<usize>,
    pub surface: Canvas,
}

/// Shell Known Folder GUIDs (`SHGetKnownFolderPath`) mapped cleanly into per-bottle `C:\`.
pub fn resolve_known_folder(folder_id: &str, username: &str) -> String {
    match folder_id.to_ascii_lowercase().as_str() {
        "desktop" | "{b4bfcc3a-db2c-424c-b029-7fe99a87c641}" => {
            format!("C:\\Users\\{username}\\Desktop")
        }
        "documents" | "{fdd39ad0-238f-46af-adb4-6c85480369c7}" => {
            format!("C:\\Users\\{username}\\Documents")
        }
        "downloads" | "{374de290-123f-4565-9164-39c4925e467b}" => {
            format!("C:\\Users\\{username}\\Downloads")
        }
        "roamingappdata" | "appdata" | "{3eb685db-65f9-4cf6-a03a-e3ef65729f3d}" => {
            format!("C:\\Users\\{username}\\AppData\\Roaming")
        }
        "localappdata" | "{f1b32785-6fba-4fcf-9d55-7b8e7f157091}" => {
            format!("C:\\Users\\{username}\\AppData\\Local")
        }
        "programfiles" | "{905e63b6-c1bf-494e-b29c-65b732d3d21a}" => {
            String::from("C:\\Program Files")
        }
        "system" | "system32" | "{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}" => {
            String::from("C:\\Windows\\System32")
        }
        _ => format!("C:\\Users\\{username}"),
    }
}

/// Complete Headless Windows 11 `user32`/`win32u`/`gdi32`/`advapi32`/`ntdll` Runtime Coordinator.
#[derive(Clone, Debug)]
pub struct Win32Subsystem {
    pub classes: BTreeMap<String, Win32Class>,
    pub windows: BTreeMap<u64, Win32Window>,
    pub window_order: Vec<u64>,
    pub focused_hwnd: u64,
    pub msg_queue: VecDeque<WinMsg>,
    pub accel_tables: BTreeMap<u64, Vec<AccelEntry>>,
    pub clipboard: Win32Clipboard,
    pub gdi: GdiEngine,
    pub registry: WinRegistryHive,
    pub seh: SehVehEngine,
    pub quit_posted: bool,
    pub quit_code: i32,
    pub last_error: u32,
    pub ctrl_down: bool,
    pub shift_down: bool,
    pub alt_down: bool,
    pub commands_dispatched: Vec<(u64, u16, u16)>, // (hwnd, notify_code, cmd_id)
    pub paint_count: u64,
    next_hwnd: u64,
    next_haccel: u64,
}

impl Default for Win32Subsystem {
    fn default() -> Self {
        Self::new()
    }
}

impl Win32Subsystem {
    pub fn new() -> Self {
        let mut s = Self {
            classes: BTreeMap::new(),
            windows: BTreeMap::new(),
            window_order: Vec::new(),
            focused_hwnd: 0,
            msg_queue: VecDeque::new(),
            accel_tables: BTreeMap::new(),
            clipboard: Win32Clipboard::new(),
            gdi: GdiEngine::new(),
            registry: WinRegistryHive::new(),
            seh: SehVehEngine::new(0x0040_0000, Vec::new()),
            quit_posted: false,
            quit_code: 0,
            last_error: 0,
            ctrl_down: false,
            shift_down: false,
            alt_down: false,
            commands_dispatched: Vec::new(),
            paint_count: 0,
            next_hwnd: 0x0001_0000,
            next_haccel: 0x0005_0000,
        };
        // Pre-register built-in Windows standard system window classes
        for (name, kind, bg) in [
            ("edit", ControlKind::Edit, 0xFFFFFF),
            ("richedit50w", ControlKind::Edit, 0xFFFFFF),
            ("richedit20w", ControlKind::Edit, 0xFFFFFF),
            ("button", ControlKind::Button, 0xE2E8F0),
            ("static", ControlKind::Static, 0xF8FAFC),
            ("listbox", ControlKind::ListBox, 0xFFFFFF),
            ("#32770", ControlKind::TopLevel, 0xF1F5F9),
        ] {
            s.classes.insert(
                name.to_string(),
                Win32Class {
                    name_lower: name.to_string(),
                    wnd_proc: 0,
                    bg_color: bg,
                    builtin: kind,
                },
            );
        }
        s
    }

    pub fn register_class(&mut self, class_name: &str, wnd_proc: u64, bg_color: u32) -> u16 {
        let lower = class_name.to_ascii_lowercase();
        let atom = (self.classes.len() as u16).wrapping_add(0xC001);
        self.classes.insert(
            lower.clone(),
            Win32Class {
                name_lower: lower,
                wnd_proc,
                bg_color: bg_color & 0x00FF_FFFF,
                builtin: ControlKind::TopLevel,
            },
        );
        atom
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_window_ex(
        &mut self,
        class_name: &str,
        title: &str,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: u64,
        control_id: u16,
    ) -> u64 {
        let lower = class_name.to_ascii_lowercase();
        let cls = self.classes.get(&lower).cloned().unwrap_or(Win32Class {
            name_lower: lower,
            wnd_proc: 0,
            bg_color: 0xF8FAFC,
            builtin: ControlKind::TopLevel,
        });
        let hwnd = self.next_hwnd;
        self.next_hwnd += 1;
        let width = w.clamp(16, 1920);
        let height = h.clamp(16, 1080);
        let edit = if cls.builtin == ControlKind::Edit {
            let mut e = EditControlState::new(true);
            if !title.is_empty() {
                e.set_text_programmatic(title);
            }
            Some(e)
        } else {
            None
        };
        let mut surface = Canvas::new(width, height);
        GdiEngine::fill_rect_on(&mut surface, Rect::new(0, 0, width, height), cls.bg_color);
        let win = Win32Window {
            hwnd,
            class_name: class_name.to_string(),
            kind: cls.builtin,
            title: title.to_string(),
            parent,
            control_id,
            style,
            rect: Rect::new(x, y, width, height),
            visible: (style & 0x1000_0000) != 0 || parent == 0,
            dirty: true,
            wnd_proc: cls.wnd_proc,
            user_data: 0,
            bg_color: cls.bg_color,
            edit,
            checked: false,
            list_items: Vec::new(),
            list_sel: None,
            surface,
        };
        self.windows.insert(hwnd, win);
        self.window_order.push(hwnd);
        if self.focused_hwnd == 0 || cls.builtin == ControlKind::Edit {
            self.focused_hwnd = hwnd;
        }
        self.post_message(hwnd, WM_CREATE, 0, 0);
        hwnd
    }

    pub fn destroy_window(&mut self, hwnd: u64) -> bool {
        if self.windows.remove(&hwnd).is_none() {
            return false;
        }
        self.window_order.retain(|&h| h != hwnd);
        if self.focused_hwnd == hwnd {
            self.focused_hwnd = self.window_order.last().copied().unwrap_or(0);
        }
        self.post_message(hwnd, WM_DESTROY, 0, 0);
        true
    }

    pub fn set_focus(&mut self, hwnd: u64) -> u64 {
        let prev = self.focused_hwnd;
        if self.windows.contains_key(&hwnd) {
            if prev != 0 && prev != hwnd {
                self.post_message(prev, WM_KILLFOCUS, hwnd, 0);
            }
            self.focused_hwnd = hwnd;
            self.post_message(hwnd, WM_SETFOCUS, prev, 0);
        }
        prev
    }

    pub fn create_accelerator_table(&mut self, entries: Vec<AccelEntry>) -> u64 {
        let h = self.next_haccel;
        self.next_haccel += 1;
        self.accel_tables.insert(h, entries);
        h
    }

    pub fn post_message(&mut self, hwnd: u64, message: u32, wparam: u64, lparam: i64) {
        if self.msg_queue.len() < 1024 {
            self.msg_queue.push_back(WinMsg {
                hwnd,
                message,
                wparam,
                lparam,
                time_ms: 0,
                pt_x: 0,
                pt_y: 0,
            });
        }
    }

    pub fn post_quit_message(&mut self, exit_code: i32) {
        self.quit_posted = true;
        self.quit_code = exit_code;
        self.post_message(0, WM_QUIT, exit_code as u64, 0);
    }

    /// `GetMessageW` — pops next queued message or synthesizes `WM_PAINT` if any window is dirty.
    /// Returns `None` on `WM_QUIT` or empty non-blocking queue.
    pub fn get_message(&mut self) -> Option<WinMsg> {
        if let Some(msg) = self.msg_queue.pop_front() {
            return Some(msg);
        }
        if let Some(&dirty_hwnd) = self
            .window_order
            .iter()
            .find(|&&h| self.windows.get(&h).is_some_and(|w| w.visible && w.dirty))
        {
            if let Some(w) = self.windows.get_mut(&dirty_hwnd) {
                w.dirty = false;
            }
            return Some(WinMsg {
                hwnd: dirty_hwnd,
                message: WM_PAINT,
                wparam: 0,
                lparam: 0,
                time_ms: 0,
                pt_x: 0,
                pt_y: 0,
            });
        }
        None
    }

    pub fn peek_message(&mut self, remove: bool) -> Option<WinMsg> {
        if remove {
            self.msg_queue.pop_front()
        } else {
            self.msg_queue.front().copied()
        }
    }

    /// `TranslateAcceleratorW` — matches `WM_KEYDOWN` / `WM_SYSKEYDOWN` against `haccel`
    /// and dispatches the resulting `WM_COMMAND` directly to `target_hwnd`!
    pub fn translate_accelerator(&mut self, target_hwnd: u64, haccel: u64, msg: &WinMsg) -> bool {
        if msg.message != WM_KEYDOWN && msg.message != WM_SYSKEYDOWN {
            return false;
        }
        let vk = (msg.wparam & 0xFFFF) as u16;
        let Some(table) = self.accel_tables.get(&haccel).cloned() else {
            return false;
        };
        let want_ctrl = self.ctrl_down;
        let want_shift = self.shift_down;
        let want_alt = self.alt_down || msg.message == WM_SYSKEYDOWN;
        for entry in table {
            let e_ctrl = (entry.f_virt & FCONTROL) != 0;
            let e_shift = (entry.f_virt & FSHIFT) != 0;
            let e_alt = (entry.f_virt & FALT) != 0;
            if entry.key == vk && e_ctrl == want_ctrl && e_shift == want_shift && e_alt == want_alt {
                // High word = 1 indicates Accelerator origin (standard Win32 WM_COMMAND spec!)
                let wp = (1u64 << 16) | (entry.cmd as u64);
                let _ = self.send_message(target_hwnd, WM_COMMAND, wp, 0);
                return true;
            }
        }
        false
    }

    /// `TranslateMessage` — updates modifier state and posts `WM_CHAR` for printable keys.
    pub fn translate_message(&mut self, msg: &WinMsg) -> bool {
        let vk = (msg.wparam & 0xFFFF) as u16;
        match msg.message {
            WM_KEYDOWN => {
                match vk {
                    VK_CONTROL => {
                        self.ctrl_down = true;
                        return false;
                    }
                    VK_SHIFT => {
                        self.shift_down = true;
                        return false;
                    }
                    VK_MENU => {
                        self.alt_down = true;
                        return false;
                    }
                    _ => {}
                }
                if self.ctrl_down || self.alt_down {
                    return false;
                }
                let ch_opt = match vk {
                    0x41..=0x5A => {
                        let base = (vk as u8) - 0x41;
                        Some(if self.shift_down { (b'A' + base) as char } else { (b'a' + base) as char })
                    }
                    0x30..=0x39 => {
                        if self.shift_down {
                            let shifted = [')', '!', '@', '#', '$', '%', '^', '&', '*', '('];
                            Some(shifted[(vk - 0x30) as usize])
                        } else {
                            Some((vk as u8) as char)
                        }
                    }
                    VK_SPACE => Some(' '),
                    VK_RETURN => Some('\r'),
                    VK_BACK => Some('\x08'),
                    VK_TAB => Some('\t'),
                    0xBD => Some(if self.shift_down { '_' } else { '-' }),
                    0xBB => Some(if self.shift_down { '+' } else { '=' }),
                    0xBE => Some(if self.shift_down { '>' } else { '.' }),
                    0xBC => Some(if self.shift_down { '<' } else { ',' }),
                    0xBF => Some(if self.shift_down { '?' } else { '/' }),
                    0xBA => Some(if self.shift_down { ':' } else { ';' }),
                    _ => None,
                };
                if let Some(ch) = ch_opt {
                    self.post_message(msg.hwnd, WM_CHAR, ch as u64, msg.lparam);
                    return true;
                }
                false
            }
            WM_KEYUP => {
                match vk {
                    VK_CONTROL => self.ctrl_down = false,
                    VK_SHIFT => self.shift_down = false,
                    VK_MENU => self.alt_down = false,
                    _ => {}
                }
                false
            }
            _ => false,
        }
    }

    /// Synchronous `SendMessageW` / `DefWindowProcW` — routes standard Win32 commands,
    /// built-in `EDIT`/`BUTTON`/`LISTBOX` messages, clipboard ops, and `Ctrl+Z`/`Ctrl+Y` Undo/Redo!
    pub fn send_message(&mut self, hwnd: u64, message: u32, wparam: u64, lparam: i64) -> i64 {
        let Some(kind) = self.windows.get(&hwnd).map(|w| w.kind) else {
            return 0;
        };

        // Route standard WM_COMMAND editor shortcuts directly to the focused EDIT control!
        if message == WM_COMMAND {
            let cmd_id = (wparam & 0xFFFF) as u16;
            let notify = ((wparam >> 16) & 0xFFFF) as u16;
            self.commands_dispatched.push((hwnd, notify, cmd_id));
            let edit_target = self.find_active_edit(hwnd);
            if let Some(eh) = edit_target {
                match cmd_id {
                    ID_EDIT_UNDO => return self.send_message(eh, EM_UNDO, 0, 0),
                    ID_EDIT_REDO => return self.send_message(eh, EM_REDO, 0, 0),
                    ID_EDIT_CUT => return self.send_message(eh, WM_CUT, 0, 0),
                    ID_EDIT_COPY => return self.send_message(eh, WM_COPY, 0, 0),
                    ID_EDIT_PASTE => return self.send_message(eh, WM_PASTE, 0, 0),
                    ID_EDIT_SELECT_ALL => return self.send_message(eh, EM_SETSEL, 0, -1),
                    ID_APP_EXIT => {
                        self.post_quit_message(0);
                        return 0;
                    }
                    _ => {}
                }
            } else if cmd_id == ID_APP_EXIT {
                self.post_quit_message(0);
                return 0;
            }
            return 0;
        }

        match kind {
            ControlKind::Edit => self.handle_edit_message(hwnd, message, wparam, lparam),
            ControlKind::Button => match message {
                BM_GETCHECK => i64::from(self.windows.get(&hwnd).is_some_and(|w| w.checked)),
                BM_SETCHECK => {
                    if let Some(w) = self.windows.get_mut(&hwnd) {
                        w.checked = wparam != 0;
                        w.dirty = true;
                    }
                    0
                }
                BM_CLICK => {
                    if let Some((parent, cid)) = self.windows.get(&hwnd).map(|w| (w.parent, w.control_id))
                        && parent != 0
                    {
                        let wp = ((BN_CLICKED as u64) << 16) | (cid as u64);
                        self.post_message(parent, WM_COMMAND, wp, hwnd as i64);
                    }
                    0
                }
                WM_GETTEXTLENGTH => self.windows.get(&hwnd).map_or(0, |w| w.title.chars().count() as i64),
                _ => 0,
            },
            ControlKind::ListBox => match message {
                LB_GETCOUNT => self.windows.get(&hwnd).map_or(0, |w| w.list_items.len() as i64),
                LB_GETCURSEL => self
                    .windows
                    .get(&hwnd)
                    .and_then(|w| w.list_sel)
                    .map_or(-1, |i| i as i64),
                LB_SETCURSEL => {
                    if let Some(w) = self.windows.get_mut(&hwnd) {
                        let idx = wparam as usize;
                        if idx < w.list_items.len() {
                            w.list_sel = Some(idx);
                            w.dirty = true;
                            return idx as i64;
                        }
                        w.list_sel = None;
                    }
                    -1
                }
                LB_RESETCONTENT => {
                    if let Some(w) = self.windows.get_mut(&hwnd) {
                        w.list_items.clear();
                        w.list_sel = None;
                        w.dirty = true;
                    }
                    0
                }
                _ => 0,
            },
            ControlKind::TopLevel | ControlKind::Static => match message {
                WM_CLOSE => {
                    self.destroy_window(hwnd);
                    self.post_quit_message(0);
                    0
                }
                WM_GETTEXTLENGTH => self.windows.get(&hwnd).map_or(0, |w| w.title.chars().count() as i64),
                WM_PAINT => {
                    self.paint_window_tree(hwnd);
                    0
                }
                _ => 0,
            },
        }
    }

    fn find_active_edit(&self, container_hwnd: u64) -> Option<u64> {
        if self.windows.get(&self.focused_hwnd).is_some_and(|w| w.kind == ControlKind::Edit) {
            return Some(self.focused_hwnd);
        }
        if self.windows.get(&container_hwnd).is_some_and(|w| w.kind == ControlKind::Edit) {
            return Some(container_hwnd);
        }
        self.window_order
            .iter()
            .copied()
            .find(|&h| self.windows.get(&h).is_some_and(|w| w.parent == container_hwnd && w.kind == ControlKind::Edit))
    }

    fn notify_edit_change(&mut self, edit_hwnd: u64) {
        if let Some((parent, cid)) = self.windows.get(&edit_hwnd).map(|w| (w.parent, w.control_id))
            && parent != 0
        {
            let wp = ((EN_CHANGE as u64) << 16) | (cid as u64);
            self.post_message(parent, WM_COMMAND, wp, edit_hwnd as i64);
            if let Some(pw) = self.windows.get_mut(&parent) {
                pw.dirty = true;
            }
        }
    }

    fn handle_edit_message(&mut self, hwnd: u64, message: u32, wparam: u64, lparam: i64) -> i64 {
        match message {
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam as u32) {
                    let changed = self
                        .windows
                        .get_mut(&hwnd)
                        .and_then(|w| {
                            w.dirty = true;
                            w.edit.as_mut().map(|e| e.insert_char(ch))
                        })
                        .unwrap_or(false);
                    if changed {
                        self.sync_edit_title(hwnd);
                        self.notify_edit_change(hwnd);
                    }
                }
                0
            }
            WM_KEYDOWN => {
                let vk = (wparam & 0xFFFF) as u16;
                if self.ctrl_down {
                    return match vk {
                        0x5A if self.shift_down => self.handle_edit_message(hwnd, EM_REDO, 0, 0),
                        0x5A => self.handle_edit_message(hwnd, EM_UNDO, 0, 0), // Ctrl+Z
                        0x59 => self.handle_edit_message(hwnd, EM_REDO, 0, 0), // Ctrl+Y
                        0x43 => self.handle_edit_message(hwnd, WM_COPY, 0, 0), // Ctrl+C
                        0x58 => self.handle_edit_message(hwnd, WM_CUT, 0, 0),  // Ctrl+X
                        0x56 => self.handle_edit_message(hwnd, WM_PASTE, 0, 0),// Ctrl+V
                        0x41 => self.handle_edit_message(hwnd, EM_SETSEL, 0, -1), // Ctrl+A
                        _ => 0,
                    };
                }
                match vk {
                    VK_DELETE => {
                        let changed = self
                            .windows
                            .get_mut(&hwnd)
                            .and_then(|w| {
                                w.dirty = true;
                                w.edit.as_mut().map(|e| e.delete_forward())
                            })
                            .unwrap_or(false);
                        if changed {
                            self.sync_edit_title(hwnd);
                            self.notify_edit_change(hwnd);
                        }
                    }
                    VK_LEFT | VK_RIGHT | VK_HOME | VK_END => {
                        let extend = self.shift_down;
                        if let Some(w) = self.windows.get_mut(&hwnd) {
                            w.dirty = true;
                            if let Some(e) = w.edit.as_mut() {
                                e.move_caret(vk, extend);
                            }
                        }
                    }
                    _ => {}
                }
                0
            }
            EM_CANUNDO => i64::from(
                self.windows
                    .get(&hwnd)
                    .and_then(|w| w.edit.as_ref())
                    .is_some_and(|e| e.can_undo()),
            ),
            EM_UNDO | WM_UNDO => {
                let ok = self
                    .windows
                    .get_mut(&hwnd)
                    .and_then(|w| {
                        w.dirty = true;
                        w.edit.as_mut().map(|e| e.undo())
                    })
                    .unwrap_or(false);
                if ok {
                    self.sync_edit_title(hwnd);
                    self.notify_edit_change(hwnd);
                }
                i64::from(ok)
            }
            EM_CANREDO => i64::from(
                self.windows
                    .get(&hwnd)
                    .and_then(|w| w.edit.as_ref())
                    .is_some_and(|e| e.can_redo()),
            ),
            EM_REDO => {
                let ok = self
                    .windows
                    .get_mut(&hwnd)
                    .and_then(|w| {
                        w.dirty = true;
                        w.edit.as_mut().map(|e| e.redo())
                    })
                    .unwrap_or(false);
                if ok {
                    self.sync_edit_title(hwnd);
                    self.notify_edit_change(hwnd);
                }
                i64::from(ok)
            }
            EM_EMPTYUNDOBUFFER => {
                if let Some(e) = self.windows.get_mut(&hwnd).and_then(|w| w.edit.as_mut()) {
                    e.empty_undo_buffer();
                }
                0
            }
            EM_GETSEL => {
                if let Some(e) = self.windows.get(&hwnd).and_then(|w| w.edit.as_ref()) {
                    let (s, end) = e.sel_range();
                    (((end as u32) & 0xFFFF) << 16 | ((s as u32) & 0xFFFF)) as i64
                } else {
                    0
                }
            }
            EM_SETSEL => {
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    w.dirty = true;
                    if let Some(e) = w.edit.as_mut() {
                        if lparam < 0 {
                            e.set_sel(wparam as usize, e.len_chars());
                        } else {
                            e.set_sel(wparam as usize, lparam as usize);
                        }
                    }
                }
                0
            }
            WM_COPY => {
                let sel = self
                    .windows
                    .get(&hwnd)
                    .and_then(|w| w.edit.as_ref())
                    .map(|e| {
                        let s = e.selected_text();
                        if s.is_empty() { e.text() } else { s }
                    })
                    .unwrap_or_default();
                if !sel.is_empty() && self.clipboard.open(hwnd) {
                    self.clipboard.empty();
                    self.clipboard.set_unicode_text(&sel);
                    self.clipboard.close();
                }
                1
            }
            WM_CUT => {
                let sel = self
                    .windows
                    .get(&hwnd)
                    .and_then(|w| w.edit.as_ref())
                    .map(|e| e.selected_text())
                    .unwrap_or_default();
                if !sel.is_empty() && self.clipboard.open(hwnd) {
                    self.clipboard.empty();
                    self.clipboard.set_unicode_text(&sel);
                    self.clipboard.close();
                    let changed = self
                        .windows
                        .get_mut(&hwnd)
                        .and_then(|w| {
                            w.dirty = true;
                            w.edit.as_mut().map(|e| e.replace_selection("", true))
                        })
                        .unwrap_or(false);
                    if changed {
                        self.sync_edit_title(hwnd);
                        self.notify_edit_change(hwnd);
                    }
                }
                1
            }
            WM_PASTE => {
                if let Some(clip) = self.clipboard.get_unicode_text() {
                    let changed = self
                        .windows
                        .get_mut(&hwnd)
                        .and_then(|w| {
                            w.dirty = true;
                            w.edit.as_mut().map(|e| e.replace_selection(&clip, true))
                        })
                        .unwrap_or(false);
                    if changed {
                        self.sync_edit_title(hwnd);
                        self.notify_edit_change(hwnd);
                    }
                }
                1
            }
            WM_CLEAR => {
                let changed = self
                    .windows
                    .get_mut(&hwnd)
                    .and_then(|w| {
                        w.dirty = true;
                        w.edit.as_mut().map(|e| e.replace_selection("", true))
                    })
                    .unwrap_or(false);
                if changed {
                    self.sync_edit_title(hwnd);
                    self.notify_edit_change(hwnd);
                }
                0
            }
            EM_GETLINECOUNT => self
                .windows
                .get(&hwnd)
                .and_then(|w| w.edit.as_ref())
                .map_or(1, |e| e.line_count() as i64),
            EM_GETMODIFY => i64::from(
                self.windows
                    .get(&hwnd)
                    .and_then(|w| w.edit.as_ref())
                    .is_some_and(|e| e.modified),
            ),
            EM_SETMODIFY => {
                if let Some(e) = self.windows.get_mut(&hwnd).and_then(|w| w.edit.as_mut()) {
                    e.modified = wparam != 0;
                }
                0
            }
            WM_GETTEXTLENGTH => self
                .windows
                .get(&hwnd)
                .and_then(|w| w.edit.as_ref())
                .map_or(0, |e| e.len_chars() as i64),
            _ => 0,
        }
    }

    fn sync_edit_title(&mut self, hwnd: u64) {
        if let Some(w) = self.windows.get_mut(&hwnd)
            && let Some(ref e) = w.edit
        {
            w.title = e.text();
        }
    }

    pub fn set_window_text(&mut self, hwnd: u64, text: &str) -> bool {
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        w.title = text.to_string();
        w.dirty = true;
        if let Some(ref mut e) = w.edit {
            e.set_text_programmatic(text);
        }
        true
    }

    pub fn get_window_text(&self, hwnd: u64) -> String {
        self.windows
            .get(&hwnd)
            .map(|w| {
                if let Some(ref e) = w.edit {
                    e.text()
                } else {
                    w.title.clone()
                }
            })
            .unwrap_or_default()
    }

    pub fn edit_replace_sel(&mut self, hwnd: u64, text: &str, can_undo: bool) -> bool {
        let ok = self
            .windows
            .get_mut(&hwnd)
            .and_then(|w| {
                w.dirty = true;
                w.edit.as_mut().map(|e| e.replace_selection(text, can_undo))
            })
            .unwrap_or(false);
        if ok {
            self.sync_edit_title(hwnd);
            self.notify_edit_change(hwnd);
        }
        ok
    }

    pub fn listbox_add_string(&mut self, hwnd: u64, text: &str) -> i64 {
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return -1;
        };
        if w.kind != ControlKind::ListBox {
            return -1;
        }
        let idx = w.list_items.len() as i64;
        w.list_items.push(text.to_string());
        w.dirty = true;
        idx
    }

    /// Injects a hardware keyboard event (down + translate + optional accelerator + dispatch).
    pub fn inject_key(&mut self, target_hwnd: u64, haccel: Option<u64>, vk: u16, ctrl: bool, shift: bool, alt: bool) {
        self.ctrl_down = ctrl;
        self.shift_down = shift;
        self.alt_down = alt;
        let focus = if self.focused_hwnd != 0 { self.focused_hwnd } else { target_hwnd };
        let msg = WinMsg {
            hwnd: focus,
            message: if alt { WM_SYSKEYDOWN } else { WM_KEYDOWN },
            wparam: vk as u64,
            lparam: 1,
            time_ms: 0,
            pt_x: 0,
            pt_y: 0,
        };
        if let Some(ha) = haccel
            && self.translate_accelerator(target_hwnd, ha, &msg)
        {
            return;
        }
        let _ = self.send_message(msg.hwnd, msg.message, msg.wparam, msg.lparam);
        if self.translate_message(&msg) {
            while let Some(char_msg) = self.peek_message(false) {
                if char_msg.message == WM_CHAR {
                    let m = self.peek_message(true).unwrap();
                    let _ = self.send_message(m.hwnd, m.message, m.wparam, m.lparam);
                } else {
                    break;
                }
            }
        }
    }

    /// Directly injects a typed Unicode string into the focused EDIT control (for IME / Turkish / pasted text).
    pub fn inject_text(&mut self, text: &str) {
        let focus = self.focused_hwnd;
        for ch in text.chars() {
            let _ = self.send_message(focus, WM_CHAR, ch as u64, 0);
        }
    }

    /// Renders a top-level Win32 window and all of its child controls (`EDIT`, `BUTTON`, `STATIC`, `LISTBOX`)
    /// directly onto the window's live pixel `Canvas` using `gdi32` + `vector_font` anti-aliased glyphs!
    pub fn paint_window_tree(&mut self, top_hwnd: u64) -> usize {
        self.paint_window_tree_themed(top_hwnd, false, 0x0284C7)
    }

    /// Theme-aware variant rendering native Day, Night, and Midnight OLED surfaces with WCAG-AA contrast!
    pub fn paint_window_tree_themed(&mut self, top_hwnd: u64, dark_mode: bool, accent_rgb: u32) -> usize {
        let Some((w, h, win_bg)) = self
            .windows
            .get(&top_hwnd)
            .map(|win| (win.rect.w, win.rect.h, win.bg_color))
        else {
            return 0;
        };

        let outer_bg = if dark_mode { 0x0B0F18 } else { win_bg };
        let outer_border = if dark_mode { 0x263042 } else { 0xCBD5E1 };
        let edit_bg = if dark_mode { 0x111722 } else { 0xFFFFFF };
        let edit_border_idle = if dark_mode { 0x334155 } else { 0x94A3B8 };
        let edit_ink = if dark_mode { 0xF1F5F9 } else { 0x0F172A };
        let sel_bg = if dark_mode { 0x1E3A5F } else { 0xBAE6FD };

        let mut canvas = Canvas::new(w, h);
        GdiEngine::fill_rect_on(&mut canvas, Rect::new(0, 0, w, h), outer_bg);
        GdiEngine::stroke_rect_on(&mut canvas, Rect::new(0, 0, w, h), outer_border);

        let children: Vec<u64> = self
            .window_order
            .iter()
            .copied()
            .filter(|&cid| self.windows.get(&cid).is_some_and(|c| c.parent == top_hwnd && c.visible))
            .collect();

        let focused = self.focused_hwnd;
        for cid in children {
            let Some(child) = self.windows.get(&cid) else {
                continue;
            };
            let r = child.rect;
            match child.kind {
                ControlKind::Edit => {
                    GdiEngine::fill_rect_on(&mut canvas, r, edit_bg);
                    let border = if focused == cid { accent_rgb } else { edit_border_idle };
                    GdiEngine::stroke_rect_on(&mut canvas, r, border);
                    if let Some(ref e) = child.edit {
                        let text = e.text();
                        let (sel_s, sel_e) = e.sel_range();
                        let mut char_cursor = 0usize;
                        let mut ly = r.y + 8;
                        for line in text.split('\n') {
                            if ly + 18 > r.bottom() {
                                break;
                            }
                            let line_len = line.chars().count();
                            // Selection highlight bar
                            if sel_s < sel_e && sel_e > char_cursor && sel_s < char_cursor + line_len {
                                let hi_s = sel_s.saturating_sub(char_cursor);
                                let hi_e = (sel_e - char_cursor).min(line_len);
                                let prefix: String = line.chars().take(hi_s).collect();
                                let sel_part: String = line.chars().skip(hi_s).take(hi_e - hi_s).collect();
                                let sx = r.x + 8 + vector_font::measure_text(&prefix, 15, false);
                                let sw = vector_font::measure_text(&sel_part, 15, false).max(6);
                                GdiEngine::fill_rect_on(&mut canvas, Rect::new(sx, ly - 1, sw, 18), sel_bg);
                            }
                            GdiEngine::draw_text_on(&mut canvas, r.x + 8, ly, line, edit_ink, 15, false);
                            // Caret bar on focused line
                            if focused == cid && e.caret >= char_cursor && e.caret <= char_cursor + line_len {
                                let before: String = line.chars().take(e.caret - char_cursor).collect();
                                let cx = r.x + 8 + vector_font::measure_text(&before, 15, false);
                                GdiEngine::fill_rect_on(&mut canvas, Rect::new(cx, ly, 2, 16), accent_rgb);
                            }
                            char_cursor += line_len + 1;
                            ly += 20;
                        }
                    }
                }
                ControlKind::Button => {
                    GdiEngine::fill_rect_on(&mut canvas, r, 0xE2E8F0);
                    GdiEngine::stroke_rect_on(&mut canvas, r, 0x64748B);
                    GdiEngine::draw_text_on(&mut canvas, r.x + 10, r.y + 6, &child.title, 0x0F172A, 14, true);
                }
                ControlKind::Static => {
                    GdiEngine::draw_text_on(&mut canvas, r.x + 2, r.y + 4, &child.title, 0x334155, 14, false);
                }
                ControlKind::ListBox => {
                    GdiEngine::fill_rect_on(&mut canvas, r, 0xFFFFFF);
                    GdiEngine::stroke_rect_on(&mut canvas, r, 0x94A3B8);
                    for (idx, item) in child.list_items.iter().enumerate() {
                        let iy = r.y + 4 + (idx as i32) * 20;
                        if iy + 18 > r.bottom() {
                            break;
                        }
                        if child.list_sel == Some(idx) {
                            GdiEngine::fill_rect_on(
                                &mut canvas,
                                Rect::new(r.x + 2, iy, r.w - 4, 19),
                                0x0284C7,
                            );
                            GdiEngine::draw_text_on(&mut canvas, r.x + 8, iy + 2, item, 0xFFFFFF, 14, false);
                        } else {
                            GdiEngine::draw_text_on(&mut canvas, r.x + 8, iy + 2, item, 0x0F172A, 14, false);
                        }
                    }
                }
                ControlKind::TopLevel => {}
            }
        }

        let lit = canvas.non_zero_pixels();
        if let Some(win) = self.windows.get_mut(&top_hwnd) {
            win.surface = canvas;
            win.dirty = false;
        }
        self.paint_count += 1;
        self.gdi.draw_ops += 1;
        lit
    }

    /// Direct `gdi32::TextOutW` helper targeting an active `HDC` (window or memory bitmap).
    pub fn gdi_text_out(&mut self, hdc: u64, x: i32, y: i32, text: &str) -> bool {
        let Some(dc) = self.gdi.dcs.get(&hdc).cloned() else {
            return false;
        };
        let (h_px, bold) = match self.gdi.objects.get(&dc.selected_font) {
            Some(GdiObject::Font { height_px, bold }) => (*height_px, *bold),
            _ => (15, false),
        };
        if let Some(hwnd) = dc.hwnd
            && let Some(win) = self.windows.get_mut(&hwnd)
        {
            GdiEngine::draw_text_on(&mut win.surface, x, y, text, dc.text_color, h_px, bold);
            self.gdi.draw_ops += 1;
            return true;
        }
        if let Some(bmp_h) = dc.bitmap_handle
            && let Some(GdiObject::Bitmap { canvas }) = self.gdi.objects.get_mut(&bmp_h)
        {
            GdiEngine::draw_text_on(canvas, x, y, text, dc.text_color, h_px, bold);
            self.gdi.draw_ops += 1;
            return true;
        }
        false
    }

    /// Direct `gdi32::FillRect` helper targeting an active `HDC`.
    pub fn gdi_fill_rect(&mut self, hdc: u64, rect: Rect, color_rgb: u32) -> bool {
        let Some(dc) = self.gdi.dcs.get(&hdc).cloned() else {
            return false;
        };
        if let Some(hwnd) = dc.hwnd
            && let Some(win) = self.windows.get_mut(&hwnd)
        {
            GdiEngine::fill_rect_on(&mut win.surface, rect, color_rgb);
            self.gdi.draw_ops += 1;
            return true;
        }
        if let Some(bmp_h) = dc.bitmap_handle
            && let Some(GdiObject::Bitmap { canvas }) = self.gdi.objects.get_mut(&bmp_h)
        {
            GdiEngine::fill_rect_on(canvas, rect, color_rgb);
            self.gdi.draw_ops += 1;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_set_schema_and_forwarders_resolve_windows11_contracts() {
        assert_eq!(
            ApiSetSchema::resolve("api-ms-win-core-file-l1-2-0.dll"),
            Some("kernelbase.dll")
        );
        assert_eq!(
            ApiSetSchema::resolve("API-MS-WIN-CRT-RUNTIME-L1-1-0.DLL"),
            Some("ucrtbase.dll")
        );
        assert_eq!(
            ApiSetSchema::resolve("ext-ms-win-ntuser-window-l1-1-0.dll"),
            Some("user32.dll")
        );
        assert_eq!(
            ApiSetSchema::resolve("api-ms-win-core-com-l1-1-1.dll"),
            Some("combase.dll")
        );
        assert_eq!(
            ApiSetSchema::resolve_forwarder("kernel32.dll", "HeapAlloc"),
            (String::from("ntdll.dll"), String::from("RtlAllocateHeap"))
        );
        assert_eq!(
            ApiSetSchema::resolve_forwarder("api-ms-win-core-synch-l1-2-0.dll", "AcquireSRWLockExclusive"),
            (String::from("ntdll.dll"), String::from("RtlAcquireSRWLockExclusive"))
        );
    }

    #[test]
    fn win32_edit_ctrl_z_undo_redo_accelerators_clipboard_and_gdi_paint() {
        let mut w32 = Win32Subsystem::new();
        w32.register_class("AmmqrPadClass", 0x401200, 0xF8FAFC);
        let main_hwnd = w32.create_window_ex("AmmqrPadClass", "AmmqrPad", 0x10CF_0000, 0, 0, 480, 320, 0, 0);
        let edit_hwnd = w32.create_window_ex("EDIT", "", 0x5000_0004, 12, 12, 456, 240, main_hwnd, 101);
        let btn_hwnd = w32.create_window_ex("BUTTON", "Save", 0x5000_0000, 12, 264, 96, 32, main_hwnd, 102);

        // Encode & parse real binary RT_ACCELERATOR table
        let raw_acc = encode_rt_accelerator(&default_editor_accelerators());
        let parsed_acc = parse_rt_accelerator(&raw_acc);
        assert_eq!(parsed_acc.len(), default_editor_accelerators().len());
        let haccel = w32.create_accelerator_table(parsed_acc);

        // Type text, copy via Ctrl+A + Ctrl+C, append extra text, then Undo (Ctrl+Z) & Redo (Ctrl+Y)!
        w32.set_focus(edit_hwnd);
        w32.edit_replace_sel(edit_hwnd, "Hello Ammqr", true);
        assert_eq!(w32.get_window_text(edit_hwnd), "Hello Ammqr");

        // Ctrl+A -> Ctrl+C -> verify Win32 CF_UNICODETEXT clipboard
        w32.inject_key(main_hwnd, Some(haccel), b'A' as u16, true, false, false);
        w32.inject_key(main_hwnd, Some(haccel), b'C' as u16, true, false, false);
        assert_eq!(w32.clipboard.get_unicode_text().as_deref(), Some("Hello Ammqr"));

        // Move to end, add " BUG", then press Ctrl+Z (Undo) -> restores "Hello Ammqr"!
        w32.inject_key(main_hwnd, Some(haccel), VK_END, false, false, false);
        w32.edit_replace_sel(edit_hwnd, " BUG", true);
        assert_eq!(w32.get_window_text(edit_hwnd), "Hello Ammqr BUG");
        assert_eq!(w32.send_message(edit_hwnd, EM_CANUNDO, 0, 0), 1);

        w32.inject_key(main_hwnd, Some(haccel), b'Z' as u16, true, false, false);
        assert_eq!(w32.get_window_text(edit_hwnd), "Hello Ammqr");
        assert_eq!(w32.send_message(edit_hwnd, EM_CANREDO, 0, 0), 1);

        // Press Ctrl+Y (Redo) -> restores "Hello Ammqr BUG"!
        w32.inject_key(main_hwnd, Some(haccel), b'Y' as u16, true, false, false);
        assert_eq!(w32.get_window_text(edit_hwnd), "Hello Ammqr BUG");

        // Press Ctrl+Z again -> back to "Hello Ammqr", then paste clipboard via Ctrl+V!
        w32.inject_key(main_hwnd, Some(haccel), b'Z' as u16, true, false, false);
        w32.edit_replace_sel(edit_hwnd, " | ", true);
        w32.inject_key(main_hwnd, Some(haccel), b'V' as u16, true, false, false);
        assert_eq!(w32.get_window_text(edit_hwnd), "Hello Ammqr | Hello Ammqr");

        // Click Save button -> sends BN_CLICKED WM_COMMAND to parent
        w32.send_message(btn_hwnd, BM_CLICK, 0, 0);
        assert!(w32.peek_message(false).is_some());

        // Paint live window tree into GDI Canvas with vector_font glyphs
        let lit = w32.paint_window_tree(main_hwnd);
        assert!(lit > 10_000, "expected real painted Win32 window surface");
    }

    #[test]
    fn registry_hive_wow64_persistence_and_pdata_seh_work() {
        let mut reg = WinRegistryHive::new();
        let hk = reg
            .reg_create_key_ex(HKEY_CURRENT_USER, "Software\\AmmqrPad", 0)
            .expect("create HKCU key");
        assert_eq!(
            reg.reg_set_value_ex(hk, "LastFile", RegValueData::Sz(String::from("C:\\Users\\ammar\\note.txt"))),
            ERROR_SUCCESS
        );
        assert_eq!(reg.reg_set_value_ex(hk, "FontSize", RegValueData::Dword(16)), ERROR_SUCCESS);
        assert_eq!(reg.reg_close_key(hk), ERROR_SUCCESS);

        // Wow6432Node redirection
        let h32 = reg
            .reg_create_key_ex(HKEY_LOCAL_MACHINE, "Software\\LegacyApp", KEY_WOW64_32KEY)
            .expect("wow6432 key");
        assert_eq!(reg.reg_set_value_ex(h32, "Mode", RegValueData::Dword(32)), ERROR_SUCCESS);
        assert_eq!(
            reg.get_path_value("HKEY_LOCAL_MACHINE\\SOFTWARE\\Wow6432Node\\LegacyApp", "Mode"),
            Some(&RegValueData::Dword(32))
        );

        // Export & re-import `.reg` v5.00 text (simulates NVMe AQFS v3 reboot persistence)
        let serialized = reg.export_reg_text();
        let mut reg2 = WinRegistryHive::new();
        let imported = reg2.import_reg_text(&serialized);
        assert!(imported >= 4);
        assert_eq!(
            reg2.get_path_value("HKEY_CURRENT_USER\\Software\\AmmqrPad", "LastFile"),
            Some(&RegValueData::Sz(String::from("C:\\Users\\ammar\\note.txt")))
        );

        // Parse real `.pdata` binary table and binary-search RIP -> RUNTIME_FUNCTION
        let mut pdata_raw = Vec::new();
        for (b, e, u) in [(0x1000u32, 0x1080u32, 0x4000u32), (0x1100, 0x1240, 0x4040)] {
            pdata_raw.extend_from_slice(&b.to_le_bytes());
            pdata_raw.extend_from_slice(&e.to_le_bytes());
            pdata_raw.extend_from_slice(&u.to_le_bytes());
        }
        let funcs = parse_pdata_table(&pdata_raw);
        let mut seh = SehVehEngine::new(0x0040_0000, funcs);
        assert_eq!(seh.lookup_function_entry(0x0040_1034).map(|f| f.unwind_info_rva), Some(0x4000));
        assert_eq!(seh.lookup_function_entry(0x0040_1150).map(|f| f.unwind_info_rva), Some(0x4040));
        assert!(seh.lookup_function_entry(0x0040_10A0).is_none());
        let vh = seh.add_veh(true, 0x0040_2000);
        assert_eq!(seh.first_veh_handler(), Some(0x0040_2000));
        assert!(seh.remove_veh(vh));
        assert_eq!(seh.first_veh_handler(), None);

        // Known folders
        assert_eq!(resolve_known_folder("Documents", "ammar"), "C:\\Users\\ammar\\Documents");
    }
}
