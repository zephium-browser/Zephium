import { expect, test, vi } from "vitest";
import { flushSync } from "svelte";
import type { SpaceView } from "$shared/ipc/bindings";

const native = vi.hoisted(() => ({
  spaces: [] as SpaceView[],
  active: null as SpaceView | null,
  create: vi.fn(() => new Promise<never>(() => {})),
  switchTo: vi.fn(),
}));

vi.mock("$domain/tabs", () => ({
  tabs: {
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

function space(id: string): SpaceView {
  return { id, name: id, icon: null, color: 0, theme: null, tabs: 0, previews: [] };
}

test("a later request does not drop the column release the first took", () => {
  native.active = space("home");
  native.spaces = [native.active];
  const release = vi.fn();
  let flow!: SpaceFlow;
  const stop = effectRoot(() => {
    flow = new SpaceFlow();
  });
  try {
    flushSync();
    requests.ask("new", release);
    flushSync();
    // The expanded column asks again, with no release of its own.
    requests.ask("new");
    flushSync();
    flow.dismiss();
    expect(release).toHaveBeenCalledOnce();
  } finally {
    requests.take();
    stop();
    native.active = null;
    native.spaces = [];
  }
});
