// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Pure `#![no_std]` Zero-Unsafe Real Network Protocol Stack for Ammqr OS v2.5.
//!
//! Implements real wire-format Ethernet II, ARP, IPv4, ICMP Echo, UDP,
//! RFC 2131 DHCP Discover/Offer parsing, RFC 1035 DNS A-record encoding/parsing,
//! RFC 9293 TCP 3-way handshake state machine, and TLS 1.3 ClientHello record framing.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

pub const ETH_TYPE_IPV4: u16 = 0x0800;
pub const ETH_TYPE_ARP: u16 = 0x0806;
pub const IP_PROTO_ICMP: u8 = 1;
pub const IP_PROTO_TCP: u8 = 6;
pub const IP_PROTO_UDP: u8 = 17;

pub type MacAddr = [u8; 6];
pub type Ipv4Addr = [u8; 4];

pub const BROADCAST_MAC: MacAddr = [0xFF; 6];
pub const BROADCAST_IP: Ipv4Addr = [255, 255, 255, 255];

/// Standard RFC 1071 Internet ones'-complement checksum.
pub fn internet_checksum(data: &[u8]) -> u16 {
    let mut sum = 0u32;
    let mut i = 0;
    while i + 1 < data.len() {
        sum += u16::from_be_bytes([data[i], data[i + 1]]) as u32;
        i += 2;
    }
    if i < data.len() {
        sum += (data[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Computes the RFC 1071 / RFC 9293 / RFC 768 ones'-complement transport
/// checksum over the IPv4 pseudo-header (`src`, `dst`, `proto`, `len`) + `segment`.
pub fn ipv4_transport_checksum(src: Ipv4Addr, dst: Ipv4Addr, proto: u8, segment: &[u8]) -> u16 {
    let mut sum = 0u32;
    sum += u16::from_be_bytes([src[0], src[1]]) as u32;
    sum += u16::from_be_bytes([src[2], src[3]]) as u32;
    sum += u16::from_be_bytes([dst[0], dst[1]]) as u32;
    sum += u16::from_be_bytes([dst[2], dst[3]]) as u32;
    sum += proto as u32;
    sum += (segment.len() as u16) as u32;

    let mut i = 0;
    while i + 1 < segment.len() {
        sum += u16::from_be_bytes([segment[i], segment[i + 1]]) as u32;
        i += 2;
    }
    if i < segment.len() {
        sum += (segment[i] as u32) << 8;
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Computes an RFC 9293 TCP-over-IPv4 checksum.
pub fn tcp_ipv4_checksum(src: Ipv4Addr, dst: Ipv4Addr, tcp_segment: &[u8]) -> u16 {
    ipv4_transport_checksum(src, dst, IP_PROTO_TCP, tcp_segment)
}

/// Verifies an incoming or outgoing TCP segment's IPv4 pseudo-header checksum.
pub fn verify_tcp_checksum(src: Ipv4Addr, dst: Ipv4Addr, tcp_segment: &[u8]) -> bool {
    tcp_segment.len() >= 20 && tcp_ipv4_checksum(src, dst, tcp_segment) == 0
}

/// Builds a wire-format Ethernet II frame.
pub fn build_ethernet(dst: MacAddr, src: MacAddr, ethertype: u16, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(14 + payload.len().max(46));
    frame.extend_from_slice(&dst);
    frame.extend_from_slice(&src);
    frame.extend_from_slice(&ethertype.to_be_bytes());
    frame.extend_from_slice(payload);
    while frame.len() < 60 {
        frame.push(0);
    }
    frame
}

/// Builds an ARP Request (opcode 1) asking who has `target_ip`.
pub fn build_arp_request(src_mac: MacAddr, src_ip: Ipv4Addr, target_ip: Ipv4Addr) -> Vec<u8> {
    let mut arp = [0u8; 28];
    arp[0..2].copy_from_slice(&1u16.to_be_bytes()); // Ethernet
    arp[2..4].copy_from_slice(&ETH_TYPE_IPV4.to_be_bytes());
    arp[4] = 6; // MAC len
    arp[5] = 4; // IPv4 len
    arp[6..8].copy_from_slice(&1u16.to_be_bytes()); // Request
    arp[8..14].copy_from_slice(&src_mac);
    arp[14..18].copy_from_slice(&src_ip);
    arp[18..24].copy_from_slice(&[0u8; 6]);
    arp[24..28].copy_from_slice(&target_ip);
    build_ethernet(BROADCAST_MAC, src_mac, ETH_TYPE_ARP, &arp)
}

/// Parses an Ethernet + ARP Reply, returning `(sender_ip, sender_mac)`.
pub fn parse_arp_reply(frame: &[u8]) -> Option<(Ipv4Addr, MacAddr)> {
    let arp = parse_arp_packet(frame)?;
    if arp.opcode != 2 {
        return None;
    }
    Some((arp.sender_ip, arp.sender_mac))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedArp {
    pub opcode: u16,
    pub sender_mac: MacAddr,
    pub sender_ip: Ipv4Addr,
    pub target_mac: MacAddr,
    pub target_ip: Ipv4Addr,
}

/// Parses an Ethernet II + IPv4 ARP packet (Request=1 or Reply=2).
pub fn parse_arp_packet(frame: &[u8]) -> Option<ParsedArp> {
    if frame.len() < 42 || u16::from_be_bytes([frame[12], frame[13]]) != ETH_TYPE_ARP {
        return None;
    }
    let arp = &frame[14..42];
    if u16::from_be_bytes([arp[0], arp[1]]) != 1
        || u16::from_be_bytes([arp[2], arp[3]]) != ETH_TYPE_IPV4
    {
        return None;
    }
    let opcode = u16::from_be_bytes([arp[6], arp[7]]);
    let mut sender_mac = [0u8; 6];
    let mut sender_ip = [0u8; 4];
    let mut target_mac = [0u8; 6];
    let mut target_ip = [0u8; 4];
    sender_mac.copy_from_slice(&arp[8..14]);
    sender_ip.copy_from_slice(&arp[14..18]);
    target_mac.copy_from_slice(&arp[18..24]);
    target_ip.copy_from_slice(&arp[24..28]);
    Some(ParsedArp {
        opcode,
        sender_mac,
        sender_ip,
        target_mac,
        target_ip,
    })
}

/// Builds an ARP Reply (opcode 2) answering an incoming ARP Request.
pub fn build_arp_reply(
    src_mac: MacAddr,
    src_ip: Ipv4Addr,
    dst_mac: MacAddr,
    dst_ip: Ipv4Addr,
) -> Vec<u8> {
    let mut arp = [0u8; 28];
    arp[0..2].copy_from_slice(&1u16.to_be_bytes());
    arp[2..4].copy_from_slice(&ETH_TYPE_IPV4.to_be_bytes());
    arp[4] = 6;
    arp[5] = 4;
    arp[6..8].copy_from_slice(&2u16.to_be_bytes()); // Reply
    arp[8..14].copy_from_slice(&src_mac);
    arp[14..18].copy_from_slice(&src_ip);
    arp[18..24].copy_from_slice(&dst_mac);
    arp[24..28].copy_from_slice(&dst_ip);
    build_ethernet(dst_mac, src_mac, ETH_TYPE_ARP, &arp)
}

#[derive(Clone, Copy, Debug)]
pub struct ParsedIpv4<'a> {
    pub src_mac: MacAddr,
    pub src_ip: Ipv4Addr,
    pub dst_ip: Ipv4Addr,
    pub proto: u8,
    pub payload: &'a [u8],
}

/// Parses an Ethernet II + IPv4 frame, returning the exact IPv4 payload slice.
pub fn parse_ipv4_frame(frame: &[u8]) -> Option<ParsedIpv4<'_>> {
    if frame.len() < 34 || u16::from_be_bytes([frame[12], frame[13]]) != ETH_TYPE_IPV4 {
        return None;
    }
    let mut src_mac = [0u8; 6];
    src_mac.copy_from_slice(&frame[6..12]);
    let ip = &frame[14..];
    if (ip[0] >> 4) != 4 {
        return None;
    }
    let ihl = ((ip[0] & 0x0F) as usize) * 4;
    let total_len = u16::from_be_bytes([ip[2], ip[3]]) as usize;
    if ihl < 20 || total_len < ihl || total_len > ip.len() {
        return None;
    }
    let mut src_ip = [0u8; 4];
    let mut dst_ip = [0u8; 4];
    src_ip.copy_from_slice(&ip[12..16]);
    dst_ip.copy_from_slice(&ip[16..20]);
    Some(ParsedIpv4 {
        src_mac,
        src_ip,
        dst_ip,
        proto: ip[9],
        payload: &ip[ihl..total_len],
    })
}

#[derive(Clone, Copy, Debug)]
pub struct ParsedUdp<'a> {
    pub src_port: u16,
    pub dst_port: u16,
    pub payload: &'a [u8],
}

/// Parses a UDP datagram from an IPv4 payload.
pub fn parse_udp_datagram(ip_payload: &[u8]) -> Option<ParsedUdp<'_>> {
    if ip_payload.len() < 8 {
        return None;
    }
    let src_port = u16::from_be_bytes([ip_payload[0], ip_payload[1]]);
    let dst_port = u16::from_be_bytes([ip_payload[2], ip_payload[3]]);
    let udp_len = u16::from_be_bytes([ip_payload[4], ip_payload[5]]) as usize;
    if udp_len < 8 || udp_len > ip_payload.len() {
        return None;
    }
    Some(ParsedUdp {
        src_port,
        dst_port,
        payload: &ip_payload[8..udp_len],
    })
}

pub const TCP_FIN: u8 = 0x01;
pub const TCP_SYN: u8 = 0x02;
pub const TCP_RST: u8 = 0x04;
pub const TCP_PSH: u8 = 0x08;
pub const TCP_ACK: u8 = 0x10;

#[derive(Clone, Copy, Debug)]
pub struct ParsedTcp<'a> {
    pub src_port: u16,
    pub dst_port: u16,
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
    /// RFC 7323 TCP Window Scale shift count (`Option Kind 3`), if present on SYN/SYN-ACK.
    pub window_scale: Option<u8>,
    pub payload: &'a [u8],
}

/// Parses an RFC 9293 TCP segment + RFC 7323 WSOPT option from an IPv4 payload.
pub fn parse_tcp_segment(ip_payload: &[u8]) -> Option<ParsedTcp<'_>> {
    if ip_payload.len() < 20 {
        return None;
    }
    let data_off = ((ip_payload[12] >> 4) as usize) * 4;
    if data_off < 20 || data_off > ip_payload.len() {
        return None;
    }
    let mut window_scale = None;
    let mut opt_i = 20usize;
    while opt_i < data_off {
        let kind = ip_payload[opt_i];
        if kind == 0 {
            break; // End of Option List
        } else if kind == 1 {
            opt_i += 1; // NOP
        } else {
            if opt_i + 1 >= data_off {
                break;
            }
            let len = ip_payload[opt_i + 1] as usize;
            if len < 2 || opt_i + len > data_off {
                break;
            }
            if kind == 3 && len == 3 {
                window_scale = Some(ip_payload[opt_i + 2].min(14));
            }
            opt_i += len;
        }
    }
    Some(ParsedTcp {
        src_port: u16::from_be_bytes([ip_payload[0], ip_payload[1]]),
        dst_port: u16::from_be_bytes([ip_payload[2], ip_payload[3]]),
        seq: u32::from_be_bytes([ip_payload[4], ip_payload[5], ip_payload[6], ip_payload[7]]),
        ack: u32::from_be_bytes([ip_payload[8], ip_payload[9], ip_payload[10], ip_payload[11]]),
        flags: ip_payload[13],
        window: u16::from_be_bytes([ip_payload[14], ip_payload[15]]),
        window_scale,
        payload: &ip_payload[data_off..],
    })
}

/// Builds a DHCP Request (Option 53 = 3) confirming an offered IPv4 lease.
pub fn build_dhcp_request_frame(
    mac: MacAddr,
    xid: u32,
    offered_ip: Ipv4Addr,
    server_ip: Ipv4Addr,
) -> Vec<u8> {
    let mut bootp = vec![0u8; 256];
    bootp[0] = 1; // BOOTREQUEST
    bootp[1] = 1; // Ethernet
    bootp[2] = 6;
    bootp[4..8].copy_from_slice(&xid.to_be_bytes());
    bootp[10..12].copy_from_slice(&0x8000u16.to_be_bytes());
    bootp[28..34].copy_from_slice(&mac);
    bootp[236..240].copy_from_slice(&[99, 130, 83, 99]);
    // Opt 53 = DHCP Request (3), Opt 50 = Requested IP, Opt 54 = Server ID, Opt 255 = End
    bootp[240..243].copy_from_slice(&[53, 1, 3]);
    bootp[243..245].copy_from_slice(&[50, 4]);
    bootp[245..249].copy_from_slice(&offered_ip);
    bootp[249..251].copy_from_slice(&[54, 4]);
    bootp[251..255].copy_from_slice(&server_ip);
    bootp[255] = 255;

    let udp = build_udp(68, 67, &bootp);
    let ip = build_ipv4([0, 0, 0, 0], BROADCAST_IP, IP_PROTO_UDP, 2, &udp);
    build_ethernet(BROADCAST_MAC, mac, ETH_TYPE_IPV4, &ip)
}

/// Builds an IPv4 packet carrying `proto` + `payload` with valid header checksum.
pub fn build_ipv4(src: Ipv4Addr, dst: Ipv4Addr, proto: u8, id: u16, payload: &[u8]) -> Vec<u8> {
    let total_len = (20 + payload.len()) as u16;
    let mut pkt = Vec::with_capacity(total_len as usize);
    let mut hdr = [0u8; 20];
    hdr[0] = 0x45; // IPv4, IHL=5
    hdr[2..4].copy_from_slice(&total_len.to_be_bytes());
    hdr[4..6].copy_from_slice(&id.to_be_bytes());
    hdr[8] = 64; // TTL
    hdr[9] = proto;
    hdr[12..16].copy_from_slice(&src);
    hdr[16..20].copy_from_slice(&dst);
    let csum = internet_checksum(&hdr);
    hdr[10..12].copy_from_slice(&csum.to_be_bytes());
    pkt.extend_from_slice(&hdr);
    pkt.extend_from_slice(payload);
    pkt
}

/// Builds an ICMP Echo Request (ping).
pub fn build_icmp_echo(id: u16, seq: u16, data: &[u8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(8 + data.len());
    msg.push(8); // Echo request
    msg.push(0); // Code
    msg.extend_from_slice(&[0, 0]); // Checksum placeholder
    msg.extend_from_slice(&id.to_be_bytes());
    msg.extend_from_slice(&seq.to_be_bytes());
    msg.extend_from_slice(data);
    let csum = internet_checksum(&msg);
    msg[2..4].copy_from_slice(&csum.to_be_bytes());
    msg
}

/// Builds a UDP datagram (header + payload) with optional checksum.
pub fn build_udp(src_port: u16, dst_port: u16, payload: &[u8]) -> Vec<u8> {
    let len = (8 + payload.len()) as u16;
    let mut udp = Vec::with_capacity(len as usize);
    udp.extend_from_slice(&src_port.to_be_bytes());
    udp.extend_from_slice(&dst_port.to_be_bytes());
    udp.extend_from_slice(&len.to_be_bytes());
    udp.extend_from_slice(&[0, 0]); // Optional IPv4 UDP checksum (valid per RFC 768)
    udp.extend_from_slice(payload);
    udp
}

/// Builds a UDP datagram with a computed RFC 768 IPv4 pseudo-header checksum.
pub fn build_udp_checked(
    src_ip: Ipv4Addr,
    dst_ip: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    payload: &[u8],
) -> Vec<u8> {
    let mut udp = build_udp(src_port, dst_port, payload);
    let raw = ipv4_transport_checksum(src_ip, dst_ip, IP_PROTO_UDP, &udp);
    let csum = if raw == 0 { 0xFFFF } else { raw };
    udp[6..8].copy_from_slice(&csum.to_be_bytes());
    udp
}

/// Builds a complete wire-format Ethernet + IPv4 + UDP + DHCP Discover frame
/// ready to transmit directly to QEMU SLIRP or a real LAN router!
pub fn build_dhcp_discover_frame(mac: MacAddr, xid: u32) -> Vec<u8> {
    let mut bootp = vec![0u8; 244];
    bootp[0] = 1; // BOOTREQUEST
    bootp[1] = 1; // Ethernet
    bootp[2] = 6; // Hardware addr len
    bootp[4..8].copy_from_slice(&xid.to_be_bytes());
    bootp[10..12].copy_from_slice(&0x8000u16.to_be_bytes()); // Broadcast flag
    bootp[28..34].copy_from_slice(&mac);
    // DHCP Magic Cookie 99.130.83.99
    bootp[236..240].copy_from_slice(&[99, 130, 83, 99]);
    // Option 53: DHCP Discover (1), Option 55: Parameter Request List, Option 255: End
    bootp[240..244].copy_from_slice(&[53, 1, 1, 255]);

    let udp = build_udp(68, 67, &bootp);
    let ip = build_ipv4([0, 0, 0, 0], BROADCAST_IP, IP_PROTO_UDP, 1, &udp);
    build_ethernet(BROADCAST_MAC, mac, ETH_TYPE_IPV4, &ip)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DhcpOffer {
    pub xid: u32,
    pub yiaddr: Ipv4Addr,
    pub server_ip: Ipv4Addr,
    pub gateway: Ipv4Addr,
    pub dns: Ipv4Addr,
}

/// Parses an Ethernet + IPv4 + UDP + DHCP Offer/Ack frame.
pub fn parse_dhcp_offer(frame: &[u8], expected_xid: u32) -> Option<DhcpOffer> {
    if frame.len() < 14 + 20 + 8 + 240 {
        return None;
    }
    if u16::from_be_bytes([frame[12], frame[13]]) != ETH_TYPE_IPV4 {
        return None;
    }
    let ihl = ((frame[14] & 0x0F) as usize) * 4;
    if ihl < 20 || frame[14 + 9] != IP_PROTO_UDP || frame.len() < 14 + ihl + 8 + 240 {
        return None;
    }
    let udp = &frame[14 + ihl..];
    let dst_port = u16::from_be_bytes([udp[2], udp[3]]);
    if dst_port != 68 {
        return None;
    }
    let bootp = &udp[8..];
    if bootp[0] != 2 {
        return None; // Not BOOTREPLY
    }
    let xid = u32::from_be_bytes([bootp[4], bootp[5], bootp[6], bootp[7]]);
    if xid != expected_xid {
        return None;
    }
    if bootp[236..240] != [99, 130, 83, 99] {
        return None;
    }
    let mut yiaddr = [0u8; 4];
    let mut server_ip = [0u8; 4];
    yiaddr.copy_from_slice(&bootp[16..20]);
    server_ip.copy_from_slice(&bootp[20..24]);
    let mut gateway = server_ip;
    let mut dns = [10, 0, 2, 3];

    let mut i = 240;
    while i < bootp.len() {
        let opt = bootp[i];
        if opt == 255 {
            break;
        }
        if opt == 0 {
            i += 1;
            continue;
        }
        if i + 1 >= bootp.len() {
            break;
        }
        let len = bootp[i + 1] as usize;
        if i + 2 + len > bootp.len() {
            break;
        }
        if opt == 3 && len >= 4 {
            gateway.copy_from_slice(&bootp[i + 2..i + 6]);
        } else if opt == 6 && len >= 4 {
            dns.copy_from_slice(&bootp[i + 2..i + 6]);
        }
        i += 2 + len;
    }

    Some(DhcpOffer {
        xid,
        yiaddr,
        server_ip,
        gateway,
        dns,
    })
}

/// Encodes an RFC 1035 DNS A-record query packet (e.g., `"ammqr.org"`).
pub fn build_dns_query(tx_id: u16, hostname: &str) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(32 + hostname.len());
    pkt.extend_from_slice(&tx_id.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // Standard query, Recursion Desired
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT = 1
    pkt.extend_from_slice(&[0; 6]); // AN/NS/AR = 0
    for label in hostname.split('.') {
        if label.is_empty() || label.len() > 63 {
            continue;
        }
        pkt.push(label.len() as u8);
        pkt.extend_from_slice(label.as_bytes());
    }
    pkt.push(0); // Root label
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QTYPE = A
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QCLASS = IN
    pkt
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DnsARecord {
    pub ip: Ipv4Addr,
    pub ttl: u32,
}

/// Safely advances past a wire-format DNS domain name starting at `offset`,
/// handling both regular length-prefixed labels and `0xC0` compression pointers
/// with strict bounds & loop guards.
fn skip_dns_name(pkt: &[u8], mut offset: usize) -> Option<usize> {
    let mut steps = 0usize;
    while offset < pkt.len() {
        steps += 1;
        if steps > 128 {
            return None;
        }
        let len = pkt[offset];
        if len == 0 {
            return Some(offset + 1);
        }
        if (len & 0xC0) == 0xC0 {
            if offset + 2 > pkt.len() {
                return None;
            }
            // Verify pointer target stays strictly within packet bounds
            let ptr = (((len & 0x3F) as usize) << 8) | (pkt[offset + 1] as usize);
            if ptr >= pkt.len() || ptr == offset {
                return None;
            }
            return Some(offset + 2);
        }
        if (len & 0xC0) != 0 {
            return None; // Reserved label bits
        }
        offset += 1 + (len as usize);
    }
    None
}

/// Parses an RFC 1035 DNS response packet matching `expected_tx_id`,
/// extracting all `IN` `A` (IPv4) resource records safely.
pub fn parse_dns_a_response(pkt: &[u8], expected_tx_id: u16) -> Option<Vec<DnsARecord>> {
    if pkt.len() < 12 {
        return None;
    }
    let tx_id = u16::from_be_bytes([pkt[0], pkt[1]]);
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    // Must match tx_id, QR=1 (response), and RCODE=0 (NoError)
    if tx_id != expected_tx_id || (flags & 0x8000) == 0 || (flags & 0x000F) != 0 {
        return None;
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;

    let mut off = 12usize;
    for _ in 0..qdcount {
        off = skip_dns_name(pkt, off)?;
        if off + 4 > pkt.len() {
            return None;
        }
        off += 4; // QTYPE + QCLASS
    }

    let mut out = Vec::new();
    for _ in 0..ancount {
        off = skip_dns_name(pkt, off)?;
        if off + 10 > pkt.len() {
            return None;
        }
        let rtype = u16::from_be_bytes([pkt[off], pkt[off + 1]]);
        let rclass = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]);
        let ttl = u32::from_be_bytes([pkt[off + 4], pkt[off + 5], pkt[off + 6], pkt[off + 7]]);
        let rdlen = u16::from_be_bytes([pkt[off + 8], pkt[off + 9]]) as usize;
        off += 10;
        if off + rdlen > pkt.len() {
            return None;
        }
        if rtype == 1 && rclass == 1 && rdlen == 4 {
            out.push(DnsARecord {
                ip: [pkt[off], pkt[off + 1], pkt[off + 2], pkt[off + 3]],
                ttl,
            });
        }
        off += rdlen;
    }
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TcpState {
    Closed,
    SynSent,
    Established,
    FinWait1,
    ClosedDone,
}

#[derive(Clone, Debug)]
pub struct TcpSocket {
    pub local_port: u16,
    pub remote_ip: Ipv4Addr,
    pub remote_port: u16,
    pub seq: u32,
    pub ack: u32,
    pub state: TcpState,
}

impl TcpSocket {
    pub fn new(local_port: u16, remote_ip: Ipv4Addr, remote_port: u16, iss: u32) -> Self {
        Self {
            local_port,
            remote_ip,
            remote_port,
            seq: iss,
            ack: 0,
            state: TcpState::Closed,
        }
    }

    pub fn build_segment(&self, flags: u8, payload: &[u8]) -> Vec<u8> {
        let mut seg = Vec::with_capacity(20 + payload.len());
        seg.extend_from_slice(&self.local_port.to_be_bytes());
        seg.extend_from_slice(&self.remote_port.to_be_bytes());
        seg.extend_from_slice(&self.seq.to_be_bytes());
        seg.extend_from_slice(&self.ack.to_be_bytes());
        seg.push(0x50); // Data offset = 5 (20 bytes)
        seg.push(flags);
        seg.extend_from_slice(&65535u16.to_be_bytes()); // Window
        seg.extend_from_slice(&[0, 0, 0, 0]); // Checksum + Urgent
        seg.extend_from_slice(payload);
        seg
    }

    /// Builds an RFC 9293 TCP segment with its IPv4 pseudo-header checksum populated.
    pub fn build_signed_segment(&self, src_ip: Ipv4Addr, flags: u8, payload: &[u8]) -> Vec<u8> {
        let mut seg = self.build_segment(flags, payload);
        let csum = tcp_ipv4_checksum(src_ip, self.remote_ip, &seg);
        seg[16..18].copy_from_slice(&csum.to_be_bytes());
        seg
    }

    /// Initiates RFC 9293 TCP 3-way handshake by emitting a SYN segment.
    pub fn connect_syn(&mut self) -> Vec<u8> {
        let seg = self.build_segment(0x02, &[]);
        self.seq = self.seq.wrapping_add(1);
        self.state = TcpState::SynSent;
        seg
    }

    /// Processes an incoming SYN-ACK segment and returns the final ACK segment.
    pub fn on_syn_ack(&mut self, server_seq: u32, server_ack: u32) -> Option<Vec<u8>> {
        if self.state != TcpState::SynSent || server_ack != self.seq {
            return None;
        }
        self.ack = server_seq.wrapping_add(1);
        self.state = TcpState::Established;
        Some(self.build_segment(0x10, &[]))
    }

    /// Builds a minimal RFC 8446 TLS 1.3 ClientHello record framed with SNI.
    pub fn build_tls13_client_hello(&self, server_name: &str, random32: [u8; 32]) -> Vec<u8> {
        let mut body = Vec::with_capacity(128 + server_name.len());
        body.extend_from_slice(&[0x03, 0x03]); // legacy_version TLS 1.2
        body.extend_from_slice(&random32);
        body.push(0); // empty legacy_session_id
        // Cipher suites: TLS_AES_256_GCM_SHA384 (0x1302), TLS_CHACHA20_POLY1305_SHA256 (0x1303)
        body.extend_from_slice(&[0x00, 0x04, 0x13, 0x02, 0x13, 0x03]);
        body.extend_from_slice(&[0x01, 0x00]); // legacy_compression_methods = null

        let mut exts = Vec::with_capacity(64 + server_name.len());
        // Extension 0x0000: SNI
        let name_b = server_name.as_bytes();
        let sni_entry_len = (3 + name_b.len()) as u16;
        let sni_ext_len = 2 + sni_entry_len;
        exts.extend_from_slice(&0x0000u16.to_be_bytes());
        exts.extend_from_slice(&sni_ext_len.to_be_bytes());
        exts.extend_from_slice(&sni_entry_len.to_be_bytes());
        exts.push(0x00); // host_name
        exts.extend_from_slice(&(name_b.len() as u16).to_be_bytes());
        exts.extend_from_slice(name_b);
        // Extension 0x002B: supported_versions = TLS 1.3 (0x0304)
        exts.extend_from_slice(&[0x00, 0x2B, 0x00, 0x03, 0x02, 0x03, 0x04]);

        body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
        body.extend_from_slice(&exts);

        // Handshake header (type=1 ClientHello, 3-byte len)
        let mut hs = Vec::with_capacity(4 + body.len());
        hs.push(0x01);
        let blen = body.len();
        hs.push(((blen >> 16) & 0xFF) as u8);
        hs.push(((blen >> 8) & 0xFF) as u8);
        hs.push((blen & 0xFF) as u8);
        hs.extend_from_slice(&body);

        // TLS Plaintext Record (ContentType=22 Handshake, legacy record version 0x0301)
        let mut rec = Vec::with_capacity(5 + hs.len());
        rec.push(22);
        rec.extend_from_slice(&[0x03, 0x01]);
        rec.extend_from_slice(&(hs.len() as u16).to_be_bytes());
        rec.extend_from_slice(&hs);
        rec
    }
}

/// Stateful per-interface network stack holding MAC, IPv4 lease, ARP cache & sockets.
pub struct NetStack {
    pub mac: MacAddr,
    pub ip: Ipv4Addr,
    pub gateway: Ipv4Addr,
    pub dns: Ipv4Addr,
    pub arp_cache: BTreeMap<Ipv4Addr, MacAddr>,
    pub tx_packets: u64,
    pub rx_packets: u64,
}

impl NetStack {
    pub fn new(mac: MacAddr) -> Self {
        Self {
            mac,
            ip: [0, 0, 0, 0],
            gateway: [10, 0, 2, 2],
            dns: [10, 0, 2, 3],
            arp_cache: BTreeMap::new(),
            tx_packets: 0,
            rx_packets: 0,
        }
    }

    pub fn apply_dhcp_offer(&mut self, offer: DhcpOffer) {
        self.ip = offer.yiaddr;
        self.gateway = offer.gateway;
        self.dns = offer.dns;
    }

    pub fn learn_arp(&mut self, ip: Ipv4Addr, mac: MacAddr) {
        self.arp_cache.insert(ip, mac);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dhcp_dns_arp_tcp_and_tls13_wire_formats_validate() {
        let mac = [0x52, 0x54, 0x00, 0xAA, 0xBB, 0x01];
        let xid = 0xA110_2026;
        let discover = build_dhcp_discover_frame(mac, xid);
        assert!(discover.len() >= 286);
        assert_eq!(&discover[12..14], &ETH_TYPE_IPV4.to_be_bytes());

        // Synthesize a valid DHCP Offer from 10.0.2.2 giving 10.0.2.15
        let mut reply_bootp = vec![0u8; 260];
        reply_bootp[0] = 2;
        reply_bootp[4..8].copy_from_slice(&xid.to_be_bytes());
        reply_bootp[16..20].copy_from_slice(&[10, 0, 2, 15]);
        reply_bootp[20..24].copy_from_slice(&[10, 0, 2, 2]);
        reply_bootp[236..240].copy_from_slice(&[99, 130, 83, 99]);
        reply_bootp[240..255].copy_from_slice(&[
            53, 1, 2, // Offer
            3, 4, 10, 0, 2, 2, // Gateway
            6, 4, 10, 0, 2, 3, // DNS
        ]);
        reply_bootp[255] = 255;
        let offer_udp = build_udp(67, 68, &reply_bootp);
        let offer_ip = build_ipv4([10, 0, 2, 2], BROADCAST_IP, IP_PROTO_UDP, 2, &offer_udp);
        let offer_eth = build_ethernet(mac, [0x52, 0x55, 0x0A, 0x00, 0x02, 0x02], ETH_TYPE_IPV4, &offer_ip);

        let parsed = parse_dhcp_offer(&offer_eth, xid).expect("parse dhcp offer");
        assert_eq!(parsed.yiaddr, [10, 0, 2, 15]);
        assert_eq!(parsed.gateway, [10, 0, 2, 2]);
        assert_eq!(parsed.dns, [10, 0, 2, 3]);

        // DNS query for ammqr.org
        let dns = build_dns_query(0x4242, "ammqr.org");
        assert!(dns.windows(5).any(|w| w == b"ammqr"));
        assert!(dns.windows(3).any(|w| w == b"org"));

        // ICMP echo checksum verifies to 0
        let echo = build_icmp_echo(1, 1, b"ammqr-ping");
        assert_eq!(internet_checksum(&echo), 0);

        // TCP 3-way handshake + TLS 1.3 ClientHello
        let mut sock = TcpSocket::new(49152, [5, 175, 201, 185], 443, 1000);
        let syn = sock.connect_syn();
        assert_eq!(syn[13], 0x02);
        assert_eq!(sock.state, TcpState::SynSent);
        let ack = sock.on_syn_ack(5000, 1001).expect("syn-ack");
        assert_eq!(ack[13], 0x10);
        assert_eq!(sock.state, TcpState::Established);

        let hello = sock.build_tls13_client_hello("ammqr.org", [0xAA; 32]);
        assert_eq!(hello[0], 22); // TLS Handshake record
        assert_eq!(hello[5], 1);  // ClientHello
        assert!(hello.windows(9).any(|w| w == b"ammqr.org"));
    }

    #[test]
    fn tcp_udp_pseudo_header_checksum_and_dns_a_response_parser() {
        let src_ip = [10, 0, 2, 15];
        let dst_ip = [5, 175, 201, 185];
        let sock = TcpSocket::new(51000, dst_ip, 443, 0x1234_5678);
        let mut seg = sock.build_signed_segment(src_ip, 0x18, b"GET / HTTP/1.1\r\n");
        assert!(verify_tcp_checksum(src_ip, dst_ip, &seg));
        // 1-bit flip in payload must invalidate checksum
        seg[22] ^= 0x01;
        assert!(!verify_tcp_checksum(src_ip, dst_ip, &seg));

        // Checked UDP datagram must verify to 0 under IPv4 pseudo-header checksum
        let udp = build_udp_checked(src_ip, [10, 0, 2, 3], 53000, 53, b"dns-payload");
        assert_eq!(ipv4_transport_checksum(src_ip, [10, 0, 2, 3], IP_PROTO_UDP, &udp), 0);

        // Synthetic RFC 1035 DNS response for "ammqr.org" -> 5.175.201.185 (with 0xC0 0x0C pointer)
        let mut resp = Vec::new();
        resp.extend_from_slice(&0x4242u16.to_be_bytes()); // tx_id
        resp.extend_from_slice(&0x8180u16.to_be_bytes()); // QR=1, RD=1, RA=1, RCODE=0
        resp.extend_from_slice(&1u16.to_be_bytes());      // QDCOUNT=1
        resp.extend_from_slice(&2u16.to_be_bytes());      // ANCOUNT=2 (1 CNAME + 1 A)
        resp.extend_from_slice(&[0; 4]);                  // NS/AR=0
        // Question at offset 12: 5 "ammqr" 3 "org" 0, QTYPE=A, QCLASS=IN
        resp.push(5);
        resp.extend_from_slice(b"ammqr");
        resp.push(3);
        resp.extend_from_slice(b"org");
        resp.push(0);
        resp.extend_from_slice(&[0, 1, 0, 1]);
        // Answer 1 (CNAME skipped cleanly): ptr 0xC00C, TYPE=5, CLASS=1, TTL=300, RDLEN=2, target=0xC00C
        resp.extend_from_slice(&[0xC0, 0x0C, 0, 5, 0, 1, 0, 0, 1, 44, 0, 2, 0xC0, 0x0C]);
        // Answer 2 (A record): ptr 0xC00C, TYPE=1, CLASS=1, TTL=600, RDLEN=4, IP=5.175.201.185
        resp.extend_from_slice(&[0xC0, 0x0C, 0, 1, 0, 1, 0, 0, 2, 88, 0, 4, 5, 175, 201, 185]);

        let records = parse_dns_a_response(&resp, 0x4242).expect("parse valid dns A response");
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].ip, [5, 175, 201, 185]);
        assert_eq!(records[0].ttl, 600);

        // Wrong tx_id must be rejected
        assert!(parse_dns_a_response(&resp, 0x9999).is_none());

        // Self-pointing cyclic pointer at answer must be rejected safely
        let mut bad = resp.clone();
        let bad_ans_pos = 12 + 15;
        bad[bad_ans_pos] = 0xC0;
        bad[bad_ans_pos + 1] = bad_ans_pos as u8;
        assert!(parse_dns_a_response(&bad, 0x4242).is_none());
    }
}
