// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled Advanced Networking Stack (`Features #51–#57, #59–#62`, `#![no_std]`, `#![forbid(unsafe_code)]`):
//! - Full **`AF_UNIX`** Stream, Datagram & SeqPacket sockets with filesystem & **Abstract Namespace** (`\0name`),
//!   **`SCM_RIGHTS`** FD passing, **`SCM_CREDENTIALS`** (`ucred`), & `SO_PEERCRED` (`#51–#53`)
//! - **`AF_NETLINK`** `NETLINK_ROUTE` (`RTM_GETLINK`/`ADDR`/`ROUTE` binary `nlmsghdr`+`rtattr`) &
//!   `NETLINK_KOBJECT_UEVENT` multicast broadcast bus (`#54–#56`)
//! - **IPv4 Policy Routing Table & LPM Engine** (`#57`)
//! - Full **Socket Option Suite** & Privileged Port Guard (`#59–#62`)

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ammqr_abi::Errno;

// =============================================================================
// 1. FULL `AF_UNIX` STREAM / DGRAM / ABSTRACT / `SCM_RIGHTS` / `SCM_CREDENTIALS` (#51–#53)
// =============================================================================

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UnixAddr {
    Unnamed,
    Path(String),
    Abstract(String), // Linux `\0name` abstract namespace socket
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnixSockType {
    Stream,
    Dgram,
    SeqPacket,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnixCred {
    pub pid: u32,
    pub uid: u32,
    pub gid: u32,
}

#[derive(Clone, Debug)]
pub struct UnixAncillary {
    pub rights_fds: Vec<i32>,
    pub creds: Option<UnixCred>,
}

#[derive(Clone, Debug)]
pub struct UnixMsg {
    pub from: UnixAddr,
    pub data: Vec<u8>,
    pub ancillary: UnixAncillary,
}

#[derive(Clone, Debug)]
struct UnixSock {
    stype: UnixSockType,
    bound: UnixAddr,
    listening: bool,
    peer: Option<u32>,
    peer_cred: UnixCred,
    pass_cred: bool,
    accept_q: VecDeque<u32>,
    rx_stream: VecDeque<u8>,
    rx_msgs: VecDeque<UnixMsg>,
    rx_rights: VecDeque<Vec<i32>>,
}

#[derive(Clone, Debug, Default)]
pub struct AfUnixSubsystem {
    socks: BTreeMap<u32, UnixSock>,
    bound_map: BTreeMap<UnixAddr, u32>,
    next_id: u32,
}

impl AfUnixSubsystem {
    pub fn new() -> Self {
        Self {
            socks: BTreeMap::new(),
            bound_map: BTreeMap::new(),
            next_id: 1,
        }
    }

    pub fn socket(&mut self, stype: UnixSockType, cred: UnixCred) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.socks.insert(
            id,
            UnixSock {
                stype,
                bound: UnixAddr::Unnamed,
                listening: false,
                peer: None,
                peer_cred: cred,
                pass_cred: false,
                accept_q: VecDeque::new(),
                rx_stream: VecDeque::new(),
                rx_msgs: VecDeque::new(),
                rx_rights: VecDeque::new(),
            },
        );
        id
    }

    pub fn bind(&mut self, id: u32, addr: UnixAddr) -> Result<(), Errno> {
        if addr == UnixAddr::Unnamed {
            return Err(Errno::Inval);
        }
        if self.bound_map.contains_key(&addr) {
            return Err(Errno::AddrInUse);
        }
        let s = self.socks.get_mut(&id).ok_or(Errno::BadHandle)?;
        s.bound = addr.clone();
        self.bound_map.insert(addr, id);
        Ok(())
    }

    pub fn listen(&mut self, id: u32) -> Result<(), Errno> {
        let s = self.socks.get_mut(&id).ok_or(Errno::BadHandle)?;
        if s.stype == UnixSockType::Dgram {
            return Err(Errno::OpNotSupp);
        }
        s.listening = true;
        Ok(())
    }

    pub fn connect(&mut self, client_id: u32, target: &UnixAddr) -> Result<(), Errno> {
        let srv_id = *self.bound_map.get(target).ok_or(Errno::NoEnt)?;
        let (stype, listening, srv_cred) = {
            let srv = self.socks.get(&srv_id).ok_or(Errno::NoEnt)?;
            (srv.stype, srv.listening, srv.peer_cred)
        };
        if stype == UnixSockType::Dgram {
            if let Some(c) = self.socks.get_mut(&client_id) {
                c.peer = Some(srv_id);
            }
            return Ok(());
        }
        if !listening {
            return Err(Errno::ConnRefused);
        }
        let cli_cred = self.socks.get(&client_id).ok_or(Errno::BadHandle)?.peer_cred;
        let accepted_id = self.socket(stype, cli_cred);
        if let Some(a) = self.socks.get_mut(&accepted_id) {
            a.peer = Some(client_id);
            a.peer_cred = cli_cred;
        }
        if let Some(c) = self.socks.get_mut(&client_id) {
            c.peer = Some(accepted_id);
            c.peer_cred = srv_cred;
        }
        if let Some(srv) = self.socks.get_mut(&srv_id) {
            srv.accept_q.push_back(accepted_id);
        }
        Ok(())
    }

    pub fn accept(&mut self, srv_id: u32) -> Result<u32, Errno> {
        let srv = self.socks.get_mut(&srv_id).ok_or(Errno::BadHandle)?;
        srv.accept_q.pop_front().ok_or(Errno::Again)
    }

    pub fn sendmsg(
        &mut self,
        id: u32,
        to: Option<&UnixAddr>,
        data: &[u8],
        rights_fds: Vec<i32>,
        sender_cred: UnixCred,
    ) -> Result<usize, Errno> {
        let (stype, from, peer_opt) = {
            let s = self.socks.get(&id).ok_or(Errno::BadHandle)?;
            (s.stype, s.bound.clone(), s.peer)
        };
        let dst_id = if let Some(addr) = to {
            *self.bound_map.get(addr).ok_or(Errno::NoEnt)?
        } else {
            peer_opt.ok_or(Errno::NotConn)?
        };
        let dst = self.socks.get_mut(&dst_id).ok_or(Errno::Pipe)?;
        if stype == UnixSockType::Stream {
            dst.rx_stream.extend(data.iter().copied());
            if !rights_fds.is_empty() {
                dst.rx_rights.push_back(rights_fds);
            }
        } else {
            dst.rx_msgs.push_back(UnixMsg {
                from,
                data: data.to_vec(),
                ancillary: UnixAncillary {
                    rights_fds,
                    creds: Some(sender_cred),
                },
            });
        }
        Ok(data.len())
    }

    pub fn recvmsg(&mut self, id: u32, max_len: usize) -> Result<UnixMsg, Errno> {
        let s = self.socks.get_mut(&id).ok_or(Errno::BadHandle)?;
        if s.stype == UnixSockType::Stream {
            if s.rx_stream.is_empty() && s.rx_rights.is_empty() {
                return Err(Errno::Again);
            }
            let take = max_len.min(s.rx_stream.len());
            let mut data = Vec::with_capacity(take);
            for _ in 0..take {
                if let Some(b) = s.rx_stream.pop_front() {
                    data.push(b);
                }
            }
            let rights_fds = s.rx_rights.pop_front().unwrap_or_default();
            Ok(UnixMsg {
                from: UnixAddr::Unnamed,
                data,
                ancillary: UnixAncillary {
                    rights_fds,
                    creds: if s.pass_cred { Some(s.peer_cred) } else { None },
                },
            })
        } else {
            s.rx_msgs.pop_front().ok_or(Errno::Again)
        }
    }

    pub fn peer_cred(&self, id: u32) -> Option<UnixCred> {
        self.socks.get(&id).map(|s| s.peer_cred)
    }

    pub fn set_pass_cred(&mut self, id: u32, enable: bool) {
        if let Some(s) = self.socks.get_mut(&id) {
            s.pass_cred = enable;
        }
    }

    /// Closes an `AF_UNIX` socket, reclaiming its `bound_map` entry and detaching its connected peer.
    pub fn close(&mut self, id: u32) -> Result<(), Errno> {
        let sock = self.socks.remove(&id).ok_or(Errno::BadHandle)?;
        if sock.bound != UnixAddr::Unnamed
            && self.bound_map.get(&sock.bound).copied() == Some(id)
        {
            self.bound_map.remove(&sock.bound);
        }
        if let Some(peer_id) = sock.peer
            && let Some(peer) = self.socks.get_mut(&peer_id)
            && peer.peer == Some(id)
        {
            peer.peer = None;
        }
        for queued_id in sock.accept_q {
            if let Some(q) = self.socks.remove(&queued_id)
                && let Some(peer_id) = q.peer
                && let Some(peer) = self.socks.get_mut(&peer_id)
                && peer.peer == Some(queued_id)
            {
                peer.peer = None;
            }
        }
        Ok(())
    }
}

// =============================================================================
// 2. `AF_NETLINK` (`NETLINK_ROUTE` + `NETLINK_KOBJECT_UEVENT` + MULTICAST, #54–#56)
// =============================================================================

pub const NETLINK_ROUTE: u32 = 0;
pub const NETLINK_KOBJECT_UEVENT: u32 = 15;

pub const NLMSG_ERROR: u16 = 2;
pub const NLMSG_DONE: u16 = 3;
pub const RTM_NEWLINK: u16 = 16;
pub const RTM_GETLINK: u16 = 18;
pub const RTM_NEWADDR: u16 = 20;
pub const RTM_GETADDR: u16 = 22;
pub const RTM_NEWROUTE: u16 = 24;
pub const RTM_GETROUTE: u16 = 26;

#[derive(Clone, Debug)]
pub struct NetlinkMsgHdr {
    pub nlmsg_len: u32,
    pub nlmsg_type: u16,
    pub nlmsg_flags: u16,
    pub nlmsg_seq: u32,
    pub nlmsg_pid: u32,
}

impl NetlinkMsgHdr {
    pub fn encode(&self, payload: &[u8]) -> Vec<u8> {
        let total = (16 + payload.len()) as u32;
        let mut out = Vec::with_capacity(total.div_ceil(4) as usize * 4);
        out.extend_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&self.nlmsg_type.to_le_bytes());
        out.extend_from_slice(&self.nlmsg_flags.to_le_bytes());
        out.extend_from_slice(&self.nlmsg_seq.to_le_bytes());
        out.extend_from_slice(&self.nlmsg_pid.to_le_bytes());
        out.extend_from_slice(payload);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        out
    }

    pub fn decode(raw: &[u8]) -> Option<(Self, &[u8])> {
        if raw.len() < 16 {
            return None;
        }
        let nlmsg_len = u32::from_le_bytes(raw[0..4].try_into().ok()?);
        if (nlmsg_len as usize) < 16 {
            return None;
        }
        let nlmsg_type = u16::from_le_bytes([raw[4], raw[5]]);
        let nlmsg_flags = u16::from_le_bytes([raw[6], raw[7]]);
        let nlmsg_seq = u32::from_le_bytes(raw[8..12].try_into().ok()?);
        let nlmsg_pid = u32::from_le_bytes(raw[12..16].try_into().ok()?);
        let end = (nlmsg_len as usize).min(raw.len());
        Some((
            Self { nlmsg_len, nlmsg_type, nlmsg_flags, nlmsg_seq, nlmsg_pid },
            &raw[16..end],
        ))
    }
}

