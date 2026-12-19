import { afterEach, describe, expect, it, vi } from "vitest";

afterEach(() => {
  vi.unstubAllGlobals();
  vi.resetModules();
});

async function load(languages: string[]) {
  const root = { lang: "" };
  vi.stubGlobal("navigator", { languages, language: languages[0] });
  vi.stubGlobal("document", { documentElement: root });
  const locale = await import("../locale.svelte");
  const runtime = await import("$shared/i18n/runtime");
  return { locale, runtime, root };
}

describe("interface language", () => {
  it("follows the system to the first translated language, by region or base", async () => {
    const { locale, runtime, root } = await load(["xx-YY", "en-GB"]);
    locale.applyLanguage("system");
    expect(runtime.getLocale()).toBe("en");
    expect(root.lang).toBe("en");
  });

  it.each([
    { tags: ["pt-br", "fr"], expected: "pt-BR" },
    { tags: ["pt-BR-u-nu-latn", "fr"], expected: "pt-BR" },
    { tags: ["zh-cn", "de"], expected: "zh-CN" },
    { tags: ["ZH_hAnT_HK", "it"], expected: "zh-TW" },
    { tags: ["zh-Hans-SG", "en"], expected: "zh-CN" },
    { tags: ["DE-at", "fr"], expected: "de" },
    { tags: ["EN-us", "fr"], expected: "en" },
    { tags: ["enochian", "uk"], expected: "uk" },
    { tags: ["pt-PT", "fr-CA"], expected: "fr" },
    { tags: ["zh-Hantish", "fr"], expected: "fr" },
    { tags: ["es-419", "en"], expected: "es" },
  ])("selects $expected from $tags in system order", async ({ tags, expected }) => {
    const { locale } = await load(tags);
    expect(locale.systemLocale()).toBe(expected);
  });

  it("uses the primary language when the preferred list is empty", async () => {
    const { locale } = await load([]);
    vi.stubGlobal("navigator", { languages: [], language: "fr-CA" });
    expect(locale.systemLocale()).toBe("fr");
  });

  it("loads the dictionary under its shipped name", async () => {
    const { locale, runtime, root } = await load(["pt-br", "fr"]);
    await locale.applyLanguage("system");
    expect(runtime.getLocale()).toBe("pt-BR");
    expect(root.lang).toBe("pt-BR");
  });

  it("falls back to the base language for anything untranslated", async () => {
    const { locale, runtime } = await load(["xx"]);
    locale.applyLanguage("system");
    expect(runtime.getLocale()).toBe(runtime.baseLocale);
    locale.applyLanguage("klingon");
    expect(runtime.getLocale()).toBe(runtime.baseLocale);
    locale.applyLanguage(null);
    expect(runtime.getLocale()).toBe(runtime.baseLocale);
  });

  it("offers only translated languages for the interface, English first, all of them settable", async () => {
    const { locale } = await load(["en"]);
    expect(locale.interfaceLanguages()[0]).toBe("en");
    for (const tag of locale.interfaceLanguages()) expect(locale.languages()).toContain(tag);
  });

  it("shows an untranslated language as English, left to right", async () => {
    const { locale, runtime, root } = await load(["en"]);
    locale.applyLanguage("ar");
    expect(runtime.getLocale()).toBe(runtime.baseLocale);
    expect(root).toMatchObject({ lang: "en", dir: "ltr" });
  });

  it("keeps dynamic labels and the literal search placeholder when switching languages", async () => {
    const { locale } = await load(["fr-CA"]);
    const { webext_access_prompt_title } =
      await import("$shared/i18n/messages/webext_access_prompt_title.js");
    const { search_shortcut_url } = await import("$shared/i18n/messages/search_shortcut_url.js");
    const { tab_selection_count } = await import("$shared/i18n/messages/tab_selection_count.js");

    await locale.applyLanguage("system");
    expect(webext_access_prompt_title({ name: "Lens" })).toMatch(/Lens.*autorisations/u);
    expect(search_shortcut_url({ query: "{query}" })).toBe("URL de recherche avec {query}");
    expect(tab_selection_count({ count: 3 })).toBe("Onglets sélectionnés (3)");

    await locale.applyLanguage("en");
    expect(search_shortcut_url({ query: "{query}" })).toBe("Search URL with {query}");
    expect(tab_selection_count({ count: 3 })).toBe("3 tabs selected");
  });

  it(
    "loads a translated language on demand and shows its messages in place",
    { timeout: 30_000 },
    async () => {
      const { locale, runtime, root } = await load(["fr-CA", "en"]);
      // Exercise both generated signatures without loading the entire catalog.
      const { new_tab } = await import("$shared/i18n/messages/new_tab.js");
      const { close_named_tab } = await import("$shared/i18n/messages/close_named_tab.js");
      expect(locale.interfaceLanguages()).toContain("fr");
      await locale.applyLanguage("system");
      expect(runtime.getLocale()).toBe("fr");
      expect(root.lang).toBe("fr");
      expect(new_tab()).toBe("Nouvel onglet");
      expect(close_named_tab({ title: "Agenda" })).toBe("Fermer Agenda");
      await locale.applyLanguage("en");
      expect(new_tab()).toBe("New tab");
      expect(close_named_tab({ title: "Agenda" })).toBe("Close Agenda");
    },
  );
});
