import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkCallV1, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { tabFixture } from "$shared/testing/fixtures";
import { marquee } from "./marquee";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";
const native = vi.hoisted(() => ({ call: vi.fn(), begin: vi.fn(), status: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({
    faviconProbe: async () => true,
    workCall: native.call,
    workOperation: native.begin,
    workOperationStatus: native.status,
  });
});

const profile = "00000000000000000000000001";
const tabElement = "00000000000000000000000004";
// SHA-256 of the tab URL used by mountCanvas.
const tabItem = {
  element: tabElement,
  revision: "f32ff25d37acf6fecc25b611f103fa22dc1464b4674a6f9078e9729bb6899b4e",
};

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
  const environment = new WorkEnvironmentSession(profile, snapshot.space);
  native.call.mockImplementation(async (_profile: string, call: WorkCallV1) => {
    const current = environment.snapshot ?? snapshot;
    if (call.kind === "environment" && call.request.kind === "list") {
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: { kind: "page", works: [], next: null, selected: current.id },
        },
      };
    }
    if (call.kind === "environment" && call.request.kind === "checkpoint") {
      const { expected, view } = call.request;
      const revision = String(BigInt(expected) + 1n);
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "checkpointed",
            expected,
            applied_view_revision: revision,
            replayed: false,
            snapshot: { ...current, view: { ...view, revision } },
          },
        },
      };
    }
    const opened =
      call.kind === "environment" && call.request.kind === "open"
        ? { ...current, id: call.request.id }
        : current;
    return {
      version: 1,
      profile,
      reply: { kind: "environment", reply: { kind: "snapshot", snapshot: opened } },
    };
  });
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
    return "objective";
  });
  const operation = vi.spyOn(objective.operations, "begin").mockImplementation(async (input) => ({
    id: "operation",
    profile,
    input,
    state: {
      kind: "settled",
      response: {
        version: 1,
        profile,
        reply: { kind: "projection", projection: objective.projection! },
      },
    },
  }));
  objective.operations.jobs.clear();
  objective.failure = null;
  objective.delivery = "ready";
  const run = vi.spyOn(objective, "run");
  for (const spy of [create, operation, run]) spy.mockClear();
  vi.spyOn(environment, "edit").mockImplementation(async (edit, applied) => {
    const current = environment.snapshot!;
    if (edit.kind === "add" && edit.reference.kind === "objective") {
      environment.snapshot = {
        ...current,
        elements: [
          ...current.elements,
          { id: "request-card", area: null, reference: edit.reference },
        ],
      };
    } else if (edit.kind === "relate") {
      environment.snapshot = {
        ...current,
        relations: [
          ...(current.relations ?? []),
          {
            id: current.relations?.length ? `relation-${current.relations.length + 1}` : "relation",
            from: edit.from,
            to: edit.to,
            kind: edit.relation,
            origin: { kind: "user" },
          },
        ],
      };
    } else if (edit.kind === "unrelate") {
      environment.snapshot = {
        ...current,
        relations: current.relations?.filter((link) => link.id !== edit.relation),
      };
    }
    applied?.(environment.snapshot!, environment.snapshot!.revision);
    return true;
  });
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
  const composer = screen.getByRole("textbox", {
    name: /What do you want to do\?|Message the agent/,
  });
  return { screen, environment, objective, snapshot, create, operation, run, composer };
}

test.each(["draft edit", "canvas switch", "return to the original canvas"] as const)(
  "a %s while saving requires another Send",
  async (change) => {
    const { screen, composer, environment, snapshot, create, run } = await mountCanvas();
    const { OwnedObjects } = await import("$domain/resources");
    let finish!: (saved: boolean) => void;
    const wait = new Promise<boolean>((resolve) => {
      finish = resolve;
    });
    const flush = vi.spyOn(OwnedObjects.prototype, "flushAll").mockReturnValueOnce(wait);
    const prepare = vi.spyOn(environment, "prepareComposer");
    try {
      if (change === "return to the original canvas") {
        environment.show(snapshot.id);
        await environment.start("New work");
      }
      await composer.fill("First request");
      const send = screen.getByRole("button", { name: "Send", exact: true });
      await send.click();
      expect(flush).toHaveBeenCalledOnce();
      if (change === "draft edit") await composer.fill("A new draft");
      else if (change === "return to the original canvas") {
        expect(await environment.open("00000000000000000000000005")).toBe(true);
        expect(await environment.open(snapshot.id)).toBe(true);
      } else environment.snapshot = { ...snapshot, id: "00000000000000000000000005" };
      finish(true);
      await environment.flushComposer();
      expect(prepare).not.toHaveBeenCalled();
      expect(create).not.toHaveBeenCalled();
      expect(run).not.toHaveBeenCalled();
      const text = change === "draft edit" ? "A new draft" : "First request";
      await expect.element(composer).toHaveValue(text);
      const changed = screen.getByText("Draft changed. Send again when ready.");
      if (change === "draft edit") await expect.element(changed).toBeVisible();
      else expect(changed.query()).toBeNull();

      await send.click();
      await expect.poll(() => run.mock.calls.length).toBe(1);
      expect(create.mock.calls.map(([request]) => request)).toEqual([text]);
    } finally {
      finish(true);
      flush.mockRestore();
      await screen.unmount();
      environment.dispose();
    }
  },
);

async function selectTab(container: Element) {
  const card = () =>
    container.querySelector<HTMLElement>(`.svelte-flow__node[data-id="${tabElement}"]`);
  await expect.poll(card, { timeout: 10_000 }).not.toBeNull();
  await userEvent.click(card()!);
  await expect.element(card()!).toHaveClass("selected");
}

