import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import SystemRows from "../components/SystemRows.svelte";

const native = vi.hoisted(() => ({
  kind: "default" as "default" | "incognito",
  needs: 2,
  due: { today: 3, overdue: 1 },
  waiting: [] as string[],
  heard: 0,
}));

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile-a", kind: native.kind }) },
}));
vi.mock("$domain/inbox", () => ({
  InboxBadge: class {
    value = { needs_you: native.needs, results: 0, updates: 0, captures: 0 };
    start = async () => {};
    dispose() {}
  },
  InboxSession: class {
    items = native.waiting.map((automation) => ({
      reason: { kind: "automation_run", automation, run: "run-1" },
    }));
    start = async () => void native.heard++;
    dispose() {}
  },
}));
vi.mock("$domain/tasks", () => ({
  TodayCounts: class {
    value = native.due;
    start = async () => {};
    dispose() {}
  },
}));

function host() {
  const column = document.createElement("div");
  column.className = "browser-sidebar";
  column.style.cssText = "inline-size:240px;padding:8px;";
  document.body.append(column);
  return column;
}

afterEach(() => {
  native.kind = "default";
  native.needs = 2;
  native.waiting = [];
  native.heard = 0;
  document.body.replaceChildren();
});

test("Tasks carries what waits on you as a dot and the day's tasks as a count", async () => {
  const ontasks = vi.fn();
  const onautomations = vi.fn();
  await render(SystemRows, { target: host(), props: { current: "tasks", ontasks, onautomations } });
  const tasks = page.getByRole("button", { name: "Tasks, 2 waiting on you, 4 due" });
  await expect.element(tasks).toBeVisible();
  await expect.element(tasks).toHaveAttribute("aria-current", "page");
  expect(tasks.element().querySelector(".dot")).not.toBeNull();
  await expect.element(tasks).toHaveTextContent("4");
  const automations = page.getByRole("button", { name: "Automations", exact: true });
  expect(automations.element().querySelector(".dot")).toBeNull();
  await automations.click();
  expect(onautomations).toHaveBeenCalledOnce();
  await tasks.click();
  expect(ontasks).toHaveBeenCalledOnce();
});

test("folded, both are icons named by their labels; with nothing waiting there is no dot", async () => {
  native.needs = 0;
  await render(SystemRows, {
    target: host(),
    props: { rail: true, ontasks: () => {}, onautomations: () => {} },
  });
  const tasks = page.getByRole("button", { name: "Tasks, 4 due" });
  await expect.element(tasks).toBeVisible();
  expect(tasks.element().querySelector(".dot")).toBeNull();
  expect(document.querySelector(".system-row")).toBeNull();
});

test("a private window reads nothing, and Tasks stays out while the layer is off", async () => {
  native.kind = "incognito";
  await render(SystemRows, {
    target: host(),
    props: { tasks: false, ontasks: () => {}, onautomations: () => {} },
  });
  await expect.element(page.getByRole("button", { name: "Automations" })).toBeVisible();
  expect(page.getByRole("button", { name: /Tasks/ }).elements()).toHaveLength(0);
});

test("Automations takes the dot when one of the decisions waiting is an automation's", async () => {
  native.waiting = ["a-week"];
  await render(SystemRows, {
    target: host(),
    props: { ontasks: () => {}, onautomations: () => {} },
  });
  const automations = page.getByRole("button", { name: "Automations, One needs you" });
  await expect.element(automations).toBeVisible();
  expect(automations.element().querySelector(".dot")).not.toBeNull();
});

test("with nothing waiting, the automations' share of it is never read", async () => {
  native.needs = 0;
  native.waiting = ["a-week"];
  await render(SystemRows, {
    target: host(),
    props: { ontasks: () => {}, onautomations: () => {} },
  });
  await expect
    .element(page.getByRole("button", { name: "Automations", exact: true }))
    .toBeVisible();
  expect(native.heard).toBe(0);
});
