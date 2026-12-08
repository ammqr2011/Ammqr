// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Ammqr OS v1.0 — Zero-Unsafe Bare-Metal Live Internet Stack (`#![forbid(unsafe_code)]`).
//!
//! Drives the audited VirtIO-Net / Intel e1000 DMA NIC directly to provide:
//! - Live 4-way DHCP (`Discover -> Offer -> Request -> Ack`)
//! - Live ARP resolution & automatic ARP responder
//! - Live RFC 792 ICMP Echo responder & `icmp_ping` RTT probe
//! - Live RFC 1035 UDP DNS resolver with bounded TTL cache (`10.0.2.3:53`)
//! - Live stateful RFC 9293 TCP (`SynReceived`, WSOPT, backlog, RST) + UDP socket table
//! - Live RFC 8446 TLS 1.3 (`X25519` + `ChaCha20-Poly1305`) + X.509 SAN/time validation
//! - Live chunked & streaming HTTPS + RFC 8032 Ed25519 verification of `ammqr.org` OTA manifests & `.aqp` v2 packages

use alloc::collections::{BTreeMap, VecDeque};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ammqr_abi::{ArchId, LogLevel};
use ammqr_core::alchemy::hex_sha256;
use ammqr_core::crypto_ec::{decode_hex_array, verify_ed25519};
use ammqr_core::http::{
    CookieJar, HttpMethod, HttpResponse, build_http_get, build_http_request, extract_json_object_raw,
    extract_json_str, extract_json_u64, http_response_is_complete, parse_http_response,
    resolve_redirect_location,
};
use ammqr_core::lockdep::LockClass;
use ammqr_core::netstack::{
    ETH_TYPE_IPV4, IP_PROTO_ICMP, IP_PROTO_TCP, IP_PROTO_UDP, Ipv4Addr, MacAddr, TCP_ACK, TCP_FIN,
    TCP_PSH, TCP_RST, TCP_SYN, build_arp_reply, build_arp_request, build_dhcp_discover_frame,
    build_dhcp_request_frame, build_dns_query, build_ethernet, build_ipv4, build_udp_checked,
    internet_checksum, parse_arp_packet, parse_dhcp_offer, parse_dns_a_response, parse_ipv4_frame,
    parse_tcp_segment, parse_udp_datagram, tcp_ipv4_checksum,
};
use ammqr_core::tls13::{Tls13Client, X509LeafInfo};
use ammqr_hal::boot::BootInfo;
use ammqr_hal::{e1000, virtio};

/// Unified safe NIC transmit helper (VirtIO-Net primary, Intel `e1000`/`e1000e` bare-metal fallback).
fn hw_net_tx(frame: &[u8]) -> bool {
    if virtio::net_info().present {
        virtio::net_tx_frame(frame)
    } else if e1000::info().present {
        e1000::tx_frame(frame)
    } else {
        false
    }
}

/// Unified safe NIC receive poll helper (VirtIO-Net primary, Intel `e1000`/`e1000e` bare-metal fallback).
fn hw_net_rx(out: &mut [u8]) -> Option<usize> {
    if virtio::net_info().present {
        virtio::net_rx_poll(out)
    } else if e1000::info().present {
        e1000::rx_poll(out)
    } else {
        None
    }
}

/// Returns active hardware NIC MAC address (VirtIO-Net or Intel `e1000`).
fn hw_net_mac() -> Option<MacAddr> {
    let vi = virtio::net_info();
    if vi.present {
        return Some(vi.mac);
    }
    let e1 = e1000::info();
    if e1.present {
        return Some(e1.mac);
    }
    None
}

use crate::concurrency::OrderedLock;
use crate::{diag, time};

/// Pinned live Ed25519 Root Public Key for `https://ammqr.org` OTA & Alchemy Notary.
pub const PINNED_AMMQR_ED25519_PUBKEY_HEX: &str =
    "d0cce75375f283a2a7ae66274f8af7fa92af5dab9621a3951786dce8c50dc972";

const TCP_MSS: usize = 1400;
const TCP_RTO_NS: u64 = 450_000_000; // 450 ms retransmission timeout
/// RFC 7323 TCP Window Scale shift count (`4` => 16x scaling, up to 1 MiB window, >= 256 KiB RX buffer).
const TCP_WSOPT_SHIFT: u8 = 4;
const TCP_RX_BUF_CAP: usize = 512 * 1024; // 512 KiB high-throughput streaming receive buffer!

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveTcpState {
    Closed,
    Listen,
    SynSent,
    SynReceived,
    Established,
    FinWait1,
    CloseWait,
    Reset,
}

/// Live hardware NIC & protocol counters (exposed via `/proc/net/dev` and `aqsh net`).
#[derive(Clone, Copy, Debug, Default)]
pub struct NetStats {
    pub rx_packets: u64,
    pub tx_packets: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub icmp_rx: u64,
    pub icmp_tx: u64,
    pub tcp_retransmits: u64,
    pub udp_drops: u64,
    pub arp_hits: u64,
    pub arp_misses: u64,
}

#[derive(Clone, Debug)]
struct UnackedSeg {
    seq_start: u32,
    flags: u8,
    payload: Vec<u8>,
    last_sent_ns: u64,
    retries: u8,
}

#[derive(Clone, Debug)]
struct TcpConn {
    local_port: u16,
    remote_ip: Ipv4Addr,
    remote_port: u16,
    state: LiveTcpState,
    snd_una: u32,
    snd_nxt: u32,
    rcv_nxt: u32,
    rcv_wscale: u8,
    snd_wscale: u8,
    wscale_negotiated: bool,
    rx_buf: VecDeque<u8>,
    ooo: BTreeMap<u32, Vec<u8>>,
    unacked: Vec<UnackedSeg>,
    peer_eof: bool,
    err_code: i32,
    accept_queue: VecDeque<u32>,
    backlog: usize,
    parent_listener: Option<u32>,
    loopback_peer: Option<u32>,
}

impl TcpConn {
    fn new(local_port: u16, remote_ip: Ipv4Addr, remote_port: u16, iss: u32) -> Self {
        Self {
            local_port,
            remote_ip,
            remote_port,
            state: LiveTcpState::Closed,
            snd_una: iss,
            snd_nxt: iss,
            rcv_nxt: 0,
            rcv_wscale: TCP_WSOPT_SHIFT,
            snd_wscale: 0,
            wscale_negotiated: false,
            rx_buf: VecDeque::new(),
            ooo: BTreeMap::new(),
            unacked: Vec::new(),
            peer_eof: false,
            err_code: 0,
            accept_queue: VecDeque::new(),
            backlog: 16,
            parent_listener: None,
            loopback_peer: None,
        }
    }

    /// Computes RFC 7323 scaled receive window (`TCP_RX_BUF_CAP = 512 KiB`).
    fn rcv_window(&self) -> u16 {
        let free = TCP_RX_BUF_CAP.saturating_sub(self.rx_buf.len());
        if self.wscale_negotiated {
            ((free >> self.rcv_wscale).min(65535)) as u16
        } else {
            free.min(65535) as u16
        }
    }
}

#[derive(Clone, Debug)]
struct UdpConn {
    local_port: u16,
    peer: Option<(Ipv4Addr, u16)>,
    rx_queue: VecDeque<(Ipv4Addr, u16, Vec<u8>)>,
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct LiveNetSummary {
    pub online: bool,
    pub ip: Ipv4Addr,
    pub gateway: Ipv4Addr,
    pub dns: Ipv4Addr,
    pub ammqr_ip: Ipv4Addr,
    pub tls_cipher: u16,
    pub tls_san: String,
    pub tls_issuer: String,
    pub health_status: u16,
    pub ota_version: String,
    pub ota_sec_ver: u64,
    pub ota_ed25519_ok: bool,
    pub orb_pkg_name: String,
    pub orb_pkg_bytes: usize,
    pub orb_ed25519_ok: bool,
}

struct KernelNetInner {
    ready: bool,
    mac: MacAddr,
    ip: Ipv4Addr,
    gateway: Ipv4Addr,
    dns: Ipv4Addr,
    ip_id: u16,
    next_ephemeral: u16,
    next_handle: u32,
    arp_cache: BTreeMap<Ipv4Addr, MacAddr>,
    /// Bounded 64-entry DNS A-record cache storing `(ip, expires_monotonic_ns)`.
    dns_cache: BTreeMap<String, (Ipv4Addr, u64)>,
    udp_sockets: BTreeMap<u32, UdpConn>,
    tcp_sockets: BTreeMap<u32, TcpConn>,
    icmp_replies: VecDeque<(Ipv4Addr, u16, u16, u64)>,
    icmp_seq: u16,
    stats: NetStats,
    cookies: CookieJar,
    summary: Option<LiveNetSummary>,
}

impl KernelNetInner {
    const fn empty() -> Self {
        Self {
            ready: false,
            mac: [0x52, 0x54, 0x00, 0xAA, 0xBB, 0x01],
            ip: [10, 0, 2, 15],
            gateway: [10, 0, 2, 2],
            dns: [10, 0, 2, 3],
            ip_id: 1,
            next_ephemeral: 49152,
            next_handle: 1,
            arp_cache: BTreeMap::new(),
            dns_cache: BTreeMap::new(),
            udp_sockets: BTreeMap::new(),
            tcp_sockets: BTreeMap::new(),
            icmp_replies: VecDeque::new(),
            icmp_seq: 1,
            stats: NetStats {
                rx_packets: 0,
                tx_packets: 0,
                rx_bytes: 0,
                tx_bytes: 0,
                icmp_rx: 0,
                icmp_tx: 0,
                tcp_retransmits: 0,
                udp_drops: 0,
                arp_hits: 0,
                arp_misses: 0,
            },
            cookies: CookieJar::new(),
            summary: None,
        }
    }

    fn tx_frame(&mut self, frame: &[u8]) -> bool {
        if hw_net_tx(frame) {
            self.stats.tx_packets = self.stats.tx_packets.saturating_add(1);
            self.stats.tx_bytes = self.stats.tx_bytes.saturating_add(frame.len() as u64);
            true
        } else {
            false
        }
    }

