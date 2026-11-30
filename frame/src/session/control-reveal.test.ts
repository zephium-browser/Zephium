import { expect, it } from "vitest";
import { controlTarget } from "./control-reveal.svelte";

const owner = { id: "regular", kind: "named" };
const scope = { profile: owner.id, space: "space" };
const id = "01KAW1YWEMZDJRQJ3B1TSA32KC";
const target = (fields: object) => controlTarget({ ...scope, ...fields }, owner, scope.space);

it("routes a tab, a saved page, the needs, a session's working view and the desk", () => {
  expect(target({ tab: id })).toEqual({ kind: "tab", id });
  expect(target({ page: id })).toEqual({ kind: "page", id });
  expect(target({ session: "needs" })).toEqual({ kind: "needs" });
  expect(target({ session: id, area: id })).toEqual({ kind: "session", id });
  expect(target({ desk: true })).toEqual({ kind: "desk" });
});

it("refuses private, stale, malformed and task-only reveals", () => {
  for (const fields of [
    { profile: "other", tab: id },
    { space: "other", page: id },
    { area: id },
    { task: id },
    { page: "https://example.com" },
    { tab: null },
    { tab: id, page: id },
    { tab: "Z".repeat(26) },
    { session: "" },
    {},
  ])
    expect(target(fields)).toBeNull();
  expect(controlTarget(null, owner, scope.space)).toBeNull();
  expect(
    controlTarget({ ...scope, desk: true }, { ...owner, kind: "incognito" }, scope.space),
  ).toBeNull();
});
