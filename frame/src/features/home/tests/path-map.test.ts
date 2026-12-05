import { describe, expect, it } from "vitest";
import { fromSnapshot, loadMaps, type MapSearch, type Opened } from "$domain/home";
import type { MapDestination, MapNetwork } from "$shared/ipc/bindings";
import { snapshot } from "$shared/testing/home-wire";
import { glanced, mapSearchWire, TIDES } from "$shared/testing/map-wire";
import { mapKeys } from "../lib/map/keys";
import { mapLayout, type MapLaid } from "../lib/map/layout";
import { subsOf } from "../lib/map/subs";
import { MAP } from "../lib/map/size";

const domain = await loadMaps();
domain.start();

const map = (list: MapDestination[], shape: Parameters<typeof mapSearchWire>[0] = {}) =>
  fromSnapshot(snapshot([mapSearchWire({ list, ...shape })])).today.entries[0] as MapSearch;
const NONE = new Set<string>();
const BORN = { trunk: 0 };
const opened = (id: string, from: string | null, parent: string | null = null): Opened => ({
  id,
  title: `Page ${id}`,
  host: `${id}.example.com`,
  tab: null,
  from: from ? { kind: "destination", id: from, sub: null } : null,
  parent,
  icon: null,
  picture: null,
});
const tides = map(TIDES);
const walked: MapSearch = {
  ...tides,
  pages: [
    opened("a", "noaa"),
    opened("b", null, "a"),
    opened("c", null, "a"),
    opened("d", "britannica"),
  ],
};
const p = (id: string) => `p:${tides.id}/${id}`;
const box = (laid: MapLaid, stop: string) => laid.pieces.find((one) => one.stop === stop)!.box;

describe("the path taken from a search", () => {
  const laid = mapLayout(walked, BORN, NONE, { wide: false }, "path");

  it("folds the results into one handle under the search and draws only the pages opened", () => {
    expect(laid.pieces.every((piece) => piece.kind === "page")).toBe(true);
    expect(laid.pieces).toHaveLength(4);
    expect(laid.branches).toEqual([]);
    expect(laid.handle).toMatchObject({ count: TIDES.length, shown: false });
    expect(laid.handle!.box.y).toBeGreaterThan(laid.root.y + laid.root.height);
    expect(laid.handle!.box.x).toBe(laid.root.x);
  });

  it("grows tabs opened from a page to its right, like branches, the first on its row", () => {
    const [a, b, c, d] = ["a", "b", "c", "d"].map((id) => box(laid, p(id)));
    expect(a!.x).toBe(laid.root.width + MAP.pathGap.x);
    expect(a!.y + a!.height / 2).toBe(laid.trunk);
    expect(b!.x).toBe(a!.x + MAP.page.width + MAP.pathGap.x);
    expect(b!.y).toBe(a!.y);
    expect(c!.x).toBe(b!.x);
    expect(c!.y).toBeGreaterThan(b!.y + b!.height);
    expect(d!.x).toBe(a!.x);
    expect(d!.y).toBeGreaterThan(c!.y);
  });

  it("draws its lines square, turning only at right angles", () => {
    const all = laid.paths.map((one) => one.d).join(" ");
    expect(all).not.toMatch(/[CSAT]/u);
    expect(laid.paths.map((one) => one.id)).toEqual(["trunk", `from-${p("a")}`]);
  });

  it("walks the path by keys: across to a page's first tab, back to its opener, among siblings", () => {
    const keys = mapKeys(laid);
    expect(keys.get(laid.head)).toMatchObject({ right: p("a"), down: laid.handle!.stop });
    expect(keys.get(p("a"))).toMatchObject({ left: laid.head, right: p("b"), down: p("d") });
    expect(keys.get(p("b"))).toMatchObject({ left: p("a"), down: p("c") });
    expect(keys.get(p("c"))).toMatchObject({ left: p("a"), up: p("b") });
    expect(keys.get(laid.handle!.stop)).toMatchObject({ up: laid.head, right: p("a") });
  });

  it("keeps the results map, with the handle shown, when the person brings them back", () => {
    const back = mapLayout(walked, BORN, NONE, { wide: false }, "results");
    expect(back.pieces.some((piece) => piece.kind === "destination")).toBe(true);
    expect(back.pieces.some((piece) => piece.kind === "page")).toBe(false);
    expect(back.handle).toMatchObject({ shown: true });
  });

  it("counts its results handle in what it draws, so what stands clear of the map clears it", () => {
    for (const mode of ["path", "results"] as const) {
      const { content, handle } = mapLayout(walked, BORN, NONE, { wide: false }, mode);
      expect(handle!.box.x).toBeGreaterThanOrEqual(content.x);
      expect(handle!.box.y).toBeGreaterThanOrEqual(content.y);
      expect(handle!.box.x + handle!.box.width).toBeLessThanOrEqual(content.x + content.width);
      expect(handle!.box.y + handle!.box.height).toBeLessThanOrEqual(content.y + content.height);
    }
  });

  it("has no handle and no path when nothing was opened from the map", () => {
    const plain = mapLayout(tides, BORN, NONE, { wide: false }, "path");
    expect(plain.handle).toBeNull();
    expect(plain.pieces.some((piece) => piece.kind === "destination")).toBe(true);
    // The results page itself is the search, never a page on its path.
    const own = mapLayout(
      { ...tides, pages: [opened("r", null)] },
      BORN,
      NONE,
      { wide: false },
      "path",
    );
    expect(own.handle).toBeNull();
  });

  it("stops at a bounded number of pages", () => {
    const pages = Array.from({ length: 60 }, (_, n) => opened(`x${n}`, "noaa"));
    const long = mapLayout({ ...tides, pages }, BORN, NONE, { wide: false }, "path");
    expect(long.pieces.length).toBeLessThanOrEqual(24);
  });
});

