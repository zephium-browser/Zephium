import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { installNativeAgentSessions } from "$features/agents";
import { agentSession } from "$shared/testing/agent-sessions";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { spaceFixture } from "$shared/testing/fixtures";
import { workSession } from "$domain/work";
import { emitNativeEvent } from "$shared/testing/native-events";
import type {
  commands,
  HomeDeskV1,
  WorkEnvironmentSnapshot,
  WorkResponseV1_Serialize,
} from "$shared/ipc/bindings";
import type { Wire } from "$shared/testing/home-wire";
import Shell from "../Shell.svelte";
import {
  deskSnapshot,
  disposeDeskShell,
  initDeskShell,
  objectiveProjection,
  projectDesk,
  switchToAgent,
} from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const profile = "profile-a";
const space = "space-a";
const native = vi.hoisted(() => ({
  start: vi.fn<typeof commands.agentsStart>(),
  call: vi.fn<typeof commands.workCall>(),
  home: null as HomeDeskV1 | null,
  searches: [] as Wire[],
  deskAgent: vi.fn<typeof commands.deskAgentCall>(async () => ({
    kind: "refused",
    refusal: "model",
  })),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  const { snapshot } = await import("$shared/testing/home-wire");
  const { codexProvider, agentCapabilities } = await import("$shared/testing/agent-sessions");
  return mockDeskBindings({
    agentsProviders: async () => ({ status: "ok", data: [codexProvider] }),
    agentsLaunchOptions: async () => ({ status: "ok", data: agentCapabilities }),
    agentsDefaultFolder: async () => ({ status: "ok", data: null }),
    agentsSessions: async () => ({ status: "ok", data: [] }),
    agentsNeeds: async () => ({ status: "ok", data: [] }),
    agentsFocus: async () => ({ status: "ok", data: { items: [], cursor: null } }),
    agentsStart: native.start,
    chromeModal: async () => {},
    homeSnapshot: async () => ({ ...snapshot(native.searches), desk: native.home }),
    deskAgentCall: native.deskAgent,
    workCall: native.call,
  });
});
afterEach(() => {
  disposeDeskShell();
  native.home = null;
  native.searches = [];
  vi.restoreAllMocks();
  native.call.mockReset();
  native.start.mockReset();
  native.deskAgent.mockClear();
});

function deskWithLink(id: string, title: string): WorkEnvironmentSnapshot {
  return {
    version: 1,
    id,
    profile,
    space,
    title,
    lifecycle: "active",
    revision: "1",
    areas: [],
    elements: [
      {
        id: `${id}-link`,
        area: null,
        reference: { kind: "link", url: "https://example.com/", title },
      },
    ],
    view: {
      revision: "1",
      x: 40,
      y: 40,
      zoom_milli: 1000,
      placements: [{ element: `${id}-link`, x: 60, y: 120, width: 240, height: 130 }],
    },
  };
}

test("the confirmed desk fills the canvas slot, switches without stale cards, and keeps the field", async () => {
  await initDeskShell();
  await page.viewport(1440, 900);
  let finish: ((value: WorkResponseV1_Serialize) => void) | undefined;
  const first = mockDeskEnvironment(deskWithLink("first", "First desk card"));
  const late = deskWithLink("second", "Late desk card");
  const third = mockDeskEnvironment(deskWithLink("third", "Third desk card"));
  const readSelected = vi.fn();
  native.call.mockImplementation((owner, call) => {
    if (call.kind === "environment" && call.request.kind === "read_selected") {
      readSelected(owner, call.request);
      if (call.request.id === late.id) return new Promise((resolve) => (finish = resolve));
      if (call.request.id === "third") return third(owner, call);
    }
    return first(owner, call);
  });
  const fixture = await import("$shared/testing/home-scenes");
  native.searches = fixture.todayWire();
  native.home = {
    id: "first",
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
    summary: {
      id: "first",
      space,
      title: "First",
      lifecycle: "active",
      revision: "1",
      name: null,
      requests: [],
      touched_ms: "0",
      opened_ms: "0",
      searches: native.searches.length,
      pages: 0,
      pictures: 0,
      empty: false,
    },
  };
  projectDesk(801, "first", profile, space);
  const screen = await render(Shell);
  await expect.element(screen.getByText("First desk card", { exact: true }).first()).toBeVisible();
  expect(readSelected.mock.calls[0]).toEqual([profile, { kind: "read_selected", id: "first" }]);
  await expect
    .poll(() => screen.container.querySelector(".work-canvas .search-node"))
    .not.toBeNull();
  for (const width of [780, 1440]) {
    await page.viewport(width, 900);
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await page.screenshot({
        path: `../../../../../target/desk-look/one-desk-${theme}-${width}.png`,
      });
    }
  }
  projectDesk(802, "second", profile, space);
  await expect.poll(() => finish).toBeDefined();
  await expect
    .element(screen.getByText("First desk card", { exact: true }))
    .not.toBeInTheDocument();
  projectDesk(803, "third", profile, space);
  await expect.element(screen.getByText("Third desk card", { exact: true }).first()).toBeVisible();
  finish?.({
    version: 1,
    profile,
    reply: { kind: "environment", reply: { kind: "snapshot", snapshot: late } },
  });
  await new Promise<void>((done) => requestAnimationFrame(() => done()));
  await expect.element(screen.getByText("Late desk card", { exact: true })).not.toBeInTheDocument();
  await userEvent.keyboard("{Escape}");
  const search = screen.getByRole("combobox", {
    name: "Search the web or enter an address",
    exact: true,
  });
  (search.element() as HTMLInputElement).blur();
  emitNativeEvent("uiCommand", "browser.work");
  await new Promise<void>((done) => requestAnimationFrame(() => done()));
  expect(surface.currentPage()).toBeNull();
  emitNativeEvent("uiCommand", "desk.focus-field");
  await expect.element(search).toHaveFocus();
  const requests = native.call.mock.calls.flatMap(([, call]) =>
    call.kind === "environment" ? [call.request.kind] : [],
  );
  expect(
    requests.every((kind) => ["read_selected", "composer_read", "checkpoint"].includes(kind)),
  ).toBe(true);
  await screen.unmount();
});

