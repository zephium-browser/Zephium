import {
  calendarHeight,
  calendarRowsFor,
  calendarWidth,
  diagramLayout,
  diagramWidth,
  sheetWidth,
  versus,
} from "$features/objects";
import { BOARD } from "./layout";
import type { ObjectView } from "./types";

type Range = { min: number; ideal: number; max: number };

/** The card a plated object stands on: its padding across and down, as `ObjectHost` draws it. */
export const PLATE = { across: 40, down: 36 } as const;

/**
 * A pick's card at its natural width; a set shows up to four across. A row of
 * up to five stands at the card's widest, and holds while each has its least
 * (as `Picks` counts them).
 */
const CARD = { pictured: 232, plain: 272, row: 220, widest: 248, gap: 16, across: 4 } as const;

const lines = (text: string, width: number, advance: number) =>
  Math.max(1, Math.ceil((text.length * advance) / Math.max(120, width)));

/** A project map's pieces, by their widths: the folder, and its stack, tree and scripts where it has them. */
function projectPieces(view: Extract<ObjectView, { kind: "project" }>): number[] {
  return [
    296,
    ...(view.stack.length ? [232] : []),
    ...(view.tree.length ? [272] : []),
    ...(view.scripts.length ? [320] : []),
  ];
}

/** How wide an object may stand: its least, its natural and its widest. */
export function objectWidth(view: ObjectView): Range {
  switch (view.kind) {
    case "reply":
      return { min: 480, ideal: 640, max: 680 };
    case "picks": {
      if (view.facet === "flight" && view.items.every((item) => item.route))
        return { min: 440, ideal: 560, max: 640 };
      const count = Math.max(1, view.items.length);
      // Up to five stand in one row at the card's own width: never 4 + 1.
      if (count <= 5) {
        const row = count * CARD.widest + (count - 1) * CARD.gap;
        const least = count * CARD.row + (count - 1) * CARD.gap;
        return { min: Math.min(least, 2 * CARD.row + CARD.gap), ideal: row, max: row };
      }
      const card = view.items.some((item) => item.picture) ? CARD.pictured : CARD.plain;
      const across = Math.min(CARD.across, count);
      const width = (cards: number) => cards * card + (cards - 1) * CARD.gap;
      return { min: width(Math.min(2, across)), ideal: width(across), max: width(across) + 160 };
    }
    case "plan": {
      const calendar = calendarRowsFor(view);
      if (!calendar) return { min: 440, ideal: 640, max: 760 };
      const width = calendarWidth(calendar.month) + (calendar.month ? PLATE.across : 0);
      return calendar.month
        ? { min: 7 * 56 + PLATE.across, ideal: width, max: 960 }
        : { min: width, ideal: width, max: width };
    }
    case "list":
      return view.style === "questions"
        ? { min: 584, ideal: 880, max: 920 }
        : { min: 400, ideal: 560, max: 640 };
    case "sheet": {
      // A few named things compared stand as columns under a column of measures.
      if (versus(view)) {
        const facing = 44 + 148 + view.rows.length * 212;
        return { min: Math.min(facing, 640), ideal: facing, max: facing };
      }
      // A table stands at its content's width, never stretched to what stands near it.
      const ideal = Math.min(Math.max(sheetWidth(view), 320), 1120);
      return { min: Math.min(ideal, 480), ideal, max: ideal };
    }
    case "plot":
      return { min: 360, ideal: 520, max: 680 };
    case "diff":
      return { min: 520, ideal: 680, max: 860 };
    case "draft":
      return { min: 420, ideal: 520, max: 600 };
    case "subject":
      return { min: 440, ideal: 560, max: 640 };
    case "media":
      return view.media === "audio"
        ? { min: 320, ideal: 400, max: 480 }
        : { min: 480, ideal: 560, max: 720 };
    case "page":
      return { min: 320, ideal: 336, max: 360 };
    case "note":
      return { min: 280, ideal: 360, max: 480 };
    case "file":
      return { min: 240, ideal: 280, max: 360 };
    case "folder":
      return { min: 240, ideal: 280, max: 320 };
    case "project": {
      // The map's pieces side by side: the folder, then its stack, its tree, its scripts.
      const width = projectPieces(view).reduce((sum, piece) => sum + piece + 40, -40);
      return { min: width, ideal: width, max: width };
    }
    case "code":
      return { min: 460, ideal: 600, max: 720 };
    case "document":
      return { min: 360, ideal: 480, max: 560 };
    case "diagram": {
      // A diagram reads to the right at its own drawn width: the run grows to hold it.
      const ideal = Math.min(BOARD.reach, diagramWidth(view.diagram) + PLATE.across);
      return { min: Math.min(ideal, 720), ideal, max: ideal };
    }
  }
}

