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
  native.call.mockImplementation(
    mockDeskEnvironment(snapshot, (edit) => {
      expect(edit).toMatchObject({
        kind: "add",
        reference: { kind: "objective", objective: "objective" },
      });
      if (edit.kind !== "add") throw new Error("Expected the objective to be attached");
      return {
        elements: [
          ...snapshot.elements,
          { id: "objective-card", area: null, reference: edit.reference },
        ],
      };
    }),
  );
  const objective = workSession(profile);
  vi.spyOn(objective, "start").mockResolvedValue();
  vi.spyOn(objective, "open").mockResolvedValue(true);
  vi.spyOn(objective, "create").mockImplementation(async (text) => {
    objective.selected = "objective";
    objective.projection = objectiveProjection(profile, text);
    return true;
  });
  const begin = vi.spyOn(objective.operations, "begin").mockImplementation(async (input) => ({
    id: "operation",
    input,
    state: { kind: "pending", work: "objective" },
  }));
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
        }),
        snapshot.id,
      ],
    ]);
  await expect.element(consent).not.toBeInTheDocument();
  await expect.element(field).toHaveValue("");
  await field.fill("Summarize that");
  await userEvent.keyboard("{Enter}");
  await expect
    .poll(() => continueWith.mock.calls)
    .toEqual([["Summarize that", null, { desk: snapshot.id }]]);
  await screen.unmount();
});