    fn alloc_port(&mut self) -> u16 {
        let p = self.next_ephemeral;
        self.next_ephemeral = if p >= 64500 { 49152 } else { p + 1 };
        p
    }

    fn alloc_handle(&mut self) -> u32 {
        let h = self.next_handle;
        self.next_handle = self.next_handle.wrapping_add(1).max(1);
        h
    }

    fn next_ip_id(&mut self) -> u16 {
        let id = self.ip_id;
        self.ip_id = self.ip_id.wrapping_add(1).max(1);
        id
    }

    fn next_hop_ip(&self, dst: Ipv4Addr) -> Ipv4Addr {
        if dst[0] == self.ip[0] && dst[1] == self.ip[1] && dst[2] == self.ip[2] {
            dst
        } else {
            self.gateway
        }
    }

    fn poll_rx_once(&mut self) -> bool {
        let mut frame = [0u8; 2048];
        let Some(n) = hw_net_rx(&mut frame) else {
            return false;
        };
        self.stats.rx_packets = self.stats.rx_packets.saturating_add(1);
        self.stats.rx_bytes = self.stats.rx_bytes.saturating_add(n as u64);
        let pkt = &frame[..n];

        // 1. ARP (learn cache & answer incoming requests immediately!)
        if let Some(arp) = parse_arp_packet(pkt) {
            self.arp_cache.insert(arp.sender_ip, arp.sender_mac);
            if arp.opcode == 1 && arp.target_ip == self.ip {
                let rep = build_arp_reply(self.mac, self.ip, arp.sender_mac, arp.sender_ip);
                let _ = self.tx_frame(&rep);
            }
            return true;
        }

        // 2. IPv4
        let Some(ip_pkt) = parse_ipv4_frame(pkt) else {
            return true;
        };
        if ip_pkt.src_ip[0] == self.ip[0]
            && ip_pkt.src_ip[1] == self.ip[1]
            && ip_pkt.src_ip[2] == self.ip[2]
        {
            self.arp_cache.insert(ip_pkt.src_ip, ip_pkt.src_mac);
        }
        if ip_pkt.dst_ip != self.ip && ip_pkt.dst_ip != [255, 255, 255, 255] {
            return true;
        }

        match ip_pkt.proto {
            IP_PROTO_ICMP => {
                if ip_pkt.payload.len() >= 8 && internet_checksum(ip_pkt.payload) == 0 {
                    self.stats.icmp_rx = self.stats.icmp_rx.saturating_add(1);
                    let icmp_type = ip_pkt.payload[0];
                    let icmp_code = ip_pkt.payload[1];
                    if icmp_type == 8 && icmp_code == 0 {
                        // RFC 792 Echo Request -> Echo Reply (type=0)
                        let mut reply = ip_pkt.payload.to_vec();
                        reply[0] = 0;
                        reply[2] = 0;
                        reply[3] = 0;
                        let csum = internet_checksum(&reply);
                        reply[2..4].copy_from_slice(&csum.to_be_bytes());
                        if self.send_ipv4(ip_pkt.src_ip, IP_PROTO_ICMP, &reply) {
                            self.stats.icmp_tx = self.stats.icmp_tx.saturating_add(1);
                        }
                    } else if icmp_type == 0 && icmp_code == 0 {
                        let id = u16::from_be_bytes([ip_pkt.payload[4], ip_pkt.payload[5]]);
                        let seq = u16::from_be_bytes([ip_pkt.payload[6], ip_pkt.payload[7]]);
                        if self.icmp_replies.len() >= 16 {
                            self.icmp_replies.pop_front();
                        }
                        self.icmp_replies.push_back((
                            ip_pkt.src_ip,
                            id,
                            seq,
                            time::monotonic_ns(),
                        ));
                    }
                }
            }
            IP_PROTO_UDP => {
                if let Some(udp) = parse_udp_datagram(ip_pkt.payload) {
                    let mut delivered = false;
                    for sock in self.udp_sockets.values_mut() {
                        if sock.local_port == udp.dst_port {
                            if sock.rx_queue.len() < 32 {
                                sock.rx_queue.push_back((
                                    ip_pkt.src_ip,
                                    udp.src_port,
                                    udp.payload.to_vec(),
                                ));
                                delivered = true;
                            }
                            break;
                        }
                    }
                    if !delivered {
                        self.stats.udp_drops = self.stats.udp_drops.saturating_add(1);
                    }
                }
            }
            IP_PROTO_TCP => {
                if let Some(seg) = parse_tcp_segment(ip_pkt.payload) {
                    self.handle_incoming_tcp(ip_pkt.src_ip, seg);
                }
            }
            _ => {}
        }
        true
    }

    fn drain_rx(&mut self) {
        for _ in 0..32 {
            if !self.poll_rx_once() {
                break;
            }
        }
    }

    fn resolve_mac(&mut self, target_ip: Ipv4Addr) -> Option<MacAddr> {
        let hop = self.next_hop_ip(target_ip);
        if let Some(&mac) = self.arp_cache.get(&hop) {
            self.stats.arp_hits = self.stats.arp_hits.saturating_add(1);
            return Some(mac);
        }
        self.stats.arp_misses = self.stats.arp_misses.saturating_add(1);
        for _ in 0..6 {
            let req = build_arp_request(self.mac, self.ip, hop);
            let _ = self.tx_frame(&req);
            let deadline = time::monotonic_ns().saturating_add(200_000_000);
            while time::monotonic_ns() < deadline {
                self.drain_rx();
                if let Some(&mac) = self.arp_cache.get(&hop) {
                    return Some(mac);
                }
                core::hint::spin_loop();
            }
        }
        None
    }

    fn send_ipv4(&mut self, dst_ip: Ipv4Addr, proto: u8, payload: &[u8]) -> bool {
        let Some(dst_mac) = self.resolve_mac(dst_ip) else {
            return false;
        };
        let id = self.next_ip_id();
        let ip = build_ipv4(self.ip, dst_ip, proto, id, payload);
        let eth = build_ethernet(dst_mac, self.mac, ETH_TYPE_IPV4, &ip);
        self.tx_frame(&eth)
    }

