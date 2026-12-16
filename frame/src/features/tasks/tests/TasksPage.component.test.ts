import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import primitives from "../../../styles/tokens/primitive.css?raw";
import tokens from "../../../styles/tokens.css?raw";
import browserCSS from "../../../styles/browser.css?raw";
import { resourceTestServer } from "$shared/testing/resources/server";
import { taskSession } from "$domain/resources";
import { dayKey } from "../lib/task-sections";
import { pageView, setPageView } from "../lib/page-view.svelte";
import PageHost from "./PageHost.svelte";

const native = vi.hoisted(() => ({
  call: vi.fn(),
  open: vi.fn(),
  profile: "00000000000000000000000071",
  switchProfile: (_id: string) => {},
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ resourceCall: native.call, browserOpenUrl: native.open });
});
vi.mock("$domain/tabs", async () => {
  const { SvelteMap } = await import("svelte/reactivity");
  const active = new SvelteMap([["id", native.profile]]);
  native.switchProfile = (id) => active.set("id", id);
  return {
    tabs: {
      profile: () => ({ id: active.get("id") }),
      activeTab: () => ({ url: "https://github.com/zephium/browser", title: "Zephium on GitHub" }),
    },
  };
});
vi.mock("$domain/surface", () => ({ surface: { open: vi.fn() } }));
const style = document.createElement("style");
style.textContent = primitives + tokens.replace("@theme static", ":root") + browserCSS;
document.head.append(style);
afterEach(() => {
  delete document.documentElement.dataset.theme;
});

function nextProfile() {
  native.profile = String(BigInt(native.profile) + 1n).padStart(26, "0");
  const server = resourceTestServer(native.profile);
  native.call.mockImplementation(server.call);
  native.switchProfile(native.profile);
  return server;
}

async function setup(scope: "today" | "all" = "today") {
  const server = nextProfile();
  setPageView({ scope, trashed: false, board: false, list: null }, native.profile);
  const session = taskSession(native.profile, "page");
  await session.create({
    title: "Review the browser task experience",
    dueDate: dayKey(new Date()),
    context: { url: "https://github.com/zephium/browser", title: "Browser design review" },
  });
  await session.create({ title: "Write the launch notes", dueDate: dayKey(new Date()) });
  const screen = await render(PageHost);
  await expect.element(screen.getByText("Review the browser task experience")).toBeVisible();
  return { screen, session, server };
}

test("full page opens the selected task from board and preserves editing", async () => {
  await page.viewport(1440, 900);
  document.documentElement.dataset.theme = "dark";
  const { screen, server } = await setup();
  await page.screenshot({ path: "../../../../../target/tasks-qa/page-list-dark.png" });
  // Date views hold open tasks only, so the board is offered where Done can fill.
  expect(screen.container.querySelector("[role=radiogroup]")).toBeNull();
  await screen.getByRole("button", { name: /All tasks/u }).click();
  await screen.getByRole("radio", { name: "Board", exact: true }).click();
  await screen
    .getByRole("button", { name: "Review the browser task experience", exact: true })
    .click();
  await expect
    .element(screen.getByRole("textbox", { name: "Rename", exact: true }))
    .toHaveValue("Review the browser task experience");
  await screen
    .getByRole("textbox", { name: "Description", exact: true })
    .fill("Check narrow panels, keyboard navigation, and recovery after failed saves.");
  await expect
    .poll(() =>
      [...server.records.values()].some(
        (r) =>
          r.draft.content.kind === "task" && r.draft.content.description.startsWith("Check narrow"),
      ),
    )
    .toBe(true);
  await page.screenshot({ path: "../../../../../target/tasks-qa/page-dark.png" });
  await screen.getByRole("button", { name: "Close task details" }).click();
  await expect
    .element(screen.getByRole("textbox", { name: "Rename", exact: true }))
    .not.toBeInTheDocument();
});

test("page capture opens an editable composer and keeps the source separate", async () => {
  await page.viewport(1440, 900);
  const { screen, server } = await setup();
  await screen.getByRole("textbox", { name: "New task", exact: true }).click();
  await screen.getByRole("button", { name: "Attach this page", exact: true }).click();
  await page.screenshot({ path: "../../../../../target/tasks-qa/page-capture.png" });
  await expect
    .element(screen.getByRole("button", { name: "Remove linked page", exact: true }))
    .toBeVisible();
  const field = screen.getByRole("textbox", { name: "New task", exact: true });
  await field.fill("Review the pull request");
  await field.click();
  await expect.element(field).toHaveValue("Review the pull request");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() =>
      [...server.records.values()].map((r) => ({
        title: r.draft.title,
        context: r.draft.content.kind === "task" ? r.draft.content.context?.url : null,
      })),
    )
    .toContainEqual({
      title: "Review the pull request",
      context: "https://github.com/zephium/browser",
    });
});

