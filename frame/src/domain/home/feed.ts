import type {
  HomeChangedV1,
  HomeDeskV1,
  HomeMapChangedV1_Serialize,
  HomeMapV1_Serialize,
  HomeSearchV1_Serialize,
  HomeSnapshotV1_Serialize,
} from "$shared/ipc/bindings";
import { createLifecycle, listenAll } from "$shared/lib/lifecycle";
import { fold, replay, type MapState } from "./fold";
import { fitId, MAX_SEARCHES } from "./model";

export type FeedPorts = {
  /** Home now; the maps named in `open` come whole, every other folded one light. */
  snapshot: (open: readonly string[]) => Promise<HomeSnapshotV1_Serialize | null>;
  /** One search's map again: whole to draw it open, light to fold it. */
  map: (search: string, map: string, light: boolean) => Promise<HomeMapV1_Serialize | null>;
  onMap: (listener: (change: HomeMapChangedV1_Serialize) => void) => Promise<() => void>;
  onChanged: (listener: (changed: HomeChangedV1) => void) => Promise<() => void>;
};

export type FeedState = {
  /** The scope read, once native has answered for it. */
  scope: { profile: string; space: string } | null;
  desk?: HomeDeskV1 | null;
  searches: readonly HomeSearchV1_Serialize[];
  maps: ReadonlyMap<string, MapState>;
  /** Native could not be reached, or Home is off for this scope. */
  unavailable: boolean;
};

const MAX_PENDING_CHANGES = 64;
/** Maps drawn open at once that the feed holds whole; native sends no more beside the running ones. */
const MAX_OPEN_MAPS = 8;

const EMPTY: FeedState = { scope: null, searches: [], maps: new Map(), unavailable: false };

/**
 * Native Home state for one profile and space: a snapshot, then the stream
 * folded on top of it by `seq`. Listening starts before the first read; what
 * arrives while a read is out waits for it. A change for a search the
 * snapshot does not hold is dropped, and a scope change starts again.
 *
 * A folded map is held light: what its chip and stack show. A map drawn open
 * is asked for whole and let go to its light form again once it folds; an
 * answer for an older read, scope or request is refused.
 */
export class HomeFeed {
  state: FeedState = EMPTY;
  private generation = 0;
  private readonly registration = createLifecycle();
  private reread = false;
  private queue: HomeMapChangedV1_Serialize[] | null = null;
  private stops: (() => void)[] = [];
  private active = false;
  private want: { profile: string; space: string } | null = null;
  /** The searches drawn open, whose maps the feed holds whole. */
  private open: ReadonlySet<string> = new Set();
  /** The newest request for each search's map, by its form, and the changes that came meanwhile. */
  private asking = new Map<
    string,
    { serial: number; light: boolean; held: HomeMapChangedV1_Serialize[] }
  >();
  private serial = 0;

  constructor(
    private readonly ports: FeedPorts,
    private readonly changed: (
      state: FeedState,
      touched: HomeMapChangedV1_Serialize | null,
    ) => void,
  ) {}

  async start() {
    if (this.active) return;
    this.active = true;
    const cycle = this.registration.begin();
    const current = () => this.registration.isCurrent(cycle);
    let stops: (() => void)[];
    try {
      stops = await listenAll([
        this.ports.onMap((change) => {
          if (current()) this.receive(change);
        }),
        this.ports.onChanged((event) => {
          if (current() && this.want?.profile === event.profile && this.want.space === event.space)
            this.refresh();
        }),
      ]);
    } catch {
      if (current()) {
        this.registration.end();
        this.active = false;
        this.publish({ ...EMPTY, scope: this.want, unavailable: true }, null);
      }
      return;
    }
    if (!current()) {
      for (const stop of stops) stop();
      return;
    }
    this.stops = stops;
    if (this.want) void this.read();
  }

  stop() {
    this.active = false;
    this.registration.end();
    this.generation++;
    for (const stop of this.stops) stop();
    this.stops = [];
    this.queue = null;
    this.want = null;
    this.asking.clear();
    this.publish(EMPTY, null);
  }

  /** The searches drawn open: their maps are held whole, every other folded one light. */
  show(open: readonly string[]) {
    const next = new Set(open.slice(0, MAX_OPEN_MAPS));
    if (next.size === this.open.size && [...next].every((id) => this.open.has(id))) return;
    this.open = next;
    if (!this.queue) this.settle();
  }

  /** Asks native for every held map whose form is not the one it is drawn in. */
  private settle() {
    for (const search of this.state.searches) {
      const map = this.state.maps.get(search.id);
      if (!search.map || !map) continue;
      const light = !this.open.has(search.id);
      const asked = this.asking.get(search.id);
      if (asked?.light === light) continue;
      if (map.light === light) {
        // Drawn as it is held again: the answer still out is no longer wanted.
        this.asking.delete(search.id);
        continue;
      }
      // A map still reading comes whole; folding it waits for its end.
      if (light && map.live && map.end === null) continue;
      void this.ask(search.id, search.map.id, light);
    }
  }

