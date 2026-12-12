import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { tick } from "svelte";
import { layout } from "$domain/layout";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { preferences } from "$domain/preferences";
import * as tools from "$session/tools.svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { notesTestServer } from "$shared/testing/notes/server";
import { PROFILE } from "$shared/testing/work-models";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  note: vi.fn(),
  hasModel: true,
  ask: vi.fn(async () => ({ reply: 2, fault: null })),
  width: vi.fn(async () => {}),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { models } = await import("$shared/testing/work-models");
  const { accountFixture } = await import("$shared/testing/account");
  return mockBindings({
    tabsBootstrap: async () => {},
    pagePermissionCardHost: async () => {},
    sidebarSetHidden: async () => {},
    sidebarSetWidth: native.width,
    searchShortcutDefaults: async () => [],
    noteCall: native.note,
    pageAssistStatus: async (space, tab) => ({
      version: 2,
      space,
      tab,
      availability: !native.hasModel ? "no_model" : tab ? "ready" : "unavailable",
      page: tab ? { tab, host: "example.test", title: "Hidden tab" } : null,
      model: native.hasModel ? { id: "local", name: "Local", hosted: false, effort: null } : null,
      suggestions: [],
      selection: null,
      can_pick: false,
      styled: false,
      conversation: { id: "c1", title: null, messages: [], seq: 1 },
    }),
    pageAssistAsk: native.ask,
    pageAssistClose: async () => true,
    workModels: async () => models({}),
    accountGet: async () => ({ account: accountFixture(), fault: null, retry_after: null }),
    settingGet: async () => null,
  });
});

// Exercise Shell, Sidebar, WorkWorkspace and the real tool. The canvas doesn't need a runtime.
vi.mock("$features/work", async (original) => ({
  ...(await original<typeof import("$features/work")>()),
  loadWorkEnvironmentWorkspace: () => import("./StageStub.svelte"),
}));
vi.mock("$domain/work-environment", () => ({
  environmentSession: (profile: string, space: string) => ({
    profile,
    space,
    start: async () => {},
    stopObserving: () => {},
  }),
}));

afterEach(() => {
  tools.close();
  tools.dispose();
  layout.dispose();
  preferences.dispose();
  surface.dispose();
  tabs.dispose();
  native.hasModel = true;
  vi.clearAllMocks();
});

let version = 0;
function selectSpace(space: string, profile: string) {
  const tab = tabFixture();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++version),
    profile: { id: profile, name: "Personal", kind: "default" },
    spaces: [spaceFixture(space, "Home")],
    active_space_id: space,
    tabs: [tab],
    active: tab.id,
    nodes: [],
    split_group: null,
  });
}

async function work(profile = PROFILE) {
  await page.viewport(1024, 720);
  const notes = notesTestServer(profile);
  native.note.mockImplementation(notes.call);
  const note = notes.seed("# Saved in Work\n\nRead this on the canvas.\n");
  await surface.init();
  await tabs.init();
  await tools.init();
  selectSpace("space", profile);
  expect(tabs.profile()?.id).toBe(profile);
  const screen = await render(Shell);
  emitNativeEvent("uiCommand", "browser.work");
  await expect.poll(() => screen.container.querySelector("[data-work-stage-stub]")).not.toBeNull();
  return { screen, note };
}

test("opening a saved note in Work mounts its editor beside the canvas", async () => {
  const { screen, note } = await work();
  emitNativeEvent("noteOpenRequested", { profile: PROFILE, id: note.id });
  const editor = screen.getByRole("textbox", { name: "Note", exact: true });
  await expect.element(editor).toBeVisible();
  await expect.element(editor).toHaveTextContent("Read this on the canvas.");
  expect(surface.currentPage()).toBe("work");
  expect(screen.container.querySelector("[data-work-stage-stub]")).not.toBeNull();
  expect(screen.container.querySelector(".browser-sidebar .shared-tool")).toBeNull();
  await screen.unmount();
});

test("the Notes shortcut in Work opens a usable, dismissible panel", async () => {
  const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0D02";
  const { screen } = await work(profile);
  const canvas = screen.container.querySelector<HTMLElement>("[data-work-stage-stub]")!;
  canvas.tabIndex = -1;
  canvas.focus();
  native.width.mockClear();
  emitNativeEvent("uiCommand", "tool.notes");
  const search = screen.getByRole("searchbox", { name: "Search notes" });
  await expect.element(search).toBeVisible();
  await search.fill("work");
  await userEvent.keyboard("{Escape}");
  await expect.element(search).toHaveValue("");
  await userEvent.keyboard("{Escape}");
  await expect.element(search).not.toBeInTheDocument();
  expect(canvas).toHaveFocus();
  expect(native.width).not.toHaveBeenCalled();
  expect(surface.currentPage()).toBe("work");
  emitNativeEvent("uiCommand", "tool.notes");
  await expect.element(search).toBeVisible();
  selectSpace("another", profile);
  await expect.element(search).not.toBeInTheDocument();
  await screen.unmount();
});

