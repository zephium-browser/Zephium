/**
 * The desk node last in the person's hand. A search asked soon after names its
 * moment to native, which joins the follow-up to that thread if it still holds
 * the moment; the node itself only says where the new branch is drawn from.
 */
const FOLLOW_MS = 30_000;

type Held = { moment: string; node: string; at: number };

let held: Held | null = null;

export function hold(moment: string, node: string) {
  held = { moment, node, at: Date.now() };
}

export function drop() {
  held = null;
}

/** The held node, while it is recent enough for a search to follow from. */
export function recent(now = Date.now()): Omit<Held, "at"> | null {
  if (!held || now - held.at >= FOLLOW_MS) return null;
  return { moment: held.moment, node: held.node };
}
