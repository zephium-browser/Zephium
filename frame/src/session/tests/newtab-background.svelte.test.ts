import { beforeEach, expect, it, vi } from "vitest";
import {
  imageFailed,
  newTabBackground,
  newTabImage,
  retryImage,
} from "../newtab-background.svelte";

const stored = vi.hoisted(() => ({ values: {} as Record<string, string> }));
vi.mock("$domain/preferences", () => ({
  preferences: { value: (key: string) => stored.values[key] ?? "" },
}));
vi.mock("$domain/tabs", () => ({ tabs: { profile: () => ({ id: "profile-a" }) } }));

const DIGEST = "a".repeat(64);

beforeEach(() => {
  stored.values = {};
  retryImage();
});

it.each([
  ["sky", "plain"],
  ["plain", "plain"],
  ["image", "image"],
  ["", "plain"],
  ["sunset", "plain"],
])("reads a stored %j ground as %s", (value, ground) => {
  stored.values["ui.newtab-background"] = value;
  expect(newTabBackground()).toBe(ground);
});

it("shows a picture only when one was chosen and its digest is sound", () => {
  stored.values["ui.newtab-image"] = DIGEST;
  stored.values["ui.newtab-background"] = "sky";
  expect(newTabImage()).toBeNull();
  stored.values["ui.newtab-background"] = "image";
  expect(newTabImage()).toEqual({
    profile: "profile-a",
    digest: DIGEST,
    key: `profile-a/${DIGEST}`,
  });
  stored.values["ui.newtab-image"] = "not-a-digest";
  expect(newTabImage()).toBeNull();
});

it("falls back to the plain page while a picture fails, until asked again", () => {
  stored.values["ui.newtab-background"] = "image";
  stored.values["ui.newtab-image"] = DIGEST;
  imageFailed(`profile-a/${DIGEST}`);
  expect(newTabImage()).toBeNull();
  retryImage();
  expect(newTabImage()?.digest).toBe(DIGEST);
});
