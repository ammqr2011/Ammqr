import React from 'react';
import { FileCheck2, Scale, ShieldCheck } from 'lucide-react';
import { ArchFrame } from '../components/CodexOrnaments';

const THIRD_PARTY_LICENSES = [
  {
    component: 'Ammqr OS 1.0 Kernel, OSTD HAL, ammqr-core, aqc, Prism3D & xtask (by ammqr2011)',
    license: 'GPL-3.0-only',
    source: 'https://github.com/ammqr2011/Ammqr',
    notes: 'Original clean-room Rust implementation maintained by ammqr2011. Zero unsafe across all 29 safe kernel files (ADR-0001).',
  },
  {
    component: 'Plus Jakarta Sans, Inter, JetBrains Mono, Noto Sans Arabic (Self-Hosted WOFF2)',
    license: 'SIL OFL 1.1',
    source: 'https://scripts.sil.org/OFL',
    notes: 'Served directly from /fonts/ on ammqr.org with 0 bytes third-party font telemetry.',
  },
  {
    component: 'Debian Trixie Runtime Layers (zstd, 7zip, curl, btop, jq, ripgrep, OpenSSL 3, glibc)',
    license: 'GPL-2.0 / GPL-3.0 / LGPL-2.1 / Apache-2.0 / BSD-3-Clause / MIT',
    source: 'https://sources.debian.org/',
    notes: 'Unmodified official upstream binaries distributed via Orb Alchemy with SPDX provenance & upstream source offers.',
  },
  {
    component: 'Wine / DXVK / VKD3D-Proton Compatibility Layers (Optional On-Demand)',
    license: 'LGPL-2.1-or-later / Zlib',
    source: 'https://gitlab.winehq.org/wine/wine',
    notes: 'Never bundled into the base kernel; installed strictly on-demand into /sys/layers/wine-x64 with complete source attribution.',
  },
  {
    component: 'Mozilla NSS Root CA Bundle (/etc/ssl/certs/ca-certificates.crt)',
    license: 'MPL-2.0',
    source: 'https://hg.mozilla.org/releases/mozilla-release/',
    notes: '148 verified root certificates packaged into /sys/layers/net-tls-base for TLS 1.3 peer authentication.',
  },
  {
    component: 'Lucide UI Vector Icons',
    license: 'ISC',
    source: 'https://lucide.dev/',
    notes: 'Minimalist geometric stroke iconography used in the ammqr.org web platform.',
  },
];

export const LegalPage: React.FC = () => {
  return (
    <div className="container page-pad">
      <div className="section-header">
        <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
          OPEN-SOURCE COMPLIANCE · TRADEMARK HYGIENE · ZERO TELEMETRY
        </div>
        <h1 className="editorial-h2">
          Legal, Licenses &amp; <em>Sovereign Attribution.</em>
        </h1>
        <p className="editorial-p">
          Complete SPDX license disclosures, corresponding source offers for GPL/LGPL components
          in <code>/sys/licenses</code>, and strict original-artwork trademark compliance.
        </p>
      </div>

      <ArchFrame>
        <div style={{ padding: 26 }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, marginBlockEnd: 16 }}>
            <Scale size={18} style={{ color: 'var(--gold)' }} />
            <h2 className="serif" style={{ margin: 0, fontSize: '1.45rem', fontWeight: 400 }}>
              Component License Ledger
            </h2>
          </div>

          <div className="table-scroll">
            <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: '0.88rem' }}>
              <thead>
                <tr style={{ borderBottom: '1px solid var(--border-strong)', textAlign: 'start' }}>
                  <th style={{ padding: '10px 12px', color: 'var(--gold)' }}>Component</th>
                  <th style={{ padding: '10px 12px', color: 'var(--gold)' }}>SPDX License</th>
                  <th style={{ padding: '10px 12px', color: 'var(--gold)' }}>Notes &amp; Source</th>
                </tr>
              </thead>
              <tbody>
                {THIRD_PARTY_LICENSES.map((row) => (
                  <tr key={row.component} style={{ borderBottom: '1px solid var(--border)' }}>
                    <td style={{ padding: '12px', fontWeight: 500 }}>{row.component}</td>
                    <td className="mono" style={{ padding: '12px', fontSize: '0.78rem', color: 'var(--verdigris)' }}>
                      {row.license}
                    </td>
                    <td style={{ padding: '12px', color: 'var(--muted)' }}>
                      <div>{row.notes}</div>
                      <a
                        href={row.source}
                        target="_blank"
                        rel="noreferrer"
                        className="mono"
                        style={{ fontSize: '0.74rem', color: 'var(--gold)' }}
                      >
                        {row.source}
                      </a>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </ArchFrame>

      <section className="section grid-2">
        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 10 }}>
            <ShieldCheck size={16} style={{ color: 'var(--verdigris)' }} />
            <div className="field-label" style={{ margin: 0 }}>TRADEMARK &amp; ARTWORK ORIGINALITY</div>
          </div>
          <p style={{ margin: 0, color: 'var(--muted)', fontSize: '0.9rem' }}>
            All Ammqr OS desktop wallpapers, geometric seals, and 27 Prism application icons are
            100% original artwork. Ammqr OS contains zero Apple logos, zero macOS wallpapers, and
            zero copyrighted Microsoft iconography. Third-party trademarks (Windows, Linux, macOS,
            NVIDIA, WinRAR, Chrome) belong to their respective owners and are cited solely for
            interoperability descriptions.
          </p>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 10 }}>
            <FileCheck2 size={16} style={{ color: 'var(--gold)' }} />
            <div className="field-label" style={{ margin: 0 }}>GPL/LGPL CORRESPONDING SOURCE OFFER</div>
          </div>
          <p style={{ margin: 0, color: 'var(--muted)', fontSize: '0.9rem' }}>
            Every binary package redistributed through Orb Alchemy preserves its original upstream
            SHA-256 digest, SPDX license tag, and source package URL. Full license texts are
            installed on every Ammqr image under <code>/sys/licenses/</code> and in{' '}
            <code>docs/LEGAL_LICENSES.md</code>.
          </p>
        </div>
      </section>
    </div>
  );
};
