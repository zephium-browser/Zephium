import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { DeskIntentV1 } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { tabs } from "$domain/tabs";
import DeskList from "../components/DeskList.svelte";

const live = vi.hoisted(() => ({
  elsewhere: [] as { desk: string; name: string; working: number; waiting: number }[],
  requests: [] as { state: string }[],
  sessions: [] as unknown[],
  needs: [] as { session: string }[],
  space: "space-a" as string | null,
  opened: [] as string[],
}));
vi.mock("$domain/desk-agents", () => ({
  deskAgents: {
    get current() {
      return { elsewhere: live.elsewhere, requests: live.requests, driving: [] };
    },
  },
}));
vi.mock("$domain/agent-sessions", () => ({
  agentSessions: {
    scope: () => (live.space ? { profile: "profile-a", space: live.space } : null),
    bySpace: () => live.sessions,
    needs: () => live.needs,
  },
  openCodingSession: (id: string) => live.opened.push(id),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsBootstrap: async () => {}, tabsOpen: async () => ({}) as never });
});

let projection = 100;
const calls: DeskIntentV1[] = [];
const SEEDS = [
  { title: "Lisbon in March", ago: 0 },
  { title: "Standing desks", ago: 3_600_000 },
  { title: "Kitchen", ago: 86_400_000 },
];

function session(id: string, title: string, state: string, startedAt: string | null) {
  return {
    session: id,
    title,
    provider: { kind: "claude", label: "Claude Code", acp_agent: null },
    state: { kind: state },
    started_at: startedAt,
  };
}

const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();

async function mount(busy: (ids: string[]) => void = () => {}) {
  const scene = deskScene(SEEDS, [], { space: "space-a" });
  const roster = await scene.call({ kind: "list", after: null, limit: 8 });
  if (roster.kind !== "listed") throw new Error("no desks");
  busy(roster.desks.map((desk) => desk.id));
  desks.connect({
    call: async (intent) => {
      calls.push(intent);
      return scene.call(intent) as never;
    },
  });
  await tabs.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes: [],
    tabs: [tabFixture({ id: "home", title: "New Tab", url: null, home: true })],
    active: "home",
    split_group: null,
    home: true,
    selected_desk_id: roster.selected,
  });
  desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
  const column = document.createElement("div");
  column.style.cssText = "inline-size:280px";
  document.body.append(column);
  render(DeskList, { target: column, props: { onSelect: vi.fn(), onclose: vi.fn() } });
  await expect.poll(() => desks.ready).toBe(true);
}

const working = () =>
  [...document.querySelectorAll<HTMLElement>(".working .rows > li > button:not(.more)")].map(
    (row) => row.getAttribute("aria-label"),
  );
const listed = () =>
  [...document.querySelectorAll<HTMLElement>(".desks .rows > li > button")].map(
    (row) => row.getAttribute("aria-label") ?? row.textContent?.trim(),
  );

afterEach(() => {
  Object.assign(live, {
    elsewhere: [],
    requests: [],
    sessions: [],
    needs: [],
    space: "space-a",
    opened: [],
  });
  desks.follow(null);
  desks.connect(null);
  tabs.dispose();
  calls.length = 0;
  document.body.replaceChildren();
});

test("nothing at work: no Working group at all", async () => {
  await mount();
  await expect.element(page.getByRole("button", { name: "Kitchen", exact: true })).toBeVisible();
  expect(document.querySelector(".working")).toBeNull();
  expect(page.getByRole("heading", { name: "Working" }).elements()).toHaveLength(0);
});

test("a waiting desk and running sessions lead in words, and the desk leaves Desks", async () => {
  await mount(([, standing]) => {
    live.elsewhere = [{ desk: standing ?? "", name: "Standing desks", working: 0, waiting: 1 }];
    live.sessions = [
      session("s-old", "Refactor the parser", "working", ago(42)),
      session("s-new", "Fix the login redirect", "working", ago(12)),
      session("s-done", "Write the changelog", "idle", ago(90)),
    ];
  });
  await expect.element(page.getByRole("heading", { name: "Working" })).toBeVisible();
  expect(working()).toEqual([
    "Standing desks, Needs you",
    "Fix the login redirect, Working 12m",
    "Refactor the parser, Working 42m",
  ]);
  expect(listed()).not.toContain("Standing desks");
  expect(listed()).toContain("Kitchen");
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    document.body.style.background = "var(--color-sidebar, var(--color-page))";
    await new Promise((done) => setTimeout(done, 300));
    await page.screenshot({
      path: `../../../../../target/look/code/working-${theme}.png`,
      element: document.querySelector<HTMLElement>(".working")!,
    });
  }
  delete document.documentElement.dataset.theme;

  await page.getByRole("button", { name: /^Fix the login redirect/ }).click();
  expect(live.opened).toEqual(["s-new"]);
  await page.getByRole("button", { name: /^Standing desks/ }).click();
  await expect.poll(() => calls.filter((intent) => intent.kind === "open")).toHaveLength(1);
});

test("the desk in front stays in Desks and says its state on its own row", async () => {
  await mount(([lisbon]) => {
    live.elsewhere = [{ desk: lisbon ?? "", name: "Lisbon in March", working: 1, waiting: 0 }];
    live.requests = [{ state: "working" }];
  });
  await expect.element(page.getByRole("button", { name: "Kitchen", exact: true })).toBeVisible();
  expect(document.querySelector(".working")).toBeNull();
  expect(document.querySelector(".desks .state")?.textContent).toBe("Working");
});

test("a session asking for the person, or with no readable start, still reads plainly", async () => {
  await mount(() => {
    live.sessions = [
      session("s-ask", "Deploy preview", "idle", ago(5)),
      session("s-odd", "Port the tests", "working", "not a time"),
    ];
    live.needs = [{ session: "s-ask" }];
  });
  await expect.element(page.getByRole("heading", { name: "Working" })).toBeVisible();
  expect(working()).toEqual(["Deploy preview, Needs you", "Port the tests, Working"]);
});

test("sessions of another Space never show here", async () => {
  await mount(() => {
    live.space = "space-b";
    live.sessions = [session("s-1", "Elsewhere", "working", ago(3))];
  });
  await expect.element(page.getByRole("button", { name: "Kitchen", exact: true })).toBeVisible();
  expect(document.querySelector(".working")).toBeNull();
});

test("past six rows the rest wait behind Show all", async () => {
  await mount(() => {
    live.sessions = Array.from({ length: 8 }, (_, at) =>
      session(`s-${at}`, `Session ${at + 1}`, "working", ago(at + 2)),
    );
  });
  await expect.element(page.getByRole("heading", { name: "Working" })).toBeVisible();
  expect(working()).toHaveLength(6);
  const more = page.getByRole("button", { name: "Show all 8" });
  await expect.element(more).toHaveAttribute("aria-expanded", "false");
  await more.click();
  await expect.poll(() => working()).toHaveLength(8);
  await expect
    .element(page.getByRole("button", { name: "Show fewer" }))
    .toHaveAttribute("aria-expanded", "true");
});
