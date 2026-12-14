import { readFileSync } from "node:fs";
import { basename } from "node:path";
import type { Plugin } from "vite";

// Paraglide 2 calls an English helper. Version 3 inlines the same fallback
// and renames the first parameter for messages with placeholders. Keep the
// locale read before the return so a language change still redraws the UI.
export function localizeMessage(code: string, key: string, at: number): string {
  const start = code.indexOf(`export const ${key} = `);
  const message = start < 0 ? "" : code.slice(start);
  const input = /\(\((\w+)(?: = \{\})?, options\b/u.exec(message)?.[1];
  const result = /^[ \t]*return /mu.exec(message);
  if (!input || !result) throw new Error(`Unrecognized Paraglide output for ${key}`);

  const fallback = start + result.index + result[0].length;
  return (
    `import { translated } from "$shared/lib/translations";\n` +
    code.slice(0, fallback) +
    `translated(${at}, ${input}) ?? ` +
    code.slice(fallback)
  );
}

/**
 * Paraglide compiles English only, so no screen carries every language. Each
 * message is rewritten to read the loaded translation first, by its index in
 * `messages/en.json`; a language's dictionary is a lazy chunk of strings in
 * that order (see `$shared/lib/locale.svelte`).
 */
export function i18nLocales(): Plugin {
  const keys = (): string[] =>
    Object.keys(JSON.parse(readFileSync(new URL("./messages/en.json", import.meta.url), "utf8")));
  let index: Map<string, number> | null = null;
  const indexOf = (key: string) => {
    index ??= new Map(keys().map((name, at) => [name, at]));
    return index.get(key);
  };
  return {
    name: "zephium-i18n-locales",
    enforce: "pre",
    buildStart() {
      index = null;
    },
    resolveId(source) {
      if (!source.endsWith(".json?dictionary")) return null;
      return `\0dictionary:${basename(source.slice(0, -".json?dictionary".length))}`;
    },
    load(id) {
      if (!id.startsWith("\0dictionary:")) return null;
      const locale = id.slice("\0dictionary:".length);
      const file = new URL(`./messages/${locale}.json`, import.meta.url);
      this.addWatchFile(file.pathname);
      const strings: Record<string, string> = JSON.parse(readFileSync(file, "utf8"));
      return `export default ${JSON.stringify(keys().map((key) => strings[key] ?? null))};`;
    },
    transform(code, id) {
      const key = /[\\/]src[\\/]shared[\\/]i18n[\\/]messages[\\/](\w+)\.js$/u.exec(id)?.[1];
      const at = key === undefined ? undefined : indexOf(key);
      if (key === undefined || at === undefined) return null;
      return { code: localizeMessage(code, key, at), map: null };
    },
  };
}
