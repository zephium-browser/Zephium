import { describe, expect, it } from "vitest";
import {
  sameSearch,
  resultIdentity,
  resultHost,
  completionTarget,
  resultSection,
  groupRows,
  resultDetail,
  matchRange,
  completionSuffix,
  arrange,
  rowAction,
  placeOf,
} from "../lib/search-model";
import { deskSearchOf } from "../lib/kinds";
import type { SearchContext, SearchResult } from "$shared/ipc/bindings";

const context = (session_id = "one", request_id = "one"): SearchContext => ({
  window_id: "window",
  session_id,
  request_id,
  profile_id: "p",
  space_id: "s",
});
const tab = (id: string, title = id): SearchResult => ({
  kind: "tab",
  title,
  detail: "example.com",
  icon: null,
  action: { type: "ActivateTab", id },
});

describe("search identity", () => {
  it("does not admit an ABA query from another session or profile", () => {
    expect(sameSearch(context(), context())).toBe(true);
    expect(sameSearch(context(), context("two"))).toBe(false);
    expect(sameSearch(context(), { ...context(), profile_id: "other" })).toBe(false);
    expect(sameSearch(context(), context("one", "two"))).toBe(false);
  });
  it("identifies a row by its action, so a retitled tab keeps its identity", () => {
    expect(resultIdentity(tab("a"))).toBe(resultIdentity(tab("a", "Changed title")));
    expect(resultIdentity(tab("a"))).not.toBe(resultIdentity(tab("b")));
  });
});

describe("result presentation", () => {
  it("groups adjacent runs without reordering what native sent", () => {
    const rows = [
      { section: resultSection({ ...tab("x"), kind: "search" }) },
      { section: resultSection({ ...tab("x"), kind: "suggestion" }) },
      { section: resultSection(tab("a")) },
      { section: resultSection({ ...tab("x"), kind: "history" }) },
      { section: resultSection({ ...tab("x"), kind: "note" }) },
    ];
    expect(groupRows(rows).map((group) => group.section)).toEqual([
      "search",
      "tabs",
      "history",
      "notes",
    ]);
    // A bookmark leads the visited pages it ties with, in the same section.
    expect(resultSection({ ...tab("x"), kind: "bookmark" })).toBe("history");
    // Two runs of the same section stay two runs; grouping never gathers rows
    // across the list, which is what used to let a late result jump sections.
    const split = [
      { section: "tabs" as const },
      { section: "notes" as const },
      { section: "tabs" as const },
    ];
    expect(groupRows(split).map((group) => group.section)).toEqual(["tabs", "notes", "tabs"]);
  });
  it("shows the bare host as secondary text, and the engine for a search", () => {
    expect(resultDetail(tab("a"))).toBe("example.com");
    // Either spelling native may use for a host resolves the same way.
    expect(resultDetail({ ...tab("a"), detail: "https://www.example.com/x" })).toBe("example.com");
    expect(resultDetail({ ...tab("a"), detail: "www.example.com" })).toBe("example.com");
    expect(
      resultDetail({ ...tab("a"), kind: "bookmark", detail: "https://www.example.com/x" }),
    ).toBe("example.com");
    expect(resultDetail({ ...tab("a"), kind: "search", detail: "DuckDuckGo" })).toBe("DuckDuckGo");
    expect(resultDetail({ ...tab("a"), kind: "note", detail: "Pack the adapter" })).toBe(
      "Pack the adapter",
    );
  });
  it("emphasises one contiguous match and never fragments a title", () => {
    expect(matchRange("Rust Book", "rust")).toEqual([0, 4]);
    expect(matchRange("The Rust Book", "rust")).toEqual([4, 8]);
    expect(matchRange("Rust Book", "book rust")).toBeNull();
    expect(matchRange("Rust Book", "   ")).toBeNull();
  });
  it("maps expanded lowercase characters back to the original title", () => {
    expect(matchRange("İstanbul News", "news")).toEqual([9, 13]);
    expect(matchRange("İstanbul", "i")).toEqual([0, 1]);
    expect(matchRange("🙂İstanbul", "tan")).toEqual([4, 7]);
  });
});

