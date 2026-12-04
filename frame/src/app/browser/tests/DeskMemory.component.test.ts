import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { HomeDeskV1, WorkEnvironmentSnapshot } from "$shared/ipc/bindings";
import { favicons } from "$domain/favicons";
import { emitNativeEvent } from "$shared/testing/native-events";
import { mapSearchWire, TIDES, dest } from "$shared/testing/map-wire";
import { picturedWire } from "$shared/testing/home-pictures";
import type { Wire } from "$shared/testing/home-wire";
import Shell from "../Shell.svelte";
import { disposeDeskShell, initDeskShell, projectDesk } from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

const profile = "profile-a";
const space = "space-a";
const native = vi.hoisted(() => ({
  home: null as HomeDeskV1 | null,
  searches: [] as Wire[],
  call: null as null | ((...args: never[]) => unknown),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$domain/home/model", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  fitPicture: (value: unknown) =>
    typeof value === "string" && value.startsWith("data:image/jpeg;base64,") ? value : null,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockDeskBindings } = await import("./desk-workspace-mocks");
  const { snapshot } = await import("$shared/testing/home-wire");
  return mockDeskBindings({
    chromeModal: async () => {},
    homeSnapshot: async () => ({ ...snapshot(native.searches), desk: native.home }),
    workCall: (async (...args: never[]) => native.call!(...args)) as never,
  });
});

afterEach(() => {
  disposeDeskShell();
  favicons.dispose();
});

const desk: WorkEnvironmentSnapshot = {
  version: 1,
  id: "desk",
  profile,
  space,
  title: "Research",
  lifecycle: "active",
  revision: "1",
  areas: [],
  elements: [],
  view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
};

const frame = () => new Promise((done) => requestAnimationFrame(() => done(null)));
const settle = (ms: number) => new Promise((done) => setTimeout(done, ms));
const pane = () => document.querySelector<HTMLElement>(".work-canvas .svelte-flow__pane")!;
async function scroll(dx: number, dy: number, steps = 24) {
  for (let step = 0; step < steps; step++) {
    pane().dispatchEvent(
      new WheelEvent("wheel", {
        deltaX: dx / steps,
        deltaY: dy / steps,
        bubbles: true,
        cancelable: true,
      }),
    );
    await frame();
  }
}

/** What the desk holds in the page: nodes, those drawn in full, elements, and decoded picture pixels. */
function count() {
  const root = document.querySelector(".work-canvas")!;
  const nodes = [...root.querySelectorAll<HTMLElement>(".svelte-flow__node")];
  const drawn = nodes.filter(
    (node) => !node.querySelector(":scope > .unseen, .node-root > .unseen"),
  );
  const images = [...root.querySelectorAll("img")].filter((image) => image.complete);
  const pixels =
    images.reduce((sum, image) => sum + image.naturalWidth * image.naturalHeight, 0) +
    [...root.querySelectorAll("canvas")].reduce((sum, one) => sum + one.width * one.height, 0);
  return {
    nodes: nodes.length,
    drawn: drawn.length,
    elements: root.querySelectorAll("*").length,
    images: images.length,
    pixels,
  };
}

test("panning far across a large desk lets go of what is out of reach, and draws it again on return", async () => {
  await page.viewport(1440, 900);
  const base = Date.now() - 6 * 60 * 60_000;
  const wires = Array.from({ length: 24 }, (_, n) =>
    mapSearchWire({
      id: `q-${n}`,
      text: n === 23 ? "how tides work" : `research question ${n + 1}`,
      at: base + n * 10 * 60_000,
      list:
        n === 23
          ? TIDES
          : Array.from({ length: 6 }, (_, k) =>
              dest(`d${n}-${k}`, k, { title: `Question ${n + 1}, result ${k + 1}` }),
            ),
    }),
  ).reverse();
  const held = picturedWire(wires);
  native.searches = held.wires;
  native.home = {
    id: desk.id,
    pages: [],
    pictures_dropped: false,
    held: 0,
    unreadable: 0,
    assets: [],
  };
  native.call = mockDeskEnvironment(desk) as never;
  await initDeskShell();
  await favicons.init();
  emitNativeEvent("favicons", { surface: "chrome", profile_id: profile, entries: held.icons });
  projectDesk(4100, desk.id, profile, space);
  const screen = await render(Shell);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .map-piece").length, { timeout: 10_000 })
    .toBeGreaterThan(3);
  await settle(1800);
  const before = count();

  await scroll(0, 40_000);
  await settle(800);
  const away = count();

  await scroll(0, -40_000);
  await settle(1200);
  const back = count();

  expect(away.nodes).toBe(before.nodes);
  expect(before.drawn).toBeGreaterThan(0);
  expect(away.drawn).toBe(0);
  expect(before.pixels).toBeGreaterThan(0);
  expect(away.pixels).toBe(0);
  expect(away.elements).toBeLessThan(before.elements);
  expect(back.drawn).toBeGreaterThanOrEqual(before.drawn);
  screen.unmount();
}, 90_000);
