import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { OwnedObjects } from "$domain/resources";
import { commands, type ResourceRecord_Serialize } from "$shared/ipc/bindings";
import { provideSessionSource } from "$domain/sessions";
import { stage, WorkEnvironmentSession, type DeskComposer } from "$domain/work-environment";
import { tabFixture } from "$shared/testing/fixtures";
import Workspace from "../components/WorkEnvironmentWorkspace.svelte";
import { fixtureSource, sessionTile } from "./session-fixture";
import SiteCard from "../components/cards/SiteCard.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({
    faviconProbe: async () => false,
    workCall: async (profile) => ({
      version: 1,
      profile,
      reply: { kind: "error", error: "unavailable" },
    }),
  });
});

afterEach(() => {
  stage.showToday();
  vi.restoreAllMocks();
});

async function workspace(tiles = fixtureSource()) {
  await page.viewport(1200, 800);
  stage.focusTask("task-a");
  const release = provideSessionSource(tiles);
  const session = new WorkEnvironmentSession("p", "s", "d");
  vi.spyOn(session, "observing", "get").mockReturnValue(true);
  session.snapshot = {
    version: 1,
    id: "d",
    profile: "p",
    space: "s",
    title: "Desk",
    revision: "1",
    lifecycle: "active",
    areas: [
      { id: "task-a", title: "Alpha" },
      { id: "task-b", title: "Bravo" },
    ],
    elements: [
      { id: "tab-a", area: "task-a", reference: { kind: "browser", tab: "a" } },
      { id: "tab-b", area: "task-b", reference: { kind: "browser", tab: "b" } },
    ],
    view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
  };
  session.selected = "d";
  const onfold = vi.fn();
  const oncomposer = vi.fn<(composer: DeskComposer | null) => void>();
  const screen = await render(Workspace, {
    session,
    onfold,
    oncomposer,
    tabs: [tabFixture({ id: "a", title: "Page A" }), tabFixture({ id: "b", title: "Page B" })],
    spaceName: "Space",
    aiEnabled: true,
    onnewtab: vi.fn(),
  });
  const el = screen.container.querySelector<HTMLElement>(".environment")!;
  el.style.height = "760px";
  el.style.width = "1160px";
  return {
    screen,
    session,
    onfold,
    oncomposer,
    tiles,
    dispose: async () => {
      await screen.unmount();
      release();
      session.dispose();
    },
  };
}

test("five session tiles, ask options and a refused answer stay scoped to the displayed task", async () => {
  const { screen, tiles, onfold, oncomposer, dispose } = await workspace();
  try {
    await expect.poll(() => screen.container.querySelectorAll(".tile[data-state]").length).toBe(5);
    const composer = oncomposer.mock.lastCall?.[0];
    expect(composer).toBeTruthy();
    expect(composer?.chips).toBeUndefined();
    expect(screen.container.querySelectorAll(".tile .disc i")).toHaveLength(1);
    await expect.element(screen.getByText("Folder unavailable")).toBeVisible();
    tiles.answer.mockResolvedValueOnce(false);
    await screen.getByRole("button", { name: "Approve" }).click();
    expect(tiles.answer).toHaveBeenCalledWith("approval", "ask", "yes");
    await screen.getByRole("button", { name: "Try again" }).click();
    expect(tiles.answer).toHaveBeenCalledTimes(2);
    await screen.getByRole("button", { name: "Open work", exact: true }).click();
    await expect.element(screen.getByRole("button", { name: "Close fixture" })).toBeVisible();
    expect(tiles.seen).toHaveBeenCalledWith("work");
    stage.focusTask("task-b");
    await expect
      .poll(() =>
        screen.container.querySelector("[data-task-head]")?.getAttribute("data-task-head"),
      )
      .toBe("task-b");
    expect(onfold.mock.calls[0]?.[0]).toBe("task-a");
    expect(onfold.mock.calls[0]?.[1].width).toBeGreaterThan(0);
    expect(screen.container.querySelectorAll(".tile[data-state], [data-id='tab-a']")).toHaveLength(
      0,
    );
    stage.showToday();
    await expect.poll(() => screen.container.querySelectorAll(".svelte-flow__node").length).toBe(0);
  } finally {
    await dispose();
  }
});

test("a finished lane opens from its chip and folds back without changing the task", async () => {
  const { screen, dispose } = await workspace(
    fixtureSource([sessionTile("finished", "done", 1), sessionTile("new", "working", 2)]),
  );
  try {
    await screen.getByRole("button", { name: /Request finished/ }).click();
    await expect
      .element(screen.getByRole("button", { name: "Open finished", exact: true }))
      .toBeVisible();
    await screen.getByRole("button", { name: "Fold", exact: true }).click();
    await expect.element(screen.getByRole("button", { name: /Request finished/ })).toBeVisible();
  } finally {
    await dispose();
  }
});

