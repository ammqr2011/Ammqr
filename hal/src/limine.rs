// SPDX-License-Identifier: GPL-3.0-only

//! Pure `#![no_std]` Limine Boot Protocol v3 definitions (x86_64 & AArch64).
//!
//! Zero external crate dependencies — exact binary ABI per the Limine v8+ spec,
//! including MP (SMP multi-core) and Executable File (`cmdline`) requests.

use core::cell::UnsafeCell;
use core::sync::atomic::AtomicU64;

pub const COMMON_MAGIC_0: u64 = 0xc7b1_dd30_df4c_8b88;
pub const COMMON_MAGIC_1: u64 = 0x0a82_e883_a194_f07b;

#[repr(C)]
pub struct StartMarker([u64; 4]);
#[repr(C)]
pub struct EndMarker([u64; 2]);
#[repr(C)]
pub struct BaseRevision([u64; 3]);

unsafe impl Sync for StartMarker {}
unsafe impl Sync for EndMarker {}
unsafe impl Sync for BaseRevision {}

#[used]
#[unsafe(link_section = ".limine_requests_start")]
static START_MARKER: StartMarker = StartMarker([
    0xf6b8_f4b3_9de7_d1ae,
    0xfab9_1a69_40fc_b9cf,
    0x785c_6ed0_15d3_e316,
    0x181e_920a_7852_b9d9,
]);

#[used]
#[unsafe(link_section = ".limine_requests")]
static BASE_REVISION: BaseRevision = BaseRevision([
    0xf956_2b2d_5c95_a6c8,
    0x6a7b_3849_4453_6bdc,
    3, // Limine protocol revision 3
]);

#[used]
#[unsafe(link_section = ".limine_requests_end")]
static END_MARKER: EndMarker = EndMarker([0xadc0_e053_1bb1_0d03, 0x9572_709f_3176_4c62]);

#[repr(C)]
pub struct Request<T> {
    id: [u64; 4],
    revision: u64,
    response: UnsafeCell<*const T>,
}

// SAFETY: Limine populates `response` strictly before entering `_start`.
unsafe impl<T: Sync> Sync for Request<T> {}

impl<T> Request<T> {
    pub const fn new(id2: u64, id3: u64, revision: u64) -> Self {
        Self {
            id: [COMMON_MAGIC_0, COMMON_MAGIC_1, id2, id3],
            revision,
            response: UnsafeCell::new(core::ptr::null()),
        }
    }

    pub fn response(&self) -> Option<&'static T> {
        // SAFETY: Volatile load prevents the compiler from caching `null`.
        let ptr = unsafe { core::ptr::read_volatile(self.response.get()) };
        if ptr.is_null() {
            None
        } else {
            // SAFETY: Limine guarantees non-null responses point to valid memory.
            Some(unsafe { &*ptr })
        }
    }
}

#[repr(C)]
pub struct MpRequest {
    id: [u64; 4],
    revision: u64,
    response: UnsafeCell<*const MpResponse>,
    flags: u64,
}

// SAFETY: Limine populates `response` before `_start`.
unsafe impl Sync for MpRequest {}

impl MpRequest {
    pub const fn new() -> Self {
        Self {
            id: [COMMON_MAGIC_0, COMMON_MAGIC_1, 0x95a6_7b81_9a1b_857e, 0xa0b6_1b72_3b6a_73e0],
            revision: 0,
            response: UnsafeCell::new(core::ptr::null()),
            flags: 0,
        }
    }

