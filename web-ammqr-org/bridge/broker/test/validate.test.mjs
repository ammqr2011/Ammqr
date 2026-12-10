import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { validateUpload, parseArgs, safeDisplayName } from '../src/validate.mjs';

export function buildPe({ machine = 0x8664, chars = 0x0022, subsystem = 2, magic, sections = 1 } = {}) {
  const peOff = 0x80;
  const optSize = machine === 0x8664 ? 240 : 224;
  const b = Buffer.alloc(peOff + 24 + optSize + sections * 40 + 64);
  b.write('MZ', 0, 'latin1');
  b.writeUInt32LE(peOff, 0x3c);
  b.write('PE\0\0', peOff, 'latin1');
  b.writeUInt16LE(machine, peOff + 4);
  b.writeUInt16LE(sections, peOff + 6);
  b.writeUInt16LE(optSize, peOff + 20);
  b.writeUInt16LE(chars, peOff + 22);
  b.writeUInt16LE(magic ?? (machine === 0x8664 ? 0x20b : 0x10b), peOff + 24);
  b.writeUInt16LE(subsystem, peOff + 24 + 68);
  return b;
}

export function buildCfb(clsidHex, rootName = 'Root Entry') {
  const b = Buffer.alloc(512 * 3);
  Buffer.from('d0cf11e0a1b11ae1', 'hex').copy(b, 0);
  b.writeUInt16LE(0xfffe, 28);
  b.writeUInt16LE(9, 30);
  b.writeUInt32LE(1, 48); // directory in sector 1 => offset (1+1)*512 = 1024
  const off = 1024;
  const name = Buffer.from(rootName + '\0', 'utf16le');
  name.copy(b, off);
  b.writeUInt16LE(name.length, off + 64);
  b[off + 66] = 5;
  Buffer.from(clsidHex, 'hex').copy(b, off + 80);
  return b;
}

test('x64 GUI exe accepted', () => {
  const r = validateUpload(buildPe());
  assert.equal(r.ok, true); assert.equal(r.kind, 'exe'); assert.equal(r.arch, 'x64'); assert.equal(r.subsystem, 'gui');
  assert.match(r.sha256, /^[0-9a-f]{64}$/);
});
test('x86 console exe accepted', () => {
  const r = validateUpload(buildPe({ machine: 0x14c, subsystem: 3 }));
  assert.equal(r.ok, true); assert.equal(r.arch, 'x86'); assert.equal(r.subsystem, 'console');
});
test('DLL rejected', () => assert.equal(validateUpload(buildPe({ chars: 0x2022 })).code, 'dll_not_runnable'));
test('ARM64 rejected', () => assert.equal(validateUpload(buildPe({ machine: 0xaa64 })).code, 'unsupported_arch'));
test('native/EFI subsystem rejected', () => assert.equal(validateUpload(buildPe({ subsystem: 1 })).code, 'unsupported_subsystem'));
test('machine/magic mismatch rejected', () => assert.equal(validateUpload(buildPe({ magic: 0x10b })).code, 'bad_pe'));
test('MZ without PE signature rejected', () => {
  const b = buildPe(); b.write('XX\0\0', 0x80, 'latin1');
  assert.equal(validateUpload(b).code, 'bad_pe');
});
test('truncated PE rejected', () => assert.equal(validateUpload(buildPe().subarray(0, 0x90)).code, 'bad_pe'));
test('plain text named .exe is rejected (name is never consulted)', () => {
  assert.equal(validateUpload(Buffer.from('#!/bin/sh\necho pwned\n'.repeat(10))).code, 'unsupported_type');
});
test('ELF / ZIP / PDF rejected', () => {
  for (const magic of ['7f454c46', '504b0304', '25504446']) {
    assert.equal(validateUpload(Buffer.concat([Buffer.from(magic, 'hex'), Buffer.alloc(200)])).code, 'unsupported_type');
  }
});
test('empty rejected', () => assert.equal(validateUpload(Buffer.alloc(0)).code, 'empty'));

test('MSI (OLE2 + installer CLSID) accepted', () => {
  const r = validateUpload(buildCfb('84100c0000000000c000000000000046'));
  assert.equal(r.ok, true); assert.equal(r.kind, 'msi');
});
test('Word-style OLE2 document rejected', () => {
  const r = validateUpload(buildCfb('0609020000000000c000000000000046')); // Word.Document CLSID
  assert.equal(r.ok, false); assert.equal(r.code, 'unsupported_type');
});
test('MSP patch / MST transform rejected', () => {
  assert.equal(validateUpload(buildCfb('86100c0000000000c000000000000046')).ok, false);
  assert.equal(validateUpload(buildCfb('82100c0000000000c000000000000046')).ok, false);
});
test('OLE2 with directory outside file rejected', () => {
  const b = buildCfb('84100c0000000000c000000000000046'); b.writeUInt32LE(9999, 48);
  assert.equal(validateUpload(b).code, 'bad_msi');
});

test('args: allowed forms and rejects', () => {
  assert.deepEqual(parseArgs('/S').args, ['/S']);
  assert.deepEqual(parseArgs('/S /D=C:\\app').args, ['/S', '/D=C:\\app']);
  assert.deepEqual(parseArgs(undefined).args, []);
  for (const bad of ['/S; rm -rf /', '$(id)', '`id`', '/S|cat', '"/S"', 'a b c d e', '../../x', '/D=/etc/passwd', '\\\\evil\\share\\x']) {
    assert.equal(parseArgs(bad).ok, false, bad);
  }
});
test('display name sanitised', () => assert.equal(safeDisplayName('../../etc/pa ss<>wd.exe'), '.._.._etc_pa ss__wd.exe'));

const real = fileURLToPath(new URL('../../scratch/7z2409-x64.exe', import.meta.url));
test('REAL 7-Zip 24.09 x64 installer (32-bit WoW64 SFX stub carrying x64 payload) is accepted', { skip: !existsSync(real) && 'scratch/7z2409-x64.exe not downloaded' }, () => {
  const r = validateUpload(readFileSync(real));
  console.log('  real 7-Zip:', JSON.stringify(r));
  assert.equal(r.ok, true); assert.equal(r.kind, 'exe'); assert.equal(r.arch, 'x86'); assert.equal(r.subsystem, 'gui');
});
