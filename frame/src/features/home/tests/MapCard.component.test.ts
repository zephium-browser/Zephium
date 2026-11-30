import { afterEach, expect, test, vi } from "vitest";
import { flushSync, mount, unmount } from "svelte";
import "$styles/global.css";
import { fromSnapshot, loadMaps, type MapSearch } from "$domain/home";
import { snapshot } from "$shared/testing/home-wire";
import { glanced, mapSearchWire, TIDES } from "$shared/testing/map-wire";
import DestinationCard from "../components/map/DestinationCard.svelte";
import type { HomeIntent } from "../lib/intent";
import { MapHost } from "../lib/map/host.svelte";
import { automationWatch } from "$session/automation-watch.svelte";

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
  const actions = [...element.querySelectorAll<HTMLButtonElement>(".actions button")];
  expect(actions).toHaveLength(4);
  const open = actions.at(-1)!;
  expect(open.dataset.variant).toBe("primary");
  expect(open.getAttribute("aria-keyshortcuts")).toBe("Enter");
  const quiet = actions.slice(0, -1);
  expect(quiet.every((one) => one.classList.contains("icon-button"))).toBe(true);
  expect(quiet.map((one) => one.title)).toEqual([
    "Quick look (Space)",
    "Add to desk (A)",
    "Watch this (W)",
  ]);
  expect(quiet.map((one) => one.getAttribute("aria-label"))).toEqual([
    "Quick look",
    "Add to desk",
    "Watch this",
  ]);
  expect(open.classList.contains("ui-button")).toBe(true);
  expect(actions.every((one) => one.tabIndex === -1)).toBe(true);
  open.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(intents).toEqual([
    { kind: "destination", search: search.id, id: "britannica", background: false },
  ]);
});

test("a press on the card never takes focus from the node it stands for", () => {
  const { element } = place("britannica");
  const press = new PointerEvent("pointerdown", { bubbles: true, cancelable: true });
  element.querySelector(".actions button")!.dispatchEvent(press);
  expect(press.defaultPrevented).toBe(true);
});

test("while the page is read the summary's room is held, and the words land in it", async () => {
  const { element, card } = place("britannica", false, { glance: "reading", snippet: null });
  const summary = element.querySelector<HTMLElement>(".summary")!;
  expect(summary.getAttribute("aria-busy")).toBe("true");
  expect(summary.querySelectorAll(".lines i")).toHaveLength(3);
  const before = element.offsetHeight;
  unmount(card);
  target?.remove();
  const read = place("britannica", false, { glance: "reading", snippet: "Short." });
  const after = read.element.offsetHeight;
  expect(after).toBe(before);
});

test("without a glance the results page's words stand, said to be from there", () => {
  const { element } = place("britannica", false, { glance: { failed: "unreadable" } });
  expect(element.querySelector(".text")!.textContent).toContain("one astronomical body");
  expect(element.querySelector(".caption")!.textContent).toBe("From the results page");
});

test("the picture slot stands only where a picture exists, over a quiet wash until it loads, never a letter", () => {
  const bare = place("britannica", false, { card: null, picture: null }).element;
  expect(bare.querySelector(".picture")).toBeNull();
  expect(bare.firstElementChild?.classList.contains("head")).toBe(true);
  target?.remove();
  const pictured = place("britannica", false, { picture: "zephium-image://britannica" }).element;
  const slot = pictured.querySelector(".picture")!;
  expect(slot.querySelector(".wash")).not.toBeNull();
  expect(slot.querySelector(".wash")!.textContent).toBe("");
  expect(slot.querySelector("img:not(.shown)")).not.toBeNull();
});

test("a small picture sits whole on the wash and a tall one shows its top", async () => {
  const small = document.createElement("canvas");
  small.width = 64;
  small.height = 64;
  const tall = document.createElement("canvas");
  tall.width = 400;
  tall.height = 900;
  for (const [canvas, fit] of [
    [small, "whole"],
    [tall, "tall"],
  ] as const) {
    const { element } = place("britannica", false, { card: null, picture: canvas.toDataURL() });
    await expect.poll(() => element.querySelector<HTMLElement>(".picture")!.dataset.fit).toBe(fit);
    expect(element.querySelector("img.shown")).not.toBeNull();
    target?.remove();
  }
});

test("the actions stand on one row, Open at the end, even at the narrowest card", () => {
  for (const width of [240, 320]) {
    target?.remove();
    target = document.body.appendChild(document.createElement("div"));
    const card = mount(DestinationCard, {
      target,
      props: {
        host: host(true).held,
        search,
        destination: destination("nasa"),
        x: 0,
        y: 0,
        width,
        side: "right",
        icon: () => null,
      },
    });
    flushSync();
    const row = target.querySelector<HTMLElement>(".actions")!;
    const buttons = [...row.querySelectorAll("button")];
    expect(buttons).toHaveLength(5);
    const tops = new Set(buttons.map((one) => Math.round(one.getBoundingClientRect().top)));
    expect(tops.size).toBe(1);
    const open = buttons.at(-1)!.getBoundingClientRect();
    const box = target.querySelector(".card")!.getBoundingClientRect();
    expect(Math.round(box.right - open.right)).toBe(12);
    unmount(card);
  }
});

test("Ask shows only when the agent can be asked", () => {
  expect(place("nasa", true).element.querySelectorAll(".actions button")).toHaveLength(5);
});

test("Watch this hands the destination's site to Automations to review, never to run", () => {
  const { element, intents } = place("britannica");
  const watch = element.querySelector<HTMLButtonElement>('[aria-label="Watch this"]')!;
  watch.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  const asked = automationWatch.take();
  expect(asked?.url).toBe(`https://${destination("britannica").host}/`);
  expect(asked?.title).toBe(destination("britannica").title);
  expect(intents).toEqual([]);

  host().held.watch(search.id, "gone");
  expect(automationWatch.take()).toBeNull();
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
