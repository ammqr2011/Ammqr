// Upload validation by MAGIC BYTES / structure only. The client-supplied filename and
// Content-Type are never consulted for any decision.
import { createHash } from 'node:crypto';

const MACHINE = new Map([
  [0x014c, 'x86'],
  [0x8664, 'x64'],
]);
const MSI_CLSID = Buffer.from('84100c0000000000c000000000000046', 'hex'); // {000C1084-0000-0000-C000-000000000046}
const MSP_CLSID = Buffer.from('86100c0000000000c000000000000046', 'hex'); // patch
const MST_CLSID = Buffer.from('82100c0000000000c000000000000046', 'hex'); // transform
const CFB_MAGIC = Buffer.from('d0cf11e0a1b11ae1', 'hex');

const fail = (code, message) => ({ ok: false, code, message });

/**
 * Validate PE/MSI magic bytes & structural headers from a leading buffer (e.g. first 4 KiB
 * during zero-buffering URL streaming). Does NOT compute full-file SHA-256.
 *
 * @param {Buffer} buf
 * @param {{ totalSize?: number | null }} [opts]
 * @returns {{ok:true, kind:'exe'|'msi', arch:string, subsystem?:string}
 *          | {ok:false, code:string, message:string}}
 */
export function validateUploadHeader(buf, { totalSize = null } = {}) {
  if (!Buffer.isBuffer(buf) || buf.length === 0) return fail('empty', 'Empty upload.');
  if (buf.length < 0x40) return fail('unsupported_type', 'File too small to be a PE or MSI.');

  if (buf[0] === 0x4d && buf[1] === 0x5a) return validatePeHeader(buf);
  if (buf.subarray(0, 8).equals(CFB_MAGIC)) return validateMsiHeader(buf, { totalSize });
  return fail('unsupported_type', 'Not a Windows PE executable (MZ/PE) or MSI (OLE2) by content.');
}

/**
 * @param {Buffer} buf
 * @returns {{ok:true, kind:'exe'|'msi', arch:string, subsystem?:string, sha256:string, size:number}
 *          | {ok:false, code:string, message:string}}
 */
export function validateUpload(buf) {
  const r = validateUploadHeader(buf, { totalSize: Buffer.isBuffer(buf) ? buf.length : null });
  if (!r.ok) return r;
  return { ...r, sha256: sha256(buf), size: buf.length };
}

function validatePeHeader(buf) {
  const peOff = buf.readUInt32LE(0x3c);
  if (peOff < 0x40 || peOff > buf.length - 24 || peOff > 0x100000) return fail('bad_pe', 'Invalid PE header offset.');
  if (buf.readUInt32LE(peOff) !== 0x00004550) return fail('bad_pe', 'Missing PE\\0\\0 signature (DOS-only or non-PE MZ file).');

  const machine = buf.readUInt16LE(peOff + 4);
  const nSections = buf.readUInt16LE(peOff + 6);
  const optSize = buf.readUInt16LE(peOff + 20);
  const chars = buf.readUInt16LE(peOff + 22);
  const arch = MACHINE.get(machine);
  if (!arch) return fail('unsupported_arch', `Unsupported machine type 0x${machine.toString(16)} (only x86 / x64 run on this Wine host).`);
  if (nSections < 1 || nSections > 96) return fail('bad_pe', 'Implausible section count.');
  if (optSize < 0x60 || peOff + 24 + optSize > buf.length) return fail('bad_pe', 'Truncated optional header.');
  if (peOff + 24 + optSize + nSections * 40 > buf.length) return fail('bad_pe', 'Truncated section table.');
  if ((chars & 0x0002) === 0) return fail('bad_pe', 'Not an executable image.');
  if (chars & 0x2000) return fail('dll_not_runnable', 'DLLs cannot be launched directly.');

  const optMagic = buf.readUInt16LE(peOff + 24);
  if (optMagic !== 0x10b && optMagic !== 0x20b) return fail('bad_pe', 'Unknown optional-header magic (ROM image?).');
  if ((optMagic === 0x20b) !== (arch === 'x64')) return fail('bad_pe', 'Machine type and optional-header magic disagree.');
  const subsystem = buf.readUInt16LE(peOff + 24 + 68);
  if (subsystem !== 2 && subsystem !== 3) return fail('unsupported_subsystem', 'Only Windows GUI/console executables are supported.');

  return {
    ok: true,
    kind: 'exe',
    arch,
    subsystem: subsystem === 2 ? 'gui' : 'console',
  };
}

