import { beforeEach, expect, it, vi } from "vitest";

const host = vi.hoisted(() => ({ listen: vi.fn() }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});
vi.mock("$shared/ipc/native-events", () => ({
  events: { mediaPlayerChanged: { listen: host.listen } },
}));

beforeEach(() => {
  vi.resetModules();
  host.listen.mockReset();
});

it("asks native again after a failed subscription instead of keeping its rejection", async () => {
  host.listen
    .mockRejectedValueOnce(new Error("native transport unavailable"))
    .mockResolvedValueOnce(() => {});
  const player = await import("../player.svelte");
  await expect(player.init()).rejects.toThrow("native transport unavailable");
  await expect(player.init()).resolves.toBeUndefined();
  expect(host.listen).toHaveBeenCalledTimes(2);
});

it("keeps one subscription across repeated init, and asks again after dispose", async () => {
  host.listen.mockResolvedValue(() => {});
  const player = await import("../player.svelte");
  await player.init();
  await player.init();
  expect(host.listen).toHaveBeenCalledTimes(1);
  player.dispose();
  await player.init();
  expect(host.listen).toHaveBeenCalledTimes(2);
});
