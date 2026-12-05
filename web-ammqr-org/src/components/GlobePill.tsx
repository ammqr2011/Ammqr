import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Check, Globe, Loader2 } from 'lucide-react';
import { WORLD_LANGUAGES, useI18n } from '../i18n/I18nContext';

export const GlobePill: React.FC = () => {
  const { lang, setLang, loading, t, navigate } = useI18n();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onDocClick);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, []);

  const current = useMemo(
    () => WORLD_LANGUAGES.find((l) => l.code === lang) || WORLD_LANGUAGES[0],
    [lang]
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return WORLD_LANGUAGES;
    return WORLD_LANGUAGES.filter(
      (l) =>
        l.code.toLowerCase().includes(q) ||
        l.name.toLowerCase().includes(q) ||
        l.nativeName.toLowerCase().includes(q)
    );
  }, [query]);

  const tier1 = filtered.filter((l) => l.tier === 1);
  const tier2 = filtered.filter((l) => l.tier === 2);

  return (
    <div className="globe-wrap" ref={wrapRef}>
      <button
        type="button"
        className="globe-btn"
        onClick={() => setOpen((v) => !v)}
        aria-label="Select Language"
        aria-expanded={open}
        aria-haspopup="menu"
      >
        {loading ? <Loader2 size={14} className="spin" /> : <Globe size={14} />}
        <span>{current.code.toUpperCase()}</span>
        {current.rtl && <span style={{ color: 'var(--amber)', fontSize: '0.68rem' }}>RTL</span>}
      </button>

      {open && (
        <div className="globe-menu" role="menu">
          <div className="globe-search">
            <input
              type="search"
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={t('nav.searchLang')}
            />
          </div>
          <div className="globe-list">
            {tier1.length > 0 && (
              <>
                <div className="globe-group-label">{t('nav.tier1Label')}</div>
                {tier1.map((l) => (
                  <button
                    key={l.code}
                    type="button"
                    className={`globe-item ${l.code === lang ? 'selected' : ''}`}
                    onClick={() => {
                      setLang(l.code);
                      setOpen(false);
                      setQuery('');
                    }}
                  >
                    <span>
                      <strong>{l.nativeName}</strong>{' '}
                      <span style={{ color: 'var(--muted)', fontSize: '0.76rem' }}>({l.name})</span>
                    </span>
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                      {l.rtl && (
                        <span style={{ fontSize: '0.66rem', color: 'var(--amber)' }}>RTL</span>
                      )}
                      {l.code === lang && <Check size={14} />}
                    </span>
                  </button>
                ))}
              </>
            )}

            {tier2.length > 0 && (
              <>
                <div className="globe-group-label">{t('nav.tier2Label')}</div>
                {tier2.map((l) => (
                  <button
                    key={l.code}
                    type="button"
                    className={`globe-item ${l.code === lang ? 'selected' : ''}`}
                    onClick={() => {
                      setLang(l.code);
                      setOpen(false);
                      setQuery('');
                    }}
                  >
                    <span>
                      {l.nativeName}{' '}
                      <span style={{ color: 'var(--muted)', fontSize: '0.76rem' }}>({l.name})</span>
                    </span>
                    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                      {l.rtl && (
                        <span style={{ fontSize: '0.66rem', color: 'var(--amber)' }}>RTL</span>
                      )}
                      {l.code === lang && <Check size={14} />}
                    </span>
                  </button>
                ))}
              </>
            )}
          </div>
          <a
            href={`/${lang}/docs/localization`}
            className="globe-footer"
            onClick={(e) => {
              e.preventDefault();
              setOpen(false);
              navigate('/docs/localization');
            }}
          >
            {t('nav.helpTranslate')}
          </a>
        </div>
      )}
    </div>
  );
};
