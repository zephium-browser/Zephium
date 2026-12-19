import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { Settlement } from "$domain/operations";
import { spaceFixture } from "$shared/testing/fixtures";
import { flushSync } from "svelte";
import type { SpaceView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  spaces: [] as SpaceView[],
  profile: "p" as string | null,
  active: null as SpaceView | null,
  create: vi.fn<() => Promise<Settlement>>(() => new Promise<never>(() => {})),
  switchTo: vi.fn(),
}));

vi.mock("$domain/tabs", () => ({
  tabs: {
    profile: () => (native.profile === null ? null : { id: native.profile }),
    spaces: () => native.spaces,
    activeSpace: () => native.active,
    createSpace: native.create,
    switchSpace: native.switchTo,
  },
}));
vi.mock("$domain/surface", () => ({ surface: { currentPage: () => null, close: vi.fn() } }));
vi.mock("$session/sidebar-mode.svelte", () => ({ expandBriefly: () => () => {} }));
vi.mock("$session/tools.svelte", () => ({ close: vi.fn() }));
vi.mock("../lib/space-look", () => ({ FRESH_LOOK: { icon: null, color: 0, theme: null } }));

import { SpaceFlow } from "../lib/space-flow.svelte";
import * as requests from "../lib/space-requests.svelte";
import { effectRoot } from "./effect-root.svelte";

let flow: SpaceFlow;
let stop: () => void;

beforeEach(() => {
  native.active = spaceFixture("home", "Home");
  native.spaces = [native.active];
  stop = effectRoot(() => {
    flow = new SpaceFlow();
  });
  flushSync();
});

afterEach(() => {
  requests.take();
  stop();
  native.active = null;
  native.profile = "p";
  native.spaces = [];
  native.create.mockReset();
  vi.useRealTimers();
});

test("a later request does not drop the column release the first took", () => {
  const release = vi.fn();
  requests.ask("new", release);
  flushSync();
  // The expanded column asks again, with no release of its own.
  requests.ask("new");
  flushSync();
  flow.dismiss();
  expect(native.create).toHaveBeenCalledOnce();
  expect(release).toHaveBeenCalledOnce();
});

test("a replacement command keeps the column until the picker takes the request", () => {
  const release = vi.fn();
  requests.ask("new", release);
  requests.ask("edit");
  expect(release).not.toHaveBeenCalled();
  flushSync();
  expect(native.create).not.toHaveBeenCalled();
  expect(flow.editing?.id).toBe("home");
  flow.dismiss();
  expect(release).toHaveBeenCalledOnce();
});

test("a menu request cannot create a space in the profile that just took over", () => {
  const release = vi.fn();
  requests.ask("new", release);
  native.profile = "other";
  flushSync();
  expect(native.create).not.toHaveBeenCalled();
  expect(flow.open).toBe(false);
  expect(requests.pending()).toBeNull();
  expect(release).toHaveBeenCalledOnce();
});

test("without an active profile the column is released without queuing a write", () => {
  const release = vi.fn();
  native.profile = null;
  requests.ask("new", release);
  flushSync();
  expect(native.create).not.toHaveBeenCalled();
  expect(flow.open).toBe(false);
  expect(requests.pending()).toBeNull();
  expect(release).toHaveBeenCalledOnce();
});

test("creation without a matching list releases New Space without another write", async () => {
  vi.useFakeTimers();
  native.create.mockResolvedValueOnce({ outcome: "applied", disposition: null });
  await flow.make();
  flushSync();
  expect(flow.making).not.toBeNull();
  await vi.advanceTimersByTimeAsync(5000);
  expect(flow.making).toBeNull();
  expect(flow.makeFailed).toBe(true);
  expect(native.create).toHaveBeenCalledOnce();

  native.create.mockResolvedValueOnce({ outcome: "deferred", disposition: null });
  await flow.make();
  flushSync();
  expect(flow.makeFailed).toBe(false);
  flow.dismiss();
  flushSync();
  expect(vi.getTimerCount()).toBe(0);
});

test("a broken admission reply releases New Space", async () => {
  native.create.mockRejectedValueOnce(new Error("missing admission"));
  await flow.make();
  expect(flow.making).toBeNull();
  expect(flow.makeFailed).toBe(true);
});

test("a no-op never waits for a new row", async () => {
  native.create.mockResolvedValueOnce({ outcome: "no_op", disposition: null });
  await flow.make();
  expect(flow.making).toBeNull();
  expect(flow.makeFailed).toBe(true);
});
