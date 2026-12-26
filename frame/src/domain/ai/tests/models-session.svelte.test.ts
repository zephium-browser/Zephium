import { afterEach, expect, test, vi } from "vitest";
import { models } from "$shared/testing/work-models";

const host = vi.hoisted(() => ({
  read: null as null | (() => Promise<unknown>),
  choose: vi.fn(),
  changed: null as null | (() => void),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workModels: () => host.read!() as never, workChooseModel: host.choose });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    workModelsChanged: {
      listen: (listener: () => void) => {
        host.changed = listener;
        return Promise.resolve(() => {
          host.changed = null;
        });
      },
    },
  },
}));

const { ModelsSession } = await import("../models.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";

afterEach(() => {
  host.read = null;
  host.choose.mockReset();
});

const answer = () => ({ ...models({ keys: { anthropic: "valid" } }), profile });

test.each([
  ["wrong profile", { profile: "00000000000000000000000002" }],
  ["unknown version", { version: 2 }],
  ["unavailable", { fault: "unavailable" }],
] as const)("a model change needs a usable reply (%s)", async (_, invalid) => {
  const saved = answer();
  const id = "anthropic/claude-sonnet-5-5";
  const updated = { ...saved, chosen: { ...saved.chosen, lead: id } };
  host.read = async () => saved;
  host.choose.mockResolvedValueOnce({ ...updated, ...invalid }).mockResolvedValueOnce(updated);
  const session = new ModelsSession(profile);
  try {
    await session.start();
    expect(await session.choose("lead", id)).toBe(false);
    expect(session.models).toBe(saved);
    expect(session.fault).toEqual({ action: "choose:lead", fault: "unavailable" });
    expect(session.busy).toBeNull();
    expect(await session.choose("lead", id)).toBe(true);
    expect(session.models?.chosen.lead).toBe(id);
    expect(session.fault).toBeNull();
    expect(session.unavailable).toBe(false);
  } finally {
    session.dispose();
  }
});

test("changes that arrive during a read are answered by one more read, not one each", async () => {
  let reads = 0;
  const gates: Array<() => void> = [];
  host.read = () => {
    reads += 1;
    return new Promise((resolve) => gates.push(() => resolve(answer())));
  };
  const session = new ModelsSession(profile);
  const started = session.start();
  await vi.waitFor(() => expect(reads).toBe(1));
  for (let burst = 0; burst < 6; burst += 1) host.changed?.();
  expect(reads).toBe(1);
  gates.shift()!();
  await vi.waitFor(() => expect(reads).toBe(2));
  gates.shift()!();
  await started;
  await vi.waitFor(() => expect(session.models).not.toBeNull());
  expect(reads).toBe(2);
  session.dispose();
});

test("an identical answer keeps the same object, so nothing downstream runs again", async () => {
  let reads = 0;
  host.read = () => {
    reads += 1;
    return Promise.resolve(answer());
  };
  const session = new ModelsSession(profile);
  await session.start();
  const first = session.models;
  host.changed?.();
  await vi.waitFor(() => expect(reads).toBe(2));
  expect(session.models).toBe(first);
  session.dispose();
});

test("retrying the model list shares the current read and ignores a disposed profile", async () => {
  const saved = answer();
  let resolve!: (value: typeof saved) => void;
  const pending = new Promise<typeof saved>((done) => (resolve = done));
  const read = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce(pending);
  host.read = read;
  const session = new ModelsSession(profile);
  try {
    await session.start();
    expect(session.unavailable).toBe(true);
    const retry = session.retry();
    await session.retry();
    expect(session.reading).toBe(true);
    expect(read).toHaveBeenCalledTimes(2);
    session.dispose();
    resolve(saved);
    await retry;
    await session.retry();
    expect(read).toHaveBeenCalledTimes(2);
    expect(session.models).toBeNull();
    expect(session.reading).toBe(false);
  } finally {
    resolve(saved);
    session.dispose();
  }
});
