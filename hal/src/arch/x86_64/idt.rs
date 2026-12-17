// SPDX-License-Identifier: GPL-3.0-only

//! x86_64 256-vector Interrupt Descriptor Table (IDT) with full register
//! capture, CR2 page-fault decoding, IST1 double-fault handling, and real
//! APIC Timer / Keyboard / Mouse / IPI IRQ dispatch.

use core::arch::{asm, naked_asm};
use core::sync::atomic::{AtomicU64, Ordering};

use super::apic::{
    self, VEC_IPI_RESCHED, VEC_IPI_SHOOTDOWN, VEC_KBD, VEC_MOUSE, VEC_SPURIOUS, VEC_TIMER,
};
use super::cpu::{KERNEL_CS, read_cr2};

static KBD_IRQS: AtomicU64 = AtomicU64::new(0);
static MOUSE_IRQS: AtomicU64 = AtomicU64::new(0);

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_lo: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_hi: u32,
    zero: u32,
}

impl IdtEntry {
    const MISSING: Self = Self {
        offset_lo: 0,
        selector: 0,
        ist: 0,
        type_attr: 0,
        offset_mid: 0,
        offset_hi: 0,
        zero: 0,
    };

    fn new(handler: u64, ist: u8) -> Self {
        Self {
            offset_lo: handler as u16,
            selector: KERNEL_CS,
            ist: ist & 0x7,
            type_attr: 0x8E, // Present, DPL=0, 64-bit Interrupt Gate
            offset_mid: (handler >> 16) as u16,
            offset_hi: (handler >> 32) as u32,
            zero: 0,
        }
    }

    fn new_user(handler: u64, ist: u8) -> Self {
        Self {
            offset_lo: handler as u16,
            selector: KERNEL_CS,
            ist: ist & 0x7,
            type_attr: 0xEE, // Present, DPL=3, 64-bit Interrupt Gate (Ring-3 int3)
            offset_mid: (handler >> 16) as u16,
            offset_hi: (handler >> 32) as u32,
            zero: 0,
        }
    }
}

#[repr(C, packed)]
struct Idtr {
    limit: u16,
    base: u64,
}

#[repr(C)]
pub struct InterruptFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub vector: u64,
    pub error_code: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

static mut IDT: [IdtEntry; 256] = [IdtEntry::MISSING; 256];

macro_rules! isr_no_err {
    ($name:ident, $vec:expr) => {
        #[unsafe(naked)]
        extern "C" fn $name() {
            naked_asm!(
                "push 0",
                "push {vec}",
                "jmp {common}",
                vec = const $vec as u64,
                common = sym isr_common,
            );
        }
    };
}

macro_rules! isr_with_err {
    ($name:ident, $vec:expr) => {
        #[unsafe(naked)]
        extern "C" fn $name() {
            naked_asm!(
                "push {vec}",
                "jmp {common}",
                vec = const $vec as u64,
                common = sym isr_common,
            );
        }
    };
}

isr_no_err!(isr_de, 0);
isr_no_err!(isr_bp, 3);
isr_no_err!(isr_ud, 6);
isr_no_err!(isr_nm, 7);
isr_with_err!(isr_df, 8);
isr_with_err!(isr_gp, 13);
isr_with_err!(isr_pf, 14);
isr_no_err!(isr_mf, 16);
isr_with_err!(isr_ac, 17);
isr_no_err!(isr_xm, 19);
isr_no_err!(isr_timer, VEC_TIMER);
isr_no_err!(isr_kbd, VEC_KBD);
isr_no_err!(isr_mouse, VEC_MOUSE);
isr_no_err!(isr_ipi, VEC_IPI_SHOOTDOWN);
isr_no_err!(isr_resched, VEC_IPI_RESCHED);
isr_no_err!(isr_spurious, VEC_SPURIOUS);
isr_no_err!(isr_default, 254);

#[unsafe(naked)]
extern "C" fn isr_common() {
    naked_asm!(
        "push rax",
        "push rbx",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push rbp",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "mov rdi, rsp",
        "call {dispatch}",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rbp",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rbx",
        "pop rax",
        "add rsp, 16",
        "iretq",
        dispatch = sym exception_dispatch,
    );
}

