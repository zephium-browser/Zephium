import { afterEach, expect, test, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "$styles/global.css";
import { fromSnapshot, loadMaps, type MapSearch } from "$domain/home";
import { snapshot } from "$shared/testing/home-wire";
import { glanced, mapSearchWire, TIDES } from "$shared/testing/map-wire";
import DestinationCard from "../components/map/DestinationCard.svelte";
import type { HomeIntent } from "../lib/intent";
import { MapHost } from "../lib/map/host.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({});
});

const domain = await loadMaps();
domain.start();

let target: HTMLElement | null = null;
afterEach(() => target?.remove());

const search = fromSnapshot(
  snapshot([
    mapSearchWire({
      list: TIDES,
      glances: [
        glanced(3, "britannica", {
          text: "Tide, any of the cyclic deformations of one astronomical body.",
          published: "2026-03-04",
          author: "The Editors",
          facts: [
            { kind: "rating", tenths: 46, count: 1200 },
            { kind: "price", amount: "4.99", currency: "USD" },
          ],
        }),
      ],
    }),
  ]),
).today.entries[0] as MapSearch;
const destination = (id: string) => search.destinations.find((one) => one.id === id)!;

function host(asking = false) {
  const intents: HomeIntent[] = [];
  const held = new MapHost({
    entries: () => [search],
    intent: (intent) => intents.push(intent),
    canAsk: () => asking,
    domain,
  });
  return { held, intents };
}

function place(id: string, asking = false, shape: Partial<MapSearch["destinations"][number]> = {}) {
  target = document.body.appendChild(document.createElement("div"));
  target.style.position = "relative";
  const { held, intents } = host(asking);
  const start = performance.now();
  const card = mount(DestinationCard, {
    target,
    props: {
      host: held,
      search,
      destination: { ...destination(id), ...shape },
      x: 0,
      y: 0,
      side: "right",
      icon: () => null,
    },
  });
  flushSync();
  const took = performance.now() - start;
  return { card, took, intents, element: target.querySelector<HTMLElement>(".card")! };
}

test("the card says what the glance knows, its facts and how to act", () => {
  const { element, intents } = place("britannica");
  expect(element.querySelector(".title")!.textContent).toBe("Tide | Definition, causes and types");
  expect(element.querySelector(".text")!.textContent).toContain("cyclic deformations");
  expect(element.querySelector(".caption")).toBeNull();
  const facts = [...element.querySelectorAll("dt")].map((one) => one.textContent);
  expect(facts).toHaveLength(3);
  const actions = [...element.querySelectorAll(".actions button")];
  expect(actions).toHaveLength(3);
  actions[0]!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(intents).toEqual([
    { kind: "destination", search: search.id, id: "britannica", background: false },
  ]);
});

test("without a glance the results page's words stand, said to be from there", () => {
  const { element } = place("britannica", false, { glance: { failed: "unreadable" } });
  expect(element.querySelector(".text")!.textContent).toContain("one astronomical body");
  expect(element.querySelector(".caption")!.textContent).toBe("From the results page");
});

test("the picture slot stands only where a picture exists, over a quiet wash until it loads, never a letter", () => {
  const bare = place("britannica", false, { card: null, picture: null }).element;
  expect(bare.querySelector(".picture")).toBeNull();
  expect(bare.firstElementChild?.classList.contains("title")).toBe(true);
  target?.remove();
  const pictured = place("britannica", false, { picture: "zephium-image://britannica" }).element;
  const slot = pictured.querySelector(".picture")!;
  expect(slot.querySelector(".wash")).not.toBeNull();
  expect(slot.querySelector(".wash")!.textContent).toBe("");
  expect(slot.querySelector("img:not(.shown)")).not.toBeNull();
});

test("Ask shows only when the agent can be asked", () => {
  expect(place("nasa", true).element.querySelectorAll(".actions button")).toHaveLength(4);
});

test("the card renders inside its budget", () => {
  const runs: number[] = [];
  for (let n = 0; n < 12; n++) {
    const { card, took } = place(n % 2 ? "britannica" : "noaa");
    runs.push(took);
    unmount(card);
    target?.remove();
  }
  const warm = runs.slice(2).sort((a, b) => a - b);
  const median = warm[Math.floor(warm.length / 2)]!;
  expect(median).toBeLessThanOrEqual(8);
});
