import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { tick } from "svelte";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { WorkConnectionsResponseV1, WorkServerRowV1 } from "$shared/ipc/bindings";
import { commands } from "$shared/ipc/bindings";
import * as settings from "../lib/settings-state.svelte";
import Settings from "../components/Settings.svelte";
import SettingsLookStage from "./SettingsLookStage.svelte";

const profile = "00000000000000000000000001";
function list(servers: WorkServerRowV1[] = []): WorkConnectionsResponseV1 {
  return { version: 1, profile, clis: [], servers, error: null };
}

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: profile, kind: "regular" }) },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const { accountFixture } = await import("$shared/testing/account");
  return mockBindings({
    workConnections: vi.fn(async () => list()),
    accountGet: async () => ({ account: accountFixture(), fault: null, retry_after: null }),
  });
});

function delayList() {
  let deliver!: (value: WorkConnectionsResponseV1) => void;
  vi.mocked(commands.workConnections).mockReturnValueOnce(
    new Promise((done) => {
      deliver = done;
    }),
  );
  return deliver;
}

afterEach(() => {
  vi.clearAllMocks();
  settings.select("general");
});

function saved(id: string, name: string, url: string): WorkServerRowV1 {
  return {
    server: { id, name, enabled: false, transport: { kind: "http", url, auth: "oauth" } },
    signed_in: false,
    secrets: [],
  };
}

test("Work focuses a saved server even when its label has changed", async () => {
  vi.mocked(commands.workConnections).mockResolvedValueOnce(
    list([
      saved("invalid", "Legacy", "not a URL"),
      saved("case", "Other path", "https://mcp.linear.app/MCP"),
      saved("nested", "Subpath", "https://mcp.linear.app/mcp/other"),
      saved("issues", "Team issues", "https://MCP.LINEAR.APP:443/mcp"),
      saved("billing", "Billing", "https://mcp.stripe.com/"),
    ]),
  );
  settings.handleNativeSection("settings.section.connections.Linear");
  const screen = await render(Settings);
  await expect.element(screen.getByText("Team issues")).toBeVisible();
  const row = screen.getByText("Team issues").element().closest(".server-row");
  await expect.poll(() => document.activeElement === row).toBe(true);
  expect(row?.hasAttribute("data-highlighted")).toBe(true);
  settings.handleNativeSection("settings.section.connections.Stripe");
  const billing = screen.getByText("Billing").element().closest(".server-row");
  await expect.poll(() => document.activeElement === billing).toBe(true);
  settings.handleNativeSection("settings.section.connections.Todoist");
  await expect.poll(() => document.activeElement?.classList.contains("server-add")).toBe(true);
  expect(row?.hasAttribute("data-highlighted")).toBe(false);
  settings.handleNativeSection("settings.section.connections");
  await expect.poll(() => document.activeElement?.tagName).toBe("H1");
  expect(screen.container.querySelector("[data-highlighted]")).toBeNull();
  expect(commands.workConnections).toHaveBeenCalledTimes(1);
  await expect.element(screen.getByRole("button", { name: "Add…" })).toBeVisible();
  await screen.unmount();
});

test("a missing service points to Add after the list arrives without opening an editor", async () => {
  await page.viewport(900, 420);
  const deliver = delayList();
  settings.handleNativeSection("settings.section.connections.Notion");
  const screen = await render(Settings);
  await expect.poll(() => vi.mocked(commands.workConnections).mock.calls.length).toBe(1);
  const add = screen.container.querySelector(".server-add")!;
  const button = screen.getByRole("button", { name: "Add…" });
  await expect.element(button).toBeDisabled();
  expect(screen.container.querySelector("[data-highlighted]")).toBeNull();
  settings.handleNativeSection("settings.section.connections.Figma");
  await tick();
  expect(screen.container.querySelector("[data-highlighted]")).toBeNull();
  deliver(list());
  await expect.poll(() => document.activeElement === add).toBe(true);
  expect(add.getAttribute("data-setting")).toBe("connection.figma");
  expect(add.hasAttribute("data-highlighted")).toBe(true);
  expect(add.querySelector("input")).toBeNull();
  await expect.element(button).toBeEnabled();
  await screen.unmount();
});

test("typing in search cancels a jump that is waiting for the server list", async () => {
  const deliver = delayList();
  settings.handleNativeSection("settings.section.connections.Figma");
  const screen = await render(SettingsLookStage);
  await expect.poll(() => vi.mocked(commands.workConnections).mock.calls.length).toBe(1);
  const search = screen.getByRole("searchbox");
  await search.fill("zoom");
  deliver(list());
  await expect.element(screen.getByRole("button", { name: /Default zoom/u })).toBeVisible();
  await expect.element(search).toHaveFocus();
  expect(screen.container.querySelector("[data-setting][data-highlighted]")).toBeNull();
  await screen.unmount();
});

test("a failed request focuses the explanation without offering to add a server", async () => {
  vi.mocked(commands.workConnections).mockRejectedValueOnce(new Error("offline"));
  settings.handleNativeSection("settings.section.connections.Sentry");
  const screen = await render(Settings);
  await expect.element(screen.getByRole("alert")).toBeVisible();
  await expect.poll(() => document.activeElement?.getAttribute("role")).toBe("alert");
  expect(screen.container.querySelector(".server-add")).toBeNull();
  await screen.unmount();
});
