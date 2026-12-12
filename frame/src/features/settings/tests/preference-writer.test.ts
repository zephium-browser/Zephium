import { afterEach, expect, test, vi } from "vitest";

const store = vi.hoisted(() => ({
  values: new Map<string, string>(),
  failed: false,
  set: vi.fn<(key: string, value: string) => Promise<void>>(),
}));

vi.mock("$domain/preferences", () => ({
  preferences: {
    value: (key: string) => store.values.get(key) ?? "",
    saving: () => false,
    saveFailed: () => store.failed,
    set: store.set,
  },
}));

import { writer } from "../lib/preference-writer";

afterEach(() => {
  store.values.clear();
  store.failed = false;
  store.set.mockReset();
});

test("newer values that land are not counted as retries", async () => {
  const pending: Array<() => void> = [];
  store.set.mockImplementation((key, value) => {
    store.values.set(key, value);
    return new Promise<void>((resolve) => pending.push(resolve));
  });
  const settled = vi.fn();
  const write = writer(["ui.theme"], settled);

  write.want({ "ui.theme": "one" });
  await vi.waitFor(() => expect(store.set).toHaveBeenCalledTimes(1));
  for (const [index, value] of ["two", "three", "four"].entries()) {
    write.want({ "ui.theme": value });
    pending.shift()!();
    await vi.waitFor(() => expect(store.set).toHaveBeenCalledTimes(index + 2));
  }
  pending.shift()!();
  await vi.waitFor(() => expect(settled).toHaveBeenCalled());

  expect(store.values.get("ui.theme")).toBe("four");
  expect(settled).toHaveBeenLastCalledWith(true);
});

test("a value the store never keeps still stops after a few tries", async () => {
  store.set.mockResolvedValue(undefined);
  const settled = vi.fn();
  const write = writer(["ui.theme"], settled);

  write.want({ "ui.theme": "stuck" });
  await vi.waitFor(() => expect(settled).toHaveBeenCalled());

  expect(settled).toHaveBeenLastCalledWith(false);
  expect(store.set).toHaveBeenCalledTimes(4);
});
