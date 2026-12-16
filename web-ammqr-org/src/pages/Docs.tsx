import React, { useEffect, useMemo, useState } from 'react';
import { Check, Copy, ExternalLink, Globe, Search, Sparkles, X } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface DocSection {
  id: string;
  heading: string;
  body: string;
  code?: string;
}

interface DocBook {
  numeral: string;
  id: string;
  title: string;
  subtitle: string;
  sections: DocSection[];
}

const BOOKS: DocBook[] = [
  {
    numeral: 'BOOK I',
    id: 'quickstart',
    title: 'Quickstart & Dual-Arch ISO',
    subtitle: 'Booting verified x86_64 & ARM64 UEFI images on QEMU or bare metal.',
    sections: [
      {
        id: 'acquire-verify',
        heading: '1.1 Acquire & Verify Cryptographic Integrity',
        body: 'Every official Ammqr OS 1.0 release image is built deterministically (SOURCE_DATE_EPOCH) as a pure-Rust UEFI El Torito ISO and verified across 72 dual-architecture QEMU gates (including 2-reboot NVMe persistence) before publishing. Always confirm both SHA256SUMS.txt and the detached Ed25519 .sig before flashing.',
        code: `# Download checksums + Ed25519 detached signature and verify
curl -fsSLO https://ammqr.org/downloads/SHA256SUMS.txt
curl -fsSLO https://ammqr.org/downloads/releases/ammqr-v1-x86_64.iso.sig
sha256sum -c SHA256SUMS.txt

# Write Hybrid MBR/GPT + UEFI ISO directly to USB flash media (Linux / macOS)
sudo dd if=ammqr-v1-x86_64.iso of=/dev/sdX bs=4M status=progress conv=fsync`,
      },
      {
        id: 'qemu-boot',
        heading: '1.2 Booting in QEMU (x86_64 & AArch64)',
        body: 'Ammqr ships native hardware abstraction layers for both Intel/AMD x86_64 (Q35 + OVMF) and Apple/ARM AArch64 (virt + EDK2) with NVMe 1.4, AHCI SATA, VirtIO 1.0 DMA storage, VirtIO-Net & Intel e1000 networking, Intel HDA + AC’97 audio, xHCI USB 3.0, and double-buffered PMM-backed UEFI GOP (non-destructive live RAM-disk safety on host disks).',
        code: `# x86_64 Hybrid UEFI boot (2 vCPU, 512 MiB RAM, VirtIO-Net + GOP)
qemu-system-x86_64 -M q35 -m 512M -smp 2 \\
  -drive if=pflash,format=raw,readonly=on,file=OVMF_CODE.fd \\
  -cdrom ammqr-v1-x86_64.iso -serial stdio

# ARM64 (AArch64) Hybrid UEFI boot
qemu-system-aarch64 -M virt -cpu cortex-a72 -m 512M -smp 2 \\
  -bios QEMU_EFI.fd -device ramfb -device virtio-scsi-pci,id=s0 \\
  -device virtio-keyboard-pci -device virtio-tablet-pci \\
  -drive if=none,id=cd0,media=cdrom,readonly=on,file=ammqr-v1-arm64.iso \\
  -device scsi-cd,bus=s0.0,drive=cd0 -serial stdio`,
      },
      {
        id: 'build-source',
        heading: '1.3 Cloning with Git LFS & Auditing From Source',
        body: 'The official open-source repository (maintained by ammqr2011 at github.com/ammqr2011/Ammqr) tracks binary media and WebAssembly assets via Git LFS. The workspace orchestrator (xtask) enforces ADR-0001 zero-unsafe auditing across all 29 kernel source files, runs 144+ automated host tests, runs clippy with -D warnings across all 4 targets, and verifies all 72/72 dual-arch QEMU gates.',
        code: `# Clone Ammqr OS 1.0 with Git LFS assets
git lfs install
git clone https://github.com/ammqr2011/Ammqr.git
cd Ammqr

# Full audit + 144+ unit tests + clippy + dual-arch 72/72 QEMU gates
cargo run -p xtask -- test

# Build & QEMU-boot-verify both UEFI release ISOs + signed .aqp v2 packages
SOURCE_DATE_EPOCH=1764460800 cargo run -p xtask -- release`,
      },
    ],
  },
  {
    numeral: 'BOOK II',
    id: 'framekernel',
    title: 'Hybrid Framekernel & Syscalls',
    subtitle: 'ADR-0001 zero-unsafe kernel core, EEVDF virtual deadlines, virtual memory map & frozen ABI v1.',
    sections: [
      {
        id: 'adr-0001',
        heading: '2.1 OSTD Mechanism in HAL, Zero Unsafe in Kernel',
        body: 'Every MMU page-table walk, MSR write, APIC/GIC/MSI-X register access, SMEP/SMAP/PAN enforcement, Ring-3/EL0 iretq/eret trampoline, typed Frame<M>/USegment, DmaCoherent/DmaStream, and exclusive IoMem/IoPort allocator lives strictly inside hal/ behind audited SAFETY invariants. All 29 source files in kernel/src/ enforce #![forbid(unsafe_code)].',
        code: `// kernel/src/main.rs — enforced across all 29 kernel source files
#![no_std]
#![forbid(unsafe_code)]

// Hardware register boundaries are strictly mediated by ammqr_hal (OSTD):
// x86_64  -> SYSCALL/SYSRET MSRs, LAPIC + I/O APIC + MSI-X, 4-level COW + SMEP/SMAP
// AArch64 -> SVC #0 VBAR_EL1 (EC=0x15), GICv2 + Virtual Timer PPI 27 + PXN/PAN`,
      },
      {
        id: 'eevdf-sched',
        heading: '2.2 EEVDF Virtual-Deadline Scheduler & Memory Map',
        body: 'Ammqr schedules SMP cores with EEVDF weighted across six QoS tiers (Realtime, GameMode, Interactive, Normal, Background, Idle) plus Priority Inheritance. Virtual address space separates userland lazy VMAs (supporting 16 GiB PROT_NONE reservations at 0 KiB RAM) cleanly from the higher-half kernel.',
        code: `VIRTUAL ADDRESS MAP (x86_64 4-level & AArch64 TTBR0/TTBR1)
--------------------------------------------------------------------------
0x0000_0000_0040_0000 .. 0x0000_0000_7FFF_FFFF  User ELF64 / PE32+ Image
0x0000_0001_0000_0000 .. 0x0000_7EFE_FFFF_FFFF  Lazy Demand-Paged VMAs (PROT_NONE=0 KiB)
0x0000_7EFF_0000_0000 .. 0x0000_7EFF_FFFF_FFFF  User Stack + Signal AltStack + vDSO
0xFFFF_8000_0000_0000 .. 0xFFFF_8FFF_FFFF_FFFF  HHDM Direct Physical Map (NX)
0xFFFF_FFFF_8000_0000 .. 0xFFFF_FFFF_FFFF_FFFF  KASLR Framekernel Image (W^X)`,
      },
      {
        id: 'syscall-abi',
        heading: '2.3 Frozen ABI v1, Real COW fork(), Zero-Syscall vDSO & 279 Linux Syscalls',
        body: 'Native ABI v1 (`ABI_VERSION = 1` in libs/ammqr-abi/src/lib.rs) uses unforgeable 32-bit generation-tagged capability HandleIds whose Rights can only attenuate. Linuxulator dispatches 279 x86_64 and 243 AArch64 Linux syscalls alongside real hardware MMU COW fork() and zero-syscall Ring-3/EL0 vDSO (__vdso_clock_gettime & __vdso_time).',
        code: `NATIVE ABI v1 (libs/ammqr-abi)          LINUXULATOR (279 x86_64 / 243 AArch64)
-------------------------------------   ------------------------------------------
0x01 sys_write(h, buf, len)             Real hardware MMU COW fork() + vDSO (0 syscalls)
0x02 sys_read(h, buf, len)              mmap / mprotect / memfd_create / MAP_SHARED
0x08 sys_ipc_send(ch, msg, cap)         AF_UNIX (SCM_RIGHTS) / AF_NETLINK / AF_VSOCK
0x10 sys_vm_map(va, len, wx, flags)     Cgroups v2 (cpu/memory/pids/cpuset) + 6 NS
0x14 sys_handle_attenuate(h, mask)      epoll_create1 / pidfd_open / io_uring (AqRing)
0x20 sys_aqfs_snapshot(label, len)      pivot_root / fsopen / fsmount / Yama LSM
Rights: READ|WRITE|EXEC|MAP|DUP|XFER    13 FS: AQFS3/Ext2/exFAT/OverlayFS/SysFS/FUSE`,
      },
    ],
  },
  {
    numeral: 'BOOK III',
    id: 'aqfs-ama',
    title: 'AQFS Copy-on-Write & AMA',
    subtitle: '3-bucket memory governance, 64-bit adaptive LZ4, and instant system undo.',
    sections: [
      {
        id: 'ama-buckets',
        heading: '3.1 Adaptive Memory Architecture (AMA)',
        body: 'Memory is accounted into three explicit buckets: Essential (4 MiB boot kernel, <= 96 MiB full desktop), Reclaimable (4-generation MGLRU file cache), and Temporary. Cold anonymous pages compress in microseconds via our 11-bit, 64-bit word-accelerated adaptive LZ4 engine (4096 B -> 49 B).',
        code: `# Inspect live 3-bucket memory & Hybrid PSI directly in Terminal
root@ammqr:~$ ama
Essential 42 MiB | Reclaimable 18 MiB | LZ4 83.6x | PSI: NORMAL | 0 B Telemetry`,
      },
      {
        id: 'aqfs-cow',
        heading: '3.2 AQFS v2 On-Disk Specification, Ping-Pong Superblocks & fsck.aqfs',
        body: 'AQFS v2 writes every mutation out-of-place into 4 KiB blocks protected by CRC32C/BLAKE3 checksums and dual ping-pong superblocks (LBA 1 & LBA 2) so sudden power loss never corrupts the root tree. Offline fsck.aqfs repairs partial transactions cleanly.',
        code: `AQFS v2 ON-DISK SUPERBLOCK LAYOUT (4096 bytes @ LBA 1 & LBA 2)
--------------------------------------------------------------------------
0x00..0x08  magic         "AQFS2000" (8 B)
0x08..0x10  generation    Monotonic u64 commit epoch (higher valid wins)
0x10..0x18  root_btree    Logical block of immutable CoW metadata root
0x18..0x20  block_count   Total 4 KiB blocks + TRIM free-extent bitmap LBA
0x20..0x24  comp_policy   0=Off | 1=LZ4-Fast | 2=Zstd-Dense (per-dir)
0x24..0x28  crc32c        Hardware Castagnoli CRC32C of bytes [0x00..0x24]

# Create, inspect, repair, and roll back instant CoW epochs
root@ammqr:~$ aqfs snapshot pre-upgrade
root@ammqr:~$ fsck.aqfs --verify /dev/nvme0n1p2
root@ammqr:~$ aqfs undo 15`,
      },
      {
        id: 'shadow-vault',
        heading: '3.3 Encrypted Local Auth & /etc/shadow.aq',
        body: 'Local credentials never leave your machine. Passwords and PINs are derived with RFC 8018 PBKDF2-HMAC-SHA256 + 128-bit CSPRNG salts, compared in constant time, sealed in SHA-256-CTR + HMAC-SHA256 Encrypt-then-MAC vaults, and scrubbed from RAM immediately after derivation.',
        code: `// Constant-time verification + compiler-fenced RAM zeroization
let derived = pbkdf2_hmac_sha256(secret.as_bytes(), &record.salt, ITERATIONS);
let valid = ct_eq_32(&derived, &record.hash);
zeroize_bytes(&mut derived);`,
      },
    ],
  },
  {
    numeral: 'BOOK IV',
    id: 'sdk-aqp',
    title: 'libammqr, devup & aqc SDK',
    subtitle: '5-minute native package authoring, 16 coding toolchains & universal auto-conversion.',
    sections: [
      {
        id: 'devup-langs',
        heading: '4.1 16 Coding Toolchains in One Command',
        body: 'Install isolated, zero-boot-overhead developer toolchains for Rust, C/C++, Zig, Go, Python, Node, Bun, Java, Kotlin, .NET, Ruby, PHP, Swift, Lua, Elixir, and Git into clean AQFS prefixes.',
        code: `root@ammqr:~$ devup install rust
[DEVUP] rust-1.88.aqp -> /opt/toolchains/rust (SHA256 + Ed25519 OK)

root@ammqr:~$ devup install python node zig go`,
      },
      {
        id: 'universal-convert',
        heading: '4.2 Universal Package Auto-Converter (.aqp v2)',
        body: 'Run familiar dnf, apt, pacman, brew, or winget commands — or drop any .deb, .rpm, .AppImage, .exe, or .msi binary. Ammqr inspects magic headers, blocks untrusted Ring-0 .sys drivers at Aegis, wraps safe payloads into .aqp v2, and records transparent upstream provenance.',
        code: `# Transparent conversion into capability-sandboxed .aqp v2
root@ammqr:~$ dnf install ripgrep
[AQP2] DNF/RPM 'ripgrep' -> ripgrep.aqp (linuxd bridge, SHA256=OK)

root@ammqr:~$ winget install notepad++
[AQP2] WINGET/EXE 'notepad++' -> notepad++.aqp (amwin PE32+ prefix, Ring-0 blocked)`,
      },
      {
        id: 'five-min-sdk',
        heading: '4.3 Build & Sign a Native .aqp v2 App in 5 Minutes',
        body: 'Target frozen Ammqr ABI v1 with standard Rust or C, declare minimal capability permissions in manifest.json, sign with your Ed25519 key, and publish to The Agora.',
        code: `# 1. Scaffold an ABI v1 app
aqc init hello-sovereign --lang rust

# 2. Build static ELF64 + pack signed .aqp v2 archive
aqc build --release --sign ~/.ammqr/dev-ed25519.key

# 3. Publish directly to Ammqr Store (ammqr.org/store)
aqc publish dist/hello-sovereign-1.0.0-universal.aqp`,
      },
      {
        id: 'linux-amwin-deep',
        heading: '4.4 Deep Linux (linuxd) & Windows .exe (amwin) Runtimes',
        body: 'Both compatibility runtimes consume 0 bytes at boot and spawn strictly on demand. linuxd loads PIE ELF64 images with PT_INTERP/PT_TLS/auxv and dispatches 48 dual-arch Linux syscalls + Wayland. amwin loads PE32+ executables with ASLR .reloc DIR64 rebasing, Win32 IAT binding, TEB/PEB, HKLM/HKCU Registry, sandboxed C:\\ paths, and DX11/12->Vulkan SPIR-V caching while rejecting Ring-0 .sys drivers.',
        code: `# Execute a Linux ELF64 binary via linuxd (48 POSIX syscalls + Wayland)
root@ammqr:~$ linux /usr/bin/ripgrep.elf
[ELF64] PIE · interp=/lib64/ld-linux-x86-64.so.2 · PT_TLS=64B · NX-Stack
[LINUXD] syscalls=9 threads=2 futex_woke=1 wl_commits=1

# Execute a Windows PE32+ .exe via amwin (ASLR .reloc + IAT + DXVK)
root@ammqr:~$ amwin run cyber.exe
[PE32+] 4 sections (W^X) · ASLR .reloc=1 · IAT=4 (Ring-0 blocked)
[AMWIN] DX11->Vulkan · SPIR-V cache hit · Win11 Reg=26100 · GameMode`,
      },
      {
        id: 'orb-alchemy',
        heading: '4.5 Orb Alchemy (APT / DNF → .aqp) & Zero-Trust Cloud Cache',
        body: 'Orb Alchemy parses official Debian (.deb ar+tar) and Fedora (.rpm header+cpio) archives natively in pure Rust with zero external apt/dnf tools. Shared runtime libraries (glibc 2.41, libstdc++6, libgcc_s) are deduplicated into read-only AQFS CoW layers (/sys/layers/gnu-cxx-base, 0 B boot RAM). Open-source packages are notarized directly from official upstream mirrors by ammqr.org with SHA-256 & Ed25519 signing, while unmodified Debian jq, ripgrep, and btop++ v1.3.2 execute natively in Ring-3/EL0 with live /proc, 24-bit TrueColor VT100, Unicode Braille, SGR Mouse, and Wayland-to-Prism surfaces.',
        code: `# Instant 0.3s Ed25519-verified install from Alchemy Cloud Cache
root@ammqr:~$ orb install btop && btop

# Or convert directly from official Debian (APT) / Fedora (DNF) mirrors
root@ammqr:~$ orb bridge apt ripgrep
root@ammqr:~$ orb bridge dnf neovim
root@ammqr:~$ orb alchemy ./btop_1.3.2_amd64.deb --out ./btop.aqp`,
      },
      {
        id: 'sovereign-live-net',
        heading: '4.6 Sovereign Live Internet, Pure-Rust TLS 1.3 & Bare-Metal Debian curl',
        body: 'Ammqr OS 1.0 includes a zero-unsafe, zero-dependency RFC 8446 TLS 1.3 (X25519 + HKDF-SHA256 + ChaCha20-Poly1305 + X.509 RSA-PSS/PKCS#1 v1.5/Ed25519/ECDSA P-256 chain verification) & RFC 8032 Ed25519 engine inside kernel/src/net (29 safe kernel files, 0 unsafe). Paired with VirtIO-Net/e1000 DMA rings and full AF_INET/AF_UNIX/Netlink/VSOCK sockets, unmodified Debian curl executes live HTTPS natively on x86_64 & ARM64.',
        code: `# Live kernel TLS 1.3 + Ed25519 OTA & Orb .aqp verification
root@ammqr:~$ ota check --ed25519
[OTA HTTPS] GET https://ammqr.org/api/v1/ota/manifest -> Ammqr OS v1.0.0 (sec_ver=25)
[ED25519]   RFC 8032 Pinned Root Key VERIFIED · Anti-Rollback=PASS

# Real unmodified Debian curl over POSIX AF_INET sockets
root@ammqr:~$ curl -4 -sS --http1.1 https://ammqr.org/api/v1/health
{"ok":true,"service":"ammqr.org","version":"1.0.0","edition":"GA","telemetry_bytes":0}`,
      },
      {
        id: 'winebridge-v2',
        heading: '4.7 WineBridge v2 Bottles (PE32 WoW64, PE32+ & .msi)',
        body: 'WineBridge v2 isolates Windows software into clean AQFS Bottles with per-bottle Windows 11/10/7 version targeting, DXVK/VKD3D translation, real PE .rsrc RT_ICON extraction, OLE2 .msi installer parsing, and zero-leftover AQFS snapshot uninstall.',
        code: `# Launch WineBridge v2 Bottles Studio or run any PE32 / PE32+ / .msi
ammar@ammqr ~ > bottles
ammar@ammqr ~ > wine NotepadPlusPlus-Setup.exe`,
      },
      {
        id: 'atlas-v2-web',
        heading: '4.8 Atlas v3 Browser Engine (CSS3 + SVG + Forms + Live JS DOM)',
        body: 'Atlas v3 pairs Ladybird/LibWeb-inspired CSS3 layout (Flexbox, Grid, Tailwind JIT, overflow clipping, inline SVG, tables, interactive forms, and live onclick JS DOM) with Safari-grade privacy (EasyList, HSTS, CHIPS cookies, VaultPass) and Edge productivity (Vertical Tabs, Split View, 5-tab DevTools).',
        code: `# Evaluate JavaScript directly inside Terminal or Atlas DevTools Console
ammar@ammqr ~ > js let x = 21; x * 2
[AtlasJsV2] => 42`,
      },
    ],
  },
  {
    numeral: 'BOOK V',
    id: 'aqc-prism-sdk',
    title: 'aqc Compiler, Prism3D & SDK',
    subtitle: 'Native .aq->ELF64 compilation, fixed-point 3D, SDF typography & libammqr.',
    sections: [
      {
        id: 'aqc-compiler',
        heading: '5.1 Native Dual-Arch aqc Language & ELF64 Compiler',
        body: 'aqc is a #![forbid(unsafe_code)] native compiler built directly into Ammqr OS that compiles .aq source files into standalone static x86_64 and AArch64 ELF64 binaries plus .aqp packages. Version 1.0 supports scoped locals, bitwise/shift operators (& | ^ ~ << >>), short-circuit logic (&& ||), for/while/break/continue loops, compound assignments (+= -=), fixed stack arrays, and safe i64::MIN division guards.',
        code: `// Compile & inspect natively inside bare-metal aqsh or Live OS ShellX
fn main() {
    let arr[4];
    let sum = 0;
    for (let i = 0; i < 4; i += 1) {
        arr[i] = (i + 1) << 2;
        sum += arr[i];
    }
    println(sum);
    return 0;
}`,
      },
      {
        id: 'prism3d-vector-font',
        heading: '5.2 Prism3D Fixed-Point Engine & SDF Vector Font',
        body: 'Prism3D renders Z-buffered, perspective-correct (1/z reciprocal depth), Sutherland-Hodgman near-plane clipped 3D scenes in 16.16 fixed-point integer math with zero FPU dependency inside the kernel. Paired with analytic quadratic Bézier SDF typography (vector_font) supporting full Latin & Turkish Unicode glyphs (ğüşıöçĞÜŞİÖÇ€°).',
      },
      {
        id: 'libammqr-sdk',
        heading: '5.3 Ring-3 Rust SDK (sdk/libammqr) & orb-alchemy CLI',
        body: 'sdk/libammqr provides a standalone no_std Rust crate for Ring-3 applications with write_all() file I/O, overflow-checked heap allocation, and UTF-8-aware Prism GUI primitives. Use orb-alchemy inspect/verify/extract on the host to audit .aqp v2 packages.',
        code: `# Inspect, verify SHA-256 and extract any .aqp v2 package on the host
cargo run -p orb-alchemy -- inspect ./demo.aqp
cargo run -p orb-alchemy -- verify  ./demo.aqp --sha256 <hex>
cargo run -p orb-alchemy -- extract ./demo.aqp --out ./unpacked`,
      },
    ],
  },
];

