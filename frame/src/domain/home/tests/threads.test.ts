import { afterEach, expect, it, vi } from "vitest";
import type { MomentView, ThreadView } from "$shared/ipc/bindings";
import { snapshot } from "$shared/testing/home-wire";
import { HOME_TABS, NOW, raycast, stripe } from "$shared/testing/home-scenes";

const native = vi.hoisted(() => ({
  threads: vi.fn(),
  momentLedger: vi.fn(),
  splitMoment: vi.fn(),
}));
vi.mock("$domain/desks", () => ({ desks: native }));

const { fromSnapshot } = await import("$domain/home");
const {
  deskThreads,
  follow,
  native: nativeThreads,
  threadCommands,
} = await import("../threads.svelte");

const model = (searches: Parameters<typeof snapshot>[0]) =>
  fromSnapshot(snapshot(searches), { tabs: HOME_TABS }, NOW);

const moment = (id: string, at: number, extra: Partial<MomentView> = {}): MomentView => ({
  id,
  kind: "search",
  query: id,
  engine: null,
  agent: null,
  at,
  map_ref: null,
  result_ref: null,
  source_moment: null,
  pages: [],
  contacted_hosts: 0,
  ...extra,
});
const thread = (id: string, moments: MomentView[]): ThreadView => ({
  id: id as ThreadView["id"],
  title: moments.at(-1)!.query,
  created: 1,
  updated: 2,
  moments,
});
const page = (threads: ThreadView[], next: string | null = null) => ({
  ok: true,
  value: { kind: "threads", view: { profile: "p", desk: "desk-a", threads, next, pin_limit: 6 } },
});

afterEach(() => {
  follow(null);
  vi.useRealTimers();
  vi.clearAllMocks();
});

it("gives a search native has not threaded its own thread, oldest first", () => {
  const alone = deskThreads(model([stripe(), raycast()]), null).threads;
  expect(alone.map((one) => one.moments.map((m) => m.id))).toEqual([["q-raycast"], ["q-payments"]]);
  expect(alone.every((one) => one.moments[0]!.from === null)).toBe(true);
});

it("draws native's threads oldest moment first, with the follow-up's source and node", () => {
  const home = model([stripe(), raycast()]);
  const joined = thread("t-native", [
    moment("q-payments", 200, { source_moment: "q-raycast", contacted_hosts: 3 }),
    moment("q-raycast", 100),
  ]);
  const [one, ...rest] = deskThreads(
    home,
    [joined],
    new Map([["q-payments", "d:q-raycast/x"]]),
  ).threads;
  expect(rest).toHaveLength(0);
  expect(one!.id).toBe("t-native");
  expect(one!.title).toBe("raycast pro");
  expect(one!.moments.map((m) => [m.id, m.from, m.contacted])).toEqual([
    ["q-raycast", null, 0],
    ["q-payments", { moment: "q-raycast", node: "d:q-raycast/x" }, 3],
  ]);
});

it("ignores moments Home does not draw and sources outside the thread", () => {
  const home = model([stripe()]);
  const view = deskThreads(home, [
    thread("t-a", [moment("q-payments", 5, { source_moment: "q-elsewhere" }), moment("q-gone", 1)]),
  ]).threads;
  expect(view.map((one) => one.moments.map((m) => [m.id, m.from]))).toEqual([
    [["q-payments", null]],
  ]);
});

it("shows a kept page's captured frame and drops a frame that is not native's", () => {
  const home = model([stripe()]);
  const frame = "zephium-media://localhost/desk/p/d/frame-1?v=3";
  const kept = (id: string, frame_ref: string | null) => ({
    id: id as never,
    title: id,
    host: "stripe.com",
    frame_ref,
    scroll: 0,
    opened_at: 1,
    pinned: false,
  });
  const [one] = deskThreads(home, [
    thread("t-a", [
      moment("q-payments", 1, {
        pages: [kept("page-1", frame), kept("page-2", "https://example.com/x.png")],
      }),
    ]),
  ]).threads;
  const pages = one!.moments[0]!.pages.filter((p) => p.id.startsWith("page-"));
  expect(pages.map((p) => [p.id, p.frame])).toEqual([
    ["page-1", frame],
    ["page-2", null],
  ]);
});

it("reads the desk's threads after a pause, merging a thread across pages; the newest read wins", async () => {
  vi.useFakeTimers();
  native.threads
    .mockResolvedValueOnce(page([thread("t-a", [moment("q-payments", 2)])], "q-payments"))
    .mockResolvedValueOnce(page([thread("t-a", [moment("q-raycast", 1)])]));
  follow("desk-a");
  const stale = follow("desk-a");
  expect(native.threads).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(250);
  stale();
  expect(native.threads).toHaveBeenNthCalledWith(1, "desk-a", null);
  expect(native.threads).toHaveBeenNthCalledWith(2, "desk-a", "q-payments");
  expect(nativeThreads("desk-a")?.[0]?.moments.map((m) => m.id)).toEqual([
    "q-payments",
    "q-raycast",
  ]);
  expect(nativeThreads("desk-b")).toBeNull();
});

it("keeps no threads when native refuses the read or answers for another desk", async () => {
  vi.useFakeTimers();
  native.threads.mockResolvedValueOnce({ ok: false, refusal: "unavailable" });
  follow("desk-a");
  await vi.advanceTimersByTimeAsync(250);
  expect(nativeThreads("desk-a")).toBeNull();
  native.threads.mockResolvedValueOnce({
    ok: true,
    value: { kind: "threads", view: { ...page([]).value.view, desk: "desk-b" } },
  });
  follow("desk-a");
  await vi.advanceTimersByTimeAsync(250);
  expect(nativeThreads("desk-a")).toBeNull();
});

it("reads the ledger from native and drops malformed rows", async () => {
  native.momentLedger.mockResolvedValueOnce({
    ok: true,
    value: {
      kind: "moment_ledger",
      contacts: [
        { host: "duckduckgo.com", kind: "engine" },
        { host: "stripe.com", kind: "cookieless_read" },
        { host: "", kind: "engine" },
        { host: "evil.example", kind: "cookies" },
      ],
    },
  });
  expect(await threadCommands.momentLedger("desk-a", "q-payments")).toEqual({
    ok: true,
    value: [
      { host: "duckduckgo.com", kind: "engine" },
      { host: "stripe.com", kind: "cookieless_read" },
    ],
  });
  expect(native.momentLedger).toHaveBeenCalledWith("desk-a", "q-payments");
  native.momentLedger.mockResolvedValueOnce({ ok: false, refusal: "unavailable" });
  expect(await threadCommands.momentLedger("desk-a", "q-unknown")).toEqual({ ok: false });
  native.splitMoment.mockResolvedValueOnce({ ok: false, refusal: "busy" });
  expect(await threadCommands.split("desk-a", "q-raycast")).toEqual({ ok: false });
});
