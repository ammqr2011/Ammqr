// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Kernel Object Manager, Capability Handle Tables & Unified IPC / System Event Bus
//! (`#![forbid(unsafe_code)]`).

use core::sync::atomic::{AtomicU64, Ordering};

use ammqr_abi::{Errno, LogLevel, QosClass, Rights};
use ammqr_core::ipc::{ChannelMsg, EventBus, EventTopic, HalfQueue};
use ammqr_core::kqueue::{EvFilter, KEventQos, KQueue, UlockOp, UlockTable, UlockWaitResult};
use ammqr_core::lockdep::LockClass;
use ammqr_core::mach_ipc::{
    CorpseNotice, ExceptionKind, IpcVoucher, MachIpcMsg, MachIpcSpace, MachIpcStats, PortGuard,
    PortNotification, PortRight,
};
use ammqr_core::objects::{HandleTable, ObjectKind, ObjectRef, SandboxProfile, SandboxTier};

use crate::concurrency::OrderedLock;
use crate::diag;

static NEXT_OBJ_ID: AtomicU64 = AtomicU64::new(1);
static EVENT_BUS: OrderedLock<EventBus> = OrderedLock::new(LockClass::Object, EventBus::new());
static MACH_IPC: OrderedLock<MachIpcSpace> =
    OrderedLock::new(LockClass::Object, MachIpcSpace::new());
static SYSTEM_KQUEUE: OrderedLock<Option<KQueue>> = OrderedLock::new(LockClass::Object, None);
static ULOCKS: OrderedLock<UlockTable> = OrderedLock::new(LockClass::Object, UlockTable::new());

pub fn alloc_mach_port(owner_pid: u32, guard: Option<PortGuard>) -> u32 {
    MACH_IPC.lock_checked().alloc_port(owner_pid, guard)
}

pub fn mach_send(port_id: u32, right: PortRight, msg: MachIpcMsg) -> Result<(), Errno> {
    let qos = msg.voucher.map(|v| v.donated_qos);
    MACH_IPC.lock_checked().send(port_id, right, msg)?;
    // Automatically wake any kqueue monitoring `EVFILT_MACHPORT` with the Voucher's QoS!
    if let Some(kq) = SYSTEM_KQUEUE.lock_checked().as_mut() {
        kq.trigger(EvFilter::MachPort, port_id as u64, 0, 1, qos);
    }
    Ok(())
}

pub fn mach_recv(port_or_set_id: u32) -> Result<(u32, MachIpcMsg), Errno> {
    MACH_IPC.lock_checked().recv(port_or_set_id)
}

pub fn mach_create_voucher(origin_pid: u32, qos: QosClass, boost: u8, uid: u32) -> IpcVoucher {
    MACH_IPC
        .lock_checked()
        .create_voucher(origin_pid, qos, boost, uid)
}

pub fn mach_destroy_port(port_id: u32, pid: u32, guard: Option<u64>) -> Result<(), Errno> {
    MACH_IPC
        .lock_checked()
        .destroy_receive_right(port_id, pid, guard)
}

pub fn mach_request_dead_name(port_id: u32, watcher_pid: u32) -> Result<(), Errno> {
    MACH_IPC
        .lock_checked()
        .request_dead_name_notify(port_id, watcher_pid)
}

pub fn mach_pop_notification() -> Option<PortNotification> {
    MACH_IPC.lock_checked().pop_notification()
}

pub fn mach_register_exception_port(pid: u32, kind: ExceptionKind, port_id: u32) {
    MACH_IPC
        .lock_checked()
        .register_exception_port(pid, kind, port_id);
}

pub fn mach_raise_corpse(notice: CorpseNotice) -> bool {
    MACH_IPC.lock_checked().raise_corpse(notice)
}

pub fn mach_ipc_stats() -> MachIpcStats {
    MACH_IPC.lock_checked().stats()
}

pub fn kqueue_apply(ev: KEventQos, now_ns: u64) -> Result<(), Errno> {
    let mut g = SYSTEM_KQUEUE.lock_checked();
    let kq = g.get_or_insert_with(|| KQueue::new(1));
    kq.apply_change(ev, now_ns)
}

pub fn kqueue_trigger(filter: EvFilter, ident: u64, fflags: u32, data: i64, qos: Option<QosClass>) -> bool {
    let mut g = SYSTEM_KQUEUE.lock_checked();
    let kq = g.get_or_insert_with(|| KQueue::new(1));
    kq.trigger(filter, ident, fflags, data, qos)
}

pub fn kqueue_drain_qos(max_events: usize) -> (alloc::vec::Vec<KEventQos>, QosClass) {
    let mut g = SYSTEM_KQUEUE.lock_checked();
    let kq = g.get_or_insert_with(|| KQueue::new(1));
    kq.drain_qos(max_events)
}

#[allow(clippy::too_many_arguments)]
pub fn ulock_wait(
    aspace_id: u64,
    uaddr: u64,
    op: UlockOp,
    cur: u32,
    exp: u32,
    waiter_tid: u32,
    waiter_qos: QosClass,
    owner_tid: Option<u32>,
) -> UlockWaitResult {
    ULOCKS
        .lock_checked()
        .ulock_wait(aspace_id, uaddr, op, cur, exp, waiter_tid, waiter_qos, owner_tid)
}

pub fn ulock_wake(aspace_id: u64, uaddr: u64, op: UlockOp, wake_all: bool) -> alloc::vec::Vec<u32> {
    ULOCKS.lock_checked().ulock_wake(aspace_id, uaddr, op, wake_all)
}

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
