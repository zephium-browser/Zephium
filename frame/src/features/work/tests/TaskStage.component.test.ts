import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { SvelteMap } from "svelte/reactivity";
import type {
  commands,
  ResourceRecord_Serialize,
  WorkEnvironmentEdit_Deserialize,
  WorkEnvironmentSnapshot,
} from "$shared/ipc/bindings";
import { provideSessionSource } from "$domain/sessions";
import { deskTasks } from "$domain/desk-tasks";
import { stage, WorkEnvironmentSession, type DeskComposer } from "$domain/work-environment";
import { tabFixture } from "$shared/testing/fixtures";
import Workspace from "../components/WorkEnvironmentWorkspace.svelte";
import { fixtureSource, sessionTile } from "./session-fixture";
import SiteCard from "../components/cards/SiteCard.svelte";

const native = vi.hoisted(() => ({
  workCall: vi.fn<typeof commands.workCall>(),
  resourceCall: vi.fn<typeof commands.resourceCall>(async (profile) => ({
    version: 1,
    profile,
    response: { kind: "error", error: "unavailable" },
  })),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({
    faviconProbe: async () => false,
    resourceCall: native.resourceCall,
    workCall: native.workCall,
  });
});

afterEach(() => {
  stage.showToday();
  vi.restoreAllMocks();
  native.resourceCall.mockReset();
  native.workCall.mockReset();
});

async function workspace(
  tiles = fixtureSource(),
  edit?: (
    operation: WorkEnvironmentEdit_Deserialize,
    current: WorkEnvironmentSnapshot,
  ) => Partial<WorkEnvironmentSnapshot> | null,
  size = { width: 1160, height: 760 },
) {
  await page.viewport(1200, 800);
  let snapshot: WorkEnvironmentSnapshot = {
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
      { id: "empty", title: "Untitled task" },
    ],
    elements: [
      { id: "tab-a", area: "task-a", reference: { kind: "browser", tab: "a" } },
      { id: "tab-b", area: "task-b", reference: { kind: "browser", tab: "b" } },
    ],
    view: {
      revision: "1",
      x: 0,
      y: 0,
      zoom_milli: 1000,
      placements: tiles.tiles().length
        ? []
        : ["tab-a", "tab-b"].map((element) => ({
            element,
            x: 80,
            y: 144,
            width: 320,
            height: 248,
          })),
    },
  };
  native.workCall.mockImplementation(async (profile, call) => {
    const base = { version: 1 as const, profile };
    const refuse = { ...base, reply: { kind: "error", error: "unavailable" } } as const;
    if (profile !== snapshot.profile || call.kind !== "environment") return refuse;
    const { request } = call;
    if (request.kind === "read_selected" && request.id === snapshot.id)
      return { ...base, reply: { kind: "environment", reply: { kind: "snapshot", snapshot } } };
    if (request.kind === "checkpoint" && request.id === snapshot.id) {
      if (request.expected !== snapshot.view.revision) return refuse;
      snapshot = {
        ...snapshot,
        view: { ...request.view, revision: String(BigInt(request.expected) + 1n) },
      };
      return {
        ...base,
        reply: {
          kind: "environment",
          reply: {
            kind: "checkpointed",
            expected: request.expected,
            applied_view_revision: snapshot.view.revision,
            replayed: false,
            snapshot,
          },
        },
      };
    }
    if (request.kind !== "command" || request.intent.kind !== "edit") return refuse;
    if (request.intent.id !== snapshot.id || request.intent.expected !== snapshot.revision)
      return refuse;
    const change = edit?.(request.intent.edit, snapshot);
    if (!change) return refuse;
    snapshot = { ...snapshot, ...change, revision: String(BigInt(snapshot.revision) + 1n) };
    return {
      ...base,
      reply: {
        kind: "environment",
        reply: {
          kind: "applied",
          command: request.command,
          applied_revision: snapshot.revision,
          applied_view_revision: snapshot.view.revision,
          replayed: false,
          snapshot,
        },
      },
    };
  });
  const session = new WorkEnvironmentSession("p", "s", "d");
  await session.start("Desk");
  stage.focusTask("task-a");
  const release = provideSessionSource(tiles);
  const onfold = vi.fn();
  const oncomposer = vi.fn<(composer: DeskComposer | null) => void>();
  const onfocusstop = vi.fn<(focus: (id: string) => void) => void>();
  const screen = await render(Workspace, {
    session,
    onfold,
    oncomposer,
    onfocusstop,
    tabs: [tabFixture({ id: "a", title: "Page A" }), tabFixture({ id: "b", title: "Page B" })],
    spaceName: "Space",
    aiEnabled: true,
    onnewtab: vi.fn(),
  });
  const el = screen.container.querySelector<HTMLElement>(".environment")!;
  el.style.height = `${size.height}px`;
  el.style.width = `${size.width}px`;
  return {
    screen,
    session,
    onfold,
    oncomposer,
    tiles,
    focusTile: (id: string) => onfocusstop.mock.lastCall![0](`session:${id}`),
    dispose: async () => {
      await screen.unmount();
      release();
      await session.flushView();
      session.dispose();
    },
  };
}

