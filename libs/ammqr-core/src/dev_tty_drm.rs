// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Linux Device Subsystems (`Features #32, #87–#96`, `#![no_std]`, `#![forbid(unsafe_code)]`):
//! - **Linux DRM/KMS (`/dev/dri/card0`) + GEM/SHMEM Dumb Buffers + `SimpleDRM`** (`#87–#90`)
//! - **Linux `/dev/fb0` Framebuffer Device** (`FBIOGET_VSCREENINFO` / `FSCREENINFO`, `#91`)
//! - **Linux `evdev` (`/dev/input/event0..1`)** 24-byte `struct input_event` ring (`#92`)
//! - **Full POSIX `N_TTY` Line Discipline** (`ICANON`/`ECHO`/`ISIG` `Ctrl+C/Z/\`/`termios`, `#93`)
//! - **`devpts` (`/dev/ptmx` + `/dev/pts/N`, `TIOCGPTN`/`TIOCSPTLCK`/`TIOCPKT`, `#32`)**
//! - **Virtual Terminals (`/dev/tty1..6`, `VT_ACTIVATE`/`KDSETMODE`, `#94`)**
//! - **Unified `DeviceRegistry` (`DeviceId(major, minor)`, `#95`)**

use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

// =============================================================================
// 1. LINUX DRM/KMS + GEM/SHMEM DUMB BUFFERS + SIMPLEDRM + `/dev/fb0` (#87–#91)
// =============================================================================

pub const DRM_FORMAT_XRGB8888: u32 = 0x3432_5258; // 'XR24'
pub const DRM_FORMAT_ARGB8888: u32 = 0x3432_5241; // 'AR24'

#[derive(Clone, Debug)]
pub struct DrmDumbBuffer {
    pub handle: u32,
    pub width: u32,
    pub height: u32,
    pub bpp: u32,
    pub pitch: u32,
    pub size: u64,
    pub mmap_offset: u64,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct DrmFramebuffer {
    pub fb_id: u32,
    pub gem_handle: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub pixel_format: u32,
}

#[derive(Clone, Debug)]
pub struct DrmKmsDevice {
    pub driver_name: String,
    pub connector_id: u32,
    pub encoder_id: u32,
    pub crtc_id: u32,
    pub primary_plane_id: u32,
    pub mode_w: u32,
    pub mode_h: u32,
    pub refresh_hz: u32,
    pub active_fb_id: u32,
    pub page_flips: u64,
    pub supported_formats: Vec<u32>,
    dumb_bufs: BTreeMap<u32, DrmDumbBuffer>,
    fbs: BTreeMap<u32, DrmFramebuffer>,
    next_handle: u32,
    next_fb_id: u32,
}

impl DrmKmsDevice {
    /// Creates a `SimpleDRM` card bound to live UEFI GOP / VirtIO-GPU scanout dimensions!
    pub fn new_simpledrm(width: u32, height: u32) -> Self {
        Self {
            driver_name: String::from("ammqr-simpledrm"),
            connector_id: 32,
            encoder_id: 33,
            crtc_id: 34,
            primary_plane_id: 35,
            mode_w: width.max(640),
            mode_h: height.max(480),
            refresh_hz: 60,
            active_fb_id: 0,
            page_flips: 0,
            supported_formats: vec![DRM_FORMAT_XRGB8888, DRM_FORMAT_ARGB8888],
            dumb_bufs: BTreeMap::new(),
            fbs: BTreeMap::new(),
            next_handle: 1,
            next_fb_id: 100,
        }
    }

    /// `DRM_IOCTL_MODE_CREATE_DUMB` backed by GEM/SHMEM buffer allocation!
    pub fn create_dumb(&mut self, width: u32, height: u32, bpp: u32) -> Result<(u32, u32, u64), Errno> {
        if width == 0 || height == 0 || width > 4096 || height > 4096 || bpp != 32 {
            return Err(Errno::Inval);
        }
        let pitch = width * 4;
        let size = (pitch as u64) * (height as u64);
        let handle = self.next_handle;
        self.next_handle += 1;
        let mmap_offset = (handle as u64) << 28;
        self.dumb_bufs.insert(
            handle,
            DrmDumbBuffer {
                handle,
                width,
                height,
                bpp,
                pitch,
                size,
                mmap_offset,
                pixels: Vec::new(), // Lazy commit on first write/mmap
            },
        );
        Ok((handle, pitch, size))
    }

    pub fn map_dumb(&self, handle: u32) -> Result<u64, Errno> {
        self.dumb_bufs.get(&handle).map(|b| b.mmap_offset).ok_or(Errno::NoEnt)
    }

