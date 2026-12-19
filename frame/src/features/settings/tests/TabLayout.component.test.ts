import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { preferences } from "$domain/preferences";
import TabsPage from "../components/sections/TabsPage.svelte";

const native = vi.hoisted(() => ({ set: vi.fn(), get: vi.fn() }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ settingSet: native.set, settingGet: native.get });
});

afterEach(() => {
  preferences.dispose();
  vi.resetAllMocks();
});

test("tab layout keeps the previous choice on refusal and reads back a retry", async () => {
  let saved = "vertical";
  native.get.mockImplementation(async (key: string) => (key === "ui.tab-layout" ? saved : null));
  native.set
    .mockResolvedValueOnce({ accepted: false })
    .mockImplementation(async (_key: string, value: string) => {
      saved = value;
      return { accepted: true, operation_id: null };
    });
  await preferences.init();
  const screen = await render(TabsPage);
  const layout = screen.getByRole("button", { name: "Tab layout" });
  const above = page.getByRole("option", { name: "Above the page" });
  await expect.element(layout).toHaveTextContent("Sidebar only");
  await layout.click();
  await above.click();
  await expect.poll(preferences.saveFailed).toBe(true);
  await expect.element(layout).toHaveTextContent("Sidebar only");
  await layout.click();
  await above.click();
  await expect.poll(() => preferences.value("ui.tab-layout")).toBe("horizontal");
  await expect.element(layout).toHaveTextContent("Above the page");
  expect(native.set.mock.calls).toEqual([
    ["ui.tab-layout", "horizontal"],
    ["ui.tab-layout", "horizontal"],
  ]);
});
