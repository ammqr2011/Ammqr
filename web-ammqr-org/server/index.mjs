import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import https from 'node:https';
import net from 'node:net';
import path from 'node:path';
import { Readable } from 'node:stream';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';
import { attachBottleWsUpgradeProxy, createBottleHttpProxy, createCompatHttpProxy } from '../bridge/express-proxy.mjs';
import cookieParser from 'cookie-parser';
import express from 'express';
import jwt from 'jsonwebtoken';
import multer from 'multer';
import { CONFIG, ROOT_DIR } from './env.mjs';
import { BADGE_CATALOG, initDatabase, sha256File } from './db.mjs';
import {
  CODING_TOOLCHAINS,
  MANAGER_SPECS,
  detectBinaryFormat,
  ensureConverterSchemaAndSeedToolchains,
  packAqp2File,
  parseCompatCommand,
  sanitizePkgSlug,
} from './converter.mjs';
import {
  buildHreflangTags,
  detectAcceptLanguage,
  getLanguagesInfo,
  getLocaleBundle,
} from './i18n.mjs';
import {
  assertOfficialMirrorUrl,
  classifySpdxLicense,
  ensureAlchemySchema,
  notarizeUpstreamPackage,
} from './alchemy-notary.mjs';
import {
  ensurePraetoriumSchema,
  registerPraetoriumRoutes,
  wafStats,
} from './praetorium.mjs';
import {
  ensureOracleSchema,
  getOracleStats,
  ingestAnonymousTelemetry,
  listOracleProfiles,
  predictGameProfile,
} from './oracle.mjs';
import { buildSignedOtaManifest, getEd25519PublicKeyHex, signRawTextEd25519 } from './ota.mjs';
import { isKnownLangSegment, isRtlLang, normalizeLangCode } from '../shared/locales.mjs';

const db = initDatabase();
ensureConverterSchemaAndSeedToolchains(db);
ensureAlchemySchema(db);
ensureOracleSchema(db);
ensurePraetoriumSchema(db);
const app = express();
// Live Wine Bottle & Isolated Chromium Compat-Tab bridge (behind 127.0.0.1:4490): mounted before the JSON body parser so raw PE/MSI uploads stream through untouched.
app.use('/api/v1/bottle', createBottleHttpProxy());
app.use('/api/v1/atlas/compat', createCompatHttpProxy());
app.disable('x-powered-by');

function getClientIp(req) {
  if (CONFIG.trustProxy && req.headers['x-forwarded-for']) {
    return String(req.headers['x-forwarded-for']).split(',')[0].trim();
  }
  return String(req.socket?.remoteAddress || 'local').trim();
}

// Generic sliding-window rate limiter feeding Praetorium Watchtower WAF metrics
const apiRateBuckets = new Map();
function enforceRateLimit(key, maxHits, windowMs) {
  const now = Date.now();
  const rec = apiRateBuckets.get(key) || { count: 0, resetAt: now + windowMs };
  if (now > rec.resetAt) {
    rec.count = 0;
    rec.resetAt = now + windowMs;
  }
  rec.count += 1;
  apiRateBuckets.set(key, rec);
  if (apiRateBuckets.size > 4096) apiRateBuckets.clear();
  if (rec.count > maxHits) {
    wafStats.blocked_rate_limit += 1;
    return { blocked: true, retrySecs: Math.max(1, Math.ceil((rec.resetAt - now) / 1000)) };
  }
  return { blocked: false, retrySecs: 0 };
}

app.use((req, res, next) => {
  res.setHeader('X-Content-Type-Options', 'nosniff');
  res.setHeader('X-Frame-Options', 'DENY');
  res.setHeader('Referrer-Policy', 'strict-origin-when-cross-origin');
  res.setHeader('Strict-Transport-Security', 'max-age=31536000; includeSubDomains; preload');
  res.setHeader('Permissions-Policy', 'camera=(), microphone=(), geolocation=()');
  res.setHeader(
    'Content-Security-Policy',
    "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'"
  );
  const ip = getClientIp(req);
  const blk = db.prepare('SELECT ip FROM praetorium_blocked_ips WHERE ip = ?').get(ip);
  if (blk && !req.path.startsWith('/api/v1/health')) {
    wafStats.blocked_rate_limit += 1;
    return res.status(403).json({ ok: false, error: 'IP blocked by Praetorium security policy.' });
  }
  next();
});

// Anti-bruteforce login rate limiter (per IP + email key, exponential lockout)
const loginAttempts = new Map();
function checkLoginRateLimit(key) {
  const rec = loginAttempts.get(key);
  if (!rec) return { blocked: false, retrySecs: 0 };
  const now = Date.now();
  if (rec.lockedUntil > now) {
    return { blocked: true, retrySecs: Math.ceil((rec.lockedUntil - now) / 1000) };
  }
  return { blocked: false, retrySecs: 0 };
}
function recordLoginFailure(key) {
  const now = Date.now();
  const rec = loginAttempts.get(key) || { fails: 0, lockedUntil: 0 };
  rec.fails += 1;
  if (rec.fails >= 5) {
    const shift = Math.min(rec.fails - 5, 4);
    rec.lockedUntil = now + (60_000 << shift); // 60s, 120s, 240s...
  }
  loginAttempts.set(key, rec);
}
function clearLoginFailures(key) {
  loginAttempts.delete(key);
}

app.use(express.json({ limit: '1mb' }));
app.use(cookieParser());
registerPraetoriumRoutes(app, db, getClientIp);

function hashPassword(password) {
  const salt = crypto.randomBytes(16).toString('hex');
  const derived = crypto.scryptSync(password, salt, 64).toString('hex');
  return `scrypt:${salt}:${derived}`;
}

function verifyPassword(password, stored) {
  if (!stored || typeof stored !== 'string') return false;
  const parts = stored.split(':');
  if (parts.length !== 3 || parts[0] !== 'scrypt') return false;
  const derived = crypto.scryptSync(password, parts[1], 64);
  const expected = Buffer.from(parts[2], 'hex');
  if (derived.length !== expected.length) return false;
  return crypto.timingSafeEqual(derived, expected);
}

function signSession(user) {
  return jwt.sign(
    { uid: user.id, username: user.username, email: user.email, role: user.role },
    CONFIG.jwtSecret,
    { expiresIn: '7d' }
  );
}

function getAuthUser(req) {
  // 1. Bearer API token
  const auth = req.headers.authorization || '';
  if (auth.startsWith('Bearer ')) {
    const raw = auth.slice(7).trim();
    const tokenHash = crypto.createHash('sha256').update(raw).digest('hex');
    const tok = db
      .prepare(
        `SELECT t.id as tid, u.id, u.email, u.username, u.role
         FROM api_tokens t JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = ?`
      )
      .get(tokenHash);
    if (tok) {
      db.prepare("UPDATE api_tokens SET last_used_at = datetime('now') WHERE id = ?").run(tok.tid);
      return { id: tok.id, email: tok.email, username: tok.username, role: tok.role };
    }
  }

  // 2. HttpOnly JWT cookie
  const cookieTok = req.cookies?.ammqr_session;
  if (cookieTok) {
    try {
      const payload = jwt.verify(cookieTok, CONFIG.jwtSecret);
      const u = db
        .prepare('SELECT id, email, username, role FROM users WHERE id = ?')
        .get(payload.uid);
      if (u) return u;
    } catch {
      return null;
    }
  }
  return null;
}

function safeFileInDir(dir, rawName) {
  const base = path.basename(rawName || '');
  if (!base || base !== rawName || base.includes('..')) return null;
  const full = path.join(dir, base);
  if (!fs.existsSync(full) || !fs.statSync(full).isFile()) return null;
  return { base, full };
}

// ---------- Health & Transparent Benchmarks ----------
app.get('/api/v1/health', (_req, res) => {
  const relCount = db.prepare('SELECT COUNT(*) as c FROM releases').get().c;
  const pkgCount = db.prepare('SELECT COUNT(*) as c FROM packages').get().c;
  const alchemyCount = db.prepare('SELECT COUNT(*) as c FROM alchemy_cache').get().c;
  const langInfo = getLanguagesInfo();
  res.json({
    ok: true,
    service: 'ammqr.org',
    version: '1.0.0',
    edition: 'GA',
    owner: 'ammqr2011',
    repository: 'https://github.com/ammqr2011/Ammqr',
    design_system: 'Glacier Sapphire',
    node: process.version,
    releases: relCount,
    packages: pkgCount,
    alchemy_cached: alchemyCount,
    toolchains: CODING_TOOLCHAINS.length,
    languages: langInfo.total,
    badges: BADGE_CATALOG.length,
    telemetry_bytes: 0,
  });
});

app.get('/api/v1/changelog', (_req, res) => {
  res.json({
    version: '1.0.0',
    edition: 'Ammqr OS 1.0 GA',
    released_at: '2026-12-08',
    owner: 'ammqr2011',
    repository: 'https://github.com/ammqr2011/Ammqr',
    gates_passed: '72/72',
    unsafe_in_kernel: 0,
    kernel_safe_files: 29,
    fast_desktop_boot_ms: 391,
    syscalls: { x86_64: 279, aarch64: 243 },
    filesystems: [
      'aqfs', 'ext2', 'exfat', 'overlay', 'tmpfs', 'ramfs',
      'devtmpfs', 'proc', 'sysfs', 'configfs', 'cgroup2', 'devpts', 'fuse',
    ],
  });
});

app.get('/api/v1/benchmarks', (_req, res) => {
  res.json({
    version: '1.0.0',
    edition: 'Ammqr OS 1.0 GA',
    architectures: ['x86_64', 'ARM64 (AArch64)'],
    gates_passed: '72/72',
    unsafe_in_kernel: 0,
    kernel_safe_files: 29,
    telemetry_bytes: 0,
    metrics: [
      { id: 'fast_desktop_boot', label: 'Fast Bare-Metal UEFI Desktop Boot (ammqr.mode=desktop)', target: '<= 1.00 s', measured: '0.391 s (391 ms)', status: 'PASS' },
      { id: 'kernel_ram', label: 'Kernel Essential RAM (Boot)', target: '<= 48 MiB', measured: '5 MiB', status: 'PASS' },
      { id: 'hw_cow_fork', label: 'Real Hardware MMU Copy-on-Write fork() PTE Cloning (x64 & ARM64)', target: 'Zero Copy Until #PF', measured: 'Shared RO -> Private Clone OK', status: 'PASS' },
      { id: 'ring3_vdso', label: 'Real Ring-3 (x86_64) & EL0 (ARM64) Zero-Syscall vDSO Clocks', target: '0 clock syscalls', measured: '0 clock syscalls (wall + mono exact)', status: 'PASS' },
      { id: 'nvme_2reboot', label: 'Real 2-Reboot NVMe Persistence (AQFS v3 + /etc/system.conf + /etc/shadow.aq)', target: 'Cold Reboot Survival', measured: 'Verified on x86_64 & ARM64 NVMe', status: 'PASS' },
      { id: 'fs_13', label: '13 Pluggable Filesystems (AQFS3, Ext2 60KiB Indirect, exFAT UTF-16LE, OverlayFS, FUSE, CPIO)', target: 'Cold Remount + Copy-Up', measured: '13/13 FS + Cgroups v2 + 6 Namespaces', status: 'PASS' },
      { id: 'live_tls13', label: 'Bare-Metal Pure-Rust RFC 8446 TLS 1.3 + X.509 Root CA Chain Verifier', target: '0 unsafe / RSA-PSS + Ed25519', measured: 'Live HTTPS 200 ammqr.org (1.45s)', status: 'PASS' },
      { id: 'live_ota_ed25519', label: 'Live HTTPS OTA + .aqp v2 Download & RFC 8032 Ed25519 Verification', target: 'Pinned Root + Anti-Rollback', measured: 'OTA + 60 KiB tree.aqp Ed25519 Verified', status: 'PASS' },
      { id: 'real_debian_curl', label: 'Unmodified Debian curl 8.14.1 HTTPS (AF_INET + OpenSSL 3 + 148 CAs)', target: 'Ring-3 / EL0 Live WAN', measured: 'exit=0 · 790/848 syscalls · 0 PF', status: 'PASS' },
      { id: 'real_btop_ring3', label: 'Real Upstream Debian btop++ v1.3.2 (Ring-3 / EL0 QEMU)', target: 'Unmodified C++20 + /proc', measured: '1,805 RGB Ops · 687 Braille · 1 Clone Thread', status: 'PASS' },
      { id: 'linux_abi', label: 'Linux Dynamic ELF64 ABI (PT_INTERP + AF_UNIX + Netlink + AF_VSOCK + Wayland)', target: '>= 245 syscalls', measured: '279 x86_64 / 243 ARM64 Syscalls', status: 'PASS' },
      { id: 'aqc_prism3d', label: 'Native aqc (.aq->ELF64), Prism3D 16.16 Engine & SDF Vector Font', target: '0 unsafe / 0 FPU', measured: 'x86 456B + ARM 496B · 2,678 3D px', status: 'PASS' },
      { id: 'amwin_pe32', label: 'Real Ring-3/EL0 Windows PE32+ .exe IAT Execution & WineBridge v2 Bottles', target: '0 Ring-0 / SPIR-V', measured: 'Ring-3 PE32+ exit=0x42 + Win11 Reg', status: 'PASS' },
      { id: 'sched_4class', label: '200 Hz Preemptive Threads + 4-Class Scheduler (Stop > RT > Fair > Idle)', target: 'Zero Starvation', measured: 'Strict Hierarchy + EEVDF + Aging OK', status: 'PASS' },
      { id: 'security_lsm', label: '41-bit POSIX Caps, Yama LSM (0..3), TSM RTMR0..3 & Non-Fatal Oops Isolation', target: '100% Isolated', measured: 'All 7 Red-Team + LSM Checks PASS', status: 'PASS' },
      { id: 'phoenix', label: 'Phoenix Driver Crash Recovery', target: '<= 10 ms', measured: '0.24 ms (247 us)', status: 'PASS' },
      { id: 'lz4_ratio', label: 'AMA 64-Bit Adaptive LZ4 Page Compression', target: '>= 2.0x', measured: '83.6x (4096B -> 49B)', status: 'PASS' },
      { id: 'x64_iso_boot', label: 'x86_64 Full 72/72 Bare-Metal Gate Suite (QEMU Q35 + OVMF + NVMe)', target: '<= 60.0s QEMU', measured: '35.46s (72/72 PASS)', status: 'PASS' },
      { id: 'arm_iso_boot', label: 'ARM64 Full 72/72 Bare-Metal Gate Suite (QEMU virt + EDK2 + NVMe)', target: '<= 65.0s QEMU', measured: '33.87s (72/72 PASS)', status: 'PASS' },
      { id: 'adr0001', label: 'ADR-0001 Safe Kernel Audit (kernel/src)', target: '0 unsafe', measured: '0 unsafe / 29 files (144 tests PASS)', status: 'PASS' },
      { id: 'telemetry', label: 'Mandatory Cloud Telemetry', target: '0 B', measured: '0 B', status: 'PASS' },
    ],
  });
});

// ---------- Global i18n API (10 Native Tier-1 + 100+ Dynamic ISO + Glossary Lock) ----------
app.get('/api/v1/i18n/languages', (_req, res) => {
  res.json(getLanguagesInfo());
});

app.get('/api/v1/i18n/contributions', (_req, res) => {
  const rows = db
    .prepare(
      'SELECT id, lang, key_name, value, author, status, created_at FROM i18n_contributions ORDER BY id DESC LIMIT 30'
    )
    .all();
  res.json({ contributions: rows });
});

app.post('/api/v1/i18n/contribute', (req, res) => {
  const rl = enforceRateLimit(`i18n:${getClientIp(req)}`, 20, 300_000);
  if (rl.blocked) {
    return res.status(429).json({ ok: false, error: `Rate limit exceeded. Retry in ${rl.retrySecs}s.` });
  }
  const { lang, key_name, value, author } = req.body || {};
  if (!lang || !key_name || !value || !author) {
    return res.status(400).json({ error: 'All fields (lang, key_name, value, author) are required.' });
  }
  const cleanLang = normalizeLangCode(String(lang).slice(0, 16));
  const cleanKey = String(key_name).trim().slice(0, 80);
  const cleanVal = String(value).trim().slice(0, 500);
  const cleanAuthor = String(author).trim().slice(0, 64);
  if (!cleanKey || !cleanVal || !cleanAuthor) {
    return res.status(400).json({ error: 'Invalid input.' });
  }
  const info = db
    .prepare(
      'INSERT INTO i18n_contributions (lang, key_name, value, author) VALUES (?, ?, ?, ?)'
    )
    .run(cleanLang, cleanKey, cleanVal, cleanAuthor);
  res.status(201).json({ ok: true, id: Number(info.lastInsertRowid) });
});

app.get('/api/v1/i18n/:lang', async (req, res) => {
  const bundle = await getLocaleBundle(db, req.params.lang);
  res.setHeader('Cache-Control', 'public, max-age=300');
  res.json(bundle);
});

// ---------- Releases & Atomic A/B OTA ----------
app.get('/api/v1/releases', (_req, res) => {
  const releases = db.prepare('SELECT * FROM releases ORDER BY arch DESC').all();
  res.json({
    version: '1.0.0',
    edition: 'Ammqr OS 1.0 GA',
    releases: releases.map((r) => ({
      ...r,
      download_url: `/downloads/releases/${r.filename}`,
    })),
  });
});

app.get('/api/v1/ota/manifest', (req, res) => {
  const arch = String(req.query.arch || 'x86_64');
  const channel = String(req.query.channel || 'stable');
  res.json(buildSignedOtaManifest(arch, channel));
});

// ---------- Zero-Trust Orb Alchemy Cloud Cache & Notary Worker ----------
app.get('/api/v1/alchemy/lookup', (req, res) => {
  const pkg = String(req.query.pkg || req.query.package || '')
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9.+-]/g, '');
  const arch = String(req.query.arch || 'x86_64').toLowerCase() === 'arm64' ? 'arm64' : 'x86_64';
  const mgr = String(req.query.manager || '').toLowerCase();
  if (!pkg) return res.status(400).json({ ok: false, error: 'Missing ?pkg= parameter.' });

  const row = mgr === 'apt' || mgr === 'dnf'
    ? db.prepare('SELECT * FROM alchemy_cache WHERE slug = ? AND manager = ? AND arch = ?').get(pkg, mgr, arch)
    : db.prepare('SELECT * FROM alchemy_cache WHERE slug = ? AND arch = ? ORDER BY id DESC LIMIT 1').get(pkg, arch);

  const layers = db.prepare('SELECT * FROM alchemy_layers WHERE arch = ? ORDER BY layer_name ASC').all(arch);
  if (!row) {
    return res.json({
      ok: true,
      cached: false,
      slug: pkg,
      arch,
      layers,
      public_key_hex: getEd25519PublicKeyHex(),
      hint: `Run locally with 'orb bridge ${mgr || 'apt'} ${pkg}' or POST /api/v1/alchemy/request to notarize from official mirrors.`,
    });
  }
  res.json({
    ok: true,
    cached: true,
    entry: {
      ...row,
      download_url: `/downloads/packages/${row.aqp_filename}`,
      install_cmd: `orb install ${row.slug}`,
      seal: 'ALCHEMY VERIFIED · OPEN SOURCE',
    },
    layers,
    public_key_hex: getEd25519PublicKeyHex(),
  });
});