test("the top Agent field attaches its objective and starts Work on the selected desk", async () => {
  await initDeskShell();
  await page.viewport(1200, 800);
  const owner = "agent-field-profile";
  const desk = "agent-field-desk";
  const objective = "agent-field-objective";
  const task = workSession(owner);
  vi.spyOn(task, "start").mockResolvedValue();
  vi.spyOn(task, "open").mockResolvedValue(true);
  const create = vi.spyOn(task, "create").mockImplementation(async (text) => {
    task.selected = objective;
    const projection = objectiveProjection(owner, text);
    task.projection = { ...projection, work: { ...projection.work, id: objective } };
    return true;
  });
  const begin = vi.spyOn(task.operations, "begin").mockImplementation(async (input) => ({
    id: "operation",
    input,
    state: { kind: "pending", work: objective },
  }));
  native.call.mockImplementation(
    mockDeskEnvironment({ ...deskSnapshot("", undefined, owner), id: desk }, (edit) => {
      expect(edit).toMatchObject({ kind: "add", reference: { kind: "objective", objective } });
      if (edit.kind !== "add") throw new Error("Expected the objective to be attached");
      return { elements: [{ id: "objective-card", area: null, reference: edit.reference }] };
    }),
  );
  projectDesk(804, desk, owner, space);
  const screen = await render(Shell);
  const field = await switchToAgent(screen);
  await field.fill("Compare quiet keyboards");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => begin.mock.calls.at(-1))
    .toEqual([
      expect.objectContaining({
        kind: "run",
        command: expect.objectContaining({ work: objective }),
      }),
      desk,
    ]);
  expect(create).toHaveBeenCalledWith("Compare quiet keyboards", expect.any(String));
  expect(native.deskAgent.mock.calls.some(([intent]) => intent.kind === "ask")).toBe(false);
  expect(screen.container.querySelector(".bar-dock textarea")).toBeNull();
  await screen.unmount();
  task.dispose();
});

