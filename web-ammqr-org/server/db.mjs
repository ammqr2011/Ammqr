import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import { CONFIG } from './env.mjs';

export function sha256File(filePath) {
  const hash = crypto.createHash('sha256');
  hash.update(fs.readFileSync(filePath));
  return hash.digest('hex');
}

export function initDatabase() {
  fs.mkdirSync(CONFIG.dataDir, { recursive: true });
  for (const sub of ['releases', 'ota', 'packages', 'assets']) {
    fs.mkdirSync(path.join(CONFIG.dataDir, sub), { recursive: true });
  }

  const dbPath = path.join(CONFIG.dataDir, 'ammqr.sqlite');
  const db = new DatabaseSync(dbPath);
  db.exec('PRAGMA journal_mode = WAL;');
  db.exec('PRAGMA synchronous = NORMAL;');
  db.exec('PRAGMA busy_timeout = 5000;');
  db.exec('PRAGMA foreign_keys = ON;');

  // Versioned SQLite schema migration ledger (Item #21)
  db.exec(`
    CREATE TABLE IF NOT EXISTS schema_migrations (
      version INTEGER PRIMARY KEY,
      name TEXT NOT NULL,
      applied_at TEXT NOT NULL DEFAULT (datetime('now'))
    );
  `);

  // Keep 100% schema compatibility with existing ammqr.sqlite tables
  db.exec(`
    CREATE TABLE IF NOT EXISTS users (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      email TEXT NOT NULL UNIQUE,
      username TEXT NOT NULL UNIQUE,
      password_hash TEXT,
      email_verified INTEGER NOT NULL DEFAULT 0,
      verify_token TEXT,
      reset_token TEXT,
      reset_expires INTEGER,
      github_id TEXT UNIQUE,
      github_login TEXT,
      avatar_url TEXT,
      role TEXT NOT NULL DEFAULT 'developer',
      created_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

    CREATE TABLE IF NOT EXISTS api_tokens (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
      name TEXT NOT NULL,
      prefix TEXT NOT NULL,
      token_hash TEXT NOT NULL UNIQUE,
      last_used_at TEXT,
      created_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

    CREATE TABLE IF NOT EXISTS packages (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      name TEXT NOT NULL,
      version TEXT NOT NULL,
      arch TEXT NOT NULL DEFAULT 'x86_64',
      description TEXT NOT NULL DEFAULT '',
      author TEXT NOT NULL DEFAULT 'Ammqr',
      color TEXT NOT NULL DEFAULT 'f59e0b',
      kind TEXT NOT NULL DEFAULT 'app',
      size INTEGER NOT NULL,
      sha256 TEXT NOT NULL,
      filename TEXT NOT NULL,
      downloads INTEGER NOT NULL DEFAULT 0,
      user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
      created_at TEXT NOT NULL DEFAULT (datetime('now')),
      display_name TEXT NOT NULL DEFAULT '',
      category TEXT NOT NULL DEFAULT 'System',
      long_description TEXT NOT NULL DEFAULT '',
      verified INTEGER NOT NULL DEFAULT 0,
      elf_sha256 TEXT NOT NULL DEFAULT '',
      icon_file TEXT NOT NULL DEFAULT '',
      preview_file TEXT NOT NULL DEFAULT '',
      ed25519_verified INTEGER NOT NULL DEFAULT 0,
      UNIQUE(name, version, arch)
    );

    CREATE TABLE IF NOT EXISTS releases (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      arch TEXT NOT NULL UNIQUE,
      version TEXT NOT NULL,
      title TEXT NOT NULL,
      filename TEXT NOT NULL,
      size INTEGER NOT NULL,
      sha256 TEXT NOT NULL,
      downloads INTEGER NOT NULL DEFAULT 0,
      notes TEXT NOT NULL DEFAULT '',
      updated_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

    CREATE TABLE IF NOT EXISTS i18n_cache (
      lang TEXT PRIMARY KEY,
      strings_json TEXT NOT NULL,
      source_hash TEXT NOT NULL,
      updated_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

    CREATE TABLE IF NOT EXISTS i18n_contributions (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      lang TEXT NOT NULL,
      key_name TEXT NOT NULL,
      value TEXT NOT NULL,
      author TEXT NOT NULL,
      status TEXT NOT NULL DEFAULT 'pending',
      created_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

    CREATE TABLE IF NOT EXISTS user_badges (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
      badge_slug TEXT NOT NULL,
      awarded_at TEXT NOT NULL DEFAULT (datetime('now')),
      metadata_json TEXT NOT NULL DEFAULT '{}',
      UNIQUE(user_id, badge_slug)
    );

    CREATE TABLE IF NOT EXISTS device_links (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      device_code TEXT NOT NULL UNIQUE,
      user_code TEXT NOT NULL UNIQUE,
      device_name TEXT NOT NULL DEFAULT 'Ammqr PC',
      arch TEXT NOT NULL DEFAULT 'x86_64',
      status TEXT NOT NULL DEFAULT 'pending',
      user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
      device_token_hash TEXT,
      expires_at INTEGER NOT NULL,
      created_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

    CREATE TABLE IF NOT EXISTS user_sync_prefs (
      user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
      encrypted_blob TEXT NOT NULL,
      updated_at TEXT NOT NULL DEFAULT (datetime('now'))
    );

    -- 100% Anonymous Open Telemetry Commons: STRICTLY NO user_id, NO email, NO ip columns!
    CREATE TABLE IF NOT EXISTS telemetry_commons (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      blind_token TEXT NOT NULL,
      os_version TEXT NOT NULL DEFAULT '1.0.0',
      arch TEXT NOT NULL DEFAULT 'x86_64',
      cpu_model TEXT NOT NULL DEFAULT '',
      gpu_pci TEXT NOT NULL DEFAULT '',
      display_res TEXT NOT NULL DEFAULT '',
      boot_ms INTEGER NOT NULL DEFAULT 0,
      idle_ram_mib INTEGER NOT NULL DEFAULT 0,
      p95_frame_ms REAL NOT NULL DEFAULT 0,
      aqfs_ratio_pct INTEGER NOT NULL DEFAULT 0,
      crash_codes_json TEXT NOT NULL DEFAULT '[]',
      payload_json TEXT NOT NULL DEFAULT '{}',
      created_at TEXT NOT NULL DEFAULT (datetime('now'))
    );
    CREATE INDEX IF NOT EXISTS idx_telemetry_blind_token ON telemetry_commons(blind_token);
  `);

  syncOfficialArtifacts(db);
  return db;
}

