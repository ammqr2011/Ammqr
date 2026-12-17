// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

//! Aegis Memory Architecture (AMA) — Safe Kernel Memory Manager (`#![forbid(unsafe_code)]`).
//!
//! Integrates:
//! - 2-tier Physical `BuddyAllocator` (Order 0..10 + 2 MiB Huge Pages) + `PerCpuFrameCache`
//! - Slab + Buddy Kernel Heap (`extern crate alloc`)
//! - Live Dual-Arch 4-Level Hardware Page Table Mapping (`x86_64` PML4 & `AArch64` TTBR1)
//! - Mach-inspired `VmObject` / `AddressSpace` with W^X, ASLR, Demand Paging & CoW
//! - 4-Generation **MGLRU** + Refault Analyzer + Selective **LZ4** Compression Engine
//! - Hybrid **Apple Pressure + Linux PSI** Coordinator & 3-Bucket RAM Accounting

use alloc::collections::BTreeMap;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use ammqr_abi::{LogLevel, MemoryBuckets, MemoryPressure};
use ammqr_core::commpage::{COMMPAGE_USER_VA, CommpageHeader};
use ammqr_core::ledger_jetsam::{
    JETSAM_BAND_COMPOSITOR, JETSAM_BAND_CRITICAL, JetsamAction, JetsamManager, JetsamStats,
};
use ammqr_core::lockdep::LockClass;
use ammqr_core::mm::buddy::{BuddyAllocator, HUGE_PAGE_ORDER, PAGE_SIZE, PerCpuFrameCache};
use ammqr_core::mm::lz4;
use ammqr_core::mm::mglru::{MglruEngine, PageClass, ReclaimAction};
use ammqr_core::mm::pressure::{ProcessMemoryProfile, PsiMetrics, evaluate_pressure};
use ammqr_core::mm::vm::{AddressSpace, FaultResolution, VmObjectKind, VmProt};
use ammqr_core::vm_compressor::{CompressorSlot, VmCompressorPool, VmCompressorStats};
use ammqr_hal::boot::{BootInfo, MemoryKind};
use ammqr_hal::mm::MapFlags;

use crate::concurrency::OrderedLock;
use crate::{diag, time};

static PMM: OrderedLock<BuddyAllocator> = OrderedLock::new(LockClass::Pmm, BuddyAllocator::new());
static PCPU_CACHE: OrderedLock<PerCpuFrameCache> =
    OrderedLock::new(LockClass::ArchIrq, PerCpuFrameCache::new());
static MGLRU: OrderedLock<MglruEngine> = OrderedLock::new(LockClass::Vmm, MglruEngine::new());
static VM_COMPRESSOR: OrderedLock<VmCompressorPool> =
    OrderedLock::new(LockClass::Vmm, VmCompressorPool::new());
static COMPRESSED_PTE_MAP: OrderedLock<BTreeMap<(u64, u64), (CompressorSlot, bool)>> =
    OrderedLock::new(LockClass::Vmm, BTreeMap::new());
static JETSAM: OrderedLock<JetsamManager> =
    OrderedLock::new(LockClass::Service, JetsamManager::new());

static COMMPAGE_PHYS: AtomicU64 = AtomicU64::new(0);
static KASLR_SLIDE: AtomicU64 = AtomicU64::new(0);

static ESSENTIAL_BYTES: AtomicU64 = AtomicU64::new(0);
static RECLAIMABLE_BYTES: AtomicU64 = AtomicU64::new(0);
static TEMPORARY_BYTES: AtomicU64 = AtomicU64::new(0);
static COMPRESSED_BYTES: AtomicU64 = AtomicU64::new(0);
static FB_BACKBUF_PHYS: AtomicU64 = AtomicU64::new(0);
static FB_BACKBUF_LEN: AtomicU64 = AtomicU64::new(0);

/// Returns the AMA-PMM reserved contiguous physical shadow backbuffer `(phys, bytes)`
/// sized to hold the active UEFI GOP framebuffer (up to 4K 3840x2160) outside the 4 MiB heap.
pub fn fb_backbuffer_region() -> Option<(u64, usize)> {
    let p = FB_BACKBUF_PHYS.load(Ordering::Acquire);
    let len = FB_BACKBUF_LEN.load(Ordering::Acquire) as usize;
    if p != 0 && len >= 4096 { Some((p, len)) } else { None }
}

