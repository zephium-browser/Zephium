import { beforeEach, expect, test, vi } from "vitest";
import type {
  InboxCallV1,
  InboxId,
  InboxItem_Serialize as InboxItem,
  InboxKind,
} from "$shared/ipc/bindings";
import type { eventHub } from "$shared/testing/event-hub";

const host = vi.hoisted(() => ({
  inbox: null as null | ((profile: string, call: InboxCallV1) => Promise<unknown>),
  hub: null as null | ReturnType<typeof eventHub<"systemChanged">>,
  settle: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ inboxCall: (profile, call) => host.inbox!(profile, call) as never });
});
vi.mock("$shared/ipc/native-events", async () => {
  const { eventHub } = await import("$shared/testing/event-hub");
  host.hub = eventHub("systemChanged");
  return { events: host.hub.events };
});
vi.mock("$domain/operations", () => ({ settle: host.settle }));

const { InboxBadge, InboxSession, inboxCounts, itemKey, joinSections } = await import("..");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const COUNTS = { needs_you: 1, results: 0, updates: 0, captures: 0 };
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

function item(id: InboxId, generation = "1", kind: InboxKind = "needs_you"): InboxItem {
  return {
    id,
    generation,
    reason: null,
    kind,
    source: { kind: "system" },
    area: null,
    area_name: null,
    task: null,
    task_title: null,
    title: "Allow the download?",
    detail: "",
    untrusted: false,
    danger: false,
    options: [],
    recommendation: null,
    group: null,
    created_at: "1",
    expires_at: null,
  };
}
const page = (items: InboxItem[], next: string | null = null) => ({
  kind: "page",
  sections: [{ kind: "needs_you", groups: [{ key: null, members: items }] }],
  counts: COUNTS,
  next,
});

let calls: InboxCallV1[];
let items: InboxItem[];
beforeEach(() => {
  calls = [];
  items = [item({ live: "a" }), item({ durable: "b" })];
  host.settle.mockReset();
  host.inbox = async (_owner, call) => {
    calls.push(call);
    if (call.kind === "page") return page(items);
    if (call.kind === "counts") return { kind: "counts", counts: COUNTS };
    if (call.kind === "answer")
      return { kind: "answered", item: call.item, outcome: { kind: "applied" } };
    return { kind: "error", error: { kind: "invalid" } };
  };
});

const pages = () => calls.filter((call) => call.kind === "page").length;
const system = (topics: string[], counts: unknown = null) =>
  host.hub!.emit("systemChanged", { profile, topics, counts, today: null });

test("a malformed page is refused, not drawn", async () => {
  host.inbox = async () => ({ kind: "page", sections: [{ kind: "needs_you", groups: [{}] }] });
  const session = new InboxSession(profile);
  await session.start();
  expect(session.items).toEqual([]);
  expect(session.error).toEqual({ kind: "unavailable" });
  host.inbox = async () => page([{ ...item({ live: "a" }), id: { live: 3 } as never }]);
  await session.refresh();
  expect(session.items).toEqual([]);
  host.inbox = async () => ({ kind: "surprise" });
  await session.refresh();
  expect(session.error).toEqual({ kind: "unavailable" });
  session.dispose();
});

test("a stale answer is refused and the page read again", async () => {
  const session = new InboxSession(profile);
  await session.start();
  expect(session.items.map((one) => itemKey(one.id))).toEqual(["live:a", "durable:b"]);
  host.inbox = async (_owner, call) => {
    calls.push(call);
    if (call.kind === "answer") return { kind: "error", error: { kind: "stale" } };
    return page([item({ live: "a" }, "2")]);
  };
  const before = pages();
  const answered = session.answer(session.items[0]!, "allow");
  expect(session.pending({ live: "a" })).toBe(true);
  expect(await answered).toEqual({ kind: "refused", error: { kind: "stale" } });
  await flush();
  expect(pages()).toBeGreaterThan(before);
  // The item is drawn as Rust now tells it, at its new generation.
  expect(session.items.map((one) => one.generation)).toEqual(["2"]);
  const sent = calls.find((call) => call.kind === "answer");
  expect(sent).toMatchObject({ item: { live: "a" }, generation: "1", option: "allow" });
  session.dispose();
});

test("a deferred answer settles on native's ledger, and an unseen one is unknown", async () => {
  const session = new InboxSession(profile);
  await session.start();
  host.inbox = async (_owner, call) =>
    call.kind === "answer"
      ? { kind: "answered", item: call.item, outcome: { kind: "deferred", operation: "op" } }
      : page(items);
  host.settle.mockResolvedValue({ outcome: "applied", disposition: null });
  expect(await session.answer(session.items[0]!, "allow")).toEqual({ kind: "applied" });
  host.settle.mockResolvedValue({ outcome: "failed", reason: "timeout" });
  expect(await session.answer(session.items[0]!, "allow")).toEqual({
    kind: "pending",
    operation: "op",
  });
  // An answer naming another item is not this one's.
  host.inbox = async (_owner, call) =>
    call.kind === "answer"
      ? { kind: "answered", item: { live: "z" }, outcome: { kind: "applied" } }
      : page(items);
  expect(await session.answer(session.items[0]!, "allow")).toEqual({ kind: "unknown" });
  session.dispose();
});

