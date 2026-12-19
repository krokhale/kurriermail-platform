import l1 from "./locales/de.json" with { type: "json" };
import l0 from "./locales/en.json" with { type: "json" };
import l2 from "./locales/es.json" with { type: "json" };
import l3 from "./locales/fr.json" with { type: "json" };
import l4 from "./locales/it.json" with { type: "json" };
import ko from "./locales/ko.json" with { type: "json" };
import l5 from "./locales/ms.json" with { type: "json" };
import l6 from "./locales/nl.json" with { type: "json" };
import l7 from "./locales/pl.json" with { type: "json" };
import l8 from "./locales/pt-BR.json" with { type: "json" };
import l9 from "./locales/pt-PT.json" with { type: "json" };
import ru from "./locales/ru.json" with { type: "json" };
import l10 from "./locales/th.json" with { type: "json" };
export type Messages = typeof l0;
export const catalogs = {
  en: l0,
  ko,
  ru,
  de: l1,
  es: l2,
  fr: l3,
  it: l4,
  ms: l5,
  nl: l6,
  pl: l7,
  "pt-BR": l8,
  "pt-PT": l9,
  th: l10,
} satisfies Record<SharedLocale, Messages>;
export type Locale = keyof typeof catalogs;
export { LOCALE_LABELS as languageNames } from "@kurrier/ui/locales";

import { isLocale, type Locale as SharedLocale } from "@kurrier/ui/locales";
export function locale(value: unknown): Locale | undefined {
  return isLocale(value) && Object.hasOwn(catalogs, value) ? value : undefined;
}
export function browserLocale(value: string | undefined, fallback: Locale = "en"): Locale {
  for (const item of (value ?? "").split(",")) {
    const tag = item.split(";")[0]?.trim();
    const match = locale(tag) ?? locale(tag?.split("-")[0]);
    if (match) return match;
  }
  return fallback;
}
export function message(lang: Locale, key: keyof Messages, values: Record<string, string> = {}) {
  return catalogs[lang][key].replace(/\{(\w+)\}/g, (_, name: string) => values[name] ?? "");
}
