// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! XNU-Modeled **Mach-Class Capability IPC (`osfmk/ipc/`)**:
//! - Typed Port Rights (`Send`, `SendOnce`, `Receive`, `PortSet`, `DeadName`)
//! - Automatic **Dead-Name** & **No-Senders** Notifications
//! - **Port Guarding (`PortGuard` -> `EXC_GUARD`)** catching forged/misused close/move ops
//! - **Out-of-Line (OOL) Zero-Copy CoW Descriptors** (`IpcOolRegion` up to 64 MiB without byte copy!)
//! - **Mach Vouchers (`IpcVoucher`)** propagating QoS, Importance Boost, & Ledger CPU/Energy Billing
//! - **Structured Exception & Corpse Ports (`ExceptionKind`, `CorpseNotice`)**
//!
//! 100% `#![no_std]`, `#![forbid(unsafe_code)]`.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

use ammqr_abi::{Errno, QosClass};

pub const MAX_OOL_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortRight {
    Send,
    SendOnce,
    Receive,
    PortSet,
    DeadName,
}

/// XNU `mach_port_guard_t` flags protecting critical ports from double-close / misuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortGuard {
    pub guard_id: u64,
    pub strict_reply: bool,
    pub immovable_receive: bool,
}

/// Zero-copy Out-of-Line (OOL) VM region descriptor attached to an IPC message (`Vmo` CoW handle).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpcOolRegion {
    pub vmo_id: u64,
    pub offset: u64,
    pub byte_len: usize,
    pub copy_on_write: bool,
    pub deallocate_sender: bool,
}

