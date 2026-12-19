import { basename } from "node:path";
import { expect, test, vi } from "vitest";
import { i18nLocales, localizeMessage } from "./i18n-locales";

const files = vi.hoisted(() => new Map<string, string>());
vi.mock("node:fs", () => ({ readFileSync: (file: string) => files.get(basename(file)) }));

test("the dictionary wraps the exported return, leaving the English helper alone", () => {
  const helper = 'const en_label = () => {\n  return "Label"\n};';
  const code = [
    helper,
    "export const label = ((inputs = {}, options = {}) => {",
    "  getLocale()",
    "  return en_label(inputs)",
    "});",
  ].join("\n");
  const result = localizeMessage(code, "label", 0);
  expect(result).toContain(helper);
  expect(result).toContain("getLocale()\n  return translated(0, inputs) ?? en_label(inputs)");
});

test("inlined English uses the message's own input parameter", () => {
  const code = [
    "export const close = /** @type {((inputs: Inputs) => string)} */ ((i, options = {}) => {",
    "  getLocale()",
    '  return /** @type {LocalizedString} */ ("Close " + i?.title)',
    "});",
  ].join("\r\n");
  expect(localizeMessage(code, "close", 12)).toContain(
    'return translated(12, i) ?? /** @type {LocalizedString} */ ("Close " + i?.title)',
  );
});

test("an unknown compiler output cannot silently ship English for every language", () => {
  expect(() => localizeMessage('export const label = () => "Label"', "label", 2)).toThrow(/label/u);
});

test("inserting an English key moves the cached lookup and every dictionary together", () => {
  files.set("en.json", '{"sun":"Sun","moon":"Moon"}');
  files.set("fr.json", '{"moon":"Lune","sun":"Soleil"}');
  const plugin = i18nLocales();
  const watched: string[] = [];
  const context = {
    addWatchFile(file: string) {
      watched.push(file);
    },
  } as ThisParameterType<typeof plugin.transform>;
  let cacheKey!: (id: string) => unknown;
  plugin.configureVitest({
    experimental_defineCacheKeyGenerator(key) {
      cacheKey = (id) => key({ id } as Parameters<typeof key>[0]);
    },
  } as Parameters<typeof plugin.configureVitest>[0]);

  const id = "/src/shared/i18n/messages/moon.js";
  const code = 'export const moon = ((inputs = {}, options = {}) => {\n  return "Moon"\n});';
  const cache = cacheKey(id);
  expect(cache).toEqual(expect.any(String));
  expect(plugin.transform.call(context, code, id)?.code).toContain("translated(1, inputs)");
  const [english] = watched.splice(0);
  expect(plugin.load.call(context, "\0dictionary:fr")).toBe('export default ["Soleil","Lune"];');
  expect(watched).toContain(english);
  expect(watched.map((file) => basename(file))).toContain("fr.json");

  files.set("en.json", '{"sun":"Sun","earth":"Earth","moon":"Moon"}');
  plugin.watchChange.call(context, english!.replaceAll("\\", "/"));
  expect(cacheKey(id)).not.toBe(cache);
  expect(cacheKey("/other/moon.js")).toBeUndefined();
  expect(plugin.transform.call(context, code, id)?.code).toContain("translated(2, inputs)");
  expect(plugin.load.call(context, "\0dictionary:fr")).toBe(
    'export default ["Soleil",null,"Lune"];',
  );
});