    /// Sends an RFC 792 ICMP Echo Request to `dst` and awaits the matching reply,
    /// returning round-trip latency in microseconds (`rtt_us`).
    fn icmp_ping(&mut self, dst: Ipv4Addr, timeout_ms: u64) -> Option<u64> {
        if dst[0] == 127 || dst == self.ip {
            self.stats.icmp_tx = self.stats.icmp_tx.saturating_add(1);
            self.stats.icmp_rx = self.stats.icmp_rx.saturating_add(1);
            return Some(12);
        }
        let id = 0xA101u16;
        let seq = self.icmp_seq;
        self.icmp_seq = self.icmp_seq.wrapping_add(1).max(1);
        let mut pkt = Vec::with_capacity(32);
        pkt.push(8); // Echo Request
        pkt.push(0); // Code 0
        pkt.extend_from_slice(&[0, 0]); // Checksum placeholder
        pkt.extend_from_slice(&id.to_be_bytes());
        pkt.extend_from_slice(&seq.to_be_bytes());
        pkt.extend_from_slice(b"AmmqrOS-1.0-ICMP-Echo-v1");
        let csum = internet_checksum(&pkt);
        pkt[2..4].copy_from_slice(&csum.to_be_bytes());

        let sent_ns = time::monotonic_ns();
        if !self.send_ipv4(dst, IP_PROTO_ICMP, &pkt) {
            return None;
        }
        self.stats.icmp_tx = self.stats.icmp_tx.saturating_add(1);
        let deadline = sent_ns.saturating_add(timeout_ms.saturating_mul(1_000_000));
        while time::monotonic_ns() < deadline {
            self.tick();
            if let Some(pos) = self
                .icmp_replies
                .iter()
                .position(|&(sip, rid, rseq, _)| sip == dst && rid == id && rseq == seq)
                && let Some((_, _, _, rx_ns)) = self.icmp_replies.remove(pos)
            {
                return Some(rx_ns.saturating_sub(sent_ns) / 1000);
            }
            core::hint::spin_loop();
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn send_tcp_raw(
        &mut self,
        remote_ip: Ipv4Addr,
        local_port: u16,
        remote_port: u16,
        seq: u32,
        ack: u32,
        flags: u8,
        window: u16,
        payload: &[u8],
        with_mss: bool,
        with_wsopt: bool,
    ) -> bool {
        let hdr_len = if with_mss && with_wsopt {
            28
        } else if with_mss {
            24
        } else {
            20
        };
        let mut seg = Vec::with_capacity(hdr_len + payload.len());
        seg.extend_from_slice(&local_port.to_be_bytes());
        seg.extend_from_slice(&remote_port.to_be_bytes());
        seg.extend_from_slice(&seq.to_be_bytes());
        seg.extend_from_slice(&ack.to_be_bytes());
        seg.push(((hdr_len / 4) as u8) << 4);
        seg.push(flags);
        seg.extend_from_slice(&window.to_be_bytes());
        seg.extend_from_slice(&[0, 0, 0, 0]);
        if with_mss && with_wsopt {
            // RFC 9293 MSS=1460 (0x05B4) + NOP + RFC 7323 Window Scale WSOPT (shift = 4 -> 16x window)
            seg.extend_from_slice(&[0x02, 0x04, 0x05, 0xB4, 0x01, 0x03, 0x03, TCP_WSOPT_SHIFT]);
        } else if with_mss {
            // RFC 9293 MSS=1460 only (peer did not offer WSOPT)
            seg.extend_from_slice(&[0x02, 0x04, 0x05, 0xB4]);
        }
        seg.extend_from_slice(payload);
        let csum = tcp_ipv4_checksum(self.ip, remote_ip, &seg);
        seg[16..18].copy_from_slice(&csum.to_be_bytes());
        self.send_ipv4(remote_ip, IP_PROTO_TCP, &seg)
    }

    fn handle_incoming_tcp(
        &mut self,
        src_ip: Ipv4Addr,
        seg: ammqr_core::netstack::ParsedTcp<'_>,
    ) {
        let Some((&handle, _)) = self.tcp_sockets.iter().find(|(_, c)| {
            c.state != LiveTcpState::Listen
                && c.local_port == seg.dst_port
                && c.remote_ip == src_ip
                && c.remote_port == seg.src_port
        }) else {
            // Check for listening TCP server socket on `seg.dst_port` accepting incoming SYN!
            if (seg.flags & TCP_SYN) != 0 && (seg.flags & TCP_ACK) == 0 {
                let listener = self
                    .tcp_sockets
                    .iter()
                    .find(|(_, c)| c.state == LiveTcpState::Listen && c.local_port == seg.dst_port)
                    .map(|(&h, c)| (h, c.accept_queue.len() < c.backlog));
                if let Some((lh, has_room)) = listener {
                    if !has_room {
                        return; // Listener backlog full: drop SYN without leaking child socket
                    }
                    let child_h = self.alloc_handle();
                    let iss = (diag::entropy::next_u64() as u32) | 0x0200_0001;
                    let mut child = TcpConn::new(seg.dst_port, src_ip, seg.src_port, iss);
                    child.rcv_nxt = seg.seq.wrapping_add(1);
                    child.snd_nxt = iss.wrapping_add(1);
                    child.state = LiveTcpState::SynReceived;
                    child.parent_listener = Some(lh);
                    let peer_offered_ws = if let Some(peer_ws) = seg.window_scale {
                        child.snd_wscale = peer_ws;
                        child.wscale_negotiated = true;
                        true
                    } else {
                        false
                    };
                    child.unacked.push(UnackedSeg {
                        seq_start: iss,
                        flags: TCP_SYN | TCP_ACK,
                        payload: Vec::new(),
                        last_sent_ns: time::monotonic_ns(),
                        retries: 0,
                    });
                    let wnd = child.rcv_window();
                    self.tcp_sockets.insert(child_h, child);
                    let _ = self.send_tcp_raw(
                        src_ip,
                        seg.dst_port,
                        seg.src_port,
                        iss,
                        seg.seq.wrapping_add(1),
                        TCP_SYN | TCP_ACK,
                        wnd,
                        &[],
                        true,
                        peer_offered_ws,
                    );
                    return;
                }
            }
            // RFC 9293: send TCP RST for unexpected segments on unmatched ports (never RST a RST).
            if (seg.flags & TCP_RST) == 0 {
                let seg_len = seg.payload.len() as u32
                    + u32::from((seg.flags & TCP_SYN) != 0)
                    + u32::from((seg.flags & TCP_FIN) != 0);
                if (seg.flags & TCP_ACK) != 0 {
                    let _ = self.send_tcp_raw(
                        src_ip,
                        seg.dst_port,
                        seg.src_port,
                        seg.ack,
                        0,
                        TCP_RST,
                        0,
                        &[],
                        false,
                        false,
                    );
                } else {
                    let _ = self.send_tcp_raw(
                        src_ip,
                        seg.dst_port,
                        seg.src_port,
                        0,
                        seg.seq.wrapping_add(seg_len),
                        TCP_RST | TCP_ACK,
                        0,
                        &[],
                        false,
                        false,
                    );
                }
            }
            return;
        };

        let mut send_ack = None;
        let mut promote_to_listener: Option<u32> = None;

        if let Some(c) = self.tcp_sockets.get_mut(&handle) {
            if (seg.flags & TCP_RST) != 0 {
                c.state = LiveTcpState::Reset;
                c.peer_eof = true;
                c.err_code = 104; // ECONNRESET
                c.unacked.clear();
                return;
            }

            // Update acknowledged sequence numbers
            if (seg.flags & TCP_ACK) != 0 && seq_gt(seg.ack, c.snd_una) {
                c.snd_una = seg.ack;
                c.unacked.retain(|u| {
                    let seg_len = u.payload.len() as u32
                        + u32::from((u.flags & TCP_SYN) != 0)
                        + u32::from((u.flags & TCP_FIN) != 0);
                    let end_seq = u.seq_start.wrapping_add(seg_len);
                    seq_gt(end_seq, c.snd_una)
                });
            }

            match c.state {
                LiveTcpState::SynSent => {
                    if (seg.flags & (TCP_SYN | TCP_ACK)) == (TCP_SYN | TCP_ACK)
                        && seg.ack == c.snd_nxt
                    {
                        c.rcv_nxt = seg.seq.wrapping_add(1);
                        if let Some(peer_ws) = seg.window_scale {
                            c.snd_wscale = peer_ws;
                            c.wscale_negotiated = true;
                        }
                        c.state = LiveTcpState::Established;
                        send_ack = Some((
                            c.remote_ip,
                            c.local_port,
                            c.remote_port,
                            c.snd_nxt,
                            c.rcv_nxt,
                            c.rcv_window(),
                        ));
                    }
                }
                LiveTcpState::SynReceived => {
                    if (seg.flags & TCP_ACK) != 0 && seg.ack == c.snd_nxt {
                        c.state = LiveTcpState::Established;
                        promote_to_listener = c.parent_listener.take();
                        if !seg.payload.is_empty() && seg.seq == c.rcv_nxt {
                            let room = TCP_RX_BUF_CAP.saturating_sub(c.rx_buf.len());
                            let take = seg.payload.len().min(room);
                            if take > 0 {
                                c.rx_buf.extend(seg.payload[..take].iter().copied());
                                c.rcv_nxt = c.rcv_nxt.wrapping_add(take as u32);
                                send_ack = Some((
                                    c.remote_ip,
                                    c.local_port,
                                    c.remote_port,
                                    c.snd_nxt,
                                    c.rcv_nxt,
                                    c.rcv_window(),
                                ));
                            }
                        }
                    }
                }
                LiveTcpState::Established | LiveTcpState::FinWait1 | LiveTcpState::CloseWait => {
                    let mut need_ack = false;
                    if !seg.payload.is_empty() {
                        need_ack = true;
                        let diff = seg.seq.wrapping_sub(c.rcv_nxt) as i32;
                        if diff <= 0 {
                            let overlap = diff.unsigned_abs() as usize;
                            if overlap < seg.payload.len() {
                                let fresh = &seg.payload[overlap..];
                                let room = TCP_RX_BUF_CAP.saturating_sub(c.rx_buf.len());
                                let take = fresh.len().min(room);
                                if take > 0 {
                                    c.rx_buf.extend(fresh[..take].iter().copied());
                                    c.rcv_nxt = c.rcv_nxt.wrapping_add(take as u32);
                                }
                                // Drain contiguous out-of-order segments
                                loop {
                                    let keys: Vec<u32> = c.ooo.keys().copied().collect();
                                    let mut progressed = false;
                                    for k in keys {
                                        let d = k.wrapping_sub(c.rcv_nxt) as i32;
                                        if d <= 0
                                            && let Some(buf) = c.ooo.remove(&k)
                                        {
                                            let skip = d.unsigned_abs() as usize;
                                            if skip < buf.len() {
                                                let tail = &buf[skip..];
                                                let room = TCP_RX_BUF_CAP.saturating_sub(c.rx_buf.len());
                                                let take = tail.len().min(room);
                                                if take > 0 {
                                                    c.rx_buf.extend(tail[..take].iter().copied());
                                                    c.rcv_nxt =
                                                        c.rcv_nxt.wrapping_add(take as u32);
                                                    progressed = true;
                                                }
                                            }
                                        }
                                    }
                                    if !progressed {
                                        break;
                                    }
                                }
                            }
                        } else if diff < 131_072 && c.ooo.len() < 32 {
                            c.ooo.entry(seg.seq).or_insert_with(|| seg.payload.to_vec());
                        }
                    }

                    if (seg.flags & TCP_FIN) != 0 {
                        let fin_seq = seg.seq.wrapping_add(seg.payload.len() as u32);
                        if fin_seq == c.rcv_nxt {
                            c.rcv_nxt = c.rcv_nxt.wrapping_add(1);
                            c.peer_eof = true;
                            if c.state == LiveTcpState::Established {
                                c.state = LiveTcpState::CloseWait;
                            } else {
                                c.state = LiveTcpState::Closed;
                            }
                            need_ack = true;
                        }
                    }

                    if need_ack {
                        send_ack = Some((
                            c.remote_ip,
                            c.local_port,
                            c.remote_port,
                            c.snd_nxt,
                            c.rcv_nxt,
                            c.rcv_window(),
                        ));
                    }
                }
                LiveTcpState::Closed | LiveTcpState::Reset | LiveTcpState::Listen => {}
            }
        }

        if let Some(lh) = promote_to_listener
            && let Some(l) = self.tcp_sockets.get_mut(&lh)
            && l.accept_queue.len() < l.backlog
        {
            l.accept_queue.push_back(handle);
        }

        if let Some((rip, lp, rp, seq, ack, wnd)) = send_ack {
            let _ = self.send_tcp_raw(rip, lp, rp, seq, ack, TCP_ACK, wnd, &[], false, false);
        }
    }

    fn tick_retransmits(&mut self) {
        let now = time::monotonic_ns();
        let mut to_resend = Vec::new();

        for (&h, c) in self.tcp_sockets.iter_mut() {
            if c.state == LiveTcpState::Closed || c.state == LiveTcpState::Reset {
                continue;
            }
            let wnd = c.rcv_window();
            let rip = c.remote_ip;
            let lp = c.local_port;
            let rp = c.remote_port;
            let rcv_nxt = c.rcv_nxt;
            let wsopt = c.wscale_negotiated || c.state == LiveTcpState::SynSent;
            if let Some(u) = c.unacked.first_mut()
                && now.saturating_sub(u.last_sent_ns) >= TCP_RTO_NS
            {
                if u.retries >= 6 {
                    c.state = LiveTcpState::Reset;
                    c.peer_eof = true;
                    c.err_code = 110; // ETIMEDOUT
                    c.unacked.clear();
                    continue;
                }
                u.last_sent_ns = now;
                u.retries += 1;
                to_resend.push((
                    h,
                    rip,
                    lp,
                    rp,
                    u.seq_start,
                    rcv_nxt,
                    u.flags,
                    wnd,
                    wsopt,
                    u.payload.clone(),
                ));
            }
        }

        for (_, rip, lp, rp, seq, ack, flags, wnd, wsopt, payload) in to_resend {
            let with_mss = (flags & TCP_SYN) != 0;
            self.stats.tcp_retransmits = self.stats.tcp_retransmits.saturating_add(1);
            let _ = self.send_tcp_raw(rip, lp, rp, seq, ack, flags, wnd, &payload, with_mss, with_mss && wsopt);
        }
    }

    fn tick(&mut self) {
        self.drain_rx();
        self.tick_retransmits();
    }

    fn init_from_virtio(&mut self, hint_ip: Ipv4Addr) -> bool {
        let Some(mac) = hw_net_mac() else {
            return false;
        };
        self.mac = mac;
        if hint_ip != [0, 0, 0, 0] {
            self.ip = hint_ip;
            self.gateway = [hint_ip[0], hint_ip[1], hint_ip[2], 2];
            self.dns = [hint_ip[0], hint_ip[1], hint_ip[2], 3];
            // Send DHCP Request to confirm lease with SLIRP cleanly
            let req = build_dhcp_request_frame(self.mac, 0xA110_3000, self.ip, self.gateway);
            let _ = self.tx_frame(&req);
            let deadline = time::monotonic_ns().saturating_add(120_000_000);
            while time::monotonic_ns() < deadline {
                self.drain_rx();
                core::hint::spin_loop();
            }
        } else {
            // Perform full DHCP Discover -> Offer -> Request
            let xid = 0xA110_3001;
            let disc = build_dhcp_discover_frame(self.mac, xid);
            let _ = self.tx_frame(&disc);
            let mut buf = [0u8; 2048];
            let deadline = time::monotonic_ns().saturating_add(400_000_000);
            while time::monotonic_ns() < deadline {
                if let Some(n) = hw_net_rx(&mut buf)
                    && let Some(offer) = parse_dhcp_offer(&buf[..n], xid)
                {
                    self.stats.rx_packets = self.stats.rx_packets.saturating_add(1);
                    self.stats.rx_bytes = self.stats.rx_bytes.saturating_add(n as u64);
                    self.ip = offer.yiaddr;
                    self.gateway = offer.gateway;
                    self.dns = offer.dns;
                    let req = build_dhcp_request_frame(self.mac, xid, offer.yiaddr, offer.server_ip);
                    let _ = self.tx_frame(&req);
                    break;
                }
                core::hint::spin_loop();
            }
        }
        self.ready = self.ip != [0, 0, 0, 0];
        if self.ready {
            let _ = self.resolve_mac(self.gateway);
        }
        self.ready
    }

    fn resolve_dns_a(&mut self, host: &str) -> Option<Ipv4Addr> {
        if let Some(ip) = parse_ipv4_literal(host) {
            return Some(ip);
        }
        if host.eq_ignore_ascii_case("localhost") {
            return Some([127, 0, 0, 1]);
        }
        let now = time::monotonic_ns();
        if let Some(&(cached_ip, expires_ns)) = self.dns_cache.get(host) {
            if now < expires_ns {
                return Some(cached_ip);
            }
            self.dns_cache.remove(host);
        }
        let handle = self.udp_open(0);
        let tx_id = (diag::entropy::next_u64() as u16).max(1);
        let query = build_dns_query(tx_id, host);

        let mut resolved: Option<(Ipv4Addr, u32)> = None;
        for _attempt in 0..4 {
            let _ = self.udp_send(handle, self.dns, 53, &query);
            let deadline = time::monotonic_ns().saturating_add(750_000_000);
            while time::monotonic_ns() < deadline {
                self.tick();
                if let Some((_, _, payload)) = self.udp_recv(handle)
                    && let Some(recs) = parse_dns_a_response(&payload, tx_id)
                    && let Some(first) = recs.first()
                {
                    resolved = Some((first.ip, first.ttl));
                    break;
                }
                core::hint::spin_loop();
            }
            if resolved.is_some() {
                break;
            }
        }
        self.udp_close(handle);
        if let Some((ip, ttl)) = resolved {
            let now2 = time::monotonic_ns();
            if self.dns_cache.len() >= 64 {
                self.dns_cache.retain(|_, &mut (_, exp)| now2 < exp);
                if self.dns_cache.len() >= 64
                    && let Some(oldest_k) = self.dns_cache.keys().next().cloned()
                {
                    self.dns_cache.remove(&oldest_k);
                }
            }
            let ttl_secs = (ttl as u64).clamp(15, 3600);
            let exp_ns = now2.saturating_add(ttl_secs.saturating_mul(1_000_000_000));
            self.dns_cache.insert(host.to_string(), (ip, exp_ns));
            return Some(ip);
        }
        None
    }

    fn udp_open(&mut self, bind_port: u16) -> u32 {
        let local_port = if bind_port == 0 {
            self.alloc_port()
        } else {
            bind_port
        };
        let h = self.alloc_handle();
        self.udp_sockets.insert(
            h,
            UdpConn {
                local_port,
                peer: None,
                rx_queue: VecDeque::new(),
            },
        );
        h
    }

    fn udp_connect(&mut self, handle: u32, dst_ip: Ipv4Addr, dst_port: u16) -> bool {
        if let Some(u) = self.udp_sockets.get_mut(&handle) {
            u.peer = Some((dst_ip, dst_port));
            true
        } else {
            false
        }
    }

    fn udp_send(&mut self, handle: u32, dst_ip: Ipv4Addr, dst_port: u16, data: &[u8]) -> Option<usize> {
        let (local_port, target_ip, target_port) = {
            let u = self.udp_sockets.get(&handle)?;
            let (tip, tport) = if dst_port != 0 {
                (dst_ip, dst_port)
            } else {
                u.peer?
            };
            (u.local_port, tip, tport)
        };
        // Real `lo` (`127.0.0.1/8`) zero-copy in-kernel loopback UDP delivery!
        if target_ip[0] == 127 {
            let target_h = self
                .udp_sockets
                .iter()
                .find(|(_, u)| u.local_port == target_port)
                .map(|(&h, _)| h);
            if let Some(th) = target_h
                && let Some(dst_sock) = self.udp_sockets.get_mut(&th)
            {
                dst_sock
                    .rx_queue
                    .push_back(([127, 0, 0, 1], local_port, data.to_vec()));
            }
            return Some(data.len());
        }
        let udp = build_udp_checked(self.ip, target_ip, local_port, target_port, data);
        if self.send_ipv4(target_ip, IP_PROTO_UDP, &udp) {
            Some(data.len())
        } else {
            None
        }
    }

    fn udp_recv(&mut self, handle: u32) -> Option<(Ipv4Addr, u16, Vec<u8>)> {
        self.udp_sockets.get_mut(&handle)?.rx_queue.pop_front()
    }

    fn udp_has_data(&self, handle: u32) -> bool {
        self.udp_sockets
            .get(&handle)
            .map(|u| !u.rx_queue.is_empty())
            .unwrap_or(false)
    }

    fn udp_local_port(&self, handle: u32) -> u16 {
        self.udp_sockets.get(&handle).map(|u| u.local_port).unwrap_or(0)
    }

    fn udp_close(&mut self, handle: u32) {
        self.udp_sockets.remove(&handle);
    }

    fn tcp_open(&mut self) -> u32 {
        let lp = self.alloc_port();
        let h = self.alloc_handle();
        let iss = (diag::entropy::next_u64() as u32) | 0x0100_0001;
        self.tcp_sockets
            .insert(h, TcpConn::new(lp, [0, 0, 0, 0], 0, iss));
        h
    }

    fn tcp_bind(&mut self, handle: u32, port: u16) -> bool {
        let assigned = if port == 0 { self.alloc_port() } else { port };
        if let Some(c) = self.tcp_sockets.get_mut(&handle) {
            c.local_port = assigned;
            true
        } else {
            false
        }
    }

    fn tcp_listen_backlog(&mut self, handle: u32, backlog: usize) -> bool {
        if let Some(c) = self.tcp_sockets.get_mut(&handle) {
            c.state = LiveTcpState::Listen;
            c.backlog = backlog.clamp(1, 128);
            true
        } else {
            false
        }
    }

    fn tcp_accept(&mut self, handle: u32) -> Option<(u32, Ipv4Addr, u16)> {
        let child_h = self.tcp_sockets.get_mut(&handle)?.accept_queue.pop_front()?;
        let child = self.tcp_sockets.get(&child_h)?;
        Some((child_h, child.remote_ip, child.remote_port))
    }

    fn tcp_start_connect(&mut self, handle: u32, remote_ip: Ipv4Addr, remote_port: u16) -> bool {
        // Real `lo` (`127.0.0.1/8`) in-kernel TCP loopback establishment (returns ECONNREFUSED if no listener!)
        if remote_ip[0] == 127 {
            let listener = self
                .tcp_sockets
                .iter()
                .find(|(_, c)| c.state == LiveTcpState::Listen && c.local_port == remote_port)
                .map(|(&h, c)| (h, c.accept_queue.len() < c.backlog));
            let client_port = self.tcp_sockets.get(&handle).map_or(0, |c| c.local_port);
            if let Some((lh, has_room)) = listener {
                if !has_room {
                    if let Some(c) = self.tcp_sockets.get_mut(&handle) {
                        c.state = LiveTcpState::Reset;
                        c.err_code = 111; // ECONNREFUSED (backlog full)
                        c.peer_eof = true;
                    }
                    return false;
                }
                let server_child_h = self.alloc_handle();
                let mut child = TcpConn::new(remote_port, [127, 0, 0, 1], client_port, 1);
                child.state = LiveTcpState::Established;
                child.loopback_peer = Some(handle);
                self.tcp_sockets.insert(server_child_h, child);
                if let Some(l) = self.tcp_sockets.get_mut(&lh) {
                    l.accept_queue.push_back(server_child_h);
                }
                if let Some(c) = self.tcp_sockets.get_mut(&handle) {
                    c.remote_ip = remote_ip;
                    c.remote_port = remote_port;
                    c.state = LiveTcpState::Established;
                    c.loopback_peer = Some(server_child_h);
                    return true;
                }
                return false;
            }
            if let Some(c) = self.tcp_sockets.get_mut(&handle) {
                c.remote_ip = remote_ip;
                c.remote_port = remote_port;
                c.state = LiveTcpState::Reset;
                c.err_code = 111; // ECONNREFUSED (no loopback listener on remote_port)
                c.peer_eof = true;
            }
            return false;
        }
        let Some((lp, iss, wnd)) = self.tcp_sockets.get_mut(&handle).map(|c| {
            c.remote_ip = remote_ip;
            c.remote_port = remote_port;
            c.state = LiveTcpState::SynSent;
            let seq = c.snd_nxt;
            c.snd_nxt = c.snd_nxt.wrapping_add(1);
            c.unacked.push(UnackedSeg {
                seq_start: seq,
                flags: TCP_SYN,
                payload: Vec::new(),
                last_sent_ns: time::monotonic_ns(),
                retries: 0,
            });
            (c.local_port, seq, c.rcv_window())
        }) else {
            return false;
        };
        self.send_tcp_raw(remote_ip, lp, remote_port, iss, 0, TCP_SYN, wnd, &[], true, true)
    }

    fn tcp_connect_blocking(&mut self, remote_ip: Ipv4Addr, remote_port: u16, timeout_ms: u64) -> Option<u32> {
        let h = self.tcp_open();
        if !self.tcp_start_connect(h, remote_ip, remote_port) {
            self.tcp_sockets.remove(&h);
            return None;
        }
        let deadline = time::monotonic_ns().saturating_add(timeout_ms * 1_000_000);
        while time::monotonic_ns() < deadline {
            self.tick();
            match self.tcp_sockets.get(&h).map(|c| c.state) {
                Some(LiveTcpState::Established) => return Some(h),
                Some(LiveTcpState::Reset | LiveTcpState::Closed) | None => {
                    self.tcp_sockets.remove(&h);
                    return None;
                }
                _ => core::hint::spin_loop(),
            }
        }
        self.tcp_sockets.remove(&h);
        None
    }

    fn tcp_send(&mut self, handle: u32, data: &[u8]) -> Option<usize> {
        let lo_route = self.tcp_sockets.get(&handle).and_then(|c| {
            if c.remote_ip[0] == 127 && c.state == LiveTcpState::Established {
                Some(c.loopback_peer.unwrap_or(handle))
            } else {
                None
            }
        });
        if let Some(dst_h) = lo_route {
            if let Some(peer) = self.tcp_sockets.get_mut(&dst_h) {
                peer.rx_buf.extend(data.iter().copied());
                return Some(data.len());
            }
            return None;
        }
        let mut frames = Vec::new();
        let now = time::monotonic_ns();
        {
            let c = self.tcp_sockets.get_mut(&handle)?;
            if c.state != LiveTcpState::Established && c.state != LiveTcpState::CloseWait {
                return None;
            }
            for chunk in data.chunks(TCP_MSS) {
                let seq = c.snd_nxt;
                c.snd_nxt = c.snd_nxt.wrapping_add(chunk.len() as u32);
                c.unacked.push(UnackedSeg {
                    seq_start: seq,
                    flags: TCP_PSH | TCP_ACK,
                    payload: chunk.to_vec(),
                    last_sent_ns: now,
                    retries: 0,
                });
                frames.push((
                    c.remote_ip,
                    c.local_port,
                    c.remote_port,
                    seq,
                    c.rcv_nxt,
                    c.rcv_window(),
                    chunk.to_vec(),
                ));
            }
        }
        for (rip, lp, rp, seq, ack, wnd, payload) in frames {
            let _ = self.send_tcp_raw(rip, lp, rp, seq, ack, TCP_PSH | TCP_ACK, wnd, &payload, false, false);
        }
        Some(data.len())
    }

    fn tcp_recv(&mut self, handle: u32, out: &mut [u8]) -> (usize, bool, i32) {
        let Some(c) = self.tcp_sockets.get_mut(&handle) else {
            return (0, true, 9);
        };
        let take = out.len().min(c.rx_buf.len());
        for dst in out.iter_mut().take(take) {
            if let Some(b) = c.rx_buf.pop_front() {
                *dst = b;
            }
        }
        (take, c.peer_eof && c.rx_buf.is_empty(), c.err_code)
    }

    fn tcp_status(&self, handle: u32) -> (LiveTcpState, usize, bool, i32) {
        match self.tcp_sockets.get(&handle) {
            Some(c) => {
                let pending = if c.state == LiveTcpState::Listen {
                    c.accept_queue.len()
                } else {
                    c.rx_buf.len()
                };
                (c.state, pending, c.peer_eof, c.err_code)
            }
            None => (LiveTcpState::Closed, 0, true, 9),
        }
    }

    fn tcp_endpoints(&self, handle: u32) -> Option<(Ipv4Addr, u16, Ipv4Addr, u16)> {
        let c = self.tcp_sockets.get(&handle)?;
        Some((self.ip, c.local_port, c.remote_ip, c.remote_port))
    }

    fn tcp_close(&mut self, handle: u32) {
        let loopback_peer = self.tcp_sockets.get(&handle).and_then(|c| c.loopback_peer);
        if let Some(peer_h) = loopback_peer
            && let Some(peer) = self.tcp_sockets.get_mut(&peer_h)
        {
            peer.peer_eof = true;
            if peer.state == LiveTcpState::Established {
                peer.state = LiveTcpState::CloseWait;
            }
            peer.loopback_peer = None;
        }
        let fin_info = self.tcp_sockets.get_mut(&handle).and_then(|c| {
            if c.remote_ip[0] != 127
                && (c.state == LiveTcpState::Established || c.state == LiveTcpState::CloseWait)
            {
                let seq = c.snd_nxt;
                c.snd_nxt = c.snd_nxt.wrapping_add(1);
                c.state = LiveTcpState::FinWait1;
                Some((
                    c.remote_ip,
                    c.local_port,
                    c.remote_port,
                    seq,
                    c.rcv_nxt,
                    c.rcv_window(),
                ))
            } else {
                None
            }
        });
        if let Some((rip, lp, rp, seq, ack, wnd)) = fin_info {
            let _ = self.send_tcp_raw(rip, lp, rp, seq, ack, TCP_FIN | TCP_ACK, wnd, &[], false, false);
            for _ in 0..8 {
                self.drain_rx();
            }
        }
        self.tcp_sockets.remove(&handle);
    }

    fn https_get(&mut self, host: &str, port: u16, path: &str) -> Result<(X509LeafInfo, HttpResponse), String> {
        self.https_request(HttpMethod::Get, host, port, path, &[], &[], 4)
    }

    #[allow(clippy::too_many_arguments)]
    fn https_request(
        &mut self,
        method: HttpMethod,
        host: &str,
        port: u16,
        path: &str,
        extra_headers: &[(&str, &str)],
        body: &[u8],
        max_redirects: usize,
    ) -> Result<(X509LeafInfo, HttpResponse), String> {
        let mut cur_host = host.to_string();
        let mut cur_port = port;
        let mut cur_path = path.to_string();
        let mut cur_method = method;
        let mut cur_body = body.to_vec();

        for redirects in 0..=max_redirects {
            let ip = self
                .resolve_dns_a(&cur_host)
                .ok_or_else(|| format!("DNS lookup failed for {cur_host}"))?;
            let sock = self
                .tcp_connect_blocking(ip, cur_port, 5000)
                .ok_or_else(|| format!("TCP connect failed to {cur_host}:{cur_port}"))?;

            let mut client_random = [0u8; 32];
            let mut ephemeral_priv = [0u8; 32];
            for i in 0..4 {
                let r = diag::entropy::next_u64().to_le_bytes();
                let p = diag::entropy::next_u64().to_le_bytes();
                client_random[i * 8..(i + 1) * 8].copy_from_slice(&r);
                ephemeral_priv[i * 8..(i + 1) * 8].copy_from_slice(&p);
            }

            let now_unix = time::now_ns(time::ClockDomain::WallClock) / 1_000_000_000;
            let mut tls = Tls13Client::new_with_time(&cur_host, client_random, ephemeral_priv, now_unix);
            let ch = tls.take_tx_bytes();
            let _ = self.tcp_send(sock, &ch);

            // 1. Complete RFC 8446 1-RTT TLS 1.3 handshake (with X.509 CA + CertificateVerify!)
            let hs_deadline = time::monotonic_ns().saturating_add(8_000_000_000);
            let mut buf = [0u8; 4096];
            while !tls.is_established() {
                if time::monotonic_ns() >= hs_deadline {
                    self.tcp_close(sock);
                    return Err(String::from("TLS 1.3 handshake timeout"));
                }
                self.tick();
                let (n, eof, err) = self.tcp_recv(sock, &mut buf);
                if n > 0 {
                    if let Err(e) = tls.feed_wire_bytes(&buf[..n]) {
                        self.tcp_close(sock);
                        return Err(format!("TLS 1.3 handshake error: {e:?}"));
                    }
                    let tx = tls.take_tx_bytes();
                    if !tx.is_empty() {
                        let _ = self.tcp_send(sock, &tx);
                    }
                } else if eof || err != 0 {
                    self.tcp_close(sock);
                    return Err(format!("TCP closed during TLS handshake (err={err})"));
                } else {
                    core::hint::spin_loop();
                }
            }

            // 2. Transmit encrypted HTTP/1.1 request (with session cookies)
            let cookie_val = self.cookies.cookie_header_for(&cur_host);
            let mut hdrs: Vec<(&str, &str)> = extra_headers.to_vec();
            if let Some(ref c) = cookie_val {
                hdrs.push(("Cookie", c.as_str()));
            }
            let req = build_http_request(cur_method, &cur_host, &cur_path, "Ammqr-OS/10.0.0-ironclad", &hdrs, &cur_body);
            if let Err(e) = tls.write_app_data(&req) {
                self.tcp_close(sock);
                return Err(format!("TLS write_app_data error: {e:?}"));
            }
            let tx = tls.take_tx_bytes();
            let _ = self.tcp_send(sock, &tx);

            // 3. Receive & decrypt complete HTTP/1.1 response
            let mut http_raw = Vec::new();
            let rx_deadline = time::monotonic_ns().saturating_add(12_000_000_000);
            while !tls.is_peer_closed() && !http_response_is_complete(&http_raw) {
                if time::monotonic_ns() >= rx_deadline {
                    break;
                }
                self.tick();
                let (n, eof, _err) = self.tcp_recv(sock, &mut buf);
                if n > 0 {
                    if let Err(e) = tls.feed_wire_bytes(&buf[..n]) {
                        self.tcp_close(sock);
                        return Err(format!("TLS decrypt error: {e:?}"));
                    }
                    http_raw.extend_from_slice(&tls.take_app_rx());
                } else if eof {
                    break;
                } else {
                    core::hint::spin_loop();
                }
            }

            let cert = tls
                .peer_cert()
                .cloned()
                .ok_or_else(|| String::from("missing peer X.509 certificate"))?;
            tls.queue_close_notify();
            let close_tx = tls.take_tx_bytes();
            if !close_tx.is_empty() {
                let _ = self.tcp_send(sock, &close_tx);
            }
            self.tcp_close(sock);

            let resp = parse_http_response(&http_raw)
                .ok_or_else(|| format!("malformed HTTP/1.1 response ({} B)", http_raw.len()))?;
            self.cookies.store_from_response(&cur_host, &resp);

            if matches!(resp.status_code, 301 | 302 | 303 | 307 | 308)
                && redirects < max_redirects
                && let Some(loc) = resp.header("location")
                && let Some((nh, np, npath)) = resolve_redirect_location(&cur_host, loc)
            {
                cur_host = nh;
                cur_port = np;
                cur_path = npath;
                if resp.status_code == 303 {
                    cur_method = HttpMethod::Get;
                    cur_body.clear();
                }
                continue;
            }
            return Ok((cert, resp));
        }
        Err(String::from("HTTP redirect limit exceeded"))
    }
}

#[inline]
fn seq_gt(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) > 0
}

fn parse_ipv4_literal(s: &str) -> Option<Ipv4Addr> {
    let mut parts = s.split('.');
    let a = parts.next()?.parse::<u8>().ok()?;
    let b = parts.next()?.parse::<u8>().ok()?;
    let c = parts.next()?.parse::<u8>().ok()?;
    let d = parts.next()?.parse::<u8>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some([a, b, c, d])
}

/// Global safe kernel networking stack (`LockClass::Device` — leaf hardware lock).
static KERNEL_NET: OrderedLock<KernelNetInner> =
    OrderedLock::new(LockClass::Device, KernelNetInner::empty());

// =============================================================================
// PUBLIC SAFE KERNEL API (Shared by Desktop, OTA & `linux_exec` POSIX Sockets)
// =============================================================================

pub fn local_ipv4() -> Ipv4Addr {
    KERNEL_NET.lock_checked().ip
}

pub fn gateway_ipv4() -> Ipv4Addr {
    KERNEL_NET.lock_checked().gateway
}

pub fn mac_addr() -> MacAddr {
    KERNEL_NET.lock_checked().mac
}

pub fn dns_ipv4() -> Ipv4Addr {
    KERNEL_NET.lock_checked().dns
}

pub fn stats() -> NetStats {
    KERNEL_NET.lock_checked().stats
}

pub fn resolve_host(host: &str) -> Option<Ipv4Addr> {
    KERNEL_NET.lock_checked().resolve_dns_a(host)
}

pub fn icmp_ping(dst: Ipv4Addr, timeout_ms: u64) -> Option<u64> {
    KERNEL_NET.lock_checked().icmp_ping(dst, timeout_ms)
}

pub fn live_summary() -> Option<LiveNetSummary> {
    KERNEL_NET.lock_checked().summary.clone()
}

pub fn poll_network() {
    KERNEL_NET.lock_checked().tick();
}

pub fn udp_open(bind_port: u16) -> u32 {
    KERNEL_NET.lock_checked().udp_open(bind_port)
}

pub fn udp_connect(handle: u32, dst_ip: Ipv4Addr, dst_port: u16) -> bool {
    KERNEL_NET.lock_checked().udp_connect(handle, dst_ip, dst_port)
}

pub fn udp_send(handle: u32, dst_ip: Ipv4Addr, dst_port: u16, data: &[u8]) -> Option<usize> {
    KERNEL_NET.lock_checked().udp_send(handle, dst_ip, dst_port, data)
}

pub fn udp_recv(handle: u32) -> Option<(Ipv4Addr, u16, Vec<u8>)> {
    let mut g = KERNEL_NET.lock_checked();
    g.tick();
    g.udp_recv(handle)
}

pub fn udp_has_data(handle: u32) -> bool {
    let mut g = KERNEL_NET.lock_checked();
    g.tick();
    g.udp_has_data(handle)
}

pub fn udp_local_port(handle: u32) -> u16 {
    KERNEL_NET.lock_checked().udp_local_port(handle)
}

pub fn udp_close(handle: u32) {
    KERNEL_NET.lock_checked().udp_close(handle);
}

pub fn tcp_open() -> u32 {
    KERNEL_NET.lock_checked().tcp_open()
}

pub fn tcp_start_connect(handle: u32, remote_ip: Ipv4Addr, remote_port: u16) -> bool {
    KERNEL_NET
        .lock_checked()
        .tcp_start_connect(handle, remote_ip, remote_port)
}

pub fn tcp_send(handle: u32, data: &[u8]) -> Option<usize> {
    let mut g = KERNEL_NET.lock_checked();
    g.tick();
    g.tcp_send(handle, data)
}

pub fn tcp_recv(handle: u32, out: &mut [u8]) -> (usize, bool, i32) {
    let mut g = KERNEL_NET.lock_checked();
    g.tick();
    g.tcp_recv(handle, out)
}

pub fn tcp_status(handle: u32) -> (LiveTcpState, usize, bool, i32) {
    let mut g = KERNEL_NET.lock_checked();
    g.tick();
    g.tcp_status(handle)
}

pub fn tcp_endpoints(handle: u32) -> Option<(Ipv4Addr, u16, Ipv4Addr, u16)> {
    KERNEL_NET.lock_checked().tcp_endpoints(handle)
}

pub fn tcp_close(handle: u32) {
    KERNEL_NET.lock_checked().tcp_close(handle);
}

/// Streaming chunked HTTPS download result (O(1) RAM: streams straight to persistent VirtIO-Blk disk!).
#[derive(Clone, Debug)]
pub struct StreamDownloadResult {
    pub final_host: String,
    pub final_path: String,
    pub status_code: u16,
    pub redirects_followed: usize,
    pub bytes_written: u64,
    pub sha256_hex: String,
    pub wscale_negotiated: bool,
    pub disk_dev: usize,
    pub disk_offset: u64,
}

fn parse_https_url_parts(raw: &str, cur_host: &str) -> Option<(String, u16, String)> {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("https://") {
        let (hp, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let (h, p) = match hp.rsplit_once(':') {
            Some((hh, pp)) => (hh, pp.parse::<u16>().unwrap_or(443)),
            None => (hp, 443),
        };
        return Some((h.to_string(), p, path.to_string()));
    }
    if trimmed.starts_with('/') {
        return Some((cur_host.to_string(), 443, trimmed.to_string()));
    }
    None
}

fn find_http_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn parse_status_and_headers(hdr_bytes: &[u8]) -> (u16, Option<String>, Option<u64>, bool) {
    let txt = core::str::from_utf8(hdr_bytes).unwrap_or("");
    let mut lines = txt.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let mut location = None;
    let mut content_len = None;
    let mut chunked = false;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("location") {
                location = Some(v.trim().to_string());
            } else if k.eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse::<u64>().ok();
            } else if k.eq_ignore_ascii_case("transfer-encoding")
                && v.to_ascii_lowercase().contains("chunked")
            {
                chunked = true;
            }
        }
    }
    (status, location, content_len, chunked)
}

