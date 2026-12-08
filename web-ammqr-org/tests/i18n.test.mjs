import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  BASE_EN,
  RTL_LANGS,
  TIER1_CODES,
  TIER1_TRANSLATIONS,
  WORLD_LANGUAGES,
  isKnownLangSegment,
  isRtlLang,
  normalizeLangCode,
} from '../shared/locales.mjs';

describe('ammqr.org i18n & localization engine', () => {
  it('supports 100+ world languages and all 10 Tier-1 locales', () => {
    assert.ok(WORLD_LANGUAGES.length >= 100, `Expected >= 100 languages, got ${WORLD_LANGUAGES.length}`);
    assert.equal(TIER1_CODES.length, 10);
    for (const code of TIER1_CODES) {
      assert.ok(TIER1_TRANSLATIONS[code], `Missing Tier-1 dictionary for ${code}`);
    }
  });

  it('normalizes language tags and RTL direction accurately', () => {
    assert.equal(normalizeLangCode('en-US'), 'en');
    assert.equal(normalizeLangCode('tr_TR'), 'tr');
    assert.equal(normalizeLangCode('zh-TW'), 'zh-TW');
    assert.equal(normalizeLangCode('zh-CN'), 'zh-CN');
    assert.equal(normalizeLangCode('pt-BR'), 'pt-BR');
    assert.equal(isKnownLangSegment('tr'), true);
    assert.equal(isKnownLangSegment('not-a-lang'), false);
    assert.equal(isRtlLang('ar'), true);
    assert.equal(isRtlLang('he'), true);
    assert.equal(isRtlLang('en'), false);
    assert.ok(RTL_LANGS.has('ar'));
  });

  it('ensures EN and TR dictionaries have complete non-empty strings', () => {
    const enKeys = Object.keys(BASE_EN);
    assert.ok(enKeys.length >= 200);
    for (const key of enKeys) {
      assert.ok(typeof BASE_EN[key] === 'string' && BASE_EN[key].trim().length > 0, `Empty en key: ${key}`);
      assert.ok(
        typeof TIER1_TRANSLATIONS.tr[key] === 'string' && TIER1_TRANSLATIONS.tr[key].trim().length > 0,
        `Missing/empty tr key: ${key}`,
      );
    }
  });
});
