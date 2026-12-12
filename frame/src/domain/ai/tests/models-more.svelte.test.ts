import { expect, test, vi } from "vitest";
import { entry, models } from "$shared/testing/work-models";
import type { WorkModelEntry, WorkModelsFaultV1, WorkMoreModelsV1 } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  read: null as null | (() => Promise<unknown>),
  more: null as null | (() => Promise<unknown>),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workModels: () => host.read!() as never,
    workMoreModels: () => host.more!() as never,
  });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    workModelsChanged: {
      listen: () => Promise.resolve(() => {}),
    },
  },
}));

const { ModelsSession } = await import("../models.svelte");

const profile = "01J9ZQ3V6Q4M8Y2K7T5R1N0B3P";
const answer = { ...models({ keys: { anthropic: "valid" } }), profile };

const listing = (entries: WorkModelEntry[], fault: WorkModelsFaultV1 | null): WorkMoreModelsV1 => ({
  provider: "anthropic",
  entries,
  fault,
});

test("a retried listing clears the fault the failed one left", async () => {
  host.read = () => Promise.resolve(answer);
  const session = new ModelsSession(profile);
  await session.start();
  host.more = () => Promise.resolve(listing([], "unreachable"));
  await session.listMore(["anthropic"]);
  expect(session.fault).toEqual({ action: "more", fault: "unreachable" });
  host.more = () =>
    Promise.resolve(
      listing([entry("anthropic", "claude-sonnet-5-5", "Claude Sonnet 5.5", true)], null),
    );
  await session.listMore(["anthropic"]);
  expect(session.more.map((item) => item.id)).toEqual(["anthropic/claude-sonnet-5-5"]);
  expect(session.fault).toBeNull();
  session.fault = { action: "role", fault: "unreachable" };
  await session.listMore(["anthropic"]);
  expect(session.fault?.action).toBe("role");
  session.dispose();
});