/// Initializes AMA physical frame allocator and 4 MiB kernel slab/heap arena.
pub fn init(boot: &BootInfo) {
    // Pick lowest usable physical base >= 1 MiB as the Buddy window origin.
    let mut min_usable = u64::MAX;
    for r in boot.memory_map() {
        if r.kind == MemoryKind::Usable && r.length >= 64 * 1024 {
            let start = r.base.max(0x0010_0000);
            if start < min_usable {
                min_usable = start;
            }
        }
    }
    if min_usable == u64::MAX {
        panic!("AMA: no usable physical RAM found in Limine memory map");
    }
    min_usable &= !0xFFF;

    // Carve an exclusive contiguous physical shadow backbuffer directly from the Limine
    // memory map (outside the 4 MiB kernel heap!) so 1280x800 / 1080p / 4K GOP never OOM panics.
    let want_fb_bytes = boot
        .framebuffer
        .map(|fb| {
            let raw = (fb.width as u64)
                .saturating_mul(fb.height as u64)
                .saturating_mul(4);
            let aligned = raw.div_ceil(4096).saturating_mul(4096);
            aligned.min(64 * 1024 * 1024)
        })
        .unwrap_or(0);
    let mut reserved_fb: Option<(u64, u64)> = None;
    if want_fb_bytes > 0 {
        for r in boot.memory_map() {
            if r.kind == MemoryKind::Usable {
                let start = r.base.max(min_usable).div_ceil(4096).saturating_mul(4096);
                let end = r.base.saturating_add(r.length) & !0xFFF;
                if end > start && (end - start) >= want_fb_bytes.saturating_add(16 * 1024 * 1024) {
                    let bb_start = end - want_fb_bytes;
                    reserved_fb = Some((bb_start, want_fb_bytes));
                    FB_BACKBUF_PHYS.store(bb_start, Ordering::Release);
                    FB_BACKBUF_LEN.store(want_fb_bytes, Ordering::Release);
                    break;
                }
            }
        }
    }

    {
        let mut pmm = PMM.lock_checked();
        pmm.init(min_usable, boot.total_ram_bytes.max(64 * 1024 * 1024));
        for r in boot.memory_map() {
            if r.kind == MemoryKind::Usable {
                let start = r.base.max(min_usable);
                let mut end = r.base.saturating_add(r.length);
                if let Some((bb_start, bb_len)) = reserved_fb {
                    let bb_end = bb_start.saturating_add(bb_len);
                    if bb_start >= start && bb_end <= end {
                        if bb_start > start {
                            pmm.add_usable_region(start, bb_start - start);
                        }
                        if end > bb_end {
                            pmm.add_usable_region(bb_end, end - bb_end);
                        }
                        continue;
                    } else if bb_start < end && bb_end > start {
                        end = bb_start.min(end);
                    }
                }
                if end > start {
                    pmm.add_usable_region(start, end - start);
                }
            }
        }
        // Carve a contiguous 4 MiB (Order 10) slab/heap arena directly from AMA PMM.
        let heap_phys = pmm
            .alloc_order(10)
            .expect("AMA: failed to allocate 4 MiB Order-10 kernel slab heap");
        diag::assert::kassert(
            ammqr_hal::heap::init_from_phys(heap_phys, 4 * 1024 * 1024),
            "AMA: failed to initialize kernel GlobalAlloc heap",
        );
    }

    let kernel_img = boot.kernel_virt_end.saturating_sub(boot.kernel_virt_start);
    ESSENTIAL_BYTES.store(kernel_img.saturating_add(4 * 1024 * 1024), Ordering::Release);
    ammqr_hal::mm::register_frame_allocator(alloc_frame);
    ammqr_hal::mm::register_frame_deallocator(free_frame);
    ammqr_hal::heap::register_arena_grower(grow_heap_arena_2m);

    // Initialize XNU-modeled zero-syscall Commpage frame & KASLR entropy slide
    let slide = ammqr_hal::mm::compute_kaslr_slide(diag::entropy::next_u64());
    KASLR_SLIDE.store(slide, Ordering::Release);
    if let Some(cp_phys) = alloc_frame() {
        ammqr_hal::mm::zero_frame(cp_phys);
        COMMPAGE_PHYS.store(cp_phys, Ordering::Release);
        refresh_commpage();
    }
    // Register protected system tasks in 20-band Jetsam immediately
    {
        let mut jm = JETSAM.lock_checked();
        jm.register_task(0, "ammqr-kernel", JETSAM_BAND_CRITICAL, 0, 0);
        jm.register_task(1, "initd", JETSAM_BAND_CRITICAL, 0, 0);
        jm.register_task(2, "prism-compositor", JETSAM_BAND_COMPOSITOR, 0, 0);
    }
}