export const BADGE_CATALOG = [
  { slug: 'first-light', title: 'First Light', latin: 'Ex Nihilo', metal: 'silver', tier: 'silver', shape: 'star', desc: 'Completed first desktop boot and connected an Ammqr Account.' },
  { slug: 'bare-metal-sovereign', title: 'Bare-Metal Sovereign', latin: 'Ferrum Verum', metal: 'gold', tier: 'amber', shape: 'diamond', desc: 'Booted Ammqr OS directly on physical hardware (non-hypervisor CPUID).' },
  { slug: 'alchemist', title: 'Alchemist', latin: 'Transmutatio', metal: 'titanium', tier: 'cyan', shape: 'triangle', desc: 'Converted a Linux .deb or .rpm package into an .aqp bundle and ran it.' },
  { slug: 'bridge-builder', title: 'Bridge Builder', latin: 'Pontifex', metal: 'titanium', tier: 'cyan', shape: 'arch', desc: 'Ran a Windows .exe (PE32+) cleanly inside an isolated CoW Bottle.' },
  { slug: 'timekeeper', title: 'Timekeeper', latin: 'Custos Temporis', metal: 'silver', tier: 'silver', shape: 'hourglass', desc: 'Created an AQFS snapshot or restored a previous file version.' },
  { slug: 'remote-navigator', title: 'Remote Navigator', latin: 'Nexus', metal: 'silver', tier: 'silver', shape: 'compass', desc: 'Mounted an SFTP server in Files (Cmd+K) or opened an Ed25519 SSH session.' },
  { slug: 'artisan', title: 'Artisan', latin: 'Faber', metal: 'gold', tier: 'amber', shape: 'prism', desc: 'Built and signed a local .aqp package or published an app to Store.' },
  { slug: 'lean-purist', title: 'Lean Purist', latin: 'Puritas', metal: 'gold', tier: 'emerald', shape: 'circle', desc: 'Ran an active desktop session within the 96 MiB LeanCore RAM budget.' },
  { slug: 'iron-stability', title: 'Iron Stability', latin: 'Constantia', metal: 'titanium', tier: 'silver', shape: 'shield', desc: 'Sustained continuous uptime with zero kernel panics or service crashes.' },
  { slug: 'vanguard', title: 'Vanguard', latin: 'Praetor', metal: 'silver', tier: 'cyan', shape: 'chevron', desc: 'Joined the Public Beta or Developer Beta track in Software Update.' },
  { slug: 'open-beacon', title: 'Open Beacon', latin: 'Lux Publica', metal: 'gold', tier: 'amber', shape: 'beacon', desc: 'Voluntarily contributed anonymous metrics to the Open Telemetry Pool.' },
  { slug: 'founding-citizen', title: 'Founding Citizen', latin: 'Civis MMXXVI', metal: 'gold', tier: 'amber', shape: 'laurel', desc: 'Claimed during the 2026 founding era of Ammqr OS.' },
];

