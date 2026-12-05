// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Kernel Object Manager, Capability Handle Tables & Unified IPC / System Event Bus
//! (`#![forbid(unsafe_code)]`).

use core::sync::atomic::{AtomicU64, Ordering};

use ammqr_abi::{Errno, LogLevel, Rights};
use ammqr_core::ipc::{ChannelMsg, EventBus, EventTopic, HalfQueue};
use ammqr_core::lockdep::LockClass;
use ammqr_core::objects::{HandleTable, ObjectKind, ObjectRef, SandboxProfile, SandboxTier};

use crate::concurrency::OrderedLock;
use crate::diag;

static NEXT_OBJ_ID: AtomicU64 = AtomicU64::new(1);
static EVENT_BUS: OrderedLock<EventBus> = OrderedLock::new(LockClass::Object, EventBus::new());

pub fn alloc_object_id() -> u64 {
    NEXT_OBJ_ID.fetch_add(1, Ordering::Relaxed)
}

pub fn publish_event(topic: EventTopic, code: u32, arg0: u64, arg1: u64) -> usize {
    EVENT_BUS.lock_checked().publish(topic, code, arg0, arg1)
}

/// Runs Phase 5 live verification: Capability Handle Tables, rights attenuation,
/// sandbox enforcement, generation-tagged stale handle rejection, zero-copy
/// IPC channels with capability transfer, and permission-gated Event Bus.
pub fn run_phase5_self_tests() {
    let mut proc_init = HandleTable::new(1, SandboxProfile::for_tier(SandboxTier::Standard));
    let mut proc_sandbox = HandleTable::new(2, SandboxProfile::for_tier(SandboxTier::Strict));

    let obj_file = ObjectRef {
        id: alloc_object_id(),
        kind: ObjectKind::File,
    };
    let h_rw = proc_init
        .insert(
            obj_file,
            Rights::READ.union(Rights::WRITE).union(Rights::TRANSFER),
        )
        .expect("insert file handle");

    // Transfer attenuated READ-only capability to Strict sandboxed process
    let h_ro = proc_init
        .transfer_to(h_rw, Rights::READ, &mut proc_sandbox)
        .expect("transfer capability");
    diag::assert::kassert(
        proc_sandbox
            .resolve(h_ro, Some(ObjectKind::File), Rights::READ)
            .is_ok(),
        "Sandboxed process could not read delegated file handle",
    );
    diag::assert::kassert(
        proc_sandbox.resolve(h_ro, Some(ObjectKind::File), Rights::WRITE) == Err(Errno::Access),
        "Capability escalation was not blocked",
    );
    // Strict sandbox blocks raw device & socket handles
    let raw_dev = ObjectRef {
        id: alloc_object_id(),
        kind: ObjectKind::Device,
    };
    diag::assert::kassert(
        proc_sandbox.insert(raw_dev, Rights::ALL) == Err(Errno::Perm),
        "Strict sandbox failed to block raw Device handle",
    );

    // Close + stale handle generation check
    diag::assert::kassert(proc_init.close(h_rw) == Ok(obj_file), "close handle failed");
    diag::assert::kassert(
        proc_init.resolve(h_rw, None, Rights::READ) == Err(Errno::BadHandle),
        "Stale closed handle was not rejected by generation tag",
    );

    // Zero-copy IPC Channel carrying bytes + delegated VmObject capability
    let mut chan = HalfQueue::new();
    let shm_obj = ObjectRef {
        id: alloc_object_id(),
        kind: ObjectKind::VmObject,
    };
    let cap_pair = (shm_obj, Rights::READ.union(Rights::MAP));
    let tx = ChannelMsg::from_bytes(b"ammqr-rpc:ping", Some(cap_pair)).expect("build ipc msg");
    chan.send(tx).expect("ipc send");
    let rx = chan.recv().expect("ipc recv");
    diag::assert::kassert(rx.payload() == b"ammqr-rpc:ping", "IPC payload mismatch");
    diag::assert::kassert(rx.cap_obj == Some(cap_pair), "IPC capability transfer mismatch");
    chan.close_peer();
    diag::assert::kassert(
        matches!(chan.recv(), Err(Errno::PeerClosed)),
        "PeerClosed not reported",
    );

    // Unified System Event Bus (permission-gated subscribe + filtered publish)
    let sub_id = {
        let mut bus = EVENT_BUS.lock_checked();
        diag::assert::kassert(
            bus.subscribe(
                2,
                EventTopic::DeviceConnected as u32,
                EventTopic::MemoryPressureChanged as u32,
            ) == Err(Errno::Perm),
            "EventBus allowed unpermitted topic subscription",
        );
        bus.subscribe(
            1,
            (EventTopic::MemoryPressureChanged as u32) | (EventTopic::ConfigChanged as u32),
            (EventTopic::MemoryPressureChanged as u32) | (EventTopic::ConfigChanged as u32),
        )
        .expect("EventBus subscribe")
    };
    let delivered = publish_event(EventTopic::MemoryPressureChanged, 1, 4096, 0);
    diag::assert::kassert(delivered == 1, "EventBus failed to deliver subscribed event");
    let polled = EVENT_BUS.lock_checked().poll(sub_id).expect("EventBus poll");
    diag::assert::kassert(
        polled.topic == EventTopic::MemoryPressureChanged && polled.arg0 == 4096,
        "EventBus payload mismatch",
    );
    EVENT_BUS.lock_checked().unsubscribe(sub_id);

    let closed_cnt = proc_sandbox.close_all();
    diag::assert::kassert(closed_cnt == 1, "HandleTable close_all leaked handles");

    diag::logger::log(
        LogLevel::Info,
        "OBJ",
        format_args!(
            "HandleTable(denied_guards={} stale=REJECTED) IPC(chan+cap=OK) EventBus(published={})",
            proc_sandbox.denied_ops(),
            EVENT_BUS.lock_checked().total_published()
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE5", format_args!("AMMQR_V2_PHASE5_OBJ_IPC_OK"));
}
