import type { DeskPlacement, DeskThing } from "$domain/desks";

type Mode = "move" | "select";
type Tidy = "all" | "selection";

/** What the canvas in front lends the desk's tools. */
type Canvas = {
  tidy: (who: Tidy) => void;
  clear: () => void;
  /** The top left of the nearest free room of this size in the middle of the view. */
  spot: (size: { width: number; height: number }) => DeskPlacement | null;
};

class HomeDesk {
  private editing = $state<Mode>("move");
  private active: Canvas | undefined;
  /** The things selected on the desk, as their durable identities. */
  chosen = $state.raw<readonly DeskThing[]>([]);
  /** Something on the desk stands where the person put it. */
  placed = $state(false);

  get mode() {
    return this.editing;
  }

  setMode(mode: Mode) {
    this.editing = mode;
  }

  attach(canvas: Canvas) {
    this.active = canvas;
    return () => {
      if (this.active !== canvas) return;
      this.active = undefined;
      this.chosen = [];
      this.placed = false;
    };
  }

  tidy(who: Tidy) {
    this.active?.tidy(who);
  }

  clear() {
    this.active?.clear();
  }

  spot(size: { width: number; height: number }) {
    return this.active?.spot(size) ?? null;
  }
}

export const homeDesk = new HomeDesk();
