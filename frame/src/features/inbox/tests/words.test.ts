import { expect, test } from "vitest";
import { dayFrom } from "../lib/days";
import {
  allLabel,
  answerLabel,
  captureLine,
  controlAsk,
  groupTitle,
  optionLabel,
  planSummary,
  sourceLine,
} from "../lib/words";
import { allow, deny, item, option } from "./fixtures";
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

const pair = (preset: "command_line" | "read" | "read_and_change") =>
  option(preset, {
    label: { text: preset },
    class: "neutral",
    effect: {
      kind: "control_pair",
      id: "c",
      answer: { kind: "allow", preset, browser_access: false, ask_start_stop: false },
    },
  });
const refuse = option("deny", {
  label: "deny",
  class: "negate",
  effect: { kind: "control_pair", id: "c", answer: { kind: "deny" } },
});

test("a tool asking to connect is one plain question with Allow and Deny", () => {
  const cli = item(
    { live: "control:c" },
    { title: "zephium", detail: "timeout", options: [pair("command_line"), refuse] },
  );
  const ask = controlAsk(cli)!;
  expect(ask.question).toBe("Allow the command line to use Zephium?");
  expect(ask.can).toContain("read and change");
  expect(answerLabel(ask.allow)).toBe("Allow");
  expect(ask.deny).toBe(refuse);
  expect(ask.others).toEqual([]);

  const mcp = controlAsk(
    item(
      { live: "control:d" },
      { title: "Cursor", options: [pair("read"), pair("read_and_change"), refuse] },
    ),
  )!;
  expect(mcp.question).toBe("Allow Cursor to use Zephium?");
  expect(mcp.can).toContain("change nothing");
  expect(mcp.others.map(answerLabel)).toEqual(["Allow reading and changing"]);
  expect(controlAsk(item({ live: "a" }))).toBeNull();
});

test("a capture says the date and priority it was read as", () => {
  const facts = { due_date: null, due_time: null, deadline: null, priority: "none" as const };
  expect(captureLine(null, "2026-11-30")).toBeNull();
  expect(captureLine(facts, "2026-11-30")).toBeNull();
  expect(captureLine({ ...facts, due_date: "2026-12-01", priority: "high" }, "2026-11-30")).toBe(
    "Tomorrow · High",
  );
  expect(
    captureLine({ ...facts, due_date: "2026-11-30", due_time: "09:30" }, "2026-11-30"),
  ).toMatch(/^Today 9:30/u);
  expect(captureLine({ ...facts, deadline: "2026-11-29", priority: "urgent" }, "2026-11-30")).toBe(
    "Yesterday · Urgent",
  );
});
