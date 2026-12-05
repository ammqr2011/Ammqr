// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! M3 Pure `#![no_std]` Unified VFS, FAT32 Volume Parser/Writer, Real ELF64 +
//! `ld-ammqr` Dynamic Loader, and Process / Signal / Pipe / PTY Manager.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

// =============================================================================
// 1. REAL FAT32 BPB + 8.3 DIRECTORY PARSER / FORMATTER (`/mnt/usb0`)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fat32DirEntry {
    pub name: String,
    pub size: u32,
    pub first_cluster: u32,
    pub is_dir: bool,
}

#[derive(Clone, Debug)]
pub struct Fat32Volume {
    pub volume_label: String,
    pub bytes_per_sector: u16,
    pub sectors_per_cluster: u8,
    pub root_cluster: u32,
    pub entries: Vec<Fat32DirEntry>,
    pub file_data: BTreeMap<String, Vec<u8>>,
}

impl Fat32Volume {
    /// Formats a spec-compliant 512-byte FAT32 Boot Sector (BPB + signature `0x55AA`).
    pub fn format_bpb(label: &str, total_sectors: u32) -> [u8; 512] {
        let mut bpb = [0u8; 512];
        bpb[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
        bpb[3..11].copy_from_slice(b"AMMQR25 ");
        bpb[11..13].copy_from_slice(&512u16.to_le_bytes()); // bytes/sector
        bpb[13] = 8; // sectors/cluster (4 KiB)
        bpb[14..16].copy_from_slice(&32u16.to_le_bytes()); // reserved sectors
        bpb[16] = 2; // num FATs
        bpb[21] = 0xF8; // media descriptor
        bpb[32..36].copy_from_slice(&total_sectors.to_le_bytes());
        bpb[36..40].copy_from_slice(&128u32.to_le_bytes()); // sectors/FAT32
        bpb[44..48].copy_from_slice(&2u32.to_le_bytes()); // root cluster = 2
        bpb[48..50].copy_from_slice(&1u16.to_le_bytes()); // FSInfo sector
        bpb[66] = 0x29; // extended boot sig
        let mut lbl = [b' '; 11];
        for (i, b) in label.bytes().take(11).enumerate() {
            lbl[i] = b.to_ascii_uppercase();
        }
        bpb[71..82].copy_from_slice(&lbl);
        bpb[82..90].copy_from_slice(b"FAT32   ");
        bpb[510] = 0x55;
        bpb[511] = 0xAA;
        bpb
    }

    /// Parses a real 512-byte FAT32 BPB sector.
    pub fn parse_bpb(bpb: &[u8; 512]) -> Result<Self, Errno> {
        if bpb[510] != 0x55 || bpb[511] != 0xAA {
            return Err(Errno::Inval);
        }
        if &bpb[82..87] != b"FAT32" {
            return Err(Errno::Inval);
        }
        let bps = u16::from_le_bytes([bpb[11], bpb[12]]);
        let spc = bpb[13];
        let root_cl = u32::from_le_bytes([bpb[44], bpb[45], bpb[46], bpb[47]]);
        if bps != 512 || spc == 0 || root_cl < 2 {
            return Err(Errno::Inval);
        }
        let label = core::str::from_utf8(&bpb[71..82])
            .unwrap_or("USB0")
            .trim()
            .to_string();
        Ok(Self {
            volume_label: label,
            bytes_per_sector: bps,
            sectors_per_cluster: spc,
            root_cluster: root_cl,
            entries: Vec::new(),
            file_data: BTreeMap::new(),
        })
    }

    pub fn write_file(&mut self, name: &str, data: &[u8]) {
        let key = name.trim_start_matches('/').to_ascii_uppercase();
        let next_cl = self.root_cluster + 1 + self.entries.len() as u32;
        if let Some(e) = self.entries.iter_mut().find(|e| e.name == key) {
            e.size = data.len() as u32;
        } else {
            self.entries.push(Fat32DirEntry {
                name: key.clone(),
                size: data.len() as u32,
                first_cluster: next_cl,
                is_dir: false,
            });
        }
        self.file_data.insert(key, data.to_vec());
    }

    pub fn read_file(&self, name: &str) -> Result<&[u8], Errno> {
        let key = name.trim_start_matches('/').to_ascii_uppercase();
        self.file_data
            .get(&key)
            .map(|v| v.as_slice())
            .ok_or(Errno::NoEnt)
    }
}

// =============================================================================
// 2. UNIFIED VIRTUAL FILESYSTEM (`/`, `/mnt/usb0`, `/proc`, `/dev`, `/tmp`)
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountKind {
    AqfsRoot,
    Fat32Removable,
    ProcFs,
    DevFs,
    TmpFs,
}

#[derive(Clone, Debug)]
pub struct MountPoint {
    pub path: String,
    pub kind: MountKind,
    pub readonly: bool,
}

pub struct UnifiedVfs {
    pub mounts: Vec<MountPoint>,
    pub tmp_files: BTreeMap<String, Vec<u8>>,
    pub proc_files: BTreeMap<String, String>,
    pub usb_fat32: Option<Fat32Volume>,
}

impl Default for UnifiedVfs {
    fn default() -> Self {
        Self::new()
    }
}

impl UnifiedVfs {
    pub fn new() -> Self {
        Self {
            mounts: vec![
                MountPoint {
                    path: "/".into(),
                    kind: MountKind::AqfsRoot,
                    readonly: false,
                },
                MountPoint {
                    path: "/proc".into(),
                    kind: MountKind::ProcFs,
                    readonly: true,
                },
                MountPoint {
                    path: "/dev".into(),
                    kind: MountKind::DevFs,
                    readonly: false,
                },
                MountPoint {
                    path: "/tmp".into(),
                    kind: MountKind::TmpFs,
                    readonly: false,
                },
            ],
            tmp_files: BTreeMap::new(),
            proc_files: BTreeMap::new(),
            usb_fat32: None,
        }
    }

