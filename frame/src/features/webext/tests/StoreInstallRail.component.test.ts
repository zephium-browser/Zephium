import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { webext } from "$domain/webext";
import StoreInstallRail from "../components/StoreInstallRail.svelte";

const native = vi.hoisted(() => ({ prepare: vi.fn(), button: vi.fn(async () => true) }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionList: async () => ({ status: "ok", data: [] }),
    webExtensionPrepare: native.prepare,
    webExtensionStoreButton: native.button,
  });
});
vi.mock("$domain/tabs", async (original) => ({
  ...(await original<typeof import("$domain/tabs")>()),
  tabs: {
    activeId: () => "tab",
    activeTab: () => ({ url: "https://chromewebstore.google.com/detail/" + "a".repeat(32) }),
  },
}));
vi.mock("$domain/surface", async (original) => ({
  ...(await original<typeof import("$domain/surface")>()),
  surface: { currentPage: () => null },
}));

test("the rail and in-page button leave Installing after the review request rejects", async () => {
  await webext.refresh();
  let reject!: (reason: Error) => void;
  native.prepare
    .mockReturnValueOnce(new Promise((_, fail) => (reject = fail)))
    .mockResolvedValueOnce({ status: "error", error: "Review unavailable" });
  const screen = await render(StoreInstallRail);
  const add = screen.getByRole("button", { name: "Add to Zephium" });
  await add.click();
  const busy = screen.getByRole("button", { name: "Installing…" });
  await expect.element(busy).toBeDisabled();
  webext.showStoreButton("tab", "a".repeat(32), (state) => state);
  expect(native.button).toHaveBeenLastCalledWith("tab", "a".repeat(32), "adding", "adding");
  reject(new Error("connection lost"));
  await expect.element(add).toBeEnabled();
  expect(add.element().getAttribute("title")).toBe(webext.error());
  webext.showStoreButton("tab", "a".repeat(32), (state) => state);
  expect(native.button).toHaveBeenLastCalledWith("tab", "a".repeat(32), "add", "add");
  await add.click();
  expect(native.prepare).toHaveBeenCalledTimes(2);
  await expect.element(add).toHaveAttribute("title", "Review unavailable");
});
