import { expect, test } from "vitest";
import { siteOf } from "../sites.svelte";

test("a typed site is keyed as Rust keys it, so a hosted tenant stays its own site", () => {
  // The public suffix list keeps private suffixes: example.github.io is a site
  // of its own, never github.io, or Always would be saved where Work never looks.
  expect(siteOf("https://docs.example.github.io/guide")).toBe("example.github.io");
  expect(siteOf("example.vercel.app")).toBe("example.vercel.app");
  expect(siteOf("shop.example.co.uk")).toBe("example.co.uk");
  expect(siteOf("https://app.slack.com/client")).toBe("slack.com");
});

test("a bare host or loopback address is a site as Rust keys it", () => {
  expect(siteOf("localhost:3000")).toBe("localhost");
  expect(siteOf("127.0.0.1:8080")).toBe("127.0.0.1");
});

test("an address that names no bare host is not a site", () => {
  for (const value of [
    "",
    "   ",
    "https://",
    "-example.com",
    "example-.com",
    "[::1]:3000",
    "exa mple.com",
  ])
    expect(siteOf(value), value).toBeNull();
});
