import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { InboxCallV1, InboxItem_Serialize as InboxItem } from "$shared/ipc/bindings";
import { allow, deny, dismiss, item, option, sections } from "./fixtures";

const host = vi.hoisted(() => ({
  inbox: null as null | ((call: InboxCallV1) => Promise<unknown>),
  settle: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ inboxCall: (_profile, call) => host.inbox!(call) as never });
});
vi.mock("$shared/ipc/native-events", async () => {
  const { eventHub } = await import("$shared/testing/event-hub");
  return { events: eventHub("systemChanged").events };
});
vi.mock("$domain/operations", () => ({ settle: host.settle }));

const { InboxSession } = await import("$domain/inbox");
const { InboxTriage, HOLD_MS } = await import("../lib/triage.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const COUNTS = { needs_you: 0, results: 0, updates: 0, captures: 0 };
let shown: InboxItem[];
let calls: InboxCallV1[];
let answer: (call: Extract<InboxCallV1, { kind: "answer" }>) => unknown;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  calls = [];
  answer = (call) => ({ kind: "answered", item: call.item, outcome: { kind: "applied" } });
  host.inbox = async (call) => {
    calls.push(call);
    if (call.kind === "page")
      return { kind: "page", sections: sections(shown), counts: COUNTS, next: null };
    if (call.kind === "answer") return answer(call);
    if (call.kind === "preview")
      return {
        kind: "preview",
        plan: {
          apply: call.scope.slice(0, 1).map((id) => [id, "allow"]),
          leave: [],
          separately: call.scope.slice(1).map((id) => [id, "danger"]),
          schedule: null,
        },
      };
    if (call.kind === "apply_batch")
      return {
        kind: "batch",
        outcomes: call.plan.apply.map(([id]) => [id, { kind: "applied" }]),
      };
    return { kind: "error", error: { kind: "invalid" } };
  };
});
afterEach(() => vi.useRealTimers());

const writes = () => ({
  home: vi.fn(async () => ({ kind: "settled" as const })),
  owner: vi.fn(async () => ({ kind: "settled" as const })),
  complete: vi.fn(async () => ({ kind: "settled" as const })),
  pending: () => false,
});
const places = () => ({ openTask: vi.fn(), openPage: vi.fn(), openSettings: vi.fn() });

async function triageOf(items: InboxItem[], write = writes()) {
  shown = items;
  const session = new InboxSession(profile);
  await session.start();
  const go = places();
  return { session, triage: new InboxTriage(session, write, go), write, places: go };
}
const answers = () => calls.filter((call) => call.kind === "answer");
const keys = (rows: { key: string; kind: string }[]) =>
  rows.filter((row) => row.kind !== "section").map((row) => row.key);

test("a reversible answer waits for Undo, and Undo sends nothing", async () => {
  const result = item(
    { durable: "r" },
    { kind: "result", source: { kind: "system" }, options: [dismiss] },
  );
  const { triage, session } = await triageOf([result]);
  // Routine results start folded; open them to see the row come and go.
  triage.foldSection("result");
  await triage.answer(result, dismiss);
  expect(keys(triage.rows)).toEqual([]);
  expect(triage.notice).toMatchObject({ text: "Dismissing", undo: "durable:r" });
  expect(triage.undo()).toBe(true);
  expect(keys(triage.rows)).toEqual(["durable:r"]);
  await vi.advanceTimersByTimeAsync(HOLD_MS + 10);
  expect(answers()).toEqual([]);

  await triage.answer(result, dismiss);
  await vi.advanceTimersByTimeAsync(HOLD_MS + 10);
  expect(answers()).toMatchObject([{ item: { durable: "r" }, generation: "1", option: "dismiss" }]);
  // Still on Rust's page: out of sight at the generation it was answered at.
  expect(keys(triage.rows)).toEqual([]);
  shown = [{ ...result, generation: "2" }];
  await session.refresh();
  expect(keys(triage.rows)).toEqual(["durable:r"]);
  triage.dispose();
  session.dispose();
});

test("an agent's answer is sent at once, says where it went and has no Undo", async () => {
  const ask = item({ live: "a" });
  const { triage, session } = await triageOf([ask]);
  await triage.answer(ask, allow);
  expect(answers()).toHaveLength(1);
  expect(triage.notice).toMatchObject({ text: "Sent to Codex" });
  expect(triage.notice?.undo).toBeUndefined();
  triage.dispose();
  session.dispose();
});

test("a stale answer says Already answered when the item has gone, and asks to look again when it changed", async () => {
  const ask = item({ live: "a" });
  const { triage, session } = await triageOf([ask]);
  answer = () => ({ kind: "error", error: { kind: "stale" } });
  shown = [];
  await triage.answer(ask, allow);
  expect(triage.notice).toMatchObject({ text: "Already answered" });

  shown = [ask];
  await session.refresh();
  shown = [{ ...ask, generation: "2" }];
  await triage.answer(ask, allow);
  expect(triage.notes.get("live:a")).toEqual({ kind: "changed" });

  answer = () => ({ kind: "error", error: { kind: "unavailable" } });
  await triage.answer(session.items[0]!, allow);
  expect(triage.notes.get("live:a")).toMatchObject({ kind: "failed" });
  expect(keys(triage.rows)).toEqual(["live:a"]);
  triage.dispose();
  session.dispose();
});

