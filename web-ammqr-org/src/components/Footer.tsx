import React from 'react';
import { useI18n } from '../i18n/I18nContext';
import { AmmqrSealMark } from './CodexOrnaments';

export const Footer: React.FC = () => {
  const { navigate, pathFor, t } = useI18n();

  const links = [
    { label: t('nav.liveOs'), path: '/try' },
    { label: t('nav.download'), path: '/download' },
    { label: t('nav.releases'), path: '/releases' },
    { label: t('nav.storeShort'), path: '/store' },
    { label: t('nav.docs'), path: '/docs' },
    { label: t('nav.benchmarks'), path: '/benchmarks' },
    { label: t('nav.telemetry'), path: '/telemetry' },
    { label: t('nav.gaming'), path: '/gaming' },
    { label: t('nav.hcl'), path: '/hcl' },
    { label: t('nav.report'), path: '/report' },
    { label: t('nav.legal'), path: '/legal' },
  ];

  return (
    <footer className="footer">
      <div className="container footer-inner">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
          <AmmqrSealMark size={18} className="brand-seal" />
          <span className="display" style={{ fontSize: '0.92rem', fontWeight: 700, color: 'var(--ink)' }}>
            Ammqr OS
          </span>
        </div>

        <div className="footer-links">
          {links.map((l) => (
            <a
              key={l.path}
              href={pathFor(l.path)}
              onClick={(e) => {
                e.preventDefault();
                navigate(l.path);
              }}
            >
              {l.label}
            </a>
          ))}
          <a
            href="https://github.com/ammqr2011/Ammqr"
            target="_blank"
            rel="noopener noreferrer"
          >
            GitHub ↗
          </a>
        </div>

        <span className="mono" style={{ fontSize: '0.7rem', color: 'var(--dim)' }}>
          GPL-3.0 · 0 B Telemetry · by{' '}
          <a
            href="https://github.com/ammqr2011"
            target="_blank"
            rel="noopener noreferrer"
            style={{ color: 'var(--gold)', textDecoration: 'none' }}
          >
            ammqr2011
          </a>
        </span>
      </div>
    </footer>
  );
};
