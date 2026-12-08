import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type {
  FaviconEntry,
  HomeDeskV1,
  HomeMarkV1,
  IconRef,
  MapDestination,
  TabView,
  WorkEnvironmentSnapshot,
} from "$shared/ipc/bindings";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { favicons } from "$domain/favicons";
import { preferences } from "$domain/preferences";
import { emitNativeEvent } from "$shared/testing/native-events";
import { mapSearchWire, dest } from "$shared/testing/map-wire";
import { iconImage, picturedWire } from "$shared/testing/home-pictures";
import { opened, type Wire } from "$shared/testing/home-wire";
import * as tools from "$session/tools.svelte";
import Shell from "../Shell.svelte";
import { disposeDeskShell, initDeskShell } from "./desk-workspace-fixtures";
import { mockDeskEnvironment } from "./desk-workspace-mocks";

/*
 * The desk the lead looked at: a handful of DuckDuckGo searches, most with
 * results but no picture of their results page, one page opened from the
 * newest on a site with a dark icon, and the same search asked twice.
 */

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
    sidebarSetWidth: async () => {},
    settingGet: async (key: string) => (key === "home.mode" ? "home" : null),
    downloadCall: (async (_profile: string, call: { kind: string }) =>
      call.kind === "list"
        ? {
            kind: "page",
            cleanup: { running: false, error: null },
            entries: [
              {
                id: "d1",
                revision: "1",
                source_is_context: false,
                error: null,
                created_at: String(Math.floor(Date.now() / 1000) - 600),
                filename: "Samsung-T9-datasheet.pdf",
                source: "https://semiconductor.samsung.com",
                state: "completed",
                received: "2400000",
                total: "2400000",
              },
            ],
            next: null,
            supported: true,
          }
        : { kind: "applied" }) as never,
    deskCall: (async () => ({
      kind: "listed",
      desks: [
        {
          id: "desk",
          space: "space-a",
          title: "GPU AI & gaming guide",
          lifecycle: "active",
          revision: "1",
          name: "GPU AI & gaming guide",
          requests: [],
          touched_ms: String(Date.now()),
          opened_ms: String(Date.now()),
          searches: 8,
          pages: 6,
          pictures: 3,
          empty: false,
        },
      ],
      next: null,
      selected: "desk",
      held: 0,
    })) as never,
    homeSnapshot: async () => ({ ...snapshot(native.searches), desk: native.home }),
    workCall: (async (...args: never[]) => native.call!(...args)) as never,
  });
});

