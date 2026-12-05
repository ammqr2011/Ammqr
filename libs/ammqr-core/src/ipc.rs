// SPDX-License-Identifier: GPL-3.0-only

//! Zero-copy IPC Channels (with Capability Transfer), `WaitSet` Multiplexing,
//! and the Permission-Gated **Unified System Event Bus**.

use ammqr_abi::{Errno, Rights};

use crate::objects::ObjectRef;

pub const MAX_MSG_BYTES: usize = 128;
pub const MAX_CHANNEL_QUEUE: usize = 16;

#[derive(Clone, Copy, Debug)]
pub struct ChannelMsg {
    pub len: u16,
    pub data: [u8; MAX_MSG_BYTES],
    pub cap_obj: Option<(ObjectRef, Rights)>,
}

impl ChannelMsg {
    pub const EMPTY: Self = Self {
        len: 0,
        data: [0; MAX_MSG_BYTES],
        cap_obj: None,
    };

    pub fn from_bytes(bytes: &[u8], cap_obj: Option<(ObjectRef, Rights)>) -> Result<Self, Errno> {
        if bytes.len() > MAX_MSG_BYTES {
            return Err(Errno::Range);
        }
        let mut msg = Self::EMPTY;
        msg.len = bytes.len() as u16;
        msg.data[..bytes.len()].copy_from_slice(bytes);
        msg.cap_obj = cap_obj;
        Ok(msg)
    }

    pub fn payload(&self) -> &[u8] {
        &self.data[..self.len as usize]
    }
}

/// Bounded FIFO half of a bidirectional IPC Channel.
pub struct HalfQueue {
    buf: [ChannelMsg; MAX_CHANNEL_QUEUE],
    head: usize,
    tail: usize,
    len: usize,
    peer_closed: bool,
}

impl Default for HalfQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl HalfQueue {
    pub const fn new() -> Self {
        Self {
            buf: [ChannelMsg::EMPTY; MAX_CHANNEL_QUEUE],
            head: 0,
            tail: 0,
            len: 0,
            peer_closed: false,
        }
    }

    pub fn send(&mut self, msg: ChannelMsg) -> Result<(), Errno> {
        if self.peer_closed {
            return Err(Errno::PeerClosed);
        }
        if self.len >= MAX_CHANNEL_QUEUE {
            return Err(Errno::Again);
        }
        self.buf[self.tail] = msg;
        self.tail = (self.tail + 1) % MAX_CHANNEL_QUEUE;
        self.len += 1;
        Ok(())
    }

    pub fn recv(&mut self) -> Result<ChannelMsg, Errno> {
        if self.len == 0 {
            return Err(if self.peer_closed {
                Errno::PeerClosed
            } else {
                Errno::Again
            });
        }
        let m = self.buf[self.head];
        self.head = (self.head + 1) % MAX_CHANNEL_QUEUE;
        self.len -= 1;
        Ok(m)
    }

    pub fn close_peer(&mut self) {
        self.peer_closed = true;
    }

    pub fn is_readable(&self) -> bool {
        self.len > 0 || self.peer_closed
    }
}

/// Typed Unified System Event Bus topics.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventTopic {
    DeviceConnected = 1 << 0,
    DeviceDisconnected = 1 << 1,
    MemoryPressureChanged = 1 << 2,
    NetworkStateChanged = 1 << 3,
    PowerStateChanged = 1 << 4,
    DisplayChanged = 1 << 5,
    ConfigChanged = 1 << 6,
    AppLifecycle = 1 << 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SystemEvent {
    pub seq: u64,
    pub topic: EventTopic,
    pub code: u32,
    pub arg0: u64,
    pub arg1: u64,
}

pub const MAX_SUBSCRIBERS: usize = 16;
pub const SUB_QUEUE_CAP: usize = 16;

struct Subscriber {
    pid: u32,
    topic_mask: u32,
    allowed_mask: u32,
    active: bool,
    queue: [Option<SystemEvent>; SUB_QUEUE_CAP],
    head: usize,
    tail: usize,
    len: usize,
    dropped: u64,
}

impl Subscriber {
    const EMPTY: Self = Self {
        pid: 0,
        topic_mask: 0,
        allowed_mask: 0,
        active: false,
        queue: [None; SUB_QUEUE_CAP],
        head: 0,
        tail: 0,
        len: 0,
        dropped: 0,
    };
}

