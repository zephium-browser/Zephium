import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { tabFixture } from "$shared/testing/fixtures";
import { models } from "$shared/testing/work-models";
import {
  agentTools,
  deskSnapshot,
  disposeDeskShell,
  mountDesk,
  switchToAgent,
} from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  return mockDeskBindings({
    workCall: native.call,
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

const shots = "../../../../../target/work-polish";
const settle = () => new Promise((done) => setTimeout(done, 500));
afterEach(disposeDeskShell);

test("the desk Agent field, its Add to canvas menu, and its model picker in both themes", async () => {
  const tabs = [
    tabFixture({
      id: "t1",
      title: "Y Combinator: apply for the next batch",
      url: "https://www.ycombinator.com/apply",
    }),
    tabFixture({
      id: "t2",
      title: "Flights Warsaw to San Francisco",
      url: "https://www.google.com/travel/flights",
    }),
    tabFixture({
      id: "t3",
      title: "Airbnb: stays in San Francisco",
      url: "https://www.airbnb.com/s/San-Francisco",
    }),
  ];
  const snapshot = deskSnapshot("YC trip from Warsaw", tabs[0]);
  native.call.mockImplementation(mockDeskEnvironment(snapshot));
  const screen = await mountDesk(snapshot, tabs);

  for (const width of [780, 1440]) {
    await page.viewport(width, 900);
    const shoot = async (name: string) => {
      for (const theme of ["dark", "light"]) {
        document.documentElement.dataset.theme = theme;
        await settle();
        await page.screenshot({ path: `${shots}/${name}-${theme}-${width}.png` });
      }
    };

    const field = await switchToAgent(screen);
    const tools = await agentTools(screen);
    const model = tools.getByRole("button", { name: /^Model: Claude Opus 5\.5/u });
    await expect.element(model).toBeEnabled();
    await shoot("rest");
    await field.fill("Plan my trip to the next YC batch from Warsaw");
    await expect.element(field).toHaveValue("Plan my trip to the next YC batch from Warsaw");
    await shoot("typing");

    await tools.getByRole("button", { name: "Add to canvas", exact: true }).click();
    const menu = page.getByRole("group", { name: "Add to canvas", exact: true });
    await menu.getByRole("button", { name: "Tabs", exact: true }).click();
    await expect
      .poll(() => document.querySelector(".attach")?.textContent ?? "")
      .toContain("Flights Warsaw to San Francisco");
    await shoot("plus-tabs");
    await menu.getByRole("button", { name: "Links", exact: true }).click();
    await expect
      .element(page.getByRole("textbox", { name: "Paste a link", exact: true }))
      .toBeVisible();
    await shoot("plus-link");
    await menu.getByRole("button", { name: "Folders", exact: true }).click();
    await expect.element(page.getByRole("button", { name: "Choose…", exact: true })).toBeVisible();
    await shoot("plus-folder");
    await userEvent.keyboard("{Escape}");
    await expect.element(menu).not.toBeInTheDocument();

    await model.click();
    const picker = page.getByRole("region", { name: "Claude Opus 5.5", exact: true });
    await expect.element(picker).toBeVisible();
    await shoot("picker");
    await userEvent.keyboard("{Escape}");
    await expect.element(picker).not.toBeInTheDocument();
    await field.fill("");
    await userEvent.keyboard("{Escape}");
    await expect
      .element(screen.container.querySelector<HTMLElement>(".strip")!)
      .toHaveAttribute("data-open", "false");
    await userEvent.keyboard("{Escape}");
    await expect.element(field).not.toHaveFocus();
  }
  await screen.unmount();
}, 45_000);

test("the desk Search field with its dock open and at rest in both themes", async () => {
  const snapshot = deskSnapshot("Weekend in Lisbon");
  native.call.mockImplementation(mockDeskEnvironment(snapshot));
  const screen = await mountDesk(snapshot);
  await page.viewport(1440, 900);
  const field = screen.getByRole("combobox", { name: "Search the web or enter an address" });
  const strip = () => screen.container.querySelector<HTMLElement>(".strip");
  const shoot = async (name: string) => {
    for (const theme of ["dark", "light"]) {
      document.documentElement.dataset.theme = theme;
      await settle();
      await page.screenshot({ path: `${shots}/${name}-${theme}-1440.png` });
    }
  };
  await field.click();
  await expect.poll(() => strip()?.dataset.open).toBe("true");
  await shoot("search-open");
  await userEvent.keyboard("{Escape}{Escape}");
  await expect.poll(() => strip()?.dataset.open).toBe("false");
  await expect.element(field).not.toHaveFocus();
  await shoot("search-rest");
  await screen.unmount();
}, 30_000);
