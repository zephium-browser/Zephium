import { expect, test } from "vitest";
import { parseLinkAddress } from "../link-address";

test("a bare host becomes https, and a scheme keeps its spelling", () => {
  expect(parseLinkAddress("example.com:8443/path")?.href).toBe("https://example.com:8443/path");
  expect(parseLinkAddress("docs.example.test/hello")?.href).toBe("https://docs.example.test/hello");
  expect(parseLinkAddress("mailto:reader@example.com")?.href).toBe("mailto:reader@example.com");
  expect(parseLinkAddress("my.app://open/thing")?.href).toBe("my.app://open/thing");
});

test("a host whose port is not a port is refused instead of naming a scheme", () => {
  for (const invalid of [
    "example.com:",
    "example.com:/path",
    "localhost:?query",
    "example.com:abc",
    "example.com:8080x",
    "localhost:http",
    "example.com:90000",
  ])
    expect(parseLinkAddress(invalid)).toBeNull();
});
