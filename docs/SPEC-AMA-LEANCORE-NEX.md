# Technical Specification: AMA, LeanCore & NEX

## 1. Aegis Memory Architecture (AMA)
- **Physical Frame Manager:** 2-tier `BuddyAllocator` (`Order 0..=10`, 4 KiB..4 MiB) + lock-free `PerCpuFrameCache` + `ZoneDma32`/`ZoneNormal`/`ZoneMovable` + 2 MiB Huge Pages.
- **Object & Heap Layer:** `SlabAllocator` (`16 B..2048 B` + typed object caches) backing kernel `GlobalAlloc` with interrupt-context guard rails.
- **Virtual Memory:** Mach-inspired `VmObject` (`Anonymous`, `FileBacked`, `Shared`, `Device`), `AddressSpace` (`BTreeMap<VAddr, VmRegion>`), ASLR, Demand Paging, Copy-on-Write, `PageCache`.
- **Adaptive Reclaim & Compression:** 4-generation **MGLRU** + sampled PTE `Accessed`/`Dirty` tracker + **Refault Analyzer** + **Selective LZ4 Compression** (cold anonymous pages only, capped pool) + Swap engine.
- **Pressure & Working Set:** Hybrid **Apple Memory Pressure** (`Normal`/`Warning`/`Critical`/`Emergency`) + **Linux PSI** (`some`/`full` stall times) + Windows-inspired per-process **Working Set & Soft/Hard Budgets**.

## 2. LeanCore Resource Architecture
- **Three Memory Buckets:** `Essential` (core baseline), `Reclaimable` (cache/purgeable), `Temporary` (compression/I-O scratch).
- **On-Demand Activation:** Boot loads only `hal + kernel + initd + configd + logd`; optional services (`netd`, `audiod`, `devhostd`, `continuityd`) activate on IPC request; compatibility runtimes (`linuxd`, `amwin`, `wasid`) consume `0 B` until invoked.
- **Unified Resource QoS:** Coordinated `Realtime` / `Interactive` / `GameMode` / `Normal` / `Background` / `Idle` scheduling across CPU, AMA Memory, GPU frame pacing, and Block I/O.

## 3. NEX (Next Experience Engine — Strictly Optional)
- **Privacy Law:** 100% on-device anonymized usage transitions (`≤ 512 KiB` RAM), zero private file content inspection, zero network capability, instant one-click disable + purge.
- **3 Pillars:** *Predict Before Demand* (Markov + time-of-day confidence), *Prepare Only What Matters* (PageCache readahead, dynamic linker closures, glyph/shader/visible-viewport thumbnail prep), *Never Sacrifice Responsiveness* (instant abort on `Warning` pressure or user interaction).
- **System Intelligence API:** Apps submit `PreparationRequest { hint, priority, memory_budget, expiration_ms }` mediated by `nexd` under current AMA pressure.
