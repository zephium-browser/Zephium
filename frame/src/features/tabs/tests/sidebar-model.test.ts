import { describe, expect, it } from "vitest";
import type { SidebarNodeView, SplitGroupView, TabView } from "$shared/ipc/bindings";
import {
  groupByDesk,
  homeDisplayUnits,
  homeRailTabs,
  sidebarDisplayUnits,
  sidebarTree,
} from "../lib/sidebar-model";
import { deskTree } from "../lib/desk-tree";

function tab(id: string): TabView {
  return {
    id,
    projection_revision: id.padStart(32, "0"),
    title: `Tab ${id}`,
    url: `https://${id}.example/`,
    loading: false,
    can_go_back: false,
    can_go_forward: false,
    icon: null,
  };
}

function tabNode(
  id: string,
  section: SidebarNodeView["section"] = "today",
  parent_id: string | null = null,
): SidebarNodeView {
  return { id, parent_id, section, kind: { type: "tab", tab_id: id } };
}

describe("authoritative sidebar model", () => {
  it("preserves native section, pre-order, and folder depth", () => {
    const nodes: SidebarNodeView[] = [
      { id: "f", parent_id: null, section: "pinned", kind: { type: "folder", name: "Work" } },
      tabNode("a", "pinned", "f"),
      tabNode("b"),
    ];
    const tree = sidebarTree(nodes, [tab("a"), tab("b")]);

    expect(tree.pinned.map((entry) => [entry.kind, entry.depth])).toEqual([
      ["folder", 0],
      ["tab", 1],
    ]);
    expect(tree.today.map((entry) => entry.key)).toEqual(["tab:b"]);
  });

  it("rejects malformed links while retaining one fallback row per authoritative tab", () => {
    const nodes: SidebarNodeView[] = [
      tabNode("a", "pinned", "missing"),
      tabNode("a"),
      tabNode("a"),
    ];
    const tree = sidebarTree(nodes, [tab("a"), tab("b")]);
    const ids = Object.values(tree)
      .flat()
      .filter((entry) => entry.kind === "tab")
      .map((entry) => (entry.kind === "tab" ? entry.tab.id : ""));

    expect(ids.sort()).toEqual(["a", "b"]);
  });

  it("groups a valid same-section split once in native member order", () => {
    const tree = sidebarTree(
      [tabNode("a"), tabNode("b"), tabNode("c")],
      [tab("a"), tab("b"), tab("c")],
    );
    const split: SplitGroupView = { members: ["b", "a"] };
    const units = sidebarDisplayUnits("today", tree.today, split);

    expect(units.map((unit) => unit.kind)).toEqual(["split", "tab"]);
    const group = units[0];
    expect(group?.kind === "split" ? group.tabs.map((entry) => entry.tab.id) : []).toEqual([
      "b",
      "a",
    ]);
  });

  it("fails a cross-section or unknown split back to independent rows", () => {
    const tree = sidebarTree([tabNode("a", "pinned"), tabNode("b")], [tab("a"), tab("b")]);
    expect(
      sidebarDisplayUnits("today", tree.today, { members: ["a", "b"] }).map((unit) => unit.kind),
    ).toEqual(["tab"]);
  });
});

