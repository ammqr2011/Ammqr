import {
  GLOSSARY_TERMS,
  RTL_LANGS,
  TIER1_CODES,
  WORLD_LANGUAGES,
  getLangMeta,
  isKnownLangSegment,
  isRtlLang,
  normalizeLangCode,
} from './languages.mjs';
import { TIER1_A } from './tier1-a.mjs';
import { TIER1_B } from './tier1-b.mjs';

export const TIER1_TRANSLATIONS = {
  ...TIER1_A,
  ...TIER1_B,
};

export const BASE_EN = TIER1_TRANSLATIONS.en;

export function getTier1Dict(code) {
  const norm = normalizeLangCode(code);
  return TIER1_TRANSLATIONS[norm] || null;
}

export {
  GLOSSARY_TERMS,
  RTL_LANGS,
  TIER1_CODES,
  WORLD_LANGUAGES,
  getLangMeta,
  isKnownLangSegment,
  isRtlLang,
  normalizeLangCode,
};
