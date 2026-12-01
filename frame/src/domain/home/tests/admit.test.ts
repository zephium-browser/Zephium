import { describe, expect, it } from "vitest";
import type { HomeDeskPageV1, HomeDeskV1, MapEntry_Serialize, TabView } from "$shared/ipc/bindings";
import {
  also,
  children,
  comparison,
  ended,
  entry,
  failedAt,
  first,
  mapEntries,
  menu,
  opened,
  placed,
  snapshot,
  tab,
  wirePlace,
  wireSearch,
  type Wire,
} from "$shared/testing/home-wire";
import { fromSnapshot, MAX_KEPT_PAGES } from "../admit";
import {
  clean,
  fitIcon,
  fitPicture,
  fitPreview,
  MAX_ACTIONS,
  MAX_ALSO,
  MAX_CHILDREN,
  MAX_KNOWN,
  MAX_LABEL,
  MAX_MORE,
  MAX_PAGES,
  MAX_PICTURE,
  MAX_ROWS,
  MAX_SEARCHES,
  MAX_SOCIAL,
  MAX_TEXT,
  type Place,
  type Search,
} from "../model";

const NOW = new Date(2026, 10, 23, 17, 0).getTime();
const many = <T>(count: number, make: (index: number) => T) =>
  Array.from({ length: count }, (_, index) => make(index));
const SITE = { title: "P", host: "p.example" };

const search = (
  rows: MapEntry_Serialize[],
  shape: {
    more?: string[];
    actions?: string[];
    also?: number;
    social?: number;
    focus?: string;
  } = {},
) =>
  wireSearch({
    id: "q",
    text: "p",
    at: NOW - 60_000,
    changes: [
      first(
        1,
        SITE,
        many(shape.also ?? 0, () => also("t", "h")),
      ),
      placed(
        2,
        wirePlace({
          ...SITE,
          rows,
          focus: shape.focus ?? null,
          more: shape.more,
          actions: shape.actions,
          social: many(
            shape.social ?? 0,
            (i) => (["twitter", "git_hub", "reddit"] as const)[i % 3]!,
          ),
        }),
      ),
      ended(3),
    ],
  });

type Held = Parameters<typeof fromSnapshot>[1];
const drawn = (wire: Wire, held: Held = {}) =>
  fromSnapshot(snapshot([wire]), held, NOW).today.entries[0] as Search;
const placeOf = (search: Search): Place => {
  if (search.kind !== "place") throw new Error("a place");
  return search.place;
};

