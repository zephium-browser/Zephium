import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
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
  const onnew = vi.fn();
  await render(DeskAgentList, {
    target: host("light"),
    props: { runs: RUNS, seed: "desk", onopen, onnew },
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

  await page.getByRole("button", { name: "New agent" }).click();
  expect(onnew).toHaveBeenCalledOnce();
});

test("the other agents say they are not connected and start nothing", async () => {
  const onopen = vi.fn();
  const onnew = vi.fn();
  await render(DeskAgentList, {
    target: host("light"),
    props: { runs: [], seed: "d", onopen, onnew },
  });
  expect(document.querySelector(".runs")).toBeNull();
  const claude = page.getByRole("button", { name: "Claude Code, not connected yet" });
  await claude.click();
  await expect
    .element(page.getByRole("status"))
    .toHaveTextContent("Claude Code isn’t connected yet");
  await expect.element(claude).toHaveAttribute("aria-expanded", "true");
  await claude.click();
  await expect.element(page.getByRole("status")).not.toBeInTheDocument();
  (claude.element() as HTMLElement).focus();
  await userEvent.keyboard("{Enter}");
  await expect.element(page.getByRole("status")).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("status")).not.toBeInTheDocument();
  expect(onopen).not.toHaveBeenCalled();
  expect(onnew).not.toHaveBeenCalled();
});

for (const theme of ["light", "dark"] as const)
  test(`the desk's agents, ${theme}`, async () => {
    await page.viewport(300, 340);
    await render(DeskAgentList, {
      target: host(theme),
      props: { runs: RUNS, seed: "desk", onopen: () => {}, onnew: () => {} },
    });
    await page.getByRole("button", { name: "Codex, not connected yet" }).click();
    await new Promise((resolve) => setTimeout(resolve, 300));
    await page.screenshot({ path: `../../../../../target/look/desk-agents/list-${theme}.png` });
  });
