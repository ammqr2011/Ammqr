import React, { useEffect, useRef, useState } from 'react';
import {
  ArrowRight,
  ChevronLeft,
  ChevronRight,
  Download,
  Film,
  Maximize2,
  Play,
  Shield,
  Terminal,
  X,
} from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';
import { ArchFrame, ArchitectureEngraving, RomanDivider } from '../components/CodexOrnaments';

const PERFORMANCE_BARS = [
  {
    title: 'Idle Memory',
    sub: 'Full desktop ceiling · 4 MiB boot kernel',
    ammqrVal: '68 MiB',
    legacyVal: 'vs 4,200+ MiB legacy OS',
    ammqrPct: 6,
    legacyPct: 100,
  },
  {
    title: 'Cold UEFI Boot',
    sub: '391 ms bare-metal desktop · 60 FPS Prism UI',
    ammqrVal: '0.39 s',
    legacyVal: 'vs 24–40 s legacy boot',
    ammqrPct: 4,
    legacyPct: 92,
  },
  {
    title: 'File Search (AQFS)',
    sub: 'Indexed Copy-on-Write metadata',
    ammqrVal: '200 µs',
    legacyVal: 'vs 1,800 ms disk scan',
    ammqrPct: 5,
    legacyPct: 88,
  },
  {
    title: 'Driver Recovery',
    sub: 'Isolated Ring-3 restart, zero panic',
    ammqrVal: '0.24 ms',
    legacyVal: 'vs full system reboot',
    ammqrPct: 4,
    legacyPct: 100,
  },
  {
    title: 'Default Telemetry',
    sub: 'Local VaultCrypt · zero background beacons',
    ammqrVal: '0 Bytes',
    legacyVal: 'vs continuous tracking',
    ammqrPct: 2,
    legacyPct: 96,
  },
];

const ARCHITECTURAL_PILLARS = [
  {
    num: '01',
    title: 'Zero-Unsafe OSTD Kernel',
    body: 'All 29 files in kernel/src forbid unsafe code at compile time.',
  },
  {
    num: '02',
    title: '4-Class Sched, COW & vDSO',
    body: 'Real hardware MMU COW fork(), zero-syscall Ring-3/EL0 vDSO, and AqRing I/O.',
  },
  {
    num: '03',
    title: 'AQFS v3 CoW & 13 Filesystems',
    body: '2-reboot NVMe persistence, Ext2, exFAT, OverlayFS, Cgroups v2, and 6 Namespaces.',
  },
  {
    num: '04',
    title: 'Local Sovereignty',
    body: 'PBKDF2-HMAC-SHA256 VaultCrypt, Yama LSM, 0 B telemetry, GPL-3.0 open source.',
  },
];

interface TourShot {
  id: string;
  src: string;
  label: string;
  badge: string;
  caption: string;
}

interface TourTab {
  id: string;
  title: string;
  kicker: string;
  headline: string;
  body: string;
  bullets: string[];
  shots: TourShot[];
}