fn grow_heap_arena_2m() -> Option<(u64, usize)> {
    let phys = alloc_huge_2m()?;
    Some((phys, 2 * 1024 * 1024))
}

/// Writes fresh calibrated timekeeping & hardware flags into the shared read-only `Commpage`.
pub fn refresh_commpage() {
    let phys = COMMPAGE_PHYS.load(Ordering::Acquire);
    if phys == 0 {
        return;
    }
    let (granule, hw_16k) = ammqr_hal::mm::probe_page_granule();
    let flags = 1u32 | (1u32 << 1) | if hw_16k { 1u32 << 4 } else { 0 };
    let mut hdr = CommpageHeader::new(
        granule.bytes() as u32,
        time::freq_hz().max(1),
        ammqr_hal::smp::online_cpus().max(1) as u32,
        flags,
    );
    hdr.base_ticks = ammqr_hal::read_timestamp();
    hdr.base_mono_ns = time::monotonic_ns();
    hdr.wall_epoch_ns = time::now_ns(time::ClockDomain::WallClock);
    let bytes = hdr.to_bytes();
    let _ = ammqr_hal::mm::write_frame(phys, 0, &bytes);
}

pub fn commpage_phys() -> u64 {
    COMMPAGE_PHYS.load(Ordering::Acquire)
}

pub fn map_commpage_into_user(aspace_root: u64) -> bool {
    let phys = commpage_phys();
    if phys == 0 {
        return false;
    }
    refresh_commpage();
    ammqr_hal::mm::map_commpage_in(aspace_root, COMMPAGE_USER_VA, phys)
}

pub fn kaslr_slide() -> u64 {
    KASLR_SLIDE.load(Ordering::Acquire)
}

/// Compresses a live 4 KiB physical user frame into the packed C-Segment VM Compressor pool
/// and returns its `CompressorSlot` handle (freeing the physical frame immediately!).
pub fn compress_user_frame(phys: u64) -> Option<CompressorSlot> {
    let mut buf = alloc::vec![0u8; PAGE_SIZE];
    if !ammqr_hal::mm::read_frame(phys, 0, &mut buf) {
        return None;
    }
    let slot = VM_COMPRESSOR.lock_checked().compress_page(&buf)?;
    let st = VM_COMPRESSOR.lock_checked().stats();
    COMPRESSED_BYTES.store(st.compressed_bytes, Ordering::Release);
    free_frame(phys);
    Some(slot)
}

/// Transparently decompresses `slot` into a newly allocated physical 4 KiB frame on live `#PF`!
pub fn decompress_user_frame(slot: CompressorSlot) -> Option<u64> {
    let mut buf = alloc::vec![0u8; PAGE_SIZE];
    let n = VM_COMPRESSOR.lock_checked().decompress_and_free(slot, &mut buf)?;
    if n != PAGE_SIZE {
        return None;
    }
    let new_phys = alloc_frame()?;
    if !ammqr_hal::mm::write_frame(new_phys, 0, &buf) {
        free_frame(new_phys);
        return None;
    }
    let st = VM_COMPRESSOR.lock_checked().stats();
    COMPRESSED_BYTES.store(st.compressed_bytes, Ordering::Release);
    Some(new_phys)
}

pub fn vm_compressor_stats() -> VmCompressorStats {
    VM_COMPRESSOR.lock_checked().stats()
}

