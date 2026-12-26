import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import SettingsSidebar from "../components/SettingsSidebar.svelte";

const close = vi.hoisted(() => vi.fn());
vi.mock("$domain/surface", () => ({ surface: { close } }));
vi.mock("../components/SettingsNavigation.svelte", () => ({
  default: () => {
    throw new Error("Navigation unavailable");
  },
}));

test("Back to browsing remains available when Settings navigation fails", async () => {
  const screen = await render(SettingsSidebar);
  await expect.element(screen.getByRole("alert")).toBeVisible();
  await screen.getByRole("button", { name: "Back to browsing" }).click();
  expect(close).toHaveBeenCalledOnce();
  await screen.unmount();
});