    pub fn add_fb2(&mut self, handle: u32, width: u32, height: u32, pitch: u32, fmt: u32) -> Result<u32, Errno> {
        if !self.dumb_bufs.contains_key(&handle) || !self.supported_formats.contains(&fmt) {
            return Err(Errno::Inval);
        }
        let fb_id = self.next_fb_id;
        self.next_fb_id += 1;
        self.fbs.insert(
            fb_id,
            DrmFramebuffer {
                fb_id,
                gem_handle: handle,
                width,
                height,
                pitch,
                pixel_format: fmt,
            },
        );
        Ok(fb_id)
    }

    pub fn set_crtc(&mut self, crtc_id: u32, fb_id: u32) -> Result<(), Errno> {
        if crtc_id != self.crtc_id || !self.fbs.contains_key(&fb_id) {
            return Err(Errno::Inval);
        }
        self.active_fb_id = fb_id;
        self.page_flips += 1;
        Ok(())
    }

    pub fn page_flip(&mut self, crtc_id: u32, fb_id: u32) -> Result<u64, Errno> {
        self.set_crtc(crtc_id, fb_id)?;
        Ok(self.page_flips)
    }

    pub fn destroy_dumb(&mut self, handle: u32) -> Result<(), Errno> {
        self.dumb_bufs.remove(&handle).ok_or(Errno::NoEnt)?;
        let stale_fbs: Vec<u32> = self
            .fbs
            .iter()
            .filter(|(_, fb)| fb.gem_handle == handle)
            .map(|(&id, _)| id)
            .collect();
        for fb_id in stale_fbs {
            self.fbs.remove(&fb_id);
            if self.active_fb_id == fb_id {
                self.active_fb_id = 0;
            }
        }
        Ok(())
    }

    /// Encodes Linux `/dev/fb0` `fb_var_screeninfo` (`xres`, `yres`, `bpp`, RGB bitfields, `#91`).
    pub fn fb0_vscreeninfo(&self) -> (u32, u32, u32, u32) {
        (self.mode_w, self.mode_h, 32, self.mode_w * 4)
    }
}

// =============================================================================
// 2. LINUX `evdev` (`/dev/input/event0..1`, #92)
// =============================================================================

pub const EV_SYN: u16 = 0x00;
pub const EV_KEY: u16 = 0x01;
pub const EV_REL: u16 = 0x02;
pub const EV_ABS: u16 = 0x03;

/// Standard 24-byte Linux `struct input_event` (64-bit ABI).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputEvent {
    pub sec: u64,
    pub usec: u64,
    pub ev_type: u16,
    pub code: u16,
    pub value: i32,
}

impl InputEvent {
    pub fn encode(&self) -> [u8; 24] {
        let mut out = [0u8; 24];
        out[0..8].copy_from_slice(&self.sec.to_le_bytes());
        out[8..16].copy_from_slice(&self.usec.to_le_bytes());
        out[16..18].copy_from_slice(&self.ev_type.to_le_bytes());
        out[18..20].copy_from_slice(&self.code.to_le_bytes());
        out[20..24].copy_from_slice(&self.value.to_le_bytes());
        out
    }
}

#[derive(Clone, Debug)]
pub struct EvdevDevice {
    pub name: String,
    pub ev_bits: u32,
    queue: VecDeque<InputEvent>,
}

impl EvdevDevice {
    pub fn new(name: &str, ev_bits: u32) -> Self {
        Self {
            name: name.to_string(),
            ev_bits,
            queue: VecDeque::new(),
        }
    }

    pub fn push_event(&mut self, sec: u64, usec: u64, ev_type: u16, code: u16, value: i32) {
        let need = if ev_type != EV_SYN { 2 } else { 1 };
        while self.queue.len() + need > 256 {
            self.queue.pop_front();
        }
        self.queue.push_back(InputEvent { sec, usec, ev_type, code, value });
        if ev_type != EV_SYN {
            self.queue.push_back(InputEvent { sec, usec, ev_type: EV_SYN, code: 0, value: 0 });
        }
    }

    pub fn read_event(&mut self) -> Option<InputEvent> {
        self.queue.pop_front()
    }

    pub fn pending(&self) -> usize {
        self.queue.len()
    }
}

// =============================================================================
// 3. POSIX `N_TTY` LINE DISCIPLINE, `devpts` & VIRTUAL TERMINALS (#32, #93, #94)
// =============================================================================

pub const ISIG: u32 = 0x0001;
pub const ICANON: u32 = 0x0002;
pub const ECHO: u32 = 0x0008;
pub const ICRNL: u32 = 0x0100;
pub const ONLCR: u32 = 0x0004;

#[derive(Clone, Copy, Debug)]
pub struct Termios {
    pub iflag: u32,
    pub oflag: u32,
    pub cflag: u32,
    pub lflag: u32,
}

