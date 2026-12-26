import { beforeEach, expect, test, vi } from "vitest";
import { ask, dismiss, pending } from "../clear-request.svelte";

const owner = vi.hoisted(() => ({ profile: vi.fn() }));
vi.mock("$domain/tabs", () => ({ tabs: owner }));

beforeEach(() => {
  dismiss();
  owner.profile.mockReturnValue({ id: "profile" });
});

test("an address that is not a web page has no site data to clear", () => {
  for (const url of ["about:blank", "file:///tmp/a.html", "zephium://settings", "nonsense", ""]) {
    expect(ask(url)).toBe(false);
  }
  expect(ask(null)).toBe(false);
  expect(pending()).toBeNull();
});

test("a web page without a current profile cannot open a confirmation", () => {
  owner.profile.mockReturnValueOnce(null);
  expect(ask("https://www.example.com/")).toBe(false);
  expect(pending()).toBeNull();
});

test("asking to clear a page's data opens one confirmation for its host until dismissed", () => {
  expect(ask("https://www.example.com/path?x=1")).toBe(true);
  expect(pending()).toEqual({
    origin: "https://www.example.com",
    host: "www.example.com",
    profile: "profile",
  });
  expect(ask("http://localhost:3000/")).toBe(true);
  expect(pending()?.host).toBe("localhost");
  dismiss();
  expect(pending()).toBeNull();
});
