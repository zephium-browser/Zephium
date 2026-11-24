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
  expect(front.open).toEqual(["newer"]);
});

it("keeps the automatic search at day rollover until it is no longer held", () => {
  const front = new Front();
  const held = new Set(["yesterday", "older"]);
  front.follow("yesterday", held);

  expect(front.follow(null, held)).toBe(false);
  expect(front.auto).toBe("yesterday");
  expect(front.open).toEqual(["yesterday"]);

  expect(front.follow(null, new Set(["older"]))).toBe(false);
  expect(front.auto).toBeNull();
  expect(front.open).toEqual([]);
});

it("replaces the held automatic search and a manual choice when the first new search arrives", () => {
  const front = new Front();
  const held = new Set(["yesterday", "older"]);
  front.follow("yesterday", held);
  front.follow(null, held);
  front.choose("older");

  expect(front.follow("today", new Set(["today", ...held]))).toBe(true);
  expect(front.auto).toBe("today");
  expect(front.manual).toBeNull();
  expect(front.open).toEqual(["today"]);
});

it("rest folds the manual choice and counts each request even when nothing is open", () => {
  const front = new Front();
  const held = new Set(["yesterday", "older"]);
  front.follow(null, held);
  front.choose("older");
  expect(front.open).toEqual(["older"]);

  front.rest();
  expect(front.manual).toBeNull();
  expect(front.open).toEqual([]);
  expect(front.rested).toBe(1);
  front.rest();
  expect(front.rested).toBe(2);

  front.follow("today", new Set(["today", ...held]));
  front.choose("older");
  front.rest();
  expect(front.open).toEqual(["today"]);
  expect(front.rested).toBe(3);
});

it("starts a new desk with its own newest search and no inherited open or rest state", () => {
  const front = new Front();
  front.follow("recent", new Set(["recent", "older"]));
  front.show("older");
  front.rest();
  front.reset();
  expect(front.centre).toBeNull();
  expect(front.rested).toBe(0);
  expect(front.follow("different", new Set(["different"]))).toBe(false);
  expect(front.open).toEqual(["different"]);
});
