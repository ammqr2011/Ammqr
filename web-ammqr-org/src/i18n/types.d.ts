declare module '../../shared/locales.mjs' {
  export interface LangMeta {
    code: string;
    name: string;
    nativeName: string;
    tier: 1 | 2;
    rtl: boolean;
  }
  export const BASE_EN: Record<string, string>;
  export const TIER1_TRANSLATIONS: Record<string, Record<string, string>>;
  export const TIER1_CODES: string[];
  export const GLOSSARY_TERMS: string[];
  export const WORLD_LANGUAGES: LangMeta[];
  export function normalizeLangCode(raw: string): string;
  export function isKnownLangSegment(seg: string): boolean;
  export function getLangMeta(code: string): LangMeta;
  export function isRtlLang(code: string): boolean;
  export function getTier1Dict(code: string): Record<string, string> | null;
}
