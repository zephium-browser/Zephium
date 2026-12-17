import { getLocale } from "$shared/i18n/runtime";

/** Use the interface language, keeping regional conventions such as en-GB's day first. */
export function formatLocale(): string {
  const language = getLocale();
  const region = globalThis.navigator?.language;
  return region?.toLowerCase().startsWith(`${language.toLowerCase()}-`) ? region : language;
}
