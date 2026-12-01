import { expect, test } from "vitest";
import { actionTime, lastUsed, scopeSentence } from "../lib/labels";

test("the scope sentence distinguishes profile reads from task-bound changes", () => {
  expect(
    scopeSentence(["desk.read", "tasks.read", "tasks.write@task:bound", "agents.read@task:bound"]),
  ).toBe(
    "Reads tasks and the desk · Changes its own task · Reads sessions for its own task · Can’t see pages",
  );
  expect(scopeSentence(["pages.read", "tabs.read", "agents.write", "act"])).toBe(
    "Reads tabs and pages · Messages agents · Asks before sensitive actions",
  );
});

test("timestamps outside the supported format have an honest fallback", () => {
  expect(actionTime("not a date")).toBeNull();
  expect(actionTime("9999999999999999")).toBeNull();
  expect(lastUsed(null, 120_000)).toBe("Never used");
  expect(lastUsed("0", 120_000)).toBe("2 minutes ago");
});