/// Live hardware VM pageout: unmaps `virt` in `aspace`, invalidates TLB, compresses the
/// physical 4 KiB page into packed `CSegment` RAM, frees the frame, and records its slot
/// so a subsequent hardware `#PF` / Data Abort transparently restores the page!
pub fn pageout_user_va(aspace: u64, virt: u64, writable: bool) -> bool {
    let page = virt & !0xFFF;
    let Some(phys) = ammqr_hal::mm::unmap_user_4k_in(aspace, page) else {
        return false;
    };
    ammqr_hal::mm::tlb_shootdown_range(page, PAGE_SIZE as u64);
    let Some(slot) = compress_user_frame(phys) else {
        let _ = ammqr_hal::mm::map_user_4k_in(aspace, page, phys, writable, false);
        return false;
    };
    COMPRESSED_PTE_MAP
        .lock_checked()
        .insert((aspace, page), (slot, writable));
    true
}

/// Live hardware `#PF` / AArch64 Data Abort hook: if `(aspace, fault_addr)` was paged out
/// to the In-RAM VM Compressor, transparently decompresses it into a fresh physical frame,
/// remaps the hardware PTE, and returns `true` so Ring-3 resumes seamlessly!
pub fn try_fault_in_compressed_page(aspace: u64, fault_addr: u64) -> bool {
    let page = fault_addr & !0xFFF;
    let entry = COMPRESSED_PTE_MAP.lock_checked().remove(&(aspace, page));
    let Some((slot, writable)) = entry else {
        return false;
    };
    let Some(new_phys) = decompress_user_frame(slot) else {
        return false;
    };
    ammqr_hal::mm::map_user_4k_in(aspace, page, new_phys, writable, false)
}

pub fn jetsam_register_task(pid: u32, name: &str, band: u8, soft: u64, hard: u64) {
    JETSAM.lock_checked().register_task(pid, name, band, soft, hard);
}

pub fn jetsam_update_memory(pid: u32, internal: u64, compressed: u64, volatile: u64) {
    JETSAM
        .lock_checked()
        .update_memory(pid, internal, compressed, volatile);
}

pub fn jetsam_bill_voucher_cpu(origin_pid: u32, cpu_ns: u64) {
    JETSAM.lock_checked().bill_voucher_cpu(origin_pid, cpu_ns);
}

pub fn jetsam_evaluate(pressure: MemoryPressure) -> JetsamAction {
    JETSAM.lock_checked().evaluate_step(pressure)
}

pub fn jetsam_stats() -> JetsamStats {
    JETSAM.lock_checked().stats()
}

pub fn alloc_frame() -> Option<u64> {
    let mut pmm = PMM.lock_checked();
    let mut cache = PCPU_CACHE.lock_checked();
    cache.alloc(&mut pmm)
}

pub fn free_frame(phys: u64) {
    let mut pmm = PMM.lock_checked();
    let mut cache = PCPU_CACHE.lock_checked();
    cache.free(phys, &mut pmm);
}

/// Allocates one `2 MiB`-aligned physical HugePage block directly from the AMA Buddy PMM.
pub fn alloc_huge_2m() -> Option<u64> {
    PMM.lock_checked().alloc_huge_2m()
}

/// Frees a `2 MiB` physical HugePage block back to the AMA Buddy PMM.
pub fn free_huge_2m(phys: u64) -> bool {
    PMM.lock_checked().free_order(phys, HUGE_PAGE_ORDER)
}

pub fn memory_buckets() -> MemoryBuckets {
    let pmm = PMM.lock_checked();
    MemoryBuckets {
        total_bytes: pmm.total_bytes(),
        free_bytes: pmm.free_bytes(),
        essential_bytes: ESSENTIAL_BYTES.load(Ordering::Acquire),
        reclaimable_bytes: RECLAIMABLE_BYTES.load(Ordering::Acquire),
        temporary_bytes: TEMPORARY_BYTES.load(Ordering::Acquire),
        compressed_bytes: COMPRESSED_BYTES.load(Ordering::Acquire),
    }
}

