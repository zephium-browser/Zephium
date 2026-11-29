import { expect, test } from "vitest";
import { newerRevision } from "../resource-model";

test("only a valid, larger revision is newer", () => {
  expect(newerRevision("10", "9")).toBe(true);
  expect(newerRevision("9", "10")).toBe(false);
  expect(newerRevision("9", "9")).toBe(false);
  expect(newerRevision("01", "0")).toBe(false);
  expect(newerRevision("x", "1")).toBe(false);
});
