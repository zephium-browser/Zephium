import { assert, describe, expect, it } from "vitest";
import { overlaps, type Point } from "$shared/canvas";
import {
  AXIS,
  COLUMNS,
  FOLDED_STACK,
  MENU_FIRST,
  SIZE,
  layout,
  type HomeNode,
  type Laid,
  type View,
} from "../lib/layout";
import type { Entry, HomeModel } from "$domain/home";
import { mapEntries, opened } from "$shared/testing/home-wire";
import * as fixture from "./fixtures";

const entries = (model: HomeModel) =>
  [model.today, ...model.earlier].flatMap((day): readonly Entry[] => day.entries);
const searches = (model: HomeModel) => entries(model).filter((entry) => entry.kind !== "address");
const laid = (model: HomeModel, view: Partial<View> = {}) => {
  const lead = view.lead === undefined ? (searches(model)[0]?.id ?? null) : view.lead;
  return layout([model.today, ...model.earlier], model.today.key, {
    expanded: view.expanded ?? new Set(),
    shown: view.shown ?? new Set(),
    open: view.open ?? (lead ? [lead] : []),
    lead,
    marked: view.marked ?? null,
  });
};
const solid = (desk: Laid) => desk.nodes.filter((node) => node.kind !== "lines");
const node = (desk: Laid, id: string) => desk.nodes.find((one) => one.id === id);
const stopOf = (desk: Laid, id: string) => desk.stops.find((stop) => stop.id === id);
const pointsIn = (path: string): Point[] =>
  [...path.matchAll(/(-?[\d.]+),(-?[\d.]+)/gu)].map(([, x, y]) => ({
    x: Number(x),
    y: Number(y),
  }));

function routePorts(d: string) {
  const points = pointsIn(d);
  return { from: points[0]!, to: points.at(-1)! };
}

function segmentsOf(path: string): [Point, Point][] {
  const points: Point[] = [];
  for (const [command] of path.matchAll(/[MLC] [^MLC]+/gu)) {
    const [first, second, end] = pointsIn(command);
    if (!end) {
      points.push(first!);
      continue;
    }
    const start = points.at(-1)!;
    const samples = 12;
    for (let step = 1; step <= samples; step++) {
      const t = step / samples;
      const u = 1 - t;
      const blend = (axis: keyof Point) =>
        u ** 3 * start[axis] +
        3 * u ** 2 * t * first![axis] +
        3 * u * t ** 2 * second![axis] +
        t ** 3 * end[axis];
      points.push({ x: blend("x"), y: blend("y") });
    }
  }
  return points.slice(1).map((end, index) => [points[index]!, end]);
}

function crosses([a, b]: [Point, Point], [c, d]: [Point, Point]) {
  if (b.x < c.x || d.x < a.x) return false;
  const side = (from: Point, to: Point, point: Point) =>
    (to.x - from.x) * (point.y - from.y) - (to.y - from.y) * (point.x - from.x);
  const opposite = (a: number, b: number) => (a < -0.001 && b > 0.001) || (a > 0.001 && b < -0.001);
  return opposite(side(a, b, c), side(a, b, d)) && opposite(side(c, d, a), side(c, d, b));
}

const named = (one: HomeNode): string | null => {
  switch (one.kind) {
    case "request":
    case "folded":
      return one.search.text;
    case "site":
    case "pending":
      return one.place.title;
    case "section":
    case "child":
      return one.row.label;
    case "result":
      return one.also.title;
    case "page":
      return one.page.title || one.page.host;
    case "address":
      return one.entry.title || one.entry.host;
    default:
      return null;
  }
};

const MODELS: Record<string, () => HomeModel> = {
  today: fixture.today,
  states: fixture.states,
  edges: fixture.edges,
  comparing: fixture.comparing,
  busy: fixture.busy,
  large: fixture.largeOpen,
  opened: fixture.openedPages,
  failures: fixture.quietFailures,
  desk: fixture.fullDesk,
  thin: fixture.thinPlaces,
  rtl: fixture.rtlFirst,
};