test.each(["navigation", "closed tab", "title change"] as const)(
  "a selected page keeps its address during a save (%s)",
  async (change) => {
    const { screen, composer, environment, snapshot, create, run } = await mountCanvas();
    const prepare = environment.prepareComposer.bind(environment);
    let finish!: () => void;
    const wait = new Promise<void>((resolve) => (finish = resolve));
    const save = vi.spyOn(environment, "prepareComposer").mockImplementationOnce(async () => {
      const draft = await prepare();
      await wait;
      return draft;
    });
    try {
      await selectTab(screen.container);
      await composer.fill("Use the selected page");
      const send = screen.getByRole("button", { name: "Send", exact: true });
      await send.click();
      await expect.poll(() => save.mock.calls.length).toBe(1);
      const page = tabFixture({
        id: "tab-1",
        title: "Renamed",
        url:
          change === "navigation"
            ? "https://example.com/other"
            : "https://app.notion.com/p/Sprint-42",
      });
      await screen.rerender({ tabs: change === "closed tab" ? [] : [page] });
      finish();
      if (change === "title change") {
        await expect.poll(() => run.mock.calls.length).toBe(1);
        expect(run.mock.calls[0]![0]).toMatchObject({ environment: snapshot.id, items: [tabItem] });
        return;
      }
      await environment.flushComposer();
      await new Promise(requestAnimationFrame);
      expect(create).not.toHaveBeenCalled();
      expect(run).not.toHaveBeenCalled();
      await expect.element(composer).toHaveValue("Use the selected page");
      await expect.element(screen.getByText("Draft changed. Send again when ready.")).toBeVisible();
    } finally {
      finish();
      await screen.unmount();
      environment.dispose();
    }
  },
);

test.each([16, 17])(
  "a request with %i selected pages respects the context limit",
  async (count) => {
    const { screen, composer, environment, snapshot, create, run } = await mountCanvas();
    const tabs = Array.from({ length: count }, (_, n) =>
      tabFixture({
        id: `tab-${n + 1}`,
        title: `Page ${n + 1}`,
        url: "https://app.notion.com/p/Sprint-42",
      }),
    );
    const elements = tabs.map((tab, n) => ({
      id: String(n + 4).padStart(26, "0"),
      area: null,
      reference: { kind: "browser" as const, tab: tab.id },
    }));
    environment.snapshot = {
      ...snapshot,
      elements,
      revision: "2",
      view: {
        ...snapshot.view,
        revision: "2",
        placements: elements.map(({ id }, n) => ({
          element: id,
          x: 80 + (n % 5) * 195,
          y: 120 + Math.floor(n / 5) * 126,
          width: 184,
          height: 96,
        })),
      },
    };
    try {
      await screen.rerender({ tabs });
      await expect
        .poll(() => screen.container.querySelectorAll(".work-drag-handle").length, {
          timeout: 10_000,
        })
        .toBe(count);
      const flow = screen.container.querySelector(".svelte-flow")!.getBoundingClientRect();
      await userEvent.keyboard("{Shift>}");
      try {
        await marquee(
          screen.container,
          [flow.left + 50, flow.top + 95],
          [flow.left + 1070, flow.top + 620],
        );
      } finally {
        await userEvent.keyboard("{/Shift}");
      }
      await expect
        .element(screen.getByRole("toolbar", { name: `${count} selected` }))
        .toBeVisible();
      await composer.fill("Compare the selected pages");
      const send = screen.getByRole("button", { name: "Send", exact: true });
      if (count === 16) {
        await send.click();
        await expect.poll(() => run.mock.calls[0]?.[0]?.items.length).toBe(count);
        return;
      }
      await userEvent.keyboard("{Enter}");
      await expect
        .element(
          screen.getByText("The selection is too large for one request. Select fewer objects."),
        )
        .toBeVisible();
      await expect.element(send).toBeDisabled();
      expect(create).not.toHaveBeenCalled();
      expect(run).not.toHaveBeenCalled();
      await expect.element(composer).toHaveValue("Compare the selected pages");
      expect(screen.getByText("Draft changed. Send again when ready.").query()).toBeNull();
    } finally {
      await screen.unmount();
      environment.dispose();
    }
  },
);

test("a card selected during a save needs a new Send", async () => {
  const { screen, composer, environment, snapshot, create, run } = await mountCanvas();
  const prepare = environment.prepareComposer.bind(environment);
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => (finish = resolve));
  const save = vi.spyOn(environment, "prepareComposer").mockImplementationOnce(async () => {
    const draft = await prepare();
    await wait;
    return draft;
  });
  try {
    await composer.fill("Use just the chosen context");
    const send = screen.getByRole("button", { name: "Send", exact: true });
    await send.click();
    await expect.poll(() => save.mock.calls.length).toBe(1);
    await selectTab(screen.container);
    finish();
    await environment.flushComposer();
    await new Promise(requestAnimationFrame);
    expect(create).not.toHaveBeenCalled();
    await expect.element(screen.getByText("Draft changed. Send again when ready.")).toBeVisible();
    await expect.element(composer).toHaveValue("Use just the chosen context");
    await send.click();
    await expect.poll(() => run.mock.calls.length).toBe(1);
    expect(run.mock.calls[0]![0]).toMatchObject({ environment: snapshot.id, items: [tabItem] });
  } finally {
    finish();
    await screen.unmount();
    environment.dispose();
  }
});

test.each(["attach", "open"] as const)(
  "a failed %s can resume the same request without creating another objective",
  async (step) => {
    const { screen, composer, environment, objective, create, run } = await mountCanvas();
    const attach = vi.mocked(environment.edit);
    if (step === "attach") attach.mockResolvedValueOnce(false);
    else vi.mocked(objective.open).mockResolvedValueOnce(false);
    await composer.fill("Continue the saved request");
    await screen.getByRole("button", { name: "Send", exact: true }).click();
    await expect.poll(() => environment.objectiveToAttach).toBe("objective");
    expect(run).not.toHaveBeenCalled();
    await expect.element(composer).toHaveValue("Continue the saved request");
    const resume = screen.getByRole("button", { name: "Continue sending" });
    await expect.element(resume).toBeEnabled();
    await resume.click();
    await expect.poll(() => run.mock.calls.length).toBe(1);
    expect(create).toHaveBeenCalledOnce();
    expect(attach).toHaveBeenCalledTimes(step === "attach" ? 2 : 1);
    expect(environment.objectiveSubmission).toBeNull();
    await expect.element(composer).toHaveValue("");
    await screen.unmount();
    environment.dispose();
  },
);