describe("Home's model from native state", () => {
  it("keeps each list at its limit and refuses the one past it", () => {
    const at = (count: number) =>
      placeOf(
        drawn(
          search(
            many(count, (i) =>
              entry(`r${i}`, `Row ${i}`, {
                open: i === 0,
                read: i === 0 ? "read" : null,
                children: children(
                  `c${i}-`,
                  many(count, (c) => `c${c}`),
                ),
              }),
            ),
            {
              more: many(count, (i) => `m${i}`),
              actions: many(count, (i) => `x${i}`),
              social: count,
            },
          ),
          { unfolded: new Set(["q/r0"]) },
        ),
      );
    const full = at(30);
    expect(full.rows).toHaveLength(MAX_ROWS);
    expect(full.more).toHaveLength(MAX_MORE);
    expect(full.actions).toHaveLength(MAX_ACTIONS);
    expect(full.rows[0]!.known).toHaveLength(MAX_KNOWN);
    const inside = full.rows[0]!.inside;
    expect(inside?.state === "open" && inside.rows.length).toBe(MAX_CHILDREN);
    expect(inside?.state === "open" && inside.more).toBe(true);
    const exact = at(MAX_CHILDREN).rows[0]!.inside;
    expect(exact?.state === "open" && exact.more).toBe(false);
    expect(at(MAX_ROWS + 1).rows).toHaveLength(MAX_ROWS);
    expect(at(MAX_ACTIONS + 1).actions).toHaveLength(MAX_ACTIONS);
    expect(at(MAX_MORE + 1).more).toHaveLength(MAX_MORE);
    // Networks are counted once each, and never past the limit.
    expect(at(30).social.length).toBeLessThanOrEqual(MAX_SOCIAL);
    expect(new Set(at(30).social).size).toBe(at(30).social.length);

    const alsos = (count: number) => drawn(search([], { also: count })).also;
    expect(alsos(MAX_ALSO + 1)).toHaveLength(MAX_ALSO);
    const pages = (count: number) => {
      const shown = drawn(
        wireSearch({
          id: "q",
          text: "p",
          at: NOW,
          kind: "other",
          pages: many(count, (i) => opened(null, `t${i}`, "h")),
        }),
      );
      return shown.kind === "pages" ? shown.pages : [];
    };
    expect(pages(MAX_PAGES + 1)).toHaveLength(MAX_PAGES);
    const searches = many(MAX_SEARCHES + 1, (i) => ({ ...search([]), id: `q${i}` }));
    expect(fromSnapshot(snapshot(searches), {}, NOW).today.entries).toHaveLength(MAX_SEARCHES);
  });

  it("shows a row's inside only once the person opened it, and says how it stands", () => {
    const rows = [
      entry("read", "Read", { open: true, read: "read", children: children("k", ["One", "Two"]) }),
      entry("queued", "Queued", { open: true, read: "queued" }),
      entry("waiting", "Waiting", { open: true }),
      entry("refused", "Refused", { open: true, read: "refused" }),
      entry("closed", "Closed", { open: true, read: "read", children: children("z", ["Z"]) }),
    ];
    const held = {
      unfolded: new Set(["q/read", "q/queued", "q/waiting", "q/refused"]),
      waiting: new Set(["q/waiting"]),
    };
    const shown = placeOf(drawn(search(rows), held)).rows;
    expect(shown.map((row) => row.inside?.state ?? null)).toEqual([
      "open",
      "opening",
      "opening",
      "refused",
      null,
    ]);
    // What is held of a row shows on hover even while its inside is folded.
    expect(shown[4]!.known.map((one) => one.label)).toEqual(["Z"]);
    const refused = placeOf(
      drawn(search(rows), { ...held, refused: new Map([["q/waiting", "busy" as const]]) }),
    ).rows[2]!.inside;
    expect(refused).toEqual({ state: "refused", reason: "busy" });
  });

  it("keeps a menu to what it holds: no page, no host, and none at all when empty", () => {
    const shown = placeOf(
      drawn(
        search([
          { ...menu("full", "Full", ["Child"]), off_site: true, host: "h.example", open: true },
          menu("empty", "Empty", []),
        ]),
      ),
    ).rows;
    expect(shown.map((row) => row.id)).toEqual(["full"]);
    expect(shown[0]).toMatchObject({ menu: true, opens: false, host: null, opened: false });
    const inside = shown[0]!.inside;
    expect(inside?.state === "open" && inside.rows.map((row) => row.label)).toEqual(["Child"]);
    expect(inside?.state === "open" && inside.rows[0]!.menu).toBe(false);
  });

  it("reads no deeper than a row's inside", () => {
    const deep = entry("c", "Child", { open: true, read: "read", children: children("g", ["G"]) });
    const shown = placeOf(
      drawn(search([entry("r", "Row", { open: true, read: "read", children: [deep] })]), {
        unfolded: new Set(["q/r", "q/c"]),
      }),
    ).rows[0]!.inside;
    if (shown?.state !== "open") throw new Error("open");
    expect(shown.rows[0]).toMatchObject({ opens: false, inside: null });
  });

  it("drops pairs and the asked row that point at nothing kept", () => {
    const wire = wireSearch({
      id: "q",
      text: "a vs b",
      at: NOW,
      kind: "compare",
      changes: [
        first(1, SITE),
        placed(2, wirePlace({ ...SITE, rows: [entry("a", "A")], focus: "nowhere" }), 0),
        placed(3, wirePlace({ title: "B", host: "b.example", rows: [entry("b", "B")] }), 1),
        comparison(4, [
          { label: "A", left: "a", right: "b" },
          { label: "X", left: "gone", right: "also-gone" },
          { label: "Y", left: "gone", right: "b" },
        ]),
      ],
    });
    const shown = drawn(wire);
    if (shown.kind !== "compare") throw new Error("compare");
    expect(shown.pairs).toEqual([
      { left: "a", right: "b" },
      { left: null, right: "b" },
    ]);
    expect(shown.places[0].asked).toBeNull();
  });

  it("names an open page by its tab, marks the row it came from, and takes its icon", () => {
    const icon = { key: "fav-1" } as unknown as NonNullable<TabView["icon"]>;
    const wire = {
      ...search([entry("pricing", "Pricing"), entry("blog", "Blog")]),
      pages: [opened("pricing", "Old title", "p.example", "tab-1")],
    };
    const tabs = new Map([["tab-1", tab("tab-1", "Pricing | P", { icon })]]);
    const place = placeOf(drawn(wire, { tabs }));
    expect(place.rows.map((row) => row.opened)).toEqual([true, false]);
    expect(place.icon).toBe(icon);
    const other = drawn(
      wireSearch({
        id: "q",
        text: "p",
        at: NOW,
        kind: "other",
        pages: [
          opened(null, "Old title", "p.example", "tab-1"),
          opened(null, "Closed", "c.example"),
        ],
      }),
      { tabs },
    );
    expect(other.kind === "pages" && other.pages.map((page) => [page.title, page.tab])).toEqual([
      ["Pricing | P", "tab-1"],
      ["Closed", null],
    ]);
  });

  it("draws the engine a search was asked with, and groups searches by the day they were asked", () => {
    const yesterday = new Date(2026, 10, 22, 9, 30).getTime();
    const model = fromSnapshot(
      snapshot([
        { ...search([]), id: "a", engine: "duckduckgo" },
        { ...search([]), id: "b", at_ms: yesterday },
      ]),
      {},
      NOW,
    );
    expect(model.today.entries.map((one) => one.id)).toEqual(["a"]);
    expect((model.today.entries[0] as Search).engine).toBe("duckduckgo");
    expect(model.earlier).toEqual([
      { key: "2026-11-22", entries: [expect.objectContaining({ id: "b", at: 9 * 60 + 30 })] },
    ]);
  });

  it("fails a place the map ended without, and one whose results named no site", () => {
    const noSite = wireSearch({
      id: "q",
      text: "p",
      at: NOW,
      live: true,
      changes: [first(1, null)],
    });
    expect(placeOf(drawn(noSite))).toMatchObject({ state: "failed", failure: "missing" });
    const gone = wireSearch({
      id: "q",
      text: "p",
      at: NOW,
      changes: [first(1, SITE), ended(2, "timeout")],
    });
    expect(placeOf(drawn(gone))).toMatchObject({ state: "failed", failure: "timeout" });
    const reading = wireSearch({
      id: "q",
      text: "p",
      at: NOW,
      live: true,
      changes: [first(1, SITE)],
    });
    expect(placeOf(drawn(reading))).toMatchObject({ state: "arriving", title: "P" });
  });

  it("drops a search or a row whose id could stand for an address", () => {
    const model = fromSnapshot(
      snapshot([
        { ...search([]), id: "https://evil.example/" },
        mapEntries(search([entry("ok", "Ok"), entry("bad", "Bad")]), (one) =>
          one.id === "bad" ? { ...one, id: "/a/path" } : one,
        ),
      ]),
      {},
      NOW,
    );
    expect(model.today.entries.map((one) => one.id)).toEqual(["q"]);
    expect(placeOf(model.today.entries[0] as Search).rows.map((row) => row.id)).toEqual(["ok"]);
  });

  it("shows page text as one bounded line with nothing that reorders or hides it", () => {
    expect(clean("Pricing‮ and⁦ fees\u0007\n\tnow")).toBe("Pricing and fees now");
    expect(clean("‏؜")).toBe("");
    const text = "x".repeat(MAX_TEXT + 10);
    expect(Array.from(clean(text))).toHaveLength(MAX_TEXT);
    expect(clean(text).endsWith("…")).toBe(true);
    expect(clean("y".repeat(MAX_TEXT))).toBe("y".repeat(MAX_TEXT));
    const long = placeOf(
      drawn(
        wireSearch({
          id: "q",
          text: "p",
          at: NOW,
          changes: [
            placed(
              1,
              wirePlace({ title: "t".repeat(500), host: "h", rows: [entry("r", "r".repeat(500))] }),
            ),
          ],
        }),
      ),
    );
    expect(Array.from(long.title)).toHaveLength(MAX_LABEL);
    expect(Array.from(long.rows[0]!.label)).toHaveLength(MAX_LABEL);
    expect(Array.from(clean("😀".repeat(MAX_TEXT + 1))).at(-2)).toBe("😀");
  });

  it("says how the results page stands: read with its count, being read, or why it was not", () => {
    const read = wireSearch({ id: "q", text: "p", at: NOW, changes: [first(1, SITE), ended(2)] });
    expect(drawn(read).results).toMatchObject({ state: "read", failure: null, picture: null });
    const reading = wireSearch({ id: "q", text: "p", at: NOW, live: true, changes: [] });
    expect(drawn(reading).results.state).toBe("reading");
    const blocked = wireSearch({ id: "q", text: "p", at: NOW, changes: [ended(1, "challenge")] });
    expect(drawn(blocked).results).toMatchObject({ state: "failed", failure: "challenge" });
    const empty = wireSearch({ id: "q", text: "p", at: NOW, changes: [ended(1)] });
    expect(drawn(empty).results).toMatchObject({ state: "failed", failure: "no_results" });
    const changes = read.map!.changes.map((change) =>
      change.type === "first_layer" ? { ...change, organic: 1e9 } : change,
    );
    const huge = drawn({ ...read, map: { ...read.map!, changes } });
    expect(huge.results.organic).toBe(999);
    const hostile = drawn({
      ...read,
      map: {
        ...read.map!,
        changes: changes.map((change) =>
          change.type === "first_layer" ? { ...change, organic: -5 } : change,
        ),
      },
    });
    expect(hostile.results.organic).toBe(0);
  });

  it("knows where each page was opened from, and drops an origin that names nothing", () => {
    const wire = {
      ...search([entry("pricing", "Pricing")], { also: 2 }),
      pages: [
        opened("pricing", "A", "p.example"),
        opened("site", "B", "p.example"),
        opened("social-git_hub", "C", "github.com"),
        opened("also-1", "D", "h"),
        opened(`also-${MAX_ALSO}`, "E", "h"),
        opened("social-myspace", "F", "h"),
        opened(null, "G", "h"),
        opened("https://evil.example/", "H", "h"),
        opened("pricing", "I", "p.example", null, 7),
      ],
    };
    expect(drawn(wire).pages.map((page) => page.from)).toEqual([
      { kind: "row", place: "0", row: "pricing" },
      { kind: "site", place: "0" },
      { kind: "social", place: "0", network: "git_hub" },
      { kind: "result", result: "1" },
      null,
      null,
      null,
      null,
      null,
    ]);
  });

  it("gives a result the icon of a page open from it", () => {
    const icon = { key: "fav-2" } as unknown as NonNullable<TabView["icon"]>;
    const wire = {
      ...search([], { also: 2 }),
      pages: [opened("also-1", "D", "h", "tab-2")],
    };
    const tabs = new Map([["tab-2", tab("tab-2", "D", { icon })]]);
    const shown = drawn(wire, { tabs });
    expect(shown.also.map((one) => one.icon)).toEqual([null, icon]);
    expect(shown.pages[0]!.icon).toBe(icon);
  });

  it("keeps a comparison side waiting while the other side has no site, and names a failed one by its host", () => {
    const one = wireSearch({
      id: "q",
      text: "a vs b",
      at: NOW,
      kind: "compare",
      live: true,
      changes: [first(1, null)],
    });
    const waiting = drawn(one);
    expect(waiting.kind === "compare" && waiting.places.map((place) => place.state)).toEqual([
      "failed",
      "arriving",
    ]);
    const named = drawn(
      wireSearch({
        id: "q",
        text: "p",
        at: NOW,
        changes: [first(1, SITE), failedAt(2, "blocked")],
      }),
    );
    expect(placeOf(named)).toMatchObject({
      state: "failed",
      failure: "blocked",
      host: "p.example",
    });
  });
});

