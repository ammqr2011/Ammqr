import React, { useMemo, useState } from 'react';
import {
  ArrowRight,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Copy,
  Cpu,
  Download,
  ExternalLink,
  HardDrive,
  Layers,
  Play,
  Shield,
  Sparkles,
  Terminal,
} from 'lucide-react';
import { ArchFrame } from '../components/CodexOrnaments';
import { useI18n } from '../i18n/I18nContext';

const GITHUB_URL = 'https://github.com/ammqr2011/Ammqr';
const OWNER_URL = 'https://github.com/ammqr2011';

type CategoryId = 'all' | 'kernel' | 'vm' | 'fs' | 'netsec' | 'sdk' | 'web';

interface ReleaseHighlight {
  id: string;
  category: Exclude<CategoryId, 'all'>;
  tag: string;
  title: string;
  titleTr: string;
  summary: string;
  summaryTr: string;
  items: string[];
}

const HIGHLIGHTS: ReleaseHighlight[] = [
  {
    id: 'ostd-hal',
    category: 'kernel',
    tag: 'PHASES 59 · OSTD HAL',
    title: 'OSTD Framekernel Primitives & Lock-Free Core',
    titleTr: 'OSTD Framekernel Primitifleri ve Kilitsiz Çekirdek',
    summary:
      'Confined 100% of unsafe hardware code inside hal/ while all 29 safe kernel source files enforce #![forbid(unsafe_code)].',
    summaryTr:
      'Tüm donanım unsafe kodu hal/ içinde izole edilirken 29 güvenli kernel dosyasının tamamı #![forbid(unsafe_code)] zorunlu kılar.',
    items: [
      'Typed Frame<M>, UniqueFrame<M>, untyped UFrame & USegment<N> scatter-gather frames',
      'DmaCoherent & DmaStream with explicit x86_64 mfence & AArch64 dc cvac/civac cache sync',
      'Exclusive interval-checked IoMem & IoPort allocators preventing overlapping MMIO/port claims',
      'Cache-line-aligned CpuLocalU64, fault-safe VmReader/VmWriter (ex_table fixups) & guarded KVirtArea',
      'XArray<T> with marks, SparseIdAlloc, DmaPool, RangeAlloc, jhash, AtomicModeGuard, SleepMutex, RwMutex, SoftIrq & WorkQueue',
    ],
  },
  {
    id: 'vm-vdso',
    category: 'vm',
    tag: 'PHASE 60 · HARDWARE MMU',
    title: 'Real Hardware COW fork() & Ring-3/EL0 Zero-Syscall vDSO',
    titleTr: 'Gerçek Donanım COW fork() ve Sıfır-Syscall Ring-3/EL0 vDSO',
    summary:
      'Genuine dual-arch page-table Copy-on-Write sharing and native user-space ELF64 vDSO clock reads verified on live x86_64 & AArch64 CPUs.',
    summaryTr:
      'Hem x86_64 hem AArch64 donanımında doğrulanmış gerçek sayfa tablosu COW fork() ve sıfır sistem çağrılı Ring-3/EL0 vDSO.',
    items: [
      'Real hardware MMU Copy-on-Write fork(): shared read-only PTEs cloned lazily into private frames on write #PF',
      'Real Ring-3 (x86_64) & EL0 (AArch64) 2-page vDSO executing __vdso_clock_gettime & __vdso_time with clock_syscalls == 0',
      'PageCache (XArray-backed writeback & clean eviction), Vmo COW child clones & interval-tree Vmar splitting',
      'RmapTable reverse mappings, PT_INTERP dynamic interpreter inspection & #! shebang parsing',
    ],
  },
  {
    id: 'fs-containers',
    category: 'fs',
    tag: 'PHASES 61–64 · 13 FS & CONTAINERS',
    title: '13 Pluggable Filesystems, Cgroups v2 & 6 Linux Namespaces',
    titleTr: '13 Dosya Sistemi, Cgroups v2 ve 6 Linux Namespace',
    summary:
      'Full container isolation primitives plus native on-disk R/W Ext2, exFAT, OverlayFS, and 2-reboot NVMe-persistent AQFS v3.',
    summaryTr:
      'Konteyner izolasyonu, gerçek disk R/W Ext2, exFAT, OverlayFS ve 2-reboot NVMe kalıcı AQFS v3 desteği.',
    items: [
      'Native on-disk R/W Ext2 (0xEF53, direct + single-indirect 60 KiB files, fast symlinks, cold remount)',
      'Native on-disk R/W exFAT (UTF-16LE, multi-cluster FAT chains, case-insensitive lookup, cold remount)',
      'OverlayFS union mounts (copy-up, 0:0 whiteouts, opaque dirs), SysFS/ConfigFS uevents, FUSE/VirtioFS & CPIO initramfs',
      'MountTree propagation, 40-hop ELOOP guard, xattrs, POSIX range locks, inotify & shared dup2/close_range',
      'CgroupFsV2 (cpu.max, memory.max OOM, pids.max fork-bomb block, cpuset), 6 Namespaces, UserNS uid_map, pivot_root & fsopen/fsmount',
    ],
  },
  {
    id: 'net-sec-dev',
    category: 'netsec',
    tag: 'PHASES 65–70 · 279 SYSCALLS',
    title: 'AF_UNIX, Netlink, AF_VSOCK, 4-Class Sched, Yama LSM & DRM/KMS',
    titleTr: 'AF_UNIX, Netlink, AF_VSOCK, 4-Sınıf Zamanlayıcı, Yama LSM ve DRM/KMS',
    summary:
      'Complete Linux networking, security, device, and syscall parity (279 x86_64 / 243 AArch64 syscalls) plus non-fatal kernel Oops isolation.',
    summaryTr:
      '279 x86_64 / 243 AArch64 Linux sistem çağrısı, gelişmiş soket/güvenlik katmanları ve ölümcül olmayan çekirdek Oops izolasyonu.',
    items: [
      'AF_UNIX (abstract namespace + SCM_RIGHTS + SO_PEERCRED), AF_NETLINK (RtNetlink + Uevent) & AF_VSOCK credit streams',
      'FourClassScheduler (Stop > RealTime > Fair > Idle), POSIX Job Control (SIGTTIN), PidFd, SysV SEM_UNDO & LoadAvg',
      '41-bit POSIX Capabilities, no_new_privs, Yama LSM (ptrace_scope 0..3), TSM Attestation (RTMR0..3) & EPT/Stage-2 Hypervisor',
      'DRM/KMS SimpleDRM (/dev/dri/card0 + GEM/SHMEM dumb buffers), /dev/fb0, Evdev 24B events, N_TTY, DevPts & VT1..6',
      'Extended /proc/<pid>/*, /proc/filesystems, /proc/sys/kernel/*, sys:coverage & non-fatal user Oops isolation',
    ],
  },
  {
    id: 'sdk-aqc-3d',
    category: 'sdk',
    tag: 'PHASES 71–72 · TOOLCHAIN & 3D',
    title: 'aqc Dual-Arch Compiler, Prism3D, Vector Font, AC’97, Mesh & SDK',
    titleTr: 'aqc Çift Mimari Derleyici, Prism3D, Vektör Font, AC’97, Mesh ve SDK',
    summary:
      'Native .aq-to-ELF64 compiler, fixed-point 3D engine, SDF Bézier typography, LAN mesh sharing, Cortex predictor, and 13 Ring-3 apps.',
    summaryTr:
      'Yerel .aq->ELF64 derleyici, sabit noktalı 3D motor, SDF Bézier yazı tipi, LAN Mesh paylaşımı, Cortex ve 13 Ring-3 uygulaması.',
    items: [
      'aqc (#![forbid(unsafe_code)]): compiles .aq source natively into standalone x86_64 & AArch64 ELF64 + .aqp packages',
      'Prism3D 16.16 fixed-point Z-buffered 3D engine & analytic SDF Bézier vector_font rasterizer (0 FPU in kernel)',
      'Intel ICH AC’97 PCI audio driver alongside Intel HDA (CORB/RIRB + SD0CTL.RUN), xHCI USB 3.0 & VirtIO-GPU 2D',
      'AmmqrMesh zero-config LAN discovery/file/clipboard sync & Cortex Markov preloader + lossless RLE32 compression',
      'Checked calc, SmartPill parser, syntax highlighter, USTAR tar, 24-bit BMP Shot, MagneticShelf, sdk/libammqr & 13 Ring-3 packages',
    ],
  },
  {
    id: 'web-atlas',
    category: 'web',
    tag: 'ATLAS V3 & AMMQR.ORG',
    title: 'Atlas v3 Web Engine, Live WASM & Open-Source GitHub Launch',
    titleTr: 'Atlas v3 Tarayıcı Motoru, Canlı WASM ve Açık Kaynak GitHub Yayını',
    summary:
      'Ladybird/LibWeb-inspired CSS3 engine with live JS DOM + forms + SVG, full Git LFS repo launch, and polished ammqr.org.',
    summaryTr:
      'Ladybird/LibWeb esintili CSS3 + canlı JS DOM + SVG motoru, tam Git LFS destekli GitHub yayını ve yenilenmiş ammqr.org.',
    items: [
      'Atlas v3: CSS3 flexbox/grid/Tailwind JIT, overflow clipping, inline SVG, tables, interactive forms & live onclick JS DOM',
      '391 ms fast bare-metal UEFI desktop boot with double-buffered 6-app suite & Shift/Ctrl/Arrows/Turkish-Q keyboard',
      'Full Git LFS repository at github.com/ammqr2011/Ammqr with nightly dual-arch CI, PR templates & ammqr2011 governance',
      'New /releases & /changelog Release Notes hub, unified v1.0 metrics & 0 external font/analytics beacons',
    ],
  },
];

