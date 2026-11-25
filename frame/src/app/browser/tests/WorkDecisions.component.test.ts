import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { tabFixture } from "$shared/testing/fixtures";
import { models } from "$shared/testing/work-models";
import type { WorkEnvironmentEdit } from "$shared/ipc/bindings";
import {
  agentField,
  agentTools,
  deskSnapshot,
  disposeDeskShell,
  mountDesk,
} from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const native = vi.hoisted(() => ({ call: vi.fn(), preview: vi.fn(), models: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  return mockDeskBindings({
    workCall: native.call,
    workContextPreview: native.preview,
    workModels: native.models,
  });
});

afterEach(disposeDeskShell);

test("a decision is recorded, shown on its card, and disclosed in the desk Agent field", async () => {
  await page.viewport(1200, 800);
  const tab = tabFixture({ id: "tab-1", title: "Keychron K2", url: "https://example.com/" });
  const snapshot = deskSnapshot("Keyboards", tab);
  const element = snapshot.elements[0]!.id;
  let finishModelRead!: () => void;
  const modelRead = new Promise<void>((resolve) => (finishModelRead = resolve));
  native.models.mockImplementation(async (profile: string) => {
    await modelRead;
    return { ...models({}), profile };
  });
  const intents: WorkEnvironmentEdit[] = [];
  native.call.mockImplementation(
    mockDeskEnvironment(snapshot, (edit) => {
      intents.push(edit);
      if (edit.kind === "decide")
        return { decisions: [{ element: edit.element, choice: edit.choice }] };
      if (edit.kind === "undecide") return { decisions: [] };
      throw new Error("Expected a decision edit");
    }),
  );
  native.preview.mockImplementation(async (_profile, purpose) => ({
    kind: "admitted",
    disclosure: {
      version: 1,
      environment: snapshot.id,
      environment_revision: "2",
      purpose,
      total_bytes: 40,
      items: [
        {
          element,
          kind: "tab",
          title: tab.title,
          revision: tab.url,
          digest: "a".repeat(64),
          bytes: 30,
          truncated: false,
          visibility: "private",
        },
        {
          element,
          kind: "decision",
          title: tab.title,
          revision: "",
          digest: "b".repeat(64),
          bytes: 10,
          truncated: false,
          visibility: "private",
          implicit: true,
        },
      ],
    },
  }));

  const screen = await mountDesk(snapshot, [tab]);
  const findCard = () => screen.container.querySelector(".work-drag-handle");
  await expect.poll(findCard, { timeout: 5000 }).not.toBeNull();
  const card = page.elementLocator(findCard()!);
  await card.click();
  await screen.getByRole("button", { name: "Choose", exact: true }).click();
  await expect.poll(() => intents.at(-1)).toEqual({ kind: "decide", element, choice: "Chosen" });
  const decided = screen.getByText("Decided", { exact: true });
  await expect.element(decided).toBeVisible();
  const contextLabel = { name: "Using the selected object as context", exact: true };
  await expect.element(screen.getByRole("button", contextLabel)).not.toBeInTheDocument();
  await screen.getByRole("button", { name: "Ask", exact: true }).click();
  const field = agentField(screen);
  await expect.element(field).toHaveFocus();
  await expect.element(field).toHaveAttribute("placeholder", "What do you want to do?");
  const tools = await agentTools(screen);
  const chip = tools.getByRole("button", contextLabel);
  await expect.element(chip).toBeEnabled();
  expect(native.preview).toHaveBeenCalledWith(snapshot.profile, "agent", {
    environment: snapshot.id,
    items: [{ element, revision: expect.stringMatching(/^[a-f0-9]{64}$/u) }],
  });
  const chipRight = chip.element().getBoundingClientRect().right;
  finishModelRead();
  await expect
    .element(tools.getByRole("button", { name: "Add a model key", exact: true }))
    .toBeVisible();
  expect(chip.element().getBoundingClientRect().right).toBeCloseTo(chipRight, 0);
  await chip.click();
  await expect.element(chip).toHaveAttribute("aria-expanded", "true");
  const details = tools.getByText("Decision", { exact: true });
  await expect.element(details).toBeVisible();
  await expect
    .poll(() => {
      const row = details.element();
      const rect = row.getBoundingClientRect();
      return !!document
        .elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2)
        ?.closest(".context-manifest");
    })
    .toBe(true);
  await chip.click();
  await expect.element(details).not.toBeInTheDocument();
  await card.click();
  await screen.getByRole("button", { name: "Unchoose", exact: true }).click();
  await expect.poll(() => intents.at(-1)).toEqual({ kind: "undecide", element });
  await expect.element(decided).not.toBeInTheDocument();
  await screen.unmount();
});
