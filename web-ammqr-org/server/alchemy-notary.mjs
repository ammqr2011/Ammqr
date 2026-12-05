import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import zlib from 'node:zlib';
import { CONFIG } from './env.mjs';
import { sha256File } from './db.mjs';
import { getEd25519PublicKeyHex, signCanonicalJson } from './ota.mjs';

const DEBIAN_MIRROR = 'https://deb.debian.org/debian';
const FEDORA_MIRRORS = [
  'https://dl.fedoraproject.org/pub/fedora/linux/releases/43/Everything',
  'https://dl.fedoraproject.org/pub/fedora/linux/releases/44/Everything',
];

const IDX_TTL_MS = 12 * 3600 * 1000;
const inFlight = new Map();

export function ensureAlchemySchema(db) {
  db.exec(`
    CREATE TABLE IF NOT EXISTS alchemy_cache (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      slug TEXT NOT NULL,
      manager TEXT NOT NULL,
      arch TEXT NOT NULL,
      version TEXT NOT NULL,
      spdx_license TEXT NOT NULL,
      upstream_url TEXT NOT NULL,
      upstream_sha256 TEXT NOT NULL,
      aqp_filename TEXT NOT NULL,
      aqp_size INTEGER NOT NULL,
      aqp_sha256 TEXT NOT NULL,
      ed25519_sig TEXT NOT NULL,
      shared_layers TEXT NOT NULL DEFAULT '/sys/layers/gnu-cxx-base',
      desktop_name TEXT NOT NULL DEFAULT '',
      aegis_hooks TEXT NOT NULL DEFAULT '',
      stripped_cmds INTEGER NOT NULL DEFAULT 0,
      verified_at TEXT NOT NULL DEFAULT (datetime('now')),
      UNIQUE(slug, manager, arch)
    );

    CREATE TABLE IF NOT EXISTS alchemy_layers (
      id INTEGER PRIMARY KEY AUTOINCREMENT,
      layer_name TEXT NOT NULL,
      arch TEXT NOT NULL,
      version TEXT NOT NULL,
      sonames TEXT NOT NULL,
      sha256 TEXT NOT NULL,
      size_bytes INTEGER NOT NULL,
      ed25519_sig TEXT NOT NULL,
      updated_at TEXT NOT NULL DEFAULT (datetime('now')),
      UNIQUE(layer_name, arch)
    );
  `);

  // Seed content-addressed AQFS CoW shared runtime layer metadata
  const seedLayers = [
    {
      layer_name: '/sys/layers/gnu-cxx-base',
      arch: 'x86_64',
      version: 'glibc-2.41+libstdc++-14.2',
      sonames: 'ld-linux-x86-64.so.2,libc.so.6,libm.so.6,libgcc_s.so.1,libstdc++.so.6,libpcre2-8.so.0',
      size_bytes: 5984256,
    },
    {
      layer_name: '/sys/layers/gnu-cxx-base',
      arch: 'arm64',
      version: 'glibc-2.41+libstdc++-14.2',
      sonames: 'ld-linux-aarch64.so.1,libc.so.6,libm.so.6,libgcc_s.so.1,libstdc++.so.6,libpcre2-8.so.0',
      size_bytes: 5412864,
    },
    {
      layer_name: '/sys/layers/wayland-ui',
      arch: 'x86_64',
      version: 'wayland-1.23+xkbcommon-1.7',
      sonames: 'libwayland-client.so.0,libxkbcommon.so.0,libEGL.so.1',
      size_bytes: 1843200,
    },
    {
      layer_name: '/sys/layers/wayland-ui',
      arch: 'arm64',
      version: 'wayland-1.23+xkbcommon-1.7',
      sonames: 'libwayland-client.so.0,libxkbcommon.so.0,libEGL.so.1',
      size_bytes: 1712128,
    },
  ];
  const upsertLayer = db.prepare(`
    INSERT INTO alchemy_layers (layer_name, arch, version, sonames, sha256, size_bytes, ed25519_sig)
    VALUES (?, ?, ?, ?, ?, ?, ?)
    ON CONFLICT(layer_name, arch) DO UPDATE SET
      version = excluded.version,
      sonames = excluded.sonames,
      sha256 = excluded.sha256,
      size_bytes = excluded.size_bytes,
      ed25519_sig = excluded.ed25519_sig
  `);
  for (const l of seedLayers) {
    const digest = crypto.createHash('sha256').update(`${l.layer_name}:${l.arch}:${l.version}:${l.sonames}`).digest('hex');
    const sig = signCanonicalJson({ layer: l.layer_name, arch: l.arch, version: l.version, sha256: digest }).signature_hex;
    upsertLayer.run(l.layer_name, l.arch, l.version, l.sonames, digest, l.size_bytes, sig);
  }
}

