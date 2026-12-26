import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import "$styles/global.css";
import type { WebExtensionView } from "$shared/ipc/bindings";
import WebExtensionManager from "../components/WebExtensionManager.svelte";

const native = vi.hoisted(() => ({
  list: vi.fn(),
  retry: vi.fn(),
  close: vi.fn(),
  setAccess: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionList: native.list,
    webExtensionRetry: native.retry,
    webExtensionSetAccess: native.setAccess,
  });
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

const scoped: WebExtensionView = { ...extension, state: "running", site_scoped: true };

async function enterSite() {
  native.list.mockResolvedValue({ status: "ok", data: [scoped] });
  render(WebExtensionManager);
  await page.getByRole("button", { name: "More for Fixture" }).click();
  await page.getByRole("menuitemcheckbox", { name: "On specific sites…" }).click();
  const field = page.getByRole("textbox", { name: "Add site" });
  await field.fill("example.org");
  return field;
}

test("a refused site list stays editable and can be saved again", async () => {
  const field = await enterSite();
  const done = page.getByRole("button", { name: "Done" });
  native.setAccess.mockResolvedValueOnce({ status: "error", error: "Could not save this site" });
  await done.click();
  await expect.element(page.getByRole("alert")).toHaveTextContent("Could not save this site");
  await expect.element(field).toHaveFocus();
  await expect.element(page.getByText("example.org")).toBeVisible();
  await field.fill("another.example");
  native.setAccess.mockResolvedValueOnce({ status: "ok", data: null });
  native.list.mockResolvedValue({
    status: "ok",
    data: [{ ...scoped, access: "sites", sites: ["example.org", "another.example"] }],
  });
  await done.click();
  await expect.element(field).not.toBeInTheDocument();
  await expect.element(page.getByText("2 sites")).toBeVisible();
  expect(native.setAccess).toHaveBeenLastCalledWith("same-extension", "sites", [
    "example.org",
    "another.example",
  ]);
  await expect.element(page.getByRole("alert")).not.toBeInTheDocument();
});

test("a reply for another profile cannot close the new editor or report an error there", async () => {
  const field = await enterSite();
  const next = { ...scoped, profile_id: "profile-b", name: "Other profile" };
  let refuse!: (result: { status: "error"; error: string }) => void;
  native.setAccess.mockClear().mockReturnValueOnce(new Promise((resolve) => (refuse = resolve)));
  await page.getByRole("button", { name: "Done" }).click();
  await expect.element(field).toBeDisabled();
  const { webext } = await import("$domain/webext");
  native.list.mockResolvedValue({ status: "ok", data: [next] });
  await webext.refresh();
  await expect.element(field).not.toBeInTheDocument();
  await page.getByRole("button", { name: "More for Other profile" }).click();
  await page.getByRole("menuitemcheckbox", { name: "On specific sites…" }).click();
  await field.fill("keep.example");

  refuse({ status: "error", error: "Old profile" });
  expect(await webext.setAccess(scoped, "sites", ["ignored.example"])).toBeNull();
  expect(native.setAccess).toHaveBeenCalledTimes(1);
  await expect.element(field).toHaveValue("keep.example");
  await expect.element(page.getByText("Old profile")).not.toBeInTheDocument();
});

test("a pending site change holds its draft and a lost reply releases it", async () => {
  native.setAccess.mockClear();
  const field = await enterSite();
  const done = page.getByRole("button", { name: "Done" });
  let fail!: (reason: Error) => void;
  native.setAccess.mockReturnValueOnce(new Promise((_, reject) => (fail = reject)));
  await done.click();
  await expect.element(done).toBeDisabled();
  await expect.element(field).toBeDisabled();
  await expect.element(page.getByRole("button", { name: "Remove example.org" })).toBeDisabled();
  expect(native.setAccess).toHaveBeenCalledTimes(1);
  fail(new Error("lost reply"));
  await expect
    .element(page.getByRole("alert"))
    .toHaveTextContent("This change could not be verified");
  await expect.element(done).toBeEnabled();
  await expect.element(field).toHaveFocus();
  await expect.element(page.getByText("example.org")).toBeVisible();
});

test("an extension installed again with the same id does not inherit the open site editor", async () => {
  const field = await enterSite();
  const { webext } = await import("$domain/webext");
  native.list.mockResolvedValue({
    status: "ok",
    data: [{ ...scoped, install_id: "install-b", name: "Replacement" }],
  });
  await webext.refresh();
  await expect.element(page.getByText("Replacement", { exact: true })).toBeVisible();
  await expect.element(field).not.toBeInTheDocument();
});
