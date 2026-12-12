import { afterEach, expect, test, vi } from "vitest";
import type { WorkMemoryResponseV1, WorkMemoryV1 } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  memories: null as
    null | ((profile: string, query: { query: string | null }) => Promise<WorkMemoryResponseV1>),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workMemories: (profile, query) => host.memories!(profile, query),
    workChangeMemory: (profile, query) => host.memories!(profile, query),
  });
});

const { WorkMemorySession } = await import("../memory.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const memory = (id: string, text: string): WorkMemoryV1 => ({
  id,
  text,
  kind: "fact",
  created_ms: "1",
});
const answer = (memories: WorkMemoryV1[]): WorkMemoryResponseV1 => ({
  version: 1,
  profile,
  memories,
  refused: null,
  error: null,
});

afterEach(() => {
  host.memories = null;
});

test("the newest memory search wins when an older one answers late", async () => {
  const answers: Array<(response: WorkMemoryResponseV1) => void> = [];
  host.memories = () => new Promise((done) => answers.push(done));
  const session = new WorkMemorySession(profile);
  const older = session.search("a");
  const newer = session.search("ab");
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  answers[1]!(answer([memory("new", "newer")]));
  await newer;
  answers[0]!(answer([memory("old", "older")]));
  await older;
  expect(session.memories.map((row) => row.text)).toEqual(["newer"]);
  session.dispose();
});

test("a read that started before a change cannot replace the change's answer", async () => {
  const answers: Array<(response: WorkMemoryResponseV1) => void> = [];
  host.memories = () => new Promise((done) => answers.push(done));
  const session = new WorkMemorySession(profile);
  const reading = session.refresh();
  const changed = session.change({ kind: "forget_all" });
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  answers[1]!(answer([memory("kept", "kept")]));
  expect(await changed).toBe(true);
  answers[0]!(answer([]));
  await reading;
  expect(session.memories.map((row) => row.id)).toEqual(["kept"]);
  session.dispose();
});

test("a late write cannot replace a different search", async () => {
  const answers: Array<(response: WorkMemoryResponseV1) => void> = [];
  host.memories = () => new Promise((done) => answers.push(done));
  const session = new WorkMemorySession(profile);
  const changed = session.change({ kind: "forget_all" });
  const reading = session.search("new");
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  answers[1]!(answer([memory("new", "new")]));
  await reading;
  answers[0]!(answer([memory("old", "old")]));
  expect(await changed).toBe(true);
  expect(session.memories[0]?.id).toBe("new");
  await vi.waitFor(() => expect(answers).toHaveLength(3));
  answers[2]!(answer([]));
  session.dispose();
});
