import { beforeEach, expect, test, vi } from "vitest";

vi.mock("$shared/lib/motion", () => ({ reducedMotion: vi.fn(() => false) }));

beforeEach(() => {
  vi.resetModules();
  vi.stubGlobal("document", {});
});

async function fresh() {
  return (await import("../lib/space-theme")).applySpaceTheme;
}

test("moving between spaces that dress the window alike applies nothing", async () => {
  const applySpaceTheme = await fresh();
  const apply = vi.fn();
  applySpaceTheme("a", "k", apply);
  applySpaceTheme("b", "k", apply);
  applySpaceTheme("a", "k", apply);
  expect(apply).toHaveBeenCalledOnce();
});

test("a change in the same space applies at once, and a different theme crossfades", async () => {
  const applySpaceTheme = await fresh();
  const apply = vi.fn();
  applySpaceTheme("a", "k", apply);
  applySpaceTheme("a", "k2", apply);
  expect(apply).toHaveBeenCalledTimes(2);
  const transition = vi.fn((run: () => void) => {
    run();
    return { ready: Promise.resolve() };
  });
  vi.stubGlobal("document", { startViewTransition: transition });
  applySpaceTheme("b", "k3", apply);
  expect(transition).toHaveBeenCalledOnce();
  expect(apply).toHaveBeenCalledTimes(3);
});

function deferTransition() {
  let update!: () => void;
  vi.stubGlobal("document", {
    startViewTransition: (run: () => void) => {
      update = run;
      return { ready: Promise.resolve() };
    },
  });
  return () => update();
}

test("a space with the same theme keeps the pending update", async () => {
  const applySpaceTheme = await fresh();
  const paint = vi.fn();
  const update = deferTransition();
  applySpaceTheme("a", "light", () => paint("light"));
  applySpaceTheme("b", "dark", () => paint("dark"));
  applySpaceTheme("c", "dark", () => paint("duplicate"));
  update();
  expect(paint.mock.calls).toEqual([["light"], ["dark"]]);
});

test("a window that cannot start the transition still gets the new theme", async () => {
  const applySpaceTheme = await fresh();
  vi.stubGlobal("document", {
    startViewTransition: () => {
      throw new Error("Transition unavailable");
    },
  });
  const paint = vi.fn();
  applySpaceTheme("a", "light", () => paint("light"));
  applySpaceTheme("b", "dark", () => paint("dark"));
  expect(paint.mock.calls).toEqual([["light"], ["dark"]]);
});

test("a later move with reduced motion takes precedence over a delayed transition", async () => {
  const applySpaceTheme = await fresh();
  const { reducedMotion } = await import("$shared/lib/motion");
  const paint = vi.fn();
  const update = deferTransition();
  applySpaceTheme("a", "light", () => paint("light"));
  applySpaceTheme("b", "dark", () => paint("dark"));
  vi.mocked(reducedMotion).mockReturnValueOnce(true);
  applySpaceTheme("c", "custom", () => paint("custom"));
  expect(paint).toHaveBeenLastCalledWith("custom");
  update();
  expect(paint.mock.calls).toEqual([["light"], ["custom"]]);
});