  private async ask(search: string, map: string, light: boolean) {
    const generation = this.generation;
    const serial = ++this.serial;
    this.asking.set(search, { serial, light, held: [] });
    let answer: HomeMapV1_Serialize | null;
    try {
      answer = await this.ports.map(search, map, light);
    } catch {
      answer = null;
    }
    const asked = this.asking.get(search);
    if (generation !== this.generation || asked?.serial !== serial) return;
    this.asking.delete(search);
    const held = this.state.searches.find((one) => one.id === search);
    const before = this.state.maps.get(search);
    if (!answer || !before || held?.map?.id !== map || answer.id !== map) return;
    let after = replay(answer.changes, answer.live, !!answer.light);
    after = { ...after, seq: Math.max(after.seq, answer.seq ?? -1) };
    if (after.seq < before.seq && after.light === before.light) return;
    for (const change of asked.held)
      if (change.map === map && (!after.light || change.change.type === "end"))
        after = fold(after, change.change);
    const maps = new Map(this.state.maps);
    maps.set(search, after);
    this.publish({ ...this.state, maps }, null);
  }

  /** The scope Home is drawn for. Another one drops what was held and reads anew. */
  follow(profile: string | null, space: string | null) {
    const next = profile && space ? { profile, space } : null;
    if (next?.profile === this.want?.profile && next?.space === this.want?.space) return;
    this.want = next;
    this.generation++;
    this.queue = null;
    this.asking.clear();
    this.publish(EMPTY, null);
    if (next && this.stops.length) void this.read();
  }

  refresh() {
    if (!this.active && this.want) void this.start();
    else if (this.queue) {
      this.reread = true;
      this.queue.length = 0;
    } else if (this.want && this.stops.length) void this.read();
  }

  private async read() {
    const want = this.want;
    if (!want) return;
    const generation = ++this.generation;
    this.queue = [];
    this.reread = false;
    this.asking.clear();
    let snapshot: HomeSnapshotV1_Serialize | null;
    try {
      snapshot = await this.ports.snapshot([...this.open]);
    } catch {
      snapshot = null;
    }
    if (generation !== this.generation) return;
    if (this.reread) {
      void this.read();
      return;
    }
    const queued = this.queue ?? [];
    this.queue = null;
    if (snapshot && (snapshot.profile !== want.profile || snapshot.space !== want.space)) return;
    if (!snapshot) {
      this.publish({ ...this.state, scope: want, unavailable: true }, null);
      return;
    }
    const searches: HomeSearchV1_Serialize[] = [];
    const maps = new Map<string, MapState>();
    for (const search of snapshot.searches) {
      if (!fitId(search.id)) continue;
      if (search.map) {
        const map = replay(search.map.changes, search.map.live, !!search.map.light);
        maps.set(search.id, { ...map, seq: Math.max(map.seq, search.map.seq ?? -1) });
        searches.push({ ...search, map: { ...search.map, changes: [] } });
      } else searches.push(search);
      if (searches.length === MAX_SEARCHES) break;
    }
    this.publish({ scope: want, desk: snapshot.desk, searches, maps, unavailable: false }, null);
    for (const change of queued) this.receive(change);
    this.settle();
  }

  private receive(change: HomeMapChangedV1_Serialize) {
    if (this.queue) {
      if (!this.reread) {
        if (this.queue.length === MAX_PENDING_CHANGES) this.refresh();
        else this.queue.push(change);
      }
      return;
    }
    const search = this.state.searches.find((one) => one.id === change.search);
    // A late change for a search no longer held, or for a map it no longer has.
    if (!search?.map || search.map.id !== change.map) return;
    const before = this.state.maps.get(search.id);
    if (!before) return;
    const asked = this.asking.get(search.id);
    if (asked) {
      if (asked.held.length < MAX_PENDING_CHANGES) asked.held.push(change);
      else void this.ask(search.id, search.map.id, asked.light);
    }
    // A light map takes only its end; the rest comes whole when it opens.
    if (before.light && change.change.type !== "end") return;
    const after = fold(before, change.change);
    if (after === before) return;
    const maps = new Map(this.state.maps);
    maps.set(search.id, after);
    this.publish({ ...this.state, maps }, change);
    if (change.change.type === "end") this.settle();
  }

  private publish(state: FeedState, touched: HomeMapChangedV1_Serialize | null) {
    this.state = state;
    this.changed(state, touched);
  }
}