const FEATURE_TOUR_TABS: TourTab[] = [
  {
    id: 'desktop',
    title: 'Desktop',
    kicker: '1920×1080 UEFI GOP · FLUENT GLASS',
    headline: 'Crisp depth. Zero clutter.',
    body: 'Freeform acrylic app icons float over midnight glass with live desktop shortcuts and 68 MiB RAM.',
    bullets: [
      '12 freeform layered Fluent icons',
      'Live ~/Desktop shortcuts & quick previews',
      '60 FPS Prism Wayland compositor',
    ],
    shots: [
      {
        id: '01-desktop-fluent',
        src: '/showcase/01-desktop-fluent.webp?v=1.0.0',
        label: 'Desktop & Dock',
        badge: 'QEMU 1920×1080',
        caption: 'Ammqr OS 1.0 clean desktop with freeform Fluent icons and 68 MiB telemetry.',
      },
    ],
  },
  {
    id: 'atlas',
    title: 'Atlas v3 Browser',
    kicker: 'CSS3 + LIVE JS DOM + SVG · ZERO TRACKERS',
    headline: 'A flagship browser built for privacy.',
    body: 'CSS3 Flexbox/Grid/Tailwind JIT, inline SVG, interactive forms, live JS DOM, Split View, EasyList/HSTS shield, and DevTools REPL.',
    bullets: [
      'CSS3 Flexbox/Grid, SVG & live onclick JS DOM',
      'EasyList, HSTS, CHIPS Cookies & VaultPass',
      'Split View, Tab Groups & 5-tab DevTools Console',
    ],
    shots: [
      {
        id: '06-atlas-live-web',
        src: '/showcase/06-atlas-live-web.webp?v=1.0.0',
        label: 'Atlas v3 Browser',
        badge: 'CSS3 · LIVE DOM · DEVTOOLS',
        caption: 'Atlas v3 with CSS3 layout, Split View, Privacy Shield, HSTS, and live JS Console.',
      },
    ],
  },
  {
    id: 'compat',
    title: 'WineBridge v2 & Dev',
    kicker: 'PE32 WOW64 · PE32+ · MSI · 279 LINUX SYSCALLS',
    headline: 'Run Windows & Linux apps natively.',
    body: 'Isolated AQFS Bottles with DXVK/VKD3D, 279 x86_64 / 243 AArch64 Linux syscalls, aqc native compiler, and full dev toolchains.',
    bullets: [
      'PE32 WoW64, PE32+ & .msi OLE2 support',
      'Real hardware COW fork() & Ring-3/EL0 vDSO',
      'aqc compiler, Rust, C++20, Python 3 & Go',
    ],
    shots: [
      {
        id: '08-compatibility-apps',
        src: '/showcase/08-compatibility-apps.webp?v=1.0.0',
        label: 'WineBridge v2 & Activity',
        badge: '72/72 GATES PASS',
        caption: 'Activity oscilloscope, Code IDE, and WineBridge v2 Bottles running side by side.',
      },
    ],
  },
  {
    id: 'terminal',
    title: 'Terminal & SSH',
    kicker: 'SPLIT PANES · AQSH · OPENSSH',
    headline: 'Built for engineers.',
    body: 'Split panes, 100k-line scrollback, live aqsh syntax highlighting, fuzzy Ctrl+R, and native Ed25519 SSH.',
    bullets: [
      'Split panes, Quake mode & Command Palette',
      'Live syntax highlight & ghost autosuggest',
      'Full OpenSSH flags & Ed25519 keygen',
    ],
    shots: [
      {
        id: '04-terminal-ssh-split',
        src: '/showcase/04-terminal-ssh-split.webp?v=1.0.0',
        label: 'Split Terminal & btop++',
        badge: 'AQSH + SSH',
        caption: '3-pane split terminal with Ed25519 SSH, CMake build, and live btop++ metrics.',
      },
    ],
  },
  {
    id: 'files',
    title: 'Files & SFTP',
    kicker: 'MILLER COLUMNS · 13 FILESYSTEMS · SFTP',
    headline: 'Local & remote disks unified.',
    body: '3-column Miller navigation with instant Space previews, AQFS v3 snapshots, native Ext2/exFAT/OverlayFS, and encrypted SFTP mounts.',
    bullets: [
      'Miller Columns, Grid & List views',
      'Native AQFS v3, Ext2, exFAT & OverlayFS',
      'Built-in ChaCha20 SFTP & WebDAV mounts',
    ],
    shots: [
      {
        id: '05-files-miller-sftp',
        src: '/showcase/05-files-miller-sftp.webp?v=1.0.0',
        label: 'Miller Files & SFTP',
        badge: 'SFTP CONNECTED',
        caption: 'Files browsing a remote SFTP server in 3-column Miller view with live preview.',
      },
    ],
  },
  {
    id: 'setup',
    title: 'Setup & Privacy',
    kicker: 'DUAL-BOOT · VAULTCRYPT · 0B TELEMETRY',
    headline: 'Install safely. Stay private.',
    body: 'Dual-boot beside Windows with one slider, encrypt with VaultCrypt, and personalize completely offline.',
    bullets: [
      'Non-destructive Dual-Boot partition slider',
      'VaultCrypt encryption + recovery key',
      'Firewall ON & Telemetry OFF by default',
    ],
    shots: [
      {
        id: '03-oobe-personalize',
        src: '/showcase/03-oobe-personalize.webp?v=1.0.0',
        label: 'Make It Yours OOBE',
        badge: 'OFFLINE READY',
        caption: 'Setup Studio with live desktop preview, accent orbs, and toolchain switches.',
      },
      {
        id: '02-installer-disk',
        src: '/showcase/02-installer-disk.webp?v=1.0.0',
        label: 'Dual-Boot Installer',
        badge: 'VAULTCRYPT AES-256',
        caption: 'Visual Dual-Boot Installer keeping Windows NTFS safe beside Ammqr AQFS.',
      },
      {
        id: '07-settings-ecosystem',
        src: '/showcase/07-settings-ecosystem.webp?v=1.0.0',
        label: 'Settings & Privacy',
        badge: '0B TELEMETRY',
        caption: 'Glacier Sapphire Settings showing Atomic Slot A and hardened privacy defaults.',
      },
    ],
  },
];

