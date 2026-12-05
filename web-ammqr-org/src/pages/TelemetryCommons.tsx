import React, { useEffect, useState } from 'react';
import { Activity, Cpu, Database, Eye, Lock, ShieldCheck, Trash2 } from 'lucide-react';
import { ArchFrame } from '../components/CodexOrnaments';

interface HardwareRow {
  arch: string;
  cpu_model: string;
  gpu_pci: string;
  samples: number;
  median_boot_ms: number;
  median_idle_ram_mib: number;
}

interface TelemetrySummary {
  ok: boolean;
  policy: {
    default_enabled: boolean;
    default_outbound_bytes: number;
    account_linked: boolean;
    ip_logged: boolean;
    user_deletable: boolean;
  };
  sample_count: number;
  median_boot_ms: number;
  median_idle_ram_mib: number;
  median_p95_frame_ms: number;
  median_aqfs_ratio_pct: number;
  arch_breakdown: { x86_64: number; arm64: number };
  hardware_matrix: HardwareRow[];
}

const EXAMPLE_PAYLOAD = `{
  "blind_token": "tlm_9f4b2c1a8d07e6c3a1f0428b",
  "os_version": "1.0.0",
  "arch": "x86_64",
  "hardware": {
    "cpu_model": "AMD Ryzen 7 7840U",
    "gpu_pci": "1002:15bf",
    "display": "2560x1600@120Hz"
  },
  "leancore": {
    "boot_ms": 391,
    "idle_ram_mib": 68,
    "p95_frame_ms": 8.3,
    "aqfs_dedupe_ratio_pct": 61
  },
  "crash_codes": []
}`;

