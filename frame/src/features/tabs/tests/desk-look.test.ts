import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { stableOrder } from "../lib/desk-order";

function storage(saved: string | null) {
  const kept = new Map<string, string>(saved === null ? [] : [["zephium.desk.looks", saved]]);
  return {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
    kept,
  };
}

async function fresh(saved: string | null) {
  const store = storage(saved);
  vi.stubGlobal("localStorage", store);
  vi.resetModules();
  return { ...(await import("../lib/desk-look.svelte")), store };
}

// The first load compiles the glyph's set of marks; every test after reloads the module alone.
beforeAll(() => import("../lib/desk-look.svelte"), 60_000);
afterEach(() => vi.unstubAllGlobals());

describe("a desk's look", () => {
  it("starts as the blank canvas in a hue of its own, the same each time", async () => {
    const { deskLook } = await fresh(null);
    const first = deskLook("p", "desk-a");
    expect(first.icon).toBeNull();
    expect(first.color).toBeGreaterThan(0);
    expect(deskLook("p", "desk-a")).toEqual(first);
  });

  it("keeps a chosen look per profile", async () => {
    const { chooseDeskLook, deskLook, store } = await fresh(null);
    chooseDeskLook("p", "desk-a", { icon: { kind: "symbol", index: 3 }, color: 2 });
    expect(deskLook("p", "desk-a")).toEqual({ icon: { kind: "symbol", index: 3 }, color: 2 });
    expect(deskLook("q", "desk-a").icon).toBeNull();
    expect(JSON.parse(store.kept.get("zephium.desk.looks")!)).toEqual({
      "p/desk-a": { i: 3, c: 2 },
    });
  });

  it("drops what storage holds that is not a look", async () => {
    const saved = JSON.stringify({
      "p/good": { i: 1, c: 4 },
      "p/symbol": { i: 999, c: 1 },
      "p/hue": { i: null, c: 40 },
      "p/text": "red",
      "p/float": { i: 1.5, c: 1 },
    });
    const { deskLook } = await fresh(saved);
    expect(deskLook("p", "good")).toEqual({ icon: { kind: "symbol", index: 1 }, color: 4 });
    for (const desk of ["symbol", "hue", "text", "float"])
      expect(deskLook("p", desk).icon).toBeNull();
    expect(deskLook("p", "hue").color).toBeLessThan(10);
  });

  it("survives storage that is not JSON, and a private window keeps nothing", async () => {
    const { chooseDeskLook, deskLook } = await fresh("{not json");
    expect(deskLook("p", "a").icon).toBeNull();
    chooseDeskLook(undefined, "a", { icon: { kind: "symbol", index: 0 }, color: 1 });
    expect(deskLook(undefined, "a").icon).toBeNull();
  });
});

describe("the order of desks", () => {
  it("keeps places, brings new desks in at the top and lets removed ones go", () => {
    expect(stableOrder([], ["a", "b"])).toEqual(["a", "b"]);
    expect(stableOrder(["a", "b"], ["b", "a"])).toEqual(["a", "b"]);
    expect(stableOrder(["a", "b"], ["c", "b", "a"])).toEqual(["c", "a", "b"]);
    expect(stableOrder(["a", "b", "c"], ["c", "a"])).toEqual(["a", "c"]);
    const same = ["a", "b"];
    expect(stableOrder(same, ["b", "a"])).toBe(same);
  });
});
