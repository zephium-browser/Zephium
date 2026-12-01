import "$styles/global.css";
import type { DeskTask } from "$domain/desk-tasks";
import { expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import Today from "../components/Today.svelte";

const base: DeskTask = {
  area: "base",
  task: "one",
  title: "Review scope",
  state: "needs_you",
  finished: false,
  due: null,
  agents: [],
  line: null,
  picture: null,
  activity: 0,
  completedAt: null,
  ask: {
    kind: "session",
    session: "s",
    ask: {
      id: "a",
      kind: "approval",
      text: "Review these changes?",
      options: [
        { id: "allow", label: "Allow", tone: "primary" },
        { id: "deny", label: "Deny", tone: "danger" },
      ],
    },
  },
};
const todo: DeskTask = { ...base, title: "Plan launch", area: "todo", state: "todo", ask: null };
const next: DeskTask = { ...todo, area: "next", title: "Pick a date" };

async function mount(rows: readonly DeskTask[]) {
  await page.viewport(1200, 800);
  const onfield = vi.fn();
  const onopen = vi.fn();
  const onanswer = vi.fn();
  const screen = await render(Today, {
    rows,
    now: new Date(2026, 10, 29),
    profile: null,
    top: 80,
    onfield,
    onopen,
    onanswer,
    onsearch: vi.fn(),
    onputaway: vi.fn(),
    unanswered: () => true,
  });
  return { screen, onfield, onopen, onanswer };
}

test("empty Today shows only the wordmark", async () => {
  const { screen } = await mount([]);
  await expect.element(screen.getByRole("img", { name: "Zephium" })).toBeVisible();
  expect(screen.container.querySelector("[data-today-overview]")).toBeNull();
});

test("Today omits empty sections and the answer buttons keep the task on Today", async () => {
  const { screen, onanswer, onopen } = await mount([todo, base]);
  expect(
    [...screen.container.querySelectorAll("h2")].map((heading) => heading.textContent),
  ).toEqual(["Needs you", "To do"]);
  await screen.getByRole("button", { name: "Deny" }).click();
  expect(onanswer).toHaveBeenCalledExactlyOnceWith(base, "deny");
  expect(onopen).not.toHaveBeenCalled();
  await screen.rerender({ unanswered: () => false });
  await expect.element(screen.getByRole("button", { name: "Deny" })).toBeDisabled();
});

test("Today moves through the card grid and returns to the field above the first row", async () => {
  const { screen, onfield, onopen } = await mount([todo, next]);
  const first = screen.getByRole("button", { name: "Plan launch, To do" });
  const second = screen.getByRole("button", { name: "Pick a date, To do" });
  (first.element() as HTMLElement).focus();
  await userEvent.keyboard("{ArrowRight}");
  await expect.element(second).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  expect(onopen).toHaveBeenCalledExactlyOnceWith("next", expect.any(DOMRect));
  await userEvent.keyboard("{ArrowUp}");
  expect(onfield).toHaveBeenCalledOnce();
});

test("searches count opened pages even when the engine supplied no organic results", async () => {
  const { screen } = await mount([]);
  const search = {
    kind: "pages" as const,
    id: "one",
    text: "Tokyo",
    at: 30,
    engine: null,
    results: { state: "unmapped" as const, failure: null, organic: 0, picture: null },
    also: [],
    pages: [
      {
        id: "p",
        title: "Tokyo",
        host: "example.test",
        tab: null,
        from: null,
        icon: null,
        picture: null,
      },
    ],
  };
  await screen.rerender({
    home: {
      today: {
        key: "2026-11-29",
        entries: [search, { ...search, id: "two", text: "Osaka", pages: [] }],
      },
      earlier: [],
    },
  });
  await expect.element(screen.getByRole("button", { name: /Tokyo/ })).toHaveTextContent("1 page");
  expect(screen.getByRole("button", { name: /Osaka/ }).element().textContent).not.toMatch(
    /results|pages/,
  );
});