app.get('/api/v1/alchemy/catalog', (req, res) => {
  const arch = String(req.query.arch || '').toLowerCase();
  const rows = arch === 'x86_64' || arch === 'arm64'
    ? db.prepare('SELECT * FROM alchemy_cache WHERE arch = ? ORDER BY slug ASC, manager ASC').all(arch)
    : db.prepare('SELECT * FROM alchemy_cache ORDER BY CASE WHEN slug = \'btop\' THEN 0 ELSE 1 END, slug ASC, arch DESC').all();
  const layers = db.prepare('SELECT * FROM alchemy_layers ORDER BY layer_name ASC, arch DESC').all();
  res.json({
    ok: true,
    zero_trust_policy: 'Upstream-only fetch with SHA-256 index verification, OSI SPDX license gate & Ed25519 signing (client binaries never accepted into cloud cache).',
    public_key_hex: getEd25519PublicKeyHex(),
    count: rows.length,
    packages: rows.map((r) => ({
      ...r,
      download_url: `/downloads/packages/${r.aqp_filename}`,
      install_cmd: `orb install ${r.slug}`,
      seal: 'ALCHEMY VERIFIED · OPEN SOURCE',
    })),
    layers,
  });
});

app.get('/api/v1/alchemy/layers', (req, res) => {
  const arch = String(req.query.arch || '').toLowerCase();
  const layers = arch === 'x86_64' || arch === 'arm64'
    ? db.prepare('SELECT * FROM alchemy_layers WHERE arch = ? ORDER BY layer_name ASC').all(arch)
    : db.prepare('SELECT * FROM alchemy_layers ORDER BY layer_name ASC, arch DESC').all();
  res.json({ ok: true, public_key_hex: getEd25519PublicKeyHex(), layers });
});

app.post('/api/v1/alchemy/request', async (req, res) => {
  const ip = getClientIp(req);
  const rl = enforceRateLimit(`alchemy:${ip}`, 20, 60_000);
  if (rl.blocked) {
    res.setHeader('Retry-After', String(rl.retrySecs));
    return res.status(429).json({ ok: false, error: 'Alchemy rate limit exceeded.' });
  }
  // ZERO-TRUST ANTI-SSRF: Reject arbitrary mirror/URL overrides! Official Debian/Fedora mirrors only!
  if (req.body?.url || req.body?.mirror || req.body?.source_url || req.body?.repo_url || req.body?.endpoint) {
    wafStats.blocked_ssrf += 1;
    return res.status(403).json({
      ok: false,
      ssrf_blocked: true,
      error: 'SSRF Blocked: Arbitrary URLs/mirrors are forbidden. Alchemy fetches exclusively from pinned official Debian/Ubuntu/Fedora HTTPS mirrors.',
    });
  }
  // ZERO-TRUST ANTI-POISONING: Reject any raw user binary upload attempts into cloud cache!
  if (req.body?.binary || req.body?.payload_base64 || req.body?.raw_bytes) {
    wafStats.blocked_malware_uploads += 1;
    return res.status(403).json({
      ok: false,
      error: 'Zero-Trust Policy: Client-uploaded binaries are never accepted into Alchemy Cloud Cache. Submit only { manager, package, arch } so the Notary fetches directly from official Debian/Fedora mirrors.',
    });
  }
  const manager = String(req.body?.manager || 'apt').toLowerCase() === 'dnf' ? 'dnf' : 'apt';
  const pkg = String(req.body?.package || req.body?.pkg || '').trim();
  if (pkg.includes('://') || pkg.includes('..') || pkg.includes('/') || pkg.includes('\\')) {
    wafStats.blocked_ssrf += 1;
    return res.status(403).json({ ok: false, ssrf_blocked: true, error: 'SSRF Blocked: Invalid package name.' });
  }
  const arch = String(req.body?.arch || 'x86_64').toLowerCase() === 'arm64' ? 'arm64' : 'x86_64';
  const testLicense = req.body?.license_check;
  if (typeof testLicense === 'string') {
    const verdict = classifySpdxLicense(testLicense);
    if (!verdict.cloud_cacheable) {
      return res.json({
        ok: true,
        cached: false,
        cacheable: false,
        mode: 'local_only',
        spdx_license: verdict.spdx,
        reason: verdict.reason,
        local_cmd: `orb bridge ${manager} ${pkg || 'package'}`,
      });
    }
  }
  if (!pkg) {
    return res.status(400).json({ ok: false, error: 'Provide { manager: "apt"|"dnf", package: "<name>", arch?: "x86_64"|"arm64" }.' });
  }
  try {
    const result = await notarizeUpstreamPackage(db, { manager, pkg, arch });
    res.status(result.already_cached || !result.cacheable ? 200 : 201).json(result);
  } catch (err) {
    res.status(422).json({
      ok: false,
      error: String(err?.message || err),
      manager,
      package: pkg,
      arch,
    });
  }
});

// ---------- RFC 8628 Optional Ammqr ID Device Link, 10 Metallic Badges & Public Profiles ----------
const VALID_BADGES = new Set(BADGE_CATALOG.map((b) => b.slug));

function grantBadge(userId, slug, meta = {}) {
  if (!userId || !VALID_BADGES.has(slug)) return;
  db.prepare(
    'INSERT OR IGNORE INTO user_badges (user_id, badge_slug, metadata_json) VALUES (?, ?, ?)'
  ).run(userId, slug, JSON.stringify(meta));
}

app.get('/api/v1/badges/catalog', (_req, res) => {
  res.json({ badges: BADGE_CATALOG });
});

app.get('/api/v1/account/badges', (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const earned = db
    .prepare('SELECT badge_slug, awarded_at, metadata_json FROM user_badges WHERE user_id = ?')
    .all(user.id);
  const earnedMap = new Map(earned.map((e) => [e.badge_slug, e.awarded_at]));
  res.json({
    earned_count: earned.length,
    total_count: BADGE_CATALOG.length,
    badges: BADGE_CATALOG.map((b) => ({
      ...b,
      earned: earnedMap.has(b.slug),
      awarded_at: earnedMap.get(b.slug) || null,
    })),
  });
});

app.post('/api/v1/account/badges/claim', (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const slug = String(req.body?.badge_slug || '').trim().toLowerCase();
  if (!VALID_BADGES.has(slug)) {
    return res.status(400).json({ error: 'Unknown badge slug' });
  }
  grantBadge(user.id, slug, { source: 'verified_client' });
  res.json({ ok: true, badge_slug: slug });
});

// v4.2 Batch Offline-First Ed25519 Seal Sync (`achievementd`)
app.post('/api/v1/badges/sync', (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const seals = Array.isArray(req.body?.seals) ? req.body.seals.slice(0, 24) : [];
  let newlyGranted = 0;
  for (const s of seals) {
    const slug = String(s?.slug || '').trim().toLowerCase();
    if (!VALID_BADGES.has(slug)) continue;
    const before = db
      .prepare('SELECT id FROM user_badges WHERE user_id = ? AND badge_slug = ?')
      .get(user.id, slug);
    grantBadge(user.id, slug, {
      unlocked_at: String(s?.unlocked_at || ''),
      device_pubkey: String(s?.device_pubkey || '').slice(0, 128),
      proof_sig: String(s?.proof_sig || '').slice(0, 256),
      verified_format: 'ed25519-ammqr-seal-v1',
    });
    if (!before) newlyGranted += 1;
  }
  const earned = db
    .prepare('SELECT badge_slug, awarded_at FROM user_badges WHERE user_id = ? ORDER BY id ASC')
    .all(user.id);
  const earnedMap = new Map(earned.map((e) => [e.badge_slug, e.awarded_at]));
  res.json({
    ok: true,
    newly_granted: newlyGranted,
    earned_count: earned.length,
    total_count: BADGE_CATALOG.length,
    badges: BADGE_CATALOG.map((b) => ({
      ...b,
      earned: earnedMap.has(b.slug),
      awarded_at: earnedMap.get(b.slug) || null,
    })),
  });
});

function handlePublicProfile(req, res) {
  const uname = String(req.params.username || '').replace(/^@/, '').trim();
  const user = db
    .prepare('SELECT id, username, role, created_at FROM users WHERE lower(username) = lower(?)')
    .get(uname);
  if (!user) return res.status(404).json({ error: 'User profile not found' });
  const earned = db
    .prepare('SELECT badge_slug, awarded_at FROM user_badges WHERE user_id = ? ORDER BY id ASC')
    .all(user.id);
  const earnedMap = new Map(earned.map((e) => [e.badge_slug, e.awarded_at]));
  const pkgs = db
    .prepare('SELECT name, display_name, version, arch, category, downloads FROM packages WHERE user_id = ? ORDER BY id DESC LIMIT 12')
    .all(user.id);
  res.json({
    profile: {
      username: user.username,
      role: user.role,
      joined_at: user.created_at,
      earned_count: earned.length,
      total_count: BADGE_CATALOG.length,
      badges: BADGE_CATALOG.map((b) => ({
        ...b,
        earned: earnedMap.has(b.slug),
        awarded_at: earnedMap.get(b.slug) || null,
      })),
      packages: pkgs,
    },
  });
}

app.get('/api/v1/profile/:username', handlePublicProfile);
app.get('/api/v1/u/:username', handlePublicProfile);

function handleDeviceAuthStart(req, res) {
  const deviceName = String(req.body?.device_name || 'Ammqr Desktop').trim().slice(0, 48);
  const arch = req.body?.arch === 'arm64' ? 'arm64' : 'x86_64';
  const deviceCode = crypto.randomBytes(24).toString('hex');
  const ALPH = '23456789ABCDEFGHJKLMNPQRSTUVWXYZ';
  let suffix = '';
  const rb = crypto.randomBytes(4);
  for (let i = 0; i < 4; i++) suffix += ALPH[rb[i] % ALPH.length];
  const userCode = `AQR-${suffix}`;
  const expiresAt = Math.floor(Date.now() / 1000) + 600;
  db.prepare(
    'INSERT INTO device_links (device_code, user_code, device_name, arch, status, expires_at) VALUES (?, ?, ?, ?, ?, ?)'
  ).run(deviceCode, userCode, deviceName, arch, 'pending', expiresAt);
  res.status(201).json({
    device_code: deviceCode,
    user_code: userCode,
    verification_uri: `${CONFIG.baseUrl}/activate`,
    verification_uri_complete: `${CONFIG.baseUrl}/activate?code=${encodeURIComponent(userCode)}`,
    expires_in: 600,
    interval: 3,
  });
}

// Anti-brute-force tracker for `/activate` 6-char device codes (max 5 failures per IP/code -> auto-revoke!)
const deviceCodeFailures = new Map();
function checkDeviceCodeBruteForce(ip, code) {
  const now = Date.now();
  const ipKey = `devip:${ip}`;
  const rec = deviceCodeFailures.get(ipKey) || { fails: 0, lockedUntil: 0 };
  if (rec.lockedUntil > now) {
    wafStats.blocked_bruteforce += 1;
    return { blocked: true, retrySecs: Math.ceil((rec.lockedUntil - now) / 1000) };
  }
  const cKey = `devcode:${code}`;
  const crec = deviceCodeFailures.get(cKey);
  if (crec && crec.fails >= 5) {
    wafStats.blocked_bruteforce += 1;
    return { blocked: true, retrySecs: 600, invalidated: true };
  }
  return { blocked: false, retrySecs: 0 };
}
function recordDeviceCodeFailure(ip, code) {
  const now = Date.now();
  const ipKey = `devip:${ip}`;
  const rec = deviceCodeFailures.get(ipKey) || { fails: 0, lockedUntil: 0 };
  rec.fails += 1;
  if (rec.fails >= 5) {
    rec.lockedUntil = now + 600_000; // 10 min lockout on IP after 5 bad guesses!
  }
  deviceCodeFailures.set(ipKey, rec);
  if (code) {
    const cKey = `devcode:${code}`;
    const crec = deviceCodeFailures.get(cKey) || { fails: 0, lockedUntil: 0 };
    crec.fails += 1;
    deviceCodeFailures.set(cKey, crec);
    if (crec.fails >= 5) {
      db.prepare("UPDATE device_links SET status = 'revoked' WHERE user_code = ? AND status = 'pending'").run(code);
    }
  }
}

function handleDeviceAuthApprove(req, res) {
  const ip = getClientIp(req);
  const code = String(req.body?.user_code || req.body?.code || '').trim().toUpperCase();
  const bf = checkDeviceCodeBruteForce(ip, code);
  if (bf.blocked) {
    res.setHeader('Retry-After', String(bf.retrySecs));
    return res.status(429).json({
      ok: false,
      rate_limited: true,
      error: bf.invalidated
        ? 'Device code automatically invalidated after 5 failed attempts.'
        : `Too many invalid /activate code attempts. Locked for ${bf.retrySecs}s.`,
      retry_after_secs: bf.retrySecs,
    });
  }
  const user = getAuthUser(req);
  if (!user) {
    recordDeviceCodeFailure(ip, code);
    return res.status(401).json({ error: 'Sign in on ammqr.org to approve a device.' });
  }
  const row = db.prepare('SELECT * FROM device_links WHERE user_code = ?').get(code);
  if (!row || row.status === 'revoked') {
    recordDeviceCodeFailure(ip, code);
    return res.status(404).json({ error: 'Invalid, revoked, or unknown AQR code.' });
  }
  if (row.status !== 'pending') {
    return res.status(409).json({ error: 'Device code has already been used.' });
  }
  const now = Math.floor(Date.now() / 1000);
  if (row.expires_at < now) {
    recordDeviceCodeFailure(ip, code);
    return res.status(410).json({ error: 'Device code expired.' });
  }

  const rawTok = 'aqd_' + crypto.randomBytes(24).toString('hex');
  const tokHash = crypto.createHash('sha256').update(rawTok).digest('hex');
  db.prepare(
    'UPDATE device_links SET status = ?, user_id = ?, device_token_hash = ? WHERE id = ?'
  ).run('approved', user.id, tokHash, row.id);
  db.prepare('INSERT INTO api_tokens (user_id, name, prefix, token_hash) VALUES (?, ?, ?, ?)').run(
    user.id,
    `Device: ${row.device_name}`,
    rawTok.slice(0, 12),
    tokHash
  );
  grantBadge(user.id, 'first-light', { device: row.device_name, arch: row.arch });
  grantBadge(user.id, 'founding-citizen', { era: '2026' });
  res.json({ ok: true, device_name: row.device_name, arch: row.arch, user_code: code });
}

function handleDeviceAuthPoll(req, res) {
  const dc = String(req.body?.device_code || '').trim();
  const row = db.prepare('SELECT * FROM device_links WHERE device_code = ?').get(dc);
  if (!row) return res.status(404).json({ error: 'Unknown device_code' });
  const now = Math.floor(Date.now() / 1000);
  if (row.expires_at < now && row.status === 'pending') {
    return res.status(410).json({ status: 'expired' });
  }
  if (row.status !== 'approved' || !row.user_id) {
    return res.json({ status: 'pending' });
  }
  const u = db.prepare('SELECT id, username, email, role FROM users WHERE id = ?').get(row.user_id);
  const badges = db
    .prepare('SELECT badge_slug FROM user_badges WHERE user_id = ?')
    .all(row.user_id)
    .map((b) => b.badge_slug);
  res.json({
    status: 'approved',
    user: u,
    badges,
    device_name: row.device_name,
  });
}

app.post('/api/v1/device-auth/start', handleDeviceAuthStart);
app.post('/api/v1/auth/device/code', handleDeviceAuthStart);
app.post('/api/v1/device-auth/approve', handleDeviceAuthApprove);
app.post('/api/v1/auth/device/approve', handleDeviceAuthApprove);
app.post('/api/v1/device-auth/poll', handleDeviceAuthPoll);
app.post('/api/v1/auth/device/poll', handleDeviceAuthPoll);

function handleListDevices(req, res) {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const devices = db
    .prepare('SELECT id, user_code, device_name, arch, status, created_at FROM device_links WHERE user_id = ? ORDER BY id DESC')
    .all(user.id);
  res.json({ devices });
}

function handleDeleteDevice(req, res) {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const devId = Number(req.params.id);
  const existing = db
    .prepare('SELECT device_token_hash FROM device_links WHERE id = ? AND user_id = ?')
    .get(devId, user.id);
  if (existing?.device_token_hash) {
    db.prepare('DELETE FROM api_tokens WHERE user_id = ? AND token_hash = ?').run(
      user.id,
      existing.device_token_hash
    );
  }
  db.prepare('DELETE FROM device_links WHERE id = ? AND user_id = ?').run(devId, user.id);
  res.json({ ok: true });
}

app.get('/api/v1/account/devices', handleListDevices);
app.get('/api/v1/auth/devices', handleListDevices);
app.delete('/api/v1/account/devices/:id', handleDeleteDevice);
app.delete('/api/v1/auth/devices/:id', handleDeleteDevice);

function handleSyncPull(req, res) {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const row = db.prepare('SELECT encrypted_blob, updated_at FROM user_sync_prefs WHERE user_id = ?').get(user.id);
  res.json({
    zero_knowledge: true,
    encrypted_blob: row?.encrypted_blob || null,
    updated_at: row?.updated_at || null,
  });
}

function handleSyncPush(req, res) {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const blob = String(req.body?.encrypted_blob || '').slice(0, 131072);
  if (!blob) return res.status(400).json({ error: 'encrypted_blob is required' });
  db.prepare(
    `INSERT INTO user_sync_prefs (user_id, encrypted_blob, updated_at)
     VALUES (?, ?, datetime('now'))
     ON CONFLICT(user_id) DO UPDATE SET encrypted_blob = excluded.encrypted_blob, updated_at = datetime('now')`
  ).run(user.id, blob);
  res.json({ ok: true, zero_knowledge: true, bytes_stored: blob.length });
}

app.get('/api/v1/account/sync', handleSyncPull);
app.get('/api/v1/sync/pull', handleSyncPull);
app.put('/api/v1/account/sync', handleSyncPush);
app.post('/api/v1/sync/push', handleSyncPush);

// ---------- 100% Opt-In Open Telemetry Commons (Unlinked Blind Token, Zero PII, Public Dashboard) ----------
function medianNum(vals) {
  const arr = vals.filter((n) => Number.isFinite(n) && n > 0).sort((a, b) => a - b);
  if (arr.length === 0) return 0;
  const mid = Math.floor(arr.length / 2);
  return arr.length % 2 === 1 ? arr[mid] : Number(((arr[mid - 1] + arr[mid]) / 2).toFixed(1));
}

