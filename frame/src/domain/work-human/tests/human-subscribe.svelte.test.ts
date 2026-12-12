import { expect, test, vi } from "vitest";
import { WorkHumanSession } from "../human.svelte";

const native = vi.hoisted(() => ({ read: vi.fn(), listen: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workHumanPages: native.read });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: { workHumanChanged: { listen: native.listen } },
}));

test("a work added while the change subscription is pending is read once it listens", async () => {
  native.read.mockResolvedValue({
    version: 1,
    profile: "profile",
    work: "work",
    accepted: false,
    pages: [],
    error: null,
  });
  let release!: (stop: () => void) => void;
  native.listen.mockImplementation(
    () =>
      new Promise<() => void>((resolve) => {
        release = resolve;
      }),
  );
  const session = new WorkHumanSession("profile");
  const starting = session.start();
  // The subscription is still being set up: a read now could miss the
  // invalidation that follows it and keep a stale page list.
  session.update(["work"]);
  await Promise.resolve();
  expect(native.read).not.toHaveBeenCalled();
  release(() => {});
  await starting;
  await vi.waitFor(() => expect(native.read).toHaveBeenCalledTimes(1));
  expect(native.read).toHaveBeenCalledWith("profile", "work");
  session.dispose();
});
