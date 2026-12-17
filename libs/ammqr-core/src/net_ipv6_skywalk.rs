// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Dual-Stack IPv6 (`bsd/netinet6/`)**, **TCP CUBIC + SACK + RFC 6298 RTT**,
//! **Stateful `PF` Firewall**, **`utun` Virtual Tunnel**, and **`Skywalk` Zero-Copy Packet Ring**
//! (`bsd/skywalk/`, `#![no_std]`, `#![forbid(unsafe_code)]`).

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

pub const ETH_TYPE_IPV6: u16 = 0x86DD;
pub const IPV6_NEXT_TCP: u8 = 6;
pub const IPV6_NEXT_UDP: u8 = 17;
pub const IPV6_NEXT_ICMPV6: u8 = 58;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ipv6Addr(pub [u8; 16]);

impl Ipv6Addr {
    pub const LOOPBACK: Self = Self([0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    pub const ALL_ROUTERS_MULTICAST: Self =
        Self([0xFF, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2]);

    /// Derives an RFC 4862 SLAAC link-local `fe80::` address from a 48-bit Ethernet MAC (EUI-64).
    pub const fn slaac_link_local(mac: [u8; 6]) -> Self {
        Self([
            0xFE,
            0x80,
            0,
            0,
            0,
            0,
            0,
            0,
            mac[0] ^ 0x02,
            mac[1],
            mac[2],
            0xFF,
            0xFE,
            mac[3],
            mac[4],
            mac[5],
        ])
    }

    /// Combines a 64-bit Router Advertisement prefix with a MAC EUI-64 interface identifier.
    pub const fn slaac_global(prefix64: [u8; 8], mac: [u8; 6]) -> Self {
        Self([
            prefix64[0],
            prefix64[1],
            prefix64[2],
            prefix64[3],
            prefix64[4],
            prefix64[5],
            prefix64[6],
            prefix64[7],
            mac[0] ^ 0x02,
            mac[1],
            mac[2],
            0xFF,
            0xFE,
            mac[3],
            mac[4],
            mac[5],
        ])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv6Header {
    pub traffic_class: u8,
    pub flow_label: u32,
    pub payload_len: u16,
    pub next_header: u8,
    pub hop_limit: u8,
    pub src: Ipv6Addr,
    pub dst: Ipv6Addr,
}

/// Builds a 40-byte RFC 8200 IPv6 packet (`header + payload`).
pub fn build_ipv6_packet(hdr: &Ipv6Header, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + payload.len());
    let ver_tc_fl: u32 = (6u32 << 28)
        | ((hdr.traffic_class as u32) << 20)
        | (hdr.flow_label & 0x000F_FFFF);
    out.extend_from_slice(&ver_tc_fl.to_be_bytes());
    out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    out.push(hdr.next_header);
    out.push(hdr.hop_limit);
    out.extend_from_slice(&hdr.src.0);
    out.extend_from_slice(&hdr.dst.0);
    out.extend_from_slice(payload);
    out
}

/// Parses an RFC 8200 IPv6 packet, returning `(Ipv6Header, payload_slice)`.
pub fn parse_ipv6_packet(raw: &[u8]) -> Option<(Ipv6Header, &[u8])> {
    if raw.len() < 40 || (raw[0] >> 4) != 6 {
        return None;
    }
    let ver_tc_fl = u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let payload_len = u16::from_be_bytes([raw[4], raw[5]]);
    let end = 40usize.checked_add(payload_len as usize)?;
    if end > raw.len() {
        return None;
    }
    let mut src = [0u8; 16];
    let mut dst = [0u8; 16];
    src.copy_from_slice(&raw[8..24]);
    dst.copy_from_slice(&raw[24..40]);
    Some((
        Ipv6Header {
            traffic_class: ((ver_tc_fl >> 20) & 0xFF) as u8,
            flow_label: ver_tc_fl & 0x000F_FFFF,
            payload_len,
            next_header: raw[6],
            hop_limit: raw[7],
            src: Ipv6Addr(src),
            dst: Ipv6Addr(dst),
        },
        &raw[40..end],
    ))
}

/// Computes RFC 8200 IPv6 upper-layer pseudo-header checksum (`ICMPv6`, `UDP`, `TCP`).
pub fn ipv6_pseudo_checksum(src: Ipv6Addr, dst: Ipv6Addr, next_hdr: u8, payload: &[u8]) -> u16 {
    let mut sum = 0u32;
    let add_slice = |s: &[u8], acc: &mut u32| {
        let mut i = 0;
        while i + 1 < s.len() {
            *acc = acc.wrapping_add(u16::from_be_bytes([s[i], s[i + 1]]) as u32);
            i += 2;
        }
        if i < s.len() {
            *acc = acc.wrapping_add((s[i] as u32) << 8);
        }
    };
    add_slice(&src.0, &mut sum);
    add_slice(&dst.0, &mut sum);
    sum = sum.wrapping_add((payload.len() as u32) >> 16);
    sum = sum.wrapping_add((payload.len() as u32) & 0xFFFF);
    sum = sum.wrapping_add(next_hdr as u32);
    add_slice(payload, &mut sum);
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Builds an RFC 4861 NDP Router Solicitation (`ICMPv6 type=133`) for SLAAC discovery.
pub fn build_ndp_router_solicitation(src_ll: Ipv6Addr, mac: [u8; 6]) -> Vec<u8> {
    let mut icmp = vec![
        133u8, 0, // Type=133 (RS), Code=0
        0, 0, // Checksum placeholder
        0, 0, 0, 0, // Reserved
        1, 1, // Option: Source Link-Layer Address (type=1, len=1 unit of 8B)
        mac[0], mac[1], mac[2], mac[3], mac[4], mac[5],
    ];
    let csum = ipv6_pseudo_checksum(src_ll, Ipv6Addr::ALL_ROUTERS_MULTICAST, IPV6_NEXT_ICMPV6, &icmp);
    icmp[2..4].copy_from_slice(&csum.to_be_bytes());
    build_ipv6_packet(
        &Ipv6Header {
            traffic_class: 0,
            flow_label: 0,
            payload_len: icmp.len() as u16,
            next_header: IPV6_NEXT_ICMPV6,
            hop_limit: 255,
            src: src_ll,
            dst: Ipv6Addr::ALL_ROUTERS_MULTICAST,
        },
        &icmp,
    )
}

// =============================================================================
// MODERN TCP CUBIC CONGESTION CONTROL + SACK + RFC 6298 DYNAMIC RTT/RTO
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SackBlock {
    pub left_edge: u32,
    pub right_edge: u32,
}

/// RFC 9438 TCP CUBIC + SACK + RFC 6298 Jacobson/Karels dynamic RTO state machine.
#[derive(Clone, Debug)]
pub struct TcpCubicEngine {
    pub mss: u32,
    pub cwnd: u32,
    pub ssthresh: u32,
    pub w_max: u32,
    pub epoch_start_ms: u64,
    pub srtt_us: u64,
    pub rttvar_us: u64,
    pub rto_ms: u64,
    pub dup_acks: u32,
    pub in_fast_recovery: bool,
    pub sack_blocks: Vec<SackBlock>,
    pub fast_retransmits: u64,
}

impl TcpCubicEngine {
    pub fn new(mss: u32) -> Self {
        let m = mss.max(536);
        Self {
            mss: m,
            cwnd: m * 10, // RFC 6928 IW10
            ssthresh: 64 * 1024 * 1024,
            w_max: 0,
            epoch_start_ms: 0,
            srtt_us: 0,
            rttvar_us: 0,
            rto_ms: 200,
            dup_acks: 0,
            in_fast_recovery: false,
            sack_blocks: Vec::new(),
            fast_retransmits: 0,
        }
    }

    /// RFC 6298 SRTT / RTTVAR / RTO estimator from a measured RTT sample (`rtt_us`).
    pub fn update_rtt(&mut self, rtt_us: u64) {
        let r = rtt_us.max(50);
        if self.srtt_us == 0 {
            self.srtt_us = r;
            self.rttvar_us = r / 2;
        } else {
            let diff = self.srtt_us.abs_diff(r);
            self.rttvar_us = (3 * self.rttvar_us + diff) / 4;
            self.srtt_us = (7 * self.srtt_us + r) / 8;
        }
        let rto_us = self.srtt_us.saturating_add((4 * self.rttvar_us).max(50_000));
        self.rto_ms = (rto_us / 1000).clamp(50, 30_000);
    }

    /// Processes a new ACK advancing `acked_bytes` at `now_ms`.
    pub fn on_ack(&mut self, acked_bytes: u32, now_ms: u64, sacks: &[SackBlock]) {
        self.dup_acks = 0;
        self.in_fast_recovery = false;
        self.sack_blocks.clear();
        self.sack_blocks.extend_from_slice(&sacks[..sacks.len().min(4)]);

        if self.cwnd < self.ssthresh {
            // Slow Start (exponential growth)
            self.cwnd = self.cwnd.saturating_add(acked_bytes.min(self.mss * 2));
            return;
        }
        // RFC 9438 CUBIC Congestion Avoidance (integer fixed-point cubic approximation)
        if self.epoch_start_ms == 0 {
            self.epoch_start_ms = now_ms;
            if self.w_max < self.cwnd {
                self.w_max = self.cwnd;
            }
        }
        let t_sec = now_ms.saturating_sub(self.epoch_start_ms) / 1000;
        let k_sec = integer_cbrt(((self.w_max / self.mss).max(1) * 3) / 4);
        let dt = t_sec.abs_diff(k_sec);
        let cubic_delta_segs = (dt.saturating_mul(dt).saturating_mul(dt) * 4) / 10;
        let target_segs = if t_sec >= k_sec {
            (self.w_max / self.mss).saturating_add(cubic_delta_segs as u32)
        } else {
            (self.w_max / self.mss).saturating_sub(cubic_delta_segs as u32)
        };
        let cur_segs = (self.cwnd / self.mss).max(1);
        let inc = if target_segs > cur_segs {
            ((target_segs - cur_segs) * self.mss) / cur_segs
        } else {
            (self.mss * self.mss) / self.cwnd.max(1)
        };
        self.cwnd = self.cwnd.saturating_add(inc.max(1)).min(16 * 1024 * 1024);
    }

    /// Processes a duplicate ACK (triggers Fast Retransmit + CUBIC beta=0.7 reduction on 3rd dupACK!).
    pub fn on_dup_ack(&mut self, now_ms: u64) -> bool {
        self.dup_acks += 1;
        if self.dup_acks == 3 && !self.in_fast_recovery {
            self.in_fast_recovery = true;
            self.fast_retransmits += 1;
            self.w_max = self.cwnd;
            self.ssthresh = ((self.cwnd as u64 * 7) / 10).max((self.mss * 2) as u64) as u32;
            self.cwnd = self.ssthresh;
            self.epoch_start_ms = now_ms;
            return true;
        }
        false
    }
}

fn integer_cbrt(v: u32) -> u64 {
    let mut x = 0u64;
    while (x + 1) * (x + 1) * (x + 1) <= v as u64 {
        x += 1;
    }
    x
}

// =============================================================================
// XNU `PF` STATEFUL PACKET FILTER & `utun` VIRTUAL VPN TUNNEL
// =============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PfAction {
    Pass,
    Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PfDirection {
    Inbound,
    Outbound,
}

#[derive(Clone, Copy, Debug)]
pub struct PfRule {
    pub action: PfAction,
    pub direction: PfDirection,
    pub proto: Option<u8>,
    pub dst_port: Option<u16>,
    pub keep_state: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PfFirewall {
    rules: Vec<PfRule>,
    /// Active stateful flows `(proto, dst_port, src_port)` allowing return traffic automatically!
    state_table: BTreeMap<(u8, u16, u16), u64>,
    pub passed: u64,
    pub blocked: u64,
    pub state_hits: u64,
}

impl PfFirewall {
    pub const fn new() -> Self {
        Self {
            rules: Vec::new(),
            state_table: BTreeMap::new(),
            passed: 0,
            blocked: 0,
            state_hits: 0,
        }
    }

    pub fn add_rule(&mut self, rule: PfRule) {
        self.rules.push(rule);
    }

    pub fn evaluate(
        &mut self,
        dir: PfDirection,
        proto: u8,
        src_port: u16,
        dst_port: u16,
        now_ms: u64,
    ) -> PfAction {
        // Return traffic matching an existing outbound state entry passes immediately!
        if dir == PfDirection::Inbound && self.state_table.contains_key(&(proto, src_port, dst_port)) {
            self.state_hits += 1;
            self.passed += 1;
            return PfAction::Pass;
        }
        let mut verdict = PfAction::Pass;
        let mut keep = false;
        for r in &self.rules {
            if r.direction != dir {
                continue;
            }
            if r.proto.is_some_and(|p| p != proto) {
                continue;
            }
            if r.dst_port.is_some_and(|p| p != dst_port) {
                continue;
            }
            verdict = r.action;
            keep = r.keep_state;
        }
        if verdict == PfAction::Pass {
            self.passed += 1;
            if keep && dir == PfDirection::Outbound {
                self.state_table.insert((proto, dst_port, src_port), now_ms);
            }
        } else {
            self.blocked += 1;
        }
        verdict
    }
}

/// XNU `utun` L3 virtual tunnel interface (`/dev/utun0`) for VPN / WireGuard userspace daemons.
#[derive(Clone, Debug)]
pub struct UtunDevice {
    pub unit: u16,
    pub mtu: u16,
    pub up: bool,
    tx_to_daemon: VecDeque<Vec<u8>>,
    rx_from_daemon: VecDeque<Vec<u8>>,
}

impl UtunDevice {
    pub fn new(unit: u16, mtu: u16) -> Self {
        Self {
            unit,
            mtu: mtu.clamp(576, 9000),
            up: true,
            tx_to_daemon: VecDeque::new(),
            rx_from_daemon: VecDeque::new(),
        }
    }

    pub fn inject_from_kernel(&mut self, pkt: Vec<u8>) -> Result<(), Errno> {
        if !self.up || pkt.len() > self.mtu as usize {
            return Err(Errno::Range);
        }
        self.tx_to_daemon.push_back(pkt);
        Ok(())
    }

    pub fn daemon_read(&mut self) -> Option<Vec<u8>> {
        self.tx_to_daemon.pop_front()
    }

    pub fn daemon_write(&mut self, pkt: Vec<u8>) -> Result<(), Errno> {
        if !self.up || pkt.len() > self.mtu as usize {
            return Err(Errno::Range);
        }
        self.rx_from_daemon.push_back(pkt);
        Ok(())
    }

    pub fn kernel_poll(&mut self) -> Option<Vec<u8>> {
        self.rx_from_daemon.pop_front()
    }
}

// =============================================================================
// XNU `Skywalk` ZERO-COPY SHARED PACKET SLOT RING (`bsd/skywalk/`)
// =============================================================================

pub const SKYWALK_SLOT_BYTES: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkywalkDescriptor {
    pub slot_idx: u16,
    pub len: u16,
    pub flags: u16,
}

/// Zero-copy packet arena + TX/RX descriptor rings matching XNU `Skywalk` channels:
/// producer writes directly into a pre-allocated slot and hands over ONLY a 6-byte descriptor!
#[derive(Clone, Debug)]
pub struct SkywalkChannel {
    pool: Vec<[u8; SKYWALK_SLOT_BYTES]>,
    free_slots: VecDeque<u16>,
    tx_ring: VecDeque<SkywalkDescriptor>,
    rx_ring: VecDeque<SkywalkDescriptor>,
    pub zero_copy_packets: u64,
    pub zero_copy_bytes: u64,
}

impl SkywalkChannel {
    pub fn new(slot_count: usize) -> Self {
        let n = slot_count.clamp(4, 256);
        let mut free_slots = VecDeque::with_capacity(n);
        for i in 0..n {
            free_slots.push_back(i as u16);
        }
        Self {
            pool: vec![[0u8; SKYWALK_SLOT_BYTES]; n],
            free_slots,
            tx_ring: VecDeque::new(),
            rx_ring: VecDeque::new(),
            zero_copy_packets: 0,
            zero_copy_bytes: 0,
        }
    }

    pub fn alloc_slot(&mut self) -> Option<u16> {
        self.free_slots.pop_front()
    }

    pub fn slot_buf_mut(&mut self, slot_idx: u16) -> Option<&mut [u8; SKYWALK_SLOT_BYTES]> {
        self.pool.get_mut(slot_idx as usize)
    }

    pub fn slot_buf(&self, slot_idx: u16) -> Option<&[u8; SKYWALK_SLOT_BYTES]> {
        self.pool.get(slot_idx as usize)
    }

    pub fn submit_tx(&mut self, desc: SkywalkDescriptor) -> Result<(), Errno> {
        if (desc.slot_idx as usize) >= self.pool.len() || (desc.len as usize) > SKYWALK_SLOT_BYTES {
            return Err(Errno::Inval);
        }
        self.tx_ring.push_back(desc);
        self.zero_copy_packets += 1;
        self.zero_copy_bytes += desc.len as u64;
        Ok(())
    }

    pub fn complete_tx_to_rx(&mut self) -> Option<SkywalkDescriptor> {
        let d = self.tx_ring.pop_front()?;
        self.rx_ring.push_back(d);
        Some(d)
    }

    pub fn pop_rx(&mut self) -> Option<SkywalkDescriptor> {
        self.rx_ring.pop_front()
    }

    pub fn recycle_slot(&mut self, slot_idx: u16) {
        if (slot_idx as usize) < self.pool.len() {
            self.free_slots.push_back(slot_idx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv6_ndp_cubic_pf_utun_and_skywalk_zero_copy() {
        let mac = [0x52, 0x54, 0x00, 0xAA, 0xBB, 0x01];
        let ll = Ipv6Addr::slaac_link_local(mac);
        let rs = build_ndp_router_solicitation(ll, mac);
        let (hdr, payload) = parse_ipv6_packet(&rs).expect("valid IPv6 RS");
        assert_eq!(hdr.next_header, IPV6_NEXT_ICMPV6);
        assert_eq!(payload[0], 133);
        assert_eq!(ipv6_pseudo_checksum(hdr.src, hdr.dst, IPV6_NEXT_ICMPV6, payload), 0);

        let mut cubic = TcpCubicEngine::new(1400);
        cubic.update_rtt(12_000);
        assert!(cubic.rto_ms >= 50 && cubic.rto_ms <= 200);
        let before = cubic.cwnd;
        cubic.on_ack(2800, 100, &[SackBlock { left_edge: 1000, right_edge: 2400 }]);
        assert!(cubic.cwnd > before);
        assert!(!cubic.on_dup_ack(120));
        assert!(!cubic.on_dup_ack(121));
        assert!(cubic.on_dup_ack(122)); // 3rd dupACK triggers fast retransmit!
        assert_eq!(cubic.fast_retransmits, 1);

        let mut pf = PfFirewall::new();
        pf.add_rule(PfRule { action: PfAction::Block, direction: PfDirection::Inbound, proto: None, dst_port: None, keep_state: false });
        pf.add_rule(PfRule { action: PfAction::Pass, direction: PfDirection::Outbound, proto: Some(6), dst_port: Some(443), keep_state: true });
        assert_eq!(pf.evaluate(PfDirection::Inbound, 6, 443, 50000, 1), PfAction::Block);
        assert_eq!(pf.evaluate(PfDirection::Outbound, 6, 50000, 443, 2), PfAction::Pass);
        // Stateful return packet from :443 -> :50000 now passes automatically!
        assert_eq!(pf.evaluate(PfDirection::Inbound, 6, 443, 50000, 3), PfAction::Pass);
        assert_eq!(pf.state_hits, 1);

        let mut utun = UtunDevice::new(0, 1500);
        utun.inject_from_kernel(rs.clone()).unwrap();
        let d_pkt = utun.daemon_read().unwrap();
        assert_eq!(d_pkt.len(), rs.len());

        let mut sw = SkywalkChannel::new(16);
        let s = sw.alloc_slot().unwrap();
        sw.slot_buf_mut(s).unwrap()[..12].copy_from_slice(b"SKYWALK_0CPY");
        sw.submit_tx(SkywalkDescriptor { slot_idx: s, len: 12, flags: 0 }).unwrap();
        let _ = sw.complete_tx_to_rx().unwrap();
        let rx = sw.pop_rx().unwrap();
        assert_eq!(&sw.slot_buf(rx.slot_idx).unwrap()[..rx.len as usize], b"SKYWALK_0CPY");
        sw.recycle_slot(rx.slot_idx);
    }
}