test("a removed request card and its links are restored before resuming", async () => {
  const { screen, composer, environment, snapshot, objective, create, run } = await mountCanvas();
  vi.mocked(objective.open).mockResolvedValueOnce(false);
  await composer.fill("Compare the selected tabs");
  await screen.getByRole("button", { name: "Send", exact: true }).click();
  const resume = screen.getByRole("button", { name: "Continue sending" });
  await expect.element(resume).toBeEnabled();
  const context = { environment: snapshot.id, items: [tabItem] };
  environment.objectiveSubmission = { ...environment.objectiveSubmission!, context };
  environment.snapshot = snapshot;
  await resume.click();
  await expect.poll(() => run.mock.calls.length).toBe(1);
  expect(create).toHaveBeenCalledOnce();
  expect(vi.mocked(environment.edit).mock.calls.map(([edit]) => edit.kind)).toEqual([
    "add",
    "add",
    "relate",
  ]);
  expect(environment.snapshot?.relations).toContainEqual(
    expect.objectContaining({ from: "request-card", to: tabElement, kind: "uses" }),
  );
  expect(run.mock.calls[0]![0]).toEqual(context);
  await screen.unmount();
  environment.dispose();
});

test.each(["rename", "replacement"] as const)(
  "a link receipt replayed after a %s only removes a connection it can identify",
  async (change) => {
    const { screen, composer, environment, operation } = await mountCanvas();
    const edit = vi.mocked(environment.edit);
    const apply = edit.getMockImplementation()!;
    edit.mockImplementation((mutation, applied) =>
      mutation.kind === "relate"
        ? WorkEnvironmentSession.prototype.edit.call(environment, mutation, applied)
        : apply(mutation, applied),
    );
    const call = native.call.getMockImplementation()!;
    const commands: string[] = [];
    native.call.mockImplementation(async (owner: string, input: WorkCallV1) => {
      if (input.kind !== "environment" || input.request.kind !== "command")
        return call(owner, input);
      commands.push(input.request.command);
      if (commands.length === 1) throw new Error("lost receipt");
      const current = environment.snapshot!;
      const issued = BigInt(current.revision) + 1n;
      return {
        version: 1,
        profile,
        reply: {
          kind: "environment",
          reply: {
            kind: "applied",
            command: input.request.command,
            applied_revision: String(issued),
            applied_view_revision: current.view.revision,
            replayed: true,
            snapshot: {
              ...current,
              title: change === "rename" ? "Renamed" : current.title,
              revision: String(issued + (change === "rename" ? 1n : 2n)),
              relations: [
                {
                  id: "observed-link",
                  from: "request-card",
                  to: tabElement,
                  kind: "uses",
                  origin: { kind: "user" },
                },
              ],
            },
          },
        },
      };
    });
    try {
      await selectTab(screen.container);
      await composer.fill("Look at this tab");
      await screen.getByRole("button", { name: "Send", exact: true }).click();
      await expect.poll(() => environment.delivery).toBe("unknown");
      expect(await environment.retry()).toBe(true);
      expect(commands).toEqual([commands[0], commands[0]]);
      await screen.rerender({
        tabs: [tabFixture({ id: "tab-1", url: "https://example.test/other" })],
      });
      const remove = screen.getByRole("button", { name: "Remove affected items" });
      await expect.element(remove).toBeEnabled();
      const warning = screen.getByText("Some connections may have changed elsewhere.");
      if (change === "replacement") await expect.element(warning).toBeVisible();
      else expect(warning.query()).toBeNull();
      await remove.click();
      await expect.element(screen.getByRole("button", { name: "Continue sending" })).toBeEnabled();
      expect(environment.snapshot?.relations?.map((link) => link.id)).toEqual(
        change === "rename" ? [] : ["observed-link"],
      );
      expect(operation).not.toHaveBeenCalled();
    } finally {
      await screen.unmount();
      environment.dispose();
    }
  },
);

