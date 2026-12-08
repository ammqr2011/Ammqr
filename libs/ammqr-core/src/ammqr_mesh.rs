// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! **Ammqr Mesh — Zero-Configuration LAN Peer Discovery & File/Clipboard Sharing**
//! (`#![no_std]`, `0 unsafe`), ported cleanly from Ammqr OS v1 (`net/mesh.rs`).
//!
//! - UDP Port `7777`: Broadcast discovery beacons (`AQM1` wire header + hostname + TCP port + capabilities)
//! - TCP Port `7778`: Framed binary transfer protocol (`File` -> `/home/user/inbox/`, `Clipboard` -> Pasteboard)

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::Errno;

pub const MESH_UDP_PORT: u16 = 7777;
pub const MESH_TCP_PORT: u16 = 7778;
pub const MESH_BEACON_MAGIC: [u8; 4] = *b"AQM1";
pub const MESH_FRAME_MAGIC: [u8; 4] = *b"AQMF";
pub const PEER_TTL_MS: u64 = 15_000;
pub const MAX_MESH_PEERS: usize = 128;
pub const MAX_INBOX_FILES: usize = 64;
pub const MAX_MESH_PAYLOAD_BYTES: usize = 4 * 1024 * 1024;

/// Truncates a UTF-8 string to at most `max_bytes` on a valid UTF-8 character boundary.
fn truncate_utf8(s: &str, max_bytes: usize) -> &[u8] {
    if s.len() <= max_bytes {
        return s.as_bytes();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s.as_bytes()[..end]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MeshTransferKind {
    File = 1,
    Clipboard = 2,
    Ping = 3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshPeer {
    pub ip: [u8; 4],
    pub tcp_port: u16,
    pub hostname: String,
    pub last_seen_ms: u64,
    pub caps_flags: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshFrame {
    pub kind: MeshTransferKind,
    pub sender: String,
    pub name: String,
    pub payload: Vec<u8>,
}

/// Encodes a UDP `7777` `AQM1` LAN discovery beacon.
pub fn encode_beacon(hostname: &str, tcp_port: u16, caps_flags: u32) -> Vec<u8> {
    let hb = truncate_utf8(hostname, 63);
    let hlen = hb.len() as u8;
    let mut out = Vec::with_capacity(11 + hb.len());
    out.extend_from_slice(&MESH_BEACON_MAGIC);
    out.extend_from_slice(&tcp_port.to_le_bytes());
    out.extend_from_slice(&caps_flags.to_le_bytes());
    out.push(hlen);
    out.extend_from_slice(hb);
    out
}

/// Decodes a UDP `7777` `AQM1` discovery beacon.
pub fn decode_beacon(raw: &[u8]) -> Result<(String, u16, u32), Errno> {
    if raw.len() < 11 || raw[0..4] != MESH_BEACON_MAGIC {
        return Err(Errno::Inval);
    }
    let port = u16::from_le_bytes([raw[4], raw[5]]);
    let caps = u32::from_le_bytes([raw[6], raw[7], raw[8], raw[9]]);
    let hlen = raw[10] as usize;
    if raw.len() < 11 + hlen {
        return Err(Errno::Inval);
    }
    let host = core::str::from_utf8(&raw[11..11 + hlen])
        .map_err(|_| Errno::Inval)?
        .to_string();
    Ok((host, port, caps))
}

impl MeshFrame {
    pub fn encode(&self) -> Vec<u8> {
        let sb = truncate_utf8(&self.sender, 63);
        let nb = truncate_utf8(&self.name, 127);
        let slen = sb.len() as u8;
        let nlen = nb.len() as u8;
        let plen = self.payload.len() as u32;
        let mut out = Vec::with_capacity(11 + sb.len() + nb.len() + self.payload.len());
        out.extend_from_slice(&MESH_FRAME_MAGIC);
        out.push(self.kind as u8);
        out.push(slen);
        out.push(nlen);
        out.extend_from_slice(&plen.to_le_bytes());
        out.extend_from_slice(sb);
        out.extend_from_slice(nb);
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self, Errno> {
        if raw.len() < 11 || raw[0..4] != MESH_FRAME_MAGIC {
            return Err(Errno::Inval);
        }
        let kind = match raw[4] {
            1 => MeshTransferKind::File,
            2 => MeshTransferKind::Clipboard,
            3 => MeshTransferKind::Ping,
            _ => return Err(Errno::Inval),
        };
        let slen = raw[5] as usize;
        let nlen = raw[6] as usize;
        let plen = u32::from_le_bytes([raw[7], raw[8], raw[9], raw[10]]) as usize;
        let total = 11usize
            .checked_add(slen)
            .and_then(|v| v.checked_add(nlen))
            .and_then(|v| v.checked_add(plen))
            .ok_or(Errno::Inval)?;
        if raw.len() < total {
            return Err(Errno::Inval);
        }
        let sender = core::str::from_utf8(&raw[11..11 + slen])
            .map_err(|_| Errno::Inval)?
            .to_string();
        let name = core::str::from_utf8(&raw[11 + slen..11 + slen + nlen])
            .map_err(|_| Errno::Inval)?
            .to_string();
        let payload = raw[11 + slen + nlen..total].to_vec();
        Ok(Self {
            kind,
            sender,
            name,
            payload,
        })
    }
}

/// Stateful Ammqr Mesh peer discovery & inbox router.
#[derive(Clone, Debug, Default)]
pub struct AmmqrMeshNode {
    pub local_hostname: String,
    pub peers: BTreeMap<[u8; 4], MeshPeer>,
    pub inbox_files: Vec<(String, Vec<u8>)>,
    pub last_clipboard: Option<Vec<u8>>,
}

impl AmmqrMeshNode {
    pub fn new(hostname: &str) -> Self {
        Self {
            local_hostname: String::from(hostname),
            peers: BTreeMap::new(),
            inbox_files: Vec::new(),
            last_clipboard: None,
        }
    }

    pub fn on_beacon(&mut self, src_ip: [u8; 4], raw: &[u8], now_ms: u64) -> Result<(), Errno> {
        let (hostname, tcp_port, caps_flags) = decode_beacon(raw)?;
        if hostname == self.local_hostname {
            return Ok(());
        }
        if !self.peers.contains_key(&src_ip) && self.peers.len() >= MAX_MESH_PEERS {
            // Evict the stalest peer before inserting a new one
            if let Some(oldest_ip) = self
                .peers
                .iter()
                .min_by_key(|(_, p)| p.last_seen_ms)
                .map(|(&ip, _)| ip)
            {
                self.peers.remove(&oldest_ip);
            }
        }
        self.peers.insert(
            src_ip,
            MeshPeer {
                ip: src_ip,
                tcp_port,
                hostname,
                last_seen_ms: now_ms,
                caps_flags,
            },
        );
        Ok(())
    }

    pub fn expire_stale_peers(&mut self, now_ms: u64) -> usize {
        let before = self.peers.len();
        self.peers
            .retain(|_, p| now_ms.saturating_sub(p.last_seen_ms) <= PEER_TTL_MS);
        before - self.peers.len()
    }

    pub fn receive_frame(&mut self, raw: &[u8]) -> Result<MeshTransferKind, Errno> {
        let frame = MeshFrame::decode(raw)?;
        if frame.payload.len() > MAX_MESH_PAYLOAD_BYTES {
            return Err(Errno::Inval);
        }
        match frame.kind {
            MeshTransferKind::File => {
                let raw_leaf = frame.name.rsplit(['/', '\\']).next().unwrap_or("");
                let clean = if raw_leaf.is_empty() || raw_leaf == "." || raw_leaf == ".." {
                    "unnamed.bin"
                } else {
                    raw_leaf
                };
                if self.inbox_files.len() >= MAX_INBOX_FILES {
                    self.inbox_files.remove(0);
                }
                self.inbox_files
                    .push((alloc::format!("/home/user/inbox/{clean}"), frame.payload));
            }
            MeshTransferKind::Clipboard => {
                self.last_clipboard = Some(frame.payload);
            }
            MeshTransferKind::Ping => {}
        }
        Ok(frame.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_beacon_discovery_expiry_and_file_clipboard_frames() {
        let mut node = AmmqrMeshNode::new("ammqr-desktop");
        let b = encode_beacon("ammqr-laptop", MESH_TCP_PORT, 0x07);
        node.on_beacon([192, 168, 1, 44], &b, 1000).unwrap();
        assert_eq!(node.peers.len(), 1);
        assert_eq!(node.peers[&[192, 168, 1, 44]].hostname, "ammqr-laptop");

        let f_file = MeshFrame {
            kind: MeshTransferKind::File,
            sender: String::from("ammqr-laptop"),
            name: String::from("../secret/report.md"),
            payload: b"MESH_SYNC_OK".to_vec(),
        }
        .encode();
        assert_eq!(node.receive_frame(&f_file).unwrap(), MeshTransferKind::File);
        assert_eq!(node.inbox_files[0].0, "/home/user/inbox/report.md");

        let f_clip = MeshFrame {
            kind: MeshTransferKind::Clipboard,
            sender: String::from("ammqr-laptop"),
            name: String::from("pasteboard"),
            payload: b"https://ammqr.org".to_vec(),
        }
        .encode();
        assert_eq!(node.receive_frame(&f_clip).unwrap(), MeshTransferKind::Clipboard);
        assert_eq!(node.last_clipboard.as_deref(), Some(b"https://ammqr.org".as_slice()));

        assert_eq!(node.expire_stale_peers(20_000), 1);
        assert!(node.peers.is_empty());

        // Regression: ".." or empty file name must sanitize to unnamed.bin, never escape inbox
        for bad in ["..", "foo/..", "bar\\..", "", "."] {
            let f = MeshFrame {
                kind: MeshTransferKind::File,
                sender: String::from("peer"),
                name: String::from(bad),
                payload: b"x".to_vec(),
            }
            .encode();
            node.receive_frame(&f).unwrap();
            assert_eq!(node.inbox_files.last().unwrap().0, "/home/user/inbox/unnamed.bin");
        }

        // Multi-byte UTF-8 hostnames/filenames longer than 63/127 bytes must truncate on char boundary
        let utf8_host = "ğ".repeat(40); // 80 UTF-8 bytes
        let b_utf8 = encode_beacon(&utf8_host, MESH_TCP_PORT, 0);
        let (dec_host, _, _) = decode_beacon(&b_utf8).unwrap();
        assert!(dec_host.len() <= 63 && dec_host.chars().all(|c| c == 'ğ'));
    }
}
