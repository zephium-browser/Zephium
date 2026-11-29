import type { FocusSize } from "./geometry";

/** The element a view grows out of: by its `data-card-id`, or the one drawn where it was opened. */
export function sourceElement(source: string | null, origin: DOMRect | null): HTMLElement | null {
  const cards = [...document.querySelectorAll<HTMLElement>("[data-card-id]")];
  if (source) return cards.find((card) => card.dataset.cardId === source) ?? null;
  if (!origin) return null;
  let best: HTMLElement | null = null;
  let distance = 8;
  for (const card of cards) {
    const rect = card.getBoundingClientRect();
    const off =
      Math.abs(rect.left - origin.left) +
      Math.abs(rect.top - origin.top) +
      Math.abs(rect.width - origin.width) +
      Math.abs(rect.height - origin.height);
    if (off < distance) [best, distance] = [card, off];
  }
  return best;
}

/** A copy of the source at its own layout size, for the morph without view transitions. */
export function ghostOf(of: HTMLElement): HTMLElement {
  const clone = of.cloneNode(true) as HTMLElement;
  clone.removeAttribute("data-card-id");
  clone.setAttribute("aria-hidden", "true");
  clone.inert = true;
  Object.assign(clone.style, {
    position: "fixed",
    insetBlockStart: "0",
    insetInlineStart: "0",
    inlineSize: `${of.offsetWidth}px`,
    blockSize: `${of.offsetHeight}px`,
    margin: "0",
    transformOrigin: "0 0",
    pointerEvents: "none",
    visibility: "visible",
    zIndex: "27",
  });
  document.body.append(clone);
  return clone;
}

/** The transform that lays an element of its own layout size over a rect. */
export const placeAt = (of: HTMLElement, rect: DOMRect) =>
  `translate(${rect.left}px, ${rect.top}px) scale(${rect.width / of.offsetWidth}, ${rect.height / of.offsetHeight})`;

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [contenteditable]:not([contenteditable="false"]), [tabindex]:not([tabindex="-1"])';

/** What Tab can reach inside an element, in document order, drawn ones only. */
export const stops = (within: HTMLElement) =>
  [...within.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
    (element) => element.offsetParent !== null,
  );

/** Where focus goes back to: the source if it can hold focus, else what held it before. */
export function returnTarget(
  source: HTMLElement | null,
  before: HTMLElement | null,
): HTMLElement | null {
  const holder = source?.closest<HTMLElement>(FOCUSABLE);
  if (holder?.isConnected && !holder.inert) return holder;
  return before?.isConnected && before !== document.body ? before : null;
}

let open: (() => void) | null = null;

/** One view is open at a time: taking the centre dismisses whatever held it. */
export function claimCentre(dismiss: () => void): () => void {
  const previous = open;
  open = dismiss;
  if (previous && previous !== dismiss) previous();
  return () => {
    if (open === dismiss) open = null;
  };
}

const sizes = new Map<string, FocusSize>();

/** The size last chosen for a kind in this window. */
export const rememberedSize = (kind: string): FocusSize => sizes.get(kind) ?? "regular";

export function rememberSize(kind: string, size: FocusSize) {
  if (kind) sizes.set(kind, size);
}