/** An object's height at a width before it has measured itself. */
export function objectHeight(view: ObjectView, width: number): number {
  switch (view.kind) {
    case "reply":
      // The answer's card pads its words 22 above and 20 below.
      return (
        42 +
        lines(view.headline, width, 14) * 31 +
        (view.text ? 14 + lines(view.text, width, 8) * 23 : 0) +
        (view.figures.length ? 14 + 56 : 0) +
        (view.points.length ? 14 + view.points.length * 30 : 0)
      );
    case "picks": {
      if (view.facet === "flight" && view.items.every((item) => item.route))
        return 44 + view.items.length * 108;
      const pictured = view.items.some((item) => item.picture);
      const card = view.items.length <= 5 ? CARD.row : pictured ? CARD.pictured : CARD.plain;
      const across = Math.max(1, Math.floor((width + CARD.gap) / (card + CARD.gap)));
      const rows = Math.ceil(view.items.length / across);
      const shown = (width - (across - 1) * CARD.gap) / across;
      // A set drawn under its pages carries each page's window and stem over its card.
      const from = view.items.some((item) => item.from) ? Math.round((shown * 11) / 16) + 18 : 0;
      const height = (pictured ? Math.round(card * 0.75) + 132 : 148) + from;
      return (view.title ? 34 : 0) + rows * height + (rows - 1) * CARD.gap;
    }
    case "plan": {
      const calendar = calendarRowsFor(view);
      if (calendar) {
        const dated = view.steps.some((step) => step.date);
        // The head holds the title, the add-to-calendar link or a month's turns; the foot, the tasks button.
        const head = calendar.month ? 26 : view.title ? 23 : dated ? 15 : 0;
        const foot = view.checkable ? 16 + 16 + 26 : 0;
        const gap = calendar.month ? 12 : 16;
        return (head ? head + gap : 0) + calendarHeight(calendar.rows, calendar.month) + foot;
      }
      return (view.title ? 40 : 0) + view.steps.length * 56 + (view.total ? 48 : 0) + 16;
    }
    case "list":
      if (view.style === "questions") {
        const across = Math.max(1, Math.floor((width + 12) / (280 + 12)));
        const tallest = (item: (typeof view.items)[number]) =>
          Math.max(
            24 + lines(item.title, width / across - 36, 7.5) * 19,
            lines(item.title, width / across - 36, 7) * 17 +
              lines(item.detail ?? "", width / across - 36, 7.5) * 19,
          );
        const rows = Math.ceil(view.items.length / across);
        const row = Math.max(...view.items.map(tallest), 60) + 32 + 18;
        return (view.title ? 40 : 0) + rows * row + (rows - 1) * 12;
      }
      return (
        (view.title ? 40 : 0) +
        view.items.reduce((sum, item) => sum + (item.from ? 76 : item.detail ? 56 : 40), 0)
      );
    case "sheet": {
      if (versus(view)) {
        const measures = view.columns.filter((_, index) => index > 0).length;
        return (view.title ? 40 : 0) + 36 + 104 + measures * 62 + (view.note ? 32 : 0);
      }
      const rows = Math.min(view.rows.length, 8);
      return (view.title ? 40 : 0) + 44 + rows * 44 + (view.rows.length > 8 ? 40 : 0);
    }
    case "plot":
      return (view.title ? 40 : 0) + (view.spec.headline ? 56 : 0) + 300;
    case "diff":
      return (
        72 +
        Math.min(
          40,
          view.hunks.reduce((sum, hunk) => sum + hunk.lines.length, 0),
        ) *
          20
      );
    case "draft":
      return 120 + lines(view.body, width, 8) * 22;
    case "subject":
      return (
        92 +
        lines(view.heading, width - 48, 11) * 28 +
        (view.summary ? 8 + lines(view.summary, width - 48, 7.5) * 21 : 0) +
        (view.people.length || view.facts.length ? 70 : 0) +
        (view.labels.length ? 44 : 0)
      );
    case "media":
      if (view.media === "audio") return 72;
      // The caption's title takes up to two lines, a channel one quiet line more.
      return (
        Math.round(width * 0.5625) +
        22 +
        Math.min(2, view.title ? lines(view.title, width - 28, 7.5) : 1) * 18 +
        (view.title && view.channel ? 16 : 0)
      );
    case "page":
      return Math.round((width * 238) / 336);
    case "note":
      return 48 + lines(view.markdown, width, 8) * 22;
    case "file":
      return 220;
    case "folder":
      return 180;
    case "project": {
      const rows = (entries: readonly { children?: readonly unknown[] }[]): number =>
        entries.reduce(
          (sum, entry) => sum + 1 + (entry.children ? rows(entry.children as typeof entries) : 0),
          0,
        );
      const lead = 96 + lines(view.summary, 256, 7.5) * 20 + (view.git ? 20 : 0);
      const stack = view.stack.length ? 64 + view.stack.length * 30 : 0;
      const tree = rows(view.tree) ? 64 + Math.min(12, rows(view.tree)) * 26 + 24 : 0;
      const scripts = view.scripts.length ? 64 + view.scripts.length * 44 : 0;
      return Math.max(lead, stack, tree, scripts);
    }
    case "code":
      return 80 + Math.min(16, view.text.split("\n").length) * 20;
    case "document":
      return 320;
    case "diagram":
      return Math.ceil(diagramLayout(view.diagram).bounds.height) + 80 + PLATE.down;
  }
}