export const DocsPage: React.FC = () => {
  const { navigate, pathFor, t } = useI18n();
  const [activeBookIdx, setActiveBookIdx] = useState(0);
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [searchOpen, setSearchOpen] = useState(false);
  const [query, setQuery] = useState('');

  // Sync URL hash (`#section-id` or `#book-id`) to active Book on load & hashchange
  useEffect(() => {
    const syncFromHash = () => {
      const h = window.location.hash.replace(/^#/, '').trim();
      if (!h) return;
      const bi = BOOKS.findIndex((b) => b.id === h || b.sections.some((s) => s.id === h));
      if (bi >= 0) {
        setActiveBookIdx(bi);
        setTimeout(() => {
          document.getElementById(h)?.scrollIntoView({ behavior: 'smooth', block: 'start' });
        }, 40);
      }
    };
    syncFromHash();
    window.addEventListener('hashchange', syncFromHash);
    return () => window.removeEventListener('hashchange', syncFromHash);
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setSearchOpen((v) => !v);
      } else if (e.key === 'Escape') {
        setSearchOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const searchHits = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return [];
    const hits: { bookIdx: number; bookNum: string; sec: DocSection }[] = [];
    BOOKS.forEach((b, bi) => {
      b.sections.forEach((s) => {
        if (
          s.heading.toLowerCase().includes(q) ||
          s.body.toLowerCase().includes(q) ||
          (s.code && s.code.toLowerCase().includes(q))
        ) {
          hits.push({ bookIdx: bi, bookNum: b.numeral, sec: s });
        }
      });
    });
    return hits;
  }, [query]);

  const book = BOOKS[activeBookIdx];

  const copyCode = (id: string, code: string) => {
    navigator.clipboard?.writeText(code);
    setCopiedId(id);
    setTimeout(() => setCopiedId(null), 1600);
  };

  return (
    <div className="container page-pad">
      <div
        style={{
          display: 'flex',
          flexWrap: 'wrap',
          justifyContent: 'space-between',
          alignItems: 'flex-end',
          gap: 18,
          paddingBlockEnd: 28,
          marginBlockEnd: 34,
          borderBlockEnd: '1px solid var(--border)',
        }}
      >
        <div>
          <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
            {t('docs.kicker')}
          </div>
          <h1 className="editorial-h2" style={{ margin: 0 }}>
            {t('docs.h1a')} <em>{t('docs.h1b')}</em>
          </h1>
        </div>

        <button
          type="button"
          className="btn btn-ghost"
          onClick={() => setSearchOpen(true)}
          style={{ gap: 12 }}
        >
          <Search size={14} />
          <span>{t('docs.searchBtn')}</span>
          <span style={{ color: 'var(--gold)', border: '1px solid var(--gold-border)', padding: '1px 6px' }}>
            ⌘K
          </span>
        </button>
      </div>

      <div className="scriptorium-layout">
        {/* Left Sticky Book Tree */}
        <aside className="scriptorium-nav" aria-label="Documentation books">
          <div className="field-label" style={{ marginBlockEnd: 12 }}>
            VOLUMES
          </div>
          {BOOKS.map((b, idx) => (
            <button
              key={b.id}
              type="button"
              className={`scriptorium-book-btn ${idx === activeBookIdx ? 'active' : ''}`}
              onClick={() => {
                setActiveBookIdx(idx);
                window.scrollTo({ top: 0, behavior: 'smooth' });
              }}
            >
              <span className="mono" style={{ fontSize: '0.64rem', letterSpacing: '0.16em', color: 'var(--gold)' }}>
                {b.numeral}
              </span>
              <span className="serif" style={{ fontSize: '1.08rem' }}>
                {b.title}
              </span>
            </button>
          ))}

          <div style={{ marginBlockStart: 24, paddingBlockStart: 18, borderBlockStart: '1px solid var(--border)', display: 'flex', flexDirection: 'column', gap: 8 }}>
            <a
              href={pathFor('/releases')}
              className="btn btn-ghost"
              style={{ width: '100%', justifyContent: 'flex-start' }}
              onClick={(e) => {
                e.preventDefault();
                navigate('/releases');
              }}
            >
              <Sparkles size={14} /> v1.0 Release Notes
            </a>
            <a
              href="https://github.com/ammqr2011/Ammqr"
              target="_blank"
              rel="noopener noreferrer"
              className="btn btn-ghost"
              style={{ width: '100%', justifyContent: 'flex-start' }}
            >
              <ExternalLink size={14} /> GitHub Source
            </a>
            <a
              href={pathFor('/docs/localization')}
              className="btn btn-ghost"
              style={{ width: '100%', justifyContent: 'flex-start' }}
              onClick={(e) => {
                e.preventDefault();
                navigate('/docs/localization');
              }}
            >
              <Globe size={14} /> 110+ Languages
            </a>
          </div>
        </aside>

        {/* Center Treatise Content */}
        <article style={{ minWidth: 0 }}>
          <div className="mono" style={{ fontSize: '0.7rem', letterSpacing: '0.18em', color: 'var(--gold)', marginBlockEnd: 8 }}>
            {book.numeral}
          </div>
          <h2 className="editorial-h2" style={{ marginBlockEnd: 8 }}>
            {book.title}
          </h2>
          <p className="editorial-p" style={{ marginBlockEnd: 34 }}>
            {book.subtitle}
          </p>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 36 }}>
            {book.sections.map((sec) => (
              <section key={sec.id} id={sec.id} style={{ scrollMarginTop: 100 }}>
                <h3
                  className="serif"
                  style={{
                    fontSize: '1.52rem',
                    fontWeight: 400,
                    margin: '0 0 10px',
                    color: 'var(--ink)',
                  }}
                >
                  {sec.heading}
                </h3>
                <p style={{ margin: '0 0 16px', color: 'var(--muted)', maxWidth: '62ch' }}>
                  {sec.body}
                </p>
                {sec.code && (
                  <div style={{ position: 'relative' }}>
                    <button
                      type="button"
                      className="btn btn-ghost"
                      style={{
                        position: 'absolute',
                        top: 8,
                        insetInlineEnd: 8,
                        minHeight: 30,
                        padding: '4px 10px',
                        background: 'var(--surface)',
                      }}
                      onClick={() => copyCode(sec.id, sec.code!)}
                    >
                      {copiedId === sec.id ? <Check size={12} /> : <Copy size={12} />}
                      {copiedId === sec.id ? 'Copied' : 'Copy'}
                    </button>
                    <pre className="code-box">{sec.code}</pre>
                  </div>
                )}
              </section>
            ))}
          </div>
        </article>

        {/* Right Sticky On-This-Page Tracker */}
        <aside className="scriptorium-toc" aria-label="On this page">
          <div className="field-label" style={{ marginBlockEnd: 10 }}>
            ON THIS PAGE
          </div>
          {book.sections.map((sec) => (
            <a key={sec.id} href={`#${sec.id}`}>
              {sec.heading}
            </a>
          ))}
        </aside>
      </div>

      {/* Cmd+K Instant Treatise Search Modal */}
      {searchOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label="Search docs"
          style={{
            position: 'fixed',
            inset: 0,
            zIndex: 120,
            background: 'rgba(6, 6, 8, 0.82)',
            backdropFilter: 'blur(8px)',
            display: 'flex',
            alignItems: 'flex-start',
            justifyContent: 'center',
            paddingTop: '12vh',
            paddingInline: 16,
          }}
          onClick={() => setSearchOpen(false)}
        >
          <div
            className="card"
            style={{ width: '100%', maxWidth: 580, padding: 18, borderColor: 'var(--gold-border-strong)' }}
            onClick={(e) => e.stopPropagation()}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBlockEnd: 14 }}>
              <Search size={16} color="var(--gold)" />
              <input
                type="search"
                autoFocus
                className="input"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Search syscalls, QEMU, AQFS, PBKDF2, devup..."
              />
              <button
                type="button"
                className="nav-icon-btn"
                aria-label="Close search"
                onClick={() => setSearchOpen(false)}
              >
                <X size={16} />
              </button>
            </div>
            <div style={{ maxHeight: 340, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 6 }}>
              {query.trim() === '' ? (
                <div className="mono" style={{ fontSize: '0.72rem', color: 'var(--dim)', padding: 10 }}>
                  TYPE TO SEARCH ACROSS ALL FOUR VOLUMES · ESC TO CLOSE
                </div>
              ) : searchHits.length === 0 ? (
                <div className="mono" style={{ fontSize: '0.74rem', color: 'var(--muted)', padding: 10 }}>
                  No matching entries found.
                </div>
              ) : (
                searchHits.map((h) => (
                  <button
                    key={h.sec.id}
                    type="button"
                    className="scriptorium-book-btn"
                    onClick={() => {
                      setActiveBookIdx(h.bookIdx);
                      setSearchOpen(false);
                      setQuery('');
                      setTimeout(() => {
                        document.getElementById(h.sec.id)?.scrollIntoView({ behavior: 'smooth' });
                      }, 60);
                    }}
                  >
                    <span className="mono" style={{ fontSize: '0.64rem', color: 'var(--gold)' }}>
                      {h.bookNum}
                    </span>
                    <span className="serif" style={{ fontSize: '1.1rem', color: 'var(--ink)' }}>
                      {h.sec.heading}
                    </span>
                  </button>
                ))
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