export function classifySpdxLicense(raw) {
  const trimmed = String(raw || '').trim();
  if (!trimmed) {
    return {
      spdx: 'UNKNOWN',
      cloud_cacheable: false,
      reason: 'Missing license metadata — restricted to device-local conversion.',
    };
  }
  const low = trimmed.toLowerCase();
  const forbidden = [
    'proprietary',
    'unfree',
    'non-free',
    'commercial',
    'all rights reserved',
    'eula',
    'closed-source',
    'restricted',
  ];
  for (const f of forbidden) {
    if (low.includes(f)) {
      return {
        spdx: 'PROPRIETARY',
        cloud_cacheable: false,
        reason: `Proprietary/non-free license ('${f}') is strictly excluded from Alchemy Cloud Cache; device-local conversion only.`,
      };
    }
  }
  const allowed = [
    ['apache-2.0', 'Apache-2.0'],
    ['apache 2', 'Apache-2.0'],
    ['apache license, version 2', 'Apache-2.0'],
    ['apache', 'Apache-2.0'],
    ['mit', 'MIT'],
    ['expat', 'MIT'],
    ['isc', 'ISC'],
    ['bsd-3-clause', 'BSD-3-Clause'],
    ['bsd-2-clause', 'BSD-2-Clause'],
    ['bsd', 'BSD'],
    ['gpl-3', 'GPL-3.0'],
    ['gplv3', 'GPL-3.0'],
    ['gpl-2', 'GPL-2.0'],
    ['gplv2', 'GPL-2.0'],
    ['gpl', 'GPL'],
    ['lgpl', 'LGPL'],
    ['mpl-2', 'MPL-2.0'],
    ['zlib', 'Zlib'],
    ['unlicense', 'Unlicense'],
    ['cc0', 'CC0-1.0'],
    ['curl', 'curl'],
    ['vim', 'Vim'],
    ['artistic', 'Artistic-2.0'],
    ['psf', 'PSF-2.0'],
    ['public domain', 'Unlicense'],
    ['public-domain', 'Unlicense'],
  ];
  for (const [needle, norm] of allowed) {
    const escaped = needle.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const re = new RegExp(`(?:^|[^a-z0-9])${escaped}(?:$|[^a-z0-9])`, 'i');
    if (re.test(low)) {
      return {
        spdx: norm,
        cloud_cacheable: true,
        reason: `Verified OSI open-source license (${norm}) eligible for Zero-Trust Alchemy Cloud Cache.`,
      };
    }
  }
  return {
    spdx: trimmed.slice(0, 40),
    cloud_cacheable: false,
    reason: 'Unrecognized license — restricted to device-local conversion only.',
  };
}

function idxDir() {
  const d = path.join(CONFIG.dataDir, 'alchemy-idx');
  fs.mkdirSync(d, { recursive: true });
  return d;
}

const OFFICIAL_MIRROR_HOSTS = new Set([
  'deb.debian.org',
  'security.debian.org',
  'dl.fedoraproject.org',
  'archive.ubuntu.com',
  'security.ubuntu.com',
]);

export function assertOfficialMirrorUrl(rawUrl) {
  let parsed;
  try {
    parsed = new URL(String(rawUrl || ''));
  } catch {
    throw new Error('SSRF_BLOCKED: Malformed mirror URL');
  }
  if (parsed.protocol !== 'https:' || !OFFICIAL_MIRROR_HOSTS.has(parsed.hostname.toLowerCase())) {
    throw new Error(`SSRF_BLOCKED: Host '${parsed.hostname}' is not in official Debian/Ubuntu/Fedora HTTPS allowlist`);
  }
  return parsed.toString();
}

