import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { CONFIG } from './env.mjs';
import { sha256File } from './db.mjs';

// RFC 8410 ASN.1 DER prefix for a 32-byte Ed25519 private seed (PKCS#8)
const ED25519_PKCS8_PREFIX = Buffer.from('302e020100300506032b657004220420', 'hex');

function loadEd25519KeyPair() {
  let seed;
  if (/^[0-9a-fA-F]{64}$/.test(CONFIG.ed25519SeedHex)) {
    seed = Buffer.from(CONFIG.ed25519SeedHex, 'hex');
  } else {
    // Deterministic dev fallback when AMMQR_ED25519_SEED is not configured locally
    seed = crypto.createHash('sha256').update('ammqr-v2-dev-ota-seed').digest();
  }
  const der = Buffer.concat([ED25519_PKCS8_PREFIX, seed]);
  const privateKey = crypto.createPrivateKey({ key: der, format: 'der', type: 'pkcs8' });
  const publicKey = crypto.createPublicKey(privateKey);
  const pubDer = publicKey.export({ format: 'der', type: 'spki' });
  // Last 32 bytes of SPKI Ed25519 DER are the raw 32-byte public key
  const pubRawHex = pubDer.subarray(pubDer.length - 32).toString('hex');
  return { privateKey, pubRawHex };
}

const KEYPAIR = loadEd25519KeyPair();

export function signCanonicalJson(payloadObj) {
  const canonical = JSON.stringify(payloadObj);
  const sig = crypto.sign(null, Buffer.from(canonical, 'utf8'), KEYPAIR.privateKey).toString('hex');
  return {
    signature_alg: 'Ed25519',
    public_key_hex: KEYPAIR.pubRawHex,
    signature_hex: sig,
  };
}

export function getEd25519PublicKeyHex() {
  return KEYPAIR.pubRawHex;
}

export function signRawTextEd25519(text) {
  return crypto.sign(null, Buffer.from(text, 'utf8'), KEYPAIR.privateKey).toString('hex');
}

export function buildSignedOtaManifest(rawArch, rawChannel = 'stable') {
  const arch = rawArch === 'arm64' || rawArch === 'aarch64' ? 'arm64' : 'x86_64';
  const channel = ['stable', 'beta', 'canary'].includes(String(rawChannel).toLowerCase())
    ? String(rawChannel).toLowerCase()
    : 'stable';
  const otaDir = path.join(CONFIG.dataDir, 'ota');
  const filename = `ammqr-kernel-${arch}`;
  const fullPath = path.join(otaDir, filename);

  let size = 0;
  let sha256 = '0'.repeat(64);
  let available = false;
  if (fs.existsSync(fullPath)) {
    size = fs.statSync(fullPath).size;
    sha256 = sha256File(fullPath);
    available = true;
  }

  const payload = {
    version: '11.0.0',
    codename: 'Project Asteria',
    channel,
    abi_version: 1,
    security_version: 25,
    arch,
    slot_policy: 'atomic_ab_auto_rollback',
    anti_rollback: true,
    filename,
    download_url: `${CONFIG.baseUrl}/downloads/ota/${filename}`,
    size,
    sha256,
    available,
    changelog: [
      'Ammqr OS 1.0 (Project Asteria, Build v11.0.0 · Phases 59-72, +120 Asterinas-Class & v1 Ported Features): OSTD Typed Frames/USegment, DmaCoherent/DmaStream, IoMem/IoPort, CpuLocal, VmReader/VmWriter, XArray, AtomicModeGuard, WaitQueue/SleepMutex/RwMutex/SoftIrq/WorkQueue',
      'Hardware Copy-on-Write fork() & Ring-3/EL0 Zero-Syscall vDSO: PageCache, VMO COW, Interval-Tree VMAR splitting, Rmap, real hardware MMU COW fork PTE cloning, and hardware Ring-3/EL0 zero-syscall __vdso_clock_gettime & __vdso_time',
      '13 Pluggable Filesystems & Containers: Native on-disk R/W Ext2 (indirect blocks + fast symlinks), exFAT (UTF-16LE + FAT chains), OverlayFS (copy-up/whiteout/opaque), SysFS/ConfigFS, FUSE/VirtioFS, CPIO initramfs, Cgroups v2 (cpu/memory/pids/cpuset), 6 Namespaces, pivot_root & fsopen/fsmount',
      'Networking, Security, Devices & Toolchain: AF_UNIX (abstract + SCM_RIGHTS + SO_PEERCRED), AF_NETLINK, AF_VSOCK, 4-Class Scheduler, 41-bit POSIX Caps, Yama LSM, TSM Attestation, EPT Hypervisor, DRM/KMS, Evdev, N_TTY/VT1..6, 279 x86_64 / 243 AArch64 Linux Syscalls, aqc compiler, Prism3D, vector_font, AC’97, AmmqrMesh & Cortex — 72/72 Dual-Arch QEMU PASS, 0 unsafe in 29 kernel files, 0 Clippy warnings',
    ],
    released_at: '2026-12-05T15:30:00Z',
  };

  const sig = signCanonicalJson(payload);
  return {
    manifest: payload,
    ...sig,
  };
}
