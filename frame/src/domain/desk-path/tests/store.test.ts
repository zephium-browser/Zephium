import { describe, expect, it, vi } from "vitest";
import { deskPath } from "$domain/desk-path";
import type { HomeDeskV1, HomeSearchV1_Serialize } from "$shared/ipc/bindings";

const source = vi.hoisted(() => ({
  desk: null as HomeDeskV1 | null,
  searches: [] as HomeSearchV1_Serialize[],
  held: 0,
}));

vi.mock("$domain/home", async (original) => ({
  ...(await original<typeof import("$domain/home")>()),
  home: {
    pathSource: () => ({ desk: source.desk, searches: source.searches, tabs: new Map() }),
    retain: () => {
      source.held += 1;
      return () => (source.held -= 1);
    },
    deskId: () => source.desk?.id ?? null,
  },
}));

describe("the desk path store", () => {
  it("holds the home feed while retained and projects its desk", () => {
    source.desk = {
      id: "desk-1",
      pages: [
        {
          id: "p1",
          parent: null,
          search: "s1",
          tab: null,
          closed: true,
          slot: 0,
          entry: "e",
          title: "Svelte docs",
          host: "svelte.dev",
          picture: null,
        },
      ],
      pictures_dropped: false,
      held: 0,
      unreadable: 0,
      assets: [],
    };
    source.searches = [
      {
        id: "s1",
        text: "svelte runes",
        at_ms: 1,
        kind: "other",
        engine: "duckduckgo",
        results_open: false,
        map: null,
        pages: [],
      },
    ];
    const release = deskPath.retain();
    expect(source.held).toBe(1);
    expect(deskPath.desk()).toBe("desk-1");
    const [root] = deskPath.tree();
    expect(root?.id).toBe("search:s1");
    expect(root?.children.map((one) => one.title)).toEqual(["Svelte docs"]);
    release();
    expect(source.held).toBe(0);
  });
});
