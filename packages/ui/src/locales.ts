export const MAIL_LOCALES = [
  "en",
  "pt-BR",
  "ko",
  "pl",
  "ru",
  "de",
  "es",
  "fr",
  "it",
  "nl",
  "pt-PT",
  "th",
  "ms",
] as const;
export type Locale = (typeof MAIL_LOCALES)[number];
export const LOCALES = MAIL_LOCALES;
export const LOCALE_LABELS = {
  en: "English",
  ko: "한국어",
  "pt-BR": "Português (Brasil)",
  pl: "Polski",
  ru: "Русский",
  de: "Deutsch",
  es: "Español",
  fr: "Français",
  it: "Italiano",
  nl: "Nederlands",
  "pt-PT": "Português (Portugal)",
  th: "ไทย",
  ms: "Bahasa Melayu",
} satisfies Record<Locale, string>;
export function isLocale(value: unknown): value is Locale {
  return typeof value === "string" && (MAIL_LOCALES as readonly string[]).includes(value);
}
