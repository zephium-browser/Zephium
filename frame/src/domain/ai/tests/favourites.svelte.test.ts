import { afterEach, beforeEach, expect, test, vi } from "vitest";

const store = vi.hoisted(() => ({
  stored: "",
  saving: false,
  failed: false,
  writes: [] as string[],
}));

vi.mock("$domain/preferences", () => ({
  preferences: {
    value: () => store.stored,
    saving: () => store.saving,
    saveFailed: () => store.failed,
    set: async (_key: string, next: string) => {
      if (store.saving) return;
      store.writes.push(next);
      store.stored = next;
    },
  },
}));

beforeEach(() => {
  vi.resetModules();
  vi.useFakeTimers();
  store.stored = "";
  store.saving = false;
  store.failed = false;
  store.writes = [];
});

afterEach(() => vi.useRealTimers());

test("a star made while another preference is saving is kept and written once it clears", async () => {
  const { favourites, toggleFavourite } = await import("../favourites.svelte");
  store.saving = true;
  toggleFavourite("anthropic/claude");
  // A native save can hold the store for seconds; the star must survive it.
  await vi.advanceTimersByTimeAsync(3000);
  expect(favourites()).toEqual(["anthropic/claude"]);
  expect(store.writes).toEqual([]);
  store.saving = false;
  await vi.advanceTimersByTimeAsync(100);
  expect(store.writes).toEqual(["anthropic/claude"]);
  expect(favourites()).toEqual(["anthropic/claude"]);
});
