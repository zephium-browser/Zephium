import "$styles/global.css";
import type { DeskTask } from "$domain/desk-tasks";
import { expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import TaskList from "../components/TaskList.svelte";

const base: DeskTask = {
  area: "one",
  task: "resource",
  title: "Read the report",
  state: "running",
  finished: false,
  due: null,
  agents: [],
  line: null,
  ask: null,
  picture: null,
  activity: 0,
  completedAt: null,
};
const rows: DeskTask[] = [base, { ...base, area: "two", title: "Plan follow-up", state: "todo" }];
const mount = (given: readonly DeskTask[] = rows) =>
  render(TaskList, {
    rows: given,
    current: null,
    now: new Date(),
    onopen: vi.fn(),
    onnew: vi.fn(),
    onrename: vi.fn(),
    oncomplete: vi.fn(),
    onwaiting: vi.fn(),
    onremove: vi.fn(),
  });

test("arrows move between task rows and Enter focuses the task without changing the list height", async () => {
  const onopen = vi.fn();
  const screen = await mount();
  await screen.rerender({ onopen });
  const first = screen.getByRole("button", { name: "Read the report, Running" });
  const second = screen.getByRole("button", { name: "Plan follow-up, To do" });
  (first.element() as HTMLElement).focus();
  const before = screen.container.getBoundingClientRect().height;
  await userEvent.keyboard("{ArrowDown}{Enter}");
  expect(onopen).toHaveBeenCalledExactlyOnceWith("two", expect.any(DOMRect));
  await expect.element(second).toHaveFocus();
  await screen.rerender({ current: "two" });
  await expect.element(second).toHaveAttribute("aria-current", "true");
  expect(screen.container.getBoundingClientRect().height).toBe(before);
});

test("cancelled and empty edits preserve the title, and Enter saves a nonempty title", async () => {
  const onrename = vi.fn();
  const screen = await mount();
  await screen.rerender({ onrename });
  const first = screen.getByRole("button", { name: "Read the report, Running" });
  (first.element() as HTMLElement).focus();
  await userEvent.keyboard("{F2}");
  const input = screen.getByRole("textbox", { name: "Rename" });
  await input.fill("   ");
  await userEvent.keyboard("{Enter}");
  expect(onrename).not.toHaveBeenCalled();
  await userEvent.keyboard("{F2}");
  await input.fill("My draft");
  await userEvent.keyboard("{Escape}");
  expect(onrename).not.toHaveBeenCalled();
  await userEvent.keyboard("{F2}");
  await input.fill("My report");
  await userEvent.keyboard("{Enter}");
  expect(onrename).toHaveBeenCalledExactlyOnceWith("one", "My report");
});

test("Tasks collapses and expands its rows, and the empty section offers New task", async () => {
  const onnew = vi.fn();
  const screen = await mount([]);
  await screen.rerender({ onnew });
  await screen.getByRole("button", { name: "New task" }).last().click();
  expect(onnew).toHaveBeenCalledOnce();
  await screen.getByRole("button", { name: "Tasks", exact: true }).click();
  await expect
    .element(screen.getByRole("button", { name: "Tasks", exact: true }))
    .toHaveAttribute("aria-expanded", "false");
});

test("secondary click exposes the task's actions and applies Waiting to the selected row", async () => {
  const onwaiting = vi.fn();
  const screen = await mount();
  await screen.rerender({ onwaiting });
  await userEvent.click(screen.getByRole("button", { name: "Plan follow-up, To do" }), {
    button: "right",
  });
  await screen.getByRole("menuitem", { name: "Waiting on something" }).click();
  expect(onwaiting).toHaveBeenCalledExactlyOnceWith("two", true);
});

const promoted: DeskTask[] = [
  { ...rows[1]!, state: "running" },
  { ...base, state: "todo" },
];
const orderOf = (container: HTMLElement) =>
  [...container.querySelectorAll<HTMLElement>("[data-task-row]")].map((row) => row.dataset.taskRow);

test("rows update their state in place while hovered so the click opens the intended task", async () => {
  const screen = await mount();
  const onopen = vi.fn();
  await screen.rerender({ onopen });
  await screen.getByRole("button", { name: "Plan follow-up, To do" }).hover();
  await screen.rerender({ rows: promoted });
  expect(orderOf(screen.container)).toEqual(["one", "two"]);
  await screen.getByRole("button", { name: "Plan follow-up, Running" }).click();
  expect(onopen).toHaveBeenCalledExactlyOnceWith("two", expect.any(DOMRect));
  await screen.getByRole("button", { name: "Tasks", exact: true }).hover();
  (document.activeElement as HTMLElement).blur();
  await expect.poll(() => orderOf(screen.container)).toEqual(["two", "one"]);
});

test("keyboard focus holds the displayed order until it leaves and idle updates apply immediately", async () => {
  const screen = await mount();
  const first = screen.getByRole("button", { name: "Read the report, Running" });
  (first.element() as HTMLElement).focus();
  await screen.rerender({ rows: promoted });
  expect(orderOf(screen.container)).toEqual(["one", "two"]);
  await userEvent.keyboard("{ArrowDown}");
  await expect
    .element(screen.getByRole("button", { name: "Plan follow-up, Running" }))
    .toHaveFocus();
  (screen.getByRole("button", { name: "Tasks", exact: true }).element() as HTMLElement).focus();
  await expect.poll(() => orderOf(screen.container)).toEqual(["two", "one"]);
  await screen.rerender({ rows });
  expect(orderOf(screen.container)).toEqual(["one", "two"]);
});