describe("the desk's tree", () => {
  it.each(Object.keys(MODELS))("places nothing over anything else: %s", (name) => {
    const model = MODELS[name]!();
    const views: Partial<View>[] = [
      {},
      { open: searches(model).map((search) => search.id) },
      {
        expanded: new Set(searches(model).map((search) => `${search.id}/0`)),
        shown: new Set(["q-payments/developers", "q-payments/developers/all"]),
      },
    ];
    for (const view of views) {
      const drawn = solid(laid(model, view));
      for (const [index, a] of drawn.entries())
        for (const b of drawn.slice(index + 1))
          expect(overlaps(a.box, b.box), `${a.id} over ${b.id}`).toBe(false);
    }
  });

  it.each(Object.keys(MODELS))("is the same desk every time for the same model: %s", (name) => {
    expect(JSON.stringify(laid(MODELS[name]!()))).toBe(JSON.stringify(laid(MODELS[name]!())));
  });

  it.each(Object.keys(MODELS))("keeps every stop inside its node: %s", (name) => {
    const desk = laid(MODELS[name]!());
    for (const stop of desk.stops) {
      const box = node(desk, stop.node)!.box;
      expect(stop.rect.x, stop.id).toBeGreaterThanOrEqual(box.x);
      expect(stop.rect.y, stop.id).toBeGreaterThanOrEqual(box.y);
      expect(stop.rect.x + stop.rect.width, stop.id).toBeLessThanOrEqual(box.x + box.width);
      expect(stop.rect.y + stop.rect.height, stop.id).toBeLessThanOrEqual(box.y + box.height);
    }
  });

  it.each(Object.keys(MODELS))("never draws a node with no name: %s", (name) => {
    for (const one of solid(
      laid(MODELS[name]!(), { open: searches(MODELS[name]!()).map((s) => s.id) }),
    )) {
      const label = named(one);
      if (label !== null) expect(label.trim(), one.id).not.toBe("");
    }
  });

  it("grows to the right: every child stands in a column right of its parent, joined by one line", () => {
    const desk = laid(fixture.fullDesk());
    const lines = desk.nodes.flatMap((one) => (one.kind === "lines" ? one.lines : []));
    expect(lines).toHaveLength(desk.parents.size);
    for (const [child, parent] of desk.parents) {
      const a = node(desk, parent)!.box;
      const b = node(desk, child)!.box;
      expect(b.x, child).toBeGreaterThanOrEqual(a.x + a.width);
      expect(COLUMNS).toContain(b.x);
      expect(lines.filter((line) => line.from === parent && line.to === child)).toHaveLength(1);
    }
    for (const line of lines) expect(line.d).toMatch(/^M [-\d.]+,[-\d.]+ [CL] /u);
  });

  it("joins pictureless results and sites through their row centres, above any social links", () => {
    const desk = laid(fixture.home([fixture.large()]));
    const lane = desk.nodes.find(
      (one): one is Extract<HomeNode, { kind: "lines" }> => one.kind === "lines",
    )!;
    const results = node(desk, "r:q-stripe")!;
    const site = node(desk, "p:q-stripe/0")!;
    expect(results).toMatchObject({ kind: "results", search: { results: { picture: null } } });
    expect(site).toMatchObject({ kind: "site", place: { picture: null } });
    expect(results.box.height).toBe(SIZE.results.row);
    expect(site.box.height).toBe(SIZE.site.row + SIZE.site.social);

    for (const [row, height] of [
      [results, SIZE.results.row],
      [site, SIZE.site.row],
    ] as const) {
      const y = row.box.y - lane.box.y + height / 2;
      const x = row.box.x - lane.box.x;
      const incoming = lane.lines.find((line) => line.to === row.id)!;
      const outgoing = lane.lines.filter((line) => line.from === row.id);
      expect(incoming.d.endsWith(` ${x},${y}`)).toBe(true);
      expect(outgoing.length).toBeGreaterThan(0);
      for (const line of outgoing)
        expect(line.d.startsWith(`M ${x + row.box.width},${y} `)).toBe(true);
    }
  });

  it("draws request, results page, the site and the results, in that order of columns", () => {
    const desk = laid(fixture.home([fixture.large()]));
    expect(node(desk, "s:q-stripe")!.box.x).toBe(COLUMNS[0]);
    expect(node(desk, "r:q-stripe")!.box.x).toBe(COLUMNS[1]);
    expect(desk.parents.get("r:q-stripe")).toBe("s:q-stripe");
    expect(node(desk, "p:q-stripe/0")!.box.x).toBe(COLUMNS[2]);
    expect(desk.parents.get("p:q-stripe/0")).toBe("r:q-stripe");
    const results = desk.nodes.filter((one) => one.kind === "result");
    expect(results.length).toBeGreaterThan(0);
    expect(results.length).toBeLessThanOrEqual(8);
    for (const one of results) {
      expect(one.box.x).toBe(COLUMNS[2]);
      expect(one.box.y).toBeGreaterThan(node(desk, "p:q-stripe/0")!.box.y);
    }
    expect(node(desk, "p:q-stripe/0/pricing")!.box.x).toBe(COLUMNS[3]);
  });

  it("draws a comparison as two branches under one request, and a side with no site not at all", () => {
    const desk = laid(fixture.comparing());
    const sites = desk.nodes.filter((one) => one.kind === "site" && one.search.id === "q-compare");
    expect(sites.map((one) => desk.parents.get(one.id))).toEqual(["r:q-compare", "r:q-compare"]);
    const quiet = laid(fixture.quietFailures(), { lead: "q-browsers" });
    expect(quiet.nodes.some((one) => one.id.startsWith("p:q-browsers"))).toBe(false);
    expect(node(quiet, "r:q-browsers")).toBeDefined();
    expect(
      quiet.nodes.filter((one) => one.kind === "result" && one.search.id === "q-browsers"),
    ).toHaveLength(3);
  });

  it("always draws the results page, and says on it when it was not read", () => {
    const desk = laid(fixture.quietFailures(), { open: ["q-failed", "q-browsers", "q-blocked"] });
    for (const id of ["q-failed", "q-browsers", "q-blocked"])
      expect(node(desk, `r:${id}`)).toBeDefined();
    const blocked = node(desk, "r:q-blocked") as Extract<HomeNode, { kind: "results" }>;
    expect(blocked.results).toMatchObject({ state: "failed", failure: "challenge" });
    const site = node(desk, "p:q-failed/0") as Extract<HomeNode, { kind: "site" }>;
    expect(site.place.state).toBe("failed");
    expect(site.social).toEqual([]);
    expect(stopOf(desk, "p:q-failed/0")!.activate).toEqual({
      kind: "site",
      search: "q-failed",
      place: "0",
    });
  });

  it("grows each opened page from the branch it came from", () => {
    const desk = laid(fixture.openedPages());
    expect(desk.parents.get("o:q-stripe/0")).toBe("p:q-stripe/0/pricing");
    expect(desk.parents.get("o:q-stripe/1")).toBe("p:q-stripe/0");
    expect(desk.parents.get("o:q-stripe/2")).toBe("a:q-stripe/1");
    expect(desk.parents.get("o:q-stripe/3")).toBe("i:q-stripe/documentation/docs8");
    expect(desk.parents.get("o:q-stripe/4")).toBe("i:q-stripe/documentation/docs6");
  });

  it("grows a page whose branch is not drawn from its site, and one with no origin from the results", () => {
    const loose = mapEntries(fixture.large(), (one) => one);
    const wire: fixture.Wire = {
      ...loose,
      pages: [
        { ...opened("m3", "Climate", "stripe.com") },
        { ...opened(null, "A page", "example.org") },
      ],
    };
    const desk = laid(fixture.home([wire]));
    expect(desk.parents.get("o:q-stripe/0")).toBe("p:q-stripe/0");
    expect(desk.parents.get("o:q-stripe/1")).toBe("r:q-stripe");
  });

  it("centres a parent on its outer child ports when the column has room", () => {
    for (const desk of [
      laid(fixture.home([fixture.large()])),
      laid(fixture.home([fixture.arriving(2)])),
      laid(fixture.home([fixture.arriving(7)])),
    ]) {
      const lane = desk.nodes.find((entry) => entry.kind === "lines")!;
      const root = lane.id.slice(2);
      // Site sections and the first two columns have no earlier group in their column.
      for (const id of [`s:${root}`, `r:${root}`, `p:${root}/0`]) {
        const routes = lane.lines.filter((line) => line.from === id);
        expect(routes.length, id).toBeGreaterThan(0);
        const port = routePorts(routes[0]!.d).from.y;
        const children = routes.map((route) => routePorts(route.d).to.y);
        expect(
          Math.abs(port - (Math.min(...children) + Math.max(...children)) / 2),
          id,
        ).toBeLessThanOrEqual(0.5);
      }
      expect(lane.box.y).toBe(0);
      expect(Math.min(...solid(desk).map((entry) => entry.box.y))).toBe(0);
    }
  });

  it("puts a sibling group's children below the group already occupying their column", () => {
    const desk = laid(fixture.comparing());
    const left = solid(desk).filter((entry) => desk.parents.get(entry.id) === "p:q-compare/0");
    const right = solid(desk).filter((entry) => desk.parents.get(entry.id) === "p:q-compare/1");
    expect(left.length).toBeGreaterThan(1);
    expect(right.length).toBeGreaterThan(1);
    expect(Math.min(...right.map(({ box }) => box.y))).toBeGreaterThan(
      Math.max(...left.map(({ box }) => box.y + box.height)),
    );
  });

  it.each(["comparing", "opened", "desk"])("does not cross cables within a tree: %s", (name) => {
    const model = MODELS[name]!();
    const desk = laid(model, { open: searches(model).map(({ id }) => id) });
    for (const lane of desk.nodes) {
      if (lane.kind !== "lines") continue;
      const routes = lane.lines.map((line) => ({
        ...routePorts(line.d),
        id: line.to,
        segments: segmentsOf(line.d),
      }));
      for (const [index, a] of routes.entries()) {
        for (const b of routes.slice(index + 1)) {
          if (a.from.x >= b.to.x || b.from.x >= a.to.x) continue;
          const label = `${a.id} crosses ${b.id}`;
          if (a.from.x === b.from.x && a.to.x === b.to.x)
            expect((a.from.y - b.from.y) * (a.to.y - b.to.y), label).toBeGreaterThanOrEqual(0);
          expect(
            a.segments.some((first) => b.segments.some((second) => crosses(first, second))),
            label,
          ).toBe(false);
        }
      }
    }
  });

  it("puts the newest request at the top and the earlier ones below it", () => {
    const desk = laid(fixture.home([fixture.large(), fixture.raycast()]));
    expect(desk.lanes["q-stripe"]!.box.y).toBe(0);
    const earlier = node(desk, "c:q-raycast")!;
    expect(earlier.box).toMatchObject({ width: 448, height: 40 });
    expect(earlier.box.y).toBeGreaterThan(desk.lanes["q-stripe"]!.box.height);
  });

  it("puts earlier days below today, each under its own mark centred on the trail axis", () => {
    const model = fixture.busy();
    const desk = laid(model, { lead: "q-payments" });
    let bottom = Math.max(
      ...model.today.entries.map(({ id }) => {
        const { y, height } = desk.lanes[id]!.box;
        return y + height;
      }),
    );
    expect(model.earlier).toHaveLength(2);
    for (const day of model.earlier) {
      const mark = node(desk, `d:${day.key}`)!;
      expect(mark.box.x).toBe(AXIS - SIZE.day.width / 2);
      expect(mark.box.y).toBeGreaterThan(bottom);
      bottom = mark.box.y + mark.box.height;
      for (const entry of day.entries) {
        const { id } = entry;
        const folded = entry.kind !== "address";
        const row = node(desk, folded ? `c:${id}` : `t:${id}`)!;
        expect(row.box.y).toBeGreaterThan(bottom);
        bottom = row.box.y + row.box.height;
        if (folded) expect(stopOf(desk, `s:${id}`)!.activate).toEqual({ kind: "open", search: id });
      }
    }
  });

  it("draws only day marks and folded lines when the trail has no open search", () => {
    const model = fixture.home(fixture.earlierWire());
    const desk = laid(model, { open: [], lead: null });
    expect(model.today.entries).toEqual([]);
    expect(desk.nodes.map(({ kind, id }) => [kind, id])).toEqual(
      model.earlier.flatMap((day) => [
        ["day", `d:${day.key}`],
        ...day.entries.map(({ id }) => ["folded", `c:${id}`]),
      ]),
    );
  });

  it.each([null, "q-payments", "q-raycast", "q-compare"])(
    "only draws the search named in view.open as a tree: %s",
    (open) => {
      const model = fixture.today();
      const desk = laid(model, { lead: "q-payments", open: open === null ? [] : [open] });
      expect(desk.nodes.filter((entry) => entry.kind === "request").map(({ id }) => id)).toEqual(
        open === null ? [] : [`s:${open}`],
      );
      expect(desk.nodes.filter((entry) => entry.kind === "folded").map(({ id }) => id)).toEqual(
        searches(model)
          .filter(({ id }) => id !== open)
          .map(({ id }) => `c:${id}`),
      );
    },
  );

  it("shows the main sections, then a quiet more that shows the rest in place", () => {
    const large = fixture.home([fixture.large()]);
    const desk = laid(large);
    const sections = desk.nodes.filter((one) => one.kind === "section" && !one.action);
    expect(sections.length).toBeLessThanOrEqual(12);
    expect(sections.length).toBeGreaterThanOrEqual(10);
    const more = node(desk, "p:q-stripe/0/more") as Extract<HomeNode, { kind: "more" }>;
    expect(more.count).toBe(20);
    expect(stopOf(desk, more.id)!.activate).toEqual({ kind: "more", key: "q-stripe/0" });
    const all = laid(large, { expanded: new Set(["q-stripe/0"]) });
    expect(all.nodes.filter((one) => one.kind === "section" && !one.action)).toHaveLength(
      sections.length + 20,
    );
    expect((node(all, "p:q-stripe/0/more") as Extract<HomeNode, { kind: "more" }>).count).toBe(0);
  });

  it("shows a menu's first children, and the rest it holds behind its more", () => {
    const shown = new Set(["q-payments/developers"]);
    const desk = laid(fixture.today(), { lead: "q-payments", shown });
    const children = desk.nodes.filter((one) =>
      one.id.startsWith("i:q-payments/developers/developers"),
    );
    expect(children).toHaveLength(MENU_FIRST);
    expect(stopOf(desk, "i:q-payments/developers/more")!.activate).toEqual({
      kind: "menuAll",
      search: "q-payments",
      row: "developers",
    });
    const all = laid(fixture.today(), {
      lead: "q-payments",
      shown: new Set([...shown, "q-payments/developers/all"]),
    });
    expect(
      all.nodes.filter((one) => one.id.startsWith("i:q-payments/developers/developers")).length,
    ).toBeGreaterThan(MENU_FIRST);
  });

  it("draws a section being read with a working line and one refused with a refused line", () => {
    const read = (state: "waiting" | "refused") =>
      laid(
        fixture.home(
          [
            mapEntries(fixture.large(), (one) =>
              one.id === "documentation" ? { ...one, read: null } : one,
            ),
          ],
          {
            unfolded: new Set(["q-stripe/documentation"]),
            ...(state === "waiting"
              ? { waiting: new Set(["q-stripe/documentation"]) }
              : { refused: new Map([["q-stripe/documentation", "blocked" as const]]) }),
          },
        ),
      );
    const line = (desk: Laid) =>
      desk.nodes
        .flatMap((one) => (one.kind === "lines" ? one.lines : []))
        .find((one) => one.to === "p:q-stripe/0/documentation")!;
    expect(line(read("waiting")).state).toBe("reading");
    expect(line(read("refused")).state).toBe("refused");
  });

  it("walks the tree with the arrows", () => {
    const desk = laid(fixture.largeOpen());
    const moves = (id: string) => stopOf(desk, id)!.moves;
    expect(moves("s:q-stripe").right).toBe("r:q-stripe");
    expect(moves("r:q-stripe")).toMatchObject({ left: "s:q-stripe", right: "p:q-stripe/0" });
    expect(moves("p:q-stripe/0")).toMatchObject({
      left: "r:q-stripe",
      right: "p:q-stripe/0/payments",
      down: "e:q-stripe/0/twitter",
    });
    expect(moves("e:q-stripe/0/twitter")).toMatchObject({
      up: "p:q-stripe/0",
      right: "e:q-stripe/0/git_hub",
      down: "a:q-stripe/0",
    });
    expect(moves("a:q-stripe/0")).toMatchObject({ up: "p:q-stripe/0", left: "r:q-stripe" });
    expect(moves("p:q-stripe/0/documentation").right).toBe("i:q-stripe/documentation/docs0");
    expect(moves("i:q-stripe/documentation/docs1")).toMatchObject({
      left: "p:q-stripe/0/documentation",
      up: "i:q-stripe/documentation/docs0",
      down: "i:q-stripe/documentation/docs2",
    });
  });

  it("goes down from the newest request to the next folded request and back up", () => {
    const desk = laid(fixture.home([fixture.large(), fixture.raycast()]));
    expect(stopOf(desk, "s:q-stripe")!.moves.down).toBe("s:q-raycast");
    expect(stopOf(desk, "s:q-raycast")!.moves.up).toBe("s:q-stripe");
  });

  it("starts the keyboard on the asked section, or the marked one on return", () => {
    expect(laid(fixture.largeOpen()).first).toBe("p:q-stripe/0/pricing");
    const marked = laid(fixture.today(), {
      lead: "q-payments",
      marked: { search: "q-payments", entry: "developers" },
    });
    expect(marked.first).toBe("p:q-payments/0/developers");
  });

  it("stays a bounded size with a full desk", () => {
    const desk = laid(fixture.fullDesk(), { open: searches(fixture.fullDesk()).map((s) => s.id) });
    expect(desk.nodes.length).toBeLessThan(600);
    expect(desk.stops.length).toBeLessThan(600);
  });
});