test("search leaves navigation counts intact and narrow detail returns to the list", async () => {
  await page.viewport(900, 900);
  document.documentElement.dataset.theme = "light";
  const { screen, session } = await setup();
  await screen.getByRole("searchbox", { name: "Search tasks", exact: true }).fill("browser");
  await expect.poll(() => session.rows.length).toBe(1);
  expect(session.counts.today).toBe(2);
  await screen
    .getByRole("button", { name: "Review the browser task experience", exact: true })
    .click();
  await expect.element(screen.getByRole("textbox", { name: "Rename", exact: true })).toBeVisible();
  await page.screenshot({ path: "../../../../../target/tasks-qa/page-narrow.png" });
  await screen.getByRole("button", { name: "Back to tasks" }).click();
  await expect
    .element(
      screen.getByRole("button", { name: "Review the browser task experience", exact: true }),
    )
    .toBeVisible();
});

test("a failed first read keeps the selected list until membership is known", async () => {
  const server = nextProfile();
  const session = taskSession(native.profile, "page");
  const list = {
    id: "00000000000000000000000036",
    title: "Research",
    revision: "1",
    count: 0,
    deleted: false,
  };
  server.lists.set(list.id, list);
  setPageView({ scope: "all", trashed: false, board: false, list: list.id }, native.profile);
  native.call.mockImplementation(async (owner, call) =>
    call.kind === "list_tasks"
      ? { profile: owner, response: { kind: "error", error: "unavailable" } }
      : server.call(owner, call),
  );
  const screen = await render(PageHost);
  await expect.poll(() => session.error).toBe("unavailable");
  expect(pageView().list).toBe(list.id);
  native.call.mockImplementation(server.call);
  await session.reload();
  await expect.element(screen.getByRole("heading", { name: "Research" })).toBeVisible();
  expect(pageView().list).toBe(list.id);
});

test("removing the selected list in another window shows its tasks in Inbox", async () => {
  await page.viewport(1200, 900);
  const { screen, server, session } = await setup("all");
  const list = (await session.saveList("Reading"))!;
  await session.create({ title: "Read later", list: list.id });
  await screen.getByRole("button", { name: /^Reading(?:\s*1)?$/ }).click();
  await expect.element(screen.getByText("Read later", { exact: true })).toBeVisible();
  expect(pageView().list).toBe(list.id);
  await server.call(native.profile, {
    kind: "mutate",
    command: {
      version: 1,
      request_id: "delete",
      intent: { kind: "delete_task_list", id: list.id, expected_revision: list.revision },
    },
  });
  await session.reload();
  await expect.poll(() => pageView()).toMatchObject({ scope: "inbox", list: null });
  await expect.element(screen.getByText("Read later", { exact: true })).toBeVisible();
  expect(session.rows.find((row) => row.title === "Read later")).toMatchObject({
    list: null,
    inbox: true,
  });
});

test("a refused task and its linked page return to the profile that sent them", async () => {
  await page.viewport(1200, 900);
  const { screen, session, server } = await setup();
  let release!: () => void;
  const held = new Promise<void>((resolve) => (release = resolve));
  let waiting = false;
  native.call.mockImplementation(async (owner, call) => {
    if (call.kind === "mutate" && call.command.intent.kind === "create") {
      waiting = true;
      await held;
      return { profile: owner, response: { kind: "error", error: "unavailable" } };
    }
    return server.call(owner, call);
  });
  const field = screen.getByRole("textbox", { name: "New task", exact: true });
  try {
    await field.click();
    await screen.getByRole("button", { name: "Attach this page" }).click();
    await field.fill("Research");
    await field.click();
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => waiting).toBe(true);
    nextProfile();
    const next = taskSession(native.profile, "page");
    await expect.poll(() => next.active).toBe(true);
    release();
    await expect.poll(() => session.failure).toBe("unavailable");
    expect(next.captureDraft).toBe("");
    expect(next.captureContext).toBeNull();
    await expect.element(field).toHaveValue("");
    expect(session.captureDraft).toBe("Research");
    expect(session.captureContext?.title).toBe("Zephium on GitHub");
  } finally {
    release();
  }
});

