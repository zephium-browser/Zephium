import { getLocale } from "$shared/i18n/runtime";

/** Use the interface language, keeping regional conventions such as en-GB's day first. */
export function formatLocale(): string {
  const language = getLocale();
  const region = globalThis.navigator?.language;
  return region?.toLowerCase().startsWith(`${language.toLowerCase()}-`) ? region : language;
}

/** Reuse the formatter across rows until the interface language or region changes. */
function localized<T>(make: (locale: string) => (value: T) => string) {
  let cached: { locale: string; format: (value: T) => string } | undefined;
  return (value: T) => {
    const locale = formatLocale();
    if (cached?.locale !== locale) cached = { locale, format: make(locale) };
    return cached.format(value);
  };
}

export const dateFormatter = (options: Intl.DateTimeFormatOptions) =>
  localized<Date | number>((locale) => new Intl.DateTimeFormat(locale, options).format);

export const numberFormatter = (options: Intl.NumberFormatOptions) =>
  localized<number>((locale) => new Intl.NumberFormat(locale, options).format);
