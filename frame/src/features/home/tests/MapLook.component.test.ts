import { afterEach, expect, test, vi } from "vitest";
import { commands, page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import { fromSnapshot, loadMaps, type MapSearch, type Opened } from "$domain/home";
import type {
  HomeSearchV1_Serialize,
  IconRef,
  MapChange_Serialize,
  MapNetwork,
} from "$shared/ipc/bindings";
import { snapshot } from "$shared/testing/home-wire";
import { MapHost } from "../lib/map/host.svelte";
import MapLookStage from "./MapLookStage.svelte";

/*
 * Real maps as native read them: results recorded once from mainstream sites,
 * each page read cookieless by the map's own reader, with its real picture
 * and icon. The recording and its shots sit beside the dependencies, outside
 * the tree; with none there, these looks have nothing to draw and pass.
 */

declare module "vitest/browser" {
  interface BrowserCommands {
    webkitFootprint: () => Promise<import("$shared/testing/webkit-footprint").WebKitFootprint>;
  }
}

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ workReleaseMemory: async () => true, homeMapGlance: async () => null });
});

const domain = await loadMaps();
domain.start();
const ROOT = "/node_modules/.map-look";
const shots = "../../../../node_modules/.map-look/shots";

type Recorded = {
  changes: MapChange_Serialize[];
  media: Record<string, { url: string | null; picture: string | null }>;
};

const icons = new Map<string, ImageData | null>();

async function loadIcon(host: string): Promise<ImageData | null> {
  if (icons.has(host)) return icons.get(host)!;
  const image = new Image();
  image.src = `${ROOT}/icons/${host}.png`;
  const ok = await image.decode().then(
    () => true,
    () => false,
  );
  let data: ImageData | null = null;
  if (ok) {
    const canvas = document.createElement("canvas");
    canvas.width = 32;
    canvas.height = 32;
    const context = canvas.getContext("2d")!;
    context.drawImage(image, 0, 0, 32, 32);
    data = context.getImageData(0, 0, 32, 32);
  }
  icons.set(host, data);
  return data;
}

const exists = async (path: string) =>
  fetch(path, { method: "HEAD" }).then(
    (reply) => reply.ok && (reply.headers.get("content-type") ?? "").startsWith("image"),
    () => false,
  );

const KINDS: Record<string, HomeSearchV1_Serialize["kind"]> = {
  nvidia: "place",
  "4090-vs-5090": "compare",
};

/** The profiles DuckDuckGo's own results page listed beside the site, as captured. */
const SOCIAL: Record<string, MapNetwork[]> = {
  nvidia: ["twitter", "instagram", "facebook", "you_tube"],
};

async function scene(
  name: string,
  text: string,
  kind: HomeSearchV1_Serialize["kind"] = KINDS[name] ?? "other",
): Promise<MapSearch | null> {
  const reply = await fetch(`${ROOT}/${name}.rec.json`).catch(() => null);
  if (!reply?.ok) return null;
  const recorded = (await reply.json()) as Recorded;
  const changes = recorded.changes.filter(
    (one) => one.type !== "place" && one.type !== "place_failed",
  );
  const wire: HomeSearchV1_Serialize = {
    id: `q-${name}`,
    text,
    at_ms: Date.now() - 120_000,
    kind,
    engine: "duckduckgo",
    results_open: false,
    map: { id: `map-${name}`, seq: changes.at(-1)?.seq ?? null, live: false, changes },
    pages: [],
    destinations: null,
  };
  const model = fromSnapshot(snapshot([wire]));
  const search = model.today.entries[0];
  if (search?.kind !== "map") return null;
  const destinations = await Promise.all(
    search.destinations.map(async (one) => {
      const path = `${ROOT}/${name}/${one.id}.jpg`;
      await loadIcon(one.host);
      return {
        ...one,
        icon: { origin: one.host, revision: "1" },
        picture: (await exists(path)) ? path : null,
      };
    }),
  );
  const results = `${ROOT}/${name}/results.jpg`;
  return {
    ...search,
    engine: "duckduckgo",
    destinations,
    results: { ...search.results, picture: (await exists(results)) ? results : null },
    social: search.lead ? (SOCIAL[name] ?? search.social) : [],
  };
}

const icon = (ref: IconRef | null) => (ref ? (icons.get(ref.origin) ?? null) : null);

afterEach(() => {
  cleanup();
  document.documentElement.dataset.theme = "dark";
});

async function stage(search: MapSearch, theme: string, width: number, height: number) {
  await page.viewport(width, height);
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.material = "none";
  const host = new MapHost({
    entries: () => [search],
    intent: () => {},
    canAsk: () => true,
    domain,
  });
  render(MapLookStage, { host, search, icon });
  await expect.poll(() => document.querySelectorAll(".map-piece").length).toBeGreaterThan(2);
  await new Promise((done) => setTimeout(done, 900));
  return host;
}

const SCENES = [
  ["nvidia", "nvidia"],
  ["4090-vs-5090", "4090 vs 5090"],
  ["run-a-local-llm", "run a local llm"],
  ["svelte-5-runes", "svelte 5 runes"],
  ["best-espresso-machine", "best espresso machine"],
  ["warsaw-to-yerevan-flights", "warsaw to yerevan flights"],
] as const;