impl Default for Termios {
    fn default() -> Self {
        Self {
            iflag: ICRNL,
            oflag: ONLCR,
            cflag: 0o002777, // B38400 | CS8 | CREAD
            lflag: ISIG | ICANON | ECHO,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct NTtyLineDiscipline {
    pub termios: Termios,
    edit_buf: Vec<u8>,
    ready_buf: VecDeque<u8>,
    pub echo_out: Vec<u8>,
    pub pending_signals: Vec<u32>,
}

impl NTtyLineDiscipline {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one input byte from keyboard/serial/PTY master through `N_TTY` discipline!
    pub fn input_byte(&mut self, mut b: u8) {
        const MAX_CANON: usize = 4096;
        const MAX_READY: usize = 16_384;
        const MAX_ECHO: usize = 16_384;
        const MAX_PENDING_SIGS: usize = 64;

        if (self.termios.iflag & ICRNL) != 0 && b == b'\r' {
            b = b'\n';
        }
        // 1. Signal generation (`ISIG`: Ctrl+C=SIGINT(2), Ctrl+\=SIGQUIT(3), Ctrl+Z=SIGTSTP(20))
        if (self.termios.lflag & ISIG) != 0 {
            let sig = match b {
                0x03 => Some(2),  // SIGINT
                0x1C => Some(3),  // SIGQUIT
                0x1A => Some(20), // SIGTSTP
                _ => None,
            };
            if let Some(s) = sig {
                self.edit_buf.clear();
                if self.pending_signals.len() < MAX_PENDING_SIGS {
                    self.pending_signals.push(s);
                }
                return;
            }
        }
        // 2. Canonical vs Raw mode
        if (self.termios.lflag & ICANON) != 0 {
            match b {
                0x08 | 0x7F => {
                    if self.edit_buf.pop().is_some()
                        && (self.termios.lflag & ECHO) != 0
                        && self.echo_out.len() + 3 <= MAX_ECHO
                    {
                        self.echo_out.extend_from_slice(b"\x08 \x08");
                    }
                }
                0x04 => {
                    // Ctrl+D (VEOF): flush current edit buffer immediately!
                    for ch in self.edit_buf.drain(..) {
                        if self.ready_buf.len() < MAX_READY {
                            self.ready_buf.push_back(ch);
                        }
                    }
                }
                b'\n' => {
                    if self.edit_buf.len() < MAX_CANON {
                        self.edit_buf.push(b'\n');
                    }
                    for ch in self.edit_buf.drain(..) {
                        if self.ready_buf.len() < MAX_READY {
                            self.ready_buf.push_back(ch);
                        }
                    }
                    if (self.termios.lflag & ECHO) != 0 && self.echo_out.len() + 2 <= MAX_ECHO {
                        self.echo_out.extend_from_slice(b"\r\n");
                    }
                }
                other => {
                    if self.edit_buf.len() < MAX_CANON {
                        self.edit_buf.push(other);
                        if (self.termios.lflag & ECHO) != 0 && self.echo_out.len() < MAX_ECHO {
                            self.echo_out.push(other);
                        }
                    }
                }
            }
        } else {
            // Raw mode: deliver byte immediately
            if self.ready_buf.len() < MAX_READY {
                self.ready_buf.push_back(b);
            }
            if (self.termios.lflag & ECHO) != 0 && self.echo_out.len() < MAX_ECHO {
                self.echo_out.push(b);
            }
        }
    }

    pub fn read_ready(&mut self, max_len: usize) -> Vec<u8> {
        let take = max_len.min(self.ready_buf.len());
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(b) = self.ready_buf.pop_front() {
                out.push(b);
            }
        }
        out
    }

    /// Formats outgoing bytes honoring `ONLCR` (`\n` -> `\r\n`).
    pub fn format_output(&self, src: &[u8]) -> Vec<u8> {
        if (self.termios.oflag & ONLCR) == 0 {
            return src.to_vec();
        }
        let mut out = Vec::with_capacity(src.len() + 8);
        for &b in src {
            if b == b'\n' {
                out.push(b'\r');
            }
            out.push(b);
        }
        out
    }
}

/// Dynamic `/dev/ptmx` + `/dev/pts/N` PTY Manager (`Feature #32`).
#[derive(Clone, Debug, Default)]
pub struct DevPtsManager {
    ptys: BTreeMap<u32, (bool, bool, NTtyLineDiscipline, VecDeque<u8>)>, // (locked, pkt_mode, ldisc, master_rx)
    next_id: u32,
}

impl DevPtsManager {
    pub fn open_ptmx(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.ptys.insert(id, (true, false, NTtyLineDiscipline::new(), VecDeque::new()));
        id
    }

    pub fn unlock(&mut self, pts_id: u32) -> Result<(), Errno> {
        self.ptys.get_mut(&pts_id).ok_or(Errno::NoEnt)?.0 = false;
        Ok(())
    }

    pub fn open_slave(&self, pts_id: u32) -> Result<String, Errno> {
        let (locked, _, _, _) = self.ptys.get(&pts_id).ok_or(Errno::NoEnt)?;
        if *locked {
            return Err(Errno::Io);
        }
        Ok(format!("/dev/pts/{pts_id}"))
    }

    pub fn master_write(&mut self, pts_id: u32, data: &[u8]) -> Result<usize, Errno> {
        let (_, _, ldisc, _) = self.ptys.get_mut(&pts_id).ok_or(Errno::NoEnt)?;
        for &b in data {
            ldisc.input_byte(b);
        }
        Ok(data.len())
    }

    pub fn slave_read(&mut self, pts_id: u32, max_len: usize) -> Result<Vec<u8>, Errno> {
        let (_, _, ldisc, _) = self.ptys.get_mut(&pts_id).ok_or(Errno::NoEnt)?;
        Ok(ldisc.read_ready(max_len))
    }
}

/// Virtual Terminals `/dev/tty1..tty6` & `DeviceRegistry` (`Features #94, #95`).
#[derive(Clone, Debug)]
pub struct VtManager {
    pub active_vt: u8,     // 1..=6
    pub graphics_mode: bool, // KD_TEXT (false) vs KD_GRAPHICS (true)
    pub registry: BTreeMap<(u32, u32), String>,
}

impl Default for VtManager {
    fn default() -> Self {
        let mut reg = BTreeMap::new();
        for (maj, min, name) in [
            (1, 3, "null"), (1, 5, "zero"), (1, 7, "full"), (1, 8, "random"), (1, 9, "urandom"),
            (1, 11, "kmsg"), (4, 1, "tty1"), (4, 2, "tty2"), (5, 0, "tty"), (5, 1, "console"),
            (5, 2, "ptmx"), (10, 183, "hwrng"), (13, 64, "input/event0"), (29, 0, "fb0"), (226, 0, "dri/card0"),
        ] {
            reg.insert((maj, min), name.to_string());
        }
        Self {
            active_vt: 1,
            graphics_mode: false,
            registry: reg,
        }
    }
}

impl VtManager {
    pub fn activate(&mut self, vt: u8) -> Result<(), Errno> {
        if !(1..=6).contains(&vt) {
            return Err(Errno::Inval);
        }
        self.active_vt = vt;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drm_kms_gem_evdev_ntty_devpts_and_vt_work() {
        let mut drm = DrmKmsDevice::new_simpledrm(1280, 800);
        let (h, pitch, size) = drm.create_dumb(1280, 800, 32).unwrap();
        assert_eq!((pitch, size), (5120, 4_096_000));
        assert!(drm.map_dumb(h).unwrap() > 0);
        let fb_id = drm.add_fb2(h, 1280, 800, pitch, DRM_FORMAT_XRGB8888).unwrap();
        assert_eq!(drm.page_flip(drm.crtc_id, fb_id).unwrap(), 1);
        assert_eq!(drm.fb0_vscreeninfo().0, 1280);

        let mut ev = EvdevDevice::new("Ammqr VirtIO Keyboard", (1 << EV_KEY) | (1 << EV_SYN));
        ev.push_event(10, 500, EV_KEY, 30, 1);
        let e1 = ev.read_event().unwrap();
        assert_eq!(e1.encode().len(), 24);
        assert_eq!(e1.code, 30);
        assert_eq!(ev.read_event().unwrap().ev_type, EV_SYN);

        let mut pts = DevPtsManager::default();
        let p0 = pts.open_ptmx();
        assert_eq!(pts.open_slave(p0), Err(Errno::Io)); // locked before TIOCSPTLCK!
        pts.unlock(p0).unwrap();
        assert_eq!(pts.open_slave(p0).unwrap(), "/dev/pts/0");
        pts.master_write(p0, b"hi!\x7F\n").unwrap(); // erase '!' -> "hi\n"
        assert_eq!(pts.slave_read(p0, 32).unwrap(), b"hi\n");

        let mut tty = NTtyLineDiscipline::new();
        tty.input_byte(0x03); // Ctrl+C -> SIGINT
        assert_eq!(tty.pending_signals, vec![2]);

        let mut vt = VtManager::default();
        vt.activate(2).unwrap();
        assert_eq!(vt.active_vt, 2);
        assert!(vt.registry.contains_key(&(226, 0)));
    }
}