describe("the pictures and icons native holds", () => {
  const PICTURE = (node: string) =>
    `zephium-preview://localhost/home/01JPROFILE/00000000000000ab/${node}?v=3`;
  const ref = (origin: string) => ({ origin, revision: "r1" });

  it("draws each picture and icon where native names it, and nothing where it holds none", () => {
    const wire: Wire = {
      ...search([], { also: 3 }),
      results_picture: PICTURE("results"),
      places: [{ icon: ref("https://p.example"), picture: PICTURE("place-0") }],
      also: [{ icon: ref("https://h.example") }, {}, { picture: PICTURE("also-2") }],
      pages: [
        { ...opened("site", "P", "p.example"), picture: PICTURE("page-01JTAB") },
        opened("also-0", "T", "h"),
      ],
    };
    const shown = drawn(wire);
    expect(shown.results.picture).toBe(PICTURE("results"));
    expect(placeOf(shown)).toMatchObject({
      icon: ref("https://p.example"),
      picture: PICTURE("place-0"),
    });
    expect(shown.also.map((one) => [one.icon, one.picture])).toEqual([
      [ref("https://h.example"), null],
      [null, null],
      [null, PICTURE("also-2")],
    ]);
    // A closed page wears the icon native holds for its host; its picture stays after it closes.
    expect(shown.pages.map((one) => [one.icon, one.picture])).toEqual([
      [ref("https://p.example"), PICTURE("page-01JTAB")],
      [ref("https://h.example"), null],
    ]);

    const bare = drawn(search([], { also: 1 }));
    expect([bare.results.picture, placeOf(bare).picture, placeOf(bare).icon]).toEqual([
      null,
      null,
      null,
    ]);
    expect(bare.also[0]).toMatchObject({ icon: null, picture: null });
  });

  it("prefers an open page's own icon, and the icon native holds for a site over a tab's", () => {
    const icon = { origin: "https://p.example/pricing", revision: "t" };
    const wire: Wire = {
      ...search([]),
      places: [{ icon: ref("https://p.example") }],
      pages: [opened("site", "P", "p.example", "tab-1")],
    };
    const tabs = new Map([["tab-1", tab("tab-1", "P", { icon })]]);
    const shown = drawn(wire, { tabs });
    expect(shown.pages[0]!.icon).toEqual(icon);
    expect(placeOf(shown).icon).toEqual(ref("https://p.example"));
  });

  it("projects a local preview and retains the capture for a result or an opened page", () => {
    const mac = "zephium-media://localhost";
    const win = "http://zephium-media.localhost";
    const preview = `${mac}/link/profile/desk/4`;
    const picture = `${win}/desk/profile/desk/name?v=7`;
    const wire: Wire = {
      ...search([], { also: 1 }),
      also: [{ preview }],
      pages: [{ ...opened("also-0", "P", "p.example"), picture, preview }],
    };
    const shown = drawn(wire);
    expect(shown.also[0]).toMatchObject({ preview, picture });
    expect(shown.pages[0]).toMatchObject({ preview, picture });
    expect(fitPicture(picture.replace(win, mac))).not.toBeNull();
    expect(fitPreview(preview.replace(mac, win))).not.toBeNull();
    expect(fitPreview(`${preview}?w=480`)).toBeNull();
    expect(fitPreview("https://example.com/cover.jpg")).toBeNull();
    expect(fitPreview(picture)).toBeNull();
  });

  it("draws an address's picture", () => {
    const wire = wireSearch({
      id: "a",
      text: "p.example",
      at: NOW,
      kind: "address",
      pages: [{ ...opened(null, "P", "p.example"), picture: PICTURE("page-01JTAB") }],
    });
    const shown = fromSnapshot(snapshot([wire]), {}, NOW).today.entries[0]!;
    expect(shown.kind === "address" && shown.picture).toBe(PICTURE("page-01JTAB"));
  });

  it("takes a picture only as native writes it, on either platform's preview origin, up to its limit", () => {
    expect(fitPicture(PICTURE("results"))).toBe(PICTURE("results"));
    const windows = "http://zephium-preview.localhost/home/01JPROFILE/00000000000000ab/results?v=1";
    expect(fitPicture(windows)).toBe(windows);
    const sized = (length: number) => {
      const head = "zephium-preview://localhost/home/";
      const tail = "/s/results?v=1";
      return `${head}${"a".repeat(length - head.length - tail.length)}${tail}`;
    };
    expect(sized(MAX_PICTURE)).toHaveLength(MAX_PICTURE);
    expect(fitPicture(sized(MAX_PICTURE))).toBe(sized(MAX_PICTURE));
    expect(fitPicture(sized(MAX_PICTURE + 1))).toBeNull();
    for (const hostile of [
      "https://p.example/og.png",
      "data:image/png;base64,AAAA",
      "javascript:alert(1)",
      "zephium-media://localhost/home/a/b/c?v=1",
      "zephium-preview://localhost/1/2?v=1",
      "zephium-preview://localhost/home/a/b/c",
      "zephium-preview://localhost/home/a/b/c?v=1&w=9",
      "zephium-preview://localhost/home/a/../c?v=1",
      "zephium-preview://evil.example/home/a/b/c?v=1",
      "http://zephium-preview.localhost.evil.example/home/a/b/c?v=1",
      " zephium-preview://localhost/home/a/b/c?v=1",
      7,
      null,
    ])
      expect(fitPicture(hostile)).toBeNull();
  });

  it("refuses an icon name past its bounds or of the wrong shape", () => {
    expect(fitIcon(ref("https://p.example"))).toEqual(ref("https://p.example"));
    expect(fitIcon({ origin: "o".repeat(512), revision: "r" })).not.toBeNull();
    expect(fitIcon({ origin: "o".repeat(513), revision: "r" })).toBeNull();
    expect(fitIcon({ origin: "o", revision: "r".repeat(64) })).not.toBeNull();
    expect(fitIcon({ origin: "o", revision: "r".repeat(65) })).toBeNull();
    expect(fitIcon({ origin: "", revision: "r" })).toBeNull();
    expect(fitIcon({ origin: 1, revision: "r" } as never)).toBeNull();
    expect(fitIcon(null)).toBeNull();
    const wire: Wire = {
      ...search([], { also: 1 }),
      places: [{ icon: { origin: "o".repeat(513), revision: "r" } }],
      also: [{ picture: "https://p.example/x.png" }],
    };
    const shown = drawn(wire);
    expect(placeOf(shown).icon).toBeNull();
    expect(shown.also[0]!.picture).toBeNull();
  });
});

