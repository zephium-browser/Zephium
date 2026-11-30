import type { FaviconEntry, HomeMarkV1, IconRef, SearchEngine } from "$shared/ipc/bindings";
import type { Wire } from "./home-wire";

/**
 * Pictures and icons for the desk's looks, drawn here as native would hand
 * them over: data addresses stand in for the preview scheme a test page
 * cannot serve.
 */

const BRAND: Record<string, string> = {
  "stripe.com": "#635bff",
  "docs.stripe.com": "#635bff",
  "notion.com": "#191919",
  "obsidian.md": "#7c3aed",
  "raycast.com": "#ff6363",
  "reddit.com": "#ff4500",
  "youtube.com": "#ff0033",
  "nerdwallet.com": "#008254",
  "forbes.com": "#1a1a1a",
  "chargebee.com": "#ff7846",
  "news.ycombinator.com": "#ff6600",
  "en.wikipedia.org": "#3a3a3a",
  "g2.com": "#ff492c",
  "zapier.com": "#ff4f00",
  "figma.com": "#a259ff",
  "seriouseats.com": "#d4351c",
  "vercel.com": "#111111",
  "github.com": "#24292f",
};

const hue = (host: string) => {
  let hash = 7;
  for (const char of host) hash = (hash * 31 + char.charCodeAt(0)) >>> 0;
  return hash % 360;
};
const brand = (host: string) => BRAND[host] ?? `hsl(${hue(host)} 62% 48%)`;

function board(width: number, height: number) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return { canvas, context: canvas.getContext("2d")! };
}

