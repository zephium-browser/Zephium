import { expect, test } from "vitest";
import type {
  TaskRow_Serialize as TaskRow,
  TaskSection_Serialize as TaskSection,
} from "$shared/ipc/bindings";
import { entriesOf, holdFinishing, neighbours, rowIds, shiftPriority } from "../lib/entries";
import { actionOf } from "../lib/keyboard";
import { readChoice, stateEntries } from "../lib/menus";
import { readPlace, scopeOf, writePlace, type Place } from "../lib/place";
import { presetOf, reminderOf, repeatOf, REPEATS } from "../lib/repeat";
import { Selection } from "../lib/selection.svelte";
import { settable } from "../lib/labels";

const row = (id: string, shape: Partial<TaskRow> = {}): TaskRow => ({
  id,
  revision: "1",
  title: id,
  status: "ready",
  owner: "you",
  agent: null,
  area: null,
  project: null,
  priority: "none",
  due_date: null,
  due_time: null,
  deadline: null,
  repeat: false,
  reminder: false,
  next_action: null,
  steps: [0, 0],
  github: null,
  live: null,
  done_by: null,
  completed_at: null,
  updated_at: "1",
  sort_key: null,
  ...shape,
});

test("a place survives the tool's saved filter, and anything unreadable is Today", () => {
  const places: Place[] = [
    { kind: "inbox" },
    { kind: "today" },
    { kind: "upcoming" },
    { kind: "agents" },
    { kind: "area", area: "01J0AREA" },
    { kind: "project", project: "01J0PROJECT" },
    { kind: "done" },
    { kind: "trash" },
  ];
  for (const place of places) {
    expect(writePlace(place).length).toBeLessThanOrEqual(32);
    expect(readPlace(writePlace(place))).toEqual(place);
  }
  for (const saved of ["", "all", "a:", "p:../x", `a:${"x".repeat(40)}`, "a:<b>"])
    expect(readPlace(saved)).toEqual({ kind: "today" });
});

test("typing searches every area from wherever the tool is", () => {
  expect(scopeOf({ kind: "area", area: "a1" }, "  ")).toEqual({ view: "area", area: "a1" });
  expect(scopeOf({ kind: "area", area: "a1" }, " flight ")).toEqual({
    view: "search",
    search: "flight",
  });
  expect(scopeOf({ kind: "upcoming" }, "")).toEqual({ view: { upcoming: { days: 28 } } });
  expect(scopeOf({ kind: "inbox" }, "")).toEqual({ view: "inbox" });
});

test("keys map to the tool's actions on both platforms, and stray modifiers do nothing", () => {
  const key = (key: string, extra: Partial<KeyboardEvent> = {}) => ({
    key,
    metaKey: false,
    ctrlKey: false,
    shiftKey: false,
    altKey: false,
    ...extra,
  });
  expect(actionOf(key("j"), true)).toBe("down");
  expect(actionOf(key("X"), true)).toBe("toggle");
  expect(actionOf(key("ArrowUp", { shiftKey: true }), false)).toBe("priority-up");
  expect(actionOf(key("z", { metaKey: true }), true)).toBe("undo");
  expect(actionOf(key("z", { ctrlKey: true }), false)).toBe("undo");
  // The other platform's command key is not this one's.
  expect(actionOf(key("z", { ctrlKey: true }), true)).toBeNull();
  expect(actionOf(key("z", { metaKey: true }), false)).toBeNull();
  expect(actionOf(key("a", { metaKey: true, shiftKey: true }), true)).toBe("start-agent");
  expect(actionOf(key("Enter", { metaKey: true }), true)).toBeNull();
  expect(actionOf(key("j", { altKey: true }), true)).toBeNull();
  expect(actionOf(key("q"), true)).toBeNull();
});

test("sections fold finished work, mark empty days and say what Rust held back", () => {
  const sections: TaskSection[] = [
    { key: { day: "2026-11-30" }, total: 1, rows: [row("a")] },
    { key: { day: "2026-12-03" }, total: 3, rows: [row("b"), row("c")] },
    { key: "done", total: 2, rows: [row("d", { status: "done" }), row("e", { status: "done" })] },
  ];
  const folded = entriesOf(sections, { unfolded: new Set(), paging: false, fold: true });
  expect(folded.map((entry) => entry.kind)).toEqual([
    "heading",
    "row",
    "gap",
    "heading",
    "row",
    "row",
    "more",
    "heading",
  ]);
  expect(folded[2]).toMatchObject({ from: "2026-12-01", to: "2026-12-02" });
  expect(rowIds(folded)).toEqual(["a", "b", "c"]);
  const open = entriesOf(sections, { unfolded: new Set(["done"]), paging: false, fold: true });
  expect(rowIds(open)).toEqual(["a", "b", "c", "d", "e"]);
  // The last section still paging gets its rows from the next page, not a "more" line.
  const paging = entriesOf(sections.slice(0, 2), {
    unfolded: new Set(),
    paging: true,
    fold: false,
  });
  expect(paging.some((entry) => entry.kind === "more")).toBe(false);
});

