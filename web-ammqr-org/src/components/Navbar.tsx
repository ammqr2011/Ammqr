import React, { useEffect, useState } from 'react';
import { Menu, Moon, Play, Sun, X } from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';
import { AmmqrSealMark } from './CodexOrnaments';
import { GlobePill } from './GlobePill';

interface NavbarProps {
  user: { username: string; email: string } | null;
}

export const Navbar: React.FC<NavbarProps> = ({ user }) => {
  const { subPath, navigate, pathFor, theme, setTheme, t } = useI18n();
  const [mobileOpen, setMobileOpen] = useState(false);

  useEffect(() => {
    setMobileOpen(false);
  }, [subPath]);

  useEffect(() => {
    if (!mobileOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setMobileOpen(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [mobileOpen]);

  const jumpHomeSection = (anchor: string) => {
    if (subPath !== '/' && subPath !== '') {
      navigate('/');
      setTimeout(() => {
        document.getElementById(anchor)?.scrollIntoView({ behavior: 'smooth' });
      }, 80);
    } else {
      document.getElementById(anchor)?.scrollIntoView({ behavior: 'smooth' });
    }
  };

  const items = [
    { label: t('nav.home'), path: '/' },
    { label: t('nav.architecture'), path: '/', anchor: 'architecture' },
    { label: t('nav.storeShort'), path: '/store' },
    { label: t('nav.docs'), path: '/docs' },
    { label: t('nav.releases'), path: '/releases' },
    { label: t('nav.benchmarks'), path: '/benchmarks' },
    { label: t('nav.download'), path: '/download' },
  ];

  const isActive = (p: string, anchor?: string) => {
    if (anchor) return false;
    if (p === '/') return subPath === '/' || subPath === '';
    return subPath === p || subPath.startsWith(`${p}/`);
  };

  return (
    <header className="navbar">
      <div className="container navbar-inner">
        <a
          href={pathFor('/')}
          className="brand"
          onClick={(e) => {
            e.preventDefault();
            navigate('/');
          }}
        >
          <AmmqrSealMark size={22} className="brand-seal" />
          <span className="brand-word">Ammqr OS</span>
          <span className="brand-version">1.0</span>
        </a>

        <nav className="nav-links" aria-label="Main navigation">
          {items.map((it) => (
            <a
              key={it.label}
              href={it.anchor ? `${pathFor('/')}#${it.anchor}` : pathFor(it.path)}
              className={`nav-link ${isActive(it.path, it.anchor) ? 'active' : ''}`}
              aria-current={isActive(it.path, it.anchor) ? 'page' : undefined}
              onClick={(e) => {
                e.preventDefault();
                if (it.anchor) {
                  jumpHomeSection(it.anchor);
                } else {
                  navigate(it.path);
                }
              }}
            >
              {it.label}
            </a>
          ))}
        </nav>

        <div className="nav-actions">
          <div className="theme-switch-pill" role="group" aria-label="Theme mode">
            <button
              type="button"
              className={`theme-switch-opt ${theme === 'daylight' ? 'active' : ''}`}
              aria-pressed={theme === 'daylight'}
              title="White Theme (Light)"
              onClick={() => setTheme('daylight')}
            >
              <Sun size={13} />
              <span>{t('nav.light')}</span>
            </button>
            <button
              type="button"
              className={`theme-switch-opt ${theme !== 'daylight' ? 'active' : ''}`}
              aria-pressed={theme !== 'daylight'}
              title="Glacier Obsidian (Dark)"
              onClick={() => setTheme('obsidian')}
            >
              <Moon size={13} />
              <span>{t('nav.dark')}</span>
            </button>
          </div>

          <GlobePill />

          <a
            href="https://github.com/ammqr2011/Ammqr"
            target="_blank"
            rel="noopener noreferrer"
            className="nav-icon-btn nav-github-btn"
            aria-label="Ammqr OS on GitHub"
            title="GitHub · ammqr2011/Ammqr"
          >
            <svg width="16" height="16" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
              <path d="M12 .5C5.65.5.5 5.65.5 12c0 5.08 3.29 9.39 7.86 10.91.58.11.79-.25.79-.56 0-.28-.01-1.02-.02-2-3.2.7-3.88-1.54-3.88-1.54-.52-1.33-1.28-1.68-1.28-1.68-1.05-.72.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.77 2.71 1.26 3.37.96.1-.75.4-1.26.73-1.55-2.55-.29-5.24-1.28-5.24-5.69 0-1.26.45-2.29 1.19-3.1-.12-.29-.52-1.46.11-3.05 0 0 .97-.31 3.18 1.18a11.08 11.08 0 0 1 5.79 0c2.21-1.49 3.18-1.18 3.18-1.18.63 1.59.23 2.76.11 3.05.74.81 1.19 1.84 1.19 3.1 0 4.42-2.69 5.39-5.26 5.68.41.36.78 1.07.78 2.15 0 1.55-.01 2.8-.01 3.18 0 .31.21.67.8.56A11.51 11.51 0 0 0 23.5 12C23.5 5.65 18.35.5 12 .5Z" />
            </svg>
          </a>

          <a
            href={pathFor(user ? '/dashboard' : '/auth')}
            className="nav-text-link"
            onClick={(e) => {
              e.preventDefault();
              navigate(user ? '/dashboard' : '/auth');
            }}
          >
            {user ? user.username : t('nav.signIn')}
          </a>

          <a
            href={pathFor('/try')}
            className="btn-forge"
            onClick={(e) => {
              e.preventDefault();
              navigate('/try');
            }}
          >
            <Play size={13} fill="currentColor" />
            {t('nav.try')}
          </a>

          <button
            type="button"
            className="nav-icon-btn mobile-menu-btn"
            aria-label={mobileOpen ? 'Close navigation menu' : 'Open navigation menu'}
            aria-expanded={mobileOpen}
            onClick={() => setMobileOpen((v) => !v)}
          >
            {mobileOpen ? <X size={18} /> : <Menu size={18} />}
          </button>
        </div>
      </div>

      {mobileOpen && (
        <nav className="mobile-nav-drawer" aria-label="Mobile navigation">
          <div className="container mobile-nav-inner">
            {items.map((it) => (
              <a
                key={it.label}
                href={it.anchor ? `${pathFor('/')}#${it.anchor}` : pathFor(it.path)}
                className={`mobile-nav-link ${isActive(it.path, it.anchor) ? 'active' : ''}`}
                onClick={(e) => {
                  e.preventDefault();
                  setMobileOpen(false);
                  if (it.anchor) jumpHomeSection(it.anchor);
                  else navigate(it.path);
                }}
              >
                {it.label}
              </a>
            ))}
            <a
              href={pathFor(user ? '/dashboard' : '/auth')}
              className={`mobile-nav-link ${isActive(user ? '/dashboard' : '/auth') ? 'active' : ''}`}
              onClick={(e) => {
                e.preventDefault();
                setMobileOpen(false);
                navigate(user ? '/dashboard' : '/auth');
              }}
            >
              {user ? `@${user.username}` : t('nav.signIn')}
            </a>
            <a
              href="https://github.com/ammqr2011/Ammqr"
              target="_blank"
              rel="noopener noreferrer"
              className="mobile-nav-link"
              onClick={() => setMobileOpen(false)}
            >
              GitHub (ammqr2011/Ammqr) ↗
            </a>
            <a
              href={pathFor('/try')}
              className="mobile-nav-link active"
              onClick={(e) => {
                e.preventDefault();
                setMobileOpen(false);
                navigate('/try');
              }}
            >
              {t('nav.try')}
            </a>
          </div>
        </nav>
      )}
    </header>
  );
};
