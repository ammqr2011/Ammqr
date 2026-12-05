import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { CONFIG } from './env.mjs';
import { sha256File } from './db.mjs';

export const CODING_TOOLCHAINS = [
  { slug: 'python', display_name: 'Python 3.13 + pip + uv', version: '3.13.2', binaries: 'python3, pip, uv, venv', manager: 'pip / uv', category: 'AI & Scripting', color: '38bdf8', upstream_url: 'https://www.python.org/downloads/release/python-3132/', description: 'Complete Python 3.13 toolchain with pip, uv, venv & isolated AQFS prefix.' },
  { slug: 'rust', display_name: 'Rust 1.86 + Cargo + rust-analyzer', version: '1.86.0', binaries: 'rustc, cargo, rustup, clippy', manager: 'cargo', category: 'Systems', color: 'f59e0b', upstream_url: 'https://static.rust-lang.org/dist/', description: 'Official Rust compiler, Cargo, Clippy, Rustfmt & cross-arch targets.' },
  { slug: 'node', display_name: 'Node.js 22 LTS + TypeScript + pnpm', version: '22.14.0', binaries: 'node, npm, npx, pnpm, tsc', manager: 'npm / pnpm', category: 'Web & Fullstack', color: '22c55e', upstream_url: 'https://nodejs.org/dist/v22.14.0/', description: 'Node.js 22 LTS runtime with TypeScript compiler, npm & pnpm.' },
  { slug: 'bun', display_name: 'Bun 1.2 JS/TS Runtime & Bundler', version: '1.2.4', binaries: 'bun, bunx', manager: 'bun', category: 'Web & Fullstack', color: 'f59e0b', upstream_url: 'https://github.com/oven-sh/bun/releases', description: 'Ultra-fast all-in-one JavaScript & TypeScript runtime and bundler.' },
  { slug: 'cpp', display_name: 'LLVM Clang 19 + GCC 14 + CMake', version: '19.1.7', binaries: 'clang, clang++, gcc, g++, cmake, ninja, lldb', manager: 'cmake / vcpkg', category: 'Systems', color: '38bdf8', upstream_url: 'https://releases.llvm.org/19.1.7/', description: 'Native C/C++23 toolchain with Clang, GCC, CMake, Ninja & LLDB debugger.' },
  { slug: 'go', display_name: 'Go 1.24 + gopls', version: '1.24.1', binaries: 'go, gofmt, gopls', manager: 'go get', category: 'Cloud & Backend', color: '38bdf8', upstream_url: 'https://go.dev/dl/', description: 'Go 1.24 compiler, standard library & language server.' },
  { slug: 'zig', display_name: 'Zig 0.14 Cross-Compiler + ZLS', version: '0.14.0', binaries: 'zig, zls', manager: 'zig build', category: 'Systems', color: 'f59e0b', upstream_url: 'https://ziglang.org/download/', description: 'Zig 0.14 systems compiler with zero-config C/C++ cross compilation.' },
  { slug: 'java', display_name: 'OpenJDK 23 + Maven + Gradle', version: '23.0.2', binaries: 'java, javac, mvn, gradle', manager: 'maven / gradle', category: 'Enterprise', color: 'f59e0b', upstream_url: 'https://jdk.java.net/23/', description: 'OpenJDK 23 LTS-ready JVM with Maven & Gradle build systems.' },
  { slug: 'kotlin', display_name: 'Kotlin 2.1 Native & JVM', version: '2.1.10', binaries: 'kotlinc, kotlin', manager: 'gradle', category: 'Mobile & JVM', color: '38bdf8', upstream_url: 'https://github.com/JetBrains/kotlin/releases', description: 'Kotlin 2.1 multiplatform compiler for JVM, native & Android apps.' },
  { slug: 'dotnet', display_name: '.NET 9 SDK (C# / F#)', version: '9.0.200', binaries: 'dotnet', manager: 'nuget', category: 'Enterprise & Games', color: '38bdf8', upstream_url: 'https://dotnet.microsoft.com/download/dotnet/9.0', description: 'Complete .NET 9 SDK for C#, F#, ASP.NET & cross-platform game engines.' },
  { slug: 'ruby', display_name: 'Ruby 3.4 + Bundler', version: '3.4.2', binaries: 'ruby, gem, bundle, irb', manager: 'gem', category: 'Web & Scripting', color: 'f43f5e', upstream_url: 'https://www.ruby-lang.org/en/downloads/', description: 'Ruby 3.4 interpreter with YJIT, RubyGems & Bundler.' },
  { slug: 'php', display_name: 'PHP 8.4 + Composer', version: '8.4.4', binaries: 'php, composer', manager: 'composer', category: 'Web & Backend', color: '38bdf8', upstream_url: 'https://www.php.net/downloads.php', description: 'PHP 8.4 JIT runtime with Composer dependency manager.' },
  { slug: 'swift', display_name: 'Swift 6.0 Toolchain', version: '6.0.3', binaries: 'swift, swiftc', manager: 'swiftpm', category: 'Systems & Mobile', color: 'f59e0b', upstream_url: 'https://www.swift.org/install/', description: 'Swift 6.0 strict-concurrency compiler and Swift Package Manager.' },
  { slug: 'lua', display_name: 'Lua 5.4 + LuaJIT + LuaRocks', version: '5.4.7', binaries: 'lua, luajit, luarocks', manager: 'luarocks', category: 'Embedded & Games', color: '38bdf8', upstream_url: 'https://www.lua.org/download.html', description: 'Lightweight Lua 5.4 & LuaJIT scripting runtime for games and tooling.' },
  { slug: 'elixir', display_name: 'Elixir 1.18 + Erlang OTP 27', version: '1.18.2', binaries: 'elixir, iex, mix, erl', manager: 'hex / mix', category: 'Distributed', color: '22c55e', upstream_url: 'https://elixir-lang.org/install.html', description: 'Fault-tolerant BEAM VM with Elixir 1.18, Mix & OTP 27.' },
  { slug: 'git', display_name: 'Git 2.48 + GitHub CLI + OpenSSH', version: '2.48.1', binaries: 'git, gh, ssh', manager: 'aqp', category: 'DevOps', color: '22c55e', upstream_url: 'https://git-scm.com/downloads', description: 'Essential Git VCS, GitHub CLI & SSH tooling for every developer.' },
];

