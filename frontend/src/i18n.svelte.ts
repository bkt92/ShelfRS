import { api } from './api';

export interface LocaleOption {
  code: string;
  label: string;
}

export const SUPPORTED_LOCALES: LocaleOption[] = [
  { code: 'en', label: 'English (en)' },
  { code: 'vi', label: 'Tiếng Việt (vi)' },
  { code: 'ar', label: 'العربية (ar)' },
  { code: 'cs', label: 'Čeština (cs)' },
  { code: 'de', label: 'Deutsch (de)' },
  { code: 'el', label: 'Ελληνικά (el)' },
  { code: 'es', label: 'Español (es)' },
  { code: 'fi', label: 'Suomi (fi)' },
  { code: 'fr', label: 'Français (fr)' },
  { code: 'gl', label: 'Galego (gl)' },
  { code: 'hu', label: 'Magyar (hu)' },
  { code: 'id', label: 'Bahasa Indonesia (id)' },
  { code: 'it', label: 'Italiano (it)' },
  { code: 'ja', label: '日本語 (ja)' },
  { code: 'km', label: 'ភាសាខ្មែរ (km)' },
  { code: 'ko', label: '한국어 (ko)' },
  { code: 'nl', label: 'Nederlands (nl)' },
  { code: 'no', label: 'Norsk (no)' },
  { code: 'pl', label: 'Polski (pl)' },
  { code: 'pt', label: 'Português (pt)' },
  { code: 'pt_BR', label: 'Português (BR)' },
  { code: 'ru', label: 'Русский (ru)' },
  { code: 'sk', label: 'Slovenčina (sk)' },
  { code: 'sl', label: 'Slovenščina (sl)' },
  { code: 'sv', label: 'Svenska (sv)' },
  { code: 'tr', label: 'Türkçe (tr)' },
  { code: 'uk', label: 'Українська (uk)' },
  { code: 'zh_Hans_CN', label: '简体中文 (zh_Hans_CN)' },
  { code: 'zh_Hant_TW', label: '繁體中文 (zh_Hant_TW)' },
];

const RTL_LOCALES = new Set(['ar', 'he', 'fa', 'ur']);

export function normalizeLocale(loc?: string): string {
  const clean = (loc || '').trim().replace(/-/g, '_');
  if (!clean) return 'en';
  const lower = clean.toLowerCase();
  if (lower === 'en' || lower.startsWith('en_')) return 'en';
  if (['zh', 'zh_cn', 'zh_sg', 'zh_hans', 'zh_hans_cn', 'zh_hans_sg'].includes(lower)) return 'zh_Hans_CN';
  if (['zh_tw', 'zh_hk', 'zh_mo', 'zh_hant', 'zh_hant_tw', 'zh_hant_hk'].includes(lower)) return 'zh_Hant_TW';
  if (lower === 'pt_br') return 'pt_BR';
  if (lower === 'pt' || lower === 'pt_pt') return 'pt';
  if (['nb', 'nn', 'nb_no', 'nn_no', 'no_no'].includes(lower)) return 'no';
  if (SUPPORTED_LOCALES.some((l) => l.code === clean)) return clean;
  const base = lower.split('_')[0];
  const baseMatch = SUPPORTED_LOCALES.find((l) => l.code.toLowerCase() === base);
  return baseMatch ? baseMatch.code : clean;
}

export function isRtlLocale(loc?: string): boolean {
  const base = normalizeLocale(loc).toLowerCase().split('_')[0];
  return RTL_LOCALES.has(base);
}

// Lazy-loaded supplemental SPA dictionaries (one small chunk per locale).
const EXTRA_LOADERS = import.meta.glob<{ default: Record<string, string> }>('./locales/*.json');

export const i18nState = $state<{
  locale: string;
  entries: Record<string, string>;
  lower: Record<string, string>;
  extra: Record<string, string>;
  extraLower: Record<string, string>;
}>({
  locale: 'en',
  entries: {},
  lower: {},
  extra: {},
  extraLower: {},
});

function applyDocumentLocale(code: string) {
  if (typeof document === 'undefined') return;
  document.documentElement.lang = code.replace(/_/g, '-');
  document.documentElement.dir = isRtlLocale(code) ? 'rtl' : 'ltr';
}

async function loadExtraDict(code: string): Promise<Record<string, string>> {
  const path = `./locales/${code}.json`;
  const loader = EXTRA_LOADERS[path];
  if (!loader) return {};
  try {
    const mod = await loader();
    return mod.default || {};
  } catch {
    return {};
  }
}

let loadSeq = 0;

export async function loadLocale(loc?: string) {
  const seq = ++loadSeq;
  const code = normalizeLocale(loc);
  if (code === 'en') {
    if (seq !== loadSeq) return;
    i18nState.locale = 'en';
    i18nState.entries = {};
    i18nState.lower = {};
    i18nState.extra = {};
    i18nState.extraLower = {};
    applyDocumentLocale('en');
    return;
  }
  const [map, extra] = await Promise.all([
    api.i18n(code).catch(() => ({} as Record<string, string>)),
    loadExtraDict(code),
  ]);
  if (seq !== loadSeq) return;

  const lower: Record<string, string> = {};
  for (const [k, v] of Object.entries(map)) {
    if (v && !(k.toLowerCase() in lower)) lower[k.toLowerCase()] = v;
  }
  const extraLower: Record<string, string> = {};
  for (const [k, v] of Object.entries(extra)) {
    if (v && !(k.toLowerCase() in extraLower)) extraLower[k.toLowerCase()] = v;
  }

  i18nState.locale = code;
  i18nState.entries = map;
  i18nState.lower = lower;
  i18nState.extra = extra;
  i18nState.extraLower = extraLower;
  applyDocumentLocale(code);
}

export function tr(key: string): string {
  if (i18nState.locale === 'en') return key;
  const extra = i18nState.extra[key];
  const direct = i18nState.entries[key];
  // Prefer supplemental SPA dict when .po is missing OR contains an untranslated English stub.
  if (extra && (!direct || direct === key)) return extra;
  if (direct && direct !== key) return direct;
  const kl = key.toLowerCase();
  const extraCi = i18nState.extraLower[kl];
  const ci = i18nState.lower[kl];
  if (extraCi && (!ci || ci.toLowerCase() === kl)) return extraCi;
  if (ci) return ci;
  if (extra) return extra;
  if (extraCi) return extraCi;
  if (direct) return direct;
  return key;
}
