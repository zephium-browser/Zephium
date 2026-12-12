import { expect, test, vi } from "vitest";
import type { ProfilesView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({ get: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ profilesGet: native.get });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    profilesChanged: { listen: () => Promise.resolve(() => {}) },
  },
}));

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

const entry = (id: string) => ({
  id,
  name: id,
  kind: "named" as const,
  avatar: { style: "initials" as const, color: 1, symbol: 0, revision: 0 },
});

test("a read issued earlier cannot undo a newer one that settled first", async () => {
  vi.resetModules();
  const { current, release, retain } = await import("../profiles.svelte");
  // Two surfaces retain in the same tick. The second reads at once, while the
  // first reads only after its listener is in place, so the first's snapshot
  // is the newer one; deliver their replies in the opposite order.
  const firstIssued = deferred<{ status: "ok"; data: ProfilesView }>();
  const secondIssued = deferred<{ status: "ok"; data: ProfilesView }>();
  native.get.mockReturnValueOnce(firstIssued.promise).mockReturnValueOnce(secondIssued.promise);

  const first = retain();
  const second = retain();
  await vi.waitFor(() => expect(native.get).toHaveBeenCalledTimes(2));

  // The newer snapshot settles first and shows the switched-to profile.
  secondIssued.resolve({
    status: "ok",
    data: { current: "p2", private: false, profiles: [entry("p1"), entry("p2")] },
  });
  await first;
  expect(current()?.id).toBe("p2");

  // The older read settles last with the state it saw before the switch.
  firstIssued.resolve({
    status: "ok",
    data: { current: "p1", private: false, profiles: [entry("p1")] },
  });
  await second;
  expect(current()?.id).toBe("p2");
  release();
  release();
});

test("a failed newer read leaves a usable older snapshot available", async () => {
  vi.resetModules();
  const { current, release, retain } = await import("../profiles.svelte");
  native.get.mockClear();
  const older = deferred<{ status: "ok"; data: ProfilesView }>();
  native.get.mockReturnValueOnce(older.promise).mockResolvedValueOnce(null);
  const first = retain();
  const second = retain();
  await first;
  older.resolve({ status: "ok", data: { current: "p1", private: false, profiles: [entry("p1")] } });
  await second;
  expect(current()?.id).toBe("p1");
  release();
  release();
});