pub fn encode_rtattr(rta_type: u16, payload: &[u8]) -> Vec<u8> {
    let rta_len = (4 + payload.len()) as u16;
    let mut out = Vec::with_capacity((rta_len as usize).div_ceil(4) * 4);
    out.extend_from_slice(&rta_len.to_le_bytes());
    out.extend_from_slice(&rta_type.to_le_bytes());
    out.extend_from_slice(payload);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    out
}

#[derive(Clone, Debug)]
struct NetlinkSock {
    proto: u32,
    port_id: u32,
    groups: BTreeSet<u32>,
    rx: VecDeque<Vec<u8>>,
}

#[derive(Clone, Debug)]
pub struct Ipv4RouteEntry {
    pub dest: [u8; 4],
    pub prefix_len: u8,
    pub gateway: [u8; 4],
    pub iface: String,
    pub metric: u32,
}

/// IPv4 Longest-Prefix-Match Policy Routing Table (`Feature #57`).
#[derive(Clone, Debug)]
pub struct Ipv4RouteManager {
    pub links: Vec<(u32, String, [u8; 4], u8, u32)>, // (ifindex, name, ip, prefix, mtu)
    pub routes: Vec<Ipv4RouteEntry>,
}

impl Default for Ipv4RouteManager {
    fn default() -> Self {
        Self::new([10, 0, 2, 15], [10, 0, 2, 2])
    }
}

