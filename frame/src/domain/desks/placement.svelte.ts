import { SvelteMap } from "svelte/reactivity";
import type { DeskPageId, WorkId } from "$shared/ipc/bindings";
import type { DeskRefusal } from "./model";

export type DeskThing = { search: string } | { request: WorkId } | { page: DeskPageId };
export type DeskPlacement = { x: number; y: number };
export type DeskMove = DeskPlacement & { thing: DeskThing };

type PlacementResult = { ok: true } | { ok: false; refusal: DeskRefusal };

export interface DeskPlacementPort {
  placement(thing: DeskThing): DeskPlacement | undefined;
  // Successful writes settle after this desk’s authoritative placement projection is updated.
  place(changes: DeskMove[]): Promise<PlacementResult>;
  tidy(things: DeskThing[]): Promise<PlacementResult>;
}

export const DESK_COORDINATE_LIMIT = 1_000_000;
const PATCH_LIMIT = 64;

export const deskThingKey = (thing: DeskThing) =>
  "search" in thing
    ? `s:${thing.search}`
    : "request" in thing
      ? `g:${thing.request}`
      : `page:${thing.page}`;

function deskPoint({ x, y }: DeskPlacement): DeskPlacement {
  const clamp = (n: number) =>
    Math.round(Math.max(-DESK_COORDINATE_LIMIT, Math.min(DESK_COORDINATE_LIMIT, n)));
  return { x: clamp(x), y: clamp(y) };
}

type Change = { thing: DeskThing; point: DeskPlacement | null };
type Patch = ReadonlyMap<string, Change>;
const patch = (changes: Change[]): Patch =>
  new Map(changes.map((change) => [deskThingKey(change.thing), change]));

export class DeskPlacements {
  private pending = $state.raw<Patch>(new SvelteMap());
  private next = $state.raw<Patch>(new SvelteMap());
  failure = $state<DeskRefusal | null>(null);

  constructor(
    private readonly port: DeskPlacementPort | null,
    private readonly current = () => true,
  ) {}

  placement(thing: DeskThing): DeskPlacement | undefined {
    const point = this.port?.placement(thing);
    return point && Number.isSafeInteger(point.x) && Number.isSafeInteger(point.y)
      ? deskPoint(point)
      : undefined;
  }

  private preview(thing: DeskThing) {
    const key = deskThingKey(thing);
    return this.next.get(key) ?? this.pending.get(key);
  }

  position(thing: DeskThing) {
    const preview = this.preview(thing);
    return preview ? (preview.point ?? undefined) : this.placement(thing);
  }

  tidying(thing: DeskThing) {
    return this.preview(thing)?.point === null;
  }

  place(changes: DeskMove[]) {
    if (changes.length > PATCH_LIMIT) return this.refuse("full");
    if (changes.some(({ x, y }) => !Number.isFinite(x) || !Number.isFinite(y)))
      return this.refuse("invalid");
    return this.queue(changes.map((change) => ({ thing: change.thing, point: deskPoint(change) })));
  }

  tidy(things: DeskThing[]) {
    if (things.length > PATCH_LIMIT) return this.refuse("full");
    return this.queue(things.map((thing) => ({ thing, point: null })));
  }

  private refuse(refusal: DeskRefusal) {
    this.failure = refusal;
    return false;
  }

  private queue(changes: Change[]) {
    if (!changes.length) return true;
    if (!this.port || !this.current()) return this.refuse("busy");
    const next = new SvelteMap([...this.next, ...patch(changes)]);
    if (next.size > PATCH_LIMIT) return this.refuse("full");
    this.failure = null;
    this.next = next;
    if (!this.pending.size) void this.write(this.port);
    return true;
  }

  private async write(port: DeskPlacementPort) {
    while (this.next.size && this.current()) {
      const next = new SvelteMap(this.next);
      const pending = new SvelteMap<string, Change>();
      const tidy = next.values().next().value?.point === null;
      for (const [key, change] of next) {
        if ((change.point === null) !== tidy) continue;
        pending.set(key, change);
        next.delete(key);
      }
      this.pending = pending;
      this.next = next;
      const batch = [...pending.values()];
      try {
        const result = tidy
          ? await port.tidy(batch.map(({ thing }) => thing))
          : await port.place(
              batch.flatMap(({ thing, point }) => (point ? [{ thing, ...point }] : [])),
            );
        if (!result.ok) this.refuse(result.refusal);
      } catch {
        this.refuse("unknown");
      }
    }
    this.pending = new SvelteMap();
    this.next = new SvelteMap();
  }
}
