import React from 'react';
import { useI18n } from '../i18n/I18nContext';

/** Minimalist Glacier Sapphire geometric prism monogram for Ammqr OS. */
export const AmmqrSealMark: React.FC<{ size?: number; className?: string }> = ({
  size = 20,
  className = '',
}) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill="none"
    aria-hidden="true"
    className={className}
  >
    <defs>
      <linearGradient id="ammqrPrismGrad" x1="2" y1="2" x2="22" y2="22" gradientUnits="userSpaceOnUse">
        <stop offset="0%" stopColor="#7DD3FC" />
        <stop offset="55%" stopColor="#0EA5E9" />
        <stop offset="100%" stopColor="#2DD4BF" />
      </linearGradient>
    </defs>
    <path
      d="M12 2L22 12L12 22L2 12L12 2Z"
      stroke="url(#ammqrPrismGrad)"
      strokeWidth="1.6"
    />
    <path
      d="M12 6.5L17.5 12L12 17.5L6.5 12L12 6.5Z"
      stroke="#38BDF8"
      strokeWidth="1.2"
      opacity="0.72"
    />
    <rect
      x="10.2"
      y="10.2"
      width="3.6"
      height="3.6"
      rx="0.8"
      transform="rotate(45 12 12)"
      fill="#38BDF8"
    />
  </svg>
);

/** Frosted specular glass showcase container. */
export const ArchFrame: React.FC<{
  children: React.ReactNode;
  className?: string;
  style?: React.CSSProperties;
}> = ({ children, className = '', style }) => (
  <div className={`arch-frame ${className}`} style={style}>
    <div className="arch-frame-inner">{children}</div>
  </div>
);

/** Clean modern numbered section divider with glacier pill badge. */
export const RomanDivider: React.FC<{
  numeral: string;
  label: string;
  id?: string;
}> = ({ numeral, label, id }) => (
  <div className="roman-divider" id={id}>
    <div className="roman-seal-wrap">
      <span className="roman-seal-badge">{numeral}</span>
      <span className="roman-divider-label">{label}</span>
    </div>
    <div className="roman-divider-line" aria-hidden="true" />
  </div>
);