impl Ipv4RouteManager {
    pub fn new(eth0_ip: [u8; 4], gw: [u8; 4]) -> Self {
        Self {
            links: vec![
                (1, String::from("lo"), [127, 0, 0, 1], 8, 65536),
                (2, String::from("eth0"), eth0_ip, 24, 1500),
            ],
            routes: vec![
                Ipv4RouteEntry { dest: [127, 0, 0, 0], prefix_len: 8, gateway: [0, 0, 0, 0], iface: String::from("lo"), metric: 0 },
                Ipv4RouteEntry { dest: [eth0_ip[0], eth0_ip[1], eth0_ip[2], 0], prefix_len: 24, gateway: [0, 0, 0, 0], iface: String::from("eth0"), metric: 10 },
                Ipv4RouteEntry { dest: [0, 0, 0, 0], prefix_len: 0, gateway: gw, iface: String::from("eth0"), metric: 100 },
            ],
        }
    }

    pub fn add_route(&mut self, entry: Ipv4RouteEntry) {
        self.routes.push(entry);
    }

    /// Longest-Prefix-Match (LPM) route lookup selecting best `(iface, next_hop)`!
    pub fn lookup(&self, target: [u8; 4]) -> Option<&Ipv4RouteEntry> {
        let t_u32 = u32::from_be_bytes(target);
        self.routes
            .iter()
            .filter(|r| {
                if r.prefix_len == 0 {
                    true
                } else {
                    let mask = !0u32 << (32 - r.prefix_len.min(32));
                    (t_u32 & mask) == (u32::from_be_bytes(r.dest) & mask)
                }
            })
            .max_by_key(|r| (r.prefix_len, u32::MAX - r.metric))
    }
}