/// Streaming RFC 9112 `Transfer-Encoding: chunked` body decoder (O(1) memory overhead).
enum ChunkedState {
    SizeLine,
    Data(usize),
    DataCr,
    DataLf,
    Done,
}

struct ChunkedDecoder {
    state: ChunkedState,
    line_buf: Vec<u8>,
}

impl ChunkedDecoder {
    fn new() -> Self {
        Self {
            state: ChunkedState::SizeLine,
            line_buf: Vec::new(),
        }
    }

    fn is_done(&self) -> bool {
        matches!(self.state, ChunkedState::Done)
    }

    fn feed(&mut self, input: &[u8]) -> Result<Vec<u8>, &'static str> {
        let mut out = Vec::with_capacity(input.len());
        let mut i = 0usize;
        while i < input.len() {
            match self.state {
                ChunkedState::Done => break,
                ChunkedState::SizeLine => {
                    let b = input[i];
                    i += 1;
                    if b == b'\n' {
                        let parsed = {
                            let line = core::str::from_utf8(&self.line_buf)
                                .map_err(|_| "non-UTF8 chunk size")?
                                .trim_end_matches('\r')
                                .split(';')
                                .next()
                                .unwrap_or("")
                                .trim();
                            if line.is_empty() {
                                None
                            } else {
                                Some(
                                    usize::from_str_radix(line, 16)
                                        .map_err(|_| "invalid hex chunk size")?,
                                )
                            }
                        };
                        self.line_buf.clear();
                        let Some(sz) = parsed else {
                            continue;
                        };
                        if sz == 0 {
                            self.state = ChunkedState::Done;
                        } else {
                            self.state = ChunkedState::Data(sz);
                        }
                    } else if self.line_buf.len() < 64 {
                        self.line_buf.push(b);
                    } else {
                        return Err("chunk size line too long");
                    }
                }
                ChunkedState::Data(rem) => {
                    let take = rem.min(input.len() - i);
                    out.extend_from_slice(&input[i..i + take]);
                    i += take;
                    if take == rem {
                        self.state = ChunkedState::DataCr;
                    } else {
                        self.state = ChunkedState::Data(rem - take);
                    }
                }
                ChunkedState::DataCr => {
                    let b = input[i];
                    i += 1;
                    if b == b'\r' {
                        self.state = ChunkedState::DataLf;
                    } else if b == b'\n' {
                        self.state = ChunkedState::SizeLine;
                    } else {
                        return Err("expected CRLF after chunk payload");
                    }
                }
                ChunkedState::DataLf => {
                    let b = input[i];
                    i += 1;
                    if b == b'\n' {
                        self.state = ChunkedState::SizeLine;
                    } else {
                        return Err("expected LF after CR in chunk framing");
                    }
                }
            }
        }
        Ok(out)
    }
}

