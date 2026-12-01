import { stage } from "$domain/work-environment";
import { deskTasks } from "$domain/desk-tasks";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { surface } from "$domain/surface";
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
  return mockDeskBindings({
    homeSnapshot: async () => ({ ...snapshot(native.searches), desk: native.home }),
    deskAgentCall: native.deskAgent,
    workCall: native.call,
  });
});
afterEach(() => {
  stage.showToday();
  disposeDeskShell();
  native.home = null;
  native.searches = [];
  vi.restoreAllMocks();
  native.call.mockReset();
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
    areas: [{ id: id + "-area", title: "Task" }],
    elements: [
      {
        id: `${id}-link`,
        area: id + "-area",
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
  const openTask = async (desk: string) => {
    const row = () => screen.container.querySelector(`[data-task-row="${desk}-area"]`);
    await expect.poll(row).not.toBeNull();
    await page.elementLocator(row()!).click();
  };
  await openTask("first");
  await expect.element(screen.getByText("First desk card", { exact: true }).first()).toBeVisible();
  expect(readSelected.mock.calls[0]).toEqual([profile, { kind: "read_selected", id: "first" }]);
  expect(screen.container.querySelector(".work-canvas .search-node")).toBeNull();
  projectDesk(802, "second", profile, space);
  await expect.poll(() => finish).toBeDefined();
  await expect
    .element(screen.getByText("First desk card", { exact: true }))
    .not.toBeInTheDocument();
  projectDesk(803, "third", profile, space);
  await openTask("third");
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
      return {
        elements: [{ id: "objective-card", area: edit.area ?? null, reference: edit.reference }],
      };
    }),
  );
  vi.spyOn(deskTasks, "create").mockResolvedValue({ area: desk + "-area", task: "task" });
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
