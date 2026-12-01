/** The page's ground: solid, with the window's frame reaching down into it
 *  through a notch in its top edge, and openings cut through it wherever the
 *  window itself should show. */
export type Notch = {
  /** Wanted width; narrowed to fit, never below what the corners need. */
  width: number;
  height: number;
  /** The rounding of the notch's two corners inside the page. */
  radius: number;
  /** Where the notch meets the top edge, the ground on either side turns up
   *  into it on this radius, so the notch drops out of the frame rather than
   *  being punched through the page. */
  flare: number;
  /** A tab hanging from the middle of the notch's foot, part of the same opening. */
  tab?: Tab;
};

/** The tab under the notch: its foot corners rounded, its top joined to the
 *  notch's edge by inner curves. */
type Tab = { width: number; height: number; radius: number; fillet: number };

/** A notch's width once fitted to a page of this width. */
export function notchWidth(width: number, notch: Notch): number {
  return Math.max(0, Math.min(notch.width, width - (2 * notch.flare + 16)));
}

const n = (value: number) => Math.round(value * 100) / 100;

/** The notch traced left to right, from its left foot on the top edge to
 *  its right one, or null when the page has no room for it. */
function contour(
  width: number,
  height: number,
  notch: Notch,
): { foot: number; path: string } | null {
  const span = notchWidth(width, notch);
  const depth = Math.min(notch.height, height - notch.flare);
  const { radius: r, flare: f } = notch;
  if (span < 2 * r || depth < r + f) return null;
  const left = n(Math.max(f + 8, Math.min((width - span) / 2, width - f - 8 - span)));
  const right = n((width + span) / 2);
  const tab = notch.tab && tabPath(notch.tab, left + r, right - r, depth, height);
  return {
    foot: n(left - f),
    path: [
      `A${f} ${f} 0 0 1 ${left} ${f}`,
      `V${n(depth - r)}`,
      `A${r} ${r} 0 0 0 ${n(left + r)} ${n(depth)}`,
      tab ? `H${tab.start}${tab.path}` : "",
      `H${n(right - r)}`,
      `A${r} ${r} 0 0 0 ${right} ${n(depth - r)}`,
      `V${f}`,
      `A${f} ${f} 0 0 1 ${n(right + f)} 0`,
    ].join(""),
  };
}

/** The tab traced left to right along the notch's foot, between `from` and
 *  `to`, from where it leaves the foot; null when it has no room. */
function tabPath(
  tab: Tab,
  from: number,
  to: number,
  depth: number,
  height: number,
): { start: number; path: string } | null {
  const c = tab.fillet;
  const w = Math.min(tab.width, to - from - 2 * c);
  const h = Math.min(tab.height, height - depth - 1);
  const k = Math.max(0, Math.min(tab.radius, w / 2, h - c));
  if (w <= 2 * k || h <= c + k) return null;
  const x0 = (from + to - w) / 2;
  const x1 = x0 + w;
  const y = depth + h;
  const path = [
    `A${c} ${c} 0 0 1 ${n(x0)} ${n(depth + c)}`,
    `V${n(y - k)}`,
    `A${k} ${k} 0 0 0 ${n(x0 + k)} ${n(y)}`,
    `H${n(x1 - k)}`,
    `A${k} ${k} 0 0 0 ${n(x1)} ${n(y - k)}`,
    `V${n(depth + c)}`,
    `A${c} ${c} 0 0 1 ${n(x1 + c)} ${n(depth)}`,
  ].join("");
  return { start: n(x0 - c), path };
}

/** A closed rectangle with rounded corners, as one subpath. */
export function roundedRect(x: number, y: number, w: number, h: number, r: number): string {
  const k = Math.max(0, Math.min(r, w / 2, h / 2));
  return [
    `M${n(x + k)} ${n(y)}`,
    `H${n(x + w - k)}`,
    `A${k} ${k} 0 0 1 ${n(x + w)} ${n(y + k)}`,
    `V${n(y + h - k)}`,
    `A${k} ${k} 0 0 1 ${n(x + w - k)} ${n(y + h)}`,
    `H${n(x + k)}`,
    `A${k} ${k} 0 0 1 ${n(x)} ${n(y + h - k)}`,
    `V${n(y + k)}`,
    `A${k} ${k} 0 0 1 ${n(x + k)} ${n(y)}`,
    "Z",
  ].join("");
}

/** The ground less the field notch and any openings. */
export function groundPath(
  width: number,
  height: number,
  notch: Notch,
  openings: readonly string[] = [],
): string {
  if (width <= 0 || height <= 0) return "";
  const cut = contour(width, height, notch);
  const top = cut ? `H${cut.foot}${cut.path}` : "";
  return `M0 0${top}H${width}V${height}H0Z${openings.join("")}`;
}

/** The notch's tab alone, shut along the notch's foot, for its own tint. */
export function tabShape(width: number, height: number, notch: Notch): string {
  if (width <= 0 || height <= 0 || !notch.tab) return "";
  const span = notchWidth(width, notch);
  const depth = Math.min(notch.height, height - notch.flare);
  const { radius: r, flare: f } = notch;
  if (span < 2 * r || depth < r + f) return "";
  const left = n(Math.max(f + 8, Math.min((width - span) / 2, width - f - 8 - span)));
  const tab = tabPath(notch.tab, left + r, n((width + span) / 2) - r, depth, height);
  return tab ? `M${tab.start} ${n(depth)}${tab.path}Z` : "";
}

/** The notch alone as a closed shape, shut along the top edge, for drawing
 *  its lip. Empty when the page has no room for it. */
export function notchShape(width: number, height: number, notch: Notch): string {
  if (width <= 0 || height <= 0) return "";
  const cut = contour(width, height, notch);
  return cut ? `M${cut.foot} 0${cut.path}Z` : "";
}