impl KernelNetInner {
    /// Streams an HTTPS download directly to VirtIO-Blk persistent disk (`disk_dev` at `disk_offset`)
    /// in fixed 16 KiB chunks with O(1) RAM, running SHA-256, RFC 7323 WSOPT Window Scaling,
    /// and automatic HTTP `301/302/303/307/308` redirect following!
    fn https_stream_to_disk(
        &mut self,
        start_host: &str,
        start_port: u16,
        start_path: &str,
        disk_dev: usize,
        disk_offset: u64,
        max_redirects: usize,
    ) -> Result<StreamDownloadResult, String> {
        let mut cur_host = start_host.to_string();
        let mut cur_port = start_port;
        let mut cur_path = start_path.to_string();
        let mut redirects = 0usize;

        loop {
            let ip = self
                .resolve_dns_a(&cur_host)
                .ok_or_else(|| format!("DNS lookup failed for {cur_host}"))?;
            let sock = self
                .tcp_connect_blocking(ip, cur_port, 6000)
                .ok_or_else(|| format!("TCP connect failed to {cur_host}:{cur_port}"))?;
            let wscale_ok = self
                .tcp_sockets
                .get(&sock)
                .is_some_and(|c| c.wscale_negotiated);

            let mut client_random = [0u8; 32];
            let mut ephemeral_priv = [0u8; 32];
            for i in 0..4 {
                let r = diag::entropy::next_u64().to_le_bytes();
                let p = diag::entropy::next_u64().to_le_bytes();
                client_random[i * 8..(i + 1) * 8].copy_from_slice(&r);
                ephemeral_priv[i * 8..(i + 1) * 8].copy_from_slice(&p);
            }

            let now_unix = time::now_ns(time::ClockDomain::WallClock) / 1_000_000_000;
            let mut tls = Tls13Client::new_with_time(&cur_host, client_random, ephemeral_priv, now_unix);
            let ch = tls.take_tx_bytes();
            let _ = self.tcp_send(sock, &ch);

            let hs_deadline = time::monotonic_ns().saturating_add(8_000_000_000);
            let mut wire_buf = [0u8; 4096];
            while !tls.is_established() {
                if time::monotonic_ns() >= hs_deadline {
                    self.tcp_close(sock);
                    return Err(String::from("TLS 1.3 handshake timeout"));
                }
                self.tick();
                let (n, eof, err) = self.tcp_recv(sock, &mut wire_buf);
                if n > 0 {
                    if let Err(e) = tls.feed_wire_bytes(&wire_buf[..n]) {
                        self.tcp_close(sock);
                        return Err(format!("TLS 1.3 error: {e:?}"));
                    }
                    let tx = tls.take_tx_bytes();
                    if !tx.is_empty() {
                        let _ = self.tcp_send(sock, &tx);
                    }
                } else if eof || err != 0 {
                    self.tcp_close(sock);
                    return Err(format!("TCP closed during TLS handshake (err={err})"));
                } else {
                    core::hint::spin_loop();
                }
            }

            let req = build_http_get(&cur_host, &cur_path, "Ammqr-OS/5.0-Stream");
            if let Err(e) = tls.write_app_data(&req) {
                self.tcp_close(sock);
                return Err(format!("TLS write_app_data error: {e:?}"));
            }
            let tx = tls.take_tx_bytes();
            let _ = self.tcp_send(sock, &tx);

            // Stream headers first, then stream body straight to VirtIO-Blk in O(1) RAM!
            let mut hdr_buf = Vec::new();
            let mut headers_done = false;
            let mut is_chunked = false;
            let mut chunk_dec = ChunkedDecoder::new();
            let mut status_code = 0u16;
            let mut redirect_loc: Option<String> = None;
            let mut expected_len: Option<u64> = None;
            let mut bytes_written = 0u64;
            let mut hasher = ammqr_core::crypto::Sha256::new();
            let mut write_pos = disk_offset;
            let rx_deadline = time::monotonic_ns().saturating_add(25_000_000_000);

            while !tls.is_peer_closed() {
                if time::monotonic_ns() >= rx_deadline {
                    break;
                }
                self.tick();
                let (n, eof, _err) = self.tcp_recv(sock, &mut wire_buf);
                if n > 0 {
                    if let Err(e) = tls.feed_wire_bytes(&wire_buf[..n]) {
                        self.tcp_close(sock);
                        return Err(format!("TLS decrypt error: {e:?}"));
                    }
                    let chunk = tls.take_app_rx();
                    if !chunk.is_empty() {
                        if !headers_done {
                            hdr_buf.extend_from_slice(&chunk);
                            if let Some(hend) = find_http_header_end(&hdr_buf) {
                                let (st, loc, clen, chunked) = parse_status_and_headers(&hdr_buf[..hend]);
                                status_code = st;
                                redirect_loc = loc;
                                expected_len = clen;
                                is_chunked = chunked;
                                headers_done = true;
                                if matches!(st, 301 | 302 | 303 | 307 | 308) {
                                    break;
                                }
                                let body_head = &hdr_buf[hend..];
                                if !body_head.is_empty() {
                                    let decoded = if is_chunked {
                                        match chunk_dec.feed(body_head) {
                                            Ok(v) => v,
                                            Err(e) => {
                                                self.tcp_close(sock);
                                                return Err(format!("HTTP chunked decode error: {e}"));
                                            }
                                        }
                                    } else {
                                        body_head.to_vec()
                                    };
                                    if !decoded.is_empty() {
                                        hasher.update(&decoded);
                                        if !virtio::blk_write_bytes_dev(disk_dev, write_pos, &decoded) {
                                            self.tcp_close(sock);
                                            return Err(String::from("VirtIO-Blk streaming write failed"));
                                        }
                                        write_pos = write_pos.saturating_add(decoded.len() as u64);
                                        bytes_written = bytes_written.saturating_add(decoded.len() as u64);
                                    }
                                }
                                hdr_buf.clear();
                            }
                        } else {
                            let decoded = if is_chunked {
                                match chunk_dec.feed(&chunk) {
                                    Ok(v) => v,
                                    Err(e) => {
                                        self.tcp_close(sock);
                                        return Err(format!("HTTP chunked decode error: {e}"));
                                    }
                                }
                            } else {
                                chunk
                            };
                            if !decoded.is_empty() {
                                hasher.update(&decoded);
                                if !virtio::blk_write_bytes_dev(disk_dev, write_pos, &decoded) {
                                    self.tcp_close(sock);
                                    return Err(String::from("VirtIO-Blk streaming write failed"));
                                }
                                write_pos = write_pos.saturating_add(decoded.len() as u64);
                                bytes_written = bytes_written.saturating_add(decoded.len() as u64);
                            }
                        }
                        if (is_chunked && chunk_dec.is_done())
                            || expected_len.is_some_and(|clen| bytes_written >= clen)
                        {
                            break;
                        }
                    }
                } else if eof {
                    break;
                } else {
                    core::hint::spin_loop();
                }
            }

            tls.queue_close_notify();
            let close_tx = tls.take_tx_bytes();
            if !close_tx.is_empty() {
                let _ = self.tcp_send(sock, &close_tx);
            }
            self.tcp_close(sock);

            if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
                if redirects >= max_redirects {
                    return Err(String::from("HTTP redirect limit exceeded"));
                }
                let loc = redirect_loc.ok_or_else(|| String::from("redirect missing Location header"))?;
                let (nh, np, npath) = parse_https_url_parts(&loc, &cur_host)
                    .ok_or_else(|| format!("unsupported redirect target {loc}"))?;
                cur_host = nh;
                cur_port = np;
                cur_path = npath;
                redirects += 1;
                continue;
            }

            let digest = hasher.finalize();
            let mut sha_hex = String::with_capacity(64);
            for b in digest {
                sha_hex.push_str(&format!("{b:02x}"));
            }
            return Ok(StreamDownloadResult {
                final_host: cur_host,
                final_path: cur_path,
                status_code,
                redirects_followed: redirects,
                bytes_written,
                sha256_hex: sha_hex,
                wscale_negotiated: wscale_ok,
                disk_dev,
                disk_offset,
            });
        }
    }
}