const SIZES = [
  ["light", 1200, 800],
  ["dark", 1200, 800],
  ["light", 1680, 1050],
] as const;

for (const [name, text] of SCENES)
  for (const [theme, width, height] of SIZES)
    test(`Map ${name} at rest, ${theme}, ${width}`, async () => {
      const search = await scene(name, text);
      if (!search) return;
      await stage(search, theme, width, height);
      await page.screenshot({ path: `${shots}/${name}-${theme}-${width}.png` });
    });

for (const [name, text] of SCENES.slice(1, 3))
  test(`Map ${name} with a card shown`, async () => {
    const search = await scene(name, text);
    if (!search) return;
    const host = await stage(search, "light", 1200, 800);
    const second = search.destinations[1]!;
    host.show(search.id, second.id);
    await new Promise((done) => setTimeout(done, 600));
    await page.screenshot({ path: `${shots}/${name}-card-light-1200.png` });
  });

test("A spread page at rest, light, 1200", async () => {
  const search = await scene("run-a-local-llm", "Running LLMs locally", "spread");
  if (!search) return;
  await stage(search, "light", 1200, 800);
  await page.screenshot({ path: `${shots}/spread-light-1200.png` });
});

/** The path someone took from "svelte 5 runes": the docs and the repository from the official page, a video from a guide. */
async function walked(): Promise<MapSearch | null> {
  const search = await scene("svelte-5-runes", "svelte 5 runes");
  if (!search) return null;
  const by = (host: string) => search.destinations.find((one) => one.host === host)!;
  const page = (
    id: string,
    title: string,
    host: string,
    picture: string | null,
    from: string | null,
    parent: string | null,
    tab: string | null = null,
  ): Opened => ({
    id,
    title,
    host,
    tab,
    from: from ? { kind: "destination", id: from, sub: null } : null,
    parent,
    icon: { origin: host, revision: "1" },
    picture,
  });
  const svelte = by("svelte.dev");
  const guide = by("fullstacksveltekit.com");
  const video = by("www.youtube.com");
  await Promise.all(["svelte.dev", "github.com"].map(loadIcon));
  return {
    ...search,
    pages: [
      page("a", svelte.title, svelte.host, svelte.picture, svelte.id, null, "t1"),
      page("b", "$state • Svelte Docs", "svelte.dev", `${ROOT}/path/state.jpg`, null, "a", "t2"),
      page(
        "c",
        "sveltejs/svelte: web development for the rest of us",
        "github.com",
        `${ROOT}/path/github.jpg`,
        null,
        "a",
      ),
      page("d", guide.title, guide.host, guide.picture, guide.id, null),
      page("e", video.title, video.host, video.picture, null, "d"),
    ],
  };
}

for (const [theme, width, height] of SIZES)
  test(`The path from a search, ${theme}, ${width}`, async () => {
    const search = await walked();
    if (!search) return;
    await stage(search, theme, width, height);
    expect(document.querySelectorAll('[data-piece^="p:"]')).toHaveLength(5);
    await page.screenshot({ path: `${shots}/path-${theme}-${width}.png` });
  });

test("The path with its results brought back, light, 1200", async () => {
  const search = await walked();
  if (!search) return;
  const host = await stage(search, "light", 1200, 800);
  host.showResults(search.id, true);
  await new Promise((done) => setTimeout(done, 900));
  await page.screenshot({ path: `${shots}/path-results-light-1200.png` });
});

/**
 * What a session of ten searches costs WebKit: the footprint at rest before
 * any map, with one map drawn, after ten drawn one after another (each let go
 * as the next arrives, as a folded map is), and with the last one's path.
 * Run alone in a fresh browser and read node_modules/.cache/map-cost.json:
 *
 *   VITE_MAP_COST=1 pnpm vitest run --project component MapLook -t "maps cost"
 */
test.skipIf(!import.meta.env.VITE_MAP_COST)(
  "Ten searches: what the maps cost at rest",
  async () => {
    const rest = (ms: number) => new Promise((done) => setTimeout(done, ms));
    const footprint = async () => {
      await rest(2500);
      const { processes } = await commands.webkitFootprint();
      return processes.map(({ name, mb }) => ({ name, mb }));
    };
    await page.viewport(1440, 900);
    const before = await footprint();
    const searches = (
      await Promise.all([
        ...SCENES.map(([name, text]) => scene(name, text)),
        ...SCENES.slice(0, 4).map(([name, text]) =>
          scene(name, text).then((one) => (one ? { ...one, id: `${one.id}-again` } : one)),
        ),
      ])
    ).filter((one): one is MapSearch => !!one);
    let one: MapSearch | null = null;
    for (const search of searches) {
      await stage(search, "light", 1440, 900);
      if (!one) one = search;
      cleanup();
    }
    if (!one) return;
    await stage(one, "light", 1440, 900);
    const single = await footprint();
    cleanup();
    const path = await walked();
    if (path) await stage(path, "light", 1440, 900);
    const after = await footprint();
    cleanup();
    const released = await footprint();
    await commands.writeFile(
      "./node_modules/.cache/map-cost.json",
      JSON.stringify({ searches: searches.length, before, single, after, released }, null, 1),
    );
  },
  180_000,
);