/// Runs Phase 3 (AMA Core: Buddy, HugePage, Slab Heap, 4-Level Live Paging) and
/// Phase 4 (AMA Advanced: Demand Paging, CoW, MGLRU, LZ4 Compression, Hybrid PSI).
pub fn run_phase3_4_self_tests() {
    // --- PHASE 3: Physical Buddy + 2 MiB Huge Page + Per-CPU Cache ---
    let t_alloc0 = time::monotonic_ns();
    let f1 = alloc_frame().expect("AMA alloc_frame 1");
    let f2 = alloc_frame().expect("AMA alloc_frame 2");
    diag::assert::kassert(f1 != f2, "AMA returned duplicate physical frames");
    ammqr_hal::mm::zero_frame(f1);
    let huge = PMM
        .lock_checked()
        .alloc_huge_2m()
        .expect("AMA 2 MiB Huge Page allocation failed");
    diag::assert::kassert(huge.is_multiple_of(2 * 1024 * 1024), "2 MiB Huge Page unaligned");
    diag::assert::kassert(
        PMM.lock_checked().free_order(huge, HUGE_PAGE_ORDER),
        "AMA Huge Page free failed",
    );
    let alloc_ns = time::monotonic_ns().saturating_sub(t_alloc0);

    // --- PHASE 3: Real `alloc` (Vec + BTreeMap + Arc) on AMA Slab Heap ---
    let mut map: BTreeMap<u32, Arc<Vec<u8>>> = BTreeMap::new();
    for i in 0..64u32 {
        let v = alloc::vec![(i & 0xFF) as u8; 48 + (i as usize % 32)];
        map.insert(i, Arc::new(v));
    }
    diag::assert::kassert(map.len() == 64, "BTreeMap allocation count mismatch");
    diag::assert::kassert(map[&42][0] == 42, "Arc<Vec<u8>> data corruption");
    drop(map); // Return blocks to Slab free-lists
    // Allocate again to verify O(1) Slab reuse hits!
    let mut reuse = Vec::with_capacity(32);
    for i in 0..32u64 {
        reuse.push(Arc::new(i * 17));
    }
    diag::assert::kassert(*reuse[10] == 170, "Slab reuse corruption");
    drop(reuse);
    let hstats = ammqr_hal::heap::stats();
    diag::assert::kassert(hstats.slab_hits > 0, "Slab allocator did not reuse freed slots");

    // --- PHASE 3: Real Hardware 4-Level Page Table Live Map/Write/Translate/Unmap ---
    // Map a fresh physical frame at a canonical higher-half test VA valid on both 39-bit & 48-bit MMUs.
    let test_va: u64 = 0xFFFF_FF90_0040_0000;
    let map_ok = ammqr_hal::mm::map_4k(test_va, f1, MapFlags::KERNEL_RW, || {
        PMM.lock_checked().alloc_order(0)
    });
    diag::assert::kassert(map_ok, "4-level hardware map_4k failed");
    diag::assert::kassert(
        ammqr_hal::mm::translate(test_va) == Some(f1),
        "4-level hardware translate mismatch",
    );
    let magic = 0xA002_CAFE_BEEF_2027u64;
    ammqr_hal::mm::write_virt_u64(test_va, magic);
    diag::assert::kassert(
        ammqr_hal::mm::read_virt_u64(test_va) == magic,
        "Read-back through newly mapped 4-level VA failed",
    );
    // Verify the exact same bytes landed in physical frame `f1` via HHDM!
    let mut phys_check = [0u8; 8];
    diag::assert::kassert(
        ammqr_hal::mm::read_frame(f1, 0, &mut phys_check),
        "HHDM read_frame failed",
    );
    diag::assert::kassert(
        u64::from_le_bytes(phys_check) == magic,
        "Physical frame did not match virtual write",
    );
    diag::assert::kassert(
        ammqr_hal::mm::unmap_4k(test_va) == Some(f1),
        "4-level hardware unmap_4k failed",
    );
    diag::assert::kassert(
        ammqr_hal::mm::translate(test_va).is_none(),
        "VA still translated after unmap_4k",
    );

    let buckets = memory_buckets();
    let essential_mib = buckets.essential_bytes / (1024 * 1024);
    diag::assert::kassert(
        essential_mib <= 48,
        "LeanCore Gate violation: Essential RAM exceeded 48 MiB",
    );

    diag::logger::log(
        LogLevel::Info,
        "AMA-3",
        format_args!(
            "Buddy+Huge2M=OK alloc_dt={}ns Slab(allocs={} frees={} hits={} live={}B) 4LvlPaging=OK Essential={}MiB Free={}MiB",
            alloc_ns,
            hstats.alloc_count,
            hstats.free_count,
            hstats.slab_hits,
            hstats.live_bytes,
            essential_mib,
            buckets.free_bytes / (1024 * 1024),
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE3", format_args!("AMMQR_V2_PHASE3_AMA_CORE_OK"));

    // --- PHASE 4: ASLR, Demand Paging, Copy-on-Write (CoW) ---
    let aslr_va = AddressSpace::aslr_base(diag::entropy::next_u64(), 0x0000_2000_0000);
    let mut aspace = AddressSpace::new(100);
    // W^X invariant check: R+W+X must be rejected
    diag::assert::kassert(
        !aspace.map_region(
            aslr_va,
            0x4000,
            VmProt::READ.union(VmProt::WRITE).union(VmProt::EXEC),
            VmObjectKind::Anonymous,
        ),
        "W^X violation was not rejected",
    );
    diag::assert::kassert(
        aspace.map_region(
            aslr_va,
            0x4000,
            VmProt::READ.union(VmProt::WRITE).union(VmProt::USER),
            VmObjectKind::Anonymous,
        ),
        "AddressSpace map_region failed",
    );

    let res_demand = aspace.handle_fault(aslr_va + 0x100, true, alloc_frame);
    let demand_phys = match res_demand {
        FaultResolution::DemandMapped { phys } => phys,
        other => panic!("Expected DemandMapped, got {:?}", other),
    };
    let payload = b"AMMQR_COW_ORIGINAL_PAGE_PAYLOAD!";
    diag::assert::kassert(ammqr_hal::mm::write_frame(demand_phys, 0, payload), "write_frame failed");

    // Simulate fork() sharing this page as Copy-on-Write (`refcount = 2`)
    diag::assert::kassert(aspace.share_cow_page(aslr_va, demand_phys, 2), "share_cow_page failed");
    let res_cow = aspace.handle_fault(aslr_va + 0x100, true, alloc_frame);
    let cow_new_phys = match res_cow {
        FaultResolution::CowCopied { old_phys, new_phys } => {
            diag::assert::kassert(old_phys == demand_phys, "CoW old_phys mismatch");
            diag::assert::kassert(ammqr_hal::mm::copy_frame(new_phys, old_phys), "CoW copy_frame failed");
            new_phys
        }
        other => panic!("Expected CowCopied, got {:?}", other),
    };
    let mut verify_cow = [0u8; 32];
    diag::assert::kassert(
        ammqr_hal::mm::read_frame(cow_new_phys, 0, &mut verify_cow),
        "CoW read_frame failed",
    );
    diag::assert::kassert(&verify_cow == payload, "CoW copied frame content mismatch");
    free_frame(demand_phys);
    free_frame(cow_new_phys);

    // --- PHASE 4: 4-Gen MGLRU + Refault Analyzer + Real 4 KiB LZ4 Selective Compression ---
    let mut raw_page = alloc::vec![0u8; PAGE_SIZE];
    for (i, b) in raw_page.iter_mut().enumerate() {
        *b = if i < 2048 { (i % 24) as u8 } else { 0x5A };
    }
    diag::assert::kassert(ammqr_hal::mm::write_frame(f2, 0, &raw_page), "seed f2 failed");
    let mut page_read = alloc::vec![0u8; PAGE_SIZE];
    diag::assert::kassert(ammqr_hal::mm::read_frame(f2, 0, &mut page_read), "read f2 failed");

    let mut comp_buf = alloc::vec![0u8; PAGE_SIZE];
    let comp_len = lz4::compress_block(&page_read, &mut comp_buf)
        .expect("AMA LZ4 compression failed on compressible 4 KiB page");
    diag::assert::kassert(comp_len < 512, "Expected strong LZ4 compression ratio on cold page");

    let mut decomp_buf = alloc::vec![0u8; PAGE_SIZE];
    let decomp_len = lz4::decompress_block(&comp_buf[..comp_len], &mut decomp_buf)
        .expect("AMA LZ4 decompression failed");
    diag::assert::kassert(decomp_len == PAGE_SIZE && decomp_buf == raw_page, "LZ4 round-trip mismatch");
    COMPRESSED_BYTES.fetch_add(comp_len as u64, Ordering::Relaxed);
    TEMPORARY_BYTES.fetch_add(comp_len as u64, Ordering::Relaxed);

    let (rc_clean, rc_comp, refaults) = {
        let mut mg = MGLRU.lock_checked();
        mg.track_page(1000, PageClass::Pinned);
        mg.track_page(1001, PageClass::PurgeableCache);
        mg.track_page(1002, PageClass::Anonymous);
        for _ in 0..4 {
            mg.age_tick();
        }
        diag::assert::kassert(
            mg.select_reclaim_candidate() == Some(ReclaimAction::DropClean(1001)),
            "MGLRU did not evict PurgeableCache first",
        );
        diag::assert::kassert(
            mg.select_reclaim_candidate() == Some(ReclaimAction::CompressAnon(1002)),
            "MGLRU did not select cold Anonymous page for LZ4 compression",
        );
        diag::assert::kassert(
            mg.select_reclaim_candidate().is_none(),
            "MGLRU illegally reclaimed a Pinned page",
        );
        // Trigger a refault on pfn 1002
        mg.track_page(1002, PageClass::Anonymous);
        let (c, k, r, _) = mg.stats();
        (c, k, r)
    };
    diag::assert::kassert(refaults >= 1, "MGLRU Refault Analyzer failed to count refault");

    // --- PHASE 4: Hybrid Apple Pressure + Linux PSI + Working Set Budget ---
    let cur_buckets = memory_buckets();
    let dec_norm = evaluate_pressure(&cur_buckets, &PsiMetrics::default());
    diag::assert::kassert(dec_norm.pressure == MemoryPressure::Normal, "Idle system pressure should be Normal");

    let psi_crit = PsiMetrics {
        mem_some_permille: 280,
        mem_full_permille: 40,
        cpu_some_permille: 50,
        io_some_permille: 20,
    };
    let dec_crit = evaluate_pressure(&cur_buckets, &psi_crit);
    diag::assert::kassert(
        dec_crit.pressure == MemoryPressure::Critical && dec_crit.run_compression && dec_crit.freeze_low_priority_bg,
        "Hybrid Pressure+PSI failed to escalate on memory stall",
    );

    let ws = ProcessMemoryProfile {
        pid: 100,
        virtual_bytes: 128 * 1024 * 1024,
        resident_bytes: 36 * 1024 * 1024,
        compressed_bytes: comp_len as u64,
        shared_bytes: 4 * 1024 * 1024,
        private_bytes: 32 * 1024 * 1024,
        soft_limit_bytes: 32 * 1024 * 1024,
        hard_limit_bytes: 64 * 1024 * 1024,
        pinned_quota_bytes: 4 * 1024 * 1024,
        compression_eligible: true,
    };
    diag::assert::kassert(
        ws.exceeds_soft_limit() && !ws.exceeds_hard_limit(),
        "Working Set budget classifier mismatch",
    );

    free_frame(f1);
    free_frame(f2);

    let (demand_cnt, cow_cnt) = aspace.fault_stats();
    diag::logger::log(
        LogLevel::Info,
        "AMA-4",
        format_args!(
            "ASLR={:#x} Demand={} CoW={} MGLRU(clean={} comp={} refault={}) LZ4(4096B->{}B) PSI(norm={:?},crit={:?})",
            aslr_va,
            demand_cnt,
            cow_cnt,
            rc_clean,
            rc_comp,
            refaults,
            comp_len,
            dec_norm.pressure,
            dec_crit.pressure,
        ),
    );
    diag::logger::log(LogLevel::Info, "PHASE4", format_args!("AMMQR_V2_PHASE4_AMA_ADV_OK"));
}