extern "C" fn exception_dispatch(frame: &InterruptFrame) {
    let from_user = (frame.cs & 3) == 3 && crate::usermode::is_active();
    match frame.vector as u8 {
        VEC_TIMER => {
            apic::on_timer_irq();
            if from_user {
                crate::usermode::bounce_from_x86_interrupt(
                    frame,
                    crate::usermode::UserTrapReason::TimerIrq,
                );
            }
            return;
        }
        VEC_KBD => {
            KBD_IRQS.fetch_add(1, Ordering::Relaxed);
            super::ps2::on_keyboard_irq();
            apic::eoi();
            return;
        }
        VEC_MOUSE => {
            MOUSE_IRQS.fetch_add(1, Ordering::Relaxed);
            super::ps2::on_mouse_irq();
            apic::eoi();
            return;
        }
        VEC_IPI_SHOOTDOWN => {
            apic::on_ipi_shootdown();
            return;
        }
        VEC_IPI_RESCHED => {
            apic::on_ipi_resched();
            if from_user {
                crate::usermode::bounce_from_x86_interrupt(
                    frame,
                    crate::usermode::UserTrapReason::TimerIrq,
                );
            }
            return;
        }
        VEC_SPURIOUS => return,
        _ => {}
    }

    if from_user {
        let reason = if frame.vector == 14 {
            crate::usermode::UserTrapReason::PageFault {
                addr: read_cr2(),
                err: frame.error_code,
            }
        } else {
            crate::usermode::UserTrapReason::Exception {
                vector: frame.vector,
                err: frame.error_code,
                addr: frame.rip,
            }
        };
        crate::usermode::bounce_from_x86_interrupt(frame, reason);
    }

    let name = match frame.vector {
        0 => "#DE Divide Error",
        3 => "#BP Breakpoint",
        6 => "#UD Invalid Opcode",
        7 => "#NM Device Not Available",
        8 => "#DF Double Fault (IST1)",
        13 => "#GP General Protection Fault",
        14 => "#PF Page Fault",
        16 => "#MF x87 Floating-Point Error",
        17 => "#AC Alignment Check",
        19 => "#XM SIMD Floating-Point Exception",
        _ => "CPU Exception",
    };
    crate::fb_fill_rect(0, 0, 2048, 8, 0xDC2626);
    crate::panic_serial_print(format_args!(
        "\n[FATAL][x86_64] {} (vec={}, err={:#x})\n  RIP={:#018x} RSP={:#018x} RFLAGS={:#018x}\n",
        name, frame.vector, frame.error_code, frame.rip, frame.rsp, frame.rflags
    ));
    if frame.vector == 14 {
        crate::panic_serial_print(format_args!(
            "  CR2={:#018x} (P={} W={} U={} I={})\n",
            read_cr2(),
            frame.error_code & 1,
            (frame.error_code >> 1) & 1,
            (frame.error_code >> 2) & 1,
            (frame.error_code >> 4) & 1,
        ));
    }
    crate::halt_forever();
}

pub fn load_on_current_cpu() {
    let idtr = Idtr {
        limit: (core::mem::size_of::<[IdtEntry; 256]>() - 1) as u16,
        base: core::ptr::addr_of!(IDT) as u64,
    };
    // SAFETY: `IDT` is fully initialized on BSP and immutable across all cores.
    unsafe {
        asm!("lidt [{idtr}]", idtr = in(reg) &idtr, options(readonly, nostack, preserves_flags));
    }
}

pub fn init() {
    // SAFETY: Executed once on BSP with interrupts disabled before `lidt`.
    unsafe {
        let def = IdtEntry::new(isr_default as *const () as usize as u64, 0);
        for slot in core::ptr::addr_of_mut!(IDT).as_mut().unwrap().iter_mut() {
            *slot = def;
        }
        IDT[0] = IdtEntry::new(isr_de as *const () as usize as u64, 0);
        IDT[3] = IdtEntry::new_user(isr_bp as *const () as usize as u64, 0);
        IDT[6] = IdtEntry::new(isr_ud as *const () as usize as u64, 0);
        IDT[7] = IdtEntry::new(isr_nm as *const () as usize as u64, 0);
        IDT[8] = IdtEntry::new(isr_df as *const () as usize as u64, 1);
        IDT[13] = IdtEntry::new(isr_gp as *const () as usize as u64, 0);
        IDT[14] = IdtEntry::new(isr_pf as *const () as usize as u64, 0);
        IDT[16] = IdtEntry::new(isr_mf as *const () as usize as u64, 0);
        IDT[17] = IdtEntry::new(isr_ac as *const () as usize as u64, 0);
        IDT[19] = IdtEntry::new(isr_xm as *const () as usize as u64, 0);
        IDT[VEC_TIMER as usize] = IdtEntry::new(isr_timer as *const () as usize as u64, 0);
        IDT[VEC_KBD as usize] = IdtEntry::new(isr_kbd as *const () as usize as u64, 0);
        IDT[VEC_MOUSE as usize] = IdtEntry::new(isr_mouse as *const () as usize as u64, 0);
        IDT[VEC_IPI_SHOOTDOWN as usize] = IdtEntry::new(isr_ipi as *const () as usize as u64, 0);
        IDT[VEC_IPI_RESCHED as usize] = IdtEntry::new(isr_resched as *const () as usize as u64, 0);
        IDT[VEC_SPURIOUS as usize] = IdtEntry::new(isr_spurious as *const () as usize as u64, 0);
    }
    load_on_current_cpu();
}