test("removing a changed tab drops only this request's link before retry", async () => {
  const { screen, composer, environment, objective, operation } = await mountCanvas();
  try {
    await selectTab(screen.container);
    vi.mocked(objective.open).mockResolvedValueOnce(false);
    await composer.fill("Look at this tab");
    await screen.getByRole("button", { name: "Send", exact: true }).click();
    const resume = screen.getByRole("button", { name: "Continue sending" });
    await expect.element(resume).toBeEnabled();
    const linked = environment.snapshot!;
    const relation = linked.relations![0]!;
    expect(relation).toMatchObject({ kind: "uses", from: "request-card", to: tabElement });
    const other = { ...relation, kind: "supports" as const, id: "another-link" };
    environment.snapshot = { ...linked, relations: [relation, other] };
    await screen.rerender({
      tabs: [tabFixture({ id: "tab-1", url: "https://example.test/other" })],
    });
    const remove = screen.getByRole("button", { name: "Remove affected items" });
    vi.mocked(environment.edit).mockResolvedValueOnce(false);
    await remove.click();
    await expect.element(remove).toBeEnabled();
    expect(environment.snapshot?.relations).toEqual([relation, other]);
    await remove.click();
    await expect.element(resume).toBeEnabled();
    expect(environment.snapshot?.relations).toEqual([other]);
    expect(operation).not.toHaveBeenCalled();
    await resume.click();
    await expect.poll(() => operation.mock.calls.length).toBe(1);
    expect(operation.mock.calls[0]![0]).not.toHaveProperty("context");
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test.each(["missing", "changed"] as const)(
  "resuming with %s context requires a separate choice before running",
  async (change) => {
    const { screen, composer, environment, snapshot, objective, create, run } = await mountCanvas();
    vi.mocked(objective.open).mockResolvedValueOnce(false);
    await composer.fill("Check the attached files");
    await screen.getByRole("button", { name: "Send", exact: true }).click();
    const resume = screen.getByRole("button", { name: "Continue sending" });
    await expect.element(resume).toBeEnabled();
    const items =
      change === "missing" ? [tabItem, { element: "removed", revision: "7" }] : [tabItem];
    environment.objectiveSubmission = {
      ...environment.objectiveSubmission!,
      context: { environment: snapshot.id, items, tabs: true },
    };
    if (change === "changed") {
      await expect.element(resume).toBeEnabled();
      await screen.rerender({
        tabs: [tabFixture({ id: "tab-1", url: "https://example.test/other" })],
      });
    }
    const remove = screen.getByRole("button", { name: "Remove affected items" });
    await expect.element(remove).toBeVisible();
    expect(resume.query()).toBeNull();
    await remove.click();
    await expect.element(resume).toBeEnabled();
    expect(environment.edit).toHaveBeenCalledOnce();
    expect(run).not.toHaveBeenCalled();
    await resume.click();
    await expect.poll(() => run.mock.calls.length).toBe(1);
    expect(create).toHaveBeenCalledOnce();
    expect(vi.mocked(environment.edit).mock.calls.map(([edit]) => edit.kind)).toEqual(
      change === "missing" ? ["add", "relate"] : ["add"],
    );
    expect(run.mock.calls[0]![0]).toEqual({
      environment: snapshot.id,
      items: change === "missing" ? [tabItem] : [],
      tabs: true,
    });
    await screen.unmount();
    environment.dispose();
  },
);

test("a start set aside is confirmed in the background without another send", async () => {
  const { screen, composer, environment, objective, operation } = await mountCanvas();
  operation.mockRestore();
  native.begin.mockReset().mockImplementation((_owner, id) => ({
    version: 1,
    profile,
    operation: id,
    state: { kind: "pending", work: "objective" },
  }));
  let finished = false;
  native.status.mockReset().mockImplementation((_owner, work, id) => ({
    version: 1,
    profile,
    operation: id,
    state: finished
      ? {
          kind: "settled",
          response: {
            version: 1,
            profile,
            reply: { kind: "projection", projection: objective.projection! },
          },
        }
      : { kind: "pending", work },
  }));
  objective.operations.start();
  try {
    await composer.fill("Run once");
    await screen.getByRole("button", { name: "Send", exact: true }).click();
    await screen.getByRole("button", { name: "Set aside" }).click();
    await expect.element(composer).toBeEnabled();
    await expect.element(composer).toHaveValue("Run once");
    const check = screen.getByRole("button", { name: "Refresh current state" });
    await expect.element(check).toBeEnabled();
    finished = true;
    await objective.operations.reconcile();
    await expect.element(check).not.toBeInTheDocument();
    await expect.element(composer).toHaveValue("");
    expect(environment.objectiveSubmission).toBeNull();
    expect(environment.objectiveToAttach).toBeNull();
    expect(native.begin).toHaveBeenCalledOnce();
  } finally {
    objective.operations.stop();
    await screen.unmount();
    environment.dispose();
  }
});

test("returning to an empty canvas checks a start set aside elsewhere", async () => {
  const { screen, composer, environment, objective, operation, snapshot } = await mountCanvas();
  operation.mockRestore();
  native.begin.mockReset().mockImplementation((_owner, id) => ({
    version: 1,
    profile,
    operation: id,
    state: { kind: "pending", work: "objective" },
  }));
  native.status.mockReset().mockImplementation((_owner, _work, id) => ({
    version: 1,
    profile,
    operation: id,
    state: { kind: "refused", error: "conflict" },
  }));
  try {
    await composer.fill("Run once");
    await screen.getByRole("button", { name: "Send", exact: true }).click();
    await screen.getByRole("button", { name: "Set aside" }).click();
    await screen.unmount();
    const [id] = environment.waitingStarts.keys();
    expect(id).toBeTruthy();
    const another = "00000000000000000000000008";
    environment.snapshot = { ...snapshot, id: another, elements: [] };
    environment.selected = another;
    objective.selected = null;
    vi.mocked(objective.start).mockRestore();
    const reopened = await render(WorkEnvironmentWorkspace, {
      session: environment,
      tabs: [],
      spaceName: "Personal",
      aiEnabled: true,
      onopen: vi.fn(),
      onnewtab: vi.fn(),
    });
    try {
      await expect.poll(() => environment.waitingStarts.size).toBe(0);
      expect(native.status).toHaveBeenCalledWith(profile, "objective", id, false);
      expect(environment.selected).toBe(another);
      expect(objective.selected).toBeNull();
      expect(environment.composer).toBe("Run once");
      expect(native.begin).toHaveBeenCalledOnce();
    } finally {
      await reopened.unmount();
    }
  } finally {
    objective.stopObserving();
    environment.dispose();
  }
});

test("a refusal after queueing keeps the card and lets the user cancel without losing edits", async () => {
  const { screen, composer, environment, objective, operation, create } = await mountCanvas();
  operation.mockRestore();
  native.begin.mockReset().mockImplementation((_owner, id) => ({
    version: 1,
    profile,
    operation: id,
    state: { kind: "pending", work: "objective" },
  }));
  let refused = false;
  native.status.mockReset().mockImplementation((_owner, work, id) => ({
    version: 1,
    profile,
    operation: id,
    state: refused ? { kind: "refused", error: "unavailable" } : { kind: "pending", work },
  }));
  objective.operations.start();
  try {
    await composer.fill("Preserve the request");
    await screen.getByRole("button", { name: "Send", exact: true }).click();
    await expect.poll(() => native.begin.mock.calls.length).toBe(1);
    await new Promise(requestAnimationFrame);
    await environment.flushComposer();
    expect(environment.composer).toBe("Preserve the request");
    await expect.element(composer).toBeDisabled();
    const cancel = screen.getByRole("button", { name: "Cancel", exact: true });
    const resume = screen.getByRole("button", { name: "Continue sending" });
    expect(cancel.query()).toBeNull();
    expect(resume.query()).toBeNull();
    refused = true;
    await objective.operations.reconcile();
    await expect.element(resume).toBeEnabled();
    await expect.element(composer).toHaveValue("Preserve the request");
    expect(environment.objectiveToAttach).toBe("objective");
    environment.composer = "My newer words";
    await cancel.click();
    await expect.element(composer).toBeEnabled();
    await expect.element(composer).toHaveValue("My newer words");
    expect(environment.objectiveSubmission).toBeNull();
    expect(environment.objectiveToAttach).toBeNull();
    expect(create).toHaveBeenCalledOnce();
    expect(native.begin).toHaveBeenCalledOnce();
  } finally {
    objective.operations.stop();
    await screen.unmount();
    environment.dispose();
  }
});

test.each(["edited", "started"] as const)(
  "Continue cannot send a request %s in a different window",
  async (change) => {
    const { screen, composer, environment, objective, operation, create } = await mountCanvas();
    vi.mocked(objective.open).mockResolvedValueOnce(false);
    try {
      await composer.fill("The original words");
      await screen.getByRole("button", { name: "Send", exact: true }).click();
      const resume = screen.getByRole("button", { name: "Continue sending" });
      await expect.element(resume).toBeEnabled();
      const current = objective.projection!;
      const { projection } = await import("./environment-fixtures");
      objective.projection = {
        ...current,
        executions: change === "started" ? projection.executions : [],
        work: {
          ...current.work,
          objective: change === "edited" ? "An edit from another window" : current.work.objective,
          revision: "5",
        },
      };
      await resume.click();
      await expect.element(composer).toBeEnabled();
      expect(operation).not.toHaveBeenCalled();
      expect(create).toHaveBeenCalledOnce();
      await expect.element(composer).toHaveValue("The original words");
      await expect.element(screen.getByText("Draft changed. Send again when ready.")).toBeVisible();
      expect(environment.objectiveSubmission).toBeNull();
      expect(environment.objectiveToAttach).toBeNull();
    } finally {
      await screen.unmount();
      environment.dispose();
    }
  },
);

test.each(["pending", "unknown"] as const)(
  "a %s start needs its own reply even when another run used the same words",
  async (kind) => {
    const { screen, composer, environment, objective, operation } = await mountCanvas();
    operation.mockImplementationOnce(async (input) => ({
      id: "waiting",
      profile,
      input,
      state: kind === "pending" ? { kind, work: "objective" } : { kind },
    }));
    try {
      await selectTab(screen.container);
      await composer.fill("Run these words");
      const field = composer.element();
      await screen.getByRole("button", { name: "Send", exact: true }).click();
      await expect.poll(() => operation.mock.calls.length).toBe(1);
      const { projection, requestedPlan } = await import("./environment-fixtures");
      const execution = structuredClone(projection.executions[0]!);
      execution.authorization = "user_directed_agent";
      execution.status = "running";
      execution.spec.plan_revision = "5";
      execution.approved_revision = "6";
      execution.spec.request = "Different words";
      const current = objective.projection!;
      const plan = requestedPlan("Run these words");
      const work = { ...current.work, revision: "6", plan };
      objective.projection = { ...current, work, executions: [execution] };
      await new Promise(requestAnimationFrame);
      expect(environment.composer).toBe("Run these words");
      const matching = { ...execution, spec: { ...execution.spec, request: "Run these words" } };
      objective.projection = {
        ...current,
        work: { ...work, plan: { ...plan, basis_revision: "3" } },
        executions: [matching],
      };
      await new Promise(requestAnimationFrame);
      expect(environment.composer).toBe("Run these words");
      // The projection has matching words and revision but no identity for our submission.
      objective.projection = { ...current, work, executions: [matching] };
      await new Promise(requestAnimationFrame);
      const held = environment.objectiveSubmission;
      expect(held?.context?.items).toEqual([tabItem]);
      expect(held?.operation?.id).toBe("waiting");
      await expect.element(field).toHaveValue("Run these words");
      vi.spyOn(objective.operations, "reconcile").mockImplementationOnce(async () => {
        held!.operation!.state = {
          kind: "settled",
          response: {
            version: 1,
            profile,
            reply: { kind: "projection", projection: objective.projection! },
          },
        };
      });
      await screen.getByRole("button", { name: "Refresh current state" }).click();
      await expect.poll(() => environment.objectiveSubmission).toBeNull();
      await expect.element(field).toBeEnabled();
      await expect.element(field).toHaveValue("");
      expect(operation).toHaveBeenCalledOnce();
      expect(objective.delivery).toBe("ready");
      expect(objective.failure).toBeNull();
    } finally {
      await screen.unmount();
      environment.dispose();
    }
  },
);

test("a failed subscription before sending leaves a draft that can be cancelled", async () => {
  const { screen, composer, environment, objective, create, operation } = await mountCanvas();
  vi.mocked(objective.start).mockRejectedValueOnce(new Error("offline"));
  try {
    await composer.fill("Stay here");
    const send = screen.getByRole("button", { name: "Send", exact: true });
    await send.click();
    await screen.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect.element(composer).toHaveValue("Stay here");
    await expect.element(send).toBeEnabled();
    expect(create).not.toHaveBeenCalled();
    expect(operation).not.toHaveBeenCalled();
    await send.click();
    await expect.element(composer).toHaveValue("");
    expect(operation).toHaveBeenCalledOnce();
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test("Steer keeps Send from dispatching the same follow-up while saving", async () => {
  const { screen, composer, environment, objective, create, operation } = await mountCanvas();
  const { projection } = await import("./environment-fixtures");
  const steer = vi.spyOn(objective, "steer").mockResolvedValue(true).mockClear();
  let release!: () => void;
  const wait = new Promise<void>((resolve) => (release = resolve));
  try {
    await composer.fill("Start a report");
    const send = screen.getByRole("button", { name: "Send", exact: true });
    await send.click();
    await expect.poll(() => environment.composer).toBe("");
    objective.projection = {
      ...projection,
      work: { ...projection.work, profile, id: "objective" },
      executions: [{ ...projection.executions[0]!, id: "live", status: "running" }],
    };
    const followup = screen.getByRole("textbox", { name: "Add to this…" });
    await followup.fill("Check the totals");
    const prepare = environment.prepareComposer.bind(environment);
    const saving = vi.spyOn(environment, "prepareComposer").mockImplementationOnce(async () => {
      const submitted = await prepare();
      await wait;
      return submitted;
    });
    await screen.getByRole("button", { name: "Steer", exact: true }).click();
    expect(saving).toHaveBeenCalledOnce();
    await followup.click();
    await userEvent.keyboard("{Enter}");
    expect(saving).toHaveBeenCalledOnce();
    await expect.element(send).toBeDisabled();
    expect(steer).not.toHaveBeenCalled();
    release();
    await expect.poll(() => environment.composer).toBe("");
    expect(steer).toHaveBeenCalledExactlyOnceWith("Check the totals");
    expect(create).toHaveBeenCalledOnce();
    expect(operation).toHaveBeenCalledOnce();
  } finally {
    release();
    steer.mockRestore();
    await screen.unmount();
    environment.dispose();
  }
});

test.each(["same", "replaced"])(
  "a follow-up stays with the %s execution while saving",
  async (change) => {
    const { screen, composer, environment, snapshot, objective, create, operation } =
      await mountCanvas();
    const { projection } = await import("./environment-fixtures");
    const steer = vi.spyOn(objective, "steer").mockResolvedValue(true).mockClear();
    const text = "Check the totals";
    operation.mockImplementationOnce(async (input) => ({
      id: "waiting",
      profile,
      input,
      state: { kind: "unknown" },
    }));
    try {
      await composer.fill(text);
      const send = screen.getByRole("button", { name: "Send", exact: true });
      await send.click();
      await screen.getByRole("button", { name: "Set aside" }).click();
      const another = "00000000000000000000000007";
      environment.snapshot = {
        ...snapshot,
        id: another,
        elements: [
          { id: "other-card", area: null, reference: { kind: "objective", objective: "other" } },
        ],
      };
      environment.selected = another;
      objective.selected = "other";
      const run = { ...projection.executions[0]!, id: "live", status: "running" as const };
      const current = {
        ...projection,
        work: { ...projection.work, profile, id: "other" },
        executions: [run],
      };
      objective.projection = current;
      // Identical words can be a follow-up on another live Work.
      if (change === "replaced") environment.composer = "An unrelated follow-up";
      await expect.element(send).toBeEnabled();
      const prepare = environment.prepareComposer.bind(environment);
      vi.spyOn(environment, "prepareComposer").mockImplementationOnce(async () => {
        const draft = await prepare();
        objective.projection = {
          ...current,
          work: { ...current.work, revision: "9" },
          executions:
            change === "same"
              ? [{ ...run }]
              : [
                  { ...run, status: "completed" },
                  { ...run, id: "later" },
                ],
        };
        return draft;
      });
      await send.click();
      if (change === "same") {
        await expect.poll(() => environment.composer).toBe("");
        expect(steer).toHaveBeenCalledExactlyOnceWith(text);
      } else {
        await expect
          .element(
            screen.getByText("The active run changed. Check your message before sending again."),
          )
          .toBeVisible();
        expect(steer).not.toHaveBeenCalled();
        expect(environment.composer).toBe("An unrelated follow-up");
      }
      expect(environment.waitingStarts.has("waiting")).toBe(true);
      expect(operation).toHaveBeenCalledOnce();
      expect(create).toHaveBeenCalledOnce();
    } finally {
      steer.mockRestore();
      await screen.unmount();
      environment.dispose();
    }
  },
);

test("setting aside a missing start lets another canvas send without repeating the request", async () => {
  const { screen, composer, environment, snapshot, objective, create, operation } =
    await mountCanvas();
  operation.mockImplementationOnce(async (input) => ({
    id: "missing",
    profile,
    input,
    state: { kind: "unknown" },
  }));
  const refresh = vi.spyOn(objective.operations, "reconcile").mockResolvedValue().mockClear();
  try {
    await composer.fill("Run once");
    const send = screen.getByRole("button", { name: "Send", exact: true });
    await send.click();
    const check = screen.getByRole("button", { name: "Refresh current state" });
    await check.click();
    const first = environment.objectiveSubmission!.operation!;
    expect(await environment.flushView()).toBe(true);
    const original = environment.snapshot!;
    const projection = objective.projection!;
    environment.snapshot = { ...snapshot, id: "00000000000000000000000006" };
    environment.selected = environment.snapshot.id;
    await screen.getByRole("button", { name: "Set aside" }).click();
    await expect.element(composer).toBeEnabled();
    await expect.element(composer).toHaveValue("Run once");
    await expect.element(send).toBeDisabled();
    await composer.fill("  Run once  ");
    await userEvent.keyboard("{Enter}");
    await environment.flushComposer();
    expect(create).toHaveBeenCalledOnce();
    expect(operation).toHaveBeenCalledOnce();
    expect(environment.disposable).toBe(false);

    create.mockImplementationOnce(async (text) => {
      objective.selected = "another";
      objective.projection = {
        ...projection,
        work: { ...projection.work, id: "another", objective: text },
      };
      return "another";
    });
    await composer.fill("A different request");
    await expect.element(send).toBeEnabled();
    await send.click();
    await expect.element(composer).toHaveValue("");
    expect(create.mock.calls.map(([text]) => text)).toEqual(["Run once", "A different request"]);
    expect(operation).toHaveBeenCalledTimes(2);

    expect(await environment.flushView()).toBe(true);
    environment.snapshot = original;
    environment.selected = original.id;
    await composer.fill("Run once");
    await expect.element(send).toBeDisabled();
    refresh.mockImplementationOnce(async () => {
      first.state = { kind: "refused", error: "conflict" };
    });
    await check.click();
    await expect.element(send).toBeEnabled();
    await expect.element(composer).toHaveValue("Run once");
    expect(refresh).toHaveBeenCalledTimes(2);
    expect(operation).toHaveBeenCalledTimes(2);
  } finally {
    await screen.unmount();
    environment.dispose();
  }
});

test.each(["untouched", "edited"] as const)(
  "a start set aside can still confirm its own %s draft",
  async (draft) => {
    const { screen, composer, environment, objective, create, operation } = await mountCanvas();
    operation.mockImplementationOnce(async (input) => ({
      id: "queued",
      profile,
      input,
      state: { kind: "pending", work: "objective" },
    }));
    try {
      await composer.fill("Still queued");
      const send = screen.getByRole("button", { name: "Send", exact: true });
      await send.click();
      const aside = screen.getByRole("button", { name: "Set aside" });
      await expect.element(aside).toBeEnabled();
      const first = environment.objectiveSubmission!.operation!;
      await aside.click();
      if (draft === "edited") await composer.fill("Later words");
      await expect.element(send).toBeDisabled();
      vi.spyOn(objective.operations, "reconcile").mockImplementationOnce(async () => {
        first.state = {
          kind: "settled",
          response: {
            version: 1,
            profile,
            reply: { kind: "projection", projection: objective.projection! },
          },
        };
      });
      const check = screen.getByRole("button", { name: "Refresh current state" });
      if (draft === "edited") {
        vi.mocked(objective.start).mockRejectedValueOnce(new Error("offline"));
        await check.click();
        await expect
          .element(screen.getByText("Work could not confirm this. Refresh to see where it stands."))
          .toBeVisible();
        await expect.element(send).toBeDisabled();
        await expect.element(composer).toHaveValue("Later words");
      }
      await check.click();
      await expect.element(check).not.toBeInTheDocument();
      await expect.element(composer).toHaveValue(draft === "edited" ? "Later words" : "");
      expect(operation).toHaveBeenCalledOnce();
      expect(create).toHaveBeenCalledOnce();
    } finally {
      await screen.unmount();
      environment.dispose();
    }
  },
);

test("a refused run keeps the request and its words until the same card is admitted", async () => {
  const { screen, composer, environment, create, operation } = await mountCanvas();
  operation.mockImplementationOnce(async (input) => ({
    id: "refused",
    profile,
    input,
    state: { kind: "refused", error: "conflict" },
  }));
  await composer.fill("Keep these words");
  await screen.getByRole("button", { name: "Send", exact: true }).click();
  await expect.poll(() => operation.mock.calls.length).toBe(1);
  await expect.element(composer).toHaveValue("Keep these words");
  expect(environment.objectiveToAttach).toBe("objective");
  await screen.getByRole("button", { name: "Continue sending" }).click();
  await expect.element(composer).toHaveValue("");
  expect(operation).toHaveBeenCalledTimes(2);
  expect(create).toHaveBeenCalledOnce();
  expect(environment.edit).toHaveBeenCalledOnce();
  expect(environment.objectiveSubmission).toBeNull();
  await screen.unmount();
  environment.dispose();
});

test.each(["settled", "refused"] as const)(
  "a lost admission reply checks the same operation before a %s result",
  async (kind) => {
    const { screen, composer, environment, objective, create, operation } = await mountCanvas();
    operation.mockImplementationOnce(async (input) => ({
      id: "unconfirmed",
      profile,
      input,
      state: { kind: "unknown" },
    }));
    const refresh = vi.spyOn(objective.operations, "reconcile").mockResolvedValue().mockClear();
    await composer.fill("Ask just once");
    await screen.getByRole("button", { name: "Send", exact: true }).click();
    const check = screen.getByRole("button", { name: "Refresh current state" });
    await expect.element(check).toBeEnabled();
    await check.click();
    await expect.element(check).toBeEnabled();
    await expect.element(composer).toHaveValue("Ask just once");
    expect(operation).toHaveBeenCalledOnce();
    const held = environment.objectiveSubmission!.operation!;
    expect(held.id).toBe("unconfirmed");
    expect(screen.getByRole("button", { name: "Cancel", exact: true }).query()).toBeNull();
    refresh.mockImplementationOnce(async () => {
      held.state =
        kind === "settled"
          ? {
              kind,
              response: {
                version: 1,
                profile,
                reply: { kind: "projection", projection: objective.projection! },
              },
            }
          : { kind, error: "conflict" };
    });
    await check.click();
    await expect.element(check).not.toBeInTheDocument();
    expect(refresh).toHaveBeenCalledTimes(2);
    expect(operation).toHaveBeenCalledOnce();
    if (kind === "refused") {
      await expect.element(composer).toHaveValue("Ask just once");
      await screen.getByRole("button", { name: "Continue sending" }).click();
      expect(operation).toHaveBeenCalledTimes(2);
    }
    await expect.element(composer).toHaveValue("");
    expect(create).toHaveBeenCalledOnce();
    expect(environment.edit).toHaveBeenCalledOnce();
    expect(environment.objectiveSubmission).toBeNull();
    await screen.unmount();
    environment.dispose();
  },
);

test.each(["refused", "unknown", "other work", "other run", "other canvas"])(
  "retrying a part only queues a known refusal on the same visit (%s)",
  async (change) => {
    const { screen, composer, environment, objective } = await mountCanvas();
    const { projection } = await import("./environment-fixtures");
    const run = {
      ...projection.executions[0]!,
      id: "run",
      status: "running" as const,
      parts: [
        {
          id: "research",
          title: "Sources",
          helper: "research" as const,
          goal: "Compare sources",
          state: "failed" as const,
          need: { kind: "retry" as const, reason: "not_found" as const },
        },
      ],
    };
    const active = { ...projection, work: { ...projection.work, profile }, executions: [run] };
    const enqueue = vi.spyOn(objective, "enqueue").mockReturnValue(true);
    const call = native.call.getMockImplementation()!;
    const attempts: string[] = [];
    native.call.mockImplementation(async (owner: string, input: WorkCallV1) => {
      if (input.kind === "query" && input.request.query.kind === "projection")
        return { version: 1, profile, reply: { kind: "projection", projection: active } };
      if (input.kind !== "execute" || input.command.intent.kind !== "steer")
        return call(owner, input);
      attempts.push(input.command.intent.text);
      if (change === "other work") {
        objective.selected = "other";
        objective.projection = { ...active, work: { ...active.work, id: "other" } };
      }
      if (change === "other run")
        objective.projection = { ...active, executions: [{ ...run, id: "next" }] };
      if (change === "other canvas")
        environment.snapshot = { ...environment.snapshot!, id: "elsewhere" };
      return {
        version: 1,
        profile,
        reply: { kind: "error", error: change === "unknown" ? "outcome_unknown" : "conflict" },
      };
    });
    try {
      await composer.fill("Compare sources");
      await screen.getByRole("button", { name: "Send", exact: true }).click();
      await expect.poll(() => environment.composer).toBe("");
      objective.projection = active;
      await screen.getByRole("button", { name: "Try again", exact: true }).click();
      await expect
        .poll(() => objective.delivery)
        .toBe(change === "unknown" ? "unknown" : "conflict");
      expect(attempts).toEqual(["Try Sources again"]);
      if (change === "refused")
        expect(enqueue).toHaveBeenCalledExactlyOnceWith("Try Sources again");
      else expect(enqueue).not.toHaveBeenCalled();
    } finally {
      enqueue.mockRestore();
      await screen.unmount();
      environment.dispose();
      objective.pending = null;
    }
  },
);

test.each(["blocks", "composer"])(
  "restoring the same words during the %s save needs a visible second Send",
  async (step) => {
    const { screen, composer, environment, run } = await mountCanvas();
    const { OwnedObjects } = await import("$domain/resources");
    const save = vi.spyOn(OwnedObjects.prototype, "flushAll");
    const prepare = environment.prepareComposer.bind(environment);
    const restore = () => {
      environment.composer = "Changed";
      environment.composer = "Original";
    };
    if (step === "blocks") {
      save.mockImplementationOnce(async () => {
        restore();
        return true;
      });
    } else {
      vi.spyOn(environment, "prepareComposer").mockImplementationOnce(() => {
        const pending = prepare();
        restore();
        return pending;
      });
    }
    try {
      await composer.fill("Original");
      const send = screen.getByRole("button", { name: "Send", exact: true });
      await send.click();
      await expect.element(send).toBeEnabled();
      expect(save).toHaveBeenCalledOnce();
      expect(run).not.toHaveBeenCalled();
      await expect.element(composer).toHaveValue("Original");
      await expect.element(screen.getByText("Draft changed. Send again when ready.")).toBeVisible();
      await send.click();
      await expect.poll(() => run.mock.calls.length).toBe(1);
    } finally {
      save.mockRestore();
      await screen.unmount();
      environment.dispose();
    }
  },
);

test("an edit while the draft is being saved leaves the next Send to the user", async () => {
  const { screen, composer, environment, create, run } = await mountCanvas();
  let finish!: () => void;
  const wait = new Promise<null>((resolve) => (finish = () => resolve(null)));
  const prepare = vi.spyOn(environment, "prepareComposer").mockReturnValueOnce(wait);
  await composer.fill("First request");
  const send = screen.getByRole("button", { name: "Send", exact: true });
  await send.click();
  await expect.poll(() => prepare.mock.calls.length).toBe(1);
  await composer.fill("Updated request");
  await userEvent.keyboard("{Enter}");
  finish();
  const changed = screen.getByText("Draft changed. Send again when ready.");
  await expect.element(changed).toBeVisible();
  expect(prepare).toHaveBeenCalledOnce();
  expect(create).not.toHaveBeenCalled();
  expect(run).not.toHaveBeenCalled();
  await send.click();
  await expect.poll(() => run.mock.calls.length).toBe(1);
  expect(create.mock.calls.map(([request]) => request)).toEqual(["Updated request"]);
  expect(changed.query()).toBeNull();
  await screen.unmount();
  environment.dispose();
});

test("a create confirmed after switching canvas stays with the original request", async () => {
  const { screen, composer, environment, snapshot, create, run } = await mountCanvas();
  const accept = create.getMockImplementation()!;
  create.mockImplementationOnce(async (request) => {
    environment.snapshot = { ...snapshot, id: "00000000000000000000000005" };
    return accept(request);
  });
  await composer.fill("Stay on this canvas");
  await screen.getByRole("button", { name: "Send", exact: true }).click();
  await expect.element(screen.getByRole("button", { name: "Return to the request" })).toBeVisible();
  expect(environment.edit).not.toHaveBeenCalled();
  expect(run).not.toHaveBeenCalled();
  environment.snapshot = snapshot;
  await screen.getByRole("button", { name: "Continue sending" }).click();
  await expect.poll(() => run.mock.calls.length).toBe(1);
  expect(create).toHaveBeenCalledOnce();
  expect(environment.edit).toHaveBeenCalledOnce();
  await screen.unmount();
  environment.dispose();
});

test("a request left on another canvas can only resume there", async () => {
  const { screen, composer, environment, snapshot, create, run } = await mountCanvas();
  const attach = vi.mocked(environment.edit).mockImplementationOnce(async () => {
    environment.snapshot = { ...snapshot, id: "00000000000000000000000005" };
    return false;
  });
  const back = vi.spyOn(environment, "open").mockImplementation(async () => {
    environment.snapshot = snapshot;
    return true;
  });
  await composer.fill("Stay on this canvas");
  await screen.getByRole("button", { name: "Send", exact: true }).click();
  await screen.getByRole("button", { name: "Return to the request" }).click();
  expect(back).toHaveBeenCalledExactlyOnceWith(snapshot.id);
  expect(attach).toHaveBeenCalledOnce();
  expect(run).not.toHaveBeenCalled();

  await screen.getByRole("button", { name: "Continue sending" }).click();
  await expect.poll(() => run.mock.calls.length).toBe(1);
  expect(create).toHaveBeenCalledOnce();
  expect(attach).toHaveBeenCalledTimes(2);
  await screen.unmount();
  environment.dispose();
});

const destinations = ["on the same canvas", "after a canvas switch"] as const;
test.each(destinations)("one-use tab consent %s", async (destination) => {
  const { screen, environment, snapshot, run, operation, composer } = await mountCanvas();
  if (destination === "after a canvas switch") {
    const admit = operation.getMockImplementation()!;
    operation.mockImplementationOnce(async (input) => {
      environment.snapshot = { ...snapshot, id: "00000000000000000000000005" };
      return admit(input);
    });
  }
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
  await expect.poll(() => environment.objectiveSubmission).toBeNull();
  await composer.fill("A new question");
  await expect
    .element(screen.getByText("Using your open tabs", { exact: true }))
    .not.toBeInTheDocument();
  await screen.unmount();
  environment.dispose();
});