const keptPage = (
  id: string,
  search: string,
  fields: Partial<HomeDeskPageV1> = {},
): HomeDeskPageV1 => ({
  id,
  parent: "root-page",
  search,
  tab: null,
  closed: true,
  slot: null,
  entry: null,
  title: id,
  host: "example.com",
  picture: null,
  ...fields,
});
const keptDesk = (pages: HomeDeskPageV1[]): HomeDeskV1 => ({
  id: "desk-id",
  pages,
  pictures_dropped: false,
  held: 0,
  unreadable: 0,
  assets: [],
});

it("uses durable page ids, retains open transient pages, and keeps the results root separate", () => {
  const search = wireSearch({
    id: "search",
    text: "example",
    at: NOW,
    kind: "other",
    pages: [opened(null, "Transient tab", "example.com", "open")],
  });
  const desk = keptDesk([
    keptPage("root-page", search.id, { parent: null }),
    keptPage("closed-page", search.id),
  ]);
  const live = tab("open", "Transient tab");
  const item = fromSnapshot(
    { ...snapshot([search]), desk },
    { tabs: new Map([[live.id, live]]) },
    NOW,
  ).today.entries[0];
  expect(item?.kind).toBe("pages");
  if (item?.kind !== "pages") throw new Error("search missing");
  expect(item.pages.map(({ id, tab }) => [id, tab])).toEqual([
    ["closed-page", null],
    ["1", "open"],
  ]);
});

it("keeps the stable address page and bounds saved page projection", () => {
  const address = wireSearch({ id: "address", text: "example.com", at: NOW, kind: "address" });
  const search = wireSearch({ id: "search", text: "example", at: NOW, kind: "other" });
  const desk = keptDesk([
    keptPage("address-page", address.id, { parent: null }),
    ...many(MAX_KEPT_PAGES, (index) => keptPage(`page-${index}`, search.id)),
  ]);
  const [addressEntry, searchEntry] = fromSnapshot(
    { ...snapshot([address, search]), desk },
    {},
    NOW,
  ).today.entries;
  expect(addressEntry).toMatchObject({ kind: "address", id: "address", page: "address-page" });
  expect(searchEntry?.kind).toBe("pages");
  if (searchEntry?.kind !== "pages") throw new Error("search missing");
  expect(searchEntry.pages).toHaveLength(MAX_KEPT_PAGES - 1);
});