/// Permission-gated, filtered, backpressure-aware Unified System Event Bus.
pub struct EventBus {
    subs: [Subscriber; MAX_SUBSCRIBERS],
    next_seq: u64,
    published: u64,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    pub const fn new() -> Self {
        Self {
            subs: [Subscriber::EMPTY; MAX_SUBSCRIBERS],
            next_seq: 1,
            published: 0,
        }
    }

    /// Registers a subscriber; rejects any topic not granted by `allowed_mask`.
    pub fn subscribe(&mut self, pid: u32, topic_mask: u32, allowed_mask: u32) -> Result<usize, Errno> {
        if (topic_mask & !allowed_mask) != 0 {
            return Err(Errno::Perm);
        }
        let Some((idx, slot)) = self
            .subs
            .iter_mut()
            .enumerate()
            .find(|(_, s)| !s.active)
        else {
            return Err(Errno::QuotaExceeded);
        };
        *slot = Subscriber {
            pid,
            topic_mask,
            allowed_mask,
            active: true,
            queue: [None; SUB_QUEUE_CAP],
            head: 0,
            tail: 0,
            len: 0,
            dropped: 0,
        };
        Ok(idx)
    }

    pub fn publish(&mut self, topic: EventTopic, code: u32, arg0: u64, arg1: u64) -> usize {
        let ev = SystemEvent {
            seq: self.next_seq,
            topic,
            code,
            arg0,
            arg1,
        };
        self.next_seq += 1;
        self.published += 1;

        let bit = topic as u32;
        let mut delivered = 0usize;
        for s in &mut self.subs {
            if s.active && (s.topic_mask & bit) != 0 && (s.allowed_mask & bit) != 0 {
                if s.len < SUB_QUEUE_CAP {
                    s.queue[s.tail] = Some(ev);
                    s.tail = (s.tail + 1) % SUB_QUEUE_CAP;
                    s.len += 1;
                    delivered += 1;
                } else {
                    s.dropped += 1;
                }
            }
        }
        delivered
    }

    pub fn poll(&mut self, sub_id: usize) -> Option<SystemEvent> {
        let s = self.subs.get_mut(sub_id)?;
        if !s.active || s.len == 0 {
            return None;
        }
        let ev = s.queue[s.head].take();
        s.head = (s.head + 1) % SUB_QUEUE_CAP;
        s.len -= 1;
        ev
    }

    pub fn unsubscribe(&mut self, sub_id: usize) {
        if let Some(s) = self.subs.get_mut(sub_id) {
            s.active = false;
            s.len = 0;
        }
    }

    /// Removes all EventBus subscriptions owned by exiting process `pid`.
    pub fn unsubscribe_pid(&mut self, pid: u32) -> usize {
        let mut removed = 0;
        for s in &mut self.subs {
            if s.active && s.pid == pid {
                s.active = false;
                s.len = 0;
                removed += 1;
            }
        }
        removed
    }

    pub fn total_published(&self) -> u64 {
        self.published
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::ObjectKind;

    #[test]
    fn channel_and_permission_gated_event_bus() {
        let mut q = HalfQueue::new();
        let cap = (
            ObjectRef {
                id: 5,
                kind: ObjectKind::VmObject,
            },
            Rights::READ.union(Rights::MAP),
        );
        q.send(ChannelMsg::from_bytes(b"hello-ipc", Some(cap)).unwrap())
            .unwrap();
        let rx = q.recv().unwrap();
        assert_eq!(rx.payload(), b"hello-ipc");
        assert_eq!(rx.cap_obj, Some(cap));

        let mut bus = EventBus::new();
        // Unpermitted topic subscription rejected
        assert_eq!(
            bus.subscribe(10, EventTopic::DeviceConnected as u32, EventTopic::ConfigChanged as u32),
            Err(Errno::Perm)
        );
        let sub = bus
            .subscribe(
                10,
                EventTopic::MemoryPressureChanged as u32,
                EventTopic::MemoryPressureChanged as u32,
            )
            .unwrap();
        assert_eq!(bus.publish(EventTopic::ConfigChanged, 1, 0, 0), 0);
        assert_eq!(bus.publish(EventTopic::MemoryPressureChanged, 2, 280, 0), 1);
        let ev = bus.poll(sub).unwrap();
        assert_eq!(ev.topic, EventTopic::MemoryPressureChanged);
        assert_eq!(ev.arg0, 280);
    }
}
