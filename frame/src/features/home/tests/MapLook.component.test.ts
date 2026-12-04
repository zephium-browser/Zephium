import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { cleanup, render } from "vitest-browser-svelte";
import "$styles/global.css";
import { fromSnapshot, loadMaps, type MapSearch } from "$domain/home";
import type { HomeSearchV1_Serialize, IconRef, MapChange_Serialize } from "$shared/ipc/bindings";
import { snapshot } from "$shared/testing/home-wire";
import { MapHost } from "../lib/map/host.svelte";
import MapLookStage from "./MapLookStage.svelte";

/*
 * Real maps as native read them: results recorded once from mainstream sites,
 * each page read cookieless by the map's own reader, with its real picture
 * and icon. The recording and its shots sit beside the dependencies, outside
 * the tree; with none there, these looks have nothing to draw and pass.
 */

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
    engine: "google",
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
  return { ...search, destinations };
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
