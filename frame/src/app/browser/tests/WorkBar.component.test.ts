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
const shots = "../../../../../target/look/round-c";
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

test("the desk field takes requests while one bottom island keeps the canvas tools and run status", async () => {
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
  const tools = screen.getByRole("toolbar", { name: "Desk tools" });
  // One pointer tool names the one in hand; it swaps on a click.
  await expect.element(tools.getByRole("button", { name: "Hand", exact: true })).toBeVisible();
  expect(tools.getByRole("button", { name: "Select", exact: true }).query()).toBeNull();
  await expect.element(tools.getByRole("button", { name: "Add", exact: true })).toBeVisible();
  // Lines are drawn from a card's edge, so no Connect tool.
  expect(tools.getByRole("button", { name: "Connect", exact: true }).query()).toBeNull();
  // The zoom steps rise over the level only while the pointer is there.
  const pad = screen.container.querySelector<HTMLElement>(".zoom-pad")!;
  expect(getComputedStyle(pad).opacity).toBe("0");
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
  expect(screen.container.querySelector("[aria-label='Agents']")).toBeNull();
  await shoot("bar-rest");
  await tools.getByRole("button", { name: "Hand", exact: true }).click();
  await expect.element(tools.getByRole("button", { name: "Select", exact: true })).toBeVisible();
  await tools.getByRole("button", { name: "Select", exact: true }).click();
  await expect.element(tools.getByRole("button", { name: "Hand", exact: true })).toBeVisible();
  await userEvent.hover(screen.container.querySelector<HTMLElement>("[data-work-zoom-slot]")!);
  await expect.poll(() => getComputedStyle(pad).opacity).toBe("1");
  // Voice is named beside its mark; every tool says what it is.
  await expect
    .element(tools.getByRole("button", { name: "Voice", exact: true }))
    .toHaveTextContent("Voice");
  for (const button of tools.element().querySelectorAll("button"))
    expect(button.getAttribute("aria-label") || button.textContent?.trim()).toBeTruthy();
  await tools.getByRole("button", { name: "Add", exact: true }).click();
  const add = page.getByRole("menu");
  const rows = ["Note", "Checklist", "Table", "Image", "Link", "File"];
  for (const name of rows)
    await expect.element(add.getByRole("menuitem", { name, exact: true })).toBeVisible();
  expect(
    [...add.element().querySelectorAll("[role='menuitem']")].map((row) => row.textContent?.trim()),
  ).toEqual(rows);
  await userEvent.keyboard("{ArrowDown}");
  await expect.element(add.getByRole("menuitem", { name: "Note", exact: true })).toHaveFocus();
  await shoot("bar-add");
  await userEvent.keyboard("{Escape}");
  await expect.element(add).not.toBeInTheDocument();
  // A row that needs more opens its own panel from the same island.
  await tools.getByRole("button", { name: "Add", exact: true }).click();
  await page.getByRole("menuitem", { name: "Link", exact: true }).click();
  const linkPanel = () =>
    document.querySelector<HTMLElement>('.work-popover[data-state="open"][aria-label="Add"]');
  await expect.poll(linkPanel).not.toBeNull();
  // One kind was chosen, so the panel holds it alone: no switcher between kinds.
  expect(linkPanel()!.querySelector(".segments, [role='radio']")).toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.poll(linkPanel).toBeNull();

  const field = await switchToAgent(screen);
  await field.fill("Plan the trip");
  await expect.element(field).toHaveValue("Plan the trip");
  await expect.element(tools.getByRole("button", { name: "Add", exact: true })).toBeVisible();
  expect(screen.container.querySelector(".bar-dock textarea")).toBeNull();
  await shoot("bar-focus");
  await field.fill("");

  const status = screen.getByRole("region", { name: "Zephium", exact: true });
  objective.selected = "objective";
  objective.projection = run("running");
  await expect.element(status.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  expect(status.element().closest(".bar-dock")).not.toBeNull();
  expect(island()).toHaveLength(1);
  // At work, the agent's line stands alone; the tools step aside.
  await expect
    .poll(() => screen.container.querySelector("[data-island] .tools")?.hasAttribute("hidden"))
    .toBe(true);
  expect(island()[0]!.contains(screen.container.querySelector(".agent-line .line"))).toBe(true);
  await expect.element(field).toHaveAttribute("placeholder", "Ask Zephium…");
  await screen.getByText("Plan the trip", { exact: true }).click();
  await expect.element(field).toHaveAttribute("placeholder", "Add to this…");
  await shoot("bar-running");

  objective.projection = run("completed");
  await expect
    .element(status.getByRole("button", { name: "Stop", exact: true }))
    .not.toBeInTheDocument();
  await expect.element(status).toHaveClass(/\bsettled\b/u);
  expect(island()).toHaveLength(1);
  await expect.element(field).toHaveAttribute("placeholder", "Message Zephium…");
  // Done, the line stands alone a moment with its next step; any move on the desk puts it away.
  await expect
    .poll(() => screen.container.querySelector("[data-island]")?.hasAttribute("data-told"))
    .toBe(true);
  expect(screen.container.querySelector("[data-island] .tools")?.hasAttribute("hidden")).toBe(true);
  await shoot("bar-done");
  document
    .querySelector(".home-canvas, .desk")
    ?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await expect.element(tools).toBeVisible();
  expect(screen.container.querySelector("[data-island]")?.hasAttribute("data-told")).toBe(false);
  // The zoom level comes back with the tools.
  expect(screen.container.querySelector("[data-work-zoom-slot]")?.textContent).toMatch(/%/u);
  await shoot("bar-settled");
  await screen.unmount();
}, 40_000);