test.each(["board", "list"] as const)(
  "losing capture over a %s title cannot open its details on release",
  async (mode) => {
    await page.viewport(1200, 900);
    const { screen } = await setup("all");
    const board = mode === "board";
    setPageView({ scope: "all", trashed: false, board, list: null }, native.profile);
    const title = () =>
      screen.container.querySelector<HTMLButtonElement>(
        board ? ".board-card-title" : ".task-title",
      );
    await expect.poll(title).not.toBeNull();
    const button = title()!;
    const row = button.closest(board ? "[data-task-card]" : ".task-slot")!;
    const send = (target: Element, type: string, x: number) =>
      target.dispatchEvent(
        new PointerEvent(type, {
          pointerId: 1,
          bubbles: true,
          clientX: x,
          detail: type === "click" ? 1 : 0,
        }),
      );
    send(button, "pointerdown", 10);
    send(button, "pointermove", 28);
    await expect.poll(() => row.getAttribute("data-carrying")).toBe("true");
    send(row, "lostpointercapture", 28);
    send(button, "pointerup", 28);
    send(button, "click", 28);
    const detail = screen.getByRole("button", { name: "Close task details" });
    await new Promise(requestAnimationFrame);
    await expect.element(detail).not.toBeInTheDocument();

    button.focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(detail).toBeVisible();
  },
);

test.each(["board", "list"] as const)(
  "a carried task cannot follow a profile change in the %s",
  async (mode) => {
    await page.viewport(1200, 900);
    const board = mode === "board";
    const view = { scope: "all", trashed: false, board, list: null } as const;
    // A returning session already has rows. No empty state unmounts the list.
    const previous = nextProfile();
    const owner = native.profile;
    setPageView(view, owner);
    const cached = taskSession(owner, "page");
    await cached.create({ title: "Previous task" });
    await cached.start();
    cached.stop();
    expect(cached.rows).toHaveLength(1);
    const { screen, session } = await setup("all");
    setPageView(view, native.profile);
    const row = () =>
      screen.container.querySelector<HTMLElement>(board ? "[data-task-card]" : ".task-slot");
    await expect.poll(row).not.toBeNull();
    const source = row()!;
    const box = source.getBoundingClientRect();
    const send = (type: string, dx: number) =>
      source.dispatchEvent(
        new PointerEvent(type, {
          pointerId: 1,
          bubbles: true,
          clientX: box.left + dx,
          clientY: box.top + 8,
        }),
      );
    send("pointerdown", 10);
    send("pointermove", 28);
    const ghost = () => screen.container.querySelector(board ? ".board-ghost" : ".task-ghost");
    await expect.poll(ghost).not.toBeNull();
    native.call.mockImplementation(previous.call);
    native.switchProfile(owner);
    await expect.poll(() => session.active).toBe(false);
    await expect.element(screen.getByText("Previous task")).toBeVisible();
    expect(ghost()).toBeNull();
  },
);

test("a list name being edited does not follow a profile change", async () => {
  await page.viewport(1200, 900);
  const { screen, session } = await setup("all");
  await screen.getByRole("button", { name: "New list", exact: true }).first().click();
  const field = screen.getByRole("textbox", { name: "List name" });
  await field.fill("Research");
  nextProfile();
  await expect.poll(() => session.active).toBe(false);
  await expect.element(field).not.toBeInTheDocument();
  await screen.getByRole("button", { name: "New list", exact: true }).first().click();
  await expect.element(field).toHaveValue("");
});

test.each(["profile", "view"] as const)(
  "a late list reply cannot change the current %s",
  async (change) => {
    await page.viewport(1200, 900);
    const { screen, session } = await setup("all");
    let release!: () => void;
    const held = new Promise<void>((resolve) => (release = resolve));
    const save = session.saveList.bind(session);
    const pending = vi.spyOn(session, "saveList").mockImplementationOnce(async (...args) => {
      const result = await save(...args);
      await held;
      return result;
    });
    try {
      await screen.getByRole("button", { name: "New list", exact: true }).first().click();
      const field = screen.getByRole("textbox", { name: "List name" });
      await field.fill("Research");
      await userEvent.keyboard("{Enter}");
      await expect.poll(() => session.lists.length).toBe(1);
      expect(pending).toHaveBeenCalledOnce();
      await expect.element(field).toBeDisabled();
      if (change === "profile") {
        nextProfile();
        await expect.poll(() => session.active).toBe(false);
      } else {
        await screen.getByRole("button", { name: /^Today\b/ }).click();
      }
      expect(pageView().scope).toBe("today");
      release();
      await pending.mock.results[0]!.value;
      await expect.element(field).not.toBeInTheDocument();
      expect(pageView()).toMatchObject({ scope: "today", list: null });
    } finally {
      release();
      pending.mockRestore();
    }
  },
);

