#!/usr/bin/env node
// SPDX-License-Identifier: GPL-3.0-only
//
// `tools/ammqr-sign/ammqr-sign.mjs` — Air-Gapped Offline Ed25519 Signing CLI for Ammqr OS.
// Never lives on the production VDS: generates offline root keys, signs OTA release manifests
// (`release.json` -> `release.sig`), builds signed `hw-quirks.bin` (`AQRQ` v1), builds signed
// `revoked.sig` kill-switches, and signs Praetorium Zero-Trust Admin challenges + RFC 6238 TOTP.

import crypto from 'node:crypto';
import fs from 'node:fs';

const ED25519_PKCS8_PREFIX = Buffer.from('302e020100300506032b657004220420', 'hex');

function loadKeyFromSeedHex(seedHex) {
  if (!/^[0-9a-fA-F]{64}$/.test(seedHex.trim())) {
    throw new Error('Ed25519 seed must be exactly 64 hex chars (32 bytes)');
  }
  const seed = Buffer.from(seedHex.trim(), 'hex');
  const der = Buffer.concat([ED25519_PKCS8_PREFIX, seed]);
  const privateKey = crypto.createPrivateKey({ key: der, format: 'der', type: 'pkcs8' });
  const publicKey = crypto.createPublicKey(privateKey);
  const spki = publicKey.export({ format: 'der', type: 'spki' });
  const pubHex = spki.subarray(spki.length - 32).toString('hex');
  return { privateKey, publicKey, pubHex };
}

export function generateTotp(secretHex, timeSecs = Math.floor(Date.now() / 1000)) {
  const step = Math.floor(timeSecs / 30);
  const msg = Buffer.alloc(8);
  msg.writeBigUInt64BE(BigInt(step), 0);
  const hmac = crypto.createHmac('sha1', Buffer.from(secretHex, 'hex')).update(msg).digest();
  const off = hmac[hmac.length - 1] & 0x0f;
  const code =
    (((hmac[off] & 0x7f) << 24) |
      ((hmac[off + 1] & 0xff) << 16) |
      ((hmac[off + 2] & 0xff) << 8) |
      (hmac[off + 3] & 0xff)) %
    1_000_000;
  return String(code).padStart(6, '0');
}

export function buildSignedHwQuirksBin(version, rules, seedHex) {
  const { privateKey, pubHex } = loadKeyFromSeedHex(seedHex);
  const chunks = [];
  const hdr = Buffer.alloc(12);
  hdr.write('AQRQ', 0, 'ascii');
  hdr.writeUInt32LE(version >>> 0, 4);
  hdr.writeUInt32LE(rules.length >>> 0, 8);
  chunks.push(hdr);
  for (const r of rules) {
    const noteBuf = Buffer.from(String(r.note || '').slice(0, 64), 'utf8');
    const rec = Buffer.alloc(10 + noteBuf.length);
    rec.writeUInt16LE(Number(r.vendor_id) & 0xffff, 0);
    rec.writeUInt16LE(Number(r.device_id) & 0xffff, 2);
    rec.writeUInt32LE(Number(r.flags) >>> 0, 4);
    rec.writeUInt16LE(noteBuf.length, 8);
    noteBuf.copy(rec, 10);
    chunks.push(rec);
  }
  const body = Buffer.concat(chunks);
  const sig = crypto.sign(null, body, privateKey);
  return { bin: Buffer.concat([body, sig]), pubHex, sigHex: sig.toString('hex') };
}

export function buildSignedRevocation(seq, slugs, hashes, pubkeys, seedHex) {
  const { privateKey, pubHex } = loadKeyFromSeedHex(seedHex);
  const canonical =
    `ammqr-revoked-v1\nseq=${seq}\nslugs=${slugs.join(',')}\nhashes=${hashes.join(',')}\npubkeys=${pubkeys.join(',')}\n`;
  const sigHex = crypto.sign(null, Buffer.from(canonical, 'utf8'), privateKey).toString('hex');
  return { canonical, pubHex, sigHex };
}

function parseFlags(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    if (argv[i].startsWith('--') && i + 1 < argv.length) {
      out[argv[i].slice(2)] = argv[i + 1];
      i++;
    }
  }
  return out;
}