describe("the named site on the map", () => {
  it("leaves out a section that only repeats the page's own title or site", () => {
    const list = TIDES.map((one) =>
      one.id === "noaa"
        ? {
            ...one,
            subpages: [
              { id: "s0", label: "NOAA" },
              { id: "s1", label: "Tides and water levels" },
              { id: "s2", label: "Tide predictions" },
            ],
          }
        : one,
    );
    const search = map(list);
    const lead = search.destinations.find((one) => one.id === "noaa")!;
    expect(subsOf(search, lead).map((one) => one.label)).toEqual(["Tide predictions"]);
  });

  it("admits the site's profiles from its own page, known networks once each", () => {
    const social = ["git_hub", "bogus", "git_hub", "you_tube"] as MapNetwork[];
    const search = map(TIDES, { glances: [glanced(3, "noaa", { social })] });
    expect(search.social).toEqual(["git_hub", "you_tube"]);
    expect(map(TIDES, { glances: [glanced(3, "khan", { social })] }).social).toEqual([]);
  });

  it("sets the profiles along the foot of the lead's card, reachable from it by keys", () => {
    const search: MapSearch = { ...tides, social: ["git_hub", "you_tube"] };
    const laid = mapLayout(search, BORN, NONE);
    const lead = laid.pieces.find((piece) => piece.kind === "destination" && piece.lead)!;
    expect(laid.social.map((one) => one.network)).toEqual(["git_hub", "you_tube"]);
    for (const one of laid.social) {
      expect(one.box.y + one.box.height).toBeLessThanOrEqual(lead.box.y + lead.box.height);
      expect(one.box.x).toBeGreaterThanOrEqual(lead.box.x);
    }
    const keys = mapKeys(laid);
    expect(keys.get(lead.stop)!.down).toBe(laid.social[0]!.stop);
    expect(keys.get(laid.social[0]!.stop)).toMatchObject({
      up: lead.stop,
      right: laid.social[1]!.stop,
    });
  });
});