export const TelemetryCommonsPage: React.FC = () => {
  const [data, setData] = useState<TelemetrySummary | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    fetch('/api/v1/telemetry/commons/summary')
      .then((r) => (r.ok ? r.json() : null))
      .then((d) => {
        if (d?.ok) setData(d);
      })
      .catch(() => {})
      .finally(() => setLoading(false));
  }, []);

  return (
    <div className="container page-pad">
      <div style={{ marginBlockEnd: 28 }}>
        <span className="pill-badge amber" style={{ marginBlockEnd: 10 }}>
          <ShieldCheck size={13} /> 100% Opt-In · Default OFF (0 Bytes)
        </span>
        <h1 style={{ margin: '0 0 10px', fontFamily: 'var(--font-display)', fontSize: '2.35rem' }}>
          Open Telemetry Commons
        </h1>
        <p style={{ color: 'var(--muted)', maxWidth: 740, lineHeight: 1.65, margin: 0 }}>
          Ammqr OS ships with telemetry completely <strong>disabled by default</strong> — zero bytes leave your
          machine unless you explicitly opt in under{' '}
          <strong>Settings → Privacy &amp; Security → Analytics &amp; Telemetry Pool</strong>. Every voluntarily
          contributed hardware and LeanCore metric uses an unlinked blind token and is published openly here for the
          entire community.
        </p>
      </div>

      <div className="grid-4" style={{ marginBlockEnd: 24 }}>
        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--gold)', marginBlockEnd: 8 }}>
            <Database size={16} />
            <span className="mono" style={{ fontSize: '0.72rem', letterSpacing: '0.12em' }}>
              ANONYMOUS SAMPLES
            </span>
          </div>
          <div style={{ fontSize: '1.9rem', fontWeight: 700 }}>
            {loading ? '…' : data?.sample_count ?? 0}
          </div>
          <div style={{ color: 'var(--muted)', fontSize: '0.8rem', marginBlockStart: 4 }}>
            x86_64: {data?.arch_breakdown.x86_64 ?? 0} · ARM64: {data?.arch_breakdown.arm64 ?? 0}
          </div>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--gold)', marginBlockEnd: 8 }}>
            <Activity size={16} />
            <span className="mono" style={{ fontSize: '0.72rem', letterSpacing: '0.12em' }}>
              GLOBAL MEDIAN BOOT
            </span>
          </div>
          <div style={{ fontSize: '1.9rem', fontWeight: 700 }}>
            {loading ? '…' : data && data.median_boot_ms > 0 ? `${data.median_boot_ms} ms` : '—'}
          </div>
          <div style={{ color: 'var(--muted)', fontSize: '0.8rem', marginBlockStart: 4 }}>
            UEFI → interactive compositor
          </div>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--gold)', marginBlockEnd: 8 }}>
            <Cpu size={16} />
            <span className="mono" style={{ fontSize: '0.72rem', letterSpacing: '0.12em' }}>
              MEDIAN IDLE RAM
            </span>
          </div>
          <div style={{ fontSize: '1.9rem', fontWeight: 700 }}>
            {loading ? '…' : data && data.median_idle_ram_mib > 0 ? `${data.median_idle_ram_mib} MiB` : '—'}
          </div>
          <div style={{ color: 'var(--muted)', fontSize: '0.8rem', marginBlockStart: 4 }}>
            LeanCore active desktop budget
          </div>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, color: 'var(--gold)', marginBlockEnd: 8 }}>
            <Lock size={16} />
            <span className="mono" style={{ fontSize: '0.72rem', letterSpacing: '0.12em' }}>
              DEFAULT OUTBOUND
            </span>
          </div>
          <div style={{ fontSize: '1.9rem', fontWeight: 700, color: 'var(--emerald)' }}>0 Bytes</div>
          <div style={{ color: 'var(--muted)', fontSize: '0.8rem', marginBlockStart: 4 }}>
            Unlinked blind token · 0 PII
          </div>
        </div>
      </div>

      <div className="grid-2" style={{ marginBlockEnd: 28, gap: 20 }}>
        <ArchFrame>
          <div style={{ padding: 20 }}>
            <h3 style={{ margin: '0 0 12px', display: 'flex', alignItems: 'center', gap: 8 }}>
              <Cpu size={18} color="var(--gold)" /> Live Hardware Compatibility Matrix
            </h3>
            {!data || data.hardware_matrix.length === 0 ? (
              <p style={{ color: 'var(--muted)', fontSize: '0.9rem', margin: 0 }}>
                No anonymous hardware samples contributed yet. Opt in via{' '}
                <strong>Settings → Privacy &amp; Security → Analytics &amp; Telemetry Pool</strong> to publish the
                first verified benchmark.
              </p>
            ) : (
              <div style={{ overflowX: 'auto' }}>
                <table style={{ width: '100%', borderCollapse: 'collapse', fontSize: '0.84rem' }}>
                  <thead>
                    <tr style={{ borderBottom: '1px solid var(--border)', color: 'var(--muted)', textAlign: 'left' }}>
                      <th style={{ padding: '8px 6px' }}>Arch</th>
                      <th style={{ padding: '8px 6px' }}>CPU / Platform</th>
                      <th style={{ padding: '8px 6px' }}>GPU PCI</th>
                      <th style={{ padding: '8px 6px' }}>Boot</th>
                      <th style={{ padding: '8px 6px' }}>RAM</th>
                      <th style={{ padding: '8px 6px' }}>N</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.hardware_matrix.map((row, idx) => (
                      <tr key={idx} style={{ borderBottom: '1px solid rgba(255,255,255,0.06)' }}>
                        <td className="mono" style={{ padding: '9px 6px', color: 'var(--gold)' }}>
                          {row.arch}
                        </td>
                        <td style={{ padding: '9px 6px' }}>{row.cpu_model}</td>
                        <td className="mono" style={{ padding: '9px 6px', color: 'var(--muted)' }}>
                          {row.gpu_pci}
                        </td>
                        <td className="mono" style={{ padding: '9px 6px' }}>
                          {row.median_boot_ms > 0 ? `${row.median_boot_ms} ms` : '—'}
                        </td>
                        <td className="mono" style={{ padding: '9px 6px' }}>
                          {row.median_idle_ram_mib > 0 ? `${row.median_idle_ram_mib} MiB` : '—'}
                        </td>
                        <td className="mono" style={{ padding: '9px 6px', color: 'var(--muted)' }}>
                          {row.samples}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </ArchFrame>

        <ArchFrame>
          <div style={{ padding: 20 }}>
            <h3 style={{ margin: '0 0 10px', display: 'flex', alignItems: 'center', gap: 8 }}>
              <Eye size={18} color="var(--gold)" /> Inspect Exact Outgoing Schema
            </h3>
            <p style={{ color: 'var(--muted)', fontSize: '0.84rem', lineHeight: 1.55, marginBlockStart: 0 }}>
              The database schema contains <strong>no user_id, email, hostname, or IP column</strong>. Contributors
              can inspect every line before transmission and invoke{' '}
              <span className="mono">DELETE /api/v1/telemetry/commons/:blind_token</span> at any time.
            </p>
            <pre
              className="mono"
              style={{
                background: 'var(--bg-deep)',
                border: '1px solid rgba(255,255,255,0.08)',
                borderRadius: 10,
                padding: 14,
                fontSize: '0.76rem',
                overflowX: 'auto',
                color: '#d8d8e2',
                margin: '0 0 12px',
              }}
            >
              {EXAMPLE_PAYLOAD}
            </pre>
            <div style={{ display: 'flex', alignItems: 'center', gap: 8, fontSize: '0.8rem', color: 'var(--muted)' }}>
              <Trash2 size={14} color="var(--gold)" />
              <span>One-click “Delete Contributed Data” purges all records for your blind token immediately.</span>
            </div>
          </div>
        </ArchFrame>
      </div>
    </div>
  );
};