const ALL_TOUR_SHOTS: TourShot[] = FEATURE_TOUR_TABS.flatMap((t) => t.shots);

const FILM_CHAPTERS = [
  { label: '00:00 Intro', sec: 0 },
  { label: '00:08 Setup', sec: 8 },
  { label: '00:17 Terminal', sec: 17 },
  { label: '00:28 Files & Atlas', sec: 28 },
  { label: '00:39 Privacy', sec: 39 },
  { label: '00:48 Finale', sec: 48 },
];

export const Home: React.FC = () => {
  const { navigate, pathFor, t, lang } = useI18n();
  const isTr = lang === 'tr';
  const [filmOpen, setFilmOpen] = useState(false);
  const [activeTabId, setActiveTabId] = useState<string>('desktop');
  const [subShotIdx, setSubShotIdx] = useState<number>(0);
  const [lightboxIdx, setLightboxIdx] = useState<number | null>(null);
  const modalVideoRef = useRef<HTMLVideoElement | null>(null);

  const activeTab = FEATURE_TOUR_TABS.find((t) => t.id === activeTabId) || FEATURE_TOUR_TABS[0];
  const currentShot = activeTab.shots[subShotIdx] || activeTab.shots[0];

  useEffect(() => {
    setSubShotIdx(0);
  }, [activeTabId]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setFilmOpen(false);
        setLightboxIdx(null);
      } else if (lightboxIdx !== null && e.key === 'ArrowRight') {
        setLightboxIdx((i) => (i === null ? null : (i + 1) % ALL_TOUR_SHOTS.length));
      } else if (lightboxIdx !== null && e.key === 'ArrowLeft') {
        setLightboxIdx((i) =>
          i === null ? null : (i - 1 + ALL_TOUR_SHOTS.length) % ALL_TOUR_SHOTS.length,
        );
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [lightboxIdx]);

  const openLightboxFor = (shotId: string) => {
    const idx = ALL_TOUR_SHOTS.findIndex((s) => s.id === shotId);
    setLightboxIdx(idx >= 0 ? idx : 0);
  };

  const seekChapter = (sec: number) => {
    const v = modalVideoRef.current;
    if (!v) return;
    v.currentTime = sec;
    void v.play();
  };

  return (
    <>
      {/* HERO — Glacier Obsidian Split with Live 60 FPS Launch Film */}
      <section className="hero-stage">
        <div className="hero-library-bg" aria-hidden="true" />
        <div className="hero-candle-glow" aria-hidden="true" />

        <div className="container hero-grid hero-cinema-grid">
          <div className="hero-copy">
            <div className="kicker-dot">
              {t('home.kicker')}
            </div>

            <h1 className="hero-title">
              {t('home.h1a')}
              <span className="hero-title-italic">{t('home.h1b')}</span>
            </h1>

            <p className="hero-lead">
              {t('home.lead')}
            </p>

            <div className="hero-actions">
              <a
                href={pathFor('/try')}
                className="btn btn-primary"
                onClick={(e) => {
                  e.preventDefault();
                  navigate('/try');
                }}
              >
                {t('home.ctaTry')}
                <ArrowRight size={15} />
              </a>

              <button
                type="button"
                className="btn"
                onClick={() => setFilmOpen(true)}
              >
                <Play size={14} />
                {t('home.ctaFilm')}
              </button>

              <a
                href={pathFor('/download')}
                className="btn-circle-action"
                onClick={(e) => {
                  e.preventDefault();
                  navigate('/download');
                }}
              >
                <span className="btn-circle-ring">
                  <Download size={14} />
                </span>
                <span>{t('home.ctaIso')}</span>
              </a>
            </div>
          </div>

          <div className="hero-cinema-card">
            <ArchFrame>
              <div
                className="cinema-stage-wrap"
                style={{ cursor: 'pointer' }}
                onClick={() => setFilmOpen(true)}
              >
                <video
                  className="cinema-stage-video"
                  autoPlay
                  muted
                  loop
                  playsInline
                  preload="metadata"
                  poster="/showcase/ammqr-intro-poster.webp"
                >
                  <source src="/showcase/ammqr-intro.webm" type="video/webm" />
                  <source src="/showcase/ammqr-intro.mp4" type="video/mp4" />
                </video>
                <div className="cinema-stage-vignette" aria-hidden="true" />
                <div className="cinema-stage-topbar">
                  <span className="cinema-live-chip">
                    <span className="cinema-live-dot" />
                    {t('home.filmChip')}
                  </span>
                  <span className="cinema-engine-chip">{t('home.qemuChip')}</span>
                </div>
              </div>
              <div className="cinema-plaque">
                <div className="cinema-plaque-bar">
                  <div className="cinema-stat-row">
                    <span>68 MiB RAM</span>
                    <span>0.39s Boot</span>
                    <span>72/72 Gates</span>
                    <span>0 Unsafe Ring-0</span>
                    <span>0B Telemetry</span>
                  </div>
                  <button
                    type="button"
                    className="cinema-plaque-play"
                    onClick={() => setFilmOpen(true)}
                    aria-label="Watch Ammqr OS 1.0 launch film fullscreen with audio"
                  >
                    <Play size={13} fill="currentColor" />
                    <span>{t('home.watchAudio')}</span>
                  </button>
                </div>
              </div>
            </ArchFrame>
          </div>
        </div>
      </section>

      <div className="container">
        {/* SECTION 01 — PERFORMANCE */}
        <RomanDivider numeral="01" label={t('home.sec1Label')} id="manifesto" />

        <div className="section-header">
          <h2 className="editorial-h2">
            {t('home.sec1H2a')} <em>{t('home.sec1H2b')}</em>
          </h2>
          <p className="editorial-p">
            {t('home.sec1P')}
          </p>
        </div>

        <div className="ruler-list">
          {PERFORMANCE_BARS.map((m) => (
            <div key={m.title} className="ruler-row">
              <div>
                <div className="ruler-title">{isTr ? ({
                  'Idle Memory': 'Boşta Bellek',
                  'Cold UEFI Boot': 'Soğuk UEFI Açılış',
                  'File Search (AQFS)': 'Dosya Arama (AQFS)',
                  'Driver Recovery': 'Sürücü Kurtarma',
                  'Default Telemetry': 'Varsayılan Telemetri',
                } as Record<string, string>)[m.title] || m.title : m.title}</div>
                <div className="ruler-sub">{isTr ? ({
                  'Idle Memory': 'Tam masaüstü tavanı · 4 MiB çekirdek',
                  'Cold UEFI Boot': '391 ms çıplak donanım masaüstü · 60 FPS Prism UI',
                  'File Search (AQFS)': 'Dizinlenmiş Copy-on-Write üst verisi',
                  'Driver Recovery': 'Yalıtılmış Ring-3 yeniden başlatma, sıfır panik',
                  'Default Telemetry': 'Yerel VaultCrypt · sıfır arka plan sinyali',
                } as Record<string, string>)[m.title] || m.sub : m.sub}</div>
              </div>
              <div className="ruler-track" aria-hidden="true">
                <div className="ruler-bar-wrap">
                  <div className="ruler-bar-ammqr" style={{ width: `${m.ammqrPct}%` }} />
                </div>
                <div className="ruler-bar-wrap">
                  <div className="ruler-bar-legacy" style={{ width: `${m.legacyPct}%` }} />
                </div>
              </div>
              <div className="ruler-nums">
                <div className="ruler-val">{m.ammqrVal}</div>
                <div className="ruler-vs">{isTr ? ({
                  'Idle Memory': 'klasik OS: 4.200+ MiB',
                  'Cold UEFI Boot': 'klasik açılış: 24–40 sn',
                  'File Search (AQFS)': 'disk tarama: 1.800 ms',
                  'Driver Recovery': 'klasik OS: tam yeniden başlatma',
                  'Default Telemetry': 'klasik OS: kesintisiz takip',
                } as Record<string, string>)[m.title] || m.legacyVal : m.legacyVal}</div>
              </div>
            </div>
          ))}
        </div>

        {/* SECTION 02 — ARCHITECTURE */}
        <RomanDivider numeral="02" label={t('home.sec2Label')} id="architecture" />

        <div className="section-header">
          <h2 className="editorial-h2">
            {t('home.sec2H2a')} <em>{t('home.sec2H2b')}</em>
          </h2>
          <p className="editorial-p">
            {t('home.sec2P')}
          </p>
        </div>

        <ArchitectureEngraving />

        <div className="grid-4">
          {ARCHITECTURAL_PILLARS.map((p) => (
            <div key={p.num} className="card">
              <div className="metric-label" style={{ marginBlockEnd: 8 }}>
                {p.num}
              </div>
              <h3 className="display" style={{ margin: '0 0 8px', fontSize: '1.12rem', fontWeight: 700 }}>
                {isTr ? ({
                  '01': 'Sıfır Unsafe OSTD Çekirdek',
                  '02': '4-Sınıf Sched, COW & vDSO',
                  '03': 'AQFS v3 CoW & 13 Dosya Sistemi',
                  '04': 'Yerel Egemenlik',
                } as Record<string, string>)[p.num] || p.title : p.title}
              </h3>
              <p style={{ margin: 0, color: 'var(--muted)', fontSize: '0.86rem', lineHeight: 1.58 }}>
                {isTr ? ({
                  '01': 'kernel/src içindeki 29 dosyanın tamamı derleme anında unsafe kodu yasaklar.',
                  '02': 'Gerçek donanım MMU COW fork(), sıfır-syscall Ring-3/EL0 vDSO ve AqRing I/O.',
                  '03': '2-reboot NVMe kalıcılık, Ext2, exFAT, OverlayFS, Cgroups v2 ve 6 Namespace.',
                  '04': 'PBKDF2-HMAC-SHA256 VaultCrypt, Yama LSM, 0 B telemetri ve GPL-3.0 açık kaynak.',
                } as Record<string, string>)[p.num] || p.body : p.body}
              </p>
            </div>
          ))}
        </div>

        {/* SECTION 03 — INSIDE AMMQR OS */}
        <RomanDivider numeral="03" label={t('home.sec3Label')} id="tour" />

        <div className="section-header">
          <h2 className="editorial-h2">
            {t('home.sec3H2a')} <em>{t('home.sec3H2b')}</em>
          </h2>
          <p className="editorial-p">
            {t('home.sec3P')}
          </p>
        </div>

        <div className="tour-tabs" role="tablist" aria-label="Ammqr OS Feature Tour">
          {FEATURE_TOUR_TABS.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={tab.id === activeTab.id}
              className={`tour-tab-btn${tab.id === activeTab.id ? ' active' : ''}`}
              onClick={() => setActiveTabId(tab.id)}
            >
              {tab.title}
            </button>
          ))}
        </div>

        <div className="tour-stage-grid">
          <div className="tour-copy-card">
            <div className="kicker-dot" style={{ marginBlockEnd: 14 }}>
              {activeTab.kicker}
            </div>
            <h3 className="display tour-headline">{activeTab.headline}</h3>
            <p className="tour-body">{activeTab.body}</p>
            <ul className="tour-bullets">
              {activeTab.bullets.map((b) => (
                <li key={b}>{b}</li>
              ))}
            </ul>

            {activeTab.shots.length > 1 && (
              <div className="tour-subshot-row">
                {activeTab.shots.map((s, idx) => (
                  <button
                    key={s.id}
                    type="button"
                    className={`tour-subshot-btn${idx === subShotIdx ? ' active' : ''}`}
                    onClick={() => setSubShotIdx(idx)}
                  >
                    {s.label}
                  </button>
                ))}
              </div>
            )}

            <div className="tour-actions">
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => openLightboxFor(currentShot.id)}
              >
                <Maximize2 size={14} /> {t('home.full1080')}
              </button>
              <a
                href={pathFor('/try')}
                className="btn"
                onClick={(e) => {
                  e.preventDefault();
                  navigate('/try');
                }}
              >
                <Terminal size={14} /> {t('nav.try')}
              </a>
            </div>
          </div>

          <div className="tour-media-col">
            <ArchFrame>
              <button
                type="button"
                className="tour-shot-trigger"
                onClick={() => openLightboxFor(currentShot.id)}
                aria-label={`Zoom into ${currentShot.label} 1920x1080 screenshot`}
              >
                <img
                  src={currentShot.src}
                  alt={currentShot.caption}
                  className="tour-shot-img"
                />
                <span className="tour-shot-badge">{currentShot.badge}</span>
                <span className="tour-shot-zoom">
                  <Maximize2 size={13} /> 1920×1080
                </span>
              </button>
              <div className="tour-shot-caption">{currentShot.caption}</div>
            </ArchFrame>
          </div>
        </div>

        <div className="tour-strip-header">
          <span className="mono">{t('home.stripLabel')}</span>
          <button type="button" className="btn btn-ghost" onClick={() => setFilmOpen(true)}>
            <Film size={13} /> {t('home.watch60')}
          </button>
        </div>
        <div className="tour-thumb-strip">
          {ALL_TOUR_SHOTS.map((shot, idx) => (
            <button
              key={shot.id}
              type="button"
              className={`tour-thumb-card${shot.id === currentShot.id ? ' active' : ''}`}
              onClick={() => setLightboxIdx(idx)}
            >
              <img src={shot.src} alt={shot.label} loading="lazy" />
              <span>{shot.label}</span>
            </button>
          ))}
        </div>

        {/* SECTION 04 — ECOSYSTEM */}
        <RomanDivider numeral="04" label={t('home.sec4Label')} />

        <div className="grid-4">
          <div className="card card-interactive">
            <div className="metric-label" style={{ marginBlockEnd: 8 }}>STORE · /STORE</div>
            <h3 className="display" style={{ margin: '0 0 8px', fontSize: '1.2rem', fontWeight: 700 }}>
              {t('home.ecoStoreTitle')}
            </h3>
            <p style={{ margin: '0 0 20px', color: 'var(--muted)', fontSize: '0.86rem' }}>
              {t('home.ecoStoreDesc')}
            </p>
            <a
              href={pathFor('/store')}
              className="btn btn-ghost"
              onClick={(e) => {
                e.preventDefault();
                navigate('/store');
              }}
            >
              {t('home.ecoStoreBtn')} <ArrowRight size={13} />
            </a>
          </div>

          <div className="card card-interactive">
            <div className="metric-label" style={{ marginBlockEnd: 8 }}>DOCS · /DOCS</div>
            <h3 className="display" style={{ margin: '0 0 8px', fontSize: '1.2rem', fontWeight: 700 }}>
              {t('home.ecoDocsTitle')}
            </h3>
            <p style={{ margin: '0 0 20px', color: 'var(--muted)', fontSize: '0.86rem' }}>
              {t('home.ecoDocsDesc')}
            </p>
            <a
              href={pathFor('/docs')}
              className="btn btn-ghost"
              onClick={(e) => {
                e.preventDefault();
                navigate('/docs');
              }}
            >
              {t('home.ecoDocsBtn')} <ArrowRight size={13} />
            </a>
          </div>

          <div className="card card-interactive">
            <div className="metric-label" style={{ marginBlockEnd: 8 }}>ISO · /DOWNLOAD</div>
            <h3 className="display" style={{ margin: '0 0 8px', fontSize: '1.2rem', fontWeight: 700 }}>
              {t('home.ecoIsoTitle')}
            </h3>
            <p style={{ margin: '0 0 20px', color: 'var(--muted)', fontSize: '0.86rem' }}>
              {t('home.ecoIsoDesc')}
            </p>
            <a
              href={pathFor('/download')}
              className="btn btn-ghost"
              onClick={(e) => {
                e.preventDefault();
                navigate('/download');
              }}
            >
              {t('home.ecoIsoBtn')} <ArrowRight size={13} />
            </a>
          </div>

          <div className="card card-interactive">
            <div className="metric-label" style={{ marginBlockEnd: 8 }}>V1.0 · GITHUB &amp; RELEASES</div>
            <h3 className="display" style={{ margin: '0 0 8px', fontSize: '1.2rem', fontWeight: 700 }}>
              {isTr ? 'Açık Kaynak & Sürüm Notları' : 'Open Source & Release Notes'}
            </h3>
            <p style={{ margin: '0 0 20px', color: 'var(--muted)', fontSize: '0.86rem' }}>
              {isTr
                ? 'ammqr2011 tarafından GPL-3.0 ile geliştirilen tam kernel, HAL ve SDK kaynak kodu ile v1.0 sürüm notları.'
                : 'Inspect full GPL-3.0 kernel, HAL & SDK source by ammqr2011 and read the complete v1.0 Project Asteria changelog.'}
            </p>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
              <a
                href={pathFor('/releases')}
                className="btn btn-ghost"
                onClick={(e) => {
                  e.preventDefault();
                  navigate('/releases');
                }}
              >
                {isTr ? 'Sürüm Notları' : 'v1.0 Notes'} <ArrowRight size={13} />
              </a>
              <a
                href="https://github.com/ammqr2011/Ammqr"
                target="_blank"
                rel="noopener noreferrer"
                className="btn btn-ghost"
              >
                GitHub ↗
              </a>
            </div>
          </div>
        </div>
      </div>

      {/* FULLSCREEN CINEMA MODAL */}
      {filmOpen && (
        <div
          className="cinema-modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label="Ammqr OS 1.0 Launch Film"
          onClick={() => setFilmOpen(false)}
        >
          <div className="cinema-modal-box" onClick={(e) => e.stopPropagation()}>
            <div className="cinema-modal-head">
              <div className="mono" style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                <Shield size={15} style={{ color: '#38bdf8' }} />
                <span>AMMQR OS 1.0 · LAUNCH FILM · 1080P 60 FPS</span>
              </div>
              <button
                type="button"
                className="cinema-modal-close"
                onClick={() => setFilmOpen(false)}
                aria-label="Close cinema modal"
              >
                <X size={18} />
              </button>
            </div>
            <video
              ref={modalVideoRef}
              className="cinema-modal-video"
              controls
              autoPlay
              playsInline
              poster="/showcase/ammqr-intro-poster.webp"
            >
              <source src="/showcase/ammqr-intro.mp4" type="video/mp4" />
              <source src="/showcase/ammqr-intro.webm" type="video/webm" />
            </video>
            <div className="cinema-chapters">
              {FILM_CHAPTERS.map((ch) => (
                <button
                  key={ch.label}
                  type="button"
                  className="cinema-chapter-btn"
                  onClick={() => seekChapter(ch.sec)}
                >
                  {ch.label}
                </button>
              ))}
            </div>
          </div>
        </div>
      )}

      {/* FULL 1920×1080 SCREENSHOT LIGHTBOX */}
      {lightboxIdx !== null && (
        <div
          className="cinema-modal-backdrop"
          role="dialog"
          aria-modal="true"
          aria-label="1920x1080 OS Screenshot Lightbox"
          onClick={() => setLightboxIdx(null)}
        >
          <div className="cinema-modal-box lightbox-box" onClick={(e) => e.stopPropagation()}>
            <div className="cinema-modal-head">
              <div className="mono">
                {ALL_TOUR_SHOTS[lightboxIdx].label} · {ALL_TOUR_SHOTS[lightboxIdx].badge} (
                {lightboxIdx + 1}/{ALL_TOUR_SHOTS.length})
              </div>
              <div style={{ display: 'flex', gap: 8 }}>
                <button
                  type="button"
                  className="cinema-modal-close"
                  onClick={() =>
                    setLightboxIdx(
                      (lightboxIdx - 1 + ALL_TOUR_SHOTS.length) % ALL_TOUR_SHOTS.length,
                    )
                  }
                  aria-label="Previous screenshot"
                >
                  <ChevronLeft size={18} />
                </button>
                <button
                  type="button"
                  className="cinema-modal-close"
                  onClick={() => setLightboxIdx((lightboxIdx + 1) % ALL_TOUR_SHOTS.length)}
                  aria-label="Next screenshot"
                >
                  <ChevronRight size={18} />
                </button>
                <button
                  type="button"
                  className="cinema-modal-close"
                  onClick={() => setLightboxIdx(null)}
                  aria-label="Close lightbox"
                >
                  <X size={18} />
                </button>
              </div>
            </div>
            <img
              src={ALL_TOUR_SHOTS[lightboxIdx].src}
              alt={ALL_TOUR_SHOTS[lightboxIdx].caption}
              className="lightbox-img"
            />
            <div className="tour-shot-caption">{ALL_TOUR_SHOTS[lightboxIdx].caption}</div>
          </div>
        </div>
      )}
    </>
  );
};