/** Glacier Sapphire architectural blueprint SVG (adapts seamlessly to Pure White & Obsidian themes). */
export const ArchitectureEngraving: React.FC = () => {
  const { theme } = useI18n();
  const isLight = theme === 'daylight';
  const layerBg = isLight ? '#F8FAFC' : '#091326';
  const kernelBg = isLight ? '#EFF6FF' : '#0B1830';
  const cardBg = isLight ? '#FFFFFF' : '#0E1C36';
  const deepCardBg = isLight ? '#FFFFFF' : '#061022';
  const halBg = isLight ? '#F8FAFC' : '#081224';
  const ink = isLight ? '#0B1324' : '#F8FAFC';
  const muted = isLight ? '#475569' : '#94A3B8';
  const accent = isLight ? '#0284C7' : '#38BDF8';
  const accentLight = isLight ? '#0369A1' : '#7DD3FC';
  const teal = isLight ? '#0F766E' : '#2DD4BF';
  const pillBg = isLight ? '#E0F2FE' : '#061022';

  return (
  <div className="engraving-wrap">
    <svg
      viewBox="0 0 980 410"
      fill="none"
      role="img"
      aria-label="Ammqr OS Dual-Silicon Hybrid Framekernel Blueprint"
      className="engraving-svg"
    >
      <circle cx="490" cy="205" r="190" stroke={accent} strokeWidth="0.7" opacity={isLight ? '0.2' : '0.16'} />
      <circle cx="490" cy="205" r="148" stroke={teal} strokeWidth="0.6" strokeDasharray="3 5" opacity={isLight ? '0.22' : '0.16'} />
      <line x1="24" y1="205" x2="956" y2="205" stroke={accent} strokeWidth="0.5" opacity="0.14" />
      <line x1="490" y1="14" x2="490" y2="396" stroke={accent} strokeWidth="0.5" opacity="0.14" />

      {/* LAYER 1: RING-3 USERLAND */}
      <rect x="48" y="26" width="884" height="90" rx="14" fill={layerBg} stroke={accent} strokeOpacity="0.34" strokeWidth="1" />
      <text x="68" y="50" fill={accent} fontSize="10.5" fontFamily="'JetBrains Mono', monospace" letterSpacing="1.6">
        RING 3 · ISOLATED USERLAND &amp; COMPATIBILITY BRIDGES
      </text>
      <text x="912" y="50" textAnchor="end" fill={muted} fontSize="10" fontFamily="'JetBrains Mono', monospace">
        ZERO KERNEL RISK
      </text>

      {[
        { x: 68, w: 132, title: 'Prism + Terminal', sub: '60 FPS · aqsh · aqc' },
        { x: 210, w: 132, title: 'Atlas v3 Browser', sub: 'CSS3 · Live DOM' },
        { x: 352, w: 132, title: 'Files + SFTP', sub: 'Miller · 13 FS' },
        { x: 494, w: 136, title: 'WineBridge v2', sub: 'PE32/PE32+ · MSI' },
        { x: 640, w: 136, title: 'Orb Alchemy', sub: '279 Linux Syscalls' },
        { x: 786, w: 126, title: 'Phoenix Drivers', sub: '0.24 ms Heal' },
      ].map((b) => (
        <g key={b.title}>
          <rect x={b.x} y="62" width={b.w} height="42" rx="8" fill={cardBg} stroke={accent} strokeOpacity="0.24" strokeWidth="1" />
          <text x={b.x + b.w / 2} y="80" textAnchor="middle" fill={ink} fontSize="11.5" fontWeight="600" fontFamily="'Plus Jakarta Sans', 'Inter', sans-serif">
            {b.title}
          </text>
          <text x={b.x + b.w / 2} y="95" textAnchor="middle" fill={muted} fontSize="9.2" fontFamily="'JetBrains Mono', monospace">
            {b.sub}
          </text>
        </g>
      ))}

      {/* ABI v1 Syscall Membrane */}
      <line x1="48" y1="138" x2="932" y2="138" stroke={accent} strokeWidth="1" strokeDasharray="5 5" opacity="0.5" />
      <rect x="275" y="126" width="430" height="24" rx="12" fill={pillBg} stroke={accent} strokeOpacity="0.55" strokeWidth="1" />
      <text x="490" y="142" textAnchor="middle" fill={accentLight} fontSize="10" fontFamily="'JetBrains Mono', monospace" letterSpacing="1.4">
        FROZEN ABI V1 · SYSCALL / SVC #0 · CAPABILITY HANDLES
      </text>

      {/* LAYER 2: 0-UNSAFE HYBRID FRAMEKERNEL */}
      <rect x="48" y="164" width="884" height="106" rx="14" fill={kernelBg} stroke={accent} strokeOpacity="0.45" strokeWidth="1.2" />
      <text x="68" y="190" fill={ink} fontSize="14.5" fontWeight="700" fontFamily="'Plus Jakarta Sans', 'Inter', sans-serif">
        Ammqr OS 1.0 OSTD Framekernel
      </text>
      <text x="912" y="190" textAnchor="end" fill={teal} fontSize="10.5" fontFamily="'JetBrains Mono', monospace" letterSpacing="1.2">
        29 FILES · 0 UNSAFE · 72/72 GATES
      </text>

      {[
        { x: 68, w: 202, title: '4-Class Sched & vDSO', sub: 'HW COW fork() · 0-Syscall Clock' },
        { x: 282, w: 202, title: 'AMA + zRAM LZ4', sub: '4 MiB Boot · 68 MiB Ceiling' },
        { x: 496, w: 202, title: 'AQFS v3 & 13 FS', sub: 'NVMe 2-Reboot · Ext2 · exFAT' },
        { x: 710, w: 202, title: 'Aegis, Yama & Vault', sub: 'PBKDF2 · Ed25519 · 0B Leak' },
      ].map((b) => (
        <g key={b.title}>
          <rect x={b.x} y="204" width={b.w} height="52" rx="10" fill={deepCardBg} stroke={accent} strokeOpacity="0.28" strokeWidth="1" />
          <text x={b.x + b.w / 2} y="226" textAnchor="middle" fill={ink} fontSize="12.5" fontWeight="600" fontFamily="'Plus Jakarta Sans', 'Inter', sans-serif">
            {b.title}
          </text>
          <text x={b.x + b.w / 2} y="244" textAnchor="middle" fill={muted} fontSize="9.5" fontFamily="'JetBrains Mono', monospace">
            {b.sub}
          </text>
        </g>
      ))}

      {/* LAYER 3: DUAL-SILICON HAL */}
      <rect x="48" y="292" width="432" height="92" rx="14" fill={halBg} stroke={accent} strokeOpacity="0.32" strokeWidth="1" />
      <text x="68" y="317" fill={accent} fontSize="10.5" fontFamily="'JetBrains Mono', monospace" letterSpacing="1.5">
        X86_64 UEFI HAL
      </text>
      <text x="68" y="341" fill={ink} fontSize="13" fontWeight="600" fontFamily="'Plus Jakarta Sans', 'Inter', sans-serif">
        LAPIC / I/O APIC · 4-Level W^X MMU · SMP
      </text>
      <text x="68" y="365" fill={muted} fontSize="10" fontFamily="'JetBrains Mono', monospace">
        PCIe ECAM · VirtIO 1.0 DMA · SYSCALL · AVX2
      </text>

      <rect x="500" y="292" width="432" height="92" rx="14" fill={halBg} stroke={teal} strokeOpacity="0.36" strokeWidth="1" />
      <text x="520" y="317" fill={teal} fontSize="10.5" fontFamily="'JetBrains Mono', monospace" letterSpacing="1.5">
        AARCH64 (ARM64) UEFI HAL
      </text>
      <text x="520" y="341" fill={ink} fontSize="13" fontWeight="600" fontFamily="'Plus Jakarta Sans', 'Inter', sans-serif">
        GICv2 + Virtual Timer · EL1h MMU · PSCI SMP
      </text>
      <text x="520" y="365" fill={muted} fontSize="10" fontFamily="'JetBrains Mono', monospace">
        DTB + PCIe/MMIO · VirtIO 1.0 DMA · SVC #0 · NEON
      </text>
    </svg>
  </div>
  );
};