export const MANAGER_SPECS = {
  dnf: { label: 'Fedora DNF', format: 'rpm', bridge: 'linuxd', url: (p) => `https://packages.fedoraproject.org/pkgs/${encodeURIComponent(p)}/` },
  apt: { label: 'Debian / Ubuntu APT', format: 'deb', bridge: 'linuxd', url: (p) => `https://packages.debian.org/stable/${encodeURIComponent(p)}` },
  pacman: { label: 'Arch Pacman', format: 'pkg.tar.zst', bridge: 'linuxd', url: (p) => `https://archlinux.org/packages/?q=${encodeURIComponent(p)}` },
  brew: { label: 'Homebrew', format: 'tar.gz', bridge: 'linuxd', url: (p) => `https://formulae.brew.sh/formula/${encodeURIComponent(p)}` },
  winget: { label: 'Windows WinGet', format: 'exe', bridge: 'amwin', url: (p) => `https://winget.run/search?query=${encodeURIComponent(p)}` },
  flatpak: { label: 'Flathub Flatpak', format: 'flatpak', bridge: 'linuxd', url: (p) => `https://flathub.org/apps/search?q=${encodeURIComponent(p)}` },
  appimage: { label: 'Linux AppImage', format: 'AppImage', bridge: 'linuxd', url: (p) => `https://appimage.github.io/${encodeURIComponent(p)}/` },
  amwin: { label: 'Windows EXE / MSI', format: 'exe', bridge: 'amwin', url: (p) => `https://winget.run/search?query=${encodeURIComponent(p)}` },
  devup: { label: 'Ammqr DevUp Toolchain', format: 'aqp', bridge: 'native', url: (p) => `https://ammqr.org/store/${encodeURIComponent(p)}` },
  pypi: { label: 'Python PyPI', format: 'whl', bridge: 'native', url: (p) => `https://pypi.org/project/${encodeURIComponent(p)}/` },
  npm: { label: 'Node.js npm Registry', format: 'tgz', bridge: 'native', url: (p) => `https://www.npmjs.com/package/${encodeURIComponent(p)}` },
  cargo: { label: 'Rust crates.io', format: 'crate', bridge: 'native', url: (p) => `https://crates.io/crates/${encodeURIComponent(p)}` },
};

