import type { SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { deskScene } from "$shared/testing/desk-scenes";
import { desks } from "$domain/desks";
import { favicons } from "$domain/favicons";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import * as launch from "$session/motion.svelte";
import { render } from "vitest-browser-svelte";
import Shell from "../Shell.svelte";

// Real brand art, read as files so the look harness needs no other module's internals.
function mark(name: string) {
  return new URL(`../../../features/onboarding/marks/${name}.svg`, import.meta.url).href;
}
const gmail = mark("gmail");
const github = mark("github");
const youtube = mark("youtube");
const linear = mark("linear");
const notion = mark("notion");
const slack = mark("slack");
const calendar = mark("google-calendar");
const figma = mark("figma");
const spotify = mark("spotify");

const MARKS: Record<string, string> = {
  "mail.google.com": gmail,
  "github.com": github,
  "www.youtube.com": youtube,
  "linear.app": linear,
  "www.notion.so": notion,
  "app.slack.com": slack,
  "calendar.google.com": calendar,
  "www.figma.com": figma,
  "open.spotify.com": spotify,
};

/** A plain mark for sites without art at hand, drawn as native would raster a real favicon. */
const PLAIN: Record<string, [string, string]> = {
  "www.flytap.com": ["#00a05f", "#ffffff"],
  "www.airbnb.com": ["#ff385c", "#ffffff"],
  "www.ryanair.com": ["#073590", "#f1c933"],
  "www.timeout.com": ["#e4002b", "#ffffff"],
  "www.theverge.com": ["#5200ff", "#ffffff"],
  "news.ycombinator.com": ["#ff6600", "#ffffff"],
  "en.wikipedia.org": ["#ffffff", "#000000"],
  "www.weather.com": ["#1b4de4", "#ffffff"],
};

async function raster(host: string): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 32;
  const context = canvas.getContext("2d")!;
  const art = MARKS[host];
  if (art) {
    const image = new Image();
    image.src = art;
    await image.decode();
    context.drawImage(image, 2, 2, 28, 28);
  } else {
    const [fill] = PLAIN[host] ?? ["#888", "#fff"];
    context.fillStyle = fill;
    context.beginPath();
    context.roundRect(2, 2, 28, 28, 7);
    context.fill();
  }
  const { data } = context.getImageData(0, 0, 32, 32);
  let binary = "";
  for (const byte of data) binary += String.fromCharCode(byte);
  return btoa(binary);
}

const site = (id: string, title: string, url: string, extra: Partial<TabView> = {}): TabView =>
  tabFixture({
    id,
    title,
    url,
    icon: { origin: new URL(url).origin, revision: "a" },
    ...extra,
  });

let projection = 5900;

export async function paint(options: {
  active: string;
  kept?: boolean | "one";
  /** Called with the desks once listed, newest first, before the window paints. */
  desks?: (ids: string[]) => void;
}) {
  launch.dispose();
  const scene = deskScene(
    [
      { title: "Lisbon in March", requests: ["flights to lisbon in march"], ago: 0 },
      { title: "Standing desks under $400", ago: 3_600_000 },
      { title: "Induction hobs", ago: 86_400_000 },
    ],
    [],
    { space: "space-a" },
  );
  const roster = await scene.call({ kind: "list", after: null, limit: 8 });
  if (roster.kind !== "listed") throw new Error("no desks");
  const [lisbon, standing] = roster.desks.map((desk) => desk.id);
  options.desks?.(roster.desks.map((desk) => desk.id));
  const flights = { id: "search-flights", text: "flights to lisbon in march", results: false };
  const kept =
    options.kept === false
      ? []
      : options.kept === "one"
        ? [site("k-github", "GitHub", "https://github.com/")]
        : [
            site("k-gmail", "Inbox (3) - Gmail", "https://mail.google.com/mail/u/0/"),
            site("k-cal", "Google Calendar", "https://calendar.google.com/"),
            site("k-github", "GitHub", "https://github.com/"),
            site("k-linear", "Linear", "https://linear.app/"),
            site("k-slack", "Slack", "https://app.slack.com/"),
            site("k-youtube", "YouTube", "https://www.youtube.com/"),
          ];
  const all: TabView[] = [
    ...kept,
    tabFixture({ id: "home", title: "New Tab", url: null, home: true, desk_id: lisbon }),
    site("a1", "Flights to Lisbon | TAP Air Portugal", "https://www.flytap.com/en-us/", {
      desk_id: lisbon,
      search: flights,
    }),
    site("a2", "Lisbon flights from €39 - Ryanair", "https://www.ryanair.com/lisbon", {
      desk_id: lisbon,
      search: flights,
    }),
    site("a4", "Alfama apartments with a view - Airbnb", "https://www.airbnb.com/lisbon", {
      desk_id: lisbon,
    }),
    site("a3", "The 30 best things to do in Lisbon", "https://www.timeout.com/lisbon", {
      desk_id: lisbon,
    }),
    site("s1", "Flexispot E7 review | The Verge", "https://www.theverge.com/e7", {
      desk_id: standing,
    }),
    site("l1", "Hacker News", "https://news.ycombinator.com/"),
    site("l2", "Lisbon - Wikipedia", "https://en.wikipedia.org/wiki/Lisbon"),
    site("l3", "Notion – Product roadmap", "https://www.notion.so/roadmap"),
  ];
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id.startsWith("k-") ? "favorites" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  desks.connect({ call: (intent) => scene.call(intent) as never });
  await surface.init();
  await tabs.init();
  await favicons.init();
  const origins = [...new Set(all.flatMap((tab) => (tab.url ? [new URL(tab.url).host] : [])))];
  emitNativeEvent("favicons", {
    surface: "chrome",
    profile_id: "profile-a",
    entries: await Promise.all(
      origins.map(async (host) => ({
        origin: `https://${host}`,
        revision: "a",
        rgba: await raster(host),
      })),
    ),
  });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision((projection += 1)),
    profile: { id: "profile-a", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space-a", "Personal")],
    active_space_id: "space-a",
    nodes,
    tabs: all,
    active: options.active,
    split_group: null,
    home: true,
    selected_desk_id: lisbon,
  });
  desks.follow(JSON.stringify(["profile-a", "space-a"]), "space-a");
  return render(Shell);
}

export const shots = "../../../../../target/look/left";
export const settle = () => new Promise((resolve) => setTimeout(resolve, 900));

/** A coding session at work, as the agent sessions projection lists it. */
export function session(id: string, title: string, minutes: number) {
  return {
    session: id,
    title,
    provider: { kind: "codex", label: "Codex", acp_agent: null },
    state: { kind: "working" },
    started_at: new Date(Date.now() - minutes * 60_000).toISOString(),
  };
}