#[derive(Clone, Debug, Default)]
pub struct NetlinkSubsystem {
    socks: BTreeMap<u32, NetlinkSock>,
    pub routing: Ipv4RouteManager,
    next_id: u32,
}

impl NetlinkSubsystem {
    pub fn new(eth0_ip: [u8; 4], gw: [u8; 4]) -> Self {
        Self {
            socks: BTreeMap::new(),
            routing: Ipv4RouteManager::new(eth0_ip, gw),
            next_id: 1,
        }
    }

    pub fn socket(&mut self, proto: u32) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.socks.insert(
            id,
            NetlinkSock {
                proto,
                port_id: id,
                groups: BTreeSet::new(),
                rx: VecDeque::new(),
            },
        );
        id
    }

    pub fn bind(&mut self, id: u32, port_id: u32, groups_mask: u32) -> Result<(), Errno> {
        let s = self.socks.get_mut(&id).ok_or(Errno::BadHandle)?;
        if port_id != 0 {
            s.port_id = port_id;
        }
        for bit in 0..32u32 {
            if (groups_mask & (1 << bit)) != 0 {
                s.groups.insert(bit + 1);
            }
        }
        Ok(())
    }

    /// Handles a `NETLINK_ROUTE` (`rtnetlink`) request (`RTM_GETLINK`, `RTM_GETADDR`, `RTM_GETROUTE`).
    pub fn send_request(&mut self, id: u32, req: &[u8]) -> Result<usize, Errno> {
        let (hdr, _payload) = NetlinkMsgHdr::decode(req).ok_or(Errno::Inval)?;
        let proto = self.socks.get(&id).ok_or(Errno::BadHandle)?.proto;
        if proto != NETLINK_ROUTE {
            return Ok(req.len());
        }
        let pid = self.socks.get(&id).map_or(0, |s| s.port_id);
        let mut replies = Vec::new();
        match hdr.nlmsg_type {
            RTM_GETLINK => {
                for (idx, name, _, _, mtu) in &self.routing.links {
                    let mut body = vec![0u8; 16]; // struct ifinfomsg
                    body[4..8].copy_from_slice(&idx.to_le_bytes());
                    let mut nbytes = name.as_bytes().to_vec();
                    nbytes.push(0);
                    body.extend_from_slice(&encode_rtattr(3, &nbytes)); // IFLA_IFNAME = 3
                    body.extend_from_slice(&encode_rtattr(4, &mtu.to_le_bytes())); // IFLA_MTU = 4
                    replies.push(NetlinkMsgHdr { nlmsg_len: 0, nlmsg_type: RTM_NEWLINK, nlmsg_flags: 2, nlmsg_seq: hdr.nlmsg_seq, nlmsg_pid: pid }.encode(&body));
                }
            }
            RTM_GETADDR => {
                for (idx, _, ip, pfx, _) in &self.routing.links {
                    let mut body = vec![0u8; 8]; // struct ifaddrmsg
                    body[0] = 2; // AF_INET
                    body[1] = *pfx;
                    body[4..8].copy_from_slice(&idx.to_le_bytes());
                    body.extend_from_slice(&encode_rtattr(1, ip)); // IFA_ADDRESS = 1
                    replies.push(NetlinkMsgHdr { nlmsg_len: 0, nlmsg_type: RTM_NEWADDR, nlmsg_flags: 2, nlmsg_seq: hdr.nlmsg_seq, nlmsg_pid: pid }.encode(&body));
                }
            }
            RTM_GETROUTE => {
                for r in &self.routing.routes {
                    let mut body = vec![0u8; 12]; // struct rtmsg
                    body[0] = 2; // AF_INET
                    body[1] = r.prefix_len;
                    body.extend_from_slice(&encode_rtattr(1, &r.dest)); // RTA_DST = 1
                    body.extend_from_slice(&encode_rtattr(5, &r.gateway)); // RTA_GATEWAY = 5
                    replies.push(NetlinkMsgHdr { nlmsg_len: 0, nlmsg_type: RTM_NEWROUTE, nlmsg_flags: 2, nlmsg_seq: hdr.nlmsg_seq, nlmsg_pid: pid }.encode(&body));
                }
            }
            _ => {
                let err_payload = (-95i32).to_le_bytes();
                replies.push(NetlinkMsgHdr { nlmsg_len: 0, nlmsg_type: NLMSG_ERROR, nlmsg_flags: 0, nlmsg_seq: hdr.nlmsg_seq, nlmsg_pid: pid }.encode(&err_payload));
            }
        }
        replies.push(NetlinkMsgHdr { nlmsg_len: 0, nlmsg_type: NLMSG_DONE, nlmsg_flags: 0, nlmsg_seq: hdr.nlmsg_seq, nlmsg_pid: pid }.encode(&0i32.to_le_bytes()));
        if let Some(s) = self.socks.get_mut(&id) {
            for r in replies {
                s.rx.push_back(r);
            }
        }
        Ok(req.len())
    }

    /// Broadcasts a `NETLINK_KOBJECT_UEVENT` hotplug event to all subscribed multicast listeners!
    pub fn broadcast_uevent(&mut self, uevent_payload: &[u8]) -> usize {
        let mut delivered = 0usize;
        for s in self.socks.values_mut() {
            if s.proto == NETLINK_KOBJECT_UEVENT && s.groups.contains(&1) {
                s.rx.push_back(uevent_payload.to_vec());
                delivered += 1;
            }
        }
        delivered
    }

    pub fn recv(&mut self, id: u32) -> Result<Vec<u8>, Errno> {
        self.socks
            .get_mut(&id)
            .ok_or(Errno::BadHandle)?
            .rx
            .pop_front()
            .ok_or(Errno::Again)
    }
}

