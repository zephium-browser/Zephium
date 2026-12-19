import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { WebExtensionView } from "$shared/ipc/bindings";
import { extension } from "./extension";
import WebExtensionManager from "../components/WebExtensionManager.svelte";

const native = vi.hoisted(() => ({
  list: vi.fn(),
  retry: vi.fn(),
  enable: vi.fn(),
  close: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionList: native.list,
    webExtensionRetry: native.retry,
    webExtensionSetEnabled: native.enable,
  });
});
vi.mock("$domain/surface", () => ({ surface: { close: native.close } }));
vi.mock("../lib/catalog", () => ({ catalog: [], storeListing: () => "" }));

test("changing a switch waits for the registry and a second click cannot repeat it", async () => {
  const on = extension({ name: "Reader" });
  const off = { ...on, enabled: false, state: "off" };
  native.list.mockReset().mockResolvedValueOnce({ status: "ok", data: [on] });
  let publish!: (value: { status: "ok"; data: WebExtensionView[] }) => void;
  native.list.mockReturnValueOnce(new Promise((resolve) => (publish = resolve)));
  native.enable.mockReset().mockResolvedValue({ status: "ok", data: null });
  const screen = await render(WebExtensionManager);
  const toggle = screen.getByRole("switch", { name: "Turn Reader on or off" });
  await toggle.click();
  await expect.element(toggle).toBeDisabled();
  await expect.element(toggle).toHaveAttribute("aria-checked", "true");
  (toggle.element() as HTMLButtonElement).click();
  expect(native.enable).toHaveBeenCalledExactlyOnceWith(on.id, false);
  publish({ status: "ok", data: [off] });
  await expect.element(toggle).toBeEnabled();
  await expect.element(toggle).toHaveAttribute("aria-checked", "false");
});

test("a retry locks only the affected switch and releases both controls after refusal", async () => {
  const failed = extension({ name: "Reader", state: "failed" });
  const other = { ...failed, name: "Other", id: "other", install_id: "other-install" };
  native.list.mockReset().mockResolvedValue({ status: "ok", data: [failed, other] });
  let refuse!: (value: { status: "error"; error: string }) => void;
  native.retry.mockReset().mockReturnValueOnce(new Promise((resolve) => (refuse = resolve)));
  const screen = await render(WebExtensionManager);
  const reader = screen.getByRole("switch", { name: "Turn Reader on or off" });
  const otherSwitch = screen.getByRole("switch", { name: "Turn Other on or off" });
  const retries = screen.getByRole("button", { name: "Retry", exact: true });
  await expect.element(otherSwitch).toBeVisible();
  await retries.first().click();
  await expect.element(reader).toBeDisabled();
  await expect.element(otherSwitch).toBeEnabled();
  await expect.element(retries.first()).toBeDisabled();
  await expect.element(retries.last()).toBeDisabled();
  refuse({ status: "error", error: "Could not start Reader." });
  await expect.element(screen.getByRole("alert")).toHaveTextContent("Could not start Reader.");
  const { webext } = await import("$domain/webext");
  native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...failed }, other] });
  await webext.refresh();
  await expect.element(screen.getByRole("alert")).toHaveTextContent("Could not start Reader.");
  await expect.element(reader).toBeEnabled();
  await expect.element(retries.first()).toBeEnabled();
  await expect.element(retries.last()).toBeEnabled();
  expect(native.retry).toHaveBeenCalledExactlyOnceWith(failed.profile_id, failed.install_id);
  native.list.mockResolvedValueOnce({
    status: "ok",
    data: [{ ...failed, install_id: "replacement" }],
  });
  await webext.refresh();
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
});

test("a refusal remains visible when startup finished while disabling the extension", async () => {
  const running = extension({ name: "Reader" });
  native.list
    .mockReset()
    .mockResolvedValue({ status: "ok", data: [{ ...running, state: "starting" }] });
  native.enable
    .mockReset()
    .mockResolvedValue({ status: "error", error: "Could not disable Reader." });
  const screen = await render(WebExtensionManager);
  const toggle = screen.getByRole("switch", { name: "Turn Reader on or off" });
  await expect.element(toggle).toBeVisible();
  native.list.mockResolvedValue({ status: "ok", data: [running] });
  (toggle.element() as HTMLButtonElement).click();
  await expect.element(toggle).toBeEnabled();
  await expect.element(toggle).toHaveAttribute("aria-checked", "true");
  await expect.element(screen.getByRole("alert")).toHaveTextContent("Could not disable Reader.");
  expect(native.enable).toHaveBeenCalledExactlyOnceWith(running.id, false);

  const { webext } = await import("$domain/webext");
  native.list.mockResolvedValueOnce({ status: "ok", data: [{ ...running, state: "failed" }] });
  await webext.refresh();
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
});

test("an unconfirmed switch change stays visible and can be retried", async () => {
  const row = extension({ name: "Recorder" });
  native.list.mockReset().mockResolvedValue({ status: "ok", data: [row] });
  native.enable.mockReset().mockResolvedValueOnce({ status: "ok", data: true });
  const screen = await render(WebExtensionManager);
  const toggle = screen.getByRole("switch", { name: "Turn Recorder on or off" });
  await toggle.click();
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("This change could not be verified. Try again.");
  await expect.element(toggle).toHaveAttribute("aria-checked", "true");
  native.enable.mockResolvedValueOnce({ status: "ok", data: null });
  native.list.mockResolvedValueOnce({
    status: "ok",
    data: [{ ...row, enabled: false, state: "off" }],
  });
  await toggle.click();
  await expect.element(toggle).toHaveAttribute("aria-checked", "false");
  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  expect(native.enable).toHaveBeenCalledTimes(2);
});
