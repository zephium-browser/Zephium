import { expect, test } from "vitest";
import { needsYouLine } from "..";
import {
  asksToRun,
  dangerous,
  keyOf,
  leadOption,
  rowsOf,
  sectionItems,
  stops,
  verbsFor,
} from "../lib/model";
import { allow, deny, dismiss, item, option, sections } from "./fixtures";

const none = () => false;
const base = { counts: null, open: new Set<string>(), hidden: none, needsOnly: false };
const group = { kind: "session" as const, session: "s" };

test("sections keep Rust's order and a group of two or more folds into one line", () => {
  const ask1 = item({ live: "a" }, { group });
  const ask2 = item({ live: "b" }, { group });
  const lone = item({ live: "c" }, { group: { kind: "session", session: "other" } });
  const result = item({ durable: "r" }, { kind: "result", options: [dismiss] });
  const rows = rowsOf(sections([ask1, ask2, lone, result]), base);
  expect(rows.map((row) => row.kind)).toEqual(["section", "group", "item", "section", "item"]);
  expect(rows[0]).toMatchObject({ section: "needs_you", count: 3 });
  const opened = rowsOf(sections([ask1, ask2]), { ...base, open: new Set([rows[1]!.key]) });
  expect(opened.map((row) => (row.kind === "item" ? row.grouped : row.kind))).toEqual([
    "section",
    "group",
    true,
    true,
  ]);
});

test("held items leave the count and a group shrinking to one is a plain row", () => {
  const ask1 = item({ live: "a" }, { group });
  const ask2 = item({ live: "b" }, { group });
  const rows = rowsOf(sections([ask1, ask2]), {
    ...base,
    counts: { needs_you: 5, results: 0, updates: 0, captures: 0 },
    hidden: (one) => keyOf(one) === "live:a",
  });
  expect(rows.map((row) => row.kind)).toEqual(["section", "item"]);
  // Native counts pages not yet read; only what is held here is taken off.
  expect(rows[0]).toMatchObject({ count: 4 });
});

test("with the task layer off only Needs you is drawn", () => {
  const rows = rowsOf(
    sections([
      item({ live: "a" }),
      item({ task: "t" }, { kind: "capture", source: { kind: "you" } }),
    ]),
    { ...base, needsOnly: true },
  );
  expect(rows.map((row) => row.section)).toEqual(["needs_you", "needs_you"]);
});

test("the cursor stops at groups and items, and a section's items are listed once", () => {
  const ask1 = item({ live: "a" }, { group });
  const ask2 = item({ live: "b" }, { group });
  const first = rowsOf(sections([ask1, ask2]), base);
  const rows = rowsOf(sections([ask1, ask2]), { ...base, open: new Set([first[1]!.key]) });
  expect(stops(rows).map((row) => row.key)).toEqual([first[1]!.key, "live:a", "live:b"]);
  expect(sectionItems(rows, "needs_you").map(keyOf)).toEqual(["live:a", "live:b"]);
});

test("a batch offers only verbs a member takes; always-allow is no affirmation, dismiss no denial", () => {
  const always = option("always", { label: "allow_always", once: false });
  expect(verbsFor([item({ live: "a" }, { options: [always, deny] })])).toEqual(["negate"]);
  expect(
    verbsFor([
      item({ live: "a" }, { options: [allow] }),
      item({ durable: "d" }, { options: [dismiss] }),
    ]),
  ).toEqual(["affirm", "dismiss"]);
  expect(verbsFor([item({ durable: "d" }, { options: [dismiss] })])).toEqual(["dismiss"]);
});

test("an affirmation of a dangerous approval counts as dangerous", () => {
  const confirm = option("yes", {
    label: "confirm",
    effect: { kind: "control_confirm", id: "c", allow: true },
  });
  expect(dangerous(item({ live: "c" }, { danger: true }), confirm)).toBe(true);
  expect(dangerous(item({ live: "c" }), confirm)).toBe(false);
  expect(dangerous(item({ live: "c" }), option("merge", { tone: "danger" }))).toBe(true);
});

test("routine results fold to their heading and captures can be left to Tasks", () => {
  const ask = item({ live: "a" });
  const result = item({ durable: "r" }, { kind: "result", options: [dismiss] });
  const capture = item({ task: "t" }, { kind: "capture", source: { kind: "you" } });
  const rows = rowsOf(sections([ask, result, capture]), {
    ...base,
    quiet: ["result"],
    leave: ["capture"],
  });
  expect(rows.map((row) => [row.kind, row.section])).toEqual([
    ["section", "needs_you"],
    ["item", "needs_you"],
    ["section", "result"],
  ]);
  expect(rows[2]).toMatchObject({ folded: true, count: 1 });
});

test("the lead answer is the recommended one, else primary, else a once-only yes", () => {
  const primary = option("p", { label: "accept", tone: "primary" });
  expect(leadOption(item({ live: "a" }, { options: [deny, primary] }))?.id).toBe("p");
  expect(
    leadOption(
      item(
        { live: "b" },
        { options: [allow, deny], recommendation: { option: "deny", reason: "", by: "rules" } },
      ),
    )?.id,
  ).toBe("deny");
  expect(leadOption(item({ live: "c" }))?.id).toBe("allow");
  expect(leadOption(item({ live: "d" }, { options: [deny, dismiss] }))).toBeNull();
});

test("only an agent asking to run something shows its detail as a command", () => {
  expect(asksToRun(item({ live: "a" }, { detail: "pnpm test" }))).toBe(true);
  expect(asksToRun(item({ live: "b" }, { detail: "3 files" }))).toBe(false);
  expect(asksToRun(item({ live: "c" }, { source: { kind: "system" }, detail: "x" }))).toBe(false);
});

test("the left side's line names the count in words and is absent at zero", () => {
  expect(needsYouLine(0)).toBeNull();
  expect(needsYouLine(1)).toBe("1 thing needs you");
  expect(needsYouLine(3)).toBe("3 things need you");
});