describe("inline completion", () => {
  it("resolves the row a visible completion stands for", () => {
    const rows = [
      { result: { ...tab("a"), kind: "search", detail: "DuckDuckGo" } as SearchResult },
      { result: { ...tab("b"), detail: "www.notion.so" } as SearchResult },
    ];
    expect(resultHost(rows[1]!.result)).toBe("notion.so");
    // Once the field reads "notion.so" that is the destination on screen, so
    // Enter must open it rather than search the fragment that was typed.
    expect(completionTarget(rows, "notion.so")).toBe(rows[1]);
    expect(completionTarget(rows, "example.com")).toBeNull();
    expect(completionTarget(rows, null)).toBeNull();
  });

  it("only offers a strict extension of exactly what is typed", () => {
    expect(completionSuffix("git", "github.com")).toBe("hub.com");
    expect(completionSuffix("GIT", "github.com")).toBe("hub.com");
    expect(completionSuffix("github.com", "github.com")).toBeNull();
    expect(completionSuffix("gitl", "github.com")).toBeNull();
    expect(completionSuffix("", "github.com")).toBeNull();
    expect(completionSuffix("git", null)).toBeNull();
  });
});

const row = (kind: string, title: string, url = `https://${title}/`): SearchResult => ({
  kind,
  title,
  detail: url,
  icon: null,
  action: { type: "OpenUrl", url },
});
const typed = row("search", "git");
const desk = (id: string): SearchResult => ({
  kind: "desk",
  title: id,
  detail: "Desk",
  icon: null,
  action: { type: "OpenDesk", id } as unknown as SearchResult["action"],
});
const earlier = (search: string): SearchResult => ({
  kind: "desk_search",
  title: search,
  detail: "Search on Lisbon desk",
  icon: null,
  action: { type: "RunDeskSearch", desk: "d", search } as unknown as SearchResult["action"],
});

describe("field sections", () => {
  it("places desks and earlier desk searches between open pages and history", () => {
    const shuffled = [
      row("history", "history.example"),
      earlier("lisbon flats"),
      typed,
      desk("Lisbon"),
      tab("open"),
      row("suggestion", "git push"),
    ];
    expect(arrange(shuffled, null).map((result) => result.kind)).toEqual([
      "search",
      "suggestion",
      "tab",
      "desk",
      "desk_search",
      "history",
    ]);
    expect(resultSection(desk("a"))).toBe("desks");
    expect(resultSection(earlier("a"))).toBe("desk_searches");
  });

  it("keeps native's ranking inside a section", () => {
    const one = row("history", "one.example");
    const two = row("history", "two.example");
    expect(arrange([typed, one, two], null)).toEqual([typed, one, two]);
  });

  it("promotes the page native completes the field to under what was typed", () => {
    const hub = row("history", "github.com");
    const rows = [typed, row("suggestion", "git push"), tab("open"), hub];
    expect(arrange(rows, "github.com")).toEqual([typed, hub, rows[1], rows[2]]);
    // No completion, or one that names nothing listed, promotes nothing.
    expect(arrange(rows, null)).toEqual(rows);
    expect(arrange(rows, "gitlab.com")).toEqual(rows);
  });

  it("names what Enter does on each kind", () => {
    expect(rowAction(tab("a"))).toBe("switch");
    expect(rowAction(desk("a"))).toBe("desk");
    expect(rowAction(earlier("a"))).toBe("search");
    expect(rowAction(row("history", "a.example"))).toBe("open");
    expect(rowAction(row("command", "Settings"))).toBe("run");
  });

  it("identifies desk rows by what they open, and forgets an earlier search by its id", () => {
    expect(resultIdentity(desk("lisbon"))).toBe("desk:lisbon");
    expect(resultIdentity(earlier("s1"))).toBe("desk_search:s1");
    expect(deskSearchOf(earlier("s1"))).toBe("s1");
    expect(deskSearchOf(typed)).toBeNull();
    expect(resultDetail(earlier("s1"))).toBe("Search on Lisbon desk");
  });

  it("reads a visited page as its host and path, never its query", () => {
    expect(placeOf("https://www.github.com/crynta/zephium/?tab=readme#top")).toBe(
      "github.com/crynta/zephium",
    );
    expect(placeOf("https://example.com/")).toBe("example.com");
  });
});
