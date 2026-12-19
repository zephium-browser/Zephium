import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import "$styles/global.css";
import type { WebExtensionView } from "$shared/ipc/bindings";
import WebExtensionManager from "../components/WebExtensionManager.svelte";

const native = vi.hoisted(() => ({ list: vi.fn(), retry: vi.fn(), close: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ webExtensionList: native.list, webExtensionRetry: native.retry });
});
vi.mock("$domain/surface", () => ({ surface: { close: native.close } }));
vi.mock("../lib/catalog", () => ({ catalog: [], storeListing: () => "" }));

const extension: WebExtensionView = {
  profile_id: "profile-a",
  install_id: "install-a",
  id: "same-extension",
  name: "Fixture",
  version: "1.0",
  description: "",
  enabled: true,
  icon: null,
  state: "starting",
  error: null,
  warnings: [],
  limitations: [],
  access: "all",
  sites: [],
  site_scoped: false,
  has_options: false,
  held_update: null,
  sideloaded: false,
  pinned: false,
};

beforeEach(async () => {
  vi.resetAllMocks();
  // Unmounting the manager keeps the current profile's registry alive.
  const { webext } = await import("$domain/webext");
  native.list.mockResolvedValueOnce({ status: "ok", data: [] });
  await webext.refresh();
  native.list.mockClear();
});

test("an unanswered list is not an empty registry", async () => {
  let finish!: (value: { status: "ok"; data: [] }) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  render(WebExtensionManager);
  await expect.element(page.getByText("Loading…")).toBeVisible();
  expect(page.getByText("Add your first extension").query()).toBeNull();
  finish({ status: "ok", data: [] });
  await expect.element(page.getByText("Add your first extension")).toBeVisible();
});

test.each(["refused", "rejected"])("reload reads the registry after a %s list", async (reason) => {
  if (reason === "refused")
    native.list.mockResolvedValueOnce({ status: "error", error: "internal" });
  else native.list.mockRejectedValueOnce(new Error("internal"));
  let finish!: (value: { status: "ok"; data: [] }) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  render(WebExtensionManager);
  const alert = page.getByRole("alert");
  await expect.element(alert).toHaveTextContent("This view could not be loaded.");
  expect(alert.element().textContent).not.toContain("internal");
  expect(page.getByText("Add your first extension").query()).toBeNull();
  const reload = alert.getByRole("button", { name: "Reload" });
  await reload.click();
  await expect.element(reload).toBeDisabled();
  finish({ status: "ok", data: [] });
  await expect.element(page.getByText("Add your first extension")).toBeVisible();
  expect(alert.query()).toBeNull();
  expect(native.list).toHaveBeenCalledTimes(2);
  expect(native.retry).not.toHaveBeenCalled();
});

test("a failed refresh keeps the last registry until a retry succeeds", async () => {
  const { webext } = await import("$domain/webext");
  native.list
    .mockResolvedValueOnce({ status: "ok", data: [{ ...extension, state: "running" }] })
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValueOnce({ status: "ok", data: [] });
  render(WebExtensionManager);
  const version = page.getByText("Version 1.0");
  await expect.element(version).toBeVisible();
  await webext.refresh();
  await expect.element(page.getByRole("alert")).toBeVisible();
  await expect.element(version).toBeVisible();
  await page.getByRole("button", { name: "Reload", exact: true }).click();
  await expect.element(page.getByText("Add your first extension")).toBeVisible();
  expect(version.query()).toBeNull();
});

test("startup preparation failure becomes visible and retry retains the displayed installation", async () => {
  const message =
    "The extension package could not be prepared. Retry, or reinstall it from its original source.";
  native.list.mockResolvedValueOnce({ status: "ok", data: [extension] });
  native.list.mockResolvedValue({
    status: "ok",
    data: [{ ...extension, state: "failed", error: message }],
  });
  native.retry.mockImplementation(async () => {
    native.list.mockResolvedValue({ status: "ok", data: [{ ...extension, state: "running" }] });
    return { status: "ok", data: null };
  });
  render(WebExtensionManager);
  await expect.element(page.getByText("Starting…")).toBeVisible();
  await expect.element(page.getByText(`Couldn't start: ${message}`)).toBeVisible();
  await page.getByRole("button", { name: "Retry", exact: true }).click();
  expect(native.retry).toHaveBeenCalledExactlyOnceWith("profile-a", "install-a");
  await expect.element(page.getByText("Version 1.0")).toBeVisible();
});