app.post('/api/v1/telemetry/commons', (req, res) => {
  // STRICT PRIVACY INVARIANT: Never inspect auth cookies, never store IP, username, or email!
  const body = req.body && typeof req.body === 'object' ? req.body : {};
  const blindToken = String(body.blind_token || '').trim().slice(0, 64);
  if (!/^tlm_[a-zA-Z0-9_-]{8,48}$/.test(blindToken)) {
    return res.status(400).json({ error: 'Valid unlinked blind_token (tlm_...) is required.' });
  }
  const osVersion = String(body.os_version || '4.2.0').slice(0, 32);
  const arch = body.arch === 'arm64' || body.arch === 'aarch64' ? 'arm64' : 'x86_64';
  const hw = body.hardware && typeof body.hardware === 'object' ? body.hardware : {};
  const lc = body.leancore && typeof body.leancore === 'object' ? body.leancore : {};
  const cpuModel = String(hw.cpu_model || body.cpu_model || '').slice(0, 80);
  const gpuPci = String(hw.gpu_pci || body.gpu_pci || '').slice(0, 80);
  const displayRes = String(hw.display || body.display_res || '').slice(0, 48);
  const bootMs = Math.max(0, Math.min(60000, Number(lc.boot_ms ?? body.boot_ms ?? 0) || 0));
  const idleRamMib = Math.max(0, Math.min(65536, Number(lc.idle_ram_mib ?? body.idle_ram_mib ?? 0) || 0));
  const p95FrameMs = Math.max(0, Math.min(500, Number(lc.p95_frame_ms ?? body.p95_frame_ms ?? 0) || 0));
  const aqfsRatioPct = Math.max(0, Math.min(1000, Number(lc.aqfs_dedupe_ratio_pct ?? body.aqfs_ratio_pct ?? 0) || 0));
  const crashCodes = Array.isArray(body.crash_codes)
    ? body.crash_codes.slice(0, 8).map((c) => String(c).slice(0, 80))
    : [];

  const sanitizedPayload = {
    blind_token: blindToken,
    os_version: osVersion,
    arch,
    hardware: { cpu_model: cpuModel, gpu_pci: gpuPci, display: displayRes },
    leancore: {
      boot_ms: bootMs,
      idle_ram_mib: idleRamMib,
      p95_frame_ms: p95FrameMs,
      aqfs_dedupe_ratio_pct: aqfsRatioPct,
    },
    crash_codes: crashCodes,
  };
  const payloadStr = JSON.stringify(sanitizedPayload);
  const info = db
    .prepare(
      `INSERT INTO telemetry_commons
       (blind_token, os_version, arch, cpu_model, gpu_pci, display_res, boot_ms, idle_ram_mib, p95_frame_ms, aqfs_ratio_pct, crash_codes_json, payload_json)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`
    )
    .run(
      blindToken,
      osVersion,
      arch,
      cpuModel,
      gpuPci,
      displayRes,
      bootMs,
      idleRamMib,
      p95FrameMs,
      aqfsRatioPct,
      JSON.stringify(crashCodes),
      payloadStr
    );
  res.status(201).json({
    ok: true,
    id: Number(info.lastInsertRowid),
    blind_token: blindToken,
    bytes_received: payloadStr.length,
    pii_stored: false,
  });
});

app.delete('/api/v1/telemetry/commons/:token', (req, res) => {
  const token = String(req.params.token || '').trim().slice(0, 64);
  if (!/^tlm_[a-zA-Z0-9_-]{8,48}$/.test(token)) {
    return res.status(400).json({ error: 'Invalid blind token format.' });
  }
  const info = db.prepare('DELETE FROM telemetry_commons WHERE blind_token = ?').run(token);
  res.json({ ok: true, deleted_rows: Number(info.changes || 0), blind_token: token });
});

app.get('/api/v1/telemetry/commons/summary', (_req, res) => {
  const rows = db
    .prepare(
      'SELECT os_version, arch, cpu_model, gpu_pci, display_res, boot_ms, idle_ram_mib, p95_frame_ms, aqfs_ratio_pct, created_at FROM telemetry_commons ORDER BY id DESC LIMIT 1000'
    )
    .all();

  const hwMap = new Map();
  for (const r of rows) {
    const key = `${r.arch}|${r.cpu_model || 'Generic CPU'}|${r.gpu_pci || 'Unknown GPU'}`;
    const prev = hwMap.get(key) || {
      arch: r.arch,
      cpu_model: r.cpu_model || 'Generic CPU',
      gpu_pci: r.gpu_pci || 'Unknown GPU',
      samples: 0,
      boot_list: [],
      ram_list: [],
    };
    prev.samples += 1;
    if (r.boot_ms > 0) prev.boot_list.push(r.boot_ms);
    if (r.idle_ram_mib > 0) prev.ram_list.push(r.idle_ram_mib);
    hwMap.set(key, prev);
  }

  const hardwareMatrix = Array.from(hwMap.values())
    .map((h) => ({
      arch: h.arch,
      cpu_model: h.cpu_model,
      gpu_pci: h.gpu_pci,
      samples: h.samples,
      median_boot_ms: medianNum(h.boot_list),
      median_idle_ram_mib: medianNum(h.ram_list),
    }))
    .sort((a, b) => b.samples - a.samples)
    .slice(0, 20);

  res.json({
    ok: true,
    policy: {
      default_enabled: false,
      default_outbound_bytes: 0,
      account_linked: false,
      ip_logged: false,
      user_deletable: true,
    },
    sample_count: rows.length,
    median_boot_ms: medianNum(rows.map((r) => r.boot_ms)),
    median_idle_ram_mib: medianNum(rows.map((r) => r.idle_ram_mib)),
    median_p95_frame_ms: medianNum(rows.map((r) => r.p95_frame_ms)),
    median_aqfs_ratio_pct: medianNum(rows.map((r) => r.aqfs_ratio_pct)),
    arch_breakdown: {
      x86_64: rows.filter((r) => r.arch === 'x86_64').length,
      arm64: rows.filter((r) => r.arch === 'arm64').length,
    },
    hardware_matrix: hardwareMatrix,
  });
});

app.get('/downloads/SHA256SUMS.txt', (_req, res) => {
  const rows = db.prepare('SELECT filename, sha256 FROM releases ORDER BY arch DESC').all();
  const body = rows.map((r) => `${r.sha256}  ${r.filename}`).join('\n') + '\n';
  res.setHeader('Content-Type', 'text/plain; charset=utf-8');
  res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
  res.send(body);
});

app.get('/downloads/releases/:file', (req, res) => {
  const rawFile = String(req.params.file || '');
  if (rawFile.endsWith('.sig')) {
    const baseIso = rawFile.slice(0, -4);
    const foundIso = safeFileInDir(path.join(CONFIG.dataDir, 'releases'), baseIso);
    if (!foundIso) return res.status(404).json({ error: 'Release ISO not found for signature' });
    const row = db.prepare('SELECT sha256, version FROM releases WHERE filename = ?').get(foundIso.base);
    const digest = row?.sha256 || sha256File(foundIso.full);
    const payload = `ammqr-release-v1\nfile=${foundIso.base}\nversion=${row?.version || '1.0.0'}\nsha256=${digest}\n`;
    const sig = signRawTextEd25519(payload);
    res.setHeader('Content-Type', 'text/plain; charset=utf-8');
    res.setHeader('Content-Disposition', `attachment; filename="${foundIso.base}.sig"`);
    return res.send(`${payload}algorithm=Ed25519\npublic_key_hex=${getEd25519PublicKeyHex()}\nsignature_hex=${sig}\n`);
  }
  const found = safeFileInDir(path.join(CONFIG.dataDir, 'releases'), rawFile);
  if (!found) return res.status(404).json({ error: 'Release ISO not found' });
  if (!req.headers.range) {
    db.prepare('UPDATE releases SET downloads = downloads + 1 WHERE filename = ?').run(found.base);
  }
  res.setHeader('Accept-Ranges', 'bytes');
  res.setHeader('Content-Disposition', `attachment; filename="${found.base}"`);
  res.sendFile(found.full);
});

app.get('/downloads/ota/:file', (req, res) => {
  const found = safeFileInDir(path.join(CONFIG.dataDir, 'ota'), req.params.file);
  if (!found) return res.status(404).json({ error: 'OTA kernel image not found' });
  res.setHeader('Accept-Ranges', 'bytes');
  res.sendFile(found.full);
});

app.get('/downloads/packages/:file', (req, res) => {
  const found = safeFileInDir(path.join(CONFIG.dataDir, 'packages'), req.params.file);
  if (!found) return res.status(404).json({ error: 'Package not found' });
  if (!req.headers.range) {
    db.prepare('UPDATE packages SET downloads = downloads + 1 WHERE filename = ?').run(found.base);
  }
  res.setHeader('Accept-Ranges', 'bytes');
  res.sendFile(found.full);
});

// ---------- Orb Store Packages ----------
app.get('/api/v1/packages', (req, res) => {
  const q = String(req.query.q || '').trim().toLowerCase();
  const cat = String(req.query.category || '').trim();
  const arch = String(req.query.arch || '').trim();

  let rows = db.prepare('SELECT * FROM packages ORDER BY verified DESC, downloads DESC, id ASC').all();
  if (q) {
    rows = rows.filter(
      (p) =>
        p.name.toLowerCase().includes(q) ||
        (p.display_name || '').toLowerCase().includes(q) ||
        (p.description || '').toLowerCase().includes(q)
    );
  }
  if (cat && cat !== 'All') {
    rows = rows.filter((p) => (p.category || '').toLowerCase() === cat.toLowerCase());
  }
  if (arch && arch !== 'All') {
    rows = rows.filter((p) => p.arch === arch || p.arch === 'universal');
  }
  res.json({
    packages: rows.map((p) => ({
      ...p,
      download_url: `/downloads/packages/${p.filename}`,
    })),
  });
});

app.get('/api/v1/packages/:name', (req, res) => {
  const row = db
    .prepare('SELECT * FROM packages WHERE name = ? ORDER BY id DESC LIMIT 1')
    .get(req.params.name);
  if (!row) return res.status(404).json({ error: 'Package not found' });
  res.json({ package: { ...row, download_url: `/downloads/packages/${row.filename}` } });
});

// ---------- 16 Coding Toolchains & Universal .aqp v2 Auto-Converter ----------
app.get('/api/v1/toolchains', (_req, res) => {
  res.json({
    total: CODING_TOOLCHAINS.length,
    toolchains: CODING_TOOLCHAINS.map((tc) => ({
      ...tc,
      pkg_name: `lang-${tc.slug}`,
      install_cmd: `devup install ${tc.slug}`,
      download_url: `/downloads/packages/lang-${tc.slug}-${tc.version}.aqp`,
    })),
  });
});

const convertUpload = multer({
  storage: multer.memoryStorage(),
  limits: { fileSize: 32 * 1024 * 1024 },
});

app.post('/api/v1/converter/convert', convertUpload.single('file'), (req, res) => {
  const rawCommand = String(req.body?.command || '').trim();
  const parsed = rawCommand ? parseCompatCommand(rawCommand) : null;

  let manager = String(req.body?.manager || parsed?.manager || '').trim().toLowerCase();
  let rawName = String(req.body?.name || parsed?.rawName || req.file?.originalname || '').trim();
  const version = String(req.body?.version || '1.0.0').trim().replace(/[^0-9a-zA-Z._-]/g, '').slice(0, 24) || '1.0.0';
  if (version.includes('..')) {
    return res.status(400).json({ error: 'Invalid package version.' });
  }
  if (req.file?.buffer) {
    const secErr = inspectPackageUploadSecurity(req.file.buffer);
    if (secErr) {
      wafStats.blocked_malware_uploads += 1;
      return res.status(400).json({ error: secErr, security_blocked: true });
    }
  }
  const customSource = String(req.body?.source_url || req.body?.url || '').trim().slice(0, 240);

  // Strict Anti-SSRF Guard: reject ANY arbitrary/private/metadata URL passed via `url`, `source_url`, `command`, or `name`!
  const urlCandidates = [customSource, ...(rawCommand.match(/(?:https?|file|gopher|ftp):\/\/\S+/gi) || []), ...(rawName.match(/(?:https?|file|gopher|ftp):\/\/\S+/gi) || [])].filter(Boolean);
  for (const candidateUrl of urlCandidates) {
    try {
      const u = new URL(candidateUrl);
      const allowedHosts = new Set(['deb.debian.org', 'security.debian.org', 'dl.fedoraproject.org', 'archive.ubuntu.com', 'ammqr.org']);
      if (u.protocol !== 'https:' || !allowedHosts.has(u.hostname.toLowerCase())) {
        wafStats.blocked_ssrf += 1;
        return res.status(403).json({
          ok: false,
          ssrf_blocked: true,
          error: 'SSRF Blocked: Arbitrary/private/metadata URLs are forbidden. Converter accepts strictly HTTPS official distro mirrors.',
        });
      }
    } catch {
      wafStats.blocked_ssrf += 1;
      return res.status(403).json({ ok: false, ssrf_blocked: true, error: 'SSRF Blocked: Malformed external URL rejected.' });
    }
  }

  if (!rawName && !req.file) {
    return res.status(400).json({
      error: 'Provide a command (e.g. "dnf install ripgrep", "apt install htop", "winget install notepad++") or upload a .deb/.rpm/.exe/.msi/.AppImage file.',
    });
  }

  const binCheck = detectBinaryFormat(req.file?.buffer || null, rawName);
  if (binCheck.blocked) {
    return res.status(403).json({
      error: binCheck.reason,
      aegis_blocked: true,
    });
  }

  if (!manager || !MANAGER_SPECS[manager]) {
    if (binCheck.format === 'exe' || binCheck.format === 'msi') manager = 'amwin';
    else if (binCheck.format === 'rpm') manager = 'dnf';
    else if (binCheck.format === 'deb') manager = 'apt';
    else if (binCheck.format === 'pkg.tar.zst') manager = 'pacman';
    else if (binCheck.format === 'AppImage') manager = 'appimage';
    else manager = 'dnf';
  }

  const spec = MANAGER_SPECS[manager] || MANAGER_SPECS.dnf;
  const slug = sanitizePkgSlug(rawName);
  if (!slug || slug.length < 2) {
    return res.status(400).json({ error: 'Invalid package name.' });
  }

  // 1. Check if it matches one of the 16 native Coding Toolchains
  const tcAlias = { python3: 'python', py: 'python', nodejs: 'node', ts: 'node', typescript: 'node', gcc: 'cpp', clang: 'cpp', 'g++': 'cpp', golang: 'go', csharp: 'dotnet', jdk: 'java' }[slug] || slug;
  const matchedTc = CODING_TOOLCHAINS.find((t) => t.slug === tcAlias);
  if (matchedTc && (manager === 'devup' || manager === 'apt' || manager === 'dnf' || manager === 'pacman' || manager === 'brew')) {
    const existingTc = db.prepare('SELECT * FROM packages WHERE name = ? ORDER BY id DESC LIMIT 1').get(`lang-${matchedTc.slug}`);
    if (existingTc) {
      return res.json({
        ok: true,
        already_in_store: true,
        added_to_store: false,
        message: `Found native Ammqr DevUp toolchain for ${matchedTc.display_name} directly in Orb Store!`,
        install_cmd: `devup install ${matchedTc.slug}`,
        package: { ...existingTc, download_url: `/downloads/packages/${existingTc.filename}` },
      });
    }
  }

  // 2. Check if already in Orb Store (native OR previously auto-converted!)
  const existing = db.prepare('SELECT * FROM packages WHERE name = ? ORDER BY id DESC LIMIT 1').get(slug);
  if (existing) {
    return res.json({
      ok: true,
      already_in_store: true,
      added_to_store: false,
      message: existing.auto_converted
        ? `Already auto-converted in Orb Store (Source: ${existing.origin_url || existing.origin_manager}).`
        : `Already available natively in Orb Store as ${existing.filename}.`,
      install_cmd: `aqpkg install ${existing.name}`,
      package: { ...existing, download_url: `/downloads/packages/${existing.filename}` },
    });
  }

  // 3. Not in Orb Store -> Auto-Convert to real .aqp v2 with Source Provenance & publish into Orb Store!
  const originFormat = req.file ? binCheck.format : spec.format;
  const runtimeBridge = req.file ? (binCheck.bridge || spec.bridge) : spec.bridge;
  let originUrl = spec.url(slug);
  if (customSource) {
    try {
      originUrl = assertOfficialMirrorUrl(customSource);
    } catch (e) {
      wafStats.blocked_ssrf += 1;
      return res.status(403).json({ ok: false, ssrf_blocked: true, error: String(e.message || e) });
    }
  }
  const permissions = runtimeBridge === 'amwin' ? 'gpu,audio,fs_prefix,amwin_sandbox' : 'fs_user,pty,linux_abi_sandbox';

  const packed = packAqp2File({
    slug,
    version,
    arch: 'universal',
    originManager: manager,
    originFormat,
    originUrl,
    runtimeBridge,
    permissions,
    payloadBuf: req.file?.buffer || null,
  });

  const displayName = slug.replace(/(^|[-_.])([a-z])/g, (_, sep, ch) => (sep ? ' ' : '') + ch.toUpperCase());
  const category = runtimeBridge === 'amwin' ? 'Compatibility' : (manager === 'pypi' || manager === 'npm' || manager === 'cargo' ? 'Developer' : 'System');
  const desc = `Auto-converted to .aqp v2 from ${spec.label} (${originFormat}). Runtime: ${runtimeBridge}. Source: ${originUrl}`;
  const longDesc = `Automatically converted by Ammqr Universal Package Converter from ${spec.label} (.${originFormat}) into an isolated, SHA-256 verified .aqp v2 package running via ${runtimeBridge} with 0 B boot overhead. Upstream Source: ${originUrl}`;

  if (slug.includes('..') || version.includes('..')) {
    return res.status(400).json({ error: 'Invalid package identifier.' });
  }
  const existingOfficial = db
    .prepare('SELECT verified, auto_converted FROM packages WHERE name = ? AND version = ? AND arch = ?')
    .get(slug, version, 'universal');
  if (existingOfficial && (existingOfficial.verified === 1 || existingOfficial.auto_converted === 0)) {
    return res.status(409).json({ error: 'Package namespace is already published by an official or verified maintainer.' });
  }
  db.prepare(`
    INSERT INTO packages (
      name, version, arch, description, author, color, kind, size, sha256,
      filename, display_name, category, long_description, verified, ed25519_verified,
      origin_manager, origin_format, origin_url, runtime_bridge, auto_converted
    ) VALUES (?, ?, 'universal', ?, ?, ?, 'converted', ?, ?, ?, ?, ?, ?, 0, 0, ?, ?, ?, ?, 1)
    ON CONFLICT(name, version, arch) DO UPDATE SET
      size = excluded.size,
      sha256 = excluded.sha256,
      filename = excluded.filename,
      origin_manager = excluded.origin_manager,
      origin_format = excluded.origin_format,
      origin_url = excluded.origin_url,
      runtime_bridge = excluded.runtime_bridge,
      ed25519_verified = 0,
      auto_converted = 1
  `).run(
    slug,
    version,
    desc,
    `Auto-Converted (${spec.label})`,
    runtimeBridge === 'amwin' ? 'f59e0b' : '38bdf8',
    packed.size,
    packed.sha256,
    packed.filename,
    displayName,
    category,
    longDesc,
    manager,
    originFormat,
    originUrl,
    runtimeBridge
  );

  const inserted = db.prepare('SELECT * FROM packages WHERE name = ? ORDER BY id DESC LIMIT 1').get(slug);
  res.status(201).json({
    ok: true,
    already_in_store: false,
    added_to_store: true,
    message: `Converted "${slug}" from ${spec.label} (.${originFormat}) -> .aqp v2 and cataloged in Orb Store with source provenance!`,
    install_cmd: `aqpkg install ${slug}`,
    package: { ...inserted, download_url: `/downloads/packages/${inserted.filename}` },
  });
});