if (import.meta.url === `file://${process.argv[1]?.replace(/\\/g, '/')}` || process.argv[1]?.endsWith('ammqr-sign.mjs')) {
  const cmd = process.argv[2] || 'help';
  const args = parseFlags(process.argv.slice(3));

  if (cmd === 'keygen') {
    const seedHex = crypto.randomBytes(32).toString('hex');
    const { pubHex } = loadKeyFromSeedHex(seedHex);
    const outObj = {
      type: 'ammqr-offline-root-ed25519-v1',
      warning: 'KEEP AIR-GAPPED! NEVER UPLOAD THIS FILE TO PRODUCTION VDS!',
      seed_hex: seedHex,
      public_key_hex: pubHex,
      created_at: new Date().toISOString(),
    };
    if (args.out) {
      fs.writeFileSync(args.out, JSON.stringify(outObj, null, 2), { mode: 0o600 });
      console.log(`Wrote air-gapped Ed25519 root key -> ${args.out}`);
    }
    console.log(JSON.stringify({ public_key_hex: pubHex }, null, 2));
  } else if (cmd === 'sign-manifest') {
    const keyJson = JSON.parse(fs.readFileSync(args.key, 'utf8'));
    const manifestRaw = fs.readFileSync(args.manifest, 'utf8');
    const manifestObj = JSON.parse(manifestRaw);
    const canonical = JSON.stringify(manifestObj);
    const { privateKey, pubHex } = loadKeyFromSeedHex(keyJson.seed_hex);
    const sigHex = crypto.sign(null, Buffer.from(canonical, 'utf8'), privateKey).toString('hex');
    const sha256 = crypto.createHash('sha256').update(canonical).digest('hex');
    const sigDoc = {
      alg: 'Ed25519',
      public_key_hex: pubHex,
      manifest_sha256: sha256,
      signature_hex: sigHex,
      signed_offline_at: new Date().toISOString(),
    };
    if (args.out) fs.writeFileSync(args.out, JSON.stringify(sigDoc, null, 2));
    console.log(JSON.stringify(sigDoc, null, 2));
  } else if (cmd === 'sign-quirks') {
    const keyJson = JSON.parse(fs.readFileSync(args.key, 'utf8'));
    const rules = JSON.parse(fs.readFileSync(args.rules, 'utf8'));
    const ver = Number(args.version || 1);
    const { bin, pubHex, sigHex } = buildSignedHwQuirksBin(ver, rules, keyJson.seed_hex);
    if (args.out) fs.writeFileSync(args.out, bin);
    console.log(JSON.stringify({ bytes: bin.length, public_key_hex: pubHex, signature_hex: sigHex }));
  } else if (cmd === 'sign-revocation') {
    const keyJson = JSON.parse(fs.readFileSync(args.key, 'utf8'));
    const seq = Number(args.seq || 1);
    const slugs = (args.slugs || '').split(',').filter(Boolean);
    const hashes = (args.hashes || '').split(',').filter(Boolean);
    const pubkeys = (args.pubkeys || '').split(',').filter(Boolean);
    const res = buildSignedRevocation(seq, slugs, hashes, pubkeys, keyJson.seed_hex);
    if (args.out) fs.writeFileSync(args.out, `${res.canonical}public_key_hex=${res.pubHex}\nsignature_hex=${res.sigHex}\n`);
    console.log(JSON.stringify(res, null, 2));
  } else if (cmd === 'sign-challenge') {
    const keyJson = JSON.parse(fs.readFileSync(args.key, 'utf8'));
    const { privateKey, pubHex } = loadKeyFromSeedHex(keyJson.seed_hex);
    const sigHex = crypto.sign(null, Buffer.from(args.challenge, 'utf8'), privateKey).toString('hex');
    const totp = args.totp_secret ? generateTotp(args.totp_secret) : undefined;
    console.log(JSON.stringify({ public_key_hex: pubHex, signature_hex: sigHex, totp }));
  } else {
    console.log(
      'Usage:\n' +
      '  ammqr-sign keygen --out root.key\n' +
      '  ammqr-sign sign-manifest --key root.key --manifest release.json --out release.sig\n' +
      '  ammqr-sign sign-quirks --key root.key --rules quirks.json --version 1 --out hw-quirks.bin\n' +
      '  ammqr-sign sign-revocation --key root.key --seq 1 --slugs badpkg --out revoked.sig\n' +
      '  ammqr-sign sign-challenge --key admin.key --challenge <nonce> [--totp_secret <hex>]'
    );
  }
}