test("New Agent Session keeps the desk and opens the admitted session in the centre", async () => {
  await initDeskShell();
  const desk = deskSnapshot("My desk");
  native.call.mockImplementation(mockDeskEnvironment(desk));
  projectDesk(905, desk.id, profile, space);
  const uninstall = installNativeAgentSessions();
  const screen = await render(Shell);
  try {
    emitNativeEvent("uiCommand", "desk.agent.start");
    const sheet = screen.getByRole("dialog", { name: "New coding session" });
    await expect.element(sheet).toBeVisible();
    native.start.mockResolvedValueOnce({ status: "error", error: "unavailable" });
    const start = sheet.getByRole("button", { name: "Start session" });
    await start.click();
    await expect.element(sheet.getByRole("alert")).toBeVisible();
    native.start.mockResolvedValueOnce({ status: "ok", data: { session: agentSession.session } });
    await start.click();
    await expect.element(screen.getByRole("dialog", { name: "Agent session" })).toBeVisible();
    expect(native.start).toHaveBeenLastCalledWith(expect.objectContaining({ space, task: null }));
    window.dispatchEvent(
      new CustomEvent("zephium:agent-sessions-changed", {
        detail: { space, sessions: [agentSession] },
      }),
    );
    await expect
      .element(screen.getByText(agentSession.title, { exact: true }).first())
      .toBeVisible();
    await expect.element(sheet).not.toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await expect
      .element(screen.getByRole("dialog", { name: "Agent session" }))
      .not.toBeInTheDocument();
    expect(surface.currentPage()).toBeNull();
  } finally {
    await screen.unmount();
    uninstall();
  }
});

test("back from a full History page the desk is read once native has taken the page down", async () => {
  await initDeskShell();
  const desk = deskWithLink("desk", "Desk after History");
  const environment = mockDeskEnvironment(desk);
  // Native refuses the desk read while its page is still in front.
  let pageInFront = false;
  native.call.mockImplementation(async (owner, call) => {
    if (call.kind === "environment" && call.request.kind === "read_selected") {
      if (pageInFront)
        return { version: 1, profile: owner, reply: { kind: "error", error: "not_found" } };
    }
    return environment(owner, call);
  });
  projectDesk(811, desk.id, profile, space);
  const screen = await render(Shell);
  await expect
    .element(screen.getByText("Desk after History", { exact: true }).first())
    .toBeVisible();
  pageInFront = true;
  emitNativeEvent("uiCommand", "browser.history");
  expect(surface.currentPage()).toBe("history");
  await expect
    .element(screen.getByText("Desk after History", { exact: true }))
    .not.toBeInTheDocument();
  // The chrome restores Browse first; native confirms the page is gone after.
  const tab = tabs.activeTab()!;
  emitNativeEvent("browserReturn", {
    projection_revision: tab.projection_revision,
    profile: { id: profile, name: "Personal", kind: "default" },
    spaces: [spaceFixture(space, "Personal")],
    active_space_id: space,
    selected_desk_id: desk.id,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
    home: true,
  });
  expect(surface.currentPage()).toBeNull();
  await new Promise((done) => setTimeout(done, 100));
  pageInFront = false;
  emitNativeEvent("uiCommand", "browser.return");
  await expect
    .element(screen.getByText("Desk after History", { exact: true }).first())
    .toBeVisible();
  expect(screen.container.querySelector(".canvas-top .status")).toBeNull();
  await screen.unmount();
});

test("desk single keys stay with the field until the desk itself is pressed", async () => {
  await initDeskShell();
  await page.viewport(1200, 800);
  native.call.mockImplementation(mockDeskEnvironment(deskWithLink("desk", "Keyed desk card")));
  projectDesk(812, "desk", profile, space);
  const screen = await render(Shell);
  await expect.element(screen.getByText("Keyed desk card", { exact: true }).first()).toBeVisible();
  // A opens the island's Add menu.
  const attach = () => document.querySelector('[role="menu"][data-state="open"]');
  const search = screen.getByRole("combobox", {
    name: "Search the web or enter an address",
    exact: true,
  });
  const press = (target: Element) =>
    target.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, composed: true }));
  // The field was pressed, but focus did not stay in it: the words are still the field's.
  press(search.element());
  (search.element() as HTMLInputElement).blur();
  await userEvent.keyboard("about");
  await new Promise<void>((done) => requestAnimationFrame(() => done()));
  expect(attach()).toBeNull();
  const canvas = screen.container.querySelector(".work-canvas")!;
  press(canvas);
  await userEvent.keyboard("a");
  await expect.poll(attach).not.toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.poll(attach).toBeNull();
  // The window going inactive hands the keys back until the desk is pressed again.
  press(canvas);
  window.dispatchEvent(new FocusEvent("blur"));
  await userEvent.keyboard("a");
  await new Promise<void>((done) => requestAnimationFrame(() => done()));
  expect(attach()).toBeNull();
  await screen.unmount();
});

