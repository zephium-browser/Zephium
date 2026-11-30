import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { AutomationCall, InboxCallV1 } from "$shared/ipc/bindings";
import type { eventHub } from "$shared/testing/event-hub";

const host = vi.hoisted(() => ({
  automation: null as null | ((call: AutomationCall) => Promise<unknown>),
  inbox: null as null | ((call: InboxCallV1) => Promise<unknown>),
  hub: null as null | ReturnType<typeof eventHub<"systemChanged">>,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    automationCall: (_profile, _area, call) => host.automation!(call) as never,
    inboxCall: (_profile, call) => host.inbox!(call) as never,
  });
});
vi.mock("$shared/ipc/native-events", async () => {
  const { eventHub } = await import("$shared/testing/event-hub");
  host.hub = eventHub("systemChanged");
  return { events: host.hub.events };
});

const { AutomationsSession, automationDraft, watchable, watchProposal } = await import("..");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const area = "01J9ZQ3V6Q4M8Y2K7T5R1N0AR1";
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
const record = (id: string, enabled = true) => ({
  id,
  area,
  owner: null,
  revision: 2,
  output: "out",
  created_at: "",
  updated_at: "",
  draft: {
    name: id,
    enabled,
    trigger: { version: "v1", trigger: { kind: "schedule", hour: 9, minute: 0, weekdays: [] } },
    recipe: { version: "v1", instruction: "Do it.", desk: "d" },
    location: "local",
    grants: [],
  },
});
const run = (automation: string, status: string) => ({
  id: `${automation}-run`,
  automation,
  started_at: "2026-11-30T09:00:00Z",
  finished_at: null,
  status,
  summary: { kind: "pending" },
  result_version: null,
  diff: null,
  error: null,
});

let items: unknown[];
let runs: Record<string, unknown[]>;
let calls: AutomationCall[];
let session: InstanceType<typeof AutomationsSession> | null;

beforeEach(() => {
  items = [record("a"), record("b", false), { id: 7 }];
  runs = { a: [run("a", "running")], b: [] };
  calls = [];
  session = null;
  host.inbox = async () => ({
    kind: "page",
    sections: [],
    counts: { needs_you: 0, results: 0, updates: 0, captures: 0 },
    next: null,
  });
  host.automation = async (call) => {
    calls.push(call);
    if (call.kind === "list") return { kind: "list", items, next: null };
    if (call.kind === "runs") return { kind: "runs", items: runs[call.id] ?? [], next: null };
    return { kind: "error", error: "invalid" };
  };
});

afterEach(() => session?.dispose());

test("lists the area's automations with their newest run, dropping malformed records", async () => {
  session = new AutomationsSession(profile, area);
  await session.start();
  expect(session.items.map((one) => one.id)).toEqual(["a", "b"]);
  expect(session.state(session.find("a")!)).toBe("running");
  expect(session.state(session.find("b")!)).toBe("paused");

  runs.a = [run("a", "waiting_on_you")];
  host.hub!.emit("systemChanged", { profile: "other", topics: ["automations"] });
  await flush();
  expect(session.state(session.find("a")!)).toBe("running");
  host.hub!.emit("systemChanged", { profile, topics: ["automations"] });
  await flush();
  await flush();
  expect(session.state(session.find("a")!)).toBe("waiting");
});

test("a refusal or an unknown reply is said, never shown as saved", async () => {
  session = new AutomationsSession(profile, area);
  await session.start();
  host.automation = async () => ({ kind: "error", error: "made_up" });
  expect(await session.setEnabled(session.find("a")!, false)).toEqual({
    ok: false,
    refusal: "unavailable",
  });
  host.automation = async () => ({ kind: "saved", automation: { id: 1 } });
  expect(await session.runNow(session.find("a")!)).toEqual({ ok: false, refusal: "unavailable" });
  host.automation = async () => ({ kind: "error", error: "cloud_unavailable" });
  const draft = { ...record("c").draft, location: "cloud" } as never;
  expect(await session.create(draft)).toEqual({ ok: false, refusal: "cloud_unavailable" });
});

test("a list native cannot answer leaves the error, not an empty list that looks real", async () => {
  host.automation = async () => {
    throw new Error("gone");
  };
  session = new AutomationsSession(profile, area);
  await session.start();
  expect(session.error).toBe("unavailable");
  expect(session.ready).toBe(true);
});

test("only an https page with a host is watchable", () => {
  expect(watchable("https://stripe.com/pricing#plans")).toBe("https://stripe.com/pricing");
  for (const raw of [
    "http://stripe.com",
    "https://localhost/",
    "https://user:pw@stripe.com/",
    "javascript:alert(1)",
    "https://stripe.com/a b",
    "",
  ])
    expect(watchable(raw)).toBeNull();
  expect(watchProposal("https://linear.app/", "", "Watch.").name).toBe("linear.app");
});

test("the stand-in draft reads a schedule or a page from the words", async () => {
  const weekly = await automationDraft("Every Friday at 4pm, gather what was new", area);
  expect(weekly).toMatchObject({
    name: "Every Friday at 4pm",
    trigger: { trigger: { kind: "schedule", hour: 16, minute: 0, weekdays: [5] } },
    recipe: { desk: "" },
    grants: [],
  });
  const page = await automationDraft("Tell me when https://stripe.com/pricing. changes", area);
  expect(page).toMatchObject({
    trigger: { trigger: { kind: "page_change", url: "https://stripe.com/pricing" } },
  });
  expect(
    await automationDraft("Each morning, summarise reviews", area, "Review summary"),
  ).toMatchObject({
    name: "Review summary",
    trigger: { trigger: { kind: "schedule", hour: 8, weekdays: [] } },
  });
  expect(await automationDraft("Weekdays at 25:00 check", area)).toMatchObject({
    trigger: { trigger: { hour: 9, weekdays: [1, 2, 3, 4, 5] } },
  });
  expect(await automationDraft("   ", area)).toBe("invalid");
});
