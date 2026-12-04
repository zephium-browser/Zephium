import { describe, expect, it } from "vitest";
import type { HomeDeskPageV1, HomeDeskV1, HomeSearchV1_Serialize } from "$shared/ipc/bindings";
import { pathOf, type DeskPathNode } from "$domain/desk-path";

const page = (id: string, extra: Partial<HomeDeskPageV1> = {}): HomeDeskPageV1 => ({
  id,
  parent: null,
  search: "s1",
  tab: null,
  closed: false,
  slot: 0,
  entry: "e",
  title: `Page ${id}`,
  host: `${id}.example.com`,
  picture: null,
  ...extra,
});
const desk = (pages: HomeDeskPageV1[]): HomeDeskV1 => ({
  id: "desk",
  pages,
  pictures_dropped: false,
  held: 0,
  unreadable: 0,
  assets: [],
});
const search = (id: string, text: string, at = 1): HomeSearchV1_Serialize => ({
  id,
  text,
  at_ms: at,
  kind: "other",
  engine: "duckduckgo",
  results_open: false,
  map: null,
  pages: [],
});
const shape = (nodes: readonly DeskPathNode[]): unknown =>
  nodes.map((node) => (node.children.length ? [node.id, shape(node.children)] : node.id));

describe("the path a desk shows", () => {
  it("grows each page under the one it was opened from, and the first pages under their search", () => {
    const tree = pathOf(
      desk([
        page("root", { entry: null, slot: null, tab: "t0" }),
        page("a", { tab: "t1" }),
        page("b", { parent: "a", entry: null, slot: null }),
        page("c", { parent: "a", entry: null, slot: null }),
        page("d", { parent: "b", entry: null, slot: null }),
        page("e"),
      ]),
      [search("s1", "nvidia rtx 5090")],
    );
    expect(shape(tree)).toEqual([
      ["search:s1", [["page:a", [["page:b", ["page:d"]], "page:c"]], "page:e"]],
    ]);
    expect(tree[0]).toMatchObject({
      kind: "search",
      title: "nvidia rtx 5090",
      engine: "duckduckgo",
    });
  });

  it("names a node by what the person sees and never by an address", () => {
    const [root] = pathOf(
      desk([page("a", { title: "GeForce RTX 5090", host: "www.nvidia.com" })]),
      [search("s1", "rtx 5090")],
    );
    const node = root!.children[0]!;
    expect(node).toMatchObject({ title: "GeForce RTX 5090", site: "www.nvidia.com", tab: null });
    expect(JSON.stringify(root)).not.toMatch(/https?:/u);
  });

  it("takes an open tab's live title and icon, and none for a closed page", () => {
    const tabs = new Map([
      ["t1", { id: "t1", title: "Live title", icon: { origin: "https://a", revision: "1" } }],
    ]) as never;
    const [root] = pathOf(
      desk([page("a", { tab: "t1" }), page("b", { tab: "t1", closed: true })]),
      [search("s1", "q")],
      tabs,
    );
    expect(root!.children.map((one) => [one.title, one.tab, one.icon?.revision ?? null])).toEqual([
      ["Live title", "t1", "1"],
      ["Page b", null, null],
    ]);
  });

  it("hangs a page whose opener is gone from its search, and one with no search on its own", () => {
    const tree = pathOf(
      desk([
        page("orphan", { parent: "gone", entry: null }),
        page("loose", { search: null, entry: null, slot: null }),
      ]),
      [search("s1", "q")],
    );
    expect(shape(tree)).toEqual([["search:s1", ["page:orphan"]], "page:loose"]);
  });

  it("orders searches as they were asked and draws an address as its page", () => {
    const tree = pathOf(
      desk([
        page("addr", { search: "s2", entry: null, slot: null, tab: "t9" }),
        page("next", { search: "s2", parent: "addr", entry: null }),
      ]),
      [search("s3", "later", 30), { ...search("s2", "github.com", 20), kind: "address" }],
    );
    expect(shape(tree)).toEqual([["page:addr", ["page:next"]], "search:s3"]);
  });

  it("refuses pages and searches whose ids could not key a row", () => {
    const tree = pathOf(desk([page("a b"), page("ok")]), [
      search("bad id", "x"),
      search("s1", "q"),
    ]);
    expect(shape(tree)).toEqual([["search:s1", ["page:ok"]]]);
  });

  it("draws nothing without a desk", () => {
    expect(pathOf(null, [search("s1", "q")])).toEqual([]);
  });
});
