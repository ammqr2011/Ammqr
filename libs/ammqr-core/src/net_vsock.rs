// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas-Modeled **`AF_VSOCK`** Hypervisor-Guest Stream Socket Subsystem (`Feature #58`, `#![no_std]`, `#![forbid(unsafe_code)]`).
//!
//! Implements CID/Port addressing (`VMADDR_CID_LOCAL=1`, `VMADDR_CID_HOST=2`, guest CID `>=3`),
//! credit-based flow control (`buf_alloc`, `fwd_cnt`, `tx_cnt`), and stream `bind`/`listen`/`connect`/`accept`/`send`/`recv`.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;

use ammqr_abi::Errno;

pub const VMADDR_CID_HYPERVISOR: u32 = 0;
pub const VMADDR_CID_LOCAL: u32 = 1;
pub const VMADDR_CID_HOST: u32 = 2;
pub const VMADDR_CID_ANY: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct VsockAddr {
    pub cid: u32,
    pub port: u32,
}

#[derive(Clone, Debug)]
struct VsockConn {
    local: VsockAddr,
    remote: Option<VsockAddr>,
    listening: bool,
    peer_handle: Option<u32>,
    buf_alloc: u32,
    fwd_cnt: u32,
    tx_cnt: u32,
    accept_q: VecDeque<u32>,
    rx_buf: VecDeque<u8>,
}

/// Complete `AF_VSOCK` transport & socket state machine.
#[derive(Clone, Debug)]
pub struct AfVsockSubsystem {
    pub guest_cid: u32,
    socks: BTreeMap<u32, VsockConn>,
    listeners: BTreeMap<(u32, u32), u32>, // (cid, port) -> handle
    next_id: u32,
    next_ephemeral: u32,
}

impl Default for AfVsockSubsystem {
    fn default() -> Self {
        Self::new(3)
    }
}

impl AfVsockSubsystem {
    pub fn new(guest_cid: u32) -> Self {
        Self {
            guest_cid: guest_cid.max(3),
            socks: BTreeMap::new(),
            listeners: BTreeMap::new(),
            next_id: 1,
            next_ephemeral: 49152,
        }
    }

    pub fn socket(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        let port = self.next_ephemeral;
        self.next_ephemeral += 1;
        self.socks.insert(
            id,
            VsockConn {
                local: VsockAddr { cid: self.guest_cid, port },
                remote: None,
                listening: false,
                peer_handle: None,
                buf_alloc: 65_536,
                fwd_cnt: 0,
                tx_cnt: 0,
                accept_q: VecDeque::new(),
                rx_buf: VecDeque::new(),
            },
        );
        id
    }

    pub fn bind(&mut self, id: u32, mut addr: VsockAddr) -> Result<(), Errno> {
        if addr.cid == VMADDR_CID_ANY {
            addr.cid = self.guest_cid;
        }
        if self.listeners.contains_key(&(addr.cid, addr.port)) {
            return Err(Errno::AddrInUse);
        }
        let s = self.socks.get_mut(&id).ok_or(Errno::BadHandle)?;
        s.local = addr;
        Ok(())
    }

    pub fn listen(&mut self, id: u32) -> Result<(), Errno> {
        let s = self.socks.get_mut(&id).ok_or(Errno::BadHandle)?;
        s.listening = true;
        let key = (s.local.cid, s.local.port);
        self.listeners.insert(key, id);
        Ok(())
    }

    pub fn connect(&mut self, cli_id: u32, target: VsockAddr) -> Result<(), Errno> {
        let lookup_cid = if target.cid == VMADDR_CID_LOCAL { self.guest_cid } else { target.cid };
        let srv_id = *self
            .listeners
            .get(&(lookup_cid, target.port))
            .ok_or(Errno::ConnRefused)?;
        let cli_local = self.socks.get(&cli_id).ok_or(Errno::BadHandle)?.local;
        let child_id = self.socket();
        if let Some(ch) = self.socks.get_mut(&child_id) {
            ch.local = VsockAddr { cid: lookup_cid, port: target.port };
            ch.remote = Some(cli_local);
            ch.peer_handle = Some(cli_id);
        }
        if let Some(c) = self.socks.get_mut(&cli_id) {
            c.remote = Some(target);
            c.peer_handle = Some(child_id);
        }
        if let Some(srv) = self.socks.get_mut(&srv_id) {
            srv.accept_q.push_back(child_id);
        }
        Ok(())
    }

