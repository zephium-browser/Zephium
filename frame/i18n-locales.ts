import { readFileSync } from "node:fs";
import { basename, resolve } from "node:path";
import { fileURLToPath } from "node:url";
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
export function i18nLocales() {
  const english = fileURLToPath(new URL("./messages/en.json", import.meta.url));
  const messageKey = (id: string) =>
    /[\\/]src[\\/]shared[\\/]i18n[\\/]messages[\\/](\w+)\.js$/u.exec(id)?.[1];
  let index: Map<string, number> | null = null;
  function positions() {
    if (!index) {
      const keys = Object.keys(JSON.parse(readFileSync(english, "utf8")));
      index = new Map(keys.map((name, at) => [name, at]));
    }
    return index;
  }
  return {
    name: "zephium-i18n-locales",
    enforce: "pre",
    configureVitest(context) {
      // The generated JS can stay byte-identical while a different catalog order moves its index.
      const cacheKey = ({ id }: { id: string }) => {
        const key = messageKey(id);
        if (key !== undefined) return `zephium-message:${positions().get(key)}`;
      };
      if (
        "defineCacheKeyGenerator" in context &&
        typeof context.defineCacheKeyGenerator === "function"
      )
        context.defineCacheKeyGenerator(cacheKey);
      else context.experimental_defineCacheKeyGenerator(cacheKey);
    },
    buildStart() {
      index = null;
    },
    watchChange(id) {
      if (resolve(id) === english) index = null;
    },
    resolveId(source) {
      if (!source.endsWith(".json?dictionary")) return null;
      return `\0dictionary:${basename(source.slice(0, -".json?dictionary".length))}`;
    },
    load(id) {
      if (!id.startsWith("\0dictionary:")) return null;
      const locale = id.slice("\0dictionary:".length);
      const file = fileURLToPath(new URL(`./messages/${locale}.json`, import.meta.url));
      this.addWatchFile(file);
      this.addWatchFile(english);
      const strings: Record<string, string> = JSON.parse(readFileSync(file, "utf8"));
      return `export default ${JSON.stringify(Array.from(positions().keys(), (key) => strings[key] ?? null))};`;
    },
    transform(code, id) {
      const key = messageKey(id);
      if (key === undefined) return null;
      this.addWatchFile(english);
      const at = positions().get(key);
      if (at === undefined) return null;
      return { code: localizeMessage(code, key, at), map: null };
    },
  } satisfies Plugin;
}
