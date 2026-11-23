import { expect, it } from "vitest";
import { Front } from "../lib/front.svelte";

it("opens just the newest search, or the one the person chooses", () => {
  const front = new Front();
  front.follow("new", new Set(["new", "old"]));
  expect(front.open).toEqual(["new"]);
  front.choose("old");
  expect(front.open).toEqual(["old"]);
  expect(front.lead).toBe("old");
});

it("folds the newest search when native asks to show an earlier search", () => {
  const front = new Front();
  front.follow("new", new Set(["new", "old"]));
  front.show("old");
  expect(front.open).toEqual(["old"]);
  expect(front.lead).toBe("old");
});

it("folds the manually opened search when native asks to show the newest", () => {
  const front = new Front();
  front.follow("new", new Set(["new", "old"]));
  front.choose("old");
  front.show("new");
  expect(front.open).toEqual(["new"]);
  expect(front.lead).toBe("new");
});

it("keeps a single open search when a newer one arrives after a manual choice", () => {
  const front = new Front();
  front.follow("new", new Set(["new", "old"]));
  front.choose("old");
  front.follow("newer", new Set(["newer", "new", "old"]));
  expect(front.open).toEqual([front.lead]);
});