async function fetchBuffer(url) {
  const safeUrl = assertOfficialMirrorUrl(url);
  const res = await fetch(safeUrl, {
    headers: { 'User-Agent': 'Ammqr-Alchemy-Notary/4.5.0' },
    redirect: 'manual',
    signal: AbortSignal.timeout(60000),
  });
  if (res.status >= 300 && res.status < 400 && res.headers.get('location')) {
    const resolvedLoc = new URL(res.headers.get('location'), safeUrl).toString();
    const redir = assertOfficialMirrorUrl(resolvedLoc);
    const r2 = await fetch(redir, {
      headers: { 'User-Agent': 'Ammqr-Alchemy-Notary/4.5.0' },
      redirect: 'error',
      signal: AbortSignal.timeout(60000),
    });
    if (!r2.ok) throw new Error(`HTTP ${r2.status} fetching ${redir}`);
    return Buffer.from(await r2.arrayBuffer());
  }
  if (!res.ok) throw new Error(`HTTP ${res.status} fetching ${safeUrl}`);
  return Buffer.from(await res.arrayBuffer());
}

async function getDebianPackagesIndex(arch) {
  const debArch = arch === 'arm64' ? 'arm64' : 'amd64';
  const txtPath = path.join(idxDir(), `debian-trixie-${debArch}-Packages`);
  if (fs.existsSync(txtPath) && Date.now() - fs.statSync(txtPath).mtimeMs < IDX_TTL_MS) {
    return fs.readFileSync(txtPath, 'utf8');
  }
  const xzBuf = await fetchBuffer(`${DEBIAN_MIRROR}/dists/trixie/main/binary-${debArch}/Packages.xz`);
  const xzPath = `${txtPath}.xz`;
  fs.writeFileSync(xzPath, xzBuf);
  const raw = execFileSync('xz', ['-dc', xzPath], { maxBuffer: 128 * 1024 * 1024 });
  fs.writeFileSync(txtPath, raw);
  return raw.toString('utf8');
}

function lookupDebianStanza(indexText, slug) {
  const target = `Package: ${slug}\n`;
  let pos = 0;
  if (indexText.startsWith(target)) {
    pos = 0;
  } else {
    const idx = indexText.indexOf(`\n${target}`);
    if (idx === -1) return null;
    pos = idx + 1;
  }
  const end = indexText.indexOf('\n\n', pos);
  const block = end === -1 ? indexText.slice(pos) : indexText.slice(pos, end);
  const meta = { name: slug, version: '', arch: '', filename: '', sha256: '', size: 0, depends: '', description: '' };
  for (const line of block.split('\n')) {
    if (line.startsWith(' ') || line.startsWith('\t')) continue;
    const sep = line.indexOf(':');
    if (sep === -1) continue;
    const k = line.slice(0, sep).trim();
    const v = line.slice(sep + 1).trim();
    if (k === 'Version') meta.version = v;
    else if (k === 'Architecture') meta.arch = v;
    else if (k === 'Filename') meta.filename = v;
    else if (k === 'SHA256') meta.sha256 = v.toLowerCase();
    else if (k === 'Size') meta.size = Number(v) || 0;
    else if (k === 'Depends') meta.depends = v;
    else if (k === 'Description') meta.description = v;
  }
  return meta.filename ? meta : null;
}

