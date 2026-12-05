// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Asterinas OSTD-Modeled Safe Hypervisor Substrate (`ostd/src/vm/{gpm_space,guest_mode}.rs`, Features `#113, #114`).
//!
//! Provides a 100% safe `GpmSpace` (2nd-stage Guest Physical Memory `EPT`/`Stage-2` map)
//! and `GuestModeVcpu` VM-exit classification & register context for Type-1 micro-VMs.

use alloc::collections::BTreeMap;

use ammqr_abi::Errno;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpmPerms(pub u8);

impl GpmPerms {
    pub const R: Self = Self(0b001);
    pub const RW: Self = Self(0b011);
    pub const RX: Self = Self(0b101);
    pub const RWX: Self = Self(0b111);

    pub const fn readable(self) -> bool { (self.0 & 1) != 0 }
    pub const fn writable(self) -> bool { (self.0 & 2) != 0 }
    pub const fn executable(self) -> bool { (self.0 & 4) != 0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpmMapping {
    pub gpa: u64,
    pub hpa: u64,
    pub perms: GpmPerms,
}

/// Safe 2nd-stage Guest Physical Memory Address Space (`EPT` / `Stage-2`, Feature `#113`).
#[derive(Clone, Debug, Default)]
pub struct GpmSpace {
    pages: BTreeMap<u64, GpmMapping>, // gpa_page -> mapping
    pub violations: u64,
}

impl GpmSpace {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn map_4k(&mut self, gpa: u64, hpa: u64, perms: GpmPerms) -> Result<(), Errno> {
        if (gpa & 0xFFF) != 0 || (hpa & 0xFFF) != 0 {
            return Err(Errno::Inval);
        }
        self.pages.insert(gpa, GpmMapping { gpa, hpa, perms });
        Ok(())
    }

    pub fn unmap_4k(&mut self, gpa: u64) -> Option<u64> {
        self.pages.remove(&(gpa & !0xFFF)).map(|m| m.hpa)
    }

    pub fn translate(&mut self, gpa: u64, write: bool, exec: bool) -> Result<u64, VmExitReason> {
        let pg = gpa & !0xFFF;
        let off = gpa & 0xFFF;
        let Some(m) = self.pages.get(&pg) else {
            self.violations += 1;
            return Err(VmExitReason::EptViolation { gpa, write, exec });
        };
        if (write && !m.perms.writable()) || (exec && !m.perms.executable()) || !m.perms.readable() {
            self.violations += 1;
            return Err(VmExitReason::EptViolation { gpa, write, exec });
        }
        Ok(m.hpa | off)
    }

    pub fn mapped_pages(&self) -> usize {
        self.pages.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmExitReason {
    Hlt,
    IoIn { port: u16, width: u8 },
    IoOut { port: u16, width: u8, val: u32 },
    MmioRead { gpa: u64, width: u8 },
    MmioWrite { gpa: u64, width: u8, val: u64 },
    EptViolation { gpa: u64, write: bool, exec: bool },
    Cpuid { leaf: u32, subleaf: u32 },
    Hypercall { nr: u64 },
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GuestVcpuRegs {
    pub ip: u64,
    pub sp: u64,
    pub r0: u64,
    pub r1: u64,
    pub r2: u64,
    pub r3: u64,
}

/// Safe `GuestMode` VCPU Context (`Feature #114`) handling VM-exits cleanly in safe Rust.
#[derive(Clone, Debug)]
pub struct GuestModeVcpu {
    pub vcpu_id: u32,
    pub regs: GuestVcpuRegs,
    pub vm_exits_handled: u64,
    pub halted: bool,
}

impl GuestModeVcpu {
    pub fn new(vcpu_id: u32, entry_ip: u64, sp: u64) -> Self {
        Self {
            vcpu_id,
            regs: GuestVcpuRegs { ip: entry_ip, sp, ..GuestVcpuRegs::default() },
            vm_exits_handled: 0,
            halted: false,
        }
    }

    /// Processes a classified VM-exit (CPUID hypervisor leaf, COM1 serial I/O, HLT, Hypercall).
    pub fn handle_vm_exit(&mut self, exit: VmExitReason, serial_out: &mut alloc::vec::Vec<u8>) -> bool {
        self.vm_exits_handled += 1;
        match exit {
            VmExitReason::Cpuid { leaf: 0x4000_0000, .. } => {
                // Advertise "AmmqrHV\0" hypervisor signature
                self.regs.r0 = 0x4000_0001;
                self.regs.r1 = u32::from_le_bytes(*b"Ammq") as u64;
                self.regs.r2 = u32::from_le_bytes(*b"rHV0") as u64;
                self.regs.ip = self.regs.ip.wrapping_add(2);
                true
            }
            VmExitReason::IoOut { port: 0x3F8, val, .. } => {
                serial_out.push((val & 0xFF) as u8);
                self.regs.ip = self.regs.ip.wrapping_add(1);
                true
            }
            VmExitReason::Hlt => {
                self.halted = true;
                false
            }
            VmExitReason::Hypercall { nr } => {
                self.regs.r0 = nr.wrapping_add(1);
                self.regs.ip = self.regs.ip.wrapping_add(3);
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpm_space_ept_permissions_and_guest_mode_vcpu_exits() {
        let mut gpm = GpmSpace::new();
        gpm.map_4k(0x1000, 0x8000_0000, GpmPerms::RX).unwrap();
        assert_eq!(gpm.translate(0x1020, false, true), Ok(0x8000_0020));
        assert!(matches!(
            gpm.translate(0x1020, true, false),
            Err(VmExitReason::EptViolation { gpa: 0x1020, write: true, .. })
        ));

        let mut vcpu = GuestModeVcpu::new(0, 0x1000, 0x9000);
        let mut ser = alloc::vec::Vec::new();
        assert!(vcpu.handle_vm_exit(VmExitReason::Cpuid { leaf: 0x4000_0000, subleaf: 0 }, &mut ser));
        assert_eq!(vcpu.regs.r1, u32::from_le_bytes(*b"Ammq") as u64);
        assert!(vcpu.handle_vm_exit(VmExitReason::IoOut { port: 0x3F8, width: 1, val: b'A' as u32 }, &mut ser));
        assert_eq!(ser, b"A");
        assert!(!vcpu.handle_vm_exit(VmExitReason::Hlt, &mut ser));
        assert!(vcpu.halted);
    }
}
