import { expect, test, vi } from "vitest";
import { entry, models } from "$shared/testing/work-models";
import type { WorkMoreModelsV1, WorkModelsV1 } from "$shared/ipc/bindings";

const host = vi.hoisted(() => ({
  read: null as null | (() => Promise<unknown>),
  setEndpoint: null as null | ((base: string | null) => Promise<unknown>),
  more: null as null | ((provider: string) => Promise<unknown>),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    workModels: () => host.read!() as never,
    workSetModelEndpoint: (_profile: string, base: string | null) =>
      host.setEndpoint!(base) as never,
    workMoreModels: (_profile: string, provider: string) => host.more!(provider) as never,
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
const base = "http://localhost:11434/v1";

const answer = (address: string | null): WorkModelsV1 => ({
  ...models({ base: address ?? undefined }),
  profile,
});

test("a server address lists its models again after it is cleared and set again", async () => {
  let current = answer(base);
  let listings = 0;
  host.read = () => Promise.resolve(current);
  host.setEndpoint = (address) => {
    current = answer(address);
    return Promise.resolve(current);
  };
  host.more = () => {
    listings += 1;
    return Promise.resolve({
      provider: "compatible",
      entries: [entry("compatible", "qwen4:32b", "qwen4:32b", false)],
      fault: null,
    } satisfies WorkMoreModelsV1);
  };

  const session = new ModelsSession(profile);
  await session.start();
  await session.listEndpoint();
  expect(session.endpoint.map((item) => item.id)).toEqual(["compatible/qwen4:32b"]);
  expect(listings).toBe(1);

  await session.listMore(["compatible"]);
  expect(session.more).toHaveLength(1);
  await session.setEndpoint(null);
  expect(session.more).toEqual([]);
  await session.setEndpoint(base);
  await session.listEndpoint();
  expect(session.endpoint.map((item) => item.id)).toEqual(["compatible/qwen4:32b"]);
  expect(listings).toBe(3);
  session.dispose();
});
