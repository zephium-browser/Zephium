import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { tabFixture } from "$shared/testing/fixtures";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";
const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({ faviconProbe: async () => true, workCall: native.call });
});

const profile = "00000000000000000000000001";
const tabElement = "00000000000000000000000004";

function confirmInputMethod(field: Element) {
  for (const composition of [{ isComposing: true }, { keyCode: 229 }]) {
    const enter = new KeyboardEvent("keydown", {
      key: "Enter",
      ...composition,
      bubbles: true,
      cancelable: true,
    });
    expect(field.dispatchEvent(enter)).toBe(true);
  }
}

test.each(["checkbox", "link"] as const)(
  "using the attachment %s cannot submit the composer",
  async (control) => {
    const { screen, composer, environment, create, run } = await mountCanvas();
    vi.spyOn(environment, "flushView").mockResolvedValue(true);
    try {
      await composer.fill("Still deciding");
      await screen.getByRole("button", { name: "Add to canvas", exact: true }).click();
      if (control === "checkbox") {
        const all = screen.getByRole("checkbox", { name: /All open tabs/ });
        (all.element() as HTMLInputElement).focus();
        await userEvent.keyboard("{Enter}");
        await expect.element(all).not.toBeChecked();
      } else {
        await screen.getByRole("button", { name: "Links", exact: true }).click();
        await screen.getByPlaceholder("Paste a link").fill("https://example.com/notes");
        await screen.getByRole("button", { name: "Add", exact: true }).click();
        await expect.poll(() => vi.mocked(environment.edit).mock.calls.length).toBeGreaterThan(0);
        expect(environment.edit).toHaveBeenCalledWith(
          expect.objectContaining({
            kind: "add",
            reference: expect.objectContaining({ kind: "link" }),
          }),
        );
      }
      await environment.flushComposer();
      await new Promise(requestAnimationFrame);
      expect(create).not.toHaveBeenCalled();
      expect(run).not.toHaveBeenCalled();
      await expect.element(composer).toHaveValue("Still deciding");
    } finally {
      await screen.unmount();
      environment.dispose();
    }
  },
);

