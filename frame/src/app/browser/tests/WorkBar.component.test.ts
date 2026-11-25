import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { workSession } from "$domain/work";
import type { WorkRuntimeProjection } from "$shared/ipc/bindings";
import { tabFixture } from "$shared/testing/fixtures";
import {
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

const profile = "bar-profile";
const shots = "../../../../../target/work-shell";
const settle = () => new Promise((done) => setTimeout(done, 450));

afterEach(() => {
  disposeDeskShell();
  workSession(profile).dispose();
  vi.restoreAllMocks();
});

function run(status: "running" | "completed"): WorkRuntimeProjection {
  const projection = objectiveProjection(profile, "Plan the trip");
  projection.executions = [
    {
      id: "execution",
      approved_revision: "1",
      status,
      authorization: "user_directed_agent",
      attempts: [
        {
          id: "attempt",
          node: "node",
          status: status === "running" ? "running" : "succeeded",
          usage: null,
        },
      ],
      spec: {
        plan_revision: "1",
        limits: {
          model_tokens: 100,
          cost_micro_usd: 0,
          operations: 1,
          timeout_seconds: 60,
          max_workers: 1,
        },
        nodes: [
          {
            node: "node",
            parent: null,
            capability: {
              kind: "agent",
              grant: {
                provider: "open_ai",
                model: "gpt-5.6-luna",
                max_turns: 10,
                max_steps: 32,
                browse_hops: 4,
              },
            },
            limits: {
              model_tokens: 100,
              cost_micro_usd: 0,
              operations: 1,
              timeout_seconds: 60,
              max_workers: 1,
            },
          },
        ],
      },
      artifacts: [],
      steps: [
        {
          id: "read-1",
          turn: 1,
          kind: { kind: "read", url: "https://www.airbnb.com/s/San-Francisco" },
          status: status === "running" ? "running" : "succeeded",
        },
      ],
    },
  ];
  return projection;
}

async function shoot(name: string) {
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await settle();
    await page.screenshot({ path: `${shots}/${name}-${theme}.png` });
  }
}

test("the desk field takes requests while the bottom bar keeps tools and run status", async () => {
  await page.viewport(1200, 800);
  const tab = tabFixture({
    id: "tab-1",
    title: "Stays in the Mission",
    url: "https://airbnb.com/",
  });
  const snapshot = deskSnapshot("YC trip", tab, profile);
  snapshot.elements.push({
    id: "objective-card",
    area: null,
    reference: { kind: "objective", objective: "objective" },
  });
  native.call.mockImplementation(mockDeskEnvironment(snapshot));

  const objective = workSession(profile);
  vi.spyOn(objective, "start").mockResolvedValue();
  const open = vi.spyOn(objective, "open").mockResolvedValue(true);
  const screen = await mountDesk(snapshot, [tab]);
  const tools = screen.getByRole("toolbar", { name: "Work tools" });
  for (const name of ["Blocks", "Add to canvas"])
    await expect.element(tools.getByRole("button", { name, exact: true })).toBeVisible();
  await expect
    .element(
      screen.getByRole("combobox", { name: "Search the web or enter an address", exact: true }),
    )
    .toBeVisible();
  expect(screen.container.querySelector("[data-zephium-work-chrome]")).toBeNull();
  await expect
    .poll(() => screen.container.querySelector("[data-work-zoom-slot] [role='group']"))
    .not.toBeNull();
  await expect.poll(() => open.mock.calls.at(-1)).toEqual(["objective"]);
  await shoot("bar-rest");

  const field = await switchToAgent(screen);
  await field.fill("Plan the trip");
  await expect.element(field).toHaveValue("Plan the trip");
  await expect.element(tools.getByRole("button", { name: "Blocks", exact: true })).toBeVisible();
  expect(screen.container.querySelector(".bar-dock textarea")).toBeNull();
  await shoot("bar-focus");
  await field.fill("");

  const status = screen.getByRole("region", { name: "Agent", exact: true });
  objective.selected = "objective";
  objective.projection = run("running");
  await expect.element(status.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  expect(status.element().closest(".bar-dock")).not.toBeNull();
  await expect.element(field).toHaveAttribute("placeholder", "What do you want to do?");
  await screen.getByText("Plan the trip", { exact: true }).click();
  await expect.element(field).toHaveAttribute("placeholder", "Add to this…");
  await shoot("bar-running");

  objective.projection = run("completed");
  await expect
    .element(status.getByRole("button", { name: "Stop", exact: true }))
    .not.toBeInTheDocument();
  await expect.element(status).toHaveClass(/\bsettled\b/u);
  await expect.element(field).toHaveAttribute("placeholder", "Message the agent…");
  await expect.element(tools).toBeVisible();
  await shoot("bar-settled");
  await screen.unmount();
});
