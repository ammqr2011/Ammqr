// Ammqr OS v2 Global Language Registry — 10 Tier-1 Native + 95+ Dynamic ISO Languages (105+ Total)

export const RTL_LANGS = new Set(['ar', 'he', 'fa', 'ur', 'ps', 'ku', 'sd', 'yi', 'dv', 'ug']);

export const GLOSSARY_TERMS = [
  'Ammqr OS v2',
  'Obsidian & Titanium',
  'Hybrid Framekernel',
  'Orb Store',
  'LeanCore',
  'GameMode',
  'GameHub',
  'ShellX',
  'Wayland',
  'Ed25519',
  'SHA-256',
  'AArch64',
  'x86_64',
  'Vulkan',
  'DX11/12',
  'ABI v1',
  'MGLRU',
  'PE32+',
  'Ring-0',
  'Ammqr',
  'ARM64',
  'amwin',
  'Vault',
  'AQFS',
  'UEFI',
  'QEMU',
  'WASI',
  'AMA',
  'NEX',
  'LZ4',
  'PSI',
  'Orb',
  '.aqp',
  '.exe',
  '.sys',
];

export const TIER1_CODES = ['en', 'tr', 'zh-CN', 'es', 'ar', 'de', 'fr', 'ja', 'ru', 'pt-BR'];

