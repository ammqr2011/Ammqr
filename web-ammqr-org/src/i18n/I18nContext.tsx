import React, { createContext, useCallback, useContext, useEffect, useState } from 'react';
import {
  BASE_EN,
  WORLD_LANGUAGES,
  getLangMeta,
  getTier1Dict,
  isKnownLangSegment,
  isRtlLang,
  normalizeLangCode,
} from '../../shared/locales.mjs';

export type SiteTheme = 'obsidian' | 'daylight' | 'high-contrast';

interface I18nValue {
  lang: string;
  dir: 'ltr' | 'rtl';
  tier: 1 | 2;
  loading: boolean;
  theme: SiteTheme;
  setTheme: (th: SiteTheme) => void;
  setLang: (code: string) => void;
  t: (key: string) => string;
  pathFor: (subPath: string) => string;
  subPath: string;
  navigate: (subPath: string) => void;
}

const BASE_MAP = BASE_EN as Record<string, string>;

const I18nCtx = createContext<I18nValue | null>(null);

function safeStorageGet(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function safeStorageSet(key: string, val: string): void {
  try {
    window.localStorage.setItem(key, val);
  } catch {
    // Private mode or restricted storage
  }
}

function parseLocation(): { lang: string; subPath: string } {
  const segs = window.location.pathname.split('/').filter(Boolean);
  if (segs.length > 0 && isKnownLangSegment(segs[0])) {
    const lang = normalizeLangCode(segs[0]);
    const rest = '/' + segs.slice(1).join('/');
    return { lang, subPath: rest };
  }
  const saved = safeStorageGet('ammqr_lang');
  const browserLang = typeof navigator !== 'undefined' ? (navigator.language || '') : '';
  const detected = browserLang.toLowerCase().startsWith('tr') ? 'tr' : (document.documentElement.lang || 'en');
  const lang = normalizeLangCode(saved || detected || 'en');
  return { lang, subPath: window.location.pathname || '/' };
}

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const initial = parseLocation();
  const [lang, setLangState] = useState<string>(initial.lang);
  const [subPath, setSubPath] = useState<string>(initial.subPath);
  const [strings, setStrings] = useState<Record<string, string>>(
    () => getTier1Dict(initial.lang) || BASE_EN
  );
  const [loading, setLoading] = useState<boolean>(false);
  const [theme, setThemeState] = useState<SiteTheme>(() => {
    const qp = new URLSearchParams(window.location.search).get('theme');
    if (qp === 'light' || qp === 'white' || qp === 'daylight') return 'daylight';
    if (qp === 'dark' || qp === 'obsidian') return 'obsidian';
    if (qp === 'high-contrast') return 'high-contrast';
    const saved = safeStorageGet('ammqr_theme') as SiteTheme | null;
    return saved && ['obsidian', 'daylight', 'high-contrast'].includes(saved) ? saved : 'obsidian';
  });

  const dir: 'ltr' | 'rtl' = isRtlLang(lang) ? 'rtl' : 'ltr';
  const meta = getLangMeta(lang);

  useEffect(() => {
    document.documentElement.lang = lang;
    document.documentElement.dir = dir;
    document.cookie = `ammqr_lang=${encodeURIComponent(lang)}; path=/; max-age=31536000; SameSite=Lax`;
    safeStorageSet('ammqr_lang', lang);
  }, [lang, dir]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    safeStorageSet('ammqr_theme', theme);
  }, [theme]);

  useEffect(() => {
    const nativeDict = getTier1Dict(lang);
    if (nativeDict) {
      setStrings(nativeDict);
      setLoading(false);
      return;
    }
    let cancelled = false;
    setLoading(true);
    fetch(`/api/v1/i18n/${encodeURIComponent(lang)}`)
      .then((r) => r.json())
      .then((data) => {
        if (!cancelled && data?.strings) {
          setStrings({ ...BASE_EN, ...data.strings });
        }
      })
      .catch(() => {
        if (!cancelled) setStrings(BASE_EN);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [lang]);

  useEffect(() => {
    const onPop = () => {
      const parsed = parseLocation();
      setLangState(parsed.lang);
      setSubPath(parsed.subPath);
    };
    window.addEventListener('popstate', onPop);
    return () => window.removeEventListener('popstate', onPop);
  }, []);

  const pathFor = useCallback(
    (target: string) => {
      const clean = target === '/' ? '' : target.startsWith('/') ? target : `/${target}`;
      return `/${lang}${clean}`;
    },
    [lang]
  );

  const navigate = useCallback(
    (target: string) => {
      const clean = target === '/' ? '/' : target.startsWith('/') ? target : `/${target}`;
      const full = clean === '/' ? `/${lang}` : `/${lang}${clean}`;
      window.history.pushState({}, '', full);
      setSubPath(clean);
      window.scrollTo({ top: 0, behavior: 'smooth' });
    },
    [lang]
  );

  const setLang = useCallback(
    (code: string) => {
      const norm = normalizeLangCode(code);
      setLangState(norm);
      const clean = subPath === '/' ? '' : subPath;
      const suffix = `${window.location.search}${window.location.hash}`;
      window.history.pushState({}, '', `/${norm}${clean}${suffix}`);
    },
    [subPath]
  );

  const t = useCallback((key: string) => strings[key] || BASE_MAP[key] || key, [strings]);

  return (
    <I18nCtx.Provider
      value={{
        lang,
        dir,
        tier: meta.tier === 1 ? 1 : 2,
        loading,
        theme,
        setTheme: setThemeState,
        setLang,
        t,
        pathFor,
        subPath,
        navigate,
      }}
    >
      {children}
    </I18nCtx.Provider>
  );
};

export function useI18n() {
  const ctx = useContext(I18nCtx);
  if (!ctx) throw new Error('useI18n must be used inside I18nProvider');
  return ctx;
}

export { WORLD_LANGUAGES };
