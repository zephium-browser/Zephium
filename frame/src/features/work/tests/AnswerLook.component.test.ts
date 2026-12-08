import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { commands, page } from "vitest/browser";
import { frameFootprint } from "$shared/testing/frame-footprint";
import BoardCanvas from "./BoardCanvas.svelte";
import { rtxScene, ssdPartialScene, ssdScene } from "./answer-fixtures";
import { midRun } from "./run-stages";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ faviconProbe: async () => true, workReleaseMemory: async () => true });
});

// Drawn stand-ins for the photos and page frames the host would have admitted.
vi.mock("$domain/resources", async (original) => {
  const actual = await original<typeof import("$domain/resources")>();
  const { PAGE_FRAMES, RECORD_PICTURES } = await import("./answer-fixtures");
  const files = import.meta.glob<string>("./fixtures/answer/*.svg", {
    query: "?url",
    import: "default",
    eager: true,
  });
  const served = (file: string | undefined) =>
    file ? (files[`./fixtures/answer/${file}`] ?? null) : null;
  return {
    ...actual,
    recordMediaUrl: (media: { digest: string }) => served(RECORD_PICTURES[media.digest]),
    pageFrameUrl: (_attempt: string, step: string) => served(PAGE_FRAMES[step]),
  };
});

// Site and maker marks as small flat squares in each one's colour, so marks draw where the app's cache would.
vi.mock("$domain/favicons", async (original) => {
  const actual = await original<typeof import("$domain/favicons")>();
  const COLOURS: Record<string, [string, string]> = {
    "nvidia.com": ["#76b900", "#ffffff"],
    "amd.com": ["#000000", "#ffffff"],
    "westerndigital.com": ["#1e3a8a", "#ffffff"],
    "adata.com": ["#c8102e", "#ffffff"],
    "allegro.pl": ["#ff5a00", "#ffffff"],
    "ceneo.pl": ["#f39200", "#ffffff"],
    "llmconfigurator.com": ["#222222", "#ffffff"],
  };
  const images = new Map<string, ImageData>();
  for (const [site, [fill, ink]] of Object.entries(COLOURS)) {
    const canvas = new OffscreenCanvas(32, 32);
    const context = canvas.getContext("2d")!;
    context.fillStyle = fill;
    context.beginPath();
    context.roundRect(0, 0, 32, 32, 7);
    context.fill();
    context.fillStyle = ink;
    context.font = "bold 18px Helvetica";
    context.textAlign = "center";
    context.fillText(site[0]!.toUpperCase(), 16, 23);
    images.set(site, context.getImageData(0, 0, 32, 32));
  }
  const forPage = (url: string) => {
    const host = /^https?:\/\/(?:www\.)?([^/?#]+)/iu.exec(url)?.[1]?.toLowerCase();
    const image = host ? images.get(host) : undefined;
    return image ? { image, tone: "mid" as const } : null;
  };
  return { ...actual, favicons: { ...actual.favicons, forPage } };
});

const shots = "../../../../../target/answer-look";
const only = (import.meta.env.VITE_LOOK as string | undefined)?.split(",");
const SCENES = {
  ssd: ssdScene,
  "ssd-partial": ssdPartialScene,
  "ssd-live": () => midRun(ssdScene(), 1),
  rtx: rtxScene,
} as const;
const SIZES = [
  [1200, 800],
  [1680, 1000],
] as const;

test.each(
  Object.keys(SCENES).flatMap((name) =>
    SIZES.map(([width, height]) => [name, width, height] as const),
  ),
)("%s %i", async (name, width, height) => {
  if (only && !only.includes(name)) return;
  const scene = SCENES[name as keyof typeof SCENES]();
  await page.viewport(width, height);
  // The partial run's blocked read carries a session offer; the board answers for it.
  const continuation =
    name === "ssd-partial"
      ? {
          site: "allegro.pl",
          reason: "challenge" as const,
          useSession: async () => true,
          url: "https://allegro.pl/kategoria/dyski-zewnetrzne-ssd-257398",
        }
      : undefined;
  const before = import.meta.env.VITE_FRAME_COST ? await frameFootprint() : null;
  const screen = await render(BoardCanvas, { scene, ...(continuation ? { continuation } : {}) });
  screen.container.style.width = `${width}px`;
  screen.container.style.height = `${height}px`;
  // A settled stack fronts a page it captured; pages with no frame at all stand compact.
  await new Promise((done) => setTimeout(done, 300));
  const windows = [...screen.container.querySelectorAll(".window")];
  if (name === "rtx") expect(windows[0]?.querySelector("canvas.thumb")).not.toBeNull();
  if (name === "ssd-partial") {
    expect(windows.length).toBeGreaterThan(0);
    expect(windows.every((window) => window.classList.contains("compact"))).toBe(true);
  }
  for (const theme of ["light", "dark"]) {
    document.documentElement.dataset.theme = theme;
    await new Promise((done) => setTimeout(done, 1200));
    if (continuation) {
      const labels = [...screen.container.querySelectorAll("button")].map((button) =>
        button.textContent?.trim(),
      );
      expect(labels.filter((label) => label?.startsWith("Continue on"))).toEqual([
        "Continue on Allegro with your session",
      ]);
      expect(labels.filter((label) => label?.startsWith("Open on"))).toEqual(["Open on Allegro"]);
    }
    await page.screenshot({ path: `${shots}/${name}-${width}-${theme}.png` });
  }
  document.documentElement.dataset.theme = "dark";
  const open = before ? await frameFootprint() : null;
  await screen.unmount();
  screen.container.remove();
  if (before) {
    await new Promise((done) => requestAnimationFrame(done));
    await commands.writeFile(
      `./node_modules/.cache/frame-cost-${name}-${width}.json`,
      JSON.stringify({ before, open, closed: await frameFootprint() }, null, 2),
    );
  }
});