// =============================================================================
// 3. SOCKET OPTIONS SUITE & PRIVILEGED PORT GUARD (Features #59–#62)
// =============================================================================

#[derive(Clone, Copy, Debug)]
pub struct SocketOptions {
    pub reuse_addr: bool,
    pub reuse_port: bool,
    pub keepalive: bool,
    pub tcp_nodelay: bool,
    pub linger_secs: Option<u32>,
    pub rcv_timeout_ms: u64,
    pub snd_timeout_ms: u64,
    pub rcv_buf: u32,
    pub snd_buf: u32,
    pub ip_ttl: u8,
}

impl Default for SocketOptions {
    fn default() -> Self {
        Self {
            reuse_addr: false,
            reuse_port: false,
            keepalive: false,
            tcp_nodelay: false,
            linger_secs: None,
            rcv_timeout_ms: 0,
            snd_timeout_ms: 0,
            rcv_buf: 262_144,
            snd_buf: 262_144,
            ip_ttl: 64,
        }
    }
}

/// Checks Linux privileged port binding (`port < 1024` requires `euid == 0` or `CAP_NET_BIND_SERVICE`).
pub fn check_bind_port_privilege(port: u16, euid: u32, has_cap_net_bind: bool) -> Result<(), Errno> {
    if port > 0 && port < 1024 && euid != 0 && !has_cap_net_bind {
        Err(Errno::Access)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn af_unix_abstract_scm_rights_netlink_rtnetlink_uevent_and_lpm_route() {
        let mut ux = AfUnixSubsystem::new();
        let srv = ux.socket(UnixSockType::Stream, UnixCred { pid: 10, uid: 0, gid: 0 });
        let abs = UnixAddr::Abstract(String::from("wayland-0"));
        ux.bind(srv, abs.clone()).unwrap();
        ux.listen(srv).unwrap();

        let cli = ux.socket(UnixSockType::Stream, UnixCred { pid: 20, uid: 1000, gid: 1000 });
        ux.connect(cli, &abs).unwrap();
        let acc = ux.accept(srv).unwrap();
        ux.set_pass_cred(acc, true);
        ux.sendmsg(cli, None, b"WL_SHM", vec![5, 6], UnixCred { pid: 20, uid: 1000, gid: 1000 }).unwrap();
        let msg = ux.recvmsg(acc, 64).unwrap();
        assert_eq!(msg.data, b"WL_SHM");
        assert_eq!(msg.ancillary.rights_fds, vec![5, 6]);
        assert_eq!(msg.ancillary.creds.unwrap().pid, 20);

        let mut nl = NetlinkSubsystem::new([10, 0, 2, 15], [10, 0, 2, 2]);
        let rts = nl.socket(NETLINK_ROUTE);
        let req = NetlinkMsgHdr { nlmsg_len: 0, nlmsg_type: RTM_GETLINK, nlmsg_flags: 0x301, nlmsg_seq: 1, nlmsg_pid: 0 }.encode(&[0u8; 16]);
        nl.send_request(rts, &req).unwrap();
        let rep1 = nl.recv(rts).unwrap();
        assert_eq!(NetlinkMsgHdr::decode(&rep1).unwrap().0.nlmsg_type, RTM_NEWLINK);

        let uev = nl.socket(NETLINK_KOBJECT_UEVENT);
        nl.bind(uev, 100, 1).unwrap();
        assert_eq!(nl.broadcast_uevent(b"ACTION=add\0SUBSYSTEM=drm\0"), 1);
        assert!(nl.recv(uev).unwrap().starts_with(b"ACTION=add"));

        assert_eq!(nl.routing.lookup([127, 0, 0, 5]).unwrap().iface, "lo");
        assert_eq!(nl.routing.lookup([8, 8, 8, 8]).unwrap().gateway, [10, 0, 2, 2]);
        assert_eq!(check_bind_port_privilege(80, 1000, false), Err(Errno::Access));
        assert!(check_bind_port_privilege(80, 1000, true).is_ok());
    }
}
