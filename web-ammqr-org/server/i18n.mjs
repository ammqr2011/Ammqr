import crypto from 'node:crypto';
import {
  BASE_EN,
  GLOSSARY_TERMS,
  TIER1_CODES,
  WORLD_LANGUAGES,
  getLangMeta,
  getTier1Dict,
  isRtlLang,
  normalizeLangCode,
} from '../shared/locales.mjs';

const SOURCE_HASH = crypto
  .createHash('sha256')
  .update(JSON.stringify(BASE_EN))
  .digest('hex')
  .slice(0, 16);

// Sort glossary terms longest-first so compound terms lock cleanly before substrings
const SORTED_GLOSSARY = [...GLOSSARY_TERMS].sort((a, b) => b.length - a.length);

export function applyGlossaryLock(text) {
  const locked = [];
  let out = text;
  for (const term of SORTED_GLOSSARY) {
    if (out.includes(term)) {
      const idx = locked.length;
      locked.push(term);
      out = out.split(term).join(`__AMQ${idx}__`);
    }
  }
  return { text: out, locked };
}

export function restoreGlossaryLock(translated, locked) {
  let out = translated;
  for (let i = 0; i < locked.length; i += 1) {
    const re = new RegExp(`__\\s*AMQ\\s*${i}\\s*__`, 'gi');
    out = out.replace(re, locked[i]);
  }
  return out;
}

async function translateBatchDynamic(langCode, entries) {
  const SEP = '\n[[[SPLIT_AMQ]]]\n';
  const lockedRecords = entries.map(([, val]) => applyGlossaryLock(val));
  const joined = lockedRecords.map((r) => r.text).join(SEP);

  const url =
    'https://translate.googleapis.com/translate_a/single?client=gtx&sl=en&dt=t&tl=' +
    encodeURIComponent(langCode) +
    '&q=' +
    encodeURIComponent(joined);

  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), 5000);
  try {
    const resp = await fetch(url, {
      signal: ctrl.signal,
      headers: { 'User-Agent': 'Ammqr-i18n-Engine/2.0' },
    });
    if (!resp.ok) return null;
    const data = await resp.json();
    const combined = Array.isArray(data?.[0])
      ? data[0].map((seg) => (Array.isArray(seg) ? seg[0] : '')).join('')
      : '';
    const parts = combined.split(/\s*\[\[\[\s*SPLIT_AMQ\s*\]\]\]\s*/i);
    if (parts.length !== entries.length) {
      return null;
    }
    const result = {};
    for (let i = 0; i < entries.length; i += 1) {
      const [key] = entries[i];
      result[key] = restoreGlossaryLock(parts[i].trim(), lockedRecords[i].locked);
    }
    return result;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export async function getLocaleBundle(db, rawLang) {
  const lang = normalizeLangCode(rawLang);
  const meta = getLangMeta(lang);
  const dir = isRtlLang(lang) ? 'rtl' : 'ltr';

  // Tier-1 Built-in Native (0 ms instant)
  const tier1 = getTier1Dict(lang);
  if (tier1) {
    return {
      lang,
      dir,
      tier: 1,
      cached: true,
      glossaryLocked: true,
      meta,
      strings: tier1,
    };
  }

  // Tier-2 Check SQLite persistent cache
  const cachedRow = db
    .prepare('SELECT strings_json, source_hash FROM i18n_cache WHERE lang = ?')
    .get(lang);
  if (cachedRow && cachedRow.source_hash === SOURCE_HASH) {
    try {
      return {
        lang,
        dir,
        tier: 2,
        cached: true,
        glossaryLocked: true,
        meta,
        strings: JSON.parse(cachedRow.strings_json),
      };
    } catch {
      // fall through to re-translate
    }
  }

  // Translate in small safe chunks so URL length stays well under limits
  const allEntries = Object.entries(BASE_EN);
  const translated = { ...BASE_EN };
  let anySuccess = false;
  const CHUNK = 16;
  for (let i = 0; i < allEntries.length; i += CHUNK) {
    const slice = allEntries.slice(i, i + CHUNK);
    const batch = await translateBatchDynamic(lang, slice);
    if (batch) {
      Object.assign(translated, batch);
      anySuccess = true;
    }
  }

  if (anySuccess) {
    db.prepare(
      `INSERT INTO i18n_cache (lang, strings_json, source_hash, updated_at)
       VALUES (?, ?, ?, datetime('now'))
       ON CONFLICT(lang) DO UPDATE SET
         strings_json = excluded.strings_json,
         source_hash = excluded.source_hash,
         updated_at = datetime('now')`
    ).run(lang, JSON.stringify(translated), SOURCE_HASH);
  }

  return {
    lang,
    dir,
    tier: 2,
    cached: false,
    glossaryLocked: true,
    translatedOnline: anySuccess,
    meta,
    strings: translated,
  };
}

export function detectAcceptLanguage(headerVal) {
  if (!headerVal || typeof headerVal !== 'string') return 'en';
  const prefs = headerVal
    .split(',')
    .map((part) => {
      const [tag, qPart] = part.trim().split(';');
      const q = qPart && qPart.startsWith('q=') ? Number.parseFloat(qPart.slice(2)) : 1.0;
      return { tag: tag.trim(), q: Number.isFinite(q) ? q : 0 };
    })
    .sort((a, b) => b.q - a.q);

  for (const p of prefs) {
    if (!p.tag || p.tag === '*') continue;
    const norm = normalizeLangCode(p.tag);
    if (norm !== 'en' || p.tag.toLowerCase().startsWith('en')) {
      return norm;
    }
  }
  return 'en';
}

export function buildHreflangTags(baseUrl, subPath) {
  const cleanSub = subPath === '/' ? '' : subPath;
  const tags = TIER1_CODES.map(
    (code) => `<link rel="alternate" hreflang="${code}" href="${baseUrl}/${code}${cleanSub}" />`
  );
  tags.push(`<link rel="alternate" hreflang="x-default" href="${baseUrl}/en${cleanSub}" />`);
  return tags.join('\n    ');
}

export function getLanguagesInfo() {
  return {
    total: WORLD_LANGUAGES.length,
    tier1Count: TIER1_CODES.length,
    tier2Count: WORLD_LANGUAGES.length - TIER1_CODES.length,
    glossaryTerms: GLOSSARY_TERMS,
    languages: WORLD_LANGUAGES,
  };
}
