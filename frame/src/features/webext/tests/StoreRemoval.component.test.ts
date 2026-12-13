import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { tick } from "svelte";
import { webext } from "$domain/webext";
import { extensionFixture } from "$shared/testing/fixtures";
import StoreInstallRail from "../components/StoreInstallRail.svelte";

const native = vi.hoisted(() => ({ list: vi.fn(), uninstall: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    webExtensionList: native.list,
    webExtensionUninstall: native.uninstall,
  });
});
vi.mock("$domain/tabs", async (original) => ({
  ...(await original<typeof import("$domain/tabs")>()),
  tabs: {
    activeTab: () => ({ url: "https://chromewebstore.google.com/detail/" + "a".repeat(32) }),
  },
}));
vi.mock("$domain/surface", async (original) => ({
  ...(await original<typeof import("$domain/surface")>()),
  surface: { currentPage: () => null },
}));

const row = extensionFixture("a".repeat(32), {
  name: "Reader",
  profile_id: "one",
  install_id: "first",
});

async function publish(entry: typeof row) {
  native.list.mockResolvedValue({ status: "ok", data: [entry] });
  await webext.refresh();
  await tick();
}

beforeEach(async () => {
  native.uninstall.mockReset().mockResolvedValue({ status: "ok", data: null });
  await publish(row);
});

test.each([{ profile_id: "two" }, { install_id: "replacement" }])(
  "the second click cannot remove a different installation after %o",
  async (change) => {
    const screen = await render(StoreInstallRail);
    const remove = screen.getByRole("button", { name: "Remove from Zephium" });
    await remove.click();
    const confirm = screen.getByRole("button", {
      name: "Click again to remove Reader and its data",
    });
    await expect.element(confirm).toBeVisible();
    await publish({ ...row, ...change });
    expect(confirm.query()).toBeNull();
    await remove.click();
    expect(native.uninstall).not.toHaveBeenCalled();
    await confirm.click();
    expect(native.uninstall).toHaveBeenCalledExactlyOnceWith(row.id);
  },
);

test("a fresh list for the same installation keeps the second click", async () => {
  const screen = await render(StoreInstallRail);
  await screen.getByRole("button", { name: "Remove from Zephium" }).click();
  await publish({ ...row });
  await screen.getByRole("button", { name: "Click again to remove Reader and its data" }).click();
  expect(native.uninstall).toHaveBeenCalledExactlyOnceWith(row.id);
});
