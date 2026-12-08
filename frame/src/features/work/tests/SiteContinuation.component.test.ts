import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import SiteContinuation from "../components/run/SiteContinuation.svelte";

test("opening Allegro stays separate from granting the signed-in continuation", async () => {
  const openSite = vi.fn();
  const useSession = vi.fn(async () => false);
  const screen = await render(SiteContinuation, {
    action: { site: "Allegro", reason: "challenge", useSession, openSite },
  });

  await expect.element(screen.getByText("Allegro asks for a human check.")).toBeVisible();
  await screen.getByRole("button", { name: "Open on Allegro" }).click();
  expect(openSite).toHaveBeenCalledOnce();
  expect(useSession).not.toHaveBeenCalled();

  await screen.getByRole("button", { name: "Continue on Allegro with your session" }).click();
  expect(useSession).toHaveBeenCalledOnce();
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent("Open the site to continue there.");
});

test("the offer fits at reading width in light and dark themes", async () => {
  const screen = await render(SiteContinuation, {
    action: {
      site: "Allegro",
      reason: "denied",
      useSession: async () => true,
      openSite: () => undefined,
    },
  });
  screen.container.style.width = "480px";
  screen.container.style.margin = "120px auto";
  const shots = import.meta.env.VITE_ZEPHIUM_READING_SHOTS;
  for (const [width, height] of [
    [1200, 800],
    [1680, 1000],
  ]) {
    await page.viewport(width!, height!);
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await expect
        .element(screen.getByRole("button", { name: "Continue on Allegro with your session" }))
        .toBeVisible();
      expect(screen.container.scrollWidth).toBeLessThanOrEqual(480);
      if (shots)
        await page.screenshot({ path: `${shots}/site-continuation-${width}-${theme}.png` });
    }
  }
  delete document.documentElement.dataset.theme;
});
