import "server-only";
import { hasLocale, type Locale } from "@kurrier/i18n";
import { notFound } from "next/navigation";
import { lang } from "next/root-params";

const dictionaries = { en: () => import("./messages/en.json").then((module) => module.default) };
export type Dictionary = Awaited<ReturnType<typeof dictionaries.en>>;
export async function dictionaryFor(locale: Locale): Promise<Dictionary> {
  return dictionaries[locale]();
}
export async function getDictionary(): Promise<Dictionary> {
  const locale = await lang();
  if (!hasLocale(locale)) notFound();
  return dictionaryFor(locale);
}