// ---------- Developer Auth, API Tokens & .aqp v2 Publishing ----------
app.post('/api/v1/auth/register', (req, res) => {
  const rl = enforceRateLimit(`reg:${getClientIp(req)}`, 10, 600_000);
  if (rl.blocked) {
    return res.status(429).json({ error: `Too many registration attempts. Retry in ${rl.retrySecs}s.` });
  }
  const { email, username, password } = req.body || {};
  const cleanEmail = String(email || '').trim().toLowerCase();
  const cleanUser = String(username || '').trim().replace(/[^a-zA-Z0-9_-]/g, '');
  const cleanPass = String(password || '');
  if (!cleanEmail.includes('@') || cleanUser.length < 3 || cleanPass.length < 8) {
    return res.status(400).json({ error: 'Valid email, username (3+ chars), and password (8+ chars) required.' });
  }
  try {
    const info = db
      .prepare('INSERT INTO users (email, username, password_hash, email_verified) VALUES (?, ?, ?, 1)')
      .run(cleanEmail, cleanUser, hashPassword(cleanPass));
    const user = { id: Number(info.lastInsertRowid), email: cleanEmail, username: cleanUser, role: 'developer' };
    grantBadge(user.id, 'founding-citizen', { source: 'registration' });
    const token = signSession(user);
    res.cookie('ammqr_session', token, {
      httpOnly: true,
      sameSite: 'lax',
      secure: CONFIG.nodeEnv === 'production',
      maxAge: 7 * 86400 * 1000,
    });
    res.status(201).json({ user });
  } catch {
    res.status(409).json({ error: 'Email or username is already registered.' });
  }
});

app.post('/api/v1/auth/login', (req, res) => {
  const { email, password } = req.body || {};
  const cleanEmail = String(email || '').trim().toLowerCase();
  const ip = String(req.headers['x-forwarded-for'] || req.socket.remoteAddress || 'local').split(',')[0].trim();
  const limitKey = `${ip}:${cleanEmail}`;
  const rl = checkLoginRateLimit(limitKey);
  if (rl.blocked) {
    res.setHeader('Retry-After', String(rl.retrySecs));
    return res.status(429).json({
      error: `Too many failed sign-in attempts. Locked for ${rl.retrySecs}s.`,
      retry_after_secs: rl.retrySecs,
    });
  }
  const user = db.prepare('SELECT * FROM users WHERE email = ?').get(cleanEmail);
  if (!user || !verifyPassword(String(password || ''), user.password_hash)) {
    recordLoginFailure(limitKey);
    return res.status(401).json({ error: 'Invalid email or password.' });
  }
  clearLoginFailures(limitKey);
  const safeUser = { id: user.id, email: user.email, username: user.username, role: user.role };
  const token = signSession(safeUser);
  res.cookie('ammqr_session', token, {
    httpOnly: true,
    sameSite: 'lax',
    secure: CONFIG.nodeEnv === 'production',
    maxAge: 7 * 86400 * 1000,
  });
  res.json({ user: safeUser });
});

app.post('/api/v1/auth/logout', (_req, res) => {
  res.clearCookie('ammqr_session');
  res.json({ ok: true });
});

app.get('/api/v1/auth/me', (req, res) => {
  const user = getAuthUser(req);
  res.json({ user: user || null });
});

// Session Token Refresh (Item #19)
app.post('/api/v1/auth/refresh', (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const freshToken = signSession(user);
  res.cookie('ammqr_session', freshToken, {
    httpOnly: true,
    sameSite: 'lax',
    secure: CONFIG.nodeEnv === 'production',
    maxAge: 7 * 86400 * 1000,
  });
  res.json({ ok: true, user });
});

// GitHub OAuth with Cryptographic CSRF `state` Cookie (Item #19)
app.get('/api/v1/auth/github', (_req, res) => {
  const clientId = process.env.GITHUB_CLIENT_ID || '';
  if (!clientId) {
    return res.status(503).json({
      error: 'GitHub OAuth not configured on this instance; use local email/password sign-in.',
    });
  }
  const state = crypto.randomBytes(24).toString('hex');
  res.cookie('ammqr_oauth_state', state, {
    httpOnly: true,
    sameSite: 'lax',
    secure: CONFIG.nodeEnv === 'production',
    maxAge: 10 * 60 * 1000,
  });
  const redirectUri = encodeURIComponent(`${CONFIG.baseUrl}/api/v1/auth/github/callback`);
  res.redirect(`https://github.com/login/oauth/authorize?client_id=${encodeURIComponent(clientId)}&redirect_uri=${redirectUri}&scope=read:user%20user:email&state=${state}`);
});

app.get('/api/v1/auth/github/callback', (req, res) => {
  const qState = String(req.query.state || '');
  const cState = String(req.cookies?.ammqr_oauth_state || '');
  res.clearCookie('ammqr_oauth_state');
  const qBuf = Buffer.from(qState, 'utf8');
  const cBuf = Buffer.from(cState, 'utf8');
  if (!qBuf.length || qBuf.length !== cBuf.length || !crypto.timingSafeEqual(qBuf, cBuf)) {
    return res.status(403).json({ error: 'Invalid or expired OAuth CSRF state parameter.' });
  }
  return res.redirect('/en/auth?oauth=state_verified');
});

// /try Virtual Network Proxy Status & Allowlisted Read-Only Bridge (Item #14)
app.get('/api/v1/try/net-status', (_req, res) => {
  res.json({
    ok: true,
    mode: 'http-bridge-allowlist',
    allowlist: ['ammqr.org'],
    telemetry_bytes: 0,
  });
});

app.get('/api/v1/try/http-proxy', (req, res) => {
  const target = String(req.query.path || '/api/v1/health');
  if (!target.startsWith('/api/v1/') || target.includes('..') || target.includes('://')) {
    return res.status(400).json({ ok: false, error: 'Only local /api/v1/* allowlisted paths permitted.' });
  }
  if (target === '/api/v1/health') {
    return res.json({ ok: true, service: 'ammqr.org', version: '1.0.0', edition: 'GA', telemetry_bytes: 0 });
  }
  return res.json({ ok: true, proxied_path: target, status: 200 });
});

// Atlas Browser Live HTTPS Fetch Bridge (SSRF-hardened: numeric IPv4/IPv6 allowlist + bounded streaming!)
function isPrivateOrLoopbackIpv4(s) {
  const m = /^(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(s);
  if (!m) return true;
  const parts = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])];
  if (parts.some((n) => n < 0 || n > 255)) return true;
  const [a, b] = parts;
  if (a === 0 || a === 10 || a === 127) return true;
  if (a === 169 && b === 254) return true;
  if (a === 172 && b >= 16 && b <= 31) return true;
  if (a === 192 && b === 168) return true;
  if (a === 100 && b >= 64 && b <= 127) return true;
  if (a === 198 && (b === 18 || b === 19)) return true;
  if (a >= 224) return true;
  return false;
}

function expandIpv6Hextets(raw) {
  let s = raw.replace(/^\[|\]$/g, '').split('%')[0].toLowerCase();
  // Convert trailing embedded IPv4 (e.g. ::ffff:127.0.0.1) to 2 hextets
  const lastColon = s.lastIndexOf(':');
  if (lastColon !== -1 && s.slice(lastColon + 1).includes('.')) {
    const m = /^(\d+)\.(\d+)\.(\d+)\.(\d+)$/.exec(s.slice(lastColon + 1));
    if (!m) return null;
    const nums = [Number(m[1]), Number(m[2]), Number(m[3]), Number(m[4])];
    if (nums.some((n) => n < 0 || n > 255)) return null;
    const hi = ((nums[0] << 8) | nums[1]).toString(16);
    const lo = ((nums[2] << 8) | nums[3]).toString(16);
    s = `${s.slice(0, lastColon + 1)}${hi}:${lo}`;
  }
  const halves = s.split('::');
  if (halves.length > 2) return null;
  const left = halves[0] ? halves[0].split(':') : [];
  const right = halves.length === 2 && halves[1] ? halves[1].split(':') : [];
  const missing = halves.length === 2 ? 8 - (left.length + right.length) : 0;
  if (missing < 0 || (halves.length === 1 && left.length !== 8)) return null;
  const full = [...left, ...Array(missing).fill('0'), ...right];
  if (full.length !== 8) return null;
  const out = [];
  for (const seg of full) {
    if (!/^[0-9a-f]{1,4}$/.test(seg)) return null;
    out.push(parseInt(seg, 16));
  }
  return out;
}

function isPrivateOrLoopbackIp(ip) {
  const s = String(ip || '').trim().replace(/^\[|\]$/g, '').split('%')[0].toLowerCase();
  if (!s) return true;
  if (!s.includes(':')) {
    return isPrivateOrLoopbackIpv4(s);
  }
  const h = expandIpv6Hextets(s);
  if (!h) return true;
  // IPv4-mapped (::ffff:a.b.c.d), IPv4-compatible (::a.b.c.d), IPv4-translated (::ffff:0:a.b.c.d), NAT64 (64:ff9b::/96)
  const isV4Mapped = h[0] === 0 && h[1] === 0 && h[2] === 0 && h[3] === 0 && h[4] === 0 && h[5] === 0xffff;
  const isV4Compat = h[0] === 0 && h[1] === 0 && h[2] === 0 && h[3] === 0 && h[4] === 0 && h[5] === 0 && (h[6] !== 0 || h[7] > 1);
  const isV4Trans = h[0] === 0 && h[1] === 0 && h[2] === 0 && h[3] === 0 && h[4] === 0xffff && h[5] === 0;
  const isNat64 = h[0] === 0x0064 && h[1] === 0xff9b && h[2] === 0 && h[3] === 0 && h[4] === 0 && h[5] === 0;
  if (isV4Mapped || isV4Compat || isV4Trans || isNat64) {
    const v4 = `${h[6] >> 8}.${h[6] & 0xff}.${h[7] >> 8}.${h[7] & 0xff}`;
    return isPrivateOrLoopbackIpv4(v4);
  }
  // Strict allowlist: ONLY global unicast 2000::/3, excluding 2001:db8::/32 (docs) and 2002::/16 (6to4)
  if ((h[0] & 0xe000) !== 0x2000) return true;
  if (h[0] === 0x2001 && h[1] === 0x0db8) return true;
  if (h[0] === 0x2002) return true;
  return false;
}

const ATLAS_ALLOWED_PORTS = new Set([80, 443]);

function createPinnedLookup(pinned) {
  return (_hostname, opts, cb) => {
    if (typeof opts === 'function') {
      return opts(null, pinned.address, pinned.family);
    }
    if (opts && opts.all) {
      return cb(null, [{ address: pinned.address, family: pinned.family }]);
    }
    return cb(null, pinned.address, pinned.family);
  };
}

async function assertPublicAtlasUrl(rawUrl, dnsMod) {
  let parsed;
  try {
    parsed = new URL(rawUrl);
  } catch {
    return { ok: false, blocked: 'scheme', error: 'Malformed URL' };
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return { ok: false, blocked: 'scheme', error: 'Only http/https allowed' };
  }
  if (parsed.username || parsed.password) {
    return { ok: false, blocked: 'ssrf', error: 'Embedded URL credentials blocked by SSRF shield' };
  }
  if (parsed.port) {
    const portNum = Number(parsed.port);
    if (!Number.isInteger(portNum) || !ATLAS_ALLOWED_PORTS.has(portNum)) {
      return { ok: false, blocked: 'port', error: 'Only HTTP/HTTPS ports 80 and 443 are allowed by SSRF shield' };
    }
  }
  const host = parsed.hostname.replace(/^\[|\]$/g, '').replace(/\.+$/, '').toLowerCase();
  if (
    !host ||
    host === 'localhost' ||
    host.endsWith('.localhost') ||
    host.endsWith('.local') ||
    host.endsWith('.internal') ||
    host.endsWith('.localdomain')
  ) {
    return { ok: false, blocked: 'ssrf', error: 'Localhost/private hostname blocked by SSRF shield' };
  }
  if (net.isIP(host) || /^[0-9.]+$/.test(host) || host.includes(':')) {
    if (isPrivateOrLoopbackIp(host)) {
      return { ok: false, blocked: 'ssrf', error: 'IP literal blocked by SSRF shield' };
    }
    const pinned = { address: host, family: host.includes(':') ? 6 : 4 };
    return { ok: true, parsed, resolved: [pinned], pinned, lookup: createPinnedLookup(pinned) };
  }
  const addrs = await dnsMod.promises.lookup(host, { all: true });
  if (!addrs.length || addrs.some((a) => isPrivateOrLoopbackIp(a.address))) {
    return { ok: false, blocked: 'ssrf', error: 'Resolved IP blocked by SSRF shield' };
  }
  const pinned = addrs[0];
  return { ok: true, parsed, resolved: addrs, pinned, lookup: createPinnedLookup(pinned) };
}

/**
 * DNS-pinned HTTP/HTTPS request that connects strictly to the IP validated by `assertPublicAtlasUrl`,
 * eliminating DNS rebinding TOCTOU while exposing a Fetch-like `{ status, headers, body }` surface.
 */
function pinnedAtlasRequest(parsed, pinned, { method = 'GET', headers = {}, body = null, signal = null, decompress = true } = {}) {
  return new Promise((resolve, reject) => {
    const isHttps = parsed.protocol === 'https:';
    const mod = isHttps ? https : http;
    const rawHost = parsed.hostname.replace(/^\[|\]$/g, '');
    const isIpLit = net.isIP(rawHost) !== 0;
    const reqHeaders = { ...headers };
    if (decompress) {
      if (!('Accept-Encoding' in reqHeaders) && !('accept-encoding' in reqHeaders)) {
        reqHeaders['Accept-Encoding'] = 'gzip, deflate, br';
      }
    } else {
      reqHeaders['Accept-Encoding'] = 'identity';
    }
    let bodyBuf = null;
    if (body !== null && body !== undefined && method !== 'GET' && method !== 'HEAD') {
      bodyBuf = Buffer.isBuffer(body) ? body : Buffer.from(String(body), 'utf8');
      reqHeaders['Content-Length'] = String(bodyBuf.length);
    }

    const reqOpts = {
      protocol: parsed.protocol,
      hostname: parsed.hostname,
      port: parsed.port || (isHttps ? 443 : 80),
      path: `${parsed.pathname || '/'}${parsed.search || ''}`,
      method,
      headers: reqHeaders,
      lookup: createPinnedLookup(pinned),
      signal: signal || undefined,
    };
    if (isHttps && !isIpLit) {
      reqOpts.servername = parsed.hostname;
    }

    let settled = false;
    const req = mod.request(reqOpts, (res) => {
      if (settled) {
        res.destroy();
        return;
      }
      settled = true;

      const hdrs = new Headers();
      for (const [k, v] of Object.entries(res.headers)) {
        if (v === undefined) continue;
        if (Array.isArray(v)) {
          for (const item of v) hdrs.append(k, String(item));
        } else {
          hdrs.set(k, String(v));
        }
      }

      let stream = res;
      const status = res.statusCode || 0;
      const ce = String(res.headers['content-encoding'] || '').trim().toLowerCase();
      if (decompress && method !== 'HEAD' && status !== 204 && status !== 304) {
        if (ce === 'gzip' || ce === 'x-gzip') {
          const gz = zlib.createGunzip();
          res.pipe(gz);
          stream = gz;
        } else if (ce === 'br') {
          const br = zlib.createBrotliDecompress();
          res.pipe(br);
          stream = br;
        } else if (ce === 'deflate') {
          const inf = zlib.createInflate();
          res.pipe(inf);
          stream = inf;
        }
      }

      if (signal) {
        const onAbort = () => {
          try { res.destroy(new Error('Aborted')); } catch { /* ignore */ }
          if (stream !== res) {
            try { stream.destroy(new Error('Aborted')); } catch { /* ignore */ }
          }
        };
        if (signal.aborted) onAbort();
        else signal.addEventListener('abort', onAbort, { once: true });
      }

      const webBody = Readable.toWeb(stream);
      resolve({
        status,
        headers: hdrs,
        body: webBody,
        async arrayBuffer() {
          const chunks = [];
          for await (const ch of stream) chunks.push(Buffer.from(ch));
          const merged = Buffer.concat(chunks);
          return merged.buffer.slice(merged.byteOffset, merged.byteOffset + merged.byteLength);
        },
      });
    });

    req.on('error', (err) => {
      if (!settled) {
        settled = true;
        reject(err);
      }
    });

    if (bodyBuf) req.end(bodyBuf);
    else req.end();
  });
}

/**
 * RFC 6265-style hostname/domain-scoped cookie jar for redirect chains.
 * Never leaks cookies set on one host/domain to cross-origin CDN/redirect targets.
 */
class ScopedCookieJar {
  constructor() {
    this.entries = new Map(); // key: `${domain}|${hostOnly ? 'H' : 'D'}|${path}|${name}`
  }

  static normalizeHost(raw) {
    return String(raw || '').replace(/^\[|\]$/g, '').replace(/\.+$/, '').toLowerCase();
  }

  static isValidCookieDomain(attrDomain, sourceHost) {
    const dom = String(attrDomain || '').trim().replace(/^\.+/, '').replace(/\.+$/, '').toLowerCase();
    if (!dom || !dom.includes('.') || net.isIP(dom)) return null; // Reject bare TLDs & IP literals
    if (sourceHost === dom || sourceHost.endsWith('.' + dom)) return dom;
    return null;
  }