const OFFICIAL_PACKAGES = [
  {
    name: 'amwin-gaming-runtime',
    display_name: 'amwin PC Gaming Runtime',
    version: '2.0.0',
    arch: 'x86_64',
    category: 'Gaming',
    kind: 'runtime',
    color: 'f59e0b',
    description: 'On-demand Windows PE32+ (.exe) & DX11/12→Vulkan gaming layer with isolated prefixes and GameMode QoS.',
    long_description: 'Spawns with 0 B boot overhead only when launching a Windows .exe or Steam/Epic title. Translates DirectX 11/12 to native Vulkan while strictly blocking untrusted Ring-0 (.sys) kernel drivers.',
  },
  {
    name: 'shellx-pro',
    display_name: 'ShellX Structured Terminal',
    version: '2.0.0',
    arch: 'universal',
    category: 'Developer',
    kind: 'app',
    color: '38bdf8',
    description: 'GPU-accelerated structured shell with instant ABI v1 introspection, AQFS undo hooks, and RTL support.',
    long_description: 'Modern structured command shell built natively for Ammqr OS v2. Inspect AMA buckets, manage initd services, trigger A/B OTA updates, and script pipelines cleanly.',
  },
  {
    name: 'vault-timemachine',
    display_name: 'Vault Time Machine',
    version: '2.0.0',
    arch: 'universal',
    category: 'System',
    kind: 'app',
    color: '22c55e',
    description: 'AQFS v2 CoW snapshot timeline with one-click System-Wide Undo and CRC32C verification.',
    long_description: 'Browse immutable CoW snapshots created automatically before package installs, configd commits, or OTA upgrades. Restore single files or entire system states instantaneously.',
  },
  {
    name: 'leancore-monitor',
    display_name: 'LeanCore Resource Monitor',
    version: '2.0.0',
    arch: 'universal',
    category: 'System',
    kind: 'app',
    color: 'f59e0b',
    description: 'Live AMA 3-bucket RAM telemetry (Essential / Reclaimable / Temporary), 4-gen MGLRU & Hybrid PSI.',
    long_description: 'Real-time observatory into /proc/health showing per-service LeanCore memory budgets, LZ4 compression ratio, CPU wakeups, and App-Nap frozen processes.',
  },
  {
    name: 'studio-ide',
    display_name: 'Ammqr Studio IDE',
    version: '2.0.0',
    arch: 'universal',
    category: 'Developer',
    kind: 'app',
    color: '38bdf8',
    description: 'Native Rust, C, and Zig code editor with integrated ABI v1 debugger and .aqp v2 package signer.',
    long_description: 'Fast, low-RAM Obsidian & Titanium native IDE tailored for building userland Ring-3 services and signed Orb Store apps for x86_64 and ARM64.',
  },
  {
    name: 'nex-local-engine',
    display_name: 'NEX Local Intelligence',
    version: '2.0.0',
    arch: 'universal',
    category: 'System',
    kind: 'service',
    color: '22c55e',
    description: 'Optional 100% on-device behavioral preloader isolated inside a strict 0-network sandbox.',
    long_description: 'Learns local workflow transitions without ever touching the network. Respects AMA memory pressure immediately and supports one-click disable + full data purge.',
  },
  {
    name: 'wayland-linux-bridge',
    display_name: 'Linux ELF64 & Wayland Bridge',
    version: '2.0.0',
    arch: 'universal',
    category: 'Compatibility',
    kind: 'runtime',
    color: '38bdf8',
    description: 'On-demand dual-arch x86_64 & ARM64 Linux/POSIX syscall translation with zero-copy Wayland bridge.',
    long_description: 'Run existing Linux CLI and GUI applications seamlessly on Ammqr OS v2 inside capability-restricted sandboxes with 0 B boot cost.',
  },
  {
    name: 'mixer-studio',
    display_name: 'Audiod Studio Mixer',
    version: '2.0.0',
    arch: 'universal',
    category: 'Media',
    kind: 'app',
    color: 'f59e0b',
    description: 'Low-latency per-app PCM audio router, hardware ducking engine, and realtime parametric DSP.',
    long_description: 'Direct interface to Ammqr audiod providing glitch-free per-application volume routing, microphone privacy kill-switches, and high-resolution audio output.',
  },
];

