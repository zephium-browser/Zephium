import { expect, test, vi } from "vitest";
import { commands } from "vitest/browser";
import type {
  HomeMapV1_Serialize,
  HomeSearchV1_Serialize,
  HomeSnapshotV1_Serialize,
  MapChange_Serialize,
} from "$shared/ipc/bindings";
import { snapshot } from "$shared/testing/home-wire";
import { model, type Local } from "../admit";
import { HomeFeed } from "../feed";

/*
 * What Home holds for a session of ten searches, as the feed and its display
 * model keep them: the maps native recorded from mainstream sites, one open
 * and nine folded. Folded maps arrive light, as `Folded::light` sends them. Run alone, with the recordings beside the dependencies:
 *
 *   VITE_MAP_COST=1 pnpm vitest run --project component FeedCost
 */

declare module "vitest/browser" {
  interface BrowserCommands {
    webkitFootprint: () => Promise<import("$shared/testing/webkit-footprint").WebKitFootprint>;
  }
}

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

const ROOT = "/node_modules/.map-look";
const SCENES = [
  ["nvidia", "nvidia", "place"],
  ["4090-vs-5090", "4090 vs 5090", "compare"],
  ["run-a-local-llm", "run a local llm", "other"],
  ["svelte-5-runes", "svelte 5 runes", "other"],
  ["best-espresso-machine", "best espresso machine", "other"],
  ["warsaw-to-yerevan-flights", "warsaw to yerevan flights", "other"],
] as const;

async function wires(): Promise<HomeSearchV1_Serialize[] | null> {
  const recorded = await Promise.all(
    SCENES.map(async ([name]) => {
      const reply = await fetch(`${ROOT}/${name}.rec.json`).catch(() => null);
      return reply?.ok ? ((await reply.json()) as { changes: MapChange_Serialize[] }) : null;
    }),
  );
  if (recorded.some((one) => !one)) return null;
  const all = [...SCENES, ...SCENES.slice(0, 4)];
  return all.map(([name, text, kind], index) => {
    const changes = recorded[SCENES.findIndex((one) => one[0] === name)]!.changes;
    return {
      id: `q-${index}`,
      text,
      at_ms: Date.now() - (all.length - index) * 60_000,
      kind,
      engine: "duckduckgo",
      results_open: false,
      map: { id: `map-${index}`, seq: changes.at(-1)?.seq ?? null, live: false, changes },
      pages: [],
      destinations: null,
    } satisfies HomeSearchV1_Serialize;
  });
}

/** Native's folded form of a finished map, for the harness only. */
function lighten(changes: readonly MapChange_Serialize[]): MapChange_Serialize[] | null {
  const last = <T extends MapChange_Serialize["type"]>(type: T) =>
    changes.findLast((one) => one.type === type) as
      Extract<MapChange_Serialize, { type: T }> | undefined;
  const listed = last("destinations");
  if (!listed) return null;
  const kept = listed.destinations
    .filter((one, index) => index < 4 || one.official)
    .slice(0, 5)
    .map((one) => ({ ...one, snippet: null, subpages: [] }));
  const ids = new Set(kept.map((one) => one.id));
  const glances = new Map<string, MapChange_Serialize>();
  for (const one of changes)
    if (one.type === "glance" && ids.has(one.id))
      glances.set(one.id, {
        ...one,
        glance: {
          ...one.glance,
          text: null,
          published: null,
          author: null,
          facts: [],
          picture: false,
          social: [],
        },
      });
  const first = last("first_layer");
  const end = last("end");
  return [
    ...(first ? [{ ...first, social: [], also: [] }] : []),
    { ...listed, destinations: kept, more: false },
    ...glances.values(),
    ...(end ? [end] : []),
  ].sort((a, b) => a.seq - b.seq);
}

function view(search: HomeSearchV1_Serialize, light: boolean): HomeMapV1_Serialize {
  const map = search.map!;
  const held = light ? lighten(map.changes) : null;
  return held ? { ...map, light: true, changes: held } : map;
}

/** Every object and array reachable from `root`, counted once, and the strings they hold. */
function weigh(root: unknown) {
  const seen = new Set<object>();
  let objects = 0;
  let text = 0;
  const walk = (value: unknown) => {
    if (typeof value === "string") {
      text += value.length;
      return;
    }
    if (!value || typeof value !== "object" || seen.has(value)) return;
    seen.add(value);
    objects++;
    if (value instanceof Map)
      for (const [key, one] of value) {
        walk(key);
        walk(one);
      }
    else if (value instanceof Set) for (const one of value) walk(one);
    else for (const one of Object.values(value)) walk(one);
  };
  walk(root);
  return { objects, text };
}

const local: Local = {
  unfolded: new Set(),
  waiting: new Set(),
  refused: new Map(),
  tabs: new Map(),
};

test.skipIf(!import.meta.env.VITE_MAP_COST)("Ten searches: what Home holds", async () => {
  const searches = await wires();
  if (!searches) return;
  const domain = await import("../maps.svelte");
  domain.start();
  const read = (open: readonly string[]): Promise<HomeSnapshotV1_Serialize> =>
    Promise.resolve(
      snapshot(searches.map((one) => ({ ...one, map: view(one, !open.includes(one.id)) }))),
    );
  const map = async (search: string, _map: string, light: boolean) => {
    const one = searches.find((each) => each.id === search);
    return one ? view(one, light) : null;
  };
  const footprint = async () => {
    await new Promise((done) => setTimeout(done, 2500));
    const { processes } = await commands.webkitFootprint();
    return processes.find((one) => one.name === "WebContent")?.mb ?? 0;
  };
  const before = await footprint();
  const feed = new HomeFeed(
    { snapshot: read, map, onMap: async () => () => {}, onChanged: async () => () => {} },
    () => {},
  );
  feed.follow("profile-a", "space-a");
  await feed.start();
  await expect.poll(() => feed.state.searches.length).toBe(searches.length);
  const newest = searches.at(-1)!.id;
  feed.show([newest]);
  await expect.poll(() => feed.state.maps.get(newest)?.light).toBe(false);
  const drawn = model(feed.state.searches, feed.state.maps, local, Date.now(), null);
  const maps = [...feed.state.maps.values()];
  const result = {
    searches: searches.length,
    wire: JSON.stringify((await read([newest])).searches).length,
    feed: weigh(feed.state.maps),
    display: weigh(drawn),
    light: maps.filter((one) => one.light).length,
    destinations: maps.reduce((sum, map) => sum + (map.destinations?.length ?? 0), 0),
    glances: maps.reduce((sum, map) => sum + map.glances.size, 0),
    sections: maps.reduce(
      (sum, map) =>
        sum +
        map.places.reduce(
          (inner, place) => inner + (place?.kind === "place" ? place.place.sections.length : 0),
          0,
        ),
      0,
    ),
    webContentMb: { before, held: await footprint() },
  };
  await commands.writeFile("./node_modules/.cache/feed-cost.json", JSON.stringify(result, null, 1));
  feed.stop();
});