test("a reply to a page the reader has moved past is dropped", async () => {
  let release!: () => void;
  host.inbox = async (_owner, call) => {
    calls.push(call);
    if (call.kind === "page" && call.after) {
      await new Promise<void>((resolve) => (release = resolve));
      return page([item({ task: "late" })]);
    }
    return page(items, "cursor");
  };
  const session = new InboxSession(profile);
  await session.start();
  expect(session.more).toBe(true);
  const more = session.loadMore();
  await flush();
  host.inbox = async () => page([item({ live: "fresh" })]);
  // The refresh supersedes the page still on its way.
  await session.refresh();
  release();
  await more;
  expect(session.items.map((one) => itemKey(one.id))).toEqual(["live:fresh"]);
  session.dispose();
});

test("a burst of Inbox changes costs at most two reads and carries its counts", async () => {
  const session = new InboxSession(profile);
  await session.start();
  const before = pages();
  for (let n = 0; n < 5; n++) system(["inbox"], { ...COUNTS, needs_you: 4 });
  system(["tasks"]);
  host.hub!.emit("systemChanged", { profile: "other", topics: ["inbox"] });
  expect(session.counts?.needs_you).toBe(4);
  await flush();
  await flush();
  expect(pages() - before).toBe(2);
  session.dispose();
});

test("counts that are not counts are ignored", () => {
  expect(inboxCounts(COUNTS)).toEqual(COUNTS);
  expect(inboxCounts({ ...COUNTS, results: -1 })).toBeNull();
  expect(inboxCounts({ ...COUNTS, updates: 1.5 })).toBeNull();
  expect(inboxCounts(null)).toBeNull();
});

test("a badge drops a counts read answered after a newer change was heard", async () => {
  let release!: (value: unknown) => void;
  host.inbox = () => new Promise((resolve) => (release = resolve));
  const badge = new InboxBadge(profile);
  const started = badge.start();
  await flush();
  system(["inbox"], { ...COUNTS, captures: 7 });
  release({ kind: "counts", counts: COUNTS });
  await started;
  expect(badge.value?.captures).toBe(7);
  badge.dispose();
});

test("a batch is applied at the generations shown, and an item native skipped is unknown", async () => {
  const session = new InboxSession(profile);
  await session.start();
  host.inbox = async (_owner, call) => {
    calls.push(call);
    if (call.kind === "apply_batch")
      return { kind: "batch", outcomes: [[{ live: "a" }, { kind: "applied" }]] };
    return page(items);
  };
  const plan = {
    apply: [
      [{ live: "a" }, "allow"],
      [{ durable: "b" }, "allow"],
    ] as [InboxId, string][],
    leave: [],
    separately: [],
    schedule: null,
  };
  const outcomes = await session.applyBatch(plan);
  expect(outcomes).toEqual({
    ok: true,
    outcomes: { "live:a": { kind: "applied" }, "durable:b": { kind: "unknown" } },
  });
  expect(calls.find((call) => call.kind === "apply_batch")).toMatchObject({
    generations: [
      [{ live: "a" }, "1"],
      [{ durable: "b" }, "1"],
    ],
  });
  // An item no longer shown cannot be answered at a generation the reader never saw.
  expect(await session.applyBatch({ ...plan, apply: [[{ task: "gone" }, "allow"]] })).toEqual({
    ok: false,
    error: { kind: "stale" },
  });
  session.dispose();
});

test("later pages continue the group they ended in, each item once", () => {
  const group = (key: string | null, ids: string[]) => ({
    key: key === null ? null : ({ kind: "client", client: key } as const),
    members: ids.map((id) => item({ live: id })),
  });
  const joined = joinSections(
    [{ kind: "needs_you", groups: [group(null, ["a"]), group("mail", ["b"])] }],
    [
      { kind: "needs_you", groups: [group("mail", ["b", "c"])] },
      { kind: "result", groups: [group(null, ["d"])] },
    ],
  );
  expect(
    joined.map((section) => [
      section.kind,
      section.groups.map((one) => one.members.map((member) => itemKey(member.id))),
    ]),
  ).toEqual([
    ["needs_you", [["live:a"], ["live:b", "live:c"]]],
    ["result", [["live:d"]]],
  ]);
});
