// SPDX-License-Identifier: GPL-3.0-only

//! Structured kernel logger with atomic sequence counters, severity tags, and a
//! zero-heap `try_lock` in-memory `dmesg` ring buffer (`128` entries).
//! Safe to invoke from the first boot instruction, IRQ handlers, and panic paths.

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicU64, Ordering};

use ammqr_abi::LogLevel;
use ammqr_hal::sync::IrqLock;

const DMESG_CAP: usize = 128;
const LINE_MAX: usize = 160;

static LOG_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct LogEntry {
    seq: u64,
    len: u8,
    text: [u8; LINE_MAX],
}

impl LogEntry {
    const EMPTY: Self = Self {
        seq: 0,
        len: 0,
        text: [0; LINE_MAX],
    };

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.text[..self.len as usize]).unwrap_or("")
    }
}

struct DmesgRing {
    entries: [LogEntry; DMESG_CAP],
    head: usize,
    count: usize,
}

impl DmesgRing {
    const EMPTY: Self = Self {
        entries: [LogEntry::EMPTY; DMESG_CAP],
        head: 0,
        count: 0,
    };

    fn push(&mut self, seq: u64, bytes: &[u8]) {
        let mut entry = LogEntry {
            seq,
            len: bytes.len().min(LINE_MAX) as u8,
            text: [0; LINE_MAX],
        };
        entry.text[..entry.len as usize].copy_from_slice(&bytes[..entry.len as usize]);
        self.entries[self.head] = entry;
        self.head = (self.head + 1) % DMESG_CAP;
        if self.count < DMESG_CAP {
            self.count += 1;
        }
    }
}

static DMESG_RING: IrqLock<DmesgRing> = IrqLock::new(DmesgRing::EMPTY);

struct FixedBuf {
    buf: [u8; LINE_MAX],
    len: usize,
}

impl FixedBuf {
    fn new() -> Self {
        Self {
            buf: [0; LINE_MAX],
            len: 0,
        }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl Write for FixedBuf {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let rem = LINE_MAX.saturating_sub(self.len);
        if rem == 0 {
            return Ok(());
        }
        let mut take = rem.min(s.len());
        while take > 0 && !s.is_char_boundary(take) {
            take -= 1;
        }
        self.buf[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

pub fn log(level: LogLevel, subsys: &str, args: fmt::Arguments<'_>) {
    let seq = LOG_SEQ.fetch_add(1, Ordering::Relaxed);
    let ts = ammqr_hal::read_timestamp();
    let mut line = FixedBuf::new();
    let _ = write!(
        line,
        "[{:04}][{}][{:<6}][ts={:#012x}] {}",
        seq,
        level.tag(),
        subsys,
        ts & 0xFFFF_FFFF_FFFF,
        args
    );
    if let Some(mut ring) = DMESG_RING.try_lock() {
        ring.push(seq, line.as_bytes());
    }
    let rendered = core::str::from_utf8(line.as_bytes()).unwrap_or("");
    ammqr_hal::serial_print(format_args!("{}\n", rendered));
}

pub fn count() -> u64 {
    LOG_SEQ.load(Ordering::Relaxed)
}

/// Returns a chronological snapshot of the kernel `dmesg` ring buffer.
pub fn snapshot_dmesg() -> Vec<String> {
    let Some(ring) = DMESG_RING.try_lock() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(ring.count);
    let start = if ring.count < DMESG_CAP { 0 } else { ring.head };
    for i in 0..ring.count {
        let idx = (start + i) % DMESG_CAP;
        let e = &ring.entries[idx];
        let _ = e.seq;
        out.push(String::from(e.as_str()));
    }
    out
}

/// Zero-allocation serial dump of the last `max_lines` kernel log entries during panic.
pub fn dump_recent_panic(max_lines: usize) {
    let Some(ring) = DMESG_RING.try_lock() else {
        return;
    };
    if ring.count == 0 || max_lines == 0 {
        return;
    }
    let show = ring.count.min(max_lines);
    let oldest = if ring.count < DMESG_CAP { 0 } else { ring.head };
    let skip = ring.count - show;
    ammqr_hal::panic_serial_print(format_args!("Recent kernel dmesg (last {} lines):\n", show));
    for i in 0..show {
        let idx = (oldest + skip + i) % DMESG_CAP;
        ammqr_hal::panic_serial_print(format_args!("  {}\n", ring.entries[idx].as_str()));
    }
}
