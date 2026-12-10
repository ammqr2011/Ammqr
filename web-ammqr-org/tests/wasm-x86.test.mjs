import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';

import { V86 } from '../public/live/v86/libv86.mjs';
import {
  WasmX86Engine,
  buildNativeI386Pe32ProbeElf,
  classifyExeExecutionTier,
  inspectPe32Binary,
  isPe32X86Binary,
} from '../src/lib/wasmX86Worker.ts';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const WEB_ROOT = path.resolve(__dirname, '..');
const V86_DIR = path.join(WEB_ROOT, 'public', 'live', 'v86');
const FIXTURE_DIR = path.join(__dirname, 'fixtures');
const FIXTURE_EXE = path.join(FIXTURE_DIR, '7z2409-x86.exe');

async function ensureRealPe32Fixture() {
  if (fs.existsSync(FIXTURE_EXE) && fs.statSync(FIXTURE_EXE).size > 100_000) {
    return new Uint8Array(fs.readFileSync(FIXTURE_EXE));
  }
  fs.mkdirSync(FIXTURE_DIR, { recursive: true });
  const mirrors = [
    'https://www.7-zip.org/a/7z2409.exe',
    'https://the.earth.li/~sgtatham/putty/latest/w32/putty.exe',
  ];
  for (const url of mirrors) {
    const res = await fetch(url);
    if (res.ok) {
      const bytes = new Uint8Array(await res.arrayBuffer());
      fs.writeFileSync(FIXTURE_EXE, bytes);
      return bytes;
    }
  }
  throw new Error('Could not load or fetch official 32-bit PE32 fixture.');
}