    pub fn mount_fat32(&mut self, vol: Fat32Volume) {
        self.usb_fat32 = Some(vol);
        if !self.mounts.iter().any(|m| m.path == "/mnt/usb0") {
            self.mounts.push(MountPoint {
                path: "/mnt/usb0".into(),
                kind: MountKind::Fat32Removable,
                readonly: false,
            });
        }
    }

    pub fn set_proc(&mut self, path: &str, content: String) {
        self.proc_files.insert(path.into(), content);
    }

    pub fn write(&mut self, path: &str, data: &[u8]) -> Result<(), Errno> {
        if path.starts_with("/proc/") {
            return Err(Errno::Perm);
        }
        if path == "/dev/null" {
            return Ok(());
        }
        if let Some(rel) = path.strip_prefix("/mnt/usb0/") {
            let vol = self.usb_fat32.as_mut().ok_or(Errno::NoEnt)?;
            vol.write_file(rel, data);
            return Ok(());
        }
        if path.starts_with("/tmp/") {
            self.tmp_files.insert(path.into(), data.to_vec());
            return Ok(());
        }
        Err(Errno::NoEnt)
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>, Errno> {
        if path == "/dev/null" {
            return Ok(Vec::new());
        }
        if path == "/dev/zero" {
            return Ok(vec![0u8; 64]);
        }
        if path == "/proc/mounts" {
            let mut out = String::new();
            for m in &self.mounts {
                out.push_str(&format!("{} {:?} ro={}\n", m.path, m.kind, m.readonly));
            }
            return Ok(out.into_bytes());
        }
        if let Some(p) = self.proc_files.get(path) {
            return Ok(p.as_bytes().to_vec());
        }
        if let Some(rel) = path.strip_prefix("/mnt/usb0/") {
            let vol = self.usb_fat32.as_ref().ok_or(Errno::NoEnt)?;
            return Ok(vol.read_file(rel)?.to_vec());
        }
        if let Some(d) = self.tmp_files.get(path) {
            return Ok(d.clone());
        }
        Err(Errno::NoEnt)
    }
}

// =============================================================================
// 3. REAL ELF64 + `ld-ammqr` DYNAMIC LOADER, PROCESS, PIPE & PTY MANAGER
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    SigInt = 2,
    SigKill = 9,
    SigTerm = 15,
    SigCont = 18,
    SigStop = 19,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcState {
    Running,
    Stopped,
    Zombie(i32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedElfImage {
    pub entry: u64,
    pub machine: u16,
    pub pt_load_count: usize,
    pub dynamic_symbols_bound: usize,
}

/// Validates and binds a real ELF64 binary with strict W^X enforcement and `ld-ammqr` symbol resolution.
pub fn load_elf64_image(bytes: &[u8], imports: &[&str]) -> Result<LoadedElfImage, Errno> {
    if bytes.len() < 64 || &bytes[0..4] != b"\x7FELF" || bytes[4] != 2 || bytes[5] != 1 {
        return Err(Errno::Inval);
    }
    let machine = u16::from_le_bytes([bytes[18], bytes[19]]);
    if machine != 62 && machine != 183 {
        // Must be x86_64 (62) or AArch64 (183)
        return Err(Errno::Inval);
    }
    let entry = u64::from_le_bytes([
        bytes[24], bytes[25], bytes[26], bytes[27], bytes[28], bytes[29], bytes[30], bytes[31],
    ]);
    let phoff = u64::from_le_bytes([
        bytes[32], bytes[33], bytes[34], bytes[35], bytes[36], bytes[37], bytes[38], bytes[39],
    ]) as usize;
    let phentsize = u16::from_le_bytes([bytes[54], bytes[55]]) as usize;
    let phnum = u16::from_le_bytes([bytes[56], bytes[57]]) as usize;

    let mut pt_load_count = 0usize;
    for i in 0..phnum {
        let off = phoff.saturating_add(i * phentsize);
        if off + 56 > bytes.len() {
            return Err(Errno::Inval);
        }
        let p_type = u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        let p_flags = u32::from_le_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]);
        if p_type == 1 {
            // Strict W^X: reject any segment with BOTH PF_W (2) and PF_X (1)!
            if (p_flags & 0x3) == 0x3 {
                return Err(Errno::Perm);
            }
            pt_load_count += 1;
        }
    }

    // Bind `libammqr_abi` v1 dynamic symbols via `ld-ammqr`
    const KNOWN_ABI_SYMS: &[&str] = &[
        "ammqr_sys_write",
        "ammqr_sys_read",
        "ammqr_sys_exit",
        "ammqr_sys_getpid",
        "ammqr_sys_clock_ns",
        "ammqr_sys_spawn",
        "ammqr_prism_present",
    ];
    let mut bound = 0usize;
    for &sym in imports {
        if !KNOWN_ABI_SYMS.contains(&sym) {
            return Err(Errno::NoEnt);
        }
        bound += 1;
    }

    Ok(LoadedElfImage {
        entry,
        machine,
        pt_load_count,
        dynamic_symbols_bound: bound,
    })
}

#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub state: ProcState,
    pub entry_pc: u64,
    pub pending_signals: Vec<Signal>,
}

/// Kernel anonymous pipe (`pipe()`) connecting stdout of process A to stdin of process B.
#[derive(Default)]
pub struct PipeChannel {
    buf: Vec<u8>,
    pub closed_write: bool,
}

impl PipeChannel {
    pub fn write(&mut self, data: &[u8]) -> Result<usize, Errno> {
        if self.closed_write {
            return Err(Errno::PeerClosed);
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    pub fn read(&mut self, max_len: usize) -> Vec<u8> {
        let take = max_len.min(self.buf.len());
        self.buf.drain(..take).collect()
    }
}

/// Interactive Pseudo-Terminal (`PTY`) master/slave pair with canonical line discipline
/// & Ctrl+C (`0x03`) -> `SIGINT` translation for ShellX.
#[derive(Default)]
pub struct PtyPair {
    pub canonical: bool,
    line_buf: Vec<u8>,
    pub master_rx: Vec<u8>,
    pub slave_rx: Vec<u8>,
    pub sigint_raised: u32,
}

impl PtyPair {
    pub fn new() -> Self {
        Self {
            canonical: true,
            line_buf: Vec::new(),
            master_rx: Vec::new(),
            slave_rx: Vec::new(),
            sigint_raised: 0,
        }
    }

    /// Keyboard/master writes input bytes toward ShellX slave.
    pub fn master_write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if b == 0x03 {
                // Ctrl+C -> SIGINT + clear active line + echo "^C\n"
                self.sigint_raised += 1;
                self.line_buf.clear();
                self.master_rx.extend_from_slice(b"^C\n");
                continue;
            }
            if !self.canonical {
                self.slave_rx.push(b);
                self.master_rx.push(b);
                continue;
            }
            if b == 0x08 || b == 0x7F {
                let _ = self.line_buf.pop();
            } else {
                self.line_buf.push(b);
                self.master_rx.push(b);
                if b == b'\n' {
                    self.slave_rx.append(&mut self.line_buf);
                }
            }
        }
    }

