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
    assert.equal(normalizeLangCode('pt_BR'), 'pt-BR');
    assert.equal(normalizeLangCode('pt-PT'), 'pt-PT');
    assert.equal(normalizeLangCode('pt'), 'pt-BR');
    assert.equal(isKnownLangSegment('tr'), true);
    assert.equal(isKnownLangSegment('not-a-lang'), false);
    assert.equal(isRtlLang('ar'), true);
    assert.equal(isRtlLang('he'), true);
    assert.equal(isRtlLang('en'), false);
    assert.ok(RTL_LANGS.has('ar'));
  });

  it('ensures ALL 10 Tier-1 dictionaries have 100% key parity and zero stale codenames/v2.0 branding', () => {
    const enKeys = Object.keys(BASE_EN);
    assert.ok(enKeys.length >= 210);
    for (const code of TIER1_CODES) {
      const dict = TIER1_TRANSLATIONS[code];
      const missing = enKeys.filter((k) => !(k in dict) || typeof dict[k] !== 'string' || !dict[k].trim());
      assert.deepEqual(missing, [], `Locale "${code}" has missing/empty keys: ${missing.join(', ')}`);
      const blob = JSON.stringify(dict).toLowerCase();
      assert.ok(!blob.includes(['project', 'asteria'].join(' ')), `Stale codename found in locale "${code}"`);
      assert.ok(!/obsidian & titanium/i.test(blob), `Stale "Obsidian & Titanium" found in locale "${code}"`);
      assert.ok(!/\bv2\.0\.0\b/i.test(blob), `Stale "v2.0.0" found in locale "${code}"`);
    }
  });
});
