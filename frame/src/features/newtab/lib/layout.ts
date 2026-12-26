import { notchWidth, type Notch } from "./ground";
import { WORDMARK } from "$shared/lib/wordmark";

/** A box in the page's own pixels. */
export type Box = { x: number; y: number; w: number; h: number };

export type Layout = {
  /** The search field sits at the foot of the notch, below the controls
   *  when there isn't space beside them. */
  notch: Notch;
  fieldTop: number;
  /** The controls run left to right, the last nearest the corner. */
  controls: Box[];
  /** Where the sky meets the page. */
  horizon: number;
  /** The name, the sky's one large figure. */
  mark: Box;
  /** Where the line with the time and the date stands under the name, or
   *  null without a clock. */
  when: number | null;
};

const NOTCH: Notch = { width: 640, height: 50, radius: 18, flare: 14 };
const CORNER = 110;
// Leave room for the engine picker, a few words and the clear button.
const MIN_FIELD = 180;
const CONTROL = { size: 32, gap: 6, inset: 14 };
/** What two round controls take from the corner, which CORNER was set for. */
const TWO_ROUND = CONTROL.inset + 2 * CONTROL.size + CONTROL.gap;
/** The date's line, and what stands between the time, the name and it. */
/** The line with the time and the date, and its distance under the name. */
const WHEN = { gap: 16, height: 20 };

/** Everything on the page laid out from its size alone, so the sky that is
 *  cut and the things that stand in the cuts come from the same numbers in
 *  the same frame, and a resize can never draw one ahead of the other. */
export function layout(
  width: number,
  height: number,
  {
    controls,
    clock,
    wordmark = true,
  }: { controls: readonly number[]; clock: boolean; wordmark?: boolean },
): Layout {
  // Both top corners stay clear of the notch's flare for the controls in
  // one of them, so the field stays in the middle however wide they are.
  const reach = controls.reduce((sum, w) => sum + w + CONTROL.gap, CONTROL.inset - CONTROL.gap);
  const corner = Math.max(CORNER, reach + CORNER - TWO_ROUND);
  const beside = width - 2 * corner;
  const stacked = beside < MIN_FIELD;
  // A second row leaves the controls room to step down under the 32px
  // Windows caption without moving the field while someone is typing.
  const fieldTop = stacked && controls.length ? 32 + CONTROL.size + CONTROL.gap : 0;
  const notch = {
    ...NOTCH,
    width: stacked ? notchWidth(width, NOTCH) : Math.min(NOTCH.width, beside),
    height: NOTCH.height + fieldTop,
  };

  const buttonY = Math.round(((fieldTop || NOTCH.height) - CONTROL.size) / 2);
  let right = stacked ? Math.round((width + reach - CONTROL.inset) / 2) : width - CONTROL.inset;
  const buttons = controls
    .toReversed()
    .map((w) => {
      const box = { x: right - w, y: buttonY, w, h: CONTROL.size };
      right = box.x - CONTROL.gap;
      return box;
    })
    .toReversed();

  // The sky takes the top of the page. The name stands low in the open sky,
  // where the clouds draw back toward the horizon, and the time and the
  // date read on one line under it.
  const horizon = Math.round(height * (height < 600 ? 0.62 : 0.6));
  const markW = Math.round(
    Math.min(480, Math.max(0, width - 2 * CONTROL.inset), Math.max(260, width * 0.36)),
  );
  const markH = wordmark ? Math.ceil((markW * WORDMARK.height) / WORDMARK.width) : 0;
  const clockGap = wordmark ? WHEN.gap : 0;
  const group = markH + (clock ? clockGap + WHEN.height : 0);
  const centre = notch.height + (horizon - notch.height) * 0.74;
  const top = Math.max(notch.height + 32, Math.round(centre - group / 2));
  const mark = { x: Math.round((width - markW) / 2), y: top, w: markW, h: markH };

  return {
    notch,
    fieldTop,
    controls: buttons,
    horizon,
    mark,
    when: clock ? top + markH + clockGap : null,
  };
}