describe("the left side while Home is on", () => {
  const found = (id: string, search: string, results = false): TabView => ({
    ...tab(id),
    search: { id: search, text: `words ${search}`, results },
  });
  const all = [
    { ...tab("home"), url: null, home: true },
    tab("plain"),
    found("a1", "q-a"),
    found("b1", "q-b"),
    found("ar", "q-a", true),
    found("a2", "q-a"),
    tab("later"),
  ];
  const units = (active: string | null) => {
    const tree = sidebarTree(
      all.map((one) => tabNode(one.id)),
      all,
    );
    return homeDisplayUnits(sidebarDisplayUnits("today", tree.today, null), active);
  };
  const keys = (list: ReturnType<typeof units>) => list.map((unit) => unit.key);

  it("leaves Home out and gathers a search's pages under one head where its first page stood", () => {
    expect(keys(units("plain"))).toEqual([
      "tab:plain",
      "search:q-a",
      "tab:a1",
      "tab:a2",
      "tab:b1",
      "tab:later",
    ]);
    expect(units("plain")[1]).toMatchObject({ kind: "search", text: "words q-a", depth: 0 });
    // The outline is a tree: a search's pages hang one step under it, plain pages stay level.
    expect(units("plain").map((unit) => [unit.key, unit.depth])).toEqual([
      ["tab:plain", 0],
      ["search:q-a", 0],
      ["tab:a1", 1],
      ["tab:a2", 1],
      ["tab:b1", 0],
      ["tab:later", 0],
    ]);
  });

  it("lists a results page only while it is in front", () => {
    expect(keys(units("ar"))).toEqual([
      "tab:plain",
      "search:q-a",
      "tab:a1",
      "tab:ar",
      "tab:a2",
      "tab:b1",
      "tab:later",
    ]);
  });

  it("uses a plain row for one page and adds a head when a second page is visible", () => {
    const pages = [found("a1", "q-a"), found("ar", "q-a", true)];
    const tree = sidebarTree(
      pages.map(({ id }) => tabNode(id)),
      pages,
    );
    const rows = sidebarDisplayUnits("today", tree.today, null);
    const shown = (active: string) =>
      homeDisplayUnits(rows, active).map(({ key, depth }) => [key, depth]);
    expect(shown("a1")).toEqual([["tab:a1", 0]]);
    expect(shown("ar")).toEqual([
      ["search:q-a", 0],
      ["tab:a1", 1],
      ["tab:ar", 1],
    ]);
  });

  it("hangs the one page opened from a desk's map under its search, the loose page beside it", () => {
    const pages = [found("a1", "q-a"), found("ar", "q-a", true), tab("plain")];
    const tree = sidebarTree(
      pages.map(({ id }) => tabNode(id)),
      pages,
    );
    const rows = sidebarDisplayUnits("today", tree.today, null);
    const { units, branches } = deskTree(rows, "a1");
    expect(units.map(({ key, depth }) => [key, depth])).toEqual([
      ["search:q-a", 0],
      ["tab:a1", 1],
      ["tab:plain", 0],
    ]);
    expect(branches.get("tab:a1")).toMatchObject({ last: true });
  });

  it("draws a search asked again as its latest asking, and a page open twice as one row", () => {
    const asked = (id: string, search: string, text: string, url: string, engine = "duckduckgo") =>
      ({
        ...tab(id),
        url,
        search: { id: search, text, results: false, engine },
      }) as TabView;
    const RTX = "https://www.nvidia.com/rtx-5090/";
    const pages = [
      asked("r1", "q-rtx-1", "nvidia rtx 5090", RTX),
      asked("z1", "q-zep", "zephium", "https://zephium.com/about"),
      asked("z2", "q-zep", "zephium", "https://zephium.com/about"),
      asked("r2", "q-rtx-2", "  NVIDIA  rtx 5090 ", RTX),
      asked("g1", "q-rtx-3", "nvidia rtx 5090", "https://www.google.com/rtx", "google"),
      asked("z3", "q-zep", "zephium", "https://zephium.com/about"),
      { ...asked("n1", "q-new", "new tab", "https://a.example/"), url: null },
      { ...asked("n2", "q-new", "new tab", "https://a.example/"), url: null },
    ];
    const tree = sidebarTree(
      pages.map(({ id }) => tabNode(id)),
      pages,
    );
    const rows = sidebarDisplayUnits("today", tree.today, null);
    const keys = (active: string | null) =>
      deskTree(rows, active).units.map(({ key, depth }) => [key, depth]);
    // The same words of the same engine are one search, named by its latest asking where
    // it stands; one address is one row, the newest. Another engine's search stays apart.
    expect(keys(null)).toEqual([
      ["search:q-zep", 0],
      ["tab:z3", 1],
      ["search:q-rtx-2", 0],
      ["tab:r2", 1],
      ["search:q-rtx-3", 0],
      ["tab:g1", 1],
      ["search:q-new", 0],
      ["tab:n1", 1],
      ["tab:n2", 1],
    ]);
    // The page in front is the row kept, wherever it stands.
    expect(keys("z1")).toContainEqual(["tab:z1", 1]);
    expect(keys("z1")).not.toContainEqual(["tab:z3", 1]);
    expect(keys("r1")).toContainEqual(["tab:r1", 1]);
    // Outside a desk's tree every record keeps its row.
    expect(homeDisplayUnits(rows, null).filter((unit) => unit.kind === "tab")).toHaveLength(8);
  });

  it("keeps a page inside a folder where it is, ungathered", () => {
    const nodes: SidebarNodeView[] = [
      { id: "f", parent_id: null, section: "today", kind: { type: "folder", name: "Kept" } },
      tabNode("a1", "today", "f"),
      tabNode("a2"),
    ];
    const tree = sidebarTree(
      nodes,
      all.filter((one) => one.id === "a1" || one.id === "a2"),
    );
    const shown = homeDisplayUnits(sidebarDisplayUnits("today", tree.today, null), null);
    expect(shown.map((unit) => unit.key)).toContain("tab:a1");
    expect(shown.map(({ key, depth }) => [key, depth])).toEqual([
      ["folder:f", 0],
      ["tab:a1", 1],
      ["tab:a2", 0],
    ]);
  });

  it("puts Home first in the rail and the groups' pages together", () => {
    expect(homeRailTabs(all, null).map((one) => one.id)).toEqual([
      "home",
      "plain",
      "a1",
      "a2",
      "b1",
      "later",
    ]);
    expect(homeRailTabs(all, "ar").map((one) => one.id)).toContain("ar");
  });
});

