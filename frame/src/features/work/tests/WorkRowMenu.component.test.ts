import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import type { WorkEnvironmentSummary } from "$shared/ipc/bindings";
import WorksMenu from "../components/top/WorksMenu.svelte";

const loading = vi.hoisted(() => {
  let finish!: () => void;
  const wait = new Promise<void>((done) => (finish = done));
  return { calls: 0, pause: false, wait, finish };
});
vi.mock("../components/top/WorkRowMenu.svelte", async (original) => {
  loading.calls++;
  const actual = await original<typeof import("../components/top/WorkRowMenu.svelte")>();
  if (loading.pause) await loading.wait;
  return actual;
});

test("actions load for the requested Work and leave the search usable while loading", async () => {
  const session = new WorkEnvironmentSession("profile", "space");
  const work: WorkEnvironmentSummary = {
    id: "01M3PGBTDZVSAZZ8MBTKGXXDR9",
    space: session.space,
    title: "Travel plans",
    name: null,
    lifecycle: "active",
    revision: "1",
    touched_ms: "10",
    empty: false,
    requests: [],
  };
  session.works = [work, { ...work, id: "01M3PGBTDZVSAZZ8MBTKGXXDR8", title: "Packing" }];
  const screen = await render(WorksMenu, { session, untitled: "New work" });
  try {
    await screen.getByRole("button", { name: "Works" }).click();
    const search = page.getByPlaceholder("Search works");
    const options = page.getByRole("button", { name: "Options for Packing" });
    const menu = page.getByRole("menu");
    const rename = page.getByRole("menuitem", { name: "Rename" });
    await expect.element(options).toBeInTheDocument();
    await expect.element(search).toHaveFocus();
    expect(loading.calls).toBe(0);
    loading.pause = true;
    await options.click();
    await expect.poll(() => loading.calls).toBe(1);
    await expect.element(options).toHaveAttribute("aria-busy", "true");
    await search.fill("Travel");
    loading.finish();
    await import("../components/top/WorkRowMenu.svelte");
    await new Promise(requestAnimationFrame);
    await expect.element(search).toHaveFocus();
    await expect.element(rename).not.toBeInTheDocument();
    await search.clear();
    await expect.element(options).toBeInTheDocument();
    await expect.element(rename).not.toBeInTheDocument();

    await page.getByText("Travel plans", { exact: true }).click({ button: "right" });
    await rename.click();
    const input = page.getByRole("textbox");
    await expect.element(input).toHaveValue("Travel plans");
    await expect.element(input).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.element(input).not.toBeInTheDocument();
    (options.element() as HTMLButtonElement).focus();
    await userEvent.keyboard("{Enter}");
    await expect.element(rename).toBeVisible();
    await expect.element(menu).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.element(options).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect.element(rename).toBeVisible();
    await expect.element(menu).toHaveFocus();
    await userEvent.keyboard("{ArrowDown}");
    await expect.element(rename).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    await expect.element(input).toHaveValue("Packing");
    await expect.element(input).toHaveFocus();
  } finally {
    loading.finish();
    await screen.unmount();
    session.dispose();
  }
});
