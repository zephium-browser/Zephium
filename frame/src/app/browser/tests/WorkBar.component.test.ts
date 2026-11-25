import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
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

test("the desk field takes requests while one bottom island keeps tools, agents and run status", async () => {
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
    .poll(() => screen.container.querySelector("[data-work-zoom-slot] [role='group']"), {
      timeout: 5000,
    })
    .not.toBeNull();
  await expect.poll(() => open.mock.calls.at(-1)).toEqual(["objective"]);
  const island = () => screen.container.querySelectorAll("[data-island]");
  expect(island()).toHaveLength(1);
  const faces = screen.getByRole("group", { name: "Agents", exact: true });
  await expect
    .element(faces.getByRole("button", { name: "Zephium agent", exact: true }))
    .toHaveAttribute("aria-pressed", "true");
  await shoot("bar-rest");
  await faces.getByRole("button", { name: "Claude Code · Not connected yet", exact: true }).click();
  const soon = page.getByRole("dialog", { name: "Claude Code", exact: true });
  await expect.element(soon.getByText("Not connected yet", { exact: true })).toBeVisible();
  await shoot("bar-agent-soon");
  await userEvent.keyboard("{Escape}");
  await expect.element(soon).not.toBeInTheDocument();
  await tools.getByRole("button", { name: "Blocks", exact: true }).click();
  const blocks = page.getByRole("list", { name: "Blocks", exact: true });
  await expect.element(blocks.getByRole("button", { name: "Table", exact: true })).toBeVisible();
  await expect
    .element(blocks.getByRole("button", { name: "Chart", exact: true }))
    .toHaveAttribute("aria-disabled", "true");
  await shoot("bar-blocks");
  await userEvent.keyboard("{Escape}");
  await expect.element(blocks).not.toBeInTheDocument();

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
  expect(island()).toHaveLength(1);
  expect(island()[0]!.contains(screen.container.querySelector(".agent-line .line"))).toBe(true);
  await expect.element(field).toHaveAttribute("placeholder", "Ask an agent");
  await screen.getByText("Plan the trip", { exact: true }).click();
  await expect.element(field).toHaveAttribute("placeholder", "Add to this…");
  await shoot("bar-running");

  objective.projection = run("completed");
  await expect
    .element(status.getByRole("button", { name: "Stop", exact: true }))
    .not.toBeInTheDocument();
  await expect.element(status).toHaveClass(/\bsettled\b/u);
  expect(island()).toHaveLength(1);
  await expect.element(field).toHaveAttribute("placeholder", "Message the agent…");
  await expect.element(tools).toBeVisible();
  await shoot("bar-settled");
  await screen.unmount();
}, 40_000);