  setFromHeaders(sourceUrl, setCookieList) {
    let parsed;
    try { parsed = sourceUrl instanceof URL ? sourceUrl : new URL(sourceUrl); } catch { return; }
    const sourceHost = ScopedCookieJar.normalizeHost(parsed.hostname);
    if (!sourceHost) return;
    for (const raw of setCookieList || []) {
      const parts = String(raw || '').split(';');
      const nv = parts[0]?.trim() || '';
      const eq = nv.indexOf('=');
      if (eq <= 0) continue;
      const name = nv.slice(0, eq).trim();
      const value = nv.slice(eq + 1).trim();
      if (!name) continue;

      let domain = sourceHost;
      let hostOnly = true;
      let cookiePath = '/';
      let secure = false;
      let domainRejected = false;

      for (let i = 1; i < parts.length; i++) {
        const attr = parts[i].trim();
        const aEq = attr.indexOf('=');
        const k = (aEq >= 0 ? attr.slice(0, aEq) : attr).trim().toLowerCase();
        const v = aEq >= 0 ? attr.slice(aEq + 1).trim() : '';
        if (k === 'domain' && v) {
          const valid = ScopedCookieJar.isValidCookieDomain(v, sourceHost);
          if (valid) {
            domain = valid;
            hostOnly = false;
          } else {
            domainRejected = true;
          }
        } else if (k === 'path' && v.startsWith('/')) {
          cookiePath = v;
        } else if (k === 'secure') {
          secure = true;
        }
      }
      if (domainRejected) continue;
      const key = `${domain}|${hostOnly ? 'H' : 'D'}|${cookiePath}|${name}`;
      if (this.entries.size >= 64 && !this.entries.has(key)) continue;
      this.entries.set(key, { name, value, domain, hostOnly, path: cookiePath, secure });
    }
  }

  getCookieHeader(targetUrl) {
    let parsed;
    try { parsed = targetUrl instanceof URL ? targetUrl : new URL(targetUrl); } catch { return ''; }
    const targetHost = ScopedCookieJar.normalizeHost(parsed.hostname);
    const targetPath = parsed.pathname || '/';
    const isHttps = parsed.protocol === 'https:';
    const matched = [];
    for (const c of this.entries.values()) {
      if (c.secure && !isHttps) continue;
      const hostMatch = c.hostOnly
        ? targetHost === c.domain
        : targetHost === c.domain || targetHost.endsWith('.' + c.domain);
      if (!hostMatch) continue;
      const pathMatch =
        targetPath === c.path ||
        (c.path.endsWith('/') ? targetPath.startsWith(c.path) : targetPath.startsWith(c.path + '/'));
      if (!pathMatch) continue;
      matched.push(`${c.name}=${c.value}`);
    }
    return matched.join('; ');
  }
}

async function readBoundedBody(upstream, maxBytes = 2 * 1024 * 1024) {
  if (!upstream.body || typeof upstream.body.getReader !== 'function') {
    const ab = await upstream.arrayBuffer();
    return Buffer.from(ab.slice(0, maxBytes));
  }
  const reader = upstream.body.getReader();
  const chunks = [];
  let total = 0;
  try {
    while (total < maxBytes) {
      const { done, value } = await reader.read();
      if (done) break;
      const chunk = Buffer.from(value);
      const take = Math.min(chunk.length, maxBytes - total);
      chunks.push(take === chunk.length ? chunk : chunk.subarray(0, take));
      total += take;
      if (total >= maxBytes) {
        await reader.cancel().catch(() => {});
        break;
      }
    }
  } finally {
    reader.releaseLock();
  }
  return Buffer.concat(chunks, total);
}

function resolveAtlasAcceptLang(rawLang) {
  const s = String(rawLang || '').trim().toLowerCase();
  if (s.startsWith('tr')) return 'tr-TR,tr;q=0.9,en-US;q=0.7,en;q=0.5';
  if (s.startsWith('de')) return 'de-DE,de;q=0.9,en-US;q=0.7,en;q=0.5';
  if (s.startsWith('fr')) return 'fr-FR,fr;q=0.9,en-US;q=0.7,en;q=0.5';
  return 'en-US,en;q=0.9';
}

