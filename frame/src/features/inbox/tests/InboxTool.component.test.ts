import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { InboxCallV1, InboxItem_Serialize as InboxItem } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { allow, deny, dismiss, item, sections } from "./fixtures";

const host = vi.hoisted(() => ({
  inbox: null as null | ((call: InboxCallV1) => Promise<unknown>),
  tasksOn: true,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ inboxCall: (_profile, call) => host.inbox!(call) as never });
});
vi.mock("$domain/preferences", async (original) => {
  const real = await original<typeof import("$domain/preferences")>();
  return {
    ...real,
    preferences: { ...real.preferences, enabled: () => host.tasksOn },
  };
});

const { InboxSession } = await import("$domain/inbox");
const { default: InboxTool } = await import("../components/InboxTool.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
let shown: InboxItem[];
let calls: InboxCallV1[];
let answer: (call: Extract<InboxCallV1, { kind: "answer" }>) => Promise<unknown>;
let session: InstanceType<typeof InboxSession> | null = null;

const counts = () => ({
  needs_you: shown.filter((one) => one.kind === "needs_you").length,
  results: shown.filter((one) => one.kind === "result").length,
  updates: 0,
  captures: shown.filter((one) => one.kind === "capture").length,
});

beforeEach(() => {
  calls = [];
  host.tasksOn = true;
  answer = async (call) => ({ kind: "answered", item: call.item, outcome: { kind: "applied" } });
  host.inbox = async (call) => {
    calls.push(call);
    if (call.kind === "page")
      return { kind: "page", sections: sections(shown), counts: counts(), next: null };
    if (call.kind === "answer") return answer(call);
    if (call.kind === "preview")
      return {
        kind: "preview",
        plan: {
          apply: call.scope.map((id) => [id, "allow"]),
          leave: [],
          separately: [],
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

afterEach(() => {
  session?.dispose();
  session = null;
  document.body.replaceChildren();
});

async function mount(items: InboxItem[]) {
  shown = items;
  await page.viewport(400, 800);
  session = new InboxSession(profile);
  await session.start();
  return render(InboxTool, { session, profile });
}

/** Native says the Inbox changed; the page is read again. */
function changed() {
  emitNativeEvent("systemChanged", { profile, topics: ["inbox"], counts: counts(), today: null });
}

const group = { kind: "session" as const, session: "s" };

test("Needs you comes first; a group is one line that opens in place", async () => {
  await mount([
    item({ live: "a" }, { title: "Run the tests?", group }),
    item({ live: "b" }, { title: "Edit two files?", group }),
    item(
      { durable: "r" },
      {
        kind: "result",
        source: { kind: "system" },
        title: "Release notes drafted",
        options: [dismiss],
      },
    ),
    item(
      { task: "t" },
      {
        kind: "capture",
        source: { kind: "you" },
        task: "t",
        title: "Call the dentist",
        options: [dismiss],
      },
    ),
  ]);
  const headings = page.getByRole("heading", { level: 3 });
  await expect.element(headings.first()).toHaveTextContent("Needs you");
  // Results stay folded to their heading; captures are sorted in Tasks' Inbox.
  expect(
    headings.elements().map((one) => one.textContent?.trim().replace(/\s*\d+\s*$/u, "")),
  ).toEqual(["Needs you", "Results"]);
  expect(page.getByRole("heading", { name: "Release notes drafted" }).query()).toBeNull();
  expect(page.getByText("Call the dentist").query()).toBeNull();
  await expect.element(page.getByRole("heading", { name: "Codex asks 2 things" })).toBeVisible();
  expect(page.getByRole("heading", { name: "Run the tests?" }).query()).toBeNull();
  await page.getByRole("button", { name: "Show all" }).click();
  await expect.element(page.getByRole("heading", { name: "Run the tests?" })).toBeVisible();
  await expect.element(page.getByRole("button", { name: "Allow all once" })).toBeVisible();
});

test("one click answers: Sending… while native works, then the item leaves", async () => {
  let release!: () => void;
  answer = (call) =>
    new Promise((resolve) => {
      release = () => resolve({ kind: "answered", item: call.item, outcome: { kind: "applied" } });
    });
  await mount([
    item(
      { live: "a" },
      {
        recommendation: { option: "allow", reason: "Reads only in the task folder", by: "system" },
      },
    ),
  ]);
  await expect
    .element(page.getByText("Recommended: Allow once. Reads only in the task folder"))
    .toBeVisible();
  await page.getByRole("button", { name: "Allow once" }).click();
  await expect.element(page.getByText("Sending…")).toBeVisible();
  await expect.element(page.getByRole("button", { name: "Deny" })).toBeDisabled();
  expect(calls.filter((call) => call.kind === "answer")).toMatchObject([
    { item: { live: "a" }, generation: "1", option: "allow" },
  ]);
  shown = [];
  release();
  changed();
  await expect.element(page.getByText("Sent to Codex")).toBeVisible();
  await expect.element(page.getByText("Nothing needs you right now.")).toBeVisible();
});

test("a refused answer stays with its reason", async () => {
  answer = async () => ({ kind: "error", error: { kind: "unavailable" } });
  await mount([item({ live: "a" })]);
  await page.getByRole("button", { name: "Deny" }).click();
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("Zephium couldn’t do this right now.");
  await expect.element(page.getByRole("button", { name: "Deny" })).toBeEnabled();
});

test("E dismisses with Undo; Undo keeps it and nothing is sent", async () => {
  await mount([
    item(
      { durable: "r" },
      {
        kind: "result",
        source: { kind: "system" },
        title: "Weekly review ready",
        options: [dismiss],
      },
    ),
  ]);
  await page.getByRole("button", { name: /^Results/u }).click();
  await expect.element(page.getByRole("heading", { name: "Weekly review ready" })).toBeVisible();
  await userEvent.keyboard("e");
  await expect.element(page.getByText("Dismissing")).toBeVisible();
  expect(page.getByRole("heading", { name: "Weekly review ready" }).query()).toBeNull();
  await page.getByRole("button", { name: "Undo" }).click();
  await expect.element(page.getByRole("heading", { name: "Weekly review ready" })).toBeVisible();
  expect(calls.some((call) => call.kind === "answer")).toBe(false);
});

test("j moves the cursor and a number answers the focused item", async () => {
  await mount([item({ live: "a" }, { title: "First" }), item({ live: "b" }, { title: "Second" })]);
  await expect.element(page.getByRole("heading", { name: "First" })).toBeVisible();
  await userEvent.keyboard("j");
  await expect.element(page.getByRole("article", { name: "Second" })).toHaveFocus();
  await userEvent.keyboard("2");
  await vi.waitFor(() =>
    expect(calls.filter((call) => call.kind === "answer")).toMatchObject([
      { item: { live: "b" }, option: "deny" },
    ]),
  );
});

test("the typed line previews what it would do and Enter applies it", async () => {
  await mount(["a", "b", "c", "d"].map((id) => item({ live: id }, { title: id.toUpperCase() })));
  await userEvent.keyboard("/");
  const line = page.getByRole("textbox", { name: "Answer several at once" });
  await expect.element(line).toHaveFocus();
  await userEvent.keyboard("yes to all");
  await expect.element(page.getByText("Allow once 4")).toBeVisible();
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(calls.find((call) => call.kind === "apply_batch")).toMatchObject({
      generations: [
        [{ live: "a" }, "1"],
        [{ live: "b" }, "1"],
        [{ live: "c" }, "1"],
        [{ live: "d" }, "1"],
      ],
    }),
  );
  await expect.element(page.getByText("4 answered")).toBeVisible();
});

test("empty says so, and with the task layer off only Needs you shows", async () => {
  const screen = await mount([]);
  await expect.element(page.getByText("Nothing needs you right now.")).toBeVisible();
  screen.unmount();
  session?.dispose();
  host.tasksOn = false;
  await mount([
    item({ live: "a" }, { title: "Allow the command?", options: [allow, deny] }),
    item(
      { task: "t" },
      {
        kind: "capture",
        source: { kind: "you" },
        task: "t",
        title: "Call the dentist",
        options: [dismiss],
      },
    ),
  ]);
  await expect.element(page.getByRole("heading", { name: "Allow the command?" })).toBeVisible();
  expect(page.getByRole("heading", { name: "Call the dentist" }).query()).toBeNull();
  expect(page.getByRole("heading", { name: "Captures" }).query()).toBeNull();
});

test("a tool asking to connect reads as one plain question, and one item needs no line", async () => {
  const pair = {
    ...allow,
    id: "Command line",
    label: { text: "Command line" },
    class: "neutral" as const,
    effect: {
      kind: "control_pair" as const,
      id: "c",
      answer: {
        kind: "allow" as const,
        preset: "command_line" as const,
        browser_access: false,
        ask_start_stop: false,
      },
    },
  };
  const refuse = {
    ...deny,
    effect: { kind: "control_pair" as const, id: "c", answer: { kind: "deny" as const } },
  };
  await mount([
    item(
      { live: "control:c" },
      {
        title: "zephium",
        detail: "timeout",
        untrusted: true,
        source: { kind: "control", client: "zephium" },
        options: [pair, refuse],
      },
    ),
  ]);
  await expect
    .element(page.getByRole("heading", { name: "Allow the command line to use Zephium?" }))
    .toBeVisible();
  await expect.element(page.getByRole("button", { name: "Allow", exact: true })).toBeVisible();
  await expect.element(page.getByRole("button", { name: "Deny", exact: true })).toBeVisible();
  expect(document.body.textContent).not.toContain("timeout");
  await expect
    .element(page.getByRole("textbox", { name: "Answer several at once" }))
    .not.toBeInTheDocument();
});

test("at the head of Tasks only what waits on you shows, and nothing while none does", async () => {
  shown = [
    item({ live: "a" }, { title: "Run the tests?" }),
    item(
      { task: "t" },
      {
        kind: "capture",
        source: { kind: "you" },
        task: "t",
        title: "Call the dentist",
        options: [dismiss],
      },
    ),
  ];
  await page.viewport(400, 800);
  session = new InboxSession(profile);
  await session.start();
  const screen = await render(InboxTool, { session, profile, embedded: true });
  const headings = page.getByRole("heading", { level: 3 });
  await expect.element(headings.first()).toHaveTextContent("Waiting on you 1");
  expect(headings.elements()).toHaveLength(1);
  await expect.element(page.getByText("Call the dentist")).not.toBeInTheDocument();
  await screen.unmount();
  session.dispose();

  shown = [];
  session = new InboxSession(profile);
  await session.start();
  render(InboxTool, { session, profile, embedded: true });
  await expect.poll(() => calls.some((call) => call.kind === "page")).toBe(true);
  expect(document.querySelector(".inbox")?.textContent?.trim()).toBe("");
  expect(document.querySelector('[role="status"], [role="alert"]')).toBeNull();
});

test("a coding agent's question opens its session from Needs you", async () => {
  const { agentSessions } = await import("$domain/agent-sessions");
  const { agentScope, agentSession } = await import("$shared/testing/agent-sessions");
  const uninstall = agentSessions.install(
    {
      subscribe: (_scope: unknown, receive: { sessions: (event: unknown) => void }) => {
        receive.sessions({ space: agentScope.space, sessions: [agentSession] });
        return () => {};
      },
    } as never,
    () => agentScope,
  );
  const revealed: unknown[] = [];
  const listen = (event: Event) => revealed.push((event as CustomEvent).detail);
  window.addEventListener("zephium:control-reveal", listen);
  try {
    const source = {
      kind: "agent" as const,
      session: agentSession.session,
      provider: { kind: "codex" as const, label: "Codex", acp_agent: null },
    };
    await mount([
      item({ live: `agent:${agentSession.session}:r` }, { source, detail: "pnpm test" }),
    ]);
    await expect.element(page.getByRole("heading", { name: "Run the tests?" })).toBeVisible();
    await page.getByRole("button", { name: "Open", exact: true }).click();
    expect(revealed).toEqual([
      { profile: agentScope.profile, space: agentScope.space, session: agentSession.session },
    ]);
  } finally {
    window.removeEventListener("zephium:control-reveal", listen);
    uninstall();
  }
});

test("a question from a session that is not here offers no Open", async () => {
  await mount([item({ live: "agent:gone:r" })]);
  await expect.element(page.getByRole("heading", { name: "Run the tests?" })).toBeVisible();
  expect(page.getByRole("button", { name: "Open", exact: true }).query()).toBeNull();
});
