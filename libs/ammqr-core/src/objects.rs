// SPDX-License-Identifier: GPL-3.0-only

//! Kernel Object Manager, Generation-Tagged Handle Tables, Capability
//! Enforcement & Transfer/Delegation, Sandbox Profiles, and Security Audit.

use ammqr_abi::{Errno, HandleId, Rights};

pub const MAX_HANDLES_PER_PROC: usize = 64;
pub const MAX_AUDIT_RECORDS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectKind {
    Process,
    Thread,
    VmObject,
    Channel,
    Event,
    Mutex,
    File,
    Socket,
    Device,
    Timer,
    Token,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectRef {
    pub id: u64,
    pub kind: ObjectKind,
}

#[derive(Clone, Copy, Debug)]
struct HandleSlot {
    obj: ObjectRef,
    rights: Rights,
    generation: u8,
    occupied: bool,
}

impl HandleSlot {
    const EMPTY: Self = Self {
        obj: ObjectRef {
            id: 0,
            kind: ObjectKind::Token,
        },
        rights: Rights::NONE,
        generation: 1,
        occupied: false,
    };
}

/// Process sandbox policy enforced on every handle/object operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SandboxTier {
    Strict,
    Standard,
    Developer,
    GameCompat,
}

#[derive(Clone, Copy, Debug)]
pub struct SandboxProfile {
    pub tier: SandboxTier,
    pub max_handles: usize,
    pub allow_net: bool,
    pub allow_raw_device: bool,
    pub allow_delegate: bool,
}