/** A site's icon: its letter on its brand colour, as a 32 by 32 raster. */
export function iconImage(ref: IconRef): ImageData {
  const host = ref.origin.replace(/^https?:\/\//u, "");
  const { context } = board(32, 32);
  context.fillStyle = brand(host);
  context.beginPath();
  context.roundRect(2, 2, 28, 28, 7);
  context.fill();
  context.fillStyle = "#fff";
  context.font = "700 17px system-ui";
  context.textAlign = "center";
  context.textBaseline = "middle";
  context.fillText(host.replace(/^(www|docs|en|news)\./u, "")[0]!.toUpperCase(), 16, 17);
  return context.getImageData(0, 0, 32, 32);
}

const pictures = new Map<string, string>();

/** A page's picture: a site's front with its own colour, headline and blocks. */
export function sitePicture(host: string, title: string): string {
  const key = `site|${host}|${title}`;
  const held = pictures.get(key);
  if (held) return held;
  const { canvas, context: c } = board(640, 400);
  const colour = brand(host);
  const dark = hue(host) % 3 === 0;
  c.fillStyle = dark ? "#0d0f14" : "#ffffff";
  c.fillRect(0, 0, 640, 400);
  const glow = c.createLinearGradient(0, 0, 640, 400);
  glow.addColorStop(0, colour);
  glow.addColorStop(1, dark ? "#0d0f14" : "#ffffff");
  c.globalAlpha = 0.28;
  c.fillStyle = glow;
  c.fillRect(0, 0, 640, 400);
  c.globalAlpha = 1;
  c.fillStyle = colour;
  c.beginPath();
  c.roundRect(28, 22, 22, 22, 6);
  c.fill();
  c.fillStyle = dark ? "#f2f2f5" : "#14151a";
  c.font = "600 15px system-ui";
  c.fillText(
    title
      .split(/[|·–—-]/u)[0]!
      .trim()
      .slice(0, 22),
    60,
    39,
  );
  c.globalAlpha = 0.55;
  for (let n = 0; n < 4; n++) c.fillRect(300 + n * 70, 30, 46, 6);
  c.globalAlpha = 1;
  c.font = "700 38px system-ui";
  const words = title.split(/[|·–—-]/u)[0]!.trim();
  c.fillText(words.slice(0, 24), 28, 140);
  c.font = "700 38px system-ui";
  c.fillText(words.length > 24 ? words.slice(24, 44) : "for everyone", 28, 186);
  c.globalAlpha = 0.5;
  c.fillRect(28, 214, 300, 9);
  c.fillRect(28, 232, 250, 9);
  c.globalAlpha = 1;
  c.fillStyle = colour;
  c.beginPath();
  c.roundRect(28, 262, 120, 38, 19);
  c.fill();
  c.fillStyle = "#fff";
  c.font = "600 14px system-ui";
  c.fillText("Get started", 48, 286);
  c.fillStyle = colour;
  c.globalAlpha = 0.9;
  c.beginPath();
  c.roundRect(380, 96, 232, 220, 18);
  c.fill();
  c.globalAlpha = 1;
  c.fillStyle = dark ? "rgb(255 255 255 / 0.85)" : "rgb(255 255 255 / 0.9)";
  c.beginPath();
  c.roundRect(404, 124, 184, 90, 10);
  c.fill();
  c.fillStyle = colour;
  for (let n = 0; n < 5; n++) c.fillRect(420 + n * 32, 200 - n * 13, 18, 10 + n * 13);
  const url = canvas.toDataURL("image/jpeg", 0.86);
  pictures.set(key, url);
  return url;
}

/** The results page's picture: a search engine's page with its first results. */
export function resultsPicture(
  key: string,
  engine: SearchEngine | null | undefined,
  text: string,
  hits: readonly { title: string; host: string }[],
): string {
  const cacheKey = JSON.stringify([key, engine, text, hits]);
  const held = pictures.get(cacheKey);
  if (held) return held;
  const { canvas, context: c } = board(640, 400);
  c.fillStyle = "#ffffff";
  c.fillRect(0, 0, 640, 400);
  c.fillStyle = engine === "google" ? "#4285f4" : brand(engine ?? "search");
  c.font = "700 22px system-ui";
  c.fillText(engine?.[0]?.toUpperCase() ?? "⌕", 28, 44);
  c.strokeStyle = "#dfe1e5";
  c.lineWidth = 1.5;
  c.beginPath();
  c.roundRect(64, 20, 420, 36, 18);
  c.stroke();
  c.fillStyle = "#202124";
  c.font = "400 14px system-ui";
  c.fillText(text.slice(0, 44), 84, 43);
  hits.slice(0, 5).forEach((hit, n) => {
    const y = 98 + n * 60;
    c.fillStyle = brand(hit.host);
    c.beginPath();
    c.arc(76, y - 4, 9, 0, Math.PI * 2);
    c.fill();
    c.fillStyle = "#4d5156";
    c.font = "400 11px system-ui";
    c.fillText(hit.host, 94, y);
    c.fillStyle = "#1a0dab";
    c.font = "400 17px system-ui";
    c.fillText(hit.title.slice(0, 52), 64, y + 22);
    c.fillStyle = "#c4c7c5";
    c.fillRect(64, y + 32, 380, 5);
  });
  const url = canvas.toDataURL("image/jpeg", 0.86);
  pictures.set(cacheKey, url);
  return url;
}
/** An icon's pixels as native sends them on the favicon event. */
function rgbaOf(image: ImageData): string {
  let binary = "";
  for (const byte of image.data) binary += String.fromCharCode(byte);
  return btoa(binary);
}

const markOf = (host: string): IconRef => ({ origin: `https://${host}`, revision: "1" });

/**
 * Searches as native holds them once their pictures and icons are in: the
 * results page, each place, each result's icon and every page opened. Also
 * the icons' pixels, to hand over on the favicon event.
 */
export function picturedWire(wires: readonly Wire[]): { wires: Wire[]; icons: FaviconEntry[] } {
  const hosts = new Set<string>();
  const mark = (host: string): HomeMarkV1["icon"] => {
    hosts.add(host);
    return markOf(host);
  };
  const out = wires.map((wire): Wire => {
    const changes = wire.map?.changes ?? [];
    const firstLayer = changes.find((change) => change.type === "first_layer");
    const places: HomeMarkV1[] = [];
    for (const change of changes)
      if (change.type === "place")
        places[change.slot] = {
          icon: mark(change.place.host),
          picture: sitePicture(change.place.host, change.place.title),
        };
    const also =
      firstLayer?.type === "first_layer"
        ? firstLayer.also.map((one) => ({ icon: mark(one.host) }))
        : [];
    const hits = [
      ...places.flatMap((_, slot) => {
        const placed = changes.find((change) => change.type === "place" && change.slot === slot);
        return placed?.type === "place"
          ? [{ title: placed.place.title, host: placed.place.host }]
          : [];
      }),
      ...(firstLayer?.type === "first_layer" ? firstLayer.also : []),
    ];
    return {
      ...wire,
      results_picture: firstLayer ? resultsPicture(wire.id, wire.engine, wire.text, hits) : null,
      places: places.length ? Array.from(places, (one) => one ?? {}) : null,
      also: also.length ? also : null,
      pages: wire.pages.map((one) => ({ ...one, picture: sitePicture(one.host, one.title) })),
    };
  });
  return {
    wires: out,
    icons: [...hosts].map((host) => ({
      origin: markOf(host).origin,
      revision: "1",
      rgba: rgbaOf(iconImage(markOf(host))),
    })),
  };
}
