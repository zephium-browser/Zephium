import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { workSession } from "$domain/work";
import { tabFixture } from "$shared/testing/fixtures";
import {
  agentTools,
  deskSnapshot,
  disposeDeskShell,
  mountDesk,
  objectiveProjection,
  switchToAgent,
} from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  return mockDeskBindings({ workCall: native.call });
});

const profile = "tabs-consent-profile";

afterEach(() => {
  disposeDeskShell();
  workSession(profile).dispose();
  vi.restoreAllMocks();
});

test("all open tabs is consent for one request, shown in the desk Agent field", async () => {
  await page.viewport(1200, 800);
  const tab = tabFixture({
    id: "tab-1",
    title: "Sprint 42",
    url: "https://app.notion.com/p/Sprint-42",
  });
  const snapshot = deskSnapshot("Sprint", tab, profile);
  const requests = ["first-objective", "second-objective"];
  const elements = [...snapshot.elements];
  native.call.mockImplementation(
    mockDeskEnvironment(snapshot, (edit) => {
      if (edit.kind !== "add") throw new Error("Expected the objective to be attached");
      expect(edit.reference).toEqual({ kind: "objective", objective: requests.shift() });
      elements.push({ id: `request-${elements.length}`, area: null, reference: edit.reference });
      return { elements: [...elements] };
    }),
  );
  const objective = workSession(profile);
  vi.spyOn(objective, "start").mockResolvedValue();
  vi.spyOn(objective, "open").mockResolvedValue(true);
  const create = vi.spyOn(objective, "create").mockImplementation(async (text) => {
    const id = requests[0];
    if (!id) return false;
    const projection = objectiveProjection(profile, text);
    objective.selected = id;
    objective.projection = { ...projection, work: { ...projection.work, id } };
    return true;
  });
  const begin = vi.spyOn(objective.operations, "begin").mockImplementation(async (input) =>
    input.kind === "run"
      ? {
          id: input.command.command,
          input,
          state: { kind: "pending", work: input.command.work },
        }
      : null,
  );
  const continueWith = vi.spyOn(objective, "continueWith").mockResolvedValue(true);
  const screen = await mountDesk(snapshot, [tab]);
  const field = await switchToAgent(screen);
  const tools = await agentTools(screen);
  const add = tools.getByRole("button", { name: "Add to canvas", exact: true });
  await add.click();
  const menu = page.getByRole("group", { name: "Add to canvas", exact: true });
  const all = page.getByRole("checkbox", { name: /All open tabs/ });
  await expect
    .element(
      page.getByText("Titles and addresses of the tabs in this window, not their contents", {
        exact: true,
      }),
    )
    .toBeVisible();
  await all.click();
  await expect.element(all).toBeChecked();
  await userEvent.keyboard("{Escape}");
  await expect.element(menu).not.toBeInTheDocument();

  const consent = tools.getByText("Using your open tabs", { exact: true });
  await expect.element(consent).toBeVisible();
  await field.fill("What am I researching?");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => begin.mock.calls)
    .toEqual([
      [
        expect.objectContaining({
          kind: "run",
          context: { environment: snapshot.id, items: [], tabs: true },
          command: expect.objectContaining({ work: "first-objective" }),
        }),
        snapshot.id,
      ],
    ]);
  await expect.element(consent).not.toBeInTheDocument();
  await expect.element(field).toHaveValue("");
  await expect.element(field).toHaveAttribute("placeholder", "What do you want to do?");
  await field.fill("Summarize the notes");
  await userEvent.keyboard("{Enter}");
  await expect.element(screen.getByText("Summarize the notes", { exact: true })).toBeVisible();
  await expect.element(field).toHaveValue("");
  expect(create).toHaveBeenCalledTimes(2);
  expect(continueWith).not.toHaveBeenCalled();
  expect(begin).toHaveBeenCalledTimes(2);
  expect(begin).toHaveBeenLastCalledWith(
    expect.objectContaining({
      kind: "run",
      command: expect.objectContaining({ work: "second-objective" }),
    }),
    snapshot.id,
  );
  expect(begin.mock.lastCall?.[0]).not.toHaveProperty("context");
  await expect.element(consent).not.toBeInTheDocument();
  await screen.unmount();
});