test("leaving an empty new note removes it and Undo restores a removed card before any native edit", async () => {
  const { screen, session, dispose } = await workspace(fixtureSource([]));
  const edit = vi.spyOn(session, "edit");
  try {
    await screen.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("button", { name: "Note", exact: true }).click();
    await expect.poll(() => document.activeElement?.tagName).toBe("TEXTAREA");
    expect((document.activeElement as HTMLTextAreaElement).value).toBe("");
    (document.activeElement as HTMLTextAreaElement).blur();
    await expect.poll(() => screen.container.querySelector("[data-id='draft-note']")).toBeNull();
    await screen.getByText("Page A", { exact: true }).click();
    await userEvent.keyboard("{Delete}");
    await expect.poll(() => screen.container.querySelector("[data-id='tab-a']")).toBeNull();
    await screen.getByRole("button", { name: "Undo", exact: true }).click();
    await expect.element(screen.getByText("Page A", { exact: true })).toBeVisible();
    expect(edit).not.toHaveBeenCalled();
  } finally {
    await dispose();
  }
});

test("an unread page uses the quiet fallback even when a picture exists", async () => {
  const screen = await render(SiteCard, {
    selected: false,
    item: {
      id: "p",
      type: "page",
      title: "Page",
      detail: "test.invalid",
      kind: "",
      status: "",
      unavailable: true,
      preview: "https://invalid.invalid/image",
    },
  });
  expect(screen.container.querySelector("img")).toBeNull();
  expect(screen.container.querySelector(".fallback .globe")).toBeTruthy();
  await expect.element(screen.getByText(/couldn.t read/i)).toBeVisible();
});

test("a fresh empty checklist takes typing focus and is removed and trashed on blur", async () => {
  const resource = "checklist-resource";
  vi.spyOn(OwnedObjects.prototype, "create").mockResolvedValue(resource);
  vi.spyOn(OwnedObjects.prototype, "get").mockImplementation((id) =>
    id === resource
      ? { id, revision: "3", title: "Checklist", data: { kind: "list", style: "todo", items: [] } }
      : undefined,
  );
  const { screen, session, dispose } = await workspace(fixtureSource([]));
  const edit = vi.spyOn(session, "edit").mockImplementation(async (operation) => {
    const snapshot = session.snapshot!;
    if (operation.kind === "add")
      session.snapshot = {
        ...snapshot,
        elements: [
          ...snapshot.elements,
          { id: "block", area: operation.area ?? null, reference: operation.reference },
        ],
      };
    else if (operation.kind === "remove")
      session.snapshot = {
        ...snapshot,
        elements: snapshot.elements.filter((e) => e.id !== operation.element),
      };
    else return false;
    return true;
  });
  const record: ResourceRecord_Serialize = {
    id: resource,
    revision: "4",
    created_at: "1",
    updated_at: "2",
    trashed: true,
    draft: {
      title: "Checklist",
      pinned: false,
      related: [],
      content: {
        kind: "object",
        object: { version: 1, data: { kind: "list", style: "todo", items: [] }, evidence: [] },
      },
    },
  };
  const native = vi.spyOn(commands, "resourceCall").mockImplementation(async (profile, call) => ({
    version: 1,
    profile,
    response:
      call.kind === "mutate"
        ? { kind: "applied", request_id: call.command.request_id, applied_revision: "4", record }
        : { kind: "acknowledged" },
  }));
  try {
    await screen.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("button", { name: "Checklist", exact: true }).click();
    await expect
      .poll(() => document.activeElement?.closest("[data-id]")?.getAttribute("data-id"))
      .toBe("block");
    expect(document.activeElement).toBeInstanceOf(HTMLInputElement);
    (document.activeElement as HTMLInputElement).blur();
    await expect
      .poll(() => edit.mock.calls.some(([op]) => op.kind === "remove" && op.element === "block"))
      .toBe(true);
    await expect
      .poll(() =>
        native.mock.calls.some(
          ([, call]) =>
            call.kind === "mutate" &&
            call.command.intent.kind === "trash" &&
            call.command.intent.id === resource &&
            call.command.intent.expected_revision === "3",
        ),
      )
      .toBe(true);
    expect(screen.container.querySelector("[data-id='block']")).toBeNull();
  } finally {
    await dispose();
  }
});