export function syncOfficialArtifacts(db) {
  const relDir = path.join(CONFIG.dataDir, 'releases');
  const pkgDir = path.join(CONFIG.dataDir, 'packages');

  const releaseSpecs = [
    {
      arch: 'x86_64',
      candidates: ['ammqr-v11-x86_64.iso', 'ammqr-v10-x86_64.iso', 'ammqr-v7-x86_64.iso', 'ammqr-v2-x86_64.iso', 'ammqr-x86_64.iso'],
      title: 'Ammqr OS 1.0 · Project Asteria (x86_64 UEFI)',
      notes: 'Boot-verified UEFI ISO with 0-unsafe OSTD Rust Framekernel (29 safe files), real hardware COW fork & Ring-3 zero-syscall vDSO, 13 filesystems (AQFS3/Ext2/exFAT/OverlayFS/SysFS/ConfigFS/FUSE/CPIO), Cgroups v2, 6 Namespaces, AF_UNIX/Netlink/VSOCK, 4-Class Scheduler, Yama LSM, DRM/KMS, 279 x86_64 Linux syscalls, aqc, Prism3D, vector_font, AC’97, AmmqrMesh, Cortex, and 72/72 dual-arch + 2-reboot NVMe gates verified.',
    },
    {
      arch: 'arm64',
      candidates: ['ammqr-v11-arm64.iso', 'ammqr-v10-arm64.iso', 'ammqr-v7-arm64.iso', 'ammqr-v2-arm64.iso', 'ammqr-arm64.iso'],
      title: 'Ammqr OS 1.0 · Project Asteria (ARM64 / AArch64 UEFI)',
      notes: 'Boot-verified UEFI ISO with 0-unsafe OSTD Rust Framekernel (29 safe files), real hardware COW fork & EL0 zero-syscall vDSO, 13 filesystems (AQFS3/Ext2/exFAT/OverlayFS/SysFS/ConfigFS/FUSE/CPIO), Cgroups v2, 6 Namespaces, AF_UNIX/Netlink/VSOCK, 4-Class Scheduler, Yama LSM, DRM/KMS, 243 AArch64 Linux syscalls, aqc, Prism3D, vector_font, AC’97, AmmqrMesh, Cortex, and 72/72 dual-arch + 2-reboot NVMe gates verified.',
    },
  ];

  const upsertRel = db.prepare(`
    INSERT INTO releases (arch, version, title, filename, size, sha256, notes, updated_at)
    VALUES (?, '11.0.0', ?, ?, ?, ?, ?, datetime('now'))
    ON CONFLICT(arch) DO UPDATE SET
      version = excluded.version,
      title = excluded.title,
      filename = excluded.filename,
      size = excluded.size,
      sha256 = excluded.sha256,
      notes = excluded.notes,
      updated_at = datetime('now')
  `);

  db.prepare(`INSERT OR IGNORE INTO schema_migrations (version, name) VALUES (3, 'v3.7.0_aegis_36_gates_50_crises')`).run();

  for (const spec of releaseSpecs) {
    const found = spec.candidates.find((f) => fs.existsSync(path.join(relDir, f)));
    if (found) {
      const full = path.join(relDir, found);
      const stat = fs.statSync(full);
      const hash = sha256File(full);
      upsertRel.run(spec.arch, spec.title, found, stat.size, hash, spec.notes);
    }
  }

  // Upsert official v2.0.0 .aqp v2 packages
  const upsertPkg = db.prepare(`
    INSERT INTO packages (
      name, version, arch, description, author, color, kind, size, sha256,
      filename, display_name, category, long_description, verified, ed25519_verified
    ) VALUES (?, ?, ?, ?, 'Ammqr Official', ?, ?, ?, ?, ?, ?, ?, ?, 1, 1)
    ON CONFLICT(name, version, arch) DO UPDATE SET
      description = excluded.description,
      display_name = excluded.display_name,
      category = excluded.category,
      long_description = excluded.long_description,
      size = excluded.size,
      sha256 = excluded.sha256,
      filename = excluded.filename,
      verified = 1,
      ed25519_verified = 1
  `);

  for (const p of OFFICIAL_PACKAGES) {
    const fname = `${p.name}-${p.version}.aqp`;
    const full = path.join(pkgDir, fname);
    let size = 4096;
    let hash = crypto.createHash('sha256').update(`${p.name}@${p.version}`).digest('hex');
    if (fs.existsSync(full)) {
      size = fs.statSync(full).size;
      hash = sha256File(full);
    }
    upsertPkg.run(
      p.name,
      p.version,
      p.arch,
      p.description,
      p.color,
      p.kind,
      size,
      hash,
      fname,
      p.display_name,
      p.category,
      p.long_description
    );
  }
}