test("a just-finished row stays in place, ticked, until it lingers out", () => {
  const options = { unfolded: new Set<string>(), paging: false, fold: true };
  const before = entriesOf(
    [{ key: "today", total: 3, rows: [row("a"), row("b"), row("c")] }],
    options,
  );
  const after = entriesOf([{ key: "today", total: 2, rows: [row("a"), row("c")] }], options);
  const done = new Map([["b", row("b", { status: "done" })]]);
  const held = holdFinishing(after, before, done);
  expect(rowIds(held)).toEqual(["a", "b", "c"]);
  expect(held.find((entry) => entry.key === "b")).toMatchObject({ row: { status: "done" } });
  expect(holdFinishing(after, before, new Map())).toBe(after);
});

test("a row moves only inside its own section, and stops at the ends", () => {
  const sections: TaskSection[] = [
    { key: "overdue", total: 2, rows: [row("a"), row("b")] },
    { key: "today", total: 1, rows: [row("c")] },
  ];
  expect(neighbours(sections, "a", 1)?.map((one) => one.id)).toEqual(["b", "a"]);
  expect(neighbours(sections, "a", -1)).toBeNull();
  expect(neighbours(sections, "c", 1)).toBeNull();
  expect(neighbours(sections, "missing", 1)).toBeNull();
  expect(shiftPriority("urgent", 1)).toBe("urgent");
  expect(shiftPriority("none", -1)).toBe("none");
  expect(shiftPriority("low", 1)).toBe("medium");
});

test("the selection walks, marks ranges and keeps near its place when rows go", () => {
  const ids = ["a", "b", "c", "d"];
  const selection = new Selection();
  expect(selection.move(ids, 1)).toBe("a");
  expect(selection.move(ids, -1)).toBe("a");
  selection.set(null);
  expect(selection.move(ids, -1)).toBe("d");
  selection.toggle("b");
  selection.range(ids, "d");
  expect([...selection.marked].sort()).toEqual(["b", "c", "d"]);
  expect(selection.targets().sort()).toEqual(["b", "c", "d"]);
  selection.prune(["a", "b"], ids);
  expect([...selection.marked]).toEqual(["b"]);
  expect(selection.active).toBe("b");
  selection.clear();
  selection.set("c");
  selection.prune(["a", "d"], ids);
  expect(selection.active).toBe("d");
  expect(selection.move([], 1)).toBeNull();
});

test("a menu choice is read back strictly; agent states are never a person's choice", () => {
  expect(readChoice("state:done")).toEqual({ kind: "state", state: "done" });
  expect(readChoice("state:running")).toBeNull();
  expect(readChoice("state:needs_you")).toBeNull();
  expect(readChoice("agent-state:running")).toBeNull();
  expect(readChoice("priority:urgent")).toEqual({ kind: "priority", priority: "urgent" });
  expect(readChoice("priority:huge")).toBeNull();
  expect(readChoice("day:none")).toEqual({ kind: "day", date: null });
  expect(readChoice("home::")).toEqual({ kind: "home", area: null, project: null });
  expect(readChoice("owner:agent:codex")).toEqual({
    kind: "owner",
    owner: "agent",
    agent: "codex",
  });
  expect(readChoice("owner:agent:someone")).toBeNull();
  expect(readChoice("nonsense")).toBeNull();
  expect(settable("running")).toBe(false);
  expect(settable("needs_you")).toBe(false);
  const agentSet = stateEntries("ready").filter(
    (entry) => entry.kind === "item" && entry.id.startsWith("agent-state:"),
  );
  expect(agentSet).toHaveLength(2);
  for (const entry of agentSet) expect(entry).toMatchObject({ disabled: true });
});

test("repeat presets read back as themselves, and anything else is custom", () => {
  for (const preset of REPEATS) expect(presetOf(repeatOf(preset))).toBe(preset);
  expect(presetOf(null)).toBeNull();
  expect(presetOf({ ...repeatOf("weekly"), every: 2 })).toBe("custom");
  expect(presetOf({ ...repeatOf("weekly"), weekdays: 0b1 })).toBe("custom");
  expect(presetOf({ ...repeatOf("daily"), from: "completion" })).toBe("custom");
  expect(reminderOf([{ kind: "before_due", minutes: 15 }])).toBe(15);
  expect(reminderOf([])).toBeNull();
  expect(
    reminderOf([
      { kind: "before_due", minutes: 15 },
      { kind: "before_due", minutes: 60 },
    ]),
  ).toBeNull();
});