impl SandboxProfile {
    pub const fn for_tier(tier: SandboxTier) -> Self {
        match tier {
            SandboxTier::Strict => Self {
                tier,
                max_handles: 16,
                allow_net: false,
                allow_raw_device: false,
                allow_delegate: false,
            },
            SandboxTier::Standard => Self {
                tier,
                max_handles: 48,
                allow_net: true,
                allow_raw_device: false,
                allow_delegate: true,
            },
            SandboxTier::Developer => Self {
                tier,
                max_handles: MAX_HANDLES_PER_PROC,
                allow_net: true,
                allow_raw_device: false,
                allow_delegate: true,
            },
            SandboxTier::GameCompat => Self {
                tier,
                max_handles: MAX_HANDLES_PER_PROC,
                allow_net: true,
                allow_raw_device: false, // Never grants Ring-0 raw device access
                allow_delegate: true,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditEvent {
    pub pid: u32,
    pub handle: HandleId,
    pub needed: Rights,
    pub err: Errno,
}

/// Per-process generation-tagged Handle Table preventing use-after-close and
/// capability escalation. Kernel pointers are never exposed to user space.
pub struct HandleTable {
    pub pid: u32,
    pub sandbox: SandboxProfile,
    slots: [HandleSlot; MAX_HANDLES_PER_PROC],
    active_count: usize,
    denied_ops: u64,
}

impl HandleTable {
    pub const fn new(pid: u32, sandbox: SandboxProfile) -> Self {
        Self {
            pid,
            sandbox,
            slots: [HandleSlot::EMPTY; MAX_HANDLES_PER_PROC],
            active_count: 0,
            denied_ops: 0,
        }
    }

    pub fn insert(&mut self, obj: ObjectRef, rights: Rights) -> Result<HandleId, Errno> {
        if self.active_count >= self.sandbox.max_handles.min(MAX_HANDLES_PER_PROC) {
            self.denied_ops += 1;
            return Err(Errno::QuotaExceeded);
        }
        if obj.kind == ObjectKind::Socket && !self.sandbox.allow_net {
            self.denied_ops += 1;
            return Err(Errno::Perm);
        }
        if obj.kind == ObjectKind::Device && !self.sandbox.allow_raw_device {
            self.denied_ops += 1;
            return Err(Errno::Perm);
        }
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if !slot.occupied {
                slot.obj = obj;
                slot.rights = rights;
                slot.occupied = true;
                self.active_count += 1;
                return Ok(HandleId::new((idx + 1) as u32, slot.generation));
            }
        }
        Err(Errno::QuotaExceeded)
    }

    fn slot_index(h: HandleId) -> Option<usize> {
        let idx = h.index();
        if idx == 0 || idx > MAX_HANDLES_PER_PROC {
            None
        } else {
            Some(idx - 1)
        }
    }

    /// Resolves `handle` only if occupied, generation matches, kind matches (if specified),
    /// and all `required` capability rights are held.
    pub fn resolve(
        &mut self,
        handle: HandleId,
        expected_kind: Option<ObjectKind>,
        required: Rights,
    ) -> Result<(ObjectRef, Rights), Errno> {
        let Some(idx) = Self::slot_index(handle) else {
            self.denied_ops += 1;
            return Err(Errno::BadHandle);
        };
        let slot = &self.slots[idx];
        if !slot.occupied || slot.generation != handle.generation() {
            self.denied_ops += 1;
            return Err(Errno::BadHandle);
        }
        if let Some(k) = expected_kind
            && slot.obj.kind != k
        {
            self.denied_ops += 1;
            return Err(Errno::Inval);
        }
        if !slot.rights.contains(required) {
            self.denied_ops += 1;
            return Err(Errno::Access);
        }
        Ok((slot.obj, slot.rights))
    }

    /// Duplicates a handle with strictly attenuated (narrowed) rights.
    pub fn duplicate(&mut self, handle: HandleId, mask: Rights) -> Result<HandleId, Errno> {
        let (obj, cur_rights) = self.resolve(handle, None, Rights::DUPLICATE)?;
        let narrowed = cur_rights.attenuate(mask);
        self.insert(obj, narrowed)
    }

    /// Delegates/transfers a capability handle to `dst` process, requiring `TRANSFER`
    /// right and sandbox delegation permission; rights can only be attenuated.
    pub fn transfer_to(
        &mut self,
        handle: HandleId,
        mask: Rights,
        dst: &mut HandleTable,
    ) -> Result<HandleId, Errno> {
        if !self.sandbox.allow_delegate {
            self.denied_ops += 1;
            return Err(Errno::Perm);
        }
        let (obj, cur_rights) = self.resolve(handle, None, Rights::TRANSFER)?;
        let narrowed = cur_rights.attenuate(mask);
        dst.insert(obj, narrowed)
    }

    /// Closes a handle and increments its slot generation so stale IDs fail immediately.
    pub fn close(&mut self, handle: HandleId) -> Result<ObjectRef, Errno> {
        let Some(idx) = Self::slot_index(handle) else {
            return Err(Errno::BadHandle);
        };
        let slot = &mut self.slots[idx];
        if !slot.occupied || slot.generation != handle.generation() {
            return Err(Errno::BadHandle);
        }
        let obj = slot.obj;
        slot.occupied = false;
        slot.rights = Rights::NONE;
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.active_count -= 1;
        Ok(obj)
    }

    /// Closes all handles cleanly on process exit.
    pub fn close_all(&mut self) -> usize {
        let mut closed = 0;
        for slot in &mut self.slots {
            if slot.occupied {
                slot.occupied = false;
                slot.rights = Rights::NONE;
                slot.generation = slot.generation.wrapping_add(1).max(1);
                closed += 1;
            }
        }
        self.active_count = 0;
        closed
    }

    pub fn active_count(&self) -> usize {
        self.active_count
    }

    pub fn denied_ops(&self) -> u64 {
        self.denied_ops
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_attenuation_transfer_and_stale_handle_rejection() {
        let mut proc_a = HandleTable::new(1, SandboxProfile::for_tier(SandboxTier::Standard));
        let mut proc_b = HandleTable::new(2, SandboxProfile::for_tier(SandboxTier::Strict));

        let file = ObjectRef {
            id: 77,
            kind: ObjectKind::File,
        };
        let h_rw = proc_a
            .insert(
                file,
                Rights::READ.union(Rights::WRITE).union(Rights::TRANSFER),
            )
            .unwrap();

        // Transfer READ-only capability to Strict sandboxed proc_b
        let h_ro = proc_a
            .transfer_to(h_rw, Rights::READ, &mut proc_b)
            .unwrap();
        assert!(proc_b.resolve(h_ro, Some(ObjectKind::File), Rights::READ).is_ok());
        // Attempting WRITE on READ-only capability fails with Access
        assert_eq!(
            proc_b.resolve(h_ro, Some(ObjectKind::File), Rights::WRITE),
            Err(Errno::Access)
        );
        // Strict sandbox forbids networking sockets
        assert_eq!(
            proc_b.insert(
                ObjectRef {
                    id: 88,
                    kind: ObjectKind::Socket
                },
                Rights::READ
            ),
            Err(Errno::Perm)
        );
        // Closing invalidates stale handle via generation bump
        assert_eq!(proc_a.close(h_rw), Ok(file));
        assert_eq!(
            proc_a.resolve(h_rw, None, Rights::READ),
            Err(Errno::BadHandle)
        );
    }
}