test("Work prompts for a missing model and keeps the draft through model changes", async () => {
  native.hasModel = false;
  const { screen } = await work();
  emitNativeEvent("uiCommand", "tool.ai");
  const chat = screen.getByRole("dialog", { name: "Zephium AI" });
  const composer = chat.getByRole("textbox", { name: /Ask Zephium/ });
  const setup = chat.getByRole("button", { name: "Open models" });
  await expect.element(setup).toBeVisible();
  await expect.element(composer).toBeDisabled();
  expect(native.ask).not.toHaveBeenCalled();

  native.hasModel = true;
  emitNativeEvent("workModelsChanged", { version: 1 });
  await expect.element(composer).toBeEnabled();
  await composer.fill("What's next?");
  native.hasModel = false;
  emitNativeEvent("workModelsChanged", { version: 1 });
  await expect.element(composer).toBeDisabled();
  await expect.element(setup).toBeVisible();
  await expect.element(composer).toHaveValue("What's next?");
  expect(native.ask).not.toHaveBeenCalled();
  await screen.unmount();
});

test("the assistant opens over Work and yields to the canvas Tasks panel", async () => {
  const { screen } = await work();
  emitNativeEvent("uiCommand", "tool.ai");
  const chat = screen.getByRole("dialog", { name: "Zephium AI" });
  await expect.element(chat).toBeVisible();
  const composer = chat.getByRole("textbox", { name: /Ask Zephium/ });
  await expect.element(composer).toBeVisible();
  const bounds = chat.element().getBoundingClientRect();
  const workBounds = screen
    .getByRole("region", { name: "Work", exact: true })
    .element()
    .getBoundingClientRect();
  expect(bounds.left).toBeGreaterThanOrEqual(workBounds.left);
  expect(bounds.right).toBeLessThanOrEqual(workBounds.right);
  await expect.element(chat.getByText("How can I help?", { exact: true })).toBeVisible();
  expect(chat.getByText(/can.t be read right now/).query()).toBeNull();
  expect(native.ask).not.toHaveBeenCalled();
  await composer.fill("Where do I start?");
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.ask.mock.calls.length).toBe(1);
  expect(native.ask).toHaveBeenCalledWith(
    expect.objectContaining({ space: "space", attachments: [] }),
  );
  expect(surface.currentPage()).toBe("work");
  emitNativeEvent("uiCommand", "tool.tasks");
  await expect.element(chat).not.toBeInTheDocument();
  expect(screen.container.querySelector(".shared-tool")).toBeNull();
  await screen.unmount();
});

test("the assistant waits for the native browser pane to leave the canvas", async () => {
  await layout.init();
  const { screen } = await work();
  emitNativeEvent("layoutChanged", {
    dividers: [],
    work_pane: {
      tab: "tab-1",
      x: 120,
      y: 80,
      width: 720,
      height: 480,
      presented: true,
      generation: 1,
    },
  });
  const canvas = screen.container.querySelector<HTMLElement>("[data-work-stage-stub]")!;
  canvas.tabIndex = -1;
  canvas.focus();
  emitNativeEvent("uiCommand", "tool.ai");
  await tick();
  const chat = screen.getByRole("dialog", { name: "Zephium AI" });
  expect(chat.query()).toBeNull();
  expect(canvas).toHaveFocus();
  emitNativeEvent("layoutChanged", { dividers: [], work_pane: null });
  await expect.element(chat.getByRole("textbox", { name: /Ask Zephium/ })).toHaveFocus();
  await userEvent.keyboard("{Escape}");
  await expect.element(chat).not.toBeInTheDocument();
  expect(canvas).toHaveFocus();
  await screen.unmount();
});

test("turning off a tool closes it and rejects further requests", async () => {
  await preferences.init();
  const { screen } = await work();
  emitNativeEvent("uiCommand", "tool.ai");
  const chat = screen.getByRole("dialog", { name: "Zephium AI" });
  await expect.element(chat).toBeVisible();
  emitNativeEvent("uiCommand", "preference.ai.enabled=false");
  await expect.element(chat).not.toBeInTheDocument();
  emitNativeEvent("uiCommand", "tool.ai");
  await tick();
  expect(chat.query()).toBeNull();
  await screen.unmount();
});

test("unknown tool requests leave the canvas alone", async () => {
  const { screen } = await work();
  for (const detail of [null, 3, "toString", "__proto__", ["notes"]])
    window.dispatchEvent(new CustomEvent("zephium:work-tool", { detail }));
  await tick();
  expect(screen.getByRole("dialog", { name: /Notes|Zephium AI/ }).query()).toBeNull();
  expect(native.note).not.toHaveBeenCalled();
  await screen.unmount();
});