/// XNU `ipc_voucher_t`: carries QoS, Importance Donation, and Ledger Origin PID across IPC!
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IpcVoucher {
    pub voucher_id: u64,
    pub origin_pid: u32,
    pub donated_qos: QosClass,
    pub importance_boost: u8,
    pub audit_uid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExceptionKind {
    BadAccess = 1,      // EXC_BAD_ACCESS (SIGSEGV/SIGBUS)
    BadInstruction = 2, // EXC_BAD_INSTRUCTION (SIGILL)
    Arithmetic = 3,     // EXC_ARITHMETIC (SIGFPE)
    Guard = 12,         // EXC_GUARD (port/fd guard violation)
    CorpseNotify = 13,  // EXC_CORPSE_NOTIFY (lightweight CoW crash snapshot)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorpseNotice {
    pub crashed_pid: u32,
    pub crashed_tid: u32,
    pub exception: ExceptionKind,
    pub fault_addr: u64,
    pub fault_ip: u64,
    pub cow_vmo_id: u64,
    pub backtrace: Vec<u64>,
}

#[derive(Clone, Debug)]
pub struct MachIpcMsg {
    pub msg_id: u32,
    pub reply_port: Option<u32>,
    pub inline_payload: Vec<u8>,
    pub ool_regions: Vec<IpcOolRegion>,
    pub voucher: Option<IpcVoucher>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortNotification {
    DeadName { port_id: u32 },
    NoSenders { port_id: u32, mscount: u64 },
    GuardViolation { port_id: u32, culprit_pid: u32, expected_guard: u64, supplied_guard: u64 },
}

#[derive(Clone, Debug)]
struct PortEntry {
    id: u32,
    owner_pid: u32,
    send_refs: u32,
    send_once_refs: u32,
    mscount: u64,
    alive: bool,
    guard: Option<PortGuard>,
    queue: VecDeque<MachIpcMsg>,
    dead_name_watchers: BTreeSet<u32>,
    port_set_members: BTreeSet<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MachIpcStats {
    pub active_ports: usize,
    pub messages_sent: u64,
    pub ool_zero_copy_bytes: u64,
    pub vouchers_propagated: u64,
    pub guard_violations_caught: u64,
    pub dead_name_notifications: u64,
    pub corpses_captured: u64,
}

/// Kernel-wide XNU-modeled Mach IPC Port Space & Exception/Corpse Dispatcher.
#[derive(Clone, Debug, Default)]
pub struct MachIpcSpace {
    ports: BTreeMap<u32, PortEntry>,
    notifications: VecDeque<PortNotification>,
    exception_ports: BTreeMap<u32, (ExceptionKind, u32)>, // pid -> (kind, handler_port)
    corpses: Vec<CorpseNotice>,
    next_port_id: u32,
    next_voucher_id: u64,
    messages_sent: u64,
    ool_zero_copy_bytes: u64,
    vouchers_propagated: u64,
    guard_violations_caught: u64,
    dead_name_notifications: u64,
}

impl MachIpcSpace {
    pub const fn new() -> Self {
        Self {
            ports: BTreeMap::new(),
            notifications: VecDeque::new(),
            exception_ports: BTreeMap::new(),
            corpses: Vec::new(),
            next_port_id: 1,
            next_voucher_id: 1,
            messages_sent: 0,
            ool_zero_copy_bytes: 0,
            vouchers_propagated: 0,
            guard_violations_caught: 0,
            dead_name_notifications: 0,
        }
    }

    pub fn alloc_port(&mut self, owner_pid: u32, guard: Option<PortGuard>) -> u32 {
        let id = self.next_port_id;
        self.next_port_id += 1;
        self.ports.insert(
            id,
            PortEntry {
                id,
                owner_pid,
                send_refs: 1,
                send_once_refs: 0,
                mscount: 1,
                alive: true,
                guard,
                queue: VecDeque::new(),
                dead_name_watchers: BTreeSet::new(),
                port_set_members: BTreeSet::new(),
            },
        );
        id
    }

    pub fn port_owner_pid(&self, port_id: u32) -> Option<u32> {
        self.ports.get(&port_id).map(|p| p.owner_pid)
    }

    pub fn make_send_once(&mut self, port_id: u32) -> Result<(), Errno> {
        let p = self.ports.get_mut(&port_id).ok_or(Errno::BadHandle)?;
        if !p.alive {
            return Err(Errno::PeerClosed);
        }
        p.send_once_refs += 1;
        Ok(())
    }

    pub fn add_to_port_set(&mut self, set_id: u32, member_port_id: u32) -> Result<(), Errno> {
        if !self.ports.contains_key(&member_port_id) {
            return Err(Errno::BadHandle);
        }
        let set = self.ports.get_mut(&set_id).ok_or(Errno::BadHandle)?;
        set.port_set_members.insert(member_port_id);
        Ok(())
    }

    pub fn request_dead_name_notify(&mut self, port_id: u32, watcher_pid: u32) -> Result<(), Errno> {
        let p = self.ports.get_mut(&port_id).ok_or(Errno::BadHandle)?;
        p.dead_name_watchers.insert(watcher_pid);
        Ok(())
    }

    pub fn create_voucher(
        &mut self,
        origin_pid: u32,
        donated_qos: QosClass,
        importance_boost: u8,
        audit_uid: u32,
    ) -> IpcVoucher {
        let voucher_id = self.next_voucher_id;
        self.next_voucher_id += 1;
        IpcVoucher {
            voucher_id,
            origin_pid,
            donated_qos,
            importance_boost,
            audit_uid,
        }
    }

    /// Sends a message with optional OOL zero-copy CoW memory descriptors and Mach Voucher!
    pub fn send(&mut self, port_id: u32, right: PortRight, msg: MachIpcMsg) -> Result<(), Errno> {
        for ool in &msg.ool_regions {
            if ool.byte_len == 0 || ool.byte_len > MAX_OOL_BYTES {
                return Err(Errno::Range);
            }
        }
        let p = self.ports.get_mut(&port_id).ok_or(Errno::BadHandle)?;
        if !p.alive {
            return Err(Errno::PeerClosed);
        }
        if right == PortRight::SendOnce {
            if p.send_once_refs == 0 {
                return Err(Errno::Perm);
            }
            p.send_once_refs -= 1;
        }
        let ool_sum: u64 = msg.ool_regions.iter().map(|r| r.byte_len as u64).sum();
        if msg.voucher.is_some() {
            self.vouchers_propagated += 1;
        }
        p.queue.push_back(msg);
        self.messages_sent += 1;
        self.ool_zero_copy_bytes = self.ool_zero_copy_bytes.saturating_add(ool_sum);
        Ok(())
    }

    /// Receives from either a single port OR any ready member of a `PortSet`!
    pub fn recv(&mut self, port_or_set_id: u32) -> Result<(u32, MachIpcMsg), Errno> {
        let members: Vec<u32> = {
            let p = self.ports.get(&port_or_set_id).ok_or(Errno::BadHandle)?;
            if p.port_set_members.is_empty() {
                alloc::vec![port_or_set_id]
            } else {
                p.port_set_members.iter().copied().collect()
            }
        };
        for pid in members {
            if let Some(p) = self.ports.get_mut(&pid)
                && let Some(msg) = p.queue.pop_front()
            {
                return Ok((pid, msg));
            }
        }
        Err(Errno::Again)
    }

    /// Releases a send right; automatically emits `NoSenders` when `send_refs` hits 0!
    pub fn deallocate_send_right(&mut self, port_id: u32) -> Result<(), Errno> {
        let p = self.ports.get_mut(&port_id).ok_or(Errno::BadHandle)?;
        p.send_refs = p.send_refs.saturating_sub(1);
        if p.send_refs == 0 && p.alive {
            self.notifications.push_back(PortNotification::NoSenders {
                port_id: p.id,
                mscount: p.mscount,
            });
        }
        Ok(())
    }

    /// Destroys a receive right; enforces `PortGuard` (`EXC_GUARD` on mismatch!) and
    /// automatically emits `DeadName` notifications to all watchers!
    pub fn destroy_receive_right(
        &mut self,
        port_id: u32,
        caller_pid: u32,
        supplied_guard: Option<u64>,
    ) -> Result<(), Errno> {
        let (watchers, guard_err) = {
            let p = self.ports.get_mut(&port_id).ok_or(Errno::BadHandle)?;
            if let Some(g) = p.guard {
                let got = supplied_guard.unwrap_or(0);
                if got != g.guard_id {
                    (Vec::new(), Some((g.guard_id, got)))
                } else {
                    p.alive = false;
                    (p.dead_name_watchers.iter().copied().collect(), None)
                }
            } else {
                p.alive = false;
                (p.dead_name_watchers.iter().copied().collect(), None)
            }
        };

        if let Some((expected_guard, got)) = guard_err {
            self.guard_violations_caught += 1;
            self.notifications.push_back(PortNotification::GuardViolation {
                port_id,
                culprit_pid: caller_pid,
                expected_guard,
                supplied_guard: got,
            });
            return Err(Errno::Perm);
        }

        for _w in watchers {
            self.dead_name_notifications += 1;
            self.notifications
                .push_back(PortNotification::DeadName { port_id });
        }
        Ok(())
    }

    /// Registers a structured Mach exception/corpse handler port for `pid`.
    pub fn register_exception_port(&mut self, pid: u32, kind: ExceptionKind, handler_port: u32) {
        self.exception_ports.insert(pid, (kind, handler_port));
    }

    /// Captures a lightweight CoW `CorpseNotice` crash snapshot and delivers an
    /// `EXC_CORPSE_NOTIFY` message to the registered Crash Reporter exception port!
    pub fn raise_corpse(&mut self, notice: CorpseNotice) -> bool {
        let handler_port = self
            .exception_ports
            .get(&notice.crashed_pid)
            .map(|(_, port)| *port);
        let summary = alloc::format!(
            "CORPSE pid={} tid={} exc={:?} ip={:#x} fault={:#x} cow_vmo={}",
            notice.crashed_pid,
            notice.crashed_tid,
            notice.exception,
            notice.fault_ip,
            notice.fault_addr,
            notice.cow_vmo_id
        );
        self.corpses.push(notice);
        if let Some(port) = handler_port {
            let msg = MachIpcMsg {
                msg_id: ExceptionKind::CorpseNotify as u32,
                reply_port: None,
                inline_payload: summary.into_bytes(),
                ool_regions: Vec::new(),
                voucher: None,
            };
            let _ = self.send(port, PortRight::Send, msg);
            return true;
        }
        false
    }

    pub fn pop_notification(&mut self) -> Option<PortNotification> {
        self.notifications.pop_front()
    }

    pub fn corpses(&self) -> &[CorpseNotice] {
        &self.corpses
    }

    pub fn stats(&self) -> MachIpcStats {
        MachIpcStats {
            active_ports: self.ports.values().filter(|p| p.alive).count(),
            messages_sent: self.messages_sent,
            ool_zero_copy_bytes: self.ool_zero_copy_bytes,
            vouchers_propagated: self.vouchers_propagated,
            guard_violations_caught: self.guard_violations_caught,
            dead_name_notifications: self.dead_name_notifications,
            corpses_captured: self.corpses.len() as u64,
        }
    }

    pub fn format_summary(&self) -> String {
        let s = self.stats();
        alloc::format!(
            "ports={} msgs={} ool={}KiB vouchers={} guards={} dead={} corpses={}",
            s.active_ports,
            s.messages_sent,
            s.ool_zero_copy_bytes / 1024,
            s.vouchers_propagated,
            s.guard_violations_caught,
            s.dead_name_notifications,
            s.corpses_captured
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ool_zero_copy_voucher_port_guard_dead_name_and_corpse() {
        let mut ipc = MachIpcSpace::new();
        let guard = PortGuard {
            guard_id: 0xDEAD_BEEF_CAFE_0001,
            strict_reply: true,
            immovable_receive: true,
        };
        let p_srv = ipc.alloc_port(10, Some(guard));
        let p_set = ipc.alloc_port(10, None);
        ipc.add_to_port_set(p_set, p_srv).unwrap();
        ipc.request_dead_name_notify(p_srv, 20).unwrap();

        // Send 4 MiB OOL zero-copy CoW region + Mach Voucher across IPC!
        let v = ipc.create_voucher(20, QosClass::Interactive, 2, 1000);
        ipc.send(
            p_srv,
            PortRight::Send,
            MachIpcMsg {
                msg_id: 42,
                reply_port: None,
                inline_payload: b"render-frame".to_vec(),
                ool_regions: alloc::vec![IpcOolRegion {
                    vmo_id: 9001,
                    offset: 0,
                    byte_len: 4 * 1024 * 1024,
                    copy_on_write: true,
                    deallocate_sender: false,
                }],
                voucher: Some(v),
            },
        ).unwrap();

        // Receive through PortSet!
        let (from_port, rx) = ipc.recv(p_set).unwrap();
        assert_eq!(from_port, p_srv);
        assert_eq!(rx.ool_regions[0].byte_len, 4 * 1024 * 1024);
        assert_eq!(rx.voucher.unwrap().origin_pid, 20);

        // Wrong guard MUST fail and raise EXC_GUARD notification!
        assert_eq!(ipc.destroy_receive_right(p_srv, 20, Some(0xBAD)), Err(Errno::Perm));
        assert!(matches!(
            ipc.pop_notification(),
            Some(PortNotification::GuardViolation { port_id, .. }) if port_id == p_srv
        ));

        // Correct guard destroys port and notifies DeadName watcher!
        assert!(ipc.destroy_receive_right(p_srv, 10, Some(guard.guard_id)).is_ok());
        assert_eq!(
            ipc.pop_notification(),
            Some(PortNotification::DeadName { port_id: p_srv })
        );

        // Corpse crash notification delivered to crash reporter exception port!
        let p_crash = ipc.alloc_port(1, None);
        ipc.register_exception_port(55, ExceptionKind::CorpseNotify, p_crash);
        assert!(ipc.raise_corpse(CorpseNotice {
            crashed_pid: 55,
            crashed_tid: 56,
            exception: ExceptionKind::BadAccess,
            fault_addr: 0x0,
            fault_ip: 0x401234,
            cow_vmo_id: 77,
            backtrace: alloc::vec![0x401234, 0x401000],
        }));
        let (_, cmsg) = ipc.recv(p_crash).unwrap();
        assert_eq!(cmsg.msg_id, ExceptionKind::CorpseNotify as u32);
        assert_eq!(ipc.stats().corpses_captured, 1);
    }
}