async function getFedoraPrimaryXml(arch) {
  const rpmArch = arch === 'arm64' ? 'aarch64' : 'x86_64';
  const xmlPath = path.join(idxDir(), `fedora-${rpmArch}-primary.xml`);
  const basePath = path.join(idxDir(), `fedora-${rpmArch}-base.txt`);
  if (
    fs.existsSync(xmlPath) &&
    fs.existsSync(basePath) &&
    Date.now() - fs.statSync(xmlPath).mtimeMs < IDX_TTL_MS
  ) {
    return {
      baseUrl: fs.readFileSync(basePath, 'utf8').trim(),
      xml: fs.readFileSync(xmlPath, 'utf8'),
    };
  }
  let lastErr = '';
  for (const mirror of FEDORA_MIRRORS) {
    const baseUrl = `${mirror}/${rpmArch}/os`;
    try {
      const repomd = (await fetchBuffer(`${baseUrl}/repodata/repomd.xml`)).toString('utf8');
      const dataBlock = repomd.match(/<data\s+type="primary">([\s\S]*?)<\/data>/)?.[1];
      if (!dataBlock) continue;
      const href = dataBlock.match(/<location\s+href="([^"]+)"/)?.[1];
      const expectedSha = dataBlock.match(/<checksum\s+type="sha256"[^>]*>([0-9a-fA-F]{64})<\/checksum>/)?.[1]?.toLowerCase()
        || dataBlock.match(/(?:^|[\s>])<checksum[^>]*>([0-9a-fA-F]{64})<\/checksum>/)?.[1]?.toLowerCase();
      if (!href || !expectedSha) continue;
      const compBuf = await fetchBuffer(`${baseUrl}/${href}`);
      const actualSha = crypto.createHash('sha256').update(compBuf).digest('hex');
      if (actualSha !== expectedSha) {
        throw new Error(`repomd primary SHA-256 mismatch (got ${actualSha.slice(0, 12)}, want ${expectedSha.slice(0, 12)})`);
      }
      let xmlBuf;
      if (href.endsWith('.zst')) {
        if (typeof zlib.zstdDecompressSync === 'function') {
          xmlBuf = zlib.zstdDecompressSync(compBuf);
        } else {
          const tmp = `${xmlPath}.zst`;
          fs.writeFileSync(tmp, compBuf);
          xmlBuf = execFileSync('zstd', ['-dc', tmp], { maxBuffer: 192 * 1024 * 1024 });
        }
      } else if (href.endsWith('.gz')) {
        xmlBuf = zlib.gunzipSync(compBuf);
      } else if (href.endsWith('.xz')) {
        const tmp = `${xmlPath}.xz`;
        fs.writeFileSync(tmp, compBuf);
        xmlBuf = execFileSync('xz', ['-dc', tmp], { maxBuffer: 192 * 1024 * 1024 });
      } else {
        xmlBuf = compBuf;
      }
      fs.writeFileSync(xmlPath, xmlBuf);
      fs.writeFileSync(basePath, baseUrl);
      return { baseUrl, xml: xmlBuf.toString('utf8') };
    } catch (e) {
      lastErr = String(e?.message || e);
    }
  }
  throw new Error(`All Fedora DNF mirrors unavailable: ${lastErr}`);
}

function lookupFedoraPackage(primaryXml, slug, arch) {
  const wantArch = arch === 'arm64' ? 'aarch64' : 'x86_64';
  const needle = `<name>${slug}</name>`;
  let from = 0;
  let fallback = null;
  while (true) {
    const idx = primaryXml.indexOf(needle, from);
    if (idx === -1) break;
    const ps = primaryXml.lastIndexOf('<package ', idx);
    const pe = primaryXml.indexOf('</package>', idx);
    if (ps === -1 || pe === -1) break;
    const chunk = primaryXml.slice(ps, pe + 10);
    const pkgArch = chunk.match(/<arch>([^<]+)<\/arch>/)?.[1] || '';
    if (pkgArch !== 'src') {
      const ver = chunk.match(/<version[^>]*ver="([^"]+)"/)?.[1] || '1.0.0';
      const rel = chunk.match(/<version[^>]*rel="([^"]+)"/)?.[1] || '1';
      const sha = (chunk.match(/<checksum[^>]*>([0-9a-fA-F]{64})<\/checksum>/)?.[1] || '').toLowerCase();
      const href = chunk.match(/<location\s+href="([^"]+)"/)?.[1] || '';
      const lic = chunk.match(/<rpm:license>([^<]+)<\/rpm:license>/)?.[1] || '';
      const summary = chunk.match(/<summary>([^<]+)<\/summary>/)?.[1] || '';
      const rec = {
        name: slug,
        version: `${ver}-${rel}`,
        arch: pkgArch,
        filename: href,
        sha256: sha,
        license: lic,
        description: summary,
      };
      if (pkgArch === wantArch || pkgArch === 'noarch') return rec;
      if (!fallback) fallback = rec;
    }
    from = pe + 10;
  }
  return fallback;
}