describe("pages grouped by desk", () => {
  const on = (id: string, desk: string | null, extra: Partial<TabView> = {}): TabView => ({
    ...tab(id),
    desk_id: desk,
    ...extra,
  });
  const pages = [
    on("home", null, { url: null, home: true }),
    on("a1", "desk-a"),
    on("loose1", null),
    on("b1", "desk-b"),
    on("a2", "desk-a"),
    on("ghost", "desk-gone"),
    on("pa", "desk-a"),
    on("pl", null),
  ];
  const nodes = pages.map((one) => tabNode(one.id, one.id.startsWith("p") ? "pinned" : "today"));
  const grouped = (current: string | null, desks = ["desk-a", "desk-b"]) =>
    groupByDesk(sidebarTree(nodes, pages), desks, current, null);
  const ids = (list: { entries: { key: string }[] }[]) =>
    list.map((group) => group.entries.map((entry) => entry.key));

  it("puts each tab in exactly one group, Home in none", () => {
    const { pinned, groups } = grouped("desk-a");
    const all = [...pinned, ...groups.flatMap((group) => group.entries)].map((entry) => entry.key);
    expect(all.sort()).toEqual(
      ["a1", "a2", "b1", "ghost", "loose1", "pa", "pl"].map((id) => `tab:${id}`).sort(),
    );
    expect(new Set(all).size).toBe(all.length);
  });

  it("leads with the current desk, then the others in order, loose pages last", () => {
    expect(grouped("desk-b").groups.map((group) => group.key)).toEqual([
      "desk:desk-b",
      "desk:desk-a",
      "loose",
    ]);
    expect(grouped(null).groups.map((group) => group.desk)).toEqual(["desk-a", "desk-b", null]);
  });

  it("puts a desk's pinned pages first and keeps loose pinned pages in their own list", () => {
    const { pinned, groups } = grouped("desk-a");
    expect(ids(groups)[0]).toEqual(["tab:pa", "tab:a1", "tab:a2"]);
    expect(pinned.map((entry) => entry.key)).toEqual(["tab:pl"]);
    expect(groups[0]!.count).toBe(3);
  });

  it("drops a page of a desk it does not know among the loose pages", () => {
    expect(ids(grouped("desk-a").groups).at(-1)).toEqual(["tab:loose1", "tab:ghost"]);
    expect(grouped("desk-a", []).groups.map((group) => group.key)).toEqual(["loose"]);
  });

  it("keeps every entry object as it was when the groups change", () => {
    const tree = sidebarTree(nodes, pages);
    const before = groupByDesk(tree, ["desk-a", "desk-b"], "desk-a").groups;
    const after = groupByDesk(tree, ["desk-a", "desk-b"], "desk-b").groups;
    const find = (list: typeof before, key: string) =>
      list.flatMap((group) => group.entries).find((entry) => entry.key === key);
    for (const key of ["tab:a1", "tab:b1", "tab:loose1"])
      expect(find(after, key)).toBe(find(before, key));
    expect(find(before, "tab:a1")).toBe(tree.today.find((entry) => entry.key === "tab:a1"));
  });

  it("keeps a folder's pages with the folder, loose", () => {
    const tree = sidebarTree(
      [
        { id: "f", parent_id: null, section: "today", kind: { type: "folder", name: "Kept" } },
        tabNode("a1", "today", "f"),
      ],
      [on("a1", "desk-a")],
    );
    const { groups } = groupByDesk(tree, ["desk-a"], "desk-a");
    expect(ids(groups)).toEqual([["folder:f", "tab:a1"]]);
  });

  it("gives a desk whose only page is a results page behind no group", () => {
    const results = on("r", "desk-b", { search: { id: "q", text: "q", results: true } });
    const tree = sidebarTree([tabNode("r")], [results]);
    expect(groupByDesk(tree, ["desk-b"], null, null).groups).toEqual([]);
    expect(groupByDesk(tree, ["desk-b"], null, "r").groups[0]?.count).toBe(1);
  });

  it("keeps a search's pages flush under its head inside a desk", () => {
    const found = [
      on("s1", "desk-a", { search: { id: "q", text: "q", results: false } }),
      on("s2", "desk-a", { search: { id: "q", text: "q", results: false } }),
    ];
    const tree = sidebarTree(
      found.map((one) => tabNode(one.id)),
      found,
    );
    const units = homeDisplayUnits(sidebarDisplayUnits("today", tree.today, null), null, false);
    expect(units.map(({ key, depth }) => [key, depth])).toEqual([
      ["search:q", 0],
      ["tab:s1", 0],
      ["tab:s2", 0],
    ]);
    expect(units[1]).toBe(tree.today[0]);
  });
});
