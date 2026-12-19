import type { SearchShortcut } from "$shared/ipc/bindings";

/** UTF-8 length, as core bounds stored text (`str::len` counts bytes). */
const bytes = (value: string) => new TextEncoder().encode(value).length;
/** Internal hosts `zephium_core::navigation::is_allowed` refuses in any spelling. */
const RESERVED_HOSTS = [
  "asset.localhost",
  "ipc.localhost",
  "tauri.localhost",
  "zephium-onboarding.localhost",
];
const reservedHost = (hostname: string) => {
  const host = hostname.replace(/\.+$/u, "").toLowerCase();
  return RESERVED_HOSTS.includes(host);
};

export function shortcutKeywords(value: string, id: string, entries: readonly SearchShortcut[]) {
  const keywords = value.trim().split(/\s+/u);
  const used = new Set(
    entries
      .filter((entry) => entry.id !== id)
      .flatMap((entry) => entry.keywords.map((key) => key.toLowerCase())),
  );
  // ASCII only, as core stores it. A case-insensitive class would also admit
  // characters that merely case-fold to one (U+017F for s, U+212A for k),
  // which `valid_keyword` refuses by reading bytes, so the UI would accept a
  // keyword the save then drops.
  if (keywords.length > 8 || keywords.some((key) => !/^[A-Za-z0-9_-]{1,32}$/u.test(key)))
    return null;
  for (const key of keywords) {
    if (used.has(key.toLowerCase())) return null;
    used.add(key.toLowerCase());
  }
  return keywords;
}

export function customShortcut(
  name: string,
  keyword: string,
  template: string,
  entries: readonly SearchShortcut[],
  id: string,
): SearchShortcut | null {
  const named = name.trim();
  const keywords = shortcutKeywords(keyword, id, entries);
  if (
    !named ||
    bytes(named) > 80 ||
    Array.from(named).some((character) => {
      const code = character.charCodeAt(0);
      return code < 32 || (code >= 127 && code <= 159);
    }) ||
    !keywords ||
    bytes(template) > 2048 ||
    /[\r\n]/u.test(template) ||
    template.split("{query}").length !== 2
  )
    return null;
  try {
    const url = new URL(template.replace("{query}", "zephium-query"));
    if (
      url.protocol !== "https:" ||
      url.username ||
      url.password ||
      reservedHost(url.hostname) ||
      url.hash ||
      url.hostname.includes("zephium-query") ||
      !(url.pathname.includes("zephium-query") || url.search.includes("zephium-query"))
    )
      return null;
    return {
      id,
      name: named,
      keywords,
      search_url: template,
      home_url: `${url.origin}/`,
      domain: url.hostname,
      enabled: true,
      suggestions: null,
    };
  } catch {
    return null;
  }
}