    pub fn response(&self) -> Option<&'static MpResponse> {
        // SAFETY: Volatile load reads Limine's written response pointer.
        let ptr = unsafe { core::ptr::read_volatile(self.response.get()) };
        if ptr.is_null() {
            None
        } else {
            // SAFETY: Non-null response is valid per Limine MP spec.
            Some(unsafe { &*ptr })
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[repr(C)]
pub struct MpInfo {
    pub processor_id: u32,
    pub lapic_id: u32,
    pub reserved: u64,
    pub goto_address: AtomicU64,
    pub extra_argument: u64,
}

#[cfg(target_arch = "x86_64")]
#[repr(C)]
pub struct MpResponse {
    pub revision: u64,
    pub flags: u32,
    pub bsp_lapic_id: u32,
    pub cpu_count: u64,
    pub cpus: *const *mut MpInfo,
}

#[cfg(target_arch = "aarch64")]
#[repr(C)]
pub struct MpInfo {
    pub processor_id: u32,
    pub reserved1: u32,
    pub mpidr: u64,
    pub reserved: u64,
    pub goto_address: AtomicU64,
    pub extra_argument: u64,
}

#[cfg(target_arch = "aarch64")]
#[repr(C)]
pub struct MpResponse {
    pub revision: u64,
    pub flags: u64,
    pub bsp_mpidr: u64,
    pub cpu_count: u64,
    pub cpus: *const *mut MpInfo,
}

// SAFETY: Bootloader MP table; per-CPU `goto_address` is accessed atomically.
unsafe impl Sync for MpResponse {}
unsafe impl Sync for MpInfo {}

pub fn base_revision_supported() -> bool {
    // SAFETY: Limine sets BASE_REVISION[2] to 0 when the requested revision is supported.
    let val = unsafe { core::ptr::read_volatile(&BASE_REVISION.0[2]) };
    val == 0
}

#[repr(C)]
pub struct HhdmResponse {
    pub revision: u64,
    pub offset: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MemmapEntry {
    pub base: u64,
    pub length: u64,
    pub kind: u64,
}

pub const MEMMAP_USABLE: u64 = 0;
pub const MEMMAP_RESERVED: u64 = 1;
pub const MEMMAP_ACPI_RECLAIMABLE: u64 = 2;
pub const MEMMAP_ACPI_NVS: u64 = 3;
pub const MEMMAP_BAD_MEMORY: u64 = 4;
pub const MEMMAP_BOOTLOADER_RECLAIMABLE: u64 = 5;
pub const MEMMAP_EXECUTABLE_AND_MODULES: u64 = 6;
pub const MEMMAP_FRAMEBUFFER: u64 = 7;

#[repr(C)]
pub struct MemmapResponse {
    pub revision: u64,
    pub entry_count: u64,
    pub entries: *const *const MemmapEntry,
}

unsafe impl Sync for MemmapResponse {}

#[repr(C)]
pub struct Framebuffer {
    pub address: *mut u8,
    pub width: u64,
    pub height: u64,
    pub pitch: u64,
    pub bpp: u16,
    pub memory_model: u8,
    pub red_mask_size: u8,
    pub red_mask_shift: u8,
    pub green_mask_size: u8,
    pub green_mask_shift: u8,
    pub blue_mask_size: u8,
    pub blue_mask_shift: u8,
}

#[repr(C)]
pub struct FramebufferResponse {
    pub revision: u64,
    pub framebuffer_count: u64,
    pub framebuffers: *const *const Framebuffer,
}

unsafe impl Sync for FramebufferResponse {}

#[repr(C)]
pub struct RsdpResponse {
    pub revision: u64,
    pub address: u64,
}

#[repr(C)]
pub struct DtbResponse {
    pub revision: u64,
    pub dtb_ptr: *const u8,
}

unsafe impl Sync for DtbResponse {}

#[repr(C)]
pub struct LimineFile {
    pub revision: u64,
    pub address: *const u8,
    pub size: u64,
    pub path: *const u8,
    pub string: *const u8,
    pub media_type: u32,
    pub unused: u32,
    pub tftp_ip: u32,
    pub tftp_port: u32,
    pub partition_index: u32,
    pub mbr_disk_id: u32,
    pub gpt_disk_uuid: [u32; 4],
    pub gpt_part_uuid: [u32; 4],
    pub part_uuid: [u32; 4],
}

#[repr(C)]
pub struct ExecFileResponse {
    pub revision: u64,
    pub file: *const LimineFile,
}

unsafe impl Sync for ExecFileResponse {}

#[repr(C)]
pub struct ModuleResponse {
    pub revision: u64,
    pub module_count: u64,
    pub modules: *const *const LimineFile,
}

unsafe impl Sync for ModuleResponse {}

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static HHDM_REQ: Request<HhdmResponse> =
    Request::new(0x48dc_f1cb_8ad2_b852, 0x6398_4e95_9a98_244b, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static MEMMAP_REQ: Request<MemmapResponse> =
    Request::new(0x67cf_3d9d_378a_806f, 0xe304_acdf_c50c_3c62, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static FB_REQ: Request<FramebufferResponse> =
    Request::new(0x9d58_27dc_d881_dd75, 0xa314_8604_f6fa_b11b, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static RSDP_REQ: Request<RsdpResponse> =
    Request::new(0xc5e7_7b6b_397e_7b43, 0x2763_7845_accd_cf3c, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static DTB_REQ: Request<DtbResponse> =
    Request::new(0xb40d_db48_fb54_bac7, 0x5450_8149_3f81_ffb7, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static MODULE_REQ: Request<ModuleResponse> =
    Request::new(0x3e7e_2797_02be_32af, 0xca1c_4f3b_d128_0cee, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static EXEC_FILE_REQ: Request<ExecFileResponse> =
    Request::new(0xad97_e90e_83f1_ed67, 0x31eb_5d1c_5ff2_3b69, 0);

#[used]
#[unsafe(link_section = ".limine_requests")]
pub static MP_REQ: MpRequest = MpRequest::new();
