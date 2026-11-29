import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { tabFixture } from "$shared/testing/fixtures";
import TabWakeCover from "../components/TabWakeCover.svelte";

test("a waking tab keeps its title and icon available when its stored picture is absent or fails", async () => {
  const tab = tabFixture({
    title: "Forecast",
    availability: { state: "restoring", preview: null },
  });
  const screen = await render(TabWakeCover, { tab });
  await expect.element(screen.getByText("Forecast")).toBeVisible();
  expect(screen.container.querySelector("[data-favicon]")).toBeTruthy();
  expect(screen.container.querySelector("img")).toBeNull();
  await screen.rerender({
    tab: { ...tab, availability: { state: "restoring", preview: "data:image/jpeg,invalid" } },
  });
  await expect.poll(() => screen.container.querySelector("img")?.hidden).toBe(true);
  await expect.element(screen.getByText("Forecast")).toBeVisible();
});
