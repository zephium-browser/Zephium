import { expect, it } from "vitest";
import { customShortcut, shortcutKeywords } from "../lib/search-shortcuts";

it("validates custom shortcuts and derives their home and icon domain", () => {
  const entry = customShortcut(
    "Example",
    "ex",
    "https://example.com/search?q={query}",
    [],
    "custom:example",
  );
  expect(entry).toMatchObject({
    keywords: ["ex"],
    home_url: "https://example.com/",
    domain: "example.com",
    suggestions: null,
  });
  expect(
    customShortcut("Example", "ex", "https://example.com/?q=%23{query}", [], "custom:example"),
  ).not.toBeNull();
  expect(shortcutKeywords("EX", "custom:other", [entry!])).toBeNull();
  expect(shortcutKeywords("EX ex", "custom:example", [entry!])).toBeNull();
  expect(shortcutKeywords("new alias", "custom:example", [entry!])).toEqual(["new", "alias"]);
});

it("allows only core's ASCII keywords, including when a Unicode letter folds to ASCII", () => {
  expect(shortcutKeywords("Az-0_9", "custom:example", [])).toEqual(["Az-0_9"]);
  for (const keyword of ["\u212A", "te\u017Ft", "alias \u212A"]) {
    expect(shortcutKeywords(keyword, "custom:example", [])).toBeNull();
  }
});

it.each([
  "https://example.com/?q={query}#",
  "http://example.com/?q={query}",
  "https://{query}.example.com/",
  "https://user:secret@example.com/?q={query}",
  "https://example.com/",
  "https://example.com/?q={query}&q={query}",
])("refuses %s", (url) => {
  expect(customShortcut("Example", "ex", url, [], "custom:example")).toBeNull();
});

it.each([
  {
    why: "a name past core's 80-byte bound (41 code units, 123 bytes)",
    name: "界".repeat(41),
    url: "https://example.com/?q={query}",
  },
  {
    why: "a template past core's 2048-byte bound (1050 code units, 2070 bytes)",
    name: "Example",
    url: `https://example.com/${"é".repeat(1020)}?q={query}`,
  },
  {
    why: "a template that is not one line",
    name: "Example",
    url: "https://example.com/?q={query}\n",
  },
  {
    why: "a template on an internal host",
    name: "Example",
    url: "https://tauri.localhost./?q={query}",
  },
])("refuses $why, as core does", ({ name, url }) => {
  expect(customShortcut(name, "ex", url, [], "custom:example")).toBeNull();
});

it("admits a name of exactly core's byte bound and one byte more is refused", () => {
  const url = "https://example.com/?q={query}";
  // The stored name is trimmed, and core bounds what is stored.
  expect(customShortcut(`  ${"a".repeat(80)}  `, "ex", url, [], "custom:example")).not.toBeNull();
  expect(customShortcut("a".repeat(81), "ex", url, [], "custom:example")).toBeNull();
});
