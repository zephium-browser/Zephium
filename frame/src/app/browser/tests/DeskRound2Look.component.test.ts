import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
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
  native.home = null;
  native.searches = [];
  document.documentElement.dataset.theme = "dark";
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

const minute = 60_000;
const QUERIES = ["rust vs c++ performance", "linear changelog", "how tides work"];
function searches(): Wire[] {
  const base = Date.now() - 45 * minute;
  return QUERIES.map((text, n) =>
    mapSearchWire({
      id: `q-${n}`,
      text,
      at: base + n * 10 * minute,
      list:
        n === QUERIES.length - 1
          ? TIDES
          : Array.from({ length: 5 }, (_, k) =>
              dest(`d${n}${k}`, k, { title: `${text}, result ${k + 1}` }),
            ),
    }),
  ).reverse();
}

let projected = 3100;
async function openDesk(wires: Wire[]) {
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
  projectDesk(++projected, desk.id, profile, space);
  const screen = render(Shell);
  await expect
    .poll(() => document.querySelector("[data-desk-field] [role='combobox']"), { timeout: 10_000 })
    .not.toBeNull();
  if (wires.length)
    await expect
      .poll(() => document.querySelectorAll(".work-canvas .map-piece").length, { timeout: 10_000 })
      .toBeGreaterThan(3);
  await settle(1800);
  return screen;
}

const SHOTS = "../../../../../target/desk-r2";
const settle = (ms: number) => new Promise((done) => setTimeout(done, ms));
async function look(theme: string, width: number, height: number) {
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.material = "none";
  await page.viewport(width, height);
}

for (const theme of ["dark", "light"])
  for (const [width, height] of [
    [1200, 800],
    [1680, 1000],
  ] as const) {
    test(`round 2 desk look, ${theme}, ${width}`, async () => {
      await look(theme, width, height);
      const empty = await openDesk([]);
      await page.screenshot({ path: `${SHOTS}/empty-${theme}-${width}.png` });
      empty.unmount();
      disposeDeskShell();
      favicons.dispose();

      const screen = await openDesk(searches());
      await page.screenshot({ path: `${SHOTS}/map-${theme}-${width}.png` });
      const field = document.querySelector<HTMLElement>("[data-desk-field] [role='combobox']")!;
      field.focus();
      await settle(400);
      await page.screenshot({ path: `${SHOTS}/field-search-${theme}-${width}.png` });
      await userEvent.keyboard("{Tab}");
      await settle(500);
      await page.screenshot({ path: `${SHOTS}/field-agent-${theme}-${width}.png` });
      await userEvent.keyboard("Compare the tide tables");
      await settle(300);
      await page.screenshot({ path: `${SHOTS}/field-agent-text-${theme}-${width}.png` });
      const add = document.querySelector<HTMLElement>("[data-island] button[aria-label^='Add']");
      add?.click();
      await settle(500);
      await page.screenshot({ path: `${SHOTS}/island-add-${theme}-${width}.png` });
      await userEvent.keyboard("{Escape}");
      document.querySelector<HTMLElement>("[data-island] button[aria-label='Voice']")?.click();
      await settle(500);
      await page.screenshot({ path: `${SHOTS}/island-voice-${theme}-${width}.png` });
      await userEvent.keyboard("{Escape}");
      await userEvent.hover(document.querySelector<HTMLElement>("[data-work-zoom-slot]")!);
      await settle(400);
      await page.screenshot({ path: `${SHOTS}/island-zoom-${theme}-${width}.png` });
      screen.unmount();
    }, 90_000);
  }
