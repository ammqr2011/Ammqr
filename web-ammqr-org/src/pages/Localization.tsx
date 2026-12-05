import React, { useEffect, useState } from 'react';
import { CheckCircle2, Download, Globe, Lock } from 'lucide-react';
import { GLOSSARY_TERMS } from '../../shared/locales.mjs';
import { WORLD_LANGUAGES, useI18n } from '../i18n/I18nContext';

interface Contribution {
  id: number;
  lang: string;
  key_name: string;
  value: string;
  author: string;
  created_at: string;
}

export const LocalizationPage: React.FC = () => {
  const { t, lang: activeLang } = useI18n();
  const [targetLang, setTargetLang] = useState(activeLang);
  const [keyName, setKeyName] = useState('hero.title1');
  const [value, setValue] = useState('');
  const [author, setAuthor] = useState('');
  const [done, setDone] = useState(false);
  const [error, setError] = useState('');
  const [recent, setRecent] = useState<Contribution[]>([]);

  const loadRecent = () => {
    fetch('/api/v1/i18n/contributions')
      .then((r) => r.json())
      .then((d) => setRecent(d.contributions || []))
      .catch(() => {});
  };

  useEffect(() => {
    loadRecent();
  }, []);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError('');
    setDone(false);
    try {
      const resp = await fetch('/api/v1/i18n/contribute', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ lang: targetLang, key_name: keyName, value, author }),
      });
      const data = await resp.json().catch(() => ({}));
      if (!resp.ok) {
        setError(data.error || 'Failed to submit');
        return;
      }
      setDone(true);
      setValue('');
      loadRecent();
    } catch {
      setError('Network error submitting translation proposal.');
    }
  };

  return (
    <div className="container page-pad">
      <div className="section-header">
        <span className="pill-badge amber" style={{ marginBlockEnd: 12 }}>
          <Globe size={14} /> {WORLD_LANGUAGES.length} Languages • Tier-1 Native + Glossary Lock
        </span>
        <h2>{t('loc.title')}</h2>
        <p>{t('loc.subtitle')}</p>
        <div style={{ marginBlockStart: 16 }}>
          <a href="/api/v1/i18n/en" download="ammqr-en.json" className="btn btn-cyan">
            <Download size={15} /> {t('loc.downloadJson')}
          </a>
        </div>
      </div>

      <div className="grid-2">
        <div className="card">
          <h3 style={{ marginTop: 0 }}>{t('loc.contributeTitle')}</h3>
          <form onSubmit={handleSubmit} style={{ display: 'flex', flexDirection: 'column', gap: 14 }}>
            <div>
              <label className="field-label">{t('loc.langLabel')}</label>
              <select
                className="select"
                value={targetLang}
                onChange={(e) => setTargetLang(e.target.value)}
              >
                {WORLD_LANGUAGES.map((l) => (
                  <option key={l.code} value={l.code}>
                    {l.nativeName} ({l.name} — {l.code})
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label className="field-label">{t('loc.keyLabel')}</label>
              <input
                className="input mono"
                value={keyName}
                onChange={(e) => setKeyName(e.target.value)}
                required
              />
            </div>
            <div>
              <label className="field-label">{t('loc.valueLabel')}</label>
              <textarea
                className="textarea"
                rows={3}
                value={value}
                onChange={(e) => setValue(e.target.value)}
                required
              />
            </div>
            <div>
              <label className="field-label">{t('loc.authorLabel')}</label>
              <input
                className="input"
                value={author}
                onChange={(e) => setAuthor(e.target.value)}
                required
              />
            </div>
            {error && <div style={{ color: 'var(--rose)', fontSize: '0.86rem' }}>{error}</div>}
            {done && (
              <div style={{ color: 'var(--emerald)', fontSize: '0.88rem', display: 'flex', alignItems: 'center', gap: 6 }}>
                <CheckCircle2 size={16} /> {t('loc.submitted')}
              </div>
            )}
            <button type="submit" className="btn btn-primary">
              {t('loc.submitBtn')}
            </button>
          </form>
        </div>

        <div className="card">
          <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBlockEnd: 12 }}>
            <Lock size={18} color="var(--amber)" />
            <h3 style={{ margin: 0 }}>{t('loc.glossaryTitle')}</h3>
          </div>
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, marginBlockEnd: 20 }}>
            {GLOSSARY_TERMS.map((term) => (
              <span key={term} className="pill-badge mono">
                {term}
              </span>
            ))}
          </div>

          {recent.length > 0 && (
            <>
              <div className="field-label">Recent Community Proposals</div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {recent.slice(0, 6).map((c) => (
                  <div key={c.id} className="code-box" style={{ padding: 10 }}>
                    <span style={{ color: 'var(--amber)' }}>[{c.lang}]</span> {c.key_name} = &quot;{c.value}&quot; — {c.author}
                  </div>
                ))}
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
};
