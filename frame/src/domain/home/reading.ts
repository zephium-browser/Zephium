import { addressShaped, fitDate } from "./admit-map";
import { clean, fitPicture, MAX_LABEL, MAX_TEXT, type Picture } from "./model";
import type { MapBlock, MapReading, MapRun } from "$shared/ipc/bindings";

export type Run = {
  text: string;
  strong: boolean;
  emphasis: boolean;
  code: boolean;
  link: number | null;
};

type Block =
  | { kind: "heading"; level: 2 | 3 | 4; text: string }
  | { kind: "paragraph"; runs: readonly Run[] }
  | { kind: "list"; ordered: boolean; items: readonly (readonly Run[])[] }
  | { kind: "quote"; runs: readonly Run[] }
  | { kind: "code"; text: string }
  | { kind: "image"; index: number; alt: string | null; caption: string | null; ratio: number }
  | { kind: "table"; header: readonly string[]; rows: readonly (readonly string[])[] }
  | { kind: "rule" };

/** A page drawn by us from its cookieless read: text and image indexes, never markup or an address. */
export type Reading = {
  title: string;
  site: string;
  byline: string | null;
  published: string | null;
  minutes: number;
  lead: number | null;
  blocks: readonly Block[];
  truncated: boolean;
};

export const READING = {
  blocks: 240,
  text: 96 * 1024,
  links: 400,
  images: 12,
  code: 8 * 1024,
  rows: 24,
  cols: 8,
  cell: 120,
  items: 64,
  runs: 128,
} as const;

const CODE_HIDDEN = /[\p{Cc}؜‎‏‪-‮⁦-⁩]/gu;

const index = (value: unknown, below: number) =>
  typeof value === "number" && Number.isInteger(value) && value >= 0 && value < below
    ? value
    : null;

/**
 * A reading made fit to show: every block bounded and cleaned, text that names
 * an address dropped, links and images only as indexes into native's tables.
 * Past any bound the rest is cut and the reading says it is truncated.
 */
export function admitReading(wire: MapReading | null | undefined): Reading | null {
  if (!wire || typeof wire !== "object" || !Array.isArray(wire.blocks)) return null;
  let budget: number = READING.text;
  let cut = wire.truncated === true;
  const take = (text: unknown, limit: number): string => {
    if (typeof text !== "string" || budget <= 0) return "";
    const shown = clean(text, Math.min(limit, budget));
    if (!shown || addressShaped(shown)) return "";
    budget -= shown.length;
    return shown;
  };
  const runs = (wire: readonly MapRun[] | undefined): Run[] =>
    (Array.isArray(wire) ? wire : []).slice(0, READING.runs).flatMap((run) => {
      const said = take(run?.text, READING.text);
      // Runs carry the spaces between them, as the page set them.
      const text =
        said && `${/^\s/u.test(run.text) ? " " : ""}${said}${/\s$/u.test(run.text) ? " " : ""}`;
      budget -= text.length - said.length;
      return text
        ? [
            {
              text,
              strong: run.strong === true,
              emphasis: run.emphasis === true,
              code: run.code === true,
              link: index(run.link, READING.links),
            },
          ]
        : [];
    });
  const title = take(wire.title, MAX_TEXT);
  const site = take(wire.site, MAX_LABEL);
  const byline = take(wire.byline, MAX_LABEL) || null;
  const blocks: Block[] = [];
  for (const block of wire.blocks as readonly MapBlock[]) {
    if (blocks.length >= READING.blocks || budget <= 0) {
      cut = true;
      break;
    }
    const one = admitBlock(block, take, runs);
    if (one) blocks.push(one);
  }
  if (blocks.length < wire.blocks.length) cut = true;
  if (!title || !blocks.length) return null;
  return {
    title,
    site,
    byline,
    published: fitDate(wire.published),
    minutes: index(wire.minutes, 600) ?? 0,
    lead: index(wire.lead_picture, READING.images),
    blocks,
    truncated: cut,
  };
}

function admitBlock(
  block: MapBlock,
  take: (text: unknown, limit: number) => string,
  runs: (wire: readonly MapRun[] | undefined) => Run[],
): Block | null {
  if (!block || typeof block !== "object") return null;
  switch (block.kind) {
    case "heading": {
      const level = block.level === 2 || block.level === 3 || block.level === 4 ? block.level : 4;
      const text = take(block.text, MAX_TEXT);
      return text ? { kind: "heading", level, text } : null;
    }
    case "paragraph":
    case "quote": {
      const held = runs(block.runs);
      return held.length ? { kind: block.kind, runs: held } : null;
    }
    case "list": {
      const items = (Array.isArray(block.items) ? block.items : [])
        .slice(0, READING.items)
        .map((item) => runs(item))
        .filter((item) => item.length);
      return items.length ? { kind: "list", ordered: block.ordered === true, items } : null;
    }
    case "code": {
      if (typeof block.text !== "string") return null;
      const text = Array.from(block.text.replace(/\r\n?/gu, "\n"))
        .slice(0, READING.code)
        .join("")
        .replace(CODE_HIDDEN, (char) => (char === "\n" || char === "\t" ? char : " "))
        .trimEnd();
      return text && !addressShaped(text) ? { kind: "code", text } : null;
    }
    case "image": {
      const at = index(block.index, READING.images);
      if (at === null) return null;
      const ratio = index(block.ratio_milli, 10_001);
      return {
        kind: "image",
        index: at,
        alt: take(block.alt, MAX_LABEL) || null,
        caption: take(block.caption, MAX_TEXT) || null,
        ratio: ratio && ratio >= 200 ? ratio / 1000 : 16 / 9,
      };
    }
    case "table": {
      const cells = (row: unknown) =>
        (Array.isArray(row) ? row : [])
          .slice(0, READING.cols)
          .map((cell) => take(cell, READING.cell));
      const rows = (Array.isArray(block.rows) ? block.rows : []).slice(0, READING.rows).map(cells);
      return rows.length ? { kind: "table", header: cells(block.header), rows } : null;
    }
    case "rule":
      return { kind: "rule" };
    default:
      return null;
  }
}

const READING_IMAGE =
  /^(?:zephium-preview:\/\/localhost|http:\/\/zephium-preview\.localhost)\/reading\/([0-9a-f]{16})\/([0-9a-f]{16})\/(0|[1-9]\d?)$/u;

/**
 * The address native serves a reading's picture at, admitted only as the
 * very one asked for: the same search, destination and canonical index,
 * with no query. Any other address native names is a picture it holds.
 */
export function admitReadingImage(
  value: unknown,
  search: string,
  id: string,
  index: number,
): Picture | null {
  if (typeof value !== "string" || value.length > 160) return fitPicture(value);
  const parts = READING_IMAGE.exec(value);
  if (!parts) return fitPicture(value);
  return parts[1] === search &&
    parts[2] === id &&
    Number(parts[3]) === index &&
    index < READING.images
    ? value
    : null;
}
