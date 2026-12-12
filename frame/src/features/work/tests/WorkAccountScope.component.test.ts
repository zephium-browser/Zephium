import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkCallV1, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { tabFixture } from "$shared/testing/fixtures";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";
const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({ faviconProbe: async () => true, workCall: native.call });
});

const profile = "00000000000000000000000001";
const tabElement = "00000000000000000000000004";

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
    input,
    state: { kind: "pending", work: "objective" },
  }));
  const run = vi.spyOn(objective, "run").mockResolvedValue(true);
  for (const spy of [create, operation, run]) spy.mockClear();
  vi.spyOn(environment, "edit").mockImplementation(async (edit) => {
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
            id: "relation",
            from: edit.from,
            to: edit.to,
            kind: edit.relation,
            origin: { kind: "user" },
          },
        ],
      };
    }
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
  const context = { environment: snapshot.id, items: [{ element: tabElement, revision: "url" }] };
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

test("resuming with missing context requires a separate choice before running", async () => {
  const { screen, composer, environment, snapshot, objective, create, run } = await mountCanvas();
  vi.mocked(objective.open).mockResolvedValueOnce(false);
  await composer.fill("Check the attached files");
  await screen.getByRole("button", { name: "Send", exact: true }).click();
  const resume = screen.getByRole("button", { name: "Continue sending" });
  await expect.element(resume).toBeEnabled();
  const kept = { element: tabElement, revision: "url" };
  environment.objectiveSubmission = {
    ...environment.objectiveSubmission!,
    context: {
      environment: snapshot.id,
      items: [kept, { element: "removed", revision: "7" }],
      tabs: true,
    },
  };
  const remove = screen.getByRole("button", { name: "Remove missing items" });
  await expect.element(remove).toBeVisible();
  expect(resume.query()).toBeNull();
  await remove.click();
  await expect.element(resume).toBeEnabled();
  expect(environment.edit).toHaveBeenCalledOnce();
  expect(run).not.toHaveBeenCalled();
  await resume.click();
  await expect.poll(() => run.mock.calls.length).toBe(1);
  expect(create).toHaveBeenCalledOnce();
  expect(vi.mocked(environment.edit).mock.calls.map(([edit]) => edit.kind)).toEqual([
    "add",
    "relate",
  ]);
  expect(run.mock.calls[0]![0]).toEqual({ environment: snapshot.id, items: [kept], tabs: true });
  await screen.unmount();
  environment.dispose();
});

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