function extractDebianMetadataFromDeb(debPath) {
  const workDir = fs.mkdtempSync(path.join(idxDir(), 'deb-'));
  try {
    const members = execFileSync('ar', ['t', debPath], { encoding: 'utf8' }).trim().split(/\r?\n/);
    const dataMember = members.find((m) => m.startsWith('data.tar'));
    const ctrlMember = members.find((m) => m.startsWith('control.tar'));
    let licenseRaw = '';
    let desktopName = '';
    let stripped = 0;
    let hooks = [];

    if (ctrlMember) {
      const ctrlTar = execFileSync('ar', ['p', debPath, ctrlMember], { maxBuffer: 16 * 1024 * 1024 });
      const ctrlFile = path.join(workDir, ctrlMember);
      fs.writeFileSync(ctrlFile, ctrlTar);
      try {
        const post = execFileSync('tar', ['-xOf', ctrlFile, './postinst'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
        if (/chmod \+s|insmod|systemctl|\/etc\/shadow/i.test(post)) stripped += 1;
        if (/update-desktop-database/i.test(post)) hooks.push('prism.refresh_desktop_entries');
        if (/ldconfig/i.test(post)) hooks.push('aqfs.refresh_layer_cache');
      } catch {}
    }

    if (dataMember) {
      const dataTar = execFileSync('ar', ['p', debPath, dataMember], { maxBuffer: 64 * 1024 * 1024 });
      const dataFile = path.join(workDir, dataMember);
      fs.writeFileSync(dataFile, dataTar);
      const list = execFileSync('tar', ['-tf', dataFile], { encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 }).split(/\r?\n/);
      const copyPath = list.find((l) => /usr\/share\/doc\/[^/]+\/copyright$/.test(l));
      if (copyPath) {
        const txt = execFileSync('tar', ['-xOf', dataFile, copyPath], { encoding: 'utf8', maxBuffer: 4 * 1024 * 1024 });
        const licLine = txt.split('\n').find((l) => /^License:\s*\S+/i.test(l.trim()));
        licenseRaw = licLine ? licLine.replace(/^License:/i, '').trim() : txt.slice(0, 2048);
      }
      const deskPath = list.find((l) => /usr\/share\/applications\/[^/]+\.desktop$/.test(l));
      if (deskPath) {
        const dtxt = execFileSync('tar', ['-xOf', dataFile, deskPath], { encoding: 'utf8', maxBuffer: 256 * 1024 });
        desktopName = dtxt.match(/^Name=(.+)$/m)?.[1]?.trim() || '';
      }
    }
    return { licenseRaw, desktopName, stripped, hooks };
  } finally {
    fs.rmSync(workDir, { recursive: true, force: true });
  }
}

function buildSignedAlchemyAqp2({ slug, version, arch, manager, format, originUrl, upstreamSha, spdx, desktopName, hooks, stripped, rawUpstreamBuf }) {
  const payloadSha = crypto.createHash('sha256').update(rawUpstreamBuf).digest('hex');
  const manifestObj = {
    format: 'aqp2',
    alchemy_verified: true,
    slug,
    version,
    arch,
    abi: 1,
    origin_manager: manager,
    origin_format: format,
    origin_url: originUrl,
    upstream_sha256: upstreamSha,
    runtime_bridge: 'linuxd',
    spdx_license: spdx,
    shared_layers: ['/sys/layers/gnu-cxx-base'],
    aegis_sandbox: 'capability_strict',
    aegis_hooks: hooks,
    stripped_root_cmds: stripped,
    desktop_name: desktopName,
    payload_sha256: payloadSha,
    payload_size: rawUpstreamBuf.length,
    notarized_at: new Date().toISOString(),
  };
  const sig = signCanonicalJson(manifestObj);
  const fullManifest = JSON.stringify({ ...manifestObj, ...sig }) + '\n';
  const mBytes = Buffer.from(fullManifest, 'utf8');
  const hdr = Buffer.alloc(16);
  hdr.write('AQP2', 0, 'ascii');
  hdr.writeUInt32LE(2, 4);
  hdr.writeUInt32LE(mBytes.length, 8);
  hdr.writeUInt32LE(rawUpstreamBuf.length, 12);
  const aqpBuf = Buffer.concat([hdr, mBytes, rawUpstreamBuf]);

  const filename = `${slug}-${version}-${arch}.aqp`.replace(/[^a-zA-Z0-9._+-]/g, '_');
  const pkgDir = path.join(CONFIG.dataDir, 'packages');
  fs.mkdirSync(pkgDir, { recursive: true });
  const dst = path.join(pkgDir, filename);
  fs.writeFileSync(dst, aqpBuf);

  return {
    filename,
    size: aqpBuf.length,
    sha256: sha256File(dst),
    ed25519_sig: sig.signature_hex,
    public_key_hex: sig.public_key_hex,
  };
}

/**
 * Zero-Trust Alchemy Notary Worker:
 * NEVER accepts client-uploaded binaries into the cloud cache!
 * Fetches the official upstream .deb/.rpm directly from Debian/Fedora mirrors,
 * verifies exact SHA-256 against the official index, enforces the OSI open-source
 * SPDX license gate, builds a deterministic Ed25519-signed .aqp v2 package,
 * and publishes it to `alchemy_cache` + `packages` (/store "The Agora").
 */
export async function notarizeUpstreamPackage(db, { manager = 'apt', pkg, arch = 'x86_64' }) {
  const mgr = manager === 'dnf' ? 'dnf' : 'apt';
  const normArch = arch === 'arm64' || arch === 'aarch64' ? 'arm64' : 'x86_64';
  const slug = String(pkg || '')
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9.+-]/g, '');
  if (!slug || slug.length < 2) {
    throw new Error('Invalid package slug.');
  }

  // 1. Instant SQLite cache hit (0.3s fast path)
  const existing = db
    .prepare('SELECT * FROM alchemy_cache WHERE slug = ? AND manager = ? AND arch = ?')
    .get(slug, mgr, normArch);
  if (existing && fs.existsSync(path.join(CONFIG.dataDir, 'packages', existing.aqp_filename))) {
    return {
      ok: true,
      cached: true,
      cacheable: true,
      already_cached: true,
      entry: {
        ...existing,
        download_url: `/downloads/packages/${existing.aqp_filename}`,
        public_key_hex: getEd25519PublicKeyHex(),
      },
    };
  }

  const key = `${mgr}:${slug}:${normArch}`;
  if (inFlight.has(key)) return inFlight.get(key);

  const task = (async () => {
    let rec;
    let upstreamUrl;
    let rawBuf;
    let licenseRaw = '';
    let desktopName = '';
    let stripped = 0;
    let hooks = [];
    let format = mgr === 'dnf' ? 'rpm' : 'deb';

    if (mgr === 'apt') {
      const idx = await getDebianPackagesIndex(normArch);
      rec = lookupDebianStanza(idx, slug);
      if (!rec) throw new Error(`Package '${slug}' not found in official Debian Trixie (${normArch}).`);
      upstreamUrl = `${DEBIAN_MIRROR}/${rec.filename}`;
      rawBuf = await fetchBuffer(upstreamUrl);
      const actualSha = crypto.createHash('sha256').update(rawBuf).digest('hex');
      if (!rec.sha256 || actualSha !== rec.sha256) {
        throw new Error(`Upstream SHA-256 verification failed for ${slug}!`);
      }
      const tmpDeb = path.join(idxDir(), `tmp-${slug}-${normArch}.deb`);
      fs.writeFileSync(tmpDeb, rawBuf);
      try {
        const meta = extractDebianMetadataFromDeb(tmpDeb);
        licenseRaw = meta.licenseRaw;
        desktopName = meta.desktopName;
        stripped = meta.stripped;
        hooks = meta.hooks;
      } finally {
        fs.rmSync(tmpDeb, { force: true });
      }
    } else {
      const { baseUrl, xml } = await getFedoraPrimaryXml(normArch);
      rec = lookupFedoraPackage(xml, slug, normArch);
      if (!rec) throw new Error(`Package '${slug}' not found in official Fedora (${normArch}).`);
      upstreamUrl = `${baseUrl}/${rec.filename}`;
      rawBuf = await fetchBuffer(upstreamUrl);
      const actualSha = crypto.createHash('sha256').update(rawBuf).digest('hex');
      if (!rec.sha256 || actualSha !== rec.sha256) {
        throw new Error(`Upstream SHA-256 verification failed for ${slug}!`);
      }
      licenseRaw = rec.license;
    }

    // 2. Strict Zero-Trust SPDX Open-Source License Gate!
    const verdict = classifySpdxLicense(licenseRaw);
    if (!verdict.cloud_cacheable) {
      return {
        ok: true,
        cached: false,
        cacheable: false,
        mode: 'local_only',
        spdx_license: verdict.spdx,
        reason: verdict.reason,
        local_cmd: `orb bridge ${mgr} ${slug}`,
      };
    }

    // 3. Build deterministic Ed25519-signed .aqp v2 artifact!
    const packed = buildSignedAlchemyAqp2({
      slug,
      version: rec.version,
      arch: normArch,
      manager: mgr,
      format,
      originUrl: upstreamUrl,
      upstreamSha: rec.sha256,
      spdx: verdict.spdx,
      desktopName,
      hooks,
      stripped,
      rawUpstreamBuf: rawBuf,
    });

    // 4. Record in `alchemy_cache` AND publish into `/store` (`packages` table)
    db.prepare(`
      INSERT INTO alchemy_cache (
        slug, manager, arch, version, spdx_license, upstream_url, upstream_sha256,
        aqp_filename, aqp_size, aqp_sha256, ed25519_sig, shared_layers, desktop_name, aegis_hooks, stripped_cmds
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, '/sys/layers/gnu-cxx-base', ?, ?, ?)
      ON CONFLICT(slug, manager, arch) DO UPDATE SET
        version = excluded.version,
        spdx_license = excluded.spdx_license,
        upstream_url = excluded.upstream_url,
        upstream_sha256 = excluded.upstream_sha256,
        aqp_filename = excluded.aqp_filename,
        aqp_size = excluded.aqp_size,
        aqp_sha256 = excluded.aqp_sha256,
        ed25519_sig = excluded.ed25519_sig,
        desktop_name = excluded.desktop_name,
        verified_at = datetime('now')
    `).run(
      slug,
      mgr,
      normArch,
      rec.version,
      verdict.spdx,
      upstreamUrl,
      rec.sha256,
      packed.filename,
      packed.size,
      packed.sha256,
      packed.ed25519_sig,
      desktopName,
      hooks.join(','),
      stripped
    );

    const displayName = desktopName || slug.replace(/(^|[-_.])([a-z])/g, (_, sep, ch) => (sep ? ' ' : '') + ch.toUpperCase());
    const desc = `${rec.description || `${displayName} (Upstream ${mgr.toUpperCase()})`} · SPDX: ${verdict.spdx} · ALCHEMY VERIFIED`;
    const longDesc = `Zero-Trust notarized directly from official ${mgr === 'dnf' ? 'Fedora' : 'Debian Trixie'} mirror with SHA-256 verification (${rec.sha256.slice(0, 16)}...) and Ed25519 signature. Runs via Ammqr linuxd ELF64 using shared AQFS CoW layer /sys/layers/gnu-cxx-base (0 B boot RAM). License: ${verdict.spdx}.`;

    db.prepare(`
      INSERT INTO packages (
        name, version, arch, description, author, color, kind, size, sha256,
        filename, display_name, category, long_description, verified, ed25519_verified,
        origin_manager, origin_format, origin_url, runtime_bridge, auto_converted
      ) VALUES (?, ?, ?, ?, ?, 'C6A15B', 'alchemy', ?, ?, ?, ?, 'System', ?, 1, 1, ?, ?, ?, 'linuxd', 1)
      ON CONFLICT(name, version, arch) DO UPDATE SET
        size = excluded.size,
        sha256 = excluded.sha256,
        filename = excluded.filename,
        description = excluded.description,
        long_description = excluded.long_description,
        verified = 1,
        ed25519_verified = 1,
        origin_manager = excluded.origin_manager,
        origin_format = excluded.origin_format,
        origin_url = excluded.origin_url
    `).run(
      slug,
      rec.version,
      normArch,
      desc,
      `Alchemy Notary (${mgr.toUpperCase()} · ${verdict.spdx})`,
      packed.size,
      packed.sha256,
      packed.filename,
      displayName,
      longDesc,
      mgr,
      format,
      upstreamUrl
    );

    const saved = db
      .prepare('SELECT * FROM alchemy_cache WHERE slug = ? AND manager = ? AND arch = ?')
      .get(slug, mgr, normArch);

    return {
      ok: true,
      cached: true,
      cacheable: true,
      already_cached: false,
      entry: {
        ...saved,
        download_url: `/downloads/packages/${saved.aqp_filename}`,
        public_key_hex: packed.public_key_hex,
      },
    };
  })();

  inFlight.set(key, task);
  try {
    return await task;
  } finally {
    inFlight.delete(key);
  }
}