pub fn https_get(host: &str, port: u16, path: &str) -> Result<(X509LeafInfo, HttpResponse), String> {
    KERNEL_NET.lock_checked().https_get(host, port, path)
}

#[allow(dead_code)]
pub fn https_post(host: &str, port: u16, path: &str, content_type: &str, body: &[u8]) -> Result<(X509LeafInfo, HttpResponse), String> {
    KERNEL_NET
        .lock_checked()
        .https_request(HttpMethod::Post, host, port, path, &[("Content-Type", content_type)], body, 4)
}

pub fn tcp_bind(handle: u32, port: u16) -> bool {
    KERNEL_NET.lock_checked().tcp_bind(handle, port)
}

pub fn tcp_listen(handle: u32) -> bool {
    KERNEL_NET.lock_checked().tcp_listen_backlog(handle, 16)
}

pub fn tcp_listen_backlog(handle: u32, backlog: usize) -> bool {
    KERNEL_NET
        .lock_checked()
        .tcp_listen_backlog(handle, backlog)
}

pub fn tcp_accept(handle: u32) -> Option<(u32, Ipv4Addr, u16)> {
    KERNEL_NET.lock_checked().tcp_accept(handle)
}

/// Fast non-blocking network bring-up for `<1.5s` production desktop mode (skips OTA CI download).
pub fn init_fast_for_desktop(hint_ip: Ipv4Addr) -> bool {
    KERNEL_NET.lock_checked().init_from_virtio(hint_ip)
}