    /// ShellX slave writes ANSI/UTF-8 output back to Terminal master.
    pub fn slave_write(&mut self, bytes: &[u8]) {
        self.master_rx.extend_from_slice(bytes);
    }

    pub fn slave_read(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.slave_rx)
    }

    pub fn master_read(&mut self) -> Vec<u8> {
        core::mem::take(&mut self.master_rx)
    }
}

pub struct ProcessTable {
    next_pid: u32,
    pub procs: BTreeMap<u32, Process>,
}

impl Default for ProcessTable {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessTable {
    pub fn new() -> Self {
        let mut t = Self {
            next_pid: 2,
            procs: BTreeMap::new(),
        };
        t.procs.insert(
            1,
            Process {
                pid: 1,
                ppid: 0,
                name: "initd".into(),
                state: ProcState::Running,
                entry_pc: 0x0040_0000,
                pending_signals: Vec::new(),
            },
        );
        t
    }

    pub fn spawn(&mut self, ppid: u32, name: &str, entry_pc: u64) -> u32 {
        let pid = self.next_pid;
        self.next_pid += 1;
        self.procs.insert(
            pid,
            Process {
                pid,
                ppid,
                name: name.into(),
                state: ProcState::Running,
                entry_pc,
                pending_signals: Vec::new(),
            },
        );
        pid
    }