function validateMsiHeader(buf, { totalSize = null } = {}) {
  // OLE2/CFB is shared with .doc/.xls/...; identify MSI by the root-entry CLSID when directory is present in prefix.
  if (buf.length < 512) return fail('bad_msi', 'Truncated OLE2 header.');
  if (buf.readUInt16LE(28) !== 0xfffe) return fail('bad_msi', 'Unexpected OLE2 byte order.');
  const shift = buf.readUInt16LE(30);
  if (shift !== 9 && shift !== 12) return fail('bad_msi', 'Unexpected OLE2 sector size.');
  const dirSector = buf.readUInt32LE(48);
  const off = (dirSector + 1) * (1 << shift);
  if (!Number.isSafeInteger(off) || off < 512) return fail('bad_msi', 'OLE2 directory outside file.');
  if (off + 128 > buf.length) {
    // Streaming header prefix of a large MSI whose OLE2 root directory sits beyond the initial 4 KiB:
    // accept ONLY if totalSize is known to exceed the directory offset (or unknown streaming) AND
    // full-buffer callers always have totalSize === buf.length so they fail cleanly as before.
    const isPartialPrefix = totalSize === null || totalSize > buf.length;
    const withinTotal = totalSize === null || off + 128 <= totalSize;
    const majorVer = buf.readUInt16LE(26);
    const miniCutoff = buf.readUInt32LE(56);
    if (isPartialPrefix && withinTotal && (majorVer === 3 || majorVer === 4) && miniCutoff === 0x1000) {
      return { ok: true, kind: 'msi', arch: 'any' };
    }
    return fail('bad_msi', 'OLE2 directory outside file.');
  }
  const nameLen = buf.readUInt16LE(off + 64);
  const name = buf.subarray(off, off + Math.min(nameLen, 64)).toString('utf16le').replace(/\0+$/, '');
  if (name !== 'Root Entry' || buf[off + 66] !== 5) return fail('bad_msi', 'OLE2 root entry not found.');
  const clsid = buf.subarray(off + 80, off + 96);
  if (clsid.equals(MSP_CLSID) || clsid.equals(MST_CLSID)) return fail('unsupported_type', 'MSI patch/transform files cannot be launched.');
  if (!clsid.equals(MSI_CLSID)) return fail('unsupported_type', 'OLE2 document is not a Windows Installer package.');
  return { ok: true, kind: 'msi', arch: 'any' };
}

export function sha256(buf) {
  return createHash('sha256').update(buf).digest('hex');
}

// Launch arguments are opt-in (BRIDGE_ALLOW_ARGS=1) and heavily restricted: at most 4 tokens,
// each a plain switch/word. No quotes, spaces, shell metacharacters or path separators other than
// the `/D=` and `INSTALLDIR=`-style forms below. They are passed as argv (never through a shell).
const ARG_RE = /^(?:\/[A-Za-z]{1,12}|--?[A-Za-z][A-Za-z0-9-]{0,24}|[A-Za-z_]{1,24}=[A-Za-z0-9_.:\\-]{1,64}|\/D=[A-Za-z]:\\[A-Za-z0-9_. \\-]{1,64})$/;
export function parseArgs(headerValue) {
  if (!headerValue) return { ok: true, args: [] };
  if (typeof headerValue !== 'string' || headerValue.length > 200) return { ok: false };
  const parts = headerValue.split(' ').filter(Boolean);
  if (parts.length > 4) return { ok: false };
  for (const p of parts) if (!ARG_RE.test(p)) return { ok: false };
  return { ok: true, args: parts };
}

/** Display-only name: never used for type decisions or filesystem paths. */
export function safeDisplayName(raw) {
  if (typeof raw !== 'string') return 'upload';
  const cleaned = raw.replace(/[^\w.\- ()]/g, '_').slice(0, 64);
  return cleaned || 'upload';
}
