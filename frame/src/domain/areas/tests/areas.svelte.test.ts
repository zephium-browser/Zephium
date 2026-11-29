import { beforeEach, expect, test, vi } from "vitest";
import type { AreaCallV1, AreaV1_Serialize as Area } from "$shared/ipc/bindings";
import type { eventHub } from "$shared/testing/event-hub";

const host = vi.hoisted(() => ({
  area: null as null | ((profile: string, call: AreaCallV1) => Promise<unknown>),
  hub: null as null | ReturnType<typeof eventHub<"systemChanged">>,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ areaCall: (profile, call) => host.area!(profile, call) as never });
});
vi.mock("$shared/ipc/native-events", async () => {
  const { eventHub } = await import("$shared/testing/event-hub");
  host.hub = eventHub("systemChanged");
  return { events: host.hub.events };
});

const { AreasSession } = await import("..");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

function area(space: string, revision = "1", text = ""): Area {
  return {
    space: { id: space, name: space, icon: null, color: 0, theme: null, tabs: 0, previews: [] },
    settings: {
      space,
      revision,
      rules: { text, start_on_ready: false, agent_mode: "ask", review_finished: false, allow: [] },
      connections: { repos: [], folders: [] },
      default_agent: null,
    },
    counts: { needs_you: 0, today: 0, open: 0 },
  };
}
const rules = (text: string) => ({ rules: { ...area("x").settings.rules, text } });

let stored: Map<string, Area>;
let calls: AreaCallV1[];
beforeEach(() => {
  stored = new Map([
    ["home", area("home")],
    ["work", area("work")],
  ]);
  calls = [];
  host.area = async (_owner, call) => {
    calls.push(call);
    if (call.kind === "list") return { kind: "areas", items: [...stored.values()] };
    if (call.kind === "get")
      return stored.has(call.space)
        ? { kind: "area", area: stored.get(call.space) }
        : { kind: "error", error: "not_found" };
    if (call.kind === "update") {
      const current = stored.get(call.space)!;
      if (current.settings.revision !== call.expected_revision)
        return { kind: "error", error: "conflict" };
      const next = area(call.space, String(Number(current.settings.revision) + 1), "applied");
      stored.set(call.space, next);
      return { kind: "applied", area: next };
    }
    return { kind: "error", error: "cancelled" };
  };
});

test("a malformed listing is refused, not drawn", async () => {
  host.area = async () => ({ kind: "areas", items: [{ space: { id: "x" } }] });
  const session = new AreasSession(profile);
  await session.start();
  expect(session.areas).toEqual([]);
  expect(session.error).toBe("unavailable");
  host.area = async () => ({ kind: "areas", items: [area("x", "not-a-number")] });
  await session.refresh();
  expect(session.areas).toEqual([]);
  session.dispose();
});

test("an update names the revision shown; a conflict reads the area again", async () => {
  const session = new AreasSession(profile);
  await session.start();
  expect(await session.update("home", [rules("Be brief")])).toMatchObject({ kind: "applied" });
  expect(session.find("home")!.settings.revision).toBe("2");
  expect(calls.at(-1)).toMatchObject({ kind: "update", expected_revision: "1" });

  // Changed elsewhere since it was read.
  stored.set("work", area("work", "5", "elsewhere"));
  expect(await session.update("work", [rules("Mine")])).toEqual({
    kind: "refused",
    error: "conflict",
  });
  expect(session.find("work")!.settings).toMatchObject({ revision: "5" });
  expect(session.find("work")!.settings.rules.text).toBe("elsewhere");
  session.dispose();
});

test("an unseen update is not refused, and an older area never replaces a newer one", async () => {
  const session = new AreasSession(profile);
  await session.start();
  host.area = async (_owner, call) =>
    call.kind === "update" ? new Promise(() => {}) : { kind: "area", area: area("home", "0") };
  vi.useFakeTimers();
  const pending = session.update("home", [rules("x")]);
  expect(session.saving("home")).toBe(true);
  await vi.advanceTimersByTimeAsync(10_000);
  vi.useRealTimers();
  expect(await pending).toEqual({ kind: "unknown" });
  await flush();
  expect(session.find("home")!.settings.revision).toBe("1");
  session.dispose();
});

test("areas are read again when native says areas or tasks changed, and only then", async () => {
  const session = new AreasSession(profile);
  await session.start();
  const lists = () => calls.filter((call) => call.kind === "list").length;
  const before = lists();
  host.hub!.emit("systemChanged", { profile, topics: ["inbox"] });
  host.hub!.emit("systemChanged", { profile: "other", topics: ["areas"] });
  await flush();
  expect(lists()).toBe(before);
  host.hub!.emit("systemChanged", { profile, topics: ["areas"] });
  host.hub!.emit("systemChanged", { profile, topics: ["tasks"] });
  await flush();
  await flush();
  expect(lists() - before).toBe(2);
  session.dispose();
});

test("a folder dialog dismissed is cancelled and connects nothing", async () => {
  const session = new AreasSession(profile);
  await session.start();
  expect(await session.pickFolder("home")).toEqual({ ok: false, error: "cancelled" });
  host.area = async () => ({
    kind: "folder",
    folder: { id: "f", path: "/Users/me/Code", name: "Code" },
  });
  expect(await session.pickFolder("home")).toMatchObject({ ok: true, folder: { id: "f" } });
  expect(calls.some((call) => call.kind === "update")).toBe(false);
  session.dispose();
});