test("a key never chooses a dangerous answer: it points at it", async () => {
  const merge = option("merge", {
    label: "merge",
    tone: "danger",
    class: "affirm",
    effect: { kind: "merge", link: "l" },
  });
  const pull = item(
    { durable: "p" },
    {
      source: { kind: "system" },
      options: [merge, deny],
      recommendation: { option: "merge", reason: "", by: "system" },
    },
  );
  const { triage, session } = await triageOf([pull]);
  triage.point("durable:p");
  expect(triage.key({ kind: "option", index: 0 })).toBe(true);
  expect(triage.key({ kind: "recommended" })).toBe(true);
  expect(answers()).toEqual([]);
  expect(triage.aim).toEqual({ key: "durable:p", option: "merge" });
  expect(triage.key({ kind: "escape" })).toBe(true);
  expect(triage.aim).toBeNull();
  triage.dispose();
  session.dispose();
});

test("a batch answers what it may and leaves the rest to be answered alone", async () => {
  const one = item({ live: "a" });
  const two = item({ live: "b" });
  const { triage, session } = await triageOf([one, two]);
  await triage.batch("affirm", [one, two]);
  const sent = calls.find((call) => call.kind === "apply_batch");
  expect(sent).toMatchObject({ generations: [[{ live: "a" }, "1"]] });
  expect(triage.notes.get("live:b")).toEqual({ kind: "separately" });
  expect(triage.notice).toMatchObject({
    text: "1 answered · 1 to answer on their own",
    show: "live:b",
  });
  expect(keys(triage.rows)).toEqual(["live:b"]);
  triage.dispose();
  session.dispose();
});

test("the cursor stays in its place when the line it was on leaves", async () => {
  const items = [item({ live: "a" }), item({ live: "b" }), item({ live: "c" })];
  const { triage, session } = await triageOf(items);
  triage.key({ kind: "move", by: 1 });
  expect(triage.current?.key).toBe("live:b");
  await triage.answer(items[1]!, allow);
  expect(triage.current?.key).toBe("live:c");
  triage.dispose();
  session.dispose();
});

test("a capture gets a home and leaves, held for Undo; Done completes it at its revision", async () => {
  const capture = item(
    { task: "t1" },
    { kind: "capture", source: { kind: "you" }, task: "t1", generation: "7", options: [dismiss] },
  );
  const { triage, session, write } = await triageOf([capture]);
  triage.place(capture, { id: "space-a", name: "Zephium" });
  expect(triage.notice).toMatchObject({ text: "Moving to Zephium" });
  await vi.advanceTimersByTimeAsync(HOLD_MS + 10);
  expect(write.home).toHaveBeenCalledWith("t1", "space-a", null);
  triage.undo();
  shown = [{ ...capture, generation: "8" }];
  await session.refresh();
  triage.done(session.items[0]!);
  triage.dispose();
  await vi.advanceTimersByTimeAsync(0);
  // Closing the Inbox sends what was held.
  expect(write.complete).toHaveBeenCalledWith("t1", "8");
  session.dispose();
});

test("answers that only go somewhere take the person there", async () => {
  const settings = option("settings", {
    label: "open_settings",
    class: "neutral",
    effect: { kind: "open_settings", section: "agents" },
  });
  const stuck = item(
    { durable: "s" },
    { source: { kind: "system" }, task: "t", options: [settings] },
  );
  const { triage, session, places: go } = await triageOf([stuck]);
  await triage.answer(stuck, settings);
  expect(go.openSettings).toHaveBeenCalled();
  expect(answers()).toEqual([]);
  triage.open(stuck);
  expect(go.openTask).toHaveBeenCalledWith("t");
  triage.dispose();
  session.dispose();
});

test("a timed-out approval says so, then leaves", async () => {
  const confirm = item(
    { live: "control:c" },
    { source: { kind: "control", client: "CLI" }, expires_at: "1000" },
  );
  const { triage, session } = await triageOf([confirm]);
  expect(triage.nextExpiry()).toBe(1000);
  triage.expire(1000);
  expect(triage.notes.get("live:control:c")).toEqual({ kind: "timed_out" });
  expect(triage.nextExpiry()).toBeNull();
  await vi.advanceTimersByTimeAsync(2100);
  expect(keys(triage.rows)).toEqual([]);
  triage.dispose();
  session.dispose();
});

test("results start folded to their heading and open on demand", async () => {
  const result = item(
    { durable: "r" },
    { kind: "result", source: { kind: "system" }, options: [dismiss] },
  );
  const { triage, session } = await triageOf([result]);
  expect(keys(triage.rows)).toEqual([]);
  expect(triage.rows[0]).toMatchObject({ kind: "section", section: "result", folded: true });
  triage.foldSection("result");
  expect(keys(triage.rows)).toEqual(["durable:r"]);
  triage.dispose();
  session.dispose();
});
