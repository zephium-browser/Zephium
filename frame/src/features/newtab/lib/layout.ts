import type { Notch } from "./ground";
import { WORDMARK } from "$shared/lib/wordmark";

/** A box in the page's own pixels. */
export type Box = { x: number; y: number; w: number; h: number };

export type Layout = {
  /** The field's notch, narrowed so both top corners stay free. */
  notch: Notch;
  /** The page's controls in the top corner, level with the field, the last nearest the corner. */
  controls: Box[];
  /** The small name beside the notch's leading foot, or null where there is no room. */
  mark: Box | null;
  /** Where the time stands and how large, or null without a clock. */
  time: { y: number; size: number } | null;
  /** Where the date line stands, or null without one. */
  line: number | null;
};

const NOTCH: Notch = { width: 560, height: 52, radius: 20, flare: 16 };
const CORNER = 80;
const CONTROL = { size: 28, gap: 6, inset: 12 };
const MARK = { height: 14, gap: 14, margin: 16 };
const NARROW = 720;
const LINE = { height: 18, gap: 6 };

/** Everything on the page laid out from its size alone, so the ground that is
 *  cut and what stands in the cut come from the same numbers in one frame. */
export function layout(
  width: number,
  height: number,
  {
    controls,
    clock,
    line,
    wordmark = true,
    field = NOTCH.height,
  }: {
    controls: readonly number[];
    clock: boolean;
    line: boolean;
    wordmark?: boolean;
    /** The field's own height: the notch grows down with its lines. */
    field?: number;
  },
): Layout {
  const reach = controls.reduce((sum, w) => sum + w + CONTROL.gap, CONTROL.inset - CONTROL.gap);
  const corner = Math.max(CORNER, reach + NOTCH.flare);
  const notch = {
    ...NOTCH,
    width: Math.max(0, Math.min(NOTCH.width, width - 2 * corner)),
    height: Math.max(NOTCH.height, Math.ceil(field)),
  };

  const buttonY = Math.round((NOTCH.height - CONTROL.size) / 2);
  let right = width - CONTROL.inset;
  const buttons = controls
    .toReversed()
    .map((w) => {
      const box = { x: right - w, y: buttonY, w, h: CONTROL.size };
      right = box.x - CONTROL.gap;
      return box;
    })
    .toReversed();

  const markW = Math.round((MARK.height * WORDMARK.width) / WORDMARK.height);
  const markX = Math.round((width - notch.width) / 2 - notch.flare - MARK.gap - markW);
  const mark =
    wordmark && notch.width > 0 && markX >= MARK.margin
      ? { x: markX, y: Math.round((NOTCH.height - MARK.height) / 2), w: markW, h: MARK.height }
      : null;

  const size = width < NARROW ? 28 : 36;
  const timeH = clock ? Math.round(size * 1.2) : 0;
  const block = timeH + (clock && line ? LINE.gap : 0) + (line ? LINE.height : 0);
  const top = Math.max(notch.height + 32, Math.round(height * 0.4 - block / 2));

  return {
    notch,
    controls: buttons,
    mark,
    time: clock ? { y: top, size } : null,
    line: line ? top + (clock ? timeH + LINE.gap : 0) : null,
  };
}

/** One stack on the empty desk: its picture, and the two lines under it. */
export const STACK = { width: 220, height: 148, step: 6, inset: 8, gap: 24, label: 44 } as const;

/** How many stacks fit across the desk, and the row they stand in, centred at 42 % of its height. */
export function deskRow(width: number, height: number, count: number) {
  const fit = Math.floor((width - STACK.gap) / (STACK.width + STACK.gap));
  const shown = Math.max(0, Math.min(3, count, fit));
  const w = shown * STACK.width + Math.max(0, shown - 1) * STACK.gap;
  const h = STACK.height + 2 * STACK.step + STACK.label;
  return {
    count: shown,
    box: { x: Math.round((width - w) / 2), y: Math.round(height * 0.42 - h / 2), w, h },
  };
}
