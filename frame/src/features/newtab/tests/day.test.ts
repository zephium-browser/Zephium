import { expect, it } from "vitest";
import { dayParts } from "../lib/day";

it("says nothing without facts, or with nothing worth saying", () => {
  expect(dayParts(null)).toEqual([]);
  expect(dayParts(undefined)).toEqual([]);
  expect(dayParts({})).toEqual([]);
  expect(dayParts({ decisions: 0, results: 0, merged: 0 })).toEqual([]);
});

it("names each fact in a fixed order, singular and plural", () => {
  expect(dayParts({ merged: 4, decisions: 2, results: 1 })).toEqual([
    { fact: "decisions", text: "2 decisions" },
    { fact: "results", text: "1 result" },
    { fact: "merged", text: "4 PRs merged" },
  ]);
  expect(dayParts({ decisions: 1, merged: 1 }).map(({ text }) => text)).toEqual([
    "1 decision",
    "1 PR merged",
  ]);
});

it("drops counts that are not whole and positive", () => {
  expect(dayParts({ decisions: -1, results: 1.5, merged: Number.NaN })).toEqual([]);
  expect(dayParts({ results: Number.MAX_SAFE_INTEGER + 2 })).toEqual([]);
});
