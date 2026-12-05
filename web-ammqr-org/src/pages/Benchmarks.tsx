import React, { useEffect, useState } from 'react';
import { ArrowRight, CheckCircle2, ExternalLink } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

interface BenchMetric {
  id: string;
  label: string;
  target: string;
  measured: string;
  status: string;
}

interface BenchPayload {
  version: string;
  codename: string;
  gates_passed: string;
  unsafe_in_kernel: number;
  kernel_safe_files: number;
  telemetry_bytes: number;
  metrics: BenchMetric[];
}

export const BenchmarksPage: React.FC = () => {
  const { t, navigate, pathFor } = useI18n();
  const [data, setData] = useState<BenchPayload | null>(null);

  useEffect(() => {
    fetch('/api/v1/benchmarks')
      .then((r) => r.json())
      .then((d: BenchPayload) => setData(d))
      .catch(() => {});
  }, []);

  const metrics = data?.metrics || [];

  return (
    <div className="container page-pad">
      <div className="section-header">
        <div className="kicker-dot" style={{ marginBlockEnd: 12 }}>
          {t('bench.kickerPrefix')} · {data?.gates_passed || '72/72'} · V{data?.version || '1.0.0'}{' '}
          {(data?.codename || 'Project Asteria').toUpperCase()}
        </div>
        <h1 className="editorial-h2">
          {t('bench.h1a')} <em>{t('bench.h1b')}</em>
        </h1>
        <p className="editorial-p">
          {t('bench.sub')}
        </p>
        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 10, marginBlockStart: 16 }}>
          <a
            href={pathFor('/releases')}
            className="btn btn-ghost"
            onClick={(e) => {
              e.preventDefault();
              navigate('/releases');
            }}
          >
            Read v1.0 Release Notes <ArrowRight size={13} />
          </a>
          <a
            href="https://github.com/ammqr2011/Ammqr"
            target="_blank"
            rel="noopener noreferrer"
            className="btn btn-ghost"
          >
            Inspect Source on GitHub <ExternalLink size={13} />
          </a>
        </div>
      </div>

      <div className="grid-4" style={{ marginBlockEnd: 28 }}>
        <div className="card">
          <div className="metric-label">{t('bench.card1')}</div>
          <div className="metric-val mono" style={{ color: 'var(--verdigris)' }}>
            {data?.gates_passed || '72/72'} PASS
          </div>
          <div className="metric-sub">x86_64 &amp; ARM64 UEFI + 2-Reboot NVMe</div>
        </div>
        <div className="card">
          <div className="metric-label">{t('bench.card2')}</div>
          <div className="metric-val mono" style={{ color: 'var(--gold)' }}>
            {data?.unsafe_in_kernel ?? 0} unsafe / {data?.kernel_safe_files ?? 29} files
          </div>
          <div className="metric-sub">#![forbid(unsafe_code)]</div>
        </div>
        <div className="card">
          <div className="metric-label">{t('bench.card3')}</div>
          <div className="metric-val mono" style={{ color: 'var(--ink)' }}>
            {data?.telemetry_bytes ?? 0} Bytes
          </div>
          <div className="metric-sub">Local-First PBKDF2 Vault</div>
        </div>
        <div className="card">
          <div className="metric-label">{t('bench.card4')}</div>
          <div className="metric-val mono">v{data?.version || '1.0.0'}</div>
          <div className="metric-sub">{data?.codename || 'Project Asteria'}</div>
        </div>
      </div>

      <div className="table-wrap">
        <table>
          <thead>
            <tr>
              <th>{t('bench.metric')}</th>
              <th>{t('bench.target')}</th>
              <th>{t('bench.measured')}</th>
              <th>{t('bench.status')}</th>
            </tr>
          </thead>
          <tbody>
            {metrics.map((m) => (
              <tr key={m.id}>
                <td>{m.label}</td>
                <td className="mono" style={{ color: 'var(--dim)', fontSize: '0.8rem' }}>{m.target}</td>
                <td className="mono" style={{ color: 'var(--gold)', fontSize: '0.82rem' }}>{m.measured}</td>
                <td>
                  <span className="pill-badge emerald">
                    <CheckCircle2 size={12} /> {m.status}
                  </span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
};