    pub fn accept(&mut self, srv_id: u32) -> Result<(u32, VsockAddr), Errno> {
        let child = self
            .socks
            .get_mut(&srv_id)
            .ok_or(Errno::BadHandle)?
            .accept_q
            .pop_front()
            .ok_or(Errno::Again)?;
        let peer = self.socks.get(&child).and_then(|c| c.remote).ok_or(Errno::BadHandle)?;
        Ok((child, peer))
    }

    /// Credit-checked stream send respecting peer's advertised `buf_alloc - (tx_cnt - peer.fwd_cnt)`!
    pub fn send(&mut self, id: u32, data: &[u8]) -> Result<usize, Errno> {
        let (peer_id, tx_cnt) = {
            let s = self.socks.get(&id).ok_or(Errno::BadHandle)?;
            (s.peer_handle.ok_or(Errno::NotConn)?, s.tx_cnt)
        };
        let peer = self.socks.get_mut(&peer_id).ok_or(Errno::Pipe)?;
        let in_flight = tx_cnt.wrapping_sub(peer.fwd_cnt);
        let credit = peer.buf_alloc.saturating_sub(in_flight) as usize;
        if credit == 0 {
            return Err(Errno::Again);
        }
        let take = data.len().min(credit);
        peer.rx_buf.extend(&data[..take]);
        if let Some(s) = self.socks.get_mut(&id) {
            s.tx_cnt = s.tx_cnt.wrapping_add(take as u32);
        }
        Ok(take)
    }

    pub fn recv(&mut self, id: u32, max_len: usize) -> Result<Vec<u8>, Errno> {
        let s = self.socks.get_mut(&id).ok_or(Errno::BadHandle)?;
        if s.rx_buf.is_empty() {
            return Err(Errno::Again);
        }
        let take = max_len.min(s.rx_buf.len());
        let mut out = Vec::with_capacity(take);
        for _ in 0..take {
            if let Some(b) = s.rx_buf.pop_front() {
                out.push(b);
            }
        }
        s.fwd_cnt = s.fwd_cnt.wrapping_add(take as u32);
        Ok(out)
    }

    /// Closes an `AF_VSOCK` socket, removing any listener binding and clearing peer references.
    pub fn close(&mut self, id: u32) -> Result<(), Errno> {
        let sock = self.socks.remove(&id).ok_or(Errno::BadHandle)?;
        let key = (sock.local.cid, sock.local.port);
        if self.listeners.get(&key).copied() == Some(id) {
            self.listeners.remove(&key);
        }
        if let Some(peer_id) = sock.peer_handle
            && let Some(peer) = self.socks.get_mut(&peer_id)
            && peer.peer_handle == Some(id)
        {
            peer.peer_handle = None;
        }
        for queued_id in sock.accept_q {
            if let Some(q) = self.socks.remove(&queued_id)
                && let Some(peer_id) = q.peer_handle
                && let Some(peer) = self.socks.get_mut(&peer_id)
                && peer.peer_handle == Some(queued_id)
            {
                peer.peer_handle = None;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn af_vsock_credit_stream_accept_and_exchange() {
        let mut vs = AfVsockSubsystem::new(3);
        let srv = vs.socket();
        vs.bind(srv, VsockAddr { cid: VMADDR_CID_ANY, port: 4040 }).unwrap();
        vs.listen(srv).unwrap();

        let cli = vs.socket();
        vs.connect(cli, VsockAddr { cid: VMADDR_CID_LOCAL, port: 4040 }).unwrap();
        let (acc, _) = vs.accept(srv).unwrap();
        assert_eq!(vs.send(cli, b"KATA_AGENT_RPC").unwrap(), 14);
        assert_eq!(vs.recv(acc, 64).unwrap(), b"KATA_AGENT_RPC");

        // Closing listener & peer releases port binding and detaches peer cleanly
        vs.close(acc).unwrap();
        assert_eq!(vs.send(cli, b"after-close"), Err(Errno::NotConn));
        vs.close(srv).unwrap();
        let srv2 = vs.socket();
        vs.bind(srv2, VsockAddr { cid: VMADDR_CID_ANY, port: 4040 }).unwrap();
    }
}