export function sanitizePkgSlug(raw) {
  return String(raw || '')
    .trim()
    .replace(/^\.\//, '')
    .replace(/\.(deb|rpm|exe|msi|appimage|pkg\.tar\.zst|tar\.gz|aqp)$/i, '')
    .toLowerCase()
    .replace(/[^a-z0-9._+-]/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64);
}

export function parseCompatCommand(rawCmd) {
  const parts = String(rawCmd || '').trim().split(/\s+/).filter(Boolean);
  if (parts[0]?.toLowerCase() === 'sudo') parts.shift();
  if (parts.length === 0) return null;

  const bin = parts[0].toLowerCase();
  const sub = (parts[1] || '').toLowerCase();

  let manager = null;
  let pkgIdx = 2;
  if ((bin === 'dnf' || bin === 'yum') && (sub === 'install' || sub === 'in')) manager = 'dnf';
  else if ((bin === 'apt' || bin === 'apt-get') && sub === 'install') manager = 'apt';
  else if (bin === 'pacman' && /^-s/i.test(sub)) manager = 'pacman';
  else if (bin === 'brew' && sub === 'install') manager = 'brew';
  else if (bin === 'winget' && sub === 'install') manager = 'winget';
  else if (bin === 'flatpak' && sub === 'install') manager = 'flatpak';
  else if (bin === 'amwin' && (sub === 'install' || sub === 'run')) manager = 'amwin';
  else if ((bin === 'devup' || bin === 'lang') && (sub === 'install' || sub === 'add')) manager = 'devup';
  else if ((bin === 'pip' || bin === 'pip3') && sub === 'install') manager = 'pypi';
  else if (bin === 'npm' && (sub === 'install' || sub === 'i')) manager = 'npm';
  else if (bin === 'cargo' && sub === 'install') manager = 'cargo';
  else if (parts.length === 1) {
    // Plain package name or filename shortcut
    const low = bin;
    if (low.endsWith('.exe') || low.endsWith('.msi')) return { manager: 'amwin', pkg: sanitizePkgSlug(parts[0]), rawName: parts[0] };
    if (low.endsWith('.deb')) return { manager: 'apt', pkg: sanitizePkgSlug(parts[0]), rawName: parts[0] };
    if (low.endsWith('.rpm')) return { manager: 'dnf', pkg: sanitizePkgSlug(parts[0]), rawName: parts[0] };
    if (low.endsWith('.appimage')) return { manager: 'appimage', pkg: sanitizePkgSlug(parts[0]), rawName: parts[0] };
    return null;
  }

  if (!manager) return null;
  const targets = parts.slice(pkgIdx).filter((t) => !t.startsWith('-'));
  if (!targets.length) return null;
  return { manager, pkg: sanitizePkgSlug(targets[0]), rawName: targets[0] };
}

export function detectBinaryFormat(buf, filename = '') {
  const low = String(filename || '').toLowerCase();
  if (low.endsWith('.sys')) return { format: 'sys', blocked: true, reason: 'Untrusted Windows Ring-0 (.sys) kernel drivers are strictly blocked by Aegis.' };
  if (buf && buf.length >= 4) {
    if (buf.subarray(0, 4).toString('ascii') === 'AQP2') return { format: 'aqp', bridge: 'native', blocked: false };
    if (buf.length >= 8 && buf.subarray(0, 8).toString('ascii') === '!<arch>\n') return { format: 'deb', bridge: 'linuxd', blocked: false };
    if (buf[0] === 0xed && buf[1] === 0xab && buf[2] === 0xee && buf[3] === 0xdb) return { format: 'rpm', bridge: 'linuxd', blocked: false };
    if (buf[0] === 0x28 && buf[1] === 0xb5 && buf[2] === 0x2f && buf[3] === 0xfd) return { format: 'pkg.tar.zst', bridge: 'linuxd', blocked: false };
    if (buf.length >= 8 && buf[0] === 0xd0 && buf[1] === 0xcf && buf[2] === 0x11 && buf[3] === 0xe0) return { format: 'msi', bridge: 'amwin', blocked: false };
    if (buf[0] === 0x4d && buf[1] === 0x5a) {
      if (buf.length >= 0x40) {
        const peOff = buf.readUInt32LE(0x3c);
        if (peOff + 94 <= buf.length && buf.subarray(peOff, peOff + 4).toString('ascii') === 'PE\0\0') {
          const subsystem = buf.readUInt16LE(peOff + 24 + 68);
          if (subsystem === 1) {
            return { format: 'sys', blocked: true, reason: 'PE32+ Native Ring-0 Kernel Subsystem (.sys) blocked by Aegis security policy.' };
          }
        }
      }
      return { format: 'exe', bridge: 'amwin', blocked: false };
    }
    if (buf.length >= 11 && buf[0] === 0x7f && buf[1] === 0x45 && buf[2] === 0x4c && buf[3] === 0x46 && buf[8] === 0x41 && buf[9] === 0x49 && buf[10] === 0x02) {
      return { format: 'AppImage', bridge: 'linuxd', blocked: false };
    }
    if (buf[0] === 0x1f && buf[1] === 0x8b) return { format: 'tar.gz', bridge: 'linuxd', blocked: false };
  }
  if (low.endsWith('.deb')) return { format: 'deb', bridge: 'linuxd', blocked: false };
  if (low.endsWith('.rpm')) return { format: 'rpm', bridge: 'linuxd', blocked: false };
  if (low.endsWith('.exe')) return { format: 'exe', bridge: 'amwin', blocked: false };
  if (low.endsWith('.msi')) return { format: 'msi', bridge: 'amwin', blocked: false };
  if (low.endsWith('.appimage')) return { format: 'AppImage', bridge: 'linuxd', blocked: false };
  if (low.endsWith('.pkg.tar.zst')) return { format: 'pkg.tar.zst', bridge: 'linuxd', blocked: false };
  return { format: 'bin', bridge: 'linuxd', blocked: false };
}

export function packAqp2File({
  slug,
  version,
  arch = 'universal',
  originManager,
  originFormat,
  originUrl,
  runtimeBridge,
  permissions,
  payloadBuf,
}) {
  const payload = Buffer.isBuffer(payloadBuf) && payloadBuf.length > 0
    ? payloadBuf
    : Buffer.from(`AMMQR_AQP2_CONVERTED_PAYLOAD\nslug=${slug}\nversion=${version}\norigin=${originManager}\nformat=${originFormat}\nsource=${originUrl}\nruntime=${runtimeBridge}\n`, 'utf8');

  const payloadSha = crypto.createHash('sha256').update(payload).digest('hex');
  const manifest = JSON.stringify({
    format: 'aqp2',
    slug,
    version,
    arch,
    abi: 1,
    auto_converted: originManager !== 'orb',
    origin_manager: originManager,
    origin_format: originFormat,
    origin_url: originUrl,
    runtime_bridge: runtimeBridge,
    permissions,
    payload_sha256: payloadSha,
    payload_size: payload.length,
    converted_at: new Date().toISOString(),
  }) + '\n';

  const mBytes = Buffer.from(manifest, 'utf8');
  const header = Buffer.alloc(16);
  header.write('AQP2', 0, 'ascii');
  header.writeUInt32LE(2, 4);
  header.writeUInt32LE(mBytes.length, 8);
  header.writeUInt32LE(payload.length, 12);

  const aqpBuf = Buffer.concat([header, mBytes, payload]);
  const filename = `${slug}-${version}.aqp`;
  const pkgDir = path.join(CONFIG.dataDir, 'packages');
  fs.mkdirSync(pkgDir, { recursive: true });
  const dst = path.join(pkgDir, filename);
  fs.writeFileSync(dst, aqpBuf);

  return {
    filename,
    size: aqpBuf.length,
    sha256: sha256File(dst),
  };
}

export function ensureConverterSchemaAndSeedToolchains(db) {
  const cols = db.prepare('PRAGMA table_info(packages)').all().map((c) => c.name);
  const addCols = [
    ['origin_manager', "TEXT NOT NULL DEFAULT 'orb'"],
    ['origin_format', "TEXT NOT NULL DEFAULT 'aqp'"],
    ['origin_url', "TEXT NOT NULL DEFAULT ''"],
    ['runtime_bridge', "TEXT NOT NULL DEFAULT 'native'"],
    ['auto_converted', 'INTEGER NOT NULL DEFAULT 0'],
  ];
  for (const [col, def] of addCols) {
    if (!cols.includes(col)) {
      db.exec(`ALTER TABLE packages ADD COLUMN ${col} ${def};`);
    }
  }

  const upsert = db.prepare(`
    INSERT INTO packages (
      name, version, arch, description, author, color, kind, size, sha256,
      filename, display_name, category, long_description, verified, ed25519_verified,
      origin_manager, origin_format, origin_url, runtime_bridge, auto_converted
    ) VALUES (?, ?, 'universal', ?, 'Ammqr DevUp', ?, 'toolchain', ?, ?, ?, ?, 'Developer', ?, 1, 1, 'devup', 'aqp', ?, 'native', 0)
    ON CONFLICT(name, version, arch) DO UPDATE SET
      display_name = excluded.display_name,
      description = excluded.description,
      long_description = excluded.long_description,
      origin_manager = 'devup',
      origin_url = excluded.origin_url,
      runtime_bridge = 'native',
      verified = 1,
      ed25519_verified = 1
  `);

  for (const tc of CODING_TOOLCHAINS) {
    const pkgSlug = `lang-${tc.slug}`;
    const filename = `${pkgSlug}-${tc.version}.aqp`;
    const dst = path.join(CONFIG.dataDir, 'packages', filename);
    let size;
    let sha;
    if (fs.existsSync(dst)) {
      size = fs.statSync(dst).size;
      sha = sha256File(dst);
    } else {
      const packed = packAqp2File({
        slug: pkgSlug,
        version: tc.version,
        arch: 'universal',
        originManager: 'devup',
        originFormat: 'aqp',
        originUrl: tc.upstream_url,
        runtimeBridge: 'native',
        permissions: 'fs_user,pty,toolchain_prefix',
        payloadBuf: Buffer.from(`AMMQR_TOOLCHAIN:${tc.slug}:${tc.version}\nbinaries=${tc.binaries}\nmanager=${tc.manager}\n`, 'utf8'),
      });
      size = packed.size;
      sha = packed.sha256;
    }
    const longDesc = `${tc.description} Included tools: ${tc.binaries}. Install instantly with: devup install ${tc.slug} (isolated AQFS prefix, 0 B boot RAM).`;
    upsert.run(pkgSlug, tc.version, tc.description, tc.color, size, sha, filename, tc.display_name, longDesc, tc.upstream_url);
  }
}