export const WORLD_LANGUAGES = [
  // Tier-1 Native (10 built-in, 0 ms instant switch)
  { code: 'en', name: 'English', nativeName: 'English', tier: 1, rtl: false },
  { code: 'tr', name: 'Turkish', nativeName: 'Türkçe', tier: 1, rtl: false },
  { code: 'zh-CN', name: 'Chinese (Simplified)', nativeName: '简体中文', tier: 1, rtl: false },
  { code: 'es', name: 'Spanish', nativeName: 'Español', tier: 1, rtl: false },
  { code: 'ar', name: 'Arabic', nativeName: 'العربية', tier: 1, rtl: true },
  { code: 'de', name: 'German', nativeName: 'Deutsch', tier: 1, rtl: false },
  { code: 'fr', name: 'French', nativeName: 'Français', tier: 1, rtl: false },
  { code: 'ja', name: 'Japanese', nativeName: '日本語', tier: 1, rtl: false },
  { code: 'ru', name: 'Russian', nativeName: 'Русский', tier: 1, rtl: false },
  { code: 'pt-BR', name: 'Portuguese (Brazil)', nativeName: 'Português (BR)', tier: 1, rtl: false },
  // Tier-2 Dynamic ISO World Languages (96+ languages with Glossary Lock & SQLite persistent cache)
  { code: 'ko', name: 'Korean', nativeName: '한국어', tier: 2, rtl: false },
  { code: 'it', name: 'Italian', nativeName: 'Italiano', tier: 2, rtl: false },
  { code: 'nl', name: 'Dutch', nativeName: 'Nederlands', tier: 2, rtl: false },
  { code: 'pl', name: 'Polish', nativeName: 'Polski', tier: 2, rtl: false },
  { code: 'sv', name: 'Swedish', nativeName: 'Svenska', tier: 2, rtl: false },
  { code: 'no', name: 'Norwegian', nativeName: 'Norsk', tier: 2, rtl: false },
  { code: 'da', name: 'Danish', nativeName: 'Dansk', tier: 2, rtl: false },
  { code: 'fi', name: 'Finnish', nativeName: 'Suomi', tier: 2, rtl: false },
  { code: 'uk', name: 'Ukrainian', nativeName: 'Українська', tier: 2, rtl: false },
  { code: 'he', name: 'Hebrew', nativeName: 'עברית', tier: 2, rtl: true },
  { code: 'fa', name: 'Persian', nativeName: 'فارسی', tier: 2, rtl: true },
  { code: 'ur', name: 'Urdu', nativeName: 'اردو', tier: 2, rtl: true },
  { code: 'hi', name: 'Hindi', nativeName: 'हिन्दी', tier: 2, rtl: false },
  { code: 'bn', name: 'Bengali', nativeName: 'বাংলা', tier: 2, rtl: false },
  { code: 'id', name: 'Indonesian', nativeName: 'Bahasa Indonesia', tier: 2, rtl: false },
  { code: 'ms', name: 'Malay', nativeName: 'Bahasa Melayu', tier: 2, rtl: false },
  { code: 'vi', name: 'Vietnamese', nativeName: 'Tiếng Việt', tier: 2, rtl: false },
  { code: 'th', name: 'Thai', nativeName: 'ไทย', tier: 2, rtl: false },
  { code: 'el', name: 'Greek', nativeName: 'Ελληνικά', tier: 2, rtl: false },
  { code: 'cs', name: 'Czech', nativeName: 'Čeština', tier: 2, rtl: false },
  { code: 'hu', name: 'Hungarian', nativeName: 'Magyar', tier: 2, rtl: false },
  { code: 'ro', name: 'Romanian', nativeName: 'Română', tier: 2, rtl: false },
  { code: 'bg', name: 'Bulgarian', nativeName: 'Български', tier: 2, rtl: false },
  { code: 'hr', name: 'Croatian', nativeName: 'Hrvatski', tier: 2, rtl: false },
  { code: 'sr', name: 'Serbian', nativeName: 'Српски', tier: 2, rtl: false },
  { code: 'sk', name: 'Slovak', nativeName: 'Slovenčina', tier: 2, rtl: false },
  { code: 'sl', name: 'Slovenian', nativeName: 'Slovenščina', tier: 2, rtl: false },
  { code: 'lt', name: 'Lithuanian', nativeName: 'Lietuvių', tier: 2, rtl: false },
  { code: 'lv', name: 'Latvian', nativeName: 'Latviešu', tier: 2, rtl: false },
  { code: 'et', name: 'Estonian', nativeName: 'Eesti', tier: 2, rtl: false },
  { code: 'az', name: 'Azerbaijani', nativeName: 'Azərbaycan', tier: 2, rtl: false },
  { code: 'kk', name: 'Kazakh', nativeName: 'Қазақша', tier: 2, rtl: false },
  { code: 'uz', name: 'Uzbek', nativeName: "O'zbekcha", tier: 2, rtl: false },
  { code: 'ka', name: 'Georgian', nativeName: 'ქართული', tier: 2, rtl: false },
  { code: 'hy', name: 'Armenian', nativeName: 'Հայերեն', tier: 2, rtl: false },
  { code: 'zh-TW', name: 'Chinese (Traditional)', nativeName: '繁體中文', tier: 2, rtl: false },
  { code: 'pt-PT', name: 'Portuguese (Portugal)', nativeName: 'Português (PT)', tier: 2, rtl: false },
  { code: 'ca', name: 'Catalan', nativeName: 'Català', tier: 2, rtl: false },
  { code: 'eu', name: 'Basque', nativeName: 'Euskara', tier: 2, rtl: false },
  { code: 'gl', name: 'Galician', nativeName: 'Galego', tier: 2, rtl: false },
  { code: 'is', name: 'Icelandic', nativeName: 'Íslenska', tier: 2, rtl: false },
  { code: 'ga', name: 'Irish', nativeName: 'Gaeilge', tier: 2, rtl: false },
  { code: 'cy', name: 'Welsh', nativeName: 'Cymraeg', tier: 2, rtl: false },
  { code: 'mt', name: 'Maltese', nativeName: 'Malti', tier: 2, rtl: false },
  { code: 'sq', name: 'Albanian', nativeName: 'Shqip', tier: 2, rtl: false },
  { code: 'mk', name: 'Macedonian', nativeName: 'Македонски', tier: 2, rtl: false },
  { code: 'bs', name: 'Bosnian', nativeName: 'Bosanski', tier: 2, rtl: false },
  { code: 'be', name: 'Belarusian', nativeName: 'Беларуская', tier: 2, rtl: false },
  { code: 'mn', name: 'Mongolian', nativeName: 'Монгол', tier: 2, rtl: false },
  { code: 'ne', name: 'Nepali', nativeName: 'नेपाली', tier: 2, rtl: false },
  { code: 'si', name: 'Sinhala', nativeName: 'සිංහල', tier: 2, rtl: false },
  { code: 'ta', name: 'Tamil', nativeName: 'தமிழ்', tier: 2, rtl: false },
  { code: 'te', name: 'Telugu', nativeName: 'తెలుగు', tier: 2, rtl: false },
  { code: 'kn', name: 'Kannada', nativeName: 'ಕನ್ನಡ', tier: 2, rtl: false },
  { code: 'ml', name: 'Malayalam', nativeName: 'മലയാളം', tier: 2, rtl: false },
  { code: 'mr', name: 'Marathi', nativeName: 'मराठी', tier: 2, rtl: false },
  { code: 'gu', name: 'Gujarati', nativeName: 'ગુજરાતી', tier: 2, rtl: false },
  { code: 'pa', name: 'Punjabi', nativeName: 'ਪੰਜਾਬੀ', tier: 2, rtl: false },
  { code: 'or', name: 'Odia', nativeName: 'ଓଡ଼ିଆ', tier: 2, rtl: false },
  { code: 'as', name: 'Assamese', nativeName: 'অসমীয়া', tier: 2, rtl: false },
  { code: 'my', name: 'Burmese', nativeName: 'မြန်မာ', tier: 2, rtl: false },
  { code: 'km', name: 'Khmer', nativeName: 'ខ្មែរ', tier: 2, rtl: false },
  { code: 'lo', name: 'Lao', nativeName: 'ລາວ', tier: 2, rtl: false },
  { code: 'tl', name: 'Filipino', nativeName: 'Filipino', tier: 2, rtl: false },
  { code: 'sw', name: 'Swahili', nativeName: 'Kiswahili', tier: 2, rtl: false },
  { code: 'af', name: 'Afrikaans', nativeName: 'Afrikaans', tier: 2, rtl: false },
  { code: 'am', name: 'Amharic', nativeName: 'አማርኛ', tier: 2, rtl: false },
  { code: 'ha', name: 'Hausa', nativeName: 'Hausa', tier: 2, rtl: false },
  { code: 'yo', name: 'Yoruba', nativeName: 'Yorùbá', tier: 2, rtl: false },
  { code: 'ig', name: 'Igbo', nativeName: 'Igbo', tier: 2, rtl: false },
  { code: 'zu', name: 'Zulu', nativeName: 'isiZulu', tier: 2, rtl: false },
  { code: 'xh', name: 'Xhosa', nativeName: 'isiXhosa', tier: 2, rtl: false },
  { code: 'so', name: 'Somali', nativeName: 'Soomaali', tier: 2, rtl: false },
  { code: 'mg', name: 'Malagasy', nativeName: 'Malagasy', tier: 2, rtl: false },
  { code: 'rw', name: 'Kinyarwanda', nativeName: 'Kinyarwanda', tier: 2, rtl: false },
  { code: 'ps', name: 'Pashto', nativeName: 'پښتو', tier: 2, rtl: true },
  { code: 'ku', name: 'Kurdish', nativeName: 'کوردی', tier: 2, rtl: true },
  { code: 'sd', name: 'Sindhi', nativeName: 'سنڌي', tier: 2, rtl: true },
  { code: 'tg', name: 'Tajik', nativeName: 'Тоҷикӣ', tier: 2, rtl: false },
  { code: 'ky', name: 'Kyrgyz', nativeName: 'Кыргызча', tier: 2, rtl: false },
  { code: 'tk', name: 'Turkmen', nativeName: 'Türkmençe', tier: 2, rtl: false },
  { code: 'tt', name: 'Tatar', nativeName: 'Татарча', tier: 2, rtl: false },
  { code: 'ug', name: 'Uyghur', nativeName: 'ئۇيغۇرچە', tier: 2, rtl: true },
  { code: 'yi', name: 'Yiddish', nativeName: 'ייִדיש', tier: 2, rtl: true },
  { code: 'lb', name: 'Luxembourgish', nativeName: 'Lëtzebuergesch', tier: 2, rtl: false },
  { code: 'fy', name: 'Frisian', nativeName: 'Frysk', tier: 2, rtl: false },
  { code: 'gd', name: 'Scottish Gaelic', nativeName: 'Gàidhlig', tier: 2, rtl: false },
  { code: 'co', name: 'Corsican', nativeName: 'Corsu', tier: 2, rtl: false },
  { code: 'eo', name: 'Esperanto', nativeName: 'Esperanto', tier: 2, rtl: false },
  { code: 'la', name: 'Latin', nativeName: 'Latina', tier: 2, rtl: false },
  { code: 'jw', name: 'Javanese', nativeName: 'Basa Jawa', tier: 2, rtl: false },
  { code: 'su', name: 'Sundanese', nativeName: 'Basa Sunda', tier: 2, rtl: false },
  { code: 'ceb', name: 'Cebuano', nativeName: 'Cebuano', tier: 2, rtl: false },
  { code: 'ht', name: 'Haitian Creole', nativeName: 'Kreyòl Ayisyen', tier: 2, rtl: false },
  { code: 'mi', name: 'Maori', nativeName: 'Te Reo Māori', tier: 2, rtl: false },
  { code: 'sm', name: 'Samoan', nativeName: 'Gagana Sāmoa', tier: 2, rtl: false },
  { code: 'haw', name: 'Hawaiian', nativeName: 'ʻŌlelo Hawaiʻi', tier: 2, rtl: false },
  { code: 'ny', name: 'Chichewa', nativeName: 'Chichewa', tier: 2, rtl: false },
  { code: 'sn', name: 'Shona', nativeName: 'chiShona', tier: 2, rtl: false },
  { code: 'st', name: 'Sesotho', nativeName: 'Sesotho', tier: 2, rtl: false },
];