afterEach(() => {
  tools.close();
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
  title: "GPU AI & gaming guide",
  lifecycle: "active",
  revision: "1",
  areas: [],
  elements: [],
  view: { revision: "1", x: 0, y: 0, zoom_milli: 1000, placements: [] },
};

const ref = (host: string): IconRef => ({ origin: `https://${host}`, revision: "1" });

/** GitHub's own mark: a near-black disc, the cat cut out of it. */
function darkDisc(): ImageData {
  const canvas = document.createElement("canvas");
  canvas.width = 32;
  canvas.height = 32;
  const context = canvas.getContext("2d")!;
  context.fillStyle = "#0d1117";
  context.beginPath();
  context.arc(16, 16, 15, 0, Math.PI * 2);
  context.fill();
  context.globalCompositeOperation = "destination-out";
  context.beginPath();
  context.arc(16, 15, 7, 0, Math.PI * 2);
  context.fill();
  context.fillRect(12, 20, 8, 8);
  return context.getImageData(0, 0, 32, 32);
}

function rgba(image: ImageData): string {
  let binary = "";
  for (const byte of image.data) binary += String.fromCharCode(byte);
  return btoa(binary);
}

const minute = 60_000;
const BASE = Date.now() - 90 * minute;

type Hit = [id: string, host: string, title: string, site: string];
const hits = (list: Hit[]): MapDestination[] =>
  list.map(([id, host, title, site], rank) => dest(id, rank, { host, title, site }));

const SEARCHES: { id: string; text: string; list: Hit[]; pages?: Wire["pages"] }[] = [
  {
    id: "q-amazon",
    text: "amazon",
    list: [
      ["az", "amazon.com", "Amazon.com. Spend less. Smile more.", "Amazon"],
      ["azw", "en.wikipedia.org", "Amazon (company) - Wikipedia", "Wikipedia"],
      ["azn", "aboutamazon.com", "About Amazon", "About Amazon"],
      ["azr", "reuters.com", "Amazon shares rise on cloud growth", "Reuters"],
    ],
  },
  {
    id: "q-allegro",
    text: "allegro",
    list: [["al", "allegro.pl", "Allegro - atrakcyjne ceny", "Allegro"]],
    pages: [opened("al", "Allegro - atrakcyjne ceny", "allegro.pl", null)],
  },
  {
    id: "q-iphone",
    text: "iphone 17e",
    list: [
      ["ap", "apple.com", "iPhone 17e - Apple", "Apple"],
      ["vg", "theverge.com", "iPhone 17e review: the one to buy", "The Verge"],
      ["gsm", "gsmarena.com", "Apple iPhone 17e - Full phone specifications", "GSMArena"],
    ],
  },
  {
    id: "q-rtx-1",
    text: "nvidia rtx 5090",
    list: [["nv", "nvidia.com", "GeForce RTX 5090 Graphics Cards | NVIDIA", "NVIDIA"]],
    pages: [opened("nv", "GeForce RTX 5090 Graphics Cards | NVIDIA", "nvidia.com", "t-rtx-1")],
  },
  {
    id: "q-zephium",
    text: "zephium",
    list: [["zp", "zephium.com", "About · Zephium", "Zephium"]],
    pages: [
      opened("zp", "About · Zephium", "zephium.com", "t-zep-1"),
      opened("zp", "About · Zephium", "zephium.com", "t-zep-2"),
    ],
  },
  {
    id: "q-rtx-2",
    text: "nvidia rtx 5090",
    list: [["nv", "nvidia.com", "GeForce RTX 5090 Graphics Cards | NVIDIA", "NVIDIA"]],
    pages: [opened("nv", "GeForce RTX 5090 Graphics Cards | NVIDIA", "nvidia.com", "t-rtx-2")],
  },
  {
    id: "q-apple",
    text: "apple",
    list: [["ap", "apple.com", "iPhone 17e - Apple", "Apple"]],
    pages: [opened("ap", "iPhone 17e - Apple", "apple.com", "t-apple")],
  },
  {
    id: "q-ardia",
    text: "ardia",
    list: [
      [
        "gh",
        "github.com",
        "GitHub - ardia-browser/ardia: Free, open-source Chromium browser",
        "GitHub",
      ],
      ["ar", "ardia.app", "Ardia — a calmer browser", "Ardia"],
      ["hn", "news.ycombinator.com", "Show HN: Ardia, a browser with Arc's sidebar", "Hacker News"],
      ["rd", "reddit.com", "Has anyone tried Ardia?", "Reddit"],
      ["yt", "youtube.com", "Ardia browser first look", "YouTube"],
      ["pc", "producthunt.com", "Ardia - Free browser with vertical tabs", "Product Hunt"],
      ["wk", "en.wikipedia.org", "Ardia - Wikipedia", "Wikipedia"],
      ["tw", "x.com", "Ardia (@ardiabrowser) / X", "X"],
      ["md", "medium.com", "Why I switched to Ardia", "Medium"],
    ],
    pages: [
      opened(
        "gh",
        "GitHub - ardia-browser/ardia: Free, open-source Chromium browser with Arc's sidebar",
        "github.com",
        "t-gh",
      ),
    ],
  },
];

/** Searches whose results page was never captured: their maps have results and no picture. */
const UNPICTURED = new Set(["q-amazon", "q-iphone", "q-ardia", "q-rtx-1", "q-rtx-2", "q-zephium"]);

function wires(): { wires: Wire[]; icons: FaviconEntry[] } {
  const hosts = new Set<string>();
  const raw = SEARCHES.map(({ id, text, list, pages }, n) => {
    const destinations = hits(list);
    const marks: Record<string, HomeMarkV1> = {};
    for (const one of destinations) {
      hosts.add(one.host);
      marks[one.id] = { icon: ref(one.host) };
    }
    return {
      ...mapSearchWire({ id, text, at: BASE + n * 9 * minute, list: destinations, marks, pages }),
      engine: "duckduckgo" as const,
    };
  }).reverse();
  const held = picturedWire(raw);
  return {
    wires: held.wires.map((wire) =>
      UNPICTURED.has(wire.id) ? { ...wire, results_picture: null } : wire,
    ),
    icons: [...hosts, "mail.proton.me"].map((host) => ({
      origin: ref(host).origin,
      revision: "1",
      rgba: rgba(host === "github.com" ? darkDisc() : iconImage(ref(host))),
    })),
  };
}

const deskTab = (id: string, search: string, text: string, title: string, url: string) =>
  tabFixture({
    id,
    title,
    url,
    desk_id: desk.id,
    icon: ref(new URL(url).hostname.replace(/^www\./u, "")),
    search: { id: search, text, results: false },
  } as Partial<TabView>);

const RTX = "https://www.nvidia.com/en-us/geforce/graphics-cards/50-series/rtx-5090/";
const TABS: TabView[] = [
  deskTab("t-rtx-1", "q-rtx-1", "nvidia rtx 5090", "GeForce RTX 5090 Graphics Cards | NVIDIA", RTX),
  deskTab("t-zep-1", "q-zephium", "zephium", "About · Zephium", "https://zephium.com/about"),
  deskTab("t-zep-2", "q-zephium", "zephium", "About · Zephium", "https://zephium.com/about"),
  deskTab("t-rtx-2", "q-rtx-2", "nvidia rtx 5090", "GeForce RTX 5090 Graphics Cards | NVIDIA", RTX),
  deskTab("t-apple", "q-apple", "apple", "iPhone 17e - Apple", "https://www.apple.com/iphone-17e/"),
  deskTab(
    "t-gh",
    "q-ardia",
    "ardia",
    "GitHub - ardia-browser/ardia: Free, open-source Chromium browser",
    "https://github.com/ardia-browser/ardia",
  ),
];

/** The apps kept at the foot of the column. */
const KEPT: TabView[] = [
  tabFixture({
    id: "k-proton",
    title: "Proton Mail",
    url: "https://mail.proton.me/",
    icon: ref("mail.proton.me"),
  }),
  tabFixture({
    id: "k-allegro",
    title: "Allegro",
    url: "https://allegro.pl/",
    icon: ref("allegro.pl"),
  }),
];

function project() {
  const rev = revision(901);
  const home = tabFixture({ id: "desk-tab", url: null, home: true, desk_id: desk.id });
  emitNativeEvent("itemsChanged", {
    projection_revision: rev,
    profile: { id: profile, name: "Personal", kind: "default" },
    spaces: [spaceFixture(space, "Personal")],
    active_space_id: space,
    selected_desk_id: desk.id,
    nodes: KEPT.map((one) => ({
      id: one.id,
      parent_id: null,
      section: "favorites" as const,
      kind: { type: "tab" as const, tab_id: one.id },
    })),
    tabs: [home, ...TABS, ...KEPT].map((one) => ({ ...one, projection_revision: rev })),
    active: home.id,
    split_group: null,
    home: true,
  });
}

async function openDesk() {
  const held = wires();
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
  await preferences.init();
  await initDeskShell();
  await favicons.init();
  emitNativeEvent("favicons", { surface: "chrome", profile_id: profile, entries: held.icons });
  project();
  const screen = render(Shell);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .map .root").length, { timeout: 10_000 })
    .toBeGreaterThan(0);
  await expect
    .poll(() => document.querySelectorAll(".work-canvas .trail").length, { timeout: 10_000 })
    .toBeGreaterThan(3);
  await new Promise((done) => setTimeout(done, 1600));
  return screen;
}

const shots = `../../../../../target/look/desk-polish/${import.meta.env.VITE_LOOK_PHASE ?? "after"}`;
const SIZES = [
  [1280, 803],
  [1680, 1000],
] as const;

async function look(theme: string, width: number, height: number) {
  document.documentElement.dataset.theme = theme;
  document.documentElement.dataset.material = "none";
  await page.viewport(width, height);
}

for (const theme of ["dark", "light"])
  for (const [width, height] of SIZES)
    test(`the lead's desk, ${theme}, ${width}`, async () => {
      await look(theme, width, height);
      const screen = await openDesk();
      await page.screenshot({ path: `${shots}/desk-${theme}-${width}.png` });
      tools.open("downloads");
      await expect
        .poll(() => document.querySelectorAll(".toolbar-rail .rail-item").length, {
          timeout: 10_000,
        })
        .toBeGreaterThan(3);
      await new Promise((done) => setTimeout(done, 800));
      await page.screenshot({ path: `${shots}/tool-${theme}-${width}.png` });
      screen.unmount();
    }, 60_000);