describe('Tier A: In-Browser WASM x86 (copy/v86) & Win32 PE32 Execution Engine', () => {
  it('stages all self-hosted v86 WASM/BIOS/kernel assets under < 12 MiB & strict CSP budget', () => {
    const requiredAssets = [
      'libv86.js',
      'libv86.mjs',
      'v86.wasm',
      'seabios.bin',
      'vgabios.bin',
      'buildroot-bzimage.bin',
    ];
    let totalBytes = 0;
    for (const file of requiredAssets) {
      const fullPath = path.join(V86_DIR, file);
      assert.ok(fs.existsSync(fullPath), `Missing required WASM x86 asset: ${fullPath}`);
      const st = fs.statSync(fullPath);
      assert.ok(st.size > 1024, `Asset ${file} appears unexpectedly empty (${st.size} B)`);
      totalBytes += st.size;
    }

    assert.ok(
      totalBytes < 12 * 1024 * 1024,
      `Self-hosted v86 assets must stay under 12 MiB (actual: ${(totalBytes / 1048576).toFixed(2)} MiB)`,
    );

    // Ensure browser bundle contains zero eval() / new Function() for strict CSP ('self' 'wasm-unsafe-eval')
    const libJs = fs.readFileSync(path.join(V86_DIR, 'libv86.js'), 'utf8');
    assert.equal(/\bnew Function\s*\(/.test(libJs), false, 'libv86.js must not use new Function()');
    assert.equal(/\beval\s*\(/.test(libJs), false, 'libv86.js must not use eval()');
  });

  it('validates real PE32 (0x014c) headers and routes PE32+ (0x8664) to Tier B Wine64', async () => {
    const pe32Bytes = await ensureRealPe32Fixture();
    assert.equal(isPe32X86Binary(pe32Bytes), true);

    const routeA = classifyExeExecutionTier('7z2409-x86.exe', pe32Bytes);
    assert.equal(routeA.tier, 'tier-a-wasm-x86');
    assert.equal(routeA.inspection.validPe32, true);
    assert.equal(routeA.inspection.machine, 0x014c);
    assert.equal(routeA.inspection.machineHex, '0x014C');
    assert.equal(routeA.inspection.subsystem, 2); // WINDOWS_GUI
    assert.ok(routeA.inspection.sections.some((s) => s.name === '.text'));

    // Synthetic 64-bit PE32+ header buffer must cleanly route to Tier B Wine64 Cloud Bottle
    const pe64Header = new Uint8Array(256);
    pe64Header[0] = 0x4d; // 'M'
    pe64Header[1] = 0x5a; // 'Z'
    const dv64 = new DataView(pe64Header.buffer);
    dv64.setUint32(0x3c, 0x80, true);
    dv64.setUint32(0x80, 0x00004550, true); // 'PE\0\0'
    dv64.setUint16(0x84, 0x8664, true); // IMAGE_FILE_MACHINE_AMD64
    assert.equal(isPe32X86Binary(pe64Header), false);

    const routeB = classifyExeExecutionTier('installer-x64.exe', pe64Header);
    assert.equal(routeB.tier, 'tier-b-wine64-cloud');
    assert.equal(routeB.inspection.isPe32Plus64Bit, true);

    // Native i386 ELF32 probe builder produces valid 32-bit EM_386 ELF executable
    const elf = buildNativeI386Pe32ProbeElf();
    assert.equal(elf[0], 0x7f);
    assert.equal(elf[1], 0x45); // 'E'
    assert.equal(elf[2], 0x4c); // 'L'
    assert.equal(elf[3], 0x46); // 'F'
    assert.equal(elf[4], 1); // ELFCLASS32
    assert.equal(new DataView(elf.buffer).getUint16(0x12, true), 3); // EM_386

    // Non-PE payload is rejected
    const bad = inspectPe32Binary('readme.txt', new TextEncoder().encode('hello world'));
    assert.equal(bad.validPe32, false);
  });

  it(
    'boots real v86.wasm x86 CPU, mounts real PE32 .exe via 9p, and executes Ring-3 x86 probe & Win32 loader',
    { timeout: 60_000 },
    async (t) => {
      const pe32Bytes = await ensureRealPe32Fixture();

      const telemetryEvents = [];
      const engine = new WasmX86Engine({
        assetBaseUrl: V86_DIR,
        V86Class: V86,
        memorySize: 64 * 1024 * 1024,
        vgaMemorySize: 4 * 1024 * 1024,
        onTelemetry: (snap) => telemetryEvents.push(snap),
      });

      try {
        const report = await engine.mountAndExecutePe32('7z2409-x86.exe', pe32Bytes);

        const totalInstr = engine.getInstructionCounter();
        t.diagnostic(
          `v86.wasm totalInstr=${totalInstr.toLocaleString()} pe32Delta=${report.instructionsDelta.toLocaleString()} cpuid=${report.cpuidVendor} mmap=${report.mmapAddressHex} textOp=${report.textPrologueHex}`,
        );
        t.diagnostic(
          `Win32 IAT DLLs=[${report.imports.map((i) => `${i.dll}(${i.totalFunctions})`).join(', ')}] entry=${report.entryPointVaHex} disasm=[${report.disassembly.slice(0, 4).join(' ; ')}]`,
        );
        assert.ok(
          totalInstr > 100_000,
          `Expected real x86 instruction counter > 100,000, got ${totalInstr}`,
        );
        assert.ok(
          report.instructionsDelta > 100_000,
          `Expected PE32 guest execution delta > 100,000 x86 instructions, got ${report.instructionsDelta}`,
        );

        // Verify 9p mount paths & Ring-3 native i386 ELF32 CPUID + sys_mmap2 verification
        assert.equal(report.guestPath, '/mnt/downloads/7z2409-x86.exe');
        assert.equal(report.rootAliasPath, '/mnt/7z2409-x86.exe');
        assert.equal(report.ring3ProbeOk, true, 'Native i386 Ring-3 ELF32 probe must succeed');
        assert.equal(report.cpuidVendor, 'GenuineIntel');
        assert.match(report.mmapAddressHex, /^0x[0-9A-Fa-f]{8}$/);
        assert.notEqual(report.mmapAddressHex, '0x00000000');
        assert.match(report.textPrologueHex, /^[0-9A-Fa-f]{8}$/);

        // Verify guest-parsed PE32 Win32 Import Directory & disassembled x86-32 entry instructions
        assert.equal(report.machineHex, '0x014C');
        assert.equal(report.isGuiApp, true);
        assert.equal(report.recommendTierBEscalation, true);
        assert.ok(
          report.imports.length >= 3,
          `Expected guest Win32 loader to resolve >= 3 imported DLLs, got ${report.imports.length}`,
        );
        const dllNamesUpper = report.imports.map((i) => i.dll.toUpperCase());
        assert.ok(dllNamesUpper.includes('KERNEL32.DLL'), 'Must resolve KERNEL32.dll from PE32 IAT');
        assert.ok(dllNamesUpper.includes('USER32.DLL'), 'Must resolve USER32.dll from PE32 IAT');
        assert.ok(report.disassembly.length >= 4, 'Must disassemble real x86-32 entry-point stream');

        // Verify real guest serial & VGA text framebuffer output confirm mounted PE32 inside /mnt
        const serialOut = engine.getSerialOutput();
        assert.ok(
          serialOut.includes('/mnt/downloads/7z2409-x86.exe'),
          'Serial output must confirm mounted /mnt/downloads/7z2409-x86.exe',
        );
        assert.ok(
          serialOut.includes('[x86-ring3] CPUID=GenuineIntel'),
          'Serial output must include native i386 Ring-3 probe trace',
        );

        const vgaLines = engine.getVgaTextScreen().join('\n');
        assert.ok(vgaLines.trim().length > 0, 'VGA text screen buffer must be non-empty');
        assert.ok(
          vgaLines.includes('/mnt/downloads/7z2409-x86.exe') || vgaLines.includes('AMMQR TIER-A WASM x86 JIT'),
          'Live VGA console (/dev/tty0) must render the mounted PE32 execution banner',
        );

        assert.ok(telemetryEvents.length > 0, 'Telemetry callback must emit live snapshots');
      } finally {
        await engine.destroy();
      }
    },
  );
});