test("five session tiles, ask options and a refused answer stay scoped to the displayed task", async () => {
  const source = fixtureSource();
  const { screen, tiles, onfold, oncomposer, focusTile, dispose } = await workspace(
    fixtureSource([...source.tiles()].reverse()),
  );
  try {
    await expect
      .poll(() =>
        Array.from(
          screen.container.querySelectorAll<HTMLElement>(".tile [data-canvas-stop]"),
          (stop) => stop.dataset.canvasStop,
        ),
      )
      .toEqual([
        "session:boot",
        "session:work",
        "session:approval",
        "session:lit",
        "session:failure",
      ]);
    const composer = oncomposer.mock.lastCall?.[0];
    expect(composer).toBeTruthy();
    expect(composer?.chips).toBeUndefined();
    expect(screen.container.querySelectorAll(".tile .disc i")).toHaveLength(1);
    await expect
      .element(screen.getByText("Timed out waiting for the agent handshake."))
      .toBeVisible();
    focusTile("failure");
    await screen.getByRole("button", { name: "Retry", exact: true }).click();
    expect(tiles.retry).toHaveBeenCalledExactlyOnceWith("failure");
    tiles.answer.mockResolvedValueOnce(false);
    focusTile("approval");
    await screen.getByRole("button", { name: "Approve" }).click();
    expect(tiles.answer).toHaveBeenCalledWith("approval", "ask", "yes");
    await screen.getByRole("button", { name: "Try again" }).click();
    expect(tiles.answer).toHaveBeenCalledTimes(2);
    focusTile("work");
    await screen.getByRole("button", { name: "Open work", exact: true }).click();
    const lift = screen.getByRole("dialog", { name: "work", exact: true });
    await expect.element(lift.getByRole("heading", { name: "Session fixture" })).toBeVisible();
    await expect.element(lift.getByText("Alpha", { exact: true })).toBeVisible();
    expect(lift.element().querySelectorAll("header")).toHaveLength(1);
    expect(lift.element().querySelectorAll("button")).toHaveLength(1);
    await lift.getByRole("button", { name: "Back to canvas" }).click();
    await expect.element(lift).not.toBeInTheDocument();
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

test("a new session uses an open spot in the existing view and shows compact Markdown lists", async () => {
  const tile = sessionTile("answer", "working", 1);
  const projected = new SvelteMap<string, typeof tile>();
  const { screen, dispose } = await workspace(
    { ...fixtureSource([]), tiles: () => [...projected.values()] },
    undefined,
    { width: 760, height: 760 },
  );
  try {
    await expect.poll(() => screen.container.querySelector("[data-task-head]")).not.toBeNull();
    const viewport = screen.container.querySelector<HTMLElement>(".svelte-flow__viewport")!;
    const host = screen.container.querySelector<HTMLElement>(".work-canvas")!;
    const view = viewport.style.transform;
    projected.set(tile.id, {
      ...tile,
      tail: [
        {
          id: "list",
          at: 1,
          kind: "message",
          text: "3. Read [the source](https://example.com)\n   - Check the span\n4. <img src=x onerror=alert(1)>",
        },
      ],
    });
    await expect.element(screen.getByText("Check the span", { exact: true })).toBeVisible();
    const card = screen.container.querySelector<HTMLElement>(".tile")!;
    const room = host.getBoundingClientRect();
    const box = card.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(room.left - 1);
    expect(box.right).toBeLessThanOrEqual(room.right + 1);
    expect(box.top).toBeGreaterThanOrEqual(room.top - 1);
    expect(box.bottom).toBeLessThanOrEqual(room.bottom - 71);
    expect(viewport.style.transform).toBe(view);
    expect(card.querySelector("ol")?.getAttribute("start")).toBe("3");
    expect(getComputedStyle(card.querySelector("ol")!).listStyleType).toBe("decimal");
    expect(getComputedStyle(card.querySelector("ol > li > ul")!).listStyleType).toBe("disc");
    expect(card.querySelector("img, a")).toBeNull();
  } finally {
    await dispose();
  }
});

test("with no open slot the camera waits for editing and dragging to finish, then reveals once", async () => {
  const tile = sessionTile("new", "working", 1);
  const projected = new SvelteMap<string, typeof tile>();
  const { screen, dispose } = await workspace(
    { ...fixtureSource([]), tiles: () => [...projected.values()] },
    undefined,
    { width: 700, height: 300 },
  );
  const root = document.documentElement;
  const preference = root.dataset.reduceMotion;
  root.dataset.reduceMotion = "true";
  try {
    await expect
      .poll(() => screen.container.querySelector("[data-task-head] .title"))
      .not.toBeNull();
    const viewport = screen.container.querySelector<HTMLElement>(".svelte-flow__viewport")!;
    const title = screen.container.querySelector<HTMLElement>("[data-task-head] .title")!;
    title.focus({ preventScroll: true });
    await userEvent.keyboard("{Enter}");
    await expect.element(screen.getByRole("textbox", { name: "Rename" })).toHaveFocus();
    const before = viewport.style.transform;
    const held = new PointerEvent("pointerdown", { bubbles: true, isPrimary: true, pointerId: 42 });
    title.ownerDocument.body.dispatchEvent(held);
    projected.set(tile.id, tile);
    await expect.element(screen.getByRole("button", { name: "Open new" })).toBeInTheDocument();
    expect(viewport.style.transform).toBe(before);
    await userEvent.keyboard("{Escape}");
    expect(viewport.style.transform).toBe(before);
    window.dispatchEvent(new PointerEvent("pointerup", { isPrimary: true, pointerId: 42 }));
    await expect.poll(() => viewport.style.transform).not.toBe(before);
    await expect
      .poll(() => {
        const room = screen.container.querySelector(".work-canvas")!.getBoundingClientRect();
        const card = screen.container.querySelector(".tile")!.getBoundingClientRect();
        return Math.max(
          room.left - card.left,
          card.right - room.right,
          room.top + 72 - card.top,
          card.bottom - (room.bottom - 72),
        );
      })
      .toBeLessThanOrEqual(1);
    const after = viewport.style.transform;
    projected.set(tile.id, { ...tile, state: "done" });
    await expect
      .poll(() => screen.container.querySelector(".tile")?.getAttribute("data-state"))
      .toBe("done");
    expect(viewport.style.transform).toBe(after);
  } finally {
    if (preference === undefined) delete root.dataset.reduceMotion;
    else root.dataset.reduceMotion = preference;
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
    const note = screen.getByRole("textbox", { name: "Note", exact: true });
    await expect.element(note).toHaveFocus();
    await expect.element(note).toHaveValue("");
    (note.element() as HTMLTextAreaElement).blur();
    await expect.poll(() => screen.container.querySelector("[data-id='draft-note']")).toBeNull();
    const card = screen.getByRole("article").filter({ hasText: "Page A" });
    await card.click();
    await expect
      .element(screen.getByRole("toolbar", { name: "Page A", exact: true }))
      .toBeVisible();
    await userEvent.keyboard("{Delete}");
    await expect.poll(() => screen.container.querySelector("[data-id='tab-a']")).toBeNull();
    await screen.getByRole("button", { name: "Undo", exact: true }).click();
    await expect.element(card.getByText("Page A", { exact: true })).toBeVisible();
    expect(edit).not.toHaveBeenCalled();
    expect(
      native.workCall.mock.calls.some(
        ([, call]) => call.kind === "environment" && call.request.kind === "command",
      ),
    ).toBe(false);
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
  const record: ResourceRecord_Serialize = {
    id: resource,
    revision: "3",
    created_at: "1",
    updated_at: "2",
    trashed: false,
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
  native.resourceCall.mockImplementation(async (profile, call) => {
    const base = { version: 1 as const, profile };
    if (call.kind === "acknowledge") return { ...base, response: { kind: "acknowledged" } };
    if (profile === "p" && call.kind === "mutate") {
      const { request_id, intent } = call.command;
      const result =
        intent.kind === "create"
          ? record
          : intent.kind === "trash" && intent.id === resource && intent.expected_revision === "3"
            ? { ...record, revision: "4", trashed: true }
            : null;
      if (result)
        return {
          ...base,
          response: {
            kind: "applied",
            request_id,
            applied_revision: result.revision,
            record: result,
          },
        };
    }
    return { ...base, response: { kind: "error", error: "unavailable" } };
  });
  let allowRemoval = false;
  const edit = vi.fn(
    (operation: WorkEnvironmentEdit_Deserialize, snapshot: WorkEnvironmentSnapshot) => {
      if (operation.kind === "add")
        return {
          elements: [
            ...snapshot.elements,
            { id: "block", area: operation.area, reference: operation.reference },
          ],
        };
      if (operation.kind === "remove" && operation.element === "block" && allowRemoval)
        return {
          elements: snapshot.elements.filter((e) => e.id !== "block"),
          view: {
            ...snapshot.view,
            revision: String(BigInt(snapshot.view.revision) + 1n),
            placements: snapshot.view.placements.filter((p) => p.element !== "block"),
          },
        };
      return null;
    },
  );
  const { screen, dispose } = await workspace(fixtureSource([]), edit);
  const trash = () =>
    native.resourceCall.mock.calls.flatMap(([, call]) =>
      call.kind === "mutate" && call.command.intent.kind === "trash" ? [call.command] : [],
    );
  try {
    await screen.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("button", { name: "Checklist", exact: true }).click();
    const input = screen.getByPlaceholder("Add an item", { exact: true });
    await expect.element(input).toHaveFocus();
    await expect.element(input).toHaveValue("");
    expect(native.resourceCall.mock.calls).toContainEqual([
      "p",
      {
        kind: "mutate",
        command: {
          version: 1,
          request_id: expect.any(String),
          intent: { kind: "create", draft: record.draft },
        },
      },
    ]);
    expect(
      (input.element() as HTMLInputElement).closest("[data-id]")?.getAttribute("data-id"),
    ).toBe("block");
    (input.element() as HTMLInputElement).blur();
    const retry = screen.getByRole("button", { name: "Try again", exact: true });
    await expect.element(retry).toBeVisible();
    const remove = { kind: "remove", element: "block" };
    expect(edit.mock.calls.map(([operation]) => operation)).toEqual([
      { kind: "add", area: "task-a", reference: { kind: "resource", resource } },
      remove,
    ]);
    await expect.element(input).toBeInTheDocument();
    expect(trash()).toEqual([]);
    allowRemoval = true;
    await retry.click();
    await expect.poll(trash).toEqual([
      {
        version: 1,
        request_id: expect.any(String),
        intent: { kind: "trash", id: resource, expected_revision: "3" },
      },
    ]);
    await expect
      .poll(() => native.resourceCall.mock.calls)
      .toContainEqual(["p", { kind: "acknowledge", request_id: trash()[0]!.request_id }]);
    expect(edit.mock.calls.slice(1).map(([operation]) => operation)).toEqual([remove, remove]);
    await expect.poll(() => screen.container.querySelector("[data-id='block']")).toBeNull();
  } finally {
    await dispose();
  }
});

test("a new empty task selects its inline title once and keeps its camera on a title click", async () => {
  const { screen, session, dispose } = await workspace(fixtureSource([]), (operation, current) =>
    operation.kind === "rename_area"
      ? {
          areas: current.areas.map((area) =>
            area.id === operation.area ? { ...area, title: operation.title } : area,
          ),
        }
      : null,
  );
  const rename = vi
    .spyOn(deskTasks, "rename")
    .mockImplementation((area, title) => session.edit({ kind: "rename_area", area, title }));
  try {
    stage.showToday();
    const create = vi
      .spyOn(deskTasks, "create")
      .mockResolvedValue({ area: "empty", task: "new-task" });
    await screen.getByRole("button", { name: "Add", exact: true }).click();
    await page.getByRole("button", { name: "New task", exact: true }).click();
    expect(create).toHaveBeenCalledWith({ title: "Untitled task", select: false });
    const editor = screen.getByRole("textbox", { name: "Rename" });
    await expect.element(editor).toHaveFocus();
    const input = editor.element() as HTMLInputElement;
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, "Untitled task".length]);
    await userEvent.keyboard("{Escape}");
    expect(rename).not.toHaveBeenCalled();
    const title = screen.getByRole("button", { name: "Untitled task", exact: true });
    await expect.element(title).toBeVisible();
    await expect.element(screen.getByText(/Add a note, link, page or agent/)).toBeVisible();
    const viewport = screen.container.querySelector<HTMLElement>(".svelte-flow__viewport")!;
    const camera = viewport.style.transform;
    await title.click();
    expect(viewport.style.transform).toBe(camera);
    expect(title.element().parentElement?.querySelector("button.done")).toBeTruthy();
    await title.dblClick();
    await editor.fill("Review weather");
    await userEvent.keyboard("{Enter}");
    expect(rename).toHaveBeenCalledExactlyOnceWith("empty", "Review weather");
    await expect.element(screen.getByRole("button", { name: "Review weather" })).toBeVisible();
    const canvas = screen.container.querySelector<HTMLElement>(".work-canvas")!;
    expect(document.activeElement).toBe(canvas);
    expect(getComputedStyle(canvas).outlineStyle).toBe("none");
    expect(viewport.style.transform).toBe(camera);
    stage.focusTask("task-b");
    await expect.element(screen.getByRole("button", { name: "Bravo", exact: true })).toBeVisible();
    expect(screen.container.textContent).not.toContain("Add a note, link, page or agent");
  } finally {
    await dispose();
  }
});

test("File and both Add agent actions show a single sheet without a Lift", async () => {
  const { screen, dispose } = await workspace(fixtureSource([]));
  try {
    for (const [entry, mode] of [
      ["File", "new"],
      ["Codex", "new"],
      ["Continue", "continue"],
    ]) {
      if (entry === "File") stage.requestAgentStart();
      else {
        await screen.getByRole("button", { name: "Add", exact: true }).click();
        await page.getByRole("button", { name: entry, exact: true }).click();
      }
      const sheet = screen.getByRole("dialog", { name: mode, exact: true });
      await expect.element(sheet).toBeVisible();
      expect(screen.container.querySelectorAll("dialog[open], .lift")).toHaveLength(1);
      await sheet.getByRole("button", { name: "Close fixture" }).click();
      await expect.poll(() => sheet.query()).toBeNull();
    }
  } finally {
    await dispose();
  }
});

test("admission closes the sheet and opens the admitted session on its task", async () => {
  const { screen, dispose, tiles } = await workspace();
  try {
    stage.focusTask("task-b");
    stage.requestAgentStart();
    const admit = screen.getByRole("button", { name: "Admit fixture" });
    await expect.element(admit).toBeVisible();
    stage.focusTask("empty");
    await admit.click();
    await expect.poll(() => screen.container.querySelector("dialog[open]")).toBeNull();
    await expect.element(screen.getByRole("heading", { name: "Session fixture" })).toBeVisible();
    expect(stage.focus).toEqual({ kind: "task", area: "task-a" });
    expect(tiles.seen).toHaveBeenCalledWith("boot");
  } finally {
    await dispose();
  }
});