describe("the folded column", () => {
  const stacked = (model: HomeModel, stackFoot: number, open = false) =>
    layout([model.today, ...model.earlier], model.today.key, {
      expanded: new Set(open ? [FOLDED_STACK] : []),
      shown: new Set(),
      open: [],
      lead: null,
      marked: null,
      stackFoot,
    });
  const model = fixture.home(fixture.earlierWire());
  const all = entries(model).length;
  const chips = (desk: Laid) => desk.nodes.filter((one) => one.kind === "folded");
  const mores = (desk: Laid) =>
    desk.nodes.filter((one): one is Extract<HomeNode, { kind: "more" }> => one.kind === "more");

  it("stops where it would pass the foot of the room and counts the rest", () => {
    const desk = stacked(model, 200);
    const shown = chips(desk);
    const [more] = mores(desk);
    expect(shown.length).toBeGreaterThan(0);
    expect(shown.length).toBeLessThan(all);
    expect(more?.count).toBe(all - shown.length);
    expect(more!.box.y + more!.box.height).toBeLessThanOrEqual(200);
    const stop = desk.stops.find((one) => one.id === more!.id);
    expect(stop?.activate).toEqual({ kind: "more", key: FOLDED_STACK });
    const lane = Object.values(desk.lanes).find((one) => one.nodes.includes(more!.id));
    expect(lane!.box.y + lane!.box.height).toBe(more!.box.y + more!.box.height);
    expect(desk.nodes.filter((one) => one.kind === "day").every((day) => day.box.y < 200)).toBe(
      true,
    );
  });

  it("shows every one, and a way back, once asked", () => {
    const desk = stacked(model, 200, true);
    expect(chips(desk)).toHaveLength(all);
    expect(mores(desk).map((one) => one.count)).toEqual([0]);
  });

  it("keeps all of them while the room holds them", () => {
    const desk = stacked(model, 100_000);
    expect(chips(desk)).toHaveLength(all);
    expect(mores(desk)).toEqual([]);
  });

  it("stops at the foot of the room under an open search held where it stands", () => {
    const full = fixture.fullDesk();
    const [lead] = searches(full);
    assert(lead);
    const view = (stackFoot: number) =>
      layout([full.today, ...full.earlier], full.today.key, {
        expanded: new Set(),
        shown: new Set(),
        open: [lead.id],
        lead: lead.id,
        marked: null,
        stackFoot,
        placement: (thing) =>
          "search" in thing && thing.search === lead.id ? { x: 0, y: 0 } : undefined,
      });
    const open = view(100_000).lanes[lead.id]!.box;
    const foot = open.y + open.height + 240;
    const desk = view(foot);
    const shown = chips(desk);
    const more = mores(desk).find((one) => one.id.startsWith("stack:"));
    const rows = desk.nodes.filter((one) => one.kind === "folded" || one.kind === "address");
    expect(shown.length).toBeGreaterThan(0);
    expect(rows.every((one) => one.box.y >= open.y + open.height)).toBe(true);
    expect(more?.count).toBe(entries(full).length - 1 - rows.length);
    expect(more!.box.y + more!.box.height).toBeLessThanOrEqual(foot);
  });

  it("always keeps the first one", () => {
    const desk = stacked(model, 1);
    expect(chips(desk)).toHaveLength(1);
    expect(mores(desk)[0]?.count).toBe(all - 1);
  });
});