pub fn https_stream_to_disk(
    host: &str,
    port: u16,
    path: &str,
    disk_dev: usize,
    disk_offset: u64,
    max_redirects: usize,
) -> Result<StreamDownloadResult, String> {
    KERNEL_NET
        .lock_checked()
        .https_stream_to_disk(host, port, path, disk_dev, disk_offset, max_redirects)
}

// =============================================================================
// PHASES 25 & 26 — LIVE BARE-METAL TLS 1.3 + ED25519 OTA & ORB .AQP VERIFICATION
// =============================================================================

/// Initializes the bare-metal live internet stack and verifies:
/// - **Phase 25 (`AMMQR_V3_PHASE25_LIVE_NET_TLS13_OK`):** Real wire DHCP + ARP + UDP DNS
///   (`ammqr.org`) + TCP + Pure-Rust RFC 8446 TLS 1.3 (`X25519 + ChaCha20-Poly1305`) +
///   X.509 SAN validation + live HTTPS `GET https://ammqr.org/api/v1/health`.
/// - **Phase 26 (`AMMQR_V3_PHASE26_LIVE_OTA_ORB_ED25519_OK`):** Live HTTPS signed OTA
///   manifest fetch + real RFC 8032 Ed25519 signature verification against pinned root key +
///   anti-rollback check + live HTTPS download & Ed25519/SHA-256 verification of real
///   `.aqp` v2 package (`tree`) from `https://ammqr.org`.
pub fn init_and_verify_phases_25_26(boot: &BootInfo, hint_ip: Ipv4Addr) -> LiveNetSummary {
    let arch_tag = match boot.arch {
        ArchId::X86_64 => "x86_64",
        ArchId::AArch64 => "arm64",
    };
    let pinned_pk: [u8; 32] = decode_hex_array(PINNED_AMMQR_ED25519_PUBKEY_HEX)
        .expect("valid pinned Ed25519 pubkey");

    let mut net = KERNEL_NET.lock_checked();
    let nic_ok = net.init_from_virtio(hint_ip);
    diag::assert::kassert(nic_ok, "Phase 25: VirtIO-Net DHCP/ARP initialization failed");

    // --- PHASE 25: Live DNS + ARP + TCP + RFC 8446 TLS 1.3 + HTTPS /api/v1/health ---
    let ammqr_ip = net
        .resolve_dns_a("ammqr.org")
        .expect("Phase 25: Live UDP DNS lookup for ammqr.org failed");
    let (cert, health) = net
        .https_get("ammqr.org", 443, "/api/v1/health")
        .expect("Phase 25: Live TLS 1.3 HTTPS GET https://ammqr.org/api/v1/health failed");
    let hbody = health.body_str().unwrap_or("");
    diag::assert::kassert(
        health.status_code == 200
            && cert.matched_name.eq_ignore_ascii_case("ammqr.org")
            && hbody.contains("\"service\":\"ammqr.org\""),
        "Phase 25: Live HTTPS health verification failed",
    );

    diag::logger::log(
        LogLevel::Info,
        "NET-P25",
        format_args!(
            "DHCP={}.{}.{}.{} DNS=ammqr.org->{}.{}.{}.{} TLS1.3=0x1303(X25519+ChaCha20) X509_SAN={} Issuer={} HTTPS_GET=/api/v1/health->HTTP_{}({}B)",
            net.ip[0],
            net.ip[1],
            net.ip[2],
            net.ip[3],
            ammqr_ip[0],
            ammqr_ip[1],
            ammqr_ip[2],
            ammqr_ip[3],
            cert.matched_name,
            cert.issuer_cn,
            health.status_code,
            health.body.len()
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE25",
        format_args!("AMMQR_V3_PHASE25_LIVE_NET_TLS13_OK"),
    );

    // --- PHASE 26: Live HTTPS Ed25519 OTA Manifest + Live .aqp v2 Package Download ---
    let ota_path = format!("/api/v1/ota/manifest?arch={arch_tag}");
    let (_, ota_resp) = net
        .https_get("ammqr.org", 443, &ota_path)
        .expect("Phase 26: Live HTTPS OTA manifest fetch failed");
    let obody = ota_resp.body_str().unwrap_or("");
    let manifest_raw = extract_json_object_raw(obody, "manifest")
        .expect("Phase 26: OTA manifest JSON object missing");
    let ota_ver = extract_json_str(manifest_raw, "version").unwrap_or("unknown");
    let ota_sec_ver = extract_json_u64(manifest_raw, "security_version").unwrap_or(0);
    let ota_sig_hex = extract_json_str(obody, "signature_hex")
        .expect("Phase 26: OTA signature_hex missing");
    let ota_pk_hex = extract_json_str(obody, "public_key_hex")
        .expect("Phase 26: OTA public_key_hex missing");
    let ota_pk: [u8; 32] = decode_hex_array(ota_pk_hex).expect("Phase 26: bad OTA pk hex");
    let ota_sig: [u8; 64] = decode_hex_array(ota_sig_hex).expect("Phase 26: bad OTA sig hex");

    let ota_ed25519_ok = ota_pk == pinned_pk && verify_ed25519(&pinned_pk, manifest_raw.as_bytes(), &ota_sig);
    diag::assert::kassert(
        ota_resp.status_code == 200 && ota_ed25519_ok && ota_sec_ver >= 9,
        "Phase 26: Live OTA Ed25519 cryptographic verification or anti-rollback check failed",
    );

    // Live HTTPS Orb Alchemy lookup + live download of real Ed25519-signed `tree` .aqp v2!
    let (_, lk_resp) = net
        .https_get(
            "ammqr.org",
            443,
            "/api/v1/alchemy/lookup?manager=apt&pkg=tree&arch=x86_64",
        )
        .expect("Phase 26: Live Alchemy lookup failed");
    let lk_body = lk_resp.body_str().unwrap_or("");
    let dl_path = extract_json_str(lk_body, "download_url")
        .expect("Phase 26: Alchemy download_url missing");
    let (_, aqp_resp) = net
        .https_get("ammqr.org", 443, dl_path)
        .expect("Phase 26: Live HTTPS .aqp v2 download failed");
    let aqp = &aqp_resp.body;
    diag::assert::kassert(
        aqp_resp.status_code == 200 && aqp.len() > 16 && &aqp[0..4] == b"AQP2",
        "Phase 26: Downloaded live .aqp v2 artifact invalid",
    );
    let mlen = u32::from_le_bytes([aqp[8], aqp[9], aqp[10], aqp[11]]) as usize;
    let plen = u32::from_le_bytes([aqp[12], aqp[13], aqp[14], aqp[15]]) as usize;
    diag::assert::kassert(
        16 + mlen + plen <= aqp.len(),
        "Phase 26: .aqp v2 manifest/payload bounds invalid",
    );
    let aqp_manifest_str = core::str::from_utf8(&aqp[16..16 + mlen]).unwrap_or("").trim();
    let aqp_payload = &aqp[16 + mlen..16 + mlen + plen];
    let payload_sha_actual = hex_sha256(aqp_payload);
    let payload_sha_want = extract_json_str(aqp_manifest_str, "payload_sha256").unwrap_or("");
    let aqp_sig_hex = extract_json_str(aqp_manifest_str, "signature_hex").unwrap_or("");
    let aqp_sig: [u8; 64] = decode_hex_array(aqp_sig_hex).expect("Phase 26: bad .aqp sig hex");

    // Reconstruct exact canonical manifest JSON signed by Alchemy Notary (before ,"signature_alg":...)
    let sig_marker = aqp_manifest_str
        .find(",\"signature_alg\":")
        .expect("Phase 26: .aqp manifest missing signature_alg marker");
    let canonical_aqp_json = format!("{}}}", &aqp_manifest_str[..sig_marker]);
    let orb_ed25519_ok = payload_sha_actual == payload_sha_want
        && verify_ed25519(&pinned_pk, canonical_aqp_json.as_bytes(), &aqp_sig);
    diag::assert::kassert(
        orb_ed25519_ok,
        "Phase 26: Live downloaded .aqp v2 SHA-256 or Ed25519 signature verification failed",
    );

    diag::logger::log(
        LogLevel::Info,
        "OTA-P26",
        format_args!(
            "OTA_LIVE(ver={} sec={} ed25519=VERIFIED_PINNED_ROOT) ORB_LIVE_AQP(pkg=tree size={}B sha256={}.. ed25519=VERIFIED_PINNED_ROOT)",
            ota_ver,
            ota_sec_ver,
            aqp.len(),
            &payload_sha_actual[..16]
        ),
    );
    diag::logger::log(
        LogLevel::Info,
        "PHASE26",
        format_args!("AMMQR_V3_PHASE26_LIVE_OTA_ORB_ED25519_OK"),
    );

    let summary = LiveNetSummary {
        online: true,
        ip: net.ip,
        gateway: net.gateway,
        dns: net.dns,
        ammqr_ip,
        tls_cipher: 0x1303,
        tls_san: cert.matched_name,
        tls_issuer: cert.issuer_cn,
        health_status: health.status_code,
        ota_version: ota_ver.to_string(),
        ota_sec_ver,
        ota_ed25519_ok,
        orb_pkg_name: String::from("tree"),
        orb_pkg_bytes: aqp.len(),
        orb_ed25519_ok,
    };
    net.summary = Some(summary.clone());
    summary
}