test("Enter in tab search leaves the draft for the composer to send", async () => {
  const { screen, composer, environment, create, run } = await mountCanvas();
  try {
    await composer.fill("Not ready to send");
    await screen.getByRole("button", { name: "Add to canvas", exact: true }).click();
    const search = screen.getByRole("searchbox", { name: "Search tabs" });
    await expect.element(search).toHaveFocus();
    await search.fill("Sprint");
    confirmInputMethod(search.element());
    await userEvent.keyboard("{Enter}");
    await environment.flushComposer();
    expect(create).not.toHaveBeenCalled();
    await expect.element(search).toHaveValue("Sprint");
    await expect.element(search).toHaveFocus();
    await expect.element(composer).toHaveValue("Not ready to send");

    await userEvent.keyboard("{Escape}");
    await composer.click();
    confirmInputMethod(composer.element());
    await environment.flushComposer();
    expect(create).not.toHaveBeenCalled();
    await userEvent.keyboard("{Enter}");
    await expect.poll(() => run.mock.calls.length).toBe(1);
    expect(create.mock.calls.map(([text]) => text)).toEqual(["Not ready to send"]);
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

async function mountCanvas() {
  await page.viewport(1200, 800);
  const { workSession } = await import("$domain/work");
  const { projection } = await import("./environment-fixtures");
  const snapshot: WorkEnvironmentSnapshot = {
    version: 1,
    id: "00000000000000000000000003",
    profile,
    space: "00000000000000000000000002",
    title: "Sprint",
    lifecycle: "active",
    revision: "1",
    elements: [{ id: tabElement, area: null, reference: { kind: "browser", tab: "tab-1" } }],
    areas: [],
    view: {
      revision: "1",
      x: 0,
      y: 0,
      zoom_milli: 1000,
      placements: [{ element: tabElement, x: 80, y: 80, width: 320, height: 200 }],
    },
  };
  native.call.mockResolvedValue({
    version: 1,
    profile,
    reply: { kind: "environment", reply: { kind: "snapshot", snapshot } },
  });
  const environment = new WorkEnvironmentSession(profile, snapshot.space);
  environment.snapshot = snapshot;
  environment.selected = snapshot.id;
  const objective = workSession(profile)!;
  vi.spyOn(objective, "start").mockResolvedValue();
  vi.spyOn(objective, "open").mockResolvedValue(true);
  const create = vi.spyOn(objective, "create").mockImplementation(async (text) => {
    objective.selected = "objective";
    objective.projection = {
      ...projection,
      executions: [],
      work: { ...projection.work, profile, status: "draft", objective: text },
    };
    return true;
  });
  const operation = vi.spyOn(objective.operations, "begin").mockImplementation(async (input) => ({
    id: "operation",
    input,
    state: { kind: "pending", work: "objective" },
  }));
  const run = vi.spyOn(objective, "run").mockResolvedValue(true);
  for (const spy of [create, operation, run]) spy.mockClear();
  vi.spyOn(environment, "edit").mockResolvedValue(true);
  const screen = await render(WorkEnvironmentWorkspace, {
    session: environment,
    tabs: [
      tabFixture({ id: "tab-1", title: "Sprint 42", url: "https://app.notion.com/p/Sprint-42" }),
    ],
    spaceName: "Personal",
    aiEnabled: true,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "720px";
  root.style.width = "1100px";
  const composer = screen.getByRole("textbox", { name: "What do you want to do?", exact: true });
  return { screen, environment, objective, snapshot, create, operation, run, composer };
}

test("all open tabs is consent for one request, shown in the composer", async () => {
  const { screen, environment, snapshot, run, composer } = await mountCanvas();
  await screen
    .getByRole("toolbar", { name: "Work tools" })
    .getByRole("button", { name: "Add to canvas", exact: true })
    .click();
  const all = screen.getByRole("checkbox", { name: /All open tabs/ });
  await expect
    .element(
      screen.getByText("Titles and addresses of the tabs in this window, not their contents", {
        exact: true,
      }),
    )
    .toBeVisible();
  await all.click();
  await expect.element(all).toBeChecked();
  await userEvent.keyboard("{Escape}");
  // Context is shown when the compact composer is engaged.
  await composer.click();
  await expect.element(screen.getByText("Using your open tabs", { exact: true })).toBeVisible();
  await composer.fill("What am I researching?");
  await screen.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(() => run.mock.calls.length).toBe(1);
  expect(run.mock.calls[0]![0]).toEqual({ environment: snapshot.id, items: [], tabs: true });
  // For this request only: the next one starts without it.
  await expect
    .element(screen.getByText("Using your open tabs", { exact: true }))
    .not.toBeInTheDocument();
  await screen.unmount();
  environment.dispose();
});

test.each([
  { choice: "Load saved version", mode: "load", expected: "Saved elsewhere", width: 480 },
  { choice: "Replace saved version", mode: "replace", expected: "Local edit", width: 1100 },
] as const)(
  "a draft conflict lets the user click $choice",
  async ({ choice, mode, expected, width }) => {
    const { screen, composer, environment, snapshot } = await mountCanvas();
    const peer = new WorkEnvironmentSession(profile, snapshot.space);
    const root = screen.container.querySelector<HTMLElement>(".environment")!;
    root.style.width = `${width}px`;
    await environment.flushComposer();
    peer.composer = "Saved elsewhere";
    expect(await peer.flushComposer()).toBe(true);
    await composer.fill("Local edit");
    expect(await environment.flushComposer()).toBe(false);
    expect(environment.composerFailure).toBe("conflict");

    const action = screen.getByRole("button", { name: choice });
    await expect.element(action).toBeVisible();
    const box = action.element().getBoundingClientRect();
    const hit = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
    expect(hit?.closest("button")).toBe(action.element());
    const resolve = environment.resolveComposer.bind(environment);
    let release!: () => void;
    const wait = new Promise<void>((done) => {
      release = done;
    });
    const recovery = vi.spyOn(environment, "resolveComposer").mockImplementation(async (op) => {
      await wait;
      return resolve(op);
    });
    try {
      await action.click();
      expect(recovery).toHaveBeenCalledExactlyOnceWith(mode);
      await expect
        .element(screen.getByRole("button", { name: "Load saved version" }))
        .toBeDisabled();
      await expect
        .element(screen.getByRole("button", { name: "Replace saved version" }))
        .toBeDisabled();
    } finally {
      release();
    }
    await expect.element(action).not.toBeInTheDocument();
    await expect.element(composer).toHaveValue(expected);
    const reader = new WorkEnvironmentSession(profile, snapshot.space);
    expect(await reader.flushComposer()).toBe(true);
    expect(reader.composer).toBe(expected);
    await screen.unmount();
    for (const owner of [environment, peer, reader]) owner.dispose();
  },
);

test("retrying a refused draft save from the keyboard returns to the composer", async () => {
  const { screen, composer, environment } = await mountCanvas();
  const { commands } = await import("$shared/ipc/bindings");
  const call = commands.workCall;
  const refused = vi.spyOn(commands, "workCall").mockImplementation(async (owner, request) => {
    if (request.kind === "environment" && request.request.kind === "composer_save")
      return { version: 1, profile: owner, reply: { kind: "error", error: "unavailable" } };
    return call(owner, request);
  });
  try {
    await composer.fill("Try saving this");
    expect(await environment.flushComposer()).toBe(false);
  } finally {
    refused.mockRestore();
  }
  const retry = screen.getByRole("button", { name: "Try again", exact: true });
  await expect.element(retry).toBeVisible();
  (retry.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(retry).not.toBeInTheDocument();
  await expect.element(composer).toHaveFocus();
  await expect.element(composer).toHaveValue("Try saving this");
  expect(environment.composerFailure).toBeNull();
  await screen.unmount();
  environment.dispose();
});
