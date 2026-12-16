import React, { useEffect, useState } from 'react';
import { ArrowRight, Check, Copy, Cpu, Download as DlIcon, ExternalLink, ShieldCheck } from 'lucide-react';
import { ArchFrame } from '../components/CodexOrnaments';
import { useI18n } from '../i18n/I18nContext';

interface ReleaseItem {
  arch: string;
  version: string;
  title: string;
  filename: string;
  size: number;
  sha256: string;
  downloads: number;
  notes: string;
  download_url: string;
}

interface OtaManifest {
  manifest: {
    version: string;
    arch: string;
    security_version: number;
    filename: string;
    sha256: string;
    size: number;
    slot_policy: string;
  };
  signature_alg: string;
  public_key_hex: string;
  signature_hex: string;
}

function fmtSize(bytes: number) {
  if (!bytes) return '0 B';
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
  return `${Math.round(bytes / 1024)} KiB`;
}

export const DownloadPage: React.FC = () => {
  const { t, navigate, pathFor } = useI18n();
  const [releases, setReleases] = useState<ReleaseItem[]>([]);
  const [ota, setOta] = useState<OtaManifest | null>(null);
  const [copiedArch, setCopiedArch] = useState<string | null>(null);
  const [verifyFileName, setVerifyFileName] = useState('');
  const [verifyExpected, setVerifyExpected] = useState('');
  const [verifyDigest, setVerifyDigest] = useState('');
  const [verifyBusy, setVerifyBusy] = useState(false);
  const [verifyError, setVerifyError] = useState('');
  const qemuSnippet = `# Boot x86_64 Hybrid UEFI ISO (CD-ROM or raw USB flash)
qemu-system-x86_64 -M q35 -m 512M -smp 2 \\
  -drive if=pflash,format=raw,readonly=on,file=OVMF_CODE.fd \\
  -cdrom ammqr-v1-x86_64.iso -serial stdio

# Boot ARM64 (AArch64) Hybrid UEFI ISO (Ammqr OS 1.0)
qemu-system-aarch64 -M virt -cpu cortex-a72 -m 512M -smp 2 \\
  -bios QEMU_EFI.fd -device ramfb -device virtio-scsi-pci,id=s0 \\
  -device virtio-keyboard-pci -device virtio-tablet-pci \\
  -drive if=none,id=cd0,media=cdrom,readonly=on,file=ammqr-v1-arm64.iso \\
  -device scsi-cd,bus=s0.0,drive=cd0 -serial stdio`;

  const handleVerifyIsoFile = async (file: File | null) => {
    if (!file) return;
    setVerifyFileName(file.name);
    setVerifyDigest('');
    setVerifyError('');
    setVerifyBusy(true);
    try {
      const buf = await file.arrayBuffer();
      const hashBuf = await crypto.subtle.digest('SHA-256', buf);
      const hex = Array.from(new Uint8Array(hashBuf))
        .map((b) => b.toString(16).padStart(2, '0'))
        .join('');
      setVerifyDigest(hex);
    } catch (err) {
      setVerifyError(String((err as Error)?.message || err));
    } finally {
      setVerifyBusy(false);
    }
  };

  const matchedRelease = verifyDigest
    ? releases.find((r) => r.sha256.toLowerCase() === verifyDigest.toLowerCase()) || null
    : null;
  const expectedMatch =
    Boolean(verifyDigest) &&
    verifyExpected.trim().length === 64 &&
    verifyExpected.trim().toLowerCase() === verifyDigest.toLowerCase();

  useEffect(() => {
    fetch('/api/v1/releases')
      .then((r) => r.json())
      .then((d) => setReleases(d.releases || []))
      .catch(() => {});
    fetch('/api/v1/ota/manifest?arch=x86_64')
      .then((r) => r.json())
      .then((d) => setOta(d))
      .catch(() => {});
  }, []);

  const copyHash = (arch: string, sha: string) => {
    navigator.clipboard?.writeText(sha);
    setCopiedArch(arch);
    setTimeout(() => setCopiedArch(null), 1800);
  };

  return (
    <div className="container page-pad">
      <div className="section-header">
        <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
          {t('dl.kicker')}
        </div>
        <h1 className="editorial-h2">
          {t('dl.heading1')} <em>{t('dl.heading2')}</em>
        </h1>
        <p className="editorial-p">
          {t('dl.subtitleNew')}
        </p>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10, marginBlockStart: 16 }}>
          <a
            href={pathFor('/releases')}
            className="btn btn-primary"
            onClick={(e) => {
              e.preventDefault();
              navigate('/releases');
            }}
          >
            Read v1.0 Release Notes <ArrowRight size={14} />
          </a>
          <a
            href="https://github.com/ammqr2011/Ammqr/releases"
            target="_blank"
            rel="noopener noreferrer"
            className="btn btn-ghost"
          >
            GitHub Releases <ExternalLink size={14} />
          </a>
        </div>
      </div>

      {releases.length === 0 ? (
        <ArchFrame>
          <div style={{ padding: 26 }}>
            <div className="field-label" style={{ marginBlockEnd: 8 }}>SOURCE BUILD &amp; GITHUB RELEASES</div>
            <h2 className="display" style={{ margin: '0 0 8px', fontSize: '1.3rem', fontWeight: 700 }}>
              Ammqr OS 1.0 — x86_64 &amp; ARM64 UEFI
            </h2>
            <p style={{ margin: '0 0 14px', color: 'var(--muted)', fontSize: '0.9rem' }}>
              Download signed UEFI release images from GitHub Releases or compile reproducibly from source with Git LFS.
            </p>
            <pre className="code-box" style={{ marginBlockEnd: 16 }}>{`git lfs install && git clone https://github.com/ammqr2011/Ammqr.git
cd Ammqr && cargo run -p xtask -- release`}</pre>
            <a
              href="https://github.com/ammqr2011/Ammqr/releases"
              target="_blank"
              rel="noopener noreferrer"
              className="btn btn-primary"
            >
              Open GitHub Releases <ExternalLink size={14} />
            </a>
          </div>
        </ArchFrame>
      ) : (
      <div className="grid-2">
        {releases.map((r) => (
          <ArchFrame key={r.arch}>
            <div style={{ padding: 26 }}>
              <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 8, marginBlockEnd: 14 }}>
                <span className="pill-badge amber">
                  <Cpu size={12} /> {r.arch.toUpperCase()}
                </span>
                <span className="pill-badge">
                  v{r.version} · {fmtSize(r.size)} · {r.downloads.toLocaleString()} verified downloads
                </span>
              </div>

              <h2 className="display" style={{ margin: '0 0 8px', fontSize: '1.35rem', fontWeight: 700 }}>
                {r.title}
              </h2>
              <p style={{ margin: '0 0 18px', color: 'var(--muted)', fontSize: '0.9rem' }}>
                {r.notes}
              </p>

              <pre className="code-box" style={{ marginBlockEnd: 18, fontSize: '0.72rem', whiteSpace: 'pre-wrap', wordBreak: 'break-all' }}>
                SHA-256: {r.sha256}
              </pre>

              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10 }}>
                <a href={r.download_url} className="btn btn-primary">
                  <DlIcon size={14} /> {r.filename}
                </a>
                <a href={`/downloads/releases/${r.filename}.sig`} className="btn btn-ghost">
                  <ShieldCheck size={14} /> .sig (Ed25519)
                </a>
                <a href="/downloads/SHA256SUMS.txt" className="btn btn-ghost">
                  SHA256SUMS.txt
                </a>
                <button
                  type="button"
                  className="btn"
                  onClick={() => copyHash(r.arch, r.sha256)}
                >
                  {copiedArch === r.arch ? <Check size={14} /> : <Copy size={14} />}
                  {copiedArch === r.arch ? t('dl.copied') : t('dl.copySha')}
                </button>
              </div>
            </div>
          </ArchFrame>
        ))}
      </div>
      )}

      <section className="section grid-2">
        <div className="card">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBlockEnd: 10 }}>
            <div className="field-label" style={{ margin: 0 }}>{t('dl.qemuTitle')}</div>
            <button
              type="button"
              className="btn btn-ghost"
              style={{ padding: '4px 10px', minHeight: 28, fontSize: '0.72rem' }}
              onClick={() => copyHash('qemu', qemuSnippet)}
            >
              {copiedArch === 'qemu' ? <Check size={12} /> : <Copy size={12} />}
              {copiedArch === 'qemu' ? t('dl.copied') : t('dl.copyQemu')}
            </button>
          </div>
          <pre className="code-box">{qemuSnippet}</pre>
        </div>

        <div className="card">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBlockEnd: 12 }}>
            <div className="field-label" style={{ margin: 0 }}>{t('dl.otaHeading')}</div>
            <span className="pill-badge emerald">
              <ShieldCheck size={12} /> {t('dl.otaSigned')}
            </span>
          </div>
          <p style={{ color: 'var(--muted)', fontSize: '0.9rem', margin: '0 0 14px' }}>
            {t('dl.otaCopy')}
          </p>
          {ota && (
            <pre className="code-box">{`Endpoint: GET /api/v1/ota/manifest?arch=x86_64|arm64
Version : ${ota.manifest.version} (security_version=${ota.manifest.security_version})
Policy  : ${ota.manifest.slot_policy}
Kernel  : ${ota.manifest.filename} (${fmtSize(ota.manifest.size)})
SHA-256 : ${ota.manifest.sha256.slice(0, 32)}…
PubKey  : ${ota.public_key_hex.slice(0, 32)}…
Ed25519 : ${ota.signature_hex.slice(0, 32)}…`}</pre>
          )}
        </div>
      </section>

      <section className="section">
        <div className="card">
          <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'space-between', alignItems: 'center', gap: 10, marginBlockEnd: 12 }}>
            <div className="field-label" style={{ margin: 0 }}>
              CLIENT-SIDE ISO SHA-256 VERIFIER (WEBCRYPTO · 0 BYTES UPLOADED)
            </div>
            <span className="pill-badge emerald">
              <ShieldCheck size={12} /> Runs 100% Locally in Browser
            </span>
          </div>
          <p style={{ color: 'var(--muted)', fontSize: '0.88rem', margin: '0 0 14px' }}>
            Select any downloaded <code>.iso</code> or <code>.aqp</code> file to compute its SHA-256 digest locally via WebCrypto and cross-check it against official release checksums.
          </p>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(240px, 1fr))', gap: 12, alignItems: 'end' }}>
            <label style={{ display: 'block' }}>
              <span className="field-label" style={{ display: 'block', marginBlockEnd: 6 }}>LOCAL FILE (.ISO / .AQP)</span>
              <input
                type="file"
                className="input"
                onChange={(e) => handleVerifyIsoFile(e.target.files?.[0] || null)}
              />
            </label>
            <label style={{ display: 'block' }}>
              <span className="field-label" style={{ display: 'block', marginBlockEnd: 6 }}>EXPECTED SHA-256 (OPTIONAL)</span>
              <input
                type="text"
                className="input mono"
                placeholder="64-character hex digest…"
                value={verifyExpected}
                onChange={(e) => setVerifyExpected(e.target.value)}
              />
            </label>
          </div>
          {verifyBusy && (
            <p className="mono" style={{ marginBlockStart: 12, fontSize: '0.8rem', color: 'var(--gold)' }}>
              Hashing {verifyFileName} locally via SubtleCrypto…
            </p>
          )}
          {verifyError && (
            <p className="mono" style={{ marginBlockStart: 12, fontSize: '0.8rem', color: 'var(--crimson)' }}>
              Verification error: {verifyError}
            </p>
          )}
          {verifyDigest && (
            <div style={{ marginBlockStart: 14 }}>
              <pre className="code-box" style={{ fontSize: '0.74rem', wordBreak: 'break-all', whiteSpace: 'pre-wrap' }}>
                {`File   : ${verifyFileName}\nSHA-256: ${verifyDigest}`}
              </pre>
              <div style={{ marginBlockStart: 10, display: 'flex', flexWrap: 'wrap', gap: 8 }}>
                {matchedRelease && (
                  <span className="pill-badge emerald">
                    <Check size={12} /> Verified Official Release: {matchedRelease.filename} ({matchedRelease.arch})
                  </span>
                )}
                {verifyExpected.trim().length === 64 && (
                  <span className={`pill-badge ${expectedMatch ? 'emerald' : 'amber'}`}>
                    {expectedMatch ? 'MATCHES EXPECTED SHA-256' : 'DIGEST MISMATCH — DO NOT FLASH'}
                  </span>
                )}
              </div>
            </div>
          )}
        </div>
      </section>
    </div>
  );
};
