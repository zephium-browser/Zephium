import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Component } from "svelte";
import { loadView, loadedView } from "../components/run/slots";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

const view = (() => null) as unknown as Component<Record<string, unknown>>;

it("a view whose load fails is retried while its row stays mounted", async () => {
  let calls = 0;
  const loader = vi.fn(async () => {
    calls++;
    if (calls === 1) throw new Error("offline");
    return { default: view };
  });
  const request = loadView(loader);
  await vi.advanceTimersByTimeAsync(0);
  expect(loadedView(loader)).toBeNull();
  await vi.advanceTimersByTimeAsync(500);
  await request;
  expect(loadedView(loader)).toBe(view);
  expect(loader).toHaveBeenCalledTimes(2);
});

it("a load that keeps failing gives up after its retries and can be started again", async () => {
  const thrown: Error[] = [];
  const loader = vi.fn(async (): Promise<{ default: typeof view }> => {
    const error = new Error(`gone ${thrown.length}`);
    thrown.push(error);
    throw error;
  });
  const first = loadView(loader);
  expect(loadView(loader)).toBe(first);
  const reported = first.catch((error: unknown) => error);
  await vi.advanceTimersByTimeAsync(3000);
  expect(await reported).toBe(thrown[2]);
  expect(loader).toHaveBeenCalledTimes(3);
  expect(loadedView(loader)).toBeNull();

  const later = loadView(loader).catch((error: unknown) => error);
  await vi.advanceTimersByTimeAsync(3000);
  expect(await later).toBe(thrown[5]);
  expect(loader).toHaveBeenCalledTimes(6);
});