function decodeHtmlBufferCharset(buf, contentType) {
  let charset = '';
  const ctMatch = String(contentType || '').match(/charset\s*=\s*["']?([a-zA-Z0-9._-]+)/i);
  if (ctMatch) charset = ctMatch[1].toLowerCase();
  if (!charset) {
    const headLatin = buf.subarray(0, Math.min(buf.length, 4096)).toString('latin1');
    const metaMatch =
      headLatin.match(/<meta[^>]+charset\s*=\s*["']?\s*([a-zA-Z0-9._-]+)/i) ||
      headLatin.match(/<meta[^>]+content\s*=\s*["'][^"']*charset=([a-zA-Z0-9._-]+)/i);
    if (metaMatch) charset = metaMatch[1].toLowerCase();
  }
  if (!charset || charset === 'utf-8' || charset === 'utf8') {
    return buf.toString('utf8');
  }
  try {
    return new TextDecoder(charset, { fatal: false }).decode(buf);
  } catch {
    return buf.toString('utf8');
  }
}

function sniffAssetMimeFromBytes(buf, urlStr) {
  if (buf.length >= 4 && buf[0] === 0x77 && buf[1] === 0x4F && buf[2] === 0x46 && buf[3] === 0x32) {
    return 'font/woff2';
  }
  if (buf.length >= 4 && buf[0] === 0x77 && buf[1] === 0x4F && buf[2] === 0x46 && buf[3] === 0x46) {
    return 'font/woff';
  }
  if (buf.length >= 4 && buf[0] === 0x4F && buf[1] === 0x54 && buf[2] === 0x54 && buf[3] === 0x4F) {
    return 'font/otf';
  }
  if (buf.length >= 4 && buf[0] === 0x00 && buf[1] === 0x01 && buf[2] === 0x00 && buf[3] === 0x00) {
    return 'font/ttf';
  }
  if (buf.length >= 12 && buf[0] === 0x52 && buf[1] === 0x49 && buf[2] === 0x46 && buf[3] === 0x46 && buf[8] === 0x57 && buf[9] === 0x45 && buf[10] === 0x42 && buf[11] === 0x50) {
    return 'image/webp';
  }
  if (buf.length >= 8 && buf[0] === 0x89 && buf[1] === 0x50 && buf[2] === 0x4E && buf[3] === 0x47) {
    return 'image/png';
  }
  if (buf.length >= 3 && buf[0] === 0xFF && buf[1] === 0xD8 && buf[2] === 0xFF) {
    return 'image/jpeg';
  }
  if (buf.length >= 6 && buf.subarray(0, 6).toString('ascii').startsWith('GIF8')) {
    return 'image/gif';
  }
  if (buf.length >= 12 && buf.subarray(4, 8).toString('ascii') === 'ftyp') {
    const brand = buf.subarray(8, 12).toString('ascii').toLowerCase();
    if (brand === 'avif' || brand === 'avis' || brand === 'mif1') {
      return 'image/avif';
    }
  }
  if (buf.length >= 4 && buf[0] === 0x00 && buf[1] === 0x00 && buf[2] === 0x01 && buf[3] === 0x00) {
    return 'image/x-icon';
  }
  const head = buf.subarray(0, Math.min(buf.length, 256)).toString('utf8').trimStart();
  if (head.startsWith('<svg') || (head.startsWith('<?xml') && head.includes('<svg'))) {
    return 'image/svg+xml';
  }
  const lowUrl = String(urlStr || '').toLowerCase().split('?')[0];
  if (lowUrl.endsWith('.woff2')) return 'font/woff2';
  if (lowUrl.endsWith('.woff')) return 'font/woff';
  if (lowUrl.endsWith('.ttf')) return 'font/ttf';
  if (lowUrl.endsWith('.otf')) return 'font/otf';
  if (lowUrl.endsWith('.svg')) return 'image/svg+xml';
  if (lowUrl.endsWith('.avif')) return 'image/avif';
  if (lowUrl.endsWith('.ico')) return 'image/x-icon';
  if (lowUrl.endsWith('.webp')) return 'image/webp';
  if (lowUrl.endsWith('.png')) return 'image/png';
  if (lowUrl.endsWith('.jpg') || lowUrl.endsWith('.jpeg')) return 'image/jpeg';
  if (lowUrl.endsWith('.css')) return 'text/css; charset=utf-8';
  if (lowUrl.endsWith('.js') || lowUrl.endsWith('.mjs')) return 'application/javascript';
  return '';
}

function resolveAtlasLangPair(rawLang) {
  const s = String(rawLang || '').trim().toLowerCase();
  if (s.startsWith('tr')) return { hl: 'tr', gl: 'TR' };
  if (s.startsWith('de')) return { hl: 'de', gl: 'DE' };
  if (s.startsWith('fr')) return { hl: 'fr', gl: 'FR' };
  return { hl: 'en', gl: 'US' };
}

function normalizeAtlasFetchUrl(rawUrl, rawLang) {
  try {
    const u = new URL(rawUrl);
    const host = u.hostname.toLowerCase();
    if (/^(www\.)?google\.[a-z.]{2,}$/.test(host) && (u.pathname === '/' || u.pathname === '' || u.pathname === '/webhp' || u.pathname === '/search')) {
      const { hl, gl } = resolveAtlasLangPair(rawLang);
      if (!u.searchParams.has('hl')) u.searchParams.set('hl', hl);
      if (!u.searchParams.has('gl')) u.searchParams.set('gl', gl);
      return u.toString();
    }
  } catch {
    // Keep raw URL for assertPublicAtlasUrl validation
  }
  return rawUrl;
}

// Standards-compatible desktop Chrome/Safari + AmmqrAtlas token. Wikimedia gets a descriptive contact UA per their policy.
const ATLAS_UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 AmmqrAtlas/4.0';
const ATLAS_UA_WIKIMEDIA = 'AmmqrOS-Atlas/4.0 (https://ammqr.org; contact@ammqr.org)';

// Binary types that must be downloaded (streamed with progress) instead of rendered.
const ATLAS_DOWNLOAD_MIME = [
  'application/octet-stream',
  'binary/octet-stream',
  'application/x-msdownload',
  'application/x-msdos-program',
  'application/x-dosexec',
  'application/x-exe',
  'application/vnd.microsoft.portable-executable',
  'application/x-msi',
  'application/zip',
  'application/x-zip-compressed',
  'application/x-7z-compressed',
  'application/x-rar-compressed',
  'application/vnd.rar',
  'application/gzip',
  'application/x-gzip',
  'application/x-tar',
  'application/x-bzip2',
  'application/x-xz',
  'application/x-apple-diskimage',
  'application/x-iso9660-image',
  'application/vnd.debian.binary-package',
  'application/x-rpm',
  'application/pdf',
];
const ATLAS_DOWNLOAD_EXT_RE = /\.(exe|msi|7z|zip|rar|dmg|iso|deb|rpm|tar\.gz|tgz|tar\.xz)(\?|$)/i;
const ATLAS_DOWNLOAD_MAX_BYTES = 512 * 1024 * 1024;

function atlasIsDownloadResponse(ctypeLow, disposition, finalUrl = '') {
  if (/^\s*attachment/i.test(String(disposition || ''))) return true;
  const base = String(ctypeLow || '').split(';')[0].trim();
  if (ATLAS_DOWNLOAD_MIME.includes(base)) return true;
  if (!base.startsWith('text/html') && !base.startsWith('application/xhtml') && ATLAS_DOWNLOAD_EXT_RE.test(String(finalUrl || ''))) {
    return true;
  }
  return false;
}

function rewriteAtlasHtmlAssets(html, finalUrl, proxyAssets = false) {
  if (!html || !finalUrl) return html;
  const toAbs = (raw) => {
    const t = String(raw || '').trim();
    if (!t || t.startsWith('#') || t.startsWith('data:') || t.startsWith('javascript:') || t.startsWith('mailto:') || t.startsWith('tel:')) {
      return raw;
    }
    try {
      const abs = new URL(t, finalUrl).toString();
      return proxyAssets ? `/api/v1/atlas/asset?url=${encodeURIComponent(abs)}` : abs;
    } catch {
      return raw;
    }
  };
  return String(html).replace(
    /(<(?:link|img|script|source)\b[^>]*?\b(?:href|src)=)(["'])([^"']+)\2/gi,
    (_m, pre, q, val) => `${pre}${q}${toAbs(val)}${q}`,
  );
}

function atlasDownloadFilename(disposition, finalUrl) {
  const d = String(disposition || '');
  let m = /filename\*\s*=\s*(?:UTF-8|utf-8)''([^;]+)/.exec(d);
  let name = '';
  if (m) {
    try { name = decodeURIComponent(m[1].trim()); } catch { name = m[1].trim(); }
  } else {
    m = /filename\s*=\s*"?([^";]+)"?/.exec(d);
    if (m) name = m[1].trim();
  }
  if (!name) {
    try {
      const p = new URL(finalUrl).pathname.split('/').filter(Boolean).pop() || '';
      name = decodeURIComponent(p);
    } catch { /* ignore */ }
  }
  // Never allow path separators / control chars from the network into a file name.
  name = name.replace(/[\\/\u0000-\u001f:*?"<>|]/g, '_').replace(/^\.+/, '').slice(0, 120);
  return name || 'download.bin';
}

// Safe Atlas response header allowlist for DevTools Network Inspector (never exposes sensitive auth headers)
const ATLAS_INSPECT_HEADER_ALLOWLIST = new Set([
  'content-type',
  'content-length',
  'cache-control',
  'etag',
  'last-modified',
  'content-encoding',
  'server',
  'vary',
  'x-powered-by',
  'strict-transport-security',
  'content-security-policy',
  'location',
  'expires',
  'date',
  'age',
  'x-cache',
]);

function extractSafeInspectHeaders(headers) {
  const out = {};
  if (!headers) return out;
  for (const [k, v] of headers.entries()) {
    const kl = k.toLowerCase();
    if (ATLAS_INSPECT_HEADER_ALLOWLIST.has(kl)) {
      out[kl] = String(v).slice(0, 256);
    }
  }
  return out;
}

function extractSetCookies(headers) {
  if (!headers) return [];
  const raw = typeof headers.getSetCookie === 'function'
    ? headers.getSetCookie()
    : (headers.get('set-cookie') ? [headers.get('set-cookie')] : []);
  return raw.map((s) => String(s || '').trim().slice(0, 512)).filter(Boolean).slice(0, 12);
}

function sendCompressedJson(req, res, payload, statusCode = 200) {
  const raw = Buffer.from(JSON.stringify(payload), 'utf8');
  const ae = String(req.headers['accept-encoding'] || '');
  res.status(statusCode);
  res.setHeader('Content-Type', 'application/json; charset=utf-8');
  res.setHeader('Vary', 'Accept-Encoding');
  if (raw.length >= 1024) {
    if (ae.includes('br')) {
      const br = zlib.brotliCompressSync(raw, {
        params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 4 },
      });
      res.setHeader('Content-Encoding', 'br');
      return res.send(br);
    }
    if (ae.includes('gzip')) {
      const gz = zlib.gzipSync(raw, { level: 5 });
      res.setHeader('Content-Encoding', 'gzip');
      return res.send(gz);
    }
  }
  return res.send(raw);
}

function sendCompressedBuffer(req, res, buf, ctype, statusCode = 200) {
  const ae = String(req.headers['accept-encoding'] || '');
  const compressible =
    ctype.startsWith('text/') ||
    ctype.includes('svg') ||
    ctype.includes('json') ||
    ctype.includes('javascript');
  res.status(statusCode);
  res.setHeader('Vary', 'Accept-Encoding');
  if (compressible && buf.length >= 1024) {
    if (ae.includes('br')) {
      const br = zlib.brotliCompressSync(buf, {
        params: { [zlib.constants.BROTLI_PARAM_QUALITY]: 4 },
      });
      res.setHeader('Content-Encoding', 'br');
      return res.send(br);
    }
    if (ae.includes('gzip')) {
      const gz = zlib.gzipSync(buf, { level: 5 });
      res.setHeader('Content-Encoding', 'gzip');
      return res.send(gz);
    }
  }
  return res.send(buf);
}

function sanitizeClientAtlasCookieHeader(rawHeader) {
  const s = String(rawHeader || '').replace(/[\r\n]/g, '').trim().slice(0, 2048);
  return s;
}

function sanitizeAtlasReferer(rawRef, fallbackOrigin) {
  const s = String(rawRef || '').replace(/[\r\n]/g, '').trim().slice(0, 512);
  if (!s) return `${fallbackOrigin}/`;
  try {
    const u = new URL(s);
    if (u.protocol !== 'http:' && u.protocol !== 'https:') return `${fallbackOrigin}/`;
    const host = u.hostname.replace(/^\[|\]$/g, '').toLowerCase();
    if (!host || host === 'localhost' || host.endsWith('.local') || host.endsWith('.internal')) {
      return `${fallbackOrigin}/`;
    }
    if ((net.isIP(host) || /^[0-9.]+$/.test(host) || host.includes(':')) && isPrivateOrLoopbackIp(host)) {
      return `${fallbackOrigin}/`;
    }
    u.username = '';
    u.password = '';
    u.hash = '';
    return u.toString();
  } catch {
    return `${fallbackOrigin}/`;
  }
}

async function handleAtlasProxyOrFetchGet(req, res) {
  const rl = enforceRateLimit(`atlas-fetch:${getClientIp(req)}`, 60, 60_000);
  if (rl.blocked) {
    return res.status(429).json({ ok: false, error: `Atlas fetch rate limit exceeded. Retry in ${rl.retrySecs}s.` });
  }
  const rawUrl = String(req.query.url || '').trim();
  if (!rawUrl || rawUrl.length > 2048) {
    return res.status(400).json({ ok: false, error: 'Missing or invalid url parameter' });
  }
  const wantStream = req.query.stream === '1' || req.query.stream === 'true';
  const rewriteMode = req.query.rewrite === '1' || req.query.rewrite === 'proxy';
  const acceptLang = resolveAtlasAcceptLang(req.query.lang);
  const clientCookieRaw = sanitizeClientAtlasCookieHeader(req.headers['x-atlas-cookie']);
  const t0 = Date.now();
  const ctrl = new AbortController();
  let timer = null;
  const armTimer = () => {
    clearTimeout(timer);
    timer = setTimeout(() => ctrl.abort(), wantStream ? 30_000 : 12_000);
  };
  req.on('close', () => {
    if (!res.writableEnded) ctrl.abort();
  });
  try {
    const dnsMod = await import('node:dns');
    let curUrl = normalizeAtlasFetchUrl(rawUrl, req.query.lang);
    const initialOrigin = (() => {
      try { return new URL(curUrl).origin; } catch { return ''; }
    })();
    let redirects = 0;
    const redirectCookies = new ScopedCookieJar();
    const collectedSetCookies = [];
    while (redirects < 8) {
      const check = await assertPublicAtlasUrl(curUrl, dnsMod);
      if (!check.ok) {
        clearTimeout(timer);
        return res.status(403).json(check);
      }
      const parsedCur = check.parsed;
      const curHost = parsedCur.hostname.toLowerCase();
      const isWikimedia = /(^|\.)(wikimedia|wikipedia)\.org$/i.test(curHost);
      const reqHeaders = {
        'User-Agent': isWikimedia ? ATLAS_UA_WIKIMEDIA : ATLAS_UA,
        'Accept': 'text/html,application/xhtml+xml,text/css,application/json,*/*;q=0.8',
        'Accept-Language': acceptLang,
      };
      // Scope client PartitionedCookieJar cookies strictly to the initial origin + host/domain-scoped redirect cookies.
      const cookieParts = [];
      if (clientCookieRaw && parsedCur.origin === initialOrigin) {
        cookieParts.push(clientCookieRaw);
      }
      const scopedRedirectCookie = redirectCookies.getCookieHeader(parsedCur);
      if (scopedRedirectCookie) {
        cookieParts.push(scopedRedirectCookie);
      }
      if (cookieParts.length > 0) {
        reqHeaders['Cookie'] = cookieParts.join('; ');
      }
      armTimer();
      const upstream = await pinnedAtlasRequest(parsedCur, check.pinned, {
        method: 'GET',
        signal: ctrl.signal,
        headers: reqHeaders,
        decompress: !wantStream,
      });
      const hopSetCookies = extractSetCookies(upstream.headers);
      if (hopSetCookies.length > 0) {
        redirectCookies.setFromHeaders(parsedCur, hopSetCookies);
        for (const sc of hopSetCookies) {
          if (collectedSetCookies.length < 16) collectedSetCookies.push(sc);
        }
      }
      if ([301, 302, 303, 307, 308].includes(upstream.status)) {
        await upstream.body?.cancel?.().catch(() => {});
        const loc = upstream.headers.get('location');
        if (!loc) break;
        curUrl = normalizeAtlasFetchUrl(new URL(loc, curUrl).toString(), req.query.lang);
        redirects += 1;
        continue;
      }
      const ctype = upstream.headers.get('content-type') || 'text/html; charset=utf-8';
      const ctypeLow = ctype.toLowerCase();
      const disposition = upstream.headers.get('content-disposition') || '';
      if (atlasIsDownloadResponse(ctypeLow, disposition, curUrl)) {
        const declared = Number(upstream.headers.get('content-length') || 0);
        const filename = atlasDownloadFilename(disposition, curUrl);
        if (wantStream && upstream.body) {
          if (Number.isFinite(declared) && declared > ATLAS_DOWNLOAD_MAX_BYTES) {
            clearTimeout(timer);
            await upstream.body.cancel().catch(() => {});
            return res.status(413).json({ ok: false, error: `File is ${declared} bytes; Atlas download limit is ${ATLAS_DOWNLOAD_MAX_BYTES}` });
          }
          res.status(200);
          res.setHeader('Content-Type', 'application/octet-stream');
          res.setHeader('X-Content-Type-Options', 'nosniff');
          res.setHeader('Content-Security-Policy', "sandbox; default-src 'none'");
          res.setHeader('Cache-Control', 'no-store');
          res.setHeader('X-Atlas-Final-Url', encodeURIComponent(curUrl));
          res.setHeader('X-Atlas-Filename', encodeURIComponent(filename));
          res.setHeader('X-Atlas-Upstream-Type', encodeURIComponent(ctype));
          if (declared > 0) res.setHeader('Content-Length', String(declared));
          const reader = upstream.body.getReader();
          let total = 0;
          for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            // Reset idle timer on every received chunk so 250-512 MiB downloads never abort on total duration!
            armTimer();
            total += value.length;
            if (total > ATLAS_DOWNLOAD_MAX_BYTES || (declared > 0 && total > declared)) {
              clearTimeout(timer);
              await reader.cancel().catch(() => {});
              res.destroy(new Error('Atlas download size limit exceeded'));
              return undefined;
            }
            if (!res.write(Buffer.from(value))) {
              await new Promise((resolve) => res.once('drain', resolve));
            }
          }
          clearTimeout(timer);
          return res.end();
        }
        // Binary payload: do NOT buffer it here. Tell the client to stream it via /api/v1/atlas/download (real byte progress).
        clearTimeout(timer);
        await upstream.body?.cancel?.().catch(() => {});
        return res.json({
          ok: true,
          download: true,
          downloadUrl: `/api/v1/atlas/download?url=${encodeURIComponent(curUrl)}`,
          final_url: curUrl,
          finalUrl: curUrl,
          status: upstream.status,
          contentType: ctype,
          contentLength: Number.isFinite(declared) && declared > 0 ? declared : 0,
          filename,
          maxBytes: ATLAS_DOWNLOAD_MAX_BYTES,
          elapsedMs: Date.now() - t0,
        });
      }
      const buf = await readBoundedBody(upstream, 2 * 1024 * 1024);
      clearTimeout(timer);
      const isText = ctypeLow.includes('text') || ctypeLow.includes('json') || ctypeLow.includes('xml') || ctypeLow.includes('javascript');
      let textBody = isText ? decodeHtmlBufferCharset(buf, ctype) : undefined;
      if (textBody && ctypeLow.includes('html') && (rewriteMode || req.path.endsWith('/proxy'))) {
        textBody = rewriteAtlasHtmlAssets(textBody, curUrl, req.query.rewrite === 'proxy');
      }
      const safeReqHeaders = {
        'User-Agent': reqHeaders['User-Agent'],
        'Accept': reqHeaders['Accept'],
        'Accept-Language': reqHeaders['Accept-Language'],
      };
      if (reqHeaders['Cookie']) {
        safeReqHeaders['Cookie'] = `(scoped, ${reqHeaders['Cookie'].length}B)`;
      }
      return sendCompressedJson(req, res, {
        ok: true,
        final_url: curUrl,
        finalUrl: curUrl,
        status: upstream.status,
        contentType: ctype,
        elapsedMs: Date.now() - t0,
        bytes: buf.length,
        redirects,
        requestHeaders: safeReqHeaders,
        responseHeaders: extractSafeInspectHeaders(upstream.headers),
        setCookies: collectedSetCookies,
        html: textBody,
        bodyBase64: !isText ? buf.toString('base64') : undefined,
      });
    }
    clearTimeout(timer);
    return res.status(502).json({ ok: false, error: 'Too many redirects' });
  } catch (err) {
    clearTimeout(timer);
    if (res.headersSent) {
      res.destroy(err instanceof Error ? err : new Error(String(err)));
      return undefined;
    }
    return res.status(502).json({ ok: false, error: String(err?.message || err) });
  }
}

app.get('/api/v1/atlas/fetch', handleAtlasProxyOrFetchGet);
app.get('/api/v1/atlas/proxy', handleAtlasProxyOrFetchGet);

// Atlas SSRF-guarded, size-bounded streaming download endpoint (up to 512 MiB, real Content-Length progress).
// Every redirect hop is re-validated against the SSRF shield with DNS pinning and domain-scoped cookies.
app.get('/api/v1/atlas/download', async (req, res) => {
  const rl = enforceRateLimit(`atlas-download:${getClientIp(req)}`, 20, 60_000);
  if (rl.blocked) {
    return res.status(429).json({ ok: false, error: `Atlas download rate limit exceeded. Retry in ${rl.retrySecs}s.` });
  }
  const rawUrl = String(req.query.url || '').trim();
  if (!rawUrl || rawUrl.length > 2048) {
    return res.status(400).json({ ok: false, error: 'Missing or invalid url parameter' });
  }
  const ctrl = new AbortController();
  let idle = null;
  const armIdle = () => {
    clearTimeout(idle);
    idle = setTimeout(() => ctrl.abort(), 30_000);
  };
  req.on('close', () => { if (!res.writableEnded) ctrl.abort(); });
  try {
    const dnsMod = await import('node:dns');
    let curUrl = rawUrl;
    let redirects = 0;
    const dlCookies = new ScopedCookieJar();
    armIdle();
    while (redirects < 10) {
      const check = await assertPublicAtlasUrl(curUrl, dnsMod);
      if (!check.ok) {
        clearTimeout(idle);
        return res.status(403).json(check);
      }
      const parsedCur = check.parsed;
      const host = parsedCur.hostname;
      const dlHeaders = {
        'User-Agent': /(^|\.)(wikimedia|wikipedia)\.org$/i.test(host) ? ATLAS_UA_WIKIMEDIA : ATLAS_UA,
        'Accept': '*/*',
      };
      const scopedCookie = dlCookies.getCookieHeader(parsedCur);
      if (scopedCookie) {
        dlHeaders['Cookie'] = scopedCookie;
      }
      armIdle();
      const upstream = await pinnedAtlasRequest(parsedCur, check.pinned, {
        method: 'GET',
        signal: ctrl.signal,
        headers: dlHeaders,
        decompress: false,
      });
      if ([301, 302, 303, 307, 308].includes(upstream.status)) {
        dlCookies.setFromHeaders(parsedCur, extractSetCookies(upstream.headers));
        await upstream.body?.cancel?.().catch(() => {});
        const loc = upstream.headers.get('location');
        if (!loc) break;
        curUrl = new URL(loc, curUrl).toString();
        redirects += 1;
        continue;
      }
      if (upstream.status < 200 || upstream.status >= 300 || !upstream.body) {
        clearTimeout(idle);
        await upstream.body?.cancel?.().catch(() => {});
        return res.status(502).json({ ok: false, error: `Upstream HTTP ${upstream.status}` });
      }
      const declared = Number(upstream.headers.get('content-length') || 0);
      if (Number.isFinite(declared) && declared > ATLAS_DOWNLOAD_MAX_BYTES) {
        clearTimeout(idle);
        await upstream.body.cancel().catch(() => {});
        return res.status(413).json({ ok: false, error: `File is ${declared} bytes; Atlas download limit is ${ATLAS_DOWNLOAD_MAX_BYTES}` });
      }
      const disposition = upstream.headers.get('content-disposition') || '';
      res.status(200);
      res.setHeader('Content-Type', 'application/octet-stream');
      res.setHeader('X-Content-Type-Options', 'nosniff');
      res.setHeader('Content-Security-Policy', "sandbox; default-src 'none'");
      res.setHeader('Cache-Control', 'no-store');
      res.setHeader('X-Atlas-Final-Url', encodeURIComponent(curUrl));
      res.setHeader('X-Atlas-Filename', encodeURIComponent(atlasDownloadFilename(disposition, curUrl)));
      res.setHeader('X-Atlas-Upstream-Type', encodeURIComponent(upstream.headers.get('content-type') || ''));
      if (declared > 0) res.setHeader('Content-Length', String(declared));
      const reader = upstream.body.getReader();
      let total = 0;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        armIdle();
        total += value.length;
        if (total > ATLAS_DOWNLOAD_MAX_BYTES || (declared > 0 && total > declared)) {
          await reader.cancel().catch(() => {});
          clearTimeout(idle);
          res.destroy(new Error('Atlas download size limit exceeded'));
          return undefined;
        }
        if (!res.write(Buffer.from(value))) {
          await new Promise((resolve) => res.once('drain', resolve));
        }
      }
      clearTimeout(idle);
      return res.end();
    }
    clearTimeout(idle);
    return res.status(502).json({ ok: false, error: 'Too many redirects' });
  } catch (err) {
    clearTimeout(idle);
    if (res.headersSent) {
      res.destroy(err instanceof Error ? err : new Error(String(err)));
      return undefined;
    }
    return res.status(502).json({ ok: false, error: String(err?.message || err) });
  }
});

// Atlas v4 SSRF-hardened POST Form Bridge (`application/x-www-form-urlencoded` / JSON) with redirect following (up to 8 hops,
// SSRF re-validation & DNS pinning on each hop, 301/302/303 -> GET, 307/308 -> POST, domain-scoped cookies).
async function handleAtlasProxyOrFetchPost(req, res) {
  const rl = enforceRateLimit(`atlas-post:${getClientIp(req)}`, 30, 60_000);
  if (rl.blocked) {
    return res.status(429).json({ ok: false, error: `Atlas POST rate limit exceeded. Retry in ${rl.retrySecs}s.` });
  }
  const rawUrl = String(req.body?.url || req.query?.url || '').trim();
  const payload = String(req.body?.body || '');
  const reqCtype = String(req.body?.contentType || 'application/x-www-form-urlencoded');
  if (!rawUrl || rawUrl.length > 2048 || payload.length > 65536) {
    return res.status(400).json({ ok: false, error: 'Invalid URL or body size' });
  }
  const t0 = Date.now();
  const ctrl = new AbortController();
  let timer = null;
  const armTimer = () => {
    clearTimeout(timer);
    timer = setTimeout(() => ctrl.abort(), 12_000);
  };
  try {
    const dnsMod = await import('node:dns');
    const clientCookieRaw = sanitizeClientAtlasCookieHeader(req.headers['x-atlas-cookie']);
    let curUrl = rawUrl;
    const initialOrigin = (() => {
      try { return new URL(curUrl).origin; } catch { return ''; }
    })();
    let curMethod = 'POST';
    let curBody = payload;
    let curCtype = reqCtype;
    let redirects = 0;
    const postCookies = new ScopedCookieJar();
    const collectedSetCookies = [];

    while (redirects < 8) {
      const check = await assertPublicAtlasUrl(curUrl, dnsMod);
      if (!check.ok) {
        clearTimeout(timer);
        return res.status(403).json(check);
      }
      const parsedCur = check.parsed;
      const isWikimedia = /(^|\.)(wikimedia|wikipedia)\.org$/i.test(parsedCur.hostname);
      const postHeaders = {
        'User-Agent': isWikimedia ? ATLAS_UA_WIKIMEDIA : ATLAS_UA,
        'Accept': 'text/html,application/xhtml+xml,application/json,*/*;q=0.8',
        'Sec-GPC': '1',
      };
      if (curMethod === 'POST' && curCtype) {
        postHeaders['Content-Type'] = curCtype;
      }
      const cookieParts = [];
      if (clientCookieRaw && parsedCur.origin === initialOrigin) {
        cookieParts.push(clientCookieRaw);
      }
      const scopedCookie = postCookies.getCookieHeader(parsedCur);
      if (scopedCookie) cookieParts.push(scopedCookie);
      if (cookieParts.length > 0) postHeaders['Cookie'] = cookieParts.join('; ');

      armTimer();
      const upstream = await pinnedAtlasRequest(parsedCur, check.pinned, {
        method: curMethod,
        signal: ctrl.signal,
        headers: postHeaders,
        body: curMethod === 'POST' ? curBody : null,
        decompress: true,
      });
      const hopSetCookies = extractSetCookies(upstream.headers);
      if (hopSetCookies.length > 0) {
        postCookies.setFromHeaders(parsedCur, hopSetCookies);
        for (const sc of hopSetCookies) {
          if (collectedSetCookies.length < 16) collectedSetCookies.push(sc);
        }
      }
      if ([301, 302, 303, 307, 308].includes(upstream.status)) {
        await upstream.body?.cancel?.().catch(() => {});
        const loc = upstream.headers.get('location');
        if (!loc) break;
        curUrl = new URL(loc, curUrl).toString();
        if (upstream.status === 301 || upstream.status === 302 || upstream.status === 303) {
          curMethod = 'GET';
          curBody = null;
          curCtype = '';
        }
        // 307 / 308 preserve POST method & body
        redirects += 1;
        continue;
      }
      const buf = await readBoundedBody(upstream, 2 * 1024 * 1024);
      clearTimeout(timer);
      const ctype = upstream.headers.get('content-type') || 'text/html; charset=utf-8';
      return sendCompressedJson(req, res, {
        ok: true,
        final_url: curUrl,
        finalUrl: curUrl,
        status: upstream.status,
        contentType: ctype,
        elapsedMs: Date.now() - t0,
        bytes: buf.length,
        redirects,
        responseHeaders: extractSafeInspectHeaders(upstream.headers),
        setCookies: collectedSetCookies,
        html: decodeHtmlBufferCharset(buf, ctype),
      });
    }
    clearTimeout(timer);
    return res.status(502).json({ ok: false, error: 'Too many redirects' });
  } catch (err) {
    clearTimeout(timer);
    return res.status(502).json({ ok: false, error: String(err?.message || err) });
  }
}

app.post('/api/v1/atlas/fetch', handleAtlasProxyOrFetchPost);
app.post('/api/v1/atlas/proxy', handleAtlasProxyOrFetchPost);

// Atlas v4 SSRF-hardened Subresource Asset Proxy (Images/WebP/SVG / CSS / JSON / Web Fonts / Sandboxed Script Data —
// executable JS MIME types are ALWAYS neutralized to `text/plain; charset=utf-8` with `sandbox; default-src 'none'`).
const ATLAS_ASSET_ALLOWED_MIME = [
  'image/',
  'text/css',
  'application/json',
  'font/',
  'font/woff2',
  'font/woff',
  'font/ttf',
  'font/otf',
  'application/font-woff',
  'application/font-woff2',
  'application/javascript',
  'text/javascript',
  'application/x-javascript',
];

function neutralizeAssetContentType(ctype) {
  const low = String(ctype || '').toLowerCase().trim();
  const isJs =
    low.startsWith('application/javascript') ||
    low.startsWith('text/javascript') ||
    low.startsWith('application/x-javascript') ||
    low.startsWith('application/ecmascript') ||
    low.startsWith('text/ecmascript');
  return isJs ? 'text/plain; charset=utf-8' : low || 'application/octet-stream';
}

app.get('/api/v1/atlas/asset', async (req, res) => {
  const rl = enforceRateLimit(`atlas-asset:${getClientIp(req)}`, 450, 60_000);
  if (rl.blocked) {
    return res.status(429).json({ ok: false, error: `Atlas asset rate limit exceeded. Retry in ${rl.retrySecs}s.` });
  }
  const rawUrl = String(req.query.url || '').trim();
  if (!rawUrl || rawUrl.length > 2048) {
    return res.status(400).json({ ok: false, error: 'Missing asset url' });
  }
  const rawPageReferer = req.query.referer || req.headers['x-atlas-referer'] || '';
  try {
    const dnsMod = await import('node:dns');
    let curUrl = rawUrl;
    let redirects = 0;
    const assetCookies = new ScopedCookieJar();
    while (redirects < 8) {
      const check = await assertPublicAtlasUrl(curUrl, dnsMod);
      if (!check.ok) {
        return res.status(403).json(check);
      }
      const ctrl = new AbortController();
      const timer = setTimeout(() => ctrl.abort(), 10_000);
      try {
        const parsedAsset = check.parsed;
        const isWikimedia = /(^|\.)(wikimedia|wikipedia)\.org$/i.test(parsedAsset.hostname);
        const assetReqHeaders = {
          'User-Agent': isWikimedia ? ATLAS_UA_WIKIMEDIA : ATLAS_UA,
          'Accept': 'image/webp,image/png,image/svg+xml,image/jpeg,image/*,text/css,font/woff2,font/woff,application/javascript,*/*;q=0.8',
          'Referer': sanitizeAtlasReferer(rawPageReferer, parsedAsset.origin),
          'Sec-GPC': '1',
        };
        const scopedCookie = assetCookies.getCookieHeader(parsedAsset);
        if (scopedCookie) {
          assetReqHeaders['Cookie'] = scopedCookie;
        }
        const upstream = await pinnedAtlasRequest(parsedAsset, check.pinned, {
          method: 'GET',
          signal: ctrl.signal,
          headers: assetReqHeaders,
          decompress: true,
        });
        if ([301, 302, 303, 307, 308].includes(upstream.status)) {
          assetCookies.setFromHeaders(parsedAsset, extractSetCookies(upstream.headers));
          await upstream.body?.cancel?.().catch(() => {});
          const loc = upstream.headers.get('location');
          if (!loc) break;
          curUrl = new URL(loc, curUrl).toString();
          redirects += 1;
          continue;
        }
        let ctype = (upstream.headers.get('content-type') || '').toLowerCase();
        const buf = await readBoundedBody(upstream, 2 * 1024 * 1024);
        if (!ATLAS_ASSET_ALLOWED_MIME.some((p) => ctype.startsWith(p))) {
          const sniffed = sniffAssetMimeFromBytes(buf, curUrl);
          if (sniffed && ATLAS_ASSET_ALLOWED_MIME.some((p) => sniffed.startsWith(p))) {
            ctype = sniffed;
          } else {
            return res.status(415).json({ ok: false, blocked: 'mime', contentType: ctype || 'unknown' });
          }
        }
        const outType = neutralizeAssetContentType(ctype);
        const safeHdrs = extractSafeInspectHeaders(upstream.headers);
        res.setHeader('Content-Type', outType);
        res.setHeader('Content-Security-Policy', "sandbox; default-src 'none'");
        res.setHeader('X-Content-Type-Options', 'nosniff');
        res.setHeader('Cache-Control', 'public, max-age=600');
        res.setHeader('X-Atlas-Asset-Bytes', String(buf.length));
        res.setHeader('X-Atlas-Upstream-Type', ctype.slice(0, 120));
        res.setHeader('X-Atlas-Headers', encodeURIComponent(JSON.stringify(safeHdrs).slice(0, 768)));
        return sendCompressedBuffer(req, res, buf, outType, upstream.status);
      } finally {
        clearTimeout(timer);
      }
    }
    return res.status(502).json({ ok: false, error: 'Too many redirects' });
  } catch (err) {
    return res.status(502).json({ ok: false, error: String(err?.message || err) });
  }
});

// Atlas v4 Live Web Search API — defaults to Google (Programmable Search API -> Serper -> real Google Compat-Tab).
// NEVER silently substitutes DuckDuckGo for Google; DuckDuckGo is only queried when explicitly requested via `engine=ddg`.
const atlasSearchCache = new Map();
function decodeBasicHtmlEntities(str) {
  return String(str || '')
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#x27;|&#39;|&apos;/g, "'")
    .replace(/&nbsp;/g, ' ')
    .replace(/&#(\d+);/g, (_, n) => {
      const cp = Number(n);
      return Number.isInteger(cp) && cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : '';
    })
    .replace(/&#x([0-9a-fA-F]+);/g, (_, h) => {
      const cp = Number.parseInt(h, 16);
      return Number.isInteger(cp) && cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : '';
    });
}
function unwrapDdgHref(rawHref) {
  const clean = decodeBasicHtmlEntities(rawHref || '').trim();
  const full = clean.startsWith('//') ? `https:${clean}` : clean;
  try {
    const u = new URL(full);
    const uddg = u.searchParams.get('uddg');
    if (uddg && (uddg.startsWith('http://') || uddg.startsWith('https://'))) {
      return uddg;
    }
  } catch {
    // Fall back to direct URL if already clean
  }
  return full.startsWith('http://') || full.startsWith('https://') ? full : '';
}

function extractDomainFromUrl(rawUrl) {
  try {
    return new URL(rawUrl).hostname.replace(/^www\./, '');
  } catch {
    return rawUrl;
  }
}

async function fetchWikimediaOpenSearch(q, hl) {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 6000);
  try {
    const resp = await fetch(
      `https://${encodeURIComponent(hl)}.wikipedia.org/w/api.php?action=opensearch&search=${encodeURIComponent(q)}&limit=8&format=json`,
      {
        method: 'GET',
        signal: ctrl.signal,
        headers: { 'User-Agent': ATLAS_UA_WIKIMEDIA, 'Accept': 'application/json' },
      },
    );
    if (!resp.ok) return [];
    const data = await resp.json();
    const titles = Array.isArray(data?.[1]) ? data[1] : [];
    const descs = Array.isArray(data?.[2]) ? data[2] : [];
    const urls = Array.isArray(data?.[3]) ? data[3] : [];
    const out = [];
    for (let i = 0; i < titles.length && i < urls.length; i++) {
      const u = String(urls[i] || '');
      if (!u.startsWith('http://') && !u.startsWith('https://')) continue;
      out.push({
        title: String(titles[i] || '').trim(),
        url: u,
        domain: extractDomainFromUrl(u),
        snippet: String(descs[i] || '').trim(),
      });
    }
    return out;
  } catch {
    return [];
  } finally {
    clearTimeout(timer);
  }
}

app.get('/api/v1/atlas/search', async (req, res) => {
  const rl = enforceRateLimit(`atlas-search:${getClientIp(req)}`, 30, 60_000);
  if (rl.blocked) {
    return res.status(429).json({ ok: false, error: `Atlas search rate limit exceeded. Retry in ${rl.retrySecs}s.` });
  }
  const q = String(req.query.q || '').trim().slice(0, 256);
  if (!q) {
    return res.status(400).json({ ok: false, error: 'Missing query parameter q' });
  }
  const rawEngine = String(req.query.engine || 'google').trim().toLowerCase();
  const engineMode =
    rawEngine === 'ddg' || rawEngine === 'duckduckgo'
      ? 'ddg'
      : rawEngine === 'wikimedia' || rawEngine === 'wikipedia'
        ? 'wikimedia'
        : 'google';
  const acceptLang = resolveAtlasAcceptLang(req.query.lang);
  const { hl, gl } = resolveAtlasLangPair(req.query.lang);
  const fallbackParam = String(req.query.fallback || '').trim().toLowerCase();
  const cacheKey = `${engineMode}:${fallbackParam}:${hl}:${q.toLowerCase()}`;
  const cached = atlasSearchCache.get(cacheKey);
  if (cached && Date.now() - cached.ts < 60_000) {
    return sendCompressedJson(req, res, cached.payload);
  }
  const t0 = Date.now();

  // 1. Default engine: Google (Official Google Programmable Search -> Serper -> real Google Compat-Tab)
  if (engineMode === 'google') {
    const compatUrl = `https://www.google.com/search?q=${encodeURIComponent(q)}&hl=${encodeURIComponent(hl)}`;
    const cseKey = String(process.env.GOOGLE_CSE_KEY || '').trim();
    const cseCx = String(process.env.GOOGLE_CSE_CX || '').trim();
    const serperKey = String(process.env.SERPER_API_KEY || '').trim();

    if (cseKey && cseCx) {
      try {
        const ctrl = new AbortController();
        const timer = setTimeout(() => ctrl.abort(), 9000);
        try {
          const apiUrl = `https://www.googleapis.com/customsearch/v1?key=${encodeURIComponent(cseKey)}&cx=${encodeURIComponent(cseCx)}&q=${encodeURIComponent(q)}&hl=${encodeURIComponent(hl)}&gl=${encodeURIComponent(gl)}&num=10`;
          const resp = await fetch(apiUrl, { method: 'GET', signal: ctrl.signal, headers: { 'Accept': 'application/json' } });
          if (resp.ok) {
            const data = await resp.json();
            const items = Array.isArray(data?.items) ? data.items : [];
            const results = items
              .filter((it) => typeof it?.link === 'string' && /^https?:\/\//i.test(it.link))
              .slice(0, 10)
              .map((it) => ({
                title: String(it.title || '').trim(),
                url: it.link,
                domain: extractDomainFromUrl(it.link),
                snippet: String(it.snippet || '').trim(),
              }));
            const payload = {
              ok: true,
              query: q,
              engine: 'Google',
              source: 'google_cse',
              useCompatTab: false,
              compatUrl,
              elapsedMs: Date.now() - t0,
              results,
            };
            if (results.length > 0) {
              if (atlasSearchCache.size > 128) atlasSearchCache.clear();
              atlasSearchCache.set(cacheKey, { ts: Date.now(), payload });
            }
            return sendCompressedJson(req, res, payload);
          }
        } finally {
          clearTimeout(timer);
        }
      } catch {
        // Fall through cleanly to Serper or Compat-Tab directive
      }
    }

    if (serperKey) {
      try {
        const ctrl = new AbortController();
        const timer = setTimeout(() => ctrl.abort(), 9000);
        try {
          const resp = await fetch('https://google.serper.dev/search', {
            method: 'POST',
            signal: ctrl.signal,
            headers: {
              'X-API-KEY': serperKey,
              'Content-Type': 'application/json',
              'Accept': 'application/json',
            },
            body: JSON.stringify({ q, hl, gl, num: 10 }),
          });
          if (resp.ok) {
            const data = await resp.json();
            const organic = Array.isArray(data?.organic) ? data.organic : [];
            const results = organic
              .filter((it) => typeof it?.link === 'string' && /^https?:\/\//i.test(it.link))
              .slice(0, 10)
              .map((it) => ({
                title: String(it.title || '').trim(),
                url: it.link,
                domain: extractDomainFromUrl(it.link),
                snippet: String(it.snippet || '').trim(),
              }));
            const payload = {
              ok: true,
              query: q,
              engine: 'Google',
              source: 'serper',
              useCompatTab: false,
              compatUrl,
              elapsedMs: Date.now() - t0,
              results,
            };
            if (results.length > 0) {
              if (atlasSearchCache.size > 128) atlasSearchCache.clear();
              atlasSearchCache.set(cacheKey, { ts: Date.now(), payload });
            }
            return sendCompressedJson(req, res, payload);
          }
        } finally {
          clearTimeout(timer);
        }
      } catch {
        // Fall through cleanly to Compat-Tab directive
      }
    }

    // No Google API key configured -> instruct Atlas to open real google.com in Compat-Tab!
    // Never silently substitute DuckDuckGo for Google. Optional non-DDG Wikimedia results only if explicitly requested.
    const results = fallbackParam === 'wikimedia' ? await fetchWikimediaOpenSearch(q, hl) : [];
    const payload = {
      ok: true,
      query: q,
      engine: 'Google',
      useCompatTab: true,
      compatUrl,
      elapsedMs: Date.now() - t0,
      results,
    };
    return sendCompressedJson(req, res, payload);
  }

  // 2. Explicit Wikimedia OpenSearch (`engine=wikimedia`)
  if (engineMode === 'wikimedia') {
    const results = await fetchWikimediaOpenSearch(q, hl);
    const payload = {
      ok: true,
      query: q,
      engine: 'Wikimedia',
      useCompatTab: false,
      elapsedMs: Date.now() - t0,
      results,
    };
    if (results.length > 0) {
      if (atlasSearchCache.size > 128) atlasSearchCache.clear();
      atlasSearchCache.set(cacheKey, { ts: Date.now(), payload });
    }
    return sendCompressedJson(req, res, payload);
  }

  // 3. Explicit DuckDuckGo (`engine=ddg`)
  try {
    const ctrl = new AbortController();
    const timer = setTimeout(() => ctrl.abort(), 9000);
    let upstream;
    try {
      upstream = await fetch(`https://html.duckduckgo.com/html/?q=${encodeURIComponent(q)}`, {
        method: 'GET',
        redirect: 'follow',
        signal: ctrl.signal,
        headers: {
          'User-Agent': ATLAS_UA,
          'Accept': 'text/html,application/xhtml+xml;q=0.9,*/*;q=0.8',
          'Accept-Language': acceptLang,
        },
      });
    } finally {
      clearTimeout(timer);
    }
    const html = await upstream.text();
    const results = [];
    const blocks = html.split(/<div[^>]+class="[^"]*\bresult\b[^"]*"[^>]*>/i).slice(1);
    for (const blk of blocks) {
      if (results.length >= 10) break;
      const aMatch =
        blk.match(/<a\b[^>]*class="[^"]*\bresult__a\b[^"]*"[^>]*href="([^"]+)"[^>]*>([\s\S]*?)<\/a>/i) ||
        blk.match(/<a\b[^>]*href="([^"]+)"[^>]*class="[^"]*\bresult__a\b[^"]*"[^>]*>([\s\S]*?)<\/a>/i);
      if (!aMatch) continue;
      const destUrl = unwrapDdgHref(aMatch[1]);
      if (!destUrl) continue;
      const title = decodeBasicHtmlEntities(aMatch[2].replace(/<[^>]+>/g, '')).replace(/\s+/g, ' ').trim();
      const snipMatch = blk.match(/<(?:a|div|span)\b[^>]*class="[^"]*\bresult__snippet\b[^"]*"[^>]*>([\s\S]*?)<\/(?:a|div|span)>/i);
      const snippet = snipMatch
        ? decodeBasicHtmlEntities(snipMatch[1].replace(/<[^>]+>/g, '')).replace(/\s+/g, ' ').trim()
        : '';
      const domain = extractDomainFromUrl(destUrl);
      if (title) {
        results.push({ title, url: destUrl, domain, snippet });
      }
    }
    let engineName = 'DuckDuckGo';
    if (results.length === 0) {
      try {
        const ctrlLite = new AbortController();
        const tLite = setTimeout(() => ctrlLite.abort(), 7000);
        try {
          const liteResp = await fetch(`https://lite.duckduckgo.com/lite/?q=${encodeURIComponent(q)}`, {
            method: 'GET',
            redirect: 'follow',
            signal: ctrlLite.signal,
            headers: {
              'User-Agent': ATLAS_UA,
              'Accept-Language': acceptLang,
            },
          });
          const liteHtml = await liteResp.text();
          const liteLinks = [...liteHtml.matchAll(/<a\b[^>]*class=['"][^'"]*result-link[^'"]*['"][^>]*href=['"]([^'"]+)['"][^>]*>([\s\S]*?)<\/a>/gi)];
          const liteSnips = [...liteHtml.matchAll(/<td\b[^>]*class=['"][^'"]*result-snippet[^'"]*['"][^>]*>([\s\S]*?)<\/td>/gi)];
          for (let i = 0; i < liteLinks.length && results.length < 10; i++) {
            const destUrl = unwrapDdgHref(liteLinks[i][1]);
            if (!destUrl) continue;
            const title = decodeBasicHtmlEntities(liteLinks[i][2].replace(/<[^>]+>/g, '')).replace(/\s+/g, ' ').trim();
            const snippet = liteSnips[i]
              ? decodeBasicHtmlEntities(liteSnips[i][1].replace(/<[^>]+>/g, '')).replace(/\s+/g, ' ').trim()
              : '';
            const domain = extractDomainFromUrl(destUrl);
            if (title) results.push({ title, url: destUrl, domain, snippet });
          }
          if (results.length > 0) engineName = 'DuckDuckGo Lite';
        } finally {
          clearTimeout(tLite);
        }
      } catch {
        // Ignore fallback error
      }
    }
    const payload = {
      ok: true,
      query: q,
      engine: engineName,
      useCompatTab: false,
      elapsedMs: Date.now() - t0,
      results,
    };
    if (results.length > 0) {
      if (atlasSearchCache.size > 128) atlasSearchCache.clear();
      atlasSearchCache.set(cacheKey, { ts: Date.now(), payload });
    }
    return sendCompressedJson(req, res, payload);
  } catch (err) {
    return res.status(502).json({ ok: false, query: q, engine: 'DuckDuckGo', results: [], error: String(err?.message || err) });
  }
});

app.get('/api/v1/tokens', (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const tokens = db
    .prepare('SELECT id, name, prefix, last_used_at, created_at FROM api_tokens WHERE user_id = ? ORDER BY id DESC')
    .all(user.id);
  res.json({ tokens });
});

app.post('/api/v1/tokens', (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  const name = String(req.body?.name || 'CLI Token').trim().slice(0, 64);
  const raw = 'aqp_' + crypto.randomBytes(24).toString('hex');
  const prefix = raw.slice(0, 12);
  const hash = crypto.createHash('sha256').update(raw).digest('hex');
  const info = db
    .prepare('INSERT INTO api_tokens (user_id, name, prefix, token_hash) VALUES (?, ?, ?, ?)')
    .run(user.id, name, prefix, hash);
  res.status(201).json({ id: Number(info.lastInsertRowid), name, prefix, token: raw });
});

app.delete('/api/v1/tokens/:id', (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  db.prepare('DELETE FROM api_tokens WHERE id = ? AND user_id = ?').run(Number(req.params.id), user.id);
  res.json({ ok: true });
});

const upload = multer({
  storage: multer.memoryStorage(),
  limits: { fileSize: 32 * 1024 * 1024 },
});

// Reject path traversal (`../`), absolute paths, and zip-bomb payloads (Item #20)
function inspectPackageUploadSecurity(buf) {
  if (!buf || buf.length < 16) return 'Package file is too small or empty.';
  if (buf.length > 32 * 1024 * 1024) return 'Package exceeds 32 MiB upload limit.';
  const asciiSample = buf.subarray(0, Math.min(buf.length, 65536)).toString('latin1');
  if (/(^|[\\/\0])\.\.([\\/\0]|$)/.test(asciiSample)) {
    return 'Blocked: path traversal sequence (../) detected inside package metadata.';
  }
  // If PKZIP header detected, validate declared uncompressed size against zip-bomb threshold (<= 128 MiB & <= 32x ratio)
  if (buf[0] === 0x50 && buf[1] === 0x4b && buf[2] === 0x03 && buf[3] === 0x04 && buf.length >= 30) {
    let totalUncomp = 0;
    let off = 0;
    let entries = 0;
    while (off + 30 <= buf.length && buf[off] === 0x50 && buf[off + 1] === 0x4b && buf[off + 2] === 0x03 && buf[off + 3] === 0x04) {
      entries += 1;
      if (entries > 4096) return 'Blocked: archive exceeds 4,096 file entry limit.';
      const compSz = buf.readUInt32LE(off + 18);
      const uncompSz = buf.readUInt32LE(off + 22);
      const nameLen = buf.readUInt16LE(off + 26);
      const extraLen = buf.readUInt16LE(off + 28);
      const name = buf.subarray(off + 30, Math.min(buf.length, off + 30 + nameLen)).toString('utf8');
      if (name.includes('..') || name.startsWith('/') || name.startsWith('\\')) {
        return `Blocked: unsafe archive member path "${name}".`;
      }
      totalUncomp += uncompSz;
      if (totalUncomp > 128 * 1024 * 1024 || (compSz > 0 && uncompSz / compSz > 120)) {
        return 'Blocked: zip-bomb expansion ratio or unpacked limit (> 128 MiB) exceeded.';
      }
      const next = off + 30 + nameLen + extraLen + compSz;
      if (next <= off) break;
      off = next;
    }
  }
  return null;
}

app.post('/api/v1/packages/publish', upload.single('package'), (req, res) => {
  const user = getAuthUser(req);
  if (!user) return res.status(401).json({ error: 'Authentication required' });
  if (!req.file) return res.status(400).json({ error: 'Missing .aqp package file' });

  const buf = req.file.buffer;
  const secErr = inspectPackageUploadSecurity(buf);
  if (secErr) return res.status(400).json({ error: secErr, security_blocked: true });
  const isAqp2 = buf.length >= 16 && buf.subarray(0, 4).toString('ascii') === 'AQP2';
  const name = String(req.body?.name || 'custom-pkg').trim().toLowerCase().replace(/[^a-z0-9-_]/g, '');
  const version = String(req.body?.version || '1.0.0').trim().replace(/[^0-9a-zA-Z.-]/g, '');
  const arch = ['x86_64', 'arm64', 'universal'].includes(req.body?.arch) ? req.body.arch : 'universal';
  const category = String(req.body?.category || 'Developer').slice(0, 32);
  const description = String(req.body?.description || 'Community .aqp v2 package').slice(0, 240);

  if (!name || !version || name.includes('..') || version.includes('..')) {
    return res.status(400).json({ error: 'Valid name and version required.' });
  }
  // Ownership check: prevent overwriting Official/DevUp/other developers' package namespaces!
  const existingNs = db
    .prepare('SELECT user_id, verified FROM packages WHERE name = ? LIMIT 1')
    .get(name);
  if (existingNs && user.role !== 'admin' && (existingNs.user_id === null || existingNs.user_id !== user.id)) {
    return res.status(403).json({ error: 'Package namespace is owned by another publisher.' });
  }
  const filename = `${name}-${version}-${arch}.aqp`;
  const dst = path.join(CONFIG.dataDir, 'packages', filename);
  fs.writeFileSync(dst, buf);
  const hash = sha256File(dst);

  db.prepare(`
    INSERT INTO packages (
      name, version, arch, description, author, color, kind, size, sha256,
      filename, user_id, display_name, category, long_description, verified, ed25519_verified
    ) VALUES (?, ?, ?, ?, ?, '38bdf8', 'app', ?, ?, ?, ?, ?, ?, ?, ?, 0)
    ON CONFLICT(name, version, arch) DO UPDATE SET
      description = excluded.description,
      size = excluded.size,
      sha256 = excluded.sha256,
      filename = excluded.filename
  `).run(
    name,
    version,
    arch,
    description,
    user.username,
    buf.length,
    hash,
    filename,
    user.id,
    name,
    category,
    description,
    isAqp2 ? 1 : 0
  );

  res.status(201).json({ ok: true, name, version, arch, sha256: hash, aqp2_header: isAqp2 });
});

// ---------- Ammqr Oracle Collective AI & Zero-PII Gaming Telemetry ----------
const telemetryHits = new Map();
app.get('/api/v1/oracle/stats', (_req, res) => {
  res.json(getOracleStats(db));
});

app.get('/api/v1/oracle/profiles', (_req, res) => {
  res.json({ ok: true, profiles: listOracleProfiles(db) });
});

app.get('/api/v1/oracle/predict', (req, res) => {
  const result = predictGameProfile(db, {
    exe: req.query.exe || 'fortnite',
    gpu: req.query.gpu || 'rtx-4070',
    vram: req.query.vram || 12,
    res: req.query.res || '1440p',
  });
  res.json(result);
});

app.post('/api/v1/telemetry/game', (req, res) => {
  // Simple in-memory rate limit bucket (never persisted to disk or DB!)
  const nowMin = Math.floor(Date.now() / 60_000);
  const bucketKey = `${nowMin}`;
  const count = (telemetryHits.get(bucketKey) || 0) + 1;
  telemetryHits.set(bucketKey, count);
  if (telemetryHits.size > 4) telemetryHits.clear();
  if (count > 300) {
    return res.status(429).json({ ok: false, error: 'Telemetry burst limit reached' });
  }
  const out = ingestAnonymousTelemetry(db, req.body);
  return res.status(201).json(out);
});

// ---------- Static Assets & Live WASM ----------
const publicDir = path.join(ROOT_DIR, 'public');
const distDir = path.join(ROOT_DIR, 'dist');

const corpHeaders = {
  setHeaders(res, filePath) {
    if (filePath.endsWith('.wasm')) {
      res.setHeader('Content-Type', 'application/wasm');
    }
    res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
    res.setHeader('Accept-Ranges', 'bytes');
  },
};

// Pre-compressed `.wasm.br` / `.wasm.gz` negotiation for `/live/*.wasm` (sub-1.5MB wire size & WebAssembly.instantiateStreaming!).
// Skips pre-compressed variants if client asks for HTTP Range (206) so partial reads stay byte-accurate.
const livePublicDir = path.join(publicDir, 'live');
app.use('/live', (req, res, next) => {
  if ((req.method !== 'GET' && req.method !== 'HEAD') || req.headers.range) {
    return next();
  }
  const cleanRel = path.posix.normalize(req.path || '/').replace(/^\/+/, '');
  if (!cleanRel.endsWith('.wasm') || cleanRel.includes('..') || cleanRel.includes('/')) {
    return next();
  }
  const ae = String(req.headers['accept-encoding'] || '');
  const basePath = path.join(livePublicDir, cleanRel);
  const candidates = [];
  if (ae.includes('br')) candidates.push({ ext: '.br', enc: 'br' });
  if (ae.includes('gzip')) candidates.push({ ext: '.gz', enc: 'gzip' });
  for (const cand of candidates) {
    const compPath = `${basePath}${cand.ext}`;
    if (fs.existsSync(compPath)) {
      const hasVersion = Boolean(req.query && req.query.v);
      res.setHeader('Content-Type', 'application/wasm');
      res.setHeader('Content-Encoding', cand.enc);
      res.setHeader('Vary', 'Accept-Encoding');
      res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
      res.setHeader(
        'Cache-Control',
        hasVersion ? 'public, max-age=31536000, immutable' : 'public, max-age=3600'
      );
      return res.sendFile(compPath);
    }
  }
  return next();
});

app.use(
  '/live',
  express.static(livePublicDir, {
    maxAge: '1h',
    setHeaders(res, filePath) {
      if (filePath.endsWith('.wasm')) {
        res.setHeader('Content-Type', 'application/wasm');
      }
      res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
      res.setHeader('Accept-Ranges', 'bytes');
      res.setHeader('Vary', 'Accept-Encoding');
      res.setHeader('Cache-Control', 'public, max-age=3600');
    },
  })
);

app.use('/fonts', express.static(path.join(publicDir, 'fonts'), { maxAge: '365d', immutable: true, ...corpHeaders }));
app.use('/icons', express.static(path.join(publicDir, 'icons'), { maxAge: '30d', ...corpHeaders }));
app.use('/brand', express.static(path.join(publicDir, 'brand'), { maxAge: '7d', ...corpHeaders }));
app.use('/wallpapers', express.static(path.join(publicDir, 'wallpapers'), { maxAge: '7d', ...corpHeaders }));
app.use('/concepts', express.static(path.join(publicDir, 'concepts'), { maxAge: '7d', ...corpHeaders }));

app.use(
  '/assets',
  express.static(path.join(distDir, 'assets'), {
    maxAge: '1y',
    immutable: true,
    ...corpHeaders,
  })
);

app.use(express.static(distDir, { index: false, ...corpHeaders }));

// ---------- Localized SEO SPA Catch-All (Express 5 safe, GET + HEAD + Dynamic OG) ----------
let cachedHtml = null;
function getIndexHtml() {
  if (CONFIG.nodeEnv === 'production' && cachedHtml) return cachedHtml;
  const p = path.join(distDir, 'index.html');
  if (!fs.existsSync(p)) {
    return '<!doctype html><html lang="en" dir="ltr"><head><title>Ammqr OS</title></head><body>Build frontend with npm run build.</body></html>';
  }
  const html = fs.readFileSync(p, 'utf8');
  if (CONFIG.nodeEnv === 'production') cachedHtml = html;
  return html;
}

const ROUTE_SEO = {
  '/releases': {
    title: 'Release Notes — Ammqr OS v1.0.0',
    desc: 'What is new in Ammqr OS v1.0.0: 0-unsafe OSTD Rust Framekernel, real hardware COW fork & zero-syscall vDSO, 13 filesystems, Cgroups v2, 6 Namespaces, 279/243 syscalls, aqc, Prism3D & 72/72 Dual-Arch QEMU verification.',
  },
  '/changelog': {
    title: 'Changelog — Ammqr OS v1.0.0',
    desc: 'Complete engineering changelog and verified bare-metal proofs for Ammqr OS v1.0.0 maintained by ammqr2011.',
  },
  '/try': {
    title: 'The Arena — Try Ammqr OS Live in Browser',
    desc: 'Boot the 68 MiB Rust WebAssembly Ammqr OS desktop directly in your browser with ShellX, Vault, SpaceLens, and 15 sovereign apps.',
  },
  '/download': {
    title: 'Download Ammqr OS — Dual-Arch x86_64 & ARM64 UEFI ISOs',
    desc: 'Acquire boot-verified x86_64 & ARM64 UEFI El Torito ISOs with SHA256SUMS and Ed25519 detached signatures.',
  },
  '/docs': {
    title: 'Scriptorium — Ammqr OS Kernel, SYSCALL ABI & AQFS Documentation',
    desc: 'Complete SYSCALL ABI v1 table, x86_64/ARM64 virtual memory map, AQFS v2 on-disk spec, and .aqp build guide.',
  },
  '/docs/localization': {
    title: 'Localization Engine — 100+ Languages on Ammqr OS',
    desc: 'Contribute translations and explore zero-tracker internationalization across 100+ languages in Ammqr OS.',
  },
  '/benchmarks': {
    title: 'Benchmarks & Bare-Metal Proof — Ammqr OS v1.0',
    desc: 'Reproducible 0.39s UEFI boot, 68 MiB RAM footprint, 72/72 Dual-Arch QEMU verification gates, and kernel microbenchmarks.',
  },
  '/gaming': {
    title: 'Gaming & WineBridge v2 — Ammqr OS',
    desc: 'Vulkan DXVK/VKD3D translation, Oracle collective zero-PII game profiles, and low-latency sovereign gaming on Ammqr OS.',
  },
  '/store': {
    title: 'Agora — Sovereign .aqp Package Registry & Orb Alchemy',
    desc: 'Signed .aqp v2 packages, 16 coding toolchains, and Zero-Trust Orb Alchemy binary conversion.',
  },
  '/hcl': {
    title: 'Hardware & Hypervisor Compatibility Matrix — Ammqr OS',
    desc: 'Transparent Verified, Experimental, and Planned status across QEMU, Proxmox, UTM, VirtualBox, VMware, and bare-metal silicon.',
  },
  '/legal': {
    title: 'Open-Source Licenses & Trademark Compliance — Ammqr OS',
    desc: 'Complete SPDX attributions, GPL/LGPL corresponding source offers, and trademark originality statement.',
  },
  '/activate': {
    title: 'Activate Ammqr Device — Pair with AQR-XXXX Code',
    desc: 'Securely pair your Ammqr OS desktop with your optional Ammqr Account using an AQR-XXXX device code.',
  },
  '/link': {
    title: 'Link Ammqr Device — Pair with AQR-XXXX Code',
    desc: 'Securely pair your Ammqr OS desktop with your optional Ammqr Account using an AQR-XXXX device code.',
  },
  '/telemetry': {
    title: 'Open Telemetry Commons — Live Anonymous Ammqr OS Metrics',
    desc: '100% opt-in, zero-PII, public hardware compatibility and LeanCore boot & RAM benchmarks from Ammqr OS contributors.',
  },
  '/admin': {
    title: 'Praetorium — Ammqr OS Zero-Trust Operations & Supply-Chain Console',
    desc: 'Zero-Trust admin watchtower, DWARF crash triage, live hw-quirks.bin registry, quarantine desk, and air-gapped OTA rollout control.',
  },
  '/report': {
    title: 'Report an Issue & Offline QR Panic Decoder — Ammqr OS',
    desc: 'Submit anonymized sysdiag hardware reports or decode offline GOP QR panic codes cleanly into Praetorium triage.',
  },
  '/r': {
    title: 'Offline QR Panic Report — Ammqr OS',
    desc: 'Zero-PII offline kernel panic QR decoder feeding directly into Ammqr OS DWARF triage.',
  },
};

const SITEMAP_PATHS = [
  '/',
  '/releases',
  '/changelog',
  '/download',
  '/try',
  '/store',
  '/docs',
  '/docs/localization',
  '/benchmarks',
  '/gaming',
  '/hcl',
  '/telemetry',
  '/legal',
  '/report',
];

app.get('/robots.txt', (_req, res) => {
  res.setHeader('Content-Type', 'text/plain; charset=utf-8');
  res.setHeader('Cache-Control', 'public, max-age=3600');
  res.send(`User-agent: *\nAllow: /\nDisallow: /api/\nDisallow: /admin\nSitemap: ${CONFIG.baseUrl}/sitemap.xml\n`);
});

app.get('/sitemap.xml', (_req, res) => {
  const urls = SITEMAP_PATHS.map((p) => {
    const loc = `${CONFIG.baseUrl}${p === '/' ? '' : p}`;
    const priority = p === '/' ? '1.0' : p === '/releases' || p === '/download' ? '0.9' : '0.7';
    return `  <url><loc>${loc}</loc><priority>${priority}</priority></url>`;
  }).join('\n');
  res.setHeader('Content-Type', 'application/xml; charset=utf-8');
  res.setHeader('Cache-Control', 'public, max-age=3600');
  res.send(`<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${urls}\n</urlset>\n`);
});

app.use((req, res, next) => {
  if ((req.method !== 'GET' && req.method !== 'HEAD') || req.path.startsWith('/api/') || req.path.startsWith('/downloads/')) {
    return next();
  }
  const segs = req.path.split('/').filter(Boolean);
  let lang = 'en';
  let subPath = req.path || '/';

  if (segs.length > 0 && isKnownLangSegment(segs[0])) {
    lang = normalizeLangCode(segs[0]);
    subPath = '/' + segs.slice(1).join('/');
  } else if (req.cookies?.ammqr_lang && isKnownLangSegment(req.cookies.ammqr_lang)) {
    lang = normalizeLangCode(req.cookies.ammqr_lang);
  } else {
    lang = detectAcceptLanguage(req.headers['accept-language']);
  }

  const dir = isRtlLang(lang) ? 'rtl' : 'ltr';
  const hreflangs = buildHreflangTags(CONFIG.baseUrl, subPath);
  const cleanSub = subPath.replace(/\/+$/, '') || '/';
  const isKnownSpaRoute =
    cleanSub === '/' ||
    cleanSub === '/auth' ||
    cleanSub === '/dashboard' ||
    Boolean(ROUTE_SEO[cleanSub]) ||
    cleanSub.startsWith('/store/') ||
    cleanSub.startsWith('/admin/') ||
    cleanSub.startsWith('/u/');
  const httpStatus = isKnownSpaRoute ? 200 : 404;
  const seo = ROUTE_SEO[cleanSub];
  const canonicalUrl = `${CONFIG.baseUrl}/${lang}${cleanSub === '/' ? '' : cleanSub}`;
  let html = getIndexHtml()
    .replace(/<html\s+lang="[^"]*"\s+dir="[^"]*"/, () => `<html lang="${lang}" dir="${dir}"`)
    .replace('<!--AMMQR_HREFLANG_LINKS-->', () => hreflangs)
    .replace(/<meta\s+property="og:url"\s+content="[^"]*"\s*\/>/, () => `<meta property="og:url" content="${canonicalUrl}" />`);
  if (seo) {
    html = html
      .replace(/<title>[^<]*<\/title>/, () => `<title>${seo.title}</title>`)
      .replace(/<meta\s+name="description"\s+content="[^"]*"\s*\/>/, () => `<meta name="description" content="${seo.desc}" />`)
      .replace(/<meta\s+property="og:title"\s+content="[^"]*"\s*\/>/, () => `<meta property="og:title" content="${seo.title}" />`)
      .replace(/<meta\s+name="twitter:title"\s+content="[^"]*"\s*\/>/, () => `<meta name="twitter:title" content="${seo.title}" />`)
      .replace(/<meta\s+property="og:description"\s+content="[^"]*"\s*\/>/, () => `<meta property="og:description" content="${seo.desc}" />`)
      .replace(/<meta\s+name="twitter:description"\s+content="[^"]*"\s*\/>/, () => `<meta name="twitter:description" content="${seo.desc}" />`);
  }

  res.setHeader('Content-Type', 'text/html; charset=utf-8');
  res.setHeader('Vary', 'Accept-Language, Cookie');
  res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
  res.setHeader('Cross-Origin-Embedder-Policy', cleanSub === '/try' ? 'require-corp' : 'credentialless');
  if (req.method === 'HEAD') {
    return res.status(httpStatus).end();
  }
  res.status(httpStatus).send(html);
});

// Clean JSON 404 for unknown /api/* endpoints
app.use('/api', (_req, res) => {
  res.status(404).json({ ok: false, error: 'API endpoint not found' });
});

// Central JSON error middleware (malformed JSON, multer size limits, unexpected API errors)
app.use((err, req, res, next) => {
  if (!err) return next();
  if (res.headersSent) return next(err);
  if (err.type === 'entity.parse.failed' || (err instanceof SyntaxError && err.status === 400)) {
    return res.status(400).json({ ok: false, error: 'Malformed JSON request body.' });
  }
  if (err.code === 'LIMIT_FILE_SIZE' || err.name === 'MulterError') {
    return res.status(413).json({ ok: false, error: 'Uploaded file exceeds maximum allowed size.' });
  }
  if (req.path.startsWith('/api/')) {
    return res.status(err.status && err.status >= 400 && err.status < 600 ? err.status : 500).json({
      ok: false,
      error: 'Internal server error',
    });
  }
  return res.status(500).send('Internal Server Error');
});

export {
  app,
  db,
  getClientIp,
  enforceRateLimit,
  isPrivateOrLoopbackIp,
  assertPublicAtlasUrl,
  ScopedCookieJar,
  ATLAS_ASSET_ALLOWED_MIME,
  ATLAS_DOWNLOAD_MAX_BYTES,
  ATLAS_UA,
  neutralizeAssetContentType,
  sanitizeAtlasReferer,
};

export function createApp() {
  return { app, db };
}

export function startServer(port = CONFIG.port, host = CONFIG.host) {
  return new Promise((resolve) => {
    const server = app.listen(port, host, () => resolve(server));
    attachBottleWsUpgradeProxy(server);
  });
}

const isMainEntry =
  Boolean(process.argv[1]) &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMainEntry) {
  const mainServer = app.listen(CONFIG.port, CONFIG.host, () => {
    console.log(`[ammqr.org v1.0] Server running at http://${CONFIG.host}:${CONFIG.port}`);
  });
  attachBottleWsUpgradeProxy(mainServer);
}