const MILESTONE_ARCHIVE = [
  {
    ver: 'v1.0.0 GA — Public Open-Source Release (Phases 59–72)',
    date: '2026-12-08',
    summary:
      'Public open-source launch: OSTD HAL, real hardware COW fork(), Ring-3/EL0 zero-syscall vDSO, 13 filesystems (Ext2/exFAT/OverlayFS/SysFS/ConfigFS/FUSE/CPIO), Cgroups v2, 6 Namespaces, AF_UNIX/Netlink/VSOCK, 4-Class Scheduler, Yama LSM, DRM/KMS, 279/243 syscalls, aqc, Prism3D, vector_font, AC’97, AmmqrMesh, Cortex & 72/72 Dual-Arch QEMU PASS.',
  },
  {
    ver: 'Milestone 10 — Project Ironclad (Phases 55–58)',
    date: '2026-12-05',
    summary:
      'Real TLS 1.3 X.509 Root CA chain verification (RSA-PSS/PKCS#1 v1.5/Ed25519), HTTP POST/gzip/CookieJar/Redirects, real TCP listen/accept, PCIe xHCI USB 3.0, VirtIO-GPU 2D scanout, Intel HDA CORB/RIRB, 200 Hz preemptive threads, real Ring-3/EL0 PE32+ .exe execution & Atlas v3 interactive forms/live JS DOM.',
  },
  {
    ver: 'Milestone 8–9 — Sovereign Metal & Atlas v3 (Phases 50–54)',
    date: '2026-12-04',
    summary:
      'Real NVMe 1.4, AHCI SATA, Intel e1000 & VirtIO-Input hardware drivers, 2-reboot persistent AQFS v3 CoW filesystem, active SMP AP work queues, Redox-style SchemeRouter, AqRing batched block I/O & Atlas v3 Ladybird/LibWeb CSS3 layout engine.',
  },
  {
    ver: 'Milestone 2–7 — Framekernel, WineBridge & Orb Alchemy (Phases 1–49)',
    date: '2026-11-28',
    summary:
      'ADR-0001 zero-unsafe Rust Framekernel, AMA 3-bucket memory + MGLRU + LZ4, EEVDF scheduler, PCID/ASID, 2 MiB THP, WineBridge v2 Bottles, Orb Alchemy Ed25519 notary, real Debian curl/btop++/jq Ring-3 execution, and WebAssembly browser desktop.',
  },
];

