import { duration, easing } from "$shared/lib/motion";

/**
 * Reordering a list in place. The rows it passes slide aside to open a slot
 * for the row being dragged, which waits in that slot as a placeholder while
 * a card of it follows the pointer; all by transform, so the list never lays
 * itself out while a finger is down. Nothing is committed
 * until the drop; then the transforms are held until the reordered list
 * arrives and hands its rows to the list's own motion, which lands each one
 * from wherever it is drawn.
 */

const KEY = "data-motion-key";

type Slot = { element: HTMLElement; rect: DOMRect };

export class Reorder {
  #slots: Slot[];
  #from: number;
  #index: number;
  #startY: number;
  #step: number;
  #reach: number;
  #axis: "x" | "y";
  #inside = false;

  private constructor(
    slots: Slot[],
    from: number,
    startY: number,
    step: number,
    reach: number,
    axis: "x" | "y",
  ) {
    this.#slots = slots;
    this.#from = from;
    this.#index = from;
    this.#startY = startY;
    this.#step = step;
    this.#reach = reach;
    this.#axis = axis;
  }

  /** Starts a reorder of the direct row `key` in `list`, or declines when
   *  the row is not one the list can reorder by itself. */
  static begin(
    list: HTMLElement | undefined,
    key: string,
    pointerY: number,
    region?: HTMLElement,
    axis: "x" | "y" = "y",
  ): Reorder | null {
    if (!list) return null;
    const slots = [...list.querySelectorAll<HTMLElement>(`:scope > [${KEY}]`)]
      .filter((element) => element.getClientRects().length > 0)
      .map((element) => ({ element, rect: element.getBoundingClientRect() }));
    const from = slots.findIndex((slot) => slot.element.getAttribute(KEY) === key);
    if (from < 0 || slots.length < 2) return null;
    const next = slots[from + 1] ?? slots[from - 1]!;
    const lead = (rect: DOMRect) => (axis === "x" ? rect.left : rect.top);
    const tail = (rect: DOMRect) => (axis === "x" ? rect.right : rect.bottom);
    const step =
      from + 1 < slots.length
        ? lead(next.rect) - lead(slots[from]!.rect)
        : lead(slots[from]!.rect) - lead(next.rect);
    const motion = `transform ${duration("base")}ms ${easing("emphasized")}`;
    // The dragged row steps from slot to slot with the rest; only its dimming
    // eases in.
    const lift = ["opacity"]
      .map((property) => `${property} ${duration("fast")}ms ${easing("out")}`)
      .join(", ");
    for (const [index, slot] of slots.entries()) {
      slot.element.style.transition = index === from ? `${lift}, ${motion}` : motion;
    }
    const dragged = slots[from]!.element;
    dragged.dataset.lifted = "";
    // Past the last row the list's own space still means the end of it.
    const reach = Math.max(
      tail(slots.at(-1)!.rect),
      region ? tail(region.getBoundingClientRect()) : 0,
    );
    return new Reorder(slots, from, pointerY, Math.abs(step), reach, axis);
  }

  /** Follows the pointer. Returns whether it is over the list, where a drop
   *  reorders; elsewhere the list rests and the drop means something else. */
  update(x: number, y: number): boolean {
    const first = this.#slots[0]!.rect;
    const last = this.#slots.at(-1)!.rect;
    const horizontal = this.#axis === "x";
    const lead = (rect: DOMRect) => (horizontal ? rect.left : rect.top);
    const size = (rect: DOMRect) => (horizontal ? rect.width : rect.height);
    const pointer = horizontal ? x : y;
    const inside = horizontal
      ? y >= first.top - 12 &&
        y <= first.bottom + 12 &&
        x >= first.left - this.#step / 2 &&
        x <= Math.max(last.right + this.#step / 2, this.#reach)
      : x >= first.left - 12 &&
        x <= first.right + 12 &&
        y >= first.top - this.#step / 2 &&
        y <= Math.max(last.bottom + this.#step / 2, this.#reach);
    const dragged = this.#slots[this.#from]!;
    if (!inside) {
      if (this.#inside) this.#rest();
      this.#inside = false;
      return false;
    }
    this.#inside = true;
    dragged.element.dataset.lifted = "";

    // Where the row would land if let go decides the slot; the row itself
    // waits there.
    const travel = Math.max(
      lead(first) - lead(dragged.rect),
      Math.min(lead(last) - lead(dragged.rect), pointer - this.#startY),
    );
    const centre = lead(dragged.rect) + size(dragged.rect) / 2 + travel;
    let index = 0;
    for (const [at, slot] of this.#slots.entries()) {
      if (at === this.#from) continue;
      // A tie counts as passed: travel stops with the row's centre on the
      // last row's, and the end of the list must still be reachable.
      if (lead(slot.rect) + size(slot.rect) / 2 <= centre) index += 1;
    }
    const axis = horizontal ? "translateX" : "translateY";
    dragged.element.style.transform =
      index === this.#from ? "" : `${axis}(${(index - this.#from) * this.#step}px)`;
    this.#index = index;
    for (const [at, slot] of this.#slots.entries()) {
      if (at === this.#from) continue;
      const shift =
        at > this.#from && at <= index
          ? -this.#step
          : at < this.#from && at >= index
            ? this.#step
            : 0;
      slot.element.style.transform = shift === 0 ? "" : `${axis}(${shift}px)`;
    }
    return true;
  }

  /** The slot the dragged row would take. */
  get slot() {
    return this.#index;
  }

  /** Where the drop lands: whether anything moved, and the tab it goes before. */
  target(): { changed: boolean; before: string | null } {
    if (!this.#inside || this.#index === this.#from) return { changed: false, before: null };
    // The first tab at or after the slot: a folder has no tab of its own to
    // stand before, so the drop lands before the next row that does.
    const others = this.#slots.filter((_, at) => at !== this.#from).slice(this.#index);
    for (const { element } of others) {
      const tab = element.dataset.zephiumTabId
        ? element
        : element.querySelector<HTMLElement>("[data-zephium-tab-id]");
      if (tab?.dataset.zephiumTabId) return { changed: true, before: tab.dataset.zephiumTabId };
    }
    return { changed: true, before: null };
  }

  /** No reorder after all: everything slides back to where it was. */
  release() {
    const dragged = this.#slots[this.#from]!.element;
    dragged.style.transition = `transform ${duration("base")}ms ${easing("emphasized")}`;
    this.#rest();
    const done = () => this.clear();
    setTimeout(done, duration("base"));
  }

  /** The reordered list has arrived: drop the transforms without animating,
   *  after its motion has measured where every row was drawn. */
  clear() {
    for (const { element } of this.#slots) {
      element.style.transition = "none";
      element.style.transform = "";
      delete element.dataset.lifted;
    }
    requestAnimationFrame(() => {
      for (const { element } of this.#slots) element.style.transition = "";
    });
  }

  #rest() {
    for (const { element } of this.#slots) element.style.transform = "";
    delete this.#slots[this.#from]!.element.dataset.lifted;
  }
}