test.each([false, true])(
  "retry only closes the list name that was submitted (changed: %s)",
  async (changed) => {
    await page.viewport(1200, 900);
    const { screen, session, server } = await setup("all");
    let refused = false;
    native.call.mockImplementation(async (owner, call) => {
      if (!refused && call.kind === "mutate" && call.command.intent.kind === "create_task_list") {
        refused = true;
        return { profile: owner, response: { kind: "error", error: "unavailable" } };
      }
      return server.call(owner, call);
    });
    await screen.getByRole("button", { name: "New list", exact: true }).first().click();
    const field = screen.getByRole("textbox", { name: "List name" });
    await field.fill("Research");
    await userEvent.keyboard("{Enter}");
    await expect.element(screen.getByRole("alert")).toBeVisible();
    await expect.element(field).toHaveValue("Research");
    if (changed) await field.fill("Next");
    await screen.getByRole("button", { name: "Try again" }).click();
    await expect.poll(() => session.lists.map((list) => list.title)).toEqual(["Research"]);
    await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
    if (changed) await expect.element(field).toHaveValue("Next");
    else await expect.element(field).not.toBeInTheDocument();
  },
);

test("list editing leaves IME Escape to the input method", async () => {
  await page.viewport(1200, 900);
  const { screen } = await setup("all");
  await screen.getByRole("button", { name: "New list", exact: true }).first().click();
  const name = screen.getByRole("textbox", { name: "List name", exact: true });
  await name.fill("下書き");
  const input = name.element() as HTMLInputElement;
  for (const event of [
    new KeyboardEvent("keydown", {
      key: "Escape",
      isComposing: true,
      bubbles: true,
      cancelable: true,
    }),
    new KeyboardEvent("keydown", {
      key: "Escape",
      keyCode: 229,
      bubbles: true,
      cancelable: true,
    }),
  ]) {
    input.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
    await expect.element(name).toBeVisible();
    await expect.element(name).toHaveValue("下書き");
  }
  await userEvent.keyboard("{Escape}");
  await expect.element(name).not.toBeInTheDocument();
});

test("lists, priorities and subtasks form a persistent task workflow", async () => {
  await page.viewport(1500, 940);
  document.documentElement.dataset.theme = "dark";
  const { screen, session, server } = await setup("all");
  await screen.getByRole("button", { name: "New list", exact: true }).first().click();
  const name = screen.getByRole("textbox", { name: "List name", exact: true });
  await name.fill("Zephium");
  await name.click();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => session.lists.length).toBe(1);
  const list = session.lists[0]!;
  await session.saveList("Personal");
  await session.saveList("Reading");
  const id = (await session.create({
    title: "Bring Tasks to the quality of the browser",
    list: list.id,
    dueDate: dayKey(new Date()),
    priority: "high",
    context: { url: "https://github.com/zephium/browser", title: "Zephium · task experience" },
  }))!;
  await session.create({
    title: "Refine the new tab experience",
    list: list.id,
    dueDate: dayKey(new Date()),
  });
  await session.create({ title: "Review keyboard navigation", list: list.id });
  await session.create({ title: "Write the release notes", list: list.id });
  await session.reload();
  await screen
    .getByRole("button", { name: "Bring Tasks to the quality of the browser", exact: true })
    .click();
  const detail = screen.getByRole("complementary", { name: "Task detail" });
  await detail
    .getByRole("textbox", { name: "Description", exact: true })
    .fill(
      "A quiet place to plan your day and keep the context that matters.\n\nReview the full page, the compact panel, and the transitions between them.",
    );
  const subtask = detail.getByRole("textbox", { name: "Add a subtask…", exact: true });
  await subtask.fill("Review the full-page layout");
  await subtask.click();
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => {
      const task = server.records.get(id)?.draft.content;
      return task?.kind === "task" ? task.details.steps?.length : null;
    })
    .toBe(1);
  await subtask.fill("Check the narrow browser panel");
  await subtask.click();
  await userEvent.keyboard("{Enter}");
  await expect
    .element(detail.getByRole("checkbox", { name: "Review the full-page layout", exact: true }))
    .toBeVisible();
  await detail.getByRole("checkbox", { name: "Review the full-page layout", exact: true }).click();
  await expect
    .poll(() => {
      const task = server.records.get(id)?.draft.content;
      return task?.kind === "task" ? task.details.steps?.[0]?.completed : null;
    })
    .toBe(true);
  await page.screenshot({ path: "../../../../../target/tasks-qa/organized-dark.png" });
  document.documentElement.dataset.theme = "light";
  await page.screenshot({ path: "../../../../../target/tasks-qa/organized-light.png" });
  await session.flush();
  await session.reload();
  expect(session.rows.find((row) => row.id === id)?.priority).toBe("high");
  expect(session.rows.find((row) => row.id === id)?.stepDone).toBe(1);
});