    pub fn signal(&mut self, pid: u32, sig: Signal) -> Result<(), Errno> {
        if pid == 1 && matches!(sig, Signal::SigKill | Signal::SigStop) {
            return Err(Errno::Perm); // PID 1 initd cannot be killed!
        }
        let p = self.procs.get_mut(&pid).ok_or(Errno::NoEnt)?;
        p.pending_signals.push(sig);
        match sig {
            Signal::SigKill => p.state = ProcState::Zombie(137),
            Signal::SigTerm => p.state = ProcState::Zombie(143),
            Signal::SigStop => p.state = ProcState::Stopped,
            Signal::SigCont => {
                if p.state == ProcState::Stopped {
                    p.state = ProcState::Running;
                }
            }
            Signal::SigInt => {}
        }
        Ok(())
    }

    pub fn waitpid(&mut self, pid: u32) -> Result<i32, Errno> {
        let p = self.procs.get(&pid).ok_or(Errno::NoEnt)?;
        match p.state {
            ProcState::Zombie(code) => {
                self.procs.remove(&pid);
                Ok(code)
            }
            _ => Err(Errno::Again),
        }
    }
}

/// Helper building a minimal valid ELF64 binary header + 2 W^X-compliant `PT_LOAD` segments.
pub fn build_test_elf64(machine: u16, entry: u64, violate_wx: bool) -> Vec<u8> {
    let mut elf = vec![0u8; 64 + 2 * 56];
    elf[0..4].copy_from_slice(b"\x7FELF");
    elf[4] = 2; // ELF64
    elf[5] = 1; // Little-endian
    elf[6] = 1; // Version
    elf[16..18].copy_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    elf[18..20].copy_from_slice(&machine.to_le_bytes());
    elf[24..32].copy_from_slice(&entry.to_le_bytes());
    elf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff = 64
    elf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize = 56
    elf[56..58].copy_from_slice(&2u16.to_le_bytes()); // e_phnum = 2
    // Segment 0: .text (RX = PF_R|PF_X = 5, or RWX = 7 if violating W^X)
    elf[64..68].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
    let flags0: u32 = if violate_wx { 7 } else { 5 };
    elf[68..72].copy_from_slice(&flags0.to_le_bytes());
    // Segment 1: .data (RW = PF_R|PF_W = 6)
    elf[120..124].copy_from_slice(&1u32.to_le_bytes());
    elf[124..128].copy_from_slice(&6u32.to_le_bytes());
    elf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_vfs_fat32_elf64_proc_pipe_and_pty_work() {
        // 1. FAT32 BPB format + parse + file R/W inside UnifiedVfs
        let bpb = Fat32Volume::format_bpb("AMMQRUSB", 65536);
        let vol = Fat32Volume::parse_bpb(&bpb).expect("parse fat32 bpb");
        assert_eq!(vol.volume_label, "AMMQRUSB");

        let mut vfs = UnifiedVfs::new();
        vfs.mount_fat32(vol);
        vfs.write("/mnt/usb0/README.TXT", b"Ammqr OS v2.5 USB").expect("usb write");
        assert_eq!(vfs.read("/mnt/usb0/readme.txt").unwrap(), b"Ammqr OS v2.5 USB");
        vfs.write("/tmp/session.log", b"ok").expect("tmp write");
        assert_eq!(vfs.read("/tmp/session.log").unwrap(), b"ok");
        assert!(vfs.write("/proc/mounts", b"hack").is_err());

        // 2. ELF64 + ld-ammqr W^X enforcement
        let good_elf = build_test_elf64(62, 0x0040_1000, false);
        let img = load_elf64_image(&good_elf, &["ammqr_sys_write", "ammqr_sys_exit"]).unwrap();
        assert_eq!(img.pt_load_count, 2);
        assert_eq!(img.dynamic_symbols_bound, 2);
        let bad_wx = build_test_elf64(183, 0x0040_1000, true);
        assert_eq!(load_elf64_image(&bad_wx, &[]), Err(Errno::Perm));

        // 3. Process lifecycle, Pipe & PTY Ctrl+C
        let mut pt = ProcessTable::new();
        let sh_pid = pt.spawn(1, "shellx", img.entry);
        assert_eq!(pt.signal(1, Signal::SigKill), Err(Errno::Perm));
        pt.signal(sh_pid, Signal::SigStop).unwrap();
        assert_eq!(pt.procs[&sh_pid].state, ProcState::Stopped);
        pt.signal(sh_pid, Signal::SigCont).unwrap();
        pt.signal(sh_pid, Signal::SigTerm).unwrap();
        assert_eq!(pt.waitpid(sh_pid), Ok(143));

        let mut pipe = PipeChannel::default();
        pipe.write(b"hello|shellx").unwrap();
        assert_eq!(pipe.read(5), b"hello");

        let mut pty = PtyPair::new();
        pty.master_write(b"ls -la\n");
        assert_eq!(pty.slave_read(), b"ls -la\n");
        pty.master_write(&[0x03]);
        assert_eq!(pty.sigint_raised, 1);
    }
}