test("a new desk opens straight to rest, and a desk with work never rests while it is read or when it cannot be", async () => {
  await initDeskShell();
  await page.viewport(1440, 900);
  const empty = (id: string): WorkEnvironmentSnapshot => ({
    ...deskWithLink(id, ""),
    elements: [],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  });
  const desks = new Map([
    ["first", mockDeskEnvironment(deskWithLink("first", "First desk card"))],
    ["fresh", mockDeskEnvironment(empty("fresh"))],
    ["held", mockDeskEnvironment(deskWithLink("held", "Held desk card"))],
  ]);
  let release: (() => void) | undefined;
  native.call.mockImplementation(async (owner, call) => {
    const id =
      call.kind === "environment" && "id" in call.request ? call.request.id : (current ?? "first");
    if (call.kind === "environment" && call.request.kind === "read_selected") {
      if (id === "broken")
        return { version: 1, profile: owner, reply: { kind: "error", error: "unavailable" } };
      if (id === "held") await new Promise<void>((done) => (release = done));
    }
    return desks.get(String(id))!(owner, call);
  });
  let current: string | null = "first";
  const fixture = await import("$shared/testing/home-scenes");
  native.searches = fixture.todayWire();
  const homeOf = (id: string): HomeDeskV1 => ({
    id,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  });
  native.home = homeOf("first");
  projectDesk(1501, "first", profile, space);
  const screen = await render(Shell);
  await expect.element(screen.getByText("First desk card", { exact: true }).first()).toBeVisible();
  const rest = () => screen.container.querySelector(".desk .rest");
  const failed = () => screen.container.querySelector("[role='alert']");
  expect(rest()).toBeNull();

  // Made from the left side: its button keeps the focus, and the searches are already read
  // when the new desk mounts.
  document.querySelector<HTMLElement>(".browser-sidebar button")!.focus();
  current = "fresh";
  native.searches = [];
  native.home = homeOf("fresh");
  projectDesk(1502, "fresh", profile, space);
  await expect.poll(rest, { timeout: 5000 }).not.toBeNull();
  expect(failed()).toBeNull();
  await expect.poll(() => screen.container.querySelector("[data-island]")).not.toBeNull();
  await expect.poll(() => screen.container.querySelector(".field .strip")).not.toBeNull();

  current = "held";
  native.searches = fixture.todayWire();
  native.home = homeOf("held");
  projectDesk(1503, "held", profile, space);
  await expect.poll(() => release).toBeDefined();
  await new Promise((done) => setTimeout(done, 600));
  expect(rest()).toBeNull();
  release!();
  await expect.element(screen.getByText("Held desk card", { exact: true }).first()).toBeVisible();
  expect(rest()).toBeNull();
  expect(failed()).toBeNull();

  current = "broken";
  native.home = homeOf("broken");
  projectDesk(1504, "broken", profile, space);
  await expect
    .element(
      screen.getByText("This didn't go through. Refresh to see the latest.", { exact: true }),
    )
    .toBeVisible();
  expect(rest()).toBeNull();
  await screen.unmount();
});

test("the zoom steps go once the pointer leaves or rests, even after one was clicked", async () => {
  await initDeskShell();
  await page.viewport(1280, 800);
  native.call.mockImplementation(mockDeskEnvironment(deskWithLink("zoom", "Zoom desk card")));
  projectDesk(1601, "zoom", profile, space);
  const screen = await render(Shell);
  await expect.element(screen.getByText("Zoom desk card", { exact: true }).first()).toBeVisible();
  const pad = () => screen.container.querySelector<HTMLElement>(".zoom-pad")!;
  await expect.poll(() => screen.container.querySelector(".zoom-pad")).not.toBeNull();
  expect(getComputedStyle(pad()).opacity).toBe("0");
  await userEvent.hover(screen.container.querySelector<HTMLElement>("[data-work-zoom-slot]")!);
  await expect.poll(() => getComputedStyle(pad()).opacity).toBe("1");
  await userEvent.click(screen.getByRole("button", { name: "Zoom in" }));
  await userEvent.hover(screen.getByText("Zoom desk card", { exact: true }).first());
  await expect.poll(() => getComputedStyle(pad()).opacity).toBe("0");
  expect(getComputedStyle(pad()).pointerEvents).toBe("none");
  // A pointer left resting on the level: the steps go after a moment, never staying over the desk.
  await userEvent.hover(screen.container.querySelector<HTMLElement>("[data-work-zoom-slot]")!);
  await expect.poll(() => getComputedStyle(pad()).opacity).toBe("1");
  await expect.poll(() => getComputedStyle(pad()).opacity, { timeout: 5000 }).toBe("0");
  await screen.unmount();
});
