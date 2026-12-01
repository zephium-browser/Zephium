import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type {
  DeskPlacementChange_Deserialize,
  DeskPoint,
  DeskThing as NativeDeskThing,
  DeskThingKind,
  DeskThingRef_Deserialize,
} from "$shared/ipc/bindings";
import type { DeskRefusal } from "./model";

export type DeskThing = DeskThingRef_Deserialize;
export type DeskPlacement = DeskPoint;
export type DeskMove = DeskPlacementChange_Deserialize;
export type DeskElementKind = DeskThingKind;
export type DeskElement = NativeDeskThing;

export type PlacementResult = { ok: true } | { ok: false; refusal: DeskRefusal };

export interface DeskPlacementPort {
  placement(thing: DeskThing): DeskPlacement | undefined;
  things(): readonly DeskElement[];
  /** Whether what native holds for the desk has been read at least once. */
  ready?(): boolean;
  // Successful writes settle after this desk’s authoritative projection is updated.
  place(changes: DeskMove[]): Promise<PlacementResult>;
  tidy(things: DeskThing[]): Promise<PlacementResult>;
  add(kind: DeskElementKind, resource: string, at: DeskPlacement): Promise<PlacementResult>;
  remove(element: string): Promise<PlacementResult>;
}

export const DESK_COORDINATE_LIMIT = 1_000_000;
const PATCH_LIMIT = 64;
export const DESK_ELEMENT_LIMIT = 256;
const ID_CHARS = 128;
const TITLE_CHARS = 200;
const KINDS: readonly DeskElementKind[] = ["note", "checklist", "table", "calendar"];

export const deskThingKey = (thing: DeskThing) =>
  thing.session !== undefined
    ? `a:${thing.session}`
    : thing.search !== undefined
      ? `s:${thing.search}`
      : thing.request !== undefined
        ? `g:${thing.request}`
        : thing.page !== undefined
          ? `page:${thing.page}`
          : `e:${thing.element}`;

function deskPoint({ x, y }: DeskPlacement): DeskPlacement {
  const clamp = (n: number) =>
    Math.round(Math.max(-DESK_COORDINATE_LIMIT, Math.min(DESK_COORDINATE_LIMIT, n)));
  return { x: clamp(x), y: clamp(y) };
}

const validPoint = (point: DeskPlacement | null | undefined): point is DeskPlacement =>
  !!point && Number.isSafeInteger(point.x) && Number.isSafeInteger(point.y);
export const validId = (id: unknown): id is string =>
  typeof id === "string" && id.length > 0 && id.length <= ID_CHARS;
export const admitPoint = (point: DeskPlacement | null | undefined) =>
  validPoint(point) ? deskPoint(point) : undefined;

/** What native says is on the desk, kept to what the frame can draw. */
export function admitElements(list: readonly DeskElement[]): DeskElement[] {
  const kept: DeskElement[] = [];
  for (const one of list.slice(0, DESK_ELEMENT_LIMIT)) {
    if (!validId(one?.element) || !validId(one.resource) || !KINDS.includes(one.kind)) continue;
    if (kept.some((other) => other.element === one.element)) continue;
    kept.push({
      element: one.element,
      kind: one.kind,
      resource: one.resource,
      title: typeof one.title === "string" ? one.title.slice(0, TITLE_CHARS) : "",
      placement: admitPoint(one.placement) ?? null,
    });
  }
  return kept;
}

type Change = { thing: DeskThing; point: DeskPlacement | null };
type Patch = ReadonlyMap<string, Change>;
const patch = (changes: Change[]): Patch =>
  new Map(changes.map((change) => [deskThingKey(change.thing), change]));
type Adding = { kind: DeskElementKind; resource: string; at: DeskPlacement };

export class DeskPlacements {
  private pending = $state.raw<Patch>(new SvelteMap());
  private next = $state.raw<Patch>(new SvelteMap());
  failure = $state<DeskRefusal | null>(null);
  /** A resource made for the desk that native did not take: kept, and offered again. */
  unattached = $state.raw<Adding | null>(null);
  adding = $state(false);
  private removing = new SvelteSet<string>();

  constructor(
    private readonly port: DeskPlacementPort | null,
    private readonly current = () => true,
  ) {}

  get connected() {
    return this.port !== null;
  }

  get ready() {
    return !!this.port && (this.port.ready?.() ?? true);
  }

  things: readonly DeskElement[] = $derived.by(() => admitElements(this.port?.things() ?? []));

  placement(thing: DeskThing): DeskPlacement | undefined {
    if (thing.element !== undefined)
      return this.things.find((one) => one.element === thing.element)?.placement ?? undefined;
    return admitPoint(this.port?.placement(thing));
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

  /** Puts a resource already made on the desk at `at`; a refusal keeps it to offer again. */
  async add(kind: DeskElementKind, resource: string, at: DeskPlacement): Promise<boolean> {
    if (!KINDS.includes(kind) || !validId(resource)) return this.refuse("invalid");
    if (!Number.isFinite(at.x) || !Number.isFinite(at.y)) return this.refuse("invalid");
    const port = this.port;
    if (!port || !this.current() || this.adding) return this.refuse("busy");
    const asked = { kind, resource, at: deskPoint(at) };
    if (this.things.length >= DESK_ELEMENT_LIMIT) {
      this.unattached = asked;
      return this.refuse("full");
    }
    this.adding = true;
    this.failure = null;
    this.unattached = null;
    let result: PlacementResult;
    try {
      result = await port.add(asked.kind, asked.resource, asked.at);
    } catch {
      result = { ok: false, refusal: "unknown" };
    } finally {
      this.adding = false;
    }
    if (!this.current()) return false;
    if (result.ok) return true;
    this.unattached = asked;
    return this.refuse(result.refusal);
  }

  retry() {
    const again = this.unattached;
    return again ? this.add(again.kind, again.resource, again.at) : Promise.resolve(false);
  }

  /** Takes a thing off the desk; what it shows is kept where it lives. */
  async remove(element: string): Promise<boolean> {
    const port = this.port;
    if (!validId(element)) return this.refuse("invalid");
    if (!port || !this.current() || this.removing.has(element)) return this.refuse("busy");
    this.removing.add(element);
    this.failure = null;
    try {
      const result = await port.remove(element);
      if (!result.ok && this.current()) return this.refuse(result.refusal);
      return result.ok;
    } catch {
      return this.current() ? this.refuse("unknown") : false;
    } finally {
      this.removing.delete(element);
    }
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
