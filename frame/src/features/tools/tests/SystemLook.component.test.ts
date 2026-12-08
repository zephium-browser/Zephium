import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { AutomationCall, InboxCallV1, ResourceCall_Deserialize } from "$shared/ipc/bindings";
import { resourceTestServer } from "$shared/testing/resources/server";
import { fakeNative } from "$shared/testing/automations";
import SystemStage from "./SystemStage.svelte";
import { areas, countsOf, readCapture, sectionsOf, seedTasks, waiting } from "./system-scene";

const PROFILE = "p";
const server = resourceTestServer(PROFILE);
seedTasks(server);
const auto = fakeNative();
const inbox = waiting();

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    resourceCall: (owner: string, call: ResourceCall_Deserialize) =>
      server.call(owner, call) as never,
    areaCall: async () => ({ kind: "areas", items: areas() }) as never,
    inboxCall: async (_profile: string, call: InboxCallV1) =>
      (call.kind === "page"
        ? { kind: "page", sections: sectionsOf(inbox), counts: countsOf(inbox), next: null }
        : { kind: "error", error: { kind: "invalid" } }) as never,
    automationCall: (_profile: string, _area: string, call: AutomationCall) =>
      auto.call(call) as never,
    automationDraft: async () => ({ kind: "error", error: "unavailable" }) as never,
    browserOpenUrl: async () => ({ accepted: true, operation_id: null }) as never,
    captureParse: async (_profile: string, input: { text: string; today: string }) =>
      readCapture(input.text, input.today) as never,
    keymapEntries: async () => [],
    settingGet: async () => null,
    timeCall: async (_profile: string, call: { kind: string; bucket_hours?: number }) =>
      (call.kind === "focus_days"
        ? { kind: "focus_days", days: [] }
        : {
            kind: "report",
            buckets: Array.from({ length: call.bucket_hours === 1 ? 24 : 7 }, (_, hour) => ({
              browse: hour > 8 && hour < 18 ? 1800 : 0,
              work: hour > 9 && hour < 12 ? 600 : 0,
            })),
            previous: { browse: 20_000, work: 1200 },
            sites: [
              { site: "github.com", icon: null, seconds: 9000, opens: 12, series: [] },
              { site: "linear.app", icon: null, seconds: 5400, opens: 8, series: [] },
            ],
          }) as never,
    focusControl: async () => ({ accepted: true, operation_id: null }) as never,
  });
});

vi.mock("$domain/desks", async (original) => {
  const real = await original<typeof import("$domain/desks")>();
  const list = [
    { id: "desk-launch", name: "1.1 launch week", front: true },
    { id: "desk-pricing", name: "Pricing research", front: false },
  ];
  return {
    ...real,
    desks: new Proxy(real.desks, {
      get: (target, key) =>
        key === "all" ? list : key === "current" ? list[0] : Reflect.get(target, key, target),
    }),
  };
});

vi.mock("$domain/tabs", async (original) => {
  const real = await original<typeof import("$domain/tabs")>();
  const { areas: listed } = await import("./system-scene");
  return {
    ...real,
    tabs: Object.assign(Object.create(Object.getPrototypeOf(real.tabs)), real.tabs, {
      activeSpaceId: () => "area-zephium",
      profile: () => ({ id: "p", kind: "normal" }),
      spaces: () => listed().map((one) => one.space),
    }),
  };
});

afterEach(() => {
  document.body.replaceChildren();
  delete document.documentElement.dataset.theme;
});

const settle = (ms = 500) => new Promise((done) => setTimeout(done, ms));
const shots = "../../../../../target/look/system";

async function shoot(name: string) {
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    await settle(300);
    await page.screenshot({ path: `${shots}/${name}-${theme}.png` });
  }
}

test("tasks panel", async () => {
  await page.viewport(380, 760);
  const screen = await render(SystemStage, { tool: "tasks" });
  await expect.element(screen.getByText("Run 5 km")).toBeVisible();
  await settle();
  await shoot("tasks-panel");
});

test("the tasks header names its actions and opens its places", async () => {
  await page.viewport(380, 760);
  const screen = await render(SystemStage, { tool: "tasks" });
  await expect.element(screen.getByText("Run 5 km")).toBeVisible();
  await screen.getByRole("button", { name: "New task" }).first().hover();
  await expect.poll(() => document.querySelector(".ui-tooltip:popover-open")).not.toBeNull();
  await settle(300);
  await shoot("tasks-panel-tooltip");
  await screen.getByRole("button", { name: "Places" }).click();
  await settle();
  await shoot("tasks-panel-views");
});

test("time panel", async () => {
  await page.viewport(380, 760);
  const screen = await render(SystemStage, { tool: "time" });
  await expect.element(screen.getByText("github.com")).toBeVisible();
  await settle();
  await shoot("time-panel");
});

test("needs you panel", async () => {
  await page.viewport(380, 760);
  const screen = await render(SystemStage, { tool: "inbox" });
  await expect.element(screen.getByText(/Stripe pricing changed/u)).toBeVisible();
  await settle();
  await shoot("needs-you-panel");
});

test("tasks full", async () => {
  await page.viewport(1200, 800);
  const tools = await import("$session/tools.svelte");
  tools.open("tasks", { expanded: true });
  const screen = await render(SystemStage, { tool: "tasks", width: 1200, height: 800 });
  await expect.element(screen.getByText("Run 5 km")).toBeVisible();
  await settle();
  await shoot("tasks-full");
  await screen.getByText("Review CodeRabbit comments on the tab switcher PR").click();
  await settle(700);
  await shoot("tasks-full-detail");
  tools.close();
});

test("tasks panel detail and composer", async () => {
  await page.viewport(380, 760);
  const screen = await render(SystemStage, { tool: "tasks" });
  await screen.getByText("Review CodeRabbit comments on the tab switcher PR").click();
  await settle(700);
  await shoot("tasks-panel-detail");
  await screen.unmount();
  const again = await render(SystemStage, { tool: "tasks" });
  await again.getByRole("button", { name: "New task" }).first().click();
  await settle();
  await userEvent.keyboard("Write the changelog tomorrow #Zephium !high");
  await shoot("tasks-panel-compose");
});

test("automations panel", async () => {
  await page.viewport(400, 760);
  const screen = await render(SystemStage, { tool: "automations", width: 400 });
  await expect.element(screen.getByText("Stripe pricing")).toBeVisible();
  await settle();
  await shoot("automations-panel");
  await screen.getByText("Stripe pricing").click();
  await settle();
  await shoot("automations-panel-detail");
  await screen.getByRole("button", { name: "Automations" }).click();
  await settle();
  await screen.getByText("Weekly review").last().click();
  await settle();
  await shoot("automations-panel-review");
  screen.getByText("Where results go").element().scrollIntoView({ block: "start" });
  await shoot("automations-panel-review-end");
});

test("automations full", async () => {
  await page.viewport(1200, 800);
  const tools = await import("$session/tools.svelte");
  tools.open("automations", { expanded: true });
  const screen = await render(SystemStage, { tool: "automations", width: 1200, height: 800 });
  await expect.element(screen.getByText("Stripe pricing")).toBeVisible();
  await settle();
  await shoot("automations-full");
  await screen.getByText("Stripe pricing").click();
  await settle();
  await shoot("automations-full-detail");
  tools.close();
});
