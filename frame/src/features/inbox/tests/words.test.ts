import { expect, test } from "vitest";
import { dayFrom } from "../lib/days";
import { allLabel, groupTitle, optionLabel, planSummary, sourceLine } from "../lib/words";
import { allow, deny, item } from "./fixtures";
import { itemKey } from "$domain/inbox";

test("typed labels are localized and an agent's own words are kept", () => {
  expect(optionLabel("allow")).toBe("Allow once");
  expect(optionLabel({ text: "Use staging" })).toBe("Use staging");
  expect(allLabel(allow)).toBe("Allow all once");
  expect(allLabel(deny)).toBe("Deny all");
});

test("a source line names who and what, and a group says how many", () => {
  const ask = item({ live: "a" }, { task_title: "Fix the onboarding crash" });
  expect(sourceLine(ask)).toBe("Codex · Fix the onboarding crash");
  expect(groupTitle({ kind: "session", session: "s" }, [ask, ask, ask])).toBe(
    "Codex asks 3 things",
  );
  expect(
    groupTitle({ kind: "github", repo: "zephium", author: "mira", reason: "review" }, [ask, ask]),
  ).toBe("2 updates from mira in zephium");
});

test("a plan reads as what applies, what is left and what to answer alone", () => {
  const items = [
    item({ live: "a" }),
    item({ live: "b" }),
    item({ live: "c" }, { title: "Sponsor mail" }),
    item({ live: "d" }, { title: "Merge share links" }),
  ];
  const find = (id: Parameters<typeof itemKey>[0]) =>
    items.find((one) => itemKey(one.id) === itemKey(id));
  const text = planSummary(
    {
      apply: [
        [{ live: "a" }, "allow"],
        [{ live: "b" }, "allow"],
      ],
      leave: [{ live: "c" }],
      separately: [[{ live: "d" }, "danger"]],
      schedule: null,
    },
    find,
  );
  expect(text).toBe(
    "Allow once 2 · Leave 1: “Sponsor mail” · Answer separately: “Merge share links”",
  );
});

test("quick dates fall on the person's own days", () => {
  const sunday = new Date(2026, 10, 29, 23, 30);
  expect(dayFrom("today", sunday)).toBe("2026-11-29");
  expect(dayFrom("tomorrow", sunday)).toBe("2026-11-30");
  expect(dayFrom("week", sunday)).toBe("2026-11-30");
  expect(dayFrom("week", new Date(2026, 10, 30))).toBe("2026-12-07");
});