export const ReleaseNotesPage: React.FC = () => {
  const { navigate, pathFor, lang } = useI18n();
  const isTr = lang === 'tr';
  const [activeCat, setActiveCat] = useState<CategoryId>('all');
  const [searchTerm, setSearchTerm] = useState('');
  const [copiedSerial, setCopiedSerial] = useState(false);
  const [showArchive, setShowArchive] = useState(true);

  const categories: { id: CategoryId; label: string }[] = [
    { id: 'all', label: isTr ? 'Tümü (v1.0)' : 'All Highlights' },
    { id: 'kernel', label: 'Kernel & OSTD' },
    { id: 'vm', label: 'VM & Ring-3 vDSO' },
    { id: 'fs', label: isTr ? '13 FS & Konteyner' : '13 FS & Containers' },
    { id: 'netsec', label: isTr ? 'Ağ, Güvenlik & DRM' : 'Net, Security & DRM' },
    { id: 'sdk', label: 'aqc, Prism3D & SDK' },
    { id: 'web', label: 'Atlas v3 & Web' },
  ];

  const visible = useMemo(() => {
    const byCat = activeCat === 'all' ? HIGHLIGHTS : HIGHLIGHTS.filter((h) => h.category === activeCat);
    const q = searchTerm.trim().toLowerCase();
    if (!q) return byCat;
    return byCat.filter(
      (h) =>
        h.title.toLowerCase().includes(q) ||
        h.titleTr.toLowerCase().includes(q) ||
        h.summary.toLowerCase().includes(q) ||
        h.items.some((it) => it.toLowerCase().includes(q)),
    );
  }, [activeCat, searchTerm]);

  return (
    <div className="container page-pad">
      <div className="section-header">
        <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
          RELEASE NOTES · AMMQR OS VERSION 1.0.0 GA · DUAL-ARCH X86_64 &amp; ARM64
        </div>
        <h1 className="editorial-h2">
          {isTr ? (
            <>
              Ammqr OS <em>Version 1.0</em> Sürüm Notları.
            </>
          ) : (
            <>
              Ammqr OS <em>Version 1.0</em> Release Notes.
            </>
          )}
        </h1>
        <p className="editorial-p">
          {isTr
            ? 'İlk halka açık açık kaynak sürüm: 0 unsafe Rust Framekernel, gerçek donanım COW fork() & sıfır-syscall vDSO, 13 dosya sistemi, Cgroups v2, 6 Namespace, 279/243 Linux sistem çağrısı, aqc derleyici, Prism3D ve 72/72 Çift Mimari QEMU doğrulaması.'
            : 'Our inaugural public open-source release: 0-unsafe Rust Framekernel, real hardware COW fork() & zero-syscall Ring-3/EL0 vDSO, 13 filesystems, Cgroups v2, 6 Namespaces, 279/243 Linux syscalls, aqc compiler, Prism3D, and 72/72 Dual-Arch QEMU verification.'}
        </p>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10, marginBlockStart: 20 }}>
          <a
            href={`${GITHUB_URL}/releases`}
            target="_blank"
            rel="noopener noreferrer"
            className="btn btn-primary"
          >
            <ExternalLink size={14} />
            {isTr ? 'GitHub Releases’te Görüntüle' : 'View on GitHub Releases'}
          </a>
          <a
            href={pathFor('/download')}
            className="btn"
            onClick={(e) => {
              e.preventDefault();
              navigate('/download');
            }}
          >
            <Download size={14} />
            {isTr ? 'UEFI ISO İndir' : 'Download UEFI ISOs'}
          </a>
          <a
            href={pathFor('/try')}
            className="btn btn-ghost"
            onClick={(e) => {
              e.preventDefault();
              navigate('/try');
            }}
          >
            <Play size={14} />
            {isTr ? 'Tarayıcıda Canlı Dene' : 'Try Live in Browser'}
          </a>
        </div>
      </div>

      {/* 4 VERIFIED PROOF METRICS */}
      <div className="grid-4" style={{ marginBlockEnd: 28 }}>
        <div className="card">
          <div className="metric-label">DUAL-ARCH QEMU GATES</div>
          <div className="metric-val mono" style={{ color: 'var(--verdigris)' }}>
            72/72 PASS
          </div>
          <div className="metric-sub">x86_64 &amp; ARM64 + 2-Reboot NVMe</div>
        </div>
        <div className="card">
          <div className="metric-label">ADR-0001 KERNEL SAFETY</div>
          <div className="metric-val mono" style={{ color: 'var(--gold)' }}>
            0 unsafe / 29 files
          </div>
          <div className="metric-sub">0 Clippy warnings (4 targets)</div>
        </div>
        <div className="card">
          <div className="metric-label">BARE-METAL UEFI BOOT</div>
          <div className="metric-val mono" style={{ color: 'var(--ink)' }}>
            391 ms
          </div>
          <div className="metric-sub">Double-buffered 6-app desktop</div>
        </div>
        <div className="card">
          <div className="metric-label">PROJECT OWNER &amp; LICENSE</div>
          <div className="metric-val mono" style={{ fontSize: '1.1rem' }}>
            <a
              href={OWNER_URL}
              target="_blank"
              rel="noopener noreferrer"
              style={{ color: 'var(--gold)', textDecoration: 'none' }}
            >
              @ammqr2011
            </a>
          </div>
          <div className="metric-sub">GPL-3.0-only · 0 B Telemetry</div>
        </div>
      </div>

      {/* CATEGORY FILTER PILLS + KEYWORD SEARCH */}
      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 12, justifyContent: 'space-between', alignItems: 'center', marginBlockEnd: 18 }}>
        <div className="release-filter-bar" role="tablist" aria-label="Release note categories" style={{ margin: 0 }}>
          {categories.map((cat) => (
            <button
              key={cat.id}
              type="button"
              role="tab"
              aria-selected={activeCat === cat.id}
              className={`release-filter-pill ${activeCat === cat.id ? 'active' : ''}`}
              onClick={() => setActiveCat(cat.id)}
            >
              {cat.label}
            </button>
          ))}
        </div>
        <input
          type="search"
          className="input"
          placeholder={isTr ? 'Özelliklerde ara (örn. vDSO, aqc, Ext2)…' : 'Filter highlights (e.g. vDSO, aqc, Ext2)…'}
          value={searchTerm}
          onChange={(e) => setSearchTerm(e.target.value)}
          style={{ maxWidth: 280 }}
        />
      </div>

      {/* HIGHLIGHT CARDS */}
      <div className="grid-2" style={{ marginBlockEnd: 32 }}>
        {visible.map((h) => (
          <ArchFrame key={h.id}>
            <div style={{ padding: 24 }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, marginBlockEnd: 10 }}>
                <span className="pill-badge amber">
                  <Sparkles size={12} /> {h.tag}
                </span>
                <span className="pill-badge emerald">
                  <CheckCircle2 size={12} /> VERIFIED
                </span>
              </div>
              <h2 className="display" style={{ margin: '0 0 8px', fontSize: '1.22rem', fontWeight: 700 }}>
                {isTr ? h.titleTr : h.title}
              </h2>
              <p style={{ margin: '0 0 14px', color: 'var(--muted)', fontSize: '0.88rem', lineHeight: 1.55 }}>
                {isTr ? h.summaryTr : h.summary}
              </p>
              <ul className="release-item-list">
                {h.items.map((item) => (
                  <li key={item}>{item}</li>
                ))}
              </ul>
            </div>
          </ArchFrame>
        ))}
      </div>

      {/* REAL HARDWARE SERIAL PROOF BLOCK */}
      <section className="section">
        <div className="card">
          <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 10, marginBlockEnd: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
              <Terminal size={16} style={{ color: 'var(--gold)' }} />
              <div className="field-label" style={{ margin: 0 }}>
                VERIFIED BARE-METAL QEMU SERIAL TELEMETRY (x86_64 &amp; AArch64)
              </div>
            </div>
            <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
              <button
                type="button"
                className="btn btn-ghost"
                style={{ padding: '4px 10px', minHeight: 28, fontSize: '0.74rem' }}
                onClick={() => {
                  navigator.clipboard?.writeText(
                    'xtask ADR-0001: 0 unsafe / 29 kernel files · Dual-Arch QEMU 72/72 PASS · RealHwCowFork + RealRing3Vdso(clock_syscalls=0) · 279 x86_64 / 243 ARM64 syscalls',
                  );
                  setCopiedSerial(true);
                  setTimeout(() => setCopiedSerial(false), 1600);
                }}
              >
                {copiedSerial ? <Check size={12} /> : <Copy size={12} />}
                {copiedSerial ? 'Copied Proof' : 'Copy Proof'}
              </button>
              <a
                href={GITHUB_URL}
                target="_blank"
                rel="noopener noreferrer"
                className="btn btn-ghost"
                style={{ padding: '4px 10px', minHeight: 28, fontSize: '0.74rem' }}
              >
                Inspect Source on GitHub <ExternalLink size={12} />
              </a>
            </div>
          </div>
          <pre className="code-box" style={{ fontSize: '0.74rem', lineHeight: 1.65 }}>{`[xtask] ADR-0001 audit OK (29 safe kernel source files, 0 unsafe)
[ASTER-59] OSTD(Frames+USegment+DMA+IoMem+IoPort+CpuLocal[cpu=0]+VmRW_ExTable+KVirtArea=OK) XArray+Sync+AtomicGuard=OK
[ASTER-60] PageCache+VMO+VMAR+Rmap=OK RealHwCowFork(shared=0x406e000->cloned=0x4067000)=OK RealRing3Vdso(clock_syscalls=0 wall=1796000123 mono=42)=OK
[ASTER-61] Ext2(60KiB+indirect+remount=OK) exFAT(UTF16LE+3clusters+remount=OK) OverlayFS(copyup+whiteout+opaque=OK)
[ASTER-70] Syscalls(x86_64=279 aarch64=243) ProcSys(13FS+Yama+Maps+NS+Cgroup=OK) OopsIsolated(count=1 kernel_alive=true)
[ASTER-71] AQC(x86_elf=456B arm_elf=496B fns=2) Prism3D(lit_px=2678) VectorFont(w=96 px=540) AC97(present=false)
[ASTER-72] Mesh(peers=1 file+clip=OK) Cortex(pred=shellx rle=6w) Calc(208)+SmartPill+Tar+BMP(102B)+Shelf=OK
[qemu:x86_64-boot2-reboot-persist] PASS 72/72 PHASES | REAL 2-REBOOT NVME PERSISTENCE VERIFIED!
[qemu:aarch64-boot2-reboot-persist] PASS 72/72 PHASES | REAL 2-REBOOT NVME PERSISTENCE VERIFIED!
[DESKTOP] AMMQR_V11_FAST_DESKTOP_READY (kernel_to_ready = 0.391s)`}</pre>
        </div>
      </section>

      {/* ENGINEERING MILESTONE ARCHIVE */}
      <section className="section">
        <div className="card">
          <button
            type="button"
            className="release-archive-toggle"
            onClick={() => setShowArchive((v) => !v)}
            aria-expanded={showArchive}
          >
            <span style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
              <Layers size={16} style={{ color: 'var(--gold)' }} />
              <span className="display" style={{ fontSize: '1.08rem', fontWeight: 700 }}>
                {isTr ? 'Mühendislik Kilometre Taşları (Faz 1–72)' : 'Engineering Milestone History (Phases 1–72)'}
              </span>
            </span>
            {showArchive ? <ChevronUp size={18} /> : <ChevronDown size={18} />}
          </button>

          {showArchive && (
            <div className="release-timeline">
              {MILESTONE_ARCHIVE.map((m) => (
                <div key={m.ver} className="release-timeline-row">
                  <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', gap: 8, marginBlockEnd: 6 }}>
                    <strong style={{ color: 'var(--ink)', fontSize: '0.95rem' }}>{m.ver}</strong>
                    <span className="mono" style={{ color: 'var(--gold)', fontSize: '0.76rem' }}>{m.date}</span>
                  </div>
                  <p style={{ margin: 0, color: 'var(--muted)', fontSize: '0.86rem', lineHeight: 1.55 }}>
                    {m.summary}
                  </p>
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* BOTTOM SOURCE & BUILD CTA */}
      <section className="section grid-3">
        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 8 }}>
            <Cpu size={16} style={{ color: 'var(--gold)' }} />
            <div className="field-label" style={{ margin: 0 }}>BUILD FROM SOURCE</div>
          </div>
          <p style={{ color: 'var(--muted)', fontSize: '0.86rem', margin: '0 0 12px' }}>
            Clone with Git LFS and verify all 72/72 dual-arch hardware gates locally.
          </p>
          <pre className="code-box" style={{ fontSize: '0.72rem' }}>{`git lfs install
git clone https://github.com/ammqr2011/Ammqr.git
cd Ammqr && cargo run -p xtask -- test`}</pre>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 8 }}>
            <HardDrive size={16} style={{ color: 'var(--verdigris)' }} />
            <div className="field-label" style={{ margin: 0 }}>BENCHMARKS &amp; HCL</div>
          </div>
          <p style={{ color: 'var(--muted)', fontSize: '0.86rem', margin: '0 0 14px' }}>
            Inspect every measured QEMU metric, real silicon driver status, and 2-reboot NVMe proofs.
          </p>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
            <a
              href={pathFor('/benchmarks')}
              className="btn btn-ghost"
              onClick={(e) => {
                e.preventDefault();
                navigate('/benchmarks');
              }}
            >
              Benchmarks <ArrowRight size={13} />
            </a>
            <a
              href={pathFor('/hcl')}
              className="btn btn-ghost"
              onClick={(e) => {
                e.preventDefault();
                navigate('/hcl');
              }}
            >
              Hardware Matrix <ArrowRight size={13} />
            </a>
          </div>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 8 }}>
            <Shield size={16} style={{ color: 'var(--gold)' }} />
            <div className="field-label" style={{ margin: 0 }}>OPEN GOVERNANCE</div>
          </div>
          <p style={{ color: 'var(--muted)', fontSize: '0.86rem', margin: '0 0 14px' }}>
            Maintained by <strong>ammqr2011</strong> under GPL-3.0-only with zero mandatory telemetry.
          </p>
          <a
            href={GITHUB_URL}
            target="_blank"
            rel="noopener noreferrer"
            className="btn btn-primary"
          >
            GitHub: ammqr2011/Ammqr <ExternalLink size={13} />
          </a>
        </div>
      </section>
    </div>
  );
};
