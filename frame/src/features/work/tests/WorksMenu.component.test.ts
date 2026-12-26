import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import { applyLanguage } from "$shared/lib/locale.svelte";
import WorksMenu from "../components/top/WorksMenu.svelte";

test("the open menu updates recent works at midnight without losing the search", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  vi.setSystemTime(new Date(2026, 8, 24, 23, 59, 57));
  const session = new WorkEnvironmentSession("profile", "space");
  session.works = [
    {
      id: "01M3PGBTDZVSAZZ8MBTKGXXDR9",
      space: session.space,
      title: "Travel plans",
      name: null,
      lifecycle: "active",
      revision: "1",
      requests: [],
      touched_ms: String(new Date(2026, 8, 24, 17, 5).getTime()),
      empty: false,
    },
  ];
  const screen = await render(WorksMenu, { session, untitled: "New work" });
  try {
    await screen.getByRole("button", { name: "Works" }).click();
    const search = page.getByPlaceholder("Search works");
    await search.fill("Travel");
    await expect.element(page.getByText("Travel plans")).toBeVisible();
    await vi.advanceTimersByTimeAsync(5000);
    await expect.element(page.getByText("Yesterday", { exact: true })).toBeVisible();
    await expect.element(search).toHaveValue("Travel");
    await applyLanguage("fr");
    await vi.advanceTimersByTimeAsync(24 * 60 * 60 * 1000);
    await expect.element(page.getByText("jeudi", { exact: true })).toBeVisible();
  } finally {
    await screen.unmount();
    session.dispose();
    vi.useRealTimers();
    await applyLanguage("en");
  }
});