const BY_LOWER = new Map(WORLD_LANGUAGES.map((l) => [l.code.toLowerCase(), l]));

export function normalizeLangCode(raw) {
  if (!raw || typeof raw !== 'string') return 'en';
  const cleaned = raw.trim().replace('_', '-');
  if (BY_LOWER.has(cleaned.toLowerCase())) {
    return BY_LOWER.get(cleaned.toLowerCase()).code;
  }
  const base = cleaned.split('-')[0].toLowerCase();
  if (base === 'zh') return cleaned.toLowerCase().includes('tw') || cleaned.toLowerCase().includes('hk') ? 'zh-TW' : 'zh-CN';
  if (base === 'pt') return cleaned.toLowerCase().includes('pt') && cleaned.includes('-') ? 'pt-PT' : 'pt-BR';
  if (BY_LOWER.has(base)) return BY_LOWER.get(base).code;
  return 'en';
}

export function isKnownLangSegment(seg) {
  if (!seg || typeof seg !== 'string') return false;
  return BY_LOWER.has(seg.toLowerCase());
}

export function getLangMeta(code) {
  const norm = normalizeLangCode(code);
  return BY_LOWER.get(norm.toLowerCase()) || WORLD_LANGUAGES[0];
}

export function isRtlLang(code) {
  const norm = normalizeLangCode(code);
  return RTL_LANGS.has(norm.split('-')[0].toLowerCase());
}
