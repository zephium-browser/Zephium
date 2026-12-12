import { expect, test } from "vitest";
import { ago } from "../lib/format";

const at = (year: number, month: number, day: number) =>
  new Date(year, month - 1, day, 12).getTime();

test("a past conversation from another year says which year", () => {
  const now = at(2026, 12, 10);
  // The same date a year apart would otherwise read identically.
  expect(ago(at(2025, 12, 10), now, "en-US")).toBe("Dec 10, 2025");
  expect(ago(at(2026, 11, 20), now, "en-US")).toBe("Nov 20");
});
