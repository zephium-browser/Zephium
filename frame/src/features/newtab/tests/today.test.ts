import type { DeskTask } from "$domain/desk-tasks";
import type { HomeModel, Search } from "$domain/home";
import type { WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { taskDue } from "$session/desk-chrome";
import { expect, test } from "vitest";
import { gridDestination, looseSearches, taskPicture, todayTasks } from "../lib/today";

const task: DeskTask = {
  area: "area",
  task: "task",
  title: "Plan",
  state: "todo",
  finished: false,
  due: null,
  agents: [],
  line: null,
  ask: null,
  picture: null,
  activity: 0,
  completedAt: null,
};

test("section priority keeps current asks visible and excludes old or invalid completion dates", () => {
  const done = { ...task, state: "done" as const };
  const rows: DeskTask[] = [
    { ...task, state: "needs_you", finished: true },
    { ...task, state: "running", finished: true },
    { ...task, state: "waiting", finished: true },
    done,
    { ...done, completedAt: "not a date" },
    { ...done, completedAt: new Date(2026, 10, 28).toISOString() },
    { ...done, completedAt: new Date(2026, 10, 29).toISOString() },
  ];
  const result = todayTasks(rows, new Date(2026, 10, 29, 12));
  expect(result.needs_you).toEqual([rows[0]]);
  expect(result.running).toEqual([rows[1]]);
  expect(result.finished).toEqual([rows[2]]);
  expect(result.done).toEqual([rows[6]]);
  expect(result.waiting).toEqual([]);
});

test("loose search rows use element IDs, exclude assigned searches, and cap the list at six", () => {
  const search: Search = {
    id: "search",
    kind: "pages",
    text: "test",
    engine: null,
    at: 12,
    results: { state: "unmapped", failure: null, organic: 0, picture: null },
    also: [],
    pages: [],
  };
  const model: HomeModel = {
    today: {
      key: "2026-11-29",
      entries: Array.from({ length: 9 }, (_, i) => ({ ...search, id: String(i) })),
    },
    earlier: [],
  };
  const snapshot = {
    elements: [
      { id: "held", area: "task", reference: { kind: "search", search: "0" } },
      { id: "loose", area: null, reference: { kind: "search", search: "1" } },
    ],
  } as WorkEnvironmentSnapshot;
  expect(looseSearches(model, snapshot).map((row) => row.id)).toEqual([
    "loose",
    "2",
    "3",
    "4",
    "5",
    "6",
  ]);
});

test("the grid follows visual rows and horizontal positions", () => {
  const stops = [
    { top: 0, left: 0, width: 250 },
    { top: 0, left: 260, width: 250 },
    { top: 180, left: 0, width: 510 },
    { top: 250, left: 0, width: 510 },
  ];
  expect(gridDestination(stops, 0, "ArrowRight")).toBe(1);
  expect(gridDestination(stops, 1, "ArrowDown")).toBe(2);
  expect(gridDestination(stops, 2, "ArrowDown")).toBe(3);
  expect(gridDestination(stops, 0, "ArrowUp")).toBe(-1);
  expect(gridDestination(stops, 2, "Enter")).toBeNull();
});

test("task pictures admit only bounded native media or preview addresses", () => {
  expect(taskPicture("http://zephium-media.localhost/frame/1")).toBeTruthy();
  expect(taskPicture("zephium-media://localhost/photo")).toBeTruthy();
  expect(taskPicture("https://example.com/photo")).toBeNull();
  expect(taskPicture("http://zephium-media.localhost.example.com/photo")).toBeNull();
  expect(taskPicture("zephium-media://localhost/a b")).toBeNull();
  expect(taskPicture(`zephium-media://localhost/${"a".repeat(512)}`)).toBeNull();
});

test("due dates reject malformed input and distinguish today from overdue", () => {
  const now = new Date(2026, 10, 29, 12);
  expect(taskDue({ date: "2026-02-30", time: null }, now)).toBeNull();
  expect(taskDue({ date: "2026-11-29", time: null }, now)).toEqual({ text: "Today", late: false });
  expect(taskDue({ date: "2026-11-28", time: null }, now)?.late).toBe(true);
});
