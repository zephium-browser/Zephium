import { isComposing } from "$shared/lib/keyboard";
import { IS_MAC } from "$shared/platform";
import type { Direction } from "$shared/canvas";
import type { MapHost } from "./host.svelte";
import type { MapMoves } from "./keys";

type Where = {
  host: MapHost;
  search: string;
  stop: string;
  moves: MapMoves;
  /** The destination the stop is, or belongs to. */
  destination: string | null;
  /** → opens its subpages first. */
  expandable?: boolean;
  /** The first of its subpages, to go into once they are shown. */
  firstSub?: string | null;
  /** A stop a quick look can show. */
  looks?: boolean;
};

const DIRECTIONS: Readonly<Record<string, Direction>> = {
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
};

const take = (event: KeyboardEvent) => {
  event.preventDefault();
  event.stopPropagation();
};

/**
 * The keys a map's stop takes before the canvas does: Space looks, ⌘↩ asks,
 * A keeps, W watches, Home and End go to either end, ⇧ and an arrow choose along the way,
 * → opens subpages, and Esc steps back through what is open.
 */
export function mapKey(event: KeyboardEvent, where: Where) {
  if (event.defaultPrevented || isComposing(event)) return;
  const { host, search, stop, moves, destination } = where;
  const command = IS_MAC ? event.metaKey : event.ctrlKey;
  if (event.key === "Enter" && command) {
    take(event);
    host.ask(search, destination ?? undefined);
    return;
  }
  if (event.altKey || event.metaKey || event.ctrlKey) return;
  if (event.key === " ") {
    take(event);
    if (destination && where.looks !== false) host.toggleLook(search, destination);
    return;
  }
  if ((event.key === "a" || event.key === "A") && !event.shiftKey && destination) {
    take(event);
    host.keep(search, destination);
    return;
  }
  if ((event.key === "w" || event.key === "W") && !event.shiftKey && destination) {
    take(event);
    host.watch(search, destination);
    return;
  }
  if (event.key === "Home" || event.key === "End") {
    const to = moves[event.key === "Home" ? "home" : "end"];
    if (!to) return;
    take(event);
    host.go(to);
    return;
  }
  if (event.key === "Escape") {
    if (host.back()) take(event);
    return;
  }
  const direction = DIRECTIONS[event.key];
  if (!direction) return;
  if (event.shiftKey) {
    take(event);
    const to = moves[direction];
    if (!to || !to.startsWith("d:") || !stop.startsWith("d:")) return;
    host.select(stop, search);
    host.select(to, search);
    host.go(to);
    return;
  }
  if (direction === "right" && where.expandable && destination) {
    take(event);
    host.expand(search, destination, true);
    if (where.firstSub) host.go(where.firstSub);
  }
}
