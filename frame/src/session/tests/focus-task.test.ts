import { expect, test } from "vitest";
import type { TaskRow } from "$domain/resources";
import {
  MAX_TASK_TITLE,
  focusTaskKey,
  offeredTasks,
  parseFocusTask,
  readFocusTask,
  serializeFocusTask,
  writeFocusTask,
} from "../focus-task";

function store(initial: Record<string, string> = {}) {
  const entries = new Map(Object.entries(initial));
  return {
    entries,
    getItem: (key: string) => entries.get(key) ?? null,
    setItem: (key: string, value: string) => void entries.set(key, value),
    removeItem: (key: string) => void entries.delete(key),
  };
}

const task = { id: "task-1", title: "Write the report" };

test("a stored task round-trips and profiles stay apart", () => {
  const memory = store();
  writeFocusTask("alex", task, memory);
  expect(readFocusTask("alex", memory)).toEqual(task);
  expect(readFocusTask("sam", memory)).toBeNull();
  expect(memory.entries.has(focusTaskKey("alex"))).toBe(true);
  writeFocusTask("alex", null, memory);
  expect(readFocusTask("alex", memory)).toBeNull();
  expect(memory.entries.has(focusTaskKey("alex"))).toBe(false);
});

test("a malformed stored task reads as nothing picked", () => {
  const malformed = [
    null,
    "",
    "{",
    "[]",
    "null",
    '{"id":""}',
    '{"id":"a"}',
    '{"title":"b"}',
    '{"id":1,"title":"b"}',
    '{"id":"a","title":2}',
  ];
  for (const raw of malformed) expect(parseFocusTask(raw), String(raw)).toBeNull();
  expect(parseFocusTask(serializeFocusTask(task))).toEqual(task);
});

test("a long title is kept within its bound", () => {
  const long = { id: "task-1", title: "x".repeat(MAX_TASK_TITLE + 100) };
  expect(parseFocusTask(serializeFocusTask(long))?.title).toHaveLength(MAX_TASK_TITLE);
});

test("a store that refuses keeps the round working", () => {
  const refusing = {
    getItem: () => {
      throw new Error("denied");
    },
    setItem: () => {
      throw new Error("denied");
    },
    removeItem: () => {
      throw new Error("denied");
    },
  };
  expect(readFocusTask("alex", refusing)).toBeNull();
  expect(() => writeFocusTask("alex", task, refusing)).not.toThrow();
  expect(() => writeFocusTask("alex", null, refusing)).not.toThrow();
  expect(readFocusTask("alex", null)).toBeNull();
  expect(() => writeFocusTask("alex", task, null)).not.toThrow();
});

test("the picker offers open tasks with a nameable id, in order", () => {
  const row = (id: string, status: TaskRow["status"], pending = false) =>
    ({ id, status, pending }) as TaskRow;
  const rows = [
    row("a", "open"),
    row("b", "done"),
    row("c", "active"),
    row("pending:1", "open", true),
    row("d", "blocked"),
  ];
  expect(offeredTasks(rows).map((entry) => entry.id)).toEqual(["a", "c", "d"]);
});
