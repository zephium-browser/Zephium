import { describe, expect, it } from "vitest";
import type { SearchResult } from "$shared/ipc/bindings";
import type { HomeSuggestion } from "$domain/home";
import { withHome, type SurfaceRow } from "../lib/search-surface.svelte";

const native = (id: string, kind: string, section: SurfaceRow["section"]): SurfaceRow => ({
  id,
  title: id,
  section,
  result: { kind, title: id, detail: "", icon: null } as unknown as SearchResult,
  tool: null,
  icon: null,
});
const held = (id: string, home: HomeSuggestion): SurfaceRow => ({
  id,
  title: id,
  section: "desk_searches",
  result: null,
  tool: null,
  icon: null,
  home,
});

describe("where Home's rows stand in the field", () => {
  const rows = [
    native("search", "search", "search"),
    native("tab", "tab", "tabs"),
    native("history", "history", "history"),
    native("bookmark", "bookmark", "history"),
  ];
  const earlier = held("earlier", { kind: "search", search: "q-1", text: "stripe" });
  const older = held("older", { kind: "search", search: "q-2", text: "stripe fees" });
  const row = held("row", {
    kind: "row",
    search: "q-1",
    entry: "pricing",
    label: "Pricing",
    place: "Stripe",
  });

  it("stands in the earlier searches' place, after open pages and before history, two at most", () => {
    expect(withHome(rows, [row, earlier, older]).map((one) => one.id)).toEqual([
      "search",
      "tab",
      "row",
      "earlier",
      "history",
      "bookmark",
    ]);
  });

  it("gives way once native offers earlier desk searches itself", () => {
    const desk = [...rows, native("desk-search", "desk_search", "desk_searches")];
    expect(withHome(desk, [earlier]).map((one) => one.id)).toEqual(desk.map((one) => one.id));
  });

  it("leaves native's order alone when Home has nothing", () => {
    expect(withHome(rows, []).map((one) => one.id)).toEqual(rows.map((one) => one.id));
  });
});
