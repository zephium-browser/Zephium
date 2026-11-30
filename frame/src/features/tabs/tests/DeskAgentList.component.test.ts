import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { DeskRun } from "$domain/desk-runs";
import DeskAgentList from "../components/DeskAgentList.svelte";

const RUNS: DeskRun[] = [
  {
    objective: "w-flights",
    title: "Flights to Lisbon in March under 300",
    state: "working",
    at: 6,
  },
  { objective: "w-stay", title: "Book the Alfama apartment", state: "waiting", at: 5 },
  { objective: "w-arch", title: "Modern AI SaaS architecture", state: "done", at: 4 },
  { objective: "w-dentist", title: "A dentist near Príncipe Real", state: "failed", at: 3 },
  { objective: "w-gift", title: "A birthday gift for Ana", state: "stopped", at: 2 },
  { objective: "w-notes", title: "Summarise this week's notes", state: "idle", at: 1 },
];

function host(theme: "light" | "dark") {
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.material = "none";
  const column = document.createElement("div");
  column.className = "browser-sidebar";
  column.style.cssText = "inline-size:260px;padding:12px 8px;";
  document.body.style.background = "var(--color-chrome)";
  document.body.append(column);
  return column;
}

afterEach(() => {
  document.body.replaceChildren();
  delete document.documentElement.dataset.material;
});

test("each run says where it stands, and opening one names it", async () => {
  const onopen = vi.fn();
  await render(DeskAgentList, {
    target: host("light"),
    props: { runs: RUNS, seed: "desk", onopen },
  });
  const rows = page.getByRole("list").first().getByRole("button");
  await expect
    .element(rows.nth(0))
    .toHaveAccessibleName("Flights to Lisbon in March under 300, Working");
  await expect.element(rows.nth(1)).toHaveAccessibleName("Book the Alfama apartment, Needs you");
  expect(document.querySelectorAll(".run")).toHaveLength(4);
  await rows.nth(1).click();
  expect(onopen).toHaveBeenCalledExactlyOnceWith("w-stay");

  await page.getByRole("button", { name: "Show all 6" }).click();
  expect(document.querySelectorAll(".run")).toHaveLength(6);
  await expect
    .element(page.getByRole("button", { name: "Summarise this week's notes", exact: true }))
    .toBeVisible();
  await page.getByRole("button", { name: "Show fewer" }).click();
  expect(document.querySelectorAll(".run")).toHaveLength(4);
  await expect.element(page.getByRole("button", { name: "New agent" })).not.toBeInTheDocument();
});

test("with nothing asked the list draws nothing", async () => {
  await render(DeskAgentList, {
    target: host("light"),
    props: { runs: [], seed: "d", onopen: () => {} },
  });
  expect(document.querySelector(".runs")).toBeNull();
  expect(document.body.querySelector("button")).toBeNull();
});

for (const theme of ["light", "dark"] as const)
  test(`the desk's agents, ${theme}`, async () => {
    await page.viewport(300, 340);
    await render(DeskAgentList, {
      target: host(theme),
      props: { runs: RUNS, seed: "desk", onopen: () => {} },
    });
    await new Promise((resolve) => setTimeout(resolve, 300));
    await page.screenshot({ path: `../../../../../target/look/desk-agents/list-${theme}.png` });
  });
