import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { workSession } from "$domain/work";
import type { WorkRuntimeProjection } from "$shared/ipc/bindings";
import { tabFixture } from "$shared/testing/fixtures";
import { models } from "$shared/testing/work-models";
import {
  agentField,
  deskSnapshot,
  disposeDeskShell,
  mountDesk,
  objectiveProjection,
} from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const native = vi.hoisted(() => ({ call: vi.fn(), preview: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  return mockDeskBindings({
    workCall: native.call,
    workContextPreview: native.preview,
    workModels: async (profile) => ({
      ...models({ keys: { anthropic: "valid" }, lead: "anthropic/claude-opus-5-5" }),
      profile,
    }),
    workModelsReady: async (profile) => ({
      version: 1,
      profile,
      ready: true,
      missing_roles: [],
      fault: null,
    }),
  });
});

const profile = "field-look";
const shots = "../../../../../target/look/field";
const settle = (ms = 450) => new Promise((done) => setTimeout(done, ms));
const LONG =
  "https://allegro.pl/kategoria/laptopy-491?stan=nowe&procesor=apple-m4-pro&pamiec-ram=24-gb&dysk=1-tb&order=p&bmatch=cl-e2101-d3681-c3682-ele-1-5-0319";

afterEach(() => {
  disposeDeskShell();
  workSession(profile).dispose();
  vi.restoreAllMocks();
});

function run(status: "running" | "completed"): WorkRuntimeProjection {
  const projection = objectiveProjection(profile, "Find a MacBook Pro M4 Pro under 9000 zł");
  const limits = {
    model_tokens: 100,
    cost_micro_usd: 0,
    operations: 1,
    timeout_seconds: 60,
    max_workers: 1,
  };
  projection.executions = [
    {
      id: "execution",
      approved_revision: "1",
      status,
      authorization: "user_directed_agent",
      attempts: [
        { id: "a", node: "n", status: status === "running" ? "running" : "succeeded", usage: null },
      ],
      spec: {
        plan_revision: "1",
        limits,
        nodes: [
          {
            node: "n",
            parent: null,
            capability: {
              kind: "agent",
              grant: {
                provider: "native",
                model: "claude-opus-5-5",
                max_turns: 10,
                max_steps: 32,
                browse_hops: 4,
              },
            },
            limits,
          },
        ],
      },
      artifacts: [],
      steps: [
        {
          id: "read-1",
          turn: 1,
          kind: { kind: "read", url: LONG },
          status: status === "running" ? "running" : "succeeded",
          local: {
            purpose: {
              intent: "Checking the M4 Pro price on Allegro against the Apple Store",
              field: "price",
            },
          },
        },
      ],
    },
  ];
  return projection;
}

for (const [width, height] of [
  [1200, 800],
  [1680, 1000],
] as const)
  test(`the field and the island through a request, ${width}`, async () => {
    await page.viewport(width, height);
    const tab = tabFixture({
      id: "tab-1",
      title: "MacBook Pro 14 M4 Pro, 24 GB, 1 TB – Apple Store",
      url: "https://www.apple.com/pl/shop/buy-mac/macbook-pro",
    });
    const snapshot = deskSnapshot("MacBook Pro", tab, profile);
    snapshot.elements.push({
      id: "objective-card",
      area: null,
      reference: { kind: "objective", objective: "objective" },
    });
    const element = snapshot.elements[0]!.id;
    native.call.mockImplementation(mockDeskEnvironment(snapshot));
    native.preview.mockImplementation(async (_profile, purpose) => ({
      kind: "admitted",
      disclosure: {
        version: 1,
        environment: snapshot.id,
        environment_revision: "2",
        purpose,
        total_bytes: 30,
        items: [
          {
            element,
            kind: "tab",
            title: tab.title,
            revision: tab.url,
            digest: "a".repeat(64),
            bytes: 30,
            truncated: false,
            visibility: "public",
          },
        ],
      },
    }));
    const objective = workSession(profile);
    vi.spyOn(objective, "start").mockResolvedValue();
    vi.spyOn(objective, "open").mockResolvedValue(true);
    const screen = await mountDesk(snapshot, [tab]);
    const shoot = async (name: string) => {
      for (const theme of ["dark", "light"]) {
        document.documentElement.dataset.theme = theme;
        await settle();
        await page.screenshot({ path: `${shots}/${name}-${theme}-${width}.png` });
      }
    };
    const tools = screen.getByRole("toolbar", { name: "Desk tools" });
    await expect.element(tools.getByRole("button", { name: "Add", exact: true })).toBeVisible();
    await settle(900);
    await shoot("01-island-idle");

    const search = screen.getByRole("combobox", { name: "Search the web or enter an address" });
    await search.click();
    await shoot("02-field-search-empty");
    await search.fill("tide tables lisbon this weekend");
    await shoot("03-field-search-typing");
    await search.fill("");

    await userEvent.keyboard("{Tab}");
    const ask = agentField(screen);
    await expect.element(ask).toHaveFocus();
    await expect
      .poll(() => document.querySelector(".field .strip .agent-tools button"))
      .not.toBeNull();
    await shoot("04-field-agent-empty");
    await ask.fill(
      "Compare the MacBook Pro 14 M4 Pro offers on Allegro and the Apple Store and tell me which is the better deal with warranty",
    );
    await shoot("05-field-agent-typing");
    await ask.fill("");
    await userEvent.keyboard("{Escape}");

    const card = () => screen.container.querySelector<HTMLElement>(".work-drag-handle");
    await expect.poll(card, { timeout: 5000 }).not.toBeNull();
    await page.elementLocator(card()!).click();
    await screen.getByRole("button", { name: "Ask", exact: true }).click();
    await expect
      .element(screen.getByRole("list", { name: "Using the selected object as context" }))
      .toBeVisible();
    await shoot("06-field-context-chip");
    await userEvent.keyboard("{Escape}");

    await tools.getByRole("button", { name: "Add", exact: true }).click();
    await expect.element(page.getByRole("menu")).toBeVisible();
    await shoot("07-island-add-menu");
    await userEvent.keyboard("{Escape}");

    objective.selected = "objective";
    objective.projection = run("running");
    await expect.element(screen.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
    await expect
      .poll(() => document.querySelector("[data-island]")?.textContent)
      .toContain("Checking the M4 Pro price on Allegro");
    // Long words end in an ellipsis inside the line; the island is no wider than the line.
    const wide = (selector: string) =>
      document.querySelector(selector)!.getBoundingClientRect().width;
    expect(wide("[data-island]")).toBeLessThanOrEqual(wide("[data-island] .line") + 8);
    expect(wide("[data-island] .line")).toBeLessThanOrEqual(360);
    await shoot("08-island-working");

    objective.projection = run("completed");
    await expect
      .poll(() => document.querySelector("[data-island]")?.hasAttribute("data-told"))
      .toBe(true);
    await shoot("09-island-done");
    document
      .querySelector(".home-canvas, .desk")
      ?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
    await expect.element(tools).toBeVisible();
    await shoot("10-island-back-to-idle");
    await screen.unmount();
  }, 90_000);
